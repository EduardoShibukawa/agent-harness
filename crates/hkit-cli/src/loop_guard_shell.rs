//! Shell command parser for `loop_guard_state`: extracts read signatures
//! (`cat`, `bat`, `nl`, `head`, `tail`, `sed -n`) and shell file mutations
//! (`sed -i`, `perl -i`, `tee`, stdout redirects) while handling heredocs,
//! stderr redirections, pipes, and subshells.
#![forbid(unsafe_code)]
#![deny(clippy::unwrap_used, clippy::expect_used, clippy::panic)]

use hkit_core::hooks::{find_command_head, split_shell_lists, tokenize_shell};
use hkit_core::loop_guard::ReadSignature;
use serde_json::Value;
use std::collections::BTreeSet;
use std::path::{Component, Path, PathBuf};

fn clean_lexical(path: &Path) -> PathBuf {
    let mut out = PathBuf::new();
    for comp in path.components() {
        match comp {
            Component::CurDir => {}
            Component::ParentDir => {
                if !out.pop() {
                    out.push(comp);
                }
            }
            _ => out.push(comp),
        }
    }
    out
}

fn normalize_shell_path(repo: &Path, cwd: &Path, raw: &str) -> Option<String> {
    let trimmed = raw.trim().trim_matches(|c| c == '\'' || c == '"');
    if trimmed.is_empty()
        || trimmed == "-"
        || trimmed.starts_with('-')
        || trimmed.starts_with("/dev/")
        || trimmed.starts_with("<<")
        || trimmed.contains('*')
        || trimmed.contains('?')
        || trimmed.contains('$')
    {
        return None;
    }
    let candidate = Path::new(trimmed);
    let joined = if candidate.is_absolute() {
        clean_lexical(candidate)
    } else {
        clean_lexical(&cwd.join(trimmed.trim_start_matches("./")))
    };
    let clean_repo = clean_lexical(repo);
    let relative = joined.strip_prefix(&clean_repo).ok()?;
    let rel_str = relative.to_string_lossy().to_string();
    Some(if rel_str.is_empty() {
        ".".to_string()
    } else {
        rel_str
    })
}

/// Strip heredoc markers and their subsequent body lines so `split_shell_lists`
/// never parses heredoc body text (`cat <<EOF\ncat x\nEOF`) as commands.
pub(crate) fn strip_heredoc_bodies(cmd: &str) -> String {
    let mut out = Vec::new();
    let mut active_delim: Option<(String, bool)> = None;
    for line in cmd.lines() {
        if let Some((ref delim, strip_tabs)) = active_delim {
            let candidate = if strip_tabs {
                line.trim_start_matches('\t').trim_end()
            } else {
                line.trim_end()
            };
            if candidate == delim {
                active_delim = None;
            }
            continue;
        }
        if let Some(pos) = find_unquoted_heredoc(line) {
            let after = &line[pos + 2..];
            let (strip_tabs, rest) = if let Some(r) = after.strip_prefix('-') {
                (true, r)
            } else {
                (false, after)
            };
            let tok = rest
                .split_whitespace()
                .next()
                .unwrap_or("")
                .trim_matches(|c| c == '\'' || c == '"');
            if !tok.is_empty() {
                active_delim = Some((tok.to_string(), strip_tabs));
            }
            out.push(line[..pos].trim_end().to_string());
        } else {
            out.push(line.to_string());
        }
    }
    out.join("\n")
}

fn find_unquoted_heredoc(line: &str) -> Option<usize> {
    let bytes = line.as_bytes();
    let (mut in_s, mut in_d, mut esc) = (false, false, false);
    for (i, &b) in bytes.iter().enumerate() {
        if esc {
            esc = false;
            continue;
        }
        if b == b'\\' && !in_s {
            esc = true;
            continue;
        }
        if b == b'\'' && !in_d {
            in_s = !in_s;
            continue;
        }
        if b == b'"' && !in_s {
            in_d = !in_d;
            continue;
        }
        if !in_s
            && !in_d
            && b == b'<'
            && bytes.get(i + 1) == Some(&b'<')
            && bytes.get(i + 2) != Some(&b'<')
        {
            return Some(i);
        }
    }
    None
}

fn split_pipeline_stages(pipeline: &str) -> Vec<String> {
    let mut stages = Vec::new();
    let mut cur = String::new();
    let (mut in_s, mut in_d, mut esc) = (false, false, false);
    for ch in pipeline.chars() {
        if esc {
            cur.push(ch);
            esc = false;
            continue;
        }
        if ch == '\\' && !in_s {
            cur.push(ch);
            esc = true;
            continue;
        }
        if ch == '\'' && !in_d {
            in_s = !in_s;
            cur.push(ch);
            continue;
        }
        if ch == '"' && !in_s {
            in_d = !in_d;
            cur.push(ch);
            continue;
        }
        if !in_s && !in_d && ch == '|' {
            let trimmed = cur.trim();
            if !trimmed.is_empty() {
                stages.push(trimmed.to_string());
            }
            cur.clear();
            continue;
        }
        cur.push(ch);
    }
    let trimmed = cur.trim();
    if !trimmed.is_empty() {
        stages.push(trimmed.to_string());
    }
    stages
}

fn is_benign_redirect_token(tok: &str) -> bool {
    tok.starts_with("2>")
        || tok == ">&2"
        || tok == "1>&2"
        || tok == ">/dev/null"
        || tok == "1>/dev/null"
        || tok.starts_with('<')
}

/// Strip redirection tokens and collect real stdout write targets (`>`, `>>`,
/// `>|`, `1>`, `1>>`, NOT stderr `2>...` and NOT `/dev/null` / `>&2`).
fn split_redirects(tokens: &[String]) -> (Vec<String>, Vec<String>) {
    let mut clean = Vec::new();
    let mut stdout_targets = Vec::new();
    let mut idx = 0;
    while idx < tokens.len() {
        let tok = tokens[idx].as_str();
        if tok == "2>" || tok == "2>>" {
            idx += 2;
            continue;
        }
        if is_benign_redirect_token(tok) {
            idx += 1;
            continue;
        }
        if let Some(op_target) = tok
            .strip_prefix("1>>")
            .or_else(|| tok.strip_prefix("1>"))
            .or_else(|| tok.strip_prefix(">>"))
            .or_else(|| tok.strip_prefix(">|"))
            .or_else(|| tok.strip_prefix('>'))
        {
            if op_target.is_empty() {
                if let Some(next) = tokens.get(idx + 1) {
                    if !next.starts_with('&') && next != "/dev/null" {
                        stdout_targets.push(next.clone());
                    }
                    idx += 2;
                    continue;
                }
            } else if !op_target.starts_with('&') && op_target != "/dev/null" {
                stdout_targets.push(op_target.to_string());
            }
            idx += 1;
            continue;
        }
        clean.push(tokens[idx].clone());
        idx += 1;
    }
    (clean, stdout_targets)
}

fn parse_sed_script(script: &str) -> (Option<u64>, Option<u64>, Option<String>) {
    let clean = script.trim().trim_end_matches(';').trim();
    if let Some(body) = clean.strip_suffix('p') {
        if let Some((a, b)) = body.split_once(',') {
            if let (Ok(start), Ok(end)) = (a.trim().parse::<u64>(), b.trim().parse::<u64>()) {
                if end >= start {
                    return (Some(start), Some(end - start + 1), None);
                }
            }
        } else if let Ok(line) = body.trim().parse::<u64>() {
            return (Some(line), Some(1), None);
        }
    }
    if clean.is_empty() {
        (None, None, None)
    } else {
        (None, None, Some(clean.to_string()))
    }
}

struct ParsedViewArgs {
    offset: Option<u64>,
    limit: Option<u64>,
    pattern: Option<String>,
    files: Vec<String>,
}

fn parse_head_tail_args(cmd: &str, tokens: &[String]) -> ParsedViewArgs {
    let mut line_count: Option<u64> = None;
    let mut from_start: Option<u64> = None;
    let mut files = Vec::new();
    let mut idx = 0;
    while idx < tokens.len() {
        let tok = tokens[idx].as_str();
        if tok == "--" {
            files.extend(tokens[idx + 1..].iter().cloned());
            break;
        }
        let val_opt = if matches!(tok, "-n" | "-c") {
            let v = tokens.get(idx + 1).map(String::as_str);
            idx += 2;
            v
        } else if let Some(rest) = tok.strip_prefix("-n") {
            idx += 1;
            Some(rest)
        } else if let Some(rest) = tok.strip_prefix('-') {
            idx += 1;
            if !rest.is_empty() && rest.chars().all(|c| c.is_ascii_digit()) {
                Some(rest)
            } else {
                None
            }
        } else {
            files.push(tok.to_string());
            idx += 1;
            None
        };
        if tok.starts_with("-c") {
            continue;
        }
        if let Some(val) = val_opt {
            if let Some(plus) = val.strip_prefix('+') {
                if let Ok(n) = plus.parse::<u64>() {
                    from_start = Some(n);
                }
            } else if let Ok(n) = val.parse::<u64>() {
                line_count = Some(n);
            }
        }
    }
    if cmd == "tail" {
        if let Some(start) = from_start {
            return ParsedViewArgs {
                offset: Some(start),
                limit: None,
                pattern: Some("tail+".to_string()),
                files,
            };
        }
        return ParsedViewArgs {
            offset: None,
            limit: line_count.or(Some(10)),
            pattern: Some("tail".to_string()),
            files,
        };
    }
    ParsedViewArgs {
        offset: Some(1),
        limit: line_count.or(Some(10)),
        pattern: None,
        files,
    }
}

fn parse_sed_args(tokens: &[String]) -> Option<(ParsedViewArgs, bool)> {
    let in_place = tokens
        .iter()
        .any(|t| t == "--in-place" || t == "-i" || t.starts_with("-i"));
    let quiet = tokens.iter().any(|t| {
        t == "-n"
            || t == "--quiet"
            || t == "--silent"
            || (t.starts_with('-') && !t.starts_with("--") && t.contains('n'))
    });
    let mut script: Option<String> = None;
    let mut files = Vec::new();
    let mut idx = 0;
    while idx < tokens.len() {
        let tok = tokens[idx].as_str();
        if tok == "--" {
            files.extend(tokens[idx + 1..].iter().cloned());
            break;
        }
        if matches!(tok, "-e" | "-f") {
            if tok == "-e" {
                if let Some(val) = tokens.get(idx + 1) {
                    script = Some(val.clone());
                }
            }
            idx += 2;
            continue;
        }
        if tok.starts_with('-') {
            idx += 1;
            continue;
        }
        if script.is_none() {
            script = Some(tok.to_string());
        } else {
            files.push(tok.to_string());
        }
        idx += 1;
    }
    if in_place {
        return Some((
            ParsedViewArgs {
                offset: None,
                limit: None,
                pattern: None,
                files,
            },
            true,
        ));
    }
    if !quiet {
        return None;
    }
    let (offset, limit, pattern) = script
        .as_deref()
        .map(parse_sed_script)
        .unwrap_or((None, None, None));
    Some((
        ParsedViewArgs {
            offset,
            limit,
            pattern,
            files,
        },
        false,
    ))
}

fn parse_dumper_files(cmd: &str, tokens: &[String]) -> Vec<String> {
    let mut files = Vec::new();
    let mut idx = 0;
    while idx < tokens.len() {
        let tok = tokens[idx].as_str();
        if tok == "--" {
            files.extend(tokens[idx + 1..].iter().cloned());
            break;
        }
        let takes_arg = match cmd {
            "bat" => matches!(
                tok,
                "-l" | "--language" | "-r" | "--line-range" | "--theme" | "--style" | "--tabs"
            ),
            "nl" => matches!(tok, "-b" | "-n" | "-s" | "-w" | "-v" | "-i" | "-l" | "-d"),
            _ => false,
        };
        if takes_arg {
            idx += 2;
            continue;
        }
        if tok.starts_with('-') {
            idx += 1;
            continue;
        }
        files.push(tok.to_string());
        idx += 1;
    }
    files
}

fn parse_perl_in_place_files(tokens: &[String]) -> Vec<String> {
    if !tokens
        .iter()
        .any(|t| t == "-i" || t.starts_with("-i") || t == "-pi" || t.contains("pi"))
    {
        return Vec::new();
    }
    let mut script_seen = false;
    let mut files = Vec::new();
    let mut idx = 0;
    while idx < tokens.len() {
        let tok = tokens[idx].as_str();
        if matches!(tok, "-e" | "-E" | "-I" | "-M") {
            if matches!(tok, "-e" | "-E") {
                script_seen = true;
            }
            idx += 2;
            continue;
        }
        if tok.starts_with('-') {
            idx += 1;
            continue;
        }
        if !script_seen {
            script_seen = true;
        } else {
            files.push(tok.to_string());
        }
        idx += 1;
    }
    files
}

fn initial_cwd(repo: &Path, args: &Value) -> PathBuf {
    ["workdir", "cwd", "Cwd"]
        .iter()
        .find_map(|k| args.get(*k).and_then(Value::as_str))
        .map(PathBuf::from)
        .unwrap_or_else(|| repo.to_path_buf())
}

#[derive(Default)]
pub(crate) struct ShellAnalysis {
    pub(crate) reads: Vec<ReadSignature>,
    pub(crate) mutations: Vec<String>,
}

fn push_view_reads(
    repo: &Path,
    cwd: &Path,
    mut_set: &BTreeSet<String>,
    parsed: ParsedViewArgs,
    out: &mut Vec<ReadSignature>,
) {
    for f in parsed.files {
        let Some(norm) = normalize_shell_path(repo, cwd, &f) else {
            continue;
        };
        if mut_set.contains(&norm) {
            continue;
        }
        out.push(ReadSignature::new(
            "read",
            norm,
            parsed.offset,
            parsed.limit,
            parsed.pattern.clone(),
        ));
    }
}

fn pipe_downstream_modifiers(
    downstream: Option<&(String, Vec<String>)>,
) -> Option<(Option<u64>, Option<u64>, Option<String>)> {
    let (ds_head, ds_rest) = downstream?;
    Some(match ds_head.as_str() {
        "head" | "tail" => {
            let parsed = parse_head_tail_args(ds_head, ds_rest);
            if parsed.files.is_empty() {
                (parsed.offset, parsed.limit, parsed.pattern)
            } else {
                (None, None, Some("pipe".to_string()))
            }
        }
        "sed" => match parse_sed_args(ds_rest) {
            Some((parsed, false)) if parsed.files.is_empty() => {
                (parsed.offset, parsed.limit, parsed.pattern)
            }
            _ => (None, None, Some("pipe".to_string())),
        },
        _ => (None, None, Some("pipe".to_string())),
    })
}

fn collect_stage_mutations(
    repo: &Path,
    cwd: &Path,
    head: &str,
    rest: &[String],
    mut_set: &mut BTreeSet<String>,
) {
    let mut record = |raw: &str| {
        if let Some(norm) = normalize_shell_path(repo, cwd, raw) {
            mut_set.insert(norm);
        }
    };
    match head {
        "tee" => {
            for tok in rest.iter().filter(|t| !t.starts_with('-')) {
                record(tok);
            }
        }
        "perl" => {
            for f in parse_perl_in_place_files(rest) {
                record(&f);
            }
        }
        "sed" => {
            if let Some((parsed, true)) = parse_sed_args(rest) {
                for f in parsed.files {
                    record(&f);
                }
            }
        }
        _ => {}
    }
}

fn collect_stage_reads(
    repo: &Path,
    cwd: &Path,
    mut_set: &BTreeSet<String>,
    stage_specs: &[(String, Vec<String>)],
    out: &mut Vec<ReadSignature>,
) {
    let Some((first_head, first_rest)) = stage_specs.first() else {
        return;
    };
    let pipe_mods = pipe_downstream_modifiers(stage_specs.get(1));
    match first_head.as_str() {
        "cat" | "bat" | "nl" => {
            let (offset, limit, pattern) = pipe_mods.unwrap_or((None, None, None));
            let files = parse_dumper_files(first_head, first_rest);
            push_view_reads(
                repo,
                cwd,
                mut_set,
                ParsedViewArgs {
                    offset,
                    limit,
                    pattern,
                    files,
                },
                out,
            );
        }
        "head" | "tail" => {
            push_view_reads(
                repo,
                cwd,
                mut_set,
                parse_head_tail_args(first_head, first_rest),
                out,
            );
        }
        "sed" => {
            if let Some((parsed, false)) = parse_sed_args(first_rest) {
                push_view_reads(repo, cwd, mut_set, parsed, out);
            }
        }
        _ => {}
    }
}

pub(crate) fn analyze_shell_command(repo: &Path, args: &Value) -> ShellAnalysis {
    let Some(raw_cmd) = ["command", "CommandLine", "cmd"]
        .iter()
        .find_map(|k| args.get(*k).and_then(Value::as_str))
        .filter(|s| !s.trim().is_empty())
    else {
        return ShellAnalysis::default();
    };
    let clean_cmd = strip_heredoc_bodies(raw_cmd);
    let mut cwd = initial_cwd(repo, args);
    let mut out = ShellAnalysis::default();
    let mut mut_set = BTreeSet::new();

    for list_item in split_shell_lists(&clean_cmd) {
        let is_subshell = list_item.trim_start().starts_with('(');
        let saved_cwd = cwd.clone();
        let mut stage_specs: Vec<(String, Vec<String>)> = Vec::new();
        for stage in split_pipeline_stages(&list_item) {
            let (tokens, redirects) = split_redirects(&tokenize_shell(&stage));
            for target in redirects {
                if let Some(norm) = normalize_shell_path(repo, &cwd, &target) {
                    mut_set.insert(norm);
                }
            }
            let Some((head_idx, head)) = find_command_head(&tokens) else {
                continue;
            };
            let rest = tokens[head_idx + 1..].to_vec();
            if head == "cd" {
                if let Some(dir) = rest
                    .first()
                    .filter(|d| !d.starts_with('-') && !d.starts_with('~'))
                {
                    let p = Path::new(dir);
                    cwd = if p.is_absolute() {
                        p.to_path_buf()
                    } else {
                        cwd.join(p)
                    };
                }
                continue;
            }
            collect_stage_mutations(repo, &cwd, head, &rest, &mut mut_set);
            stage_specs.push((head.to_string(), rest));
        }
        collect_stage_reads(repo, &cwd, &mut_set, &stage_specs, &mut out.reads);
        if is_subshell {
            cwd = saved_cwd;
        }
    }
    out.mutations = mut_set.into_iter().collect();
    out
}
