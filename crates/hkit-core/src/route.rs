//! Sans-IO model routing, escalation policy, and Laya calibration evaluation.

use crate::{
    DiscoveredModel, HookDecision, LayaDecision, LayaWeights, ModelPool, RouteError, RouteSelection,
};
use std::cmp::Ordering;

/// Select primary and fallback models for a pool without hardcoded slugs.
pub fn select_model_route(
    pool: ModelPool,
    discovered: &[DiscoveredModel],
    failed_slugs: &[String],
) -> Result<RouteSelection, RouteError> {
    let mut healthy: Vec<&DiscoveredModel> = discovered
        .iter()
        .filter(|m| {
            m.available
                && !m.is_deprecated
                && m.status_code.unwrap_or(200) < 400
                && (pool != ModelPool::VisionJudge || m.supports_vision)
                && !failed_slugs.iter().any(|f| slugs_match(&m.slug, f))
        })
        .collect();
    if healthy.is_empty() {
        return Err(RouteError::NoHealthyModel { pool });
    }
    healthy.sort_by(|a, b| compare_models_for_pool(pool, a, b));
    let primary = healthy[0];
    let cross_provider = matches!(
        pool,
        ModelPool::FrontierReasoner | ModelPool::ArchReviewer | ModelPool::VisionJudge
    );
    let fallback = if cross_provider {
        healthy
            .iter()
            .skip(1)
            .find(|m| m.provider != primary.provider)
            .or_else(|| healthy.get(1))
            .map(|m| m.slug.clone())
    } else {
        healthy.get(1).map(|m| m.slug.clone())
    };
    Ok(RouteSelection {
        pool,
        primary: primary.slug.clone(),
        fallback,
        candidates_considered: healthy.len(),
    })
}

/// Escalate on failures, large diffs, or security changes; terminal pools never downgrade.
pub fn evaluate_escalation_policy(
    current_pool: ModelPool,
    consecutive_failures: u32,
    diff_files_count: u32,
    touches_security_or_schema: bool,
) -> ModelPool {
    if matches!(
        current_pool,
        ModelPool::FrontierReasoner | ModelPool::ArchReviewer | ModelPool::VisionJudge
    ) {
        return current_pool;
    }
    let should_escalate =
        consecutive_failures >= 2 || diff_files_count > 6 || touches_security_or_schema;
    if !should_escalate {
        return current_pool;
    }
    match current_pool {
        ModelPool::FastScout => ModelPool::BulkCoder,
        ModelPool::BulkCoder => ModelPool::FrontierReasoner,
        ModelPool::FrontierReasoner | ModelPool::ArchReviewer | ModelPool::VisionJudge => {
            current_pool
        }
    }
}

impl Default for LayaWeights {
    fn default() -> Self {
        Self {
            error_weight_bps: 450,
            thrash_weight_bps: 400,
            deny_weight_bps: 400,
            rework_weight_bps: 350,
            escalate_threshold_bps: 900,
            sample_size: 0,
        }
    }
}

/// Escalate-only on risk/criticality or insufficient samples; never downgrade terminal pools.
pub fn evaluate_laya_escalation(
    current_pool: ModelPool,
    weights: &LayaWeights,
    errors: u32,
    thrash: u32,
    denies: u32,
    rework: u32,
    touches_critical: bool,
) -> LayaDecision {
    let risk_score_bps = errors
        .saturating_mul(weights.error_weight_bps)
        .saturating_add(thrash.saturating_mul(weights.thrash_weight_bps))
        .saturating_add(denies.saturating_mul(weights.deny_weight_bps))
        .saturating_add(rework.saturating_mul(weights.rework_weight_bps));
    let fallback_triggered = weights.sample_size < 200;
    let should_escalate =
        fallback_triggered || risk_score_bps >= weights.escalate_threshold_bps || touches_critical;
    let terminal = matches!(
        current_pool,
        ModelPool::FrontierReasoner | ModelPool::ArchReviewer | ModelPool::VisionJudge
    );
    let (recommended_pool, escalated) = if terminal {
        (current_pool, false)
    } else if should_escalate {
        match current_pool {
            ModelPool::FastScout => (ModelPool::BulkCoder, true),
            ModelPool::BulkCoder => (ModelPool::FrontierReasoner, true),
            ModelPool::FrontierReasoner | ModelPool::ArchReviewer | ModelPool::VisionJudge => {
                (current_pool, false)
            }
        }
    } else {
        (current_pool, false)
    };
    LayaDecision {
        current_pool,
        recommended_pool,
        risk_score_bps,
        escalate_threshold_bps: weights.escalate_threshold_bps,
        escalated,
        fallback_triggered,
        mode: "escalate_only".to_string(),
    }
}

/// Flag token-tax hotspots for de-slopping with human review; auto-merge is prohibited.
pub fn evaluate_curation_hotspot(
    pain_score: u64,
    rework_count: u64,
    file_lines: u32,
) -> HookDecision {
    if pain_score >= 100 || rework_count >= 10 || file_lines > 800 {
        return HookDecision::deny(
            "HG-CURATE-HOTSPOT",
            format!(
                "token-tax hotspot detected (pain={pain_score}, rework={rework_count}, lines={file_lines})"
            ),
            "Schedule surgical de-slop / module split with human review; auto-merge is prohibited.",
        );
    }
    HookDecision::allow(
        "HG-CURATE-OK",
        format!(
            "module within token-tax thresholds (pain={pain_score}, rework={rework_count}, lines={file_lines})"
        ),
    )
}

/// Classify a model by provider, slug, context, and thinking; `30b` is not frontier.
pub fn classify_discovered_model(
    provider: String,
    slug: String,
    context_window: u32,
    thinking: bool,
) -> DiscoveredModel {
    let lower = slug.to_ascii_lowercase();
    let frontier_tokens = [
        "opus",
        "claude-opus",
        "argon",
        "gemini-4",
        "gemini-3",
        "gpt-6",
        "gpt-5",
        "o3",
        "o4",
    ];
    let strong_tokens = [
        "sonnet",
        "claude-sonnet",
        "fable",
        "codex",
        "550b",
        "ultra",
        "step-5",
        "deepseek-r1",
    ];
    let mid_tokens = ["120b", "coder", "35b", "32b", "30b", "hy4", "deepseek"];
    let small_tokens = ["mini", "4b", "7b", "8b"];
    let mut capability_tier: u8 = if lower.contains("gpt-5")
        || lower.contains("gpt-6")
        || is_standalone_token(&lower, "o3")
        || is_standalone_token(&lower, "o4")
        || frontier_tokens
            .iter()
            .any(|t| !matches!(*t, "gpt-5" | "gpt-6" | "o3" | "o4") && lower.contains(t))
    {
        5
    } else if strong_tokens.iter().any(|t| lower.contains(t)) {
        4
    } else if mid_tokens.iter().any(|t| lower.contains(t)) {
        3
    } else if small_tokens.iter().any(|t| lower.contains(t)) {
        1
    } else {
        2
    };
    if thinking && capability_tier < 5 {
        capability_tier += 1;
    }
    let cost_tier: u8 =
        if lower.contains("-free") || lower.contains(":free") || provider == "ollama" {
            0
        } else if lower.contains("flash") || lower.contains("mini") || lower.contains("lite") {
            1
        } else if capability_tier == 5 {
            3
        } else {
            2
        };
    let supports_vision = infer_vision(&lower);
    DiscoveredModel {
        provider,
        slug,
        available: true,
        is_deprecated: false,
        status_code: None,
        capability_tier,
        cost_tier,
        context_window,
        hit_rate_bps: None,
        supports_vision,
        runtime: String::new(),
    }
}

fn infer_vision(lower: &str) -> bool {
    [
        "vision",
        "-vl",
        "vl-",
        "omni",
        "gemini-",
        "argon",
        "neon",
        "hydrogen",
        "claude-",
        "gpt-5",
        "gpt-6",
        "gemma-3",
        "qwen3.8",
        "step-5",
        "glm-5.3",
        "minimax-m3",
    ]
    .iter()
    .any(|tok| lower.contains(tok))
}

fn is_standalone_token(lower: &str, token: &str) -> bool {
    let mut rest = lower;
    while let Some(pos) = rest.find(token) {
        let before = rest[..pos].chars().last();
        let after = rest[pos + token.len()..].chars().next();
        let boundary = |c: Option<char>| c.is_none_or(|c| !c.is_ascii_alphanumeric());
        if boundary(before) && boundary(after) {
            return true;
        }
        rest = &rest[pos + token.len()..];
    }
    false
}

pub(crate) fn slugs_match(discovered_slug: &str, failed_slug: &str) -> bool {
    let norm = |s: &str| s.trim().to_ascii_lowercase().replace(':', "-");
    let d = norm(discovered_slug);
    let f = norm(failed_slug);
    !f.is_empty() && (d == f || d.ends_with(&format!("/{f}")))
}

fn is_cloud_free(m: &DiscoveredModel) -> bool {
    m.cost_tier == 0 && m.provider != "ollama" && m.slug.to_ascii_lowercase().contains("-free")
}

/// Unverified pay-per-token entries never outrank quota-backed or `$0` models.
pub(crate) fn is_unverified_payg(m: &DiscoveredModel) -> bool {
    m.cost_tier > 0
        && matches!(
            m.provider.to_ascii_lowercase().as_str(),
            "openrouter" | "opencode" | "nvidia"
        )
}

/// Order two models for a pool: subscription/frontier first, then hit rate, context, cost, slug.
pub fn compare_models_for_pool(
    pool: ModelPool,
    a: &DiscoveredModel,
    b: &DiscoveredModel,
) -> Ordering {
    match pool {
        ModelPool::FrontierReasoner | ModelPool::ArchReviewer | ModelPool::VisionJudge => {
            is_unverified_payg(a)
                .cmp(&is_unverified_payg(b))
                .then_with(|| b.capability_tier.cmp(&a.capability_tier))
                .then_with(|| (b.cost_tier >= 2).cmp(&(a.cost_tier >= 2)))
                .then_with(|| {
                    b.hit_rate_bps
                        .unwrap_or(0)
                        .cmp(&a.hit_rate_bps.unwrap_or(0))
                })
                .then_with(|| b.context_window.cmp(&a.context_window))
                .then_with(|| b.cost_tier.cmp(&a.cost_tier))
                .then_with(|| a.slug.cmp(&b.slug))
        }
        ModelPool::BulkCoder => {
            let a_capable = a.capability_tier >= 2;
            let b_capable = b.capability_tier >= 2;
            b_capable
                .cmp(&a_capable)
                .then_with(|| a.cost_tier.cmp(&b.cost_tier))
                .then_with(|| is_cloud_free(b).cmp(&is_cloud_free(a)))
                .then_with(|| {
                    b.hit_rate_bps
                        .unwrap_or(0)
                        .cmp(&a.hit_rate_bps.unwrap_or(0))
                })
                .then_with(|| b.capability_tier.cmp(&a.capability_tier))
                .then_with(|| b.context_window.cmp(&a.context_window))
                .then_with(|| a.slug.cmp(&b.slug))
        }
        ModelPool::FastScout => a
            .cost_tier
            .cmp(&b.cost_tier)
            .then_with(|| b.capability_tier.cmp(&a.capability_tier))
            .then_with(|| b.context_window.cmp(&a.context_window))
            .then_with(|| a.slug.cmp(&b.slug)),
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::Decision;

    fn dm(provider: &str, slug: &str, tier: u8, cost: u8) -> DiscoveredModel {
        DiscoveredModel {
            provider: provider.to_string(),
            slug: slug.to_string(),
            available: true,
            is_deprecated: false,
            status_code: Some(200),
            capability_tier: tier,
            cost_tier: cost,
            context_window: 128_000,
            hit_rate_bps: None,
            supports_vision: false,
            runtime: String::new(),
        }
    }

    #[test]
    fn test_select_model_route_filters_failed_and_404_slugs() {
        let models = vec![
            dm("cent-ai", "cent-ai/deepseek-v4.1-flash-free", 3, 0),
            dm("cent-ai", "cent-ai/hy4-flash-free", 2, 0),
            dm("anthropic", "anthropic/opus-tier", 5, 4),
            dm("openai", "openai/codex-tier", 4, 3),
        ];
        let mut broken = models.clone();
        broken[0].status_code = Some(404);
        let failed = vec!["deepseek-v4.1-flash:free".to_string()];
        let res_frontier = select_model_route(ModelPool::FrontierReasoner, &broken, &failed);
        assert!(res_frontier.is_ok());
        if let Ok(sel) = res_frontier {
            assert_eq!(sel.primary, "anthropic/opus-tier");
            assert_eq!(sel.fallback.as_deref(), Some("openai/codex-tier"));
            assert_eq!(sel.candidates_considered, 3);
        }
        let res_bulk = select_model_route(ModelPool::BulkCoder, &broken, &failed);
        assert!(res_bulk.is_ok());
        if let Ok(sel) = res_bulk {
            assert_eq!(sel.primary, "cent-ai/hy4-flash-free");
        }
        let all_failed = vec![
            "cent-ai/hy4-flash-free".to_string(),
            "anthropic/opus-tier".to_string(),
            "openai/codex-tier".to_string(),
        ];
        assert_eq!(
            select_model_route(ModelPool::FastScout, &broken, &all_failed),
            Err(RouteError::NoHealthyModel {
                pool: ModelPool::FastScout
            })
        );
    }

    #[test]
    fn test_arch_reviewer_cross_provider_fallback() {
        let models = vec![
            dm("anthropic", "anthropic/opus-a", 5, 3),
            dm("anthropic", "anthropic/sonnet-b", 4, 2),
            dm("openai", "openai/codex-tier", 4, 3),
        ];
        let sel = select_model_route(ModelPool::ArchReviewer, &models, &[]);
        assert!(sel.is_ok());
        if let Ok(sel) = sel {
            assert_eq!(sel.primary, "anthropic/opus-a");
            assert_eq!(sel.fallback.as_deref(), Some("openai/codex-tier"));
        }
    }

    #[test]
    fn test_vision_judge_never_selects_non_vision_model() {
        let mut blind = dm("cent-ai", "cent-ai/hy4-flash-free", 3, 0);
        blind.hit_rate_bps = Some(9000);
        assert_eq!(
            select_model_route(ModelPool::VisionJudge, &[blind.clone()], &[]),
            Err(RouteError::NoHealthyModel {
                pool: ModelPool::VisionJudge
            })
        );
        let mut seen = dm("nvidia", "nvidia/stepfun-ai/step-5-preview", 5, 2);
        seen.supports_vision = true;
        let ok = select_model_route(ModelPool::VisionJudge, &[blind, seen], &[]);
        assert_eq!(
            ok.map(|s| s.primary),
            Ok("nvidia/stepfun-ai/step-5-preview".into())
        );
    }

    #[test]
    fn test_unverified_payg_never_outranks_subscription_models() {
        let mut payg = dm("openrouter", "openrouter/openai/gpt-5.4", 5, 3);
        payg.supports_vision = true;
        let mut neon = dm("antigravity", "antigravity/gemini-4-neon", 4, 0);
        neon.supports_vision = true;
        let mut opus = dm("antigravity", "antigravity/claude-opus", 5, 0);
        opus.supports_vision = true;
        let models = vec![payg, neon, opus];
        assert!(is_unverified_payg(&models[0]));
        for pool in [ModelPool::FrontierReasoner, ModelPool::VisionJudge] {
            let sel = select_model_route(pool, &models, &[]);
            assert_eq!(sel.map(|s| s.primary), Ok("antigravity/claude-opus".into()));
        }
    }

    #[test]
    fn test_bulk_coder_prioritizes_hy4_flash_free_and_hit_rate_bps() {
        let models = vec![
            dm("ollama", "ollama/deepseek-coder-v2:16b", 3, 0),
            dm("opencode", "opencode/hy4-flash-free", 3, 0),
            dm("cent-ai", "cent-ai/hy4-flash-free", 3, 0),
        ];
        let mut ranked = models.clone();
        ranked[2].hit_rate_bps = Some(8489);
        let sel = select_model_route(ModelPool::BulkCoder, &ranked, &[]);
        assert_eq!(
            sel.map(|s| (s.primary, s.fallback)),
            Ok((
                "cent-ai/hy4-flash-free".into(),
                Some("opencode/hy4-flash-free".into())
            ))
        );
        let mut tie = ranked.clone();
        tie[1].hit_rate_bps = Some(9000);
        let sel2 = select_model_route(ModelPool::BulkCoder, &tie, &[]);
        assert_eq!(
            sel2.map(|s| s.primary),
            Ok("opencode/hy4-flash-free".into())
        );
    }

    #[test]
    fn test_evaluate_escalation_policy_and_curation_hotspot() {
        assert_eq!(
            evaluate_escalation_policy(ModelPool::FastScout, 2, 0, false),
            ModelPool::BulkCoder
        );
        assert_eq!(
            evaluate_escalation_policy(ModelPool::FastScout, 0, 7, false),
            ModelPool::BulkCoder
        );
        assert_eq!(
            evaluate_escalation_policy(ModelPool::BulkCoder, 0, 0, true),
            ModelPool::FrontierReasoner
        );
        assert_eq!(
            evaluate_escalation_policy(ModelPool::FastScout, 1, 6, false),
            ModelPool::FastScout
        );
        assert_eq!(
            evaluate_escalation_policy(ModelPool::FrontierReasoner, 9, 99, true),
            ModelPool::FrontierReasoner
        );
        assert_eq!(
            evaluate_curation_hotspot(100, 0, 100).decision,
            Decision::Deny
        );
        assert_eq!(
            evaluate_curation_hotspot(0, 10, 100).decision,
            Decision::Deny
        );
        assert_eq!(
            evaluate_curation_hotspot(0, 0, 801).decision,
            Decision::Deny
        );
        assert_eq!(
            evaluate_curation_hotspot(99, 9, 800).decision,
            Decision::Allow
        );
    }

    #[test]
    fn test_classify_discovered_model_tiers() {
        let opus =
            classify_discovered_model("anthropic".into(), "claude-opus-4".into(), 200_000, false);
        assert_eq!(opus.capability_tier, 5);
        assert_eq!(opus.cost_tier, 3);
        let gpt = classify_discovered_model("openai".into(), "gpt-5-turbo".into(), 128_000, false);
        assert_eq!(gpt.capability_tier, 5);
        let o3 = classify_discovered_model("openai".into(), "o3-mini".into(), 128_000, false);
        assert_eq!(o3.capability_tier, 5);
        let not_o3 =
            classify_discovered_model("x".into(), "qwen-30b-instruct".into(), 128_000, false);
        assert_eq!(not_o3.capability_tier, 3);
        let sonnet =
            classify_discovered_model("anthropic".into(), "claude-sonnet-4".into(), 200_000, false);
        assert_eq!(sonnet.capability_tier, 4);
        let free = classify_discovered_model(
            "cent-ai".into(),
            "cent-ai/hy4-flash-free".into(),
            128_000,
            false,
        );
        assert_eq!(free.capability_tier, 3);
        assert_eq!(free.cost_tier, 0);
        let tiny = classify_discovered_model("ollama".into(), "qwen-7b".into(), 32_000, false);
        assert_eq!(tiny.capability_tier, 1);
        assert_eq!(tiny.cost_tier, 0);
        let thought = classify_discovered_model("x".into(), "qwen-32b".into(), 128_000, true);
        assert_eq!(thought.capability_tier, 4);
    }

    #[test]
    fn test_laya_default_one_error_no_escalation_two_escalate() {
        let w = LayaWeights::default();
        assert_eq!(w.error_weight_bps, 450);
        assert_eq!(w.escalate_threshold_bps, 900);
        let calibrated = LayaWeights {
            sample_size: 200,
            ..LayaWeights::default()
        };
        let one = evaluate_laya_escalation(ModelPool::FastScout, &calibrated, 1, 0, 0, 0, false);
        assert_eq!(one.risk_score_bps, 450);
        assert!(!one.fallback_triggered);
        assert!(!one.escalated);
        let two = evaluate_laya_escalation(ModelPool::FastScout, &calibrated, 2, 0, 0, 0, false);
        assert_eq!(two.risk_score_bps, 900);
        assert!(two.escalated);
    }

    #[test]
    fn test_evaluate_laya_escalation_strictly_escalate_only() {
        let w = LayaWeights {
            error_weight_bps: 100,
            thrash_weight_bps: 50,
            deny_weight_bps: 200,
            rework_weight_bps: 25,
            escalate_threshold_bps: 1000,
            sample_size: 500,
        };
        let low = evaluate_laya_escalation(ModelPool::FastScout, &w, 2, 3, 1, 4, false);
        assert_eq!(low.risk_score_bps, 650);
        assert_eq!(low.recommended_pool, ModelPool::FastScout);
        assert!(!low.escalated);
        assert!(!low.fallback_triggered);
        assert_eq!(low.mode, "escalate_only");
        let at = evaluate_laya_escalation(ModelPool::FastScout, &w, 10, 0, 0, 0, false);
        assert_eq!(at.risk_score_bps, 1000);
        assert_eq!(at.recommended_pool, ModelPool::BulkCoder);
        assert!(at.escalated);
        let bulk = evaluate_laya_escalation(ModelPool::BulkCoder, &w, 10, 0, 0, 0, false);
        assert_eq!(bulk.recommended_pool, ModelPool::FrontierReasoner);
        assert!(bulk.escalated);
        let crit = evaluate_laya_escalation(ModelPool::FastScout, &w, 0, 0, 0, 0, true);
        assert_eq!(crit.recommended_pool, ModelPool::BulkCoder);
        assert!(crit.escalated);
        for pool in [ModelPool::FrontierReasoner, ModelPool::ArchReviewer] {
            let d = evaluate_laya_escalation(pool, &w, 100, 100, 100, 100, true);
            assert_eq!(d.recommended_pool, pool);
            assert!(!d.escalated);
        }
        let sat = evaluate_laya_escalation(
            ModelPool::FastScout,
            &w,
            u32::MAX,
            u32::MAX,
            u32::MAX,
            u32::MAX,
            false,
        );
        assert_eq!(sat.risk_score_bps, u32::MAX);
    }

    #[test]
    fn test_laya_safe_fallback_under_200_samples_and_pack_validation() {
        use serde::de::value::{MapDeserializer, U64Deserializer};
        use serde::de::IntoDeserializer;
        use serde::Deserialize;
        let pairs = [
            ("sample_size", 1920u64),
            ("error_weight", 760),
            ("error_weight_bps", 760),
            ("thrash_weight", 513),
            ("thrash_weight_bps", 513),
            ("deny_weight", 506),
            ("deny_weight_bps", 506),
            ("rework_weight", 500),
            ("rework_weight_bps", 500),
            ("escalate_threshold_bps", 760),
        ];
        let map = MapDeserializer::<_, serde::de::value::Error>::new(
            pairs
                .into_iter()
                .map(|(k, v)| (k.into_deserializer(), U64Deserializer::new(v))),
        );
        let parsed = LayaWeights::deserialize(map).unwrap_or_default();
        assert_eq!(parsed.sample_size, 1920);
        assert_eq!(parsed.error_weight_bps, 760);
        assert_eq!(parsed.escalate_threshold_bps, 760);
        let low_samples = LayaWeights {
            sample_size: 199,
            ..LayaWeights::default()
        };
        let fast = evaluate_laya_escalation(ModelPool::FastScout, &low_samples, 0, 0, 0, 0, false);
        assert!(fast.fallback_triggered);
        assert_eq!(fast.recommended_pool, ModelPool::BulkCoder);
        assert!(fast.escalated);
        let ok_samples = LayaWeights {
            sample_size: 200,
            ..LayaWeights::default()
        };
        let ok = evaluate_laya_escalation(ModelPool::FastScout, &ok_samples, 0, 0, 0, 0, false);
        assert!(!ok.fallback_triggered);
        assert!(!ok.escalated);
    }
}
