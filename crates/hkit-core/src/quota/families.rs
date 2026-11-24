//! Family name normalization and bucket matching helpers for quotas.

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

pub(crate) fn bucket_matches_slug(group: &str, name: &str, slug_lower: &str) -> bool {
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
