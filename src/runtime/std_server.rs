const XE_SERVER_HEAD: usize = 64 * 1024;
const XE_SERVER_BODY: usize = 10 * 1024 * 1024;
const XE_SERVER_CONNECTIONS: usize = 256;
const XE_SERVER_PATIENCE: std::time::Duration = std::time::Duration::from_secs(30);

struct XeServerRequest {
    method: String,
    path: String,
    parts: Vec<String>,
    query: String,
    headers: Vec<(String, String)>,
    body: String,
    client: String,
    answer: std::sync::mpsc::Sender<XeServerResponse>,
}

struct XeServerHead {
    method: String,
    target: String,
    old: bool,
    headers: Vec<(String, String)>,
}

enum XeServerBody {
    Text(String),
    File(std::fs::File, u64),
}

struct XeServerResponse {
    status: u16,
    headers: Vec<(String, String)>,
    body: XeServerBody,
}

enum XeServerFault {
    Closed,
    Refused(u16),
}

type XeServerReader<'a> = io::BufReader<XeNetDeadline<'a>>;

fn xe_server_reason(status: u16) -> &'static str {
    match status {
        200 => "OK",
        201 => "Created",
        202 => "Accepted",
        204 => "No Content",
        206 => "Partial Content",
        301 => "Moved Permanently",
        302 => "Found",
        303 => "See Other",
        304 => "Not Modified",
        307 => "Temporary Redirect",
        308 => "Permanent Redirect",
        400 => "Bad Request",
        401 => "Unauthorized",
        403 => "Forbidden",
        404 => "Not Found",
        405 => "Method Not Allowed",
        408 => "Request Timeout",
        409 => "Conflict",
        410 => "Gone",
        413 => "Content Too Large",
        415 => "Unsupported Media Type",
        418 => "I'm a Teapot",
        422 => "Unprocessable Content",
        429 => "Too Many Requests",
        431 => "Request Header Fields Too Large",
        500 => "Internal Server Error",
        501 => "Not Implemented",
        502 => "Bad Gateway",
        503 => "Service Unavailable",
        504 => "Gateway Timeout",
        505 => "HTTP Version Not Supported",
        _ => "",
    }
}

fn xe_server_plain(status: u16) -> XeServerResponse {
    XeServerResponse {
        status,
        headers: vec![("Content-Type".to_string(), "text/plain; charset=utf-8".to_string())],
        body: XeServerBody::Text(format!("{status} {}\n", xe_server_reason(status))),
    }
}

fn xe_server_fault(error: io::Error) -> XeServerFault {
    match error.kind() {
        io::ErrorKind::WouldBlock | io::ErrorKind::TimedOut => XeServerFault::Refused(408),
        _ => XeServerFault::Closed,
    }
}

fn xe_server_line(reader: &mut XeServerReader, left: &mut usize) -> Result<String, XeServerFault> {
    let mut line = Vec::new();
    let limit = *left as u64;
    let read = io::Read::take(&mut *reader, limit).read_until(b'\n', &mut line).map_err(xe_server_fault)?;
    *left -= read;
    if line.pop() != Some(b'\n') {
        return Err(if *left == 0 { XeServerFault::Refused(431) } else { XeServerFault::Closed });
    }
    if line.last() == Some(&b'\r') {
        line.pop();
    }
    if line.iter().any(|&byte| byte == b'\r' || byte == 0) {
        return Err(XeServerFault::Refused(400));
    }
    Ok(String::from_utf8_lossy(&line).into_owned())
}

fn xe_server_token(text: &str) -> bool {
    !text.is_empty() && text.bytes().all(|b| b.is_ascii_alphanumeric() || b"!#$%&'*+-.^_`|~".contains(&b))
}

fn xe_server_head(reader: &mut XeServerReader) -> Result<XeServerHead, XeServerFault> {
    let mut left = XE_SERVER_HEAD;
    let mut line = xe_server_line(reader, &mut left)?;
    if line.is_empty() {
        line = xe_server_line(reader, &mut left)?;
    }
    let parts: Vec<&str> = line.split(' ').collect();
    let [method, target, version] = parts[..] else {
        return Err(XeServerFault::Refused(400));
    };
    let old = match version {
        "HTTP/1.1" => false,
        "HTTP/1.0" => true,
        _ if version.starts_with("HTTP/") => return Err(XeServerFault::Refused(505)),
        _ => return Err(XeServerFault::Refused(400)),
    };
    if !xe_server_token(method) {
        return Err(XeServerFault::Refused(400));
    }
    let mut head = XeServerHead {
        method: method.to_string(),
        target: target.to_string(),
        old,
        headers: Vec::new(),
    };
    loop {
        let line = xe_server_line(reader, &mut left)?;
        if line.is_empty() {
            break;
        }
        match line.split_once(':') {
            Some((name, value)) if xe_server_token(name) => {
                head.headers.push((name.to_ascii_lowercase(), value.trim_matches([' ', '\t']).to_string()));
            }
            _ => return Err(XeServerFault::Refused(400)),
        }
    }
    let hosts = head.all("host").count();
    if hosts > 1 || (hosts == 0 && !old) {
        return Err(XeServerFault::Refused(400));
    }
    Ok(head)
}

impl XeServerHead {
    fn all<'a>(&'a self, name: &'a str) -> impl Iterator<Item = &'a str> {
        self.headers.iter().filter(move |(key, _)| key == name).map(|(_, value)| value.as_str())
    }

    fn has(&self, name: &str, wanted: &str) -> bool {
        self.all(name).flat_map(|value| value.split(',')).any(|item| item.trim().eq_ignore_ascii_case(wanted))
    }

    fn body(&self, reader: &mut XeServerReader) -> Result<Vec<u8>, XeServerFault> {
        let lengths: Vec<&str> = self.all("content-length").collect();
        let encodings: Vec<&str> = self.all("transfer-encoding").collect();
        let length = match (&lengths[..], &encodings[..]) {
            ([], []) => return Ok(Vec::new()),
            ([length], []) if !length.is_empty() && length.bytes().all(|b| b.is_ascii_digit()) => {
                let length = length.parse::<usize>().unwrap_or(usize::MAX);
                if length > XE_SERVER_BODY {
                    return Err(XeServerFault::Refused(413));
                }
                Some(length)
            }
            ([], [encoding]) if encoding.eq_ignore_ascii_case("chunked") && !self.old => None,
            ([], _) if !self.old => return Err(XeServerFault::Refused(501)),
            _ => return Err(XeServerFault::Refused(400)),
        };
        if self.has("expect", "100-continue") && length != Some(0) {
            let mut stream = reader.get_ref().stream;
            io::Write::write_all(&mut stream, b"HTTP/1.1 100 Continue\r\n\r\n").map_err(xe_server_fault)?;
        }
        let mut body = Vec::new();
        match length {
            Some(length) => xe_server_bytes(reader, length, &mut body)?,
            None => loop {
                let mut left = 1024;
                let line = xe_server_line(reader, &mut left)?;
                let size = line.split(';').next().unwrap_or("").trim_end();
                if size.is_empty() || size.len() > 8 || !size.bytes().all(|b| b.is_ascii_hexdigit()) {
                    return Err(XeServerFault::Refused(400));
                }
                let size = usize::from_str_radix(size, 16).unwrap_or(usize::MAX);
                if size == 0 {
                    let mut left = XE_SERVER_HEAD;
                    while !xe_server_line(reader, &mut left)?.is_empty() {}
                    break;
                }
                if size > XE_SERVER_BODY - body.len() {
                    return Err(XeServerFault::Refused(413));
                }
                xe_server_bytes(reader, size, &mut body)?;
                let mut left = 2;
                if !matches!(xe_server_line(reader, &mut left), Ok(end) if end.is_empty()) {
                    return Err(XeServerFault::Refused(400));
                }
            },
        }
        Ok(body)
    }
}

fn xe_server_bytes(reader: &mut XeServerReader, size: usize, body: &mut Vec<u8>) -> Result<(), XeServerFault> {
    match io::Read::read_to_end(&mut io::Read::take(&mut *reader, size as u64), body) {
        Ok(read) if read == size => Ok(()),
        Ok(_) => Err(XeServerFault::Closed),
        Err(error) => Err(xe_server_fault(error)),
    }
}

fn xe_server_decode(text: &str, plus: bool) -> Option<String> {
    let mut out = Vec::with_capacity(text.len());
    let mut bytes = text.bytes();
    while let Some(byte) = bytes.next() {
        out.push(match byte {
            b'%' => {
                let high = (bytes.next()? as char).to_digit(16)?;
                let low = (bytes.next()? as char).to_digit(16)?;
                (high * 16 + low) as u8
            }
            b'+' if plus => b' ',
            byte => byte,
        });
    }
    String::from_utf8(out).ok().filter(|text| !text.contains('\0'))
}

fn xe_server_fields(text: &str) -> XeValue {
    let mut fields = Vec::new();
    for pair in text.split('&').filter(|pair| !pair.is_empty()) {
        let (name, value) = pair.split_once('=').unwrap_or((pair, ""));
        let decode = |part: &str| XeValue::from(xe_server_decode(part, true).unwrap_or_else(|| part.to_string()));
        fields.push((decode(name), decode(value)));
    }
    xe_make_map(fields)
}

fn xe_server_target(target: &str) -> Option<(String, Vec<String>, String)> {
    let target = match target.get(..7) {
        Some(scheme) if scheme.eq_ignore_ascii_case("http://") => {
            let rest = &target[7..];
            &rest[rest.find(['/', '?'])?..]
        }
        _ => target,
    };
    let (path, query) = target.split_once('?').unwrap_or((target, ""));
    let parts: Option<Vec<String>> =
        path.strip_prefix('/')?.split('/').map(|part| xe_server_decode(part, false)).collect();
    let parts = parts?;
    let drive = |part: &String| cfg!(windows) && part.as_bytes().get(1) == Some(&b':');
    if parts.iter().any(|part| part.contains(['/', '\\']) || drive(part)) {
        return None;
    }
    let path = format!("/{}", parts.join("/"));
    if parts.iter().any(|part| part == ".." || part == ".") {
        return None;
    }
    Some((path, parts, query.to_string()))
}

fn xe_server_write(stream: &std::net::TcpStream, head: bool, close: bool, response: XeServerResponse) -> io::Result<()> {
    let XeServerResponse { status, headers, body } = response;
    let bare = status == 204 || status == 304;
    let mut text = format!("HTTP/1.1 {status} {}\r\n", xe_server_reason(status));
    for (name, value) in &headers {
        text.push_str(&format!("{name}: {value}\r\n"));
    }
    let size = match &body {
        XeServerBody::Text(body) => body.len() as u64,
        XeServerBody::File(_, size) => *size,
    };
    if !bare {
        text.push_str(&format!("Content-Length: {size}\r\n"));
    }
    if close {
        text.push_str("Connection: close\r\n");
    }
    text.push_str("\r\n");
    let send = |bytes: &[u8]| {
        let mut writer = XeNetDeadline {
            stream,
            deadline: std::time::Instant::now() + XE_SERVER_PATIENCE,
        };
        io::Write::write_all(&mut writer, bytes)
    };
    match body {
        _ if head || bare => send(text.as_bytes()),
        XeServerBody::Text(body) => {
            text.push_str(&body);
            text.as_bytes().chunks(256 * 1024).try_for_each(send)
        }
        XeServerBody::File(file, size) => {
            send(text.as_bytes())?;
            let mut file = io::Read::take(file, size);
            let mut chunk = vec![0; 64 * 1024];
            let mut left = size;
            while left > 0 {
                let read = io::Read::read(&mut file, &mut chunk)?;
                if read == 0 {
                    return Err(io::Error::from(io::ErrorKind::UnexpectedEof));
                }
                send(&chunk[..read])?;
                left -= read as u64;
            }
            Ok(())
        }
    }
}

fn xe_server_refuse(stream: &std::net::TcpStream, status: u16) {
    if xe_server_write(stream, false, true, xe_server_plain(status)).is_err() {
        return;
    }
    let _ = stream.shutdown(std::net::Shutdown::Write);
    let mut rest = XeNetDeadline {
        stream,
        deadline: std::time::Instant::now() + std::time::Duration::from_secs(1),
    };
    let mut chunk = [0; 16 * 1024];
    while matches!(io::Read::read(&mut rest, &mut chunk), Ok(read) if read > 0) {}
}

fn xe_server_talk(stream: &std::net::TcpStream, jobs: &std::sync::mpsc::Sender<XeServerRequest>) {
    let client = stream.peer_addr().map_or_else(|_| String::new(), |address| address.ip().to_string());
    let _ = stream.set_nodelay(true);
    let (answer, answers) = std::sync::mpsc::channel();
    let mut reader = io::BufReader::new(XeNetDeadline {
        stream,
        deadline: std::time::Instant::now(),
    });
    loop {
        reader.get_mut().deadline = std::time::Instant::now() + XE_SERVER_PATIENCE;
        if !matches!(reader.fill_buf(), Ok(waiting) if !waiting.is_empty()) {
            return;
        }
        reader.get_mut().deadline = std::time::Instant::now() + XE_SERVER_PATIENCE;
        let request = xe_server_head(&mut reader).and_then(|head| {
            let body = head.body(&mut reader)?;
            match xe_server_target(&head.target) {
                Some(target) => Ok((head, body, target)),
                None => Err(XeServerFault::Refused(400)),
            }
        });
        let (head, body, (path, parts, query)) = match request {
            Ok(request) => request,
            Err(XeServerFault::Closed) => return,
            Err(XeServerFault::Refused(status)) => return xe_server_refuse(stream, status),
        };
        let close = head.old || head.has("connection", "close");
        let only_head = head.method == "HEAD";
        let sent = jobs.send(XeServerRequest {
            method: head.method,
            path,
            parts,
            query,
            headers: head.headers,
            body: String::from_utf8(body).unwrap_or_else(|e| String::from_utf8_lossy(e.as_bytes()).into_owned()),
            client: client.clone(),
            answer: answer.clone(),
        });
        let Ok(response) = sent.map_err(|_| ()).and_then(|_| answers.recv().map_err(|_| ())) else {
            return;
        };
        if xe_server_write(stream, only_head, close, response).is_err() || close {
            return;
        }
    }
}

fn xe_server_accept(listener: &std::net::TcpListener, jobs: &std::sync::mpsc::Sender<XeServerRequest>) {
    let open = std::sync::Arc::new(());
    loop {
        let Ok((stream, _)) = listener.accept() else {
            std::thread::sleep(std::time::Duration::from_millis(50));
            continue;
        };
        if std::sync::Arc::strong_count(&open) > XE_SERVER_CONNECTIONS {
            let _ = xe_server_write(&stream, false, true, xe_server_plain(503));
            let _ = stream.shutdown(std::net::Shutdown::Write);
            let _ = stream.set_nonblocking(true);
            let _ = io::Read::read(&mut &stream, &mut [0; 16 * 1024]);
            continue;
        }
        let (open, jobs) = (open.clone(), jobs.clone());
        let _ = std::thread::Builder::new().stack_size(512 * 1024).spawn(move || {
            xe_server_talk(&stream, &jobs);
            drop(open);
        });
    }
}

#[derive(PartialEq)]
enum XeServerPart {
    Exact(String),
    Name(String),
    Rest(String),
}

struct XeServerRoute {
    method: Option<String>,
    parts: Vec<XeServerPart>,
    handler: XeValue,
}

impl XeServerRoute {
    fn new(key: &XeKey, handler: &XeValue) -> XeServerRoute {
        let key = key.to_value();
        let invalid = || -> ! {
            xe_raise("ValueError", &format!(
                "{} is not a route; write it like \"GET /users/{{id}}\"",
                XeItem(&key)
            ))
        };
        let XeValue::Text(text) = &key else { invalid() };
        let (method, path) = match text.as_str().split_once(' ') {
            Some((method, path)) if !method.is_empty() && method.bytes().all(|b| b.is_ascii_uppercase()) => {
                (Some(method.to_string()), path)
            }
            Some(_) => invalid(),
            None => (None, text.as_str()),
        };
        let Some(path) = path.strip_prefix('/') else { invalid() };
        let mut parts = Vec::new();
        let count = path.split('/').count();
        for (index, part) in path.split('/').enumerate() {
            let part = match part.strip_prefix('{').and_then(|part| part.strip_suffix('}')) {
                Some(name) => match name.strip_suffix("...") {
                    Some(name) if index + 1 == count => XeServerPart::Rest(name.to_string()),
                    Some(_) => invalid(),
                    None => XeServerPart::Name(name.to_string()),
                },
                None => XeServerPart::Exact(part.to_string()),
            };
            let bad = match &part {
                XeServerPart::Exact(text) => text.contains(['{', '}', '?', ' ']),
                XeServerPart::Name(name) | XeServerPart::Rest(name) => {
                    let used = |part: &XeServerPart| matches!(part, XeServerPart::Name(known) if known == name);
                    name.is_empty() || name.contains(['{', '}', '.', ' ']) || parts.iter().any(used)
                }
            };
            if bad {
                invalid();
            }
            parts.push(part);
        }
        if !matches!(handler, XeValue::Function(_)) {
            xe_raise("TypeError", &format!(
                "the route {} needs a function, got {}",
                XeItem(&key),
                handler.type_name()
            ));
        }
        XeServerRoute {
            method,
            parts,
            handler: handler.clone(),
        }
    }

    fn matches(&self, parts: &[String]) -> Option<(Vec<u8>, Vec<(XeValue, XeValue)>)> {
        let mut rank = Vec::new();
        let mut found = Vec::new();
        for (index, part) in self.parts.iter().enumerate() {
            let given = parts.get(index)?;
            match part {
                XeServerPart::Exact(text) if text == given => rank.push(0),
                XeServerPart::Name(name) if !given.is_empty() => {
                    rank.push(1);
                    found.push((XeValue::from(name.as_str()), XeValue::from(given.as_str())));
                }
                XeServerPart::Rest(name) if !given.is_empty() || index + 1 == parts.len() => {
                    rank.push(2);
                    found.push((XeValue::from(name.as_str()), XeValue::from(parts[index..].join("/"))));
                    return Some((rank, found));
                }
                _ => return None,
            }
        }
        (parts.len() == self.parts.len()).then_some((rank, found))
    }
}

enum XeServerChoice {
    Handler(XeValue, Vec<(XeValue, XeValue)>),
    Response(XeServerResponse),
}

fn xe_server_choose(routes: &[XeServerRoute], request: &XeServerRequest) -> XeServerChoice {
    let mut best: Option<(u8, Vec<u8>, &XeServerRoute, Vec<(XeValue, XeValue)>)> = None;
    let mut allowed = std::collections::BTreeSet::new();
    for route in routes {
        let Some((rank, params)) = route.matches(&request.parts) else {
            continue;
        };
        let fit = match route.method.as_deref() {
            Some(method) if method == request.method => 0,
            Some("GET") if request.method == "HEAD" => 1,
            None => 2,
            Some(method) => {
                allowed.insert(method);
                if method == "GET" {
                    allowed.insert("HEAD");
                }
                continue;
            }
        };
        if best.as_ref().is_none_or(|(known_fit, known, _, _)| (&rank, fit) < (known, *known_fit)) {
            best = Some((fit, rank, route, params));
        }
    }
    match best {
        Some((_, _, route, params)) => XeServerChoice::Handler(route.handler.clone(), params),
        None if allowed.is_empty() => XeServerChoice::Response(xe_server_plain(404)),
        None => {
            let mut response = xe_server_plain(405);
            let allowed: Vec<&str> = allowed.into_iter().collect();
            response.headers.push(("Allow".to_string(), allowed.join(", ")));
            XeServerChoice::Response(response)
        }
    }
}

fn xe_server_value(request: XeServerRequest, params: Vec<(XeValue, XeValue)>) -> XeValue {
    let mut headers: Vec<(String, String)> = Vec::new();
    for (name, value) in request.headers {
        match headers.iter_mut().find(|(known, _)| *known == name) {
            Some((_, all)) => {
                all.push_str(if name == "cookie" { "; " } else { ", " });
                all.push_str(&value);
            }
            None => headers.push((name, value)),
        }
    }
    let form = headers.iter().any(|(name, value)| {
        name == "content-type" && value.to_ascii_lowercase().starts_with("application/x-www-form-urlencoded")
    });
    let form = xe_server_fields(if form { &request.body } else { "" });
    let headers = headers.into_iter().map(|(name, value)| (XeValue::from(name), XeValue::from(value))).collect();
    xe_make_map(vec![
        (XeValue::from("method"), XeValue::from(request.method)),
        (XeValue::from("path"), XeValue::from(request.path)),
        (XeValue::from("params"), xe_make_map(params)),
        (XeValue::from("query"), xe_server_fields(&request.query)),
        (XeValue::from("headers"), xe_make_map(headers)),
        (XeValue::from("form"), form),
        (XeValue::from("body"), XeValue::from(request.body)),
        (XeValue::from("client"), XeValue::from(request.client)),
    ])
}

fn xe_server_type(path: &str) -> &'static str {
    let extension = path.rsplit(['/', '\\']).next().unwrap_or("").rsplit_once('.').map_or("", |(_, end)| end);
    match extension.to_ascii_lowercase().as_str() {
        "html" | "htm" => "text/html; charset=utf-8",
        "css" => "text/css; charset=utf-8",
        "js" | "mjs" => "text/javascript; charset=utf-8",
        "json" | "map" => "application/json",
        "txt" | "md" | "xe" => "text/plain; charset=utf-8",
        "csv" => "text/csv; charset=utf-8",
        "xml" => "application/xml",
        "svg" => "image/svg+xml",
        "png" => "image/png",
        "jpg" | "jpeg" => "image/jpeg",
        "gif" => "image/gif",
        "webp" => "image/webp",
        "avif" => "image/avif",
        "ico" => "image/x-icon",
        "pdf" => "application/pdf",
        "wasm" => "application/wasm",
        "woff" => "font/woff",
        "woff2" => "font/woff2",
        "mp3" => "audio/mpeg",
        "wav" => "audio/wav",
        "mp4" => "video/mp4",
        "webm" => "video/webm",
        "zip" => "application/zip",
        _ => "application/octet-stream",
    }
}

fn xe_server_file(path: &str) -> Option<XeServerBody> {
    let opened = std::fs::File::open(path).and_then(|file| file.metadata().map(|details| (file, details)));
    match opened {
        Ok((file, details)) if details.is_file() => Some(XeServerBody::File(file, details.len())),
        Ok(_) => None,
        Err(error) if matches!(error.kind(), io::ErrorKind::NotFound | io::ErrorKind::NotADirectory) => None,
        Err(_) if std::path::Path::new(path).is_dir() => None,
        Err(error) => xe_raise("IOError", &format!("cannot read {path:?}: {error}")),
    }
}

fn xe_server_body(value: &XeValue) -> (Option<&'static str>, String) {
    match value {
        XeValue::None => (None, String::new()),
        XeValue::Text(text) => (Some("text/plain; charset=utf-8"), text.as_str().to_string()),
        value => (Some("application/json"), xe_builtin_to_json(value, None)),
    }
}

fn xe_server_response(value: &XeValue) -> XeServerResponse {
    let mut response = XeServerResponse {
        status: 200,
        headers: Vec::new(),
        body: XeServerBody::Text(String::new()),
    };
    let mut kind = None;
    let full = match value {
        XeValue::Map(map) => {
            let map = map.borrow();
            let known = |key: &XeKey| matches!(key, XeKey::Text(name) if ["status", "headers", "body", "file"].contains(&name.as_str()));
            matches!(map.get(&XeKey::Text(XeStr::from("status"))), Some(XeValue::Number(_)))
                && map.iter().all(|(key, _)| known(key))
        }
        _ => false,
    };
    if let (XeValue::Map(map), true) = (value, full) {
        let map = map.borrow();
        let get = |name: &str| map.get(&XeKey::Text(XeStr::from(name)));
        response.status = match get("status") {
            Some(XeValue::Number(status)) => match status.as_whole() {
                Some(status) if (200..1000).contains(&status) => status as u16,
                _ => xe_raise("ValueError", &format!("{} is not an HTTP status", XeItem(&XeValue::Number(*status)))),
            },
            _ => 200,
        };
        if let Some(XeValue::Map(headers)) = get("headers") {
            for (name, value) in headers.borrow().iter() {
                let values = match value {
                    XeValue::List(values) => values.borrow().to_vec(),
                    value => vec![value.clone()],
                };
                for value in values {
                    let single = xe_make_map(vec![(name.to_value(), value)]);
                    response.headers.extend(xe_net_headers(Some(&single)));
                }
            }
        } else {
            xe_net_headers(get("headers"));
        }
        if let Some(file) = get("file") {
            let XeValue::Text(path) = file else {
                xe_raise("TypeError", &format!("\"file\" must be the path of a file, got {}", file.type_name()));
            };
            match xe_server_file(path.as_str()) {
                Some(body) => response.body = body,
                None => return xe_server_plain(404),
            }
            kind = Some(xe_server_type(path.as_str()));
        } else if let Some(body) = get("body") {
            let (body_kind, body) = xe_server_body(body);
            kind = body_kind;
            response.body = XeServerBody::Text(body);
        }
    } else {
        let (body_kind, body) = xe_server_body(value);
        if body_kind.is_none() {
            response.status = 204;
        }
        kind = body_kind;
        response.body = XeServerBody::Text(body);
    }
    response.headers.retain(|(name, _)| {
        !["content-length", "transfer-encoding", "connection"].contains(&name.to_ascii_lowercase().as_str())
    });
    let text = matches!(response.body, XeServerBody::Text(_));
    match response.headers.iter_mut().find(|(name, _)| name.eq_ignore_ascii_case("content-type")) {
        Some((_, value)) => {
            let lower = value.to_ascii_lowercase();
            if text && lower.starts_with("text/") && !lower.contains("charset") {
                value.push_str("; charset=utf-8");
            }
        }
        None => {
            if let Some(kind) = kind {
                response.headers.push(("Content-Type".to_string(), kind.to_string()));
            }
        }
    }
    response
}

fn xe_builtin_http_serve(port: XeNum, routes: &XeValue, host: Option<&str>) {
    let routes = match routes {
        XeValue::Map(map) => Ok(map.borrow().iter().map(|(key, handler)| XeServerRoute::new(key, handler)).collect()),
        XeValue::Function(_) => Err(routes.clone()),
        other => xe_raise("TypeError", &format!(
            "http_serve() expected a map of routes or a function, got {}",
            other.type_name()
        )),
    };
    let routes: Result<Vec<XeServerRoute>, XeValue> = routes;
    let listener = xe_net_listen(port, host);
    let (jobs, requests) = std::sync::mpsc::channel();
    let accepting = std::thread::Builder::new().spawn(move || xe_server_accept(&listener, &jobs));
    if let Err(problem) = accepting {
        xe_raise("IOError", &format!("cannot start the server: {problem}"));
    }
    let start = xe_current_location();
    for request in requests {
        let answer = request.answer.clone();
        let choice = match &routes {
            Ok(routes) => xe_server_choose(routes, &request),
            Err(handler) => XeServerChoice::Handler(handler.clone(), Vec::new()),
        };
        let response = match choice {
            XeServerChoice::Response(response) => response,
            XeServerChoice::Handler(handler, params) => {
                let made = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| {
                    xe_server_response(&xe_call(&handler, vec![xe_server_value(request, params)]))
                }));
                made.unwrap_or_else(|payload| {
                    xe_report(&xe_panic_message(payload), xe_current_location());
                    xe_server_plain(500)
                })
            }
        };
        let _ = answer.send(response);
        xe_loc(start);
    }
}
