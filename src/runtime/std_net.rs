// XE runtime module: net. Added to a program only when it uses one of these builtins.

fn xe_builtin_url_encode(text: &str) -> String {
    let mut out = String::with_capacity(text.len());
    for &byte in text.as_bytes() {
        if byte.is_ascii_alphanumeric() || matches!(byte, b'-' | b'_' | b'.' | b'~') {
            out.push(byte as char);
        } else {
            out.push_str(&format!("%{:02X}", byte));
        }
    }
    out
}

fn xe_builtin_url_decode(text: &str) -> String {
    let bytes = text.as_bytes();
    let mut out = Vec::with_capacity(bytes.len());
    let mut i = 0;
    while i < bytes.len() {
        match bytes[i] {
            b'%' => {
                let hex = bytes
                    .get(i + 1..i + 3)
                    .and_then(|pair| std::str::from_utf8(pair).ok());
                match hex.and_then(|pair| u8::from_str_radix(pair, 16).ok()) {
                    Some(byte)
                        if hex.is_some_and(|pair| pair.bytes().all(|b| b.is_ascii_hexdigit())) =>
                    {
                        out.push(byte);
                        i += 3;
                    }
                    _ => {
                        let end = text[i..]
                            .char_indices()
                            .nth(3)
                            .map_or(text.len(), |(n, _)| i + n);
                        xe_raise("ValueError", &format!(
                            "url_decode found a malformed escape {:?}; '%' must be followed by two hex digits",
                            &text[i..end]
                        ))
                    }
                }
            }
            b'+' => {
                out.push(b' ');
                i += 1;
            }
            byte => {
                out.push(byte);
                i += 1;
            }
        }
    }
    match String::from_utf8(out) {
        Ok(decoded) => decoded,
        Err(_) => xe_raise("ValueError", "url_decode produced bytes that are not valid UTF-8 text"),
    }
}

fn xe_builtin_html_escape(text: &str) -> String {
    let mut out = String::with_capacity(text.len());
    for c in text.chars() {
        match c {
            '&' => out.push_str("&amp;"),
            '<' => out.push_str("&lt;"),
            '>' => out.push_str("&gt;"),
            '"' => out.push_str("&quot;"),
            '\'' => out.push_str("&#39;"),
            c => out.push(c),
        }
    }
    out
}

enum XeNetHandle {
    Listener(XeNetListener),
    Connection(XeNetConnection),
}

struct XeNetListener {
    socket: std::net::TcpListener,
    waiting: std::sync::atomic::AtomicUsize,
    closed: std::sync::atomic::AtomicBool,
}

impl XeNetListener {
    fn accept(&self) -> io::Result<std::net::TcpStream> {
        use std::sync::atomic::Ordering::SeqCst;
        self.waiting.fetch_add(1, SeqCst);
        let accepted = match self.closed.load(SeqCst) {
            true => None,
            false => Some(self.socket.accept()),
        };
        self.waiting.fetch_sub(1, SeqCst);
        match accepted {
            Some(accepted) if !self.closed.load(SeqCst) => Ok(accepted?.0),
            _ => Err(io::Error::other("the listener was closed")),
        }
    }

    fn close(&self) -> io::Result<()> {
        use std::sync::atomic::Ordering::SeqCst;
        self.closed.store(true, SeqCst);
        let mut address = self.socket.local_addr()?;
        if address.ip().is_unspecified() {
            address.set_ip(match address.is_ipv4() {
                true => std::net::Ipv4Addr::LOCALHOST.into(),
                false => std::net::Ipv6Addr::LOCALHOST.into(),
            });
        }
        for _ in 0..self.waiting.load(SeqCst) {
            let woken = std::net::TcpStream::connect_timeout(&address, std::time::Duration::from_secs(1));
            if self.waiting.load(SeqCst) > 0 {
                woken?;
            }
        }
        Ok(())
    }
}

struct XeNetConnection {
    stream: std::net::TcpStream,
    received: std::sync::Mutex<XeNetReceived>,
}

#[derive(Default)]
struct XeNetReceived {
    buffer: Vec<u8>,
    closed: bool,
}

struct XeNetTable {
    next: u64,
    handles: std::collections::BTreeMap<u64, std::sync::Arc<XeNetHandle>>,
}

static XE_NET_TABLE: std::sync::Mutex<XeNetTable> = std::sync::Mutex::new(XeNetTable {
    next: 1,
    handles: std::collections::BTreeMap::new(),
});

impl XeNetConnection {
    fn new(stream: std::net::TcpStream) -> XeNetConnection {
        XeNetConnection {
            stream,
            received: std::sync::Mutex::default(),
        }
    }

    fn received(&self) -> std::sync::MutexGuard<'_, XeNetReceived> {
        self.received.lock().unwrap_or_else(|broken| broken.into_inner())
    }
}

fn xe_net_table() -> std::sync::MutexGuard<'static, XeNetTable> {
    XE_NET_TABLE.lock().unwrap_or_else(|broken| broken.into_inner())
}

fn xe_net_add(handle: XeNetHandle) -> XeNum {
    let mut table = xe_net_table();
    let id = table.next;
    table.next += 1;
    table.handles.insert(id, std::sync::Arc::new(handle));
    XeNum::Int(id as i64)
}

fn xe_net_handle(id: u64) -> Option<std::sync::Arc<XeNetHandle>> {
    xe_net_table().handles.get(&id).cloned()
}

fn xe_net_id(handle: f64, what: &str) -> u64 {
    if !handle.is_finite() || handle.fract() != 0.0 || handle < 1.0 {
        xe_raise("IOError", &format!(
            "{} is not an open {}",
            xe_format_number(handle),
            what
        ));
    }
    handle as u64
}

fn xe_net_with_connection<R>(handle: f64, body: impl FnOnce(&XeNetConnection) -> R) -> R {
    let id = xe_net_id(handle, "connection");
    match xe_net_handle(id).as_deref() {
        Some(XeNetHandle::Connection(connection)) => body(connection),
        _ => xe_raise("IOError", &format!(
            "{} is not an open connection",
            xe_format_number(handle)
        )),
    }
}

fn xe_net_port(port: f64) -> u16 {
    if !port.is_finite() || port.fract() != 0.0 || !(0.0..=65535.0).contains(&port) {
        xe_raise("ValueError", &format!(
            "port must be a whole number from 0 to 65535, got {}",
            xe_format_number(port)
        ));
    }
    port as u16
}

fn xe_net_addresses(host: &str, port: u16) -> Vec<std::net::SocketAddr> {
    use std::net::ToSocketAddrs;
    let bare = host
        .strip_prefix('[')
        .and_then(|h| h.strip_suffix(']'))
        .unwrap_or(host);
    match (bare, port).to_socket_addrs() {
        Ok(addresses) => {
            let list: Vec<_> = addresses.collect();
            if list.is_empty() {
                xe_raise("IOError", &format!(
                    "cannot connect to {}:{}: no addresses found",
                    host, port
                ));
            }
            list
        }
        Err(e) => xe_raise("IOError", &format!("cannot connect to {}:{}: {}", host, port, e)),
    }
}

fn xe_net_connect(
    host: &str,
    port: u16,
    timeout: Option<std::time::Duration>,
) -> std::net::TcpStream {
    let mut last = None;
    for address in xe_net_addresses(host, port) {
        let attempt = match timeout {
            Some(limit) => std::net::TcpStream::connect_timeout(&address, limit),
            None => std::net::TcpStream::connect(address),
        };
        match attempt {
            Ok(stream) => return stream,
            Err(e) => last = Some(e),
        }
    }
    let reason = last.map_or("no addresses found".to_string(), |e| e.to_string());
    xe_raise("IOError", &format!("cannot connect to {}:{}: {}", host, port, reason))
}

fn xe_builtin_tcp_connect(host: &str, port: XeNum) -> XeNum {
    let port = port.f();
    let port = xe_net_port(port);
    let stream = xe_net_connect(host, port, None);
    xe_net_add(XeNetHandle::Connection(XeNetConnection::new(stream)))
}

fn xe_net_listen(port: XeNum, host: Option<&str>) -> std::net::TcpListener {
    let port = port.f();
    let port = xe_net_port(port);
    let host = host.unwrap_or("127.0.0.1");
    let bare = host
        .strip_prefix('[')
        .and_then(|h| h.strip_suffix(']'))
        .unwrap_or(host);
    match std::net::TcpListener::bind((bare, port)) {
        Ok(listener) => listener,
        Err(e) => xe_raise("IOError", &format!("cannot listen on {}:{}: {}", host, port, e)),
    }
}

fn xe_builtin_tcp_listen(port: XeNum, host: Option<&str>) -> XeNum {
    xe_net_add(XeNetHandle::Listener(XeNetListener {
        socket: xe_net_listen(port, host),
        waiting: std::sync::atomic::AtomicUsize::new(0),
        closed: std::sync::atomic::AtomicBool::new(false),
    }))
}

fn xe_builtin_tcp_accept(listener: XeNum) -> XeNum {
    let listener = listener.f();
    let id = xe_net_id(listener, "listener");
    let accepted = match xe_net_handle(id).as_deref() {
        Some(XeNetHandle::Listener(listener)) => Some(listener.accept()),
        _ => None,
    };
    match accepted {
        Some(Ok(stream)) => xe_net_add(XeNetHandle::Connection(XeNetConnection::new(stream))),
        Some(Err(e)) => xe_raise("IOError", &format!("cannot accept a connection: {}", e)),
        None => xe_raise("IOError", &format!(
            "{} is not an open listener",
            xe_format_number(listener)
        )),
    }
}

fn xe_builtin_tcp_send(connection: XeNum, text: &str) {
    let connection = connection.f();
    xe_net_with_connection(connection, |conn| {
        if let Err(e) = io::Write::write_all(&mut &conn.stream, text.as_bytes())
            .and_then(|_| io::Write::flush(&mut &conn.stream))
        {
            xe_raise("IOError", &format!(
                "cannot send on connection {}: {}",
                xe_format_number(connection),
                e
            ));
        }
    })
}

fn xe_net_fill(stream: &std::net::TcpStream, conn: &mut XeNetReceived, handle: f64) -> bool {
    if conn.closed {
        return false;
    }
    let mut chunk = [0u8; 65536];
    loop {
        match io::Read::read(&mut &*stream, &mut chunk) {
            Ok(0) => {
                conn.closed = true;
                return false;
            }
            Ok(n) => {
                conn.buffer.extend_from_slice(&chunk[..n]);
                return true;
            }
            Err(e) if e.kind() == io::ErrorKind::Interrupted => continue,
            Err(e) => xe_raise("IOError", &format!(
                "cannot receive on connection {}: {}",
                xe_format_number(handle),
                e
            )),
        }
    }
}

fn xe_net_utf8_width(first: u8) -> usize {
    match first {
        b if b >= 0xF0 => 4,
        b if b >= 0xE0 => 3,
        _ => 2,
    }
}

/// Decodes and removes up to `limit` bytes from the front of the buffer, keeping an incomplete UTF-8 tail until more data or the end of the stream arrives.
fn xe_net_take_text(conn: &mut XeNetReceived, limit: usize) -> Option<String> {
    let available = conn.buffer.len();
    let end = limit.min(available);
    let take = match std::str::from_utf8(&conn.buffer[..end]) {
        Ok(_) => end,
        Err(e) if e.valid_up_to() > 0 => e.valid_up_to(),
        Err(e) => match e.error_len() {
            Some(n) => n,
            None => match std::str::from_utf8(&conn.buffer[..available.min(4)]) {
                Err(e) if e.valid_up_to() == 0 && e.error_len().is_some() => {
                    e.error_len().unwrap_or(1)
                }
                Err(e) if e.valid_up_to() == 0 && !conn.closed => return None,
                Err(e) if e.valid_up_to() == 0 => available,
                _ => xe_net_utf8_width(conn.buffer[0]),
            },
        },
    };
    if take == 0 {
        return None;
    }
    let taken: Vec<u8> = conn.buffer.drain(..take).collect();
    Some(String::from_utf8_lossy(&taken).into_owned())
}

fn xe_builtin_tcp_receive(connection: XeNum, max_bytes: Option<XeNum>) -> XeValue {
    let connection = connection.f();
    let max_bytes = max_bytes.map(XeNum::f);
    let limit = match max_bytes {
        Some(n) => {
            if !n.is_finite() || n.fract() != 0.0 || n < 1.0 {
                xe_raise("ValueError", &format!(
                    "max_bytes must be a whole number of at least 1, got {}",
                    xe_format_number(n)
                ));
            }
            n.min(usize::MAX as f64) as usize
        }
        None => 65536,
    };
    xe_net_with_connection(connection, |open| {
        let conn = &mut *open.received();
        loop {
            if !conn.buffer.is_empty() {
                if let Some(text) = xe_net_take_text(conn, limit) {
                    return XeValue::from(text);
                }
            }
            if !xe_net_fill(&open.stream, conn, connection) && conn.buffer.is_empty() {
                return XeValue::None;
            }
        }
    })
}

fn xe_builtin_tcp_receive_line(connection: XeNum) -> XeValue {
    let connection = connection.f();
    xe_net_with_connection(connection, |open| {
        let conn = &mut *open.received();
        let mut searched = 0;
        loop {
            if let Some(pos) = conn.buffer[searched..].iter().position(|&b| b == b'\n') {
                let line: Vec<u8> = conn.buffer.drain(..searched + pos + 1).collect();
                let mut line = &line[..line.len() - 1];
                if line.last() == Some(&b'\r') {
                    line = &line[..line.len() - 1];
                }
                return XeValue::from(String::from_utf8_lossy(line).into_owned());
            }
            searched = conn.buffer.len();
            if !xe_net_fill(&open.stream, conn, connection) {
                if conn.buffer.is_empty() {
                    return XeValue::None;
                }
                let line: Vec<u8> = conn.buffer.drain(..).collect();
                return XeValue::from(String::from_utf8_lossy(&line).into_owned());
            }
        }
    })
}

fn xe_builtin_tcp_close(handle: XeNum) {
    let handle = handle.f();
    let id = xe_net_id(handle, "connection or listener");
    let removed = xe_net_table().handles.remove(&id);
    match removed.as_deref() {
        Some(XeNetHandle::Connection(conn)) => {
            let _ = conn.stream.shutdown(std::net::Shutdown::Both);
        }
        Some(XeNetHandle::Listener(listener)) => {
            if let Err(problem) = listener.close() {
                xe_net_table().handles.extend(removed.clone().map(|removed| (id, removed)));
                xe_raise("IOError", &format!("cannot close the listener: {problem}"));
            }
        }
        None => xe_raise("IOError", &format!(
            "{} is not an open connection or listener",
            xe_format_number(handle)
        )),
    }
}

struct XeNetUrl {
    scheme: String,
    host: String,
    port: u16,
    target: String,
}

impl XeNetUrl {
    fn authority(&self) -> String {
        let default = if self.scheme == "https" { 443 } else { 80 };
        if self.port == default {
            self.host.clone()
        } else {
            format!("{}:{}", self.host, self.port)
        }
    }

    fn text(&self) -> String {
        format!("{}://{}{}", self.scheme, self.authority(), self.target)
    }
}

fn xe_net_parse_url(url: &str) -> XeNetUrl {
    let shown = match url.split_once("://") {
        Some((scheme, rest)) => {
            let end = rest.find(['/', '?', '#']).unwrap_or(rest.len());
            match rest[..end].rfind('@') {
                Some(at) => format!("{}://***@{}", scheme, &rest[at + 1..]),
                None => url.to_string(),
            }
        }
        None => url.to_string(),
    };
    let invalid = || -> ! { xe_raise("ValueError", &format!("invalid URL {:?}", shown)) };
    let Some((scheme, rest)) = url.split_once("://") else {
        invalid()
    };
    if scheme.is_empty()
        || !scheme
            .chars()
            .all(|c| c.is_ascii_alphanumeric() || matches!(c, '+' | '-' | '.'))
    {
        invalid();
    }
    let scheme = scheme.to_ascii_lowercase();
    if scheme != "http" && scheme != "https" {
        xe_raise("ValueError", &format!(
            "unsupported URL scheme {:?}; use http or https",
            scheme
        ));
    }
    if url.chars().any(|c| c.is_whitespace() || c.is_control()) {
        invalid();
    }
    let rest = rest.split('#').next().unwrap_or("");
    let split = rest.find(['/', '?']).unwrap_or(rest.len());
    let (authority, target) = rest.split_at(split);
    let target = match target.chars().next() {
        None => "/".to_string(),
        Some('?') => format!("/{}", target),
        Some(_) => target.to_string(),
    };
    if authority.contains('@') {
        xe_raise("ValueError", &format!(
            "user names and passwords in URLs are not supported: {:?}",
            shown
        ));
    }
    let (host, port) = if authority.starts_with('[') {
        let Some(close) = authority.find(']') else {
            invalid()
        };
        let after = &authority[close + 1..];
        let port = match after {
            "" => None,
            _ => match after.strip_prefix(':') {
                Some(port) => Some(port),
                None => invalid(),
            },
        };
        (&authority[..close + 1], port)
    } else {
        match authority.split_once(':') {
            Some((host, port)) => (host, Some(port)),
            None => (authority, None),
        }
    };
    if host.is_empty() || host == "[]" {
        invalid();
    }
    let port = match port {
        None | Some("") => {
            if scheme == "https" {
                443
            } else {
                80
            }
        }
        Some(port) => match port.parse::<u16>() {
            Ok(number) if port.bytes().all(|b| b.is_ascii_digit()) => number,
            _ => invalid(),
        },
    };
    XeNetUrl {
        scheme,
        host: host.to_ascii_lowercase(),
        port,
        target,
    }
}

fn xe_net_resolve(base: &XeNetUrl, location: &str) -> String {
    let location = location.trim();
    let origin = format!("{}://{}", base.scheme, base.authority());
    let has_scheme = location.split_once("://").is_some_and(|(scheme, _)| {
        !scheme.is_empty()
            && scheme
                .chars()
                .all(|c| c.is_ascii_alphanumeric() || matches!(c, '+' | '-' | '.'))
    });
    let path = base.target.split('?').next().unwrap_or("/");
    if has_scheme {
        location.to_string()
    } else if location.starts_with("//") {
        format!("{}:{}", base.scheme, location)
    } else if location.starts_with('/') {
        format!("{}{}", origin, location)
    } else if location.starts_with('?') {
        format!("{}{}{}", origin, path, location)
    } else if location.is_empty() || location.starts_with('#') {
        format!("{}{}", origin, base.target)
    } else {
        let directory = &path[..path.rfind('/').map_or(0, |i| i + 1)];
        format!(
            "{}{}{}",
            origin,
            if directory.is_empty() { "/" } else { directory },
            location
        )
    }
}

fn xe_net_headers(headers: Option<&XeValue>) -> Vec<(String, String)> {
    let value = match headers {
        None | Some(XeValue::None) => return Vec::new(),
        Some(value) => value,
    };
    let XeValue::Map(map) = value else {
        xe_raise("TypeError", &format!(
            "HTTP headers must be a map of text to values, got {}",
            value.type_name()
        ))
    };
    let mut list = Vec::new();
    for (key, value) in map.borrow().iter() {
        let XeKey::Text(name) = key else {
            xe_raise("TypeError", &format!(
                "HTTP header names must be text, got {}",
                key.to_value().type_name()
            ))
        };
        let value = value.to_string();
        if name.is_empty()
            || !name
                .bytes()
                .all(|b| b.is_ascii_alphanumeric() || b"!#$%&'*+-.^_`|~".contains(&b))
        {
            xe_raise("ValueError", &format!("invalid HTTP header name {:?}", name));
        }
        if value.contains(['\r', '\n']) {
            xe_raise("ValueError", &format!(
                "the value of HTTP header {:?} must not contain a line break",
                name
            ));
        }
        if value.contains('\0') {
            xe_raise("ValueError", &format!(
                "the value of HTTP header {:?} must not contain a NUL character",
                name
            ));
        }
        list.push((name.to_string(), value));
    }
    list
}

fn xe_net_has_header(headers: &[(String, String)], name: &str) -> bool {
    headers
        .iter()
        .any(|(key, _)| key.eq_ignore_ascii_case(name))
}

struct XeNetResponse {
    status: u16,
    headers: Vec<(String, String)>,
    body: Vec<u8>,
}

impl XeNetResponse {
    fn header(&self, name: &str) -> Option<String> {
        let values: Vec<&str> = self
            .headers
            .iter()
            .filter(|(key, _)| key == name)
            .map(|(_, value)| value.as_str())
            .collect();
        if values.is_empty() {
            None
        } else {
            Some(values.join(", "))
        }
    }

    fn to_value(&self) -> XeValue {
        let mut map = XeMap::default();
        for (name, _) in &self.headers {
            let key = XeKey::Text(XeStr::from(name));
            if map.get(&key).is_none() {
                map.insert(key, XeValue::from(self.header(name).unwrap_or_default()));
            }
        }
        xe_make_map(vec![
            (XeValue::from("status"), XeValue::from(self.status as i64)),
            (
                XeValue::from("headers"),
                XeValue::Map(Rc::new(RefCell::new(map))),
            ),
            (
                XeValue::from("body"),
                XeValue::from(String::from_utf8_lossy(&self.body).into_owned()),
            ),
        ])
    }
}

fn xe_net_io_error(error: io::Error, place: &str) -> ! {
    match error.kind() {
        io::ErrorKind::WouldBlock | io::ErrorKind::TimedOut => {
            xe_raise("IOError", &format!("timed out after 30 seconds waiting for {}", place))
        }
        io::ErrorKind::UnexpectedEof => xe_raise("IOError", &format!(
            "malformed HTTP response from {}: the response ended early",
            place
        )),
        _ => xe_raise("IOError", &format!(
            "cannot read the HTTP response from {}: {}",
            place, error
        )),
    }
}

fn xe_net_malformed(place: &str, detail: &str) -> ! {
    xe_raise("IOError", &format!(
        "malformed HTTP response from {}: {}",
        place, detail
    ))
}

fn xe_net_read_line(reader: &mut impl BufRead, place: &str) -> Option<String> {
    let mut line = Vec::new();
    match reader.read_until(b'\n', &mut line) {
        Ok(0) => None,
        Ok(_) => {
            while matches!(line.last(), Some(b'\n' | b'\r')) {
                line.pop();
            }
            Some(String::from_utf8_lossy(&line).into_owned())
        }
        Err(e) => xe_net_io_error(e, place),
    }
}

/// Reads a status line and headers; returns the status, reason and lower-cased headers.
fn xe_net_read_head(
    reader: &mut impl BufRead,
    place: &str,
) -> (u16, String, Vec<(String, String)>) {
    let Some(status_line) = xe_net_read_line(reader, place) else {
        xe_net_malformed(place, "the connection closed without a response")
    };
    let mut parts = status_line.splitn(3, ' ');
    let version = parts.next().unwrap_or("");
    let code = parts.next().unwrap_or("");
    let reason = parts.next().unwrap_or("").trim().to_string();
    let status = match code.parse::<u16>() {
        Ok(status)
            if version.starts_with("HTTP/") && code.len() == 3 && (100..1000).contains(&status) =>
        {
            status
        }
        _ => xe_net_malformed(place, &format!("unexpected status line {:?}", status_line)),
    };
    let mut headers: Vec<(String, String)> = Vec::new();
    loop {
        let Some(line) = xe_net_read_line(reader, place) else {
            xe_net_malformed(place, "the response ended inside the headers")
        };
        if line.is_empty() {
            break;
        }
        if line.starts_with([' ', '\t']) {
            if let Some(last) = headers.last_mut() {
                last.1.push(' ');
                last.1.push_str(line.trim());
                continue;
            }
        }
        let Some((name, value)) = line.split_once(':') else {
            xe_net_malformed(place, &format!("invalid header line {:?}", line))
        };
        headers.push((name.trim().to_ascii_lowercase(), value.trim().to_string()));
    }
    (status, reason, headers)
}

fn xe_net_read_chunked(reader: &mut impl BufRead, place: &str) -> Vec<u8> {
    let mut body = Vec::new();
    loop {
        let Some(line) = xe_net_read_line(reader, place) else {
            xe_net_malformed(place, "the chunked body ended early")
        };
        let size_text = line.split(';').next().unwrap_or("").trim();
        let Ok(size) = usize::from_str_radix(size_text, 16) else {
            xe_net_malformed(place, &format!("invalid chunk size {:?}", line))
        };
        if size == 0 {
            while let Some(trailer) = xe_net_read_line(reader, place) {
                if trailer.is_empty() {
                    break;
                }
            }
            return body;
        }
        match io::Read::read_to_end(&mut io::Read::take(&mut *reader, size as u64), &mut body) {
            Ok(n) if n == size => {}
            Ok(_) => xe_net_malformed(place, "the response ended early"),
            Err(e) => xe_net_io_error(e, place),
        }
        match xe_net_read_line(reader, place) {
            Some(rest) if rest.is_empty() => {}
            _ => xe_net_malformed(place, "a chunk was not followed by a line break"),
        }
    }
}

struct XeNetDeadline<'a> {
    stream: &'a std::net::TcpStream,
    deadline: std::time::Instant,
}

impl XeNetDeadline<'_> {
    fn remaining(&self) -> io::Result<std::time::Duration> {
        let left = self.deadline.saturating_duration_since(std::time::Instant::now());
        if left.is_zero() {
            Err(io::Error::from(io::ErrorKind::TimedOut))
        } else {
            Ok(left)
        }
    }
}

impl io::Read for XeNetDeadline<'_> {
    fn read(&mut self, buf: &mut [u8]) -> io::Result<usize> {
        self.stream.set_read_timeout(Some(self.remaining()?))?;
        io::Read::read(&mut self.stream, buf)
    }
}

impl io::Write for XeNetDeadline<'_> {
    fn write(&mut self, buf: &[u8]) -> io::Result<usize> {
        self.stream.set_write_timeout(Some(self.remaining()?))?;
        io::Write::write(&mut self.stream, buf)
    }

    fn flush(&mut self) -> io::Result<()> {
        io::Write::flush(&mut self.stream)
    }
}

fn xe_net_http_plain(
    method: &str,
    url: &XeNetUrl,
    headers: &[(String, String)],
    body: Option<&str>,
) -> XeNetResponse {
    let timeout = std::time::Duration::from_secs(30);
    let deadline = std::time::Instant::now() + timeout;
    let place = format!("{}:{}", url.host, url.port);
    let stream = xe_net_connect(&url.host, url.port, Some(timeout));
    let mut fields = vec![
        ("Host".to_string(), url.authority()),
        ("User-Agent".to_string(), "xe".to_string()),
        ("Accept".to_string(), "*/*".to_string()),
        ("Connection".to_string(), "close".to_string()),
    ];
    if let Some(body) = body {
        fields.push(("Content-Length".to_string(), body.len().to_string()));
    }
    fields.retain(|(name, _)| !xe_net_has_header(headers, name));
    fields.extend(headers.iter().cloned());
    let mut request = format!("{} {} HTTP/1.1\r\n", method, url.target);
    for (name, value) in &fields {
        request.push_str(&format!("{}: {}\r\n", name, value));
    }
    request.push_str("\r\n");
    let mut bytes = request.into_bytes();
    bytes.extend_from_slice(body.unwrap_or("").as_bytes());
    let mut writer = XeNetDeadline { stream: &stream, deadline };
    if let Err(e) =
        io::Write::write_all(&mut writer, &bytes).and_then(|_| io::Write::flush(&mut writer))
    {
        match e.kind() {
            io::ErrorKind::WouldBlock | io::ErrorKind::TimedOut => xe_raise("IOError", &format!(
                "timed out after 30 seconds sending the request to {}",
                place
            )),
            _ => xe_raise("IOError", &format!("cannot send the HTTP request to {}: {}", place, e)),
        }
    }
    let mut reader = io::BufReader::new(XeNetDeadline { stream: &stream, deadline });
    let (status, _, headers) = loop {
        let head = xe_net_read_head(&mut reader, &place);
        if !(100..200).contains(&head.0) || head.0 == 101 {
            break head;
        }
    };
    let response = XeNetResponse {
        status,
        headers,
        body: Vec::new(),
    };
    let body = if method == "HEAD" || status == 204 || status == 304 || (100..200).contains(&status)
    {
        Vec::new()
    } else if response
        .header("transfer-encoding")
        .is_some_and(|v| v.to_ascii_lowercase().contains("chunked"))
    {
        xe_net_read_chunked(&mut reader, &place)
    } else if let Some(length) = response.header("content-length") {
        let first = length.split(',').next().unwrap_or("").trim();
        let Ok(length) = first.parse::<usize>() else {
            xe_net_malformed(&place, &format!("invalid Content-Length {:?}", length))
        };
        let mut body = Vec::new();
        match io::Read::read_to_end(&mut io::Read::take(&mut reader, length as u64), &mut body) {
            Ok(n) if n == length => body,
            Ok(_) => xe_net_malformed(&place, "the response ended early"),
            Err(e) => xe_net_io_error(e, &place),
        }
    } else {
        let mut body = Vec::new();
        if let Err(e) = io::Read::read_to_end(&mut reader, &mut body) {
            xe_net_io_error(e, &place);
        }
        body
    };
    XeNetResponse { body, ..response }
}

struct XeNetTempDir(std::path::PathBuf);

impl Drop for XeNetTempDir {
    fn drop(&mut self) {
        let _ = std::fs::remove_dir_all(&self.0);
    }
}

fn xe_net_private_dir() -> XeNetTempDir {
    let base = std::env::temp_dir();
    let mut last = None;
    for attempt in 0..100u32 {
        let stamp = std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .map_or(0, |d| d.as_nanos());
        let path = base.join(format!("xe-curl-{}-{}-{}", std::process::id(), stamp, attempt));
        let mut builder = std::fs::DirBuilder::new();
        #[cfg(unix)]
        std::os::unix::fs::DirBuilderExt::mode(&mut builder, 0o700);
        match builder.create(&path) {
            Ok(()) => return XeNetTempDir(path),
            Err(e) if e.kind() == io::ErrorKind::AlreadyExists => last = Some(e),
            Err(e) => {
                last = Some(e);
                break;
            }
        }
    }
    let reason = last.map_or(String::new(), |e| e.to_string());
    xe_raise("IOError", &format!("cannot create a temporary directory for curl: {}", reason))
}

fn xe_net_http_curl(
    method: &str,
    url: &XeNetUrl,
    headers: &[(String, String)],
    body: Option<&str>,
) -> XeNetResponse {
    let mut command = std::process::Command::new("curl");
    let dir = xe_net_private_dir();
    let head_file = dir.0.join("response-headers");
    let field_file = dir.0.join("request-headers");
    command
        .args(["-q", "-sS", "-g", "--proto", "=https", "--tlsv1.2", "--max-time", "30", "-D"])
        .arg(&head_file);
    if method == "HEAD" {
        command.arg("-I");
    } else {
        command.args(["-X", method]);
    }
    let mut fields: Vec<String> = Vec::new();
    for (name, value) in [
        ("User-Agent", "xe"),
        ("Accept", "*/*"),
        ("Expect", ""),
        ("Content-Type", ""),
    ] {
        if xe_net_has_header(headers, name) || (name == "Content-Type" && body.is_none()) {
            continue;
        }
        fields.push(if value.is_empty() {
            format!("{}:", name)
        } else {
            format!("{}: {}", name, value)
        });
    }
    for (name, value) in headers {
        fields.push(if value.is_empty() {
            format!("{};", name)
        } else {
            format!("{}: {}", name, value)
        });
    }
    let mut field_text = String::new();
    for field in fields {
        field_text.push_str(&field);
        field_text.push('\n');
    }
    if let Err(e) = std::fs::write(&field_file, field_text) {
        xe_raise("IOError", &format!("cannot write the request headers for curl: {}", e));
    }
    let mut header_arg = std::ffi::OsString::from("@");
    header_arg.push(&field_file);
    command.arg("-H").arg(header_arg);
    if body.is_some() {
        command.args(["--data-binary", "@-"]);
    }
    command.arg("--url").arg(url.text());
    command
        .stdin(std::process::Stdio::piped())
        .stdout(std::process::Stdio::piped())
        .stderr(std::process::Stdio::piped());
    let mut child = match command.spawn() {
        Ok(child) => child,
        Err(e) if e.kind() == io::ErrorKind::NotFound => {
            xe_raise("IOError", "https requests need the 'curl' program, which was not found")
        }
        Err(e) => xe_raise("IOError", &format!("cannot run curl for an https request: {}", e)),
    };
    let input = child.stdin.take();
    let data = body.unwrap_or("").as_bytes().to_vec();
    let writer = std::thread::spawn(move || {
        if let Some(mut input) = input {
            let _ = io::Write::write_all(&mut input, &data);
        }
    });
    let output = match child.wait_with_output() {
        Ok(output) => output,
        Err(e) => xe_raise("IOError", &format!("cannot run curl for an https request: {}", e)),
    };
    let _ = writer.join();
    if !output.status.success() {
        let message = String::from_utf8_lossy(&output.stderr).trim().to_string();
        let message = if message.is_empty() {
            format!("curl exited with {}", output.status)
        } else {
            message
        };
        xe_raise("IOError", &format!("request to {} failed: {}", url.text(), message));
    }
    let head = match std::fs::read(&head_file) {
        Ok(head) => head,
        Err(e) => xe_raise("IOError", &format!(
            "cannot read the response headers curl wrote: {}",
            e
        )),
    };
    let place = url.authority();
    let mut reader = io::Cursor::new(head);
    let (status, headers) = loop {
        let (status, _, headers) = xe_net_read_head(&mut reader, &place);
        let position = reader.position() as usize;
        if !reader.get_ref()[position..].starts_with(b"HTTP/") {
            break (status, headers);
        }
    };
    let body = if method == "HEAD" {
        Vec::new()
    } else {
        output.stdout
    };
    XeNetResponse {
        status,
        headers,
        body,
    }
}

fn xe_net_http(
    method: &str,
    url: &str,
    mut headers: Vec<(String, String)>,
    body: Option<&str>,
) -> XeValue {
    let mut method = method.to_ascii_uppercase();
    if method.is_empty()
        || !method
            .bytes()
            .all(|b| b.is_ascii_alphanumeric() || b == b'-' || b == b'_')
    {
        xe_raise("ValueError", &format!("invalid HTTP method {:?}", method));
    }
    let mut body = body.map(str::to_string);
    if body.is_none() && matches!(method.as_str(), "POST" | "PUT" | "PATCH") {
        body = Some(String::new());
    }
    let start = url.to_string();
    let mut url = xe_net_parse_url(url);
    let mut hops = 0;
    loop {
        let response = if url.scheme == "https" {
            xe_net_http_curl(&method, &url, &headers, body.as_deref())
        } else {
            xe_net_http_plain(&method, &url, &headers, body.as_deref())
        };
        let location = response
            .headers
            .iter()
            .find(|(name, _)| name == "location")
            .map(|(_, v)| v.clone());
        let Some(location) =
            location.filter(|_| matches!(response.status, 301 | 302 | 303 | 307 | 308))
        else {
            return response.to_value();
        };
        let next = xe_net_parse_url(&xe_net_resolve(&url, &location));
        if url.scheme == "https" && next.scheme == "http" {
            xe_raise("IOError", &format!(
                "refusing to follow a redirect from https to http ({})",
                next.text()
            ));
        }
        if next.scheme != url.scheme || next.host != url.host || next.port != url.port {
            headers.retain(|(name, _)| {
                !name.eq_ignore_ascii_case("authorization") && !name.eq_ignore_ascii_case("cookie")
            });
        }
        if hops == 10 {
            xe_raise("IOError", &format!(
                "too many redirects (more than 10) for {:?}",
                start
            ));
        }
        hops += 1;
        let switch = (response.status == 303 && method != "HEAD")
            || (matches!(response.status, 301 | 302) && method == "POST");
        if switch {
            method = "GET".to_string();
            body = None;
            headers.retain(|(name, _)| {
                !name.eq_ignore_ascii_case("content-type")
                    && !name.eq_ignore_ascii_case("content-length")
            });
        }
        url = next;
    }
}

fn xe_builtin_http_get(url: &str, headers: Option<&XeValue>) -> XeValue {
    xe_net_http("GET", url, xe_net_headers(headers), None)
}

fn xe_builtin_http_post(url: &str, body: &str, headers: Option<&XeValue>) -> XeValue {
    let mut headers = xe_net_headers(headers);
    if !xe_net_has_header(&headers, "Content-Type") {
        headers.push((
            "Content-Type".to_string(),
            "text/plain; charset=utf-8".to_string(),
        ));
    }
    xe_net_http("POST", url, headers, Some(body))
}

fn xe_builtin_http_request(
    method: &str,
    url: &str,
    headers: Option<&XeValue>,
    body: Option<&str>,
) -> XeValue {
    xe_net_http(method, url, xe_net_headers(headers), body)
}
