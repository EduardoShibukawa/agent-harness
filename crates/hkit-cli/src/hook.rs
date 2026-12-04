//! Hook subcommands, working-tree hashing, and receipt integrity checks.
#![forbid(unsafe_code)]
#![deny(clippy::unwrap_used, clippy::expect_used, clippy::panic)]
use crate::loop_guard_state::{self, ContextSlot};
use crate::{agy_allow_json, canonical_repo, run_cmd_in, HookHost};
use hkit_core::{
    evaluate_pre_tool_use, evaluate_pre_tool_use_modes, normalize_hook_payload,
    should_agy_stop_continue, validate_struct_decision, Decision, HookDecision, HookPhaseEvent,
    HostKind, NormalizedHookPayload, PreToolInput,
};
use serde_json::{json, Value};
use std::fs;
use std::io::{IsTerminal, Read};
use std::path::{Path, PathBuf};

#[path = "hook_event.rs"]
mod hook_event;
pub(crate) use hook_event::*;
#[path = "hook_bronze.rs"]
mod hook_bronze;

/// Dispatch a hook phase and return the process exit code (2 on standard deny, 0 on AGY).
pub(crate) fn run_hook(phase: crate::HookPhase) -> u8 {
    let payload = read_stdin_if_piped()
        .ok()
        .flatten()
        .and_then(|raw| serde_json::from_str::<Value>(&raw).ok());
    match phase {
        crate::HookPhase::Pre {
            cmd,
            tool,
            path,
            repo,
            host,
            require_harness_yaml,
        } => dispatch_pre(
            (cmd, tool, path),
            &repo,
            host,
            require_harness_yaml,
            payload.as_ref(),
        ),
        crate::HookPhase::Post {
            failure_sig,
            ok,
            repo,
            host,
            require_harness_yaml,
        } => dispatch_post(
            failure_sig,
            ok,
            &repo,
            host,
            require_harness_yaml,
            payload.as_ref(),
        ),
        crate::HookPhase::Stop {
            repo,
            max_age_secs,
            host,
            require_harness_yaml,
            validate_struct,
        } => dispatch_stop(
            &repo,
            max_age_secs,
            host,
            require_harness_yaml,
            validate_struct.as_deref(),
            payload.as_ref(),
        ),
    }
}

const AGY_KEYS: &[&str] = &[
    "hookEventName",
    "toolCall",
    "terminationReason",
    "continuationActive",
];

/// Resolve the host family from the explicit flag or a normalized payload.
fn host_kind(host: HookHost, payload: Option<&Value>) -> HostKind {
    if host == HookHost::Antigravity {
        return HostKind::Agy;
    }
    if is_antigravity(host, payload) {
        return HostKind::Agy;
    }
    match host {
        HookHost::Claude => HostKind::Claude,
        HookHost::Codex => HostKind::Codex,
        HookHost::Standard => HostKind::Standard,
        HookHost::Opencode => HostKind::Standard,
        HookHost::Auto | HookHost::Antigravity => payload
            .map(|val| normalize_hook_payload(val).host)
            .unwrap_or_default(),
    }
}

/// Resolve the host from the explicit flag or Antigravity payload fingerprints.
fn is_antigravity(host: HookHost, payload: Option<&Value>) -> bool {
    match host {
        HookHost::Antigravity => true,
        HookHost::Claude | HookHost::Codex | HookHost::Standard | HookHost::Opencode => false,
        HookHost::Auto => payload.is_some_and(|val| {
            normalize_hook_payload(val).host == HostKind::Agy
                || AGY_KEYS.iter().any(|k| val.get(k).is_some())
        }),
    }
}

/// Resolve the project root: explicit `--repo`, payload `cwd`/`workspacePaths`, then walk up
/// parents to the nearest `harness.yaml`, stopping at the git boundary or filesystem root.
fn resolve_repo_root(repo: &Path, payload: Option<&Value>) -> PathBuf {
    let from_payload = payload.and_then(|val| {
        val.get("cwd")
            .and_then(Value::as_str)
            .filter(|s| !s.trim().is_empty())
            .or_else(|| {
                val.get("workspacePaths")
                    .and_then(Value::as_array)
                    .and_then(|paths| paths.first())
                    .and_then(Value::as_str)
                    .filter(|s| !s.trim().is_empty())
            })
            .map(PathBuf::from)
    });
    let base = if repo != Path::new(".") {
        repo.to_path_buf()
    } else {
        from_payload.unwrap_or_else(|| PathBuf::from("."))
    };
    let start = canonical_repo(&base);
    let mut cur = Some(start.as_path());
    while let Some(dir) = cur {
        if dir.join("harness.yaml").exists() {
            return dir.to_path_buf();
        }
        if dir.join(".git").exists() {
            break;
        }
        cur = dir.parent();
    }
    start
}

pub(crate) fn deny_reason(d: &HookDecision) -> String {
    let hint = d.remediation.as_deref().unwrap_or("resolve gate failure");
    format!("[hkit {}] {} | Hint: {}", d.rule_id, d.reason, hint)
}

fn bad_input(err: String) -> HookDecision {
    HookDecision::deny(
        "HG-HOOK-BAD-INPUT",
        err,
        "Provide valid JSON or --cmd/--tool flags.",
    )
}

pub(crate) fn emit_standard(decision: &HookDecision) -> u8 {
    if let Ok(json) = serde_json::to_string(decision) {
        println!("{json}");
    }
    if decision.decision == Decision::Deny {
        eprintln!("{}", deny_reason(decision));
        return 2;
    }
    0
}

/// Fail-open no-op when `--require-harness-yaml` finds no contract in the ancestry.
/// The response contains only keys permitted by the host's output schema.
fn no_harness(
    root: &Path,
    require: bool,
    host: HookHost,
    payload: Option<&Value>,
    rule_id: &str,
    empty: bool,
) -> Option<u8> {
    if !require || root.join("harness.yaml").exists() {
        return None;
    }
    match host_kind(host, payload) {
        HostKind::Agy => {
            let body = if empty {
                json!({})
            } else {
                json!({"decision": "allow"})
            };
            println!("{body}");
        }
        HostKind::Codex | HostKind::Claude => println!("{}", json!({})),
        HostKind::Standard => {
            emit_standard(&HookDecision::allow(
                rule_id,
                "no harness.yaml in repo ancestry",
            ));
        }
    }
    Some(0)
}

pub(crate) fn dispatch_pre(
    flags: (Option<String>, Option<String>, Option<String>),
    repo: &Path,
    host: HookHost,
    require_harness_yaml: bool,
    payload: Option<&Value>,
) -> u8 {
    let receipt_cmd = crate::hook_state::extract_pre_command(flags.0.as_deref(), payload);
    let (cmd, tool, path) = flags;
    let norm = payload.map(normalize_hook_payload);
    let session_id = norm
        .as_ref()
        .and_then(|n| n.session_id.as_deref())
        .unwrap_or("default");
    let agy = is_antigravity(host, payload);
    let root = resolve_repo_root(repo, payload);
    if let Some(code) = no_harness(
        &root,
        require_harness_yaml,
        host,
        payload,
        "HG-PRE-NO-HARNESS",
        false,
    ) {
        return code;
    }
    crate::loop_guard_state::note_pre_command(&root, session_id, receipt_cmd.as_deref());
    let modes = crate::loop_guard_state::shadow_state::modes(&root);
    let (anti_loop_applied, mut shadows) =
        crate::loop_guard_state::shadow_state::anti_loop_gate(&root, session_id, payload, &modes);
    let (decision, eval_shadow) = if let Some(d) = anti_loop_applied {
        (d, None)
    } else if agy && cmd.is_none() && tool.is_none() && path.is_none() {
        let (d, sh) = evaluate_pre(
            PreToolInput {
                host: Some(HostKind::Agy),
                ..agy_pre_input(payload)
            },
            &root,
        );
        if d.decision == Decision::Deny {
            crate::hook_state::record_deny(&root, session_id);
        }
        (d, sh)
    } else {
        match parse_pre_tool_input(cmd, tool.clone(), path.clone(), host, payload) {
            Ok(input) => evaluate_pre(input, &root),
            Err(err) => (bad_input(err), None),
        }
    };
    if let Some(sh) = eval_shadow {
        shadows.push((sh, None));
    }
    let decision = if decision.decision == Decision::Allow {
        if let Some(text) = receipt_cmd.as_deref() {
            if let Some(gated) = crate::hook_state::pre_receipt_gate(&root, text) {
                let rm = hkit_core::features::rule_mode(&modes, &gated.rule_id);
                match rm {
                    hkit_core::features::Mode::Deny => {
                        crate::hook_state::record_deny(&root, session_id);
                        gated
                    }
                    hkit_core::features::Mode::Shadow => {
                        shadows.push((gated, Some("receipt_only".to_string())));
                        decision
                    }
                    hkit_core::features::Mode::Off => decision,
                }
            } else {
                decision
            }
        } else {
            decision
        }
    } else {
        decision
    };
    let tool_name = tool.or_else(|| {
        norm.as_ref()
            .filter(|n| !n.tool_name.is_empty())
            .and_then(|n| {
                n.raw_tool_name
                    .clone()
                    .or_else(|| Some(n.tool_name.clone()))
            })
    });
    let target_path = path
        .or_else(|| norm.as_ref().and_then(|n| n.target_path.clone()))
        .or_else(|| crate::hook_state::extract_touched_path(payload));
    let inputs = HookEventInputs {
        phase: "pre",
        host,
        payload,
        tool_name,
        target_path,
    };
    let inputs_for_shadow = inputs.clone();
    record_hook_event(&root, inputs, &decision, None);
    crate::loop_guard_state::shadow_state::record_shadows(&root, &inputs_for_shadow, &shadows);
    crate::tool_spans::on_pre(&root, norm.as_ref(), payload, &decision);
    if decision.decision == Decision::Allow {
        if let Some(text) = receipt_cmd.as_deref() {
            crate::loop_guard_state::harvest_worker_events(&root, text);
        }
    }
    crate::hook_state::emit_decision(&decision, host_kind(host, payload))
}
pub(crate) fn dispatch_post(
    failure_sig: Option<String>,
    ok: bool,
    repo: &Path,
    host: HookHost,
    require_harness_yaml: bool,
    payload: Option<&Value>,
) -> u8 {
    let root = resolve_repo_root(repo, payload);
    let hk = host_kind(host, payload);
    if let Some(code) = no_harness(
        &root,
        require_harness_yaml,
        host,
        payload,
        "HG-POST-NO-HARNESS",
        true,
    ) {
        return code;
    }
    let modes = match crate::loop_guard_state::shadow_state::ensure_config(
        &root,
        host,
        payload,
        hk,
        "post",
        crate::hook_state::emit_decision,
    ) {
        Ok(m) => m,
        Err(code) => return code,
    };
    let norm = payload.map(normalize_hook_payload);
    // A completed compaction is a boundary event: reset only the session's loop
    // guard shard and return before breaker, hints or post-checks can fire.
    if norm
        .as_ref()
        .is_some_and(|n| n.event == HookPhaseEvent::Compact)
    {
        return crate::intel::capsule::dispatch_compact(
            &root,
            host,
            hk,
            payload,
            norm.as_ref(),
            &modes,
        );
    }
    // PreInvocation fires before every model call: deliver the advisory through
    // agy's injectSteps only, without recording a hook event or running the gate.
    if hk == HostKind::Agy
        && norm
            .as_ref()
            .is_some_and(|n| n.event == HookPhaseEvent::PreInvocation)
    {
        let session = loop_guard_state::session_key(payload);
        let text = norm
            .as_ref()
            .filter(|_| context_economy_on(&modes))
            .and_then(|n| loop_guard_state::context_line(&root, &session, n, ContextSlot::Agent));
        println!("{}", agy_invocation_output(text.as_deref()));
        return 0;
    }
    let (decision, hint, shadows, shadow_hint) = crate::hook_state::run_hook_post_for_session(
        &root,
        &loop_guard_state::session_key(payload),
        failure_sig,
        ok,
        payload,
        hk,
        &modes,
    );
    let tool_name = norm.as_ref().filter(|n| !n.tool_name.is_empty()).map(|n| {
        n.raw_tool_name
            .clone()
            .unwrap_or_else(|| n.tool_name.clone())
    });
    let target_path = norm
        .as_ref()
        .and_then(|n| n.target_path.clone())
        .or_else(|| crate::hook_state::extract_touched_path(payload));
    let hint_value = hint
        .as_ref()
        .filter(|h| h.kind != "loop_guard")
        .map(|h| h.log_value(false))
        .or(shadow_hint);
    let inputs = HookEventInputs {
        phase: "post",
        host,
        payload,
        tool_name,
        target_path,
    };
    let inputs_for_shadow = inputs.clone();
    record_hook_event(&root, inputs, &decision, hint_value);
    crate::loop_guard_state::shadow_state::record_shadows(&root, &inputs_for_shadow, &shadows);
    crate::tool_spans::on_post(&root, norm.as_ref(), payload, hint.as_ref(), &decision, hk);
    if hk == HostKind::Agy {
        println!("{}", json!({}));
        return 0;
    }
    let code = crate::hook_state::emit_decision(&decision, hk);
    if code == 0 && matches!(hk, HostKind::Standard | HostKind::Claude) {
        if let Some(hint) = hint {
            println!(
                "{}",
                json!({"hookSpecificOutput": {"hookEventName": "PostToolUse", "additionalContext": hint.text}})
            );
        }
    }
    code
}
/// `context_economy: deny` is the only mode that lets advisories reach the agent.
fn context_economy_on(modes: &hkit_core::features::FeatureModes) -> bool {
    hkit_core::features::mode(modes, hkit_core::features::Group::ContextEconomy)
        == hkit_core::features::Mode::Deny
}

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
    crate::tool_spans::on_stop(&root);
    if hk == HostKind::Claude {
        if let (Some(rendered), 0) = crate::hook_state::stop_render(&decision, hk) {
            if rendered == json!({}) {
                let session = loop_guard_state::session_key(payload);
                let text = norm
                    .as_ref()
                    .filter(|_| context_economy_on(&modes))
                    .and_then(|n| {
                        loop_guard_state::context_line(&root, &session, n, ContextSlot::Owner)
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

fn agy_stop_decision(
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

/// Evaluate PreToolUse hook after loading optional `harness.yaml` `protected_paths`.
#[cfg(test)]
pub(crate) fn run_hook_pre(
    cmd: Option<String>,
    tool: Option<String>,
    path: Option<String>,
    repo: &Path,
) -> HookDecision {
    let repo_abs = canonical_repo(repo);
    let cmd_for_parse = cmd.clone();
    match parse_pre_tool_input(cmd_for_parse, tool, path, HookHost::Auto, None) {
        Ok(input) => {
            let d = evaluate_pre(input, &repo_abs).0;
            if crate::loop_guard_state::shadow_state::auto_verify_mode(&repo_abs)
                == hkit_core::config::CompletionProofAutoVerify::Receipt
            {
                if let Some(c) = &cmd {
                    let required = crate::scoped_receipts::required_commands(&repo_abs);
                    if required.iter().any(|r| {
                        r.split_whitespace().collect::<Vec<_>>()
                            == c.split_whitespace().collect::<Vec<_>>()
                    }) {
                        crate::scoped_receipts::record_pre_tree_hash(&repo_abs, c);
                    }
                }
            }
            d
        }
        Err(err) => bad_input(err),
    }
}
fn evaluate_pre(mut input: PreToolInput, repo: &Path) -> (HookDecision, Option<HookDecision>) {
    let cfg = match crate::config::load_harness_config(repo) {
        Ok(c) => c,
        Err(err) => {
            // Config unreadable: only built-in protected paths are known here.
            let guard = evaluate_pre_tool_use(&input);
            if guard.decision == Decision::Deny {
                return (guard, None);
            }
            if hkit_core::shell_policy::recovery_allowed(&input.tool_name, input.command.as_deref())
            {
                return (
                    HookDecision::allow(
                        "HG-CONFIG-RECOVERY",
                        "harness.yaml is invalid; only recovery commands are allowed",
                    ),
                    None,
                );
            }
            return (
                HookDecision::deny(
                    "HG-CONFIG-INVALID",
                    err,
                    "Run `hkit doctor --repo .`; if harness.yaml uses keys this hkit does not know, rebuild with `cargo build --release -p hkit-cli`.",
                ),
                None,
            );
        }
    };
    if let Some(harness_cfg) = cfg.as_ref() {
        for p in &harness_cfg.protected_paths {
            if !input.protected_paths.iter().any(|existing| existing == p) {
                input.protected_paths.push(p.clone());
            }
        }
    }
    if let Some(deny) = hook_bronze::deny_push_to_bronze(&input, repo) {
        return (deny, None);
    }
    let modes = cfg.map(|c| c.features).unwrap_or_default();
    evaluate_pre_tool_use_modes(&input, &modes)
}

/// Read stdin only when it is piped (not a terminal), returning `None` for empty input.
fn read_stdin_if_piped() -> Result<Option<String>, String> {
    let mut stdin = std::io::stdin();
    if stdin.is_terminal() {
        return Ok(None);
    }
    let mut buf = String::new();
    stdin
        .read_to_string(&mut buf)
        .map_err(|e| format!("failed to read stdin: {e}"))?;
    Ok((!buf.trim().is_empty()).then_some(buf))
}

/// Parse a PreToolUse payload from flags or the single piped JSON document.
fn parse_pre_tool_input(
    cmd: Option<String>,
    tool: Option<String>,
    path: Option<String>,
    host: HookHost,
    payload: Option<&Value>,
) -> Result<PreToolInput, String> {
    if cmd.is_some() || tool.is_some() || path.is_some() {
        // Flags override the payload field by field; the payload is never dropped,
        // or a Bronze path on stdin would hide behind a benign flag.
        let mut input = match payload {
            Some(value) => agy_pre_input(Some(value)),
            None => PreToolInput {
                tool_name: "Bash".to_string(),
                command: None,
                target_path: None,
                target_paths: Vec::new(),
                protected_paths: Vec::new(),
                host: None,
            },
        };
        if let Some(tool) = tool {
            input.tool_name = tool;
        }
        if cmd.is_some() {
            input.command = cmd;
        }
        if path.is_some() {
            // The flag adds a path; it must not hide patch/edit paths from stdin.
            input.target_path = path;
        }
        input.host = Some(host_kind(host, payload));
        return Ok(input);
    }
    let payload = payload.ok_or_else(|| "empty stdin payload in PreToolUse hook".to_string())?;
    Ok(PreToolInput {
        host: Some(host_kind(host, Some(payload))),
        ..agy_pre_input(Some(payload))
    })
}

/// Extract the Antigravity `toolCall` shape into the shared PreToolUse input; `host` stays
/// `None` so callers must set it after proving the host.
fn agy_pre_input(payload: Option<&Value>) -> PreToolInput {
    let Some(val) = payload else {
        return PreToolInput {
            tool_name: "Bash".to_string(),
            command: None,
            target_path: None,
            target_paths: Vec::new(),
            protected_paths: Vec::new(),
            host: None,
        };
    };
    let norm = normalize_hook_payload(val);
    PreToolInput {
        tool_name: crate::hook_state::extract_tool_name(Some(val))
            .or_else(|| (!norm.tool_name.is_empty()).then_some(norm.tool_name))
            .unwrap_or_else(|| "Bash".to_string()),
        command: norm
            .command
            .or_else(|| crate::hook_state::extract_pre_command(None, Some(val))),
        target_path: norm
            .target_path
            .or_else(|| crate::hook_state::extract_touched_path(Some(val))),
        target_paths: {
            let patch = norm
                .patch_text
                .as_deref()
                .map(hkit_core::hook_payload::extract_patch_paths)
                .unwrap_or_default();
            let mut paths = patch;
            for path in hkit_core::hook_payload::extract_edit_paths(val) {
                if !paths.iter().any(|known| known == &path) {
                    paths.push(path);
                }
            }
            paths
        },
        protected_paths: Vec::new(),
        host: None,
    }
}

/// Antigravity's PreInvocation envelope: inject the advisory into both the
/// model message and the user-visible markdown, or emit an empty object.
pub(crate) fn agy_invocation_output(text: Option<&str>) -> Value {
    match text {
        Some(text) => json!({
            "injectSteps": [{"systemMessage": {
                "systemMessage": text,
                "metadata": {"user_markdown": text}
            }}]
        }),
        None => json!({}),
    }
}

/// Render an Antigravity hook response (`allow`, or `deny`/`continue` with the gate reason).
pub(crate) fn agy_json(decision: &HookDecision, deny: &str) -> Value {
    if decision.decision == Decision::Allow {
        return agy_allow_json(&decision.reason);
    }
    json!({"decision": deny, "reason": deny_reason(decision)})
}
pub(crate) use crate::hook_state::{compute_working_tree_hash, run_hook_stop};

#[cfg(test)]
#[path = "hook_tests.rs"]
mod tests;
