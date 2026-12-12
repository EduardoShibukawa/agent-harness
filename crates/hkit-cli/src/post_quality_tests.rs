//! Unit tests for post_quality.rs
use super::*;
use hkit_core::SlopBudget;
use std::fs;
use std::path::PathBuf;

fn temp_dir(tag: &str) -> PathBuf {
    let dir = std::env::temp_dir().join(format!("hkit-pq-{tag}-{}", std::process::id()));
    let _ = fs::remove_dir_all(&dir);
    let _ = fs::create_dir_all(&dir);
    dir
}

#[test]
fn quality_findings_empty_for_clean_code() {
    let src = "def small():\n    return 1\n";
    let budget = SlopBudget::default();
    let findings = quality_findings("test.py", src, &budget);
    assert!(
        findings.is_empty(),
        "clean code should have no findings: {:?}",
        findings
    );
}

#[test]
fn quality_findings_function_lines() {
    let mut src = String::from("def giant():\n");
    for i in 0..50 {
        src.push_str(&format!("    x = {i}\n"));
    }
    let budget = SlopBudget::default();
    let findings = quality_findings("test.py", &src, &budget);
    assert_eq!(findings.len(), 1);
    assert_eq!(findings[0].0, "HG-RATCHET-FUNCTION-LINES");
    assert!(findings[0].1.contains("function 50 lines (target <= 45)"));
}

#[test]
fn quality_findings_nesting() {
    // Python: 5 levels of indentation = 5 nesting
    let src = "def nested():\n    if True:\n        if True:\n            if True:\n                if True:\n                    pass\n";
    let budget = SlopBudget::default();
    let findings = quality_findings("test.py", src, &budget);
    assert_eq!(findings.len(), 1);
    assert_eq!(findings[0].0, "HG-RATCHET-NESTING");
    assert!(findings[0].1.contains("nesting depth 5 (target <= 4)"));
}

#[test]
fn quality_findings_suppressions() {
    let src = "def f():\n    pass  # noqa\n    pass  # type: ignore\n    pass  # noqa\n";
    let mut budget = SlopBudget::default();
    budget.max_suppressions = 1;
    let findings = quality_findings("test.py", src, &budget);
    assert_eq!(findings.len(), 1);
    assert_eq!(findings[0].0, "HG-RATCHET-SUPPRESSIONS");
    assert!(findings[0].1.contains("3 suppressions (budget <= 1)"));
}

#[test]
fn quality_findings_duplicate_block() {
    let mut src = String::new();
    // Two identical 5-line blocks (after normalization)
    for _ in 0..2 {
        src.push_str("def block():\n");
        src.push_str("    a = 1\n");
        src.push_str("    b = 2\n");
        src.push_str("    c = 3\n");
        src.push_str("    return a + b + c\n");
    }
    let budget = SlopBudget::default();
    let findings = quality_findings("test.py", &src, &budget);
    assert_eq!(findings.len(), 1);
    assert_eq!(findings[0].0, "HG-RATCHET-DUPLICATE-BLOCKS");
    assert_eq!(findings[0].1, "duplicated 5+ line block");
}

#[test]
fn quality_findings_multiple() {
    let mut src = String::from("def giant():\n");
    for i in 0..50 {
        src.push_str(&format!("    x = {i}\n"));
    }
    src.push_str("\n# noqa\n");
    let mut budget = SlopBudget::default();
    budget.max_suppressions = 0;
    let findings = quality_findings("test.py", &src, &budget);
    assert_eq!(findings.len(), 2);
    // First finding is function lines (primary)
    assert_eq!(findings[0].0, "HG-RATCHET-FUNCTION-LINES");
    // Second is suppressions
    assert_eq!(findings[1].0, "HG-RATCHET-SUPPRESSIONS");
}

#[test]
fn maybe_run_post_checks_no_config() {
    let dir = temp_dir("no-config");
    let repo = &dir;
    // No harness.yaml
    let payload = serde_json::json!({
        "hook_event_name": "PostToolUse",
        "tool_name": "Write",
        "tool_input": {"file_path": "src/test.py"}
    });
    let result = maybe_run_post_checks(repo, Some(&payload));
    assert!(result.is_none());
}

#[test]
fn maybe_check_file_budget_under_limit() {
    let dir = temp_dir("under-limit");
    let repo = &dir;
    fs::write(repo.join("harness.yaml"), "version: 1\nproject_name: t\n").unwrap();
    fs::create_dir_all(repo.join("src")).unwrap();
    fs::write(repo.join("src/small.py"), "def f():\n    pass\n").unwrap();

    let payload = serde_json::json!({
        "hook_event_name": "PostToolUse",
        "tool_name": "Write",
        "tool_input": {"file_path": "src/small.py", "content": "x"}
    });
    let result = maybe_check_file_budget(repo, Some(&payload));
    assert!(result.is_none());
}

#[test]
fn maybe_check_file_budget_over_limit() {
    let dir = temp_dir("over-limit");
    let repo = &dir;
    fs::write(repo.join("harness.yaml"), "version: 1\nproject_name: t\n").unwrap();
    fs::create_dir_all(repo.join("src")).unwrap();
    let mut body = String::from("def f():\n    pass\n");
    for i in 0..749 {
        body.push_str(&format!("# filler {i}\n"));
    }
    fs::write(repo.join("src/big.py"), body).unwrap();

    let payload = serde_json::json!({
        "hook_event_name": "PostToolUse",
        "tool_name": "Write",
        "tool_input": {"file_path": "src/big.py", "content": "x"}
    });
    let result = maybe_check_file_budget(repo, Some(&payload));
    assert!(result.is_some());
    let (path, msg) = result.unwrap();
    assert_eq!(path, "src/big.py");
    assert!(msg.contains("HG-RATCHET-FILE-LINES"));
    assert!(msg.contains("751 lines"));
}

#[test]
fn debounce_file_hash_works() {
    let dir = temp_dir("debounce");
    let cache = dir.join("cache.json");
    let bytes = b"test content";
    // First call - should return true (not debounced)
    assert!(debounce_file_hash(&cache, "test.txt", bytes));
    // Second call with same content - should return false (debounced)
    assert!(!debounce_file_hash(&cache, "test.txt", bytes));
    // Different content - should return true
    assert!(debounce_file_hash(&cache, "test.txt", b"different"));
}

// SPEC-H38:AC-3 — code_quality `off` writes no post-check cache and no text.
#[test]
fn dispatch_quality_hints_off_mode() {
    let dir = temp_dir("off-mode");
    let repo = &dir;
    fs::write(
        repo.join("harness.yaml"),
        "version: 1\nproject_name: t\nfeatures:\n  code_quality: off\n",
    )
    .unwrap();
    fs::create_dir_all(repo.join("src")).unwrap();
    fs::write(repo.join("src/big.py"), "def f():\n    pass\n".repeat(400)).unwrap();

    let payload = serde_json::json!({
        "hook_event_name": "PostToolUse",
        "tool_name": "Write",
        "tool_input": {"file_path": "src/big.py", "content": "x"}
    });
    let mut shadows = Vec::new();
    let result = dispatch_quality_hints(repo, Some(&payload), Mode::Off, &mut shadows);
    assert!(result.is_none());
    assert!(shadows.is_empty());
}

#[test]
fn dispatch_quality_hints_deny_file_budget_only() {
    let dir = temp_dir("deny-fb");
    let repo = &dir;
    fs::write(
        repo.join("harness.yaml"),
        "version: 1\nproject_name: t\nfeatures:\n  code_quality: deny\n",
    )
    .unwrap();
    fs::create_dir_all(repo.join("src")).unwrap();
    let mut body = String::from("def f():\n    pass\n");
    for i in 0..749 {
        body.push_str(&format!("# filler {i}\n"));
    }
    fs::write(repo.join("src/big.py"), body).unwrap();

    let payload = serde_json::json!({
        "hook_event_name": "PostToolUse",
        "tool_name": "Write",
        "tool_input": {"file_path": "src/big.py", "content": "x"}
    });
    let mut shadows = Vec::new();
    let result = dispatch_quality_hints(repo, Some(&payload), Mode::Deny, &mut shadows);
    assert!(result.is_some());
    let hint = result.unwrap();
    assert_eq!(hint.id, "HG-RATCHET-FILE-LINES");
    assert_eq!(hint.kind, "file_budget");
    assert!(shadows.is_empty());
}

// SPEC-H38:AC-3 — code_quality `shadow` logs the counterfactual and emits no text.
#[test]
fn dispatch_quality_hints_shadow_file_budget_only() {
    let dir = temp_dir("shadow-fb");
    let repo = &dir;
    fs::write(
        repo.join("harness.yaml"),
        "version: 1\nproject_name: t\nfeatures:\n  code_quality: shadow\n",
    )
    .unwrap();
    fs::create_dir_all(repo.join("src")).unwrap();
    let mut body = String::from("def f():\n    pass\n");
    for i in 0..749 {
        body.push_str(&format!("# filler {i}\n"));
    }
    fs::write(repo.join("src/big.py"), body).unwrap();

    let payload = serde_json::json!({
        "hook_event_name": "PostToolUse",
        "tool_name": "Write",
        "tool_input": {"file_path": "src/big.py", "content": "x"}
    });
    let mut shadows = Vec::new();
    let result = dispatch_quality_hints(repo, Some(&payload), Mode::Shadow, &mut shadows);
    assert!(result.is_none());
    assert_eq!(shadows.len(), 1);
    assert_eq!(shadows[0].0.rule_id, "HG-RATCHET-FILE-LINES");
    assert!(shadows[0].1.is_none()); // shadow_basis = None
}

#[test]
// SPEC-H52:AC-3
fn dispatch_quality_hints_flat_root_function_lines() {
    let dir = temp_dir("flat-root-fn-lines");
    let repo = &dir;
    fs::write(
        repo.join("harness.yaml"),
        "version: 1\nproject_name: t\nfeatures:\n  code_quality: deny\n",
    )
    .unwrap();
    // Flat repo: etl.py at root, no builtin dirs
    let mut body = String::from("def giant():");
    for i in 0..50 {
        body.push_str(&format!("\n    x = {i}"));
    }
    body.push_str("\n    return x\n");
    fs::write(repo.join("etl.py"), body).unwrap();

    let payload = serde_json::json!({
        "hook_event_name": "PostToolUse",
        "tool_name": "Write",
        "tool_input": {"file_path": "etl.py", "content": "x"}
    });
    let mut shadows = Vec::new();
    let result = dispatch_quality_hints(repo, Some(&payload), Mode::Deny, &mut shadows);
    assert!(
        result.is_some(),
        "flat root etl.py with 50-line function should trigger HG-RATCHET-FUNCTION-LINES"
    );
    let hint = result.unwrap();
    assert_eq!(hint.id, "HG-RATCHET-FUNCTION-LINES");
    assert_eq!(hint.kind, "code_quality");
    assert!(shadows.is_empty());
}

// ===== SPEC-H56:AC-1 — count_suppressions test cases =====

#[test]
// SPEC-H56:AC-1 - test-only run with #[cfg(test)] first gives 0
fn count_suppressions_test_cfg_first() {
    let src = "#[cfg(test)]\n#[allow(clippy::unwrap_used)]\n#[path = \"x_tests.rs\"]\nmod tests;\n";
    assert_eq!(count_suppressions(src), 0);
}

#[test]
// SPEC-H56:AC-1 - test-only run with #[cfg(test)] not first gives 0
fn count_suppressions_test_cfg_not_first() {
    let src = "#[allow(clippy::unwrap_used)]\n#[cfg(test)]\nmod tests;\n";
    assert_eq!(count_suppressions(src), 0);
}

#[test]
// SPEC-H56:AC-1 - standalone allow gives 1
fn count_suppressions_standalone_allow() {
    let src = "#[allow(dead_code)]\nfn f() {}\n";
    assert_eq!(count_suppressions(src), 1);
}

#[test]
// SPEC-H56:AC-1 - allow at EOF flush gives 1
fn count_suppressions_allow_eof() {
    let src = "#[allow(dead_code)]";
    assert_eq!(count_suppressions(src), 1);
}

#[test]
// SPEC-H56:AC-1 - # noqa gives 1
fn count_suppressions_noqa() {
    let src = "x = 1  # noqa\n";
    assert_eq!(count_suppressions(src), 1);
}

#[test]
// SPEC-H56:AC-1 - allow with comment pretending to be cfg(test) gives 1
fn count_suppressions_allow_fake_cfg_comment() {
    let src = "#[allow(dead_code)] // #[cfg(test)]\nfn f() {}\n";
    assert_eq!(count_suppressions(src), 1);
}

#[test]
// SPEC-H56:AC-1 - cfg(not(test)) does not make run test-only, allow counts
fn count_suppressions_cfg_not_test() {
    let src = "#[cfg(not(test))]\n#[allow(dead_code)]\nfn f() {}\n";
    assert_eq!(count_suppressions(src), 1);
}

#[test]
// SPEC-H56:AC-1 - test mod followed by prod allow gives 1
fn count_suppressions_test_then_prod_allow() {
    let src = "#[cfg(test)]\nmod tests;\n#[allow(dead_code)]\nfn prod() {}\n";
    assert_eq!(count_suppressions(src), 1);
}

#[test]
// SPEC-H56:AC-1 - test-only run at EOF without newline gives 0
fn count_suppressions_test_eof_no_newline() {
    let src = "#[cfg(test)]\n#[allow(clippy::unwrap_used)]";
    assert_eq!(count_suppressions(src), 0);
}

// ===== SPEC-H56:AC-2 — quality_regressions test cases =====

fn rust_fn(lines: usize) -> String {
    let mut s = String::from("fn f() {\n");
    for i in 0..lines {
        s.push_str(&format!("    let x{} = {};\n", i, i));
    }
    s.push_str("}\n");
    s
}

fn rust_nested(depth: usize) -> String {
    let mut s = String::from("fn f() {\n");
    for _ in 0..depth {
        s.push_str("    {\n");
    }
    for _ in 0..depth {
        s.push_str("    }\n");
    }
    s.push_str("}\n");
    s
}

#[test]
// SPEC-H56:AC-2 - base 60 lines, nesting 6: same maxima gives none
fn quality_regressions_base_60_nest_6_same() {
    let base = rust_fn(58); // ~60 lines including braces
    let base = base + &rust_nested(6);
    let cur = base.clone(); // same maxima
    let budget = SlopBudget::default();
    let findings = quality_regressions("test.rs", &cur, Some(&base), &budget);
    assert!(
        findings.is_empty(),
        "same maxima should give no findings: {:?}",
        findings
    );
}

#[test]
// SPEC-H56:AC-2 - base 60 lines: grown to 61 lines gives FUNCTION-LINES
fn quality_regressions_base_60_grown_to_61() {
    let base = rust_fn(58);
    let cur = rust_fn(59); // 61 lines total
    let budget = SlopBudget::default();
    let findings = quality_regressions("test.rs", &cur, Some(&base), &budget);
    assert_eq!(findings.len(), 1);
    assert_eq!(findings[0].0, "HG-RATCHET-FUNCTION-LINES");
}

#[test]
// SPEC-H56:AC-2 - base nesting 6: deepened to 7 gives NESTING
fn quality_regressions_base_nest_6_to_7() {
    let base = rust_nested(6);
    let cur = rust_nested(7);
    let budget = SlopBudget::default();
    let findings = quality_regressions("test.rs", &cur, Some(&base), &budget);
    assert_eq!(findings.len(), 1);
    assert_eq!(findings[0].0, "HG-RATCHET-NESTING");
}

#[test]
// SPEC-H56:AC-2 - None base equals quality_findings
fn quality_regressions_none_eq_quality_findings() {
    let src = rust_fn(50); // 52 lines > 45
    let budget = SlopBudget::default();
    let reg = quality_regressions("test.rs", &src, None, &budget);
    let abs = quality_findings("test.rs", &src, &budget);
    assert_eq!(reg, abs);
}

#[test]
// SPEC-H56:AC-2 - clean base 10 lines, nesting 1: grow to 12/nesting 2 gives none
fn quality_regressions_clean_base_grow_small() {
    let base = rust_fn(8); // ~10 lines
    let cur = rust_fn(10); // ~12 lines
    let budget = SlopBudget::default();
    let findings = quality_regressions("test.rs", &cur, Some(&base), &budget);
    assert!(
        findings.is_empty(),
        "small growth under limits: {:?}",
        findings
    );
}

#[test]
#[allow(clippy::needless_borrow)]
// SPEC-H56:AC-2 - suppressions: base 1 allow, current 1 gives none (budget 0)
fn quality_regressions_supp_base_1_cur_1() {
    let base = "#[allow(dead_code)]\nfn f() {}\n";
    let cur = "#[allow(dead_code)]\nfn f() {}\n";
    let budget = SlopBudget::default(); // max_suppressions = 0
    let findings = quality_regressions("test.rs", &cur, Some(&base), &budget);
    assert!(
        findings.is_empty(),
        "base 1 cur 1 should give none: {:?}",
        findings
    );
}

#[test]
#[allow(clippy::needless_borrow)]
// SPEC-H56:AC-2 - suppressions: base 1 allow, current 2 gives SUPPRESSIONS (budget 0)
fn quality_regressions_supp_base_1_cur_2() {
    let base = "#[allow(dead_code)]\nfn f() {}\n";
    let cur = "#[allow(dead_code)]\n#[allow(unused)]\nfn f() {}\n";
    let budget = SlopBudget::default(); // max_suppressions = 0
    let findings = quality_regressions("test.rs", &cur, Some(&base), &budget);
    assert_eq!(findings.len(), 1);
    assert_eq!(findings[0].0, "HG-RATCHET-SUPPRESSIONS");
}

#[test]
#[allow(clippy::needless_borrow)]
// SPEC-H56:AC-2 - suppressions: base 0, current 1 under max_suppressions=2 gives none
fn quality_regressions_supp_base_0_cur_1_budget_2() {
    let base = "fn f() {}\n";
    let cur = "#[allow(dead_code)]\nfn f() {}\n";
    let mut budget = SlopBudget::default();
    budget.max_suppressions = 2;
    let findings = quality_regressions("test.rs", &cur, Some(&base), &budget);
    assert!(findings.is_empty(), "budget 2 allows 1: {:?}", findings);
}

#[test]
// SPEC-H56:AC-2 - duplicates: both have duplicate gives none
fn quality_regressions_dup_both() {
    let mut block = String::new();
    for _ in 0..2 {
        block.push_str("def block():\n");
        block.push_str("    a = 1\n");
        block.push_str("    b = 2\n");
        block.push_str("    c = 3\n");
        block.push_str("    return a + b + c\n");
    }
    let budget = SlopBudget::default();
    let findings = quality_regressions("test.py", &block, Some(&block), &budget);
    assert!(findings.is_empty(), "both have dup -> none: {:?}", findings);
}

#[test]
#[allow(clippy::needless_borrow)]
// SPEC-H56:AC-2 - duplicates: clean base, current adds one gives DUPLICATE-BLOCKS
fn quality_regressions_dup_added() {
    let base = "def f():\n    return 1\n";
    let mut cur = String::new();
    for _ in 0..2 {
        cur.push_str("def block():\n");
        cur.push_str("    a = 1\n");
        cur.push_str("    b = 2\n");
        cur.push_str("    c = 3\n");
        cur.push_str("    return a + b + c\n");
    }
    let budget = SlopBudget::default();
    let findings = quality_regressions("test.py", &cur, Some(&base), &budget);
    assert_eq!(findings.len(), 1);
    assert_eq!(findings[0].0, "HG-RATCHET-DUPLICATE-BLOCKS");
}
