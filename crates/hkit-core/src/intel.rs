//! Sans-IO LSP/code-intel wire helpers and compact JIT context formatting.
//!
//! Every function here is pure: frame encoding/decoding, JSON-RPC payload
//! construction, diagnostic/symbol parsing, and bounded context rendering.

use crate::SymbolSignature;
use serde::{Deserialize, Serialize};
use serde_json::{json, Value};

/// One LSP diagnostic normalized for compact prompt rendering.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct LspDiagnostic {
    pub path: String,
    pub line: u32,
    pub severity: String,
    pub message: String,
    pub source: String,
}

/// A file pair that historically changes together.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct CoChangeHotspot {
    pub file: String,
    pub partner: String,
    pub count: u64,
}

/// Everything `hkit intel --jit` needs to render a delta context block.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct JitContextBundle {
    pub changed_files: Vec<String>,
    pub symbols: Vec<SymbolSignature>,
    pub diagnostics: Vec<LspDiagnostic>,
    pub co_change_hotspots: Vec<CoChangeHotspot>,
    pub lsp_backend: String,
}

/// Encode one JSON-RPC payload as an LSP `Content-Length` framed message.
pub fn encode_lsp_frame(payload: &Value) -> Vec<u8> {
    let body = serde_json::to_vec(payload).unwrap_or_default();
    let mut out = format!("Content-Length: {}\r\n\r\n", body.len()).into_bytes();
    out.extend_from_slice(&body);
    out
}

/// Decode zero or more framed JSON messages, stopping safely on truncation or junk.
pub fn decode_lsp_frames(bytes: &[u8]) -> Vec<Value> {
    let mut out = Vec::new();
    let mut pos = 0usize;
    while let Some(rest) = bytes.get(pos..) {
        let Some(header_end) = rest.windows(4).position(|w| w == b"\r\n\r\n") else {
            break;
        };
        let mut length = None;
        for line in rest[..header_end].split(|b| *b == b'\n') {
            let text = String::from_utf8_lossy(line);
            if let Some((name, value)) = text.split_once(':') {
                if name.trim().eq_ignore_ascii_case("content-length") {
                    length = value.trim().parse::<usize>().ok();
                }
            }
        }
        let Some(len) = length else { break };
        let body_start = pos + header_end + 4;
        let Some(body_end) = body_start.checked_add(len) else {
            break;
        };
        let Some(body) = bytes.get(body_start..body_end) else {
            break;
        };
        if let Ok(value) = serde_json::from_slice::<Value>(body) {
            out.push(value);
        }
        pos = body_end;
    }
    out
}

/// Build an LSP `initialize` request.
pub fn build_lsp_initialize_request(id: u64, root_uri: &str) -> Value {
    json!({
        "jsonrpc": "2.0",
        "id": id,
        "method": "initialize",
        "params": {
            "processId": Value::Null,
            "rootUri": root_uri,
            "capabilities": {
                "textDocument": {
                    "documentSymbol": {"hierarchicalDocumentSymbolSupport": true}
                }
            }
        }
    })
}

/// Build a `textDocument/didOpen` notification.
pub fn build_lsp_did_open_notification(uri: &str, language_id: &str, text: &str) -> Value {
    json!({
        "jsonrpc": "2.0",
        "method": "textDocument/didOpen",
        "params": {
            "textDocument": {
                "uri": uri,
                "languageId": language_id,
                "version": 1,
                "text": text
            }
        }
    })
}

/// Build a `textDocument/documentSymbol` request.
pub fn build_lsp_document_symbol_request(id: u64, uri: &str) -> Value {
    json!({
        "jsonrpc": "2.0",
        "id": id,
        "method": "textDocument/documentSymbol",
        "params": {"textDocument": {"uri": uri}}
    })
}

/// Parse a `textDocument/publishDiagnostics` notification into normalized diagnostics.
pub fn parse_lsp_diagnostics(msg: &Value) -> Vec<LspDiagnostic> {
    if msg.get("method").and_then(Value::as_str) != Some("textDocument/publishDiagnostics") {
        return Vec::new();
    }
    let params = msg.get("params").unwrap_or(&Value::Null);
    let uri = params.get("uri").and_then(Value::as_str).unwrap_or("");
    let path = uri.strip_prefix("file://").unwrap_or(uri).to_string();
    let Some(items) = params.get("diagnostics").and_then(Value::as_array) else {
        return Vec::new();
    };
    items
        .iter()
        .map(|item| LspDiagnostic {
            path: path.clone(),
            line: start_line(item) + 1,
            severity: severity_label(item.get("severity").and_then(Value::as_u64)),
            message: item
                .get("message")
                .and_then(Value::as_str)
                .unwrap_or("")
                .to_string(),
            source: item
                .get("source")
                .and_then(Value::as_str)
                .unwrap_or("lsp")
                .to_string(),
        })
        .collect()
}

/// Parse a `documentSymbol` response (hierarchical `DocumentSymbol[]` or flat
/// `SymbolInformation[]`) into public symbol signatures.
pub fn parse_lsp_document_symbols(path: &str, msg: &Value) -> Vec<SymbolSignature> {
    let Some(items) = msg.get("result").and_then(Value::as_array) else {
        return Vec::new();
    };
    let mut out = Vec::new();
    collect_symbols(path, items, &mut out);
    out
}

/// Format a deterministic, compact JIT context block capped at `max_bytes`.
pub fn format_jit_context(bundle: &JitContextBundle, max_bytes: usize) -> String {
    let mut lines = Vec::new();
    if !bundle.changed_files.is_empty() {
        lines.push(format!(
            "changed({}): {}",
            bundle.changed_files.len(),
            bundle.changed_files.join(", ")
        ));
    }
    for sym in &bundle.symbols {
        lines.push(format!(
            "sym {}:{} [{}] {}",
            sym.path, sym.line, sym.kind, sym.signature
        ));
    }
    for diag in &bundle.diagnostics {
        lines.push(format!(
            "diag {}:{} [{}] {}",
            diag.path, diag.line, diag.severity, diag.message
        ));
    }
    for hotspot in &bundle.co_change_hotspots {
        lines.push(format!(
            "cochange {} <-> {} x{}",
            hotspot.file, hotspot.partner, hotspot.count
        ));
    }
    lines.push(format!("lsp: {}", bundle.lsp_backend));
    truncate_utf8(&lines.join("\n"), max_bytes)
}

fn collect_symbols(path: &str, items: &[Value], out: &mut Vec<SymbolSignature>) {
    for item in items {
        let name = item.get("name").and_then(Value::as_str).unwrap_or("");
        if name.is_empty() {
            continue;
        }
        let detail = item.get("detail").and_then(Value::as_str).unwrap_or("");
        let signature = if detail.is_empty() {
            name.to_string()
        } else {
            format!("{name} {detail}")
        };
        out.push(SymbolSignature {
            path: path.to_string(),
            line: start_line(item) + 1,
            kind: symbol_kind(item.get("kind").and_then(Value::as_u64)).to_string(),
            signature,
        });
        if let Some(children) = item.get("children").and_then(Value::as_array) {
            collect_symbols(path, children, out);
        }
    }
}

fn start_line(item: &Value) -> u32 {
    let start = item
        .get("selectionRange")
        .or_else(|| item.get("range"))
        .or_else(|| item.get("location").and_then(|l| l.get("range")))
        .and_then(|r| r.get("start"))
        .and_then(|s| s.get("line"))
        .and_then(Value::as_u64)
        .unwrap_or(0);
    u32::try_from(start).unwrap_or(u32::MAX)
}

fn severity_label(code: Option<u64>) -> String {
    match code {
        Some(1) => "error",
        Some(2) => "warning",
        Some(3) => "info",
        Some(4) => "hint",
        _ => "unknown",
    }
    .to_string()
}

fn symbol_kind(code: Option<u64>) -> &'static str {
    match code {
        Some(5) => "class",
        Some(6) => "method",
        Some(8) => "field",
        Some(9) => "constructor",
        Some(10) => "enum",
        Some(11) => "interface",
        Some(12) => "fn",
        Some(13) => "var",
        Some(14) => "const",
        Some(23) => "struct",
        Some(26) => "type",
        _ => "symbol",
    }
}

fn truncate_utf8(text: &str, max_bytes: usize) -> String {
    if text.len() <= max_bytes {
        return text.to_string();
    }
    let mut end = max_bytes;
    while end > 0 && !text.is_char_boundary(end) {
        end -= 1;
    }
    text[..end].to_string()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn test_lsp_frame_roundtrip_and_malformed_resilience() {
        let payload = json!({"jsonrpc": "2.0", "id": 1, "result": {"ok": true}});
        let frame = encode_lsp_frame(&payload);
        assert!(frame.starts_with(b"Content-Length: "));
        assert!(frame.ends_with(b"}"));
        assert_eq!(decode_lsp_frames(&frame), vec![payload.clone()]);

        let mut two = encode_lsp_frame(&payload);
        two.extend(encode_lsp_frame(&json!({"jsonrpc": "2.0", "method": "x"})));
        assert_eq!(decode_lsp_frames(&two).len(), 2);

        assert!(decode_lsp_frames(b"").is_empty());
        assert!(decode_lsp_frames(b"garbage\n\n").is_empty());
        assert!(decode_lsp_frames(b"Content-Length: nan\r\n\r\n{}").is_empty());
        assert!(decode_lsp_frames(b"Content-Length: 99\r\n\r\n{\"a\":1}").is_empty());
        assert!(decode_lsp_frames(&frame[..frame.len() - 1]).is_empty());
    }

    #[test]
    fn test_publish_diagnostics_and_document_symbol_parsing() {
        let diag_msg = json!({
            "jsonrpc": "2.0",
            "method": "textDocument/publishDiagnostics",
            "params": {
                "uri": "file:///repo/src/lib.rs",
                "diagnostics": [{
                    "range": {"start": {"line": 4, "character": 1}},
                    "severity": 1,
                    "message": "mismatched types",
                    "source": "rust-analyzer"
                }]
            }
        });
        let diags = parse_lsp_diagnostics(&diag_msg);
        assert_eq!(diags.len(), 1);
        assert_eq!(diags[0].path, "/repo/src/lib.rs");
        assert_eq!(diags[0].line, 5);
        assert_eq!(diags[0].severity, "error");
        assert_eq!(diags[0].source, "rust-analyzer");
        assert!(parse_lsp_diagnostics(&json!({"jsonrpc": "2.0", "id": 9})).is_empty());

        let doc = json!({
            "jsonrpc": "2.0",
            "id": 100,
            "result": [{
                "name": "Engine",
                "kind": 5,
                "range": {"start": {"line": 0}},
                "selectionRange": {"start": {"line": 0}},
                "children": [{
                    "name": "run",
                    "detail": "(&self) -> bool",
                    "kind": 6,
                    "range": {"start": {"line": 3}},
                    "selectionRange": {"start": {"line": 3}}
                }]
            }]
        });
        let symbols = parse_lsp_document_symbols("src/engine.py", &doc);
        assert_eq!(symbols.len(), 2);
        assert_eq!(symbols[0].line, 1);
        assert_eq!(symbols[0].kind, "class");
        assert_eq!(symbols[1].signature, "run (&self) -> bool");
        assert_eq!(symbols[1].line, 4);

        let info = json!({
            "result": [{
                "name": "alpha",
                "kind": 12,
                "location": {"uri": "file:///repo/a.rs", "range": {"start": {"line": 8}}}
            }]
        });
        let flat = parse_lsp_document_symbols("a.rs", &info);
        assert_eq!(flat.len(), 1);
        assert_eq!(flat[0].line, 9);
        assert_eq!(flat[0].kind, "fn");
        assert!(parse_lsp_document_symbols("a.rs", &json!({"id": 1})).is_empty());
    }

    #[test]
    fn test_format_jit_context_bounded_on_utf8_boundary() {
        let bundle = JitContextBundle {
            changed_files: vec!["src/lib.rs".to_string()],
            symbols: (0..400u32)
                .map(|i| SymbolSignature {
                    path: "src/é.rs".to_string(),
                    line: i,
                    kind: "fn".to_string(),
                    signature: format!("pub fn função_{i}() -> 漢字"),
                })
                .collect(),
            diagnostics: vec![LspDiagnostic {
                path: "src/lib.rs".to_string(),
                line: 3,
                severity: "warning".to_string(),
                message: "unused import".to_string(),
                source: "rust-analyzer".to_string(),
            }],
            co_change_hotspots: vec![CoChangeHotspot {
                file: "a.rs".to_string(),
                partner: "b.rs".to_string(),
                count: 7,
            }],
            lsp_backend: "rust-analyzer".to_string(),
        };
        let rendered = format_jit_context(&bundle, crate::MAX_FAIL_OUTPUT_BYTES);
        assert!(rendered.len() <= crate::MAX_FAIL_OUTPUT_BYTES);
        assert!(std::str::from_utf8(rendered.as_bytes()).is_ok());
        let mut summary = bundle.clone();
        summary.symbols.clear();
        let compact = format_jit_context(&summary, crate::MAX_FAIL_OUTPUT_BYTES);
        assert!(compact.starts_with("changed(1): src/lib.rs"));
        assert!(compact.contains("diag src/lib.rs:3 [warning] unused import"));
        assert!(compact.contains("cochange a.rs <-> b.rs x7"));
        assert!(compact.ends_with("lsp: rust-analyzer"));
        let tiny = format_jit_context(&bundle, 32);
        assert!(tiny.len() <= 32);
        assert_eq!(format_jit_context(&bundle, 0), "");
    }
}
