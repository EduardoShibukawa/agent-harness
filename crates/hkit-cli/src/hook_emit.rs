//! Host-schema-valid hook response renderers (moved out of hook_state.rs).
#![forbid(unsafe_code)]
#![deny(clippy::unwrap_used, clippy::expect_used, clippy::panic)]

use crate::hook::{agy_json, deny_reason, emit_standard};
use hkit_core::otel::{redact_canary, CANARY_SECRET};
use hkit_core::{Decision, HookDecision, HostKind};
use serde_json::{json, Value};

/// Emit host-schema-valid Pre/Post responses (Codex: no rule_id/exit_code).
pub(crate) fn emit_decision(decision: &HookDecision, hk: HostKind) -> u8 {
    match hk {
        HostKind::Agy => {
            println!(
                "{}",
                agy_json(decision, "deny".replace(CANARY_SECRET, "").as_str())
            );
            0
        }
        HostKind::Codex => {
            if decision.decision == Decision::Deny {
                let reason = redact_canary(&deny_reason(decision));
                println!("{}", json!({"decision": "block", "reason": reason}));
                eprintln!("{}", reason);
                2
            } else {
                0
            }
        }
        HostKind::Claude => {
            if decision.decision == Decision::Deny {
                eprintln!("{}", redact_canary(&deny_reason(decision)));
                2
            } else {
                0
            }
        }
        HostKind::Standard => {
            if decision.decision == Decision::Deny {
                emit_standard(decision)
            } else {
                0
            }
        }
    }
}

/// Build the Stop response using only host-allowed JSON keys (SPEC-H05 R4).
pub(crate) fn stop_render(decision: &HookDecision, hk: HostKind) -> (Option<Value>, u8) {
    let unsatisfied = decision.rule_id == "HG-STOP-UNSATISFIED";
    let message = format!("[hkit] HG-STOP-UNSATISFIED: {}", decision.reason);
    match hk {
        HostKind::Agy => (Some(agy_json(decision, "continue")), 0),
        HostKind::Codex => {
            if unsatisfied {
                (Some(json!({"continue": true, "systemMessage": message})), 0)
            } else if decision.decision == Decision::Deny {
                (
                    Some(json!({"decision": "block", "reason": deny_reason(decision)})),
                    2,
                )
            } else {
                (Some(json!({})), 0)
            }
        }
        HostKind::Claude => {
            if unsatisfied {
                // Claude Stop rejects hookSpecificOutput; systemMessage only.
                (Some(json!({"systemMessage": message})), 0)
            } else if decision.decision == Decision::Deny {
                (None, 2)
            } else {
                (Some(json!({})), 0)
            }
        }
        HostKind::Standard => {
            let out = serde_json::to_value(decision).ok();
            if unsatisfied {
                (
                    Some(
                        json!({"rule_id": "HG-STOP-UNSATISFIED", "hookSpecificOutput": {"additionalContext": message}}),
                    ),
                    0,
                )
            } else {
                (
                    out,
                    if decision.decision == Decision::Deny {
                        2
                    } else {
                        0
                    },
                )
            }
        }
    }
}

/// Write the host-valid Stop response to stdout/stderr and return its exit code.
pub(crate) fn emit_stop(decision: &HookDecision, hk: HostKind) -> u8 {
    let (out, code) = stop_render(decision, hk);
    if let Some(out) = out {
        println!("{out}");
    }
    if code == 2 {
        eprintln!("{}", redact_canary(&deny_reason(decision)));
    }
    code
}
