//! `hkit mine eval-cases`: extrai casos de eval a partir do Gold.

use crate::{canonical_repo, data_ml_dir};
use std::path::Path;
use std::process::Command;

/// Executa a mineração de casos de eval para um bot.
pub(crate) fn run_mine_eval_cases(bot_slug: &str, repo: &Path) -> u8 {
    let repo_abs = canonical_repo(repo);
    let repo = repo_abs.as_path();

    if !repo.join("harness.yaml").exists() {
        eprintln!(
            "hkit mine: harness.yaml não encontrado em {}",
            repo.display()
        );
        return 1;
    }
    if !repo.join(".hkit/bots").join(bot_slug).exists() {
        eprintln!("hkit mine: bot '{}' não encontrado", bot_slug);
        return 1;
    }

    let Some(py_dir) = data_ml_dir(repo) else {
        eprintln!("hkit mine: data-ml não encontrado");
        return 1;
    };
    let python = py_dir.join("verify_eval.py");
    if !python.exists() {
        eprintln!("hkit mine: data-ml/verify_eval.py não encontrado");
        return 1;
    }

    let output = Command::new("uv")
        .args([
            "run",
            "python",
            python.to_str().unwrap_or("verify_eval.py"),
            "mine",
            "--bot",
            bot_slug,
            "--repo",
            repo.to_str().unwrap_or("."),
        ])
        .current_dir(&py_dir)
        .output();

    match output {
        Ok(out) => {
            if !out.status.success() {
                eprintln!(
                    "hkit mine: miner falhou: {}",
                    String::from_utf8_lossy(&out.stderr)
                );
                return 1;
            }
            let stdout = String::from_utf8_lossy(&out.stdout);
            println!("{}", stdout.trim());
            0
        }
        Err(e) => {
            eprintln!("hkit mine: falha ao executar uv: {e}");
            1
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::fs;

    #[test]
    fn test_mine_rejects_missing_repo() -> Result<(), String> {
        let tmp = std::env::temp_dir().join(format!("hkit-mine-test-{}", std::process::id()));
        let _ = fs::remove_dir_all(&tmp);
        fs::create_dir_all(&tmp).map_err(|e| format!("{e:?}"))?;
        assert_eq!(run_mine_eval_cases("x", &tmp), 1);
        let _ = fs::remove_dir_all(&tmp);
        Ok(())
    }
}
