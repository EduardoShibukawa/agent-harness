//! Sans-IO contract gates for the typed doc chain and task diffs.

use crate::atr::{gate_citations, parse_atr_document};
use serde::Serialize;
use std::collections::{BTreeMap, BTreeSet};
use yaml_serde::Value;

/// One binary contract outcome. `skipped` marks an informational legacy note.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct ContractFinding {
    pub rule_id: String,
    pub path: String,
    pub line: Option<usize>,
    pub hint: Option<String>,
    pub suggested_command: Option<String>,
    pub skipped: bool,
    pub message: String,
}

/// Deterministic JSON array of contract findings (optional fields are `null`).
pub fn findings_json(findings: &[ContractFinding]) -> String {
    serde_json::to_string(findings).unwrap_or_else(|_| "[]".to_string())
}

/// All data the gates need; the CLI owns the I/O that fills it.
#[derive(Debug, Clone, Default)]
pub struct ContractInputs {
    pub specs: Vec<(String, String)>,
    pub tasks: Vec<(String, String)>,
    pub tests: Vec<(String, String)>,
    pub atrs: Vec<(String, String)>,
    pub repo_files: BTreeSet<String>,
    pub horizons: BTreeSet<String>,
    pub legacy: Vec<String>,
}

/// YAML between the first two `---` lines, or `None` when unparseable.
pub fn parse_frontmatter(text: &str) -> Option<Value> {
    let mut lines = text.lines();
    lines.find(|line| line.trim() == "---")?;
    let mut yaml = String::new();
    for line in lines {
        if line.trim() == "---" {
            return yaml_serde::from_str(&yaml).ok();
        }
        yaml.push_str(line);
        yaml.push('\n');
    }
    None
}

/// True for a level-2 `Design` heading, optionally numbered (`## 9. Design`).
pub fn has_design_section(text: &str) -> bool {
    text.lines().any(|line| {
        let Some(rest) = line.trim_end().strip_prefix("## ") else {
            return false;
        };
        let heading = rest.trim();
        if heading == "Design" {
            return true;
        }
        [". ", ") "].iter().any(|sep| {
            heading.split_once(sep).is_some_and(|(n, title)| {
                !n.is_empty() && n.bytes().all(|b| b.is_ascii_digit()) && title == "Design"
            })
        })
    })
}

/// Every `<SPEC-ID>:AC-<digits>` token in a test file.
pub fn citations(test_text: &str) -> Vec<(String, String)> {
    let bytes = test_text.as_bytes();
    let mut found = Vec::new();
    for (start, _) in test_text.match_indices("SPEC-") {
        let mut end = start + 5;
        while end < bytes.len() && (bytes[end].is_ascii_alphanumeric() || bytes[end] == b'-') {
            end += 1;
        }
        if end == start + 5 || bytes.get(end) != Some(&b':') {
            continue;
        }
        let mut pos = end + 1;
        if !test_text[pos..].starts_with("AC-") {
            continue;
        }
        pos += 3;
        let digits_start = pos;
        while pos < bytes.len() && bytes[pos].is_ascii_digit() {
            pos += 1;
        }
        if pos == digits_start {
            continue;
        }
        if bytes
            .get(pos)
            .is_some_and(|b| b.is_ascii_alphanumeric() || *b == b'-' || *b == b'_')
        {
            continue;
        }
        found.push((
            test_text[start..end].to_string(),
            format!("AC-{}", &test_text[digits_start..pos]),
        ));
    }
    found
}

/// A frontmatter string field.
pub fn get_str(value: &Value, key: &str) -> Option<String> {
    value.get(key).and_then(Value::as_str).map(str::to_string)
}

/// A frontmatter field that may be one string or a list of strings.
pub fn string_values(value: &Value, key: &str) -> Vec<String> {
    match value.get(key) {
        Some(Value::String(s)) => vec![s.clone()],
        Some(Value::Sequence(seq)) => seq
            .iter()
            .filter_map(Value::as_str)
            .map(str::to_string)
            .collect(),
        _ => Vec::new(),
    }
}

fn ac_set(value: &Value) -> BTreeSet<String> {
    if let Some(Value::Mapping(map)) = value.get("acs") {
        return map
            .keys()
            .filter_map(Value::as_str)
            .map(str::to_string)
            .collect();
    }
    string_values(value, "acs").into_iter().collect()
}

fn resolve_count(id: &str, prefix: &str, repo_files: &BTreeSet<String>) -> usize {
    let exact = format!("{prefix}{id}.md");
    let stem = format!("{prefix}{id}-");
    repo_files
        .iter()
        .filter(|f| f.as_str() == exact || f.as_str().starts_with(stem.as_str()))
        .count()
}

/// Match one path segment containing a single `*` against a repo path.
pub(crate) fn glob_match(pattern: &str, path: &str) -> bool {
    let pat: Vec<&str> = pattern.split('/').collect();
    let parts: Vec<&str> = path.split('/').collect();
    if pat.len() != parts.len() {
        return false;
    }
    pat.iter()
        .zip(parts)
        .all(|(p, part)| match p.split_once('*') {
            Some((prefix, suffix)) => {
                part.len() >= prefix.len() + suffix.len()
                    && part.starts_with(prefix)
                    && part.ends_with(suffix)
            }
            None => *p == part,
        })
}

pub(crate) fn is_legacy_path(path: &str, legacy: &[String]) -> bool {
    legacy.iter().any(|entry| {
        if entry.contains('*') {
            glob_match(entry.as_str(), path)
        } else {
            entry.as_str() == path
        }
    })
}

fn is_legacy_id(id: &str, legacy: &[String]) -> bool {
    legacy
        .iter()
        .any(|entry| !entry.contains('*') && entry.as_str() == id)
}

fn skipped(path: &str, id: Option<&str>) -> ContractFinding {
    ContractFinding {
        rule_id: "HG-DOC-SKIPPED".to_string(),
        path: path.to_string(),
        message: format!("{} skipped: listed in contract.legacy", id.unwrap_or(path)),
        skipped: true,
        suggested_command: None,
        line: None,
        hint: None,
    }
}

const BRONZE: &str = "HG-BRONZE";
const AC_UNCOVERED: &str = "HG-AC-UNCOVERED";

fn finding(rule_id: &str, path: &str, message: impl Into<String>) -> ContractFinding {
    let hint = match rule_id {
        BRONZE => Some("Bronze is read-only".to_string()),
        AC_UNCOVERED => Some("cover this AC with a task and a test citation".to_string()),
        _ => None,
    };
    let suggested_command = if rule_id == AC_UNCOVERED {
        Some("hkit verify --layer contract".to_string())
    } else {
        None
    };
    ContractFinding {
        rule_id: rule_id.to_string(),
        path: path.to_string(),
        message: message.into(),
        skipped: false,
        hint,
        suggested_command,
        line: None,
    }
}

/// Only `test(Tnn): RED` or `test(<SPEC> Tnn): RED` qualifies as a RED commit.
pub fn red_subject_task(subject: &str) -> Option<String> {
    let inner = subject.strip_prefix("test(")?.strip_suffix("): RED")?;
    let valid_task = |task: &str| {
        let bytes = task.as_bytes();
        bytes.first() == Some(&b'T')
            && bytes.len() >= 2
            && bytes[1..].iter().all(u8::is_ascii_alphanumeric)
    };
    if let Some((spec, task)) = inner.split_once(' ') {
        if !spec.starts_with("SPEC-")
            || spec.len() <= 5
            || !spec[5..]
                .bytes()
                .all(|b| b.is_ascii_alphanumeric() || b == b'-')
            || !valid_task(task)
        {
            return None;
        }
        return Some(format!("{spec}/{task}"));
    }
    valid_task(inner).then(|| inner.to_string())
}

/// A RED run is proven only by a failing exit plus an assertion marker.
pub fn classify_red(
    exit_code: i32,
    output: &str,
    markers: &[String],
) -> Result<(), Box<ContractFinding>> {
    if exit_code == 0 {
        return Err(Box::new(finding(
            "HG-RED-UNPROVEN",
            "<red>",
            "RED run passed (exit 0)",
        )));
    }
    if markers.is_empty() {
        return Err(Box::new(finding(
            "HG-RED-UNPROVEN",
            "<red>",
            "pack has no red_assertion_markers",
        )));
    }
    if markers
        .iter()
        .any(|marker| output.contains(marker.as_str()))
    {
        return Ok(());
    }
    Err(Box::new(finding(
        "HG-RED-UNPROVEN",
        "<red>",
        "RED run failed without an assertion marker (build or import error?)",
    )))
}

/// The receipt-gate exception covers only a task's frozen test paths.
pub fn red_commit_allowed(
    subject: &str,
    staged: &[String],
    task_texts_for: impl Fn(&str) -> Vec<String>,
) -> bool {
    let Some(task) = red_subject_task(subject) else {
        return false;
    };
    if staged.is_empty() {
        return false;
    }
    task_texts_for(&task).iter().any(|text| {
        let Some(front) = parse_frontmatter(text) else {
            return false;
        };
        let frozen = string_values(&front, "tests_frozen");
        !frozen.is_empty()
            && staged
                .iter()
                .all(|path| frozen.iter().any(|allowed| allowed == path))
    })
}

/// Resolve spec, ATR and task references and their acceptance coverage.
pub fn evaluate_docs(inputs: &ContractInputs) -> Vec<ContractFinding> {
    let mut out = Vec::new();
    let mut declared: BTreeMap<(String, String), String> = BTreeMap::new();
    let mut declared_gates: BTreeMap<(String, String), String> = BTreeMap::new();
    let mut draft_specs = BTreeSet::new();
    let mut legacy_spec_ids = BTreeSet::new();
    let mut spec_ids = BTreeSet::new();
    let mut atr_gates_by_id: BTreeMap<String, Vec<String>> = BTreeMap::new();
    let mut all_atr_gates = BTreeSet::new();

    for (path, text) in &inputs.atrs {
        match parse_atr_document(path, text) {
            Ok((id, gates)) => {
                all_atr_gates.extend(gates.iter().cloned());
                atr_gates_by_id.entry(id).or_default().extend(gates);
            }
            Err(message) => out.push(finding("HG-DOC-CONTRACT-MISSING", path, message)),
        }
    }

    for (path, text) in &inputs.specs {
        if is_legacy_path(path, &inputs.legacy) {
            if let Some(id) = parse_frontmatter(text).and_then(|f| get_str(&f, "id")) {
                legacy_spec_ids.insert(id);
            }
            out.push(skipped(path, None));
            continue;
        }
        let Some(front) = parse_frontmatter(text) else {
            out.push(finding(
                "HG-DOC-CONTRACT-MISSING",
                path,
                format!("{path} has no contract frontmatter"),
            ));
            continue;
        };
        let raw_id = get_str(&front, "id");
        if let Some(id) = raw_id.as_deref() {
            if is_legacy_id(id, &inputs.legacy) {
                legacy_spec_ids.insert(id.to_string());
                out.push(skipped(path, Some(id)));
                continue;
            }
        }
        let Some(id) = raw_id.filter(|s| !s.is_empty()) else {
            out.push(finding(
                "HG-DOC-CONTRACT-MISSING",
                path,
                format!("{path} has no id"),
            ));
            continue;
        };
        let status_value = get_str(&front, "status");
        if front.get("status").is_some() && status_value.is_none() {
            out.push(finding(
                "HG-DOC-CONTRACT-MISSING",
                path,
                "status must be a string",
            ));
            continue;
        }
        let status = status_value.unwrap_or_else(|| "active".to_string());
        if status != "draft" && status != "active" {
            out.push(finding(
                "HG-DOC-CONTRACT-MISSING",
                path,
                "status must be draft or active",
            ));
            continue;
        }
        if status == "draft" {
            draft_specs.insert(id.clone());
        }
        let Some(horizon) = get_str(&front, "horizon").filter(|h| !h.is_empty()) else {
            out.push(finding(
                "HG-DOC-CONTRACT-MISSING",
                path,
                format!("{path} has no horizon"),
            ));
            continue;
        };
        let acs = ac_set(&front);
        let atrs = string_values(&front, "atrs");
        if acs.is_empty() && atrs.is_empty() {
            out.push(finding(
                "HG-DOC-CONTRACT-MISSING",
                path,
                format!("{path} has no acs or atrs"),
            ));
            continue;
        }
        spec_ids.insert(id.clone());
        for ac in &acs {
            declared.insert((id.clone(), ac.clone()), path.clone());
        }
        for atr in &atrs {
            let count = resolve_count(atr, "docs/atrs/", &inputs.repo_files);
            if count != 1 {
                out.push(finding(
                    "HG-DOC-DANGLING",
                    path,
                    format!("{atr} resolves to {count} files"),
                ));
            }
            if let Some(gates) = atr_gates_by_id.get(atr) {
                for gate in gates {
                    declared_gates.insert((id.clone(), gate.clone()), path.clone());
                }
            }
        }
        if !inputs.horizons.contains(&horizon) {
            out.push(finding(
                "HG-DOC-DANGLING",
                path,
                format!("horizon '{horizon}' is not a known horizon"),
            ));
        }
        for (key, prefix) in [
            ("adrs", "docs/adr/"),
            ("prd", "docs/prd/"),
            ("trd", "docs/trd/"),
        ] {
            for reference in string_values(&front, key) {
                let count = resolve_count(&reference, prefix, &inputs.repo_files);
                if count != 1 {
                    out.push(finding(
                        "HG-DOC-DANGLING",
                        path,
                        format!("{reference} resolves to {count} files"),
                    ));
                }
            }
        }
        for base in string_values(&front, "design_base") {
            if !inputs.repo_files.contains(&base) {
                out.push(finding(
                    "HG-DOC-DANGLING",
                    path,
                    format!("design base '{base}' resolves to 0 files"),
                ));
            }
        }
        if !string_values(&front, "surfaces").is_empty() && !has_design_section(text) {
            out.push(finding(
                "HG-DESIGN-MISSING",
                path,
                format!("{id} has surfaces but no '## Design' section"),
            ));
        }
    }

    let mut task_acs = BTreeSet::new();
    for (path, text) in &inputs.tasks {
        let Some(front) = parse_frontmatter(text) else {
            out.push(finding(
                "HG-DOC-CONTRACT-MISSING",
                path,
                format!("{path} has no task frontmatter"),
            ));
            continue;
        };
        let Some(spec) = get_str(&front, "spec").filter(|s| !s.is_empty()) else {
            out.push(finding(
                "HG-DOC-CONTRACT-MISSING",
                path,
                format!("{path} has no spec"),
            ));
            continue;
        };
        if !spec_ids.contains(&spec) {
            out.push(finding(
                "HG-DOC-DANGLING",
                path,
                format!("{spec} resolves to 0 specs"),
            ));
            continue;
        }
        for ac in ac_set(&front) {
            task_acs.insert((spec.clone(), ac));
        }
    }

    let mut cited = BTreeSet::new();
    let mut cited_gates = BTreeSet::new();
    let mut orphans = BTreeSet::new();
    let mut gate_orphans = BTreeSet::new();
    for (path, text) in &inputs.tests {
        for (spec_id, ac) in citations(text) {
            let key = (spec_id.clone(), ac.clone());
            if declared.contains_key(&key) {
                cited.insert(key);
            } else if !legacy_spec_ids.contains(&spec_id) {
                orphans.insert((path.clone(), spec_id, ac));
            }
        }
        for gate in gate_citations(text) {
            if all_atr_gates.contains(&gate) {
                cited_gates.insert(gate);
            } else if !inputs.atrs.is_empty() {
                // Gate tokens mean nothing in a repo that has no ATR documents.
                gate_orphans.insert((path.clone(), gate));
            }
        }
    }
    for (path, spec_id, ac) in orphans {
        out.push(finding(
            "HG-AC-ORPHAN",
            &path,
            format!("{spec_id}:{ac} is not declared by its spec"),
        ));
    }
    for (path, gate) in gate_orphans {
        out.push(finding(
            "HG-AC-ORPHAN",
            &path,
            format!("{gate} is not declared by any ATR"),
        ));
    }
    for ((spec_id, ac), path) in &declared {
        if draft_specs.contains(spec_id) {
            continue;
        }
        let key = (spec_id.clone(), ac.clone());
        let covered = task_acs.contains(&key);
        if cited.contains(&key) && covered {
            continue;
        }
        out.push(finding(
            "HG-AC-UNCOVERED",
            path,
            format!(
                "{spec_id}:{ac} has {}",
                uncovered_detail(cited.contains(&key), covered)
            ),
        ));
    }
    for ((spec_id, gate), path) in &declared_gates {
        if draft_specs.contains(spec_id) {
            continue;
        }
        let covered = task_acs.contains(&(spec_id.clone(), gate.clone()));
        if cited_gates.contains(gate) && covered {
            continue;
        }
        out.push(finding(
            "HG-AC-UNCOVERED",
            path,
            format!(
                "{spec_id}:{gate} has {}",
                uncovered_detail(cited_gates.contains(gate), covered)
            ),
        ));
    }
    out
}

fn uncovered_detail(cited: bool, covered: bool) -> &'static str {
    if !cited && !covered {
        "no test citation and no task coverage"
    } else if !cited {
        "no test citation"
    } else {
        "no task coverage"
    }
}

/// Check a task diff against its declared `touch` and `tests_frozen`.
pub fn evaluate_task_diff(
    task_text: &str,
    changed: &[String],
    frozen_changed_in_window: &[String],
) -> Vec<ContractFinding> {
    let Some(front) = parse_frontmatter(task_text) else {
        return vec![finding(
            "HG-DOC-CONTRACT-MISSING",
            "<task>",
            "task has no frontmatter",
        )];
    };
    let mut out = Vec::new();
    let touch = string_values(&front, "touch");
    let frozen = string_values(&front, "tests_frozen");
    let allowed: BTreeSet<&str> = touch
        .iter()
        .chain(frozen.iter())
        .map(String::as_str)
        .collect();
    for path in changed {
        if !allowed.contains(path.as_str()) {
            out.push(finding(
                "HG-SCOPE-TOUCH",
                path,
                format!("{path} is outside touch or tests_frozen"),
            ));
        }
    }
    let frozen: BTreeSet<&str> = frozen.iter().map(String::as_str).collect();
    for path in frozen_changed_in_window {
        if frozen.contains(path.as_str()) {
            out.push(finding(
                "HG-FROZEN-TEST",
                path,
                format!("frozen test {path} changed in task window"),
            ));
        }
    }
    out
}

#[cfg(test)]
#[path = "contract_tests.rs"]
pub(crate) mod tests;
