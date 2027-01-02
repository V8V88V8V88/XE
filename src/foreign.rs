use std::path::PathBuf;

use crate::ast::{CheckedOption, CheckedType, PlainType, RustFunction};

pub const TYPES_MODULE: &str = "xe_rust_types";

#[derive(Debug, Clone)]
pub struct RustFile {
    pub module: String,
    pub source: String,
    lines: Vec<String>,
}

#[derive(Debug, Clone, Default)]
pub struct Generated {
    pub code: String,
    pub files: Vec<RustFile>,
    pub entry: PathBuf,
}

impl Generated {
    pub fn in_one_file(&self) -> String {
        let mut code = self.code.clone();
        for file in &self.files {
            let inline = format!("#[allow(warnings)]\nmod {} {{\n{}}}\n", file.module, file.code());
            code = code.replace(&file.declaration(), &inline);
        }
        code
    }
}

impl RustFile {
    pub fn new(index: usize, source: &str) -> Self {
        RustFile { module: format!("xe_rust_{index}"), source: source.to_string(), lines: Vec::new() }
    }

    pub fn file_name(&self) -> String {
        format!("{}.rs", self.module)
    }

    pub fn declaration(&self) -> String {
        format!("#[allow(warnings)]\n#[path = {:?}]\nmod {};\n", self.file_name(), self.module)
    }

    pub fn code(&self) -> String {
        format!("{}\nuse super::{TYPES_MODULE}::*;\n", self.lines.join("\n"))
    }

    fn place(&mut self, line: usize, text: &str) {
        let index = line.max(1) - 1;
        if self.lines.len() <= index {
            self.lines.resize(index + 1, String::new());
        }
        let known = &mut self.lines[index];
        if !known.is_empty() {
            known.push(' ');
        }
        known.push_str(text);
    }

    pub fn add_items(&mut self, line: usize, code: &str) {
        for (index, text) in code.lines().enumerate() {
            self.place(line + index, text);
        }
    }

    pub fn add_function(&mut self, header_line: usize, function: &RustFunction) {
        let params: Vec<String> =
            function.params.iter().map(|(name, ty)| format!("mut {}: {ty}", rust_name(name))).collect();
        let header = format!("pub fn {}({}) -> XeOutcome<{}> {{ Ok({{", rust_name(&function.name), params.join(", "), function.returns);
        self.place(header_line, &header);
        self.add_items(function.line, &function.code);
        self.place(function.line + function.code.lines().count(), "}) }");
    }
}

pub fn own_name(symbol: &str) -> &str {
    symbol
        .strip_prefix("xe_m")
        .map(|rest| rest.trim_start_matches(|c: char| c.is_ascii_digit()))
        .and_then(|rest| rest.strip_prefix('_'))
        .unwrap_or(symbol)
}

const RUST_KEYWORDS: [&str; 48] = [
    "abstract", "as", "async", "await", "become", "box", "break", "const", "continue", "do", "dyn", "else", "enum",
    "extern", "false", "final", "fn", "for", "gen", "if", "impl", "in", "let", "loop", "macro", "match", "mod", "move",
    "mut", "override", "priv", "pub", "ref", "return", "static", "struct", "trait", "true", "try", "type", "typeof",
    "unsafe", "unsized", "use", "virtual", "where", "while", "yield",
];

pub fn rust_name(name: &str) -> String {
    match RUST_KEYWORDS.contains(&name) {
        true => format!("r#{name}"),
        false => name.to_string(),
    }
}

pub fn can_be_rust_name(name: &str) -> bool {
    !matches!(name, "self" | "Self" | "super" | "crate" | "_")
}

fn key_type(wanted: &CheckedType) -> Result<String, String> {
    let ty = rust_type(wanted)?;
    if ty.contains("f64") {
        return Err("float keys and set items cannot be passed to Rust".to_string());
    }
    Ok(ty)
}

pub fn rust_type(wanted: &CheckedType) -> Result<String, String> {
    for option in &wanted.options {
        match option {
            CheckedOption::Struct(name) | CheckedOption::Enum(name, _) => {
                let name = crate::error::demangle(name);
                return Err(format!(
                    "'{name}' cannot be passed to or from Rust; use int, float, text, boolean, list, map or set"
                ));
            }
            CheckedOption::Plain(PlainType::Function) => {
                return Err("a function cannot be passed to or from Rust".to_string());
            }
            _ => {}
        }
    }
    if wanted.has(PlainType::Any) {
        return Ok("Value".to_string());
    }
    let none = CheckedOption::Plain(PlainType::None);
    let optional = wanted.options.contains(&none);
    let mut options = wanted.options.iter().filter(|option| **option != none);
    let ty = match (options.next(), options.next()) {
        (None, _) => return Ok("()".to_string()),
        (Some(_), Some(_)) => return Ok("Value".to_string()),
        (Some(CheckedOption::Plain(plain)), None) => match plain {
            PlainType::Int => "i64".to_string(),
            PlainType::Float | PlainType::Number => "f64".to_string(),
            PlainType::Text => "String".to_string(),
            PlainType::Boolean => "bool".to_string(),
            PlainType::List => "Vec<Value>".to_string(),
            PlainType::Map => "BTreeMap<Value, Value>".to_string(),
            PlainType::Set => "BTreeSet<Value>".to_string(),
            PlainType::Any | PlainType::None | PlainType::Function => unreachable!("handled above"),
        },
        (Some(CheckedOption::Items(kind, items)), None) => match kind {
            PlainType::Map => format!("BTreeMap<{}, {}>", key_type(&items[0])?, rust_type(&items[1])?),
            PlainType::Set => format!("BTreeSet<{}>", key_type(&items[0])?),
            _ => format!("Vec<{}>", rust_type(&items[0])?),
        },
        (Some(CheckedOption::Struct(_) | CheckedOption::Enum(..)), None) => unreachable!("rejected above"),
    };
    Ok(if optional { format!("Option<{ty}>") } else { ty })
}

#[derive(Debug, Clone, Copy, PartialEq)]
pub enum CKind {
    Whole(&'static str),
    Real(&'static str),
    Text,
    Boolean,
}

#[derive(Debug, Clone, Copy)]
pub struct CType {
    pub name: &'static str,
    pub kind: CKind,
    pub optional: bool,
}

pub const C_TYPES: [(&str, CKind); 20] = [
    ("int", CKind::Whole("std::ffi::c_int")),
    ("uint", CKind::Whole("std::ffi::c_uint")),
    ("short", CKind::Whole("std::ffi::c_short")),
    ("ushort", CKind::Whole("std::ffi::c_ushort")),
    ("long", CKind::Whole("std::ffi::c_long")),
    ("ulong", CKind::Whole("std::ffi::c_ulong")),
    ("longlong", CKind::Whole("std::ffi::c_longlong")),
    ("size", CKind::Whole("usize")),
    ("int8", CKind::Whole("i8")),
    ("int16", CKind::Whole("i16")),
    ("int32", CKind::Whole("i32")),
    ("int64", CKind::Whole("i64")),
    ("uint8", CKind::Whole("u8")),
    ("uint16", CKind::Whole("u16")),
    ("uint32", CKind::Whole("u32")),
    ("uint64", CKind::Whole("u64")),
    ("float", CKind::Real("f32")),
    ("double", CKind::Real("f64")),
    ("text", CKind::Text),
    ("boolean", CKind::Boolean),
];

impl CType {
    fn rust(self) -> &'static str {
        match self.kind {
            CKind::Whole(ty) | CKind::Real(ty) => ty,
            CKind::Text => "*const std::ffi::c_char",
            CKind::Boolean => "bool",
        }
    }

    pub fn plain(self) -> PlainType {
        match self.kind {
            CKind::Whole(_) => PlainType::Int,
            CKind::Real(_) => PlainType::Float,
            CKind::Text => PlainType::Text,
            CKind::Boolean => PlainType::Boolean,
        }
    }
}

pub fn c_body(name: &str, params: &[String], types: &[CType], returns: Option<CType>) -> String {
    let declared: Vec<String> = types.iter().enumerate().map(|(i, ty)| format!("a{i}: {}", ty.rust())).collect();
    let result = returns.map(|ty| format!(" -> {}", ty.rust())).unwrap_or_default();
    let mut function = "xe_c".to_string();
    while params.contains(&function) {
        function.push('_');
    }
    let mut code = format!(
        "unsafe extern \"C\" {{ #[link_name = {name:?}] fn {function}({}){result}; }} ",
        declared.join(", ")
    );
    let locals: String = (0..params.len()).map(|i| format!("a{i}, ")).collect();
    let values: String = params.iter().map(|param| format!("{}, ", rust_name(param))).collect();
    code.push_str(&format!("let ({locals}) = ({values}); "));
    let mut given = Vec::new();
    for (i, (param, ty)) in params.iter().zip(types).enumerate() {
        let value = match ty.kind {
            CKind::Whole(_) => format!(
                "a{i}.try_into().map_err(|_| \"{name}(): '{param}' does not fit in a C {}\")?",
                ty.name
            ),
            CKind::Real("f32") => format!(
                "if a{i}.is_finite() && !(a{i} as f32).is_finite() {{ return Err(\"{name}(): '{param}' does not fit in a C float\".into()); }} else {{ a{i} as f32 }}"
            ),
            CKind::Real(rust) => format!("a{i} as {rust}"),
            CKind::Boolean => format!("a{i}"),
            CKind::Text => {
                let text = format!("std::ffi::CString::new(text).map_err(|_| \"{name}(): '{param}' has a zero byte inside, which C text cannot hold\")?");
                match ty.optional {
                    true => format!("match a{i} {{ Some(text) => Some({text}), None => None }}"),
                    false => format!("{{ let text = a{i}; {text} }}"),
                }
            }
        };
        let declared = if ty.kind == CKind::Text { String::new() } else { format!(": {}", ty.rust()) };
        code.push_str(&format!("let a{i}{declared} = {value}; "));
        given.push(match (ty.kind, ty.optional) {
            (CKind::Text, true) => format!("a{i}.as_ref().map_or(std::ptr::null(), |text| text.as_ptr())"),
            (CKind::Text, false) => format!("a{i}.as_ptr()"),
            _ => format!("a{i}"),
        });
    }
    let call = format!("(unsafe {{ {function}({}) }})", given.join(", "));
    code.push_str(&match returns {
        None => format!("{call};"),
        Some(CType { kind: CKind::Whole(_), .. }) => {
            format!("i64::try_from({call}).map_err(|_| \"{name}(): the result is too big for an int\")?")
        }
        Some(CType { kind: CKind::Real(_), .. }) => format!("{call} as f64"),
        Some(CType { kind: CKind::Boolean, .. }) => call,
        Some(CType { kind: CKind::Text, optional, .. }) => {
            let text = "unsafe { std::ffi::CStr::from_ptr(out) }.to_string_lossy().into_owned()";
            match optional {
                true => format!("let out = {call}; if out.is_null() {{ None }} else {{ Some({text}) }}"),
                false => format!("let out = {call}; if out.is_null() {{ return Err(\"{name}() returned no text\".into()); }} {text}"),
            }
        }
    });
    code
}

fn missing_c_function(text: &str) -> Option<&str> {
    ["undefined reference to `", "undefined symbol: ", "unresolved external symbol ", "Undefined symbols"]
        .iter()
        .find_map(|mark| text.split_once(mark))
        .map(|(_, rest)| rest.trim_start_matches([':', ' ', '"', '\n']))
        .and_then(|rest| rest.split(|c: char| !(c.is_alphanumeric() || c == '_')).next())
        .filter(|name| !name.is_empty())
}

fn missing_c_library(text: &str) -> Option<&str> {
    ["unable to find library -l", "cannot find -l", "library not found for -l", "library '"]
        .iter()
        .find_map(|mark| text.split_once(mark))
        .and_then(|(_, rest)| rest.split(|c: char| c.is_whitespace() || matches!(c, ':' | '\'')).next())
        .filter(|name| !name.is_empty())
}

pub fn explain_build_error(program: &Generated, folder: &str, text: &str) -> String {
    if program.files.is_empty() {
        return format!("Rust compilation failed:\n{text}");
    }
    if text.contains("linking with") {
        if let Some(name) = missing_c_library(text) {
            return format!(
                "Error: the C library '{name}' was not found\nInstall it, or add its folder to 'folders' in the [c] part of xe.toml."
            );
        }
        if let Some(name) = missing_c_function(text) {
            return format!(
                "Error: the C function '{name}' was not found\nAdd the library it comes from to the [c] part of xe.toml, for example libraries = [\"m\"]."
            );
        }
    }
    let mut shown = text.to_string();
    for file in &program.files {
        let name = file.file_name();
        for path in [format!("{folder}/{name}"), format!("{folder}\\{name}"), format!("src/{name}"), format!("src\\{name}"), name] {
            shown = shown.replace(&path, &file.source);
        }
        shown = shown.replace(&format!("{}::", file.module), "");
    }
    let kept: Vec<&str> = shown
        .lines()
        .filter(|line| {
            !["error: aborting due to", "error: could not compile", "For more information about", "Some errors have detailed"]
                .iter()
                .any(|start| line.starts_with(start))
        })
        .collect();
    let mut message = format!("Error in the Rust code:\n{}", kept.join("\n").trim_end());
    if let Some((_, rest)) = shown.split_once("unlinked crate `")
        && let Some((name, _)) = rest.split_once('`')
    {
        message.push_str(&format!("\n\nIf '{name}' is a library, add it to xe.toml:\n\n[rust]\n{name} = \"*\""));
    }
    message
}
