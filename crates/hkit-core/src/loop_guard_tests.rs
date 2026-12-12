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
