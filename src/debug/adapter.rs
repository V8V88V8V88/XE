use std::collections::BTreeMap;
use std::io::{BufRead, Read, Write};
use std::path::{Path, PathBuf};
use std::process::{Child, Command, Stdio};
use std::sync::mpsc::{Receiver, Sender, channel};
use std::time::{Duration, Instant};

use serde_json::{Value, json};

use super::{Door, Item, Link, Program, Stop, shown_path};

enum Event {
    Client(Value),
    Program(Option<Stop>),
    Output(&'static str, String),
    Closed,
}

enum Scope {
    Locals(usize),
    Globals(usize),
    Item { id: usize, path: String, kind: String },
}

struct Adapter {
    events: Receiver<Event>,
    sender: Sender<Event>,
    waiting: Vec<Value>,
    sequence: i64,
    terminal: bool,
    session: Option<Session>,
    breaks: BTreeMap<PathBuf, Vec<usize>>,
    stop: Option<Stop>,
    scopes: Vec<Scope>,
    entry: PathBuf,
    stop_on_entry: bool,
    entered: bool,
    closed: bool,
}

struct Session {
    program: Program,
    link: Link,
    child: Option<Child>,
    readers: Vec<std::thread::JoinHandle<()>>,
}

pub fn run() -> i32 {
    let (sender, events) = channel();
    let client = sender.clone();
    std::thread::spawn(move || {
        let mut input = std::io::stdin().lock();
        while let Some(message) = read_message(&mut input) {
            if client.send(Event::Client(message)).is_err() {
                return;
            }
        }
        let _ = client.send(Event::Closed);
    });
    let mut adapter = Adapter {
        events,
        sender,
        waiting: Vec::new(),
        sequence: 0,
        terminal: false,
        session: None,
        breaks: BTreeMap::new(),
        stop: None,
        scopes: Vec::new(),
        entry: PathBuf::new(),
        stop_on_entry: false,
        entered: false,
        closed: false,
    };
    adapter.serve();
    adapter.finish();
    0
}

fn read_message(input: &mut impl BufRead) -> Option<Value> {
    let mut length = 0;
    loop {
        let mut line = String::new();
        if input.read_line(&mut line).ok()? == 0 {
            return None;
        }
        let line = line.trim_end();
        if line.is_empty() {
            break;
        }
        if let Some((name, value)) = line.split_once(':')
            && name.eq_ignore_ascii_case("content-length")
        {
            length = value.trim().parse().ok()?;
        }
    }
    let mut body = vec![0; length];
    input.read_exact(&mut body).ok()?;
    serde_json::from_slice(&body).ok()
}

impl Adapter {
    fn send(&mut self, mut message: Value) {
        self.sequence += 1;
        message["seq"] = json!(self.sequence);
        let body = message.to_string();
        let mut output = std::io::stdout().lock();
        let _ = write!(output, "Content-Length: {}\r\n\r\n{body}", body.len());
        let _ = output.flush();
    }

    fn event(&mut self, name: &str, body: Value) {
        self.send(json!({"type": "event", "event": name, "body": body}));
    }

    fn answer(&mut self, request: &Value, result: Result<Value, String>) {
        let mut response = json!({
            "type": "response",
            "request_seq": request["seq"],
            "command": request["command"],
            "success": result.is_ok(),
        });
        match result {
            Ok(body) => response["body"] = body,
            Err(message) => {
                response["message"] = json!(message);
                response["body"] = json!({"error": {"id": 1, "format": message.replace(['{', '}'], "'"), "showUser": true}});
            }
        }
        self.send(response);
    }

    fn serve(&mut self) {
        loop {
            let event = match self.waiting.is_empty() {
                true => self.events.recv(),
                false => Ok(Event::Client(self.waiting.remove(0))),
            };
            match event {
                Ok(Event::Client(message)) => {
                    if message["type"] == "request" && !self.request(&message) {
                        return;
                    }
                }
                Ok(Event::Program(Some(stop))) => self.stopped(stop),
                Ok(Event::Program(None)) => {
                    self.ended();
                }
                Ok(Event::Output(category, text)) => self.event("output", json!({"category": category, "output": text})),
                Ok(Event::Closed) | Err(_) => return,
            }
            if self.closed && self.waiting.is_empty() {
                return;
            }
        }
    }

    fn stopped(&mut self, stop: Stop) {
        if self.stop_on_entry
            && !self.entered
            && let Some(session) = &self.session
            && session.program.before(&self.entry, &stop)
        {
            session.link.tell("step");
            return;
        }
        let mut body = json!({"threadId": 1, "allThreadsStopped": true, "reason": stop.reason});
        if stop.reason == "error" {
            body["reason"] = json!("exception");
            body["description"] = json!("The program failed");
            body["text"] = json!(stop.text);
        } else if self.stop_on_entry && !self.entered {
            body["reason"] = json!("entry");
        }
        self.entered = true;
        self.stop = Some(stop);
        self.scopes.clear();
        self.event("stopped", body);
    }

    fn ended(&mut self) {
        let Some(mut session) = self.session.take() else {
            return;
        };
        self.stop = None;
        let code = session.child.as_mut().and_then(|child| child.wait().ok()).map(|status| status.code().unwrap_or(1));
        for reader in session.readers {
            let _ = reader.join();
        }
        while let Ok(event) = self.events.try_recv() {
            match event {
                Event::Output(category, text) => self.event("output", json!({"category": category, "output": text})),
                Event::Client(message) => self.waiting.push(message),
                Event::Program(_) => {}
                Event::Closed => self.closed = true,
            }
        }
        if let Some(code) = code {
            self.event("exited", json!({"exitCode": code}));
        }
        self.event("terminated", json!({}));
    }

    fn finish(&mut self) {
        if let Some(mut session) = self.session.take() {
            session.link.close();
            if let Some(child) = &mut session.child {
                let _ = child.kill();
                let _ = child.wait();
            }
        }
    }

    fn request(&mut self, request: &Value) -> bool {
        let arguments = &request["arguments"];
        let result = match request["command"].as_str().unwrap_or_default() {
            "initialize" => {
                self.terminal = arguments["supportsRunInTerminalRequest"] == true;
                Ok(json!({
                    "supportsConfigurationDoneRequest": true,
                    "supportsEvaluateForHovers": true,
                    "supportsTerminateRequest": true,
                }))
            }
            "launch" => {
                let result = self.launch(arguments);
                let started = result.is_ok();
                self.answer(request, result);
                if started {
                    self.event("initialized", json!({}));
                }
                return true;
            }
            "setBreakpoints" => Ok(self.set_breakpoints(arguments)),
            "configurationDone" => {
                self.answer(request, Ok(json!({})));
                self.tell(if self.stop_on_entry { "step" } else { "go" });
                return true;
            }
            "threads" => Ok(json!({"threads": [{"id": 1, "name": "main"}]})),
            "stackTrace" => Ok(self.stack()),
            "scopes" => Ok(self.scopes(arguments)),
            "variables" => Ok(self.variables(arguments)),
            "evaluate" => self.evaluate(arguments),
            "continue" => return self.resume(request, "go"),
            "next" => return self.resume(request, "next"),
            "stepIn" => return self.resume(request, "step"),
            "stepOut" => return self.resume(request, "out"),
            "pause" => {
                self.tell("pause");
                Ok(json!({}))
            }
            "terminate" => {
                self.finish();
                self.answer(request, Ok(json!({})));
                self.event("terminated", json!({}));
                return true;
            }
            "disconnect" => {
                self.finish();
                self.answer(request, Ok(json!({})));
                return false;
            }
            "setExceptionBreakpoints" | "setFunctionBreakpoints" => Ok(json!({"breakpoints": []})),
            "source" => Err("The source of this file is not available.".to_string()),
            other => Err(format!("xe does not support '{other}'.")),
        };
        self.answer(request, result);
        true
    }

    fn tell(&self, command: &str) {
        if let Some(session) = &self.session {
            session.link.tell(command);
        }
    }

    fn resume(&mut self, request: &Value, command: &str) -> bool {
        if self.stop.take().is_none() {
            self.answer(request, Err("The program is not paused.".to_string()));
            return true;
        }
        self.answer(request, Ok(json!({"allThreadsContinued": true})));
        self.tell(command);
        true
    }

    fn launch(&mut self, arguments: &Value) -> Result<Value, String> {
        let file = arguments["program"].as_str().filter(|file| !file.is_empty());
        let file = PathBuf::from(file.ok_or("Set \"program\" to the .xe file to debug.")?);
        let rustc = crate::resolve_rustc().ok_or("XE needs Rust to build programs. Run `xe setup` in a terminal.")?;
        self.stop_on_entry = arguments["stopOnEntry"] == true;
        self.entry = file.clone();
        let program = Program::build(&rustc, &file).map_err(|message| {
            self.event("output", json!({"category": "stderr", "output": format!("{message}\n")}));
            message.lines().next().unwrap_or_default().to_string()
        })?;
        let texts = |value: &Value| {
            let values = value.as_array().into_iter().flatten();
            values.map(|value| value.as_str().map_or_else(|| value.to_string(), str::to_string)).collect::<Vec<_>>()
        };
        let folder = file.parent().filter(|folder| !folder.as_os_str().is_empty()).unwrap_or(Path::new("."));
        let folder = arguments["cwd"].as_str().map_or_else(|| folder.to_path_buf(), PathBuf::from);
        let args = texts(&arguments["args"]);
        let door = Door::open()?;
        let path = std::path::absolute(program.binary.path()).unwrap_or_else(|_| program.binary.path().to_path_buf());
        let mut command = Command::new(&path);
        crate::name_program(&mut command, &path, &file);
        command.args(&args).current_dir(&folder);
        command.env("XE_DEBUG_PORT", door.port.to_string()).env("XE_DEBUG_TOKEN", &door.token);
        for (name, value) in arguments["env"].as_object().into_iter().flatten() {
            command.env(name, value.as_str().map_or_else(|| value.to_string(), str::to_string));
        }

        let mut child = None;
        let mut readers = Vec::new();
        if self.terminal && arguments["console"] != "internalConsole" {
            let mut variables = serde_json::Map::new();
            for (name, value) in command.get_envs() {
                variables.insert(name.to_string_lossy().into(), json!(value.map(|value| value.to_string_lossy())));
            }
            let mut line = vec![shown_path(&path)];
            line.extend(args);
            self.run_in_terminal(json!({
                "kind": "integrated",
                "title": "XE",
                "cwd": shown_path(&folder),
                "args": line,
                "env": variables,
            }))?;
        } else {
            command.stdin(Stdio::null()).stdout(Stdio::piped()).stderr(Stdio::piped());
            let mut started = command.spawn().map_err(|error| format!("The program did not start: {error}"))?;
            let outputs: [(_, Option<Box<dyn Read + Send>>); 2] = [
                ("stdout", started.stdout.take().map(|output| Box::new(output) as _)),
                ("stderr", started.stderr.take().map(|output| Box::new(output) as _)),
            ];
            for (category, output) in outputs {
                if let Some(output) = output {
                    readers.push(forward(category, output, self.sender.clone()));
                }
            }
            child = Some(started);
        }
        let link = door.wait(|| child.as_mut().is_some_and(|child| !matches!(child.try_wait(), Ok(None))));
        let Some(mut link) = link else {
            if let Some(child) = &mut child {
                let _ = child.kill();
            }
            return Err("The program did not start.".to_string());
        };
        let sender = self.sender.clone();
        link.listen(move |stop| drop(sender.send(Event::Program(stop))));
        self.session = Some(Session { program, link, child, readers });
        Ok(json!({}))
    }

    fn run_in_terminal(&mut self, arguments: Value) -> Result<(), String> {
        self.send(json!({"type": "request", "command": "runInTerminal", "arguments": arguments}));
        let deadline = Instant::now() + Duration::from_secs(60);
        while let Ok(event) = self.events.recv_timeout(deadline.saturating_duration_since(Instant::now())) {
            match event {
                Event::Client(message) if message["type"] == "response" => {
                    return match message["success"] == true {
                        true => Ok(()),
                        false => Err(format!("The terminal did not open. {}", message["message"].as_str().unwrap_or(""))),
                    };
                }
                Event::Client(message) => self.waiting.push(message),
                Event::Closed => {
                    self.closed = true;
                    break;
                }
                _ => {}
            }
        }
        Err("The terminal did not open.".to_string())
    }

    fn set_breakpoints(&mut self, arguments: &Value) -> Value {
        let file = PathBuf::from(arguments["source"]["path"].as_str().unwrap_or_default());
        let wanted = arguments["breakpoints"].as_array().into_iter().flatten();
        let wanted: Vec<usize> = wanted.map(|place| place["line"].as_u64().unwrap_or(0) as usize).collect();
        let Some(session) = &self.session else {
            return json!({"breakpoints": wanted.iter().map(|line| json!({"verified": false, "line": line})).collect::<Vec<_>>()});
        };
        let lines: Vec<Option<usize>> = wanted.iter().map(|line| session.program.resolve(&file, *line)).collect();
        self.breaks.insert(file, lines.iter().flatten().copied().collect());
        let places: Vec<(PathBuf, usize)> =
            self.breaks.iter().flat_map(|(file, lines)| lines.iter().map(|line| (file.clone(), *line))).collect();
        session.link.tell(&format!("breaks {}", session.program.ids(places.iter())));
        let shown = wanted.iter().zip(lines).map(|(line, found)| match found {
            Some(line) => json!({"verified": true, "line": line}),
            None => json!({"verified": false, "line": line, "message": "There is no code to stop at here."}),
        });
        json!({"breakpoints": shown.collect::<Vec<_>>()})
    }

    fn stack(&self) -> Value {
        let (Some(stop), Some(session)) = (&self.stop, &self.session) else {
            return json!({"stackFrames": [], "totalFrames": 0});
        };
        let frames = stop.frames.iter().enumerate().map(|(index, (name, place))| {
            let mut frame = json!({"id": index + 1, "name": name, "line": 0, "column": 0});
            if let Some((file, line)) = session.program.place(*place) {
                let path = shown_path(file);
                let name = file.file_name().unwrap_or_default().to_string_lossy();
                frame["line"] = json!(line);
                frame["column"] = json!(1);
                frame["source"] = json!({"name": name, "path": path});
            }
            frame
        });
        let frames: Vec<Value> = frames.collect();
        json!({"totalFrames": frames.len(), "stackFrames": frames})
    }

    fn scopes(&mut self, arguments: &Value) -> Value {
        let frame = (arguments["frameId"].as_u64().unwrap_or(1) as usize).saturating_sub(1);
        let first = self.scopes.len() + 1;
        self.scopes.push(Scope::Locals(frame));
        self.scopes.push(Scope::Globals(frame));
        json!({"scopes": [
            {"name": "Locals", "presentationHint": "locals", "variablesReference": first, "expensive": false},
            {"name": "Globals", "variablesReference": first + 1, "expensive": false},
        ]})
    }

    fn variables(&mut self, arguments: &Value) -> Value {
        let reference = arguments["variablesReference"].as_u64().unwrap_or(0) as usize;
        let (Some(session), Some(_)) = (&self.session, &self.stop) else {
            return json!({"variables": []});
        };
        let (items, parent) = match reference.checked_sub(1).and_then(|index| self.scopes.get(index)) {
            Some(Scope::Locals(frame)) => (session.link.ask(&format!("locals 200 {frame}")), None),
            Some(Scope::Globals(frame)) => (session.link.ask(&format!("globals 200 {frame}")), None),
            Some(Scope::Item { id, path, kind }) => {
                let start = arguments["start"].as_u64().unwrap_or(0);
                let count = arguments["count"].as_u64().filter(|count| *count > 0).unwrap_or(1000);
                let items = session.link.ask(&format!("children 200 {id} {start} {count}"));
                (items, Some((path.clone(), kind.clone())))
            }
            None => (Vec::new(), None),
        };
        let shown = items.into_iter().map(|item| {
            let path = match &parent {
                None => item.name.clone(),
                Some((parent, kind)) if matches!(kind.as_str(), "list" | "map") => format!("{parent}[{}]", item.name),
                Some((_, kind)) if kind == "set" => String::new(),
                Some((parent, _)) => format!("{parent}.{}", item.name),
            };
            let mut shown = self.shown(&item, &path);
            shown["name"] = json!(item.name);
            shown["value"] = json!(item.text);
            if !path.is_empty() {
                shown["evaluateName"] = json!(path);
            }
            shown
        });
        json!({"variables": shown.collect::<Vec<_>>()})
    }

    fn shown(&mut self, item: &Item, path: &str) -> Value {
        let mut shown = json!({"type": item.kind, "variablesReference": 0});
        if item.count > 0 {
            self.scopes.push(Scope::Item { id: item.id, path: path.to_string(), kind: item.kind.clone() });
            shown["variablesReference"] = json!(self.scopes.len());
            if item.kind == "list" {
                shown["indexedVariables"] = json!(item.count);
            }
        }
        shown
    }

    fn evaluate(&mut self, arguments: &Value) -> Result<Value, String> {
        let expression = arguments["expression"].as_str().unwrap_or_default().trim().to_string();
        let frame = (arguments["frameId"].as_u64().unwrap_or(1) as usize).saturating_sub(1);
        let (Some(session), Some(_)) = (&self.session, &self.stop) else {
            return Err("The program is not paused.".to_string());
        };
        let Some(item) = session.link.lookup(frame, 10_000, &expression) else {
            return Err(format!("There is no variable '{expression}' here."));
        };
        let mut shown = self.shown(&item, &expression);
        shown["result"] = json!(item.text);
        Ok(shown)
    }
}

fn forward(category: &'static str, output: Box<dyn Read + Send>, sender: Sender<Event>) -> std::thread::JoinHandle<()> {
    std::thread::spawn(move || {
        let mut output = output;
        let mut chunk = [0; 8192];
        let mut pending: Vec<u8> = Vec::new();
        loop {
            let size = output.read(&mut chunk).unwrap_or(0);
            pending.extend_from_slice(&chunk[..size]);
            let cut = pending.utf8_chunks().last().map_or(0, |last| last.invalid().len());
            let tail = &pending[pending.len() - cut..];
            let unfinished = size > 0 && std::str::from_utf8(tail).is_err_and(|error| error.error_len().is_none());
            let rest = pending.split_off(pending.len() - if unfinished { cut } else { 0 });
            let text = String::from_utf8_lossy(&std::mem::replace(&mut pending, rest)).into_owned();
            if !text.is_empty() && sender.send(Event::Output(category, text)).is_err() || size == 0 {
                return;
            }
        }
    })
}
