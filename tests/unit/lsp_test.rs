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
    last_diagnostics: Value,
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
        let mut client = Client {
            child,
            input,
            output,
            last_diagnostics: Value::Null,
        };
        client.send(json!({"jsonrpc": "2.0", "id": 1, "method": "initialize", "params": {"capabilities": {"textDocument": {"completion": {"completionItem": {"snippetSupport": true}}}}}}));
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
            self.last_diagnostics = message["params"]["diagnostics"].clone();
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

    fn response(&mut self, id: u64) -> Value {
        loop {
            let message = self.receive();
            if message["id"] == id {
                return message;
            }
        }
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
        [(
            "main.xe".to_string(),
            vec![
                (range(0, 16, 22), "'helper' is imported but never used".to_string()),
                (range(1, 6, 11), "undefined function 'helpr'".to_string()),
            ]
        )]
    );

    client.open(&lib, "fun helper(x):\n    return x + y\n");
    assert_eq!(
        client.diagnostics(2),
        [
            ("lib.xe".to_string(), vec![(range(1, 15, 16), "undefined variable 'y'".to_string())]),
            (
                "main.xe".to_string(),
                vec![
                    (range(0, 16, 22), "'helper' is imported but never used".to_string()),
                    (range(1, 6, 11), "undefined function 'helpr'".to_string()),
                ]
            ),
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

const LIB: &str = "# Adds one to a number.\nfun helper(x):\n    return x + 1\n\nstruct Point:\n    x\n    y\n\n    fun moved(self, dx):\n        return Point(self.x + dx, self.y)\n";

const EXTRA: &str = "fun triple(n):\n    return n * 3\n";

const MAIN: &str = "from lib import helper, Point\nimport lib\n\nfun total(items):\n    sum = 0\n    for item in items:\n        sum = sum + helper(item)\n    return sum\n\np = Point(1, 2)\nprint(total([1, 2]), p.x, lib.helper(3), length(\"नमस्ते\"))\n\ntest \"adds\":\n    assert_equal(total([1]), 2)\n";

fn project() -> (std::path::PathBuf, std::path::PathBuf, Client) {
    let dir = scratch_dir();
    let main = dir.join("main.xe");
    std::fs::write(dir.join("lib.xe"), LIB).unwrap();
    std::fs::write(dir.join("extra.xe"), EXTRA).unwrap();
    std::fs::write(&main, MAIN).unwrap();
    let mut client = Client::start();
    client.open(&main, MAIN);
    assert_eq!(client.diagnostics(1), [("main.xe".to_string(), vec![])]);
    (dir, main, client)
}

fn finish(dir: std::path::PathBuf, client: Client) {
    client.stop();
    let _ = std::fs::remove_dir_all(&dir);
}

fn hover_text(client: &mut Client, id: u64, at: Value) -> String {
    client.request(id, "textDocument/hover", at)["contents"]["value"].as_str().unwrap_or("").to_string()
}

fn spots(result: &Value) -> Vec<(String, u64, u64)> {
    let mut found: Vec<(String, u64, u64)> = result
        .as_array()
        .unwrap()
        .iter()
        .map(|item| {
            let (file, line, start, _) = place(item);
            (file, line, start)
        })
        .collect();
    found.sort();
    found
}

fn edits(result: &Value) -> Vec<(String, u64, u64, String)> {
    let mut found = Vec::new();
    for (uri, list) in result["changes"].as_object().unwrap() {
        let file = uri.rsplit('/').next().unwrap().to_string();
        for edit in list.as_array().unwrap() {
            found.push((
                file.clone(),
                edit["range"]["start"]["line"].as_u64().unwrap(),
                edit["range"]["start"]["character"].as_u64().unwrap(),
                edit["newText"].as_str().unwrap().to_string(),
            ));
        }
    }
    found.sort();
    found
}

#[test]
fn goes_to_definitions_in_the_file_and_across_imports() {
    let (dir, main, mut client) = project();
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
    finish(dir, client);
}

#[test]
fn hover_shows_types_comments_and_builtins() {
    let (dir, main, mut client) = project();
    assert_eq!(hover_text(&mut client, 10, at(&main, MAIN, 6, "helper(item", 0)), "```xe\nfun helper(x)\n```\n\nAdds one to a number.");
    assert_eq!(hover_text(&mut client, 11, at(&main, MAIN, 6, "sum", 0)), "```xe\nsum: number\n```\n\n`sum = 0`");
    assert_eq!(hover_text(&mut client, 12, at(&main, MAIN, 10, "total", 0)), "```xe\nfun total(items) -> number\n```");
    assert_eq!(hover_text(&mut client, 13, at(&main, MAIN, 9, "p", 0)), "```xe\np: struct Point\n```\n\n`p = Point(1, 2)`");
    assert_eq!(
        hover_text(&mut client, 14, at(&main, MAIN, 10, "length", 0)),
        "```xe\nlength(value) -> number\n```\n\nBuilt-in function"
    );
    let nothing = client.request(15, "textDocument/hover", at(&main, MAIN, 10, "[1, 2", 1));
    assert!(nothing.is_null(), "{nothing}");

    let hints = client.request(16, "textDocument/inlayHint", json!({
        "textDocument": {"uri": uri(&main)},
        "range": {"start": {"line": 0, "character": 0}, "end": {"line": 20, "character": 0}}
    }));
    let hints: Vec<(u64, u64, String)> = hints
        .as_array()
        .unwrap()
        .iter()
        .map(|h| (h["position"]["line"].as_u64().unwrap(), h["position"]["character"].as_u64().unwrap(), h["label"].as_str().unwrap().to_string()))
        .collect();
    assert_eq!(hints, [(4, 7, ": number".to_string()), (9, 1, ": struct Point".to_string())]);
    finish(dir, client);
}

#[test]
fn completes_names_snippets_and_imports_even_while_the_line_does_not_parse() {
    let (dir, main, mut client) = project();
    let items = client.request(10, "textDocument/completion", at(&main, MAIN, 7, "return", 0));
    let names = labels(&items);
    for name in ["items", "sum", "item", "total", "helper", "Point", "lib", "print", "length", "while"] {
        assert!(names.contains(&name.to_string()), "{name} missing from {names:?}");
    }
    let helper = items.as_array().unwrap().iter().find(|i| i["label"] == "helper").unwrap();
    assert_eq!(helper["insertText"], "helper(${1:x})$0");
    let module = labels(&client.request(11, "textDocument/completion", at(&main, MAIN, 10, "helper(3", 0)));
    assert_eq!(module, ["helper", "Point"]);

    let broken = format!("{MAIN}q = p.\n");
    client.change(&main, &broken);
    let fields = labels(&client.request(12, "textDocument/completion", at(&main, &broken, 14, "p.", 2)));
    assert_eq!(fields, ["x", "y", "moved"]);

    let typing = format!("{MAIN}q = trip\n");
    client.change(&main, &typing);
    let items = client.request(13, "textDocument/completion", at(&main, &typing, 14, "trip", 4));
    let triple = items.as_array().unwrap().iter().find(|i| i["label"] == "triple").expect("auto-import of triple");
    assert_eq!(triple["detail"], "from extra import triple");
    assert_eq!(triple["additionalTextEdits"][0]["newText"], "from extra import triple\n");
    assert_eq!(triple["additionalTextEdits"][0]["range"]["start"]["line"], 2);
    finish(dir, client);
}

#[test]
fn reports_several_errors_without_follow_on_errors_and_warns_about_unused_names() {
    let dir = scratch_dir();
    let main = dir.join("main.xe");
    std::fs::write(&main, "").unwrap();
    let mut client = Client::start();
    let text = "import lib_missing_name\nx = helpr(1)\nprint(x + 1)\ny = totl + 2\nprint(y)\n\nfun f(a):\n    unused = 1\n    _quiet = 2\n    kept = a\n    return kept\n\nfun g():\n    global shared\n    shared = 1\n\nshared = 0\ntop = 1\n";
    client.open(&main, text);
    let found = client.diagnostics(1);
    assert_eq!(found[0].1[0].1, "module 'lib_missing_name' could not be found");
    assert!(found[0].1.iter().all(|(_, message)| !message.contains("helpr") && !message.contains("totl")), "{found:?}");

    let text = "x = helpr(1)\nprint(x + 1)\ny = totl + 2\nprint(y)\n\nfun f(a):\n    unused = 1\n    _quiet = 2\n    kept = a\n    return kept\n\nfun g():\n    global shared\n    shared = 1\n\nshared = 0\ntop = 1\n";
    client.change(&main, text);
    assert_eq!(
        client.diagnostics(1),
        [(
            "main.xe".to_string(),
            vec![
                (range(0, 4, 9), "undefined function 'helpr'".to_string()),
                (range(2, 4, 8), "undefined variable 'totl'".to_string()),
                (range(6, 4, 10), "'unused' is assigned but never used".to_string()),
            ]
        )]
    );
    client.stop();
    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn the_command_line_reports_the_same_errors() {
    let dir = scratch_dir();
    let main = dir.join("main.xe");
    std::fs::write(&main, "x = helpr(1)\ny = totl + 2\n").unwrap();
    let output = Command::new(env!("CARGO_BIN_EXE_xe")).arg("compile").arg(&main).output().unwrap();
    let stderr = String::from_utf8_lossy(&output.stderr);
    assert!(!output.status.success());
    assert!(stderr.contains("helpr"), "{stderr}");
    assert!(stderr.contains("totl"), "{stderr}");
    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn quick_fixes_offer_close_names_and_imports() {
    let dir = scratch_dir();
    let main = dir.join("main.xe");
    std::fs::write(dir.join("lib.xe"), LIB).unwrap();
    std::fs::write(dir.join("extra.xe"), EXTRA).unwrap();
    std::fs::write(&main, "").unwrap();
    let mut client = Client::start();
    let text = "from lib import helper\nprint(helpr(1))\nprint(triple(2))\n";
    client.open(&main, text);
    let found = client.diagnostics(1);
    assert_eq!(found[0].1.len(), 3, "{found:?}");
    let diagnostics = client.last_diagnostics.clone();
    let actions = client.request(10, "textDocument/codeAction", json!({
        "textDocument": {"uri": uri(&main)},
        "range": {"start": {"line": 1, "character": 0}, "end": {"line": 2, "character": 0}},
        "context": {"diagnostics": diagnostics}
    }));
    let titles: Vec<String> = actions.as_array().unwrap().iter().map(|a| a["title"].as_str().unwrap().to_string()).collect();
    assert_eq!(titles, ["Change to 'helper'", "Import 'triple' from extra"]);
    let fix = &actions[0]["edit"]["changes"][uri(&main)][0];
    assert_eq!(fix["newText"], "helper");
    assert_eq!(fix["range"], range(1, 6, 11));
    client.stop();
    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn finds_references_renames_and_highlights() {
    let (dir, main, mut client) = project();
    let refs = client.request(10, "textDocument/references", json!({
        "textDocument": {"uri": uri(&main)},
        "position": at(&main, MAIN, 6, "helper", 0)["position"],
        "context": {"includeDeclaration": true}
    }));
    assert_eq!(
        spots(&refs),
        [
            ("lib.xe".to_string(), 1, 4),
            ("main.xe".to_string(), 0, 16),
            ("main.xe".to_string(), 6, 20),
            ("main.xe".to_string(), 10, 30),
        ]
    );

    let renamed = client.request(11, "textDocument/rename", json!({
        "textDocument": {"uri": uri(&main)},
        "position": at(&main, MAIN, 6, "helper", 0)["position"],
        "newName": "plus_one"
    }));
    assert_eq!(
        edits(&renamed),
        [
            ("lib.xe".to_string(), 1, 4, "plus_one".to_string()),
            ("main.xe".to_string(), 0, 16, "plus_one".to_string()),
            ("main.xe".to_string(), 6, 20, "plus_one".to_string()),
            ("main.xe".to_string(), 10, 30, "plus_one".to_string()),
        ]
    );

    let local = client.request(12, "textDocument/rename", json!({
        "textDocument": {"uri": uri(&main)},
        "position": at(&main, MAIN, 4, "sum", 0)["position"],
        "newName": "acc"
    }));
    assert_eq!(edits(&local).iter().map(|e| (e.1, e.2)).collect::<Vec<_>>(), [(4, 4), (6, 8), (6, 14), (7, 11)]);

    client.send(json!({"jsonrpc": "2.0", "id": 13, "method": "textDocument/prepareRename", "params": at(&main, MAIN, 10, "length", 0)}));
    let refused = client.response(13);
    assert!(refused["error"]["message"].as_str().unwrap().contains("own code"), "{refused}");
    client.send(json!({"jsonrpc": "2.0", "id": 14, "method": "textDocument/rename", "params": {
        "textDocument": {"uri": uri(&main)},
        "position": at(&main, MAIN, 4, "sum", 0)["position"],
        "newName": "while"
    }}));
    assert!(client.response(14)["error"]["message"].as_str().unwrap().contains("not a valid name"));

    let marks = client.request(15, "textDocument/documentHighlight", at(&main, MAIN, 7, "sum", 0));
    let marks: Vec<(u64, u64, u64)> = marks
        .as_array()
        .unwrap()
        .iter()
        .map(|m| (m["range"]["start"]["line"].as_u64().unwrap(), m["range"]["start"]["character"].as_u64().unwrap(), m["kind"].as_u64().unwrap()))
        .collect();
    assert_eq!(marks, [(4, 4, 3), (6, 8, 3), (6, 14, 2), (7, 11, 2)]);
    finish(dir, client);
}

#[test]
fn lists_symbols_signatures_formatting_and_test_lenses() {
    let (dir, main, mut client) = project();
    let lib = dir.join("lib.xe");
    client.open(&lib, LIB);
    let symbols = client.request(10, "textDocument/documentSymbol", json!({"textDocument": {"uri": uri(&lib)}}));
    let tree: Vec<(String, Vec<String>)> = symbols
        .as_array()
        .unwrap()
        .iter()
        .map(|s| {
            let children = s["children"].as_array().map(|c| c.iter().map(|c| c["name"].as_str().unwrap().to_string()).collect()).unwrap_or_default();
            (s["name"].as_str().unwrap().to_string(), children)
        })
        .collect();
    assert_eq!(tree, [("helper".to_string(), vec![]), ("Point".to_string(), vec!["x".to_string(), "y".to_string(), "moved".to_string()])]);

    let found = client.request(11, "workspace/symbol", json!({"query": "TRIP"}));
    assert_eq!(spots(&found.as_array().unwrap().iter().map(|s| s["location"].clone()).collect::<Value>()), [("extra.xe".to_string(), 0, 4)]);

    let typing = format!("{MAIN}q = helper(1, p.moved(\n");
    client.change(&main, &typing);
    let help = client.request(12, "textDocument/signatureHelp", json!({"textDocument": {"uri": uri(&main)}, "position": {"line": 14, "character": 14}}));
    assert_eq!(help["signatures"][0]["label"], "helper(x)");
    assert_eq!(help["activeParameter"], 1);
    let help = client.request(13, "textDocument/signatureHelp", json!({"textDocument": {"uri": uri(&main)}, "position": {"line": 14, "character": 24}}));
    assert_eq!(help["signatures"][0]["label"], "moved(dx) -> struct Point");
    assert_eq!(help["activeParameter"], 0);
    let help = client.request(14, "textDocument/signatureHelp", at(&main, MAIN, 10, "length(", 7));
    assert_eq!(help["signatures"][0]["label"], "length(value) -> number");

    let messy = "fun f(a):\n  if a:\n        return 1\n  return 2\n";
    client.change(&main, messy);
    let formatted = client.request(15, "textDocument/formatting", json!({"textDocument": {"uri": uri(&main)}, "options": {"tabSize": 4, "insertSpaces": true}}));
    assert_eq!(formatted[0]["newText"], "fun f(a):\n    if a:\n        return 1\n    return 2\n");
    assert_eq!(formatted[0]["range"], json!({"start": {"line": 0, "character": 0}, "end": {"line": 4, "character": 0}}));
    client.change(&main, "x = \"never closed\n");
    let unchanged = client.request(16, "textDocument/formatting", json!({"textDocument": {"uri": uri(&main)}, "options": {"tabSize": 4, "insertSpaces": true}}));
    assert!(unchanged.is_null(), "{unchanged}");

    client.change(&main, MAIN);
    let lenses = client.request(17, "textDocument/codeLens", json!({"textDocument": {"uri": uri(&main)}}));
    assert_eq!(lenses[0]["range"]["start"]["line"], 12);
    assert_eq!(lenses[0]["command"]["title"], "▶ Run test");
    assert_eq!(lenses[0]["command"]["command"], "xe.runTests");
    finish(dir, client);
}

#[test]
fn rename_refuses_fields_and_follows_aliased_imports() {
    let dir = scratch_dir();
    let main = dir.join("main.xe");
    let lib = dir.join("lib.xe");
    std::fs::write(&lib, LIB).unwrap();
    let text = "from lib import helper as h, Point\nprint(h(1))\np = Point(1, 2)\nprint(p.x)\n";
    std::fs::write(&main, text).unwrap();
    let mut client = Client::start();
    client.open(&main, text);
    assert_eq!(client.diagnostics(1), [("main.xe".to_string(), vec![])]);

    client.send(json!({"jsonrpc": "2.0", "id": 10, "method": "textDocument/prepareRename", "params": at(&main, text, 3, "x)", 0)}));
    assert!(client.response(10)["error"].is_object());

    client.send(json!({"jsonrpc": "2.0", "id": 11, "method": "textDocument/prepareRename", "params": at(&main, text, 1, "h(", 0)}));
    let refused = client.response(11);
    assert!(refused["error"]["message"].as_str().unwrap().contains("where it is defined"), "{refused}");

    client.open(&lib, LIB);
    client.send(json!({"jsonrpc": "2.0", "id": 13, "method": "textDocument/prepareRename", "params": at(&lib, LIB, 5, "x", 0)}));
    let refused = client.response(13);
    assert!(refused["error"]["message"].as_str().unwrap().contains("fields"), "{refused}");
    let renamed = client.request(12, "textDocument/rename", json!({
        "textDocument": {"uri": uri(&lib)},
        "position": at(&lib, LIB, 1, "helper", 0)["position"],
        "newName": "plus_one"
    }));
    assert_eq!(
        edits(&renamed),
        [
            ("lib.xe".to_string(), 1, 4, "plus_one".to_string()),
            ("main.xe".to_string(), 0, 16, "plus_one".to_string()),
        ]
    );
    client.stop();
    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn understands_the_file_addresses_editors_send() {
    let dir = scratch_dir().join("my files");
    std::fs::create_dir_all(&dir).unwrap();
    let main = dir.join("main.xe");
    std::fs::write(dir.join("lib.xe"), "fun helper(x):\n    return x + 1\n").unwrap();
    std::fs::write(&main, "").unwrap();
    let mut address = uri(&main).replace(' ', "%20");
    if cfg!(windows) {
        let (drive, rest) = address["file:///".len()..].split_once(':').unwrap();
        address = format!("file:///{}%3A{rest}", drive.to_lowercase());
    }

    let mut client = Client::start();
    client.send(json!({"jsonrpc": "2.0", "method": "textDocument/didOpen", "params": {
        "textDocument": {"uri": address, "languageId": "xe", "version": 1, "text": "from lib import helper\nprint(helper(missing))\n"}
    }}));
    let published = client.receive();
    assert_eq!(published["params"]["uri"], address.as_str(), "{published}");
    let messages = published["params"]["diagnostics"].as_array().unwrap();
    assert_eq!(messages.len(), 1, "{published}");
    assert_eq!(messages[0]["message"], "undefined variable 'missing'");

    let target = client.request(3, "textDocument/definition", json!({
        "textDocument": {"uri": address}, "position": {"line": 1, "character": 8}
    }));
    let target = target.to_string();
    assert!(target.contains("my%20files/lib.xe"), "{target}");
    client.stop();
    let _ = std::fs::remove_dir_all(dir.parent().unwrap());
}
