use std::fmt;
use std::sync::Arc;

#[derive(Debug, Clone)]
pub struct Span {
    pub line: usize,
    pub column: usize,
    pub source_name: Option<Arc<str>>,
}

impl Span {
    pub fn new(line: usize, column: usize) -> Self {
        Self {
            line,
            column,
            source_name: None,
        }
    }

    pub fn with_source(line: usize, column: usize, source_name: Arc<str>) -> Self {
        Self {
            line,
            column,
            source_name: Some(source_name),
        }
    }
}

impl fmt::Display for Span {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "line {}, column {}", self.line, self.column)
    }
}

#[derive(Debug, Clone)]
#[allow(dead_code)]
pub enum XeErrorKind {
    // Lexer errors
    UnexpectedCharacter(char),
    UnterminatedString,
    InvalidNumber(String),

    // Parser errors
    UnexpectedToken(String),
    ExpectedToken(String),
    ExpectedExpression,
    ExpectedIdentifier,
    InvalidIndentation(String),
    NestingTooDeep,
    Syntax(String),

    // Semantic errors
    UndefinedVariable(String),
    UndefinedFunction(String),
    WrongArgumentCount {
        name: String,
        expected: usize,
        got: usize,
    },
    TypeMismatch {
        expected: String,
        got: String,
    },
    CannotRedefineBuiltin(String),
    DuplicateFunction(String),
    ReturnOutsideFunction,
    BreakOutsideLoop,
    ContinueOutsideLoop,
    ModuleNotFound(String),
    CircularImport(String),
    ImportNotTopLevel,
    ImportAfterExecutableStatement,
    ImportedNameNotFound {
        module: String,
        name: String,
    },
    DuplicateImport(String),
    ImportNameConflict(String),
    GlobalOutsideFunction,
    InvalidGlobal(String),
    LocalUsedBeforeAssignment(String),
    DuplicateParameter(String),
    InvalidAssignmentTarget(String),
    ModuleUsedAsValue(String),
    NotCallable(String),
    MaybeUnassigned(String),
    NestedDefinition,
    InvalidOperation(String),

    // General
    IoError(String),
}

#[derive(Debug, Clone)]
#[allow(dead_code)]
pub struct XeError {
    pub kind: XeErrorKind,
    pub span: Option<Span>,
    pub message: String,
}

impl XeError {
    pub fn new(kind: XeErrorKind, span: Option<Span>) -> Self {
        let message = demangle(&Self::format_message(&kind));
        Self {
            kind,
            span,
            message,
        }
    }

    fn format_message(kind: &XeErrorKind) -> String {
        match kind {
            XeErrorKind::UnexpectedCharacter(c) => format!("unexpected character '{c}'"),
            XeErrorKind::UnterminatedString => "unterminated string literal".to_string(),
            XeErrorKind::InvalidNumber(s) => format!("invalid number '{s}'"),
            XeErrorKind::UnexpectedToken(t) => format!("unexpected token '{t}'"),
            XeErrorKind::ExpectedToken(t) => format!("expected '{t}'"),
            XeErrorKind::ExpectedExpression => "expected expression".to_string(),
            XeErrorKind::ExpectedIdentifier => "expected identifier".to_string(),
            XeErrorKind::InvalidIndentation(why) => format!("invalid indentation: {why}"),
            XeErrorKind::NestingTooDeep => "expression nested too deeply".to_string(),
            XeErrorKind::Syntax(msg) => msg.clone(),
            XeErrorKind::UndefinedVariable(name) => format!("undefined variable '{name}'"),
            XeErrorKind::UndefinedFunction(name) => format!("undefined function '{name}'"),
            XeErrorKind::WrongArgumentCount {
                name,
                expected,
                got,
            } => {
                format!(
                    "function '{name}' expects {}, got {got}",
                    crate::semantic::argument_count(&expected.to_string())
                )
            }
            XeErrorKind::TypeMismatch { expected, got } => {
                format!("type mismatch: expected {expected}, got {got}")
            }
            XeErrorKind::CannotRedefineBuiltin(name) => {
                format!("cannot redefine built-in function '{name}'")
            }
            XeErrorKind::DuplicateFunction(name) => {
                format!("function '{name}' is already defined")
            }
            XeErrorKind::ReturnOutsideFunction => {
                "return can only be used inside a function".to_string()
            }
            XeErrorKind::BreakOutsideLoop => "break can only be used inside a loop".to_string(),
            XeErrorKind::ContinueOutsideLoop => {
                "continue can only be used inside a loop".to_string()
            }
            XeErrorKind::ModuleNotFound(module) => {
                format!("module '{module}' could not be found")
            }
            XeErrorKind::CircularImport(path) => {
                format!("circular import detected: {path}")
            }
            XeErrorKind::ImportNotTopLevel => {
                "import statements are only allowed at the top level".to_string()
            }
            XeErrorKind::ImportAfterExecutableStatement => {
                "import statements must appear before executable top-level statements".to_string()
            }
            XeErrorKind::ImportedNameNotFound { module, name } => {
                format!("module '{module}' does not export '{name}'")
            }
            XeErrorKind::DuplicateImport(name) => {
                format!("'{name}' is imported more than once")
            }
            XeErrorKind::ImportNameConflict(name) => {
                format!(
                    "imported name '{name}' conflicts with an existing name in this module"
                )
            }
            XeErrorKind::GlobalOutsideFunction => {
                "'global' can only be used inside a function".to_string()
            }
            XeErrorKind::InvalidGlobal(msg) => msg.clone(),
            XeErrorKind::LocalUsedBeforeAssignment(name) => format!(
                "local variable '{name}' is used before it is assigned; '{name}' is assigned in this function, so it is local here. Add 'global {name}' to use the module-level variable"
            ),
            XeErrorKind::DuplicateParameter(name) => {
                format!("duplicate parameter or field name '{name}'")
            }
            XeErrorKind::InvalidAssignmentTarget(msg) => msg.clone(),
            XeErrorKind::ModuleUsedAsValue(name) => format!(
                "module '{name}' cannot be used as a value; access its members like '{name}.name'"
            ),
            XeErrorKind::NotCallable(what) => format!("{what} is not a function"),
            XeErrorKind::MaybeUnassigned(name) => format!(
                "variable '{name}' might not be assigned yet; assign it on every path before using it"
            ),
            XeErrorKind::NestedDefinition => {
                "structs can only be defined at the top level of a module, inside a function or inside another struct".to_string()
            }
            XeErrorKind::InvalidOperation(msg) => msg.clone(),
            XeErrorKind::IoError(msg) => format!("I/O error: {msg}"),
        }
    }

    pub fn render_with_source(&self, source: &str) -> String {
        match &self.span {
            Some(span) => {
                let line_text = source
                    .lines()
                    .nth(span.line.saturating_sub(1))
                    .unwrap_or_default();
                let caret_column = span.column.saturating_sub(1);
                let caret_padding = " ".repeat(caret_column);
                let header = match &span.source_name {
                    Some(source_name) => {
                        format!("Error in {} at {}: {}", source_name, span, self.message)
                    }
                    None => format!("Error at {}: {}", span, self.message),
                };

                format!("{header}\n{line_text}\n{caret_padding}^")
            }
            None => self.to_string(),
        }
    }
}

impl fmt::Display for XeError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match &self.span {
            Some(span) => write!(f, "Error at {}: {}", span, self.message),
            None => write!(f, "Error: {}", self.message),
        }
    }
}

impl std::error::Error for XeError {}

/// Removes the module prefix the linker adds to names (`xe_m0_add` -> `add`).
pub fn demangle(text: &str) -> String {
    let text = demangle_members(text, "xe_s_", crate::ast::split_method_symbol);
    let text = demangle_members(&text, "xe_v_", crate::ast::split_variant_symbol);
    demangle_modules(&text)
}

fn demangle_members(text: &str, prefix: &str, split: fn(&str) -> Option<(&str, &str)>) -> String {
    let mut output = String::with_capacity(text.len());
    let mut rest = text;
    while let Some(position) = rest.find(prefix) {
        output.push_str(&rest[..position]);
        let candidate = &rest[position..];
        let end = candidate
            .find(|c: char| !(c.is_alphanumeric() || c == '_'))
            .unwrap_or(candidate.len());
        let at_word_start = !output
            .chars()
            .last()
            .is_some_and(|c| c.is_alphanumeric() || c == '_');
        match split(&candidate[..end]).filter(|_| at_word_start) {
            Some((struct_symbol, method)) => {
                output.push_str(&demangle_modules(struct_symbol));
                output.push('.');
                output.push_str(method);
                rest = &candidate[end..];
            }
            None => {
                output.push_str(prefix);
                rest = &candidate[prefix.len()..];
            }
        }
    }
    output.push_str(rest);
    output
}

fn demangle_modules(text: &str) -> String {
    let mut output = String::with_capacity(text.len());
    let mut rest = text;
    while let Some(position) = rest.find("xe_m") {
        output.push_str(&rest[..position]);
        let after = &rest[position + 4..];
        let digits = after.len() - after.trim_start_matches(|c: char| c.is_ascii_digit()).len();
        let at_word_start = !output
            .chars()
            .last()
            .is_some_and(|c| c.is_alphanumeric() || c == '_');
        if digits > 0 && after[digits..].starts_with('_') && at_word_start {
            rest = &after[digits + 1..];
            if rest.starts_with(|c: char| c.is_ascii_digit()) {
                let end = rest
                    .find(|c: char| !(c.is_alphanumeric() || c == '_'))
                    .unwrap_or(rest.len());
                output.push_str(&crate::nesting::display_symbol_body(&rest[..end]));
                rest = &rest[end..];
            }
        } else {
            output.push_str("xe_m");
            rest = after;
        }
    }
    output.push_str(rest);
    output
}

pub type XeResult<T> = Result<T, XeError>;
