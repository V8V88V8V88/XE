use std::sync::Arc;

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
    Number(f64),
    String(String),
    FString(Vec<FStringPart>),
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
    None,
    Pass,
    Try,
    Catch,
    Lambda,
    As,

    // Operators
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
    indent_stack: Vec<usize>,
    pending_tokens: Vec<Token>,
    at_line_start: bool,
    delimiter_depth: usize,
}

impl Lexer {
    #[allow(dead_code)]
    pub fn new(source: &str) -> Self {
        Self::new_with_source(source, None)
    }

    pub fn new_with_source(source: &str, source_name: Option<String>) -> Self {
        Self {
            source: source.chars().collect(),
            source_name: source_name.map(Arc::from),
            pos: 0,
            line: 1,
            column: 1,
            indent_stack: vec![0],
            pending_tokens: Vec::new(),
            at_line_start: true,
            delimiter_depth: 0,
        }
    }

    pub fn new_embedded(source: &str, source_name: Option<Arc<str>>, line: usize, column: usize) -> Self {
        Self {
            source: source.chars().collect(),
            source_name,
            pos: 0,
            line,
            column,
            indent_stack: vec![0],
            pending_tokens: Vec::new(),
            at_line_start: false,
            delimiter_depth: 1,
        }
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
            return self.scan_string();
        }

        if (c == 'f' || c == 'F') && self.peek_next() == '"' {
            return self.scan_fstring();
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

        let current_indent = *self.indent_stack.last().unwrap();

        if indent > current_indent {
            self.indent_stack.push(indent);
            return Ok(Some(self.make_token(TokenKind::Indent, self.line, 1)));
        } else if indent < current_indent {
            while self.indent_stack.len() > 1 && *self.indent_stack.last().unwrap() > indent {
                self.indent_stack.pop();
                self.pending_tokens
                    .push(self.make_token(TokenKind::Dedent, self.line, 1));
            }
            if *self.indent_stack.last().unwrap() != indent {
                return Err(XeError::new(
                    XeErrorKind::InvalidIndentation,
                    Some(self.make_span(self.line, 1)),
                ));
            }
            return Ok(self.pending_tokens.pop());
        }

        Ok(None)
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

    fn scan_fstring(&mut self) -> XeResult<Token> {
        let start_line = self.line;
        let start_column = self.column;
        self.advance();
        self.advance();

        let unterminated = |lexer: &Self| {
            XeError::new(
                XeErrorKind::UnterminatedString,
                Some(lexer.make_span(start_line, start_column)),
            )
        };

        let mut parts = Vec::new();
        let mut literal = String::new();
        loop {
            if self.is_at_end() || self.peek() == '\n' || self.peek() == '\r' {
                return Err(unterminated(self));
            }
            match self.peek() {
                '"' => {
                    self.advance();
                    break;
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
                    let (source, spec) = self.scan_fstring_expression(start_line, start_column)?;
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
    ) -> XeResult<(String, Option<String>)> {
        let mut source = String::new();
        let mut depth = 0usize;
        loop {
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

    fn scan_number(&mut self) -> XeResult<Token> {
        let start_column = self.column;
        let mut num_str = String::new();

        while !self.is_at_end() && (self.peek().is_ascii_digit() || self.peek() == '.') {
            num_str.push(self.peek());
            self.advance();
        }

        match num_str.parse::<f64>() {
            Ok(n) if n.is_finite() => Ok(self.make_token(TokenKind::Number(n), self.line, start_column)),
            _ => Err(XeError::new(
                XeErrorKind::InvalidNumber(num_str),
                Some(self.make_span(self.line, start_column)),
            )),
        }
    }

    fn scan_identifier(&mut self) -> XeResult<Token> {
        let start_column = self.column;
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
            "none" => TokenKind::None,
            "pass" => TokenKind::Pass,
            "try" => TokenKind::Try,
            "catch" => TokenKind::Catch,
            "lambda" => TokenKind::Lambda,
            "as" => TokenKind::As,
            _ => TokenKind::Identifier(ident),
        };

        Ok(self.make_token(kind, self.line, start_column))
    }

    fn scan_operator_or_delimiter(&mut self, start_column: usize) -> XeResult<Token> {
        let c = self.peek();
        self.advance();

        let kind = match c {
            '+' => self.with_assign(TokenKind::Plus, TokenKind::PlusEqual),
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
            ':' => TokenKind::Colon,
            ',' => TokenKind::Comma,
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
                if self.peek() == '=' {
                    self.advance();
                    TokenKind::LessEqual
                } else {
                    TokenKind::Less
                }
            }
            '>' => {
                if self.peek() == '=' {
                    self.advance();
                    TokenKind::GreaterEqual
                } else {
                    TokenKind::Greater
                }
            }
            _ => {
                return Err(XeError::new(
                    XeErrorKind::UnexpectedCharacter(c),
                    Some(self.make_span(self.line, start_column)),
                ));
            }
        };

        Ok(self.make_token(kind, self.line, start_column))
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
