//! Unit tests for SPEC-H65 risk classification. SPEC-H65:AC-1
use crate::risk::{classify, ChangeStatus, FileChange, RiskClass};
fn fc(p: &str, s: ChangeStatus, a: usize, r: usize) -> FileChange {
    FileChange {
        path: p.into(),
        status: s,
        added: a,
        removed: r,
    }
}

#[test]
fn risk_floor_table() {
    // ~20 rows: critical patterns, protected, deleted test, secret, high, medium, low, bugs, globals
    // + 3 new rows for the per-file max invariant bug fix
    let cases = [
        (
            ".github/w.yml",
            ChangeStatus::Modified,
            1,
            1,
            RiskClass::Critical,
        ),
        (
            "crates/hkit-core/x.rs",
            ChangeStatus::Modified,
            1,
            1,
            RiskClass::Critical,
        ),
        (
            "db/migrations/x.sql",
            ChangeStatus::Added,
            1,
            0,
            RiskClass::Critical,
        ),
        (
            "opencode.db",
            ChangeStatus::Modified,
            1,
            1,
            RiskClass::Critical,
        ),
        (
            "tests/t.rs",
            ChangeStatus::Deleted,
            0,
            1,
            RiskClass::Critical,
        ),
        (
            "cfg/secret_key",
            ChangeStatus::Added,
            1,
            0,
            RiskClass::Critical,
        ),
        ("Cargo.toml", ChangeStatus::Modified, 1, 1, RiskClass::High),
        (
            "crates/hkit-cli/x.rs",
            ChangeStatus::Modified,
            1,
            1,
            RiskClass::High,
        ),
        ("x.unk", ChangeStatus::Added, 1, 0, RiskClass::High),
        ("src/x.rs", ChangeStatus::Modified, 1, 1, RiskClass::Medium),
        (
            "tests/t.rs",
            ChangeStatus::Modified,
            1,
            1,
            RiskClass::Medium,
        ),
        (
            "docs/arch.md",
            ChangeStatus::Modified,
            1,
            1,
            RiskClass::Medium,
        ),
        (
            "docs/reports/x.md",
            ChangeStatus::Added,
            1,
            0,
            RiskClass::Low,
        ),
        ("README.md", ChangeStatus::Modified, 1, 1, RiskClass::Low),
        ("tests/new.rs", ChangeStatus::Added, 1, 0, RiskClass::Low),
        (
            "tests/exist.rs",
            ChangeStatus::Modified,
            1,
            0,
            RiskClass::Low,
        ),
        (
            "docs/FOOREADME.md",
            ChangeStatus::Modified,
            1,
            1,
            RiskClass::Medium,
        ),
        (
            "crates/hkit-core/x_tests.rs",
            ChangeStatus::Added,
            1,
            0,
            RiskClass::Critical,
        ),
        ("tests/integ.rs", ChangeStatus::Added, 1, 0, RiskClass::Low),
        ("test/x_test.exs", ChangeStatus::Added, 1, 0, RiskClass::Low),
        (
            "src/big.rs",
            ChangeStatus::Modified,
            401,
            0,
            RiskClass::High,
        ),
        // SPEC-H64:AC-2 — deterministic risk floor, unknown defaults to high.
        // Bug fix: deleted test in high-path area -> critical (deleted-test rule wins over FLOOR high)
        (
            "crates/hkit-cli/src/foo_tests.rs",
            ChangeStatus::Deleted,
            0,
            1,
            RiskClass::Critical,
        ),
        // Bug fix: secret word in high-path area -> critical (secret-word rule wins over FLOOR high)
        (
            "crates/hkit-cli/src/auth.rs",
            ChangeStatus::Modified,
            1,
            1,
            RiskClass::Critical,
        ),
        // Bug fix: secret word in low-docs area -> critical (secret-word rule wins over FLOOR low)
        (
            "docs/reports/auth-notes.md",
            ChangeStatus::Modified,
            1,
            1,
            RiskClass::Critical,
        ),
    ];
    for (p, s, a, r, exp) in cases {
        let prot = if p == "opencode.db" {
            vec!["opencode.db".into()]
        } else {
            vec![]
        };
        assert_eq!(classify(&[fc(p, s, a, r)], &prot).class, exp, "{p}");
    }
}

// SPEC-H79 — docs/apps/<app>/specs/** is critical, docs/apps/<app>/tasks/** is low.
#[test]
fn docs_apps_specs_tasks_globs() {
    for (p, exp) in [
        (
            "docs/apps/hkit/specs/SPEC-H79-docs-by-app-and-task-required.md",
            RiskClass::Critical,
        ),
        ("docs/apps/hkit/specs/anything.md", RiskClass::Critical),
        ("docs/apps/foo/specs/SPEC-XXX.md", RiskClass::Critical),
        ("docs/apps/hkit/tasks/T01.md", RiskClass::Low),
        ("docs/apps/foo/tasks/T02.md", RiskClass::Low),
        // Old patterns still work
        ("docs/specs/SPEC-H65-risk.md", RiskClass::Critical),
        ("docs/tasks/T01.md", RiskClass::Low),
    ] {
        let r = classify(&[fc(p, ChangeStatus::Modified, 1, 1)], &[]);
        assert_eq!(r.class, exp, "{p}");
    }
}

// SPEC-H65:AC-1 — channel trust-boundary guardrail paths are critical-path.
#[test]
fn channel_trust_boundary_is_critical() {
    for (p, rule) in [
        (
            "projects/orchestrator/priv/channel/jobs.json",
            "critical-path",
        ),
        (
            "projects/orchestrator/lib/workshop/channel/host.ex",
            "critical-path",
        ),
        ("launchd/com.hkit.channel.plist", "critical-path"),
        ("com.hkit.channel.plist", "critical-path"),
    ] {
        let r = classify(&[fc(p, ChangeStatus::Modified, 1, 1)], &[]);
        assert_eq!(r.class, RiskClass::Critical, "{p}");
        assert_eq!(r.reasons[0].rule, rule, "{p}");
    }
    // Non-channel slice code stays medium (no over-classification).
    assert_eq!(
        classify(
            &[fc(
                "projects/orchestrator/lib/workshop/verify/docs_check.ex",
                ChangeStatus::Modified,
                1,
                1
            )],
            &[]
        )
        .class,
        RiskClass::Medium
    );
}

#[test]
fn secret_word_not_substring() {
    for (p, exp) in [
        ("author.md", RiskClass::Medium),
        ("tokenize.rs", RiskClass::Medium),
        ("authentic.rs", RiskClass::Medium),
        ("password_hash.rs", RiskClass::Critical),
        ("api/token/x.rs", RiskClass::Critical),
    ] {
        assert_eq!(
            classify(&[fc(p, ChangeStatus::Modified, 1, 1)], &[]).class,
            exp,
            "{p}"
        );
    }
}

#[test]
fn global_and_property() {
    // diff>400
    let r = classify(
        &[
            fc("src/a.rs", ChangeStatus::Modified, 250, 0),
            fc("src/b.rs", ChangeStatus::Modified, 200, 0),
        ],
        &[],
    );
    assert_eq!(r.class, RiskClass::High);
    assert!(r.reasons.iter().any(|x| x.rule == "diff-lines-gt-400"));
    // file_count>10
    let r = classify(
        &(0..12)
            .map(|i| fc(&format!("src/f{}.rs", i), ChangeStatus::Added, 10, 0))
            .collect::<Vec<_>>(),
        &[],
    );
    assert_eq!(r.class, RiskClass::High);
    assert!(r.reasons.iter().any(|x| x.rule == "file-count-gt-10"));
    // cross-slice
    let r = classify(
        &[
            fc("projects/p/lib/a/s1/x.rs", ChangeStatus::Modified, 1, 1),
            fc("projects/p/lib/a/s2/y.rs", ChangeStatus::Modified, 1, 1),
        ],
        &[],
    );
    assert_eq!(r.class, RiskClass::High);
    assert!(r.reasons.iter().any(|x| x.rule == "cross-slice"));
    // property: max of per-file; low never lowers
    for (files, exp) in [
        (vec![("tests/a.rs", RiskClass::Low)], RiskClass::Low),
        (vec![("src/x.rs", RiskClass::Medium)], RiskClass::Medium),
        (vec![("Cargo.toml", RiskClass::High)], RiskClass::High),
        (
            vec![("harness.yaml", RiskClass::Critical)],
            RiskClass::Critical,
        ),
        (
            vec![
                ("tests/a.rs", RiskClass::Low),
                ("src/x.rs", RiskClass::Medium),
            ],
            RiskClass::Medium,
        ),
        (
            vec![
                ("tests/a.rs", RiskClass::Low),
                ("Cargo.toml", RiskClass::High),
            ],
            RiskClass::High,
        ),
        (
            vec![
                ("src/x.rs", RiskClass::Medium),
                ("Cargo.toml", RiskClass::High),
            ],
            RiskClass::High,
        ),
        (
            vec![
                ("harness.yaml", RiskClass::Critical),
                ("tests/a.rs", RiskClass::Low),
            ],
            RiskClass::Critical,
        ),
        (
            vec![
                ("tests/a.rs", RiskClass::Low),
                ("src/y.rs", RiskClass::Medium),
                ("Cargo.toml", RiskClass::High),
            ],
            RiskClass::High,
        ),
        (
            vec![
                ("tests/a.rs", RiskClass::Low),
                ("src/y.rs", RiskClass::Medium),
                ("harness.yaml", RiskClass::Critical),
            ],
            RiskClass::Critical,
        ),
    ] {
        let ch: Vec<FileChange> = files
            .into_iter()
            .map(|(p, cl)| {
                let (pp, st, ad, rm) = match cl {
                    RiskClass::Low => (p, ChangeStatus::Added, 10, 0),
                    RiskClass::Medium => (p, ChangeStatus::Modified, 10, 5),
                    RiskClass::High => ("Cargo.toml", ChangeStatus::Modified, 10, 5),
                    RiskClass::Critical => ("harness.yaml", ChangeStatus::Modified, 10, 5),
                };
                fc(pp, st, ad, rm)
            })
            .collect();
        assert_eq!(classify(&ch, &[]).class, exp);
    }
}

#[test]
fn empty_and_edges() {
    assert_eq!(classify(&[], &[]).class, RiskClass::Low);
    assert_eq!(
        classify(
            &[fc("crates/hkit-core/x.rs", ChangeStatus::Renamed, 0, 0)],
            &[]
        )
        .class,
        RiskClass::Critical
    );
    assert_eq!(
        classify(&[fc("src/old.rs", ChangeStatus::Deleted, 0, 100)], &[]).class,
        RiskClass::Medium
    );
}
