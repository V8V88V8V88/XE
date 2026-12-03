mod support;
use support::{error_of, output_of, run_full, scratch_dir};

fn lines(source: &str) -> Vec<String> {
    output_of(source).lines().map(str::to_string).collect()
}

fn format_cases(cases: &[(&str, &str, &str)]) {
    let source: String = cases
        .iter()
        .map(|(value, spec, _)| format!("print(format({value}, \"{spec}\"))\n"))
        .collect();
    let printed = lines(&source);
    assert_eq!(printed.len(), cases.len(), "{source}");
    for ((value, spec, expected), got) in cases.iter().zip(&printed) {
        assert_eq!(got, expected, "format({value}, \"{spec}\")");
    }
}

#[test]
fn ord_and_chr() {
    assert_eq!(
        output_of("print(ord(\"A\"), ord(\"é\"), ord(\"😀\"), chr(97), chr(233), chr(128512))\nprint(chr(ord(\"z\")))\n"),
        "65 233 128512 a é 😀\nz\n"
    );
    assert!(error_of("print(ord(\"ab\"))\n").contains("ord() needs a text of exactly one character, got \"ab\""));
    assert!(error_of("print(ord(\"\"))\n").contains("exactly one character"));
    assert!(error_of("print(chr(1.5))\n").contains("chr() code point must be a whole number, got 1.5"));
    assert!(error_of("print(chr(55296))\n").contains("chr() code point 55296 is not a valid character"));
    assert!(error_of("print(chr(-1))\n").contains("not a valid character"));
}

#[test]
fn padding_counts_characters() {
    assert_eq!(
        output_of("print(pad_left(\"7\", 3, \"0\"), pad_right(\"ab\", 4) + \"|\", pad_left(\"é\", 3, \"·\"), pad_left(\"long\", 2), pad_right(\"x\", -1))\n"),
        "007 ab  | ··é long x\n"
    );
    assert!(error_of("print(pad_left(\"a\", 3, \"ab\"))\n").contains("pad_left() fill must be exactly one character, got \"ab\""));
    assert!(error_of("print(pad_right(\"a\", 3, \"\"))\n").contains("pad_right() fill must be exactly one character"));
    assert!(error_of("print(pad_left(\"a\", 2.5))\n").contains("pad_left() width must be a whole number"));
    assert!(error_of("print(pad_left(\"x\", 1000000000000))\n").contains("pad_left() width must be at most 999999, got 1000000000000"));
    assert!(error_of("print(pad_right(\"x\", 1000000))\n").contains("pad_right() width must be at most 999999"));
    assert_eq!(output_of("print(length(pad_left(\"x\", 999999)))\n"), "999999\n");
}

#[test]
fn character_classes() {
    assert_eq!(
        output_of("print(is_digit(\"0123\"), is_digit(\"12a\"), is_digit(\"\"), is_digit(\"١\"))\nprint(is_alpha(\"abcé\"), is_alpha(\"ab1\"), is_alpha(\"\"))\nprint(is_space(\" \\t\\n\"), is_space(\" a\"), is_space(\"\"))\n"),
        "true false false false\ntrue false false\ntrue false false\n"
    );
}

#[test]
fn trimming_one_side() {
    assert_eq!(
        output_of("print(\"[\" + trim_start(\"  a b \\n\") + \"]\", \"[\" + trim_end(\"\\t a b  \") + \"]\")\n"),
        "[a b \n] [\t a b]\n"
    );
}

#[test]
fn count_in_text_and_lists() {
    assert_eq!(
        output_of("print(count(\"banana\", \"a\"), count(\"aaaa\", \"aa\"), count(\"abc\", \"z\"))\nprint(count([1, 2, 1, \"1\", [1]], 1), count([[1], [1], 2], [1]), count([], 3))\n"),
        "3 2 0\n2 2 0\n"
    );
    assert!(error_of("print(count(\"abc\", \"\"))\n").contains("count() cannot count occurrences of an empty text"));
    assert!(error_of("print(count(\"abc\", 1))\n").contains("count() in a text needs a text to look for, got number"));
    assert!(error_of("print(count(5, 1))\n").contains("count() needs a text or a list, got number"));
}

#[test]
fn parse_int_in_any_base() {
    assert_eq!(
        output_of("print(parse_int(\"42\"), parse_int(\" -17 \"), parse_int(\"+8\"), parse_int(\"ff\", 16), parse_int(\"0xFF\", 16))\nprint(parse_int(\"0b101\", 2), parse_int(\"-0o17\", 8), parse_int(\"zz\", 36), parse_int(\"-0\"), parse_int(\"9007199254740993\"))\n"),
        "42 -17 8 255 255\n5 -15 1295 0 9007199254740993\n"
    );
    assert!(error_of("print(parse_int(\"zz\"))\n").contains("cannot parse \"zz\" as a base-10 whole number"));
    assert!(error_of("print(parse_int(\"0x1f\"))\n").contains("cannot parse \"0x1f\" as a base-10 whole number"));
    assert!(error_of("print(parse_int(\"1.5\"))\n").contains("base-10 whole number"));
    assert!(error_of("print(parse_int(\"\"))\n").contains("cannot parse \"\""));
    assert!(error_of("print(parse_int(\"-\", 16))\n").contains("base-16 whole number"));
    assert!(error_of("print(parse_int(\"1\", 37))\n").contains("parse_int() base must be a whole number from 2 to 36, got 37"));
    assert!(error_of("print(parse_int(\"1\", 2.5))\n").contains("base must be a whole number"));
    let huge = "9".repeat(400);
    assert!(error_of(&format!("print(parse_int(\"{huge}\"))\n")).contains("does not fit in a 64-bit whole number"));
    assert!(error_of(&format!("print(parse_int(\"{}\", 36))\n", "z".repeat(300))).contains("does not fit in a 64-bit whole number"));
    assert!(error_of("print(parse_int(\"9223372036854775808\"))\n").contains("does not fit in a 64-bit whole number"));
    assert_eq!(output_of("print(parse_int(\"9223372036854775807\"), parse_int(\"-9223372036854775808\"))\n"), "9223372036854775807 -9223372036854775808\n");
    assert_eq!(output_of(&format!("s = \"1{}\"\nprint(convert(s, \"number\") == 1e60)\n", "0".repeat(60))), "true\n");
}

#[test]
fn bytes_round_trip() {
    assert_eq!(
        output_of("b = to_bytes(\"hé!\")\nprint(b, from_bytes(b), to_bytes(\"\"), from_bytes([]))\n"),
        "[104, 195, 169, 33] hé! [] \n"
    );
    assert!(error_of("print(from_bytes([256]))\n").contains("from_bytes() needs whole numbers from 0 to 255, got 256"));
    assert!(error_of("print(from_bytes([1.5]))\n").contains("got 1.5"));
    assert!(error_of("print(from_bytes([\"a\"]))\n").contains("got \"a\""));
    assert!(error_of("print(from_bytes([195]))\n").contains("from_bytes() cannot make text from bytes that are not valid UTF-8"));
}

#[test]
fn format_matches_python_for_numbers() {
    format_cases(&[
        ("3.14159", ".2f", "3.14"),
        ("3.14159", "10.3f", "     3.142"),
        ("1234567", ",", "1,234,567"),
        ("1234567.891", ",.2f", "1,234,567.89"),
        ("1234567", "_", "1_234_567"),
        ("-3.14159", "08.3f", "-003.142"),
        ("42", "+d", "+42"),
        ("42", ">8", "      42"),
        ("42", "<8", "42      "),
        ("42", "^8", "   42   "),
        ("42", "*^9", "***42****"),
        ("255", "x", "ff"),
        ("255", "#X", "0XFF"),
        ("5", "08b", "00000101"),
        ("65535", "#_b", "0b1111_1111_1111_1111"),
        ("-255", "#o", "-0o377"),
        ("1234.5", "e", "1.234500e+03"),
        ("1234.5", ".3e", "1.234e+03"),
        ("0.00001234", "g", "1.234e-05"),
        ("1234.5", ".3g", "1.23e+03"),
        ("100000", "g", "100000"),
        ("0.256", "%", "25.600000%"),
        ("0.256", ".1%", "25.6%"),
        ("42", "05d", "00042"),
        ("42", "=+6d", "+   42"),
        ("-5", "010,d", "-0,000,005"),
        ("1234", "08,", "0,001,234"),
        ("0.125", ".2f", "0.12"),
        ("0.375", ".2f", "0.38"),
        ("2.5", ".0f", "2"),
        ("3.5", ".0f", "4"),
        ("1.005", ".2f", "1.00"),
        ("0", ".3f", "0.000"),
        ("-0.0", ".2f", "-0.00"),
        ("1 / 3", ".3", "0.333"),
        ("5", ".1", "5e+00"),
        ("1234.5", ".6", "1234.5"),
        ("convert(\"1e22\", \"number\")", "", "10000000000000000000000"),
        ("convert(\"1e22\", \"number\")", ",.0f", "10,000,000,000,000,000,000,000"),
        ("2.0 ** 70", "x", "400000000000000000"),
        ("convert(\"1e-300\", \"number\")", ".3e", "1.000e-300"),
        ("65", "c", "A"),
        ("7", "", "7"),
        ("2.5", "", "2.5"),
        ("-7", "5", "   -7"),
        ("12", " d", " 12"),
    ]);
}

#[test]
fn format_handles_infinity_and_nan() {
    let source = "inf = convert(\"inf\", \"number\")\nnan = convert(\"nan\", \"number\")\nprint(format(inf, \".2f\"), format(-inf, \"e\"), format(inf, \"F\"), format(nan, \"+f\"), format(inf, \"%\"), format(nan, \".3\"), format(inf, \"010f\"))\n";
    assert_eq!(output_of(source), "inf -inf INF +nan inf% nan 0000000inf\n");
}

#[test]
fn format_other_values_by_their_display_form() {
    assert_eq!(
        lines("print(format(\"abc\", \"^7\") + \"|\")\nprint(format(\"abcdef\", \".3\"), format(\"ab\", \"*>5s\"), format(\"a\", \"05\"))\nprint(format(true, \">6\"), format(none, \"<5\") + \"|\", format([1, \"a\"], \"\"), format(3, \"s\"))\n"),
        vec!["  abc  |", "abc ***ab a0000", "  true none | [1, \"a\"] 3"]
    );
}

#[test]
fn format_errors() {
    let cases = [
        ("format(1, \".q\")", "invalid format specification \".q\": a precision is missing after '.'"),
        ("format(1, \"z\")", "invalid format specification \"z\": unknown format type 'z'"),
        ("format(1, \"5.2fx\")", "invalid format specification \"5.2fx\": unexpected 'x'"),
        ("format(1.5, \"d\")", "format type 'd' needs a whole number, got 1.5"),
        ("format(1.5, \"x\")", "format type 'x' needs a whole number"),
        ("format(\"a\", \"d\")", "format type 'd' needs a number, got text"),
        ("format(\"a\", \"+\")", "a sign is not allowed with a text value"),
        ("format(\"a\", \",\")", "a thousands separator is not allowed"),
        ("format(\"a\", \"=5\")", "'=' alignment is not allowed"),
        ("format(1, \",x\")", "',' is not allowed with type 'x'"),
        ("format(10, \".2d\")", "a precision is not allowed with type 'd'"),
        ("format(1, \"9999999\")", "the width is too large"),
    ];
    for (call, expected) in cases {
        let err = error_of(&format!("print({call})\n"));
        assert!(err.contains(expected), "{call}: {err}");
    }
}

#[test]
fn text_builtins_as_methods_and_values() {
    assert_eq!(
        output_of("x = 3.14159\nprint(x.format(\".1f\"), \"7\".pad_left(3, \"0\"), \"a,b,a\".count(\"a\"), \"ff\".parse_int(16), \"A\".ord())\nf = format\np = pad_right\nprint(f(1234.5, \",\"), p(\"a\", 3) + \"|\", [f][0](2, \"03d\"))\n"),
        "3.1 007 2 255 65\n1,234.5 a  | 002\n"
    );
}

#[test]
fn text_errors_can_be_caught() {
    assert_eq!(
        output_of("try:\n    parse_int(\"nope\")\ncatch e:\n    print(\"caught:\", e)\ntry:\n    format(1, \"??\")\ncatch e:\n    print(\"caught:\", e)\n"),
        "caught: cannot parse \"nope\" as a base-10 whole number\ncaught: invalid format specification \"??\": unknown format type '?'\n"
    );
}

#[test]
fn fstring_format_specs() {
    let source = r#"x = 3.14159
n = 1234567
name = "Ada"
print(f"{x:.2f}|{n:,}|{name:>5}|{x:}|{x}|{255:#x}|{0.25:.0%}|{-x:+08.2f}|{{literal}}")
print(f"[{name:*^9}] [{n / 7:_.3f}] [{true:<6}] [{x:10.4}]")
"#;
    assert_eq!(
        lines(source),
        vec!["3.14|1,234,567|  Ada|3.14159|3.14159|0xff|25%|-0003.14|{literal}", "[***Ada***] [176_366.714] [true  ] [     3.142]"]
    );
}

#[test]
fn fstring_specs_inside_functions_on_typed_and_untyped_values() {
    let source = r#"function money(v):
    return f"${v:,.2f}"
function cell(v):
    return f"[{v:^7}]"
function row(items):
    out = ""
    for item in items:
        out += f"{item:>4}"
    return out
print(money(1234.5), money(2))
print(cell("ab"), cell(5), cell(none))
print(row([1, "b", 2.5]))
show = lambda v: f"{v:05.1f}"
print(show(3.14159))
"#;
    assert_eq!(
        lines(source),
        vec!["$1,234.50 $2.00", "[  ab   ] [   5   ] [ none  ]", "   1   b 2.5", "003.1"]
    );
}

#[test]
fn fstring_specs_ignore_user_defined_format() {
    let source = r#"function format(a):
    return "user"
x = 2.5
print(f"{x:.3f}", format(1))
function shadow(format):
    return f"{format:04d}"
print(shadow(7))
"#;
    assert_eq!(output_of(source), "2.500 user\n0007\n");
    assert_eq!(output_of("format = 3\nprint(f\"{format:b}\", format)\n"), "11 3\n");
}

#[test]
fn fstring_specs_inside_imported_modules() {
    let dir = scratch_dir();
    std::fs::write(
        dir.join("helper.xe"),
        "function format(a, b, c):\n    return \"mine\"\nfunction price(v):\n    return f\"${v:,.2f}\"\n",
    )
    .unwrap();
    std::fs::write(dir.join("main.xe"), "import helper\nfrom helper import price\nprint(helper.price(1234.5), price(2))\n").unwrap();
    let output = std::process::Command::new(env!("CARGO_BIN_EXE_xe"))
        .env("XE_CACHE_DIR", std::env::temp_dir().join("xe_test_cache"))
        .arg("run")
        .arg(dir.join("main.xe"))
        .output()
        .unwrap();
    let _ = std::fs::remove_dir_all(&dir);
    assert_eq!(String::from_utf8_lossy(&output.stdout), "$1,234.50 $2.00\n", "{}", String::from_utf8_lossy(&output.stderr));
}

#[test]
fn fstring_colons_inside_expressions_are_not_specs() {
    let source = r#"items = [1, 2, 3, 4]
m = {"a:b": 7}
print(f"{items[1:3]}|{m["a:b"]}|{ {"k": 1}["k"] }|{"x:y"}|{items[:2]:>8}|{m["a:b"]:03d}")
"#;
    assert_eq!(output_of(source), "[2, 3]|7|1|x:y|  [1, 2]|007\n");
}

#[test]
fn fstring_spec_errors() {
    let cases = [
        ("print(f\"{x:{x}}\")", "nested fields in format specifications like {x:{width}} are not supported"),
        ("print(f\"{x:.q}\")", "invalid format specification \".q\": a precision is missing after '.'"),
        ("print(f\"{x:5.1z}\")", "invalid format specification \"5.1z\": unknown format type 'z'"),
        ("print(f\"{x:.2f\")", "missing '}' after the format specification"),
        ("print(f\"{x:\\n}\")", "backslashes are not allowed"),
    ];
    for (source, expected) in cases {
        let err = error_of(&format!("x = 1.5\n{source}\n"));
        assert!(err.contains(expected), "{source}: {err}");
        assert!(!err.contains("Runtime error"), "{source} should fail at compile time: {err}");
    }
    let outcome = run_full("x = \"a\"\nprint(\"before\")\nprint(f\"{x:d}\")\n", "", &[]);
    assert_eq!(outcome.stdout, "before\n");
    assert!(outcome.stderr.contains("format type 'd' needs a number, got text"), "{}", outcome.stderr);
    assert_eq!(output_of("try:\n    print(f\"{1.5:x}\")\ncatch e:\n    print(e)\n"), "format type 'x' needs a whole number, got 1.5\n");
}

#[test]
fn format_pads_grouped_numbers_quickly() {
    assert_eq!(
        output_of("print(format(1234, \"08,\"), format(-5, \"010,d\"), format(255, \"010_x\"), format(7, \"03,\"))\nprint(length(format(1, \"0999999,\")))\n"),
        "0,001,234 -0,000,005 0_0000_00ff 007\n999999\n"
    );
}
