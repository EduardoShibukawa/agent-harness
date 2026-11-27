//! SPEC-H20 acceptance tests for `hkit curate`: project-scoped medallion
//! refresh, file-backed Gold hotspots, and the budgeted line ceiling.
//! No test here runs `uv` or reads real Bronze.

use super::*;

/// Run the digest with a no-tool PATH so neither `uv` nor an installed
/// `hkit-medallion` can spawn. Mirrors
/// `test_refresh_medallion_reports_existing_gold_without_data_ml`.
fn digest_hotspots_without_data_ml(repo: &Path) -> Value {
    let _guard = crate::tests::ENV_LOCK
        .lock()
        .unwrap_or_else(|e| e.into_inner());
    let old_path = std::env::var_os("PATH");
    let old_dml = std::env::var_os("HKIT_DATA_ML_DIR");
    std::env::set_var("PATH", "/usr/bin:/bin");
    std::env::remove_var("HKIT_DATA_ML_DIR");
    let code = run_curate_digest(repo);
    match old_path {
        Some(v) => std::env::set_var("PATH", v),
        None => std::env::remove_var("PATH"),
    }
    match old_dml {
        Some(v) => std::env::set_var("HKIT_DATA_ML_DIR", v),
        None => std::env::remove_var("HKIT_DATA_ML_DIR"),
    }
    drop(_guard);
    assert_eq!(code, 0);
    let raw = fs::read_to_string(repo.join(".storage/curator_hotspots.json")).unwrap_or_default();
    serde_json::from_str(&raw).unwrap_or(Value::Null)
}

// SPEC-H24:AC-1
#[test]
fn data_ml_dir_without_source_returns_none() {
    let dir = std::env::temp_dir().join(format!("hkit-curate-no-dml-{}", std::process::id()));
    let _ = fs::remove_dir_all(&dir);
    let _ = fs::create_dir_all(&dir);
    let _guard = crate::tests::ENV_LOCK
        .lock()
        .unwrap_or_else(|e| e.into_inner());
    let old = std::env::var_os("HKIT_DATA_ML_DIR");
    std::env::remove_var("HKIT_DATA_ML_DIR");
    assert_eq!(crate::data_ml_dir(&dir), None);
    match old {
        Some(v) => std::env::set_var("HKIT_DATA_ML_DIR", v),
        None => std::env::remove_var("HKIT_DATA_ML_DIR"),
    }
    drop(_guard);
    let _ = fs::remove_dir_all(&dir);
}

// SPEC-H24:AC-1
#[test]
fn refresh_medallion_uses_installed_hkit_medallion() {
    let dir = std::env::temp_dir().join(format!("hkit-curate-installed-{}", std::process::id()));
    let bin_dir = dir.join("bin");
    let _ = fs::remove_dir_all(&dir);
    let _ = fs::create_dir_all(&bin_dir);
    let _ = fs::write(dir.join("harness.yaml"), "project_name: installed-proj\n");
    let fake = bin_dir.join("hkit-medallion");
    let argv_file = dir.join("argv.txt");
    let script = format!(
        "#!/bin/sh\nprintf '%s\\n' \"$@\" > \"{}\"\n",
        argv_file.display()
    );
    let _ = fs::write(&fake, script);
    use std::os::unix::fs::PermissionsExt;
    let _ = fs::set_permissions(&fake, fs::Permissions::from_mode(0o755));

    let _guard = crate::tests::ENV_LOCK
        .lock()
        .unwrap_or_else(|e| e.into_inner());
    let old_data = std::env::var_os("HKIT_DATA_ML_DIR");
    let old_path = std::env::var_os("PATH");
    std::env::remove_var("HKIT_DATA_ML_DIR");
    std::env::set_var("PATH", format!("{}:/usr/bin:/bin", bin_dir.display()));
    let status = refresh_medallion(&dir, "installed-proj");
    match old_data {
        Some(v) => std::env::set_var("HKIT_DATA_ML_DIR", v),
        None => std::env::remove_var("HKIT_DATA_ML_DIR"),
    }
    match old_path {
        Some(v) => std::env::set_var("PATH", v),
        None => std::env::remove_var("PATH"),
    }
    drop(_guard);

    assert_eq!(status, "refreshed");
    let recorded = fs::read_to_string(&argv_file).unwrap_or_default();
    let argv: Vec<&str> = recorded.lines().collect();
    assert_eq!(&argv[..2], &["run", "--project-name"], "argv: {argv:?}");
    let _ = fs::remove_dir_all(&dir);
}

fn hotspot_rows(doc: &Value) -> &[Value] {
    doc.get("hotspots")
        .and_then(Value::as_array)
        .map(Vec::as_slice)
        .unwrap_or(&[])
}

// SPEC-H20:AC-1
#[test]
fn medallion_refresh_filters_the_project() {
    let args = medallion_args("/r", "agent-harness");
    let name_pos = args.iter().position(|a| a == "--project-name").unwrap_or(0);
    let filter_pos = args
        .iter()
        .position(|a| a == "--project-filter")
        .unwrap_or(0);
    assert_eq!(
        args.get(name_pos).map(String::as_str),
        Some("--project-name")
    );
    assert_eq!(
        args.get(name_pos + 1).map(String::as_str),
        Some("agent-harness")
    );
    assert_eq!(
        args.get(filter_pos).map(String::as_str),
        Some("--project-filter")
    );
    assert_eq!(
        args.get(filter_pos + 1).map(String::as_str),
        Some("agent-harness")
    );
    assert_eq!(filter_pos, name_pos + 2);
}

// SPEC-H20:AC-2
#[test]
fn gold_hotspots_keep_only_existing_repo_source_files() {
    let dir = std::env::temp_dir().join(format!("hkit-curate-gold-files-{}", std::process::id()));
    let outside = std::env::temp_dir().join(format!("hkit-curate-outside-{}", std::process::id()));
    let _ = fs::remove_dir_all(&dir);
    let _ = fs::remove_dir_all(&outside);
    let gold = dir.join(".storage/medallion/gold");
    let _ = fs::create_dir_all(&gold);
    let _ = fs::create_dir_all(dir.join("src"));
    let _ = fs::create_dir_all(dir.join("pkg.py"));
    let _ = fs::create_dir_all(dir.join("docs"));
    let _ = fs::create_dir_all(&outside);
    let _ = fs::write(
        dir.join("src/lib.rs"),
        "pub fn alpha() {}\npub fn beta() {}\n",
    );
    let _ = fs::write(dir.join("docs/a.md"), "# doc\n");
    let _ = fs::write(outside.join("x.py"), "x = 1\n");
    let outside_abs = outside.join("x.py").to_string_lossy().to_string();
    let rows = format!(
        r#"{{"schema_version":"gold-projections/1","kind":"module_health_top","rows":[
            {{"module":"agy_session:antigravity","token_tax_index":120,"rework":12,"churn":7,"decision":"escalate"}},
            {{"module":"git_commit:git","token_tax_index":100,"rework":0,"churn":0,"decision":"escalate"}},
            {{"module":"{outside_abs}","token_tax_index":120,"rework":12,"churn":0,"decision":"escalate"}},
            {{"module":"../outside.py","token_tax_index":120,"rework":12,"churn":0,"decision":"escalate"}},
            {{"module":"docs/a.md","token_tax_index":120,"rework":12,"churn":0,"decision":"escalate"}},
            {{"module":"pkg.py","token_tax_index":120,"rework":12,"churn":0,"decision":"escalate"}},
            {{"module":"src/lib.rs","token_tax_index":120,"rework":12,"churn":7,"decision":"escalate"}}
        ]}}"#
    );
    let _ = fs::write(gold.join("module_health_top.json"), rows);

    let hotspots = load_module_health_hotspots(&dir, 750);
    assert_eq!(hotspots.len(), 1);
    assert_eq!(hotspots[0]["module"].as_str(), Some("src/lib.rs"));
    assert_eq!(hotspots[0]["pain_score"].as_u64(), Some(120));
    assert_eq!(hotspots[0]["rework_count"].as_u64(), Some(12));
    assert_eq!(hotspots[0]["churn"].as_u64(), Some(7));
    assert_eq!(hotspots[0]["gold_decision"].as_str(), Some("escalate"));
    assert_eq!(hotspots[0]["file_lines"].as_u64(), Some(2));
    assert_eq!(hotspots[0]["decision"].as_str(), Some("deny"));

    let _ = fs::remove_dir_all(&dir);
    let _ = fs::remove_dir_all(&outside);
}

// SPEC-H20:AC-2
#[test]
fn digest_falls_back_to_files_when_gold_has_only_session_rows() {
    let dir = std::env::temp_dir().join(format!("hkit-curate-session-gold-{}", std::process::id()));
    let _ = fs::remove_dir_all(&dir);
    let _ = fs::create_dir_all(dir.join("src"));
    let _ = fs::write(
        dir.join("harness.yaml"),
        "version: 1\nproject_name: h20proj\n",
    );
    let _ = fs::write(dir.join("src/lib.rs"), "pub fn alpha() {}\n");
    let project_gold = dir.join(".storage/medallion/projects/h20proj/gold");
    let _ = fs::create_dir_all(&project_gold);
    let _ = fs::write(
        project_gold.join("module_health_top.json"),
        r#"{"schema_version":"gold-projections/1","kind":"module_health_top","rows":[{"module":"agy_session:antigravity","token_tax_index":120,"rework":12,"churn":7,"decision":"escalate"}]}"#,
    );

    let doc = digest_hotspots_without_data_ml(&dir);
    let rows = hotspot_rows(&doc);
    assert!(!rows.is_empty());
    for h in rows {
        let module = h.get("module").and_then(Value::as_str).unwrap_or("");
        assert!(
            dir.join(module).is_file(),
            "hotspot is not a file: {module}"
        );
    }

    let _ = fs::remove_dir_all(&dir);
}

// SPEC-H20:AC-3
#[test]
fn digest_uses_the_budget_line_ceiling() {
    let big = std::env::temp_dir().join(format!("hkit-curate-budget-{}", std::process::id()));
    let tight = std::env::temp_dir().join(format!("hkit-curate-default-{}", std::process::id()));
    let _ = fs::remove_dir_all(&big);
    let _ = fs::remove_dir_all(&tight);
    let _ = fs::create_dir_all(big.join("src"));
    let _ = fs::create_dir_all(tight.join("src"));
    let _ = fs::write(
        big.join("harness.yaml"),
        "version: 1\nproject_name: h20proj\nslop_budget:\n  max_file_lines: 2000\n",
    );
    let many_lines = "x = 1\n".repeat(1891);
    let _ = fs::write(big.join("src/big.py"), &many_lines);
    let _ = fs::write(tight.join("src/big.rs"), "x\n".repeat(751));

    let big_doc = digest_hotspots_without_data_ml(&big);
    let big_rows = hotspot_rows(&big_doc);
    let big_entry = big_rows.iter().find(|h| {
        h.get("module")
            .and_then(Value::as_str)
            .is_some_and(|m| m.ends_with("src/big.py"))
    });
    assert!(big_entry.is_some());
    let big_entry = big_entry.unwrap_or(&Value::Null);
    assert_eq!(
        big_entry.get("rule_id").and_then(Value::as_str),
        Some("HG-CURATE-OK")
    );

    let tight_doc = digest_hotspots_without_data_ml(&tight);
    let tight_rows = hotspot_rows(&tight_doc);
    let tight_entry = tight_rows.iter().find(|h| {
        h.get("module")
            .and_then(Value::as_str)
            .is_some_and(|m| m.ends_with("src/big.rs"))
    });
    assert!(tight_entry.is_some());
    let tight_entry = tight_entry.unwrap_or(&Value::Null);
    assert_eq!(
        tight_entry.get("rule_id").and_then(Value::as_str),
        Some("HG-CURATE-HOTSPOT")
    );

    let _ = fs::remove_dir_all(&big);
    let _ = fs::remove_dir_all(&tight);
}
