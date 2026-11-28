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

fn has_ext(path: &str, exts: &[&str]) -> bool {
    exts.iter().any(|ext| path.ends_with(ext))
}

fn quoted_value(text: &str, hash: bool) -> Option<(&str, usize, bool)> {
    let bytes = text.as_bytes();
    let quote = *bytes.first()?;
    if !matches!(quote, b'"' | b'\'' | b'`') {
        return None;
    }
    if hash && bytes.get(1) != Some(&b'#') {
        return None;
    }
    let start = 1 + usize::from(hash);
    let end = (start..bytes.len())
        .find(|&i| bytes[i] == quote)
        .unwrap_or(bytes.len());
    Some((&text[start..end], end, end < bytes.len()))
}

fn mask_svg(src: &str) -> String {
    let mut out = String::with_capacity(src.len());
    let mut rest = src;
    while let Some(start) = rest.find("<svg") {
        let after = &rest[start + 4..];
        let end = after.find("</svg>").map_or(after.len(), |i| i + 6);
        out.push_str(&rest[..start]);
        for c in rest[start..start + 4].chars().chain(after[..end].chars()) {
            out.push(if c == '\n' { '\n' } else { ' ' });
        }
        rest = &after[end..];
    }
    out.push_str(rest);
    out
}

fn normalize_testid(raw: &str) -> String {
    let mut out = raw.to_string();
    while let Some(start) = out.find("${") {
        let Some(end) = out[start..].find('}') else {
            break;
        };
        out.replace_range(start..=start + end, "*");
    }
    if let Some(start) = out.find("\" +").or_else(|| out.find("' +")) {
        out.replace_range(start.., "*");
    }
    out
}

fn scan_attribute(line: &str, attr: &str) -> Vec<String> {
    let (bytes, mut out, mut off) = (line.as_bytes(), Vec::new(), 0);
    while let Some(rel) = line[off..].find(attr) {
        let pos = off + rel;
        off = pos + attr.len();
        let prev = pos.checked_sub(1).and_then(|i| bytes.get(i)).copied();
        if prev.is_some_and(|b| b.is_ascii_alphanumeric() || matches!(b, b'-' | b'_' | b':')) {
            continue;
        }
        let mut j = off;
        while matches!(bytes.get(j), Some(b' ' | b'\t')) {
            j += 1;
        }
        if bytes.get(j) != Some(&b'=') {
            continue;
        }
        j += 1;
        while matches!(bytes.get(j), Some(b' ' | b'\t')) {
            j += 1;
        }
        let Some((raw, end, closed)) = quoted_value(&line[j..], false) else {
            continue;
        };
        let mut name = if attr == "data-testid" {
            normalize_testid(raw)
        } else {
            raw.trim().to_string()
        };
        if closed && line[j + end + 1..].trim_start().starts_with('+') {
            name.push('*');
        }
        if !name.is_empty() {
            out.push(name);
        }
        off = (j + end + 1).min(line.len());
    }
    out
}

/// Extract `id` / `data-testid` anchors from markup and JS/TS sources.
pub fn extract_dom_contract(path: &str, src: &str) -> Vec<DomAnchor> {
    if !has_ext(path, &[".html", ".htm", ".jsx", ".tsx", ".js", ".ts"]) {
        return Vec::new();
    }
    let mut out = Vec::new();
    let mut seen = std::collections::BTreeSet::new();
    for (idx, line) in mask_svg(src).lines().enumerate() {
        for (kind, name) in [DomAnchorKind::TestId, DomAnchorKind::Id]
            .into_iter()
            .flat_map(|kind| {
                let attr = if kind == DomAnchorKind::Id {
                    "id"
                } else {
                    "data-testid"
                };
                scan_attribute(line, attr)
                    .into_iter()
                    .map(move |name| (kind, name))
            })
        {
            if seen.insert((idx as u32, kind as u8, name.clone())) {
                out.push(DomAnchor {
                    path: path.to_string(),
                    line: (idx + 1) as u32,
                    kind,
                    name,
                });
            }
        }
    }
    out
}

/// Extract public and IIFE-local symbols for the capsule symbol map.
pub fn extract_capsule_symbols(path: &str, src: &str) -> Vec<SymbolSignature> {
    let mut out = crate::verify::extract_public_symbols(path, src);
    if !has_ext(path, &[".js", ".jsx", ".ts", ".tsx"]) {
        return out;
    }
    for (idx, raw) in src.lines().enumerate() {
        let trimmed = raw.trim();
        let indent = raw.len().saturating_sub(raw.trim_start().len());
        let found = if indent == 0
            && (trimmed.starts_with("window.") || trimmed.starts_with("globalThis."))
            && trimmed.contains(" =")
        {
            Some("window")
        } else if trimmed.starts_with("export class ")
            || trimmed.starts_with("export default class ")
        {
            Some("class")
        } else if trimmed.starts_with("export let ") {
            Some("let")
        } else if indent <= 4
            && (trimmed.starts_with("function ")
                || trimmed.starts_with("async function ")
                || trimmed.starts_with("class "))
        {
            Some(if trimmed.starts_with("class ") {
                "class"
            } else {
                "fn"
            })
        } else {
            None
        };
        if let Some(kind) = found {
            out.push(SymbolSignature {
                path: path.to_string(),
                line: (idx + 1) as u32,
                kind: kind.to_string(),
                signature: trimmed.trim_end_matches(';').to_string(),
            });
        }
    }
    out
}

fn scan_dom_queries(line: &str) -> Vec<String> {
    let mut out = Vec::new();
    for (needle, hash) in [("getElementById(", false), ("querySelector(", true)] {
        let mut off = 0;
        while let Some(rel) = line[off..].find(needle) {
            let mut j = off + rel + needle.len();
            while matches!(line.as_bytes().get(j), Some(b' ' | b'\t')) {
                j += 1;
            }
            let Some((name, end, _)) = quoted_value(&line[j..], hash) else {
                off = (j + 1).min(line.len());
                continue;
            };
            if !name.is_empty()
                && name
                    .bytes()
                    .all(|b| b.is_ascii_alphanumeric() || b == b'_' || b == b'-')
            {
                out.push(name.to_string());
            }
            off = (j + end + 1).min(line.len());
        }
    }
    out
}

/// Alert on static DOM ids queried in JS/TS but absent from the extracted anchors.
pub fn find_missing_dom_ids(files: &[(String, String)], anchors: &[DomAnchor]) -> Vec<String> {
    let html = [".html", ".htm"];
    if !files.iter().any(|(p, _)| has_ext(p, &html))
        || !anchors.iter().any(|a| has_ext(&a.path, &html))
    {
        return Vec::new();
    }
    let ids: std::collections::BTreeSet<&str> = anchors
        .iter()
        .filter(|a| a.kind == DomAnchorKind::Id)
        .map(|a| a.name.as_str())
        .collect();
    let testids: std::collections::BTreeSet<&str> = anchors
        .iter()
        .filter(|a| a.kind == DomAnchorKind::TestId)
        .map(|a| a.name.as_str())
        .collect();
    let mut out = Vec::new();
    'files: for (path, src) in files {
        if !has_ext(path, &[".jsx", ".tsx", ".js", ".ts"]) {
            continue;
        }
        for (idx, line) in src.lines().enumerate() {
            for name in scan_dom_queries(line) {
                if ids.contains(name.as_str()) {
                    continue;
                }
                let note = if testids.contains(name.as_str()) {
                    format!("only data-testid=\"{name}\" exists")
                } else {
                    "not found in extracted DOM ids".to_string()
                };
                out.push(format!(
                    "WARN dom-missing-id {path}:{} -> #{name} ({note})",
                    idx + 1
                ));
                if out.len() == 5 {
                    break 'files;
                }
            }
        }
    }
    out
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

fn bounded_section(lines: &[String], cap: usize) -> String {
    let mut out = String::new();
    for line in lines {
        if out.len() + line.len() + 1 > cap {
            break;
        }
        out.push_str(line);
        out.push('\n');
    }
    out
}

fn symbol_name(signature: &str) -> String {
    const KW: &str =
        " pub export default async fn struct enum trait const class interface type def function let ";
    signature
        .split_whitespace()
        .find(|token| !KW.contains(&format!(" {token} ")))
        .map(|token| {
            let clean = token
                .strip_prefix("window.")
                .or_else(|| token.strip_prefix("globalThis."))
                .unwrap_or(token);
            clean
                .chars()
                .take_while(|c| c.is_ascii_alphanumeric() || *c == '_')
                .collect()
        })
        .unwrap_or_default()
}

/// Render the capsule with strict section caps and all spare bytes for the DOM map.
pub fn format_post_compact_capsule(input: &PostCompactCapsuleInput, max_bytes: usize) -> String {
    let scale = |base: usize| {
        if max_bytes >= 6144 {
            base
        } else {
            max_bytes * base / 6144
        }
    };
    let mut out = bounded_section(
        &[
            "[hkit] POST-COMPACT CAPSULE (ground truth; overrides prose summary)".to_string(),
            "Read with `read` using offset/limit; never re-read whole files.".to_string(),
        ],
        scale(280),
    );
    let mut verify = vec!["[verify]".to_string()];
    verify.extend(input.verdict.iter().map(|v| format!("verdict={v}")));
    verify.extend(input.summary.iter().map(|s| format!("summary={s}")));
    if input.tree_stale {
        verify.push("[STALE]".to_string());
    }
    if let Some(log) = &input.last_fail_log {
        verify.push(crate::output::extract_failure_essential(log, 900).replace('\n', " | "));
    }
    verify.extend(input.verify_commands.iter().cloned());
    out.push_str(&bounded_section(&verify, scale(1400)));

    let mut delta = vec!["[git+jit]".to_string()];
    for line in &input.git_status {
        delta.push(format!("status {line}"));
    }
    for line in &input.git_diff_stat {
        delta.push(format!("diff {line}"));
    }
    for path in &input.jit_changed_files {
        delta.push(format!("jit {path}"));
    }
    for d in &input.jit_diagnostics {
        delta.push(format!(
            "diag {}:{} [{}] {}",
            d.path, d.line, d.severity, d.message
        ));
    }
    out.push_str(&bounded_section(&delta, scale(900)));

    let mut dom = vec!["[dom+symbols]".to_string()];
    let mut missing_bytes = 0;
    for alert in &input.missing_dom_ids {
        if missing_bytes + alert.len() + 1 > 400 {
            break;
        }
        dom.push(alert.clone());
        missing_bytes += alert.len() + 1;
    }
    for file in &input.files {
        let (mut ids, mut testids) = (Vec::new(), Vec::new());
        for a in &file.anchors {
            if a.kind == DomAnchorKind::Id {
                ids.push(format!("#{}:{}", a.name, a.line));
            } else {
                testids.push(format!("{}:{}", a.name, a.line));
            }
        }
        let syms: Vec<String> = file
            .symbols
            .iter()
            .map(|s| format!("{}:{}", symbol_name(&s.signature), s.line))
            .collect();
        let mut parts = Vec::new();
        if !ids.is_empty() {
            parts.push(format!("[ids: {}]", ids.join(" ")));
        }
        if !testids.is_empty() {
            parts.push(format!("[testids: {}]", testids.join(" ")));
        }
        if !syms.is_empty() {
            parts.push(format!("[syms: {}]", syms.join(" ")));
        }
        dom.push(format!(
            "- `{}` ({}): {}",
            file.path,
            file.lines,
            parts.join(" ")
        ));
    }
    let budget = max_bytes.saturating_sub(out.len());
    out.push_str(&bounded_section(&dom, budget));
    out
}

#[cfg(test)]
#[path = "intel_tests.rs"]
mod tests;
