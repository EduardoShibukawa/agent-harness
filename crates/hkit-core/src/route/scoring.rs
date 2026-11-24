//! Model scoring, classification, and slug helpers for routing.

use crate::{DiscoveredModel, ModelPool};
use std::cmp::Ordering;

/// Free cloud models outrank paid and local candidates for worker pools before
/// any other tie-break, so Cent AI free tier is preferred over local Qwen.
fn cloud_free_priority(m: &DiscoveredModel) -> u8 {
    if m.cost_tier == 0 && is_cloud_free(m) {
        1
    } else {
        0
    }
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
    let cost_tier: u8 = if lower.contains("-free")
        || lower.contains(":free")
        || provider == "ollama"
        || provider == "llamacpp"
    {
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
        "inkling",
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

pub(crate) fn is_cloud_free(m: &DiscoveredModel) -> bool {
    m.cost_tier == 0
        && !matches!(m.provider.as_str(), "ollama" | "llamacpp")
        && m.slug.to_ascii_lowercase().contains("-free")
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
                .then_with(|| cloud_free_priority(b).cmp(&cloud_free_priority(a)))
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
        ModelPool::FastScout => cloud_free_priority(b)
            .cmp(&cloud_free_priority(a))
            .then_with(|| a.cost_tier.cmp(&b.cost_tier))
            .then_with(|| b.capability_tier.cmp(&a.capability_tier))
            .then_with(|| b.context_window.cmp(&a.context_window))
            .then_with(|| a.slug.cmp(&b.slug)),
        // Dream Loop pools: same ordering as BulkCoder (fast, cheap generation)
        ModelPool::Dreamer | ModelPool::Architect => {
            let a_capable = a.capability_tier >= 2;
            let b_capable = b.capability_tier >= 2;
            b_capable
                .cmp(&a_capable)
                .then_with(|| cloud_free_priority(b).cmp(&cloud_free_priority(a)))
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
        // Orchestrator and Lucid: frontier-style ordering (quality first)
        ModelPool::Orchestrator | ModelPool::Lucid => is_unverified_payg(a)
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
            .then_with(|| a.slug.cmp(&b.slug)),
    }
}
