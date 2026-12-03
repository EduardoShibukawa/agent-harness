//! Dynamic-execution guard for the Bronze read-only policy (SPEC-H43 r8).
//!
//! Static Bronze checks cannot see code that is decoded or computed at runtime
//! (`echo ... | base64 -d | sh`, `eval "$(base64 -d)"`, `bash -c "$(…)"`,
//! `source <(…)`). These constructs are denied outright: any command that
//! executes a string not statically present is treated as unsafe.

use crate::HookDecision;

const INTERPRETER_HINT: &str = "Read the file with the Read tool, or pipe a read-only command into the interpreter (`cat <path> | python3 -c ...`), or put the code in a script outside the protected path.";

fn deny(reason: impl Into<String>) -> HookDecision {
    HookDecision::deny("HG-BRONZE-READONLY", reason, INTERPRETER_HINT)
}

const PIPE_SINK_SHELLS: &[&str] = &[
    "sh", "bash", "dash", "zsh", "ksh", "ash", "mksh", "fish", "csh", "tcsh", "pwsh",
];

const STDIN_EXEC_INTERPRETERS: &[&str] = &[
    "python", "python3", "perl", "ruby", "node", "nodejs", "php", "lua",
];

/// Upstream stages that produce output hkit cannot statically verify as
/// Bronze-path-free (decoders, encoders, network fetchers). A pipe from one of
/// these into an interpreter executes code hkit never saw.
const OPAQUE_UPSTREAMS: &[&str] = &[
    "base64", "xxd", "openssl", "tr", "rev", "uudecode", "od", "curl", "wget", "fetch", "http",
    "https", "nc", "netcat", "socat",
];

const DATA_PROCESSING_FLAGS: &[&str] = &[
    "-c", "-e", "--eval", "-m", "--module", "-p", "-n", "-l", "-f", "--file",
];

fn is_shell_sink(name: &str) -> bool {
    PIPE_SINK_SHELLS.contains(&name)
}

fn is_stdin_exec_interpreter(name: &str) -> bool {
    STDIN_EXEC_INTERPRETERS.contains(&name)
}

fn has_data_processing_flag(tokens: &[String]) -> bool {
    tokens.iter().any(|t| {
        if DATA_PROCESSING_FLAGS.contains(&t.as_str()) {
            return true;
        }
        if t.starts_with('-') && !t.starts_with("--") && t.len() > 2 {
            let body = &t[1..];
            return body.chars().all(|c| c.is_ascii_alphabetic())
                && body
                    .chars()
                    .any(|c| matches!(c, 'c' | 'e' | 'm' | 'p' | 'n' | 'l' | 'f'));
        }
        false
    })
}

fn pipe_to_interpreter_deny(list: &str) -> Option<HookDecision> {
    let stages = crate::shell_policy::split_shell_segments(list);
    if stages.len() < 2 {
        return None;
    }
    for (i, stage) in stages.iter().enumerate() {
        if i == 0 {
            continue;
        }
        let stage = stage.trim_start_matches('&').trim();
        if stage.is_empty() {
            continue;
        }
        let tokens = crate::shell_policy::tokenize_shell(stage);
        let Some((_, name)) = crate::shell_policy::find_command_head(&tokens) else {
            continue;
        };
        if is_shell_sink(name) {
            return Some(deny(format!(
                "blocked pipe into shell interpreter '{name}' executing stdin as code"
            )));
        }
        if is_stdin_exec_interpreter(name) && !has_data_processing_flag(&tokens) {
            let mut opaque_upstream = false;
            for up in &stages[..i] {
                let up = up.trim_start_matches('&').trim();
                if up.is_empty() {
                    continue;
                }
                let up_tokens = crate::shell_policy::tokenize_shell(up);
                if let Some((_, up_name)) = crate::shell_policy::find_command_head(&up_tokens) {
                    if OPAQUE_UPSTREAMS.contains(&up_name) {
                        opaque_upstream = true;
                    }
                }
            }
            if opaque_upstream {
                return Some(deny(format!(
                    "blocked pipe into interpreter '{name}' reading opaque stdin as code"
                )));
            }
        }
    }
    None
}

/// Remove every single-quoted span (including its quotes) from `s`: the outer shell
/// never executes substitutions inside single quotes, so they cannot hide a
/// computed command. Double-quoted and unquoted text is kept.
fn strip_single_quotes(s: &str) -> String {
    let mut out = String::new();
    let mut chars = s.chars().peekable();
    while let Some(c) = chars.next() {
        if c == '\'' {
            // skip until the matching close quote
            for n in chars.by_ref() {
                if n == '\'' {
                    break;
                }
            }
            continue;
        }
        out.push(c);
    }
    out
}

fn extract_substitutions(cmd: &str) -> Vec<String> {
    let mut out = Vec::new();
    let bytes = cmd.as_bytes();
    let mut i = 0;
    let mut in_single = false;
    while i < bytes.len() {
        if bytes[i] == b'\'' {
            in_single = !in_single;
            i += 1;
            continue;
        }
        if in_single {
            i += 1;
            continue;
        }
        let marker = if bytes[i..].starts_with(b"$(") || bytes[i..].starts_with(b"<(") {
            Some(2usize)
        } else if bytes[i] == b'`' {
            Some(1usize)
        } else {
            None
        };
        if let Some(skip) = marker {
            let open = i + skip;
            let close_byte = if bytes[i] == b'`' { b'`' } else { b')' };
            let mut depth = 1usize;
            let mut j = open;
            while j < bytes.len() && depth > 0 {
                if close_byte == b')' {
                    if bytes[j] == b'(' {
                        depth += 1;
                    } else if bytes[j] == b')' {
                        depth -= 1;
                        if depth == 0 {
                            break;
                        }
                    }
                } else if bytes[j] == b'`' {
                    break;
                }
                j += 1;
            }
            if j < bytes.len() {
                out.push(cmd[open..j].to_string());
                i = j + 1;
                continue;
            } else {
                break;
            }
        }
        i += 1;
    }
    out
}

pub fn check_dynamic_exec(cmd: &str) -> Option<HookDecision> {
    check_dynamic_exec_depth(cmd, 0)
}

fn check_dynamic_exec_depth(cmd: &str, depth: usize) -> Option<HookDecision> {
    if depth >= 4 {
        return None;
    }
    // 1. pipe to interpreter
    for list in crate::shell_policy::split_shell_lists(cmd) {
        if let Some(d) = pipe_to_interpreter_deny(&list) {
            return Some(d);
        }
    }
    // 2. per-segment dynamic eval / source / . / interpreter -c
    //    Single-quoted spans are removed before looking for substitution markers,
    //    because the outer shell never executes substitutions inside single quotes.
    for list in crate::shell_policy::split_shell_lists(cmd) {
        for seg in crate::shell_policy::split_shell_segments(&list) {
            let tokens = crate::shell_policy::tokenize_shell(&seg);
            let Some((_, name)) = crate::shell_policy::find_command_head(&tokens) else {
                continue;
            };
            let seg_no_single = strip_single_quotes(&seg);
            let has_subst = seg_no_single.contains("$(")
                || seg_no_single.contains('`')
                || seg_no_single.contains("<(");
            if matches!(name, "eval" | "source" | ".") && has_subst {
                return Some(deny(format!(
                    "blocked dynamic execution via '{name}' of a computed command"
                )));
            }
            if crate::bronze::INLINE_INTERPRETERS.contains(&name) {
                // only flag when a -c/-e style flag is present in the segment
                let has_c_flag = tokens.iter().any(|t| {
                    t == "-c"
                        || t == "-e"
                        || t == "--eval"
                        || (t.starts_with('-')
                            && !t.starts_with("--")
                            && t.len() > 2
                            && t[1..].chars().all(|c| c.is_ascii_alphabetic())
                            && (t.contains('c') || t.contains('e')))
                });
                if has_c_flag && has_subst {
                    return Some(deny(format!(
                        "blocked dynamic code passed to '{name}' via -c/-e"
                    )));
                }
            }
        }
    }
    // 3. recurse into substitutions
    for inner in extract_substitutions(cmd) {
        if let Some(d) = check_dynamic_exec_depth(&inner, depth + 1) {
            return Some(d);
        }
    }
    None
}
