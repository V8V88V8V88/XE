use std::collections::{HashMap, HashSet};
use std::ops::Range;

use crate::ast::PlainType;
use crate::lexer::{FStringPart, Lexer, TokenKind};

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Kind {
    Module,
    Import,
    Local,
    Parameter,
    Loop,
    Inner,
}

#[derive(Clone, Debug)]
pub struct Binding {
    pub name: String,
    pub kind: Kind,
    pub word: usize,
    pub lines: Option<(usize, usize)>,
    pub definition: bool,
    pub unpacked: bool,
    pub function: String,
}

#[derive(Clone, PartialEq, Eq, Debug)]
pub enum Role {
    Name,
    Member { called: bool },
    Label { callee: Option<usize> },
    Skip,
}

#[derive(Clone, Debug)]
pub struct Word {
    pub name: String,
    pub line: usize,
    pub column: usize,
    pub role: Role,
    pub binding: Option<usize>,
    pub write: bool,
}

#[derive(Clone, Debug, Default)]
pub struct Bindings {
    pub words: Vec<Word>,
    pub list: Vec<Binding>,
    pub ends: HashMap<usize, usize>,
    pub duplicates: usize,
    at: HashMap<(usize, usize), usize>,
}

impl Bindings {
    pub fn word_at(&self, line: usize, column: usize) -> Option<usize> {
        self.at.get(&(line, column)).copied()
    }

    pub fn of(&self, word: &Word) -> Option<&Binding> {
        word.binding.map(|index| &self.list[index])
    }

    pub fn same_shape(&self, other: &Bindings) -> bool {
        self.words.len() == other.words.len()
            && self.duplicates == other.duplicates
            && self.words.iter().zip(&other.words).all(|(a, b)| {
                a.role == b.role && self.of(a).map(|x| (x.word, x.kind)) == other.of(b).map(|x| (x.word, x.kind))
            })
    }
}

struct Token {
    kind: TokenKind,
    line: usize,
    column: usize,
}

#[derive(Default)]
struct Scope {
    ranges: Vec<Range<usize>>,
    names: HashMap<String, usize>,
    globals: HashSet<String>,
    nonlocals: HashSet<String>,
    hidden: HashSet<String>,
}

#[derive(Clone, Copy)]
struct Place<'a> {
    function: Option<usize>,
    lines: Option<(usize, usize)>,
    name: &'a str,
}

#[derive(Default)]
struct Binder {
    tokens: Vec<Token>,
    pairs: HashMap<usize, usize>,
    opener: Vec<Option<usize>>,
    scopes: Vec<Scope>,
    places: HashMap<String, Vec<usize>>,
    module: HashMap<String, usize>,
    bound: HashMap<usize, usize>,
    skipped: HashSet<usize>,
    foreign: HashSet<usize>,
    c_functions: HashSet<usize>,
    types: HashSet<usize>,
    type_names: HashSet<usize>,
    writes: HashSet<usize>,
    loops: HashSet<usize>,
    list: Vec<Binding>,
    ends: HashMap<usize, usize>,
    duplicates: usize,
}

pub fn bindings(text: &str) -> Bindings {
    let Ok(tokens) = Lexer::new(text).tokenize() else {
        return Bindings::default();
    };
    let mut binder = Binder::default();
    let mut flat = Vec::new();
    flatten(tokens, &mut flat);
    binder.without_foreign_code(flat);
    binder.pair_brackets();
    let top = Place {
        function: None,
        lines: None,
        name: "",
    };
    binder.block(0..binder.tokens.len(), top);
    binder.inner_scopes();
    binder.finish()
}

fn flatten(tokens: Vec<crate::lexer::Token>, out: &mut Vec<Token>) {
    for token in tokens {
        let line = token.span.line.saturating_sub(1);
        let column = token.span.column.saturating_sub(1);
        let TokenKind::FString(parts) = token.kind else {
            out.push(Token { kind: token.kind, line, column });
            continue;
        };
        out.push(Token { kind: TokenKind::String(String::new()), line, column });
        for part in parts {
            let FStringPart::Expression { source, line, column, .. } = part else {
                continue;
            };
            let Ok(inner) = Lexer::new_embedded(&source, None, line, column).tokenize() else {
                continue;
            };
            let inner = inner
                .into_iter()
                .filter(|t| !matches!(t.kind, TokenKind::Eof | TokenKind::Newline | TokenKind::Indent | TokenKind::Dedent))
                .collect();
            out.push(Token { kind: TokenKind::Plus, line, column });
            out.push(Token { kind: TokenKind::LeftParen, line, column });
            flatten(inner, out);
            out.push(Token { kind: TokenKind::RightParen, line, column });
        }
    }
}

fn opens(kind: &TokenKind) -> bool {
    matches!(kind, TokenKind::LeftParen | TokenKind::LeftBracket | TokenKind::LeftBrace)
}

fn closes(kind: &TokenKind) -> bool {
    matches!(kind, TokenKind::RightParen | TokenKind::RightBracket | TokenKind::RightBrace)
}

fn augmented(kind: &TokenKind) -> bool {
    matches!(
        kind,
        TokenKind::PlusEqual
            | TokenKind::MinusEqual
            | TokenKind::StarEqual
            | TokenKind::SlashEqual
            | TokenKind::SlashSlashEqual
            | TokenKind::PercentEqual
            | TokenKind::StarStarEqual
            | TokenKind::AmpersandEqual
            | TokenKind::PipeEqual
            | TokenKind::CaretEqual
            | TokenKind::ShiftLeftEqual
            | TokenKind::ShiftRightEqual
    )
}

impl Binder {
    fn without_foreign_code(&mut self, tokens: Vec<Token>) {
        let mut in_c_header = false;
        let mut depth = 0usize;
        let mut tokens = tokens.into_iter().peekable();
        while let Some(token) = tokens.next() {
            let (line, column) = (token.line, token.column);
            let at = |kind: TokenKind, line: usize| Token { kind, line, column };
            let next = tokens.peek().map(|next| &next.kind);
            match &token.kind {
                TokenKind::Identifier(word) if word == "rust" || word == "c" => match next {
                    Some(TokenKind::Function) => {
                        in_c_header = word == "c";
                        depth = 0;
                        self.foreign.insert(self.tokens.len());
                        if in_c_header {
                            self.c_functions.insert(self.tokens.len());
                        }
                        continue;
                    }
                    Some(TokenKind::Colon) if word == "rust" && matches!(self.tokens.last().map(|t| &t.kind), None | Some(TokenKind::Newline | TokenKind::Dedent)) => {
                        let colon = tokens.next();
                        if !matches!(tokens.peek().map(|next| &next.kind), Some(TokenKind::RustCode(_))) {
                            self.tokens.push(token);
                            self.tokens.extend(colon);
                        }
                        continue;
                    }
                    _ => {}
                },
                TokenKind::RustCode(code) => {
                    let last = line + code.lines().count().saturating_sub(1);
                    self.tokens.push(at(TokenKind::Pass, line));
                    self.tokens.push(at(TokenKind::Pass, last));
                    continue;
                }
                TokenKind::Newline | TokenKind::Eof if in_c_header && depth == 0 => {
                    in_c_header = false;
                    self.tokens.push(at(TokenKind::Colon, line));
                    self.tokens.push(at(TokenKind::Pass, line));
                }
                kind if opens(kind) => depth += 1,
                kind if closes(kind) => depth = depth.saturating_sub(1),
                _ => {}
            }
            self.tokens.push(token);
        }
    }

    fn kind(&self, index: usize) -> &TokenKind {
        self.tokens.get(index).map_or(&TokenKind::Eof, |t| &t.kind)
    }

    fn before(&self, index: usize) -> &TokenKind {
        index.checked_sub(1).map_or(&TokenKind::Newline, |i| self.kind(i))
    }

    fn name(&self, index: usize) -> Option<&str> {
        match self.kind(index) {
            TokenKind::Identifier(name) => Some(name),
            _ => None,
        }
    }

    fn line(&self, index: usize) -> usize {
        self.tokens.get(index).or(self.tokens.last()).map_or(0, |t| t.line)
    }

    fn pair_brackets(&mut self) {
        let mut stack = Vec::new();
        for index in 0..self.tokens.len() {
            if closes(self.kind(index))
                && let Some(open) = stack.pop()
            {
                self.pairs.insert(open, index);
            }
            self.opener.push(stack.last().copied());
            if opens(self.kind(index)) {
                stack.push(index);
            }
        }
    }

    fn next(&self, index: usize) -> usize {
        self.pairs.get(&index).copied().unwrap_or(index) + 1
    }

    fn find(&self, from: usize, end: usize, wanted: impl Fn(&TokenKind) -> bool) -> Option<usize> {
        let mut index = from;
        let mut lambdas = 0;
        while index < end {
            let kind = self.kind(index);
            if *kind == TokenKind::Lambda {
                lambdas += 1;
            } else if *kind == TokenKind::Colon && lambdas > 0 {
                lambdas -= 1;
            } else if wanted(kind) {
                return Some(index);
            }
            index = self.next(index);
        }
        None
    }

    fn statement_end(&self, from: usize, end: usize) -> usize {
        self.find(from, end, |k| {
            matches!(k, TokenKind::Newline | TokenKind::Semicolon | TokenKind::Dedent | TokenKind::Eof)
        })
        .unwrap_or(end)
    }

    fn body(&self, colon: usize, end: usize) -> Range<usize> {
        let mut index = colon + 1;
        if *self.kind(index) != TokenKind::Newline {
            let stop = self
                .find(index, end, |k| matches!(k, TokenKind::Newline | TokenKind::Dedent | TokenKind::Eof))
                .unwrap_or(end);
            return index..stop;
        }
        while *self.kind(index) == TokenKind::Newline {
            index += 1;
        }
        let start = index;
        let mut depth = 0;
        while index < end {
            match self.kind(index) {
                TokenKind::Indent => depth += 1,
                TokenKind::Dedent => {
                    depth -= 1;
                    if depth == 0 {
                        break;
                    }
                }
                _ => {}
            }
            index += 1;
        }
        start..index
    }

    fn last_line(&self, body: &Range<usize>, fallback: usize) -> usize {
        body.clone()
            .rev()
            .find(|&i| !matches!(self.kind(i), TokenKind::Newline | TokenKind::Indent | TokenKind::Dedent | TokenKind::Eof))
            .map_or(fallback, |i| self.line(i))
    }

    fn create(&mut self, index: usize, kind: Kind, lines: Option<(usize, usize)>, function: &str) -> usize {
        let name = self.name(index).unwrap_or_default().to_string();
        self.list.push(Binding {
            name,
            kind,
            word: index,
            lines,
            definition: false,
            unpacked: false,
            function: function.to_string(),
        });
        self.list.len() - 1
    }

    fn place(&mut self, scope: usize, name: &str) {
        let scopes = self.places.entry(name.to_string()).or_default();
        if !scopes.contains(&scope) {
            scopes.push(scope);
        }
    }

    fn scope_at(&self, index: usize, name: &str) -> Option<usize> {
        self.places
            .get(name)?
            .iter()
            .filter_map(|&id| {
                let range = self.scopes[id].ranges.iter().find(|r| r.contains(&index))?;
                Some((range.len(), std::cmp::Reverse(id), id))
            })
            .min()
            .map(|(_, _, id)| id)
    }

    fn resolve(&self, index: usize, name: &str) -> Option<usize> {
        match self.scope_at(index, name) {
            Some(id) => {
                let scope = &self.scopes[id];
                let module = self.module.get(name).copied();
                let hidden = scope.hidden.contains(name) && !scope.globals.contains(name);
                scope.names.get(name).copied().or(module.filter(|_| !hidden))
            }
            None => self.module.get(name).copied(),
        }
    }

    fn declare(&mut self, index: usize, place: Place) -> usize {
        let name = self.name(index).unwrap_or_default().to_string();
        let enclosing = self.scope_at(index, &name);
        let in_loop = enclosing.filter(|id| place.function.is_none_or(|function| *id > function));
        let found = match (in_loop, place.function) {
            (Some(id), _) if self.scopes[id].names.contains_key(&name) => self.scopes[id].names[&name],
            (_, Some(function)) if self.scopes[function].nonlocals.contains(&name) => return usize::MAX,
            (_, Some(function)) if !self.scopes[function].globals.contains(&name) => {
                match self.scopes[function].names.get(&name) {
                    Some(&binding) => binding,
                    None => {
                        let binding = self.create(index, Kind::Local, place.lines, place.name);
                        self.place(function, &name);
                        self.scopes[function].names.insert(name, binding);
                        binding
                    }
                }
            }
            _ => match self.module.get(&name) {
                Some(&binding) => binding,
                None => {
                    let binding = self.create(index, Kind::Module, None, "");
                    self.module.insert(name, binding);
                    binding
                }
            },
        };
        self.bound.insert(index, found);
        found
    }

    fn define(&mut self, index: usize, place: Place) {
        if self.name(index).is_none() {
            return;
        }
        let binding = self.declare(index, place);
        if let Some(binding) = self.list.get_mut(binding)
            && binding.word == index
        {
            binding.definition = true;
        }
        self.writes.insert(index);
    }

    fn scoped(&mut self, words: &[usize], ranges: Vec<Range<usize>>, kind: Kind, lines: (usize, usize), function: &str) -> usize {
        let mut scope = Scope { ranges, ..Scope::default() };
        for &index in words {
            let binding = self.create(index, kind, Some(lines), function);
            if scope.names.insert(self.list[binding].name.clone(), binding).is_some() {
                self.duplicates += 1;
            }
            self.bound.insert(index, binding);
            self.writes.insert(index);
        }
        let id = self.scopes.len();
        for name in scope.names.keys() {
            self.places.entry(name.clone()).or_default().push(id);
        }
        self.scopes.push(scope);
        id
    }

    fn function(&mut self, start: usize, name: &str, params: &[usize], body: Range<usize>) {
        let first = self.line(start);
        let lines = (first, self.last_line(&body, first));
        self.ends.insert(first, lines.1);
        let scope = self.scoped(params, vec![body.clone()], Kind::Parameter, lines, name);
        let mut index = body.start;
        while index < body.end {
            match self.kind(index) {
                TokenKind::Function if self.name(index + 1).is_some() => {
                    index = match self.find(index, body.end, |k| *k == TokenKind::Colon) {
                        Some(colon) => self.body(colon, body.end).end,
                        None => body.end,
                    };
                    continue;
                }
                kind @ (TokenKind::Global | TokenKind::Nonlocal) => {
                    let global = *kind == TokenKind::Global;
                    let stop = self.statement_end(index, body.end);
                    for at in index + 1..stop {
                        if let Some(name) = self.name(at).map(str::to_string) {
                            if global {
                                self.place(scope, &name);
                                self.scopes[scope].globals.insert(name);
                            } else {
                                self.scopes[scope].nonlocals.insert(name);
                            }
                        }
                    }
                    index = stop;
                }
                _ => {}
            }
            index += 1;
        }
        let place = Place {
            function: Some(scope),
            lines: Some(lines),
            name,
        };
        self.block(body, place);
    }

    fn function_def(&mut self, start: usize, end: usize, place: Option<Place>) -> usize {
        let name = self.name(start + 1).unwrap_or_default().to_string();
        match place {
            Some(place) => self.define(start + 1, place),
            None => {
                self.skipped.insert(start + 1);
            }
        }
        let open = start + 2;
        let close = self.next(open) - 1;
        let mut params = Vec::new();
        let mut index = open + 1;
        let mut expected = true;
        while index < close {
            match self.kind(index) {
                TokenKind::Comma => expected = true,
                TokenKind::Star => {}
                TokenKind::Identifier(_) if expected => {
                    params.push(index);
                    expected = false;
                }
                TokenKind::Colon => index = self.type_words(index + 1, close) - 1,
                TokenKind::Lambda => {
                    expected = false;
                    while index < close && *self.kind(index) != TokenKind::Colon {
                        index = self.next(index);
                    }
                }
                _ => expected = false,
            }
            index = self.next(index);
        }
        if self.foreign.contains(&start) {
            self.skipped.extend(params.drain(..));
        }
        if self.c_functions.contains(&start) {
            let header = open..self.find(close, end, |k| *k == TokenKind::Colon).unwrap_or(close);
            self.types.retain(|index| !header.contains(index));
            let types: Vec<usize> = header
                .filter(|&index| matches!(self.before(index), TokenKind::Colon | TokenKind::Arrow))
                .collect();
            self.skipped.extend(types);
        }
        let mut colon = close + 1;
        if *self.kind(colon) == TokenKind::Arrow {
            colon = self.type_words(colon + 1, end);
        }
        if *self.kind(colon) != TokenKind::Colon {
            return self.statement_end(start, end);
        }
        let body = self.body(colon, end);
        let stop = body.end;
        self.function(start, &name, &params, body);
        stop
    }

    fn type_def(&mut self, start: usize, end: usize, place: Option<Place>) -> usize {
        let is_enum = *self.kind(start) != TokenKind::Struct;
        self.type_names.insert(start + 1);
        match place {
            Some(place) => self.define(start + 1, place),
            None => {
                self.skipped.insert(start + 1);
            }
        }
        let body = self.body(start + 2, end);
        let first = self.line(start);
        self.ends.insert(first, self.last_line(&body, first));
        let mut index = body.start;
        while index < body.end {
            match self.kind(index) {
                TokenKind::Function => index = self.function_def(index, body.end, None),
                TokenKind::Struct => index = self.type_def(index, body.end, None),
                TokenKind::Identifier(_) => {
                    let stop = self.statement_end(index, body.end);
                    self.skipped.insert(index);
                    if is_enum {
                        self.variant_words(index, stop);
                    } else if *self.kind(index + 1) == TokenKind::Colon {
                        self.type_words(index + 2, stop);
                    }
                    index = stop;
                }
                _ => index += 1,
            }
        }
        body.end
    }

    fn type_words(&mut self, from: usize, end: usize) -> usize {
        let mut index = from;
        let mut depth = 0;
        while index < end {
            match self.kind(index) {
                TokenKind::LeftBracket => depth += 1,
                TokenKind::RightBracket if depth > 0 => depth -= 1,
                TokenKind::Comma if depth > 0 => {}
                TokenKind::Identifier(name) => {
                    let dotted = *self.before(index) == TokenKind::Dot || *self.kind(index + 1) == TokenKind::Dot;
                    if !dotted && PlainType::ALL.iter().any(|(plain, _)| plain == name) {
                        self.skipped.insert(index);
                    }
                    self.types.insert(index);
                }
                TokenKind::Dot | TokenKind::Or | TokenKind::None | TokenKind::Function => {}
                _ => break,
            }
            index += 1;
        }
        index
    }

    fn variant_words(&mut self, from: usize, end: usize) {
        let mut index = from;
        while index < end {
            if *self.kind(index) == TokenKind::Colon {
                index = self.type_words(index + 1, end);
                continue;
            }
            self.skipped.insert(index);
            index += 1;
        }
    }

    fn targets(&self, from: usize, end: usize, found: &mut Vec<usize>) {
        let mut index = from;
        let mut start = true;
        while index < end {
            let kind = self.kind(index);
            if start && opens(kind) {
                let close = self.next(index) - 1;
                if matches!(self.kind(close + 1), TokenKind::Comma | TokenKind::Equal) || close + 1 >= end {
                    self.targets(index + 1, close, found);
                }
            } else if start && self.name(index).is_some() && (index + 1 >= end || *self.kind(index + 1) == TokenKind::Comma) {
                found.push(index);
            }
            start = *kind == TokenKind::Comma;
            index = self.next(index);
        }
    }

    fn match_block(&mut self, start: usize, end: usize) -> Option<usize> {
        let colon = self.find(start + 1, end, |k| matches!(k, TokenKind::Colon | TokenKind::Newline | TokenKind::Equal))?;
        if *self.kind(colon) != TokenKind::Colon || *self.kind(colon + 1) != TokenKind::Newline {
            return None;
        }
        let body = self.body(colon, end);
        let mut index = body.start;
        while matches!(self.kind(index), TokenKind::Indent | TokenKind::Newline) {
            index += 1;
        }
        (self.name(index) == Some("case")).then_some(colon)
    }

    fn case(&mut self, start: usize, end: usize, place: Place) -> usize {
        self.skipped.insert(start);
        let stop = self
            .find(start + 1, end, |k| matches!(k, TokenKind::Colon | TokenKind::If))
            .unwrap_or(end);
        for index in start + 1..stop {
            if self.name(index).is_none_or(|name| name == "_") {
                if self.name(index).is_some() {
                    self.skipped.insert(index);
                }
                continue;
            }
            let dotted = *self.before(index) == TokenKind::Dot
                || matches!(self.kind(index + 1), TokenKind::Dot | TokenKind::LeftParen | TokenKind::Equal);
            if !dotted {
                let binding = self.declare(index, place);
                if let Some(binding) = self.list.get_mut(binding) {
                    binding.unpacked = true;
                }
                self.writes.insert(index);
            }
        }
        self.find(stop, end, |k| *k == TokenKind::Colon).map_or(end, |colon| colon + 1)
    }

    fn block(&mut self, range: Range<usize>, place: Place) {
        let end = range.end;
        let mut index = range.start;
        while index < end {
            index = self.statement(index, end, place).max(index + 1);
        }
    }

    fn statement(&mut self, start: usize, end: usize, place: Place) -> usize {
        match self.kind(start).clone() {
            TokenKind::Function => self.function_def(start, end, Some(place)),
            TokenKind::Struct => self.type_def(start, end, Some(place)),
            TokenKind::For => {
                self.loops.insert(start);
                let Some(inside) = self.find(start, end, |k| *k == TokenKind::In) else {
                    return self.statement_end(start, end);
                };
                let Some(colon) = self.find(inside, end, |k| *k == TokenKind::Colon) else {
                    return self.statement_end(start, end);
                };
                let words: Vec<usize> = (start + 1..inside).filter(|&i| self.name(i).is_some()).collect();
                let body = self.body(colon, end);
                let stop = body.end;
                let first = self.line(start);
                let lines = (first, self.last_line(&body, first));
                self.scoped(&words, vec![body.clone()], Kind::Loop, lines, place.name);
                if let Some(function) = place.function {
                    let names: Vec<String> = words.iter().filter_map(|&i| self.name(i).map(str::to_string)).collect();
                    for name in names {
                        self.place(function, &name);
                        self.scopes[function].hidden.insert(name);
                    }
                }
                self.block(body, place);
                stop
            }
            TokenKind::Import => {
                let stop = self.statement_end(start, end);
                let alias = (start..stop).find(|&i| *self.kind(i) == TokenKind::As).map(|i| i + 1);
                self.skipped.extend(start..stop);
                self.import(alias.unwrap_or(start + 1));
                stop
            }
            TokenKind::From => {
                let stop = self.statement_end(start, end);
                self.skipped.extend(start..stop);
                let from = (start..stop).find(|&i| *self.kind(i) == TokenKind::Import).unwrap_or(stop);
                for index in from + 1..stop {
                    let last = matches!(self.kind(index + 1), TokenKind::Comma) || index + 1 == stop;
                    if last && self.name(index).is_some() {
                        self.import(index);
                    }
                }
                stop
            }
            TokenKind::Const => {
                self.define(start + 1, place);
                if *self.kind(start + 2) == TokenKind::Colon {
                    self.type_words(start + 3, end);
                }
                self.statement_end(start, end)
            }
            TokenKind::Catch => {
                let stop = self.find(start, end, |k| *k == TokenKind::Colon).unwrap_or(end);
                for index in start + 1..stop {
                    let kind = self.name(index).is_some_and(|n| n.starts_with(|c: char| c.is_ascii_uppercase()));
                    if kind && *self.before(index) == TokenKind::Catch {
                        self.skipped.insert(index);
                    } else if self.name(index).is_some() {
                        let binding = self.declare(index, place);
                        if let Some(binding) = self.list.get_mut(binding) {
                            binding.unpacked = true;
                        }
                        self.writes.insert(index);
                    }
                }
                stop + 1
            }
            TokenKind::If | TokenKind::Elif | TokenKind::While | TokenKind::Repeat | TokenKind::Else | TokenKind::Try | TokenKind::Finally => {
                self.find(start, end, |k| *k == TokenKind::Colon).map_or(end, |colon| colon + 1)
            }
            TokenKind::Identifier(word) => match word.as_str() {
                "test" if matches!(self.kind(start + 1), TokenKind::String(_)) && *self.kind(start + 2) == TokenKind::Colon => {
                    self.skipped.insert(start);
                    let body = self.body(start + 2, end);
                    let stop = body.end;
                    self.function(start, "", &[], body);
                    stop
                }
                "enum" if self.name(start + 1).is_some() && *self.kind(start + 2) == TokenKind::Colon => {
                    self.skipped.insert(start);
                    self.type_def(start, end, Some(place))
                }
                "match" => match self.match_block(start, end) {
                    Some(colon) => {
                        self.skipped.insert(start);
                        let body = self.body(colon, end);
                        let mut index = body.start;
                        while index < body.end {
                            if self.name(index) != Some("case") {
                                index += 1;
                                continue;
                            }
                            let after = self.case(index, body.end, place);
                            let inner = self.body(after - 1, body.end);
                            index = inner.end;
                            self.block(inner, place);
                        }
                        body.end
                    }
                    None => self.simple(start, end, place),
                },
                _ => self.simple(start, end, place),
            },
            kind if opens(&kind) => self.simple(start, end, place),
            TokenKind::Newline | TokenKind::Semicolon | TokenKind::Indent | TokenKind::Dedent => start + 1,
            _ => self.statement_end(start, end),
        }
    }

    fn import(&mut self, index: usize) {
        let Some(name) = self.name(index).map(str::to_string) else {
            return;
        };
        let binding = match self.module.get(&name) {
            Some(&binding) => binding,
            None => {
                let binding = self.create(index, Kind::Import, None, "");
                self.module.insert(name, binding);
                binding
            }
        };
        self.skipped.remove(&index);
        self.bound.insert(index, binding);
    }

    fn simple(&mut self, start: usize, end: usize, place: Place) -> usize {
        let stop = self.statement_end(start, end);
        let Some(equal) = self.find(start, stop, |k| *k == TokenKind::Equal || augmented(k)) else {
            return stop;
        };
        let mut words = Vec::new();
        let typed = self.name(start).is_some() && *self.kind(start + 1) == TokenKind::Colon;
        if typed {
            self.type_words(start + 2, equal);
            words.push(start);
        } else {
            self.targets(start, equal, &mut words);
        }
        let plain = *self.kind(equal) == TokenKind::Equal;
        let unpacked = !typed && (words.len() > 1 || self.next(start) != equal);
        for index in words {
            if self.name(index) == Some("_") && unpacked {
                continue;
            }
            let binding = self.declare(index, place);
            if let Some(binding) = self.list.get_mut(binding) {
                binding.unpacked |= unpacked;
            }
            if plain {
                self.writes.insert(index);
            }
        }
        stop
    }

    fn inner_scopes(&mut self) {
        for index in 0..self.tokens.len() {
            match self.kind(index) {
                TokenKind::Lambda => {
                    let mut colon = index + 1;
                    while !matches!(self.kind(colon), TokenKind::Colon | TokenKind::Eof | TokenKind::Newline) {
                        colon += 1;
                    }
                    let words: Vec<usize> = (index + 1..colon).filter(|&i| self.name(i).is_some()).collect();
                    let stop = self
                        .find(colon + 1, self.tokens.len(), |k| {
                            closes(k)
                                || matches!(
                                    k,
                                    TokenKind::Comma
                                        | TokenKind::Newline
                                        | TokenKind::Semicolon
                                        | TokenKind::Dedent
                                        | TokenKind::Eof
                                        | TokenKind::Colon
                                        | TokenKind::For
                                )
                        })
                        .unwrap_or(self.tokens.len());
                    let lines = (self.line(index), self.line(stop.saturating_sub(1)));
                    self.scoped(&words, std::iter::once(colon + 1..stop).collect(), Kind::Inner, lines, "");
                }
                TokenKind::For if !self.loops.contains(&index) => self.comprehension(index),
                _ => {}
            }
        }
    }

    fn comprehension(&mut self, start: usize) {
        let Some(open) = self.opener[start] else {
            return;
        };
        let close = self.next(open) - 1;
        let mut element = open + 1;
        let mut first = start;
        let mut index = open + 1;
        while index < start {
            match self.kind(index) {
                TokenKind::Comma => element = index + 1,
                TokenKind::For => first = first.min(index),
                _ => {}
            }
            index = self.next(index);
        }
        let Some(inside) = self.find(start, close, |k| *k == TokenKind::In) else {
            return;
        };
        let stop = self.find(first, close, |k| *k == TokenKind::Comma).unwrap_or(close);
        let after = self
            .find(inside + 1, stop, |k| matches!(k, TokenKind::For | TokenKind::If))
            .unwrap_or(stop);
        let words: Vec<usize> = (start + 1..inside).filter(|&i| self.name(i).is_some()).collect();
        let lines = (self.line(open), self.line(close));
        self.scoped(&words, vec![element..first, after..stop], Kind::Inner, lines, "");
    }

    fn finish(mut self) -> Bindings {
        let mut words = Vec::new();
        let mut positions = HashMap::new();
        for index in 0..self.tokens.len() {
            let Some(name) = self.name(index) else { continue };
            let member = *self.before(index) == TokenKind::Dot;
            let label = *self.kind(index + 1) == TokenKind::Equal
                && matches!(self.before(index), TokenKind::LeftParen | TokenKind::Comma)
                && self.opener[index].is_some_and(|open| *self.kind(open) == TokenKind::LeftParen);
            let bound = self.bound.get(&index).copied();
            let role = if self.skipped.contains(&index) {
                Role::Skip
            } else if member {
                Role::Member {
                    called: *self.kind(index + 1) == TokenKind::LeftParen,
                }
            } else if label && bound.is_none() {
                let callee = self.opener[index].and_then(|open| open.checked_sub(1)).filter(|&i| self.name(i).is_some());
                Role::Label {
                    callee: callee.and_then(|i| positions.get(&i).copied()),
                }
            } else {
                Role::Name
            };
            let binding = match role {
                Role::Name if self.types.contains(&index) => {
                    let known = self.resolve(index, name);
                    let named = known.filter(|id| self.type_names.contains(&self.list[*id].word));
                    named.or_else(|| self.module.get(name).copied()).or(known)
                }
                Role::Name => bound.or_else(|| self.resolve(index, name)),
                _ => None,
            };
            positions.insert(index, words.len());
            words.push(Word {
                name: name.to_string(),
                line: self.tokens[index].line,
                column: self.tokens[index].column,
                role,
                binding,
                write: self.writes.contains(&index),
            });
        }
        let at = words.iter().enumerate().map(|(index, word)| ((word.line, word.column), index)).collect();
        for binding in &mut self.list {
            binding.word = positions.get(&binding.word).copied().unwrap_or(0);
        }
        Bindings {
            words,
            list: self.list,
            ends: self.ends,
            duplicates: self.duplicates,
            at,
        }
    }
}
