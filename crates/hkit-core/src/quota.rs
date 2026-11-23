//! Sans-IO live quota parsing, bucket resolution, family exclusion, and vision-pool routing.

use crate::providers::QuotaCheck;
use crate::route::{compare_models_for_pool, slugs_match};
use crate::{DiscoveredModel, ModelPool, RouteError};
use serde::{Deserialize, Serialize};
use serde_json::Value;

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct QuotaBucket {
    pub name: String,
    pub group: String,
    pub used_pct: u8,
    pub window_minutes: Option<u32>,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct ProviderQuota {
    pub provider: String,
    pub status: String,
    pub session_used_pct: Option<u8>,
    pub weekly_used_pct: Option<u8>,
    pub used_pct: u8,
    #[serde(default)]
    pub buckets: Vec<QuotaBucket>,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct QuotaSnapshot {
    pub captured_epoch_secs: u64,
    pub source: String,
    pub providers: Vec<ProviderQuota>,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct RouteOptions {
    #[serde(default)]
    pub failed_slugs: Vec<String>,
    #[serde(default)]
    pub exclude_families: Vec<String>,
    #[serde(default = "default_threshold")]
    pub quota_threshold_pct: u8,
    #[serde(default)]
    pub prefer_providers: Vec<String>,
    #[serde(default)]
    pub preferred_slug: Option<String>,
    #[serde(default)]
    pub free_only: bool,
    #[serde(default)]
    pub runtime_filter: Option<String>,
    /// Live quota checks for cloud free providers (Cent AI, DeepSeek); a model
    /// whose provider is listed and unavailable is excluded from selection.
    #[serde(default)]
    pub cloud_quota_checks: Vec<QuotaCheck>,
    /// Ordered fallback slugs from `harness.yaml` `routing_overrides.fallback_chain`.
    /// The first configured slug present among healthy candidates becomes primary;
    /// the next becomes the fallback.
    #[serde(default)]
    pub fallback_chain: Vec<String>,
}

fn default_threshold() -> u8 {
    90
}

impl Default for RouteOptions {
    fn default() -> Self {
        Self {
            failed_slugs: Vec::new(),
            exclude_families: Vec::new(),
            quota_threshold_pct: 90,
            prefer_providers: Vec::new(),
            preferred_slug: None,
            free_only: false,
            runtime_filter: None,
            cloud_quota_checks: Vec::new(),
            fallback_chain: Vec::new(),
        }
    }
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct RoutingDecision {
    pub pool: ModelPool,
    pub primary: String,
    pub primary_provider: String,
    pub primary_runtime: String,
    pub primary_family: String,
    pub primary_quota_used_pct: Option<u8>,
    pub primary_quota_bucket: Option<String>,
    pub fallback: Option<String>,
    pub candidates_considered: usize,
    pub excluded_by_quota: usize,
    pub excluded_by_family: usize,
    pub quota_threshold_pct: u8,
    pub excluded_families: Vec<String>,
    pub quota_source: String,
    pub reason: String,
}

pub fn parse_orca_account_list_json(
    raw: &str,
    now_epoch_secs: u64,
    source: &str,
) -> Result<QuotaSnapshot, String> {
    let val: Value =
        serde_json::from_str(raw.trim()).map_err(|e| format!("invalid quota JSON payload: {e}"))?;
    if let Ok(snapshot) = serde_json::from_value::<QuotaSnapshot>(val.clone()) {
        if !snapshot.providers.is_empty() {
            return Ok(snapshot);
        }
    }
    let rate_limits = val
        .get("result")
        .and_then(|r| r.get("rateLimits"))
        .or_else(|| val.get("rateLimits"))
        .unwrap_or(&val);
    let obj = rate_limits
        .as_object()
        .ok_or_else(|| "quota JSON missing rateLimits object".to_string())?;
    let mut providers = Vec::new();
    for entry in obj.values() {
        let Some(p_obj) = entry.as_object() else {
            continue;
        };
        let (Some(provider), Some(status)) = (
            p_obj.get("provider").and_then(Value::as_str),
            p_obj.get("status").and_then(Value::as_str),
        ) else {
            continue;
        };
        let session_used = p_obj
            .get("session")
            .and_then(|s| s.get("usedPercent"))
            .and_then(parse_pct);
        let weekly_used = p_obj
            .get("weekly")
            .and_then(|w| w.get("usedPercent"))
            .and_then(parse_pct);
        let buckets = parse_buckets(p_obj.get("buckets"));
        let max_bucket = buckets.iter().map(|b| b.used_pct).max().unwrap_or(0);
        let used_pct = session_used
            .unwrap_or(0)
            .max(weekly_used.unwrap_or(0))
            .max(if buckets.is_empty() { 0 } else { max_bucket });
        providers.push(ProviderQuota {
            provider: provider.to_ascii_lowercase(),
            status: status.to_ascii_lowercase(),
            session_used_pct: session_used,
            weekly_used_pct: weekly_used,
            used_pct,
            buckets,
        });
    }
    if providers.is_empty() {
        return Err("no provider entries found in rateLimits JSON".to_string());
    }
    providers.sort_by(|a, b| a.provider.cmp(&b.provider));
    Ok(QuotaSnapshot {
        captured_epoch_secs: now_epoch_secs,
        source: source.to_string(),
        providers,
    })
}

fn parse_pct(v: &Value) -> Option<u8> {
    v.as_u64()
        .map(|n| n.min(100) as u8)
        .or_else(|| v.as_f64().map(|f| f.round().clamp(0.0, 100.0) as u8))
}

fn parse_buckets(val: Option<&Value>) -> Vec<QuotaBucket> {
    let Some(arr) = val.and_then(Value::as_array) else {
        return Vec::new();
    };
    arr.iter()
        .filter_map(|item| {
            let name = item.get("name").and_then(Value::as_str)?.to_string();
            let group = item
                .get("group")
                .and_then(Value::as_str)
                .unwrap_or(&name)
                .to_string();
            let used_pct = item.get("usedPercent").and_then(parse_pct)?;
            let window_minutes = item
                .get("windowMinutes")
                .and_then(Value::as_u64)
                .map(|m| m as u32);
            Some(QuotaBucket {
                name,
                group,
                used_pct,
                window_minutes,
            })
        })
        .collect()
}

pub fn normalize_family_name(raw: &str) -> String {
    match raw.trim().to_ascii_lowercase().as_str() {
        "claude" | "anthropic" => "anthropic".to_string(),
        "gemini" | "google" | "argon" | "neon" | "hydrogen" => "gemini".to_string(),
        "openai" | "codex" | "gpt" => "openai".to_string(),
        other => other.to_string(),
    }
}

pub fn model_family(provider: &str, slug: &str) -> &'static str {
    let s = slug.to_ascii_lowercase();
    let p = provider.to_ascii_lowercase();
    const HINTS: &[(&[&str], &str)] = &[
        (&["claude", "opus", "sonnet", "haiku", "fable"], "anthropic"),
        (&["gemini", "argon", "neon", "hydrogen", "gemma"], "gemini"),
        (&["gpt-", "codex", "openai"], "openai"),
        (&["deepseek"], "deepseek"),
        (&["qwen"], "qwen"),
        (&["glm"], "glm"),
        (&["hy4", "hy3"], "hy"),
        (&["nemotron"], "nvidia"),
        (&["step-"], "stepfun"),
        (&["minimax"], "minimax"),
        (&["grok"], "xai"),
        (&["llama", "muse"], "meta"),
        (&["inkling"], "inkling"),
    ];
    for (hints, fam) in HINTS {
        if hints.iter().any(|h| s.contains(h)) || (*fam == "openai" && has_o_series(&s)) {
            return fam;
        }
    }
    match p.as_str() {
        "claude" | "anthropic" => "anthropic",
        "codex" | "openai" => "openai",
        "gemini" | "google" => "gemini",
        _ => "other",
    }
}

fn has_o_series(lower: &str) -> bool {
    lower.contains("/o3")
        || lower.starts_with("o3")
        || lower.contains("/o4")
        || lower.starts_with("o4")
}

pub fn synthesize_quota_models(snapshot: &QuotaSnapshot) -> Vec<DiscoveredModel> {
    let mut out = Vec::new();
    for pq in &snapshot.providers {
        if pq.status != "ok" {
            continue;
        }
        match pq.provider.as_str() {
            "antigravity" => {
                let has_argon = pq
                    .buckets
                    .iter()
                    .any(|b| b.group.to_ascii_lowercase().contains("argon"));
                let has_gemini = pq.buckets.iter().any(|b| {
                    let g = b.group.to_ascii_lowercase();
                    g.contains("gemini") && !g.contains("argon")
                });
                let has_claude = pq
                    .buckets
                    .iter()
                    .any(|b| b.group.to_ascii_lowercase().contains("claude"));
                if has_argon {
                    out.push(quota_model("antigravity", "antigravity/gemini-4-argon"));
                }
                if has_gemini || pq.buckets.is_empty() {
                    out.push(quota_model("antigravity", "antigravity/gemini-4-neon"));
                    out.push(quota_model_tuned(
                        "antigravity",
                        "antigravity/gemini-4-hydrogen",
                        4,
                        2,
                        1_000_000,
                    ));
                }
                if has_claude {
                    out.push(quota_model("antigravity", "antigravity/claude-opus"));
                }
            }
            "claude" => {
                out.push(quota_model("claude", "claude/claude-opus"));
                out.push(quota_model_tuned(
                    "claude",
                    "claude/claude-sonnet",
                    4,
                    2,
                    1_000_000,
                ));
            }
            "codex" => out.push(quota_model_tuned(
                "codex",
                "codex/gpt-5-codex",
                5,
                3,
                256_000,
            )),
            "gemini" => out.push(quota_model("gemini", "gemini/gemini-3-pro")),
            _ => {}
        }
    }
    out
}

fn quota_model(provider: &str, slug: &str) -> DiscoveredModel {
    quota_model_tuned(provider, slug, 5, 3, 1_000_000)
}

fn quota_model_tuned(
    provider: &str,
    slug: &str,
    capability_tier: u8,
    cost_tier: u8,
    context_window: u32,
) -> DiscoveredModel {
    DiscoveredModel {
        provider: provider.to_string(),
        slug: slug.to_string(),
        available: true,
        is_deprecated: false,
        status_code: Some(200),
        capability_tier,
        cost_tier,
        context_window,
        hit_rate_bps: None,
        supports_vision: true,
        runtime: "orca".to_string(),
    }
}

pub fn evaluate_model_quota(
    model: &DiscoveredModel,
    snapshot: &QuotaSnapshot,
    threshold_pct: u8,
) -> Result<(Option<u8>, Option<String>), String> {
    let prov_lower = model.provider.to_ascii_lowercase();
    let key = match prov_lower.as_str() {
        "anthropic" => "claude",
        "openai" => "codex",
        "google" => "gemini",
        other => other,
    };
    let Some(pq) = snapshot.providers.iter().find(|p| p.provider == key) else {
        return Ok((None, None));
    };
    if pq.status != "ok" {
        return Err(format!("provider '{}' status is '{}'", key, pq.status));
    }
    if key == "antigravity" && !pq.buckets.is_empty() {
        let slug_l = model.slug.to_ascii_lowercase();
        let matched: Vec<&QuotaBucket> = pq
            .buckets
            .iter()
            .filter(|b| bucket_matches_slug(&b.group, &b.name, &slug_l))
            .collect();
        if !matched.is_empty() {
            let top = matched.iter().max_by_key(|b| b.used_pct);
            let max_pct = top.map_or(0, |b| b.used_pct);
            let bucket_label = top.map(|b| b.group.clone());
            if max_pct >= threshold_pct {
                return Err(format!(
                    "antigravity bucket '{}' used {max_pct}% >= {threshold_pct}%",
                    bucket_label.unwrap_or_default()
                ));
            }
            return Ok((Some(max_pct), bucket_label));
        }
    }
    let bucket_used = if pq.buckets.is_empty() {
        pq.used_pct
    } else {
        0
    };
    let used = pq
        .session_used_pct
        .unwrap_or(0)
        .max(pq.weekly_used_pct.unwrap_or(0))
        .max(bucket_used);
    if used >= threshold_pct {
        return Err(format!(
            "provider '{key}' quota used {used}% >= {threshold_pct}%"
        ));
    }
    Ok((Some(used), None))
}

fn bucket_matches_slug(group: &str, name: &str, slug_lower: &str) -> bool {
    let g = group.to_ascii_lowercase();
    let n = name.to_ascii_lowercase();
    if slug_lower.contains("argon") {
        return g.contains("argon") || n.contains("argon");
    }
    if slug_lower.contains("claude")
        || slug_lower.contains("opus")
        || slug_lower.contains("sonnet")
        || slug_lower.contains("gpt")
    {
        return g.contains("claude") || g.contains("gpt");
    }
    if slug_lower.contains("gemini")
        || slug_lower.contains("neon")
        || slug_lower.contains("hydrogen")
    {
        return (g.contains("gemini") || n.contains("gemini")) && !g.contains("argon");
    }
    false
}

pub fn select_model_route_with_quotas(
    pool: ModelPool,
    discovered: &[DiscoveredModel],
    snapshot: Option<&QuotaSnapshot>,
    opts: &RouteOptions,
) -> Result<RoutingDecision, RouteError> {
    let excluded_norm: Vec<String> = opts
        .exclude_families
        .iter()
        .map(|f| normalize_family_name(f))
        .collect();
    let mut excluded_by_quota = 0usize;
    let mut excluded_by_family = 0usize;
    let mut candidates: Vec<(&DiscoveredModel, Option<u8>, Option<String>)> = Vec::new();

    for m in discovered {
        if !m.available
            || m.is_deprecated
            || m.status_code.unwrap_or(200) >= 400
            || opts.failed_slugs.iter().any(|f| slugs_match(&m.slug, f))
        {
            continue;
        }
        if pool == ModelPool::VisionJudge && !m.supports_vision {
            continue;
        }
        let fam = model_family(&m.provider, &m.slug);
        let prov_norm = normalize_family_name(&m.provider);
        if excluded_norm.iter().any(|ex| ex == fam || *ex == prov_norm) {
            excluded_by_family += 1;
            continue;
        }
        if opts.free_only && m.cost_tier != 0 {
            continue;
        }
        if let Some(rt) = opts.runtime_filter.as_deref() {
            if !rt.is_empty()
                && !m.runtime.eq_ignore_ascii_case(rt)
                && !m.provider.eq_ignore_ascii_case(rt)
            {
                continue;
            }
        }
        if let Some(snap) = snapshot {
            match evaluate_model_quota(m, snap, opts.quota_threshold_pct) {
                Ok((pct, bucket)) => candidates.push((m, pct, bucket)),
                Err(_) => excluded_by_quota += 1,
            }
        } else {
            candidates.push((m, None, None));
        }
    }

    // Cloud free providers (Cent AI etc.) may carry their own quota checks; a
    // discovered free model whose provider is exhausted must not be selected.
    if !opts.cloud_quota_checks.is_empty() {
        let before = candidates.len();
        candidates.retain(|(m, _, _)| {
            opts.cloud_quota_checks
                .iter()
                .find(|q| q.provider.eq_ignore_ascii_case(&m.provider))
                .is_none_or(|q| q.available)
        });
        excluded_by_quota += before - candidates.len();
    }

    if candidates.is_empty() {
        return Err(RouteError::NoHealthyModel { pool });
    }
    let pref_slug = |m: &DiscoveredModel| {
        opts.preferred_slug
            .as_deref()
            .is_some_and(|s| slugs_match(&m.slug, s))
    };
    let pref_prov = |m: &DiscoveredModel| {
        opts.prefer_providers
            .iter()
            .any(|p| p.eq_ignore_ascii_case(&m.provider))
    };
    let chain_rank = |m: &DiscoveredModel| {
        opts.fallback_chain
            .iter()
            .position(|slug| slugs_match(&m.slug, slug))
            .map(|pos| (opts.fallback_chain.len() - pos) as i64)
            .unwrap_or(0)
    };
    candidates.sort_by(|(a, _, _), (b, _, _)| {
        chain_rank(b)
            .cmp(&chain_rank(a))
            .then_with(|| pref_slug(b).cmp(&pref_slug(a)))
            .then_with(|| compare_models_for_pool(pool, a, b))
            .then_with(|| pref_prov(b).cmp(&pref_prov(a)))
    });

    let (primary, pct, bucket) = &candidates[0];
    let primary_family = model_family(&primary.provider, &primary.slug).to_string();
    let cross_provider = matches!(
        pool,
        ModelPool::FrontierReasoner | ModelPool::ArchReviewer | ModelPool::VisionJudge
    );
    let chain_fallback = opts
        .fallback_chain
        .iter()
        .filter(|slug| !slugs_match(&primary.slug, slug))
        .find_map(|slug| {
            candidates
                .iter()
                .find(|(m, _, _)| slugs_match(&m.slug, slug))
                .map(|(m, _, _)| m.slug.clone())
        });
    let fallback = chain_fallback.or_else(|| {
        if cross_provider {
            candidates
                .iter()
                .skip(1)
                .find(|(m, _, _)| {
                    m.provider != primary.provider
                        && model_family(&m.provider, &m.slug) != primary_family
                })
                .or_else(|| {
                    candidates
                        .iter()
                        .skip(1)
                        .find(|(m, _, _)| m.provider != primary.provider)
                })
                .or_else(|| candidates.get(1))
                .map(|(m, _, _)| m.slug.clone())
        } else {
            candidates.get(1).map(|(m, _, _)| m.slug.clone())
        }
    });
    let quota_source = snapshot
        .map(|s| s.source.clone())
        .unwrap_or_else(|| "none".to_string());
    let reason = format!(
        "selected '{}' (family={}, quota={}%, bucket={}) from {} healthy candidates; excluded {} by quota (>= {}%), {} by family",
        primary.slug,
        primary_family,
        pct.map_or_else(|| "n/a".to_string(), |v| v.to_string()),
        bucket.as_deref().unwrap_or("none"),
        candidates.len(),
        excluded_by_quota,
        opts.quota_threshold_pct,
        excluded_by_family
    );
    Ok(RoutingDecision {
        pool,
        primary: primary.slug.clone(),
        primary_provider: primary.provider.clone(),
        primary_runtime: if primary.runtime.is_empty() {
            primary.provider.clone()
        } else {
            primary.runtime.clone()
        },
        primary_family,
        primary_quota_used_pct: *pct,
        primary_quota_bucket: bucket.clone(),
        fallback,
        candidates_considered: candidates.len(),
        excluded_by_quota,
        excluded_by_family,
        quota_threshold_pct: opts.quota_threshold_pct,
        excluded_families: opts.exclude_families.clone(),
        quota_source,
        reason,
    })
}

#[cfg(test)]
mod tests {
    #![allow(clippy::unwrap_used, clippy::expect_used)]
    use super::*;

    fn run(
        pool: ModelPool,
        models: &[DiscoveredModel],
        snap: Option<&QuotaSnapshot>,
        o: &RouteOptions,
    ) -> Result<RoutingDecision, RouteError> {
        select_model_route_with_quotas(pool, models, snap, o)
    }

    fn dm(provider: &str, slug: &str, cost: u8, runtime: &str) -> DiscoveredModel {
        DiscoveredModel {
            cost_tier: cost,
            runtime: runtime.into(),
            ..quota_model(provider, slug)
        }
    }

    fn opts(f: impl FnOnce(&mut RouteOptions)) -> RouteOptions {
        let mut o = RouteOptions::default();
        f(&mut o);
        o
    }

    fn key(r: Result<RoutingDecision, RouteError>) -> (String, Option<u8>) {
        r.map(|d| (d.primary, d.primary_quota_used_pct))
            .unwrap_or_default()
    }

    fn full(r: Result<RoutingDecision, RouteError>) -> (String, usize, String) {
        r.map(|d| (d.primary, d.candidates_considered, d.primary_runtime))
            .unwrap_or_default()
    }

    fn sample_orca_json() -> &'static str {
        r#"{"ok":true,"result":{"rateLimits":{"claude":{"provider":"claude","status":"ok","session":{"usedPercent":0},"weekly":{"usedPercent":98}},"codex":{"provider":"codex","status":"ok","session":{"usedPercent":100},"weekly":null},"opencodeGo":{"provider":"opencode-go","status":"unavailable"},"antigravity":{"provider":"antigravity","status":"ok","session":{"usedPercent":84},"weekly":{"usedPercent":100},"buckets":[{"name":"Gemini Models · Weekly","group":"Gemini Models","usedPercent":54,"windowMinutes":10080},{"name":"Gemini Models · Five Hour","group":"Gemini Models","usedPercent":84,"windowMinutes":300},{"name":"Claude and GPT models · Five Hour","group":"Claude and GPT models","usedPercent":0,"windowMinutes":300},{"name":"Gemini 4 Argon","group":"Gemini 4 Argon","usedPercent":100,"windowMinutes":10080}]}}}}"#
    }

    #[test]
    fn test_live_quota_excludes_saturated_providers_and_buckets() {
        let parsed = parse_orca_account_list_json(sample_orca_json(), 1000, "test");
        assert!(parsed.is_ok());
        if let Ok(snap) = parsed {
            let mut models = synthesize_quota_models(&snap);
            models.push(DiscoveredModel {
                provider: "opencode-go".into(),
                slug: "opencode-go/gpt-6-luna".into(),
                ..quota_model("opencode-go", "opencode-go/gpt-6-luna")
            });
            let d = run(
                ModelPool::FrontierReasoner,
                &models,
                Some(&snap),
                &RouteOptions::default(),
            );
            assert!(d.is_ok());
            if let Ok(d) = d {
                assert!(d.excluded_by_quota >= 5, "saturated: {d:?}");
                assert_eq!(key(Ok(d)), ("antigravity/claude-opus".into(), Some(0)));
            }
            let c = run(
                ModelPool::FrontierReasoner,
                &models,
                Some(&snap),
                &opts(|o| o.exclude_families = vec!["anthropic".into()]),
            );
            assert_eq!(key(c), ("antigravity/gemini-4-neon".into(), Some(84)));
            let strict = opts(|o| {
                o.exclude_families = vec!["anthropic".into()];
                o.quota_threshold_pct = 80;
            });
            assert!(run(ModelPool::FrontierReasoner, &models, Some(&snap), &strict).is_err());
        }
    }
    #[test]
    fn test_cloud_quota_checks_block_exhausted_provider() {
        let models = vec![
            dm("cent-ai", "cent-ai/qwen3:8b-flash-free", 0, "centai"),
            dm("deepseek", "deepseek/deepseek-chat", 1, "omp"),
        ];
        let quota = vec![crate::QuotaCheck {
            provider: "cent-ai".into(),
            available: false,
            remaining_requests: Some(0),
            remaining_tokens: None,
            reset_at_epoch_secs: None,
        }];
        let o = opts(|o| {
            o.cloud_quota_checks = quota;
        });
        let blocked = run(ModelPool::BulkCoder, &models, None, &o);
        assert_eq!(
            blocked.as_ref().map(|d| d.primary.clone()),
            Ok("deepseek/deepseek-chat".to_string())
        );
        assert!(blocked.as_ref().map(|d| d.excluded_by_quota).unwrap_or(0) >= 1);
        // With quota restored, the free cloud model wins again.
        let o_ok = opts(|o| {
            o.cloud_quota_checks = vec![crate::QuotaCheck {
                provider: "cent-ai".into(),
                available: true,
                remaining_requests: Some(10),
                remaining_tokens: None,
                reset_at_epoch_secs: None,
            }];
        });
        let ok = run(ModelPool::BulkCoder, &models, None, &o_ok);
        assert_eq!(
            ok.map(|d| d.primary),
            Ok("cent-ai/qwen3:8b-flash-free".into())
        );
    }

    #[test]
    fn test_free_only_runtime_filter_and_preferred_slug() {
        let models = vec![
            dm("antigravity", "antigravity/gemini-4-neon", 0, "orca"),
            dm("openrouter", "openrouter/openai/gpt-5.4", 3, "opencode"),
            dm(
                "opencode",
                "opencode/deepseek-v4.1-flash-free",
                0,
                "opencode",
            ),
            dm("cent-ai", "cent-ai/deepseek-v4.1-flash-free", 0, ""),
        ];
        let free = opts(|o| o.free_only = true);
        assert_eq!(
            full(run(ModelPool::FrontierReasoner, &models, None, &free)),
            ("antigravity/gemini-4-neon".into(), 3, "orca".into())
        );
        let paid = vec![dm("openrouter", "openrouter/openai/gpt-5.4", 3, "opencode")];
        assert!(run(ModelPool::BulkCoder, &paid, None, &free).is_err());
        let rt = opts(|o| o.runtime_filter = Some("opencode".into()));
        let got = full(run(ModelPool::BulkCoder, &models, None, &rt));
        assert_eq!(
            (got.0.as_str(), got.2.as_str()),
            ("opencode/deepseek-v4.1-flash-free", "opencode")
        );
        let pref = opts(|o| o.preferred_slug = Some("cent-ai/deepseek-v4.1-flash-free".into()));
        let got = full(run(ModelPool::BulkCoder, &models, None, &pref));
        assert_eq!(
            (got.0.as_str(), got.2.as_str()),
            ("cent-ai/deepseek-v4.1-flash-free", "cent-ai")
        );
        let fell = opts(|o| {
            o.preferred_slug = Some("cent-ai/deepseek-v4.1-flash-free".into());
            o.failed_slugs = vec!["cent-ai/deepseek-v4.1-flash-free".into()];
        });
        let got = full(run(ModelPool::BulkCoder, &models, None, &fell));
        assert_eq!(got.0, "opencode/deepseek-v4.1-flash-free");
    }

    #[test]
    fn fallback_chain_decides_primary_and_fallback_order() {
        let models = vec![
            dm("ollama", "ollama/qwen3.8:27b", 0, "ollama"),
            dm("deepseek", "deepseek/deepseek-chat", 1, "omp"),
            dm("cent-ai", "cent-ai/qwen3:14b-free", 0, "centai"),
            dm("cent-ai", "cent-ai/qwen3:8b-flash-free", 0, "centai"),
        ];
        let o = opts(|o| {
            o.fallback_chain = vec![
                "cent-ai/qwen3:8b-flash-free".into(),
                "cent-ai/qwen3:14b-free".into(),
                "deepseek/deepseek-chat".into(),
                "ollama/qwen3.8:27b".into(),
            ];
        });
        let got = run(ModelPool::BulkCoder, &models, None, &o).expect("route");
        assert_eq!(got.primary, "cent-ai/qwen3:8b-flash-free");
        assert_eq!(got.fallback.as_deref(), Some("cent-ai/qwen3:14b-free"));
    }

    #[test]
    fn fallback_chain_skips_missing_skus() {
        let models = vec![
            dm("ollama", "ollama/qwen3.8:27b", 0, "ollama"),
            dm("cent-ai", "cent-ai/qwen3:14b-free", 0, "centai"),
        ];
        let o = opts(|o| {
            o.fallback_chain = vec![
                "cent-ai/qwen3:8b-flash-free".into(), // missing
                "cent-ai/qwen3:14b-free".into(),
            ];
        });
        let got = run(ModelPool::BulkCoder, &models, None, &o).expect("route");
        assert_eq!(got.primary, "cent-ai/qwen3:14b-free");
        assert_eq!(got.fallback.as_deref(), Some("ollama/qwen3.8:27b"));
    }
}
