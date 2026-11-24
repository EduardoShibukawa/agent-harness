//! Pure sans-IO discovery parsers and quota checks for Cent AI and DeepSeek cloud
//! providers. All functions take already-fetched JSON (stdout of `curl`/subprocess)
//! and return plain data; no I/O, async runtime, or HTTP client lives here.

use crate::{DiscoveredModel, QuotaSnapshot};
use serde_json::Value;

/// Provider identifier used across discovery, routing, and quota snapshots.
pub const CENTAI_PROVIDER: &str = "cent-ai";
pub const DEEPSEEK_PROVIDER: &str = "deepseek";
/// Default context window reported for Cent AI hosted models.
pub const CENTAI_DEFAULT_CONTEXT: u32 = 128_000;
/// Default context window reported for DeepSeek hosted models.
pub const DEEPSEEK_DEFAULT_CONTEXT: u32 = 65_536;

/// Parse a Cent AI `/v1/models` response (OpenAI-compatible envelope) into
/// free-tier `DiscoveredModel`s. Models whose slug contains `free` or `qwen`
/// are surfaced with `cost_tier = 0` so the router can prefer them.
pub fn parse_centai_models_json(raw: &str) -> Result<Vec<DiscoveredModel>, String> {
    let val: Value = serde_json::from_str(raw.trim())
        .map_err(|e| format!("invalid Cent AI models JSON: {e}"))?;
    let empty = Vec::new();
    let entries = val
        .get("data")
        .and_then(Value::as_array)
        .or_else(|| val.as_array())
        .unwrap_or(&empty);
    let mut out = Vec::new();
    for entry in entries {
        let Some(id) = entry.get("id").and_then(Value::as_str) else {
            continue;
        };
        let Some(model) = centai_model_from_slug(id) else {
            continue;
        };
        out.push(model);
    }
    Ok(out)
}

/// Build a Cent AI `DiscoveredModel` from a model id, or `None` when the id is
/// not a free/Qwen candidate the router should consider.
pub fn centai_model_from_slug(id: &str) -> Option<DiscoveredModel> {
    let lower = id.to_ascii_lowercase();
    if !(lower.contains("free") || lower.contains("qwen")) {
        return None;
    }
    let slug = if id.contains('/') {
        id.to_string()
    } else {
        format!("{CENTAI_PROVIDER}/{id}")
    };
    let mut model = crate::classify_discovered_model(
        CENTAI_PROVIDER.to_string(),
        slug,
        CENTAI_DEFAULT_CONTEXT,
        false,
    );
    // Free pool: keep cost at zero regardless of `flash`/`mini` heuristics.
    model.cost_tier = 0;
    model.available = true;
    model.is_deprecated = false;
    model.status_code = Some(200);
    model.runtime = "centai".to_string();
    Some(model)
}

/// Parse a DeepSeek model list (OMP `models --json` output, an array or an
/// OpenAI-style `{data: [...]}` envelope) into `DiscoveredModel`s. Paid tier
/// (`cost_tier = 1`) with reasoning models classified for ArchReviewer duty.
pub fn parse_deepseek_models_json(raw: &str) -> Result<Vec<DiscoveredModel>, String> {
    let val: Value = serde_json::from_str(raw.trim())
        .map_err(|e| format!("invalid DeepSeek models JSON: {e}"))?;
    let empty = Vec::new();
    let entries = val
        .as_array()
        .or_else(|| val.get("data").and_then(Value::as_array))
        .or_else(|| val.get("models").and_then(Value::as_array))
        .unwrap_or(&empty);
    let mut out = Vec::new();
    for entry in entries {
        let id = entry
            .get("id")
            .or_else(|| entry.get("model"))
            .or_else(|| entry.get("name"))
            .and_then(Value::as_str);
        let Some(id) = id else {
            continue;
        };
        let Some(model) = deepseek_model_from_slug(id) else {
            continue;
        };
        out.push(model);
    }
    Ok(out)
}

/// Build a DeepSeek `DiscoveredModel` from a model id, or `None` when the id
/// does not look like a DeepSeek model.
pub fn deepseek_model_from_slug(id: &str) -> Option<DiscoveredModel> {
    let lower = id.to_ascii_lowercase();
    if !lower.contains("deepseek") {
        return None;
    }
    let slug = if id.contains('/') {
        id.to_string()
    } else {
        format!("{DEEPSEEK_PROVIDER}/{id}")
    };
    let reasoning = lower.contains("reasoner") || lower.contains("r1");
    let thinking = lower.contains("think");
    let mut model = crate::classify_discovered_model(
        DEEPSEEK_PROVIDER.to_string(),
        slug,
        DEEPSEEK_DEFAULT_CONTEXT,
        thinking,
    );
    if reasoning && model.capability_tier < 3 {
        model.capability_tier = 3; // ArchReviewer tier
    }
    model.cost_tier = 1; // paid, low cost
    model.available = true;
    model.is_deprecated = false;
    model.status_code = Some(200);
    model.runtime = "omp".to_string();
    Some(model)
}

/// Pure quota check for a Cent AI `/v1/quota` payload. A provider is
/// available when `free_remaining > 0`; the raw values are surfaced for
/// display and escalation decisions.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct QuotaCheck {
    pub provider: String,
    pub available: bool,
    pub remaining_requests: Option<u64>,
    pub remaining_tokens: Option<u64>,
    /// Epoch seconds when the quota window resets, when the provider reports it.
    pub reset_at_epoch_secs: Option<u64>,
}

impl QuotaCheck {
    /// Convert this check into a single-provider [`QuotaSnapshot`] so the
    /// existing quota-aware router can consume it without special cases.
    pub fn to_snapshot(&self, now_epoch_secs: u64) -> QuotaSnapshot {
        let used_pct = match self.remaining_requests {
            Some(remaining) if remaining > 0 => 0,
            Some(_) => 100,
            None => 0,
        };
        QuotaSnapshot {
            captured_epoch_secs: now_epoch_secs,
            source: format!("{}-quota", self.provider),
            providers: vec![crate::ProviderQuota {
                provider: self.provider.to_ascii_lowercase(),
                status: if self.available { "ok" } else { "exhausted" }.to_string(),
                session_used_pct: Some(used_pct),
                weekly_used_pct: None,
                used_pct,
                buckets: Vec::new(),
            }],
        }
    }
}

use serde::{Deserialize, Serialize};

/// Parse a Cent AI quota response into a [`QuotaCheck`]. Accepts either a bare
/// `{"free_remaining": n, ...}` object or `{"data": {...}}` / `{"quota": {...}}`
/// envelopes. Unknown shapes yield an exhausted check rather than an error so
/// routing fails safe toward other providers.
pub fn parse_centai_quota_json(raw: &str) -> Result<QuotaCheck, String> {
    let val: Value =
        serde_json::from_str(raw.trim()).map_err(|e| format!("invalid Cent AI quota JSON: {e}"))?;
    let obj = val
        .get("data")
        .and_then(Value::as_object)
        .or_else(|| val.get("quota").and_then(Value::as_object))
        .or_else(|| val.as_object());
    let Some(obj) = obj else {
        return Ok(QuotaCheck {
            provider: CENTAI_PROVIDER.to_string(),
            available: false,
            remaining_requests: None,
            remaining_tokens: None,
            reset_at_epoch_secs: None,
        });
    };
    let remaining_requests = obj
        .get("free_remaining")
        .or_else(|| obj.get("remaining_requests"))
        .or_else(|| obj.get("requests_remaining"))
        .and_then(Value::as_u64);
    let remaining_tokens = obj
        .get("remaining_tokens")
        .or_else(|| obj.get("free_tokens"))
        .and_then(Value::as_u64);
    let reset_at = obj
        .get("reset_at")
        .or_else(|| obj.get("reset_epoch_secs"))
        .and_then(Value::as_u64);
    let available = remaining_requests.unwrap_or(0) > 0 || remaining_tokens.unwrap_or(0) > 0;
    Ok(QuotaCheck {
        provider: CENTAI_PROVIDER.to_string(),
        available,
        remaining_requests,
        remaining_tokens,
        reset_at_epoch_secs: reset_at,
    })
}

/// Parse a DeepSeek balance/quota response (`{"balance": "12.34", ...}` or
/// `{"is_available": bool}`) into a [`QuotaCheck`] against the DeepSeek provider.
pub fn parse_deepseek_quota_json(raw: &str) -> Result<QuotaCheck, String> {
    let val: Value = serde_json::from_str(raw.trim())
        .map_err(|e| format!("invalid DeepSeek quota JSON: {e}"))?;
    let obj = val
        .get("data")
        .and_then(Value::as_object)
        .or_else(|| {
            val.get("balance_infos")
                .and_then(Value::as_array)
                .and_then(|a| a.first())
                .and_then(Value::as_object)
        })
        .or_else(|| val.as_object());
    let Some(obj) = obj else {
        return Ok(QuotaCheck {
            provider: DEEPSEEK_PROVIDER.to_string(),
            available: false,
            remaining_requests: None,
            remaining_tokens: None,
            reset_at_epoch_secs: None,
        });
    };
    let explicit = obj
        .get("is_available")
        .or_else(|| obj.get("available"))
        .and_then(Value::as_bool);
    let balance = obj
        .get("balance")
        .and_then(Value::as_str)
        .and_then(|s| s.trim().parse::<f64>().ok())
        .or_else(|| obj.get("total_balance").and_then(Value::as_f64));
    let remaining_tokens = obj.get("remaining_tokens").and_then(Value::as_u64);
    let available = match explicit {
        Some(flag) => flag && balance.map(|b| b > 0.0).unwrap_or(true),
        None => balance.map(|b| b > 0.0).unwrap_or(false) || remaining_tokens.unwrap_or(0) > 0,
    };
    Ok(QuotaCheck {
        provider: DEEPSEEK_PROVIDER.to_string(),
        available,
        remaining_requests: None,
        remaining_tokens,
        reset_at_epoch_secs: None,
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn test_parse_centai_models_json_free_and_qwen_only() -> Result<(), String> {
        let raw = r#"{"object":"list","data":[
            {"id":"qwen3:8b-flash-free","object":"model","owned_by":"cent"},
            {"id":"qwen3:14b-free","object":"model","owned_by":"cent"},
            {"id":"deepseek-v4-pro","object":"model","owned_by":"cent"},
            {"id":"hy4-flash-free","object":"model","owned_by":"cent"}
        ]}"#;
        let models =
            parse_centai_models_json(raw).map_err(|e| format!("parse centai models: {e:?}"))?;
        let slugs: Vec<&str> = models.iter().map(|m| m.slug.as_str()).collect();
        assert_eq!(
            slugs,
            vec![
                "cent-ai/qwen3:8b-flash-free",
                "cent-ai/qwen3:14b-free",
                "cent-ai/hy4-flash-free"
            ]
        );
        for m in &models {
            assert_eq!(m.provider, "cent-ai");
            assert_eq!(m.cost_tier, 0, "free tier");
            assert!(m.available);
            assert_eq!(m.status_code, Some(200));
            assert_eq!(m.runtime, "centai");
            assert_eq!(m.context_window, CENTAI_DEFAULT_CONTEXT);
        }
        let arr_form =
            parse_centai_models_json(r#"[{"id":"qwen3:8b-flash-free"},{"id":"gpt-6-luna-free"}]"#)
                .map_err(|e| format!("array envelope: {e:?}"))?;
        assert_eq!(arr_form.len(), 2);
        assert!(parse_centai_models_json("not json").is_err());
        Ok(())
    }

    #[test]
    fn test_parse_deepseek_models_json_reasoner_tier_and_cost() -> Result<(), String> {
        let raw = r#"[{"id":"deepseek-chat"},{"id":"deepseek-reasoner"},{"id":"gpt-5"}]"#;
        let models =
            parse_deepseek_models_json(raw).map_err(|e| format!("parse deepseek models: {e:?}"))?;
        assert_eq!(models.len(), 2);
        assert_eq!(models[0].slug, "deepseek/deepseek-chat");
        assert!(
            models[0].capability_tier >= 2,
            "chat model is BulkCoder-capable"
        );
        assert_eq!(models[0].cost_tier, 1);
        assert_eq!(models[0].runtime, "omp");
        assert_eq!(models[1].slug, "deepseek/deepseek-reasoner");
        assert!(
            models[1].capability_tier >= 3,
            "reasoner is ArchReviewer tier"
        );
        let envelope = parse_deepseek_models_json(
            r#"{"data":[{"id":"deepseek-r1"},{"id":"deepseek-coder"}]}"#,
        )
        .map_err(|e| format!("envelope: {e:?}"))?;
        assert_eq!(envelope.len(), 2);
        assert!(envelope[0].capability_tier >= 3);
        assert!(parse_deepseek_models_json("[]")
            .map_err(|e| format!("{e:?}"))?
            .is_empty());
        Ok(())
    }

    #[test]
    fn test_centai_quota_check_availability_and_snapshot() -> Result<(), String> {
        let ok = parse_centai_quota_json(r#"{"free_remaining": 42}"#)
            .map_err(|e| format!("quota: {e:?}"))?;
        assert!(ok.available);
        assert_eq!(ok.remaining_requests, Some(42));
        assert_eq!(ok.provider, "cent-ai");
        let snap = ok.to_snapshot(1_000);
        assert_eq!(snap.providers.len(), 1);
        assert_eq!(snap.providers[0].provider, "cent-ai");
        assert_eq!(snap.providers[0].status, "ok");
        let empty = parse_centai_quota_json(r#"{"free_remaining": 0}"#)
            .map_err(|e| format!("quota: {e:?}"))?;
        assert!(!empty.available);
        let snap_empty = empty.to_snapshot(1_000);
        assert_eq!(snap_empty.providers[0].status, "exhausted");
        assert_eq!(snap_empty.providers[0].used_pct, 100);
        // Unknown shape fails safe as exhausted, not an error.
        let unknown =
            parse_centai_quota_json(r#"{"weird": true}"#).map_err(|e| format!("quota: {e:?}"))?;
        assert!(!unknown.available);
        let envelope = parse_centai_quota_json(r#"{"data":{"free_remaining":5,"reset_at":99}}"#)
            .map_err(|e| format!("quota: {e:?}"))?;
        assert!(envelope.available);
        assert_eq!(envelope.reset_at_epoch_secs, Some(99));
        Ok(())
    }

    #[test]
    fn test_deepseek_quota_check_balance_and_flag() -> Result<(), String> {
        let paid = parse_deepseek_quota_json(r#"{"is_available":true,"balance":"12.50"}"#)
            .map_err(|e| format!("quota: {e:?}"))?;
        assert!(paid.available);
        assert_eq!(paid.provider, "deepseek");
        let broke = parse_deepseek_quota_json(r#"{"is_available":true,"balance":"0.00"}"#)
            .map_err(|e| format!("quota: {e:?}"))?;
        assert!(!broke.available);
        let tokens = parse_deepseek_quota_json(r#"{"remaining_tokens": 100}"#)
            .map_err(|e| format!("quota: {e:?}"))?;
        assert!(tokens.available);
        let balance_infos = parse_deepseek_quota_json(
            r#"{"balance_infos":[{"currency":"CNY","total_balance":3.5}]}"#,
        )
        .map_err(|e| format!("quota: {e:?}"))?;
        assert!(balance_infos.available);
        assert!(parse_deepseek_quota_json("nope").is_err());
        Ok(())
    }
}
