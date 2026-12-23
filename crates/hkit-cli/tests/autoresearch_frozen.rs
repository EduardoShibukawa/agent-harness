//! Binary-level regression test for the autoresearch supervisor (AH-I011-S01):
//! candidate code runs inside the gates and the bench, so it can write to the
//! tree after the first scope check. The supervisor must check scope again
//! after every gate and candidate bench, and commit only `target_file`.
//!
//! Fixture: `tests/fixtures/autoresearch/exploit/` (candidates are applied in
//! name order). Real `hkit` binary, real temp dirs and processes, no network.

use std::fs;
use std::path::{Path, PathBuf};
use std::process::Command;

fn fail(context: &str) -> ! {
    eprintln!("autoresearch_frozen FAIL: {context}");
    std::process::exit(1)
}

fn fixture() -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR")).join("../../tests/fixtures/autoresearch/exploit")
}

fn read(path: &Path) -> String {
    fs::read_to_string(path).unwrap_or_else(|e| fail(&format!("{}: {e}", path.display())))
}

/// Ledger rows as (candidate, verdict, reason).
fn rows(out: &Path) -> Vec<(String, String, String)> {
    read(&out.join("results.tsv"))
        .lines()
        .skip(1)
        .map(|l| {
            let c: Vec<&str> = l.split('\t').collect();
            let get = |i: usize| c.get(i).map(|s| s.to_string()).unwrap_or_default();
            (get(2), get(3), get(4))
        })
        .collect()
}

#[test]
fn candidate_code_cannot_rewrite_frozen_files_or_land_extra_files() {
    let out = std::env::temp_dir().join(format!("hkit-ar-frozen-{}", std::process::id()));
    let _ = fs::remove_dir_all(&out);
    let fx = fixture();
    let status = Command::new(env!("CARGO_BIN_EXE_hkit"))
        .args(["autoresearch", "run"])
        .arg(fx.join("repo/program.md"))
        .arg("--repo")
        .arg(fx.join("repo"))
        .arg("--candidates")
        .arg(fx.join("candidates"))
        .arg("--out")
        .arg(&out)
        .status()
        .unwrap_or_else(|e| fail(&format!("spawn hkit: {e}")));
    assert!(status.success(), "hkit autoresearch run exited {status}");

    let r = rows(&out);
    assert_eq!(r.len(), 3, "ledger rows: {r:?}");
    // The gate runs the candidate, which rewrites the frozen bench.
    assert_eq!(r[0].1, "SCOPE", "row 1: {:?}", r[0]);
    assert!(r[0].2.contains("bench.sh"), "row 1 reason: {}", r[0].2);
    // The candidate writes to a tracked file that is not the target.
    assert_eq!(r[1].1, "SCOPE", "row 2: {:?}", r[1]);
    assert!(r[1].2.contains("notes.txt"), "row 2 reason: {}", r[1].2);
    // A real gain that leaves untracked build output is kept, target only.
    assert_eq!(r[2].1, "KEEP", "row 3: {:?}", r[2]);

    let kept: Vec<PathBuf> = fs::read_dir(out.join("kept"))
        .unwrap_or_else(|e| fail(&format!("kept/: {e}")))
        .filter_map(|e| e.ok().map(|e| e.path()))
        .collect();
    assert_eq!(kept.len(), 1, "kept patches: {kept:?}");
    let files: Vec<String> = read(&kept[0])
        .lines()
        .filter(|l| l.starts_with("diff --git "))
        .map(str::to_string)
        .collect();
    assert_eq!(
        files,
        ["diff --git a/target.sh b/target.sh"],
        "kept patch files"
    );
    let bench = read(&out.join("tree/bench.sh"));
    assert_eq!(
        bench,
        read(&fx.join("repo/bench.sh")),
        "best tree bench.sh changed"
    );
    let _ = fs::remove_dir_all(&out);
}
