use std::collections::BTreeSet;
use std::io::{BufRead, BufReader, Write};
use std::net::{TcpListener, TcpStream};
use std::path::{Path, PathBuf};
use std::sync::mpsc::{Receiver, Sender, channel};
use std::time::{Duration, Instant};

use serde_json::Value;

use crate::ProgramBinary;
use crate::compiler::CompileMode;

mod adapter;
mod terminal;

pub use adapter::run as run_adapter;
pub use terminal::run as run_terminal;

pub struct Program {
    pub binary: ProgramBinary,
    stops: Vec<Option<(PathBuf, usize)>>,
}

impl Program {
    pub fn build(rustc: &Path, file: &Path) -> Result<Program, String> {
        let compiled =
            crate::compile_in_thread(file, CompileMode::Debug).map_err(|failure| crate::compile_error_text(&failure))?;
        let binary = crate::cached_binary(rustc, &compiled.code, "3")?;
        let stops = compiled.stops.into_iter().map(|stop| stop.map(|(file, line)| (real_path(&file), line))).collect();
        Ok(Program { binary, stops })
    }

    pub fn resolve(&self, file: &Path, line: usize) -> Option<usize> {
        let file = real_path(file);
        let lines = self.stops.iter().flatten().filter(|(known, at)| *known == file && *at >= line);
        lines.map(|(_, line)| *line).min()
    }

    pub fn ids<'a>(&self, places: impl Iterator<Item = &'a (PathBuf, usize)>) -> String {
        let wanted: BTreeSet<(PathBuf, usize)> = places.map(|(file, line)| (real_path(file), *line)).collect();
        let ids = self.stops.iter().enumerate();
        let ids = ids.filter(|(_, stop)| stop.as_ref().is_some_and(|stop| wanted.contains(stop)));
        ids.map(|(id, _)| id.to_string()).collect::<Vec<_>>().join(",")
    }

    pub fn before(&self, entry: &Path, stop: &Stop) -> bool {
        let place = stop.frames.first().and_then(|frame| self.place(frame.1));
        stop.reason == "step" && place.is_some_and(|(file, _)| *file != real_path(entry))
    }

    pub fn place(&self, id: usize) -> Option<&(PathBuf, usize)> {
        self.stops.get(id)?.as_ref()
    }
}

fn real_path(path: &Path) -> PathBuf {
    std::fs::canonicalize(path).unwrap_or_else(|_| path.to_path_buf())
}

pub fn shown_path(path: &Path) -> String {
    let text = path.to_string_lossy();
    text.strip_prefix(r"\\?\").unwrap_or(&text).to_string()
}

pub struct Door {
    listener: TcpListener,
    pub port: u16,
    pub token: String,
}

impl Door {
    pub fn open() -> Result<Door, String> {
        use std::hash::{BuildHasher, RandomState};
        let failed = |error: std::io::Error| format!("cannot start the debugger: {error}");
        let listener = TcpListener::bind(("127.0.0.1", 0)).map_err(failed)?;
        listener.set_nonblocking(true).map_err(failed)?;
        let port = listener.local_addr().map_err(failed)?.port();
        let token = (0..2).map(|n| format!("{:016x}", RandomState::new().hash_one(n))).collect();
        Ok(Door { listener, port, token })
    }

    pub fn wait(&self, mut given_up: impl FnMut() -> bool) -> Option<Link> {
        let deadline = Instant::now() + Duration::from_secs(60);
        while Instant::now() < deadline {
            match self.listener.accept() {
                Ok((stream, _)) => {
                    if let Some(link) = self.check(stream) {
                        return Some(link);
                    }
                }
                Err(_) if given_up() => return None,
                Err(_) => std::thread::sleep(Duration::from_millis(5)),
            }
        }
        None
    }

    fn check(&self, stream: TcpStream) -> Option<Link> {
        stream.set_nonblocking(false).ok()?;
        stream.set_nodelay(true).ok()?;
        stream.set_read_timeout(Some(Duration::from_secs(2))).ok()?;
        let mut reader = BufReader::new(stream.try_clone().ok()?);
        let mut token = String::new();
        reader.read_line(&mut token).ok()?;
        if token.trim_end() != self.token {
            return None;
        }
        stream.set_read_timeout(None).ok()?;
        Some(Link { stream, reader: Some(reader), replies: None })
    }
}

pub struct Link {
    stream: TcpStream,
    reader: Option<BufReader<TcpStream>>,
    replies: Option<Receiver<Vec<Item>>>,
}

pub struct Stop {
    pub reason: String,
    pub text: String,
    pub depth: usize,
    pub frames: Vec<(String, usize)>,
}

#[derive(Clone)]
pub struct Item {
    pub name: String,
    pub text: String,
    pub kind: String,
    pub id: usize,
    pub count: usize,
}

impl Link {
    pub fn listen(&mut self, on_stop: impl Fn(Option<Stop>) + Send + 'static) {
        let Some(reader) = self.reader.take() else {
            return;
        };
        let (sender, replies): (Sender<Vec<Item>>, _) = channel();
        self.replies = Some(replies);
        std::thread::spawn(move || {
            for line in reader.lines().map_while(Result::ok) {
                match serde_json::from_str::<Value>(&line) {
                    Ok(Value::Array(items)) => drop(sender.send(items.iter().map(Item::read).collect())),
                    Ok(stop) => on_stop(Some(Stop::read(&stop))),
                    Err(_) => {}
                }
            }
            on_stop(None);
        });
    }

    pub fn tell(&self, command: &str) {
        let _ = (&self.stream).write_all(format!("{command}\n").as_bytes());
    }

    pub fn ask(&self, command: &str) -> Vec<Item> {
        self.tell(command);
        let reply = self.replies.as_ref().and_then(|replies| replies.recv_timeout(Duration::from_secs(20)).ok());
        reply.unwrap_or_default()
    }

    pub fn close(&self) {
        let _ = self.stream.shutdown(std::net::Shutdown::Both);
    }

    pub fn lookup(&self, frame: usize, limit: usize, expression: &str) -> Option<Item> {
        let path = parse_path(expression)?;
        let mut item = self.variable(frame, limit, &path[0])?;
        for part in &path[1..] {
            let name = match part.strip_prefix('[') {
                None => part.clone(),
                Some(index) if index.starts_with(|c: char| c.is_alphabetic() || c == '_') => {
                    self.lookup(frame, 500, index).map_or_else(|| index.to_string(), |found| found.text)
                }
                Some(index) => index.to_string(),
            };
            item = self.ask(&format!("find {limit} {} {name}", item.id)).pop()?;
        }
        Some(item)
    }

    fn variable(&self, frame: usize, limit: usize, name: &str) -> Option<Item> {
        let known = |command: &str| {
            let items = self.ask(&format!("{command} {limit} {frame}"));
            items.into_iter().find(|item| item.name == name)
        };
        known("locals").or_else(|| known("globals"))
    }
}

impl Stop {
    fn read(value: &Value) -> Stop {
        let text = |name: &str| value[name].as_str().unwrap_or_default().to_string();
        let frames = value["frames"].as_array().into_iter().flatten();
        Stop {
            reason: text("reason"),
            text: text("text"),
            depth: value["depth"].as_u64().unwrap_or(0) as usize,
            frames: frames
                .map(|frame| (frame[0].as_str().unwrap_or_default().to_string(), frame[1].as_u64().unwrap_or(0) as usize))
                .collect(),
        }
    }
}

impl Item {
    fn read(value: &Value) -> Item {
        let text = |name: &str| value[name].as_str().unwrap_or_default().to_string();
        let number = |name: &str| value[name].as_u64().unwrap_or(0) as usize;
        Item { name: text("name"), text: text("text"), kind: text("type"), id: number("id"), count: number("count") }
    }
}

fn parse_path(expression: &str) -> Option<Vec<String>> {
    let expression = expression.trim();
    let word = |text: &str| text.find(|c: char| !c.is_alphanumeric() && c != '_').unwrap_or(text.len());
    let end = word(expression);
    if end == 0 || expression.starts_with(|c: char| c.is_ascii_digit()) {
        return None;
    }
    let mut path = vec![expression[..end].to_string()];
    let mut rest = &expression[end..];
    while !rest.is_empty() {
        if let Some(after) = rest.strip_prefix('.') {
            let end = word(after);
            if end == 0 {
                return None;
            }
            path.push(after[..end].to_string());
            rest = &after[end..];
        } else {
            let inside = rest.strip_prefix('[')?;
            let end = closing_bracket(inside)?;
            let index = inside[..end].trim();
            if index.is_empty() || index.contains(['\n', '\r']) {
                return None;
            }
            path.push(match index.strip_prefix('\'').and_then(|index| index.strip_suffix('\'')) {
                Some(text) => format!("[\"{}\"", text.replace('"', "\\\"")),
                None => format!("[{index}"),
            });
            rest = &inside[end + 1..];
        }
    }
    Some(path)
}

fn closing_bracket(text: &str) -> Option<usize> {
    let mut open = 0;
    let mut quote = None;
    let mut escaped = false;
    for (at, c) in text.char_indices() {
        match (quote, c) {
            _ if escaped => escaped = false,
            (Some(_), '\\') => escaped = true,
            (Some(mark), _) if mark == c => quote = None,
            (Some(_), _) => {}
            (None, '"' | '\'') => quote = Some(c),
            (None, '[') => open += 1,
            (None, ']') if open == 0 => return Some(at),
            (None, ']') => open -= 1,
            _ => {}
        }
    }
    None
}

#[cfg(test)]
mod tests {
    use super::parse_path;

    #[test]
    fn variable_paths() {
        let path = |text| parse_path(text).map(|path| path.join("|"));
        assert_eq!(path("x").as_deref(), Some("x"));
        assert_eq!(path(" user.name ").as_deref(), Some("user|name"));
        assert_eq!(path("a[0][-1].b").as_deref(), Some("a|[0|[-1|b"));
        assert_eq!(path("m[\"a]b\"].c").as_deref(), Some("m|[\"a]b\"|c"));
        assert_eq!(path("m['1']").as_deref(), Some("m|[\"1\""));
        assert_eq!(path("m[[1, 2]]").as_deref(), Some("m|[[1, 2]"));
        assert_eq!(path("m[items[0]]").as_deref(), Some("m|[items[0]"));
        for bad in ["", "1", "a.", "a[", "a[]", "a b", "a + 1", "f()"] {
            assert_eq!(path(bad), None, "{bad}");
        }
    }
}
