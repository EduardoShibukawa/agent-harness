//! `hkit curate --digest`: best-effort curator digest for automated curators.
#![forbid(unsafe_code)]
#![deny(clippy::unwrap_used, clippy::expect_used, clippy::panic)]
use crate::{
    canonical_repo, collect_repo_source_files, collect_slop_metrics, data_ml_dir, gold_dir,
    load_active_packs, now_epoch_secs, project_name, run_cmd_bounded,
    util::{installed_py_tool, read_gold_json, truncate_utf8},
};
use hkit_core::{evaluate_curation_hotspot, SlopBudget, SlopMetrics};
use serde_json::Value;
use std::fs;
use std::path::{Path, PathBuf};
use std::time::Duration;

const DIGEST_MAX_BYTES: usize = 4096;
const HOTSPOT_LIMIT: usize = 5;
const MEDALLION_BUDGET: Duration = Duration::from_secs(20);

/// Build the `uv run hkit-medallion` argument list for `project`, scoping the
/// mined sessions to the same project via `--project-filter`. Pure: no I/O.
fn medallion_args(repo_s: &str, project: &str) -> Vec<String> {
    let storage = format!("{repo_s}/.storage");
    let out_dir = format!("{repo_s}/.storage/medallion");
    vec![
        "run".to_string(),
        "hkit-medallion".to_string(),
        "run".to_string(),
        "--project-name".to_string(),
        project.to_string(),
        "--project-filter".to_string(),
        project.to_string(),
        "--repo-dir".to_string(),
        repo_s.to_string(),
        "--hkit-storage".to_string(),
        storage,
        "--out-dir".to_string(),
        out_dir,
    ]
}

/// Best-effort medallion refresh; never fails the digest. Returns a short status string.
fn refresh_medallion(repo: &Path, project: &str) -> String {
    if project.is_empty() {
        return "skipped (no project_name)".to_string();
    }
    let repo_s = repo.to_string_lossy().to_string();
    let args = medallion_args(&repo_s, project);
    let arg_refs: Vec<&str> = args.iter().map(String::as_str).collect();
    let (run_dir, bin, run_args) = match data_ml_dir(repo) {
        Some(py_dir) => (py_dir, "uv".to_string(), arg_refs.clone()),
        None => match installed_py_tool("hkit-medallion") {
            Some(installed) => (
                repo.to_path_buf(),
                installed.to_string_lossy().to_string(),
                arg_refs[2..].to_vec(),
            ),
            None => {
                // No source and no installed tool: reuse generated Gold if present.
                let health = gold_dir(repo).join("module_health.parquet");
                return if health.is_file() {
                    "using existing Gold (hkit-data not installed)".to_string()
                } else {
                    "skipped (hkit-data not installed)".to_string()
                };
            }
        },
    };
    let (ok, raw) = run_cmd_bounded(&run_dir, &bin, &run_args, MEDALLION_BUDGET);
    if ok {
        "refreshed".to_string()
    } else {
        let detail = raw.lines().last().unwrap_or("unknown error").trim();
        let mut short: String = detail.chars().take(120).collect();
        if short.is_empty() {
            short = "unknown error".to_string();
        }
        format!("failed: {short}")
    }
}

/// Load a human-readable quota note from `.storage/quota_cache.json`.
fn quota_note(repo: &Path) -> String {
    let path = repo.join(".storage/quota_cache.json");
    let Ok(raw) = fs::read_to_string(path) else {
        return "no quota snapshot available".to_string();
    };
    let Ok(value) = serde_json::from_str::<Value>(&raw) else {
        return "quota snapshot unreadable".to_string();
    };
    let providers = value.get("providers").and_then(Value::as_array);
    let Some(providers) = providers else {
        return "no provider quota data".to_string();
    };
    let mut parts = Vec::new();
    for p in providers.iter().take(3) {
        let name = p.get("provider").and_then(Value::as_str).unwrap_or("?");
        let pct = p
            .get("remaining_pct")
            .and_then(Value::as_u64)
            .or_else(|| p.get("used_pct").and_then(Value::as_u64))
            .unwrap_or(0);
        parts.push(format!("{name} {pct}%"));
    }
    if parts.is_empty() {
        "no provider quota data".to_string()
    } else {
        parts.join(", ")
    }
}

/// Ratchet metrics/status from the current tree and any stored baseline.
fn ratchet_line(repo: &Path, metrics: &SlopMetrics) -> String {
    let baseline_path = repo.join(".storage/slop-baseline.json");
    let baseline = baseline_path
        .exists()
        .then(|| fs::read_to_string(&baseline_path).ok())
        .flatten()
        .and_then(|s| serde_json::from_str::<SlopMetrics>(&s).ok());
    let status = match baseline {
        None => "no baseline",
        Some(b)
            if metrics.claude_md_lines <= b.claude_md_lines
                && metrics.suppression_count <= b.suppression_count
                && metrics.max_file_lines <= b.max_file_lines =>
        {
            "within baseline"
        }
        Some(_) => "regressed vs baseline",
    };
    format!(
        "ratchet: {status} (claude_md={}, suppressions={}, max_file={}, crates={})",
        metrics.claude_md_lines,
        metrics.suppression_count,
        metrics.max_file_lines,
        metrics.crate_count
    )
}

fn de_slop_actions(metrics: &SlopMetrics, budget: &SlopBudget) -> Vec<String> {
    let mut actions = Vec::new();
    if metrics.claude_md_lines > budget.claude_md_max_lines {
        actions.push(format!(
            "Trim AGENTS.md/CLAUDE.md from {} to <= {} lines (move detail to docs/).",
            metrics.claude_md_lines, budget.claude_md_max_lines
        ));
    }
    if metrics.suppression_count > budget.max_suppressions {
        actions.push(format!(
            "Reduce suppressions from {} to <= {}; fix root causes.",
            metrics.suppression_count, budget.max_suppressions
        ));
    }
    if metrics.max_file_lines > budget.max_file_lines {
        actions.push(format!(
            "Split the {} line file down to <= {} lines.",
            metrics.max_file_lines, budget.max_file_lines
        ));
    }
    if actions.is_empty() {
        actions.push("No de-slop action needed; metrics within budget.".to_string());
    }
    actions
}

/// Keep a Gold `module` only when it names an existing source file inside the repo.
fn gold_module_file(repo_canon: &Path, module: &str) -> Option<PathBuf> {
    let ext = Path::new(module).extension().and_then(|e| e.to_str());
    if !matches!(
        ext,
        Some("rs" | "py" | "ts" | "tsx" | "js" | "jsx" | "html")
    ) {
        return None;
    }
    let candidate = if Path::new(module).is_absolute() {
        PathBuf::from(module)
    } else {
        repo_canon.join(module)
    };
    let canon = fs::canonicalize(&candidate).ok()?;
    if canon.is_file() && canon.starts_with(repo_canon) {
        Some(canon)
    } else {
        None
    }
}

/// Load module-health hotspots from the Gold `module_health_top.json` projection, if present.
pub(crate) fn load_module_health_hotspots(repo: &Path, max_file_lines: u32) -> Vec<Value> {
    let Some(doc) = read_gold_json(repo, "module_health_top.json") else {
        return Vec::new();
    };
    let Some(rows) = doc.get("rows").and_then(Value::as_array) else {
        return Vec::new();
    };
    let repo_canon = canonical_repo(repo);
    let mut hotspots = Vec::new();
    for row in rows {
        let Some(module) = row.get("module").and_then(Value::as_str) else {
            continue;
        };
        let Some(canon) = gold_module_file(&repo_canon, module) else {
            continue;
        };
        let pain_score = row
            .get("token_tax_index")
            .and_then(Value::as_u64)
            .unwrap_or(0);
        let rework_count = row.get("rework").and_then(Value::as_u64).unwrap_or(0);
        let file_lines = fs::read_to_string(&canon)
            .map(|s| s.lines().count() as u32)
            .unwrap_or(0);
        let decision =
            evaluate_curation_hotspot(pain_score, rework_count, file_lines, max_file_lines);
        hotspots.push(serde_json::json!({
            "module": module,
            "pain_score": pain_score,
            "rework_count": rework_count,
            "churn": row.get("churn").and_then(Value::as_u64).unwrap_or(0),
            "gold_decision": row.get("decision").and_then(Value::as_str).unwrap_or(""),
            "file_lines": file_lines,
            "decision": decision.decision,
            "rule_id": decision.rule_id,
            "reason": decision.reason,
        }));
    }
    hotspots
}

pub(crate) fn file_line_hotspots(repo: &Path, max_file_lines: u32) -> Vec<Value> {
    let mut files: Vec<(String, u32)> = collect_repo_source_files(repo)
        .into_iter()
        .filter_map(|path| {
            fs::read_to_string(&path).ok().map(|src| {
                (
                    path.to_string_lossy().to_string(),
                    src.lines().count() as u32,
                )
            })
        })
        .collect();
    files.sort_by_key(|entry| std::cmp::Reverse(entry.1));
    files.truncate(5);
    files
        .into_iter()
        .map(|(path, lines)| {
            let decision = evaluate_curation_hotspot(0, 0, lines, max_file_lines);
            serde_json::json!({"module": path, "pain_score": 0, "rework_count": 0, "file_lines": lines, "decision": decision.decision, "rule_id": decision.rule_id, "reason": decision.reason})
        })
        .collect()
}

/// Emit the curator digest: a bounded Markdown file plus a hotspots JSON under `.storage/`.
pub(crate) fn run_curate_digest(repo: &Path) -> u8 {
    let repo_abs = canonical_repo(repo);
    let repo = repo_abs.as_path();
    let project = project_name(repo);
    let display_project = if project.is_empty() {
        "(unknown)".to_string()
    } else {
        project.clone()
    };

    let medallion_status = refresh_medallion(repo, &project);

    let budget = crate::config::load_harness_config(repo)
        .ok()
        .flatten()
        .map(|cfg| cfg.slop_budget)
        .unwrap_or_default();
    let mut hotspots = load_module_health_hotspots(repo, budget.max_file_lines);
    if hotspots.is_empty() {
        hotspots = file_line_hotspots(repo, budget.max_file_lines);
    }
    hotspots.truncate(HOTSPOT_LIMIT);

    let packs = load_active_packs(repo).unwrap_or_default();
    let metrics = collect_slop_metrics(repo, &packs);

    let mut out = String::new();
    out.push_str(&format!("# Curator digest — {display_project}\n\n"));
    out.push_str(&format!("generated_epoch_secs: {}\n\n", now_epoch_secs()));
    out.push_str(&format!("medallion: {medallion_status}\n\n"));
    out.push_str("## Hotspots\n\n");
    if hotspots.is_empty() {
        out.push_str("- none detected\n\n");
    } else {
        for h in &hotspots {
            let module = h.get("module").and_then(Value::as_str).unwrap_or("?");
            let lines = h.get("file_lines").and_then(Value::as_u64).unwrap_or(0);
            let decision = h.get("decision").and_then(Value::as_str).unwrap_or("?");
            out.push_str(&format!("- {module} ({lines} lines, {decision})\n"));
        }
        out.push('\n');
    }
    out.push_str("## Ratchet\n\n");
    out.push_str(&ratchet_line(repo, &metrics));
    out.push_str("\n\n## Quota\n\n");
    out.push_str(&quota_note(repo));
    out.push_str("\n\n## Suggested de-slop actions\n\n");
    for action in de_slop_actions(&metrics, &budget) {
        out.push_str(&format!("- {action}\n"));
    }
    let bots_dir = crate::bots::default_bots_dir();
    if bots_dir.is_dir() {
        out.push_str("\n\n## Bots\n\n");
        out.push_str(&crate::bots::digest_section(repo, &bots_dir));
    }
    let out = truncate_utf8(out, DIGEST_MAX_BYTES, "\n... (truncated)");

    write_digest_artifacts(repo, &out, &hotspots);

    println!(
        "curator digest: .storage/reports/curator_digest_latest.md ({} bytes)",
        out.len()
    );
    0
}

fn write_digest_artifacts(repo: &Path, digest: &str, hotspots: &[Value]) {
    let reports = repo.join(".storage/reports");
    if fs::create_dir_all(&reports).is_ok() {
        let _ = fs::write(reports.join("curator_digest_latest.md"), digest);
    }
    if let Ok(json) = serde_json::to_string_pretty(&serde_json::json!({"hotspots": hotspots})) {
        let _ = fs::write(repo.join(".storage/curator_hotspots.json"), json);
    }
}

#[cfg(test)]
#[path = "curate_tests.rs"]
mod curate_tests;

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn test_digest_writes_bounded_md_and_hotspots_without_external_writes() {
        let dir = std::env::temp_dir().join(format!("hkit-curate-{}", std::process::id()));
        let _ = fs::remove_dir_all(&dir);
        let _ = fs::create_dir_all(dir.join("src"));
        let _ = fs::write(dir.join("harness.yaml"), "project_name: testproj\n");
        let _ = fs::write(
            dir.join("src/lib.rs"),
            "pub fn run(a: u32) -> bool {\n    true\n}\n",
        );
        let before = snapshot_non_storage(&dir);

        // Hide any installed hkit-medallion so this test never runs a real one.
        let _guard = crate::tests::ENV_LOCK
            .lock()
            .unwrap_or_else(|e| e.into_inner());
        let old_path = std::env::var_os("PATH");
        let old_dml = std::env::var_os("HKIT_DATA_ML_DIR");
        std::env::set_var("PATH", "/usr/bin:/bin");
        std::env::remove_var("HKIT_DATA_ML_DIR");
        let code = run_curate_digest(&dir);
        match old_path {
            Some(v) => std::env::set_var("PATH", v),
            None => std::env::remove_var("PATH"),
        }
        match old_dml {
            Some(v) => std::env::set_var("HKIT_DATA_ML_DIR", v),
            None => std::env::remove_var("HKIT_DATA_ML_DIR"),
        }
        drop(_guard);
        assert_eq!(code, 0);
        let digest_path = dir.join(".storage/reports/curator_digest_latest.md");
        let digest = fs::read_to_string(&digest_path).unwrap_or_default();
        assert!(!digest.is_empty());
        assert!(digest.len() <= DIGEST_MAX_BYTES);
        assert!(digest.contains("# Curator digest"));
        assert!(digest.contains("testproj"));
        assert!(digest.contains("## Ratchet"));
        let hotspots =
            fs::read_to_string(dir.join(".storage/curator_hotspots.json")).unwrap_or_default();
        assert!(!hotspots.is_empty());
        assert!(hotspots.contains("hotspots"));
        assert_eq!(before, snapshot_non_storage(&dir));
        let _ = fs::remove_dir_all(&dir);
    }

    #[test]
    fn test_de_slop_actions_use_the_project_budget() {
        let metrics = SlopMetrics {
            claude_md_lines: 120,
            suppression_count: 31,
            max_file_lines: 1085,
            ..SlopMetrics::default()
        };
        let generous = SlopBudget {
            claude_md_max_lines: 200,
            max_file_lines: 2000,
            max_suppressions: 31,
            ..SlopBudget::default()
        };
        assert_eq!(
            de_slop_actions(&metrics, &generous),
            vec!["No de-slop action needed; metrics within budget."]
        );

        let tight = SlopBudget {
            claude_md_max_lines: 80,
            max_file_lines: 750,
            max_suppressions: 30,
            ..SlopBudget::default()
        };
        assert_eq!(
            de_slop_actions(&metrics, &tight),
            vec![
                "Trim AGENTS.md/CLAUDE.md from 120 to <= 80 lines (move detail to docs/).",
                "Reduce suppressions from 31 to <= 30; fix root causes.",
                "Split the 1085 line file down to <= 750 lines.",
            ]
        );
    }

    #[test]
    fn test_refresh_medallion_reports_existing_gold_without_data_ml() {
        // A no-tool PATH keeps the installed hkit-medallion hidden, so an
        // external repo with prebuilt Gold is reused instead of refreshed.
        let dir = std::env::temp_dir().join(format!("hkit-curate-ext-{}", std::process::id()));
        let _ = fs::remove_dir_all(&dir);
        let gold = dir.join(".storage/medallion/gold");
        let _ = fs::create_dir_all(&gold);
        let _ = fs::write(gold.join("module_health.parquet"), "x");
        let old_path = std::env::var_os("PATH");
        let old_dml = std::env::var_os("HKIT_DATA_ML_DIR");
        let _guard = crate::tests::ENV_LOCK
            .lock()
            .unwrap_or_else(|e| e.into_inner());
        std::env::set_var("PATH", "/usr/bin:/bin");
        std::env::remove_var("HKIT_DATA_ML_DIR");
        let status = refresh_medallion(&dir, "testproj");
        match old_path {
            Some(v) => std::env::set_var("PATH", v),
            None => std::env::remove_var("PATH"),
        }
        match old_dml {
            Some(v) => std::env::set_var("HKIT_DATA_ML_DIR", v),
            None => std::env::remove_var("HKIT_DATA_ML_DIR"),
        }
        drop(_guard);
        assert_eq!(status, "using existing Gold (hkit-data not installed)");
        let _ = fs::remove_dir_all(&dir);
    }

    /// Snapshot (relative path, bytes) of every non-`.storage` file under dir.
    fn snapshot_non_storage(root: &Path) -> Vec<(String, Vec<u8>)> {
        fn walk(root: &Path, at: &Path, out: &mut Vec<(String, Vec<u8>)>) {
            let Ok(entries) = fs::read_dir(at) else {
                return;
            };
            for entry in entries.flatten() {
                let path = entry.path();
                let rel = path.strip_prefix(root).unwrap_or(&path);
                let rel_s = rel.to_string_lossy().replace('\\', "/");
                if rel_s == ".storage" || rel_s.starts_with(".storage/") {
                    continue;
                }
                if path.is_dir() {
                    walk(root, &path, out);
                } else if let Ok(bytes) = fs::read(&path) {
                    out.push((rel_s, bytes));
                }
            }
        }
        let mut out = Vec::new();
        walk(root, root, &mut out);
        out.sort_by(|a, b| a.0.cmp(&b.0));
        out
    }
}
