//! Append-only PostToolUse hints: search outlines + edit co-change/route/hotspot notes.
//! Never emits matched source text — only paths, identifiers, and normalized routes.
#![forbid(unsafe_code)]
#![deny(clippy::unwrap_used, clippy::expect_used, clippy::panic)]

use crate::{codeintel, now_epoch_secs, renameable};
pub(crate) use hints_locations::match_locations;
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

impl HintDelivery {
    /// Metadata logged in the post event; `shadow` marks a hint that was suppressed.
    pub(crate) fn log_value(&self, shadow: bool) -> Value {
        let mut value = serde_json::json!({"id": self.id, "kind": self.kind, "paths": self.paths});
        if shadow {
            value["shadow"] = Value::Bool(true);
        }
        value
    }
}

const MAX_SESSION_HINTS: u32 = 6;
const MAX_SEARCH_HINTS: u32 = 2;
pub(crate) const MAX_SESSION_BYTES: usize = 1536;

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
/// `dry_run` evaluates the claim against the stored state without writing it.
fn claim(
    repo: &Path,
    session: &str,
    key: &str,
    bytes: usize,
    is_search: bool,
    dry_run: bool,
) -> bool {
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
    if dry_run {
        let mut state: HintState = fs::read_to_string(&path)
            .ok()
            .and_then(|raw| serde_json::from_str(&raw).ok())
            .unwrap_or_default();
        return claim(&mut state);
    }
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

fn span_line(file: &str, span: &hkit_core::SymbolSpan) -> String {
    format!(
        "{}:{}-{} {}",
        file, span.start_line, span.end_line, span.name
    )
}

fn search_lines(
    repo: &Path,
    payload: &Value,
    locations: &[(String, Option<u32>)],
    files: &[String],
) -> Vec<String> {
    let tool = tool_name(payload).unwrap_or_default();
    if tool == "glob" && files.len() > 3 {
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
    let needle = norm.search_pattern.as_deref().and_then(literal_run);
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
    for (file, _, line) in ranked {
        let Some(file_facts) = facts.get(&file) else {
            continue;
        };
        if tool == "glob" {
            for span in file_facts.spans.iter().take(3) {
                out.push(span_line(&file, span));
            }
        } else if let Some(span) = line.and_then(|l| enclosing_span(&file_facts.spans, l)) {
            out.push(span_line(&file, span));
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

fn curator_note(repo: &Path, session: &str, changed: &[String], dry_run: bool) -> Option<String> {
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
                dry_run,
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

fn edit_lines(
    repo: &Path,
    session: &str,
    changed: &[String],
    dry_run: bool,
) -> (Vec<String>, Vec<String>) {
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
    if let Some(note) = curator_note(repo, session, changed, dry_run) {
        out.push(note);
    }
    (out, partner_paths)
}

/// Build one bounded PostToolUse hint, or `None` when policy/throttle suppresses it.
pub(crate) fn build_post_hint(
    repo: &Path,
    payload: Option<&Value>,
    changed: &[String],
    dry_run: bool,
) -> Option<HintDelivery> {
    let payload = payload?;
    let mode = hint_mode(std::env::var("HKIT_HINTS").ok().as_deref());
    let tool = tool_name(payload)?;
    let session = session_key(payload);
    let search = matches!(
        tool.as_str(),
        "grep" | "glob" | "grep_search" | "find_by_name"
    );
    let read = tool.as_str() == "read";
    let edit = crate::hook_state::is_mutating_tool(tool.as_str());
    let search_like = search || read;
    if mode == HintMode::Off
        || (!search_like && !edit)
        || (search_like && mode == HintMode::Edit)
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
    } else if read {
        // Read-window cut note: when a windowed Read cuts through a symbol,
        // name the cut items and where they end.
        let raw_path = crate::hook_state::extract_touched_path(Some(payload))?;
        let file = crate::rel(
            repo,
            std::path::Path::new(raw_path.trim_start_matches("./")),
        );
        let norm = hkit_core::normalize_hook_payload(payload);
        let start = norm.offset.unwrap_or(1).max(1) as u32;
        let limit = norm.limit;
        // A full-file read (no offset>1 and no limit) cuts nothing.
        if norm.offset.unwrap_or(1) <= 1 && limit.is_none() {
            return None;
        }
        let end = match limit {
            Some(l) => start.saturating_add(l as u32).saturating_sub(1),
            None => u32::MAX,
        };
        let facts = crate::codeintel::cached_facts_for_paths(repo, std::slice::from_ref(&file));
        let ff = facts.get(&file)?;
        let mut cut: Vec<String> = Vec::new();
        for span in &ff.spans {
            let overlaps = span.start_line <= end && span.end_line >= start;
            let cuts_top = span.start_line < start;
            let cuts_bottom = span.end_line > end;
            if overlaps && (cuts_top || cuts_bottom) {
                cut.push(format!(
                    "{} {}-{}",
                    span.name, span.start_line, span.end_line
                ));
            }
        }
        cut.sort();
        cut.dedup();
        if cut.is_empty() {
            return None;
        }
        (cut, vec![file])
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
        let (lines, partners) = edit_lines(repo, &session, &files, dry_run);
        let hint_paths = if partners.is_empty() {
            files.into_iter().take(5).collect()
        } else {
            partners
        };
        (lines, hint_paths)
    };
    let text = render_post_hint(&lines, 1536)?;
    let id = blake3::hash(text.as_bytes()).to_hex()[..12].to_string();
    if !claim(repo, &session, &id, text.len(), search_like, dry_run) {
        return None;
    }
    let kind = if search_like { "search" } else { "edit" };
    Some(HintDelivery {
        id,
        text,
        kind,
        paths,
    })
}

/// Deliver an edit-failure hint from `resolved_sig`; called from `hook_state.rs` before `merge_post_hints`.
pub(crate) fn edit_failure_hint_delivery(
    payload: Option<&Value>,
    resolved_sig: Option<&str>,
    mode: hkit_core::features::Mode,
    decision: &hkit_core::HookDecision,
    hint: &mut Option<HintDelivery>,
    shadows: &mut Vec<(hkit_core::HookDecision, Option<String>)>,
) {
    // Skip when circuit breaker already tripped on this call
    if decision.decision == hkit_core::Decision::Deny {
        return;
    }
    if shadows
        .iter()
        .any(|(d, _)| d.rule_id == "HG-CIRCUIT-BREAKER-3X")
    {
        return;
    }
    let Some(sig) = resolved_sig else {
        return;
    };
    let tool_name_opt = crate::hook_state::extract_tool_name(payload);
    let tool_name = tool_name_opt.as_deref().unwrap_or("");
    let touched_path = crate::hook_state::extract_touched_path(payload);
    let Some((rule, text)) = hkit_core::loop_guard::edit_failure_hint(tool_name, sig) else {
        return;
    };
    let paths: Vec<String> = touched_path.into_iter().collect();
    match mode {
        hkit_core::features::Mode::Deny => match hint.as_mut() {
            Some(h) => {
                h.text = format!("{}\n{}", h.text, text);
                h.id = rule.to_string();
                h.kind = "edit_failure";
            }
            None => {
                *hint = Some(HintDelivery {
                    id: rule.to_string(),
                    text: text.to_string(),
                    kind: "edit_failure",
                    paths,
                });
            }
        },
        hkit_core::features::Mode::Shadow => {
            shadows.push((hkit_core::HookDecision::allow(rule, text), None));
        }
        hkit_core::features::Mode::Off => {}
    }
}
