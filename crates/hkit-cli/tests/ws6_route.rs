//! Binary-level acceptance tests for `hkit route` (WS6).
//!
//! These exercise the exact CLI spellings from the spec, including the
//! underscore aliases (`--free_only`, `--cloud_free`, `--discovered_json`),
//! through the compiled `hkit` binary rather than internal crate APIs.

#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]

use serde_json::{json, Value};
use std::fs;
use std::path::PathBuf;
use std::process::Command;

fn temp_repo(tag: &str, discovered: &Value) -> PathBuf {
    let dir = std::env::temp_dir().join(format!("hkit-ws6-{tag}-{}", std::process::id()));
    let _ = fs::remove_dir_all(&dir);
    fs::create_dir_all(&dir).expect("temp repo");
    fs::write(
        dir.join("harness.yaml"),
        "version: 1\nproject_name: ws6\nstacks: [rust]\nrouting_overrides:\n  pool_models:\n    bulk_coder: cent-ai/qwen3:8b-flash-free\n",
    )
    .expect("harness.yaml");
    fs::write(
        dir.join("discovered.json"),
        serde_json::to_string_pretty(discovered).expect("serialize discovered"),
    )
    .expect("discovered.json");
    dir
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

fn route(repo: &PathBuf, extra: &[&str]) -> Value {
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
        .expect("spawn hkit");
    let stdout = String::from_utf8_lossy(&output.stdout);
    assert!(
        output.status.success(),
        "hkit route failed: {stdout}\n{}",
        String::from_utf8_lossy(&output.stderr)
    );
    serde_json::from_str(&stdout).unwrap_or_else(|e| panic!("invalid route JSON: {e}\n{stdout}"))
}

#[test]
fn ws6_exact_acceptance_command_returns_centai_8b_flash_free() {
    let repo = temp_repo("accept", &discovered_fixture());
    let result = route(&repo, &["--free_only", "--cloud_free"]);
    assert_eq!(result["pool"], "bulk_coder");
    assert_eq!(result["primary"], "cent-ai/qwen3:8b-flash-free");
    assert_eq!(result["primary_provider"], "cent-ai");
    assert_eq!(result["primary_runtime"], "centai");
    let _ = fs::remove_dir_all(&repo);
}

#[test]
fn ws6_free_only_alias_also_works() {
    let repo = temp_repo("alias", &discovered_fixture());
    let result = route(&repo, &["--free-only", "--cloud-free"]);
    assert_eq!(result["primary"], "cent-ai/qwen3:8b-flash-free");
    let _ = fs::remove_dir_all(&repo);
}

#[test]
fn ws6_discovered_json_includes_cloud_providers() {
    let repo = temp_repo("discovered", &discovered_fixture());
    let result = route(&repo, &["--free_only", "--cloud_free"]);
    let reasons = result["reason"].as_str().unwrap_or_default();
    assert!(reasons.contains("cent-ai/qwen3:8b-flash-free"), "{reasons}");
    assert!(result["candidates_considered"].as_u64().unwrap_or(0) >= 2);
    let _ = fs::remove_dir_all(&repo);
}
