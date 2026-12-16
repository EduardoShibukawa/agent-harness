//! Deterministic PR risk floor classification (SPEC-H65).
//! Pure, no I/O, no model calls. Final class = max of per-reason classes.

use crate::contract::glob_match;
use serde::{Deserialize, Serialize};

/// File change from a diff.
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

/// Risk class ordered Low < Medium < High < Critical.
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
        match self {
            RiskClass::Low => "low",
            RiskClass::Medium => "medium",
            RiskClass::High => "high",
            RiskClass::Critical => "critical",
        }
    }
}

/// One reason contributing to the risk assessment.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct RiskReason {
    pub path: Option<String>,
    pub rule: String,
    pub class: RiskClass,
}

/// Complete risk assessment for a set of changes.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct RiskAssessment {
    pub class: RiskClass,
    pub reasons: Vec<RiskReason>,
}

/// Classify a set of file changes into a risk assessment.
pub fn classify(changes: &[FileChange], protected: &[String]) -> RiskAssessment {
    let mut reasons = Vec::new();

    let mut total_changed_lines = 0;
    let mut file_count = 0;
    let mut slice_paths = std::collections::BTreeSet::new();

    for change in changes {
        file_count += 1;
        total_changed_lines += change.added + change.removed;

        // Track slices for cross-slice detection (projects/<p>/lib/<app>/<slice>/)
        if let Some(slice) = extract_slice(&change.path) {
            slice_paths.insert(slice);
        }

        // Check each change against the floor table
        let file_reasons = classify_file_change(change, protected);
        reasons.extend(file_reasons);
    }

    // Global triggers (diff bounds, file count, cross-slice)
    if total_changed_lines > 400 {
        reasons.push(RiskReason {
            path: None,
            rule: "diff-lines-gt-400".to_string(),
            class: RiskClass::High,
        });
    }
    if file_count > 10 {
        reasons.push(RiskReason {
            path: None,
            rule: "file-count-gt-10".to_string(),
            class: RiskClass::High,
        });
    }
    if slice_paths.len() >= 2 {
        reasons.push(RiskReason {
            path: None,
            rule: "cross-slice".to_string(),
            class: RiskClass::High,
        });
    }

    // Final class = max of all reasons, default Low if no reasons
    let class = reasons
        .iter()
        .map(|r| r.class)
        .max()
        .unwrap_or(RiskClass::Low);

    RiskAssessment { class, reasons }
}

fn extract_slice(path: &str) -> Option<String> {
    // projects/<p>/lib/<app>/<slice>/
    let parts: Vec<&str> = path.split('/').collect();
    if parts.len() >= 5 && parts[0] == "projects" && parts[2] == "lib" {
        Some(format!(
            "{}/{}/{}/{}/{}",
            parts[0], parts[1], parts[2], parts[3], parts[4]
        ))
    } else {
        None
    }
}

fn classify_file_change(change: &FileChange, protected: &[String]) -> Vec<RiskReason> {
    let mut reasons = Vec::new();
    let path = &change.path;

    // 1. Protected paths -> Critical
    if is_protected_path(path, protected) {
        reasons.push(RiskReason {
            path: Some(path.clone()),
            rule: "protected-path".to_string(),
            class: RiskClass::Critical,
        });
        return reasons; // Critical is maximum, no need to check further
    }

    // 2. Critical path patterns -> Critical
    if is_critical_path(path) {
        reasons.push(RiskReason {
            path: Some(path.clone()),
            rule: "critical-path".to_string(),
            class: RiskClass::Critical,
        });
        return reasons;
    }

    // 3. Deleted test file -> Critical
    if change.status == ChangeStatus::Deleted && is_test_file(path) {
        reasons.push(RiskReason {
            path: Some(path.clone()),
            rule: "deleted-test".to_string(),
            class: RiskClass::Critical,
        });
        return reasons;
    }

    // 4. Secret/credential path segments -> Critical
    if has_secret_segment(path) {
        reasons.push(RiskReason {
            path: Some(path.clone()),
            rule: "secret-path-segment".to_string(),
            class: RiskClass::Critical,
        });
        return reasons;
    }

    // 5. High path patterns -> High
    if is_high_path(path) {
        reasons.push(RiskReason {
            path: Some(path.clone()),
            rule: "high-path".to_string(),
            class: RiskClass::High,
        });
        // Don't return - unknown could also apply, but high is already set
    }

    // 6. Unknown/unmatched path -> High
    if is_unknown_path(path) {
        reasons.push(RiskReason {
            path: Some(path.clone()),
            rule: "unknown-path".to_string(),
            class: RiskClass::High,
        });
        // Don't return - test file logic below could lower it for additive tests? No, raise-only.
        // But unknown is high, test file additive is low. Max wins = high. So we can return.
        // Actually, the spec says "unknown → high" and "additive tests → low". Max wins = high.
        // So if it's both unknown AND an additive test, high wins. We can return here.
        return reasons;
    }

    // 7. Test file with removed lines -> Medium
    if is_test_file(path) && (change.removed > 0 || change.status == ChangeStatus::Modified) {
        reasons.push(RiskReason {
            path: Some(path.clone()),
            rule: "test-modified".to_string(),
            class: RiskClass::Medium,
        });
        return reasons;
    }

    // 8. Additive test file (added only, no removed) -> Low
    if is_test_file(path) && change.removed == 0 && change.status != ChangeStatus::Deleted {
        reasons.push(RiskReason {
            path: Some(path.clone()),
            rule: "additive-test".to_string(),
            class: RiskClass::Low,
        });
        return reasons;
    }

    // 9. Source code files -> Medium
    if is_source_file(path) {
        reasons.push(RiskReason {
            path: Some(path.clone()),
            rule: "source-code".to_string(),
            class: RiskClass::Medium,
        });
        return reasons;
    }

    // 10. Low docs paths -> Low
    if is_docs_low_path(path) {
        reasons.push(RiskReason {
            path: Some(path.clone()),
            rule: "low-docs".to_string(),
            class: RiskClass::Low,
        });
        return reasons;
    }

    // 11. Default for unrecognized but known-extension files -> Medium
    reasons.push(RiskReason {
        path: Some(path.clone()),
        rule: "other".to_string(),
        class: RiskClass::Medium,
    });
    reasons
}

fn is_protected_path(path: &str, protected: &[String]) -> bool {
    protected.iter().any(|p| {
        if p.contains('*') {
            glob_match(p, path)
        } else {
            path == p || path.starts_with(&format!("{}/", p))
        }
    })
}

fn is_critical_path(path: &str) -> bool {
    const CRITICAL_PATTERNS: &[&str] = &[
        ".github/**",
        "harness.yaml",
        "schemas/**",
        "crates/hkit-core/**",
        "docs/specs/**",
        "docs/adr/**",
        "VISION_AND_MVP.md",
        "AGENTS.md",
        "CLAUDE.md",
        "CONVENTIONS.md",
        "mise.toml",
        "packs/**",
        "adapters/*.json",
        "**/migrations/**",
    ];

    CRITICAL_PATTERNS
        .iter()
        .any(|pat| glob_match_path(pat, path))
}

fn is_high_path(path: &str) -> bool {
    const HIGH_PATTERNS: &[&str] = &[
        "Cargo.toml",
        "Cargo.lock",
        "**/mix.exs",
        "**/mix.lock",
        "**/pyproject.toml",
        "uv.lock",
        "**/package.json",
        "bun.lock*",
        "crates/hkit-cli/**",
        "adapters/**",
        "skills/**",
        "templates/**",
        "roles.json",
    ];

    HIGH_PATTERNS.iter().any(|pat| glob_match_path(pat, path))
}

fn is_unknown_path(path: &str) -> bool {
    // A path is "unknown" if it doesn't match any known pattern category
    // Known categories: critical, high, source code (rs, py, ts, js, ex, exs), docs low, test files
    let known_extensions = [
        "rs",
        "py",
        "ts",
        "js",
        "ex",
        "exs",
        "md",
        "yaml",
        "yml",
        "toml",
        "json",
        "lock",
        "txt",
        "csv",
        "parquet",
        "db",
        "sqlite",
        "sql",
        "sh",
        "bash",
        "zsh",
        "fish",
        "dockerfile",
        "Dockerfile",
        "makefile",
        "Makefile",
        "txt",
        "rst",
        "adoc",
    ];

    // Check if it matches any known pattern
    if is_critical_path(path) || is_high_path(path) || is_docs_low_path(path) {
        return false;
    }

    // Check if it's a known source file extension
    if let Some(ext) = path.split('.').next_back() {
        if known_extensions.contains(&ext.to_lowercase().as_str()) {
            return false;
        }
    }

    // Check if it's in a known directory structure
    let known_prefixes = [
        "crates/",
        "adapters/",
        "schemas/",
        "docs/",
        "packs/",
        "skills/",
        "templates/",
        "data-ml/",
        "harness/",
        "tests/",
        "examples/",
        "scripts/",
        ".github/",
        "target/",
        ".storage/",
        "node_modules/",
        ".git/",
        "dist/",
        "build/",
        "out/",
    ];
    !known_prefixes.iter().any(|p| path.starts_with(p))
}

fn is_source_file(path: &str) -> bool {
    const SOURCE_EXTS: &[&str] = &["rs", "py", "ts", "js", "ex", "exs"];
    path.split('.')
        .next_back()
        .is_some_and(|ext| SOURCE_EXTS.contains(&ext.to_lowercase().as_str()))
}

fn is_test_file(path: &str) -> bool {
    // Test files: *_test.rs, test_*.rs, tests/*.rs, *_test.py, test_*.py, tests/*.py,
    // *.test.ts, *.spec.ts, *.test.js, *.spec.js, test_*.exs, *_test.exs
    let name = path.split('/').next_back().unwrap_or(path);
    let lower = name.to_lowercase();

    if lower.ends_with("_test.rs") || (lower.starts_with("test_") && lower.ends_with(".rs")) {
        return true;
    }
    if lower.ends_with("_test.py") || (lower.starts_with("test_") && lower.ends_with(".py")) {
        return true;
    }
    if lower.ends_with(".test.ts")
        || lower.ends_with(".spec.ts")
        || lower.ends_with(".test.js")
        || lower.ends_with(".spec.js")
    {
        return true;
    }
    if lower.ends_with("_test.exs") || (lower.starts_with("test_") && lower.ends_with(".exs")) {
        return true;
    }
    // tests/ directory
    if path.contains("/tests/")
        && (lower.ends_with(".rs")
            || lower.ends_with(".py")
            || lower.ends_with(".ts")
            || lower.ends_with(".js")
            || lower.ends_with(".exs"))
    {
        return true;
    }

    false
}

fn is_docs_low_path(path: &str) -> bool {
    const LOW_DOCS_PATTERNS: &[&str] = &[
        "docs/reports/**",
        "docs/best-practices/**",
        "docs/tasks/**",
        "docs/INDEX.md",
        "**/README.md",
    ];

    LOW_DOCS_PATTERNS
        .iter()
        .any(|pat| glob_match_path(pat, path))
}

fn has_secret_segment(path: &str) -> bool {
    const SECRET_SEGMENTS: &[&str] = &["secret", "credential", "auth", "password", "token"];
    let lower = path.to_lowercase();
    SECRET_SEGMENTS.iter().any(|seg| lower.contains(seg))
}

/// Extended glob_match that handles ** (recursive) and * (single segment).
fn glob_match_path(pattern: &str, path: &str) -> bool {
    // Handle ** prefix (matches any number of leading segments)
    if let Some(rest) = pattern.strip_prefix("**/") {
        return path == rest || path.ends_with(rest) || path.contains(&format!("/{}", rest));
    }

    // Handle ** suffix or middle
    if pattern.contains("**") {
        let parts: Vec<&str> = pattern.split("**").collect();
        let mut path_remaining = path;
        for (i, part) in parts.iter().enumerate() {
            if part.is_empty() {
                continue;
            }
            if i == 0 {
                if !path_remaining.starts_with(part) {
                    return false;
                }
                path_remaining = &path_remaining[part.len()..];
            } else if i == parts.len() - 1 {
                if !path_remaining.ends_with(part) {
                    return false;
                }
            } else {
                if let Some(idx) = path_remaining.find(part) {
                    path_remaining = &path_remaining[idx + part.len()..];
                } else {
                    return false;
                }
            }
        }
        return true;
    }

    // Single * in segment
    let pat_segs: Vec<&str> = pattern.split('/').collect();
    let path_segs: Vec<&str> = path.split('/').collect();

    if pat_segs.len() != path_segs.len() {
        return false;
    }

    pat_segs
        .iter()
        .zip(path_segs)
        .all(|(p, seg)| match p.split_once('*') {
            Some((prefix, suffix)) => {
                seg.len() >= prefix.len() + suffix.len()
                    && seg.starts_with(prefix)
                    && seg.ends_with(suffix)
            }
            None => *p == seg,
        })
}

#[cfg(test)]
#[path = "risk_tests.rs"]
pub(crate) mod tests;
