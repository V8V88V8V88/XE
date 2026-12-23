// XE runtime module: text. Added to a program only when it uses one of these builtins.

fn xe_builtin_ord(text: &str) -> XeNum {
    let mut chars = text.chars();
    match (chars.next(), chars.next()) {
        (Some(c), None) => XeNum::from(c as u32),
        _ => xe_raise("TypeError", &format!(
            "ord() needs a text of exactly one character, got \"{}\"",
            text
        )),
    }
}

fn xe_builtin_chr(code: XeNum) -> String {
    let point = xe_whole_number(code, "chr() code point");
    match u32::try_from(point).ok().and_then(char::from_u32) {
        Some(c) => c.to_string(),
        None => xe_raise("ValueError", &format!("chr() code point {} is not a valid character", point)),
    }
}

fn xe_text_fill(fill: Option<&str>, name: &str) -> char {
    let fill = fill.unwrap_or(" ");
    let mut chars = fill.chars();
    match (chars.next(), chars.next()) {
        (Some(c), None) => c,
        _ => xe_raise("ValueError", &format!(
            "{}() fill must be exactly one character, got \"{}\"",
            name, fill
        )),
    }
}

fn xe_text_padding(text: &str, width: XeNum, fill: Option<&str>, name: &str) -> String {
    let fill = xe_text_fill(fill, name);
    let width = xe_whole_number(width, &format!("{}() width", name)).max(0);
    if width > 999_999 {
        xe_raise("ValueError", &format!("{}() width must be at most 999999, got {}", name, width));
    }
    let width = width as usize;
    let missing = width.saturating_sub(text.chars().count());
    std::iter::repeat(fill).take(missing).collect()
}

fn xe_builtin_pad_left(text: &str, width: XeNum, fill: Option<&str>) -> String {
    let mut result = xe_text_padding(text, width, fill, "pad_left");
    result.push_str(text);
    result
}

fn xe_builtin_pad_right(text: &str, width: XeNum, fill: Option<&str>) -> String {
    let padding = xe_text_padding(text, width, fill, "pad_right");
    let mut result = text.to_string();
    result.push_str(&padding);
    result
}

fn xe_builtin_is_digit(text: &str) -> bool {
    !text.is_empty() && text.chars().all(|c| c.is_ascii_digit())
}

fn xe_builtin_is_alpha(text: &str) -> bool {
    !text.is_empty() && text.chars().all(char::is_alphabetic)
}

fn xe_builtin_is_space(text: &str) -> bool {
    !text.is_empty() && text.chars().all(char::is_whitespace)
}

fn xe_builtin_trim_start(text: &str) -> String {
    text.trim_start().to_string()
}

fn xe_builtin_trim_end(text: &str) -> String {
    text.trim_end().to_string()
}

fn xe_builtin_count(container: &XeValue, item: &XeValue) -> XeNum {
    match container {
        XeValue::Text(text) => match item {
            XeValue::Text(needle) if needle.is_empty() => {
                xe_raise("ValueError", "count() cannot count occurrences of an empty text")
            }
            XeValue::Text(needle) => XeNum::from(text.matches(needle.as_str()).count()),
            other => xe_raise("TypeError", &format!(
                "count() in a text needs a text to look for, got {}",
                other.type_name()
            )),
        },
        XeValue::List(items) => XeNum::from(items.borrow().iter().filter(|value| xe_eq(value, item)).count()),
        other => xe_raise("TypeError", &format!("count() needs a text or a list, got {}", other.type_name())),
    }
}

/// A whole number in base 2 to 36. The result must fit in 64 bits.
fn xe_builtin_parse_int(text: &str, base: Option<XeNum>) -> XeNum {
    let base = base.unwrap_or(XeNum::Int(10));
    let base = match base.as_whole() {
        Some(b) if (2..=36).contains(&b) => b as u32,
        _ => xe_raise("ValueError", &format!(
            "parse_int() base must be a whole number from 2 to 36, got {}",
            base
        )),
    };
    let fail = || -> ! {
        xe_raise("ValueError", &format!("cannot parse \"{}\" as a base-{} whole number", text, base))
    };
    let trimmed = text.trim();
    let (negative, unsigned) = match trimmed.strip_prefix('-') {
        Some(rest) => (true, rest),
        None => (false, trimmed.strip_prefix('+').unwrap_or(trimmed)),
    };
    let prefix = match base {
        16 => Some('x'),
        8 => Some('o'),
        2 => Some('b'),
        _ => None,
    };
    let mut digits = unsigned;
    if let Some(letter) = prefix {
        let mut chars = unsigned.chars();
        if chars.next() == Some('0') && chars.next().map(|c| c.to_ascii_lowercase()) == Some(letter) {
            digits = &unsigned[2..];
        }
    }
    if digits.is_empty() {
        fail();
    }
    let mut magnitude: Option<u64> = Some(0);
    for c in digits.chars() {
        let digit = match c.to_digit(base) {
            Some(digit) => digit,
            None => fail(),
        };
        magnitude = magnitude
            .and_then(|value| value.checked_mul(base as u64))
            .and_then(|value| value.checked_add(digit as u64));
    }
    let value = magnitude.and_then(|m| {
        if negative {
            0i64.checked_sub_unsigned(m)
        } else {
            i64::try_from(m).ok()
        }
    });
    match value {
        Some(value) => XeNum::Int(value),
        None => xe_raise("OverflowError", &format!(
            "\"{}\" does not fit in a 64-bit whole number",
            trimmed
        )),
    }
}

fn xe_builtin_to_bytes(text: &str) -> XeValue {
    xe_list(text.bytes().map(|byte| XeValue::Number(XeNum::from(byte))).collect())
}

fn xe_builtin_from_bytes(bytes: &XeValue) -> String {
    let XeValue::List(items) = bytes else {
        xe_raise("TypeError", &format!("from_bytes() needs a list of bytes, got {}", bytes.type_name()));
    };
    let mut raw = Vec::with_capacity(items.borrow().len());
    for item in items.borrow().iter() {
        match &*item {
            XeValue::Number(n) if n.as_whole().is_some_and(|b| (0..=255).contains(&b)) => {
                raw.push(n.as_whole().unwrap() as u8)
            }
            other => xe_raise("TypeError", &format!(
                "from_bytes() needs whole numbers from 0 to 255, got {}",
                XeItem(other)
            )),
        }
    }
    match String::from_utf8(raw) {
        Ok(text) => text,
        Err(_) => xe_raise("ValueError", "from_bytes() cannot make text from bytes that are not valid UTF-8"),
    }
}

struct XeTextSpec {
    fill: Option<char>,
    align: Option<char>,
    sign: Option<char>,
    alternate: bool,
    zero: bool,
    width: usize,
    grouping: Option<char>,
    precision: Option<usize>,
    kind: Option<char>,
}

fn xe_text_spec_error(spec: &str, reason: &str) -> ! {
    xe_raise("ValueError", &format!("invalid format specification \"{}\": {}", spec, reason))
}

fn xe_text_spec_size(chars: &[char], at: &mut usize, spec: &str, what: &str) -> Option<usize> {
    let start = *at;
    while *at < chars.len() && chars[*at].is_ascii_digit() {
        *at += 1;
    }
    if *at == start {
        return None;
    }
    if *at - start > 6 {
        xe_text_spec_error(spec, &format!("the {} is too large", what));
    }
    Some(chars[start..*at].iter().fold(0, |total, c| total * 10 + (*c as usize - '0' as usize)))
}

fn xe_text_parse_spec(spec: &str) -> XeTextSpec {
    let chars: Vec<char> = spec.chars().collect();
    let is_align = |c: char| matches!(c, '<' | '>' | '^' | '=');
    let mut at = 0;
    let mut parsed = XeTextSpec {
        fill: None,
        align: None,
        sign: None,
        alternate: false,
        zero: false,
        width: 0,
        grouping: None,
        precision: None,
        kind: None,
    };
    if chars.len() >= 2 && is_align(chars[1]) {
        parsed.fill = Some(chars[0]);
        parsed.align = Some(chars[1]);
        at = 2;
    } else if !chars.is_empty() && is_align(chars[0]) {
        parsed.align = Some(chars[0]);
        at = 1;
    }
    if at < chars.len() && matches!(chars[at], '+' | '-' | ' ') {
        parsed.sign = Some(chars[at]);
        at += 1;
    }
    if at < chars.len() && chars[at] == '#' {
        parsed.alternate = true;
        at += 1;
    }
    if at < chars.len() && chars[at] == '0' {
        parsed.zero = true;
        at += 1;
    }
    parsed.width = xe_text_spec_size(&chars, &mut at, spec, "width").unwrap_or(0);
    if at < chars.len() && matches!(chars[at], ',' | '_') {
        parsed.grouping = Some(chars[at]);
        at += 1;
    }
    if at < chars.len() && chars[at] == '.' {
        at += 1;
        match xe_text_spec_size(&chars, &mut at, spec, "precision") {
            Some(precision) => parsed.precision = Some(precision),
            None => xe_text_spec_error(spec, "a precision is missing after '.'"),
        }
    }
    if at < chars.len() {
        let kind = chars[at];
        if !matches!(kind, 's' | 'd' | 'f' | 'F' | 'e' | 'E' | 'g' | 'G' | 'x' | 'X' | 'o' | 'b' | 'c' | '%') {
            xe_text_spec_error(spec, &format!("unknown format type '{}'", kind));
        }
        parsed.kind = Some(kind);
        at += 1;
    }
    if at < chars.len() {
        xe_text_spec_error(spec, &format!("unexpected '{}'", chars[at]));
    }
    parsed
}

fn xe_text_pad(body: &str, lead: &str, fill: char, align: char, width: usize) -> String {
    let length = lead.chars().count() + body.chars().count();
    let missing = width.saturating_sub(length);
    let (left, inner, right) = match align {
        '<' => (0, 0, missing),
        '^' => (missing / 2, 0, missing - missing / 2),
        '=' => (0, missing, 0),
        _ => (missing, 0, 0),
    };
    let mut result = String::with_capacity(lead.len() + body.len() + missing * fill.len_utf8());
    result.extend(std::iter::repeat(fill).take(left));
    result.push_str(lead);
    result.extend(std::iter::repeat(fill).take(inner));
    result.push_str(body);
    result.extend(std::iter::repeat(fill).take(right));
    result
}

fn xe_text_group(digits: &str, separator: char, size: usize) -> String {
    let count = digits.len();
    let mut result = String::with_capacity(count + count / size);
    for (i, c) in digits.chars().enumerate() {
        if i > 0 && (count - i) % size == 0 {
            result.push(separator);
        }
        result.push(c);
    }
    result
}

/// Rewrites Rust's `1.5e2` exponent form as `1.5e+02`.
fn xe_text_exponent(formatted: &str) -> (String, i32) {
    let (mantissa, exponent) = formatted.split_once('e').unwrap_or((formatted, "0"));
    let exponent: i32 = exponent.parse().unwrap_or(0);
    let sign = if exponent < 0 { '-' } else { '+' };
    (format!("{}e{}{:02}", mantissa, sign, exponent.abs()), exponent)
}

fn xe_text_general(value: f64, precision: usize, alternate: bool, add_point: bool) -> String {
    let precision = precision.max(1);
    let (scientific, exponent) = xe_text_exponent(&format!("{:.*e}", precision - 1, value));
    let limit = if add_point { precision as i32 - 1 } else { precision as i32 };
    let fixed = exponent >= -4 && exponent < limit;
    let mut text = if fixed {
        format!("{:.*}", (precision as i32 - 1 - exponent).max(0) as usize, value)
    } else {
        scientific
    };
    if alternate {
        if !text.contains('.') {
            let at = text.find('e').unwrap_or(text.len());
            text.insert(at, '.');
        }
        return text;
    }
    let (mantissa, tail) = match text.find('e') {
        Some(at) => (text[..at].to_string(), text[at..].to_string()),
        None => (text.clone(), String::new()),
    };
    let mut mantissa = mantissa;
    if mantissa.contains('.') {
        mantissa.truncate(mantissa.trim_end_matches('0').trim_end_matches('.').len());
    }
    if add_point && tail.is_empty() && !mantissa.contains('.') {
        mantissa.push_str(".0");
    }
    mantissa + &tail
}

/// The digits of a whole number in base 2, 8 or 16.
fn xe_text_radix(value: f64, bits_per_digit: usize, upper: bool) -> String {
    let bits = value.to_bits();
    let exponent = ((bits >> 52) & 0x7ff) as i64;
    let fraction = bits & 0x000f_ffff_ffff_ffff;
    let (mantissa, shift) = if exponent == 0 {
        (fraction, -1074)
    } else {
        (fraction | (1 << 52), exponent - 1075)
    };
    let mut binary = if shift >= 0 {
        let mut binary = format!("{:b}", mantissa);
        binary.extend(std::iter::repeat('0').take(shift as usize));
        binary
    } else if shift <= -64 {
        "0".to_string()
    } else {
        format!("{:b}", mantissa >> (-shift))
    };
    if bits_per_digit == 1 {
        return binary;
    }
    while binary.len() % bits_per_digit != 0 {
        binary.insert(0, '0');
    }
    let table: &[u8] = if upper { b"0123456789ABCDEF" } else { b"0123456789abcdef" };
    let digits: String = binary
        .as_bytes()
        .chunks(bits_per_digit)
        .map(|chunk| table[chunk.iter().fold(0usize, |total, bit| total * 2 + (bit - b'0') as usize)] as char)
        .collect();
    let trimmed = digits.trim_start_matches('0');
    if trimmed.is_empty() { "0".to_string() } else { trimmed.to_string() }
}

fn xe_text_format_number(number: XeNum, parsed: &XeTextSpec, spec: &str) -> String {
    let value = number.f();
    let kind = parsed.kind;
    let whole_kind = matches!(kind, Some('d' | 'x' | 'X' | 'o' | 'b' | 'c'));
    if whole_kind {
        if !value.is_finite() || value.fract() != 0.0 || matches!(number, XeNum::Frac(..)) {
            xe_raise("TypeError", &format!(
                "format type '{}' needs a whole number, got {}",
                kind.unwrap_or('d'),
                number
            ));
        }
        if parsed.precision.is_some() {
            xe_text_spec_error(spec, &format!("a precision is not allowed with type '{}'", kind.unwrap_or('d')));
        }
    }
    match (parsed.grouping, kind) {
        (Some(','), Some('x' | 'X' | 'o' | 'b')) | (Some(_), Some('c')) => xe_text_spec_error(
            spec,
            &format!("'{}' is not allowed with type '{}'", parsed.grouping.unwrap_or(','), kind.unwrap_or('c')),
        ),
        _ => {}
    }
    let fill = parsed.fill.unwrap_or(if parsed.zero { '0' } else { ' ' });
    let align = parsed.align.unwrap_or(if parsed.zero { '=' } else { '>' });

    if kind == Some('c') {
        if parsed.sign.is_some() || parsed.alternate {
            xe_text_spec_error(spec, "a sign or '#' is not allowed with type 'c'");
        }
        let character = match u32::try_from(value as i64).ok().and_then(char::from_u32) {
            Some(c) => c.to_string(),
            None => xe_raise("TypeError", &format!(
                "format type 'c' needs a valid character code, got {}",
                xe_format_number(value)
            )),
        };
        return xe_text_pad(&character, "", fill, align, parsed.width);
    }

    let magnitude = value.abs();
    let mut negative = value.is_sign_negative() && !value.is_nan();
    let mut prefix = "";
    let upper = matches!(kind, Some('F' | 'E' | 'G' | 'X'));
    let mut body = if !value.is_finite() && kind.is_some() {
        let name = if value.is_nan() { "nan" } else { "inf" };
        let mut name = if upper { name.to_uppercase() } else { name.to_string() };
        if kind == Some('%') {
            name.push('%');
        }
        name
    } else {
        match kind {
            None => match parsed.precision {
                None => {
                    let shown = number.to_string();
                    negative = shown.starts_with('-');
                    shown.trim_start_matches('-').to_string()
                }
                Some(precision) if value.is_finite() => xe_text_general(magnitude, precision, parsed.alternate, true),
                Some(_) => if value.is_nan() { "nan".to_string() } else { "inf".to_string() },
            },
            Some('d') => {
                negative = value < 0.0;
                match number {
                    XeNum::Int(i) => i.unsigned_abs().to_string(),
                    XeNum::Float(_) | XeNum::Frac(..) => format!("{:.0}", magnitude),
                }
            }
            Some('x' | 'X' | 'o' | 'b') => {
                negative = value < 0.0;
                let (bits, lead) = match kind {
                    Some('x') => (4, "0x"),
                    Some('X') => (4, "0X"),
                    Some('o') => (3, "0o"),
                    _ => (1, "0b"),
                };
                if parsed.alternate {
                    prefix = lead;
                }
                match (number, bits) {
                    (XeNum::Int(i), 4) if upper => format!("{:X}", i.unsigned_abs()),
                    (XeNum::Int(i), 4) => format!("{:x}", i.unsigned_abs()),
                    (XeNum::Int(i), 3) => format!("{:o}", i.unsigned_abs()),
                    (XeNum::Int(i), _) => format!("{:b}", i.unsigned_abs()),
                    (XeNum::Float(_) | XeNum::Frac(..), _) => xe_text_radix(magnitude, bits, upper),
                }
            }
            Some('f' | 'F') => {
                let precision = parsed.precision.unwrap_or(6);
                let mut text = format!("{:.*}", precision, magnitude);
                if parsed.alternate && precision == 0 {
                    text.push('.');
                }
                text
            }
            Some('e' | 'E') => {
                let precision = parsed.precision.unwrap_or(6);
                let (mut text, _) = xe_text_exponent(&format!("{:.*e}", precision, magnitude));
                if parsed.alternate && precision == 0 {
                    let at = text.find('e').unwrap_or(text.len());
                    text.insert(at, '.');
                }
                if upper { text.to_uppercase() } else { text }
            }
            Some('g' | 'G') => {
                let text = xe_text_general(magnitude, parsed.precision.unwrap_or(6), parsed.alternate, false);
                if upper { text.to_uppercase() } else { text }
            }
            Some('%') => {
                let precision = parsed.precision.unwrap_or(6);
                let mut text = format!("{:.*}", precision, magnitude * 100.0);
                if parsed.alternate && precision == 0 {
                    text.push('.');
                }
                text.push('%');
                text
            }
            Some(_) => xe_text_spec_error(spec, "this format type cannot be used with a number"),
        }
    };

    let sign = match (negative, parsed.sign) {
        (true, _) => "-",
        (false, Some('+')) => "+",
        (false, Some(' ')) => " ",
        _ => "",
    };
    let lead = format!("{}{}", sign, prefix);

    if let Some(separator) = parsed.grouping {
        let size = if matches!(kind, Some('x' | 'X' | 'o' | 'b')) { 4 } else { 3 };
        let split = body
            .find(|c: char| !c.is_ascii_hexdigit() || (size == 3 && !c.is_ascii_digit()))
            .unwrap_or(body.len());
        if split > 0 {
            let rest = body[split..].to_string();
            let mut digits = body[..split].to_string();
            let mut grouped = xe_text_group(&digits, separator, size);
            if fill == '0' && align == '=' {
                let taken = lead.chars().count() + rest.chars().count();
                let mut count = digits.len();
                while count + (count - 1) / size + taken < parsed.width {
                    count += 1;
                }
                if count > digits.len() {
                    digits.insert_str(0, &"0".repeat(count - digits.len()));
                    grouped = xe_text_group(&digits, separator, size);
                }
            }
            body = grouped + &rest;
        }
    }
    xe_text_pad(&body, &lead, fill, align, parsed.width)
}

fn xe_builtin_format(value: &XeValue, spec: &str) -> String {
    let parsed = xe_text_parse_spec(spec);
    match value {
        XeValue::Number(n) if parsed.kind != Some('s') => xe_text_format_number(*n, &parsed, spec),
        other => {
            if let Some(kind) = parsed.kind.filter(|kind| *kind != 's') {
                xe_raise("TypeError", &format!(
                    "format type '{}' needs a number, got {}",
                    kind,
                    other.type_name()
                ));
            }
            let what = match other {
                XeValue::Number(_) => "type 's'".to_string(),
                other => format!("a {} value", other.type_name()),
            };
            if parsed.sign.is_some() {
                xe_text_spec_error(spec, &format!("a sign is not allowed with {}", what));
            }
            if parsed.alternate {
                xe_text_spec_error(spec, &format!("'#' is not allowed with {}", what));
            }
            if parsed.grouping.is_some() {
                xe_text_spec_error(spec, &format!("a thousands separator is not allowed with {}", what));
            }
            if parsed.align == Some('=') {
                xe_text_spec_error(spec, &format!("'=' alignment is not allowed with {}", what));
            }
            let mut text = other.to_string();
            if let Some(precision) = parsed.precision {
                if let Some((end, _)) = text.char_indices().nth(precision) {
                    text.truncate(end);
                }
            }
            let fill = parsed.fill.unwrap_or(if parsed.zero { '0' } else { ' ' });
            xe_text_pad(&text, "", fill, parsed.align.unwrap_or('<'), parsed.width)
        }
    }
}
