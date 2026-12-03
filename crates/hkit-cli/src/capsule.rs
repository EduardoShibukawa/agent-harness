//! Deterministic, byte-bounded post-compaction capsule collector for CLI hooks.
#![forbid(unsafe_code)]
#![deny(clippy::unwrap_used, clippy::expect_used, clippy::panic)]
use crate::hook::{record_hook_event, HookEventInputs};
use crate::{canonical_repo, run_cmd_in, HookHost};
use hkit_core::features::{self, FeatureModes, Group, Mode};
use hkit_core::{
    extract_capsule_symbols, extract_dom_contract, find_missing_dom_ids,
    format_post_compact_capsule, CapsuleFileSummary, EvidenceReceipt, HookDecision, HostKind,
    NormalizedHookPayload, PostCompactCapsuleInput,
};
use serde_json::{json, Value};
use std::fs;
use std::path::Path;

const MAX_CAPSULE_FILES: usize = 16;
const CAPSULE_EXTS: &[&str] = &["html", "htm", "rs", "py", "ts", "tsx", "js", "jsx"];
const FALLBACK_VERIFY: &str = "hkit verify --repo .";
pub(crate) const CAPSULE_MAX_BYTES: usize = 6144;

fn git_lines(repo: &Path, args: &[&str]) -> Vec<String> {
    let (_, out) = run_cmd_in(repo, "git", args);
    out.lines()
        .map(str::trim)
        .filter(|line| !line.is_empty() && !line.contains(".storage/"))
        .take(48)
        .map(str::to_string)
        .collect()
}

fn config_verify_commands(repo: &Path) -> Vec<String> {
    let Ok(Some(cfg)) = crate::config::load_harness_config(repo) else {
        return vec![FALLBACK_VERIFY.to_string()];
    };
    let mut out: Vec<String> = cfg
        .verify_rules
        .iter()
        .flat_map(|rule| rule.run.iter().cloned())
        .collect();
    let stacks = cfg.stacks.as_deref().unwrap_or_default();
    if stacks.is_empty() {
        out.push(FALLBACK_VERIFY.to_string());
    }
    for stack in stacks {
        if let Some(cmds) = cfg.verify_commands.for_stack(stack) {
            out.extend(cmds.iter().cloned());
        }
    }
    out.truncate(6);
    out
}

fn read_receipt(repo: &Path, input: &mut PostCompactCapsuleInput) {
    let Ok(raw) = fs::read_to_string(repo.join(".storage/receipts/latest.json")) else {
        input.verify_commands = config_verify_commands(repo);
        return;
    };
    let Ok(receipt) = serde_json::from_str::<EvidenceReceipt>(&raw) else {
        input.verify_commands = config_verify_commands(repo);
        return;
    };
    input.tree_stale =
        receipt.working_tree_hash != crate::hook_state::compute_working_tree_hash(repo);
    input.verdict = Some(receipt.verdict.clone());
    input.summary = Some(receipt.summary.clone());
    input.verify_commands.push(receipt.command);
    if receipt.verdict != "PASS" || receipt.tests_failed > 0 {
        if let Ok(log) = fs::read_to_string(repo.join(".storage/receipts/last-fail.log")) {
            input.last_fail_log = Some(log);
        }
    }
}

fn collect_files(repo: &Path, jit_changed: &[String]) -> Vec<(String, String)> {
    let changed = crate::collect_changed_paths(repo);
    let mut candidates = Vec::new();
    super::collect_candidates_with_exts(repo, repo, CAPSULE_EXTS, &mut candidates);
    let rank = |rel: &str| -> u8 {
        if rel.ends_with(".html") || rel.ends_with(".htm") {
            0
        } else if changed.iter().any(|c| c == rel) || jit_changed.iter().any(|c| c == rel) {
            1
        } else {
            2
        }
    };
    candidates.sort_by(|a, b| {
        rank(&a.1)
            .cmp(&rank(&b.1))
            .then_with(|| b.0.cmp(&a.0))
            .then_with(|| a.1.cmp(&b.1))
    });
    candidates.truncate(MAX_CAPSULE_FILES);
    candidates
        .into_iter()
        .filter_map(|(len, rel, path)| super::read_map_source(&path, len).map(|src| (rel, src)))
        .collect()
}

fn build_input(repo: &Path) -> PostCompactCapsuleInput {
    let repo_abs = canonical_repo(repo);
    let mut input = PostCompactCapsuleInput::default();
    read_receipt(&repo_abs, &mut input);
    input.git_status = git_lines(&repo_abs, &["status", "--short"]);
    input.git_diff_stat = git_lines(&repo_abs, &["diff", "--stat"]);
    let jit = super::load_previous_bundle(&repo_abs);
    if let Some(bundle) = &jit {
        input.jit_changed_files = bundle.changed_files.clone();
        input.jit_diagnostics = bundle.diagnostics.clone();
    }
    let jit_changed: Vec<String> = jit.map(|bundle| bundle.changed_files).unwrap_or_default();
    let files = collect_files(&repo_abs, &jit_changed);
    let mut anchors = Vec::new();
    for (path, src) in &files {
        let found = extract_dom_contract(path, src);
        anchors.extend(found.clone());
        input.files.push(CapsuleFileSummary {
            path: path.clone(),
            lines: src.lines().count(),
            anchors: found,
            symbols: extract_capsule_symbols(path, src),
        });
    }
    input.missing_dom_ids = find_missing_dom_ids(&files, &anchors);
    input
}

pub(crate) fn dispatch_compact(
    root: &Path,
    host: HookHost,
    hk: HostKind,
    payload: Option<&Value>,
    norm: Option<&NormalizedHookPayload>,
    modes: &FeatureModes,
) -> u8 {
    let session = norm
        .and_then(|n| n.session_id.as_deref())
        .unwrap_or("default")
        .to_string();
    let anti_loop = features::mode(modes, Group::AntiLoop);
    if anti_loop != Mode::Off {
        let shadow = anti_loop == Mode::Shadow;
        crate::loop_guard_state::with_session_store(root, &session, shadow, |store| {
            hkit_core::loop_guard::reset_session(store.session_mut(&session));
        });
    }
    let decision = HookDecision::allow("HG-POST-COMPACT", "compaction boundary: capsule delivered");
    let inputs = HookEventInputs {
        phase: "post",
        host,
        payload,
        tool_name: None,
        target_path: None,
    };
    match features::mode(modes, Group::ContextEconomy) {
        Mode::Deny => record_hook_event(root, inputs, &decision, None),
        mode => {
            if mode == Mode::Shadow {
                crate::loop_guard_state::shadow_state::record(root, &inputs, &decision, None);
            }
            println!("{}", json!({}));
            return 0;
        }
    }
    let capsule = format_post_compact_capsule(&build_input(root), CAPSULE_MAX_BYTES);
    let event_name = payload
        .and_then(|p| p.get("hook_event_name").and_then(Value::as_str))
        .unwrap_or("PostToolUse");
    let output = match hk {
        HostKind::Standard => json!({
            "hookSpecificOutput": {
                "hookEventName": "PostToolUse",
                "additionalContext": capsule
            }
        }),
        HostKind::Claude if event_name == "SessionStart" => json!({
            "hookSpecificOutput": {
                "hookEventName": "SessionStart",
                "additionalContext": capsule
            }
        }),
        _ => json!({}),
    };
    println!("{output}");
    0
}
