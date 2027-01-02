use crate::ast::*;
use crate::error::{Span, XeError, XeErrorKind, XeResult};
use crate::foreign::{CKind, CType};
use crate::lexer::{FStringPart, Lexer, Token, TokenKind};

pub struct Parser {
    tokens: Vec<Token>,
    pos: usize,
    depth: usize,
    unpack_counter: usize,
    c_types: Option<Vec<CType>>,
}

enum LoopTarget {
    Name(String),
    Group(Vec<LoopTarget>, Span),
}

type FunctionHead = (String, Vec<String>, Vec<Expression>, bool, Signature);

type UnpackGroup = (String, Vec<LoopTarget>, Span);

struct CatchClause {
    kind: Option<String>,
    variable: Option<String>,
    body: Vec<Statement>,
    span: Span,
}

const MAX_DEPTH: usize = 1000;

impl Parser {
    pub fn new(tokens: Vec<Token>) -> Self {
        Self {
            tokens,
            pos: 0,
            depth: 0,
            unpack_counter: 0,
            c_types: None,
        }
    }

    pub fn parse(&mut self) -> XeResult<Program> {
        let mut statements = Vec::new();

        while !self.is_at_end() {
            self.skip_newlines();
            if self.is_at_end() {
                break;
            }
            statements.push(self.parse_statement()?);
        }

        Ok(Program { statements })
    }

    fn parse_statement(&mut self) -> XeResult<Statement> {
        let span = self.current_span();
        let inline = matches!(self.previous_kind(), Some(TokenKind::Colon | TokenKind::Semicolon));
        let own_line_error = |word: String, span: Span| {
            XeError::new(XeErrorKind::Syntax(format!("'{word}' must start on its own line")), Some(span))
        };

        if inline && self.starts_compound_statement() {
            let word = match self.peek_kind() {
                TokenKind::Identifier(word) => word.clone(),
                other => format_token_kind(other).to_string(),
            };
            return Err(own_line_error(word, span));
        }

        match self.peek_kind() {
            TokenKind::Indent => {
                let message = "this line is indented more than the line above it, but no block starts here";
                return Err(XeError::new(XeErrorKind::Syntax(message.to_string()), Some(span)));
            }
            TokenKind::RightBrace => return Err(self.brace_error()),
            TokenKind::Import => return self.parse_import_statement(),
            TokenKind::From => return self.parse_from_import_statement(),
            TokenKind::Function => return self.parse_function_def(),
            TokenKind::If => return self.parse_if_like_statement(TokenKind::If),
            TokenKind::While => return self.parse_while_statement(),
            TokenKind::Repeat => return self.parse_repeat_statement(),
            TokenKind::For => return self.parse_for_statement(),
            TokenKind::Return => return self.parse_return_statement(),
            TokenKind::Struct => return self.parse_struct_def(),
            TokenKind::Try => return self.parse_try_statement(),
            TokenKind::Identifier(name)
                if name == "test" && matches!(self.peek_next_kind(), Some(TokenKind::String(_))) =>
            {
                return self.parse_test_block();
            }
            TokenKind::Break | TokenKind::Continue | TokenKind::Pass => {
                let kind = match self.peek_kind() {
                    TokenKind::Break => StatementKind::Break,
                    TokenKind::Continue => StatementKind::Continue,
                    _ => StatementKind::Pass,
                };
                self.advance();
                self.expect_statement_end()?;
                return Ok(Statement { kind, span });
            }
            TokenKind::Const => {
                self.advance();
                let name = self.expect_identifier()?;
                let annotation = self.parse_optional_type()?;
                self.expect(&TokenKind::Equal)?;
                let value = self.parse_expression_list()?;
                self.expect_statement_end()?;
                return Ok(Statement {
                    kind: StatementKind::Const { name, value, annotation },
                    span,
                });
            }
            TokenKind::Identifier(word)
                if word == "enum"
                    && matches!(self.peek_kind_at(1), Some(TokenKind::Identifier(_)))
                    && self.peek_kind_at(2) == Some(&TokenKind::Colon) =>
            {
                return self.parse_enum_def();
            }
            TokenKind::Identifier(word) if word == "match" => {
                let saved = (self.pos, self.depth);
                if let Some(statement) = self.try_parse_match()? {
                    if inline {
                        return Err(own_line_error("match".to_string(), span));
                    }
                    return Ok(statement);
                }
                (self.pos, self.depth) = saved;
            }
            TokenKind::Identifier(word)
                if (word == "rust" || word == "c") && self.peek_kind_at(1) == Some(&TokenKind::Function) =>
            {
                return self.parse_foreign_function();
            }
            TokenKind::Identifier(word)
                if word == "rust" && matches!(self.peek_kind_at(2), Some(TokenKind::RustCode(_))) =>
            {
                self.advance();
                self.advance();
                let body = self.parse_rust_code("'rust:'", &span)?;
                return Ok(Statement { kind: body.kind, span });
            }
            TokenKind::Global | TokenKind::Nonlocal => {
                let is_global = self.check(&TokenKind::Global);
                self.advance();
                let mut names = vec![self.expect_identifier()?];
                while self.match_token(&TokenKind::Comma) {
                    names.push(self.expect_identifier()?);
                }
                self.expect_statement_end()?;
                let kind = if is_global {
                    StatementKind::Global { names }
                } else {
                    StatementKind::Nonlocal { names }
                };
                return Ok(Statement { kind, span });
            }
            _ => {}
        }

        // Assignment, augmented assignment, or expression statement
        let expr = self.parse_expression()?;

        if self.check(&TokenKind::Comma) {
            return self.parse_tuple_statement(expr, span);
        }

        if self.check(&TokenKind::Colon) {
            return self.parse_typed_assignment(expr, span);
        }

        let op = match self.peek_kind() {
            TokenKind::Equal => None,
            kind => match augmented_operator(kind) {
                Some(op) => Some(op),
                None => {
                    self.expect_statement_end()?;
                    return Ok(Statement {
                        kind: StatementKind::Expression(expr),
                        span,
                    });
                }
            },
        };
        self.advance(); // consume '=' or 'op='
        let value = self.parse_expression_list()?;
        self.expect_statement_end()?;

        let kind = match expr.kind {
            ExpressionKind::Identifier(name) => {
                let value = match op {
                    // `x op= v` is `x = x op v`; reading a variable has no side effects.
                    Some(op) => Expression {
                        span: value.span.clone(),
                        kind: ExpressionKind::BinaryOp {
                            left: Box::new(Expression {
                                kind: ExpressionKind::Identifier(name.clone()),
                                span: expr.span.clone(),
                            }),
                            op,
                            right: Box::new(value),
                        },
                    },
                    None => value,
                };
                StatementKind::Assignment { name, value, annotation: None }
            }
            ExpressionKind::Index { object, index } => StatementKind::IndexAssignment {
                object: *object,
                index: *index,
                value,
                op,
            },
            ExpressionKind::FieldAccess { object, field } => StatementKind::FieldAssignment {
                object: *object,
                field,
                value,
                op,
            },
            _ => {
                return Err(XeError::new(
                    XeErrorKind::ExpectedToken("valid assignment target".to_string()),
                    Some(span),
                ));
            }
        };

        Ok(Statement { kind, span })
    }

    fn parse_typed_assignment(&mut self, target: Expression, span: Span) -> XeResult<Statement> {
        let ExpressionKind::Identifier(name) = target.kind else {
            return Err(self.unexpected_colon());
        };
        if self.peek_kind_at(1).is_some_and(|kind| matches!(kind, TokenKind::Newline | TokenKind::Eof)) {
            return Err(self.unexpected_colon());
        }
        self.advance();
        let annotation = self.parse_type()?;
        if !self.check(&TokenKind::Equal) {
            return Err(XeError::new(
                XeErrorKind::Syntax(format!("'{name}' needs a value, like '{name}: {} = ...'", annotation_text(&annotation))),
                Some(self.current_span()),
            ));
        }
        self.advance();
        let value = self.parse_expression_list()?;
        self.expect_statement_end()?;
        Ok(Statement {
            kind: StatementKind::Assignment {
                name,
                value,
                annotation: Some(annotation),
            },
            span,
        })
    }

    fn unexpected_colon(&mut self) -> XeError {
        self.expect_statement_end().expect_err("the next token is a colon")
    }

    fn parse_optional_type(&mut self) -> XeResult<Option<TypeAnnotation>> {
        if self.match_token(&TokenKind::Colon) {
            self.parse_type().map(Some)
        } else {
            Ok(None)
        }
    }

    fn parse_type(&mut self) -> XeResult<TypeAnnotation> {
        let span = self.current_span();
        let mut options = vec![self.parse_type_option()?];
        while self.match_token(&TokenKind::Or) {
            options.push(self.parse_type_option()?);
        }
        Ok(TypeAnnotation { options, span })
    }

    fn parse_item_types(&mut self, name: &str, plain: Option<PlainType>) -> XeResult<TypeOption> {
        let span = self.current_span();
        let wrong = |message: String| Err(XeError::new(XeErrorKind::Syntax(message), Some(span.clone())));
        let (kind, count) = match plain {
            Some(kind @ (PlainType::List | PlainType::Set)) => (kind, 1),
            Some(PlainType::Map) => (PlainType::Map, 2),
            _ => return wrong(format!("'{name}' has no items; only list, set and map can be followed by '['")),
        };
        self.advance();
        let mut items = Vec::new();
        while !self.check(&TokenKind::RightBracket) {
            items.push(self.parse_type()?);
            if !self.match_token(&TokenKind::Comma) {
                break;
            }
        }
        self.expect(&TokenKind::RightBracket)?;
        if items.len() != count {
            return wrong(match kind {
                PlainType::Map => "a map needs a type for its keys and one for its values, like map[text, int]".to_string(),
                _ => format!("a {name} needs one type for its items, like {name}[int]"),
            });
        }
        Ok(TypeOption::Items(kind, items))
    }

    fn parse_type_option(&mut self) -> XeResult<TypeOption> {
        let span = self.current_span();
        if self.match_token(&TokenKind::None) {
            return Ok(TypeOption::Plain(PlainType::None));
        }
        if self.match_token(&TokenKind::Function) {
            return Ok(TypeOption::Plain(PlainType::Function));
        }
        let TokenKind::Identifier(first) = self.peek_kind().clone() else {
            return Err(XeError::new(
                XeErrorKind::Syntax("expected a type, like int, text or list".to_string()),
                Some(span),
            ));
        };
        self.advance();
        let plain = PlainType::ALL.iter().find(|(name, _)| *name == first).map(|(_, ty)| *ty);
        if self.check(&TokenKind::LeftBracket) {
            return self.parse_item_types(&first, plain);
        }
        if let Some(plain) = plain
            && !self.check(&TokenKind::Dot)
        {
            return Ok(TypeOption::Plain(plain));
        }
        let mut path = Expression {
            kind: ExpressionKind::Identifier(first),
            span: span.clone(),
        };
        while self.match_token(&TokenKind::Dot) {
            path = Expression {
                kind: ExpressionKind::FieldAccess {
                    object: Box::new(path),
                    field: self.expect_identifier()?,
                },
                span: span.clone(),
            };
        }
        Ok(TypeOption::Named(path))
    }

    fn parse_tuple_statement(&mut self, first: Expression, span: Span) -> XeResult<Statement> {
        let mut items = vec![first];
        while self.match_token(&TokenKind::Comma) {
            if self.check(&TokenKind::Equal) || self.at_statement_end() {
                break;
            }
            items.push(self.parse_expression()?);
        }

        if augmented_operator(self.peek_kind()).is_some() {
            return Err(XeError::new(
                XeErrorKind::Syntax("augmented assignment like '+=' needs a single target".to_string()),
                Some(self.current_span()),
            ));
        }

        if !self.match_token(&TokenKind::Equal) {
            self.expect_statement_end()?;
            return Ok(Statement {
                kind: StatementKind::Expression(Expression {
                    kind: ExpressionKind::List(items),
                    span: span.clone(),
                }),
                span,
            });
        }

        fn check_target(target: &Expression) -> XeResult<()> {
            match &target.kind {
                ExpressionKind::Identifier(_) | ExpressionKind::Index { .. } | ExpressionKind::FieldAccess { .. } => Ok(()),
                ExpressionKind::List(items) if !items.is_empty() => items.iter().try_for_each(check_target),
                _ => Err(XeError::new(
                    XeErrorKind::ExpectedToken("valid assignment target".to_string()),
                    Some(target.span.clone()),
                )),
            }
        }
        items.iter().try_for_each(check_target)?;
        let value = self.parse_expression_list()?;
        self.expect_statement_end()?;
        Ok(Statement {
            kind: StatementKind::Unpack {
                targets: items,
                value,
            },
            span,
        })
    }

    fn parse_expression_list(&mut self) -> XeResult<Expression> {
        let span = self.current_span();
        let first = self.parse_expression()?;
        if !self.check(&TokenKind::Comma) {
            return Ok(first);
        }
        let mut items = vec![first];
        while self.match_token(&TokenKind::Comma) {
            if self.at_statement_end() {
                break;
            }
            items.push(self.parse_expression()?);
        }
        Ok(Expression {
            kind: ExpressionKind::List(items),
            span,
        })
    }

    fn at_statement_end(&self) -> bool {
        self.check(&TokenKind::Newline)
            || self.check(&TokenKind::Semicolon)
            || self.check(&TokenKind::Dedent)
            || self.is_at_end()
    }

    fn at_line_end(&self) -> bool {
        self.check(&TokenKind::Newline) || self.check(&TokenKind::Dedent) || self.is_at_end()
    }

    fn starts_compound_statement(&self) -> bool {
        if let TokenKind::Identifier(word) = self.peek_kind() {
            return (word == "enum"
                && matches!(self.peek_kind_at(1), Some(TokenKind::Identifier(_)))
                && self.peek_kind_at(2) == Some(&TokenKind::Colon))
                || (word == "test" && matches!(self.peek_next_kind(), Some(TokenKind::String(_))))
                || ((word == "rust" || word == "c") && self.peek_kind_at(1) == Some(&TokenKind::Function));
        }
        matches!(
            self.peek_kind(),
            TokenKind::If
                | TokenKind::Elif
                | TokenKind::Else
                | TokenKind::While
                | TokenKind::For
                | TokenKind::Repeat
                | TokenKind::Function
                | TokenKind::Struct
                | TokenKind::Try
                | TokenKind::Catch
                | TokenKind::Finally
        )
    }

    fn previous_kind(&self) -> Option<&TokenKind> {
        self.pos.checked_sub(1).and_then(|i| self.tokens.get(i)).map(|t| &t.kind)
    }

    fn parse_body(&mut self) -> XeResult<Vec<Statement>> {
        if self.check(&TokenKind::Newline) || self.is_at_end() {
            self.expect_newline()?;
            return self.parse_block();
        }
        let mut statements = Vec::new();
        loop {
            statements.push(self.parse_statement()?);
            if self.previous_kind() != Some(&TokenKind::Semicolon) || self.at_line_end() {
                break;
            }
        }
        Ok(statements)
    }

    fn parse_import_statement(&mut self) -> XeResult<Statement> {
        let span = self.current_span();
        self.advance(); // consume 'import'
        let module = self.parse_module_path()?;
        let alias = if self.match_token(&TokenKind::As) {
            Some(self.expect_identifier()?)
        } else {
            None
        };
        self.expect_statement_end()?;
        Ok(Statement {
            kind: StatementKind::Import { module, alias },
            span,
        })
    }

    fn parse_from_import_statement(&mut self) -> XeResult<Statement> {
        let span = self.current_span();
        self.advance(); // consume 'from'
        let module = self.parse_module_path()?;
        self.expect(&TokenKind::Import)?;

        let mut names = vec![self.parse_import_name()?];
        while self.match_token(&TokenKind::Comma) {
            names.push(self.parse_import_name()?);
        }

        self.expect_statement_end()?;
        Ok(Statement {
            kind: StatementKind::FromImport { module, names },
            span,
        })
    }

    fn parse_import_name(&mut self) -> XeResult<(String, String)> {
        let name = self.expect_identifier()?;
        let local = if self.match_token(&TokenKind::As) {
            self.expect_identifier()?
        } else {
            name.clone()
        };
        Ok((name, local))
    }

    fn parse_rust_code(&mut self, what: &str, span: &Span) -> XeResult<Statement> {
        let code_span = self.current_span();
        let TokenKind::RustCode(code) = self.peek_kind().clone() else {
            return Err(XeError::new(
                XeErrorKind::Syntax(format!("{what} needs to start on its own line")),
                Some(span.clone()),
            ));
        };
        if span.column != 1 {
            return Err(XeError::new(
                XeErrorKind::Syntax(format!("{what} can only be used at the top level of a file")),
                Some(span.clone()),
            ));
        }
        self.advance();
        if code.is_empty() {
            return Err(XeError::new(
                XeErrorKind::Syntax(format!("expected Rust code after {what}; put spaces in front of its lines")),
                Some(span.clone()),
            ));
        }
        self.expect_newline()?;
        Ok(Statement {
            kind: StatementKind::Rust { code: code.into(), line: code_span.line },
            span: span.clone(),
        })
    }

    fn parse_foreign_function(&mut self) -> XeResult<Statement> {
        let span = self.current_span();
        let is_c = matches!(self.peek_kind(), TokenKind::Identifier(word) if word == "c");
        let what = if is_c { "'c fun'" } else { "'rust fun'" };
        let wrong = |message: String, span: &Span| Err(XeError::new(XeErrorKind::Syntax(message), Some(span.clone())));
        if is_c && span.column != 1 {
            return wrong(format!("{what} can only be used at the top level of a file"), &span);
        }
        self.advance();
        self.c_types = is_c.then(Vec::new);
        let head = self.parse_function_head();
        let c_types = self.c_types.take().unwrap_or_default();
        let (name, params, defaults, variadic, types) = head?;
        if variadic {
            return wrong(format!("a {what} cannot have a '*' parameter"), &span);
        }
        for (param, annotation) in params.iter().zip(&types.params) {
            if annotation.is_none() {
                return wrong(format!("parameter '{param}' of a {what} needs a type, like '{param}: int'"), &span);
            }
        }
        if let Some(name) = params.iter().chain([&name]).find(|name| !crate::foreign::can_be_rust_name(name)) {
            return wrong(format!("'{name}' cannot be used as a name in a {what}"), &span);
        }
        let body = if is_c {
            if self.check(&TokenKind::Colon) {
                return wrong("a 'c fun' has no body; it only names a function of a C library".to_string(), &span);
            }
            self.expect_statement_end()?;
            let (params_c, returns) = c_types.split_at(params.len());
            let code = crate::foreign::c_body(&name, &params, params_c, returns.first().copied());
            Statement { kind: StatementKind::Rust { code: code.into(), line: span.line }, span: span.clone() }
        } else {
            self.expect_block_colon()?;
            self.parse_rust_code(what, &span)?
        };
        Ok(Statement {
            kind: StatementKind::FunctionDef { name, params, defaults, variadic, types, body: vec![body] },
            span,
        })
    }

    fn reject_foreign_method(&self) -> XeResult<()> {
        match self.peek_kind() {
            TokenKind::Identifier(word)
                if (word == "rust" || word == "c") && self.peek_kind_at(1) == Some(&TokenKind::Function) =>
            {
                Err(XeError::new(
                    XeErrorKind::Syntax(format!("'{word} fun' can only be used at the top level of a file")),
                    Some(self.current_span()),
                ))
            }
            _ => Ok(()),
        }
    }

    fn parse_c_type(&mut self) -> XeResult<(TypeAnnotation, CType)> {
        let span = self.current_span();
        let word = match self.peek_kind() {
            TokenKind::Identifier(word) => word.clone(),
            _ => String::new(),
        };
        let Some((name, kind)) = crate::foreign::C_TYPES.iter().find(|(name, _)| *name == word) else {
            let names: Vec<&str> = crate::foreign::C_TYPES.iter().map(|(name, _)| *name).collect();
            return Err(XeError::new(
                XeErrorKind::Syntax(format!("expected a C type: {}", names.join(", "))),
                Some(span),
            ));
        };
        self.advance();
        let optional = self.match_token(&TokenKind::Or);
        if optional {
            self.expect(&TokenKind::None)?;
            if *kind != CKind::Text {
                return Err(XeError::new(
                    XeErrorKind::Syntax(format!("only text can be 'or none' in a 'c fun', not {name}")),
                    Some(span),
                ));
            }
        }
        let c_type = CType { name, kind: *kind, optional };
        let mut options = vec![TypeOption::Plain(c_type.plain())];
        if optional {
            options.push(TypeOption::Plain(PlainType::None));
        }
        Ok((TypeAnnotation { options, span }, c_type))
    }

    fn parse_signature_type(&mut self) -> XeResult<TypeAnnotation> {
        if self.c_types.is_none() {
            return self.parse_type();
        }
        let (annotation, c_type) = self.parse_c_type()?;
        self.c_types.iter_mut().for_each(|types| types.push(c_type));
        Ok(annotation)
    }

    fn parse_function_def(&mut self) -> XeResult<Statement> {
        let span = self.current_span();
        let (name, params, defaults, variadic, types) = self.parse_function_head()?;
        self.expect_block_colon()?;
        let body = self.parse_body()?;

        Ok(Statement {
            kind: StatementKind::FunctionDef {
                name,
                params,
                defaults,
                variadic,
                types,
                body,
            },
            span,
        })
    }

    fn parse_function_head(&mut self) -> XeResult<FunctionHead> {
        self.advance(); // consume 'function'

        let name = self.expect_identifier()?;
        self.expect(&TokenKind::LeftParen)?;

        let mut params = Vec::new();
        let mut defaults = Vec::new();
        let mut types = Signature::default();
        let mut variadic = false;
        while !self.check(&TokenKind::RightParen) {
            let param_span = self.current_span();
            if variadic {
                return Err(XeError::new(
                    XeErrorKind::Syntax("a '*' parameter must be the last parameter".to_string()),
                    Some(param_span),
                ));
            }
            if self.match_token(&TokenKind::Star) {
                params.push(self.expect_identifier()?);
                types.params.push(None);
                defaults.push(Expression {
                    kind: ExpressionKind::List(Vec::new()),
                    span: param_span,
                });
                variadic = true;
                if !self.match_token(&TokenKind::Comma) {
                    break;
                }
                continue;
            }
            let param = self.expect_identifier()?;
            types.params.push(match self.match_token(&TokenKind::Colon) {
                true => Some(self.parse_signature_type()?),
                false => None,
            });
            if self.match_token(&TokenKind::Equal) {
                defaults.push(self.parse_expression()?);
            } else if !defaults.is_empty() {
                return Err(XeError::new(
                    XeErrorKind::Syntax(format!(
                        "parameter '{param}' without a default value cannot follow a parameter with one"
                    )),
                    Some(param_span),
                ));
            }
            params.push(param);
            if !self.match_token(&TokenKind::Comma) {
                break;
            }
        }
        self.expect(&TokenKind::RightParen)?;
        if self.match_token(&TokenKind::Arrow) {
            types.returns = Some(self.parse_signature_type()?);
        }
        Ok((name, params, defaults, variadic, types))
    }

    fn parse_struct_def(&mut self) -> XeResult<Statement> {
        let span = self.current_span();
        self.advance(); // consume 'struct'

        let name = self.expect_identifier()?;
        self.expect_block_colon()?;
        self.expect_newline()?;

        self.expect_block()?;
        let mut fields = Vec::new();
        let mut types = Vec::new();
        let mut defaults = Vec::new();
        let mut methods = Vec::new();
        while !self.check(&TokenKind::Dedent) && !self.check(&TokenKind::Eof) {
            if self.match_token(&TokenKind::Newline) {
                continue;
            }
            self.reject_foreign_method()?;
            if self.check(&TokenKind::Function) {
                methods.push(self.parse_function_def()?);
                continue;
            }
            if self.check(&TokenKind::Struct) {
                methods.push(self.parse_struct_def()?);
                continue;
            }
            if self.check(&TokenKind::Pass) {
                self.advance();
                self.expect_statement_end()?;
                continue;
            }
            let field_span = self.current_span();
            let field_name = self.expect_identifier()?;
            types.push(self.parse_optional_type()?);
            if self.match_token(&TokenKind::Equal) {
                defaults.push(self.parse_expression()?);
            } else if !defaults.is_empty() {
                return Err(XeError::new(
                    XeErrorKind::Syntax(format!(
                        "field '{field_name}' without a default value cannot follow a field with one"
                    )),
                    Some(field_span),
                ));
            }
            fields.push(field_name);
            self.expect_statement_end()?;
        }
        if self.check(&TokenKind::Dedent) {
            self.advance();
        }

        Ok(Statement {
            kind: StatementKind::StructDef {
                name,
                fields,
                types,
                defaults,
                methods,
            },
            span,
        })
    }

    fn parse_enum_def(&mut self) -> XeResult<Statement> {
        let span = self.current_span();
        self.advance();
        let name = self.expect_identifier()?;
        self.expect_block_colon()?;
        self.expect_newline()?;

        self.expect_block()?;
        let mut variants = Vec::new();
        let mut methods = Vec::new();
        while !self.check(&TokenKind::Dedent) && !self.check(&TokenKind::Eof) {
            if self.match_token(&TokenKind::Newline) {
                continue;
            }
            self.reject_foreign_method()?;
            if self.check(&TokenKind::Function) {
                methods.push(self.parse_function_def()?);
                continue;
            }
            if self.check(&TokenKind::Pass) {
                self.advance();
                self.expect_statement_end()?;
                continue;
            }
            let variant_span = self.current_span();
            let variant = self.expect_identifier()?;
            let mut types = Vec::new();
            let fields = if self.match_token(&TokenKind::LeftParen) {
                let mut fields = Vec::new();
                while !self.check(&TokenKind::RightParen) {
                    fields.push(self.expect_identifier()?);
                    types.push(self.parse_optional_type()?);
                    if !self.match_token(&TokenKind::Comma) {
                        break;
                    }
                }
                self.expect(&TokenKind::RightParen)?;
                Some(fields)
            } else {
                None
            };
            variants.push(EnumVariant {
                name: variant,
                fields,
                types,
                span: variant_span,
            });
            self.expect_statement_end()?;
        }
        if self.check(&TokenKind::Dedent) {
            self.advance();
        }
        if variants.is_empty() {
            return Err(XeError::new(
                XeErrorKind::Syntax(format!("enum '{name}' needs at least one variant")),
                Some(span),
            ));
        }

        Ok(Statement {
            kind: StatementKind::EnumDef {
                name,
                variants,
                methods,
            },
            span,
        })
    }

    fn try_parse_match(&mut self) -> XeResult<Option<Statement>> {
        let span = self.current_span();
        self.advance();
        let Ok(subject) = self.parse_expression_list() else {
            return Ok(None);
        };
        if !self.match_token(&TokenKind::Colon) || !self.match_token(&TokenKind::Newline) {
            return Ok(None);
        }
        self.skip_newlines();
        if !self.match_token(&TokenKind::Indent) {
            return Err(XeError::new(
                XeErrorKind::Syntax("expected an indented block of 'case' clauses after 'match'".to_string()),
                Some(self.current_span()),
            ));
        }

        let mut cases = Vec::new();
        while !self.check(&TokenKind::Dedent) && !self.is_at_end() {
            if self.match_token(&TokenKind::Newline) {
                continue;
            }
            let case_span = self.current_span();
            if !matches!(self.peek_kind(), TokenKind::Identifier(word) if word == "case") {
                return Err(XeError::new(
                    XeErrorKind::ExpectedToken("case".to_string()),
                    Some(case_span),
                ));
            }
            self.advance();
            let pattern = self.parse_pattern()?;
            let guard = if self.match_token(&TokenKind::If) {
                Some(self.parse_expression()?)
            } else {
                None
            };
            self.expect_block_colon()?;
            let body = self.parse_body()?;
            cases.push(MatchCase {
                pattern,
                guard,
                body,
                span: case_span,
            });
        }
        if self.check(&TokenKind::Dedent) {
            self.advance();
        }

        Ok(Some(Statement {
            kind: StatementKind::Match { subject, cases },
            span,
        }))
    }

    fn parse_pattern(&mut self) -> XeResult<Pattern> {
        let span = self.current_span();
        let first = self.parse_closed_pattern()?;
        if !self.check(&TokenKind::Pipe) {
            return Ok(first);
        }
        let mut alternatives = vec![first];
        while self.match_token(&TokenKind::Pipe) {
            alternatives.push(self.parse_closed_pattern()?);
        }
        Ok(Pattern {
            kind: PatternKind::Or(alternatives),
            span,
        })
    }

    fn parse_closed_pattern(&mut self) -> XeResult<Pattern> {
        let span = self.current_span();
        let saved = self.depth;
        self.enter()?;
        let result = self.parse_closed_pattern_kind(&span);
        self.depth = saved;
        let kind = result?;
        Ok(Pattern { kind, span })
    }

    fn parse_closed_pattern_kind(&mut self, span: &Span) -> XeResult<PatternKind> {
        let literal = |kind: ExpressionKind| Expression {
            kind,
            span: span.clone(),
        };
        Ok(match self.peek_kind().clone() {
            TokenKind::Number(n) => {
                self.advance();
                PatternKind::Literal(literal(ExpressionKind::Number(n)))
            }
            TokenKind::Minus => {
                self.advance();
                let TokenKind::Number(n) = self.peek_kind().clone() else {
                    return Err(XeError::new(
                        XeErrorKind::ExpectedToken("number".to_string()),
                        Some(self.current_span()),
                    ));
                };
                self.advance();
                PatternKind::Literal(literal(ExpressionKind::UnaryOp {
                    op: UnaryOperator::Negate,
                    operand: Box::new(literal(ExpressionKind::Number(n))),
                }))
            }
            TokenKind::String(text) => {
                self.advance();
                PatternKind::Literal(literal(ExpressionKind::String(text)))
            }
            TokenKind::True | TokenKind::False => {
                let value = self.check(&TokenKind::True);
                self.advance();
                PatternKind::Literal(literal(ExpressionKind::Boolean(value)))
            }
            TokenKind::None => {
                self.advance();
                PatternKind::Literal(literal(ExpressionKind::None))
            }
            TokenKind::LeftParen => {
                self.advance();
                let pattern = self.parse_pattern()?;
                self.expect(&TokenKind::RightParen)?;
                pattern.kind
            }
            TokenKind::LeftBracket => {
                self.advance();
                self.parse_list_pattern()?
            }
            TokenKind::Identifier(name) => {
                self.advance();
                let mut path = literal(ExpressionKind::Identifier(name.clone()));
                let mut dotted = false;
                while self.match_token(&TokenKind::Dot) {
                    let field = self.expect_identifier()?;
                    path = Expression {
                        kind: ExpressionKind::FieldAccess {
                            object: Box::new(path),
                            field,
                        },
                        span: span.clone(),
                    };
                    dotted = true;
                }
                if self.match_token(&TokenKind::LeftParen) {
                    self.parse_class_pattern(path)?
                } else if dotted {
                    PatternKind::Value(path)
                } else if name == "_" {
                    PatternKind::Wildcard
                } else {
                    PatternKind::Capture(name)
                }
            }
            _ => {
                return Err(XeError::new(
                    XeErrorKind::Syntax("expected a pattern".to_string()),
                    Some(span.clone()),
                ));
            }
        })
    }

    fn parse_class_pattern(&mut self, path: Expression) -> XeResult<PatternKind> {
        let mut positional = Vec::new();
        let mut keywords: Vec<(String, Pattern)> = Vec::new();
        while !self.check(&TokenKind::RightParen) {
            let span = self.current_span();
            if let TokenKind::Identifier(name) = self.peek_kind()
                && self.peek_next_kind() == Some(&TokenKind::Equal)
            {
                let name = name.clone();
                if keywords.iter().any(|(existing, _)| *existing == name) {
                    return Err(XeError::new(
                        XeErrorKind::Syntax(format!("field '{name}' is matched more than once")),
                        Some(span),
                    ));
                }
                self.advance();
                self.advance();
                keywords.push((name, self.parse_pattern()?));
            } else {
                if !keywords.is_empty() {
                    return Err(XeError::new(
                        XeErrorKind::Syntax("positional pattern cannot follow keyword patterns".to_string()),
                        Some(span),
                    ));
                }
                positional.push(self.parse_pattern()?);
            }
            if !self.match_token(&TokenKind::Comma) {
                break;
            }
        }
        self.expect(&TokenKind::RightParen)?;
        Ok(PatternKind::Class {
            path,
            positional,
            keywords,
        })
    }

    fn parse_list_pattern(&mut self) -> XeResult<PatternKind> {
        let mut before = Vec::new();
        let mut rest = None;
        let mut after = Vec::new();
        while !self.check(&TokenKind::RightBracket) {
            let span = self.current_span();
            if self.match_token(&TokenKind::Star) {
                if rest.is_some() {
                    return Err(XeError::new(
                        XeErrorKind::Syntax("a list pattern can only have one '*' item".to_string()),
                        Some(span),
                    ));
                }
                let name = self.expect_identifier()?;
                rest = Some((name != "_").then_some(name));
            } else if rest.is_some() {
                after.push(self.parse_pattern()?);
            } else {
                before.push(self.parse_pattern()?);
            }
            if !self.match_token(&TokenKind::Comma) {
                break;
            }
        }
        self.expect(&TokenKind::RightBracket)?;
        Ok(PatternKind::List { before, rest, after })
    }

    fn parse_if_like_statement(&mut self, keyword: TokenKind) -> XeResult<Statement> {
        let span = self.current_span();
        self.expect(&keyword)?;

        let condition = self.parse_expression()?;
        self.expect_block_colon()?;
        let then_block = self.parse_body()?;

        let else_block = if self.check(&TokenKind::Elif) {
            let elif_stmt = self.parse_if_like_statement(TokenKind::Elif)?;
            Some(vec![elif_stmt])
        } else if self.check(&TokenKind::Else) {
            self.advance(); // consume 'else'
            self.expect_block_colon()?;
            Some(self.parse_body()?)
        } else {
            None
        };

        Ok(Statement {
            kind: StatementKind::If {
                condition,
                then_block,
                else_block,
            },
            span,
        })
    }

    fn parse_while_statement(&mut self) -> XeResult<Statement> {
        let span = self.current_span();
        self.advance(); // consume 'while'

        let condition = self.parse_expression()?;
        self.expect_block_colon()?;
        let body = self.parse_body()?;

        Ok(Statement {
            kind: StatementKind::While { condition, body },
            span,
        })
    }

    fn parse_repeat_statement(&mut self) -> XeResult<Statement> {
        let span = self.current_span();
        self.advance(); // consume 'repeat'

        let count = self.parse_expression()?;
        self.expect(&TokenKind::Times)?;
        self.expect_block_colon()?;
        let body = self.parse_body()?;

        Ok(Statement {
            kind: StatementKind::Repeat { count, body },
            span,
        })
    }

    fn parse_for_statement(&mut self) -> XeResult<Statement> {
        let span = self.current_span();
        self.advance(); // consume 'for'

        let targets = self.parse_loop_variables()?;
        self.expect(&TokenKind::In)?;
        let iterable = self.parse_expression()?;
        self.expect_block_colon()?;
        let mut body = self.parse_body()?;
        let (variables, groups) = self.flatten_loop_targets(targets);
        let unpacks = groups.into_iter().map(|(temp, targets, span)| Statement {
            kind: StatementKind::Unpack {
                targets: targets.into_iter().map(|target| loop_target_expression(target, &span)).collect(),
                value: Expression {
                    kind: ExpressionKind::Identifier(temp),
                    span: span.clone(),
                },
            },
            span,
        });
        body.splice(0..0, unpacks);

        Ok(Statement {
            kind: StatementKind::For {
                variables,
                iterable,
                body,
            },
            span,
        })
    }

    fn parse_loop_variables(&mut self) -> XeResult<Vec<LoopTarget>> {
        let mut variables = vec![self.parse_loop_target()?];
        while self.match_token(&TokenKind::Comma) {
            if self.check(&TokenKind::In) {
                break;
            }
            variables.push(self.parse_loop_target()?);
        }
        if let [LoopTarget::Group(inner, _)] = variables.as_slice()
            && inner.len() > 1
            && let Some(LoopTarget::Group(inner, _)) = variables.pop()
        {
            return Ok(inner);
        }
        Ok(variables)
    }

    fn parse_loop_target(&mut self) -> XeResult<LoopTarget> {
        let span = self.current_span();
        let close = if self.match_token(&TokenKind::LeftBracket) {
            TokenKind::RightBracket
        } else if self.match_token(&TokenKind::LeftParen) {
            TokenKind::RightParen
        } else {
            return Ok(LoopTarget::Name(self.expect_identifier()?));
        };
        let saved = self.depth;
        self.enter()?;
        let mut targets = vec![self.parse_loop_target()?];
        let mut trailing_comma = false;
        while self.match_token(&TokenKind::Comma) {
            if self.check(&close) {
                trailing_comma = true;
                break;
            }
            targets.push(self.parse_loop_target()?);
        }
        self.expect(&close)?;
        self.depth = saved;
        if close == TokenKind::RightParen && targets.len() == 1 && !trailing_comma {
            return Ok(targets.pop().expect("one target"));
        }
        Ok(LoopTarget::Group(targets, span))
    }

    fn flatten_loop_targets(&mut self, targets: Vec<LoopTarget>) -> (Vec<String>, Vec<UnpackGroup>) {
        let mut names = Vec::new();
        let mut groups = Vec::new();
        for target in targets {
            match target {
                LoopTarget::Name(name) => names.push(name),
                LoopTarget::Group(inner, span) => {
                    self.unpack_counter += 1;
                    let temp = format!("{}unpack", self.unpack_counter);
                    names.push(temp.clone());
                    groups.push((temp, inner, span));
                }
            }
        }
        (names, groups)
    }

    fn parse_try_statement(&mut self) -> XeResult<Statement> {
        let span = self.current_span();
        self.advance(); // consume 'try'
        self.expect_block_colon()?;
        let body = self.parse_body()?;

        let mut clauses: Vec<CatchClause> = Vec::new();
        while self.check(&TokenKind::Catch) {
            let catch_span = self.current_span();
            self.advance();
            if clauses.last().is_some_and(|clause| clause.kind.is_none()) {
                return Err(XeError::new(
                    XeErrorKind::Syntax(
                        "a 'catch' without an error kind catches everything, so it must come last"
                            .to_string(),
                    ),
                    Some(catch_span),
                ));
            }
            let (kind, variable) = if self.check(&TokenKind::Colon) {
                (None, None)
            } else {
                let name_span = self.current_span();
                let name = self.expect_identifier()?;
                let is_kind = name.starts_with(|c: char| c.is_ascii_uppercase());
                if self.match_token(&TokenKind::As) {
                    if !is_kind {
                        return Err(XeError::new(
                            XeErrorKind::Syntax(format!(
                                "error kinds start with a capital letter, like 'ValueError'; got '{name}'"
                            )),
                            Some(name_span),
                        ));
                    }
                    (Some(name), Some(self.expect_identifier()?))
                } else if is_kind {
                    (Some(name), None)
                } else {
                    (None, Some(name))
                }
            };
            self.expect_block_colon()?;
            let body = self.parse_body()?;
            clauses.push(CatchClause {
                kind,
                variable,
                body,
                span: catch_span,
            });
        }
        let (catch_variable, handler) = self.lower_catch_clauses(clauses);
        let finally = if self.match_token(&TokenKind::Finally) {
            self.expect_block_colon()?;
            Some(self.parse_body()?)
        } else {
            None
        };
        if handler.is_none() && finally.is_none() {
            return Err(XeError::new(
                XeErrorKind::Syntax("expected 'catch' or 'finally' after a 'try' block".to_string()),
                Some(self.current_span()),
            ));
        }

        Ok(Statement {
            kind: StatementKind::Try {
                body,
                catch_variable,
                handler,
                finally,
            },
            span,
        })
    }

    fn lower_catch_clauses(
        &mut self,
        clauses: Vec<CatchClause>,
    ) -> (Option<String>, Option<Vec<Statement>>) {
        match clauses.as_slice() {
            [] => return (None, None),
            [only] if only.kind.is_none() => {
                let only = clauses.into_iter().next().expect("one clause");
                return (only.variable, Some(only.body));
            }
            _ => {}
        }
        self.unpack_counter += 1;
        let caught = format!("{}caught", self.unpack_counter);
        let identifier = |name: &str, span: &Span| Expression {
            kind: ExpressionKind::Identifier(name.to_string()),
            span: span.clone(),
        };
        let call = |name: &str, arg: Expression, span: &Span| Expression {
            kind: ExpressionKind::Call {
                callee: Box::new(identifier(name, span)),
                args: vec![arg],
            },
            span: span.clone(),
        };
        let last_span = clauses.last().expect("at least one clause").span.clone();
        let mut chain = match clauses.last() {
            Some(clause) if clause.kind.is_none() => None,
            _ => Some(vec![Statement {
                kind: StatementKind::Expression(call(
                    "0rethrow",
                    identifier(&caught, &last_span),
                    &last_span,
                )),
                span: last_span.clone(),
            }]),
        };
        for clause in clauses.into_iter().rev() {
            let mut body = Vec::with_capacity(clause.body.len() + 1);
            if let Some(variable) = clause.variable {
                body.push(Statement {
                    kind: StatementKind::Assignment {
                        name: variable,
                        annotation: None,
                        value: identifier(&caught, &clause.span),
                    },
                    span: clause.span.clone(),
                });
            }
            body.extend(clause.body);
            chain = Some(match clause.kind {
                None => body,
                Some(kind) => {
                    let kind = Expression {
                        kind: ExpressionKind::String(kind),
                        span: clause.span.clone(),
                    };
                    vec![Statement {
                        kind: StatementKind::If {
                            condition: call("0error_is", kind, &clause.span),
                            then_block: body,
                            else_block: chain,
                        },
                        span: clause.span.clone(),
                    }]
                }
            });
        }
        (Some(caught), chain)
    }

    fn parse_test_block(&mut self) -> XeResult<Statement> {
        let span = self.current_span();
        self.advance();
        let name = match self.peek_kind() {
            TokenKind::String(name) => name.clone(),
            _ => unreachable!("a test block name is a text literal"),
        };
        self.advance();
        self.expect_block_colon()?;
        let body = self.parse_body()?;
        Ok(Statement {
            kind: StatementKind::Test { name, body },
            span,
        })
    }

    fn parse_return_statement(&mut self) -> XeResult<Statement> {
        let span = self.current_span();
        self.advance(); // consume 'return'

        let value = if !self.at_statement_end() {
            Some(self.parse_expression_list()?)
        } else {
            None
        };

        self.expect_statement_end()?;

        Ok(Statement {
            kind: StatementKind::Return { value },
            span,
        })
    }

    fn parse_block(&mut self) -> XeResult<Vec<Statement>> {
        self.expect_block()?;

        let mut statements = Vec::new();
        while !self.check(&TokenKind::Dedent) && !self.is_at_end() {
            self.skip_newlines();
            if self.check(&TokenKind::Dedent) || self.is_at_end() {
                break;
            }
            statements.push(self.parse_statement()?);
        }

        if self.check(&TokenKind::Dedent) {
            self.advance();
        }

        Ok(statements)
    }

    fn enter(&mut self) -> XeResult<()> {
        self.depth += 1;
        if self.depth > MAX_DEPTH {
            return Err(XeError::new(
                XeErrorKind::NestingTooDeep,
                Some(self.current_span()),
            ));
        }
        Ok(())
    }

    fn parse_expression(&mut self) -> XeResult<Expression> {
        let saved = self.depth;
        self.enter()?;
        let result = if self.check(&TokenKind::Lambda) {
            self.parse_lambda()
        } else {
            self.parse_conditional()
        };
        self.depth = saved;
        result
    }

    fn parse_conditional(&mut self) -> XeResult<Expression> {
        let then_value = self.parse_binary_expression(0)?;
        if !self.check(&TokenKind::If) {
            return Ok(then_value);
        }
        self.advance();
        let condition = self.parse_binary_expression(0)?;
        self.expect(&TokenKind::Else)?;
        let else_value = self.parse_expression()?;
        let span = then_value.span.clone();
        Ok(Expression {
            kind: ExpressionKind::Conditional {
                condition: Box::new(condition),
                then_value: Box::new(then_value),
                else_value: Box::new(else_value),
            },
            span,
        })
    }

    fn parse_comprehension_clauses(&mut self) -> XeResult<Vec<ComprehensionClause>> {
        let mut clauses = Vec::new();
        while self.match_token(&TokenKind::For) {
            let targets = self.parse_loop_variables()?;
            self.expect(&TokenKind::In)?;
            let iterable = self.parse_binary_expression(0)?;
            let mut pending = vec![(targets, iterable, false)];
            while let Some((targets, iterable, unpack)) = pending.pop() {
                let (variables, groups) = self.flatten_loop_targets(targets);
                clauses.push(ComprehensionClause::For {
                    variables,
                    iterable,
                    unpack,
                });
                for (temp, inner, span) in groups.into_iter().rev() {
                    let single = Expression {
                        kind: ExpressionKind::List(vec![Expression {
                            kind: ExpressionKind::Identifier(temp),
                            span: span.clone(),
                        }]),
                        span,
                    };
                    pending.push((inner, single, true));
                }
            }
            while self.match_token(&TokenKind::If) {
                clauses.push(ComprehensionClause::If(self.parse_binary_expression(0)?));
            }
        }
        Ok(clauses)
    }

    fn comprehension(&mut self, kind: ComprehensionKind, span: Span) -> XeResult<Expression> {
        let clauses = self.parse_comprehension_clauses()?;
        Ok(Expression {
            kind: ExpressionKind::Comprehension { kind, clauses },
            span,
        })
    }

    fn parse_lambda(&mut self) -> XeResult<Expression> {
        let span = self.current_span();
        self.advance(); // consume 'lambda'

        let mut params = Vec::new();
        if !self.check(&TokenKind::Colon) {
            params.push(self.expect_identifier()?);
            while self.match_token(&TokenKind::Comma) {
                params.push(self.expect_identifier()?);
            }
        }
        self.expect(&TokenKind::Colon)?;
        let body = self.parse_expression()?;

        Ok(Expression {
            kind: ExpressionKind::Lambda {
                params,
                body: Box::new(body),
            },
            span,
        })
    }

    fn parse_binary_expression(&mut self, min_precedence: u8) -> XeResult<Expression> {
        let saved = self.depth;
        let result = self.parse_binary_chain(min_precedence);
        self.depth = saved;
        result
    }

    fn parse_binary_chain(&mut self, min_precedence: u8) -> XeResult<Expression> {
        let mut left = self.parse_prefix_expression()?;
        let mut chainable = false;

        while let Some((op, token_count)) = self.peek_binary_operator() {
            let precedence = op.precedence();
            if precedence < min_precedence {
                break;
            }

            for _ in 0..token_count {
                self.advance();
            }
            self.enter()?;

            let next_precedence = if op.is_right_associative() {
                precedence
            } else {
                precedence + 1
            };
            let right = self.parse_binary_expression(next_precedence)?;
            let span = left.span.clone();

            let kind = if chainable && op.is_ordering() {
                match left.kind {
                    ExpressionKind::Comparison { first, mut rest } => {
                        rest.push((op, right));
                        ExpressionKind::Comparison { first, rest }
                    }
                    ExpressionKind::BinaryOp { left: first, op: first_op, right: second } => {
                        ExpressionKind::Comparison {
                            first,
                            rest: vec![(first_op, *second), (op, right)],
                        }
                    }
                    _ => unreachable!("a chainable comparison is a comparison"),
                }
            } else {
                ExpressionKind::BinaryOp {
                    left: Box::new(left),
                    op,
                    right: Box::new(right),
                }
            };
            chainable = op.is_ordering();
            left = Expression { kind, span };
        }

        Ok(left)
    }

    fn parse_prefix_expression(&mut self) -> XeResult<Expression> {
        let span = self.current_span();

        // `not` binds looser than comparisons (`not a == b` is `not (a == b)`), and
        // unary minus binds looser than `**` (`-2 ** 2` is `-(2 ** 2)`), as in Python.
        let (op, operand_precedence) = match self.peek_kind() {
            TokenKind::Not => (UnaryOperator::Not, NOT_PRECEDENCE),
            TokenKind::Minus => (UnaryOperator::Negate, NEGATE_PRECEDENCE),
            TokenKind::Tilde => (UnaryOperator::BitNot, NEGATE_PRECEDENCE),
            _ => return self.parse_postfix_expression(),
        };
        self.advance();
        let saved = self.depth;
        self.enter()?;
        let operand = self.parse_binary_expression(operand_precedence);
        self.depth = saved;
        let operand = operand?;
        Ok(Expression {
            kind: ExpressionKind::UnaryOp {
                op,
                operand: Box::new(operand),
            },
            span,
        })
    }

    fn parse_postfix_expression(&mut self) -> XeResult<Expression> {
        let saved = self.depth;
        let result = self.parse_postfix_chain();
        self.depth = saved;
        result
    }

    fn parse_postfix_chain(&mut self) -> XeResult<Expression> {
        let mut expr = self.parse_primary()?;

        loop {
            if self.check(&TokenKind::LeftParen)
                || self.check(&TokenKind::LeftBracket)
                || self.check(&TokenKind::Dot)
            {
                self.enter()?;
            }
            if self.check(&TokenKind::LeftParen) {
                let span = expr.span.clone();
                self.advance(); // consume (
                let args = self.parse_arguments()?;
                self.expect(&TokenKind::RightParen)?;
                let kind = match expr.kind {
                    ExpressionKind::Identifier(name) => ExpressionKind::FunctionCall { name, args },
                    ExpressionKind::FieldAccess { object, field } => ExpressionKind::MethodCall {
                        object,
                        method: field,
                        function: None,
                        args,
                    },
                    kind => ExpressionKind::Call {
                        callee: Box::new(Expression {
                            kind,
                            span: span.clone(),
                        }),
                        args,
                    },
                };
                expr = Expression { kind, span };
            } else if self.check(&TokenKind::LeftBracket) {
                let span = expr.span.clone();
                self.advance(); // consume [
                let start = if self.check(&TokenKind::Colon) {
                    None
                } else {
                    Some(self.parse_expression()?)
                };
                let kind = if self.match_token(&TokenKind::Colon) {
                    let end = if self.check(&TokenKind::RightBracket) || self.check(&TokenKind::Colon) {
                        None
                    } else {
                        Some(Box::new(self.parse_expression()?))
                    };
                    let step = if self.match_token(&TokenKind::Colon) && !self.check(&TokenKind::RightBracket) {
                        Some(Box::new(self.parse_expression()?))
                    } else {
                        None
                    };
                    ExpressionKind::Slice {
                        object: Box::new(expr),
                        start: start.map(Box::new),
                        end,
                        step,
                    }
                } else {
                    match start {
                        Some(index) => ExpressionKind::Index {
                            object: Box::new(expr),
                            index: Box::new(index),
                        },
                        None => {
                            return Err(XeError::new(
                                XeErrorKind::ExpectedExpression,
                                Some(self.current_span()),
                            ))
                        }
                    }
                };
                self.expect(&TokenKind::RightBracket)?;
                expr = Expression { kind, span };
            } else if self.check(&TokenKind::Dot) {
                let span = expr.span.clone();
                self.advance(); // consume .
                let field = self.expect_identifier()?;
                expr = Expression {
                    kind: ExpressionKind::FieldAccess {
                        object: Box::new(expr),
                        field,
                    },
                    span,
                };
            } else {
                break;
            }
        }

        Ok(expr)
    }

    fn parse_primary(&mut self) -> XeResult<Expression> {
        let span = self.current_span();

        let kind = match self.peek_kind() {
            TokenKind::Number(n) => ExpressionKind::Number(*n),
            TokenKind::String(s) => ExpressionKind::String(s.clone()),
            TokenKind::True => ExpressionKind::Boolean(true),
            TokenKind::False => ExpressionKind::Boolean(false),
            TokenKind::None => ExpressionKind::None,
            TokenKind::Identifier(name) => ExpressionKind::Identifier(name.clone()),
            TokenKind::FString(parts) => {
                let parts = parts.clone();
                self.advance();
                return self.fstring(parts, span);
            }
            TokenKind::LeftParen => {
                self.advance();
                if self.match_token(&TokenKind::RightParen) {
                    return Ok(Expression {
                        kind: ExpressionKind::List(Vec::new()),
                        span,
                    });
                }
                let expr = self.parse_expression()?;
                let expr = if self.check(&TokenKind::For) {
                    self.comprehension(ComprehensionKind::List(Box::new(expr)), span)?
                } else if self.check(&TokenKind::Comma) {
                    let mut items = vec![expr];
                    while self.match_token(&TokenKind::Comma) {
                        if self.check(&TokenKind::RightParen) {
                            break;
                        }
                        items.push(self.parse_expression()?);
                    }
                    Expression {
                        kind: ExpressionKind::List(items),
                        span,
                    }
                } else {
                    expr
                };
                self.expect(&TokenKind::RightParen)?;
                return Ok(expr);
            }
            TokenKind::LeftBracket => {
                self.advance();
                if self.match_token(&TokenKind::RightBracket) {
                    return Ok(Expression {
                        kind: ExpressionKind::List(Vec::new()),
                        span,
                    });
                }
                let first = self.parse_expression()?;
                let expr = if self.check(&TokenKind::For) {
                    self.comprehension(ComprehensionKind::List(Box::new(first)), span)?
                } else {
                    let elements = self.parse_elements(first, &TokenKind::RightBracket)?;
                    Expression {
                        kind: ExpressionKind::List(elements),
                        span,
                    }
                };
                self.expect(&TokenKind::RightBracket)?;
                return Ok(expr);
            }
            TokenKind::LeftBrace => {
                self.advance();
                if self.match_token(&TokenKind::RightBrace) {
                    return Ok(Expression {
                        kind: ExpressionKind::Map(Vec::new()),
                        span,
                    });
                }
                let key = self.parse_expression()?;
                if self.check(&TokenKind::For) {
                    let set = self.comprehension(ComprehensionKind::Set(Box::new(key)), span)?;
                    self.expect(&TokenKind::RightBrace)?;
                    return Ok(set);
                }
                if self.check(&TokenKind::Comma) || self.check(&TokenKind::RightBrace) {
                    let elements = self.parse_elements(key, &TokenKind::RightBrace)?;
                    self.expect(&TokenKind::RightBrace)?;
                    return Ok(Expression {
                        kind: ExpressionKind::Set(elements),
                        span,
                    });
                }
                self.expect(&TokenKind::Colon)?;
                let value = self.parse_expression()?;
                let expr = if self.check(&TokenKind::For) {
                    self.comprehension(ComprehensionKind::Map(Box::new(key), Box::new(value)), span)?
                } else {
                    let entries = self.parse_map_entries(key, value)?;
                    Expression {
                        kind: ExpressionKind::Map(entries),
                        span,
                    }
                };
                self.expect(&TokenKind::RightBrace)?;
                return Ok(expr);
            }
            _ => return Err(XeError::new(XeErrorKind::ExpectedExpression, Some(span))),
        };
        self.advance();
        Ok(Expression { kind, span })
    }

    fn parse_arguments(&mut self) -> XeResult<Vec<Expression>> {
        let mut args: Vec<Expression> = Vec::new();
        let mut keywords: Vec<String> = Vec::new();
        while !self.check(&TokenKind::RightParen) {
            let span = self.current_span();
            if let TokenKind::Identifier(name) = self.peek_kind()
                && self.peek_next_kind() == Some(&TokenKind::Equal)
            {
                let name = name.clone();
                if keywords.contains(&name) {
                    return Err(XeError::new(
                        XeErrorKind::Syntax(format!("keyword argument '{name}' is given more than once")),
                        Some(span),
                    ));
                }
                self.advance();
                self.advance();
                let value = self.parse_expression()?;
                keywords.push(name.clone());
                args.push(Expression {
                    kind: ExpressionKind::KeywordArg {
                        name,
                        value: Box::new(value),
                    },
                    span,
                });
            } else {
                if !keywords.is_empty() {
                    return Err(XeError::new(
                        XeErrorKind::Syntax("positional argument cannot follow keyword arguments".to_string()),
                        Some(span),
                    ));
                }
                let arg = self.parse_expression()?;
                if self.check(&TokenKind::For) && args.is_empty() {
                    args.push(self.comprehension(ComprehensionKind::List(Box::new(arg)), span)?);
                    break;
                }
                args.push(arg);
            }
            if !self.match_token(&TokenKind::Comma) {
                break;
            }
        }
        Ok(args)
    }

    fn parse_elements(&mut self, first: Expression, end: &TokenKind) -> XeResult<Vec<Expression>> {
        let mut elements = vec![first];
        while self.match_token(&TokenKind::Comma) {
            if self.check(end) {
                break;
            }
            elements.push(self.parse_expression()?);
        }
        Ok(elements)
    }

    fn fstring(&mut self, parts: Vec<FStringPart>, span: Span) -> XeResult<Expression> {
        let mut result: Option<Expression> = match parts.first() {
            Some(FStringPart::Literal(_)) => None,
            _ => Some(Expression {
                kind: ExpressionKind::String(String::new()),
                span: span.clone(),
            }),
        };
        for part in parts {
            let piece = match part {
                FStringPart::Literal(text) => Expression {
                    kind: ExpressionKind::String(text),
                    span: span.clone(),
                },
                FStringPart::Expression { source, spec, line, column } => {
                    let value = self.parse_embedded(&source, span.source_name.clone(), line, column)?;
                    match spec {
                        None => value,
                        Some(spec) => {
                            if let Err(reason) = check_format_spec(&spec) {
                                return Err(XeError::new(
                                    XeErrorKind::Syntax(format!("invalid format specification \"{spec}\": {reason}")),
                                    Some(span.clone()),
                                ));
                            }
                            Expression {
                                span: value.span.clone(),
                                kind: ExpressionKind::FunctionCall {
                                    name: FSTRING_FORMAT_CALL.to_string(),
                                    args: vec![
                                        value,
                                        Expression {
                                            kind: ExpressionKind::String(spec),
                                            span: span.clone(),
                                        },
                                    ],
                                },
                            }
                        }
                    }
                }
            };
            result = Some(match result {
                None => piece,
                Some(left) => Expression {
                    span: span.clone(),
                    kind: ExpressionKind::BinaryOp {
                        left: Box::new(left),
                        op: BinaryOperator::Add,
                        right: Box::new(piece),
                    },
                },
            });
        }
        Ok(result.unwrap_or(Expression {
            kind: ExpressionKind::String(String::new()),
            span,
        }))
    }

    fn parse_embedded(
        &mut self,
        source: &str,
        source_name: Option<std::sync::Arc<str>>,
        line: usize,
        column: usize,
    ) -> XeResult<Expression> {
        let tokens = Lexer::new_embedded(source, source_name, line, column).tokenize()?;
        let mut parser = Parser::new(tokens);
        parser.depth = self.depth;
        let expr = parser.parse_expression()?;
        if !parser.is_at_end() {
            return Err(XeError::new(
                XeErrorKind::Syntax("unexpected text in f-string expression".to_string()),
                Some(parser.current_span()),
            ));
        }
        Ok(expr)
    }

    fn parse_map_entries(&mut self, key: Expression, value: Expression) -> XeResult<Vec<(Expression, Expression)>> {
        let mut entries = Vec::new();
        {
            entries.push((key, value));

            while self.match_token(&TokenKind::Comma) {
                if self.check(&TokenKind::RightBrace) {
                    break;
                }
                let key = self.parse_expression()?;
                self.expect(&TokenKind::Colon)?;
                let value = self.parse_expression()?;
                entries.push((key, value));
            }
        }
        Ok(entries)
    }

    fn parse_module_path(&mut self) -> XeResult<ModulePath> {
        let mut segments = vec![self.expect_identifier()?];
        while self.match_token(&TokenKind::Dot) {
            segments.push(self.expect_identifier()?);
        }
        Ok(ModulePath { segments })
    }

    /// The binary operator at the current position and how many tokens it spans.
    fn peek_binary_operator(&self) -> Option<(BinaryOperator, usize)> {
        let op = match self.peek_kind() {
            TokenKind::Plus => BinaryOperator::Add,
            TokenKind::Minus => BinaryOperator::Subtract,
            TokenKind::Star => BinaryOperator::Multiply,
            TokenKind::Slash => BinaryOperator::Divide,
            TokenKind::SlashSlash => BinaryOperator::FloorDivide,
            TokenKind::Percent => BinaryOperator::Modulo,
            TokenKind::StarStar => BinaryOperator::Power,
            TokenKind::EqualEqual => BinaryOperator::Equal,
            TokenKind::NotEqual => BinaryOperator::NotEqual,
            TokenKind::Less => BinaryOperator::Less,
            TokenKind::Greater => BinaryOperator::Greater,
            TokenKind::LessEqual => BinaryOperator::LessEqual,
            TokenKind::GreaterEqual => BinaryOperator::GreaterEqual,
            TokenKind::Ampersand => BinaryOperator::BitAnd,
            TokenKind::Pipe => BinaryOperator::BitOr,
            TokenKind::Caret => BinaryOperator::BitXor,
            TokenKind::ShiftLeft => BinaryOperator::ShiftLeft,
            TokenKind::ShiftRight => BinaryOperator::ShiftRight,
            TokenKind::In => BinaryOperator::In,
            TokenKind::Not if self.peek_next_kind() == Some(&TokenKind::In) => {
                return Some((BinaryOperator::NotIn, 2));
            }
            TokenKind::And => BinaryOperator::And,
            TokenKind::Or => BinaryOperator::Or,
            _ => return None,
        };
        Some((op, 1))
    }

    // Helper methods

    fn peek(&self) -> Option<&Token> {
        self.tokens.get(self.pos)
    }

    fn peek_kind(&self) -> &TokenKind {
        self.peek().map(|t| &t.kind).unwrap_or(&TokenKind::Eof)
    }

    fn peek_next_kind(&self) -> Option<&TokenKind> {
        self.tokens.get(self.pos + 1).map(|t| &t.kind)
    }

    fn peek_kind_at(&self, offset: usize) -> Option<&TokenKind> {
        self.tokens.get(self.pos + offset).map(|t| &t.kind)
    }

    fn current_span(&self) -> Span {
        self.peek()
            .map(|t| t.span.clone())
            .unwrap_or_else(|| Span::new(1, 1))
    }

    fn advance(&mut self) -> Option<&Token> {
        if !self.is_at_end() {
            self.pos += 1;
        }
        self.tokens.get(self.pos - 1)
    }

    fn is_at_end(&self) -> bool {
        matches!(self.peek_kind(), TokenKind::Eof)
    }

    fn check(&self, kind: &TokenKind) -> bool {
        std::mem::discriminant(self.peek_kind()) == std::mem::discriminant(kind)
    }

    fn match_token(&mut self, kind: &TokenKind) -> bool {
        if self.check(kind) {
            self.advance();
            true
        } else {
            false
        }
    }

    fn expect(&mut self, kind: &TokenKind) -> XeResult<()> {
        if self.check(kind) {
            self.advance();
            Ok(())
        } else {
            Err(XeError::new(
                XeErrorKind::ExpectedToken(format_token_kind(kind).to_string()),
                Some(self.current_span()),
            ))
        }
    }

    fn expect_block_colon(&mut self) -> XeResult<()> {
        if self.check(&TokenKind::LeftBrace) {
            return Err(self.brace_error());
        }
        self.expect(&TokenKind::Colon)
    }

    fn brace_error(&self) -> XeError {
        let message = match self.check(&TokenKind::RightBrace) {
            true => "unexpected '}'; a block ends where the indentation ends, so no brace is needed",
            false => "expected ':' instead of '{'; the lines of a block are indented, without braces",
        };
        XeError::new(XeErrorKind::Syntax(message.to_string()), Some(self.current_span()))
    }

    fn expect_block(&mut self) -> XeResult<()> {
        if self.match_token(&TokenKind::Indent) {
            return Ok(());
        }
        let message = match self.peek_kind() {
            TokenKind::LeftBrace => "expected an indented block after ':'; the lines of a block are indented, without braces",
            TokenKind::Eof => "expected an indented block after ':', but the file ends here",
            _ => "expected an indented block after ':'; put spaces in front of the lines that belong to it",
        };
        Err(XeError::new(XeErrorKind::Syntax(message.to_string()), Some(self.current_span())))
    }

    fn expect_identifier(&mut self) -> XeResult<String> {
        if let TokenKind::Identifier(name) = self.peek_kind() {
            let name = name.clone();
            self.advance();
            Ok(name)
        } else {
            Err(XeError::new(
                XeErrorKind::ExpectedIdentifier,
                Some(self.current_span()),
            ))
        }
    }

    fn expect_newline(&mut self) -> XeResult<()> {
        if self.check(&TokenKind::Newline) {
            self.advance();
            self.skip_newlines();
            Ok(())
        } else if self.is_at_end() {
            Ok(())
        } else {
            Err(XeError::new(
                XeErrorKind::ExpectedToken("newline".to_string()),
                Some(self.current_span()),
            ))
        }
    }

    fn expect_statement_end(&mut self) -> XeResult<()> {
        if self.check(&TokenKind::Semicolon) {
            self.advance();
            if self.check(&TokenKind::Newline) {
                self.advance();
                self.skip_newlines();
            }
            Ok(())
        } else if self.check(&TokenKind::Newline) {
            self.advance();
            self.skip_newlines();
            Ok(())
        } else if self.is_at_end() || self.check(&TokenKind::Dedent) {
            Ok(())
        } else {
            Err(XeError::new(
                XeErrorKind::ExpectedToken("end of statement".to_string()),
                Some(self.current_span()),
            ))
        }
    }

    fn skip_newlines(&mut self) {
        while self.check(&TokenKind::Newline) {
            self.advance();
        }
    }
}

fn augmented_operator(kind: &TokenKind) -> Option<BinaryOperator> {
    Some(match kind {
        TokenKind::PlusEqual => BinaryOperator::Add,
        TokenKind::MinusEqual => BinaryOperator::Subtract,
        TokenKind::StarEqual => BinaryOperator::Multiply,
        TokenKind::SlashEqual => BinaryOperator::Divide,
        TokenKind::SlashSlashEqual => BinaryOperator::FloorDivide,
        TokenKind::PercentEqual => BinaryOperator::Modulo,
        TokenKind::StarStarEqual => BinaryOperator::Power,
        TokenKind::AmpersandEqual => BinaryOperator::BitAnd,
        TokenKind::PipeEqual => BinaryOperator::BitOr,
        TokenKind::CaretEqual => BinaryOperator::BitXor,
        TokenKind::ShiftLeftEqual => BinaryOperator::ShiftLeft,
        TokenKind::ShiftRightEqual => BinaryOperator::ShiftRight,
        _ => return None,
    })
}

fn format_token_kind(kind: &TokenKind) -> &'static str {
    match kind {
        TokenKind::Number(_) => "number",
        TokenKind::String(_) => "string",
        TokenKind::FString(_) => "f-string",
        TokenKind::RustCode(_) => "Rust code",
        TokenKind::True => "true",
        TokenKind::False => "false",
        TokenKind::Identifier(_) => "identifier",
        TokenKind::If => "if",
        TokenKind::Else => "else",
        TokenKind::Elif => "elif",
        TokenKind::Function => "fun",
        TokenKind::While => "while",
        TokenKind::For => "for",
        TokenKind::In => "in",
        TokenKind::Repeat => "repeat",
        TokenKind::Times => "times",
        TokenKind::And => "and",
        TokenKind::Or => "or",
        TokenKind::Not => "not",
        TokenKind::Return => "return",
        TokenKind::Break => "break",
        TokenKind::Continue => "continue",
        TokenKind::Import => "import",
        TokenKind::From => "from",
        TokenKind::Struct => "struct",
        TokenKind::Finally => "finally",
        TokenKind::Const => "const",
        TokenKind::Semicolon => ";",
        TokenKind::Global => "global",
        TokenKind::Nonlocal => "nonlocal",
        TokenKind::None => "none",
        TokenKind::Pass => "pass",
        TokenKind::Try => "try",
        TokenKind::Catch => "catch",
        TokenKind::Lambda => "lambda",
        TokenKind::As => "as",
        TokenKind::Plus => "+",
        TokenKind::Minus => "-",
        TokenKind::Star => "*",
        TokenKind::Slash => "/",
        TokenKind::Percent => "%",
        TokenKind::StarStar => "**",
        TokenKind::SlashSlash => "//",
        TokenKind::PlusEqual => "+=",
        TokenKind::MinusEqual => "-=",
        TokenKind::StarEqual => "*=",
        TokenKind::SlashEqual => "/=",
        TokenKind::SlashSlashEqual => "//=",
        TokenKind::PercentEqual => "%=",
        TokenKind::StarStarEqual => "**=",
        TokenKind::Equal => "=",
        TokenKind::EqualEqual => "==",
        TokenKind::NotEqual => "!=",
        TokenKind::Less => "<",
        TokenKind::Greater => ">",
        TokenKind::LessEqual => "<=",
        TokenKind::GreaterEqual => ">=",
        TokenKind::Ampersand => "&",
        TokenKind::AmpersandEqual => "&=",
        TokenKind::PipeEqual => "|=",
        TokenKind::Caret => "^",
        TokenKind::CaretEqual => "^=",
        TokenKind::Tilde => "~",
        TokenKind::ShiftLeft => "<<",
        TokenKind::ShiftLeftEqual => "<<=",
        TokenKind::ShiftRight => ">>",
        TokenKind::ShiftRightEqual => ">>=",
        TokenKind::LeftParen => "(",
        TokenKind::RightParen => ")",
        TokenKind::LeftBracket => "[",
        TokenKind::RightBracket => "]",
        TokenKind::LeftBrace => "{",
        TokenKind::RightBrace => "}",
        TokenKind::Arrow => "->",
        TokenKind::Colon => ":",
        TokenKind::Comma => ",",
        TokenKind::Dot => ".",
        TokenKind::Pipe => "|",
        TokenKind::Newline => "newline",
        TokenKind::Indent => "indent",
        TokenKind::Dedent => "dedent",
        TokenKind::Eof => "end of file",
    }
}

/// Checks the syntax of an f-string format specification, as the `format` builtin parses it.
fn check_format_spec(spec: &str) -> Result<(), String> {
    let chars: Vec<char> = spec.chars().collect();
    let is_align = |c: char| matches!(c, '<' | '>' | '^' | '=');
    let mut at = 0;
    if chars.len() >= 2 && is_align(chars[1]) {
        at = 2;
    } else if !chars.is_empty() && is_align(chars[0]) {
        at = 1;
    }
    for flag in [&['+', '-', ' '][..], &['#'], &['0']] {
        if at < chars.len() && flag.contains(&chars[at]) {
            at += 1;
        }
    }
    let digits = |at: &mut usize, what: &str| -> Result<bool, String> {
        let start = *at;
        while *at < chars.len() && chars[*at].is_ascii_digit() {
            *at += 1;
        }
        if *at - start > 6 {
            return Err(format!("the {what} is too large"));
        }
        Ok(*at > start)
    };
    digits(&mut at, "width")?;
    if at < chars.len() && matches!(chars[at], ',' | '_') {
        at += 1;
    }
    if at < chars.len() && chars[at] == '.' {
        at += 1;
        if !digits(&mut at, "precision")? {
            return Err("a precision is missing after '.'".to_string());
        }
    }
    if at < chars.len() {
        if !"sdfFeEgGxXobc%".contains(chars[at]) {
            return Err(format!("unknown format type '{}'", chars[at]));
        }
        at += 1;
    }
    match chars.get(at) {
        Some(c) => Err(format!("unexpected '{c}'")),
        None => Ok(()),
    }
}

fn loop_target_expression(target: LoopTarget, span: &Span) -> Expression {
    match target {
        LoopTarget::Name(name) => Expression {
            kind: ExpressionKind::Identifier(name),
            span: span.clone(),
        },
        LoopTarget::Group(targets, span) => Expression {
            kind: ExpressionKind::List(targets.into_iter().map(|target| loop_target_expression(target, &span)).collect()),
            span,
        },
    }
}

pub fn annotation_text(annotation: &TypeAnnotation) -> String {
    fn path(expression: &Expression) -> String {
        match &expression.kind {
            ExpressionKind::Identifier(name) => name.clone(),
            ExpressionKind::FieldAccess { object, field } => format!("{}.{field}", path(object)),
            _ => String::new(),
        }
    }
    let options: Vec<String> = annotation
        .options
        .iter()
        .map(|option| match option {
            TypeOption::Plain(plain) => plain.name().to_string(),
            TypeOption::Items(kind, items) => {
                let items: Vec<String> = items.iter().map(annotation_text).collect();
                format!("{}[{}]", kind.name(), items.join(", "))
            }
            TypeOption::Named(name) => path(name),
        })
        .collect();
    options.join(" or ")
}
