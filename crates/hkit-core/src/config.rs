//! Sans-IO `harness.yaml` configuration parser and fail-closed validator.

use crate::{HookDecision, ModelPool};
use serde::{Deserialize, Serialize};
use serde_json::{Map, Value};

const VALID_STACKS: &[&str] = &["rust", "python", "typescript"];

const fn default_quota_threshold_pct() -> u8 {
    90
}
const fn default_claude_md_max_lines() -> u32 {
    80
}
const fn default_max_file_lines() -> u32 {
    750
}
const fn default_max_crates() -> u32 {
    2
}

/// Shared quote/escape tracker for the YAML subset scanner. `take` returns
/// true when a character is consumed as quote or escape syntax.
#[derive(Default)]
struct QuoteState {
    single: bool,
    double: bool,
    escaped: bool,
}

impl QuoteState {
    fn open(&self) -> bool {
        self.single || self.double
    }
    fn take(&mut self, ch: char) -> bool {
        if self.escaped {
            self.escaped = false;
        } else if self.double && ch == '\\' {
            self.escaped = true;
        } else if ch == '\'' && !self.double {
            self.single = !self.single;
        } else if ch == '"' && !self.single {
            self.double = !self.double;
        } else {
            return false;
        }
        true
    }
}

/// Optional per-stack verification command overrides declared in `harness.yaml`.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct VerifyCommandOverrides {
    #[serde(default)]
    pub rust: Option<Vec<String>>,
    #[serde(default)]
    pub python: Option<Vec<String>>,
    #[serde(default)]
    pub typescript: Option<Vec<String>>,
}

impl VerifyCommandOverrides {
    /// Return overridden verify commands for a stack name, if configured.
    pub fn for_stack(&self, stack: &str) -> Option<&[String]> {
        match stack {
            "rust" => self.rust.as_deref(),
            "python" => self.python.as_deref(),
            "typescript" => self.typescript.as_deref(),
            _ => None,
        }
    }
}

/// Configurable anti-slop budget ceilings for `hkit verify --ratchet`.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct SlopBudget {
    #[serde(default = "default_claude_md_max_lines")]
    pub claude_md_max_lines: u32,
    #[serde(default = "default_max_file_lines")]
    pub max_file_lines: u32,
    #[serde(default = "default_max_crates")]
    pub max_crates: u32,
}

impl Default for SlopBudget {
    fn default() -> Self {
        Self {
            claude_md_max_lines: default_claude_md_max_lines(),
            max_file_lines: default_max_file_lines(),
            max_crates: default_max_crates(),
        }
    }
}

/// Optional per-pool preferred model slug overrides.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct PoolModelOverrides {
    #[serde(default)]
    pub frontier_reasoner: Option<String>,
    #[serde(default)]
    pub arch_reviewer: Option<String>,
    #[serde(default)]
    pub bulk_coder: Option<String>,
    #[serde(default)]
    pub fast_scout: Option<String>,
    #[serde(default)]
    pub vision_judge: Option<String>,
}

impl PoolModelOverrides {
    /// Return optional preferred model slug for a given pool.
    pub fn for_pool(&self, pool: ModelPool) -> Option<&str> {
        match pool {
            ModelPool::FrontierReasoner => self.frontier_reasoner.as_deref(),
            ModelPool::ArchReviewer => self.arch_reviewer.as_deref(),
            ModelPool::BulkCoder => self.bulk_coder.as_deref(),
            ModelPool::FastScout => self.fast_scout.as_deref(),
            ModelPool::VisionJudge => self.vision_judge.as_deref(),
        }
    }
}

/// Optional routing policy overrides declared in `harness.yaml`.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct RoutingOverrides {
    #[serde(default)]
    pub exclude_families: Vec<String>,
    #[serde(default)]
    pub prefer_providers: Vec<String>,
    #[serde(default)]
    pub pool_models: PoolModelOverrides,
    /// Ordered fallback chain per pool; earlier entries are tried first
    /// (e.g. `cent-ai/qwen3:8b-flash-free` before `ollama/qwen3.8:27b`).
    #[serde(default)]
    pub fallback_chain: Vec<PoolFallbackChain>,
}

/// A pool-specific ordered provider/model chain used when the primary
/// selection is unavailable or quota-exhausted.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct PoolFallbackChain {
    pub pool: String,
    /// Ordered model slugs (provider-prefixed) or bare provider names.
    pub providers: Vec<String>,
}

impl RoutingOverrides {
    /// Return the configured fallback chain for `pool`, matched case-insensitively
    /// against snake_case pool names (e.g. `bulk_coder`, `bulk-coder`).
    pub fn fallback_for_pool(&self, pool: ModelPool) -> Option<&PoolFallbackChain> {
        let wanted = match pool {
            ModelPool::FrontierReasoner => "frontier_reasoner",
            ModelPool::ArchReviewer => "arch_reviewer",
            ModelPool::BulkCoder => "bulk_coder",
            ModelPool::FastScout => "fast_scout",
            ModelPool::VisionJudge => "vision_judge",
        };
        self.fallback_chain
            .iter()
            .find(|c| c.pool.trim().to_ascii_lowercase().replace('-', "_") == wanted)
    }
}

/// Thin per-project portability contract matching `schemas/harness_config.schema.json`.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct HarnessConfig {
    pub version: u32,
    pub project_name: String,
    #[serde(default)]
    pub protected_paths: Vec<String>,
    #[serde(default)]
    pub stacks: Option<Vec<String>>,
    #[serde(default)]
    pub verify_commands: VerifyCommandOverrides,
    #[serde(default)]
    pub slop_budget: SlopBudget,
    #[serde(default = "default_quota_threshold_pct")]
    pub quota_threshold_pct: u8,
    #[serde(default)]
    pub routing_overrides: RoutingOverrides,
}

/// Parse a `harness.yaml` (YAML subset or JSON) string and fail closed on any invalid
/// syntax, unknown field, or schema constraint violation.
pub fn parse_harness_config(raw: &str) -> Result<HarnessConfig, String> {
    let trimmed = raw.trim();
    if trimmed.is_empty() {
        return Err("harness.yaml is empty".to_string());
    }
    let cfg: HarnessConfig = if trimmed.starts_with('{') {
        serde_json::from_str(trimmed).map_err(|e| format!("invalid harness config JSON: {e}"))?
    } else {
        let value = parse_yaml_document(trimmed)?;
        serde_json::from_value(value).map_err(|e| format!("invalid harness.yaml schema: {e}"))?
    };
    let decision = validate_harness_config(&cfg);
    if decision.decision == crate::Decision::Deny {
        return Err(decision.reason);
    }
    Ok(cfg)
}

/// Fail-closed validation of all semantic constraints in `HarnessConfig`.
pub fn validate_harness_config(cfg: &HarnessConfig) -> HookDecision {
    if cfg.version != 1 {
        return invalid_cfg(format!("unsupported version {}, expected 1", cfg.version));
    }
    let name = cfg.project_name.trim();
    if name.is_empty() || name.len() > 100 {
        return invalid_cfg("project_name must be 1..=100 non-whitespace chars".to_string());
    }
    if cfg.protected_paths.iter().any(|p| p.trim().is_empty()) {
        return invalid_cfg("protected_paths entries must be non-empty".to_string());
    }
    if let Some(stacks) = &cfg.stacks {
        if stacks.is_empty() {
            return invalid_cfg("stacks must be non-empty when specified".to_string());
        }
        if let Some(s) = stacks.iter().find(|s| !VALID_STACKS.contains(&s.as_str())) {
            return invalid_cfg(format!(
                "unknown stack '{s}'; expected one of rust, python, typescript"
            ));
        }
    }
    for (stack, cmds) in [
        ("rust", &cfg.verify_commands.rust),
        ("python", &cfg.verify_commands.python),
        ("typescript", &cfg.verify_commands.typescript),
    ] {
        if cmds
            .as_ref()
            .is_some_and(|l| l.is_empty() || l.iter().any(|c| c.trim().is_empty()))
        {
            return invalid_cfg(format!(
                "verify_commands.{stack} must contain at least one non-empty command"
            ));
        }
    }
    if !(1..=500).contains(&cfg.slop_budget.claude_md_max_lines) {
        return invalid_cfg("slop_budget.claude_md_max_lines must be in 1..=500".to_string());
    }
    if !(50..=5000).contains(&cfg.slop_budget.max_file_lines) {
        return invalid_cfg("slop_budget.max_file_lines must be in 50..=5000".to_string());
    }
    if cfg.slop_budget.max_crates > 100 {
        return invalid_cfg("slop_budget.max_crates must be in 0..=100".to_string());
    }
    if !(1..=100).contains(&cfg.quota_threshold_pct) {
        return invalid_cfg(format!(
            "quota_threshold_pct {} must be in 1..=100",
            cfg.quota_threshold_pct
        ));
    }
    let routing = &cfg.routing_overrides;
    if routing
        .exclude_families
        .iter()
        .chain(routing.prefer_providers.iter())
        .any(|s| s.trim().is_empty())
    {
        return invalid_cfg("routing_overrides entries must be non-empty".to_string());
    }
    for pool in [
        ModelPool::FrontierReasoner,
        ModelPool::ArchReviewer,
        ModelPool::BulkCoder,
        ModelPool::FastScout,
        ModelPool::VisionJudge,
    ] {
        if routing
            .pool_models
            .for_pool(pool)
            .is_some_and(|slug| slug.trim().is_empty())
        {
            return invalid_cfg("routing_overrides.pool_models values must be non-empty".into());
        }
    }
    for chain in &routing.fallback_chain {
        if chain.pool.trim().is_empty() || chain.providers.iter().any(|p| p.trim().is_empty()) {
            return invalid_cfg(
                "routing_overrides.fallback_chain entries must have a pool and non-empty providers"
                    .into(),
            );
        }
    }
    HookDecision::allow(
        "HG-CONFIG-OK",
        format!("valid harness.yaml for '{}'", cfg.project_name),
    )
}

fn invalid_cfg(reason: String) -> HookDecision {
    HookDecision::deny(
        "HG-CONFIG-INVALID",
        reason,
        "Fix harness.yaml to match schemas/harness_config.schema.json.",
    )
}

fn parse_yaml_document(raw: &str) -> Result<Value, String> {
    let mut lines = Vec::new();
    for (idx, raw_line) in raw.lines().enumerate() {
        let line_no = idx + 1;
        let stripped = strip_yaml_comment(raw_line)?;
        if stripped.trim().is_empty() {
            continue;
        }
        let indent = count_indent(stripped, line_no)?;
        let content = stripped[indent..].trim_end();
        if content == "---" || content == "..." {
            continue;
        }
        lines.push((line_no, indent, content.to_string()));
    }
    if lines.is_empty() {
        return Err("harness.yaml has no configuration entries".to_string());
    }
    let mut pos = 0;
    let first_indent = lines[0].1;
    let value = parse_yaml_block(&lines, &mut pos, first_indent)?;
    if pos != lines.len() {
        let ln = lines[pos].0;
        return Err(format!("unexpected trailing YAML content at line {ln}"));
    }
    Ok(value)
}

fn count_indent(line: &str, line_no: usize) -> Result<usize, String> {
    let mut count = 0;
    for ch in line.chars() {
        match ch {
            ' ' => count += 1,
            '\t' => return Err(format!("tab indentation forbidden at line {line_no}")),
            _ => break,
        }
    }
    Ok(count)
}

fn strip_yaml_comment(line: &str) -> Result<&str, String> {
    let mut quote = QuoteState::default();
    let mut prev_space = true;
    for (idx, ch) in line.char_indices() {
        if quote.take(ch) {
            prev_space = false;
            continue;
        }
        if !quote.open() && ch == '#' && prev_space {
            return Ok(&line[..idx]);
        }
        prev_space = ch.is_whitespace();
    }
    if quote.open() {
        return Err("unclosed quote in YAML".to_string());
    }
    Ok(line)
}

fn parse_yaml_block(
    lines: &[(usize, usize, String)],
    pos: &mut usize,
    base_indent: usize,
) -> Result<Value, String> {
    let Some((line_no, indent, text)) = lines.get(*pos) else {
        return Ok(Value::Null);
    };
    if *indent < base_indent {
        return Err(format!("unexpected dedent at line {line_no}"));
    }
    if text == "-" || text.starts_with("- ") {
        parse_yaml_seq(lines, pos, *indent)
    } else {
        parse_yaml_map(lines, pos, *indent)
    }
}

fn parse_yaml_map(
    lines: &[(usize, usize, String)],
    pos: &mut usize,
    base_indent: usize,
) -> Result<Value, String> {
    let mut map = Map::new();
    while let Some((line_no, indent, text)) = lines.get(*pos) {
        if *indent < base_indent {
            break;
        }
        if *indent > base_indent {
            return Err(format!("unexpected indentation at line {line_no}"));
        }
        if text == "-" || text.starts_with("- ") {
            break;
        }
        let (key, rest) = split_key_value(text, *line_no)?;
        if map.contains_key(&key) {
            return Err(format!("duplicate YAML key '{key}' at line {line_no}"));
        }
        *pos += 1;
        let val = match rest {
            Some(raw_val) => parse_inline_value(raw_val, *line_no)?,
            None => match lines.get(*pos) {
                Some((_, ni, _)) if *ni > base_indent => parse_yaml_block(lines, pos, *ni)?,
                Some((_, ni, nt)) if *ni == base_indent && (nt == "-" || nt.starts_with("- ")) => {
                    parse_yaml_seq(lines, pos, *ni)?
                }
                _ => Value::Null,
            },
        };
        map.insert(key, val);
    }
    Ok(Value::Object(map))
}

fn parse_yaml_seq(
    lines: &[(usize, usize, String)],
    pos: &mut usize,
    base_indent: usize,
) -> Result<Value, String> {
    let mut arr = Vec::new();
    while let Some((line_no, indent, text)) = lines.get(*pos) {
        if *indent < base_indent {
            break;
        }
        if *indent > base_indent {
            return Err(format!("unexpected list indentation at line {line_no}"));
        }
        let item_raw = if text == "-" {
            ""
        } else if let Some(rest) = text.strip_prefix("- ") {
            rest
        } else {
            break;
        };
        *pos += 1;
        let trimmed = item_raw.trim();
        let val = if trimmed.is_empty() {
            match lines.get(*pos) {
                Some((_, next_indent, _)) if *next_indent > base_indent => {
                    parse_yaml_block(lines, pos, *next_indent)?
                }
                _ => Value::Null,
            }
        } else if split_key_value(trimmed, *line_no).is_ok() {
            // Sequence item that is itself a mapping: its first `key: value`
            // pair is on this line and any remaining pairs are indented deeper.
            let mut item_map = Map::new();
            let (key, rest) = split_key_value(trimmed, *line_no)?;
            match rest {
                Some(raw_val) => {
                    item_map.insert(key, parse_inline_value(raw_val, *line_no)?);
                }
                None => {
                    let nested = match lines.get(*pos) {
                        Some((_, next_indent, _)) if *next_indent > base_indent => {
                            parse_yaml_block(lines, pos, *next_indent)?
                        }
                        _ => Value::Null,
                    };
                    item_map.insert(key, nested);
                }
            }
            while let Some((entry_line, entry_indent, entry_text)) = lines.get(*pos) {
                if *entry_indent <= base_indent || entry_text == "-" || entry_text.starts_with("- ")
                {
                    break;
                }
                let (entry_key, entry_rest) = split_key_value(entry_text, *entry_line)?;
                if item_map.contains_key(&entry_key) {
                    return Err(format!(
                        "duplicate YAML key '{entry_key}' at line {entry_line}"
                    ));
                }
                *pos += 1;
                let entry_val = match entry_rest {
                    Some(raw_val) => parse_inline_value(raw_val, *entry_line)?,
                    None => match lines.get(*pos) {
                        Some((_, nested_indent, _)) if *nested_indent > *entry_indent => {
                            parse_yaml_block(lines, pos, *nested_indent)?
                        }
                        _ => Value::Null,
                    },
                };
                item_map.insert(entry_key, entry_val);
            }
            Value::Object(item_map)
        } else {
            parse_inline_value(trimmed, *line_no)?
        };
        arr.push(val);
    }
    Ok(Value::Array(arr))
}

fn split_key_value(text: &str, line_no: usize) -> Result<(String, Option<&str>), String> {
    let mut quote = QuoteState::default();
    let chars: Vec<(usize, char)> = text.char_indices().collect();
    for (idx, (byte_pos, ch)) in chars.iter().enumerate() {
        if quote.take(*ch) {
            continue;
        }
        if !quote.open()
            && *ch == ':'
            && chars.get(idx + 1).is_none_or(|(_, nc)| nc.is_whitespace())
        {
            let key = parse_scalar_string(text[..*byte_pos].trim(), line_no)?;
            if key.is_empty() {
                return Err(format!("empty YAML key at line {line_no}"));
            }
            let raw_val = text[*byte_pos + 1..].trim();
            return Ok((key, (!raw_val.is_empty()).then_some(raw_val)));
        }
    }
    Err(format!("expected 'key: value' mapping at line {line_no}"))
}

fn parse_inline_value(raw: &str, line_no: usize) -> Result<Value, String> {
    let t = raw.trim();
    if t == "[]" {
        return Ok(Value::Array(Vec::new()));
    }
    if t == "{}" {
        return Ok(Value::Object(Map::new()));
    }
    if t.starts_with('[') {
        if !t.ends_with(']') {
            return Err(format!("unclosed inline array at line {line_no}"));
        }
        let inner = &t[1..t.len() - 1];
        let items = split_inline_items(inner, line_no)?;
        let arr = items
            .into_iter()
            .map(|item| parse_inline_value(item, line_no))
            .collect::<Result<Vec<_>, _>>()?;
        return Ok(Value::Array(arr));
    }
    if t.starts_with('"') || t.starts_with('\'') {
        return Ok(Value::String(parse_scalar_string(t, line_no)?));
    }
    match t {
        "true" => Ok(Value::Bool(true)),
        "false" => Ok(Value::Bool(false)),
        "null" | "~" => Ok(Value::Null),
        _ => Ok(t.parse::<i64>().map_or_else(
            |_| Value::String(t.to_string()),
            |n| Value::Number(n.into()),
        )),
    }
}

fn split_inline_items(inner: &str, line_no: usize) -> Result<Vec<&str>, String> {
    let (mut items, mut start) = (Vec::new(), 0usize);
    let (mut quote, mut depth) = (QuoteState::default(), 0usize);
    for (idx, ch) in inner.char_indices() {
        if quote.take(ch) {
            continue;
        }
        if !quote.open() {
            match ch {
                '[' => depth += 1,
                ']' => {
                    if depth == 0 {
                        return Err(format!("unbalanced ']' at line {line_no}"));
                    }
                    depth -= 1;
                }
                ',' if depth == 0 => {
                    let piece = inner[start..idx].trim();
                    if piece.is_empty() {
                        return Err(format!("empty inline array element at line {line_no}"));
                    }
                    items.push(piece);
                    start = idx + 1;
                }
                _ => {}
            }
        }
    }
    if quote.open() || depth != 0 {
        return Err(format!("unclosed inline array at line {line_no}"));
    }
    if !inner[start..].trim().is_empty() {
        items.push(inner[start..].trim());
    }
    Ok(items)
}

fn parse_scalar_string(raw: &str, line_no: usize) -> Result<String, String> {
    let t = raw.trim();
    if t.starts_with('"') {
        if !t.ends_with('"') || t.len() < 2 {
            return Err(format!("unclosed double quote at line {line_no}"));
        }
        return serde_json::from_str::<String>(t)
            .map_err(|e| format!("invalid double-quoted string at line {line_no}: {e}"));
    }
    if t.starts_with('\'') && t.ends_with('\'') && t.len() >= 2 {
        return Ok(t[1..t.len() - 1].replace("''", "'"));
    }
    if t.starts_with('\'') {
        return Err(format!("unclosed single quote at line {line_no}"));
    }
    Ok(t.to_string())
}

#[cfg(test)]
mod tests {
    #![allow(clippy::unwrap_used, clippy::expect_used)]
    use super::*;
    use crate::Decision;

    #[test]
    fn test_parse_root_harness_yaml_and_full_contract() {
        let root_yaml = include_str!("../../../harness.yaml");
        let parsed = parse_harness_config(root_yaml);
        assert!(parsed.is_ok(), "root harness.yaml must parse: {parsed:?}");
        if let Ok(cfg) = parsed {
            assert_eq!(cfg.version, 1);
            assert_eq!(cfg.project_name, "agent-harness");
            assert_eq!(cfg.quota_threshold_pct, 90);
            assert_eq!(cfg.slop_budget.max_crates, 2);
            assert!(cfg.protected_paths.iter().any(|p| p == "opencode.db"));
        }

        let rich = r#"
version: 1
project_name: "alti-grouper" # inline comment
protected_paths:
  - data/
  - '/Users/shibuka/orca/workspaces/alti/grouper'
stacks: [python]
verify_commands:
  python:
    - "uv run ruff check ."
    - "uv run pytest -q tests/unit"
slop_budget:
  claude_md_max_lines: 120
  max_file_lines: 800
  max_crates: 0
quota_threshold_pct: 85
routing_overrides:
  exclude_families: [anthropic]
  prefer_providers: [antigravity, cent-ai]
  pool_models:
    vision_judge: antigravity/gemini-4-neon
  fallback_chain:
    - pool: bulk_coder
      providers: [cent-ai/qwen3:8b-flash-free, deepseek/deepseek-chat, ollama/qwen3.8:27b]
    - pool: fast_scout
      providers: [cent-ai/qwen3:8b-flash-free, ollama/qwen3.8:27b]
"#;
        let ok = parse_harness_config(rich);
        assert!(ok.is_ok(), "rich YAML must parse: {ok:?}");
        if let Ok(cfg) = ok {
            assert_eq!(cfg.quota_threshold_pct, 85);
            assert_eq!(cfg.slop_budget.claude_md_max_lines, 120);
            assert_eq!(
                cfg.routing_overrides
                    .pool_models
                    .for_pool(ModelPool::VisionJudge),
                Some("antigravity/gemini-4-neon")
            );
            let chain = cfg
                .routing_overrides
                .fallback_for_pool(ModelPool::BulkCoder);
            assert!(chain.is_some(), "bulk fallback chain present");
            assert_eq!(chain.map(|c| c.providers.len()), Some(3));
            assert_eq!(
                chain.and_then(|c| c.providers.first().map(String::as_str)),
                Some("cent-ai/qwen3:8b-flash-free")
            );
            assert!(cfg
                .routing_overrides
                .fallback_for_pool(ModelPool::FastScout)
                .is_some());
            assert!(cfg
                .routing_overrides
                .fallback_for_pool(ModelPool::FrontierReasoner)
                .is_none());
            assert_eq!(
                cfg.verify_commands.for_stack("python").map(<[String]>::len),
                Some(2)
            );
        }
        let bad_chain = r#"
version: 1
project_name: bad-chain
routing_overrides:
  fallback_chain:
    - pool: bulk_coder
      providers: [""]
"#;
        assert!(parse_harness_config(bad_chain).is_err());
    }

    #[test]
    fn test_parse_harness_config_rejects_invalid_and_unknown_fields_fail_closed() {
        for bad in [
            "",
            "version: 2\nproject_name: bad\n",
            "version: 1\nproject_name: bad\nunknown_key: true\n",
            "version: 1\nproject_name: bad\nstacks: [golang]\n",
            "version: 1\nproject_name: bad\nquota_threshold_pct: 0\n",
            "version: 1\nproject_name: bad\nquota_threshold_pct: 101\n",
            "version: 1\n\tproject_name: tabbed\n",
            "version: 1\nproject_name: bad\nverify_commands:\n  python: []\n",
            r#"{"version": 1, "project_name": "ok", "extra": 1}"#,
        ] {
            assert!(
                parse_harness_config(bad).is_err(),
                "must fail closed: {bad}"
            );
        }
        let invalid_struct = HarnessConfig {
            version: 1,
            project_name: "ok".into(),
            protected_paths: vec![String::new()],
            stacks: None,
            verify_commands: VerifyCommandOverrides::default(),
            slop_budget: SlopBudget::default(),
            quota_threshold_pct: 90,
            routing_overrides: RoutingOverrides::default(),
        };
        let dec = validate_harness_config(&invalid_struct);
        assert_eq!(
            (dec.decision, dec.exit_code, dec.rule_id.as_str()),
            (Decision::Deny, 2, "HG-CONFIG-INVALID")
        );
    }
    #[test]
    fn ws6_fallback_chain_parses_and_resolves() {
        let raw = r#"
version: 1
project_name: ws6
routing_overrides:
  pool_models:
    bulk_coder: cent-ai/qwen3:8b-flash-free
  fallback_chain:
    - pool: bulk_coder
      providers:
        - cent-ai/qwen3:8b-flash-free
        - cent-ai/qwen3:14b-free
        - deepseek/deepseek-chat
        - ollama/qwen3.8:27b
    - pool: fast_scout
      providers:
        - cent-ai/qwen3:8b-flash-free
        - ollama/qwen3.8:27b
"#;
        let cfg = parse_harness_config(raw).expect("valid ws6 config");
        let chain = cfg
            .routing_overrides
            .fallback_for_pool(ModelPool::BulkCoder)
            .expect("bulk chain");
        assert_eq!(
            chain.providers,
            vec![
                "cent-ai/qwen3:8b-flash-free".to_string(),
                "cent-ai/qwen3:14b-free".to_string(),
                "deepseek/deepseek-chat".to_string(),
                "ollama/qwen3.8:27b".to_string(),
            ]
        );
        // Dash-case pool names resolve too.
        assert!(cfg
            .routing_overrides
            .fallback_for_pool(ModelPool::FastScout)
            .is_some());
        // Unknown pool has no chain.
        assert!(cfg
            .routing_overrides
            .fallback_for_pool(ModelPool::VisionJudge)
            .is_none());
    }
}
