//! Slop scan scope determination for flat Python projects.
//! Split from verify.rs per SPEC-H52 T02.

use crate::verify::ActivePack;
use std::path::Path;

/// Built-in slop scan roots used when `harness.yaml` declares none.
/// Kept public so verify.rs can reference the constant value without duplication.
pub(crate) const BUILTIN_SLOP_ROOTS: &[&str] =
    &["adapters", "crates", "data-ml/src", "harness", "src"];

/// Returns true when `roots` is empty AND none of `BUILTIN_SLOP_ROOTS` exists as a
/// directory under `repo`. This detects a flat Python project (e.g., `etl.py` at root)
/// that falls outside the built-in roots.
pub(crate) fn flat_root_fallback(repo: &Path, roots: &[String]) -> bool {
    if !roots.is_empty() {
        return false;
    }
    for root in BUILTIN_SLOP_ROOTS {
        if repo.join(root).is_dir() {
            return false;
        }
    }
    true
}

/// Deterministic hash of the effective roots plus the active packs' extensions,
/// so a scope change can be told apart from a real metric regression.
/// When the flat-root fallback is active, hashes `"<flat-root>"` instead of the
/// builtin list, making an old baseline read as a scope change, not a regression.
pub(crate) fn compute_scope_hash(repo: &Path, roots: &[String], packs: &[ActivePack]) -> String {
    let mut items: Vec<String> = if flat_root_fallback(repo, roots) {
        vec!["<flat-root>".to_string()]
    } else if roots.is_empty() {
        BUILTIN_SLOP_ROOTS
            .iter()
            .map(|r| (*r).to_string())
            .collect()
    } else {
        roots.to_vec()
    };
    for pack in packs {
        items.extend(pack.extensions.iter().cloned());
    }
    items.sort();
    items.dedup();
    let mut hasher = blake3::Hasher::new();
    for item in items {
        hasher.update(item.as_bytes());
        hasher.update(b"\0");
    }
    hasher.finalize().to_hex().to_string()
}

#[cfg(test)]
#[path = "slop_scope_tests.rs"]
mod tests;
