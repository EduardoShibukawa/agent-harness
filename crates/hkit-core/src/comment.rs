//! Pure comment-slop classifier (AC-11). Sans-IO: callers strip markers and
//! exclude doc comments before passing the body.

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum CommentSlop {
    Banner,
    StepNarration,
    DecorativeEmoji,
    VagueTodo,
    EndMarker,
}

const BANNER_CHARS: &[char] = &['=', '-', '*', '#', '~', '─', '━', '═'];
const VAGUE_TODO_WORDS: &[&str] = &[
    "improve", "refactor", "cleanup", "clean", "up", "optimize", "fix", "more", "later", "this",
];
const END_KEYWORDS: &[&str] = &[
    "if", "for", "while", "loop", "fn", "function", "class", "method",
];

/// Classify a comment body (text after its marker, trimmed). Pure: the caller
/// strips markers and excludes doc comments before calling.
pub fn classify_comment(body: &str) -> Option<CommentSlop> {
    if is_banner(body) {
        return Some(CommentSlop::Banner);
    }
    if has_decorative_emoji(body) {
        return Some(CommentSlop::DecorativeEmoji);
    }
    if is_vague_todo(body) {
        return Some(CommentSlop::VagueTodo);
    }
    if is_end_marker(body) {
        return Some(CommentSlop::EndMarker);
    }
    if is_step_narration(body) {
        return Some(CommentSlop::StepNarration);
    }
    None
}

fn is_banner(body: &str) -> bool {
    let (mut prev, mut run) = ('\0', 0);
    for c in body.chars() {
        if BANNER_CHARS.contains(&c) && c == prev {
            run += 1;
        } else {
            run = usize::from(BANNER_CHARS.contains(&c));
            prev = c;
        }
        if run >= 4 {
            return true;
        }
    }
    false
}

fn has_decorative_emoji(body: &str) -> bool {
    body.chars().any(|c| {
        let cp = c as u32;
        !matches!(c, '✓' | '✔' | '✗' | '✘' | '⚠')
            && ((0x1F300..=0x1FAFF).contains(&cp) || (0x2600..=0x27BF).contains(&cp))
    })
}

fn is_vague_todo(body: &str) -> bool {
    let lower = body.to_ascii_lowercase();
    let Some(rest) = lower
        .strip_prefix("todo")
        .or_else(|| lower.strip_prefix("fixme"))
    else {
        return false;
    };
    let rest = rest.strip_prefix(':').unwrap_or(rest).trim();
    if rest.is_empty() {
        return true;
    }
    let words: Vec<&str> = rest.split_whitespace().collect();
    words.len() <= 3 && words.iter().all(|w| VAGUE_TODO_WORDS.contains(w))
}

fn is_end_marker(body: &str) -> bool {
    let lower = body.trim().to_ascii_lowercase();
    if lower == "end" {
        return true;
    }
    let Some(rest) = lower.strip_prefix("end ") else {
        return false;
    };
    let rest = rest.trim();
    if let Some(tail) = rest.strip_prefix("of ") {
        let mut words = tail.split_whitespace();
        return words.next().is_some() && words.next().is_none();
    }
    END_KEYWORDS.contains(&rest)
}

fn is_step_narration(body: &str) -> bool {
    let lower = body.to_ascii_lowercase();
    if let Some(rest) = lower.strip_prefix("step ") {
        return rest.starts_with(|c: char| c.is_ascii_digit());
    }
    let bytes = lower.as_bytes();
    let n = bytes.iter().take_while(|b| b.is_ascii_digit()).count();
    if n > 0
        && bytes.get(n).is_some_and(|b| *b == b'.' || *b == b')')
        && bytes.get(n + 1) == Some(&b' ')
    {
        return bytes[n + 2..]
            .iter()
            .find(|b| !b.is_ascii_whitespace())
            .is_some_and(|b| b.is_ascii_alphanumeric());
    }
    ["first,", "next,", "finally,"]
        .iter()
        .any(|p| lower.starts_with(p))
}

#[cfg(test)]
#[path = "comment_tests.rs"]
mod comment_tests;
