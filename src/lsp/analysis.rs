use std::collections::HashMap;
use std::path::{Path, PathBuf};

use crate::ast::{TypedProgram, TypedStatement, TypedStatementKind, XeType};
use crate::builtins::Builtin;
use crate::error::demangle;

use super::bindings::{self, Role};
use super::symbols::{self, Cursor, Kind, Outline, Symbol, Workspace};

#[derive(Clone, Debug, Default)]
pub struct FunctionTypes {
    pub params: Vec<(String, XeType)>,
    pub locals: HashMap<String, XeType>,
    pub return_type: Option<XeType>,
    pub written: HashMap<String, String>,
    pub written_return: Option<String>,
}

impl FunctionTypes {
    pub fn shown_param(&self, name: &str) -> Option<String> {
        self.written.get(name).cloned().or_else(|| {
            let (_, ty) = self.params.iter().find(|(param, _)| param == name)?;
            shown(ty)
        })
    }

    pub fn shown_return(&self) -> Option<String> {
        self.written_return.clone().or_else(|| self.return_type.as_ref().and_then(shown))
    }
}

#[derive(Clone, Debug, Default)]
pub struct FileTypes {
    pub text: String,
    pub functions: HashMap<usize, FunctionTypes>,
    pub loops: HashMap<(usize, String), XeType>,
    pub globals: HashMap<(usize, String), XeType>,
}

pub fn file_types(program: &TypedProgram) -> HashMap<PathBuf, FileTypes> {
    let globals: HashMap<&str, &XeType> = program.globals.iter().map(|(name, ty)| (name.as_str(), ty)).collect();
    let mut files: HashMap<PathBuf, FileTypes> = HashMap::new();
    collect(&program.statements, &globals, &mut files, true);
    files
}

impl FileTypes {
    pub fn place(&self, text: &str, symbol: &Symbol) -> Option<Symbol> {
        if self.text == text {
            return Some(symbol.clone());
        }
        let old: Vec<&str> = self.text.lines().collect();
        let new: Vec<&str> = text.lines().collect();
        let same_above = old.iter().zip(&new).take_while(|(a, b)| a == b).count();
        let same_below = old.iter().rev().zip(new.iter().rev()).take_while(|(a, b)| a == b).count();
        let old_line = |line: usize| match line {
            _ if line < same_above => Some(line),
            _ if new.len().saturating_sub(line) <= same_below => (line + old.len()).checked_sub(new.len()),
            _ => None,
        };
        let mut placed = symbol.clone();
        placed.line = old_line(symbol.line)?;
        if let Some((start, _)) = &mut placed.scope {
            *start = old_line(*start)?;
        }
        Some(placed)
    }
}

fn plain(name: &str) -> String {
    let shown = demangle(name);
    shown.rsplit('.').next().unwrap_or(&shown).to_string()
}

fn collect(
    statements: &[TypedStatement],
    globals: &HashMap<&str, &XeType>,
    files: &mut HashMap<PathBuf, FileTypes>,
    top: bool,
) {
    for statement in statements {
        let Some(source) = statement.span.source_name.as_deref() else {
            continue;
        };
        let line = statement.span.line.saturating_sub(1);
        let file = files.entry(PathBuf::from(source)).or_default();
        match &statement.kind {
            TypedStatementKind::FunctionDef {
                params,
                types,
                returns,
                locals,
                body,
                return_type,
                ..
            } => {
                file.functions.insert(
                    line,
                    FunctionTypes {
                        params: params.iter().map(|(name, ty)| (plain(name), ty.clone())).collect(),
                        locals: locals.iter().map(|(name, ty)| (plain(name), ty.clone())).collect(),
                        return_type: Some(return_type.clone()),
                        written: params
                            .iter()
                            .zip(types)
                            .filter_map(|((name, _), wanted)| Some((plain(name), wanted.as_ref()?.text.clone())))
                            .collect(),
                        written_return: returns.as_ref().map(|wanted| wanted.text.clone()),
                    },
                );
                collect(body, globals, files, false);
            }
            TypedStatementKind::Assignment { name, value } if top => {
                let ty = globals.get(name.as_str()).map(|ty| (*ty).clone()).unwrap_or_else(|| value.ty.clone());
                file.globals.entry((line, plain(name))).or_insert(ty);
            }
            TypedStatementKind::For { variables, body, .. } => {
                for (name, ty) in variables {
                    file.loops.insert((line, plain(name)), ty.clone());
                }
                collect(body, globals, files, top);
            }
            TypedStatementKind::If {
                then_block, else_block, ..
            } => {
                collect(then_block, globals, files, top);
                if let Some(block) = else_block {
                    collect(block, globals, files, top);
                }
            }
            TypedStatementKind::While { body, .. } | TypedStatementKind::Repeat { body, .. } => {
                collect(body, globals, files, top)
            }
            _ => {}
        }
    }
}

pub fn shown(ty: &XeType) -> Option<String> {
    match ty {
        XeType::Unknown => None,
        XeType::Struct(name) => Some(format!("struct {}", plain(name))),
        XeType::Enum(name) => Some(format!("enum {}", plain(name))),
        other => Some(other.to_string()),
    }
}

pub fn written_type(types: &FileTypes, symbol: &Symbol) -> Option<String> {
    if symbol.kind != Kind::Parameter {
        return None;
    }
    let (start, _) = symbol.scope?;
    types.functions.get(&start)?.written.get(&symbol.name).cloned()
}

pub fn symbol_type(types: &FileTypes, symbol: &Symbol) -> Option<XeType> {
    match symbol.kind {
        Kind::Parameter => {
            let (start, _) = symbol.scope?;
            let function = types.functions.get(&start)?;
            function.params.iter().find(|(name, _)| name == &symbol.name).map(|(_, ty)| ty.clone())
        }
        Kind::Variable => {
            if let Some(ty) = types.loops.get(&(symbol.line, symbol.name.clone())) {
                return Some(ty.clone());
            }
            match symbol.scope {
                Some((start, _)) => types.functions.get(&start)?.locals.get(&symbol.name).cloned(),
                None => types.globals.get(&(symbol.line, symbol.name.clone())).cloned(),
            }
        }
        _ => None,
    }
}

pub fn function_signature(types: &FileTypes, symbol: &Symbol) -> Option<String> {
    if !matches!(symbol.kind, Kind::Function | Kind::Method) {
        return None;
    }
    let function = types.functions.get(&symbol.line)?;
    let params: Vec<String> = symbol
        .params
        .iter()
        .map(|name| {
            match function.shown_param(name) {
                Some(ty) => format!("{name}: {ty}"),
                None => name.clone(),
            }
        })
        .collect();
    let language = ["rust ", "c "].into_iter().find(|word| symbol.detail.starts_with(word)).unwrap_or_default();
    let mut text = format!("{language}fun {}({})", symbol.name, params.join(", "));
    if let Some(ty) = function.shown_return() {
        text.push_str(&format!(" -> {ty}"));
    }
    Some(text)
}

#[derive(Clone, Debug)]
pub struct Occurrence {
    pub line: usize,
    pub column: usize,
    pub length: usize,
    pub write: bool,
}

pub fn same(a: &(PathBuf, Symbol), b: &(PathBuf, Symbol)) -> bool {
    a.0 == b.0 && a.1.line == b.1.line && a.1.column == b.1.column && a.1.name == b.1.name
}

fn imported(outline: &Outline, line: usize) -> bool {
    outline.imports.iter().any(|import| matches!(import, symbols::Import::Names { line: at, .. } if *at == line))
}

pub fn occurrences_in(
    workspace: &Workspace,
    path: &Path,
    text: &str,
    target: &(PathBuf, Symbol),
) -> Vec<Occurrence> {
    let name = target.1.name.as_str();
    if !text.contains(name) {
        return Vec::new();
    }
    let Some(outline) = workspace.outline_of(path) else {
        return Vec::new();
    };
    let lines: Vec<&str> = text.lines().collect();
    let mut found = Vec::new();
    for word in &outline.bindings.words {
        if word.name != name || word.role == Role::Skip && !imported(&outline, word.line) {
            continue;
        }
        let (line, column) = (word.line, word.column);
        let cursor = symbols::cursor(lines.get(line).copied().unwrap_or(""), column);
        if let Some(resolved) = workspace.resolve_with(path, &outline, line, &cursor, true)
            && same(&resolved, target)
        {
            found.push(Occurrence {
                line,
                column,
                length: name.chars().count(),
                write: word.write || (resolved.1.line == line && resolved.1.column == column),
            });
        }
    }
    found
}

pub fn renamed(text: &str, found: &[Occurrence], new_name: &str) -> String {
    let mut lines: Vec<String> = text.split('\n').map(str::to_string).collect();
    let mut order: Vec<&Occurrence> = found.iter().collect();
    order.sort_by_key(|o| std::cmp::Reverse((o.line, o.column)));
    for o in order {
        let chars: Vec<char> = lines[o.line].chars().collect();
        let mut changed: String = chars[..o.column].iter().collect();
        changed.push_str(new_name);
        changed.extend(&chars[o.column + o.length..]);
        lines[o.line] = changed;
    }
    lines.join("\n")
}

pub fn unclear_use(workspace: &Workspace, path: &Path, outline: &Outline, target: &(PathBuf, Symbol)) -> Option<usize> {
    let text = (workspace.read)(path)?;
    let lines: Vec<&str> = text.lines().collect();
    let words = &outline.bindings.words;
    words
        .iter()
        .filter(|word| word.name == target.1.name)
        .find(|word| {
            let relevant = match &word.role {
                Role::Member { called: true } => target.1.kind == Kind::Function,
                Role::Label { callee } => {
                    target.1.kind == Kind::Parameter
                        && callee.is_none_or(|callee| target.1.detail.ends_with(&format!(" of {})", words[callee].name)))
                }
                _ => false,
            };
            let cursor = symbols::cursor(lines.get(word.line).copied().unwrap_or(""), word.column);
            relevant && workspace.resolve_with(path, outline, word.line, &cursor, true).is_none()
        })
        .map(|word| word.line)
}

pub fn workspace_files(root: &Path, limit: usize) -> Vec<PathBuf> {
    let mut files = Vec::new();
    let mut pending = vec![root.to_path_buf()];
    let mut visited = 0;
    while let Some(dir) = pending.pop() {
        visited += 1;
        if visited > limit {
            break;
        }
        let Ok(entries) = std::fs::read_dir(&dir) else {
            continue;
        };
        for entry in entries.flatten() {
            let path = entry.path();
            let name = entry.file_name().to_string_lossy().to_string();
            if name.starts_with('.') || name == "target" || name == "node_modules" {
                continue;
            }
            match entry.file_type() {
                Ok(kind) if kind.is_dir() => pending.push(path),
                Ok(kind) if kind.is_file() && name.ends_with(".xe") => {
                    files.push(std::fs::canonicalize(&path).unwrap_or(path));
                    if files.len() >= limit {
                        return files;
                    }
                }
                _ => {}
            }
        }
    }
    files.sort();
    files
}

pub struct Unused {
    pub line: usize,
    pub column: usize,
    pub length: usize,
    pub message: String,
}

pub fn unused(outline: &Outline) -> Vec<Unused> {
    let bindings = &outline.bindings;
    let mut found = Vec::new();
    for (index, binding) in bindings.list.iter().enumerate() {
        let read = bindings
            .words
            .iter()
            .enumerate()
            .any(|(at, word)| word.binding == Some(index) && !word.write && at != binding.word);
        let message = match binding.kind {
            bindings::Kind::Local if !binding.definition && !binding.unpacked && !binding.name.starts_with('_') && !read => {
                format!("'{}' is assigned but never used", binding.name)
            }
            bindings::Kind::Import => {
                let called = bindings
                    .words
                    .iter()
                    .any(|word| word.name == binding.name && word.role == Role::Member { called: true });
                if read || called {
                    continue;
                }
                format!("'{}' is imported but never used", binding.name)
            }
            _ => continue,
        };
        let word = &bindings.words[binding.word];
        found.push(Unused {
            line: word.line,
            column: word.column,
            length: word.name.chars().count(),
            message,
        });
    }
    found
}

pub struct Call {
    pub cursor: Cursor,
    pub line: usize,
    pub argument: usize,
}

pub fn call_at(text: &str, line: usize, column: usize) -> Option<Call> {
    let mut stack: Vec<Option<(usize, usize, usize)>> = Vec::new();
    let lines: Vec<&str> = text.lines().collect();
    let mut quote: Option<(char, bool)> = None;
    for (index, content) in lines.iter().enumerate().take(line + 1) {
        let chars: Vec<char> = content.chars().collect();
        let stop = if index == line { column.min(chars.len()) } else { chars.len() };
        let mut at = 0;
        while at < stop {
            let c = chars[at];
            if let Some((q, triple)) = quote {
                if c == '\\' {
                    at += 2;
                    continue;
                }
                if c == q {
                    if !triple {
                        quote = None;
                    } else if chars.get(at + 1) == Some(&q) && chars.get(at + 2) == Some(&q) {
                        quote = None;
                        at += 3;
                        continue;
                    }
                }
                at += 1;
                continue;
            }
            match c {
                '#' => break,
                '"' | '\'' => {
                    let triple = chars.get(at + 1) == Some(&c) && chars.get(at + 2) == Some(&c);
                    quote = Some((c, triple));
                    at += if triple { 3 } else { 1 };
                    continue;
                }
                '(' => {
                    let mut end = at;
                    while end > 0 && chars[end - 1] == ' ' {
                        end -= 1;
                    }
                    let named = end > 0 && symbols::is_word(chars[end - 1]);
                    stack.push(named.then_some((index, end, 0)));
                }
                '[' | '{' => stack.push(None),
                ')' | ']' | '}' => {
                    stack.pop();
                }
                ',' => {
                    if let Some(Some((_, _, count))) = stack.last_mut() {
                        *count += 1;
                    }
                }
                _ => {}
            }
            at += 1;
        }
        if let Some((_, false)) = quote {
            quote = None;
        }
    }
    let (call_line, end, argument) = stack.last().copied().flatten()?;
    let content = lines.get(call_line).copied().unwrap_or("");
    let cursor = symbols::cursor(content, end.saturating_sub(1));
    Some(Call {
        cursor,
        line: call_line,
        argument,
    })
}

pub fn builtin_params(builtin: Builtin) -> (Vec<String>, String) {
    let signature = builtin.signature();
    let count = signature.max_args.unwrap_or(signature.params.len().max(signature.min_args));
    let mut params: Vec<String> = (0..count)
        .map(|index| {
            let text = shown(&signature.param_type(index)).unwrap_or_else(|| "value".to_string());
            if index >= signature.min_args { format!("{text}?") } else { text }
        })
        .collect();
    if signature.max_args.is_none() {
        params.push("...".to_string());
    }
    let returns = shown(&signature.return_type).unwrap_or_else(|| "value".to_string());
    (params, returns)
}

pub fn distance(a: &str, b: &str) -> usize {
    let a: Vec<char> = a.chars().collect();
    let b: Vec<char> = b.chars().collect();
    let mut previous: Vec<usize> = (0..=b.len()).collect();
    for i in 1..=a.len() {
        let mut current = vec![i; b.len() + 1];
        for j in 1..=b.len() {
            let cost = usize::from(a[i - 1] != b[j - 1]);
            current[j] = (previous[j] + 1).min(current[j - 1] + 1).min(previous[j - 1] + cost);
        }
        previous = current;
    }
    previous[b.len()]
}

pub fn suggestions(name: &str, candidates: impl IntoIterator<Item = String>) -> Vec<String> {
    let limit = (name.chars().count() / 3).max(1);
    let mut close: Vec<(usize, String)> = candidates
        .into_iter()
        .filter(|candidate| candidate != name)
        .map(|candidate| (distance(name, &candidate), candidate))
        .filter(|(d, _)| *d <= limit)
        .collect();
    close.sort();
    close.dedup_by(|a, b| a.1 == b.1);
    close.into_iter().take(3).map(|(_, name)| name).collect()
}

pub fn import_segments(from: &Path, target: &Path) -> Option<Vec<String>> {
    let base = from.parent()?;
    let relative = target.strip_prefix(base).ok()?;
    let mut segments: Vec<String> = relative
        .components()
        .map(|part| part.as_os_str().to_string_lossy().to_string())
        .collect();
    let last = segments.pop()?;
    if last == "index.xe" {
        if segments.is_empty() {
            return None;
        }
    } else {
        segments.push(last.strip_suffix(".xe")?.to_string());
    }
    segments
        .iter()
        .all(|s| !s.is_empty() && s.chars().all(symbols::is_word))
        .then_some(segments)
}

pub fn import_insert_line(outline: &Outline) -> usize {
    outline.imports.iter().map(|import| import.line() + 1).max().unwrap_or(0)
}
