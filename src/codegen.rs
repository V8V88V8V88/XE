use std::sync::Arc;
use std::collections::{HashMap, HashSet};
use std::path::PathBuf;

use crate::ast::*;
use crate::builtins::{Builtin, StdModule};
use crate::error::Span;
use crate::foreign::RustFile;

/// The XE runtime, emitted at the top of every generated program.
const LOCATION: &str = r"
static XE_LOCATION: std::sync::atomic::AtomicUsize = std::sync::atomic::AtomicUsize::new(0);

#[inline(always)]
fn xe_loc(id: usize) {
    XE_LOCATION.store(id, std::sync::atomic::Ordering::Relaxed);
}

fn xe_current_location() -> usize {
    XE_LOCATION.load(std::sync::atomic::Ordering::Relaxed)
}
";

const LOCATION_PER_TASK: &str = r"
use std::sync::atomic::{AtomicUsize, Ordering};

thread_local! {
    static XE_LOCATION: std::cell::Cell<usize> = const { std::cell::Cell::new(0) };
}

#[inline(always)]
fn xe_loc(id: usize) {
    XE_LOCATION.set(id);
}

fn xe_current_location() -> usize {
    XE_LOCATION.get()
}
";

const PRELUDE: &str = include_str!("runtime/prelude.rs");

pub struct CodeGenerator {
    output: String,
    indent_level: usize,
    /// Local variables in scope and their declared types.
    scopes: Vec<HashMap<String, Local>>,
    cells: HashSet<String>,
    /// Module-level variables and their storage types.
    globals: HashMap<String, XeType>,
    function_params: HashMap<String, Vec<XeType>>,
    function_returns: HashMap<String, XeType>,
    /// Source text of every module, for runtime error messages.
    sources: HashMap<String, String>,
    /// (file, line, source line) of statements; index 0 means "no location".
    locations: Vec<(String, usize, String)>,
    location_ids: HashMap<(String, usize), usize>,
    current_location: usize,
    /// Return type of the function being generated (`Void` for top-level code).
    return_type: XeType,
    /// Number of `try` bodies (which run in closures) around the current statement.
    try_depth: usize,
    /// `try_depth` at each enclosing loop, innermost last.
    loop_try_depths: Vec<usize>,
    builtin_values: Vec<Builtin>,
    /// Optional runtime modules the program needs.
    std_modules: Vec<StdModule>,
    uses_tasks: bool,
    pub debug: bool,
    pub stops: Vec<Option<(PathBuf, usize)>>,
    quiet: bool,
    pub rust_files: Vec<RustFile>,
    rust_lines: Vec<(String, usize, usize, usize)>,
    global_files: HashMap<String, String>,
    rebuilt: String,
    rebuilt_count: usize,
    temp_counter: usize,
    in_fallback: bool,
    unpack_stack: Vec<String>,
    struct_fields: HashMap<String, Vec<String>>,
    field_positions: HashMap<String, usize>,
}

impl CodeGenerator {
    pub fn new(sources: HashMap<String, String>) -> Self {
        Self {
            output: String::new(),
            indent_level: 0,
            scopes: Vec::new(),
            cells: HashSet::new(),
            globals: HashMap::new(),
            function_params: HashMap::new(),
            function_returns: HashMap::new(),
            sources,
            locations: vec![(String::new(), 0, String::new())],
            location_ids: HashMap::new(),
            current_location: 0,
            return_type: XeType::Void,
            try_depth: 0,
            loop_try_depths: Vec::new(),
            builtin_values: Vec::new(),
            std_modules: Vec::new(),
            uses_tasks: false,
            debug: false,
            stops: Vec::new(),
            quiet: false,
            rust_files: Vec::new(),
            rust_lines: Vec::new(),
            global_files: HashMap::new(),
            rebuilt: String::new(),
            rebuilt_count: 0,
            temp_counter: 0,
            in_fallback: false,
            unpack_stack: Vec::new(),
            struct_fields: HashMap::new(),
            field_positions: HashMap::new(),
        }
    }

    pub fn generate(&mut self, program: &TypedProgram) -> String {
        self.uses_tasks = program.uses_tasks;
        self.emit(if self.uses_tasks { LOCATION_PER_TASK } else { LOCATION });
        self.emit("\n// ---------------------------------------------------------------------------\n");
        self.emit("// Program\n");
        self.emit("// ---------------------------------------------------------------------------\n\n");

        let promoted = if self.debug { HashSet::new() } else { promoted_globals(program) };
        let main_locals: Vec<(String, XeType)> = program
            .globals
            .iter()
            .filter(|(name, _)| promoted.contains(name))
            .cloned()
            .collect();
        let globals: Vec<(String, XeType)> = program
            .globals
            .iter()
            .filter(|(name, _)| !promoted.contains(name))
            .cloned()
            .collect();
        self.globals = globals.iter().cloned().collect();
        for stmt in &program.statements {
            match &stmt.kind {
                TypedStatementKind::FunctionDef {
                    name,
                    params,
                    return_type,
                    ..
                } => {
                    self.function_params
                        .insert(name.clone(), params.iter().map(|(_, ty)| ty.clone()).collect());
                    self.function_returns.insert(name.clone(), return_type.clone());
                }
                TypedStatementKind::StructDef { name, fields, .. } => {
                    for (position, field) in fields.iter().enumerate() {
                        self.field_positions.entry(field.clone()).or_insert(position);
                    }
                    self.struct_fields.insert(name.clone(), fields.clone());
                    self.function_params
                        .insert(name.clone(), vec![XeType::Unknown; fields.len()]);
                    self.function_returns
                        .insert(name.clone(), XeType::Struct(name.clone()));
                }
                TypedStatementKind::EnumDef { name, variants, .. } => {
                    for (variant, fields) in variants {
                        for (position, field) in fields.iter().flatten().enumerate() {
                            self.field_positions.entry(field.clone()).or_insert(position);
                        }
                        let symbol = variant_symbol(name, variant);
                        let count = fields.as_ref().map_or(0, Vec::len);
                        self.function_params.insert(symbol.clone(), vec![XeType::Unknown; count]);
                        self.function_returns.insert(symbol, XeType::Enum(name.clone()));
                    }
                }
                _ => {}
            }
        }

        if !globals.is_empty() {
            self.emit("thread_local! {\n");
            for (name, ty) in &globals {
                let cell = if ty.is_scalar_copy() { "std::cell::Cell" } else { "RefCell" };
                self.emit(&format!(
                    "    static {}: {cell}<Option<{}>> = const {{ {cell}::new(None) }};\n",
                    global_key(name),
                    ty.to_rust_type()
                ));
            }
            self.emit("}\n\n");
        }
        if self.uses_tasks {
            self.generate_task_globals(&globals);
        }

        let mut main_statements = Vec::new();
        for stmt in &program.statements {
            match &stmt.kind {
                TypedStatementKind::FunctionDef {
                    name,
                    params,
                    types,
                    defaults,
                    variadic,
                    locals,
                    cells,
                    body,
                    return_type,
                    ..
                } => self.generate_function(name, params, types, defaults, *variadic, locals, cells, body, return_type),
                TypedStatementKind::StructDef {
                    name,
                    fields,
                    types,
                    defaults,
                    methods,
                } => self.generate_struct(name, fields, types, defaults, methods),
                TypedStatementKind::EnumDef {
                    name,
                    variants,
                    types,
                    methods,
                } => self.generate_enum(name, variants, types, methods),
                TypedStatementKind::Rust { code, line } => {
                    let file = self.rust_file(&stmt.span);
                    self.rust_files[file].add_items(*line, code);
                    self.rust_lines(file, &stmt.span, *line, code);
                }
                _ => main_statements.push(stmt),
            }
        }

        self.line("fn xe_main() {");
        self.indent_level += 1;
        if self.debug {
            self.line("let __xe_frame = xe_debug_enter(\"main program\");");
        }
        if !self.rust_files.is_empty() {
            self.line("xe_rust_hook();");
        }
        for (name, ty) in &main_locals {
            self.line(&format!(
                "let mut {}: {} = {};",
                local_name(name),
                ty.to_rust_type(),
                default_value(ty)
            ));
        }
        self.cells = program.cells.iter().cloned().collect();
        self.scopes = vec![
            main_locals
                .into_iter()
                .map(|(name, ty)| (name, Local { ty, cell: false }))
                .collect(),
        ];
        for stmt in main_statements {
            self.generate_statement(stmt);
        }
        self.indent_level -= 1;
        self.line("}");
        self.emit("\n");

        let builtins = std::mem::take(&mut self.builtin_values);
        for builtin in builtins {
            self.generate_builtin_value(builtin);
        }

        if self.debug {
            self.generate_debug_support(&globals);
        }
        if !self.rust_files.is_empty() {
            self.std_modules.push(StdModule::Rust);
            let declarations: String = self.rust_files.iter().map(RustFile::declaration).collect();
            self.emit(&declarations);
            let lines = std::mem::take(&mut self.rust_lines);
            self.emit(&format!("static XE_RUST_LINES: &[(&str, usize, usize, usize)] = &{lines:?};\n\n"));
        }
        self.emit("static XE_LOCATIONS: &[(&str, usize, &str)] = &[\n");
        let locations = std::mem::take(&mut self.locations);
        for (file, line, text) in &locations {
            self.emit(&format!("    ({file:?}, {line}, {text:?}),\n"));
        }
        self.emit("];\n\n");
        if self.uses_tasks || self.debug {
            let begin = if self.debug { "    xe_debug_begin();\n" } else { "" };
            let finish = if self.uses_tasks { "    xe_finish_tasks();\n" } else { "" };
            self.emit(&format!("fn xe_main_and_tasks() {{\n{begin}    xe_main();\n{finish}}}\n\n"));
            self.emit("fn main() {\n    xe_start(xe_main_and_tasks);\n}\n");
            let rebuilt = std::mem::take(&mut self.rebuilt);
            self.emit(&rebuilt);
        } else {
            self.emit("fn main() {\n    xe_start(xe_main);\n}\n");
        }

        let program = std::mem::take(&mut self.output);
        let mut runtime = vec![PRELUDE];
        runtime.extend(std::mem::take(&mut self.std_modules).into_iter().map(|module| module.source()));
        let mut parts = crate::pruning::used_parts(&runtime, &program).into_iter();
        let mut output = parts.next().unwrap_or_default();
        output.push_str(&program);
        for part in parts {
            output.push('\n');
            output.push_str(&part);
        }
        output
    }

    fn generate_defaults(&mut self, name: &str, total: usize, defaults: &[TypedExpression]) -> String {
        let required = total - defaults.len();
        let mut values = Vec::with_capacity(defaults.len());
        for (k, default) in defaults.iter().enumerate() {
            let index = required + k;
            let saved_scopes = std::mem::replace(&mut self.scopes, vec![HashMap::new()]);
            let saved_cells = std::mem::take(&mut self.cells);
            let saved_location = self.current_location;
            self.current_location = self.location_id(&default.span);
            let code = self.expr(default);
            let function = default_function_name(name, index);
            self.line(&format!(
                "fn {}() -> {} {{ xe_loc({}); {} }}",
                function,
                default.ty.to_rust_type(),
                self.current_location,
                code
            ));
            self.current_location = saved_location;
            self.cells = saved_cells;
            self.scopes = saved_scopes;
            values.push(format!(
                "Rc::new(|| {}) as Rc<dyn Fn() -> XeValue>",
                convert(&format!("{function}()"), &default.ty, &XeType::Unknown)
            ));
        }
        format!("vec![{}]", values.join(", "))
    }

    #[allow(clippy::too_many_arguments)]
    fn generate_function(
        &mut self,
        name: &str,
        params: &[(String, XeType)],
        types: &FieldTypes,
        defaults: &[TypedExpression],
        variadic: bool,
        locals: &[(String, XeType)],
        cells: &[String],
        body: &[TypedStatement],
        return_type: &XeType,
    ) {
        let default_values = self.generate_defaults(name, params.len(), defaults);
        let saved_cells = std::mem::replace(&mut self.cells, cells.iter().cloned().collect());
        let signature = params
            .iter()
            .map(|(p, ty)| format!("mut {}: {}", local_name(p), ty.to_rust_type()))
            .collect::<Vec<_>>()
            .join(", ");
        self.line(&format!(
            "fn {}({}) -> {} {{",
            name,
            signature,
            return_type.to_rust_type()
        ));
        self.indent_level += 1;

        // Variables are function-scoped (as in Python), so all of them are declared up
        // front. The defaults are never read: the analyzer rejects reads of variables
        // that might not have been assigned.
        let mut scope: HashMap<String, Local> = HashMap::new();
        for (param, ty) in params {
            if self.is_cell(param) {
                let code = self.binding(param, ty, &local_name(param));
                self.line(&code);
            }
            scope.insert(param.clone(), self.local_for(param, ty));
        }
        for (local, ty) in locals {
            let code = self.declaration(local, ty);
            self.line(&code);
            scope.insert(local.clone(), self.local_for(local, ty));
        }

        let saved_scopes = std::mem::replace(&mut self.scopes, vec![scope]);
        let saved_return = std::mem::replace(&mut self.return_type, return_type.clone());
        let saved_try_depth = std::mem::replace(&mut self.try_depth, 0);
        let saved_loops = std::mem::take(&mut self.loop_try_depths);

        if self.debug {
            let names = params.iter().chain(locals).map(|(name, _)| name.clone()).collect::<Vec<_>>();
            let code = self.debug_frame(&display_name(name), &names);
            self.line(&code);
        }
        for s in body {
            self.generate_statement(s);
        }
        // Value for paths that fall off the end of the body.
        match return_type {
            XeType::Void => {}
            ty if ty.is_dynamic() => self.line("XeValue::None"),
            _ => self.line("unreachable!()"),
        }

        self.loop_try_depths = saved_loops;
        self.try_depth = saved_try_depth;
        self.return_type = saved_return;
        self.scopes = saved_scopes;
        self.cells = saved_cells;
        self.indent_level -= 1;
        self.line("}");

        // The function as a value, callable with dynamic arguments.
        let args = params
            .iter()
            .enumerate()
            .map(|(i, (param, ty))| match types.get(i) {
                Some(Some(wanted)) if ty.is_scalar() || wanted.has_items() => {
                    let what = format!("parameter '{param}' of '{}'", display_name(name));
                    let copy = if ty.is_scalar() { "" } else { ".clone()" };
                    checked_value(&format!("__xe_args[{i}]{copy}"), &XeType::Unknown, wanted, &what)
                }
                _ => convert(&format!("__xe_args[{i}].clone()"), &XeType::Unknown, ty),
            })
            .collect::<Vec<_>>()
            .join(", ");
        let call = convert(&format!("{name}({args})"), return_type, &XeType::Unknown);
        let names = params
            .iter()
            .map(|(p, _)| format!("{p:?}"))
            .collect::<Vec<_>>()
            .join(", ");
        self.line(&cached_function_value(
            &function_value_name(name),
            &format!(
                "{}xe_user_function({:?}, vec![{}], {}, {}, Box::new(|__xe_args: Vec<XeValue>| -> XeValue {{ {} }})){}",
                if variadic { "xe_variadic(" } else { "" },
                display_name(name),
                names,
                params.len() - defaults.len(),
                default_values,
                call,
                if variadic { ")" } else { "" },
            ),
            self.uses_tasks,
        ));
        self.emit("\n");
    }

    fn methods_function(&mut self, name: &str, methods: &[(String, String)]) -> String {
        if methods.is_empty() {
            return "xe_no_methods".to_string();
        }
        let arms = methods
            .iter()
            .map(|(method, symbol)| format!("{method:?} => Some({}()), ", function_value_name(symbol)))
            .collect::<String>();
        let function = format!("xe_methods_{name}");
        self.line(&format!(
            "fn {function}(name: &str) -> Option<XeValue> {{ match name {{ {arms}_ => None }} }}"
        ));
        function
    }

    fn generate_enum(
        &mut self,
        name: &str,
        variants: &[(String, Option<Vec<String>>)],
        types: &[FieldTypes],
        methods: &[(String, String)],
    ) {
        let methods_function = self.methods_function(name, methods);
        for ((variant, fields), types) in variants.iter().zip(types) {
            let symbol = variant_symbol(name, variant);
            let display = format!("{}.{}", display_name(name), variant);
            match fields {
                None => self.line(&cached_function_value(
                    &symbol,
                    &make_object(&display, &symbol, "", &methods_function, true, "None", ""),
                    self.uses_tasks,
                )),
                Some(fields) => {
                    let params = (0..fields.len())
                        .map(|i| format!("a{i}: XeValue"))
                        .collect::<Vec<_>>()
                        .join(", ");
                    let field_literals = fields
                        .iter()
                        .map(|f| format!("{f:?}"))
                        .collect::<Vec<_>>()
                        .join(", ");
                    let values = (0..fields.len())
                        .map(|i| format!("a{i}"))
                        .collect::<Vec<_>>()
                        .join(", ");
                    let object = make_object(
                        &display,
                        &symbol,
                        &field_literals,
                        &methods_function,
                        true,
                        &field_checks(&display, fields, types),
                        &values,
                    );
                    self.line(&format!("fn {symbol}({params}) -> XeValue {object}"));
                    let args = (0..fields.len())
                        .map(|i| format!("__xe_args[{i}].clone()"))
                        .collect::<Vec<_>>()
                        .join(", ");
                    self.line(&cached_function_value(
                        &function_value_name(&symbol),
                        &format!(
                            "xe_user_function({display:?}, vec![{field_literals}], {}, vec![], Box::new(|__xe_args: Vec<XeValue>| -> XeValue {{ {symbol}({args}) }}))",
                            fields.len()
                        ),
                        self.uses_tasks,
                    ));
                }
            }
        }
        self.emit("\n");
    }

    fn generate_struct(
        &mut self,
        name: &str,
        fields: &[String],
        types: &FieldTypes,
        defaults: &[TypedExpression],
        methods: &[(String, String)],
    ) {
        let default_values = self.generate_defaults(name, fields.len(), defaults);
        let methods_function = self.methods_function(name, methods);
        let params = (0..fields.len())
            .map(|i| format!("a{i}: XeValue"))
            .collect::<Vec<_>>()
            .join(", ");
        let field_literals = fields
            .iter()
            .map(|f| format!("{f:?}"))
            .collect::<Vec<_>>()
            .join(", ");
        let field_values = (0..fields.len())
            .map(|i| format!("a{i}"))
            .collect::<Vec<_>>()
            .join(", ");
        let object = make_object(
            &display_name(name),
            name,
            &field_literals,
            &methods_function,
            false,
            &field_checks(&display_name(name), fields, types),
            &field_values,
        );
        self.line(&format!("fn {name}({params}) -> XeValue {object}"));
        let args = (0..fields.len())
            .map(|i| format!("__xe_args[{i}].clone()"))
            .collect::<Vec<_>>()
            .join(", ");
        self.line(&cached_function_value(
            &function_value_name(name),
            &format!(
                "xe_user_function({:?}, vec![{}], {}, {}, Box::new(|__xe_args: Vec<XeValue>| -> XeValue {{ {}({}) }}))",
                display_name(name),
                field_literals,
                fields.len() - defaults.len(),
                default_values,
                name,
                args,
            ),
            self.uses_tasks,
        ));
        self.emit("\n");
    }

    /// A builtin used as a value, e.g. `apply(upper, words)`.
    fn generate_builtin_value(&mut self, builtin: Builtin) {
        let signature = builtin.signature();
        let body = match signature.max_args {
            None => {
                let call = match builtin {
                    Builtin::Print => "{ xe_builtin_print(__xe_args); XeValue::None }",
                    Builtin::Min => "xe_builtin_min(__xe_args)",
                    Builtin::Max => "xe_builtin_max(__xe_args)",
                    Builtin::Zip => "xe_builtin_zip(__xe_args)",
                    Builtin::Gcd => "XeValue::from(xe_builtin_gcd(__xe_args))",
                    Builtin::Lcm => "XeValue::from(xe_builtin_lcm(__xe_args))",
                    _ => "",
                };
                if call.is_empty() {
                    self.use_module(builtin);
                    convert(
                        &format!("xe_builtin_{}(__xe_args)", builtin.name()),
                        &signature.return_type,
                        &XeType::Unknown,
                    )
                } else {
                    call.to_string()
                }
            }
            Some(max) => {
                let saved_scopes = std::mem::replace(&mut self.scopes, vec![HashMap::new()]);
                let saved_cells = std::mem::take(&mut self.cells);
                let mut arms = Vec::new();
                for count in signature.min_args..=max {
                    let mut binds = String::new();
                    let mut args = Vec::new();
                    for i in 0..count {
                        let name = format!("__xe_arg{i}");
                        binds.push_str(&format!("let {} = __xe_args[{}].clone(); ", local_name(&name), i));
                        self.scopes[0].insert(name.clone(), Local {
                            ty: XeType::Unknown,
                            cell: false,
                        });
                        let arg = TypedExpression {
                            kind: TypedExpressionKind::Identifier(name),
                            ty: XeType::Unknown,
                            span: Span::new(0, 0),
                        };
                        let expected = signature.param_type(i);
                        args.push(if expected.is_dynamic() {
                            arg
                        } else {
                            TypedExpression {
                                ty: expected.clone(),
                                span: Span::new(0, 0),
                                kind: TypedExpressionKind::Unwrap(Box::new(arg), expected),
                            }
                        });
                    }
                    let call = TypedExpression {
                        kind: TypedExpressionKind::BuiltinCall { builtin, args },
                        ty: builtin_result_type(builtin, &signature.return_type),
                        span: Span::new(0, 0),
                    };
                    let code = self.expr_as(&call, &XeType::Unknown);
                    arms.push(format!("{count} => {{ {binds}{code} }}"));
                }
                self.scopes = saved_scopes;
                self.cells = saved_cells;
                format!(
                    "match __xe_args.len() {{ {}, _ => unreachable!() }}",
                    arms.join(", ")
                )
            }
        };
        let max = match signature.max_args {
            Some(max) => format!("Some({max})"),
            None => "None".to_string(),
        };
        self.line(&cached_function_value(
            &builtin_value_name(builtin),
            &format!(
                "xe_function({:?}, {}, {}, Box::new(|__xe_args: Vec<XeValue>| -> XeValue {{ {} }}))",
                builtin.name(),
                signature.min_args,
                max,
                body
            ),
            self.uses_tasks,
        ));
        self.emit("\n");
    }

    fn location_id(&mut self, span: &Span) -> usize {
        let Some(file) = &span.source_name else {
            return 0;
        };
        let key = (file.to_string(), span.line);
        if let Some(id) = self.location_ids.get(&key) {
            return *id;
        }
        let text = self
            .sources
            .get(&**file)
            .and_then(|source| source.lines().nth(span.line.saturating_sub(1)))
            .unwrap_or_default()
            .to_string();
        let id = self.locations.len();
        self.locations.push((file.to_string(), span.line, text));
        self.location_ids.insert(key, id);
        id
    }

    fn generate_block(&mut self, statements: &[TypedStatement]) {
        self.indent_level += 1;
        for s in statements {
            self.generate_statement(s);
        }
        self.indent_level -= 1;
    }

    fn rust_file(&mut self, span: &Span) -> usize {
        let source = span.source_name.as_deref().unwrap_or_default();
        if let Some(known) = self.rust_files.iter().position(|file| file.source == source) {
            return known;
        }
        self.rust_files.push(RustFile::new(self.rust_files.len(), source));
        self.rust_files.len() - 1
    }

    fn rust_lines(&mut self, file: usize, span: &Span, first: usize, code: &str) {
        let mut ids = Vec::new();
        for index in 0..code.lines().count() {
            ids.push(self.location_id(&Span { line: first + index, ..span.clone() }));
        }
        if let (Some(id), true) = (ids.first(), ids.windows(2).all(|pair| pair[1] == pair[0] + 1)) {
            let last = first + ids.len() - 1;
            self.rust_lines.push((self.rust_files[file].file_name(), first, last, *id));
        }
    }

    fn generate_rust_call(&mut self, function: &RustFunction, span: &Span) {
        let file = self.rust_file(span);
        self.rust_files[file].add_function(span.line, function);
        self.rust_lines(file, span, function.line, &function.code);
        let mut names = Vec::new();
        for (index, (param, ty)) in function.params.iter().enumerate() {
            let known = self.local(param);
            let local = match &known {
                Some(Local { cell: true, .. }) => format!("xe_cget(&{}, {param:?})", local_name(param)),
                _ => local_name(param),
            };
            let storage = known.map_or(XeType::Unknown, |local| local.ty);
            let value = match storage {
                XeType::Int | XeType::Boolean => local,
                XeType::Number => format!("{local}.f()"),
                XeType::Text => format!("String::from({local})"),
                _ => format!("{{ use xe_rust_types::*; <{ty} as XeRust>::from_xe(&{local}) }}"),
            };
            self.line(&format!("let __xe_arg{index} = {value};"));
            names.push(format!("__xe_arg{index}"));
        }
        let call = format!(
            "xe_rust_call(move || {}::{}({}))",
            self.rust_files[file].module,
            crate::foreign::rust_name(&function.name),
            names.join(", ")
        );
        let value = match self.return_type {
            XeType::Void | XeType::Int | XeType::Boolean => call,
            XeType::Number => format!("XeNum::from({call})"),
            XeType::Text => format!("XeStr::from({call})"),
            _ => {
                let value = format!("XeRust::into_xe({call})");
                match function.checked.as_ref().filter(|_| function.returns.contains("Value")) {
                    Some(wanted) => {
                        let what = format!("the result of '{}'", function.name);
                        checked_value(&value, &XeType::Unknown, wanted, &what)
                    }
                    None => value,
                }
            }
        };
        self.line(&format!("return {value};"));
    }

    fn generate_statement(&mut self, stmt: &TypedStatement) {
        if matches!(stmt.kind, TypedStatementKind::Nop) {
            return;
        }
        if let TypedStatementKind::RustBody(function) = &stmt.kind {
            return self.generate_rust_call(function, &stmt.span);
        }
        if let TypedStatementKind::Checks(checks) = &stmt.kind {
            for check in checks {
                let code = self.with_operands(&[(&check.value, XeType::Unknown, Pass::Ref)], |_, r| {
                    type_check(&r[0], &check.wanted, &check.what)
                });
                self.line(&code);
                if check.wanted.stores_integers()
                    && let TypedExpressionKind::Identifier(name) = &check.value.kind
                    && let Some(local) = self.local(name)
                {
                    let (cell, name) = (local.cell, local_name(name));
                    self.line(&match cell {
                        true => format!("{{ let __xe_whole = xe_as_integer(xe_cget(&{name}, \"\")); xe_cset(&{name}, __xe_whole); }}"),
                        false => format!("{name} = xe_as_integer({name});"),
                    });
                }
            }
            return;
        }
        self.current_location = self.location_id(&stmt.span);
        if !matches!(stmt.kind, TypedStatementKind::While { .. }) && self.current_location != 0 {
            self.line(&format!("xe_loc({});", self.current_location));
        }
        let main_check = matches!(&stmt.kind, TypedStatementKind::If { condition, .. } if reads_main_flag(condition));
        let quiet = self.quiet;
        self.quiet |= main_check;
        let stop = self.debug_stop(stmt);
        if !stop.is_empty() && !matches!(stmt.kind, TypedStatementKind::While { .. }) {
            self.line(&stop);
        }

        match &stmt.kind {
            TypedStatementKind::Assignment { name, value } => {
                let code = self.assign_code(name, value);
                self.line(&code);
            }
            TypedStatementKind::If {
                condition,
                then_block,
                else_block,
            } => {
                let cond = self.expr_as(condition, &XeType::Boolean);
                self.line(&format!("if {cond} {{"));
                self.generate_block(then_block);
                if let Some(else_stmts) = else_block {
                    self.line("} else {");
                    self.generate_block(else_stmts);
                }
                self.line("}");
            }
            TypedStatementKind::While { condition, body } => {
                let location = self.current_location;
                let cond = self.expr_as(condition, &XeType::Boolean);
                self.line(&format!("while {{ xe_loc({location}); {stop}{cond} }} {{"));
                self.generate_loop_body(body, &[], "");
                self.line("}");
            }
            TypedStatementKind::Repeat { count, body } => {
                let count = self.expr_as(count, &XeType::Number);
                self.line(&format!("for _ in 0..xe_repeat_count({count}) {{"));
                self.generate_loop_body(body, &[], "");
                self.line("}");
            }
            TypedStatementKind::For {
                variables,
                checks,
                iterable,
                body,
            } => {
                let (header, bindings) = self.loop_header(variables, checks, iterable, false);
                self.line(&format!("{header} {{"));
                self.generate_loop_body(body, variables, &bindings);
                self.line("}");
            }
            TypedStatementKind::Unpack {
                value,
                count,
                assignments,
            } => {
                let value = self.expr_as(value, &XeType::Unknown);
                self.temp_counter += 1;
                let items = format!("__xe_unpack{}", self.temp_counter);
                self.line(&format!("let {items} = xe_unpack({value}, {count});"));
                self.unpack_stack.push(items);
                for assignment in assignments {
                    self.generate_statement(assignment);
                }
                self.unpack_stack.pop();
            }
            TypedStatementKind::Return { value } => {
                let return_type = self.return_type.clone();
                let value = match (value, &return_type) {
                    (Some(expr), XeType::Void) => {
                        let code = self.expr(expr);
                        format!("{{ let _ = {code}; }}")
                    }
                    (Some(expr), ty) => self.expr_as(expr, ty),
                    (None, ty) => convert("XeValue::None", &XeType::Unknown, ty),
                };
                if self.try_depth > 0 {
                    self.line(&format!("return XeFlow::Return({value});"));
                } else {
                    self.line(&format!("return {value};"));
                }
            }
            TypedStatementKind::Break => {
                let code = self.loop_exit("Break");
                self.line(&code);
            }
            TypedStatementKind::Continue => {
                let code = self.loop_exit("Continue");
                self.line(&code);
            }
            TypedStatementKind::Expression(expr) => {
                let code = self.expr(expr);
                self.line(&format!("let _ = {code};"));
            }
            TypedStatementKind::IndexAssignment {
                object,
                index,
                value,
                op,
                check,
            } => {
                let checked = check.as_ref().map_or_else(String::new, |(wanted, what)| {
                    let whole = if wanted.stores_integers() { "let __xe_v = xe_as_integer(__xe_v); " } else { "" };
                    format!("{} {whole}", type_check("__xe_v", wanted, what))
                });
                let checked_number = match check {
                    Some((wanted, _)) if !wanted.has(PlainType::Number) && !wanted.has(PlainType::Float) => {
                        let any = format!("let __xe_v = XeValue::Number(__xe_n); {checked}");
                        match wanted.stores_integers() {
                            true => format!(
                                "let __xe_n = if let XeNum::Int(_) = __xe_n {{ __xe_n }} else {{ {any}__xe_v.as_num() }}; "
                            ),
                            false => any,
                        }
                    }
                    _ => String::new(),
                };
                if let Some(index) = numeric_index(index).filter(|_| object.ty != XeType::Text) {
                    let place = match &object.kind {
                        TypedExpressionKind::Identifier(name) if !has_user_calls(index) => self
                            .local(name)
                            .filter(|local| !local.cell && local.ty.is_dynamic())
                            .map(|_| local_name(name)),
                        _ => None,
                    };
                    let (bind_object, object) = match place {
                        Some(place) => (String::new(), place),
                        None => (format!("let __xe_o = {}; ", self.expr_as(object, &XeType::Unknown)), "__xe_o".to_string()),
                    };
                    let index = self.expr_as(index, &XeType::Number);
                    let any = match op {
                        Some(op) => updated(
                            *op,
                            &format!("xe_index_num(&{object}, __xe_k)"),
                            &format!("{checked_number}xe_set_index_number(&{object}, __xe_k, __xe_n);"),
                            &format!("{checked}xe_set_index_num(&{object}, __xe_k, __xe_v);"),
                        ),
                        None => format!("xe_set_index_num(&{object}, __xe_k, __xe_v);"),
                    };
                    let place = format!("{bind_object}let __xe_k: XeNum = {index}; ");
                    let code = match op {
                        Some(_) => {
                            let value = self.expr_as(value, &XeType::Unknown);
                            format!("let __xe_v = {value}; {place}{any}")
                        }
                        None if unwrapped(value).ty == XeType::Boolean => {
                            let value = self.expr(unwrapped(value));
                            format!("let __xe_b = {value}; {place}xe_set_index_boolean(&{object}, __xe_k, __xe_b);")
                        }
                        None => self.store(
                            value,
                            &format!("{place}xe_set_index_number(&{object}, __xe_k, __xe_n);"),
                            &format!("{place}{any}"),
                        ),
                    };
                    self.line(&format!("{{ {code} }}"));
                    return;
                }
                let value = self.expr_as(value, &XeType::Unknown);
                let object = self.expr_as(object, &XeType::Unknown);
                let short = short_list(index);
                let index = self.expr_as(index, &XeType::Unknown);
                let (index, suffix) = match short_items(short, &index) {
                    Some(items) => (format!("&[{items}]"), "_list"),
                    None => (index, ""),
                };
                let update = match op {
                    Some(op) => format!(
                        "let __xe_v = xe_binary({:?}, xe_index{suffix}(&__xe_o, {}__xe_k), __xe_v); {checked}",
                        op.symbol(),
                        if suffix.is_empty() { "&" } else { "" }
                    ),
                    None => String::new(),
                };
                self.line(&format!(
                    "{{ let __xe_v = {value}; let __xe_o = {object}; let __xe_k = {index}; {update}xe_set_index{suffix}(&__xe_o, __xe_k, __xe_v); }}"
                ));
            }
            TypedStatementKind::FieldAssignment {
                object,
                field,
                value,
                op,
            } => {
                let position = self.field_position(object, field);
                let write = match position {
                    Some(position) => format!("xe_set_field_at(__xe_o, {field:?}, {position}, __xe_v);"),
                    None => format!("xe_set_field(__xe_o, {field:?}, __xe_v);"),
                };
                let number = match position {
                    Some(position) => format!("xe_set_field_number_at(__xe_o, {field:?}, {position}, __xe_n);"),
                    None => format!("xe_set_field(__xe_o, {field:?}, XeValue::Number(__xe_n));"),
                };
                let write = match op {
                    Some(op) => updated(*op, &field_read("__xe_o", field, position), &number, &write),
                    None => write,
                };
                let mut place = |body: &str| {
                    self.with_operands(&[(object, XeType::Unknown, Pass::Ref)], |_, r| {
                        format!("{{ let __xe_o = &{}; {body} }}", r[0])
                    })
                };
                let (number, write) = (place(&number), place(&write));
                let code = match op {
                    Some(_) => {
                        let value = self.expr_as(value, &XeType::Unknown);
                        format!("let __xe_v = {value}; {write}")
                    }
                    None => self.store(value, &number, &write),
                };
                self.line(&format!("{{ {code} }}"));
            }
            TypedStatementKind::Try {
                body,
                catch_variable,
                handler,
                finally,
            } => match finally {
                Some(finally) => {
                    self.generate_try_finally(body, catch_variable.as_deref(), handler.as_deref(), finally)
                }
                None => self.generate_try(body, catch_variable.as_deref(), handler.as_deref().unwrap_or_default()),
            },
            TypedStatementKind::Match { subject, cases } => self.generate_match(subject, cases),
            TypedStatementKind::Nop
            | TypedStatementKind::Checks(_)
            | TypedStatementKind::FunctionDef { .. }
            | TypedStatementKind::StructDef { .. }
            | TypedStatementKind::Rust { .. }
            | TypedStatementKind::RustBody(_)
            | TypedStatementKind::EnumDef { .. } => {}
        }
        self.quiet = quiet;
    }

    fn generate_match(&mut self, subject: &TypedExpression, cases: &[TypedMatchCase]) {
        let subject = self.expr_as(subject, &XeType::Unknown);
        self.temp_counter += 1;
        let id = self.temp_counter;
        let subject_name = format!("__xe_subject{id}");
        let matched = format!("__xe_matched{id}");
        self.line("{");
        self.indent_level += 1;
        self.line(&format!("let {subject_name}: XeValue = {subject};"));
        self.line(&format!("let mut {matched} = false;"));
        for case in cases {
            self.temp_counter += 1;
            let captures = format!("__xe_captures{}", self.temp_counter);
            self.line(&format!("if !{matched} {{"));
            self.indent_level += 1;
            if case.capture_count > 0 {
                self.line(&format!(
                    "let mut {captures}: Vec<XeValue> = vec![XeValue::None; {}];",
                    case.capture_count
                ));
            }
            let test = self.pattern_code(&case.pattern, &subject_name, &captures);
            self.line(&format!("if {test} {{"));
            self.indent_level += 1;
            self.unpack_stack.push(captures);
            for capture in &case.captures {
                self.generate_statement(capture);
            }
            self.unpack_stack.pop();
            let guard = case.guard.as_ref().map(|guard| self.expr_as(guard, &XeType::Boolean));
            if let Some(guard) = &guard {
                self.line(&format!("if {guard} {{"));
                self.indent_level += 1;
            }
            self.line(&format!("{matched} = true;"));
            for statement in &case.body {
                self.generate_statement(statement);
            }
            if guard.is_some() {
                self.indent_level -= 1;
                self.line("}");
            }
            self.indent_level -= 1;
            self.line("}");
            self.indent_level -= 1;
            self.line("}");
        }
        self.indent_level -= 1;
        self.line("}");
    }

    fn pattern_code(&mut self, pattern: &TypedPattern, value: &str, captures: &str) -> String {
        match pattern {
            TypedPattern::Wildcard => "true".to_string(),
            TypedPattern::Capture(slot) => format!("{{ {captures}[{slot}] = {value}.clone(); true }}"),
            TypedPattern::Equal(expected) => {
                let expected = self.expr_as(expected, &XeType::Unknown);
                format!("xe_eq(&{value}, &{expected})")
            }
            TypedPattern::Fields { name, fields } => {
                let mut parts = vec![format!("xe_match_struct(&{value}, {name:?})")];
                for (index, sub) in fields {
                    if matches!(sub, TypedPattern::Wildcard) {
                        continue;
                    }
                    self.temp_counter += 1;
                    let item = format!("__xe_p{}", self.temp_counter);
                    let inner = self.pattern_code(sub, &item, captures);
                    parts.push(format!("{{ let {item} = xe_match_field(&{value}, {index}); {inner} }}"));
                }
                format!("({})", parts.join(" && "))
            }
            TypedPattern::List { before, rest, after } => {
                let mut parts = vec![format!(
                    "xe_match_list(&{value}, {}, {})",
                    before.len() + after.len(),
                    rest.is_some()
                )];
                let items = before
                    .iter()
                    .enumerate()
                    .map(|(i, sub)| (i, false, sub))
                    .chain(after.iter().enumerate().map(|(j, sub)| (after.len() - j, true, sub)));
                for (index, from_end, sub) in items {
                    if matches!(sub, TypedPattern::Wildcard) {
                        continue;
                    }
                    self.temp_counter += 1;
                    let item = format!("__xe_p{}", self.temp_counter);
                    let inner = self.pattern_code(sub, &item, captures);
                    parts.push(format!(
                        "{{ let {item} = xe_match_item(&{value}, {index}, {from_end}); {inner} }}"
                    ));
                }
                if let Some(Some(slot)) = rest {
                    parts.push(format!(
                        "{{ {captures}[{slot}] = xe_match_rest(&{value}, {}, {}); true }}",
                        before.len(),
                        after.len()
                    ));
                }
                format!("({})", parts.join(" && "))
            }
            TypedPattern::Or(alternatives) => {
                let alternatives = alternatives
                    .iter()
                    .map(|alternative| self.pattern_code(alternative, value, captures))
                    .collect::<Vec<_>>();
                format!("({})", alternatives.join(" || "))
            }
        }
    }

    fn assign_code(&mut self, name: &str, value: &TypedExpression) -> String {
        if let Some(code) = self.append_code(name, value) {
            return code;
        }
        if let Some(local) = self.local(name) {
            let code = self.expr_as(value, &local.ty);
            if local.cell {
                format!("xe_cset(&{}, {});", local_name(name), code)
            } else {
                format!("{} = {};", local_name(name), code)
            }
        } else if let Some(ty) = self.globals.get(name).cloned() {
            let code = self.expr_as(value, &ty);
            let set = if ty.is_scalar_copy() { "xe_gcset" } else { "xe_gset" };
            format!("{set}(&{}, {});", global_key(name), code)
        } else {
            unreachable!("assignment to undeclared variable '{}'", name)
        }
    }

    fn append_code(&mut self, name: &str, value: &TypedExpression) -> Option<String> {
        let TypedExpressionKind::BinaryOp {
            left,
            op: BinaryOperator::Add,
            right,
        } = &value.kind
        else {
            return None;
        };
        let appends_to_self = matches!(&left.kind, TypedExpressionKind::Identifier(n) if n == name);
        if !appends_to_self || left.ty != XeType::Text || right.ty != XeType::Text {
            return None;
        }
        let text = match &right.kind {
            TypedExpressionKind::String(literal) => format!("{literal:?}"),
            _ => self.expr_as(right, &XeType::Text),
        };
        if self.local(name).is_some_and(|local| local.ty == XeType::Text && !local.cell) {
            return Some(format!(
                "{{ let __xe_v = {}; {}.push_str(&__xe_v); }}",
                text,
                local_name(name)
            ));
        }
        if self.globals.get(name) == Some(&XeType::Text) && !has_user_calls(right) {
            let key = global_key(name);
            return Some(format!(
                "{{ xe_gref(&{}, {:?}, |_| ()); let __xe_v = {}; xe_gappend(&{}, &__xe_v); }}",
                key,
                display_name(name),
                text,
                key
            ));
        }
        None
    }

    /// Module-level variables are borrowed only while no later operand can run user code
    /// that might reassign them.
    fn field_position(&self, object: &TypedExpression, field: &str) -> Option<usize> {
        let known = match &object.ty {
            XeType::Struct(name) => self.struct_fields.get(name),
            _ => None,
        };
        known
            .and_then(|fields| fields.iter().position(|name| name == field))
            .or_else(|| self.field_positions.get(field).copied())
    }

    fn with_operands(
        &mut self,
        operands: &[(&TypedExpression, XeType, Pass)],
        body: impl FnOnce(&mut Self, &[String]) -> String,
    ) -> String {
        let borrows: Vec<Option<Borrow>> = operands
            .iter()
            .enumerate()
            .map(|(i, (expr, target, pass))| {
                let later_pure = operands[i + 1..].iter().all(|(e, _, _)| !has_user_calls(e));
                let peeks = matches!(pass, Pass::Peek)
                    && target.is_dynamic()
                    && is_place(expr)
                    && operands[i..].iter().all(|(e, _, _)| only_reads(e));
                if peeks {
                    return Some(Borrow::Inside);
                }
                self.borrowable(expr, target, *pass, later_pure)
            })
            .collect();
        let last_global = borrows
            .iter()
            .rposition(|borrow| matches!(borrow, Some(Borrow::Global { .. } | Borrow::Inside)));

        let mut prefix = String::new();
        let mut suffix = String::new();
        let mut refs = Vec::with_capacity(operands.len());
        for (i, ((expr, target, _), borrow)) in operands.iter().zip(borrows).enumerate() {
            match borrow {
                Some(Borrow::Place(place)) => refs.push(place),
                Some(Borrow::Inside) => {
                    let (open, close, place) = self.peek(expr);
                    prefix.push_str(&open);
                    suffix.insert_str(0, &close);
                    refs.push(place);
                }
                Some(Borrow::Global { key, name }) => {
                    self.temp_counter += 1;
                    let reference = format!("__xe_ref{}", self.temp_counter);
                    prefix.push_str(&format!("xe_gref(&{key}, {name:?}, |{reference}| {{ "));
                    suffix.push_str(" })");
                    refs.push(format!("(*{reference})"));
                }
                None => {
                    let code = self.expr_as(expr, target);
                    if last_global.is_some_and(|last| i < last) {
                        self.temp_counter += 1;
                        let temp = format!("__xe_t{}", self.temp_counter);
                        prefix.push_str(&format!("let {temp} = {code}; "));
                        refs.push(temp);
                    } else {
                        refs.push(format!("({code})"));
                    }
                }
            }
        }
        let body = body(self, &refs);
        if prefix.is_empty() {
            body
        } else {
            format!("{{ {prefix}{body}{suffix} }}")
        }
    }

    fn numbers_first(&mut self, expr: &TypedExpression) -> Option<String> {
        let (numbers, general) = self.number_and_general(expr)?;
        let found = if expr.ty == XeType::Unknown { "XeValue::Number(__xe_n)" } else { "__xe_n" };
        Some(format!("(match {numbers} {{ Some(__xe_n) => {found}, None => {general} }})"))
    }

    fn compare_numbers_first(&mut self, expr: &TypedExpression) -> Option<String> {
        let TypedExpressionKind::BinaryOp { left, op, right } = &expr.kind else {
            return None;
        };
        let compared = matches!(
            op,
            BinaryOperator::Less | BinaryOperator::Greater | BinaryOperator::LessEqual | BinaryOperator::GreaterEqual
        );
        let dynamic = left.ty == XeType::Unknown && right.ty == XeType::Unknown;
        if self.in_fallback || !compared || !dynamic || !only_reads(expr) || !(is_place(left) || is_place(right)) {
            return None;
        }
        self.in_fallback = true;
        let left = self.as_numbers(left);
        let right = self.as_numbers(right);
        let general = self.expr(expr);
        self.in_fallback = false;
        Some(format!(
            "(match (|| -> Option<bool> {{ Some({} {} {}) }})() {{ Some(__xe_b) => __xe_b, None => {general} }})",
            left?,
            op.symbol(),
            right?
        ))
    }

    fn store(&mut self, value: &TypedExpression, number: &str, any: &str) -> String {
        let inner = unwrapped(value);
        if inner.ty.is_number() {
            let code = self.expr_as(inner, &XeType::Number);
            return format!("let __xe_n: XeNum = {code}; {number}");
        }
        if let Some((numbers, general)) = self.number_and_general(value) {
            return format!(
                "match {numbers} {{ Some(__xe_n) => {{ {number} }} None => {{ let __xe_v = {general}; {any} }} }}"
            );
        }
        let code = self.expr_as(value, &XeType::Unknown);
        format!("let __xe_v = {code}; {any}")
    }

    fn number_and_general(&mut self, expr: &TypedExpression) -> Option<(String, String)> {
        let wanted = match &expr.kind {
            TypedExpressionKind::BinaryOp { left, right, .. } => match expr.ty {
                XeType::Unknown => true,
                XeType::Number => has_dynamic_math(left) || has_dynamic_math(right),
                _ => false,
            },
            TypedExpressionKind::Unwrap(inner, XeType::Number) => {
                inner.ty == XeType::Unknown && matches!(inner.kind, TypedExpressionKind::BinaryOp { .. })
            }
            _ => false,
        };
        if self.in_fallback || !wanted || !only_reads(expr) {
            return None;
        }
        self.in_fallback = true;
        let numbers = self.as_numbers(expr);
        let general = numbers.is_some().then(|| self.expr(expr));
        self.in_fallback = false;
        Some((format!("(|| -> Option<XeNum> {{ Some({}) }})()", numbers?), general?))
    }

    fn as_numbers(&mut self, expr: &TypedExpression) -> Option<String> {
        match &expr.kind {
            TypedExpressionKind::Wrap(inner) if inner.ty.is_number() => self.as_numbers(inner),
            TypedExpressionKind::Unwrap(inner, XeType::Number) => self.as_numbers(inner),
            TypedExpressionKind::BinaryOp { left, op, right }
                if matches!(expr.ty, XeType::Unknown | XeType::Number)
                    && matches!(op, BinaryOperator::Add | BinaryOperator::Subtract | BinaryOperator::Multiply | BinaryOperator::Divide) =>
            {
                let left = self.as_numbers(left)?;
                let right = self.as_numbers(right)?;
                Some(match op {
                    BinaryOperator::Divide => format!("xe_div({left}, {right})"),
                    _ => format!("({left} {} {right})", op.symbol()),
                })
            }
            _ if expr.ty.is_number() => Some(self.expr_as(expr, &XeType::Number)),
            TypedExpressionKind::Index { object, index } if expr.ty == XeType::Unknown && is_place(expr) => {
                let index = numeric_index(index)?;
                let code = self.with_operands(
                    &[(object, XeType::Unknown, Pass::Peek), (index, XeType::Number, Pass::Owned)],
                    |_, r| format!("xe_item_number(&{}, {})", r[0], r[1]),
                );
                Some(format!("({code}?)"))
            }
            TypedExpressionKind::Identifier(_) | TypedExpressionKind::Index { .. } | TypedExpressionKind::FieldAccess { .. }
                if expr.ty == XeType::Unknown =>
            {
                let code = self.with_operands(&[(expr, XeType::Unknown, Pass::Peek)], |_, r| format!("xe_number(&{})", r[0]));
                Some(format!("({code}?)"))
            }
            _ => None,
        }
    }

    fn peek(&mut self, expr: &TypedExpression) -> (String, String, String) {
        let (object, read) = match &expr.kind {
            TypedExpressionKind::Index { object, index } => {
                let index = numeric_index(index).expect("a place has a number index");
                (object, Some(index))
            }
            TypedExpressionKind::FieldAccess { object, .. } => (object, None),
            _ => unreachable!("only list items and fields are places"),
        };
        let (mut open, close, object) = if is_place(object) {
            self.peek(object)
        } else {
            match self.borrowable(object, &XeType::Unknown, Pass::Ref, true) {
                Some(Borrow::Place(place)) => (String::new(), String::new(), place),
                Some(Borrow::Global { key, name }) => {
                    self.temp_counter += 1;
                    let reference = format!("__xe_ref{}", self.temp_counter);
                    let open = format!("xe_gref(&{key}, {name:?}, |{reference}| {{ ");
                    (open, " })".to_string(), format!("(*{reference})"))
                }
                _ => {
                    let code = self.expr_as(object, &XeType::Unknown);
                    (String::new(), String::new(), format!("({code})"))
                }
            }
        };
        let step = match (read, &expr.kind) {
            (Some(index), _) => format!("xe_peek_index(&{object}, {}", self.expr_as(index, &XeType::Number)),
            (None, TypedExpressionKind::FieldAccess { object: owner, field }) => match self.field_position(owner, field) {
                Some(position) => format!("xe_peek_field_at(&{object}, {field:?}, {position}"),
                None => format!("xe_peek_field(&{object}, {field:?}"),
            },
            _ => unreachable!("only fields have no index"),
        };
        self.temp_counter += 1;
        let reference = format!("__xe_ref{}", self.temp_counter);
        open.push_str(&format!("{step}, |{reference}| {{ "));
        (open, format!(" }}){close}"), format!("(*{reference})"))
    }

    fn borrowable(
        &self,
        expr: &TypedExpression,
        target: &XeType,
        pass: Pass,
        later_pure: bool,
    ) -> Option<Borrow> {
        let same_kind = |ty: &XeType| ty == target || (ty.is_dynamic() && target.is_dynamic());
        match (&expr.kind, pass) {
            (_, Pass::Owned) => None,
            (TypedExpressionKind::String(literal), Pass::RefOrStr) if *target == XeType::Text => {
                Some(Borrow::Place(format!("*{literal:?}")))
            }
            (TypedExpressionKind::Identifier(name), _) if same_kind(&expr.ty) => {
                if let Some(local) = self.local(name) {
                    return (!local.cell).then(|| Borrow::Place(local_name(name)));
                }
                let stored = self.globals.get(name)?;
                (later_pure && same_kind(stored) && !stored.is_scalar_copy()).then(|| Borrow::Global {
                    key: global_key(name),
                    name: display_name(name).to_string(),
                })
            }
            _ => None,
        }
    }

    fn loop_header(
        &mut self,
        variables: &[(String, XeType)],
        checks: &[Option<Arc<CheckedType>>],
        iterable: &TypedExpression,
        unpack: bool,
    ) -> (String, String) {
        let range_args = match &iterable.kind {
            TypedExpressionKind::BuiltinCall {
                builtin: Builtin::Range,
                args,
            } => Some(args),
            _ => None,
        };
        let (header, item, item_type) = match range_args {
            Some(args) => {
                let args = args
                    .iter()
                    .map(|arg| self.expr_as(arg, &XeType::Number))
                    .collect::<Vec<_>>();
                let (start, stop, step) = match args.as_slice() {
                    [stop] => ("XeNum::Int(0)".to_string(), stop.clone(), "XeNum::Int(1)".to_string()),
                    [start, stop] => (start.clone(), stop.clone(), "XeNum::Int(1)".to_string()),
                    [start, stop, step] => (start.clone(), stop.clone(), step.clone()),
                    _ => unreachable!("range() takes 1 to 3 arguments"),
                };
                (
                    format!("for __xe_n in xe_range({start}, {stop}, {step})"),
                    "__xe_n",
                    XeType::Number,
                )
            }
            None => {
                let iterable = self.expr_as(iterable, &XeType::Unknown);
                (
                    format!("for __xe_item in xe_loop(&{iterable})"),
                    "__xe_item",
                    XeType::Unknown,
                )
            }
        };
        let bindings = match variables {
            [(name, ty)] if !unpack => format!("{} ", self.binding(name, ty, &loop_value(name, item, &item_type, ty, checks[0].as_deref()))),
            _ => {
                let mut code = format!(
                    "let __xe_parts = xe_unpack({}, {}); ",
                    convert(item, &item_type, &XeType::Unknown),
                    variables.len()
                );
                for (i, (name, ty)) in variables.iter().enumerate() {
                    let value = loop_value(name, &format!("__xe_parts[{i}].clone()"), &XeType::Unknown, ty, checks[i].as_deref());
                    code.push_str(&format!("{} ", self.binding(name, ty, &value)));
                }
                code
            }
        };
        (header, bindings)
    }

    fn generate_loop_body(
        &mut self,
        body: &[TypedStatement],
        variables: &[(String, XeType)],
        bindings: &str,
    ) {
        self.indent_level += 1;
        self.loop_try_depths.push(self.try_depth);
        let has_variables = !variables.is_empty();
        if has_variables {
            self.line(bindings.trim_end());
            let scope = self.scope_for(variables);
            self.scopes.push(scope);
            if self.debug {
                let names = variables.iter().map(|(name, _)| name.clone()).collect::<Vec<_>>();
                let code = self.debug_scope(&names);
                self.line(&code);
            }
        }
        for s in body {
            self.generate_statement(s);
        }
        if has_variables {
            self.scopes.pop();
        }
        self.loop_try_depths.pop();
        self.indent_level -= 1;
    }

    /// `break` or `continue`; inside a `try` body (a closure) it is passed out as a value.
    fn loop_exit(&self, kind: &str) -> String {
        match self.loop_try_depths.last() {
            Some(depth) if *depth == self.try_depth => format!("{};", kind.to_lowercase()),
            Some(_) => format!("return XeFlow::{kind};"),
            None => "unreachable!()".to_string(),
        }
    }

    /// `try` runs its body in a closure under `catch_unwind`; runtime errors are panics.
    /// `return`, `break` and `continue` inside the body leave the closure as `XeFlow`.
    fn generate_try(
        &mut self,
        body: &[TypedStatement],
        catch_variable: Option<&str>,
        handler: &[TypedStatement],
    ) {
        self.temp_counter += 1;
        let flow = format!("__xe_flow{}", self.temp_counter);
        let result_type = self.return_type.to_rust_type();

        self.line(&format!(
            "let {flow}: XeFlow<{result_type}> = match std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| -> XeFlow<{result_type}> {{"
        ));
        self.try_depth += 1;
        if self.debug {
            self.line("    let __xe_try = xe_debug_try();");
        }
        self.generate_block(body);
        self.try_depth -= 1;
        self.line("    XeFlow::Normal");
        self.line("})) {");
        self.line("    Ok(flow) => flow,");
        self.line("    Err(payload) => {");
        self.indent_level += 1;
        self.line("    let __xe_message = xe_panic_message(payload);");
        if let Some(name) = catch_variable {
            let message = TypedExpression {
                kind: TypedExpressionKind::Identifier("__xe_message".to_string()),
                ty: XeType::Text,
                span: Span::new(0, 0),
            };
            self.scopes.push(HashMap::from([(
                "__xe_message".to_string(),
                Local {
                    ty: XeType::Text,
                    cell: false,
                },
            )]));
            let code = self.assign_code(name, &message);
            self.scopes.pop();
            // `l___xe_message` is the local-name form of the message binding.
            self.line(&format!("    let {} = XeStr::from(__xe_message);", local_name("__xe_message")));
            self.line(&format!("    {code}"));
        }
        self.generate_block(handler);
        self.line("    XeFlow::Normal");
        self.indent_level -= 1;
        self.line("    }");
        self.line("};");

        let break_arm = self.loop_exit("Break");
        let continue_arm = self.loop_exit("Continue");
        let return_arm = if self.try_depth > 0 {
            "return XeFlow::Return(__xe_r);"
        } else {
            "return __xe_r;"
        };
        self.line(&format!(
            "match {flow} {{ XeFlow::Normal => {{}} XeFlow::Break => {{ {break_arm} }} XeFlow::Continue => {{ {continue_arm} }} XeFlow::Return(__xe_r) => {{ {return_arm} }} }}"
        ));
    }

    fn generate_try_finally(
        &mut self,
        body: &[TypedStatement],
        catch_variable: Option<&str>,
        handler: Option<&[TypedStatement]>,
        finally: &[TypedStatement],
    ) {
        self.temp_counter += 1;
        let outcome = format!("__xe_outcome{}", self.temp_counter);
        let location = format!("__xe_location{}", self.temp_counter);
        let result_type = self.return_type.to_rust_type();

        self.line(&format!(
            "let {outcome} = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| -> XeFlow<{result_type}> {{"
        ));
        self.try_depth += 1;
        self.indent_level += 1;
        match handler {
            Some(handler) => self.generate_try(body, catch_variable, handler),
            None => self.generate_block(body),
        }
        self.line("XeFlow::Normal");
        self.indent_level -= 1;
        self.try_depth -= 1;
        self.line("}));");
        self.line(&format!("let {location} = xe_current_location();"));
        self.generate_block(finally);

        let break_arm = self.loop_exit("Break");
        let continue_arm = self.loop_exit("Continue");
        let return_arm = if self.try_depth > 0 {
            "return XeFlow::Return(__xe_r);"
        } else {
            "return __xe_r;"
        };
        self.line(&format!(
            "match {outcome} {{ Ok(XeFlow::Normal) => {{}} Ok(XeFlow::Break) => {{ {break_arm} }} Ok(XeFlow::Continue) => {{ {continue_arm} }} Ok(XeFlow::Return(__xe_r)) => {{ {return_arm} }} Err(payload) => {{ xe_loc({location}); std::panic::resume_unwind(payload) }} }}"
        ));
    }

    /// Generates `expr` and converts the result to `target`.
    fn expr_as(&mut self, expr: &TypedExpression, target: &XeType) -> String {
        let code = self.expr(expr);
        convert(&code, &expr.ty, target)
    }

    /// Re-marks the current statement after a call returns, so later errors in the
    /// statement are not reported at a line inside the callee.
    fn after_call(&self, call: String) -> String {
        if self.current_location == 0 {
            call
        } else {
            format!(
                "{{ let __xe_r = {}; xe_loc({}); __xe_r }}",
                call, self.current_location
            )
        }
    }

    /// Generates a Rust expression whose type is `expr.ty.to_rust_type()`.
    fn expr(&mut self, expr: &TypedExpression) -> String {
        if let Some(code) = self.numbers_first(expr).or_else(|| self.compare_numbers_first(expr)) {
            return code;
        }
        match &expr.kind {
            TypedExpressionKind::Number(NumberLiteral::Int(n)) => format!("{n}i64"),
            TypedExpressionKind::Number(NumberLiteral::Float(n)) => format!("XeNum::Float({n:?}f64)"),
            TypedExpressionKind::String(s) => format!("XeStr::from({s:?})"),
            TypedExpressionKind::Boolean(b) => b.to_string(),
            TypedExpressionKind::None => "XeValue::None".to_string(),
            TypedExpressionKind::List(elements) => {
                let items = elements
                    .iter()
                    .map(|e| self.expr_as(e, &XeType::Unknown))
                    .collect::<Vec<_>>()
                    .join(", ");
                format!("xe_list(vec![{items}])")
            }
            TypedExpressionKind::Set(elements) => {
                let items = elements
                    .iter()
                    .map(|e| self.expr_as(e, &XeType::Unknown))
                    .collect::<Vec<_>>()
                    .join(", ");
                format!("xe_new_set(vec![{items}].iter().map(XeKey::from_value))")
            }
            TypedExpressionKind::Map(entries) => {
                let entries = entries
                    .iter()
                    .map(|(k, v)| {
                        let k = self.expr_as(k, &XeType::Unknown);
                        let v = self.expr_as(v, &XeType::Unknown);
                        format!("({k}, {v})")
                    })
                    .collect::<Vec<_>>()
                    .join(", ");
                format!("xe_make_map(vec![{entries}])")
            }
            TypedExpressionKind::Identifier(name) => {
                if let Some(local) = self.local(name) {
                    let read = if local.cell {
                        format!("xe_cget(&{}, {:?})", local_name(name), name)
                    } else {
                        format!("{}.clone()", local_name(name))
                    };
                    convert(&read, &local.ty, &expr.ty)
                } else if let Some(ty) = self.globals.get(name).cloned() {
                    let get = if ty.is_scalar_copy() { "xe_gcget" } else { "xe_gget" };
                    let read = format!("{get}(&{}, {:?})", global_key(name), display_name(name));
                    convert(&read, &ty, &expr.ty)
                } else {
                    unreachable!("undeclared variable '{}'", name)
                }
            }
            TypedExpressionKind::FunctionRef(name) => format!("{}()", function_value_name(name)),
            TypedExpressionKind::BuiltinRef(builtin) => {
                if !self.builtin_values.contains(builtin) {
                    self.builtin_values.push(*builtin);
                }
                format!("{}()", builtin_value_name(*builtin))
            }
            TypedExpressionKind::BinaryOp { left, op, right } => self.binary_op(expr, left, *op, right),
            TypedExpressionKind::Bind { name, value, body } => {
                let code = self.expr(value);
                let mut scope = HashMap::new();
                scope.insert(name.clone(), Local {
                    ty: value.ty.clone(),
                    cell: false,
                });
                self.scopes.push(scope);
                let body = self.expr_as(body, &expr.ty);
                self.scopes.pop();
                format!("{{ let {} = {code}; {body} }}", local_name(name))
            }
            TypedExpressionKind::UnaryOp { op, operand } => match op {
                UnaryOperator::Negate if operand.ty == XeType::Int => {
                    format!("xe_int_neg({})", self.expr(operand))
                }
                UnaryOperator::Negate => format!("(-{})", self.expr_as(operand, &XeType::Number)),
                UnaryOperator::Not => format!("(!{})", self.expr_as(operand, &XeType::Boolean)),
                UnaryOperator::BitNot if operand.ty == XeType::Int => format!("(!{})", self.expr(operand)),
                UnaryOperator::BitNot => format!("xe_num_bitnot({})", self.expr_as(operand, &XeType::Number)),
            },
            TypedExpressionKind::FunctionCall { name, args, order } => {
                let param_types = self.function_params.get(name).cloned().unwrap_or_default();
                let mut codes = args
                    .iter()
                    .zip(param_types.iter())
                    .map(|(arg, ty)| self.expr_as(arg, ty))
                    .collect::<Vec<_>>();
                let mut prefix = String::new();
                for &index in order {
                    self.temp_counter += 1;
                    let temp = format!("__xe_a{}", self.temp_counter);
                    prefix.push_str(&format!("let {temp} = {}; ", codes[index]));
                    codes[index] = temp;
                }
                let call = if prefix.is_empty() {
                    format!("{name}({})", codes.join(", "))
                } else {
                    format!("{{ {prefix}{name}({}) }}", codes.join(", "))
                };
                let call = self.after_call(call);
                // A call analyzed before its callee sees a provisional `unknown` type.
                let actual = self.function_returns.get(name).cloned().unwrap_or(XeType::Unknown);
                convert(&call, &actual, &expr.ty)
            }
            TypedExpressionKind::BuiltinCall { builtin, args } => {
                let code = self.builtin_call(*builtin, args);
                let actual = builtin_result_type(*builtin, &builtin.signature().return_type);
                convert(&code, &actual, &expr.ty)
            }
            TypedExpressionKind::DynamicCall { callee, args, keywords } => {
                let callee = self.expr_as(callee, &XeType::Unknown);
                let args = self.dynamic_args(args);
                let call = if keywords.is_empty() {
                    format!("xe_call(&{callee}, {args})")
                } else {
                    let keywords = self.keyword_args(keywords);
                    format!("xe_call_kw(&{callee}, {args}, {keywords})")
                };
                let call = self.after_call(call);
                convert(&call, &XeType::Unknown, &expr.ty)
            }
            TypedExpressionKind::MethodCall {
                object,
                method,
                args,
                keywords,
                fallback,
                field_first,
            } => {
                let object = self.expr_as(object, &XeType::Unknown);
                let args = self.dynamic_args(args);
                let keywords = self.keyword_args(keywords);
                let fallback = match fallback {
                    Some(function)
                        if !self.uses_tasks
                            && matches!(&function.kind, TypedExpressionKind::BuiltinRef(builtin) if builtin.module() == Some(StdModule::Task)) =>
                    {
                        "None".to_string()
                    }
                    Some(function) => format!("Some({})", self.expr_as(function, &XeType::Unknown)),
                    None => "None".to_string(),
                };
                let call = self.after_call(format!(
                    "xe_call_method({object}, {method:?}, {args}, {keywords}, {fallback}, {field_first})"
                ));
                convert(&call, &XeType::Unknown, &expr.ty)
            }
            TypedExpressionKind::DefaultArg { function, index } => {
                self.after_call(format!("{}()", default_function_name(function, *index)))
            }
            TypedExpressionKind::UnpackItem(index) => {
                let items = self.unpack_stack.last().expect("inside an unpack");
                format!("{items}[{index}].clone()")
            }
            TypedExpressionKind::Conditional {
                condition,
                then_value,
                else_value,
            } => {
                let condition = self.expr_as(condition, &XeType::Boolean);
                let then_value = self.expr_as(then_value, &expr.ty);
                let else_value = self.expr_as(else_value, &expr.ty);
                format!("(if {condition} {{ {then_value} }} else {{ {else_value} }})")
            }
            TypedExpressionKind::Comprehension { kind, clauses } => self.comprehension(kind, clauses),
            TypedExpressionKind::Lambda {
                params,
                captures,
                cells,
                body,
            } => self.lambda(params, captures, cells, body),
            TypedExpressionKind::Closure {
                name,
                self_name,
                params,
                defaults,
                variadic,
                captures,
                locals,
                cells,
                body,
            } => self.closure(name, self_name.as_deref(), params, defaults, *variadic, captures, locals, cells, body),
            TypedExpressionKind::Index { object, index }
                if object.ty != XeType::Text && numeric_index(index).is_some() =>
            {
                let index = numeric_index(index).expect("checked by the guard");
                let code = self.with_operands(
                    &[(object, XeType::Unknown, Pass::Peek), (index, XeType::Number, Pass::Owned)],
                    |_, r| format!("xe_index_num(&{}, {})", r[0], r[1]),
                );
                convert(&code, &XeType::Unknown, &expr.ty)
            }
            TypedExpressionKind::Index { object, index } => {
                let (target, function) = if object.ty == XeType::Text {
                    (XeType::Text, "xe_text_index")
                } else {
                    (XeType::Unknown, "xe_index")
                };
                let code = self.with_operands(
                    &[(object, target, Pass::Ref), (index, XeType::Unknown, Pass::Ref)],
                    |_, r| match short_items(short_list(index), &r[1]) {
                        Some(items) if function == "xe_index" => format!("xe_index_list(&{}, &[{items}])", r[0]),
                        _ => format!("{}(&{}, &{})", function, r[0], r[1]),
                    },
                );
                convert(&code, &XeType::Unknown, &expr.ty)
            }
            TypedExpressionKind::Slice { object, start, end, step } => {
                let is_text = object.ty == XeType::Text && step.is_none();
                let target = if is_text { XeType::Text } else { XeType::Unknown };
                let mut operands = vec![(&**object, target, Pass::Ref)];
                operands.extend(start.iter().map(|b| (&**b, XeType::Number, Pass::Owned)));
                operands.extend(end.iter().map(|b| (&**b, XeType::Number, Pass::Owned)));
                operands.extend(step.iter().map(|b| (&**b, XeType::Number, Pass::Owned)));
                let code = self.with_operands(&operands, |_, r| {
                    let mut bounds = r[1..].iter().map(|b| format!("Some({b})"));
                    let mut bound = |present: bool| {
                        if present {
                            bounds.next().unwrap()
                        } else {
                            "None".to_string()
                        }
                    };
                    let (start, end) = (bound(start.is_some()), bound(end.is_some()));
                    if step.is_some() {
                        format!("xe_slice_step(&{}, {}, {}, {})", r[0], start, end, bound(true))
                    } else if is_text {
                        format!("XeValue::Text(xe_text_slice(&{}, {}, {}))", r[0], start, end)
                    } else {
                        format!("xe_slice(&{}, {}, {})", r[0], start, end)
                    }
                });
                convert(&code, &XeType::Unknown, &expr.ty)
            }
            TypedExpressionKind::FieldAccess { object, field } => {
                let position = self.field_position(object, field);
                let code = self.with_operands(&[(object, XeType::Unknown, Pass::Peek)], |_, r| {
                    field_read(&format!("&{}", r[0]), field, position)
                });
                convert(&code, &XeType::Unknown, &expr.ty)
            }
            TypedExpressionKind::Truthy(inner) if inner.ty == XeType::Text => self.with_operands(
                &[(inner, XeType::Text, Pass::Ref)],
                |_, r| format!("!{}.is_empty()", r[0]),
            ),
            TypedExpressionKind::Truthy(inner)
                if inner.ty.is_dynamic()
                    && (matches!(inner.kind, TypedExpressionKind::Identifier(_)) || is_place(inner) && only_reads(inner)) =>
            {
                self.with_operands(&[(inner, XeType::Unknown, Pass::Peek)], |_, r| format!("xe_truthy(&{})", r[0]))
            }
            TypedExpressionKind::Truthy(inner) => {
                let code = self.expr(inner);
                match &inner.ty {
                    XeType::Boolean => code,
                    XeType::Number => format!("({code}).truthy()"),
                    XeType::Int => format!("({code} != 0)"),
                    XeType::Void => format!("{{ {code}; false }}"),
                    _ => format!("xe_truthy(&{code})"),
                }
            }
            TypedExpressionKind::Wrap(inner) => self.expr_as(inner, &expr.ty),
            TypedExpressionKind::Unwrap(inner, XeType::Number)
                if inner.ty == XeType::Unknown
                    && matches!(inner.kind, TypedExpressionKind::Index { .. })
                    && is_place(inner)
                    && only_reads(inner) =>
            {
                let TypedExpressionKind::Index { object, index } = &inner.kind else {
                    unreachable!("checked by the guard");
                };
                let index = numeric_index(index).expect("a place has a number index");
                self.with_operands(
                    &[(object, XeType::Unknown, Pass::Peek), (index, XeType::Number, Pass::Owned)],
                    |_, r| format!("xe_item_as_number(&{}, {})", r[0], r[1]),
                )
            }
            TypedExpressionKind::Unwrap(inner, ty)
                if ty.is_scalar_copy() && inner.ty == XeType::Unknown && is_place(inner) && only_reads(inner) =>
            {
                self.with_operands(&[(inner, XeType::Unknown, Pass::Peek)], |_, r| convert(&r[0], &XeType::Unknown, ty))
            }
            TypedExpressionKind::Unwrap(inner, ty) => self.expr_as(inner, ty),
            TypedExpressionKind::Check(check)
                if check.wanted.storage().is_number()
                    && matches!(check.value.kind, TypedExpressionKind::Index { .. })
                    && is_place(&check.value)
                    && only_reads(&check.value) =>
            {
                let TypedExpressionKind::Index { object, index } = &check.value.kind else {
                    unreachable!("checked by the guard");
                };
                let index = numeric_index(index).expect("a place has a number index");
                let (what, wanted) = (&check.what, &check.wanted);
                self.with_operands(
                    &[(object, XeType::Unknown, Pass::Peek), (index, XeType::Number, Pass::Owned)],
                    |_, r| match wanted.storage() {
                        XeType::Int => format!("xe_item_int(&{}, {}, {what:?})", r[0], r[1]),
                        _ => format!("xe_item_typed_number(&{}, {}, {what:?}, {:?})", r[0], r[1], wanted.text),
                    },
                )
            }
            TypedExpressionKind::Check(check)
                if check.wanted.storage().is_scalar_copy() && is_place(&check.value) && only_reads(&check.value) =>
            {
                self.with_operands(&[(&check.value, XeType::Unknown, Pass::Peek)], |_, r| {
                    checked_value(&r[0], &XeType::Unknown, &check.wanted, &check.what)
                })
            }
            TypedExpressionKind::Check(check) => {
                let code = self.expr(&check.value);
                checked_value(&code, &check.value.ty, &check.wanted, &check.what)
            }
        }
    }

    fn dynamic_args(&mut self, args: &[TypedExpression]) -> String {
        let args = args
            .iter()
            .map(|arg| self.expr_as(arg, &XeType::Unknown))
            .collect::<Vec<_>>()
            .join(", ");
        format!("vec![{args}]")
    }

    fn keyword_args(&mut self, keywords: &[(String, TypedExpression)]) -> String {
        let keywords = keywords
            .iter()
            .map(|(name, value)| format!("({name:?}, {})", self.expr_as(value, &XeType::Unknown)))
            .collect::<Vec<_>>()
            .join(", ");
        format!("vec![{keywords}]")
    }

    fn comprehension(&mut self, kind: &TypedComprehensionKind, clauses: &[TypedComprehensionClause]) -> String {
        let base = self.scopes.len();
        self.temp_counter += 1;
        let out = format!("__xe_out{}", self.temp_counter);
        let empty = match kind {
            TypedComprehensionKind::Set(_) => "XeMap::<()>::default()",
            _ => "Vec::new()",
        };
        let mut code = format!("{{ let mut {out} = {empty}; ");
        let mut open = 0;
        for clause in clauses {
            match clause {
                TypedComprehensionClause::For {
                    variables,
                    checks,
                    iterable,
                    unpack,
                } => {
                    let (header, bindings) = self.loop_header(variables, checks, iterable, *unpack);
                    code.push_str(&format!("{header} {{ {bindings}"));
                    let scope = self.scope_for(variables);
                    self.scopes.push(scope);
                }
                TypedComprehensionClause::If(condition) => {
                    let condition = self.expr_as(condition, &XeType::Boolean);
                    code.push_str(&format!("if {condition} {{ "));
                }
            }
            open += 1;
        }
        let result = match kind {
            TypedComprehensionKind::List(element) => {
                let element = self.expr_as(element, &XeType::Unknown);
                code.push_str(&format!("let __xe_e = {element}; {out}.push(__xe_e); "));
                format!("xe_list({out})")
            }
            TypedComprehensionKind::Set(element) => {
                let element = self.expr_as(element, &XeType::Unknown);
                code.push_str(&format!("let __xe_e = {element}; {out}.insert(XeKey::from_value(&__xe_e), ()); "));
                format!("XeValue::Set(Rc::new(RefCell::new({out})))")
            }
            TypedComprehensionKind::Map(key, value) => {
                let key = self.expr_as(key, &XeType::Unknown);
                let value = self.expr_as(value, &XeType::Unknown);
                code.push_str(&format!("let __xe_e = ({key}, {value}); {out}.push(__xe_e); "));
                format!("xe_make_map({out})")
            }
        };
        self.scopes.truncate(base);
        code.push_str(&"} ".repeat(open));
        code.push_str(&result);
        code.push_str(" }");
        code
    }

    fn capture_environment(&self, params: &[String], captures: &[String]) -> (String, String, HashMap<String, Local>) {
        let mut copies = String::new();
        let mut binds = String::new();
        let mut scope = HashMap::new();
        for name in captures {
            if params.contains(name) {
                continue;
            }
            let local = self.local(name).unwrap_or(Local {
                ty: XeType::Unknown,
                cell: false,
            });
            copies.push_str(&format!("let __xe_c_{} = {}.clone(); ", name, local_name(name)));
            binds.push_str(&format!("let mut {} = __xe_c_{}.clone(); ", local_name(name), name));
            scope.insert(name.clone(), local);
        }
        (copies, binds, scope)
    }

    fn lambda(
        &mut self,
        params: &[String],
        captures: &[String],
        cells: &[String],
        body: &TypedExpression,
    ) -> String {
        let captured = self.captured_locals(params, captures);
        let (copies, mut binds, mut scope) = self.capture_environment(params, captures);
        let saved_cells = std::mem::replace(&mut self.cells, cells.iter().cloned().collect());
        for (i, param) in params.iter().enumerate() {
            scope.insert(param.clone(), self.local_for(param, &XeType::Unknown));
            let code = self.binding(param, &XeType::Unknown, &format!("__xe_args[{i}].clone()"));
            binds.push_str(&format!("{code} "));
        }

        let saved_scopes = std::mem::replace(&mut self.scopes, vec![scope]);
        if self.debug {
            let names = captures.iter().filter(|name| !params.contains(name)).chain(params).cloned().collect::<Vec<_>>();
            binds.push_str(&self.debug_frame("<lambda>", &names));
            binds.push_str(&format!(" xe_debug_lambda({}); ", self.current_location));
        }
        let body = self.expr_as(body, &XeType::Unknown);
        self.scopes = saved_scopes;
        self.cells = saved_cells;

        let function = format!(
            "{{ {}xe_function(\"<lambda>\", {n}, Some({n}), Box::new(move |__xe_args: Vec<XeValue>| -> XeValue {{ xe_loc({}); {}{} }})) }}",
            copies,
            self.current_location,
            binds,
            body,
            n = params.len()
        );
        self.rebuildable(function, &captured, Vec::new())
    }

    fn binary_op(
        &mut self,
        expr: &TypedExpression,
        left: &TypedExpression,
        op: BinaryOperator,
        right: &TypedExpression,
    ) -> String {
        use XeType::{Boolean, Number, Text, Unknown};
        let both = |ty: &XeType| left.ty == *ty && right.ty == *ty;
        let symbol = op.symbol();
        let logical = matches!(
            op,
            BinaryOperator::In | BinaryOperator::NotIn | BinaryOperator::And | BinaryOperator::Or
        );
        if both(&XeType::Int) && !logical {
            let l = self.expr(left);
            let r = self.expr(right);
            return match op {
                BinaryOperator::Add => format!("xe_int_add({l}, {r})"),
                BinaryOperator::Subtract => format!("xe_int_sub({l}, {r})"),
                BinaryOperator::Multiply => format!("xe_int_mul({l}, {r})"),
                BinaryOperator::FloorDivide => format!("xe_int_floor_div({l}, {r})"),
                BinaryOperator::Modulo => format!("xe_int_mod({l}, {r})"),
                BinaryOperator::Divide => format!("xe_div(XeNum::Int({l}), XeNum::Int({r}))"),
                BinaryOperator::Power => format!("xe_pow(XeNum::Int({l}), XeNum::Int({r}))"),
                BinaryOperator::ShiftLeft => format!("xe_int_shl({l}, {r})"),
                BinaryOperator::ShiftRight => format!("xe_int_shr({l}, {r})"),
                _ => format!("({l} {symbol} {r})"),
            };
        }
        match op {
            BinaryOperator::Add if both(&Text) => self.with_operands(
                &[(left, Text, Pass::Owned), (right, Text, Pass::RefOrStr)],
                |_, r| format!("xe_concat({}, &{})", r[0], r[1]),
            ),
            BinaryOperator::Add if !both(&Number) => {
                let code = self.with_operands(
                    &[(left, Unknown, Pass::Peek), (right, Unknown, Pass::Peek)],
                    |_, r| format!("xe_add(&{}, &{})", r[0], r[1]),
                );
                convert(&code, &Unknown, &expr.ty)
            }
            BinaryOperator::Multiply if !both(&Number) => {
                let code = self.with_operands(
                    &[(left, Unknown, Pass::Peek), (right, Unknown, Pass::Peek)],
                    |_, r| format!("xe_mul(&{}, &{})", r[0], r[1]),
                );
                convert(&code, &Unknown, &expr.ty)
            }
            BinaryOperator::Less
            | BinaryOperator::Greater
            | BinaryOperator::LessEqual
            | BinaryOperator::GreaterEqual
                if both(&Text) =>
            {
                self.with_operands(
                    &[(left, Text, Pass::Ref), (right, Text, Pass::Ref)],
                    |_, r| format!("({} {} {})", r[0], symbol, r[1]),
                )
            }
            BinaryOperator::Less
            | BinaryOperator::Greater
            | BinaryOperator::LessEqual
            | BinaryOperator::GreaterEqual
                if !both(&Number) =>
            {
                self.with_operands(
                    &[(left, Unknown, Pass::Peek), (right, Unknown, Pass::Peek)],
                    |_, r| format!("xe_compare(&{}, &{}, {:?})", r[0], r[1], symbol),
                )
            }
            BinaryOperator::Equal | BinaryOperator::NotEqual if !both(&Number) && !both(&Boolean) => {
                let negate = if op == BinaryOperator::NotEqual { "!" } else { "" };
                if both(&Text) {
                    self.with_operands(
                        &[(left, Text, Pass::RefOrStr), (right, Text, Pass::RefOrStr)],
                        |_, r| format!("({}({} == {}))", negate, r[0], r[1]),
                    )
                } else {
                    self.with_operands(
                        &[(left, Unknown, Pass::Peek), (right, Unknown, Pass::Peek)],
                        |_, r| format!("({}xe_eq(&{}, &{}))", negate, r[0], r[1]),
                    )
                }
            }
            BinaryOperator::In | BinaryOperator::NotIn => {
                let negate = if op == BinaryOperator::NotIn { "!" } else { "" };
                let short = short_list(left);
                self.with_operands(
                    &[(left, left.ty.clone(), Pass::Ref), (right, right.ty.clone(), Pass::Ref)],
                    |_, r| match short_items(short, &r[0]) {
                        Some(items) => format!("({negate}xe_in_list(&[{items}], &{}))", r[1]),
                        None => format!("({negate}xe_in(&{}, &{}))", r[0], r[1]),
                    },
                )
            }
            _ => {
                let l = self.expr(left);
                let r = self.expr(right);
                match op {
                    BinaryOperator::Add => format!("({l} + {r})"),
                    BinaryOperator::Subtract => format!("({l} - {r})"),
                    BinaryOperator::Multiply => format!("({l} * {r})"),
                    BinaryOperator::Divide => format!("xe_div({l}, {r})"),
                    BinaryOperator::FloorDivide => format!("xe_floor_div({l}, {r})"),
                    BinaryOperator::Modulo => format!("xe_mod({l}, {r})"),
                    BinaryOperator::Power => format!("xe_pow({l}, {r})"),
                    BinaryOperator::BitAnd => format!("xe_num_bitand({l}, {r})"),
                    BinaryOperator::BitOr => format!("xe_num_bitor({l}, {r})"),
                    BinaryOperator::BitXor => format!("xe_num_bitxor({l}, {r})"),
                    BinaryOperator::ShiftLeft => format!("xe_num_shl({l}, {r})"),
                    BinaryOperator::ShiftRight => format!("xe_num_shr({l}, {r})"),
                    BinaryOperator::Equal if both(&Number) => format!("xe_num_eq({l}, {r})"),
                    BinaryOperator::NotEqual if both(&Number) => format!("(!xe_num_eq({l}, {r}))"),
                    BinaryOperator::And => format!("({l} && {r})"),
                    BinaryOperator::Or => format!("({l} || {r})"),
                    _ => format!("({l} {symbol} {r})"),
                }
            }
        }
    }

    fn builtin_call(&mut self, builtin: Builtin, args: &[TypedExpression]) -> String {
        if builtin == Builtin::Length
            && let TypedExpressionKind::Wrap(inner) = &args[0].kind
                && inner.ty == XeType::Text {
                    return self.with_operands(&[(inner, XeType::Text, Pass::Ref)], |_, r| {
                        format!("xe_text_length(&{})", r[0])
                    });
                }
        self.use_module(builtin);
        let signature = builtin.signature();
        let generic = builtin.module().is_some();
        let by_reference = |i: usize| match builtin {
            _ if generic => signature.max_args.is_some() && !signature.param_type(i).is_scalar_copy(),
            Builtin::Print
            | Builtin::Min
            | Builtin::Max
            | Builtin::Zip
            | Builtin::Gcd
            | Builtin::Lcm
            | Builtin::Exit => false,
            Builtin::MinBy | Builtin::MaxBy => i + 1 == args.len(),
            Builtin::Append | Builtin::Insert | Builtin::Pop | Builtin::Enumerate => i == 0,
            Builtin::Range
            | Builtin::Abs
            | Builtin::Floor
            | Builtin::Ceil
            | Builtin::Sqrt
            | Builtin::Round
            | Builtin::Random
            | Builtin::Args => false,
            _ => true,
        };
        let operands: Vec<_> = args
            .iter()
            .enumerate()
            .map(|(i, arg)| {
                let pass = if by_reference(i) { Pass::Ref } else { Pass::Owned };
                (arg, arg.ty.clone(), pass)
            })
            .collect();
        let returns_text = builtin_result_type(builtin, &signature.return_type) == XeType::Text;
        let short = args.get(1).is_some_and(short_list);
        self.with_operands(&operands, |_, a| {
            let items = a.get(1).and_then(|code| short_items(short, code));
            let optional = |i: usize| match a.get(i) {
                Some(code) => format!("Some({code})"),
                None => "None".to_string(),
            };
            let name = builtin.name();
            let call = match builtin {
                Builtin::Print => format!("xe_builtin_print(vec![{}])", a.join(", ")),
                Builtin::Min | Builtin::Max | Builtin::Zip | Builtin::Gcd | Builtin::Lcm => {
                    format!("xe_builtin_{}(vec![{}])", name, a.join(", "))
                }
                Builtin::Items => format!("xe_builtin_items(&{})", a[0]),
                Builtin::Add if items.is_some() => format!("xe_add_list(&{}, &[{}])", a[0], items.unwrap_or("")),
                Builtin::Get if items.is_some() => {
                    let default = a.get(2).map_or("None".to_string(), |default| format!("Some(&{default})"));
                    format!("xe_get_list(&{}, &[{}], {default})", a[0], items.unwrap_or(""))
                }
                Builtin::Get => match a.get(2) {
                    Some(default) => format!("xe_builtin_get(&{}, &{}, Some(&{default}))", a[0], a[1]),
                    None => format!("xe_builtin_get(&{}, &{}, None)", a[0], a[1]),
                },
                Builtin::Sort if a.len() == 2 => format!("xe_builtin_sort_by(&{}, &{})", a[0], a[1]),
                Builtin::Sorted if a.len() == 2 => format!("xe_builtin_sorted_by(&{}, &{})", a[0], a[1]),
                Builtin::MinBy | Builtin::MaxBy => {
                    let (key, items) = a.split_last().expect("min/max with a key has a key");
                    format!("xe_builtin_{}(vec![{}], &{})", name, items.join(", "), key)
                }
                Builtin::ToList => match a.first() {
                    Some(items) => format!("xe_builtin_list(Some(&{items}))"),
                    None => "xe_builtin_list(None)".to_string(),
                },
                Builtin::IndexOf => format!("xe_builtin_index_of(&{}, &{})", a[0], a[1]),
                Builtin::Set => match a.first() {
                    Some(items) => format!("xe_builtin_set(Some(&{items}))"),
                    None => "xe_builtin_set(None)".to_string(),
                },
                Builtin::Enumerate => format!("xe_builtin_enumerate(&{}, {})", a[0], optional(1)),
                Builtin::Input => match a.first() {
                    Some(prompt) => format!("xe_builtin_input(&{prompt})"),
                    None => "xe_builtin_input(\"\")".to_string(),
                },
                Builtin::Length
                | Builtin::Type
                | Builtin::Keys
                | Builtin::Values
                | Builtin::Sum
                | Builtin::Sort
                | Builtin::Sorted
                | Builtin::HeapPop
                | Builtin::Reverse
                | Builtin::Copy
                | Builtin::Any
                | Builtin::All
                | Builtin::Upper
                | Builtin::Lower
                | Builtin::Trim
                | Builtin::ReadFile
                | Builtin::FileExists => format!("xe_builtin_{}(&{})", name, a[0]),
                Builtin::Error => format!("xe_builtin_error(&{}, {})", a[0], optional(1)),
                Builtin::ErrorIs => format!("xe_error_is(&{})", a[0]),
                Builtin::Rethrow => format!("xe_rethrow(&{})", a[0]),
                Builtin::Convert
                | Builtin::Remove
                | Builtin::HasKey
                | Builtin::Contains
                | Builtin::Join
                | Builtin::StartsWith
                | Builtin::EndsWith
                | Builtin::Find
                | Builtin::Add
                | Builtin::HeapPush
                | Builtin::Union
                | Builtin::Intersection
                | Builtin::Difference
                | Builtin::WriteFile
                | Builtin::AppendFile => format!("xe_builtin_{}(&{}, &{})", name, a[0], a[1]),
                Builtin::Replace => format!("xe_builtin_replace(&{}, &{}, &{})", a[0], a[1], a[2]),
                Builtin::Append => format!("xe_builtin_append(&{}, {})", a[0], a[1]),
                Builtin::Insert => format!("xe_builtin_insert(&{}, {}, {})", a[0], a[1], a[2]),
                Builtin::Pop => format!("xe_builtin_pop(&{}, {})", a[0], optional(1)),
                Builtin::Split => match a.get(1) {
                    Some(separator) => {
                        format!("xe_builtin_split(&{}, Some({}.as_str()))", a[0], separator)
                    }
                    None => format!("xe_builtin_split(&{}, None)", a[0]),
                },
                Builtin::Range => match a {
                    [stop] => format!("xe_builtin_range(XeNum::Int(0), {stop}, XeNum::Int(1))"),
                    [start, stop] => format!("xe_builtin_range({start}, {stop}, XeNum::Int(1))"),
                    [start, stop, step] => format!("xe_builtin_range({start}, {stop}, {step})"),
                    _ => unreachable!("range() takes 1 to 3 arguments"),
                },
                Builtin::Abs | Builtin::Floor | Builtin::Ceil | Builtin::Sqrt => {
                    format!("xe_builtin_{}({})", name, a[0])
                }
                Builtin::Round => format!("xe_builtin_round({}, {})", a[0], optional(1)),
                Builtin::Random | Builtin::Args => format!("xe_builtin_{name}()"),
                Builtin::Exit => format!("xe_builtin_exit({})", optional(0)),
                Builtin::Assert => match a.get(1) {
                    Some(message) => format!("xe_builtin_assert(&{}, Some(&{message}))", a[0]),
                    None => format!("xe_builtin_assert(&{}, None)", a[0]),
                },
                Builtin::AssertEqual => match a.get(2) {
                    Some(message) => format!("xe_builtin_assert_equal(&{}, &{}, Some(&{message}))", a[0], a[1]),
                    None => format!("xe_builtin_assert_equal(&{}, &{}, None)", a[0], a[1]),
                },
                _ if signature.max_args.is_none() => {
                    format!("xe_builtin_{}(vec![{}])", name, a.join(", "))
                }
                _ => {
                    let max = signature.max_args.unwrap_or(0);
                    let passed: Vec<String> = (0..max)
                        .map(|i| {
                            let code = a.get(i).map(|code| {
                                if signature.param_type(i).is_scalar_copy() {
                                    code.clone()
                                } else if signature.param_type(i) == XeType::Text {
                                    format!("{code}.as_str()")
                                } else {
                                    format!("&{code}")
                                }
                            });
                            match (code, i < signature.min_args) {
                                (Some(code), true) => code,
                                (Some(code), false) => format!("Some({code})"),
                                (None, _) => "None".to_string(),
                            }
                        })
                        .collect();
                    format!("xe_builtin_{}({})", name, passed.join(", "))
                }
            };
            if returns_text { format!("XeStr::from({call})") } else { call }
        })
    }

    fn use_module(&mut self, builtin: Builtin) {
        let Some(module) = builtin.module() else {
            return;
        };
        for module in module.needs().iter().chain([&module]) {
            if !self.std_modules.contains(module) {
                self.std_modules.push(*module);
            }
        }
    }

    #[allow(clippy::too_many_arguments)]
    fn closure(
        &mut self,
        name: &str,
        self_name: Option<&str>,
        params: &[String],
        defaults: &[TypedExpression],
        variadic: bool,
        captures: &[String],
        locals: &[(String, XeType)],
        cells: &[String],
        body: &[TypedStatement],
    ) -> String {
        let thunks: Vec<String> = defaults.iter().map(|default| self.expr_as(default, &XeType::Unknown)).collect();
        let default_values = thunks
            .iter()
            .enumerate()
            .map(|(index, thunk)| {
                let thunk = if self.uses_tasks { format!("__xe_t{index}.clone()") } else { thunk.clone() };
                format!(
                    "{{ let __xe_d = {thunk}; Rc::new(move || xe_call(&__xe_d, Vec::new())) as Rc<dyn Fn() -> XeValue> }}"
                )
            })
            .collect::<Vec<_>>()
            .join(", ");
        let outer_captures = captures
            .iter()
            .filter(|captured| Some(captured.as_str()) != self_name)
            .cloned()
            .collect::<Vec<_>>();
        let captured = self.captured_locals(params, &outer_captures);
        let (copies, mut header, mut scope) = self.capture_environment(params, &outer_captures);
        let saved_cells = std::mem::replace(&mut self.cells, cells.iter().cloned().collect());
        if let Some(own) = self_name
            && !params.iter().any(|param| param == own)
        {
            scope.insert(own.to_string(), self.local_for(own, &XeType::Unknown));
            let code = self.binding(own, &XeType::Unknown, "xe_self_function(&__xe_self)");
            header.push_str(&format!("{code} "));
        }
        for (i, param) in params.iter().enumerate() {
            scope.insert(param.clone(), self.local_for(param, &XeType::Unknown));
            let code = self.binding(param, &XeType::Unknown, &format!("__xe_args[{i}].clone()"));
            header.push_str(&format!("{code} "));
        }
        for (local, ty) in locals {
            header.push_str(&format!("{} ", self.declaration(local, ty)));
            scope.insert(local.clone(), self.local_for(local, ty));
        }

        let saved_scopes = std::mem::replace(&mut self.scopes, vec![scope]);
        let saved_return = std::mem::replace(&mut self.return_type, XeType::Unknown);
        let saved_try_depth = std::mem::replace(&mut self.try_depth, 0);
        let saved_loops = std::mem::take(&mut self.loop_try_depths);
        let saved_output = std::mem::take(&mut self.output);
        let saved_indent = std::mem::replace(&mut self.indent_level, 1);
        if self.debug {
            let mut names = outer_captures.clone();
            names.extend(params.iter().cloned());
            names.extend(locals.iter().map(|(name, _)| name.clone()));
            let code = self.debug_frame(name, &names);
            self.line(&code);
        }
        for statement in body {
            self.generate_statement(statement);
        }
        self.line("XeValue::None");
        let body_code = std::mem::replace(&mut self.output, saved_output);
        self.indent_level = saved_indent;
        self.loop_try_depths = saved_loops;
        self.try_depth = saved_try_depth;
        self.return_type = saved_return;
        self.scopes = saved_scopes;
        self.cells = saved_cells;

        let names = params
            .iter()
            .map(|param| format!("{param:?}"))
            .collect::<Vec<_>>()
            .join(", ");
        let function = format!(
            "xe_user_function({name:?}, vec![{names}], {}, __xe_defaults, Box::new(move |__xe_args: Vec<XeValue>| -> XeValue {{ {header}\n{body_code}}}))",
            params.len() - defaults.len(),
        );
        let function = if variadic { format!("xe_variadic({function})") } else { function };
        let defaults = format!("let __xe_defaults: Vec<Rc<dyn Fn() -> XeValue>> = vec![{default_values}]; ");
        let function = if self_name.is_some() {
            format!("{{ {copies}{defaults}xe_recursive_function(move |__xe_self: XeSelf| {function}) }}")
        } else {
            format!("{{ {copies}{defaults}{function} }}")
        };
        self.rebuildable(function, &captured, thunks)
    }

    fn captured_locals(&self, params: &[String], captures: &[String]) -> Vec<(String, Local)> {
        captures
            .iter()
            .filter(|name| !params.contains(name))
            .map(|name| {
                let local = self.local(name).unwrap_or(Local {
                    ty: XeType::Unknown,
                    cell: false,
                });
                (name.clone(), local)
            })
            .collect()
    }

    fn rebuildable(&mut self, function: String, captured: &[(String, Local)], thunks: Vec<String>) -> String {
        if !self.uses_tasks {
            return function;
        }
        let id = self.rebuilt_count;
        self.rebuilt_count += 1;
        let mut params = Vec::new();
        let mut arguments = Vec::new();
        let mut saved = Vec::new();
        let mut restored = Vec::new();
        for (index, thunk) in thunks.iter().enumerate() {
            params.push(format!("__xe_t{index}: XeValue"));
            arguments.push(thunk.clone());
            saved.push(format!("XeSaved::Value(__xe_t{index}.clone())"));
            restored.push("saved.value()".to_string());
        }
        for (name, Local { ty, cell }) in captured {
            let local = local_name(name);
            let rust_type = ty.to_rust_type();
            arguments.push(format!("{local}.clone()"));
            let back = convert("value", &XeType::Unknown, ty);
            if *cell {
                params.push(format!("{local}: XeCell<{rust_type}>"));
                let value = convert("value", ty, &XeType::Unknown);
                saved.push(format!(
                    "XeSaved::Variable(Rc::as_ptr(&{local}) as usize, {local}.borrow().clone().map(|value| {value}))"
                ));
                restored.push(format!("saved.variable(|value| {back})"));
            } else {
                params.push(format!("{local}: {rust_type}"));
                let value = convert(&format!("{local}.clone()"), ty, &XeType::Unknown);
                saved.push(format!("XeSaved::Value({value})"));
                restored.push(format!("{{ let value = saved.value(); {back} }}"));
            }
        }
        self.rebuilt.push_str(&format!(
            "\nfn xe_make_{id}({}) -> XeValue {{\n    let function = {function};\n    xe_with_origin(function, XeOrigin::Closure(xe_rebuild_{id}, Box::new(move || vec![{}])))\n}}\n\nfn xe_rebuild_{id}(saved: &mut XeRebuilder) -> XeValue {{\n    xe_make_{id}({})\n}}\n",
            params.join(", "),
            saved.join(", "),
            restored.join(", ")
        ));
        format!("xe_make_{id}({})", arguments.join(", "))
    }

    fn generate_task_globals(&mut self, globals: &[(String, XeType)]) {
        let mut save = String::new();
        let mut load = String::new();
        for (name, ty) in globals {
            let key = global_key(name);
            let read = if ty.is_scalar_copy() {
                format!("{key}.get()")
            } else {
                format!("{key}.with(|cell| cell.borrow().clone())")
            };
            save.push_str(&format!(
                "        {read}.map(|value| {}),\n",
                convert("value", ty, &XeType::Unknown)
            ));
            let write = if ty.is_scalar_copy() { "xe_gcset" } else { "xe_gset" };
            load.push_str(&format!(
                "    if let Some(value) = values.next().flatten() {{ {write}(&{key}, {}); }}\n",
                convert("value", &XeType::Unknown, ty)
            ));
        }
        self.emit(&format!("fn xe_task_globals() -> Vec<Option<XeValue>> {{\n    vec![\n{save}    ]\n}}\n\n"));
        self.emit(&format!(
            "fn xe_set_task_globals(values: Vec<Option<XeValue>>) {{\n    let mut values = values.into_iter();\n{load}    drop(values);\n}}\n\n"
        ));
    }

    fn local(&self, name: &str) -> Option<Local> {
        self.scopes.iter().rev().find_map(|scope| scope.get(name)).cloned()
    }

    fn local_for(&self, name: &str, ty: &XeType) -> Local {
        Local {
            ty: ty.clone(),
            cell: self.is_cell(name),
        }
    }

    fn scope_for(&self, variables: &[(String, XeType)]) -> HashMap<String, Local> {
        variables
            .iter()
            .map(|(name, ty)| (name.clone(), self.local_for(name, ty)))
            .collect()
    }

    fn binding(&self, name: &str, ty: &XeType, value: &str) -> String {
        if self.is_cell(name) {
            format!(
                "let {}: XeCell<{}> = xe_cell_of({});",
                local_name(name),
                ty.to_rust_type(),
                value
            )
        } else {
            format!("let mut {}: {} = {};", local_name(name), ty.to_rust_type(), value)
        }
    }

    fn declaration(&self, name: &str, ty: &XeType) -> String {
        if self.is_cell(name) {
            format!("let {}: XeCell<{}> = xe_cell();", local_name(name), ty.to_rust_type())
        } else {
            format!(
                "let mut {}: {} = {};",
                local_name(name),
                ty.to_rust_type(),
                default_value(ty)
            )
        }
    }

    fn is_cell(&self, name: &str) -> bool {
        self.debug || self.cells.contains(name)
    }

    fn debug_scope(&self, names: &[String]) -> String {
        let mut copies = String::new();
        let mut items = Vec::new();
        for name in names {
            let Some(local) = self.local(name).filter(|local| local.cell) else {
                continue;
            };
            let shown = display_name(name);
            if shown.contains("__xe") || !shown.starts_with(|c: char| c.is_alphabetic() || c == '_') {
                continue;
            }
            let variable = local_name(name);
            copies.push_str(&format!("let {variable} = {variable}.clone(); "));
            let value = convert("value", &local.ty, &XeType::Unknown);
            items.push(format!("({shown:?}, xe_debug_read(&{variable}, |value| {value}))"));
        }
        format!(
            "let __xe_scope = {{ {copies}xe_debug_scope(Rc::new(move || vec![{}])) }};",
            items.join(", ")
        )
    }

    fn debug_frame(&self, name: &str, names: &[String]) -> String {
        format!("let __xe_frame = xe_debug_enter({name:?}); {}", self.debug_scope(names))
    }

    fn debug_stop(&mut self, stmt: &TypedStatement) -> String {
        if !self.debug || self.quiet || self.current_location == 0 {
            return String::new();
        }
        if let TypedStatementKind::Assignment { name, .. } = &stmt.kind {
            if name == crate::compiler::MAIN_RAN {
                return String::new();
            }
            if let Some(file) = &stmt.span.source_name
                && self.local(name).is_none()
            {
                self.global_files.entry(name.clone()).or_insert_with(|| file.to_string());
            }
        }
        if !self.unpack_stack.is_empty() {
            return String::new();
        }
        let id = self.current_location;
        self.stops.resize(self.stops.len().max(id + 1), None);
        self.stops[id] = stmt.span.source_name.as_ref().map(|file| (PathBuf::from(file.to_string()), stmt.span.line));
        format!("xe_debug({id}); ")
    }

    fn generate_debug_support(&mut self, globals: &[(String, XeType)]) {
        self.std_modules.push(StdModule::Debug);
        let mut items = String::new();
        for (name, ty) in globals {
            let shown = display_name(name);
            if !shown.starts_with(|c: char| c.is_alphabetic() || c == '_') {
                continue;
            }
            let key = global_key(name);
            let read = if ty.is_scalar_copy() {
                format!("{key}.get()")
            } else {
                format!("{key}.with(|cell| xe_debug_peek(cell).clone())")
            };
            let file = self.global_files.get(name).cloned().unwrap_or_default();
            items.push_str(&format!(
                "        ({file:?}, {shown:?}, {read}.map(|value| {})),\n",
                convert("value", ty, &XeType::Unknown)
            ));
        }
        self.emit(&format!(
            "static XE_DEBUG_BREAKS: [std::sync::atomic::AtomicBool; {count}] = [const {{ std::sync::atomic::AtomicBool::new(false) }}; {count}];\n\n",
            count = self.locations.len()
        ));
        self.emit(&format!(
            "fn xe_debug_globals() -> Vec<(&'static str, &'static str, Option<XeValue>)> {{\n    vec![\n{items}    ]\n}}\n\n"
        ));
    }

    fn line(&mut self, s: &str) {
        for _ in 0..self.indent_level {
            self.output.push_str("    ");
        }
        self.output.push_str(s);
        self.output.push('\n');
    }

    fn emit(&mut self, s: &str) {
        self.output.push_str(s);
    }
}

fn reads_main_flag(condition: &TypedExpression) -> bool {
    match &condition.kind {
        TypedExpressionKind::Identifier(name) => name == crate::compiler::MAIN_RAN,
        TypedExpressionKind::UnaryOp { operand, .. } => reads_main_flag(operand),
        _ => false,
    }
}

fn short_list(expr: &TypedExpression) -> bool {
    matches!(&expr.kind, TypedExpressionKind::List(items) if (1..=8).contains(&items.len()))
}

fn short_items(short: bool, code: &str) -> Option<&str> {
    let code = code.strip_prefix('(').and_then(|code| code.strip_suffix(')')).unwrap_or(code);
    code.strip_prefix("xe_list(vec![")?.strip_suffix("])").filter(|_| short)
}

#[derive(Clone)]
struct Local {
    ty: XeType,
    cell: bool,
}

fn updated(op: BinaryOperator, read: &str, number: &str, any: &str) -> String {
    let symbol = op.symbol();
    let general = format!("let __xe_v = xe_binary({symbol:?}, __xe_old, __xe_v); {any}");
    let math = match op {
        BinaryOperator::Add | BinaryOperator::Subtract | BinaryOperator::Multiply => format!("__xe_a {symbol} __xe_b"),
        BinaryOperator::Divide => "xe_div(__xe_a, __xe_b)".to_string(),
        _ => return format!("let __xe_old = {read}; {general}"),
    };
    format!(
        "let __xe_old = {read}; if let (XeValue::Number(__xe_a), XeValue::Number(__xe_b)) = (&__xe_old, &__xe_v) {{ let (__xe_a, __xe_b) = (*__xe_a, *__xe_b); let __xe_n = {math}; {number} }} else {{ {general} }}"
    )
}

fn type_test(wanted: &CheckedType) -> String {
    let tests: Vec<String> = wanted
        .options
        .iter()
        .map(|option| match option {
            CheckedOption::Struct(name) => format!("xe_match_struct(v, {name:?})"),
            CheckedOption::Enum(_, variants) => {
                let variants: Vec<String> = variants
                    .iter()
                    .map(|variant| format!("xe_match_struct(v, {variant:?})"))
                    .collect();
                format!("({})", variants.join(" || "))
            }
            CheckedOption::Items(kind, items) => {
                let tests: Vec<String> = items.iter().map(item_test).collect();
                format!("matches!(v, XeValue::{}(_)) && {}.is_none()", kind_variant(*kind), misfit(*kind, &tests))
            }
            CheckedOption::Plain(plain) => match plain {
                PlainType::Any => "true".to_string(),
                PlainType::Int => "xe_is_whole(v)".to_string(),
                PlainType::Float | PlainType::Number => "matches!(v, XeValue::Number(_))".to_string(),
                PlainType::None => "matches!(v, XeValue::None)".to_string(),
                plain => format!("matches!(v, XeValue::{}(_))", kind_variant(*plain)),
            },
        })
        .collect();
    tests.join(" || ")
}

fn kind_variant(kind: PlainType) -> &'static str {
    match kind {
        PlainType::Text => "Text",
        PlainType::Boolean => "Boolean",
        PlainType::List => "List",
        PlainType::Map => "Map",
        PlainType::Set => "Set",
        PlainType::Function => "Function",
        _ => unreachable!("only kinds with one runtime variant"),
    }
}

fn item_test(item: &CheckedType) -> String {
    format!("|v: &XeValue| {}", type_test(item))
}

fn misfit(kind: PlainType, tests: &[String]) -> String {
    match kind {
        PlainType::Map => format!("xe_map_misfit(v, {})", tests.join(", ")),
        PlainType::Set => format!("xe_set_misfit(v, {})", tests.join(", ")),
        _ => format!("xe_list_misfit(v, {})", tests.join(", ")),
    }
}

fn type_check(place: &str, wanted: &CheckedType, what: &str) -> String {
    let outer = format!("if !({}) {{ xe_wrong_type({what:?}, {:?}, v) }}", type_test(&wanted.outer()), wanted.text);
    let items = match wanted.only_items() {
        Some((kind, items)) => {
            let tests: Vec<String> = items.iter().map(item_test).collect();
            let texts: Vec<String> = items.iter().map(|item| format!("{:?}", item.text)).collect();
            format!(
                " if let Some((__xe_part, __xe_which, __xe_bad)) = {} {{ xe_wrong_item({what:?}, &[{}], __xe_part, __xe_which, &__xe_bad) }}",
                misfit(kind, &tests),
                texts.join(", ")
            )
        }
        None if wanted.has_items() => {
            format!(" if !({}) {{ xe_wrong_type({what:?}, {:?}, v) }}", type_test(wanted), wanted.text)
        }
        None => String::new(),
    };
    format!("{{ let v: &XeValue = &{place}; {outer}{items} }}")
}

fn checked_value(code: &str, from: &XeType, wanted: &CheckedType, what: &str) -> String {
    let storage = wanted.storage();
    let text = &wanted.text;
    match storage {
        XeType::Int if from.is_number() => format!("xe_typed_whole({code}, {what:?})"),
        XeType::Int => format!("xe_typed_int(&{code}, {what:?})"),
        XeType::Number => format!("xe_typed_number(&{code}, {what:?}, {text:?})"),
        XeType::Text => format!("xe_typed_text(&{code}, {what:?})"),
        XeType::Boolean => format!("xe_typed_boolean(&{code}, {what:?})"),
        _ => format!(
            "{{ let __xe_typed = {}; {} {} }}",
            convert(code, from, &XeType::Unknown),
            type_check("__xe_typed", wanted, what),
            if wanted.stores_integers() { "xe_as_integer(__xe_typed)" } else { "__xe_typed" }
        ),
    }
}

fn field_checks(display: &str, fields: &[String], types: &FieldTypes) -> String {
    let arms: Vec<String> = fields
        .iter()
        .zip(types)
        .enumerate()
        .filter_map(|(index, (field, wanted))| {
            let wanted = wanted.as_ref().filter(|wanted| !wanted.has(PlainType::Any))?;
            let what = format!("field '{field}' of '{display}'");
            let check = type_check("*__xe_value", wanted, &what);
            Some(match wanted.stores_integers() {
                true => format!("{index} => {{ {check} *__xe_value = xe_as_integer(std::mem::replace(__xe_value, XeValue::None)); }}"),
                false => format!("{index} => {check}"),
            })
        })
        .collect();
    if arms.is_empty() {
        return "None".to_string();
    }
    format!(
        "Some(|__xe_index: usize, __xe_value: &mut XeValue| match __xe_index {{ {}, _ => {{}} }})",
        arms.join(", ")
    )
}

fn make_object(
    display: &str,
    id: &str,
    fields: &str,
    methods: &str,
    is_enum: bool,
    check: &str,
    values: &str,
) -> String {
    format!(
        "{{ static SHAPE: XeShape = XeShape {{ name: {display:?}, id: {id:?}, fields: &[{fields}], methods: {methods}, is_enum: {is_enum}, check: {check} }}; xe_make_object(&SHAPE, vec![{values}]) }}"
    )
}

fn field_read(object: &str, field: &str, position: Option<usize>) -> String {
    match position {
        Some(position) => format!("xe_get_field_at({object}, {field:?}, {position})"),
        None => format!("xe_get_field({object}, {field:?})"),
    }
}

#[derive(Clone, Copy)]
enum Pass {
    Owned,
    Ref,
    Peek,
    RefOrStr,
}

enum Borrow {
    Place(String),
    Global { key: String, name: String },
    Inside,
}

fn unwrapped(value: &TypedExpression) -> &TypedExpression {
    match &value.kind {
        TypedExpressionKind::Wrap(inner) => inner,
        _ => value,
    }
}

fn numeric_index(index: &TypedExpression) -> Option<&TypedExpression> {
    match &index.kind {
        _ if index.ty.is_number() => Some(index),
        TypedExpressionKind::Wrap(inner) if inner.ty.is_number() => Some(inner),
        _ => None,
    }
}

fn is_place(expr: &TypedExpression) -> bool {
    match &expr.kind {
        TypedExpressionKind::Index { object, index } => object.ty != XeType::Text && numeric_index(index).is_some(),
        TypedExpressionKind::FieldAccess { .. } => true,
        _ => false,
    }
}

fn has_dynamic_math(expr: &TypedExpression) -> bool {
    match &expr.kind {
        TypedExpressionKind::BinaryOp { left, right, .. } => {
            expr.ty == XeType::Unknown || has_dynamic_math(left) || has_dynamic_math(right)
        }
        TypedExpressionKind::Wrap(inner) | TypedExpressionKind::Unwrap(inner, _) => has_dynamic_math(inner),
        _ => false,
    }
}

fn only_reads(expr: &TypedExpression) -> bool {
    use TypedExpressionKind as K;
    match &expr.kind {
        K::Number(_) | K::String(_) | K::Boolean(_) | K::None | K::Identifier(_) => true,
        K::BinaryOp { left, right, .. } => only_reads(left) && only_reads(right),
        K::Index { object, index } => only_reads(object) && only_reads(index),
        K::UnaryOp { operand: inner, .. }
        | K::FieldAccess { object: inner, .. }
        | K::Truthy(inner)
        | K::Wrap(inner)
        | K::Unwrap(inner, _) => only_reads(inner),
        _ => false,
    }
}

fn has_user_calls(expr: &TypedExpression) -> bool {
    use TypedExpressionKind as K;
    match &expr.kind {
        K::FunctionCall { .. } | K::DynamicCall { .. } | K::MethodCall { .. } | K::DefaultArg { .. } => true,
        K::UnpackItem(_) => false,
        K::Conditional {
            condition,
            then_value,
            else_value,
        } => has_user_calls(condition) || has_user_calls(then_value) || has_user_calls(else_value),
        K::Comprehension { kind, clauses } => {
            let in_kind = match kind {
                TypedComprehensionKind::List(element) | TypedComprehensionKind::Set(element) => has_user_calls(element),
                TypedComprehensionKind::Map(key, value) => has_user_calls(key) || has_user_calls(value),
            };
            in_kind
                || clauses.iter().any(|clause| match clause {
                    TypedComprehensionClause::For { iterable, .. } => has_user_calls(iterable),
                    TypedComprehensionClause::If(condition) => has_user_calls(condition),
                })
        }
        K::Number(_)
        | K::String(_)
        | K::Boolean(_)
        | K::None
        | K::Identifier(_)
        | K::FunctionRef(_)
        | K::BuiltinRef(_)
        | K::Lambda { .. }
        | K::Closure { .. } => false,
        K::List(items) | K::Set(items) => items.iter().any(has_user_calls),
        K::Map(entries) => entries
            .iter()
            .any(|(key, value)| has_user_calls(key) || has_user_calls(value)),
        K::BinaryOp { left, right, .. } => has_user_calls(left) || has_user_calls(right),
        K::Bind { value, body, .. } => has_user_calls(value) || has_user_calls(body),
        K::BuiltinCall { builtin, args } => {
            matches!(
                builtin,
                Builtin::Sort | Builtin::Sorted | Builtin::Min | Builtin::Max | Builtin::MinBy | Builtin::MaxBy
            ) || args.iter().any(has_user_calls)
        }
        K::Index { object, index } => has_user_calls(object) || has_user_calls(index),
        K::Slice { object, start, end, step } => {
            has_user_calls(object)
                || [start, end, step].into_iter().any(|bound| bound.as_deref().is_some_and(has_user_calls))
        }
        K::UnaryOp { operand: inner, .. }
        | K::FieldAccess { object: inner, .. }
        | K::Truthy(inner)
        | K::Wrap(inner)
        | K::Unwrap(inner, _) => has_user_calls(inner),
        K::Check(check) => has_user_calls(&check.value),
    }
}

/// The Rust type a builtin's runtime function actually returns. `convert`, `min` and
/// `max` return dynamic values even when the analyzer knows a more precise type.
fn builtin_result_type(builtin: Builtin, declared: &XeType) -> XeType {
    match builtin {
        Builtin::Convert | Builtin::Min | Builtin::Max => XeType::Unknown,
        _ => declared.clone(),
    }
}

/// Converts Rust code producing a value of type `from` into code producing type `to`.
/// Conversions out of dynamic values are checked at runtime.
fn loop_value(name: &str, code: &str, from: &XeType, to: &XeType, check: Option<&CheckedType>) -> String {
    let what = format!("'{}'", display_name(name));
    match (from, to, check) {
        (XeType::Unknown, XeType::Int, _) => format!("xe_loop_int({code}, {what:?})"),
        (XeType::Unknown, _, Some(wanted)) => convert(&checked_value(code, from, wanted, &what), &wanted.storage(), to),
        _ => convert(code, from, to),
    }
}

fn convert(code: &str, from: &XeType, to: &XeType) -> String {
    if from == to {
        return code.to_string();
    }
    if *from == XeType::Void {
        return convert(&format!("{{ {code}; XeValue::None }}"), &XeType::Unknown, to);
    }
    if *to == XeType::Void {
        return format!("{{ let _ = {code}; }}");
    }
    match (from.is_dynamic(), to.is_dynamic()) {
        (true, true) => code.to_string(),
        (false, true) => format!("XeValue::from({code})"),
        (true, false) => match to {
            XeType::Number => format!("({code}).as_num()"),
            XeType::Int => format!("({code}).as_int()"),
            XeType::Boolean => format!("({code}).as_bool()"),
            XeType::Text => format!("({code}).as_string()"),
            _ => unreachable!("only scalars are native"),
        },
        (false, false) => match (from, to) {
            (XeType::Int, XeType::Number) => format!("XeNum::Int({code})"),
            (XeType::Number, XeType::Int) => format!("xe_num_to_int({code})"),
            _ => convert(&format!("XeValue::from({code})"), &XeType::Unknown, to),
        },
    }
}

/// A function returning the same function value every time, so `f == f` holds.
fn cached_function_value(name: &str, value: &str, uses_tasks: bool) -> String {
    let named = format!("xe_with_origin({value}, XeOrigin::Named({name}))");
    let value = if uses_tasks { &named } else { value };
    format!(
        "fn {name}() -> XeValue {{ thread_local! {{ static VALUE: XeValue = {value}; }} VALUE.with(|v| v.clone()) }}"
    )
}

fn default_value(ty: &XeType) -> &'static str {
    match ty {
        XeType::Number => "XeNum::Int(0)",
        XeType::Int => "0i64",
        XeType::Boolean => "false",
        XeType::Text => "XeStr::default()",
        XeType::Void => "()",
        _ => "XeValue::None",
    }
}

/// Locals get a prefix so they can never collide with Rust keywords or runtime names.
fn local_name(name: &str) -> String {
    format!("l_{name}")
}

fn global_key(name: &str) -> String {
    format!("XE_G_{name}")
}

fn function_value_name(name: &str) -> String {
    format!("xe_fnval_{name}")
}

fn default_function_name(name: &str, index: usize) -> String {
    format!("xe_default{index}_{name}")
}

fn builtin_value_name(builtin: Builtin) -> String {
    format!("xe_builtin_value_{}", builtin.name())
}

/// The user-facing name of a linked symbol such as `xe_m0_count`.
fn display_name(name: &str) -> String {
    crate::error::demangle(name)
}

fn promoted_globals(program: &TypedProgram) -> HashSet<String> {
    let mut used_elsewhere = HashSet::new();
    let mut top_level = Vec::new();
    for statement in &program.statements {
        match &statement.kind {
            TypedStatementKind::FunctionDef { defaults, body, .. } => {
                defaults.iter().for_each(|default| names_in_expression(default, &mut used_elsewhere));
                names_in_block(body, &mut used_elsewhere);
            }
            TypedStatementKind::StructDef { defaults, .. } => {
                defaults.iter().for_each(|default| names_in_expression(default, &mut used_elsewhere));
            }
            _ => top_level.push(statement),
        }
    }
    let mut flow = AssignmentFlow {
        candidates: program
            .globals
            .iter()
            .map(|(name, _)| name.clone())
            .filter(|name| !used_elsewhere.contains(name) && !program.cells.contains(name))
            .collect(),
        assigned: HashSet::new(),
        rejected: HashSet::new(),
    };
    for statement in top_level {
        flow.statement(statement);
    }
    let AssignmentFlow { mut candidates, rejected, .. } = flow;
    candidates.retain(|name| !rejected.contains(name));
    candidates
}

struct AssignmentFlow {
    candidates: HashSet<String>,
    assigned: HashSet<String>,
    rejected: HashSet<String>,
}

impl AssignmentFlow {
    fn block(&mut self, statements: &[TypedStatement]) {
        for statement in statements {
            self.statement(statement);
        }
    }

    fn branch(&mut self, statements: &[TypedStatement], shadowed: &[String]) -> HashSet<String> {
        let saved = self.assigned.clone();
        self.assigned.extend(shadowed.iter().cloned());
        self.block(statements);
        let result = std::mem::replace(&mut self.assigned, saved);
        result
            .into_iter()
            .filter(|name| !shadowed.contains(name) || self.assigned.contains(name))
            .collect()
    }

    fn statement(&mut self, statement: &TypedStatement) {
        match &statement.kind {
            TypedStatementKind::Assignment { name, value } => {
                self.expression(value);
                self.assigned.insert(name.clone());
            }
            TypedStatementKind::If {
                condition,
                then_block,
                else_block,
            } => {
                self.expression(condition);
                let then_assigned = self.branch(then_block, &[]);
                let else_assigned = match else_block {
                    Some(else_block) => self.branch(else_block, &[]),
                    None => self.assigned.clone(),
                };
                self.assigned = then_assigned.intersection(&else_assigned).cloned().collect();
            }
            TypedStatementKind::While { condition, body } => {
                self.expression(condition);
                self.branch(body, &[]);
                self.expression(condition);
            }
            TypedStatementKind::Repeat { count, body } => {
                self.expression(count);
                self.branch(body, &[]);
            }
            TypedStatementKind::For { variables, iterable, body, .. } => {
                self.expression(iterable);
                let shadowed: Vec<String> = variables.iter().map(|(name, _)| name.clone()).collect();
                self.branch(body, &shadowed);
            }
            TypedStatementKind::Unpack { value, assignments, .. } => {
                self.expression(value);
                self.block(assignments);
            }
            TypedStatementKind::IndexAssignment { object, index, value, .. } => {
                self.expression(object);
                self.expression(index);
                self.expression(value);
            }
            TypedStatementKind::FieldAssignment { object, value, .. } => {
                self.expression(object);
                self.expression(value);
            }
            TypedStatementKind::Try {
                body,
                catch_variable,
                handler,
                finally,
            } => {
                let body_assigned = self.branch(body, &[]);
                let completed = match handler {
                    Some(handler) => {
                        let mut handler_assigned = self.branch(handler, &[]);
                        if let Some(variable) = catch_variable {
                            self.rejected.insert(variable.clone());
                            handler_assigned.insert(variable.clone());
                        }
                        body_assigned.intersection(&handler_assigned).cloned().collect()
                    }
                    None => body_assigned,
                };
                let finally_assigned = match finally {
                    Some(finally) => self.branch(finally, &[]),
                    None => HashSet::new(),
                };
                self.assigned = completed.union(&finally_assigned).cloned().collect();
            }
            TypedStatementKind::Return { value } => {
                if let Some(value) = value {
                    self.expression(value);
                }
            }
            TypedStatementKind::Expression(expression) => self.expression(expression),
            TypedStatementKind::Match { subject, cases } => {
                self.expression(subject);
                for case in cases {
                    let saved = self.assigned.clone();
                    let mut reads = Vec::new();
                    pattern_expressions(&case.pattern, &mut reads);
                    for read in reads {
                        self.expression(read);
                    }
                    self.block(&case.captures);
                    if let Some(guard) = &case.guard {
                        self.expression(guard);
                    }
                    self.block(&case.body);
                    self.assigned = saved;
                }
            }
            TypedStatementKind::FunctionDef { .. }
            | TypedStatementKind::Rust { .. }
            | TypedStatementKind::RustBody(_)
            | TypedStatementKind::EnumDef { .. }
            | TypedStatementKind::StructDef { .. }
            | TypedStatementKind::Break
            | TypedStatementKind::Continue
            | TypedStatementKind::Checks(_)
            | TypedStatementKind::Nop => {}
        }
    }

    fn expression(&mut self, expression: &TypedExpression) {
        match &expression.kind {
            TypedExpressionKind::Identifier(name) => {
                if self.candidates.contains(name) && !self.assigned.contains(name) {
                    self.rejected.insert(name.clone());
                }
            }
            TypedExpressionKind::Lambda { .. } | TypedExpressionKind::Closure { .. } => {
                let mut names = HashSet::new();
                names_in_expression(expression, &mut names);
                self.rejected.extend(names);
            }
            TypedExpressionKind::Comprehension { kind, clauses } => {
                let saved = self.assigned.clone();
                for clause in clauses {
                    match clause {
                        TypedComprehensionClause::For { variables, iterable, .. } => {
                            self.expression(iterable);
                            self.assigned.extend(variables.iter().map(|(name, _)| name.clone()));
                        }
                        TypedComprehensionClause::If(condition) => self.expression(condition),
                    }
                }
                match kind {
                    TypedComprehensionKind::List(value) | TypedComprehensionKind::Set(value) => self.expression(value),
                    TypedComprehensionKind::Map(key, value) => {
                        self.expression(key);
                        self.expression(value);
                    }
                }
                self.assigned = saved;
            }
            _ => for_each_child(expression, &mut |child| self.expression(child)),
        }
    }
}

fn names_in_block(statements: &[TypedStatement], names: &mut HashSet<String>) {
    for statement in statements {
        match &statement.kind {
            TypedStatementKind::Assignment { name, value } => {
                names.insert(name.clone());
                names_in_expression(value, names);
            }
            TypedStatementKind::If {
                condition,
                then_block,
                else_block,
            } => {
                names_in_expression(condition, names);
                names_in_block(then_block, names);
                if let Some(else_block) = else_block {
                    names_in_block(else_block, names);
                }
            }
            TypedStatementKind::While { condition, body } => {
                names_in_expression(condition, names);
                names_in_block(body, names);
            }
            TypedStatementKind::Repeat { count, body } => {
                names_in_expression(count, names);
                names_in_block(body, names);
            }
            TypedStatementKind::For { variables, iterable, body, .. } => {
                names.extend(variables.iter().map(|(name, _)| name.clone()));
                names_in_expression(iterable, names);
                names_in_block(body, names);
            }
            TypedStatementKind::Unpack { value, assignments, .. } => {
                names_in_expression(value, names);
                names_in_block(assignments, names);
            }
            TypedStatementKind::IndexAssignment { object, index, value, .. } => {
                names_in_expression(object, names);
                names_in_expression(index, names);
                names_in_expression(value, names);
            }
            TypedStatementKind::FieldAssignment { object, value, .. } => {
                names_in_expression(object, names);
                names_in_expression(value, names);
            }
            TypedStatementKind::Try {
                body,
                catch_variable,
                handler,
                finally,
            } => {
                names.extend(catch_variable.iter().cloned());
                names_in_block(body, names);
                for block in handler.iter().chain(finally) {
                    names_in_block(block, names);
                }
            }
            TypedStatementKind::Return { value } => {
                if let Some(value) = value {
                    names_in_expression(value, names);
                }
            }
            TypedStatementKind::Expression(expression) => names_in_expression(expression, names),
            TypedStatementKind::Match { subject, cases } => {
                names_in_expression(subject, names);
                for case in cases {
                    let mut reads = Vec::new();
                    pattern_expressions(&case.pattern, &mut reads);
                    for read in reads {
                        names_in_expression(read, names);
                    }
                    names_in_block(&case.captures, names);
                    if let Some(guard) = &case.guard {
                        names_in_expression(guard, names);
                    }
                    names_in_block(&case.body, names);
                }
            }
            TypedStatementKind::FunctionDef { .. }
            | TypedStatementKind::Rust { .. }
            | TypedStatementKind::RustBody(_)
            | TypedStatementKind::EnumDef { .. }
            | TypedStatementKind::StructDef { .. }
            | TypedStatementKind::Break
            | TypedStatementKind::Continue
            | TypedStatementKind::Checks(_)
            | TypedStatementKind::Nop => {}
        }
    }
}

fn pattern_expressions<'a>(pattern: &'a TypedPattern, reads: &mut Vec<&'a TypedExpression>) {
    match pattern {
        TypedPattern::Wildcard | TypedPattern::Capture(_) => {}
        TypedPattern::Equal(expression) => reads.push(expression),
        TypedPattern::Fields { fields, .. } => {
            for (_, field) in fields {
                pattern_expressions(field, reads);
            }
        }
        TypedPattern::List { before, after, .. } => {
            for item in before.iter().chain(after) {
                pattern_expressions(item, reads);
            }
        }
        TypedPattern::Or(alternatives) => {
            for alternative in alternatives {
                pattern_expressions(alternative, reads);
            }
        }
    }
}

fn names_in_expression(expression: &TypedExpression, names: &mut HashSet<String>) {
    match &expression.kind {
        TypedExpressionKind::Closure { defaults, body, .. } => {
            for default in defaults {
                names_in_expression(default, names);
            }
            names_in_block(body, names);
        }
        TypedExpressionKind::Identifier(name) => {
            names.insert(name.clone());
        }
        TypedExpressionKind::Comprehension { kind, clauses } => {
            for clause in clauses {
                match clause {
                    TypedComprehensionClause::For { variables, iterable, .. } => {
                        names.extend(variables.iter().map(|(name, _)| name.clone()));
                        names_in_expression(iterable, names);
                    }
                    TypedComprehensionClause::If(condition) => names_in_expression(condition, names),
                }
            }
            match kind {
                TypedComprehensionKind::List(value) | TypedComprehensionKind::Set(value) => names_in_expression(value, names),
                TypedComprehensionKind::Map(key, value) => {
                    names_in_expression(key, names);
                    names_in_expression(value, names);
                }
            }
        }
        _ => for_each_child(expression, &mut |child| names_in_expression(child, names)),
    }
}

fn for_each_child(expression: &TypedExpression, visit: &mut dyn FnMut(&TypedExpression)) {
    use TypedExpressionKind as K;
    match &expression.kind {
        K::Number(_)
        | K::String(_)
        | K::Boolean(_)
        | K::None
        | K::Identifier(_)
        | K::FunctionRef(_)
        | K::BuiltinRef(_)
        | K::DefaultArg { .. }
        | K::UnpackItem(_) => {}
        K::List(items) | K::Set(items) => items.iter().for_each(&mut *visit),
        K::Map(entries) => {
            for (key, value) in entries {
                visit(key);
                visit(value);
            }
        }
        K::BinaryOp { left, right, .. } => {
            visit(left);
            visit(right);
        }
        K::UnaryOp { operand, .. } => visit(operand),
        K::Bind { value, body, .. } => {
            visit(value);
            visit(body);
        }
        K::FunctionCall { args, .. } | K::BuiltinCall { args, .. } => args.iter().for_each(&mut *visit),
        K::DynamicCall { callee, args, keywords } => {
            visit(callee);
            args.iter().for_each(&mut *visit);
            keywords.iter().for_each(|(_, value)| visit(value));
        }
        K::MethodCall {
            object,
            args,
            keywords,
            fallback,
            ..
        } => {
            visit(object);
            args.iter().for_each(&mut *visit);
            keywords.iter().for_each(|(_, value)| visit(value));
            if let Some(fallback) = fallback {
                visit(fallback);
            }
        }
        K::Lambda { body, .. } => visit(body),
        K::Closure { defaults, .. } => defaults.iter().for_each(&mut *visit),
        K::Index { object, index } => {
            visit(object);
            visit(index);
        }
        K::Slice { object, start, end, step } => {
            visit(object);
            for bound in [start, end, step].into_iter().flatten() {
                visit(bound);
            }
        }
        K::FieldAccess { object, .. } => visit(object),
        K::Conditional {
            condition,
            then_value,
            else_value,
        } => {
            visit(condition);
            visit(then_value);
            visit(else_value);
        }
        K::Comprehension { kind, clauses } => {
            for clause in clauses {
                match clause {
                    TypedComprehensionClause::For { iterable, .. } => visit(iterable),
                    TypedComprehensionClause::If(condition) => visit(condition),
                }
            }
            match kind {
                TypedComprehensionKind::List(value) | TypedComprehensionKind::Set(value) => visit(value),
                TypedComprehensionKind::Map(key, value) => {
                    visit(key);
                    visit(value);
                }
            }
        }
        K::Truthy(inner) | K::Wrap(inner) | K::Unwrap(inner, _) => visit(inner),
        K::Check(check) => visit(&check.value),
    }
}
