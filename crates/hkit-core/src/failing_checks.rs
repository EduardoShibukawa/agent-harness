//! Extract names of failing tests/checks from raw command output.

/// Scan raw command output and return the names of what failed, in order,
/// without duplicates.
///
/// Recognizes cargo, pytest, ExUnit, bun, hkit, compiler, and format failure
/// lines. Each entry is cut to 200 chars (chars, not bytes). At most 100
/// entries are kept; when there are more, the last entry is
/// `+N more (see .storage/receipts/last-fail.log)`.
pub fn failing_checks(raw: &str) -> Vec<String> {
    let mut seen = std::collections::HashSet::new();
    let mut out: Vec<String> = Vec::new();
    for line in raw.lines() {
        if let Some(name) = extract_name(line) {
            if name.is_empty() || seen.contains(&name) {
                continue;
            }
            seen.insert(name.clone());
            out.push(name);
        }
    }

    // Cut each entry to 200 chars (by chars, not bytes).
    let out: Vec<String> = out.iter().map(|s| s.chars().take(200).collect()).collect();

    // Keep at most 100 entries; when there are more, the last entry reports
    // how many were left out.
    if out.len() > 100 {
        let extra = out.len() - 99;
        let mut kept: Vec<String> = out.into_iter().take(99).collect();
        kept.push(format!(
            "+{extra} more (see .storage/receipts/last-fail.log)"
        ));
        return kept;
    }
    out
}

fn extract_name(line: &str) -> Option<String> {
    test_runner_name(line)
        .or_else(|| bun_or_exunit_name(line))
        .or_else(|| hkit_or_compiler_or_diff_name(line))
}

fn test_runner_name(line: &str) -> Option<String> {
    // cargo:  `test NAME ... FAILED` -> NAME (original line must start with prefix)
    if let Some(rest) = line.strip_prefix("test ") {
        if let Some((name, _)) = rest.split_once(" ... FAILED") {
            if !name.is_empty() {
                return Some(name.to_string());
            }
        }
    }
    // pytest: line starts with `FAILED ` or `ERROR ` -> word + test id,
    // cut at the first " - " (original line must start with prefix).
    if let Some(rest) = line.strip_prefix("FAILED ") {
        let id = rest.split(" - ").next().unwrap_or(rest);
        return Some(format!("FAILED {id}"));
    }
    if let Some(rest) = line.strip_prefix("ERROR ") {
        let id = rest.split(" - ").next().unwrap_or(rest);
        return Some(format!("ERROR {id}"));
    }
    None
}

/// ExUnit and bun, on the trimmed text.
fn bun_or_exunit_name(line: &str) -> Option<String> {
    let trimmed = line.trim();
    // ExUnit: trimmed line is `<digits>) test NAME (Module)` -> `test NAME (Module)`
    if let Some((digits, rest)) = trimmed.split_once(") test ") {
        if !digits.is_empty() && digits.chars().all(|c| c.is_ascii_digit()) {
            return Some(format!("test {rest}"));
        }
    }
    // bun: trimmed line starts with `(fail) ` -> NAME, without a trailing
    // ` [0.42ms]` duration only.
    if let Some(rest) = trimmed.strip_prefix("(fail) ") {
        let name = remove_trailing_duration(rest);
        return Some(name.to_string());
    }
    None
}

/// hkit rule lines, compiler errors, `Diff in `.
fn hkit_or_compiler_or_diff_name(line: &str) -> Option<String> {
    let trimmed = line.trim();
    // hkit: trimmed line starts with `[HG-` or `[hkit HG-` -> whole trimmed line.
    if trimmed.starts_with("[HG-") || trimmed.starts_with("[hkit HG-") {
        return Some(trimmed.to_string());
    }
    // compiler: line starts with `error[` or `error: ` -> the line, but skip
    // `error: could not compile`, `error: test failed` and `error: aborting`.
    // (original line must start with prefix).
    if line.starts_with("error[") || line.starts_with("error: ") {
        if line.starts_with("error: could not compile")
            || line.starts_with("error: test failed")
            || line.starts_with("error: aborting")
        {
            return None;
        }
        return Some(line.to_string());
    }
    // format: line starts with `Diff in ` -> the line (original line must start with prefix).
    if line.starts_with("Diff in ") {
        return Some(line.to_string());
    }
    None
}

/// Remove only a trailing duration, i.e. the last ` [` when the name ends with
/// `ms]` or `s]`. A name such as `parses [a] list` stays whole.
fn remove_trailing_duration(name: &str) -> &str {
    if name.ends_with("ms]") || name.ends_with("s]") {
        if let Some(idx) = name.rfind(" [") {
            return &name[..idx];
        }
    }
    name
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn cargo_failed_names_are_extracted() {
        let raw = "test unit::ok ... ok\ntest unit::broken ... FAILED\ntest other::x ... FAILED\n";
        assert_eq!(
            failing_checks(raw),
            vec!["unit::broken".to_string(), "other::x".to_string()]
        );
    }

    #[test]
    fn pytest_and_error_lines_are_cut_at_dash() {
        let raw =
            "FAILED tests/test_x.py::test_y - boom\nERROR tests/test_x.py::test_setup - oops\n";
        assert_eq!(
            failing_checks(raw),
            vec![
                "FAILED tests/test_x.py::test_y".to_string(),
                "ERROR tests/test_x.py::test_setup".to_string()
            ]
        );
    }

    #[test]
    fn exunit_bun_hkit_compiler_format_are_recognized() {
        let raw = "1) test foo_test (FooTest)\n2) test bar_test (BarTest)\n\
                   (fail) test_slow [0.42ms]\n\
                   [HG-RATCHET-FILE-LINES] max_file_lines=763 exceeds budget 750\n\
                   error[E0308]: mismatched types\n\
                   Diff in src/main.rs:10\n";
        assert_eq!(
            failing_checks(raw),
            vec![
                "test foo_test (FooTest)".to_string(),
                "test bar_test (BarTest)".to_string(),
                "test_slow".to_string(),
                "[HG-RATCHET-FILE-LINES] max_file_lines=763 exceeds budget 750".to_string(),
                "error[E0308]: mismatched types".to_string(),
                "Diff in src/main.rs:10".to_string(),
            ]
        );
    }

    #[test]
    fn bun_keeps_name_with_inner_brackets() {
        let raw = "(fail) parses [a] list [1.5ms]\n";
        assert_eq!(failing_checks(raw), vec!["parses [a] list".to_string()]);
    }

    #[test]
    fn skipped_compiler_errors_are_ignored() {
        let raw = "error: could not compile\n\
                   error: test failed\n\
                   error: aborting during previous error\n\
                   error[E0432]: unresolved import\n";
        assert_eq!(
            failing_checks(raw),
            vec!["error[E0432]: unresolved import".to_string()]
        );
    }

    #[test]
    fn passing_line_is_never_returned() {
        let raw = "test unit::fine ... ok\ntest result: ok. 5 passed; 0 failed\n";
        assert!(failing_checks(raw).is_empty());
    }

    #[test]
    fn duplicates_are_removed_and_order_kept() {
        let raw = "FAILED a::b - x\nFAILED a::b - y\ntest c::d ... FAILED\nFAILED a::b - z\n";
        assert_eq!(
            failing_checks(raw),
            vec!["FAILED a::b".to_string(), "c::d".to_string()]
        );
    }

    #[test]
    fn indented_captured_output_is_not_a_failing_check() {
        assert!(failing_checks("    ERROR something captured\n").is_empty());
        assert!(failing_checks("  error: captured\n").is_empty());
    }

    #[test]
    fn entries_are_cut_to_200_chars() {
        let long = "a".repeat(300);
        let raw = format!("FAILED {long} - boom\n");
        let out = failing_checks(&raw);
        assert_eq!(out.len(), 1);
        assert_eq!(out[0].chars().count(), 200);
    }

    #[test]
    fn more_than_100_entries_shows_summary() {
        let mut raw = String::new();
        for i in 0..105 {
            raw.push_str(&format!("FAILED t{i} - x\n"));
        }
        let out = failing_checks(&raw);
        assert_eq!(out.len(), 100);
        assert_eq!(out[99], "+6 more (see .storage/receipts/last-fail.log)");
    }
}
