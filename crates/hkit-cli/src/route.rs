//! Model routing, curation hotspots, Laya escalation, and CLI-local hook state.
#![forbid(unsafe_code)]
#![deny(clippy::unwrap_used, clippy::expect_used, clippy::panic)]
use crate::{
    canonical_repo, collect_changed_paths, collect_repo_source_files, now_epoch_secs, run_cmd_in,
};
use hkit_core::{
    classify_discovered_model, evaluate_curation_hotspot, evaluate_escalation_policy,
    evaluate_laya_escalation, select_model_route, DiscoveredModel, HookState, LayaWeights,
    ModelPool, SlopMetrics,
};
use serde::{Deserialize, Serialize};
use serde_json::Value;
use std::fs;
use std::path::{Path, PathBuf};

const ROUTE_CACHE_TTL_SECS: u64 = 300;
const ROUTE_CACHE_VERSION: u32 = 2;

/// Load session hook state from `.storage/hook_state.json`, defaulting safely.
fn load_hook_state(repo: &Path) -> HookState {
    let path = repo.join(".storage/hook_state.json");
    fs::read_to_string(path)
        .ok()
        .and_then(|s| serde_json::from_str::<HookState>(&s).ok())
        .unwrap_or_default()
}

#[derive(Serialize, Deserialize)]
struct RouteCache {
    #[serde(default)]
    cache_version: u32,
    epoch_secs: u64,
    models: Vec<DiscoveredModel>,
}

/// Load calibrated Laya weights from the gold layer, defaulting safely if absent.
fn load_laya_weights(repo: &Path) -> LayaWeights {
    let path = repo.join(".storage/medallion/gold/laya_weights.json");
    fs::read_to_string(path)
        .ok()
        .and_then(|s| serde_json::from_str::<LayaWeights>(&s).ok())
        .unwrap_or_default()
}

/// Load and validate every `packs/*.json` language pack; returns (valid, invalid) names.
fn load_language_packs(repo: &Path) -> (Vec<String>, Vec<String>) {
    let mut valid = Vec::new();
    let mut invalid = Vec::new();
    let mut paths: Vec<PathBuf> = fs::read_dir(repo.join("packs"))
        .map(|rd| {
            rd.flatten()
                .map(|e| e.path())
                .filter(|p| p.extension().and_then(|e| e.to_str()) == Some("json"))
                .collect()
        })
        .unwrap_or_default();
    paths.sort();
    for path in paths {
        let name = path
            .file_name()
            .and_then(|n| n.to_str())
            .unwrap_or("?")
            .to_string();
        let pack = fs::read_to_string(&path)
            .ok()
            .and_then(|s| serde_json::from_str::<hkit_core::LanguagePack>(&s).ok());
        match pack {
            Some(p)
                if hkit_core::validate_language_pack(&p).decision == hkit_core::Decision::Allow =>
            {
                valid.push(name)
            }
            _ => invalid.push(name),
        }
    }
    (valid, invalid)
}

/// Load per-model hit rates from the gold routing outcomes parquet, if present.
fn load_hit_rate_bps(repo: &Path) -> std::collections::HashMap<String, u16> {
    let repo_abs = canonical_repo(repo);
    let repo = repo_abs.as_path();
    let mut out = std::collections::HashMap::new();
    let parquet = repo.join(".storage/medallion/gold/routing_outcomes.parquet");
    if !parquet.exists() {
        return out;
    }
    let py_dir = if repo.join("data-ml/pyproject.toml").exists() {
        repo.join("data-ml")
    } else {
        repo.to_path_buf()
    };
    let parquet_literal = parquet
        .to_string_lossy()
        .replace('\\', "\\\\")
        .replace('\'', "\\'");
    let script = format!("import json, duckdb; c=duckdb.connect(); rows=c.execute(\"SELECT model_slug, MAX(hit_rate_bps) FROM read_parquet('{parquet_literal}') WHERE hit_rate_bps IS NOT NULL GROUP BY 1\").fetchall(); print(json.dumps([[s, int(v)] for s, v in rows if v is not None]))");
    let (ok, raw) = run_cmd_in(&py_dir, "uv", &["run", "python", "-c", &script]);
    if !ok {
        return out;
    }
    if let Some(Value::Array(entries)) = raw
        .lines()
        .rev()
        .find_map(|line| serde_json::from_str::<Value>(line.trim()).ok())
    {
        for entry in entries {
            if let (Some(slug), Some(rate)) = (
                entry.get(0).and_then(Value::as_str),
                entry.get(1).and_then(Value::as_u64),
            ) {
                if rate <= u64::from(u16::MAX) {
                    out.insert(slug.to_string(), rate as u16);
                }
            }
        }
    }
    out
}

/// Route to a model pool, optionally with Laya escalate-only analysis.
pub(crate) fn run_route(
    pool: ModelPool,
    failed_slugs: &[String],
    discovered_json: Option<&str>,
    repo: &Path,
    laya_escalate: bool,
) -> u8 {
    let repo_abs = canonical_repo(repo);
    let pool = if laya_escalate {
        let weights = load_laya_weights(&repo_abs);
        let state = load_hook_state(&repo_abs);
        let touches_critical = path_touches_security_or_schema(&collect_changed_paths(&repo_abs));
        let decision = evaluate_laya_escalation(
            pool,
            &weights,
            state.consecutive_failures,
            state.thrash_count,
            state.recent_denies,
            state.rework_count,
            touches_critical,
        );
        if decision.escalated {
            eprintln!(
                "laya escalate_only: {:?} -> {:?} (risk={}bps, threshold={}bps, fallback={})",
                decision.current_pool,
                decision.recommended_pool,
                decision.risk_score_bps,
                decision.escalate_threshold_bps,
                decision.fallback_triggered
            );
        }
        decision.recommended_pool
    } else {
        pool
    };
    let mut models = match discovered_json {
        Some(spec) => match load_discovered_from_spec(spec) {
            Ok(m) => m,
            Err(e) => {
                eprintln!("failed to load --discovered-json: {e}");
                return 2;
            }
        },
        None => discover_models_with_cache(&repo_abs),
    };
    for model in &mut models {
        if model.slug.to_ascii_lowercase().contains("hy4") {
            model.capability_tier = model.capability_tier.max(3);
        }
    }
    let hit_rates = load_hit_rate_bps(&repo_abs);
    if !hit_rates.is_empty() {
        for model in &mut models {
            if model.hit_rate_bps.is_none() {
                model.hit_rate_bps = hit_rates.get(&model.slug).copied();
            }
        }
    }
    match select_model_route(pool, &models, failed_slugs) {
        Ok(selection) => match serde_json::to_string_pretty(&selection) {
            Ok(json) => {
                println!("{json}");
                0
            }
            Err(e) => {
                eprintln!("serialization error: {e}");
                2
            }
        },
        Err(err) => {
            eprintln!("{err}");
            2
        }
    }
}

fn path_touches_security_or_schema(paths: &[String]) -> bool {
    paths.iter().any(|path| {
        let lower = path.to_ascii_lowercase();
        lower.contains("security")
            || lower.contains("schema")
            || lower.contains("auth")
            || lower.contains("credential")
            || lower.contains("secret")
            || lower.contains("migration")
            || lower.ends_with(".sql")
    })
}

/// Load module-health hotspots from the gold parquet, if present.
pub(crate) fn load_module_health_hotspots(repo: &Path) -> Vec<Value> {
    let repo_abs = canonical_repo(repo);
    let repo = repo_abs.as_path();
    let mut hotspots = Vec::new();
    let parquet = repo.join(".storage/medallion/gold/module_health.parquet");
    if !parquet.exists() {
        return hotspots;
    }
    let py_dir = if repo.join("data-ml/pyproject.toml").exists() {
        repo.join("data-ml")
    } else {
        repo.to_path_buf()
    };
    let parquet_literal = parquet
        .to_string_lossy()
        .replace('\\', "\\\\")
        .replace('\'', "\\'");
    let script = format!("import json, duckdb; c=duckdb.connect(); rows=c.execute(\"SELECT module_key, avg_pain_score, total_rework, token_tax_index FROM read_parquet('{parquet_literal}') ORDER BY token_tax_index DESC LIMIT 8\").fetchall(); print(json.dumps([[str(a), float(b or 0), int(c or 0), int(d or 0)] for a,b,c,d in rows]))");
    let (ok, raw) = run_cmd_in(&py_dir, "uv", &["run", "python", "-c", &script]);
    if !ok {
        return hotspots;
    }
    let Some(Value::Array(rows)) = raw
        .lines()
        .rev()
        .find_map(|line| serde_json::from_str::<Value>(line.trim()).ok())
    else {
        return hotspots;
    };
    for row in rows {
        let Some(module) = row.get(0).and_then(Value::as_str) else {
            continue;
        };
        let pain_score = row.get(1).and_then(Value::as_f64).unwrap_or(0.0).max(0.0) as u64;
        let rework_count = row.get(2).and_then(Value::as_u64).unwrap_or(0);
        let file_lines = if module.ends_with(".rs")
            || module.ends_with(".py")
            || module.ends_with(".ts")
            || module.ends_with(".tsx")
        {
            let candidate = if Path::new(module).is_absolute() {
                PathBuf::from(module)
            } else {
                repo.join(module)
            };
            fs::read_to_string(&candidate)
                .map(|s| s.lines().count() as u32)
                .unwrap_or(0)
        } else {
            0
        };
        let decision = evaluate_curation_hotspot(pain_score, rework_count, file_lines);
        hotspots.push(serde_json::json!({"module": module, "pain_score": pain_score, "rework_count": rework_count, "file_lines": file_lines, "decision": decision.decision, "rule_id": decision.rule_id, "reason": decision.reason}));
    }
    hotspots
}

fn file_line_hotspots(repo: &Path) -> Vec<Value> {
    let mut files: Vec<(String, u32)> = collect_repo_source_files(repo)
        .into_iter()
        .filter_map(|path| {
            fs::read_to_string(&path).ok().map(|src| {
                (
                    path.to_string_lossy().to_string(),
                    src.lines().count() as u32,
                )
            })
        })
        .collect();
    files.sort_by_key(|entry| std::cmp::Reverse(entry.1));
    files.truncate(5);
    files
        .into_iter()
        .map(|(path, lines)| {
            let decision = evaluate_curation_hotspot(0, 0, lines);
            serde_json::json!({"module": path, "pain_score": 0, "rework_count": 0, "file_lines": lines, "decision": decision.decision, "rule_id": decision.rule_id, "reason": decision.reason})
        })
        .collect()
}

/// Emit the curation report, including Laya calibration and language-pack status.
pub(crate) fn run_curate(repo: &Path, escalate_check: bool) -> u8 {
    let repo_abs = canonical_repo(repo);
    let slop_metrics: SlopMetrics = if repo_abs.join(".storage/slop-baseline.json").exists() {
        fs::read_to_string(repo_abs.join(".storage/slop-baseline.json"))
            .ok()
            .and_then(|s| serde_json::from_str::<SlopMetrics>(&s).ok())
            .unwrap_or_else(|| {
                crate::verify::collect_slop_metrics(
                    &repo_abs,
                    &crate::verify::load_active_packs(&repo_abs).unwrap_or_default(),
                )
            })
    } else {
        crate::verify::collect_slop_metrics(
            &repo_abs,
            &crate::verify::load_active_packs(&repo_abs).unwrap_or_default(),
        )
    };
    let state = load_hook_state(&repo_abs);
    let changed = collect_changed_paths(&repo_abs);
    let touches_security = path_touches_security_or_schema(&changed);
    let recommended_pool = evaluate_escalation_policy(
        ModelPool::BulkCoder,
        state.consecutive_failures,
        changed.len() as u32,
        touches_security,
    );
    let mut hotspots = load_module_health_hotspots(&repo_abs);
    hotspots.extend(file_line_hotspots(&repo_abs));
    let weights = load_laya_weights(&repo_abs);
    let laya_decision = evaluate_laya_escalation(
        ModelPool::BulkCoder,
        &weights,
        state.consecutive_failures,
        state.thrash_count,
        state.recent_denies,
        state.rework_count,
        touches_security,
    );
    let laya_calibration = serde_json::to_value(&laya_decision).unwrap_or(serde_json::Value::Null);
    let (valid_packs, invalid_packs) = load_language_packs(&repo_abs);
    let language_packs = serde_json::json!({"valid": valid_packs, "invalid": invalid_packs});
    let output = serde_json::json!({"policy_mode": "escalate_only", "escalate_check": escalate_check, "recommended_pool": recommended_pool, "consecutive_failures": state.consecutive_failures, "diff_files_count": changed.len(), "touches_security_or_schema": touches_security, "slop_metrics": slop_metrics, "hotspots": hotspots, "laya_calibration": laya_calibration, "language_packs": language_packs});
    match serde_json::to_string_pretty(&output) {
        Ok(json) => {
            println!("{json}");
            0
        }
        Err(e) => {
            eprintln!("serialization error: {e}");
            2
        }
    }
}

fn load_discovered_from_spec(spec: &str) -> Result<Vec<DiscoveredModel>, String> {
    let trimmed = spec.trim();
    let raw = if trimmed.starts_with('[') {
        trimmed.to_string()
    } else {
        fs::read_to_string(trimmed).map_err(|e| format!("cannot read '{trimmed}': {e}"))?
    };
    serde_json::from_str::<Vec<DiscoveredModel>>(&raw)
        .map_err(|e| format!("invalid DiscoveredModel JSON array: {e}"))
}

fn discover_models_with_cache(repo: &Path) -> Vec<DiscoveredModel> {
    let cache_path = repo.join(".storage/route_cache.json");
    let now = now_epoch_secs();
    if let Ok(raw) = fs::read_to_string(&cache_path) {
        if let Ok(cache) = serde_json::from_str::<RouteCache>(&raw) {
            if cache.cache_version == ROUTE_CACHE_VERSION
                && now.saturating_sub(cache.epoch_secs) <= ROUTE_CACHE_TTL_SECS
                && !cache.models.is_empty()
            {
                return cache.models;
            }
        }
    }
    let mut models = Vec::new();
    let (ok_oc, oc_out) = run_cmd_in(repo, "opencode", &["models"]);
    if ok_oc {
        for line in oc_out.lines() {
            let slug = line.trim();
            if slug.is_empty() || !slug.contains('/') {
                continue;
            }
            let provider = slug.split('/').next().unwrap_or("unknown").to_string();
            models.push(classify_discovered_model(
                provider,
                slug.to_string(),
                128_000,
                false,
            ));
        }
    }
    let (ok_pi, pi_out) = run_cmd_in(repo, "pi", &["--list-models"]);
    if ok_pi {
        for line in pi_out.lines() {
            let cols: Vec<&str> = line.split_whitespace().collect();
            if cols.len() < 5 || cols[0] == "provider" {
                continue;
            }
            let provider = cols[0].to_string();
            let raw_model = cols[1];
            let slug = if raw_model.contains('/') {
                raw_model.to_string()
            } else {
                format!("{provider}/{raw_model}")
            };
            if models.iter().any(|m| m.slug == slug) {
                continue;
            }
            let ctx = parse_context_window(cols[2]);
            let thinking = cols[4].eq_ignore_ascii_case("yes");
            models.push(classify_discovered_model(provider, slug, ctx, thinking));
        }
    }
    if !models.is_empty() {
        if let Some(parent) = cache_path.parent() {
            let _ = fs::create_dir_all(parent);
        }
        let cache = RouteCache {
            cache_version: ROUTE_CACHE_VERSION,
            epoch_secs: now,
            models: models.clone(),
        };
        if let Ok(json) = serde_json::to_string_pretty(&cache) {
            let _ = fs::write(&cache_path, json);
        }
    }
    models
}

fn parse_context_window(token: &str) -> u32 {
    let up = token.trim().to_ascii_uppercase();
    if let Some(num) = up.strip_suffix('M') {
        if let Ok(v) = num.parse::<f64>() {
            return (v * 1_000_000.0) as u32;
        }
    }
    if let Some(num) = up.strip_suffix('K') {
        if let Ok(v) = num.parse::<f64>() {
            return (v * 1_000.0) as u32;
        }
    }
    128_000
}
