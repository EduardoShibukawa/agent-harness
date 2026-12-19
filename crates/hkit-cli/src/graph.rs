//! Read-only dependency graph builder for `hkit graph` (SPEC-H69 T01-T03).
//!
//! Rust, Python and TypeScript/JavaScript use the existing `ast` facts.
//! Elixir and Go use a small line-based import fallback until dedicated
//! tree-sitter queries exist; the fallback is intentionally conservative.

use std::collections::{BTreeMap, BTreeSet};
use std::path::{Path, PathBuf};

use crate::ast::extract_file_facts;
use crate::util;
use serde::{Deserialize, Serialize};

use crate::layers;

/// A node in the dependency graph (currently one per source file).
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Node {
    pub id: String,
    pub kind: String,
    pub path: String,
}

/// A directed import edge from a file to an imported module.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Edge {
    pub from: String,
    pub to: String,
}

/// A rustc-style diagnostic emitted by the graph.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Diagnostic {
    pub file: String,
    pub line: usize,
    pub col: usize,
    pub severity: String,
    pub message: String,
    pub code: String,
}

/// Walk the repo read-only and return deterministic nodes and edges.
pub fn build_graph(repo: &Path) -> (Vec<Node>, Vec<Edge>) {
    build_graph_with_limit(repo, usize::MAX)
}

pub fn build_graph_with_limit(repo: &Path, max_files: usize) -> (Vec<Node>, Vec<Edge>) {
    let mut nodes_map: BTreeMap<String, Node> = BTreeMap::new();
    let mut edges_set: BTreeSet<(String, String)> = BTreeSet::new();
    let files = collect_source_files(repo);
    let files: Vec<PathBuf> = files.into_iter().take(max_files).collect();

    for file_path in files {
        let Ok(content) = std::fs::read_to_string(&file_path) else {
            continue;
        };
        let rel = util::rel(repo, &file_path);
        let kind = file_kind(&file_path);

        nodes_map.insert(
            rel.clone(),
            Node {
                id: rel.clone(),
                kind: kind.clone(),
                path: rel.clone(),
            },
        );

        for import in extract_file_facts(&rel, &content).imports {
            edges_set.insert((rel.clone(), normalize_import(&import)));
        }
        fallback_imports(&rel, &content, &kind, &mut edges_set);
    }

    let nodes = nodes_map.into_values().collect();
    let edges = edges_set
        .into_iter()
        .map(|(from, to)| Edge { from, to })
        .collect();
    (nodes, edges)
}

/// Incremental variant: re-use `.storage/graph-cache.json` and only re-parse
/// files whose blake3 hash changed.
pub fn build_graph_incremental(repo: &Path) -> (Vec<Node>, Vec<Edge>) {
    let cache_path = repo.join(".storage/graph-cache.json");
    let mut cache: BTreeMap<String, String> = std::fs::read_to_string(&cache_path)
        .ok()
        .and_then(|raw| serde_json::from_str(&raw).ok())
        .unwrap_or_default();
    let mut dirty = false;

    let mut nodes_map: BTreeMap<String, Node> = BTreeMap::new();
    let mut edges_set: BTreeSet<(String, String)> = BTreeSet::new();

    for file_path in collect_source_files(repo) {
        let rel = util::rel(repo, &file_path);
        let Ok(bytes) = std::fs::read(&file_path) else {
            continue;
        };
        let hash = blake3::hash(&bytes).to_hex().to_string();
        let kind = file_kind(&file_path);

        // Cache hit: skip re-parsing content; but we still need edges. Since the
        // cache only stores hashes in this MVP, fall back to re-parse always
        // when hash differs; otherwise reuse stored edges if present.
        let cached_edges: Option<Vec<String>> = cache
            .get(&format!("{rel}::edges"))
            .and_then(|v| serde_json::from_str(v).ok());
        let need_parse = cache.get(&rel) != Some(&hash) || cached_edges.is_none();

        nodes_map.insert(
            rel.clone(),
            Node {
                id: rel.clone(),
                kind: kind.clone(),
                path: rel.clone(),
            },
        );

        if need_parse {
            let content = String::from_utf8_lossy(&bytes).to_string();
            let mut file_edges: Vec<String> = Vec::new();
            for import in extract_file_facts(&rel, &content).imports {
                let n = normalize_import(&import);
                edges_set.insert((rel.clone(), n.clone()));
                file_edges.push(n);
            }
            // fallback
            let mut tmp_set = BTreeSet::new();
            fallback_imports(&rel, &content, &kind, &mut tmp_set);
            for (f, t) in &tmp_set {
                edges_set.insert((f.clone(), t.clone()));
                file_edges.push(t.clone());
            }
            cache.insert(rel.clone(), hash);
            if let Ok(j) = serde_json::to_string(&file_edges) {
                cache.insert(format!("{rel}::edges"), j);
            }
            dirty = true;
        } else if let Some(es) = cached_edges {
            for t in es {
                edges_set.insert((rel.clone(), t));
            }
        }
    }

    if dirty {
        let _ = std::fs::create_dir_all(repo.join(".storage"));
        if let Ok(j) = serde_json::to_string_pretty(&cache) {
            let tmp = cache_path.with_extension("json.tmp");
            let _ = std::fs::write(&tmp, j).and_then(|()| std::fs::rename(&tmp, &cache_path));
        }
    }

    let nodes = nodes_map.into_values().collect();
    let edges = edges_set
        .into_iter()
        .map(|(from, to)| Edge { from, to })
        .collect();
    (nodes, edges)
}

fn collect_source_files(repo: &Path) -> Vec<PathBuf> {
    let skip: BTreeSet<&str> = layers::SKIP_DIRS.iter().copied().collect();
    let allowed: BTreeSet<&str> = ["rs", "py", "js", "jsx", "ts", "tsx", "ex", "exs", "go"]
        .into_iter()
        .collect();
    let mut out = Vec::new();
    let mut stack = vec![repo.to_path_buf()];

    while let Some(dir) = stack.pop() {
        let Ok(entries) = std::fs::read_dir(&dir) else {
            continue;
        };
        for entry in entries.flatten() {
            let path = entry.path();
            if path.is_dir() {
                let name = entry.file_name().to_string_lossy().to_string();
                if !skip.contains(&name.as_str()) {
                    stack.push(path);
                }
            } else if path
                .extension()
                .and_then(|e| e.to_str())
                .is_some_and(|ext| allowed.contains(ext))
            {
                out.push(path);
            }
        }
    }

    out.sort();
    out.dedup();
    out
}

fn file_kind(path: &Path) -> String {
    match path.extension().and_then(|e| e.to_str()) {
        Some("rs") => "rust",
        Some("py") => "python",
        Some("js") | Some("jsx") => "javascript",
        Some("ts") | Some("tsx") => "typescript",
        Some("ex") | Some("exs") => "elixir",
        Some("go") => "go",
        _ => "unknown",
    }
    .to_string()
}

fn normalize_import(imported: &str) -> String {
    imported.trim().trim_start_matches(['.', '/']).to_string()
}

fn fallback_imports(rel: &str, content: &str, kind: &str, edges: &mut BTreeSet<(String, String)>) {
    match kind {
        "elixir" => elixir_imports(rel, content, edges),
        "go" => go_imports(rel, content, edges),
        _ => {}
    }
}

fn elixir_imports(rel: &str, content: &str, edges: &mut BTreeSet<(String, String)>) {
    for line in content.lines() {
        let line = line.trim();
        for prefix in ["import ", "require ", "alias ", "use "] {
            if let Some(rest) = line.strip_prefix(prefix) {
                let module = rest
                    .split(|c: char| c.is_whitespace() || c == ',')
                    .next()
                    .unwrap_or("");
                if !module.is_empty() && !module.starts_with("__") {
                    edges.insert((rel.to_string(), module.to_string()));
                }
                break;
            }
        }
    }
}

fn go_imports(rel: &str, content: &str, edges: &mut BTreeSet<(String, String)>) {
    let mut in_block = false;
    for line in content.lines() {
        let line = line.trim();
        if in_block {
            if line.starts_with(')') {
                in_block = false;
            } else if let Some(module) = first_quoted(line) {
                edges.insert((rel.to_string(), module.to_string()));
            }
            continue;
        }
        let Some(rest) = line.strip_prefix("import ") else {
            continue;
        };
        let rest = rest.trim();
        if rest.starts_with('(') {
            in_block = true;
            if let Some(module) = first_quoted(rest) {
                edges.insert((rel.to_string(), module.to_string()));
            }
        } else if let Some(module) = first_quoted(rest) {
            edges.insert((rel.to_string(), module.to_string()));
        }
    }
}

fn first_quoted(text: &str) -> Option<&str> {
    let start = text.find('"')? + 1;
    let end = text[start..].find('"')?;
    Some(&text[start..start + end])
}

// ---------- Query (T02) ----------

/// Find files/modules that reference a symbol (substring match on edges' targets
/// and node paths).
pub fn find_symbol(nodes: &[Node], edges: &[Edge], name: &str) -> Vec<String> {
    let mut out: BTreeSet<String> = BTreeSet::new();
    for e in edges {
        if e.to.contains(name) {
            out.insert(e.from.clone());
        }
    }
    for n in nodes {
        if n.path.contains(name) || n.id.contains(name) {
            out.insert(n.path.clone());
        }
    }
    out.into_iter().collect()
}

pub fn find_module(nodes: &[Node], edges: &[Edge], name: &str) -> Vec<String> {
    let mut out: BTreeSet<String> = BTreeSet::new();
    for e in edges {
        if e.to == name || e.to.ends_with(name) {
            out.insert(e.from.clone());
        }
        if e.from.contains(name) {
            out.insert(e.from.clone());
        }
    }
    for n in nodes {
        if n.id == name || n.path == name || n.path.contains(name) {
            out.insert(n.path.clone());
        }
    }
    out.into_iter().collect()
}

/// Parse a query expression like "symbol=alpha", "module=foo", "file=bar.rs".
pub fn query(nodes: &[Node], edges: &[Edge], expr: &str) -> Vec<String> {
    if let Some((k, v)) = expr.split_once('=') {
        match k.trim() {
            "symbol" => find_symbol(nodes, edges, v.trim()),
            "module" => find_module(nodes, edges, v.trim()),
            "file" => {
                let mut out: BTreeSet<String> = BTreeSet::new();
                for e in edges {
                    if e.from.contains(v.trim()) {
                        out.insert(format!("{} -> {}", e.from, e.to));
                    }
                }
                for n in nodes {
                    if n.path.contains(v.trim()) {
                        out.insert(n.path.clone());
                    }
                }
                out.into_iter().collect()
            }
            _ => find_symbol(nodes, edges, expr),
        }
    } else {
        find_symbol(nodes, edges, expr)
    }
}

// ---------- Cycle detection (T02) ----------

pub fn detect_cycles(_nodes: &[Node], edges: &[Edge]) -> Vec<Vec<String>> {
    // Build adjacency list over edge endpoints.
    let mut adj: BTreeMap<String, Vec<String>> = BTreeMap::new();
    for e in edges {
        adj.entry(e.from.clone()).or_default().push(e.to.clone());
    }
    for v in adj.values_mut() {
        v.sort();
        v.dedup();
    }

    let mut color: BTreeMap<String, u8> = BTreeMap::new(); // 0=white,1=gray,2=black
    let mut parent: BTreeMap<String, String> = BTreeMap::new();
    let mut cycles: Vec<Vec<String>> = Vec::new();

    for start in adj.keys().cloned().collect::<Vec<_>>() {
        if color.get(&start).copied().unwrap_or(0) != 0 {
            continue;
        }
        // iterative DFS
        let mut stack: Vec<(String, usize)> = vec![(start.clone(), 0)];
        color.insert(start.clone(), 1);
        while let Some((node, idx)) = stack.last().cloned() {
            let neighbors = adj.get(&node).cloned().unwrap_or_default();
            if idx < neighbors.len() {
                if let Some(slot) = stack.last_mut() {
                    slot.1 += 1;
                }
                let next = neighbors[idx].clone();
                match color.get(&next).copied().unwrap_or(0) {
                    0 => {
                        parent.insert(next.clone(), node.clone());
                        color.insert(next.clone(), 1);
                        stack.push((next, 0));
                    }
                    1 => {
                        // back edge -> cycle
                        let mut cycle = vec![next.clone()];
                        let mut cur = node.clone();
                        while cur != next {
                            cycle.push(cur.clone());
                            match parent.get(&cur) {
                                Some(p) => cur = p.clone(),
                                None => break,
                            }
                        }
                        cycle.reverse();
                        if !cycles.iter().any(|c| c == &cycle) {
                            cycles.push(cycle);
                        }
                    }
                    _ => {}
                }
            } else {
                color.insert(node.clone(), 2);
                stack.pop();
            }
        }
    }
    cycles
}

// alias

// ---------- Diagnostics (T03) ----------

pub fn diagnostics(nodes: &[Node], edges: &[Edge]) -> Vec<Diagnostic> {
    let mut out: Vec<Diagnostic> = Vec::new();
    // Cycles
    for cycle in detect_cycles(nodes, edges) {
        out.push(Diagnostic {
            file: cycle.first().cloned().unwrap_or_default(),
            line: 1,
            col: 1,
            severity: "error".to_string(),
            message: format!("dependency cycle: {}", cycle.join(" -> ")),
            code: "HG-GRAPH-CYCLE".to_string(),
        });
    }
    // Unused exports: nodes whose stem never appears in any edge target.
    for n in nodes {
        let base = n.path.rsplit('/').next().unwrap_or(&n.path);
        let stem = base.split('.').next().unwrap_or(base);
        if stem.len() < 3 {
            continue;
        }
        if base.contains("main")
            || base.contains("lib")
            || base.contains("mod")
            || base.contains("test")
            || n.path.contains("/tests/")
        {
            continue;
        }
        let used = edges.iter().any(|e| {
            e.to == n.id
                || e.to.ends_with(stem)
                || e.to.contains(&format!("::{}", stem))
                || e.to.contains(&format!("/{}", stem))
        });
        if !used {
            out.push(Diagnostic {
                file: n.path.clone(),
                line: 1,
                col: 1,
                severity: "warning".to_string(),
                message: format!("unused export: {}", n.id),
                code: "HG-GRAPH-UNUSED".to_string(),
            });
        }
    }
    // Boundary violations: edge crossing stacks (extension mismatch heuristic).
    for e in edges {
        let from_ext = e.from.rsplit('.').next().unwrap_or("");
        let to_ext = e.to.rsplit('.').next().unwrap_or("");
        let stacks = ["rs", "py", "ts", "tsx", "js", "jsx", "ex", "exs", "go"];
        if stacks.contains(&from_ext) && stacks.contains(&to_ext) && from_ext != to_ext {
            out.push(Diagnostic {
                file: e.from.clone(),
                line: 1,
                col: 1,
                severity: "warning".to_string(),
                message: format!("boundary violation: {} imports {}", e.from, e.to),
                code: "HG-GRAPH-BOUNDARY".to_string(),
            });
        }
    }
    // Sort stably by file, line, col, severity rank.
    out.sort_by(|a, b| {
        a.file
            .cmp(&b.file)
            .then(a.line.cmp(&b.line))
            .then(a.col.cmp(&b.col))
            .then(severity_rank(&a.severity).cmp(&severity_rank(&b.severity)))
    });
    out
}

fn severity_rank(s: &str) -> u8 {
    match s {
        "error" => 0,
        "warning" => 1,
        _ => 2,
    }
}

// ---------- Formatting ----------

/// One line per file: `path: imports: a, b` (imports sorted).
pub fn format_human(nodes: &[Node], edges: &[Edge]) -> String {
    let mut imports: BTreeMap<&str, Vec<&str>> = BTreeMap::new();
    for edge in edges {
        imports
            .entry(edge.from.as_str())
            .or_default()
            .push(edge.to.as_str());
    }
    for values in imports.values_mut() {
        values.sort_unstable();
    }
    nodes
        .iter()
        .map(|node| {
            let list = imports.get(node.path.as_str()).cloned().unwrap_or_default();
            format!(
                "{}: imports: {}",
                node.path,
                if list.is_empty() {
                    "_".to_string()
                } else {
                    list.join(", ")
                }
            )
        })
        .collect::<Vec<_>>()
        .join("\n")
}

pub fn format_cycles(diags: &[Diagnostic]) -> String {
    diags
        .iter()
        .map(|d| {
            format!(
                "{}:{}:{}: {}: {}",
                d.file, d.line, d.col, d.severity, d.message
            )
        })
        .collect::<Vec<_>>()
        .join("\n")
}

pub fn format_diag(diags: &[Diagnostic]) -> String {
    diags
        .iter()
        .map(|d| {
            format!(
                "{}:{}:{}: {}: {}",
                d.file, d.line, d.col, d.severity, d.message
            )
        })
        .collect::<Vec<_>>()
        .join("\n")
}

/// Convert the graph to a JSON string.
pub fn to_json(nodes: &[Node], edges: &[Edge]) -> String {
    serde_json::to_string_pretty(&serde_json::json!({
        "nodes": nodes.iter().map(|n| serde_json::json!({
            "id": n.id,
            "kind": n.kind,
            "path": n.path
        })).collect::<Vec<_>>(),
        "edges": edges.iter().map(|e| serde_json::json!({
            "from": e.from,
            "to": e.to
        })).collect::<Vec<_>>()
    }))
    .unwrap_or_default()
}

pub fn to_json_with_diagnostics(nodes: &[Node], edges: &[Edge], diags: &[Diagnostic]) -> String {
    serde_json::to_string_pretty(&serde_json::json!({
        "nodes": nodes.iter().map(|n| serde_json::json!({
            "id": n.id,
            "kind": n.kind,
            "path": n.path
        })).collect::<Vec<_>>(),
        "edges": edges.iter().map(|e| serde_json::json!({
            "from": e.from,
            "to": e.to
        })).collect::<Vec<_>>(),
        "diagnostics": diags.iter().map(|d| serde_json::json!({
            "file": d.file,
            "line": d.line,
            "col": d.col,
            "severity": d.severity,
            "message": d.message,
            "code": d.code
        })).collect::<Vec<_>>()
    }))
    .unwrap_or_default()
}

// alias already provided as detect_cycles above

pub struct GraphOptions {
    pub query: Option<String>,
    pub cycles: bool,
    pub diag: bool,
    pub incremental: bool,
    pub max_files: usize,
}

pub fn run_graph(repo: &Path, json: bool, opts: GraphOptions, mode: u8) -> u8 {
    let query_expr = opts.query.as_deref();
    let cycles = opts.cycles;
    let diag = opts.diag;
    let incremental = opts.incremental;
    let max_files = opts.max_files;
    let (nodes, edges) = if incremental {
        build_graph_incremental(repo)
    } else if max_files < usize::MAX {
        build_graph_with_limit(repo, max_files)
    } else {
        build_graph(repo)
    };
    let mode_json = mode == 2;
    let mode_compact = mode == 1;
    let json_out = json || mode_json;
    if let Some(q) = query_expr {
        for line in query(&nodes, &edges, q) {
            println!("{}", line);
        }
        return 0;
    }
    if cycles {
        let diags: Vec<Diagnostic> = diagnostics(&nodes, &edges)
            .into_iter()
            .filter(|d| d.code == "HG-GRAPH-CYCLE")
            .collect();
        let out = if json_out {
            to_json_with_diagnostics(&nodes, &edges, &diags)
        } else {
            format_cycles(&diags)
        };
        println!("{}", out);
        return 0;
    }
    if diag {
        let diags = diagnostics(&nodes, &edges);
        let out = if json_out {
            to_json_with_diagnostics(&nodes, &edges, &diags)
        } else {
            format_diag(&diags)
        };
        println!("{}", out);
        return 0;
    }
    if json_out || mode_compact {
        println!("{}", to_json(&nodes, &edges));
    } else {
        println!("{}", format_human(&nodes, &edges));
    }
    0
}
