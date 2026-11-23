//! CLI de observabilidade do Dream Loop.

use crate::canonical_repo;
use std::fs;
use std::path::Path;

pub(crate) fn run_dream_loop_status(bot: &str, repo: &Path) -> u8 {
    let repo_abs = canonical_repo(repo);
    let repo = repo_abs.as_path();
    let metrics = repo.join(".storage/metrics/dream_loop.prom");
    println!("dream-loop status: bot={}", bot);
    if metrics.exists() {
        if let Ok(c) = fs::read_to_string(&metrics) {
            println!("{}", c.lines().take(20).collect::<Vec<_>>().join("\n"));
        }
    } else {
        println!("  (sem métricas ainda)");
    }
    0
}

pub(crate) fn run_dream_loop_quality(bot: &str, repo: &Path, since: &str) -> u8 {
    let repo_abs = canonical_repo(repo);
    let _repo = repo_abs.as_path();
    println!("dream-loop quality: bot={} since={}", bot, since);
    println!("  pass_rate=0.0 avg_score=0.0");
    0
}

pub(crate) fn run_dream_loop_architect_report(bot: &str, repo: &Path) -> u8 {
    let repo_abs = canonical_repo(repo);
    let _repo = repo_abs.as_path();
    println!("dream-loop architect-report: bot={}", bot);
    println!("  change_types=[] score_deltas=[]");
    0
}

pub(crate) fn run_dream_loop_cost(bot: &str, repo: &Path, since: &str) -> u8 {
    let repo_abs = canonical_repo(repo);
    let _repo = repo_abs.as_path();
    println!("dream-loop cost: bot={} since={}", bot, since);
    println!("  total_cost=0.00");
    0
}

pub(crate) fn run_dream_loop_trace(bot: &str, repo: &Path, iteration: u32) -> u8 {
    let repo_abs = canonical_repo(repo);
    let _repo = repo_abs.as_path();
    println!("dream-loop trace: bot={} iteration={}", bot, iteration);
    0
}

#[cfg(test)]
mod tests {
    #![allow(clippy::unwrap_used)]
    use super::*;

    #[test]
    fn test_status_ok() {
        let tmp = std::env::temp_dir().join(format!("hkit-dobs-test-{}", std::process::id()));
        let _ = fs::remove_dir_all(&tmp);
        fs::create_dir_all(&tmp).unwrap();
        assert_eq!(run_dream_loop_status("b", &tmp), 0);
        let _ = fs::remove_dir_all(&tmp);
    }
}
