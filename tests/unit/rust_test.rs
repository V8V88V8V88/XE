mod support;
use support::{error_of, output_of, scratch_dir};

use std::fs;
use std::path::Path;
use std::process::Command;

const COUNTER: &str = "rust:\n    use std::collections::HashMap;\n\n    fn counted(text: &str) -> HashMap<&str, i64> {\n        let mut counts = HashMap::new();\n        for word in text.split_whitespace() {\n            *counts.entry(word).or_insert(0) += 1;\n        }\n        counts\n    }\n\n";

fn xe(arguments: &[&str], folder: &Path) -> (bool, String, String) {
    let output = Command::new(env!("CARGO_BIN_EXE_xe"))
        .args(arguments)
        .current_dir(folder)
        .env("XE_CACHE_DIR", std::env::temp_dir().join("xe_test_cache"))
        .output()
        .expect("start xe");
    let text = |bytes: &[u8]| String::from_utf8_lossy(bytes).replace("\r\n", "\n");
    (output.status.success(), text(&output.stdout), text(&output.stderr))
}

#[test]
fn rust_functions_take_and_give_xe_values() {
    let source = format!(
        "{COUNTER}{}",
        r#"rust fun count(input: text) -> map[text, int]:
    counted(&input).into_iter().map(|(word, count)| (word.to_string(), count)).collect()

rust fun repeated(input: text, count: int = 2) -> text:
    // a { brace and a " quote
    let mut out = String::new();

    for _ in 0..count {
        out += &input;
    }
    out

rust fun total(numbers: list[int]) -> int: numbers.iter().sum() // on one line
rust fun half(x: float) -> float or none:
    if x == 0.0 {
        return Ok(None);
    }
    Some(x / 2.0)
rust fun negative(flag: boolean, things: set[int]) -> set[int]:
    if flag { things.iter().map(|n| -n).collect() } else { things }
rust fun gaps(items: list[text or none]) -> list[int or none]:
    items.iter().map(|item| item.as_ref().map(|text| text.len() as i64)).collect()
rust fun nothing(x: number):
    let _ = x;

print(count("a b a"), repeated("yo"), repeated(count=3, input="k"))
print(total([1, 2, 3]), total([]), half(0), half(5))
print(negative(true, set([1, 2])), gaps(["abc", none]), nothing(1))
f = repeated
print(f("z"), [total([n, n]) for n in [1, 2]], f"{total([4])}", "m".repeated())
"#
    );
    assert_eq!(
        output_of(&source),
        "{\"a\": 2, \"b\": 1} yoyo kkk\n6 0 none 2.5\n{-2, -1} [3, none] none\nzz [2, 4] 4 mm\n"
    );
}

#[test]
fn any_arrives_as_a_value() {
    let source = r#"rust fun describe(value: any) -> text:
    match value {
        Value::None => "none".to_string(),
        Value::Int(n) => format!("int {n}"),
        Value::Float(n) => format!("float {n}"),
        Value::Text(t) => format!("text {t}"),
        Value::List(items) => format!("list of {}", items.len()),
        Value::Map(map) => format!("map with {:?}", map.keys().next()),
        other => format!("{other:?}"),
    }
rust fun mixed() -> list:
    vec![1.into(), "two".into(), Value::None, Value::Float(4.5), vec![true].into()]
rust fun same(value: int or text) -> any: value

for value in [none, 3, 2.5, "x", [1, 2], {"k": 1}, true]:
    print(describe(value))
print(mixed(), same(4), same("t"))
endless = []
append(endless, endless)
for bad in [endless, print]:
    try:
        describe(bad)
    catch e:
        print(e)
"#;
    assert_eq!(
        output_of(source),
        "none\nint 3\nfloat 2.5\ntext x\nlist of 2\nmap with Some(Text(\"k\"))\nBoolean(true)\n[1, \"two\", none, 4.5, [true]] 4 t\na value that is nested too deeply, or contains itself, cannot be passed to Rust\na function cannot be passed to Rust\n"
    );
}

#[test]
fn failures_in_rust_are_xe_errors() {
    let source = r#"rust fun parsed(input: text) -> int:
    input.parse::<i64>()?

rust fun item(items: list[int], at: int) -> int:
    let at = at as usize;

    items[at]

for work in [lambda: parsed("x"), lambda: item([1], 4)]:
    try:
        work()
    catch e:
        print(e)
    finally:
        print("-")
"#;
    assert_eq!(
        output_of(source),
        "invalid digit found in string\n-\nindex out of bounds: the len is 1 but the index is 4\n-\n"
    );
    let error = error_of(&format!("{source}item([1], 9)\n"));
    assert!(error.contains("at line 7: index out of bounds") && error.contains("\n    items[at]"), "{error}");
    let error = error_of(&format!("{source}parsed(\"x\")\n"));
    assert!(error.contains("at line 16: invalid digit") && error.contains("parsed(\"x\")"), "{error}");
}

#[test]
fn mistakes_in_rust_code_name_the_line_of_the_xe_file() {
    let error = error_of("x = 1\n\nrust fun bad(a: int) -> text:\n    let b = a + 1;\n    b\n\nprint(bad(1))\n");
    assert!(error.starts_with("Error in the Rust code:\nerror[E0308]: mismatched types"), "{error}");
    assert!(error.contains("input.xe:5:5") && error.contains("5 |     b\n"), "{error}");
    assert!(!error.contains("aborting") && !error.contains("xe_rust_"), "{error}");
    let error = error_of("rust fun f() -> int:\n    shapes::count()\nprint(f())\n");
    assert!(error.contains("If 'shapes' is a library, add it to xe.toml:\n\n[rust]\nshapes = \"*\""), "{error}");
}

#[test]
fn wrong_headers_are_explained() {
    let cases = [
        ("rust fun f(a) -> int:\n    1\n", "parameter 'a' of a 'rust fun' needs a type, like 'a: int'"),
        ("rust fun f(*a) -> int:\n    1\n", "a 'rust fun' cannot have a '*' parameter"),
        ("rust fun f() -> int:\nprint(1)\n", "expected Rust code after 'rust fun'; put spaces in front of its lines"),
        ("fun g():\n    rust fun f() -> int: 1\n", "'rust fun' can only be used at the top level of a file"),
        ("fun g():\n    rust:\n        fn f() {}\n", "'rust:' can only be used at the top level of a file"),
        ("struct S:\n    x\n    rust fun f() -> int: 1\n", "'rust fun' can only be used at the top level of a file"),
        ("rust fun f(self: int) -> int: 1\n", "'self' cannot be used as a name in a 'rust fun'"),
        ("struct P:\n    x\nrust fun f(a: P):\n    1\n", "'P' cannot be passed to or from Rust"),
        ("rust fun f(a: function):\n    1\n", "a function cannot be passed to or from Rust"),
        ("rust fun f(a: set[float]):\n    1\n", "float keys and set items cannot be passed to Rust"),
        ("rust fun f(a: int) -> int: a\nprint(f(\"x\"))\n", "parameter 'a' of 'f' must be int, got text"),
        ("c fun f(a: int) -> int:\n    return 1\n", "a 'c fun' has no body"),
        ("c fun f(a: string)\n", "expected a C type: int, uint"),
        ("c fun f(a: int or none)\n", "only text can be 'or none' in a 'c fun', not int"),
    ];
    for (source, message) in cases {
        let error = error_of(source);
        assert!(error.contains(message), "{source}\n{error}");
    }
}

#[test]
fn rust_and_c_stay_usable_as_names() {
    let source = "rust = 1\nc = 5\nrust: int = 3\nm = {rust: c}\nfun use(c, rust = 2):\n    return c + rust\nprint(rust, c, m, use(c), use(rust=1, c=2))\n";
    assert_eq!(output_of(source), "3 5 {3: 5} 7 3\n");
}

#[test]
fn names_that_are_rust_keywords_work() {
    let source = "rust fun loop(type: int, box: text = \"b\") -> text:\n    format!(\"{}{}\", r#type, r#box)\nprint(loop(1), loop(type=2, box=\"c\"))\n";
    assert_eq!(output_of(source), "1b 2c\n");
}

#[test]
fn tasks_run_rust_functions() {
    let source = "rust fun square(n: int) -> int:\n    if n == 7 {\n        panic!(\"seven\");\n    }\n    n * n\nprint(parallel(square, range(5)))\ntask = spawn(square, 7)\ntry:\n    wait(task)\ncatch e:\n    print(e)\n";
    assert_eq!(output_of(source), "[0, 1, 4, 9, 16]\nseven\n");
}

#[test]
fn modules_keep_their_rust_code_apart() {
    let dir = scratch_dir();
    let write = |name: &str, text: &str| fs::write(dir.join(name), text).unwrap();
    write("one.xe", "rust fun next(x: int) -> int: x + 1\n");
    write("two.xe", "rust:\n    const STEP: i64 = 100;\nrust fun next(x: int) -> int:\n    x + STEP\n    // last\n\n# a comment\nrust fun twice(x: int) -> int:\n    next(next(x)?)?\n");
    write("main.xe", "import one\nimport two as t\nfrom one import next as first\n\nprint(one.next(1), t.next(1), t.twice(1), first(9))\n\ntest \"next\":\n    assert_equal(t.next(0), 100)\n");
    assert_eq!(xe(&["run", "main.xe"], &dir), (true, "2 101 201 10\n".to_string(), String::new()));
    let (ok, output, errors) = xe(&["test", "main.xe"], &dir);
    assert!(ok && output.contains("1 passed; 0 failed"), "{output}{errors}");
    let (ok, code, _) = xe(&["compile", "main.xe"], &dir);
    assert!(ok && code.contains("mod xe_rust_0 {") && code.contains("mod xe_rust_1 {"));
    let _ = fs::remove_dir_all(&dir);
}

#[test]
fn formatting_leaves_rust_code_alone() {
    let dir = scratch_dir();
    let file = dir.join("main.xe");
    let source = "rust fun f(a: int) -> int:\n  let text = \"  x  \";   \n\n\n\n      a + 1 \n\n\n\n\nfun  g( ):\n  return f(1)   \n";
    fs::write(&file, source).unwrap();
    let (ok, _, errors) = xe(&["fmt", "main.xe"], &dir);
    assert!(ok, "{errors}");
    let wanted = "rust fun f(a: int) -> int:\n  let text = \"  x  \";   \n\n\n\n      a + 1 \n\n\nfun  g( ):\n    return f(1)\n";
    assert_eq!(fs::read_to_string(&file).unwrap(), wanted);
    assert!(xe(&["fmt", "--check", "main.xe"], &dir).0);
    let _ = fs::remove_dir_all(&dir);
}

#[test]
fn c_functions_convert_and_check_their_values() {
    let source = r#"c fun abs(n: int) -> int
c fun strlen(s: text) -> size
c fun getenv(name: text) -> text or none
c fun atof(s: text) -> double

print(abs(-5), strlen("héllo"), getenv("XE_SURELY_NOT_SET"), atof("2.5"))
for work in [lambda: abs(3000000000), lambda: strlen("a\0b")]:
    try:
        work()
    catch e:
        print(e)
"#;
    assert_eq!(
        output_of(source),
        "5 6 none 2.5\nabs(): 'n' does not fit in a C int\nstrlen(): 's' has a zero byte inside, which C text cannot hold\n"
    );
}

#[test]
fn c_parameter_names_do_not_clash_with_generated_ones() {
    let source = "c fun strncmp(a1: text, a0: text, xe_c: size) -> int\nprint(strncmp(\"abX\", \"abY\", 2), strncmp(\"b\", \"a\", 1) > 0)\n";
    assert_eq!(output_of(source), "0 true\n");
}

#[test]
fn results_from_rust_fit_their_type() {
    let source = "rust fun one() -> int or text: Value::Boolean(true)\nrust fun many(ok: boolean) -> list[int or text]:\n    vec![if ok { Value::Int(1) } else { Value::Boolean(true) }]\nprint(many(true))\nfor work in [one, lambda: many(false)]:\n    try:\n        work()\n    catch TypeError as e:\n        print(e)\n";
    let output = output_of(source);
    let lines: Vec<&str> = output.lines().collect();
    assert_eq!(lines[0], "[1]");
    assert!(lines[1].contains("the result of 'one' must be int or text, got boolean"), "{output}");
    assert!(lines[2].contains("the result of 'many'") && lines.len() == 3, "{output}");
}

#[cfg(target_os = "linux")]
#[test]
fn a_rebuilt_c_library_rebuilds_the_program() {
    for rust in ["", "\n[rust]\nitoa = \"1\"\n"] {
        let dir = scratch_dir();
        let write = |name: &str, text: &str| fs::write(dir.join(name), text).unwrap();
        write("xe.toml", &format!("[project]\nname = \"still\"\n\n[c]\nlibraries = [\"still\"]\nfolders = [\".\"]\n{rust}"));
        write("main.xe", "c fun version() -> int\nc fun narrow(x: float) -> float\nprint(version(), narrow(5))\ntry:\n    narrow(1e100)\ncatch e:\n    print(e)\n");
        for version in ["1", "22"] {
            write("still.c", &format!("int version(void) {{ return {version}; }}\nfloat narrow(float x) {{ return x; }}\n"));
            for command in [vec!["cc", "-c", "still.c", "-o", "still.o"], vec!["ar", "rcs", "libstill.a", "still.o"]] {
                assert!(Command::new(command[0]).args(&command[1..]).current_dir(&dir).status().unwrap().success());
            }
            let wanted = format!("{version} 5\nnarrow(): 'x' does not fit in a C float\n");
            assert_eq!(xe(&["run"], &dir), (true, wanted, String::new()), "{rust}");
        }
        let _ = fs::remove_dir_all(&dir);
    }
}

#[cfg(target_os = "linux")]
#[test]
fn c_libraries_come_from_the_project_settings() {
    let dir = scratch_dir();
    let write = |name: &str, text: &str| fs::write(dir.join(name), text).unwrap();
    write("tiny.c", "int tiny_add(int a, int b) { return a + b; }\nconst char *tiny_name(int n) { return n == 1 ? \"one\" : 0; }\nunsigned long long tiny_big(void) { return 18446744073709551615ULL; }\nfloat tiny_half(float x) { return x / 2; }\n_Bool tiny_not(_Bool b) { return !b; }\n");
    let built = Command::new("cc").args(["-shared", "-fPIC", "-o", "libtiny.so", "tiny.c"]).current_dir(&dir).status();
    assert!(built.unwrap().success());
    write("main.xe", "c fun tiny_add(a: int, b: int = 10) -> int\nc fun tiny_name(n: int) -> text\nc fun tiny_big() -> uint64\nc fun tiny_half(x: float) -> float\nc fun tiny_not(b: boolean) -> boolean\nprint(tiny_add(1), tiny_name(1), tiny_half(5), tiny_not(true))\nfor work in [tiny_big, lambda: tiny_name(2)]:\n    try:\n        work()\n    catch e:\n        print(e)\n");
    write("xe.toml", "[project]\nname = \"tiny\"\n");
    let (ok, _, errors) = xe(&["run"], &dir);
    assert!(!ok && errors.contains("Error: the C function 'tiny_"), "{errors}");
    write("xe.toml", "[project]\nname = \"tiny\"\n\n[c]\nlibraries = [\"tiny\"]\n");
    let (ok, _, errors) = xe(&["run"], &dir);
    assert!(!ok && errors.contains("Error: the C library 'tiny' was not found"), "{errors}");
    write("xe.toml", "[project]\nname = \"tiny\"\n\n[c]\nlibraries = [\"tiny\"]\nfolders = [\".\"]\n");
    let wanted = "11 one 2.5 false\ntiny_big(): the result is too big for an int\ntiny_name() returned no text\n";
    assert_eq!(xe(&["run"], &dir), (true, wanted.to_string(), String::new()));
    let _ = fs::remove_dir_all(&dir);
}

#[test]
fn rust_libraries_come_from_the_project_settings() {
    let dir = scratch_dir();
    let write = |name: &str, text: &str| fs::write(dir.join(name), text).unwrap();
    write("xe.toml", "[project]\nname = \"numbers\"\n\n[rust]\nitoa = \"1\"\nsemver = { version = \"1\", default-features = false, features = [\"std\"] }\n");
    write("numbers.xe", "rust fun shown(n: int) -> text:\n    itoa::Buffer::new().format(n).to_string()\n\nrust fun newer(a: text, b: text) -> boolean:\n    semver::Version::parse(&a)? > semver::Version::parse(&b)?\n");
    write("main.xe", "import numbers\nprint(numbers.shown(42), numbers.newer(\"1.10.0\", \"1.9.0\"))\ntry:\n    numbers.newer(\"x\", \"1.0.0\")\ncatch e:\n    print(e)\n");
    let wanted = "42 true\nunexpected character 'x' while parsing major version number\n";
    assert_eq!(xe(&["run"], &dir), (true, wanted.to_string(), String::new()));
    let lock = fs::read_to_string(dir.join("xe.lock")).unwrap();
    assert!(lock.contains("name = \"itoa\"") && lock.contains("name = \"semver\""), "{lock}");
    assert_eq!(xe(&["run", "main.xe"], &dir), (true, wanted.to_string(), String::new()));
    assert_eq!(fs::read_to_string(dir.join("xe.lock")).unwrap(), lock);

    write("numbers.xe", "rust fun shown(n: int) -> text:\n    itoa::Buffer::new().format(n)\n\nrust fun newer(a: text, b: text) -> boolean: a > b\n");
    let (ok, _, errors) = xe(&["run"], &dir);
    assert!(!ok && errors.starts_with("Error in the Rust code:") && errors.contains("numbers.xe:2:5"), "{errors}");
    let _ = fs::remove_dir_all(&dir);
}

#[test]
fn wrong_library_settings_are_explained() {
    let dir = scratch_dir();
    fs::write(dir.join("main.xe"), "print(1)\n").unwrap();
    let cases = [
        ("[rust]\nregex = 1", "'regex' in [rust] needs a version in quotes, like \"1\""),
        ("[rust]\nregex = { path = \"../x\" }", "unknown setting 'path' for 'regex' in [rust]"),
        ("[rust]\nregex = { features = [\"a\"] }", "'regex' in [rust] needs a version, like { version = \"1\" }"),
        ("[rust]\n\"a b\" = \"1\"", "'a b' in [rust] is not a valid library name"),
        ("[c]\nlibraries = \"m\"", "'libraries' in [c] must be a list of texts, like [\"m\"]"),
        ("[c]\nlibraries = [\"-evil\"]", "'-evil' in [c] is not a valid library name"),
        ("[c]\nheaders = []", "unknown setting 'headers' in [c]; the settings are libraries, folders"),
        ("[python]", "unknown section 'python'; the sections are [project], [rust] and [c]"),
    ];
    for (settings, message) in cases {
        fs::write(dir.join("xe.toml"), format!("[project]\nname = \"p\"\n\n{settings}\n")).unwrap();
        let (ok, _, errors) = xe(&["run"], &dir);
        assert!(!ok && errors.contains(message), "{settings}\n{errors}");
    }
    let _ = fs::remove_dir_all(&dir);
}

#[test]
#[ignore = "builds SQLite and image, which takes more than a minute"]
fn the_library_example_runs() {
    let folder = Path::new(env!("CARGO_MANIFEST_DIR")).join("examples/libraries");
    let (ok, output, errors) = xe(&["run"], &folder);
    assert!(ok, "{errors}");
    let wanted = "every roll is from 1 to 6: true\nshuffled and sorted again: [\"a\", \"b\", \"c\"]\nEmma 1815 none\nDune 1965 9.5\nthe database said: no such table: shelves\nbytes from the database: [0, 255]\nthe picture is now [64, 48]\n";
    assert_eq!(output, wanted);
}
