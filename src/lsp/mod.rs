use std::collections::{HashMap, HashSet};
use std::path::{Path, PathBuf};
use std::str::FromStr;
use std::time::{Duration, Instant, SystemTime};

mod analysis;
mod bindings;
mod symbols;

use lsp_server::{Connection, ErrorCode, Message, Notification, Request, Response};
use lsp_types::notification::{
    DidChangeTextDocument, DidCloseTextDocument, DidOpenTextDocument, DidSaveTextDocument, Notification as _,
    PublishDiagnostics,
};
use lsp_types::request::{
    CodeActionRequest, CodeLensRequest, Completion, DocumentHighlightRequest, DocumentSymbolRequest, Formatting,
    GotoDefinition, HoverRequest, InlayHintRequest, PrepareRenameRequest, References, Rename, Request as _,
    SignatureHelpRequest, WorkspaceSymbolRequest,
};
use lsp_types::{
    CodeAction, CodeActionKind, CodeActionOrCommand, CodeActionParams, CodeActionProviderCapability, CodeLens,
    CodeLensOptions, CodeLensParams, Command, CompletionItem, CompletionItemKind, CompletionOptions, CompletionParams,
    CompletionResponse, Diagnostic, DiagnosticSeverity, DiagnosticTag, DidChangeTextDocumentParams,
    DidCloseTextDocumentParams, DidOpenTextDocumentParams, DocumentFormattingParams, DocumentHighlight,
    DocumentHighlightKind, DocumentHighlightParams, DocumentSymbol, DocumentSymbolParams, DocumentSymbolResponse,
    Documentation, GotoDefinitionParams, GotoDefinitionResponse, Hover, HoverContents, HoverParams,
    HoverProviderCapability, InitializeParams, InitializeResult, InlayHint, InlayHintKind, InlayHintLabel,
    InlayHintParams, InsertTextFormat, Location, MarkupContent, MarkupKind, OneOf, ParameterInformation,
    ParameterLabel, Position, PrepareRenameResponse, PublishDiagnosticsParams, Range, ReferenceParams, RenameOptions,
    RenameParams, ServerCapabilities, ServerInfo, SignatureHelp, SignatureHelpOptions, SignatureHelpParams,
    SignatureInformation, SymbolKind, TextDocumentPositionParams, TextDocumentSyncCapability, TextDocumentSyncKind,
    TextEdit, Uri, WorkspaceEdit, WorkspaceSymbol, WorkspaceSymbolParams, WorkspaceSymbolResponse,
};
use serde_json::{Value, json};

use analysis::{FileTypes, Occurrence};
use symbols::{Kind, Outline, Symbol, Workspace};

use crate::ast::PlainType;
use crate::builtins::Builtin;
use crate::error::{XeError, XeErrorKind};

const SETTLE: Duration = Duration::from_millis(150);
const FILE_LIMIT: usize = 2000;

struct Document {
    uri: Uri,
    path: Option<PathBuf>,
    text: String,
}

#[derive(Default)]
struct Server {
    documents: HashMap<String, Document>,
    published: HashSet<String>,
    outlines: HashMap<PathBuf, Outline>,
    types: HashMap<PathBuf, FileTypes>,
    index: HashMap<PathBuf, (SystemTime, Outline)>,
    files: Option<(Instant, Vec<PathBuf>)>,
    root: Option<PathBuf>,
    snippets: bool,
    dirty: bool,
}

pub fn run() -> Result<(), String> {
    let (connection, io_threads) = Connection::stdio();
    let capabilities = ServerCapabilities {
        text_document_sync: Some(TextDocumentSyncCapability::Kind(TextDocumentSyncKind::FULL)),
        hover_provider: Some(HoverProviderCapability::Simple(true)),
        definition_provider: Some(OneOf::Left(true)),
        completion_provider: Some(CompletionOptions {
            trigger_characters: Some(vec![".".to_string()]),
            ..CompletionOptions::default()
        }),
        signature_help_provider: Some(SignatureHelpOptions {
            trigger_characters: Some(vec!["(".to_string(), ",".to_string()]),
            retrigger_characters: None,
            work_done_progress_options: Default::default(),
        }),
        references_provider: Some(OneOf::Left(true)),
        rename_provider: Some(OneOf::Right(RenameOptions {
            prepare_provider: Some(true),
            work_done_progress_options: Default::default(),
        })),
        document_highlight_provider: Some(OneOf::Left(true)),
        document_symbol_provider: Some(OneOf::Left(true)),
        workspace_symbol_provider: Some(OneOf::Left(true)),
        document_formatting_provider: Some(OneOf::Left(true)),
        code_action_provider: Some(CodeActionProviderCapability::Simple(true)),
        inlay_hint_provider: Some(OneOf::Left(true)),
        code_lens_provider: Some(CodeLensOptions {
            resolve_provider: Some(false),
        }),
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
    let (id, params) = connection.initialize_start().map_err(|e| e.to_string())?;
    connection
        .initialize_finish(id, result)
        .map_err(|e| e.to_string())?;

    let mut server = Server::default();
    if let Ok(params) = serde_json::from_value::<InitializeParams>(params) {
        server.snippets = params
            .capabilities
            .text_document
            .as_ref()
            .and_then(|t| t.completion.as_ref())
            .and_then(|c| c.completion_item.as_ref())
            .and_then(|i| i.snippet_support)
            .unwrap_or(false);
        #[allow(deprecated)]
        let root = params
            .workspace_folders
            .as_ref()
            .and_then(|folders| folders.first())
            .map(|folder| folder.uri.clone())
            .or(params.root_uri);
        server.root = root.as_ref().and_then(uri_to_path);
    }
    server.serve(&connection)?;
    drop(connection);
    io_threads.join().map_err(|e| e.to_string())
}

type Located = (PathBuf, Outline, usize, symbols::Cursor);

impl Server {
    fn serve(&mut self, connection: &Connection) -> Result<(), String> {
        loop {
            let message = if self.dirty {
                match connection.receiver.recv_timeout(SETTLE) {
                    Ok(message) => message,
                    Err(timeout) if timeout.is_timeout() => {
                        let checked = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| self.check_all(connection)));
                        match checked {
                            Ok(result) => result?,
                            Err(_) => self.dirty = false,
                        }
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
                    let id = request.id.clone();
                    let method = request.method.clone();
                    let response = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| self.answer(request)))
                        .unwrap_or_else(|_| {
                            Response::new_err(id, ErrorCode::InternalError as i32, format!("xe lsp failed to answer {method}"))
                        });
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
            DidSaveTextDocument::METHOD => {
                self.files = None;
                self.dirty = true;
            }
            _ => {}
        }
    }

    fn answer(&mut self, request: Request) -> Response {
        let id = request.id.clone();
        let params = request.params;
        let result = match request.method.as_str() {
            HoverRequest::METHOD => serde_json::from_value::<HoverParams>(params).ok()
                .map(|p| serde_json::to_value(self.hover(p.text_document_position_params))),
            GotoDefinition::METHOD => serde_json::from_value::<GotoDefinitionParams>(params).ok()
                .map(|p| serde_json::to_value(self.definition(p.text_document_position_params))),
            Completion::METHOD => {
                serde_json::from_value::<CompletionParams>(params).ok().map(|p| serde_json::to_value(self.completion(p.text_document_position)))
            }
            SignatureHelpRequest::METHOD => serde_json::from_value::<SignatureHelpParams>(params).ok()
                .map(|p| serde_json::to_value(self.signature_help(p.text_document_position_params))),
            References::METHOD => serde_json::from_value::<ReferenceParams>(params).ok().map(|p| {
                serde_json::to_value(self.references(p.text_document_position, p.context.include_declaration))
            }),
            PrepareRenameRequest::METHOD => match serde_json::from_value::<TextDocumentPositionParams>(params).ok() {
                Some(p) => match self.prepare_rename(p) {
                    Ok(range) => Some(serde_json::to_value(range)),
                    Err(message) => return Response::new_err(id, ErrorCode::RequestFailed as i32, message),
                },
                None => None,
            },
            Rename::METHOD => match serde_json::from_value::<RenameParams>(params).ok() {
                Some(p) => match self.rename(p.text_document_position, &p.new_name) {
                    Ok(edit) => Some(serde_json::to_value(edit)),
                    Err(message) => return Response::new_err(id, ErrorCode::RequestFailed as i32, message),
                },
                None => None,
            },
            DocumentHighlightRequest::METHOD => serde_json::from_value::<DocumentHighlightParams>(params).ok()
                .map(|p| serde_json::to_value(self.highlight(p.text_document_position_params))),
            DocumentSymbolRequest::METHOD => serde_json::from_value::<DocumentSymbolParams>(params).ok()
                .map(|p| serde_json::to_value(self.document_symbols(&p.text_document.uri))),
            WorkspaceSymbolRequest::METHOD => {
                serde_json::from_value::<WorkspaceSymbolParams>(params).ok().map(|p| serde_json::to_value(self.workspace_symbols(&p.query)))
            }
            Formatting::METHOD => serde_json::from_value::<DocumentFormattingParams>(params).ok()
                .map(|p| serde_json::to_value(self.format(&p.text_document.uri))),
            CodeActionRequest::METHOD => {
                serde_json::from_value::<CodeActionParams>(params).ok().map(|p| serde_json::to_value(self.code_actions(p)))
            }
            InlayHintRequest::METHOD => serde_json::from_value::<InlayHintParams>(params).ok()
                .map(|p| serde_json::to_value(self.inlay_hints(&p.text_document.uri, p.range))),
            CodeLensRequest::METHOD => {
                serde_json::from_value::<CodeLensParams>(params).ok().map(|p| serde_json::to_value(self.code_lenses(&p.text_document.uri)))
            }
            _ => {
                return Response::new_err(
                    id,
                    ErrorCode::MethodNotFound as i32,
                    format!("xe lsp does not handle {}", request.method),
                );
            }
        };
        match result {
            Some(Ok(value)) => Response::new_ok(id, value),
            _ => Response::new_err(id, ErrorCode::InvalidParams as i32, "could not read the request".to_string()),
        }
    }

    fn document(&self, uri: &Uri) -> Option<&Document> {
        self.documents.get(uri.as_str())
    }

    fn outline_for(&mut self, path: &Path, text: &str) -> Outline {
        match symbols::outline(text) {
            Some(outline) => {
                self.outlines.insert(path.to_path_buf(), outline.clone());
                outline
            }
            None => Outline {
                stale: true,
                ..self.outlines.get(path).cloned().unwrap_or_default()
            },
        }
    }

    fn locate(&mut self, position: &TextDocumentPositionParams) -> Option<Located> {
        let document = self.document(&position.text_document.uri)?;
        let path = document.path.clone()?;
        let text = document.text.clone();
        let line = position.position.line as usize;
        let content = text.lines().nth(line).unwrap_or("");
        let column = char_column(content, position.position.character);
        let cursor = symbols::cursor(content, column);
        let outline = self.outline_for(&path, &text);
        Some((path, outline, line, cursor))
    }

    fn read(&self, path: &Path) -> Option<String> {
        let canonical = std::fs::canonicalize(path).ok();
        self.documents
            .values()
            .find(|d| d.path.as_deref() == Some(path) || (canonical.is_some() && d.path == canonical))
            .map(|d| d.text.clone())
            .or_else(|| std::fs::read_to_string(path).ok())
    }

    fn with_workspace<T>(&self, run: impl FnOnce(&Workspace) -> T) -> T {
        let read = |path: &Path| self.read(path);
        let cached = |path: &Path| -> Option<Outline> {
            let canonical = std::fs::canonicalize(path).unwrap_or_else(|_| path.to_path_buf());
            self.outlines
                .get(&canonical)
                .cloned()
                .or_else(|| self.index.get(&canonical).map(|(_, o)| o.clone()))
        };
        run(&Workspace::new(&read, &cached))
    }

    fn uri_for(&self, path: &Path) -> Option<Uri> {
        let canonical = std::fs::canonicalize(path).unwrap_or_else(|_| path.to_path_buf());
        match self.documents.values().find(|d| d.path.as_ref() == Some(&canonical)) {
            Some(document) => Some(document.uri.clone()),
            None => path_to_uri(&canonical),
        }
    }

    fn text_of(&self, path: &Path) -> String {
        self.read(path).unwrap_or_default()
    }

    fn typed(&self, path: &Path, symbol: &Symbol) -> Option<(&FileTypes, Symbol)> {
        let types = self.types.get(path)?;
        Some((types, types.place(&self.text_of(path), symbol)?))
    }

    fn range_in(&self, path: &Path, line: usize, column: usize, length: usize) -> Range {
        let text = self.text_of(path);
        let content = text.lines().nth(line).unwrap_or("");
        let start = utf16_column(content, column);
        let end = utf16_column(content, column + length);
        Range::new(Position::new(line as u32, start), Position::new(line as u32, end))
    }

    fn root_for(&self, path: &Path) -> PathBuf {
        match &self.root {
            Some(root) if path.starts_with(root) => root.clone(),
            _ => path.parent().map(Path::to_path_buf).unwrap_or_default(),
        }
    }

    fn files(&mut self, path: &Path) -> Vec<PathBuf> {
        let root = self.root_for(path);
        let fresh = self
            .files
            .as_ref()
            .is_some_and(|(at, files)| at.elapsed() < Duration::from_secs(10) && files.iter().any(|f| f.starts_with(&root)));
        if !fresh {
            self.files = Some((Instant::now(), analysis::workspace_files(&root, FILE_LIMIT)));
        }
        let mut files: Vec<PathBuf> = self
            .files
            .as_ref()
            .map(|(_, files)| files.iter().filter(|f| f.starts_with(&root)).cloned().collect())
            .unwrap_or_default();
        for document in self.documents.values() {
            if let Some(open) = &document.path
                && !files.contains(open)
            {
                files.push(open.clone());
            }
        }
        files
    }

    fn indexed(&mut self, path: &Path) -> Vec<(PathBuf, Outline)> {
        let files = self.files(path);
        let mut found = Vec::new();
        for file in files {
            if let Some(document) = self.documents.values().find(|d| d.path.as_ref() == Some(&file)) {
                let text = document.text.clone();
                found.push((file.clone(), self.outline_for(&file, &text)));
                continue;
            }
            let modified = std::fs::metadata(&file).and_then(|m| m.modified()).ok();
            if let (Some(modified), Some((seen, outline))) = (modified, self.index.get(&file))
                && *seen == modified
            {
                found.push((file, outline.clone()));
                continue;
            }
            let Some(outline) = std::fs::read_to_string(&file).ok().and_then(|text| symbols::outline(&text)) else {
                continue;
            };
            if let Some(modified) = modified {
                self.index.insert(file.clone(), (modified, outline.clone()));
            }
            found.push((file, outline));
        }
        found
    }

    fn hover(&mut self, position: TextDocumentPositionParams) -> Option<Hover> {
        let (path, outline, line, cursor) = self.locate(&position)?;
        let resolved = self.with_workspace(|w| w.resolve(&path, &outline, line, &cursor));
        let text = match resolved {
            Some((target, symbol)) => {
                let types = self.typed(&target, &symbol);
                let mut code = symbol.detail.clone();
                if let Some((types, symbol)) = &types {
                    if let Some(signature) = analysis::function_signature(types, symbol) {
                        code = signature;
                    } else if let Some(ty) = analysis::written_type(types, symbol)
                        .or_else(|| analysis::symbol_type(types, symbol).as_ref().and_then(analysis::shown))
                    {
                        code = match symbol.kind {
                            Kind::Parameter => format!("{}: {ty} (parameter)", symbol.name),
                            _ => format!("{}: {ty}", symbol.name),
                        };
                    }
                }
                let mut text = format!("```xe\n{code}\n```");
                if code != symbol.detail && matches!(symbol.kind, Kind::Variable | Kind::Const) {
                    text.push_str(&format!("\n\n`{}`", symbol.detail));
                }
                if !symbol.docs.is_empty() {
                    text.push_str("\n\n");
                    text.push_str(&symbol.docs);
                }
                text
            }
            None if cursor.receiver.is_none() => {
                let builtin = Builtin::from_name(&cursor.word)?;
                format!("```xe\n{}\n```\n\nBuilt-in function", symbols::builtin_signature(builtin))
            }
            None => return None,
        };
        let content = self.document(&position.text_document.uri)?.text.lines().nth(line)?.to_string();
        let start = utf16_column(&content, cursor.start);
        let end = start + utf16_len(&cursor.word);
        Some(Hover {
            contents: HoverContents::Markup(MarkupContent {
                kind: MarkupKind::Markdown,
                value: text,
            }),
            range: Some(Range::new(Position::new(line as u32, start), Position::new(line as u32, end))),
        })
    }

    fn definition(&mut self, position: TextDocumentPositionParams) -> Option<GotoDefinitionResponse> {
        let (path, outline, line, cursor) = self.locate(&position)?;
        let target = self.with_workspace(|w| w.definition(&path, &outline, line, &cursor))?;
        let uri = self.uri_for(&target.path)?;
        let range = self.range_in(&target.path, target.line, target.column, target.length);
        Some(GotoDefinitionResponse::Scalar(Location::new(uri, range)))
    }

    fn completion(&mut self, position: TextDocumentPositionParams) -> Option<CompletionResponse> {
        let (path, outline, line, cursor) = self.locate(&position)?;
        let suggestions = self.with_workspace(|w| w.completions(&path, &outline, line, &cursor));
        let mut items: Vec<CompletionItem> = suggestions
            .into_iter()
            .enumerate()
            .map(|(rank, s)| self.completion_item(s, rank))
            .collect();
        let in_type = self.in_type(&position, cursor.start);
        if in_type {
            items.extend(PlainType::ALL.iter().map(|(name, _)| CompletionItem {
                label: name.to_string(),
                kind: Some(CompletionItemKind::TYPE_PARAMETER),
                detail: Some("type".to_string()),
                sort_text: Some(format!("0{name}")),
                ..CompletionItem::default()
            }));
        }
        if !cursor.after_dot && !cursor.word.is_empty() {
            let prefix = cursor.word.to_lowercase();
            let visible: HashSet<String> = items.iter().map(|item| item.label.clone()).collect();
            let insert_at = analysis::import_insert_line(&outline);
            for (file, other) in self.indexed(&path) {
                if file == path {
                    continue;
                }
                let Some(segments) = analysis::import_segments(&path, &file) else {
                    continue;
                };
                for symbol in other.symbols.iter().filter(|s| s.is_top_level()) {
                    if !matches!(symbol.kind, Kind::Function | Kind::Struct | Kind::Enum | Kind::Const)
                        || visible.contains(&symbol.name)
                        || !symbol.name.to_lowercase().starts_with(&prefix)
                    {
                        continue;
                    }
                    let module = segments.join(".");
                    let mut item = self.completion_item(symbols::Suggestion::from_symbol(symbol), items.len());
                    item.detail = Some(format!("from {module} import {}", symbol.name));
                    item.label_details = Some(lsp_types::CompletionItemLabelDetails {
                        detail: None,
                        description: Some(module.clone()),
                    });
                    item.additional_text_edits = Some(vec![TextEdit::new(
                        Range::new(Position::new(insert_at as u32, 0), Position::new(insert_at as u32, 0)),
                        format!("from {module} import {}\n", symbol.name),
                    )]);
                    item.sort_text = Some(format!("z{}", symbol.name));
                    items.push(item);
                }
            }
        }
        if in_type {
            for item in &mut items {
                item.insert_text = None;
                item.insert_text_format = None;
            }
        }
        Some(CompletionResponse::Array(items))
    }

    fn in_type(&mut self, position: &TextDocumentPositionParams, start: usize) -> bool {
        let Some(document) = self.document(&position.text_document.uri) else {
            return false;
        };
        let line = document.text.lines().nth(position.position.line as usize).unwrap_or("");
        let before: String = line.chars().take(start).collect();
        let mut before = outside_item_types(before.trim());
        while let Some(options) = before.strip_suffix("or").filter(|options| options.ends_with(' ')) {
            before = without_item_types(options.trim_end());
            before = before.trim_end_matches(|c: char| c.is_alphanumeric() || c == '_' || c == '.').trim_end();
        }
        if before.ends_with("->") {
            return true;
        }
        let Some(before) = before.strip_suffix(':').map(str::trim_end) else {
            return false;
        };
        let word_start = before.rfind(|c: char| !(c.is_alphanumeric() || c == '_')).map_or(0, |at| at + 1);
        let (context, word) = before.split_at(word_start);
        let context = context.trim();
        !matches!(word, "" | "else" | "try" | "finally")
            && (context.is_empty() || context == "const" || (context.ends_with(['(', ',']) && in_parameters(context)))
    }

    fn completion_item(&self, suggestion: symbols::Suggestion, rank: usize) -> CompletionItem {
        let callable = matches!(suggestion.kind, Kind::Function | Kind::Method | Kind::Struct)
            || (suggestion.kind == Kind::Variant && !suggestion.params.is_empty());
        let mut item = CompletionItem {
            label: suggestion.name.clone(),
            kind: Some(if suggestion.keyword {
                CompletionItemKind::KEYWORD
            } else {
                completion_kind(suggestion.kind)
            }),
            detail: (!suggestion.detail.is_empty()).then(|| suggestion.detail.clone()),
            documentation: (!suggestion.docs.is_empty()).then(|| {
                Documentation::MarkupContent(MarkupContent {
                    kind: MarkupKind::Markdown,
                    value: suggestion.docs.clone(),
                })
            }),
            sort_text: Some(format!("{rank:05}")),
            ..CompletionItem::default()
        };
        if self.snippets && callable && !suggestion.keyword {
            let params: Vec<&String> = suggestion
                .params
                .iter()
                .filter(|p| !(suggestion.kind == Kind::Method && p.as_str() == "self"))
                .collect();
            let inside: Vec<String> = params
                .iter()
                .enumerate()
                .map(|(i, p)| format!("${{{}:{}}}", i + 1, p.replace(['$', '}', '\\'], "")))
                .collect();
            item.insert_text = Some(format!("{}({})$0", suggestion.name, inside.join(", ")));
            item.insert_text_format = Some(InsertTextFormat::SNIPPET);
        }
        item
    }

    fn signature_help(&mut self, position: TextDocumentPositionParams) -> Option<SignatureHelp> {
        let document = self.document(&position.text_document.uri)?;
        let path = document.path.clone()?;
        let text = document.text.clone();
        let line = position.position.line as usize;
        let content = text.lines().nth(line).unwrap_or("");
        let column = char_column(content, position.position.character);
        let call = analysis::call_at(&text, line, column)?;
        let outline = self.outline_for(&path, &text);
        let resolved = self.with_workspace(|w| w.resolve(&path, &outline, call.line, &call.cursor));
        let (label_name, params, returns, docs, variadic) = match resolved {
            Some((target, symbol)) => {
                let types = self.typed(&target, &symbol);
                let function = types.as_ref().and_then(|(types, placed)| types.functions.get(&placed.line));
                let skip_self = symbol.kind == Kind::Method || call.cursor.receiver.is_some();
                let params: Vec<String> = symbol
                    .params
                    .iter()
                    .enumerate()
                    .filter(|(_, p)| !(skip_self && p.as_str() == "self"))
                    .map(|(index, p)| {
                        let written = symbol.types.get(index).cloned().flatten();
                        match written.or_else(|| function.and_then(|f| f.shown_param(p))) {
                            Some(ty) => format!("{p}: {ty}"),
                            None => p.clone(),
                        }
                    })
                    .collect();
                if !matches!(symbol.kind, Kind::Function | Kind::Method | Kind::Struct | Kind::Variant) {
                    return None;
                }
                let returns = symbol.returns.clone().or_else(|| function.and_then(|f| f.shown_return()));
                let variadic = symbol.detail.contains('*');
                (symbol.name.clone(), params, returns, symbol.docs.clone(), variadic)
            }
            None => {
                let builtin = Builtin::from_name(&call.cursor.word)?;
                let (params, returns) = analysis::builtin_params(builtin);
                let variadic = params.last().is_some_and(|p| p == "...");
                (builtin.name().to_string(), params, Some(returns), String::new(), variadic)
            }
        };
        let mut label = format!("{label_name}(");
        let mut parameters = Vec::new();
        for (index, param) in params.iter().enumerate() {
            if index > 0 {
                label.push_str(", ");
            }
            let start = utf16_len(&label);
            label.push_str(param);
            parameters.push(ParameterInformation {
                label: ParameterLabel::LabelOffsets([start, utf16_len(&label)]),
                documentation: None,
            });
        }
        label.push(')');
        if let Some(returns) = returns {
            label.push_str(&format!(" -> {returns}"));
        }
        let last = params.len().saturating_sub(1);
        let active = if variadic { call.argument.min(last) } else { call.argument };
        Some(SignatureHelp {
            signatures: vec![SignatureInformation {
                label,
                documentation: (!docs.is_empty()).then_some(Documentation::MarkupContent(MarkupContent {
                    kind: MarkupKind::Markdown,
                    value: docs,
                })),
                parameters: Some(parameters),
                active_parameter: Some(active as u32),
            }],
            active_signature: Some(0),
            active_parameter: Some(active as u32),
        })
    }

    fn target(&mut self, position: &TextDocumentPositionParams) -> Option<(PathBuf, (PathBuf, Symbol))> {
        let (path, outline, line, cursor) = self.locate(position)?;
        let target = self.with_workspace(|w| w.resolve_with(&path, &outline, line, &cursor, true))?;
        Some((path, target))
    }

    fn occurrences(&mut self, path: &Path, target: &(PathBuf, Symbol)) -> Vec<(PathBuf, Occurrence)> {
        let files = if target.1.scope.is_some() && target.1.kind != Kind::Parameter {
            vec![path.to_path_buf()]
        } else {
            let mut files = self.files(path);
            if !files.contains(&target.0) {
                files.push(target.0.clone());
            }
            files
        };
        let texts: Vec<(PathBuf, String)> = files.into_iter().map(|f| (f.clone(), self.text_of(&f))).collect();
        self.with_workspace(|w| {
            texts
                .iter()
                .flat_map(|(file, text)| {
                    analysis::occurrences_in(w, file, text, target)
                        .into_iter()
                        .map(|o| (file.clone(), o))
                        .collect::<Vec<_>>()
                })
                .collect()
        })
    }

    fn references(&mut self, position: TextDocumentPositionParams, declaration: bool) -> Option<Vec<Location>> {
        let (path, target) = self.target(&position)?;
        let found = self.occurrences(&path, &target);
        Some(
            found
                .into_iter()
                .filter(|(file, o)| declaration || !(file == &target.0 && o.line == target.1.line && o.column == target.1.column))
                .filter_map(|(file, o)| {
                    let uri = self.uri_for(&file)?;
                    Some(Location::new(uri, self.range_in(&file, o.line, o.column, o.length)))
                })
                .collect(),
        )
    }

    fn renamable(&mut self, position: &TextDocumentPositionParams) -> Result<(PathBuf, (PathBuf, Symbol)), String> {
        let found = self.target(position);
        let Some((path, target)) = found else {
            return Err("XE can only rename names defined in your own code".to_string());
        };
        if target.1.detail.starts_with("import ") && target.1.line == 0 && target.1.column == 0 {
            return Err("rename the module's file instead".to_string());
        }
        match symbols::language(&target.1.detail).filter(|_| target.1.is_top_level()) {
            Some("c") => {
                return Err(format!("'{}' is the name the C library uses, so it can't be renamed", target.1.name));
            }
            Some(_) if symbols::rust_code_uses(&self.text_of(&target.0), &target.1.name) => {
                let file = target.0.file_name().unwrap_or_default().display();
                return Err(format!("Rust code in '{file}' uses '{}' too, and XE can't rename it there", target.1.name));
            }
            _ => {}
        }
        if target.1.owner.is_some() {
            return Err("XE can't rename fields, methods or variants yet".to_string());
        }
        let line = position.position.line as usize;
        let text = self.text_of(&path);
        let content = text.lines().nth(line).unwrap_or("");
        let cursor = symbols::cursor(content, char_column(content, position.position.character));
        if cursor.word != target.1.name {
            return Err(format!("rename '{}' where it is defined", target.1.name));
        }
        Ok((path, target))
    }

    fn prepare_rename(&mut self, position: TextDocumentPositionParams) -> Result<PrepareRenameResponse, String> {
        let (path, _) = self.renamable(&position)?;
        let line = position.position.line as usize;
        let text = self.text_of(&path);
        let content = text.lines().nth(line).unwrap_or("");
        let cursor = symbols::cursor(content, char_column(content, position.position.character));
        let start = utf16_column(content, cursor.start);
        Ok(PrepareRenameResponse::RangeWithPlaceholder {
            range: Range::new(
                Position::new(line as u32, start),
                Position::new(line as u32, start + utf16_len(&cursor.word)),
            ),
            placeholder: cursor.word,
        })
    }

    #[allow(clippy::mutable_key_type)]
    fn rename(&mut self, position: TextDocumentPositionParams, new_name: &str) -> Result<WorkspaceEdit, String> {
        let valid = new_name.chars().next().is_some_and(|c| c.is_alphabetic() || c == '_')
            && new_name.chars().all(symbols::is_word)
            && !symbols::KEYWORDS.contains(&new_name)
            && !matches!(new_name, "fn" | "function");
        if !valid {
            return Err(format!("'{new_name}' is not a valid name"));
        }
        let (path, target) = self.renamable(&position)?;
        if new_name == target.1.name {
            return Ok(WorkspaceEdit::default());
        }
        if target.1.is_top_level() && target.1.kind == Kind::Function && [new_name, target.1.name.as_str()].contains(&"main") {
            return Err("XE runs a function named 'main' by itself, so renaming it would change your program".to_string());
        }
        let mut edits: HashMap<PathBuf, Vec<Occurrence>> = HashMap::new();
        for (file, o) in self.occurrences(&path, &target) {
            edits.entry(file).or_default().push(o);
        }
        let mut files = if target.1.scope.is_some() && target.1.kind != Kind::Parameter {
            Vec::new()
        } else {
            self.files(&path)
        };
        files.extend(edits.keys().filter(|file| !files.contains(file)).cloned().collect::<Vec<_>>());
        for file in &files {
            let text = self.text_of(file);
            if !text.contains(&target.1.name) {
                continue;
            }
            let name = file.file_name().unwrap_or_default().to_string_lossy().to_string();
            let Some(before) = symbols::outline(&text) else {
                return Err(format!("fix the syntax errors in {name} before renaming"));
            };
            if let Some(line) = self.with_workspace(|w| analysis::unclear_use(w, file, &before, &target)) {
                return Err(format!(
                    "XE can't tell whether '{}' on line {} of {name} is the same name, so it changed nothing",
                    target.1.name,
                    line + 1
                ));
            }
            let Some(found) = edits.get(file) else { continue };
            let taken = |word: &bindings::Word| word.name == new_name && word.role == bindings::Role::Member { called: true };
            if target.1.is_top_level()
                && matches!(target.1.kind, Kind::Function | Kind::Struct | Kind::Enum)
                && before.bindings.words.iter().any(taken)
            {
                return Err(format!("{name} already calls something else with '.{new_name}()', so XE changed nothing"));
            }
            let after = symbols::outline(&analysis::renamed(&text, found, new_name));
            if !after.is_some_and(|after| before.bindings.same_shape(&after.bindings)) {
                return Err(format!("'{new_name}' already means something else in {name}, so XE changed nothing"));
            }
        }
        let mut changes: HashMap<Uri, Vec<TextEdit>> = HashMap::new();
        for (file, found) in edits {
            let Some(uri) = self.uri_for(&file) else { continue };
            for o in found {
                let range = self.range_in(&file, o.line, o.column, o.length);
                changes.entry(uri.clone()).or_default().push(TextEdit::new(range, new_name.to_string()));
            }
        }
        Ok(WorkspaceEdit {
            changes: Some(changes),
            ..WorkspaceEdit::default()
        })
    }

    fn highlight(&mut self, position: TextDocumentPositionParams) -> Option<Vec<DocumentHighlight>> {
        let (path, target) = self.target(&position)?;
        let text = self.text_of(&path);
        let found = self.with_workspace(|w| analysis::occurrences_in(w, &path, &text, &target));
        Some(
            found
                .into_iter()
                .map(|o| DocumentHighlight {
                    range: self.range_in(&path, o.line, o.column, o.length),
                    kind: Some(if o.write {
                        DocumentHighlightKind::WRITE
                    } else {
                        DocumentHighlightKind::READ
                    }),
                })
                .collect(),
        )
    }

    fn symbol_tree(&self, path: &Path, outline: &Outline) -> Vec<DocumentSymbol> {
        let text = self.text_of(path);
        let lines: Vec<&str> = text.lines().collect();
        let make = |symbol: &Symbol, children: Option<Vec<DocumentSymbol>>| {
            let end_text = lines.get(symbol.end_line).copied().unwrap_or("");
            let name_line = lines.get(symbol.line).copied().unwrap_or("");
            let selection = Range::new(
                Position::new(symbol.line as u32, utf16_column(name_line, symbol.column)),
                Position::new(
                    symbol.line as u32,
                    utf16_column(name_line, symbol.column + symbol.name.chars().count()),
                ),
            );
            let range = Range::new(
                Position::new(symbol.line as u32, 0),
                Position::new(symbol.end_line.max(symbol.line) as u32, utf16_len(end_text).max(selection.end.character)),
            );
            #[allow(deprecated)]
            DocumentSymbol {
                name: symbol.name.clone(),
                detail: Some(symbol.detail.lines().next().unwrap_or("").to_string()),
                kind: symbol_kind(symbol.kind),
                tags: None,
                deprecated: None,
                range,
                selection_range: selection,
                children,
            }
        };
        outline
            .symbols
            .iter()
            .filter(|s| s.is_top_level() && s.kind != Kind::Parameter)
            .map(|symbol| {
                let children: Vec<DocumentSymbol> = outline
                    .symbols
                    .iter()
                    .filter(|child| {
                        child.owner.as_deref() == Some(symbol.name.as_str())
                            && matches!(symbol.kind, Kind::Struct | Kind::Enum)
                    })
                    .map(|child| make(child, None))
                    .collect();
                make(symbol, (!children.is_empty()).then_some(children))
            })
            .collect()
    }

    fn document_symbols(&mut self, uri: &Uri) -> Option<DocumentSymbolResponse> {
        let document = self.document(uri)?;
        let path = document.path.clone()?;
        let text = document.text.clone();
        let outline = self.outline_for(&path, &text);
        Some(DocumentSymbolResponse::Nested(self.symbol_tree(&path, &outline)))
    }

    fn workspace_symbols(&mut self, query: &str) -> Option<WorkspaceSymbolResponse> {
        let anchor = self
            .root
            .clone()
            .map(|root| root.join("_"))
            .or_else(|| self.documents.values().find_map(|d| d.path.clone()))?;
        let query = query.to_lowercase();
        let mut found = Vec::new();
        for (file, outline) in self.indexed(&anchor) {
            for symbol in &outline.symbols {
                if symbol.scope.is_some() || !symbol.name.to_lowercase().contains(&query) {
                    continue;
                }
                let Some(uri) = self.uri_for(&file) else { continue };
                let range = self.range_in(&file, symbol.line, symbol.column, symbol.name.chars().count());
                found.push(WorkspaceSymbol {
                    name: symbol.name.clone(),
                    kind: symbol_kind(symbol.kind),
                    tags: None,
                    container_name: symbol.owner.clone(),
                    location: OneOf::Left(Location::new(uri, range)),
                    data: None,
                });
                if found.len() >= 500 {
                    return Some(WorkspaceSymbolResponse::Nested(found));
                }
            }
        }
        Some(WorkspaceSymbolResponse::Nested(found))
    }

    fn format(&self, uri: &Uri) -> Option<Vec<TextEdit>> {
        let text = &self.document(uri)?.text;
        let formatted = crate::formatter::format_source(text).ok()?;
        if &formatted == text {
            return Some(Vec::new());
        }
        Some(vec![TextEdit::new(whole(text), formatted)])
    }

    fn code_actions(&mut self, params: CodeActionParams) -> Option<Vec<CodeActionOrCommand>> {
        let uri = params.text_document.uri.clone();
        let document = self.document(&uri)?;
        let path = document.path.clone()?;
        let text = document.text.clone();
        let outline = self.outline_for(&path, &text);
        let mut actions = Vec::new();
        for diagnostic in params.context.diagnostics {
            let Some(name) = diagnostic
                .data
                .as_ref()
                .and_then(|d| d.get("undefined"))
                .and_then(Value::as_str)
                .map(str::to_string)
            else {
                continue;
            };
            let line = diagnostic.range.start.line as usize;
            let cursor = symbols::Cursor {
                word: String::new(),
                start: 0,
                receiver: None,
                chain: None,
                after_dot: false,
            };
            let names: Vec<String> = self
                .with_workspace(|w| w.completions(&path, &outline, line, &cursor))
                .into_iter()
                .filter(|s| !s.keyword)
                .map(|s| s.name)
                .collect();
            for suggestion in analysis::suggestions(&name, names) {
                actions.push(CodeActionOrCommand::CodeAction(CodeAction {
                    title: format!("Change to '{suggestion}'"),
                    kind: Some(CodeActionKind::QUICKFIX),
                    diagnostics: Some(vec![diagnostic.clone()]),
                    edit: Some(WorkspaceEdit {
                        changes: Some(HashMap::from([(uri.clone(), vec![TextEdit::new(diagnostic.range, suggestion)])])),
                        ..WorkspaceEdit::default()
                    }),
                    is_preferred: Some(actions.is_empty()),
                    ..CodeAction::default()
                }));
            }
            let insert_at = analysis::import_insert_line(&outline);
            for (file, other) in self.indexed(&path) {
                if file == path || !other.symbols.iter().any(|s| s.is_top_level() && s.name == name) {
                    continue;
                }
                let Some(segments) = analysis::import_segments(&path, &file) else {
                    continue;
                };
                let module = segments.join(".");
                actions.push(CodeActionOrCommand::CodeAction(CodeAction {
                    title: format!("Import '{name}' from {module}"),
                    kind: Some(CodeActionKind::QUICKFIX),
                    diagnostics: Some(vec![diagnostic.clone()]),
                    edit: Some(WorkspaceEdit {
                        changes: Some(HashMap::from([(
                            uri.clone(),
                            vec![TextEdit::new(
                                Range::new(Position::new(insert_at as u32, 0), Position::new(insert_at as u32, 0)),
                                format!("from {module} import {name}\n"),
                            )],
                        )])),
                        ..WorkspaceEdit::default()
                    }),
                    ..CodeAction::default()
                }));
            }
        }
        Some(actions)
    }

    fn inlay_hints(&mut self, uri: &Uri, range: Range) -> Option<Vec<InlayHint>> {
        let document = self.document(uri)?;
        let path = document.path.clone()?;
        let text = document.text.clone();
        let outline = self.outline_for(&path, &text);
        let types = self.types.get(&path)?;
        let lines: Vec<&str> = text.lines().collect();
        let mut hints = Vec::new();
        for symbol in &outline.symbols {
            let wanted = match symbol.kind {
                Kind::Parameter => true,
                Kind::Variable => symbol.assigned,
                _ => false,
            };
            if !wanted || (symbol.line as u32) < range.start.line || (symbol.line as u32) > range.end.line {
                continue;
            }
            let Some(placed) = types.place(&text, symbol) else {
                continue;
            };
            let Some(ty) = analysis::symbol_type(types, &placed).as_ref().and_then(analysis::shown) else {
                continue;
            };
            let content = lines.get(symbol.line).copied().unwrap_or("");
            let end = symbol.column + symbol.name.chars().count();
            if content.chars().skip(end).find(|c| *c != ' ') == Some(':') {
                continue;
            }
            hints.push(InlayHint {
                position: Position::new(symbol.line as u32, utf16_column(content, end)),
                label: InlayHintLabel::String(format!(": {ty}")),
                kind: Some(InlayHintKind::TYPE),
                text_edits: None,
                tooltip: None,
                padding_left: None,
                padding_right: None,
                data: None,
            });
        }
        Some(hints)
    }

    fn code_lenses(&mut self, uri: &Uri) -> Option<Vec<CodeLens>> {
        let document = self.document(uri)?;
        let path = document.path.clone()?;
        let text = document.text.clone();
        let outline = self.outline_for(&path, &text);
        let (line, _) = outline.tests.first()?;
        let count = outline.tests.len();
        let title = if count == 1 {
            "▶ Run test".to_string()
        } else {
            format!("▶ Run {count} tests")
        };
        Some(vec![CodeLens {
            range: Range::new(Position::new(*line as u32, 0), Position::new(*line as u32, 0)),
            command: Some(Command {
                title,
                command: "xe.runTests".to_string(),
                arguments: Some(vec![json!(path.display().to_string())]),
            }),
            data: None,
        }])
    }

    fn open(&mut self, uri: Uri, text: String) {
        let known = self.documents.get(uri.as_str()).and_then(|document| document.path.clone());
        let path = uri_to_path(&uri).map(|path| std::fs::canonicalize(&path).ok().or(known).unwrap_or(path));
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

        let mut found: HashMap<String, (Uri, Vec<Diagnostic>)> = HashMap::new();
        let documents: Vec<(Uri, Option<PathBuf>, String)> = self
            .documents
            .values()
            .map(|d| (d.uri.clone(), d.path.clone(), d.text.clone()))
            .collect();
        for (uri, path, text) in documents {
            found
                .entry(uri.as_str().to_string())
                .or_insert_with(|| (uri.clone(), Vec::new()));
            let Some(path) = path else {
                continue;
            };
            let (typed, errors) = check(&path, overlay.clone());
            if let Some(typed) = typed {
                for (file, mut types) in analysis::file_types(&typed) {
                    types.text = self.text_of(&file);
                    self.types.insert(file, types);
                }
            }
            for error in errors {
                let target = error
                    .span
                    .as_ref()
                    .and_then(|span| span.source_name.as_deref())
                    .map(PathBuf::from)
                    .unwrap_or_else(|| path.clone());
                let Some(target_uri) = self.uri_for(&target) else {
                    continue;
                };
                let target_text = overlay
                    .get(&target)
                    .cloned()
                    .or_else(|| std::fs::read_to_string(&target).ok())
                    .unwrap_or_default();
                let diagnostic = diagnostic(&error, &target_text);
                let entry = found
                    .entry(target_uri.as_str().to_string())
                    .or_insert_with(|| (target_uri.clone(), Vec::new()));
                if !entry.1.contains(&diagnostic) {
                    entry.1.push(diagnostic);
                }
            }
            if let Some(outline) = symbols::outline(&text) {
                let lines: Vec<&str> = text.lines().collect();
                let entry = found.get_mut(uri.as_str()).expect("added above");
                for unused in analysis::unused(&outline) {
                    let content = lines.get(unused.line).copied().unwrap_or("");
                    let start = utf16_column(content, unused.column);
                    let end = utf16_column(content, unused.column + unused.length);
                    entry.1.push(Diagnostic {
                        range: Range::new(
                            Position::new(unused.line as u32, start),
                            Position::new(unused.line as u32, end),
                        ),
                        severity: Some(DiagnosticSeverity::WARNING),
                        source: Some("xe".to_string()),
                        message: unused.message,
                        tags: Some(vec![DiagnosticTag::UNNECESSARY]),
                        ..Diagnostic::default()
                    });
                }
            }
        }

        let stale: Vec<String> = self
            .published
            .iter()
            .filter(|uri| !found.contains_key(*uri))
            .cloned()
            .collect();
        for uri in stale {
            if let Ok(parsed) = Uri::from_str(&uri) {
                publish(connection, parsed, Vec::new())?;
            }
        }
        self.published.clear();
        for (key, (uri, mut diagnostics)) in found {
            diagnostics.sort_by_key(|d| (d.range.start.line, d.range.start.character));
            if !diagnostics.is_empty() {
                self.published.insert(key);
            }
            publish(connection, uri, diagnostics)?;
        }
        Ok(())
    }
}


fn check(path: &Path, overlay: HashMap<PathBuf, String>) -> (Option<crate::ast::TypedProgram>, Vec<XeError>) {
    let path = path.to_path_buf();
    std::thread::Builder::new()
        .stack_size(256 * 1024 * 1024)
        .spawn(move || crate::compiler::check_path(&path, overlay))
        .ok()
        .and_then(|handle| handle.join().ok())
        .unwrap_or((None, Vec::new()))
}

fn whole(text: &str) -> Range {
    let lines = text.split('\n').count().saturating_sub(1);
    let last = text.rsplit('\n').next().unwrap_or("");
    Range::new(Position::new(0, 0), Position::new(lines as u32, utf16_len(last)))
}

fn diagnostic(error: &XeError, text: &str) -> Diagnostic {
    let range = match &error.span {
        Some(span) => token_range(text, span.line.saturating_sub(1), span.column.saturating_sub(1)),
        None => Range::new(Position::new(0, 0), Position::new(0, utf16_len(text.lines().next().unwrap_or("")))),
    };
    let data = match &error.kind {
        XeErrorKind::UndefinedVariable(name) | XeErrorKind::UndefinedFunction(name) if !name.contains('.') => {
            Some(json!({ "undefined": name }))
        }
        _ => None,
    };
    Diagnostic {
        range,
        severity: Some(DiagnosticSeverity::ERROR),
        source: Some("xe".to_string()),
        message: error.message.clone(),
        data,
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

fn completion_kind(kind: Kind) -> CompletionItemKind {
    match kind {
        Kind::Function => CompletionItemKind::FUNCTION,
        Kind::Method => CompletionItemKind::METHOD,
        Kind::Struct => CompletionItemKind::STRUCT,
        Kind::Enum => CompletionItemKind::ENUM,
        Kind::Variant => CompletionItemKind::ENUM_MEMBER,
        Kind::Field => CompletionItemKind::FIELD,
        Kind::Const => CompletionItemKind::CONSTANT,
        Kind::Variable | Kind::Parameter => CompletionItemKind::VARIABLE,
    }
}

fn symbol_kind(kind: Kind) -> SymbolKind {
    match kind {
        Kind::Function => SymbolKind::FUNCTION,
        Kind::Method => SymbolKind::METHOD,
        Kind::Struct => SymbolKind::STRUCT,
        Kind::Enum => SymbolKind::ENUM,
        Kind::Variant => SymbolKind::ENUM_MEMBER,
        Kind::Field => SymbolKind::FIELD,
        Kind::Const => SymbolKind::CONSTANT,
        Kind::Variable | Kind::Parameter => SymbolKind::VARIABLE,
    }
}

fn char_column(line: &str, units: u32) -> usize {
    let mut seen = 0;
    for (index, c) in line.chars().enumerate() {
        if seen >= units {
            return index;
        }
        seen += c.len_utf16() as u32;
    }
    line.chars().count()
}

fn utf16_column(line: &str, column: usize) -> u32 {
    line.chars().take(column).map(|c| c.len_utf16() as u32).sum()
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

fn without_item_types(before: &str) -> &str {
    let mut depth = 0;
    let open = before.char_indices().rev().find(|(_, c)| {
        match c {
            ']' => depth += 1,
            '[' => depth -= 1,
            _ => {}
        }
        depth <= 0
    });
    match open {
        Some((at, '[')) => before[..at].trim_end(),
        _ => before,
    }
}

fn outside_item_types(before: &str) -> &str {
    let mut rest = before;
    loop {
        let mut depth = 0;
        let open = rest.char_indices().rev().find(|(_, c)| {
            match c {
                ']' | ')' | '}' => depth += 1,
                '[' | '(' | '{' if depth > 0 => depth -= 1,
                '[' | '(' | '{' => return true,
                _ => {}
            }
            false
        });
        let Some((at, '[')) = open else {
            return rest;
        };
        let Some(outer) = ["list", "set", "map"].iter().find_map(|kind| rest[..at].strip_suffix(kind)) else {
            return rest;
        };
        if outer.ends_with(|c: char| c.is_alphanumeric() || c == '_' || c == '.') {
            return rest;
        }
        rest = outer.trim_end();
    }
}

fn in_parameters(before: &str) -> bool {
    let mut open = Vec::new();
    for (at, c) in before.char_indices() {
        match c {
            '(' | '[' | '{' => open.push((c, at)),
            ')' | ']' | '}' => drop(open.pop()),
            _ => {}
        }
    }
    let Some(('(', at)) = open.last() else {
        return false;
    };
    let (mut depth, mut names, mut body, mut word) = (0, false, false, String::new());
    for c in before[at + 1..].chars() {
        if c.is_alphanumeric() || c == '_' {
            word.push(c);
            continue;
        }
        names |= depth == 0 && word == "lambda";
        word.clear();
        match c {
            '(' | '[' | '{' => depth += 1,
            ')' | ']' | '}' => depth -= 1,
            ':' if depth == 0 && names => (names, body) = (false, true),
            ',' if depth == 0 && !names => body = false,
            _ => {}
        }
    }
    !names && !body && word != "lambda"
}
