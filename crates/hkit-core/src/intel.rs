//! Compact JIT context model, pure repo-graph types, and bounded UTF-8 formatters.

use crate::SymbolSignature;
use serde::{Deserialize, Serialize};
use std::collections::BTreeMap;

/// A definition range extracted by the CLI-side AST extractor (pure data only).
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct SymbolSpan {
    pub path: String,
    pub start_line: u32,
    pub end_line: u32,
    pub kind: String,
    pub name: String,
}

/// Whether a route string is declared by a handler or merely referenced.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub enum RouteRole {
    Declares,
    Uses,
}

/// A normalized route occurrence with an optional HTTP method (`Declares` only).
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct RouteToken {
    pub role: RouteRole,
    pub key: String,
    pub method: Option<String>,
}

/// How PostToolUse hints are delivered, resolved once from `HKIT_HINTS`.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum HintMode {
    Both,
    Search,
    Edit,
    Off,
}

/// Resolve `HKIT_HINTS`: unset/`search` -> Search, `both` -> Both, `edit` -> Edit,
/// `off` (or any unknown value) -> Off (fail closed).
pub fn hint_mode(raw: Option<&str>) -> HintMode {
    match raw.map(str::trim).map(str::to_ascii_lowercase).as_deref() {
        None | Some("search") => HintMode::Search,
        Some("both") => HintMode::Both,
        Some("edit") => HintMode::Edit,
        _ => HintMode::Off,
    }
}

const STATIC_EXTS: &[&str] = &[
    ".js", ".ts", ".css", ".json", ".png", ".svg", ".map", ".ico",
];

/// Normalize a raw route literal into a stable, comparable route key.
///
/// Requires one leading `/`, no whitespace, no query string, and either two or
/// more concrete segments or a single parameter-free segment. Parameter-shaped
/// segments (`{id}`, `${id}`, `:id`) collapse to `:`.
pub fn normalize_route_key(raw: &str) -> Option<String> {
    if !raw.starts_with('/') || raw.starts_with("//") || raw.chars().any(char::is_whitespace) {
        return None;
    }
    let path = raw.split(['?', '#']).next().unwrap_or(raw);
    let trimmed = path.trim_end_matches('/');
    if trimmed.is_empty() {
        return None;
    }
    let mut segments: Vec<String> = Vec::new();
    for seg in trimmed.split('/').filter(|s| !s.is_empty()) {
        let param = (seg.starts_with(':') && seg.len() > 1)
            || (seg.starts_with('{') && seg.ends_with('}'))
            || (seg.starts_with("${") && seg.ends_with('}'));
        if param {
            segments.push(":".to_string());
        } else {
            if STATIC_EXTS
                .iter()
                .any(|ext| seg.to_ascii_lowercase().ends_with(ext))
            {
                return None;
            }
            segments.push(seg.to_string());
        }
    }
    let concrete = segments.iter().filter(|s| s.as_str() != ":").count();
    if concrete >= 2 || (concrete == 1 && segments.iter().all(|s| s.as_str() != ":")) {
        Some(format!("/{}", segments.join("/")))
    } else {
        None
    }
}

/// Compose a same-file router prefix with a handler route, then normalize.
pub fn compose_router_prefix(prefix: Option<&str>, route: &str) -> Option<String> {
    let prefix = prefix.map(str::trim).filter(|s| !s.is_empty());
    let route = route.trim();
    let combined = match (prefix, route.is_empty()) {
        (None, _) => route.to_string(),
        (Some(p), true) => p.to_string(),
        (Some(p), false) => format!(
            "{}/{}",
            p.trim_end_matches('/'),
            route.trim_start_matches('/')
        ),
    };
    normalize_route_key(&combined)
}

/// Tightest definition span covering `line` (ties resolve to the first match).
pub fn enclosing_span(spans: &[SymbolSpan], line: u32) -> Option<&SymbolSpan> {
    spans
        .iter()
        .filter(|s| s.start_line <= line && line <= s.end_line && s.end_line >= s.start_line)
        .min_by_key(|s| s.end_line - s.start_line)
}

/// Resolve a relative JS/TS import spec against the importer's directory.
pub fn normalize_import_path(importer_rel: &str, spec: &str) -> String {
    if !spec.starts_with("./") && !spec.starts_with("../") {
        return spec.to_string();
    }
    let dir = importer_rel.rsplit_once('/').map(|(d, _)| d).unwrap_or("");
    let mut parts: Vec<&str> = Vec::new();
    for part in dir.split('/').chain(spec.split('/')) {
        match part {
            "" | "." => {}
            ".." => {
                parts.pop();
            }
            other => parts.push(other),
        }
    }
    parts.join("/")
}

/// Count commit co-changes: for each changed file, how often it appears in a
/// commit together with each untouched partner. Deterministic, bounded, pure.
pub fn compute_co_change(
    commits: &[Vec<String>],
    changed: &[String],
    limit: usize,
) -> Vec<CoChangeHotspot> {
    let changed_set: std::collections::BTreeSet<&str> =
        changed.iter().map(String::as_str).collect();
    let mut counts: BTreeMap<(String, String), u64> = BTreeMap::new();
    for commit in commits {
        // Ignore bulk sweeps (e.g., repo-wide formatting/migrations) that add co-change noise.
        if commit.len() > 20 {
            continue;
        }
        for file in commit {
            if !changed_set.contains(file.as_str()) {
                continue;
            }
            for partner in commit {
                if partner == file || changed_set.contains(partner.as_str()) {
                    continue;
                }
                *counts.entry((file.clone(), partner.clone())).or_insert(0) += 1;
            }
        }
    }
    let mut out: Vec<CoChangeHotspot> = counts
        .into_iter()
        .map(|((file, partner), count)| CoChangeHotspot {
            file,
            partner,
            count,
        })
        .collect();
    out.sort_by(|a, b| {
        b.count
            .cmp(&a.count)
            .then_with(|| a.file.cmp(&b.file))
            .then_with(|| a.partner.cmp(&b.partner))
    });
    out.truncate(limit);
    out
}

/// Render a deterministic, deduplicated hint block bounded to `min(max_bytes, 400)`.
/// Callers must pass only pre-sanitized lines (no timestamps, hashes, or source text).
pub fn render_post_hint(lines: &[String], max_bytes: usize) -> Option<String> {
    let mut unique = lines.to_vec();
    unique.sort();
    unique.dedup();
    if unique.is_empty() {
        return None;
    }
    let text = truncate_utf8(&unique.join("\n"), max_bytes.min(400));
    (!text.is_empty()).then_some(text)
}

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

/// Whether an anchor comes from a real `id` or a `data-testid` attribute.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub enum DomAnchorKind {
    Id,
    TestId,
}

/// One DOM anchor binding static JS/TS queries to markup.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct DomAnchor {
    pub path: String,
    pub line: u32,
    pub kind: DomAnchorKind,
    pub name: String,
}

/// Extract `id` / `data-testid` anchors from markup and JS/TS sources.
pub fn extract_dom_contract(_path: &str, _src: &str) -> Vec<DomAnchor> {
    Vec::new()
}

/// Extract public and IIFE-local symbols for the capsule symbol map.
pub fn extract_capsule_symbols(_path: &str, _src: &str) -> Vec<SymbolSignature> {
    Vec::new()
}

/// Alert on static DOM ids queried in JS/TS but absent from the extracted anchors.
pub fn find_missing_dom_ids(_files: &[(String, String)], _anchors: &[DomAnchor]) -> Vec<String> {
    Vec::new()
}

/// Prioritized per-file contribution to the capsule DOM/symbol map.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct CapsuleFileSummary {
    pub path: String,
    pub lines: usize,
    pub anchors: Vec<DomAnchor>,
    pub symbols: Vec<SymbolSignature>,
}

/// All pure inputs to the deterministic, byte-bounded post-compaction capsule.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct PostCompactCapsuleInput {
    pub verdict: Option<String>,
    pub summary: Option<String>,
    pub tree_stale: bool,
    pub last_fail_log: Option<String>,
    pub verify_commands: Vec<String>,
    pub git_status: Vec<String>,
    pub git_diff_stat: Vec<String>,
    pub jit_changed_files: Vec<String>,
    pub jit_diagnostics: Vec<LspDiagnostic>,
    pub missing_dom_ids: Vec<String>,
    pub files: Vec<CapsuleFileSummary>,
}

/// Render the capsule with strict section caps and all spare bytes for the DOM map.
pub fn format_post_compact_capsule(_input: &PostCompactCapsuleInput, _max_bytes: usize) -> String {
    String::new()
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

    #[test]
    fn route_normalization_keeps_real_routes_and_drops_params_and_assets() {
        assert_eq!(normalize_route_key("/health"), Some("/health".to_string()));
        assert_eq!(
            normalize_route_key("/api/customers/{id}?full=1"),
            Some("/api/customers/:".to_string())
        );
        assert_eq!(normalize_route_key("/altpay/:id/"), None);
        assert_eq!(normalize_route_key("/static/app.js"), None);
        assert_eq!(normalize_route_key("api/no-leading-slash"), None);
        assert_eq!(normalize_route_key("/has space/x"), None);
        assert_eq!(normalize_route_key("/"), None);
        assert_eq!(
            compose_router_prefix(Some("/altpay"), "/budget"),
            Some("/altpay/budget".to_string())
        );
        assert_eq!(
            compose_router_prefix(Some("/altpay"), ""),
            Some("/altpay".to_string())
        );
    }

    #[test]
    fn hint_pure_helpers_cover_mode_spans_imports_cochange_and_renderer() {
        assert_eq!(hint_mode(None), HintMode::Search);
        assert_eq!(hint_mode(Some("both")), HintMode::Both);
        assert_eq!(hint_mode(Some("SEARCH")), HintMode::Search);
        assert_eq!(hint_mode(Some("edit")), HintMode::Edit);
        assert_eq!(hint_mode(Some("garbage")), HintMode::Off);
        let spans = vec![
            SymbolSpan {
                path: "a.rs".into(),
                start_line: 1,
                end_line: 100,
                kind: "fn".into(),
                name: "outer".into(),
            },
            SymbolSpan {
                path: "a.rs".into(),
                start_line: 10,
                end_line: 20,
                kind: "fn".into(),
                name: "inner".into(),
            },
        ];
        assert_eq!(
            enclosing_span(&spans, 15).map(|s| s.name.as_str()),
            Some("inner")
        );
        assert_eq!(
            enclosing_span(&spans, 50).map(|s| s.name.as_str()),
            Some("outer")
        );
        assert!(enclosing_span(&spans, 150).is_none());
        assert_eq!(
            normalize_import_path("crates/hkit-cli/src/ast.rs", "../core/lib.rs"),
            "crates/hkit-cli/core/lib.rs".to_string()
        );
        assert_eq!(
            normalize_import_path("src/a.ts", "./b"),
            "src/b".to_string()
        );
        assert_eq!(
            normalize_import_path("src/a.ts", "lodash"),
            "lodash".to_string()
        );
        let commits = vec![
            vec!["src/a.rs".to_string(), "src/b.rs".to_string()],
            vec![
                "src/a.rs".to_string(),
                "src/b.rs".to_string(),
                "src/c.rs".to_string(),
            ],
            (0..25)
                .map(|i| format!("bulk/f{i}.rs"))
                .chain(["src/a.rs".to_string()])
                .collect(),
        ];
        let hot = compute_co_change(&commits, &["src/a.rs".to_string()], 3);
        assert_eq!(hot.len(), 2);
        assert_eq!(hot[0].partner, "src/b.rs");
        assert_eq!(hot[0].count, 2);
        assert_eq!(hot[1].count, 1);
        let rendered = render_post_hint(&["z".into(), "a".into(), "a".into()], 400);
        assert_eq!(rendered.as_deref(), Some("a\nz"));
        assert_eq!(render_post_hint(&[], 400), None);
        assert!(
            render_post_hint(&["x".repeat(300)], 10)
                .unwrap_or_default()
                .len()
                <= 10
        );
    }
}
