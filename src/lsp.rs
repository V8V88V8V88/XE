use std::collections::{HashMap, HashSet};
use std::path::{Path, PathBuf};
use std::str::FromStr;
use std::time::Duration;

use lsp_server::{Connection, ErrorCode, Message, Notification, Response};
use lsp_types::notification::{
    DidChangeTextDocument, DidCloseTextDocument, DidOpenTextDocument, DidSaveTextDocument,
    Notification as _, PublishDiagnostics,
};
use lsp_types::{
    Diagnostic, DiagnosticSeverity, DidChangeTextDocumentParams, DidCloseTextDocumentParams,
    DidOpenTextDocumentParams, InitializeResult, Position, PublishDiagnosticsParams, Range,
    ServerCapabilities, ServerInfo, TextDocumentSyncCapability, TextDocumentSyncKind, Uri,
};

use crate::error::XeError;

const SETTLE: Duration = Duration::from_millis(150);

struct Document {
    uri: Uri,
    path: Option<PathBuf>,
    text: String,
}

#[derive(Default)]
struct Server {
    documents: HashMap<String, Document>,
    published: HashSet<String>,
    dirty: bool,
}

pub fn run() -> Result<(), String> {
    let (connection, io_threads) = Connection::stdio();
    let capabilities = ServerCapabilities {
        text_document_sync: Some(TextDocumentSyncCapability::Kind(TextDocumentSyncKind::FULL)),
        ..ServerCapabilities::default()
    };
    let result = InitializeResult {
        capabilities,
        server_info: Some(ServerInfo {
            name: "xe".to_string(),
            version: Some(env!("CARGO_PKG_VERSION").to_string()),
        }),
    };
    let result = serde_json::to_value(result).map_err(|e| e.to_string())?;
    let (id, _) = connection.initialize_start().map_err(|e| e.to_string())?;
    connection
        .initialize_finish(id, result)
        .map_err(|e| e.to_string())?;

    let mut server = Server::default();
    server.serve(&connection)?;
    drop(connection);
    io_threads.join().map_err(|e| e.to_string())
}

impl Server {
    fn serve(&mut self, connection: &Connection) -> Result<(), String> {
        loop {
            let message = if self.dirty {
                match connection.receiver.recv_timeout(SETTLE) {
                    Ok(message) => message,
                    Err(crossbeam_timeout) if crossbeam_timeout.is_timeout() => {
                        self.check_all(connection)?;
                        continue;
                    }
                    Err(_) => return Ok(()),
                }
            } else {
                match connection.receiver.recv() {
                    Ok(message) => message,
                    Err(_) => return Ok(()),
                }
            };
            match message {
                Message::Request(request) => {
                    if connection.handle_shutdown(&request).map_err(|e| e.to_string())? {
                        return Ok(());
                    }
                    let response = Response::new_err(
                        request.id,
                        ErrorCode::MethodNotFound as i32,
                        format!("xe lsp does not handle {}", request.method),
                    );
                    send(connection, Message::Response(response))?;
                }
                Message::Notification(notification) => self.notify(notification),
                Message::Response(_) => {}
            }
        }
    }

    fn notify(&mut self, notification: Notification) {
        match notification.method.as_str() {
            DidOpenTextDocument::METHOD => {
                if let Ok(params) = serde_json::from_value::<DidOpenTextDocumentParams>(notification.params) {
                    let document = params.text_document;
                    self.open(document.uri, document.text);
                }
            }
            DidChangeTextDocument::METHOD => {
                if let Ok(params) = serde_json::from_value::<DidChangeTextDocumentParams>(notification.params)
                    && let Some(change) = params.content_changes.into_iter().last()
                {
                    self.open(params.text_document.uri, change.text);
                }
            }
            DidCloseTextDocument::METHOD => {
                if let Ok(params) = serde_json::from_value::<DidCloseTextDocumentParams>(notification.params) {
                    self.documents.remove(params.text_document.uri.as_str());
                    self.dirty = true;
                }
            }
            DidSaveTextDocument::METHOD => self.dirty = true,
            _ => {}
        }
    }

    fn open(&mut self, uri: Uri, text: String) {
        let path = uri_to_path(&uri).map(|path| std::fs::canonicalize(&path).unwrap_or(path));
        self.documents.insert(uri.as_str().to_string(), Document { uri, path, text });
        self.dirty = true;
    }

    fn check_all(&mut self, connection: &Connection) -> Result<(), String> {
        self.dirty = false;
        let overlay: HashMap<PathBuf, String> = self
            .documents
            .values()
            .filter_map(|document| Some((document.path.clone()?, document.text.clone())))
            .collect();
        let by_path: HashMap<PathBuf, Uri> = self
            .documents
            .values()
            .filter_map(|document| Some((document.path.clone()?, document.uri.clone())))
            .collect();

        let mut found: HashMap<String, (Uri, Vec<Diagnostic>)> = HashMap::new();
        for document in self.documents.values() {
            found
                .entry(document.uri.as_str().to_string())
                .or_insert_with(|| (document.uri.clone(), Vec::new()));
            let Some(path) = &document.path else {
                continue;
            };
            let Some(error) = check(path, overlay.clone()) else {
                continue;
            };
            let target = error
                .span
                .as_ref()
                .and_then(|span| span.source_name.as_deref())
                .map(PathBuf::from)
                .unwrap_or_else(|| path.clone());
            let uri = match by_path.get(&target) {
                Some(uri) => uri.clone(),
                None => match path_to_uri(&target) {
                    Some(uri) => uri,
                    None => continue,
                },
            };
            let text = overlay
                .get(&target)
                .cloned()
                .or_else(|| std::fs::read_to_string(&target).ok())
                .unwrap_or_default();
            let diagnostic = diagnostic(&error, &text);
            let entry = found
                .entry(uri.as_str().to_string())
                .or_insert_with(|| (uri.clone(), Vec::new()));
            if !entry.1.contains(&diagnostic) {
                entry.1.push(diagnostic);
            }
        }

        let stale: Vec<String> = self.published.iter().filter(|uri| !found.contains_key(*uri)).cloned().collect();
        for uri in stale {
            if let Ok(parsed) = Uri::from_str(&uri) {
                publish(connection, parsed, Vec::new())?;
            }
        }
        self.published.clear();
        for (key, (uri, diagnostics)) in found {
            if !diagnostics.is_empty() {
                self.published.insert(key);
            }
            publish(connection, uri, diagnostics)?;
        }
        Ok(())
    }
}

fn check(path: &Path, overlay: HashMap<PathBuf, String>) -> Option<XeError> {
    let path = path.to_path_buf();
    std::thread::Builder::new()
        .stack_size(256 * 1024 * 1024)
        .spawn(move || crate::compiler::check_path(&path, overlay).err())
        .ok()?
        .join()
        .ok()
        .flatten()
}

fn diagnostic(error: &XeError, text: &str) -> Diagnostic {
    let range = match &error.span {
        Some(span) => token_range(text, span.line.saturating_sub(1), span.column.saturating_sub(1)),
        None => Range::new(Position::new(0, 0), Position::new(0, utf16_len(text.lines().next().unwrap_or("")))),
    };
    Diagnostic {
        range,
        severity: Some(DiagnosticSeverity::ERROR),
        source: Some("xe".to_string()),
        message: error.message.clone(),
        ..Diagnostic::default()
    }
}

fn token_range(text: &str, line: usize, column: usize) -> Range {
    let Some(content) = text.lines().nth(line) else {
        let last = text.lines().count().saturating_sub(1);
        let end = utf16_len(text.lines().last().unwrap_or(""));
        return Range::new(Position::new(last as u32, end), Position::new(last as u32, end));
    };
    let chars: Vec<char> = content.chars().collect();
    let start = column.min(chars.len());
    let word = |c: &char| c.is_alphanumeric() || *c == '_';
    let mut end = start;
    if chars.get(start).is_some_and(word) {
        while chars.get(end).is_some_and(word) {
            end += 1;
        }
    } else if start < chars.len() {
        end = start + 1;
    }
    let units = |count: usize| chars[..count].iter().map(|c| c.len_utf16() as u32).sum::<u32>();
    let (start_units, end_units) = if start == end && start == chars.len() && start > 0 {
        (units(start - 1), units(start))
    } else {
        (units(start), units(end))
    };
    Range::new(Position::new(line as u32, start_units), Position::new(line as u32, end_units))
}

fn utf16_len(text: &str) -> u32 {
    text.chars().map(|c| c.len_utf16() as u32).sum()
}

fn publish(connection: &Connection, uri: Uri, diagnostics: Vec<Diagnostic>) -> Result<(), String> {
    let params = PublishDiagnosticsParams {
        uri,
        diagnostics,
        version: None,
    };
    let params = serde_json::to_value(params).map_err(|e| e.to_string())?;
    send(
        connection,
        Message::Notification(Notification::new(PublishDiagnostics::METHOD.to_string(), params)),
    )
}

fn send(connection: &Connection, message: Message) -> Result<(), String> {
    connection.sender.send(message).map_err(|e| e.to_string())
}

fn uri_to_path(uri: &Uri) -> Option<PathBuf> {
    let rest = uri.as_str().strip_prefix("file://")?;
    let rest = rest.strip_prefix("localhost").unwrap_or(rest);
    let decoded = percent_decode(rest)?;
    if cfg!(windows) {
        let trimmed = decoded.strip_prefix('/').unwrap_or(&decoded);
        Some(PathBuf::from(trimmed.replace('/', "\\")))
    } else {
        Some(PathBuf::from(decoded))
    }
}

fn path_to_uri(path: &Path) -> Option<Uri> {
    let text = path.to_str()?;
    let text = text.strip_prefix(r"\\?\").unwrap_or(text).replace('\\', "/");
    let mut encoded = String::from("file://");
    if !text.starts_with('/') {
        encoded.push('/');
    }
    for byte in text.bytes() {
        if byte.is_ascii_alphanumeric() || b"-._~/:".contains(&byte) {
            encoded.push(byte as char);
        } else {
            encoded.push_str(&format!("%{byte:02X}"));
        }
    }
    Uri::from_str(&encoded).ok()
}

fn percent_decode(text: &str) -> Option<String> {
    let bytes = text.as_bytes();
    let mut out = Vec::with_capacity(bytes.len());
    let mut i = 0;
    while i < bytes.len() {
        if bytes[i] == b'%' {
            let hex = std::str::from_utf8(bytes.get(i + 1..i + 3)?).ok()?;
            out.push(u8::from_str_radix(hex, 16).ok()?);
            i += 3;
        } else {
            out.push(bytes[i]);
            i += 1;
        }
    }
    String::from_utf8(out).ok()
}
