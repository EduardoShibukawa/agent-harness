//! Context-budget advisory helpers moved from `loop_guard_state.rs`.

use crate::hints::HintDelivery;
use hkit_core::context_budget::{advise, latest_context_usage, rule_id_for_level, ContextUsage};
use hkit_core::NormalizedHookPayload;
use std::fs::{self, File};
use std::io::{Read, Seek, SeekFrom};
use std::path::Path;

/// Which persisted level a context advisory consumes: the agent's warning or
/// the line shown to the owner at Stop.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum ContextSlot {
    Agent,
    Owner,
}

/// Validate agent name: 1..=32 chars, first ASCII alnum, rest [A-Za-z0-9._-].
fn validate_agent(agent: &str) -> bool {
    let len = agent.chars().count();
    if !(1..=32).contains(&len) {
        return false;
    }
    let first = agent.chars().next();
    if first.is_none_or(|c| !c.is_ascii_alphanumeric()) {
        return false;
    }
    agent
        .chars()
        .all(|c| c.is_ascii_alphanumeric() || matches!(c, '.' | '_' | '-'))
}

/// Validate a model name: 1..=128 chars, != "unknown", first char ASCII alphanumeric,
/// all chars in [A-Za-z0-9._:/@-].
fn validate_model(model: &str) -> bool {
    if model == "unknown" {
        return false;
    }
    let len = model.chars().count();
    if !(1..=128).contains(&len) {
        return false;
    }
    let first = model.chars().next();
    if first.is_none_or(|c| !c.is_ascii_alphanumeric()) {
        return false;
    }
    model
        .chars()
        .all(|c| c.is_ascii_alphanumeric() || matches!(c, '.' | '_' | ':' | '/' | '@' | '-'))
}

/// Core advisory logic; returns `(level, text)` or `None`.
pub(crate) fn context_advisory(
    repo: &Path,
    session: &str,
    norm: &NormalizedHookPayload,
    slot: ContextSlot,
    host_agent: Option<&str>,
) -> Option<(u8, String)> {
    let budget = crate::config::load_harness_config(repo)
        .ok()
        .flatten()?
        .context_budget?;
    let (used, model, window) = norm
        .transcript_path
        .as_deref()
        .and_then(|raw| transcript_usage(Path::new(raw)))
        .map(|usage| (usage.tokens, usage.model, None))
        .or_else(|| {
            norm.context_tokens
                .map(|tokens| (tokens, norm.context_model.clone(), norm.context_window))
        })?;

    // Determine the agent to continue with.
    let mut agent: Option<String> = None;
    let in_orca = std::env::var("ORCA_WORKSPACE_ID").is_ok()
        || std::env::var("ORCA_TERMINAL_HANDLE").is_ok()
        || std::env::var("ORCA_AGENT_SESSION_ID").is_ok();

    if let Ok(orca_agent) = std::env::var("ORCA_AGENT") {
        let trimmed = orca_agent.trim();
        if validate_agent(trimmed) {
            agent = Some(trimmed.to_string());
        }
    } else if in_orca {
        if let Some(ha) = host_agent {
            if validate_agent(ha) {
                agent = Some(ha.to_string());
            }
        }
    }

    // Validate model and prepare continue_with.
    let continue_with = agent.as_ref().and_then(|a| {
        model
            .as_ref()
            .filter(|m| validate_model(m))
            .map(|m| (a.as_str(), m.as_str()))
    });

    super::with_session_store(repo, session, false, |store| {
        let state = store.session_mut(session);
        match slot {
            ContextSlot::Agent => {
                let (level, text) = advise(
                    &budget,
                    used,
                    model.as_deref(),
                    window,
                    state.context_warned,
                    continue_with,
                )?;
                state.context_warned = level;
                Some((level, text))
            }
            ContextSlot::Owner => {
                let (level, text) = advise(
                    &budget,
                    used,
                    model.as_deref(),
                    window,
                    state.context_shown,
                    continue_with,
                )?;
                state.context_shown = level;
                Some((level, text))
            }
        }
    })
}

/// Advisory for a newly crossed context threshold, counted from the normalized
/// payload's transcript or its direct token count, and delivered to `slot`.
/// When `host_agent` is provided and we're inside Orca, the advisory names the
/// same agent and model to continue with.
pub(crate) fn context_line(
    repo: &Path,
    session: &str,
    norm: &NormalizedHookPayload,
    slot: ContextSlot,
    host_agent: Option<&str>,
) -> Option<String> {
    context_advisory(repo, session, norm, slot, host_agent).map(|(_, text)| text)
}

/// Merges post-hook hints; context advisory appended last.
pub(crate) fn merge_post_hints(
    hint: &mut Option<HintDelivery>,
    extras: impl IntoIterator<Item = String>,
    context: Option<(u8, String)>,
) {
    for extra in extras {
        match hint.as_mut() {
            Some(h) => h.text = format!("{}\n{}", h.text, extra),
            None => {
                *hint = Some(HintDelivery {
                    id: "loop_guard".to_string(),
                    text: extra,
                    kind: "loop_guard",
                    paths: Vec::new(),
                });
            }
        }
    }
    if let Some((level, text)) = context {
        let id = rule_id_for_level(level).to_string();
        match hint.as_mut() {
            Some(h) => {
                h.text = format!("{}\n{}", h.text, text);
                h.id = id;
                h.kind = "context_budget";
                h.paths.clear();
            }
            None => {
                *hint = Some(HintDelivery {
                    id,
                    text,
                    kind: "context_budget",
                    paths: Vec::new(),
                });
            }
        }
    }
}

/// The host transcript is only opened read-only after `metadata` rules out a
/// FIFO, and never written.
fn transcript_usage(path: &Path) -> Option<ContextUsage> {
    const SMALL_TAIL: u64 = 256 * 1024;
    const LARGE_TAIL: u64 = 2 * 1024 * 1024;
    let len = fs::metadata(path).ok().filter(|m| m.is_file())?.len();
    read_tail(path, len, SMALL_TAIL)
        .as_deref()
        .and_then(latest_context_usage)
        .or_else(|| {
            if len <= SMALL_TAIL {
                return None;
            }
            read_tail(path, len, LARGE_TAIL)
                .as_deref()
                .and_then(latest_context_usage)
        })
}

fn read_tail(path: &Path, len: u64, cap: u64) -> Option<String> {
    let mut file = File::open(path).ok()?;
    file.seek(SeekFrom::Start(len.saturating_sub(cap))).ok()?;
    let mut bytes = Vec::new();
    file.read_to_end(&mut bytes).ok()?;
    Some(String::from_utf8_lossy(&bytes).into_owned())
}
