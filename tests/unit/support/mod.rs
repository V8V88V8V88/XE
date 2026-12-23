#![allow(dead_code)]

use std::fs;
use std::io::Write;
use std::path::PathBuf;
use std::process::{Command, Stdio};
use std::sync::atomic::{AtomicU64, Ordering};

static COUNTER: AtomicU64 = AtomicU64::new(0);

pub struct Outcome {
    pub stdout: String,
    pub stderr: String,
    pub code: i32,
}

/// A fresh empty directory that tests can use for files.
pub fn scratch_dir() -> PathBuf {
    let id = COUNTER.fetch_add(1, Ordering::SeqCst);
    let dir = std::env::temp_dir().join(format!("xe_std_test_{}_{}", std::process::id(), id));
    let _ = fs::remove_dir_all(&dir);
    fs::create_dir_all(&dir).expect("create scratch dir");
    dir
}

/// Runs an XE program with the given standard input and program arguments.
pub fn run_full(source: &str, input: &str, args: &[&str]) -> Outcome {
    run_with_env(source, input, args, &[])
}

pub fn run_with_env(source: &str, input: &str, args: &[&str], variables: &[(&str, &str)]) -> Outcome {
    let dir = scratch_dir();
    let file = dir.join("input.xe");
    fs::write(&file, source).expect("write source");
    let mut child = Command::new(env!("CARGO_BIN_EXE_xe"))
        .env("XE_CACHE_DIR", std::env::temp_dir().join("xe_test_cache"))
        .envs(variables.iter().copied())
        .arg("run")
        .arg(&file)
        .args(args)
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .spawn()
        .expect("start xe");
    let mut stdin = child.stdin.take().expect("stdin");
    let _ = stdin.write_all(input.as_bytes());
    drop(stdin);
    let output = child.wait_with_output().expect("wait for xe");
    let _ = fs::remove_dir_all(&dir);
    Outcome {
        stdout: String::from_utf8_lossy(&output.stdout).to_string(),
        stderr: String::from_utf8_lossy(&output.stderr).to_string(),
        code: output.status.code().unwrap_or(-1),
    }
}

/// Runs a program and returns its output, or its error output if it failed.
pub fn run_xe(source: &str) -> Result<String, String> {
    let outcome = run_full(source, "", &[]);
    if outcome.code == 0 {
        Ok(outcome.stdout)
    } else {
        Err(outcome.stderr)
    }
}

/// Runs a program that must succeed and returns its output.
pub fn output_of(source: &str) -> String {
    match run_xe(source) {
        Ok(output) => output,
        Err(error) => panic!("program failed:\n{error}\nsource:\n{source}"),
    }
}

/// Runs a program that must fail and returns its error output.
pub fn error_of(source: &str) -> String {
    match run_xe(source) {
        Ok(output) => {
            panic!("program should have failed but printed:\n{output}\nsource:\n{source}")
        }
        Err(error) => error,
    }
}
