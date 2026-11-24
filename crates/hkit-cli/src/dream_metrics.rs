//! Emissor de métricas Prometheus para o Dream Loop.

use std::fs;
use std::path::Path;

fn metrics_dir(repo: &Path) -> std::path::PathBuf {
    repo.join(".storage/metrics")
}

fn append(repo: &Path, line: &str) {
    let dir = metrics_dir(repo);
    let _ = fs::create_dir_all(&dir);
    let path = dir.join("dream_loop.prom");
    let mut existing = fs::read_to_string(&path).unwrap_or_default();
    existing.push_str(line);
    existing.push('\n');
    let _ = fs::write(&path, existing);
}

pub(crate) fn emit_iteration(
    bot: &str,
    result: &str,
    duration_secs: f64,
    tokens: u64,
    cost: f64,
    repo: &Path,
) {
    append(
        repo,
        &format!(
            "dream_loop_iteration_total{{bot=\"{}\",result=\"{}\"}} 1",
            bot, result
        ),
    );
    append(
        repo,
        &format!(
            "dream_loop_iteration_duration_seconds{{bot=\"{}\"}} {}",
            bot, duration_secs
        ),
    );
    append(
        repo,
        &format!(
            "dream_loop_token_usage{{bot=\"{}\",role=\"all\"}} {}",
            bot, tokens
        ),
    );
    append(
        repo,
        &format!(
            "dream_loop_cost_usd{{bot=\"{}\",role=\"all\"}} {}",
            bot, cost
        ),
    );
}

pub(crate) fn emit_verdict(bot: &str, case_id: &str, score: f64, pass: bool, repo: &Path) {
    append(
        repo,
        &format!(
            "dream_verdict_score{{bot=\"{}\",case_id=\"{}\"}} {}",
            bot, case_id, score
        ),
    );
    append(
        repo,
        &format!(
            "dream_verdict_pass{{bot=\"{}\",case_id=\"{}\"}} {}",
            bot,
            case_id,
            if pass { 1 } else { 0 }
        ),
    );
}

pub(crate) fn emit_architect(bot: &str, change_type: &str, accepted: bool, repo: &Path) {
    append(
        repo,
        &format!(
            "dream_architect_changes_proposed{{bot=\"{}\",change_type=\"{}\"}} 1",
            bot, change_type
        ),
    );
    if accepted {
        append(
            repo,
            &format!("dream_architect_changes_accepted{{bot=\"{}\"}} 1", bot),
        );
    } else {
        append(
            repo,
            &format!("dream_architect_changes_rejected{{bot=\"{}\"}} 1", bot),
        );
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn test_emit_iteration_writes_file() -> Result<(), String> {
        let tmp = std::env::temp_dir().join(format!("hkit-metrics-test-{}", std::process::id()));
        let _ = fs::remove_dir_all(&tmp);
        fs::create_dir_all(&tmp).map_err(|e| format!("{e:?}"))?;
        emit_iteration("b", "success", 1.0, 10, 0.01, &tmp);
        assert!(tmp.join(".storage/metrics/dream_loop.prom").exists());
        let _ = fs::remove_dir_all(&tmp);
        Ok(())
    }
}
