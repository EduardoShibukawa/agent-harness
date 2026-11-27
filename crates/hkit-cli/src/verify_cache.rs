//! Reuse a PASS receipt for an unchanged tree (SPEC-H26 AC-5).
#![forbid(unsafe_code)]
#![deny(clippy::unwrap_used, clippy::expect_used, clippy::panic)]

use crate::cli::LayerArg;
use hkit_core::{compute_canonical_receipt_hash, EvidenceReceipt};
use std::fs;
use std::path::Path;

const MAX_RECEIPT_AGE_SECS: u64 = 3600;

/// A receipt can serve this request only when it is a trustworthy PASS for the
/// exact tree, layer, diff mode and ratchet mode requested.
pub(crate) fn cached_pass(
    repo_abs: &Path,
    layer: LayerArg,
    diff: bool,
    ratchet: bool,
) -> Option<EvidenceReceipt> {
    let raw = fs::read_to_string(repo_abs.join(".storage/receipts/latest.json")).ok()?;
    let r: EvidenceReceipt = serde_json::from_str(&raw).ok()?;
    if r.receipt_hash != compute_canonical_receipt_hash(&r)
        || r.verdict != "PASS"
        || r.working_tree_hash != crate::hook::compute_working_tree_hash(repo_abs)
        || crate::now_epoch_secs().saturating_sub(r.epoch_secs) > MAX_RECEIPT_AGE_SECS
        || r.layers_checked != [layer.as_str()]
    {
        return None;
    }
    let made_with_diff = r.command.starts_with("hkit verify --diff");
    if !diff && made_with_diff {
        return None;
    }
    if ratchet && r.ratchet_status != "PASS" {
        return None;
    }
    Some(r)
}

#[cfg(test)]
#[path = "verify_cache_tests.rs"]
mod tests;
