    use super::*;

    fn bash(c: &str) -> PreToolInput {
        PreToolInput { tool_name: "Bash".into(), command: Some(c.into()), target_path: None, target_paths: Vec::new(), protected_paths: vec![], host: None }
    }

    #[test]
    fn hookspath_bypass_and_config() {
        for c in ["git -c core.hooksPath=/dev/null commit -m x", "git -cCore.Hookspath=/dev/null push origin main", "git -c core.hooksPath=/dev/null merge feat", "git config core.hooksPath /tmp/x"] {
            assert_eq!(evaluate_pre_tool_use(&bash(c)).rule_id, "HG-NO-VERIFY-BYPASS", "{c}");
        }
        assert_eq!(evaluate_pre_tool_use(&bash("git config --get core.hooksPath")).decision, Decision::Allow);
    }

    #[test]
    fn no_verify_short_cluster_ignores_attached_option_values() {
        for c in ["git commit -n", "git commit -nm x", "git commit -an -m x", "git commit -m x -n"] {
            assert_eq!(evaluate_pre_tool_use(&bash(c)).rule_id, "HG-NO-VERIFY-BYPASS", "{c}");
        }
        for c in ["git commit -m\"add thing\"", "git commit -uno -m x", "git commit -mn", "git commit -am x", "git commit -Fnotes.txt"] {
            assert_eq!(evaluate_pre_tool_use(&bash(c)).decision, Decision::Allow, "{c}");
        }
    }

    #[test]
    fn stop_gate_verdict_fail_reports_summary_and_fail_log() {
        let mut r = EvidenceReceipt {
            receipt_id: "rcpt-1".into(),
            git_sha: "abc".into(),
            working_tree_hash: "blake3:tree".into(),
            receipt_hash: "blake3:whatever".into(),
            verdict: "FAIL".into(),
            tests_run: 1,
            tests_passed: 0,
            tests_failed: 1,
            stacks_checked: vec![],
            layers_checked: vec![],
            ratchet_status: "FAIL".into(),
            timestamp_utc: "2026-11-26T00:00:00Z".into(),
            epoch_secs: 1000,
            command: "hkit verify --diff".into(),
            summary: "verdict=FAIL, ... failed=1".into(),
            failing_checks: vec![],
            features_profile: None,
        };
        r.receipt_hash = compute_canonical_receipt_hash(&r);
        let d = evaluate_stop_gate(Some(&r), "blake3:tree", 600, 1200);
        assert_eq!(d.rule_id, "HG-STOP-VERDICT-FAIL");
        assert!(d.reason.contains("failed=1"), "{}", d.reason);
        assert!(
            d.remediation
                .as_deref()
                .is_some_and(|r| r.contains("Fix the failing checks"))
        );
        assert!(
            !d.reason.contains("EvidenceReceipt") && !d.remediation.as_deref().is_some_and(|r| r.contains(".storage")),
            "deny text must stay neutral: {} / {:?}",
            d.reason,
            d.remediation
        );
        r.verdict = "PASS".into();
        r.tests_passed = 1;
        r.tests_failed = 0;
        r.summary = "verdict=PASS, 5 passed".into();
        r.receipt_hash = compute_canonical_receipt_hash(&r);
        let stale = evaluate_stop_gate(Some(&r), "blake3:other", 600, 1200);
        assert_eq!(stale.rule_id, "HG-STOP-STALE-TREE");
        assert!(!stale.reason.contains("verdict=PASS"), "{}", stale.reason);
    }

    // SPEC-H52:AC-2 — stop gate distinguishes no-tests from generic verdict-fail.
    #[test]
    fn spec_h52_ac2_stop_gate_zero_tests_marker() {
        fn base_receipt(summary: &str) -> EvidenceReceipt {
            let mut r = EvidenceReceipt {
                receipt_id: "rcpt-test".into(),
                git_sha: "abc".into(),
                working_tree_hash: "blake3:tree".into(),
                receipt_hash: String::new(),
                verdict: "FAIL".into(),
                tests_run: 0,
                tests_passed: 0,
                tests_failed: 0,
                stacks_checked: vec![],
                layers_checked: vec![],
                ratchet_status: "FAIL".into(),
                timestamp_utc: "2026-11-26T00:00:00Z".into(),
                epoch_secs: 1000,
                command: "hkit verify --diff".into(),
                summary: summary.into(),
                failing_checks: vec![],
                features_profile: None,
            };
            r.receipt_hash = compute_canonical_receipt_hash(&r);
            r
        }
        let r = base_receipt("verdict=FAIL, stacks=python, layer=all, ratchet=FAIL, tests_run=0, passed=0, failed=0, no_tests=HG-VERIFY-NO-TESTS");
        let d = evaluate_stop_gate(Some(&r), "blake3:tree", 600, 1200);
        assert_eq!(d.rule_id, "HG-STOP-ZERO-TESTS");
        assert!(d.reason.contains("HG-VERIFY-NO-TESTS"));
        assert!(d.remediation.as_deref().is_some_and(|m| m.contains("no tests") && m.contains("Add a test file")));
        let r = base_receipt("verdict=FAIL, stacks=python, layer=all, ratchet=FAIL, tests_run=0, passed=0, failed=0");
        let d = evaluate_stop_gate(Some(&r), "blake3:tree", 600, 1200);
        assert_eq!(d.rule_id, "HG-STOP-VERDICT-FAIL");
        let mut r = base_receipt("verdict=FAIL, stacks=python, layer=all, ratchet=FAIL, tests_run=0, passed=0, failed=0, no_tests=HG-VERIFY-NO-TESTS");
        r.receipt_hash = "blake3:tampered".into();
        let d = evaluate_stop_gate(Some(&r), "blake3:tree", 600, 1200);
        assert_eq!(d.rule_id, "HG-STOP-TAMPERED-RECEIPT");
    }

    #[test]
    fn spec_h38_t02b_sleep_poll_modes() {
        let bash = |c: &str| PreToolInput {
            tool_name: "Bash".into(),
            command: Some(c.into()),
            target_path: None,
            target_paths: Vec::new(),
            protected_paths: vec![],
            host: None,
        };
        let sleep = "while true; do sleep 5; done";
        let shadow = crate::features::FeatureModes {
            anti_loop: crate::features::Mode::Shadow,
            ..Default::default()
        };
        let (d, sh) = evaluate_pre_tool_use_modes(&bash(sleep), &shadow);
        assert_eq!(d.rule_id, "HG-PRE-OK");
        assert_eq!(
            sh.as_ref().map(|d| d.rule_id.as_str()),
            Some("HG-NO-SLEEP-POLL")
        );
        let off = crate::features::FeatureModes {
            anti_loop: crate::features::Mode::Off,
            ..Default::default()
        };
        let (d, sh) = evaluate_pre_tool_use_modes(&bash(sleep), &off);
        assert_eq!(d.rule_id, "HG-PRE-OK");
        assert!(sh.is_none());
        let deny = crate::features::FeatureModes::default();
        let (d, _) = evaluate_pre_tool_use_modes(&bash(sleep), &deny);
        assert_eq!(d.rule_id, "HG-NO-SLEEP-POLL");
        let (d, _) = evaluate_pre_tool_use_modes(
            &bash("while true; do sleep 5; done; git commit --no-verify -m x"),
            &off,
        );
        assert_eq!(d.rule_id, "HG-NO-VERIFY-BYPASS");
    }

    #[test]
    fn commit_and_worker_done_detectors() {
        let commit = ["git commit -m 'git commit'", "git -C /tmp/repo commit -m x"];
        let no_commit = ["echo -m 'git commit'", "git -m \"git commit\" status"];
        let done = ["orca orchestration send --type worker_done --outcome succeeded", "orca orchestration send --outcome=succeeded --type=worker_done"];
        let no_done = ["orca orchestration send --type worker_done --outcome failed", "orca orchestration send --type status --outcome succeeded"];
        assert!(commit.iter().all(|c| is_git_commit_command(c)));
        assert!(no_commit.iter().all(|c| !is_git_commit_command(c)));
        assert!(done.iter().all(|c| is_worker_done_success_command(c)));
        assert!(no_done.iter().all(|c| !is_worker_done_success_command(c)));
    }

    #[test]
    fn format_names_part_caps_and_omits() {
        let names: Vec<String> = (0..60)
            .map(|i| format!("test_{:04} {}", i, "x".repeat(92)))
            .collect();
        let part = format_names_part(&names);
        assert!(part.len() < 2000, "part is {} chars", part.len());
        assert!(part.contains(&names[0]), "contains first name");
        assert!(!part.contains(&names[59]), "does not contain last name");
        assert!(part.contains("more (see"), "contains more note");
    }

    #[test]
    fn format_names_part_empty() {
        assert_eq!(format_names_part(&[]), "");
    }
