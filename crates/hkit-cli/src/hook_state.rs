//! Hook state persistence, circuit-breaker updates, and working-tree hashing.
#![forbid(unsafe_code)]
#![deny(clippy::unwrap_used, clippy::expect_used, clippy::panic)]
use crate::hook::{build_hook_event, HookEventInputs};
use crate::run_cmd_in;
use crate::state_store::{self, with_locked_json};
use hkit_core::features::{self, mode, FeatureModes, Group, Mode};
use hkit_core::{
    hooks::append_hook_event, normalize_hook_payload, update_circuit_breaker, Decision,
    HookDecision, HookState, HostKind, NormalizedHookPayload,
};
use serde_json::{json, Value};
use std::fs;
use std::path::{Path, PathBuf};

#[path = "end_gate.rs"]
mod end_gate;

#[path = "hook_docs_gate.rs"]
mod hook_docs_gate;
pub(crate) use hook_docs_gate::{docs_only_dirty, docs_only_stop_decision};

#[path = "hook_emit.rs"]
mod hook_emit;
pub(crate) use hook_emit::{emit_decision, emit_stop, stop_render};
/// Circuit-breaker shard for one session. R5: workers on a shared worktree
/// must never trip each other's breaker.
pub(crate) fn hook_state_path(repo: &Path, session_id: &str) -> PathBuf {
    state_store::session_dir(repo, session_id).join("hook_state.json")
}
pub(crate) fn record_deny(repo: &Path, session_id: &str) {
    let state_path = hook_state_path(repo, session_id);
    let _ = with_locked_json::<HookState, _>(&state_path, |state| {
        state.total_denies = state.total_denies.saturating_add(1);
        state.recent_denies = state.recent_denies.saturating_add(1);
    });
}
/// PostToolUse hook: update the session's circuit breaker with the latest outcome.
/// The session is derived from the normalized payload so every host shares one path.
pub(crate) type PostHookResult = (
    HookDecision,
    Option<crate::hints::HintDelivery>,
    Vec<(HookDecision, Option<String>)>,
    // Metadata of a hint suppressed by `context_economy: shadow` (logged, never delivered).
    Option<Value>,
);

#[cfg(test)]
pub(crate) fn run_hook_post(
    repo: &Path,
    failure_sig: Option<String>,
    ok: bool,
    payload: Option<&Value>,
) -> (HookDecision, Option<crate::hints::HintDelivery>) {
    let session = crate::loop_guard_state::session_key(payload);
    let hk = payload
        .map(|val| normalize_hook_payload(val).host)
        .unwrap_or_default();
    let modes = crate::loop_guard_state::shadow_state::modes(repo);
    let (decision, hint, _shadows, _shadow_hint) =
        run_hook_post_for_session(repo, &session, failure_sig, ok, payload, hk, &modes);
    (decision, hint)
}
/// Session-explicit variant used by the dispatcher after compaction handling.
pub(crate) fn run_hook_post_for_session(
    repo: &Path,
    session_id: &str,
    failure_sig: Option<String>,
    ok: bool,
    payload: Option<&Value>,
    hk: HostKind,
    modes: &FeatureModes,
) -> PostHookResult {
    let state_path = hook_state_path(repo, session_id);
    let norm = payload.map(normalize_hook_payload);
    // Safety: corrupt-state check on the REAL state file in every mode.
    if state_path.exists()
        && fs::read_to_string(&state_path)
            .ok()
            .and_then(|raw| serde_json::from_str::<HookState>(&raw).ok())
            .is_none()
    {
        return (
            HookDecision::deny(
                "HG-HOOK-CORRUPT-STATE",
                format!("corrupt hook state file '{}'", state_path.display()),
                format!(
                    "Remove or repair {} before continuing.",
                    state_path.display()
                ),
            ),
            None,
            Vec::new(),
            None,
        );
    }
    let resolved_sig = if ok {
        None
    } else if let Some(sig) = failure_sig {
        Some(sig)
    } else {
        norm.as_ref()
            .and_then(|n| n.failure_sig.clone())
            .or_else(|| payload.and_then(extract_post_failure_sig))
    };
    let (al, ce, cq) = (
        mode(modes, Group::AntiLoop),
        mode(modes, Group::ContextEconomy),
        mode(modes, Group::CodeQuality),
    );
    let shadow = al == Mode::Shadow;
    let mut shadows: Vec<(HookDecision, Option<String>)> = Vec::new();
    let decision = if al == Mode::Off {
        HookDecision::allow(
            "HG-POST-RESET",
            "anti_loop off: circuit breaker not evaluated",
        )
    } else {
        let store_path = if shadow {
            crate::loop_guard_state::shadow_state::dir(repo, session_id).join("hook_state.json")
        } else {
            state_path.clone()
        };
        match with_locked_json::<HookState, _>(&store_path, |state| {
            update_circuit_breaker(state, resolved_sig.as_deref())
        }) {
            Ok(d) => {
                if shadow && d.decision == hkit_core::Decision::Deny {
                    shadows.push((d, None));
                    HookDecision::allow(
                        "HG-POST-RECORDED",
                        "anti_loop shadow: breaker deny not applied",
                    )
                } else {
                    d
                }
            }
            Err(err) => {
                return (
                    HookDecision::deny(
                        "HG-HOOK-CORRUPT-STATE",
                        err,
                        format!(
                            "Remove or repair {} before continuing.",
                            store_path.display()
                        ),
                    ),
                    None,
                    shadows,
                    None,
                )
            }
        }
    };
    // Loop guard: record successful reads/searches and surface advisory warnings
    // in the same PostToolUse `additionalContext` as hints. Warnings are NOT
    // generated through `hints::claim`, so they never consume hint slots.
    let session = norm
        .as_ref()
        .and_then(|n| n.session_id.clone())
        .unwrap_or_else(|| crate::loop_guard_state::session_key(payload));
    let mut loop_warnings: Vec<String> = Vec::new();
    let mut hint = None;
    let mut shadow_hint = None;
    if resolved_sig.is_none() {
        let tool = extract_tool_name(payload);
        let mutated = crate::loop_guard_state::mutated_paths_from_payload(repo, payload);
        // Zero-action guard input: any mutating tool use marks the session as editing.
        if !mutated.is_empty() {
            note_session_edit(repo, &session);
        }
        if al != Mode::Off {
            if norm.as_ref().is_some_and(|n| n.is_compaction())
                || crate::loop_guard_state::is_compaction(payload)
            {
                crate::loop_guard_state::with_session_store(repo, &session, shadow, |store| {
                    hkit_core::loop_guard::reset_session(store.session_mut(&session));
                });
            } else {
                if !mutated.is_empty() {
                    crate::loop_guard_state::with_session_store(repo, &session, shadow, |store| {
                        let guard = store.session_mut(&session);
                        for path in &mutated {
                            hkit_core::loop_guard::reset_path(guard, path);
                        }
                    });
                }
                if !tool.as_deref().is_some_and(is_mutating_tool) {
                    let warnings = crate::loop_guard_state::record_post_excluding(
                        repo, payload, &mutated, shadow,
                    );
                    if !shadow {
                        loop_warnings = warnings;
                    }
                }
            }
        }
        let refresh = !mutated.is_empty() || should_refresh_jit(tool.as_deref());
        // One git collection feeds both the hint engine and JIT delta.
        let changed = if refresh {
            crate::collect_changed_paths(repo)
        } else {
            Vec::new()
        };
        if ce != Mode::Off {
            let built = crate::hints::build_post_hint(repo, payload, &changed, ce == Mode::Shadow);
            if ce == Mode::Shadow {
                shadow_hint = built.map(|h| h.log_value(true));
            } else {
                hint = built;
            }
        }
        if refresh {
            crate::intel::refresh_jit_delta(
                repo,
                norm.as_ref()
                    .and_then(|n| n.target_path.clone())
                    .or_else(|| extract_touched_path(payload))
                    .as_deref()
                    .or_else(|| mutated.first().map(String::as_str)),
            );
        }
    }
    let post_check = if resolved_sig.is_none() && cq == Mode::Deny {
        crate::verify_rules::maybe_run_post_checks(repo, payload)
    } else {
        None
    };
    // File-budget hint (SPEC-H45 T02): dispatch handles deny/shadow/off.
    let (file_budget_hint, file_budget_rule) =
        crate::verify_rules::dispatch_file_budget_hint(repo, payload, cq, &mut shadows);
    if let (Some(msg), Some(rule_id)) = (file_budget_hint.clone(), file_budget_rule) {
        if let Some(h) = hint.as_mut() {
            h.text = format!("{}\n{}", h.text, msg);
        } else {
            hint = Some(crate::hints::HintDelivery {
                id: rule_id.clone(),
                text: msg.clone(),
                kind: "file_budget",
                paths: Vec::new(),
            });
        }
        let fb_decision = HookDecision::deny(&rule_id, msg, "Split or trim the file.".to_string());
        let hook_host = match hk {
            HostKind::Agy => crate::HookHost::Antigravity,
            HostKind::Codex => crate::HookHost::Codex,
            HostKind::Claude => crate::HookHost::Claude,
            _ => crate::HookHost::Standard,
        };
        let inputs = HookEventInputs {
            phase: "post",
            host: hook_host,
            payload,
            tool_name: norm.as_ref().map(|n| n.tool_name.clone()),
            target_path: norm.as_ref().and_then(|n| n.target_path.clone()),
        };
        append_hook_event(repo, &build_hook_event(repo, inputs, &fb_decision, None));
    }
    let context_line = if resolved_sig.is_none()
        && ce == Mode::Deny
        && !norm.as_ref().is_some_and(|n| n.is_compaction())
        && matches!(hk, HostKind::Standard | HostKind::Claude)
    {
        norm.as_ref().and_then(|n| {
            crate::loop_guard_state::context_line(
                repo,
                &session,
                n,
                crate::loop_guard_state::ContextSlot::Agent,
            )
        })
    } else {
        None
    };
    for extra in loop_warnings
        .into_iter()
        .chain(post_check)
        .chain(context_line)
    {
        if let Some(existing) = hint.as_mut() {
            existing.text = format!("{}\n{}", existing.text, extra);
        } else {
            hint = Some(crate::hints::HintDelivery {
                id: "loop_guard".to_string(),
                text: extra,
                kind: "loop_guard",
                paths: Vec::new(),
            });
        }
    }
    // Transparent receipt reuse (default mode included): a successful bash run of a
    // configured verify command on the unchanged working tree is recorded as a scoped
    // receipt, so `hook stop` accepts it without a duplicate `verify --diff` run.
    {
        let cmd = crate::hook_state::extract_pre_command(None, payload);
        if let Some(c) = cmd {
            let cwd_ok = payload
                .and_then(|v| {
                    v.get("tool_input")
                        .and_then(|t| t.get("workdir").or_else(|| t.get("cwd")))
                        .or_else(|| v.get("cwd"))
                        .or_else(|| v.get("workdir"))
                })
                .and_then(|x| x.as_str())
                .map(|w| w == repo.to_string_lossy())
                .unwrap_or(false);
            let success = ok && resolved_sig.is_none();
            crate::scoped_receipts::record_scoped_receipt(repo, &c, cwd_ok, success);
        }
    }
    (decision, hint, shadows, shadow_hint)
}
/// Extract a tool name through the shared normalizer, retaining the legacy
/// top-level `tool` spelling that the normalizer does not cover.
pub(crate) fn extract_tool_name(payload: Option<&Value>) -> Option<String> {
    let val = payload?;
    let norm = normalize_hook_payload(val);
    if !norm.tool_name.is_empty() {
        return Some(norm.raw_tool_name.unwrap_or(norm.tool_name));
    }
    val.get("tool")
        .and_then(Value::as_str)
        .filter(|s| !s.trim().is_empty())
        .map(str::to_string)
}
/// True when `name` is a recognized mutating/editing tool (core-owned set).
pub(crate) fn is_mutating_tool(name: &str) -> bool {
    hkit_core::is_mutating_tool(name)
}
/// Only recognized mutating tools (or legacy payloads with no tool name)
/// refresh JIT state; read-only and unrecognized tools are skipped.
fn should_refresh_jit(tool: Option<&str>) -> bool {
    tool.is_none_or(is_mutating_tool)
}
pub(crate) const TOUCHED_PATH_KEYS: &[&str] = &[
    "Path",
    "TargetFile",
    "AbsolutePath",
    "filePath",
    "file_path",
    "target_path",
    "path",
];
/// Extract an optional touched file path through the shared normalizer.
pub(crate) fn extract_touched_path(payload: Option<&Value>) -> Option<String> {
    let val = payload?;
    let norm = normalize_hook_payload(val);
    norm.target_path.or_else(|| {
        let args = val
            .get("toolCall")
            .and_then(|c| c.get("args"))
            .or_else(|| val.get("tool_input"))
            .or_else(|| val.get("input"))
            .unwrap_or(val);
        TOUCHED_PATH_KEYS
            .iter()
            .find_map(|key| args.get(*key).and_then(Value::as_str))
            .filter(|s| !s.trim().is_empty())
            .map(str::to_string)
    })
}
/// Extract an optional failure signature from a PostToolUse payload.
fn extract_post_failure_sig(val: &Value) -> Option<String> {
    let text = |key: &str| {
        val.get(key)
            .and_then(Value::as_str)
            .filter(|s| !s.trim().is_empty())
            .map(str::to_string)
    };
    if let Some(sig) = text("failure_signature").or_else(|| text("error")) {
        return Some(sig);
    }
    let is_err = val
        .get("is_error")
        .and_then(Value::as_bool)
        .unwrap_or(false)
        || val
            .get("exit_code")
            .and_then(Value::as_i64)
            .is_some_and(|code| code != 0);
    is_err.then(|| {
        text("content")
            .or_else(|| text("tool_response"))
            .unwrap_or_else(|| "tool execution error".to_string())
    })
}
/// Hash the content git would commit with `git add -A`; HEAD is not an input.
pub(crate) fn compute_working_tree_hash(repo: &Path) -> String {
    let mut entries: std::collections::BTreeMap<String, (String, String)> =
        std::collections::BTreeMap::new();
    let (ok, index) = run_cmd_in(repo, "git", &["ls-files", "-s", "-z"]);
    if ok {
        for record in index.split('\0').filter(|s| !s.is_empty()) {
            let Some((meta, path)) = record.split_once('\t') else {
                continue;
            };
            let mut fields = meta.split_whitespace();
            let (Some(mode), Some(blob)) = (fields.next(), fields.next()) else {
                continue;
            };
            entries.insert(path.to_string(), (mode.to_string(), blob.to_string()));
        }
    }
    let mut changed: Vec<String> = Vec::new();
    for args in [
        vec!["diff", "--relative", "--name-only", "-z"],
        vec!["ls-files", "--others", "--exclude-standard", "-z"],
    ] {
        let (ok, out) = run_cmd_in(repo, "git", &args);
        if ok {
            changed.extend(
                out.split('\0')
                    .filter(|s| !s.is_empty())
                    .map(str::to_string),
            );
        }
    }
    changed.sort();
    changed.dedup();
    let mut to_hash: Vec<(String, String)> = Vec::new();
    for rel in &changed {
        match fs::symlink_metadata(repo.join(rel)) {
            Ok(meta) if meta.is_file() => {
                #[cfg(unix)]
                let executable = {
                    use std::os::unix::fs::PermissionsExt;
                    meta.permissions().mode() & 0o111 != 0
                };
                #[cfg(not(unix))]
                let executable = false;
                let mode = if executable { "100755" } else { "100644" };
                to_hash.push((rel.clone(), mode.to_string()));
            }
            Err(err) if err.kind() == std::io::ErrorKind::NotFound => {
                entries.remove(rel);
            }
            // Symlinks, directories and submodules keep their index entry.
            _ => {}
        }
    }
    // A failed chunk keeps those paths' index entries; never parse failed output.
    for chunk in to_hash.chunks(256) {
        let owned: Vec<String> = chunk.iter().map(|(path, _)| path.clone()).collect();
        let args: Vec<&str> = std::iter::once("hash-object")
            .chain(std::iter::once("--"))
            .chain(owned.iter().map(String::as_str))
            .collect();
        let (ok, out) = run_cmd_in(repo, "git", &args);
        if !ok {
            continue;
        }
        for ((path, mode), blob) in chunk.iter().zip(out.lines()) {
            entries.insert(path.clone(), (mode.clone(), blob.to_string()));
        }
    }
    let mut hasher = blake3::Hasher::new();
    for (path, (mode, blob)) in entries {
        hasher.update(path.as_bytes());
        hasher.update(b"\0");
        hasher.update(mode.as_bytes());
        hasher.update(b"\0");
        hasher.update(blob.as_bytes());
        hasher.update(b"\0");
    }
    format!("blake3:{}", hasher.finalize().to_hex())
}
/// Stop hook: verify receipt integrity before delegating to the stop gate.
pub(crate) fn run_hook_stop(repo: &Path, max_age_secs: u64) -> HookDecision {
    use hkit_core::{compute_canonical_receipt_hash, evaluate_stop_gate, EvidenceReceipt};
    state_store::gc(repo, state_store::DEFAULT_MAX_AGE_SECS);
    if let Some(dirty) = docs_only_dirty(repo) {
        return docs_only_stop_decision(repo, &dirty);
    }
    let tampered = |reason: String| {
        HookDecision::deny(
            "HG-STOP-TAMPERED-RECEIPT",
            reason,
            "Re-run `hkit verify` to regenerate a valid receipt.",
        )
    };
    let tree_hash = compute_working_tree_hash(repo);
    let receipt_path = repo.join(".storage/receipts/latest.json");
    let receipt: Option<EvidenceReceipt> = if receipt_path.exists() {
        match fs::read_to_string(&receipt_path) {
            Ok(raw) => match serde_json::from_str::<EvidenceReceipt>(&raw) {
                Ok(r) => Some(r),
                Err(e) => return tampered(format!("latest.json failed JSON parse: {e}")),
            },
            Err(e) => return tampered(format!("latest.json unreadable: {e}")),
        }
    } else {
        None
    };
    if let Some(r) = receipt.as_ref() {
        let expected = compute_canonical_receipt_hash(r);
        if r.receipt_hash != expected {
            return tampered(format!(
                "receipt hash mismatch: stored '{}' != computed '{expected}'",
                r.receipt_hash
            ));
        }
    }
    evaluate_stop_gate(
        receipt.as_ref(),
        &tree_hash,
        max_age_secs,
        crate::now_epoch_secs(),
    )
}
/// Opt-in zero-action guard for autonomous issue-solving runs: `HKIT_REQUIRE_EDIT=1`
/// lets `hook stop` deny a clean tree when the session never edited any file.
/// Unset/`0` keeps the interactive default (clean tree always allows).
pub(crate) fn require_edit_enabled() -> bool {
    matches!(
        std::env::var("HKIT_REQUIRE_EDIT").as_deref(),
        Ok("1") | Ok("true")
    )
}

fn edit_marker_path(repo: &Path, session_id: &str) -> PathBuf {
    state_store::session_dir(repo, session_id).join("edit_seen.json")
}
/// Record that the session performed at least one file edit/write.
pub(crate) fn note_session_edit(repo: &Path, session_id: &str) {
    let path = edit_marker_path(repo, session_id);
    let _ = state_store::with_locked_json_or_default::<Value, _>(&path, &mut |entry| {
        if !entry.is_object() {
            *entry = json!({});
        }
        let n = entry.get("edits").and_then(Value::as_u64).unwrap_or(0) + 1;
        entry["edits"] = json!(n);
    });
}
/// True when the session recorded at least one file edit/write.
pub(crate) fn session_has_edits(repo: &Path, session_id: Option<&str>) -> bool {
    let key = session_id.unwrap_or("__default");
    fs::read_to_string(edit_marker_path(repo, key))
        .ok()
        .and_then(|raw| serde_json::from_str::<Value>(&raw).ok())
        .and_then(|v| v.get("edits").and_then(Value::as_u64))
        .is_some_and(|n| n > 0)
}
/// True when `repo` has uncommitted changes. Non-git fixtures fail closed as dirty.
pub(crate) fn is_working_tree_dirty(repo: &Path) -> bool {
    let (inside, _) = run_cmd_in(repo, "git", &["rev-parse", "--is-inside-work-tree"]);
    if !inside {
        return true;
    }
    let (_, status) = run_cmd_in(repo, "git", &["status", "--porcelain"]);
    !status.trim().is_empty()
}
/// SPEC-H38: a stop deny whose rule group is `off`/`shadow` becomes an allow; only
/// `shadow` keeps the denial as the counterfactual. `None` means enforce as usual,
/// which includes safety and unknown rules (they resolve to `Mode::Deny`).
pub(crate) fn stop_rule_mode(
    modes: &FeatureModes,
    raw: &HookDecision,
) -> Option<(HookDecision, Option<HookDecision>)> {
    let mode = features::rule_mode(modes, &raw.rule_id);
    if raw.decision != Decision::Deny || mode == Mode::Deny {
        return None;
    }
    let group = features::group_for_rule(&raw.rule_id).as_str();
    let shadow = mode == Mode::Shadow;
    let label = if shadow { "shadow" } else { "off" };
    let allow = HookDecision::allow(
        "HG-STOP-OK",
        format!("{group} {label}: stop rule not applied"),
    );
    Some((allow, shadow.then(|| raw.clone())))
}
/// Evaluate the stop gate with two independent caps (SPEC-H05 R4):
/// 2 denials per (session, tree hash) and 5 consecutive `stop_hook_active` stops.
/// Returns `(applied, shadowed)`; the mode is checked per returned rule.
pub(crate) fn evaluate_stop_with_cap(
    repo: &Path,
    norm: Option<&NormalizedHookPayload>,
    max_age_secs: u64,
    modes: &FeatureModes,
) -> (HookDecision, Option<HookDecision>) {
    let (require_dirty, stop_hook_active, session_id) = match norm {
        Some(n) => (n.require_dirty, n.stop_hook_active, n.session_id.as_deref()),
        None => (false, false, None),
    };
    let scoped = require_dirty || stop_hook_active || session_id.is_some();
    let clean_tree = scoped && !is_working_tree_dirty(repo);
    // Opt-in zero-action guard (`HKIT_REQUIRE_EDIT=1`): on a clean tree in an
    // autonomous run, deny when the session never edited a file. The deny flows
    // through the stop_gate.json retry cap below, so it can never loop forever.
    let zero_edit_deny =
        if clean_tree && require_edit_enabled() && !session_has_edits(repo, session_id) {
            Some(HookDecision::deny(
                "HG-STOP-ZERO-EDITS",
                "no files have been modified in this session",
                "No files have been modified yet. Implement and verify the fix before finishing.",
            ))
        } else {
            None
        };
    if clean_tree && zero_edit_deny.is_none() {
        return (
            HookDecision::allow(
                "HG-STOP-CLEAN-TREE",
                "working tree is clean; verification not required",
            ),
            None,
        );
    }
    let raw = match &zero_edit_deny {
        Some(d) => d.clone(),
        None => run_hook_stop(repo, max_age_secs),
    };
    if let Some(skipped) = stop_rule_mode(modes, &raw) {
        return skipped;
    }
    // end_gate (auto-verify) only runs when completion_proof is in Deny mode;
    // otherwise the raw deny (which may come from another deny-mode group such
    // as sdlc_discipline/code_quality) is kept as-is. The stop_gate cap below
    // still applies to any non-safety Deny that survived stop_rule_mode, so a
    // shadow/off completion_proof cannot disable the retry cap for other groups.
    // A clean-tree zero-edit deny skips auto-verify: there is nothing to verify.
    let decision = if zero_edit_deny.is_some() {
        raw
    } else if features::mode(modes, Group::CompletionProof) == Mode::Deny {
        end_gate::resolve_default(repo, raw, "HG-STOP")
    } else {
        raw
    };
    if !scoped {
        return (decision, None);
    }
    let key = session_id.unwrap_or("__default");
    let path = state_store::session_dir(repo, key).join("stop_gate.json");
    if decision.decision == Decision::Allow {
        let _ = fs::remove_file(&path);
        return (decision, None);
    }
    let tree_hash = compute_working_tree_hash(repo);
    let (attempts, active_streak) =
        state_store::with_locked_json_or_default::<Value, _>(&path, &mut |entry| {
            if !entry.is_object() {
                *entry = json!({"tree_hash": tree_hash, "attempts": 0, "active_streak": 0});
            }
            if entry.get("tree_hash").and_then(Value::as_str) != Some(tree_hash.as_str()) {
                // A new tree resets only the per-tree budget; the consecutive
                // stop_hook_active streak must survive tree churn.
                entry["tree_hash"] = json!(tree_hash);
                entry["attempts"] = json!(0);
            }
            let attempts = entry.get("attempts").and_then(Value::as_u64).unwrap_or(0) + 1;
            let streak = if stop_hook_active {
                entry
                    .get("active_streak")
                    .and_then(Value::as_u64)
                    .unwrap_or(0)
                    + 1
            } else {
                0
            };
            entry["attempts"] = json!(attempts);
            entry["active_streak"] = json!(streak);
            (attempts, streak)
        })
        .unwrap_or((1, u64::from(stop_hook_active)));
    if attempts <= 2 && active_streak <= 5 {
        return (decision, None);
    }
    let repaired = decision.reason.clone();
    let mut mapped = decision;
    mapped.rule_id = "HG-STOP-UNSATISFIED".to_string();
    mapped.decision = Decision::Allow;
    mapped.exit_code = 0;
    mapped.reason = format!(
        "stop gate retry cap exhausted (attempts={attempts}/2, consecutive stop_hook_active={active_streak}/5): {repaired}"
    );
    mapped.remediation = None;
    (mapped, None)
}
/// Extract a shell command from a PreToolUse `--cmd` flag or payload shape.
pub(crate) fn extract_pre_command(cmd: Option<&str>, payload: Option<&Value>) -> Option<String> {
    if let Some(c) = cmd.filter(|s| !s.trim().is_empty()) {
        return Some(c.to_string());
    }
    let val = payload?;
    let norm = normalize_hook_payload(val);
    norm.command.or_else(|| {
        val.get("tool_input")
            .and_then(|i| i.get("command"))
            .and_then(Value::as_str)
            .filter(|s| !s.trim().is_empty())
            .map(str::to_string)
    })
}
/// Deny a receipt-bearing command (`git commit` / successful `worker_done`) when
/// the working tree is dirty and the stop gate fails, remapping the rule id.
pub(crate) fn pre_receipt_gate(repo: &Path, cmd: &str) -> Option<HookDecision> {
    let prefix = if hkit_core::is_worker_done_success_command(cmd) {
        Some("HG-DONE")
    } else if hkit_core::is_git_commit_command(cmd) {
        Some("HG-COMMIT")
    } else {
        None
    }?;
    if prefix == "HG-COMMIT"
        && (crate::contract::red_commit_gate(repo, cmd)
            || hkit_core::shell_policy::is_verify_then_commit(cmd))
    {
        return None;
    }
    let target = if let Some(d) = (prefix == "HG-COMMIT")
        .then(|| hkit_core::git_commit_target_dir(cmd))
        .flatten()
    {
        let t = if Path::new(&d).is_absolute() {
            PathBuf::from(d)
        } else {
            repo.join(d)
        };
        if !t.join("harness.yaml").exists() {
            return None;
        }
        t
    } else {
        repo.to_path_buf()
    };
    if !is_working_tree_dirty(&target) {
        return None;
    }
    end_gate::receipt_gate(&target, prefix)
}

#[cfg(test)]
#[path = "hook_state_tests.rs"]
mod tests;
