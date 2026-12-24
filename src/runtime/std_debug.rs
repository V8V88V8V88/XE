struct XeDebugFrame {
    name: &'static str,
    caller: usize,
    scopes: Vec<XeDebugScope>,
}

type XeDebugVariables = Vec<(&'static str, Option<XeValue>)>;
type XeDebugScope = Rc<dyn Fn() -> XeDebugVariables>;

struct XeDebugLink {
    output: std::net::TcpStream,
    commands: std::sync::mpsc::Receiver<String>,
}

static XE_DEBUG_WANTED: std::sync::atomic::AtomicUsize = std::sync::atomic::AtomicUsize::new(0);
static XE_DEBUG_PAUSED: std::sync::atomic::AtomicBool = std::sync::atomic::AtomicBool::new(false);

thread_local! {
    static XE_DEBUG_PLACE: std::cell::Cell<usize> = const { std::cell::Cell::new(0) };
    static XE_DEBUG_FRAMES: RefCell<Vec<XeDebugFrame>> = const { RefCell::new(Vec::new()) };
    static XE_DEBUG_LINK: RefCell<Option<Rc<XeDebugLink>>> = const { RefCell::new(None) };
    static XE_DEBUG_TRIES: std::cell::Cell<usize> = const { std::cell::Cell::new(0) };
}

struct XeDebugFrameGuard;

fn xe_debug_enter(name: &'static str) -> XeDebugFrameGuard {
    XE_DEBUG_FRAMES.with(|frames| {
        frames.borrow_mut().push(XeDebugFrame {
            name,
            caller: XE_DEBUG_PLACE.get(),
            scopes: Vec::new(),
        });
    });
    XeDebugFrameGuard
}

impl Drop for XeDebugFrameGuard {
    fn drop(&mut self) {
        let frame = XE_DEBUG_FRAMES.with(|frames| frames.borrow_mut().pop());
        if let Some(frame) = &frame {
            XE_DEBUG_PLACE.set(frame.caller);
        }
        drop(frame);
    }
}

struct XeDebugScopeGuard;

fn xe_debug_scope(read: XeDebugScope) -> XeDebugScopeGuard {
    XE_DEBUG_FRAMES.with(|frames| {
        if let Some(frame) = frames.borrow_mut().last_mut() {
            frame.scopes.push(read);
        }
    });
    XeDebugScopeGuard
}

impl Drop for XeDebugScopeGuard {
    fn drop(&mut self) {
        let scope = XE_DEBUG_FRAMES.with(|frames| frames.borrow_mut().last_mut().and_then(|frame| frame.scopes.pop()));
        drop(scope);
    }
}

struct XeDebugTryGuard;

fn xe_debug_try() -> XeDebugTryGuard {
    XE_DEBUG_TRIES.set(XE_DEBUG_TRIES.get() + 1);
    XeDebugTryGuard
}

impl Drop for XeDebugTryGuard {
    fn drop(&mut self) {
        XE_DEBUG_TRIES.set(XE_DEBUG_TRIES.get() - 1);
    }
}

fn xe_debug_peek<T>(cell: &RefCell<T>) -> &T {
    unsafe { &*cell.as_ptr() }
}

fn xe_debug_read<T: Clone>(cell: &XeCell<T>, convert: fn(T) -> XeValue) -> Option<XeValue> {
    xe_debug_peek(cell).clone().map(convert)
}

#[inline(always)]
fn xe_debug(id: usize) {
    XE_DEBUG_PLACE.set(id);
    if XE_DEBUG_BREAKS[id].load(std::sync::atomic::Ordering::Relaxed) {
        xe_debug_stop("breakpoint", "");
    } else {
        xe_debug_step();
    }
}

#[inline(always)]
fn xe_debug_lambda(id: usize) {
    XE_DEBUG_PLACE.set(id);
    xe_debug_step();
}

#[inline(always)]
fn xe_debug_step() {
    if XE_DEBUG_WANTED.load(std::sync::atomic::Ordering::Relaxed) != 0 {
        xe_debug_step_here();
    }
}

fn xe_debug_step_here() {
    let depth = XE_DEBUG_FRAMES.with(|frames| frames.borrow().len());
    if depth <= XE_DEBUG_WANTED.load(std::sync::atomic::Ordering::Relaxed) {
        let paused = XE_DEBUG_PAUSED.swap(false, std::sync::atomic::Ordering::Relaxed);
        xe_debug_stop(if paused { "pause" } else { "step" }, "");
    }
}

fn xe_debug_failed(payload: &dyn std::any::Any) {
    let Some(error) = payload.downcast_ref::<XeRuntimeError>() else {
        return;
    };
    if XE_DEBUG_TRIES.get() == 0 {
        let depth = XE_DEBUG_FRAMES.with(|frames| frames.try_borrow().map_or(0, |frames| frames.len()));
        if depth > 0 {
            xe_debug_stop("error", &error.message);
        }
    }
}

fn xe_debug_begin() {
    let (Ok(port), Ok(token)) = (std::env::var("XE_DEBUG_PORT"), std::env::var("XE_DEBUG_TOKEN")) else {
        return;
    };
    let Ok(output) = std::net::TcpStream::connect(("127.0.0.1", port.parse::<u16>().unwrap_or(0))) else {
        eprintln!("Error: the debugger is not running any more");
        std::process::exit(1);
    };
    let _ = output.set_nodelay(true);
    let input = output.try_clone();
    let (sender, commands) = std::sync::mpsc::channel();
    std::thread::spawn(move || {
        if let Ok(input) = input {
            for line in io::BufReader::new(input).lines().map_while(Result::ok) {
                if let Some(ids) = line.strip_prefix("breaks ") {
                    let ids: Vec<usize> = ids.split(',').filter_map(|id| id.parse().ok()).collect();
                    for (id, wanted) in XE_DEBUG_BREAKS.iter().enumerate() {
                        wanted.store(ids.contains(&id), std::sync::atomic::Ordering::Relaxed);
                    }
                } else if line == "pause" {
                    XE_DEBUG_PAUSED.store(true, std::sync::atomic::Ordering::SeqCst);
                    XE_DEBUG_WANTED.store(usize::MAX, std::sync::atomic::Ordering::SeqCst);
                } else if sender.send(line).is_err() {
                    break;
                }
            }
        }
        std::process::exit(1);
    });
    let link = Rc::new(XeDebugLink { output, commands });
    xe_debug_send(&link, &token);
    if link.commands.recv().is_ok_and(|command| command == "step") {
        XE_DEBUG_WANTED.store(usize::MAX, std::sync::atomic::Ordering::Relaxed);
    }
    XE_DEBUG_LINK.with(|known| *known.borrow_mut() = Some(link));
    std::panic::set_hook(Box::new(|failure| xe_debug_failed(failure.payload())));
}

fn xe_debug_send(link: &XeDebugLink, line: &str) {
    if (&link.output).write_all(format!("{line}\n").as_bytes()).is_err() {
        std::process::exit(1);
    }
}

fn xe_debug_quote(text: &str) -> String {
    let mut out = String::from("\"");
    for c in text.chars() {
        match c {
            '"' => out.push_str("\\\""),
            '\\' => out.push_str("\\\\"),
            c if c < ' ' => out.push_str(&format!("\\u{:04x}", c as u32)),
            c => out.push(c),
        }
    }
    out.push('"');
    out
}

fn xe_debug_text(value: &XeValue, limit: usize) -> String {
    let mut out = String::new();
    xe_debug_write(value, limit, 0, &mut out);
    out
}

fn xe_debug_write(value: &XeValue, limit: usize, depth: usize, out: &mut String) {
    if depth > 8 {
        out.push('…');
        return;
    }
    let mut list = |open: &str, close: &str, count: usize, item: &mut dyn FnMut(usize, &mut String)| {
        out.push_str(open);
        for index in 0..count {
            if index > 0 {
                out.push_str(", ");
            }
            if out.len() >= limit {
                out.push_str(&format!("… {} more", count - index));
                break;
            }
            item(index, out);
        }
        out.push_str(close);
    };
    match value {
        XeValue::Text(text) => {
            let text = text.as_str();
            match text.char_indices().nth(limit) {
                Some((end, _)) => out.push_str(&format!("{:?}…", &text[..end])),
                None => out.push_str(&format!("{text:?}")),
            }
        }
        XeValue::List(items) => {
            let items = xe_debug_peek(items);
            list("[", "]", items.len(), &mut |index, out| xe_debug_write(&items.value(index), limit, depth + 1, out));
        }
        XeValue::Map(map) => {
            let mut entries = xe_debug_peek(map).iter();
            list("{", "}", xe_debug_peek(map).len(), &mut |_, out| {
                if let Some((key, value)) = entries.next() {
                    xe_debug_write(&key.to_value(), limit, depth + 1, out);
                    out.push_str(": ");
                    xe_debug_write(value, limit, depth + 1, out);
                }
            });
        }
        XeValue::Set(set) => {
            let mut entries = xe_debug_peek(set).iter();
            list("{", "}", xe_debug_peek(set).len(), &mut |_, out| {
                if let Some((key, _)) = entries.next() {
                    xe_debug_write(&key.to_value(), limit, depth + 1, out);
                }
            });
        }
        XeValue::Struct(object) => {
            let object = xe_debug_peek(object);
            let (open, close) = match (object.shape.is_enum, object.values.is_empty()) {
                (true, true) => ("", ""),
                (true, false) => ("(", ")"),
                (false, _) => (" { ", " }"),
            };
            list(&format!("{}{open}", object.shape.name), close, object.values.len(), &mut |index, out| {
                out.push_str(&format!("{}: ", object.shape.fields.get(index).unwrap_or(&"")));
                xe_debug_write(&object.values[index], limit, depth + 1, out);
            });
        }
        XeValue::Function(function) => out.push_str(&format!("<function {}>", function.name)),
        value => out.push_str(&value.to_string()),
    }
}

fn xe_debug_children(value: &XeValue, start: usize, count: usize) -> Vec<(String, XeValue)> {
    match value {
        XeValue::List(items) => {
            let items = xe_debug_peek(items);
            (start..items.len().min(start.saturating_add(count)))
                .map(|index| (index.to_string(), items.value(index)))
                .collect()
        }
        XeValue::Map(map) => xe_debug_peek(map)
            .iter()
            .skip(start)
            .take(count)
            .map(|(key, value)| (xe_debug_text(&key.to_value(), 200), value.clone()))
            .collect(),
        XeValue::Set(set) => xe_debug_peek(set)
            .iter()
            .enumerate()
            .skip(start)
            .take(count)
            .map(|(index, (key, _))| (index.to_string(), key.to_value()))
            .collect(),
        XeValue::Struct(object) => {
            let object = xe_debug_peek(object);
            let names = object.shape.fields.iter().map(|name| name.to_string());
            names.zip(object.values.iter().cloned()).skip(start).take(count).collect()
        }
        _ => Vec::new(),
    }
}

fn xe_debug_count(value: &XeValue) -> usize {
    match value {
        XeValue::List(items) => xe_debug_peek(items).len(),
        XeValue::Map(map) => xe_debug_peek(map).len(),
        XeValue::Set(set) => xe_debug_peek(set).len(),
        XeValue::Struct(object) => xe_debug_peek(object).values.len(),
        _ => 0,
    }
}

fn xe_debug_type(value: &XeValue) -> String {
    match value {
        XeValue::Struct(object) => xe_debug_peek(object).shape.name.to_string(),
        value => value.type_name().to_string(),
    }
}

fn xe_debug_find(value: &XeValue, name: &str) -> Option<XeValue> {
    match value {
        XeValue::List(items) => {
            let items = xe_debug_peek(items);
            let index = name.parse::<i64>().ok()?;
            let index = if index < 0 { index + items.len() as i64 } else { index };
            (index >= 0 && (index as usize) < items.len()).then(|| items.value(index as usize))
        }
        XeValue::Map(map) => {
            let literal = ["true", "false", "none"].contains(&name);
            let word = !literal && name.starts_with(|c: char| c.is_alphabetic() || c == '_');
            let wanted = |key: &XeValue| match key {
                XeValue::Text(text) => word && text.as_str() == name || format!("{:?}", text.as_str()) == name,
                key => xe_debug_text(key, 200) == name,
            };
            xe_debug_peek(map).iter().find(|(key, _)| wanted(&key.to_value())).map(|(_, value)| value.clone())
        }
        value => xe_debug_children(value, 0, usize::MAX).into_iter().find(|(known, _)| known == name).map(|(_, v)| v),
    }
}

fn xe_debug_stop(reason: &str, text: &str) {
    let Some(link) = XE_DEBUG_LINK.with(|link| link.borrow().clone()) else {
        return;
    };
    XE_DEBUG_WANTED.store(0, std::sync::atomic::Ordering::Relaxed);
    let _ = io::stdout().flush();
    let frames: Vec<(&'static str, usize, Vec<XeDebugScope>)> = XE_DEBUG_FRAMES.with(|frames| {
        let mut place = XE_DEBUG_PLACE.get();
        let mut shown = Vec::new();
        for frame in frames.borrow().iter().rev() {
            shown.push((frame.name, place, frame.scopes.clone()));
            place = frame.caller;
        }
        shown
    });
    let depth = frames.len();
    let shown: Vec<String> =
        frames.iter().take(200).map(|(name, place, _)| format!("[{},{place}]", xe_debug_quote(name))).collect();
    xe_debug_send(&link, &format!(
        "{{\"reason\":{},\"text\":{},\"depth\":{depth},\"frames\":[{}]}}",
        xe_debug_quote(reason),
        xe_debug_quote(text),
        shown.join(",")
    ));
    let mut handles: Vec<XeValue> = Vec::new();
    loop {
        let Ok(command) = link.commands.recv() else {
            std::process::exit(1);
        };
        let mut words = command.splitn(5, ' ');
        let name = words.next().unwrap_or("");
        let mut number = || words.next().and_then(|word| word.parse::<usize>().ok()).unwrap_or(0);
        let wanted = match name {
            "go" => 0,
            "step" => usize::MAX,
            "next" => depth,
            "out" => depth - 1,
            _ => {
                let limit = number();
                let target = number();
                let variables: Vec<(String, XeValue)> = match name {
                    "locals" => {
                        let mut known: Vec<(String, XeValue)> = Vec::new();
                        for (name, value) in frames.get(target).into_iter().flat_map(|frame| &frame.2).flat_map(|read| read()) {
                            known.retain(|(other, _)| other != name);
                            known.extend(value.map(|value| (name.to_string(), value)));
                        }
                        known
                    }
                    "globals" => {
                        let file = frames.get(target).map_or("", |frame| XE_LOCATIONS[frame.1].0);
                        xe_debug_globals()
                            .into_iter()
                            .filter(|(place, _, _)| *place == file)
                            .filter_map(|(_, name, value)| value.map(|value| (name.to_string(), value)))
                            .collect()
                    }
                    "children" => {
                        let (start, count) = (number(), number());
                        handles.get(target).map_or_else(Vec::new, |value| xe_debug_children(value, start, count))
                    }
                    "find" => {
                        let name = command.splitn(4, ' ').nth(3).unwrap_or("");
                        let found = handles.get(target).and_then(|value| xe_debug_find(value, name));
                        found.map(|value| (name.to_string(), value)).into_iter().collect()
                    }
                    _ => Vec::new(),
                };
                let mut items = Vec::new();
                for (name, value) in variables {
                    items.push(format!(
                        "{{\"name\":{},\"text\":{},\"type\":{},\"id\":{},\"count\":{}}}",
                        xe_debug_quote(&name),
                        xe_debug_quote(&xe_debug_text(&value, limit)),
                        xe_debug_quote(&xe_debug_type(&value)),
                        handles.len(),
                        xe_debug_count(&value)
                    ));
                    handles.push(value);
                }
                xe_debug_send(&link, &format!("[{}]", items.join(",")));
                continue;
            }
        };
        XE_DEBUG_WANTED.store(wanted, std::sync::atomic::Ordering::SeqCst);
        if XE_DEBUG_PAUSED.load(std::sync::atomic::Ordering::SeqCst) {
            XE_DEBUG_WANTED.store(usize::MAX, std::sync::atomic::Ordering::SeqCst);
        }
        return;
    }
}
