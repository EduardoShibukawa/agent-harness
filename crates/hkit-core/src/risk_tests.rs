//! Unit tests for SPEC-H65 risk classification.

use crate::risk::{classify, ChangeStatus, FileChange, RiskAssessment, RiskClass};

fn fc(path: &str, status: ChangeStatus, added: usize, removed: usize) -> FileChange {
    FileChange {
        path: path.to_string(),
        status,
        added,
        removed,
    }
}

fn assert_class(assessment: &RiskAssessment, expected: RiskClass, context: &str) {
    assert_eq!(
        assessment.class, expected,
        "{}: expected {:?}, got {:?}. Reasons: {:?}",
        context, expected, assessment.class, assessment.reasons
    );
}

fn has_reason(assessment: &RiskAssessment, rule: &str, class: RiskClass) -> bool {
    assessment
        .reasons
        .iter()
        .any(|r| r.rule == rule && r.class == class)
}

#[test]
fn critical_github_workflows() {
    let changes = vec![fc(
        ".github/workflows/ci.yml",
        ChangeStatus::Modified,
        10,
        5,
    )];
    let a = classify(&changes, &[]);
    assert_class(&a, RiskClass::Critical, "github workflows");
    assert!(has_reason(&a, "critical-path", RiskClass::Critical));
}

#[test]
fn critical_harness_yaml() {
    let changes = vec![fc("harness.yaml", ChangeStatus::Modified, 5, 2)];
    let a = classify(&changes, &[]);
    assert_class(&a, RiskClass::Critical, "harness.yaml");
}

#[test]
fn critical_schemas() {
    let changes = vec![fc(
        "schemas/harness_config.json",
        ChangeStatus::Added,
        100,
        0,
    )];
    let a = classify(&changes, &[]);
    assert_class(&a, RiskClass::Critical, "schemas");
}

#[test]
fn critical_hkit_core() {
    let changes = vec![fc(
        "crates/hkit-core/src/lib.rs",
        ChangeStatus::Modified,
        20,
        10,
    )];
    let a = classify(&changes, &[]);
    assert_class(&a, RiskClass::Critical, "hkit-core");
}

#[test]
fn critical_docs_specs() {
    let changes = vec![fc("docs/specs/SPEC-H99-new.md", ChangeStatus::Added, 50, 0)];
    let a = classify(&changes, &[]);
    assert_class(&a, RiskClass::Critical, "docs/specs");
}

#[test]
fn critical_docs_adr() {
    let changes = vec![fc("docs/adr/ADR-H99.md", ChangeStatus::Added, 30, 0)];
    let a = classify(&changes, &[]);
    assert_class(&a, RiskClass::Critical, "docs/adr");
}

#[test]
fn critical_vision_mvp() {
    let changes = vec![fc("VISION_AND_MVP.md", ChangeStatus::Modified, 10, 5)];
    let a = classify(&changes, &[]);
    assert_class(&a, RiskClass::Critical, "VISION_AND_MVP.md");
}

#[test]
fn critical_agents_md() {
    let changes = vec![fc("AGENTS.md", ChangeStatus::Modified, 5, 3)];
    let a = classify(&changes, &[]);
    assert_class(&a, RiskClass::Critical, "AGENTS.md");
}

#[test]
fn critical_claude_md() {
    let changes = vec![fc("CLAUDE.md", ChangeStatus::Modified, 2, 1)];
    let a = classify(&changes, &[]);
    assert_class(&a, RiskClass::Critical, "CLAUDE.md");
}

#[test]
fn critical_conventions() {
    let changes = vec![fc("CONVENTIONS.md", ChangeStatus::Modified, 3, 2)];
    let a = classify(&changes, &[]);
    assert_class(&a, RiskClass::Critical, "CONVENTIONS.md");
}

#[test]
fn critical_mise_toml() {
    let changes = vec![fc("mise.toml", ChangeStatus::Modified, 4, 2)];
    let a = classify(&changes, &[]);
    assert_class(&a, RiskClass::Critical, "mise.toml");
}

#[test]
fn critical_packs() {
    let changes = vec![fc("packs/rust.json", ChangeStatus::Modified, 10, 5)];
    let a = classify(&changes, &[]);
    assert_class(&a, RiskClass::Critical, "packs");
}

#[test]
fn critical_adapters_json() {
    let changes = vec![fc(
        "adapters/claude_settings.json",
        ChangeStatus::Modified,
        5,
        2,
    )];
    let a = classify(&changes, &[]);
    assert_class(&a, RiskClass::Critical, "adapters/*.json");
}

#[test]
fn critical_migrations() {
    let changes = vec![fc(
        "crates/hkit-core/migrations/001.sql",
        ChangeStatus::Added,
        20,
        0,
    )];
    let a = classify(&changes, &[]);
    assert_class(&a, RiskClass::Critical, "migrations");
}

#[test]
fn critical_protected_path() {
    let changes = vec![fc("opencode.db", ChangeStatus::Modified, 1, 1)];
    let a = classify(&changes, &["opencode.db".to_string()]);
    assert_class(&a, RiskClass::Critical, "protected path");
    assert!(has_reason(&a, "protected-path", RiskClass::Critical));
}

#[test]
fn critical_deleted_test() {
    let changes = vec![fc("tests/unit_test.rs", ChangeStatus::Deleted, 0, 50)];
    let a = classify(&changes, &[]);
    assert_class(&a, RiskClass::Critical, "deleted test");
    assert!(has_reason(&a, "deleted-test", RiskClass::Critical));
}

#[test]
fn critical_secret_segment() {
    let changes = vec![fc("config/secret_key.toml", ChangeStatus::Added, 10, 0)];
    let a = classify(&changes, &[]);
    assert_class(&a, RiskClass::Critical, "secret segment");
    assert!(has_reason(&a, "secret-path-segment", RiskClass::Critical));
}

#[test]
fn high_dependency_manifests() {
    for path in [
        "Cargo.toml",
        "Cargo.lock",
        "mix.exs",
        "mix.lock",
        "pyproject.toml",
        "uv.lock",
        "package.json",
        "bun.lockb",
    ] {
        let changes = vec![fc(path, ChangeStatus::Modified, 5, 3)];
        let a = classify(&changes, &[]);
        assert_class(&a, RiskClass::High, path);
        assert!(has_reason(&a, "high-path", RiskClass::High));
    }
}

#[test]
fn high_hkit_cli() {
    let changes = vec![fc(
        "crates/hkit-cli/src/main.rs",
        ChangeStatus::Modified,
        20,
        10,
    )];
    let a = classify(&changes, &[]);
    assert_class(&a, RiskClass::High, "hkit-cli");
}

#[test]
fn high_adapters() {
    let changes = vec![fc(
        "adapters/opencode_plugin.ts",
        ChangeStatus::Modified,
        15,
        5,
    )];
    let a = classify(&changes, &[]);
    assert_class(&a, RiskClass::High, "adapters");
}

#[test]
fn high_skills() {
    let changes = vec![fc(
        "skills/orchestrate/main.py",
        ChangeStatus::Added,
        100,
        0,
    )];
    let a = classify(&changes, &[]);
    assert_class(&a, RiskClass::High, "skills");
}

#[test]
fn high_templates() {
    let changes = vec![fc(
        "templates/worker_brief.md",
        ChangeStatus::Modified,
        10,
        5,
    )];
    let a = classify(&changes, &[]);
    assert_class(&a, RiskClass::High, "templates");
}

#[test]
fn high_roles_json() {
    let changes = vec![fc("roles.json", ChangeStatus::Modified, 5, 2)];
    let a = classify(&changes, &[]);
    assert_class(&a, RiskClass::High, "roles.json");
}

#[test]
fn high_diff_lines_gt_400() {
    let changes = vec![
        fc("src/a.rs", ChangeStatus::Modified, 250, 0),
        fc("src/b.rs", ChangeStatus::Modified, 200, 0),
    ];
    let a = classify(&changes, &[]);
    assert_class(&a, RiskClass::High, "diff > 400 lines");
    assert!(has_reason(&a, "diff-lines-gt-400", RiskClass::High));
}

#[test]
fn high_file_count_gt_10() {
    let changes: Vec<FileChange> = (0..12)
        .map(|i| fc(&format!("src/file{}.rs", i), ChangeStatus::Added, 10, 0))
        .collect();
    let a = classify(&changes, &[]);
    assert_class(&a, RiskClass::High, "file count > 10");
    assert!(has_reason(&a, "file-count-gt-10", RiskClass::High));
}

#[test]
fn high_cross_slice() {
    let changes = vec![
        fc(
            "projects/p/lib/app/slice1/file.rs",
            ChangeStatus::Modified,
            10,
            5,
        ),
        fc(
            "projects/p/lib/app/slice2/file.rs",
            ChangeStatus::Modified,
            10,
            5,
        ),
    ];
    let a = classify(&changes, &[]);
    assert_class(&a, RiskClass::High, "cross slice");
    assert!(has_reason(&a, "cross-slice", RiskClass::High));
}

#[test]
fn high_unknown_extension() {
    let changes = vec![fc("random.unknownext", ChangeStatus::Added, 10, 0)];
    let a = classify(&changes, &[]);
    assert_class(&a, RiskClass::High, "unknown extension");
    assert!(has_reason(&a, "unknown-path", RiskClass::High));
}

#[test]
fn medium_source_code() {
    for ext in ["rs", "py", "ts", "js", "ex", "exs"] {
        let changes = vec![fc(
            &format!("src/main.{}", ext),
            ChangeStatus::Modified,
            20,
            5,
        )];
        let a = classify(&changes, &[]);
        assert_class(&a, RiskClass::Medium, ext);
        assert!(has_reason(&a, "source-code", RiskClass::Medium));
    }
}

#[test]
fn medium_test_file_with_removed() {
    let changes = vec![fc("tests/unit_test.rs", ChangeStatus::Modified, 5, 10)];
    let a = classify(&changes, &[]);
    assert_class(&a, RiskClass::Medium, "test file with removed lines");
    assert!(has_reason(&a, "test-modified", RiskClass::Medium));
}

#[test]
fn low_docs_reports() {
    let changes = vec![fc("docs/reports/2026-01-01.md", ChangeStatus::Added, 50, 0)];
    let a = classify(&changes, &[]);
    assert_class(&a, RiskClass::Low, "docs/reports");
}

#[test]
fn low_docs_best_practices() {
    let changes = vec![fc(
        "docs/best-practices/guide.md",
        ChangeStatus::Modified,
        10,
        5,
    )];
    let a = classify(&changes, &[]);
    assert_class(&a, RiskClass::Low, "docs/best-practices");
}

#[test]
fn low_docs_tasks() {
    let changes = vec![fc("docs/tasks/SPEC-H99/T01.md", ChangeStatus::Added, 30, 0)];
    let a = classify(&changes, &[]);
    assert_class(&a, RiskClass::Low, "docs/tasks");
}

#[test]
fn low_docs_index() {
    let changes = vec![fc("docs/INDEX.md", ChangeStatus::Modified, 5, 2)];
    let a = classify(&changes, &[]);
    assert_class(&a, RiskClass::Low, "docs/INDEX.md");
}

#[test]
fn low_readme() {
    let changes = vec![fc("README.md", ChangeStatus::Modified, 10, 3)];
    let a = classify(&changes, &[]);
    assert_class(&a, RiskClass::Low, "README.md");
}

#[test]
fn low_additive_test_only() {
    let changes = vec![fc("tests/new_test.rs", ChangeStatus::Added, 50, 0)];
    let a = classify(&changes, &[]);
    assert_class(&a, RiskClass::Low, "additive test only");
}

#[test]
fn hkit_core_touch_never_below_critical() {
    // Adding low-risk files should not lower the critical from hkit-core
    let changes = vec![
        fc("crates/hkit-core/src/lib.rs", ChangeStatus::Modified, 10, 5),
        fc("docs/reports/extra.md", ChangeStatus::Added, 100, 0),
        fc("README.md", ChangeStatus::Modified, 5, 2),
    ];
    let a = classify(&changes, &[]);
    assert_class(&a, RiskClass::Critical, "hkit-core + low files");
    assert!(has_reason(&a, "critical-path", RiskClass::Critical));
}

#[test]
fn max_of_per_file_classes_property() {
    // Bounded property check with fixed seed: final class = max of per-file classes

    let test_cases = vec![
        (
            vec![("tests/additive_test.rs", RiskClass::Low)],
            RiskClass::Low,
        ),
        (vec![("src/main.rs", RiskClass::Medium)], RiskClass::Medium),
        (vec![("Cargo.toml", RiskClass::High)], RiskClass::High),
        (
            vec![("harness.yaml", RiskClass::Critical)],
            RiskClass::Critical,
        ),
        (
            vec![
                ("tests/additive1.rs", RiskClass::Low),
                ("src/main.rs", RiskClass::Medium),
            ],
            RiskClass::Medium,
        ),
        (
            vec![
                ("tests/additive.rs", RiskClass::Low),
                ("Cargo.toml", RiskClass::High),
            ],
            RiskClass::High,
        ),
        (
            vec![
                ("src/main.rs", RiskClass::Medium),
                ("Cargo.toml", RiskClass::High),
            ],
            RiskClass::High,
        ),
        (
            vec![
                ("harness.yaml", RiskClass::Critical),
                ("tests/additive.rs", RiskClass::Low),
            ],
            RiskClass::Critical,
        ),
        (
            vec![
                ("tests/a.rs", RiskClass::Low),
                ("src/b.rs", RiskClass::Medium),
                ("Cargo.toml", RiskClass::High),
            ],
            RiskClass::High,
        ),
        (
            vec![
                ("tests/a.rs", RiskClass::Low),
                ("src/b.rs", RiskClass::Medium),
                ("harness.yaml", RiskClass::Critical),
            ],
            RiskClass::Critical,
        ),
    ];

    for (files, expected_max) in test_cases {
        let changes: Vec<FileChange> = files
            .into_iter()
            .map(|(path, class)| {
                // Map class to a path that produces that class
                let (p, status, added, removed) = match class {
                    RiskClass::Low => (path, ChangeStatus::Added, 10, 0),
                    RiskClass::Medium => (path, ChangeStatus::Modified, 10, 5),
                    RiskClass::High => ("Cargo.toml", ChangeStatus::Modified, 10, 5),
                    RiskClass::Critical => ("harness.yaml", ChangeStatus::Modified, 10, 5),
                };
                fc(p, status, added, removed)
            })
            .collect();

        let a = classify(&changes, &[]);
        assert_eq!(
            a.class, expected_max,
            "max property failed for {:?}: expected {:?}, got {:?}",
            changes, expected_max, a.class
        );
    }
}

#[test]
fn empty_changes_defaults_to_low() {
    let a = classify(&[], &[]);
    assert_class(&a, RiskClass::Low, "empty changes");
    assert!(a.reasons.is_empty());
}

#[test]
fn renamed_file_classified_by_path() {
    let changes = vec![fc(
        "crates/hkit-core/src/lib.rs",
        ChangeStatus::Renamed,
        0,
        0,
    )];
    let a = classify(&changes, &[]);
    assert_class(&a, RiskClass::Critical, "renamed hkit-core file");
}

#[test]
fn deleted_non_test_file_not_critical_by_default() {
    let changes = vec![fc("src/old_module.rs", ChangeStatus::Deleted, 0, 100)];
    let a = classify(&changes, &[]);
    // Deleted source file without test pattern -> medium (source code)
    assert_class(&a, RiskClass::Medium, "deleted non-test source");
}

#[test]
fn secret_in_nested_path() {
    let changes = vec![fc("src/config/auth_tokens.rs", ChangeStatus::Added, 20, 0)];
    let a = classify(&changes, &[]);
    assert_class(&a, RiskClass::Critical, "auth in path");
    assert!(has_reason(&a, "secret-path-segment", RiskClass::Critical));
}

#[test]
fn password_in_filename() {
    let changes = vec![fc("password_config.json", ChangeStatus::Modified, 5, 2)];
    let a = classify(&changes, &[]);
    assert_class(&a, RiskClass::Critical, "password in filename");
}

#[test]
fn token_in_directory() {
    let changes = vec![fc("api/token/handler.rs", ChangeStatus::Added, 30, 0)];
    let a = classify(&changes, &[]);
    assert_class(&a, RiskClass::Critical, "token in directory");
}

#[test]
fn credential_segment() {
    let changes = vec![fc("credentials/api_key.txt", ChangeStatus::Added, 1, 0)];
    let a = classify(&changes, &[]);
    assert_class(&a, RiskClass::Critical, "credential segment");
}

#[test]
fn multiple_reasons_max_wins() {
    let changes = vec![
        fc("README.md", ChangeStatus::Modified, 5, 2),    // Low
        fc("src/main.rs", ChangeStatus::Modified, 10, 5), // Medium
        fc("Cargo.toml", ChangeStatus::Modified, 3, 1),   // High
    ];
    let a = classify(&changes, &[]);
    assert_class(&a, RiskClass::High, "multiple reasons -> max");
}

#[test]
fn protected_path_override() {
    let changes = vec![fc(
        "custom_protected/file.txt",
        ChangeStatus::Modified,
        1,
        1,
    )];
    let a = classify(&changes, &["custom_protected".to_string()]);
    assert_class(&a, RiskClass::Critical, "protected path override");
    assert!(has_reason(&a, "protected-path", RiskClass::Critical));
}

#[test]
fn glob_protected_path() {
    let changes = vec![fc(
        "secrets/prod/db_password.txt",
        ChangeStatus::Added,
        1,
        0,
    )];
    let a = classify(&changes, &["secrets/**".to_string()]);
    assert_class(&a, RiskClass::Critical, "glob protected path");
}

#[test]
fn diff_bounds_exact_400_not_high() {
    let changes = vec![fc("src/big.rs", ChangeStatus::Modified, 400, 0)];
    let a = classify(&changes, &[]);
    // 400 is not > 400, so no high trigger from diff bounds
    assert!(
        a.class <= RiskClass::Medium,
        "exact 400 lines should not trigger high"
    );
}

#[test]
fn diff_bounds_401_triggers_high() {
    let changes = vec![fc("src/big.rs", ChangeStatus::Modified, 401, 0)];
    let a = classify(&changes, &[]);
    assert_class(&a, RiskClass::High, "401 lines triggers high");
    assert!(has_reason(&a, "diff-lines-gt-400", RiskClass::High));
}

#[test]
fn file_count_exact_10_not_high() {
    let changes: Vec<FileChange> = (0..10)
        .map(|i| fc(&format!("src/file{}.rs", i), ChangeStatus::Added, 10, 0))
        .collect();
    let a = classify(&changes, &[]);
    assert!(
        a.class <= RiskClass::Medium,
        "exact 10 files should not trigger high"
    );
}

#[test]
fn file_count_11_triggers_high() {
    let changes: Vec<FileChange> = (0..11)
        .map(|i| fc(&format!("src/file{}.rs", i), ChangeStatus::Added, 10, 0))
        .collect();
    let a = classify(&changes, &[]);
    assert_class(&a, RiskClass::High, "11 files triggers high");
    assert!(has_reason(&a, "file-count-gt-10", RiskClass::High));
}

#[test]
fn cross_slice_detection() {
    let changes = vec![
        fc(
            "projects/alti/lib/grouper/slice1/a.rs",
            ChangeStatus::Modified,
            5,
            2,
        ),
        fc(
            "projects/alti/lib/grouper/slice2/b.rs",
            ChangeStatus::Modified,
            5,
            2,
        ),
    ];
    let a = classify(&changes, &[]);
    assert_class(&a, RiskClass::High, "cross slice detected");
    assert!(has_reason(&a, "cross-slice", RiskClass::High));
}

#[test]
fn single_slice_not_cross_slice() {
    let changes = vec![
        fc(
            "projects/alti/lib/grouper/slice1/a.rs",
            ChangeStatus::Modified,
            5,
            2,
        ),
        fc(
            "projects/alti/lib/grouper/slice1/b.rs",
            ChangeStatus::Modified,
            5,
            2,
        ),
    ];
    let a = classify(&changes, &[]);
    assert!(
        !has_reason(&a, "cross-slice", RiskClass::High),
        "single slice should not trigger cross-slice"
    );
}

#[test]
fn test_file_in_tests_dir() {
    let changes = vec![fc("tests/integration_test.rs", ChangeStatus::Added, 50, 0)];
    let a = classify(&changes, &[]);
    assert_class(&a, RiskClass::Low, "test file in tests/ dir additive");
}

#[test]
fn test_file_in_tests_dir_with_removed() {
    let changes = vec![fc(
        "tests/integration_test.rs",
        ChangeStatus::Modified,
        10,
        20,
    )];
    let a = classify(&changes, &[]);
    assert_class(
        &a,
        RiskClass::Medium,
        "test file in tests/ dir with removed",
    );
}

#[test]
fn spec_test_pattern() {
    let changes = vec![fc("tests/SPEC-H65_T01_test.rs", ChangeStatus::Added, 30, 0)];
    let a = classify(&changes, &[]);
    assert_class(&a, RiskClass::Low, "SPEC test pattern additive");
}

#[test]
fn py_test_pattern() {
    let changes = vec![fc("tests/test_module.py", ChangeStatus::Added, 20, 0)];
    let a = classify(&changes, &[]);
    assert_class(&a, RiskClass::Low, "py test_ pattern additive");
}

#[test]
fn ts_test_pattern() {
    let changes = vec![fc("src/module.test.ts", ChangeStatus::Added, 25, 0)];
    let a = classify(&changes, &[]);
    assert_class(&a, RiskClass::Low, "ts .test.ts pattern additive");
}

#[test]
fn ts_spec_pattern() {
    let changes = vec![fc("src/module.spec.ts", ChangeStatus::Added, 25, 0)];
    let a = classify(&changes, &[]);
    assert_class(&a, RiskClass::Low, "ts .spec.ts pattern additive");
}

#[test]
fn exs_test_pattern() {
    let changes = vec![fc("test/my_test.exs", ChangeStatus::Added, 15, 0)];
    let a = classify(&changes, &[]);
    assert_class(&a, RiskClass::Low, "exs test pattern additive");
}

#[test]
fn risk_class_ordering() {
    assert!(RiskClass::Low < RiskClass::Medium);
    assert!(RiskClass::Medium < RiskClass::High);
    assert!(RiskClass::High < RiskClass::Critical);
    assert!(RiskClass::Low < RiskClass::Critical);
}

#[test]
fn risk_class_as_str() {
    assert_eq!(RiskClass::Low.as_str(), "low");
    assert_eq!(RiskClass::Medium.as_str(), "medium");
    assert_eq!(RiskClass::High.as_str(), "high");
    assert_eq!(RiskClass::Critical.as_str(), "critical");
}
