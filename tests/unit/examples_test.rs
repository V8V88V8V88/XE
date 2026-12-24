mod support;
use support::scratch_dir;

use std::collections::HashMap;
use std::fs;
use std::io::Write;
use std::path::Path;
use std::process::{Command, Stdio};
use std::sync::Mutex;

const SALES: &str = "date,item,region,amount
2026-12-01,tea,north,20
2026-12-01,cake,south,50
2026-12-02,\"milk, oat\",north,8
2026-12-03,cake,north,oops
";

const LOG: &str = "2026-12-18T10:00:00Z INFO  started
2026-12-18T10:01:00Z WARN  slow request
2026-12-18T10:02:00Z ERROR database timeout
";

struct Shown {
    code: String,
    output: Option<String>,
}

fn page() -> HashMap<String, Shown> {
    let page = fs::read_to_string("docs/guide/examples.md").unwrap().replace("\r\n", "\n");
    let mut examples = HashMap::new();
    for part in page.split("\nSource: `examples/").skip(1) {
        let (name, rest) = part.split_once("`\n").unwrap();
        let (_, rest) = rest.split_once("```xe\n").unwrap();
        let (code, rest) = rest.split_once("```\n").unwrap();
        let output = rest.split_once("```text\n").filter(|(between, _)| !between.contains(['#', '|']));
        let output = output.map(|(_, output)| output.split("```").next().unwrap().trim_end().to_string());
        examples.insert(name.to_string(), Shown { code: code.to_string(), output });
    }
    examples
}

fn starts_with_lines(output: &str, expected: &str) -> bool {
    let mut lines = output.lines().map(str::trim_end);
    expected.lines().all(|line| lines.next() == Some(line.trim_end()))
}

fn code_lines(text: &str) -> Vec<&str> {
    text.lines().map(str::trim_end).filter(|line| !line.is_empty() && !line.trim_start().starts_with('#')).collect()
}

#[test]
fn the_examples_page_shows_the_code_of_the_files() {
    let page = page();
    assert!(page.len() > 30, "{}", page.len());
    for (name, shown) in page {
        let file = fs::read_to_string(Path::new("examples").join(&name)).unwrap();
        assert_eq!(code_lines(&file), code_lines(&shown.code), "docs/guide/examples.md and examples/{name} differ");
    }
}

fn run(name: &str, args: &[&str], input: &str) -> (String, String, i32) {
    let mut child = Command::new(env!("CARGO_BIN_EXE_xe"))
        .env("XE_CACHE_DIR", std::env::temp_dir().join("xe_test_cache"))
        .arg("run")
        .arg(Path::new("examples").join(name))
        .args(args)
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .spawn()
        .unwrap();
    let _ = child.stdin.take().unwrap().write_all(input.as_bytes());
    let output = child.wait_with_output().unwrap();
    let text = |bytes: &[u8]| String::from_utf8_lossy(bytes).replace("\r\n", "\n");
    (text(&output.stdout), text(&output.stderr), output.status.code().unwrap_or(-1))
}

#[test]
fn every_example_runs() {
    let dir = scratch_dir();
    let file = |name: &str, text: &str| {
        let path = dir.join(name);
        if !text.is_empty() {
            fs::write(&path, text).unwrap();
        }
        path.to_string_lossy().into_owned()
    };
    let journal = file("journal.txt", "");
    let sales = file("sales.csv", SALES);
    let log = file("server.log", LOG);
    let special: HashMap<&str, (Vec<&str>, &str, i32, &str)> = HashMap::from([
        ("adventure.xe", (vec![], "1\n1\n4\n", 0, "Game Over")),
        ("calculator.xe", (vec![], "12\n+\n30\nq\n", 0, "Result: 42")),
        ("converter.xe", (vec![], "1\n100\n3\n", 0, "212")),
        ("grades.xe", (vec![], "Ada\n2\n90\n80\n", 0, "85")),
        ("input_demo.xe", (vec![], "Ada\n30\n", 0, "31")),
        ("journal.xe", (vec![&journal, "first", "second"], "", 0, "2. second")),
        ("log_summary.xe", (vec!["--level", "warn", &log], "", 0, "ERROR  1")),
        ("multiplication_table.xe", (vec![], "4\n", 0, "4 8 12 16")),
        ("name.xe", (vec![], "Ada\n", 0, "Hi, Ada")),
        ("palindrome.xe", (vec![], "level\n", 0, "Yes")),
        ("prime_numbers.xe", (vec![], "30\n", 0, "29")),
        ("sales_report.xe", (vec![&sales], "", 0, "milk, oat 8")),
        ("site_check.xe", (vec!["http://127.0.0.1:1/"], "", 1, "1 of 1 failed")),
        ("todo.xe", (vec![], "1\nbuy milk\n3\n", 0, "- buy milk")),
        ("world_clock.xe", (vec!["--at", "2026-12-25 09:00", "--zone", "+05:30"], "", 0, "open")),
    ]);
    let mut names: Vec<String> = fs::read_dir("examples")
        .unwrap()
        .map(|entry| entry.unwrap().file_name().into_string().unwrap())
        .filter(|name| name.ends_with(".xe") && name != "notes_server.xe")
        .collect();
    names.push("modules/main.xe".to_string());
    let page = page();
    let queue = Mutex::new(names);
    let problems = Mutex::new(Vec::new());
    std::thread::scope(|scope| {
        for _ in 0..4 {
            scope.spawn(|| {
                while let Some(name) = { queue.lock().unwrap().pop() } {
                    let (args, input, wanted, text) = special.get(name.as_str()).cloned().unwrap_or((vec![], "", 0, ""));
                    let (output, errors, code) = run(&name, &args, input);
                    let own_files = ["journal.xe", "sales_report.xe", "log_summary.xe", "site_check.xe"].contains(&name.as_str());
                    let expected = page.get(&name).and_then(|shown| shown.output.as_deref());
                    let expected = expected.filter(|_| input.is_empty() && !own_files).unwrap_or("");
                    if code != wanted || !output.contains(text) || !starts_with_lines(&output, expected) || errors.contains("Runtime error") {
                        problems.lock().unwrap().push(format!("{name}: exit code {code}\n{output}\n{errors}\n--- on the page\n{expected}"));
                    }
                }
            });
        }
    });
    let problems = problems.into_inner().unwrap();
    assert!(problems.is_empty(), "{}", problems.join("\n\n"));
}
