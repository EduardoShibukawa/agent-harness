//! Stop-hook dispatch (moved out of `hook.rs` for the 750L cap).
#![forbid(unsafe_code)]
#![deny(clippy::unwrap_used, clippy::expect_used, clippy::panic)]
use super::{
    context_economy_on, host_kind, no_harness, record_hook_event, resolve_repo_root, stop_inputs,
};
use crate::hook_state::run_hook_stop;
use crate::loop_guard_state::{self, ContextSlot};
use crate::{run_cmd_in, HookHost};
use hkit_core::{
    normalize_hook_payload, should_agy_stop_continue, validate_struct_decision, Decision,
    HookDecision, HostKind, NormalizedHookPayload,
};
use serde_json::{json, Value};
use std::fs;
use std::path::Path;

pub(crate) fn dispatch_stop(
    repo: &Path,
    max_age_secs: u64,
    host: HookHost,
    require_harness_yaml: bool,
    validate_struct: Option<&Path>,
    payload: Option<&Value>,
) -> u8 {
    let root = resolve_repo_root(repo, payload);
    if let Some(code) = no_harness(
        &root,
        require_harness_yaml,
        host,
        payload,
        "HG-STOP-NO-HARNESS",
        false,
    ) {
        return code;
    }
    let norm = payload.map(normalize_hook_payload);
    let hk = host_kind(host, payload);
    let modes = match crate::loop_guard_state::shadow_state::ensure_config(
        &root,
        host,
        payload,
        hk,
        "stop",
        crate::hook_state::emit_stop,
    ) {
        Ok(m) => m,
        Err(code) => return code,
    };
    let awaiting = norm
        .as_ref()
        .and_then(|n| n.session_id.as_deref())
        .filter(|sid| !sid.trim().is_empty())
        .is_some_and(|sid| crate::loop_guard_state::awaiting_answer(&root, sid));
    // Optional structural gate: fail closed on an unknown-field/invalid-status payload.
    if let Some(candidate) = validate_struct {
        let path = root.join(candidate); // Path::join replaces base for absolute candidates.
        let name = path.file_name().and_then(|n| n.to_str()).unwrap_or("");
        let decision = match fs::read_to_string(&path) {
            Ok(raw) => validate_struct_decision(name, &raw),
            Err(e) => HookDecision::deny(
                "HG-STOP-INVALID-STRUCT",
                format!("cannot read '{}': {e}", path.display()),
                "Provide a readable JSON file at --validate-struct.",
            ),
        };
        if decision.decision == Decision::Deny {
            record_hook_event(&root, stop_inputs(host, payload), &decision, None);
            return crate::hook_state::emit_stop(&decision, hk);
        }
    }
    let awaiting_allow = HookDecision::allow(
        "HG-STOP-AWAITING-ANSWER",
        "turn ended after `orca orchestration ask`; waiting for the coordinator reply",
    );
    let anti_loop = hkit_core::features::mode(&modes, hkit_core::features::Group::AntiLoop);
    let short_circuit = awaiting && anti_loop == hkit_core::features::Mode::Deny;
    if awaiting && anti_loop == hkit_core::features::Mode::Shadow {
        crate::loop_guard_state::shadow_state::record(
            &root,
            &stop_inputs(host, payload),
            &awaiting_allow,
            None,
        );
    }
    let (decision, shadowed) = if short_circuit {
        (awaiting_allow, None)
    } else if hk == HostKind::Agy {
        agy_stop_decision(&root, norm.as_ref(), payload, max_age_secs, &modes)
    } else {
        crate::hook_state::evaluate_stop_with_cap(&root, norm.as_ref(), max_age_secs, &modes)
    };
    record_hook_event(&root, stop_inputs(host, payload), &decision, None);
    if let Some(sh) = &shadowed {
        crate::loop_guard_state::shadow_state::record(
            &root,
            &stop_inputs(host, payload),
            sh,
            Some("receipt_only"),
        );
    }
    if hk == HostKind::Claude {
        crate::claude_llm::emit(&root, payload);
    }
    crate::tool_spans::on_stop(&root);
    if hk == HostKind::Claude {
        if let (Some(rendered), 0) = crate::hook_state::stop_render(&decision, hk) {
            if rendered == json!({}) {
                let session = loop_guard_state::session_key(payload);
                let text = norm
                    .as_ref()
                    .filter(|_| context_economy_on(&modes))
                    .and_then(|n| {
                        loop_guard_state::context_line(
                            &root,
                            &session,
                            n,
                            ContextSlot::Owner,
                            (hk == hkit_core::HostKind::Claude).then_some("claude"),
                        )
                    });
                if let Some(text) = text {
                    println!("{}", json!({"systemMessage": text}));
                    return 0;
                }
            }
        }
    }
    crate::hook_state::emit_stop(&decision, hk)
}

pub(crate) fn agy_stop_decision(
    root: &Path,
    norm: Option<&NormalizedHookPayload>,
    payload: Option<&Value>,
    max_age_secs: u64,
    modes: &hkit_core::features::FeatureModes,
) -> (HookDecision, Option<HookDecision>) {
    let Some(n) = norm else {
        let raw = run_hook_stop(root, max_age_secs);
        return crate::hook_state::stop_rule_mode(modes, &raw).unwrap_or((raw, None));
    };
    let idle_false = payload
        .and_then(|val| val.get("fullyIdle"))
        .and_then(Value::as_bool)
        == Some(false);
    let allow = |reason| (HookDecision::allow("HG-AGY-STOP-ALLOW", reason), None);
    if idle_false || n.agy_termination_reason.as_deref() == Some("MAX_FORCED_INVOCATIONS") {
        return allow("fully idle or forced-invocation termination: not eligible for continuation");
    }
    let (ok, out) = run_cmd_in(root, "git", &["status", "--porcelain"]);
    let dirty = ok && !out.trim().is_empty();
    if !should_agy_stop_continue(
        n.agy_termination_reason.as_deref().unwrap_or(""),
        n.agy_continuation_active,
        dirty,
    ) {
        return allow("stop is not eligible for continuation");
    }
    crate::hook_state::evaluate_stop_with_cap(root, norm, max_age_secs, modes)
}
