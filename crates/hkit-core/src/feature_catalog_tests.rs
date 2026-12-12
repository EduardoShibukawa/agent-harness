//! Completeness checks for the feature catalog (SPEC-H37 T01).

use serde_json::Value;
use std::collections::BTreeSet;
use std::fs;
use std::path::{Path, PathBuf};

const CATALOG: &str = include_str!("feature_catalog.json");
const GROUPS: &str = "safety completion_proof anti_loop sdlc_discipline code_quality context_economy routing offline_tools";
const SURFACES: &str = "pre post stop commit verify offline";
const SAFETY: &str = "HG-BRONZE-READONLY HG-SECRET-ARGV HG-LAYER-API-SECRET-LEAK HG-LAYER-ETL-LEAK HG-CONFIG-INVALID HG-HOOK-CORRUPT-STATE HG-STOP-TAMPERED-RECEIPT HG-STOP-INVALID-STRUCT HG-STOP-DOCS-CONFIG HG-PACK-INVALID HG-NO-VERIFY-BYPASS HG-WORKTREE-RM-LITERAL";
const SENTINELS: [&str; 3] = ["HG-STOP", "HG-DONE", "HG-COMMIT"];

fn s<'a>(v: &'a Value, k: &str) -> &'a str {
    v[k].as_str().unwrap_or_default()
}
fn arr<'a>(v: &'a Value, k: &str) -> &'a [Value] {
    v[k].as_array().map(|a| a.as_slice()).unwrap_or_default()
}
fn ids(v: &Value, k: &str) -> BTreeSet<String> {
    arr(v, k)
        .iter()
        .filter_map(|x| x.as_str().map(str::to_string))
        .collect()
}
fn braces(t: &str) -> i32 {
    t.matches('{').count() as i32 - t.matches('}').count() as i32
}
fn scan(src: &str) -> BTreeSet<String> {
    let mut out = BTreeSet::new();
    let (mut depth, mut test) = (0i32, false);
    for line in src.lines() {
        let t = line.trim_start();
        if t.starts_with("#[cfg(test)]") {
            test = true;
        } else if test {
            if t.starts_with("mod ")
                || t.starts_with("pub mod ")
                || t.starts_with("pub(crate) mod ")
            {
                depth = braces(t);
            }
            test = false;
        } else if depth > 0 {
            depth += braces(t);
        } else if !t.starts_with("//") {
            for tok in t.split(|c: char| !c.is_ascii_uppercase() && !c.is_ascii_digit() && c != '-')
            {
                if tok.starts_with("HG-")
                    && !tok.ends_with('-')
                    && !tok.contains("--")
                    && !SENTINELS.contains(&tok)
                {
                    out.insert(tok.to_string());
                }
            }
        }
    }
    out
}
fn walk(dir: &Path, out: &mut Vec<PathBuf>) -> std::io::Result<()> {
    for e in fs::read_dir(dir)? {
        let p = e?.path();
        if p.is_dir() {
            walk(&p, out)?;
        } else if p.to_string_lossy().ends_with(".rs")
            && !p.to_string_lossy().ends_with("_tests.rs")
        {
            out.push(p);
        }
    }
    Ok(())
}
fn scanned() -> Result<BTreeSet<String>, Box<dyn std::error::Error>> {
    let root = Path::new(env!("CARGO_MANIFEST_DIR")).join("..");
    let mut files = Vec::new();
    for e in fs::read_dir(root)? {
        let src = e?.path().join("src");
        if src.is_dir() {
            walk(&src, &mut files)?;
        }
    }
    let mut out = BTreeSet::new();
    for f in files {
        out.extend(scan(&fs::read_to_string(f)?));
    }
    Ok(out)
}
fn expanded(scan: &BTreeSet<String>, prefixes: &Value) -> BTreeSet<String> {
    let mut out = scan.clone();
    for t in scan {
        for (d, b) in prefixes.as_object().map(|o| o.iter()).into_iter().flatten() {
            if let Some(x) = t
                .strip_prefix(b.as_str().unwrap_or(""))
                .and_then(|v| v.strip_prefix('-'))
            {
                out.insert(format!("{}-{x}", d.as_str()));
            }
        }
    }
    out
}
fn feature_ok(f: &Value) -> bool {
    let g = s(f, "group");
    GROUPS.split(' ').any(|x| x == g)
        && SURFACES.split(' ').any(|x| x == s(f, "surface"))
        && f["toggleable"].as_bool() == Some(g != "safety")
}
// SPEC-H37:AC-2 — every emitted rule_id is catalogued and no catalogue id is phantom.
#[test]
fn checks() -> Result<(), Box<dyn std::error::Error>> {
    let c: Value = serde_json::from_str(CATALOG)?;
    let scan = scanned()?;
    let allow: BTreeSet<String> = arr(&c, "features")
        .iter()
        .flat_map(|f| ids(f, "rule_ids"))
        .chain(ids(&c, "informational"))
        .collect();
    let missing: BTreeSet<_> = scan.difference(&allow).cloned().collect();
    let phantom: BTreeSet<_> = allow
        .difference(&expanded(&scan, &c["derived_prefixes"]))
        .cloned()
        .collect();
    assert!(
        missing.is_empty() && phantom.is_empty(),
        "missing: {missing:?} phantom: {phantom:?}"
    );
    let (mut seen, mut safety) = (BTreeSet::new(), BTreeSet::new());
    for f in arr(&c, "features") {
        assert!(feature_ok(f), "bad feature {}", s(f, "id"));
        if s(f, "group") == "safety" {
            safety.extend(ids(f, "rule_ids"));
        }
        for id in ids(f, "rule_ids") {
            assert!(seen.insert(id.clone()), "duplicate: {id}");
        }
    }
    for id in ids(&c, "informational") {
        assert!(seen.insert(id.clone()), "duplicate: {id}");
    }
    for id in SAFETY.split(' ') {
        assert!(safety.contains(id), "missing safety id: {id}");
    }
    Ok(())
}
// SPEC-H37:AC-2 — the scanner skips comments and `#[cfg(test)]` blocks.
#[test]
fn scanner_boundary() {
    let f = "let a = \"HG-REAL-ONE\";\n// HG-COMMENT\n#[cfg(test)]\nmod t {\n  fn f() { let _ = \"HG-FAKE-TEST\"; }\n}\n#[cfg(test)]\npub mod u {\n  fn g() { let _ = \"HG-FAKE-PUB\"; }\n}\n#[cfg(test)]\npub(crate) mod v {\n  fn h() { let _ = \"HG-FAKE-CRATE\"; }\n}\nlet b = \"[HG-REAL-TWO] msg\";";
    let want = BTreeSet::from(["HG-REAL-ONE".to_string(), "HG-REAL-TWO".to_string()]);
    assert_eq!(scan(f), want);
}

// SPEC-H49:AC-3
#[test]
fn spec_h49_ac3_edit_failure_hint_in_catalog() -> Result<(), Box<dyn std::error::Error>> {
    let c: Value = serde_json::from_str(CATALOG)?;
    let features = arr(&c, "features");
    let mut found = false;
    for f in features {
        if s(f, "id") == "edit_failure_hint" {
            found = true;
            assert_eq!(s(f, "group"), "anti_loop");
            assert_eq!(s(f, "surface"), "post");
            let rule_ids: BTreeSet<String> = ids(f, "rule_ids");
            assert!(rule_ids.contains("HG-EDIT-OLD-MISS"));
            assert!(rule_ids.contains("HG-EDIT-NOOP"));
            assert_eq!(rule_ids.len(), 2);
            break;
        }
    }
    assert!(found, "edit_failure_hint feature not found in catalog");
    // Both rule IDs must appear as literals in loop_guard.rs (checked by catalog completeness test)
    let loop_guard_src =
        fs::read_to_string(Path::new(env!("CARGO_MANIFEST_DIR")).join("src/loop_guard.rs"))?;
    assert!(loop_guard_src.contains("HG-EDIT-OLD-MISS"));
    assert!(loop_guard_src.contains("HG-EDIT-NOOP"));
    Ok(())
}
