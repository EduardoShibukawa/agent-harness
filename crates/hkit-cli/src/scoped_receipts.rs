//! SPEC-H39 T06b2: scoped receipts for the completion_proof stop gate.
#![forbid(unsafe_code)]
#![deny(clippy::unwrap_used, clippy::expect_used, clippy::panic)]
#![allow(dead_code)]

use serde::{Deserialize, Serialize};
use std::fs;
use std::path::{Path, PathBuf};
use std::time::{SystemTime, UNIX_EPOCH};

const SCOPED_RECEIPTS_REL: &str = ".storage/harness/scoped_receipts.json";
const SCOPED_PRE_HASH_REL: &str = ".storage/harness/scoped_pre_hashes.json";

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
pub struct ScopedReceipt {
    pub command: String,
    pub tree_hash: String,
    pub time: u64,
    pub receipt_hash: String,
}

fn receipts_path(repo: &Path) -> PathBuf {
    repo.join(SCOPED_RECEIPTS_REL)
}

fn pre_hashes_path(repo: &Path) -> PathBuf {
    repo.join(SCOPED_PRE_HASH_REL)
}

pub fn read_receipts(repo: &Path) -> Vec<ScopedReceipt> {
    let path = receipts_path(repo);
    let Ok(raw) = fs::read_to_string(&path) else {
        return Vec::new();
    };
    serde_json::from_str::<Vec<ScopedReceipt>>(&raw).unwrap_or_default()
}

pub fn write_receipts(repo: &Path, recs: &[ScopedReceipt]) -> bool {
    let path = receipts_path(repo);
    if let Some(parent) = path.parent() {
        let _ = fs::create_dir_all(parent);
    }
    let Ok(raw) = serde_json::to_string(recs) else {
        return false;
    };
    fs::write(&path, raw).is_ok()
}

pub fn compute_receipt_hash(command: &str, tree_hash: &str, time: u64) -> String {
    let canonical = format!("{command}|{tree_hash}|{time}");
    blake3::hash(canonical.as_bytes()).to_hex().to_string()
}

pub fn verify_receipt_hash(r: &ScopedReceipt) -> bool {
    r.receipt_hash == compute_receipt_hash(&r.command, &r.tree_hash, r.time)
}

pub fn tampered(repo: &Path) -> bool {
    for r in read_receipts(repo) {
        if !verify_receipt_hash(&r) {
            return true;
        }
    }
    false
}

pub fn now_millis() -> u64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|d| d.as_millis() as u64)
        .unwrap_or(0)
}

use crate::config::load_harness_config;
use crate::verify_rules::{filter_stacks_for_diff, select_verify_rules};

/// True when the repo configures at least one verify command for the current diff.
pub fn has_required_commands(repo: &Path) -> bool {
    !required_commands(repo).is_empty()
}

/// True when `cmd` (whitespace-normalized) matches a configured required command.
pub fn command_matches_required(repo: &Path, cmd: &str) -> bool {
    let wanted = normalize_ws(cmd);
    required_commands(repo)
        .iter()
        .any(|c| normalize_ws(c) == wanted)
}

pub fn required_commands(repo: &Path) -> Vec<String> {
    checked_required_commands(repo).unwrap_or_default()
}

/// Required commands, propagating invalid packs and unknown stacks (fail-closed).
pub fn checked_required_commands(repo: &Path) -> Result<Vec<String>, String> {
    let cfg = load_harness_config(repo)?;
    let packs = crate::verify::load_active_packs(repo)
        .map_err(|invalid| format!("invalid packs: {}", invalid.join(", ")))?;
    let mut stacks = crate::verify_rules::resolve_declared_stacks(cfg.as_ref(), &packs, repo)?;
    if cfg.is_some() {
        stacks = filter_stacks_for_diff(repo, &stacks, &packs);
    }
    let mut out: Vec<String> = Vec::new();
    let pack_by_lang: std::collections::HashMap<&str, &crate::verify::ActivePack> =
        packs.iter().map(|p| (p.language.as_str(), p)).collect();
    for stack in &stacks {
        let commands: &[String] = match cfg.as_ref().and_then(|c| c.verify_commands.get(stack)) {
            Some(cmds) => cmds,
            None => match pack_by_lang.get(stack.as_str()) {
                Some(pack) => &pack.verify_commands,
                None => continue,
            },
        };
        for cmd in commands {
            if !out.contains(cmd) {
                out.push(cmd.clone());
            }
        }
    }
    if let Some(c) = &cfg {
        let changed = crate::collect_changed_paths(repo);
        let rule_cmds = select_verify_rules(&c.verify_rules, &changed, true);
        for cmd in rule_cmds {
            let s = cmd.to_string();
            if !out.contains(&s) {
                out.push(s);
            }
        }
    }
    Ok(out)
}

pub fn record_pre_tree_hash(repo: &Path, command: &str) {
    let path = pre_hashes_path(repo);
    if let Some(parent) = path.parent() {
        let _ = fs::create_dir_all(parent);
    }
    let mut map: std::collections::BTreeMap<String, String> = fs::read_to_string(&path)
        .ok()
        .and_then(|r| serde_json::from_str(&r).ok())
        .unwrap_or_default();
    let h = crate::hook_state::compute_working_tree_hash(repo);
    map.insert(command.to_string(), h);
    let _ = fs::write(&path, serde_json::to_string(&map).unwrap_or_default());
}

pub fn record_scoped_receipt(repo: &Path, command: &str, cwd_ok: bool, success: bool) {
    if !cwd_ok || !success {
        return;
    }
    let Ok(required) = checked_required_commands(repo) else {
        return;
    };
    if !required
        .iter()
        .any(|c| normalize_ws(c) == normalize_ws(command))
    {
        return;
    }
    let tree_hash = crate::hook_state::compute_working_tree_hash(repo);
    // drift check: pre hash (recorded at pre time) must equal current post hash
    let pre_hash = read_pre_hash(repo, command);
    if pre_hash.as_deref() != Some(tree_hash.as_str()) {
        return;
    }
    let time = now_millis();
    let receipt_hash = compute_receipt_hash(command, &tree_hash, time);
    let mut recs = read_receipts(repo);
    // replace existing record for same command
    recs.retain(|r| normalize_ws(&r.command) != normalize_ws(command));
    recs.push(ScopedReceipt {
        command: command.to_string(),
        tree_hash,
        time,
        receipt_hash,
    });
    write_receipts(repo, &recs);
}

fn read_pre_hash(repo: &Path, command: &str) -> Option<String> {
    let path = pre_hashes_path(repo);
    let raw = fs::read_to_string(&path).ok()?;
    let map: std::collections::BTreeMap<String, String> = serde_json::from_str(&raw).ok()?;
    map.get(command).cloned()
}

fn normalize_ws(s: &str) -> String {
    s.split_whitespace().collect::<Vec<_>>().join(" ")
}

/// Record the working-tree hash observed just before a required command runs, so a
/// post-hook receipt is only written when the tree did not change in between.
pub fn maybe_record_pre_tree_hash(repo: &Path, cmd: Option<&str>) {
    if let Some(c) = cmd.filter(|s| !s.trim().is_empty()) {
        if command_matches_required(repo, c) {
            record_pre_tree_hash(repo, c);
        }
    }
}

pub fn scoped_receipts_satisfied(repo: &Path) -> bool {
    if tampered(repo) {
        return false;
    }
    let Ok(required) = checked_required_commands(repo) else {
        return false;
    };
    if required.is_empty() {
        return true;
    }
    let current_tree = crate::hook_state::compute_working_tree_hash(repo);
    let recs = read_receipts(repo);
    for req in &required {
        let nreq = normalize_ws(req);
        let ok = recs.iter().any(|r| {
            normalize_ws(&r.command) == nreq
                && r.tree_hash == current_tree
                && verify_receipt_hash(r)
        });
        if !ok {
            return false;
        }
    }
    true
}

pub fn clear(repo: &Path) {
    let _ = fs::remove_file(receipts_path(repo));
    let _ = fs::remove_file(pre_hashes_path(repo));
}

#[cfg(test)]
#[path = "scoped_receipts_tests.rs"]
mod tests;
