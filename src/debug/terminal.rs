use std::io::{IsTerminal, Read};
use std::path::{Path, PathBuf};
use std::process::Command;
use std::sync::mpsc::{Receiver, channel};

use super::{Door, Item, Link, Program, Stop, shown_path};

const HELP: &str = "\
  n, next           run this line and stop at the next one
  s, step           like next, but go into the functions it calls
  o, out            run until the current function returns
  c, continue       run until the next breakpoint
  b LINE            stop at a line; b FILE:LINE for another file, b alone lists them
  d LINE            remove a breakpoint; d alone removes all of them
  v, vars           the local variables
  g, globals        the variables at the top of the file
  p NAME            print a variable, such as p user.name or p items[0]
  w, where          how the program got here
  u, up / down      look at the function that called this one, and back
  l, list           the code around this line
  q, quit           stop the program
Enter repeats the last n, s or o.";

struct Session<'a> {
    program: &'a Program,
    link: Link,
    entry: PathBuf,
    breaks: Vec<(PathBuf, usize)>,
    stop: Stop,
    frame: usize,
    last: &'static str,
    color: bool,
}

enum Next {
    Stay,
    Run(&'static str),
    Quit,
}

pub fn run(args: &[String]) -> i32 {
    let mut wanted = Vec::new();
    let mut rest = args;
    while let [flag, place, others @ ..] = rest {
        if flag != "-b" && flag != "--break" {
            break;
        }
        wanted.push(place.clone());
        rest = others;
    }
    let Some((file, args)) = rest.split_first().filter(|(file, _)| !file.starts_with('-')) else {
        eprintln!("Usage: xe debug [-b LINE]... <file.xe> [arguments...]");
        return 1;
    };
    let (entry, name) = crate::program_or_exit(Some(file));
    let rustc = crate::ensure_rustc_available();
    let program = match Program::build(&rustc, &entry) {
        Ok(program) => program,
        Err(message) => {
            eprintln!("{message}");
            return 1;
        }
    };
    let mut breaks = Vec::new();
    for place in &wanted {
        match find_place(&program, &entry, place) {
            Ok(place) => breaks.push(place),
            Err(message) => {
                eprintln!("Error: {message}");
                return 1;
            }
        }
    }
    let door = match Door::open() {
        Ok(door) => door,
        Err(message) => {
            eprintln!("Error: {message}");
            return 1;
        }
    };
    let mut command = Command::new(program.binary.path());
    crate::name_program(&mut command, program.binary.path(), &name);
    command.args(args).env("XE_DEBUG_PORT", door.port.to_string()).env("XE_DEBUG_TOKEN", &door.token);
    let mut child = match command.spawn() {
        Ok(child) => child,
        Err(error) => {
            eprintln!("Failed to run program: {error}");
            return 1;
        }
    };
    let link = door.wait(|| !matches!(child.try_wait(), Ok(None)));
    let Some(mut link) = link else {
        let _ = child.kill();
        eprintln!("Error: the program did not start");
        return 1;
    };
    let (sender, stops) = channel();
    link.listen(move |stop| drop(sender.send(stop)));
    link.tell(&format!("breaks {}", program.ids(breaks.iter())));
    link.tell(if breaks.is_empty() { "step" } else { "go" });
    eprintln!("Debugging {file}. Type h for help.");
    let mut session = Session {
        program: &program,
        link,
        entry,
        breaks,
        stop: Stop { reason: String::new(), text: String::new(), depth: 0, frames: Vec::new() },
        frame: 0,
        last: "next",
        color: std::io::stderr().is_terminal(),
    };
    if session.talk(&stops) {
        let _ = child.kill();
        let _ = child.wait();
        return 0;
    }
    match child.wait() {
        Ok(status) => {
            let code = status.code().unwrap_or(1);
            if code == 0 {
                eprintln!("The program has finished.");
            } else {
                eprintln!("The program has stopped with exit code {code}.");
            }
            code
        }
        Err(_) => 1,
    }
}

fn find_place(program: &Program, current: &Path, text: &str) -> Result<(PathBuf, usize), String> {
    let (file, line) = match text.rsplit_once(':') {
        Some((file, line)) => (current.parent().unwrap_or(Path::new("")).join(file), line),
        None => (current.to_path_buf(), text),
    };
    let file = if file.exists() { file } else { PathBuf::from(text.rsplit_once(':').map_or(text, |(file, _)| file)) };
    let Ok(number) = line.trim().parse::<usize>() else {
        return Err(format!("'{text}' is not a line; use a number such as 12, or file.xe:12"));
    };
    match program.resolve(&file, number) {
        Some(line) => Ok((super::real_path(&file), line)),
        None => Err(format!("there is no code to stop at on line {number} of {} or after it", short_path(&super::real_path(&file)))),
    }
}

impl Session<'_> {
    fn talk(&mut self, stops: &Receiver<Option<Stop>>) -> bool {
        let mut started = !self.breaks.is_empty();
        while let Ok(Some(stop)) = stops.recv() {
            if !started && self.program.before(&self.entry, &stop) {
                self.link.tell("step");
                continue;
            }
            started = true;
            self.stop = stop;
            self.frame = 0;
            if self.stop.reason == "error" {
                eprintln!("\nError: {}", self.stop.text);
            }
            self.show(1);
            loop {
                eprint!("{}", if self.color { "\x1b[2m(debug)\x1b[0m " } else { "(debug) " });
                let Some(line) = read_line() else {
                    eprintln!();
                    return true;
                };
                match self.command(line.trim()) {
                    Next::Stay => {}
                    Next::Quit => return true,
                    Next::Run(command) => {
                        self.link.tell(command);
                        break;
                    }
                }
            }
        }
        false
    }

    fn place(&self, frame: usize) -> Option<&(PathBuf, usize)> {
        self.program.place(self.stop.frames.get(frame)?.1)
    }

    fn show(&self, around: usize) {
        let Some((file, line)) = self.place(self.frame) else {
            return;
        };
        let name = &self.stop.frames[self.frame].0;
        eprintln!("{}:{line} in {name}", short_path(file));
        let source = std::fs::read_to_string(file).unwrap_or_default();
        for (index, text) in source.lines().enumerate() {
            let number = index + 1;
            if number + around < *line || number > line + around {
                continue;
            }
            match (number == *line, self.color) {
                (true, true) => eprintln!("\x1b[1;33m> {number:>4}  {text}\x1b[0m"),
                (true, false) => eprintln!("> {number:>4}  {text}"),
                _ => eprintln!("  {number:>4}  {text}"),
            }
        }
    }

    fn command(&mut self, line: &str) -> Next {
        let (word, rest) = line.split_once(char::is_whitespace).map_or((line, ""), |(word, rest)| (word, rest.trim()));
        let run = match word {
            "" => Some(self.last),
            "n" | "next" => Some("next"),
            "s" | "step" => Some("step"),
            "o" | "out" => Some("out"),
            "c" | "continue" => return Next::Run("go"),
            "q" | "quit" | "exit" => return Next::Quit,
            _ => None,
        };
        if let Some(command) = run {
            self.last = command;
            return Next::Run(command);
        }
        match word {
            "h" | "help" | "?" => eprintln!("{HELP}"),
            "l" | "list" => self.show(5),
            "w" | "where" => self.show_frames(),
            "u" | "up" if self.frame + 1 < self.stop.frames.len() => {
                self.frame += 1;
                self.show(1);
            }
            "u" | "up" => eprintln!("This is the start of the program."),
            "down" if self.frame > 0 => {
                self.frame -= 1;
                self.show(1);
            }
            "down" => eprintln!("This is where the program stopped."),
            "b" | "break" => self.add_break(rest),
            "d" | "delete" => self.remove_break(rest),
            "v" | "vars" => {
                let mut items = self.link.ask(&format!("locals 200 {}", self.frame));
                if self.frame + 1 == self.stop.frames.len() {
                    items.splice(0..0, self.link.ask(&format!("globals 200 {}", self.frame)));
                }
                print_items(&items, "no variables here yet");
            }
            "g" | "globals" => {
                print_items(&self.link.ask(&format!("globals 200 {}", self.frame)), "no variables at the top of the file");
            }
            "p" | "print" if rest.is_empty() => eprintln!("Give the name of a variable, such as p total"),
            "p" | "print" => self.print(rest),
            _ if self.link.lookup(self.frame, 10, line).is_some() => self.print(line),
            _ => eprintln!("Unknown command '{word}'. Type h for help."),
        }
        Next::Stay
    }

    fn print(&self, expression: &str) {
        match self.link.lookup(self.frame, 10_000, expression) {
            Some(item) => eprintln!("{}", item.text),
            None => eprintln!("There is no variable '{expression}' here. p takes a name, a field or an item, not a calculation."),
        }
    }

    fn show_frames(&self) {
        for (index, (name, place)) in self.stop.frames.iter().enumerate() {
            let mark = if index == self.frame { '>' } else { ' ' };
            match self.program.place(*place) {
                Some((file, line)) => eprintln!("{mark} {name}  {}:{line}", short_path(file)),
                None => eprintln!("{mark} {name}"),
            }
        }
        if self.stop.depth > self.stop.frames.len() {
            eprintln!("  and {} more", self.stop.depth - self.stop.frames.len());
        }
    }

    fn add_break(&mut self, text: &str) {
        if text.is_empty() {
            for (file, line) in &self.breaks {
                eprintln!("  {}:{line}", short_path(file));
            }
            if self.breaks.is_empty() {
                eprintln!("No breakpoints. b 12 stops at line 12.");
            }
            return;
        }
        let current = self.place(self.frame).map_or(self.entry.clone(), |(file, _)| file.clone());
        match find_place(self.program, &current, text) {
            Ok(place) => {
                eprintln!("Will stop at {}:{}", short_path(&place.0), place.1);
                if !self.breaks.contains(&place) {
                    self.breaks.push(place);
                }
                self.send_breaks();
            }
            Err(message) => eprintln!("Cannot do that: {message}"),
        }
    }

    fn remove_break(&mut self, text: &str) {
        let before = self.breaks.len();
        if text.is_empty() {
            self.breaks.clear();
        } else {
            let current = self.place(self.frame).map_or(self.entry.clone(), |(file, _)| file.clone());
            if let Ok(place) = find_place(self.program, &current, text) {
                self.breaks.retain(|known| *known != place);
            }
        }
        match before - self.breaks.len() {
            0 => eprintln!("There is no breakpoint there."),
            1 => eprintln!("Removed 1 breakpoint."),
            count => eprintln!("Removed {count} breakpoints."),
        }
        self.send_breaks();
    }

    fn send_breaks(&self) {
        self.link.tell(&format!("breaks {}", self.program.ids(self.breaks.iter())));
    }
}

fn print_items(items: &[Item], none: &str) {
    for item in items {
        eprintln!("  {} = {}", item.name, item.text);
    }
    if items.is_empty() {
        eprintln!("  {none}");
    }
}

fn short_path(path: &Path) -> String {
    let here = std::env::current_dir().ok().and_then(|here| std::fs::canonicalize(here).ok());
    match here.and_then(|here| path.strip_prefix(here).ok().map(Path::to_path_buf)) {
        Some(path) => path.display().to_string(),
        None => shown_path(path),
    }
}

#[cfg(unix)]
fn standard_input() -> impl Read {
    use std::os::fd::FromRawFd;
    Unowned(std::mem::ManuallyDrop::new(unsafe { std::fs::File::from_raw_fd(0) }))
}

#[cfg(unix)]
struct Unowned(std::mem::ManuallyDrop<std::fs::File>);

#[cfg(unix)]
impl Read for Unowned {
    fn read(&mut self, buffer: &mut [u8]) -> std::io::Result<usize> {
        self.0.read(buffer)
    }
}

#[cfg(not(unix))]
fn standard_input() -> impl Read {
    std::io::stdin()
}

fn read_line() -> Option<String> {
    let mut input = standard_input();
    let mut line = Vec::new();
    let mut byte = [0];
    loop {
        match input.read(&mut byte) {
            Ok(1) if byte[0] == b'\n' => break,
            Ok(1) => line.push(byte[0]),
            Err(error) if error.kind() == std::io::ErrorKind::Interrupted => {}
            _ if line.is_empty() => return None,
            _ => break,
        }
    }
    Some(String::from_utf8_lossy(&line).into_owned())
}
