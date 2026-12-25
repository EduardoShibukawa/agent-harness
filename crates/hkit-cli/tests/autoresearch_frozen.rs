//! Binary-level regression test for the autoresearch supervisor (AH-I011-S01):
//! candidate code runs inside the gates and the bench, so it can write to the
//! tree after the first scope check. On macOS a Seatbelt profile keeps that
//! code away from the frozen files, the best tree and the run's records;
//! everywhere, scope and the best tree are checked again after every gate and
//! bench, and only `target_file` is committed.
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
    assert_eq!(r.len(), 4, "ledger rows: {r:?}");
    // On macOS the Seatbelt profile denies the write, so the candidate's own
    // gate fails; elsewhere the write lands and the post-run check catches it.
    let blocked = |row: &(String, String, String), what: &str| {
        if cfg!(target_os = "macos") {
            assert_eq!(row.1, "REVERT", "{row:?}");
            assert!(row.2.contains("gate failed"), "{row:?}");
        } else {
            assert_eq!(row.1, "SCOPE", "{row:?}");
            assert!(row.2.contains(what), "{row:?}");
        }
    };
    // The gate runs the candidate, which rewrites the frozen bench.
    blocked(&r[0], "bench.sh");
    // The candidate writes to a tracked file that is not the target.
    assert_eq!(r[1].1, "SCOPE", "row 2: {:?}", r[1]);
    assert!(r[1].2.contains("notes.txt"), "row 2 reason: {}", r[1].2);
    // The candidate slows the baseline by editing the best tree.
    blocked(&r[2], "best tree modified");
    // A real gain that leaves untracked build output is kept, target only.
    assert_eq!(r[3].1, "KEEP", "row 4: {:?}", r[3]);
    let log = read(&out.join("stdout.log"));
    let isolation = if cfg!(target_os = "macos") {
        "\"isolation\":\"seatbelt\""
    } else {
        "\"isolation\":\"none\""
    };
    assert!(log.contains(isolation), "result line: {log}");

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

/// Candidate code that locks the best tree's git index makes the reset after
/// its iteration fail. The run must stop there (exit 2, the row in the ledger)
/// rather than try the next candidate on a tree it cannot restore. On macOS
/// the Seatbelt profile denies the write, so the run goes on as usual.
#[test]
fn a_failed_restore_of_the_best_tree_stops_the_run() {
    let out = std::env::temp_dir().join(format!("hkit-ar-locked-{}", std::process::id()));
    let _ = fs::remove_dir_all(&out);
    let fx = fixture();
    let run = Command::new(env!("CARGO_BIN_EXE_hkit"))
        .args(["autoresearch", "run"])
        .arg(fx.join("repo/program.md"))
        .arg("--repo")
        .arg(fx.join("repo"))
        .arg("--candidates")
        .arg(fx.join("locked"))
        .arg("--out")
        .arg(&out)
        .output()
        .unwrap_or_else(|e| fail(&format!("spawn hkit: {e}")));
    let stdout = String::from_utf8_lossy(&run.stdout);
    let r = rows(&out);
    if cfg!(target_os = "macos") {
        assert!(run.status.success(), "exit {}: {stdout}", run.status);
        assert_eq!(r.len(), 2, "ledger rows: {r:?}");
        assert!(r[0].2.contains("gate failed"), "row 1: {:?}", r[0]);
        assert_eq!(r[1].1, "KEEP", "row 2: {:?}", r[1]);
    } else {
        assert_eq!(run.status.code(), Some(2), "{stdout}");
        assert_eq!(r.len(), 1, "ledger rows: {r:?}");
        assert_eq!(r[0].0, "01-locks-the-best-index.patch", "row 1: {:?}", r[0]);
        assert!(
            stdout.contains("could not restore the best tree"),
            "stdout: {stdout}"
        );
        let kept = fs::read_dir(out.join("kept")).map_or(0, |d| d.count());
        assert_eq!(kept, 0, "nothing is kept after the stop");
    }
    let _ = fs::remove_dir_all(&out);
}
