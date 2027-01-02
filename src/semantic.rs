use std::collections::{HashMap, HashSet};
use std::sync::Arc;

use crate::ast::*;
use crate::builtins::{Builtin, StdModule};
use crate::error::{Span, XeError, XeErrorKind, XeResult};

mod items;

use items::{LoopVariables, assigned_in};

/// Analyzes a linked program, then tries to give function parameters and return
/// values native types (see [`optimize`]). The result is always equivalent to the
/// conservative analysis; typing is only made more precise when that is provably safe.
pub fn analyze_program(program: &Program) -> XeResult<TypedProgram> {
    let mut analyzer = SemanticAnalyzer::new(Seeds::default());
    let base = analyzer.analyze(program)?;
    if let Some(error) = crate::optional::check_optional_values(program).into_iter().next() {
        return Err(error);
    }
    Ok(optimize(program, base, analyzer.report))
}

pub fn assigned_names(body: &[Statement]) -> HashSet<String> {
    items::assigned_in(body)
}

pub fn check_program(program: &Program) -> (Option<TypedProgram>, Vec<XeError>) {
    let mut analyzer = SemanticAnalyzer::new(Seeds::default());
    analyzer.recovered = Some(Vec::new());
    let typed = analyzer.analyze(program);
    let mut errors = analyzer.recovered.unwrap_or_default();
    errors.extend(crate::optional::check_optional_values(program));
    match typed {
        Ok(typed) => (Some(typed), errors),
        Err(error) => {
            errors.push(error);
            (None, errors)
        }
    }
}

fn recoverable(error: &XeError) -> bool {
    matches!(
        error.kind,
        XeErrorKind::UndefinedVariable(_)
            | XeErrorKind::UndefinedFunction(_)
            | XeErrorKind::WrongArgumentCount { .. }
            | XeErrorKind::TypeMismatch { .. }
            | XeErrorKind::InvalidOperation(_)
            | XeErrorKind::NotCallable(_)
    )
}

/// Type guesses for function parameters and return values.
#[derive(Clone, Default, PartialEq)]
struct Seeds {
    params: HashMap<String, Vec<XeType>>,
    returns: HashMap<String, XeType>,
    globals: HashMap<String, XeType>,
}

/// Facts recorded during one analysis, used to compute and verify seeds.
#[derive(Clone, Default)]
struct Report {
    /// Argument types at each direct call of a user function.
    call_sites: HashMap<String, Vec<Vec<XeType>>>,
    /// Functions used as values; their parameters must stay dynamic.
    function_values: HashSet<String>,
    returns: HashMap<String, XeType>,
    /// The return type a function would have if its dynamic return values were native.
    optimistic_returns: HashMap<String, XeType>,
    /// Declared type of every variable ("function::name", "::name" for globals).
    var_types: HashMap<String, XeType>,
    /// Variables that received a runtime-checked conversion from a dynamic value.
    checked_vars: HashSet<String>,
    /// The type of every value assigned to each module-level variable, and whether the
    /// assignment is inside a function.
    global_assigns: HashMap<String, Vec<(XeType, bool)>>,
}

/// Repeatedly re-analyzes the program with native parameter and return types inferred
/// from the previous round. A round is accepted only if every guess is confirmed:
/// call sites pass exactly the seeded types, functions return exactly the seeded types,
/// and no variable became native while also receiving runtime-checked dynamic values.
/// Otherwise the conservative analysis is used, so behavior never changes.
fn optimize(program: &Program, base: TypedProgram, base_report: Report) -> TypedProgram {
    let mut demoted = Demoted::default();
    let mut report = base_report.clone();
    let mut best = base;
    let mut tried: Vec<Seeds> = Vec::new();

    // Each round may reveal more (e.g. native parameters make a recursive function's
    // return type native), so keep refining while the guesses change.
    for _ in 0..12 {
        let seeds = seeds_from(&report, &demoted);
        if (seeds.params.is_empty() && seeds.returns.is_empty() && seeds.globals.is_empty())
            || tried.contains(&seeds)
        {
            break;
        }
        tried.push(seeds.clone());

        let mut analyzer = SemanticAnalyzer::new(seeds.clone());
        let Ok(typed) = analyzer.analyze(program) else {
            if seeds.globals.is_empty() {
                break;
            }
            demoted.globals.extend(seeds.globals.keys().cloned());
            continue;
        };
        let round = analyzer.report;

        let mut consistent = true;
        for (function, seeded) in &seeds.returns {
            let inferred = round.returns.get(function);
            if inferred == Some(seeded) {
                continue;
            }
            consistent = false;
            // A function seeded to return any number that only returned integers is not
            // wrong, just imprecise: the next round seeds `Int`.
            if *seeded == XeType::Number && inferred == Some(&XeType::Int) {
                continue;
            }
            demoted.fail_return(function, seeded);
        }
        for (function, params) in &seeds.params {
            for (i, seeded) in params.iter().enumerate() {
                if *seeded == XeType::Unknown {
                    continue;
                }
                let accepts = |site: &XeType| {
                    site == seeded || (*seeded == XeType::Number && *site == XeType::Int)
                };
                let mismatch = round
                    .call_sites
                    .get(function)
                    .is_some_and(|sites| sites.iter().any(|site| !site.get(i).is_some_and(accepts)));
                if mismatch {
                    demoted.fail_param(function, i, seeded);
                    consistent = false;
                }
            }
        }
        for (global, seeded) in &seeds.globals {
            let fits = |ty: &XeType| ty == seeded || (*seeded == XeType::Number && *ty == XeType::Int);
            let assigns_fit = round
                .global_assigns
                .get(global)
                .is_none_or(|assigns| assigns.iter().all(|(ty, _)| fits(ty)));
            if !assigns_fit || round.checked_vars.contains(&format!("::{global}")) {
                demoted.globals.insert(global.clone());
                consistent = false;
            }
        }
        for var in &round.checked_vars {
            if var.strip_prefix("::").is_some_and(|global| seeds.globals.contains_key(global)) {
                continue;
            }
            if round.var_types.get(var) != base_report.var_types.get(var) {
                let function = var.split("::").next().unwrap_or_default();
                if function.is_empty() {
                    return best;
                }
                // Back off the guesses about the function this variable lives in: first
                // only its integer guesses, then all of them.
                let params = seeds.params.get(function).cloned().unwrap_or_default();
                let seeded_int = params.contains(&XeType::Int)
                    || seeds.returns.get(function) == Some(&XeType::Int);
                for (i, seeded) in params.iter().enumerate() {
                    if !seeded_int || *seeded == XeType::Int {
                        demoted.fail_param(function, i, seeded);
                    }
                }
                let returned = seeds.returns.get(function).cloned().unwrap_or(XeType::Unknown);
                if !seeded_int || returned == XeType::Int {
                    demoted.fail_return(function, &returned);
                }
                consistent = false;
            }
        }

        if consistent {
            best = typed;
        }
        report = round;
    }

    best
}

/// Guesses that failed: an `Int` guess falls back to `Number`, any other guess to dynamic.
#[derive(Default)]
struct Demoted {
    int_params: HashSet<(String, usize)>,
    params: HashSet<(String, usize)>,
    int_returns: HashSet<String>,
    returns: HashSet<String>,
    globals: HashSet<String>,
}

impl Demoted {
    fn fail_param(&mut self, function: &str, index: usize, seeded: &XeType) {
        let key = (function.to_string(), index);
        if *seeded == XeType::Int {
            self.int_params.insert(key);
        } else {
            self.params.insert(key);
        }
    }

    fn fail_return(&mut self, function: &str, seeded: &XeType) {
        if *seeded == XeType::Int {
            self.int_returns.insert(function.to_string());
        } else {
            self.returns.insert(function.to_string());
        }
    }

    /// The native type to guess for a value of type `ty`, given past failures.
    fn allowed(&self, ty: &XeType, int_failed: bool, failed: bool) -> XeType {
        match ty {
            XeType::Int if !int_failed => XeType::Int,
            XeType::Int | XeType::Number if !failed => XeType::Number,
            ty if ty.is_scalar() && !failed => ty.clone(),
            _ => XeType::Unknown,
        }
    }
}

fn seeds_from(report: &Report, demoted: &Demoted) -> Seeds {
    let mut seeds = Seeds::default();

    for (function, sites) in &report.call_sites {
        if report.function_values.contains(function) {
            continue;
        }
        let Some(first) = sites.first() else {
            continue;
        };
        let params: Vec<XeType> = (0..first.len())
            .map(|i| {
                let types: Vec<&XeType> = sites.iter().filter_map(|site| site.get(i)).collect();
                let agreed = if types.iter().all(|ty| ty.is_number()) {
                    // Guess `Int` when any call passes an integer: the other calls may pass
                    // integers too once this guess makes their arguments `Int`.
                    if types.contains(&&XeType::Int) { XeType::Int } else { XeType::Number }
                } else if types.iter().all(|ty| *ty == &first[i]) {
                    first[i].clone()
                } else {
                    XeType::Unknown
                };
                let key = (function.clone(), i);
                demoted.allowed(&agreed, demoted.int_params.contains(&key), demoted.params.contains(&key))
            })
            .collect();
        if params.iter().any(|ty| *ty != XeType::Unknown) {
            seeds.params.insert(function.clone(), params);
        }
    }

    for (global, assigns) in &report.global_assigns {
        if demoted.globals.contains(global) {
            continue;
        }
        let top_level: Vec<&XeType> = assigns.iter().filter(|(_, inside)| !inside).map(|(ty, _)| ty).collect();
        let guess = match top_level.first() {
            None => continue,
            Some(_) if top_level.iter().all(|ty| ty.is_number()) => XeType::Number,
            Some(first) if matches!(first, XeType::Text | XeType::Boolean) && top_level.iter().all(|ty| ty == first) => {
                (*first).clone()
            }
            Some(_) => continue,
        };
        let conflicts = assigns.iter().any(|(ty, _)| {
            !ty.is_dynamic() && *ty != guess && !(guess == XeType::Number && ty.is_number())
        });
        if !conflicts {
            seeds.globals.insert(global.clone(), guess);
        }
    }

    for (function, inferred) in &report.returns {
        let int_failed = demoted.int_returns.contains(function);
        let failed = demoted.returns.contains(function);
        let guess = if inferred.is_scalar() {
            inferred.clone()
        } else if let Some(optimistic) = report.optimistic_returns.get(function) {
            optimistic.clone()
        } else {
            continue;
        };
        let guess = demoted.allowed(&guess, int_failed, failed);
        if guess != XeType::Unknown {
            seeds.returns.insert(function.clone(), guess);
        }
    }

    seeds
}

#[derive(Clone)]
struct SymbolInfo {
    ty: XeType,
    annotation: Option<Arc<CheckedType>>,
    item: Option<Arc<CheckedType>>,
    defined_at: Span,
    /// False for a module-level variable that is known to exist but whose first
    /// assignment (which fixes its type) has not been analyzed yet.
    declared: bool,
}

struct FunctionInfo {
    params: Vec<XeType>,
    param_names: Vec<String>,
    types: FieldTypes,
    defaults: Vec<TypedExpression>,
    return_type: XeType,
    returns: Option<Arc<CheckedType>>,
    is_struct: bool,
    variadic: Option<usize>,
}

impl FunctionInfo {
    fn describe(&self, name: &str, index: usize) -> String {
        parameter_label(&self.param_names[index], &crate::error::demangle(name), self.is_struct)
    }
}

enum ArgSource<'a> {
    Receiver,
    Expression(&'a Expression),
    Default,
}

#[derive(Clone, Copy, PartialEq)]
enum ScopeKind {
    /// Parameters and every variable assigned in a function body.
    FunctionLocals,
    /// A `for` loop variable.
    Loop,
    /// Lambda parameters.
    Lambda,
}

struct Scope {
    kind: ScopeKind,
    vars: HashMap<String, SymbolInfo>,
}

/// Return statements seen while analyzing the current function body.
#[derive(Default)]
struct ReturnInfo {
    value_types: Vec<XeType>,
    has_bare_return: bool,
}

struct FunctionState {
    name: String,
    display: String,
    returns: ReturnInfo,
    wanted: Option<Arc<CheckedType>>,
    locals: Vec<(String, XeType)>,
    /// Locals definitely assigned at the current point; `None` when unreachable.
    assigned: Option<HashSet<String>>,
    scope_base: usize,
    defined_once: HashSet<String>,
}

struct ClosureFrame {
    scope_index: usize,
    captures: Vec<String>,
    cells: HashSet<String>,
}

enum VarLocation {
    Local(usize),
    Global,
}

pub struct SemanticAnalyzer {
    globals: HashMap<String, SymbolInfo>,
    global_order: Vec<String>,
    scopes: Vec<Scope>,
    functions: HashMap<String, FunctionInfo>,
    structs: HashMap<String, Vec<String>>,
    struct_methods: HashMap<String, HashMap<String, String>>,
    enums: HashMap<String, EnumVariants>,
    type_names: HashMap<String, CheckedOption>,
    method_names: HashMap<String, Vec<String>>,
    loop_depth: usize,
    function: Option<FunctionState>,
    outer_functions: Vec<FunctionState>,
    closures: Vec<ClosureFrame>,
    unit_cells: HashSet<String>,
    closure_counter: usize,
    bind_counter: usize,
    seeds: Seeds,
    report: Report,
    recovered: Option<Vec<XeError>>,
    uses_tasks: bool,
}

impl SemanticAnalyzer {
    fn new(seeds: Seeds) -> Self {
        Self {
            globals: HashMap::new(),
            global_order: Vec::new(),
            scopes: Vec::new(),
            functions: HashMap::new(),
            structs: HashMap::new(),
            struct_methods: HashMap::new(),
            enums: HashMap::new(),
            type_names: HashMap::new(),
            method_names: HashMap::new(),
            loop_depth: 0,
            function: None,
            outer_functions: Vec::new(),
            closures: Vec::new(),
            unit_cells: HashSet::new(),
            closure_counter: 0,
            bind_counter: 0,
            seeds,
            report: Report::default(),
            recovered: None,
            uses_tasks: false,
        }
    }

    fn recover(&mut self, error: XeError, depth: (usize, usize, usize)) {
        self.scopes.truncate(depth.0);
        self.loop_depth = depth.1;
        self.closures.truncate(depth.2);
        let Some(recovered) = &mut self.recovered else {
            return;
        };
        let place = |e: &XeError| e.span.as_ref().map(|s| (s.line, s.column, s.source_name.clone()));
        if !recovered.iter().any(|seen| seen.message == error.message && place(seen) == place(&error)) {
            recovered.push(error);
        }
    }

    fn depth(&self) -> (usize, usize, usize) {
        (self.scopes.len(), self.loop_depth, self.closures.len())
    }

    fn placeholder(span: &Span) -> TypedExpression {
        TypedExpression {
            kind: TypedExpressionKind::None,
            ty: XeType::Unknown,
            span: span.clone(),
        }
    }

    fn analyze(&mut self, program: &Program) -> XeResult<TypedProgram> {
        for stmt in &program.statements {
            match &stmt.kind {
                StatementKind::StructDef { name, .. } => {
                    self.type_names.insert(name.clone(), CheckedOption::Struct(name.clone()));
                }
                StatementKind::EnumDef { name, variants, .. } => {
                    let symbols = variants.iter().map(|variant| variant_symbol(name, &variant.name)).collect();
                    self.type_names.insert(name.clone(), CheckedOption::Enum(name.clone(), symbols));
                }
                _ => {}
            }
        }
        // Pass 1: Collect function signatures, structs and module-level variables
        for stmt in &program.statements {
            match &stmt.kind {
                StatementKind::FunctionDef {
                    name,
                    params,
                    defaults,
                    body,
                    variadic,
                    types,
                } => {
                    self.check_new_definition(name, &stmt.span)?;
                    let variadic = variadic.then(|| params.len() - defaults.len());
                    self.register_function(name, params, types, body, None, variadic, &stmt.span)?;
                }
                StatementKind::StructDef {
                    name,
                    fields,
                    types,
                    methods,
                    ..
                } => {
                    self.check_new_definition(name, &stmt.span)?;
                    let mut member_names = fields.clone();
                    self.structs.insert(name.clone(), fields.clone());
                    let types = self.resolve_types(types)?;
                    self.functions.insert(name.clone(), FunctionInfo {
                        params: vec![XeType::Unknown; fields.len()],
                        param_names: fields.clone(),
                        types,
                        returns: None,
                        defaults: Vec::new(),
                        return_type: XeType::Struct(name.clone()),
                        is_struct: true,
                        variadic: None,
                    });
                    member_names.extend(self.register_methods(name, XeType::Struct(name.clone()), "struct", methods)?);
                    check_unique_names(&member_names, &stmt.span)?;
                }
                StatementKind::EnumDef {
                    name,
                    variants,
                    methods,
                } => {
                    self.check_new_definition(name, &stmt.span)?;
                    let variant_names: Vec<String> = variants.iter().map(|v| v.name.clone()).collect();
                    check_unique_names(&variant_names, &stmt.span)?;
                    let mut field_names: Vec<String> = Vec::new();
                    for variant in variants {
                        let Some(fields) = &variant.fields else {
                            continue;
                        };
                        check_unique_names(fields, &variant.span)?;
                        for field in fields {
                            if !field_names.contains(field) {
                                field_names.push(field.clone());
                            }
                        }
                        let types = self.resolve_types(&variant.types)?;
                        self.functions.insert(variant_symbol(name, &variant.name), FunctionInfo {
                            params: vec![XeType::Unknown; fields.len()],
                            param_names: fields.clone(),
                            types,
                            returns: None,
                            defaults: Vec::new(),
                            return_type: XeType::Enum(name.clone()),
                            is_struct: true,
                            variadic: None,
                        });
                    }
                    self.enums.insert(
                        name.clone(),
                        variants.iter().map(|v| (v.name.clone(), v.fields.clone())).collect(),
                    );
                    let method_names = self.register_methods(name, XeType::Enum(name.clone()), "enum value", methods)?;
                    check_unique_names(&method_names, &stmt.span)?;
                    for method in &method_names {
                        if field_names.contains(method) || variant_names.contains(method) {
                            return Err(XeError::new(
                                XeErrorKind::DuplicateParameter(method.clone()),
                                Some(stmt.span.clone()),
                            ));
                        }
                    }
                }
                _ => {
                    let mut targets = Vec::new();
                    collect_top_level_targets(stmt, &mut targets);
                    for name in targets {
                        self.declare_global_placeholder(&name, &stmt.span);
                    }
                    self.annotate_globals(stmt)?;
                }
            }
        }

        for stmt in &program.statements {
            match &stmt.kind {
                StatementKind::FunctionDef { name, defaults, .. } => {
                    self.analyze_defaults(name, defaults)?;
                }
                StatementKind::EnumDef { name, methods, .. } => {
                    for method in methods {
                        if let StatementKind::FunctionDef {
                            name: method_name,
                            defaults,
                            ..
                        } = &method.kind
                        {
                            self.analyze_defaults(&method_symbol(name, method_name), defaults)?;
                        }
                    }
                }
                StatementKind::StructDef {
                    name,
                    defaults,
                    methods,
                    ..
                } => {
                    self.analyze_defaults(name, defaults)?;
                    for method in methods {
                        if let StatementKind::FunctionDef {
                            name: method_name,
                            defaults,
                            ..
                        } = &method.kind
                        {
                            self.analyze_defaults(&method_symbol(name, method_name), defaults)?;
                        }
                    }
                }
                _ => {}
            }
        }

        // Pass 2: Full semantic analysis and IR production
        let mut typed_statements = Vec::new();
        for stmt in &program.statements {
            if let StatementKind::EnumDef {
                name,
                variants,
                methods,
            } = &stmt.kind
            {
                let (method_table, method_defs) = self.analyze_methods(name, methods)?;
                typed_statements.push(TypedStatement {
                    kind: TypedStatementKind::EnumDef {
                        name: name.clone(),
                        variants: variants.iter().map(|v| (v.name.clone(), v.fields.clone())).collect(),
                        types: variants
                            .iter()
                            .map(|v| {
                                self.functions
                                    .get(&variant_symbol(name, &v.name))
                                    .map_or_else(Vec::new, |info| info.types.clone())
                            })
                            .collect(),
                        methods: method_table,
                    },
                    span: stmt.span.clone(),
                });
                typed_statements.extend(method_defs);
                continue;
            }
            if let StatementKind::StructDef {
                name,
                fields,
                methods,
                ..
            } = &stmt.kind
            {
                let (method_table, method_defs) = self.analyze_methods(name, methods)?;
                typed_statements.push(TypedStatement {
                    kind: TypedStatementKind::StructDef {
                        name: name.clone(),
                        fields: fields.clone(),
                        types: self.functions[name].types.clone(),
                        defaults: self.functions[name].defaults.clone(),
                        methods: method_table,
                    },
                    span: stmt.span.clone(),
                });
                typed_statements.extend(method_defs);
                continue;
            }
            typed_statements.push(self.analyze_statement(stmt)?);
        }

        let globals = self
            .global_order
            .iter()
            .map(|name| {
                let info = &self.globals[name];
                let ty = if info.declared { info.ty.clone() } else { XeType::Unknown };
                (name.clone(), ty)
            })
            .collect();

        Ok(TypedProgram {
            statements: typed_statements,
            globals,
            cells: sorted(std::mem::take(&mut self.unit_cells)),
            uses_tasks: self.uses_tasks,
        })
    }

    #[allow(clippy::too_many_arguments)]
    fn register_function(
        &mut self,
        name: &str,
        params: &[String],
        types: &Signature,
        body: &[Statement],
        receiver: Option<XeType>,
        variadic: Option<usize>,
        span: &Span,
    ) -> XeResult<()> {
        let wanted = self.resolve_types(&types.params)?;
        let returns = self.resolve_type(&types.returns)?;
        let mut param_types = self
            .seeds
            .params
            .get(name)
            .cloned()
            .unwrap_or_else(|| vec![XeType::Unknown; params.len()]);
        for (ty, wanted) in param_types.iter_mut().zip(&wanted) {
            if let Some(wanted) = wanted {
                *ty = wanted.storage();
            }
        }
        if let Some(receiver) = receiver {
            param_types[0] = receiver;
        }
        let return_type = self
            .seeds
            .returns
            .get(name)
            .cloned()
            .unwrap_or(XeType::Unknown);
        let return_type = returns.as_ref().map_or(return_type, |wanted| wanted.storage());
        self.functions.insert(name.to_string(), FunctionInfo {
            params: param_types,
            param_names: params.to_vec(),
            types: wanted,
            returns,
            defaults: Vec::new(),
            return_type,
            is_struct: false,
            variadic,
        });

        let mut declared_globals = Vec::new();
        collect_global_names(body, &mut declared_globals);
        for global in declared_globals {
            self.declare_global_placeholder(&global, span);
        }
        Ok(())
    }

    fn analyze_defaults(&mut self, name: &str, defaults: &[Expression]) -> XeResult<()> {
        let mut typed = Vec::with_capacity(defaults.len());
        for (index, default) in defaults.iter().enumerate() {
            let value = self.analyze_expression(default)?;
            if let Some(info) = self.functions.get(name) {
                let index = info.params.len() - defaults.len() + index;
                if let Some(Some(wanted)) = info.types.get(index) {
                    self.fits(&value, wanted, &info.describe(name, index), &default.span)?;
                }
            }
            typed.push(if value.ty.is_scalar() {
                value
            } else {
                self.coerce_to_dynamic(value)
            });
        }
        if let Some(info) = self.functions.get_mut(name) {
            info.defaults = typed;
        }
        Ok(())
    }

    fn register_methods(
        &mut self,
        owner: &str,
        receiver: XeType,
        kind: &str,
        methods: &[Statement],
    ) -> XeResult<Vec<String>> {
        let mut table = HashMap::new();
        let mut names = Vec::new();
        for method in methods {
            let StatementKind::FunctionDef {
                name: method_name,
                params,
                defaults,
                body,
                variadic,
                types,
            } = &method.kind
            else {
                unreachable!("methods are function definitions");
            };
            if params.is_empty() || (*variadic && params.len() == 1) {
                return Err(XeError::new(
                    XeErrorKind::InvalidOperation(format!(
                        "method '{method_name}' must take the {kind} as its first parameter, like '{method_name}(self)'"
                    )),
                    Some(method.span.clone()),
                ));
            }
            names.push(method_name.clone());
            let symbol = method_symbol(owner, method_name);
                        let variadic = variadic.then(|| params.len() - defaults.len());
            self.register_function(&symbol, params, types, body, Some(receiver.clone()), variadic, &method.span)?;
            self.method_names
                .entry(method_name.clone())
                .or_default()
                .push(symbol.clone());
            table.insert(method_name.clone(), symbol);
        }
        self.struct_methods.insert(owner.to_string(), table);
        Ok(names)
    }

    fn analyze_methods(
        &mut self,
        owner: &str,
        methods: &[Statement],
    ) -> XeResult<AnalyzedMethods> {
        let mut method_table = Vec::new();
        let mut method_defs = Vec::new();
        for method in methods {
            let StatementKind::FunctionDef {
                name: method_name,
                params,
                body,
                ..
            } = &method.kind
            else {
                unreachable!("methods are function definitions");
            };
            let symbol = method_symbol(owner, method_name);
            let kind = self.analyze_function(&symbol, params, body, &method.span)?;
            method_table.push((method_name.clone(), symbol));
            method_defs.push(TypedStatement {
                kind,
                span: method.span.clone(),
            });
        }
        Ok((method_table, method_defs))
    }

    fn check_new_definition(&self, name: &str, span: &Span) -> XeResult<()> {
        if self.functions.contains_key(name) || self.structs.contains_key(name) || self.enums.contains_key(name) {
            return Err(XeError::new(
                XeErrorKind::DuplicateFunction(name.to_string()),
                Some(span.clone()),
            ));
        }
        Ok(())
    }

    fn analyze_statements(&mut self, statements: &[Statement]) -> XeResult<Vec<TypedStatement>> {
        statements.iter().map(|s| self.analyze_statement(s)).collect()
    }

    fn analyze_statement(&mut self, stmt: &Statement) -> XeResult<TypedStatement> {
        if self.recovered.is_none() {
            return self.analyze_statement_strict(stmt);
        }
        let depth = self.depth();
        match self.analyze_statement_strict(stmt) {
            Err(error)
                if !matches!(
                    stmt.kind,
                    StatementKind::FunctionDef { .. } | StatementKind::StructDef { .. } | StatementKind::EnumDef { .. }
                ) =>
            {
                self.recover(error, depth);
                Ok(TypedStatement {
                    kind: TypedStatementKind::Expression(Self::placeholder(&stmt.span)),
                    span: stmt.span.clone(),
                })
            }
            other => other,
        }
    }

    fn analyze_statement_strict(&mut self, stmt: &Statement) -> XeResult<TypedStatement> {
        let kind = match &stmt.kind {
            StatementKind::Import { .. }
            | StatementKind::FromImport { .. }
            | StatementKind::Pass
            | StatementKind::Nonlocal { .. } => {
                TypedStatementKind::Nop
            }
            StatementKind::Rust { code, line } => match &self.function {
                None => TypedStatementKind::Rust { code: code.clone(), line: *line },
                Some(function) => {
                    let function = self.rust_function(&function.name, code, *line, &stmt.span)?;
                    TypedStatementKind::RustBody(Arc::new(function))
                }
            },
            StatementKind::Test { .. } => unreachable!("test blocks are linked as functions"),
            StatementKind::Const { .. } => unreachable!("constants are linked as assignments"),
            StatementKind::Global { names } => {
                if self.function.is_none() {
                    return Err(XeError::new(
                        XeErrorKind::GlobalOutsideFunction,
                        Some(stmt.span.clone()),
                    ));
                }
                for name in names {
                    self.declare_global_placeholder(name, &stmt.span);
                }
                TypedStatementKind::Nop
            }
            StatementKind::Assignment { name, value, annotation } => {
                if annotation.is_some() {
                    self.check_annotated_variable(name, annotation)?;
                }
                let typed_value = self.analyze_expression(value)?;
                let typed_value = self.assign_variable(name, typed_value, &stmt.span)?;
                TypedStatementKind::Assignment {
                    name: name.clone(),
                    value: typed_value,
                }
            }
            StatementKind::If {
                condition,
                then_block,
                else_block,
            } => {
                let condition = self.analyze_condition(condition)?;
                let before = self.flow();
                let then_block = self.analyze_statements(then_block)?;
                let after_then = self.flow();
                self.set_flow(before);
                let else_block = match else_block {
                    Some(block) => Some(self.analyze_statements(block)?),
                    None => None,
                };
                let after_else = self.flow();
                self.set_flow(meet(after_then, after_else));

                TypedStatementKind::If {
                    condition,
                    then_block,
                    else_block,
                }
            }
            StatementKind::While { condition, body } => {
                let condition = self.analyze_condition(condition)?;
                let body = self.analyze_loop_body(body, &[], &[], &stmt.span)?;
                TypedStatementKind::While { condition, body }
            }
            StatementKind::Repeat { count, body } => {
                let count = self.analyze_expression(count)?;
                let count = self
                    .coerce(count, &XeType::Number)
                    .map_err(|got| type_mismatch("number", got, &stmt.span))?;
                let body = self.analyze_loop_body(body, &[], &[], &stmt.span)?;
                TypedStatementKind::Repeat { count, body }
            }
            StatementKind::For {
                variables,
                iterable,
                body,
            } => {
                let changed = assigned_in(body);
                let LoopVariables { iterable: typed_iter, variables, items, checks } =
                    self.loop_variables(variables, iterable, &changed, &stmt.span)?;
                for (name, ty) in &variables {
                    self.record_var_type(name, ty);
                }
                let body = self.analyze_loop_body(body, &variables, &items, &stmt.span)?;

                TypedStatementKind::For {
                    variables,
                    checks,
                    iterable: typed_iter,
                    body,
                }
            }
            StatementKind::FunctionDef {
                name,
                params,
                defaults,
                variadic,
                types,
                body,
            } => {
                if self.function.is_some() {
                    let closure = self.analyze_nested_function(name, params, types, defaults, *variadic, body, &stmt.span)?;
                    let value = self.assign_variable(name, closure, &stmt.span)?;
                    TypedStatementKind::Assignment {
                        name: name.clone(),
                        value,
                    }
                } else {
                    self.analyze_function(name, params, body, &stmt.span)?
                }
            }
            StatementKind::StructDef { .. } | StatementKind::EnumDef { .. } => {
                return Err(XeError::new(XeErrorKind::NestedDefinition, Some(stmt.span.clone())));
            }
            StatementKind::Match { subject, cases } => self.analyze_match(subject, cases)?,
            StatementKind::Unpack { targets, value } => {
                let typed_value = self.analyze_expression(value)?;
                let typed_value = self.coerce_to_dynamic(typed_value);
                self.unpack_into(targets, typed_value, &stmt.span)?
            }
            StatementKind::Return { value } => {
                if self.function.is_none() {
                    return Err(XeError::new(
                        XeErrorKind::ReturnOutsideFunction,
                        Some(stmt.span.clone()),
                    ));
                }
                let typed_value = match value {
                    Some(expr) => {
                        let value = self.analyze_expression(expr)?;
                        Some(self.check_returned(value, &expr.span)?)
                    }
                    None => {
                        if self.function.as_ref().is_some_and(|function| function.wanted.is_some()) {
                            let nothing = none_value(&stmt.span);
                            self.check_returned(nothing, &stmt.span)?;
                        }
                        None
                    }
                };
                if let Some(function) = &mut self.function {
                    match &typed_value {
                        Some(v) => function.returns.value_types.push(v.ty.clone()),
                        None => function.returns.has_bare_return = true,
                    }
                }
                self.set_flow(None);
                TypedStatementKind::Return { value: typed_value }
            }
            StatementKind::Break | StatementKind::Continue => {
                let is_break = matches!(stmt.kind, StatementKind::Break);
                if self.loop_depth == 0 {
                    let kind = if is_break {
                        XeErrorKind::BreakOutsideLoop
                    } else {
                        XeErrorKind::ContinueOutsideLoop
                    };
                    return Err(XeError::new(kind, Some(stmt.span.clone())));
                }
                self.set_flow(None);
                if is_break {
                    TypedStatementKind::Break
                } else {
                    TypedStatementKind::Continue
                }
            }
            StatementKind::Expression(expr) => {
                let typed = self.analyze_expression(expr)?;
                // The value of a statement is discarded, so a `none` wrapper is unnecessary.
                let typed = match typed.kind {
                    TypedExpressionKind::Wrap(inner) if inner.ty == XeType::Void => *inner,
                    kind => TypedExpression { kind, ..typed },
                };
                TypedStatementKind::Expression(typed)
            }
            StatementKind::IndexAssignment {
                object,
                index,
                value,
                op,
            } => {
                let typed_value = self.analyze_expression(value)?;
                self.index_assignment(object, index, typed_value, *op, &stmt.span)?
            }
            StatementKind::FieldAssignment {
                object,
                field,
                value,
                op,
            } => {
                let typed_value = self.analyze_expression(value)?;
                self.field_assignment(object, field, typed_value, *op, &stmt.span)?
            }
            StatementKind::Try {
                body,
                catch_variable,
                handler,
                finally,
            } => {
                let before = self.flow();
                let body = self.analyze_statements(body)?;
                let after_body = self.flow();
                let (handler, after_handler) = match handler {
                    Some(handler) => {
                        self.set_flow(before.clone());
                        if let Some(name) = catch_variable {
                            let message = TypedExpression {
                                kind: TypedExpressionKind::String(String::new()),
                                ty: XeType::Text,
                                span: stmt.span.clone(),
                            };
                            self.assign_variable(name, message, &stmt.span)?;
                        }
                        let handler = self.analyze_statements(handler)?;
                        (Some(handler), self.flow())
                    }
                    None => (None, None),
                };
                let completed = meet(after_body, after_handler);
                let finally = match finally {
                    Some(finally) => {
                        self.set_flow(before);
                        let finally = self.analyze_statements(finally)?;
                        let after_finally = self.flow();
                        self.set_flow(match (completed, after_finally) {
                            (Some(completed), Some(after_finally)) => {
                                Some(completed.union(&after_finally).cloned().collect())
                            }
                            _ => None,
                        });
                        Some(finally)
                    }
                    None => {
                        self.set_flow(completed);
                        None
                    }
                };
                TypedStatementKind::Try {
                    body,
                    catch_variable: catch_variable.clone(),
                    handler,
                    finally,
                }
            }
        };

        Ok(TypedStatement {
            kind,
            span: stmt.span.clone(),
        })
    }

    fn analyze_match(&mut self, subject: &Expression, cases: &[MatchCase]) -> XeResult<TypedStatementKind> {
        let subject = self.analyze_expression(subject)?;
        let subject = self.coerce_to_dynamic(subject);
        let before = self.flow();
        let mut after: Option<Option<HashSet<String>>> = None;
        let mut typed_cases = Vec::with_capacity(cases.len());
        for case in cases {
            self.set_flow(before.clone());
            let mut slots = Vec::new();
            let mut bound = Vec::new();
            let pattern = self.analyze_pattern(&case.pattern, &mut slots, &mut bound)?;
            let mut captures = Vec::with_capacity(slots.len());
            for (slot, name) in slots.iter().enumerate() {
                let item = TypedExpression {
                    kind: TypedExpressionKind::UnpackItem(slot),
                    ty: XeType::Unknown,
                    span: case.span.clone(),
                };
                let value = self.assign_variable(name, item, &case.span)?;
                captures.push(TypedStatement {
                    kind: TypedStatementKind::Assignment {
                        name: name.clone(),
                        value,
                    },
                    span: case.span.clone(),
                });
            }
            let guard = match &case.guard {
                Some(guard) => Some(self.analyze_condition(guard)?),
                None => None,
            };
            let body = self.analyze_statements(&case.body)?;
            let end = self.flow();
            after = Some(match after {
                None => end,
                Some(state) => meet(state, end),
            });
            typed_cases.push(TypedMatchCase {
                pattern,
                capture_count: slots.len(),
                captures,
                guard,
                body,
            });
        }
        let mut state = after.unwrap_or_else(|| before.clone());
        if !match_is_exhaustive(cases) {
            state = meet(state, before);
        }
        self.set_flow(state);
        Ok(TypedStatementKind::Match {
            subject,
            cases: typed_cases,
        })
    }

    fn analyze_pattern(
        &mut self,
        pattern: &Pattern,
        slots: &mut Vec<String>,
        bound: &mut Vec<String>,
    ) -> XeResult<TypedPattern> {
        let bind = |name: &str, slots: &mut Vec<String>, bound: &mut Vec<String>| -> XeResult<usize> {
            if bound.iter().any(|n| n == name) {
                return Err(XeError::new(
                    XeErrorKind::InvalidOperation(format!(
                        "'{name}' is bound more than once in this pattern"
                    )),
                    Some(pattern.span.clone()),
                ));
            }
            bound.push(name.to_string());
            Ok(match slots.iter().position(|n| n == name) {
                Some(slot) => slot,
                None => {
                    slots.push(name.to_string());
                    slots.len() - 1
                }
            })
        };
        Ok(match &pattern.kind {
            PatternKind::Wildcard => TypedPattern::Wildcard,
            PatternKind::Capture(name) => TypedPattern::Capture(bind(name, slots, bound)?),
            PatternKind::Literal(value) | PatternKind::Value(value) => {
                let typed = self.analyze_expression(value)?;
                TypedPattern::Equal(self.coerce_to_dynamic(typed))
            }
            PatternKind::Class {
                path,
                positional,
                keywords,
            } => {
                let (name, field_names) = self.pattern_class(path)?;
                let display = crate::error::demangle(&name);
                if positional.len() > field_names.len() {
                    return Err(XeError::new(
                        XeErrorKind::InvalidOperation(format!(
                            "'{display}' has {} fields, but the pattern matches {}",
                            field_names.len(),
                            positional.len()
                        )),
                        Some(pattern.span.clone()),
                    ));
                }
                let mut fields = Vec::new();
                for (index, sub) in positional.iter().enumerate() {
                    fields.push((index, self.analyze_pattern(sub, slots, bound)?));
                }
                for (field, sub) in keywords {
                    let Some(index) = field_names.iter().position(|f| f == field) else {
                        return Err(XeError::new(
                            XeErrorKind::InvalidOperation(format!("'{display}' has no field '{field}'")),
                            Some(sub.span.clone()),
                        ));
                    };
                    if index < positional.len() {
                        return Err(XeError::new(
                            XeErrorKind::InvalidOperation(format!(
                                "field '{field}' of '{display}' is matched more than once"
                            )),
                            Some(sub.span.clone()),
                        ));
                    }
                    fields.push((index, self.analyze_pattern(sub, slots, bound)?));
                }
                TypedPattern::Fields { name, fields }
            }
            PatternKind::List { before, rest, after } => {
                let mut typed_before = Vec::with_capacity(before.len());
                for sub in before {
                    typed_before.push(self.analyze_pattern(sub, slots, bound)?);
                }
                let typed_rest = match rest {
                    Some(Some(name)) => Some(Some(bind(name, slots, bound)?)),
                    Some(None) => Some(None),
                    None => None,
                };
                let mut typed_after = Vec::with_capacity(after.len());
                for sub in after {
                    typed_after.push(self.analyze_pattern(sub, slots, bound)?);
                }
                TypedPattern::List {
                    before: typed_before,
                    rest: typed_rest,
                    after: typed_after,
                }
            }
            PatternKind::Or(alternatives) => {
                let mut typed = Vec::with_capacity(alternatives.len());
                let mut expected: Option<Vec<String>> = None;
                let mut result_bound = bound.clone();
                for alternative in alternatives {
                    let mut alternative_bound = bound.clone();
                    typed.push(self.analyze_pattern(alternative, slots, &mut alternative_bound)?);
                    let mut names: Vec<String> = alternative_bound[bound.len()..].to_vec();
                    names.sort();
                    match &expected {
                        None => {
                            expected = Some(names);
                            result_bound = alternative_bound;
                        }
                        Some(first) if *first != names => {
                            return Err(XeError::new(
                                XeErrorKind::InvalidOperation(
                                    "each alternative of an or-pattern must bind the same names".to_string(),
                                ),
                                Some(alternative.span.clone()),
                            ));
                        }
                        Some(_) => {}
                    }
                }
                *bound = result_bound;
                TypedPattern::Or(typed)
            }
        })
    }

    fn pattern_class(&self, path: &Expression) -> XeResult<(String, Vec<String>)> {
        match &path.kind {
            ExpressionKind::Identifier(name) if self.find_variable(name).is_none() => {
                if let Some(fields) = self.structs.get(name) {
                    return Ok((name.clone(), fields.clone()));
                }
            }
            ExpressionKind::FieldAccess { object, field } => {
                if let ExpressionKind::Identifier(enum_name) = &object.kind
                    && let Some(variants) = self.enums.get(enum_name)
                {
                    let display = crate::error::demangle(enum_name);
                    return match variants.iter().find(|(name, _)| name == field) {
                        Some((_, Some(fields))) => Ok((variant_symbol(enum_name, field), fields.clone())),
                        Some((_, None)) => Err(XeError::new(
                            XeErrorKind::InvalidOperation(format!(
                                "variant '{display}.{field}' has no fields; use 'case {display}.{field}:'"
                            )),
                            Some(path.span.clone()),
                        )),
                        None => Err(XeError::new(
                            XeErrorKind::InvalidOperation(format!("enum '{display}' has no variant '{field}'")),
                            Some(path.span.clone()),
                        )),
                    };
                }
            }
            _ => {}
        }
        Err(XeError::new(
            XeErrorKind::InvalidOperation(
                "a pattern like 'Name(...)' needs a struct or an enum variant with fields".to_string(),
            ),
            Some(path.span.clone()),
        ))
    }

    fn enum_name(&self, expression: &Expression) -> Option<String> {
        match &expression.kind {
            ExpressionKind::Identifier(name)
                if self.enums.contains_key(name) && self.find_variable(name).is_none() =>
            {
                Some(name.clone())
            }
            _ => None,
        }
    }

    fn enum_variant(
        &self,
        enum_name: &str,
        variant: &str,
        span: &Span,
    ) -> XeResult<Option<Vec<String>>> {
        match self.enums[enum_name].iter().find(|(name, _)| name == variant) {
            Some((_, fields)) => Ok(fields.clone()),
            None => Err(XeError::new(
                XeErrorKind::InvalidOperation(format!(
                    "enum '{}' has no variant '{variant}'",
                    crate::error::demangle(enum_name)
                )),
                Some(span.clone()),
            )),
        }
    }

    fn index_assignment(
        &mut self,
        object: &Expression,
        index: &Expression,
        typed_value: TypedExpression,
        op: Option<BinaryOperator>,
        span: &Span,
    ) -> XeResult<TypedStatementKind> {
        let typed_object = items::place(self.analyze_expression(object)?);
        let typed_index = self.analyze_expression(index)?;
        match &typed_object.ty {
            XeType::List => {
                if !typed_index.ty.is_compatible(&XeType::Number) {
                    return Err(type_mismatch("number", typed_index.ty, &index.span));
                }
            }
            XeType::Map | XeType::Struct(_) | XeType::Unknown => {}
            ty => {
                return Err(XeError::new(
                    XeErrorKind::InvalidAssignmentTarget(format!(
                        "cannot assign to an element of a {ty} value"
                    )),
                    Some(span.clone()),
                ));
            }
        }
        self.item_assignment(typed_object, typed_index, typed_value, op, span)
    }

    fn field_assignment(
        &mut self,
        object: &Expression,
        field: &str,
        typed_value: TypedExpression,
        op: Option<BinaryOperator>,
        span: &Span,
    ) -> XeResult<TypedStatementKind> {
        let typed_object = items::place(self.analyze_expression(object)?);
        self.check_field_access(&typed_object, field, span, true)?;
        if op.is_none()
            && let XeType::Struct(name) = &typed_object.ty
            && let Some(info) = self.functions.get(name)
            && let Some(index) = info.param_names.iter().position(|known| known == field)
            && let Some(Some(wanted)) = info.types.get(index)
        {
            self.fits(&typed_value, wanted, &info.describe(name, index), span)?;
        }
        Ok(TypedStatementKind::FieldAssignment {
            object: typed_object,
            field: field.to_string(),
            value: Box::new(self.coerce_to_dynamic(typed_value)),
            op,
        })
    }

    fn loop_variables(
        &mut self,
        variables: &[String],
        iterable: &Expression,
        changed: &HashSet<String>,
        span: &Span,
    ) -> XeResult<LoopVariables> {
        check_unique_names(variables, span)?;
        let typed_iter = self.analyze_expression(iterable)?;
        let is_range = matches!(
            typed_iter.kind,
            TypedExpressionKind::BuiltinCall {
                builtin: Builtin::Range,
                ..
            }
        );
        let item_type = match &typed_iter.ty {
            _ if is_range => XeType::Number,
            XeType::Text | XeType::Struct(_) => XeType::Text,
            XeType::List | XeType::Map | XeType::Unknown => XeType::Unknown,
            other => {
                return Err(XeError::new(
                    XeErrorKind::TypeMismatch {
                        expected: "list, text, or map".to_string(),
                        got: other.name(),
                    },
                    Some(iterable.span.clone()),
                ));
            }
        };
        if variables.len() > 1 && item_type != XeType::Unknown {
            return Err(XeError::new(
                XeErrorKind::InvalidOperation(format!(
                    "cannot unpack the items of a {} into {} variables",
                    if is_range { "range".to_string() } else { typed_iter.ty.name() },
                    variables.len()
                )),
                Some(iterable.span.clone()),
            ));
        }
        let items = match item_type {
            XeType::Unknown => self.loop_items(&typed_iter, variables.len()),
            _ => vec![None; variables.len()],
        };
        let checks = items::loop_checks(&items);
        let items: Vec<Option<CheckedType>> = items
            .into_iter()
            .zip(variables)
            .map(|(item, name)| item.filter(|_| !changed.contains(name)))
            .collect();
        let typed_variables = variables
            .iter()
            .zip(&items)
            .map(|(name, item)| (name.clone(), item.as_ref().map_or(item_type.clone(), CheckedType::storage)))
            .collect();
        Ok(LoopVariables { iterable: typed_iter, variables: typed_variables, items, checks })
    }

    fn variable_scope(variables: &[(String, XeType)], items: &[Option<CheckedType>], span: &Span) -> Scope {
        Scope {
            kind: ScopeKind::Loop,
            vars: variables
                .iter()
                .zip(items)
                .map(|((name, ty), item)| {
                    (name.clone(), SymbolInfo {
                        ty: ty.clone(),
                        annotation: None,
                        item: item.clone().map(Arc::new),
                        defined_at: span.clone(),
                        declared: true,
                    })
                })
                .collect(),
        }
    }

    /// Analyzes a loop body. Assignments inside it are not definite after the loop,
    /// since the body may run zero times.
    fn analyze_loop_body(
        &mut self,
        body: &[Statement],
        variables: &[(String, XeType)],
        items: &[Option<CheckedType>],
        span: &Span,
    ) -> XeResult<Vec<TypedStatement>> {
        let before = self.flow();
        self.loop_depth += 1;
        let has_variables = !variables.is_empty();
        if has_variables {
            self.scopes.push(Self::variable_scope(variables, items, span));
        }
        let typed = self.analyze_statements(body);
        if has_variables {
            self.scopes.pop();
        }
        self.loop_depth -= 1;
        self.set_flow(before);
        typed
    }

    fn analyze_function(
        &mut self,
        name: &str,
        params: &[String],
        body: &[Statement],
        span: &Span,
    ) -> XeResult<TypedStatementKind> {
        check_unique_names(params, span)?;
        let param_types = self.functions[name].params.clone();

        let types = self.functions[name].types.clone();
        let wanted = self.functions[name].returns.clone();
        let mut vars = self.local_placeholders(params, body, span)?;
        for ((param, ty), annotation) in params.iter().zip(&param_types).zip(&types) {
            vars.insert(param.clone(), SymbolInfo {
                ty: ty.clone(),
                annotation: annotation.clone(),
                item: None,
                defined_at: span.clone(),
                declared: true,
            });
            self.report
                .var_types
                .insert(format!("{name}::{param}"), ty.clone());
        }

        let saved_scopes = std::mem::replace(
            &mut self.scopes,
            vec![Scope {
                kind: ScopeKind::FunctionLocals,
                vars,
            }],
        );
        let saved_loop_depth = std::mem::replace(&mut self.loop_depth, 0);
        let saved_closures = std::mem::take(&mut self.closures);
        let saved_cells = std::mem::take(&mut self.unit_cells);
        let saved_function = self.function.replace(FunctionState {
            name: name.to_string(),
            display: crate::error::demangle(name),
            returns: ReturnInfo::default(),
            wanted: wanted.clone(),
            locals: Vec::new(),
            assigned: Some(params.iter().cloned().collect()),
            scope_base: 0,
            defined_once: functions_defined_once(body),
        });

        let typed_body = self.analyze_statements(body);

        let state = self.function.take().expect("function state is set");
        self.function = saved_function;
        let cells = sorted(std::mem::replace(&mut self.unit_cells, saved_cells));
        self.closures = saved_closures;
        self.loop_depth = saved_loop_depth;
        self.scopes = saved_scopes;
        let mut typed_body = typed_body?;

        let always_returns = block_always_returns(body);
        let mut return_type = infer_return_type(&state.returns, always_returns);
        if let Some(wanted) = &wanted {
            if !wanted.accepts_none() && !always_returns {
                typed_body.push(missing_return(wanted, &state.display, body, span));
            }
            if wanted.options != [CheckedOption::Plain(PlainType::None)] {
                return_type = wanted.storage();
            }
        }
        let mut checks = parameter_checks(params, &param_types, &types, &state.display, span);
        checks.retain(|check| !check.wanted.has_items());
        if !checks.is_empty() {
            typed_body.insert(0, TypedStatement {
                kind: TypedStatementKind::Checks(checks),
                span: span.clone(),
            });
        }
        if wanted.is_none()
            && let Some(optimistic) = optimistic_return_type(&state.returns, always_returns)
        {
            self.report
                .optimistic_returns
                .insert(name.to_string(), optimistic);
        }
        self.report.returns.insert(name.to_string(), return_type.clone());
        if let Some(info) = self.functions.get_mut(name) {
            info.return_type = return_type.clone();
        }

        Ok(TypedStatementKind::FunctionDef {
            name: name.to_string(),
            params: params.iter().cloned().zip(param_types).collect(),
            types,
            returns: wanted,
            defaults: self.functions[name].defaults.clone(),
            variadic: self.functions[name].variadic.is_some(),
            locals: state.locals,
            cells,
            body: typed_body,
            return_type,
        })
    }

    fn rust_function(&self, name: &str, code: &Arc<str>, line: usize, span: &Span) -> XeResult<RustFunction> {
        let info = &self.functions[name];
        let rust_type = |wanted: &Option<Arc<CheckedType>>, missing: &str| match wanted {
            Some(wanted) => crate::foreign::rust_type(wanted)
                .map_err(|message| XeError::new(XeErrorKind::InvalidOperation(message), Some(span.clone()))),
            None => Ok(missing.to_string()),
        };
        let mut params = Vec::with_capacity(info.types.len());
        for (param, wanted) in info.param_names.iter().zip(&info.types) {
            params.push((param.clone(), rust_type(wanted, "Value")?));
        }
        Ok(RustFunction {
            name: crate::foreign::own_name(name).to_string(),
            params,
            checked: info.returns.clone().filter(|wanted| !wanted.has(PlainType::Any)),
            returns: rust_type(&info.returns, "()")?,
            code: code.clone(),
            line,
        })
    }

    fn local_placeholders(
        &mut self,
        params: &[String],
        body: &[Statement],
        span: &Span,
    ) -> XeResult<HashMap<String, SymbolInfo>> {
        let mut annotations = HashMap::new();
        let mut written = Vec::new();
        collect_annotations(body, &mut written);
        for (name, annotation) in written {
            if !annotations.contains_key(name) {
                annotations.insert(name.clone(), self.resolve_type(annotation)?);
            }
        }
        let mut nonlocals = Vec::new();
        let mut names = Vec::new();
        collect_local_names(body, &mut names, &mut nonlocals);
        let placeholders = names
            .into_iter()
            .filter(|name| !params.contains(name) && !nonlocals.contains(name) && !self.globals.contains_key(name))
            .map(|name| {
                let annotation = annotations.get(&name).cloned().flatten();
                (name, SymbolInfo {
                    ty: XeType::Unknown,
                    annotation,
                    item: None,
                    defined_at: span.clone(),
                    declared: false,
                })
            })
            .collect();
        Ok(placeholders)
    }

    fn unpack_into(
        &mut self,
        targets: &[Expression],
        value: TypedExpression,
        span: &Span,
    ) -> XeResult<TypedStatementKind> {
        let mut assignments = Vec::with_capacity(targets.len());
        for (i, target) in targets.iter().enumerate() {
            let item = TypedExpression {
                kind: TypedExpressionKind::UnpackItem(i),
                ty: XeType::Unknown,
                span: target.span.clone(),
            };
            let kind = match &target.kind {
                ExpressionKind::Identifier(name) => TypedStatementKind::Assignment {
                    name: name.clone(),
                    value: self.assign_variable(name, item, span)?,
                },
                ExpressionKind::Index { object, index } => self.index_assignment(object, index, item, None, span)?,
                ExpressionKind::FieldAccess { object, field } => {
                    self.field_assignment(object, field, item, None, span)?
                }
                ExpressionKind::List(inner) if !inner.is_empty() => self.unpack_into(inner, item, span)?,
                _ => {
                    return Err(XeError::new(
                        XeErrorKind::ExpectedToken("valid assignment target".to_string()),
                        Some(target.span.clone()),
                    ));
                }
            };
            assignments.push(TypedStatement {
                kind,
                span: span.clone(),
            });
        }
        Ok(TypedStatementKind::Unpack {
            value,
            count: targets.len(),
            assignments,
        })
    }

    #[allow(clippy::too_many_arguments)]
    fn analyze_nested_function(
        &mut self,
        name: &str,
        params: &[String],
        types: &Signature,
        defaults: &[Expression],
        variadic: bool,
        body: &[Statement],
        span: &Span,
    ) -> XeResult<TypedExpression> {
        check_unique_names(params, span)?;
        let param_types = self.resolve_types(&types.params)?;
        let wanted = self.resolve_type(&types.returns)?;
        let mut typed_defaults = Vec::with_capacity(defaults.len());
        for default in defaults {
            let thunk = Expression {
                kind: ExpressionKind::Lambda {
                    params: Vec::new(),
                    body: Box::new(default.clone()),
                },
                span: default.span.clone(),
            };
            let typed = self.analyze_expression(&thunk)?;
            let index = params.len() - defaults.len() + typed_defaults.len();
            if let (Some(wanted), TypedExpressionKind::Lambda { body, .. }) = (&param_types[index], &typed.kind) {
                let value = match &body.kind {
                    TypedExpressionKind::Wrap(value) => value,
                    _ => body,
                };
                let outer = self.function.as_ref().map_or("", |outer| outer.display.as_str());
                self.fits(value, wanted, &parameter_label(&params[index], &format!("{outer}.{name}"), false), &default.span)?;
            }
            typed_defaults.push(typed);
        }

        let outer = self.function.take().expect("nested functions are inside functions");
        self.closure_counter += 1;
        let state_name = format!("{}.{}#{}", outer.name, name, self.closure_counter);
        let display = format!("{}.{}", outer.display, name);
        self.outer_functions.push(outer);

        let scope_index = self.scopes.len();
        let mut vars = match self.local_placeholders(params, body, span) {
            Ok(vars) => vars,
            Err(error) => {
                self.function = self.outer_functions.pop();
                return Err(error);
            }
        };
        for (param, annotation) in params.iter().zip(&param_types) {
            vars.insert(param.clone(), SymbolInfo {
                ty: XeType::Unknown,
                annotation: annotation.clone(),
                item: None,
                defined_at: span.clone(),
                declared: true,
            });
        }
        self.scopes.push(Scope {
            kind: ScopeKind::FunctionLocals,
            vars,
        });
        self.closures.push(ClosureFrame {
            scope_index,
            captures: Vec::new(),
            cells: HashSet::new(),
        });
        let saved_loop_depth = std::mem::replace(&mut self.loop_depth, 0);
        self.function = Some(FunctionState {
            name: state_name,
            display: display.clone(),
            returns: ReturnInfo::default(),
            wanted: wanted.clone(),
            locals: Vec::new(),
            assigned: Some(params.iter().cloned().collect()),
            scope_base: scope_index,
            defined_once: functions_defined_once(body),
        });

        let typed_body = self.analyze_statements(body);

        let state = self.function.take().expect("function state is set");
        self.function = self.outer_functions.pop();
        let frame = self.closures.pop().expect("pushed above");
        self.scopes.truncate(scope_index);
        self.loop_depth = saved_loop_depth;
        let mut typed_body = typed_body?;
        if let Some(wanted) = &wanted
            && !wanted.accepts_none()
            && !block_always_returns(body)
        {
            typed_body.push(missing_return(wanted, &display, body, span));
        }
        let storage = vec![XeType::Unknown; params.len()];
        let checks = parameter_checks(params, &storage, &param_types, &display, span);
        if !checks.is_empty() {
            typed_body.insert(0, TypedStatement {
                kind: TypedStatementKind::Checks(checks),
                span: span.clone(),
            });
        }
        let refers_to_itself = frame.captures.iter().any(|captured| captured == name)
            && self.function.as_ref().is_some_and(|outer| outer.defined_once.contains(name));

        Ok(TypedExpression {
            kind: TypedExpressionKind::Closure {
                name: display,
                self_name: refers_to_itself.then(|| name.to_string()),
                params: params.to_vec(),
                defaults: typed_defaults,
                variadic,
                captures: frame.captures,
                locals: state.locals,
                cells: sorted(frame.cells),
                body: typed_body,
            },
            ty: XeType::Function,
            span: span.clone(),
        })
    }

    fn analyze_condition(&mut self, condition: &Expression) -> XeResult<TypedExpression> {
        let typed = self.analyze_expression(condition)?;
        Ok(self.truthy(typed))
    }

    /// Any value can be used as a condition; non-booleans use their truthiness.
    fn truthy(&self, typed: TypedExpression) -> TypedExpression {
        if typed.ty == XeType::Boolean {
            return typed;
        }
        TypedExpression {
            ty: XeType::Boolean,
            span: typed.span.clone(),
            kind: TypedExpressionKind::Truthy(Box::new(typed)),
        }
    }

    // --- Definite assignment of function locals ---

    fn flow(&self) -> Option<HashSet<String>> {
        self.function.as_ref().and_then(|f| f.assigned.clone())
    }

    fn set_flow(&mut self, state: Option<HashSet<String>>) {
        if let Some(function) = &mut self.function {
            function.assigned = state;
        }
    }

    fn mark_assigned(&mut self, name: &str) {
        if let Some(function) = &mut self.function
            && let Some(assigned) = &mut function.assigned {
                assigned.insert(name.to_string());
            }
    }

    fn is_definitely_assigned(&self, name: &str) -> bool {
        match &self.function {
            Some(function) => match &function.assigned {
                Some(assigned) => assigned.contains(name),
                None => true, // unreachable code
            },
            None => true,
        }
    }

    // --- Variables ---

    fn var_key(&self, name: &str) -> String {
        match &self.function {
            Some(function) => format!("{}::{}", function.name, name),
            None => format!("::{name}"),
        }
    }

    fn owner_index(&self, index: usize) -> Option<usize> {
        if self.function.as_ref().is_some_and(|f| f.scope_base <= index) {
            return Some(self.outer_functions.len());
        }
        self.outer_functions.iter().rposition(|f| f.scope_base <= index)
    }

    fn owner_mut(&mut self, index: usize) -> Option<&mut FunctionState> {
        let owner = self.owner_index(index)?;
        if owner == self.outer_functions.len() {
            self.function.as_mut()
        } else {
            self.outer_functions.get_mut(owner)
        }
    }

    fn local_key(&mut self, index: usize, name: &str) -> String {
        match self.owner_mut(index) {
            Some(function) => format!("{}::{}", function.name, name),
            None => format!("::{name}"),
        }
    }

    fn is_captured(&self, index: usize) -> bool {
        self.closures.iter().any(|frame| index < frame.scope_index)
    }

    fn note_capture(&mut self, name: &str, index: usize) {
        for frame in &mut self.closures {
            if index < frame.scope_index && !frame.captures.iter().any(|n| n == name) {
                frame.captures.push(name.to_string());
            }
        }
        match self.closures.iter_mut().rev().find(|frame| frame.scope_index <= index) {
            Some(frame) => frame.cells.insert(name.to_string()),
            None => self.unit_cells.insert(name.to_string()),
        };
    }

    fn is_visible_variable(&self, name: &str) -> bool {
        match self.find_variable(name) {
            Some((VarLocation::Local(index), info)) => info.declared || self.is_captured(index),
            Some((VarLocation::Global, _)) => true,
            None => false,
        }
    }

    fn record_var_type(&mut self, name: &str, ty: &XeType) {
        let key = self.var_key(name);
        self.report.var_types.insert(key, ty.clone());
    }

    fn find_variable(&self, name: &str) -> Option<(VarLocation, SymbolInfo)> {
        for (index, scope) in self.scopes.iter().enumerate().rev() {
            if let Some(info) = scope.vars.get(name) {
                return Some((VarLocation::Local(index), info.clone()));
            }
        }
        self.globals
            .get(name)
            .map(|info| (VarLocation::Global, info.clone()))
    }

    /// Resolves a variable read, recording lambda captures and checking that function
    /// locals are definitely assigned.
    fn read_variable(&mut self, name: &str, span: &Span) -> XeResult<Option<XeType>> {
        let Some((location, info)) = self.find_variable(name) else {
            return Ok(None);
        };
        match location {
            VarLocation::Global => Ok(Some(if info.declared { info.ty } else { XeType::Unknown })),
            VarLocation::Local(index) => {
                if !self.is_captured(index) {
                    if !info.declared {
                        return Ok(None);
                    }
                    if self.scopes[index].kind == ScopeKind::FunctionLocals
                        && !self.is_definitely_assigned(name)
                    {
                        return Err(XeError::new(
                            XeErrorKind::MaybeUnassigned(name.to_string()),
                            Some(span.clone()),
                        ));
                    }
                    return Ok(Some(info.ty));
                }
                self.note_capture(name, index);
                Ok(Some(if info.declared { info.ty } else { XeType::Unknown }))
            }
        }
    }

    /// Assigns to a variable. The first assignment declares the variable and fixes its
    /// type; later assignments are checked against that type and converted to it.
    fn assign_variable(
        &mut self,
        name: &str,
        value: TypedExpression,
        span: &Span,
    ) -> XeResult<TypedExpression> {
        let value = match value.ty {
            XeType::Void => self.wrap_to_unknown(value),
            _ => value,
        };
        let annotation = self.find_variable(name).and_then(|(_, info)| info.annotation.clone());
        let value = match &annotation {
            Some(wanted) => {
                let what = format!("'{}'", crate::error::demangle(name));
                let place = value.span.clone();
                self.checked(value, wanted, what, &place)?
            }
            None => value,
        };

        let is_global = match self.find_variable(name) {
            Some((VarLocation::Global, _)) => true,
            Some(_) => false,
            None => self.function.is_none(),
        };
        if is_global {
            self.report
                .global_assigns
                .entry(name.to_string())
                .or_default()
                .push((value.ty.clone(), self.function.is_some()));
        }

        match self.find_variable(name) {
            Some((location, info)) if info.declared => {
                let checked = (value.ty.is_dynamic() && info.ty.is_scalar())
                    || (info.ty == XeType::Int && value.ty == XeType::Number);
                let coerced = self.coerce(value, &info.ty).map_err(|got| {
                    XeError::new(
                        XeErrorKind::TypeMismatch {
                            expected: format!("{} (defined at line {})", info.ty, info.defined_at.line),
                            got: got.name(),
                        },
                        Some(span.clone()),
                    )
                })?;
                if checked {
                    let key = match location {
                        VarLocation::Global => format!("::{name}"),
                        VarLocation::Local(index) => self.local_key(index, name),
                    };
                    self.report.checked_vars.insert(key);
                }
                if let VarLocation::Local(index) = location {
                    if self.is_captured(index) {
                        self.note_capture(name, index);
                    } else if self.scopes[index].kind == ScopeKind::FunctionLocals {
                        self.mark_assigned(name);
                    }
                }
                Ok(coerced)
            }
            Some((VarLocation::Global, _)) => {
                // First assignment of a known module-level variable.
                let value = if annotation.is_some() { value } else { self.widen_int(value) };
                let global = self.globals.get_mut(name).expect("found above");
                global.ty = value.ty.clone();
                global.declared = true;
                global.defined_at = span.clone();
                self.report
                    .var_types
                    .insert(format!("::{name}"), value.ty.clone());
                Ok(value)
            }
            Some((VarLocation::Local(index), _)) => {
                let value = if annotation.is_some() { value } else { self.widen_int(value) };
                if let Some(info) = self.scopes[index].vars.get_mut(name) {
                    info.ty = value.ty.clone();
                    info.declared = true;
                    info.defined_at = span.clone();
                }
                let key = self.local_key(index, name);
                self.report.var_types.insert(key, value.ty.clone());
                if let Some(owner) = self.owner_mut(index) {
                    owner.locals.push((name.to_string(), value.ty.clone()));
                }
                if self.is_captured(index) {
                    self.note_capture(name, index);
                } else {
                    self.mark_assigned(name);
                }
                Ok(value)
            }
            None => {
                let value = self.widen_int(value);
                let info = SymbolInfo {
                    ty: value.ty.clone(),
                    annotation: None,
                    item: None,
                    defined_at: span.clone(),
                    declared: true,
                };
                self.record_var_type(name, &value.ty);
                match &mut self.function {
                    Some(function) => {
                        function.locals.push((name.to_string(), value.ty.clone()));
                        let base = function.scope_base;
                        self.scopes[base].vars.insert(name.to_string(), info);
                        self.mark_assigned(name);
                    }
                    None => {
                        self.global_order.push(name.to_string());
                        self.globals.insert(name.to_string(), info);
                    }
                }
                Ok(value)
            }
        }
    }

    fn resolve_type(&mut self, annotation: &Option<TypeAnnotation>) -> XeResult<Option<Arc<CheckedType>>> {
        let Some(annotation) = annotation else {
            return Ok(None);
        };
        match self.checked_type(annotation) {
            Ok(wanted) => Ok(Some(Arc::new(wanted))),
            Err(error) if self.recovered.is_some() => {
                let depth = self.depth();
                self.recover(error, depth);
                Ok(None)
            }
            Err(error) => Err(error),
        }
    }

    fn resolve_types(&mut self, types: &[Option<TypeAnnotation>]) -> XeResult<FieldTypes> {
        types.iter().map(|annotation| self.resolve_type(annotation)).collect()
    }

    fn checked_type(&self, annotation: &TypeAnnotation) -> XeResult<CheckedType> {
        let mut options = Vec::with_capacity(annotation.options.len());
        for option in &annotation.options {
            options.push(match option {
                TypeOption::Plain(plain) => CheckedOption::Plain(*plain),
                TypeOption::Items(kind, items) => {
                    let items = items.iter().map(|item| self.checked_type(item)).collect::<XeResult<Vec<_>>>()?;
                    match items.iter().all(|item| item.has(PlainType::Any)) {
                        true => CheckedOption::Plain(*kind),
                        false => CheckedOption::Items(*kind, items),
                    }
                }
                TypeOption::Named(expression) => {
                    let known = match &expression.kind {
                        ExpressionKind::Identifier(name) => self.type_names.get(name),
                        _ => None,
                    };
                    let Some(known) = known else {
                        return Err(unknown_type(&crate::error::demangle(&type_path(expression)), &expression.span));
                    };
                    known.clone()
                }
            });
        }
        Ok(CheckedType::new(options))
    }

    fn annotate_globals(&mut self, statement: &Statement) -> XeResult<()> {
        let mut written = Vec::new();
        collect_annotations(std::slice::from_ref(statement), &mut written);
        for (name, annotation) in written {
            let wanted = self.resolve_type(annotation)?;
            if let Some(info) = self.globals.get_mut(name)
                && info.annotation.is_none()
                && let Some(wanted) = wanted
            {
                info.ty = wanted.storage();
                info.declared = true;
                info.defined_at = statement.span.clone();
                info.annotation = Some(wanted);
                self.report.var_types.insert(format!("::{name}"), info.ty.clone());
            }
        }
        Ok(())
    }

    fn check_annotated_variable(&mut self, name: &str, annotation: &Option<TypeAnnotation>) -> XeResult<()> {
        let Some(wanted) = self.resolve_type(annotation)? else {
            return Ok(());
        };
        let span = annotation.as_ref().map(|annotation| annotation.span.clone());
        let name_text = crate::error::demangle(name);
        let message = match self.find_variable(name).map(|(_, info)| info.annotation) {
            Some(Some(known)) if *known == *wanted => return Ok(()),
            Some(Some(known)) => format!("'{name_text}' already has the type {}", known.text),
            _ => format!("'{name_text}' already exists without a type; write its type where it is first defined"),
        };
        Err(XeError::new(XeErrorKind::InvalidOperation(message), span))
    }

    fn checked(
        &self,
        value: TypedExpression,
        wanted: &Arc<CheckedType>,
        what: String,
        span: &Span,
    ) -> XeResult<TypedExpression> {
        let accepted = self.fits(&value, wanted, &what, span)?;
        let storage = wanted.storage();
        if !accepted {
            return Ok(TypedExpression {
                ty: storage,
                span: value.span.clone(),
                kind: TypedExpressionKind::Check(Box::new(TypeCheck {
                    value,
                    wanted: wanted.clone(),
                    what,
                })),
            });
        }
        let value = if storage.is_dynamic() { self.coerce_to_dynamic(value) } else { value };
        Ok(if value.ty == storage { value } else { self.unwrap_to(value, storage) })
    }

    fn check_returned(&self, value: TypedExpression, span: &Span) -> XeResult<TypedExpression> {
        match &self.function {
            Some(FunctionState { wanted: Some(wanted), display, .. }) => {
                self.checked(value, wanted, format!("the result of '{display}'"), span)
            }
            _ => Ok(value),
        }
    }

    fn declare_global_placeholder(&mut self, name: &str, span: &Span) {
        if !self.globals.contains_key(name) {
            self.global_order.push(name.to_string());
            let seeded = self.seeds.globals.get(name).cloned();
            self.globals.insert(name.to_string(), SymbolInfo {
                declared: seeded.is_some(),
                annotation: None,
                item: None,
                ty: seeded.unwrap_or(XeType::Unknown),
                defined_at: span.clone(),
            });
        }
    }

    // --- Expressions ---

    fn analyze_expression(&mut self, expr: &Expression) -> XeResult<TypedExpression> {
        if self.recovered.is_none() {
            return self.analyze_expression_strict(expr);
        }
        let depth = self.depth();
        match self.analyze_expression_strict(expr) {
            Err(error) if recoverable(&error) => {
                self.recover(error, depth);
                Ok(Self::placeholder(&expr.span))
            }
            other => other,
        }
    }

    fn analyze_expression_strict(&mut self, expr: &Expression) -> XeResult<TypedExpression> {
        let span = expr.span.clone();
        let (kind, ty) = match &expr.kind {
            ExpressionKind::Number(n) => {
                let ty = match n {
                    NumberLiteral::Int(_) => XeType::Int,
                    NumberLiteral::Float(_) => XeType::Number,
                };
                (TypedExpressionKind::Number(*n), ty)
            }
            ExpressionKind::String(s) => (TypedExpressionKind::String(s.clone()), XeType::Text),
            ExpressionKind::Boolean(b) => (TypedExpressionKind::Boolean(*b), XeType::Boolean),
            ExpressionKind::None => (TypedExpressionKind::None, XeType::Unknown),

            ExpressionKind::Identifier(name) => {
                if let Some(ty) = self.read_variable(name, &span)? {
                    (TypedExpressionKind::Identifier(name.clone()), ty)
                } else if self.enums.contains_key(name) {
                    let display = crate::error::demangle(name);
                    return Err(XeError::new(
                        XeErrorKind::InvalidOperation(format!(
                            "enum '{display}' cannot be used as a value; use one of its variants, like '{display}.Name'"
                        )),
                        Some(span),
                    ));
                } else if self.functions.contains_key(name) {
                    self.report.function_values.insert(name.clone());
                    (TypedExpressionKind::FunctionRef(name.clone()), XeType::Function)
                } else if let Some(builtin) = Builtin::from_name(name) {
                    self.uses_tasks |= builtin.module() == Some(StdModule::Task);
                    (TypedExpressionKind::BuiltinRef(builtin), XeType::Function)
                } else if name == "pi" {
                    (
                        TypedExpressionKind::Number(NumberLiteral::Float(std::f64::consts::PI)),
                        XeType::Number,
                    )
                } else {
                    return Err(XeError::new(
                        XeErrorKind::UndefinedVariable(name.clone()),
                        Some(span),
                    ));
                }
            }

            ExpressionKind::List(elements) | ExpressionKind::Set(elements) => {
                let elements = elements
                    .iter()
                    .map(|e| {
                        let typed = self.analyze_expression(e)?;
                        Ok(self.coerce_to_dynamic(typed))
                    })
                    .collect::<XeResult<Vec<_>>>()?;
                match &expr.kind {
                    ExpressionKind::Set(_) => (TypedExpressionKind::Set(elements), XeType::Unknown),
                    _ => (TypedExpressionKind::List(elements), XeType::List),
                }
            }

            ExpressionKind::Map(entries) => {
                let entries = entries
                    .iter()
                    .map(|(k, v)| {
                        let k = self.analyze_expression(k)?;
                        let v = self.analyze_expression(v)?;
                        Ok((self.coerce_to_dynamic(k), self.coerce_to_dynamic(v)))
                    })
                    .collect::<XeResult<Vec<_>>>()?;
                (TypedExpressionKind::Map(entries), XeType::Map)
            }

            ExpressionKind::BinaryOp { left, op, right } => {
                let l = self.analyze_expression(left)?;
                let r = self.analyze_expression(right)?;
                self.binary_op(l, *op, r, &span)?
            }

            ExpressionKind::Comparison { first, rest } => self.comparison_chain(first, rest, &span)?,

            ExpressionKind::UnaryOp { op, operand } => {
                let o = self.analyze_expression(operand)?;
                let o = if *op == UnaryOperator::Negate { bool_as_int(o) } else { o };
                match op {
                    UnaryOperator::Negate => {
                        let ty = if o.ty == XeType::Int { XeType::Int } else { XeType::Number };
                        let o = self
                            .coerce(o, &ty)
                            .map_err(|got| type_mismatch("number", got, &span))?;
                        (
                            TypedExpressionKind::UnaryOp {
                                op: *op,
                                operand: Box::new(o),
                            },
                            ty,
                        )
                    }
                    UnaryOperator::Not => (
                        TypedExpressionKind::UnaryOp {
                            op: *op,
                            operand: Box::new(self.truthy(o)),
                        },
                        XeType::Boolean,
                    ),
                    UnaryOperator::BitNot => {
                        let ty = if o.ty == XeType::Int { XeType::Int } else { XeType::Number };
                        let o = self
                            .coerce(o, &ty)
                            .map_err(|got| type_mismatch("number", got, &span))?;
                        (
                            TypedExpressionKind::UnaryOp {
                                op: *op,
                                operand: Box::new(o),
                            },
                            XeType::Int,
                        )
                    }
                }
            }

            ExpressionKind::FunctionCall { name, args } if name == FSTRING_FORMAT_CALL => {
                self.builtin_named_call(Builtin::Format, "format", None, args, &span)?
            }

            ExpressionKind::FunctionCall { name, args } => {
                if self.is_visible_variable(name) {
                    let callee = self.analyze_expression(&Expression {
                        kind: ExpressionKind::Identifier(name.clone()),
                        span: span.clone(),
                    })?;
                    self.dynamic_call(callee, args, &format!("'{name}'"))?
                } else {
                    self.named_call(name, None, args, &span)?
                }
            }

            ExpressionKind::MethodCall { object, method, args, .. } if self.enum_name(object).is_some() => {
                let enum_name = self.enum_name(object).expect("checked above");
                match self.enum_variant(&enum_name, method, &span)? {
                    Some(_) => self.named_call(&variant_symbol(&enum_name, method), None, args, &span)?,
                    None => {
                        let display = crate::error::demangle(&enum_name);
                        return Err(XeError::new(
                            XeErrorKind::InvalidOperation(format!(
                                "'{display}.{method}' has no fields; use '{display}.{method}' without parentheses"
                            )),
                            Some(span),
                        ));
                    }
                }
            }

            ExpressionKind::MethodCall {
                object,
                method,
                function,
                args,
            } => {
                let receiver = self.analyze_expression(object)?;
                let function_name = function.clone().unwrap_or_else(|| method.clone());
                let struct_method = match &receiver.ty {
                    XeType::Struct(name) | XeType::Enum(name) => self
                        .struct_methods
                        .get(name)
                        .and_then(|methods| methods.get(method))
                        .cloned(),
                    _ => None,
                };
                let std_builtin = function.is_none()
                    && !self.functions.contains_key(&function_name)
                    && Builtin::from_name(&function_name).is_some_and(|builtin| builtin.module().is_some());
                let field_holds_it = match &receiver.ty {
                    XeType::Struct(name) => self
                        .structs
                        .get(name)
                        .is_some_and(|fields| fields.iter().any(|field| field == method)),
                    _ => false,
                };
                let maybe_field = matches!(receiver.ty, XeType::Unknown | XeType::Map);
                if let Some(symbol) = struct_method {
                    self.named_call(&symbol, Some(receiver), args, &span)?
                } else if receiver.ty == XeType::Unknown && self.method_names.contains_key(method)
                    || std_builtin && maybe_field
                {
                    self.dynamic_method_call(receiver, method, &function_name, args, std_builtin)?
                } else if !(std_builtin && field_holds_it)
                    && (self.functions.contains_key(&function_name) || Builtin::is_builtin(&function_name))
                {
                    // `object.method(args)` is `method(object, args)`.
                    self.named_call(&function_name, Some(receiver), args, &span)?
                } else {
                    self.check_field_access(&receiver, method, &span, false)?;
                    let callee = TypedExpression {
                        kind: TypedExpressionKind::FieldAccess {
                            object: Box::new(receiver),
                            field: method.clone(),
                        },
                        ty: XeType::Unknown,
                        span: span.clone(),
                    };
                    self.dynamic_call(callee, args, &format!("'{method}'"))?
                }
            }

            ExpressionKind::Call { callee, args } => {
                let callee = self.analyze_expression(callee)?;
                self.dynamic_call(callee, args, "this value")?
            }

            ExpressionKind::Lambda { params, body } => {
                check_unique_names(params, &span)?;
                let vars = params
                    .iter()
                    .map(|p| {
                        (p.clone(), SymbolInfo {
                            ty: XeType::Unknown,
                            annotation: None,
                            item: None,
                            defined_at: span.clone(),
                            declared: true,
                        })
                    })
                    .collect();
                self.scopes.push(Scope {
                    kind: ScopeKind::Lambda,
                    vars,
                });
                self.closures.push(ClosureFrame {
                    scope_index: self.scopes.len() - 1,
                    captures: Vec::new(),
                    cells: HashSet::new(),
                });
                let body = self.analyze_expression(body);
                let frame = self.closures.pop().expect("pushed above");
                self.scopes.pop();
                let body = self.coerce_to_dynamic(body?);
                (
                    TypedExpressionKind::Lambda {
                        params: params.clone(),
                        captures: frame.captures,
                        cells: sorted(frame.cells),
                        body: Box::new(body),
                    },
                    XeType::Function,
                )
            }

            ExpressionKind::Index { object, index } => {
                let obj = items::place(self.analyze_expression(object)?);
                let idx = self.analyze_expression(index)?;
                let ty = match &obj.ty {
                    XeType::Text => XeType::Text,
                    XeType::List | XeType::Map | XeType::Struct(_) | XeType::Unknown => XeType::Unknown,
                    other => {
                        return Err(type_mismatch("list, text, or map", other.clone(), &object.span));
                    }
                };
                if matches!(obj.ty, XeType::Text | XeType::List) && !idx.ty.is_compatible(&XeType::Number) {
                    return Err(type_mismatch("number", idx.ty, &index.span));
                }
                self.check_key(&obj, &idx)?;
                (
                    TypedExpressionKind::Index {
                        object: Box::new(obj),
                        index: Box::new(self.coerce_to_dynamic(idx)),
                    },
                    ty,
                )
            }

            ExpressionKind::Slice { object, start, end, step } => {
                let obj = self.analyze_expression(object)?;
                let ty = match &obj.ty {
                    XeType::Text | XeType::List | XeType::Unknown => obj.ty.clone(),
                    other => return Err(type_mismatch("list or text", other.clone(), &object.span)),
                };
                let start = self.slice_bound(start)?;
                let end = self.slice_bound(end)?;
                let step = self.slice_bound(step)?;
                (
                    TypedExpressionKind::Slice {
                        object: Box::new(obj),
                        start,
                        end,
                        step,
                    },
                    ty,
                )
            }

            ExpressionKind::FieldAccess { object, field } if self.enum_name(object).is_some() => {
                let enum_name = self.enum_name(object).expect("checked above");
                let symbol = variant_symbol(&enum_name, field);
                match self.enum_variant(&enum_name, field, &span)? {
                    None => (
                        TypedExpressionKind::FunctionCall {
                            name: symbol,
                            args: Vec::new(),
                            order: Vec::new(),
                        },
                        XeType::Enum(enum_name),
                    ),
                    Some(_) => {
                        self.report.function_values.insert(symbol.clone());
                        (TypedExpressionKind::FunctionRef(symbol), XeType::Function)
                    }
                }
            }

            ExpressionKind::FieldAccess { object, field } => {
                let obj = items::place(self.analyze_expression(object)?);
                self.check_field_access(&obj, field, &expr.span, false)?;
                (
                    TypedExpressionKind::FieldAccess {
                        object: Box::new(obj),
                        field: field.clone(),
                    },
                    XeType::Unknown,
                )
            }

            ExpressionKind::Conditional {
                condition,
                then_value,
                else_value,
            } => {
                let condition = self.analyze_condition(condition)?;
                let then_value = self.analyze_expression(then_value)?;
                let else_value = self.analyze_expression(else_value)?;
                let (then_value, else_value, ty) = if then_value.ty == else_value.ty {
                    let ty = then_value.ty.clone();
                    (then_value, else_value, ty)
                } else {
                    (
                        self.coerce_to_dynamic(then_value),
                        self.coerce_to_dynamic(else_value),
                        XeType::Unknown,
                    )
                };
                (
                    TypedExpressionKind::Conditional {
                        condition: Box::new(condition),
                        then_value: Box::new(then_value),
                        else_value: Box::new(else_value),
                    },
                    ty,
                )
            }

            ExpressionKind::Comprehension { kind, clauses } => {
                let base = self.scopes.len();
                let result = self.comprehension(kind, clauses, &span);
                self.scopes.truncate(base);
                result?
            }

            ExpressionKind::KeywordArg { name, .. } => {
                return Err(XeError::new(
                    XeErrorKind::Syntax(format!(
                        "keyword argument '{name}' can only be used in a function call"
                    )),
                    Some(span),
                ));
            }
        };

        let typed = TypedExpression { kind, ty, span };
        if typed.ty == XeType::Void {
            // A call to a function without a return value evaluates to `none`.
            return Ok(self.wrap_to_unknown(typed));
        }
        Ok(self.typed_item(typed))
    }

    fn comprehension(
        &mut self,
        kind: &ComprehensionKind,
        clauses: &[ComprehensionClause],
        span: &Span,
    ) -> XeResult<(TypedExpressionKind, XeType)> {
        let mut typed_clauses = Vec::with_capacity(clauses.len());
        for clause in clauses {
            typed_clauses.push(match clause {
                ComprehensionClause::For {
                    variables,
                    iterable,
                    unpack,
                } => {
                    let LoopVariables { iterable, variables, items, checks } =
                        self.loop_variables(variables, iterable, &HashSet::new(), span)?;
                    self.scopes.push(Self::variable_scope(&variables, &items, span));
                    TypedComprehensionClause::For {
                        variables,
                        checks,
                        iterable,
                        unpack: *unpack,
                    }
                }
                ComprehensionClause::If(condition) => {
                    TypedComprehensionClause::If(self.analyze_condition(condition)?)
                }
            });
        }
        let (kind, ty) = match kind {
            ComprehensionKind::List(element) => {
                let element = self.analyze_expression(element)?;
                (
                    TypedComprehensionKind::List(Box::new(self.coerce_to_dynamic(element))),
                    XeType::List,
                )
            }
            ComprehensionKind::Set(element) => {
                let element = self.analyze_expression(element)?;
                (
                    TypedComprehensionKind::Set(Box::new(self.coerce_to_dynamic(element))),
                    XeType::Unknown,
                )
            }
            ComprehensionKind::Map(key, value) => {
                let key = self.analyze_expression(key)?;
                let value = self.analyze_expression(value)?;
                (
                    TypedComprehensionKind::Map(
                        Box::new(self.coerce_to_dynamic(key)),
                        Box::new(self.coerce_to_dynamic(value)),
                    ),
                    XeType::Map,
                )
            }
        };
        Ok((
            TypedExpressionKind::Comprehension {
                kind,
                clauses: typed_clauses,
            },
            ty,
        ))
    }

    fn slice_bound(&mut self, bound: &Option<Box<Expression>>) -> XeResult<Option<Box<TypedExpression>>> {
        let Some(bound) = bound else {
            return Ok(None);
        };
        let typed = self.analyze_expression(bound)?;
        let typed = self
            .coerce(typed, &XeType::Number)
            .map_err(|got| type_mismatch("number", got, &bound.span))?;
        Ok(Some(Box::new(typed)))
    }

    fn check_field_access(
        &self,
        object: &TypedExpression,
        field: &str,
        span: &Span,
        is_assignment: bool,
    ) -> XeResult<()> {
        match &object.ty {
            XeType::Struct(struct_name) => {
                let has_field = self
                    .structs
                    .get(struct_name)
                    .map(|fields| fields.iter().any(|f| f == field))
                    .unwrap_or(true);
                if has_field {
                    Ok(())
                } else {
                    Err(XeError::new(
                        XeErrorKind::UndefinedVariable(format!("{struct_name}.{field}")),
                        Some(span.clone()),
                    ))
                }
            }
            XeType::Enum(enum_name) => {
                if is_assignment {
                    return Err(XeError::new(
                        XeErrorKind::InvalidAssignmentTarget(format!(
                            "cannot assign field '{field}': enum values cannot be changed"
                        )),
                        Some(span.clone()),
                    ));
                }
                let has_field = self.enums.get(enum_name).is_none_or(|variants| {
                    variants
                        .iter()
                        .any(|(_, fields)| fields.as_ref().is_some_and(|f| f.iter().any(|f| f == field)))
                });
                if has_field {
                    Ok(())
                } else {
                    Err(XeError::new(
                        XeErrorKind::UndefinedVariable(format!("{enum_name}.{field}")),
                        Some(span.clone()),
                    ))
                }
            }
            XeType::Map | XeType::Unknown => Ok(()),
            ty => {
                let message = if is_assignment {
                    format!("cannot assign field '{field}' on a {ty} value")
                } else {
                    format!("cannot access field '{field}' on a {ty} value")
                };
                Err(XeError::new(
                    XeErrorKind::InvalidAssignmentTarget(message),
                    Some(span.clone()),
                ))
            }
        }
    }

    fn binary_op(
        &self,
        l: TypedExpression,
        op: BinaryOperator,
        r: TypedExpression,
        span: &Span,
    ) -> XeResult<(TypedExpressionKind, XeType)> {
        use XeType::{Boolean, Int, List, Number, Text, Unknown};
        let mismatch = |l: &XeType, r: &XeType| {
            Err(XeError::new(
                XeErrorKind::InvalidOperation(format!(
                    "operator '{}' is not defined for {} and {}",
                    op.symbol(),
                    l,
                    r
                )),
                Some(span.clone()),
            ))
        };
        let node = |l: TypedExpression, r: TypedExpression| TypedExpressionKind::BinaryOp {
            left: Box::new(l),
            op,
            right: Box::new(r),
        };
        let arithmetic = matches!(
            op,
            BinaryOperator::Add
                | BinaryOperator::Subtract
                | BinaryOperator::Multiply
                | BinaryOperator::Divide
                | BinaryOperator::FloorDivide
                | BinaryOperator::Modulo
                | BinaryOperator::Power
        );
        let joins_text = op == BinaryOperator::Add && (matches!(l.ty, Text | Unknown) || matches!(r.ty, Text | Unknown));
        let (l, r) = if arithmetic && !joins_text {
            (bool_as_int(l), bool_as_int(r))
        } else {
            (l, r)
        };

        Ok(match op {
            BinaryOperator::Add => match (&l.ty, &r.ty) {
                (Int, Int) => (node(l, r), Int),
                (Number | Int, Number | Int) => (
                    node(
                        self.coerce(l, &Number).unwrap_or_else(|_| unreachable!()),
                        self.coerce(r, &Number).unwrap_or_else(|_| unreachable!()),
                    ),
                    Number,
                ),
                (Text, Text) => (node(l, r), Text),
                // Text joined with any other value converts that value to text.
                (Text, _) | (_, Text) => (
                    node(self.coerce_to_dynamic(l), self.coerce_to_dynamic(r)),
                    Text,
                ),
                (List, List) => (node(l, r), List),
                (Unknown, Number | Int | List | Boolean | Unknown) | (Number | Int | List | Boolean, Unknown) => (
                    node(self.coerce_to_dynamic(l), self.coerce_to_dynamic(r)),
                    Unknown,
                ),
                (lt, rt) => return mismatch(lt, rt),
            },
            BinaryOperator::Multiply
                if matches!(
                    (&l.ty, &r.ty),
                    (List | Text, Number | Int | Unknown)
                        | (Number | Int | Unknown, List | Text)
                        | (Unknown, Number | Int | Unknown)
                        | (Number | Int, Unknown)
                ) =>
            {
                let ty = match (&l.ty, &r.ty) {
                    (List, _) | (_, List) => List,
                    (Text, _) | (_, Text) => Text,
                    _ => Unknown,
                };
                (node(self.coerce_to_dynamic(l), self.coerce_to_dynamic(r)), ty)
            }
            BinaryOperator::Subtract
            | BinaryOperator::Multiply
            | BinaryOperator::Divide
            | BinaryOperator::FloorDivide
            | BinaryOperator::Modulo
            | BinaryOperator::Power => {
                if !l.ty.is_compatible(&Number) || !r.ty.is_compatible(&Number) {
                    return mismatch(&l.ty, &r.ty);
                }
                // `/` and `**` can turn integers into floats, so only they leave `Int`.
                let stays_int = !matches!(op, BinaryOperator::Divide | BinaryOperator::Power);
                if stays_int && l.ty == Int && r.ty == Int {
                    (node(l, r), Int)
                } else {
                    let l = self.coerce(l, &Number).unwrap_or_else(|_| unreachable!());
                    let r = self.coerce(r, &Number).unwrap_or_else(|_| unreachable!());
                    (node(l, r), Number)
                }
            }
            BinaryOperator::Less
            | BinaryOperator::Greater
            | BinaryOperator::LessEqual
            | BinaryOperator::GreaterEqual => {
                let target = match (&l.ty, &r.ty) {
                    (Int, Int) => Int,
                    (Number | Int, Number | Int | Unknown) | (Unknown, Number | Int) => Number,
                    (Text, Text | Unknown) | (Unknown, Text) => Text,
                    (Unknown | List, Unknown | List) => Unknown,
                    (lt, rt) => return mismatch(lt, rt),
                };
                let l = self.coerce(l, &target).unwrap_or_else(|_| unreachable!());
                let r = self.coerce(r, &target).unwrap_or_else(|_| unreachable!());
                (node(l, r), Boolean)
            }
            BinaryOperator::Equal | BinaryOperator::NotEqual => {
                if l.ty.is_number() && r.ty.is_number() && l.ty != r.ty {
                    let l = self.coerce(l, &Number).unwrap_or_else(|_| unreachable!());
                    let r = self.coerce(r, &Number).unwrap_or_else(|_| unreachable!());
                    (node(l, r), Boolean)
                } else {
                    (node(l, r), Boolean)
                }
            }
            BinaryOperator::In | BinaryOperator::NotIn => {
                if !matches!(r.ty, List | Text | XeType::Map | XeType::Struct(_) | Unknown) {
                    return mismatch(&l.ty, &r.ty);
                }
                (node(self.coerce_to_dynamic(l), self.coerce_to_dynamic(r)), Boolean)
            }
            BinaryOperator::BitAnd
            | BinaryOperator::BitOr
            | BinaryOperator::BitXor
            | BinaryOperator::ShiftLeft
            | BinaryOperator::ShiftRight => {
                if !l.ty.is_compatible(&Number) || !r.ty.is_compatible(&Number) {
                    return mismatch(&l.ty, &r.ty);
                }
                if l.ty == Int && r.ty == Int {
                    (node(l, r), Int)
                } else {
                    let l = self.coerce(l, &Number).unwrap_or_else(|_| unreachable!());
                    let r = self.coerce(r, &Number).unwrap_or_else(|_| unreachable!());
                    (node(l, r), Int)
                }
            }
            BinaryOperator::And | BinaryOperator::Or => (node(self.truthy(l), self.truthy(r)), Boolean),
        })
    }

    fn comparison_chain(
        &mut self,
        first: &Expression,
        rest: &[(BinaryOperator, Expression)],
        span: &Span,
    ) -> XeResult<(TypedExpressionKind, XeType)> {
        let mut operands = vec![self.analyze_expression(first)?];
        for (_, operand) in rest {
            operands.push(self.analyze_expression(operand)?);
        }
        let last = operands.len() - 1;
        let mut bindings = Vec::with_capacity(last);
        for operand in operands.iter_mut().take(last) {
            let simple = matches!(
                operand.kind,
                TypedExpressionKind::Number(_) | TypedExpressionKind::String(_) | TypedExpressionKind::Boolean(_)
            );
            if simple {
                bindings.push(None);
                continue;
            }
            self.bind_counter += 1;
            let name = format!("{}chain", self.bind_counter);
            let temp = TypedExpression {
                kind: TypedExpressionKind::Identifier(name.clone()),
                ty: operand.ty.clone(),
                span: operand.span.clone(),
            };
            bindings.push(Some((name, std::mem::replace(operand, temp))));
        }
        let mut comparisons = Vec::with_capacity(last);
        for (i, (op, _)) in rest.iter().enumerate() {
            let (kind, ty) = self.binary_op(operands[i].clone(), *op, operands[i + 1].clone(), span)?;
            comparisons.push(TypedExpression { kind, ty, span: span.clone() });
        }
        let bind = |binding: Option<(String, TypedExpression)>, body: TypedExpression| match binding {
            None => body,
            Some((name, value)) => TypedExpression {
                ty: body.ty.clone(),
                span: body.span.clone(),
                kind: TypedExpressionKind::Bind {
                    name,
                    value: Box::new(value),
                    body: Box::new(body),
                },
            },
        };
        let mut comparisons = comparisons.into_iter().rev();
        let mut bindings = bindings.into_iter().rev();
        let mut chain = comparisons.next().expect("a chain has two comparisons");
        for comparison in comparisons {
            let (kind, ty) = self.binary_op(comparison, BinaryOperator::And, chain, span)?;
            let joined = TypedExpression { kind, ty, span: span.clone() };
            chain = bind(bindings.next().flatten(), joined);
        }
        let chain = bind(bindings.next().flatten(), chain);
        Ok((chain.kind, chain.ty))
    }

    /// Calls `name(receiver?, args...)`: a user function, struct constructor, or builtin.
    fn named_call(
        &mut self,
        name: &str,
        receiver: Option<TypedExpression>,
        args: &[Expression],
        span: &Span,
    ) -> XeResult<(TypedExpressionKind, XeType)> {
        let Some((info, required)) = self
            .functions
            .get(name)
            .and_then(|info| info.variadic.map(|required| (info, required)))
        else {
            return self.bound_call(name, receiver, args, span);
        };
        let rest = info.param_names.last().expect("a variadic function has a '*' parameter").clone();
        let fixed = info.params.len() - 1;
        let (positional, keywords) = split_arguments(args);
        if let Some((_, _, keyword_span)) = keywords.iter().find(|(keyword, _, _)| **keyword == rest) {
            return Err(XeError::new(
                XeErrorKind::InvalidOperation(format!(
                    "'{rest}' collects the extra arguments of '{name}' and cannot be given by keyword"
                )),
                Some((*keyword_span).clone()),
            ));
        }
        let given = usize::from(receiver.is_some()) + positional.len();
        if keywords.is_empty() && given < required {
            return Err(XeError::new(
                XeErrorKind::InvalidOperation(format!(
                    "function '{name}' expects {}, got {given}",
                    argument_count(&format!("at least {required}"))
                )),
                Some(span.clone()),
            ));
        }
        if fixed == 0
            && let Some(receiver) = receiver
        {
            let mut items = vec![self.coerce_to_dynamic(receiver)];
            for arg in &positional {
                let typed = self.analyze_expression(arg)?;
                items.push(self.coerce_to_dynamic(typed));
            }
            let collected = TypedExpression {
                kind: TypedExpressionKind::List(items),
                ty: XeType::List,
                span: span.clone(),
            };
            let keywords: Vec<Expression> = args
                .iter()
                .filter(|arg| matches!(arg.kind, ExpressionKind::KeywordArg { .. }))
                .cloned()
                .collect();
            return self.bound_call(name, Some(collected), &keywords, span);
        }
        let spread = (fixed - usize::from(receiver.is_some())).min(positional.len());
        let extras: Vec<Expression> = positional[spread..].iter().map(|arg| (*arg).clone()).collect();
        let extras_span = extras.first().map_or_else(|| span.clone(), |extra| extra.span.clone());
        let mut packed: Vec<Expression> = positional[..spread].iter().map(|arg| (*arg).clone()).collect();
        packed.extend(args.iter().filter(|arg| matches!(arg.kind, ExpressionKind::KeywordArg { .. })).cloned());
        packed.push(Expression {
            kind: ExpressionKind::KeywordArg {
                name: rest,
                value: Box::new(Expression {
                    kind: ExpressionKind::List(extras),
                    span: extras_span.clone(),
                }),
            },
            span: extras_span,
        });
        self.bound_call(name, receiver, &packed, span)
    }

    fn bound_call(
        &mut self,
        name: &str,
        receiver: Option<TypedExpression>,
        args: &[Expression],
        span: &Span,
    ) -> XeResult<(TypedExpressionKind, XeType)> {
        let (positional, keywords) = split_arguments(args);

        if let Some(info) = self.functions.get(name) {
            let param_types = info.params.clone();
            let param_names = info.param_names.clone();
            let defaults = info.defaults.clone();
            let return_type = info.return_type.clone();
            let is_struct = info.is_struct;
            let types = info.types.clone();
            let labels: Vec<String> = (0..types.len()).map(|index| info.describe(name, index)).collect();
            let required = param_types.len() - defaults.len();

            let mut sources: Vec<Option<ArgSource>> = (0..param_types.len()).map(|_| None).collect();
            let mut order = Vec::new();
            let mut given = 0;
            if receiver.is_some() {
                given += 1;
            }
            given += positional.len();
            if given > param_types.len() || (keywords.is_empty() && given < required) {
                return Err(wrong_argument_count(name, required, param_types.len(), given, span));
            }
            let mut position = 0;
            if receiver.is_some() {
                sources[0] = Some(ArgSource::Receiver);
                order.push(0);
                position = 1;
            }
            for arg in &positional {
                sources[position] = Some(ArgSource::Expression(arg));
                order.push(position);
                position += 1;
            }
            for (keyword, value, keyword_span) in &keywords {
                let Some(index) = param_names.iter().position(|p| p == *keyword) else {
                    return Err(XeError::new(
                        XeErrorKind::InvalidOperation(format!(
                            "{} '{name}' has no {} named '{keyword}'",
                            if split_variant_symbol(name).is_some() {
                                "variant"
                            } else if is_struct {
                                "struct"
                            } else {
                                "function"
                            },
                            if is_struct { "field" } else { "parameter" },
                        )),
                        Some((*keyword_span).clone()),
                    ));
                };
                if sources[index].is_some() {
                    return Err(XeError::new(
                        XeErrorKind::InvalidOperation(format!(
                            "argument '{keyword}' of '{name}' is given more than once"
                        )),
                        Some((*keyword_span).clone()),
                    ));
                }
                sources[index] = Some(ArgSource::Expression(value));
                order.push(index);
            }
            for (index, source) in sources.iter_mut().enumerate() {
                if source.is_none() {
                    if index < required {
                        return Err(XeError::new(
                            XeErrorKind::InvalidOperation(format!(
                                "missing argument '{}' in call to '{name}'",
                                param_names[index]
                            )),
                            Some(span.clone()),
                        ));
                    }
                    *source = Some(ArgSource::Default);
                }
            }

            let mut receiver = receiver;
            let mut site_types = vec![XeType::Unknown; param_types.len()];
            let mut typed_args: Vec<Option<TypedExpression>> = (0..param_types.len()).map(|_| None).collect();
            let evaluation: Vec<usize> = order
                .iter()
                .copied()
                .chain((0..param_types.len()).filter(|i| !order.contains(i)))
                .collect();
            for index in evaluation {
                let (typed, arg_span) = match sources[index].as_ref().expect("bound above") {
                    ArgSource::Receiver => {
                        let typed = receiver.take().expect("receiver is bound once");
                        let arg_span = typed.span.clone();
                        (typed, arg_span)
                    }
                    ArgSource::Expression(arg) => (self.analyze_expression(arg)?, arg.span.clone()),
                    ArgSource::Default => {
                        let default = &defaults[index - required];
                        (
                            TypedExpression {
                                kind: TypedExpressionKind::DefaultArg {
                                    function: name.to_string(),
                                    index,
                                },
                                ty: default.ty.clone(),
                                span: span.clone(),
                            },
                            span.clone(),
                        )
                    }
                };
                let param_ty = &param_types[index];
                if let Some(Some(wanted)) = types.get(index) {
                    site_types[index] = param_ty.clone();
                    typed_args[index] = Some(if param_ty.is_scalar() || wanted.has_items() && !is_struct {
                        let typed = self.checked(typed, wanted, labels[index].clone(), &arg_span)?;
                        if param_ty.is_scalar() { typed } else { self.coerce_to_dynamic(typed) }
                    } else {
                        self.fits(&typed, wanted, &labels[index], &arg_span)?;
                        self.coerce_to_dynamic(typed)
                    });
                    continue;
                }
                site_types[index] = typed.ty.clone();
                let typed = self
                    .coerce(typed, param_ty)
                    .map_err(|got| type_mismatch(&param_ty.name(), got, &arg_span))?;
                typed_args[index] = Some(typed);
            }
            if !is_struct {
                self.report
                    .call_sites
                    .entry(name.to_string())
                    .or_default()
                    .push(site_types);
            }
            let natural = order.windows(2).all(|pair| pair[0] < pair[1]);
            return Ok((
                TypedExpressionKind::FunctionCall {
                    name: name.to_string(),
                    args: typed_args.into_iter().map(|arg| arg.expect("every argument is bound")).collect(),
                    order: if natural { Vec::new() } else { order },
                },
                return_type,
            ));
        }

        let Some(builtin) = Builtin::from_name(name) else {
            return Err(XeError::new(
                XeErrorKind::UndefinedFunction(name.to_string()),
                Some(span.clone()),
            ));
        };
        self.builtin_named_call(builtin, name, receiver, args, span)
    }

    fn builtin_named_call(
        &mut self,
        builtin: Builtin,
        name: &str,
        receiver: Option<TypedExpression>,
        args: &[Expression],
        span: &Span,
    ) -> XeResult<(TypedExpressionKind, XeType)> {
        self.uses_tasks |= builtin.module() == Some(StdModule::Task);
        let (positional, mut keywords) = split_arguments(args);
        let sort_key = match keywords.first() {
            Some((keyword, value, _)) if builtin.takes_key() && keyword.as_str() == "key" => {
                let value = *value;
                keywords.remove(0);
                Some(value)
            }
            _ => None,
        };
        if let Some((keyword, _, keyword_span)) = keywords.first() {
            let message = if builtin.takes_key() {
                format!("{name}() accepts only one keyword argument, 'key' (got '{keyword}')")
            } else {
                format!("built-in function '{name}' does not accept keyword arguments (got '{keyword}')")
            };
            return Err(XeError::new(
                XeErrorKind::InvalidOperation(message),
                Some((*keyword_span).clone()),
            ));
        }
        let receiver_count = usize::from(receiver.is_some());
        let count = receiver_count + positional.len();
        let signature = builtin.signature();
        if !signature.accepts(count) {
            return Err(XeError::new(
                XeErrorKind::InvalidOperation(format!(
                    "function '{}' expects {}, got {}",
                    name,
                    argument_count(&signature.describe_arity()),
                    count
                )),
                Some(span.clone()),
            ));
        }

        let mut original_types = Vec::new();
        let mut typed_args = Vec::new();
        let mut receiver = receiver;
        for i in 0..count {
            let (typed, arg_span) = if i < receiver_count {
                let typed = receiver.take().expect("receiver is used once");
                let arg_span = typed.span.clone();
                (typed, arg_span)
            } else {
                let arg = positional[i - receiver_count];
                (self.analyze_expression(arg)?, arg.span.clone())
            };
            original_types.push(typed.ty.clone());
            let expected = signature.param_type(i);
            if !typed.ty.is_compatible(&expected) {
                return Err(type_mismatch(&expected.name(), typed.ty, &arg_span));
            }
            let typed = if expected.is_dynamic() {
                self.coerce_to_dynamic(typed)
            } else {
                self.coerce(typed, &expected).unwrap_or_else(|_| unreachable!())
            };
            typed_args.push(typed);
        }
        check_regex_order(builtin, name, &typed_args)?;
        self.check_stored_items(builtin, &mut typed_args)?;
        if let Some(key) = sort_key {
            let typed = self.analyze_expression(key)?;
            if !typed.ty.is_compatible(&XeType::Function) {
                return Err(type_mismatch(&XeType::Function.name(), typed.ty, &key.span));
            }
            typed_args.push(self.coerce_to_dynamic(typed));
        }
        let builtin = match (builtin, sort_key) {
            (Builtin::Min, Some(_)) => Builtin::MinBy,
            (Builtin::Max, Some(_)) => Builtin::MaxBy,
            _ => builtin,
        };

        let return_type = match builtin {
            Builtin::Convert => {
                let target = positional[1 - receiver_count];
                match &target.kind {
                    ExpressionKind::String(target_name) => match target_name.as_str() {
                        "number" => XeType::Number,
                        "text" => XeType::Text,
                        "boolean" => XeType::Boolean,
                        other => {
                            return Err(XeError::new(
                                XeErrorKind::InvalidOperation(format!(
                                    "convert() target must be \"number\", \"text\" or \"boolean\", got \"{other}\""
                                )),
                                Some(target.span.clone()),
                            ));
                        }
                    },
                    _ => XeType::Unknown,
                }
            }
            Builtin::Min | Builtin::Max
                if original_types.len() >= 2 && original_types.iter().all(XeType::is_number) =>
            {
                XeType::Number
            }
            _ => signature.return_type,
        };

        Ok((
            TypedExpressionKind::BuiltinCall {
                builtin,
                args: typed_args,
            },
            return_type,
        ))
    }

    fn dynamic_arguments(
        &mut self,
        args: &[Expression],
    ) -> XeResult<DynamicArguments> {
        let (positional, keywords) = split_arguments(args);
        let mut typed_positional = Vec::with_capacity(positional.len());
        for arg in positional {
            let typed = self.analyze_expression(arg)?;
            typed_positional.push(self.coerce_to_dynamic(typed));
        }
        let mut typed_keywords = Vec::with_capacity(keywords.len());
        for (name, value, _) in keywords {
            let typed = self.analyze_expression(value)?;
            typed_keywords.push((name.clone(), self.coerce_to_dynamic(typed)));
        }
        Ok((typed_positional, typed_keywords))
    }

    fn dynamic_method_call(
        &mut self,
        receiver: TypedExpression,
        method: &str,
        function_name: &str,
        args: &[Expression],
        field_first: bool,
    ) -> XeResult<(TypedExpressionKind, XeType)> {
        for symbol in self.method_names.get(method).cloned().unwrap_or_default() {
            self.report.function_values.insert(symbol);
        }
        let fallback = if self.functions.contains_key(function_name) {
            self.report.function_values.insert(function_name.to_string());
            Some(TypedExpressionKind::FunctionRef(function_name.to_string()))
        } else {
            let builtin = Builtin::from_name(function_name);
            if matches!(builtin, Some(Builtin::Spawn | Builtin::Parallel | Builtin::Channel))
                && !self.method_names.contains_key(method)
                && !self.structs.values().any(|fields| fields.iter().any(|field| field == method))
            {
                self.uses_tasks = true;
            }
            builtin.map(TypedExpressionKind::BuiltinRef)
        };
        let fallback = fallback.map(|kind| {
            Box::new(TypedExpression {
                kind,
                ty: XeType::Function,
                span: receiver.span.clone(),
            })
        });
        let (args, keywords) = self.dynamic_arguments(args)?;
        Ok((
            TypedExpressionKind::MethodCall {
                object: Box::new(receiver),
                method: method.to_string(),
                args,
                keywords,
                fallback,
                field_first,
            },
            XeType::Unknown,
        ))
    }

    fn dynamic_call(
        &mut self,
        callee: TypedExpression,
        args: &[Expression],
        description: &str,
    ) -> XeResult<(TypedExpressionKind, XeType)> {
        if !callee.ty.is_compatible(&XeType::Function) {
            return Err(XeError::new(
                XeErrorKind::NotCallable(format!("{} (a {} value)", description, callee.ty)),
                Some(callee.span.clone()),
            ));
        }
        let (args, keywords) = self.dynamic_arguments(args)?;
        Ok((
            TypedExpressionKind::DynamicCall {
                callee: Box::new(self.coerce_to_dynamic(callee)),
                args,
                keywords,
            },
            XeType::Unknown,
        ))
    }

    /// Converts `value` to `target`, or returns the value's type if the two are incompatible.
    fn coerce(&self, value: TypedExpression, target: &XeType) -> Result<TypedExpression, XeType> {
        if value.ty == *target {
            Ok(value)
        } else if value.ty.is_compatible(target) {
            Ok(self.unwrap_to(value, target.clone()))
        } else {
            Err(value.ty)
        }
    }

    /// Variables holding an integer are typed `Number`, so they can later hold any number.
    fn widen_int(&self, value: TypedExpression) -> TypedExpression {
        if value.ty == XeType::Int {
            self.unwrap_to(value, XeType::Number)
        } else {
            value
        }
    }

    fn coerce_to_dynamic(&self, value: TypedExpression) -> TypedExpression {
        if value.ty.is_dynamic() {
            value
        } else {
            self.wrap_to_unknown(value)
        }
    }

    fn wrap_to_unknown(&self, expr: TypedExpression) -> TypedExpression {
        TypedExpression {
            ty: XeType::Unknown,
            span: expr.span.clone(),
            kind: TypedExpressionKind::Wrap(Box::new(expr)),
        }
    }

    fn unwrap_to(&self, expr: TypedExpression, ty: XeType) -> TypedExpression {
        TypedExpression {
            ty: ty.clone(),
            span: expr.span.clone(),
            kind: TypedExpressionKind::Unwrap(Box::new(expr), ty),
        }
    }
}

/// Definite-assignment state after two paths join. `None` means the path cannot be
/// reached (it returned, broke or continued), so it imposes no constraint.
fn meet(a: Option<HashSet<String>>, b: Option<HashSet<String>>) -> Option<HashSet<String>> {
    match (a, b) {
        (None, other) | (other, None) => other,
        (Some(a), Some(b)) => Some(a.intersection(&b).cloned().collect()),
    }
}

type KeywordArgument<'a> = (&'a String, &'a Expression, &'a Span);
type DynamicArguments = (Vec<TypedExpression>, Vec<(String, TypedExpression)>);
type EnumVariants = Vec<(String, Option<Vec<String>>)>;
type AnalyzedMethods = (Vec<(String, String)>, Vec<TypedStatement>);

fn split_arguments(args: &[Expression]) -> (Vec<&Expression>, Vec<KeywordArgument<'_>>) {
    let mut positional = Vec::new();
    let mut keywords = Vec::new();
    for arg in args {
        match &arg.kind {
            ExpressionKind::KeywordArg { name, value } => keywords.push((name, &**value, &arg.span)),
            _ => positional.push(arg),
        }
    }
    (positional, keywords)
}

pub fn argument_count(expected: &str) -> String {
    if expected == "1" || expected.ends_with(" least 1") || expected.ends_with(" most 1") {
        format!("{expected} argument")
    } else {
        format!("{expected} arguments")
    }
}

fn wrong_argument_count(name: &str, required: usize, total: usize, got: usize, span: &Span) -> XeError {
    if required == total {
        return XeError::new(
            XeErrorKind::WrongArgumentCount {
                name: name.to_string(),
                expected: total,
                got,
            },
            Some(span.clone()),
        );
    }
    XeError::new(
        XeErrorKind::InvalidOperation(format!(
            "function '{name}' expects {required} to {total} arguments, got {got}"
        )),
        Some(span.clone()),
    )
}

fn parameter_label(param: &str, owner: &str, is_field: bool) -> String {
    format!("{} '{param}' of '{owner}'", if is_field { "field" } else { "parameter" })
}

fn none_value(span: &Span) -> TypedExpression {
    TypedExpression {
        kind: TypedExpressionKind::None,
        ty: XeType::Unknown,
        span: span.clone(),
    }
}

fn reject_wrong_type(value: &TypedExpression, wanted: &CheckedType, what: &str, span: &Span) -> XeResult<bool> {
    match wanted.accepts(value) {
        Some(false) => {
            let got = match &value.kind {
                TypedExpressionKind::None => "none".to_string(),
                TypedExpressionKind::Set(_) => "set".to_string(),
                TypedExpressionKind::Number(NumberLiteral::Float(number)) => number.to_string(),
                _ if value.ty == XeType::Void => "none".to_string(),
                _ => value.ty.name(),
            };
            Err(XeError::new(
                XeErrorKind::InvalidOperation(format!("{what} must be {}, got {got}", wanted.text)),
                Some(span.clone()),
            ))
        }
        verdict => Ok(verdict == Some(true)),
    }
}

fn parameter_checks(
    params: &[String],
    storage: &[XeType],
    types: &FieldTypes,
    display: &str,
    span: &Span,
) -> Vec<TypeCheck> {
    params
        .iter()
        .zip(storage)
        .zip(types)
        .filter(|((_, ty), _)| ty.is_dynamic())
        .filter_map(|((param, ty), wanted)| {
            let wanted = wanted.clone().filter(|wanted| !wanted.has(PlainType::Any))?;
            Some(TypeCheck {
                value: TypedExpression {
                    kind: TypedExpressionKind::Identifier(param.clone()),
                    ty: ty.clone(),
                    span: span.clone(),
                },
                wanted,
                what: parameter_label(param, display, false),
            })
        })
        .collect()
}

fn missing_return(wanted: &Arc<CheckedType>, display: &str, body: &[Statement], span: &Span) -> TypedStatement {
    let span = body.last().map_or(span, |statement| &statement.span).clone();
    TypedStatement {
        kind: TypedStatementKind::Return {
            value: Some(TypedExpression {
                ty: wanted.storage(),
                span: span.clone(),
                kind: TypedExpressionKind::Check(Box::new(TypeCheck {
                    value: none_value(&span),
                    wanted: wanted.clone(),
                    what: format!("the result of '{display}'"),
                })),
            }),
        },
        span,
    }
}

fn type_path(expression: &Expression) -> String {
    match &expression.kind {
        ExpressionKind::Identifier(name) => name.clone(),
        ExpressionKind::FieldAccess { object, field } => format!("{}.{field}", type_path(object)),
        _ => String::new(),
    }
}

fn unknown_type(name: &str, span: &Span) -> XeError {
    let meant = match name {
        "str" | "string" | "String" | "Text" | "char" => Some("text"),
        "bool" | "Boolean" | "Bool" => Some("boolean"),
        "dict" | "Map" | "object" => Some("map"),
        "array" | "List" | "tuple" => Some("list"),
        "integer" | "Int" => Some("int"),
        "double" | "Float" => Some("float"),
        "callable" | "Function" => Some("function"),
        "null" | "nil" | "void" => Some("none"),
        _ => None,
    };
    let message = match meant {
        Some(meant) => format!("unknown type '{name}'; use '{meant}'"),
        None => format!("unknown type '{name}'; a type is a struct, an enum, or a built-in type like int, text or list"),
    };
    XeError::new(XeErrorKind::InvalidOperation(message), Some(span.clone()))
}

fn collect_annotations<'a>(body: &'a [Statement], found: &mut Vec<(&'a String, &'a Option<TypeAnnotation>)>) {
    for statement in body {
        match &statement.kind {
            StatementKind::Assignment { name, annotation, .. } if annotation.is_some() => {
                found.push((name, annotation));
            }
            StatementKind::If { then_block, else_block, .. } => {
                collect_annotations(then_block, found);
                if let Some(block) = else_block {
                    collect_annotations(block, found);
                }
            }
            StatementKind::While { body, .. }
            | StatementKind::Repeat { body, .. }
            | StatementKind::For { body, .. } => collect_annotations(body, found),
            StatementKind::Try { body, handler, finally, .. } => {
                collect_annotations(body, found);
                for block in handler.iter().chain(finally) {
                    collect_annotations(block, found);
                }
            }
            StatementKind::Match { cases, .. } => {
                for case in cases {
                    collect_annotations(&case.body, found);
                }
            }
            _ => {}
        }
    }
}

fn type_mismatch(expected: &str, got: XeType, span: &Span) -> XeError {
    XeError::new(
        XeErrorKind::TypeMismatch {
            expected: expected.to_string(),
            got: got.name(),
        },
        Some(span.clone()),
    )
}

/// A function's return type: native when every path returns a value of the same type,
/// dynamic when paths disagree or may return `none`, and void when no value is returned.
fn infer_return_type(info: &ReturnInfo, always_returns: bool) -> XeType {
    let Some(first) = info.value_types.first() else {
        return XeType::Void;
    };
    let joined = info
        .value_types
        .iter()
        .try_fold(first.clone(), |joined, ty| joined.join(ty));
    match joined {
        Some(ty) if !info.has_bare_return && always_returns => ty,
        _ => XeType::Unknown,
    }
}

/// The native type a function would return if its dynamic return values (typically
/// recursive calls) turn out to have the same type as its native ones.
fn optimistic_return_type(info: &ReturnInfo, always_returns: bool) -> Option<XeType> {
    if info.has_bare_return || !always_returns {
        return None;
    }
    let mut native = info.value_types.iter().filter(|ty| **ty != XeType::Unknown);
    let first = native.next()?.clone();
    let joined = native.try_fold(first, |joined, ty| joined.join(ty))?;
    joined.is_scalar().then_some(joined)
}

fn check_unique_names(names: &[String], span: &Span) -> XeResult<()> {
    for (i, name) in names.iter().enumerate() {
        if names[..i].contains(name) {
            return Err(XeError::new(
                XeErrorKind::DuplicateParameter(name.clone()),
                Some(span.clone()),
            ));
        }
    }
    Ok(())
}

/// Names assigned by top-level code (including inside blocks), excluding loop variables
/// inside their own loop. Mirrors the linker's notion of module-level variables.
fn collect_top_level_targets(statement: &Statement, targets: &mut Vec<String>) {
    match &statement.kind {
        StatementKind::Assignment { name, .. } => targets.push(name.clone()),
        StatementKind::Unpack { targets: items, .. } => targets.extend(unpack_names(items)),
        StatementKind::Try {
            body,
            catch_variable,
            handler,
            finally,
        } => {
            for s in body {
                collect_top_level_targets(s, targets);
            }
            targets.extend(catch_variable.iter().cloned());
            for s in handler.iter().chain(finally).flatten() {
                collect_top_level_targets(s, targets);
            }
        }
        StatementKind::If {
            then_block,
            else_block,
            ..
        } => {
            for s in then_block {
                collect_top_level_targets(s, targets);
            }
            if let Some(else_block) = else_block {
                for s in else_block {
                    collect_top_level_targets(s, targets);
                }
            }
        }
        StatementKind::For { variables, body, .. } => {
            let mut inner = Vec::new();
            for s in body {
                collect_top_level_targets(s, &mut inner);
            }
            targets.extend(inner.into_iter().filter(|name| !variables.contains(name)));
        }
        StatementKind::While { body, .. } | StatementKind::Repeat { body, .. } => {
            for s in body {
                collect_top_level_targets(s, targets);
            }
        }
        StatementKind::Match { cases, .. } => {
            for case in cases {
                case.pattern.capture_names(targets);
                for s in &case.body {
                    collect_top_level_targets(s, targets);
                }
            }
        }
        _ => {}
    }
}

fn collect_global_names(statements: &[Statement], names: &mut Vec<String>) {
    for statement in statements {
        match &statement.kind {
            StatementKind::Global { names: declared } => names.extend(declared.iter().cloned()),
            StatementKind::If {
                then_block,
                else_block,
                ..
            } => {
                collect_global_names(then_block, names);
                if let Some(else_block) = else_block {
                    collect_global_names(else_block, names);
                }
            }
            StatementKind::Try {
                body,
                handler,
                finally,
                ..
            } => {
                collect_global_names(body, names);
                for block in handler.iter().chain(finally) {
                    collect_global_names(block, names);
                }
            }
            StatementKind::While { body, .. }
            | StatementKind::Repeat { body, .. }
            | StatementKind::For { body, .. }
            | StatementKind::FunctionDef { body, .. } => collect_global_names(body, names),
            StatementKind::Match { cases, .. } => {
                for case in cases {
                    collect_global_names(&case.body, names);
                }
            }
            _ => {}
        }
    }
}

fn collect_local_names(statements: &[Statement], names: &mut Vec<String>, nonlocals: &mut Vec<String>) {
    fn add(name: &String, names: &mut Vec<String>) {
        if !names.contains(name) {
            names.push(name.clone());
        }
    }
    for statement in statements {
        match &statement.kind {
            StatementKind::Assignment { name, .. } | StatementKind::FunctionDef { name, .. } => add(name, names),
            StatementKind::Unpack { targets, .. } => {
                for name in unpack_names(targets) {
                    add(&name, names);
                }
            }
            StatementKind::Nonlocal { names: declared } => nonlocals.extend(declared.iter().cloned()),
            StatementKind::If {
                then_block,
                else_block,
                ..
            } => {
                collect_local_names(then_block, names, nonlocals);
                if let Some(else_block) = else_block {
                    collect_local_names(else_block, names, nonlocals);
                }
            }
            StatementKind::Try {
                body,
                catch_variable,
                handler,
                finally,
            } => {
                collect_local_names(body, names, nonlocals);
                if let Some(name) = catch_variable {
                    add(name, names);
                }
                for block in handler.iter().chain(finally.iter()) {
                    collect_local_names(block, names, nonlocals);
                }
            }
            StatementKind::Match { cases, .. } => {
                for case in cases {
                    let mut captured = Vec::new();
                    case.pattern.capture_names(&mut captured);
                    for name in &captured {
                        add(name, names);
                    }
                    collect_local_names(&case.body, names, nonlocals);
                }
            }
            StatementKind::While { body, .. }
            | StatementKind::Repeat { body, .. }
            | StatementKind::For { body, .. } => collect_local_names(body, names, nonlocals),
            _ => {}
        }
    }
}

fn bool_as_int(value: TypedExpression) -> TypedExpression {
    if value.ty != XeType::Boolean {
        return value;
    }
    let span = value.span.clone();
    let int = |n: i64| TypedExpression {
        kind: TypedExpressionKind::Number(NumberLiteral::Int(n)),
        ty: XeType::Int,
        span: span.clone(),
    };
    TypedExpression {
        kind: TypedExpressionKind::Conditional {
            condition: Box::new(value),
            then_value: Box::new(int(1)),
            else_value: Box::new(int(0)),
        },
        ty: XeType::Int,
        span: span.clone(),
    }
}

fn functions_defined_once(body: &[Statement]) -> HashSet<String> {
    fn walk(
        statements: &[Statement],
        in_loop: bool,
        defs: &mut HashMap<String, usize>,
        reassigned: &mut HashSet<String>,
    ) {
        for statement in statements {
            match &statement.kind {
                StatementKind::FunctionDef { name, body, .. } => {
                    *defs.entry(name.clone()).or_default() += 1;
                    if in_loop {
                        reassigned.insert(name.clone());
                    }
                    let mut declared = Vec::new();
                    nonlocal_names_deep(body, &mut declared);
                    reassigned.extend(declared);
                }
                StatementKind::Assignment { name, .. } | StatementKind::Const { name, .. } => {
                    reassigned.insert(name.clone());
                }
                StatementKind::Unpack { targets, .. } => reassigned.extend(unpack_names(targets)),
                StatementKind::For { variables, body, .. } => {
                    reassigned.extend(variables.iter().cloned());
                    walk(body, true, defs, reassigned);
                }
                StatementKind::While { body, .. } | StatementKind::Repeat { body, .. } => {
                    walk(body, true, defs, reassigned);
                }
                StatementKind::If {
                    then_block,
                    else_block,
                    ..
                } => {
                    walk(then_block, in_loop, defs, reassigned);
                    if let Some(else_block) = else_block {
                        walk(else_block, in_loop, defs, reassigned);
                    }
                }
                StatementKind::Try {
                    body,
                    catch_variable,
                    handler,
                    finally,
                } => {
                    if let Some(name) = catch_variable {
                        reassigned.insert(name.clone());
                    }
                    walk(body, in_loop, defs, reassigned);
                    for block in handler.iter().chain(finally.iter()) {
                        walk(block, in_loop, defs, reassigned);
                    }
                }
                StatementKind::Match { cases, .. } => {
                    for case in cases {
                        let mut captured = Vec::new();
                        case.pattern.capture_names(&mut captured);
                        reassigned.extend(captured);
                        walk(&case.body, in_loop, defs, reassigned);
                    }
                }
                StatementKind::Nonlocal { names } | StatementKind::Global { names } => {
                    reassigned.extend(names.iter().cloned());
                }
                _ => {}
            }
        }
    }
    let mut defs = HashMap::new();
    let mut reassigned = HashSet::new();
    walk(body, false, &mut defs, &mut reassigned);
    defs.into_iter()
        .filter(|(name, count)| *count == 1 && !reassigned.contains(name))
        .map(|(name, _)| name)
        .collect()
}

fn nonlocal_names_deep(statements: &[Statement], names: &mut Vec<String>) {
    for statement in statements {
        match &statement.kind {
            StatementKind::Nonlocal { names: declared } => names.extend(declared.iter().cloned()),
            StatementKind::FunctionDef { body, .. }
            | StatementKind::While { body, .. }
            | StatementKind::Repeat { body, .. }
            | StatementKind::For { body, .. } => nonlocal_names_deep(body, names),
            StatementKind::If {
                then_block,
                else_block,
                ..
            } => {
                nonlocal_names_deep(then_block, names);
                if let Some(else_block) = else_block {
                    nonlocal_names_deep(else_block, names);
                }
            }
            StatementKind::Try {
                body,
                handler,
                finally,
                ..
            } => {
                nonlocal_names_deep(body, names);
                for block in handler.iter().chain(finally.iter()) {
                    nonlocal_names_deep(block, names);
                }
            }
            StatementKind::Match { cases, .. } => {
                for case in cases {
                    nonlocal_names_deep(&case.body, names);
                }
            }
            _ => {}
        }
    }
}

fn sorted(names: HashSet<String>) -> Vec<String> {
    let mut names: Vec<String> = names.into_iter().collect();
    names.sort();
    names
}

fn check_regex_order(builtin: Builtin, name: &str, args: &[TypedExpression]) -> XeResult<()> {
    let regex = matches!(
        builtin,
        Builtin::RegexTest | Builtin::RegexFind | Builtin::RegexFindAll | Builtin::RegexReplace | Builtin::RegexSplit
    );
    let [first, second, ..] = args else {
        return Ok(());
    };
    let TypedExpressionKind::String(literal) = &first.kind else {
        return Ok(());
    };
    if !regex || matches!(second.kind, TypedExpressionKind::String(_)) || !looks_like_pattern(literal) {
        return Ok(());
    }
    let rest = if builtin == Builtin::RegexReplace { ", replacement" } else { "" };
    Err(XeError::new(
        XeErrorKind::InvalidOperation(format!(
            "{name}() takes the text first and the pattern second, but the first argument looks like a pattern; write {name}(text, {literal:?}{rest}), or put the text in a variable first if it is meant literally"
        )),
        Some(first.span.clone()),
    ))
}

fn looks_like_pattern(text: &str) -> bool {
    let chars: Vec<char> = text.chars().collect();
    chars.windows(2).any(|pair| match pair {
        ['\\', c] => "dDwWsSbB".contains(*c),
        ['(', '?'] => true,
        ['.', c] => "+*".contains(*c),
        [']' | ')', c] => "+*?{".contains(*c),
        _ => false,
    })
}
