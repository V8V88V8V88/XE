// XE runtime. The parts of this file that a program uses go to the top of its Rust code;
// the generated code after it defines `XE_LOCATIONS` and calls `xe_start`.
#![recursion_limit = "4096"]
#![allow(
    dead_code,
    unused_mut,
    unused_variables,
    unused_assignments,
    unused_imports,
    non_snake_case,
    non_upper_case_globals,
    non_camel_case_types,
    unused_parens,
    unused_braces,
    unreachable_code,
    unreachable_patterns,
    clippy::all
)]

use std::cell::RefCell;
use std::collections::{HashMap, VecDeque};
use std::fmt;
use std::io::{self, BufRead, Write};
use std::rc::Rc;

// ---------------------------------------------------------------------------
// Values
// ---------------------------------------------------------------------------

/// A number: a 64-bit integer, a 64-bit float, or an exact fraction. Literals without `.` or an exponent
/// are integers, and integer math stays exact (an overflow is an error). Anything involving
/// a float gives a float.
#[derive(Clone, Copy, Debug)]
enum XeNum {
    Int(i64),
    Float(f64),
    Frac(i64, u32),
}

/// Integers from -2^63 up to (not including) 2^63, as floats.
const XE_I64_MIN_F: f64 = -9_223_372_036_854_775_808.0;
const XE_I64_END_F: f64 = 9_223_372_036_854_775_808.0;

impl XeNum {
    #[inline(always)]
    fn to_words(self) -> (u64, u64) {
        match self {
            XeNum::Int(n) => (0, n as u64),
            XeNum::Float(n) => (1, n.to_bits()),
            XeNum::Frac(n, d) => ((d as u64) << 2 | 2, n as u64),
        }
    }

    #[inline(always)]
    fn from_words((kind, value): (u64, u64)) -> XeNum {
        match kind & 3 {
            0 => XeNum::Int(value as i64),
            1 => XeNum::Float(f64::from_bits(value)),
            _ => XeNum::Frac(value as i64, (kind >> 2) as u32),
        }
    }

    #[inline(always)]
    fn f(self) -> f64 {
        match self {
            XeNum::Int(i) => i as f64,
            XeNum::Float(f) => f,
            XeNum::Frac(n, d) => n as f64 / d as f64,
        }
    }

    fn truthy(self) -> bool {
        match self {
            XeNum::Int(i) => i != 0,
            XeNum::Float(f) => f != 0.0,
            XeNum::Frac(..) => true,
        }
    }

    fn exact(self) -> Option<(i128, i128)> {
        match self {
            XeNum::Int(i) => Some((i as i128, 1)),
            XeNum::Frac(n, d) => Some((n as i128, d as i128)),
            XeNum::Float(_) => None,
        }
    }

    fn is_zero(self) -> bool {
        !self.truthy()
    }

    /// The whole number this is, or `None` for a fraction, infinity or NaN.
    fn as_whole(self) -> Option<i64> {
        match self {
            XeNum::Int(i) => Some(i),
            XeNum::Float(f) if f.fract() == 0.0 && (XE_I64_MIN_F..XE_I64_END_F).contains(&f) => {
                Some(f as i64)
            }
            XeNum::Float(_) | XeNum::Frac(..) => None,
        }
    }

    fn whole(self, what: &str) -> i64 {
        self.as_whole().unwrap_or_else(|| {
            xe_raise("ValueError", &format!("{} must be a whole number, got {}", what, self))
        })
    }

    /// A count or size: a whole number from 0 up.
    fn count(self, what: &str) -> usize {
        let n = self.whole(what);
        usize::try_from(n).unwrap_or_else(|_| {
            xe_raise("ValueError", &format!("{} must not be negative, got {}", what, n))
        })
    }
}

impl From<f64> for XeNum {
    fn from(f: f64) -> Self {
        XeNum::Float(f)
    }
}

impl From<i64> for XeNum {
    fn from(i: i64) -> Self {
        XeNum::Int(i)
    }
}

impl From<usize> for XeNum {
    fn from(n: usize) -> Self {
        XeNum::Int(i64::try_from(n).unwrap_or(i64::MAX))
    }
}

impl From<u32> for XeNum {
    fn from(n: u32) -> Self {
        XeNum::Int(n as i64)
    }
}

impl From<u8> for XeNum {
    fn from(n: u8) -> Self {
        XeNum::Int(n as i64)
    }
}

impl fmt::Display for XeNum {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            XeNum::Int(i) => write!(f, "{}", i),
            XeNum::Float(n) => write!(f, "{}", xe_format_number(*n)),
            XeNum::Frac(n, d) => write!(f, "{}/{}", n, d),
        }
    }
}

fn xe_gcd_i128(mut a: i128, mut b: i128) -> i128 {
    a = a.abs();
    b = b.abs();
    while b != 0 {
        (a, b) = (b, a % b);
    }
    a
}

#[inline(never)]
fn xe_frac(n: i128, d: i128, op: &str) -> XeNum {
    if d == 0 {
        xe_raise("ZeroDivisionError", "division by zero");
    }
    let g = xe_gcd_i128(n, d);
    let (mut n, mut d) = (n / g, d / g);
    if d < 0 {
        n = -n;
        d = -d;
    }
    match (i64::try_from(n), u32::try_from(d)) {
        (Ok(n), Ok(1)) => XeNum::Int(n),
        (Ok(n), Ok(d)) => XeNum::Frac(n, d),
        _ => xe_raise(
            "OverflowError",
            &format!(
                "the fraction from {op} is too large: a fraction needs a 64-bit numerator and a denominator of at most {}",
                u32::MAX
            ),
        ),
    }
}

#[inline(never)]
fn xe_frac_op(a: XeNum, b: XeNum, op: &str) -> Option<XeNum> {
    let ((an, ad), (bn, bd)) = (a.exact()?, b.exact()?);
    let overflow = || -> ! { xe_overflow(op, a, b) };
    let mul = |x: i128, y: i128| x.checked_mul(y).unwrap_or_else(|| overflow());
    Some(match op {
        "+" => xe_frac(mul(an, bd).checked_add(mul(bn, ad)).unwrap_or_else(|| overflow()), mul(ad, bd), op),
        "-" => xe_frac(mul(an, bd).checked_sub(mul(bn, ad)).unwrap_or_else(|| overflow()), mul(ad, bd), op),
        "*" => xe_frac(mul(an, bn), mul(ad, bd), op),
        "/" => xe_frac(mul(an, bd), mul(ad, bn), op),
        "//" => {
            let (n, d) = (mul(an, bd), mul(ad, bn));
            if d == 0 {
                xe_raise("ZeroDivisionError", "division by zero");
            }
            xe_frac(xe_floor_div_i128(n, d), 1, op)
        }
        _ => unreachable!("not a fraction operator"),
    })
}

#[cold]
#[inline(never)]
fn xe_frac_words(a: (u64, u64), b: (u64, u64), op: &str) -> (u64, u64) {
    xe_frac_arith(XeNum::from_words(a), XeNum::from_words(b), op).to_words()
}

#[inline(never)]
fn xe_frac_arith(a: XeNum, b: XeNum, op: &str) -> XeNum {
    xe_frac_op(a, b, op).unwrap_or_else(|| {
        let (x, y) = (a.f(), b.f());
        XeNum::Float(match op {
            "+" => x + y,
            "-" => x - y,
            "*" => x * y,
            "/" => x / y,
            _ => xe_float_floor_div(x, y),
        })
    })
}

fn xe_floor_div_i128(n: i128, d: i128) -> i128 {
    let q = n / d;
    if n % d != 0 && ((n < 0) != (d < 0)) { q - 1 } else { q }
}

#[inline(never)]
fn xe_frac_cmp_float(n: i64, d: u32, f: f64) -> Option<std::cmp::Ordering> {
    use std::cmp::Ordering::*;
    if f.is_nan() {
        return None;
    }
    match (n < 0, f < 0.0) {
        (true, false) => Some(Less),
        (false, true) => Some(Greater),
        (false, false) => Some(xe_frac_cmp_positive(n.unsigned_abs(), d, f)),
        (true, true) => Some(xe_frac_cmp_positive(n.unsigned_abs(), d, -f).reverse()),
    }
}

fn xe_frac_cmp_positive(n: u64, d: u32, f: f64) -> std::cmp::Ordering {
    use std::cmp::Ordering::*;
    let (q, r) = (n / d as u64, n % d as u64);
    let floor = f.floor();
    if floor >= 18_446_744_073_709_551_616.0 {
        return Less;
    }
    match q.cmp(&(floor as u64)) {
        Equal => {}
        order => return order,
    }
    let g = f - floor;
    if g == 0.0 {
        return if r == 0 { Equal } else { Greater };
    }
    let bits = g.to_bits();
    let exponent = ((bits >> 52) & 0x7ff) as i32;
    let fraction = bits & ((1u64 << 52) - 1);
    let (mut mantissa, mut shift) = if exponent == 0 {
        (fraction, 1074)
    } else {
        (fraction | (1u64 << 52), 1075 - exponent)
    };
    let zeros = mantissa.trailing_zeros().min(shift as u32);
    mantissa >>= zeros;
    shift -= zeros as i32;
    let r = r as u128;
    let right = mantissa as u128 * d as u128;
    if shift >= 128 || r.leading_zeros() < shift as u32 {
        return if r == 0 { Less } else { Greater };
    }
    (r << shift).cmp(&right)
}

fn xe_overflow(op: &str, a: impl fmt::Display, b: impl fmt::Display) -> ! {
    xe_raise("OverflowError", &format!(
        "integer overflow: {} {} {} does not fit in 64 bits; use a float, like 2.0 ** 100, for approximate math",
        a, op, b
    ))
}

#[inline]
fn xe_int_add(a: i64, b: i64) -> i64 {
    a.checked_add(b).unwrap_or_else(|| xe_overflow("+", a, b))
}

#[inline]
fn xe_int_sub(a: i64, b: i64) -> i64 {
    a.checked_sub(b).unwrap_or_else(|| xe_overflow("-", a, b))
}

#[inline]
fn xe_int_mul(a: i64, b: i64) -> i64 {
    a.checked_mul(b).unwrap_or_else(|| xe_overflow("*", a, b))
}

#[inline]
fn xe_int_neg(a: i64) -> i64 {
    a.checked_neg().unwrap_or_else(|| {
        xe_raise("OverflowError", &format!(
            "integer overflow: -({}) does not fit in 64 bits; use a float for approximate math",
            a
        ))
    })
}

fn xe_int_shl(a: i64, n: i64) -> i64 {
    if n < 0 {
        xe_raise("ValueError", &format!("negative shift count: {a} << {n}"));
    }
    if a == 0 {
        return 0;
    }
    if n < 64 {
        let shifted = a << n;
        if shifted >> n == a {
            return shifted;
        }
    }
    xe_raise("OverflowError", &format!("integer overflow: {a} << {n} does not fit in 64 bits"))
}

fn xe_int_shr(a: i64, n: i64) -> i64 {
    if n < 0 {
        xe_raise("ValueError", &format!("negative shift count: {a} >> {n}"));
    }
    a >> n.min(63)
}

fn xe_bit_operand(n: XeNum, op: &str) -> i64 {
    n.as_whole().unwrap_or_else(|| {
        xe_raise("TypeError", &format!("operator '{op}' needs whole numbers, got {n}"))
    })
}

fn xe_num_bitand(a: XeNum, b: XeNum) -> i64 {
    xe_bit_operand(a, "&") & xe_bit_operand(b, "&")
}

fn xe_num_bitor(a: XeNum, b: XeNum) -> i64 {
    xe_bit_operand(a, "|") | xe_bit_operand(b, "|")
}

fn xe_num_bitxor(a: XeNum, b: XeNum) -> i64 {
    xe_bit_operand(a, "^") ^ xe_bit_operand(b, "^")
}

fn xe_num_shl(a: XeNum, n: XeNum) -> i64 {
    xe_int_shl(xe_bit_operand(a, "<<"), xe_bit_operand(n, "<<"))
}

fn xe_num_shr(a: XeNum, n: XeNum) -> i64 {
    xe_int_shr(xe_bit_operand(a, ">>"), xe_bit_operand(n, ">>"))
}

fn xe_num_bitnot(a: XeNum) -> i64 {
    !xe_bit_operand(a, "~")
}

/// Floor division, rounding toward negative infinity like Python.
#[inline]
fn xe_int_floor_div(a: i64, b: i64) -> i64 {
    if b == 0 {
        xe_raise("ZeroDivisionError", "division by zero");
    }
    let q = a.checked_div(b).unwrap_or_else(|| xe_overflow("//", a, b));
    if a % b != 0 && ((a < 0) != (b < 0)) { q - 1 } else { q }
}

/// Modulo with the sign of the divisor, so `a == (a // b) * b + a % b`.
#[inline]
fn xe_int_mod(a: i64, b: i64) -> i64 {
    if b == 0 {
        xe_raise("ZeroDivisionError", "modulo by zero");
    }
    let r = a.wrapping_rem(b);
    if r != 0 && ((r < 0) != (b < 0)) { r + b } else { r }
}

fn xe_num_to_int(n: XeNum) -> i64 {
    match n {
        XeNum::Int(i) => i,
        XeNum::Float(f) => xe_raise("ValueError", &format!("expected a whole number, got {}", xe_format_number(f))),
        XeNum::Frac(..) => xe_raise("ValueError", &format!("expected a whole number, got {n}")),
    }
}

impl std::ops::Add for XeNum {
    type Output = XeNum;
    #[inline(always)]
    fn add(self, other: XeNum) -> XeNum {
        match (self, other) {
            (XeNum::Int(a), XeNum::Int(b)) => XeNum::Int(xe_int_add(a, b)),
            (a @ (XeNum::Int(_) | XeNum::Float(_)), b @ (XeNum::Int(_) | XeNum::Float(_))) => {
                XeNum::Float(a.f() + b.f())
            }
            (a, b) => XeNum::from_words(xe_frac_words(a.to_words(), b.to_words(), "+")),
        }
    }
}

impl std::ops::Sub for XeNum {
    type Output = XeNum;
    #[inline(always)]
    fn sub(self, other: XeNum) -> XeNum {
        match (self, other) {
            (XeNum::Int(a), XeNum::Int(b)) => XeNum::Int(xe_int_sub(a, b)),
            (a @ (XeNum::Int(_) | XeNum::Float(_)), b @ (XeNum::Int(_) | XeNum::Float(_))) => {
                XeNum::Float(a.f() - b.f())
            }
            (a, b) => XeNum::from_words(xe_frac_words(a.to_words(), b.to_words(), "-")),
        }
    }
}

impl std::ops::Mul for XeNum {
    type Output = XeNum;
    #[inline(always)]
    fn mul(self, other: XeNum) -> XeNum {
        match (self, other) {
            (XeNum::Int(a), XeNum::Int(b)) => XeNum::Int(xe_int_mul(a, b)),
            (a @ (XeNum::Int(_) | XeNum::Float(_)), b @ (XeNum::Int(_) | XeNum::Float(_))) => {
                XeNum::Float(a.f() * b.f())
            }
            (a, b) => XeNum::from_words(xe_frac_words(a.to_words(), b.to_words(), "*")),
        }
    }
}

impl std::ops::Neg for XeNum {
    type Output = XeNum;
    fn neg(self) -> XeNum {
        match self {
            XeNum::Int(a) => XeNum::Int(xe_int_neg(a)),
            XeNum::Float(f) => XeNum::Float(-f),
            XeNum::Frac(n, d) => XeNum::Frac(xe_int_neg(n), d),
        }
    }
}

/// Compares an integer with a float exactly, even past 2^53.
fn xe_cmp_int_float(i: i64, f: f64) -> Option<std::cmp::Ordering> {
    use std::cmp::Ordering::*;
    if f.is_nan() {
        return None;
    }
    if f >= XE_I64_END_F {
        return Some(Less);
    }
    if f < XE_I64_MIN_F {
        return Some(Greater);
    }
    let floor = f.floor();
    match i.cmp(&(floor as i64)) {
        Equal if f > floor => Some(Less),
        order => Some(order),
    }
}

impl PartialEq for XeNum {
    fn eq(&self, other: &XeNum) -> bool {
        self.partial_cmp(other) == Some(std::cmp::Ordering::Equal)
    }
}

impl PartialOrd for XeNum {
    fn partial_cmp(&self, other: &XeNum) -> Option<std::cmp::Ordering> {
        match (*self, *other) {
            (XeNum::Int(a), XeNum::Int(b)) => Some(a.cmp(&b)),
            (XeNum::Float(a), XeNum::Float(b)) => a.partial_cmp(&b),
            (XeNum::Int(a), XeNum::Float(b)) => xe_cmp_int_float(a, b),
            (XeNum::Float(a), XeNum::Int(b)) => xe_cmp_int_float(b, a).map(|o| o.reverse()),
            (XeNum::Frac(n, d), XeNum::Float(f)) => xe_frac_cmp_float(n, d, f),
            (XeNum::Float(f), XeNum::Frac(n, d)) => xe_frac_cmp_float(n, d, f).map(|o| o.reverse()),
            (a, b) => {
                let ((an, ad), (bn, bd)) = (a.exact()?, b.exact()?);
                Some((an * bd).cmp(&(bn * ad)))
            }
        }
    }
}

impl XeNum {
    /// A total order for sorting: NaN sorts after every other number.
    fn total_cmp(self, other: XeNum) -> std::cmp::Ordering {
        self.partial_cmp(&other).unwrap_or_else(|| self.f().total_cmp(&other.f()))
    }
}

const XE_STR_STEP: usize = 64;

struct XeCharIndex {
    count: usize,
    offsets: Vec<usize>,
}

const XE_STR_INLINE: usize = 22;

#[derive(Clone)]
struct XeStrData {
    text: String,
    ascii: std::cell::OnceCell<bool>,
    index: std::cell::OnceCell<Rc<XeCharIndex>>,
}

#[derive(Clone)]
enum XeStr {
    Inline { len: u8, bytes: [u8; XE_STR_INLINE] },
    Shared(Rc<XeStrData>),
}

impl XeStr {
    fn inline(text: &str) -> Option<XeStr> {
        if text.len() > XE_STR_INLINE {
            return None;
        }
        let mut bytes = [0; XE_STR_INLINE];
        bytes[..text.len()].copy_from_slice(text.as_bytes());
        Some(XeStr::Inline { len: text.len() as u8, bytes })
    }

    fn shared(text: String, ascii: std::cell::OnceCell<bool>) -> XeStr {
        XeStr::Shared(Rc::new(XeStrData { text, ascii, index: std::cell::OnceCell::new() }))
    }

    fn new(text: String) -> XeStr {
        XeStr::inline(&text).unwrap_or_else(|| XeStr::shared(text, std::cell::OnceCell::new()))
    }

    fn ascii(text: String) -> XeStr {
        XeStr::inline(&text).unwrap_or_else(|| XeStr::shared(text, std::cell::OnceCell::from(true)))
    }

    fn as_str(&self) -> &str {
        match self {
            XeStr::Inline { len, bytes } => {
                std::str::from_utf8(&bytes[..*len as usize]).expect("inline text is valid UTF-8")
            }
            XeStr::Shared(data) => &data.text,
        }
    }

    #[inline]
    fn as_bytes(&self) -> &[u8] {
        match self {
            XeStr::Inline { len, bytes } => &bytes[..*len as usize],
            XeStr::Shared(data) => data.text.as_bytes(),
        }
    }

    #[inline]
    fn len(&self) -> usize {
        match self {
            XeStr::Inline { len, .. } => *len as usize,
            XeStr::Shared(data) => data.text.len(),
        }
    }

    #[inline]
    fn is_empty(&self) -> bool {
        self.len() == 0
    }

    fn into_string(self) -> String {
        match self {
            XeStr::Inline { .. } => self.as_str().to_string(),
            XeStr::Shared(data) => match Rc::try_unwrap(data) {
                Ok(data) => data.text,
                Err(shared) => shared.text.clone(),
            },
        }
    }

    fn is_ascii(&self) -> bool {
        match self {
            XeStr::Inline { len, bytes } => bytes[..*len as usize].is_ascii(),
            XeStr::Shared(data) => *data.ascii.get_or_init(|| data.text.is_ascii()),
        }
    }

    fn push_str(&mut self, more: &str) {
        match self {
            XeStr::Inline { len, bytes } if *len as usize + more.len() <= XE_STR_INLINE => {
                let start = *len as usize;
                bytes[start..start + more.len()].copy_from_slice(more.as_bytes());
                *len += more.len() as u8;
            }
            XeStr::Inline { .. } => {
                let mut text = String::with_capacity((self.len() + more.len()) * 2);
                text.push_str(self.as_str());
                text.push_str(more);
                *self = XeStr::shared(text, std::cell::OnceCell::new());
            }
            XeStr::Shared(data) => {
                let ascii = data.ascii.get().map(|known| *known && more.is_ascii());
                let data = Rc::make_mut(data);
                data.text.push_str(more);
                data.ascii = match ascii {
                    Some(known) => std::cell::OnceCell::from(known),
                    None => std::cell::OnceCell::new(),
                };
                data.index = std::cell::OnceCell::new();
            }
        }
    }

    fn char_count(&self) -> usize {
        match self {
            _ if self.is_ascii() => self.len(),
            XeStr::Inline { .. } => self.as_str().chars().count(),
            XeStr::Shared(data) => XeStr::char_index(data).count,
        }
    }

    fn char_index(data: &XeStrData) -> &XeCharIndex {
        data.index.get_or_init(|| {
            let mut offsets = Vec::with_capacity(data.text.len() / XE_STR_STEP + 1);
            let mut count = 0;
            for (byte, _) in data.text.char_indices() {
                if count % XE_STR_STEP == 0 {
                    offsets.push(byte);
                }
                count += 1;
            }
            Rc::new(XeCharIndex { count, offsets })
        })
    }

    fn byte_offset(&self, position: usize) -> usize {
        if self.is_ascii() {
            return position.min(self.len());
        }
        let text = self.as_str();
        let (start, skip) = match self {
            XeStr::Inline { .. } => (0, position),
            XeStr::Shared(data) => {
                let index = XeStr::char_index(data);
                if position >= index.count {
                    return text.len();
                }
                (index.offsets[position / XE_STR_STEP], position % XE_STR_STEP)
            }
        };
        text[start..].char_indices().nth(skip).map_or(text.len(), |(byte, _)| start + byte)
    }

    fn char_at(&self, position: usize) -> XeStr {
        let text = self.as_str();
        let start = self.byte_offset(position);
        let end = start + text[start..].chars().next().map_or(0, char::len_utf8);
        XeStr::from(&text[start..end])
    }

    fn slice(&self, start: usize, end: usize) -> XeStr {
        let (from, to) = (self.byte_offset(start), self.byte_offset(end));
        let part = &self.as_str()[from..to];
        match XeStr::inline(part) {
            Some(small) => small,
            None if self.is_ascii() => XeStr::ascii(part.to_string()),
            None => XeStr::new(part.to_string()),
        }
    }
}

impl Default for XeStr {
    fn default() -> Self {
        XeStr::Inline { len: 0, bytes: [0; XE_STR_INLINE] }
    }
}

impl std::ops::Deref for XeStr {
    type Target = str;
    fn deref(&self) -> &str {
        self.as_str()
    }
}

impl AsRef<str> for XeStr {
    fn as_ref(&self) -> &str {
        self.as_str()
    }
}

impl AsRef<std::ffi::OsStr> for XeStr {
    fn as_ref(&self) -> &std::ffi::OsStr {
        self.as_str().as_ref()
    }
}

impl AsRef<std::path::Path> for XeStr {
    fn as_ref(&self) -> &std::path::Path {
        self.as_str().as_ref()
    }
}

impl std::borrow::Borrow<str> for XeStr {
    fn borrow(&self) -> &str {
        self.as_str()
    }
}

impl From<String> for XeStr {
    fn from(text: String) -> Self {
        XeStr::new(text)
    }
}

impl From<&str> for XeStr {
    fn from(text: &str) -> Self {
        XeStr::inline(text).unwrap_or_else(|| XeStr::shared(text.to_string(), std::cell::OnceCell::new()))
    }
}

impl From<&String> for XeStr {
    fn from(text: &String) -> Self {
        XeStr::from(text.as_str())
    }
}

impl From<XeStr> for String {
    fn from(text: XeStr) -> Self {
        text.into_string()
    }
}

impl PartialEq for XeStr {
    #[inline]
    fn eq(&self, other: &XeStr) -> bool {
        match (self, other) {
            (XeStr::Inline { len: a, bytes: left }, XeStr::Inline { len: b, bytes: right }) => a == b && left == right,
            (XeStr::Shared(a), XeStr::Shared(b)) if Rc::ptr_eq(a, b) => true,
            _ => self.as_bytes() == other.as_bytes(),
        }
    }
}

impl Eq for XeStr {}

impl PartialEq<str> for XeStr {
    fn eq(&self, other: &str) -> bool {
        self.as_bytes() == other.as_bytes()
    }
}

impl PartialEq<&str> for XeStr {
    fn eq(&self, other: &&str) -> bool {
        self.as_bytes() == other.as_bytes()
    }
}

impl PartialOrd for XeStr {
    fn partial_cmp(&self, other: &XeStr) -> Option<std::cmp::Ordering> {
        Some(self.cmp(other))
    }
}

impl Ord for XeStr {
    fn cmp(&self, other: &XeStr) -> std::cmp::Ordering {
        self.as_bytes().cmp(other.as_bytes())
    }
}

impl std::hash::Hash for XeStr {
    fn hash<H: std::hash::Hasher>(&self, state: &mut H) {
        state.write(self.as_bytes());
        state.write_u8(0xff);
    }
}

impl fmt::Display for XeStr {
    fn fmt(&self, f: &mut fmt::Formatter) -> fmt::Result {
        fmt::Display::fmt(self.as_str(), f)
    }
}

impl fmt::Debug for XeStr {
    fn fmt(&self, f: &mut fmt::Formatter) -> fmt::Result {
        fmt::Debug::fmt(self.as_str(), f)
    }
}

/// A hashable map key or set item: numbers, text, booleans, and lists of these.
/// A list is copied when it becomes a key, so changing the list later does not change the key.
#[derive(Clone, PartialEq, Eq, Hash)]
enum XeKey {
    Int(i64),
    Float(XeFloatKey),
    Frac(i64, u32),
    Text(XeStr),
    Boolean(bool),
    Pair(i64, i64),
    Whole(Box<[i64]>),
    List(Box<[XeKey]>),
    Enum(XeEnumKey),
}

#[derive(Clone)]
struct XeFloatKey {
    bits: u64,
    number: XeNum,
}

impl PartialEq for XeFloatKey {
    fn eq(&self, other: &Self) -> bool {
        self.bits == other.bits
    }
}

impl Eq for XeFloatKey {}

impl std::hash::Hash for XeFloatKey {
    fn hash<H: std::hash::Hasher>(&self, state: &mut H) {
        self.bits.hash(state);
    }
}

#[derive(Clone)]
struct XeEnumKey {
    id: &'static str,
    value: XeValue,
}

impl PartialEq for XeEnumKey {
    fn eq(&self, other: &Self) -> bool {
        self.id == other.id
    }
}

impl Eq for XeEnumKey {}

impl std::hash::Hash for XeEnumKey {
    fn hash<H: std::hash::Hasher>(&self, state: &mut H) {
        self.id.hash(state);
    }
}

impl XeKey {
    #[inline]
    fn from_value(value: &XeValue) -> XeKey {
        if let XeValue::Text(text) = value {
            return XeKey::Text(text.clone());
        }
        XeKey::try_from_value(value).unwrap_or_else(|problem| xe_raise("TypeError", &problem))
    }

    fn try_from_value(value: &XeValue) -> Result<XeKey, String> {
        XeKey::build(value, &mut Vec::new())
    }

    fn build(value: &XeValue, open: &mut Vec<usize>) -> Result<XeKey, String> {
        match value {
            XeValue::Number(n) => match (n.as_whole(), n) {
                (Some(i), _) => Ok(XeKey::Int(i)),
                (None, XeNum::Float(f)) if f.is_nan() => {
                    Err("NaN cannot be used as a map key or set item".to_string())
                }
                (None, XeNum::Frac(a, b)) if xe_frac_cmp_float(*a, *b, n.f()) != Some(std::cmp::Ordering::Equal) => {
                    Ok(XeKey::Frac(*a, *b))
                }
                (None, _) => Ok(XeKey::Float(XeFloatKey {
                    bits: n.f().to_bits(),
                    number: *n,
                })),
            },
            XeValue::Text(s) => Ok(XeKey::Text(s.clone())),
            XeValue::Boolean(b) => Ok(XeKey::Boolean(*b)),
            XeValue::List(items) => {
                let address = Rc::as_ptr(items) as usize;
                if open.contains(&address) {
                    return Err("a list that contains itself cannot be used as a map key or set item".to_string());
                }
                open.push(address);
                let items = items.borrow();
                let whole = match &*items {
                    XeItems::Ints(numbers) => XeKey::whole(numbers.len(), numbers.iter().map(|n| Some(*n))),
                    items => XeKey::whole(items.len(), items.iter().map(|item| xe_as_whole(&item))),
                };
                if let Some(key) = whole {
                    open.pop();
                    return Ok(key);
                }
                let keys = items.iter().map(|item| XeKey::build(&item, open)).collect::<Result<_, _>>();
                open.pop();
                Ok(XeKey::List(keys?))
            }
            XeValue::Struct(object) if object.borrow().shape.is_enum => {
                let object = object.borrow();
                if !object.values.is_empty() {
                    return Err(format!(
                        "{} has fields, so it cannot be used as a map key or set item",
                        object.shape.name
                    ));
                }
                Ok(XeKey::Enum(XeEnumKey {
                    id: object.shape.id,
                    value: value.clone(),
                }))
            }
            other => Err(format!(
                "a {} cannot be used as a map key or set item; use a number, text, boolean or list",
                other.type_name()
            )),
        }
    }

    fn whole(count: usize, mut numbers: impl Iterator<Item = Option<i64>>) -> Option<XeKey> {
        if count == 2 {
            return Some(XeKey::Pair(numbers.next()??, numbers.next()??));
        }
        numbers.collect::<Option<_>>().map(XeKey::Whole)
    }

    fn of_items(items: &[XeValue]) -> Option<XeKey> {
        XeKey::whole(items.len(), items.iter().map(xe_as_whole))
    }

    fn to_value(&self) -> XeValue {
        match self {
            XeKey::Pair(a, b) => xe_list_of(XeItems::Ints([*a, *b].into())),
            XeKey::Whole(numbers) => xe_list_of(XeItems::Ints(numbers.iter().copied().collect())),
            XeKey::Int(i) => XeValue::Number(XeNum::Int(*i)),
            XeKey::Float(key) => XeValue::Number(key.number),
            XeKey::Frac(n, d) => XeValue::Number(XeNum::Frac(*n, *d)),
            XeKey::Text(s) => XeValue::Text(s.clone()),
            XeKey::Boolean(b) => XeValue::Boolean(*b),
            XeKey::List(keys) => xe_list(keys.iter().map(XeKey::to_value).collect()),
            XeKey::Enum(key) => key.value.clone(),
        }
    }
}

fn xe_as_whole(value: &XeValue) -> Option<i64> {
    match value {
        XeValue::Number(number) => number.as_whole(),
        _ => None,
    }
}

impl fmt::Display for XeKey {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "{}", XeItem(&self.to_value()))
    }
}

/// A value shown inside a list, map or struct: text is quoted so `"1"` and `1` differ.
struct XeItem<'a>(&'a XeValue);

impl fmt::Display for XeItem<'_> {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self.0 {
            XeValue::Text(s) => write!(f, "{:?}", s),
            other => write!(f, "{}", other),
        }
    }
}

fn xe_fold(a: u64, b: u64) -> u64 {
    let product = (a as u128).wrapping_mul(b as u128);
    (product as u64) ^ ((product >> 64) as u64)
}

thread_local! {
    /// Random keys chosen once per run, so collisions cannot be precomputed.
    static XE_HASH_SEED: (u64, u64) = {
        use std::hash::BuildHasher;
        let state = std::collections::hash_map::RandomState::new();
        (state.hash_one(1u8) | 1, state.hash_one(2u8) | 1)
    };
    static XE_SECURE_HASH: std::collections::hash_map::RandomState =
        std::collections::hash_map::RandomState::new();
}

/// A seeded folded-multiply hash, in the style of foldhash and wyhash.
struct XeFastHasher {
    state: u64,
    key: u64,
}

impl std::hash::Hasher for XeFastHasher {
    fn write(&mut self, bytes: &[u8]) {
        let mut chunks = bytes.chunks_exact(8);
        for chunk in &mut chunks {
            self.write_u64(u64::from_le_bytes(chunk.try_into().unwrap()));
        }
        let rest = chunks.remainder();
        let mut last = [0u8; 8];
        last[..rest.len()].copy_from_slice(rest);
        self.write_u64(u64::from_le_bytes(last) ^ ((rest.len() as u64) << 56));
    }

    fn write_u8(&mut self, n: u8) {
        self.write_u64(n as u64);
    }

    fn write_usize(&mut self, n: usize) {
        self.write_u64(n as u64);
    }

    fn write_isize(&mut self, n: isize) {
        self.write_u64(n as u64);
    }

    fn write_u64(&mut self, n: u64) {
        self.state = xe_fold(self.state ^ n, 0x2d35_8dcc_aa6c_78a5 ^ self.key).rotate_left(23);
    }

    fn finish(&self) -> u64 {
        xe_fold(self.state, self.key)
    }
}

fn xe_fast_hash(key: &XeKey) -> u64 {
    use std::hash::{Hash, Hasher};
    let (state, seed) = XE_HASH_SEED.with(|seed| *seed);
    let mut hasher = XeFastHasher { state, key: seed };
    key.hash(&mut hasher);
    hasher.finish()
}

/// Randomly keyed SipHash: slower, but collisions cannot be crafted without the key.
fn xe_secure_hash(key: &XeKey) -> u64 {
    use std::hash::BuildHasher;
    XE_SECURE_HASH.with(|state| state.hash_one(key))
}

const XE_SLOT_EMPTY: u32 = u32::MAX;
const XE_SLOT_DELETED: u32 = u32::MAX - 1;

/// An insertion-ordered map, laid out like CPython's dict: the entries in insertion order,
/// and an open-addressing table of entry positions, so each key is stored once.
/// A set is an `XeMap<()>`.
///
/// Keys are hashed with a fast seeded hash. If lookups probe far more slots than a good
/// hash would (a sign of keys crafted to collide), the map switches to SipHash for good.
#[derive(Clone)]
struct XeMap<V = XeValue> {
    entries: Vec<Option<(XeKey, V)>>,
    hashes: Vec<u64>,
    slots: Vec<u32>,
    live: usize,
    deleted: usize,
    secure: bool,
    operations: usize,
    probes: usize,
}

impl<V> Default for XeMap<V> {
    fn default() -> Self {
        XeMap {
            entries: Vec::new(),
            hashes: Vec::new(),
            slots: Vec::new(),
            live: 0,
            deleted: 0,
            secure: false,
            operations: 0,
            probes: 0,
        }
    }
}

impl XeMap<()> {
    fn add(&mut self, key: XeKey) -> bool {
        let before = self.live;
        self.insert(key, ());
        self.live > before
    }
}

impl<V> XeMap<V> {
    fn hash(&self, key: &XeKey) -> u64 {
        if self.secure {
            xe_secure_hash(key)
        } else {
            xe_fast_hash(key)
        }
    }

    /// The slot holding `key`, if it is in the map, and how many slots were probed past the first.
    fn find(&self, hash: u64, key: &XeKey) -> (Option<usize>, usize) {
        if self.slots.is_empty() {
            return (None, 0);
        }
        let mask = self.slots.len() - 1;
        let mut i = hash as usize & mask;
        let mut probes = 0;
        loop {
            match self.slots[i] {
                XE_SLOT_EMPTY => return (None, probes),
                XE_SLOT_DELETED => {}
                entry => {
                    let entry = entry as usize;
                    if self.hashes[entry] == hash
                        && self.entries[entry].as_ref().is_some_and(|(k, _)| k == key)
                    {
                        return (Some(i), probes);
                    }
                }
            }
            i = (i + 1) & mask;
            probes += 1;
        }
    }

    fn get(&self, key: &XeKey) -> Option<&V> {
        let slot = self.find(self.hash(key), key).0?;
        self.entries[self.slots[slot] as usize].as_ref().map(|(_, value)| value)
    }

    fn insert(&mut self, key: XeKey, value: V) {
        let hash = self.hash(&key);
        let (found, probes) = self.find(hash, &key);
        if !self.secure {
            // A good hash averages about one probe here; 16 means the keys collide on purpose.
            self.operations += 1;
            self.probes += probes;
            if self.probes > 16 * self.operations + 64 {
                self.secure = true;
                self.hashes = self
                    .entries
                    .iter()
                    .map(|entry| entry.as_ref().map_or(0, |(key, _)| xe_secure_hash(key)))
                    .collect();
                self.rebuild();
                return self.insert(key, value);
            }
        }
        if let Some(slot) = found {
            if let Some(entry) = &mut self.entries[self.slots[slot] as usize] {
                entry.1 = value;
            }
            return;
        }
        if (self.live + self.deleted + 1) * 3 > self.slots.len() * 2 {
            self.rebuild();
        }
        let mask = self.slots.len() - 1;
        let mut i = hash as usize & mask;
        while self.slots[i] != XE_SLOT_EMPTY && self.slots[i] != XE_SLOT_DELETED {
            i = (i + 1) & mask;
        }
        if self.slots[i] == XE_SLOT_DELETED {
            self.deleted -= 1;
        }
        self.slots[i] = self.entries.len() as u32;
        self.entries.push(Some((key, value)));
        self.hashes.push(hash);
        self.live += 1;
    }

    fn remove(&mut self, key: &XeKey) -> Option<V> {
        let slot = self.find(self.hash(key), key).0?;
        let entry = self.slots[slot] as usize;
        self.slots[slot] = XE_SLOT_DELETED;
        self.deleted += 1;
        self.live -= 1;
        let (_, value) = self.entries[entry].take()?;
        if self.entries.len() > 2 * self.live + 8 {
            self.rebuild();
        }
        Some(value)
    }

    /// Drops removed entries and rebuilds the table with room to grow.
    fn rebuild(&mut self) {
        if self.live < self.entries.len() {
            let mut hashes = self.hashes.iter();
            let mut kept = Vec::with_capacity(self.live);
            self.entries.retain(|entry| {
                let hash = *hashes.next().unwrap();
                if entry.is_some() {
                    kept.push(hash);
                }
                entry.is_some()
            });
            self.hashes = kept;
        }
        let size = ((self.live + 1) * 2).next_power_of_two().max(8);
        if size >= XE_SLOT_DELETED as usize {
            xe_raise("OverflowError", "a map or set cannot hold this many items");
        }
        self.slots = vec![XE_SLOT_EMPTY; size];
        self.deleted = 0;
        self.operations = 0;
        self.probes = 0;
        let mask = size - 1;
        for (entry, hash) in self.hashes.iter().enumerate() {
            let mut i = *hash as usize & mask;
            while self.slots[i] != XE_SLOT_EMPTY {
                i = (i + 1) & mask;
            }
            self.slots[i] = entry as u32;
        }
    }

    fn iter(&self) -> impl Iterator<Item = &(XeKey, V)> {
        self.entries.iter().flatten()
    }

    fn len(&self) -> usize {
        self.live
    }
}

struct XeShape {
    name: &'static str,
    id: &'static str,
    fields: &'static [&'static str],
    methods: fn(&str) -> Option<XeValue>,
    is_enum: bool,
    check: Option<fn(usize, &mut XeValue)>,
}

#[derive(Clone)]
struct XeStruct {
    shape: &'static XeShape,
    values: Box<[XeValue]>,
}

fn xe_no_methods(_: &str) -> Option<XeValue> {
    None
}

impl XeStruct {
    fn position(&self, field: &str) -> Option<usize> {
        self.shape.fields.iter().position(|name| *name == field)
    }

    fn get(&self, field: &str) -> Option<&XeValue> {
        self.position(field).map(|position| &self.values[position])
    }

    fn get_mut(&mut self, field: &str) -> Option<&mut XeValue> {
        self.position(field).map(|position| &mut self.values[position])
    }

    #[inline(always)]
    fn at(&self, field: &'static str, position: usize) -> Option<&XeValue> {
        match self.shape.fields.get(position) {
            Some(name) if std::ptr::eq(*name, field) || *name == field => self.values.get(position),
            _ => None,
        }
    }

    fn entries(&self) -> impl Iterator<Item = (&'static str, &XeValue)> {
        self.shape.fields.iter().copied().zip(self.values.iter())
    }
}

struct XeFunction {
    name: String,
    min_args: usize,
    max_args: Option<usize>,
    params: Vec<&'static str>,
    defaults: Vec<Rc<dyn Fn() -> XeValue>>,
    variadic: bool,
    call: Box<dyn Fn(Vec<XeValue>) -> XeValue>,
    origin: std::cell::OnceCell<Box<dyn std::any::Any>>,
}

/// A dynamic XE value. Lists, maps, structs and functions are shared references:
/// assigning or passing them never copies, as in Python.
#[derive(Clone)]
enum XeValue {
    None,
    Number(XeNum),
    Text(XeStr),
    Boolean(bool),
    List(Rc<RefCell<XeItems>>),
    Map(Rc<RefCell<XeMap>>),
    /// An insertion-ordered set.
    Set(Rc<RefCell<XeMap<()>>>),
    Struct(Rc<RefCell<XeStruct>>),
    Function(Rc<XeFunction>),
}

impl From<XeNum> for XeValue {
    fn from(n: XeNum) -> Self {
        XeValue::Number(n)
    }
}

impl From<f64> for XeValue {
    fn from(n: f64) -> Self {
        XeValue::Number(XeNum::Float(n))
    }
}

impl From<i64> for XeValue {
    fn from(n: i64) -> Self {
        XeValue::Number(XeNum::Int(n))
    }
}

impl From<usize> for XeValue {
    fn from(n: usize) -> Self {
        XeValue::Number(XeNum::from(n))
    }
}

impl From<bool> for XeValue {
    fn from(b: bool) -> Self {
        XeValue::Boolean(b)
    }
}

impl From<String> for XeValue {
    fn from(s: String) -> Self {
        XeValue::Text(XeStr::new(s))
    }
}

impl From<XeStr> for XeValue {
    fn from(s: XeStr) -> Self {
        XeValue::Text(s)
    }
}

impl From<&str> for XeValue {
    fn from(s: &str) -> Self {
        XeValue::Text(XeStr::from(s))
    }
}

impl XeValue {
    fn type_name(&self) -> &'static str {
        match self {
            XeValue::None => "none",
            XeValue::Number(_) => "number",
            XeValue::Text(_) => "text",
            XeValue::Boolean(_) => "boolean",
            XeValue::List(_) => "list",
            XeValue::Map(_) => "map",
            XeValue::Struct(object) if object.borrow().shape.is_enum => "enum",
            XeValue::Set(_) => "set",
            XeValue::Struct(_) => "struct",
            XeValue::Function(_) => "function",
        }
    }

    #[inline(always)]
    fn as_num(&self) -> XeNum {
        match self {
            XeValue::Number(n) => *n,
            _ => self.other_as_num(),
        }
    }

    #[inline(never)]
    fn other_as_num(&self) -> XeNum {
        match self {
            XeValue::Boolean(b) => XeNum::Int(*b as i64),
            other => xe_raise("TypeError", &format!("expected a number, got {}", other.type_name())),
        }
    }

    fn as_f64(&self) -> f64 {
        self.as_num().f()
    }

    fn as_int(&self) -> i64 {
        xe_num_to_int(self.as_num())
    }

    fn as_bool(&self) -> bool {
        match self {
            XeValue::Boolean(b) => *b,
            other => xe_raise("TypeError", &format!("expected a boolean, got {}", other.type_name())),
        }
    }

    fn as_string(&self) -> XeStr {
        match self {
            XeValue::Text(s) => s.clone(),
            other => xe_raise("TypeError", &format!("expected text, got {}", other.type_name())),
        }
    }

    fn list(&self, context: &str) -> Rc<RefCell<XeItems>> {
        match self {
            XeValue::List(items) => items.clone(),
            other => xe_raise("TypeError", &format!(
                "{} expected a list, got {}",
                context,
                other.type_name()
            )),
        }
    }
}

#[derive(Clone)]
enum XeItems {
    Ints(VecDeque<i64>),
    Floats(VecDeque<f64>),
    Booleans(VecDeque<bool>),
    Any(VecDeque<XeValue>),
}

enum XeItemRef<'a> {
    Shared(&'a XeValue),
    Own(XeValue),
}

impl std::ops::Deref for XeItemRef<'_> {
    type Target = XeValue;

    #[inline(always)]
    fn deref(&self) -> &XeValue {
        match self {
            XeItemRef::Shared(value) => value,
            XeItemRef::Own(value) => value,
        }
    }
}

macro_rules! xe_each_kind {
    ($items:expr, $list:ident => $body:expr) => {
        match $items {
            XeItems::Ints($list) => $body,
            XeItems::Floats($list) => $body,
            XeItems::Booleans($list) => $body,
            XeItems::Any($list) => $body,
        }
    };
}

impl XeItems {
    fn from_vec(items: Vec<XeValue>) -> XeItems {
        if items.len() >= 8 {
            match items[0] {
                XeValue::Number(XeNum::Int(_)) => {
                    let ints = items.iter().map(|item| match item {
                        XeValue::Number(XeNum::Int(n)) => Some(*n),
                        _ => None,
                    });
                    if let Some(ints) = ints.collect() {
                        return XeItems::Ints(ints);
                    }
                }
                XeValue::Number(XeNum::Float(_)) => {
                    let floats = items.iter().map(|item| match item {
                        XeValue::Number(XeNum::Float(n)) => Some(*n),
                        _ => None,
                    });
                    if let Some(floats) = floats.collect() {
                        return XeItems::Floats(floats);
                    }
                }
                XeValue::Boolean(_) => {
                    let booleans = items.iter().map(|item| match item {
                        XeValue::Boolean(b) => Some(*b),
                        _ => None,
                    });
                    if let Some(booleans) = booleans.collect() {
                        return XeItems::Booleans(booleans);
                    }
                }
                _ => {}
            }
        }
        XeItems::Any(items.into())
    }

    #[inline(always)]
    fn len(&self) -> usize {
        xe_each_kind!(self, items => items.len())
    }

    fn is_empty(&self) -> bool {
        self.len() == 0
    }

    #[inline(always)]
    fn at(&self, position: usize) -> XeItemRef<'_> {
        match self {
            XeItems::Ints(items) => XeItemRef::Own(XeValue::Number(XeNum::Int(items[position]))),
            XeItems::Floats(items) => XeItemRef::Own(XeValue::Number(XeNum::Float(items[position]))),
            XeItems::Booleans(items) => XeItemRef::Own(XeValue::Boolean(items[position])),
            XeItems::Any(items) => XeItemRef::Shared(&items[position]),
        }
    }

    #[inline(always)]
    fn value(&self, position: usize) -> XeValue {
        match self {
            XeItems::Ints(items) => XeValue::Number(XeNum::Int(items[position])),
            XeItems::Floats(items) => XeValue::Number(XeNum::Float(items[position])),
            XeItems::Booleans(items) => XeValue::Boolean(items[position]),
            XeItems::Any(items) => items[position].clone(),
        }
    }

    fn iter(&self) -> impl Iterator<Item = XeItemRef<'_>> {
        (0..self.len()).map(|position| self.at(position))
    }

    fn to_vec(&self) -> Vec<XeValue> {
        (0..self.len()).map(|position| self.value(position)).collect()
    }

    #[inline(never)]
    fn any(&mut self) -> &mut VecDeque<XeValue> {
        if !matches!(self, XeItems::Any(_)) {
            *self = XeItems::Any(self.to_vec().into());
        }
        match self {
            XeItems::Any(items) => items,
            _ => unreachable!(),
        }
    }

    #[inline(always)]
    fn set(&mut self, position: usize, value: XeValue) {
        match (&mut *self, &value) {
            (XeItems::Any(items), _) => items[position] = value,
            (XeItems::Ints(items), XeValue::Number(XeNum::Int(n))) => items[position] = *n,
            (XeItems::Floats(items), XeValue::Number(XeNum::Float(n))) => items[position] = *n,
            (XeItems::Booleans(items), XeValue::Boolean(b)) => items[position] = *b,
            _ => self.any()[position] = value,
        }
    }

    #[inline(always)]
    fn set_number(&mut self, position: usize, value: XeNum) {
        match (&mut *self, value) {
            (XeItems::Ints(items), XeNum::Int(n)) => items[position] = n,
            (XeItems::Floats(items), XeNum::Float(n)) => items[position] = n,
            (XeItems::Any(items), _) => xe_store_number(&mut items[position], value),
            _ => self.any()[position] = XeValue::Number(value),
        }
    }

    #[inline]
    fn push_back(&mut self, value: XeValue) {
        match (&mut *self, &value) {
            (XeItems::Any(items), _) if !items.is_empty() => return items.push_back(value),
            (XeItems::Ints(items), XeValue::Number(XeNum::Int(n))) => return items.push_back(*n),
            (XeItems::Floats(items), XeValue::Number(XeNum::Float(n))) => return items.push_back(*n),
            (XeItems::Booleans(items), XeValue::Boolean(b)) => return items.push_back(*b),
            _ => {}
        }
        if !self.is_empty() {
            return self.any().push_back(value);
        }
        *self = match value {
            XeValue::Number(XeNum::Int(n)) => XeItems::Ints(VecDeque::from([n])),
            XeValue::Number(XeNum::Float(n)) => XeItems::Floats(VecDeque::from([n])),
            XeValue::Boolean(b) => XeItems::Booleans(VecDeque::from([b])),
            value => XeItems::Any(VecDeque::from([value])),
        };
    }

    fn pop_back(&mut self) -> Option<XeValue> {
        match self {
            XeItems::Ints(items) => items.pop_back().map(XeValue::from),
            XeItems::Floats(items) => items.pop_back().map(XeValue::from),
            XeItems::Booleans(items) => items.pop_back().map(XeValue::from),
            XeItems::Any(items) => items.pop_back(),
        }
    }

    fn insert(&mut self, position: usize, value: XeValue) {
        match (&mut *self, &value) {
            (XeItems::Ints(items), XeValue::Number(XeNum::Int(n))) => items.insert(position, *n),
            (XeItems::Floats(items), XeValue::Number(XeNum::Float(n))) => items.insert(position, *n),
            (XeItems::Booleans(items), XeValue::Boolean(b)) => items.insert(position, *b),
            _ => self.any().insert(position, value),
        }
    }

    fn remove(&mut self, position: usize) -> Option<XeValue> {
        match self {
            XeItems::Ints(items) => items.remove(position).map(XeValue::from),
            XeItems::Floats(items) => items.remove(position).map(XeValue::from),
            XeItems::Booleans(items) => items.remove(position).map(XeValue::from),
            XeItems::Any(items) => items.remove(position),
        }
    }

    fn swap(&mut self, a: usize, b: usize) {
        xe_each_kind!(self, items => items.swap(a, b))
    }

    fn reverse(&mut self) {
        xe_each_kind!(self, items => items.make_contiguous().reverse())
    }

    fn slice(&self, start: usize, end: usize) -> XeItems {
        match self {
            XeItems::Ints(items) => XeItems::Ints(items.range(start..end).copied().collect()),
            XeItems::Floats(items) => XeItems::Floats(items.range(start..end).copied().collect()),
            XeItems::Booleans(items) => XeItems::Booleans(items.range(start..end).copied().collect()),
            XeItems::Any(items) => XeItems::Any(items.range(start..end).cloned().collect()),
        }
    }

    fn extend(&mut self, other: &XeItems) {
        if self.is_empty() {
            *self = other.clone();
            return;
        }
        match (&mut *self, other) {
            (XeItems::Ints(items), XeItems::Ints(more)) => items.extend(more),
            (XeItems::Floats(items), XeItems::Floats(more)) => items.extend(more),
            (XeItems::Booleans(items), XeItems::Booleans(more)) => items.extend(more),
            (XeItems::Any(items), XeItems::Any(more)) => items.extend(more.iter().cloned()),
            _ if other.is_empty() => {}
            _ => self.any().extend(other.to_vec()),
        }
    }

    fn find(&self, item: &XeValue) -> Option<usize> {
        if let (XeItems::Ints(items), XeValue::Number(XeNum::Int(n))) = (self, item) {
            return items.iter().position(|other| other == n);
        }
        self.iter().position(|other| xe_eq(&other, item))
    }
}

fn xe_list(items: Vec<XeValue>) -> XeValue {
    xe_list_of(XeItems::from_vec(items))
}

fn xe_list_of(items: XeItems) -> XeValue {
    XeValue::List(Rc::new(RefCell::new(items)))
}

fn xe_make_map(pairs: Vec<(XeValue, XeValue)>) -> XeValue {
    let mut map = XeMap::default();
    for (key, value) in pairs {
        map.insert(XeKey::from_value(&key), value);
    }
    XeValue::Map(Rc::new(RefCell::new(map)))
}

fn xe_make_object(shape: &'static XeShape, mut values: Vec<XeValue>) -> XeValue {
    if let Some(check) = shape.check {
        values.iter_mut().enumerate().for_each(|(index, value)| check(index, value));
    }
    XeValue::Struct(Rc::new(RefCell::new(XeStruct {
        shape,
        values: values.into_boxed_slice(),
    })))
}

fn xe_function(
    name: &str,
    min_args: usize,
    max_args: Option<usize>,
    call: Box<dyn Fn(Vec<XeValue>) -> XeValue>,
) -> XeValue {
    XeValue::Function(Rc::new(XeFunction {
        name: name.to_string(),
        min_args,
        max_args,
        params: Vec::new(),
        defaults: Vec::new(),
        variadic: false,
        call,
        origin: std::cell::OnceCell::new(),
    }))
}

fn xe_user_function(
    name: &str,
    params: Vec<&'static str>,
    required: usize,
    defaults: Vec<Rc<dyn Fn() -> XeValue>>,
    call: Box<dyn Fn(Vec<XeValue>) -> XeValue>,
) -> XeValue {
    XeValue::Function(Rc::new(XeFunction {
        name: name.to_string(),
        min_args: required,
        max_args: Some(params.len()),
        params,
        defaults,
        variadic: false,
        call,
        origin: std::cell::OnceCell::new(),
    }))
}

fn xe_variadic(value: XeValue) -> XeValue {
    match value {
        XeValue::Function(mut function) => {
            if let Some(inner) = Rc::get_mut(&mut function) {
                inner.variadic = true;
                inner.max_args = None;
            }
            XeValue::Function(function)
        }
        other => other,
    }
}

type XeSelf = Rc<RefCell<std::rc::Weak<XeFunction>>>;

fn xe_recursive_function(make: impl FnOnce(XeSelf) -> XeValue) -> XeValue {
    let slot: XeSelf = Rc::new(RefCell::new(std::rc::Weak::new()));
    let function = make(slot.clone());
    if let XeValue::Function(inner) = &function {
        *slot.borrow_mut() = Rc::downgrade(inner);
    }
    function
}

fn xe_self_function(slot: &XeSelf) -> XeValue {
    match slot.borrow().upgrade() {
        Some(function) => XeValue::Function(function),
        None => xe_runtime_error("a function was called after it was freed"),
    }
}

fn xe_call(callee: &XeValue, mut args: Vec<XeValue>) -> XeValue {
    match callee {
        XeValue::Function(function) => {
            if function.variadic {
                let fixed = function.params.len() - 1;
                if args.len() > fixed {
                    let rest = args.split_off(fixed);
                    args.push(xe_list(rest));
                }
            }
            if args.len() >= function.min_args && args.len() < function.params.len() {
                for i in args.len()..function.params.len() {
                    match function.defaults.get(i - function.min_args) {
                        Some(default) => args.push(default()),
                        None => break,
                    }
                }
            }
            let count = args.len();
            let too_few = count < function.min_args;
            let too_many = function.max_args.is_some_and(|max| count > max);
            if too_few || too_many {
                let expected = match function.max_args {
                    Some(max) if max == function.min_args => max.to_string(),
                    Some(max) => format!("{} to {}", function.min_args, max),
                    None => format!("at least {}", function.min_args),
                };
                xe_raise("TypeError", &format!(
                    "function '{}' expects {}, got {}",
                    function.name,
                    xe_argument_count(&expected),
                    count
                ));
            }
            (function.call)(args)
        }
        other => xe_raise("TypeError", &format!("a {} value is not a function", other.type_name())),
    }
}

fn xe_argument_count(expected: &str) -> String {
    if expected == "1" || expected.ends_with(" least 1") || expected.ends_with(" most 1") {
        format!("{expected} argument")
    } else {
        format!("{expected} arguments")
    }
}

fn xe_call_kw(callee: &XeValue, mut args: Vec<XeValue>, keywords: Vec<(&str, XeValue)>) -> XeValue {
    let function = match callee {
        XeValue::Function(function) => function,
        other => xe_raise("TypeError", &format!("a {} value is not a function", other.type_name())),
    };
    if function.variadic {
        let fixed = function.params.len() - 1;
        let rest = function.params[fixed];
        if keywords.iter().any(|(name, _)| *name == rest) {
            xe_raise("TypeError", &format!(
                "'{}' collects the extra arguments of '{}' and cannot be given by keyword",
                rest, function.name
            ));
        }
        if args.len() > fixed {
            let extras = args.split_off(fixed);
            args.push(xe_list(extras));
        }
    }
    if function.params.is_empty() {
        xe_raise("TypeError", &format!(
            "function '{}' does not accept keyword arguments",
            function.name
        ));
    }
    let total = function.params.len();
    if args.len() > total {
        xe_raise("TypeError", &format!(
            "function '{}' expects {}, got {}",
            function.name,
            xe_argument_count(&format!("at most {total}")),
            args.len()
        ));
    }
    let mut slots: Vec<Option<XeValue>> = args.into_iter().map(Some).collect();
    slots.resize(total, None);
    for (name, value) in keywords {
        match function.params.iter().position(|param| *param == name) {
            None => xe_raise("TypeError", &format!(
                "function '{}' has no parameter named '{}'",
                function.name, name
            )),
            Some(index) if slots[index].is_some() => xe_raise("TypeError", &format!(
                "argument '{}' of '{}' is given more than once",
                name, function.name
            )),
            Some(index) => slots[index] = Some(value),
        }
    }
    let args = slots
        .into_iter()
        .enumerate()
        .map(|(index, slot)| match slot {
            Some(value) => value,
            None if index >= function.min_args => (function.defaults[index - function.min_args])(),
            None => xe_raise("TypeError", &format!(
                "missing argument '{}' in call to '{}'",
                function.params[index], function.name
            )),
        })
        .collect();
    (function.call)(args)
}

fn xe_call_method(
    object: XeValue,
    name: &str,
    args: Vec<XeValue>,
    keywords: Vec<(&str, XeValue)>,
    fallback: Option<XeValue>,
    field_first: bool,
) -> XeValue {
    let method = match &object {
        XeValue::Struct(value) => (value.borrow().shape.methods)(name),
        _ => None,
    };
    let field = match &object {
        _ if !field_first || method.is_some() => None,
        XeValue::Struct(value) => value.borrow().get(name).cloned(),
        XeValue::Map(map) => map.borrow().get(&XeKey::Text(XeStr::from(name))).cloned(),
        _ => None,
    };
    if let Some(function) = field {
        return if keywords.is_empty() {
            xe_call(&function, args)
        } else {
            xe_call_kw(&function, args, keywords)
        };
    }
    let (function, args) = match method.or(fallback) {
        Some(function) => {
            let mut full = Vec::with_capacity(args.len() + 1);
            full.push(object);
            full.extend(args);
            (function, full)
        }
        None => (xe_get_field(&object, name), args),
    };
    if keywords.is_empty() {
        xe_call(&function, args)
    } else {
        xe_call_kw(&function, args, keywords)
    }
}

fn xe_unpack(value: XeValue, count: usize) -> Vec<XeValue> {
    let items = match &value {
        XeValue::List(_) | XeValue::Text(_) | XeValue::Map(_) | XeValue::Set(_) => xe_iter(&value),
        other => xe_raise("TypeError", &format!("cannot unpack a {} value", other.type_name())),
    };
    if items.len() != count {
        let problem = if items.len() > count { "too many" } else { "not enough" };
        xe_raise("ValueError", &format!(
            "{} values to unpack (expected {}, got {})",
            problem,
            count,
            items.len()
        ));
    }
    items
}

// ---------------------------------------------------------------------------
// Display
// ---------------------------------------------------------------------------

thread_local! {
    /// Containers being displayed, so self-containing values print `[...]`.
    static XE_DISPLAYING: RefCell<Vec<usize>> = const { RefCell::new(Vec::new()) };
}

fn xe_display_once(
    f: &mut fmt::Formatter<'_>,
    address: usize,
    placeholder: &str,
    body: impl FnOnce(&mut fmt::Formatter<'_>) -> fmt::Result,
) -> fmt::Result {
    if XE_DISPLAYING.with(|seen| seen.borrow().contains(&address)) {
        return write!(f, "{}", placeholder);
    }
    XE_DISPLAYING.with(|seen| seen.borrow_mut().push(address));
    let result = body(f);
    XE_DISPLAYING.with(|seen| seen.borrow_mut().pop());
    result
}

fn xe_format_number(n: f64) -> String {
    if n == 0.0 {
        // Avoid printing negative zero as "-0".
        "0".to_string()
    } else {
        n.to_string()
    }
}

impl fmt::Display for XeValue {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            XeValue::None => write!(f, "none"),
            XeValue::Number(n) => write!(f, "{}", n),
            XeValue::Text(s) => write!(f, "{}", s),
            XeValue::Boolean(b) => write!(f, "{}", b),
            XeValue::List(items) => xe_display_once(f, Rc::as_ptr(items) as usize, "[...]", |f| {
                write!(f, "[")?;
                for (i, item) in items.borrow().iter().enumerate() {
                    if i > 0 {
                        write!(f, ", ")?;
                    }
                    write!(f, "{}", XeItem(&item))?;
                }
                write!(f, "]")
            }),
            XeValue::Map(map) => xe_display_once(f, Rc::as_ptr(map) as usize, "{...}", |f| {
                write!(f, "{{")?;
                for (i, (key, value)) in map.borrow().iter().enumerate() {
                    if i > 0 {
                        write!(f, ", ")?;
                    }
                    write!(f, "{}: {}", key, XeItem(value))?;
                }
                write!(f, "}}")
            }),
            XeValue::Set(set) => {
                let set = set.borrow();
                if set.len() == 0 {
                    return write!(f, "set()");
                }
                write!(f, "{{")?;
                for (i, (key, _)) in set.iter().enumerate() {
                    if i > 0 {
                        write!(f, ", ")?;
                    }
                    write!(f, "{}", key)?;
                }
                write!(f, "}}")
            }
            XeValue::Struct(object) if object.borrow().shape.is_enum => {
                xe_display_once(f, Rc::as_ptr(object) as usize, "...", |f| {
                    let object = object.borrow();
                    write!(f, "{}", object.shape.name)?;
                    if object.values.is_empty() {
                        return Ok(());
                    }
                    write!(f, "(")?;
                    for (i, (name, value)) in object.entries().enumerate() {
                        if i > 0 {
                            write!(f, ", ")?;
                        }
                        write!(f, "{}: {}", name, XeItem(value))?;
                    }
                    write!(f, ")")
                })
            }
            XeValue::Struct(object) => {
                xe_display_once(f, Rc::as_ptr(object) as usize, "...", |f| {
                    let object = object.borrow();
                    write!(f, "{} {{ ", object.shape.name)?;
                    for (i, (name, value)) in object.entries().enumerate() {
                        if i > 0 {
                            write!(f, ", ")?;
                        }
                        write!(f, "{}: {}", name, XeItem(value))?;
                    }
                    write!(f, " }}")
                })
            }
            XeValue::Function(function) => write!(f, "<function {}>", function.name),
        }
    }
}

// ---------------------------------------------------------------------------
// Errors, locations and program start
// ---------------------------------------------------------------------------

/// The payload of an XE runtime error; `try`/`catch` catches it.
struct XeRuntimeError {
    kind: String,
    message: String,
}

thread_local! {
    static XE_CAUGHT: RefCell<(String, usize)> = RefCell::new((String::from("Error"), 0));
}

fn xe_raise(kind: &str, message: &str) -> ! {
    std::panic::panic_any(XeRuntimeError {
        kind: kind.to_string(),
        message: message.to_string(),
    })
}

fn xe_runtime_error(message: &str) -> ! {
    xe_raise("Error", message)
}

fn xe_error_is(kind: &XeValue) -> bool {
    let kind = kind.to_string();
    kind == "Error" || XE_CAUGHT.with(|caught| caught.borrow().0 == kind)
}

fn xe_rethrow(message: &XeValue) {
    let (kind, location) = XE_CAUGHT.with(|caught| caught.borrow().clone());
    xe_loc(location);
    xe_raise(&kind, &message.to_string())
}

fn xe_panic_message(payload: Box<dyn std::any::Any + Send>) -> String {
    let kind = payload
        .downcast_ref::<XeRuntimeError>()
        .map_or_else(|| String::from("Error"), |error| error.kind.clone());
    XE_CAUGHT.with(|caught| *caught.borrow_mut() = (kind, xe_current_location()));
    if let Some(error) = payload.downcast_ref::<XeRuntimeError>() {
        error.message.clone()
    } else if let Some(message) = payload.downcast_ref::<&str>() {
        format!("internal error: {}", message)
    } else if let Some(message) = payload.downcast_ref::<String>() {
        format!("internal error: {}", message)
    } else {
        "internal error".to_string()
    }
}

/// Control flow leaving a `try` body, which runs inside a closure.
enum XeFlow<R> {
    Normal,
    Break,
    Continue,
    Return(R),
}

type XePanic = Box<dyn std::any::Any + Send>;

fn xe_guarded(program: fn()) -> Result<(), (XePanic, usize)> {
    std::panic::catch_unwind(program).map_err(|payload| (payload, xe_current_location()))
}

fn xe_start(program: fn()) {
    // Errors are reported below, with the XE source location, instead of by Rust.
    std::panic::set_hook(Box::new(|_| {}));
    // A large stack so deeply recursive XE programs work.
    let outcome = std::thread::Builder::new()
        .stack_size(256 * 1024 * 1024)
        .spawn(move || xe_guarded(program))
        .map(|handle| handle.join().unwrap_or_else(|payload| Err((payload, 0))))
        .unwrap_or_else(|_| xe_guarded(program));
    let _ = io::stdout().flush();
    if let Err((payload, location)) = outcome {
        xe_report(&xe_panic_message(payload), location);
        std::process::exit(1);
    }
}

fn xe_report(message: &str, location: usize) {
    match XE_LOCATIONS.get(location) {
        Some((file, line, text)) if *line > 0 => {
            eprintln!("Runtime error in {} at line {}: {}", file, line, message);
            eprintln!("    {}", text.trim());
        }
        _ => eprintln!("Runtime error: {}", message),
    }
}

// ---------------------------------------------------------------------------
// Module-level variables
// ---------------------------------------------------------------------------

type XeGlobal<T> = std::thread::LocalKey<RefCell<Option<T>>>;

fn xe_gget<T: Clone + 'static>(key: &'static XeGlobal<T>, name: &str) -> T {
    key.with(|cell| match &*cell.borrow() {
        Some(value) => value.clone(),
        None => xe_raise("NameError", &format!("variable '{}' was used before it was assigned", name)),
    })
}

fn xe_gref<T: 'static, R>(key: &'static XeGlobal<T>, name: &str, body: impl FnOnce(&T) -> R) -> R {
    key.with(|cell| match &*cell.borrow() {
        Some(value) => body(value),
        None => xe_raise("NameError", &format!("variable '{}' was used before it was assigned", name)),
    })
}

fn xe_gappend(key: &'static XeGlobal<XeStr>, text: &str) {
    key.with(|cell| {
        if let Some(value) = &mut *cell.borrow_mut() {
            value.push_str(text);
        }
    })
}

fn xe_gset<T: 'static>(key: &'static XeGlobal<T>, value: T) {
    key.with(|cell| *cell.borrow_mut() = Some(value));
}

type XeCopyGlobal<T> = std::thread::LocalKey<std::cell::Cell<Option<T>>>;

fn xe_gcget<T: Copy + 'static>(key: &'static XeCopyGlobal<T>, name: &str) -> T {
    match key.get() {
        Some(value) => value,
        None => xe_raise("NameError", &format!("variable '{}' was used before it was assigned", name)),
    }
}

fn xe_gcset<T: Copy + 'static>(key: &'static XeCopyGlobal<T>, value: T) {
    key.set(Some(value));
}

type XeCell<T> = Rc<RefCell<Option<T>>>;

fn xe_cell<T>() -> XeCell<T> {
    Rc::new(RefCell::new(None))
}

fn xe_cell_of<T>(value: T) -> XeCell<T> {
    Rc::new(RefCell::new(Some(value)))
}

fn xe_cget<T: Clone>(cell: &XeCell<T>, name: &str) -> T {
    match &*cell.borrow() {
        Some(value) => value.clone(),
        None => xe_raise("NameError", &format!("variable '{}' was used before it was assigned", name)),
    }
}

fn xe_cset<T>(cell: &XeCell<T>, value: T) {
    *cell.borrow_mut() = Some(value);
}

// ---------------------------------------------------------------------------
// Operators
// ---------------------------------------------------------------------------

#[inline]
fn xe_div(left: XeNum, right: XeNum) -> XeNum {
    if right.is_zero() {
        xe_raise("ZeroDivisionError", "division by zero");
    }
    match (left, right) {
        (XeNum::Int(a), XeNum::Int(b)) => match a.checked_rem(b) {
            Some(0) => XeNum::Int(a.checked_div(b).unwrap_or_else(|| xe_overflow("/", a, b))),
            Some(_) => XeNum::Float(a as f64 / b as f64),
            None => xe_overflow("/", a, b),
        },
        (a @ (XeNum::Int(_) | XeNum::Float(_)), b @ (XeNum::Int(_) | XeNum::Float(_))) => {
            XeNum::Float(a.f() / b.f())
        }
        (a, b) => XeNum::from_words(xe_frac_words(a.to_words(), b.to_words(), "/")),
    }
}

fn xe_float_floor_div(a: f64, b: f64) -> f64 {
    let remainder = a % b;
    let mut quotient = (a - remainder) / b;
    if remainder != 0.0 && ((remainder < 0.0) != (b < 0.0)) {
        quotient -= 1.0;
    }
    let floor = quotient.floor();
    if quotient - floor > 0.5 { floor + 1.0 } else { floor }
}

#[inline]
fn xe_floor_div(left: XeNum, right: XeNum) -> XeNum {
    if right.is_zero() {
        xe_raise("ZeroDivisionError", "division by zero");
    }
    match (left, right) {
        (XeNum::Int(a), XeNum::Int(b)) => XeNum::Int(xe_int_floor_div(a, b)),
        (a @ (XeNum::Int(_) | XeNum::Float(_)), b @ (XeNum::Int(_) | XeNum::Float(_))) => {
            XeNum::Float(xe_float_floor_div(a.f(), b.f()))
        }
        (a, b) => XeNum::from_words(xe_frac_words(a.to_words(), b.to_words(), "//")),
    }
}

/// Modulo with the sign of the divisor, so `a == (a // b) * b + a % b`.
fn xe_mod(left: XeNum, right: XeNum) -> XeNum {
    if right.is_zero() {
        xe_raise("ZeroDivisionError", "modulo by zero");
    }
    match (left, right) {
        (XeNum::Int(a), XeNum::Int(b)) => XeNum::Int(xe_int_mod(a, b)),
        (a @ XeNum::Frac(..), b @ (XeNum::Int(_) | XeNum::Frac(..)))
        | (a @ XeNum::Int(_), b @ XeNum::Frac(..)) => {
            let whole = xe_floor_div(a, b);
            a - b * whole
        }
        (a, b) => {
            let (a, b) = (a.f(), b.f());
            let remainder = a % b;
            if remainder != 0.0 && ((remainder < 0.0) != (b < 0.0)) {
                XeNum::Float(remainder + b)
            } else {
                XeNum::Float(remainder)
            }
        }
    }
}

fn xe_pow(left: XeNum, right: XeNum) -> XeNum {
    match (left, right) {
        (XeNum::Int(a), XeNum::Int(b)) if b >= 0 => {
            let result = match a {
                0 | 1 => Some(if b == 0 { 1 } else { a }),
                -1 => Some(if b % 2 == 0 { 1 } else { -1 }),
                _ => u32::try_from(b).ok().and_then(|b| a.checked_pow(b)),
            };
            XeNum::Int(result.unwrap_or_else(|| xe_overflow("**", a, b)))
        }
        (XeNum::Frac(n, d), XeNum::Int(e)) => {
            let power = |x: i64| {
                u32::try_from(e.unsigned_abs())
                    .ok()
                    .and_then(|e| (x as i128).checked_pow(e))
                    .unwrap_or_else(|| xe_overflow("**", left, right))
            };
            if e >= 0 {
                xe_frac(power(n), power(d.into()), "**")
            } else {
                xe_frac(power(d.into()), power(n), "**")
            }
        }
        (a, b) => XeNum::Float(a.f().powf(b.f())),
    }
}

fn xe_concat(mut left: XeStr, right: &str) -> XeStr {
    left.push_str(right);
    left
}

fn xe_operator_error(op: &str, left: &XeValue, right: &XeValue) -> ! {
    xe_raise("TypeError", &format!(
        "operator '{}' is not defined for {} and {}",
        op,
        left.type_name(),
        right.type_name()
    ))
}

#[inline(always)]
fn xe_add(left: &XeValue, right: &XeValue) -> XeValue {
    match (left, right) {
        (XeValue::Number(a), XeValue::Number(b)) => XeValue::Number(*a + *b),
        _ => xe_join(left, right),
    }
}

#[inline(never)]
fn xe_join(left: &XeValue, right: &XeValue) -> XeValue {
    match (left, right) {
        (XeValue::Boolean(_), XeValue::Number(_) | XeValue::Boolean(_)) | (XeValue::Number(_), XeValue::Boolean(_)) => {
            XeValue::Number(left.as_num() + right.as_num())
        }
        (XeValue::Text(a), _) => XeValue::from(format!("{}{}", a, right)),
        (_, XeValue::Text(b)) => XeValue::from(format!("{}{}", left, b)),
        (XeValue::List(a), XeValue::List(b)) => {
            let mut items = a.borrow().clone();
            items.extend(&b.borrow());
            xe_list_of(items)
        }
        _ => xe_operator_error("+", left, right),
    }
}

fn xe_repeat_len(len: usize, times: usize) -> usize {
    len.checked_mul(times)
        .unwrap_or_else(|| xe_raise("OverflowError", &format!("cannot repeat {len} items {times} times: too large")))
}

fn xe_repeat_list(items: &Rc<RefCell<XeItems>>, times: XeNum) -> XeValue {
    fn repeat<T: Clone>(items: &VecDeque<T>, times: usize) -> VecDeque<T> {
        let mut repeated = VecDeque::new();
        if repeated.try_reserve_exact(xe_repeat_len(items.len(), times)).is_err() {
            xe_raise("OverflowError", "out of memory while repeating a list");
        }
        for _ in 0..times {
            repeated.extend(items.iter().cloned());
        }
        repeated
    }
    let times = times.count("repeat count");
    xe_list_of(match &*items.borrow() {
        XeItems::Ints(items) => XeItems::Ints(repeat(items, times)),
        XeItems::Floats(items) => XeItems::Floats(repeat(items, times)),
        XeItems::Booleans(items) => XeItems::Booleans(repeat(items, times)),
        XeItems::Any(items) if items.len() == 1 => match &items[0] {
            XeValue::Number(XeNum::Int(n)) => XeItems::Ints(repeat(&VecDeque::from([*n]), times)),
            XeValue::Number(XeNum::Float(n)) => XeItems::Floats(repeat(&VecDeque::from([*n]), times)),
            XeValue::Boolean(b) => XeItems::Booleans(repeat(&VecDeque::from([*b]), times)),
            _ => XeItems::Any(repeat(items, times)),
        },
        XeItems::Any(items) => XeItems::Any(repeat(items, times)),
    })
}

fn xe_repeat_text(text: &str, times: XeNum) -> String {
    let times = times.count("repeat count");
    let mut repeated = String::new();
    if repeated.try_reserve_exact(xe_repeat_len(text.len(), times)).is_err() {
        xe_raise("OverflowError", "out of memory while repeating text");
    }
    for _ in 0..times {
        repeated.push_str(text);
    }
    repeated
}

#[inline(always)]
fn xe_mul(left: &XeValue, right: &XeValue) -> XeValue {
    match (left, right) {
        (XeValue::Number(a), XeValue::Number(b)) => XeValue::Number(*a * *b),
        _ => xe_repeat(left, right),
    }
}

#[inline(never)]
fn xe_repeat(left: &XeValue, right: &XeValue) -> XeValue {
    match (left, right) {
        (XeValue::Boolean(_), _) => xe_mul(&XeValue::Number(left.as_num()), right),
        (_, XeValue::Boolean(_)) => xe_mul(left, &XeValue::Number(right.as_num())),
        (XeValue::List(items), XeValue::Number(n)) | (XeValue::Number(n), XeValue::List(items)) => {
            xe_repeat_list(items, *n)
        }
        (XeValue::Text(text), XeValue::Number(n)) | (XeValue::Number(n), XeValue::Text(text)) => {
            XeValue::from(xe_repeat_text(text, *n))
        }
        _ => xe_operator_error("*", left, right),
    }
}

/// A binary arithmetic operator on dynamic values, used by `x[i] op= v` and `x.f op= v`.
fn xe_binary(op: &str, left: XeValue, right: XeValue) -> XeValue {
    if op == "+" {
        return xe_add(&left, &right);
    }
    if op == "*" {
        return xe_mul(&left, &right);
    }
    let (a, b) = match (&left, &right) {
        (XeValue::Number(a), XeValue::Number(b)) => (*a, *b),
        _ => xe_operator_error(op, &left, &right),
    };
    XeValue::Number(match op {
        "-" => a - b,
        "*" => a * b,
        "/" => xe_div(a, b),
        "//" => xe_floor_div(a, b),
        "%" => xe_mod(a, b),
        "**" => xe_pow(a, b),
        "&" => XeNum::Int(xe_num_bitand(a, b)),
        "|" => XeNum::Int(xe_num_bitor(a, b)),
        "^" => XeNum::Int(xe_num_bitxor(a, b)),
        "<<" => XeNum::Int(xe_num_shl(a, b)),
        ">>" => XeNum::Int(xe_num_shr(a, b)),
        _ => xe_operator_error(op, &left, &right),
    })
}

fn xe_num_eq(a: XeNum, b: XeNum) -> bool {
    a == b
}

thread_local! {
    /// Container pairs being compared, so self-containing values don't recurse forever.
    static XE_COMPARING: RefCell<Vec<(usize, usize)>> = const { RefCell::new(Vec::new()) };
}

/// Compares two containers with `body`, unless the same pair is already being compared
/// further up: then nothing so far tells them apart, so they count as equal.
fn xe_eq_once(left: usize, right: usize, body: impl FnOnce() -> bool) -> bool {
    xe_compare_once(left, right, true, body)
}

fn xe_compare_once<T>(left: usize, right: usize, same: T, body: impl FnOnce() -> T) -> T {
    if XE_COMPARING.with(|seen| seen.borrow().contains(&(left, right))) {
        return same;
    }
    XE_COMPARING.with(|seen| seen.borrow_mut().push((left, right)));
    let result = body();
    XE_COMPARING.with(|seen| seen.borrow_mut().pop());
    result
}

fn xe_eq(left: &XeValue, right: &XeValue) -> bool {
    match (left, right) {
        (XeValue::None, XeValue::None) => true,
        (XeValue::Number(a), XeValue::Number(b)) => xe_num_eq(*a, *b),
        (XeValue::Text(a), XeValue::Text(b)) => a == b,
        (XeValue::Boolean(a), XeValue::Boolean(b)) => a == b,
        (XeValue::List(a), XeValue::List(b)) => {
            if Rc::ptr_eq(a, b) {
                return true;
            }
            xe_eq_once(Rc::as_ptr(a) as usize, Rc::as_ptr(b) as usize, || {
                let (a, b) = (a.borrow(), b.borrow());
                if let (XeItems::Ints(a), XeItems::Ints(b)) = (&*a, &*b) {
                    return a == b;
                }
                a.len() == b.len() && a.iter().zip(b.iter()).all(|(x, y)| xe_eq(&x, &y))
            })
        }
        (XeValue::Set(a), XeValue::Set(b)) => {
            let (a, b) = (a.borrow(), b.borrow());
            a.len() == b.len() && a.iter().all(|(item, _)| b.get(item).is_some())
        }
        (XeValue::Map(a), XeValue::Map(b)) => {
            if Rc::ptr_eq(a, b) {
                return true;
            }
            xe_eq_once(Rc::as_ptr(a) as usize, Rc::as_ptr(b) as usize, || {
                let (a, b) = (a.borrow(), b.borrow());
                a.len() == b.len()
                    && a
                        .iter()
                        .all(|(key, value)| b.get(key).is_some_and(|other| xe_eq(value, other)))
            })
        }
        (XeValue::Struct(a), XeValue::Struct(b)) => {
            if Rc::ptr_eq(a, b) {
                return true;
            }
            xe_eq_once(Rc::as_ptr(a) as usize, Rc::as_ptr(b) as usize, || {
                let (a, b) = (a.borrow(), b.borrow());
                a.shape.id == b.shape.id
                    && a.values.len() == b.values.len()
                    && a.entries()
                        .all(|(name, value)| b.get(name).is_some_and(|other| xe_eq(value, other)))
            })
        }
        (XeValue::Function(a), XeValue::Function(b)) => Rc::ptr_eq(a, b),
        _ => false,
    }
}

fn xe_ordering(left: &XeValue, right: &XeValue, op: &str) -> Option<std::cmp::Ordering> {
    match (left, right) {
        (XeValue::Number(a), XeValue::Number(b)) => a.partial_cmp(b),
        (XeValue::Text(a), XeValue::Text(b)) => Some(a.cmp(b)),
        (XeValue::List(a), XeValue::List(b)) => {
            if Rc::ptr_eq(a, b) {
                return Some(std::cmp::Ordering::Equal);
            }
            let equal = Some(std::cmp::Ordering::Equal);
            xe_compare_once(Rc::as_ptr(a) as usize, Rc::as_ptr(b) as usize, equal, || {
                let (a, b) = (a.borrow(), b.borrow());
                for (x, y) in a.iter().zip(b.iter()) {
                    match xe_ordering(&x, &y, op)? {
                        std::cmp::Ordering::Equal => {}
                        order => return Some(order),
                    }
                }
                Some(a.len().cmp(&b.len()))
            })
        }
        _ => xe_operator_error(op, left, right),
    }
}

#[inline(always)]
fn xe_compare(left: &XeValue, right: &XeValue, op: &str) -> bool {
    match (left, right) {
        (XeValue::Number(a), XeValue::Number(b)) => match op {
            "<" => a < b,
            ">" => a > b,
            "<=" => a <= b,
            _ => a >= b,
        },
        _ => xe_compare_any(left, right, op),
    }
}

#[inline(never)]
fn xe_compare_any(left: &XeValue, right: &XeValue, op: &str) -> bool {
    use std::cmp::Ordering::*;
    match xe_ordering(left, right, op) {
        // NaN compares false with everything.
        None => false,
        Some(order) => match op {
            "<" => order == Less,
            ">" => order == Greater,
            "<=" => order != Greater,
            _ => order != Less,
        },
    }
}

#[inline]
fn xe_truthy(value: &XeValue) -> bool {
    match value {
        XeValue::None => false,
        XeValue::Number(n) => n.truthy(),
        XeValue::Text(s) => !s.is_empty(),
        XeValue::Boolean(b) => *b,
        XeValue::List(items) => !items.borrow().is_empty(),
        XeValue::Map(map) => map.borrow().len() > 0,
        XeValue::Set(set) => set.borrow().len() > 0,
        XeValue::Struct(_) | XeValue::Function(_) => true,
    }
}

fn xe_in_list(items: &[XeValue], container: &XeValue) -> bool {
    let key = match container {
        XeValue::Set(_) | XeValue::Map(_) => XeKey::of_items(items),
        _ => None,
    };
    match (key, container) {
        (Some(key), XeValue::Set(set)) => set.borrow().get(&key).is_some(),
        (Some(key), XeValue::Map(map)) => map.borrow().get(&key).is_some(),
        _ => xe_in(&xe_list(items.to_vec()), container),
    }
}

fn xe_index_list(object: &XeValue, items: &[XeValue]) -> XeValue {
    if let XeValue::Map(map) = object
        && let Some(key) = XeKey::of_items(items)
        && let Some(value) = map.borrow().get(&key)
    {
        return value.clone();
    }
    xe_index(object, &xe_list(items.to_vec()))
}

fn xe_set_index_list(object: &XeValue, items: &[XeValue], value: XeValue) {
    if let XeValue::Map(map) = object
        && let Some(key) = XeKey::of_items(items)
    {
        map.borrow_mut().insert(key, value);
        return;
    }
    xe_set_index(object, xe_list(items.to_vec()), value)
}

fn xe_get_list(target: &XeValue, items: &[XeValue], default: Option<&XeValue>) -> XeValue {
    if let XeValue::Map(map) = target
        && let Some(key) = XeKey::of_items(items)
    {
        let found = map.borrow().get(&key).cloned();
        return found.unwrap_or_else(|| default.cloned().unwrap_or(XeValue::None));
    }
    xe_builtin_get(target, &xe_list(items.to_vec()), default)
}

fn xe_add_list(set: &XeValue, items: &[XeValue]) -> bool {
    match (set, XeKey::of_items(items)) {
        (XeValue::Set(set), Some(key)) => set.borrow_mut().add(key),
        _ => xe_builtin_add(set, &xe_list(items.to_vec())),
    }
}

fn xe_in(item: &XeValue, container: &XeValue) -> bool {
    xe_builtin_contains(container, item)
}

// ---------------------------------------------------------------------------
// Indexing, slicing and fields
// ---------------------------------------------------------------------------

fn xe_whole_number(value: XeNum, what: &str) -> i64 {
    value.whole(what)
}

/// The position for index `index` (negative counts from the end) in a sequence of `len`.
fn xe_position(len: usize, index: XeNum, what: &str) -> usize {
    let raw = xe_whole_number(index, &format!("{} index", what));
    let position = if raw < 0 { raw + len as i64 } else { raw };
    if position < 0 || position >= len as i64 {
        xe_raise("IndexError", &format!(
            "{} index {} out of bounds (length {})",
            what, raw, len
        ));
    }
    position as usize
}

fn xe_index_number(index: &XeValue, what: &str) -> XeNum {
    match index {
        XeValue::Number(n) => *n,
        other => xe_raise("TypeError", &format!(
            "{} index must be a number, got {}",
            what,
            other.type_name()
        )),
    }
}

fn xe_index(object: &XeValue, index: &XeValue) -> XeValue {
    match object {
        XeValue::List(items) => {
            let items = items.borrow();
            let position = xe_position(items.len(), xe_index_number(index, "list"), "list");
            items.value(position)
        }
        XeValue::Text(text) => xe_text_index(text, index),
        XeValue::Map(map) => {
            let key = XeKey::from_value(index);
            map.borrow()
                .get(&key)
                .cloned()
                .unwrap_or_else(|| xe_raise("KeyError", &format!("key {} not found in map", key)))
        }
        XeValue::Struct(object) => {
            let field = index.to_string();
            let object = object.borrow();
            object.get(&field).cloned().unwrap_or_else(|| {
                xe_raise("AttributeError", &format!("struct '{}' has no field '{}'", object.shape.name, field))
            })
        }
        other => xe_raise("TypeError", &format!("cannot index into a {} value", other.type_name())),
    }
}

fn xe_text_index(text: &XeStr, index: &XeValue) -> XeValue {
    let position = xe_position(text.char_count(), xe_index_number(index, "text"), "text");
    XeValue::Text(text.char_at(position))
}

fn xe_text_slice(text: &XeStr, start: Option<XeNum>, end: Option<XeNum>) -> XeStr {
    let (start, end) = xe_slice_range(text.char_count(), start, end);
    text.slice(start, end)
}

fn xe_text_length(text: &XeStr) -> XeNum {
    XeNum::from(text.char_count())
}

#[inline]
fn xe_list_slot(len: usize, index: XeNum, kind: &str) -> usize {
    match index {
        XeNum::Int(i) if i >= 0 && (i as u64) < len as u64 => i as usize,
        other => xe_position(len, xe_index_number(&XeValue::Number(other), kind), kind),
    }
}

#[inline]
fn xe_index_num(object: &XeValue, index: XeNum) -> XeValue {
    match object {
        XeValue::List(items) => {
            let items = items.borrow();
            let position = xe_list_slot(items.len(), index, "list");
            items.value(position)
        }
        _ => xe_index(object, &XeValue::Number(index)),
    }
}

#[inline(always)]
fn xe_number(value: &XeValue) -> Option<XeNum> {
    match value {
        XeValue::Number(n) => Some(*n),
        _ => None,
    }
}

#[inline(always)]
fn xe_item_number(object: &XeValue, index: XeNum) -> Option<XeNum> {
    match object {
        XeValue::List(items) => {
            let items = items.borrow();
            let position = xe_list_slot(items.len(), index, "list");
            match &*items {
                XeItems::Ints(items) => Some(XeNum::Int(items[position])),
                XeItems::Floats(items) => Some(XeNum::Float(items[position])),
                XeItems::Booleans(_) => None,
                XeItems::Any(items) => xe_number(&items[position]),
            }
        }
        _ => xe_number(&xe_index(object, &XeValue::Number(index))),
    }
}

#[inline(always)]
fn xe_item_as_number(object: &XeValue, index: XeNum) -> XeNum {
    match xe_item_number(object, index) {
        Some(number) => number,
        None => xe_index_num(object, index).as_num(),
    }
}

#[inline(always)]
fn xe_peek_index<R>(object: &XeValue, index: XeNum, read: impl FnOnce(&XeValue) -> R) -> R {
    if let XeValue::List(items) = object {
        let items = items.borrow();
        let position = xe_list_slot(items.len(), index, "list");
        let number;
        let item = match &*items {
            XeItems::Any(items) => &items[position],
            XeItems::Ints(items) => {
                number = std::mem::ManuallyDrop::new(XeValue::Number(XeNum::Int(items[position])));
                &*number
            }
            XeItems::Floats(items) => {
                number = std::mem::ManuallyDrop::new(XeValue::Number(XeNum::Float(items[position])));
                &*number
            }
            XeItems::Booleans(items) => {
                number = std::mem::ManuallyDrop::new(XeValue::Boolean(items[position]));
                &*number
            }
        };
        return read(item);
    }
    read(&xe_index(object, &XeValue::Number(index)))
}

#[inline(always)]
fn xe_peek_field_at<R>(object: &XeValue, field: &'static str, position: usize, read: impl FnOnce(&XeValue) -> R) -> R {
    if let XeValue::Struct(shared) = object {
        let shared = shared.borrow();
        if let Some(value) = shared.at(field, position) {
            return read(value);
        }
    }
    read(&xe_get_field(object, field))
}

fn xe_peek_field<R>(object: &XeValue, field: &str, read: impl FnOnce(&XeValue) -> R) -> R {
    read(&xe_get_field(object, field))
}

#[inline(always)]
fn xe_set_index_num(object: &XeValue, index: XeNum, value: XeValue) {
    match object {
        XeValue::List(items) => {
            let mut items = items.borrow_mut();
            let position = xe_list_slot(items.len(), index, "list");
            items.set(position, value);
        }
        _ => xe_set_index(object, XeValue::Number(index), value),
    }
}

#[inline(always)]
fn xe_set_index_boolean(object: &XeValue, index: XeNum, value: bool) {
    if let XeValue::List(items) = object
        && let XeItems::Booleans(items) = &mut *items.borrow_mut()
    {
        let position = xe_list_slot(items.len(), index, "list");
        items[position] = value;
        return;
    }
    xe_set_index_num(object, index, XeValue::Boolean(value));
}

#[inline(always)]
fn xe_set_index_number(object: &XeValue, index: XeNum, value: XeNum) {
    match object {
        XeValue::List(items) => {
            let mut items = items.borrow_mut();
            let position = xe_list_slot(items.len(), index, "list");
            items.set_number(position, value);
        }
        _ => xe_set_index(object, XeValue::Number(index), XeValue::Number(value)),
    }
}

fn xe_set_index(object: &XeValue, index: XeValue, value: XeValue) {
    match object {
        XeValue::List(items) => {
            let mut items = items.borrow_mut();
            let position = xe_position(items.len(), xe_index_number(&index, "list"), "list");
            items.set(position, value);
        }
        XeValue::Map(map) => map.borrow_mut().insert(XeKey::from_value(&index), value),
        XeValue::Struct(_) => xe_set_field(object, &index.to_string(), value),
        XeValue::Text(_) => {
            xe_raise("TypeError", "text cannot be changed in place; build a new text instead")
        }
        other => xe_raise("TypeError", &format!(
            "cannot assign to an element of a {} value",
            other.type_name()
        )),
    }
}

#[inline]
fn xe_get_field_at(object: &XeValue, field: &'static str, position: usize) -> XeValue {
    if let XeValue::Struct(object) = object
        && let Some(value) = object.borrow().at(field, position)
    {
        return value.clone();
    }
    xe_get_field(object, field)
}

#[inline(always)]
fn xe_store_number(slot: &mut XeValue, value: XeNum) {
    match slot {
        XeValue::Number(old) => *old = value,
        _ => *slot = XeValue::Number(value),
    }
}

#[inline(always)]
fn xe_set_field_number_at(object: &XeValue, field: &'static str, position: usize, value: XeNum) {
    if let XeValue::Struct(object) = object {
        let mut object = object.borrow_mut();
        if !object.shape.is_enum
            && object.at(field, position).is_some()
        {
            let mut value = value;
            if let Some(check) = object.shape.check {
                let mut checked = XeValue::Number(value);
                check(position, &mut checked);
                value = checked.as_num();
            }
            if let Some(slot) = object.values.get_mut(position) {
                xe_store_number(slot, value);
            }
            return;
        }
    }
    xe_set_field(object, field, XeValue::Number(value))
}

#[inline(always)]
fn xe_set_field_at(object: &XeValue, field: &'static str, position: usize, mut value: XeValue) {
    if let XeValue::Struct(target) = object {
        let mut object = target.borrow_mut();
        if !object.shape.is_enum
            && object.at(field, position).is_some()
        {
            if let Some(check) = object.shape.check {
                drop(object);
                check(position, &mut value);
                object = target.borrow_mut();
            }
            if let Some(slot) = object.values.get_mut(position) {
                *slot = value;
            }
            return;
        }
    }
    xe_set_field(object, field, value)
}

fn xe_get_field(object: &XeValue, field: &str) -> XeValue {
    match object {
        XeValue::Struct(object) => {
            let object = object.borrow();
            object.get(field).cloned().unwrap_or_else(|| {
                if object.shape.is_enum {
                    xe_raise("AttributeError", &format!("{} has no field '{}'", object.shape.name, field))
                }
                xe_raise("AttributeError", &format!("struct '{}' has no field '{}'", object.shape.name, field))
            })
        }
        XeValue::Map(map) => map
            .borrow()
            .get(&XeKey::Text(XeStr::from(field)))
            .cloned()
            .unwrap_or_else(|| xe_raise("KeyError", &format!("map has no key \"{}\"", field))),
        other => xe_raise("AttributeError", &format!(
            "cannot access field '{}' on a {} value",
            field,
            other.type_name()
        )),
    }
}

fn xe_set_field(object: &XeValue, field: &str, mut value: XeValue) {
    match object {
        XeValue::Struct(object) if object.borrow().shape.is_enum => {
            xe_raise("TypeError", &format!(
                "cannot set field '{}' of {}: enum values cannot be changed",
                field,
                object.borrow().shape.name
            ))
        }
        XeValue::Struct(object) => {
            let shape = object.borrow().shape;
            let name = shape.name;
            if let Some(check) = shape.check {
                let position = object.borrow().position(field);
                if let Some(position) = position {
                    check(position, &mut value);
                }
            }
            match object.borrow_mut().get_mut(field) {
                Some(slot) => *slot = value,
                None => xe_raise("AttributeError", &format!("struct '{}' has no field '{}'", name, field)),
            }
        }
        XeValue::Map(map) => map.borrow_mut().insert(XeKey::Text(XeStr::from(field)), value),
        other => xe_raise("AttributeError", &format!(
            "cannot set field '{}' on a {} value",
            field,
            other.type_name()
        )),
    }
}

/// Python-style slice bounds: negative values count from the end and are clamped.
fn xe_slice_range(len: usize, start: Option<XeNum>, end: Option<XeNum>) -> (usize, usize) {
    let clamp = |bound: XeNum, what: &str| {
        let raw = xe_whole_number(bound, what);
        let position = if raw < 0 { raw + len as i64 } else { raw };
        position.clamp(0, len as i64) as usize
    };
    let start = start.map_or(0, |s| clamp(s, "slice start"));
    let end = end.map_or(len, |e| clamp(e, "slice end"));
    (start, end.max(start))
}

fn xe_slice_positions(len: usize, start: Option<XeNum>, end: Option<XeNum>, step: Option<XeNum>) -> Vec<usize> {
    let step = step.map_or(1, |step| xe_whole_number(step, "slice step"));
    if step == 0 {
        xe_raise("ValueError", "slice step cannot be zero");
    }
    let len = len as i64;
    let (low, high) = if step > 0 { (0, len) } else { (-1, len - 1) };
    let bound = |value: Option<XeNum>, default: i64, what: &str| match value {
        None => default,
        Some(value) => {
            let raw = xe_whole_number(value, what);
            let position = if raw < 0 { raw + len } else { raw };
            position.clamp(low, high)
        }
    };
    let (first, last) = if step > 0 { (0, len) } else { (len - 1, -1) };
    let start = bound(start, first, "slice start");
    let end = bound(end, last, "slice end");
    let mut positions = Vec::new();
    let mut position = start;
    while (step > 0 && position < end) || (step < 0 && position > end) {
        positions.push(position as usize);
        position = match position.checked_add(step) {
            Some(next) => next,
            None => break,
        };
    }
    positions
}

fn xe_slice_step(object: &XeValue, start: Option<XeNum>, end: Option<XeNum>, step: Option<XeNum>) -> XeValue {
    match object {
        XeValue::List(items) => {
            let items = items.borrow();
            let positions = xe_slice_positions(items.len(), start, end, step);
            xe_list(positions.into_iter().map(|position| items.value(position)).collect())
        }
        XeValue::Text(text) => {
            let positions = xe_slice_positions(text.char_count(), start, end, step);
            let mut result = String::new();
            for position in positions {
                result.push_str(text.char_at(position).as_str());
            }
            XeValue::from(result)
        }
        other => xe_raise("TypeError", &format!("cannot slice a {} value", other.type_name())),
    }
}

fn xe_slice(object: &XeValue, start: Option<XeNum>, end: Option<XeNum>) -> XeValue {
    match object {
        XeValue::List(items) => {
            let items = items.borrow();
            let (start, end) = xe_slice_range(items.len(), start, end);
            xe_list_of(items.slice(start, end))
        }
        XeValue::Text(text) => XeValue::Text(xe_text_slice(text, start, end)),
        other => xe_raise("TypeError", &format!("cannot slice a {} value", other.type_name())),
    }
}

fn xe_is_whole(value: &XeValue) -> bool {
    matches!(value, XeValue::Number(number) if number.as_whole().is_some())
}

fn xe_as_integer(value: XeValue) -> XeValue {
    match value {
        XeValue::Number(number) => XeValue::Number(number.as_whole().map_or(number, XeNum::Int)),
        value => value,
    }
}

#[cold]
#[inline(never)]
fn xe_wrong_type(what: &str, wanted: &str, value: &XeValue) -> ! {
    let got = match value {
        XeValue::Number(number) if wanted != "text" => number.to_string(),
        XeValue::Struct(object) => object.borrow().shape.name.to_string(),
        other if wanted.contains(&format!("{}[", other.type_name())) => {
            format!("a {} with other items", other.type_name())
        }
        other => other.type_name().to_string(),
    };
    xe_raise("TypeError", &format!("{what} must be {wanted}, got {got}"))
}

type XeMisfit = Option<(String, usize, XeValue)>;

fn xe_list_misfit(value: &XeValue, fits: impl Fn(&XeValue) -> bool) -> XeMisfit {
    let XeValue::List(items) = value else {
        return None;
    };
    let items = items.borrow();
    let same = match &*items {
        XeItems::Ints(_) => fits(&XeValue::Number(XeNum::Int(0))),
        XeItems::Floats(_) => fits(&XeValue::Number(XeNum::Float(0.5))),
        XeItems::Booleans(_) => fits(&XeValue::Boolean(true)),
        XeItems::Any(_) => false,
    };
    if same {
        return None;
    }
    let position = items.iter().position(|item| !fits(&item))?;
    Some((format!("the item at index {position}"), 0, items.value(position)))
}

fn xe_set_misfit(value: &XeValue, fits: impl Fn(&XeValue) -> bool) -> XeMisfit {
    let XeValue::Set(items) = value else {
        return None;
    };
    let items = items.borrow();
    let wrong = items.iter().map(|(key, _)| key.to_value()).find(|item| !fits(item))?;
    Some(("an item".to_string(), 0, wrong))
}

fn xe_map_misfit(
    value: &XeValue,
    key_fits: impl Fn(&XeValue) -> bool,
    value_fits: impl Fn(&XeValue) -> bool,
) -> XeMisfit {
    let XeValue::Map(entries) = value else {
        return None;
    };
    for (key, value) in entries.borrow().iter() {
        let key = key.to_value();
        if !key_fits(&key) {
            return Some(("a key".to_string(), 0, key));
        }
        if !value_fits(value) {
            return Some((format!("the value for the key {}", XeItem(&key)), 1, value.clone()));
        }
    }
    None
}

#[cold]
#[inline(never)]
fn xe_wrong_item(what: &str, wanted: &[&str], part: String, which: usize, value: &XeValue) -> ! {
    xe_wrong_type(&format!("{part} of {what}"), wanted[which], value)
}

#[inline]
fn xe_typed_whole(value: XeNum, what: &str) -> i64 {
    match value.as_whole() {
        Some(whole) => whole,
        None => xe_wrong_type(what, "int", &XeValue::Number(value)),
    }
}

#[inline(always)]
fn xe_typed_int(value: &XeValue, what: &str) -> i64 {
    match value {
        XeValue::Number(XeNum::Int(whole)) => *whole,
        other => xe_typed_other_int(other, what),
    }
}

#[inline(never)]
fn xe_typed_other_int(value: &XeValue, what: &str) -> i64 {
    match value {
        XeValue::Number(number) => xe_typed_whole(*number, what),
        other => xe_wrong_type(what, "int", other),
    }
}

#[inline(always)]
fn xe_loop_int(value: XeValue, what: &str) -> i64 {
    match value {
        XeValue::Number(XeNum::Int(whole)) => whole,
        other => xe_typed_other_int(&other, what),
    }
}

#[inline(always)]
fn xe_item_int(object: &XeValue, index: XeNum, what: &str) -> i64 {
    match xe_item_number(object, index) {
        Some(XeNum::Int(whole)) => whole,
        _ => xe_typed_other_int(&xe_index_num(object, index), what),
    }
}

#[inline(always)]
fn xe_item_typed_number(object: &XeValue, index: XeNum, what: &str, wanted: &str) -> XeNum {
    match xe_item_number(object, index) {
        Some(number) => number,
        None => xe_wrong_type(what, wanted, &xe_index_num(object, index)),
    }
}

#[inline]
fn xe_typed_number(value: &XeValue, what: &str, wanted: &str) -> XeNum {
    match value {
        XeValue::Number(number) => *number,
        other => xe_wrong_type(what, wanted, other),
    }
}

#[inline]
fn xe_typed_text(value: &XeValue, what: &str) -> XeStr {
    match value {
        XeValue::Text(text) => text.clone(),
        other => xe_wrong_type(what, "text", other),
    }
}

#[inline]
fn xe_typed_boolean(value: &XeValue, what: &str) -> bool {
    match value {
        XeValue::Boolean(boolean) => *boolean,
        other => xe_wrong_type(what, "boolean", other),
    }
}

fn xe_match_struct(value: &XeValue, id: &str) -> bool {
    match value {
        XeValue::Struct(object) => object.borrow().shape.id == id,
        _ => false,
    }
}

fn xe_match_field(value: &XeValue, index: usize) -> XeValue {
    match value {
        XeValue::Struct(object) => object
            .borrow()
            .values
            .get(index)
            .cloned()
            .unwrap_or(XeValue::None),
        _ => XeValue::None,
    }
}

fn xe_match_list(value: &XeValue, count: usize, has_rest: bool) -> bool {
    match value {
        XeValue::List(items) => {
            let len = items.borrow().len();
            if has_rest { len >= count } else { len == count }
        }
        _ => false,
    }
}

fn xe_match_item(value: &XeValue, index: usize, from_end: bool) -> XeValue {
    let items = value.list("match");
    let items = items.borrow();
    let position = if from_end { items.len() - index } else { index };
    items.value(position)
}

fn xe_match_rest(value: &XeValue, start: usize, end_count: usize) -> XeValue {
    let items = value.list("match");
    let items = items.borrow();
    xe_list_of(items.slice(start, items.len() - end_count))
}

// ---------------------------------------------------------------------------
// Loops
// ---------------------------------------------------------------------------

/// Values a `for` loop visits: list items, text characters, map keys or struct field names.
fn xe_iter(value: &XeValue) -> Vec<XeValue> {
    match value {
        XeValue::List(items) => items.borrow().to_vec(),
        XeValue::Text(s) => s.chars().map(|c| XeValue::from(c.to_string())).collect(),
        XeValue::Map(map) => map.borrow().iter().map(|(k, _)| k.to_value()).collect(),
        XeValue::Set(set) => set.borrow().iter().map(|(k, _)| k.to_value()).collect(),
        XeValue::Struct(object) => object
            .borrow()
            .shape
            .fields
            .iter()
            .map(|name| XeValue::from(*name))
            .collect(),
        other => xe_raise("TypeError", &format!("cannot loop over a {} value", other.type_name())),
    }
}

enum XeLoop {
    List { items: Rc<RefCell<XeItems>>, next: usize },
    Text { text: XeStr, offset: usize },
    Snapshot(std::vec::IntoIter<XeValue>),
}

impl Iterator for XeLoop {
    type Item = XeValue;

    #[inline]
    fn next(&mut self) -> Option<XeValue> {
        match self {
            XeLoop::List { items, next } => {
                let items = items.borrow();
                let position = *next;
                *next += 1;
                (position < items.len()).then(|| items.value(position))
            }
            XeLoop::Text { text, offset } => {
                let c = text.as_str()[*offset..].chars().next()?;
                *offset += c.len_utf8();
                Some(XeValue::from(c.to_string()))
            }
            XeLoop::Snapshot(items) => items.next(),
        }
    }
}

fn xe_loop(value: &XeValue) -> XeLoop {
    match value {
        XeValue::List(items) => XeLoop::List { items: items.clone(), next: 0 },
        XeValue::Text(text) => XeLoop::Text { text: text.clone(), offset: 0 },
        other => XeLoop::Snapshot(xe_iter(other).into_iter()),
    }
}

enum XeRange {
    Int { next: i64, stop: i64, step: i64, done: bool },
    Float { next: f64, stop: f64, step: f64 },
}

impl Iterator for XeRange {
    type Item = XeNum;

    #[inline]
    fn next(&mut self) -> Option<XeNum> {
        match self {
            XeRange::Int { next, stop, step, done } => {
                let more = if *step > 0 { *next < *stop } else { *next > *stop };
                if *done || !more {
                    return None;
                }
                let value = *next;
                match next.checked_add(*step) {
                    Some(n) => *next = n,
                    None => *done = true,
                }
                Some(XeNum::Int(value))
            }
            XeRange::Float { next, stop, step } => {
                let more = if *step > 0.0 { *next < *stop } else { *next > *stop };
                if !more {
                    return None;
                }
                let value = *next;
                *next += *step;
                Some(XeNum::Float(value))
            }
        }
    }
}

fn xe_range(start: XeNum, stop: XeNum, step: XeNum) -> XeRange {
    if step.is_zero() {
        xe_raise("ValueError", "range() step cannot be zero");
    }
    if let (XeNum::Int(start), XeNum::Int(stop), XeNum::Int(step)) = (start, stop, step) {
        return XeRange::Int { next: start, stop, step, done: false };
    }
    let (start, stop, step) = (start.f(), stop.f(), step.f());
    if !start.is_finite() || !stop.is_finite() || !step.is_finite() {
        xe_raise("ValueError", "range() arguments must be finite numbers");
    }
    XeRange::Float { next: start, stop, step }
}

fn xe_repeat_count(count: XeNum) -> u64 {
    match count.as_whole() {
        Some(n) if n >= 0 => n as u64,
        _ => xe_raise("ValueError", &format!(
            "repeat count must be a non-negative whole number, got {}",
            count
        )),
    }
}

// ---------------------------------------------------------------------------
// Built-in functions
// ---------------------------------------------------------------------------

fn xe_builtin_print(args: Vec<XeValue>) {
    let line = args.iter().map(|a| a.to_string()).collect::<Vec<_>>().join(" ");
    let mut out = io::stdout().lock();
    let _ = writeln!(out, "{}", line);
}

fn xe_builtin_input(prompt: &str) -> String {
    print!("{}", prompt);
    let _ = io::stdout().flush();
    let mut input = String::new();
    let _ = io::stdin().lock().read_line(&mut input);
    input.truncate(input.trim_end_matches(['\n', '\r']).len());
    input
}

fn xe_builtin_length(value: &XeValue) -> XeNum {
    match value {
        XeValue::Text(s) => XeNum::from(s.char_count()),
        XeValue::List(items) => XeNum::from(items.borrow().len()),
        XeValue::Map(map) => XeNum::from(map.borrow().len()),
        XeValue::Set(set) => XeNum::from(set.borrow().len()),
        XeValue::Struct(object) => XeNum::from(object.borrow().values.len()),
        other => xe_raise("TypeError", &format!(
            "length() expected text, list, map, or struct, got {}",
            other.type_name()
        )),
    }
}

fn xe_builtin_type(value: &XeValue) -> String {
    value.type_name().to_string()
}

fn xe_builtin_convert(value: &XeValue, target: &str) -> XeValue {
    match target {
        "number" => match value {
            XeValue::Number(n) => XeValue::Number(*n),
            XeValue::Text(s) => match (s.trim().parse::<i64>(), s.trim().parse::<f64>()) {
                (Ok(i), _) => XeValue::from(i),
                (_, Ok(f)) => XeValue::from(f),
                _ => xe_raise("ValueError", &format!("cannot convert text '{}' to number", s)),
            },
            XeValue::Boolean(b) => XeValue::from(*b as i64),
            other => xe_raise("TypeError", &format!("cannot convert {} to number", other.type_name())),
        },
        "text" => XeValue::from(value.to_string()),
        "boolean" => XeValue::Boolean(xe_truthy(value)),
        _ => xe_raise("ValueError", &format!("unsupported convert() target '{}'", target)),
    }
}

fn xe_builtin_append(list: &XeValue, item: XeValue) -> XeValue {
    list.list("append()").borrow_mut().push_back(item);
    list.clone()
}

fn xe_builtin_pop(list: &XeValue, index: Option<XeNum>) -> XeValue {
    let items = list.list("pop()");
    let mut items = items.borrow_mut();
    if items.is_empty() {
        xe_raise("IndexError", "pop() called on an empty list");
    }
    let position = match index {
        Some(index) => xe_position(items.len(), index, "list"),
        None => return items.pop_back().unwrap_or(XeValue::None),
    };
    items.remove(position).unwrap_or(XeValue::None)
}

fn xe_builtin_insert(list: &XeValue, index: XeNum, item: XeValue) {
    let items = list.list("insert()");
    let mut items = items.borrow_mut();
    let len = items.len() as i64;
    let raw = xe_whole_number(index, "insert() index");
    let position = if raw < 0 { raw + len } else { raw }.clamp(0, len) as usize;
    items.insert(position, item);
}

fn xe_builtin_remove(target: &XeValue, key: &XeValue) -> XeValue {
    match target {
        XeValue::Map(map) => {
            let key = XeKey::from_value(key);
            map.borrow_mut()
                .remove(&key)
                .unwrap_or_else(|| xe_raise("KeyError", &format!("key {} not found in map", key)))
        }
        XeValue::Set(set) => {
            let item = XeKey::from_value(key);
            if set.borrow_mut().remove(&item).is_none() {
                xe_raise("KeyError", &format!("remove(): {} is not in the set", item));
            }
            key.clone()
        }
        XeValue::List(items) => {
            let mut items = items.borrow_mut();
            match items.find(key) {
                Some(position) => items.remove(position).unwrap_or(XeValue::None),
                None => xe_raise("ValueError", &format!("remove(): {} is not in the list", key)),
            }
        }
        other => xe_raise("TypeError", &format!("remove() expected a map, set or list, got {}", other.type_name())),
    }
}

fn xe_builtin_keys(value: &XeValue) -> XeValue {
    match value {
        XeValue::Map(_) | XeValue::Struct(_) => xe_list(xe_iter(value)),
        other => xe_raise("TypeError", &format!("keys() expected a map or struct, got {}", other.type_name())),
    }
}

fn xe_builtin_values(value: &XeValue) -> XeValue {
    match value {
        XeValue::Map(map) => xe_list(map.borrow().iter().map(|(_, v)| v.clone()).collect()),
        XeValue::Struct(object) => {
            xe_list(object.borrow().values.iter().cloned().collect())
        }
        other => xe_raise("TypeError", &format!("values() expected a map or struct, got {}", other.type_name())),
    }
}

fn xe_builtin_has_key(target: &XeValue, key: &XeValue) -> bool {
    match (target, key) {
        (XeValue::Map(map), _) => {
            XeKey::try_from_value(key).is_ok_and(|key| map.borrow().get(&key).is_some())
        }
        (XeValue::Struct(object), XeValue::Text(field)) => object.borrow().get(field).is_some(),
        _ => false,
    }
}

fn xe_builtin_contains(container: &XeValue, item: &XeValue) -> bool {
    match container {
        XeValue::List(items) => items.borrow().find(item).is_some(),
        XeValue::Text(s) => s.contains(&item.to_string()),
        XeValue::Map(_) | XeValue::Struct(_) => xe_builtin_has_key(container, item),
        XeValue::Set(set) => XeKey::try_from_value(item).is_ok_and(|item| set.borrow().get(&item).is_some()),
        other => xe_raise("TypeError", &format!(
            "contains() expected a list, text, map, set or struct, got {}",
            other.type_name()
        )),
    }
}

fn xe_builtin_split(text: &str, separator: Option<&str>) -> XeValue {
    let parts: Vec<XeValue> = match separator {
        None => text.split_whitespace().map(XeValue::from).collect(),
        Some("") => xe_raise("ValueError", "split() separator cannot be empty"),
        Some(separator) => text.split(separator).map(XeValue::from).collect(),
    };
    xe_list(parts)
}

fn xe_builtin_join(list: &XeValue, separator: &str) -> String {
    list.list("join()")
        .borrow()
        .iter()
        .map(|item| item.to_string())
        .collect::<Vec<_>>()
        .join(separator)
}

fn xe_builtin_range(start: XeNum, stop: XeNum, step: XeNum) -> XeValue {
    xe_list(xe_range(start, stop, step).map(XeValue::Number).collect())
}

fn xe_builtin_upper(text: &str) -> String {
    text.to_uppercase()
}

fn xe_builtin_lower(text: &str) -> String {
    text.to_lowercase()
}

fn xe_builtin_trim(text: &str) -> String {
    text.trim().to_string()
}

fn xe_builtin_replace(text: &str, old: &str, new: &str) -> String {
    if old.is_empty() {
        xe_raise("ValueError", "replace() cannot replace empty text");
    }
    text.replace(old, new)
}

fn xe_builtin_starts_with(text: &str, prefix: &str) -> bool {
    text.starts_with(prefix)
}

fn xe_builtin_ends_with(text: &str, suffix: &str) -> bool {
    text.ends_with(suffix)
}

/// The character position of the first occurrence of `needle`, or -1.
fn xe_builtin_find(text: &str, needle: &str) -> XeNum {
    match text.find(needle) {
        Some(byte_index) => XeNum::from(text[..byte_index].chars().count()),
        None => XeNum::Int(-1),
    }
}

fn xe_builtin_abs(n: XeNum) -> XeNum {
    match n {
        XeNum::Int(i) => XeNum::Int(i.checked_abs().unwrap_or_else(|| {
            xe_raise("OverflowError", &format!("integer overflow: abs({}) does not fit in 64 bits", i))
        })),
        XeNum::Float(f) => XeNum::Float(f.abs()),
        XeNum::Frac(n, d) => XeNum::Frac(
            n.checked_abs().unwrap_or_else(|| {
                xe_raise("OverflowError", &format!("integer overflow: abs({n}/{d}) does not fit in 64 bits"))
            }),
            d,
        ),
    }
}

/// A float that became whole, as an integer when it fits.
fn xe_whole_float(f: f64) -> XeNum {
    match XeNum::Float(f).as_whole() {
        Some(i) => XeNum::Int(i),
        None => XeNum::Float(f),
    }
}

fn xe_builtin_floor(n: XeNum) -> XeNum {
    match n {
        XeNum::Int(_) => n,
        XeNum::Float(f) => xe_whole_float(f.floor()),
        XeNum::Frac(a, b) => XeNum::Int(xe_floor_div_i128(a as i128, b as i128) as i64),
    }
}

fn xe_builtin_ceil(n: XeNum) -> XeNum {
    match n {
        XeNum::Int(_) => n,
        XeNum::Float(f) => xe_whole_float(f.ceil()),
        XeNum::Frac(a, b) => XeNum::Int(-xe_floor_div_i128(-(a as i128), b as i128) as i64),
    }
}

fn xe_builtin_sqrt(n: XeNum) -> XeNum {
    if n.f() < 0.0 {
        xe_raise("ValueError", &format!("sqrt() of a negative number ({})", n));
    }
    XeNum::Float(n.f().sqrt())
}

fn xe_round_half_away(n: i128, d: i128) -> i128 {
    let rounded = (2 * n.abs() + d) / (2 * d);
    if n < 0 { -rounded } else { rounded }
}

/// Rounds half away from zero, optionally to a number of decimal places.
fn xe_builtin_round(n: XeNum, digits: Option<XeNum>) -> XeNum {
    match (n, digits) {
        (XeNum::Int(_), None) => n,
        (XeNum::Float(f), None) => xe_whole_float(f.round()),
        (XeNum::Frac(a, b), None) => xe_frac(xe_round_half_away(a as i128, b as i128), 1, "round()"),
        (_, Some(digits)) => {
            let digits = xe_whole_number(digits, "round() digits");
            if let (XeNum::Int(_), true) = (n, digits >= 0) {
                return n;
            }
            if let (XeNum::Frac(a, b), -18..=18) = (n, digits) {
                let scale = 10i128.pow(digits.unsigned_abs() as u32);
                return if digits >= 0 {
                    xe_frac(xe_round_half_away(a as i128 * scale, b as i128), scale, "round()")
                } else {
                    xe_frac(xe_round_half_away(a as i128, b as i128 * scale) * scale, 1, "round()")
                };
            }
            let factor = 10f64.powi(digits.clamp(-400, 400) as i32);
            XeNum::Float((n.f() * factor).round() / factor)
        }
    }
}

/// Arguments for min() and max(): several values, or a single list.
fn xe_extremum_items(args: Vec<XeValue>, name: &str) -> Vec<XeValue> {
    let items = match args.as_slice() {
        [single @ (XeValue::List(_) | XeValue::Text(_) | XeValue::Set(_) | XeValue::Map(_))] => xe_iter(single),
        _ => args,
    };
    if items.is_empty() {
        xe_raise("ValueError", &format!("{}() of an empty list", name));
    }
    items
}

fn xe_builtin_min(args: Vec<XeValue>) -> XeValue {
    let items = xe_extremum_items(args, "min");
    let mut best = items[0].clone();
    for item in &items[1..] {
        if xe_compare(item, &best, "<") {
            best = item.clone();
        }
    }
    best
}

fn xe_builtin_max(args: Vec<XeValue>) -> XeValue {
    let items = xe_extremum_items(args, "max");
    let mut best = items[0].clone();
    for item in &items[1..] {
        if xe_compare(item, &best, ">") {
            best = item.clone();
        }
    }
    best
}

fn xe_extremum_by(args: Vec<XeValue>, key: &XeValue, name: &str, op: &str) -> XeValue {
    let items = xe_extremum_items(args, name);
    let mut best = items[0].clone();
    let mut best_key = xe_call(key, vec![best.clone()]);
    for item in &items[1..] {
        let item_key = xe_call(key, vec![item.clone()]);
        if xe_compare(&item_key, &best_key, op) {
            best = item.clone();
            best_key = item_key;
        }
    }
    best
}

fn xe_builtin_min_by(args: Vec<XeValue>, key: &XeValue) -> XeValue {
    xe_extremum_by(args, key, "min", "<")
}

fn xe_builtin_max_by(args: Vec<XeValue>, key: &XeValue) -> XeValue {
    xe_extremum_by(args, key, "max", ">")
}

fn xe_builtin_get(target: &XeValue, key: &XeValue, default: Option<&XeValue>) -> XeValue {
    match target {
        XeValue::Map(map) => map
            .borrow()
            .get(&XeKey::from_value(key))
            .cloned()
            .unwrap_or_else(|| default.cloned().unwrap_or(XeValue::None)),
        other => xe_raise("TypeError", &format!("get() expected a map, got {}", other.type_name())),
    }
}

fn xe_builtin_setdefault(target: &XeValue, key: &XeValue, default: &XeValue) -> XeValue {
    match target {
        XeValue::Map(map) => {
            let key = XeKey::from_value(key);
            if let Some(value) = map.borrow().get(&key) {
                return value.clone();
            }
            map.borrow_mut().insert(key, default.clone());
            default.clone()
        }
        other => xe_raise("TypeError", &format!("setdefault() expected a map, got {}", other.type_name())),
    }
}

fn xe_builtin_any(items: &XeValue) -> bool {
    match items {
        XeValue::List(items) => items.borrow().iter().any(|item| xe_truthy(&item)),
        other => xe_iter(other).iter().any(xe_truthy),
    }
}

fn xe_builtin_all(items: &XeValue) -> bool {
    match items {
        XeValue::List(items) => items.borrow().iter().all(|item| xe_truthy(&item)),
        other => xe_iter(other).iter().all(xe_truthy),
    }
}

fn xe_int_args(args: Vec<XeValue>, name: &str) -> Vec<i64> {
    let items = match args.as_slice() {
        [XeValue::List(items)] => items.borrow().to_vec(),
        _ => args,
    };
    items
        .iter()
        .map(|item| match item {
            XeValue::Number(n) => n.whole(&format!("{name}() argument")),
            other => xe_raise("TypeError", &format!("{name}() expected numbers, got {}", other.type_name())),
        })
        .collect()
}

fn xe_gcd(a: u64, b: u64) -> u64 {
    let (mut a, mut b) = (a, b);
    while b != 0 {
        (a, b) = (b, a % b);
    }
    a
}

fn xe_builtin_gcd(args: Vec<XeValue>) -> XeNum {
    let ints = xe_int_args(args, "gcd");
    let result = ints.iter().fold(0, |g, n| xe_gcd(g, n.unsigned_abs()));
    XeNum::Int(i64::try_from(result).unwrap_or_else(|_| {
        xe_raise("OverflowError", &format!("gcd() result {result} is too large for a 64-bit integer"))
    }))
}

fn xe_builtin_lcm(args: Vec<XeValue>) -> XeNum {
    let ints = xe_int_args(args, "lcm");
    let mut result: i64 = 1;
    for n in ints {
        if n == 0 {
            return XeNum::Int(0);
        }
        let g = xe_gcd(result.unsigned_abs(), n.unsigned_abs());
        result = i64::try_from(n.unsigned_abs() / g)
            .ok()
            .and_then(|step| result.checked_mul(step))
            .unwrap_or_else(|| xe_raise("OverflowError", "lcm() result is too large for a 64-bit integer"));
    }
    XeNum::Int(result)
}

fn xe_builtin_sum(items: &XeValue) -> XeNum {
    let add = |total: XeNum, item: &XeValue| match item {
        XeValue::Number(n) => total + *n,
        XeValue::Boolean(b) => total + XeNum::Int(*b as i64),
        other => xe_raise("TypeError", &format!("sum() expected numbers, got {}", other.type_name())),
    };
    match items {
        XeValue::List(list) => match &*list.borrow() {
            XeItems::Ints(items) => XeNum::Int(items.iter().fold(0, |total, n| xe_int_add(total, *n))),
            items => items.iter().fold(XeNum::Int(0), |total, item| add(total, &item)),
        },
        XeValue::Set(_) => xe_iter(items).iter().fold(XeNum::Int(0), add),
        other => xe_raise("TypeError", &format!("sum() expected a list or a set, got {}", other.type_name())),
    }
}

/// Sorts a list in place and returns it; the items must be all numbers, all text or all lists.
fn xe_builtin_sort(list: &XeValue) -> XeValue {
    let items = list.list("sort()");
    match &mut *items.borrow_mut() {
        XeItems::Ints(items) => {
            items.make_contiguous().sort_unstable();
            return list.clone();
        }
        XeItems::Floats(items) => {
            items.make_contiguous().sort_by(|a, b| XeNum::Float(*a).total_cmp(XeNum::Float(*b)));
            return list.clone();
        }
        XeItems::Booleans(_) | XeItems::Any(_) => {}
    }
    let mut sorted = items.borrow().to_vec();
    let mut failed = None;
    sorted.sort_by(|a, b| xe_sort_cmp(a, b, &mut failed));
    xe_sort_check(failed);
    *items.borrow_mut() = XeItems::from_vec(sorted);
    list.clone()
}

/// Sorts a list in place by the value `key` returns for each item, and returns it.
fn xe_builtin_sort_by(list: &XeValue, key: &XeValue) -> XeValue {
    let items = list.list("sort()");
    let snapshot = items.borrow().to_vec();
    let mut keyed: Vec<(XeValue, XeValue)> = snapshot
        .into_iter()
        .map(|item| (xe_call(key, vec![item.clone()]), item))
        .collect();
    let mut failed = None;
    keyed.sort_by(|a, b| xe_sort_cmp(&a.0, &b.0, &mut failed));
    xe_sort_check(failed);
    *items.borrow_mut() = XeItems::from_vec(keyed.into_iter().map(|(_, item)| item).collect());
    list.clone()
}

fn xe_builtin_list(items: Option<&XeValue>) -> XeValue {
    match items {
        None => xe_list(Vec::new()),
        Some(items) => xe_list(xe_iter(items)),
    }
}

fn xe_builtin_index_of(container: &XeValue, item: &XeValue) -> XeNum {
    match container {
        XeValue::List(items) => match items.borrow().find(item) {
            Some(index) => XeNum::from(index),
            None => XeNum::Int(-1),
        },
        XeValue::Text(text) => match item {
            XeValue::Text(needle) => xe_builtin_find(text, needle),
            other => xe_raise("TypeError", &format!("index_of() on text expected text to look for, got {}", other.type_name())),
        },
        other => xe_raise("TypeError", &format!("index_of() expected a list or text, got {}", other.type_name())),
    }
}

fn xe_builtin_sorted(items: &XeValue) -> XeValue {
    xe_builtin_sort(&xe_list(xe_iter(items)))
}

fn xe_builtin_sorted_by(items: &XeValue, key: &XeValue) -> XeValue {
    xe_builtin_sort_by(&xe_list(xe_iter(items)), key)
}

fn xe_heap_less(a: &XeValue, b: &XeValue, name: &str) -> bool {
    match xe_sort_order(a, b) {
        Ok(order) => order == std::cmp::Ordering::Less,
        Err((x, y)) => xe_raise("TypeError", &format!("{name}() cannot compare {x} and {y}")),
    }
}

fn xe_builtin_heap_push(heap: &XeValue, item: &XeValue) {
    let items = heap.list("heap_push()");
    let mut items = items.borrow_mut();
    items.push_back(item.clone());
    let mut child = items.len() - 1;
    while child > 0 {
        let parent = (child - 1) / 2;
        if !xe_heap_less(&items.at(child), &items.at(parent), "heap_push") {
            break;
        }
        items.swap(child, parent);
        child = parent;
    }
}

fn xe_builtin_heap_pop(heap: &XeValue) -> XeValue {
    let items = heap.list("heap_pop()");
    let mut items = items.borrow_mut();
    let Some(last) = items.pop_back() else {
        xe_raise("IndexError", "heap_pop() called on an empty list");
    };
    if items.is_empty() {
        return last;
    }
    let top = items.value(0);
    items.set(0, last);
    let len = items.len();
    let mut parent = 0;
    loop {
        let mut smallest = parent;
        for child in [2 * parent + 1, 2 * parent + 2] {
            if child < len && xe_heap_less(&items.at(child), &items.at(smallest), "heap_pop") {
                smallest = child;
            }
        }
        if smallest == parent {
            break;
        }
        items.swap(parent, smallest);
        parent = smallest;
    }
    top
}

fn xe_sort_cmp(
    a: &XeValue,
    b: &XeValue,
    failed: &mut Option<(&'static str, &'static str)>,
) -> std::cmp::Ordering {
    match xe_sort_order(a, b) {
        Ok(order) => order,
        Err(pair) => {
            failed.get_or_insert(pair);
            std::cmp::Ordering::Equal
        }
    }
}

fn xe_sort_check(failed: Option<(&'static str, &'static str)>) {
    if let Some((a, b)) = failed {
        xe_raise("TypeError", &format!("sort() cannot compare {} and {}", a, b));
    }
}

fn xe_sort_order(a: &XeValue, b: &XeValue) -> Result<std::cmp::Ordering, (&'static str, &'static str)> {
    match (a, b) {
        (XeValue::Number(x), XeValue::Number(y)) => Ok(x.total_cmp(*y)),
        (XeValue::Text(x), XeValue::Text(y)) => Ok(x.cmp(y)),
        (XeValue::List(x), XeValue::List(y)) => {
            if Rc::ptr_eq(x, y) {
                return Ok(std::cmp::Ordering::Equal);
            }
            {
                let (x, y) = (x.borrow(), y.borrow());
                let mut flat = true;
                for (p, q) in x.iter().zip(y.iter()) {
                    let order = match (&*p, &*q) {
                        (XeValue::Number(p), XeValue::Number(q)) => p.total_cmp(*q),
                        (XeValue::Text(p), XeValue::Text(q)) => p.cmp(q),
                        _ => {
                            flat = false;
                            break;
                        }
                    };
                    if order != std::cmp::Ordering::Equal {
                        return Ok(order);
                    }
                }
                if flat {
                    return Ok(x.len().cmp(&y.len()));
                }
            }
            let equal = Ok(std::cmp::Ordering::Equal);
            xe_compare_once(Rc::as_ptr(x) as usize, Rc::as_ptr(y) as usize, equal, || {
                let (x, y) = (x.borrow(), y.borrow());
                for (p, q) in x.iter().zip(y.iter()) {
                    match xe_sort_order(&p, &q)? {
                        std::cmp::Ordering::Equal => {}
                        order => return Ok(order),
                    }
                }
                Ok(x.len().cmp(&y.len()))
            })
        }
        _ => Err((a.type_name(), b.type_name())),
    }
}

fn xe_new_set(items: impl IntoIterator<Item = XeKey>) -> XeValue {
    let mut set = XeMap::<()>::default();
    for item in items {
        set.insert(item, ());
    }
    XeValue::Set(Rc::new(RefCell::new(set)))
}

/// The items of a list, text, set or map (its keys) as set items.
fn xe_set_items(value: &XeValue, context: &str) -> Vec<XeKey> {
    match value {
        XeValue::Set(set) => set.borrow().iter().map(|(key, _)| key.clone()).collect(),
        XeValue::Map(map) => map.borrow().iter().map(|(key, _)| key.clone()).collect(),
        XeValue::List(_) | XeValue::Text(_) => xe_iter(value).iter().map(XeKey::from_value).collect(),
        other => xe_raise("TypeError", &format!(
            "{} expected a list, text, set or map, got {}",
            context,
            other.type_name()
        )),
    }
}

/// A new set, empty or holding the items of a list, text, set or map (its keys).
fn xe_builtin_set(items: Option<&XeValue>) -> XeValue {
    match items {
        None => xe_new_set(Vec::new()),
        Some(items) => xe_new_set(xe_set_items(items, "set()")),
    }
}

/// Adds an item to a set; `true` when it was not there before.
fn xe_builtin_add(set: &XeValue, item: &XeValue) -> bool {
    let XeValue::Set(set) = set else {
        let hint = if matches!(set, XeValue::List(_)) { "; use append() for lists" } else { "" };
        xe_raise("TypeError", &format!("add() expected a set, got {}{}", set.type_name(), hint));
    };
    let item = XeKey::from_value(item);
    set.borrow_mut().add(item)
}

fn xe_builtin_union(a: &XeValue, b: &XeValue) -> XeValue {
    let mut items = xe_set_items(a, "union()");
    items.extend(xe_set_items(b, "union()"));
    xe_new_set(items)
}

fn xe_builtin_intersection(a: &XeValue, b: &XeValue) -> XeValue {
    let other = xe_builtin_set(Some(b));
    let XeValue::Set(other) = other else { unreachable!() };
    let other = other.borrow();
    xe_new_set(
        xe_set_items(a, "intersection()")
            .into_iter()
            .filter(|item| other.get(item).is_some()),
    )
}

fn xe_builtin_difference(a: &XeValue, b: &XeValue) -> XeValue {
    let other = xe_builtin_set(Some(b));
    let XeValue::Set(other) = other else { unreachable!() };
    let other = other.borrow();
    xe_new_set(
        xe_set_items(a, "difference()")
            .into_iter()
            .filter(|item| other.get(item).is_none()),
    )
}

/// Reverses a list in place and returns it.
fn xe_builtin_reverse(list: &XeValue) -> XeValue {
    list.list("reverse()").borrow_mut().reverse();
    list.clone()
}

/// A shallow copy of a list, map or struct; other values are returned as they are.
fn xe_builtin_copy(value: &XeValue) -> XeValue {
    match value {
        XeValue::List(items) => xe_list_of(items.borrow().clone()),
        XeValue::Map(map) => XeValue::Map(Rc::new(RefCell::new(map.borrow().clone()))),
        XeValue::Set(set) => XeValue::Set(Rc::new(RefCell::new(set.borrow().clone()))),
        XeValue::Struct(object) => XeValue::Struct(Rc::new(RefCell::new(object.borrow().clone()))),
        other => other.clone(),
    }
}

thread_local! {
    static XE_RANDOM_STATE: RefCell<u64> = RefCell::new({
        let nanos = std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .map(|d| d.as_nanos() as u64)
            .unwrap_or(0);
        let keyed = std::collections::hash_map::RandomState::new();
        std::hash::BuildHasher::hash_one(&keyed, (nanos, std::process::id())) | 1
    });
}

/// A pseudo-random number in [0, 1) (xorshift64*; not for cryptography).
fn xe_builtin_random() -> XeNum {
    XeNum::Float(XE_RANDOM_STATE.with(|state| {
        let mut x = *state.borrow();
        x ^= x >> 12;
        x ^= x << 25;
        x ^= x >> 27;
        *state.borrow_mut() = x;
        (x.wrapping_mul(0x2545_F491_4F6C_DD1D) >> 11) as f64 / (1u64 << 53) as f64
    }))
}

fn xe_builtin_args() -> XeValue {
    xe_list(std::env::args().skip(1).map(XeValue::from).collect())
}

fn xe_builtin_exit(code: Option<XeNum>) {
    let code = code.map_or(0, |c| xe_whole_number(c, "exit code") as i32);
    let _ = io::stdout().flush();
    std::process::exit(code);
}

fn xe_builtin_read_file(path: &str) -> String {
    std::fs::read_to_string(path)
        .unwrap_or_else(|e| xe_raise("IOError", &format!("cannot read file '{}': {}", path, e)))
}

fn xe_builtin_write_file(path: &str, text: &str) {
    if let Err(e) = std::fs::write(path, text) {
        xe_raise("IOError", &format!("cannot write file '{}': {}", path, e));
    }
}

fn xe_builtin_append_file(path: &str, text: &str) {
    let result = std::fs::OpenOptions::new()
        .create(true)
        .append(true)
        .open(path)
        .and_then(|mut file| file.write_all(text.as_bytes()));
    if let Err(e) = result {
        xe_raise("IOError", &format!("cannot append to file '{}': {}", path, e));
    }
}

fn xe_builtin_file_exists(path: &str) -> bool {
    std::path::Path::new(path).exists()
}

fn xe_builtin_items(value: &XeValue) -> XeValue {
    let pair = |key: XeValue, value: XeValue| xe_list(vec![key, value]);
    match value {
        XeValue::Map(map) => xe_list(map.borrow().iter().map(|(k, v)| pair(k.to_value(), v.clone())).collect()),
        XeValue::Struct(object) => xe_list(
            object
                .borrow()
                .entries()
                .map(|(name, v)| pair(XeValue::from(name), v.clone()))
                .collect(),
        ),
        other => xe_raise("TypeError", &format!("items() expected a map or struct, got {}", other.type_name())),
    }
}

fn xe_builtin_enumerate(value: &XeValue, start: Option<XeNum>) -> XeValue {
    let start = start.unwrap_or(XeNum::Int(0));
    xe_list(
        xe_iter(value)
            .into_iter()
            .enumerate()
            .map(|(i, item)| xe_list(vec![XeValue::Number(start + XeNum::from(i)), item]))
            .collect(),
    )
}

fn xe_builtin_zip(args: Vec<XeValue>) -> XeValue {
    let sequences: Vec<Vec<XeValue>> = args.iter().map(xe_iter).collect();
    let count = sequences.iter().map(Vec::len).min().unwrap_or(0);
    xe_list(
        (0..count)
            .map(|i| xe_list(sequences.iter().map(|items| items[i].clone()).collect()))
            .collect(),
    )
}

fn xe_builtin_error(message: &XeValue, kind: Option<XeValue>) {
    let kind = kind.map_or_else(|| String::from("Error"), |kind| kind.to_string());
    let valid = kind.starts_with(|c: char| c.is_ascii_uppercase())
        && kind.chars().all(|c| c.is_ascii_alphanumeric() || c == '_');
    if !valid {
        xe_raise(
            "ValueError",
            &format!("error kind must be a name that starts with a capital letter, like \"NotFound\", got {kind:?}"),
        );
    }
    xe_raise(&kind, &message.to_string());
}

fn xe_builtin_assert(condition: &XeValue, message: Option<&XeValue>) {
    if !xe_truthy(condition) {
        match message {
            Some(message) => xe_raise("AssertionError", &format!("assertion failed: {}", message)),
            None => xe_raise("AssertionError", "assertion failed"),
        }
    }
}

fn xe_builtin_assert_equal(actual: &XeValue, expected: &XeValue, message: Option<&XeValue>) {
    if !xe_eq(actual, expected) {
        let detail = format!("expected {}, got {}", XeItem(expected), XeItem(actual));
        match message {
            Some(message) => xe_raise("AssertionError", &format!("assertion failed: {}: {}", message, detail)),
            None => xe_raise("AssertionError", &format!("assertion failed: {}", detail)),
        }
    }
}
