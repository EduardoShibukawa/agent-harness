// SPEC-H19:AC-1
use super::*;

fn free_cloud_model() -> DiscoveredModel {
    DiscoveredModel {
        provider: "cent-ai".to_string(),
        slug: "cent-ai/deepseek-v4.1-flash-free".to_string(),
        available: true,
        is_deprecated: false,
        status_code: Some(200),
        capability_tier: 3,
        cost_tier: 0,
        context_window: 128_000,
        hit_rate_bps: None,
        supports_vision: false,
        runtime: String::new(),
    }
}

// One row per AC-1 case; both entry points must agree with the table.
struct Case {
    name: &'static str,
    weights: LayaWeights,
    errors: u32,
    thrash: u32,
    denies: u32,
    rework: u32,
    critical: bool,
    risk_bps: u32,
    threshold_bps: u32,
    escalated: bool,
    fallback: bool,
    pool: ModelPool,
}

fn cases() -> Vec<Case> {
    let cold = LayaWeights::default();
    let loaded_cold = LayaWeights {
        escalate_threshold_bps: 10_000,
        sample_size: 50,
        ..LayaWeights::default()
    };
    let calibrated = LayaWeights {
        escalate_threshold_bps: 10_000,
        sample_size: 200,
        ..LayaWeights::default()
    };
    vec![
        Case {
            name: "cold bulk_coder with no signal stays put",
            weights: cold.clone(),
            errors: 0,
            thrash: 0,
            denies: 0,
            rework: 0,
            critical: false,
            risk_bps: 0,
            threshold_bps: 900,
            escalated: false,
            fallback: true,
            pool: ModelPool::BulkCoder,
        },
        Case {
            name: "cold one error scores 450 and stays put",
            weights: cold.clone(),
            errors: 1,
            thrash: 0,
            denies: 0,
            rework: 0,
            critical: false,
            risk_bps: 450,
            threshold_bps: 900,
            escalated: false,
            fallback: true,
            pool: ModelPool::BulkCoder,
        },
        Case {
            name: "cold two errors reach 900 and escalate",
            weights: cold.clone(),
            errors: 2,
            thrash: 0,
            denies: 0,
            rework: 0,
            critical: false,
            risk_bps: 900,
            threshold_bps: 900,
            escalated: true,
            fallback: true,
            pool: ModelPool::FrontierReasoner,
        },
        Case {
            name: "cold critical path escalates",
            weights: cold.clone(),
            errors: 0,
            thrash: 0,
            denies: 0,
            rework: 0,
            critical: true,
            risk_bps: 0,
            threshold_bps: 900,
            escalated: true,
            fallback: true,
            pool: ModelPool::FrontierReasoner,
        },
        Case {
            name: "cold loaded threshold 10000 is overridden by defaults",
            weights: loaded_cold,
            errors: 2,
            thrash: 0,
            denies: 0,
            rework: 0,
            critical: false,
            risk_bps: 900,
            threshold_bps: 900,
            escalated: true,
            fallback: true,
            pool: ModelPool::FrontierReasoner,
        },
        Case {
            name: "calibrated weights are used unchanged",
            weights: calibrated,
            errors: 2,
            thrash: 0,
            denies: 0,
            rework: 0,
            critical: false,
            risk_bps: 900,
            threshold_bps: 10_000,
            escalated: false,
            fallback: false,
            pool: ModelPool::BulkCoder,
        },
    ]
}

#[test]
fn test_laya_cold_start_scores_with_default_weights() {
    for case in cases() {
        let (pool, risk, threshold, escalated, fallback) = (
            case.pool,
            case.risk_bps,
            case.threshold_bps,
            case.escalated,
            case.fallback,
        );
        let args = (
            case.errors,
            case.thrash,
            case.denies,
            case.rework,
            case.critical,
        );
        let full = evaluate_laya_escalation(
            ModelPool::BulkCoder,
            &case.weights,
            args.0,
            args.1,
            args.2,
            args.3,
            args.4,
        );
        let basic = evaluate_laya_escalation_basic(
            ModelPool::BulkCoder,
            &case.weights,
            args.0,
            args.1,
            args.2,
            args.3,
            args.4,
        );
        for (entry, decision) in [("escalation", full), ("basic", basic)] {
            assert_eq!(
                (
                    decision.recommended_pool,
                    decision.risk_score_bps,
                    decision.escalate_threshold_bps,
                    decision.escalated,
                    decision.fallback_triggered,
                    decision.mode.as_str(),
                ),
                (pool, risk, threshold, escalated, fallback, "escalate_only"),
                "{} via {}: {decision:?}",
                case.name,
                entry,
            );
        }
    }
}

#[test]
fn test_laya_cold_start_holds_bulk_coder_for_free_cloud() {
    let decision = evaluate_laya_escalation_basic(
        ModelPool::BulkCoder,
        &LayaWeights::default(),
        2,
        0,
        0,
        0,
        false,
    );
    assert!(decision.escalated);
    let held = evaluate_laya_escalation_with_quota(
        decision,
        ModelPool::BulkCoder,
        &[free_cloud_model()],
        &[],
    );
    assert_eq!(held.recommended_pool, ModelPool::BulkCoder);
    assert!(!held.escalated);
    assert_eq!(held.mode, "free_cloud_preferred");
}
