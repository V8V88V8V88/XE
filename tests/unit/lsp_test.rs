mod support;
use support::scratch_dir;

use std::io::{BufRead, BufReader, Read, Write};
use std::path::Path;
use std::process::{Child, ChildStdin, ChildStdout, Command, Stdio};

use serde_json::{Value, json};

struct Client {
    child: Child,
    input: ChildStdin,
    output: BufReader<ChildStdout>,
}

impl Client {
    fn start() -> Client {
        let mut child = Command::new(env!("CARGO_BIN_EXE_xe"))
            .arg("lsp")
            .stdin(Stdio::piped())
            .stdout(Stdio::piped())
            .stderr(Stdio::null())
            .spawn()
            .expect("start xe lsp");
        let input = child.stdin.take().unwrap();
        let output = BufReader::new(child.stdout.take().unwrap());
        let mut client = Client { child, input, output };
        client.send(json!({"jsonrpc": "2.0", "id": 1, "method": "initialize", "params": {"capabilities": {}}}));
        let reply = client.receive();
        assert_eq!(reply["result"]["serverInfo"]["name"], "xe", "{reply}");
        client.send(json!({"jsonrpc": "2.0", "method": "initialized", "params": {}}));
        client
    }

    fn send(&mut self, message: Value) {
        let body = message.to_string();
        write!(self.input, "Content-Length: {}\r\n\r\n{}", body.len(), body).unwrap();
        self.input.flush().unwrap();
    }

    fn receive(&mut self) -> Value {
        let mut length = 0;
        loop {
            let mut line = String::new();
            assert!(self.output.read_line(&mut line).unwrap() > 0, "the server closed its output");
            let line = line.trim_end();
            if line.is_empty() {
                break;
            }
            if let Some(value) = line.to_ascii_lowercase().strip_prefix("content-length:") {
                length = value.trim().parse().unwrap();
            }
        }
        let mut body = vec![0; length];
        self.output.read_exact(&mut body).unwrap();
        serde_json::from_slice(&body).unwrap()
    }

    fn open(&mut self, path: &Path, text: &str) {
        self.send(json!({"jsonrpc": "2.0", "method": "textDocument/didOpen", "params": {
            "textDocument": {"uri": uri(path), "languageId": "xe", "version": 1, "text": text}
        }}));
    }

    fn change(&mut self, path: &Path, text: &str) {
        self.send(json!({"jsonrpc": "2.0", "method": "textDocument/didChange", "params": {
            "textDocument": {"uri": uri(path), "version": 2},
            "contentChanges": [{"text": text}]
        }}));
    }

    fn diagnostics(&mut self, files: usize) -> Vec<(String, Vec<(Value, String)>)> {
        let mut found = Vec::new();
        while found.len() < files {
            let message = self.receive();
            if message["method"] != "textDocument/publishDiagnostics" {
                continue;
            }
            let file = message["params"]["uri"].as_str().unwrap().rsplit('/').next().unwrap().to_string();
            let list = message["params"]["diagnostics"]
                .as_array()
                .unwrap()
                .iter()
                .map(|d| (d["range"].clone(), d["message"].as_str().unwrap().to_string()))
                .collect();
            found.push((file, list));
        }
        found.sort_by(|a, b| a.0.cmp(&b.0));
        found
    }

    fn request(&mut self, id: u64, method: &str, params: Value) -> Value {
        self.send(json!({"jsonrpc": "2.0", "id": id, "method": method, "params": params}));
        loop {
            let message = self.receive();
            if message["id"] == id {
                return message["result"].clone();
            }
        }
    }

    fn stop(mut self) {
        self.send(json!({"jsonrpc": "2.0", "id": 2, "method": "shutdown"}));
        loop {
            if self.receive()["id"] == 2 {
                break;
            }
        }
        self.send(json!({"jsonrpc": "2.0", "method": "exit"}));
        assert!(self.child.wait().unwrap().success());
    }
}

fn uri(path: &Path) -> String {
    let text = path.to_string_lossy().replace('\\', "/");
    if text.starts_with('/') { format!("file://{text}") } else { format!("file:///{text}") }
}

fn range(line: u64, start: u64, end: u64) -> Value {
    json!({"start": {"line": line, "character": start}, "end": {"line": line, "character": end}})
}

#[test]
fn reports_errors_from_unsaved_text_and_clears_them() {
    let dir = scratch_dir();
    let main = dir.join("main.xe");
    let lib = dir.join("lib.xe");
    std::fs::write(&lib, "fun helper(x):\n    return x + 1\n").unwrap();
    std::fs::write(&main, "from lib import helper\nprint(helper(1))\n").unwrap();
    let mut client = Client::start();

    client.open(&main, "from lib import helper\nprint(helpr(1))\n");
    assert_eq!(
        client.diagnostics(1),
        [("main.xe".to_string(), vec![(range(1, 6, 11), "undefined function 'helpr'".to_string())])]
    );

    client.open(&lib, "fun helper(x):\n    return x + y\n");
    assert_eq!(
        client.diagnostics(2),
        [
            ("lib.xe".to_string(), vec![(range(1, 15, 16), "undefined variable 'y'".to_string())]),
            ("main.xe".to_string(), vec![]),
        ]
    );

    client.change(&main, "from lib import helper\nprint(helper(1))\n");
    client.change(&lib, "fun helper(x):\n    return x + 1\n");
    assert_eq!(client.diagnostics(2), [("lib.xe".to_string(), vec![]), ("main.xe".to_string(), vec![])]);

    client.change(&main, "x = \"नमस्ते 😀\" + zz\n");
    assert_eq!(
        client.diagnostics(2)[1],
        ("main.xe".to_string(), vec![(range(0, 18, 20), "undefined variable 'zz'".to_string())])
    );

    client.change(&main, "fun f(:\n");
    assert_eq!(client.diagnostics(2)[1], ("main.xe".to_string(), vec![(range(0, 6, 7), "expected identifier".to_string())]));

    client.stop();
    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn reports_errors_inside_test_blocks() {
    let dir = scratch_dir();
    let main = dir.join("main.xe");
    std::fs::write(&main, "").unwrap();
    let mut client = Client::start();
    client.open(&main, "x = 1\ntest \"t\":\n    assert_equal(x, missing)\n");
    assert_eq!(
        client.diagnostics(1),
        [("main.xe".to_string(), vec![(range(2, 20, 27), "undefined variable 'missing'".to_string())])]
    );
    client.stop();
    let _ = std::fs::remove_dir_all(&dir);
}

fn at(path: &Path, text: &str, line: usize, needle: &str, offset: usize) -> Value {
    let content = text.lines().nth(line).unwrap();
    let column = content[..content.find(needle).unwrap()].chars().count() + offset;
    json!({"textDocument": {"uri": uri(path)}, "position": {"line": line, "character": column}})
}

fn place(result: &Value) -> (String, u64, u64, u64) {
    let file = result["uri"].as_str().unwrap().rsplit('/').next().unwrap().to_string();
    let range = &result["range"];
    (
        file,
        range["start"]["line"].as_u64().unwrap(),
        range["start"]["character"].as_u64().unwrap(),
        range["end"]["character"].as_u64().unwrap(),
    )
}

fn labels(result: &Value) -> Vec<String> {
    result.as_array().unwrap().iter().map(|item| item["label"].as_str().unwrap().to_string()).collect()
}

const LIB: &str = "# Adds one to a number.\nfun helper(x):\n    return x + 1\n\nstruct Point:\n    x\n    y\n";

const MAIN: &str = "from lib import helper, Point\nimport lib\n\nfun total(items):\n    sum = 0\n    for item in items:\n        sum = sum + helper(item)\n    return sum\n\np = Point(1, 2)\nprint(total([1, 2]), p.x, lib.helper(3), length(\"नमस्ते\"))\n";

#[test]
fn goes_to_definitions_in_the_file_and_across_imports() {
    let dir = scratch_dir();
    let main = dir.join("main.xe");
    std::fs::write(dir.join("lib.xe"), LIB).unwrap();
    std::fs::write(&main, MAIN).unwrap();
    let mut client = Client::start();
    client.open(&main, MAIN);
    let cases = [
        (6, "helper(item", 2, ("lib.xe", 1, 4, 10)),
        (6, "item)", 1, ("main.xe", 5, 8, 12)),
        (10, "total(", 0, ("main.xe", 3, 4, 9)),
        (10, "x, lib", 0, ("lib.xe", 5, 4, 5)),
        (10, "helper(3", 3, ("lib.xe", 1, 4, 10)),
        (9, "Point", 0, ("lib.xe", 4, 7, 12)),
    ];
    for (index, (line, needle, offset, expected)) in cases.into_iter().enumerate() {
        let result = client.request(10 + index as u64, "textDocument/definition", at(&main, MAIN, line, needle, offset));
        let (file, line, start, end) = place(&result);
        assert_eq!((file.as_str(), line, start, end), expected, "{needle}");
    }
    client.stop();
    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn hover_shows_definitions_comments_and_builtins() {
    let dir = scratch_dir();
    let main = dir.join("main.xe");
    std::fs::write(dir.join("lib.xe"), LIB).unwrap();
    std::fs::write(&main, MAIN).unwrap();
    let mut client = Client::start();
    client.open(&main, MAIN);
    let hover = |client: &mut Client, id, line, needle| {
        client.request(id, "textDocument/hover", at(&main, MAIN, line, needle, 0))["contents"]["value"]
            .as_str()
            .unwrap()
            .to_string()
    };
    assert_eq!(hover(&mut client, 10, 6, "helper(item"), "```xe\nfun helper(x)\n```\n\nAdds one to a number.");
    assert_eq!(hover(&mut client, 11, 7, "sum"), "```xe\nsum = 0\n```");
    assert_eq!(hover(&mut client, 12, 10, "length"), "```xe\nlength(value) -> number\n```\n\nBuilt-in function");
    let nothing = client.request(13, "textDocument/hover", at(&main, MAIN, 10, "[1, 2", 1));
    assert!(nothing.is_null(), "{nothing}");
    client.stop();
    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn completes_names_even_while_the_line_does_not_parse() {
    let dir = scratch_dir();
    let main = dir.join("main.xe");
    std::fs::write(dir.join("lib.xe"), LIB).unwrap();
    std::fs::write(&main, MAIN).unwrap();
    let mut client = Client::start();
    client.open(&main, MAIN);
    let inside = labels(&client.request(10, "textDocument/completion", at(&main, MAIN, 7, "return", 0)));
    for name in ["items", "sum", "item", "total", "helper", "Point", "lib", "print", "length", "while"] {
        assert!(inside.contains(&name.to_string()), "{name} missing from {inside:?}");
    }
    let module = labels(&client.request(11, "textDocument/completion", at(&main, MAIN, 10, "helper(3", 0)));
    assert_eq!(module, ["helper", "Point"]);

    let broken = format!("{MAIN}q = p.\n");
    client.change(&main, &broken);
    let fields = labels(&client.request(12, "textDocument/completion", at(&main, &broken, 11, "p.", 2)));
    assert_eq!(fields, ["x", "y"]);
    client.stop();
    let _ = std::fs::remove_dir_all(&dir);
}
