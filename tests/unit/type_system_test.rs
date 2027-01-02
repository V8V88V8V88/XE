use std::fs;
use std::process::Command;
use std::sync::atomic::{AtomicU64, Ordering};

/// The `xe` binary under test, with its build cache kept out of the user's cache.
fn xe_command() -> Command {
    let mut command = Command::new(env!("CARGO_BIN_EXE_xe"));
    command.env("XE_CACHE_DIR", std::env::temp_dir().join("xe_test_cache"));
    command
}


static TEST_COUNTER: AtomicU64 = AtomicU64::new(0);

fn get_unique_id() -> u64 {
    TEST_COUNTER.fetch_add(1, Ordering::SeqCst)
}

fn run_xe(source: &str) -> Result<String, String> {
    let id = get_unique_id();
    let temp_dir = std::env::temp_dir().join(format!("xe_test_sys_{id}"));
    let _ = fs::create_dir_all(&temp_dir);

    let xe_file = temp_dir.join("input.xe");
    fs::write(&xe_file, source).map_err(|e| e.to_string())?;

    let output = xe_command()
        .arg("run")
        .arg(&xe_file)
        .output()
        .map_err(|e| e.to_string())?;

    let _ = fs::remove_dir_all(&temp_dir);

    if output.status.success() {
        Ok(String::from_utf8_lossy(&output.stdout).trim().to_string())
    } else {
        Err(String::from_utf8_lossy(&output.stderr).to_string())
    }
}

#[test]
fn test_native_list_optimization() {
    let result = run_xe(
        r"
items = [1.0, 2.0, 3.0]
total = 0.0
for item in items:
    total = total + item
print(total)
",
    );
    assert_eq!(result.unwrap(), "6");
}

#[test]
fn test_mixed_list_fallback() {
    let result = run_xe(
        r#"
items = [1, "text", true]
print(items)
"#,
    );
    assert_eq!(result.unwrap(), "[1, \"text\", true]");
}

#[test]
fn test_native_matrix_indexing() {
    let result = run_xe(
        r"
matrix = [[1.0, 2.0], [3.0, 4.0]]
print(matrix[1][0])
",
    );
    assert_eq!(result.unwrap(), "3");
}

#[test]
fn test_native_function_inference_and_call() {
    let result = run_xe(
        r"
fun double(n):
    return n * 2

fun quadruple(n):
    return double(double(n))

print(quadruple(5))
",
    );
    assert_eq!(result.unwrap(), "20");
}

#[test]
fn test_string_concatenation_with_coercion() {
    let result = run_xe(
        r#"
name = "World"
print("Hello " + name + "!")
"#,
    );
    assert_eq!(result.unwrap(), "Hello World!");
}

#[test]
fn test_large_numeric_loop_performance_correctness() {
    let result = run_xe(
        r"
total = 0
repeat 100 times:
    total = total + 1
print(total)
",
    );
    assert_eq!(result.unwrap(), "100");
}

#[test]
fn wrong_types_are_found_before_the_program_runs() {
    let point = "struct Point:\n    x: int\n    y: int = 0\n";
    let area = "fun area(w: int, h: int) -> int:\n    return w * h\n";
    let cases = [
        ("x: int = \"five\"\n".to_string(), "'x' must be int, got text", "line 1, column 10"),
        ("x: int = 2.5\n".to_string(), "'x' must be int, got 2.5", "line 1"),
        ("x: text = none\n".to_string(), "'x' must be text, got none", "line 1"),
        ("x: int = 1\nx = \"a\"\n".to_string(), "'x' must be int, got text", "line 2, column 5"),
        ("x = 1\nx: text = \"a\"\n".to_string(), "'x' must be text, got number", "line 1"),
        ("x: int = 1\nx: text = \"a\"\n".to_string(), "'x' already has the type int", "line 2"),
        ("x: int or none = \"a\"\n".to_string(), "'x' must be int or none, got text", "line 1"),
        ("const X: text = 5\n".to_string(), "'X' must be text, got number", "line 1"),
        ("x: str = \"a\"\n".to_string(), "unknown type 'str'; use 'text'", "line 1, column 4"),
        ("x: Thing = 1\n".to_string(), "unknown type 'Thing'", "line 1, column 4"),
        ("x: int\n".to_string(), "'x' needs a value, like 'x: int = ...'", "line 1"),
        ("x: list[int] = [1, \"a\"]\n".to_string(), "the item at index 1 of 'x' must be int, got text", "line 1, column 20"),
        ("x: list[int] = \"a\"\n".to_string(), "'x' must be list[int], got text", "line 1"),
        ("x: list[int] = [1]\ny: list[text] = x\n".to_string(), "'y' must be list[text], got list[int]", "line 2"),
        ("x: list[int] = [1]\nx.append(\"a\")\n".to_string(), "an item of 'x' must be int, got text", "line 2, column 10"),
        ("x: list[int] = [1]\nx.insert(0, \"a\")\n".to_string(), "an item of 'x' must be int, got text", "line 2"),
        ("x: list[int] = [1]\nx[0] = \"a\"\n".to_string(), "an item of 'x' must be int, got text", "line 2"),
        ("x: list[int] = [1]\nprint(x[0] - \"a\")\n".to_string(), "operator '-' is not defined for number and text", "line 2"),
        ("x: list[int] = [1]\nfor n in x:\n    print(n - \"a\")\n".to_string(), "operator '-' is not defined for number and text", "line 3"),
        ("x: set[int] = {1}\nx.add(\"a\")\n".to_string(), "an item of 'x' must be int, got text", "line 2"),
        ("m: map[text, int] = {1: 2}\n".to_string(), "a key of 'm' must be text, got number", "line 1"),
        ("m: map[text, int] = {\"a\": \"b\"}\n".to_string(), "a value of 'm' must be int, got text", "line 1"),
        ("m: map[text, int] = {}\nm[5] = 1\n".to_string(), "a key of 'm' must be text, got number", "line 2"),
        ("m: map[text, int] = {}\nprint(m[5])\n".to_string(), "a key of 'm' must be text, got number", "line 2"),
        ("m: map[text, int] = {}\nfor k, v in m.items():\n    print(k - v)\n".to_string(), "operator '-' is not defined for text and number", "line 3"),
        ("x: list[list[int]] = [[1], [\"a\"]]\n".to_string(), "the item at index 0 of the item at index 1 of 'x' must be int", "line 1"),
        ("fun f(x: list[int]):\n    return x\nf([\"a\"])\n".to_string(), "the item at index 0 of parameter 'x' of 'f' must be int", "line 3"),
        ("fun f(x: list[int] = [\"a\"]):\n    return x\nf()\n".to_string(), "the item at index 0 of parameter 'x' of 'f' must be int", "line 1"),
        ("fun f() -> list[int]:\n    return [\"a\"]\nf()\n".to_string(), "the item at index 0 of the result of 'f' must be int", "line 2"),
        ("struct P:\n    v: list[int]\np = P([1])\np.v.append(\"s\")\n".to_string(), "an item of 'p.v' must be int, got text", "line 4"),
        ("x: list[] = []\n".to_string(), "a list needs one type for its items, like list[int]", "line 1"),
        ("x: map[text] = {}\n".to_string(), "a map needs a type for its keys and one for its values, like map[text, int]", "line 1"),
        ("x: text[int] = \"a\"\n".to_string(), "'text' has no items", "line 1"),
        ("x: list[integer] = []\n".to_string(), "unknown type 'integer'; use 'int'", "line 1, column 9"),
        ("x: list[int = []\n".to_string(), "expected ']'", "line 1"),
        ("x: 5 = 1\n".to_string(), "expected a type, like int, text or list", "line 1"),
        (format!("{area}print(area(\"3\", 4))\n"), "parameter 'w' of 'area' must be int, got text", "line 3, column 12"),
        (format!("{area}print(area(h = true, w = 4))\n"), "parameter 'h' of 'area' must be int, got boolean", "line 3"),
        ("fun f(n: int = \"a\"):\n    return n\nf()\n".to_string(), "parameter 'n' of 'f' must be int, got text", "line 1"),
        ("fun f() -> text:\n    return 5\nf()\n".to_string(), "the result of 'f' must be text, got number", "line 2"),
        ("fun f() -> text:\n    return\nf()\n".to_string(), "the result of 'f' must be text, got none", "line 2"),
        ("fun f(n: int):\n    n = \"a\"\nf(1)\n".to_string(), "'n' must be int, got text", "line 2"),
        ("fun f():\n    fun g() -> int:\n        return \"a\"\n    return g()\nf()\n".to_string(), "the result of 'f.g' must be int, got text", "line 3"),
        ("n = 0\nfun f():\n    global n\n    n: int = 5\nf()\n".to_string(), "'n' already exists without a type", "line 4"),
        (format!("{point}Point(\"a\")\n"), "field 'x' of 'Point' must be int, got text", "line 4"),
        (format!("{point}p = Point(1)\np.y = \"a\"\n"), "field 'y' of 'Point' must be int, got text", "line 5"),
        ("enum E:\n    A(n: int)\nE.A(\"x\")\n".to_string(), "field 'n' of 'E.A' must be int, got text", "line 3"),
    ];
    for (source, message, place) in cases {
        let error = run_xe(&source).expect_err(&source);
        assert!(error.contains(message), "{source}\n{error}");
        assert!(error.contains(place), "{source}\n{error}");
        assert!(!error.contains("Runtime error"), "{source}\n{error}");
    }
}

#[test]
fn types_can_name_structs_from_anywhere() {
    let dir = std::env::temp_dir().join(format!("xe_test_types_{}", get_unique_id()));
    fs::create_dir_all(&dir).unwrap();
    fs::write(
        dir.join("shapes.xe"),
        "struct Box:\n    side: int\n    struct Lid:\n        size: int\nenum Color:\n    Red\n    Green\nlimit: int = 5\n",
    )
    .unwrap();
    let main = "import shapes\nfrom shapes import Box, Color as Tint\nfun a(b: Box, c: Tint = Tint.Red) -> int:\n    return b.side\nfun b(b: shapes.Box, l: shapes.Box.Lid) -> int:\n    return b.side + l.size\nprint(a(Box(4)), b(shapes.Box(3), Box.Lid(2)))\nfun local():\n    struct Inner:\n        v: int\n        next: Inner or none = none\n        fun add(self, other: Inner) -> Inner:\n            return Inner(self.v + other.v, self)\n    first: Inner = Inner(1)\n    return first.add(Inner(5))\nprint(local())\nshapes.limit = 6\nprint(shapes.limit)\n";
    let file = dir.join("main.xe");
    let run = |source: &str| {
        fs::write(&file, source).unwrap();
        let output = xe_command().arg("run").arg(&file).output().unwrap();
        (
            String::from_utf8_lossy(&output.stdout).to_string(),
            String::from_utf8_lossy(&output.stderr).to_string(),
        )
    };
    let (output, errors) = run(main);
    assert_eq!(output, "4 5\nInner { v: 6, next: Inner { v: 1, next: none } }\n6\n", "{errors}");
    let (_, errors) = run(&format!("{main}shapes.limit = \"a\"\n"));
    assert!(errors.contains("'shapes.limit' must be int, got text") || errors.contains("'limit' must be int, got text"), "{errors}");
    let (_, errors) = run(&format!("{main}x: shapes.Nope = 1\n"));
    assert!(errors.contains("does not export 'Nope'"), "{errors}");
    fs::remove_dir_all(&dir).unwrap();
}

#[test]
fn indentation_mistakes_say_what_is_wrong() {
    let cases = [
        ("if true:\nprint(1)\n", "expected an indented block after ':'; put spaces in front", "line 2, column 1"),
        ("while true:\n", "expected an indented block after ':', but the file ends here", "line 2"),
        ("x = 1\n    y = 2\n", "this line is indented more than the line above it", "line 2"),
        ("if true:\n    print(1)\n      print(2)\n", "this line is indented more than the line above it", "line 3"),
        ("if true:\n        print(1)\n    print(2)\n", "invalid indentation: this line is indented by 4, but the blocks around it by 0 or 8", "line 3"),
        ("if true:\n    print(1)\n\tprint(2)\n", "this line starts with tabs, but the block around it with spaces; run 'xe fmt'", "line 3"),
        ("if true:\n\tif true:\n        print(2)\n", "this line starts with spaces, but the block around it with tabs", "line 3"),
        ("if true {\n    print(1)\n}\n", "expected ':' instead of '{'", "line 1, column 9"),
        ("fun f() {\n    return 1\n}\n", "expected ':' instead of '{'", "line 1, column 9"),
        ("if true:\n    print(1)\n}\n", "unexpected '}'; a block ends where the indentation ends", "line 3"),
        ("if true:\n{\n    print(1)\n}\n", "the lines of a block are indented, without braces", "line 2"),
    ];
    for (source, message, place) in cases {
        let error = compile_error(source).expect(source);
        assert!(error.contains(message), "{source}\n{error}");
        assert!(error.contains(place), "{source}\n{error}");
    }
    let tabs = "fun f():\n\tif true:\n\t\treturn 1\nfun g():\n    # note\n\t# note\n    return [\n\t1]\nprint(f(), g())\n";
    assert_eq!(run_xe(tabs).unwrap(), "1 [1]");
}

#[test]
fn the_formatter_repairs_mixed_tabs() {
    let file = std::env::temp_dir().join(format!("xe_test_tabs_{}.xe", get_unique_id()));
    fs::write(&file, "if true:\n    print(1)\n\tprint(2)\n").unwrap();
    let output = xe_command().arg("fmt").arg(&file).output().unwrap();
    let text = fs::read_to_string(&file).unwrap();
    let _ = fs::remove_file(&file);
    assert!(output.status.success(), "{}", String::from_utf8_lossy(&output.stderr));
    assert_eq!(text, "if true:\n    print(1)\n    print(2)\n");
}

#[test]
fn item_types_are_checked_while_the_program_runs() {
    let f = "fun f(x: list[int]):\n    return x\n";
    let cases = [
        (format!("{f}fun g():\n    return [1, \"b\"]\nf(g())\n"), "the item at index 1 of parameter 'x' of 'f' must be int, got text", "line 5"),
        (format!("{f}y = [f]\ny[0]([1, 2.5])\n"), "the item at index 1 of parameter 'x' of 'f' must be int, got 2.5", "line 4"),
        (format!("{f}fun g():\n    return [1.0, 2, 3, 4, 5, 6, 7, 8.5]\nf(g())\n"), "the item at index 7 of parameter 'x' of 'f' must be int, got 8.5", "line 5"),
        ("fun g():\n    return {\"a\": [1, none]}\nm: map[text, list[int]] = g()\n".to_string(), "the value for the key \"a\" of 'm' must be list[int], got a list with other items", "line 3"),
        ("fun g():\n    return {\"a\": 1, 2: 2}\nm: map[text, int] = g()\n".to_string(), "a key of 'm' must be text, got number", "line 3"),
        ("fun g():\n    return {1, \"a\"}\nx: set[int] = g()\n".to_string(), "an item of 'x' must be int, got text", "line 3"),
        ("fun g():\n    return [1, \"a\"]\nx: list[int] or list[text] = g()\n".to_string(), "'x' must be list[int] or list[text], got a list with other items", "line 3"),
        ("x: list[int] = [1, 2]\nx[0] += 1.5\n".to_string(), "an item of 'x' must be int, got 2.5", "line 2"),
        ("x: list[int] = [1]\ny: list = x\ny.append(\"z\")\nprint(x[1])\n".to_string(), "an item of 'x' must be int, got text", "line 4"),
        ("x: list[int] = [1]\ny: list = x\ny.append(\"z\")\nfor n in x:\n    print(n)\n".to_string(), "'n' must be int, got text", "line"),
        ("struct P:\n    v: list[int]\nfun g():\n    return [\"s\"]\nP(g())\n".to_string(), "the item at index 0 of field 'v' of 'P' must be int, got text", "line 5"),
    ];
    for (source, message, place) in cases {
        let error = run_xe(&source).expect_err(&source);
        assert!(error.contains(message), "{source}\n{error}");
        assert!(error.contains(place), "{source}\n{error}");
        assert!(error.contains("Runtime error"), "{source}\n{error}");
    }
}

#[test]
fn a_loop_variable_that_is_given_other_values_keeps_working() {
    let result = run_xe("x: list[int] = [1, 2]\nfor n in x:\n    n = n + 0.5\n    print(n)\n    n = \"done\"\n    print(n)\n");
    assert_eq!(result.unwrap(), "1.5\ndone\n2.5\ndone");
}

fn compile_error(source: &str) -> Option<String> {
    let file = std::env::temp_dir().join(format!("xe_test_none_{}.xe", get_unique_id()));
    fs::write(&file, source).unwrap();
    let output = xe_command().arg("compile").arg(&file).output().unwrap();
    let _ = fs::remove_file(&file);
    (!output.status.success()).then(|| String::from_utf8_lossy(&output.stderr).into_owned())
}

const FIND: &str = "fun find(items: list, wanted) -> int or none:\n    for i, item in enumerate(items):\n        if item == wanted:\n            return i\n";

#[test]
fn values_that_may_be_none_have_to_be_checked() {
    let cases = [
        ("x: int or none = none\nprint(x + 1)\n", "'x' may be none here; check it first, for example with 'if x != none:'", "line 2, column 7"),
        ("fun f(n: int or none = none):\n    return n * 2\nf()\n", "'n' may be none", "line 2, column 12"),
        ("fun f(n: int or none):\n    if n == none:\n        print(1)\n    return n - 1\nf(1)\n", "'n' may be none", "line 4"),
        ("fun f(n: int or none):\n    if n != none or true:\n        return -n\nf(1)\n", "'n' may be none", "line 3"),
        ("fun f(n: int or none):\n    return n > 0 and n != none\nf(1)\n", "'n' may be none", "line 2"),
        ("fun f(n: int or none):\n    n += 1\nf(1)\n", "'n' may be none", "line 2"),
        ("fun f(t: text or none):\n    return t[0]\nf(\"a\")\n", "'t' may be none", "line 2"),
        ("fun f(t: text or none):\n    return length(t)\nf(\"a\")\n", "'t' may be none", "line 2"),
        ("fun f(t: text or none):\n    return t.upper()\nf(\"a\")\n", "'t' may be none", "line 2"),
        ("fun f(l: list or none):\n    for x in l:\n        print(x)\nf([])\n", "'l' may be none", "line 2"),
        ("fun f(l: list or none):\n    return [x for x in l]\nf([])\n", "'l' may be none", "line 2"),
        ("fun f(g: function or none):\n    return g(1)\nf(none)\n", "'g' may be none", "line 2"),
        ("fun f(n: int or none):\n    return lambda: n + 1\nf(1)\n", "'n' may be none", "line 2"),
        ("struct P:\n    x\nfun f(p: P or none):\n    return p.x\nf(P(1))\n", "'p' may be none", "line 4"),
        ("struct P:\n    x\nfun f(p: P or none):\n    p.x = 1\nf(P(1))\n", "'p' may be none", "line 4"),
        ("struct P:\n    x\n    fun m(self, n: int or none):\n        return self.x + n * 2\nP(1).m(2)\n", "'n' may be none", "line 4"),
        ("struct N:\n    v\n    next: N or none = none\nfun f(n: N):\n    m: N or none = n.next\n    return m.v\nf(N(1))\n", "'m' may be none", "line 6"),
        ("fun g(n: int):\n    return n\nfun f(n: int or none):\n    return g(n)\nf(1)\n", "'n' may be none", "line 4"),
        ("fun g(a, n: int = 1):\n    return n\nfun f(n: int or none):\n    return g(1, n = n)\nf(1)\n", "'n' may be none", "line 4"),
        ("fun f(n: int or none) -> int:\n    return n\nf(1)\n", "'n' may be none", "line 2"),
        ("fun f(n: int or none):\n    m: int = n\nf(1)\n", "'n' may be none", "line 2"),
        ("limit: int or none = none\nfun f():\n    return limit + 1\nprint(f())\n", "'limit' may be none", "line 3"),
        ("fun f(n: int or none):\n    while n != none:\n        n = none\n    return n + 1\nf(1)\n", "'n' may be none", "line 4"),
        ("fun f(items):\n    best: int or none = none\n    for i in items:\n        best = 1\n    return best + 1\nf([1])\n", "'best' may be none", "line 5"),
        ("fun f(items):\n    best: int or none = 1\n    for i in items:\n        print(best + 1)\n        best = none\nf([1])\n", "'best' may be none", "line 4"),
        ("fun f(n: int or none):\n    match n:\n        case 1:\n            return n + 1\n        case other:\n            return other + 1\nf(1)\n", "'other' may be none", "line 6"),
        ("m = {}\nx: int or none = get(m, 1)\nprint(x + 1)\n", "'x' may be none", "line 3"),
        ("fun f(i: int or none):\n    return [10][i]\nf(0)\n", "'i' may be none", "line 2"),
        ("fun f(l: list, i: int or none):\n    l[i] = 1\nf([1], 0)\n", "'i' may be none", "line 2"),
        ("fun f(l, i: int or none):\n    return l[1:i]\nf([1], 0)\n", "'i' may be none", "line 2"),
        ("fun f():\n    n: int or none = 1\n    g = lambda: n + 1\n    n = none\n    return g()\nf()\n", "'g' uses 'n', which may be none here", "line 5"),
        ("fun f():\n    n: int or none = 1\n    fun g():\n        return n + 1\n    n = none\n    return g()\nf()\n", "uses 'n', which may be none here", "line 6"),
        ("struct S:\n    v = 0\n    fun maybe(self) -> int or none:\n        return none\nx = S().maybe()\nprint(x + 1)\n", "'x' may be none", "line 6"),
        ("struct S:\n    v = 0\n    fun add_to(self, n: int):\n        return n\nfun f(n: int or none):\n    return S().add_to(n)\nf(1)\n", "'n' may be none", "line 6"),
        ("fun twice(n: int) -> int:\n    return n * 2\nfun f(n: int or none):\n    return n.twice()\nf(1)\n", "'n' may be none", "line 4"),
        ("x: list[int or none] = [1, none]\nfor n in x:\n    print(n + 1)\n", "'n' may be none", "line 3"),
        ("m: map[text, int or none] = {\"a\": none}\nfor k, v in m.items():\n    print(v + 1)\n", "'v' may be none", "line 3"),
        ("x: list[int or none] = [1, none]\nn: int or none = x[1]\nprint(n + 1)\n", "'n' may be none", "line 3"),
        ("fun f(l: list[int] or none):\n    return l[0]\nf([1])\n", "'l' may be none", "line 2"),
        ("fun f(sep: text or none):\n    return split(\"a,b\", sep)\nf(\",\")\n", "'sep' may be none", "line 2"),
        ("fun f(t: text or none):\n    write_file(\"x\", t)\nif false:\n    f(\"a\")\n", "'t' may be none", "line 2"),
        ("x: int or none = none\nfun noop():\n    global x\nnoop()\nprint(x + 1)\n", "'x' may be none", "line 5"),
        ("fun f(n: int or none):\n    if n in [1, none]:\n        return n + 1\nf(1)\n", "'n' may be none", "line 3"),
        ("fun f(n: int or none):\n    try:\n        return 0\n    finally:\n        print(n + 1)\nf(1)\n", "'n' may be none", "line 5"),
        ("fun f():\n    n: int or none = 1\n    try:\n        n = none\n        error(\"stop\")\n    catch e:\n        return n + 1\nf()\n", "'n' may be none", "line 7"),
    ];
    for (source, message, place) in cases {
        let error = compile_error(source).unwrap_or_else(|| panic!("compiled:\n{source}"));
        assert!(error.contains(message), "{source}\n{error}");
        assert!(error.contains(place), "{source}\n{error}");
    }
    let calls = [
        ("print(find([1], 2) + 1)\n", "'find()' may give none here; keep the result in a variable and check it first"),
        ("spot = find([1], 2)\nprint(spot + 1)\n", "'spot' may be none"),
        ("spot = find([1], 2) if true else 5\nprint([4][0], spot * 2)\n", "'spot' may be none"),
    ];
    for (source, message) in calls {
        let error = compile_error(&format!("{FIND}{source}")).unwrap_or_else(|| panic!("compiled:\n{source}"));
        assert!(error.contains(message), "{source}\n{error}");
    }
    let names: Vec<String> = (0..=30).map(|n| format!("x{n}")).collect();
    let start: String = names.iter().map(|name| format!("    {name}: int or none = 0\n")).collect();
    let moves: String = names.windows(2).map(|pair| format!("        {} = {}\n", pair[0], pair[1])).collect();
    let chain = format!("fun f(n: int or none):\n{start}    repeat 40 times:\n        print(x0 + 1)\n{moves}        x30 = n\nf(1)\n");
    assert!(compile_error(&chain).is_some_and(|error| error.contains("'x0' may be none")));
    let error = compile_error("fun f(a: int or none, b: int or none):\n    print(a + 1, a + 2)\n    return b + 1\nf(1, 2)\n").unwrap();
    assert_eq!((error.matches("'a' may").count(), error.matches("'b' may").count()), (1, 1), "{error}");
}

#[test]
fn checked_values_can_be_used() {
    let bodies = [
        "    if n != none:\n        return n + 1\n",
        "    if n == none:\n        return 0\n    return n + 1\n",
        "    if n == none:\n        error(\"missing\")\n    return n + 1\n",
        "    if n == none:\n        n = 5\n    return n + 1\n",
        "    if not n:\n        return 0\n    return n + 1\n",
        "    if n:\n        return n + 1\n",
        "    if n != none and n > 2:\n        return n\n",
        "    if n == none or n > 2:\n        return 0\n    return n + 1\n",
        "    if not (n == none or n > 2):\n        return n + 1\n",
        "    if type(n) == \"number\":\n        return n + 1\n",
        "    if type(n) == \"none\":\n        return 0\n    return n + 1\n",
        "    if n == 4:\n        return n + 1\n",
        "    assert(n != none, \"missing\")\n    return n + 1\n",
        "    return n + 1 if n != none else 0\n",
        "    return [n + x for x in [1, 2] if n != none]\n",
        "    while n != none:\n        n = n - 1\n        if n < 0:\n            n = none\n",
        "    while true:\n        if n != none:\n            break\n        n = 5\n    return n + 1\n",
        "    for x in [1, 2]:\n        if n == none:\n            continue\n        print(n + x)\n",
        "    match n:\n        case none:\n            return 0\n        case other:\n            return other + n\n",
        "    match n:\n        case 1 | 2:\n            return n + 1\n",
        "    try:\n        if n == none:\n            return 0\n    catch e:\n        return 1\n    return n + 1\n",
        "    if n != none:\n        double = lambda: n * 2\n        return double()\n",
        "    if n != none:\n        fun more(k: int = 1):\n            return n + k\n        return more()\n",
        "    m: int or none = 3\n    return m + 1\n",
        "    m: int or none = none\n    m = 3\n    return m + 1\n",
        "    return [n, n == none, type(n), f\"{n}\", \"n: \" + n, n or false, convert(n, \"text\")]\n",
        "    print(n)\n    items = []\n    append(items, n)\n    return {\"n\": n, n: 1}\n",
        "    seen = {}\n    x = get(seen, 1)\n    y = none\n    if n == none:\n        y = 2\n    return y + 1\n",
        "    n = [1][0]\n    return n + 1\n",
        "    if n != none:\n        return n + 1\n    n = 5\n    return n + 1\n",
    ];
    for body in bodies {
        let source = format!("fun f(n: int or none = none):\n{body}f()\nf(3)\n");
        if let Some(error) = compile_error(&source) {
            panic!("{source}\n{error}");
        }
    }
    let mut nested = "x: int or none = 0\n".to_string();
    for depth in 0..40 {
        nested.push_str(&format!("{}repeat 1 times:\n", "    ".repeat(depth)));
    }
    nested.push_str(&format!("{}x = 1\nprint(x + 1)\n", "    ".repeat(40)));
    let started = std::time::Instant::now();
    assert_eq!(compile_error(&nested), None);
    assert!(started.elapsed().as_secs() < 10);
    let programs = [
        "fun f():\n    n: int or none = 1\n    g = lambda: n + 1\n    x = g()\n    n = none\n    return [x, n]\nprint(f())\n",
        "fun f(n: int or none):\n    m = {none: 1}\n    m[n] = 2\n    if n in [1, 2]:\n        return m[n] + n\n    return m\nprint(f(none))\n",
        "fun f(p):\n    h: int or none = none\n    try:\n        h = p\n        return 1\n    catch e:\n        h = 0\n    finally:\n        if h != none:\n            print(h + 1)\n    return h + 1\nprint(f(1))\n",
        "struct B:\n    v = 0\n    fun get(self, n: int or none):\n        return n\n    fun put(self, n: int or none = none) -> B:\n        return self\nfun f(n: int or none):\n    return [B().get(n), B().put(n).v]\nprint(f(none))\n",
        "fun f(n: int or none):\n    for i in range(3):\n        while true:\n            if n == none:\n                n = i\n            else:\n                break\n        print(n + i)\n        n = none\nf(none)\n",
        "cache: map or none = none\nfun load():\n    global cache\n    cache = {1: 2}\nfun ready():\n    load()\nfun f():\n    if cache == none:\n        ready()\n    return cache[1]\nprint(f())\n",
        "struct N:\n    v\n    next: N or none = none\nn: N or none = N(1, N(2))\nwhile n != none:\n    print(n.v)\n    n = n.next\n",
        "x: any = none\nprint(x == none)\ny = none\nprint([y][0] == none)\nfun f(a):\n    return a + 1\nprint(f(1))\n",
        "fun f(n: int or none, m: int or none = none) -> int or none:\n    return n\nprint(f(none), f(f(2)))\n",
        "x: int or none = none\ntry:\n    x = 5\n    print(x + 1)\ncatch e:\n    print(e)\n",
    ];
    for source in programs {
        if let Some(error) = compile_error(source) {
            panic!("{source}\n{error}");
        }
    }
}

#[test]
fn other_names_for_a_typed_list_cannot_slip_in_wrong_items() {
    let programs = [
        ("xs: list[number] = [1]\no: list = xs\no[0] = true\nfor n in xs:\n    print(n)\n", "'n' must be number, got boolean"),
        ("xs: list[list[int]] = [[1]]\no: list = xs\no[0] = \"a\"\nfor n in xs:\n    print(n)\n", "'n' must be list[int], got text"),
        ("xs: list[list[int]] = [[1]]\no: list = xs\no[0] = \"a\"\nprint([n for n in xs])\n", "'n' must be list[int], got text"),
        ("xs: list[list[int]] = [[1]]\no: list = xs\no[0] = \"a\"\nprint(xs[0])\n", "an item of 'xs' must be list[int], got text"),
        ("xs: list[int] = [1]\no: list = xs\no[0] = \"a\"\nxs[0] += 1\n", "an item of 'xs' must be int, got text"),
        ("xs: list[int] = [1]\no: list = xs\no[0] = 1.5\nxs[0] += 1\n", "an item of 'xs' must be int, got 2.5"),
        ("xs: list[int] = [1]\no: list = xs\no[0] = \"a\"\nfor n in xs:\n    print(n)\n    n = \"b\"\n", "'n' must be int, got text"),
        ("enum E:\n    A(xs: list[int])\ne = E.A([1])\no: list = e.xs\no[0] = \"a\"\nprint(e.xs[0])\n", "an item of 'e.xs' must be int, got text"),
        ("m: map[text, int] = {\"k\": 1}\no: map = m\no[\"k\"] = \"a\"\nm[\"k\"] += 1\n", "a value of 'm' must be int, got text"),
    ];
    for (source, message) in programs {
        let error = run_xe(source).unwrap_err();
        assert!(error.contains(message), "{source}\n{error}");
    }
}

#[test]
fn loops_know_which_items_may_be_none() {
    let start = "xs: list[int or none] = [1, none]\n";
    let rejected = [
        "for i, n in enumerate(xs):\n    print(n + 1)\n",
        "for a, n in zip([1, 2], xs):\n    print(n + 1)\n",
        "print([n + 1 for n in xs])\n",
        "rows: list[list[int or none]] = [xs]\nfor row in rows:\n    for n in row:\n        print(n + 1)\n",
        "rows: list[list[int or none]] = [xs]\nn: int or none = rows[0][0]\nprint(n + 1)\n",
        "for n in xs[1:]:\n    print(n + 1)\n",
        "fun f(ys: list[int or none] or none):\n    if ys != none:\n        for n in ys:\n            print(n + 1)\nf(xs)\n",
    ];
    for body in rejected {
        let source = format!("{start}{body}");
        let error = compile_error(&source).unwrap_or_else(|| panic!("{source}"));
        assert!(error.contains("'n' may be none here"), "{source}\n{error}");
    }
    let accepted = [
        "fun f():\n    n: int = 5\n    for n in xs:\n        print(n)\n    print(n + 1)\nf()\n",
        "print([n + 1 for n in xs if n != none])\n",
        "fun f():\n    row: list[int or none] = [none]\n    rows: list[list[int]] = [[1]]\n    for row in rows:\n        for n in row:\n            print(n + 1)\nf()\n",
        "fun f():\n    ys: list[int or none] = [none]\n    print([n + 1 for ys in [[1]] for n in ys])\n    g = lambda ys: [n + 1 for n in ys]\n    print(g([1]))\nf()\n",
        "fun f():\n    enumerate = lambda unused: [[0, 1]]\n    for i, n in enumerate(xs):\n        print(n + 1)\nf()\n",
        "for i, n in enumerate(xs):\n    if n != none:\n        print(i + n)\n",
    ];
    for body in accepted {
        let source = format!("{start}{body}");
        assert_eq!(compile_error(&source), None, "{source}");
    }
    let error = compile_error("enum E:\n    A(xs: list[int])\ne = E.A([1])\ne.xs.append(\"b\")\n");
    assert!(error.is_some_and(|error| error.contains("an item of 'e.xs' must be int, got text")));
    let source = "fun f(n: int or none):\n    for n in [1]:\n        print(n)\n    return n + 1\nf(none)\n";
    assert!(compile_error(source).is_some_and(|error| error.contains("'n' may be none here")));
}

#[test]
fn item_types_reach_through_nested_fields_and_joined_types() {
    let start = "struct Leaf:\n    xs: list[int]\nstruct Inner:\n    leaf: Leaf\n    ages: map[text, int] = {}\nstruct Outer:\n    inner: Inner\np = Outer(Inner(Leaf([1])))\nmixed: list[int] or list[text] = [1]\n";
    let rejected = [
        ("p.inner.leaf.xs.append(\"b\")", "an item of 'p.inner.leaf.xs' must be int, got text"),
        ("p.inner.ages[\"a\"] = \"b\"", "a value of 'p.inner.ages' must be int, got text"),
        ("mixed.append(true)", "an item of 'mixed' must be int or text, got boolean"),
    ];
    for (line, message) in rejected {
        let error = compile_error(&format!("{start}{line}\n"));
        assert!(error.as_ref().is_some_and(|error| error.contains(message)), "{line}\n{error:?}");
    }
    let accepted = "p.inner.leaf.xs.append(2)\np.inner.ages[\"a\"] = 4\nmixed.append(\"two\")\nprint(sum(p.inner.leaf.xs), p.inner.ages.a + 1, mixed)\nfor x in mixed:\n    print(x)\n";
    assert_eq!(run_xe(&format!("{start}{accepted}")).unwrap(), "3 5 [1, \"two\"]\n1\ntwo");
}
