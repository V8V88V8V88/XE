fn xe_builtin_pow(base: XeNum, exponent: XeNum, modulus: Option<XeNum>) -> XeNum {
    let Some(modulus) = modulus else {
        return xe_pow(base, exponent);
    };
    let base = xe_whole_number(base, "pow() base");
    let exponent = xe_whole_number(exponent, "pow() exponent");
    let modulus = xe_whole_number(modulus, "pow() modulus");
    if modulus == 0 {
        xe_raise("ValueError", "pow() modulus must not be zero");
    }
    if exponent < 0 {
        xe_raise("ValueError", &format!("pow() exponent must not be negative when a modulus is given, got {exponent}"));
    }
    let m = modulus.unsigned_abs() as u128;
    let mut result: u128 = 1 % m;
    let mut factor = (base as i128).rem_euclid(m as i128) as u128;
    let mut remaining = exponent as u64;
    while remaining > 0 {
        if remaining & 1 == 1 {
            result = result * factor % m;
        }
        factor = factor * factor % m;
        remaining >>= 1;
    }
    let result = result as i128;
    let signed = if modulus < 0 && result != 0 { result - m as i128 } else { result };
    XeNum::Int(signed as i64)
}

fn xe_builtin_divmod(a: XeNum, b: XeNum) -> XeValue {
    xe_list(vec![XeValue::Number(xe_floor_div(a, b)), XeValue::Number(xe_mod(a, b))])
}

fn xe_builtin_isqrt(n: XeNum) -> XeNum {
    let n = xe_whole_number(n, "isqrt() argument");
    if n < 0 {
        xe_raise("ValueError", &format!("isqrt() of a negative number ({n})"));
    }
    let n = n as u64;
    let mut root = (n as f64).sqrt() as u64;
    while root.checked_mul(root).is_none_or(|square| square > n) {
        root -= 1;
    }
    while (root + 1).checked_mul(root + 1).is_some_and(|square| square <= n) {
        root += 1;
    }
    XeNum::Int(root as i64)
}

fn xe_radix_text(n: XeNum, name: &str, prefix: &str, radix: u32) -> String {
    let n = xe_whole_number(n, &format!("{name}() argument"));
    let magnitude = n.unsigned_abs();
    let digits = match radix {
        16 => format!("{magnitude:x}"),
        8 => format!("{magnitude:o}"),
        _ => format!("{magnitude:b}"),
    };
    let sign = if n < 0 { "-" } else { "" };
    format!("{sign}{prefix}{digits}")
}

fn xe_builtin_hex(n: XeNum) -> String {
    xe_radix_text(n, "hex", "0x", 16)
}

fn xe_builtin_oct(n: XeNum) -> String {
    xe_radix_text(n, "oct", "0o", 8)
}

fn xe_builtin_bin(n: XeNum) -> String {
    xe_radix_text(n, "bin", "0b", 2)
}

fn xe_builtin_log(x: XeNum, base: Option<XeNum>) -> XeNum {
    let value = x.f();
    if value.is_nan() || value <= 0.0 {
        xe_raise("ValueError", &format!("log() of a number that is not positive ({x})"));
    }
    let Some(base) = base else {
        return XeNum::Float(value.ln());
    };
    let b = base.f();
    if b.is_nan() || b <= 0.0 || b == 1.0 {
        xe_raise("ValueError", &format!("log() base must be positive and not 1, got {base}"));
    }
    XeNum::Float(if b == 2.0 {
        value.log2()
    } else if b == 10.0 {
        value.log10()
    } else {
        value.ln() / b.ln()
    })
}

fn xe_builtin_exp(x: XeNum) -> XeNum {
    XeNum::Float(x.f().exp())
}

fn xe_builtin_sin(x: XeNum) -> XeNum {
    XeNum::Float(x.f().sin())
}

fn xe_builtin_cos(x: XeNum) -> XeNum {
    XeNum::Float(x.f().cos())
}

const XE_MAX_ARRANGEMENTS: u128 = 10_000_000;

fn xe_arrangement_size(name: &str, count: Option<u128>) -> usize {
    match count {
        Some(count) if count <= XE_MAX_ARRANGEMENTS => count as usize,
        _ => xe_raise("ValueError", &format!(
            "{name}() would make more than {XE_MAX_ARRANGEMENTS} lists; use fewer items"
        )),
    }
}

fn xe_arrangement_length(name: &str, r: XeNum) -> usize {
    let r = xe_whole_number(r, &format!("{name}() length"));
    if r < 0 {
        xe_raise("ValueError", &format!("{name}() length must not be negative, got {r}"));
    }
    r as usize
}

fn xe_builtin_permutations(items: &XeValue, r: Option<XeNum>) -> XeValue {
    let pool = xe_iter(items);
    let n = pool.len();
    let r = r.map_or(n, |r| xe_arrangement_length("permutations", r));
    if r > n {
        return xe_list(Vec::new());
    }
    let count = (n - r + 1..=n).try_fold(1u128, |total, k| total.checked_mul(k as u128));
    let mut result = Vec::with_capacity(xe_arrangement_size("permutations", count));
    let mut indices: Vec<usize> = (0..n).collect();
    let mut cycles: Vec<usize> = (n - r + 1..=n).rev().collect();
    result.push(xe_list(indices[..r].iter().map(|&i| pool[i].clone()).collect()));
    'outer: loop {
        for i in (0..r).rev() {
            cycles[i] -= 1;
            if cycles[i] == 0 {
                let moved = indices.remove(i);
                indices.push(moved);
                cycles[i] = n - i;
            } else {
                let j = n - cycles[i];
                indices.swap(i, j);
                result.push(xe_list(indices[..r].iter().map(|&k| pool[k].clone()).collect()));
                continue 'outer;
            }
        }
        break;
    }
    xe_list(result)
}

fn xe_builtin_combinations(items: &XeValue, r: XeNum) -> XeValue {
    let pool = xe_iter(items);
    let n = pool.len();
    let r = xe_arrangement_length("combinations", r);
    if r > n {
        return xe_list(Vec::new());
    }
    let count = (0..r.min(n - r)).try_fold(1u128, |total, i| {
        total.checked_mul((n - i) as u128).map(|value| value / (i as u128 + 1))
    });
    let mut result = Vec::with_capacity(xe_arrangement_size("combinations", count));
    let mut indices: Vec<usize> = (0..r).collect();
    result.push(xe_list(indices.iter().map(|&i| pool[i].clone()).collect()));
    loop {
        let Some(i) = (0..r).rev().find(|&i| indices[i] != i + n - r) else {
            break;
        };
        indices[i] += 1;
        for j in i + 1..r {
            indices[j] = indices[j - 1] + 1;
        }
        result.push(xe_list(indices.iter().map(|&k| pool[k].clone()).collect()));
    }
    xe_list(result)
}

fn xe_builtin_product(args: Vec<XeValue>) -> XeValue {
    let pools: Vec<Vec<XeValue>> = args.iter().map(xe_iter).collect();
    if pools.iter().any(Vec::is_empty) {
        return xe_list(Vec::new());
    }
    let count = pools.iter().try_fold(1u128, |total, pool| total.checked_mul(pool.len() as u128));
    let mut result: Vec<Vec<XeValue>> = Vec::with_capacity(xe_arrangement_size("product", count));
    result.push(Vec::new());
    for pool in &pools {
        result = result
            .iter()
            .flat_map(|prefix| {
                pool.iter().map(move |item| {
                    let mut next = prefix.clone();
                    next.push(item.clone());
                    next
                })
            })
            .collect();
    }
    xe_list(result.into_iter().map(xe_list).collect())
}

fn xe_exact_number(n: XeNum) -> XeNum {
    let f = match n {
        XeNum::Float(f) => f,
        exact => return exact,
    };
    if !f.is_finite() {
        xe_raise("ValueError", &format!("cannot make a fraction from {}", xe_format_number(f)));
    }
    if f == 0.0 {
        return XeNum::Int(0);
    }
    let bits = f.to_bits();
    let exponent = ((bits >> 52) & 0x7ff) as i32;
    let fraction = (bits & ((1u64 << 52) - 1)) as i128;
    let (mantissa, power) = if exponent == 0 {
        (fraction, -1074)
    } else {
        (fraction | (1i128 << 52), exponent - 1075)
    };
    let mantissa = if f < 0.0 { -mantissa } else { mantissa };
    let too_large = || -> ! {
        xe_raise(
            "OverflowError",
            &format!(
                "{} is too large or too precise for a fraction; for the decimal value, write fraction(\"{}\")",
                xe_format_number(f),
                xe_format_number(f)
            ),
        )
    };
    let zeros = (mantissa.trailing_zeros() as i32).min(-power.min(0));
    let (mantissa, power) = (mantissa >> zeros, power + zeros);
    if power >= 0 {
        if power > 62 {
            too_large();
        }
        xe_frac(mantissa << power, 1, "fraction()")
    } else {
        if power < -31 {
            too_large();
        }
        xe_frac(mantissa, 1i128 << -power, "fraction()")
    }
}

fn xe_parse_fraction(text: &str) -> XeNum {
    let fail = || -> ! { xe_raise("ValueError", &format!("cannot parse {text:?} as a fraction")) };
    let whole = |part: &str| -> i128 {
        let part = part.trim();
        let digits = part.strip_prefix(['+', '-']).unwrap_or(part);
        if digits.is_empty() || !digits.bytes().all(|b| b.is_ascii_digit()) {
            fail();
        }
        part.parse::<i128>().unwrap_or_else(|_| fail())
    };
    if let Some((top, bottom)) = text.split_once('/') {
        let bottom = whole(bottom);
        if bottom == 0 {
            xe_raise("ZeroDivisionError", "division by zero");
        }
        return xe_frac(whole(top), bottom, "fraction()");
    }
    let trimmed = text.trim();
    let Some((integer, decimals)) = trimmed.split_once('.') else {
        return xe_frac(whole(trimmed), 1, "fraction()");
    };
    if decimals.is_empty() || decimals.len() > 30 || !decimals.bytes().all(|b| b.is_ascii_digit()) {
        fail();
    }
    let negative = integer.starts_with('-');
    let integer = match integer.strip_prefix(['+', '-']).unwrap_or(integer) {
        "" => 0,
        digits => whole(digits),
    };
    let scale = 10i128.pow(decimals.len() as u32);
    let value = integer
        .checked_mul(scale)
        .and_then(|n| n.checked_add(decimals.parse::<i128>().unwrap_or_else(|_| fail())))
        .unwrap_or_else(|| xe_raise("OverflowError", &format!("{text:?} is too large for a fraction")));
    xe_frac(if negative { -value } else { value }, scale, "fraction()")
}

fn xe_builtin_fraction(value: &XeValue, denominator: Option<XeNum>) -> XeNum {
    let top = match value {
        XeValue::Number(n) => xe_exact_number(*n),
        XeValue::Boolean(b) => XeNum::Int(*b as i64),
        XeValue::Text(text) => xe_parse_fraction(text.as_str()),
        other => xe_raise(
            "TypeError",
            &format!("fraction() needs a number or text, got {}", other.type_name()),
        ),
    };
    match denominator {
        None => top,
        Some(bottom) => {
            let bottom = xe_exact_number(bottom);
            if bottom.is_zero() {
                xe_raise("ZeroDivisionError", "division by zero");
            }
            xe_frac_op(top, bottom, "/").unwrap_or_else(|| unreachable!("both parts are exact"))
        }
    }
}

fn xe_fraction_parts(n: XeNum, name: &str) -> (i64, i64) {
    match n {
        XeNum::Int(i) => (i, 1),
        XeNum::Frac(top, bottom) => (top, bottom as i64),
        XeNum::Float(f) => xe_raise(
            "TypeError",
            &format!("{name}() needs a whole number or a fraction, got {}", xe_format_number(f)),
        ),
    }
}

fn xe_builtin_numerator(n: XeNum) -> XeNum {
    XeNum::Int(xe_fraction_parts(n, "numerator").0)
}

fn xe_builtin_denominator(n: XeNum) -> XeNum {
    XeNum::Int(xe_fraction_parts(n, "denominator").1)
}
