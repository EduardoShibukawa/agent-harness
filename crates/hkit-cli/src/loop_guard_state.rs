//! Persistence and payload extraction helpers for `.storage/loop_guard.json`.
#![forbid(unsafe_code)]
#![deny(clippy::unwrap_used, clippy::expect_used, clippy::panic)]

#[path = "loop_guard_shell.rs"]
mod shell;

use crate::{hook_state, rel};
use chrono::Utc;
use hkit_core::loop_guard::{LoopGuardStore, ReadSignature};
use hkit_core::HookDecision;
use serde_json::Value;
use std::collections::BTreeSet;
use std::fs;
use std::path::{Path, PathBuf};

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum LoopShellMode {
    Off,
    Warn,
    Deny,
}

pub(crate) fn shell_mode() -> LoopShellMode {
    match std::env::var("HKIT_LOOP_SHELL")
        .ok()
        .as_deref()
        .map(str::trim)
        .map(str::to_ascii_lowercase)
        .as_deref()
    {
        Some("off") | Some("0") | Some("false") => LoopShellMode::Off,
        Some("warn") => LoopShellMode::Warn,
        _ => LoopShellMode::Deny,
    }
}

pub(crate) fn state_path(repo: &Path) -> PathBuf {
    repo.join(".storage/loop_guard.json")
}

pub(crate) fn load(repo: &Path) -> LoopGuardStore {
    let path = state_path(repo);
    fs::read_to_string(&path)
        .ok()
        .and_then(|raw| serde_json::from_str(&raw).ok())
        .unwrap_or_default()
}

pub(crate) fn save(repo: &Path, store: &LoopGuardStore) {
    let path = state_path(repo);
    if let Some(parent) = path.parent() {
        let _ = fs::create_dir_all(parent);
    }
    if let Ok(serialized) = serde_json::to_string_pretty(store) {
        let _ = fs::write(path, serialized);
    }
}

pub(crate) fn session_key(payload: Option<&Value>) -> String {
    payload
        .and_then(|v| v.get("session_id").or_else(|| v.get("sessionId")))
        .and_then(Value::as_str)
        .map(str::trim)
        .filter(|s| !s.is_empty())
        .unwrap_or("default")
        .to_string()
}

/// Whether the post payload represents a context compaction.
pub(crate) fn is_compaction(payload: Option<&Value>) -> bool {
    payload
        .and_then(|v| v.get("compaction"))
        .and_then(Value::as_bool)
        .unwrap_or(false)
        || payload
            .and_then(|v| v.get("event"))
            .and_then(Value::as_str)
            .is_some_and(|s| s == "session.compacted")
}

fn value_as_u64(value: Option<&Value>) -> Option<u64> {
    value.and_then(Value::as_u64).or_else(|| {
        value
            .and_then(Value::as_i64)
            .and_then(|n| u64::try_from(n).ok())
    })
}

fn tool_args(val: &Value) -> &Value {
    val.get("toolCall")
        .and_then(|c| c.get("args"))
        .or_else(|| val.get("tool_input"))
        .or_else(|| val.get("input"))
        .unwrap_or(val)
}

fn is_shell_tool(tool: &str) -> bool {
    matches!(
        tool.to_ascii_lowercase().as_str(),
        "shell" | "bash" | "sh" | "zsh" | "run_command"
    )
}

fn is_trivial_grep_pattern(pat: &str) -> bool {
    matches!(pat.trim(), "." | "^" | ".*" | "$" | "^.*$")
}

fn parse_apply_patch_paths(repo: &Path, patch_text: &str) -> Vec<String> {
    let mut paths = BTreeSet::new();
    for line in patch_text.lines() {
        let rest = line
            .strip_prefix("*** Update File: ")
            .or_else(|| line.strip_prefix("*** Add File: "))
            .or_else(|| line.strip_prefix("*** Delete File: "))
            .or_else(|| line.strip_prefix("*** Move to: "));
        if let Some(raw) = rest {
            let norm = rel(repo, Path::new(raw.trim().trim_start_matches("./")));
            if !norm.is_empty() {
                paths.insert(norm);
            }
        }
    }
    paths.into_iter().collect()
}

pub(crate) fn mutated_paths_from_payload(repo: &Path, payload: Option<&Value>) -> Vec<String> {
    let Some(val) = payload else {
        return Vec::new();
    };
    let Some(tool) = hook_state::extract_tool_name(Some(val)) else {
        return Vec::new();
    };
    let args = tool_args(val);
    if tool.eq_ignore_ascii_case("apply_patch") {
        if let Some(patch_text) = args.get("patchText").and_then(Value::as_str) {
            return parse_apply_patch_paths(repo, patch_text);
        }
        return Vec::new();
    }
    if hook_state::is_mutating_tool(&tool) {
        if let Some(raw) = hook_state::extract_touched_path(Some(val)) {
            let norm = rel(repo, Path::new(raw.trim_start_matches("./")));
            return if norm.is_empty() {
                Vec::new()
            } else {
                vec![norm]
            };
        }
        return Vec::new();
    }
    if is_shell_tool(&tool) {
        return shell::analyze_shell_command(repo, args).mutations;
    }
    Vec::new()
}

/// Extract normalized read signatures from a hook payload, including shell file
/// reads (`cat`, `bat`, `nl`, `head`, `tail`, `sed -n`) and trivial whole-file
/// `grep` patterns on single files.
pub(crate) fn signatures_from_payload(repo: &Path, payload: Option<&Value>) -> Vec<ReadSignature> {
    let Some(val) = payload else {
        return Vec::new();
    };
    let Some(tool) = hook_state::extract_tool_name(Some(val)) else {
        return Vec::new();
    };
    let args = tool_args(val);
    if is_shell_tool(&tool) {
        if shell_mode() == LoopShellMode::Off {
            return Vec::new();
        }
        return shell::analyze_shell_command(repo, args).reads;
    }
    if !hkit_core::loop_guard::is_read_only_tool(&tool) {
        return Vec::new();
    }
    let raw_path = hook_state::TOUCHED_PATH_KEYS
        .iter()
        .find_map(|key| args.get(*key).and_then(Value::as_str))
        .unwrap_or_default();
    if raw_path.is_empty() {
        return Vec::new();
    }
    let clean_raw = Path::new(raw_path.trim_start_matches("./"));
    let path = rel(repo, clean_raw);
    let resolved = if clean_raw.is_absolute() {
        clean_raw.to_path_buf()
    } else {
        repo.join(clean_raw)
    };
    if !hkit_core::loop_guard::is_search_tool(&tool) && resolved.is_dir() {
        return Vec::new();
    }
    let offset = value_as_u64(
        args.get("offset")
            .or_else(|| args.get("StartLine"))
            .or_else(|| args.get("start_line")),
    );
    let limit = value_as_u64(
        args.get("limit")
            .or_else(|| args.get("EndLine"))
            .or_else(|| args.get("end_line")),
    );
    let pattern = args
        .get("pattern")
        .and_then(Value::as_str)
        .filter(|s| !s.trim().is_empty())
        .map(str::to_string);
    if hkit_core::loop_guard::is_search_tool(&tool)
        && pattern.as_deref().is_some_and(is_trivial_grep_pattern)
        && resolved.is_file()
    {
        return vec![ReadSignature::new("read", path, offset, limit, None)];
    }
    vec![ReadSignature::new(tool, path, offset, limit, pattern)]
}

#[cfg(test)]
pub(crate) fn from_payload(repo: &Path, payload: Option<&Value>) -> Option<ReadSignature> {
    signatures_from_payload(repo, payload).into_iter().next()
}

pub(crate) fn headless_question_decision(payload: Option<&Value>) -> Option<HookDecision> {
    let session_active = std::env::var("ORCA_AGENT_SESSION_ID")
        .ok()
        .is_some_and(|s| !s.trim().is_empty());
    headless_question_decision_for(payload, session_active)
}

pub(crate) fn headless_question_decision_for(
    payload: Option<&Value>,
    session_active: bool,
) -> Option<HookDecision> {
    if !session_active {
        return None;
    }
    let tool = hook_state::extract_tool_name(payload)?;
    if matches!(
        tool.to_ascii_lowercase().as_str(),
        "question" | "askuserquestion"
    ) {
        return Some(HookDecision::deny(
            "HG-HEADLESS-NO-QUESTION",
            "interactive question prompt is disabled in headless Orca sessions",
            "No human is available to answer interactive prompts. Use `orca orchestration ask` only for critical coordinator blockers; otherwise state your assumption and proceed.",
        ));
    }
    None
}

pub(crate) fn pre_decision(root: &Path, payload: Option<&Value>) -> Option<HookDecision> {
    let tool = hook_state::extract_tool_name(payload)?;
    if is_shell_tool(&tool) && shell_mode() != LoopShellMode::Deny {
        return None;
    }
    let sigs = signatures_from_payload(root, payload);
    if sigs.is_empty() {
        return None;
    }
    let session = session_key(payload);
    let mut store = load(root);
    let state = store.session_mut(&session);
    hkit_core::loop_guard::ensure_day(state, &Utc::now().format("%Y-%m-%d").to_string());
    let blocked = sigs
        .iter()
        .find(|sig| hkit_core::loop_guard::should_deny(state, sig))?;
    let prior = state
        .file_read_counts
        .get(&blocked.path)
        .copied()
        .or_else(|| {
            state
                .exact_counts
                .get(&hkit_core::loop_guard::signature_key(blocked))
                .copied()
        })
        .unwrap_or(2);
    hkit_core::loop_guard::record_deny(state, blocked);
    save(root, &store);
    Some(HookDecision::deny(
        hkit_core::loop_guard::LOOP_GUARD_RULE_ID,
        format!(
            "'{}' was already read {}x since your last edit or compaction",
            blocked.path, prior
        ),
        "Read and shell cat/head/tail/sed share one budget. Read only the specific 1-based line range you still need, or proceed to editing.",
    ))
}

#[cfg(test)]
pub(crate) fn record_post(root: &Path, payload: Option<&Value>) -> Vec<String> {
    record_post_excluding(root, payload, &[])
}

pub(crate) fn record_post_excluding(
    root: &Path,
    payload: Option<&Value>,
    exclude_paths: &[String],
) -> Vec<String> {
    let sigs: Vec<ReadSignature> = signatures_from_payload(root, payload)
        .into_iter()
        .filter(|sig| !exclude_paths.iter().any(|p| p == &sig.path))
        .collect();
    if sigs.is_empty() {
        return Vec::new();
    }
    let session = session_key(payload);
    let mut store = load(root);
    let guard = store.session_mut(&session);
    hkit_core::loop_guard::ensure_day(guard, &Utc::now().format("%Y-%m-%d").to_string());
    let mut warnings = Vec::new();
    let multi = sigs.len() > 1;
    for (idx, sig) in sigs.iter().enumerate() {
        let push_cycle = !multi || idx + 1 == sigs.len();
        for warn in hkit_core::loop_guard::record_read_with_cycle(guard, sig, push_cycle) {
            if !warnings.contains(&warn) {
                warnings.push(warn);
            }
        }
    }
    save(root, &store);
    warnings
}

#[cfg(test)]
#[path = "loop_guard_state_tests.rs"]
mod tests;
