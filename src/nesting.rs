use std::collections::{HashMap, HashSet};

use crate::ast::*;
use crate::error::{Span, XeError, XeErrorKind};

pub fn hoist_nested_structs(program: &mut Program, with_tests: bool) -> Result<(), XeError> {
    let mut hoister = Hoister::default();
    for statement in &mut program.statements {
        match &mut statement.kind {
            StatementKind::StructDef { name, fields, methods, .. } => {
                let name = name.clone();
                let fields = fields.clone();
                hoister.struct_members(&name, &fields, methods)?;
            }
            StatementKind::EnumDef { methods, .. } => {
                for method in methods {
                    hoister.method(method)?;
                }
            }
            StatementKind::FunctionDef { params, body, .. } => {
                let params = params.clone();
                hoister.function_body(&params, body, &Enclosing::default())?;
            }
            StatementKind::Test { body, .. } => {
                let before = hoister.hoisted.len();
                hoister.function_body(&[], body, &Enclosing::default())?;
                if !with_tests {
                    hoister.hoisted.truncate(before);
                }
            }
            _ => {}
        }
    }
    program.statements.append(&mut hoister.hoisted);
    Ok(())
}

pub fn symbol_body(name: &str) -> String {
    if let Some((outer, inner)) = name.rsplit_once('.') {
        let outer = symbol_body(outer);
        return format!("{}_{}_{}", outer.len(), outer, sanitize(inner));
    }
    if let Some((number, inner)) = name.split_once('#') {
        return format!("0{}_{}", number, sanitize(inner));
    }
    sanitize(name)
}

pub fn display_symbol_body(body: &str) -> String {
    let digits = body.len() - body.trim_start_matches(|c: char| c.is_ascii_digit()).len();
    if digits == 0 {
        return body.to_string();
    }
    if body.starts_with('0') {
        return match body[digits..].strip_prefix('_') {
            Some(inner) => inner.to_string(),
            None => body.to_string(),
        };
    }
    let Ok(length) = body[..digits].parse::<usize>() else {
        return body.to_string();
    };
    let Some(rest) = body[digits..].strip_prefix('_') else {
        return body.to_string();
    };
    match (rest.get(..length), rest.get(length..).and_then(|after| after.strip_prefix('_'))) {
        (Some(outer), Some(inner)) => format!("{}.{}", display_symbol_body(outer), inner),
        _ => body.to_string(),
    }
}

fn sanitize(name: &str) -> String {
    name.chars()
        .map(|c| if c.is_alphanumeric() || c == '_' { c } else { '_' })
        .collect()
}

fn error(message: String, span: &Span) -> XeError {
    XeError::new(XeErrorKind::InvalidOperation(message), Some(span.clone()))
}

#[derive(Default, Clone)]
struct Enclosing {
    variables: HashSet<String>,
    renames: HashMap<String, String>,
}

#[derive(Default)]
struct Hoister {
    hoisted: Vec<Statement>,
    counter: usize,
}

impl Hoister {
    fn struct_members(
        &mut self,
        outer: &str,
        fields: &[String],
        methods: &mut Vec<Statement>,
    ) -> Result<(), XeError> {
        let mut inner_structs = Vec::new();
        let mut kept = Vec::new();
        for member in std::mem::take(methods) {
            match member.kind {
                StatementKind::StructDef { .. } => inner_structs.push(member),
                _ => kept.push(member),
            }
        }
        *methods = kept;
        let method_names: Vec<&String> = methods
            .iter()
            .filter_map(|method| match &method.kind {
                StatementKind::FunctionDef { name, .. } => Some(name),
                _ => None,
            })
            .collect();
        let mut seen: HashSet<String> = HashSet::new();
        for mut inner in inner_structs {
            let StatementKind::StructDef { name, fields: inner_fields, methods: inner_methods, .. } = &mut inner.kind
            else {
                unreachable!("only struct definitions were collected");
            };
            if fields.contains(name) || method_names.contains(&&*name) || !seen.insert(name.clone()) {
                return Err(error(
                    format!("'{name}' is already a field, method or struct of '{}'", display_name(outer)),
                    &inner.span,
                ));
            }
            let full = format!("{outer}.{name}");
            *name = full.clone();
            let inner_fields = inner_fields.clone();
            self.struct_members(&full, &inner_fields, inner_methods)?;
            self.hoisted.push(inner);
        }
        for method in methods.iter_mut() {
            self.method(method)?;
        }
        Ok(())
    }

    fn method(&mut self, method: &mut Statement) -> Result<(), XeError> {
        self.method_in(method, &Enclosing::default())
    }

    fn method_in(&mut self, method: &mut Statement, enclosing: &Enclosing) -> Result<(), XeError> {
        if let StatementKind::FunctionDef { params, body, .. } = &mut method.kind {
            let params = params.clone();
            self.function_body(&params, body, enclosing)?;
        }
        Ok(())
    }

    fn function_body(
        &mut self,
        params: &[String],
        body: &mut Vec<Statement>,
        enclosing: &Enclosing,
    ) -> Result<(), XeError> {
        let mut local = Vec::new();
        take_local_structs(body, &mut local);

        let mut renames: HashMap<String, String> = HashMap::new();
        let mut defined: Vec<(String, Span)> = Vec::new();
        for statement in &local {
            let StatementKind::StructDef { name, .. } = &statement.kind else {
                unreachable!("only struct definitions were collected");
            };
            if renames.contains_key(name) {
                return Err(error(
                    format!("struct '{name}' is defined twice in this function"),
                    &statement.span,
                ));
            }
            renames.insert(name.clone(), format!("{}#{}", self.counter, name));
            defined.push((name.clone(), statement.span.clone()));
            self.counter += 1;
        }

        let mut bound = params.iter().map(|name| (name.clone(), None)).collect::<Vec<_>>();
        collect_bindings(body, &mut bound);
        for (name, span) in &bound {
            if renames.contains_key(name) {
                let span = span.as_ref().unwrap_or(&defined.iter().find(|(n, _)| n == name).unwrap().1).clone();
                return Err(error(
                    format!("'{name}' is a struct in this function and cannot also be used as a variable"),
                    &span,
                ));
            }
        }
        let mut globals = Vec::new();
        collect_globals(body, &mut globals);
        let bound_names: Vec<String> = bound.into_iter().map(|(name, _)| name).collect();
        let mut inner = Enclosing {
            variables: enclosing.variables.clone(),
            renames: without(&enclosing.renames, bound_names.iter().chain(&globals)),
        };
        for (name, renamed) in &renames {
            inner.variables.remove(name);
            inner.renames.insert(name.clone(), renamed.clone());
        }
        inner.variables.extend(bound_names.iter().cloned());
        for name in &globals {
            inner.variables.remove(name);
        }

        let mut nested = Vec::new();
        collect_nested_functions(body, &mut nested);
        for function in nested {
            let StatementKind::FunctionDef { params, body, .. } = &mut function.kind else {
                unreachable!("only functions were collected");
            };
            let params = params.clone();
            self.function_body(&params, body, &inner)?;
        }
        for statement in &mut local {
            self.struct_method_bodies(statement, &inner)?;
        }

        rename_block(body, &inner.renames);
        for mut statement in local {
            prepare_local_struct(&mut statement, &inner.renames, &inner.variables)?;
            let StatementKind::StructDef { name, fields, methods, .. } = &mut statement.kind else {
                unreachable!("only struct definitions were collected");
            };
            *name = inner.renames[name.as_str()].clone();
            let full = name.clone();
            let fields = fields.clone();
            self.struct_members(&full, &fields, methods)?;
            self.hoisted.push(statement);
        }
        Ok(())
    }

    fn struct_method_bodies(&mut self, statement: &mut Statement, enclosing: &Enclosing) -> Result<(), XeError> {
        let StatementKind::StructDef { methods, .. } = &mut statement.kind else {
            return Ok(());
        };
        for member in methods {
            match &member.kind {
                StatementKind::StructDef { .. } => self.struct_method_bodies(member, enclosing)?,
                _ => self.method_in(member, enclosing)?,
            }
        }
        Ok(())
    }
}

fn prepare_local_struct(
    statement: &mut Statement,
    renames: &HashMap<String, String>,
    outer: &HashSet<String>,
) -> Result<(), XeError> {
    let StatementKind::StructDef { name, types, defaults, methods, .. } = &mut statement.kind else {
        return Ok(());
    };
    let name = name.clone();
    for field_type in types.iter_mut().flat_map(type_names) {
        rename_expression(field_type, renames);
    }
    for default in defaults.iter_mut() {
        check_no_capture(default, &HashSet::new(), outer, &name)?;
        rename_expression(default, renames);
    }
    for member in methods.iter_mut() {
        if matches!(member.kind, StatementKind::StructDef { .. }) {
            prepare_local_struct(member, renames, outer)?;
            continue;
        }
        if let StatementKind::FunctionDef { params, body, defaults, types, .. } = &mut member.kind {
            for name in signature_names(types) {
                rename_expression(name, renames);
            }
            let own = scope_names(params, body);
            for default in defaults.iter_mut() {
                check_no_capture(default, &HashSet::new(), outer, &name)?;
                rename_expression(default, renames);
            }
            check_block_no_capture(body, &own, outer, &name)?;
            let inner = without(renames, own.iter());
            rename_block(body, &inner);
        }
    }
    Ok(())
}

fn scope_names(params: &[String], body: &mut [Statement]) -> HashSet<String> {
    let mut bound: Vec<(String, Option<Span>)> = params.iter().map(|p| (p.clone(), None)).collect();
    collect_bindings(body, &mut bound);
    let mut globals = Vec::new();
    collect_globals(body, &mut globals);
    bound.into_iter().map(|(name, _)| name).chain(globals).collect()
}

fn without<'a>(
    renames: &HashMap<String, String>,
    shadowed: impl Iterator<Item = &'a String>,
) -> HashMap<String, String> {
    let mut inner = renames.clone();
    for name in shadowed {
        inner.remove(name);
    }
    inner
}

fn display_name(name: &str) -> String {
    name.split('.')
        .map(|part| part.split_once('#').map_or(part, |(_, inner)| inner))
        .collect::<Vec<_>>()
        .join(".")
}

fn child_blocks(statement: &mut Statement) -> Vec<&mut Vec<Statement>> {
    match &mut statement.kind {
        StatementKind::If { then_block, else_block, .. } => {
            let mut blocks = vec![then_block];
            if let Some(block) = else_block {
                blocks.push(block);
            }
            blocks
        }
        StatementKind::While { body, .. }
        | StatementKind::Repeat { body, .. }
        | StatementKind::For { body, .. } => vec![body],
        StatementKind::Try { body, handler, finally, .. } => {
            let mut blocks = vec![body];
            if let Some(block) = handler {
                blocks.push(block);
            }
            if let Some(block) = finally {
                blocks.push(block);
            }
            blocks
        }
        StatementKind::Match { cases, .. } => cases.iter_mut().map(|case| &mut case.body).collect(),
        _ => Vec::new(),
    }
}

fn collect_nested_functions<'a>(block: &'a mut [Statement], out: &mut Vec<&'a mut Statement>) {
    for statement in block {
        if matches!(statement.kind, StatementKind::FunctionDef { .. }) {
            out.push(statement);
        } else {
            for inner in child_blocks(statement) {
                collect_nested_functions(inner, out);
            }
        }
    }
}

fn take_local_structs(block: &mut Vec<Statement>, out: &mut Vec<Statement>) {
    let mut kept = Vec::with_capacity(block.len());
    for mut statement in std::mem::take(block) {
        if matches!(statement.kind, StatementKind::StructDef { .. }) {
            out.push(statement);
            continue;
        }
        if !matches!(statement.kind, StatementKind::FunctionDef { .. }) {
            for inner in child_blocks(&mut statement) {
                take_local_structs(inner, out);
            }
        }
        kept.push(statement);
    }
    *block = kept;
}

fn collect_bindings(block: &[Statement], out: &mut Vec<(String, Option<Span>)>) {
    for statement in block {
        let span = Some(statement.span.clone());
        match &statement.kind {
            StatementKind::Assignment { name, .. } | StatementKind::Const { name, .. } => {
                out.push((name.clone(), span));
            }
            StatementKind::For { variables, body, .. } => {
                out.extend(variables.iter().map(|v| (v.clone(), span.clone())));
                collect_bindings(body, out);
            }
            StatementKind::Unpack { targets, .. } => {
                for target in targets {
                    collect_target_names(target, &span, out);
                }
            }
            StatementKind::Try { body, catch_variable, handler, finally } => {
                if let Some(name) = catch_variable {
                    out.push((name.clone(), span.clone()));
                }
                collect_bindings(body, out);
                if let Some(block) = handler {
                    collect_bindings(block, out);
                }
                if let Some(block) = finally {
                    collect_bindings(block, out);
                }
            }
            StatementKind::FunctionDef { name, .. } => out.push((name.clone(), span)),
            StatementKind::If { then_block, else_block, .. } => {
                collect_bindings(then_block, out);
                if let Some(block) = else_block {
                    collect_bindings(block, out);
                }
            }
            StatementKind::While { body, .. } | StatementKind::Repeat { body, .. } => collect_bindings(body, out),
            StatementKind::Match { cases, .. } => {
                for case in cases {
                    collect_pattern_names(&case.pattern, &span, out);
                    collect_bindings(&case.body, out);
                }
            }
            StatementKind::Nonlocal { names } => {
                out.extend(names.iter().map(|n| (n.clone(), span.clone())));
            }
            _ => {}
        }
    }
}

fn collect_globals(block: &mut [Statement], out: &mut Vec<String>) {
    for statement in block {
        if let StatementKind::Global { names } = &statement.kind {
            out.extend(names.iter().cloned());
        }
        if !matches!(statement.kind, StatementKind::FunctionDef { .. }) {
            for inner in child_blocks(statement) {
                collect_globals(inner, out);
            }
        }
    }
}

fn collect_target_names(target: &Expression, span: &Option<Span>, out: &mut Vec<(String, Option<Span>)>) {
    match &target.kind {
        ExpressionKind::Identifier(name) => out.push((name.clone(), span.clone())),
        ExpressionKind::List(items) => {
            for item in items {
                collect_target_names(item, span, out);
            }
        }
        _ => {}
    }
}

fn collect_pattern_names(pattern: &Pattern, span: &Option<Span>, out: &mut Vec<(String, Option<Span>)>) {
    match &pattern.kind {
        PatternKind::Capture(name) => out.push((name.clone(), span.clone())),
        PatternKind::Class { positional, keywords, .. } => {
            for inner in positional.iter().chain(keywords.iter().map(|(_, p)| p)) {
                collect_pattern_names(inner, span, out);
            }
        }
        PatternKind::List { before, rest, after } => {
            if let Some(Some(name)) = rest {
                out.push((name.clone(), span.clone()));
            }
            for inner in before.iter().chain(after) {
                collect_pattern_names(inner, span, out);
            }
        }
        PatternKind::Or(alternatives) => {
            for inner in alternatives {
                collect_pattern_names(inner, span, out);
            }
        }
        _ => {}
    }
}

fn type_names(annotation: &mut Option<TypeAnnotation>) -> impl Iterator<Item = &mut Expression> {
    let mut names = Vec::new();
    if let Some(annotation) = annotation {
        written_names(annotation, &mut names);
    }
    names.into_iter()
}

fn written_names<'a>(annotation: &'a mut TypeAnnotation, names: &mut Vec<&'a mut Expression>) {
    for option in &mut annotation.options {
        match option {
            TypeOption::Named(name) => names.push(name),
            TypeOption::Items(_, items) => items.iter_mut().for_each(|item| written_names(item, names)),
            TypeOption::Plain(_) => {}
        }
    }
}

fn signature_names(types: &mut Signature) -> impl Iterator<Item = &mut Expression> {
    types.params.iter_mut().chain([&mut types.returns]).flat_map(type_names)
}

fn statement_expressions(statement: &mut Statement) -> Vec<&mut Expression> {
    match &mut statement.kind {
        StatementKind::Assignment { value, annotation, .. } | StatementKind::Const { value, annotation, .. } => {
            let mut all = vec![value];
            all.extend(type_names(annotation));
            all
        }
        StatementKind::If { condition, .. } | StatementKind::While { condition, .. } => vec![condition],
        StatementKind::Repeat { count, .. } => vec![count],
        StatementKind::For { iterable, .. } => vec![iterable],
        StatementKind::Unpack { targets, value } => {
            let mut all: Vec<&mut Expression> = targets.iter_mut().collect();
            all.push(value);
            all
        }
        StatementKind::Match { subject, cases } => {
            let mut all = vec![subject];
            for case in cases {
                pattern_expressions(&mut case.pattern, &mut all);
                if let Some(guard) = &mut case.guard {
                    all.push(guard);
                }
            }
            all
        }
        StatementKind::FunctionDef { defaults, types, .. } => {
            defaults.iter_mut().chain(signature_names(types)).collect()
        }
        StatementKind::Return { value: Some(value) } => vec![value],
        StatementKind::Expression(expression) => vec![expression],
        StatementKind::IndexAssignment { object, index, value, .. } => vec![object, index, value],
        StatementKind::FieldAssignment { object, value, .. } => vec![object, value],
        _ => Vec::new(),
    }
}

fn pattern_expressions<'a>(pattern: &'a mut Pattern, out: &mut Vec<&'a mut Expression>) {
    match &mut pattern.kind {
        PatternKind::Literal(value) | PatternKind::Value(value) => out.push(value),
        PatternKind::Class { path, positional, keywords } => {
            out.push(path);
            for inner in positional.iter_mut().chain(keywords.iter_mut().map(|(_, p)| p)) {
                pattern_expressions(inner, out);
            }
        }
        PatternKind::List { before, after, .. } => {
            for inner in before.iter_mut().chain(after.iter_mut()) {
                pattern_expressions(inner, out);
            }
        }
        PatternKind::Or(alternatives) => {
            for inner in alternatives {
                pattern_expressions(inner, out);
            }
        }
        _ => {}
    }
}

fn expression_children(expression: &mut Expression) -> Vec<&mut Expression> {
    match &mut expression.kind {
        ExpressionKind::List(items) | ExpressionKind::Set(items) => items.iter_mut().collect(),
        ExpressionKind::Map(entries) => entries.iter_mut().flat_map(|(k, v)| [k, v]).collect(),
        ExpressionKind::BinaryOp { left, right, .. } => vec![left, right],
        ExpressionKind::UnaryOp { operand, .. } => vec![operand],
        ExpressionKind::Comparison { first, rest } => {
            let mut all = vec![&mut **first];
            all.extend(rest.iter_mut().map(|(_, e)| e));
            all
        }
        ExpressionKind::FunctionCall { args, .. } => args.iter_mut().collect(),
        ExpressionKind::MethodCall { object, args, .. } => {
            let mut all = vec![&mut **object];
            all.extend(args.iter_mut());
            all
        }
        ExpressionKind::Call { callee, args } => {
            let mut all = vec![&mut **callee];
            all.extend(args.iter_mut());
            all
        }
        ExpressionKind::Lambda { body, .. } => vec![body],
        ExpressionKind::Index { object, index } => vec![object, index],
        ExpressionKind::Slice { object, start, end, step } => {
            let mut all = vec![&mut **object];
            for part in [start, end, step].into_iter().flatten() {
                all.push(part);
            }
            all
        }
        ExpressionKind::FieldAccess { object, .. } => vec![object],
        ExpressionKind::Conditional { condition, then_value, else_value } => {
            vec![condition, then_value, else_value]
        }
        ExpressionKind::KeywordArg { value, .. } => vec![value],
        ExpressionKind::Comprehension { kind, clauses } => {
            let mut all: Vec<&mut Expression> = Vec::new();
            for clause in clauses {
                match clause {
                    ComprehensionClause::For { iterable, .. } => all.push(iterable),
                    ComprehensionClause::If(condition) => all.push(condition),
                }
            }
            match kind {
                ComprehensionKind::List(element) | ComprehensionKind::Set(element) => all.push(element),
                ComprehensionKind::Map(key, value) => {
                    all.push(key);
                    all.push(value);
                }
            }
            all
        }
        _ => Vec::new(),
    }
}

fn rename_block(block: &mut [Statement], renames: &HashMap<String, String>) {
    if renames.is_empty() {
        return;
    }
    for statement in block {
        for expression in statement_expressions(statement) {
            rename_expression(expression, renames);
        }
        if let StatementKind::FunctionDef { params, body, .. } = &mut statement.kind {
            let shadowed = scope_names(params, body);
            let inner = without(renames, shadowed.iter());
            rename_block(body, &inner);
        }
        for inner in child_blocks(statement) {
            rename_block(inner, renames);
        }
    }
}

fn rename_expression(expression: &mut Expression, renames: &HashMap<String, String>) {
    if let ExpressionKind::Comprehension { kind, clauses } = &mut expression.kind {
        let mut current = renames.clone();
        for clause in clauses {
            match clause {
                ComprehensionClause::For { variables, iterable, .. } => {
                    rename_expression(iterable, &current);
                    current = without(&current, variables.iter());
                }
                ComprehensionClause::If(condition) => rename_expression(condition, &current),
            }
        }
        match kind {
            ComprehensionKind::List(element) | ComprehensionKind::Set(element) => rename_expression(element, &current),
            ComprehensionKind::Map(key, value) => {
                rename_expression(key, &current);
                rename_expression(value, &current);
            }
        }
        return;
    }
    let shadowed: Vec<String> = match &mut expression.kind {
        ExpressionKind::Identifier(name) | ExpressionKind::FunctionCall { name, .. } => {
            if let Some(renamed) = renames.get(name) {
                *name = renamed.clone();
            }
            Vec::new()
        }
        ExpressionKind::Lambda { params, .. } => params.clone(),
        _ => Vec::new(),
    };
    let inner;
    let renames = if shadowed.iter().any(|name| renames.contains_key(name)) {
        inner = without(renames, shadowed.iter());
        &inner
    } else {
        renames
    };
    for child in expression_children(expression) {
        rename_expression(child, renames);
    }
}

fn check_block_no_capture(
    block: &mut [Statement],
    own: &HashSet<String>,
    outer: &HashSet<String>,
    struct_name: &str,
) -> Result<(), XeError> {
    for statement in block {
        if let StatementKind::FunctionDef { params, body, .. } = &mut statement.kind {
            let mut own = own.clone();
            own.extend(scope_names(params, body));
            check_block_no_capture(body, &own, outer, struct_name)?;
        }
        for expression in statement_expressions(statement) {
            check_no_capture(expression, own, outer, struct_name)?;
        }
        for inner in child_blocks(statement) {
            check_block_no_capture(inner, own, outer, struct_name)?;
        }
    }
    Ok(())
}

fn check_no_capture(
    expression: &mut Expression,
    own: &HashSet<String>,
    outer: &HashSet<String>,
    struct_name: &str,
) -> Result<(), XeError> {
    if let ExpressionKind::Comprehension { kind, clauses } = &mut expression.kind {
        let mut current = own.clone();
        for clause in clauses {
            match clause {
                ComprehensionClause::For { variables, iterable, .. } => {
                    check_no_capture(iterable, &current, outer, struct_name)?;
                    current.extend(variables.iter().cloned());
                }
                ComprehensionClause::If(condition) => check_no_capture(condition, &current, outer, struct_name)?,
            }
        }
        return match kind {
            ComprehensionKind::List(element) | ComprehensionKind::Set(element) => check_no_capture(element, &current, outer, struct_name),
            ComprehensionKind::Map(key, value) => {
                check_no_capture(key, &current, outer, struct_name)?;
                check_no_capture(value, &current, outer, struct_name)
            }
        };
    }
    let mut own = own.clone();
    match &expression.kind {
        ExpressionKind::Identifier(name) | ExpressionKind::FunctionCall { name, .. }
            if outer.contains(name) && !own.contains(name) =>
        {
            return Err(error(
                format!(
                    "struct '{struct_name}' is defined inside a function, so it cannot use the function's variable '{name}'; pass it in as a field or an argument"
                ),
                &expression.span,
            ));
        }
        ExpressionKind::Lambda { params, .. } => own.extend(params.iter().cloned()),
        _ => {}
    }
    for child in expression_children(expression) {
        check_no_capture(child, &own, outer, struct_name)?;
    }
    Ok(())
}
