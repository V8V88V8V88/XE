use std::path::{Path, PathBuf};

use crate::ast::{ExpressionKind, Program, Statement, StatementKind};
use crate::builtins::Builtin;
use crate::lexer::Lexer;
use crate::parser::Parser;

pub const KEYWORDS: &[&str] = &[
    "and", "as", "break", "case", "catch", "const", "continue", "elif", "else", "enum", "false", "finally", "for",
    "from", "fun", "global", "if", "import", "in", "lambda", "match", "none", "nonlocal", "not", "or", "pass",
    "repeat", "return", "struct", "test", "times", "true", "try", "while",
];

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Kind {
    Function,
    Method,
    Struct,
    Enum,
    Variant,
    Field,
    Const,
    Variable,
    Parameter,
}

#[derive(Clone, Debug)]
pub struct Symbol {
    pub name: String,
    pub kind: Kind,
    pub line: usize,
    pub column: usize,
    pub detail: String,
    pub docs: String,
    pub scope: Option<(usize, usize)>,
    pub owner: Option<String>,
    pub end_line: usize,
    pub params: Vec<String>,
    pub assigned: bool,
}

impl Symbol {
    pub fn is_top_level(&self) -> bool {
        self.scope.is_none() && self.owner.is_none()
    }
}

#[derive(Clone, Debug)]
pub enum Import {
    Module { segments: Vec<String>, alias: String, line: usize },
    Names { segments: Vec<String>, names: Vec<(String, String)>, line: usize },
}

impl Import {
    pub fn line(&self) -> usize {
        match self {
            Import::Module { line, .. } | Import::Names { line, .. } => *line,
        }
    }
}

#[derive(Clone, Debug, Default)]
pub struct Outline {
    pub symbols: Vec<Symbol>,
    pub imports: Vec<Import>,
    pub shared: Vec<(Option<(usize, usize)>, String)>,
    pub tests: Vec<(usize, String)>,
}

pub struct Target {
    pub path: PathBuf,
    pub line: usize,
    pub column: usize,
    pub length: usize,
}

pub struct Cursor {
    pub word: String,
    pub start: usize,
    pub receiver: Option<String>,
    pub after_dot: bool,
}

pub fn outline(text: &str) -> Option<Outline> {
    let program = std::panic::catch_unwind(|| {
        let tokens = Lexer::new_with_source(text, None).tokenize().ok()?;
        Parser::new(tokens).parse().ok()
    })
    .ok()??;
    Some(Walker::new(text).run(&program))
}

struct Walker<'a> {
    lines: Vec<&'a str>,
    outline: Outline,
}

impl<'a> Walker<'a> {
    fn new(text: &'a str) -> Self {
        Walker {
            lines: text.lines().collect(),
            outline: Outline::default(),
        }
    }

    fn run(mut self, program: &Program) -> Outline {
        self.statements(&program.statements, None, None);
        self.outline
    }

    fn line(&self, line: usize) -> &str {
        self.lines.get(line).copied().unwrap_or("")
    }

    fn push(&mut self, name: &str, kind: Kind, (line, from): (usize, usize), scope: Option<(usize, usize)>, owner: Option<&str>, detail: String) -> usize {
        let column = find_word(self.line(line), from, name).unwrap_or(from);
        let docs = if matches!(kind, Kind::Variable | Kind::Parameter) { String::new() } else { self.docs_above(line) };
        self.outline.symbols.push(Symbol {
            name: name.to_string(),
            kind,
            line,
            column,
            detail,
            docs,
            scope,
            owner: owner.map(str::to_string),
            end_line: line,
            params: Vec::new(),
            assigned: false,
        });
        self.outline.symbols.len() - 1
    }

    fn docs_above(&self, line: usize) -> String {
        let mut docs = Vec::new();
        let mut index = line;
        while index > 0 {
            index -= 1;
            let Some(text) = self.line(index).trim().strip_prefix('#') else {
                break;
            };
            docs.push(text.strip_prefix(' ').unwrap_or(text).to_string());
        }
        docs.reverse();
        docs.join("\n")
    }

    fn header(&self, line: usize) -> String {
        let text = self.line(line).trim();
        text.strip_suffix(':').unwrap_or(text).trim_end().to_string()
    }

    fn block_end(&self, start: usize) -> usize {
        let indent = indentation(self.line(start));
        let mut end = start;
        for index in start + 1..self.lines.len() {
            let text = self.line(index);
            let trimmed = text.trim();
            if trimmed.is_empty() || trimmed.starts_with('#') {
                continue;
            }
            if indentation(text) <= indent {
                break;
            }
            end = index;
        }
        end
    }

    fn known(&self, name: &str, scope: Option<(usize, usize)>) -> bool {
        self.outline
            .symbols
            .iter()
            .any(|symbol| symbol.name == name && symbol.scope == scope && symbol.owner.is_none())
    }

    fn variable(&mut self, name: &str, line: usize, from: usize, scope: Option<(usize, usize)>, assigned: bool) {
        if name == "_" || self.known(name, scope) {
            return;
        }
        let detail = self.line(line).trim().to_string();
        let index = self.push(name, Kind::Variable, (line, from), scope, None, detail);
        self.outline.symbols[index].assigned = assigned;
    }

    fn statements(&mut self, statements: &[Statement], scope: Option<(usize, usize)>, owner: Option<&str>) {
        for statement in statements {
            self.statement(statement, scope, owner);
        }
    }

    fn statement(&mut self, statement: &Statement, scope: Option<(usize, usize)>, owner: Option<&str>) {
        let line = statement.span.line.saturating_sub(1);
        let column = statement.span.column.saturating_sub(1);
        match &statement.kind {
            StatementKind::FunctionDef { name, params, body, variadic, .. } => {
                let mut detail = self.header(line);
                if !self.line(line).trim_end().ends_with(':') {
                    let mut shown = params.clone();
                    if *variadic && let Some(last) = shown.last_mut() {
                        last.insert(0, '*');
                    }
                    detail = format!("fun {name}({})", shown.join(", "));
                }
                let kind = if owner.is_some() { Kind::Method } else { Kind::Function };
                let index = self.push(name, kind, (line, column), scope, owner, detail);
                let end = self.block_end(line);
                self.outline.symbols[index].end_line = end;
                self.outline.symbols[index].params = params.clone();
                let inner = Some((line, end));
                let after_name = find_word(self.line(line), column, name).map_or(column, |at| at + name.len());
                for param in params {
                    let detail = format!("{param} (parameter of {name})");
                    self.push(param, Kind::Parameter, (line, after_name), inner, None, detail);
                }
                self.statements(body, inner, None);
            }
            StatementKind::StructDef { name, fields, methods, .. } => {
                let end = self.block_end(line);
                let detail = if fields.is_empty() {
                    format!("struct {name}")
                } else {
                    format!("struct {name}:\n{}", fields.iter().map(|f| format!("    {f}")).collect::<Vec<_>>().join("\n"))
                };
                let index = self.push(name, Kind::Struct, (line, column), scope, owner, detail);
                self.outline.symbols[index].end_line = end;
                self.outline.symbols[index].params = fields.clone();
                for field in fields {
                    let at = (line + 1..=end)
                        .find(|&index| starts_with_word(self.line(index).trim_start(), field))
                        .unwrap_or(line);
                    let from = if at == line { column } else { 0 };
                    self.push(field, Kind::Field, (at, from), None, Some(name), format!("{name}.{field}"));
                }
                self.statements(methods, scope, Some(name));
            }
            StatementKind::EnumDef { name, variants, methods } => {
                let detail = format!(
                    "enum {name}:\n{}",
                    variants.iter().map(|v| format!("    {}", v.name)).collect::<Vec<_>>().join("\n")
                );
                let index = self.push(name, Kind::Enum, (line, column), scope, owner, detail);
                self.outline.symbols[index].end_line = self.block_end(line);
                for variant in variants {
                    let at = variant.span.line.saturating_sub(1);
                    let from = variant.span.column.saturating_sub(1);
                    let detail = match &variant.fields {
                        Some(fields) => format!("{name}.{}({})", variant.name, fields.join(", ")),
                        None => format!("{name}.{}", variant.name),
                    };
                    let index = self.push(&variant.name, Kind::Variant, (at, from), None, Some(name), detail);
                    self.outline.symbols[index].params = variant.fields.clone().unwrap_or_default();
                }
                self.statements(methods, scope, Some(name));
            }
            StatementKind::Const { name, .. } => {
                let detail = self.line(line).trim().to_string();
                self.push(name, Kind::Const, (line, column), scope, None, detail);
            }
            StatementKind::Assignment { name, .. } => self.variable(name, line, column, scope, true),
            StatementKind::Global { names } | StatementKind::Nonlocal { names } => {
                for name in names {
                    self.outline.shared.push((scope, name.clone()));
                }
            }
            StatementKind::Unpack { targets, .. } => {
                for target in targets {
                    if let ExpressionKind::Identifier(name) = &target.kind {
                        let at = target.span.line.saturating_sub(1);
                        self.variable(name, at, target.span.column.saturating_sub(1), scope, true);
                    }
                }
            }
            StatementKind::For { variables, body, .. } => {
                for name in variables {
                    self.variable(name, line, column, scope, false);
                }
                self.statements(body, scope, None);
            }
            StatementKind::If { then_block, else_block, .. } => {
                self.statements(then_block, scope, None);
                if let Some(block) = else_block {
                    self.statements(block, scope, None);
                }
            }
            StatementKind::While { body, .. } | StatementKind::Repeat { body, .. } => self.statements(body, scope, None),
            StatementKind::Try { body, catch_variable, handler, finally } => {
                self.statements(body, scope, None);
                if let Some(handler) = handler {
                    if let Some(name) = catch_variable {
                        let at = (line..=self.block_end(line).max(line))
                            .find(|&index| self.line(index).trim_start().starts_with("catch"))
                            .unwrap_or(line);
                        self.variable(name, at, 0, scope, false);
                    }
                    self.statements(handler, scope, None);
                }
                if let Some(block) = finally {
                    self.statements(block, scope, None);
                }
            }
            StatementKind::Match { cases, .. } => {
                for case in cases {
                    self.statements(&case.body, scope, None);
                }
            }
            StatementKind::Test { name, body } => {
                self.outline.tests.push((line, name.clone()));
                let inner = Some((line, self.block_end(line)));
                self.statements(body, inner, None);
            }
            StatementKind::Import { module, alias } => {
                let alias = alias.clone().unwrap_or_else(|| module.segments.join("."));
                self.outline.imports.push(Import::Module {
                    segments: module.segments.clone(),
                    alias,
                    line,
                });
            }
            StatementKind::FromImport { module, names } => {
                self.outline.imports.push(Import::Names {
                    segments: module.segments.clone(),
                    names: names.clone(),
                    line,
                });
            }
            _ => {}
        }
    }
}

fn indentation(text: &str) -> usize {
    text.chars().take_while(|c| *c == ' ' || *c == '\t').count()
}

pub fn is_word(c: char) -> bool {
    c.is_alphanumeric() || c == '_'
}

fn starts_with_word(text: &str, word: &str) -> bool {
    text.starts_with(word) && !text[word.len()..].starts_with(is_word)
}

pub fn find_word(line: &str, from: usize, word: &str) -> Option<usize> {
    let chars: Vec<char> = line.chars().collect();
    let target: Vec<char> = word.chars().collect();
    if target.is_empty() {
        return None;
    }
    (from..chars.len()).find(|&start| {
        chars.get(start..start + target.len()) == Some(&target[..])
            && (start == 0 || !is_word(chars[start - 1]))
            && !chars.get(start + target.len()).copied().is_some_and(is_word)
    })
}

pub fn cursor(line: &str, column: usize) -> Cursor {
    let chars: Vec<char> = line.chars().collect();
    let column = column.min(chars.len());
    let mut start = column;
    while start > 0 && is_word(chars[start - 1]) {
        start -= 1;
    }
    let mut end = column;
    while end < chars.len() && is_word(chars[end]) {
        end += 1;
    }
    let word: String = chars[start..end].iter().collect();
    let after_dot = start > 0 && chars[start - 1] == '.';
    let receiver = after_dot.then(|| {
        let mut begin = start - 1;
        while begin > 0 && is_word(chars[begin - 1]) {
            begin -= 1;
        }
        chars[begin..start - 1].iter().collect::<String>()
    });
    Cursor {
        word,
        start,
        receiver: receiver.filter(|r| !r.is_empty()),
        after_dot,
    }
}

pub fn module_path(base: &Path, segments: &[String], exists: &dyn Fn(&Path) -> bool) -> Option<PathBuf> {
    let dir = base.parent().unwrap_or(Path::new("."));
    let mut path = dir.to_path_buf();
    for segment in segments {
        path.push(segment);
    }
    let file = path.with_extension("xe");
    if exists(&file) {
        return Some(file);
    }
    let index = path.join("index.xe");
    exists(&index).then_some(index)
}

pub struct Workspace<'a> {
    pub read: &'a dyn Fn(&Path) -> Option<String>,
    pub cached: &'a dyn Fn(&Path) -> Option<Outline>,
    pub memo: std::cell::RefCell<std::collections::HashMap<PathBuf, Option<Outline>>>,
}

impl<'a> Workspace<'a> {
    pub fn new(read: &'a dyn Fn(&Path) -> Option<String>, cached: &'a dyn Fn(&Path) -> Option<Outline>) -> Self {
        Workspace {
            read,
            cached,
            memo: Default::default(),
        }
    }

    fn exists(&self, path: &Path) -> bool {
        (self.read)(path).is_some()
    }

    pub fn outline_of(&self, path: &Path) -> Option<Outline> {
        if let Some(found) = self.memo.borrow().get(path) {
            return found.clone();
        }
        let found = (self.read)(path).and_then(|text| outline(&text)).or_else(|| (self.cached)(path));
        self.memo.borrow_mut().insert(path.to_path_buf(), found.clone());
        found
    }

    fn module(&self, from: &Path, segments: &[String]) -> Option<(PathBuf, Outline)> {
        let path = module_path(from, segments, &|p| self.exists(p))?;
        let outline = self.outline_of(&path)?;
        Some((path, outline))
    }

    fn imported_outlines(&self, path: &Path, outline: &Outline) -> Vec<(PathBuf, Outline)> {
        outline
            .imports
            .iter()
            .filter_map(|import| match import {
                Import::Module { segments, .. } | Import::Names { segments, .. } => self.module(path, segments),
            })
            .collect()
    }

    pub fn resolve(&self, path: &Path, outline: &Outline, line: usize, cursor: &Cursor) -> Option<(PathBuf, Symbol)> {
        self.resolve_with(path, outline, line, cursor, false)
    }

    pub fn resolve_with(
        &self,
        path: &Path,
        outline: &Outline,
        line: usize,
        cursor: &Cursor,
        strict: bool,
    ) -> Option<(PathBuf, Symbol)> {
        let name = cursor.word.as_str();
        if name.is_empty() {
            return None;
        }
        if let Some(symbol) = outline
            .symbols
            .iter()
            .find(|s| s.line == line && s.column == cursor.start && s.name == name)
        {
            return Some((path.to_path_buf(), symbol.clone()));
        }
        if let Some(receiver) = &cursor.receiver {
            for import in &outline.imports {
                if let Import::Module { segments, alias, .. } = import
                    && alias == receiver
                {
                    let (target, module) = self.module(path, segments)?;
                    let symbol = module.symbols.into_iter().find(|s| s.is_top_level() && s.name == name)?;
                    return Some((target, symbol));
                }
            }
            let mut places = vec![(path.to_path_buf(), outline.clone())];
            places.extend(self.imported_outlines(path, outline));
            let passes: &[bool] = if strict { &[true] } else { &[true, false] };
            for &owned_by_receiver in passes {
                for (target, module) in &places {
                    if let Some(symbol) = module.symbols.iter().find(|s| {
                        s.name == name
                            && s.owner.is_some()
                            && (!owned_by_receiver || s.owner.as_deref() == Some(receiver.as_str()))
                    }) {
                        return Some((target.clone(), symbol.clone()));
                    }
                }
            }
            return None;
        }

        let local = outline
            .symbols
            .iter()
            .filter(|s| s.name == name && s.owner.is_none())
            .filter(|s| s.scope.is_some_and(|(start, end)| start <= line && line <= end))
            .max_by_key(|s| s.scope.map(|(start, _)| start));
        if let Some(symbol) = local {
            return Some((path.to_path_buf(), symbol.clone()));
        }
        if let Some(symbol) = outline.symbols.iter().find(|s| s.is_top_level() && s.name == name) {
            return Some((path.to_path_buf(), symbol.clone()));
        }
        for import in &outline.imports {
            match import {
                Import::Names { segments, names, line: at } => {
                    let on_line = *at == line && names.iter().any(|(original, _)| original == name);
                    let found = if on_line {
                        names.iter().find(|(original, _)| original == name)
                    } else {
                        names.iter().find(|(_, local)| local == name)
                    };
                    if let Some((original, _)) = found {
                        let (target, module) = self.module(path, segments)?;
                        let symbol = module.symbols.into_iter().find(|s| s.is_top_level() && &s.name == original)?;
                        return Some((target, symbol));
                    }
                }
                Import::Module { segments, alias, .. } if alias == name => {
                    let target = module_path(path, segments, &|p| self.exists(p))?;
                    let symbol = Symbol {
                        name: name.to_string(),
                        kind: Kind::Variable,
                        line: 0,
                        column: 0,
                        detail: format!("import {}", segments.join(".")),
                        docs: String::new(),
                        scope: None,
                        owner: None,
                        end_line: 0,
                        params: Vec::new(),
                        assigned: false,
                    };
                    return Some((target, symbol));
                }
                _ => {}
            }
        }
        None
    }

    pub fn definition(&self, path: &Path, outline: &Outline, line: usize, cursor: &Cursor) -> Option<Target> {
        let (target, symbol) = self.resolve(path, outline, line, cursor)?;
        let length = if symbol.line == 0 && symbol.column == 0 && symbol.detail.starts_with("import ") {
            0
        } else {
            symbol.name.chars().count()
        };
        Some(Target {
            path: target,
            line: symbol.line,
            column: symbol.column,
            length,
        })
    }

    pub fn completions(&self, path: &Path, outline: &Outline, line: usize, cursor: &Cursor) -> Vec<Suggestion> {
        let mut items: Vec<Suggestion> = Vec::new();
        let mut add = |item: Suggestion| {
            if !items.iter().any(|existing| existing.name == item.name) {
                items.push(item);
            }
        };
        if cursor.after_dot {
            let Some(receiver) = &cursor.receiver else {
                return Vec::new();
            };
            for import in &outline.imports {
                if let Import::Module { segments, alias, .. } = import
                    && alias == receiver
                {
                    if let Some((_, module)) = self.module(path, segments) {
                        for symbol in module.symbols.iter().filter(|s| s.is_top_level()) {
                            add(Suggestion::from_symbol(symbol));
                        }
                    }
                    return items;
                }
            }
            let mut places = vec![outline.clone()];
            places.extend(self.imported_outlines(path, outline).into_iter().map(|(_, o)| o));
            let enum_named = places
                .iter()
                .any(|o| o.symbols.iter().any(|s| s.kind == Kind::Enum && &s.name == receiver));
            for module in &places {
                for symbol in &module.symbols {
                    let Some(owner) = &symbol.owner else { continue };
                    if enum_named && owner != receiver {
                        continue;
                    }
                    add(Suggestion::from_symbol(symbol));
                }
            }
            return items;
        }

        let mut locals: Vec<&Symbol> = outline
            .symbols
            .iter()
            .filter(|s| s.owner.is_none() && s.scope.is_some_and(|(start, end)| start <= line && line <= end))
            .collect();
        locals.sort_by_key(|s| std::cmp::Reverse(s.scope.map(|(start, _)| start)));
        for symbol in locals {
            add(Suggestion::from_symbol(symbol));
        }
        for symbol in outline.symbols.iter().filter(|s| s.is_top_level()) {
            add(Suggestion::from_symbol(symbol));
        }
        for import in &outline.imports {
            match import {
                Import::Module { alias, segments, .. } => {
                    add(Suggestion::plain(alias, Kind::Variable, format!("import {}", segments.join("."))));
                }
                Import::Names { segments, names, .. } => {
                    let module = self.module(path, segments).map(|(_, o)| o);
                    for (original, local) in names {
                        let found = module
                            .as_ref()
                            .and_then(|m| m.symbols.iter().find(|s| s.is_top_level() && &s.name == original));
                        match found {
                            Some(symbol) => {
                                let mut item = Suggestion::from_symbol(symbol);
                                item.name = local.clone();
                                add(item);
                            }
                            None => add(Suggestion::plain(
                                local,
                                Kind::Variable,
                                format!("from {} import {original}", segments.join(".")),
                            )),
                        }
                    }
                }
            }
        }
        for builtin in Builtin::ALL {
            let signature = builtin.signature();
            let mut item = Suggestion::plain(builtin.name(), Kind::Function, builtin_signature(*builtin));
            item.params = (0..signature.min_args).map(|i| shown_type(&signature.param_type(i))).collect();
            add(item);
        }
        for keyword in KEYWORDS {
            let mut item = Suggestion::plain(keyword, Kind::Variable, String::new());
            item.keyword = true;
            add(item);
        }
        items
    }
}

pub struct Suggestion {
    pub name: String,
    pub kind: Kind,
    pub detail: String,
    pub docs: String,
    pub params: Vec<String>,
    pub keyword: bool,
}

impl Suggestion {
    pub fn from_symbol(symbol: &Symbol) -> Suggestion {
        Suggestion {
            name: symbol.name.clone(),
            kind: symbol.kind,
            detail: symbol.detail.clone(),
            docs: symbol.docs.clone(),
            params: symbol.params.clone(),
            keyword: false,
        }
    }

    fn plain(name: &str, kind: Kind, detail: String) -> Suggestion {
        Suggestion {
            name: name.to_string(),
            kind,
            detail,
            docs: String::new(),
            params: Vec::new(),
            keyword: false,
        }
    }
}

pub fn builtin_signature(builtin: Builtin) -> String {
    let signature = builtin.signature();
    let count = signature.max_args.unwrap_or(signature.params.len().max(signature.min_args));
    let mut params: Vec<String> = (0..count)
        .map(|index| {
            let text = shown_type(&signature.param_type(index));
            if index >= signature.min_args { format!("{text}?") } else { text }
        })
        .collect();
    if signature.max_args.is_none() {
        params.push("...".to_string());
    }
    format!("{}({}) -> {}", builtin.name(), params.join(", "), shown_type(&signature.return_type))
}

fn shown_type(kind: &crate::ast::XeType) -> String {
    match kind {
        crate::ast::XeType::Unknown => "value".to_string(),
        other => other.to_string(),
    }
}
