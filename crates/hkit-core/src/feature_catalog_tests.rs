//! Completeness checks for the feature catalog (SPEC-H37 T01).
//! Hand-compact items: rustfmt expansion would break the 150-line budget.

use serde::Deserialize;
use std::collections::{BTreeSet, HashMap};
use std::fs;
use std::path::{Path, PathBuf};

const CATALOG: &str = include_str!("feature_catalog.json");
const GROUPS: &str = "safety completion_proof anti_loop sdlc_discipline code_quality context_economy routing offline_tools";
const SURFACES: &str = "pre post stop commit verify offline";
const SAFETY: &str = "HG-BRONZE-READONLY HG-SECRET-ARGV HG-LAYER-API-SECRET-LEAK HG-LAYER-ETL-LEAK HG-CONFIG-INVALID HG-HOOK-CORRUPT-STATE HG-STOP-TAMPERED-RECEIPT HG-STOP-INVALID-STRUCT HG-STOP-DOCS-CONFIG HG-PACK-INVALID HG-NO-VERIFY-BYPASS HG-WORKTREE-RM-LITERAL";
const SENTINELS: [&str; 3] = ["HG-STOP", "HG-DONE", "HG-COMMIT"];

#[rustfmt::skip]
#[derive(Deserialize)]
struct Catalog { schema_version: String, derived_prefixes: HashMap<String, String>, informational: Vec<String>, features: Vec<Feature> }
#[rustfmt::skip]
#[derive(Deserialize)]
struct Feature { id: String, group: String, job: String, rule_ids: Vec<String>, surface: String, code: Vec<String>, current_toggle: String, metric: String, toggleable: bool }

#[rustfmt::skip]
/// Scan non-test Rust source: skip `//` lines, inline `#[cfg(test)] mod x {}` blocks and sentinels.
fn scan(src: &str) -> BTreeSet<String> {
    let mut out = BTreeSet::new();
    let (mut depth, mut in_test, mut cfg) = (0i32, false, false);
    for line in src.lines() {
        let t = line.trim_start();
        if in_test {
            depth += line.matches('{').count() as i32 - line.matches('}').count() as i32;
            if depth <= 0 { in_test = false; }
            continue;
        }
        if t.starts_with("//") { continue; }
        if t.starts_with("#[cfg(test)]") { cfg = true; continue; }
        if cfg {
            if t.starts_with("mod ") {
                if t.contains('{') { depth = t.matches('{').count() as i32 - t.matches('}').count() as i32; in_test = depth > 0; }
                cfg = false;
                continue;
            }
            if t.is_empty() || t.starts_with("//") { continue; }
            cfg = false;
        }
        let b = line.as_bytes();
        let mut i = 0;
        while i + 3 <= b.len() {
            if &b[i..i + 3] == b"HG-" {
                let s = i;
                i += 3;
                let mut n = 0;
                while i < b.len() && (b[i].is_ascii_uppercase() || b[i].is_ascii_digit()) { i += 1; n += 1; }
                while n > 0 && i + 1 < b.len() && b[i] == b'-' && (b[i + 1].is_ascii_uppercase() || b[i + 1].is_ascii_digit()) {
                    i += 1;
                    while i < b.len() && (b[i].is_ascii_uppercase() || b[i].is_ascii_digit()) { i += 1; }
                }
                if n > 0 {
                    let tok = std::str::from_utf8(&b[s..i]).unwrap_or_default();
                    if !SENTINELS.contains(&tok) { out.insert(tok.to_string()); }
                }
                continue;
            }
            i += 1;
        }
    }
    out
}

#[rustfmt::skip]
fn walk(dir: &Path, out: &mut Vec<PathBuf>) -> std::io::Result<()> {
    for e in fs::read_dir(dir)? {
        let p = e?.path();
        if p.is_dir() { walk(&p, out)?; }
        else if p.extension().and_then(|x| x.to_str()) == Some("rs") && !p.to_string_lossy().ends_with("_tests.rs") { out.push(p); }
    }
    Ok(())
}

#[rustfmt::skip]
fn scanned() -> Result<BTreeSet<String>, Box<dyn std::error::Error>> {
    let root = Path::new(env!("CARGO_MANIFEST_DIR")).join("..");
    let mut files = Vec::new();
    for e in fs::read_dir(root)? { let src = e?.path().join("src"); if src.is_dir() { walk(&src, &mut files)?; } }
    let mut out = BTreeSet::new();
    for f in files { out.extend(scan(&fs::read_to_string(f)?)); }
    Ok(out)
}

#[rustfmt::skip]
fn expanded(s: &BTreeSet<String>, p: &HashMap<String, String>) -> BTreeSet<String> {
    let mut out = s.clone();
    for t in s { for (d, b) in p { if let Some(x) = t.strip_prefix(b).and_then(|v| v.strip_prefix('-')) { out.insert(format!("{d}-{x}")); } } }
    out
}

#[rustfmt::skip]
fn ids(c: &Catalog) -> BTreeSet<String> {
    c.features.iter().flat_map(|f| f.rule_ids.iter().cloned()).chain(c.informational.iter().cloned()).collect()
}

#[test]
#[rustfmt::skip]
fn covered() -> Result<(), Box<dyn std::error::Error>> {
    let c: Catalog = serde_json::from_str(CATALOG)?;
    let allow = ids(&c);
    let missing: BTreeSet<_> = scanned()?.difference(&allow).cloned().collect();
    assert!(missing.is_empty(), "catalog missing emitted rule_ids: {missing:?}");
    Ok(())
}

#[test]
#[rustfmt::skip]
fn no_phantom() -> Result<(), Box<dyn std::error::Error>> {
    let c: Catalog = serde_json::from_str(CATALOG)?;
    let valid = expanded(&scanned()?, &c.derived_prefixes);
    let phantom: BTreeSet<_> = ids(&c).difference(&valid).cloned().collect();
    assert!(phantom.is_empty(), "catalog ids with no emitting code: {phantom:?}");
    Ok(())
}

#[test]
#[rustfmt::skip]
fn structure_and_safety() -> Result<(), Box<dyn std::error::Error>> {
    let c: Catalog = serde_json::from_str(CATALOG)?;
    assert_eq!(c.schema_version, "feature_catalog/1");
    let (mut seen, mut safety) = (BTreeSet::new(), BTreeSet::new());
    for f in &c.features {
        assert!(GROUPS.split(' ').any(|g| g == f.group), "bad group: {}", f.id);
        assert!(SURFACES.split(' ').any(|s| s == f.surface), "bad surface: {}", f.id);
        assert!(f.toggleable == (f.group != "safety"), "toggleable: {}", f.id);
        assert!([&f.id, &f.job, &f.current_toggle, &f.metric].iter().all(|s| !s.is_empty()) && !f.code.is_empty(), "empty field: {}", f.id);
        if f.group == "safety" { safety.extend(f.rule_ids.iter().cloned()); }
        for id in &f.rule_ids { assert!(seen.insert(id.clone()), "duplicate: {id}"); }
    }
    for id in &c.informational { assert!(seen.insert(id.clone()), "duplicate: {id}"); }
    for id in SAFETY.split(' ') { assert!(safety.contains(id), "missing safety id: {id}"); }
    Ok(())
}

#[test]
#[rustfmt::skip]
fn scanner_boundary() {
    let f = "let a = \"HG-REAL-ONE\";\n// HG-COMMENT\n#[cfg(test)]\nmod t {\n  fn f() { let _ = \"HG-FAKE-TEST\"; }\n}\nlet b = \"[HG-REAL-TWO] msg\";";
    let want: BTreeSet<String> = ["HG-REAL-ONE", "HG-REAL-TWO"].iter().map(|s| s.to_string()).collect();
    assert_eq!(scan(f), want);
}
