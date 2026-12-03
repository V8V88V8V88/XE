mod support;
use support::{error_of, output_of, run_full, scratch_dir};

/// An XE string literal holding `text`.
fn lit(text: &str) -> String {
    let mut out = String::from("\"");
    for c in text.chars() {
        match c {
            '"' => out.push_str("\\\""),
            '\\' => out.push_str("\\\\"),
            '\n' => out.push_str("\\n"),
            '\t' => out.push_str("\\t"),
            '\r' => out.push_str("\\r"),
            other => out.push(other),
        }
    }
    out.push('"');
    out
}

fn parse_error(json: &str) -> String {
    let source = format!("try:\n    print(from_json({}))\ncatch e:\n    print(e)\n", lit(json));
    output_of(&source).trim_end().to_string()
}

fn encoded(expression: &str) -> String {
    output_of(&format!("print({})\n", expression)).trim_end().to_string()
}

#[test]
fn to_json_encodes_scalars() {
    assert_eq!(encoded("to_json(none)"), "null");
    assert_eq!(encoded("to_json(true)"), "true");
    assert_eq!(encoded("to_json(false)"), "false");
    assert_eq!(encoded("to_json(\"hi\")"), "\"hi\"");
    assert_eq!(encoded("to_json(3)"), "3");
}

#[test]
fn to_json_is_compact_and_keeps_insertion_order() {
    assert_eq!(
        encoded("to_json({\"b\": 1, \"a\": [1, 2], \"c\": {\"d\": none}, \"e\": [], \"f\": {}})"),
        r#"{"b":1,"a":[1,2],"c":{"d":null},"e":[],"f":{}}"#
    );
}

#[test]
fn to_json_formats_numbers() {
    assert_eq!(encoded("to_json([1, -2, 2.5, -0.0, 0.1 + 0.2, 0.0000001])"), "[1,-2,2.5,0,0.30000000000000004,0.0000001]");
    assert_eq!(encoded("to_json([2 ** 53, 10.0 ** 21])"), "[9007199254740992,1000000000000000000000]");
    let big = encoded("to_json(10.0 ** 300)");
    assert_eq!(big.len(), 301);
    assert!(big.starts_with('1') && big[1..].bytes().all(|b| b == b'0'));
    assert_eq!(encoded("from_json(to_json(10.0 ** 300)) == 10.0 ** 300"), "true");
    assert_eq!(encoded("from_json(to_json(1 / 3)) == 1 / 3"), "true");
}

#[test]
fn to_json_rejects_non_finite_numbers() {
    assert!(error_of("to_json([10.0 ** 400])\n").contains("cannot convert inf to JSON"));
    assert!(error_of("to_json(-(10.0 ** 400))\n").contains("cannot convert -inf to JSON"));
    assert!(error_of("to_json(10.0 ** 400 - 10.0 ** 400)\n").contains("cannot convert NaN to JSON"));
}

#[test]
fn to_json_escapes_text() {
    let source = "c = from_json(\"\\\"\\\\u0008\\\\u000c\\\\u0001\\\\u001f\\\\u0000\\\\u007f\\\"\")\nprint(to_json(\"q\\\"b\\\\n\\nr\\rt\\t é😀/\" + c))\n";
    assert_eq!(output_of(source), "\"q\\\"b\\\\n\\nr\\rt\\t é😀/\\b\\f\\u0001\\u001f\\u0000\u{7f}\"\n");
}

#[test]
fn to_json_converts_map_keys() {
    assert_eq!(encoded("to_json({1: \"a\", 2.5: \"b\", true: \"c\", \"k\": \"d\"})"), r#"{"1":"a","2.5":"b","true":"c","k":"d"}"#);
}

#[test]
fn to_json_encodes_structs_in_field_order() {
    let source = "struct Point:\n    y\n    x = [1, \"two\"]\n\np = Point(1)\nprint(to_json(p))\nprint(to_json([p, {\"p\": p}]))\n";
    assert_eq!(output_of(source), "{\"y\":1,\"x\":[1,\"two\"]}\n[{\"y\":1,\"x\":[1,\"two\"]},{\"p\":{\"y\":1,\"x\":[1,\"two\"]}}]\n");
}

#[test]
fn to_json_pretty_prints_like_python() {
    let value = "{\"a\": 1, \"b\": [1, \"x\", [], {}], \"c\": {\"d\": {\"e\": [none]}}, \"f\": []}";
    assert_eq!(
        encoded(&format!("to_json({}, 2)", value)),
        "{\n  \"a\": 1,\n  \"b\": [\n    1,\n    \"x\",\n    [],\n    {}\n  ],\n  \"c\": {\n    \"d\": {\n      \"e\": [\n        null\n      ]\n    }\n  },\n  \"f\": []\n}"
    );
    assert_eq!(
        encoded(&format!("to_json({}, 0)", value)),
        "{\n\"a\": 1,\n\"b\": [\n1,\n\"x\",\n[],\n{}\n],\n\"c\": {\n\"d\": {\n\"e\": [\nnull\n]\n}\n},\n\"f\": []\n}"
    );
    assert_eq!(encoded("to_json([1, [2]], 1)"), "[\n 1,\n [\n  2\n ]\n]");
    assert_eq!(encoded("to_json([], 4) + to_json({}, 4) + to_json(5, 4) + to_json(\"s\", 4)"), "[]{}5\"s\"");
}

#[test]
fn to_json_validates_indent() {
    assert!(error_of("to_json([1], 1.5)\n").contains("to_json indent must be a whole number, got 1.5"));
    assert!(error_of("to_json([1], -1)\n").contains("to_json indent must be between 0 and 1000, got -1"));
}

#[test]
fn to_json_rejects_functions() {
    assert!(error_of("to_json([print])\n").contains("cannot convert a function to JSON"));
    assert!(error_of("to_json({\"f\": lambda x: x})\n").contains("cannot convert a function to JSON"));
}

#[test]
fn to_json_rejects_cycles_but_allows_shared_values() {
    assert_eq!(output_of("s = [1, 2]\nprint(to_json([s, s, {\"k\": s}]))\n"), "[[1,2],[1,2],{\"k\":[1,2]}]\n");
    let message = "cannot convert a value that contains itself to JSON";
    assert!(error_of("l = [1]\nappend(l, l)\nto_json(l)\n").contains(message));
    assert!(error_of("m = {}\nm[\"me\"] = [m]\nto_json(m, 2)\n").contains(message));
    assert!(error_of("struct Node:\n    next\n\nn = Node(none)\nn.next = n\nto_json(n)\n").contains(message));
    assert_eq!(output_of("l = [1]\nappend(l, l)\ntry:\n    to_json(l)\ncatch e:\n    print(e)\nprint(to_json([1]))\n"), format!("{}\n[1]\n", message));
}

#[test]
fn to_json_handles_very_deep_values() {
    let source = "top = []\ncur = top\nfor i in range(0, 100000):\n    n = []\n    append(cur, n)\n    cur = n\nprint(length(to_json(top)))\n";
    assert_eq!(output_of(source), "200002\n");
    let source = "top = []\ncur = top\nfor i in range(0, 1000):\n    n = []\n    append(cur, n)\n    cur = n\nprint(length(to_json(top, 1)))\n";
    assert_eq!(output_of(source), "1004002\n");
}

#[test]
fn to_json_limits_the_size_of_the_result() {
    let source = "top = []\ncur = top\nfor i in range(0, 10000):\n    n = []\n    append(cur, n)\n    cur = n\ntry:\n    to_json(top, 1000)\ncatch e:\n    print(e)\nprint(to_json([1]))\ns = chr(0)\nrepeat 28 times:\n    s = s + s\ntry:\n    to_json(s)\ncatch e:\n    print(e)\nprint(length(to_json(pad_left(\"\", 1000, chr(1)))))\n";
    assert_eq!(output_of(source), "to_json result would be larger than 1 GB\n[1]\nto_json result would be larger than 1 GB\n6002\n");
}

#[test]
fn to_json_rejects_keys_with_the_same_name() {
    assert!(error_of("to_json({1: \"number\", \"1\": \"text\"})\n").contains("cannot convert a map with both 1 and \"1\" as keys to JSON"));
    assert!(error_of("to_json({\"true\": 1, true: 2})\n").contains("both true and \"true\""));
    assert_eq!(output_of("print(to_json({1: \"a\", true: \"b\", \"x\": 1}))\n"), "{\"1\":\"a\",\"true\":\"b\",\"x\":1}\n");
}

#[test]
fn from_json_parses_values() {
    let json = " {\"a\": [1, -2.5e3, -0, 1E+2, 0.5e-1, true, false, null, \"s\"], \"b\": {}, \"c\": []} \n";
    let source = format!("v = from_json({})\nprint(v)\nprint(type(v), type(v[\"a\"]), type(v[\"a\"][8]), v[\"a\"][7] == none)\n", lit(json));
    assert_eq!(output_of(&source), "{\"a\": [1, -2500, 0, 100, 0.05, true, false, none, \"s\"], \"b\": {}, \"c\": []}\nmap list text true\n");
}

#[test]
fn from_json_keeps_document_order_and_last_duplicate() {
    let source = format!("print(from_json({}))\n", lit(r#"{"z": 1, "a": 2, "z": 3}"#));
    assert_eq!(output_of(&source), "{\"z\": 3, \"a\": 2}\n");
}

#[test]
fn from_json_decodes_escapes() {
    let json = r#""q\"b\\s\/n\nr\rt\tb\bf\f\u00e9\u4e2d\ud83d\ude00\u0041""#;
    let source = format!("t = from_json({})\nprint(t)\nprint(length(t))\n", lit(json));
    assert_eq!(output_of(&source), "q\"b\\s/n\nr\rt\tb\u{8}f\u{c}é中😀A\n20\n");
    assert_eq!(encoded(&format!("length(from_json({}))", lit(r#""\u0000""#))), "1");
}

#[test]
fn from_json_parses_numbers() {
    assert_eq!(encoded("from_json(\"9007199254740992\") == 2 ** 53"), "true");
    assert_eq!(encoded("from_json(\"1e300\") == 10.0 ** 300"), "true");
    assert_eq!(encoded("from_json(\"[0, -0.0, 1.25, 1e-2, 12345678901234567890]\")"), "[0, 0, 1.25, 0.01, 12345678901234567000]");
}

#[test]
fn from_json_accepts_unicode_and_bom() {
    assert_eq!(encoded(&format!("from_json({})", lit(r#"{"clé": "日本😀"}"#))), "{\"clé\": \"日本😀\"}");
    let source = "bom = from_json(\"\\\"\\\\ufeff\\\"\")\nprint(from_json(bom + \" [1]\"))\n";
    assert_eq!(output_of(source), "[1]\n");
}

#[test]
fn round_trips_through_json() {
    let source = "struct P:\n    x\n    y\n\nv = {\"a\": [1, 2.5, -3, none, true], \"t\": \"line\\n\\\"q\\\" é😀\", \"m\": {\"n\": {}}, \"e\": []}\nprint(from_json(to_json(v)) == v, from_json(to_json(v, 2)) == v)\nprint(from_json(to_json(P(1, [2]))))\n";
    assert_eq!(output_of(source), "true true\n{\"x\": 1, \"y\": [2]}\n");
}

#[test]
fn from_json_reports_syntax_errors_with_positions() {
    let cases: &[(&str, &str)] = &[
        ("", "line 1, column 1: unexpected end of input"),
        ("  ", "line 1, column 3: unexpected end of input"),
        ("[1,]", "line 1, column 4: expected a value"),
        ("{\"a\":1,}", "line 1, column 8: expected a key in double quotes"),
        ("{'a':1}", "line 1, column 2: expected a key in double quotes"),
        ("{1:2}", "line 1, column 2: expected a key in double quotes"),
        ("[1] x", "line 1, column 5: unexpected content after the JSON value"),
        ("[1]]", "line 1, column 4: unexpected content after the JSON value"),
        ("// c\n1", "line 1, column 1: expected a value"),
        ("[1] /* c */", "line 1, column 5: unexpected content after the JSON value"),
        ("01", "line 1, column 1: numbers cannot have leading zeros"),
        ("-012", "line 1, column 1: numbers cannot have leading zeros"),
        ("-", "line 1, column 2: unexpected end of input"),
        ("1.", "line 1, column 3: unexpected end of input"),
        ("1.e5", "line 1, column 3: expected a digit"),
        ("1e", "line 1, column 3: unexpected end of input"),
        (".5", "line 1, column 1: expected a value"),
        ("+1", "line 1, column 1: expected a value"),
        ("NaN", "line 1, column 1: expected a value"),
        ("Infinity", "line 1, column 1: expected a value"),
        ("-Infinity", "line 1, column 2: expected a digit"),
        ("1e999", "line 1, column 1: number is too large"),
        ("tru", "line 1, column 1: expected a value"),
        ("True", "line 1, column 1: expected a value"),
        ("nullx", "line 1, column 5: unexpected content after the JSON value"),
        ("[1 2]", "line 1, column 4: expected ',' or ']'"),
        ("{\"a\":1 \"b\":2}", "line 1, column 8: expected ',' or '}'"),
        ("{\"a\" 1}", "line 1, column 6: expected ':' after the key"),
        ("{\"a\":}", "line 1, column 6: expected a value"),
        ("[", "line 1, column 2: unexpected end of input"),
        ("{", "line 1, column 2: unexpected end of input"),
        ("{\"a\"", "line 1, column 5: unexpected end of input"),
        ("\"abc", "line 1, column 1: text is missing its closing '\"'"),
        ("\"\\", "line 1, column 1: text is missing its closing '\"'"),
        ("\"a\nb\"", "line 1, column 3: control characters in text must be escaped"),
        ("\"a\tb\"", "line 1, column 3: control characters in text must be escaped"),
        ("\"\\x\"", "line 1, column 2: invalid escape '\\x'"),
        ("\"\\'\"", "line 1, column 2: invalid escape '\\''"),
        ("\"\\\u{1}\"", "line 1, column 2: invalid escape '\\\\u{1}'"),
        ("\"\\u12g4\"", "line 1, column 2: expected four hex digits after '\\u'"),
        ("\"\\u12", "line 1, column 2: expected four hex digits after '\\u'"),
        ("\"\\ud800\"", "line 1, column 2: lone surrogate in '\\u' escape"),
        ("\"\\udc00\"", "line 1, column 2: lone surrogate in '\\u' escape"),
        ("\"\\ud800\\u0041\"", "line 1, column 2: lone surrogate in '\\u' escape"),
        ("é", "line 1, column 1: expected a value"),
        ("[\"é😀\", x]", "line 1, column 8: expected a value"),
    ];
    for (json, expected) in cases {
        assert_eq!(parse_error(json), format!("invalid JSON at {}", expected), "input: {:?}", json);
    }
}

#[test]
fn from_json_counts_lines_and_columns() {
    assert_eq!(parse_error("{\"a\": 1,\n  \"b\" 2}"), "invalid JSON at line 2, column 7: expected ':' after the key");
    assert_eq!(parse_error("{\n  \"a\": 1\n  \"b\": 2\n}"), "invalid JSON at line 3, column 3: expected ',' or '}'");
    assert_eq!(parse_error("[\r\n \"日本\" 1]"), "invalid JSON at line 2, column 7: expected ',' or ']'");
}

#[test]
fn from_json_error_is_a_runtime_error() {
    let error = error_of(&format!("x = from_json({})\n", lit("[1,")));
    assert!(error.contains("invalid JSON at line 1, column 4: unexpected end of input"), "{error}");
}

#[test]
fn from_json_limits_nesting_without_overflowing() {
    let dir = scratch_dir();
    std::fs::write(dir.join("ok.json"), format!("{}{}", "[".repeat(10000), "]".repeat(10000))).unwrap();
    std::fs::write(dir.join("deep.json"), "[".repeat(2_000_000)).unwrap();
    std::fs::write(dir.join("objects.json"), "{\"a\":".repeat(1_000_000)).unwrap();
    let source = format!(
        "d = from_json(read_file({}))\nprint(length(to_json(d)))\nfor f in [{}, {}]:\n    try:\n        from_json(read_file(f))\n    catch e:\n        print(e)\n",
        lit(&dir.join("ok.json").to_string_lossy()),
        lit(&dir.join("deep.json").to_string_lossy()),
        lit(&dir.join("objects.json").to_string_lossy()),
    );
    assert_eq!(
        output_of(&source),
        "20000\ninvalid JSON at line 1, column 10001: nesting is deeper than 10000 levels\ninvalid JSON at line 1, column 50001: nesting is deeper than 10000 levels\n"
    );
    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn handles_large_documents() {
    let source = "items = []\nfor i in range(0, 30000):\n    append(items, {\"id\": i, \"name\": f\"user {i} é\\n\", \"tags\": [\"a\", none, true], \"score\": i * 1.5})\ntext = to_json(items)\nprint(length(text) > 1000000)\nback = from_json(text)\nprint(back == items, length(back), back[29999][\"score\"])\nprint(from_json(to_json(items, 2)) == items)\n";
    assert_eq!(output_of(source), "true\ntrue 30000 44998.5\ntrue\n");
}

#[test]
fn parses_long_text_from_standard_input() {
    let input = format!("\"{}\"", "ab\\n".repeat(500_000));
    let outcome = run_full("print(length(from_json(read_all())))\n", &input, &[]);
    assert_eq!(outcome.stdout, "1500000\n", "{}", outcome.stderr);
}

#[test]
fn catches_parse_errors_with_try() {
    let source = format!(
        "fun load(text):\n    try:\n        return from_json(text)\n    catch err:\n        return \"bad: \" + err\n\nprint(load({}))\nprint(load({}))\n",
        lit("{\"a\": [1]}"),
        lit("{\"a\": [1}")
    );
    assert_eq!(output_of(&source), "{\"a\": [1]}\nbad: invalid JSON at line 1, column 9: expected ',' or ']'\n");
}

#[test]
fn works_with_method_syntax() {
    let source = format!("print({}.from_json()[\"a\"])\nprint([1, {{\"b\": 2}}].to_json())\nprint([1].to_json(2))\n", lit("{\"a\": [1, 2]}"));
    assert_eq!(output_of(&source), "[1, 2]\n[1,{\"b\":2}]\n[\n  1\n]\n");
}

#[test]
fn works_as_function_values() {
    let source = format!(
        "enc = to_json\ndec = from_json\nprint(enc([1, none]))\nprint(enc([1], 1))\nprint(dec({}))\nfs = [enc, dec]\nprint(fs[1](fs[0]({{\"k\": [2]}})))\n",
        lit("[true]")
    );
    assert_eq!(output_of(&source), "[1,null]\n[\n 1\n]\n[true]\n{\"k\": [2]}\n");
}
