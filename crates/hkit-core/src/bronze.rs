//! Bronze read-only shell check.

use crate::{HookDecision, DEFAULT_PROTECTED_PATHS};

/// Interpreter/runner command heads that can execute arbitrary inline code and
/// must never be allowed to touch a protected Bronze path via an inline script.
pub const INLINE_INTERPRETERS: &[&str] = &[
    "python", "python3", "node", "bash", "sh", "zsh", "ruby", "perl", "uv", "deno", "bun", "pwsh",
];

pub(crate) fn collect_protected_paths(extra: &[String]) -> Vec<String> {
    let mut paths: Vec<String> = DEFAULT_PROTECTED_PATHS
        .iter()
        .map(|s| (*s).to_string())
        .collect();
    for p in extra {
        if !p.is_empty() && !paths.iter().any(|existing| existing == p) {
            paths.push(p.clone());
        }
    }
    paths
}

pub(crate) fn path_hits_protected(candidate: &str, protected: &[String]) -> bool {
    let clean = candidate
        .trim()
        .trim_start_matches("./")
        .trim_end_matches('/');
    if clean.is_empty() {
        return false;
    }
    protected.iter().any(|prot| {
        let p = prot.trim().trim_start_matches("./").trim_end_matches('/');
        if p.is_empty() {
            return false;
        }
        if p.starts_with('/') {
            clean == p || clean.starts_with(&format!("{p}/"))
        } else {
            clean == p
                || clean.starts_with(&format!("{p}/"))
                || clean.ends_with(&format!("/{p}"))
                || clean.contains(&format!("/{p}/"))
        }
    })
}

fn segment_mentions_protected(raw_segment: &str, prot: &str) -> bool {
    let p = prot.trim().trim_start_matches("./").trim_end_matches('/');
    if p.is_empty() {
        return false;
    }
    let mut rest = raw_segment;
    while let Some(pos) = rest.find(p) {
        let before = rest[..pos].chars().last();
        let after = rest[pos + p.len()..].chars().next();
        let is_ident = |c: char| c.is_ascii_alphanumeric() || c == '_' || c == '-';
        if p.starts_with('/')
            || (before.is_none_or(|c| !is_ident(c)) && after.is_none_or(|c| !is_ident(c)))
        {
            return true;
        }
        rest = &rest[pos + p.len()..];
    }
    false
}

pub(crate) fn check_protected_shell_mutation(
    cmd_name: &str,
    raw_segment: &str,
    tokens: &[String],
    protected: &[String],
) -> Option<HookDecision> {
    if INLINE_INTERPRETERS.contains(&cmd_name) {
        let raw_hit = protected
            .iter()
            .any(|p| segment_mentions_protected(raw_segment, p));
        let token_hit = tokens.iter().any(|t| path_hits_protected(t, protected));
        if raw_hit || token_hit {
            return Some(HookDecision::deny(
                "HG-BRONZE-READONLY",
                format!(
                    "blocked inline interpreter '{cmd_name}' referencing a protected Bronze path"
                ),
                "Read the file with the Read tool, or pipe a read-only command into the interpreter (`cat <path> | python3 -c ...`), or put the code in a script outside the protected path.",
            ));
        }
    }
    let touches_protected = tokens.iter().any(|t| {
        let candidate = t
            .trim_start_matches('>')
            .trim_start_matches('<')
            .trim_matches(|c| c == '\'' || c == '"');
        !candidate.is_empty() && path_hits_protected(candidate, protected)
    });
    if !touches_protected {
        return None;
    }
    if cmd_name == "git" {
        return None;
    }
    let has_redirect_to_protected = tokens.windows(2).any(|w| {
        (w[0] == ">" || w[0] == ">>" || w[0] == ">|") && path_hits_protected(&w[1], protected)
    }) || tokens
        .iter()
        .any(|t| t.starts_with('>') && path_hits_protected(t.trim_start_matches('>'), protected));
    if has_redirect_to_protected {
        return Some(HookDecision::deny(
            "HG-BRONZE-READONLY",
            format!("blocked shell output redirection to protected Bronze path in '{cmd_name}'"),
            "External Bronze paths are strictly read-only; redirect outputs to .storage/ or /tmp/.",
        ));
    }
    let is_ro_cmd = match cmd_name {
        "ls" | "cat" | "head" | "tail" | "grep" | "rg" | "wc" | "stat" | "file" | "test" | "["
        | "cut" | "tr" | "paste" | "nl" | "od" | "column" | "comm" | "cmp" | "diff" | "jq"
        | "md5" | "md5sum" | "shasum" | "sha256sum" => true,
        "sed" => !tokens.iter().any(|t| t == "-i" || t.starts_with("-i")),
        "find" => !tokens
            .iter()
            .any(|t| t == "-delete" || t == "-exec" || t == "-execdir"),
        "sqlite3" => tokens
            .iter()
            .any(|t| t == "-readonly" || t.contains("mode=ro")),
        _ => false,
    };
    if is_ro_cmd {
        None
    } else {
        Some(HookDecision::deny(
            "HG-BRONZE-READONLY",
            format!("blocked potentially mutating command '{cmd_name}' on protected Bronze path"),
            "External Bronze sources are strictly READ-ONLY; operate only on isolated worktrees or .storage/.",
        ))
    }
}

#[cfg(test)]
#[path = "bronze_tests.rs"]
mod bronze_tests;
