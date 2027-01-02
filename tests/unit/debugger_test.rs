mod support;
use support::scratch_dir;

use std::io::{BufRead, BufReader, Read, Write};
use std::path::{Path, PathBuf};
use std::process::{Child, ChildStdin, ChildStdout, Command, Stdio};

use serde_json::{Value, json};

const HELPER: &str = "RATE = 3

fun scale(n):
    result = n * RATE
    return result
";

const PROGRAM: &str = r#"import shop

struct User:
    name
    tags = []

total = 0
users = [User("Ada", ["x"]), User("Bob")]
prices = {"tea": 2.5, "a b": [1, 2], [1, 2]: "pair"}

fun add(a, b: int):
    global total
    c = a + b
    total += c
    return c

for i, name in enumerate(["p", "q"]):
    x = add(i, 2)
    print(name, x)

fun outer(k):
    count = 0
    fun inner(z):
        nonlocal count
        count += z
        return count
    inner(k)
    return count

print(outer(4), shop.scale(5))
try:
    error("caught")
catch e:
    print(e)
big = range(5000)
print(sorted([1, 2], key=lambda v: -v))
print(users[9])
"#;

fn xe() -> Command {
    let mut command = Command::new(env!("CARGO_BIN_EXE_xe"));
    command.env("XE_CACHE_DIR", std::env::temp_dir().join("xe_test_cache"));
    command
}

fn project() -> PathBuf {
    let dir = scratch_dir();
    std::fs::write(dir.join("shop.xe"), HELPER).unwrap();
    std::fs::write(dir.join("main.xe"), PROGRAM).unwrap();
    dir
}

fn debug(dir: &Path, args: &[&str], commands: &[&str]) -> (String, String, i32) {
    let mut child = xe()
        .current_dir(dir)
        .arg("debug")
        .args(args)
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .spawn()
        .unwrap();
    child.stdin.take().unwrap().write_all((commands.join("\n") + "\n").as_bytes()).unwrap();
    let output = child.wait_with_output().unwrap();
    let text = |bytes: Vec<u8>| String::from_utf8(bytes).unwrap().replace("\r\n", "\n");
    (text(output.stdout), text(output.stderr), output.status.code().unwrap_or(-1))
}

#[test]
fn stepping_in_the_terminal() {
    let dir = project();
    let commands = [
        "v", "b 17", "b", "c", "v", "p users[0].name", "p prices[\"a b\"][1]", "p prices[[1, 2]]", "p nothing", "zz",
        "s", "s", "w", "v", "u", "down", "o", "p x", "d", "b 99", "b shop.xe:4", "c", "g", "v", "d", "c", "p big[-1]", "c",
    ];
    let (output, session, code) = debug(&dir, &["main.xe"], &commands);
    assert_eq!(output, "p 2\nq 3\n4 15\ncaught\n[2, 1]\n");
    assert_eq!(code, 1);
    let shown = session.replace("(debug) ", "");
    let expected = "Debugging main.xe. Type h for help.
main.xe:7 in main program
     6  
>    7  total = 0
     8  users = [User(\"Ada\", [\"x\"]), User(\"Bob\")]
  no variables here yet
Will stop at main.xe:17
  main.xe:17
main.xe:17 in main program
    16  
>   17  for i, name in enumerate([\"p\", \"q\"]):
    18      x = add(i, 2)
  total = 0
  users = [User { name: \"Ada\", tags: [\"x\"] }, User { name: \"Bob\", tags: [] }]
  prices = {\"tea\": 2.5, \"a b\": [1, 2], [1, 2]: \"pair\"}
\"Ada\"
2
\"pair\"
There is no variable 'nothing' here. p takes a name, a field or an item, not a calculation.
Unknown command 'zz'. Type h for help.
main.xe:18 in main program
    17  for i, name in enumerate([\"p\", \"q\"]):
>   18      x = add(i, 2)
    19      print(name, x)
main.xe:13 in add
    12      global total
>   13      c = a + b
    14      total += c
> add  main.xe:13
  main program  main.xe:18
  a = 0
  b = 2
main.xe:18 in main program
    17  for i, name in enumerate([\"p\", \"q\"]):
>   18      x = add(i, 2)
    19      print(name, x)
main.xe:13 in add
    12      global total
>   13      c = a + b
    14      total += c
main.xe:19 in main program
    18      x = add(i, 2)
>   19      print(name, x)
    20  
2
Removed 1 breakpoint.
Cannot do that: there is no code to stop at on line 99 of main.xe or after it
Will stop at shop.xe:4
shop.xe:4 in scale
     3  fun scale(n):
>    4      result = n * RATE
     5      return result
  RATE = 3
  n = 5
Removed 1 breakpoint.

Error: list index 9 out of bounds (length 2)
main.xe:37 in main program
    36  print(sorted([1, 2], key=lambda v: -v))
>   37  print(users[9])
4999
";
    assert!(shown.starts_with(expected), "{shown}");
    assert!(shown.contains("The program has stopped with exit code 1."), "{shown}");
}

#[test]
fn breakpoints_on_the_command_line() {
    let dir = project();
    let commands = ["p count", "s", "w", "c", "p result", "q"];
    let (output, session, code) = debug(&dir, &["-b", "27", "-b", "shop.xe:5", "main.xe", "extra"], &commands);
    assert_eq!((output.as_str(), code), ("p 2\nq 3\n", 0));
    assert!(session.contains("> outer.inner  main.xe:25\n  outer  main.xe:27\n  main program  main.xe:30\n"), "{session}");
    assert!(session.contains("shop.xe:5 in scale"), "{session}");
    assert!(session.ends_with("(debug) 15\n(debug) "), "{session}");

    let (_, message, code) = debug(&dir, &["-b", "x", "main.xe"], &[]);
    assert_eq!((message.as_str(), code), ("Error: 'x' is not a line; use a number such as 12, or file.xe:12\n", 1));
}

struct Client {
    child: Child,
    input: ChildStdin,
    output: BufReader<ChildStdout>,
    sent: i64,
    events: Vec<Value>,
}

impl Client {
    fn start() -> Client {
        let mut child =
            xe().arg("debug-adapter").stdin(Stdio::piped()).stdout(Stdio::piped()).stderr(Stdio::null()).spawn().unwrap();
        let input = child.stdin.take().unwrap();
        let output = BufReader::new(child.stdout.take().unwrap());
        let mut client = Client { child, input, output, sent: 0, events: Vec::new() };
        client.ask("initialize", json!({"adapterID": "xe"})).unwrap();
        client
    }

    fn receive(&mut self) -> Value {
        let mut length = 0;
        loop {
            let mut line = String::new();
            assert!(self.output.read_line(&mut line).unwrap() > 0, "the adapter stopped");
            match line.trim_end().strip_prefix("Content-Length: ") {
                Some(size) => length = size.parse().unwrap(),
                None => break,
            }
        }
        let mut body = vec![0; length];
        self.output.read_exact(&mut body).unwrap();
        serde_json::from_slice(&body).unwrap()
    }

    fn ask(&mut self, command: &str, arguments: Value) -> Result<Value, String> {
        self.sent += 1;
        let request = json!({"type": "request", "seq": self.sent, "command": command, "arguments": arguments}).to_string();
        write!(self.input, "Content-Length: {}\r\n\r\n{request}", request.len()).unwrap();
        self.input.flush().unwrap();
        loop {
            let message = self.receive();
            if message["type"] == "response" && message["request_seq"] == self.sent {
                return match message["success"] == true {
                    true => Ok(message["body"].clone()),
                    false => Err(message["message"].as_str().unwrap_or_default().to_string()),
                };
            }
            self.events.push(message);
        }
    }

    fn event(&mut self, name: &str) -> Value {
        loop {
            if let Some(index) = self.events.iter().position(|event| event["event"] == name) {
                return self.events.remove(index)["body"].clone();
            }
            let message = self.receive();
            self.events.push(message);
        }
    }

    fn stopped(&mut self) -> (String, String) {
        let reason = self.event("stopped")["reason"].as_str().unwrap().to_string();
        let stack = self.ask("stackTrace", json!({"threadId": 1})).unwrap();
        let frames = stack["stackFrames"].as_array().unwrap().iter();
        let shown = frames.map(|frame| format!("{}:{}", frame["name"].as_str().unwrap(), frame["line"]));
        (reason, shown.collect::<Vec<_>>().join(" "))
    }

    fn names(&mut self, reference: &Value) -> String {
        let answer = self.ask("variables", json!({"variablesReference": reference})).unwrap();
        let variables = answer["variables"].as_array().unwrap().iter();
        let shown = variables.map(|variable| format!("{}={}", variable["evaluateName"].as_str().unwrap(), variable["value"]));
        shown.collect::<Vec<_>>().join(" ")
    }
}

#[test]
fn debugging_from_an_editor() {
    let dir = project();
    let file = dir.join("main.xe").to_string_lossy().into_owned();
    let mut client = Client::start();
    client.ask("launch", json!({"program": file})).unwrap();
    client.event("initialized");
    let places = json!({"source": {"path": file}, "breakpoints": [{"line": 16}, {"line": 27}, {"line": 90}]});
    let places = client.ask("setBreakpoints", places).unwrap();
    let verified: Vec<_> = places["breakpoints"].as_array().unwrap().iter().map(|p| (&p["line"], &p["verified"])).collect();
    assert_eq!(json!(verified), json!([[17, true], [27, true], [90, false]]));
    client.ask("configurationDone", json!({})).unwrap();
    assert_eq!(client.stopped(), ("breakpoint".into(), "main program:17".into()));
    client.ask("continue", json!({})).unwrap();
    assert_eq!(client.stopped(), ("breakpoint".into(), "outer:27 main program:30".into()));
    client.ask("stepIn", json!({})).unwrap();
    assert_eq!(client.stopped(), ("step".into(), "outer.inner:25 outer:27 main program:30".into()));
    let scopes = client.ask("scopes", json!({"frameId": 2})).unwrap();
    let locals = client.names(&scopes["scopes"][0]["variablesReference"]);
    assert_eq!(locals, r#"k="4" count="0" inner="<function outer.inner>""#);
    let prices = client.ask("evaluate", json!({"expression": "prices", "frameId": 1})).unwrap();
    assert_eq!(client.names(&prices["variablesReference"]), r#"prices["tea"]="2.5" prices["a b"]="[1, 2]" prices[[1, 2]]="\"pair\"""#);
    let missing = client.ask("evaluate", json!({"expression": "nothing", "frameId": 1}));
    assert_eq!(missing, Err("There is no variable 'nothing' here.".into()));
    client.ask("stepOut", json!({})).unwrap();
    assert_eq!(client.stopped(), ("step".into(), "outer:28 main program:30".into()));
    client.ask("next", json!({})).unwrap();
    assert_eq!(client.stopped(), ("step".into(), "scale:4 main program:30".into()));
    client.ask("continue", json!({})).unwrap();
    assert_eq!(client.stopped(), ("exception".into(), "main program:37".into()));
    client.ask("continue", json!({})).unwrap();
    assert_eq!(client.event("exited")["exitCode"], 1);
    client.event("terminated");
    let output: String = client
        .events
        .iter()
        .filter(|event| event["event"] == "output" && event["body"]["category"] == "stdout")
        .map(|event| event["body"]["output"].as_str().unwrap().replace("\r\n", "\n"))
        .collect();
    assert_eq!(output, "p 2\nq 3\n4 15\ncaught\n[2, 1]\n");
    client.ask("disconnect", json!({})).unwrap();
    assert!(client.child.wait().unwrap().success());
}

#[test]
fn pausing_and_stopping_from_an_editor() {
    let dir = scratch_dir();
    let file = dir.join("main.xe");
    std::fs::write(&file, "n = 0\nwhile true:\n    n += 1\n").unwrap();
    let mut client = Client::start();
    client.ask("launch", json!({"program": file, "stopOnEntry": true})).unwrap();
    client.ask("configurationDone", json!({})).unwrap();
    assert_eq!(client.stopped(), ("entry".into(), "main program:1".into()));
    client.ask("continue", json!({})).unwrap();
    client.ask("pause", json!({})).unwrap();
    assert_eq!(client.stopped().0, "pause");
    client.ask("terminate", json!({})).unwrap();
    client.event("terminated");
    client.ask("disconnect", json!({})).unwrap();

    std::fs::write(&file, "keys = {\"1\": \"text\", 1: \"number\"}\nwrite(\"no line end é\")\nx = 1\n").unwrap();
    let mut client = Client::start();
    client.ask("launch", json!({"program": file})).unwrap();
    client.ask("setBreakpoints", json!({"source": {"path": file}, "breakpoints": [{"line": 3}]})).unwrap();
    client.ask("configurationDone", json!({})).unwrap();
    assert_eq!(client.stopped().0, "breakpoint");
    assert_eq!(client.event("output")["output"], "no line end é");
    for (key, value) in [("1", "\"number\""), ("\"1\"", "\"text\""), ("'1'", "\"text\"")] {
        let shown = client.ask("evaluate", json!({"expression": format!("keys[{key}]"), "frameId": 1})).unwrap();
        assert_eq!(shown["result"], value, "{key}");
    }
    let Client { mut child, input, .. } = client;
    drop(input);
    assert!(child.wait().unwrap().success());

    std::fs::write(&file, "x = [1\n").unwrap();
    let mut client = Client::start();
    let failure = client.ask("launch", json!({"program": file})).unwrap_err();
    assert!(failure.starts_with("Error in ") && failure.contains("main.xe at line 2"), "{failure}");
}

#[test]
fn stepping_over_a_rust_function() {
    let dir = scratch_dir();
    let source = "rust fun first(items: list[int], extra: text) -> int:\n    items[0] + extra.parse::<i64>()?\n\nfun go():\n    x = first([3], \"4\")\n    print(x)\n    return first([], \"4\")\ngo()\n";
    std::fs::write(dir.join("main.xe"), source).unwrap();
    let (stdout, stderr, code) = debug(&dir, &["-b", "5", "main.xe"], &["n", "v", "c", "c"]);
    assert_eq!(stdout, "7\n", "{stderr}");
    assert!(stderr.contains("x = 7") && stderr.contains("index out of bounds"), "{stderr}");
    assert_eq!(code, 1, "{stderr}");
    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn programs_print_the_same_in_the_debugger() {
    let names = ["tasks", "task_errors", "list_keys", "type_annotations"];
    std::thread::scope(|scope| {
        for name in names {
            scope.spawn(move || {
                let file = Path::new(env!("CARGO_MANIFEST_DIR")).join(format!("tests/golden/{name}.xe"));
                let expected = std::fs::read_to_string(file.with_extension("out")).unwrap().replace("\r\n", "\n");
                let (output, session, _) = debug(Path::new("."), &[file.to_str().unwrap()], &["c", "c", "c"]);
                let expected = expected.split("--- errors").next().unwrap();
                assert_eq!(output, expected, "{name}: {session}");
            });
        }
    });
}

#[test]
fn map_keys_keep_their_type() {
    let dir = project();
    std::fs::write(dir.join("keys.xe"), "m = {\"true\": \"words\", true: \"flag\", \"name\": 1}\nprint(m)\n").unwrap();
    let (_, session, code) = debug(&dir, &["-b", "2", "keys.xe"], &["p m[true]", "p m[\"true\"]", "p m.name", "c"]);
    assert_eq!(code, 0);
    assert!(session.contains("(debug) \"flag\"\n(debug) \"words\"\n(debug) 1\n"), "{session}");
}
