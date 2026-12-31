use std::collections::{HashMap, HashSet};

use crate::ast::*;
use crate::builtins::Builtin;
use crate::error::{Span, XeError, XeErrorKind, demangle};

const NEEDS_A_VALUE: [&str; 12] = [
    "length", "sum", "keys", "values", "items", "enumerate", "zip", "sorted", "any", "all", "contains", "get",
];
const MAY_GIVE_NONE: [&str; 4] = ["get", "regex_find", "read_line", "receive"];

pub fn check_optional_values(program: &Program) -> Vec<XeError> {
    let mut checker = Checker::default();
    checker.collect(&program.statements, true);
    if !checker.used {
        return Vec::new();
    }
    let globals = checker.types.clone();
    checker.settle(|checker| checker.block(&program.statements));
    checker.types = globals;
    checker.state = None;
    for statement in &program.statements {
        match &statement.kind {
            StatementKind::FunctionDef { .. } | StatementKind::Test { .. } => checker.settle(|checker| checker.body(statement)),
            StatementKind::StructDef { methods, .. } | StatementKind::EnumDef { methods, .. } => {
                methods.iter().for_each(|method| checker.settle(|checker| checker.body(method)));
            }
            _ => {}
        }
    }
    checker.errors
}

fn accepts_none(annotation: &TypeAnnotation) -> bool {
    let has = |plain| annotation.options.iter().any(|option| matches!(option, TypeOption::Plain(p) if *p == plain));
    has(PlainType::None) || has(PlainType::Any)
}

fn is_optional(annotation: &TypeAnnotation) -> bool {
    let plain = |option: &TypeOption, wanted| matches!(option, TypeOption::Plain(p) if *p == wanted);
    annotation.options.len() > 1
        && annotation.options.iter().any(|option| plain(option, PlainType::None))
        && !annotation.options.iter().any(|option| plain(option, PlainType::Any))
}

fn mentions_optional(annotation: &TypeAnnotation) -> bool {
    is_optional(annotation)
        || annotation.options.iter().any(|option| match option {
            TypeOption::Items(_, items) => items.iter().any(mentions_optional),
            _ => false,
        })
}

fn is_none(expression: &Expression) -> bool {
    matches!(expression.kind, ExpressionKind::None)
}

fn is_literal(expression: &Expression) -> bool {
    matches!(
        expression.kind,
        ExpressionKind::Number(_)
            | ExpressionKind::String(_)
            | ExpressionKind::Boolean(_)
            | ExpressionKind::List(_)
            | ExpressionKind::Map(_)
            | ExpressionKind::Set(_)
    )
}

fn matches_none(pattern: &Pattern) -> bool {
    match &pattern.kind {
        PatternKind::Literal(value) | PatternKind::Value(value) => is_none(value),
        PatternKind::Or(alternatives) => alternatives.iter().any(matches_none),
        _ => false,
    }
}

struct Callee {
    params: Vec<String>,
    types: Vec<Option<TypeAnnotation>>,
    returns: Option<TypeAnnotation>,
}

type Unchecked = HashSet<String>;

#[derive(Default)]
struct Exits {
    depth: usize,
    emptied: HashSet<String>,
    returns: Option<Unchecked>,
    jumps: Option<Unchecked>,
}

#[derive(Default)]
struct Loop {
    breaks: Option<Unchecked>,
    continues: Option<Unchecked>,
}

#[derive(Default)]
struct Checker {
    used: bool,
    functions: HashMap<String, std::rc::Rc<Callee>>,
    methods: HashMap<String, Vec<std::rc::Rc<Callee>>>,
    fields: HashSet<String>,
    optional_fields: HashSet<String>,
    shared: HashSet<String>,
    own_names: HashSet<String>,
    given: HashSet<String>,
    closures: HashMap<String, HashSet<String>>,
    needed: Vec<HashSet<String>>,
    exits: Vec<Exits>,
    heads: HashMap<*const Statement, Unchecked>,
    changed: bool,
    types: HashMap<String, TypeAnnotation>,
    state: Option<Unchecked>,
    loops: Vec<Loop>,
    returns: Option<TypeAnnotation>,
    silent: usize,
    depth: usize,
    errors: Vec<XeError>,
}

fn join(a: Option<Unchecked>, b: Option<Unchecked>) -> Option<Unchecked> {
    match (a, b) {
        (Some(mut a), Some(b)) => {
            a.extend(b);
            Some(a)
        }
        (a, b) => a.or(b),
    }
}

impl Checker {
    fn collect(&mut self, statements: &[Statement], top_level: bool) {
        let note = |used: &mut bool, types: &[Option<TypeAnnotation>]| {
            *used |= types.iter().flatten().any(mentions_optional);
        };
        for statement in statements {
            match &statement.kind {
                StatementKind::Assignment { name, value, .. } if !top_level && !is_none(value) => {
                    self.given.insert(name.clone());
                }
                StatementKind::Unpack { targets, .. } if !top_level => {
                    self.given.extend(targets.iter().filter_map(|target| match &target.kind {
                        ExpressionKind::Identifier(name) => Some(name.clone()),
                        _ => None,
                    }));
                }
                StatementKind::For { variables, .. } if !top_level => self.given.extend(variables.iter().cloned()),
                _ => {}
            }
            match &statement.kind {
                StatementKind::Assignment { name, annotation: Some(annotation), .. }
                | StatementKind::Const { name, annotation: Some(annotation), .. } => {
                    self.used |= mentions_optional(annotation);
                    if top_level {
                        self.types.insert(name.clone(), annotation.clone());
                    }
                }
                StatementKind::Global { names } | StatementKind::Nonlocal { names } => {
                    self.shared.extend(names.iter().cloned());
                }
                StatementKind::FunctionDef { name, params, types, body, .. } => {
                    note(&mut self.used, &types.params);
                    note(&mut self.used, std::slice::from_ref(&types.returns));
                    if top_level {
                        self.define(name, params, &types.params, &types.returns);
                    }
                    self.collect(body, false);
                }
                StatementKind::StructDef { name, fields, types, methods, .. } => {
                    note(&mut self.used, types);
                    for (field, annotation) in fields.iter().zip(types) {
                        if annotation.as_ref().is_some_and(is_optional) {
                            self.optional_fields.insert(field.clone());
                        }
                    }
                    self.define(name, fields, types, &None);
                    self.fields.extend(fields.iter().cloned());
                    self.collect_methods(methods);
                }
                StatementKind::EnumDef { methods, .. } => self.collect_methods(methods),
                StatementKind::If { then_block, else_block, .. } => {
                    self.collect(then_block, top_level);
                    self.collect(else_block.as_deref().unwrap_or_default(), top_level);
                }
                StatementKind::While { body, .. }
                | StatementKind::Repeat { body, .. }
                | StatementKind::For { body, .. } => self.collect(body, top_level),
                StatementKind::Test { body, .. } => self.collect(body, false),
                StatementKind::Try { body, handler, finally, .. } => {
                    self.collect(body, top_level);
                    self.collect(handler.as_deref().unwrap_or_default(), top_level);
                    self.collect(finally.as_deref().unwrap_or_default(), top_level);
                }
                StatementKind::Match { cases, .. } => {
                    cases.iter().for_each(|case| self.collect(&case.body, top_level));
                }
                _ => {}
            }
        }
        if top_level {
            self.state = Some(HashSet::new());
        }
    }

    fn collect_methods(&mut self, methods: &[Statement]) {
        for method in methods {
            if let StatementKind::FunctionDef { name, params, types, .. } = &method.kind {
                let callee =
                    Callee { params: params.clone(), types: types.params.clone(), returns: types.returns.clone() };
                self.methods.entry(name.clone()).or_default().push(std::rc::Rc::new(callee));
            }
        }
        self.collect(methods, false);
    }

    fn define(
        &mut self,
        name: &str,
        params: &[String],
        types: &[Option<TypeAnnotation>],
        returns: &Option<TypeAnnotation>,
    ) {
        let callee = Callee { params: params.to_vec(), types: types.to_vec(), returns: returns.clone() };
        self.functions.insert(name.to_string(), std::rc::Rc::new(callee));
    }

    fn report(&mut self, why: String, span: &Span) {
        let place = |span: &Span| (span.line, span.column, span.source_name.clone());
        let seen = self.errors.iter().any(|error| error.span.as_ref().is_some_and(|known| place(known) == place(span)));
        if self.silent == 0 && self.state.is_some() && !seen {
            self.errors.push(XeError::new(XeErrorKind::InvalidOperation(why), Some(span.clone())));
        }
    }

    fn unchecked(&self, name: &str) -> bool {
        self.state.as_ref().is_some_and(|state| state.contains(name))
    }

    fn set(&mut self, name: &str, unchecked: bool) {
        if let Some(needed) = self.needed.last_mut().filter(|_| !self.shared.contains(name)) {
            needed.remove(name);
        }
        if let Some(state) = &mut self.state {
            if unchecked {
                for exits in &mut self.exits {
                    exits.emptied.insert(name.to_string());
                }
            }
            if unchecked {
                state.insert(name.to_string());
            } else {
                state.remove(name);
            }
        }
    }

    fn body(&mut self, statement: &Statement) {
        let outer = (self.state.clone(), self.types.clone(), std::mem::take(&mut self.loops), self.returns.take());
        let exits = std::mem::take(&mut self.exits);
        self.needed.push(HashSet::new());
        let functions = self.functions.clone();
        let own_names = self.own_names.clone();
        if let StatementKind::FunctionDef { body, .. } | StatementKind::Test { body, .. } = &statement.kind {
            self.own_names.extend(crate::semantic::assigned_names(body));
        }
        if self.state.is_none() {
            let optional = self.types.iter().filter(|(_, annotation)| is_optional(annotation));
            self.state = Some(optional.map(|(name, _)| name.clone()).collect());
        }
        self.depth += 1;
        match &statement.kind {
            StatementKind::FunctionDef { params, defaults, types, body, .. } => {
                for (param, annotation) in params.iter().zip(&types.params) {
                    self.types.remove(param);
                    self.own_names.insert(param.clone());
                    if let Some(annotation) = annotation {
                        self.types.insert(param.clone(), annotation.clone());
                    }
                    self.set(param, annotation.as_ref().is_some_and(is_optional));
                }
                for default in defaults {
                    self.value(default);
                }
                self.returns = types.returns.clone();
                self.block(body);
            }
            StatementKind::Test { body, .. } => self.block(body),
            _ => {}
        }
        self.depth -= 1;
        self.functions = functions;
        self.own_names = own_names;
        self.exits = exits;
        let needed = self.needed.pop().unwrap_or_default();
        if let (StatementKind::FunctionDef { name, .. }, true) = (&statement.kind, self.depth > 0) {
            self.closures.insert(name.clone(), needed);
        }
        (self.state, self.types, self.loops, self.returns) = outer;
    }

    fn block(&mut self, statements: &[Statement]) {
        for statement in statements {
            self.statement(statement);
        }
    }

    fn assign(&mut self, name: &str, value: &Expression, annotation: &Option<TypeAnnotation>) {
        if let Some(annotation) = annotation {
            self.types.insert(name.to_string(), annotation.clone());
        }
        self.closures.remove(name);
        if let ExpressionKind::Lambda { params, body } = &value.kind {
            let needed = self.lambda(params, body);
            self.closures.insert(name.to_string(), needed);
            self.set(name, false);
            return;
        }
        let wanted = self.types.get(name).cloned();
        if wanted.as_ref().is_some_and(|wanted| !accepts_none(wanted)) {
            self.need(value);
            self.set(name, false);
            return;
        }
        let known = self.value(value).is_some();
        let optional = wanted.as_ref().is_some_and(is_optional);
        self.set(name, known || optional && self.may_be_none(value));
    }

    fn loop_items(&self, iterable: &Expression, count: usize) -> Vec<Option<TypeAnnotation>> {
        let items = |value: &Expression| {
            let options = &self.annotation(value)?.options;
            let mut options = options.iter().filter(|option| !matches!(option, TypeOption::Plain(PlainType::None)));
            match (options.next(), options.next()) {
                (Some(TypeOption::Items(_, items)), None) => Some(items.iter().cloned().map(Some).collect::<Vec<_>>()),
                _ => None,
            }
        };
        let first = |value: &Expression| items(value).and_then(|items| items.into_iter().next().flatten());
        if let ExpressionKind::FunctionCall { name, args } = &iterable.kind {
            match name.as_str() {
                _ if self.own_names.contains(name) => return Vec::new(),
                "enumerate" if count == 2 && !args.is_empty() => return vec![None, first(&args[0])],
                "zip" if count == args.len() => return args.iter().map(first).collect(),
                _ => {}
            }
        }
        let called = match &iterable.kind {
            ExpressionKind::MethodCall { object, method, function: None, args } if args.is_empty() => {
                Some((method.as_str(), &**object))
            }
            ExpressionKind::FunctionCall { name, args } if args.len() == 1 => Some((name.as_str(), &args[0])),
            _ => None,
        };
        let found = match (called, count) {
            (Some(("items", map)), 2) => items(map),
            (Some(("values", map)), 1) => items(map).map(|items| items.into_iter().skip(1).collect()),
            (None, 1) => items(iterable),
            _ => None,
        };
        found.unwrap_or_default()
    }

    fn annotation(&self, value: &Expression) -> Option<&TypeAnnotation> {
        match &value.kind {
            ExpressionKind::Identifier(name) => self.types.get(name),
            ExpressionKind::Slice { object, .. } => self.annotation(object),
            ExpressionKind::Index { object, .. } => {
                let mut items = self.annotation(object)?.options.iter().filter_map(|option| match option {
                    TypeOption::Items(_, items) => items.last(),
                    _ => None,
                });
                items.next().filter(|_| items.next().is_none())
            }
            _ => None,
        }
    }

    fn loop_variables(&mut self, iterable: &Expression, variables: &[String], assigned: &HashSet<String>) {
        let mut items = self.loop_items(iterable, variables.len());
        items.resize(variables.len(), None);
        for (name, item) in variables.iter().zip(items) {
            self.set(name, item.as_ref().is_some_and(is_optional));
            match item.filter(|_| !assigned.contains(name)) {
                Some(item) => self.types.insert(name.clone(), item),
                None => self.types.remove(name),
            };
        }
    }

    fn may_be_none(&self, value: &Expression) -> bool {
        let gives_none = |name: &str, given: usize| MAY_GIVE_NONE.contains(&name) && !(name == "get" && given > 2);
        match &value.kind {
            ExpressionKind::None => true,
            ExpressionKind::FunctionCall { name, args } => gives_none(name, args.len()),
            ExpressionKind::MethodCall { method, function: None, args, .. } => gives_none(method, args.len() + 1),
            ExpressionKind::FieldAccess { field, .. } => self.optional_fields.contains(field),
            ExpressionKind::Index { object, .. } => self.annotation(object).is_some_and(|known| {
                known.options.iter().any(|option| match option {
                    TypeOption::Items(_, items) => items.last().is_some_and(is_optional),
                    _ => false,
                })
            }),
            ExpressionKind::Conditional { then_value, else_value, .. } => {
                self.may_be_none(then_value) || self.may_be_none(else_value)
            }
            _ => false,
        }
    }

    fn repeated(&mut self, place: &Statement, step: impl Fn(&mut Self), leave: impl Fn(&mut Self)) {
        let place = std::ptr::from_ref(place);
        let head = join(self.heads.get(&place).cloned(), self.state.take());
        self.state = head.clone();
        self.loops.push(Loop::default());
        step(self);
        let done = self.loops.pop().unwrap_or_default();
        let next = join(head.clone(), join(self.state.take(), done.continues));
        if next != head {
            self.changed = true;
        }
        if let Some(next) = &next {
            self.heads.insert(place, next.clone());
        }
        self.state = next;
        leave(self);
        self.state = join(self.state.take(), done.breaks);
    }

    fn settle(&mut self, run: impl Fn(&mut Self)) {
        let start = (self.state.clone(), self.types.clone(), self.errors.len());
        loop {
            self.changed = false;
            self.closures.clear();
            run(self);
            if !self.changed {
                return;
            }
            self.state = start.0.clone();
            self.types = start.1.clone();
            self.errors.truncate(start.2);
        }
    }

    fn try_block(
        &mut self,
        body: &[Statement],
        catch_variable: Option<&String>,
        handler: Option<&Vec<Statement>>,
        finally: Option<&Vec<Statement>>,
    ) {
        let before = self.state.clone();
        self.exits.push(Exits { depth: self.loops.len(), ..Exits::default() });
        self.block(body);
        let mut stopped = before;
        if let (Some(stopped), Some(exits)) = (&mut stopped, self.exits.last()) {
            stopped.extend(exits.emptied.iter().cloned());
        }
        if let Some(handler) = handler {
            let after = std::mem::replace(&mut self.state, stopped.take());
            if let Some(name) = catch_variable {
                self.set(name, false);
            }
            self.block(handler);
            self.state = join(self.state.take(), after);
        }
        let exits = self.exits.pop().unwrap_or_default();
        if let Some(finally) = finally {
            let after = self.state.take();
            let left = join(exits.returns.clone(), exits.jumps.clone());
            self.state = join(after.clone(), join(left, stopped));
            self.block(finally);
            self.state = after;
            self.silent += 1;
            self.block(finally);
            self.silent -= 1;
        }
        if let Some(outer) = self.exits.last_mut() {
            outer.returns = join(outer.returns.take(), exits.returns);
            if outer.depth == exits.depth {
                outer.jumps = join(outer.jumps.take(), exits.jumps);
            }
        }
    }

    fn statement(&mut self, statement: &Statement) {
        match &statement.kind {
            StatementKind::Assignment { name, value, annotation } | StatementKind::Const { name, value, annotation } => {
                self.assign(name, value, annotation);
            }
            StatementKind::If { condition, then_block, else_block } => {
                self.value(condition);
                let before = self.state.clone();
                self.narrow(condition, true);
                self.block(then_block);
                let after = std::mem::replace(&mut self.state, before);
                self.narrow(condition, false);
                self.block(else_block.as_deref().unwrap_or_default());
                self.state = join(after, self.state.take());
            }
            StatementKind::While { condition, body } => {
                self.repeated(
                    statement,
                    |checker| {
                        checker.value(condition);
                        checker.narrow(condition, true);
                        checker.block(body);
                    },
                    |checker| checker.narrow(condition, false),
                );
            }
            StatementKind::Repeat { count, body } => {
                self.need(count);
                self.repeated(statement, |checker| checker.block(body), |_| {});
            }
            StatementKind::For { variables, iterable, body } => {
                self.need(iterable);
                let outside: Vec<bool> = variables.iter().map(|name| self.unchecked(name)).collect();
                let emptied: Vec<HashSet<String>> = self.exits.iter().map(|exits| exits.emptied.clone()).collect();
                let types: Vec<Option<TypeAnnotation>> = variables.iter().map(|name| self.types.get(name).cloned()).collect();
                let assigned = crate::semantic::assigned_names(body);
                self.repeated(
                    statement,
                    |checker| {
                        checker.loop_variables(iterable, variables, &assigned);
                        checker.block(body);
                    },
                    |_| {},
                );
                for (name, known) in variables.iter().zip(types) {
                    match known {
                        Some(known) => self.types.insert(name.clone(), known),
                        None => self.types.remove(name),
                    };
                }
                for (name, unchecked) in variables.iter().zip(outside) {
                    if let Some(state) = &mut self.state {
                        if unchecked {
                            state.insert(name.clone());
                        } else {
                            state.remove(name);
                        }
                    }
                    for (exits, before) in self.exits.iter_mut().zip(&emptied) {
                        if !before.contains(name) {
                            exits.emptied.remove(name);
                        }
                    }
                }
            }
            StatementKind::FunctionDef { name, params, types, .. } => {
                if self.depth > 0 {
                    self.define(name, params, &types.params, &types.returns);
                    self.body(statement);
                }
            }
            StatementKind::Unpack { targets, value } => {
                self.need(value);
                for target in targets {
                    match &target.kind {
                        ExpressionKind::Identifier(name) => self.set(name, false),
                        _ => drop(self.value(target)),
                    }
                }
            }
            StatementKind::Match { subject, cases } => self.cases(subject, cases),
            StatementKind::IndexAssignment { object, index, value, .. } => {
                self.position(object, index);
                self.value(value);
            }
            StatementKind::FieldAssignment { object, value, .. } => {
                self.need(object);
                self.value(value);
            }
            StatementKind::Try { body, catch_variable, handler, finally } => {
                self.try_block(body, catch_variable.as_ref(), handler.as_ref(), finally.as_ref());
            }
            StatementKind::Return { value } => {
                if let Some(value) = value {
                    match &self.returns {
                        Some(wanted) if !accepts_none(wanted) => self.need(value),
                        _ => drop(self.value(value)),
                    }
                }
                let state = self.state.take();
                if let Some(exits) = self.exits.last_mut() {
                    exits.returns = join(exits.returns.take(), state);
                }
            }
            StatementKind::Break | StatementKind::Continue => {
                let state = self.state.take();
                if let Some(exits) = self.exits.last_mut().filter(|exits| exits.depth == self.loops.len()) {
                    exits.jumps = join(exits.jumps.take(), state.clone());
                }
                if let Some(current) = self.loops.last_mut() {
                    let place = match statement.kind {
                        StatementKind::Break => &mut current.breaks,
                        _ => &mut current.continues,
                    };
                    *place = join(place.take(), state);
                }
            }
            StatementKind::Expression(expression) => {
                self.value(expression);
                if let ExpressionKind::FunctionCall { name, args } = &expression.kind {
                    match name.as_str() {
                        "error" | "exit" => self.state = None,
                        "assert" if !args.is_empty() => self.narrow(&args[0], true),
                        _ => {}
                    }
                }
            }
            _ => {}
        }
    }

    fn cases(&mut self, subject: &Expression, cases: &[MatchCase]) {
        let mut unchecked = self.value(subject).is_some();
        let variable = match &subject.kind {
            ExpressionKind::Identifier(name) => Some(name),
            _ => None,
        };
        let mut left = self.state.clone();
        let mut end = None;
        for case in cases {
            self.state = left.clone();
            let takes_none = case.pattern.is_irrefutable() || matches_none(&case.pattern);
            if let Some(name) = variable.filter(|_| !takes_none) {
                self.set(name, false);
            }
            let mut captures = Vec::new();
            case.pattern.capture_names(&mut captures);
            let whole = matches!(case.pattern.kind, PatternKind::Capture(_));
            captures.iter().for_each(|name| self.set(name, whole && unchecked));
            if let Some(guard) = &case.guard {
                self.value(guard);
                self.narrow(guard, true);
            }
            self.block(&case.body);
            end = join(end, self.state.take());
            if case.guard.is_none() && takes_none {
                unchecked = false;
                if case.pattern.is_irrefutable() {
                    left = None;
                } else if let (Some(name), Some(left)) = (variable, &mut left) {
                    left.remove(name);
                }
            }
        }
        self.state = join(end, left);
    }

    fn narrow(&mut self, condition: &Expression, truth: bool) {
        match &condition.kind {
            ExpressionKind::Boolean(value) if *value != truth => self.state = None,
            ExpressionKind::Identifier(name) if truth => self.set(name, false),
            ExpressionKind::UnaryOp { op: UnaryOperator::Not, operand } => self.narrow(operand, !truth),
            ExpressionKind::BinaryOp { left, op: op @ (BinaryOperator::And | BinaryOperator::Or), right } => {
                let both = (*op == BinaryOperator::And) == truth;
                if both {
                    self.narrow(left, truth);
                    self.narrow(right, truth);
                } else {
                    let before = self.state.clone();
                    self.narrow(left, truth);
                    let first = std::mem::replace(&mut self.state, before);
                    self.narrow(left, !truth);
                    self.narrow(right, truth);
                    self.state = join(first, self.state.take());
                }
            }
            ExpressionKind::BinaryOp { left, op, right } => self.narrow_comparison(left, *op, right, truth),
            _ => {}
        }
    }

    fn narrow_comparison(&mut self, left: &Expression, op: BinaryOperator, right: &Expression, truth: bool) {
        let equal = match op {
            BinaryOperator::Equal => truth,
            BinaryOperator::NotEqual => !truth,
            BinaryOperator::In if truth => {
                let may_hold_none = match &right.kind {
                    ExpressionKind::List(items) | ExpressionKind::Set(items) => {
                        items.iter().any(|item| match &item.kind {
                            ExpressionKind::Identifier(name) => self.unchecked(name),
                            _ => self.may_be_none(item),
                        })
                    }
                    _ => false,
                };
                if let (ExpressionKind::Identifier(name), false) = (&left.kind, may_hold_none) {
                    self.set(name, false);
                }
                return;
            }
            _ => return,
        };
        for (side, other) in [(left, right), (right, left)] {
            let has_value = match &side.kind {
                ExpressionKind::FunctionCall { name, args } if name == "type" && args.len() == 1 => match &other.kind {
                    ExpressionKind::String(text) => Some((&args[0], (text != "none") == equal)),
                    _ => None,
                },
                _ if is_none(other) => Some((side, !equal)),
                _ if is_literal(other) => Some((side, equal)),
                _ => None,
            };
            if let Some((Expression { kind: ExpressionKind::Identifier(name), .. }, true)) = has_value {
                self.set(name, false);
            }
        }
    }

    fn position(&mut self, object: &Expression, index: &Expression) {
        let sequence = |annotation: &TypeAnnotation| {
            annotation.options.iter().all(|option| {
                matches!(
                    option,
                    TypeOption::Plain(PlainType::List | PlainType::Text | PlainType::None)
                        | TypeOption::Items(PlainType::List, _)
                )
            })
        };
        self.need(object);
        let counted = match &object.kind {
            ExpressionKind::List(_) | ExpressionKind::String(_) => true,
            ExpressionKind::Identifier(name) => self.types.get(name).is_some_and(sequence),
            _ => false,
        };
        if counted {
            self.need(index);
        } else {
            self.value(index);
        }
    }

    fn lambda(&mut self, params: &[String], body: &Expression) -> HashSet<String> {
        self.needed.push(HashSet::new());
        self.scoped(params, |checker| drop(checker.value(body)));
        let mut needed = self.needed.pop().unwrap_or_default();
        needed.retain(|name| !params.contains(name));
        needed
    }

    fn use_closure(&mut self, name: &str, span: &Span) {
        let captured = self.closures.get(name).into_iter().flatten();
        let mut empty: Vec<&String> = captured.filter(|captured| self.unchecked(captured)).collect();
        empty.sort();
        if let Some(captured) = empty.first() {
            let (name, captured) = (demangle(name), demangle(captured));
            self.report(format!("'{name}' uses '{captured}', which may be none here; check it first"), span);
        }
    }

    fn method(&self, method: &str, function: Option<&String>) -> Option<std::rc::Rc<Callee>> {
        let known = self.methods.get(method);
        match (known.map(Vec::as_slice), function) {
            (None, Some(function)) => self.functions.get(function).cloned(),
            (Some([callee]), _) if Builtin::from_name(method).is_none() && !self.fields.contains(method) => {
                Some(callee.clone())
            }
            _ => None,
        }
    }

    fn need(&mut self, expression: &Expression) {
        if let ExpressionKind::Identifier(name) = &expression.kind {
            for needed in &mut self.needed {
                needed.insert(name.clone());
            }
        }
        let Some(name) = self.value(expression) else {
            return;
        };
        let shown = demangle(&name);
        let why = match name.ends_with(')') {
            true => format!("'{shown}' may give none here; keep the result in a variable and check it first"),
            false => format!("'{shown}' may be none here; check it first, for example with 'if {shown} != none:'"),
        };
        self.report(why, &expression.span);
        if let ExpressionKind::Identifier(name) = &expression.kind {
            self.set(name, false);
        }
    }

    fn is_number(&self, expression: &Expression) -> bool {
        use BinaryOperator::{Add, Divide, FloorDivide, Modulo, Multiply, Power, Subtract};
        let numeric = |annotation: &TypeAnnotation| {
            annotation.options.iter().all(|option| {
                matches!(option, TypeOption::Plain(PlainType::Int | PlainType::Float | PlainType::Number | PlainType::None))
            })
        };
        match &expression.kind {
            ExpressionKind::Number(_) => true,
            ExpressionKind::UnaryOp { op, .. } => *op != UnaryOperator::Not,
            ExpressionKind::BinaryOp { op: Subtract | Divide | FloorDivide | Modulo | Power, .. } => true,
            ExpressionKind::BinaryOp { left, op: Add | Multiply, right } => self.is_number(left) && self.is_number(right),
            ExpressionKind::Identifier(name) => self.types.get(name).is_some_and(numeric),
            ExpressionKind::FunctionCall { name, .. } => {
                name == "length"
                    || self.functions.get(name).is_some_and(|callee| callee.returns.as_ref().is_some_and(numeric))
            }
            _ => false,
        }
    }

    fn arguments(&mut self, callee: Option<&Callee>, args: &[Expression], first: usize) {
        for (index, arg) in args.iter().enumerate() {
            let (index, arg) = match &arg.kind {
                ExpressionKind::KeywordArg { name, value } => {
                    (callee.and_then(|callee| callee.params.iter().position(|param| param == name)), &**value)
                }
                _ => (Some(index + first), arg),
            };
            let wanted = callee.zip(index).and_then(|(callee, index)| callee.types.get(index)?.as_ref());
            if wanted.is_some_and(|wanted| !accepts_none(wanted)) {
                self.need(arg);
            } else {
                self.value(arg);
            }
        }
    }

    fn builtin_arguments(&mut self, name: &str, args: &[Expression], first: usize) {
        let params = Builtin::from_name(name).map(|builtin| builtin.signature().params).unwrap_or_default();
        for (index, arg) in args.iter().enumerate() {
            let wanted = params.get(index + first);
            let value = NEEDS_A_VALUE.contains(&name) && index + first == 0;
            if value || wanted.is_some_and(|wanted| *wanted != XeType::Unknown) {
                self.need(arg);
            } else {
                self.value(arg);
            }
        }
    }

    fn after_call(&mut self) {
        if let Some(state) = &mut self.state {
            state.retain(|name| !self.shared.contains(name) || !self.given.contains(name));
        }
    }

    fn scoped(&mut self, names: &[String], work: impl FnOnce(&mut Self)) {
        let before = (self.state.clone(), self.types.clone());
        for name in names {
            self.set(name, false);
            self.types.remove(name);
        }
        work(self);
        (self.state, self.types) = before;
    }

    fn value(&mut self, expression: &Expression) -> Option<String> {
        match &expression.kind {
            ExpressionKind::Identifier(name) => {
                self.use_closure(name, &expression.span);
                return self.unchecked(name).then(|| name.clone());
            }
            ExpressionKind::List(items) | ExpressionKind::Set(items) => {
                items.iter().for_each(|item| drop(self.value(item)));
            }
            ExpressionKind::Map(entries) => {
                for (key, value) in entries {
                    self.value(key);
                    self.value(value);
                }
            }
            ExpressionKind::BinaryOp { left, op, right } => self.binary(left, *op, right),
            ExpressionKind::UnaryOp { op: UnaryOperator::Not, operand } => drop(self.value(operand)),
            ExpressionKind::UnaryOp { operand, .. } => self.need(operand),
            ExpressionKind::Comparison { first, rest } => {
                self.need(first);
                rest.iter().for_each(|(_, operand)| self.need(operand));
            }
            ExpressionKind::FunctionCall { name, args } => {
                if self.unchecked(name) {
                    self.need(&Expression {
                        kind: ExpressionKind::Identifier(name.clone()),
                        span: expression.span.clone(),
                    });
                }
                self.use_closure(name, &expression.span);
                let callee = self.functions.get(name).cloned();
                if callee.is_none() && Builtin::from_name(name).is_some() {
                    self.builtin_arguments(name, args, 0);
                } else {
                    self.arguments(callee.as_deref(), args, 0);
                }
                if callee.is_some() || Builtin::from_name(name).is_none() {
                    self.after_call();
                }
                if callee.is_some_and(|callee| callee.returns.as_ref().is_some_and(is_optional)) {
                    return Some(format!("{name}()"));
                }
            }
            ExpressionKind::MethodCall { object, method, function, args } => {
                let builtin = Builtin::from_name(method).is_some() && function.is_none();
                let own = self.methods.contains_key(method) || self.fields.contains(method);
                let callee = self.method(method, function.as_ref());
                if builtin && !own {
                    self.builtin_arguments(method, std::slice::from_ref(object), 0);
                    self.builtin_arguments(method, args, 1);
                } else {
                    if function.is_none() && !builtin {
                        self.need(object);
                    } else if function.is_some() {
                        self.arguments(callee.as_deref(), std::slice::from_ref(object), 0);
                    } else {
                        self.value(object);
                    }
                    self.arguments(callee.as_deref(), args, 1);
                }
                if !builtin || own {
                    self.after_call();
                }
                if callee.is_some_and(|callee| callee.returns.as_ref().is_some_and(is_optional)) {
                    return Some(format!("{method}()"));
                }
            }
            ExpressionKind::Call { callee, args } => {
                self.need(callee);
                self.arguments(None, args, 0);
                self.after_call();
            }
            ExpressionKind::Lambda { params, body } => drop(self.lambda(params, body)),
            ExpressionKind::Index { object, index } => self.position(object, index),
            ExpressionKind::Slice { object, start, end, step } => {
                self.need(object);
                for bound in [start, end, step].into_iter().flatten() {
                    self.need(bound);
                }
            }
            ExpressionKind::FieldAccess { object, .. } => self.need(object),
            ExpressionKind::Conditional { condition, then_value, else_value } => {
                self.value(condition);
                let before = self.state.clone();
                self.narrow(condition, true);
                let first = self.value(then_value);
                let after = std::mem::replace(&mut self.state, before);
                self.narrow(condition, false);
                let second = self.value(else_value);
                self.state = join(after, self.state.take());
                return first.or(second);
            }
            ExpressionKind::Comprehension { kind, clauses } => {
                self.scoped(&[], |checker| {
                    for clause in clauses {
                        match clause {
                            ComprehensionClause::For { variables, iterable, .. } => {
                                checker.need(iterable);
                                checker.loop_variables(iterable, variables, &HashSet::new());
                            }
                            ComprehensionClause::If(condition) => {
                                checker.value(condition);
                                checker.narrow(condition, true);
                            }
                        }
                    }
                    match kind {
                        ComprehensionKind::List(item) | ComprehensionKind::Set(item) => drop(checker.value(item)),
                        ComprehensionKind::Map(key, value) => {
                            checker.value(key);
                            checker.value(value);
                        }
                    }
                });
            }
            ExpressionKind::KeywordArg { value, .. } => return self.value(value),
            ExpressionKind::Number(_)
            | ExpressionKind::String(_)
            | ExpressionKind::Boolean(_)
            | ExpressionKind::None => {}
        }
        None
    }

    fn binary(&mut self, left: &Expression, op: BinaryOperator, right: &Expression) {
        use BinaryOperator::{Add, And, Equal, In, NotEqual, NotIn, Or};
        match op {
            And | Or => {
                self.value(left);
                let before = self.state.clone();
                self.narrow(left, op == And);
                self.value(right);
                self.state = before;
            }
            Equal | NotEqual => {
                self.value(left);
                self.value(right);
            }
            In | NotIn => {
                self.value(left);
                self.need(right);
            }
            Add => {
                let fails = |checker: &Self, other: &Expression| {
                    checker.is_number(other) || matches!(other.kind, ExpressionKind::List(_))
                };
                for (side, other) in [(left, right), (right, left)] {
                    if fails(self, other) {
                        self.need(side);
                    } else {
                        self.value(side);
                    }
                }
            }
            _ => {
                self.need(left);
                self.need(right);
            }
        }
    }
}
