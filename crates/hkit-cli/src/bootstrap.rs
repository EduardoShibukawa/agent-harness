//! `hkit bootstrap dream-loop`: cria a estrutura de um bot self-improving
//! (dreamer/lucid/architect) dentro do repo.

use crate::canonical_repo;
use serde::Deserialize;
use std::fs;
use std::path::Path;

#[derive(Debug, Deserialize)]
#[allow(dead_code)]
struct BootstrapConfig {
    slug: String,
    level: u8,
    fs_globs: String,
}

/// Cria `.hkit/bots/<slug>/{bot.yaml,dreamer.md,lucid.md,architect.md,answer-key.md,versions/}`.
pub(crate) fn run_bootstrap_dream_loop(name: &str, level: u8, fs_globs: &str, repo: &Path) -> u8 {
    let repo_abs = canonical_repo(repo);
    let repo = repo_abs.as_path();

    // Verifica se harness.yaml existe
    if !repo.join("harness.yaml").exists() {
        eprintln!(
            "hkit bootstrap: harness.yaml não encontrado em {}",
            repo.display()
        );
        return 1;
    }

    // Diretório alvo
    let bot_dir = repo.join(".hkit/bots").join(name);
    let _ = fs::create_dir_all(bot_dir.join("versions"));

    // Escreve bot.yaml (placeholder válido)
    let bot_yaml = format!(
        r#"dreamer:
  role: implementer
  pool: dreamer
  prompt: "dreamer.md"
  tools: [read, write, bash, grep, glob, task]
  fs_globs:
    - "{}"
    - ".hkit/bots/{}/**"
    - "!/.hkit/bots/{}/answer-key.md"
    - "!/.hkit/bots/{}/lucid.md"
    - "!/.hkit/bots/{}/architect.md"

lucid:
  role: reviewer
  pool: lucid
  prompt: "lucid.md"
  tools: [read]
  fs_globs:
    - ".hkit/bots/{}/answer-key.md"
    - ".hkit/bots/{}/outputs/**"
    - "!/.hkit/bots/{}/dreamer.md"
    - "!/.hkit/bots/{}/architect.md"

architect:
  role: curator
  pool: architect
  prompt: "architect.md"
  tools: [read, write]
  fs_globs:
    - ".hkit/bots/{}/dreamer.md"
    - ".hkit/bots/{}/verdict.json"
    - ".hkit/bots/{}/versions/**"
  write_globs:
    - ".hkit/bots/{}/versions/**"

loop:
  level: {}
  max_iters: 10
  token_budget: 500000
  eval_threshold: 0.85

metrics:
  primary: ["answer_key_match", "pain_score"]
  secondary: ["user_correction_count", "tokens_used", "iteration_count"]
  thresholds:
    answer_key_match: 0.85
    pain_score: 0.3
    max_tokens_per_iter: 50000
"#,
        fs_globs, name, name, name, name, name, name, name, name, name, name, name, name, level
    );

    match fs::write(bot_dir.join("bot.yaml"), bot_yaml) {
        Ok(_) => println!(
            "bootstrap dream-loop: criado .hkit/bots/{}/bot.yaml (level {})",
            name, level
        ),
        Err(e) => {
            eprintln!("hkit bootstrap: falha ao escrever bot.yaml: {e}");
            return 1;
        }
    }

    // Cria arquivos vazios de prompt (placeholders)
    for prompt in ["dreamer.md", "lucid.md", "architect.md", "answer-key.md"] {
        let path = bot_dir.join(prompt);
        if !path.exists() {
            let content = format!("# {prompt}\n# Substitua pelo conteúdo do prompt adequado.\n");
            if let Err(e) = fs::write(&path, content) {
                eprintln!("hkit bootstrap: falha ao escrever {prompt}: {e}");
                return 1;
            }
        }
    }

    println!(
        "bootstrap dream-loop: estrutura criada em .hkit/bots/{}/",
        name
    );
    0
}

#[cfg(test)]
#[allow(clippy::unwrap_used, clippy::expect_used)]
mod tests {
    use super::*;

    #[test]
    fn test_bootstrap_creates_structure() {
        let tmp = std::env::temp_dir().join(format!("hkit-bootstrap-test-{}", std::process::id()));
        let _ = fs::remove_dir_all(&tmp);
        fs::create_dir_all(&tmp).unwrap();

        // Cria harness.yaml mínimo
        fs::write(
            tmp.join("harness.yaml"),
            "version: 1\nproject_name: test\nstacks: [rust]\n",
        )
        .unwrap();

        assert_eq!(run_bootstrap_dream_loop("test-bot", 2, "src/**", &tmp), 0);
        assert!(tmp.join(".hkit/bots/test-bot/bot.yaml").exists());
        assert!(tmp.join(".hkit/bots/test-bot/dreamer.md").exists());
        assert!(tmp.join(".hkit/bots/test-bot/lucid.md").exists());
        assert!(tmp.join(".hkit/bots/test-bot/architect.md").exists());
        assert!(tmp.join(".hkit/bots/test-bot/answer-key.md").exists());
        assert!(tmp.join(".hkit/bots/test-bot/versions").is_dir());

        let _ = fs::remove_dir_all(&tmp);
    }
}
