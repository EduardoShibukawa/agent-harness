//! Deny `git push` from a repo whose remote points at Bronze (SPEC-H42 T02e).
//!
//! Known gap: `cd <clone> && git push` is not resolved (the hook cwd is used);
//! Seatbelt covers it on shimmed macOS hosts.
use hkit_core::bronze::url_hits_protected;
use hkit_core::shell_policy::{find_command_head, split_shell_segments, tokenize_shell};
use hkit_core::{HookDecision, PreToolInput, DEFAULT_PROTECTED_PATHS};
use std::fs;
use std::path::Path;

/// Repo dir a `git ... push` segment runs in (`-C <dir>` or `cwd`), if the command pushes.
fn push_dirs(cmd: &str, cwd: &Path) -> Vec<std::path::PathBuf> {
    let mut dirs = Vec::new();
    for seg in split_shell_segments(cmd) {
        let tokens = tokenize_shell(&seg);
        let Some((head, "git")) = find_command_head(&tokens) else {
            continue;
        };
        let (mut dir, mut i) = (cwd.to_path_buf(), head + 1);
        while let Some(tok) = tokens.get(i) {
            match tok.as_str() {
                "-C" => {
                    dir = cwd.join(tokens.get(i + 1).map_or("", String::as_str));
                    i += 2;
                }
                "-c" | "--git-dir" | "--work-tree" => i += 2,
                t if t.starts_with('-') => i += 1,
                t => {
                    if t == "push" {
                        dirs.push(dir);
                    }
                    break;
                }
            }
        }
    }
    dirs
}

/// True when `.git/config` names a protected root as any remote `url`/`pushurl`.
fn config_remote_is_bronze(config: &str, protected: &[String]) -> bool {
    let mut in_remote = false;
    for line in config.lines().map(str::trim) {
        if line.starts_with('[') {
            in_remote = line.starts_with("[remote ");
        } else if in_remote {
            if let Some((key, value)) = line.split_once('=') {
                let key = key.trim();
                if (key.eq_ignore_ascii_case("url") || key.eq_ignore_ascii_case("pushurl"))
                    && url_hits_protected(value.trim().trim_matches('"'), protected)
                {
                    return true;
                }
            }
        }
    }
    false
}

pub(crate) fn deny_push_to_bronze(input: &PreToolInput, cwd: &Path) -> Option<HookDecision> {
    let cmd = input.command.as_deref().filter(|c| c.contains("push"))?;
    let mut protected: Vec<String> = DEFAULT_PROTECTED_PATHS
        .iter()
        .map(|p| (*p).into())
        .collect();
    protected.extend(input.protected_paths.iter().cloned());
    for dir in push_dirs(cmd, cwd) {
        let git = dir.join(".git");
        let config = if git.is_dir() {
            fs::read_to_string(git.join("config")).unwrap_or_default()
        } else {
            String::new()
        };
        if config_remote_is_bronze(&config, &protected) {
            return Some(HookDecision::deny(
                "HG-BRONZE-READONLY",
                format!(
                    "blocked git push from '{}': a remote points at Bronze",
                    dir.display()
                ),
                "Bronze is read-only: never push back to it; keep the work in the clone.",
            ));
        }
    }
    None
}

#[cfg(test)]
mod tests {
    use super::*;
    use hkit_core::Decision;

    fn input(cmd: &str, protected: &str) -> PreToolInput {
        PreToolInput {
            tool_name: "Bash".into(),
            command: Some(cmd.into()),
            target_path: None,
            target_paths: Vec::new(),
            protected_paths: vec![protected.into()],
            host: None,
        }
    }

    fn repo_with_origin(root: &Path, name: &str, url: &str) -> std::path::PathBuf {
        let dir = root.join(name);
        let _ = fs::create_dir_all(dir.join(".git"));
        let _ = fs::write(
            dir.join(".git/config"),
            format!("[core]\n\tbare = false\n[remote \"origin\"]\n\turl = {url}\n"),
        );
        dir
    }

    #[test]
    fn push_denied_only_for_bronze_origin() -> Result<(), String> {
        let tmp = std::env::temp_dir().join(format!("hkit-bronze-push-{}", std::process::id()));
        let _ = fs::remove_dir_all(&tmp);
        let root = tmp.as_path();
        let stand_in = root.join("standin-bronze").display().to_string();
        let bronze = repo_with_origin(root, "clone", &format!("file://{stand_in}"));
        let plain = repo_with_origin(root, "plain", &stand_in);
        let other = repo_with_origin(root, "other", "https://example.invalid/r.git");
        let denied = |cmd: &str, cwd: &Path| deny_push_to_bronze(&input(cmd, &stand_in), cwd);
        for cmd in ["git push", "git push origin HEAD"] {
            assert!(denied(cmd, &bronze).is_some(), "{cmd}");
            assert!(denied(cmd, &plain).is_some(), "{cmd}");
        }
        let via_c = format!("git -C {} push", bronze.display());
        let decision = denied(&via_c, root).ok_or("-C push allowed")?;
        assert_eq!(decision.decision, Decision::Deny);
        assert!(denied("git push origin HEAD", &other).is_none());
        assert!(denied("git status", &bronze).is_none());
        let _ = fs::remove_dir_all(&tmp);
        Ok(())
    }
}
