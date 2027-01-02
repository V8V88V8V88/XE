use super::*;

pub(super) struct LoopVariables {
    pub iterable: TypedExpression,
    pub variables: Vec<(String, XeType)>,
    pub items: Vec<Option<CheckedType>>,
    pub checks: Vec<Option<Arc<CheckedType>>>,
}

pub(super) fn bare(value: &TypedExpression) -> &TypedExpression {
    match &value.kind {
        TypedExpressionKind::Wrap(inner) => bare(inner),
        _ => value,
    }
}

fn path(value: &TypedExpression) -> Option<String> {
    match &bare(value).kind {
        TypedExpressionKind::Identifier(name) => Some(crate::error::demangle(name)),
        TypedExpressionKind::FieldAccess { object, field } => Some(format!("{}.{field}", path(object)?)),
        _ => None,
    }
}

fn part_of(part: &str, value: &TypedExpression) -> String {
    match path(value) {
        Some(path) => format!("{part} of '{path}'"),
        None => format!("{part} here"),
    }
}

pub(super) fn assigned_in(body: &[Statement]) -> HashSet<String> {
    let mut names = Vec::new();
    let mut nonlocals = Vec::new();
    collect_local_names(body, &mut names, &mut nonlocals);
    nonlocal_names_deep(body, &mut names);
    collect_global_names(body, &mut names);
    names.extend(nonlocals);
    names.into_iter().collect()
}

fn list_of(item: CheckedType) -> CheckedType {
    CheckedType::collection(PlainType::List, vec![item])
}

fn merged(types: impl Iterator<Item = Option<CheckedType>>) -> Option<CheckedType> {
    let mut all = CheckedType::new(Vec::new());
    for ty in types {
        all = all.merge(ty?);
    }
    Some(all)
}

fn iterated(ty: &CheckedType) -> Option<CheckedType> {
    match ty.joined_items() {
        Some((_, items)) => items.into_iter().next(),
        None => (ty.options == [CheckedOption::Plain(PlainType::Text)]).then(|| CheckedType::plain(PlainType::Text)),
    }
}

fn has_written_type(value: &TypedExpression) -> bool {
    use TypedExpressionKind as K;
    match &value.kind {
        K::Identifier(_) | K::FieldAccess { .. } | K::FunctionCall { .. } | K::Check(_) => true,
        K::Wrap(inner) | K::Unwrap(inner, _) => has_written_type(inner),
        K::Index { object, .. } | K::Slice { object, .. } => has_written_type(object),
        K::BinaryOp { left, right, .. } => has_written_type(left) && has_written_type(right),
        K::Conditional { then_value, else_value, .. } => has_written_type(then_value) && has_written_type(else_value),
        K::BuiltinCall { builtin, args } => {
            !matches!(
                builtin,
                Builtin::Split
                    | Builtin::ReadLines
                    | Builtin::ListDir
                    | Builtin::Args
                    | Builtin::RegexSplit
                    | Builtin::ToBytes
                    | Builtin::ReadBytes
                    | Builtin::Range
            ) && args.first().is_some_and(has_written_type)
        }
        _ => false,
    }
}

pub(super) fn loop_checks(items: &[Option<CheckedType>]) -> Vec<Option<Arc<CheckedType>>> {
    let checked = |item: &CheckedType| !item.has(PlainType::Any) && !item.options.is_empty();
    items.iter().map(|item| item.as_ref().filter(|item| checked(item)).map(|item| Arc::new(item.outer()))).collect()
}

pub(super) fn place(value: TypedExpression) -> TypedExpression {
    match value.kind {
        TypedExpressionKind::Check(check)
            if check.wanted.storage().is_dynamic()
                && matches!(check.value.kind, TypedExpressionKind::Index { .. } | TypedExpressionKind::BuiltinCall { .. }) =>
        {
            TypedExpression { ty: value.ty, ..check.value }
        }
        kind => TypedExpression { kind, ..value },
    }
}

impl SemanticAnalyzer {
    pub(super) fn fits(
        &self,
        value: &TypedExpression,
        wanted: &CheckedType,
        what: &str,
        span: &Span,
    ) -> XeResult<bool> {
        let value = bare(value);
        if !wanted.has_items() {
            return reject_wrong_type(value, wanted, what, span);
        }
        match (wanted.only_items(), &value.kind) {
            (Some((PlainType::List, items)), TypedExpressionKind::List(values)) => {
                let mut all = true;
                for (index, value) in values.iter().enumerate() {
                    all &= self.fits(value, &items[0], &format!("the item at index {index} of {what}"), &value.span)?;
                }
                return Ok(all);
            }
            (Some((PlainType::Set, items)), TypedExpressionKind::Set(values)) => {
                let mut all = true;
                for value in values {
                    all &= self.fits(value, &items[0], &format!("an item of {what}"), &value.span)?;
                }
                return Ok(all);
            }
            (Some((PlainType::Map, items)), TypedExpressionKind::Map(entries)) => {
                let mut all = true;
                for (key, value) in entries {
                    all &= self.fits(key, &items[0], &format!("a key of {what}"), &key.span)?;
                    all &= self.fits(value, &items[1], &format!("a value of {what}"), &value.span)?;
                }
                return Ok(all);
            }
            _ => {}
        }
        let Some(known) = self.known_type(value) else {
            return Ok(false);
        };
        match known.fits(wanted) {
            Some(false) => {
                let got = if value.ty.is_number() { value.ty.name() } else { known.text };
                Err(XeError::new(
                    XeErrorKind::InvalidOperation(format!("{what} must be {}, got {got}", wanted.text)),
                    Some(span.clone()),
                ))
            }
            verdict => Ok(verdict == Some(true)),
        }
    }

    fn known_items(&self, value: &TypedExpression) -> Option<(PlainType, Vec<CheckedType>)> {
        let known = self.known_type(value).filter(|_| has_written_type(value))?;
        known.joined_items().filter(|(_, items)| items.iter().all(|item| !item.options.is_empty()))
    }

    pub(super) fn known_type(&self, value: &TypedExpression) -> Option<CheckedType> {
        use TypedExpressionKind as K;
        match &value.ty {
            XeType::Int => return Some(CheckedType::plain(PlainType::Int)),
            XeType::Number => return Some(CheckedType::plain(PlainType::Number)),
            XeType::Text => return Some(CheckedType::plain(PlainType::Text)),
            XeType::Boolean => return Some(CheckedType::plain(PlainType::Boolean)),
            XeType::Function => return Some(CheckedType::plain(PlainType::Function)),
            XeType::Void => return Some(CheckedType::plain(PlainType::None)),
            XeType::Struct(name) | XeType::Enum(name) => {
                return self.type_names.get(name).map(|option| CheckedType::new(vec![option.clone()]));
            }
            XeType::List | XeType::Map | XeType::Unknown => {}
        }
        let known = match &value.kind {
            K::None => Some(CheckedType::plain(PlainType::None)),
            K::Wrap(inner) | K::Unwrap(inner, _) => self.known_type(inner),
            K::Check(check) => {
                let known = self.known_type(&check.value).filter(|known| known.fits(&check.wanted) == Some(true));
                Some(known.unwrap_or_else(|| (*check.wanted).clone()))
            }
            K::Identifier(name) => {
                let (_, info) = self.find_variable(name)?;
                info.annotation.or(info.item).map(|known| (*known).clone())
            }
            K::DefaultArg { function, index } => {
                let info = self.functions.get(function)?;
                let first = info.params.len() - info.defaults.len();
                self.known_type(info.defaults.get(index.checked_sub(first)?)?)
            }
            K::FunctionCall { name, .. } => self.functions.get(name)?.returns.as_ref().map(|known| (**known).clone()),
            K::FieldAccess { object, field } => match &self.owner_type(object) {
                XeType::Struct(name) => {
                    let info = self.functions.get(name)?;
                    let index = info.param_names.iter().position(|known| known == field)?;
                    info.types.get(index)?.as_ref().map(|known| (**known).clone())
                }
                XeType::Enum(name) => {
                    let mut found = self.enums.get(name)?.iter().filter_map(|(variant, _)| {
                        let info = self.functions.get(&variant_symbol(name, variant))?;
                        let index = info.param_names.iter().position(|known| known == field)?;
                        Some(info.types.get(index)?.as_ref())
                    });
                    let known = found.next()??;
                    found.all(|other| other.is_some_and(|other| other == known)).then(|| (**known).clone())
                }
                _ => None,
            },
            K::List(items) => merged(items.iter().map(|item| self.known_type(bare(item)))).map(list_of),
            K::Set(items) => merged(items.iter().map(|item| self.known_type(bare(item))))
                .map(|item| CheckedType::collection(PlainType::Set, vec![item])),
            K::Map(entries) => {
                let keys = merged(entries.iter().map(|(key, _)| self.known_type(bare(key))));
                let values = merged(entries.iter().map(|(_, value)| self.known_type(bare(value))));
                keys.zip(values).map(|(key, value)| CheckedType::collection(PlainType::Map, vec![key, value]))
            }
            K::Index { object, .. } => match self.known_items(object)? {
                (PlainType::List, items) => items.into_iter().next(),
                (PlainType::Map, items) => items.into_iter().nth(1),
                _ => None,
            },
            K::Slice { object, .. } => {
                let (kind, items) = self.known_items(object)?;
                Some(CheckedType::collection(kind, items))
            }
            K::Conditional { then_value, else_value, .. } => {
                merged([then_value, else_value].into_iter().map(|side| self.known_type(bare(side))))
            }
            K::BinaryOp { left, op: BinaryOperator::Add, right } => {
                let (left, right) = (self.known_type(left)?, self.known_type(right)?);
                match (left.only_items(), right.only_items()) {
                    (Some((PlainType::List, a)), Some((PlainType::List, b))) => {
                        Some(list_of(a[0].clone().merge(b[0].clone())))
                    }
                    _ => None,
                }
            }
            K::BinaryOp { left, op: BinaryOperator::Multiply, right } => [left, right]
                .into_iter()
                .filter_map(|side| self.known_type(side))
                .find(|known| known.has(PlainType::List)),
            K::BuiltinCall { builtin, args } => self.known_result(*builtin, args),
            _ => None,
        };
        known.or(match &value.ty {
            XeType::List => Some(CheckedType::plain(PlainType::List)),
            XeType::Map => Some(CheckedType::plain(PlainType::Map)),
            _ => None,
        })
    }

    fn owner_type(&self, object: &TypedExpression) -> XeType {
        match &object.ty {
            XeType::Unknown => self.known_type(object).map_or(XeType::Unknown, |known| known.storage()),
            known => known.clone(),
        }
    }

    fn known_result(&self, builtin: Builtin, args: &[TypedExpression]) -> Option<CheckedType> {
        let texts = || Some(list_of(CheckedType::plain(PlainType::Text)));
        let first = args.first();
        let item = |index: usize| {
            let (_, items) = self.known_items(first?)?;
            items.get(index).cloned()
        };
        let iterated = || iterated(&self.known_type(bare(first?))?);
        match builtin {
            Builtin::Split | Builtin::ReadLines | Builtin::ListDir | Builtin::Args | Builtin::RegexSplit => texts(),
            Builtin::ToBytes | Builtin::ReadBytes => Some(list_of(CheckedType::plain(PlainType::Int))),
            Builtin::Range => {
                let whole = args.iter().all(|arg| match &arg.kind {
                    TypedExpressionKind::Unwrap(inner, _) => inner.ty == XeType::Int,
                    _ => arg.ty == XeType::Int,
                });
                Some(list_of(CheckedType::plain(if whole { PlainType::Int } else { PlainType::Number })))
            }
            Builtin::Append | Builtin::Sort | Builtin::Reverse | Builtin::Copy => {
                self.known_items(first?).map(|(kind, items)| CheckedType::collection(kind, items))
            }
            Builtin::Pop | Builtin::HeapPop => item(0),
            Builtin::Min | Builtin::Max if args.len() == 1 => iterated(),
            Builtin::MinBy | Builtin::MaxBy if args.len() == 2 => iterated(),
            Builtin::Keys => item(0).map(list_of),
            Builtin::Values => item(1).map(list_of),
            Builtin::Sorted | Builtin::ToList if !args.is_empty() => iterated().map(list_of),
            Builtin::ToList => Some(list_of(CheckedType::new(Vec::new()))),
            Builtin::Set if !args.is_empty() => {
                iterated().map(|item| CheckedType::collection(PlainType::Set, vec![item]))
            }
            Builtin::Set => Some(CheckedType::collection(PlainType::Set, vec![CheckedType::new(Vec::new())])),
            Builtin::Setdefault => item(1),
            Builtin::Get => {
                let (kind, items) = self.known_items(first?)?;
                let found = items.get(usize::from(kind == PlainType::Map))?.clone();
                let missing = match args.get(2) {
                    Some(missing) => self.known_type(bare(missing))?,
                    None => CheckedType::plain(PlainType::None),
                };
                Some(found.merge(missing))
            }
            _ => None,
        }
    }

    pub(super) fn typed_item(&self, value: TypedExpression) -> TypedExpression {
        if value.ty != XeType::Unknown
            || !matches!(value.kind, TypedExpressionKind::Index { .. } | TypedExpressionKind::BuiltinCall { .. })
            || !has_written_type(&value)
        {
            return value;
        }
        let Some(known) = self.known_type(&value) else {
            return value;
        };
        let storage = known.storage();
        if known.has(PlainType::Any) || known.options.is_empty() {
            return TypedExpression { ty: storage, ..value };
        }
        let what = match &value.kind {
            TypedExpressionKind::Index { object, .. } => part_of("an item", object),
            TypedExpressionKind::BuiltinCall { args, .. } if !args.is_empty() => part_of("an item", &args[0]),
            _ => "an item here".to_string(),
        };
        TypedExpression {
            ty: storage,
            span: value.span.clone(),
            kind: TypedExpressionKind::Check(Box::new(TypeCheck { value, wanted: Arc::new(known.outer()), what })),
        }
    }

    fn stored(&self, value: TypedExpression, wanted: &CheckedType, what: String) -> XeResult<TypedExpression> {
        let value = match value.kind {
            TypedExpressionKind::Wrap(inner) if inner.ty != XeType::Void => *inner,
            kind => TypedExpression { kind, ..value },
        };
        let span = value.span.clone();
        let value = self.checked(value, &Arc::new(wanted.clone()), what, &span)?;
        Ok(self.coerce_to_dynamic(value))
    }

    pub(super) fn check_stored_items(&self, builtin: Builtin, args: &mut [TypedExpression]) -> XeResult<()> {
        let stored: &[(usize, usize)] = match builtin {
            Builtin::Append | Builtin::HeapPush | Builtin::Add => &[(1, 0)],
            Builtin::Insert => &[(2, 0)],
            Builtin::Setdefault => &[(1, 0), (2, 1)],
            _ => return Ok(()),
        };
        let Some((kind, items)) = args.first().and_then(|object| self.known_items(object)) else {
            return Ok(());
        };
        for (arg, item) in stored {
            let part = match (kind, item) {
                (PlainType::Map, 0) => "a key",
                (PlainType::Map, _) => "a value",
                _ => "an item",
            };
            let what = part_of(part, &args[0]);
            let placeholder = Self::placeholder(&args[*arg].span);
            let value = std::mem::replace(&mut args[*arg], placeholder);
            args[*arg] = self.stored(value, &items[*item], what)?;
        }
        Ok(())
    }

    pub(super) fn check_key(&self, object: &TypedExpression, key: &TypedExpression) -> XeResult<()> {
        if let Some((PlainType::Map, items)) = self.known_items(object) {
            self.fits(key, &items[0], &part_of("a key", object), &key.span)?;
        }
        Ok(())
    }

    pub(super) fn item_assignment(
        &self,
        object: TypedExpression,
        index: TypedExpression,
        value: TypedExpression,
        op: Option<BinaryOperator>,
        span: &Span,
    ) -> XeResult<TypedStatementKind> {
        let mut index = self.coerce_to_dynamic(index);
        let mut value = self.coerce_to_dynamic(value);
        let mut check = None;
        if let Some((kind, items)) = self.known_items(&object).filter(|(kind, _)| *kind != PlainType::Set) {
            let is_map = kind == PlainType::Map;
            if is_map {
                index = self.stored(index, &items[0], part_of("a key", &object))?;
            }
            let wanted = &items[usize::from(is_map)];
            let what = part_of(if is_map { "a value" } else { "an item" }, &object);
            match op {
                None => value = self.stored(value, wanted, what)?,
                Some(op) => {
                    let current = self.typed_item(TypedExpression {
                        kind: TypedExpressionKind::Index {
                            object: Box::new(object.clone()),
                            index: Box::new(index.clone()),
                        },
                        ty: XeType::Unknown,
                        span: span.clone(),
                    });
                    let (kind, ty) = self.binary_op(current, op, bare(&value).clone(), span)?;
                    let result = TypedExpression { kind, ty, span: span.clone() };
                    let known = self.fits(&result, wanted, &what, span)?;
                    if !wanted.has(PlainType::Any) {
                        check = Some((Arc::new(if known { wanted.outer() } else { wanted.clone() }), what));
                    }
                }
            }
        }
        Ok(TypedStatementKind::IndexAssignment {
            object,
            index: Box::new(index),
            value: Box::new(value),
            op,
            check,
        })
    }

    pub(super) fn loop_items(&self, iterable: &TypedExpression, count: usize) -> Vec<Option<CheckedType>> {
        let each = |value: &TypedExpression| {
            let known = self.known_type(bare(value)).filter(|_| has_written_type(value))?;
            iterated(&known).filter(|item| !item.options.is_empty())
        };
        let mut items: Vec<Option<CheckedType>> = match (&bare(iterable).kind, count) {
            (_, 1) => vec![each(iterable)],
            (TypedExpressionKind::BuiltinCall { builtin: Builtin::Items, args }, 2) => {
                match self.known_items(&args[0]) {
                    Some((PlainType::Map, items)) => items.into_iter().map(Some).collect(),
                    _ => Vec::new(),
                }
            }
            (TypedExpressionKind::BuiltinCall { builtin: Builtin::Enumerate, args }, 2) => {
                let item = each(&args[0]);
                let index = (args.len() == 1 && item.is_some()).then(|| CheckedType::plain(PlainType::Int));
                vec![index, item]
            }
            (TypedExpressionKind::BuiltinCall { builtin: Builtin::Zip, args }, count) if args.len() == count => {
                args.iter().map(each).collect()
            }
            _ => Vec::new(),
        };
        items.resize(count, None);
        items
    }
}
