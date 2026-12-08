//! Unit tests for slop_scope.rs — SPEC-H52 T02 AC-3
use super::*;
use crate::verify::{is_slop_scan_path, ActivePack};
use hkit_core::OutcomeCounting;
use std::fs;
use std::io;
use std::path::PathBuf;

fn temp_dir(tag: &str) -> io::Result<PathBuf> {
    let dir = std::env::temp_dir().join(format!("hkit-ss-{tag}-{}", std::process::id()));
    let _ = fs::remove_dir_all(&dir);
    fs::create_dir_all(&dir)?;
    Ok(dir)
}

fn minimal_packs() -> Vec<ActivePack> {
    vec![ActivePack {
        language: "python".to_string(),
        extensions: [".py".to_string()].into_iter().collect(),
        verify_commands: vec![],
        suppression_markers: vec![],
        red_assertion_markers: vec![],
        manifests: vec![],
        format_commands: vec![],
        work_dir_manifests: vec![],
        outcome_counting: OutcomeCounting::Parsed,
    }]
}

#[test]
// SPEC-H52:AC-3
fn flat_root_fallback_true_when_no_roots_and_no_builtin_dirs() -> io::Result<()> {
    let dir = temp_dir("fallback-true")?;
    let repo = &dir;
    // No builtin dirs (adapters, crates, data-ml/src, harness, src)
    fs::write(repo.join("etl.py"), "print('hello')\n")?;
    assert!(flat_root_fallback(repo, &[]));
    Ok(())
}

#[test]
// SPEC-H52:AC-3
fn flat_root_fallback_false_when_builtin_dir_exists() -> io::Result<()> {
    let dir = temp_dir("fallback-false-builtin")?;
    let repo = &dir;
    fs::create_dir_all(repo.join("src"))?;
    fs::write(repo.join("src/a.py"), "print('hello')\n")?;
    fs::write(repo.join("etl.py"), "print('hello')\n")?;
    assert!(!flat_root_fallback(repo, &[]));
    Ok(())
}

#[test]
// SPEC-H52:AC-3
fn flat_root_fallback_false_when_roots_configured() -> io::Result<()> {
    let dir = temp_dir("fallback-false-roots")?;
    let repo = &dir;
    fs::write(repo.join("etl.py"), "print('hello')\n")?;
    assert!(!flat_root_fallback(repo, &["pkg".to_string()]));
    Ok(())
}

#[test]
// SPEC-H52:AC-3
fn is_slop_scan_path_flat_repo_root_file_in_scope() -> io::Result<()> {
    let dir = temp_dir("flat-root-in")?;
    let repo = &dir;
    fs::write(repo.join("etl.py"), "print('hello')\n")?;
    fs::write(repo.join("test_etl.py"), "def test():\n    pass\n")?;
    fs::create_dir_all(repo.join("pkg"))?;
    fs::write(repo.join("pkg/x.py"), "print('x')\n")?;

    let roots: Vec<String> = vec![];
    assert!(
        is_slop_scan_path(repo, &repo.join("etl.py"), &roots),
        "etl.py should be in scope"
    );
    assert!(
        !is_slop_scan_path(repo, &repo.join("test_etl.py"), &roots),
        "test_etl.py should be out (test)"
    );
    assert!(
        !is_slop_scan_path(repo, &repo.join("pkg/x.py"), &roots),
        "pkg/x.py should be out (not root)"
    );
    Ok(())
}

#[test]
// SPEC-H52:AC-3
fn is_slop_scan_path_with_src_dir_keeps_today_behavior() -> io::Result<()> {
    let dir = temp_dir("with-src")?;
    let repo = &dir;
    fs::create_dir_all(repo.join("src"))?;
    fs::write(repo.join("src/a.py"), "print('a')\n")?;
    fs::write(repo.join("etl.py"), "print('etl')\n")?;

    let roots: Vec<String> = vec![];
    assert!(
        !is_slop_scan_path(repo, &repo.join("etl.py"), &roots),
        "etl.py should be out"
    );
    assert!(
        is_slop_scan_path(repo, &repo.join("src/a.py"), &roots),
        "src/a.py should be in"
    );
    Ok(())
}

#[test]
// SPEC-H52:AC-3
fn is_slop_scan_path_configured_roots_disables_fallback() -> io::Result<()> {
    let dir = temp_dir("configured-roots")?;
    let repo = &dir;
    fs::write(repo.join("etl.py"), "print('etl')\n")?;
    fs::create_dir_all(repo.join("pkg"))?;
    fs::write(repo.join("pkg/x.py"), "print('x')\n")?;

    let roots = vec!["pkg".to_string()];
    assert!(
        !is_slop_scan_path(repo, &repo.join("etl.py"), &roots),
        "etl.py should be out"
    );
    assert!(
        is_slop_scan_path(repo, &repo.join("pkg/x.py"), &roots),
        "pkg/x.py should be in"
    );
    Ok(())
}

#[test]
// SPEC-H52:AC-3
fn compute_scope_hash_differs_between_flat_and_src_repo() -> io::Result<()> {
    let flat_dir = temp_dir("flat-hash")?;
    let flat_repo = &flat_dir;
    fs::write(flat_repo.join("etl.py"), "print('etl')\n")?;

    let src_dir = temp_dir("src-hash")?;
    let src_repo = &src_dir;
    fs::create_dir_all(src_repo.join("src"))?;
    fs::write(src_repo.join("src/a.py"), "print('a')\n")?;

    let packs = minimal_packs();
    let roots: Vec<String> = vec![];

    let flat_hash = compute_scope_hash(flat_repo, &roots, &packs);
    let src_hash = compute_scope_hash(src_repo, &roots, &packs);

    assert_ne!(
        flat_hash, src_hash,
        "scope hash must differ when fallback is active vs not"
    );
    Ok(())
}

#[test]
// SPEC-H52:AC-3
fn compute_scope_hash_same_for_same_structure() -> io::Result<()> {
    let dir1 = temp_dir("same1")?;
    let repo1 = &dir1;
    fs::write(repo1.join("etl.py"), "print('etl')\n")?;

    let dir2 = temp_dir("same2")?;
    let repo2 = &dir2;
    fs::write(repo2.join("etl.py"), "print('etl')\n")?;

    let packs = minimal_packs();
    let roots: Vec<String> = vec![];

    let hash1 = compute_scope_hash(repo1, &roots, &packs);
    let hash2 = compute_scope_hash(repo2, &roots, &packs);

    assert_eq!(
        hash1, hash2,
        "scope hash must be deterministic for same structure"
    );
    Ok(())
}
