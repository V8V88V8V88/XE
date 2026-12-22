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

#[allow(dead_code)]
fn compile_xe(source: &str) -> Result<String, String> {
    let id = get_unique_id();
    let temp_file = std::env::temp_dir().join(format!("test_input_{id}.xe"));
    fs::write(&temp_file, source).map_err(|e| e.to_string())?;

    let output = xe_command()
        .arg("compile")
        .arg(&temp_file)
        .output()
        .map_err(|e| e.to_string())?;

    let _ = fs::remove_file(&temp_file);

    if output.status.success() {
        Ok(String::from_utf8_lossy(&output.stdout).to_string())
    } else {
        Err(String::from_utf8_lossy(&output.stderr).to_string())
    }
}

fn run_xe(source: &str) -> Result<String, String> {
    run_xe_with_input(source, "")
}

fn run_xe_with_input(source: &str, input: &str) -> Result<String, String> {
    let id = get_unique_id();
    let temp_dir = std::env::temp_dir().join(format!("xe_test_{id}"));
    let _ = fs::create_dir_all(&temp_dir);

    let xe_file = temp_dir.join("input.xe");
    fs::write(&xe_file, source).map_err(|e| e.to_string())?;

    use std::io::Write;
    let mut child = xe_command()
        .arg("run")
        .arg(&xe_file)
        .stdin(std::process::Stdio::piped())
        .stdout(std::process::Stdio::piped())
        .stderr(std::process::Stdio::piped())
        .spawn()
        .map_err(|e| e.to_string())?;

    let mut stdin = child.stdin.take().expect("Failed to open stdin");
    stdin.write_all(input.as_bytes()).map_err(|e| e.to_string())?;
    drop(stdin);

    let output = child.wait_with_output().map_err(|e| e.to_string())?;

    let _ = fs::remove_dir_all(&temp_dir);

    if output.status.success() {
        Ok(String::from_utf8_lossy(&output.stdout).to_string())
    } else {
        Err(String::from_utf8_lossy(&output.stderr).to_string())
    }
}

fn compile_and_run_binary(source: &str) -> Result<String, String> {
    let id = get_unique_id();
    let temp_dir = std::env::temp_dir().join(format!("xe_compile_test_{id}"));
    let _ = fs::create_dir_all(&temp_dir);

    let xe_file = temp_dir.join("input.xe");
    fs::write(&xe_file, source).map_err(|e| e.to_string())?;

    let binary_path = if cfg!(windows) {
        temp_dir.join("program.exe")
    } else {
        temp_dir.join("program")
    };

    let compile_output = xe_command()
        .arg("compile")
        .arg(&xe_file)
        .arg("-o")
        .arg(&binary_path)
        .output()
        .map_err(|e| e.to_string())?;

    if !compile_output.status.success() {
        let _ = fs::remove_dir_all(&temp_dir);
        return Err(String::from_utf8_lossy(&compile_output.stderr).to_string());
    }

    let run_output = Command::new(&binary_path)
        .output()
        .map_err(|e| e.to_string())?;

    let _ = fs::remove_dir_all(&temp_dir);

    if run_output.status.success() {
        Ok(String::from_utf8_lossy(&run_output.stdout).to_string())
    } else {
        Err(String::from_utf8_lossy(&run_output.stderr).to_string())
    }
}

fn run_cli(args: &[&std::ffi::OsStr]) -> Result<String, String> {
    let output = xe_command()
        .args(args)
        .output()
        .map_err(|e| e.to_string())?;

    if output.status.success() {
        Ok(String::from_utf8_lossy(&output.stdout).to_string())
    } else {
        Err(String::from_utf8_lossy(&output.stderr).to_string())
    }
}

fn write_project_files(root: &std::path::Path, files: &[(&str, &str)]) -> Result<(), String> {
    for (relative_path, source) in files {
        let full_path = root.join(relative_path);
        if let Some(parent) = full_path.parent() {
            fs::create_dir_all(parent).map_err(|e| e.to_string())?;
        }
        fs::write(full_path, source).map_err(|e| e.to_string())?;
    }

    Ok(())
}

fn run_xe_project(entry_file: &str, files: &[(&str, &str)]) -> Result<String, String> {
    let id = get_unique_id();
    let temp_dir = std::env::temp_dir().join(format!("xe_project_run_{id}"));
    let _ = fs::create_dir_all(&temp_dir);
    write_project_files(&temp_dir, files)?;

    let output = xe_command()
        .arg("run")
        .arg(temp_dir.join(entry_file))
        .output()
        .map_err(|e| e.to_string())?;

    let _ = fs::remove_dir_all(&temp_dir);

    if output.status.success() {
        Ok(String::from_utf8_lossy(&output.stdout).to_string())
    } else {
        Err(String::from_utf8_lossy(&output.stderr).to_string())
    }
}

fn compile_xe_project(entry_file: &str, files: &[(&str, &str)]) -> Result<String, String> {
    let id = get_unique_id();
    let temp_dir = std::env::temp_dir().join(format!("xe_project_compile_{id}"));
    let _ = fs::create_dir_all(&temp_dir);
    write_project_files(&temp_dir, files)?;

    let output = xe_command()
        .arg("compile")
        .arg(temp_dir.join(entry_file))
        .output()
        .map_err(|e| e.to_string())?;

    let _ = fs::remove_dir_all(&temp_dir);

    if output.status.success() {
        Ok(String::from_utf8_lossy(&output.stdout).to_string())
    } else {
        Err(String::from_utf8_lossy(&output.stderr).to_string())
    }
}

fn compile_and_run_project_binary(
    entry_file: &str,
    files: &[(&str, &str)],
) -> Result<String, String> {
    let id = get_unique_id();
    let temp_dir = std::env::temp_dir().join(format!("xe_project_binary_{id}"));
    let _ = fs::create_dir_all(&temp_dir);
    write_project_files(&temp_dir, files)?;

    let binary_path = if cfg!(windows) {
        temp_dir.join("program.exe")
    } else {
        temp_dir.join("program")
    };

    let compile_output = xe_command()
        .arg("compile")
        .arg(temp_dir.join(entry_file))
        .arg("-o")
        .arg(&binary_path)
        .output()
        .map_err(|e| e.to_string())?;

    if !compile_output.status.success() {
        let _ = fs::remove_dir_all(&temp_dir);
        return Err(String::from_utf8_lossy(&compile_output.stderr).to_string());
    }

    let run_output = Command::new(&binary_path)
        .output()
        .map_err(|e| e.to_string())?;

    let _ = fs::remove_dir_all(&temp_dir);

    if run_output.status.success() {
        Ok(String::from_utf8_lossy(&run_output.stdout).to_string())
    } else {
        Err(String::from_utf8_lossy(&run_output.stderr).to_string())
    }
}

#[test]
fn test_hello_world() {
    let output = run_xe(r#"print("Hello, World!")"#).unwrap();
    assert_eq!(output.trim(), "Hello, World!");
}

#[test]
fn test_arithmetic() {
    let output = run_xe("print(10 + 20)").unwrap();
    assert_eq!(output.trim(), "30");

    let output = run_xe("print(50 - 8)").unwrap();
    assert_eq!(output.trim(), "42");

    let output = run_xe("print(6 * 7)").unwrap();
    assert_eq!(output.trim(), "42");

    let output = run_xe("print(100 / 4)").unwrap();
    assert_eq!(output.trim(), "25");

    let output = run_xe("print(-5)").unwrap();
    assert_eq!(output.trim(), "-5");
}

#[test]
fn test_variables() {
    let output = run_xe(
        r"
x = 5
y = 10
print(x + y)
",
    )
    .unwrap();
    assert_eq!(output.trim(), "15");
}

#[test]
fn test_string_concatenation() {
    let output = run_xe(r#"print("Hello" + " " + "World")"#).unwrap();
    assert_eq!(output.trim(), "Hello World");
}

#[test]
fn test_if_statement() {
    let output = run_xe(
        r#"
x = 10
if x > 5:
    print("big")
else:
    print("small")
"#,
    )
    .unwrap();
    assert_eq!(output.trim(), "big");

    let output = run_xe(
        r#"
x = 3
if x > 5:
    print("big")
else:
    print("small")
"#,
    )
    .unwrap();
    assert_eq!(output.trim(), "small");
}

#[test]
fn test_repeat_loop() {
    let output = run_xe(
        r#"
repeat 3 times:
    print("hi")
"#,
    )
    .unwrap();
    assert_eq!(output.trim(), "hi\nhi\nhi");
}

#[test]
fn test_repeat_loop_can_reassign_outer_variable() {
    let output = run_xe(
        r"
count = 0
repeat 5 times:
    count = count + 1
print(count)
",
    )
    .unwrap();
    assert_eq!(output.trim(), "5");
}

#[test]
fn test_function_definition() {
    let output = run_xe(
        r"
fun double(n):
    return n * 2

print(double(21))
",
    )
    .unwrap();
    assert_eq!(output.trim(), "42");
}

#[test]
fn test_assignment_in_if_updates_outer_scope() {
    let output = run_xe(
        r"
x = 1
if true:
    x = 2
print(x)
",
    )
    .unwrap();
    assert_eq!(output.trim(), "2");
}

#[test]
fn test_elif_chain() {
    let output = run_xe(
        r#"
score = 82

if score >= 90:
    print("A")
elif score >= 80:
    print("B")
elif score >= 70:
    print("C")
else:
    print("D")
"#,
    )
    .unwrap();
    assert_eq!(output.trim(), "B");
}

#[test]
fn test_while_loop() {
    let output = run_xe(
        r"
count = 0
total = 0

while count < 5:
    total = total + count
    count = count + 1

print(total)
",
    )
    .unwrap();
    assert_eq!(output.trim(), "10");
}

#[test]
fn test_for_loop_over_list() {
    let output = run_xe(
        r"
total = 0

for item in [1, 2, 3, 4]:
    total = total + item

print(total)
",
    )
    .unwrap();
    assert_eq!(output.trim(), "10");
}

#[test]
fn test_for_loop_over_text() {
    let output = run_xe(
        r#"
result = ""

for ch in "XE":
    result = result + ch

print(result)
"#,
    )
    .unwrap();
    assert_eq!(output.trim(), "XE");
}

#[test]
fn test_break_in_while_loop() {
    let output = run_xe(
        r"
count = 0

while true:
    count = count + 1
    if count == 3:
        break

print(count)
",
    )
    .unwrap();
    assert_eq!(output.trim(), "3");
}

#[test]
fn test_continue_in_while_loop() {
    let output = run_xe(
        r"
count = 0
total = 0

while count < 5:
    count = count + 1
    if count == 3:
        continue
    total = total + count

print(total)
",
    )
    .unwrap();
    assert_eq!(output.trim(), "12");
}

#[test]
fn test_break_and_continue_in_for_loop() {
    let output = run_xe(
        r#"
result = ""

for ch in "ABCDE":
    if ch == "B":
        continue
    if ch == "D":
        break
    result = result + ch

print(result)
"#,
    )
    .unwrap();
    assert_eq!(output.trim(), "AC");
}

#[test]
fn test_boolean_operations() {
    let output = run_xe("print(true and false)").unwrap();
    assert_eq!(output.trim(), "false");

    let output = run_xe("print(true or false)").unwrap();
    assert_eq!(output.trim(), "true");

    let output = run_xe("print(not false)").unwrap();
    assert_eq!(output.trim(), "true");
}

#[test]
fn test_list_operations() {
    let output = run_xe(
        r"
items = [1, 2, 3]
print(length(items))
",
    )
    .unwrap();
    assert_eq!(output.trim(), "3");
}

#[test]
fn test_list_concatenation() {
    let output = run_xe(
        r"
items = [1, 2]
items = items + [3, 4]
print(length(items))
for i in items:
    print(i)
",
    )
    .unwrap();
    assert_eq!(output.trim(), "4\n1\n2\n3\n4");
}

#[test]
fn test_list_concatenation_mixed() {
    let output = run_xe(
        r#"
tasks = []
tasks = tasks + ["buy milk"]
tasks = tasks + ["clean room"]
print(length(tasks))
for t in tasks:
    print(t)
"#,
    )
    .unwrap();
    assert_eq!(output.trim(), "2\nbuy milk\nclean room");
}

#[test]
fn test_type_function() {
    let output = run_xe(r"print(type(42))").unwrap();
    assert_eq!(output.trim(), "number");

    let output = run_xe(r#"print(type("hello"))"#).unwrap();
    assert_eq!(output.trim(), "text");

    let output = run_xe(r"print(type(true))").unwrap();
    assert_eq!(output.trim(), "boolean");
}

#[test]
fn test_comparison_operators() {
    let output = run_xe("print(5 == 5)").unwrap();
    assert_eq!(output.trim(), "true");

    let output = run_xe("print(5 != 3)").unwrap();
    assert_eq!(output.trim(), "true");

    let output = run_xe("print(10 >= 10)").unwrap();
    assert_eq!(output.trim(), "true");

    let output = run_xe("print(5 <= 10)").unwrap();
    assert_eq!(output.trim(), "true");
}

#[test]
fn test_undefined_variable_error() {
    let result = run_xe("print(undefined_var)");
    assert!(result.is_err());
    assert!(result.unwrap_err().contains("undefined variable"));
}

#[test]
fn test_undefined_function_error() {
    let result = run_xe("unknown_func()");
    assert!(result.is_err());
    assert!(result.unwrap_err().contains("undefined function"));
}

#[test]
fn test_loop_variable_scope_is_local() {
    let result = run_xe(
        r"
for item in [1, 2]:
    print(item)

print(item)
",
    );
    assert!(result.is_err());
    assert!(result.unwrap_err().contains("undefined variable"));
}

#[test]
fn test_variables_assigned_in_if_blocks_are_visible_after_them() {
    let result = run_xe(
        r"
if true:
    inner = 42

print(inner)
",
    );
    assert_eq!(result.unwrap(), "42\n");
}

#[test]
fn test_break_outside_loop_error() {
    let result = run_xe("break");
    assert!(result.is_err());
    assert!(result
        .unwrap_err()
        .contains("break can only be used inside a loop"));
}

#[test]
fn test_continue_outside_loop_error() {
    let result = run_xe("continue");
    assert!(result.is_err());
    assert!(result
        .unwrap_err()
        .contains("continue can only be used inside a loop"));
}

#[test]
fn test_compile_o_produces_runnable_binary() {
    let output = compile_and_run_binary(
        r"
value = 40
value = value + 2
print(value)
",
    )
    .unwrap();
    assert_eq!(output.trim(), "42");
}

#[test]
fn test_compile_without_o_prints_rust_code() {
    let rust_code = compile_xe(r#"print("Hello")"#).unwrap();
    assert!(rust_code.contains("fn main()"));
    assert!(rust_code.contains("xe_builtin_print"));
}

#[test]
fn test_runtime_error_for_invalid_number_conversion() {
    let result = run_xe(r#"print(convert("abc", "number"))"#);
    assert!(result.is_err());
    assert!(result
        .unwrap_err()
        .contains("cannot convert text 'abc' to number"));
}

#[test]
fn test_runtime_error_for_invalid_length_argument() {
    let result = run_xe("print(length(true))");
    assert!(result.is_err());
    assert!(result
        .unwrap_err()
        .contains("length() expected text, list, map, or struct, got boolean"));
}

#[test]
fn test_runtime_error_for_division_by_zero() {
    let result = run_xe("print(10 / 0)");
    assert!(result.is_err());
}

#[test]
fn test_runtime_error_for_invalid_repeat_count() {
    let result = run_xe(
        r#"
repeat 2.5 times:
    print("hi")
"#,
    );
    assert!(result.is_err());
}

#[test]
fn test_runtime_error_for_out_of_bounds_index() {
    let result = run_xe(
        r"
items = [1, 2]
print(items[5])
",
    );
    assert!(result.is_err());
}

#[test]
fn test_negative_index_counts_from_the_end() {
    let result = run_xe(
        r"
items = [1, 2, 3]
print(items[-1], items[-3])
print(items[-4])
",
    );
    let err = result.unwrap_err();
    assert!(err.contains("list index -4 out of bounds (length 3)"), "{}", err);
}

#[test]
fn test_runtime_error_for_invalid_for_iteration() {
    let result = run_xe(
        r"
for item in 42:
    print(item)
",
    );
    assert!(result.is_err());
}

#[test]
fn test_runtime_error_for_invalid_arithmetic_types() {
    let result = run_xe(r"print([1, 2] - 1)");
    assert!(result.is_err());
}

#[test]
fn test_compile_error_shows_source_snippet_and_caret() {
    let result = run_xe(
        r"
print(missing_name)
",
    );
    let error = result.unwrap_err();
    assert!(error.contains("undefined variable 'missing_name'"));
    assert!(error.contains("print(missing_name)"));
    assert!(error.contains("^"));
}

#[test]
fn test_return_outside_function_error() {
    let result = run_xe("return 1");
    assert!(result.is_err());
    assert!(result
        .unwrap_err()
        .contains("return can only be used inside a function"));
}

#[test]
fn test_duplicate_function_definition_error() {
    let result = run_xe(
        r"
fun answer():
    return 1

fun answer():
    return 2
",
    );
    assert!(result.is_err());
    assert!(result
        .unwrap_err()
        .contains("function 'answer' is already defined"));
}

#[test]
fn test_function_scope_captures_outer_variables() {
    let output = run_xe(
        r"
x = 1

fun show():
    print(x)

show()
",
    )
    .unwrap();
    assert_eq!(output.trim(), "1");
}

#[test]
fn test_compile_rejects_unknown_extra_arguments() {
    let id = get_unique_id();
    let temp_file = std::env::temp_dir().join(format!("test_input_{id}.xe"));
    fs::write(&temp_file, "print(1)\n").unwrap();

    let result = run_cli(&[
        std::ffi::OsStr::new("compile"),
        temp_file.as_os_str(),
        std::ffi::OsStr::new("unexpected"),
    ]);

    let _ = fs::remove_file(&temp_file);

    assert!(result.is_err());
    assert!(result.unwrap_err().contains("Invalid compile arguments"));
}

#[test]
fn test_install_command_copies_executable() {
    let id = get_unique_id();
    let temp_dir = std::env::temp_dir().join(format!("xe_install_test_{id}"));
    let install_dir = temp_dir.join("bin");

    let install_output = xe_command()
        .arg("install")
        .arg("--to")
        .arg(&install_dir)
        .output()
        .expect("install command should run");

    assert!(install_output.status.success());
    let install_stderr = String::from_utf8_lossy(&install_output.stderr);
    assert!(install_stderr.contains("Installed XE to"));

    let installed_binary = if cfg!(windows) {
        install_dir.join("xe.exe")
    } else {
        install_dir.join("xe")
    };

    assert!(installed_binary.exists());

    let help_output = Command::new(&installed_binary)
        .arg("help")
        .output()
        .expect("installed xe should run");

    assert!(help_output.status.success());
    let stderr = String::from_utf8_lossy(&help_output.stderr);
    assert!(stderr.contains("XE Programming Language Compiler"));

    let _ = fs::remove_dir_all(&temp_dir);
}

#[test]
fn test_from_import_across_files_runs_in_run_mode() {
    let output = run_xe_project(
        "main.xe",
        &[
            (
                "main.xe",
                r"
from math_utils import double
print(double(21))
",
            ),
            (
                "math_utils.xe",
                r"
fun double(n):
    return n * 2
",
            ),
        ],
    )
    .unwrap();

    assert_eq!(output.trim(), "42");
}

#[test]
fn test_import_binds_module_namespace() {
    let output = run_xe_project(
        "main.xe",
        &[
            (
                "main.xe",
                r"
import helpers
print(helpers.square(7))
",
            ),
            (
                "helpers.xe",
                r"
fun square(n):
    return n * n
",
            ),
        ],
    )
    .unwrap();

    assert_eq!(output.trim(), "49");
}

#[test]
fn test_imported_module_functions_can_call_their_own_imports() {
    let output = run_xe_project(
        "main.xe",
        &[
            (
                "main.xe",
                r"
from math_ops import quadruple
print(quadruple(5))
",
            ),
            (
                "math_ops.xe",
                r"
from math_utils import double

fun quadruple(n):
    return double(double(n))
",
            ),
            (
                "math_utils.xe",
                r"
fun double(n):
    return n * 2
",
            ),
        ],
    )
    .unwrap();

    assert_eq!(output.trim(), "20");
}

#[test]
fn test_module_initialization_runs_once_in_dependency_order() {
    let output = run_xe_project(
        "main.xe",
        &[
            (
                "main.xe",
                r"
from a import run_a
from b import run_b

run_a()
run_b()
",
            ),
            (
                "a.xe",
                r#"
import shared

fun run_a():
    print("A")
"#,
            ),
            (
                "b.xe",
                r#"
import shared

fun run_b():
    print("B")
"#,
            ),
            (
                "shared.xe",
                r#"
print("shared")
"#,
            ),
        ],
    )
    .unwrap();

    assert_eq!(output.trim(), "shared\nA\nB");
}

/// Runs `main.xe` from a project where `link.xe` is a symlink to `real.xe`.
#[cfg(unix)]
fn run_xe_project_with_symlink(files: &[(&str, &str)]) -> Result<String, String> {
    let id = get_unique_id();
    let temp_dir = std::env::temp_dir().join(format!("xe_project_symlink_{id}"));
    let _ = fs::create_dir_all(&temp_dir);
    write_project_files(&temp_dir, files)?;
    std::os::unix::fs::symlink("real.xe", temp_dir.join("link.xe")).map_err(|e| e.to_string())?;

    let output = xe_command()
        .arg("run")
        .arg(temp_dir.join("main.xe"))
        .output()
        .map_err(|e| e.to_string())?;

    let _ = fs::remove_dir_all(&temp_dir);

    if output.status.success() {
        Ok(String::from_utf8_lossy(&output.stdout).to_string())
    } else {
        Err(String::from_utf8_lossy(&output.stderr).to_string())
    }
}

#[cfg(unix)]
#[test]
fn test_import_through_symlink() {
    let output = run_xe_project_with_symlink(&[
        (
            "main.xe",
            r"
import link

print(link.helper())
",
        ),
        (
            "real.xe",
            r"
fun helper():
    return 1
",
        ),
    ])
    .unwrap();

    assert_eq!(output.trim(), "1");
}

#[cfg(unix)]
#[test]
fn test_module_reached_directly_and_through_symlink_initializes_once() {
    let output = run_xe_project_with_symlink(&[
        (
            "main.xe",
            r"
import link
import real

print(link.helper() + real.helper())
",
        ),
        (
            "real.xe",
            r#"
print("init")

fun helper():
    return 1
"#,
        ),
    ])
    .unwrap();

    assert_eq!(output.trim(), "init\n2");
}

#[test]
fn test_compile_mode_builds_runnable_binary_with_imports() {
    let output = compile_and_run_project_binary(
        "main.xe",
        &[
            (
                "main.xe",
                r#"
from strings import shout
print(shout("xe"))
"#,
            ),
            (
                "strings.xe",
                r#"
fun shout(value):
    return value + "!"
"#,
            ),
        ],
    )
    .unwrap();

    assert_eq!(output.trim(), "xe!");
}

#[test]
fn test_compile_without_o_prints_linked_rust_for_imports() {
    let rust_code = compile_xe_project(
        "main.xe",
        &[
            (
                "main.xe",
                r"
from math_utils import double
print(double(10))
",
            ),
            (
                "math_utils.xe",
                r"
fun double(n):
    return n * 2
",
            ),
        ],
    )
    .unwrap();

    assert!(rust_code.contains("fn main()"));
    assert!(rust_code.contains("xe_m"));
}

#[test]
fn test_missing_module_reports_import_error() {
    let result = run_xe_project(
        "main.xe",
        &[(
            "main.xe",
            r"
import missing
",
        )],
    );

    assert!(result.is_err());
    assert!(result
        .unwrap_err()
        .contains("module 'missing' could not be found"));
}

#[test]
fn test_missing_export_reports_module_symbol_error() {
    let result = run_xe_project(
        "main.xe",
        &[
            (
                "main.xe",
                r"
from math_utils import triple
print(triple(3))
",
            ),
            (
                "math_utils.xe",
                r"
fun double(n):
    return n * 2
",
            ),
        ],
    );

    assert!(result.is_err());
    assert!(result.unwrap_err().contains("does not export 'triple'"));
}

#[test]
fn test_imports_must_come_before_top_level_executable_statements() {
    let result = run_xe_project(
        "main.xe",
        &[
            (
                "main.xe",
                r#"
print("before")
import helpers
"#,
            ),
            (
                "helpers.xe",
                r"
fun helper():
    return 1
",
            ),
        ],
    );

    assert!(result.is_err());
    assert!(result
        .unwrap_err()
        .contains("import statements must appear before executable top-level statements"));
}

#[test]
fn test_circular_imports_are_rejected() {
    let result = run_xe_project(
        "main.xe",
        &[
            (
                "main.xe",
                r"
from a import run
run()
",
            ),
            (
                "a.xe",
                r"
import b

fun run():
    return 0
",
            ),
            (
                "b.xe",
                r"
import a
",
            ),
        ],
    );

    assert!(result.is_err());
    assert!(result.unwrap_err().contains("circular import detected"));
}

#[test]
fn test_palindrome_checker() {
    let source = fs::read_to_string("examples/palindrome.xe").unwrap();
    let output = run_xe_with_input(&source, "racecar\n").unwrap();
    assert!(output.contains("Yes, 'racecar' is a palindrome!"));
    
    let output = run_xe_with_input(&source, "hello\n").unwrap();
    assert!(output.contains("No, 'hello' is not a palindrome."));
}

#[test]
fn test_prime_numbers() {
    let source = fs::read_to_string("examples/prime_numbers.xe").unwrap();
    let output = run_xe_with_input(&source, "10\n").unwrap();
    assert!(output.contains("2\n3\n5\n7"));
}

#[test]
fn test_multiplication_table() {
    let source = fs::read_to_string("examples/multiplication_table.xe").unwrap();
    let output = run_xe_with_input(&source, "3\n").unwrap();
    assert!(output.contains("1 2 3 \n2 4 6 \n3 6 9 "));
}

#[test]
fn test_grade_system() {
    let source = fs::read_to_string("examples/grades.xe").unwrap();
    let output = run_xe_with_input(&source, "Alice\n2\n80\n90\n").unwrap();
    assert!(output.contains("Student: Alice"));
    assert!(output.contains("Average: 85"));
    assert!(output.contains("Status: PASSED"));
}

#[test]
fn test_todo_list() {
    let source = fs::read_to_string("examples/todo.xe").unwrap();
    let output = run_xe_with_input(&source, "1\nbuy milk\n1\nclean room\n3\n").unwrap();
    assert!(output.contains("- buy milk"));
    assert!(output.contains("- clean room"));
    assert!(output.contains("You have 2 task(s)"));
}

#[test]
fn test_adventure_game() {
    let source = fs::read_to_string("examples/adventure.xe").unwrap();
    let output = run_xe_with_input(&source, "2\n1\n").unwrap();
    assert!(output.contains("You find a shiny gold coin"));
    assert!(output.contains("YOU WIN!"));
}

#[test]
fn test_unit_converter() {
    let source = fs::read_to_string("examples/converter.xe").unwrap();
    let output = run_xe_with_input(&source, "1\n100\n3\n").unwrap();
    assert!(output.contains("100 C is 212 F"));
}

#[test]
fn test_word_count_example() {
    let source = fs::read_to_string("examples/word_count.xe").unwrap();
    let output = run_xe(&source).unwrap();
    assert!(output.contains("Words: 15 - unique: 10"), "{}", output);
    assert!(output.contains("the: 4\nfox: 2\ndog: 2"), "{}", output);
    assert!(output.contains("Used once: brown, jumps, lazy, over, quick, runs, sleeps"), "{}", output);
}

#[test]
fn test_bank_account_example() {
    let source = fs::read_to_string("examples/bank_account.xe").unwrap();
    let output = run_xe(&source).unwrap();
    assert!(output.contains("Alice 70 | Bob 50"), "{}", output);
    assert!(output.contains("failed for Bob: insufficient funds: balance is 50"), "{}", output);
    assert!(output.contains("failed for Alice: deposit must be positive"), "{}", output);
    assert!(output.contains("ok: Alice now has 20"), "{}", output);
}

#[test]
fn test_functional_example() {
    let source = fs::read_to_string("examples/functional.xe").unwrap();
    let output = run_xe(&source).unwrap();
    assert!(output.contains("evens: [2, 4, 6, 8, 10]"), "{}", output);
    assert!(output.contains("triple(4) = 12 - square(triple(4)) = 144"), "{}", output);
    assert!(output.contains("[\"XE\", \"LAMBDA\", \"MAP\"] [2, 6, 3]"), "{}", output);
    assert!(output.contains("pow 32"), "{}", output);
}

#[test]
fn test_game_of_life_example() {
    let source = fs::read_to_string("examples/game_of_life.xe").unwrap();
    let output = run_xe(&source).unwrap();
    // The glider after three generations.
    assert!(
        output.contains("Generation 3\n......\n.#....\n..##..\n.##...\n"),
        "{}",
        output
    );
}

#[test]
fn test_journal_example() {
    let id = get_unique_id();
    let journal = std::env::temp_dir().join(format!("xe_journal_test_{id}.txt"));
    let _ = fs::remove_file(&journal);
    let run = |entries: &[&str]| {
        let output = xe_command()
            .arg("run")
            .arg("examples/journal.xe")
            .arg(&journal)
            .args(entries)
            .output()
            .unwrap();
        assert!(output.status.success());
        String::from_utf8_lossy(&output.stdout).to_string()
    };

    let first = run(&["first"]);
    assert!(first.contains("Added 1 entry\nThe journal has 1 entry:"), "{}", first);
    let second = run(&["second", "third"]);
    assert!(second.contains("The journal has 3 entries:\n1. first\n2. second\n3. third"), "{}", second);
    let _ = fs::remove_file(&journal);
}

#[test]
fn test_list_equality_and_inequality() {
    let output = run_xe(
        r#"
a = [1, 2]
b = [1, 2]
c = [3, 4]
empty1 = []
empty2 = []

if a == b:
    print("a==b: true")
else:
    print("a==b: false")

if a == c:
    print("a==c: true")
else:
    print("a==c: false")

if a != c:
    print("a!=c: true")
else:
    print("a!=c: false")

if empty1 == empty2:
    print("empty==empty: true")
else:
    print("empty==empty: false")
"#,
    )
    .unwrap();

    assert!(output.contains("a==b: true"));
    assert!(output.contains("a==c: false"));
    assert!(output.contains("a!=c: true"));
    assert!(output.contains("empty==empty: true"));
}

#[test]
fn test_string_indexing() {
    let output = run_xe(
        r#"
s = "hello"
first = s[0]
last = s[4]
print(first)
print(last)
if s[0] == "h":
    print("matches h")
"#,
    )
    .unwrap();

    assert_eq!(output.trim(), "h\no\nmatches h");
}

#[test]
fn test_nested_list_iteration() {
    let output = run_xe(
        r"
matrix = [[1.0, 2.0], [3.0, 4.0]]
for row in matrix:
    print(row)
",
    )
    .unwrap();

    assert_eq!(output.trim(), "[1, 2]\n[3, 4]");
}

#[test]
fn test_native_list_out_of_bounds_runtime_error() {
    let result = run_xe(
        r"
items = [1.0, 2.0]
print(items[5])
",
    );

    assert!(result.is_err());
    let err = result.unwrap_err();
    assert!(err.contains("at line 3: list index 5 out of bounds (length 2)"), "{}", err);
    assert!(err.contains("print(items[5])"), "{}", err);
}

#[test]
fn test_for_loop_variable_shadowing_global() {
    let output = run_xe(
        r#"
i = 0
for i in [10, 20]:
    print(i)
print("after:", i)
"#,
    )
    .unwrap();

    assert_eq!(output.trim(), "10\n20\nafter: 0");
}

#[test]
fn test_function_param_shadowing_global() {
    let output = run_xe(
        r#"
x = 100

fun foo(x):
    print("inside:", x)

foo(42)
print("outside:", x)
"#,
    )
    .unwrap();

    assert_eq!(output.trim(), "inside: 42\noutside: 100");
}

#[test]
fn test_mixed_indentation_spaces_and_tabs() {
    let output = run_xe(
        "if true:\n \t \tx = 42\n \t \tprint(x)\n",
    )
    .unwrap();

    assert_eq!(output.trim(), "42");
}

#[test]
fn test_compile_does_not_destroy_existing_rs_file() {
    let id = get_unique_id();
    let temp_dir = std::env::temp_dir().join(format!("xe_safety_test_{id}"));
    let _ = fs::create_dir_all(&temp_dir);

    let original_content = "// Original precious code that must not be deleted";
    let protected_rs_file = temp_dir.join("program.rs");
    fs::write(&protected_rs_file, original_content).unwrap();

    let xe_file = temp_dir.join("main.xe");
    fs::write(&xe_file, "print(\"hello from xe\")\n").unwrap();

    let binary_output = temp_dir.join("program");

    let output = xe_command()
        .arg("compile")
        .arg(&xe_file)
        .arg("-o")
        .arg(&binary_output)
        .output()
        .unwrap();

    assert!(output.status.success());
    // Verify protected_rs_file still exists with its original content!
    assert!(protected_rs_file.exists());
    let current_content = fs::read_to_string(&protected_rs_file).unwrap();
    assert_eq!(current_content, original_content);

    let _ = fs::remove_dir_all(&temp_dir);
}

#[test]
fn test_map_creation_and_indexing() {
    let code = r#"
m = {"name": "Alice", "age": 30}
print(m["name"])
print(m["age"])
print(length(m))
"#;
    let output = run_xe(code).unwrap();
    assert_eq!(output, "Alice\n30\n2\n");
}

#[test]
fn test_map_mutation_and_iteration() {
    let code = r#"
m = {"a": 1}
m["b"] = 2
m["a"] = 10
print(m["a"], m["b"])
for k in m:
    print(k, m[k])
"#;
    let output = run_xe(code).unwrap();
    assert_eq!(output, "10 2\na 10\nb 2\n");
}

#[test]
fn test_list_index_mutation() {
    let code = r"
arr = [10, 20, 30]
arr[1] = 99
print(arr[0], arr[1], arr[2])
";
    let output = run_xe(code).unwrap();
    assert_eq!(output, "10 99 30\n");
}

#[test]
fn test_struct_definition_and_access() {
    let code = r"
struct Point:
    x
    y

p = Point(10, 20)
print(p.x, p.y)
p.x = 42
print(p.x, p.y)
";
    let output = run_xe(code).unwrap();
    assert_eq!(output, "10 20\n42 20\n");
}

#[test]
fn test_collection_builtins() {
    let code = r#"
nums = [1, 2]
append(nums, 3)
print(nums)
last = pop(nums)
print(last)
print(nums)
print(contains(nums, 2))
print(contains(nums, 99))
print(contains("hello world", "world"))

words = split("cat,dog,bird", ",")
print(words[0], words[1], words[2])
joined = join(words, "-")
print(joined)
"#;
    let output = run_xe(code).unwrap();
    assert_eq!(output, "[1, 2, 3]\n3\n[1, 2]\ntrue\nfalse\ntrue\ncat dog bird\ncat-dog-bird\n");
}

#[test]
fn test_map_builtins_keys_values_has_key() {
    let code = r#"
m = {"x": 10, "y": 20}
print(has_key(m, "x"))
print(has_key(m, "z"))
ks = keys(m)
print(ks[0], ks[1])
vs = values(m)
print(vs[0], vs[1])
"#;
    let output = run_xe(code).unwrap();
    assert_eq!(output, "true\nfalse\nx y\n10 20\n");
}

#[test]
fn test_struct_with_functions_and_methods() {
    let code = r#"
struct Person:
    name
    age

fn celebrate_birthday(p):
    p.age = p.age + 1
    return p

alice = Person("Alice", 25)
print(alice.name, alice.age)
alice2 = celebrate_birthday(alice)
print(alice2.name, alice2.age)
"#;
    let output = run_xe(code).unwrap();
    assert_eq!(output, "Alice 25\nAlice 26\n");
}

#[test]
fn test_nested_collections_and_struct_equality() {
    let code = r#"
struct Vec2:
    x
    y

v1 = Vec2(3, 4)
v2 = Vec2(3, 4)
v3 = Vec2(1, 2)
print(v1 == v2)
print(v1 == v3)

m1 = {"a": 1, "b": 2}
m2 = {"b": 2, "a": 1}
print(m1 == m2)

people = [
    {"name": "Alpha", "pos": Vec2(0, 0)},
    {"name": "Beta", "pos": Vec2(10, 20)}
]
print(people[0]["name"])
p_pos = people[1]["pos"]
print(p_pos.x, p_pos.y)
"#;
    let output = run_xe(code).unwrap();
    assert_eq!(output, "true\nfalse\ntrue\nAlpha\n10 20\n");
}

#[test]
fn test_self_containing_values_compare_without_overflowing() {
    let code = r#"
struct Node:
    value
    next

a = [1]
b = [1]
append(a, b)
append(b, a)
print(a == b)

c = [2]
append(c, a)
d = [3]
append(d, b)
print(c == d)

m1 = {"k": 1}
m1["self"] = m1
m2 = {"k": 1}
m2["self"] = m2
print(m1 == m2)
m2["k"] = 2
print(m1 == m2)

n1 = Node(1, none)
n1.next = n1
n2 = Node(1, none)
n2.next = n2
print(n1 == n2)
print(contains([n1], n2))
"#;
    let output = run_xe(code).unwrap();
    assert_eq!(output, "true\nfalse\ntrue\nfalse\ntrue\ntrue\n");
}



#[test]
fn test_function_mutating_global_list_is_visible_everywhere() {
    let code = r"
items = []
fun add(x):
    append(items, x)
add(1)
add(2)
print(items)
";
    assert_eq!(run_xe(code).unwrap(), "[1, 2]\n");
}

#[test]
fn test_global_keyword_updates_module_variable() {
    let code = r#"
count = 0
fun inc():
    global count
    count = count + 1
inc()
inc()
print(count)

fun init():
    global config
    config = "ready"
init()
print(config)
"#;
    assert_eq!(run_xe(code).unwrap(), "2\nready\n");
}

#[test]
fn test_reading_global_before_local_assignment_is_compile_error() {
    let code = r"
count = 0
fun inc():
    count = count + 1
inc()
";
    let err = run_xe(code).unwrap_err();
    assert!(err.contains("local variable 'count' is used before it is assigned"), "{}", err);
    assert!(err.contains("global count"), "{}", err);
}

#[test]
fn test_local_variable_can_shadow_global() {
    let code = r"
i = 100
fun f():
    i = 0
    while i < 3:
        i = i + 1
    return i
print(f(), i)
";
    assert_eq!(run_xe(code).unwrap(), "3 100\n");
}

#[test]
fn test_global_declaration_errors() {
    let err = run_xe("global x\nx = 1\n").unwrap_err();
    assert!(err.contains("'global' can only be used inside a function"), "{}", err);

    let err = run_xe("fun f(a):\n    global a\n    a = 1\n").unwrap_err();
    assert!(err.contains("cannot also be declared global"), "{}", err);
}

#[test]
fn test_functions_see_globals_updated_in_top_level_blocks() {
    let code = r"
total = 0
items = []
fun report():
    print(total, items)
i = 0
while i < 3:
    total = total + i
    append(items, i)
    i = i + 1
report()
";
    assert_eq!(run_xe(code).unwrap(), "3 [0, 1, 2]\n");
}

#[test]
fn test_global_used_before_assignment_is_runtime_error() {
    let code = r"
fun show():
    print(late)
show()
late = 1
";
    let err = run_xe(code).unwrap_err();
    assert!(err.contains("variable 'late' was used before it was assigned"), "{}", err);
}

#[test]
fn test_functions_without_return_value_produce_none() {
    let code = r"
fun greet():
    x = 1
fun sign(n):
    if n > 0:
        return 1
fun early(n):
    if n == 0:
        return
    return n
print(greet())
print(sign(5), sign(-1))
print(early(0), early(3))
print(type(greet()))
";
    assert_eq!(run_xe(code).unwrap(), "none\n1 none\nnone 3\nnone\n");
}

#[test]
fn test_text_length_counts_characters() {
    let code = r#"
s = "héllo"
i = 0
out = ""
while i < length(s):
    out = out + s[i]
    i = i + 1
print(length(s), out)
"#;
    assert_eq!(run_xe(code).unwrap(), "5 héllo\n");
}

#[test]
fn test_large_and_fractional_numbers_print_exactly() {
    let code = "print(1e20, 3.0, -0.0, 2.5)\n";
    assert_eq!(run_xe(code).unwrap(), "100000000000000000000 3 0 2.5\n");
}

#[test]
fn test_reassigning_parameters_and_dynamic_variables() {
    let code = r#"
fun clamp(n):
    if n > 10:
        n = 10
    return n
print(clamp(42), clamp(3))
x = convert("5", "number")
x = 7
print(x + 1)
nums = [1, 2]
nums = []
append(nums, 3)
print(nums)
"#;
    assert_eq!(run_xe(code).unwrap(), "10 3\n8\n[3]\n");
}

#[test]
fn test_nested_element_and_field_assignment() {
    let code = r#"
struct P:
    x
    y
struct Holder:
    p
grid = [[0, 0], [0, 0]]
grid[0][1] = 5
fun mark(r, c):
    grid[r][c] = 1
mark(1, 1)
append(grid[0], 7)
print(grid)
h = Holder(P(1, 2))
h.p.x = 10
data = {"inner": {"n": 1}}
data["inner"]["n"] = 5
print(h, data)
"#;
    assert_eq!(
        run_xe(code).unwrap(),
        "[[0, 5, 7], [0, 1]]\nHolder { p: P { x: 10, y: 2 } } {\"inner\": {\"n\": 5}}\n"
    );
}

#[test]
fn test_forward_calls_and_rust_reserved_names() {
    let code = r"
fun f(x):
    y = g(x)
    z = h()
    return y
fun g(x):
    return x * 2
fun h():
    x = 0
fun keywords(unsafe, yield, None, self):
    match = unsafe + yield + None + self
    return match
print(f(3), keywords(1, 2, 3, 4))
";
    assert_eq!(run_xe(code).unwrap(), "6 10\n");
}

#[test]
fn test_invalid_targets_and_parameters_are_compile_errors() {
    let err = run_xe("fun f(a, a):\n    return a\n").unwrap_err();
    assert!(err.contains("duplicate parameter or field name 'a'"), "{}", err);

    let err = run_xe("s = \"abc\"\ns[0] = \"z\"\n").unwrap_err();
    assert!(err.contains("cannot assign to an element of a text value"), "{}", err);

    let err = run_xe("xs = 1\nappend(xs, \"a\")\n").unwrap_err();
    assert!(err.contains("type mismatch: expected list, got number"), "{}", err);
}

#[test]
fn test_lists_maps_and_structs_are_shared_references() {
    let code = r"
fun fill(items):
    items.append(99)
a = [1]
b = a
fill(b)
c = copy(a)
c.append(5)
print(a, b, c)
";
    assert_eq!(run_xe(code).unwrap(), "[1, 99] [1, 99] [1, 99, 5]\n");
}

#[test]
fn test_operators_precedence_and_augmented_assignment() {
    let code = r#"
x = 3
print(not x == 5, -2 ** 2, 2 ** 3 ** 2, 7 // 2, -7 // 2, -7 % 3)
n = 10
n += 5
n //= 2
n **= 2
print(n, "apple" < "banana", 2 in [1, 2], "z" not in "abc")
grid = [[1, 2], [3, 4]]
grid[1][0] *= 10
print(grid)
"#;
    assert_eq!(
        run_xe(code).unwrap(),
        "true -4 512 3 -4 2\n49 true true true\n[[1, 2], [30, 4]]\n"
    );
}

#[test]
fn test_slicing_negative_indexes_and_range() {
    let code = r#"
items = [10, 20, 30, 40]
print(items[-1], items[1:3], items[:2], items[2:], items[-2:], items[5:9])
print("hello"[1:-1], "hello"[-1])
total = 0
for i in range(1, 10, 2):
    total += i
print(total, range(3), range(5, 0, -2))
"#;
    assert_eq!(
        run_xe(code).unwrap(),
        "40 [20, 30] [10, 20] [30, 40] [30, 40] []\nell o\n25 [0, 1, 2] [5, 3, 1]\n"
    );
}

#[test]
fn test_truthiness_and_none() {
    let code = r#"
for value in [0, 1, "", "a", [], [0], none, {}]:
    if value:
        print("truthy", value)
x = none
print(x == none, type(x))
"#;
    assert_eq!(
        run_xe(code).unwrap(),
        "truthy 1\ntruthy a\ntruthy [0]\ntrue none\n"
    );
}

#[test]
fn test_python_style_function_scope_and_definite_assignment() {
    let code = r#"
fun describe(n):
    if n > 0:
        label = "positive"
    else:
        label = "not positive"
    return label
print(describe(1), describe(-1))
"#;
    assert_eq!(run_xe(code).unwrap(), "positive not positive\n");

    let err = run_xe("fun f(n):\n    if n > 0:\n        r = 1\n    return r\n").unwrap_err();
    assert!(err.contains("variable 'r' might not be assigned yet"), "{}", err);
}

#[test]
fn test_functions_are_values_and_lambdas_capture() {
    let code = r#"
fun apply(f, items):
    out = []
    for item in items:
        out.append(f(item))
    return out
fun make_adder(n):
    return lambda x: x + n
adders = []
for k in range(3):
    adders.append(lambda x: x * k)
print(apply(upper, ["a"]), apply(make_adder(10), [1, 2]), adders[2](5), print == print)
"#;
    assert_eq!(run_xe(code).unwrap(), "[\"A\"] [11, 12] 10 true\n");
}

#[test]
fn test_try_catch_with_control_flow() {
    let code = r#"
fun safe_div(a, b):
    try:
        return a / b
    catch err:
        print("caught:", err)
        return 0
print(safe_div(10, 2), safe_div(1, 0))
for i in range(5):
    try:
        if i == 1:
            continue
        if i == 3:
            break
        error("fail " + convert(i, "text"))
    catch e:
        print(e)
"#;
    assert_eq!(
        run_xe(code).unwrap(),
        "caught: division by zero\n5 0\nfail 0\nfail 2\n"
    );
}

#[test]
fn test_maps_keep_insertion_order_and_typed_keys() {
    let code = r#"
m = {"zebra": 1, "apple": 2, 1: "number one", "1": "text one"}
m[true] = "yes"
remove(m, "apple")
print(keys(m), m[1], m["1"], length(m))
"#;
    assert_eq!(
        run_xe(code).unwrap(),
        "[\"zebra\", 1, \"1\", true] number one text one 4\n"
    );
}

#[test]
fn test_method_call_syntax_and_text_builtins() {
    let code = r#"
s = "  Hello World  "
words = s.trim().split()
print(words, s.upper().trim(), replace("a-b", "-", "+"), find("hello", "l"))
print(round(2.567, 2), abs(-3), max(3, 9, 2), min([4, 1]), sum([1, 2]), [3, 1, 2].sort())
"#;
    assert_eq!(
        run_xe(code).unwrap(),
        "[\"Hello\", \"World\"] HELLO WORLD a+b 2\n2.57 3 9 1 3 [1, 2, 3]\n"
    );
}

#[test]
fn test_namespaced_imports_with_aliases() {
    let output = run_xe_project(
        "main.xe",
        &[
            (
                "main.xe",
                r#"
import util as u
from util import shout as yell
print(u.shout("hi"), yell("x"), u.greeting)
u.greeting = "changed"
print(u.greeting)
"#,
            ),
            (
                "util.xe",
                r#"
greeting = "hello"
fun shout(t):
    return upper(t) + "!"
"#,
            ),
        ],
    )
    .unwrap();

    assert_eq!(output, "HI! X! hello\nchanged\n");
}

#[test]
fn test_runtime_errors_report_location_and_syntax_errors_show_source() {
    let err = run_xe("items = [1]\nx = 1\nprint(items[3])\n").unwrap_err();
    assert!(err.contains("at line 3: list index 3 out of bounds (length 1)"), "{}", err);
    assert!(err.contains("print(items[3])"), "{}", err);

    let err = run_xe("x = 5\nif x > 3\n    print(x)\n").unwrap_err();
    assert!(err.contains("line 2, column 1: expected ':'"), "{}", err);
    assert!(err.contains("if x > 3"), "{}", err);
}

#[test]
fn test_program_arguments_and_exit_code() {
    let id = get_unique_id();
    let temp_dir = std::env::temp_dir().join(format!("xe_args_test_{id}"));
    let _ = fs::create_dir_all(&temp_dir);
    let file = temp_dir.join("args.xe");
    fs::write(&file, "print(args())\nexit(convert(args()[1], \"number\"))\n").unwrap();

    let output = xe_command()
        .arg("run")
        .arg(&file)
        .arg("hello")
        .arg("7")
        .output()
        .unwrap();
    let _ = fs::remove_dir_all(&temp_dir);

    assert_eq!(String::from_utf8_lossy(&output.stdout), "[\"hello\", \"7\"]\n");
    assert_eq!(output.status.code(), Some(7));
}

#[test]
fn test_recursive_functions_get_native_types() {
    let rust_code = compile_xe(
        r"
fun fib(n):
    if n <= 1:
        return n
    return fib(n - 1) + fib(n - 2)
print(fib(20))
",
    )
    .unwrap();
    assert!(rust_code.contains("fn xe_m0_fib(mut l_n: i64) -> i64"), "{}", rust_code);

    let mixed = r"
fun half(n):
    return n / 2
fun twice(n):
    return n * 2
print(half(4), half(0.5), twice(3), twice(2.5))
";
    let rust_code = compile_xe(mixed).unwrap();
    assert!(rust_code.contains("fn xe_m0_half(mut l_n: XeNum) -> XeNum"), "{}", rust_code);
    assert!(rust_code.contains("fn xe_m0_twice(mut l_n: XeNum) -> XeNum"), "{}", rust_code);
    assert_eq!(run_xe(mixed).unwrap(), "2 0.25 6 5\n");

    let reassigned = r"
fun count_down(n):
    while n > 0:
        n = n - 0.5
    return n
print(count_down(3))
";
    assert_eq!(run_xe(reassigned).unwrap(), "0\n");
    assert_eq!(compile_and_run_binary(reassigned).unwrap(), "0\n");
}

#[test]
fn test_deep_nesting_error() {
    let cases = [
        format!("print({}1{})", "(".repeat(20000), ")".repeat(20000)),
        format!("print({})", vec!["1"; 50000].join("+")),
        format!("x = {}1{}", "[".repeat(1100), "]".repeat(1100)),
        format!("f = {}1", "lambda: ".repeat(1100)),
        format!("print({}1)", "-".repeat(20000)),
    ];
    for source in cases {
        let err = run_xe(&source).unwrap_err();
        assert!(err.contains("nested too deeply"));
    }
}

#[test]
fn test_moderate_nesting() {
    let source = format!("print({}1{})", "(".repeat(90), ")".repeat(90));
    assert_eq!(run_xe(&source).unwrap().trim(), "1");
}

#[test]
fn test_long_flat_expressions() {
    let sum = format!("print({})", vec!["1"; 500].join(" + "));
    assert_eq!(run_xe(&sum).unwrap().trim(), "500");
    let lists = format!("x = {}1{}\nprint(1)", "[".repeat(300), "]".repeat(300));
    assert_eq!(run_xe(&lists).unwrap().trim(), "1");
    let lambdas = format!("f = {}1\nprint(1)", "lambda: ".repeat(300));
    assert_eq!(run_xe(&lambdas).unwrap().trim(), "1");
}

#[test]
fn test_number_literal_too_large() {
    let source = format!("print({})", "9".repeat(400));
    assert!(run_xe(&source).unwrap_err().contains("does not fit in 64 bits"));
    let source = format!("print({}.0)", "9".repeat(400));
    assert!(run_xe(&source).unwrap_err().contains("invalid number"));
}

#[test]
fn test_escaped_newline_in_string_is_unterminated() {
    let err = run_xe("x = \"a\\\nb\"\nprint(x)\n").unwrap_err();
    assert!(err.contains("unterminated string"));
}

#[test]
fn test_input_keeps_surrounding_spaces() {
    let output = run_xe_with_input("print(\"[\" + input() + \"]\")\n", "  hi  \r\n").unwrap();
    assert_eq!(output.trim_end(), "[  hi  ]");
}

#[test]
fn test_text_building_and_indexing() {
    let source = r#"
fun build(n):
    s = ""
    repeat n times:
        s = s + "ab"
    s = s + s
    return s

fun count(s, c):
    total = 0
    for i in range(length(s)):
        if s[i] == c:
            total = total + 1
    return total

t = ""
repeat 3 times:
    t = t + "é"
t = t + t
print(build(3), count(build(3), "a"), t, length(t), t[-1], t[1:3], t[4], "ab" < "b")
word = build(2)
print(word[0], word[1:3], word[-2:], length(word))
"#;
    assert_eq!(
        run_xe(source).unwrap().trim(),
        "abababababab 6 éééééé 6 é éé é true\na ba ab 8"
    );
}

#[test]
fn test_global_text_append_before_assignment_is_error() {
    let source = r#"
fun f():
    global s
    s = s + "x"
f()
s = ""
"#;
    assert!(run_xe(source).unwrap_err().contains("used before it was assigned"));
}

#[test]
fn test_global_read_while_function_reassigns_it() {
    let source = r#"
fun change():
    global s
    s = "changed"
    return "!"

s = "start"
print(s + change(), s)
s = "start"
print(change() + s)
"#;
    assert_eq!(run_xe(source).unwrap().trim(), "start! changed\n!changed");
}

#[test]
fn test_map_remove_keeps_order() {
    let source = r#"
m = {}
for i in range(50):
    m[i] = i * 2
for i in range(0, 50, 2):
    remove(m, i)
m[0] = "again"
print(length(m), keys(m)[0], keys(m)[-1], m[49], m[0], has_key(m, 2))
"#;
    assert_eq!(run_xe(source).unwrap().trim(), "26 1 0 98 again false");
}

#[test]
fn test_fstrings() {
    let source = r#"
name = "XE"
n = 3.5
items = [1, "a"]
print(f"hi {name}, n={n}, list={items}, {{braces}} {n * 2}")
print(f"{name}", F"{length(name)}", f"", f"plain")
print(f"nested {f"{name}!"} and {"q"} and {items[1]}")
t = f"{n}"
t += "!"
print(t, type(t))
"#;
    assert_eq!(
        run_xe(source).unwrap().trim(),
        "hi XE, n=3.5, list=[1, \"a\"], {braces} 7\nXE 2  plain\nnested XE! and q and a\n3.5! text"
    );
}

#[test]
fn test_fstring_errors() {
    let cases = [
        ("print(f\"{x:{x}}\")", "nested fields in format specifications"),
        ("print(f\"a } b\")", "single '}'"),
        ("print(f\"a {} b\")", "empty expression"),
        ("print(f\"a {1 +} b\")", "expected expression"),
        ("print(f\"abc)", "unterminated string"),
    ];
    for (source, expected) in cases {
        let err = run_xe(&format!("x = 1\n{source}\n")).unwrap_err();
        assert!(err.contains(expected), "{source}: {err}");
    }
}

#[test]
fn test_default_and_keyword_arguments() {
    let source = r#"
fun greet(who, greeting = "Hello", punct = "!"):
    return greeting + ", " + who + punct

print(greet("Ada"))
print(greet("Ada", "Hi"))
print(greet("Ada", punct = "?"))
print(greet(punct = ".", who = "Bob", greeting = "Yo"))
g = greet
print(g("Cy"), g("Cy", punct = "~"))

fun add(item, bucket = []):
    bucket.append(item)
    return bucket
print(add(1), add(2))

BASE = 10
fun plus(x, b = BASE):
    return x + b
print(plus(1))
BASE = 20
print(plus(1))
"#;
    assert_eq!(
        run_xe(source).unwrap().trim(),
        "Hello, Ada!\nHi, Ada!\nHello, Ada?\nYo, Bob.\nHello, Cy! Hello, Cy~\n[1] [2]\n11\n21"
    );
}

#[test]
fn test_keyword_arguments_evaluate_in_source_order() {
    let source = r#"
fun show(a, b):
    print(a, b)
fun one():
    print("one")
    return 1
fun two():
    print("two")
    return 2
show(b = two(), a = one())
"#;
    assert_eq!(run_xe(source).unwrap().trim(), "two\none\n1 2");
}

#[test]
fn test_argument_errors() {
    let cases = [
        ("fun f(a):\n    return a\nprint(f(b = 1))", "has no parameter named 'b'"),
        ("fun f(a):\n    return a\nprint(f(1, a = 2))", "given more than once"),
        ("fun f(a, b = 1):\n    return a\nprint(f(b = 2))", "missing argument 'a'"),
        ("fun f(a, b = 1):\n    return a\nprint(f(1, 2, 3))", "expects 1 to 2 arguments, got 3"),
        ("fun f(a = 1, b):\n    return a", "without a default value"),
        ("fun f(a, b):\n    return a\nf(a = 1, 2)", "positional argument cannot follow"),
        ("print(1, sep = \"\")", "does not accept keyword arguments"),
        ("f = lambda a: a\nprint(f(a = 1))", "does not accept keyword arguments"),
        ("fun f(a):\n    return a\nh = f\nprint(h(z = 1))", "has no parameter named 'z'"),
    ];
    for (source, expected) in cases {
        let err = run_xe(source).unwrap_err();
        assert!(err.contains(expected), "{source}: {err}");
    }
}

#[test]
fn test_sort_lists_and_key() {
    let source = r#"
print(sort([[2, 5], [1, 7], [2, 1], [1]]))
pairs = [["b", 3], ["a", 9], ["c", 1]]
print(sort(pairs, key = lambda p: p[1]))
print(pairs.sort(key = lambda p: p[0]))
fun neg(x):
    return -x
print(sort([3, 1, 2], key = neg), sort(["aa", "b", "ccc"], key = length))
print(sort([[1, "b"], [1, "a"]], key = lambda p: p[0]))
print([1, 2] < [1, 3], [2] > [1, 9], [1] <= [1], max([[1, 5], [3, 0], [2, 9]]))
a = []
append(a, a)
print(a < a, sort([a, a]) == [a, a])
"#;
    let expected = "[[1], [1, 7], [2, 1], [2, 5]]\n\
                    [[\"c\", 1], [\"b\", 3], [\"a\", 9]]\n\
                    [[\"a\", 9], [\"b\", 3], [\"c\", 1]]\n\
                    [3, 2, 1] [\"b\", \"aa\", \"ccc\"]\n\
                    [[1, \"b\"], [1, \"a\"]]\n\
                    true true true [3, 0]\n\
                    false true\n";
    assert_eq!(run_xe(source).unwrap(), expected);
    assert_eq!(compile_and_run_binary(source).unwrap(), expected);
}

#[test]
fn test_sort_errors() {
    let cases = [
        ("print(sort([[1], [\"a\"]]))", "sort() cannot compare"),
        ("print(sort([1, 2], key = lambda x: [x] if x == 1 else \"b\"))", "sort() cannot compare"),
        ("print(sort([1], reverse = true))", "accepts only one keyword argument, 'key' (got 'reverse')"),
        ("print(sort([1], key = 5))", "expected function, got number"),
        ("print([1] < 2)", "operator '<' is not defined for list and number"),
        ("print([1] < [\"a\"])", "operator '<' is not defined for number and text"),
    ];
    for (source, expected) in cases {
        let err = run_xe(source).unwrap_err();
        assert!(err.contains(expected), "{source}: {err}");
    }
}

#[test]
fn test_sets() {
    let source = r#"
s = set([3, 1, 3, [1, 2]])
print(s, length(s), 1 in s, [1, 2] in s, 9 in s, contains(s, 3))
print(add(s, 5), add(s, 5), s)
remove(s, 3)
print(s, set(), set("abca"), set({"a": 1}), type(s))
print(union([1, 2], [2, 3]), intersection(set([1, 2, 3]), [2, 3, 4]), difference([1, 2, 3], set([2])))
print(set([1, 2]) == set([2, 1]), set([1]) == set([1, 2]), copy(s) == s)
seen = set()
for p in [[0, 0], [0, 1], [0, 0]]:
    if seen.add(p):
        print("new", p)
print("yes" if seen else "no", "yes" if set() else "no", [x for x in seen], to_json(seen))
f = set
print(f([2, 2]), sort([x for x in set([3, 1, 2])]))
"#;
    let expected = "{3, 1, [1, 2]} 3 true true false true\n\
                    true false {3, 1, [1, 2], 5}\n\
                    {1, [1, 2], 5} set() {\"a\", \"b\", \"c\"} {\"a\"} set\n\
                    {1, 2, 3} {2, 3} {1, 3}\n\
                    true false true\n\
                    new [0, 0]\n\
                    new [0, 1]\n\
                    yes no [[0, 0], [0, 1]] [[0,0],[0,1]]\n\
                    {2} [1, 2, 3]\n";
    assert_eq!(run_xe(source).unwrap(), expected);
    assert_eq!(compile_and_run_binary(source).unwrap(), expected);
}

#[test]
fn test_list_map_keys() {
    let source = r#"
m = {}
p = [1, 2]
m[p] = "a"
append(p, 3)
m[[1, 2]] += "b"
m[[[1], "x"]] = 1
print(m, m[[1, 2]], has_key(m, [1, 2]), has_key(m, p), has_key(m, {}), [1, 2] in m)
for k in m:
    append(k, 0)
print(m, to_json({[1, 2]: 3}))
"#;
    let expected = "{[1, 2]: \"ab\", [[1], \"x\"]: 1} ab true false false true\n\
                    {[1, 2]: \"ab\", [[1], \"x\"]: 1} {\"[1, 2]\":3}\n";
    assert_eq!(run_xe(source).unwrap(), expected);
    assert_eq!(compile_and_run_binary(source).unwrap(), expected);
}

#[test]
fn test_map_order_after_many_removals() {
    let source = r#"
m = {}
for i in range(1000):
    m[i] = i * 2
for i in range(0, 1000, 2):
    remove(m, i)
m[0] = "back"
s = set(range(1000))
for i in range(999):
    remove(s, i)
ok = true
for i in range(1, 1000, 2):
    if m[i] != i * 2:
        ok = false
print(length(m), keys(m)[0], keys(m)[1], keys(m)[-1], m[0], has_key(m, 2), ok, s, length(s))
"#;
    assert_eq!(run_xe(source).unwrap(), "501 1 3 0 back false true {999} 1\n");
}

#[test]
fn test_map_switches_to_secure_hash_when_keys_collide() {
    let source = r#"
m = {}
s = set()
for i in range(100000):
    m[i] = i
    add(s, [i, "k"])
total = 0
for i in range(100000):
    total += m[i]
remove(m, 5)
print(length(m), length(s), total, keys(m)[0], keys(m)[5], has_key(m, 5), [99999, "k"] in s)
"#;
    let marker = "fn xe_fast_hash(key: &XeKey) -> u64 {";
    let rust = compile_xe(source).unwrap();
    assert!(rust.contains(marker));
    let rust = rust.replacen(marker, &format!("{marker}\n    return 7;"), 1);

    let dir = std::env::temp_dir().join(format!("xe_collide_test_{}", get_unique_id()));
    fs::create_dir_all(&dir).unwrap();
    let main = dir.join("main.rs");
    let program = dir.join("program");
    fs::write(&main, rust).unwrap();
    let built = Command::new("rustc")
        .arg(&main)
        .arg("-o")
        .arg(&program)
        .args(["-C", "opt-level=3", "--edition", "2024"])
        .output()
        .unwrap();
    assert!(built.status.success(), "{}", String::from_utf8_lossy(&built.stderr));

    let start = std::time::Instant::now();
    let output = Command::new(&program).output().unwrap();
    let elapsed = start.elapsed();
    let _ = fs::remove_dir_all(&dir);
    assert_eq!(
        String::from_utf8_lossy(&output.stdout),
        "99999 100000 4999950000 0 6 false true\n"
    );
    assert!(elapsed.as_secs() < 10, "colliding keys took {elapsed:?}");
}

#[test]
fn test_integers_are_exact() {
    let source = r##"
print(2 ** 53 + 1, 9007199254740993 - 1, 2 ** 62 + (2 ** 62 - 1))
print(7 // 2, -7 // 2, 7 // -2, -7 % 2, 7 % -2, -7 % -2)
print(10 / 5, 10 / 4, 1 / 3, type(10 / 5))
print(2 ** -1, 2 ** 0, (-1) ** 63, 0 ** 0, 2.0 ** 100)
print(1e3, 2.5e-3, 0x1F, 0XfF, 0o17, 0b101, 1_000_000, 1_0.5)
print(3 == 3.0, 2 ** 53 + 1 == 2 ** 53, 0.1 + 0.2 == 0.3, 9007199254740993 > 9007199254740992.0)
m = {}
m[3] = "a"
m[6 / 2] = "b"
m[3.0] = "c"
print(m, has_key(m, 1.5 * 2))
print(round(2.5), round(-2.5), floor(-2.5), ceil(2.1), abs(-9223372036854775807), sum([2 ** 62, 2 ** 62 - 1]))
print(length("abc") * 3, find("abc", "c") + 1, parse_int("-9223372036854775808"), parse_int("7fffffffffffffff", 16))
print(format(2 ** 60 + 1, "x"), format(-255, "#x"), format(2 ** 53 + 1, ","), f"{2 ** 53 + 1}")
print(from_json("[9007199254740993, 1.5, 2e3]"), to_json([2 ** 53 + 1]), convert("9007199254740993", "number") + 0)
total = 0
for i in range(10):
    total += i % 3
print(total, [i for i in range(9007199254740990, 9007199254740993)])
"##;
    let expected = "9007199254740993 9007199254740992 9223372036854775807\n\
                    3 -4 -4 1 -1 -1\n\
                    2 2.5 0.3333333333333333 number\n\
                    0.5 1 -1 1 1267650600228229400000000000000\n\
                    1000 0.0025 31 255 15 5 1000000 10.5\n\
                    true false false true\n\
                    {3: \"c\"} true\n\
                    3 -3 -3 3 9223372036854775807 9223372036854775807\n\
                    9 3 -9223372036854775808 9223372036854775807\n\
                    1000000000000001 -0xff 9,007,199,254,740,993 9007199254740993\n\
                    [9007199254740993, 1.5, 2000] [9007199254740993] 9007199254740993\n\
                    9 [9007199254740990, 9007199254740991, 9007199254740992]\n";
    assert_eq!(run_xe(source).unwrap(), expected);
    assert_eq!(compile_and_run_binary(source).unwrap(), expected);
}

#[test]
fn test_integer_overflow_errors() {
    let cases = [
        ("x = 2 ** 62\nprint(x + x)", "line 2: integer overflow: 4611686018427387904 + 4611686018427387904"),
        ("print(2 ** 64)", "integer overflow: 2 ** 64 does not fit in 64 bits; use a float, like 2.0 ** 100"),
        ("print(9223372036854775807 * 2)", "integer overflow"),
        ("x = -9223372036854775807 - 1\nprint(-x)", "integer overflow"),
        ("x = -9223372036854775807 - 1\nprint(x // -1)", "integer overflow"),
        ("x = -9223372036854775807 - 1\nprint(abs(x))", "integer overflow"),
        ("print(parse_int(\"9223372036854775808\"))", "does not fit in a 64-bit whole number"),
        ("print(1 // 0)", "division by zero"),
        ("print(1 % 0)", "modulo by zero"),
        ("print(100000000000000000000)", "does not fit in 64 bits; write it with an exponent"),
        ("print(1__0)", "invalid number"),
        ("print(0x)", "invalid number"),
        ("print(12abc)", "invalid number"),
    ];
    for (source, expected) in cases {
        let err = run_xe(source).unwrap_err();
        assert!(err.contains(expected), "{source}: {err}");
    }
    assert_eq!(run_xe("x = -9223372036854775807 - 1\nprint(x % -1, x)").unwrap(), "0 -9223372036854775808\n");
}

#[test]
fn test_set_errors() {
    let cases = [
        ("remove(set([1]), 9)", "remove(): 9 is not in the set"),
        ("add([1], 2)", "add() expected a set, got list; use append() for lists"),
        ("add(set(), {})", "a map cannot be used as a map key or set item"),
        ("a = []\nappend(a, a)\nm = {}\nm[a] = 1", "a list that contains itself cannot be used as a map key"),
        ("print(set(5))", "set() expected a list, text, set or map, got number"),
        ("print(union(set([1]), 5))", "union() expected a list, text, set or map, got number"),
        ("s = set([1])\nprint(s[0])", "cannot index into a set value"),
        ("print(sort(set([2, 1])))", "sort() expected a list, got set"),
    ];
    for (source, expected) in cases {
        let err = run_xe(source).unwrap_err();
        assert!(err.contains(expected), "{source}: {err}");
    }
}

#[test]
fn test_struct_methods() {
    let source = r#"
struct Point:
    x = 0
    y = 0

    fun norm2(self):
        return self.x * self.x + self.y * self.y

    fun move(self, dx, dy = 0):
        self.x += dx
        self.y += dy
        return self

    fun show(self):
        return "Point(" + convert(self.x, "text") + ", " + convert(self.y, "text") + ")"

p = Point(3, 4)
print(p.norm2())
print(p.move(1).show())
print(Point().show(), Point(y = 7).show())

fun describe(thing):
    return thing.show()

print(describe(Point(1, 2)), describe(p.move(dy = 10, dx = 0)))

struct Node:
    value
    next = none
    fun total(self):
        if self.next == none:
            return self.value
        return self.value + self.next.total()

print(Node(1, Node(2, Node(3))).total())
"#;
    assert_eq!(
        run_xe(source).unwrap().trim(),
        "25\nPoint(4, 4)\nPoint(0, 0) Point(0, 7)\nPoint(1, 2) Point(4, 14)\n6"
    );
}

#[test]
fn test_struct_methods_and_functions_with_the_same_name() {
    let source = r#"
fun show(x):
    return "function " + convert(x, "text")

struct P:
    x
    fun show(self):
        return "method"

struct H:
    callback
    fun run(self):
        return self.callback(2)

fun use(o):
    return o.show()

fun call_field(o):
    return o.callback(4)

h = H(lambda v: v * 10)
print(use(P(1)), use(5), P(2).show(), show(3))
print(h.run(), h.callback(3), call_field(h))
items = [3, 1, 2]
items.sort()
print(items, "ab".upper())
"#;
    assert_eq!(
        run_xe(source).unwrap().trim(),
        "method function 5 method function 3\n20 30 40\n[1, 2, 3] AB"
    );
}

#[test]
fn test_struct_method_errors() {
    let cases = [
        ("struct P:\n    x\n    fun bad():\n        return 1", "first parameter"),
        ("struct P:\n    x\n    fun x(self):\n        return 1", "duplicate parameter or field name 'x'"),
        ("struct P:\n    x\n    fun bad(self):\n        return self.y", "P.y"),
        ("struct P:\n    x = 1\n    y", "without a default value"),
        (
            "struct P:\n    x\n    fun f(self, k):\n        return k\nfun call(o):\n    return o.f()\ncall(P(1))",
            "function 'P.f' expects 2 arguments, got 1",
        ),
    ];
    for (source, expected) in cases {
        let err = run_xe(source).unwrap_err();
        assert!(err.contains(expected), "{source}: {err}");
    }
}

#[test]
fn test_struct_methods_across_modules() {
    let output = run_xe_project(
        "main.xe",
        &[
            (
                "main.xe",
                "from shapes import Square\nimport shapes\ns = Square(3)\nprint(s.area(), s.scaled(k = 2).area(), shapes.Square(1).area())\n",
            ),
            (
                "shapes.xe",
                "struct Square:\n    side\n    fun area(self):\n        return self.side * self.side\n    fun scaled(self, k = 1):\n        return Square(self.side * k)\n",
            ),
        ],
    )
    .unwrap();
    assert_eq!(output.trim(), "9 36 1");
}

#[test]
fn test_typed_method_calls_are_direct() {
    let source = r#"
struct V:
    x
    y
    fun dot(self, o):
        return self.x * o.x + self.y * o.y

v = V(1, 2)
print(v.dot(v))
"#;
    let rust_code = compile_xe(source).unwrap();
    let program = rust_code.split("// Program").nth(1).unwrap();
    assert!(program.contains("V_dot(mut l_self: XeValue, mut l_o: XeValue) -> XeValue"), "{}", program);
    assert!(!program.contains("xe_call_method("), "{}", program);
    assert_eq!(run_xe(source).unwrap().trim(), "5");
}

#[test]
fn test_tuple_unpacking() {
    let source = r#"
a, b = 1, 2
a, b = b, a
print(a, b)

fun divmod2(x, y):
    return x // y, x % y

q, r = divmod2(17, 5)
print(q, r, divmod2(9, 2))

grid = [[0, 0], [0, 0]]
grid[0][1], grid[1][0] = 5, 6
print(grid)

struct P:
    x
    y
p = P(0, 0)
p.x, p.y = 9, 8
print(p)

points = []
points.append((1, 2))
points.append((3, 4))
for x, y in points:
    print(x + y)
print(())

fun inside():
    first, rest = "a", [1]
    return first + convert(rest, "text")
print(inside())
"#;
    assert_eq!(
        run_xe(source).unwrap().trim(),
        "2 1\n3 2 [4, 1]\n[[0, 5], [6, 0]]\nP { x: 9, y: 8 }\n3\n7\n[]\na[1]"
    );
}

#[test]
fn test_unpacking_errors() {
    assert!(run_xe("a, b = [1, 2, 3]").unwrap_err().contains("too many values to unpack (expected 2, got 3)"));
    assert!(run_xe("a, b, c = [1, 2]").unwrap_err().contains("not enough values to unpack (expected 3, got 2)"));
    assert!(run_xe("for a, b in range(3):\n    print(a)").unwrap_err().contains("cannot unpack the items of a range"));
    assert!(run_xe("a = 1\nb = 2\na, b += 1").unwrap_err().contains("needs a single target"));
    let source = "try:\n    a, b = 1\ncatch e:\n    print(\"caught:\", e)\n";
    assert_eq!(run_xe(source).unwrap().trim(), "caught: cannot unpack a number value");
}

#[test]
fn test_items_enumerate_zip() {
    let source = r#"
m = {"one": 1, "two": 2}
for k, v in items(m):
    print(k, v)
for i, ch in enumerate("ab", 1):
    print(i, ch)
for x, y in zip([1, 2, 3], ["a", "b"]):
    print(x, y)
print(enumerate(["x"]), items(m), zip([1], [2], [3]))
"#;
    assert_eq!(
        run_xe(source).unwrap().trim(),
        "one 1\ntwo 2\n1 a\n2 b\n1 a\n2 b\n[[0, \"x\"]] [[\"one\", 1], [\"two\", 2]] [[1, 2, 3]]"
    );
}

#[test]
fn test_conditional_expressions() {
    let source = r#"
age = 20
print("adult" if age >= 18 else "minor")
print(1 if false else 2 if false else 3)
label = "big" if age > 100 else "small"
print(label + "!")
mixed = 1 if age > 100 else "one"
print(mixed)
f = lambda n: "even" if n % 2 == 0 else "odd"
print(f(4), f(5))
"#;
    assert_eq!(run_xe(source).unwrap().trim(), "adult\n3\nsmall!\none\neven odd");
}

#[test]
fn test_comprehensions() {
    let source = r#"
m = {"one": 1, "two": 2}
print([x * x for x in range(5)])
print([x for x in range(10) if x % 2 == 0 if x > 2])
print([(i, j) for i in range(3) for j in range(i)])
print({k: v * 10 for k, v in items(m)})
print(sum(x for x in range(101)))
print([w.upper() for w in "a b c".split()])
x = 100
ys = [x for x in range(3)]
print(x, ys)
fun f():
    total = 5
    return [total + i for i in range(3)]
print(f())
fs = [lambda v: v + i for i in range(3)]
print([g(10) for g in fs])
rows = [
    [c for c in word]
    for word in ["ab", "cd"]
]
print(rows)
"#;
    assert_eq!(
        run_xe(source).unwrap().trim(),
        "[0, 1, 4, 9, 16]\n[4, 6, 8]\n[[1, 0], [2, 0], [2, 1]]\n{\"one\": 10, \"two\": 20}\n5050\n[\"A\", \"B\", \"C\"]\n100 [0, 1, 2]\n[5, 6, 7]\n[10, 11, 12]\n[[\"a\", \"b\"], [\"c\", \"d\"]]"
    );
}

#[test]
fn test_string_escapes() {
    let source = r#"
print(length("\u0008"), "\u00e9" == "é", "\x41", length("a\0b"), "\'", "\\q")
print(f"\u00e9{1}\x42")
"#;
    assert_eq!(run_xe(source).unwrap(), "1 true A 3 ' \\q\né1B\n");
}

#[test]
fn test_string_escape_errors() {
    let cases = [
        (r#"print("\q")"#, "unknown escape '\\q'"),
        (r#"print("\d+")"#, "unknown escape '\\d'"),
        (r#"print("\u12")"#, "'\\u' must be followed by 4 hex digits"),
        (r#"print("\xZZ")"#, "'\\x' must be followed by 2 hex digits"),
        (r#"print("\ud800")"#, "'\\ud800' is not a valid character"),
        (r#"print(f"{1}\q")"#, "unknown escape '\\q'"),
    ];
    for (source, expected) in cases {
        let err = run_xe(source).unwrap_err();
        assert!(err.contains(expected), "{source}: {err}");
    }
}

#[test]
fn test_fields_holding_functions_win_over_library_builtins() {
    let source = r#"
struct Task:
    run
struct Job:
    name
    fun run(self):
        return "method " + self.name
fun id(v):
    return v
t = Task(lambda: 42)
m = {"format": lambda x: x * 2, "count": lambda: 7}
print(t.run(), m.format(3), m.count(), id(m).format(4))
print(Job("x").run(), id(Job("y")).run(), {"a": 1}.to_json(), id("7").pad_left(3, "0"))
"#;
    assert_eq!(run_xe(source).unwrap(), "42 6 7 8\nmethod x method y {\"a\":1} 007\n");
}

#[test]
fn test_repeat_lists_and_text() {
    let source = r#"
print([0] * 3, 3 * [1, 2], "ab" * 3, 2 * "x", [] * 5, length("q" * 0))
grid = [[0] * 3 for y in range(2)]
grid[0][1] = 5
print(grid)
shared = [[0] * 2] * 2
shared[0][0] = 9
print(shared)
s = "ab"
s *= 2
xs = [1]
xs *= 3
print(s, xs)
fun twice(v):
    return v * 2
print(twice(4), twice(2.5), twice("hi"), twice([7]))
items = [[1, 2], 3]
items[1] *= 4
items[0] *= 2
print(items)
"#;
    assert_eq!(
        run_xe(source).unwrap(),
        "[0, 0, 0] [1, 2, 1, 2, 1, 2] ababab xx [] 0\n[[0, 5, 0], [0, 0, 0]]\n[[9, 0], [9, 0]]\nabab [1, 1, 1]\n8 5 hihi [7, 7]\n[[1, 2, 1, 2], 12]\n"
    );
}

#[test]
fn test_repeat_errors() {
    let cases = [
        ("x = [1] * -1", "repeat count must not be negative, got -1"),
        ("x = \"a\" * 1.5", "repeat count must be a whole number, got 1.5"),
        ("x = [1] * \"a\"", "operator '*' is not defined for list and text"),
        ("x = [1] * [2]", "operator '*' is not defined for list and list"),
        ("x = [0] * 9000000000000000000", "out of memory while repeating a list"),
        ("fun f(a, b):\n    return a * b\nprint(f(\"a\", \"b\"))", "operator '*' is not defined for text and text"),
    ];
    for (source, expected) in cases {
        let err = run_xe(source).unwrap_err();
        assert!(err.contains(expected), "{source}: {err}");
    }
}

#[test]
fn test_get_any_all() {
    let source = r##"
counts = {}
for w in split("a b a c a b"):
    counts[w] = get(counts, w, 0) + 1
print(counts, get(counts, "z"), get(counts, "z", "-"), counts.get("a", 0))
grid = {[0, 0]: "#"}
print(get(grid, [0, 0], "."), get(grid, [5, 5], "."))
print(any([0, "", 3]), any([]), all([1, "x"]), all([]), all([1, 0]), any("ab"), all(set([1, 2])))
print(any([x > 3 for x in [1, 5]]), all([x > 3 for x in [1, 5]]))
check = all
print(check([true, true]))
"##;
    assert_eq!(
        run_xe(source).unwrap(),
        "{\"a\": 3, \"b\": 2, \"c\": 1} none - 3\n# .\ntrue false true true false true true\ntrue false\ntrue\n"
    );
    let err = run_xe("print(get([1], 0))").unwrap_err();
    assert!(err.contains("get() expected a map, got list"), "{err}");
}

#[test]
fn test_gcd_lcm() {
    let source = r#"
print(gcd(12, 18), gcd(-12, 18), gcd(0, 0), gcd(7), gcd([12, 18, 27]), gcd(12.0, 8), gcd([]))
print(lcm(4, 6), lcm(-4, 6), lcm(0, 5), lcm([2, 3, 4, 5]), lcm(21, 6, 4), lcm([]))
f = lcm
print(f(3, 5))
"#;
    assert_eq!(run_xe(source).unwrap(), "6 6 0 7 3 4 0\n12 12 0 60 84 1\n15\n");
    let cases = [
        ("print(gcd(1.5, 2))", "gcd() argument must be a whole number, got 1.5"),
        ("print(gcd(\"a\", 2))", "gcd() expected numbers, got text"),
        ("print(lcm(2 ** 62, 3))", "lcm() result is too large for a 64-bit integer"),
        ("print(gcd(-9223372036854775807 - 1, 0))", "gcd() result 9223372036854775808 is too large"),
    ];
    for (source, expected) in cases {
        let err = run_xe(source).unwrap_err();
        assert!(err.contains(expected), "{source}: {err}");
    }
}

#[test]
fn test_multiline_strings() {
    let source = "text = \"\"\"first line\n  second \"quoted\" and \"\"two\"\"\nthird\\tend\\\n joined\"\"\"\nprint(text)\nprint(length(\"\"\"a\nb\"\"\"), \"\"\"\"\"\" == \"\")\nif true:\n    s = \"\"\"\nnot indented\n    still inside\"\"\"\n    print(s)\nprint(\"after\")\nname = \"XE\"\nprint(f\"\"\"Hi {name}\ntotal {1 + 2} {{x}} \"q\" \"\"\")\n";
    assert_eq!(
        run_xe(source).unwrap(),
        "first line\n  second \"quoted\" and \"\"two\"\"\nthird\tend joined\n3 true\n\nnot indented\n    still inside\nafter\nHi XE\ntotal 3 {x} \"q\" \n"
    );
}

#[test]
fn test_multiline_string_errors_and_lines() {
    let err = run_xe("x = 1\ns = \"\"\"never closed\nprint(1)\n").unwrap_err();
    assert!(err.contains("line 2, column 5: unterminated string"), "{err}");

    let err = run_xe("s = \"\"\"a\nb\nc\"\"\"\nprint(undefined_name)\n").unwrap_err();
    assert!(err.contains("line 4, column 7: undefined variable 'undefined_name'"), "{err}");

    let err = run_xe("s = \"\"\"a\nb\"\"\"\nprint(1 / 0)\n").unwrap_err();
    assert!(err.contains("at line 3: division by zero"), "{err}");

    let err = run_xe("x = f\"\"\"a {1 +\n2} b\"\"\"\n").unwrap_err();
    assert!(err.contains("must be on one line"), "{err}");
}

#[test]
fn test_finally() {
    let source = r#"
fun pick(x):
    try:
        if x > 0:
            return "positive"
        return "other"
    finally:
        print("finally", x)

print(pick(1))
print(pick(-1))

fun override():
    try:
        return 1
    finally:
        return 2
print(override())

for i in range(5):
    try:
        if i == 1:
            continue
        if i == 3:
            break
        print("loop", i)
    finally:
        print("cleanup", i)

try:
    try:
        error("inner")
    finally:
        print("inner finally")
catch e:
    print("caught", e)

try:
    error("first")
catch e:
    print("handler", e)
finally:
    print("after handler")

fun swallow():
    for i in range(3):
        try:
            error("x")
        finally:
            continue
    return "swallowed"
print(swallow())

fun assigned():
    try:
        v = 1
    finally:
        w = 2
    return v + w
print(assigned())
"#;
    assert_eq!(
        run_xe(source).unwrap().trim(),
        "finally 1\npositive\nfinally -1\nother\n2\nloop 0\ncleanup 0\ncleanup 1\nloop 2\ncleanup 2\ncleanup 3\ninner finally\ncaught inner\nhandler first\nafter handler\nswallowed\n3"
    );
}

#[test]
fn test_finally_with_uncaught_errors() {
    let source = "fun f():\n    try:\n        error(\"deep\")\n    finally:\n        print(\"cleanup\")\n        x = 1\nf()\n";
    let output = xe_command_output(source);
    assert!(output.0.contains("cleanup"), "{output:?}");
    assert!(output.1.contains("at line 3: deep"), "{output:?}");

    let source = "try:\n    error(\"a\")\ncatch e:\n    error(\"handler \" + e)\nfinally:\n    print(\"fin\")\n";
    let output = xe_command_output(source);
    assert!(output.0.contains("fin"), "{output:?}");
    assert!(output.1.contains("at line 4: handler a"), "{output:?}");
}

fn xe_command_output(source: &str) -> (String, String) {
    let id = get_unique_id();
    let temp_dir = std::env::temp_dir().join(format!("xe_output_test_{id}"));
    let _ = fs::create_dir_all(&temp_dir);
    let xe_file = temp_dir.join("input.xe");
    fs::write(&xe_file, source).unwrap();
    let output = xe_command().arg("run").arg(&xe_file).output().unwrap();
    let _ = fs::remove_dir_all(&temp_dir);
    (
        String::from_utf8_lossy(&output.stdout).to_string(),
        String::from_utf8_lossy(&output.stderr).to_string(),
    )
}

#[test]
fn test_try_errors() {
    let err = run_xe("try:\n    pass\nprint(1)\n").unwrap_err();
    assert!(err.contains("expected 'catch' or 'finally'"), "{err}");
    let err = run_xe("fun f():\n    try:\n        v = 1\n    finally:\n        print(v)\n").unwrap_err();
    assert!(err.contains("might not be assigned"), "{err}");
}

#[test]
fn test_constants() {
    let source = r#"
const LIMIT = 3
const NAMES = ["a", "b"]
NAMES.append("c")
fun double():
    return LIMIT * 2
fun shadow(LIMIT):
    LIMIT = LIMIT + 1
    return LIMIT
print(LIMIT, NAMES, double(), shadow(10), [LIMIT for LIMIT in range(2)], LIMIT)
"#;
    assert_eq!(run_xe(source).unwrap().trim(), "3 [\"a\", \"b\", \"c\"] 6 11 [0, 1] 3");
    let rust_code = compile_xe("const PI = 3.14\nprint(PI)\n").unwrap();
    assert!(rust_code.contains("let mut l_xe_m0_PI: XeNum"), "{rust_code}");
}

#[test]
fn test_constant_errors() {
    let cases = [
        "const X = 1\nX = 2",
        "const X = 1\nX += 2",
        "const X = 1\nX, y = 1, 2",
        "const X = 1\nfor X in range(2):\n    print(X)",
        "const X = 1\nfun f():\n    global X\n    X = 3",
        "const X = 1\nfun f():\n    X = 3",
        "const X = 1\ntry:\n    error(\"e\")\ncatch KeyError as X:\n    pass",
        "const X = 1\nconst X = 2",
    ];
    for source in cases {
        let err = run_xe(source).unwrap_err();
        assert!(err.contains("cannot assign to constant 'X'"), "{source}: {err}");
    }
    for source in ["fun f():\n    const Y = 1", "if true:\n    const Y = 1"] {
        let err = run_xe(source).unwrap_err();
        assert!(err.contains("'const' can only be used at the top level"), "{source}: {err}");
    }
}

#[test]
fn test_constants_across_modules() {
    let geo = "const PI = 3.14\nconst TAGS = [\"x\"]\nfun area(r):\n    return PI * r * r\n";
    let output = run_xe_project(
        "main.xe",
        &[
            (
                "main.xe",
                "import geo\nfrom geo import PI, TAGS\nTAGS.append(\"y\")\nprint(geo.PI, PI, geo.area(1), TAGS)\n",
            ),
            ("geo.xe", geo),
        ],
    )
    .unwrap();
    assert_eq!(output.trim(), "3.14 3.14 3.14 [\"x\", \"y\"]");

    for main in [
        "import geo\ngeo.PI = 3\n",
        "import geo\ngeo.PI += 1\n",
        "import geo\na, geo.PI = 1, 2\n",
        "from geo import PI\nfun f():\n    PI = 3\n",
    ] {
        let err = run_xe_project("main.xe", &[("main.xe", main), ("geo.xe", geo)]).unwrap_err();
        assert!(err.contains("cannot assign to constant 'PI'"), "{main}: {err}");
    }
}

#[test]
fn test_one_line_blocks_and_semicolons() {
    let source = r#"
x = 3
if x > 2: print("big")
elif x > 1: print("medium")
else: print("small")
fun sq(n): return n * n
print(sq(4))
n = 3
while n > 0: n -= 1
print(n)
a = 1; b = 2; print(a + b);
for v in [1, 2]: print("v", v); print("w", v)
repeat 2 times: print("rep")
try: error("q")
catch e: print("caught", e)
finally: print("done")
struct P:
    x
    fun get(self): return self.x
print(P(9).get())
fun early(): return; print("unreachable")
print(early())
"#;
    assert_eq!(
        run_xe(source).unwrap().trim(),
        "big\n16\n0\n3\nv 1\nw 1\nv 2\nw 2\nrep\nrep\ncaught q\ndone\n9\nnone"
    );
    for source in [
        "if true: if true: print(1)",
        "x = 1; if x: print(1)",
        "if true: for i in []: pass",
        "pass; enum E:\n    A",
        "if true: match 1:\n    case 1:\n        pass",
        "x = 1; test \"t\":\n    pass",
    ] {
        let err = run_xe(source).unwrap_err();
        assert!(err.contains("must start on its own line"), "{source}: {err}");
    }
    assert_eq!(run_xe("enum = 3; match = 4; test = 5\nif true: print(enum, match, test)").unwrap(), "3 4 5\n");
    assert!(run_xe("print(fooxe_v_2Ab_c)").unwrap_err().contains("undefined variable 'fooxe_v_2Ab_c'"));
}

#[test]
fn test_top_level_variables_keep_their_meaning() {
    let source = r#"
count = 0
fun bump():
    global count
    count += 1
limit = 3
fun reads():
    return limit * 2
bump()
bump()
limit = 10
k = 2
f = lambda v: v * k
k = 5
total = 0
for i in range(5):
    total += i
words = []
n = 0
while true:
    n += 1
    if n > 2:
        break
    append(words, f"w{n}")
a, b = 1, 2
a, b = b, a
if total > 3:
    q = "big"
else:
    q = "small"
try:
    t = 1
    error("boom")
catch e:
    t = 2
print(count, reads(), f(3), total, words, n, a, b, q, t, e)
"#;
    assert_eq!(run_xe(source).unwrap(), "2 20 15 10 [\"w1\", \"w2\"] 3 2 1 big 2 boom\n");
    for source in [
        "print(x)\nx = 1\n",
        "if length(args()) > 5:\n    y = 2\nprint(y)\n",
        "while false:\n    w = 1\nprint(w)\n",
        "try:\n    error(\"x\")\n    c = 3\ncatch e:\n    pass\nprint(c)\n",
    ] {
        let err = run_xe(source).unwrap_err();
        assert!(err.contains("was used before it was assigned"), "{source}: {err}");
    }
}

#[test]
fn test_slices_with_a_step() {
    let source = r#"
xs = [0, 1, 2, 3, 4, 5, 6]
print(xs[::-1], xs[::2], xs[1::3], xs[5:1:-2], xs[-1:-8:-3], xs[:3:], xs[9:0:-1], xs[2:5:-1])
print("héllo"[::-1], "abcdef"[1::2], "abc"[::])
fun flip(text):
    return text[::-1]
fun evens(items, step = 2):
    return items[::step]
print(flip("xe"), evens(xs), evens(xs, -3))
"#;
    assert_eq!(
        run_xe(source).unwrap(),
        "[6, 5, 4, 3, 2, 1, 0] [0, 2, 4, 6] [1, 4] [5, 3] [6, 3, 0] [0, 1, 2] [6, 5, 4, 3, 2, 1] []\nolléh bdf abc\nex [0, 2, 4, 6] [6, 3, 0]\n"
    );
    let err = run_xe("n = 0\nprint([1, 2][::n])").unwrap_err();
    assert!(err.contains("slice step cannot be zero"), "{err}");
    let err = run_xe("print([1, 2][::0.5])").unwrap_err();
    assert!(err.contains("slice step"), "{err}");
}

#[test]
fn test_list_and_index_of() {
    let source = r#"
print(list("abc"), list(), list(set([3])), list({"a": 1, "b": 2}), list(range(3)))
xs = [5, [1, 2], "x", 5]
copied = list(xs)
append(copied, 9)
print(length(xs), length(copied))
print(index_of(xs, 5), index_of(xs, [1, 2]), index_of(xs, "y"), xs.index_of("x"), index_of("héllo", "l"))
find_it = index_of
print(find_it([1, 2], 2))
"#;
    assert_eq!(
        run_xe(source).unwrap(),
        "[\"a\", \"b\", \"c\"] [] [3] [\"a\", \"b\"] [0, 1, 2]\n4 5\n0 1 -1 2 2\n1\n"
    );
    assert_eq!(run_xe("list = [1]\nfun size(list):\n    return length(list)\nprint(list, size(list))").unwrap(), "[1] 1\n");
    let err = run_xe("print(index_of(5, 1))").unwrap_err();
    assert!(err.contains("index_of() expected a list or text, got number"), "{err}");
}

#[test]
fn test_sorted_and_min_max_with_key() {
    let source = r#"
xs = [3, 1, 2]
ys = sorted(xs)
print(xs, ys, sorted("cab"), sorted(set([5, 4])), sorted({"b": 1, "a": 2}))
pairs = [["b", 3], ["a", 9], ["c", 1]]
print(sorted(pairs, key = lambda p: p[1]), pairs)
print(max("abc"), min("bca"), max(set([2, 9, 4])), max({"x": 1, "z": 2}))
print(min(pairs, key = lambda p: p[1]), max(pairs, key = lambda p: p[1]))
print(max("apple", "fig", "kiwi", key = length), min(["bb", "a", "cc"], key = length))
print(max([[1, "a"], [1, "b"]], key = lambda p: p[0]))
print(pairs.sorted(key = lambda p: p[0]), xs.max(), min(4, 2.5))
f = sorted
print(f([2, 1]))
"#;
    assert_eq!(
        run_xe(source).unwrap(),
        "[3, 1, 2] [1, 2, 3] [\"a\", \"b\", \"c\"] [4, 5] [\"a\", \"b\"]\n[[\"c\", 1], [\"b\", 3], [\"a\", 9]] [[\"b\", 3], [\"a\", 9], [\"c\", 1]]\nc a 9 z\n[\"c\", 1] [\"a\", 9]\napple a\n[1, \"a\"]\n[[\"a\", 9], [\"b\", 3], [\"c\", 1]] 3 2.5\n[1, 2]\n"
    );
    let cases = [
        ("print(min([], key = length))", "min() of an empty list"),
        ("print(sorted([1], reverse = true))", "sorted() accepts only one keyword argument, 'key' (got 'reverse')"),
        ("print(max([1], key = 3))", "expected function, got number"),
    ];
    for (source, expected) in cases {
        let err = run_xe(source).unwrap_err();
        assert!(err.contains(expected), "{source}: {err}");
    }
}

#[test]
fn test_heap() {
    let source = r#"
h = []
for x in [5, 1, 8, 3, 9, 2, 7]:
    heap_push(h, x)
out = []
while length(h) > 0:
    out.append(heap_pop(h))
print(out)
graph = {"a": [["b", 7], ["c", 2]], "c": [["b", 3], ["d", 8]], "b": [["d", 1]], "d": []}
dist = {"a": 0}
queue = [[0, "a"]]
while queue:
    d, node = heap_pop(queue)
    if d > get(dist, node, d):
        continue
    for next, w in graph[node]:
        nd = d + w
        if nd < get(dist, next, nd + 1):
            dist[next] = nd
            queue.heap_push([nd, next])
print(dist)
s = sort([4, 2, 9, 1])
print(heap_pop(s), heap_pop(s), s[0])
words = []
for w in ["pear", "fig", "apple"]:
    heap_push(words, [length(w), w])
print(heap_pop(words), heap_pop(words))
"#;
    assert_eq!(
        run_xe(source).unwrap(),
        "[1, 2, 3, 5, 7, 8, 9]\n{\"a\": 0, \"b\": 5, \"c\": 2, \"d\": 6}\n1 2 4\n[3, \"fig\"] [4, \"pear\"]\n"
    );
    let cases = [
        ("x = heap_pop([])", "heap_pop() called on an empty list"),
        ("x = [1]\nheap_push(x, \"a\")", "heap_push() cannot compare text and number"),
    ];
    for (source, expected) in cases {
        let err = run_xe(source).unwrap_err();
        assert!(err.contains(expected), "{source}: {err}");
    }
}

#[test]
fn test_list_as_queue() {
    let source = r#"
q = [1, 2, 3]
print(pop(q, 0), q)
insert(q, 0, 9)
append(q, 4)
print(q, q[1:3], q[-1], reverse(q), sorted(q), copy(q) + [0])
seen = 0
queue = [0]
while queue and seen < 100000:
    v = pop(queue, 0)
    seen += 1
    append(queue, v + 1)
print(seen, length(queue))
"#;
    assert_eq!(
        run_xe(source).unwrap(),
        "1 [2, 3]\n[4, 3, 2, 9] [2, 3] 4 [4, 3, 2, 9] [2, 3, 4, 9] [4, 3, 2, 9, 0]\n100000 1\n"
    );
}

#[test]
fn test_text_indexing_across_lengths_and_characters() {
    let source = r##"
s = "héllo wörld ✓ 日本語"
print(length(s), s[1], s[-1], s[12], s[1:5], s[-3:], s[100:] == "")
long = ""
for i in range(200):
    long += "aé✓"[i % 3]
print(length(long), long[63], long[64], long[65], long[127], long[128], long[199], long[-1])
print(long[60:70], length(long[60:70]), long[195:500])
ok = true
for i in range(length(long)):
    if long[i] != "aé✓"[i % 3]:
        ok = false
print(ok)
t = "abcdefghijklmnopqrstuv"
t += "w"
print(length(t), t[22], t[-2], t[5:8])
u = "日本語日本語日本"
u += "x"
print(u, length(u), u[8], u[2:4])
k = "ab"
k2 = k
k += "c"
print(k, k2)
big = "x" * 100 + "é"
print(length(big), big[100], big[99], big[50:52])
"##;
    assert_eq!(
        run_xe(source).unwrap(),
        "17 é 語 ✓ éllo 日本語 true\n200 a é ✓ é ✓ é é\naé✓aé✓aé✓a 10 aé✓aé\ntrue\n23 w v fgh\n日本語日本語日本x 9 x 語日\nabc ab\n101 é x xx\n"
    );
}

#[test]
fn test_float_equality_matches_map_keys() {
    let source = r##"
x = 0.1 + 0.2
print(x == 0.3, x != 0.3, has_key({0.3: 1}, x), 0.3 in [x], 0.3 in set([x]))
print(1000000000000000.0 == 1000000000000000.1, [0.1 + 0.2] == [0.3], {"a": x} == {"a": 0.3})
print(-0.0 == 0.0, 2.0 == 2, has_key({2: 1}, 2.0), 0.5 + 0.25 == 0.75)
nan = convert("nan", "number")
print(nan == nan, nan != nan)
m = {}
m[x] = "sum"
m[0.3] = "literal"
print(length(m), abs(x - 0.3) < 1e-9)
"##;
    let expected = "false true false false false\n\
                    false false false\n\
                    true true true true\n\
                    false true\n\
                    2 true\n";
    assert_eq!(run_xe(source).unwrap(), expected);
    assert_eq!(compile_and_run_binary(source).unwrap(), expected);
}


#[test]
fn test_enums() {
    let source = r#"
enum Color:
    Red
    Green
    Blue

enum Shape:
    Circle(radius)
    Rect(width, height)
    Empty

    fun area(self):
        match self:
            case Shape.Circle(r):
                return 3 * r * r
            case Shape.Rect(w, h):
                return w * h
            case _:
                return 0

    fun describe(self):
        return f"{self} has area {self.area()}"

print(Color.Red, Color.Red == Color.Red, Color.Red == Color.Blue, type(Color.Red))
c = Shape.Circle(2)
r = Shape.Rect(width = 2, height = 3)
print(c, r, Shape.Empty, c.radius, r.height)
print(c.area(), r.area(), Shape.Empty.area())
print(Shape.Circle(2) == c, Shape.Circle(3) == c, c == Color.Red)
lights = {Color.Red: "stop", Color.Green: "go"}
print(lights[Color.Red], lights, keys(lights))
print([s.describe() for s in [c, r, Shape.Empty]])
make = Shape.Circle
print(make(5), make(radius = 6))
"#;
    assert_eq!(
        run_xe(source).unwrap().trim(),
        "Color.Red true false enum\n\
Shape.Circle(radius: 2) Shape.Rect(width: 2, height: 3) Shape.Empty 2 3\n\
12 6 0\n\
true false false\n\
stop {Color.Red: \"stop\", Color.Green: \"go\"} [Color.Red, Color.Green]\n\
[\"Shape.Circle(radius: 2) has area 12\", \"Shape.Rect(width: 2, height: 3) has area 6\", \"Shape.Empty has area 0\"]\n\
Shape.Circle(radius: 5) Shape.Circle(radius: 6)"
    );
}

#[test]
fn test_enum_methods_with_match() {
    let source = r#"
enum Shape:
    Circle(radius)
    Square(side)

    fun area(self):
        match self:
            case Shape.Circle(r):
                return 3 * r * r
            case Shape.Square(s):
                return s * s
            case _:
                return 0

print(Shape.Square(3).area())
"#;
    assert_eq!(run_xe(source).unwrap().trim(), "9");
}

#[test]
fn test_enum_errors() {
    let shapes = "enum Color:\n    Red\n    Green\nenum Shape:\n    Circle(radius)\n    Rect(width, height)\n";
    let cases = [
        ("print(Color.Purple)", "enum 'Color' has no variant 'Purple'"),
        ("x = Color", "enum 'Color' cannot be used as a value"),
        ("c = Shape.Circle(1)\nc.radius = 2", "enum values cannot be changed"),
        ("fun f(s):\n    s.radius = 5\nf(Shape.Circle(1))", "enum values cannot be changed"),
        ("print(Color.Red())", "'Color.Red' has no fields"),
        ("print(Shape.Circle())", "function 'Shape.Circle' expects 1 argument, got 0"),
        ("print(Shape.Rect(width = 1, depth = 2))", "variant 'Shape.Rect' has no field named 'depth'"),
        ("m = {Shape.Circle(1): 1}", "Shape.Circle has fields, so it cannot be used as a map key"),
        ("fun f(s):\n    return s.width\nprint(f(Shape.Circle(1)))", "Shape.Circle has no field 'width'"),
        ("print(Shape.Circle(1).depth)", "Shape.depth"),
    ];
    for (source, expected) in cases {
        let err = run_xe(&format!("{shapes}{source}\n")).unwrap_err();
        assert!(err.contains(expected), "{source}: {err}");
    }
    let definitions = [
        ("enum E:\n    A\n    A", "duplicate parameter or field name 'A'"),
        ("enum E:\n    A(x)\n    fun x(self):\n        return 1", "duplicate parameter or field name 'x'"),
        ("enum E:\n    pass", "needs at least one variant"),
        ("enum E:\n    A\nstruct E:\n    x", "'E' is already defined"),
        ("enum E:\n    A\n    fun f():\n        return 1", "must take the enum value as its first parameter"),
        ("fun f():\n    enum E:\n        A", "top level"),
    ];
    for (source, expected) in definitions {
        let err = run_xe(source).unwrap_err();
        assert!(err.contains(expected), "{source}: {err}");
    }
}

#[test]
fn test_match_patterns() {
    let source = r#"
enum Color:
    Red
    Blue

fun classify(x):
    match x:
        case 0:
            return "zero"
        case -1:
            return "minus one"
        case 1 | 2 | 3:
            return "small"
        case n if type(n) == "number" and n > 100:
            return f"big {n}"
        case "hi" | "hello":
            return "greeting"
        case true:
            return "yes"
        case none:
            return "nothing"
        case []:
            return "empty list"
        case [only]:
            return f"one item {only}"
        case [first, *rest]:
            return f"first {first}, rest {rest}"
        case Color.Red:
            return "red"
        case _:
            return "other"

for v in [0, -1, 2, 500, 50, "hi", true, none, [], [7], [1, 2, 3], Color.Red, Color.Blue]:
    print(classify(v))

match [1, [2, 3]]:
    case [a, [b, c]]:
        print("nested", a, b, c)

match [1, 2, 3, 4]:
    case [first, *middle, last]:
        print(first, middle, last)

match [1, 2]:
    case [*_, 2]:
        print("ends with 2")

match 42:
    case "nope":
        print("no")
print("after no match")

value = 7
match value:
    case n:
        captured = n * 2
print(captured, n)
"#;
    assert_eq!(
        run_xe(source).unwrap().trim(),
        "zero\nminus one\nsmall\nbig 500\nother\ngreeting\nyes\nnothing\nempty list\none item 7\n\
first 1, rest [2, 3]\nred\nother\nnested 1 2 3\n1 [2, 3] 4\nends with 2\nafter no match\n14 7"
    );
}

#[test]
fn test_match_struct_patterns_and_control_flow() {
    let source = r#"
struct Point:
    x
    y

fun where(p):
    match p:
        case Point(0, 0):
            return "origin"
        case Point(x, 0):
            return f"on x axis at {x}"
        case Point(y = 1 | 2, x = x):
            return f"low at {x}"
        case Point(x, y):
            return f"at {x}, {y}"
        case _:
            return "not a point"

print(where(Point(0, 0)), where(Point(3, 0)), where(Point(4, 2)), where(Point(2, 5)), where(5))

for i in range(5):
    match i:
        case 3:
            break
        case 1:
            continue
    print(i)

fun pick(x):
    match x:
        case 1:
            y = "one"
        case _:
            y = "many"
    return y

print(pick(1), pick(9))

try:
    match 1:
        case 1:
            error("boom")
catch e:
    print("caught", e)

match = 3
print(match)
fun twice(match):
    return match * 2
print(twice(4))
enum = 5
print(enum)
"#;
    assert_eq!(
        run_xe(source).unwrap().trim(),
        "origin on x axis at 3 low at 4 at 2, 5 not a point\n0\n2\none many\ncaught boom\n3\n8\n5"
    );
}

#[test]
fn test_match_errors() {
    let cases = [
        ("enum C:\n    Red\nmatch C.Red:\n    case C.Red():\n        print(1)", "use 'case C.Red:'"),
        ("enum C:\n    Red\nmatch 1:\n    case C.Purple:\n        print(1)", "enum 'C' has no variant 'Purple'"),
        ("match 1:\n    case foo(a):\n        print(1)", "needs a struct or an enum variant"),
        ("struct P:\n    x\nmatch 1:\n    case P(a, b):\n        print(1)", "'P' has 1 fields, but the pattern matches 2"),
        ("struct P:\n    x\nmatch 1:\n    case P(z = 1):\n        print(1)", "'P' has no field 'z'"),
        ("match 1:\n    case [a] | b:\n        print(1)", "must bind the same names"),
        ("match [1, 2]:\n    case [a, a]:\n        print(1)", "'a' is bound more than once"),
        ("match [1]:\n    case [*a, *b]:\n        print(1)", "only have one '*' item"),
        ("match 1:\n    print(1)", "expected 'case'"),
        ("match 1:\nprint(1)", "indented block of 'case' clauses"),
        (
            "fun f(x):\n    match x:\n        case 1:\n            y = 1\n    return y\nprint(f(1))",
            "might not be assigned",
        ),
    ];
    for (source, expected) in cases {
        let err = run_xe(source).unwrap_err();
        assert!(err.contains(expected), "{source}: {err}");
    }
}

#[test]
fn test_enums_and_match_across_modules() {
    let output = run_xe_project(
        "main.xe",
        &[
            (
                "main.xe",
                r#"import shapes
from shapes import Shape, Light

s = shapes.Shape.Circle(2)
t = Shape.Rect(width = 2, height = 5)
print(s, t, s.area(), t.area(), Light.Red)

fun name(shape):
    match shape:
        case shapes.Shape.Circle(r):
            return f"circle {r}"
        case Shape.Rect(height = h):
            return f"rect of height {h}"
        case _:
            return "?"

print(name(s), name(t), shapes.describe(Light.Green))
match shapes.LIMIT:
    case shapes.LIMIT:
        print("limit matched")
"#,
            ),
            (
                "shapes.xe",
                r#"LIMIT = 10

enum Light:
    Red
    Green

enum Shape:
    Circle(radius)
    Rect(width, height)

    fun area(self):
        match self:
            case Shape.Circle(r):
                return 3 * r * r
            case Shape.Rect(w, h):
                return w * h

fun describe(light):
    match light:
        case Light.Red:
            return "stop"
        case Light.Green:
            return "go"
"#,
            ),
        ],
    )
    .unwrap();
    assert_eq!(
        output.trim(),
        "Shape.Circle(radius: 2) Shape.Rect(width: 2, height: 5) 12 10 Light.Red\ncircle 2 rect of height 5 go\nlimit matched"
    );
}

#[test]
fn test_same_named_enums_and_structs_in_two_modules_stay_apart() {
    let shared = "enum E:\n    A\n    B(x)\n\nstruct P:\n    x\n";
    let output = run_xe_project(
        "main.xe",
        &[
            (
                "main.xe",
                r#"import a
import b

m = {a.E.A: 1, b.E.A: 2}
print(length(m), m[a.E.A], m[b.E.A])
print(a.E.A == b.E.A, a.E.A == a.E.A, a.E.B(1) == b.E.B(1), a.E.B(1) == a.E.B(1))
print(a.P(x = 1) == b.P(x = 1), a.P(x = 1) == a.P(x = 1))
match b.E.B(3):
    case a.E.B(x):
        print("a", x)
    case b.E.B(x):
        print("b", x)
match a.P(x = 5):
    case b.P(x = v):
        print("b", v)
    case a.P(x = v):
        print("a", v)
print(a.E.A, b.E.B(2), b.P(x = 1))
"#,
            ),
            ("a.xe", shared),
            ("b.xe", shared),
        ],
    )
    .unwrap();
    assert_eq!(
        output,
        "2 1 2\nfalse true false true\nfalse true\nb 3\na 5\nE.A E.B(x: 2) P { x: 1 }\n"
    );
}

#[test]
fn test_enums_with_sets_json_and_one_line_cases() {
    let source = r#"
enum Color:
    Red
    Green
enum Shape:
    Circle(radius)
    Empty
seen = set([Color.Red, Color.Red, Color.Green])
grid = {[1, 2]: Color.Red, Color.Green: "g"}
print(length(seen), Color.Red in seen, grid[[1, 2]], grid[Color.Green], has_key(grid, Color.Red))
match 1.0:
    case 1: print("one")
    case _: print("other")
total = 0
for v in [Shape.Circle(2), Shape.Empty, 7, [1, 2, 3]]:
    match v:
        case Shape.Circle(r): total += r
        case Shape.Empty: total += 100
        case [first, *rest]: total += first + length(rest)
        case n if n > 5: total += n
match [1, 2]:
    case [a, b]:
        pair = a + b
print(total, pair)
"#;
    assert_eq!(run_xe(source).unwrap(), "2 true Color.Red g false\none\n112 3\n");
    let err = run_xe("enum Color:\n    Red\nprint(to_json(Color.Red))\n").unwrap_err();
    assert!(err.contains("cannot convert the enum value Color.Red to JSON"), "{err}");
    let err = run_xe("enum S:\n    C(r)\ns = set([S.C(1)])\n").unwrap_err();
    assert!(err.contains("S.C has fields, so it cannot be used as a map key or set item"), "{err}");
}


#[test]
fn test_closures_capture_by_reference() {
    let source = r#"
fun make_counter():
    count = 0
    fun increment(step = 1):
        nonlocal count
        count += step
        return count
    return increment

c = make_counter()
c()
c()
other = make_counter()
print(c(10), other(), c())

fun late():
    x = 1
    get = lambda: x
    x = 2
    return get()

fun shared():
    total = 0
    fun add(n):
        nonlocal total
        total += n
    fun read():
        return total
    add(5)
    add(7)
    return read()

fun make_adder(n):
    fun add(x):
        return x + n
    return add

add5 = make_adder(5)
print(late(), shared(), add5(1), make_adder(10)(1))

fun forward():
    fun helper():
        return total * 2
    total = 21
    return helper()

fun shadow():
    x = "outer"
    fun inner():
        x = "inner"
        return x
    return inner() + " " + x

fun deep():
    level = 1
    fun middle():
        fun innermost():
            nonlocal level
            level += 1
            return level
        return innermost
    g = middle()
    g()
    return g()

print(forward(), shadow(), deep())
"#;
    assert_eq!(run_xe(source).unwrap().trim(), "12 1 13\n2 12 6 11\n42 inner outer 3");
}

#[test]
fn test_nested_functions() {
    let source = r#"
fun fact_of(n):
    fun fact(k):
        if k <= 1:
            return 1
        return k * fact(k - 1)
    return fact(n)

fun parity(n):
    fun is_even(k):
        if k == 0:
            return true
        return is_odd(k - 1)
    fun is_odd(k):
        if k == 0:
            return false
        return is_even(k - 1)
    return is_even(n)

struct Account:
    balance = 0
    fun history(self):
        log = []
        fun record(kind, amount):
            log.append(f"{kind} {amount}")
            self.balance += amount
        record("deposit", 10)
        record("bonus", 5)
        return log

fun defaults():
    base = 100
    fun f(a, b = base, c = 3):
        return a + b + c
    base = 200
    return [f(1), f(1, c = 0), f(b = 1, a = 1)]

fun named():
    fun inner():
        pass
    return inner

fun early():
    fun get():
        return value
    try:
        get()
    catch e:
        print(e)
    value = 3
    return get()

a = Account()
print(fact_of(10), parity(10), parity(7))
print(a.history(), a.balance, defaults())
print(named(), early())
"#;
    assert_eq!(
        run_xe(source).unwrap().trim(),
        "3628800 true false\n[\"deposit 10\", \"bonus 5\"] 15 [204, 201, 5]\nvariable 'value' was used before it was assigned\n<function named.inner> 3"
    );
}

#[test]
fn test_booleans_count_as_one_and_zero_in_arithmetic() {
    let source = r#"
c = 0
x = 0
c += x == 0
print(c)
print(true + true, true * 3, 5 - true, true / 2, -true, 2 ** false, 7 % true, 7 // true)
print(sum([v > 1 for v in [1, 2, 3]]), sum(n % 2 == 1 for n in [3, 1, 4]))
fun f(a, b):
    return a + b
print(f(true, true), f(1, false), f("a", true))
print("n" + true, [1] * true, "ab" * true)
d = {"k": true}
print(d["k"] + 1, d["k"] * 2.5)
count = 0
for n in [3, 1, 4, 1, 5]:
    count += n > 2
print(count)
"#;
    assert_eq!(
        run_xe(source).unwrap(),
        "1\n2 3 4 0.5 -1 1 0 7\n2 2\n2 1 atrue\nntrue [1] ab\n2 2.5\n3\n"
    );
    assert!(run_xe("print(true & false)").unwrap_err().contains("not defined for boolean and boolean"));
}

#[test]
fn test_variadic_arguments() {
    let source = r#"
fun total(*nums):
    s = 0
    for n in nums:
        s += n
    return s

fun opt(a, b=10, *rest):
    print(a, b, rest)

print(total(), total(1, 2, 3))
opt(1)
opt(1, 2, 3, 4)
opt(a=5)
opt(1, b=7)
f = opt
f(9)
f(9, 8, 7, 6)

struct Bag:
    items = []
    fun add(self, *things):
        for t in things:
            self.items.append(t)
        return length(self.items)

b = Bag()
print(b.add(1, 2, 3), b.add(), b.items)

fun outer():
    fun inner(x, *more):
        return [x, more]
    h = inner
    print(inner(1), inner(1, 2, 3), h(7, 8))
outer()

fun fresh(*xs):
    xs.append(1)
    return xs
print(fresh(), fresh())
g = total
fun need(a, *rest):
    return rest
h = need
try:
    h()
catch e:
    print(e)
"#;
    assert_eq!(
        run_xe(source).unwrap(),
        "0 6\n1 10 []\n1 2 [3, 4]\n5 10 []\n1 7 []\n9 10 []\n9 8 [7, 6]\n3 3 [1, 2, 3]\n[1, []] [1, [2, 3]] [7, [8]]\n[1] [1]\nfunction 'need' expects at least 1 argument, got 0\n"
    );
    let source = r#"
fun a(x = total(1, 2)):
    return x
fun none_given(x = total()):
    return x
fun total(*n):
    return length(n)
fun tag(t, *xs):
    return [t, xs]
v = 5
print(a(), v.total(1, 2), [1].total(), v.tag(1, 2), none_given())
g = tag
print(g(t = "k"), g("k", 1, 2))
struct Bag:
    items = []
    fun add(self, *things):
        for t in things:
            self.items.append(t)
        return length(self.items)
fun use(bag):
    return [bag.add(1, 2, 3), bag.add()]
print(use(Bag()))
try:
    g(1, xs = [2])
catch e:
    print(e)
"#;
    assert_eq!(
        run_xe(source).unwrap(),
        "2 3 1 [5, [1, 2]] 0\n[\"k\", []] [\"k\", [1, 2]]\n[3, 3]\n'xs' collects the extra arguments of 'tag' and cannot be given by keyword\n"
    );
    for (source, message) in [
        ("fun f(*a, b):\n    pass", "must be the last parameter"),
        ("fun f(*a, *b):\n    pass", "must be the last parameter"),
        ("fun f(a, *rest):\n    pass\nf(1, rest=[2])", "cannot be given by keyword"),
        ("fun f(a, *rest):\n    pass\nf()", "expects at least 1 argument, got 0"),
    ] {
        let error = run_xe(source).unwrap_err();
        assert!(error.contains(message), "{source}: {error}");
    }
}

#[test]
fn test_exact_fractions() {
    let source = r#"
third = fraction(1, 3)
print(third, third * 3, third * 3 == 1)
print(fraction(1, -2), fraction(6, 4), fraction("3/4"), fraction("0.125"), fraction(0.5), fraction(2, 1))
print(sum([third, third, third]) == 1, third + 1, 1 - third, third / 2, 2 / third)
print(fraction(1, 2) == 0.5, third != 1 / 3, third < 1 / 3, third > 0.333)
print(third ** 2, third ** -1, fraction(-7, 2) // 1, fraction(7, 2) % 1, fraction(-7, 2) % fraction(2, 3))
m = {fraction(1, 2): "half", third: "third"}
print(m[0.5], m[fraction(2, 6)], fraction(4, 2) in {2: 1})
print(sorted([third, 0.3, 1, fraction(1, 4)]))
print(numerator(fraction(6, 8)), denominator(fraction(6, 8)), numerator(5), denominator(5))
print(abs(fraction(-1, 3)), floor(fraction(-7, 2)), ceil(fraction(-7, 2)), round(fraction(5, 2)), round(fraction(-5, 2)), round(fraction(1, 3), 2))
print(third * 1.0, -third, max(third, fraction(1, 4)), [third], f"{third}", f"{third:.3f}")
print(7 / 2, fraction("0.1") + fraction("0.2"))
print(fraction(-1, 10) > -0.1, fraction(-1, 5) > -0.2, sorted([-0.1, fraction(-1, 10)]), fraction(-1, 2) == -0.5)
k = keys({fraction(1, 2): 0, fraction(1, 3): 0})
print(k, sum(k), set([fraction(1, 4)]))
try:
    fraction(1, 0)
catch ZeroDivisionError as e:
    print("zero:", e)
try:
    fraction(1, 4294967295) * fraction(1, 2)
catch OverflowError:
    print("overflow")
try:
    numerator(0.5)
catch TypeError as e:
    print(e)
try:
    fraction("abc")
catch ValueError as e:
    print(e)
try:
    to_json([third])
catch TypeError:
    print("json")
"#;
    assert_eq!(
        run_xe(source).unwrap(),
        "1/3 1 true\n-1/2 3/2 3/4 1/8 1/2 2\ntrue 4/3 2/3 1/6 6\ntrue true false true\n1/9 3 -4 1/2 1/2\nhalf third true\n[1/4, 0.3, 1/3, 1]\n3 4 5 1\n1/3 -4 -3 3 -3 33/100\n0.3333333333333333 -1/3 1/3 [1/3] 1/3 0.333\n3.5 3/10\ntrue true [-0.1, -1/10] true\n[1/2, 1/3] 5/6 {1/4}\nzero: division by zero\noverflow\nnumerator() needs a whole number or a fraction, got 0.5\ncannot parse \"abc\" as a fraction\njson\n"
    );
}

#[test]
fn test_error_kinds() {
    let source = r#"
fun kind_of(action):
    try:
        action()
    catch KeyError as e:
        return "key: " + e
    catch IndexError:
        return "index"
    catch ZeroDivisionError as e:
        return "zero: " + e
    catch NotFound as e:
        return "custom: " + e
    catch err:
        return "other: " + err
    return "fine"

m = {"a": 1}
print(kind_of(lambda: m["b"]))
print(kind_of(lambda: [1][5]))
print(kind_of(lambda: 1 // 0))
print(kind_of(lambda: error("no user", "NotFound")))
print(kind_of(lambda: convert("x", "number")))
print(kind_of(lambda: 1))

fun only_keys():
    try:
        x = 1 / 0
    catch KeyError:
        print("not here")
    finally:
        print("finally runs")

try:
    only_keys()
catch ZeroDivisionError as e:
    print("passed up:", e)

try:
    error("plain")
catch Error as e:
    print("Error catches all:", e)

try:
    error("bad", "lower")
catch ValueError as e:
    print(e)

try:
    try:
        [].pop()
    catch IndexError:
        error("again", "Wrapped")
catch Wrapped as w:
    print("nested:", w)

try:
    convert("abc", "number")
catch TypeError:
    print("type")
catch ValueError:
    print("value")

try:
    sorted([1, "a"])
catch TypeError:
    print("type")
"#;
    assert_eq!(
        run_xe(source).unwrap(),
        "key: key \"b\" not found in map\nindex\nzero: division by zero\ncustom: no user\nother: cannot convert text 'x' to number\nfine\nfinally runs\npassed up: division by zero\nError catches all: plain\nerror kind must be a name that starts with a capital letter, like \"NotFound\", got \"lower\"\nnested: again\nvalue\ntype\n"
    );

    let uncaught =
        run_xe("try:\n    error(\"x\", \"Custom\")\ncatch KeyError:\n    pass\n").unwrap_err();
    assert!(uncaught.contains("at line 2: x"), "{uncaught}");

    let order =
        run_xe("try:\n    pass\ncatch e:\n    pass\ncatch KeyError:\n    pass\n").unwrap_err();
    assert!(order.contains("must come last"), "{order}");

    let lower = run_xe("try:\n    pass\ncatch err as e:\n    pass\n").unwrap_err();
    assert!(
        lower.contains("error kinds start with a capital letter"),
        "{lower}"
    );
}

#[test]
fn test_for_loops_see_changes_to_the_list() {
    let source = r#"
items = [1, 2, 3]
for x in items:
    if x < 3:
        items.append(x + 10)
    print(x)
print(items)
nums = [1, 2, 3, 4]
for n in nums:
    if n == 2:
        nums.remove(n)
    print("n", n)
for c in "héllo":
    print(c)
m = {"a": 1}
for k in m:
    m["b"] = 2
    print(k)
"#;
    assert_eq!(
        run_xe(source).unwrap(),
        "1\n2\n3\n11\n12\n[1, 2, 3, 11, 12]\nn 1\nn 2\nn 4\nh\né\nl\nl\no\na\n"
    );
}

#[test]
fn test_nested_unpacking() {
    let source = r#"
points = [[1, 2], [3, 4]]
for i, [r, c] in enumerate(points):
    print(i, r, c)
for i, (r, c) in enumerate(points):
    print(i, r + c)
a, [b, c] = 1, [2, 3]
x, (y, [z, w]) = [1, [2, [3, 4]]]
print(a, b, c, x, y, z, w)
print([r * c for i, [r, c] in enumerate(points)])
print([[i, z] for i, [a2, [b2, z]] in enumerate([[0, [1, 2]], [3, [4, 5]]]) if z > 2])
grid = {}
for (r, c), v in [[[0, 0], "a"], [[1, 2], "b"]]:
    grid[[r, c]] = v
print(grid)
fun f(pairs):
    total = 0
    for k, [p, q] in enumerate(pairs):
        if k == 1:
            continue
        total += p * q
        if k == 2:
            break
    return total
print(f([[1, 2], [10, 10], [3, 3], [100, 100]]))
for (a, b) in [[1, 2]]:
    print(a, b)
try:
    for i, [r, c] in enumerate([[1, 2, 3]]):
        print(r)
catch e:
    print(e)
"#;
    assert_eq!(
        run_xe(source).unwrap(),
        "0 1 2\n1 3 4\n0 3\n1 7\n1 2 3 1 2 3 4\n[2, 12]\n[[1, 5]]\n{[0, 0]: \"a\", [1, 2]: \"b\"}\n11\n1 2\ntoo many values to unpack (expected 2, got 3)\n"
    );
    assert!(run_xe("a, [] = 1, []").is_err());
    let source = r#"
for [a] in [[1]]:
    print(a)
for (a) in [[1]]:
    print(a)
for (a,) in [[1]]:
    print(a)
for [[a]] in [[[1]]]:
    print(a)
print([a for [a] in [[5]]], [a for (a) in [[5]]], [x for i, [x] in enumerate([[42]])])
x = 10
fun local():
    a, [x] = 0, [2]
    return x
fun outer():
    fun g():
        nonlocal y
        return y
    a, [y] = 0, [5]
    return g()
fun rebound():
    fun f(n):
        return "old" if n == 0 else f(n - 1)
    saved = f
    a, [f] = 0, [lambda n: "new"]
    return saved(1)
b, [t] = 1, [7]
fun read_top():
    return t
print(local(), x, outer(), rebound(), read_top())
"#;
    assert_eq!(run_xe(source).unwrap(), "1\n[1]\n1\n1\n[5] [[5]] [42]\n2 10 5 new 7\n");
    assert!(run_xe("const C = 1\na, [C] = 0, [2]").unwrap_err().contains("cannot assign to constant 'C'"));
    assert!(run_xe("print([x for i, [x] in enumerate([[1, 2]])])").unwrap_err().contains("expected 1, got 2"));
    let deep = format!("for {}a{} in []:\n    pass", "[".repeat(5000), "]".repeat(5000));
    assert!(run_xe(&deep).unwrap_err().contains("nested too deeply"));
}

#[test]
fn test_permutations_combinations_and_product() {
    let source = r#"
print(permutations([1, 2, 3]))
print(permutations("abcd", 2)[5], length(permutations("abcd", 2)), permutations([1], 3))
print(combinations([1, 2, 3, 4], 2), combinations("abc", 0))
print(product([1, 2], "ab"), product([1, 2], []), length(product(range(3), range(4), range(2))))
print(length(combinations(list(range(128)), 128)), product(range(300), range(300), range(300), []))
p = permutations(list(range(5)))
print(p[59], p[119], combinations(list(range(6)), 3)[7])
f = permutations
print(f([1, 2]))
for bad in [lambda: permutations(list(range(12))), lambda: combinations([1], -1)]:
    try:
        bad()
    catch e:
        print(e)
"#;
    assert_eq!(
        run_xe(source).unwrap(),
        "[[1, 2, 3], [1, 3, 2], [2, 1, 3], [2, 3, 1], [3, 1, 2], [3, 2, 1]]\n\
[\"b\", \"d\"] 12 []\n\
[[1, 2], [1, 3], [1, 4], [2, 3], [2, 4], [3, 4]] [[]]\n\
[[1, \"a\"], [1, \"b\"], [2, \"a\"], [2, \"b\"]] [] 24\n1 []\n\
[2, 1, 4, 3, 0] [4, 3, 2, 1, 0] [0, 3, 4]\n\
[[1, 2], [2, 1]]\n\
permutations() would make more than 10000000 lists; use fewer items\n\
combinations() length must not be negative, got -1\n"
    );
    assert_eq!(run_xe("fun product(x):\n    return x * 2\nprint(product(3))").unwrap(), "6\n");
}

#[test]
fn test_recursive_nested_functions_keep_their_meaning() {
    let source = r#"
fun make():
    fun f(n):
        if n <= 1:
            return 1
        return n * f(n - 1)
    return f

fun reassigned():
    fun k(n):
        return k(n) if n > 0 else "first"
    first = k
    k = lambda n: "second"
    return first(1)

fun in_loop():
    found = []
    for i in range(2):
        fun r(n):
            return i if n == 0 else r(n - 1)
        append(found, r)
    return [f(2) for f in found]

fun changed_inside():
    fun g(n):
        nonlocal g
        g = lambda n: "replaced"
        return "original"
    fun call():
        return g(0)
    return [call(), call()]

fun rebound_by_parent():
    fun f(n):
        return 1
    saved = []
    fun define():
        nonlocal f
        fun f(n):
            return "self" if n == 0 else f(n - 1)
        saved.append(f)
    define()
    fun other(n):
        return "changed"
    fun rebind():
        nonlocal f
        f = other
    rebind()
    return saved[0](1)

fun default_from_outside():
    base = 10
    fun f(n, step = base):
        return step if n == 0 else f(n - 1)
    base = 20
    return f(1)

print(rebound_by_parent(), default_from_outside())
g = make()
print(g(5), reassigned(), in_loop(), changed_inside())
total = 0
for i in range(20000):
    total += make()(3)
print(total)
"#;
    assert_eq!(
        run_xe(source).unwrap(),
        "changed 20\n120 second [1, 1] [\"original\", \"replaced\"]\n120000\n"
    );
}

#[test]
fn test_closures_over_loop_variables_bind_per_iteration() {
    let source = r#"
fs = []
for i in range(3):
    fs.append(lambda: i)
print([f() for f in fs])
print([g(10) for g in [lambda v: v + i for i in range(3)]])

fun loops():
    out = []
    for i in range(3):
        fun show():
            return i * 10
        out.append(show)
    return [f() for f in out]
print(loops())
"#;
    assert_eq!(run_xe(source).unwrap().trim(), "[0, 1, 2]\n[10, 11, 12]\n[0, 10, 20]");
}

#[test]
fn test_captured_variables_keep_native_types() {
    let source = r#"
fun fib(n):
    if n <= 1:
        return n
    return fib(n - 1) + fib(n - 2)

fun make_adder(n):
    return lambda x: x + n

print(fib(20), make_adder(2)(3))
"#;
    let rust_code = compile_xe(source).unwrap();
    assert!(rust_code.contains("fn xe_m0_fib(mut l_n: i64) -> i64"), "{}", rust_code);
    assert!(rust_code.contains("let l_n: XeCell<i64> = xe_cell_of(l_n);"), "{}", rust_code);
    assert_eq!(run_xe(source).unwrap().trim(), "6765 5");
}

#[test]
fn test_nested_function_errors() {
    let cases = [
        ("nonlocal x", "'nonlocal' can only be used inside a function"),
        ("fun f():\n    nonlocal x\n    x = 1", "defined inside another function"),
        (
            "fun f():\n    y = 1\n    fun g():\n        nonlocal x\n        x = 2\n    g()",
            "no variable named 'x' in an enclosing function",
        ),
        (
            "fun f():\n    for i in range(1):\n        pass\n    fun g():\n        nonlocal i\n        i = 5\n    g()",
            "no variable named 'i' in an enclosing function",
        ),
        (
            "fun f():\n    x = 1\n    fun g(x):\n        nonlocal x\n    g(1)",
            "'x' is a parameter of 'g' and cannot also be declared nonlocal",
        ),
        (
            "fun f():\n    x = 1\n    fun g():\n        global x\n        nonlocal x\n    g()",
            "both global and nonlocal",
        ),
        ("if true:\n    struct P:\n        x", "structs can only be defined at the top level of a module, inside a function or inside another struct"),
        ("fun f():\n    enum C:\n        Red\n    return 1", "enums can only be defined at the top level of a module"),
        ("if true:\n    fun f():\n        return 1", "inside another function"),
        ("fun f():\n    for i in range(3):\n        fun g():\n            break\n    return 1", "break can only be used inside a loop"),
        ("fun f():\n    fun g(a, b):\n        return a\n    return g(1)\nf()", "function 'f.g' expects 2 arguments, got 1"),
        ("fun outer():\n    fun inner(n):\n        return 10 / n\n    return inner(0)\nouter()", "at line 3: division by zero"),
    ];
    for (source, expected) in cases {
        let err = run_xe(source).unwrap_err();
        assert!(err.contains(expected), "{source}: {err}");
    }
}

#[test]
fn test_chained_comparisons() {
    let source = r#"
calls = []
fun f(x):
    append(calls, x)
    return x
print(0 <= 1 < 3, 0 < 0 < 3, 5 > 3 >= 3 > 1, "a" < "b" < "c", 1 < 2.5 < 3)
print(f(1) < f(2) < f(3), calls)
calls = []
print(f(5) < f(2) < f(9), calls)
fun inside(r, c, h, w):
    return 0 <= r < h and 0 <= c < w
print(inside(1, 1, 3, 3), inside(3, 0, 3, 3))
check = lambda x: 0 < x < 10
print(check(5), check(10), [x for x in range(10) if 2 < x <= 5])
fun counter():
    n = 0
    fun step():
        nonlocal n
        n += 1
        return 0 < n <= 2
    return step
s = counter()
print(s(), s(), s())
print(1 < 2 == true, (1 < 2) == true)
"#;
    assert_eq!(
        run_xe(source).unwrap(),
        "true false true true true\ntrue [1, 2, 3]\nfalse [5, 2]\ntrue false\ntrue false [3, 4, 5]\ntrue true false\ntrue true\n"
    );
    let err = run_xe("print((1 < 2) < 3)").unwrap_err();
    assert!(err.contains("operator '<' is not defined for boolean and number"), "{err}");
    let err = run_xe("print(1 < \"a\" < 3)").unwrap_err();
    assert!(err.contains("operator '<' is not defined for number and text"), "{err}");
}

#[test]
fn test_math_functions() {
    let source = r#"
print(pow(2, 10), pow(2, 10, 1000), pow(3, 200, 1000000007), pow(-2, 3, 5), pow(2, 3, -5), pow(5, 0, 1), pow(2, 0.5))
print(divmod(7, 2), divmod(-7, 2), divmod(7, -2), divmod(7.5, 2))
print(isqrt(17), isqrt(0), isqrt(9223372036854775807), isqrt(4503599761588224))
print(hex(255), hex(-255), bin(5), oct(8), hex(0), hex(-9223372036854775807 - 1))
print(log(1), log(8, 2), log(1000, 10), exp(0), sin(0), cos(0), round(sin(pi / 2), 6), pi)
to_hex = hex
print(to_hex(16), [isqrt(x) for x in [1, 4, 10]])
"#;
    assert_eq!(
        run_xe(source).unwrap(),
        "1024 24 136318165 2 -2 0 1.4142135623730951\n[3, 1] [-4, 1] [-4, -1] [3, 1.5]\n4 0 3037000499 67108864\n0xff -0xff 0b101 0o10 0x0 -0x8000000000000000\n0 3 3 1 0 1 1 3.141592653589793\n0x10 [1, 2, 3]\n"
    );
    let cases = [
        ("print(pow(2, 3, 0))", "pow() modulus must not be zero"),
        ("print(pow(2, -1, 5))", "pow() exponent must not be negative"),
        ("print(isqrt(-1))", "isqrt() of a negative number (-1)"),
        ("print(log(0))", "log() of a number that is not positive (0)"),
        ("print(log(8, 1))", "log() base must be positive and not 1"),
        ("print(hex(1.5))", "hex() argument must be a whole number, got 1.5"),
        ("print(divmod(1, 0))", "division by zero"),
    ];
    for (source, expected) in cases {
        let err = run_xe(source).unwrap_err();
        assert!(err.contains(expected), "{source}: {err}");
    }
}

#[test]
fn test_math_names_stay_usable() {
    let source = r#"
log = lambda x: x * 2
print(log(3))
fun use_pow(pow):
    return pow(2)
print(use_pow(lambda x: x + 100))
struct Box:
    log
b = Box(lambda x: x + 1)
print(b.log(1))
m = {"hex": lambda x: x * 3}
print(m.hex(2))
pi = 3
print(pi)
fun divmod(a, b):
    return "mine"
print(divmod(7, 2))
"#;
    assert_eq!(run_xe(source).unwrap(), "6\n102\n2\n6\n3\nmine\n");
}

#[test]
fn test_sum_of_a_set_and_setdefault() {
    let source = r#"
print(sum(set([1, 2, 3])), sum(set()), sum([1.5, 2]))
m = {}
print(setdefault(m, "a", []), m)
append(setdefault(m, "a", []), 1)
append(m.setdefault("a", []), 2)
print(m, setdefault(m, "b", 5), m)
groups = {}
for w in ["apple", "avocado", "banana"]:
    append(groups.setdefault(w[0], []), w)
print(groups)
"#;
    assert_eq!(
        run_xe(source).unwrap(),
        "6 0 3.5\n[] {\"a\": []}\n{\"a\": [1, 2], \"b\": 5} 5 {\"a\": [1, 2], \"b\": 5}\n{\"a\": [\"apple\", \"avocado\"], \"b\": [\"banana\"]}\n"
    );
    let err = run_xe("print(sum(\"abc\"))").unwrap_err();
    assert!(err.contains("sum() expected a list or a set, got text"), "{err}");
    let err = run_xe("print(setdefault([], 1, 2))").unwrap_err();
    assert!(err.contains("expected map, got list"), "{err}");
}

#[test]
fn test_bitwise_operators() {
    let source = r#"
print(5 & 3, 5 | 3, 5 ^ 3, 1 << 4, 16 >> 2, ~5, ~-1, -16 >> 2, -1 >> 100)
print(1 | 2 ^ 3 & 4 << 1, 1 + 2 << 3, 2 * 3 & 7, -2 ** 2 & 7, 6 & 3 == 2, 1 << 2 < 5)
x = 12
x &= 10
x |= 1
x ^= 15
x <<= 3
x >>= 1
print(x)
xs = [6, 3]
print(xs[0] & xs[1], xs[0] | 8, ~xs[1], xs[0] << xs[1], 6.0 & 3, 8 / 2 | 1)
fun popcount(n):
    count = 0
    while n:
        count += n & 1
        n >>= 1
    return count
print(popcount(255), popcount(1023), (1 << 62) - 1)
print(f"{5 ^ 1} {255:^7} {3 | 4}")
match 2:
    case 1 | 2:
        print("one or two")
    case _:
        print("other")
"#;
    assert_eq!(
        run_xe(source).unwrap(),
        "1 7 6 16 4 -6 0 -4 -1\n3 24 6 4 true true\n24\n2 14 -4 48 2 5\n8 10 4611686018427387903\n4   255   7\none or two\n"
    );
    let cases = [
        ("print(1 << 63)", "integer overflow: 1 << 63 does not fit in 64 bits"),
        ("print(1 << -1)", "negative shift count: 1 << -1"),
        ("print(1.5 & 1)", "operator '&' needs whole numbers, got 1.5"),
        ("xs = [2.5]\nprint(xs[0] ^ 1)", "operator '^' needs whole numbers, got 2.5"),
        ("print(true & false)", "operator '&' is not defined for boolean and boolean"),
        ("print(\"a\" | 1)", "operator '|' is not defined for text and number"),
        ("print(~\"a\")", "expected number, got text"),
    ];
    for (source, expected) in cases {
        let err = run_xe(source).unwrap_err();
        assert!(err.contains(expected), "{source}: {err}");
    }
}

#[test]
fn test_bitwise_compound_assignment_on_items_and_fields() {
    let source = r#"
xs = [1, 2, 3]
xs[0] |= 4
xs[1] <<= 3
xs[2] ^= 1
m = {"k": 6}
m["k"] &= 3
m["k"] >>= 1
struct P:
    flags
p = P(1)
p.flags |= 8
p.flags ^= 1
g = 1
fun bump():
    global g
    g <<= 4
    g |= 3
bump()
fun counter():
    bits = 0
    fun setbit(i):
        nonlocal bits
        bits |= 1 << i
        return bits
    return setbit
s = counter()
print(xs, m, p.flags, g, s(0), s(3), s(10))
"#;
    assert_eq!(run_xe(source).unwrap(), "[5, 16, 2] {\"k\": 1} 8 19 1 9 1033\n");
    let err = run_xe("xs = [\"a\"]\nxs[0] |= 1").unwrap_err();
    assert!(err.contains("operator '|' is not defined for text and number"), "{err}");
    let err = run_xe("xs = [1]\nxs[0] <<= 64").unwrap_err();
    assert!(err.contains("integer overflow: 1 << 64 does not fit in 64 bits"), "{err}");
}

#[test]
fn test_integer_locals_can_become_floats() {
    let source = r#"
fun a():
    n = 1
    n = n / 2
    return n
fun b():
    x = 0
    x += 0.5
    return x
fun c():
    best = 0
    best = max(best, 2.5)
    return best
fun d():
    t = 0
    for v in [1, 2.5]:
        t = t + v
    return t
fun outer():
    fun inner():
        y = 1
        y = y * 0.5
        return y
    return inner()
fun main():
    z = 2
    z = z / 4
    print(a(), b(), c(), d(), outer(), z)
"#;
    assert_eq!(run_xe(source).unwrap(), "0.5 0.5 2.5 3.5 0.5 0.5\n");
}

#[test]
fn test_chained_comparison_reads_operands_in_order() {
    let source = r#"
x = 1
fun change():
    global x
    x = 10
    return 2
print(x < change() < 3)
fun f():
    __xe_chain1 = 5
    return 0 < __xe_chain1 - 1 < __xe_chain1
print(f())
"#;
    assert_eq!(run_xe(source).unwrap(), "true\ntrue\n");
}

#[test]
fn test_pattern_captures_and_duplicate_enum_methods_are_checked() {
    let cases = [
        ("const X = 1\nmatch 2:\n    case X:\n        pass", "cannot assign to constant 'X'"),
        ("const R = 1\nmatch [1, 2]:\n    case [a, *R]:\n        pass", "cannot assign to constant 'R'"),
        (
            "enum E:\n    A\n    fun f(self):\n        return 1\n    fun f(self):\n        return 2\nprint(E.A.f())",
            "duplicate parameter or field name 'f'",
        ),
    ];
    for (source, expected) in cases {
        let err = run_xe(source).unwrap_err();
        assert!(err.contains(expected), "{source}: {err}");
    }
}

#[test]
fn test_structs_inside_structs() {
    let source = "struct Invoice:\n    struct Item:\n        name\n        price\n        count = 1\n        fun total(self):\n            return self.price * self.count\n\n    items = []\n    fun total(self):\n        return sum([item.total() for item in self.items])\n\nbill = Invoice()\nappend(bill.items, Invoice.Item(\"tea\", 20, 2))\nappend(bill.items, Invoice.Item(\"cake\", 50))\nprint(bill.total())\nprint(bill.items[0])\nmake = Invoice.Item\nprint(make(\"x\", 1))\nmatch bill.items[1]:\n    case Invoice.Item(name, price, _):\n        print(name, price)\nstruct A:\n    struct B:\n        struct C:\n            v\n        w = 1\n        fun make(self):\n            return A.B.C(self.w)\nprint(A.B().make(), A.B.C(2))\n";
    assert_eq!(
        run_xe(source).unwrap(),
        "90\nInvoice.Item { name: \"tea\", price: 20, count: 2 }\nInvoice.Item { name: \"x\", price: 1, count: 1 }\ncake 50\nA.B.C { v: 1 } A.B.C { v: 2 }\n"
    );
}

#[test]
fn test_structs_inside_functions() {
    let source = "fun report(rows):\n    struct Total:\n        name\n        amount = 0\n        fun add(self, x):\n            self.amount += x\n\n    totals = {}\n    for row in rows:\n        if row[0] not in totals:\n            totals[row[0]] = Total(row[0])\n        totals[row[0]].add(row[1])\n    return totals\n\nfun other():\n    struct Total:\n        x\n    struct Pair:\n        struct Side:\n            v\n        fun build(self):\n            return Pair.Side(Total(2))\n    return [Total(1), Pair().build()]\n\nfun outer():\n    struct Point:\n        x\n    fun inner():\n        return Point(2)\n    fun shadow():\n        struct Point:\n            y\n        return Point(3)\n    g = lambda v: Point(v * 10)\n    return [inner(), shadow(), g(1), [Point(i) for i in [7]]]\n\nstruct Total:\n    top\nprint(report([[\"a\", 1], [\"b\", 2], [\"a\", 5]]))\nprint(other())\nprint(outer())\nprint(Total(0))\n";
    assert_eq!(
        run_xe(source).unwrap(),
        "{\"a\": Total { name: \"a\", amount: 6 }, \"b\": Total { name: \"b\", amount: 2 }}\n[Total { x: 1 }, Pair.Side { v: Total { x: 2 } }]\n[Point { x: 2 }, Point { y: 3 }, Point { x: 10 }, [Point { x: 7 }]]\nTotal { top: 0 }\n"
    );
}

#[test]
fn test_nested_struct_errors() {
    let cases = [
        (
            "fun f(rate):\n    struct P:\n        x\n        fun g(self):\n            return self.x * rate\n    return P(1).g()\nprint(f(2))",
            "struct 'P' is defined inside a function, so it cannot use the function's variable 'rate'; pass it in as a field or an argument",
        ),
        (
            "fun f():\n    base = 3\n    struct P:\n        x = base\n    return P()\nprint(f())",
            "cannot use the function's variable 'base'",
        ),
        ("fun f():\n    struct P:\n        x\n    P = 3\n    return P", "'P' is a struct in this function and cannot also be used as a variable"),
        ("fun f():\n    struct P:\n        x\n    if true:\n        struct P:\n            y\n    return 1", "struct 'P' is defined twice in this function"),
        ("struct A:\n    Item\n    struct Item:\n        x", "'Item' is already a field, method or struct of 'A'"),
        ("struct A:\n    struct B:\n        x\nprint(A.B())", "function 'A.B' expects 1 argument, got 0"),
    ];
    for (source, expected) in cases {
        let err = run_xe(source).unwrap_err();
        assert!(err.contains(expected), "{source}: {err}");
    }
}

#[test]
fn test_nested_structs_across_modules() {
    let shop = "struct Invoice:\n    struct Item:\n        name\n        price\n    items = []\n";
    let main = "import shop\nfrom shop import Invoice\nprint(shop.Invoice.Item(\"a\", 1), Invoice.Item(\"b\", 2))\nmatch Invoice.Item(\"d\", 4):\n    case shop.Invoice.Item(n, p):\n        print(n, p)\nstruct Invoice_Item:\n    z\nprint(Invoice_Item(1))\n";
    assert_eq!(
        run_xe_project("main.xe", &[("main.xe", main), ("shop.xe", shop)]).unwrap(),
        "Invoice.Item { name: \"a\", price: 1 } Invoice.Item { name: \"b\", price: 2 }\nd 4\nInvoice_Item { z: 1 }\n"
    );
}

#[test]
fn test_struct_inside_function_scoping() {
    let source = "count = 10\nfun f():\n    struct P:\n        x\n    g = lambda P: P + 1\n    fun h(P):\n        return P * 2\n    fun k():\n        P = 5\n        return P\n    return [g(1), h(3), k(), [P for P in [9]], P(0)]\nfun bump():\n    global count\n    count += 1\n    struct S:\n        v\n        fun show(self):\n            return self.v + count\n    return S(1).show()\nfun deep():\n    struct Helper:\n        n\n    struct Outer:\n        struct In:\n            q\n            fun make(self):\n                return Helper(self.q)\n    struct Other:\n        fun make(self):\n            struct Helper:\n                other\n            return Helper(1)\n    return [Outer.In(3).make(), Other().make()]\nprint(f())\nprint(bump())\nprint(deep())\n";
    assert_eq!(
        run_xe(source).unwrap(),
        "[2, 6, 5, [9], P { x: 0 }]\n12\n[Helper { n: 3 }, Helper { other: 1 }]\n"
    );
    let err = run_xe("fun f(rate):\n    struct Outer:\n        struct In:\n            q\n            fun bad(self):\n                return rate\n    return 1\nprint(f(1))").unwrap_err();
    assert!(err.contains("struct 'In' is defined inside a function, so it cannot use the function's variable 'rate'"), "{err}");
    for prefix in ["rate = 0.5\n", ""] {
        let source = format!("{prefix}fun outer(rate):\n    fun inner():\n        struct P:\n            x\n            fun g(self):\n                return self.x * rate\n        return P(2).g()\n    return inner()\nprint(outer(10))\n");
        let err = run_xe(&source).unwrap_err();
        assert!(err.contains("struct 'P' is defined inside a function, so it cannot use the function's variable 'rate'"), "{err}");
    }
    let source = "struct A:\n    top\nfun outer():\n    struct A:\n        x\n    fun inner():\n        struct B:\n            fun make(self):\n                return A(1)\n        return B().make()\n    return inner()\nprint(outer())\n";
    assert_eq!(run_xe(source).unwrap(), "A { x: 1 }\n");
}

#[test]
fn test_top_level_variables_used_by_functions_are_typed() {
    let source = "count = 0\ntotal = 0\nenabled = true\nname = \"a\"\nfun step(i):\n    global count, total, name\n    if enabled:\n        count += 1\n        total = total + i * 0.5\n        name = name + \"b\"\nfor i in range(4):\n    step(i)\nprint(count, total, name)\n";
    assert_eq!(run_xe(source).unwrap(), "4 3 abbbb\n");
    let rust = compile_xe(source).unwrap();
    let globals: Vec<&str> = rust.lines().filter(|line| line.contains("static XE_G_")).collect();
    assert_eq!(globals.len(), 4, "{rust}");
    assert!(globals.iter().all(|line| !line.contains("XeValue")), "{globals:?}");
    assert!(globals.iter().any(|line| line.contains("Cell<Option<XeNum>>")), "{globals:?}");
    assert!(globals.iter().any(|line| line.contains("Cell<Option<bool>>")), "{globals:?}");
}

#[test]
fn test_top_level_variables_keep_their_behaviour() {
    let cases = [
        ("x = 0\nfun f():\n    global x\n    x = from_json(\"\\\"s\\\"\")\nf()\nprint(x)\n", "s\n"),
        ("x = 1\nfun f():\n    global x\n    x = x / 2\n    x = x + 0.25\nf()\nprint(x, x * 4)\n", "0.75 3\n"),
        ("fun f():\n    global z\n    z = 5\nf()\nprint(z + 1)\n", "6\n"),
        ("n = 7\nfun f():\n    return [n // 2, n / 2, n % 3, n ** 2]\nprint(f())\n", "[3, 3.5, 1, 49]\n"),
        ("a, b = [1, 2]\nfun f():\n    return a + b\nprint(f())\n", "3\n"),
        ("big = 9223372036854775807\nfun f():\n    global big\n    big += 1\ntry:\n    f()\ncatch OverflowError:\n    print(\"overflow\")\n", "overflow\n"),
        ("items = []\nfun add(x):\n    items.append(x)\nadd(1)\nadd(\"two\")\nprint(items)\n", "[1, \"two\"]\n"),
    ];
    for (source, expected) in cases {
        assert_eq!(run_xe(source).unwrap(), expected, "{source}");
    }
    let err = run_xe("fun f():\n    return y + 1\nprint(f())\ny = 2\n").unwrap_err();
    assert!(err.contains("variable 'y' was used before it was assigned"), "{err}");
}

#[test]
fn test_typed_top_level_variables_in_modules() {
    let counter = "hits = 0\nlast = \"\"\nfun hit(name):\n    global hits, last\n    hits += 1\n    last = name\nfun report():\n    return f\"{hits} hits, last {last}\"\n";
    let main = "import counter\nfrom counter import hit\nhit(\"a\")\ncounter.hit(\"b\")\nprint(counter.report())\nq = fraction(1, 3)\nfun bump():\n    global q\n    q = q + fraction(1, 6)\nbump()\nprint(q, q * 2)\n";
    assert_eq!(
        run_xe_project("main.xe", &[("main.xe", main), ("counter.xe", counter)]).unwrap(),
        "2 hits, last b\n1/2 1\n"
    );
}

#[test]
fn test_editor_grammar_lists_every_builtin() {
    let root = env!("CARGO_MANIFEST_DIR");
    let source = fs::read_to_string(format!("{root}/src/builtins.rs")).unwrap();
    let start = source.find("pub fn name").unwrap();
    let body = &source[start..];
    let body = &body[..body.find("\n    }\n").unwrap()];
    let grammar = fs::read_to_string(format!("{root}/editors/vscode/syntaxes/xe.tmLanguage.json")).unwrap();
    let list_start = grammar.find("(?<![.\\\\w])(").unwrap() + "(?<![.\\\\w])(".len();
    let list = &grammar[list_start..];
    let listed: Vec<&str> = list[..list.find(')').unwrap()].split('|').collect();
    let missing: Vec<&str> = body
        .split("=> \"")
        .skip(1)
        .filter_map(|rest| rest.split('"').next())
        .filter(|name| !name.starts_with(|c: char| c.is_ascii_digit()) && !listed.contains(name))
        .collect();
    assert!(missing.is_empty(), "add these to editors/vscode/syntaxes/xe.tmLanguage.json: {missing:?}");
}

#[test]
fn test_local_structs_respect_globals_and_comprehension_scope() {
    let cases = [
        ("P = 7\nfun outer():\n    struct P:\n        x\n    fun inner():\n        global P\n        return P\n    return inner()\nprint(outer())\n", "7\n"),
        ("rate = 5\nfun f(rate):\n    struct S:\n        fun get(self):\n            global rate\n            return rate\n    return S().get()\nprint(f(1))\n", "5\n"),
        ("fun f():\n    struct P:\n        x\n    return [P for P in [P(1)]]\nprint(f())\n", "[P { x: 1 }]\n"),
        ("fun f(n):\n    struct S:\n        fun get(self, k):\n            return [x * 2 for x in range(k) if x > 0]\n    return S().get(n)\nprint(f(4))\n", "[2, 4, 6]\n"),
    ];
    for (source, expected) in cases {
        assert_eq!(run_xe(source).unwrap(), expected, "{source}");
    }
    let err = run_xe("rate = 5\nfun f(rate):\n    struct S:\n        fun get(self):\n            return [rate for rate in range(rate)]\n    return S().get()\nprint(f(3))\n").unwrap_err();
    assert!(err.contains("cannot use the function's variable 'rate'"), "{err}");
}

#[test]
fn test_structs_inside_tests_are_left_out_of_runs() {
    let main = "from lib import x\nprint(x)\ntest \"t\":\n    struct T:\n        fun go(self):\n            global x\n            return x\n    assert_equal(T().go(), 1)\n";
    assert_eq!(run_xe_project("main.xe", &[("main.xe", main), ("lib.xe", "x = 1\n")]).unwrap(), "1\n");
}

#[test]
fn test_text_append_keeps_order_with_key_functions() {
    let source = "fun add(x):\n    global s\n    s = s + x\n    return x\ns = \"\"\ns = s + convert(sorted([\"b\"], key=add), \"text\")\nprint(s)\n";
    assert_eq!(run_xe(source).unwrap(), "[\"b\"]\n");
}

#[test]
fn test_numeric_indexes_keep_their_behaviour() {
    let source = "xs = [10, 20, 30]\nprint(xs[0], xs[-1], xs[2.0])\nxs[1] = 5\nxs[-1] += 1\nxs[0] *= 3\nprint(xs)\nm = {1: \"a\", 2.5: \"b\"}\nm[3] = \"c\"\nm[1] += \"!\"\nprint(m)\nt = \"hello\"\nprint(t[1], t[-1])\nfun f(i):\n    ys = [1, 2, 3]\n    ys[i] = ys[i] * 10\n    return ys\nprint(f(1), f(-3))\ngrid = [[0] * 3 for _ in range(2)]\ngrid[1][2] = 7\ngrid[0][0] += 4\nprint(grid)\nk = 0\nfun bump():\n    global k\n    k += 1\n    return k\nzs = [0, 0, 0]\nzs[bump()] = bump()\nprint(zs, k)\n";
    assert_eq!(
        run_xe(source).unwrap(),
        "10 30 30\n[30, 5, 31]\n{1: \"a!\", 2.5: \"b\", 3: \"c\"}\ne o\n[1, 20, 3] [10, 2, 3]\n[[4, 0, 0], [0, 0, 7]]\n[0, 0, 1] 2\n"
    );
    let cases = [
        ("xs = [1]\nprint(xs[3])\n", "list index 3 out of bounds (length 1)"),
        ("xs = [1]\nxs[1.5] = 0\n", "list index must be a whole number, got 1.5"),
        ("xs = [1]\nxs[-4] = 0\n", "list index -4 out of bounds (length 1)"),
        ("n = 5\nn[0] = 1\n", "cannot assign to an element of a number value"),
    ];
    for (source, message) in cases {
        let err = run_xe(source).unwrap_err();
        assert!(err.contains(message), "{source}: {err}");
    }
}

#[test]
fn test_field_access_with_fields_at_different_positions() {
    let source = "struct A:\n    x\n    y = 5\nstruct B:\n    y\n    x\n    link = none\n    fun bump(self, n):\n        self.y += n\n        return self.y\nenum Shape:\n    Circle(r)\n    Rect(w, x)\n\nshared = B(1, 2)\nfun touch():\n    shared.x += 10\n    shared.link = shared.x\n    return shared.x\nfun pair():\n    return [A(1), B(3, 4)]\nfun boxed():\n    p = A(1)\n    f = lambda: p.x\n    p.x = 9\n    return f()\nfun boom():\n    shared.x = error(\"raised\")\nfun dyn(v):\n    return [v][0]\nfor item in pair():\n    item.x = item.x * 100\n    item.y += 1\n    print(item, item.x, item.y)\nprint(touch(), touch(), shared, shared.bump(4))\nprint(boxed(), Shape.Rect(2, 7).x, Shape.Circle(1).r)\nm = {\"x\": 3}\nm.x += 4\nm.zed = 1\nprint(m, m.x)\npair()[1].x = 5\ntry:\n    boom()\ncatch err:\n    print(err)\nshared.x = 77\ns = shared\ns.link = s\nprint(s, items(A(1, 2)), to_json(A(1, 2)))\nfor bad in [lambda: dyn(Shape.Rect(1, 2)).q, lambda: dyn(A(1)).nope, lambda: dyn(m).nope, lambda: dyn([1]).x]:\n    try:\n        print(bad())\n    catch err:\n        print(err)\nc = dyn(Shape.Circle(1))\ntry:\n    c.r = 4\ncatch err:\n    print(err)\nfor k in A(1, 2):\n    print(k)\nprint(A(1, 2) == A(1, 2), A(1, 2) == B(2, 1))\nq = dyn(A(1))\nfor bad in [lambda: put(q), lambda: put([1]), lambda: put(none)]:\n    try:\n        bad()\n    catch err:\n        print(err)\nfun put(t):\n    t.zzz = 1\n";
    assert_eq!(run_xe(source).unwrap(), "A { x: 100, y: 6 } 100 6\nB { y: 4, x: 400, link: none } 400 4\n12 22 B { y: 5, x: 22, link: 22 } 5\n9 7 1\n{\"x\": 7, \"zed\": 1} 7\nraised\nB { y: 5, x: 77, link: ... } [[\"x\", 1], [\"y\", 2]] {\"x\":1,\"y\":2}\nShape.Rect has no field 'q'\nstruct 'A' has no field 'nope'\nmap has no key \"nope\"\ncannot access field 'x' on a list value\ncannot set field 'r' of Shape.Circle: enum values cannot be changed\nx\ny\ntrue false\nstruct 'A' has no field 'zzz'\ncannot set field 'zzz' on a list value\ncannot set field 'zzz' on a none value\n");
}

#[test]
fn test_every_error_is_reported_at_once() {
    let err = run_xe("fun f(a):\n    return a + missing\n\nprint(f(1, 2))\nprint(\"a\" - 1)\n").unwrap_err();
    assert_eq!(err.matches("Error in ").count(), 3, "{err}");
    let first = err.find("line 2, column 16: undefined variable 'missing'").expect(&err);
    let second = err.find("line 4, column 7: function 'f' expects 1 argument, got 2").expect(&err);
    let third = err.find("line 5, column 7: operator '-' is not defined for text and number").expect(&err);
    assert!(first < second && second < third, "{err}");
    assert!(err.ends_with("\n\n3 errors found\n"), "{err}");
}

#[test]
fn test_errors_are_listed_from_top_to_bottom() {
    let err = run_xe("print(first)\n\nfun f():\n    return second\n\nprint(third)\nprint(f())\n").unwrap_err();
    let at = |name: &str| err.find(&format!("undefined variable '{name}'")).expect(&err);
    assert!(at("first") < at("second") && at("second") < at("third"), "{err}");
}

#[test]
fn test_a_single_error_has_no_summary() {
    let err = run_xe("total = missing + 1\nprint(total)\nprint(total * 2)\n").unwrap_err();
    assert!(err.ends_with("line 1, column 9: undefined variable 'missing'\ntotal = missing + 1\n        ^\n"), "{err}");
    assert_eq!(err.matches("Error in ").count(), 1, "{err}");
}

#[test]
fn test_repeated_mistakes_are_reported_once() {
    let err = run_xe("print(cuont)\nprint(cuont)\n").unwrap_err();
    assert!(err.ends_with("print(cuont)\n      ^\nAlso on line 2\n"), "{err}");

    let err = run_xe(&"print(cuont)\n".repeat(4)).unwrap_err();
    assert!(err.ends_with("Also on lines 2, 3 and 4\n"), "{err}");

    let err = run_xe(&"print(cuont)\n".repeat(9)).unwrap_err();
    assert!(err.ends_with("Also on lines 2, 3, 4, 5, 6 and 3 more\n"), "{err}");

    let err = run_xe("size = 3\nsize(1)\nsize(2)\n").unwrap_err();
    assert_eq!(err.matches("is not a function").count(), 1, "{err}");
    assert!(err.ends_with("Also on line 3\n"), "{err}");

    let err = run_xe("fun f():\n    for i in range(3):\n        steps += 1\n    return steps\n\nprint(f())\n").unwrap_err();
    assert_eq!(err.matches("Error in ").count(), 1, "{err}");
}

#[test]
fn test_long_error_lists_are_cut_short() {
    let source = (1..=12).map(|n| format!("print(missing{n})\n")).collect::<String>();
    let err = run_xe(&source).unwrap_err();
    assert_eq!(err.matches("Error in ").count(), 10, "{err}");
    assert!(err.contains("'missing10'") && !err.contains("'missing11'"), "{err}");
    assert!(err.ends_with("\n\n12 errors found, showing the first 10\n"), "{err}");
}

#[test]
fn test_run_leaves_out_errors_in_test_blocks() {
    let err = run_xe("print(missing)\n\ntest \"t\":\n    assert(missing_in_test == 1)\n").unwrap_err();
    assert!(err.contains("'missing'") && !err.contains("missing_in_test"), "{err}");
}

#[test]
fn test_errors_in_imported_files_show_their_own_source() {
    let dir = std::env::temp_dir().join(format!("xe_every_error_{}", std::process::id()));
    std::fs::create_dir_all(&dir).unwrap();
    std::fs::write(dir.join("lib.xe"), "fun g():\n    return nope\n").unwrap();
    std::fs::write(dir.join("main.xe"), "import lib\nprint(lib.g())\nprint(nope)\n").unwrap();
    let output = std::process::Command::new(env!("CARGO_BIN_EXE_xe"))
        .arg("compile")
        .arg(dir.join("main.xe"))
        .output()
        .unwrap();
    let err = String::from_utf8_lossy(&output.stderr).to_string();
    std::fs::remove_dir_all(&dir).unwrap();
    assert_eq!(output.status.code(), Some(1));
    assert!(err.contains("lib.xe at line 2, column 12: undefined variable 'nope'\n    return nope\n"), "{err}");
    assert!(err.contains("main.xe at line 3, column 7: undefined variable 'nope'\nprint(nope)\n"), "{err}");
    assert!(err.ends_with("2 errors found\n"), "{err}");
}

#[test]
fn test_an_undefined_name_does_not_hide_a_mistake_in_another_function() {
    let err = run_xe(
        "fun a():\n    print(total)\n\nfun b(flag):\n    if flag:\n        total = 1\n    print(total)\n\na()\nb(false)\n",
    )
    .unwrap_err();
    assert!(err.contains("line 2, column 11: undefined variable 'total'"), "{err}");
    assert!(err.contains("line 7, column 11: variable 'total' might not be assigned yet"), "{err}");
    let err = run_xe("fun a(items):\n    for n in items:\n        total = total + n\n    print(total)\n\na([1])\n").unwrap_err();
    assert!(!err.contains("errors found"), "{err}");
}

#[test]
fn test_set_literals_and_comprehensions() {
    let source = "limit = 3\nfun square(n):\n    return n * n\nfun odd(items):\n    return {square(n) for n in items if n % 2 == 1}\nstruct P:\n    x\n    seen = {0}\nxs = {n * n for n in [3, -3, 1, 2]}\nprint(xs, length(xs), 9 in xs, type(xs))\nprint({1, 2, 2, 3,}, {\"a\"}, {square(2), 4}, {}, type({}))\nprint(odd([1, 2, 3, 3]), {[i, j] for i in range(2) for j in range(i + 1)})\nprint({c for c in \"hello\" if c != \"l\"} == {\"o\", \"h\", \"e\"}, {1, 2} == set([2, 1]))\nprint({k: {v, 1} for k, v in items({\"a\": 2})}, [{n} for n in range(2)])\nprint(union({1}, {2, 3}), sorted({3, 1, 2}), sum({n for n in [1, 1, 2]}))\na = P(1)\nb = P(2)\nadd(a.seen, 5)\nprint(a, b)\nfs = [lambda: {n, limit} for n in range(2)]\nprint([f() for f in fs])\nprint({\n    \"x\",\n    \"y\",\n})\nfor item in {1, 2}:\n    print(item)\nprint(f\"{length({1, 2})}\")\nprint(\"yes\" if {n for n in [1] if n > 1} else \"empty\")\ntry:\n    print({{\"a\": 1} for i in range(2)})\ncatch err:\n    print(err)\ntry:\n    print({1, {\"a\": 1}})\ncatch err:\n    print(err)\n";
    assert_eq!(run_xe(source).unwrap(), "{9, 1, 4} 3 true set\n{1, 2, 3} {\"a\"} {4} {} map\n{1, 9} {[0, 0], [1, 0], [1, 1]}\ntrue true\n{\"a\": {2, 1}} [{0}, {1}]\n{1, 2, 3} [1, 2, 3] 3\nP { x: 1, seen: {0, 5} } P { x: 2, seen: {0} }\n[{0, 3}, {1, 3}]\n{\"x\", \"y\"}\n1\n2\n2\nempty\na map cannot be used as a map key or set item; use a number, text, boolean or list\na map cannot be used as a map key or set item; use a number, text, boolean or list\n");
    assert_eq!(run_xe("set = 5\nprint({set, 6}, {set for i in range(3)})\n").unwrap(), "{5, 6} {5}\n");
}

#[test]
fn test_set_literal_mistakes() {
    for (source, message) in [
        ("x = {1, \"a\": 2}\n", "line 1, column 12: expected '}'"),
        ("x = {\"a\": 1, \"b\"}\n", "line 1, column 17: expected ':'"),
        ("x = {1 2}\n", "line 1, column 8: expected ':'"),
        ("x = {n for n in [1]}\nprint(n)\n", "line 2, column 7: undefined variable 'n'"),
    ] {
        let err = run_xe(source).unwrap_err();
        assert!(err.contains(message), "{source}{err}");
    }
}
