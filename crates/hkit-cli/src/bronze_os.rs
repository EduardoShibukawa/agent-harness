//! OS-level Bronze guard (SPEC-H42 T02b): generates a macOS Seatbelt profile that denies
//! writes under the absolute protected roots. Lexical + real paths are both emitted because
//! SBPL does not canonicalize; ancestors are pinned against unlink/rename (T02a probes: the
//! children of each ancestor stay free, `/System/Volumes/Data` aliases need no extra lines).
//! Relative `protected_paths` entries (agent stores) stay lexical-only: not part of the profile.

use std::collections::BTreeSet;
use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};

const SANDBOX_EXEC: &str = "/usr/bin/sandbox-exec";
const WALK_LIMIT: usize = 12;

/// Absolute protected roots: `harness.yaml` entries (first one within 12 dirs upward of
/// `cwd`; absent or invalid means none) plus the absolute built-ins. Relative entries drop.
pub(crate) fn roots(cwd: &Path) -> Vec<String> {
    let mut out: Vec<String> = Vec::new();
    for dir in cwd.ancestors().take(WALK_LIMIT) {
        if dir.join("harness.yaml").exists() {
            if let Ok(Some(cfg)) = crate::config::load_harness_config(dir) {
                out.extend(cfg.protected_paths);
            }
            break;
        }
    }
    out.extend(
        hkit_core::DEFAULT_PROTECTED_PATHS
            .iter()
            .map(|p| (*p).to_string()),
    );
    out.retain(|p| p.starts_with('/'));
    out.iter_mut().for_each(|p| {
        while p.len() > 1 && p.ends_with('/') {
            p.pop();
        }
    });
    out.sort();
    out.dedup();
    out
}

/// Canonicalize `p`; a missing tail is re-appended to the deepest existing ancestor's realpath.
fn real_path(p: &Path) -> PathBuf {
    if let Ok(real) = std::fs::canonicalize(p) {
        return real;
    }
    let mut tail: Vec<&std::ffi::OsStr> = Vec::new();
    let mut cur = p;
    while let Some(parent) = cur.parent() {
        if let Some(name) = cur.file_name() {
            tail.push(name);
        }
        if let Ok(mut real) = std::fs::canonicalize(parent) {
            real.extend(tail.iter().rev());
            return real;
        }
        cur = parent;
    }
    p.to_path_buf()
}

fn checked(p: &Path) -> Result<String, String> {
    let s = p
        .to_str()
        .ok_or_else(|| format!("non-UTF-8 path {}", p.display()))?;
    if s.chars().any(|c| c == '"' || c == '\\' || c.is_control()) {
        return Err(format!("path with quote, backslash or control char: {s:?}"));
    }
    Ok(s.to_string())
}

/// Seatbelt profile denying writes under each root (lexical and real) and unlink of every
/// ancestor (excluding `/`).
pub(crate) fn profile_for(roots: &[String]) -> Result<String, String> {
    let mut paths: BTreeSet<String> = BTreeSet::new();
    let mut ancestors: BTreeSet<String> = BTreeSet::new();
    for root in roots {
        let lexical = PathBuf::from(root);
        for p in [real_path(&lexical), lexical] {
            for a in p.ancestors().skip(1) {
                if a != Path::new("/") && !a.as_os_str().is_empty() {
                    ancestors.insert(checked(a)?);
                }
            }
            paths.insert(checked(&p)?);
        }
    }
    let mut out = String::from("(version 1)\n(allow default)\n");
    for p in &paths {
        out.push_str(&format!("(deny file-write* (subpath \"{p}\"))\n"));
    }
    for a in &ancestors {
        out.push_str(&format!("(deny file-write-unlink (literal \"{a}\"))\n"));
    }
    Ok(out)
}

/// Profile for the protected roots that apply at `cwd`.
pub(crate) fn profile(cwd: &Path) -> Result<String, String> {
    if !cfg!(target_os = "macos") {
        return Err("Seatbelt is macOS-only".to_string());
    }
    if !Path::new(SANDBOX_EXEC).exists() {
        return Err(format!("{SANDBOX_EXEC} not found"));
    }
    profile_for(&roots(cwd))
}

/// Whether this process already runs under a Seatbelt profile: applying a second one exits 71.
#[cfg_attr(not(test), allow(dead_code))] // T02d's doctor and verify guard call it
pub(crate) fn nested_sandbox() -> Option<bool> {
    let status = Command::new(SANDBOX_EXEC)
        .args(["-p", "(version 1)(allow default)", "/usr/bin/true"])
        .stdin(Stdio::null())
        .stdout(Stdio::null())
        .stderr(Stdio::null())
        .status()
        .ok()?;
    match status.code() {
        Some(0) => Some(false),
        Some(71) => Some(true),
        _ => None,
    }
}

/// `hkit bronze-profile [--cwd <dir>]`.
pub(crate) fn run_bronze_profile(cwd: &Path) -> u8 {
    match profile(cwd) {
        Ok(p) => {
            print!("{p}");
            0
        }
        Err(reason) => {
            eprintln!("HG-BRONZE-OS-UNAVAILABLE: {reason}");
            1
        }
    }
}

#[cfg(test)]
#[path = "bronze_os_tests.rs"]
mod tests;
