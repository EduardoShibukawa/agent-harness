// SPEC-H31:AC-1 — pure symbol-map builder. Wired in T02 via `mod extra_tests`.

use hkit_core::build_symbol_map;

#[test]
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
