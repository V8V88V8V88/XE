mod xe_rust_types {
    pub use std::collections::{BTreeMap, BTreeSet};

    pub type XeOutcome<T> = std::result::Result<T, Box<dyn std::error::Error>>;

    #[derive(Debug, Clone)]
    pub enum Value {
        None,
        Boolean(bool),
        Int(i64),
        Float(f64),
        Text(String),
        List(Vec<Value>),
        Map(BTreeMap<Value, Value>),
        Set(BTreeSet<Value>),
    }

    impl Value {
        fn rank(&self) -> u8 {
            match self {
                Value::None => 0,
                Value::Boolean(_) => 1,
                Value::Int(_) | Value::Float(_) => 2,
                Value::Text(_) => 3,
                Value::List(_) => 4,
                Value::Map(_) => 5,
                Value::Set(_) => 6,
            }
        }
    }

    impl Ord for Value {
        fn cmp(&self, other: &Self) -> std::cmp::Ordering {
            match (self, other) {
                (Value::Boolean(a), Value::Boolean(b)) => a.cmp(b),
                (Value::Int(a), Value::Int(b)) => a.cmp(b),
                (Value::Float(a), Value::Float(b)) => a.total_cmp(b),
                (Value::Int(a), Value::Float(b)) => (*a as f64).total_cmp(b).then(std::cmp::Ordering::Less),
                (Value::Float(a), Value::Int(b)) => a.total_cmp(&(*b as f64)).then(std::cmp::Ordering::Greater),
                (Value::Text(a), Value::Text(b)) => a.cmp(b),
                (Value::List(a), Value::List(b)) => a.cmp(b),
                (Value::Map(a), Value::Map(b)) => a.cmp(b),
                (Value::Set(a), Value::Set(b)) => a.cmp(b),
                _ => self.rank().cmp(&other.rank()),
            }
        }
    }

    impl PartialOrd for Value {
        fn partial_cmp(&self, other: &Self) -> Option<std::cmp::Ordering> {
            Some(self.cmp(other))
        }
    }

    impl PartialEq for Value {
        fn eq(&self, other: &Self) -> bool {
            self.cmp(other) == std::cmp::Ordering::Equal
        }
    }

    impl Eq for Value {}

    impl From<bool> for Value {
        fn from(value: bool) -> Self {
            Value::Boolean(value)
        }
    }

    impl From<i64> for Value {
        fn from(value: i64) -> Self {
            Value::Int(value)
        }
    }

    impl From<f64> for Value {
        fn from(value: f64) -> Self {
            Value::Float(value)
        }
    }

    impl From<String> for Value {
        fn from(value: String) -> Self {
            Value::Text(value)
        }
    }

    impl From<&str> for Value {
        fn from(value: &str) -> Self {
            Value::Text(value.to_string())
        }
    }

    impl<T: Into<Value>> From<Vec<T>> for Value {
        fn from(items: Vec<T>) -> Self {
            Value::List(items.into_iter().map(Into::into).collect())
        }
    }

    impl<T: Into<Value>> From<Option<T>> for Value {
        fn from(value: Option<T>) -> Self {
            value.map_or(Value::None, Into::into)
        }
    }
}

use xe_rust_types::Value as XeRustValue;

thread_local! {
    static XE_IN_RUST: std::cell::Cell<bool> = const { std::cell::Cell::new(false) };
}

fn xe_rust_hook() {
    let others = std::panic::take_hook();
    std::panic::set_hook(Box::new(move |failure| {
        if let Some(place) = failure.location()
            && let Some(name) = place.file().rsplit(['/', '\\']).next()
        {
            let line = place.line() as usize;
            let found = XE_RUST_LINES.iter().find(|(file, first, last, _)| *file == name && (*first..=*last).contains(&line));
            if let Some((_, first, _, id)) = found {
                xe_loc(id + line - first);
            }
        }
        if !XE_IN_RUST.get() {
            others(failure);
        }
    }));
}

fn xe_rust_call<T>(call: impl FnOnce() -> Result<T, Box<dyn std::error::Error>>) -> T {
    XE_IN_RUST.set(true);
    let outcome = std::panic::catch_unwind(std::panic::AssertUnwindSafe(call));
    XE_IN_RUST.set(false);
    match outcome {
        Ok(Ok(value)) => value,
        Ok(Err(error)) => xe_raise("Error", &error.to_string()),
        Err(payload) => {
            let text = match (payload.downcast_ref::<&str>(), payload.downcast_ref::<String>()) {
                (Some(text), _) => text,
                (_, Some(text)) => text.as_str(),
                _ => "the Rust code stopped with a panic",
            };
            let text = text.strip_prefix("called `Result::unwrap()` on an `Err` value: ").unwrap_or(text);
            xe_raise("Error", text)
        }
    }
}

fn xe_rust_mismatch(wanted: &str, value: &XeValue) -> ! {
    xe_raise("TypeError", &format!("Rust code expected {wanted}, got {}", value.type_name()))
}

trait XeRust: Sized {
    fn from_xe(value: &XeValue) -> Self;
    fn into_xe(self) -> XeValue;

    fn from_items(items: &XeItems) -> Vec<Self> {
        items.iter().map(|item| Self::from_xe(&item)).collect()
    }

    fn into_items(items: Vec<Self>) -> XeItems {
        XeItems::from_vec(items.into_iter().map(Self::into_xe).collect())
    }
}

impl XeRust for i64 {
    fn from_xe(value: &XeValue) -> Self {
        match value {
            XeValue::Number(number) => number.as_whole().unwrap_or_else(|| xe_rust_mismatch("an int", value)),
            _ => xe_rust_mismatch("an int", value),
        }
    }

    fn into_xe(self) -> XeValue {
        XeValue::from(self)
    }

    fn from_items(items: &XeItems) -> Vec<Self> {
        match items {
            XeItems::Ints(items) => items.iter().copied().collect(),
            _ => items.iter().map(|item| Self::from_xe(&item)).collect(),
        }
    }

    fn into_items(items: Vec<Self>) -> XeItems {
        XeItems::Ints(items.into())
    }
}

impl XeRust for f64 {
    fn from_xe(value: &XeValue) -> Self {
        match value {
            XeValue::Number(number) => number.f(),
            _ => xe_rust_mismatch("a number", value),
        }
    }

    fn into_xe(self) -> XeValue {
        XeValue::from(self)
    }

    fn from_items(items: &XeItems) -> Vec<Self> {
        match items {
            XeItems::Floats(items) => items.iter().copied().collect(),
            _ => items.iter().map(|item| Self::from_xe(&item)).collect(),
        }
    }

    fn into_items(items: Vec<Self>) -> XeItems {
        XeItems::Floats(items.into())
    }
}

impl XeRust for bool {
    fn from_xe(value: &XeValue) -> Self {
        match value {
            XeValue::Boolean(boolean) => *boolean,
            _ => xe_rust_mismatch("a boolean", value),
        }
    }

    fn into_xe(self) -> XeValue {
        XeValue::from(self)
    }

    fn from_items(items: &XeItems) -> Vec<Self> {
        match items {
            XeItems::Booleans(items) => items.iter().copied().collect(),
            _ => items.iter().map(|item| Self::from_xe(&item)).collect(),
        }
    }

    fn into_items(items: Vec<Self>) -> XeItems {
        XeItems::Booleans(items.into())
    }
}

impl XeRust for String {
    fn from_xe(value: &XeValue) -> Self {
        match value {
            XeValue::Text(text) => text.as_str().to_string(),
            _ => xe_rust_mismatch("text", value),
        }
    }

    fn into_xe(self) -> XeValue {
        XeValue::from(self)
    }
}

impl XeRust for () {
    fn from_xe(_: &XeValue) -> Self {}

    fn into_xe(self) -> XeValue {
        XeValue::None
    }
}

impl<T: XeRust> XeRust for Option<T> {
    fn from_xe(value: &XeValue) -> Self {
        match value {
            XeValue::None => None,
            value => Some(T::from_xe(value)),
        }
    }

    fn into_xe(self) -> XeValue {
        self.map_or(XeValue::None, T::into_xe)
    }
}

impl<T: XeRust> XeRust for Vec<T> {
    fn from_xe(value: &XeValue) -> Self {
        match value {
            XeValue::List(items) => T::from_items(&items.borrow()),
            _ => xe_rust_mismatch("a list", value),
        }
    }

    fn into_xe(self) -> XeValue {
        xe_list_of(T::into_items(self))
    }
}

impl<K: XeRust + Ord, V: XeRust> XeRust for std::collections::BTreeMap<K, V> {
    fn from_xe(value: &XeValue) -> Self {
        match value {
            XeValue::Map(map) => {
                map.borrow().iter().map(|(key, value)| (K::from_xe(&key.to_value()), V::from_xe(value))).collect()
            }
            _ => xe_rust_mismatch("a map", value),
        }
    }

    fn into_xe(self) -> XeValue {
        xe_make_map(self.into_iter().map(|(key, value)| (key.into_xe(), value.into_xe())).collect())
    }
}

impl<T: XeRust + Ord> XeRust for std::collections::BTreeSet<T> {
    fn from_xe(value: &XeValue) -> Self {
        match value {
            XeValue::Set(set) => set.borrow().iter().map(|(item, ())| T::from_xe(&item.to_value())).collect(),
            _ => xe_rust_mismatch("a set", value),
        }
    }

    fn into_xe(self) -> XeValue {
        let mut set = XeMap::default();
        for item in self {
            set.add(XeKey::from_value(&item.into_xe()));
        }
        XeValue::Set(Rc::new(RefCell::new(set)))
    }
}

thread_local! {
    static XE_RUST_DEPTH: std::cell::Cell<usize> = const { std::cell::Cell::new(0) };
}

impl XeRust for XeRustValue {
    fn from_xe(value: &XeValue) -> Self {
        XE_RUST_DEPTH.set(XE_RUST_DEPTH.get() + 1);
        if XE_RUST_DEPTH.get() > 1000 {
            XE_RUST_DEPTH.set(0);
            xe_raise("ValueError", "a value that is nested too deeply, or contains itself, cannot be passed to Rust");
        }
        let converted = match value {
            XeValue::None => XeRustValue::None,
            XeValue::Boolean(boolean) => XeRustValue::Boolean(*boolean),
            XeValue::Number(XeNum::Int(number)) => XeRustValue::Int(*number),
            XeValue::Number(number) => XeRustValue::Float(number.f()),
            XeValue::Text(text) => XeRustValue::Text(text.as_str().to_string()),
            XeValue::List(_) => XeRustValue::List(XeRust::from_xe(value)),
            XeValue::Map(_) => XeRustValue::Map(XeRust::from_xe(value)),
            XeValue::Set(_) => XeRustValue::Set(XeRust::from_xe(value)),
            other => {
                XE_RUST_DEPTH.set(0);
                xe_raise("TypeError", &format!("a {} cannot be passed to Rust", other.type_name()))
            }
        };
        XE_RUST_DEPTH.set(XE_RUST_DEPTH.get() - 1);
        converted
    }

    fn into_xe(self) -> XeValue {
        match self {
            XeRustValue::None => XeValue::None,
            XeRustValue::Boolean(boolean) => boolean.into_xe(),
            XeRustValue::Int(number) => number.into_xe(),
            XeRustValue::Float(number) => number.into_xe(),
            XeRustValue::Text(text) => text.into_xe(),
            XeRustValue::List(items) => items.into_xe(),
            XeRustValue::Map(map) => map.into_xe(),
            XeRustValue::Set(set) => set.into_xe(),
        }
    }
}
