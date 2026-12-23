// Tests for the merge-base ratchet reference (AH-I002-S09). Each test builds a real git repo
// in a private temp folder; nothing is faked.
use super::*;
use crate::verify::{check_slop_ratchet, load_active_packs};
use hkit_core::SlopBudget;
use std::sync::atomic::{AtomicU32, Ordering};

static SEQ: AtomicU32 = AtomicU32::new(0);

fn git(dir: &Path, args: &[&str]) -> String {
    let mut all = vec!["-c", "user.name=t", "-c", "user.email=t@localhost"];
    all.extend_from_slice(args);
    let (ok, out) = run_cmd_in(dir, "git", &all);
    assert!(ok, "git {args:?}: {out}");
    out.trim().to_string()
}

fn write(dir: &Path, rel: &str, text: &str) {
    let path = dir.join(rel);
    if let Some(parent) = path.parent() {
        let _ = fs::create_dir_all(parent);
    }
    assert!(fs::write(&path, text).is_ok(), "write {rel}");
}

/// A Rust repo on `main` whose scanned folder `a` holds one suppression.
fn repo(tag: &str, roots: &str) -> PathBuf {
    let n = SEQ.fetch_add(1, Ordering::SeqCst);
    let dir = std::env::temp_dir().join(format!("hkit-rb-{tag}-{}-{n}", std::process::id()));
    let _ = fs::remove_dir_all(&dir);
    write(
        &dir,
        "Cargo.toml",
        "[package]\nname='fixture'\nversion='0.1.0'\n",
    );
    write(
        &dir,
        "harness.yaml",
        &format!("version: 1\nproject_name: rb\nslop_budget:\n  scan_roots: [{roots}]\n"),
    );
    write(&dir, ".gitignore", ".storage/\n");
    write(&dir, "a/x.rs", "#[allow(dead_code)]\nfn x() {}\n");
    git(&dir, &["init", "-q", "-b", "main"]);
    git(&dir, &["add", "-A"]);
    git(&dir, &["commit", "-qm", "base"]);
    dir
}

/// Branch `work` with one more suppression in `rel`, committed.
fn add_suppression(dir: &Path, rel: &str) {
    if git(dir, &["branch", "--show-current"]) == "main" {
        git(dir, &["checkout", "-qb", "work"]);
    }
    let old = fs::read_to_string(dir.join(rel)).unwrap_or_default();
    write(
        dir,
        rel,
        &format!("{old}#[allow(unused)]\nfn more() {{}}\n"),
    );
    git(dir, &["add", "-A"]);
    git(dir, &["commit", "-qm", "one more suppression"]);
}

fn ratchet(dir: &Path) -> (bool, String) {
    let packs = load_active_packs(dir).unwrap_or_default();
    check_slop_ratchet(dir, &packs, &SlopBudget::default(), true, false)
}

fn stored_baseline(dir: &Path, suppressions: u32) {
    let packs = load_active_packs(dir).unwrap_or_default();
    let mut m = crate::verify::collect_slop_metrics(dir, &packs);
    m.suppression_count = suppressions;
    write(
        dir,
        ".storage/slop-baseline.json",
        &serde_json::to_string_pretty(&m).unwrap_or_default(),
    );
}

fn reference_of(log: &str) -> String {
    log.lines()
        .find(|l| l.starts_with("ratchet reference:"))
        .unwrap_or("")
        .to_string()
}

#[test]
fn ratchet_same_decision_across_worktrees() {
    let r = repo("worktrees", "a");
    add_suppression(&r, "a/x.rs");
    let t = r.with_file_name(format!(
        "{}-two",
        r.file_name()
            .map(|n| n.to_string_lossy().into_owned())
            .unwrap_or_default()
    ));
    git(
        &r,
        &[
            "worktree",
            "add",
            "-q",
            "--detach",
            &t.to_string_lossy(),
            "work",
        ],
    );
    // A local base setting that points at the branch itself must not change the reference.
    git(&r, &["config", "--local", "branch.work.base", "work"]);
    stored_baseline(&r, 2);
    let (ok_r, log_r) = ratchet(&r);
    let (ok_t, log_t) = ratchet(&t);
    assert!(!ok_r && !ok_t, "both deny:\n{log_r}\n{log_t}");
    assert_eq!(reference_of(&log_r), reference_of(&log_t));
    assert!(reference_of(&log_r).contains("merge-base"), "{log_r}");
    let _ = fs::remove_dir_all(&t);
    let _ = fs::remove_dir_all(&r);
}

#[test]
fn ratchet_regression_against_merge_base() {
    let r = repo("regression", "a");
    add_suppression(&r, "a/x.rs");
    stored_baseline(&r, 2); // the local baseline already accepts the new suppression
    let (ok, log) = ratchet(&r);
    assert!(!ok, "{log}");
    assert!(
        log.contains("HG-RATCHET-SUPPRESSIONS") && log.contains("from 1 to 2"),
        "{log}"
    );
    let _ = fs::remove_dir_all(&r);
}

#[test]
fn ratchet_reference_is_named() {
    let r = repo("named", "a");
    let sha = git(&r, &["rev-parse", "HEAD"]);
    let (ok, log) = ratchet(&r);
    assert!(ok, "{log}");
    assert_eq!(
        reference_of(&log),
        format!("ratchet reference: merge-base {}", &sha[..12])
    );
    // A folder outside any git repo has no merge-base: the stored baseline is the reference.
    let plain = r.with_extension("plain");
    write(&plain, "harness.yaml", "version: 1\nproject_name: rb\n");
    write(
        &plain,
        "Cargo.toml",
        "[package]\nname='plain'\nversion='0.1.0'\n",
    );
    assert_eq!(
        ratchet_merge_base(&plain),
        None,
        "the temp folder is outside any repo"
    );
    let (_, log) = ratchet(&plain);
    assert_eq!(
        reference_of(&log),
        "ratchet reference: stored baseline (no merge-base)"
    );
    let _ = fs::remove_dir_all(&plain);
    let _ = fs::remove_dir_all(&r);
}

#[test]
fn ratchet_ignores_debt_merged_from_origin_main() {
    let r = repo("origin", "a");
    // origin/main gains old debt; the local main stays behind it.
    git(&r, &["checkout", "-qb", "upstream"]);
    add_suppression(&r, "a/x.rs");
    let upstream = git(&r, &["rev-parse", "HEAD"]);
    git(&r, &["update-ref", "refs/remotes/origin/main", &upstream]);
    git(&r, &["checkout", "-q", "main"]);
    git(&r, &["checkout", "-qb", "work"]);
    git(&r, &["branch", "-qD", "upstream"]);
    git(&r, &["merge", "-q", "--no-edit", "origin/main"]);
    let (ok, log) = ratchet(&r);
    assert!(ok, "debt merged from origin/main is not new: {log}");
    assert!(reference_of(&log).ends_with(&upstream[..12]), "{log}");
    let _ = fs::remove_dir_all(&r);
}

#[test]
fn ratchet_scope_change_keeps_the_reference() {
    let r = repo("scope", "a");
    write(&r, "b/old.rs", "#[allow(dead_code)]\nfn old() {}\n");
    git(&r, &["add", "-A"]);
    git(&r, &["commit", "-qm", "old debt outside the scanned roots"]);
    git(&r, &["checkout", "-qb", "work"]);
    write(
        &r,
        "harness.yaml",
        "version: 1\nproject_name: rb\nslop_budget:\n  scan_roots: [a, b]\n",
    );
    git(&r, &["commit", "-qam", "scan b too"]);
    let (ok, log) = ratchet(&r);
    assert!(ok, "old debt in a newly scanned folder is not new: {log}");
    assert!(!log.contains("HG-RATCHET-REBASE"), "{log}");
    add_suppression(&r, "b/old.rs");
    let (ok, log) = ratchet(&r);
    assert!(
        !ok,
        "a new suppression under the new scope is denied: {log}"
    );
    let _ = fs::remove_dir_all(&r);
}

#[test]
fn ratchet_unreadable_base_fails() {
    let r = repo("unreadable", "a");
    let blob = git(&r, &["rev-parse", "HEAD:a/x.rs"]);
    add_suppression(&r, "a/x.rs");
    git(&r, &["update-ref", "refs/remotes/origin/main", "main"]);
    let obj = r.join(".git/objects").join(&blob[..2]).join(&blob[2..]);
    assert!(
        fs::remove_file(&obj).is_ok(),
        "the base blob is a loose object"
    );
    stored_baseline(&r, 2);
    let (ok, log) = ratchet(&r);
    assert!(!ok, "{log}");
    assert!(
        log.contains("HG-RATCHET-BASE") && log.contains("cannot read the merge-base tree"),
        "{log}"
    );
    let _ = fs::remove_dir_all(&r);
}
