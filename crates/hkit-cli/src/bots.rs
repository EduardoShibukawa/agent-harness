//! `hkit curate --bots`: read-only Bot Steward governance over `<bots_dir>/*/SOUL.md`.
//!
//! Never writes to the bots directory. Only `.storage/` receives derived state.
#![forbid(unsafe_code)]
#![deny(clippy::unwrap_used, clippy::expect_used, clippy::panic)]
use crate::{
    canonical_repo, format_utc_iso, now_epoch_secs,
    util::{read_gold_json, truncate_utf8},
};
use serde::Serialize;
use serde_json::{json, Map, Value};
use std::collections::{BTreeMap, BTreeSet};
use std::env;
use std::fs;
use std::path::{Path, PathBuf};

const SOUL_MAX_LINES: usize = 40;
const DIGEST_BOTS_MAX_BYTES: usize = 1024;

#[derive(Clone, Debug, PartialEq, Eq, Serialize)]
struct Bot {
    slug: String,
    name: String,
    lines: usize,
    blake3: String,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize)]
struct Finding {
    code: &'static str,
    severity: &'static str,
    slug: String,
    detail: String,
}

pub(crate) fn default_bots_dir() -> PathBuf {
    PathBuf::from(env::var("HOME").unwrap_or_default()).join(".orca/bots")
}

fn baseline_path(repo: &Path) -> PathBuf {
    repo.join(".storage/bots_baseline.json")
}

/// Scan each `<bots_dir>/<slug>/SOUL.md` read-only; derive facts for governance.
fn scan_bots(dir: &Path) -> Vec<Bot> {
    let Ok(entries) = fs::read_dir(dir) else {
        return Vec::new();
    };
    let mut bots = Vec::new();
    for entry in entries.flatten() {
        let Ok(ft) = entry.file_type() else {
            continue;
        };
        if !ft.is_dir() {
            continue;
        }
        let path = entry.path();
        let soul = path.join("SOUL.md");
        if !soul.is_file() {
            continue;
        }
        let Ok(bytes) = fs::read(&soul) else {
            continue;
        };
        let slug = entry.file_name().to_string_lossy().to_string();
        let lines = String::from_utf8_lossy(&bytes).lines().count();
        let hash = blake3::hash(&bytes).to_hex().to_string();
        let name = fs::read_to_string(path.join("bot.json"))
            .ok()
            .and_then(|raw| serde_json::from_str::<Value>(&raw).ok())
            .and_then(|v| v.get("name").and_then(Value::as_str).map(str::to_string))
            .unwrap_or_else(|| slug.clone());
        bots.push(Bot {
            slug,
            name,
            lines,
            blake3: hash,
        });
    }
    bots.sort_by(|a, b| a.slug.cmp(&b.slug));
    bots
}

fn load_baseline(repo: &Path) -> BTreeMap<String, Value> {
    let raw = fs::read_to_string(baseline_path(repo)).unwrap_or_default();
    serde_json::from_str::<Value>(&raw)
        .ok()
        .and_then(|v| v.get("bots").and_then(Value::as_object).cloned())
        .map(|m| m.into_iter().collect())
        .unwrap_or_default()
}

/// Pure governance evaluation: no I/O.
fn evaluate(bots: &[Bot], baseline: &BTreeMap<String, Value>) -> Vec<Finding> {
    let mut out = Vec::new();
    let mut seen = BTreeSet::new();
    for bot in bots {
        seen.insert(bot.slug.as_str());
        if bot.lines > SOUL_MAX_LINES {
            out.push(Finding {
                code: "HG-BOT-SOUL-BLOAT",
                severity: "error",
                slug: bot.slug.clone(),
                detail: format!("SOUL.md has {} lines (max {SOUL_MAX_LINES})", bot.lines),
            });
        }
        match baseline.get(&bot.slug) {
            None => out.push(Finding {
                code: "HG-BOT-SOUL-UNBASELINED",
                severity: "warn",
                slug: bot.slug.clone(),
                detail: "no approved baseline entry".to_string(),
            }),
            Some(entry) => {
                let hash = entry.get("blake3").and_then(Value::as_str).unwrap_or("");
                if hash != bot.blake3 {
                    out.push(Finding {
                        code: "HG-BOT-SOUL-DRIFT",
                        severity: "error",
                        slug: bot.slug.clone(),
                        detail: "SOUL.md hash differs from approved baseline".to_string(),
                    });
                }
            }
        }
    }
    for slug in baseline.keys() {
        if !seen.contains(slug.as_str()) {
            out.push(Finding {
                code: "HG-BOT-SOUL-MISSING",
                severity: "error",
                slug: slug.clone(),
                detail: "baselined bot SOUL.md is gone".to_string(),
            });
        }
    }
    out
}

fn write_baseline(repo: &Path, baseline: &Value) {
    let path = baseline_path(repo);
    if let Some(parent) = path.parent() {
        let _ = fs::create_dir_all(parent);
    }
    let Ok(json) = serde_json::to_string_pretty(baseline) else {
        return;
    };
    let tmp = path.with_extension("json.tmp");
    if fs::write(&tmp, json).is_ok() {
        let _ = fs::rename(&tmp, &path);
    }
}

/// The ONLY baseline writer. Re-approves unchanged hashes (keeps `approved_at`).
pub(crate) fn run_approve(repo: &Path, dir: &Path) -> u8 {
    let repo_abs = canonical_repo(repo);
    let repo = repo_abs.as_path();
    let bots = scan_bots(dir);
    let old = load_baseline(repo);
    let now = now_epoch_secs();
    let mut next: BTreeMap<String, Value> = BTreeMap::new();
    for bot in &bots {
        let prior_hash = old
            .get(&bot.slug)
            .and_then(|e| e.get("blake3").and_then(Value::as_str));
        let reapproved = prior_hash.is_some_and(|h| h == bot.blake3);
        let approved_at = if reapproved {
            old.get(&bot.slug)
                .and_then(|e| e.get("approved_at").and_then(Value::as_u64))
                .unwrap_or(now)
        } else {
            now
        };
        next.insert(
            bot.slug.clone(),
            json!({"blake3": bot.blake3, "lines": bot.lines, "approved_at": approved_at}),
        );
        let action = if reapproved { "reapproved" } else { "approved" };
        println!("{action}: {} ({})", bot.slug, bot.name);
    }
    write_baseline(repo, &json!({"version": 1, "bots": next}));
    0
}

struct TelemetryRow {
    agent: String,
    content: String,
    timestamp: String,
    pain: i64,
    corrections: i64,
    errors: i64,
}

/// Parse the rows of a `pi_telemetry` Gold projection into typed telemetry.
fn parse_rows(doc: &Value) -> Option<Vec<TelemetryRow>> {
    let rows = doc.get("rows")?.as_array()?;
    Some(
        rows.iter()
            .filter_map(|v| {
                Some(TelemetryRow {
                    agent: v.get("agent")?.as_str()?.to_string(),
                    content: v.get("content_redacted")?.as_str()?.to_string(),
                    timestamp: v.get("timestamp_utc")?.as_str()?.to_string(),
                    pain: v.get("pain_score")?.as_i64().unwrap_or(0),
                    corrections: v.get("user_correction_count")?.as_i64().unwrap_or(0),
                    errors: v.get("error_count")?.as_i64().unwrap_or(0),
                })
            })
            .collect(),
    )
}

/// Best-effort Gold read via the same resolver as `route.rs`. `None` => unavailable.
fn load_telemetry(repo: &Path) -> Option<Vec<TelemetryRow>> {
    let doc = read_gold_json(repo, "pi_telemetry.json")?;
    parse_rows(&doc)
}

fn metrics(rows: &[&TelemetryRow]) -> Map<String, Value> {
    let mut out = Map::new();
    out.insert("sessions".to_string(), json!(rows.len()));
    if rows.is_empty() {
        out.insert("avg_pain_score".to_string(), json!(0.0));
        out.insert("user_corrections".to_string(), json!(0));
        out.insert("errors".to_string(), json!(0));
        return out;
    }
    let pain = rows.iter().map(|r| r.pain as f64).sum::<f64>() / rows.len() as f64;
    let corr: i64 = rows.iter().map(|r| r.corrections).sum();
    let errs: i64 = rows.iter().map(|r| r.errors).sum();
    out.insert(
        "avg_pain_score".to_string(),
        json!((pain * 100.0).round() / 100.0),
    );
    out.insert("user_corrections".to_string(), json!(corr));
    out.insert("errors".to_string(), json!(errs));
    out
}

fn telemetry_for_bot(slug: &str, approved_at: Option<u64>, rows: &[TelemetryRow]) -> Value {
    let agent = format!("bot:{slug}");
    let needle = format!("/.orca/bots/{slug}");
    let matched: Vec<&TelemetryRow> = rows
        .iter()
        .filter(|r| r.agent == agent || r.content.contains(&needle))
        .collect();
    if matched.is_empty() {
        return json!({"status": "unavailable"});
    }
    let mut obj = metrics(&matched);
    obj.insert("status".to_string(), json!("ok"));
    let (before, after) = match approved_at {
        Some(epoch) => {
            let iso = format_utc_iso(epoch);
            let b: Vec<&TelemetryRow> = matched
                .iter()
                .copied()
                .filter(|r| r.timestamp < iso)
                .collect();
            let a: Vec<&TelemetryRow> = matched
                .iter()
                .copied()
                .filter(|r| r.timestamp >= iso)
                .collect();
            (Value::Object(metrics(&b)), Value::Object(metrics(&a)))
        }
        None => (Value::Null, Value::Null),
    };
    obj.insert("before".to_string(), before);
    obj.insert("after".to_string(), after);
    Value::Object(obj)
}

fn suggestions(findings: &[Finding], telemetry: &Map<String, Value>) -> Vec<Value> {
    let mut seen = BTreeSet::new();
    let mut out = Vec::new();
    for f in findings {
        if !seen.insert((f.code, f.slug.as_str())) {
            continue;
        }
        let text = match f.code {
            "HG-BOT-SOUL-BLOAT" => format!(
                "TEXT ONLY: bot '{}' SOUL.md exceeds {} lines; ask a human to trim it.",
                f.slug, SOUL_MAX_LINES
            ),
            "HG-BOT-SOUL-DRIFT" => format!(
                "TEXT ONLY: bot '{}' SOUL.md changed since approval; ask a human to review then re-approve.",
                f.slug
            ),
            "HG-BOT-SOUL-UNBASELINED" => format!(
                "TEXT ONLY: bot '{}' has no approved baseline; ask a human to approve it.",
                f.slug
            ),
            _ => format!(
                "TEXT ONLY: baselined bot '{}' SOUL.md is missing; ask a human to investigate.",
                f.slug
            ),
        };
        out.push(json!({"text": text, "requires_human_approval": true}));
    }
    for (slug, value) in telemetry {
        let pain = |k: &str| {
            value
                .get(k)
                .and_then(|m| m.get("avg_pain_score"))
                .and_then(Value::as_f64)
        };
        let sessions = |k: &str| {
            value
                .get(k)
                .and_then(|m| m.get("sessions"))
                .and_then(Value::as_u64)
        };
        if let (Some(before), Some(after), Some(1..)) =
            (pain("before"), pain("after"), sessions("after"))
        {
            if after > before {
                let text = format!(
                    "TEXT ONLY: bot '{slug}' avg pain rose after its last approved SOUL.md ({before:.2} -> {after:.2}); ask a human to review that edit."
                );
                out.push(json!({"text": text, "requires_human_approval": true}));
            }
        }
    }
    out
}

pub(crate) fn run_bots(repo: &Path, dir: &Path) -> u8 {
    let repo_abs = canonical_repo(repo);
    let repo = repo_abs.as_path();
    let bots = scan_bots(dir);
    let baseline = load_baseline(repo);
    let findings = evaluate(&bots, &baseline);
    let rows = load_telemetry(repo);
    let mut telemetry = Map::new();
    for bot in &bots {
        let approved_at = baseline
            .get(&bot.slug)
            .and_then(|e| e.get("approved_at").and_then(Value::as_u64));
        let value = match &rows {
            None => json!({"status": "unavailable"}),
            Some(r) => telemetry_for_bot(&bot.slug, approved_at, r),
        };
        telemetry.insert(bot.slug.clone(), value);
    }
    let report = json!({
        "bots": bots,
        "findings": findings,
        "telemetry": telemetry,
        "suggestions": suggestions(&findings, &telemetry),
    });
    println!("{report}");
    let path = repo.join(".storage/reports/bots_report.json");
    if let Some(parent) = path.parent() {
        let _ = fs::create_dir_all(parent);
    }
    if let Ok(json) = serde_json::to_string_pretty(&report) {
        let _ = fs::write(path, json);
    }
    if findings.iter().any(|f| f.severity == "error") {
        1
    } else {
        0
    }
}

/// Short, telemetry-free Bots section for the curator digest.
pub(crate) fn digest_section(repo: &Path, dir: &Path) -> String {
    let bots = scan_bots(dir);
    if bots.is_empty() {
        return "none detected\n".to_string();
    }
    let baseline = load_baseline(repo);
    let findings = evaluate(&bots, &baseline);
    let errors = findings.iter().filter(|f| f.severity == "error").count();
    let mut out = String::new();
    for b in &bots {
        let short: String = b.blake3.chars().take(10).collect();
        out.push_str(&format!("- {} ({} lines, {short})\n", b.slug, b.lines));
    }
    out.push_str(&format!(
        "findings: {} error(s), {} warning(s)\n",
        errors,
        findings.len() - errors
    ));
    truncate_utf8(out, DIGEST_BOTS_MAX_BYTES, "")
}

#[cfg(test)]
mod tests {
    use super::*;

    fn temp_dir(tag: &str) -> PathBuf {
        let dir = std::env::temp_dir().join(format!("hkit-bots-{tag}-{}", std::process::id()));
        let _ = fs::remove_dir_all(&dir);
        let _ = fs::create_dir_all(&dir);
        dir
    }

    fn snapshot_bytes(dir: &Path) -> Vec<(String, String)> {
        fn walk(root: &Path, at: &Path, out: &mut Vec<(String, String)>) {
            let Ok(entries) = fs::read_dir(at) else {
                return;
            };
            for entry in entries.flatten() {
                let path = entry.path();
                let rel = path.strip_prefix(root).unwrap_or(&path);
                let rel_s = rel.to_string_lossy().replace('\\', "/");
                if path.is_dir() {
                    walk(root, &path, out);
                } else if let Ok(bytes) = fs::read(&path) {
                    out.push((rel_s, blake3::hash(&bytes).to_hex().to_string()));
                }
            }
        }
        let mut out = Vec::new();
        walk(dir, dir, &mut out);
        out.sort_by(|a, b| a.0.cmp(&b.0));
        out
    }

    #[test]
    fn evaluate_detects_bloat_drift_and_unbaselined() {
        let bots = vec![
            Bot {
                slug: "big".into(),
                name: "Big".into(),
                lines: 41,
                blake3: "aaa".into(),
            },
            Bot {
                slug: "drifted".into(),
                name: "Drifted".into(),
                lines: 10,
                blake3: "new".into(),
            },
            Bot {
                slug: "fresh".into(),
                name: "Fresh".into(),
                lines: 10,
                blake3: "ccc".into(),
            },
        ];
        let baseline = BTreeMap::from([(
            "drifted".to_string(),
            json!({"blake3": "old", "lines": 10, "approved_at": 1}),
        )]);
        let codes: Vec<&str> = evaluate(&bots, &baseline).iter().map(|f| f.code).collect();
        assert!(codes.contains(&"HG-BOT-SOUL-BLOAT"));
        assert!(codes.contains(&"HG-BOT-SOUL-DRIFT"));
        assert!(codes.contains(&"HG-BOT-SOUL-UNBASELINED"));
    }

    #[test]
    fn approve_then_edit_detects_drift_without_writing_bots_dir() {
        let root = temp_dir("approve");
        let repo = root.join("repo");
        let bots_dir = root.join("bots");
        let bot = bots_dir.join("oracle");
        let _ = fs::create_dir_all(&bot);
        let _ = fs::create_dir_all(&repo);
        let soul = bot.join("SOUL.md");
        let _ = fs::write(&soul, "# Oracle\nBe helpful.\n");
        let _ = fs::write(bot.join("bot.json"), "{\"name\":\"Oracle Bot\"}\n");
        let before = snapshot_bytes(&bots_dir);

        assert_eq!(run_approve(&repo, &bots_dir), 0);
        assert!(baseline_path(&repo).exists());
        assert_eq!(
            before,
            snapshot_bytes(&bots_dir),
            "approve must not touch the bots dir"
        );
        let baseline = load_baseline(&repo);
        let approved_at = baseline
            .get("oracle")
            .and_then(|e| e.get("approved_at").and_then(Value::as_u64))
            .unwrap_or(0);
        assert!(approved_at > 0);

        // A human edits SOUL.md (outside hkit); this is the drift we must detect.
        let _ = fs::write(&soul, "# Oracle\nBe helpful.\nNew rule.\n");
        let after_edit = snapshot_bytes(&bots_dir);
        let code = run_bots(&repo, &bots_dir);
        assert_eq!(code, 1, "drift is an error finding");
        let report_raw =
            fs::read_to_string(repo.join(".storage/reports/bots_report.json")).unwrap_or_default();
        let report = serde_json::from_str::<Value>(&report_raw).unwrap_or(Value::Null);
        let codes: Vec<&str> = report["findings"]
            .as_array()
            .map(|a| {
                a.iter()
                    .filter_map(|f| f.get("code").and_then(Value::as_str))
                    .collect()
            })
            .unwrap_or_default();
        assert!(codes.contains(&"HG-BOT-SOUL-DRIFT"));
        assert_eq!(
            after_edit,
            snapshot_bytes(&bots_dir),
            "run_bots must not touch the bots dir"
        );

        // Re-approving keeps the original approved_at for an unchanged hash.
        let edited_hash = blake3::hash(&fs::read(&soul).unwrap_or_default())
            .to_hex()
            .to_string();
        write_baseline(
            &repo,
            &json!({"version": 1, "bots": {
                "oracle": {"blake3": edited_hash, "lines": 3, "approved_at": approved_at}
            }}),
        );
        assert_eq!(run_approve(&repo, &bots_dir), 0);
        let after = load_baseline(&repo);
        assert_eq!(
            after
                .get("oracle")
                .and_then(|e| e.get("approved_at").and_then(Value::as_u64)),
            Some(approved_at)
        );
        assert_eq!(after_edit, snapshot_bytes(&bots_dir));
        let _ = fs::remove_dir_all(&root);
    }

    #[test]
    fn telemetry_reads_gold_projection_without_uv() {
        let root = temp_dir("gold-telemetry");
        let gold = root.join(".storage/medallion/gold");
        let _ = fs::create_dir_all(&gold);
        let _ = fs::write(
            gold.join("pi_telemetry.json"),
            r#"{"schema_version":"gold-projections/1","kind":"pi_telemetry","rows":[{"agent":"bot:oracle","content_redacted":"bot:/.orca/bots/oracle/SOUL.md","timestamp_utc":"2026-01-02T03:04:05Z","pain_score":42,"user_correction_count":2,"error_count":1},{"agent":"bot:other","content_redacted":"x","timestamp_utc":"2026-01-01T00:00:00Z","pain_score":7,"user_correction_count":0,"error_count":0}]}"#,
        );
        // Gold JSON only: no uv/python subprocess is spawned on this path.
        let rows = load_telemetry(&root).unwrap_or_default();
        assert_eq!(rows.len(), 2);
        assert_eq!(rows[0].agent, "bot:oracle");
        assert_eq!(rows[0].content, "bot:/.orca/bots/oracle/SOUL.md");
        assert_eq!(rows[0].timestamp, "2026-01-02T03:04:05Z");
        assert_eq!(rows[0].pain, 42);
        assert_eq!(rows[0].corrections, 2);
        assert_eq!(rows[0].errors, 1);
        let summary = metrics(&rows.iter().collect::<Vec<_>>());
        assert_eq!(summary.get("sessions").and_then(Value::as_u64), Some(2));
        assert_eq!(
            summary.get("user_corrections").and_then(Value::as_u64),
            Some(2)
        );
        assert_eq!(summary.get("errors").and_then(Value::as_u64), Some(1));
        assert!(load_telemetry(&root.join("missing")).is_none());

        let _ = fs::remove_dir_all(&root);
    }
}
