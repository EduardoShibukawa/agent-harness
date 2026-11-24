//! CLI de observabilidade do Dream Loop, baseada em telemetria real.

use crate::canonical_repo;
use chrono::{Duration, Utc};
use serde_json::Value;
use std::fs;
use std::io::BufRead;
use std::path::{Path, PathBuf};

use crate::orchestrate_bot::IterationRecord;

fn telemetry_path(repo: &Path, bot: &str) -> PathBuf {
    repo.join(".storage/dream_loop")
        .join(bot)
        .join("iterations.jsonl")
}

fn verdict_path(repo: &Path, bot: &str) -> PathBuf {
    repo.join(".hkit/bots").join(bot).join("verdict.json")
}

fn load_records(repo: &Path, bot: &str) -> Vec<IterationRecord> {
    let path = telemetry_path(repo, bot);
    let file = match fs::File::open(&path) {
        Ok(f) => f,
        Err(_) => return Vec::new(),
    };
    std::io::BufReader::new(file)
        .lines()
        .map_while(Result::ok)
        .filter_map(|line| serde_json::from_str::<IterationRecord>(&line).ok())
        .collect()
}

fn load_verdict(repo: &Path, bot: &str) -> Option<Value> {
    let content = fs::read_to_string(verdict_path(repo, bot)).ok()?;
    serde_json::from_str(&content).ok()
}

fn since_cutoff(since: &str) -> Option<String> {
    let trimmed = since.trim();
    if trimmed.is_empty() || trimmed == "all" {
        return None;
    }
    if let Some(days) = trimmed
        .strip_suffix('d')
        .and_then(|n| n.parse::<i64>().ok())
    {
        return Some((Utc::now() - Duration::days(days)).to_rfc3339());
    }
    if let Some(hours) = trimmed
        .strip_suffix('h')
        .and_then(|n| n.parse::<i64>().ok())
    {
        return Some((Utc::now() - Duration::hours(hours)).to_rfc3339());
    }
    Some(trimmed.to_string())
}

fn filter_since<'a>(records: &'a [IterationRecord], since: &str) -> Vec<&'a IterationRecord> {
    match since_cutoff(since) {
        None => records.iter().collect(),
        Some(cutoff) => records
            .iter()
            .filter(|r| r.timestamp_utc.as_str() >= cutoff.as_str())
            .collect(),
    }
}

pub(crate) fn run_dream_loop_status(bot: &str, repo: &Path) -> u8 {
    let repo_abs = canonical_repo(repo);
    let repo = repo_abs.as_path();
    let records = load_records(repo, bot);
    let metrics_path = repo.join(".storage/metrics/dream_loop.prom");
    let last = records.last();
    println!("dream-loop status: bot={bot} iterations={}", records.len());
    match last {
        Some(r) => println!(
            "  status={} score={:.3} model={} version={}",
            if r.pass { "pass" } else { "fail" },
            r.score,
            r.model,
            r.version
        ),
        None => println!("  status=pending (sem iterações)"),
    }
    if metrics_path.exists() {
        if let Ok(content) = fs::read_to_string(&metrics_path) {
            for line in content.lines().filter(|l| l.contains(bot)).take(20) {
                println!("  {line}");
            }
        }
    }
    0
}

pub(crate) fn run_dream_loop_quality(bot: &str, repo: &Path, since: &str) -> u8 {
    let repo_abs = canonical_repo(repo);
    let repo = repo_abs.as_path();
    let records = load_records(repo, bot);
    let used = filter_since(&records, since);
    let n = used.len();
    let pass = used.iter().filter(|r| r.pass).count();
    let pass_rate = if n == 0 { 0.0 } else { pass as f64 / n as f64 };
    let avg_score = if n == 0 {
        0.0
    } else {
        used.iter().map(|r| r.score).sum::<f64>() / n as f64
    };
    println!("dream-loop quality: bot={bot} since={since}");
    println!("  pass_rate={pass_rate:.3} avg_score={avg_score:.3} samples={n}");
    0
}

pub(crate) fn run_dream_loop_architect_report(bot: &str, repo: &Path) -> u8 {
    let repo_abs = canonical_repo(repo);
    let repo = repo_abs.as_path();
    let records = load_records(repo, bot);
    let proposed: Vec<_> = records.iter().filter(|r| r.change_type != "none").collect();
    let deltas: Vec<String> = proposed
        .iter()
        .map(|r| format!("{}:{:.3}", r.version, r.score))
        .collect();
    let mut change_types: Vec<String> = proposed.iter().map(|r| r.change_type.clone()).collect();
    change_types.sort();
    change_types.dedup();
    println!("dream-loop architect-report: bot={bot}");
    println!(
        "  change_types=[{}] score_deltas=[{}]",
        change_types.join(","),
        deltas.join(",")
    );
    0
}

pub(crate) fn run_dream_loop_cost(bot: &str, repo: &Path, since: &str) -> u8 {
    let repo_abs = canonical_repo(repo);
    let repo = repo_abs.as_path();
    let records = load_records(repo, bot);
    let used = filter_since(&records, since);
    let total = if used.is_empty() {
        0.0
    } else {
        used.iter().map(|r| r.cost_usd).sum::<f64>().max(0.0)
    };
    let tokens: u64 = used.iter().map(|r| r.tokens).sum();
    println!("dream-loop cost: bot={bot} since={since}");
    println!("  total_cost={total:.4} tokens={tokens}");
    0
}

pub(crate) fn run_dream_loop_trace(bot: &str, repo: &Path, iteration: u32) -> u8 {
    let repo_abs = canonical_repo(repo);
    let repo = repo_abs.as_path();
    let records = load_records(repo, bot);
    println!("dream-loop trace: bot={bot} iteration={iteration}");
    match records.iter().find(|r| r.iteration == iteration) {
        Some(r) => {
            println!(
                "  {}",
                serde_json::to_string(r).unwrap_or_else(|_| "{}".to_string())
            );
            if let Some(v) = load_verdict(repo, bot) {
                println!("  verdict={v}");
            }
        }
        None => println!("  (sem dados para esta iteração)"),
    }
    0
}

#[cfg(test)]
mod tests {
    use super::*;

    fn write_record(path: &Path, iteration: u32, pass: bool, score: f64, cost: f64) {
        let record = IterationRecord {
            iteration,
            timestamp_utc: Utc::now().to_rfc3339(),
            version: iteration + 1,
            score,
            pass,
            tokens: 10,
            cost_usd: cost,
            duration_secs: 1.0,
            model: "test/model".to_string(),
            change_type: if pass { "none" } else { "dreamer" }.to_string(),
            approved: pass,
        };
        let line = serde_json::to_string(&record).unwrap_or_default();
        if let Some(parent) = path.parent() {
            let _ = fs::create_dir_all(parent);
        }
        let _ = fs::write(path, format!("{line}\n"));
    }

    #[test]
    fn status_quality_cost_read_real_telemetry() -> Result<(), String> {
        let tmp = std::env::temp_dir().join(format!("hkit-dobs-real-{}", std::process::id()));
        let _ = fs::remove_dir_all(&tmp);
        fs::create_dir_all(&tmp).map_err(|e| format!("{e:?}"))?;
        let path = telemetry_path(&tmp, "bot");
        write_record(&path, 1, false, 0.4, 0.01);
        write_record(&path, 2, true, 0.9, 0.02);
        let records = load_records(&tmp, "bot");
        assert_eq!(filter_since(&records, "7d").len(), 1);
        assert_eq!(filter_since(&records, "30d").len(), 1);
        assert_eq!(run_dream_loop_status("bot", &tmp), 0);
        assert_eq!(run_dream_loop_quality("bot", &tmp, "7d"), 0);
        assert_eq!(run_dream_loop_architect_report("bot", &tmp), 0);
        assert_eq!(run_dream_loop_cost("bot", &tmp, "30d"), 0);
        assert_eq!(run_dream_loop_trace("bot", &tmp, 2), 0);
        let _ = fs::remove_dir_all(&tmp);
        Ok(())
    }

    #[test]
    fn no_telemetry_is_safe() -> Result<(), String> {
        let tmp = std::env::temp_dir().join(format!("hkit-dobs-empty-{}", std::process::id()));
        let _ = fs::remove_dir_all(&tmp);
        fs::create_dir_all(&tmp).map_err(|e| format!("{e:?}"))?;
        assert_eq!(run_dream_loop_status("missing", &tmp), 0);
        assert_eq!(run_dream_loop_quality("missing", &tmp, "all"), 0);
        let _ = fs::remove_dir_all(&tmp);
        Ok(())
    }
}
