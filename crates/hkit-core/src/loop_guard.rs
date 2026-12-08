//! Stateless, Sans-IO guard against repeated read/search loops.
//!
//! The CLI persists `LoopGuardState` in `.storage/loop_guard.json`; this module
//! owns only the pure decision/record/reset logic so it stays host-agnostic and
//! unit-testable without filesystem access.
#![forbid(unsafe_code)]
#![deny(clippy::unwrap_used, clippy::expect_used, clippy::panic)]

use serde::{Deserialize, Serialize};
use std::collections::{BTreeMap, BTreeSet};

/// Rule id emitted when an identical read/search is attempted a third time or
/// a two-step read cycle is detected.
pub const LOOP_GUARD_RULE_ID: &str = "HG-LOOP-READ-3X";

/// Rule id emitted when an identical write is attempted a third time.
pub const LOOP_WRITE_RULE_ID: &str = "HG-LOOP-WRITE-3X";

/// Rule id emitted when an edit's old text is not found in the file.
pub const EDIT_OLD_MISS_RULE_ID: &str = "HG-EDIT-OLD-MISS";

/// Rule id emitted when an edit changes nothing (old and new text identical).
pub const EDIT_NOOP_RULE_ID: &str = "HG-EDIT-NOOP";

/// File-reading tools tracked for cumulative per-file warnings.
const FILE_READ_TOOLS: &[&str] = &[
    "read",
    "read_file",
    "view",
    "view_file",
    "view_file_outline",
    "view_code_item",
];

/// Directory/pattern search tools that participate in exact-repeat & cycle guards
/// without emitting per-file "consolidate into one range" noise.
const SEARCH_TOOLS: &[&str] = &[
    "list_dir",
    "find_by_name",
    "grep_search",
    "grep",
    "glob",
    "search",
];

/// True when `tool_name` is a directory or pattern search tool.
pub fn is_search_tool(tool_name: &str) -> bool {
    let lower = tool_name.to_ascii_lowercase();
    SEARCH_TOOLS.iter().any(|known| lower == *known)
}

/// True when `tool_name` is a recognized read-only tool.
pub fn is_read_only_tool(tool_name: &str) -> bool {
    let lower = tool_name.to_ascii_lowercase();
    FILE_READ_TOOLS.iter().any(|known| lower == *known)
        || SEARCH_TOOLS.iter().any(|known| lower == *known)
}

/// Return a hint rule id and text for a failed edit, or `None` if the tool
/// is not mutating or the failure does not match a known pattern.
///
/// Matching is case-insensitive on the failure text. Recognized patterns:
/// - `HG-EDIT-OLD-MISS`: old text not found (Claude, Pi, generic)
/// - `HG-EDIT-NOOP`: old and new text identical (opencode, Claude, Pi)
pub fn edit_failure_hint(
    tool_name: &str,
    failure_text: &str,
) -> Option<(&'static str, &'static str)> {
    if !crate::hook_payload::is_mutating_tool(tool_name) {
        return None;
    }
    let lower = failure_text.to_ascii_lowercase();
    if lower.contains("could not find oldstring")
        || lower.contains("oldstring not found")
        || lower.contains("string to replace not found")
        || lower.contains("could not find the exact text")
    {
        return Some((
            EDIT_OLD_MISS_RULE_ID,
            "[hkit] The edit's old text is not in the file. Re-read the exact lines with the Read tool (offset/limit around the target) and copy them verbatim, including indentation; do not retype from memory.",
        ));
    }
    if lower.contains("oldstring and newstring are identical")
        || lower.contains("old_string and new_string are exactly the same")
        || lower.contains("replacement produced identical content")
    {
        return Some((
            EDIT_NOOP_RULE_ID,
            "[hkit] That edit changes nothing (old and new text are identical). The change is probably applied already; re-read the file instead of retrying.",
        ));
    }
    None
}

/// Maximum number of coarse read keys retained for cycle detection.
const MAX_RECENT: usize = 12;

/// Unit separator used as an unambiguous field delimiter in compact keys.
const SEP: char = '\u{1f}';

fn opt_num(value: Option<u64>) -> String {
    value
        .map(|n| n.to_string())
        .unwrap_or_else(|| "-".to_string())
}

/// Canonical key for an exact read signature: `(tool, path, offset, limit, pattern)`.
/// `offset`/`limit` are optional numbers and `pattern` is optional text;
/// absent fields are rendered as `-`.
pub fn signature_key(sig: &ReadSignature) -> String {
    format!(
        "{}{SEP}{}{SEP}{}{SEP}{}{SEP}{}",
        sig.tool,
        sig.path,
        opt_num(sig.offset),
        opt_num(sig.limit),
        sig.pattern.as_deref().unwrap_or("-")
    )
}

/// Coarse key (`tool`, `path`) used for two-step alternating-cycle detection.
/// Offset/limit/pattern are intentionally dropped: alternating ranges of the
/// same file are the loop we want to catch even though each exact signature is
/// unique.
pub fn cycle_key(sig: &ReadSignature) -> String {
    format!("{}{SEP}{}", sig.tool, sig.path)
}

/// Extract the path field (`index 1`) from either a signature or coarse key.
fn key_path(key: &str) -> &str {
    key.split(SEP).nth(1).unwrap_or("")
}

/// A normalized read/search call. The CLI supplies a lowercase tool name and a
/// repo-relative path; the remaining fields describe the read window/query.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct ReadSignature {
    pub tool: String,
    pub path: String,
    pub offset: Option<u64>,
    pub limit: Option<u64>,
    pub pattern: Option<String>,
}

impl ReadSignature {
    pub fn new(
        tool: impl Into<String>,
        path: impl Into<String>,
        offset: Option<u64>,
        limit: Option<u64>,
        pattern: Option<String>,
    ) -> Self {
        let raw_path = path.into();
        let path = if raw_path.is_empty() {
            ".".to_string()
        } else {
            raw_path
        };
        // OpenCode `read.offset` is 1-based (`None` and `Some(1)` both start at
        // line 1), so normalize `Some(1)` to `None` so `head -n N`,
        // `sed -n '1,Np'`, and `read(limit=N)` share one canonical key.
        let offset = offset.filter(|&n| n > 1);
        Self {
            tool: tool.into().to_ascii_lowercase(),
            path,
            offset,
            limit,
            pattern,
        }
    }
}

/// A normalized write call: which tool wrote which path with what content.
/// The CLI computes `content_hash` from raw tool args before calling the core,
/// so this module stays Sans-IO and never sees file contents.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct WriteSignature {
    pub tool: String,
    pub path: String,
    pub content_hash: String,
}

impl WriteSignature {
    pub fn new(tool: impl Into<String>, path: impl Into<String>, hash: impl Into<String>) -> Self {
        Self {
            tool: tool.into(),
            path: path.into(),
            content_hash: hash.into(),
        }
    }
}

/// Canonical key for a write signature: `"tool|path|hash"`.
pub fn write_signature_key(sig: &WriteSignature) -> String {
    format!("{}|{}|{}", sig.tool, sig.path, sig.content_hash)
}

/// Persisted loop-guard store keyed by `session_id` so concurrent or
/// sequential sessions on the same day never poison each other.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct LoopGuardStore {
    #[serde(default)]
    pub sessions: BTreeMap<String, LoopGuardState>,
}

impl LoopGuardStore {
    pub fn session_mut(&mut self, session_id: &str) -> &mut LoopGuardState {
        self.sessions.entry(session_id.to_string()).or_default()
    }
}

/// Persisted loop-guard state. `day` is an UTC `YYYY-MM-DD` string used for
/// rollover; `recent` holds coarse keys; `exact_counts` holds exact signature
/// counts; `file_read_counts` holds cumulative per-path reads for the warnings.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct LoopGuardState {
    #[serde(default)]
    pub day: String,
    #[serde(default)]
    pub recent: Vec<String>,
    #[serde(default)]
    pub exact_counts: BTreeMap<String, u32>,
    #[serde(default)]
    pub file_read_counts: BTreeMap<String, u32>,
    #[serde(default)]
    pub block_counts: BTreeMap<String, u32>,
    /// Identical-write attempts keyed by `write_signature_key`; cleared on a
    /// verifying PASS or when a different write signature arrives for the path.
    #[serde(default)]
    pub write_thrash_counts: BTreeMap<String, u32>,
    /// Consecutive write denials per signature, used for the escape hatch.
    #[serde(default)]
    pub write_block_counts: BTreeMap<String, u32>,
    /// Exact signatures decayed by compaction whose first refresh read should not
    /// emit the "Already ran identical ... reuse existing context" warning.
    #[serde(default)]
    pub post_compact_refresh: BTreeSet<String>,
    /// Highest context-budget threshold already warned about in this session.
    #[serde(default)]
    pub context_warned: u8,
    /// Highest threshold already shown to the owner in this session.
    #[serde(default)]
    pub context_shown: u8,
}

/// Clear day-scoped counters when the UTC day changes. Cumulative per-path
/// reads (`file_read_counts`) survive the rollover, matching non-compaction turns.
pub fn ensure_day(state: &mut LoopGuardState, today: &str) {
    if state.day != today {
        state.exact_counts.clear();
        state.recent.clear();
        state.block_counts.clear();
        state.post_compact_refresh.clear();
        state.day = today.to_string();
    }
}

/// Whether an incoming read/search must be denied.
///
/// Denies on the third identical signature (stored count `>= 2`) or when a
/// file-reading tool oscillates `A, B, A, B` across two distinct files (`A != B`)
/// and the target file already has `>= 2` tracked reads in the current window.
pub fn should_deny(state: &LoopGuardState, sig: &ReadSignature) -> bool {
    let exact = signature_key(sig);
    if state.exact_counts.get(&exact).copied().unwrap_or(0) >= 2 {
        return true;
    }
    if is_search_tool(&sig.tool) || state.file_read_counts.get(&sig.path).copied().unwrap_or(0) < 2
    {
        return false;
    }
    let coarse = cycle_key(sig);
    let len = state.recent.len();
    if len >= 3 {
        let x = &state.recent[len - 3];
        let y = &state.recent[len - 2];
        let z = &state.recent[len - 1];
        if x == z && x != y && y == &coarse && key_path(x) != key_path(y) {
            return true;
        }
    }
    false
}

/// Record a read/search and return any advisory warning texts (already
/// prefixed with `[hkit loop-guard]`). Called only after a post-hook allows the
/// read, so denied reads never inflate counters.
pub fn record_read(state: &mut LoopGuardState, sig: &ReadSignature) -> Vec<String> {
    record_read_with_cycle(state, sig, true)
}

/// Like `record_read`, but lets multi-file shell batches suppress intermediate
/// cycle-buffer pushes so `cat A B` does not poison `A,B,A,B` detection.
pub fn record_read_with_cycle(
    state: &mut LoopGuardState,
    sig: &ReadSignature,
    push_cycle: bool,
) -> Vec<String> {
    let exact = signature_key(sig);
    let exact_count = state.exact_counts.entry(exact.clone()).or_insert(0);
    *exact_count = exact_count.saturating_add(1);
    let exact_count = *exact_count;
    let suppressed_refresh = state.post_compact_refresh.remove(&exact);

    let track_file_count = !sig.path.is_empty() && sig.path != "." && !is_search_tool(&sig.tool);
    let file_count = if track_file_count {
        let entry = state.file_read_counts.entry(sig.path.clone()).or_insert(0);
        *entry = entry.saturating_add(1);
        *entry
    } else {
        0
    };

    if push_cycle && !is_search_tool(&sig.tool) {
        let coarse = cycle_key(sig);
        state.recent.push(coarse);
        if state.recent.len() > MAX_RECENT {
            let drain = state.recent.len() - MAX_RECENT;
            state.recent.drain(..drain);
        }
    }

    let mut warnings = Vec::new();
    if exact_count == 2 && !suppressed_refresh {
        warnings.push(format!(
            "[hkit loop-guard] Already ran identical {} on '{}' without an intervening edit; reuse existing context or switch to editing.",
            sig.tool, sig.path
        ));
    }
    if track_file_count && file_count >= 3 && file_count.is_multiple_of(3) {
        warnings.push(format!(
            "[hkit loop-guard] '{}' read {}x this session; consolidate into one range or edit next.",
            sig.path, file_count
        ));
    }
    warnings
}

/// Record a `PreToolUse` loop denial. After 2 blocks on the same path without
/// an edit, relieve the signature to `1` so the agent gets one escape hatch
/// instead of burning reasoning tokens on endless consecutive denials.
pub fn record_deny(state: &mut LoopGuardState, sig: &ReadSignature) {
    let blocks = state.block_counts.entry(sig.path.clone()).or_insert(0);
    *blocks = blocks.saturating_add(1);
    if *blocks >= 2 {
        *blocks = 0;
        state.exact_counts.insert(signature_key(sig), 1);
        state.recent.retain(|key| key_path(key) != sig.path);
    }
}

/// Extract the path field (`index 1`) from a write signature key.
fn write_key_path(key: &str) -> &str {
    key.split('|').nth(1).unwrap_or("")
}

/// Whether an incoming write must be denied: the third identical attempt for
/// this `(tool, path, content_hash)` signature since the last verify/edit.
pub fn should_deny_write(state: &LoopGuardState, sig: &WriteSignature) -> bool {
    state
        .write_thrash_counts
        .get(&write_signature_key(sig))
        .copied()
        .unwrap_or(0)
        >= 3
}

/// Count a write attempt, including one that is denied. A new signature on
/// the same path clears older hashes/block counts for that path first.
pub fn record_write(state: &mut LoopGuardState, sig: &WriteSignature) {
    let key = write_signature_key(sig);
    if !state.write_thrash_counts.contains_key(&key) {
        state
            .write_thrash_counts
            .retain(|k, _| write_key_path(k) != sig.path);
        state
            .write_block_counts
            .retain(|k, _| write_key_path(k) != sig.path);
    }
    let count = state.write_thrash_counts.entry(key).or_insert(0);
    *count = count.saturating_add(1);
}

/// Record a write denial. After 2 blocks on the same signature, grant one
/// escape: drop stale signatures for the path and reset this one to `1`.
pub fn record_write_deny(state: &mut LoopGuardState, sig: &WriteSignature) {
    let key = write_signature_key(sig);
    let blocks = state.write_block_counts.entry(key.clone()).or_insert(0);
    *blocks = blocks.saturating_add(1);
    if *blocks >= 2 {
        *blocks = 0;
        state
            .write_thrash_counts
            .retain(|k, _| write_key_path(k) != sig.path);
        state.write_thrash_counts.insert(key, 1);
    }
}

/// Clear exact/cycle read state for a single path after a mutating edit.
pub fn reset_path(state: &mut LoopGuardState, path: &str) {
    state.exact_counts.retain(|key, _| key_path(key) != path);
    state.recent.retain(|key| key_path(key) != path);
    state
        .post_compact_refresh
        .retain(|key| key_path(key) != path);
    state.block_counts.remove(path);
}

/// Decay exact loop state on context compaction: grant one quiet refresh read
/// per signature (`>= 2 -> 1`) and reset per-compaction-window file read counts
/// so legitimate post-compaction re-reads do not spam `read Nx` warnings.
pub fn reset_session(state: &mut LoopGuardState) {
    for (key, count) in state.exact_counts.iter_mut() {
        if *count >= 2 {
            *count = 1;
            state.post_compact_refresh.insert(key.clone());
        }
    }
    state.recent.clear();
    state.block_counts.clear();
    state.file_read_counts.clear();
    state.context_warned = 0;
    state.context_shown = 0;
}

#[cfg(test)]
mod tests {
    use super::*;

    fn sig(path: &str, offset: Option<u64>) -> ReadSignature {
        ReadSignature::new("read", path, offset, Some(20), None)
    }

    #[test]
    fn second_identical_read_warns() {
        let mut state = LoopGuardState::default();
        let s = sig("src/a.rs", None);
        assert!(record_read(&mut state, &s).is_empty());
        let warnings = record_read(&mut state, &s);
        assert_eq!(warnings.len(), 1);
        assert_eq!(
            warnings[0],
            "[hkit loop-guard] Already ran identical read on 'src/a.rs' without an intervening edit; reuse existing context or switch to editing."
        );
        assert_eq!(state.exact_counts[&signature_key(&s)], 2);
    }

    #[test]
    fn third_identical_read_is_denied() {
        let mut state = LoopGuardState::default();
        let s = sig("src/a.rs", None);
        record_read(&mut state, &s);
        record_read(&mut state, &s);
        assert!(should_deny(&state, &s));
        assert_eq!(LOOP_GUARD_RULE_ID, "HG-LOOP-READ-3X");
    }

    #[test]
    fn edit_reset_clears_exact_and_cycle_for_path_only() {
        let mut state = LoopGuardState::default();
        let a = sig("src/a.rs", None);
        let b = sig("src/b.rs", None);
        record_read(&mut state, &a);
        record_read(&mut state, &a);
        record_read(&mut state, &b);
        reset_path(&mut state, "src/a.rs");
        assert!(!should_deny(&state, &a));
        assert_eq!(state.exact_counts.get(&signature_key(&a)), None);
        assert!(state.exact_counts.contains_key(&signature_key(&b)));
        assert_eq!(state.file_read_counts["src/a.rs"], 2);
        assert!(!state.recent.iter().any(|k| key_path(k) == "src/a.rs"));
    }

    #[test]
    fn compaction_reset_clears_session_and_suppresses_first_refresh_warning() {
        let mut state = LoopGuardState::default();
        let s = sig("src/a.rs", None);
        record_read(&mut state, &s);
        record_read(&mut state, &s);
        assert!(should_deny(&state, &s));
        state.context_shown = 1;
        reset_session(&mut state);
        assert!(!should_deny(&state, &s));
        assert_eq!(state.exact_counts[&signature_key(&s)], 1);
        assert_eq!(state.context_shown, 0);
        assert!(state.recent.is_empty());
        assert!(state.file_read_counts.is_empty());
        // First post-compaction refresh is allowed without 2x warning spam; the next denies again.
        let warns = record_read(&mut state, &s);
        assert!(warns.is_empty());
        assert!(should_deny(&state, &s));
    }

    #[test]
    fn two_step_cycle_denies_incoming_alternation() {
        let mut state = LoopGuardState::default();
        // Recent coarse keys A,B,A,B (last three = B,A,B); incoming A completes
        // A,B,A,B,A. Each exact signature is unique so only the cycle rule fires.
        let a1 = ReadSignature::new("read", "src/a.rs", Some(0), Some(20), None);
        let b1 = ReadSignature::new("read", "src/b.rs", Some(0), Some(20), None);
        let a2 = ReadSignature::new("read", "src/a.rs", Some(20), Some(20), None);
        let b2 = ReadSignature::new("read", "src/b.rs", Some(20), Some(20), None);
        record_read(&mut state, &a1);
        record_read(&mut state, &b1);
        record_read(&mut state, &a2);
        record_read(&mut state, &b2);
        assert_eq!(state.recent.len(), 4);
        let incoming = ReadSignature::new("read", "src/a.rs", Some(40), Some(20), None);
        // The coarse cycle rule must match: last three B,A,B with incoming A.
        assert!(should_deny(&state, &incoming));
    }

    #[test]
    fn identical_coarse_keys_do_not_trigger_cycle() {
        let mut state = LoopGuardState::default();
        // All reads touch the same path with distinct exact signatures: a 3-chain
        // of identical coarse keys must NOT trigger the x!=y cycle rule.
        let a = sig("src/a.rs", Some(0));
        let b = ReadSignature::new("read", "src/a.rs", Some(20), Some(20), None);
        let c = ReadSignature::new("read", "src/a.rs", Some(40), Some(20), None);
        record_read(&mut state, &a);
        record_read(&mut state, &b);
        record_read(&mut state, &c);
        assert!(!should_deny(&state, &sig("src/a.rs", Some(60))));
    }

    #[test]
    fn day_rollover_clears_day_state() {
        let mut state = LoopGuardState::default();
        let s = sig("src/a.rs", None);
        record_read(&mut state, &s);
        record_read(&mut state, &s);
        ensure_day(&mut state, "2026-01-01");
        assert!(state.exact_counts.is_empty());
        assert!(state.recent.is_empty());
        assert_eq!(state.day, "2026-01-01");
        assert_eq!(state.file_read_counts["src/a.rs"], 2);
    }

    #[test]
    fn cumulative_multiple_of_three_warns() {
        let mut state = LoopGuardState::default();
        let a = sig("src/a.rs", Some(0));
        let b = ReadSignature::new("read", "src/a.rs", Some(20), Some(20), None);
        let c = ReadSignature::new("read", "src/a.rs", Some(40), Some(20), None);
        assert!(record_read(&mut state, &a).is_empty());
        assert!(record_read(&mut state, &b).is_empty());
        let warnings = record_read(&mut state, &c);
        assert!(warnings.iter().any(|w| w == "[hkit loop-guard] 'src/a.rs' read 3x this session; consolidate into one range or edit next."));
    }

    #[test]
    fn store_isolates_sessions_by_id() {
        let mut store = LoopGuardStore::default();
        let s = sig("src/a.rs", None);
        record_read(store.session_mut("ses_1"), &s);
        record_read(store.session_mut("ses_1"), &s);
        assert!(should_deny(store.session_mut("ses_1"), &s));
        assert!(!should_deny(store.session_mut("ses_2"), &s));
    }

    #[test]
    fn block_relief_prevents_infinite_denial_spiral() {
        let mut state = LoopGuardState::default();
        let a = sig("src/a.rs", None);
        record_read(&mut state, &a);
        record_read(&mut state, &a);
        assert!(should_deny(&state, &a));
        record_deny(&mut state, &a);
        assert!(should_deny(&state, &a));
        record_deny(&mut state, &a);
        assert!(!should_deny(&state, &a));
        // After 1 allowed escape read, the lock re-engages.
        record_read(&mut state, &a);
        assert!(should_deny(&state, &a));
    }

    #[test]
    fn root_search_normalizes_empty_path_and_skips_cumulative_file_warning() {
        let mut state = LoopGuardState::default();
        for p in ["alpha", "beta", "gamma", "delta"] {
            let s = ReadSignature::new("grep", "", None, None, Some(p.to_string()));
            assert_eq!(s.path, ".");
            assert!(record_read(&mut state, &s).is_empty());
        }
        assert!(state.file_read_counts.is_empty());
        // Repeating the identical search pattern still warns on 2x and denies on 3x.
        let dup = ReadSignature::new("grep", "", None, None, Some("alpha".to_string()));
        let warns = record_read(&mut state, &dup);
        assert_eq!(warns.len(), 1);
        assert!(warns[0].contains("Already ran identical grep on '.'"));
        assert!(should_deny(&state, &dup));
    }

    #[test]
    fn grep_and_ranged_read_alternation_on_same_file_does_not_false_deny() {
        let mut state = LoopGuardState::default();
        let g1 = ReadSignature::new(
            "grep",
            "tests/ui/test_ui_js.py",
            None,
            None,
            Some("invoices".into()),
        );
        let r1 = ReadSignature::new("read", "tests/ui/test_ui_js.py", Some(990), Some(340), None);
        let g2 = ReadSignature::new(
            "grep",
            "tests/ui/test_ui_js.py",
            None,
            None,
            Some("search".into()),
        );
        record_read(&mut state, &g1);
        record_read(&mut state, &r1);
        record_read(&mut state, &g2);
        let r2 = ReadSignature::new("read", "tests/ui/test_ui_js.py", Some(1), Some(120), None);
        assert!(!should_deny(&state, &r2));
    }

    // SPEC-H49:AC-1
    #[test]
    fn spec_h49_ac1_edit_failure_hint() {
        // Six phrases map to their rules
        let old_miss_phrases = [
            "Could not find oldString in src/a.py",
            "oldString not found in the file",
            "string to replace not found",
            "could not find the exact text",
            "OldString Not Found",
            "COULD NOT FIND OLDSTRING",
        ];
        for phrase in old_miss_phrases {
            let result = edit_failure_hint("edit", phrase);
            assert_eq!(
                result.map(|(id, _)| id),
                Some(EDIT_OLD_MISS_RULE_ID),
                "phrase: {phrase}"
            );
            assert!(result.is_some(), "expected hint for phrase: {phrase}");
            if let Some((_, text)) = result {
                assert!(text.contains("Re-read the exact lines"));
            }
        }
        let noop_phrases = [
            "oldString and newString are identical",
            "old_string and new_string are exactly the same",
            "replacement produced identical content",
            "OldString And NewString Are Identical",
            "OLD_STRING AND NEW_STRING ARE EXACTLY THE SAME",
            "REPLACEMENT PRODUCED IDENTICAL CONTENT",
        ];
        for phrase in noop_phrases {
            let result = edit_failure_hint("edit", phrase);
            assert_eq!(
                result.map(|(id, _)| id),
                Some(EDIT_NOOP_RULE_ID),
                "phrase: {phrase}"
            );
            assert!(result.is_some(), "expected hint for phrase: {phrase}");
            if let Some((_, text)) = result {
                assert!(text.contains("changes nothing"));
            }
        }
        // Read/Bash give None
        assert_eq!(edit_failure_hint("Read", "could not find oldstring"), None);
        assert_eq!(edit_failure_hint("Bash", "could not find oldstring"), None);
        assert_eq!(edit_failure_hint("read", "oldstring not found"), None);
        // Unrelated error gives None
        assert_eq!(edit_failure_hint("edit", "permission denied"), None);
        assert_eq!(edit_failure_hint("edit", "timeout"), None);
    }
}
