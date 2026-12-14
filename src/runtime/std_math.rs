fn xe_builtin_pow(base: XeNum, exponent: XeNum, modulus: Option<XeNum>) -> XeNum {
    let Some(modulus) = modulus else {
        return xe_pow(base, exponent);
    };
    let base = xe_whole_number(base, "pow() base");
    let exponent = xe_whole_number(exponent, "pow() exponent");
    let modulus = xe_whole_number(modulus, "pow() modulus");
    if modulus == 0 {
        xe_runtime_error("pow() modulus must not be zero");
    }
    if exponent < 0 {
        xe_runtime_error(&format!("pow() exponent must not be negative when a modulus is given, got {exponent}"));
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
        xe_runtime_error(&format!("isqrt() of a negative number ({n})"));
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
        xe_runtime_error(&format!("log() of a number that is not positive ({x})"));
    }
    let Some(base) = base else {
        return XeNum::Float(value.ln());
    };
    let b = base.f();
    if b.is_nan() || b <= 0.0 || b == 1.0 {
        xe_runtime_error(&format!("log() base must be positive and not 1, got {base}"));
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
