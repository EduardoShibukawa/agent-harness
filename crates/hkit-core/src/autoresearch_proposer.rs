//! Model proposer core (AH-I011-S02): the contract's `proposer` block, the
//! prompt and its size estimate, and the answer parser. Sans-IO: the CLI runs
//! the hooks, calls the server and writes the file.

use serde::Deserialize;

/// Where candidates come from.
#[derive(Debug, Clone, PartialEq, Default, Deserialize)]
#[serde(try_from = "RawProposer")]
pub enum Proposer {
    /// The `--candidates` patch files (AH-I011-S01).
    #[default]
    Patches,
    /// One whole new `target_file` per iteration from a loopback server.
    OpenaiCompatible(Endpoint),
}

#[derive(Debug, Clone, PartialEq)]
pub struct Endpoint {
    pub base_url: String,
    pub model: String,
    pub max_context_tokens: u64,
    pub max_output_tokens: u64,
    pub timeout_s: u64,
    pub start_cmd: Option<String>,
    pub stop_cmd: Option<String>,
}

#[derive(Default, PartialEq, Deserialize)]
#[serde(rename_all = "snake_case")]
enum Kind {
    #[default]
    Patches,
    OpenaiCompatible,
}

#[derive(Default, PartialEq, Deserialize)]
#[serde(deny_unknown_fields, default)]
struct RawProposer {
    kind: Kind,
    base_url: Option<String>,
    model: Option<String>,
    max_context_tokens: Option<u64>,
    max_output_tokens: Option<u64>,
    timeout_s: Option<u64>,
    start_cmd: Option<String>,
    stop_cmd: Option<String>,
}

impl TryFrom<RawProposer> for Proposer {
    type Error = String;

    fn try_from(raw: RawProposer) -> Result<Self, String> {
        if raw.kind == Kind::Patches {
            return if raw == RawProposer::default() {
                Ok(Self::Patches)
            } else {
                Err("proposer: kind patches takes no other field".into())
            };
        }
        let text = |name: &str, v: Option<String>| {
            v.filter(|s| !s.trim().is_empty())
                .ok_or_else(|| format!("proposer.{name} must be set and non-empty"))
        };
        let count = |name: &str, v: Option<u64>| {
            v.filter(|n| *n > 0)
                .ok_or_else(|| format!("proposer.{name} must be set and at least 1"))
        };
        let hook = |name: &str, v: Option<String>| v.map(|c| text(name, Some(c))).transpose();
        let base_url = text("base_url", raw.base_url)?;
        if !is_loopback_url(&base_url) {
            return Err(format!(
                "proposer.base_url must be http://127.0.0.1:<port>/v1 or http://localhost:<port>/v1: {base_url:?}"
            ));
        }
        Ok(Self::OpenaiCompatible(Endpoint {
            base_url,
            model: text("model", raw.model)?,
            max_context_tokens: count("max_context_tokens", raw.max_context_tokens)?,
            max_output_tokens: count("max_output_tokens", raw.max_output_tokens)?,
            timeout_s: count("timeout_s", raw.timeout_s)?,
            start_cmd: hook("start_cmd", raw.start_cmd)?,
            stop_cmd: hook("stop_cmd", raw.stop_cmd)?,
        }))
    }
}

/// Exactly `http://127.0.0.1:<port>/v1` or `http://localhost:<port>/v1`, so
/// the loop can never reach a hosted or paid API.
fn is_loopback_url(url: &str) -> bool {
    ["http://127.0.0.1:", "http://localhost:"]
        .iter()
        .find_map(|p| url.strip_prefix(p))
        .and_then(|rest| rest.strip_suffix("/v1"))
        .is_some_and(|port| {
            port.chars().all(|c| c.is_ascii_digit()) && port.parse::<u16>().is_ok_and(|n| n > 0)
        })
}

impl Endpoint {
    /// Whether `prompt` plus the answer fits the context; `Err` gives the numbers.
    pub fn fits(&self, prompt: &str) -> Result<(), String> {
        let (size, out, cap) = (
            size_estimate(prompt),
            self.max_output_tokens,
            self.max_context_tokens,
        );
        if size.saturating_add(out) <= cap {
            return Ok(());
        }
        Err(format!(
            "context: prompt of about {size} tokens plus max_output_tokens {out} exceeds max_context_tokens {cap}"
        ))
    }

    /// The chat-completions request body.
    pub fn request_body(&self, prompt: &str) -> String {
        serde_json::json!({
            "model": self.model,
            "messages": [{"role": "user", "content": prompt}],
            "temperature": 0,
            "max_tokens": self.max_output_tokens,
        })
        .to_string()
    }
}

/// Estimated tokens: bytes divided by 3, rounded up.
pub fn size_estimate(prompt: &str) -> u64 {
    prompt.len().div_ceil(3) as u64
}

/// Ledger rows a prompt shows at most.
const PROMPT_ROWS: usize = 15;

/// The user message: contract prose, current best file, last ledger rows and
/// the answer format.
pub fn build_prompt(prose: &str, target_file: &str, best: &str, rows: &[String]) -> String {
    let fence = fence_for(best);
    let newline = if best.ends_with('\n') { "" } else { "\n" };
    let rows = &rows[rows.len().saturating_sub(PROMPT_ROWS)..];
    let ledger = if rows.is_empty() {
        "No candidate has been tried yet.".to_string()
    } else {
        format!(
            "The last candidates tried, oldest first, tab separated:\n{}\n{}",
            crate::autoresearch::LEDGER_HEADER,
            rows.join("\n")
        )
    };
    format!(
        "{}\n\nCurrent best `{target_file}`:\n\n{fence}\n{best}{newline}{fence}\n\n{ledger}\n\n\
         Propose one change to `{target_file}`. Answer with exactly two parts and nothing else:\n\
         1. One line `HYPOTHESIS: <why this should help>`, at most {MAX_HYPOTHESIS} characters.\n\
         2. One fenced code block, opened and closed with {fence}, holding the whole new content \
         of `{target_file}`, not a diff.\n",
        prose.trim()
    )
}

/// A fence longer than any backtick run in `text`, and at least three.
fn fence_for(text: &str) -> String {
    let longest = text.split(|c| c != '`').map(str::len).max().unwrap_or(0);
    "`".repeat(longest.max(2) + 1)
}

/// The model's text in a chat-completions response.
pub fn response_text(body: &str) -> Option<String> {
    let json: serde_json::Value = serde_json::from_str(body).ok()?;
    let content = json.pointer("/choices/0/message/content")?.as_str()?;
    Some(content.to_string())
}

const MAX_HYPOTHESIS: usize = 200;

/// A parsed answer. The hypothesis is kept for the ledger even when the file
/// is refused.
#[derive(Debug, Clone, PartialEq)]
pub struct Answer {
    pub hypothesis: String,
    /// The whole new `target_file`, or the `NOPROPOSAL` reason.
    pub file: Result<String, String>,
}

/// Parse `text`: one `HYPOTHESIS:` line and one closed fenced block. Prose
/// around them is ignored; anything missing, doubled, empty or equal to `best`
/// is a refusal.
pub fn parse_answer(text: &str, best: &str) -> Answer {
    let (mut hypotheses, mut blocks) = (Vec::new(), Vec::new());
    let mut open: Option<(usize, String)> = None;
    for line in text.split_inclusive('\n') {
        let ticks = line.len() - line.trim_start_matches('`').len();
        match open.as_mut() {
            Some((n, _)) if ticks >= *n && line[ticks..].trim().is_empty() => {
                blocks.extend(open.take().map(|(_, block)| block));
            }
            Some((_, block)) => block.push_str(line),
            None if ticks >= 3 => open = Some((ticks, String::new())),
            None => hypotheses.extend(line.strip_prefix("HYPOTHESIS:").map(str::trim)),
        }
    }
    let hypothesis = match hypotheses.as_slice() {
        [h] if !h.is_empty() && h.chars().count() <= MAX_HYPOTHESIS => Ok(h.to_string()),
        [] | [""] => Err("parse: no HYPOTHESIS line".to_string()),
        [_] => Err(format!(
            "parse: HYPOTHESIS over {MAX_HYPOTHESIS} characters"
        )),
        _ => Err("parse: more than one HYPOTHESIS line".to_string()),
    };
    let file = match blocks.as_slice() {
        _ if open.is_some() => Err("parse: fenced block not closed".to_string()),
        [b] if b.trim().is_empty() => Err("parse: empty fenced block".to_string()),
        [b] if b.trim_end_matches('\n') == best.trim_end_matches('\n') => {
            Err("unchanged: the block equals the current best".to_string())
        }
        [b] => Ok(b.clone()),
        other => Err(format!(
            "parse: {} fenced blocks, expected one",
            other.len()
        )),
    };
    match hypothesis {
        Ok(hypothesis) => Answer { hypothesis, file },
        Err(reason) => Answer {
            hypothesis: String::new(),
            file: Err(reason),
        },
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const BEST: &str = "speed=1000\n";

    fn refusal(text: &str) -> String {
        parse_answer(text, BEST).file.err().unwrap_or_default()
    }

    // AH-I011-S02:AC-6
    #[test]
    fn parse_valid() {
        let a = parse_answer(
            "Sure.\nHYPOTHESIS: go `faster` $(x)\n\n```text\nspeed=1100\n`a`\n```\n",
            BEST,
        );
        assert_eq!(a.hypothesis, "go `faster` $(x)");
        assert_eq!(a.file, Ok("speed=1100\n`a`\n".to_string()));
        // A longer fence carries a file that has fences and a HYPOTHESIS line of its own.
        let a = parse_answer(
            "HYPOTHESIS: h\n````\n```\nHYPOTHESIS: in the file\n```\n````",
            BEST,
        );
        assert_eq!(
            a.file,
            Ok("```\nHYPOTHESIS: in the file\n```\n".to_string())
        );
    }

    // AH-I011-S02:AC-6
    #[test]
    fn parse_no_hypothesis() {
        let block = "```\nspeed=1100\n```\n";
        let long = format!("HYPOTHESIS: {}\n{block}", "x".repeat(MAX_HYPOTHESIS + 1));
        let doubled = format!("HYPOTHESIS: a\nHYPOTHESIS: b\n{block}");
        for text in [block, &format!("HYPOTHESIS:  \n{block}"), &long, &doubled] {
            let r = refusal(text);
            assert!(r.starts_with("parse:") && r.contains("HYPOTHESIS"), "{r}");
        }
    }

    // AH-I011-S02:AC-6
    #[test]
    fn parse_two_blocks() {
        let r = refusal("HYPOTHESIS: h\n```\na\n```\n```\nb\n```\n");
        assert_eq!(r, "parse: 2 fenced blocks, expected one");
        assert_eq!(
            refusal("HYPOTHESIS: h\nspeed=1"),
            "parse: 0 fenced blocks, expected one"
        );
        // An answer cut at max_output_tokens.
        let r = refusal("HYPOTHESIS: h\n```\nspeed=11");
        assert_eq!(r, "parse: fenced block not closed");
    }

    // AH-I011-S02:AC-6
    #[test]
    fn parse_empty_block() {
        assert_eq!(
            refusal("HYPOTHESIS: h\n```\n\n```\n"),
            "parse: empty fenced block"
        );
    }

    // AH-I011-S02:AC-6
    #[test]
    fn parse_unchanged() {
        let a = parse_answer("HYPOTHESIS: h\n```\nspeed=1000\n```\n", BEST);
        assert_eq!(a.hypothesis, "h");
        assert!(a.file.is_err_and(|r| r.starts_with("unchanged")));
    }

    // AH-I011-S02:AC-6
    #[test]
    fn size_estimate_rounds_up() {
        for (text, want) in [("", 0), ("a", 1), ("abc", 1), ("abcd", 2), ("éé", 2)] {
            assert_eq!(size_estimate(text), want, "{text:?}");
        }
    }

    // AH-I011-S02:AC-6
    #[test]
    fn loopback_only() {
        for ok in ["http://127.0.0.1:8080/v1", "http://localhost:1/v1"] {
            assert!(is_loopback_url(ok), "{ok}");
        }
        for bad in [
            "http://api.example.com:80/v1",
            "https://127.0.0.1:8080/v1",
            "http://127.0.0.1/v1",
            "http://127.0.0.1:/v1",
            "http://127.0.0.1:0/v1",
            "http://127.0.0.1:+80/v1",
            "http://127.0.0.1:70000/v1",
            "http://127.0.0.1:80@api.example.com/v1",
            "http://localhost.example.com:80/v1",
            "http://localhost:80/v1/",
            "http://localhost:80/v1\n",
        ] {
            assert!(!is_loopback_url(bad), "{bad}");
        }
    }

    // AH-I011-S02:AC-3
    #[test]
    fn prompt_holds_the_last_fifteen_rows() {
        let rows: Vec<String> = (1..=20).map(|n| format!("{n}\trow")).collect();
        let prompt = build_prompt("Goal.", "a.md", "x\n```\ny\n```", &rows);
        let shown: Vec<&str> = prompt.lines().filter(|l| l.ends_with("\trow")).collect();
        assert_eq!(shown.len(), 15);
        assert_eq!(shown.first(), Some(&"6\trow"));
        assert!(
            prompt.contains("\n````\nx\n```\ny\n```\n````\n"),
            "{prompt}"
        );
    }
}
