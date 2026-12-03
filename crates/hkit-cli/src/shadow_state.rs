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

pub(crate) fn auto_verify_mode(repo: &Path) -> hkit_core::config::CompletionProofAutoVerify {
    crate::config::load_harness_config(repo)
        .ok()
        .flatten()
        .map(|c| c.completion_proof_auto_verify)
        .unwrap_or_default()
}

pub(crate) fn profile(repo: &Path) -> String {
    let env = |k: &str| std::env::var(k).ok();
    let (auto, hints, shell) = (
        env("HKIT_AUTO_VERIFY"),
        env("HKIT_HINTS"),
        env("HKIT_LOOP_SHELL"),
    );
    let mut envs: Vec<(&str, Option<&str>)> = vec![
        ("HKIT_AUTO_VERIFY", auto.as_deref()),
        ("HKIT_HINTS", hints.as_deref()),
        ("HKIT_LOOP_SHELL", shell.as_deref()),
    ];
    // Mix the receipt mode into the hash ONLY when `receipt`, so `always` /
    // absent keep the historical profile hashes byte-identical.
    if auto_verify_mode(repo) == hkit_core::config::CompletionProofAutoVerify::Receipt {
        envs.push(("COMPLETION_PROOF_AUTO_VERIFY", Some("receipt")));
    }
    features::profile_hash(&modes(repo), &envs)
}

pub(crate) fn record(
    root: &Path,
    inputs: &crate::hook::HookEventInputs<'_>,
    shadowed: &hkit_core::HookDecision,
    basis: Option<&str>,
) {
    let mut event = crate::hook::build_hook_event(root, inputs.clone(), shadowed, None);
    event.decision = hkit_core::Decision::Allow;
    event.rule_id = shadowed.rule_id.clone();
    event.reason = shadowed.reason.clone();
    event.remediation = shadowed.remediation.clone();
    event.shadow_of = Some(shadowed.decision);
    event.shadow_basis = basis.map(str::to_string);
    hkit_core::append_hook_event(root, &event);
}

pub(crate) fn anti_loop_gate(
    root: &Path,
    session_id: &str,
    payload: Option<&serde_json::Value>,
    modes: &features::FeatureModes,
) -> (
    Option<hkit_core::HookDecision>,
    Vec<(hkit_core::HookDecision, Option<String>)>,
) {
    let al = features::mode(modes, Group::AntiLoop);
    if al == Mode::Off {
        return (None, Vec::new());
    }
    let shadow = al == Mode::Shadow;
    let mut shadows = Vec::new();
    let d = crate::loop_guard_state::headless_question_decision(payload)
        .or_else(|| crate::loop_guard_state::pre_decision(root, payload, shadow));
    let applied = match al {
        Mode::Deny => {
            if let Some(d) = &d {
                if d.decision == hkit_core::Decision::Deny {
                    crate::hook_state::record_deny(root, session_id);
                }
            }
            d
        }
        Mode::Shadow => {
            if let Some(d) = d {
                if d.decision == hkit_core::Decision::Deny {
                    shadows.push((d, None));
                }
            }
            None
        }
        Mode::Off => None,
    };
    (applied, shadows)
}

/// Load `harness.yaml` feature modes for a post/stop hook; an invalid config is
/// recorded and emitted as a fail-closed `HG-CONFIG-INVALID` deny (exit code in `Err`).
pub(crate) fn ensure_config(
    root: &Path,
    host: crate::HookHost,
    payload: Option<&serde_json::Value>,
    hk: hkit_core::HostKind,
    phase: &str,
    emit: fn(&hkit_core::HookDecision, hkit_core::HostKind) -> u8,
) -> Result<features::FeatureModes, u8> {
    match crate::config::load_harness_config(root) {
        Ok(cfg) => Ok(cfg.map(|c| c.features).unwrap_or_default()),
        Err(err) => {
            let decision = hkit_core::HookDecision::deny(
                "HG-CONFIG-INVALID",
                err,
                "Run `hkit doctor --repo .` and fix harness.yaml.".to_string(),
            );
            let inputs = crate::hook::HookEventInputs {
                phase,
                host,
                payload,
                tool_name: None,
                target_path: None,
            };
            crate::hook::record_hook_event(root, inputs, &decision, None);
            Err(emit(&decision, hk))
        }
    }
}

pub(crate) fn record_shadows(
    root: &Path,
    inputs: &crate::hook::HookEventInputs<'_>,
    shadows: &[(hkit_core::HookDecision, Option<String>)],
) {
    for (sh, basis) in shadows {
        record(root, inputs, sh, basis.as_deref());
    }
}
