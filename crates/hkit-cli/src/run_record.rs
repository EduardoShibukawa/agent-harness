//! Run record writer: produces one valid `run_record/1` JSON per run (SPEC-H81 AC-1..AC-4).
//!
//! Deterministic core: cost auto-calculation reads `data-ml/model_pricing.json` from the repo
//! so the calculation never depends on a remote call.

#![forbid(unsafe_code)]
#![deny(clippy::unwrap_used, clippy::expect_used, clippy::panic)]

use serde::Serialize;
use serde_json::Value;
use std::fs;
use std::path::{Path, PathBuf};
use std::process::Command;
use std::time::SystemTime;
use std::time::UNIX_EPOCH;

use crate::util::{format_utc_iso, git_head_sha};

#[derive(Debug, Clone, Serialize)]
struct CostBlock {
    tokens_in: i64,
    tokens_out: i64,
    cached_tokens: i64,
    reasoning_tokens: i64,
    usd: f64,
    latency_s: f64,
}

#[derive(Debug, Clone, Serialize)]
struct AcceptanceBlock {
    command: String,
    exit_code: i32,
    sha256: String,
}

#[derive(Debug, Clone, Serialize)]
struct ArtifactBlock {
    path: String,
    sha256: String,
}

#[derive(Debug, Clone, Serialize)]
struct RunRecord {
    schema_version: String,
    record_id: String,
    repo: String,
    sha: String,
    workflow: String,
    attempt: i64,
    agent: String,
    provider: String,
    model: String,
    started_at: String,
    finished_at: String,
    cost: CostBlock,
    acceptance: AcceptanceBlock,
    verdict: String,
    artifacts: Vec<ArtifactBlock>,
    parent_record_id: Option<String>,
    retry_count: i64,
}

pub struct RunRecordArgs {
    pub repo: PathBuf,
    pub acceptance: String,
    pub attempt: i64,
    pub provider: String,
    pub model: String,
    pub tokens_in: i64,
    pub tokens_out: i64,
    pub cached_tokens: i64,
    pub reasoning_tokens: i64,
    pub usd: f64,
    pub latency: f64,
    pub out: Option<PathBuf>,
    pub compare: Option<PathBuf>,
    pub parent: Option<String>,
    pub retry_count: i64,
}

fn sha256_text(text: &str) -> String {
    // Use shasum (standard on macOS/Linux) to avoid adding a sha2 dependency.
    let output = Command::new("sh")
        .arg("-c")
        .arg("printf '%s' \"$1\" | shasum -a 256 | cut -d' ' -f1")
        .arg("sh")
        .arg(text)
        .output();
    match output {
        Ok(o) => String::from_utf8_lossy(&o.stdout).trim().to_string(),
        Err(_) => String::new(),
    }
}

fn sha256_file(path: &Path) -> Option<String> {
    let output = Command::new("shasum")
        .arg("-a")
        .arg("256")
        .arg(path)
        .output()
        .ok()?;
    let stdout = String::from_utf8_lossy(&output.stdout);
    let hash = stdout.split_whitespace().next()?;
    if hash.len() == 64 {
        Some(hash.to_string())
    } else {
        None
    }
}

fn auto_cost(
    repo: &Path,
    model: &str,
    tokens_in: i64,
    tokens_out: i64,
    cached_tokens: i64,
    reasoning_tokens: i64,
) -> f64 {
    if model == "none" || model.is_empty() {
        return 0.0;
    }
    let pricing_path = repo.join("data-ml").join("model_pricing.json");
    let raw = match fs::read_to_string(&pricing_path) {
        Ok(r) => r,
        Err(_) => return 0.0,
    };
    let parsed: Value = match serde_json::from_str(&raw) {
        Ok(v) => v,
        Err(_) => return 0.0,
    };
    let models = match parsed.get("models").and_then(|m| m.as_object()) {
        Some(m) => m,
        None => return 0.0,
    };
    let p = match models.get(model) {
        Some(p) => p,
        None => return 0.0,
    };
    let input_per_1m = p
        .get("input_per_1m")
        .and_then(|v| v.as_f64())
        .unwrap_or(0.0);
    let output_per_1m = p
        .get("output_per_1m")
        .and_then(|v| v.as_f64())
        .unwrap_or(0.0);
    let cached_input_per_1m = p
        .get("cached_input_per_1m")
        .and_then(|v| v.as_f64())
        .unwrap_or(0.0);
    let reasoning_per_1m = p
        .get("reasoning_per_1m")
        .and_then(|v| v.as_f64())
        .unwrap_or(output_per_1m);
    let non_cached = (tokens_in - cached_tokens).max(0);
    let usd = (non_cached as f64) * input_per_1m / 1_000_000.0
        + (cached_tokens as f64) * cached_input_per_1m / 1_000_000.0
        + (tokens_out as f64) * output_per_1m / 1_000_000.0
        + (reasoning_tokens as f64) * reasoning_per_1m / 1_000_000.0;
    (usd * 1_000_000.0).round() / 1_000_000.0
}

fn run_acceptance(repo: &Path, command: &str) -> (i32, String) {
    let started = SystemTime::now();
    let output = Command::new("sh")
        .arg("-c")
        .arg(command)
        .current_dir(repo)
        .output();
    let _ = started;
    match output {
        Ok(o) => {
            let code = o.status.code().unwrap_or(-1);
            let mut combined = String::from_utf8_lossy(&o.stdout).to_string();
            combined.push_str(&String::from_utf8_lossy(&o.stderr));
            (code, combined)
        }
        Err(e) => (-1, format!("exec error: {e}")),
    }
}

fn now_iso() -> String {
    let epoch = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|d| d.as_secs())
        .unwrap_or(0);
    format_utc_iso(epoch)
}

pub fn run_run_record(args: RunRecordArgs) -> u8 {
    let repo = args.repo.clone();
    let sha = git_head_sha(&repo);

    let started_at = now_iso();
    let (exit_code, output) = run_acceptance(&repo, &args.acceptance);
    let finished_at = now_iso();

    let verdict = if exit_code == 0 { "pass" } else { "fail" };

    // cost
    let mut usd = args.usd;
    if usd == 0.0 && args.model != "none" && (args.tokens_in > 0 || args.tokens_out > 0) {
        usd = auto_cost(
            &repo,
            &args.model,
            args.tokens_in,
            args.tokens_out,
            args.cached_tokens,
            args.reasoning_tokens,
        );
    }

    // artifacts
    let mut artifacts = Vec::new();
    for rel in ["Cargo.toml", "AGENTS.md"] {
        let p = repo.join(rel);
        if p.is_file() {
            if let Some(hash) = sha256_file(&p) {
                artifacts.push(ArtifactBlock {
                    path: rel.to_string(),
                    sha256: hash,
                });
            }
        }
    }

    let record_id = format!("run-{}-{}", &sha[..sha.len().min(12)], args.attempt);

    let record = RunRecord {
        schema_version: "run_record/1".to_string(),
        record_id: record_id.clone(),
        repo: repo
            .file_name()
            .map(|n| n.to_string_lossy().to_string())
            .unwrap_or_else(|| ".".to_string()),
        sha: sha.clone(),
        workflow: "local".to_string(),
        attempt: args.attempt,
        agent: "hkit".to_string(),
        provider: args.provider.clone(),
        model: args.model.clone(),
        started_at,
        finished_at,
        cost: CostBlock {
            tokens_in: args.tokens_in,
            tokens_out: args.tokens_out,
            cached_tokens: args.cached_tokens,
            reasoning_tokens: args.reasoning_tokens,
            usd,
            latency_s: args.latency,
        },
        acceptance: AcceptanceBlock {
            command: args.acceptance.clone(),
            exit_code,
            sha256: sha256_text(&output),
        },
        verdict: verdict.to_string(),
        artifacts,
        parent_record_id: args.parent.clone(),
        retry_count: args.retry_count,
    };

    let json_str = match serde_json::to_string_pretty(&record) {
        Ok(s) => s,
        Err(e) => {
            eprintln!("FAIL [run-record] serialize error: {e}");
            return 1;
        }
    };

    // compare mode
    if let Some(compare_path) = &args.compare {
        let baseline_raw = match fs::read_to_string(compare_path) {
            Ok(r) => r,
            Err(e) => {
                eprintln!("FAIL [run-record] cannot read baseline: {e}");
                return 1;
            }
        };
        let baseline: Value = match serde_json::from_str(&baseline_raw) {
            Ok(v) => v,
            Err(e) => {
                eprintln!("FAIL [run-record] invalid baseline JSON: {e}");
                return 1;
            }
        };
        let baseline_verdict = baseline
            .get("verdict")
            .and_then(|v| v.as_str())
            .unwrap_or("");
        let baseline_exit = baseline
            .get("acceptance")
            .and_then(|a| a.get("exit_code"))
            .and_then(|v| v.as_i64())
            .unwrap_or(-1);
        let result = if verdict == "pass" && baseline_verdict != "pass" {
            "IMPROVED"
        } else if verdict != "pass" && baseline_verdict == "pass" {
            "REGRESSED"
        } else if exit_code == baseline_exit as i32 {
            "UNCHANGED"
        } else {
            "CHANGED"
        };
        println!("counterfactual: {result} (baseline={baseline_verdict}, current={verdict})");
    }

    // determine output path
    let out_path = match &args.out {
        Some(p) => p.clone(),
        None => {
            let dir = repo.join(".storage").join("evidence");
            let _ = fs::create_dir_all(&dir);
            dir.join(format!("{record_id}.json"))
        }
    };

    if let Some(parent) = out_path.parent() {
        let _ = fs::create_dir_all(parent);
    }

    if let Err(e) = fs::write(&out_path, format!("{json_str}\n")) {
        eprintln!("FAIL [run-record] write error: {e}");
        return 1;
    }

    println!("{json_str}");
    println!("\n# written to {}", out_path.display());
    0
}
