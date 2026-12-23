//! Ratchet reference from the merge-base with `origin/main` (AH-I002-S09).
//!
//! The local `.storage/slop-baseline.json` differs between worktrees and is missing in CI, so
//! relative metrics are compared with the merge-base commit instead: its tree is written to a
//! temporary folder with `git archive` and measured with the current tree's scan roots and
//! packs. Only when there is no merge-base does the stored baseline stay the reference.
#![deny(clippy::unwrap_used, clippy::expect_used, clippy::panic)]

use crate::run_cmd_in;
use crate::verify::{collect_slop_metrics_with_roots, slop_scan_roots, ActivePack};
use hkit_core::SlopMetrics;
use std::fs;
use std::path::{Path, PathBuf};
use std::process::Command;

/// The merge-base of HEAD with `origin/main`, or with `main` when `origin/main` does not exist.
/// `branch.<name>.base` is never read: it is local and any agent can write it.
pub(crate) fn ratchet_merge_base(repo: &Path) -> Option<String> {
    let exists = |r: &str| run_cmd_in(repo, "git", &["rev-parse", "--verify", "--quiet", r]).0;
    let candidate = if exists("refs/remotes/origin/main") {
        "origin/main"
    } else if exists("refs/heads/main") {
        "main"
    } else {
        return None;
    };
    crate::verify_rules::resolve_base_commit(repo, candidate)
}

/// Measure the merge-base tree. `Ok(None)` means there is no merge-base (use the stored
/// baseline); `Err` names why an existing merge-base could not be read or measured.
pub(crate) fn merge_base_metrics(
    repo: &Path,
    packs: &[ActivePack],
) -> Result<Option<(String, SlopMetrics)>, String> {
    let Some(sha) = ratchet_merge_base(repo) else {
        return Ok(None);
    };
    let short = &sha[..sha.len().min(12)];
    let dir = scratch_dir();
    let measured = archive_tree(repo, &sha, &dir).map(|tree| {
        let mut m = collect_slop_metrics_with_roots(&tree, packs, &slop_scan_roots(repo));
        // Measured with the current scope by construction, so a scope change never re-ratifies.
        m.scope_hash = crate::verify::current_scope_hash(repo, packs);
        m
    });
    let _ = fs::remove_dir_all(&dir);
    match measured {
        Ok(m) => Ok(Some((sha, m))),
        Err(e) => Err(format!("cannot read the merge-base tree {short}: {e}")),
    }
}

fn scratch_dir() -> PathBuf {
    let nanos = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map(|d| d.subsec_nanos())
        .unwrap_or(0);
    std::env::temp_dir().join(format!("hkit-ratchet-{}-{nanos}", std::process::id()))
}

/// Write the tree of `sha` under `dir/tree` with `git archive` and `tar`.
fn archive_tree(repo: &Path, sha: &str, dir: &Path) -> Result<PathBuf, String> {
    let tree = dir.join("tree");
    fs::create_dir_all(&tree).map_err(|e| e.to_string())?;
    let tar = dir.join("base.tar");
    let tar_s = tar.to_string_lossy().into_owned();
    let (ok, out) = run_cmd_in(repo, "git", &["archive", "--format=tar", "-o", &tar_s, sha]);
    if !ok {
        return Err(out
            .trim()
            .lines()
            .last()
            .unwrap_or("git archive failed")
            .to_string());
    }
    let status = Command::new("tar")
        .arg("-xf")
        .arg(&tar)
        .arg("-C")
        .arg(&tree)
        .status()
        .map_err(|e| format!("tar: {e}"))?;
    if !status.success() {
        return Err("tar could not unpack the archive".to_string());
    }
    Ok(tree)
}

/// With `--ratchet` (`enforce`), the merge-base reference, and its line in the log. `Err` means
/// the ratchet fails: a merge-base exists but its tree could not be read or measured. Without
/// `--ratchet` nothing is measured and the stored baseline stays the reference.
pub(crate) fn ratchet_reference(
    repo: &Path,
    packs: &[ActivePack],
    enforce: bool,
    log: &mut String,
) -> Result<Option<(String, SlopMetrics)>, ()> {
    if !enforce {
        return Ok(None);
    }
    match merge_base_metrics(repo, packs) {
        Ok(found) => {
            log.push_str(&reference_line(found.as_ref().map(|(s, _)| s.as_str())));
            Ok(found)
        }
        Err(e) => {
            log.push_str(&format!(
                "\n[HG-RATCHET-BASE] {e} (hint: fetch the full history, then re-run)\n"
            ));
            Err(())
        }
    }
}

/// The line that names the ratchet's reference, printed on pass and on deny.
pub(crate) fn reference_line(merge_base: Option<&str>) -> String {
    match merge_base {
        Some(sha) => format!(
            "\nratchet reference: merge-base {}\n",
            &sha[..sha.len().min(12)]
        ),
        None => "\nratchet reference: stored baseline (no merge-base)\n".to_string(),
    }
}

#[cfg(test)]
#[path = "ratchet_base_tests.rs"]
mod tests;
