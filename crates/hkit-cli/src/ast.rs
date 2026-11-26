//! CLI-only `tree-sitter` repo graph: spans, imports, and route tokens.
//! Core stays 100% Sans-IO; this module owns the parser and cached queries.
#![forbid(unsafe_code)]
#![deny(clippy::unwrap_used, clippy::expect_used, clippy::panic)]

use hkit_core::comment::classify_comment;
use hkit_core::{compose_router_prefix, normalize_route_key, RouteRole, RouteToken, SymbolSpan};
use serde::{Deserialize, Serialize};
use std::collections::BTreeMap;
use std::sync::OnceLock;
use tree_sitter::{Language, Node, Parser, Query, QueryCursor, StreamingIterator};

#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
pub(crate) struct FileFacts {
    pub spans: Vec<SymbolSpan>,
    pub imports: Vec<String>,
    pub routes: Vec<RouteToken>,
}

static QUERIES: [OnceLock<Option<Query>>; 5] = [
    OnceLock::new(),
    OnceLock::new(),
    OnceLock::new(),
    OnceLock::new(),
    OnceLock::new(),
];

fn dialect(path: &str) -> Option<(usize, Language, &'static str)> {
    Some(match path.rsplit('.').next()? {
        "rs" => (
            0,
            tree_sitter_rust::LANGUAGE.into(),
            include_str!("../queries/rust.scm"),
        ),
        "py" => (
            1,
            tree_sitter_python::LANGUAGE.into(),
            include_str!("../queries/python.scm"),
        ),
        "js" | "jsx" => (
            2,
            tree_sitter_javascript::LANGUAGE.into(),
            include_str!("../queries/js.scm"),
        ),
        "ts" => (
            3,
            tree_sitter_typescript::LANGUAGE_TYPESCRIPT.into(),
            include_str!("../queries/ts.scm"),
        ),
        "tsx" => (
            4,
            tree_sitter_typescript::LANGUAGE_TSX.into(),
            include_str!("../queries/ts.scm"),
        ),
        _ => return None,
    })
}

/// Extract repo-graph facts from one file. No filesystem I/O; queries are cached per dialect.
pub(crate) fn extract_file_facts(rel_path: &str, src: &str) -> FileFacts {
    let Some((d, lang, scm)) = dialect(rel_path) else {
        return FileFacts::default();
    };
    let Some(q) = QUERIES[d]
        .get_or_init(|| Query::new(&lang, scm).ok())
        .as_ref()
    else {
        return FileFacts::default();
    };
    let mut parser = Parser::new();
    if parser.set_language(&lang).is_err() {
        return FileFacts::default();
    }
    let Some(tree) = parser.parse(src, None) else {
        return FileFacts::default();
    };
    let bytes = src.as_bytes();
    let mut cursor = QueryCursor::new();
    let mut matches = cursor.matches(q, tree.root_node(), bytes);
    let mut facts = FileFacts::default();
    let mut prefixes: Vec<String> = Vec::new();
    let mut declares: Vec<(String, String)> = Vec::new();
    let mut skip: Vec<(usize, usize)> = Vec::new();
    let mut uses: Vec<(usize, usize, String)> = Vec::new();
    while let Some(m) = matches.next() {
        let (mut sp, mut nm, mut imp, mut rt, mut mth) = (None, None, None, None, None);
        let (mut use_node, mut deco, mut pfx, mut kw, mut router) = (None, None, None, None, None);
        for cap in m.captures() {
            let Ok(text) = cap.node.utf8_text(bytes) else {
                continue;
            };
            let (a, b) = (cap.node.start_byte(), cap.node.end_byte());
            match q.capture_names()[cap.index as usize] {
                "sp" => sp = Some(cap.node),
                "nm" => nm = Some(text),
                "imp" => imp = Some(text),
                "rt" => rt = Some(text),
                "mth" => mth = Some(text),
                "use" => use_node = Some((a, b, text)),
                "deco" => deco = Some((a, b)),
                "pfxstr" => {
                    pfx = Some(text);
                    deco = Some((a, b));
                }
                "kw" => kw = Some(text),
                "router2" => router = Some(text),
                _ => {}
            }
        }
        push_span(&mut facts, rel_path, sp, nm);
        if let Some(module) = imp.and_then(clean_import) {
            facts.imports.push(module);
        }
        if let (Some(text), Some(method)) = (rt, mth.and_then(http_method)) {
            if let Some(key) = route_key(text) {
                declares.push((key, method));
            }
        }
        if let (Some(text), Some("prefix")) = (pfx, kw) {
            if router.is_some_and(|r| r.to_ascii_lowercase().contains("router")) {
                if let Some(prefix) = route_key(text) {
                    prefixes.push(prefix);
                }
            }
        }
        if let Some((a, b, text)) = use_node {
            uses.push((a, b, text.to_string()));
        }
        if let Some(range) = deco {
            skip.push(range);
        }
    }
    let router_prefix = prefixes.first().map(String::as_str);
    for (key, method) in declares {
        let full = compose_router_prefix(router_prefix, &key).unwrap_or(key);
        facts.routes.push(RouteToken {
            role: RouteRole::Declares,
            key: full,
            method: Some(method),
        });
    }
    for (a, b, text) in uses {
        if !skip.iter().any(|(s, e)| a >= *s && b <= *e) {
            if let Some(key) = route_key(&text) {
                facts.routes.push(RouteToken {
                    role: RouteRole::Uses,
                    key,
                    method: None,
                });
            }
        }
    }
    finalize(&mut facts);
    facts
}

fn push_span(facts: &mut FileFacts, path: &str, node: Option<Node<'_>>, name: Option<&str>) {
    if let (Some(node), Some(name)) = (node, name) {
        facts.spans.push(SymbolSpan {
            path: path.to_string(),
            start_line: node.start_position().row as u32 + 1,
            end_line: node.end_position().row as u32 + 1,
            kind: span_kind(node.kind()).to_string(),
            name: name.to_string(),
        });
    }
}

fn finalize(facts: &mut FileFacts) {
    let mut spans: BTreeMap<(String, String, u32), SymbolSpan> = BTreeMap::new();
    for s in facts.spans.drain(..) {
        let key = (s.name.clone(), s.kind.clone(), s.end_line);
        let slot = spans.entry(key).or_insert_with(|| s.clone());
        if s.start_line < slot.start_line {
            *slot = s;
        }
    }
    facts.spans = spans.into_values().collect();
    facts.spans.sort_by_key(|s| (s.start_line, s.name.clone()));
    facts.imports.sort();
    facts.imports.dedup();
    facts
        .routes
        .sort_by(|a, b| a.key.cmp(&b.key).then_with(|| a.method.cmp(&b.method)));
    facts.routes.dedup();
}

fn span_kind(k: &str) -> &'static str {
    match k {
        "struct_item" | "class_definition" | "class_declaration" => "class",
        "enum_item" => "enum",
        "trait_item" => "trait",
        "mod_item" => "mod",
        "method_definition" | "field_definition" | "public_field_definition" => "method",
        _ => "fn",
    }
}

fn http_method(raw: &str) -> Option<String> {
    const METHODS: &[&str] = &["GET", "POST", "PUT", "PATCH", "DELETE", "HEAD", "OPTIONS"];
    let up = raw.to_ascii_uppercase();
    METHODS.contains(&up.as_str()).then_some(up)
}

fn route_key(text: &str) -> Option<String> {
    normalize_route_key(&literal(text)?)
}

/// Strip string delimiters/prefixes; map `{expr}` / `${expr}` interpolation to `:`.
fn literal(text: &str) -> Option<String> {
    let mut t = text.trim();
    while t.len() > 1 && "frbuFRBU".contains(&t[..1]) && b"\"'`".contains(&t.as_bytes()[1]) {
        t = &t[1..];
    }
    let t = t.trim_matches(|c| c == '"' || c == '\'' || c == '`');
    let (mut out, mut chars, mut depth) =
        (String::with_capacity(t.len()), t.chars().peekable(), 0usize);
    while let Some(c) = chars.next() {
        match (depth, c) {
            (0, '$') if chars.peek() == Some(&'{') => {
                chars.next();
                depth = 1;
            }
            (0, '{') => depth = 1,
            (0, _) => out.push(c),
            (_, '{') => depth += 1,
            (_, '}') => {
                depth -= 1;
                if depth == 0 {
                    out.push(':');
                }
            }
            (_, _) => {}
        }
    }
    Some(out)
}

fn clean_import(text: &str) -> Option<String> {
    let mut t = text.trim().trim_end_matches(';').trim();
    for p in ["pub ", "use ", "from ", "import "] {
        if let Some(rest) = t.strip_prefix(p) {
            t = rest.trim();
            break;
        }
    }
    let t = t.split(" import ").next().unwrap_or(t);
    let t = t.split(" as ").next().unwrap_or(t).trim();
    let t = t.trim_matches(['"', '\'', '`', ' ']);
    let t = t.split([' ', '{']).next().unwrap_or(t);
    let t = t.trim_end_matches(':');
    (!t.is_empty()).then(|| t.to_string())
}

/// Count slop lines in the comments of one source file (AC-11 collection side).
pub(crate) fn count_comment_slop(rel_path: &str, src: &str) -> u32 {
    if is_test_path(rel_path) {
        return 0;
    }
    let Some((d, lang, scm)) = dialect(rel_path) else {
        return 0;
    };
    let Some(q) = QUERIES[d]
        .get_or_init(|| Query::new(&lang, scm).ok())
        .as_ref()
    else {
        return 0;
    };
    let mut parser = Parser::new();
    if parser.set_language(&lang).is_err() {
        return 0;
    }
    let Some(tree) = parser.parse(src, None) else {
        return 0;
    };
    let cfg_test_at = if d == 0 {
        src.find("#[cfg(test)]")
    } else {
        None
    };
    let bytes = src.as_bytes();
    let mut cursor = QueryCursor::new();
    let mut matches = cursor.matches(q, tree.root_node(), bytes);
    let mut count = 0u32;
    while let Some(m) = matches.next() {
        for cap in m.captures() {
            if q.capture_names()[cap.index as usize] != "comment" {
                continue;
            }
            if cfg_test_at.is_some_and(|at| cap.node.start_byte() >= at) {
                continue;
            }
            let Ok(text) = cap.node.utf8_text(bytes) else {
                continue;
            };
            count += slop_in_comment(text, d);
        }
    }
    count
}

fn is_test_path(path: &str) -> bool {
    let name = path.rsplit('/').next().unwrap_or(path);
    path.starts_with("tests/")
        || path.contains("/tests/")
        || name.ends_with("_tests.rs")
        || name.starts_with("test_")
}

fn is_doc_comment(text: &str, d: usize) -> bool {
    if d == 0 {
        text.starts_with("///")
            || text.starts_with("//!")
            || text.starts_with("/**")
            || text.starts_with("/*!")
    } else {
        (d == 2 || d == 3 || d == 4) && text.starts_with("/**")
    }
}

fn slop_in_comment(text: &str, d: usize) -> u32 {
    let t = text.trim();
    if is_doc_comment(t, d) {
        return 0;
    }
    if let Some(inner) = t
        .strip_prefix("/*")
        .and_then(|rest| rest.strip_suffix("*/"))
    {
        return inner
            .lines()
            .map(|line| {
                let l = line.trim();
                l.strip_prefix('*').unwrap_or(l).trim()
            })
            .filter(|line| classify_comment(line).is_some())
            .count() as u32;
    }
    let body = t
        .strip_prefix("//")
        .or_else(|| t.strip_prefix('#'))
        .unwrap_or(t);
    u32::from(classify_comment(body.trim()).is_some())
}

#[cfg(test)]
mod tests {
    use super::count_comment_slop;

    // SPEC-H06:AC-11
    #[test]
    fn count_comment_slop_table() {
        let cases: &[(&str, &str, u32)] = &[
            (
                "src/lib.rs",
                "// ========================================\n// TODO: improve this\n// Stripe retries webhooks for 3 days; dedupe by event id.\npub fn alpha() {}\n",
                2,
            ),
            (
                "src/lib.rs",
                "/// ===== doc =====\n//! ===== inner doc =====\n/** ===== outer block ===== */\n/*! ===== inner block ===== */\npub fn beta() {}\n",
                0,
            ),
            (
                "src/lib.rs",
                "#[cfg(test)]\n// ========================================\nmod tests {}\n",
                0,
            ),
            (
                "src/lib.rs",
                "// ========================================\n#[cfg(test)]\n// ========================================\nmod tests {}\n",
                1,
            ),
            ("src/routes.py", "# ---- Routes ----\n", 1),
            ("src/app.ts", "/** === doc block === */\n// 🚀 ship\n", 1),
            ("src/foo_tests.rs", "// ========================================\n", 0),
            ("src/test_helper.py", "# ---- Routes ----\n", 0),
            ("src/foo.go", "// ========================================\n", 0),
            (
                "src/lib.rs",
                "/*\n * ========================================\n * Stripe retries webhooks for 3 days; dedupe by event id.\n */\n",
                1,
            ),
            (
                "src/app.ts",
                "/*\n * ========================================\n */\n",
                1,
            ),
            ("tests/foo.rs", "// ========================================\n", 0),
        ];
        for (path, src, expected) in cases {
            assert_eq!(
                count_comment_slop(path, src),
                *expected,
                "slop for {path}: {src:?}"
            );
        }
    }
}
