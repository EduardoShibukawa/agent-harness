//! Sans-IO normalization of every host's hook payload into one shape.
//!
//! Claude, Codex, Antigravity (agy) and Standard/OpenCode/Pi hooks arrive with
//! different key spellings and nesting. This module owns the *single* translation
//! into [`NormalizedHookPayload`] so downstream policy/state code never branches
//! on host vocabulary: callers parse JSON into a `serde_json::Value`, hand it to
//! [`normalize_hook_payload`], and equivalent events from any host collapse to
//! the same struct. No filesystem or process I/O happens here.
#![forbid(unsafe_code)]
#![deny(clippy::unwrap_used, clippy::expect_used, clippy::panic)]

use serde::{Deserialize, Serialize};
use serde_json::Value;

/// Host family that produced a hook payload.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum HostKind {
    Claude,
    Codex,
    Agy,
    #[default]
    Standard,
}

impl HostKind {
    /// Agy is the one host whose hooks always exit 0 and emit a distinct
    /// `{"decision":""}` envelope; every other host uses Claude-style JSON.
    pub fn is_claude_like(self) -> bool {
        !matches!(self, HostKind::Agy)
    }

    pub fn as_str(self) -> &'static str {
        match self {
            HostKind::Claude => "claude",
            HostKind::Codex => "codex",
            HostKind::Agy => "agy",
            HostKind::Standard => "standard",
        }
    }
}

/// Lifecycle phase shared by every host. A completed compaction is `Compact`
/// (never `PreCompact`, which is cancellable and must not reset guard state).
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum HookPhaseEvent {
    #[default]
    PreToolUse,
    PostToolUse,
    PostToolUseFailure,
    Stop,
    Compact,
    SessionStart,
    PreInvocation,
}

impl HookPhaseEvent {
    pub fn as_str(self) -> &'static str {
        match self {
            HookPhaseEvent::PreToolUse => "pre_tool_use",
            HookPhaseEvent::PostToolUse => "post_tool_use",
            HookPhaseEvent::PostToolUseFailure => "post_tool_use_failure",
            HookPhaseEvent::Stop => "stop",
            HookPhaseEvent::Compact => "compact",
            HookPhaseEvent::SessionStart => "session_start",
            HookPhaseEvent::PreInvocation => "pre_invocation",
        }
    }
}

/// Tools that legitimately mutate files and therefore refresh JIT/hint state.
/// Canonical core copy; `NotebookEdit` is included (`notebookedit` lowercase).
pub const MUTATING_TOOLS: &[&str] = &[
    "edit",
    "write",
    "patch",
    "apply_patch",
    // Multi-file editors and notebook variants (distinct vocabulary by host).
    "multiedit",
    "write_file",
    "write_to_file",
    "replace_file_content",
    "multi_replace_file_content",
    "notebookedit",
    "notebook_edit",
];

const SHELL_ALIASES: &[&str] = &["exec_command", "run_command", "shell", "bash", "sh", "zsh"];
const QUESTION_ALIASES: &[&str] = &[
    "ask_question",
    "ask_user_question",
    "askuserquestion",
    "question",
];

/// True when `tool_name` mutates files (case-insensitive).
pub fn is_mutating_tool(tool_name: &str) -> bool {
    let lower = tool_name.to_ascii_lowercase();
    MUTATING_TOOLS.iter().any(|known| lower == *known)
}

/// True for every spelling of an interactive question tool.
pub fn is_question_tool(tool_name: &str) -> bool {
    let lower = tool_name.to_ascii_lowercase();
    QUESTION_ALIASES.iter().any(|known| lower == *known)
}

/// Lowercase + canonicalize a raw tool name: shell aliases collapse to `shell`,
/// question aliases to `question`, everything else is simply lowercased.
pub fn canonical_tool_name(raw: &str) -> String {
    let lower = raw.trim().to_ascii_lowercase();
    if SHELL_ALIASES.iter().any(|alias| lower == *alias) {
        "shell".to_string()
    } else if is_question_tool(&lower) {
        "question".to_string()
    } else {
        lower
    }
}

/// One host-agnostic view of any hook payload.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct NormalizedHookPayload {
    pub host: HostKind,
    pub event: HookPhaseEvent,
    pub session_id: Option<String>,
    /// Host transcript path (Claude sends this on every hook event).
    pub transcript_path: Option<String>,
    /// Positive context size reported directly by the OpenCode plugin.
    pub context_tokens: Option<u64>,
    /// Model the host says is running, trimmed, 1..=256 chars.
    pub context_model: Option<String>,
    /// Context window the host reported, in 1000..=10_000_000 tokens.
    pub context_window: Option<u64>,
    pub call_id: Option<String>,
    /// Lowercased, alias-canonical name (`shell`, `question`, `apply_patch`, ...).
    pub tool_name: String,
    /// Exact tool name as delivered by the host (e.g. `Bash`, `NotebookEdit`).
    pub raw_tool_name: Option<String>,
    pub target_path: Option<String>,
    pub command: Option<String>,
    pub search_pattern: Option<String>,
    pub search_path: Option<String>,
    pub offset: Option<u64>,
    pub limit: Option<u64>,
    pub patch_text: Option<String>,
    pub is_error: bool,
    pub failure_sig: Option<String>,
    pub stop_hook_active: bool,
    pub require_dirty: bool,
    pub agy_termination_reason: Option<String>,
    pub agy_continuation_active: bool,
    pub agy_fully_idle: bool,
}

impl NormalizedHookPayload {
    pub fn from_value(value: &Value) -> Self {
        normalize_hook_payload(value)
    }

    /// True when this payload marks a *completed* compaction boundary.
    pub fn is_compaction(&self) -> bool {
        self.event == HookPhaseEvent::Compact
    }
}

// ---- pure field helpers ----------------------------------------------------

fn str_field(value: &Value, key: &str) -> Option<String> {
    value
        .get(key)
        .and_then(Value::as_str)
        .map(str::trim)
        .filter(|s| !s.is_empty())
        .map(|s| s.to_string())
}

fn first_str(value: &Value, keys: &[&str]) -> Option<String> {
    keys.iter().find_map(|key| str_field(value, key))
}

/// Trimmed string field kept only when its length is inside `min..=max`.
fn bounded_str(value: &Value, key: &str, (min, max): (usize, usize)) -> Option<String> {
    value
        .get(key)
        .and_then(Value::as_str)
        .map(str::trim)
        .filter(|s| (min..=max).contains(&s.chars().count()))
        .map(|s| s.to_string())
}

/// Integer field kept only when it is inside `min..=max`.
fn bounded_u64(value: &Value, key: &str, (min, max): (u64, u64)) -> Option<u64> {
    value
        .get(key)
        .and_then(Value::as_u64)
        .filter(|n| (min..=max).contains(n))
}

fn bool_field(value: &Value, key: &str) -> bool {
    value.get(key).and_then(Value::as_bool).unwrap_or(false)
}

fn u64_from(value: &Value, keys: &[&str]) -> Option<u64> {
    keys.iter()
        .find_map(|key| value.get(key).and_then(Value::as_u64))
}

/// The nested argument bag: agy/Pi use `toolCall.args`, Claude/Codex/OpenCode
/// use `tool_input`; a few hosts also send a bare top-level `input`.
fn tool_args(value: &Value) -> Option<&Value> {
    value
        .get("toolCall")
        .and_then(|call| call.get("args"))
        .or_else(|| value.get("tool_input"))
        .or_else(|| value.get("input"))
}

fn event_name(value: &Value) -> Option<String> {
    str_field(value, "hook_event_name").or_else(|| str_field(value, "hookEventName"))
}

/// Explicit host hint wins; otherwise payload vocabulary identifies the host.
fn detect_host(value: &Value) -> HostKind {
    if let Some(hint) = str_field(value, "host") {
        let lower = hint.to_ascii_lowercase();
        if lower.contains("antigravity") || lower == "agy" || lower.contains("gemini") {
            return HostKind::Agy;
        }
        if lower.contains("codex") {
            return HostKind::Codex;
        }
        if lower.contains("claude") {
            return HostKind::Claude;
        }
        if lower.contains("pi") || lower.contains("opencode") || lower.contains("standard") {
            return HostKind::Standard;
        }
    }
    if value.get("conversationId").is_some() {
        return HostKind::Agy;
    }
    if value.get("hook_event_name").is_some() {
        // Codex adds `model` + `turn_id` to the Claude-shaped envelope.
        if value.get("model").is_some() || value.get("turn_id").is_some() {
            return HostKind::Codex;
        }
        return HostKind::Claude;
    }
    HostKind::Standard
}

/// `PreCompact` is cancellable, so it is deliberately excluded here.
fn is_compaction_event(value: &Value) -> bool {
    let name = event_name(value).unwrap_or_default();
    if name == "PreCompact" || name == "pre_compact" {
        return false;
    }
    if bool_field(value, "compaction") || bool_field(value, "session.compacted") {
        return true;
    }
    if name == "PostCompact" {
        return true;
    }
    if name == "SessionStart" {
        return str_field(value, "source")
            .map(|source| source.eq_ignore_ascii_case("compact"))
            .unwrap_or(false);
    }
    let event = str_field(value, "event")
        .unwrap_or_default()
        .to_ascii_lowercase();
    event == "session.compacted" || event == "session_compact"
}

/// Codex has no `PostToolUseFailure` event; its failures live in
/// `tool_response.is_error`. All other hosts send top-level `is_error`.
fn failure_detected(value: &Value) -> bool {
    bool_field(value, "is_error")
        || value
            .get("tool_response")
            .and_then(|response| response.get("is_error"))
            .and_then(Value::as_bool)
            .unwrap_or(false)
}

fn detect_event(value: &Value) -> HookPhaseEvent {
    if is_compaction_event(value) {
        return HookPhaseEvent::Compact;
    }
    let name = event_name(value).unwrap_or_default();
    let event = str_field(value, "event").unwrap_or_default();
    let failure = failure_detected(value);
    match name.as_str() {
        "PreToolUse" | "pre_tool_use" => HookPhaseEvent::PreToolUse,
        "PostToolUse" | "post_tool_use" => {
            if failure {
                HookPhaseEvent::PostToolUseFailure
            } else {
                HookPhaseEvent::PostToolUse
            }
        }
        "PostToolUseFailure" | "post_tool_use_failure" => HookPhaseEvent::PostToolUseFailure,
        "Stop" | "stop" => HookPhaseEvent::Stop,
        "SessionStart" | "session_start" => HookPhaseEvent::SessionStart,
        "PreInvocation" | "pre_invocation" => HookPhaseEvent::PreInvocation,
        _ => match event.as_str() {
            "tool_call" => HookPhaseEvent::PreToolUse,
            "tool_result" => {
                if failure {
                    HookPhaseEvent::PostToolUseFailure
                } else {
                    HookPhaseEvent::PostToolUse
                }
            }
            "agent_before_settle" | "agent_settled" => HookPhaseEvent::Stop,
            "session_start" => HookPhaseEvent::SessionStart,
            _ => {
                if failure {
                    HookPhaseEvent::PostToolUseFailure
                } else {
                    HookPhaseEvent::PreToolUse
                }
            }
        },
    }
}

// ---- apply_patch -----------------------------------------------------------

const PATCH_MARKERS: &[&str] = &[
    "*** Update File: ",
    "*** Add File: ",
    "*** Delete File: ",
    "*** Move to: ",
];

/// True when `text` carries a Codex/OpenCode `apply_patch` header.
pub fn looks_like_patch(text: &str) -> bool {
    PATCH_MARKERS.iter().any(|marker| text.contains(marker))
}

/// Every touched path in an `apply_patch` body, de-duplicated, in order.
pub fn extract_patch_paths(patch_text: &str) -> Vec<String> {
    let mut paths: Vec<String> = Vec::new();
    for line in patch_text.lines() {
        for marker in PATCH_MARKERS {
            if let Some(raw) = line.strip_prefix(marker) {
                let path = raw.trim().trim_start_matches("./");
                if !path.is_empty() && !paths.iter().any(|known| known == path) {
                    paths.push(path.to_string());
                }
                break;
            }
        }
    }
    paths
}

/// Prefer `patch`/`patchText`; accept Codex `input`/`cmd` only when they carry
/// patch markers so a plain command string is never mistaken for a patch.
fn extract_patch_text(value: &Value, args: Option<&Value>) -> Option<String> {
    const KEYS: &[&str] = &["patchText", "patch", "input", "cmd"];
    if let Some(bag) = args {
        for key in KEYS {
            if let Some(text) = str_field(bag, key) {
                if looks_like_patch(&text) {
                    return Some(text);
                }
            }
        }
    }
    for key in KEYS {
        if let Some(text) = str_field(value, key) {
            if looks_like_patch(&text) {
                return Some(text);
            }
        }
    }
    None
}

// ---- field extraction -----------------------------------------------------

fn extract_target_path(value: &Value, args: Option<&Value>, patch: Option<&str>) -> Option<String> {
    let standard = ["file_path", "notebook_path", "path"];
    let agy = ["Path", "TargetFile", "AbsolutePath"];
    if let Some(bag) = args {
        if let Some(path) = first_str(bag, &standard).or_else(|| first_str(bag, &agy)) {
            return Some(path);
        }
    }
    if let Some(path) = first_str(value, &standard).or_else(|| first_str(value, &agy)) {
        return Some(path);
    }
    patch.and_then(|text| extract_patch_paths(text).into_iter().next())
}

fn extract_command(value: &Value, args: Option<&Value>) -> Option<String> {
    let keys = ["command", "cmd", "CommandLine"];
    args.and_then(|bag| first_str(bag, &keys))
        .or_else(|| first_str(value, &keys))
}

fn extract_search(value: &Value, args: Option<&Value>) -> (Option<String>, Option<String>) {
    let pattern_keys = ["Query", "Pattern", "pattern", "query"];
    let path_keys = [
        "SearchPath",
        "SearchDirectory",
        "DirectoryPath",
        "search_path",
    ];
    let pattern = args
        .and_then(|bag| first_str(bag, &pattern_keys))
        .or_else(|| first_str(value, &pattern_keys));
    let path = args
        .and_then(|bag| first_str(bag, &path_keys))
        .or_else(|| first_str(value, &path_keys));
    (pattern, path)
}

fn extract_offset_limit(value: &Value, args: Option<&Value>) -> (Option<u64>, Option<u64>) {
    let start = ["StartLine", "start_line", "offset"];
    let end = ["EndLine", "end_line", "limit"];
    let offset = args
        .and_then(|bag| u64_from(bag, &start))
        .or_else(|| u64_from(value, &start));
    let limit = args
        .and_then(|bag| u64_from(bag, &end))
        .or_else(|| u64_from(value, &end));
    (offset, limit)
}

fn extract_failure_sig(value: &Value) -> Option<String> {
    first_str(value, &["failure_signature", "error"]).or_else(|| {
        value
            .get("tool_response")
            .and_then(|response| first_str(response, &["output", "error"]))
    })
}

/// Translate a parsed host payload into the single canonical shape.
pub fn normalize_hook_payload(value: &Value) -> NormalizedHookPayload {
    let args = tool_args(value);
    let patch_text = extract_patch_text(value, args);
    let raw_tool_name = str_field(value, "tool_name")
        .or_else(|| str_field(value, "toolName"))
        .or_else(|| {
            value
                .get("toolCall")
                .and_then(|call| str_field(call, "name"))
        });
    let tool_name = raw_tool_name
        .as_deref()
        .map(canonical_tool_name)
        .unwrap_or_default();
    let (search_pattern, search_path) = extract_search(value, args);
    let (offset, limit) = extract_offset_limit(value, args);

    NormalizedHookPayload {
        host: detect_host(value),
        event: detect_event(value),
        session_id: first_str(value, &["session_id", "sessionId", "conversationId"]),
        transcript_path: first_str(value, &["transcript_path", "transcriptPath"]),
        context_tokens: value
            .get("context_tokens")
            .and_then(Value::as_u64)
            .filter(|n| *n > 0),
        context_model: bounded_str(value, "context_model", (1, 256)),
        context_window: bounded_u64(value, "context_window", (1000, 10_000_000)),
        call_id: str_field(value, "tool_use_id")
            .or_else(|| value.get("toolCall").and_then(|call| str_field(call, "id")))
            .or_else(|| str_field(value, "callID"))
            .or_else(|| str_field(value, "toolCallId")),
        tool_name,
        raw_tool_name,
        target_path: extract_target_path(value, args, patch_text.as_deref()),
        command: extract_command(value, args),
        search_pattern,
        search_path,
        offset,
        limit,
        patch_text,
        is_error: failure_detected(value),
        failure_sig: extract_failure_sig(value),
        stop_hook_active: bool_field(value, "stop_hook_active"),
        require_dirty: bool_field(value, "require_dirty"),
        agy_termination_reason: str_field(value, "terminationReason"),
        agy_continuation_active: bool_field(value, "continuationActive"),
        agy_fully_idle: bool_field(value, "fullyIdle"),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    macro_rules! fixture {
        ($host:literal, $name:literal) => {
            include_str!(concat!(
                "../../../tests/fixtures/hooks/",
                $host,
                "/",
                $name,
                ".json"
            ))
        };
    }

    fn parse(raw: &str) -> Result<Value, String> {
        serde_json::from_str(raw).map_err(|error| error.to_string())
    }

    fn norm(raw: &str) -> Result<NormalizedHookPayload, String> {
        Ok(normalize_hook_payload(&parse(raw)?))
    }

    #[test]
    fn every_fixture_maps_to_expected_host_and_event() -> Result<(), String> {
        // (fixture, expected host, expected event)
        let cases: &[(&str, &str, &str)] = &[
            (fixture!("claude", "pre_shell"), "claude", "pre_tool_use"),
            (fixture!("claude", "pre_edit"), "claude", "pre_tool_use"),
            (
                fixture!("claude", "post_failure"),
                "claude",
                "post_tool_use_failure",
            ),
            (fixture!("claude", "post_compact"), "claude", "compact"),
            (fixture!("claude", "stop"), "claude", "stop"),
            (fixture!("codex", "pre_shell"), "codex", "pre_tool_use"),
            (fixture!("codex", "pre_edit"), "codex", "pre_tool_use"),
            (
                fixture!("codex", "post_failure"),
                "codex",
                "post_tool_use_failure",
            ),
            (fixture!("codex", "post_compact"), "codex", "compact"),
            (fixture!("codex", "stop"), "codex", "stop"),
            (fixture!("agy", "pre_shell"), "agy", "pre_tool_use"),
            (fixture!("agy", "pre_edit"), "agy", "pre_tool_use"),
            (
                fixture!("agy", "post_failure"),
                "agy",
                "post_tool_use_failure",
            ),
            (fixture!("agy", "post_compact"), "agy", "compact"),
            (fixture!("agy", "stop"), "agy", "stop"),
            (fixture!("pi", "pre_shell"), "standard", "pre_tool_use"),
            (fixture!("pi", "pre_edit"), "standard", "pre_tool_use"),
            (
                fixture!("pi", "post_failure"),
                "standard",
                "post_tool_use_failure",
            ),
            (fixture!("pi", "post_compact"), "standard", "compact"),
            (fixture!("pi", "stop"), "standard", "stop"),
        ];
        for (raw, host, event) in cases {
            let normalized = norm(raw)?;
            assert_eq!(normalized.host.as_str(), *host);
            assert_eq!(normalized.event.as_str(), *event);
            assert_eq!(normalized.is_compaction(), *event == "compact");
        }
        Ok(())
    }

    #[test]
    fn precompact_is_not_a_completed_compaction() -> Result<(), String> {
        let value = parse(r#"{"hook_event_name":"PreCompact","session_id":"s"}"#)?;
        let normalized = normalize_hook_payload(&value);
        assert!(!normalized.is_compaction());
        assert_eq!(normalized.event, HookPhaseEvent::PreToolUse);
        Ok(())
    }

    #[test]
    fn session_and_call_id_aliases() -> Result<(), String> {
        let claude = norm(fixture!("claude", "pre_edit"))?;
        let codex = norm(fixture!("codex", "pre_edit"))?;
        let agy = norm(fixture!("agy", "pre_edit"))?;
        let pi = norm(fixture!("pi", "pre_edit"))?;
        assert_eq!(claude.session_id.as_deref(), Some("ctx_c159fd477f3f"));
        assert_eq!(
            codex.session_id.as_deref(),
            Some("019b0a6e-7c2d-7f10-9f21-2a5c9d4e8b31")
        );
        assert_eq!(agy.session_id.as_deref(), Some("agy-conv-019b0a6e7c2d7f10"));
        assert_eq!(agy.call_id.as_deref(), Some("agy-call-9d4e5f6a"));
        assert_eq!(
            claude.call_id.as_deref(),
            Some("toolu_02Kp4RtY8bQ1sN3vM5xC7dA")
        );
        assert_eq!(pi.call_id.as_deref(), Some("callID-pi-9d4e5f6a"));
        assert_eq!(
            norm(fixture!("pi", "pre_shell"))?.session_id.as_deref(),
            Some("pi-sess-019b0a6e7c2d7f10")
        );
        Ok(())
    }

    #[test]
    fn tool_alias_canonicalization_and_mutating_set() {
        for alias in ["exec_command", "run_command", "shell", "Bash", "sh", "zsh"] {
            assert_eq!(canonical_tool_name(alias), "shell", "alias {alias}");
        }
        for alias in [
            "ask_question",
            "ask_user_question",
            "AskUserQuestion",
            "question",
        ] {
            assert_eq!(canonical_tool_name(alias), "question", "alias {alias}");
            assert!(is_question_tool(alias));
        }
        assert_eq!(canonical_tool_name("NotebookEdit"), "notebookedit");
        assert!(is_mutating_tool("notebookedit"));
        assert!(is_mutating_tool("apply_patch"));
        assert!(!is_mutating_tool("shell"));
    }

    #[test]
    fn commands_paths_and_agy_search_keys() -> Result<(), String> {
        assert_eq!(
            norm(fixture!("claude", "pre_shell"))?.command.as_deref(),
            Some("rg -n 'PostToolUseFailure' crates/hkit-cli/src/hook.rs")
        );
        assert_eq!(
            norm(fixture!("codex", "pre_shell"))?.command.as_deref(),
            Some("rg -n 'apply_patch' crates/hkit-core/src/hooks.rs")
        );
        let agy = norm(fixture!("agy", "pre_shell"))?;
        assert_eq!(
            agy.command.as_deref(),
            Some("rg -n 'PreToolUse' /opt/homebrew/bin/agy")
        );
        assert_eq!(
            agy.search_path.as_deref(),
            Some("/Users/shibuka/orca/agent-harness")
        );
        assert_eq!(agy.offset, Some(1));
        assert_eq!(agy.limit, Some(80));
        assert_eq!(
            norm(fixture!("claude", "pre_edit"))?.target_path.as_deref(),
            Some("/Users/shibuka/orca/agent-harness/crates/hkit-core/src/hooks.rs")
        );
        assert_eq!(
            norm(fixture!("agy", "pre_edit"))?.target_path.as_deref(),
            Some("/Users/shibuka/orca/agent-harness/crates/hkit-core/src/hooks.rs")
        );
        assert_eq!(
            norm(fixture!("pi", "pre_edit"))?.target_path.as_deref(),
            Some("/Users/shibuka/orca/agent-harness/notebooks/probe.ipynb")
        );
        Ok(())
    }

    #[test]
    fn apply_patch_bodies_and_paths() -> Result<(), String> {
        let codex = norm(fixture!("codex", "pre_edit"))?;
        assert!(codex.patch_text.is_some());
        assert_eq!(
            codex.target_path.as_deref(),
            Some("crates/hkit-core/src/hooks.rs")
        );
        let paths = extract_patch_paths(&codex.patch_text.unwrap_or_default());
        assert_eq!(paths, vec!["crates/hkit-core/src/hooks.rs".to_string()]);
        let agy = norm(fixture!("agy", "pre_edit"))?;
        assert_eq!(
            extract_patch_paths(&agy.patch_text.unwrap_or_default()),
            vec!["crates/hkit-core/src/hooks.rs".to_string()]
        );
        assert_eq!(norm(fixture!("claude", "pre_shell"))?.patch_text, None);
        Ok(())
    }

    #[test]
    fn failure_sig_and_stop_fields() -> Result<(), String> {
        let codex = norm(fixture!("codex", "post_failure"))?;
        assert!(codex.is_error);
        assert_eq!(
            codex.failure_sig.as_deref(),
            Some("error[E0425]: cannot find value `normalized` in this scope")
        );
        assert_eq!(codex.tool_name, "shell");
        let agy_failure = norm(fixture!("agy", "post_failure"))?;
        assert!(agy_failure.is_error);
        assert_eq!(agy_failure.failure_sig.as_deref(), Some("E0425 normalized"));
        let agy_stop = norm(fixture!("agy", "stop"))?;
        assert_eq!(
            agy_stop.agy_termination_reason.as_deref(),
            Some("MAX_FORCED_INVOCATIONS")
        );
        assert!(agy_stop.agy_continuation_active);
        assert!(!agy_stop.agy_fully_idle);
        let claude_stop = norm(fixture!("claude", "stop"))?;
        assert!(claude_stop.stop_hook_active);
        assert!(!claude_stop.require_dirty);
        assert!(norm(fixture!("codex", "stop"))?.stop_hook_active);
        Ok(())
    }

    // SPEC-H19:AC-4
    #[test]
    fn context_model_and_window_are_bounded_and_trimmed() {
        let model_256 = "m".repeat(256);
        let model_257 = "m".repeat(257);
        let models: Vec<(Value, Option<String>)> = vec![
            (
                serde_json::json!({"context_model": " cent-ai/model "}),
                Some("cent-ai/model".to_string()),
            ),
            (
                serde_json::json!({"context_model": model_256}),
                Some(model_256.clone()),
            ),
            (serde_json::json!({"context_model": model_257}), None),
            (serde_json::json!({"context_model": ""}), None),
            (serde_json::json!({"context_model": "   "}), None),
            (serde_json::json!({"context_model": 7}), None),
            (serde_json::json!({}), None),
        ];
        for (value, expected) in models {
            let normalized = normalize_hook_payload(&value);
            assert_eq!(normalized.context_model, expected, "{value}");
        }
        let windows: Vec<(Value, Option<u64>)> = vec![
            (serde_json::json!({"context_window": 1000}), Some(1000)),
            (
                serde_json::json!({"context_window": 10_000_000}),
                Some(10_000_000),
            ),
            (serde_json::json!({"context_window": 999}), None),
            (serde_json::json!({"context_window": 10_000_001}), None),
            (serde_json::json!({"context_window": "200000"}), None),
            (serde_json::json!({"context_window": 150000.5}), None),
            (serde_json::json!({"context_window": -1}), None),
            (serde_json::json!({}), None),
        ];
        for (value, expected) in windows {
            let normalized = normalize_hook_payload(&value);
            assert_eq!(normalized.context_window, expected, "{value}");
        }
    }
}
