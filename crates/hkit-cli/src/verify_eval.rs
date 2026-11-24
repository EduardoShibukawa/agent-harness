//! `hkit verify --eval`: avalia o dreamer contra o answer-key.

use crate::{canonical_repo, data_ml_dir};
use std::path::Path;
use std::process::Command;

/// Executa a verificação de eval para um bot.
pub(crate) fn run_verify_eval(eval_path: &Path, bot_slug: &str, repo: &Path) -> u8 {
    let repo_abs = canonical_repo(repo);
    let repo = repo_abs.as_path();

    if !repo.join("harness.yaml").exists() {
        eprintln!(
            "hkit verify --eval: harness.yaml não encontrado em {}",
            repo.display()
        );
        return 1;
    }

    let Some(py_dir) = data_ml_dir(repo) else {
        eprintln!("hkit verify --eval: data-ml não encontrado");
        return 1;
    };
    let python = py_dir.join("verify_eval.py");
    if !python.exists() {
        eprintln!("hkit verify --eval: data-ml/verify_eval.py não encontrado");
        return 1;
    }

    let output = Command::new("uv")
        .args([
            "run",
            "python",
            python.to_str().unwrap_or("verify_eval.py"),
            "verify",
            "--bot",
            bot_slug,
            "--repo",
            repo.to_str().unwrap_or("."),
            "--answer-key",
            eval_path.to_str().unwrap_or("answer-key.md"),
        ])
        .current_dir(&py_dir)
        .output();

    match output {
        Ok(out) => {
            let stdout = String::from_utf8_lossy(&out.stdout);
            if !stdout.trim().is_empty() {
                println!("{}", stdout.trim());
            }
            if !out.status.success() {
                eprintln!("{}", String::from_utf8_lossy(&out.stderr));
                return 1;
            }
            0
        }
        Err(e) => {
            eprintln!("hkit verify --eval: falha ao executar uv: {e}");
            1
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::fs;

    #[test]
    fn test_verify_eval_rejects_missing_repo() -> Result<(), String> {
        let tmp = std::env::temp_dir().join(format!("hkit-verifyeval-test-{}", std::process::id()));
        let _ = fs::remove_dir_all(&tmp);
        fs::create_dir_all(&tmp).map_err(|e| format!("{e:?}"))?;
        let ak = tmp.join("answer-key.md");
        let _ = fs::write(&ak, "# ak\n");
        assert_eq!(run_verify_eval(&ak, "x", &tmp), 1);
        let _ = fs::remove_dir_all(&tmp);
        Ok(())
    }
}
