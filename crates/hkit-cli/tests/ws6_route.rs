//! Binary-level acceptance tests for `hkit route` (WS6).
//!
//! These exercise the exact CLI spellings from the spec, including the
//! underscore aliases (`--free_only`, `--cloud_free`, `--discovered_json`),
//! through the compiled `hkit` binary rather than internal crate APIs.

use serde_json::{json, Value};
use std::fs;
use std::path::PathBuf;
use std::process::Command;

fn temp_repo(tag: &str, discovered: &Value) -> Result<PathBuf, String> {
    let dir = std::env::temp_dir().join(format!("hkit-ws6-{tag}-{}", std::process::id()));
    let _ = fs::remove_dir_all(&dir);
    fs::create_dir_all(&dir).map_err(|e| format!("temp repo: {e:?}"))?;
    fs::write(
        dir.join("harness.yaml"),
        "version: 1\nproject_name: ws6\nstacks: [rust]\nrouting_overrides:\n  pool_models:\n    bulk_coder: cent-ai/qwen3:8b-flash-free\n",
    )
    .map_err(|e| format!("harness.yaml: {e:?}"))?;
    let serialized = serde_json::to_string_pretty(discovered)
        .map_err(|e| format!("serialize discovered: {e:?}"))?;
    fs::write(dir.join("discovered.json"), serialized)
        .map_err(|e| format!("discovered.json: {e:?}"))?;
    Ok(dir)
}

fn discovered_fixture() -> Value {
    let model = |provider: &str, slug: &str, cost_tier: u8, runtime: &str| {
        json!({
            "provider": provider,
            "slug": slug,
            "available": true,
            "is_deprecated": false,
            "status_code": 200,
            "capability_tier": 1,
            "cost_tier": cost_tier,
            "context_window": 32768,
            "hit_rate_bps": null,
            "supports_vision": false,
            "runtime": runtime,
        })
    };
    json!([
        model("cent-ai", "cent-ai/qwen3:8b-flash-free", 0, "centai"),
        model("cent-ai", "cent-ai/qwen3:14b-free", 0, "centai"),
        model("deepseek", "deepseek/deepseek-chat", 1, "omp"),
        model("ollama", "ollama/qwen3.8:27b", 0, "ollama"),
    ])
}

fn route(repo: &PathBuf, extra: &[&str]) -> Result<Value, String> {
    let output = Command::new(env!("CARGO_BIN_EXE_hkit"))
        .arg("route")
        .arg("--pool")
        .arg("bulk-coder")
        .args(extra)
        .arg("--discovered_json")
        .arg(repo.join("discovered.json"))
        .arg("--repo")
        .arg(repo)
        .env("LLM_MODE", "deterministic")
        .output()
        .map_err(|e| format!("spawn hkit: {e:?}"))?;
    let stdout = String::from_utf8_lossy(&output.stdout);
    assert!(
        output.status.success(),
        "hkit route failed: {stdout}\n{}",
        String::from_utf8_lossy(&output.stderr)
    );
    serde_json::from_str(&stdout).map_err(|e| format!("invalid route JSON: {e}\n{stdout}"))
}

#[test]
fn ws6_exact_acceptance_command_returns_centai_8b_flash_free() -> Result<(), String> {
    let repo = temp_repo("accept", &discovered_fixture())?;
    let result = route(&repo, &["--free_only", "--cloud_free"])?;
    assert_eq!(result["pool"], "bulk_coder");
    assert_eq!(result["primary"], "cent-ai/qwen3:8b-flash-free");
    assert_eq!(result["primary_provider"], "cent-ai");
    assert_eq!(result["primary_runtime"], "centai");
    let _ = fs::remove_dir_all(&repo);
    Ok(())
}

#[test]
fn ws6_free_only_alias_also_works() -> Result<(), String> {
    let repo = temp_repo("alias", &discovered_fixture())?;
    let result = route(&repo, &["--free-only", "--cloud-free"])?;
    assert_eq!(result["primary"], "cent-ai/qwen3:8b-flash-free");
    let _ = fs::remove_dir_all(&repo);
    Ok(())
}

#[test]
fn ws6_discovered_json_includes_cloud_providers() -> Result<(), String> {
    let repo = temp_repo("discovered", &discovered_fixture())?;
    let result = route(&repo, &["--free_only", "--cloud_free"])?;
    let reasons = result["reason"].as_str().unwrap_or_default();
    assert!(reasons.contains("cent-ai/qwen3:8b-flash-free"), "{reasons}");
    assert!(result["candidates_considered"].as_u64().unwrap_or(0) >= 2);
    let _ = fs::remove_dir_all(&repo);
    Ok(())
}
