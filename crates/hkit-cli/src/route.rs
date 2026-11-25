//! Model routing, curation hotspots, Laya escalation, and CLI-local hook state.
#![forbid(unsafe_code)]
#![deny(clippy::unwrap_used, clippy::expect_used, clippy::panic)]
use crate::{
    canonical_repo, collect_changed_paths, collect_repo_source_files, enhanced_path,
    now_epoch_secs, run_cmd_unwrapped_in,
    util::{gold_dir, read_gold_json},
};
use hkit_core::{
    classify_discovered_model, evaluate_curation_hotspot, evaluate_escalation_policy,
    evaluate_laya_escalation, evaluate_laya_escalation_basic, evaluate_laya_escalation_with_quota,
    parse_centai_models_json, parse_centai_quota_json, parse_deepseek_models_json,
    parse_deepseek_quota_json, parse_orca_account_list_json, select_model_route_with_quotas,
    synthesize_quota_models, DiscoveredModel, HookState, LayaWeights, ModelPool, QuotaCheck,
    QuotaSnapshot, RouteOptions, SlopMetrics,
};
use serde::{Deserialize, Serialize};
use serde_json::Value;
use std::fs;
use std::io::Write;
use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};

const ROUTE_CACHE_TTL_SECS: u64 = 300;
const ROUTE_CACHE_VERSION: u32 = 4;
const QUOTA_CACHE_TTL_SECS: u64 = 120;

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
    let path = gold_dir(repo).join("laya_weights.json");
    fs::read_to_string(path)
        .ok()
        .and_then(|s| serde_json::from_str::<LayaWeights>(&s).ok())
        .unwrap_or_default()
}

/// Load per-model hit rates from the Gold `routing_hit_rates.json` projection, if present.
fn load_hit_rate_bps(repo: &Path) -> std::collections::HashMap<String, u16> {
    let mut out = std::collections::HashMap::new();
    let Some(doc) = read_gold_json(repo, "routing_hit_rates.json") else {
        return out;
    };
    let Some(rows) = doc.get("rows").and_then(Value::as_array) else {
        return out;
    };
    for row in rows {
        if let (Some(model), Some(rate)) = (
            row.get("model").and_then(Value::as_str),
            row.get("hit_rate_bps").and_then(Value::as_u64),
        ) {
            if rate <= u64::from(u16::MAX) {
                out.insert(model.to_string(), rate as u16);
            }
        }
    }
    out
}

/// CLI arguments bundle for `hkit route`.
pub(crate) struct RouteCliArgs<'a> {
    pub pool: ModelPool,
    pub failed_slugs: &'a [String],
    pub discovered_json: Option<&'a str>,
    pub quota_json: Option<&'a str>,
    pub exclude_families: &'a [String],
    pub quota_threshold: Option<u8>,
    pub repo: &'a Path,
    pub laya_escalate: bool,
    pub free_only: bool,
    pub runtime_filter: Option<&'a str>,
    /// Include free cloud providers (Cent AI, DeepSeek) in discovery.
    pub cloud_free: bool,
    /// Restrict discovery to free cloud providers only (implies `cloud_free`).
    pub cloud_free_only: bool,
}

/// Route to a model pool, enforcing live Orca quotas, `harness.yaml` thresholds,
/// cross-model `--exclude-family`, and optional Laya escalate-only analysis.
pub(crate) fn run_route(args: RouteCliArgs<'_>) -> u8 {
    let RouteCliArgs {
        pool,
        failed_slugs,
        discovered_json,
        quota_json,
        exclude_families,
        quota_threshold,
        repo,
        laya_escalate,
        free_only,
        runtime_filter,
        cloud_free,
        cloud_free_only,
    } = args;
    let repo_abs = canonical_repo(repo);
    let harness_cfg = match crate::config::load_harness_config(&repo_abs) {
        Ok(cfg) => cfg,
        Err(err) => {
            eprintln!("FAIL [HG-CONFIG-INVALID] {err}");
            return 2;
        }
    };
    // Free cloud providers: discovered via API key env vars (or harness.yaml
    // providers), used both for Laya free-cloud preference and for selection.
    let cloud_env = CloudEnv::from_env();
    let want_cloud = cloud_free || cloud_free_only || cloud_env.any_keys();
    let (cloud_models_for_laya, cloud_quotas_for_laya) = if want_cloud {
        discover_cloud_providers(&repo_abs, &cloud_env)
    } else {
        (Vec::new(), Vec::new())
    };
    let pool = if laya_escalate {
        let weights = load_laya_weights(&repo_abs);
        let state = load_hook_state(&repo_abs);
        let touches_critical = path_touches_security_or_schema(&collect_changed_paths(&repo_abs));
        // Laya first evaluates the risk policy without cloud knowledge, then the
        // discovered models and cloud quotas decide whether a free cloud tier
        // should absorb the escalation before a bigger local model is spent.
        let base = evaluate_laya_escalation_basic(
            pool,
            &weights,
            state.consecutive_failures,
            state.thrash_count,
            state.recent_denies,
            state.rework_count,
            touches_critical,
        );
        let decision = evaluate_laya_escalation_with_quota(
            base,
            pool,
            &cloud_models_for_laya,
            &cloud_quotas_for_laya,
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
    let quota_snapshot = match quota_json {
        Some(spec) => match load_quota_from_spec(spec) {
            Ok(snap) => Some(snap),
            Err(err) => {
                eprintln!("failed to load --quota-json: {err}");
                return 2;
            }
        },
        None => load_live_quotas_with_cache(&repo_abs),
    };
    let mut models = match discovered_json {
        Some(spec) => match load_discovered_from_spec(spec) {
            Ok(m) => m,
            Err(e) => {
                eprintln!("failed to load --discovered-json: {e}");
                return 2;
            }
        },
        None => {
            let mut list = discover_models_with_cache(&repo_abs);
            if let Some(snap) = quota_snapshot.as_ref() {
                for qm in synthesize_quota_models(snap) {
                    if !list.iter().any(|m| m.slug == qm.slug) {
                        list.push(qm);
                    }
                }
            }
            if want_cloud {
                let (cloud_models, _) = discover_cloud_providers(&repo_abs, &cloud_env);
                for cm in cloud_models {
                    if !list.iter().any(|m| m.slug == cm.slug) {
                        list.push(cm);
                    }
                }
            }
            list
        }
    };
    if cloud_free_only {
        models.retain(|m| m.cost_tier == 0);
    }
    let hit_rates = load_hit_rate_bps(&repo_abs);
    if !hit_rates.is_empty() {
        for model in &mut models {
            if model.hit_rate_bps.is_none() {
                model.hit_rate_bps = hit_rates.get(&model.slug).copied();
            }
        }
    }
    let mut all_excluded_families = harness_cfg
        .as_ref()
        .map(|c| c.routing_overrides.exclude_families.clone())
        .unwrap_or_default();
    for fam in exclude_families {
        if !all_excluded_families.iter().any(|e| e == fam) {
            all_excluded_families.push(fam.clone());
        }
    }
    let opts = RouteOptions {
        failed_slugs: failed_slugs.to_vec(),
        exclude_families: all_excluded_families,
        quota_threshold_pct: quota_threshold
            .or_else(|| harness_cfg.as_ref().map(|c| c.quota_threshold_pct))
            .unwrap_or(90),
        prefer_providers: harness_cfg
            .as_ref()
            .map(|c| c.routing_overrides.prefer_providers.clone())
            .unwrap_or_default(),
        preferred_slug: harness_cfg.as_ref().and_then(|c| {
            c.routing_overrides
                .pool_models
                .for_pool(pool)
                .map(str::to_string)
        }),
        free_only,
        runtime_filter: runtime_filter.map(str::to_string),
        cloud_quota_checks: cloud_quotas_for_laya.clone(),
        fallback_chain: harness_cfg
            .as_ref()
            .and_then(|c| c.routing_overrides.fallback_for_pool(pool))
            .map(|chain| chain.providers.clone())
            .unwrap_or_default(),
    };
    match select_model_route_with_quotas(pool, &models, quota_snapshot.as_ref(), &opts) {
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

/// Load module-health hotspots from the Gold `module_health_top.json` projection, if present.
pub(crate) fn load_module_health_hotspots(repo: &Path) -> Vec<Value> {
    let Some(doc) = read_gold_json(repo, "module_health_top.json") else {
        return Vec::new();
    };
    let Some(rows) = doc.get("rows").and_then(Value::as_array) else {
        return Vec::new();
    };
    let mut hotspots = Vec::new();
    for row in rows {
        let Some(module) = row.get("module").and_then(Value::as_str) else {
            continue;
        };
        let pain_score = row
            .get("token_tax_index")
            .and_then(Value::as_u64)
            .unwrap_or(0);
        let rework_count = row.get("rework").and_then(Value::as_u64).unwrap_or(0);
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
        hotspots.push(serde_json::json!({
            "module": module,
            "pain_score": pain_score,
            "rework_count": rework_count,
            "churn": row.get("churn").and_then(Value::as_u64).unwrap_or(0),
            "gold_decision": row.get("decision").and_then(Value::as_str).unwrap_or(""),
            "file_lines": file_lines,
            "decision": decision.decision,
            "rule_id": decision.rule_id,
            "reason": decision.reason,
        }));
    }
    hotspots
}

pub(crate) fn file_line_hotspots(repo: &Path) -> Vec<Value> {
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
    let (valid_packs, invalid_packs) = match crate::verify::load_active_packs(&repo_abs) {
        Ok(packs) => (packs.into_iter().map(|p| p.language).collect(), Vec::new()),
        Err(invalid) => (Vec::new(), invalid),
    };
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

/// API keys and endpoints for cloud free providers, sourced from environment
/// variables (never hard-coded, never committed).
#[derive(Debug, Clone, Default)]
struct CloudEnv {
    centai_api_key: Option<String>,
    centai_base_url: String,
    deepseek_api_key: Option<String>,
    deepseek_base_url: String,
}

impl CloudEnv {
    fn from_env() -> Self {
        Self {
            centai_api_key: std::env::var("CENTAI_API_KEY")
                .ok()
                .filter(|k| !k.is_empty()),
            centai_base_url: std::env::var("CENTAI_BASE_URL")
                .ok()
                .filter(|u| !u.is_empty())
                .unwrap_or_else(|| "https://api.cent.ai/v1".to_string()),
            deepseek_api_key: std::env::var("DEEPSEEK_API_KEY")
                .ok()
                .filter(|k| !k.is_empty()),
            deepseek_base_url: std::env::var("DEEPSEEK_BASE_URL")
                .ok()
                .filter(|u| !u.is_empty())
                .unwrap_or_else(|| "https://api.deepseek.com/v1".to_string()),
        }
    }

    fn any_keys(&self) -> bool {
        self.centai_api_key.is_some() || self.deepseek_api_key.is_some()
    }
}

/// Discover cloud free provider models via HTTP GET (curl subprocess) and
/// return `(models, quota_checks)`. Failures are warnings, never fatal: the
/// route falls back to the remaining providers.
fn discover_cloud_providers(
    repo: &Path,
    env: &CloudEnv,
) -> (Vec<DiscoveredModel>, Vec<QuotaCheck>) {
    let mut models = Vec::new();
    let mut quotas = Vec::new();
    if let Some(key) = env.centai_api_key.as_deref() {
        let url = format!("{}/models", env.centai_base_url.trim_end_matches('/'));
        if let Some(body) = http_get_bearer(repo, &url, key) {
            match parse_centai_models_json(&body) {
                Ok(mut parsed) => {
                    models.append(&mut parsed);
                }
                Err(err) => eprintln!("warning: Cent AI discovery failed: {err}"),
            }
        }
        let quota_url = format!("{}/quota", env.centai_base_url.trim_end_matches('/'));
        if let Some(body) = http_get_bearer(repo, &quota_url, key) {
            match parse_centai_quota_json(&body) {
                Ok(check) => quotas.push(check),
                Err(err) => eprintln!("warning: Cent AI quota check failed: {err}"),
            }
        }
    }
    if let Some(key) = env.deepseek_api_key.as_deref() {
        let url = format!("{}/models", env.deepseek_base_url.trim_end_matches('/'));
        if let Some(body) = http_get_bearer(repo, &url, key) {
            match parse_deepseek_models_json(&body) {
                Ok(mut parsed) => {
                    models.append(&mut parsed);
                }
                Err(err) => eprintln!("warning: DeepSeek discovery failed: {err}"),
            }
        }
        let balance_url = format!(
            "{}/user/balance",
            env.deepseek_base_url.trim_end_matches('/')
        );
        if let Some(body) = http_get_bearer(repo, &balance_url, key) {
            match parse_deepseek_quota_json(&body) {
                Ok(check) => quotas.push(check),
                Err(err) => eprintln!("warning: DeepSeek quota check failed: {err}"),
            }
        }
    }
    (models, quotas)
}

/// Minimal blocking GET with a bearer token via `curl`; returns the body on HTTP 2xx.
///
/// The token goes to `curl` stdin as a `-K -` config line: never in argv
/// (visible in `ps`) and never in stderr, logs, or error messages.
fn http_get_bearer(repo: &Path, url: &str, token: &str) -> Option<String> {
    // Reject quote/backslash/newline so a hostile env value cannot break out
    // of the config line and inject additional `curl` options.
    if token.chars().any(|c| matches!(c, '"' | '\\' | '\n' | '\r')) {
        eprintln!("warning: GET {url} failed; skipping this cloud provider");
        return None;
    }
    let mut child = match Command::new("curl")
        .args(["-sS", "--max-time", "15", "-f", "-K", "-", url])
        .current_dir(repo)
        .env("PATH", enhanced_path())
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .stderr(Stdio::null())
        .spawn()
    {
        Ok(child) => child,
        Err(err) => {
            eprintln!("warning: GET {url} failed; skipping this cloud provider ({err})");
            return None;
        }
    };
    if let Some(mut stdin) = child.stdin.take() {
        let config = format!("-H \"Authorization: Bearer {token}\"\n");
        let written = stdin
            .write_all(config.as_bytes())
            .and_then(|()| stdin.flush());
        drop(stdin); // EOF tells curl the config is complete
        if let Err(err) = written {
            let _ = child.kill();
            let _ = child.wait();
            eprintln!("warning: GET {url} failed; skipping this cloud provider ({err})");
            return None;
        }
    }
    match child.wait_with_output() {
        Ok(out) if out.status.success() => Some(String::from_utf8_lossy(&out.stdout).into_owned()),
        _ => {
            eprintln!("warning: GET {url} failed; skipping this cloud provider");
            None
        }
    }
}

fn load_quota_from_spec(spec: &str) -> Result<QuotaSnapshot, String> {
    let trimmed = spec.trim();
    let raw = if trimmed.starts_with('{') {
        trimmed.to_string()
    } else {
        fs::read_to_string(trimmed).map_err(|e| format!("cannot read '{trimmed}': {e}"))?
    };
    parse_orca_account_list_json(&raw, now_epoch_secs(), "quota-json")
}

fn load_live_quotas_with_cache(repo: &Path) -> Option<QuotaSnapshot> {
    let cache_path = repo.join(".storage/quota_cache.json");
    let now = now_epoch_secs();
    if let Ok(raw) = fs::read_to_string(&cache_path) {
        if let Ok(cached) = serde_json::from_str::<QuotaSnapshot>(&raw) {
            if !cached.providers.is_empty()
                && now.saturating_sub(cached.captured_epoch_secs) <= QUOTA_CACHE_TTL_SECS
            {
                return Some(cached);
            }
        }
    }
    let (ok, out) = run_cmd_unwrapped_in(repo, "orca", &["account", "list", "--json"]);
    if !ok {
        eprintln!("warning: live quota check via `orca account list --json` failed; continuing without quota filter");
        return None;
    }
    match parse_orca_account_list_json(&out, now, "orca account list --json") {
        Ok(snap) => {
            if let Some(parent) = cache_path.parent() {
                let _ = fs::create_dir_all(parent);
            }
            if let Ok(json) = serde_json::to_string_pretty(&snap) {
                let _ = fs::write(&cache_path, json);
            }
            Some(snap)
        }
        Err(err) => {
            eprintln!("warning: could not parse live Orca quotas ({err}); continuing without quota filter");
            None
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
    let (ok_oc, oc_out) = run_cmd_unwrapped_in(repo, "opencode", &["models"]);
    if ok_oc {
        for line in oc_out.lines() {
            let slug = line.trim();
            if slug.is_empty() || !slug.contains('/') {
                continue;
            }
            let provider = slug.split('/').next().unwrap_or("unknown").to_string();
            let runtime = if provider == "ollama" {
                "ollama"
            } else {
                "opencode"
            };
            let mut model = classify_discovered_model(provider, slug.to_string(), 128_000, false);
            model.runtime = runtime.to_string();
            models.push(model);
        }
    }
    let (ok_pi, pi_out) = run_cmd_unwrapped_in(repo, "pi", &["--list-models"]);
    if ok_pi {
        for line in pi_out.lines() {
            let cols: Vec<&str> = line.split_whitespace().collect();
            if cols.len() < 5 || cols[0] == "provider" {
                continue;
            }
            let provider = cols[0].to_string();
            let raw_model = cols[1];
            let slug = if provider == "openrouter" || !raw_model.contains('/') {
                format!("{provider}/{raw_model}")
            } else {
                raw_model.to_string()
            };
            let runtime = if provider == "ollama" { "ollama" } else { "pi" };
            let ctx = parse_context_window(cols[2]);
            let thinking = cols[4].eq_ignore_ascii_case("yes");
            let images = cols
                .get(5)
                .is_some_and(|col| col.eq_ignore_ascii_case("yes"));
            if let Some(existing) = models.iter_mut().find(|m| m.slug == slug) {
                existing.context_window = existing.context_window.max(ctx);
                existing.supports_vision |= images;
                if thinking && existing.capability_tier < 5 {
                    existing.capability_tier += 1;
                }
                if existing.runtime.is_empty() {
                    existing.runtime = runtime.to_string();
                }
                continue;
            }
            let mut dm = classify_discovered_model(provider, slug, ctx, thinking);
            dm.supports_vision = images;
            dm.runtime = runtime.to_string();
            models.push(dm);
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

#[cfg(test)]
mod tests {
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
        let _ = fs::write(
            gold.join("module_health_top.json"),
            r#"{"schema_version":"gold-projections/1","kind":"module_health_top","rows":[{"module":"src/lib.rs","token_tax_index":120,"rework":12,"churn":7,"decision":"escalate"}]}"#,
        );
        // Pure Gold reads: no uv/python/git spawn, so this needs no uv on PATH.
        let rates = load_hit_rate_bps(&dir);
        assert_eq!(rates.get("m1").copied(), Some(7500));
        assert_eq!(rates.get("m2").copied(), Some(1234));
        let hotspots = load_module_health_hotspots(&dir);
        assert_eq!(hotspots.len(), 1);
        assert_eq!(hotspots[0]["module"].as_str(), Some("src/lib.rs"));
        assert_eq!(hotspots[0]["pain_score"].as_u64(), Some(120));
        assert_eq!(hotspots[0]["rework_count"].as_u64(), Some(12));
        assert_eq!(hotspots[0]["churn"].as_u64(), Some(7));
        assert_eq!(hotspots[0]["gold_decision"].as_str(), Some("escalate"));
        assert_eq!(hotspots[0]["file_lines"].as_u64(), Some(2));
        assert_eq!(hotspots[0]["decision"].as_str(), Some("deny"));

        let _ = fs::remove_dir_all(&dir);
    }
}
