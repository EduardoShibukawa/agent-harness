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
    }
}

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
