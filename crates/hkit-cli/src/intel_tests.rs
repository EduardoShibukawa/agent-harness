// SPEC-H31:AC-1 — pure symbol-map builder. Wired in T02 via `mod extra_tests`.
// SPEC-H31:AC-2 — generator CLI behavior; SPEC-H31:AC-3 — dedicated CLI surface.

use super::*;
use crate::cli::{Cli, Commands};
use clap::Parser;
use hkit_core::{
    build_symbol_map, extract_capsule_symbols, extract_dom_contract, find_missing_dom_ids,
    format_post_compact_capsule, CapsuleFileSummary, DomAnchor, DomAnchorKind,
    PostCompactCapsuleInput,
};

#[test]
// SPEC-H31:AC-1 — pure builder: exact header, name:line symbols, caps, determinism.
fn test_symbol_map_header_is_exact() {
    let map = build_symbol_map(&[], 10_000);
    let lines: Vec<&str> = map.lines().collect();
    assert_eq!(lines.len(), 4, "3 header lines + blank: {map:?}");
    assert_eq!(lines[0], "# Large-file map (hkit, generated)");
    assert_eq!(
        lines[1],
        "Big files below: read only the range you need (`read` with offset/limit) using these symbol lines."
    );
    assert_eq!(lines[2], "Format: `path` (lines): symbol:line …");
    assert_eq!(lines[3], "");
}

#[test]
fn test_symbol_map_names_lines_and_hidden_symbols() {
    let src =
        "pub async fn foo() {}\nfn private() {}\npub struct Bar;\npub async fn _hidden() {}\n";
    let files = [("src/lib.rs".to_string(), src.to_string())];
    let map = build_symbol_map(&files, 10_000);
    assert_eq!(map.lines().nth(4), Some("- `src/lib.rs` (4): foo:1 Bar:3"));
    assert!(!map.contains("_hidden"), "{map}");
    assert!(!map.contains("private"), "{map}");
}

#[test]
fn test_symbol_map_drops_cls_and_self() {
    let src = "class cls:\n    pass\nclass Widget:\n    pass\ndef self():\n    pass\ndef keep():\n    pass\n";
    let files = [("src/a.py".to_string(), src.to_string())];
    let map = build_symbol_map(&files, 10_000);
    assert_eq!(
        map.lines().nth(4),
        Some("- `src/a.py` (8): Widget:3 keep:7")
    );
}

#[test]
fn test_symbol_map_caps_test_paths_at_ten() {
    let mut src = String::new();
    for i in 0..15 {
        src.push_str(&format!("pub fn sym{i}() {{}}\n"));
    }
    let mut ts = String::new();
    for i in 0..15 {
        ts.push_str(&format!("export function sym{i}() {{}}\n"));
    }
    let files = [
        ("tests/unit/a.rs".to_string(), src.clone()),
        ("web/a.test.ts".to_string(), ts),
        ("src/a.rs".to_string(), src.clone()),
    ];
    let map = build_symbol_map(&files, 100_000);
    let lines: Vec<&str> = map.lines().collect();
    assert_eq!(lines[4].matches("sym").count(), 10, "{}", lines[4]);
    assert_eq!(lines[5].matches("sym").count(), 10, "{}", lines[5]);
    assert_eq!(lines[6].matches("sym").count(), 15, "{}", lines[6]);
}

#[test]
fn test_symbol_map_caps_normal_paths_at_forty() {
    let mut src = String::new();
    for i in 0..45 {
        src.push_str(&format!("pub fn sym{i}() {{}}\n"));
    }
    let files = [("src/a.rs".to_string(), src)];
    let map = build_symbol_map(&files, 100_000);
    assert_eq!(map.lines().nth(4).unwrap_or("").matches("sym").count(), 40);
}

#[test]
fn test_symbol_map_empty_file_still_gets_line() {
    let files = [("src/empty.rs".to_string(), String::new())];
    let map = build_symbol_map(&files, 10_000);
    assert_eq!(map.lines().nth(4), Some("- `src/empty.rs` (0): "));
}

#[test]
fn test_symbol_map_deterministic() {
    let files = [
        (
            "src/a.rs".to_string(),
            "pub fn a() {}\npub fn b() {}\n".to_string(),
        ),
        ("tests/a.rs".to_string(), "pub fn c() {}\n".to_string()),
    ];
    assert_eq!(
        build_symbol_map(&files, 1000),
        build_symbol_map(&files, 1000)
    );
}

#[test]
fn test_symbol_map_truncates_on_line_boundary() {
    let files = [(
        "src/a.rs".to_string(),
        "pub fn a() {}\npub fn b() {}\n".to_string(),
    )];
    let full = build_symbol_map(&files, 100_000);
    let header_len: usize = full.lines().take(4).map(|l| l.len() + 1).sum();
    let cut = build_symbol_map(&files, header_len + 5);
    let expected = format!("{}\n", full.lines().take(4).collect::<Vec<_>>().join("\n"));
    assert_eq!(cut, expected);
    assert!(cut.len() <= header_len + 5);
    assert!(!cut.contains("- `src/a.rs`"));
    for line in cut.lines() {
        assert!(!line.ends_with("partial"), "partial line: {line:?}");
    }
}

// SPEC-H31:AC-2 SPEC-H32-filter:AC-1 — recursive selection skips filtered dirs
// (including .venv and the caches) and non-source extensions.
#[test]
// SPEC-H31:AC-2 SPEC-H31:AC-3 — file selection by size and the dedicated CLI surface.
fn test_symbol_map_cli_selection_skips_filtered_paths_and_extensions() {
    let dir = std::env::temp_dir().join(format!("hkit-sym-sel-{}", std::process::id()));
    let _ = fs::remove_dir_all(&dir);
    let _ = fs::create_dir_all(dir.join("src/generated"));
    for sub in [
        ".git",
        ".storage",
        "node_modules",
        "vendor",
        "target",
        "dist",
    ] {
        let _ = fs::create_dir_all(dir.join(sub));
        let _ = fs::write(dir.join(sub).join("skip.rs"), "pub fn skip() {}\n");
    }
    // H32 filter: virtualenv/cache dirs, each with a larger .py decoy.
    for sub in [
        ".venv",
        "__pycache__",
        ".mypy_cache",
        ".pytest_cache",
        ".ruff_cache",
        ".cache",
    ] {
        let _ = fs::create_dir_all(dir.join(sub));
        let decoy = "pub fn decoy() {}\n".repeat(8);
        let _ = fs::write(dir.join(sub).join("decoy.py"), decoy);
    }
    let _ = fs::write(dir.join("src/generated/skip.rs"), "pub fn skip() {}\n");
    let _ = fs::write(dir.join("README.md"), "pub fn skip() {}\n");
    let _ = fs::write(dir.join("data.json"), "pub fn skip() {}\n");
    let _ = fs::write(dir.join("src/keep.rs"), "pub fn keep() {}\n");
    let out = dir.join("out/map.md");

    let code = run_symbol_map(&dir, &out, 100, 100_000);
    assert_eq!(code, 0);
    let raw = fs::read_to_string(&out).unwrap_or_default();
    assert!(raw.contains("src/keep.rs"), "{raw}");
    assert!(!raw.contains("skip.rs"), "filtered path leaked: {raw}");
    assert!(
        !raw.contains("decoy.py"),
        "virtualenv/cache path leaked: {raw}"
    );
    assert!(
        !raw.contains("README.md"),
        "non-source extension leaked: {raw}"
    );
    assert!(
        !raw.contains("data.json"),
        "non-source extension leaked: {raw}"
    );
    let _ = fs::remove_dir_all(&dir);
}

// SPEC-H32-filter:AC-3 — a virtualenv tree of large .py files is excluded, `src/keep.rs` stays.
#[test]
fn test_symbol_map_skips_virtualenv_tree() {
    let dir = std::env::temp_dir().join(format!("hkit-sym-venv-{}", std::process::id()));
    let _ = fs::remove_dir_all(&dir);
    let _ = fs::create_dir_all(dir.join(".venv/lib/python3.11/site-packages"));
    let _ = fs::create_dir_all(dir.join("src"));
    let big = "pub fn big() {}\n".repeat(7000); // >100 KB of `pub fn` lines
    let _ = fs::write(dir.join(".venv/lib/python3.11/site-packages/big.py"), big);
    let _ = fs::write(dir.join("src/keep.rs"), "pub fn keep() {}\n");
    let out = dir.join("out/map.md");

    let code = run_symbol_map(&dir, &out, 100, 100_000);
    assert_eq!(code, 0);
    let raw = fs::read_to_string(&out).unwrap_or_default();
    assert!(raw.contains("src/keep.rs"), "{raw}");
    assert!(!raw.contains(".venv"), "venv path leaked: {raw}");
    let _ = fs::remove_dir_all(&dir);
}

// SPEC-H31:AC-2 SPEC-H32-filter:AC-2 — sort is (size desc, rel path asc), pure and capped.
#[test]
fn test_symbol_map_cli_size_desc_path_asc_is_deterministic() {
    let dir = std::env::temp_dir().join(format!("hkit-sym-order-{}", std::process::id()));
    let _ = fs::remove_dir_all(&dir);
    let _ = fs::create_dir_all(dir.join("src"));
    let _ = fs::write(dir.join("src/large.rs"), "x".repeat(3000));
    let _ = fs::write(dir.join("src/z.rs"), "x".repeat(500));
    let _ = fs::write(dir.join("src/aaa.rs"), "x".repeat(500));
    let out = dir.join("map.md");

    let code = run_symbol_map(&dir, &out, 2, 100_000);
    assert_eq!(code, 0);
    let raw = fs::read_to_string(&out).unwrap_or_default();
    assert!(raw.contains("src/large.rs"), "{raw}");
    assert!(raw.contains("src/aaa.rs"), "{raw}");
    assert!(!raw.contains("src/z.rs"), "{raw}");
    let _ = fs::remove_dir_all(&dir);
}

// SPEC-H31:AC-2 — a single file read is capped at 2 MiB.
#[test]
fn test_symbol_map_cli_caps_single_read_at_two_mib() {
    let dir = std::env::temp_dir().join(format!("hkit-sym-cap-{}", std::process::id()));
    let _ = fs::remove_dir_all(&dir);
    let _ = fs::create_dir_all(dir.join("src"));
    let mut src = String::from("pub fn early() {}\n");
    src.push_str(&"// pad\n".repeat(2 * 1024 * 1024 / 7 + 1));
    src.push_str("pub fn late() {}\n");
    let _ = fs::write(dir.join("src/huge.rs"), src);
    let out = dir.join("map.md");

    let code = run_symbol_map(&dir, &out, 12, 100_000);
    assert_eq!(code, 0);
    let raw = fs::read_to_string(&out).unwrap_or_default();
    assert!(raw.contains("early:1"), "{raw}");
    assert!(!raw.contains("late:"), "read was not capped: {raw}");
    let _ = fs::remove_dir_all(&dir);
}

// SPEC-H31:AC-2 — an empty repo still writes the exact header and reports 0 files.
#[test]
fn test_symbol_map_cli_empty_repo_writes_header() {
    let dir = std::env::temp_dir().join(format!("hkit-sym-empty-{}", std::process::id()));
    let _ = fs::remove_dir_all(&dir);
    let _ = fs::create_dir_all(&dir);
    let out = dir.join(".storage/h30_map.md");

    let code = run_symbol_map(&dir, &out, 12, 4000);
    assert_eq!(code, 0);
    let raw = fs::read_to_string(&out).unwrap_or_default();
    assert_eq!(raw, build_symbol_map(&[], 4000));
    assert_eq!(raw.lines().count(), 4);
    let _ = fs::remove_dir_all(&dir);
}

// SPEC-H31:AC-2 — output never exceeds max_chars and never ends mid-line.
#[test]
fn test_symbol_map_cli_caps_output_on_line_boundary() {
    let dir = std::env::temp_dir().join(format!("hkit-sym-budget-{}", std::process::id()));
    let _ = fs::remove_dir_all(&dir);
    let _ = fs::create_dir_all(dir.join("src"));
    let mut src = String::new();
    for i in 0..40 {
        src.push_str(&format!("pub fn sym{i}() {{}}\n"));
    }
    let _ = fs::write(dir.join("src/a.rs"), src);
    let out = dir.join("map.md");
    let header = build_symbol_map(&[], 100_000);
    let budget = header.len() + 8;

    let code = run_symbol_map(&dir, &out, 12, budget);
    assert_eq!(code, 0);
    let raw = fs::read_to_string(&out).unwrap_or_default();
    assert!(raw.len() <= budget, "{raw}");
    assert_eq!(raw, header);
    assert!(raw.ends_with('\n'));
    for line in raw.lines() {
        assert!(!line.contains("sym0:"), "partial line: {line}");
    }
    let _ = fs::remove_dir_all(&dir);
}

// SPEC-H31:AC-2 — re-running on an unchanged repo is idempotent.
#[test]
fn test_symbol_map_cli_is_idempotent() {
    let dir = std::env::temp_dir().join(format!("hkit-sym-idem-{}", std::process::id()));
    let _ = fs::remove_dir_all(&dir);
    let _ = fs::create_dir_all(dir.join("src"));
    let _ = fs::write(dir.join("src/a.rs"), "pub fn stable() {}\n");
    let out = dir.join(".storage/h30_map.md");

    let first = run_symbol_map(&dir, &out, 12, 4000);
    let a = fs::read_to_string(&out).unwrap_or_default();
    let second = run_symbol_map(&dir, &out, 12, 4000);
    let b = fs::read_to_string(&out).unwrap_or_default();
    assert_eq!(first, 0);
    assert_eq!(second, 0);
    assert_eq!(a, b);
    assert!(a.contains("stable:1"), "{a}");
    let _ = fs::remove_dir_all(&dir);
}

// SPEC-H31:AC-2 — atomic write leaves no `.tmp-<pid>` sibling on success.
#[test]
fn test_symbol_map_cli_atomic_write_leaves_no_temp() {
    let dir = std::env::temp_dir().join(format!("hkit-sym-atomic-{}", std::process::id()));
    let _ = fs::remove_dir_all(&dir);
    let _ = fs::create_dir_all(dir.join("src"));
    let _ = fs::write(dir.join("src/a.rs"), "pub fn ok() {}\n");
    let out = dir.join("map.md");

    let code = run_symbol_map(&dir, &out, 12, 4000);
    assert_eq!(code, 0);
    assert!(out.is_file());
    let suffix = format!(".tmp-{}", std::process::id());
    let parent = out.parent().unwrap_or(Path::new("."));
    if let Ok(entries) = fs::read_dir(parent) {
        for entry in entries.flatten() {
            let name = entry.file_name();
            let name = name.to_string_lossy();
            assert!(!name.ends_with(&suffix), "temp left behind: {name}");
        }
    }
    let _ = fs::remove_dir_all(&dir);
}

// SPEC-H31:AC-2 — unwritable `out` returns 1 and leaves no temp file.
#[test]
fn test_symbol_map_cli_unwritable_out_returns_one() {
    let dir = std::env::temp_dir().join(format!("hkit-sym-err-{}", std::process::id()));
    let _ = fs::remove_dir_all(&dir);
    let _ = fs::create_dir_all(dir.join("src"));
    let _ = fs::write(dir.join("src/a.rs"), "pub fn ok() {}\n");
    let blocker = dir.join("blocker");
    let _ = fs::write(&blocker, "not a directory");
    let out = blocker.join("map.md");

    let code = run_symbol_map(&dir, &out, 12, 4000);
    assert_eq!(code, 1);
    assert!(!out.exists());
    let tmp = PathBuf::from(format!("{}.tmp-{}", out.display(), std::process::id()));
    assert!(!tmp.exists());
    let _ = fs::remove_dir_all(&dir);
}

// SPEC-H31:AC-3 — dedicated `hkit symbol-map` surface and documented defaults.
#[test]
fn test_symbol_map_cli_surface_and_default_out() {
    let (repo, out, max_files, max_chars, setup) = match Cli::try_parse_from(["hkit", "symbol-map"])
    {
        Ok(Cli {
            command:
                Commands::SymbolMap {
                    repo,
                    out,
                    max_files,
                    max_chars,
                    setup,
                },
            ..
        }) => (repo, out, max_files, max_chars, setup),
        _ => (PathBuf::new(), None, 0, 0, true),
    };
    assert_eq!(repo, PathBuf::from("."));
    assert!(out.is_none());
    assert_eq!(max_files, 12);
    assert_eq!(max_chars, 4000);
    assert!(!setup);

    let (repo, out, max_files, max_chars, setup) = match Cli::try_parse_from([
        "hkit",
        "symbol-map",
        "--repo",
        "some/repo",
        "--out",
        "custom/map.md",
        "--max-files",
        "3",
        "--max-chars",
        "900",
        "--setup",
    ]) {
        Ok(Cli {
            command:
                Commands::SymbolMap {
                    repo,
                    out,
                    max_files,
                    max_chars,
                    setup,
                },
            ..
        }) => (repo, out, max_files, max_chars, setup),
        _ => (PathBuf::new(), None, 0, 0, false),
    };
    assert_eq!(repo, PathBuf::from("some/repo"));
    assert_eq!(out, Some(PathBuf::from("custom/map.md")));
    assert_eq!(max_files, 3);
    assert_eq!(max_chars, 900);
    assert!(setup);

    // Dispatch default: `<repo>/.storage/h30_map.md` (computed in main.rs).
    let dir = std::env::temp_dir().join(format!("hkit-sym-default-{}", std::process::id()));
    let _ = fs::remove_dir_all(&dir);
    let _ = fs::create_dir_all(dir.join("src"));
    let _ = fs::write(dir.join("src/a.rs"), "pub fn defaulted() {}\n");
    let default_out = dir.join(".storage/h30_map.md");
    let code = run_symbol_map(&dir, &default_out, 12, 4000);
    assert_eq!(code, 0);
    assert!(default_out.is_file());
    let raw = fs::read_to_string(&default_out).unwrap_or_default();
    assert!(raw.contains("defaulted:1"), "{raw}");
    let _ = fs::remove_dir_all(&dir);
}

// SPEC-H34:AC-1
#[test]
fn test_dom_contract_distinguishes_ids_from_testids_and_skips_svg() {
    let html = concat!(
        "<svg><defs><linearGradient id=\"lg\"></defs></svg>\n",
        "<svg\n",
        "  <linearGradient id='multi'>\n",
        "</svg>\n",
        "<button id=\"new-task\" data-testid=\"new-task\">New</button>\n",
        "<input data-testid='search-box'>\n",
    );
    let anchors = extract_dom_contract("index.html", html);
    let ids: Vec<&str> = anchors
        .iter()
        .filter(|a| a.kind == DomAnchorKind::Id)
        .map(|a| a.name.as_str())
        .collect();
    let testids: Vec<&str> = anchors
        .iter()
        .filter(|a| a.kind == DomAnchorKind::TestId)
        .map(|a| a.name.as_str())
        .collect();
    assert_eq!(ids, vec!["new-task"], "{anchors:?}");
    assert_eq!(testids, vec!["new-task", "search-box"], "{anchors:?}");
    assert!(anchors.iter().any(|a| a.path == "index.html"
        && a.line == 5
        && a.kind == DomAnchorKind::Id
        && a.name == "new-task"));
}

// SPEC-H34:AC-1
#[test]
fn test_dom_contract_normalizes_dynamic_js_testids_and_backticks() {
    let js = r#"render(`<li data-testid="task-${id}">`);
render(`<li data-testid="row-" + kind>`);
const tpl = "<li data-testid=`static-id`>";
"#;
    let anchors = extract_dom_contract("views.js", js);
    let names: Vec<&str> = anchors
        .iter()
        .filter(|a| a.kind == DomAnchorKind::TestId)
        .map(|a| a.name.as_str())
        .collect();
    assert_eq!(names, vec!["task-*", "row-*", "static-id"], "{anchors:?}");
}

// SPEC-H34:AC-1
#[test]
fn test_capsule_symbols_cover_exports_iife_and_rust_delegation() {
    let js = concat!(
        "export async function boot() {}\n",
        "export class Widget {}\n",
        "export interface Item {}\n",
        "export type Id = string;\n",
        "export let count = 0;\n",
        "window.Kinetix = (function () {\n",
        "  function render() {}\n",
        "    async function load() {}\n",
        "  class Card {}\n",
        "      if (ok) { function decoy() {} }\n",
        "})();\n",
    );
    let syms = extract_capsule_symbols("app.js", js);
    let sigs: Vec<&str> = syms.iter().map(|s| s.signature.as_str()).collect();
    for expected in [
        "export async function boot",
        "export class Widget",
        "export interface Item",
        "export type Id",
        "export let count",
        "window.Kinetix",
        "function render",
        "async function load",
        "class Card",
    ] {
        assert!(sigs.iter().any(|s| s.contains(expected)), "{sigs:?}");
    }
    assert!(!sigs.iter().any(|s| s.contains("decoy")), "{sigs:?}");
    let rust = extract_capsule_symbols("lib.rs", "pub fn foo() {}\nfn bar() {}\n");
    assert_eq!(rust.len(), 1, "{rust:?}");
    assert!(rust[0].signature.contains("pub fn foo"), "{rust:?}");
}

// SPEC-H34:AC-1
#[test]
fn test_missing_dom_ids_ignore_js_created_ids_and_flag_testid_only() {
    let files = vec![
        (
            "index.html".to_string(),
            "<button data-testid=\"new-task\">New</button>\n".to_string(),
        ),
        (
            "views.js".to_string(),
            concat!(
                "const tpl = `<button id=\"drawer-copy\">Copy</button>`;\n",
                "document.getElementById(\"drawer-copy\").textContent = '';\n",
                "document.getElementById(\"new-task\").addEventListener('click', open);\n",
                "document.querySelector('#new-task');\n",
                "document.querySelector('button');\n",
            )
            .to_string(),
        ),
    ];
    let anchors: Vec<DomAnchor> = files
        .iter()
        .flat_map(|(path, src)| extract_dom_contract(path, src))
        .collect();
    let alerts = find_missing_dom_ids(&files, &anchors);
    assert_eq!(alerts.len(), 2, "{alerts:?}");
    assert!(
        alerts.iter().all(|a| !a.contains("drawer-copy")),
        "{alerts:?}"
    );
    assert!(
        alerts[0].starts_with("WARN dom-missing-id views.js:3 -> #new-task"),
        "{alerts:?}"
    );
    assert!(
        alerts[0].contains("only data-testid=\"new-task\" exists"),
        "{alerts:?}"
    );
    let js_only = vec![files[1].clone()];
    assert!(find_missing_dom_ids(&js_only, &anchors).is_empty());
}

fn capsule_test_input() -> PostCompactCapsuleInput {
    let mut input = PostCompactCapsuleInput {
        verdict: Some("PASS".to_string()),
        summary: Some("ok".to_string()),
        tree_stale: true,
        last_fail_log: Some("error[E0308]: mismatched types\n".to_string()),
        verify_commands: vec!["hkit verify --repo .".to_string()],
        git_status: vec![" M views.js".to_string()],
        git_diff_stat: vec![" views.js | 2 +-".to_string()],
        jit_changed_files: vec!["views.js".to_string()],
        files: vec![CapsuleFileSummary {
            path: "index.html".to_string(),
            lines: 80,
            anchors: vec![DomAnchor {
                path: "index.html".to_string(),
                line: 74,
                kind: DomAnchorKind::TestId,
                name: "new-task".to_string(),
            }],
            symbols: Vec::new(),
        }],
        ..Default::default()
    };
    for i in 0..80 {
        input.files.push(CapsuleFileSummary {
            path: format!("src/é/module_number_{i}.js"),
            lines: 100,
            anchors: Vec::new(),
            symbols: (0..4)
                .map(|j| SymbolSignature {
                    path: format!("src/é/module_number_{i}.js"),
                    line: j + 1,
                    kind: "fn".to_string(),
                    signature: format!("function sym_{i}_{j}() {{}}"),
                })
                .collect(),
        });
    }
    input
}

// SPEC-H34:AC-2
#[test]
fn test_capsule_formatter_rolls_spare_bytes_into_dom_map() {
    let out = format_post_compact_capsule(&capsule_test_input(), 6144);
    let verify = out.find("[verify]\n").unwrap_or(0);
    let delta = out.find("[git+jit]\n").unwrap_or(0);
    let dom = out.find("[dom+symbols]\n").unwrap_or(0);
    assert!(out.starts_with("[hkit] POST-COMPACT CAPSULE"), "{out:?}");
    assert!(out.contains("offset/limit"), "{out:?}");
    assert!(verify > 0 && delta > verify && dom > delta, "{out:?}");
    assert!(verify <= 280, "header used {verify} B");
    assert!(delta - verify <= 1400, "verify used {} B", delta - verify);
    assert!(dom - delta <= 900, "delta used {} B", dom - delta);
    let section4 = out.len().saturating_sub(dom);
    assert!(section4 >= 3564, "section 4 got {section4} B");
    assert!(
        !out.ends_with("\n\n"),
        "no trailing newline padding: {out:?}"
    );
    assert!(out.len() <= 6144, "capsule used {} B", out.len());
    assert!(out.contains("verdict=PASS"), "{out:?}");
    assert!(out.contains("[STALE]"), "{out:?}");
    assert!(out.contains("mismatched types"), "{out:?}");
    assert!(out.contains("hkit verify --repo ."), "{out:?}");
    assert!(out.contains("- `index.html` (80):"), "{out:?}");
    assert!(out.contains("new-task:74"), "{out:?}");
    assert!(out.ends_with('\n'), "{out:?}");
}

// SPEC-H34:AC-2
#[test]
fn test_capsule_formatter_caps_small_budgets_on_line_boundaries() {
    let out = format_post_compact_capsule(&capsule_test_input(), 1024);
    assert!(out.len() <= 1024, "capsule used {} B", out.len());
    assert!(out.ends_with('\n'), "{out:?}");
    assert_eq!(format_post_compact_capsule(&capsule_test_input(), 0), "");
}
