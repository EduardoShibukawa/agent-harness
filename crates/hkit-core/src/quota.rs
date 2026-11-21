//! Sans-IO live quota parsing, bucket resolution, family exclusion, and vision-pool routing.

use crate::route::{compare_models_for_pool, slugs_match};
use crate::{DiscoveredModel, ModelPool, RouteError};
use serde::{Deserialize, Serialize};
use serde_json::Value;

/// Individual quota window/bucket (e.g., Antigravity `Gemini Models · Five Hour`, `Gemini 4 Argon`).
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct QuotaBucket {
    pub name: String,
    pub group: String,
    pub used_pct: u8,
    pub window_minutes: Option<u32>,
}

/// Quota status for a single provider in `orca account list --json`.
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

/// Snapshot of live provider quotas captured from Orca or `--quota-json`.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct QuotaSnapshot {
    pub captured_epoch_secs: u64,
    pub source: String,
    pub providers: Vec<ProviderQuota>,
}

/// Policy knobs controlling quota cutoff, family independence, and overrides.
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
        }
    }
}

/// Structured, deterministic routing outcome emitted by `hkit route`.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct RoutingDecision {
    pub pool: ModelPool,
    pub primary: String,
    pub primary_provider: String,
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

/// Parse raw JSON from `orca account list --json`, a `rateLimits` object, or a
/// cached `QuotaSnapshot` into a normalized `QuotaSnapshot`.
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

/// Normalize family aliases (`claude` -> `anthropic`, `google` -> `gemini`, `codex` -> `openai`).
pub fn normalize_family_name(raw: &str) -> String {
    match raw.trim().to_ascii_lowercase().as_str() {
        "claude" | "anthropic" => "anthropic".to_string(),
        "gemini" | "google" | "argon" | "neon" | "hydrogen" => "gemini".to_string(),
        "openai" | "codex" | "gpt" => "openai".to_string(),
        other => other.to_string(),
    }
}

/// Infer canonical model family from model slug and provider.
pub fn model_family(provider: &str, slug: &str) -> &'static str {
    let s = slug.to_ascii_lowercase();
    let p = provider.to_ascii_lowercase();
    if s.contains("claude")
        || s.contains("opus")
        || s.contains("sonnet")
        || s.contains("haiku")
        || s.contains("fable")
    {
        return "anthropic";
    }
    if s.contains("gemini")
        || s.contains("argon")
        || s.contains("neon")
        || s.contains("hydrogen")
        || s.contains("gemma")
    {
        return "gemini";
    }
    if s.contains("gpt-") || s.contains("codex") || s.contains("openai") || has_o_series(&s) {
        return "openai";
    }
    if s.contains("deepseek") {
        return "deepseek";
    }
    if s.contains("qwen") {
        return "qwen";
    }
    if s.contains("glm") {
        return "glm";
    }
    if s.contains("hy4") || s.contains("hy3") {
        return "hy";
    }
    if s.contains("nemotron") {
        return "nvidia";
    }
    if s.contains("step-") {
        return "stepfun";
    }
    if s.contains("minimax") {
        return "minimax";
    }
    if s.contains("grok") {
        return "xai";
    }
    if s.contains("llama") || s.contains("muse") {
        return "meta";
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

/// Synthesize subscription-backed model entries from live Orca `rateLimits` providers
/// so saturated and healthy subscription buckets compete under the same router rules.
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
                    out.push(quota_model(
                        "antigravity",
                        "antigravity/gemini-4-argon",
                        5,
                        3,
                        1_000_000,
                    ));
                }
                if has_gemini || pq.buckets.is_empty() {
                    out.push(quota_model(
                        "antigravity",
                        "antigravity/gemini-4-neon",
                        5,
                        3,
                        1_000_000,
                    ));
                    out.push(quota_model(
                        "antigravity",
                        "antigravity/gemini-4-hydrogen",
                        4,
                        2,
                        1_000_000,
                    ));
                }
                if has_claude {
                    out.push(quota_model(
                        "antigravity",
                        "antigravity/claude-opus",
                        5,
                        3,
                        1_000_000,
                    ));
                }
            }
            "claude" => {
                out.push(quota_model("claude", "claude/claude-opus", 5, 3, 1_000_000));
                out.push(quota_model(
                    "claude",
                    "claude/claude-sonnet",
                    4,
                    2,
                    1_000_000,
                ));
            }
            "codex" => {
                out.push(quota_model("codex", "codex/gpt-5-codex", 5, 3, 256_000));
            }
            "gemini" => {
                out.push(quota_model(
                    "gemini",
                    "gemini/gemini-3-pro",
                    5,
                    3,
                    1_000_000,
                ));
            }
            _ => {}
        }
    }
    out
}

fn quota_model(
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
    }
}

/// Evaluate whether `model` is allowed under `snapshot` and `threshold_pct`.
/// Returns `Ok((used_pct, bucket_name))` or `Err(reason)`.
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
            let max_pct = matched.iter().map(|b| b.used_pct).max().unwrap_or(0);
            let bucket_label = matched
                .iter()
                .max_by_key(|b| b.used_pct)
                .map(|b| b.group.clone());
            if max_pct >= threshold_pct {
                return Err(format!(
                    "antigravity bucket '{}' used {}% >= {}%",
                    bucket_label.unwrap_or_default(),
                    max_pct,
                    threshold_pct
                ));
            }
            return Ok((Some(max_pct), bucket_label));
        }
    }
    let used = pq
        .session_used_pct
        .unwrap_or(0)
        .max(pq.weekly_used_pct.unwrap_or(0))
        .max(if pq.buckets.is_empty() {
            pq.used_pct
        } else {
            0
        });
    if used >= threshold_pct {
        return Err(format!(
            "provider '{}' quota used {}% >= {}%",
            key, used, threshold_pct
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

/// Select a model route honoring live quotas, `--exclude-family`, and `VisionJudge`.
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
        if let Some(snap) = snapshot {
            match evaluate_model_quota(m, snap, opts.quota_threshold_pct) {
                Ok((pct, bucket)) => candidates.push((m, pct, bucket)),
                Err(_) => excluded_by_quota += 1,
            }
        } else {
            candidates.push((m, None, None));
        }
    }

    if candidates.is_empty() {
        return Err(RouteError::NoHealthyModel { pool });
    }
    candidates.sort_by(|(a, _, _), (b, _, _)| {
        let a_pref_slug = opts
            .preferred_slug
            .as_deref()
            .is_some_and(|s| slugs_match(&a.slug, s));
        let b_pref_slug = opts
            .preferred_slug
            .as_deref()
            .is_some_and(|s| slugs_match(&b.slug, s));
        let a_pref_prov = opts
            .prefer_providers
            .iter()
            .any(|p| p.eq_ignore_ascii_case(&a.provider));
        let b_pref_prov = opts
            .prefer_providers
            .iter()
            .any(|p| p.eq_ignore_ascii_case(&b.provider));
        b_pref_slug
            .cmp(&a_pref_slug)
            .then_with(|| compare_models_for_pool(pool, a, b))
            .then_with(|| b_pref_prov.cmp(&a_pref_prov))
    });

    let (primary, pct, bucket) = &candidates[0];
    let primary_family = model_family(&primary.provider, &primary.slug).to_string();
    let cross_provider = matches!(
        pool,
        ModelPool::FrontierReasoner | ModelPool::ArchReviewer | ModelPool::VisionJudge
    );
    let fallback = if cross_provider {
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
    };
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
    use super::*;

    fn sample_orca_json() -> &'static str {
        r#"{
          "ok": true,
          "result": {
            "rateLimits": {
              "claude": { "provider": "claude", "status": "ok", "session": {"usedPercent": 0}, "weekly": {"usedPercent": 98} },
              "codex": { "provider": "codex", "status": "ok", "session": {"usedPercent": 100}, "weekly": null },
              "opencodeGo": { "provider": "opencode-go", "status": "unavailable" },
              "antigravity": {
                "provider": "antigravity",
                "status": "ok",
                "session": {"usedPercent": 84},
                "weekly": {"usedPercent": 100},
                "buckets": [
                  {"name": "Gemini Models · Weekly", "group": "Gemini Models", "usedPercent": 54, "windowMinutes": 10080},
                  {"name": "Gemini Models · Five Hour", "group": "Gemini Models", "usedPercent": 84, "windowMinutes": 300},
                  {"name": "Claude and GPT models · Five Hour", "group": "Claude and GPT models", "usedPercent": 0, "windowMinutes": 300},
                  {"name": "Gemini 4 Argon", "group": "Gemini 4 Argon", "usedPercent": 100, "windowMinutes": 10080}
                ]
              }
            }
          }
        }"#
    }

    #[test]
    fn test_live_quota_excludes_saturated_providers_and_buckets() {
        let parsed = parse_orca_account_list_json(sample_orca_json(), 1000, "test");
        assert!(parsed.is_ok());
        if let Ok(snap) = parsed {
            let mut models = synthesize_quota_models(&snap);
            models.push(DiscoveredModel {
                provider: "opencode-go".to_string(),
                slug: "opencode-go/gpt-6-luna".to_string(),
                available: true,
                is_deprecated: false,
                status_code: Some(200),
                capability_tier: 5,
                cost_tier: 3,
                context_window: 128_000,
                hit_rate_bps: None,
                supports_vision: true,
            });
            let dec = select_model_route_with_quotas(
                ModelPool::FrontierReasoner,
                &models,
                Some(&snap),
                &RouteOptions::default(),
            );
            assert!(dec.is_ok());
            if let Ok(d) = dec {
                assert!(
                    d.excluded_by_quota >= 5,
                    "claude(2) + codex(1) + argon(1) + opencode-go(1) must be excluded: {d:?}"
                );
                assert_eq!(d.primary, "antigravity/claude-opus");
                assert_eq!(d.primary_quota_used_pct, Some(0));
            }
            let cross = select_model_route_with_quotas(
                ModelPool::FrontierReasoner,
                &models,
                Some(&snap),
                &RouteOptions {
                    exclude_families: vec!["anthropic".to_string()],
                    ..RouteOptions::default()
                },
            );
            assert!(cross.is_ok());
            if let Ok(c) = cross {
                assert_eq!(c.primary, "antigravity/gemini-4-neon");
                assert_eq!(c.primary_family, "gemini");
                assert_eq!(c.primary_quota_used_pct, Some(84));
                assert!(c.excluded_by_family >= 1);
            }
            let strict_80 = select_model_route_with_quotas(
                ModelPool::FrontierReasoner,
                &models,
                Some(&snap),
                &RouteOptions {
                    exclude_families: vec!["anthropic".to_string()],
                    quota_threshold_pct: 80,
                    ..RouteOptions::default()
                },
            );
            assert!(strict_80.is_err(), "84% Gemini must fail threshold 80%");
        }
    }

    #[test]
    fn test_vision_judge_never_selects_non_vision_model() {
        let blind = vec![DiscoveredModel {
            provider: "cent-ai".to_string(),
            slug: "cent-ai/hy4-flash-free".to_string(),
            available: true,
            is_deprecated: false,
            status_code: Some(200),
            capability_tier: 5,
            cost_tier: 0,
            context_window: 128_000,
            hit_rate_bps: Some(9000),
            supports_vision: false,
        }];
        let err = select_model_route_with_quotas(
            ModelPool::VisionJudge,
            &blind,
            None,
            &RouteOptions::default(),
        );
        assert_eq!(
            err,
            Err(RouteError::NoHealthyModel {
                pool: ModelPool::VisionJudge
            })
        );
        let mut mixed = blind;
        mixed.push(quota_model(
            "nvidia",
            "nvidia/stepfun-ai/step-5-preview",
            5,
            2,
            1_000_000,
        ));
        let ok = select_model_route_with_quotas(
            ModelPool::VisionJudge,
            &mixed,
            None,
            &RouteOptions::default(),
        );
        assert!(ok.is_ok());
        if let Ok(sel) = ok {
            assert_eq!(sel.primary, "nvidia/stepfun-ai/step-5-preview");
        }
    }
}
