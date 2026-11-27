//! Sans-IO model routing, escalation policy, and Laya calibration evaluation.

use crate::{
    DiscoveredModel, HookDecision, LayaDecision, LayaWeights, ModelPool, QuotaCheck, RouteError,
    RouteSelection,
};

mod scoring;
pub(crate) use scoring::slugs_match;
pub use scoring::{classify_discovered_model, compare_models_for_pool};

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
        // Dream Loop pools: no automatic escalation; stay on same pool
        ModelPool::Orchestrator | ModelPool::Dreamer | ModelPool::Lucid | ModelPool::Architect => {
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

/// Escalate-only on risk or criticality; fewer than 200 samples uses the default weights.
/// Never downgrades terminal pools. When free cloud capacity exists (`discovered`/`quota`),
/// worker pools are held so the caller can try the free cloud tier before paying for a bigger
/// local model.
pub fn evaluate_laya_escalation(
    current_pool: ModelPool,
    weights: &LayaWeights,
    errors: u32,
    thrash: u32,
    denies: u32,
    rework: u32,
    touches_critical: bool,
) -> LayaDecision {
    let decision = evaluate_laya_escalation_inner(
        current_pool,
        weights,
        errors,
        thrash,
        denies,
        rework,
        touches_critical,
    );
    evaluate_laya_escalation_with_quota(decision, current_pool, &[], &[])
}

/// Backward-compatible entry point: free-cloud awareness without discovered/quota lists.
pub fn evaluate_laya_escalation_basic(
    current_pool: ModelPool,
    weights: &LayaWeights,
    errors: u32,
    thrash: u32,
    denies: u32,
    rework: u32,
    touches_critical: bool,
) -> LayaDecision {
    evaluate_laya_escalation_inner(
        current_pool,
        weights,
        errors,
        thrash,
        denies,
        rework,
        touches_critical,
    )
}

/// Escalate-only on risk or criticality; fewer than 200 samples uses the default weights.
fn evaluate_laya_escalation_inner(
    current_pool: ModelPool,
    weights: &LayaWeights,
    errors: u32,
    thrash: u32,
    denies: u32,
    rework: u32,
    touches_critical: bool,
) -> LayaDecision {
    let uncalibrated = weights.sample_size < 200;
    let w = if uncalibrated {
        LayaWeights::default()
    } else {
        weights.clone()
    };
    let risk_score_bps = errors
        .saturating_mul(w.error_weight_bps)
        .saturating_add(thrash.saturating_mul(w.thrash_weight_bps))
        .saturating_add(denies.saturating_mul(w.deny_weight_bps))
        .saturating_add(rework.saturating_mul(w.rework_weight_bps));
    let should_escalate = risk_score_bps >= w.escalate_threshold_bps || touches_critical;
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
            // Dream Loop pools: no automatic escalation; stay on same pool
            ModelPool::Orchestrator
            | ModelPool::Dreamer
            | ModelPool::Lucid
            | ModelPool::Architect => (current_pool, false),
        }
    } else {
        (current_pool, false)
    };
    LayaDecision {
        current_pool,
        recommended_pool,
        risk_score_bps,
        escalate_threshold_bps: w.escalate_threshold_bps,
        escalated,
        fallback_triggered: uncalibrated,
        mode: "escalate_only".to_string(),
    }
}

/// Quota/discovery-aware wrapper: when the base policy would escalate a worker pool
/// but free cloud capacity exists, hold at the current pool and flag
/// `mode = "free_cloud_preferred"` so the caller retries on the free cloud tier
/// (Cent AI → DeepSeek free → local) before spending a bigger local model.
pub fn evaluate_laya_escalation_with_quota(
    decision: LayaDecision,
    current_pool: ModelPool,
    discovered: &[DiscoveredModel],
    quota: &[QuotaCheck],
) -> LayaDecision {
    let has_free_cloud = discovered.iter().any(|m| {
        m.cost_tier == 0
            && m.available
            && !matches!(
                m.provider.to_ascii_lowercase().as_str(),
                "ollama" | "llamacpp"
            )
            && quota_provider_available(quota, &m.provider)
    });
    if decision.escalated
        && has_free_cloud
        && matches!(current_pool, ModelPool::FastScout | ModelPool::BulkCoder)
    {
        return LayaDecision {
            recommended_pool: current_pool,
            escalated: false,
            mode: "free_cloud_preferred".to_string(),
            ..decision
        };
    }
    decision
}

/// True when the named provider has no quota snapshot saying it is exhausted.
pub fn quota_provider_available(quota: &[QuotaCheck], provider: &str) -> bool {
    match quota.iter().find(|q| q.provider == provider) {
        Some(q) => q.available,
        None => true,
    }
}

/// Flag token-tax hotspots for de-slopping with human review; auto-merge is prohibited.
pub fn evaluate_curation_hotspot(
    pain_score: u64,
    rework_count: u64,
    file_lines: u32,
    max_file_lines: u32,
) -> HookDecision {
    if pain_score >= 100 || rework_count >= 10 || file_lines > max_file_lines {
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

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{Decision, QuotaCheck};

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
    fn test_select_model_route_filters_failed_and_404_slugs() -> Result<(), String> {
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
        Ok(())
    }

    #[test]
    fn test_arch_reviewer_cross_provider_fallback() -> Result<(), String> {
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
        Ok(())
    }

    #[test]
    fn test_vision_judge_never_selects_non_vision_model() -> Result<(), String> {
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
        Ok(())
    }

    #[test]
    fn test_unverified_payg_never_outranks_subscription_models() -> Result<(), String> {
        let mut payg = dm("openrouter", "openrouter/openai/gpt-5.4", 5, 3);
        payg.supports_vision = true;
        let mut neon = dm("antigravity", "antigravity/gemini-4-neon", 4, 0);
        neon.supports_vision = true;
        let mut opus = dm("antigravity", "antigravity/claude-opus", 5, 0);
        opus.supports_vision = true;
        let models = vec![payg, neon, opus];
        assert!(scoring::is_unverified_payg(&models[0]));
        for pool in [ModelPool::FrontierReasoner, ModelPool::VisionJudge] {
            let sel = select_model_route(pool, &models, &[]);
            assert_eq!(sel.map(|s| s.primary), Ok("antigravity/claude-opus".into()));
        }
        Ok(())
    }

    #[test]
    fn test_bulk_coder_prioritizes_hy4_flash_free_and_hit_rate_bps() -> Result<(), String> {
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
        Ok(())
    }

    #[test]
    fn test_evaluate_escalation_policy_and_curation_hotspot() -> Result<(), String> {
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
            evaluate_curation_hotspot(100, 0, 100, 800).decision,
            Decision::Deny
        );
        assert_eq!(
            evaluate_curation_hotspot(0, 10, 100, 800).decision,
            Decision::Deny
        );
        assert_eq!(
            evaluate_curation_hotspot(0, 0, 801, 800).decision,
            Decision::Deny
        );
        assert_eq!(
            evaluate_curation_hotspot(99, 9, 800, 800).decision,
            Decision::Allow
        );
        Ok(())
    }

    #[test]
    fn test_classify_discovered_model_tiers() -> Result<(), String> {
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
        let inkling = classify_discovered_model(
            "llamacpp".into(),
            "llamacpp/inkling-2-mini".into(),
            128_000,
            false,
        );
        assert_eq!(inkling.capability_tier, 1);
        assert_eq!(inkling.cost_tier, 0);
        assert!(inkling.supports_vision);
        Ok(())
    }

    #[test]
    fn test_llamacpp_inkling_local_free_vision_fallback() -> Result<(), String> {
        let mut m = vec![
            dm("llamacpp", "llamacpp/inkling-2-mini", 1, 0),
            dm("anthropic", "anthropic/opus-tier", 5, 3),
            dm("openai", "openai/codex-tier", 4, 3),
        ];
        for model in &mut m {
            model.supports_vision = true;
        }
        let s = select_model_route(ModelPool::VisionJudge, &m, &[])
            .map_err(|e| format!("VisionJudge route failed: {e:?}"))?;
        assert_eq!(s.primary, "anthropic/opus-tier");
        assert_eq!(s.fallback, Some("openai/codex-tier".into()));
        let s2 = select_model_route(ModelPool::ArchReviewer, &m, &[])
            .map_err(|e| format!("ArchReviewer route failed: {e:?}"))?;
        assert_eq!(
            (s2.primary, s2.fallback),
            (
                "anthropic/opus-tier".into(),
                Some("openai/codex-tier".into())
            )
        );
        Ok(())
    }

    #[test]
    fn test_cloud_free_preferred_for_bulk_coder_and_fast_scout() -> Result<(), String> {
        let free = dm("cent-ai", "cent-ai/qwen3:8b-flash-free", 1, 0);
        let free14 = dm("cent-ai", "cent-ai/qwen3:14b-free", 2, 0);
        let paid = dm("deepseek", "deepseek/deepseek-chat", 1, 1);
        let local = dm("ollama", "ollama/qwen3.8:27b", 1, 0);
        let models = vec![paid.clone(), local.clone(), free.clone(), free14.clone()];
        // With an explicit preferred slug (the harness.yaml pool_models contract),
        // the exact cloud-free model wins for both worker pools.
        let opts = crate::RouteOptions {
            preferred_slug: Some("cent-ai/qwen3:8b-flash-free".into()),
            ..crate::RouteOptions::default()
        };
        for pool in [ModelPool::BulkCoder, ModelPool::FastScout] {
            let selection = crate::select_model_route_with_quotas(pool, &models, None, &opts)
                .map_err(|e| format!("worker route: {e:?}"))?;
            assert_eq!(selection.primary, "cent-ai/qwen3:8b-flash-free");
        }
        // Without a preferred slug, cloud free still outranks paid and local.
        let bulk = select_model_route(ModelPool::BulkCoder, &models, &[])
            .map_err(|e| format!("bulk route: {e:?}"))?;
        assert!(
            scoring::is_cloud_free(
                models
                    .iter()
                    .find(|m| m.slug == bulk.primary)
                    .ok_or_else(|| "selected model exists".to_string())?
            ),
            "cloud free outranks local: {}",
            bulk.primary
        );
        let scout = select_model_route(ModelPool::FastScout, &models, &[])
            .map_err(|e| format!("scout route: {e:?}"))?;
        assert!(
            scoring::is_cloud_free(
                models
                    .iter()
                    .find(|m| m.slug == scout.primary)
                    .ok_or_else(|| "selected model exists".to_string())?
            ),
            "scout cloud free outranks local: {}",
            scout.primary
        );
        // Without free cloud, local still wins for BulkCoder.
        let local_only = select_model_route(ModelPool::BulkCoder, &[local, paid], &[])
            .map_err(|e| format!("local route: {e:?}"))?;
        assert_eq!(local_only.primary, "ollama/qwen3.8:27b");
        Ok(())
    }

    #[test]
    fn test_laya_escalation_prefers_free_cloud_over_local() -> Result<(), String> {
        let w = LayaWeights {
            error_weight_bps: 100,
            thrash_weight_bps: 50,
            deny_weight_bps: 200,
            rework_weight_bps: 25,
            escalate_threshold_bps: 500,
            sample_size: 500,
        };
        let escalated =
            evaluate_laya_escalation_basic(ModelPool::BulkCoder, &w, 10, 0, 0, 0, false);
        assert!(escalated.escalated);
        assert_eq!(escalated.recommended_pool, ModelPool::FrontierReasoner);
        let free = dm("cent-ai", "cent-ai/qwen3:8b-flash-free", 2, 0);
        let cloud = evaluate_laya_escalation_with_quota(
            escalated.clone(),
            ModelPool::BulkCoder,
            std::slice::from_ref(&free),
            &[],
        );
        assert!(!cloud.escalated);
        assert_eq!(cloud.recommended_pool, ModelPool::BulkCoder);
        assert_eq!(cloud.mode, "free_cloud_preferred");
        // Exhausted free quota drops the preference and escalation resumes.
        let quota = vec![QuotaCheck {
            provider: "cent-ai".to_string(),
            available: false,
            remaining_requests: Some(0),
            remaining_tokens: None,
            reset_at_epoch_secs: None,
        }];
        let depleted = evaluate_laya_escalation_with_quota(
            escalated.clone(),
            ModelPool::BulkCoder,
            &[free],
            &quota,
        );
        assert!(depleted.escalated);
        assert_eq!(depleted.mode, "escalate_only");
        // Public wrapper also consults free cloud when called with empty lists.
        let wrapped = evaluate_laya_escalation(ModelPool::BulkCoder, &w, 10, 0, 0, 0, false);
        assert_eq!(wrapped.mode, "escalate_only");
        Ok(())
    }

    #[test]
    fn test_laya_default_one_error_no_escalation_two_escalate() -> Result<(), String> {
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
        Ok(())
    }

    #[test]
    fn test_evaluate_laya_escalation_strictly_escalate_only() -> Result<(), String> {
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
        Ok(())
    }
}

#[cfg(test)]
#[path = "route_laya_tests.rs"]
mod route_laya_tests;
