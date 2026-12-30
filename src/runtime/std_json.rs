// XE runtime module: JSON encoding and decoding.

const XE_JSON_MAX_DEPTH: usize = 10000;
const XE_JSON_MAX_INDENT: f64 = 1000.0;
const XE_JSON_MAX_OUTPUT: usize = 1 << 30;

#[derive(Clone)]
enum XeJsonContainer {
    List(Rc<RefCell<XeItems>>),
    Map(Rc<RefCell<XeMap>>),
    Struct(Rc<RefCell<XeStruct>>),
}

impl XeJsonContainer {
    fn address(&self) -> usize {
        match self {
            XeJsonContainer::List(items) => Rc::as_ptr(items) as usize,
            XeJsonContainer::Map(map) => Rc::as_ptr(map) as usize,
            XeJsonContainer::Struct(object) => Rc::as_ptr(object) as usize,
        }
    }

    fn is_empty(&self) -> bool {
        match self {
            XeJsonContainer::List(items) => items.borrow().is_empty(),
            XeJsonContainer::Map(map) => map.borrow().len() == 0,
            XeJsonContainer::Struct(object) => object.borrow().values.is_empty(),
        }
    }

    fn brackets(&self) -> (char, char) {
        match self {
            XeJsonContainer::List(_) => ('[', ']'),
            _ => ('{', '}'),
        }
    }
}

struct XeJsonFrame {
    container: XeJsonContainer,
    index: usize,
    started: bool,
}

struct XeJsonWriter {
    out: String,
    indent: Option<usize>,
    stack: Vec<XeJsonFrame>,
    open: std::collections::HashSet<usize>,
    spaces: String,
}

impl XeJsonWriter {
    fn reserve(&self, extra: usize) {
        if self.out.len().saturating_add(extra) > XE_JSON_MAX_OUTPUT {
            xe_raise("OverflowError", "to_json result would be larger than 1 GB");
        }
    }

    fn text(&mut self, text: &str) {
        let bytes = text.as_bytes();
        let escaped: usize = bytes
            .iter()
            .map(|&b| match b {
                b'"' | b'\\' | b'\n' | b'\r' | b'\t' | 0x08 | 0x0c => 2,
                b if b < 0x20 => 6,
                _ => 1,
            })
            .sum();
        self.reserve(escaped + 2);
        let mut start = 0;
        self.out.push('"');
        for (i, &byte) in bytes.iter().enumerate() {
            if byte >= 0x20 && byte != b'"' && byte != b'\\' {
                continue;
            }
            self.out.push_str(&text[start..i]);
            start = i + 1;
            match byte {
                b'"' => self.out.push_str("\\\""),
                b'\\' => self.out.push_str("\\\\"),
                b'\n' => self.out.push_str("\\n"),
                b'\r' => self.out.push_str("\\r"),
                b'\t' => self.out.push_str("\\t"),
                0x08 => self.out.push_str("\\b"),
                0x0c => self.out.push_str("\\f"),
                _ => self.out.push_str(&format!("\\u{:04x}", byte)),
            }
        }
        self.out.push_str(&text[start..]);
        self.out.push('"');
    }

    fn line(&mut self) {
        if let Some(indent) = self.indent {
            let width = indent * self.stack.len();
            self.reserve(width + 1);
            self.out.push('\n');
            if self.spaces.len() < width {
                self.spaces = " ".repeat(width.max(2 * self.spaces.len()));
            }
            self.out.push_str(&self.spaces[..width]);
        }
    }

    fn value(&mut self, value: &XeValue) {
        let container = match value {
            XeValue::None => return self.out.push_str("null"),
            XeValue::Boolean(b) => return self.out.push_str(if *b { "true" } else { "false" }),
            XeValue::Number(n) => {
                if let XeNum::Frac(..) = n {
                    xe_raise(
                        "TypeError",
                        &format!("cannot convert the fraction {n} to JSON; convert it to text, or multiply it by 1.0 for a float"),
                    );
                }
                if !n.f().is_finite() {
                    xe_raise("ValueError", &format!("cannot convert {} to JSON", n));
                }
                return self.out.push_str(&n.to_string());
            }
            XeValue::Text(s) => return self.text(s),
            XeValue::Function(_) => xe_raise("TypeError", "cannot convert a function to JSON"),
            XeValue::Struct(object) if object.borrow().shape.is_enum => xe_raise("ValueError", &format!(
                "cannot convert the enum value {} to JSON; convert it to text or a map first",
                object.borrow().shape.name
            )),
            XeValue::List(items) => XeJsonContainer::List(items.clone()),
            XeValue::Map(map) => XeJsonContainer::Map(map.clone()),
            XeValue::Set(set) => XeJsonContainer::List(Rc::new(RefCell::new(XeItems::from_vec(xe_iter(value))))),
            XeValue::Struct(object) => XeJsonContainer::Struct(object.clone()),
        };
        let (opening, closing) = container.brackets();
        self.out.push(opening);
        if container.is_empty() {
            return self.out.push(closing);
        }
        if !self.open.insert(container.address()) {
            xe_raise("ValueError", "cannot convert a value that contains itself to JSON");
        }
        self.stack.push(XeJsonFrame { container, index: 0, started: false });
    }

    fn key(&mut self, top: usize, index: usize, key: &str) {
        if self.stack[top].started {
            self.out.push(',');
        }
        self.stack[top].started = true;
        self.stack[top].index = index + 1;
        self.line();
        self.text(key);
        self.out.push_str(if self.indent.is_some() { ": " } else { ":" });
    }

    fn step(&mut self) {
        let top = self.stack.len() - 1;
        let container = self.stack[top].container.clone();
        let mut index = self.stack[top].index;
        match &container {
            XeJsonContainer::List(items) => {
                let items = items.borrow();
                if index < items.len() {
                    if index > 0 {
                        self.out.push(',');
                    }
                    self.stack[top].index = index + 1;
                    self.line();
                    return self.value(&items.at(index));
                }
            }
            XeJsonContainer::Map(map) => {
                let map = map.borrow();
                while matches!(map.entries.get(index), Some(None)) {
                    index += 1;
                }
                if let Some(Some((key, item))) = map.entries.get(index) {
                    match key {
                        XeKey::Text(s) => self.key(top, index, s),
                        other => {
                            let name = other.to_value().to_string();
                            if map.get(&XeKey::Text(XeStr::from(&name))).is_some() {
                                xe_raise("ValueError", &format!(
                                    "cannot convert a map with both {} and {:?} as keys to JSON",
                                    name, name
                                ));
                            }
                            self.key(top, index, &name)
                        }
                    }
                    return self.value(item);
                }
            }
            XeJsonContainer::Struct(object) => {
                let object = object.borrow();
                if let Some((name, item)) = object.entries().nth(index) {
                    self.key(top, index, name);
                    return self.value(item);
                }
            }
        }
        self.stack.pop();
        self.open.remove(&container.address());
        self.line();
        self.out.push(container.brackets().1);
    }
}

fn xe_builtin_to_json(value: &XeValue, indent: Option<XeNum>) -> String {
    let indent = indent.map(|n| {
        let whole = xe_whole_number(n, "to_json indent");
        if whole < 0 || whole as f64 > XE_JSON_MAX_INDENT {
            xe_raise("ValueError", &format!(
                "to_json indent must be between 0 and {}, got {}",
                XE_JSON_MAX_INDENT, n
            ));
        }
        whole as usize
    });
    let mut writer = XeJsonWriter {
        out: String::new(),
        indent,
        stack: Vec::new(),
        open: std::collections::HashSet::new(),
        spaces: String::new(),
    };
    writer.value(value);
    while !writer.stack.is_empty() {
        writer.step();
        writer.reserve(0);
    }
    writer.out
}

enum XeJsonPartial {
    Array(Vec<XeValue>),
    Object(XeMap, String),
}

struct XeJsonParser<'a> {
    text: &'a str,
    bytes: &'a [u8],
    pos: usize,
}

impl XeJsonParser<'_> {
    fn fail_at(&self, pos: usize, message: &str) -> ! {
        let pos = pos.min(self.bytes.len());
        let before = &self.bytes[..pos];
        let line = before.iter().filter(|&&b| b == b'\n').count() + 1;
        let line_start = before.iter().rposition(|&b| b == b'\n').map_or(0, |i| i + 1);
        let column = before[line_start..].iter().filter(|&&b| b & 0xc0 != 0x80).count() + 1;
        xe_raise("ValueError", &format!("invalid JSON at line {}, column {}: {}", line, column, message))
    }

    /// Fails at the current position, reporting the end of input when nothing is left.
    fn fail(&self, message: &str) -> ! {
        if self.pos >= self.bytes.len() {
            self.fail_at(self.pos, "unexpected end of input");
        }
        self.fail_at(self.pos, message)
    }

    fn peek(&self) -> Option<u8> {
        self.bytes.get(self.pos).copied()
    }

    fn skip_space(&mut self) {
        while let Some(b' ' | b'\t' | b'\n' | b'\r') = self.peek() {
            self.pos += 1;
        }
    }

    fn digits(&mut self) {
        if !matches!(self.peek(), Some(b'0'..=b'9')) {
            self.fail("expected a digit");
        }
        while let Some(b'0'..=b'9') = self.peek() {
            self.pos += 1;
        }
    }

    fn number(&mut self) -> XeValue {
        let start = self.pos;
        if self.peek() == Some(b'-') {
            self.pos += 1;
        }
        if self.peek() == Some(b'0') {
            self.pos += 1;
            if let Some(b'0'..=b'9') = self.peek() {
                self.fail_at(start, "numbers cannot have leading zeros");
            }
        } else {
            self.digits();
        }
        if self.peek() == Some(b'.') {
            self.pos += 1;
            self.digits();
        }
        if let Some(b'e' | b'E') = self.peek() {
            self.pos += 1;
            if let Some(b'+' | b'-') = self.peek() {
                self.pos += 1;
            }
            self.digits();
        }
        let text = &self.text[start..self.pos];
        if let Ok(i) = text.parse::<i64>() {
            return XeValue::from(i);
        }
        match text.parse::<f64>() {
            Ok(n) if n.is_finite() => XeValue::from(n),
            _ => self.fail_at(start, "number is too large"),
        }
    }

    fn hex4(&self, at: usize) -> u32 {
        let mut code = 0;
        for i in at..at + 4 {
            let digit = self.bytes.get(i).and_then(|&b| (b as char).to_digit(16));
            match digit {
                Some(digit) => code = code * 16 + digit,
                None => self.fail_at(at - 2, "expected four hex digits after '\\u'"),
            }
        }
        code
    }

    fn string(&mut self) -> String {
        let opening = self.pos;
        let mut out = String::new();
        self.pos += 1;
        loop {
            let start = self.pos;
            while let Some(byte) = self.peek() {
                if byte == b'"' || byte == b'\\' || byte < 0x20 {
                    break;
                }
                self.pos += 1;
            }
            out.push_str(&self.text[start..self.pos]);
            match self.peek() {
                None => self.fail_at(opening, "text is missing its closing '\"'"),
                Some(b'"') => {
                    self.pos += 1;
                    return out;
                }
                Some(b'\\') => {}
                Some(_) => self.fail("control characters in text must be escaped"),
            }
            let escape = self.pos;
            self.pos += 2;
            match self.bytes.get(escape + 1) {
                None => self.fail_at(opening, "text is missing its closing '\"'"),
                Some(b'"') => out.push('"'),
                Some(b'\\') => out.push('\\'),
                Some(b'/') => out.push('/'),
                Some(b'b') => out.push('\u{08}'),
                Some(b'f') => out.push('\u{0c}'),
                Some(b'n') => out.push('\n'),
                Some(b'r') => out.push('\r'),
                Some(b't') => out.push('\t'),
                Some(b'u') => {
                    let mut code = self.hex4(self.pos);
                    self.pos += 4;
                    if (0xd800..0xdc00).contains(&code) {
                        if !self.bytes[self.pos..].starts_with(b"\\u") {
                            self.fail_at(escape, "lone surrogate in '\\u' escape");
                        }
                        let low = self.hex4(self.pos + 2);
                        if !(0xdc00..0xe000).contains(&low) {
                            self.fail_at(escape, "lone surrogate in '\\u' escape");
                        }
                        self.pos += 6;
                        code = 0x10000 + ((code - 0xd800) << 10) + (low - 0xdc00);
                    }
                    match char::from_u32(code) {
                        Some(c) => out.push(c),
                        None => self.fail_at(escape, "lone surrogate in '\\u' escape"),
                    }
                }
                Some(_) => {
                    let c = self.text[escape + 1..].chars().next().unwrap_or(' ');
                    let shown = if c.is_control() { c.escape_debug().to_string() } else { c.to_string() };
                    self.fail_at(escape, &format!("invalid escape '\\{}'", shown))
                }
            }
        }
    }

    fn key(&mut self) -> String {
        self.skip_space();
        if self.peek() != Some(b'"') {
            self.fail("expected a key in double quotes");
        }
        let key = self.string();
        self.skip_space();
        if self.peek() != Some(b':') {
            self.fail("expected ':' after the key");
        }
        self.pos += 1;
        key
    }

    fn literal(&mut self, word: &str, value: XeValue) -> XeValue {
        if !self.bytes[self.pos..].starts_with(word.as_bytes()) {
            self.fail("expected a value");
        }
        self.pos += word.len();
        value
    }

    fn document(&mut self) -> XeValue {
        let mut stack: Vec<XeJsonPartial> = Vec::new();
        loop {
            self.skip_space();
            let mut value = match self.peek() {
                Some(b'[' | b'{') => {
                    if stack.len() >= XE_JSON_MAX_DEPTH {
                        self.fail(&format!("nesting is deeper than {} levels", XE_JSON_MAX_DEPTH));
                    }
                    let is_array = self.peek() == Some(b'[');
                    self.pos += 1;
                    self.skip_space();
                    if is_array && self.peek() == Some(b']') {
                        self.pos += 1;
                        xe_list(Vec::new())
                    } else if !is_array && self.peek() == Some(b'}') {
                        self.pos += 1;
                        xe_make_map(Vec::new())
                    } else if is_array {
                        stack.push(XeJsonPartial::Array(Vec::new()));
                        continue;
                    } else {
                        let key = self.key();
                        stack.push(XeJsonPartial::Object(XeMap::default(), key));
                        continue;
                    }
                }
                Some(b'"') => XeValue::from(self.string()),
                Some(b'-' | b'0'..=b'9') => self.number(),
                Some(b't') => self.literal("true", XeValue::Boolean(true)),
                Some(b'f') => self.literal("false", XeValue::Boolean(false)),
                Some(b'n') => self.literal("null", XeValue::None),
                _ => self.fail("expected a value"),
            };
            loop {
                self.skip_space();
                match stack.last_mut() {
                    None => {
                        if self.pos < self.bytes.len() {
                            self.fail("unexpected content after the JSON value");
                        }
                        return value;
                    }
                    Some(XeJsonPartial::Array(items)) => {
                        items.push(value);
                        match self.peek() {
                            Some(b',') => {
                                self.pos += 1;
                                break;
                            }
                            Some(b']') => self.pos += 1,
                            _ => self.fail("expected ',' or ']'"),
                        }
                    }
                    Some(XeJsonPartial::Object(map, key)) => {
                        map.insert(XeKey::Text(XeStr::from(std::mem::take(key))), value);
                        match self.peek() {
                            Some(b',') => {
                                self.pos += 1;
                                *key = self.key();
                                break;
                            }
                            Some(b'}') => self.pos += 1,
                            _ => self.fail("expected ',' or '}'"),
                        }
                    }
                }
                value = match stack.pop() {
                    Some(XeJsonPartial::Array(items)) => xe_list(items),
                    Some(XeJsonPartial::Object(map, _)) => XeValue::Map(Rc::new(RefCell::new(map))),
                    None => XeValue::None,
                };
            }
        }
    }
}

fn xe_builtin_from_json(text: &str) -> XeValue {
    let text = text.strip_prefix('\u{feff}').unwrap_or(text);
    let mut parser = XeJsonParser { text, bytes: text.as_bytes(), pos: 0 };
    parser.document()
}
