//! Sans-IO check that relative Markdown links resolve to tracked files (HG-DOC-LINK).

use crate::contract::{is_legacy_path, ContractFinding};
use std::collections::BTreeSet;

/// One `HG-DOC-LINK` finding per relative link whose target is not a tracked file or
/// directory. `docs` holds `(repo-relative path, text)`; legacy docs are not checked.
pub fn dead_links(
    docs: &[(String, String)],
    repo_files: &BTreeSet<String>,
    legacy: &[String],
) -> Vec<ContractFinding> {
    let mut out = Vec::new();
    for (path, text) in docs {
        if is_legacy_path(path, legacy) {
            continue;
        }
        let dir = path.rsplit_once('/').map_or("", |(dir, _)| dir);
        for (line, target) in relative_links(text) {
            let resolved = resolve(dir, &target);
            if resolved.as_deref().is_some_and(|p| exists(p, repo_files)) {
                continue;
            }
            out.push(ContractFinding {
                rule_id: "HG-DOC-LINK".to_string(),
                path: path.clone(),
                line: Some(line),
                hint: Some("point the link at a tracked file or drop it".to_string()),
                suggested_command: None,
                skipped: false,
                message: match resolved {
                    Some(p) => format!("link '{target}' resolves to missing '{p}'"),
                    None => format!("link '{target}' leaves the repository"),
                },
            });
        }
    }
    out
}

/// `(1-based line, target)` of every inline link or image outside code, minus URLs and
/// same-page anchors. The target drops its `#fragment` and `?query`.
pub fn relative_links(text: &str) -> Vec<(usize, String)> {
    let mut out = Vec::new();
    let mut fence: Option<&str> = None;
    for (index, line) in text.lines().enumerate() {
        let trimmed = line.trim_start();
        let marker = ["```", "~~~"].into_iter().find(|m| trimmed.starts_with(m));
        match (fence, marker) {
            (None, Some(m)) => fence = Some(m),
            (Some(open), Some(m)) if open == m => fence = None,
            _ => {}
        }
        if fence.is_some() || marker.is_some() {
            continue;
        }
        for raw in inline_targets(&strip_code_spans(line)) {
            let target = raw.split(['#', '?']).next().unwrap_or_default();
            if target.is_empty() || has_scheme(target) {
                continue;
            }
            out.push((index + 1, percent_decode(target)));
        }
    }
    out
}

fn strip_code_spans(line: &str) -> String {
    let mut out = String::new();
    for (i, part) in line.split('`').enumerate() {
        if i % 2 == 0 {
            out.push_str(part);
        }
    }
    out
}

/// Targets of `[text](target)` and `[text](<target> "title")` on one line.
fn inline_targets(line: &str) -> Vec<String> {
    let mut out = Vec::new();
    let mut rest = line;
    while let Some(at) = rest.find("](") {
        rest = &rest[at + 2..];
        let body = rest.trim_start();
        let target = if let Some(inner) = body.strip_prefix('<') {
            inner.split('>').next().unwrap_or_default()
        } else {
            let end = body
                .find(|c: char| c == ')' || c.is_whitespace())
                .unwrap_or(body.len());
            &body[..end]
        };
        out.push(target.to_string());
    }
    out
}

fn has_scheme(target: &str) -> bool {
    match target.split_once(':') {
        Some((scheme, _)) => {
            !scheme.is_empty()
                && !scheme.contains('/')
                && scheme
                    .chars()
                    .all(|c| c.is_ascii_alphanumeric() || "+.-".contains(c))
        }
        None => false,
    }
}

fn percent_decode(target: &str) -> String {
    let bytes = target.as_bytes();
    let mut out = Vec::with_capacity(bytes.len());
    let mut i = 0;
    while i < bytes.len() {
        let hex = bytes
            .get(i + 1..i + 3)
            .and_then(|h| std::str::from_utf8(h).ok());
        match (bytes[i], hex.and_then(|h| u8::from_str_radix(h, 16).ok())) {
            (b'%', Some(byte)) => {
                out.push(byte);
                i += 3;
            }
            (byte, _) => {
                out.push(byte);
                i += 1;
            }
        }
    }
    String::from_utf8_lossy(&out).into_owned()
}

/// Repo-relative path of `target` linked from a doc in `dir`; `None` when it climbs
/// above the root. A leading `/` is the repo root, as GitHub renders it.
pub fn resolve(dir: &str, target: &str) -> Option<String> {
    let start = if target.starts_with('/') { "" } else { dir };
    let mut parts: Vec<&str> = start.split('/').filter(|p| !p.is_empty()).collect();
    for part in target.split('/') {
        match part {
            "" | "." => {}
            ".." => {
                parts.pop()?;
            }
            name => parts.push(name),
        }
    }
    Some(parts.join("/"))
}

fn exists(path: &str, repo_files: &BTreeSet<String>) -> bool {
    if path.is_empty() || repo_files.contains(path) {
        return true;
    }
    let prefix = format!("{path}/");
    repo_files
        .range(prefix.clone()..)
        .next()
        .is_some_and(|file| file.starts_with(&prefix))
}

#[cfg(test)]
#[path = "doc_links_tests.rs"]
mod tests;
