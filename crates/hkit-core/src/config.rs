//! Sans-IO `harness.yaml` configuration parser and fail-closed validator.

use crate::{HookDecision, ModelPool};
use serde::{Deserialize, Serialize};
use serde_json::{Map, Value};

const VALID_STACKS: &[&str] = &["rust", "python", "typescript"];

fn default_quota_threshold_pct() -> u8 {
    90
}

fn default_claude_md_max_lines() -> u32 {
    80
}

fn default_max_file_lines() -> u32 {
    750
}

fn default_max_crates() -> u32 {
    2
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
        for s in stacks {
            if !VALID_STACKS.contains(&s.as_str()) {
                return invalid_cfg(format!(
                    "unknown stack '{s}'; expected one of rust, python, typescript"
                ));
            }
        }
    }
    for (stack, cmds) in [
        ("rust", &cfg.verify_commands.rust),
        ("python", &cfg.verify_commands.python),
        ("typescript", &cfg.verify_commands.typescript),
    ] {
        if let Some(list) = cmds {
            if list.is_empty() || list.iter().any(|c| c.trim().is_empty()) {
                return invalid_cfg(format!(
                    "verify_commands.{stack} must contain at least one non-empty command"
                ));
            }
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
    if cfg
        .routing_overrides
        .exclude_families
        .iter()
        .chain(cfg.routing_overrides.prefer_providers.iter())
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
        if let Some(slug) = cfg.routing_overrides.pool_models.for_pool(pool) {
            if slug.trim().is_empty() {
                return invalid_cfg(
                    "routing_overrides.pool_models values must be non-empty".into(),
                );
            }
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
        return Err(format!(
            "unexpected trailing YAML content at line {}",
            lines[pos].0
        ));
    }
    Ok(value)
}

fn count_indent(line: &str, line_no: usize) -> Result<usize, String> {
    let mut count = 0;
    for ch in line.chars() {
        match ch {
            ' ' => count += 1,
            '\t' => {
                return Err(format!(
                    "tab indentation is forbidden in YAML at line {line_no}"
                ))
            }
            _ => break,
        }
    }
    Ok(count)
}

fn strip_yaml_comment(line: &str) -> Result<&str, String> {
    let (mut in_single, mut in_double, mut escaped) = (false, false, false);
    let mut prev_space = true;
    for (idx, ch) in line.char_indices() {
        if escaped {
            escaped = false;
            prev_space = false;
            continue;
        }
        if in_double && ch == '\\' {
            escaped = true;
            prev_space = false;
            continue;
        }
        if ch == '\'' && !in_double {
            in_single = !in_single;
            prev_space = false;
            continue;
        }
        if ch == '"' && !in_single {
            in_double = !in_double;
            prev_space = false;
            continue;
        }
        if !in_single && !in_double && ch == '#' && prev_space {
            return Ok(&line[..idx]);
        }
        prev_space = ch.is_whitespace();
    }
    if in_single || in_double {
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
                Some((_, next_indent, _)) if *next_indent > base_indent => {
                    parse_yaml_block(lines, pos, *next_indent)?
                }
                Some((_, next_indent, next_text))
                    if *next_indent == base_indent
                        && (next_text == "-" || next_text.starts_with("- ")) =>
                {
                    parse_yaml_seq(lines, pos, *next_indent)?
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
        } else {
            parse_inline_value(trimmed, *line_no)?
        };
        arr.push(val);
    }
    Ok(Value::Array(arr))
}

fn split_key_value(text: &str, line_no: usize) -> Result<(String, Option<&str>), String> {
    let (mut in_single, mut in_double, mut escaped) = (false, false, false);
    let chars: Vec<(usize, char)> = text.char_indices().collect();
    for (idx, (byte_pos, ch)) in chars.iter().enumerate() {
        if escaped {
            escaped = false;
            continue;
        }
        if in_double && *ch == '\\' {
            escaped = true;
            continue;
        }
        if *ch == '\'' && !in_double {
            in_single = !in_single;
            continue;
        }
        if *ch == '"' && !in_single {
            in_double = !in_double;
            continue;
        }
        if !in_single && !in_double && *ch == ':' {
            let next_is_sep = chars.get(idx + 1).is_none_or(|(_, nc)| nc.is_whitespace());
            if next_is_sep {
                let raw_key = text[..*byte_pos].trim();
                let key = parse_scalar_string(raw_key, line_no)?;
                if key.is_empty() {
                    return Err(format!("empty YAML key at line {line_no}"));
                }
                let raw_val = text[*byte_pos + 1..].trim();
                let rest = if raw_val.is_empty() {
                    None
                } else {
                    Some(raw_val)
                };
                return Ok((key, rest));
            }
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
        let mut arr = Vec::with_capacity(items.len());
        for item in items {
            arr.push(parse_inline_value(item, line_no)?);
        }
        return Ok(Value::Array(arr));
    }
    if t.starts_with('"') || t.starts_with('\'') {
        return Ok(Value::String(parse_scalar_string(t, line_no)?));
    }
    match t {
        "true" => Ok(Value::Bool(true)),
        "false" => Ok(Value::Bool(false)),
        "null" | "~" => Ok(Value::Null),
        _ => {
            if let Ok(n) = t.parse::<i64>() {
                Ok(Value::Number(n.into()))
            } else {
                Ok(Value::String(t.to_string()))
            }
        }
    }
}

fn split_inline_items(inner: &str, line_no: usize) -> Result<Vec<&str>, String> {
    let (mut items, mut start) = (Vec::new(), 0usize);
    let (mut in_single, mut in_double, mut escaped, mut depth) = (false, false, false, 0usize);
    for (idx, ch) in inner.char_indices() {
        if escaped {
            escaped = false;
            continue;
        }
        if in_double && ch == '\\' {
            escaped = true;
            continue;
        }
        if ch == '\'' && !in_double {
            in_single = !in_single;
            continue;
        }
        if ch == '"' && !in_single {
            in_double = !in_double;
            continue;
        }
        if !in_single && !in_double {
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
    if in_single || in_double || depth != 0 {
        return Err(format!("unclosed inline array at line {line_no}"));
    }
    let tail = inner[start..].trim();
    if !tail.is_empty() {
        items.push(tail);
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
    if t.starts_with('\'') {
        if !t.ends_with('\'') || t.len() < 2 {
            return Err(format!("unclosed single quote at line {line_no}"));
        }
        return Ok(t[1..t.len() - 1].replace("''", "'"));
    }
    Ok(t.to_string())
}

#[cfg(test)]
mod tests {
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
            assert_eq!(
                cfg.verify_commands.for_stack("python").map(<[String]>::len),
                Some(2)
            );
        }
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
                "invalid harness config must fail closed: {bad}"
            );
        }
        let invalid_struct = HarnessConfig {
            version: 1,
            project_name: "ok".to_string(),
            protected_paths: vec!["".to_string()],
            stacks: None,
            verify_commands: VerifyCommandOverrides::default(),
            slop_budget: SlopBudget::default(),
            quota_threshold_pct: 90,
            routing_overrides: RoutingOverrides::default(),
        };
        let dec = validate_harness_config(&invalid_struct);
        assert_eq!(dec.decision, Decision::Deny);
        assert_eq!(dec.exit_code, 2);
        assert_eq!(dec.rule_id, "HG-CONFIG-INVALID");
    }
}
