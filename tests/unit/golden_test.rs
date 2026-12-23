use std::fs;
use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};
use std::sync::Mutex;

fn programs(dir: &Path) -> Vec<PathBuf> {
    let mut programs: Vec<PathBuf> = fs::read_dir(dir)
        .expect("read tests/golden")
        .map(|entry| entry.expect("read an entry").path())
        .filter(|path| path.extension().is_some_and(|extension| extension == "xe"))
        .collect();
    programs.sort();
    programs
}

fn run(program: &Path, dir: &Path) -> String {
    let output = Command::new(env!("CARGO_BIN_EXE_xe"))
        .env("XE_CACHE_DIR", std::env::temp_dir().join("xe_test_cache"))
        .arg("run")
        .arg(program)
        .stdin(Stdio::null())
        .output()
        .expect("start xe");
    let folder = format!("{}{}", dir.display(), std::path::MAIN_SEPARATOR);
    let mut result = String::from_utf8_lossy(&output.stdout).replace(&folder, "");
    let errors = String::from_utf8_lossy(&output.stderr).replace(&folder, "");
    if !errors.is_empty() {
        result.push_str("--- errors\n");
        result.push_str(&errors);
    }
    if output.status.code() != Some(0) {
        result.push_str(&format!("--- exit code {}\n", output.status.code().unwrap_or(-1)));
    }
    result
}

fn first_difference(expected: &str, got: &str) -> String {
    let mut expected = expected.lines();
    let mut got = got.lines();
    let mut line = 1;
    loop {
        match (expected.next(), got.next()) {
            (None, None) => return "only the line endings differ".to_string(),
            (a, b) if a == b => line += 1,
            (a, b) => {
                return format!(
                    "line {line}\n    expected: {}\n    got:      {}",
                    a.unwrap_or("<end>"),
                    b.unwrap_or("<end>")
                );
            }
        }
    }
}

#[test]
fn programs_print_what_their_out_files_say() {
    let dir = fs::canonicalize(concat!(env!("CARGO_MANIFEST_DIR"), "/tests/golden")).expect("tests/golden");
    let update = std::env::var_os("UPDATE_GOLDEN").is_some();
    let queue = Mutex::new(programs(&dir));
    assert!(!queue.lock().unwrap().is_empty(), "tests/golden has no programs");
    let problems = Mutex::new(Vec::new());

    std::thread::scope(|scope| {
        for _ in 0..4 {
            scope.spawn(|| {
                loop {
                    let Some(program) = queue.lock().unwrap().pop() else {
                        break;
                    };
                    let name = program.file_name().unwrap().to_string_lossy().to_string();
                    let expected_file = program.with_extension("out");
                    let got = run(&program, &dir);
                    if update {
                        fs::write(&expected_file, got).expect("write the expected output");
                        continue;
                    }
                    match fs::read_to_string(&expected_file) {
                        Err(_) => problems.lock().unwrap().push(format!("{name}: there is no .out file")),
                        Ok(expected) if expected != got => problems
                            .lock()
                            .unwrap()
                            .push(format!("{name}: {}", first_difference(&expected, &got))),
                        Ok(_) => {}
                    }
                }
            });
        }
    });

    let mut problems = problems.into_inner().unwrap();
    problems.sort();
    assert!(
        problems.is_empty(),
        "{}\n\nIf the new output is right, run: UPDATE_GOLDEN=1 cargo test --test golden",
        problems.join("\n")
    );
}
