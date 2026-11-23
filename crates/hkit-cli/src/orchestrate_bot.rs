//! `hkit orchestrate --bot <path>`: roda o loop dreamer → lucid → architect.
//!
//! Backend determinístico/offline: o dreamer escreve `outputs/output.md` a partir
//! do template `dreamer.md`; o lucid avalia o output contra `answer-key.md`
//! (marcadores `expected:`); o architect escreve `versions/v{N+1}-dreamer.md`
//! em caso de falha. A aprovação humana só é concedida com `y` explícito
//! (EOF rejeita — fail-closed). `HIKIT_AUTO_APPROVE=1` é um escape explícito
//! de CI, não um default.

use crate::canonical_repo;
use crate::dream_metrics;
use serde::Deserialize;
use std::fs;
use std::io::{self, BufRead};
use std::path::Path;

#[derive(Debug, Deserialize)]
#[allow(dead_code)]
struct BotConfig {
    dreamer: DreamerConfig,
    lucid: LucidConfig,
    architect: ArchitectConfig,
    #[serde(rename = "loop")]
    loop_: LoopConfig,
}

#[derive(Debug, Deserialize)]
#[allow(dead_code)]
struct DreamerConfig {
    role: String,
    pool: String,
    prompt: String,
}

#[derive(Debug, Deserialize)]
#[allow(dead_code)]
struct LucidConfig {
    role: String,
    pool: String,
    prompt: String,
}

#[derive(Debug, Deserialize)]
#[allow(dead_code)]
struct ArchitectConfig {
    role: String,
    pool: String,
    prompt: String,
}

#[derive(Debug, Deserialize)]
#[allow(dead_code)]
struct LoopConfig {
    level: u8,
    max_iters: u8,
    token_budget: u64,
    eval_threshold: f64,
}

/// Executa o loop self-improving: dreamer → lucid → architect.
pub(crate) fn run_orchestrate_bot(bot_path: &Path, repo: &Path) -> u8 {
    let repo_abs = canonical_repo(repo);
    let repo = repo_abs.as_path();

    if !bot_path.exists() {
        eprintln!(
            "hkit orchestrate: bot.yaml não encontrado em {}",
            bot_path.display()
        );
        return 1;
    }

    let content = match fs::read_to_string(bot_path) {
        Ok(c) => c,
        Err(e) => {
            eprintln!("hkit orchestrate: falha ao ler bot.yaml: {e}");
            return 1;
        }
    };

    let config: BotConfig = match yaml_serde::from_str(&content) {
        Ok(c) => c,
        Err(e) => {
            eprintln!("hkit orchestrate: bot.yaml inválido: {e}");
            return 1;
        }
    };

    let bot_dir = bot_path.parent().unwrap_or(bot_path).to_path_buf();
    let bot_name = bot_dir
        .file_name()
        .and_then(|s| s.to_str())
        .unwrap_or("bot")
        .to_string();

    println!(
        "hkit orchestrate: iniciando loop (level {}, max_iters {})",
        config.loop_.level, config.loop_.max_iters
    );

    let max_iters = config.loop_.max_iters.max(1);
    let mut last_pass = false;
    for iter in 1..=max_iters {
        println!(
            "  iteração {}: dreamer gera → lucid avalia → architect propõe",
            iter
        );

        // Dreamer: escreve outputs/output.md a partir do template dreamer.md.
        let output_path = bot_dir.join("outputs").join("output.md");
        let dreamer_prompt = bot_dir.join("dreamer.md");
        let dreamer_content = fs::read_to_string(&dreamer_prompt).unwrap_or_default();
        if let Err(e) = fs::create_dir_all(output_path.parent().unwrap_or(&bot_dir)) {
            eprintln!("hkit orchestrate: falha ao criar outputs/: {e}");
            return 1;
        }
        let output_content = format!(
            "# output.md (deterministic backend)\n# dreamer prompt: {}\n\n{}\n",
            dreamer_prompt.display(),
            dreamer_content
        );
        if let Err(e) = fs::write(&output_path, &output_content) {
            eprintln!("hkit orchestrate: falha ao escrever output.md: {e}");
            return 1;
        }

        // Lucid: avalia output.md contra answer-key.md (marcadores `expected:`).
        let answer_key = bot_dir.join("answer-key.md");
        let ak_content = fs::read_to_string(&answer_key).unwrap_or_default();
        let expected: Vec<&str> = ak_content
            .lines()
            .filter_map(|l| l.trim().strip_prefix("expected:"))
            .map(|s| s.trim())
            .filter(|s| !s.is_empty())
            .collect();
        let matched = expected
            .iter()
            .filter(|m| output_content.contains(**m))
            .count();
        let score = if expected.is_empty() {
            0.0
        } else {
            matched as f64 / expected.len() as f64
        };
        let pass = score >= config.loop_.eval_threshold;

        let tokens = output_content.len() as u64;
        let cost = 0.0f64;
        dream_metrics::emit_iteration(
            &bot_name,
            if pass { "success" } else { "fail" },
            0.0,
            tokens,
            cost,
            repo,
        );
        dream_metrics::emit_verdict(&bot_name, "case-1", score, pass, repo);

        if pass {
            println!("  iteração {}: pass (score {:.2})", iter, score);
            last_pass = true;
            if config.loop_.level >= 2 {
                println!("  aguardando aprovação humana (y/n)...");
                let approved = read_approval();
                if approved {
                    println!("  aprovado: promovendo candidato");
                    dream_metrics::emit_architect(&bot_name, "style", true, repo);
                } else {
                    println!("  rejeitado: mantendo versão atual");
                    dream_metrics::emit_architect(&bot_name, "style", false, repo);
                }
            }
            break;
        } else {
            println!("  iteração {}: fail (score {:.2})", iter, score);
            // Architect: escreve versions/v{N+1}-dreamer.md com o motivo.
            let versions_dir = bot_dir.join("versions");
            if let Err(e) = fs::create_dir_all(&versions_dir) {
                eprintln!("hkit orchestrate: falha ao criar versions/: {e}");
                return 1;
            }
            let version_file = versions_dir.join(format!("v{}-dreamer.md", iter + 1));
            let version_content = format!(
                "# v{}-dreamer.md\n# iteração {} falhou (score {:.2} < threshold {:.2})\n# expected markers: {}\n# matched: {}\n\n{}\n",
                iter + 1,
                iter,
                score,
                config.loop_.eval_threshold,
                expected.len(),
                matched,
                dreamer_content
            );
            if let Err(e) = fs::write(&version_file, &version_content) {
                eprintln!("hkit orchestrate: falha ao escrever version file: {e}");
                return 1;
            }
            if iter == max_iters {
                println!("  max_iters atingido sem pass");
            }
        }
    }

    println!("hkit orchestrate: loop concluído");
    if last_pass {
        0
    } else {
        1
    }
}

fn read_approval() -> bool {
    // Escape explícito de CI: HIKIT_AUTO_APPROVE=1.
    if std::env::var("HIKIT_AUTO_APPROVE").as_deref() == Ok("1") {
        return true;
    }
    let stdin = io::stdin();
    let mut line = String::new();
    if stdin.lock().read_line(&mut line).is_err() {
        return false; // fail-closed: EOF ou erro rejeita
    }
    if line.trim().is_empty() {
        return false; // EOF rejeita
    }
    matches!(
        line.trim().to_lowercase().as_str(),
        "y" | "yes" | "s" | "sim"
    )
}

#[cfg(test)]
#[allow(clippy::unwrap_used, clippy::expect_used)]
mod tests {
    use super::*;

    #[test]
    fn test_orchestrate_rejects_missing_bot() {
        let tmp =
            std::env::temp_dir().join(format!("hkit-orchestrate-test-{}", std::process::id()));
        let _ = fs::remove_dir_all(&tmp);
        fs::create_dir_all(&tmp).unwrap();

        let missing = tmp.join("nonexistent.yaml");
        assert_eq!(run_orchestrate_bot(&missing, &tmp), 1);

        let _ = fs::remove_dir_all(&tmp);
    }

    #[test]
    fn test_orchestrate_runs_with_valid_bot() {
        let tmp = std::env::temp_dir().join(format!("hkit-orchestrate-ok-{}", std::process::id()));
        let _ = fs::remove_dir_all(&tmp);
        fs::create_dir_all(&tmp).unwrap();
        let bot = tmp.join("bot.yaml");
        fs::write(
            &bot,
            "dreamer:\n  role: implementer\n  pool: dreamer\n  prompt: d.md\nlucid:\n  role: reviewer\n  pool: lucid\n  prompt: l.md\narchitect:\n  role: curator\n  pool: architect\n  prompt: a.md\nloop:\n  level: 2\n  max_iters: 1\n  token_budget: 1000\n  eval_threshold: 0.85\n",
        )
        .unwrap();
        // answer-key com marcador esperado que o output determinístico contém.
        let bot_dir = tmp.join(".hkit").join("bots").join("test-bot");
        fs::create_dir_all(&bot_dir).unwrap();
        fs::write(
            bot_dir.join("answer-key.md"),
            "# answer-key\nexpected: output.md\n",
        )
        .unwrap();
        fs::write(bot_dir.join("dreamer.md"), "# dreamer\n").unwrap();
        // bot.yaml deve estar no mesmo dir do answer-key.
        let bot_yaml = bot_dir.join("bot.yaml");
        fs::write(
            &bot_yaml,
            "dreamer:\n  role: implementer\n  pool: dreamer\n  prompt: d.md\nlucid:\n  role: reviewer\n  pool: lucid\n  prompt: l.md\narchitect:\n  role: curator\n  pool: architect\n  prompt: a.md\nloop:\n  level: 2\n  max_iters: 1\n  token_budget: 1000\n  eval_threshold: 0.85\n",
        )
        .unwrap();
        std::env::set_var("HIKIT_AUTO_APPROVE", "1");
        assert_eq!(run_orchestrate_bot(&bot_yaml, &tmp), 0);
        let _ = fs::remove_dir_all(&tmp);
    }

    #[test]
    fn test_orchestrate_fails_when_no_expected_markers() {
        let tmp =
            std::env::temp_dir().join(format!("hkit-orchestrate-fail-{}", std::process::id()));
        let _ = fs::remove_dir_all(&tmp);
        fs::create_dir_all(&tmp).unwrap();
        let bot_dir = tmp.join(".hkit").join("bots").join("test-bot");
        fs::create_dir_all(&bot_dir).unwrap();
        fs::write(
            bot_dir.join("bot.yaml"),
            "dreamer:\n  role: implementer\n  pool: dreamer\n  prompt: d.md\nlucid:\n  role: reviewer\n  pool: lucid\n  prompt: l.md\narchitect:\n  role: curator\n  pool: architect\n  prompt: a.md\nloop:\n  level: 1\n  max_iters: 1\n  token_budget: 1000\n  eval_threshold: 0.85\n",
        )
        .unwrap();
        fs::write(bot_dir.join("answer-key.md"), "# answer-key\n").unwrap();
        fs::write(bot_dir.join("dreamer.md"), "# dreamer\n").unwrap();
        // Sem marcadores expected: score = 0.0 < threshold -> fail -> exit 1.
        assert_eq!(run_orchestrate_bot(&bot_dir.join("bot.yaml"), &tmp), 1);
        let _ = fs::remove_dir_all(&tmp);
    }
}
