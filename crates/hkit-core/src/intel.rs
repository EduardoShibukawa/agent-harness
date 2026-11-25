//! Compact JIT context model and bounded UTF-8 safe formatter.

use crate::SymbolSignature;
use serde::{Deserialize, Serialize};

/// One diagnostic normalized for compact prompt rendering.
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
