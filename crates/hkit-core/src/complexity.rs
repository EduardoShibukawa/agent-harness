//! Pure, sans-I/O structural complexity analyzers used by the anti-slop ratchet.
//! No regex crate, no I/O, no panics: both public functions are total on any UTF-8.

use std::collections::HashMap;

/// Structural complexity of one source file: longest function and deepest nesting.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub struct SourceComplexity {
    pub max_function_lines: u32,
    pub max_nesting_depth: u32,
}

/// Analyze brace-based languages (`.rs/.ts/.tsx/.js/.jsx`) by brace depth and
/// indent-based languages (`.py`) by leading whitespace. Unsupported extensions
/// yield the default (zero) complexity.
pub fn analyze_source_complexity(path: &str, source: &str) -> SourceComplexity {
    let ext = path.rsplit('.').next().unwrap_or("");
    match ext {
        "rs" | "ts" | "tsx" | "js" | "jsx" => analyze_braced(source),
        "py" => analyze_indented(source),
        _ => SourceComplexity::default(),
    }
}

const FN_PREFIXES: &[&str] = &[
    "pub async fn ",
    "async fn ",
    "pub fn ",
    "fn ",
    "export default async function ",
    "export default function ",
    "export async function ",
    "export function ",
    "async function ",
    "function ",
];

/// A trimmed line that opens a function/arrow body, if any.
fn is_function_start(trimmed: &str) -> bool {
    FN_PREFIXES.iter().any(|p| trimmed.starts_with(p))
        || (trimmed.starts_with("const ") && trimmed.contains("=>"))
}

/// Count `{`/`}` on a line while skipping comments and string literals.
/// `block_comment` carries `/* ... */` state; `string_delim` carries an unclosed
/// string literal (`"` or backtick) state across lines.
fn brace_delta_state(
    line: &str,
    block_comment: &mut bool,
    string_delim: &mut Option<char>,
) -> (i64, i64) {
    let mut opens = 0i64;
    let mut closes = 0i64;
    let chars: Vec<char> = line.chars().collect();
    let mut i = 0usize;
    // If we are already inside an unclosed string, consume until its closing
    // delimiter (or end of line) without counting braces or comments.
    if let Some(delim) = *string_delim {
        while i < chars.len() {
            if chars[i] == '\\' {
                i += 2;
                continue;
            }
            if chars[i] == delim {
                *string_delim = None;
                i += 1;
                break;
            }
            i += 1;
        }
        if string_delim.is_some() {
            return (0, 0);
        }
    }
    while i < chars.len() {
        let c = chars[i];
        if *block_comment {
            if c == '*' && chars.get(i + 1) == Some(&'/') {
                *block_comment = false;
                i += 2;
            } else {
                i += 1;
            }
            continue;
        }
        if c == '/' && chars.get(i + 1) == Some(&'/') {
            break;
        }
        if c == '/' && chars.get(i + 1) == Some(&'*') {
            *block_comment = true;
            i += 2;
            continue;
        }
        if c == '"' || c == '`' {
            // String delimiter that may span multiple lines.
            i += 1;
            let mut closed = false;
            while i < chars.len() {
                if chars[i] == '\\' {
                    i += 2;
                    continue;
                }
                if chars[i] == c {
                    i += 1;
                    closed = true;
                    break;
                }
                i += 1;
            }
            if !closed {
                *string_delim = Some(c);
                // Rest of the line is inside the string; stop counting.
                return (opens, closes);
            }
            continue;
        }
        if c == '\'' {
            // Rust lifetime (`'ident`) is punctuation, not a char literal: do not
            // scan forward for a closing quote, which could swallow braces.
            if i + 1 < chars.len() && (chars[i + 1].is_alphabetic() || chars[i + 1] == '_') {
                i += 1;
                continue;
            }
            // Single quotes are strings/chars only when a matching quote exists
            // later on the line; otherwise treat as punctuation.
            if !has_closing_quote(&chars, i + 1) {
                i += 1;
                continue;
            }
            i += 1;
            while i < chars.len() {
                if chars[i] == '\\' {
                    i += 2;
                    continue;
                }
                if chars[i] == '\'' {
                    i += 1;
                    break;
                }
                i += 1;
            }
            continue;
        }
        if c == '{' {
            opens += 1;
        } else if c == '}' {
            closes += 1;
        }
        i += 1;
    }
    (opens, closes)
}

/// True if `from` contains another `'` before a `//` line-comment marker.
fn has_closing_quote(chars: &[char], from: usize) -> bool {
    let mut i = from;
    while i < chars.len() {
        if chars[i] == '/' && chars.get(i + 1) == Some(&'/') {
            return false;
        }
        if chars[i] == '\\' {
            i += 2;
            continue;
        }
        if chars[i] == '\'' {
            return true;
        }
        i += 1;
    }
    false
}

/// Brace-depth analysis: max function span and max cumulative nesting.
fn analyze_braced(source: &str) -> SourceComplexity {
    let lines: Vec<&str> = source.lines().collect();
    let mut depth_before = Vec::with_capacity(lines.len());
    let mut depth_after = Vec::with_capacity(lines.len());
    let mut in_string_or_comment = Vec::with_capacity(lines.len());
    let mut depth = 0i64;
    let mut block_comment = false;
    let mut string_delim: Option<char> = None;
    for line in &lines {
        in_string_or_comment.push(block_comment || string_delim.is_some());
        depth_before.push(depth);
        let (opens, closes) = brace_delta_state(line, &mut block_comment, &mut string_delim);
        depth += opens - closes;
        depth_after.push(depth);
    }
    let max_nesting_depth = depth_after.iter().copied().max().unwrap_or(0).max(0) as u32;

    let mut max_function_lines = 0u32;
    for (i, line) in lines.iter().enumerate() {
        if in_string_or_comment[i] || !is_function_start(line.trim()) {
            continue;
        }
        let start = depth_before[i];
        let mut found_close = false;
        let mut end = i;
        for (j, after) in depth_after.iter().enumerate().skip(i) {
            if *after <= start {
                end = j;
                found_close = true;
                break;
            }
            end = j;
        }
        if !found_close {
            continue;
        }
        let span = (end - i + 1) as u32;
        if span > max_function_lines {
            max_function_lines = span;
        }
    }
    SourceComplexity {
        max_function_lines,
        max_nesting_depth,
    }
}

/// Leading-whitespace indent steps: tabs count as one step, four spaces as one step.
fn indent_steps(line: &str) -> u32 {
    let trimmed_start = line.trim_start();
    let leading = &line[..line.len().saturating_sub(trimmed_start.len())];
    let tabs = leading.chars().filter(|c| *c == '\t').count() as u32;
    let spaces = leading.chars().filter(|c| *c == ' ').count() as u32;
    tabs.saturating_add(spaces / 4)
}

/// Indent-based Python analysis: body length and distinct indent steps per `def`.
fn analyze_indented(source: &str) -> SourceComplexity {
    let lines: Vec<&str> = source.lines().collect();
    let steps: Vec<u32> = lines.iter().map(|l| indent_steps(l)).collect();
    let mut max_function_lines = 0u32;
    let mut max_nesting_depth = 0u32;

    for (i, line) in lines.iter().enumerate() {
        let trimmed = line.trim();
        let is_def = trimmed.starts_with("def ") || trimmed.starts_with("async def ");
        if !is_def {
            continue;
        }
        let base = steps[i];
        let mut length = 0u32;
        let mut levels: Vec<u32> = Vec::new();
        for j in (i + 1)..lines.len() {
            if trimmed_line_is_blank(lines[j]) {
                length += 1;
                continue;
            }
            if steps[j] <= base {
                break;
            }
            length += 1;
            levels.push(steps[j] - base);
        }
        levels.sort_unstable();
        levels.dedup();
        let nesting = levels.len() as u32;
        if length > max_function_lines {
            max_function_lines = length;
        }
        if nesting > max_nesting_depth {
            max_nesting_depth = nesting;
        }
    }
    SourceComplexity {
        max_function_lines,
        max_nesting_depth,
    }
}

fn trimmed_line_is_blank(line: &str) -> bool {
    line.trim().is_empty()
}

/// Count maximal runs of duplicated normalized lines across distinct files.
/// Lines are trimmed, internal whitespace collapsed, and empty lines dropped.
pub fn count_duplicate_blocks(files: &[(String, String)], min_lines: usize) -> u32 {
    let window = min_lines.max(1);
    let normalized: Vec<Vec<String>> = files
        .iter()
        .map(|(_, content)| {
            content
                .lines()
                .map(|l| l.split_whitespace().collect::<Vec<&str>>().join(" "))
                .filter(|s| !s.is_empty())
                .collect()
        })
        .collect();

    let mut total = 0u32;
    for a in 0..normalized.len() {
        for b in (a + 1)..normalized.len() {
            let a_lines = &normalized[a];
            let b_lines = &normalized[b];
            if a_lines.len() < window || b_lines.len() < window {
                continue;
            }
            let mut positions: HashMap<String, Vec<usize>> = HashMap::new();
            for (idx, line) in b_lines.iter().enumerate() {
                positions.entry(line.clone()).or_default().push(idx);
            }
            for i in 0..a_lines.len() {
                let Some(js) = positions.get(&a_lines[i]) else {
                    continue;
                };
                for &j in js {
                    let left_maximal = i == 0 || j == 0 || a_lines[i - 1] != b_lines[j - 1];
                    if !left_maximal {
                        continue;
                    }
                    let mut l = 0usize;
                    while l < window
                        && i + l < a_lines.len()
                        && j + l < b_lines.len()
                        && a_lines[i + l] == b_lines[j + l]
                    {
                        l += 1;
                    }
                    if l < window {
                        continue;
                    }
                    while i + l < a_lines.len()
                        && j + l < b_lines.len()
                        && a_lines[i + l] == b_lines[j + l]
                    {
                        l += 1;
                    }
                    total += 1;
                }
            }
        }
    }
    total
}

/// Detect duplicated blocks of `min_lines` or more within a single file.
/// Lines are trimmed, internal whitespace collapsed, and empty/comment lines dropped.
/// Returns true if any non-overlapping duplicate block of at least `min_lines` is found.
pub fn has_intra_file_duplicate_block(src: &str, min_lines: usize) -> bool {
    let window = min_lines.max(1);
    let norm: Vec<String> = src
        .lines()
        .map(|l| l.split_whitespace().collect::<Vec<_>>().join(" "))
        .filter(|s| !s.is_empty() && !s.starts_with(['#', '/']))
        .collect();
    if norm.len() < window * 2 {
        return false;
    }
    let mut first_seen: HashMap<Vec<String>, usize> = HashMap::new();
    for i in 0..=norm.len() - window {
        let slice = &norm[i..i + window];
        if slice.iter().map(String::len).sum::<usize>() < 40 {
            continue;
        }
        if let Some(&prev) = first_seen.get(slice) {
            if i >= prev + window {
                return true;
            }
        } else {
            first_seen.insert(slice.to_vec(), i);
        }
    }
    false
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn test_rust_function_lines_and_nesting() {
        let mut src = String::from("fn giant() {\n");
        for _ in 0..58 {
            src.push_str("    let value = 1;\n");
        }
        src.push_str("}\n");
        src.push_str("fn flat() {\n    let x = 2;\n}\n");
        src.push_str("fn nested() {\n");
        for _ in 0..8 {
            src.push_str("    {\n");
        }
        for _ in 0..8 {
            src.push_str("    }\n");
        }
        src.push_str("}\n");
        let c = analyze_source_complexity("src/lib.rs", &src);
        assert_eq!(c.max_function_lines, 60);
        assert!(c.max_nesting_depth >= 8, "depth={}", c.max_nesting_depth);
    }

    #[test]
    fn test_python_function_lines_and_indent_nesting() {
        let mut src = String::from("def big():\n");
        for _ in 0..40 {
            src.push_str("    x = 1\n");
        }
        src.push_str("def deep():\n");
        for level in 1..=8 {
            for _ in 0..(level * 4) {
                src.push(' ');
            }
            src.push_str("if True:\n");
        }
        let c = analyze_source_complexity("mod.py", &src);
        assert_eq!(c.max_function_lines, 40);
        assert!(c.max_nesting_depth >= 8, "depth={}", c.max_nesting_depth);
    }

    #[test]
    fn test_duplicate_blocks_across_files_only() {
        // Windows are non-overlapping (chunks): the duplicated region must be
        // window-aligned in both files for this single-duplication fixture.
        let block = "alpha beta\ngamma delta\nepsilon zeta\neta theta\niota kappa\nlambda mu\nnu xi\nomicron pi\n";
        let a = ("a.rs".to_string(), format!("{block}tail\n"));
        let b = ("b.rs".to_string(), format!("{block}footer\n"));
        let c = ("c.rs".to_string(), "unique one\nunique two\n".to_string());
        assert_eq!(count_duplicate_blocks(&[a.clone(), b.clone()], 8), 1);
        assert_eq!(count_duplicate_blocks(&[a, b, c], 8), 1);
    }

    #[test]
    fn test_duplicate_long_run_counts_once_not_sliding_windows() {
        // A 16-line duplicated region counts as 2 chunks (ceil(16/8)), NOT the
        // 9 sliding windows the old implementation emitted.
        let block: String = (0..16).map(|i| format!("line{i} text\n")).collect();
        let a = ("a.rs".to_string(), block.clone());
        let b = ("b.rs".to_string(), block);
        assert_eq!(count_duplicate_blocks(&[a, b], 8), 1);
    }

    #[test]
    fn test_duplicate_misaligned_region_counts_one_run() {
        // Duplicated region is shifted by a leading line in each file.
        let block: String = (0..16).map(|i| format!("line{i} text\n")).collect();
        let a = ("a.rs".to_string(), format!("header a\n{block}"));
        let b = ("b.rs".to_string(), format!("header b\n{block}"));
        assert_eq!(count_duplicate_blocks(&[a, b], 8), 1);
    }

    #[test]
    fn test_duplicate_block_twice_in_one_file_is_zero() {
        let block = "one two three\nfour five six\nseven eight nine\nten eleven twelve\nthirteen fourteen fifteen\nsixteen seventeen eighteen\nnineteen twenty twentyone\ntwentytwo twentythree twentyfour\n";
        let same = format!("{block}{block}");
        let files = [("one.rs".to_string(), same)];
        assert_eq!(count_duplicate_blocks(&files, 8), 0);
    }

    #[test]
    fn test_fn_in_multiline_string_not_counted() {
        let src = "fn real() {\n    let s = \"\nfn fake() {\n    x\n}\n\";\n}\n";
        let c = analyze_source_complexity("x.rs", src);
        // real function spans 6 lines; fake inside string must not create a 308-style span
        assert!(c.max_function_lines <= 7, "got {}", c.max_function_lines);
    }

    #[test]
    fn test_unclosed_span_not_reported() {
        // block comment contains a fn-like line that never closes via braces
        let src = "/* \nfn fake() {\nstill comment\n*/\nfn real() {\n    1\n}\n";
        let c = analyze_source_complexity("x.rs", src);
        assert_eq!(c.max_function_lines, 3, "got {}", c.max_function_lines);
    }

    #[test]
    fn test_lifetime_does_not_swallow_brace() {
        let src = "fn outer() { let x = a::<'a> } let t = \"it's\"; \n";
        let c = analyze_source_complexity("t.rs", src);
        assert_eq!(c.max_function_lines, 1, "got {}", c.max_function_lines);
    }

    #[test]
    fn test_analyzers_total_on_empty_and_unicode() {
        let c = analyze_source_complexity("x.rs", "");
        assert_eq!(c, SourceComplexity::default());
        let c = analyze_source_complexity("y.rs", "fn 🚀() { /*  😃  */ '{' 'a }\n");
        assert_eq!(c.max_function_lines, 1);
        assert_eq!(count_duplicate_blocks(&[], 0), 0);
    }
}

#[test]
fn test_has_intra_file_duplicate_block_empty() {
    assert!(!has_intra_file_duplicate_block("   ", 5));
}

#[test]
fn test_has_intra_file_duplicate_block_detected() {
    let mut src = String::new();
    for _ in 0..2 {
        src.push_str("def block():\n");
        src.push_str("    a = 1\n");
        src.push_str("    b = 2\n");
        src.push_str("    c = 3\n");
        src.push_str("    return a + b + c\n");
    }
    // Two identical 5-line blocks
    assert!(has_intra_file_duplicate_block(&src, 5));
}

#[test]
fn test_has_intra_file_duplicate_block_not_enough_lines() {
    let src = "def block():\n    a = 1\n    b = 2\n";
    assert!(!has_intra_file_duplicate_block(src, 5));
}

#[test]
fn test_has_intra_file_duplicate_block_overlapping_not_counted() {
    // Same block repeated but overlapping (not separated by window size)
    let src = "def block():\n    a = 1\n    a = 1\n    a = 1\n    a = 1\n    a = 1\n";
    // Only 1 unique normalized line repeated - should not trigger (less than 40 char sum)
    assert!(!has_intra_file_duplicate_block(src, 2));
}

#[test]
fn test_has_intra_file_duplicate_block_min_lines() {
    let mut src = String::new();
    for _ in 0..2 {
        src.push_str("this is a very long line that exceeds forty characters\n");
        src.push_str("another very long line that also exceeds forty characters\n");
        src.push_str("third very long line in the duplicated block of text\n");
    }
    assert!(!has_intra_file_duplicate_block(&src, 5)); // need 5 lines
    assert!(has_intra_file_duplicate_block(&src, 3)); // 3 lines OK
}
