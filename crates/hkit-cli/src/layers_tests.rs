use super::*;

// SPEC-H13:AC-1
#[test]
fn ui_spec_reaches_verifier_args_only_with_a_ui_input() {
    use clap::Parser;

    #[derive(Parser)]
    struct VerifyArgs {
        #[command(flatten)]
        layers: LayerInputs,
    }

    fn parse(args: &[&str]) -> LayerInputs {
        let mut argv = vec!["hkit"];
        argv.extend_from_slice(args);
        let parsed = VerifyArgs::try_parse_from(argv);
        assert!(parsed.is_ok(), "argv must parse: {args:?}");
        match parsed {
            Ok(cli) => cli.layers,
            Err(_) => LayerInputs::default(),
        }
    }

    let cwd = Path::new("/workspace");
    let snapshot = cwd.join("s.json").to_string_lossy().into_owned();
    let spec = cwd.join("d.md").to_string_lossy().into_owned();

    let opts = parse(&["--ui-spec", "d.md"]);
    assert!(ui_verifier_args(&opts, cwd).is_none());

    let opts = parse(&["--ui-snapshot", "s.json"]);
    let args = ui_verifier_args(&opts, cwd);
    assert!(args.is_some());
    let Some(args) = args else { return };
    assert_eq!(args, vec!["--snapshot", snapshot.as_str()]);

    let opts = parse(&["--ui-snapshot", "s.json", "--ui-spec", "d.md"]);
    let args = ui_verifier_args(&opts, cwd);
    assert!(args.is_some());
    let Some(args) = args else { return };
    assert_eq!(
        args,
        vec!["--snapshot", snapshot.as_str(), "--spec", spec.as_str()]
    );
}

#[test]
fn data_runner_maps_verify_modules_and_honors_env_override() {
    let _guard = match crate::tests::ENV_LOCK.lock() {
        Ok(g) => g,
        Err(e) => e.into_inner(),
    };
    assert_eq!(
        verifier_tool_bin("hkit_data.verify_cli").as_deref(),
        Some("hkit-verify-cli")
    );
    assert_eq!(
        verifier_tool_bin("hkit_data.verify_etl").as_deref(),
        Some("hkit-verify-etl")
    );
    assert_eq!(verifier_tool_bin("hkit_data.medallion"), None);

    std::env::set_var("HKIT_DATA_PYTHON", "/custom/bin/python");
    let resolved = resolve_data_runner("hkit_data.verify_ui");
    std::env::remove_var("HKIT_DATA_PYTHON");
    let (bin, prefix) = resolved.unwrap_or_else(|| (String::new(), Vec::new()));
    assert_eq!(bin, "/custom/bin/python");
    assert_eq!(
        prefix,
        vec!["-m".to_string(), "hkit_data.verify_ui".to_string()]
    );
}

/// Git repo with a known vision horizon and one tracked doc at `doc`.
fn doc_repo(tag: &str, doc: &str, text: &str) -> PathBuf {
    let dir = env::temp_dir().join(format!("hkit-layers-{tag}-{}", std::process::id()));
    let _ = fs::remove_dir_all(&dir);
    let path = dir.join(doc);
    let _ = fs::create_dir_all(path.parent().unwrap_or(&dir));
    let _ = fs::write(dir.join("VISION_AND_MVP.md"), "| **V1** | first |\n");
    let _ = fs::write(&path, text);
    for args in [&["init", "-q"][..], &["add", "-A"]] {
        let (ok, log) = run_cmd_in(&dir, "git", args);
        assert!(ok, "git {args:?}: {log}");
    }
    dir
}

#[test]
fn ah_i013_s01_ac_1_app_task_briefs_adopt_the_contract_layer_into_all() {
    let brief = "docs/apps/x/tasks/T01.md";
    let dir = doc_repo("app-briefs", brief, "[gone](missing.md)\n");
    let (ok, log) = check_layers(&dir, LayerArg::All, &LayerInputs::default());
    assert!(!ok && log.contains("HG-DOC-LINK"), "got: {log}");

    let _ = fs::write(dir.join(brief), "[vision](../../../../VISION_AND_MVP.md)\n");
    let (ok, log) = check_layers(&dir, LayerArg::All, &LayerInputs::default());
    assert!(ok && log.is_empty(), "fixed link must pass, got: {log}");
    let _ = fs::remove_dir_all(&dir);
}

#[test]
fn ah_i013_s01_ac_2_repo_without_task_briefs_skips_the_contract_layer() {
    let dir = doc_repo(
        "no-briefs",
        "docs/apps/x/specs/s.md",
        "[gone](missing.md)\n",
    );
    let (ok, log) = check_layers(&dir, LayerArg::All, &LayerInputs::default());
    assert!(ok && log.is_empty(), "no briefs, no contract, got: {log}");
    let (ok, log) = check_layers(&dir, LayerArg::Contract, &LayerInputs::default());
    assert!(!ok && log.contains("HG-DOC-LINK"), "got: {log}");
    let _ = fs::remove_dir_all(&dir);
}
