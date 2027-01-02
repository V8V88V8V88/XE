use std::fmt;
use std::sync::Arc;
use crate::builtins::Builtin;
use crate::error::Span;

/// A number literal: whole numbers without `.` or an exponent are 64-bit integers.
#[derive(Debug, Clone, Copy, PartialEq)]
pub enum NumberLiteral {
    Int(i64),
    Float(f64),
}

#[derive(Debug, Clone, PartialEq)]
pub enum XeType {
    /// Any number: an integer or a float (`XeNum` at runtime).
    Number,
    /// A number known to be an integer, compiled to a native `i64`. Shown to users as
    /// "number"; it is a refinement of `Number`.
    Int,
    Text,
    Boolean,
    /// Lists, maps, structs and functions are shared references to dynamic values.
    List,
    Map,
    Struct(String),
    Enum(String),
    Function,
    Void,
    Unknown,
}

impl XeType {
    pub fn is_compatible(&self, other: &XeType) -> bool {
        match (self, other) {
            (XeType::Unknown, _) | (_, XeType::Unknown) => true,
            (XeType::Int, XeType::Number) | (XeType::Number, XeType::Int) => true,
            _ => self == other,
        }
    }

    pub fn is_number(&self) -> bool {
        matches!(self, XeType::Number | XeType::Int)
    }

    /// The type of a value that may come from either of two places: `Int` and `Number`
    /// join to `Number`; other different types have no join.
    pub fn join(&self, other: &XeType) -> Option<XeType> {
        if self == other {
            Some(self.clone())
        } else if self.is_number() && other.is_number() {
            Some(XeType::Number)
        } else {
            None
        }
    }

    /// True when the Rust representation of this type is the dynamic `XeValue`.
    pub fn is_dynamic(&self) -> bool {
        matches!(
            self,
            XeType::Unknown
                | XeType::List
                | XeType::Map
                | XeType::Struct(_)
                | XeType::Enum(_)
                | XeType::Function
        )
    }

    /// Numbers and booleans are passed to the runtime by value.
    pub fn is_scalar_copy(&self) -> bool {
        matches!(self, XeType::Number | XeType::Int | XeType::Boolean)
    }

    /// Number, text and boolean have native (unboxed) Rust representations.
    pub fn is_scalar(&self) -> bool {
        matches!(self, XeType::Number | XeType::Int | XeType::Text | XeType::Boolean)
    }

    pub fn name(&self) -> String {
        self.to_string()
    }

    pub fn to_rust_type(&self) -> String {
        match self {
            XeType::Number => "XeNum".to_string(),
            XeType::Int => "i64".to_string(),
            XeType::Text => "XeStr".to_string(),
            XeType::Boolean => "bool".to_string(),
            XeType::Void => "()".to_string(),
            _ => "XeValue".to_string(),
        }
    }
}

impl fmt::Display for XeType {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            XeType::Number | XeType::Int => write!(f, "number"),
            XeType::Text => write!(f, "text"),
            XeType::Boolean => write!(f, "boolean"),
            XeType::List => write!(f, "list"),
            XeType::Map => write!(f, "map"),
            XeType::Struct(name) => write!(f, "struct {name}"),
            XeType::Enum(name) => write!(f, "enum {name}"),
            XeType::Function => write!(f, "function"),
            XeType::Void => write!(f, "none"),
            XeType::Unknown => write!(f, "unknown"),
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum PlainType {
    Any,
    Int,
    Float,
    Number,
    Text,
    Boolean,
    List,
    Map,
    Set,
    Function,
    None,
}

impl PlainType {
    pub const ALL: [(&'static str, PlainType); 11] = [
        ("any", PlainType::Any),
        ("int", PlainType::Int),
        ("float", PlainType::Float),
        ("number", PlainType::Number),
        ("text", PlainType::Text),
        ("boolean", PlainType::Boolean),
        ("list", PlainType::List),
        ("map", PlainType::Map),
        ("set", PlainType::Set),
        ("function", PlainType::Function),
        ("none", PlainType::None),
    ];

    pub fn name(self) -> &'static str {
        PlainType::ALL.iter().find(|(_, ty)| *ty == self).map_or("any", |(name, _)| name)
    }
}

#[derive(Debug, Clone)]
pub enum TypeOption {
    Plain(PlainType),
    Items(PlainType, Vec<TypeAnnotation>),
    Named(Expression),
}

#[derive(Debug, Clone)]
pub struct TypeAnnotation {
    pub options: Vec<TypeOption>,
    pub span: Span,
}

#[derive(Debug, Clone, PartialEq)]
pub enum CheckedOption {
    Plain(PlainType),
    Items(PlainType, Vec<CheckedType>),
    Struct(String),
    Enum(String, Vec<String>),
}

#[derive(Debug, Clone, PartialEq)]
pub struct CheckedType {
    pub options: Vec<CheckedOption>,
    pub text: String,
}

fn agreed(verdicts: impl Iterator<Item = Option<bool>>) -> Option<bool> {
    let verdicts: Vec<Option<bool>> = verdicts.collect();
    if verdicts.iter().all(|verdict| *verdict == Some(true)) {
        Some(true)
    } else if verdicts.iter().all(|verdict| *verdict == Some(false)) {
        Some(false)
    } else {
        None
    }
}

impl CheckedOption {
    fn name(&self) -> String {
        match self {
            CheckedOption::Plain(plain) => plain.name().to_string(),
            CheckedOption::Items(kind, items) if items.iter().any(|item| item.options.is_empty()) => {
                kind.name().to_string()
            }
            CheckedOption::Items(kind, items) => {
                let items: Vec<&str> = items.iter().map(|item| item.text.as_str()).collect();
                format!("{}[{}]", kind.name(), items.join(", "))
            }
            CheckedOption::Struct(name) | CheckedOption::Enum(name, _) => crate::error::demangle(name),
        }
    }

    fn fits(&self, wanted: &CheckedOption) -> Option<bool> {
        use CheckedOption::{Items, Plain};
        use PlainType::{Any, Float, Int, Number};
        match (self, wanted) {
            (_, Plain(Any)) => Some(true),
            (Plain(Any), _) => None,
            (Plain(Int | Number | Float), Plain(Number | Float)) => Some(true),
            (Plain(Number | Float), Plain(Int)) => None,
            (Plain(known) | Items(known, _), Plain(kind)) => Some(known == kind),
            (Plain(known), Items(kind, _)) => (known != kind).then_some(false),
            (Items(known, _), Items(kind, _)) if known != kind => Some(false),
            (Items(_, items), Items(_, wanted)) => {
                let verdicts: Vec<Option<bool>> = items.iter().zip(wanted).map(|(item, wanted)| item.fits(wanted)).collect();
                match verdicts.contains(&Some(false)) {
                    true => Some(false),
                    false => agreed(verdicts.into_iter()),
                }
            }
            (known, wanted) => Some(known == wanted),
        }
    }
}

impl CheckedType {
    pub fn storage(&self) -> XeType {
        let [option] = self.options.as_slice() else {
            return XeType::Unknown;
        };
        match option {
            CheckedOption::Struct(name) => XeType::Struct(name.clone()),
            CheckedOption::Enum(name, _) => XeType::Enum(name.clone()),
            CheckedOption::Plain(plain) | CheckedOption::Items(plain, _) => match plain {
                PlainType::Int => XeType::Int,
                PlainType::Number | PlainType::Float => XeType::Number,
                PlainType::Text => XeType::Text,
                PlainType::Boolean => XeType::Boolean,
                PlainType::List => XeType::List,
                PlainType::Map => XeType::Map,
                PlainType::Function => XeType::Function,
                PlainType::Any | PlainType::Set | PlainType::None => XeType::Unknown,
            },
        }
    }

    pub fn has(&self, plain: PlainType) -> bool {
        self.options.iter().any(|option| {
            matches!(option, CheckedOption::Plain(known) | CheckedOption::Items(known, _) if *known == plain)
        })
    }

    pub fn new(options: Vec<CheckedOption>) -> Self {
        let names: Vec<String> = options.iter().map(CheckedOption::name).collect();
        CheckedType { options, text: names.join(" or ") }
    }

    pub fn plain(plain: PlainType) -> Self {
        CheckedType::new(vec![CheckedOption::Plain(plain)])
    }

    pub fn collection(kind: PlainType, items: Vec<CheckedType>) -> Self {
        CheckedType::new(vec![CheckedOption::Items(kind, items)])
    }

    pub fn has_items(&self) -> bool {
        !self.has(PlainType::Any) && self.options.iter().any(|option| matches!(option, CheckedOption::Items(..)))
    }

    pub fn only_items(&self) -> Option<(PlainType, &[CheckedType])> {
        let mut options = self.options.iter().filter(|option| **option != CheckedOption::Plain(PlainType::None));
        match (options.next(), options.next()) {
            (Some(CheckedOption::Items(kind, items)), None) => Some((*kind, items)),
            _ => None,
        }
    }

    pub fn joined_items(&self) -> Option<(PlainType, Vec<CheckedType>)> {
        let mut joined: Option<(PlainType, Vec<CheckedType>)> = None;
        for option in self.options.iter().filter(|option| **option != CheckedOption::Plain(PlainType::None)) {
            let CheckedOption::Items(kind, items) = option else {
                return None;
            };
            joined = Some(match joined {
                None => (*kind, items.clone()),
                Some((known, _)) if known != *kind => return None,
                Some((_, known)) => (*kind, known.into_iter().zip(items).map(|(a, b)| a.merge(b.clone())).collect()),
            });
        }
        joined
    }

    pub fn outer(&self) -> CheckedType {
        let outer = |option: &CheckedOption| match option {
            CheckedOption::Items(kind, _) => CheckedOption::Plain(*kind),
            option => option.clone(),
        };
        CheckedType { options: self.options.iter().map(outer).collect(), text: self.text.clone() }
    }

    pub fn merge(mut self, other: CheckedType) -> CheckedType {
        for option in other.options {
            if !self.options.contains(&option) {
                self.options.push(option);
            }
        }
        CheckedType::new(self.options)
    }

    pub fn fits(&self, wanted: &CheckedType) -> Option<bool> {
        let verdicts = self.options.iter().map(|option| {
            let one = wanted.options.iter().map(|wanted| option.fits(wanted));
            one.fold(Some(false), |best, verdict| match (best, verdict) {
                (Some(true), _) | (_, Some(true)) => Some(true),
                (None, _) | (_, None) => None,
                _ => Some(false),
            })
        });
        agreed(verdicts)
    }

    pub fn stores_integers(&self) -> bool {
        self.has(PlainType::Int)
            && ![PlainType::Number, PlainType::Float, PlainType::Any].into_iter().any(|plain| self.has(plain))
    }

    pub fn accepts_none(&self) -> bool {
        self.has(PlainType::None) || self.has(PlainType::Any)
    }

    pub fn accepts(&self, value: &TypedExpression) -> Option<bool> {
        if self.has(PlainType::Any) {
            return Some(true);
        }
        let any_number = self.has(PlainType::Number) || self.has(PlainType::Float);
        let shared = |matches: bool, built_here: bool| match (matches, built_here) {
            (false, _) => Some(false),
            (true, true) => Some(true),
            (true, false) => None,
        };
        match &value.kind {
            TypedExpressionKind::None => return Some(self.has(PlainType::None)),
            TypedExpressionKind::Set(_) => return Some(self.has(PlainType::Set)),
            TypedExpressionKind::Number(NumberLiteral::Float(number)) if number.fract() != 0.0 => {
                return Some(any_number);
            }
            _ => {}
        }
        match &value.ty {
            XeType::Unknown => None,
            XeType::Void => Some(self.has(PlainType::None)),
            XeType::Int => Some(any_number || self.has(PlainType::Int)),
            XeType::Number if any_number => Some(true),
            XeType::Number if self.has(PlainType::Int) => None,
            XeType::Number => Some(false),
            XeType::Text => Some(self.has(PlainType::Text)),
            XeType::Boolean => Some(self.has(PlainType::Boolean)),
            XeType::List => {
                shared(self.has(PlainType::List), matches!(value.kind, TypedExpressionKind::List(_)))
            }
            XeType::Map => shared(self.has(PlainType::Map), matches!(value.kind, TypedExpressionKind::Map(_))),
            XeType::Function => shared(
                self.has(PlainType::Function),
                matches!(value.kind, TypedExpressionKind::Closure { .. } | TypedExpressionKind::Lambda { .. }),
            ),
            XeType::Struct(name) => shared(
                self.options.iter().any(|option| matches!(option, CheckedOption::Struct(known) if known == name)),
                matches!(&value.kind, TypedExpressionKind::FunctionCall { name: called, .. } if called == name),
            ),
            XeType::Enum(name) => shared(
                self.options.iter().any(|option| matches!(option, CheckedOption::Enum(known, _) if known == name)),
                false,
            ),
        }
    }
}

pub type FieldTypes = Vec<Option<Arc<CheckedType>>>;

#[derive(Debug, Clone)]
pub struct TypeCheck {
    pub value: TypedExpression,
    pub wanted: Arc<CheckedType>,
    pub what: String,
}

#[derive(Debug, Clone, Default)]
pub struct Signature {
    pub params: Vec<Option<TypeAnnotation>>,
    pub returns: Option<TypeAnnotation>,
}

#[derive(Debug, Clone)]
pub struct Program {
    pub statements: Vec<Statement>,
}

#[derive(Debug, Clone)]
pub struct ModulePath {
    pub segments: Vec<String>,
}

impl ModulePath {
    pub fn as_string(&self) -> String {
        self.segments.join(".")
    }
}

#[derive(Debug, Clone)]
pub struct Statement {
    pub kind: StatementKind,
    pub span: Span,
}

#[derive(Debug, Clone)]
pub enum StatementKind {
    Import {
        module: ModulePath,
        alias: Option<String>,
    },
    FromImport {
        module: ModulePath,
        /// (imported name, local name)
        names: Vec<(String, String)>,
    },
    Global {
        names: Vec<String>,
    },
    Nonlocal {
        names: Vec<String>,
    },
    Assignment {
        name: String,
        value: Expression,
        annotation: Option<TypeAnnotation>,
    },
    If {
        condition: Expression,
        then_block: Vec<Statement>,
        else_block: Option<Vec<Statement>>,
    },
    While {
        condition: Expression,
        body: Vec<Statement>,
    },
    Repeat {
        count: Expression,
        body: Vec<Statement>,
    },
    For {
        variables: Vec<String>,
        iterable: Expression,
        body: Vec<Statement>,
    },
    FunctionDef {
        name: String,
        params: Vec<String>,
        defaults: Vec<Expression>,
        variadic: bool,
        types: Signature,
        body: Vec<Statement>,
    },
    Rust {
        code: Arc<str>,
        line: usize,
    },
    StructDef {
        name: String,
        fields: Vec<String>,
        types: Vec<Option<TypeAnnotation>>,
        defaults: Vec<Expression>,
        methods: Vec<Statement>,
    },
    Unpack {
        targets: Vec<Expression>,
        value: Expression,
    },
    EnumDef {
        name: String,
        variants: Vec<EnumVariant>,
        methods: Vec<Statement>,
    },
    Match {
        subject: Expression,
        cases: Vec<MatchCase>,
    },
    /// `object[index] = value`, or `object[index] op= value` when `op` is set.
    IndexAssignment {
        object: Expression,
        index: Expression,
        value: Expression,
        op: Option<BinaryOperator>,
    },
    /// `object.field = value`, or `object.field op= value` when `op` is set.
    FieldAssignment {
        object: Expression,
        field: String,
        value: Expression,
        op: Option<BinaryOperator>,
    },
    Try {
        body: Vec<Statement>,
        catch_variable: Option<String>,
        handler: Option<Vec<Statement>>,
        finally: Option<Vec<Statement>>,
    },
    Const {
        name: String,
        value: Expression,
        annotation: Option<TypeAnnotation>,
    },
    Test {
        name: String,
        body: Vec<Statement>,
    },
    Return {
        value: Option<Expression>,
    },
    Break,
    Continue,
    Pass,
    Expression(Expression),
}

#[derive(Debug, Clone)]
pub struct Expression {
    pub kind: ExpressionKind,
    pub span: Span,
}

#[derive(Debug, Clone)]
pub enum ExpressionKind {
    // Literals
    Number(NumberLiteral),
    String(String),
    Boolean(bool),
    None,
    List(Vec<Expression>),
    Set(Vec<Expression>),
    Map(Vec<(Expression, Expression)>),

    // Variable
    Identifier(String),

    // Operations
    BinaryOp {
        left: Box<Expression>,
        op: BinaryOperator,
        right: Box<Expression>,
    },
    UnaryOp {
        op: UnaryOperator,
        operand: Box<Expression>,
    },
    Comparison {
        first: Box<Expression>,
        rest: Vec<(BinaryOperator, Expression)>,
    },

    /// Call of a named function or of a variable holding a function: `name(args)`.
    FunctionCall {
        name: String,
        args: Vec<Expression>,
    },
    /// `object.method(args)`: a module function, a function called with `object` as its
    /// first argument, or a function stored in a field.
    MethodCall {
        object: Box<Expression>,
        method: String,
        function: Option<String>,
        args: Vec<Expression>,
    },
    /// Call of any other expression, e.g. `make_adder(1)(2)`.
    Call {
        callee: Box<Expression>,
        args: Vec<Expression>,
    },
    Lambda {
        params: Vec<String>,
        body: Box<Expression>,
    },

    // Index access: list[index] or map[key]
    Index {
        object: Box<Expression>,
        index: Box<Expression>,
    },
    Slice {
        object: Box<Expression>,
        start: Option<Box<Expression>>,
        end: Option<Box<Expression>>,
        step: Option<Box<Expression>>,
    },

    // Field access: obj.field
    FieldAccess {
        object: Box<Expression>,
        field: String,
    },

    Conditional {
        condition: Box<Expression>,
        then_value: Box<Expression>,
        else_value: Box<Expression>,
    },
    Comprehension {
        kind: ComprehensionKind,
        clauses: Vec<ComprehensionClause>,
    },
    KeywordArg {
        name: String,
        value: Box<Expression>,
    },
}

#[derive(Debug, Clone)]
pub struct EnumVariant {
    pub name: String,
    pub fields: Option<Vec<String>>,
    pub types: Vec<Option<TypeAnnotation>>,
    pub span: Span,
}

#[derive(Debug, Clone)]
pub struct MatchCase {
    pub pattern: Pattern,
    pub guard: Option<Expression>,
    pub body: Vec<Statement>,
    pub span: Span,
}

#[derive(Debug, Clone)]
pub struct Pattern {
    pub kind: PatternKind,
    pub span: Span,
}

#[derive(Debug, Clone)]
pub enum PatternKind {
    Wildcard,
    Capture(String),
    Literal(Expression),
    Value(Expression),
    Class {
        path: Expression,
        positional: Vec<Pattern>,
        keywords: Vec<(String, Pattern)>,
    },
    List {
        before: Vec<Pattern>,
        rest: Option<Option<String>>,
        after: Vec<Pattern>,
    },
    Or(Vec<Pattern>),
}

impl Pattern {
    pub fn is_irrefutable(&self) -> bool {
        match &self.kind {
            PatternKind::Wildcard | PatternKind::Capture(_) => true,
            PatternKind::Or(alternatives) => alternatives.iter().any(Pattern::is_irrefutable),
            _ => false,
        }
    }

    pub fn capture_names(&self, names: &mut Vec<String>) {
        match &self.kind {
            PatternKind::Capture(name) => names.push(name.clone()),
            PatternKind::Class {
                positional, keywords, ..
            } => {
                for pattern in positional {
                    pattern.capture_names(names);
                }
                for (_, pattern) in keywords {
                    pattern.capture_names(names);
                }
            }
            PatternKind::List { before, rest, after } => {
                for pattern in before {
                    pattern.capture_names(names);
                }
                if let Some(Some(name)) = rest {
                    names.push(name.clone());
                }
                for pattern in after {
                    pattern.capture_names(names);
                }
            }
            PatternKind::Or(alternatives) => {
                if let Some(first) = alternatives.first() {
                    first.capture_names(names);
                }
            }
            PatternKind::Wildcard | PatternKind::Literal(_) | PatternKind::Value(_) => {}
        }
    }
}

pub fn match_is_exhaustive(cases: &[MatchCase]) -> bool {
    cases
        .iter()
        .any(|case| case.guard.is_none() && case.pattern.is_irrefutable())
}

#[derive(Debug, Clone)]
pub enum ComprehensionKind {
    List(Box<Expression>),
    Set(Box<Expression>),
    Map(Box<Expression>, Box<Expression>),
}

#[derive(Debug, Clone)]
pub enum ComprehensionClause {
    For {
        variables: Vec<String>,
        iterable: Expression,
        unpack: bool,
    },
    If(Expression),
}

#[derive(Debug, Clone, Copy, PartialEq)]
pub enum BinaryOperator {
    // Arithmetic
    Add,
    Subtract,
    Multiply,
    Divide,
    FloorDivide,
    Modulo,
    Power,

    BitAnd,
    BitOr,
    BitXor,
    ShiftLeft,
    ShiftRight,

    // Comparison
    Equal,
    NotEqual,
    Less,
    Greater,
    LessEqual,
    GreaterEqual,
    In,
    NotIn,

    // Logical
    And,
    Or,
}

#[derive(Debug, Clone, Copy, PartialEq)]
pub enum UnaryOperator {
    Negate,
    Not,
    BitNot,
}

/// Precedence of the prefix `not` operator: below comparisons, above `and`.
/// The call name an f-string `{expr:spec}` lowers to; it always means the builtin `format`.
pub const FSTRING_FORMAT_CALL: &str = "f-string format";

pub const NOT_PRECEDENCE: u8 = 3;
/// Precedence of unary minus: below `**`, above `*`.
pub const NEGATE_PRECEDENCE: u8 = 11;

impl BinaryOperator {
    pub fn precedence(&self) -> u8 {
        match self {
            BinaryOperator::Or => 1,
            BinaryOperator::And => 2,
            BinaryOperator::Equal
            | BinaryOperator::NotEqual
            | BinaryOperator::Less
            | BinaryOperator::Greater
            | BinaryOperator::LessEqual
            | BinaryOperator::GreaterEqual
            | BinaryOperator::In
            | BinaryOperator::NotIn => 4,
            BinaryOperator::BitOr => 5,
            BinaryOperator::BitXor => 6,
            BinaryOperator::BitAnd => 7,
            BinaryOperator::ShiftLeft | BinaryOperator::ShiftRight => 8,
            BinaryOperator::Add | BinaryOperator::Subtract => 9,
            BinaryOperator::Multiply
            | BinaryOperator::Divide
            | BinaryOperator::FloorDivide
            | BinaryOperator::Modulo => 10,
            BinaryOperator::Power => 12,
        }
    }

    pub fn is_ordering(&self) -> bool {
        matches!(
            self,
            BinaryOperator::Less | BinaryOperator::Greater | BinaryOperator::LessEqual | BinaryOperator::GreaterEqual
        )
    }

    pub fn is_right_associative(&self) -> bool {
        matches!(self, BinaryOperator::Power)
    }

    pub fn symbol(&self) -> &'static str {
        match self {
            BinaryOperator::Add => "+",
            BinaryOperator::Subtract => "-",
            BinaryOperator::Multiply => "*",
            BinaryOperator::Divide => "/",
            BinaryOperator::FloorDivide => "//",
            BinaryOperator::Modulo => "%",
            BinaryOperator::Power => "**",
            BinaryOperator::BitAnd => "&",
            BinaryOperator::BitOr => "|",
            BinaryOperator::BitXor => "^",
            BinaryOperator::ShiftLeft => "<<",
            BinaryOperator::ShiftRight => ">>",
            BinaryOperator::Equal => "==",
            BinaryOperator::NotEqual => "!=",
            BinaryOperator::Less => "<",
            BinaryOperator::Greater => ">",
            BinaryOperator::LessEqual => "<=",
            BinaryOperator::GreaterEqual => ">=",
            BinaryOperator::In => "in",
            BinaryOperator::NotIn => "not in",
            BinaryOperator::And => "and",
            BinaryOperator::Or => "or",
        }
    }
}

// --- Typed AST (Typed IR) ---

#[derive(Debug, Clone)]
pub struct TypedProgram {
    pub statements: Vec<TypedStatement>,
    /// Module-level variables and their storage types.
    pub globals: Vec<(String, XeType)>,
    pub cells: Vec<String>,
    pub uses_tasks: bool,
}

#[derive(Debug, Clone)]
pub struct TypedStatement {
    pub kind: TypedStatementKind,
    pub span: Span,
}

#[derive(Debug)]
pub struct RustFunction {
    pub name: String,
    pub params: Vec<(String, String)>,
    pub returns: String,
    pub checked: Option<Arc<CheckedType>>,
    pub code: Arc<str>,
    pub line: usize,
}

#[derive(Debug, Clone)]
pub enum TypedStatementKind {
    Assignment {
        name: String,
        value: TypedExpression,
    },
    If {
        condition: TypedExpression,
        then_block: Vec<TypedStatement>,
        else_block: Option<Vec<TypedStatement>>,
    },
    While {
        condition: TypedExpression,
        body: Vec<TypedStatement>,
    },
    Repeat {
        count: TypedExpression,
        body: Vec<TypedStatement>,
    },
    For {
        variables: Vec<(String, XeType)>,
        checks: Vec<Option<Arc<CheckedType>>>,
        iterable: TypedExpression,
        body: Vec<TypedStatement>,
    },
    FunctionDef {
        name: String,
        params: Vec<(String, XeType)>,
        types: FieldTypes,
        returns: Option<Arc<CheckedType>>,
        defaults: Vec<TypedExpression>,
        variadic: bool,
        /// Variables assigned in the body (excluding parameters and loop variables).
        locals: Vec<(String, XeType)>,
        cells: Vec<String>,
        body: Vec<TypedStatement>,
        return_type: XeType,
    },
    Rust {
        code: Arc<str>,
        line: usize,
    },
    RustBody(Arc<RustFunction>),
    StructDef {
        name: String,
        fields: Vec<String>,
        types: FieldTypes,
        defaults: Vec<TypedExpression>,
        methods: Vec<(String, String)>,
    },
    Unpack {
        value: TypedExpression,
        count: usize,
        assignments: Vec<TypedStatement>,
    },
    EnumDef {
        name: String,
        variants: Vec<(String, Option<Vec<String>>)>,
        types: Vec<FieldTypes>,
        methods: Vec<(String, String)>,
    },
    Match {
        subject: TypedExpression,
        cases: Vec<TypedMatchCase>,
    },
    IndexAssignment {
        object: TypedExpression,
        index: Box<TypedExpression>,
        value: Box<TypedExpression>,
        op: Option<BinaryOperator>,
        check: Option<(Arc<CheckedType>, String)>,
    },
    FieldAssignment {
        object: TypedExpression,
        field: String,
        value: Box<TypedExpression>,
        op: Option<BinaryOperator>,
    },
    Try {
        body: Vec<TypedStatement>,
        catch_variable: Option<String>,
        handler: Option<Vec<TypedStatement>>,
        finally: Option<Vec<TypedStatement>>,
    },
    Return {
        value: Option<TypedExpression>,
    },
    Break,
    Continue,
    Expression(TypedExpression),
    Checks(Vec<TypeCheck>),
    Nop,
}

#[derive(Debug, Clone)]
pub struct TypedExpression {
    pub kind: TypedExpressionKind,
    pub ty: XeType,
    pub span: Span,
}

#[derive(Debug, Clone)]
pub enum TypedExpressionKind {
    // Literals
    Number(NumberLiteral),
    String(String),
    Boolean(bool),
    None,
    List(Vec<TypedExpression>),
    Set(Vec<TypedExpression>),
    Map(Vec<(TypedExpression, TypedExpression)>),

    // Variable
    Identifier(String),
    /// A user function or struct constructor used as a value.
    FunctionRef(String),
    /// A built-in function used as a value.
    BuiltinRef(Builtin),
    Check(Box<TypeCheck>),

    // Operations
    BinaryOp {
        left: Box<TypedExpression>,
        op: BinaryOperator,
        right: Box<TypedExpression>,
    },
    UnaryOp {
        op: UnaryOperator,
        operand: Box<TypedExpression>,
    },

    /// Direct call of a user function or struct constructor.
    FunctionCall {
        name: String,
        args: Vec<TypedExpression>,
        order: Vec<usize>,
    },
    BuiltinCall {
        builtin: Builtin,
        args: Vec<TypedExpression>,
    },
    /// Call of a function value; checked at runtime.
    DynamicCall {
        callee: Box<TypedExpression>,
        args: Vec<TypedExpression>,
        keywords: Vec<(String, TypedExpression)>,
    },
    MethodCall {
        object: Box<TypedExpression>,
        method: String,
        args: Vec<TypedExpression>,
        keywords: Vec<(String, TypedExpression)>,
        fallback: Option<Box<TypedExpression>>,
        /// Prefer a field or map key named `method` over `fallback`.
        field_first: bool,
    },
    DefaultArg {
        function: String,
        index: usize,
    },
    UnpackItem(usize),
    Lambda {
        params: Vec<String>,
        captures: Vec<String>,
        cells: Vec<String>,
        body: Box<TypedExpression>,
    },
    Closure {
        name: String,
        self_name: Option<String>,
        params: Vec<String>,
        defaults: Vec<TypedExpression>,
        variadic: bool,
        captures: Vec<String>,
        locals: Vec<(String, XeType)>,
        cells: Vec<String>,
        body: Vec<TypedStatement>,
    },

    // Index access
    Index {
        object: Box<TypedExpression>,
        index: Box<TypedExpression>,
    },
    Slice {
        object: Box<TypedExpression>,
        start: Option<Box<TypedExpression>>,
        end: Option<Box<TypedExpression>>,
        step: Option<Box<TypedExpression>>,
    },

    // Field access
    FieldAccess {
        object: Box<TypedExpression>,
        field: String,
    },

    Conditional {
        condition: Box<TypedExpression>,
        then_value: Box<TypedExpression>,
        else_value: Box<TypedExpression>,
    },
    Comprehension {
        kind: TypedComprehensionKind,
        clauses: Vec<TypedComprehensionClause>,
    },

    /// The truthiness of any value, used for conditions.
    Truthy(Box<TypedExpression>),
    // Coercion nodes (The "Wrap/Unwrap" nodes)
    Wrap(Box<TypedExpression>),           // Native -> XeValue (Dynamic)
    Unwrap(Box<TypedExpression>, XeType), // Any type -> the given type (runtime-checked)
    Bind {
        name: String,
        value: Box<TypedExpression>,
        body: Box<TypedExpression>,
    },
}

#[derive(Debug, Clone)]
pub struct TypedMatchCase {
    pub pattern: TypedPattern,
    pub capture_count: usize,
    pub captures: Vec<TypedStatement>,
    pub guard: Option<TypedExpression>,
    pub body: Vec<TypedStatement>,
}

#[derive(Debug, Clone)]
pub enum TypedPattern {
    Wildcard,
    Capture(usize),
    Equal(TypedExpression),
    Fields {
        name: String,
        fields: Vec<(usize, TypedPattern)>,
    },
    List {
        before: Vec<TypedPattern>,
        rest: Option<Option<usize>>,
        after: Vec<TypedPattern>,
    },
    Or(Vec<TypedPattern>),
}

#[derive(Debug, Clone)]
pub enum TypedComprehensionKind {
    List(Box<TypedExpression>),
    Set(Box<TypedExpression>),
    Map(Box<TypedExpression>, Box<TypedExpression>),
}

#[derive(Debug, Clone)]
pub enum TypedComprehensionClause {
    For {
        variables: Vec<(String, XeType)>,
        checks: Vec<Option<Arc<CheckedType>>>,
        iterable: TypedExpression,
        unpack: bool,
    },
    If(TypedExpression),
}

pub fn method_symbol(struct_symbol: &str, method: &str) -> String {
    format!("xe_s_{}{}_{}", struct_symbol.len(), struct_symbol, method)
}

pub fn variant_symbol(enum_symbol: &str, variant: &str) -> String {
    format!("xe_v_{}{}_{}", enum_symbol.len(), enum_symbol, variant)
}

pub fn split_method_symbol(symbol: &str) -> Option<(&str, &str)> {
    split_member_symbol(symbol, "xe_s_")
}

pub fn split_variant_symbol(symbol: &str) -> Option<(&str, &str)> {
    split_member_symbol(symbol, "xe_v_")
}

fn split_member_symbol<'a>(symbol: &'a str, prefix: &str) -> Option<(&'a str, &'a str)> {
    let rest = symbol.strip_prefix(prefix)?;
    let digits = rest.len() - rest.trim_start_matches(|c: char| c.is_ascii_digit()).len();
    let length: usize = rest[..digits].parse().ok()?;
    let rest = &rest[digits..];
    let struct_symbol = rest.get(..length)?;
    let method = rest[length..].strip_prefix('_')?;
    Some((struct_symbol, method))
}

/// Whether executing this block is guaranteed to hit a `return`.
pub fn block_always_returns(statements: &[Statement]) -> bool {
    statements.iter().any(|statement| match &statement.kind {
        StatementKind::Return { .. } | StatementKind::Rust { .. } => true,
        StatementKind::If {
            then_block,
            else_block: Some(else_block),
            ..
        } => block_always_returns(then_block) && block_always_returns(else_block),
        StatementKind::Try {
            body,
            handler,
            finally,
            ..
        } => {
            finally.as_deref().is_some_and(block_always_returns)
                || (block_always_returns(body) && handler.as_deref().is_none_or(block_always_returns))
        }
        StatementKind::Match { cases, .. } => {
            match_is_exhaustive(cases) && cases.iter().all(|case| block_always_returns(&case.body))
        }
        _ => false,
    })
}

pub fn unpack_names(targets: &[Expression]) -> Vec<String> {
    let mut names = Vec::new();
    for target in targets {
        match &target.kind {
            ExpressionKind::Identifier(name) => names.push(name.clone()),
            ExpressionKind::List(inner) => names.extend(unpack_names(inner)),
            _ => {}
        }
    }
    names
}
