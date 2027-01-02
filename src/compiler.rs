use std::collections::{HashMap, HashSet};
use std::fs;
use std::path::{Path, PathBuf};

use crate::ast::*;
use crate::codegen::CodeGenerator;
use crate::error::{Span, XeError, XeErrorKind};
use crate::foreign::Generated;
use crate::lexer::Lexer;
use crate::parser::Parser;

pub struct CompilationFailure {
    pub errors: Vec<ReportedError>,
    sources: HashMap<String, String>,
}

impl CompilationFailure {
    pub fn source_of(&self, error: &XeError) -> Option<&str> {
        let file = error.span.as_ref()?.source_name.as_ref()?;
        self.sources.get(&**file).map(String::as_str)
    }
}

pub struct ReportedError {
    pub error: XeError,
    pub also_on: Vec<usize>,
}

#[derive(Clone)]
struct ResolvedImport {
    module_id: usize,
    kind: ResolvedImportKind,
    span: Span,
}

#[derive(Clone)]
enum ResolvedImportKind {
    /// `import a.b` (binding "a.b") or `import a.b as c` (binding "c").
    Module(String),
    /// `from m import x as y`: (imported name, local name)
    Names(Vec<(String, String)>),
}

struct ModuleRecord {
    id: usize,
    path: PathBuf,
    program: Program,
    /// Every module-level name (functions, structs and variables) and its linked symbol.
    exports: HashMap<String, String>,
    imports: Vec<ResolvedImport>,
}

/// The names visible in a module through its imports.
struct ImportScope {
    /// `from m import x as y`: local name -> linked symbol
    names: HashMap<String, String>,
    /// `import m` bindings: binding path ("m", "a.b" or an alias) -> module id
    modules: HashMap<String, usize>,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum CompileMode {
    Program,
    Tests,
    Debug,
}

pub struct CompiledProgram {
    pub code: Generated,
    pub tests: Vec<String>,
    pub stops: Vec<Option<(PathBuf, usize)>>,
}

pub const TEST_BLOCK_VARIABLE: &str = "XE_TEST_BLOCK";
pub const TEST_DONE_EXIT_CODE: i32 = 86;
pub const TEST_DONE_VARIABLE: &str = "XE_TEST_DONE";
pub const MAIN_RAN: &str = "0main_ran";

pub fn compile_path(entry_path: &Path, mode: CompileMode) -> Result<CompiledProgram, Box<CompilationFailure>> {
    let mut compiler = ModuleCompiler::new(mode == CompileMode::Tests);
    let entry_id = compiler
        .load_entry_module(entry_path)
        .map_err(|error| Box::new(compiler.failure_for_error(error)))?;

    let (linked_program, tests) = compiler
        .link_program(entry_id, mode)
        .map_err(|error| Box::new(compiler.failure_for_error(error)))?;

    let typed_program = crate::semantic::analyze_program(&linked_program).map_err(|error| {
        let check = std::panic::AssertUnwindSafe(|| crate::semantic::check_program(&linked_program).1);
        let others = std::panic::catch_unwind(check).unwrap_or_default();
        Box::new(compiler.failure_for_errors(error, others))
    })?;

    let mut codegen = CodeGenerator::new(compiler.sources.clone());
    codegen.debug = mode == CompileMode::Debug;
    let code = codegen.generate(&typed_program);
    Ok(CompiledProgram {
        code: Generated {
            code,
            files: codegen.rust_files,
            entry: entry_path.to_path_buf(),
        },
        tests,
        stops: codegen.stops,
    })
}

pub fn check_path(
    entry_path: &Path,
    overlay: HashMap<PathBuf, String>,
) -> (Option<crate::ast::TypedProgram>, Vec<XeError>) {
    let mut compiler = ModuleCompiler::new(true);
    compiler.overlay = overlay;
    let linked = compiler
        .load_entry_module(entry_path)
        .and_then(|entry_id| compiler.link_program(entry_id, CompileMode::Tests));
    match linked {
        Ok((program, _)) => crate::semantic::check_program(&program),
        Err(error) => (None, vec![error]),
    }
}

struct ModuleCompiler {
    overlay: HashMap<PathBuf, String>,
    next_module_id: usize,
    modules: HashMap<usize, ModuleRecord>,
    module_ids_by_path: HashMap<PathBuf, usize>,
    loading_stack: Vec<PathBuf>,
    sources: HashMap<String, String>,
    /// Linked symbols of every module-level variable (as opposed to functions and structs).
    variable_symbols: HashSet<String>,
    const_symbols: HashSet<String>,
    nested_structs: HashMap<String, HashMap<String, String>>,
    links_tests: bool,
}

/// Everything name resolution needs while rewriting one module.
struct Resolver<'a> {
    module: &'a ModuleRecord,
    imports: &'a ImportScope,
}

impl ModuleCompiler {
    fn new(links_tests: bool) -> Self {
        Self {
            overlay: HashMap::new(),
            next_module_id: 0,
            modules: HashMap::new(),
            module_ids_by_path: HashMap::new(),
            loading_stack: Vec::new(),
            sources: HashMap::new(),
            variable_symbols: HashSet::new(),
            const_symbols: HashSet::new(),
            nested_structs: HashMap::new(),
            links_tests,
        }
    }

    fn locate(&self, path: &Path) -> std::io::Result<PathBuf> {
        fs::canonicalize(path).or_else(|error| match self.overlay.contains_key(path) {
            true => Ok(path.to_path_buf()),
            false => Err(error),
        })
    }

    fn is_module(&self, path: &Path) -> bool {
        path.is_file() || self.overlay.contains_key(path)
    }

    fn load_entry_module(&mut self, entry_path: &Path) -> Result<usize, XeError> {
        let canonical = self.locate(entry_path).map_err(|error| {
            XeError::new(
                XeErrorKind::IoError(format!("{}: {}", entry_path.display(), error)),
                None,
            )
        })?;

        self.load_module(&canonical, None)
    }

    fn load_module(&mut self, path: &Path, import_span: Option<&Span>) -> Result<usize, XeError> {
        let canonical = self
            .locate(path)
            .map_err(|error| XeError::new(XeErrorKind::IoError(error.to_string()), None))?;

        if let Some(module_id) = self.module_ids_by_path.get(&canonical) {
            return Ok(*module_id);
        }

        if let Some(position) = self
            .loading_stack
            .iter()
            .position(|current| current == &canonical)
        {
            let cycle = self.loading_stack[position..]
                .iter()
                .chain(std::iter::once(&canonical))
                .map(|item| item.display().to_string())
                .collect::<Vec<_>>()
                .join(" -> ");
            return Err(XeError::new(
                XeErrorKind::CircularImport(cycle),
                import_span.cloned(),
            ));
        }

        let source_name = canonical.display().to_string();
        let source = match self.overlay.get(&canonical) {
            Some(text) => Ok(text.clone()),
            None => fs::read_to_string(&canonical),
        }
        .map_err(|error| {
            XeError::new(
                XeErrorKind::IoError(format!("{source_name}: {error}")),
                None,
            )
        })?;
        // Recorded before parsing so syntax errors can show the offending line.
        self.sources.insert(source_name.clone(), source.clone());

        let with_tests = self.links_tests && self.loading_stack.is_empty();
        self.loading_stack.push(canonical.clone());

        let result = (|| -> Result<ModuleRecord, XeError> {
            let mut program = self.parse_program(&source, &source_name)?;
            crate::nesting::hoist_nested_structs(&mut program, with_tests)?;
            validate_import_placement(&program)?;
            for statement in &program.statements {
                validate_nesting(statement, Nesting::TopLevel)?;
            }

            let module_id = self.allocate_module_id();
            let (exports, variables, consts) = collect_exports(module_id, &program, with_tests)?;
            for name in &consts {
                self.const_symbols.insert(exports[name].clone());
            }
            for variable in &variables {
                self.variable_symbols.insert(exports[variable].clone());
            }
            for statement in &program.statements {
                if let StatementKind::StructDef { name, .. } = &statement.kind
                    && let Some((outer, inner)) = name.rsplit_once('.')
                {
                    self.nested_structs
                        .entry(exports[outer].clone())
                        .or_default()
                        .insert(inner.to_string(), exports[name].clone());
                }
            }
            let imports = self.resolve_imports(&canonical, &program)?;

            Ok(ModuleRecord {
                id: module_id,
                path: canonical.clone(),
                program,
                exports,
                imports,
            })
        })();

        self.loading_stack.pop();

        let module = result?;
        let module_id = module.id;
        self.module_ids_by_path.insert(module.path.clone(), module_id);
        self.modules.insert(module_id, module);

        Ok(module_id)
    }

    fn parse_program(&self, source: &str, source_name: &str) -> Result<Program, XeError> {
        let mut lexer = Lexer::new_with_source(source, Some(source_name.to_string()));
        let tokens = lexer.tokenize()?;

        let mut parser = Parser::new(tokens);
        parser.parse()
    }

    fn resolve_imports(
        &mut self,
        module_path: &Path,
        program: &Program,
    ) -> Result<Vec<ResolvedImport>, XeError> {
        let module_dir = module_path.parent().unwrap_or_else(|| Path::new("."));
        let mut imports = Vec::new();

        for statement in &program.statements {
            let (module, kind) = match &statement.kind {
                StatementKind::Import { module, alias } => (
                    module,
                    ResolvedImportKind::Module(alias.clone().unwrap_or_else(|| module.as_string())),
                ),
                StatementKind::FromImport { module, names } => {
                    (module, ResolvedImportKind::Names(names.clone()))
                }
                _ => continue,
            };
            let dependency_path = self.resolve_module_path(module_dir, module, &statement.span)?;
            let dependency_id = self.load_module(&dependency_path, Some(&statement.span))?;
            imports.push(ResolvedImport {
                module_id: dependency_id,
                kind,
                span: statement.span.clone(),
            });
        }

        Ok(imports)
    }

    fn resolve_module_path(
        &self,
        base_dir: &Path,
        module: &ModulePath,
        span: &Span,
    ) -> Result<PathBuf, XeError> {
        let mut base_path = base_dir.to_path_buf();
        for segment in &module.segments {
            base_path.push(segment);
        }

        let file_candidate = base_path.with_extension("xe");
        if self.is_module(&file_candidate) {
            return Ok(file_candidate);
        }

        let index_candidate = base_path.join("index.xe");
        if self.is_module(&index_candidate) {
            return Ok(index_candidate);
        }

        Err(XeError::new(
            XeErrorKind::ModuleNotFound(module.as_string()),
            Some(span.clone()),
        ))
    }

    fn link_program(&self, entry_id: usize, mode: CompileMode) -> Result<(Program, Vec<String>), XeError> {
        let mut statements = Vec::new();
        let mut tests: Vec<(String, String)> = Vec::new();
        let mut module_ids = self.modules.keys().copied().collect::<Vec<_>>();
        module_ids.sort_unstable();

        // 1. Collect all function and struct definitions from all modules
        for module_id in &module_ids {
            let module = &self.modules[module_id];
            let imports = self.build_import_scope(module)?;
            let resolver = Resolver {
                module,
                imports: &imports,
            };

            for statement in &module.program.statements {
                let kind = match &statement.kind {
                    StatementKind::FunctionDef { name, .. } => {
                        self.rewrite_function_def(statement, module.exports[name].clone(), &resolver)?
                    }
                    StatementKind::StructDef {
                        name,
                        fields,
                        types,
                        defaults,
                        methods,
                    } => StatementKind::StructDef {
                        name: module.exports[name].clone(),
                        fields: fields.clone(),
                        types: self.rewrite_types(types, &resolver)?,
                        defaults: self.rewrite_defaults(defaults, &resolver)?,
                        methods: methods
                            .iter()
                            .map(|method| {
                                let StatementKind::FunctionDef { name, .. } = &method.kind else {
                                    unreachable!("struct methods are function definitions");
                                };
                                Ok(Statement {
                                    kind: self.rewrite_function_def(method, name.clone(), &resolver)?,
                                    span: method.span.clone(),
                                })
                            })
                            .collect::<Result<_, XeError>>()?,
                    },
                    StatementKind::Test { name, body } if mode == CompileMode::Tests && *module_id == entry_id => {
                        if tests.iter().any(|(existing, _)| existing == name) {
                            return Err(XeError::new(
                                XeErrorKind::Syntax(format!("duplicate test name \"{name}\"")),
                                Some(statement.span.clone()),
                            ));
                        }
                        let symbol = format!("xe_t{}_{}", entry_id, tests.len());
                        let function = Statement {
                            kind: StatementKind::FunctionDef {
                                name: format!("test \"{name}\""),
                                params: Vec::new(),
                                defaults: Vec::new(),
                                variadic: false,
                                types: Signature::default(),
                                body: body.clone(),
                            },
                            span: statement.span.clone(),
                        };
                        tests.push((name.clone(), symbol.clone()));
                        self.rewrite_function_def(&function, symbol, &resolver)?
                    }
                    StatementKind::EnumDef {
                        name,
                        variants,
                        methods,
                    } => StatementKind::EnumDef {
                        name: module.exports[name].clone(),
                        variants: variants
                            .iter()
                            .map(|variant| {
                                Ok(EnumVariant {
                                    types: self.rewrite_types(&variant.types, &resolver)?,
                                    ..variant.clone()
                                })
                            })
                            .collect::<Result<_, XeError>>()?,
                        methods: methods
                            .iter()
                            .map(|method| {
                                let StatementKind::FunctionDef { name, .. } = &method.kind else {
                                    unreachable!("enum methods are function definitions");
                                };
                                Ok(Statement {
                                    kind: self.rewrite_function_def(method, name.clone(), &resolver)?,
                                    span: method.span.clone(),
                                })
                            })
                            .collect::<Result<_, XeError>>()?,
                    },
                    StatementKind::Rust { .. } => statement.kind.clone(),
                    _ => continue,
                };
                statements.push(Statement {
                    kind,
                    span: statement.span.clone(),
                });
            }
        }

        // 2. Top-level code of every module in dependency order, the entry module last
        let top_level_start = statements.len();
        let mut order = self.initialization_order(entry_id);
        order.push(entry_id);
        for module_id in order {
            let module = &self.modules[&module_id];
            let imports = self.build_import_scope(module)?;
            let resolver = Resolver {
                module,
                imports: &imports,
            };
            let mut scopes = vec![HashSet::new()];
            for statement in &module.program.statements {
                if matches!(
                    statement.kind,
                    StatementKind::Import { .. }
                        | StatementKind::FromImport { .. }
                        | StatementKind::FunctionDef { .. }
                        | StatementKind::StructDef { .. }
                        | StatementKind::Test { .. }
                        | StatementKind::EnumDef { .. }
                        | StatementKind::Rust { .. }
                ) {
                    continue;
                }
                statements.push(self.rewrite_statement(statement, &resolver, &mut scopes, None)?);
            }
        }

        let entry = &self.modules[&entry_id];
        let end = entry
            .program
            .statements
            .last()
            .map(|statement| statement.span.clone())
            .unwrap_or_else(|| Span::new(1, 1));
        let call = |name: String, args: Vec<Expression>| Expression {
            kind: ExpressionKind::FunctionCall { name, args },
            span: end.clone(),
        };
        match mode {
            CompileMode::Program | CompileMode::Debug => {
                if let Some(main) = entry_main(&entry.program)? {
                    let symbol = &entry.exports[main];
                    let statement = |kind: StatementKind| Statement { kind, span: end.clone() };
                    let flag = |value: bool| {
                        statement(StatementKind::Assignment {
                            name: MAIN_RAN.to_string(),
                            annotation: None,
                            value: Expression {
                                kind: ExpressionKind::Boolean(value),
                                span: end.clone(),
                            },
                        })
                    };
                    for linked in &mut statements[..top_level_start] {
                        if let StatementKind::FunctionDef { name, body, .. } = &mut linked.kind
                            && name == symbol
                        {
                            body.splice(
                                0..0,
                                [
                                    statement(StatementKind::Global {
                                        names: vec![MAIN_RAN.to_string()],
                                    }),
                                    flag(true),
                                ],
                            );
                        }
                    }
                    statements.insert(top_level_start, flag(false));
                    statements.push(statement(StatementKind::If {
                        condition: Expression {
                            kind: ExpressionKind::UnaryOp {
                                op: UnaryOperator::Not,
                                operand: Box::new(Expression {
                                    kind: ExpressionKind::Identifier(MAIN_RAN.to_string()),
                                    span: end.clone(),
                                }),
                            },
                            span: end.clone(),
                        },
                        then_block: vec![statement(StatementKind::Expression(call(symbol.clone(), Vec::new())))],
                        else_block: None,
                    }));
                }
            }
            CompileMode::Tests => {
                for (index, (_, symbol)) in tests.iter().enumerate() {
                    let text = |value: String| Expression {
                        kind: ExpressionKind::String(value),
                        span: end.clone(),
                    };
                    let selected = call("env".to_string(), vec![text(TEST_BLOCK_VARIABLE.to_string())]);
                    statements.push(Statement {
                        kind: StatementKind::If {
                            condition: Expression {
                                kind: ExpressionKind::BinaryOp {
                                    left: Box::new(selected),
                                    op: BinaryOperator::Equal,
                                    right: Box::new(text(index.to_string())),
                                },
                                span: end.clone(),
                            },
                            then_block: vec![
                                Statement {
                                    kind: StatementKind::Expression(call(symbol.clone(), Vec::new())),
                                    span: end.clone(),
                                },
                                Statement {
                                    kind: StatementKind::Expression(call(
                                        "eprint".to_string(),
                                        vec![call("env".to_string(), vec![text(TEST_DONE_VARIABLE.to_string())])],
                                    )),
                                    span: end.clone(),
                                },
                                Statement {
                                    kind: StatementKind::Expression(call(
                                        "exit".to_string(),
                                        vec![Expression {
                                            kind: ExpressionKind::Number(NumberLiteral::Int(TEST_DONE_EXIT_CODE.into())),
                                            span: end.clone(),
                                        }],
                                    )),
                                    span: end.clone(),
                                },
                            ],
                            else_block: None,
                        },
                        span: end.clone(),
                    });
                }
            }
        }

        Ok((Program { statements }, tests.into_iter().map(|(name, _)| name).collect()))
    }

    fn build_import_scope(&self, module: &ModuleRecord) -> Result<ImportScope, XeError> {
        let mut scope = ImportScope {
            names: HashMap::new(),
            modules: HashMap::new(),
        };

        for import in &module.imports {
            let dependency = &self.modules[&import.module_id];
            match &import.kind {
                ResolvedImportKind::Module(binding) => {
                    let root = binding.split('.').next().unwrap_or(binding);
                    if module.exports.contains_key(root) {
                        return Err(XeError::new(
                            XeErrorKind::ImportNameConflict(root.to_string()),
                            Some(import.span.clone()),
                        ));
                    }
                    if scope.modules.insert(binding.clone(), import.module_id).is_some() {
                        return Err(XeError::new(
                            XeErrorKind::DuplicateImport(binding.clone()),
                            Some(import.span.clone()),
                        ));
                    }
                }
                ResolvedImportKind::Names(names) => {
                    for (name, local) in names {
                        let Some(symbol) = dependency.exports.get(name) else {
                            return Err(XeError::new(
                                XeErrorKind::ImportedNameNotFound {
                                    module: dependency.path.display().to_string(),
                                    name: name.clone(),
                                },
                                Some(import.span.clone()),
                            ));
                        };
                        if module.exports.contains_key(local) {
                            return Err(XeError::new(
                                XeErrorKind::ImportNameConflict(local.clone()),
                                Some(import.span.clone()),
                            ));
                        }
                        if scope.names.insert(local.clone(), symbol.clone()).is_some() {
                            return Err(XeError::new(
                                XeErrorKind::DuplicateImport(local.clone()),
                                Some(import.span.clone()),
                            ));
                        }
                    }
                }
            }
        }

        for binding in scope.modules.keys() {
            let root = binding.split('.').next().unwrap_or(binding);
            if scope.names.contains_key(root) {
                return Err(XeError::new(
                    XeErrorKind::ImportNameConflict(root.to_string()),
                    None,
                ));
            }
        }

        Ok(scope)
    }

    fn rewrite_statement_block(
        &self,
        statements: &[Statement],
        resolver: &Resolver,
        scopes: &mut Vec<HashSet<String>>,
        ctx: Option<&FunctionContext>,
    ) -> Result<Vec<Statement>, XeError> {
        statements
            .iter()
            .map(|statement| self.rewrite_statement(statement, resolver, scopes, ctx))
            .collect()
    }

    /// Resolves a module-level name (own export or `from` import) to its linked symbol.
    fn check_not_constant(
        &self,
        name: &str,
        resolver: &Resolver,
        scopes: &[HashSet<String>],
        span: &Span,
    ) -> Result<(), XeError> {
        if is_in_local_scope(scopes, name) {
            return Ok(());
        }
        match self.module_symbol(name, resolver) {
            Some(symbol) => self.check_symbol_not_constant(&symbol, name, span),
            None => Ok(()),
        }
    }

    fn check_symbol_not_constant(&self, symbol: &str, name: &str, span: &Span) -> Result<(), XeError> {
        if self.const_symbols.contains(symbol) {
            return Err(XeError::new(
                XeErrorKind::InvalidAssignmentTarget(format!("cannot assign to constant '{name}'")),
                Some(span.clone()),
            ));
        }
        Ok(())
    }

    fn module_symbol(&self, name: &str, resolver: &Resolver) -> Option<String> {
        resolver
            .module
            .exports
            .get(name)
            .or_else(|| resolver.imports.names.get(name))
            .cloned()
    }

    fn rewrite_defaults(&self, defaults: &[Expression], resolver: &Resolver) -> Result<Vec<Expression>, XeError> {
        self.rewrite_expressions(defaults, resolver, &[HashSet::new()], None)
    }

    fn rewrite_function_def(
        &self,
        statement: &Statement,
        linked_name: String,
        resolver: &Resolver,
    ) -> Result<StatementKind, XeError> {
        let StatementKind::FunctionDef {
            name,
            params,
            defaults,
            variadic,
            types,
            body,
        } = &statement.kind
        else {
            unreachable!("rewrite_function_def called on a non-function statement");
        };

        let ctx = FunctionContext::new(name, params, body, HashSet::new(), 1, &statement.span)?;
        let defaults = self.rewrite_defaults(defaults, resolver)?;
        let mut scopes = vec![HashSet::new(), params.iter().cloned().collect()];
        let rewritten_body = self.rewrite_statement_block(body, resolver, &mut scopes, Some(&ctx))?;

        Ok(StatementKind::FunctionDef {
            name: linked_name,
            params: params.clone(),
            defaults,
            variadic: *variadic,
            types: self.rewrite_signature(types, resolver)?,
            body: rewritten_body,
        })
    }

    /// The linked name for an assignment target or catch variable.
    fn resolve_target(
        &self,
        name: &str,
        resolver: &Resolver,
        scopes: &mut [HashSet<String>],
        ctx: Option<&FunctionContext>,
    ) -> String {
        match ctx {
            Some(ctx) if ctx.globals.contains(name) => self
                .module_symbol(name, resolver)
                .unwrap_or_else(|| name.to_string()),
            Some(_) => {
                if !is_in_local_scope(scopes, name) {
                    scopes.last_mut().unwrap().insert(name.to_string());
                }
                name.to_string()
            }
            None => {
                if is_in_local_scope(scopes, name) {
                    name.to_string()
                } else {
                    self.module_symbol(name, resolver)
                        .unwrap_or_else(|| name.to_string())
                }
            }
        }
    }

    /// The linked name for a read of `name` (a variable, a function, or a builtin).
    fn resolve_read(
        &self,
        name: &str,
        span: &Span,
        resolver: &Resolver,
        scopes: &[HashSet<String>],
        ctx: Option<&FunctionContext>,
    ) -> Result<String, XeError> {
        let base = ctx.map_or(1, |ctx| ctx.scope_base).min(scopes.len());
        if scopes[base..].iter().any(|scope| scope.contains(name)) {
            return Ok(name.to_string());
        }
        if let Some(ctx) = ctx {
            if ctx.globals.contains(name) {
                return Ok(self
                    .module_symbol(name, resolver)
                    .unwrap_or_else(|| name.to_string()));
            }
            if ctx.nonlocals.contains(name)
                || ctx.enclosing.contains(name)
                || is_in_local_scope(&scopes[..base], name)
            {
                return Ok(name.to_string());
            }
            if ctx.assigned.contains(name) {
                // Assigned somewhere in this function, so the name is local everywhere in it.
                let is_module_variable = self
                    .module_symbol(name, resolver)
                    .is_some_and(|symbol| self.variable_symbols.contains(&symbol));
                if is_module_variable {
                    return Err(XeError::new(
                        XeErrorKind::LocalUsedBeforeAssignment(name.to_string()),
                        Some(span.clone()),
                    ));
                }
                return Ok(name.to_string());
            }
        }
        if let Some(symbol) = self.module_symbol(name, resolver) {
            return Ok(symbol);
        }
        if resolver
            .imports
            .modules
            .keys()
            .any(|binding| binding.split('.').next() == Some(name))
        {
            return Err(XeError::new(
                XeErrorKind::ModuleUsedAsValue(name.to_string()),
                Some(span.clone()),
            ));
        }
        Ok(name.to_string())
    }

    /// The linked name for `object.method(...)` called as a function: a function of
    /// this module, an imported function, or a builtin. Variables are not methods.
    fn resolve_method(&self, method: &str, resolver: &Resolver) -> Option<String> {
        self.module_symbol(method, resolver)
            .filter(|symbol| !self.variable_symbols.contains(symbol))
    }

    /// If `expression` is `module.member` (possibly followed by more fields), returns the
    /// module id, the member name and the remaining field names.
    fn split_module_access<'e>(
        &self,
        expression: &'e Expression,
        resolver: &Resolver,
        scopes: &[HashSet<String>],
    ) -> Option<(usize, Vec<&'e str>)> {
        let mut chain = Vec::new();
        let mut current = expression;
        loop {
            match &current.kind {
                ExpressionKind::FieldAccess { object, field } => {
                    chain.push(field.as_str());
                    current = object;
                }
                ExpressionKind::Identifier(root) => {
                    chain.push(root.as_str());
                    break;
                }
                _ => return None,
            }
        }
        chain.reverse();

        let root = chain[0];
        if is_in_local_scope(scopes, root) || self.module_symbol(root, resolver).is_some() {
            return None;
        }
        // Longest binding first, so `import a.b` wins over `import a` for `a.b.x`.
        (1..=chain.len()).rev().find_map(|length| {
            let binding = chain[..length].join(".");
            resolver
                .imports
                .modules
                .get(&binding)
                .map(|module_id| (*module_id, chain[length..].to_vec()))
        })
    }

    fn module_member_symbol(
        &self,
        module_id: usize,
        member: &str,
        span: &Span,
    ) -> Result<String, XeError> {
        let dependency = &self.modules[&module_id];
        dependency.exports.get(member).cloned().ok_or_else(|| {
            XeError::new(
                XeErrorKind::ImportedNameNotFound {
                    module: dependency.path.display().to_string(),
                    name: member.to_string(),
                },
                Some(span.clone()),
            )
        })
    }

    /// Rewrites `module.member.rest...` into the member's symbol followed by field accesses.
    fn rewrite_module_access(
        &self,
        expression: &Expression,
        resolver: &Resolver,
        scopes: &[HashSet<String>],
    ) -> Result<Option<Expression>, XeError> {
        let Some((module_id, rest)) = self.split_module_access(expression, resolver, scopes) else {
            return Ok(None);
        };
        let span = &expression.span;
        let Some((member, fields)) = rest.split_first() else {
            return Err(XeError::new(
                XeErrorKind::ModuleUsedAsValue(expression_path(expression)),
                Some(span.clone()),
            ));
        };
        let mut result = Expression {
            kind: ExpressionKind::Identifier(self.module_member_symbol(module_id, member, span)?),
            span: span.clone(),
        };
        for field in fields {
            result = Expression {
                kind: ExpressionKind::FieldAccess {
                    object: Box::new(result),
                    field: field.to_string(),
                },
                span: span.clone(),
            };
        }
        Ok(Some(result))
    }

    fn nested_struct_symbol(&self, object: &Expression, member: &str) -> Option<String> {
        let ExpressionKind::Identifier(symbol) = &object.kind else {
            return None;
        };
        self.nested_structs.get(symbol)?.get(member).cloned()
    }

    fn nested_struct_access(&self, expression: Expression) -> Expression {
        let Expression { kind, span } = expression;
        match kind {
            ExpressionKind::FieldAccess { object, field } => {
                let object = self.nested_struct_access(*object);
                match self.nested_struct_symbol(&object, &field) {
                    Some(symbol) => Expression {
                        kind: ExpressionKind::Identifier(symbol),
                        span,
                    },
                    None => Expression {
                        kind: ExpressionKind::FieldAccess {
                            object: Box::new(object),
                            field,
                        },
                        span,
                    },
                }
            }
            kind => Expression { kind, span },
        }
    }

    fn rewrite_statement(
        &self,
        statement: &Statement,
        resolver: &Resolver,
        scopes: &mut Vec<HashSet<String>>,
        ctx: Option<&FunctionContext>,
    ) -> Result<Statement, XeError> {
        let kind = match &statement.kind {
            StatementKind::Import { .. } | StatementKind::FromImport { .. } | StatementKind::Rust { .. } => {
                statement.kind.clone()
            }
            StatementKind::Nonlocal { .. } => {
                if ctx.is_none() {
                    return Err(XeError::new(
                        XeErrorKind::InvalidGlobal(
                            "'nonlocal' can only be used inside a function".to_string(),
                        ),
                        Some(statement.span.clone()),
                    ));
                }
                statement.kind.clone()
            }
            StatementKind::Global { names } => {
                if ctx.is_none() {
                    return Err(XeError::new(
                        XeErrorKind::GlobalOutsideFunction,
                        Some(statement.span.clone()),
                    ));
                }
                StatementKind::Global {
                    names: names
                        .iter()
                        .map(|name| {
                            self.module_symbol(name, resolver)
                                .unwrap_or_else(|| name.clone())
                        })
                        .collect(),
                }
            }
            StatementKind::Assignment { name, value, annotation } => {
                self.check_not_constant(name, resolver, scopes, &statement.span)?;
                let value = self.rewrite_expression(value, resolver, scopes, ctx)?;
                StatementKind::Assignment {
                    name: self.resolve_target(name, resolver, scopes, ctx),
                    value,
                    annotation: self.rewrite_type(annotation, resolver)?,
                }
            }
            StatementKind::Const { name, value, annotation } => {
                let value = self.rewrite_expression(value, resolver, scopes, ctx)?;
                StatementKind::Assignment {
                    name: self.resolve_target(name, resolver, scopes, ctx),
                    value,
                    annotation: self.rewrite_type(annotation, resolver)?,
                }
            }
            StatementKind::If {
                condition,
                then_block,
                else_block,
            } => StatementKind::If {
                condition: self.rewrite_expression(condition, resolver, scopes, ctx)?,
                then_block: self.rewrite_statement_block(then_block, resolver, scopes, ctx)?,
                else_block: match else_block {
                    Some(block) => Some(self.rewrite_statement_block(block, resolver, scopes, ctx)?),
                    None => None,
                },
            },
            StatementKind::While { condition, body } => StatementKind::While {
                condition: self.rewrite_expression(condition, resolver, scopes, ctx)?,
                body: self.rewrite_statement_block(body, resolver, scopes, ctx)?,
            },
            StatementKind::Repeat { count, body } => StatementKind::Repeat {
                count: self.rewrite_expression(count, resolver, scopes, ctx)?,
                body: self.rewrite_statement_block(body, resolver, scopes, ctx)?,
            },
            StatementKind::For {
                variables,
                iterable,
                body,
            } => {
                if let Some(variable) = variables
                    .iter()
                    .find(|variable| ctx.is_some_and(|ctx| ctx.globals.contains(*variable)))
                {
                    return Err(XeError::new(
                        XeErrorKind::InvalidGlobal(format!(
                            "'{variable}' is declared global and cannot be used as a loop variable"
                        )),
                        Some(statement.span.clone()),
                    ));
                }
                for variable in variables {
                    self.check_not_constant(variable, resolver, scopes, &statement.span)?;
                }
                let iterable = self.rewrite_expression(iterable, resolver, scopes, ctx)?;
                scopes.push(variables.iter().cloned().collect());
                let body = self.rewrite_statement_block(body, resolver, scopes, ctx);
                scopes.pop();
                StatementKind::For {
                    variables: variables.clone(),
                    iterable,
                    body: body?,
                }
            }
            StatementKind::Unpack { targets, value } => {
                let value = self.rewrite_expression(value, resolver, scopes, ctx)?;
                let targets = targets
                    .iter()
                    .map(|target| self.rewrite_target(target, resolver, scopes, ctx))
                    .collect::<Result<_, XeError>>()?;
                StatementKind::Unpack { targets, value }
            }
            StatementKind::Try {
                body,
                catch_variable,
                handler,
                finally,
            } => {
                if let Some(name) = catch_variable {
                    self.check_not_constant(name, resolver, scopes, &statement.span)?;
                }
                StatementKind::Try {
                    body: self.rewrite_statement_block(body, resolver, scopes, ctx)?,
                    catch_variable: catch_variable
                        .as_ref()
                        .map(|name| self.resolve_target(name, resolver, scopes, ctx)),
                    handler: match handler {
                        Some(block) => Some(self.rewrite_statement_block(block, resolver, scopes, ctx)?),
                        None => None,
                    },
                    finally: match finally {
                        Some(block) => Some(self.rewrite_statement_block(block, resolver, scopes, ctx)?),
                        None => None,
                    },
                }
            }
            StatementKind::StructDef { .. } | StatementKind::EnumDef { .. } => {
                return Err(XeError::new(
                    XeErrorKind::NestedDefinition,
                    Some(statement.span.clone()),
                ));
            }
            StatementKind::Match { subject, cases } => {
                let subject = self.rewrite_expression(subject, resolver, scopes, ctx)?;
                let mut rewritten = Vec::with_capacity(cases.len());
                for case in cases {
                    let pattern = self.rewrite_pattern(&case.pattern, resolver, scopes, ctx)?;
                    let guard = match &case.guard {
                        Some(guard) => Some(self.rewrite_expression(guard, resolver, scopes, ctx)?),
                        None => None,
                    };
                    let body = self.rewrite_statement_block(&case.body, resolver, scopes, ctx)?;
                    rewritten.push(MatchCase {
                        pattern,
                        guard,
                        body,
                        span: case.span.clone(),
                    });
                }
                StatementKind::Match {
                    subject,
                    cases: rewritten,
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
                let Some(outer) = ctx else {
                    return Err(nested_function_error(&statement.span));
                };
                let defaults = self.rewrite_expressions(defaults, resolver, scopes, ctx)?;
                let linked_name = self.resolve_target(name, resolver, scopes, ctx);
                let mut enclosing = outer.enclosing.clone();
                enclosing.extend(outer.locals.iter().filter(|local| !outer.loop_only.contains(*local)).cloned());
                for active in &scopes[outer.scope_base..] {
                    enclosing.extend(active.iter().cloned());
                }
                let inner = FunctionContext::new(name, params, body, enclosing, scopes.len(), &statement.span)?;
                scopes.push(params.iter().cloned().collect());
                let body = self.rewrite_statement_block(body, resolver, scopes, Some(&inner));
                scopes.truncate(inner.scope_base);
                StatementKind::FunctionDef {
                    name: linked_name,
                    params: params.clone(),
                    defaults,
                    variadic: *variadic,
                    types: self.rewrite_signature(types, resolver)?,
                    body: body?,
                }
            }
            StatementKind::Return { value } => StatementKind::Return {
                value: match value {
                    Some(expression) => {
                        Some(self.rewrite_expression(expression, resolver, scopes, ctx)?)
                    }
                    None => None,
                },
            },
            StatementKind::Break => StatementKind::Break,
            StatementKind::Continue => StatementKind::Continue,
            StatementKind::Pass => StatementKind::Pass,
            StatementKind::Test { .. } => unreachable!("test blocks are linked as functions"),
            StatementKind::Expression(expression) => StatementKind::Expression(
                self.rewrite_expression(expression, resolver, scopes, ctx)?,
            ),
            StatementKind::IndexAssignment {
                object,
                index,
                value,
                op,
            } => StatementKind::IndexAssignment {
                object: self.rewrite_expression(object, resolver, scopes, ctx)?,
                index: self.rewrite_expression(index, resolver, scopes, ctx)?,
                value: self.rewrite_expression(value, resolver, scopes, ctx)?,
                op: *op,
            },
            StatementKind::FieldAssignment {
                object,
                field,
                value,
                op,
            } => {
                let value = self.rewrite_expression(value, resolver, scopes, ctx)?;
                // `module.x = v` assigns another module's variable.
                if let Some((module_id, rest)) = self.split_module_access(object, resolver, scopes)
                    && rest.is_empty() {
                        let symbol = self.module_member_symbol(module_id, field, &statement.span)?;
                        self.check_symbol_not_constant(&symbol, field, &statement.span)?;
                        let value = match op {
                            Some(op) => Expression {
                                span: value.span.clone(),
                                kind: ExpressionKind::BinaryOp {
                                    left: Box::new(Expression {
                                        kind: ExpressionKind::Identifier(symbol.clone()),
                                        span: statement.span.clone(),
                                    }),
                                    op: *op,
                                    right: Box::new(value),
                                },
                            },
                            None => value,
                        };
                        return Ok(Statement {
                            kind: StatementKind::Assignment {
                                name: symbol,
                                value,
                                annotation: None,
                            },
                            span: statement.span.clone(),
                        });
                    }
                StatementKind::FieldAssignment {
                    object: self.rewrite_expression(object, resolver, scopes, ctx)?,
                    field: field.clone(),
                    value,
                    op: *op,
                }
            }
        };

        Ok(Statement {
            kind,
            span: statement.span.clone(),
        })
    }

    fn rewrite_pattern(
        &self,
        pattern: &Pattern,
        resolver: &Resolver,
        scopes: &mut Vec<HashSet<String>>,
        ctx: Option<&FunctionContext>,
    ) -> Result<Pattern, XeError> {
        let kind = match &pattern.kind {
            PatternKind::Wildcard => PatternKind::Wildcard,
            PatternKind::Capture(name) => {
                self.check_not_constant(name, resolver, scopes, &pattern.span)?;
                PatternKind::Capture(self.resolve_target(name, resolver, scopes, ctx))
            }
            PatternKind::Literal(value) => PatternKind::Literal(value.clone()),
            PatternKind::Value(value) => {
                PatternKind::Value(self.rewrite_expression(value, resolver, scopes, ctx)?)
            }
            PatternKind::Class {
                path,
                positional,
                keywords,
            } => PatternKind::Class {
                path: self.rewrite_expression(path, resolver, scopes, ctx)?,
                positional: positional
                    .iter()
                    .map(|p| self.rewrite_pattern(p, resolver, scopes, ctx))
                    .collect::<Result<_, XeError>>()?,
                keywords: keywords
                    .iter()
                    .map(|(name, p)| Ok((name.clone(), self.rewrite_pattern(p, resolver, scopes, ctx)?)))
                    .collect::<Result<_, XeError>>()?,
            },
            PatternKind::List { before, rest, after } => PatternKind::List {
                before: before
                    .iter()
                    .map(|p| self.rewrite_pattern(p, resolver, scopes, ctx))
                    .collect::<Result<_, XeError>>()?,
                rest: match rest {
                    Some(Some(name)) => {
                        self.check_not_constant(name, resolver, scopes, &pattern.span)?;
                        Some(Some(self.resolve_target(name, resolver, scopes, ctx)))
                    }
                    Some(None) => Some(None),
                    None => None,
                },
                after: after
                    .iter()
                    .map(|p| self.rewrite_pattern(p, resolver, scopes, ctx))
                    .collect::<Result<_, XeError>>()?,
            },
            PatternKind::Or(alternatives) => PatternKind::Or(
                alternatives
                    .iter()
                    .map(|p| self.rewrite_pattern(p, resolver, scopes, ctx))
                    .collect::<Result<_, XeError>>()?,
            ),
        };
        Ok(Pattern {
            kind,
            span: pattern.span.clone(),
        })
    }

    fn rewrite_target(
        &self,
        target: &Expression,
        resolver: &Resolver,
        scopes: &mut [HashSet<String>],
        ctx: Option<&FunctionContext>,
    ) -> Result<Expression, XeError> {
        let kind = match &target.kind {
            ExpressionKind::Identifier(name) => {
                self.check_not_constant(name, resolver, scopes, &target.span)?;
                ExpressionKind::Identifier(self.resolve_target(name, resolver, scopes, ctx))
            }
            ExpressionKind::FieldAccess { object, field } => {
                match self.split_module_access(object, resolver, scopes) {
                    Some((module_id, rest)) if rest.is_empty() => {
                        let symbol = self.module_member_symbol(module_id, field, &target.span)?;
                        self.check_symbol_not_constant(&symbol, field, &target.span)?;
                        ExpressionKind::Identifier(symbol)
                    }
                    _ => ExpressionKind::FieldAccess {
                        object: Box::new(self.rewrite_expression(object, resolver, scopes, ctx)?),
                        field: field.clone(),
                    },
                }
            }
            ExpressionKind::List(inner) if !inner.is_empty() => ExpressionKind::List(
                inner
                    .iter()
                    .map(|item| self.rewrite_target(item, resolver, scopes, ctx))
                    .collect::<Result<_, XeError>>()?,
            ),
            _ => return self.rewrite_expression(target, resolver, scopes, ctx),
        };
        Ok(Expression {
            kind,
            span: target.span.clone(),
        })
    }

    fn rewrite_type(
        &self,
        annotation: &Option<TypeAnnotation>,
        resolver: &Resolver,
    ) -> Result<Option<TypeAnnotation>, XeError> {
        annotation.as_ref().map(|annotation| self.rewrite_written_type(annotation, resolver)).transpose()
    }

    fn rewrite_written_type(&self, annotation: &TypeAnnotation, resolver: &Resolver) -> Result<TypeAnnotation, XeError> {
        let options = annotation
            .options
            .iter()
            .map(|option| {
                Ok(match option {
                    TypeOption::Plain(plain) => TypeOption::Plain(*plain),
                    TypeOption::Items(kind, items) => TypeOption::Items(
                        *kind,
                        items
                            .iter()
                            .map(|item| self.rewrite_written_type(item, resolver))
                            .collect::<Result<_, XeError>>()?,
                    ),
                    TypeOption::Named(name) => {
                        TypeOption::Named(self.rewrite_expression(name, resolver, &[HashSet::new()], None)?)
                    }
                })
            })
            .collect::<Result<_, XeError>>()?;
        Ok(TypeAnnotation {
            options,
            span: annotation.span.clone(),
        })
    }

    fn rewrite_types(
        &self,
        types: &[Option<TypeAnnotation>],
        resolver: &Resolver,
    ) -> Result<Vec<Option<TypeAnnotation>>, XeError> {
        types.iter().map(|annotation| self.rewrite_type(annotation, resolver)).collect()
    }

    fn rewrite_signature(&self, types: &Signature, resolver: &Resolver) -> Result<Signature, XeError> {
        Ok(Signature {
            params: self.rewrite_types(&types.params, resolver)?,
            returns: self.rewrite_type(&types.returns, resolver)?,
        })
    }

    fn rewrite_expressions(
        &self,
        expressions: &[Expression],
        resolver: &Resolver,
        scopes: &[HashSet<String>],
        ctx: Option<&FunctionContext>,
    ) -> Result<Vec<Expression>, XeError> {
        expressions
            .iter()
            .map(|expression| self.rewrite_expression(expression, resolver, scopes, ctx))
            .collect()
    }

    fn rewrite_expression(
        &self,
        expression: &Expression,
        resolver: &Resolver,
        scopes: &[HashSet<String>],
        ctx: Option<&FunctionContext>,
    ) -> Result<Expression, XeError> {
        let rewrite = |expression: &Expression| self.rewrite_expression(expression, resolver, scopes, ctx);
        let span = &expression.span;
        let kind = match &expression.kind {
            ExpressionKind::Number(value) => ExpressionKind::Number(*value),
            ExpressionKind::String(value) => ExpressionKind::String(value.clone()),
            ExpressionKind::Boolean(value) => ExpressionKind::Boolean(*value),
            ExpressionKind::None => ExpressionKind::None,
            ExpressionKind::List(elements) => {
                ExpressionKind::List(self.rewrite_expressions(elements, resolver, scopes, ctx)?)
            }
            ExpressionKind::Set(elements) => {
                ExpressionKind::Set(self.rewrite_expressions(elements, resolver, scopes, ctx)?)
            }
            ExpressionKind::Map(entries) => ExpressionKind::Map(
                entries
                    .iter()
                    .map(|(k, v)| Ok((rewrite(k)?, rewrite(v)?)))
                    .collect::<Result<_, XeError>>()?,
            ),
            ExpressionKind::Identifier(name) => {
                ExpressionKind::Identifier(self.resolve_read(name, span, resolver, scopes, ctx)?)
            }
            ExpressionKind::BinaryOp { left, op, right } => ExpressionKind::BinaryOp {
                left: Box::new(rewrite(left)?),
                op: *op,
                right: Box::new(rewrite(right)?),
            },
            ExpressionKind::UnaryOp { op, operand } => ExpressionKind::UnaryOp {
                op: *op,
                operand: Box::new(rewrite(operand)?),
            },
            ExpressionKind::Comparison { first, rest } => ExpressionKind::Comparison {
                first: Box::new(rewrite(first)?),
                rest: rest
                    .iter()
                    .map(|(op, operand)| Ok((*op, rewrite(operand)?)))
                    .collect::<Result<_, XeError>>()?,
            },
            ExpressionKind::FunctionCall { name, args } => ExpressionKind::FunctionCall {
                name: self.resolve_read(name, span, resolver, scopes, ctx)?,
                args: self.rewrite_expressions(args, resolver, scopes, ctx)?,
            },
            ExpressionKind::MethodCall {
                object,
                method,
                args,
                ..
            } => {
                let args = self.rewrite_expressions(args, resolver, scopes, ctx)?;
                match self.split_module_access(object, resolver, scopes) {
                    // `module.function(args)`
                    Some((module_id, rest)) if rest.is_empty() => ExpressionKind::FunctionCall {
                        name: self.module_member_symbol(module_id, method, span)?,
                        args,
                    },
                    _ => {
                        let object = rewrite(object)?;
                        match self.nested_struct_symbol(&object, method) {
                            Some(symbol) => ExpressionKind::FunctionCall { name: symbol, args },
                            None => ExpressionKind::MethodCall {
                                object: Box::new(object),
                                method: method.clone(),
                                function: self.resolve_method(method, resolver),
                                args,
                            },
                        }
                    }
                }
            }
            ExpressionKind::Call { callee, args } => ExpressionKind::Call {
                callee: Box::new(rewrite(callee)?),
                args: self.rewrite_expressions(args, resolver, scopes, ctx)?,
            },
            ExpressionKind::Lambda { params, body } => {
                let mut inner_scopes = scopes.to_vec();
                inner_scopes.push(params.iter().cloned().collect());
                ExpressionKind::Lambda {
                    params: params.clone(),
                    body: Box::new(self.rewrite_expression(body, resolver, &inner_scopes, ctx)?),
                }
            }
            ExpressionKind::Index { object, index } => ExpressionKind::Index {
                object: Box::new(rewrite(object)?),
                index: Box::new(rewrite(index)?),
            },
            ExpressionKind::Slice { object, start, end, step } => ExpressionKind::Slice {
                object: Box::new(rewrite(object)?),
                start: match start {
                    Some(start) => Some(Box::new(rewrite(start)?)),
                    None => None,
                },
                step: match step {
                    Some(step) => Some(Box::new(rewrite(step)?)),
                    None => None,
                },
                end: match end {
                    Some(end) => Some(Box::new(rewrite(end)?)),
                    None => None,
                },
            },
            ExpressionKind::FieldAccess { object, field } => {
                if let Some(rewritten) = self.rewrite_module_access(expression, resolver, scopes)? {
                    return Ok(self.nested_struct_access(rewritten));
                }
                let object = rewrite(object)?;
                if let Some(symbol) = self.nested_struct_symbol(&object, field) {
                    ExpressionKind::Identifier(symbol)
                } else {
                    ExpressionKind::FieldAccess {
                        object: Box::new(object),
                        field: field.clone(),
                    }
                }
            }
            ExpressionKind::Conditional {
                condition,
                then_value,
                else_value,
            } => ExpressionKind::Conditional {
                condition: Box::new(rewrite(condition)?),
                then_value: Box::new(rewrite(then_value)?),
                else_value: Box::new(rewrite(else_value)?),
            },
            ExpressionKind::KeywordArg { name, value } => ExpressionKind::KeywordArg {
                name: name.clone(),
                value: Box::new(rewrite(value)?),
            },
            ExpressionKind::Comprehension { kind, clauses } => {
                let mut inner_scopes = scopes.to_vec();
                let mut rewritten = Vec::with_capacity(clauses.len());
                for clause in clauses {
                    rewritten.push(match clause {
                        ComprehensionClause::For {
                            variables,
                            iterable,
                            unpack,
                        } => {
                            let iterable = self.rewrite_expression(iterable, resolver, &inner_scopes, ctx)?;
                            inner_scopes.push(variables.iter().cloned().collect());
                            ComprehensionClause::For {
                                variables: variables.clone(),
                                iterable,
                                unpack: *unpack,
                            }
                        }
                        ComprehensionClause::If(condition) => ComprehensionClause::If(
                            self.rewrite_expression(condition, resolver, &inner_scopes, ctx)?,
                        ),
                    });
                }
                let inner = |expression: &Expression| {
                    self.rewrite_expression(expression, resolver, &inner_scopes, ctx)
                        .map(Box::new)
                };
                let kind = match kind {
                    ComprehensionKind::List(element) => ComprehensionKind::List(inner(element)?),
                    ComprehensionKind::Set(element) => ComprehensionKind::Set(inner(element)?),
                    ComprehensionKind::Map(key, value) => {
                        ComprehensionKind::Map(inner(key)?, inner(value)?)
                    }
                };
                ExpressionKind::Comprehension {
                    kind,
                    clauses: rewritten,
                }
            }
        };

        Ok(Expression {
            kind,
            span: span.clone(),
        })
    }

    fn initialization_order(&self, entry_id: usize) -> Vec<usize> {
        let mut visited = HashSet::new();
        let mut emitted = HashSet::new();
        let mut ordered = Vec::new();
        self.visit_module_dependencies(entry_id, &mut visited, &mut emitted, &mut ordered);
        ordered
            .into_iter()
            .filter(|module_id| *module_id != entry_id)
            .collect()
    }

    fn visit_module_dependencies(
        &self,
        module_id: usize,
        visited: &mut HashSet<usize>,
        emitted: &mut HashSet<usize>,
        ordered: &mut Vec<usize>,
    ) {
        if !visited.insert(module_id) {
            return;
        }

        let module = &self.modules[&module_id];
        for import in &module.imports {
            self.visit_module_dependencies(import.module_id, visited, emitted, ordered);
            if emitted.insert(import.module_id) {
                ordered.push(import.module_id);
            }
        }
    }

    fn failure_for_error(&self, error: XeError) -> CompilationFailure {
        self.failure_for_errors(error, Vec::new())
    }

    fn failure_for_errors(&self, first: XeError, others: Vec<XeError>) -> CompilationFailure {
        let mut found = vec![first];
        found.extend(others);
        let mut files: Vec<Option<std::sync::Arc<str>>> = Vec::new();
        for error in &found {
            let file = error.span.as_ref().and_then(|span| span.source_name.clone());
            if !files.contains(&file) {
                files.push(file);
            }
        }
        found.sort_by_key(|error| {
            let file = error.span.as_ref().and_then(|span| span.source_name.clone());
            let place = error.span.as_ref().map_or((0, 0), |span| (span.line, span.column));
            (files.iter().position(|known| *known == file), place)
        });

        let mut functions = Vec::new();
        for module in self.modules.values() {
            function_lines(&module.program.statements, &mut functions);
        }
        let place = |error: &XeError, name: &str| {
            let span = error.span.as_ref()?;
            let function = functions
                .iter()
                .filter(|(file, start, end)| *file == span.source_name && (*start..=*end).contains(&span.line))
                .map(|(_, start, _)| *start)
                .max();
            Some((crate::error::demangle(name), span.source_name.clone(), function))
        };
        let undefined: HashSet<_> = found
            .iter()
            .filter_map(|error| match &error.kind {
                XeErrorKind::UndefinedVariable(name) => place(error, name),
                _ => None,
            })
            .collect();

        let mut errors: Vec<ReportedError> = Vec::new();
        let mut seen: HashMap<_, usize> = HashMap::new();
        for error in found {
            if let XeErrorKind::MaybeUnassigned(name) = &error.kind
                && place(&error, name).is_some_and(|place| undefined.contains(&place))
            {
                continue;
            }
            let line = error.span.as_ref().map_or(0, |span| span.line);
            if let Some(&index) = seen.get(&repeat_key(&error)) {
                let first: &mut ReportedError = &mut errors[index];
                let first_line = first.error.span.as_ref().map_or(0, |span| span.line);
                if line != first_line && first.also_on.last() != Some(&line) {
                    first.also_on.push(line);
                }
                continue;
            }
            seen.insert(repeat_key(&error), errors.len());
            errors.push(ReportedError { error, also_on: Vec::new() });
        }
        CompilationFailure {
            errors,
            sources: self.sources.clone(),
        }
    }

    fn allocate_module_id(&mut self) -> usize {
        let module_id = self.next_module_id;
        self.next_module_id += 1;
        module_id
    }
}

type RepeatKey = (String, Option<std::sync::Arc<str>>, Option<(usize, usize)>);

fn repeat_key(error: &XeError) -> RepeatKey {
    let same_cause = matches!(
        error.kind,
        XeErrorKind::UndefinedVariable(_)
            | XeErrorKind::UndefinedFunction(_)
            | XeErrorKind::NotCallable(_)
            | XeErrorKind::MaybeUnassigned(_)
    );
    let span = error.span.as_ref();
    (
        error.message.clone(),
        span.and_then(|span| span.source_name.clone()),
        span.filter(|_| !same_cause).map(|span| (span.line, span.column)),
    )
}

type FunctionLines = (Option<std::sync::Arc<str>>, usize, usize);

fn function_lines(statements: &[Statement], found: &mut Vec<FunctionLines>) -> usize {
    let mut last = 0;
    visit_function_body(statements, &mut |statement| {
        let start = statement.span.line;
        last = last.max(start);
        match &statement.kind {
            StatementKind::FunctionDef { body, .. } | StatementKind::Test { body, .. } => {
                let end = function_lines(body, found).max(start);
                found.push((statement.span.source_name.clone(), start, end));
                last = last.max(end);
            }
            StatementKind::StructDef { methods, .. } | StatementKind::EnumDef { methods, .. } => {
                last = last.max(function_lines(methods, found));
            }
            _ => {}
        }
    });
    last
}

fn entry_main(program: &Program) -> Result<Option<&String>, XeError> {
    for statement in &program.statements {
        if let StatementKind::FunctionDef { name, params, defaults, .. } = &statement.kind
            && name == "main"
        {
            if params.len() > defaults.len() {
                return Err(XeError::new(
                    XeErrorKind::Syntax(
                        "main() is called with no arguments, so its parameters need default values".to_string(),
                    ),
                    Some(statement.span.clone()),
                ));
            }
            return Ok(Some(name));
        }
    }
    Ok(None)
}

fn validate_import_placement(program: &Program) -> Result<(), XeError> {
    let mut seen_executable_statement = false;

    for statement in &program.statements {
        match &statement.kind {
            StatementKind::Import { .. } | StatementKind::FromImport { .. } => {
                if seen_executable_statement {
                    return Err(XeError::new(
                        XeErrorKind::ImportAfterExecutableStatement,
                        Some(statement.span.clone()),
                    ));
                }
            }
            StatementKind::FunctionDef { .. }
            | StatementKind::StructDef { .. }
            | StatementKind::EnumDef { .. }
            | StatementKind::Rust { .. } => {}
            _ => seen_executable_statement = true,
        }
    }

    Ok(())
}

#[derive(Clone, Copy, PartialEq)]
enum Nesting {
    TopLevel,
    TopLevelBlock,
    Function,
}

fn nested_function_error(span: &Span) -> XeError {
    XeError::new(
        XeErrorKind::InvalidOperation(
            "functions can only be defined at the top level of a module or inside another function"
                .to_string(),
        ),
        Some(span.clone()),
    )
}

fn validate_nesting(statement: &Statement, nesting: Nesting) -> Result<(), XeError> {
    let block_nesting = if nesting == Nesting::TopLevel {
        Nesting::TopLevelBlock
    } else {
        nesting
    };
    let (nested, inner): (Vec<&Vec<Statement>>, Nesting) = match &statement.kind {
        StatementKind::Import { .. } | StatementKind::FromImport { .. } if nesting != Nesting::TopLevel => {
            return Err(XeError::new(
                XeErrorKind::ImportNotTopLevel,
                Some(statement.span.clone()),
            ));
        }
        StatementKind::StructDef { .. } if nesting != Nesting::TopLevel => {
            return Err(XeError::new(
                XeErrorKind::NestedDefinition,
                Some(statement.span.clone()),
            ));
        }
        StatementKind::EnumDef { .. } if nesting != Nesting::TopLevel => {
            return Err(XeError::new(
                XeErrorKind::InvalidOperation("enums can only be defined at the top level of a module".to_string()),
                Some(statement.span.clone()),
            ));
        }
        StatementKind::FunctionDef { .. } if nesting == Nesting::TopLevelBlock => {
            return Err(nested_function_error(&statement.span));
        }
        StatementKind::Test { .. } if nesting != Nesting::TopLevel => {
            return Err(XeError::new(
                XeErrorKind::Syntax("test blocks must be at the top level of a file".to_string()),
                Some(statement.span.clone()),
            ));
        }
        StatementKind::Const { .. } if nesting != Nesting::TopLevel => {
            return Err(XeError::new(
                XeErrorKind::Syntax("'const' can only be used at the top level of a module".to_string()),
                Some(statement.span.clone()),
            ));
        }
        StatementKind::Match { cases, .. } => (cases.iter().map(|case| &case.body).collect(), block_nesting),
        StatementKind::If {
            then_block,
            else_block,
            ..
        } => (
            std::iter::once(then_block).chain(else_block.as_ref()).collect(),
            block_nesting,
        ),
        StatementKind::Try {
            body,
            handler,
            finally,
            ..
        } => (
            std::iter::once(body).chain(handler.as_ref()).chain(finally.as_ref()).collect(),
            block_nesting,
        ),
        StatementKind::While { body, .. }
        | StatementKind::Repeat { body, .. }
        | StatementKind::For { body, .. } => (vec![body], block_nesting),
        StatementKind::FunctionDef { body, .. } | StatementKind::Test { body, .. } => (vec![body], Nesting::Function),
        StatementKind::StructDef { methods, .. } | StatementKind::EnumDef { methods, .. } => {
            for method in methods {
                validate_nesting(method, Nesting::TopLevel)?;
            }
            (Vec::new(), nesting)
        }
        _ => (Vec::new(), nesting),
    };
    for block in nested {
        for statement in block {
            validate_nesting(statement, inner)?;
        }
    }
    Ok(())
}

/// Every module-level name and its linked symbol, plus which of them are variables.
/// Variables are all names assigned in top-level code (including inside blocks) and
/// names declared `global` inside functions.
type ModuleExports = (HashMap<String, String>, HashSet<String>, HashSet<String>);

fn collect_exports(module_id: usize, program: &Program, with_tests: bool) -> Result<ModuleExports, XeError> {
    let symbol = |name: &str| format!("xe_m{}_{}", module_id, crate::nesting::symbol_body(name));
    let mut exports = HashMap::new();
    let mut variables = HashSet::new();
    let mut consts = HashSet::new();

    for statement in &program.statements {
        if let StatementKind::Const { name, .. } = &statement.kind
            && !consts.insert(name.clone())
        {
            return Err(XeError::new(
                XeErrorKind::InvalidAssignmentTarget(format!("cannot assign to constant '{name}'")),
                Some(statement.span.clone()),
            ));
        }
    }

    for statement in &program.statements {
        if let StatementKind::FunctionDef { name, .. }
        | StatementKind::StructDef { name, .. }
        | StatementKind::EnumDef { name, .. } = &statement.kind
            && exports.insert(name.clone(), symbol(name)).is_some() {
                return Err(XeError::new(
                    XeErrorKind::DuplicateFunction(name.clone()),
                    Some(statement.span.clone()),
                ));
            }
    }

    let mut top_level_targets = Vec::new();
    for statement in &program.statements {
        if !matches!(
            statement.kind,
            StatementKind::FunctionDef { .. } | StatementKind::StructDef { .. } | StatementKind::EnumDef { .. }
        ) {
            collect_top_level_targets(statement, &mut top_level_targets);
        }
    }
    let mut declared_globals = Vec::new();
    for statement in &program.statements {
        match &statement.kind {
            StatementKind::FunctionDef { body, .. } => {
                declared_globals.extend(collect_global_declarations_deep(body));
            }
            StatementKind::Test { body, .. } if with_tests => {
                declared_globals.extend(collect_global_declarations_deep(body));
            }
            StatementKind::StructDef { methods, .. } | StatementKind::EnumDef { methods, .. } => {
                for method in methods {
                    if let StatementKind::FunctionDef { body, .. } = &method.kind {
                        declared_globals.extend(collect_global_declarations_deep(body));
                    }
                }
            }
            _ => {}
        }
    }

    for (name, span) in top_level_targets.into_iter().chain(declared_globals) {
        if variables.contains(&name) {
            continue;
        }
        if exports.contains_key(&name) {
            return Err(XeError::new(
                XeErrorKind::InvalidGlobal(format!(
                    "'{name}' is a function or struct and cannot also be used as a variable"
                )),
                Some(span),
            ));
        }
        exports.insert(name.clone(), symbol(&name));
        variables.insert(name);
    }

    Ok((exports, variables, consts))
}

/// Names assigned by top-level code, excluding top-level loop variables (which are
/// scoped to their loop) unless they are also assigned elsewhere.
fn collect_top_level_targets(statement: &Statement, targets: &mut Vec<(String, Span)>) {
    match &statement.kind {
        StatementKind::Assignment { name, .. } | StatementKind::Const { name, .. } => {
            targets.push((name.clone(), statement.span.clone()));
        }
        StatementKind::Unpack { targets: items, .. } => {
            for name in unpack_names(items) {
                targets.push((name, statement.span.clone()));
            }
        }
        StatementKind::Try {
            body,
            catch_variable,
            handler,
            finally,
        } => {
            for s in body {
                collect_top_level_targets(s, targets);
            }
            if let Some(name) = catch_variable {
                targets.push((name.clone(), statement.span.clone()));
            }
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
            // Assignments to the loop variable inside its loop do not create a global.
            let mut inner = Vec::new();
            for s in body {
                collect_top_level_targets(s, &mut inner);
            }
            targets.extend(inner.into_iter().filter(|(name, _)| !variables.contains(name)));
        }
        StatementKind::While { body, .. } | StatementKind::Repeat { body, .. } => {
            for s in body {
                collect_top_level_targets(s, targets);
            }
        }
        StatementKind::Match { cases, .. } => {
            for case in cases {
                let mut names = Vec::new();
                case.pattern.capture_names(&mut names);
                targets.extend(names.into_iter().map(|name| (name, case.span.clone())));
                for s in &case.body {
                    collect_top_level_targets(s, targets);
                }
            }
        }
        _ => {}
    }
}

/// Names a function assigns (locals) and declares `global`, following Python's rule:
/// a name assigned anywhere in a function is local to it unless declared `global`.
struct FunctionContext {
    assigned: HashSet<String>,
    globals: HashSet<String>,
    nonlocals: HashSet<String>,
    locals: HashSet<String>,
    loop_only: HashSet<String>,
    enclosing: HashSet<String>,
    scope_base: usize,
}

impl FunctionContext {
    fn new(
        name: &str,
        params: &[String],
        body: &[Statement],
        enclosing: HashSet<String>,
        scope_base: usize,
        span: &Span,
    ) -> Result<Self, XeError> {
        let mut assigned = HashSet::new();
        let mut loop_variables = HashSet::new();
        visit_function_body(body, &mut |statement| match &statement.kind {
            StatementKind::Assignment { name, .. } | StatementKind::FunctionDef { name, .. } => {
                assigned.insert(name.clone());
            }
            StatementKind::Unpack { targets, .. } => assigned.extend(unpack_names(targets)),
            StatementKind::For { variables, .. } => {
                loop_variables.extend(variables.iter().cloned());
            }
            StatementKind::Match { cases, .. } => {
                for case in cases {
                    let mut names = Vec::new();
                    case.pattern.capture_names(&mut names);
                    assigned.extend(names);
                }
            }
            StatementKind::Try {
                catch_variable: Some(name),
                ..
            } => {
                assigned.insert(name.clone());
            }
            _ => {}
        });
        let loop_only: HashSet<String> = loop_variables
            .iter()
            .filter(|name| !assigned.contains(*name) && !params.contains(*name))
            .cloned()
            .collect();
        assigned.extend(loop_variables);
        let globals: HashSet<String> = collect_global_declarations(body)
            .into_iter()
            .map(|(name, _)| name)
            .collect();
        for global in &globals {
            if params.contains(global) {
                return Err(XeError::new(
                    XeErrorKind::InvalidGlobal(format!(
                        "'{global}' is a parameter of '{name}' and cannot also be declared global"
                    )),
                    Some(span.clone()),
                ));
            }
        }
        let mut nonlocals = HashSet::new();
        for (nonlocal, nonlocal_span) in collect_nonlocal_declarations(body) {
            let message = if params.contains(&nonlocal) {
                Some(format!(
                    "'{nonlocal}' is a parameter of '{name}' and cannot also be declared nonlocal"
                ))
            } else if globals.contains(&nonlocal) {
                Some(format!("'{nonlocal}' cannot be declared both global and nonlocal"))
            } else if enclosing.is_empty() {
                Some("'nonlocal' can only be used in a function defined inside another function".to_string())
            } else if !enclosing.contains(&nonlocal) {
                Some(format!(
                    "no variable named '{nonlocal}' in an enclosing function for 'nonlocal'"
                ))
            } else {
                None
            };
            if let Some(message) = message {
                return Err(XeError::new(XeErrorKind::InvalidGlobal(message), Some(nonlocal_span)));
            }
            nonlocals.insert(nonlocal);
        }
        assigned.retain(|name| !globals.contains(name) && !nonlocals.contains(name));
        let mut locals = assigned.clone();
        locals.extend(params.iter().cloned());
        Ok(Self {
            assigned,
            globals,
            nonlocals,
            locals,
            loop_only,
            enclosing,
            scope_base,
        })
    }
}

/// Visits every statement of a function body, descending into nested blocks.
fn visit_function_body(statements: &[Statement], visit: &mut dyn FnMut(&Statement)) {
    for statement in statements {
        visit(statement);
        match &statement.kind {
            StatementKind::If {
                then_block,
                else_block,
                ..
            } => {
                visit_function_body(then_block, visit);
                if let Some(else_block) = else_block {
                    visit_function_body(else_block, visit);
                }
            }
            StatementKind::Try {
                body,
                handler,
                finally,
                ..
            } => {
                visit_function_body(body, visit);
                for block in handler.iter().chain(finally) {
                    visit_function_body(block, visit);
                }
            }
            StatementKind::While { body, .. }
            | StatementKind::Repeat { body, .. }
            | StatementKind::For { body, .. } => visit_function_body(body, visit),
            StatementKind::Match { cases, .. } => {
                for case in cases {
                    visit_function_body(&case.body, visit);
                }
            }
            _ => {}
        }
    }
}

fn collect_nonlocal_declarations(statements: &[Statement]) -> Vec<(String, Span)> {
    let mut nonlocals = Vec::new();
    visit_function_body(statements, &mut |statement| {
        if let StatementKind::Nonlocal { names } = &statement.kind {
            for name in names {
                nonlocals.push((name.clone(), statement.span.clone()));
            }
        }
    });
    nonlocals
}

fn collect_global_declarations_deep(statements: &[Statement]) -> Vec<(String, Span)> {
    let mut globals = Vec::new();
    visit_function_body(statements, &mut |statement| match &statement.kind {
        StatementKind::Global { names } => {
            for name in names {
                globals.push((name.clone(), statement.span.clone()));
            }
        }
        StatementKind::FunctionDef { body, .. } => {
            globals.extend(collect_global_declarations_deep(body));
        }
        _ => {}
    });
    globals
}

fn collect_global_declarations(statements: &[Statement]) -> Vec<(String, Span)> {
    let mut globals = Vec::new();
    visit_function_body(statements, &mut |statement| {
        if let StatementKind::Global { names } = &statement.kind {
            for name in names {
                globals.push((name.clone(), statement.span.clone()));
            }
        }
    });
    globals
}

/// `a.b.c` for an identifier/field chain, used in error messages.
fn expression_path(expression: &Expression) -> String {
    match &expression.kind {
        ExpressionKind::Identifier(name) => name.clone(),
        ExpressionKind::FieldAccess { object, field } => {
            format!("{}.{}", expression_path(object), field)
        }
        _ => "expression".to_string(),
    }
}

fn is_in_local_scope(scopes: &[HashSet<String>], name: &str) -> bool {
    scopes.iter().skip(1).rev().any(|scope| scope.contains(name))
}
