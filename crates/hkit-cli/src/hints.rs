//! Append-only PostToolUse hints: search outlines + edit co-change/route/hotspot notes.
//! Never emits matched source text — only paths, identifiers, and normalized routes.
#![forbid(unsafe_code)]
#![deny(clippy::unwrap_used, clippy::expect_used, clippy::panic)]

use crate::{codeintel, now_epoch_secs, renameable};
pub(crate) use hints_locations::match_locations;
use hkit_core::shell_policy as policy;
use hkit_core::{enclosing_span, hint_mode, render_post_hint, HintMode, RouteRole};
use serde::{Deserialize, Serialize};
use serde_json::Value;
use std::collections::{BTreeMap, BTreeSet};
use std::fs;
use std::path::Path;

#[path = "hints_locations.rs"]
mod hints_locations;

pub(crate) struct HintDelivery {
    pub id: String,
    pub text: String,
    pub kind: &'static str,
    pub paths: Vec<String>,
}

const MAX_SESSION_HINTS: u32 = 6;
const MAX_SEARCH_HINTS: u32 = 2;
const MAX_SESSION_BYTES: usize = 1536;
#[rustfmt::skip]
const FLAGS: &[&str] = &["--files", "-l", "-L", "--files-with-matches", "--files-without-match"];

#[derive(Default, Serialize, Deserialize)]
#[serde(default)]
struct SessionState {
    day: u64,
    count: u32,
    search_count: u32,
    bytes: usize,
    claims: BTreeSet<String>,
}
#[derive(Default, Serialize, Deserialize)]
#[serde(default)]
struct HintState {
    sessions: BTreeMap<String, SessionState>,
}

fn tool_name(p: &Value) -> Option<String> {
    let norm = hkit_core::normalize_hook_payload(p);
    (!norm.tool_name.is_empty()).then_some(norm.tool_name)
}

fn is_shell_search(p: &Value) -> bool {
    let (Some(name), Some(cmd)) = (tool_name(p), hkit_core::normalize_hook_payload(p).command)
    else {
        return false;
    };
    if name != "shell" || unsafe_shell_ops(&cmd) {
        return false;
    }
    let mut found = false;
    for seg in policy::split_shell_segments(policy::strip_inert_heredoc(&cmd)) {
        let t = policy::tokenize_shell(&seg);
        let (i, head) = policy::find_command_head(&t).unwrap_or((0, ""));
        if t.get(i + 1..)
            .unwrap_or_default()
            .iter()
            .any(|a| FLAGS.contains(&a.as_str()))
        {
            return false;
        }
        match (head, t.get(i + 1).map(String::as_str)) {
            ("grep" | "egrep" | "rg", _) | ("git", Some("grep")) => found = true,
            ("cd" | "head" | "tail" | "sort" | "uniq" | "wc", _) => {}
            _ => return false,
        }
    }
    found
}

fn unsafe_shell_ops(cmd: &str) -> bool {
    let (mut single, mut double, mut esc, mut start) = (false, false, false, true);
    let mut it = cmd.chars().peekable();
    while let Some(c) = it.next() {
        if esc {
            esc = false;
            start = false;
            continue;
        }
        if c == '\\' && !single {
            esc = true;
            start = false;
            continue;
        }
        if c == '\'' && !double {
            single = !single;
            start = false;
            continue;
        }
        if c == '"' && !single {
            double = !double;
            start = false;
            continue;
        }
        if single || double {
            continue;
        }
        if c.is_whitespace() {
            start = true;
            continue;
        }
        if c == '2' && start && it.peek() == Some(&'>') {
            let rest: String = it.clone().take(11).collect();
            let skip = if rest.starts_with(">/dev/null") {
                10
            } else if rest.starts_with(">&1") {
                3
            } else {
                0
            };
            let clean = match rest.chars().nth(skip) {
                None => true,
                Some(n) => n.is_whitespace() || matches!(n, '|' | ';'),
            };
            if skip > 0 && clean {
                for _ in 0..skip {
                    let _ = it.next();
                }
                start = false;
                continue;
            }
        }
        start = false;
        match c {
            '>' | '`' => return true,
            '&' if it.next_if_eq(&'&').is_none() => return true,
            '$' | '<' if it.peek() == Some(&'(') => return true,
            _ => {}
        }
    }
    false
}

fn session_key(p: &Value) -> String {
    let day = now_epoch_secs() / 86_400;
    if let Some(id) = hkit_core::normalize_hook_payload(p)
        .session_id
        .filter(|s| !s.trim().is_empty())
    {
        return id;
    }
    let ppid = std::env::var("PPID").unwrap_or_else(|_| std::process::id().to_string());
    format!("{ppid}-{day}")
}

/// Claim one hint slot: max 6 hints (<= 2 search, reserving >= 4 for edits) and 1536 bytes/session/day.
fn claim(repo: &Path, session: &str, key: &str, bytes: usize, is_search: bool) -> bool {
    let path = crate::state_store::session_dir(repo, session).join("hints.json");
    let day = now_epoch_secs() / 86_400;
    let key = key.to_string();
    let mut claim = |state: &mut HintState| {
        let slot = state.sessions.entry(session.to_string()).or_default();
        if slot.day != day {
            *slot = SessionState {
                day,
                ..SessionState::default()
            };
        }
        if slot.count >= MAX_SESSION_HINTS
            || (is_search && slot.search_count >= MAX_SEARCH_HINTS)
            || slot.bytes.saturating_add(bytes) > MAX_SESSION_BYTES
            || !slot.claims.insert(key.clone())
        {
            return false;
        }
        slot.count += 1;
        if is_search {
            slot.search_count += 1;
        }
        slot.bytes += bytes;
        true
    };
    crate::state_store::with_locked_json_or_default::<HintState, _>(&path, &mut claim)
        .unwrap_or(false)
}

fn literal_run(pattern: &str) -> Option<String> {
    let (mut best, mut cur) = (String::new(), String::new());
    for c in pattern.chars() {
        if c.is_ascii_alphanumeric() || matches!(c, '_' | '/' | '.' | '-') {
            cur.push(c);
        } else if cur.len() > best.len() {
            best = std::mem::take(&mut cur);
        } else {
            cur.clear();
        }
    }
    if cur.len() > best.len() {
        best = cur;
    }
    (best.len() >= 3).then_some(best)
}

fn find_line(src: &str, needle: &str) -> Option<u32> {
    src.lines()
        .position(|line| line.contains(needle))
        .map(|i| i as u32 + 1)
}

fn span_line(file: &str, span: &hkit_core::SymbolSpan, count: usize) -> String {
    format!(
        "{}:{}-{} {} ({} lines)",
        file, span.start_line, span.end_line, span.name, count
    )
}

fn search_lines(
    repo: &Path,
    payload: &Value,
    locations: &[(String, Option<u32>)],
    files: &[String],
) -> Vec<String> {
    let tool = tool_name(payload).unwrap_or_default();
    let shell = tool == "shell";
    if tool == "glob" && files.len() > 3 {
        return Vec::new();
    }
    if shell && files.len() > 25 {
        return Vec::new();
    }
    let norm = hkit_core::normalize_hook_payload(payload);
    let raw_target = norm
        .search_path
        .as_deref()
        .or(norm.target_path.as_deref())
        .unwrap_or("");
    if tool == "grep" && (raw_target.is_empty() || raw_target == ".") && files.len() > 25 {
        return Vec::new();
    }
    let needle = norm
        .search_pattern
        .as_deref()
        .and_then(literal_run)
        .filter(|_| !shell);
    let mut ranked: Vec<(String, usize, Option<u32>)> = Vec::new();
    for file in files.iter().take(5) {
        let Ok(src) = fs::read_to_string(repo.join(file)) else {
            continue;
        };
        let count = src.lines().count();
        if count <= 200 {
            continue;
        }
        let known = locations
            .iter()
            .find(|(p, _)| p == file)
            .and_then(|(_, l)| *l);
        let line = known.or_else(|| needle.as_ref().and_then(|n| find_line(&src, n)));
        ranked.push((file.clone(), count, line));
    }
    ranked.sort_by(|a, b| b.1.cmp(&a.1).then_with(|| a.0.cmp(&b.0)));
    let paths: Vec<String> = ranked.iter().map(|r| r.0.clone()).collect();
    let facts = codeintel::cached_facts_for_paths(repo, &paths);
    let mut out = Vec::new();
    for (file, count, line) in ranked {
        let Some(file_facts) = facts.get(&file) else {
            continue;
        };
        if tool == "glob" {
            for span in file_facts.spans.iter().take(3) {
                out.push(span_line(&file, span, count));
            }
        } else if let Some(span) = line.and_then(|l| enclosing_span(&file_facts.spans, l)) {
            out.push(span_line(&file, span, count));
        }
        if let Some(route) = file_facts
            .routes
            .iter()
            .find(|r| !codeintel::is_infra_route(&r.key))
        {
            let tag = if route.role == RouteRole::Declares {
                format!(
                    "declares {} {}",
                    route.method.as_deref().unwrap_or("?"),
                    route.key
                )
            } else {
                format!("uses {}", route.key)
            };
            out.push(format!("{file} ({tag})"));
        }
    }
    out
}

fn path_hotspot_match(touched: &str, module: &str) -> bool {
    let norm = |s: &str| s.replace('\\', "/");
    let (t, m) = (norm(touched), norm(module));
    if t == m || t.ends_with(&format!("/{m}")) || m.ends_with(&format!("/{t}")) {
        return true;
    }
    !t.is_empty() && t.rsplit('/').next().unwrap_or("") == m.rsplit('/').next().unwrap_or("")
}

fn hotspot_warning_text(hotspot: &Value) -> String {
    let get = |key| hotspot.get(key).and_then(Value::as_str).unwrap_or("");
    let short: String = get("reason").chars().take(80).collect();
    let mut text = format!("JIT hotspot [{}]: {}", get("decision"), get("module"));
    if !short.is_empty() {
        text.push_str(&format!(" — {short}"));
    }
    text.push_str("; prefer targeted edits and run tests.");
    crate::util::truncate_utf8(text, 200, "...")
}

fn curator_note(repo: &Path, session: &str, changed: &[String]) -> Option<String> {
    let raw = fs::read_to_string(repo.join(".storage/curator_hotspots.json")).ok()?;
    let value: Value = serde_json::from_str(&raw).ok()?;
    let hotspots = value.get("hotspots")?.as_array()?;
    for file in changed {
        let found = hotspots.iter().find(|h| {
            h.get("module")
                .and_then(Value::as_str)
                .is_some_and(|m| path_hotspot_match(file, m))
        });
        if let Some(hotspot) = found {
            let note = hotspot_warning_text(hotspot);
            let module = hotspot.get("module").and_then(Value::as_str).unwrap_or("?");
            if claim(
                repo,
                session,
                &format!("hotspot|{module}"),
                note.len(),
                false,
            ) {
                return Some(note);
            }
        }
    }
    None
}

pub(crate) fn is_noise_partner(path: &str) -> bool {
    let lower = path.to_ascii_lowercase();
    if lower.starts_with("docs/")
        || lower.starts_with("deploy/")
        || lower.starts_with(".github/")
        || lower.ends_with(".md")
        || lower.ends_with(".txt")
        || lower.ends_with(".rst")
        || lower.ends_with(".example")
    {
        return true;
    }
    let base = lower.rsplit('/').next().unwrap_or("");
    matches!(
        base,
        "makefile" | "dockerfile" | ".gitignore" | "cargo.lock" | "uv.lock" | "pnpm-lock.yaml"
    )
}

fn edit_lines(repo: &Path, session: &str, changed: &[String]) -> (Vec<String>, Vec<String>) {
    let changed_set: BTreeSet<&str> = changed.iter().map(String::as_str).collect();
    let is_test = |s: &str| s.contains("test") || s.contains("spec");
    let mut co: Vec<_> = codeintel::git_co_change_partners(repo, changed)
        .into_iter()
        .filter(|h| !changed_set.contains(h.partner.as_str()) && !is_noise_partner(&h.partner))
        .collect();
    co.sort_by(|a, b| {
        is_test(&a.partner)
            .cmp(&is_test(&b.partner))
            .then_with(|| b.count.cmp(&a.count))
    });
    let mut partner_paths: Vec<String> = Vec::new();
    let mut out: Vec<String> = Vec::new();
    for h in co.into_iter().take(3) {
        if !partner_paths.contains(&h.partner) && partner_paths.len() < 5 {
            partner_paths.push(h.partner.clone());
        }
        out.push(format!("{} (cochange x{})", h.partner, h.count));
    }
    for line in codeintel::route_partners(repo, changed) {
        if let Some(p) = line.split(" (").next() {
            let p_str = p.to_string();
            if !partner_paths.contains(&p_str) && partner_paths.len() < 5 {
                partner_paths.push(p_str);
            }
        }
        out.push(line);
    }
    if let Some(note) = curator_note(repo, session, changed) {
        out.push(note);
    }
    (out, partner_paths)
}

/// Build one bounded PostToolUse hint, or `None` when policy/throttle suppresses it.
pub(crate) fn build_post_hint(
    repo: &Path,
    payload: Option<&Value>,
    changed: &[String],
) -> Option<HintDelivery> {
    let payload = payload?;
    let mode = hint_mode(std::env::var("HKIT_HINTS").ok().as_deref());
    let tool = tool_name(payload)?;
    let session = session_key(payload);
    let search = matches!(
        tool.as_str(),
        "grep" | "glob" | "grep_search" | "find_by_name"
    ) || is_shell_search(payload);
    let edit = crate::hook_state::is_mutating_tool(tool.as_str());
    if mode == HintMode::Off
        || (!search && !edit)
        || (search && mode == HintMode::Edit)
        || (edit && mode == HintMode::Search)
    {
        return None;
    }
    let (lines, paths) = if search {
        let locations = match_locations(repo, payload);
        let files: Vec<String> = locations.iter().map(|(p, _)| p.clone()).collect();
        if files.is_empty() {
            return None;
        }
        (
            search_lines(repo, payload, &locations, &files),
            files.into_iter().take(5).collect(),
        )
    } else {
        let touched = crate::hook_state::extract_touched_path(Some(payload)).map(|p| [p]);
        let source = touched.as_ref().map(|a| a.as_slice()).unwrap_or(changed);
        let mut files: Vec<String> = source
            .iter()
            .filter(|p| renameable(Path::new(p)))
            .map(|p| crate::rel(repo, Path::new(p)))
            .collect();
        files.sort();
        files.dedup();
        let (lines, partners) = edit_lines(repo, &session, &files);
        let hint_paths = if partners.is_empty() {
            files.into_iter().take(5).collect()
        } else {
            partners
        };
        (lines, hint_paths)
    };
    let text = render_post_hint(&lines, 1536)?;
    let id = blake3::hash(text.as_bytes()).to_hex()[..12].to_string();
    if !claim(repo, &session, &id, text.len(), search) {
        return None;
    }
    let kind = if search { "search" } else { "edit" };
    Some(HintDelivery {
        id,
        text,
        kind,
        paths,
    })
}
