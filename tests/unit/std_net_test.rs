mod support;
use std::io::{BufRead, BufReader, Read, Write};
use std::net::{TcpListener, TcpStream};
use std::sync::atomic::{AtomicU16, Ordering};
use std::thread;
use std::time::{Duration, Instant};
use support::{error_of, output_of, run_full};

static NEXT_PORT: AtomicU16 = AtomicU16::new(0);

fn free_port() -> u16 {
    let base = (std::process::id() % 4000) as u16;
    let mut last_error = None;
    for _ in 0..200 {
        let offset = NEXT_PORT.fetch_add(1, Ordering::SeqCst) % 12000;
        let port = 20000 + (base + offset) % 12000;
        match TcpListener::bind(("127.0.0.1", port)) {
            Ok(_) => return port,
            Err(e) if e.kind() == std::io::ErrorKind::AddrInUse => last_error = Some(e),
            Err(e) => panic!("cannot bind a test port: {e}"),
        }
    }
    panic!("no free test port after 200 tries: {last_error:?}");
}

fn connect_with_retry(port: u16) -> TcpStream {
    let deadline = Instant::now() + Duration::from_secs(120);
    loop {
        match TcpStream::connect(("127.0.0.1", port)) {
            Ok(stream) => return stream,
            Err(e) if Instant::now() < deadline => {
                let _ = e;
                thread::sleep(Duration::from_millis(50));
            }
            Err(e) => panic!("cannot connect to the XE server: {e}"),
        }
    }
}

const PORT: &str = "port = convert(args()[0], \"number\")\n";

#[test]
fn url_encode_and_decode() {
    let source = r#"print(url_encode("a b/c?d=e&f"))
print(url_encode("AZaz09-_.~"))
print(url_encode("é ☃"))
print(url_encode(""))
print(url_decode("a%20b+c%2Fd"))
print(url_decode("%C3%A9%e2%98%83"))
print(url_decode(url_encode("round trip: 100% ü")))
print("x y".url_encode())
f = url_decode
print(f("%41"))
for bad in ["%", "%4", "%zz", "abc%g1", "%FF", "%C3"]:
    try:
        url_decode(bad)
    catch err:
        print(err)
"#;
    assert_eq!(
        output_of(source),
        "a%20b%2Fc%3Fd%3De%26f\nAZaz09-_.~\n%C3%A9%20%E2%98%83\n\na b c/d\né☃\nround trip: 100% ü\nx%20y\nA\n\
url_decode found a malformed escape \"%\"; '%' must be followed by two hex digits\n\
url_decode found a malformed escape \"%4\"; '%' must be followed by two hex digits\n\
url_decode found a malformed escape \"%zz\"; '%' must be followed by two hex digits\n\
url_decode found a malformed escape \"%g1\"; '%' must be followed by two hex digits\n\
url_decode produced bytes that are not valid UTF-8 text\n\
url_decode produced bytes that are not valid UTF-8 text\n"
    );
}

#[test]
fn xe_client_talks_to_rust_server() {
    let listener = TcpListener::bind("127.0.0.1:0").unwrap();
    let port = listener.local_addr().unwrap().port().to_string();
    let server = thread::spawn(move || {
        let (stream, _) = listener.accept().unwrap();
        let mut reader = BufReader::new(stream.try_clone().unwrap());
        let mut writer = stream;
        let mut line = String::new();
        reader.read_line(&mut line).unwrap();
        writer
            .write_all(format!("echo:{}", line).as_bytes())
            .unwrap();
        writer
            .write_all("first\r\nsecond\nrest ".as_bytes())
            .unwrap();
        writer.flush().unwrap();
        thread::sleep(Duration::from_millis(200));
        writer.write_all("é".as_bytes()[..1].as_ref()).unwrap();
        writer.flush().unwrap();
        thread::sleep(Duration::from_millis(200));
        writer.write_all(&"é".as_bytes()[1..]).unwrap();
        writer.write_all(b"\nbad \xff byte\nlast").unwrap();
        line
    });
    let source = format!(
        "{PORT}c = tcp_connect(\"127.0.0.1\", port)
tcp_send(c, \"hello ☃\\n\")
print(tcp_receive_line(c))
print(c.tcp_receive_line())
print(tcp_receive_line(c))
parts = []
piece = tcp_receive(c, 3)
while piece != none:
    append(parts, piece)
    piece = tcp_receive(c, 3)
print(join(parts, \"\"))
print(max([length(p) for p in parts]))
print(tcp_receive(c))
print(tcp_receive_line(c))
tcp_close(c)
try:
    tcp_receive(c)
catch err:
    print(err)
"
    );
    let outcome = run_full(&source, "", &[&port]);
    assert_eq!(outcome.stderr, "");
    assert_eq!(
        outcome.stdout,
        "echo:hello ☃\nfirst\nsecond\nrest é\nbad \u{fffd} byte\nlast\n3\nnone\nnone\n1 is not an open connection\n"
    );
    assert_eq!(server.join().unwrap(), "hello ☃\n");
}

#[test]
fn tcp_receive_keeps_valid_text_after_an_invalid_byte() {
    let listener = TcpListener::bind("127.0.0.1:0").unwrap();
    let port = listener.local_addr().unwrap().port().to_string();
    let server = thread::spawn(move || {
        let (mut stream, _) = listener.accept().unwrap();
        stream.write_all(b"\xf0AB\xc3\xa9").unwrap();
    });
    let source = format!(
        "{PORT}c = tcp_connect(\"127.0.0.1\", port)
parts = []
piece = tcp_receive(c, 1)
while piece != none:
    append(parts, piece)
    piece = tcp_receive(c, 1)
print(parts)
"
    );
    let outcome = run_full(&source, "", &[&port]);
    server.join().unwrap();
    assert_eq!(outcome.stderr, "");
    assert_eq!(outcome.stdout, "[\"\u{fffd}\", \"A\", \"B\", \"é\"]\n");
}

#[test]
fn rust_client_talks_to_xe_server() {
    let port = free_port();
    let client = thread::spawn(move || {
        let mut stream = connect_with_retry(port);
        stream.write_all(b"ping 1\nping 2\n").unwrap();
        stream.shutdown(std::net::Shutdown::Write).unwrap();
        let mut reply = String::new();
        stream.read_to_string(&mut reply).unwrap();
        reply
    });
    let source = format!(
        "{PORT}server = tcp_listen(port)
conn = tcp_accept(server)
line = tcp_receive_line(conn)
while line != none:
    tcp_send(conn, upper(line) + \";\")
    line = tcp_receive_line(conn)
print(tcp_receive(conn))
tcp_close(conn)
tcp_close(server)
print(\"done\")
"
    );
    let outcome = run_full(&source, "", &[&port.to_string()]);
    assert_eq!(outcome.stderr, "");
    assert_eq!(outcome.stdout, "none\ndone\n");
    assert_eq!(client.join().unwrap(), "PING 1;PING 2;");
}

#[test]
fn xe_program_talks_to_itself() {
    let port = free_port().to_string();
    let source = format!(
        "{PORT}listen = tcp_listen
server = listen(port, \"127.0.0.1\")
client = tcp_connect(\"localhost\", port)
conn = server.tcp_accept()
client.tcp_send(\"one\\ntwo\")
print(tcp_receive_line(conn))
tcp_close(client)
print(tcp_receive(conn))
print(tcp_receive(conn))
print(tcp_receive_line(conn))
print([server, client, conn])
tcp_close(conn)
tcp_close(server)
"
    );
    let outcome = run_full(&source, "", &[&port]);
    assert_eq!(outcome.stderr, "");
    assert_eq!(outcome.stdout, "one\ntwo\nnone\nnone\n[1, 2, 3]\n");
}

#[test]
fn tcp_handle_errors() {
    let port = free_port().to_string();
    let source = format!(
        "{PORT}server = tcp_listen(0)
checks = [
    lambda: tcp_send(server, \"x\"),
    lambda: tcp_receive(server),
    lambda: tcp_receive_line(7),
    lambda: tcp_accept(7),
    lambda: tcp_close(1.5),
    lambda: tcp_listen(70000),
    lambda: tcp_connect(\"127.0.0.1\", -1),
    lambda: tcp_connect(\"127.0.0.1\", port),
]
for check in checks:
    try:
        check()
    catch err:
        print(err)
tcp_close(server)
try:
    tcp_close(server)
catch err:
    print(err)
try:
    tcp_accept(server)
catch err:
    print(err)
"
    );
    let outcome = run_full(&source, "", &[&port]);
    assert_eq!(outcome.stderr, "");
    let lines: Vec<&str> = outcome.stdout.lines().collect();
    assert_eq!(lines[0], "1 is not an open connection");
    assert_eq!(lines[1], "1 is not an open connection");
    assert_eq!(lines[2], "7 is not an open connection");
    assert_eq!(lines[3], "7 is not an open listener");
    assert_eq!(lines[4], "1.5 is not an open connection or listener");
    assert_eq!(
        lines[5],
        "port must be a whole number from 0 to 65535, got 70000"
    );
    assert_eq!(
        lines[6],
        "port must be a whole number from 0 to 65535, got -1"
    );
    assert!(
        lines[7].starts_with(&format!("cannot connect to 127.0.0.1:{port}: ")),
        "{}",
        lines[7]
    );
    assert_eq!(lines[8], "1 is not an open connection or listener");
    assert_eq!(lines[9], "1 is not an open listener");
}

#[test]
fn uncaught_tcp_error_reports_line() {
    let error = error_of("tcp_send(3, \"x\")\n");
    assert!(
        error.contains("line 1: 3 is not an open connection"),
        "{error}"
    );
}

fn read_request(stream: &mut TcpStream) -> String {
    let mut reader = BufReader::new(stream.try_clone().unwrap());
    let mut head = String::new();
    let mut length = 0;
    loop {
        let mut line = String::new();
        if reader.read_line(&mut line).unwrap_or(0) == 0 {
            break;
        }
        if let Some((name, value)) = line.split_once(':')
            && name.eq_ignore_ascii_case("content-length")
        {
            length = value.trim().parse().unwrap_or(0);
        }
        head.push_str(&line);
        if line == "\r\n" {
            break;
        }
    }
    let mut body = vec![0; length];
    reader.read_exact(&mut body).unwrap();
    head + &String::from_utf8_lossy(&body)
}

fn canned_response(request: &str, port: u16) -> Vec<u8> {
    let path = request.split(' ').nth(1).unwrap_or("/").to_string();
    let text = |status: &str, body: &str| {
        format!(
            "HTTP/1.1 {status}\r\nContent-Length: {}\r\n\r\n{body}",
            body.len()
        )
    };
    let redirect = |status: &str, location: &str| {
        format!("HTTP/1.1 {status}\r\nLocation: {location}\r\nContent-Length: 0\r\n\r\n")
    };
    let response = match path.as_str() {
        "/plain" => "HTTP/1.1 200 OK\r\nContent-Type: text/plain\r\nX-Multi: a\r\nx-multi: b\r\nContent-Length: 6\r\n\r\nhello!extra".to_string(),
        "/chunked" => "HTTP/1.1 200 OK\r\nTransfer-Encoding: chunked\r\n\r\n4;name=value\r\nWiki\r\n6\r\npedia \r\nE\r\nin \r\n\r\nchunks.\r\n0\r\nTrailer-Field: x\r\n\r\n".to_string(),
        "/close" => "HTTP/1.0 200 OK\r\nServer: canned\r\n\r\nread until close\n".to_string(),
        "/missing" => text("404 Not Found", "no such page"),
        "/continue" => "HTTP/1.1 100 Continue\r\n\r\nHTTP/1.1 201 Created\r\nContent-Length: 2\r\n\r\nok".to_string(),
        "/nocontent" => "HTTP/1.1 204 No Content\r\nX-A: 1\r\n\r\n".to_string(),
        "/utf8" => "HTTP/1.1 200 OK\r\nContent-Length: 6\r\n\r\n\u{e9}\u{2603}\u{ff}".to_string(),
        "/see-other" => redirect("303 See Other", "echo?from=303"),
        "/found" => redirect("302 Found", "/echo"),
        "/temporary" => redirect("307 Temporary Redirect", "/echo"),
        "/absolute" => redirect("301 Moved Permanently", &format!("http://localhost:{port}/echo")),
        "/no-location" => text("302 Found", "stay"),
        "/garbage" => "SOMETHING ELSE\r\n\r\n".to_string(),
        "/short" => "HTTP/1.1 200 OK\r\nContent-Length: 10\r\n\r\nabc".to_string(),
        "/huge-chunk" => "HTTP/1.1 200 OK\r\nTransfer-Encoding: chunked\r\n\r\nffffffffffffffff\r\nabc".to_string(),
        "/bad-chunk" => "HTTP/1.1 200 OK\r\nTransfer-Encoding: chunked\r\n\r\nzz\r\n".to_string(),
        p if p.starts_with("/hops/") => {
            let n: u32 = p[6..].parse().unwrap_or(0);
            if n == 0 { text("200 OK", "arrived") } else { redirect("302 Found", &format!("{}", n - 1)) }
        }
        _ => {
            let mut response = format!("HTTP/1.1 200 OK\r\nContent-Length: {}\r\n\r\n", request.len()).into_bytes();
            response.extend_from_slice(request.as_bytes());
            return response;
        }
    };
    response.into_bytes()
}

/// Starts a server on a free port that answers every request with a canned response.
fn start_http_server() -> u16 {
    let listener = TcpListener::bind("127.0.0.1:0").unwrap();
    let port = listener.local_addr().unwrap().port();
    thread::spawn(move || {
        for stream in listener.incoming() {
            let Ok(mut stream) = stream else { continue };
            thread::spawn(move || {
                let request = read_request(&mut stream);
                let _ = stream.write_all(&canned_response(&request, port));
            });
        }
    });
    port
}

fn run_http(source: &str) -> String {
    let port = start_http_server().to_string();
    let program = format!("{PORT}base = \"http://127.0.0.1:\" + convert(port, \"text\")\n{source}");
    let outcome = run_full(&program, "", &[&port]);
    assert_eq!(
        outcome.stderr, "",
        "program failed; output so far:\n{}",
        outcome.stdout
    );
    outcome.stdout.replace(&port, "PORT")
}

#[test]
fn http_get_reads_responses() {
    let source = r#"r = http_get(base + "/plain")
print(r["status"], r["body"], r["headers"]["content-type"], r["headers"]["x-multi"], length(r))
print(keys(r["headers"]))
print(http_get(base + "/chunked")["body"])
r = (base + "/close").http_get()
print(r["status"], r["body"], r["headers"])
r = http_get(base + "/missing")
print(r["status"], r["body"])
r = http_get(base + "/continue")
print(r["status"], r["body"])
r = http_get(base + "/nocontent")
print(r["status"], r["body"] == "", r["headers"])
print(http_get(base + "/utf8")["body"])
get = http_get
print(get(base + "/hops/0#fragment")["body"])
"#;
    assert_eq!(
        run_http(source),
        "200 hello! text/plain a, b 3\n[\"content-type\", \"x-multi\", \"content-length\"]\nWikipedia in \r\n\r\nchunks.\n\
200 read until close\n {\"server\": \"canned\"}\n404 no such page\n201 ok\n204 true {\"x-a\": \"1\"}\n\u{e9}\u{2603}\u{fffd}\narrived\n"
    );
}

#[test]
fn http_sends_method_headers_and_body() {
    let source = r#"r = http_get(base + "/echo?q=1", {"X-Token": "abc", "X-Count": 3, "accept": "text/html"})
print(r["body"])
print(http_post(base + "/echo", "name=é")["body"])
print(http_post(base + "/echo", "{}", {"content-type": "application/json"})["body"])
print(http_request("put", base + "/echo")["body"])
print(http_request("DELETE", base + "/echo", {}, "gone")["body"])
print(http_request("options", base + "/echo", none)["body"])
r = http_request("head", base + "/plain")
print(r["status"], r["body"] == "", r["headers"]["content-length"])
print(http_get(base + "?x")["body"])
"#;
    let expected = "GET /echo?q=1 HTTP/1.1\r\nHost: 127.0.0.1:PORT\r\nUser-Agent: xe\r\nConnection: close\r\nX-Token: abc\r\nX-Count: 3\r\naccept: text/html\r\n\r\n\n\
POST /echo HTTP/1.1\r\nHost: 127.0.0.1:PORT\r\nUser-Agent: xe\r\nAccept: */*\r\nConnection: close\r\nContent-Length: 7\r\nContent-Type: text/plain; charset=utf-8\r\n\r\nname=é\n\
POST /echo HTTP/1.1\r\nHost: 127.0.0.1:PORT\r\nUser-Agent: xe\r\nAccept: */*\r\nConnection: close\r\nContent-Length: 2\r\ncontent-type: application/json\r\n\r\n{}\n\
PUT /echo HTTP/1.1\r\nHost: 127.0.0.1:PORT\r\nUser-Agent: xe\r\nAccept: */*\r\nConnection: close\r\nContent-Length: 0\r\n\r\n\n\
DELETE /echo HTTP/1.1\r\nHost: 127.0.0.1:PORT\r\nUser-Agent: xe\r\nAccept: */*\r\nConnection: close\r\nContent-Length: 4\r\n\r\ngone\n\
OPTIONS /echo HTTP/1.1\r\nHost: 127.0.0.1:PORT\r\nUser-Agent: xe\r\nAccept: */*\r\nConnection: close\r\n\r\n\n\
200 true 6\n\
GET /?x HTTP/1.1\r\nHost: 127.0.0.1:PORT\r\nUser-Agent: xe\r\nAccept: */*\r\nConnection: close\r\n\r\n\n";
    assert_eq!(run_http(source), expected);
}

#[test]
fn http_follows_redirects() {
    let source = r#"r = http_post(base + "/see-other", "data")
print(r["status"], r["body"])
print(http_post(base + "/found", "data")["body"])
print(http_post(base + "/temporary", "kept", {"X-Keep": "yes"})["body"])
print(http_request("PUT", base + "/found", {}, "put body")["body"])
print(http_get(base + "/absolute", {"Authorization": "secret", "X-Other": "kept"})["body"])
r = http_get(base + "/no-location")
print(r["status"], r["body"])
print(http_get(base + "/hops/10")["body"])
try:
    http_get(base + "/hops/11")
catch err:
    print(err)
"#;
    let expected = "200 GET /echo?from=303 HTTP/1.1\r\nHost: 127.0.0.1:PORT\r\nUser-Agent: xe\r\nAccept: */*\r\nConnection: close\r\n\r\n\n\
GET /echo HTTP/1.1\r\nHost: 127.0.0.1:PORT\r\nUser-Agent: xe\r\nAccept: */*\r\nConnection: close\r\n\r\n\n\
POST /echo HTTP/1.1\r\nHost: 127.0.0.1:PORT\r\nUser-Agent: xe\r\nAccept: */*\r\nConnection: close\r\nContent-Length: 4\r\nX-Keep: yes\r\nContent-Type: text/plain; charset=utf-8\r\n\r\nkept\n\
PUT /echo HTTP/1.1\r\nHost: 127.0.0.1:PORT\r\nUser-Agent: xe\r\nAccept: */*\r\nConnection: close\r\nContent-Length: 8\r\n\r\nput body\n\
GET /echo HTTP/1.1\r\nHost: localhost:PORT\r\nUser-Agent: xe\r\nAccept: */*\r\nConnection: close\r\nX-Other: kept\r\n\r\n\n\
302 stay\narrived\n\
too many redirects (more than 10) for \"http://127.0.0.1:PORT/hops/11\"\n";
    assert_eq!(run_http(source), expected);
}

#[test]
fn http_errors() {
    let closed_port = free_port();
    let source = format!(
        r#"fun get_with(headers):
    return http_get(base + "/plain", headers)

urls = ["ftp://example.com/", "HTTPS-ish://x", "example.com", "http://", "http://user:pw@example.com/", "http://user:secret@exa mple.com/", "http://example.com:99999/", "http://[::1/", "http://exa mple.com/", base + "/garbage", base + "/short", base + "/bad-chunk", base + "/huge-chunk", "http://127.0.0.1:{closed_port}/"]
for url in urls:
    try:
        http_get(url)
    catch err:
        print(err)
for headers in [[1], {{1: "x"}}, {{"Bad Name": "x"}}, {{"@/etc/passwd": "x"}}, {{"X(1)": "x"}}, {{"X": "a\r\nInjected: 1"}}, {{"X": "a" + chr(0) + "b"}}]:
    try:
        get_with(headers)
    catch err:
        print(err)
try:
    http_request("GE T", base)
catch err:
    print(err)
"#
    );
    let output = run_http(&source);
    let lines: Vec<&str> = output.lines().collect();
    assert_eq!(
        lines[..13],
        [
            "unsupported URL scheme \"ftp\"; use http or https",
            "unsupported URL scheme \"https-ish\"; use http or https",
            "invalid URL \"example.com\"",
            "invalid URL \"http://\"",
            "user names and passwords in URLs are not supported: \"http://***@example.com/\"",
            "invalid URL \"http://***@exa mple.com/\"",
            "invalid URL \"http://example.com:99999/\"",
            "invalid URL \"http://[::1/\"",
            "invalid URL \"http://exa mple.com/\"",
            "malformed HTTP response from 127.0.0.1:PORT: unexpected status line \"SOMETHING ELSE\"",
            "malformed HTTP response from 127.0.0.1:PORT: the response ended early",
            "malformed HTTP response from 127.0.0.1:PORT: invalid chunk size \"zz\"",
            "malformed HTTP response from 127.0.0.1:PORT: the response ended early",
        ]
    );
    assert!(
        lines[13].starts_with(&format!("cannot connect to 127.0.0.1:{closed_port}: ")),
        "{}",
        lines[13]
    );
    assert_eq!(
        lines[14..],
        [
            "HTTP headers must be a map of text to values, got list",
            "HTTP header names must be text, got number",
            "invalid HTTP header name \"Bad Name\"",
            "invalid HTTP header name \"@/etc/passwd\"",
            "invalid HTTP header name \"X(1)\"",
            "the value of HTTP header \"X\" must not contain a line break",
            "the value of HTTP header \"X\" must not contain a NUL character",
            "invalid HTTP method \"GE T\"",
        ]
    );
}

#[test]
fn https_without_a_server_fails_cleanly() {
    let port = free_port();
    let source =
        format!("try:\n    http_get(\"https://127.0.0.1:{port}/\")\ncatch err:\n    print(err)\n");
    let output = output_of(&source);
    let curl_exists = std::process::Command::new("curl")
        .arg("--version")
        .output()
        .is_ok();
    if curl_exists {
        assert!(
            output.starts_with(&format!(
                "request to https://127.0.0.1:{port}/ failed: curl: (7)"
            )),
            "{output}"
        );
    } else {
        assert_eq!(
            output,
            "https requests need the 'curl' program, which was not found\n"
        );
    }
}

#[test]
fn a_server_answers_several_clients_at_once() {
    let port = free_port();
    let source = r#"port = convert(args()[0], "number")
server = tcp_listen(port)
gate = channel()
fun answer(connection):
    line = tcp_receive_line(connection)
    send(gate, line)
    tcp_receive_line(connection)
    tcp_send(connection, f"bye {line}\n")
    tcp_close(connection)
fun serve(clients):
    for _ in range(clients):
        spawn(answer, tcp_accept(server))
fun ask(name):
    connection = tcp_connect("127.0.0.1", port)
    tcp_send(connection, name + "\n")
    receive(open)
    tcp_send(connection, "now\n")
    reply = tcp_receive_line(connection)
    tcp_close(connection)
    return reply
open = channel()
spawn(serve, 3)
asking = [spawn(ask, name) for name in ["a", "b", "c"]]
print(sorted([receive(gate) for _ in range(3)]))
for _ in range(3):
    send(open, true)
print(wait(asking))
"#;
    let outcome = run_full(source, "", &[&port.to_string()]);
    assert_eq!(outcome.stdout, "[\"a\", \"b\", \"c\"]\n[\"bye a\", \"bye b\", \"bye c\"]\n");
}

#[test]
fn http_serve_routes_requests_and_builds_responses() {
    let port = free_port();
    let source = r#"port = convert(args()[0], "number")
visits = 0
site = path_join(args()[1], "site")
make_dir(site)
write_file(path_join(site, "index.html"), "<p>file</p>")
write_file(path_join(args()[1], "secret.txt"), "secret")
fun home(request):
    global visits
    visits += 1
    return f"visit {visits}"
fun greet(request):
    return {"hello": request["params"]["name"], "query": request["query"]}
fun make(request):
    return {"status": 201, "headers": {"X-Tag": ["a", "b"]}, "body": from_json(request["body"])}
fun page(request):
    return {"status": 200, "headers": {"Content-Type": "text/html"}, "body": html_escape(request["query"]["q"])}
routes = {
    "GET /": home,
    "GET /hello/{name}": greet,
    "GET /hello/me": lambda request: "me",
    "POST /make": make,
    "GET /page": page,
    "GET /site/{path...}": lambda request: {"status": 200, "file": path_join(site, request["params"]["path"])},
    "GET /fails": lambda request: [][3],
    "GET /splits": lambda request: {"status": 200, "headers": {"X": request["query"]["v"]}},
    "GET /none": lambda request: none,
    "GET /health": lambda request: {"status": "ok"},
    "POST /form": lambda request: request["form"],
    "/any": lambda request: request["method"],
}
spawn(lambda: http_serve(port, routes))
while true:
    try:
        tcp_close(tcp_connect("127.0.0.1", port))
        break
    catch e:
        sleep(0.02)
base = f"http://127.0.0.1:{port}"
fun show(response):
    print(response["status"], get(response["headers"], "content-type", ""), trim(response["body"]))
for path in ["/", "/", "/hello/A%20B?x=1&y=a+b", "/hello/me", "/hello/", "/page?q=%3Cb%3E", "/site/index.html", "/site/none.css", "/site/%2e%2e/secret.txt", "/site/..%5csecret.txt", "/site//site/index.html", "/site/%2fsite/index.html", "/site/a%5cb", "/fails", "/splits?v=a%0d%0ab", "/none", "/health", "/any", "/make", "/zz", "/%zz"]:
    write(path, "")
    show(http_get(base + path))
made = http_post(base + "/make", "[1, 2]")
print(made["headers"]["x-tag"])
show(made)
show(http_post(base + "/form", "a=1%262&b=", {"Content-Type": "application/x-www-form-urlencoded"}))
show(http_request("HEAD", base + "/hello/me"))
fun raw(text):
    connection = tcp_connect("127.0.0.1", port)
    tcp_send(connection, text)
    line = tcp_receive_line(connection)
    tcp_close(connection)
    return line
post = "POST /make HTTP/1.1\r\nHost: x\r\n"
for text in ["GET / HTTP/1.1\r\n\r\n", "junk\r\n\r\n", "GET / HTTP/2.0\r\n\r\n", post + "Content-Length: 5\r\nTransfer-Encoding: chunked\r\n\r\n0\r\n\r\n", post + "Content-Length: 1\r\nContent-Length: 2\r\n\r\n12", post + "Content-Length: 99999999999\r\n\r\n", post + "Transfer-Encoding: chunked\r\n\r\n3\r\n[1]\r\n0\r\n\r\n", "GET / HTTP/1.1\r\nHost : x\r\n\r\n", "GET / HTTP/1.1\r\nHost: x\r\nA: " + "a" * 70000 + "\r\n\r\n"]:
    print(raw(text))
stuck = tcp_connect("127.0.0.1", port)
tcp_send(stuck, "GET / HT")
show(http_get(base + "/"))
exit(0)
"#;
    let folder = support::scratch_dir();
    let outcome = run_full(source, "", &[&port.to_string(), folder.to_str().unwrap()]);
    assert_eq!(outcome.code, 0, "{}", outcome.stderr);
    assert_eq!(
        outcome.stdout,
        r#"/ 200 text/plain; charset=utf-8 visit 1
/ 200 text/plain; charset=utf-8 visit 2
/hello/A%20B?x=1&y=a+b 200 application/json {"hello":"A B","query":{"x":"1","y":"a b"}}
/hello/me 200 text/plain; charset=utf-8 me
/hello/ 404 text/plain; charset=utf-8 404 Not Found
/page?q=%3Cb%3E 200 text/html; charset=utf-8 &lt;b&gt;
/site/index.html 200 text/html; charset=utf-8 <p>file</p>
/site/none.css 404 text/plain; charset=utf-8 404 Not Found
/site/%2e%2e/secret.txt 400 text/plain; charset=utf-8 400 Bad Request
/site/..%5csecret.txt 400 text/plain; charset=utf-8 400 Bad Request
/site//site/index.html 404 text/plain; charset=utf-8 404 Not Found
/site/%2fsite/index.html 400 text/plain; charset=utf-8 400 Bad Request
/site/a%5cb 400 text/plain; charset=utf-8 400 Bad Request
/fails 500 text/plain; charset=utf-8 500 Internal Server Error
/splits?v=a%0d%0ab 500 text/plain; charset=utf-8 500 Internal Server Error
/none 204  
/health 200 application/json {"status":"ok"}
/any 200 text/plain; charset=utf-8 GET
/make 405 text/plain; charset=utf-8 405 Method Not Allowed
/zz 404 text/plain; charset=utf-8 404 Not Found
/%zz 400 text/plain; charset=utf-8 400 Bad Request
a, b
201 application/json [1,2]
200 application/json {"a":"1&2","b":""}
200 text/plain; charset=utf-8 
HTTP/1.1 400 Bad Request
HTTP/1.1 400 Bad Request
HTTP/1.1 505 HTTP Version Not Supported
HTTP/1.1 400 Bad Request
HTTP/1.1 400 Bad Request
HTTP/1.1 413 Content Too Large
HTTP/1.1 201 Created
HTTP/1.1 400 Bad Request
HTTP/1.1 431 Request Header Fields Too Large
200 text/plain; charset=utf-8 visit 3
"#
    );
    assert!(outcome.stderr.contains("list index 3 out of bounds"), "{}", outcome.stderr);
    assert!(outcome.stderr.contains("must not contain a line break"), "{}", outcome.stderr);
}

#[test]
fn closing_a_listener_stops_the_tasks_that_wait_for_it() {
    let port = free_port();
    let source = r#"server = tcp_listen(convert(args()[0], "number"))
fun accept():
    try:
        tcp_accept(server)
        return "accepted"
    catch IOError as e:
        return e
waiting = [spawn(accept) for _ in range(3)]
sleep(0.3)
tcp_close(server)
print(wait(waiting))
tcp_close(tcp_listen(convert(args()[0], "number")))
"#;
    let outcome = run_full(source, "", &[&port.to_string()]);
    let closed = "\"cannot accept a connection: the listener was closed\"";
    assert_eq!(outcome.stdout, format!("[{closed}, {closed}, {closed}]\n"), "{}", outcome.stderr);
    assert_eq!(outcome.code, 0, "{}", outcome.stderr);
}

#[test]
fn http_serve_rejects_bad_routes() {
    let source = r#"home = lambda request: "hi"
for wrong in [{"get /": home}, {"GET users": home}, {"/a/{x...}/b": home}, {"/{a}/{a}": home}, {"/{a}/{a...}": home}, {5: home}, {"/": 5}, 7]:
    try:
        http_serve(1, wrong)
    catch e:
        print(e)
"#;
    assert_eq!(
        output_of(source),
        r#""get /" is not a route; write it like "GET /users/{id}"
"GET users" is not a route; write it like "GET /users/{id}"
"/a/{x...}/b" is not a route; write it like "GET /users/{id}"
"/{a}/{a}" is not a route; write it like "GET /users/{id}"
"/{a}/{a...}" is not a route; write it like "GET /users/{id}"
5 is not a route; write it like "GET /users/{id}"
the route "/" needs a function, got number
http_serve() expected a map of routes or a function, got number
"#
    );
}

#[cfg(unix)]
#[test]
fn stopping_xe_run_stops_the_program() {
    let file = support::scratch_dir().join("input.xe");
    std::fs::write(&file, "print(\"ready\")\nsleep(60)\n").unwrap();
    let mut running = std::process::Command::new(env!("CARGO_BIN_EXE_xe"))
        .arg("run")
        .arg(&file)
        .stdout(std::process::Stdio::piped())
        .spawn()
        .unwrap();
    let mut output = BufReader::new(running.stdout.take().unwrap());
    let mut line = String::new();
    output.read_line(&mut line).unwrap();
    assert_eq!(line, "ready\n");
    let stopped = Instant::now();
    running.kill().unwrap();
    running.wait().unwrap();
    output.read_to_string(&mut line).unwrap();
    assert!(stopped.elapsed() < Duration::from_secs(20));
}
