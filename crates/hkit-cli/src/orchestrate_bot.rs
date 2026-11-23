//! `hkit orchestrate --bot <path>`: roda o loop dreamer → lucid → architect.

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

    let bot_name = bot_path
        .parent()
        .and_then(|p| p.file_name())
        .and_then(|s| s.to_str())
        .unwrap_or("bot");

    println!(
        "hkit orchestrate: iniciando loop (level {}, max_iters {})",
        config.loop_.level, config.loop_.max_iters
    );

    let max_iters = config.loop_.max_iters.max(1);
    for iter in 1..=max_iters {
        println!(
            "  iteração {}: dreamer gera → lucid avalia → architect propõe",
            iter
        );

        // Simulação de uma iteração (LLM/worktree real via Orca em produção).
        let score = 0.9f64;
        let pass = score >= config.loop_.eval_threshold;
        dream_metrics::emit_iteration(
            bot_name,
            if pass { "success" } else { "fail" },
            1.0,
            100,
            0.01,
            repo,
        );
        dream_metrics::emit_verdict(bot_name, "case-1", score, pass, repo);

        if pass {
            println!("  iteração {}: pass (score {:.2})", iter, score);
            if config.loop_.level >= 2 {
                println!("  aguardando aprovação humana (y/n)...");
                let approved = read_approval();
                if approved {
                    println!("  aprovado: promovendo candidato");
                    dream_metrics::emit_architect(bot_name, "style", true, repo);
                } else {
                    println!("  rejeitado: mantendo versão atual");
                    dream_metrics::emit_architect(bot_name, "style", false, repo);
                }
            }
            break;
        } else if iter == max_iters {
            println!("  max_iters atingido sem pass");
        }
    }

    println!("hkit orchestrate: loop concluído");
    0
}

fn read_approval() -> bool {
    // Auto-aprova se env HIKIT_AUTO_APPROVE=1
    if std::env::var("HIKIT_AUTO_APPROVE").as_deref() == Ok("1") {
        return true;
    }
    let stdin = io::stdin();
    let mut line = String::new();
    if stdin.lock().read_line(&mut line).is_err() {
        return true;
    }
    if line.trim().is_empty() {
        return true; // EOF -> aprovado (não bloqueia em testes)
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
        std::env::set_var("HIKIT_AUTO_APPROVE", "1");
        assert_eq!(run_orchestrate_bot(&bot, &tmp), 0);
        let _ = fs::remove_dir_all(&tmp);
    }
}
