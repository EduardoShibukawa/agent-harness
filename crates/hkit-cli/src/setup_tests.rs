use super::*;
use std::path::PathBuf;

fn temp_repo(tag: &str) -> PathBuf {
    let dir = std::env::temp_dir().join(format!("hkit-setup-{tag}-{}", std::process::id()));
    let _ = fs::remove_dir_all(&dir);
    let _ = fs::create_dir_all(&dir);
    dir
}

fn answers(repo: &Path) -> SetupArgs {
    SetupArgs {
        repo: repo.to_path_buf(),
        intent: Some("Add setup planning".into()),
        stacks: vec!["rust".into()],
        verify_commands: vec!["cargo test".into()],
        protected_paths: vec!["alti".into()],
        model_tier: Some("frontier".into()),
        autonomy: Some("pr".into()),
        references: vec!["docs/INDEX.md".into()],
        non_goals: vec!["No core edits".into()],
        apply: false,
        force: false,
        layout: SetupLayout::Legacy,
        app: None,
    }
}

// SPEC-H59:AC-1
// SPEC-H59:AC-6
#[test]
fn test_plan_records_profile_tier_intent_and_craft() {
    let repo = temp_repo("plan");
    let built = build_plan(&answers(&repo));
    assert!(built.is_ok(), "plan should validate");
    if let Ok(plan) = built {
        let parsed = parse_harness_config(&plan.text);
        assert!(parsed.is_ok(), "plan must be valid config");
        if let Ok(cfg) = parsed {
            let profile = (cfg.profile.as_deref(), cfg.model_tier.as_deref());
            assert_eq!(profile, (Some("frontier"), Some("frontier")));
            assert_eq!(cfg.intent.as_deref(), Some("Add setup planning"));
            assert_eq!(cfg.references, ["docs/INDEX.md"]);
            assert_eq!(cfg.non_goals, ["No core edits"]);
            assert_eq!(cfg.protected_paths, ["alti"]);
            assert_eq!(cfg.verify_rules[0].run, ["cargo test"]);
        }
    }
}

#[test]
fn test_tier_resolution_table_falls_back_to_local() {
    let repo = temp_repo("tier");
    let cases = [
        (None, "local"),
        (Some("unknown"), "local"),
        (Some("frontier"), "frontier"),
        (Some("middle"), "middle"),
    ];
    for (tier, expected) in cases {
        let mut input = answers(&repo);
        input.model_tier = tier.map(str::to_string);
        let built = build_plan(&input);
        assert!(built.is_ok(), "plan should validate");
        if let Ok(plan) = built {
            assert_eq!(plan.profile, expected);
        }
    }
}

#[test]
fn test_plan_writes_nothing_until_apply() {
    let repo = temp_repo("apply");
    let mut input = answers(&repo);
    assert_eq!(run_setup(&input), 0);
    assert!(!repo.join("harness.yaml").exists(), "plan must not write");
    input.apply = true;
    assert_eq!(run_setup(&input), 0);
    let text = fs::read_to_string(repo.join("harness.yaml"));
    assert!(text.is_ok(), "apply must write");
    if let Ok(text) = text {
        let profile = parse_harness_config(&text)
            .ok()
            .map(|cfg| cfg.resolved_profile());
        assert_eq!(profile, Some("frontier"));
    }
}

#[test]
fn test_invalid_input_fails_closed_and_refuses_overwrite() {
    let repo = temp_repo("failclosed");
    let mut input = answers(&repo);
    input.apply = true;
    input.stacks = vec!["Bad Name".into()];
    assert_eq!(run_setup(&input), 1);
    assert!(!repo.join("harness.yaml").exists(), "no write on invalid");
    let _ = fs::write(repo.join("harness.yaml"), "keep\n");
    input.stacks = vec!["rust".into()];
    assert_eq!(run_setup(&input), 1);
    assert_eq!(
        fs::read_to_string(repo.join("harness.yaml"))
            .ok()
            .as_deref(),
        Some("keep\n")
    );
}

/// AC-7: one core, artisanal craft per repo, no frozen preset and no core writes.
// SPEC-H59:AC-7
#[test]
fn test_ac7_same_core_composes_different_craft_per_repo() {
    let rust_repo = temp_repo("ac7-rust");
    let python_repo = temp_repo("ac7-python");
    let mut rust = answers(&rust_repo);
    rust.apply = true;
    let mut python = answers(&python_repo);
    python.apply = true;
    python.stacks = vec!["python".into(), "typescript".into()];
    python.verify_commands = vec!["uv run pytest -q".into()];
    python.protected_paths = vec!["data".into()];
    python.references = vec!["docs/python.md".into()];
    python.model_tier = Some("middle".into());
    assert_eq!(run_setup(&rust), 0);
    assert_eq!(run_setup(&python), 0);

    let read_config = |repo: &Path| {
        fs::read_to_string(repo.join("harness.yaml"))
            .ok()
            .and_then(|text| parse_harness_config(&text).ok())
    };
    let rust_cfg = read_config(&rust_repo);
    let python_cfg = read_config(&python_repo);
    assert!(
        rust_cfg.is_some() && python_cfg.is_some(),
        "both repos must produce a valid harness through the same core"
    );
    if let (Some(rust_cfg), Some(python_cfg)) = (rust_cfg, python_cfg) {
        let expected_python = Some(vec!["python".to_string(), "typescript".to_string()]);
        assert_eq!(rust_cfg.stacks, Some(vec!["rust".to_string()]));
        assert_eq!(python_cfg.stacks, expected_python);
        assert_ne!(rust_cfg.references, python_cfg.references);
        assert_ne!(rust_cfg.project_name, python_cfg.project_name);
        assert_eq!(rust_cfg.resolved_profile(), "frontier");
        assert_eq!(python_cfg.resolved_profile(), "middle");
    }
    for repo in [&rust_repo, &python_repo] {
        assert!(!repo.join("crates").exists(), "setup must not modify core");
        assert!(!repo.join("schemas").exists(), "setup must not modify core");
    }
}

/// SPEC-H72:AC-6 — the default layout keeps writing `harness.yaml` only.
// SPEC-H72:AC-6
#[test]
fn test_default_layout_still_writes_harness_yaml() {
    let repo = temp_repo("layout-legacy");
    let mut input = answers(&repo);
    let built = build_plan(&input);
    assert!(built.is_ok(), "legacy plan must validate");
    if let Ok(plan) = built {
        assert!(
            plan.path.ends_with("harness.yaml"),
            "{}",
            plan.path.display()
        );
        let line = file_line(&plan);
        assert!(line.contains("harness.yaml"), "{line}");
    }
    assert_eq!(run_setup(&input), 0);
    assert!(!repo.join(".harness").exists(), "plan must not write");
    input.apply = true;
    assert_eq!(run_setup(&input), 0);
    assert!(
        !repo.join(".harness").exists(),
        "legacy apply must not touch .harness/"
    );
    let text = fs::read_to_string(repo.join("harness.yaml"));
    assert!(text.is_ok(), "legacy apply must write harness.yaml");
    if let Ok(text) = text {
        let profile = parse_harness_config(&text)
            .ok()
            .map(|cfg| cfg.resolved_profile());
        assert_eq!(profile, Some("frontier"));
    }
}

/// SPEC-H72:AC-6 — `--layout dot-harness` plans and writes `.harness/config.yaml`.
// SPEC-H72:AC-6
#[test]
fn test_dot_harness_plan_and_apply_write_root_config_that_parses() {
    let repo = temp_repo("layout-dot-root");
    let mut input = answers(&repo);
    input.layout = SetupLayout::DotHarness;
    let built = build_plan(&input);
    assert!(built.is_ok(), "dot-harness plan must validate");
    if let Ok(plan) = built {
        assert!(
            plan.path.ends_with(".harness/config.yaml"),
            "{}",
            plan.path.display()
        );
        let line = file_line(&plan);
        assert!(line.contains(".harness/config.yaml"), "{line}");
        assert!(line.contains("create"), "{line}");
    }
    assert_eq!(run_setup(&input), 0);
    assert!(!repo.join(".harness").exists(), "plan must not write");
    input.apply = true;
    assert_eq!(run_setup(&input), 0);
    let path = repo.join(".harness").join("config.yaml");
    assert!(path.is_file(), "apply must write .harness/config.yaml");
    assert!(
        !repo.join("harness.yaml").exists(),
        "dot-harness must not write harness.yaml"
    );
    let text = fs::read_to_string(&path);
    assert!(text.is_ok(), "written config must be readable");
    if let Ok(text) = text {
        let cfg = parse_harness_config(&text);
        assert!(cfg.is_ok(), "written .harness/config.yaml must parse");
        if let Ok(cfg) = cfg {
            assert_eq!(cfg.resolved_profile(), "frontier");
            assert_eq!(cfg.intent.as_deref(), Some("Add setup planning"));
        }
    }
    // the exists/--force gate applies to the dot-harness path
    let mut again = answers(&repo);
    again.layout = SetupLayout::DotHarness;
    again.apply = true;
    assert_eq!(run_setup(&again), 1, "existing config must need --force");
}

/// SPEC-H72:AC-6 — `--app data-ml` writes `.harness/data-ml/config.yaml`.
// SPEC-H72:AC-6
#[test]
fn test_dot_harness_app_writes_per_app_config_that_parses() {
    let repo = temp_repo("layout-dot-app");
    let mut input = answers(&repo);
    input.layout = SetupLayout::DotHarness;
    input.app = Some("data-ml".into());
    let built = build_plan(&input);
    assert!(built.is_ok(), "app plan must validate");
    if let Ok(plan) = built {
        assert!(
            plan.path.ends_with(".harness/data-ml/config.yaml"),
            "{}",
            plan.path.display()
        );
        let line = file_line(&plan);
        assert!(line.contains(".harness/data-ml/config.yaml"), "{line}");
    }
    input.apply = true;
    assert_eq!(run_setup(&input), 0);
    let path = repo.join(".harness").join("data-ml").join("config.yaml");
    assert!(path.is_file(), "apply must write the per-app config");
    assert!(
        !repo.join(".harness").join("config.yaml").exists(),
        "app setup must not write the root config"
    );
    let text = fs::read_to_string(&path);
    assert!(text.is_ok(), "per-app config must be readable");
    if let Ok(text) = text {
        let cfg = parse_harness_config(&text);
        assert!(cfg.is_ok(), "written per-app config must parse");
        if let Ok(cfg) = cfg {
            assert_eq!(cfg.resolved_profile(), "frontier");
        }
    }
}

/// SPEC-H72:AC-6 — `--app` is fail-closed and never escapes `.harness/`.
#[test]
fn test_app_flag_is_fail_closed_and_scoped_to_dot_harness() {
    let repo = temp_repo("app-guard");
    let mut input = answers(&repo);
    input.app = Some("data-ml".into());
    assert!(
        build_plan(&input).is_err(),
        "--app without dot-harness must fail closed"
    );
    input.layout = SetupLayout::DotHarness;
    for bad in ["../escape", "/etc", ".", "a/../../b", "sub/.."] {
        let mut attempt = answers(&repo);
        attempt.layout = SetupLayout::DotHarness;
        attempt.app = Some(bad.to_string());
        assert!(
            build_plan(&attempt).is_err(),
            "app path '{bad}' must fail closed"
        );
    }
    let mut blank = answers(&repo);
    blank.layout = SetupLayout::DotHarness;
    blank.app = Some("   ".to_string());
    let built = build_plan(&blank);
    assert!(built.is_ok(), "blank --app falls back to the root config");
    if let Ok(plan) = built {
        assert!(plan.path.ends_with(".harness/config.yaml"));
    }
    assert_eq!(run_setup(&input), 0, "valid app plan must not write");
    assert!(!repo.join(".harness").exists(), "plan must not write");
    input.apply = true;
    assert_eq!(run_setup(&input), 0);
    assert!(
        !repo.join(".harness").join("escape").exists(),
        "setup must never write outside .harness/"
    );
}

/// AC-7: per-repo craft is replaceable, so stale rules never freeze.
#[test]
fn test_ac7_stale_craft_is_removed_on_force_reapply() {
    let repo = temp_repo("ac7-stale");
    let mut first = answers(&repo);
    first.apply = true;
    first.references = vec!["docs/first.md".into()];
    first.non_goals = vec!["First goal".into()];
    assert_eq!(run_setup(&first), 0);
    let mut second = answers(&repo);
    second.apply = true;
    second.force = true;
    second.intent = Some("Second intent".into());
    second.references = Vec::new();
    second.non_goals = Vec::new();
    assert_eq!(run_setup(&second), 0);
    let text = fs::read_to_string(repo.join("harness.yaml")).ok();
    let cfg = text
        .as_deref()
        .and_then(|raw| parse_harness_config(raw).ok());
    assert!(cfg.is_some(), "rewritten harness must stay valid");
    if let Some(cfg) = cfg {
        assert_eq!(cfg.intent.as_deref(), Some("Second intent"));
        assert!(cfg.references.is_empty(), "stale references must be gone");
        assert!(cfg.non_goals.is_empty(), "stale non-goals must be gone");
        assert!(!text.as_deref().unwrap_or("").contains("docs/first.md"));
    }
}
