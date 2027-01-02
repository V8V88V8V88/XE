use std::sync::Arc;

use crate::ast::NumberLiteral;
use crate::error::{Span, XeError, XeErrorKind, XeResult};

#[derive(Debug, Clone, PartialEq)]
pub enum FStringPart {
    Literal(String),
    Expression {
        source: String,
        spec: Option<String>,
        line: usize,
        column: usize,
    },
}

#[derive(Debug, Clone, PartialEq)]
pub enum TokenKind {
    // Literals
    Number(NumberLiteral),
    String(String),
    FString(Vec<FStringPart>),
    RustCode(String),
    True,
    False,

    // Identifiers and keywords
    Identifier(String),
    If,
    Else,
    Elif,
    Function,
    While,
    For,
    In,
    Repeat,
    Times,
    And,
    Or,
    Not,
    Return,
    Break,
    Continue,
    Import,
    From,
    Struct,
    Global,
    Nonlocal,
    None,
    Pass,
    Try,
    Catch,
    Lambda,
    As,
    Finally,
    Const,

    // Operators
    Arrow,
    Plus,
    Minus,
    Star,
    Slash,
    Percent,
    StarStar,
    SlashSlash,
    PlusEqual,
    MinusEqual,
    StarEqual,
    SlashEqual,
    SlashSlashEqual,
    PercentEqual,
    StarStarEqual,
    Equal,
    EqualEqual,
    NotEqual,
    Less,
    Greater,
    LessEqual,
    GreaterEqual,
    Ampersand,
    AmpersandEqual,
    PipeEqual,
    Caret,
    CaretEqual,
    Tilde,
    ShiftLeft,
    ShiftLeftEqual,
    ShiftRight,
    ShiftRightEqual,

    // Delimiters
    LeftParen,
    RightParen,
    LeftBracket,
    RightBracket,
    LeftBrace,
    RightBrace,
    Colon,
    Comma,
    Dot,
    Semicolon,
    Pipe,

    // Structure
    Newline,
    Indent,
    Dedent,
    Eof,
}

#[derive(Debug, Clone)]
pub struct Token {
    pub kind: TokenKind,
    pub span: Span,
}

impl Token {
    pub fn new(kind: TokenKind, line: usize, column: usize) -> Self {
        Self {
            kind,
            span: Span::new(line, column),
        }
    }
}

pub struct Lexer {
    source: Vec<char>,
    source_name: Option<Arc<str>>,
    pos: usize,
    line: usize,
    column: usize,
    indent_stack: Vec<(usize, String)>,
    allow_mixed_tabs: bool,
    pending_tokens: Vec<Token>,
    at_line_start: bool,
    delimiter_depth: usize,
    rust_header: bool,
}

impl Lexer {
    #[allow(dead_code)]
    pub fn new(source: &str) -> Self {
        Self { allow_mixed_tabs: true, ..Self::new_with_source(source, None) }
    }

    pub fn new_with_source(source: &str, source_name: Option<String>) -> Self {
        Self {
            source: source.chars().collect(),
            source_name: source_name.map(Arc::from),
            pos: 0,
            line: 1,
            column: 1,
            indent_stack: vec![(0, String::new())],
            allow_mixed_tabs: false,
            pending_tokens: Vec::new(),
            at_line_start: true,
            delimiter_depth: 0,
            rust_header: false,
        }
    }

    pub fn new_embedded(source: &str, source_name: Option<Arc<str>>, line: usize, column: usize) -> Self {
        Self {
            source: source.chars().collect(),
            source_name,
            pos: 0,
            line,
            column,
            indent_stack: vec![(0, String::new())],
            allow_mixed_tabs: false,
            pending_tokens: Vec::new(),
            at_line_start: false,
            delimiter_depth: 1,
            rust_header: false,
        }
    }

    pub fn tokenize_with_end_lines(&mut self) -> XeResult<Vec<(Token, usize)>> {
        let mut tokens = Vec::new();
        loop {
            let token = self.next_token()?;
            let is_eof = token.kind == TokenKind::Eof;
            let end_line = match token.kind {
                TokenKind::String(_) | TokenKind::FString(_) => self.line,
                TokenKind::RustCode(ref code) => token.span.line + code.lines().count().saturating_sub(1),
                _ => token.span.line,
            };
            tokens.push((token, end_line));
            if is_eof {
                break;
            }
        }
        Ok(tokens)
    }

    pub fn tokenize(&mut self) -> XeResult<Vec<Token>> {
        let mut tokens = Vec::new();

        loop {
            let token = self.next_token()?;
            let is_eof = token.kind == TokenKind::Eof;
            tokens.push(token);
            if is_eof {
                break;
            }
        }

        Ok(tokens)
    }

    fn next_token(&mut self) -> XeResult<Token> {
        // Return pending tokens first (dedents)
        if let Some(token) = self.pending_tokens.pop() {
            return Ok(token);
        }

        // Handle indentation at line start
        if self.at_line_start {
            self.at_line_start = false;
            if let Some(token) = self.handle_indentation()? {
                return Ok(token);
            }
        }

        self.skip_whitespace_same_line();

        if self.is_at_end() {
            // Emit remaining dedents
            while self.indent_stack.len() > 1 {
                self.indent_stack.pop();
                self.pending_tokens
                    .push(Token::new(TokenKind::Dedent, self.line, self.column));
            }
            if let Some(token) = self.pending_tokens.pop() {
                return Ok(token);
            }
            return Ok(self.make_token(TokenKind::Eof, self.line, self.column));
        }

        let c = self.peek();

        // Handle comments
        if c == '#' {
            self.skip_comment();
            return self.next_token();
        }

        // Handle newlines
        if c == '\n' {
            self.advance();
            self.line += 1;
            self.column = 1;
            if self.delimiter_depth > 0 {
                return self.next_token();
            }
            let token = self.make_token(TokenKind::Newline, self.line - 1, 1);
            self.at_line_start = true;
            self.rust_header = false;
            return Ok(token);
        }

        // Handle carriage return
        if c == '\r' {
            self.advance();
            if self.peek() == '\n' {
                self.advance();
            }
            self.line += 1;
            self.column = 1;
            if self.delimiter_depth > 0 {
                return self.next_token();
            }
            let token = self.make_token(TokenKind::Newline, self.line - 1, 1);
            self.at_line_start = true;
            return Ok(token);
        }

        let start_column = self.column;

        // String literals
        if c == '"' {
            if self.peek_next() == '"' && self.peek_at(2) == '"' {
                return self.scan_triple_string();
            }
            return self.scan_string();
        }

        if (c == 'f' || c == 'F') && self.peek_next() == '"' {
            let triple = self.peek_at(2) == '"' && self.peek_at(3) == '"';
            return self.scan_fstring(triple);
        }

        // Numbers
        if c.is_ascii_digit() {
            return self.scan_number();
        }

        // Identifiers and keywords
        if c.is_alphabetic() || c == '_' {
            return self.scan_identifier();
        }

        // Operators and delimiters
        self.scan_operator_or_delimiter(start_column)
    }

    fn handle_indentation(&mut self) -> XeResult<Option<Token>> {
        let mut indent = 0;
        let start = self.pos;
        while !self.is_at_end() {
            match self.peek() {
                ' ' => {
                    indent += 1;
                    self.advance();
                }
                '\t' => {
                    indent += 4;
                    self.advance();
                }
                _ => break,
            }
        }

        // Skip empty lines and comment-only lines
        if self.peek() == '\n' || self.peek() == '\r' || self.peek() == '#' || self.is_at_end() {
            return Ok(None);
        }

        let written: String = self.source[start..self.pos].iter().collect();
        let (current_indent, current) = self.indent_stack.last().expect("the first level never ends");
        if indent > *current_indent {
            let mixed = !written.starts_with(current.as_str());
            self.check_tabs(mixed, &written)?;
            self.indent_stack.push((indent, written));
            return Ok(Some(self.make_token(TokenKind::Indent, self.line, 1)));
        }
        if !self.indent_stack.iter().any(|(level, _)| *level == indent) {
            let levels: Vec<String> = self.indent_stack.iter().map(|(level, _)| level.to_string()).collect();
            let (last, others) = levels.split_last().expect("the first level never ends");
            let around = if others.is_empty() { last.clone() } else { format!("{} or {last}", others.join(", ")) };
            let why = format!("this line is indented by {indent}, but the blocks around it by {around}");
            return Err(XeError::new(XeErrorKind::InvalidIndentation(why), Some(self.make_span(self.line, 1))));
        }
        while self.indent_stack.last().is_some_and(|(level, _)| *level > indent) {
            self.indent_stack.pop();
            self.pending_tokens.push(self.make_token(TokenKind::Dedent, self.line, 1));
        }
        let mixed = self.indent_stack.last().is_some_and(|(_, current)| *current != written);
        self.check_tabs(mixed, &written)?;
        Ok(self.pending_tokens.pop())
    }

    fn check_tabs(&self, mixed: bool, written: &str) -> XeResult<()> {
        if !mixed || self.allow_mixed_tabs {
            return Ok(());
        }
        let describe = |text: &str| match (text.contains('\t'), text.contains(' ')) {
            (true, false) => "tabs",
            (false, _) => "spaces",
            (true, true) => "a mix of tabs and spaces",
        };
        let known = self.indent_stack.last().map_or("spaces", |(_, current)| describe(current));
        let why = match describe(written) {
            here if here == known => "tabs and spaces are in a different order than in the lines above".to_string(),
            here => format!("this line starts with {here}, but the block around it with {known}"),
        };
        let why = format!("{why}; run 'xe fmt' to use spaces everywhere");
        Err(XeError::new(XeErrorKind::InvalidIndentation(why), Some(self.make_span(self.line, 1))))
    }

    fn scan_string(&mut self) -> XeResult<Token> {
        let start_line = self.line;
        let start_column = self.column;
        self.advance(); // consume opening quote

        let mut value = String::new();
        while !self.is_at_end() && self.peek() != '"' {
            if self.peek() == '\n' {
                return Err(XeError::new(
                    XeErrorKind::UnterminatedString,
                    Some(self.make_span(start_line, start_column)),
                ));
            }
            if self.peek() == '\\' {
                self.scan_escape(&mut value, start_line, start_column)?;
            } else {
                value.push(self.peek());
            }
            self.advance();
        }

        if self.is_at_end() {
            return Err(XeError::new(
                XeErrorKind::UnterminatedString,
                Some(self.make_span(start_line, start_column)),
            ));
        }

        self.advance(); // consume closing quote
        Ok(self.make_token(TokenKind::String(value), start_line, start_column))
    }

    fn at_triple_quote(&self) -> bool {
        self.peek() == '"' && self.peek_next() == '"' && self.peek_at(2) == '"'
    }

    fn advance_line_break(&mut self) {
        if self.peek() == '\r' && self.peek_next() == '\n' {
            self.advance();
        }
        self.advance();
        self.line += 1;
        self.column = 1;
    }

    fn scan_triple_string(&mut self) -> XeResult<Token> {
        let start_line = self.line;
        let start_column = self.column;
        self.advance();
        self.advance();
        self.advance();

        let mut value = String::new();
        loop {
            if self.is_at_end() {
                return Err(XeError::new(
                    XeErrorKind::UnterminatedString,
                    Some(self.make_span(start_line, start_column)),
                ));
            }
            if self.at_triple_quote() {
                self.advance();
                self.advance();
                self.advance();
                break;
            }
            match self.peek() {
                '\n' | '\r' => {
                    value.push('\n');
                    self.advance_line_break();
                }
                '\\' if matches!(self.peek_next(), '\n' | '\r') => {
                    self.advance();
                    self.advance_line_break();
                }
                '\\' => {
                    self.scan_escape(&mut value, start_line, start_column)?;
                    self.advance();
                }
                c => {
                    value.push(c);
                    self.advance();
                }
            }
        }

        Ok(self.make_token(TokenKind::String(value), start_line, start_column))
    }

    fn scan_escape(&mut self, value: &mut String, start_line: usize, start_column: usize) -> XeResult<()> {
        self.advance();
        if self.is_at_end() || self.peek() == '\n' || self.peek() == '\r' {
            return Err(XeError::new(
                XeErrorKind::UnterminatedString,
                Some(self.make_span(start_line, start_column)),
            ));
        }
        match self.peek() {
            'n' => value.push('\n'),
            't' => value.push('\t'),
            'r' => value.push('\r'),
            '\\' => value.push('\\'),
            '"' => value.push('"'),
            '\'' => value.push('\''),
            '0' => value.push('\0'),
            'x' => value.push(self.scan_code_point(2)?),
            'u' => value.push(self.scan_code_point(4)?),
            other => {
                return Err(XeError::new(
                    XeErrorKind::InvalidOperation(format!(
                        "unknown escape '\\{other}' in text; use '\\\\' for a backslash"
                    )),
                    Some(self.make_span(self.line, self.column - 1)),
                ));
            }
        }
        Ok(())
    }

    /// Reads the hex digits of `\xHH` or `\uHHHH`, leaving the last digit for the caller to consume.
    fn scan_code_point(&mut self, digits: usize) -> XeResult<char> {
        let escape = self.peek();
        let span = self.make_span(self.line, self.column - 1);
        let mut hex = String::new();
        for _ in 0..digits {
            if !self.peek_next().is_ascii_hexdigit() {
                break;
            }
            self.advance();
            hex.push(self.peek());
        }
        let invalid = |message: String| XeError::new(XeErrorKind::InvalidOperation(message), Some(span.clone()));
        if hex.len() != digits {
            return Err(invalid(format!(
                "'\\{escape}' must be followed by {digits} hex digits"
            )));
        }
        let code = u32::from_str_radix(&hex, 16).unwrap_or(0);
        char::from_u32(code).ok_or_else(|| invalid(format!("'\\u{hex}' is not a valid character")))
    }

    fn scan_fstring(&mut self, triple: bool) -> XeResult<Token> {
        let start_line = self.line;
        let start_column = self.column;
        self.advance();
        self.advance();
        if triple {
            self.advance();
            self.advance();
        }

        let unterminated = |lexer: &Self| {
            XeError::new(
                XeErrorKind::UnterminatedString,
                Some(lexer.make_span(start_line, start_column)),
            )
        };

        let mut parts = Vec::new();
        let mut literal = String::new();
        loop {
            if self.is_at_end() || (!triple && matches!(self.peek(), '\n' | '\r')) {
                return Err(unterminated(self));
            }
            if triple && self.at_triple_quote() {
                self.advance();
                self.advance();
                self.advance();
                break;
            }
            match self.peek() {
                '"' if !triple => {
                    self.advance();
                    break;
                }
                '\n' | '\r' => {
                    literal.push('\n');
                    self.advance_line_break();
                }
                '\\' if triple && matches!(self.peek_next(), '\n' | '\r') => {
                    self.advance();
                    self.advance_line_break();
                }
                '\\' => {
                    self.scan_escape(&mut literal, start_line, start_column)?;
                    self.advance();
                }
                '{' if self.peek_next() == '{' => {
                    literal.push('{');
                    self.advance();
                    self.advance();
                }
                '}' if self.peek_next() == '}' => {
                    literal.push('}');
                    self.advance();
                    self.advance();
                }
                '}' => {
                    return Err(XeError::new(
                        XeErrorKind::Syntax(
                            "single '}' is not allowed in an f-string; use '}}' for a literal brace".to_string(),
                        ),
                        Some(self.make_span(self.line, self.column)),
                    ));
                }
                '{' => {
                    if !literal.is_empty() {
                        parts.push(FStringPart::Literal(std::mem::take(&mut literal)));
                    }
                    let brace_column = self.column;
                    self.advance();
                    let line = self.line;
                    let column = self.column;
                    let (source, spec) = self.scan_fstring_expression(start_line, start_column, triple)?;
                    if source.trim().is_empty() {
                        return Err(XeError::new(
                            XeErrorKind::Syntax("empty expression in f-string".to_string()),
                            Some(self.make_span(line, brace_column)),
                        ));
                    }
                    parts.push(FStringPart::Expression { source, spec, line, column });
                }
                c => {
                    literal.push(c);
                    self.advance();
                }
            }
        }
        if !literal.is_empty() {
            parts.push(FStringPart::Literal(literal));
        }

        Ok(self.make_token(TokenKind::FString(parts), start_line, start_column))
    }

    fn scan_fstring_expression(
        &mut self,
        start_line: usize,
        start_column: usize,
        triple: bool,
    ) -> XeResult<(String, Option<String>)> {
        let mut source = String::new();
        let mut depth = 0usize;
        loop {
            if triple && matches!(self.peek(), '\n' | '\r') {
                return Err(XeError::new(
                    XeErrorKind::Syntax("an expression in an f-string must be on one line".to_string()),
                    Some(self.make_span(self.line, self.column)),
                ));
            }
            if self.is_at_end() || self.peek() == '\n' || self.peek() == '\r' {
                return Err(XeError::new(
                    XeErrorKind::UnterminatedString,
                    Some(self.make_span(start_line, start_column)),
                ));
            }
            let c = self.peek();
            match c {
                '"' => {
                    source.push(c);
                    self.advance();
                    while !self.is_at_end() && self.peek() != '"' && self.peek() != '\n' {
                        if self.peek() == '\\' {
                            source.push('\\');
                            self.advance();
                            if self.is_at_end() || self.peek() == '\n' {
                                break;
                            }
                        }
                        source.push(self.peek());
                        self.advance();
                    }
                    if self.peek() != '"' {
                        return Err(XeError::new(
                            XeErrorKind::UnterminatedString,
                            Some(self.make_span(start_line, start_column)),
                        ));
                    }
                    source.push('"');
                    self.advance();
                    continue;
                }
                '(' | '[' | '{' => depth += 1,
                ')' | ']' => depth = depth.saturating_sub(1),
                '}' if depth > 0 => depth -= 1,
                '}' => {
                    self.advance();
                    return Ok((source, None));
                }
                ':' if depth == 0 => {
                    self.advance();
                    let spec = self.scan_fstring_spec(start_line, start_column)?;
                    return Ok((source, spec));
                }
                _ => {}
            }
            source.push(c);
            self.advance();
        }
    }

    fn scan_fstring_spec(&mut self, start_line: usize, start_column: usize) -> XeResult<Option<String>> {
        let mut spec = String::new();
        loop {
            if self.is_at_end() || self.peek() == '\n' || self.peek() == '\r' {
                return Err(XeError::new(
                    XeErrorKind::UnterminatedString,
                    Some(self.make_span(start_line, start_column)),
                ));
            }
            let problem = match self.peek() {
                '}' => {
                    self.advance();
                    return Ok(if spec.is_empty() { None } else { Some(spec) });
                }
                '{' => "nested fields in format specifications like {x:{width}} are not supported",
                '"' => "missing '}' after the format specification in f-string",
                '\\' => "backslashes are not allowed in f-string format specifications",
                c => {
                    spec.push(c);
                    self.advance();
                    continue;
                }
            };
            return Err(XeError::new(
                XeErrorKind::Syntax(problem.to_string()),
                Some(self.make_span(self.line, self.column)),
            ));
        }
    }

    /// Numbers: `42`, `1_000_000`, `3.14`, `1e-9`, `2.5E3`, `0x1F`, `0o17` and `0b101`.
    /// Whole numbers without `.` or an exponent are 64-bit integers.
    fn scan_number(&mut self) -> XeResult<Token> {
        let start_column = self.column;
        let mut text = String::new();
        let radix = match (self.peek(), self.peek_next().to_ascii_lowercase()) {
            ('0', 'x') => 16,
            ('0', 'o') => 8,
            ('0', 'b') => 2,
            _ => 10,
        };
        if radix != 10 {
            text.push(self.peek());
            text.push(self.peek_next());
            self.advance();
            self.advance();
        }
        let mut is_float = false;
        loop {
            let c = self.peek();
            if c.is_digit(radix) || c == '_' {
                text.push(c);
                self.advance();
            } else if radix == 10 && c == '.' && !is_float && !text.contains(['e', 'E']) {
                is_float = true;
                text.push(c);
                self.advance();
            } else if radix == 10 && (c == 'e' || c == 'E') && !text.contains(['e', 'E']) {
                let after = self.peek_next();
                let signed = (after == '+' || after == '-')
                    && self.source.get(self.pos + 2).is_some_and(|d| d.is_ascii_digit());
                if !after.is_ascii_digit() && !signed {
                    break;
                }
                is_float = true;
                text.push(c);
                self.advance();
                if signed {
                    text.push(self.peek());
                    self.advance();
                }
            } else {
                break;
            }
        }
        while self.peek().is_alphanumeric() || self.peek() == '_' {
            text.push(self.peek());
            self.advance();
        }

        let invalid = |lexer: &Self, text: String| {
            Err(XeError::new(
                XeErrorKind::InvalidNumber(text),
                Some(lexer.make_span(lexer.line, start_column)),
            ))
        };
        let digits = if radix == 10 { &text[..] } else { &text[2..] };
        let misplaced_underscore = digits.starts_with('_')
            || digits.ends_with('_')
            || digits.contains("__")
            || digits.contains("_.")
            || digits.contains("._")
            || digits.contains("_e")
            || digits.contains("_E")
            || digits.contains("e_")
            || digits.contains("E_");
        if digits.is_empty() || misplaced_underscore {
            return invalid(self, text);
        }
        let clean = digits.replace('_', "");
        let literal = if is_float {
            match clean.parse::<f64>() {
                Ok(n) if n.is_finite() => NumberLiteral::Float(n),
                _ => return invalid(self, text),
            }
        } else {
            match i64::from_str_radix(&clean, radix) {
                Ok(n) => NumberLiteral::Int(n),
                Err(e) if matches!(e.kind(), std::num::IntErrorKind::PosOverflow) => {
                    return Err(XeError::new(
                        XeErrorKind::Syntax(format!(
                            "the whole number {text} does not fit in 64 bits; write it with an exponent, like 1e20, for an approximate number"
                        )),
                        Some(self.make_span(self.line, start_column)),
                    ));
                }
                Err(_) => return invalid(self, text),
            }
        };
        Ok(self.make_token(TokenKind::Number(literal), self.line, start_column))
    }

    fn starts_rust_header(&self) -> bool {
        let before = self.source[..self.pos].iter().rev();
        if before.take_while(|c| !matches!(c, '\n' | '\r')).any(|c| !matches!(c, ' ' | '\t')) {
            return false;
        }
        let rest = &self.source[self.pos..];
        let line: String = rest.iter().take_while(|c| !matches!(c, '\n' | '\r')).collect();
        let Some(after) = line.strip_prefix("rust") else {
            return false;
        };
        let after_word = after.trim_start_matches([' ', '\t']);
        if let Some(rest) = after_word.strip_prefix(':') {
            let rest = rest.trim_start();
            return rest.is_empty() || rest.starts_with('#');
        }
        after_word.len() < after.len()
            && ["function", "fun", "fn"]
                .iter()
                .any(|word| after_word.strip_prefix(word).is_some_and(|rest| rest.starts_with([' ', '\t'])))
    }

    fn rust_code(&mut self) -> Token {
        while matches!(self.peek(), ' ' | '\t') && !self.is_at_end() {
            self.advance();
        }
        let (start_line, start_column) = (self.line, self.column);
        let mut rest = String::new();
        while !self.is_at_end() && !matches!(self.peek(), '\n' | '\r') {
            rest.push(self.peek());
            self.advance();
        }
        if !rest.is_empty() && !(rest.starts_with('#') && !rest.starts_with("#[")) {
            return self.make_token(TokenKind::RustCode(rest.trim_end().to_string()), start_line, start_column);
        }

        let outer = self.indent_stack.last().map_or(0, |(level, _)| *level);
        let (mut code, mut blank) = (String::new(), String::new());
        let mut first_line = None;
        let mut pos = self.pos;
        let mut line = self.line;
        while pos < self.source.len() {
            pos += if self.source[pos] == '\r' && self.source.get(pos + 1) == Some(&'\n') { 2 } else { 1 };
            line += 1;
            let text: String = self.source[pos..].iter().take_while(|c| !matches!(c, '\n' | '\r')).collect();
            let end = pos + text.chars().count();
            let written = text.trim_start_matches([' ', '\t']);
            let indent: usize = text[..text.len() - written.len()].chars().map(|c| if c == '\t' { 4 } else { 1 }).sum();
            if written.is_empty() {
                if first_line.is_some() {
                    blank.push_str(&text);
                    blank.push('\n');
                }
            } else if indent > outer {
                first_line.get_or_insert(line);
                code.push_str(&std::mem::take(&mut blank));
                code.push_str(&text);
                code.push('\n');
                self.pos = end;
                self.line = line;
                self.column = text.chars().count() + 1;
            } else {
                break;
            }
            pos = end;
        }
        code.pop();
        self.make_token(TokenKind::RustCode(code), first_line.unwrap_or(start_line), 1)
    }

    fn scan_identifier(&mut self) -> XeResult<Token> {
        let start_column = self.column;
        self.rust_header |= self.delimiter_depth == 0 && self.peek() == 'r' && self.starts_rust_header();
        let mut ident = String::new();

        // Only alphabetic characters, ASCII digits and '_' so every identifier is also valid in Rust.
        while !self.is_at_end()
            && (self.peek().is_alphabetic() || self.peek().is_ascii_digit() || self.peek() == '_')
        {
            ident.push(self.peek());
            self.advance();
        }

        let kind = match ident.as_str() {
            "if" => TokenKind::If,
            "else" => TokenKind::Else,
            "elif" => TokenKind::Elif,
            // Support `function`, `fun`, and `fn`.
            "function" | "fun" | "fn" => TokenKind::Function,
            "while" => TokenKind::While,
            "for" => TokenKind::For,
            "in" => TokenKind::In,
            "repeat" => TokenKind::Repeat,
            "times" => TokenKind::Times,
            "and" => TokenKind::And,
            "or" => TokenKind::Or,
            "not" => TokenKind::Not,
            "true" => TokenKind::True,
            "false" => TokenKind::False,
            "return" => TokenKind::Return,
            "break" => TokenKind::Break,
            "continue" => TokenKind::Continue,
            "import" => TokenKind::Import,
            "from" => TokenKind::From,
            "struct" => TokenKind::Struct,
            "global" => TokenKind::Global,
            "nonlocal" => TokenKind::Nonlocal,
            "none" => TokenKind::None,
            "pass" => TokenKind::Pass,
            "try" => TokenKind::Try,
            "catch" => TokenKind::Catch,
            "lambda" => TokenKind::Lambda,
            "as" => TokenKind::As,
            "finally" => TokenKind::Finally,
            "const" => TokenKind::Const,
            _ => TokenKind::Identifier(ident),
        };

        Ok(self.make_token(kind, self.line, start_column))
    }

    fn scan_operator_or_delimiter(&mut self, start_column: usize) -> XeResult<Token> {
        let c = self.peek();
        let line = self.line;
        self.advance();

        let kind = match c {
            '+' => self.with_assign(TokenKind::Plus, TokenKind::PlusEqual),
            '-' if self.peek() == '>' => {
                self.advance();
                TokenKind::Arrow
            }
            '-' => self.with_assign(TokenKind::Minus, TokenKind::MinusEqual),
            '*' => {
                if self.peek() == '*' {
                    self.advance();
                    self.with_assign(TokenKind::StarStar, TokenKind::StarStarEqual)
                } else {
                    self.with_assign(TokenKind::Star, TokenKind::StarEqual)
                }
            }
            '/' => {
                if self.peek() == '/' {
                    self.advance();
                    self.with_assign(TokenKind::SlashSlash, TokenKind::SlashSlashEqual)
                } else {
                    self.with_assign(TokenKind::Slash, TokenKind::SlashEqual)
                }
            }
            '%' => self.with_assign(TokenKind::Percent, TokenKind::PercentEqual),
            '(' => {
                self.delimiter_depth += 1;
                TokenKind::LeftParen
            }
            ')' => {
                if self.delimiter_depth > 0 {
                    self.delimiter_depth -= 1;
                }
                TokenKind::RightParen
            }
            '[' => {
                self.delimiter_depth += 1;
                TokenKind::LeftBracket
            }
            ']' => {
                if self.delimiter_depth > 0 {
                    self.delimiter_depth -= 1;
                }
                TokenKind::RightBracket
            }
            '{' => {
                self.delimiter_depth += 1;
                TokenKind::LeftBrace
            }
            '}' => {
                if self.delimiter_depth > 0 {
                    self.delimiter_depth -= 1;
                }
                TokenKind::RightBrace
            }
            ':' => {
                if self.rust_header && self.delimiter_depth == 0 {
                    self.rust_header = false;
                    let code = self.rust_code();
                    self.pending_tokens.push(code);
                }
                TokenKind::Colon
            }
            '|' => self.with_assign(TokenKind::Pipe, TokenKind::PipeEqual),
            '&' => self.with_assign(TokenKind::Ampersand, TokenKind::AmpersandEqual),
            '^' => self.with_assign(TokenKind::Caret, TokenKind::CaretEqual),
            '~' => TokenKind::Tilde,
            ',' => TokenKind::Comma,
            ';' => TokenKind::Semicolon,
            '.' => TokenKind::Dot,
            '=' => {
                if self.peek() == '=' {
                    self.advance();
                    TokenKind::EqualEqual
                } else {
                    TokenKind::Equal
                }
            }
            '!' if self.peek() == '=' => {
                self.advance();
                TokenKind::NotEqual
            }
            '<' => {
                if self.peek() == '<' {
                    self.advance();
                    self.with_assign(TokenKind::ShiftLeft, TokenKind::ShiftLeftEqual)
                } else {
                    self.with_assign(TokenKind::Less, TokenKind::LessEqual)
                }
            }
            '>' => {
                if self.peek() == '>' {
                    self.advance();
                    self.with_assign(TokenKind::ShiftRight, TokenKind::ShiftRightEqual)
                } else {
                    self.with_assign(TokenKind::Greater, TokenKind::GreaterEqual)
                }
            }
            _ => {
                return Err(XeError::new(
                    XeErrorKind::UnexpectedCharacter(c),
                    Some(self.make_span(self.line, start_column)),
                ));
            }
        };

        Ok(self.make_token(kind, line, start_column))
    }

    /// Returns `assign` and consumes the '=' when one follows, otherwise returns `plain`.
    fn with_assign(&mut self, plain: TokenKind, assign: TokenKind) -> TokenKind {
        if self.peek() == '=' {
            self.advance();
            assign
        } else {
            plain
        }
    }

    fn skip_whitespace_same_line(&mut self) {
        while !self.is_at_end() && (self.peek() == ' ' || self.peek() == '\t') {
            self.advance();
        }
    }

    fn skip_comment(&mut self) {
        while !self.is_at_end() && self.peek() != '\n' {
            self.advance();
        }
    }

    fn peek(&self) -> char {
        self.source.get(self.pos).copied().unwrap_or('\0')
    }

    fn peek_next(&self) -> char {
        self.source.get(self.pos + 1).copied().unwrap_or('\0')
    }

    fn peek_at(&self, offset: usize) -> char {
        self.source.get(self.pos + offset).copied().unwrap_or('\0')
    }

    fn advance(&mut self) {
        if !self.is_at_end() {
            self.pos += 1;
            self.column += 1;
        }
    }

    fn is_at_end(&self) -> bool {
        self.pos >= self.source.len()
    }

    fn make_span(&self, line: usize, column: usize) -> Span {
        match &self.source_name {
            Some(source_name) => Span::with_source(line, column, Arc::clone(source_name)),
            None => Span::new(line, column),
        }
    }

    fn make_token(&self, kind: TokenKind, line: usize, column: usize) -> Token {
        Token {
            kind,
            span: self.make_span(line, column),
        }
    }
}
