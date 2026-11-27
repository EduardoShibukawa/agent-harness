use super::*;

#[test]
fn gold_projections_parse_without_uv_on_path() {
    let dir = std::env::temp_dir().join(format!("hkit-route-gold-{}", std::process::id()));
    let _ = fs::remove_dir_all(&dir);
    let gold = dir.join(".storage/medallion/gold");
    let _ = fs::create_dir_all(&gold);
    let _ = fs::create_dir_all(dir.join("src"));
    let _ = fs::write(
        dir.join("src/lib.rs"),
        "pub fn alpha() {}\npub fn beta() {}\n",
    );
    let _ = fs::write(
        gold.join("routing_hit_rates.json"),
        r#"{"schema_version":"gold-projections/1","kind":"routing_hit_rates","rows":[{"model":"m1","agent":"a","pool":"bulk_coder","hit_rate_bps":7500,"total_sessions":4,"success_sessions":3,"failed_sessions":1},{"model":"m2","agent":"a","pool":"frontier_reasoner","hit_rate_bps":1234,"total_sessions":2,"success_sessions":2,"failed_sessions":0}]}"#,
    );
    // Pure Gold reads: no uv/python/git spawn, so this needs no uv on PATH.
    let rates = load_hit_rate_bps(&dir);
    assert_eq!(rates.get("m1").copied(), Some(7500));
    assert_eq!(rates.get("m2").copied(), Some(1234));

    let _ = fs::remove_dir_all(&dir);
}

// SPEC-H25:AC-7
#[test]
fn model_discovery_runs_opencode_standalone() {
    let _guard = crate::tests::ENV_LOCK
        .lock()
        .unwrap_or_else(|poisoned| poisoned.into_inner());
    let tag = format!("hkit-route-standalone-{}", std::process::id());
    let root = std::env::temp_dir().join(tag);
    let _ = fs::remove_dir_all(&root);
    let home = root.join("home");
    let repo = root.join("repo");
    let bin_dir = home.join(".opencode/bin");
    let _ = fs::create_dir_all(&bin_dir);
    let _ = fs::create_dir_all(&repo);

    let argv_file = home.join("argv.txt");
    let fake = bin_dir.join("opencode");
    let script = format!(
        "#!/bin/sh\nprintf '%s\\n' \"$@\" > \"{}\"\nprintf '%s\\n' 'cent-ai/probe-free'\n",
        argv_file.display()
    );
    let _ = fs::write(&fake, script);
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        let _ = fs::set_permissions(&fake, fs::Permissions::from_mode(0o755));
    }

    let saved_home = std::env::var("HOME").ok();
    std::env::set_var("HOME", &home);
    let models = discover_models_with_cache(&repo);
    match saved_home {
        Some(value) => std::env::set_var("HOME", value),
        None => std::env::remove_var("HOME"),
    }

    let argv = fs::read_to_string(&argv_file).unwrap_or_default();
    let rows: Vec<&str> = argv.lines().collect();
    assert_eq!(rows, vec!["--standalone", "models"]);
    assert!(models.iter().any(|m| m.slug == "cent-ai/probe-free"));

    let _ = fs::remove_dir_all(&root);
}
