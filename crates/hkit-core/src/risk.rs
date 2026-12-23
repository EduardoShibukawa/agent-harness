//! Deterministic PR risk floor classification (SPEC-H65).
use crate::contract::glob_match;
use serde::{Deserialize, Serialize};

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct FileChange {
    pub path: String,
    pub status: ChangeStatus,
    pub added: usize,
    pub removed: usize,
}
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum ChangeStatus {
    Added,
    Modified,
    Deleted,
    Renamed,
}
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum RiskClass {
    Low,
    Medium,
    High,
    Critical,
}
impl RiskClass {
    pub fn as_str(&self) -> &'static str {
        ["low", "medium", "high", "critical"][*self as usize]
    }
}
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct RiskReason {
    pub path: Option<String>,
    pub rule: String,
    pub class: RiskClass,
}
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct RiskAssessment {
    pub class: RiskClass,
    pub reasons: Vec<RiskReason>,
}

macro_rules! floor {
    ( $( $pat:expr => $cl:ident : $rule:expr ),* $(,)? ) => { &[ $( ($pat, RiskClass::$cl, $rule) ),* ] };
}

const FLOOR: &[(&str, RiskClass, &str)] = floor![
    ".github/**" => Critical: "critical-path",
    "harness.yaml" => Critical: "critical-path",
    "schemas/**" => Critical: "critical-path",
    "crates/hkit-core/**" => Critical: "critical-path",
    "docs/specs/**" => Critical: "critical-path",
    "docs/apps/*/specs/**" => Critical: "critical-path",
    "docs/adr/**" => Critical: "critical-path",
    "VISION_AND_MVP.md" => Critical: "critical-path",
    "AGENTS.md" => Critical: "critical-path",
    "CLAUDE.md" => Critical: "critical-path",
    "CONVENTIONS.md" => Critical: "critical-path",
    "mise.toml" => Critical: "critical-path",
    "packs/**" => Critical: "critical-path",
    "adapters/*.json" => Critical: "critical-path",
    "**/migrations/**" => Critical: "critical-path",
    "projects/orchestrator/priv/channel/**" => Critical: "critical-path",
    "projects/orchestrator/lib/workshop/channel/**" => Critical: "critical-path",
    "**/launchd/**" => Critical: "critical-path",
    "**/*.plist" => Critical: "critical-path",
    "Cargo.toml" => High: "high-path",
    "Cargo.lock" => High: "high-path",
    "**/mix.exs" => High: "high-path",
    "**/mix.lock" => High: "high-path",
    "**/pyproject.toml" => High: "high-path",
    "uv.lock" => High: "high-path",
    "**/package.json" => High: "high-path",
    "bun.lock*" => High: "high-path",
    "crates/hkit-cli/**" => High: "high-path",
    "adapters/**" => High: "high-path",
    "skills/**" => High: "high-path",
    "templates/**" => High: "high-path",
    "roles.json" => High: "high-path",
    "docs/reports/**" => Low: "low-docs",
    "docs/best-practices/**" => Low: "low-docs",
    "docs/tasks/**" => Low: "low-docs",
    "docs/apps/*/tasks/**" => Low: "low-docs",
    "docs/INDEX.md" => Low: "low-docs",
    "**/README.md" => Low: "low-docs",
];

pub fn classify(changes: &[FileChange], prot: &[String]) -> RiskAssessment {
    let mut reasons = Vec::new();
    let mut changed_lines = 0;
    let mut file_count = 0;
    let mut slices = std::collections::BTreeSet::new();
    for c in changes {
        file_count += 1;
        changed_lines += c.added + c.removed;
        if let Some(s) = extract_slice(&c.path) {
            slices.insert(s);
        }
        reasons.extend(classify_file_change(c, prot));
    }
    if changed_lines > 400 {
        reasons.push(RiskReason {
            path: None,
            rule: "diff-lines-gt-400".into(),
            class: RiskClass::High,
        });
    }
    if file_count > 10 {
        reasons.push(RiskReason {
            path: None,
            rule: "file-count-gt-10".into(),
            class: RiskClass::High,
        });
    }
    if slices.len() >= 2 {
        reasons.push(RiskReason {
            path: None,
            rule: "cross-slice".into(),
            class: RiskClass::High,
        });
    }
    RiskAssessment {
        class: reasons
            .iter()
            .map(|r| r.class)
            .max()
            .unwrap_or(RiskClass::Low),
        reasons,
    }
}

fn extract_slice(p: &str) -> Option<String> {
    let v: Vec<_> = p.split('/').collect();
    if v.len() >= 5 && v[0] == "projects" && v[2] == "lib" {
        Some(format!("{}/{}/{}/{}/{}", v[0], v[1], v[2], v[3], v[4]))
    } else {
        None
    }
}

fn classify_file_change(c: &FileChange, prot: &[String]) -> Vec<RiskReason> {
    let path = &c.path;
    let mut candidates: Vec<(RiskClass, String)> = Vec::new();
    if prot.iter().any(|x| {
        if x.contains('*') {
            glob_match(x, path)
        } else {
            path == x || path.starts_with(&format!("{}/", x))
        }
    }) {
        candidates.push((RiskClass::Critical, "protected-path".into()));
    }
    for (pat, cl, ru) in FLOOR {
        if glob_match_path(pat, path) {
            candidates.push((*cl, (*ru).into()));
        }
    }
    if c.status == ChangeStatus::Deleted && is_test_file(path) {
        candidates.push((RiskClass::Critical, "deleted-test".into()));
    }
    if has_secret_word(path) {
        candidates.push((RiskClass::Critical, "secret-word".into()));
    }
    let floor_matched = FLOOR.iter().any(|(pat, _, _)| glob_match_path(pat, path));
    if floor_matched || candidates.iter().any(|(cl, _)| *cl >= RiskClass::High) {
        if let Some((best_class, best_rule)) = candidates.iter().max_by_key(|(cl, _)| *cl) {
            return vec![RiskReason {
                path: Some(path.clone()),
                rule: best_rule.clone(),
                class: *best_class,
            }];
        }
    }
    if is_test_file(path) {
        let cl = if c.removed == 0 && c.status != ChangeStatus::Deleted {
            RiskClass::Low
        } else {
            RiskClass::Medium
        };
        return vec![RiskReason {
            path: Some(path.clone()),
            rule: if cl == RiskClass::Low {
                "additive-test"
            } else {
                "test-modified"
            }
            .into(),
            class: cl,
        }];
    }
    if is_source_file(path) {
        return vec![RiskReason {
            path: Some(path.clone()),
            rule: "source-code".into(),
            class: RiskClass::Medium,
        }];
    }
    if is_doc_config_file(path) {
        return vec![RiskReason {
            path: Some(path.clone()),
            rule: "doc-config".into(),
            class: RiskClass::Medium,
        }];
    }
    vec![RiskReason {
        path: Some(path.clone()),
        rule: "unknown-path".into(),
        class: RiskClass::High,
    }]
}

pub(crate) fn glob_match_path(pat: &str, path: &str) -> bool {
    let ps: Vec<_> = pat.split('/').collect();
    let ss: Vec<_> = path.split('/').collect();
    if !pat.contains("**") {
        return ps.len() == ss.len() && ps.iter().zip(ss).all(|(p, s)| glob_match(p, s));
    }
    let (mut pi, mut si) = (0, 0);
    while pi < ps.len() && si < ss.len() {
        if ps[pi] == "**" {
            pi += 1;
            if pi == ps.len() {
                return true;
            }
            while si < ss.len() {
                if glob_match(ps[pi], ss[si]) {
                    break;
                }
                si += 1;
            }
            if si == ss.len() {
                return false;
            }
        } else if glob_match(ps[pi], ss[si]) {
            pi += 1;
            si += 1;
        } else {
            return false;
        }
    }
    while pi < ps.len() && ps[pi] == "**" {
        pi += 1;
    }
    pi == ps.len() && si == ss.len()
}

fn is_source_file(p: &str) -> bool {
    ["rs", "py", "ts", "js", "ex", "exs"].contains(
        &p.split('.')
            .next_back()
            .unwrap_or("")
            .to_lowercase()
            .as_str(),
    )
}
fn is_doc_config_file(p: &str) -> bool {
    ["md", "yaml", "yml", "toml", "json", "txt", "lock"].contains(
        &p.split('.')
            .next_back()
            .unwrap_or("")
            .to_lowercase()
            .as_str(),
    )
}
fn is_test_file(p: &str) -> bool {
    let n = p.split('/').next_back().unwrap_or(p).to_lowercase();
    if n.ends_with("_test.rs")
        || n.ends_with("_tests.rs")
        || (n.starts_with("test_") && n.ends_with(".rs"))
    {
        return true;
    }
    if n.ends_with("_test.py") || (n.starts_with("test_") && n.ends_with(".py")) {
        return true;
    }
    if n.ends_with(".test.ts")
        || n.ends_with(".spec.ts")
        || n.ends_with(".test.js")
        || n.ends_with(".spec.js")
    {
        return true;
    }
    if n.ends_with("_test.exs") || (n.starts_with("test_") && n.ends_with(".exs")) {
        return true;
    }
    p.split('/').any(|s| s == "tests")
        && (n.ends_with(".rs")
            || n.ends_with(".py")
            || n.ends_with(".ts")
            || n.ends_with(".js")
            || n.ends_with(".exs"))
}
fn has_secret_word(p: &str) -> bool {
    const SW: &[&str] = &[
        "secret",
        "secrets",
        "credential",
        "credentials",
        "auth",
        "password",
        "token",
        "tokens",
    ];
    p.to_lowercase()
        .split(['/', '_', '-', '.'])
        .any(|s| SW.contains(&s))
}

#[cfg(test)]
#[path = "risk_tests.rs"]
pub(crate) mod tests;
