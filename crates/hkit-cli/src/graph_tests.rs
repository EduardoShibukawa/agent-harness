//! Tests for the minimal read-only graph command (SPEC-H69 T01).
#![forbid(unsafe_code)]
#![deny(clippy::unwrap_used, clippy::expect_used, clippy::panic)]

use crate::graph::{build_graph, format_human, to_json};
use std::fs;
use std::path::{Path, PathBuf};

fn temp_dir(tag: &str) -> PathBuf {
    let dir = std::env::temp_dir().join(format!("hkit-graph-{tag}-{}", std::process::id()));
    let _ = fs::remove_dir_all(&dir);
    let _ = fs::create_dir_all(dir.join("src"));
    dir
}

fn write_file(path: &Path, content: &str) {
    if let Some(parent) = path.parent() {
        let _ = fs::create_dir_all(parent);
    }
    assert!(fs::write(path, content).is_ok(), "write {path:?}");
}

fn file_list(root: &Path) -> Vec<PathBuf> {
    let mut out = Vec::new();
    let mut stack = vec![root.to_path_buf()];
    while let Some(dir) = stack.pop() {
        if let Ok(entries) = fs::read_dir(&dir) {
            for entry in entries.flatten() {
                let path = entry.path();
                if path.is_dir() {
                    stack.push(path);
                } else {
                    out.push(path);
                }
            }
        }
    }
    out.sort();
    out
}

#[test]
// SPEC-H69:AC-1 SPEC-H69:AC-6
fn graph_is_deterministic_and_sorted() {
    let repo = temp_dir("det");
    write_file(
        &repo.join("src/lib.rs"),
        "use crate::b;\nmod helper;\npub struct Config {}\n",
    );
    write_file(
        &repo.join("src/app.py"),
        "from fastapi import APIRouter\nimport os\n",
    );

    let (nodes1, edges1) = build_graph(&repo);
    let (nodes2, edges2) = build_graph(&repo);
    assert_eq!(nodes1, nodes2, "nodes must be deterministic");
    assert_eq!(edges1, edges2, "edges must be deterministic");
    assert!(
        nodes1.windows(2).all(|w| w[0].id <= w[1].id),
        "nodes must be sorted"
    );
    assert!(
        edges1
            .windows(2)
            .all(|w| (w[0].from.as_str(), w[0].to.as_str())
                <= (w[1].from.as_str(), w[1].to.as_str())),
        "edges must be sorted"
    );
    assert!(nodes1
        .iter()
        .any(|n| n.path == "src/lib.rs" && n.kind == "rust"));
    let _ = fs::remove_dir_all(&repo);
}

#[test]
// SPEC-H69:AC-2 SPEC-H69:AC-4
fn graph_json_has_nodes_and_edges() {
    let repo = temp_dir("json");
    write_file(
        &repo.join("src/lib.rs"),
        "use crate::b;\npub struct Config {}\n",
    );

    let (nodes, edges) = build_graph(&repo);
    let parsed: serde_json::Value =
        serde_json::from_str(&to_json(&nodes, &edges)).unwrap_or(serde_json::Value::Null);
    assert!(parsed.get("nodes").is_some(), "JSON must have nodes");
    assert!(parsed.get("edges").is_some(), "JSON must have edges");
    assert_eq!(parsed["nodes"].as_array().map(Vec::len), Some(1));
    assert_eq!(parsed["edges"].as_array().map(Vec::len), Some(1));
    let node = &parsed["nodes"][0];
    assert!(node.get("id").is_some() && node.get("kind").is_some() && node.get("path").is_some());
    let edge = &parsed["edges"][0];
    assert!(edge.get("from").is_some() && edge.get("to").is_some());
    let _ = fs::remove_dir_all(&repo);
}

#[test]
// SPEC-H69:AC-3 SPEC-H69:AC-4
fn graph_human_format_is_stable() {
    let repo = temp_dir("human");
    write_file(
        &repo.join("src/lib.rs"),
        "use crate::b;\npub struct Config {}\n",
    );
    let (nodes, edges) = build_graph(&repo);
    let human = format_human(&nodes, &edges);
    assert!(human.contains("src/lib.rs: imports: crate::b"), "{human}");
    let _ = fs::remove_dir_all(&repo);
}

#[test]
// SPEC-H69:AC-5
fn graph_is_read_only() {
    let repo = temp_dir("ro");
    let file = repo.join("src/lib.rs");
    write_file(&file, "pub fn foo() {}\n");
    let before = fs::read_to_string(&file).unwrap_or_default();
    let before_files = file_list(&repo);

    let _ = build_graph(&repo);

    assert_eq!(fs::read_to_string(&file).unwrap_or_default(), before);
    assert_eq!(file_list(&repo), before_files, "no files created");
    let _ = fs::remove_dir_all(&repo);
}

#[test]
fn elixir_fallback_edges_start_from_file() {
    let repo = temp_dir("ex");
    write_file(
        &repo.join("web.ex"),
        "defmodule MyApp.Web do\n  import Phoenix.Endpoint\n  require Logger\nend\n",
    );
    let (_, edges) = build_graph(&repo);
    assert!(edges
        .iter()
        .any(|e| e.from == "web.ex" && e.to == "Phoenix.Endpoint"));
    assert!(edges.iter().any(|e| e.from == "web.ex" && e.to == "Logger"));
    assert!(
        !edges.iter().any(|e| e.to == "MyApp.Web"),
        "defmodule is not an import"
    );
    let _ = fs::remove_dir_all(&repo);
}

#[test]
fn go_fallback_handles_import_blocks() {
    let repo = temp_dir("go");
    write_file(
        &repo.join("main.go"),
        "package main\n\nimport (\n\t\"fmt\"\n\t\"os\"\n)\n\nfunc main() {}\n",
    );
    let (_, edges) = build_graph(&repo);
    assert!(edges.iter().any(|e| e.from == "main.go" && e.to == "fmt"));
    assert!(edges.iter().any(|e| e.from == "main.go" && e.to == "os"));
    let _ = fs::remove_dir_all(&repo);
}
