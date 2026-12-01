//! Shadow-mode helpers for SPEC-H38 (anti_loop pre gates).
#![forbid(unsafe_code)]
#![deny(clippy::unwrap_used, clippy::expect_used, clippy::panic)]

use hkit_core::features::{self, Group, Mode};
use std::path::{Path, PathBuf};

pub(crate) fn dir(repo: &Path, session: &str) -> PathBuf {
    let base = crate::state_store::session_dir(repo, session);
    let shard = base.file_name().unwrap_or_default();
    repo.join(".storage/harness/shadow").join(shard)
}

pub(crate) fn modes(repo: &Path) -> features::FeatureModes {
    crate::config::load_harness_config(repo)
        .ok()
        .flatten()
        .map(|c| c.features)
        .unwrap_or_default()
}

pub(crate) fn record(
    root: &Path,
    inputs: &crate::hook::HookEventInputs<'_>,
    shadowed: &hkit_core::HookDecision,
    basis: Option<&str>,
) {
    let crate::hook::HookEventInputs {
        phase,
        host,
        payload,
        tool_name,
        target_path,
    } = inputs.clone();
    let mut event = hkit_core::HookEvent {
        timestamp_utc: chrono::Utc::now().to_rfc3339(),
        phase: phase.to_string(),
        tool_name,
        target_path,
        decision: shadowed.decision,
        rule_id: shadowed.rule_id.clone(),
        reason: shadowed.reason.clone(),
        remediation: shadowed.remediation.clone(),
        host: crate::hook::host_str(host).to_string(),
        repo_root: root.display().to_string(),
        payload_preview: crate::hook::payload_preview(payload),
        trace_id: std::env::var("TRACEPARENT")
            .ok()
            .and_then(|tp| hkit_core::otel::trace_id_from_traceparent(&tp)),
        hint: None,
        shadow_of: Some(shadowed.decision),
        shadow_basis: basis.map(str::to_string),
    };
    event.decision = hkit_core::Decision::Allow;
    hkit_core::append_hook_event(root, &event);
}

pub(crate) fn anti_loop_gate(
    root: &Path,
    session_id: &str,
    payload: Option<&serde_json::Value>,
) -> (
    Option<hkit_core::HookDecision>,
    Vec<hkit_core::HookDecision>,
) {
    let modes = modes(root);
    let al = features::mode(&modes, Group::AntiLoop);
    let mut shadows = Vec::new();
    let applied = match al {
        Mode::Off => None,
        Mode::Deny => {
            let d = crate::loop_guard_state::headless_question_decision(payload)
                .or_else(|| crate::loop_guard_state::pre_decision(root, payload, false));
            if let Some(d) = &d {
                if d.decision == hkit_core::Decision::Deny {
                    crate::hook_state::record_deny(root, session_id);
                }
            }
            d
        }
        Mode::Shadow => {
            let d = crate::loop_guard_state::headless_question_decision(payload)
                .or_else(|| crate::loop_guard_state::pre_decision(root, payload, true));
            if let Some(d) = d {
                if d.decision == hkit_core::Decision::Deny {
                    shadows.push(d);
                }
            }
            None
        }
    };
    (applied, shadows)
}
