//! Persistence and payload extraction helpers for `.storage/loop_guard.json`.
#![forbid(unsafe_code)]
#![deny(clippy::unwrap_used, clippy::expect_used, clippy::panic)]

#[path = "loop_guard_shell.rs"]
mod shell;

#[path = "shadow_state.rs"]
pub(crate) mod shadow_state;

use crate::state_store::{self, with_locked_json_or_default};
use crate::{canonical_repo, hook_state, rel};
use chrono::Utc;
use hkit_core::loop_guard::{LoopGuardStore, ReadSignature, WriteSignature};
use hkit_core::{HookDecision, NormalizedHookPayload};
use serde::{Deserialize, Serialize};
use serde_json::Value;
use std::collections::BTreeSet;
use std::fs::{self, File};
use std::io::{Read, Seek, SeekFrom};
use std::path::{Path, PathBuf};
use std::time::{SystemTime, UNIX_EPOCH};

#[derive(Debug, Default, Serialize, Deserialize)]
struct AwaitingAnswer {
    awaiting: bool,
    epoch_secs: u64,
}

fn awaiting_path(root: &Path, session_id: &str) -> PathBuf {
    state_store::session_dir(root, session_id).join("awaiting_answer.json")
}

/// True when a shell segment invokes `orca orchestration ask` without `--wait`.
pub(crate) fn is_orca_ask_command(cmd: &str) -> bool {
    cmd.split([';', '|', '&']).any(|segment| {
        let tokens: Vec<&str> = segment.split_whitespace().collect();
        let orca = tokens.first().is_some_and(|t| {
            let trimmed = t.trim_end_matches(['\'', '"']);
            trimmed == "orca" || trimmed.ends_with("/orca")
        });
        orca && tokens.get(1) == Some(&"orchestration")
            && tokens.get(2) == Some(&"ask")
            && !tokens.contains(&"--wait")
    })
}

/// Record (or clear) the marker that the turn ended after an `orca ... ask`.
pub(crate) fn note_pre_command(root: &Path, session_id: &str, cmd: Option<&str>) {
    let path = awaiting_path(root, session_id);
    if cmd.is_some_and(is_orca_ask_command) {
        let _ = with_locked_json_or_default::<AwaitingAnswer, ()>(&path, &mut |state| {
            state.awaiting = true;
            state.epoch_secs = SystemTime::now()
                .duration_since(UNIX_EPOCH)
                .map(|d| d.as_secs())
                .unwrap_or(0);
        });
    } else {
        let _ = fs::remove_file(path);
    }
}

/// Copy a removed worktree's hook events into the parent before the tool deletes them.
pub(crate) fn harvest_worker_events(root: &Path, cmd: &str) {
    let root = canonical_repo(root);
    for raw in hkit_core::shell_policy::worktree_removal_paths(cmd) {
        let path = Path::new(&raw);
        let resolved = if path.is_absolute() {
            path.to_path_buf()
        } else {
            root.join(path)
        };
        if canonical_repo(&resolved) == root {
            continue;
        }
        let source = resolved.join(".storage/harness/hook_events.jsonl");
        if !fs::metadata(&source).is_ok_and(|m| m.is_file()) {
            continue;
        }
        let Some(name) = resolved.file_name().and_then(|n| n.to_str()) else {
            continue;
        };
        let dir = root.join(".storage/harness/worker_events");
        let _ = fs::create_dir_all(&dir);
        let _ = fs::copy(source, dir.join(format!("{name}.jsonl")));
    }
}

/// Whether a recent pre-hook recorded an unanswered coordinator question.
pub(crate) fn awaiting_answer(root: &Path, session_id: &str) -> bool {
    let now = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|d| d.as_secs())
        .unwrap_or(0);
    serde_json::from_str::<AwaitingAnswer>(
        &fs::read_to_string(awaiting_path(root, session_id)).unwrap_or_default(),
    )
    .is_ok_and(|state| state.awaiting && now.saturating_sub(state.epoch_secs) <= 3600)
}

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

#[cfg(test)]
pub(crate) fn state_path(repo: &Path) -> PathBuf {
    repo.join(".storage/loop_guard.json")
}

/// Canonical shard path for a session's loop-guard store.
fn shard_path(repo: &Path, session: &str) -> PathBuf {
    state_store::session_dir(repo, session).join("loop_guard.json")
}

/// Apply a mutation to a session's loop-guard store under an exclusive lock.
/// One-time migration splits any legacy monolithic `.storage/loop_guard.json`.
pub(crate) fn with_session_store<R>(
    repo: &Path,
    session: &str,
    shadow: bool,
    mut f: impl FnMut(&mut LoopGuardStore) -> R,
) -> R {
    let path = if shadow {
        crate::loop_guard_state::shadow_state::dir(repo, session).join("loop_guard.json")
    } else {
        state_store::migrate_legacy_loop_guard(repo);
        shard_path(repo, session)
    };
    let result = with_locked_json_or_default::<LoopGuardStore, R>(&path, &mut f);
    match result {
        Ok(out) => out,
        Err(_) => {
            let mut fallback = LoopGuardStore::default();
            f(&mut fallback)
        }
    }
}

/// Legacy aggregate loader retained for editable round-trip tests.
#[cfg(test)]
pub(crate) fn load(repo: &Path) -> LoopGuardStore {
    let path = state_path(repo);
    fs::read_to_string(&path)
        .ok()
        .and_then(|raw| serde_json::from_str(&raw).ok())
        .unwrap_or_default()
}

/// Legacy aggregate writer retained for editable round-trip tests.
#[cfg(test)]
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
        .map(hkit_core::normalize_hook_payload)
        .and_then(|n| n.session_id)
        .filter(|s| !s.trim().is_empty())
        .unwrap_or_else(|| "default".to_string())
}

/// Which persisted level a context advisory consumes: the agent's warning or
/// the line shown to the owner at Stop.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum ContextSlot {
    Agent,
    Owner,
}

/// Validate an agent name: 1..=32 chars, first char ASCII alphanumeric,
/// all chars in [A-Za-z0-9._-].
fn validate_agent(agent: &str) -> bool {
    let len = agent.chars().count();
    if !(1..=32).contains(&len) {
        return false;
    }
    let first = agent.chars().next();
    if first.is_none_or(|c| !c.is_ascii_alphanumeric()) {
        return false;
    }
    agent
        .chars()
        .all(|c| c.is_ascii_alphanumeric() || matches!(c, '.' | '_' | '-'))
}

/// Validate a model name: 1..=128 chars, != "unknown", first char ASCII alphanumeric,
/// all chars in [A-Za-z0-9._:/@-].
fn validate_model(model: &str) -> bool {
    if model == "unknown" {
        return false;
    }
    let len = model.chars().count();
    if !(1..=128).contains(&len) {
        return false;
    }
    let first = model.chars().next();
    if first.is_none_or(|c| !c.is_ascii_alphanumeric()) {
        return false;
    }
    model
        .chars()
        .all(|c| c.is_ascii_alphanumeric() || matches!(c, '.' | '_' | ':' | '/' | '@' | '-'))
}

/// Core advisory logic extracted from `context_line` so it can be reused by
/// `merge_post_hints` for logged hints. Returns `(level, text)` or `None`.
pub(crate) fn context_advisory(
    repo: &Path,
    session: &str,
    norm: &NormalizedHookPayload,
    slot: ContextSlot,
    host_agent: Option<&str>,
) -> Option<(u8, String)> {
    let budget = crate::config::load_harness_config(repo)
        .ok()
        .flatten()?
        .context_budget?;
    let (used, model, window) = norm
        .transcript_path
        .as_deref()
        .and_then(|raw| transcript_usage(Path::new(raw)))
        .map(|usage| (usage.tokens, usage.model, None))
        .or_else(|| {
            norm.context_tokens
                .map(|tokens| (tokens, norm.context_model.clone(), norm.context_window))
        })?;

    // Determine the agent to continue with.
    let mut agent: Option<String> = None;
    let in_orca = std::env::var("ORCA_WORKSPACE_ID").is_ok()
        || std::env::var("ORCA_TERMINAL_HANDLE").is_ok()
        || std::env::var("ORCA_AGENT_SESSION_ID").is_ok();

    if let Ok(orca_agent) = std::env::var("ORCA_AGENT") {
        let trimmed = orca_agent.trim();
        if validate_agent(trimmed) {
            agent = Some(trimmed.to_string());
        }
    } else if in_orca {
        if let Some(ha) = host_agent {
            if validate_agent(ha) {
                agent = Some(ha.to_string());
            }
        }
    }

    // Validate model and prepare continue_with.
    let continue_with = agent.as_ref().and_then(|a| {
        model
            .as_ref()
            .filter(|m| validate_model(m))
            .map(|m| (a.as_str(), m.as_str()))
    });

    with_session_store(repo, session, false, |store| {
        let state = store.session_mut(session);
        match slot {
            ContextSlot::Agent => {
                let (level, text) = hkit_core::context_budget::advise(
                    &budget,
                    used,
                    model.as_deref(),
                    window,
                    state.context_warned,
                    continue_with,
                )?;
                state.context_warned = level;
                Some((level, text))
            }
            ContextSlot::Owner => {
                let (level, text) = hkit_core::context_budget::advise(
                    &budget,
                    used,
                    model.as_deref(),
                    window,
                    state.context_shown,
                    continue_with,
                )?;
                state.context_shown = level;
                Some((level, text))
            }
        }
    })
}

/// Advisory for a newly crossed context threshold, counted from the normalized
/// payload's transcript or its direct token count, and delivered to `slot`.
/// When `host_agent` is provided and we're inside Orca, the advisory names the
/// same agent and model to continue with.
pub(crate) fn context_line(
    repo: &Path,
    session: &str,
    norm: &NormalizedHookPayload,
    slot: ContextSlot,
    host_agent: Option<&str>,
) -> Option<String> {
    context_advisory(repo, session, norm, slot, host_agent).map(|(_, text)| text)
}

/// Merges post-hook hints: loop_warnings, post_check, and context advisory
/// into a single HintDelivery. The context advisory comes from context_advisory.
/// If no hint exists, creates one with the context budget id/kind.
/// If a hint exists, keeps existing.text first and appends the new text.
pub(crate) fn merge_post_hints(
    mut hint: Option<crate::hints::HintDelivery>,
    loop_warnings: Vec<String>,
    post_check: Option<String>,
    context: Option<(u8, String)>,
) -> Option<crate::hints::HintDelivery> {
    let extras: Vec<String> = loop_warnings
        .into_iter()
        .chain(post_check)
        .chain(context.map(|(level, text)| {
            let id = hkit_core::context_budget::rule_id_for_level(level);
            // Store the level's rule_id in the text for the merge logic below
            format!("{}|{}", id, text)
        }))
        .collect();

    for extra in extras {
        if let Some(existing) = hint.as_mut() {
            // Check if this is a context advisory (contains rule_id prefix)
            if let Some((id, text)) = extra.split_once('|') {
                existing.text = format!("{}\n{}", existing.text, text);
                existing.id = id.to_string();
                existing.kind = "context_budget";
                existing.paths.clear();
            } else {
                existing.text = format!("{}\n{}", existing.text, extra);
            }
        } else {
            // First hint - check if it's a context advisory
            if let Some((id, text)) = extra.split_once('|') {
                hint = Some(crate::hints::HintDelivery {
                    id: id.to_string(),
                    kind: "context_budget",
                    text: text.to_string(),
                    paths: Vec::new(),
                });
            } else {
                hint = Some(crate::hints::HintDelivery {
                    id: "loop_guard".to_string(),
                    kind: "loop_guard",
                    text: extra,
                    paths: Vec::new(),
                });
            }
        }
    }
    hint
}

/// The host transcript is only opened read-only after `metadata` rules out a
/// FIFO, and never written.
fn transcript_usage(path: &Path) -> Option<hkit_core::context_budget::ContextUsage> {
    const SMALL_TAIL: u64 = 256 * 1024;
    const LARGE_TAIL: u64 = 2 * 1024 * 1024;
    let len = fs::metadata(path).ok().filter(|m| m.is_file())?.len();
    read_tail(path, len, SMALL_TAIL)
        .as_deref()
        .and_then(hkit_core::context_budget::latest_context_usage)
        .or_else(|| {
            if len <= SMALL_TAIL {
                return None;
            }
            read_tail(path, len, LARGE_TAIL)
                .as_deref()
                .and_then(hkit_core::context_budget::latest_context_usage)
        })
}

fn read_tail(path: &Path, len: u64, cap: u64) -> Option<String> {
    let mut file = File::open(path).ok()?;
    file.seek(SeekFrom::Start(len.saturating_sub(cap))).ok()?;
    let mut bytes = Vec::new();
    file.read_to_end(&mut bytes).ok()?;
    Some(String::from_utf8_lossy(&bytes).into_owned())
}

/// Whether the payload marks a *completed* context compaction.
pub(crate) fn is_compaction(payload: Option<&Value>) -> bool {
    payload
        .map(hkit_core::normalize_hook_payload)
        .is_some_and(|n| n.is_compaction())
}

fn tool_args(val: &Value) -> &Value {
    val.get("toolCall")
        .and_then(|c| c.get("args"))
        .or_else(|| val.get("tool_input"))
        .or_else(|| val.get("input"))
        .unwrap_or(val)
}

/// Raw-arg content fields in the required precedence order. Missing
/// content is fail-open: no signature, no write-thrash denial.
fn write_content_from_args(args: &Value) -> Option<String> {
    let text = |keys: &[&str]| {
        keys.iter()
            .find_map(|key| {
                args.get(*key)
                    .and_then(Value::as_str)
                    .filter(|s| !s.is_empty())
            })
            .map(str::to_string)
    };
    text(&[
        "patch_text",
        "patchText",
        "patch",
        "content",
        "text",
        "new_string",
        "new_str",
        "newString",
    ])
    .or_else(|| {
        args.get("edits")
            .map(Value::to_string)
            .filter(|s| s != "null")
    })
    .or_else(|| text(&["new_source", "newSource"]))
}

/// Extract an identical-write signature from a mutating tool payload. The
/// content hash comes from raw args (not the normalized payload) so host-specific
/// field spellings all collapse to the same `(tool, path, content)` key.
pub(crate) fn write_signature_from_payload(
    repo: &Path,
    payload: Option<&Value>,
) -> Option<WriteSignature> {
    let val = payload?;
    let norm = hkit_core::normalize_hook_payload(val);
    let tool = norm.tool_name;
    if tool.is_empty() || !hook_state::is_mutating_tool(&tool) {
        return None;
    }
    let content = write_content_from_args(tool_args(val))?;
    let raw_path = norm
        .target_path
        .or_else(|| hook_state::extract_touched_path(Some(val)))
        .or_else(|| {
            let args = tool_args(val);
            ["patch_text", "patchText", "patch"]
                .iter()
                .find_map(|key| args.get(*key).and_then(Value::as_str))
                .and_then(|text| parse_apply_patch_paths(repo, text).into_iter().next())
        })?;
    let path = rel(repo, Path::new(raw_path.trim_start_matches("./")));
    if path.is_empty() {
        return None;
    }
    let hash = blake3::hash(content.as_bytes()).to_hex().to_string();
    Some(WriteSignature::new(tool, path, hash))
}

/// Clear write-thrash counters in every session shard after a verifying PASS.
pub(crate) fn reset_all_write_thrash(repo: &Path) {
    // Real shards.
    let Ok(entries) = fs::read_dir(state_store::sessions_root(repo)) else {
        return;
    };
    for entry in entries.flatten() {
        let path = entry.path().join("loop_guard.json");
        if !path.is_file() {
            continue;
        }
        let _ = with_locked_json_or_default::<LoopGuardStore, ()>(&path, &mut |store| {
            for state in store.sessions.values_mut() {
                state.write_thrash_counts.clear();
                state.write_block_counts.clear();
            }
        });
    }
    // Shadow shards (SPEC-H38 P2): clear write-thrash counters there too so a
    // verify PASS resets shadow-mode anti_loop sessions.
    let shadow_root = repo.join(".storage/harness/shadow");
    let Ok(shadow_entries) = fs::read_dir(&shadow_root) else {
        return;
    };
    for entry in shadow_entries.flatten() {
        let path = entry.path().join("loop_guard.json");
        if !path.is_file() {
            continue;
        }
        let _ = with_locked_json_or_default::<LoopGuardStore, ()>(&path, &mut |store| {
            for state in store.sessions.values_mut() {
                state.write_thrash_counts.clear();
                state.write_block_counts.clear();
            }
        });
    }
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
    let norm = hkit_core::normalize_hook_payload(val);
    let tool = norm.tool_name;
    if tool.is_empty() {
        return Vec::new();
    }
    if tool == "apply_patch" {
        return norm
            .patch_text
            .as_deref()
            .map(|text| parse_apply_patch_paths(repo, text))
            .unwrap_or_default();
    }
    if hook_state::is_mutating_tool(&tool) {
        let Some(raw) = norm
            .target_path
            .or_else(|| hook_state::extract_touched_path(Some(val)))
        else {
            return Vec::new();
        };
        let clean = rel(repo, Path::new(raw.trim_start_matches("./")));
        return if clean.is_empty() {
            Vec::new()
        } else {
            vec![clean]
        };
    }
    if is_shell_tool(&tool) {
        return shell::analyze_shell_command(repo, tool_args(val)).mutations;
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
    let norm = hkit_core::normalize_hook_payload(val);
    let tool = norm.tool_name.clone();
    if tool.is_empty() {
        return Vec::new();
    }
    if is_shell_tool(&tool) {
        if shell_mode() == LoopShellMode::Off {
            return Vec::new();
        }
        return shell::analyze_shell_command(repo, tool_args(val)).reads;
    }
    if !hkit_core::loop_guard::is_read_only_tool(&tool) {
        return Vec::new();
    }
    let raw_path = norm
        .search_path
        .or_else(|| norm.target_path.clone())
        .or_else(|| hook_state::extract_touched_path(Some(val)))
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
    let (offset, limit, pattern) = (norm.offset, norm.limit, norm.search_pattern);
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

fn is_worker_handle(value: Option<&str>) -> bool {
    value.is_some_and(|s| s.starts_with("structworker_"))
}

pub(crate) fn headless_question_decision(payload: Option<&Value>) -> Option<HookDecision> {
    let worker_session = is_worker_handle(std::env::var("ORCA_TERMINAL_HANDLE").ok().as_deref());
    headless_question_decision_for(payload, worker_session)
}

pub(crate) fn headless_question_decision_for(
    payload: Option<&Value>,
    worker_session: bool,
) -> Option<HookDecision> {
    if !worker_session {
        return None;
    }
    let tool = hkit_core::normalize_hook_payload(payload?).tool_name;
    if hkit_core::is_question_tool(&tool) {
        return Some(HookDecision::deny(
            "HG-HEADLESS-NO-QUESTION",
            "interactive question prompts are disabled in dispatched Orca workers",
            "No human is available to answer interactive prompts. Use `orca orchestration ask` only for critical coordinator blockers; otherwise state your assumption and proceed.",
        ));
    }
    None
}

pub(crate) fn pre_decision(
    root: &Path,
    payload: Option<&Value>,
    shadow: bool,
) -> Option<HookDecision> {
    let tool = hkit_core::normalize_hook_payload(payload?).tool_name;
    if is_shell_tool(&tool) && shell_mode() != LoopShellMode::Deny {
        return None;
    }
    let write_sig = write_signature_from_payload(root, payload);
    let sigs = signatures_from_payload(root, payload);
    if write_sig.is_none() && sigs.is_empty() {
        return None;
    }
    let session = session_key(payload);
    with_session_store(root, &session, shadow, |store| {
        let state = store.session_mut(&session);
        hkit_core::loop_guard::ensure_day(state, &Utc::now().format("%Y-%m-%d").to_string());
        // SPEC-H33: identical-write thrash is counted and checked before reads.
        if let Some(write) = &write_sig {
            hkit_core::loop_guard::record_write(state, write);
            if hkit_core::loop_guard::should_deny_write(state, write) {
                let path = write.path.clone();
                hkit_core::loop_guard::record_write_deny(state, write);
                return Some(HookDecision::deny(
                    hkit_core::loop_guard::LOOP_WRITE_RULE_ID,
                    format!(
                        "'{}' was written 3x with identical content since your last verify/last change",
                        path
                    ),
                    "Run 'hkit verify --diff --repo .' to clear the loop, or write genuinely different content.",
                ));
            }
        }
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
        let path = blocked.path.clone();
        hkit_core::loop_guard::record_deny(state, blocked);
        Some(HookDecision::deny(
            hkit_core::loop_guard::LOOP_GUARD_RULE_ID,
            format!(
                "'{}' was already read {}x since your last edit or compaction",
                path, prior
            ),
            "Read and shell cat/head/tail/sed share one budget. Read only the specific 1-based line range you still need, or proceed to editing.",
        ))
    })
}

#[cfg(test)]
pub(crate) fn record_post(root: &Path, payload: Option<&Value>) -> Vec<String> {
    record_post_excluding(root, payload, &[], false)
}

pub(crate) fn record_post_excluding(
    root: &Path,
    payload: Option<&Value>,
    exclude_paths: &[String],
    shadow: bool,
) -> Vec<String> {
    let sigs: Vec<ReadSignature> = signatures_from_payload(root, payload)
        .into_iter()
        .filter(|sig| !exclude_paths.iter().any(|p| p == &sig.path))
        .collect();
    if sigs.is_empty() {
        return Vec::new();
    }
    let session = session_key(payload);
    with_session_store(root, &session, shadow, |store| {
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
        warnings
    })
}

#[cfg(test)]
#[path = "loop_guard_state_tests.rs"]
mod tests;
