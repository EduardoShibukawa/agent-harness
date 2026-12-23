//! Extract names of failing tests/checks from raw command output.

/// Scan raw command output and return the names of what failed, in order,
/// without duplicates.
///
/// Recognizes cargo, pytest, ExUnit, bun, hkit, compiler, and format failure
/// lines. Assertion text is never kept: a bare `error: ` line counts only when
/// the next line points at a source location (` --> `), as compilers print it.
/// Secret-looking values are masked. Each entry is cut to 200 chars (chars,
/// not bytes). At most 100 entries are kept; when there are more, the last
/// entry is `+N more (see .storage/receipts/last-fail.log)`.
pub fn failing_checks(raw: &str) -> Vec<String> {
    let lines: Vec<&str> = raw.lines().collect();
    let mut seen = std::collections::HashSet::new();
    let mut out: Vec<String> = Vec::new();
    for (i, line) in lines.iter().enumerate() {
        let next = lines.get(i + 1).copied().unwrap_or("");
        let Some(name) = extract_name(line, next) else {
            continue;
        };
        let name: String = mask_secrets(&name).chars().take(200).collect();
        if name.is_empty() || !seen.insert(name.clone()) {
            continue;
        }
        out.push(name);
    }

    // Keep at most 100 entries; when there are more, the last entry reports
    // how many were left out.
    if out.len() > 100 {
        let extra = out.len() - 99;
        out.truncate(99);
        out.push(format!(
            "+{extra} more (see .storage/receipts/last-fail.log)"
        ));
    }
    out
}

fn extract_name(line: &str, next: &str) -> Option<String> {
    test_runner_name(line)
        .or_else(|| bun_or_exunit_name(line))
        .or_else(|| hkit_or_compiler_or_diff_name(line, next))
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
fn hkit_or_compiler_or_diff_name(line: &str, next: &str) -> Option<String> {
    let trimmed = line.trim();
    // hkit: trimmed line starts with `[HG-` or `[hkit HG-` -> whole trimmed line.
    if trimmed.starts_with("[HG-") || trimmed.starts_with("[hkit HG-") {
        return Some(trimmed.to_string());
    }
    // compiler: line starts with `error[`, or with `error: ` when the next
    // line points at a source location (` --> `); a bare `error: ` line is a
    // test runner's assertion header (bun) or a cargo summary, not a name.
    if line.starts_with("error[")
        || (line.starts_with("error: ") && next.trim_start().starts_with("--> "))
    {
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

/// Keys whose value is a secret in `key=value`, `key: value` or `key value`.
const SECRET_KEYS: [&str; 10] = [
    "token",
    "secret",
    "password",
    "passwd",
    "apikey",
    "api_key",
    "api-key",
    "access_key",
    "private_key",
    "authorization",
];
/// Prefixes of well-known credential formats.
const SECRET_PREFIXES: [&str; 12] = [
    "sk-",
    "ghp_",
    "gho_",
    "ghs_",
    "ghu_",
    "github_pat_",
    "glpat-",
    "xoxb-",
    "xoxp-",
    "xoxa-",
    "AKIA",
    "AIza",
];
const MASK: &str = "[masked]";

/// Mask secret-looking values in one line: values after a secret key or
/// `Bearer`, credentials with a known prefix, and long mixed-case tokens.
fn mask_secrets(line: &str) -> String {
    let words: Vec<&str> = line.split(' ').collect();
    let mut out: Vec<String> = Vec::with_capacity(words.len());
    let mut mask_next = false;
    for word in words {
        if mask_next && !word.is_empty() {
            let scheme = matches!(word.to_ascii_lowercase().as_str(), "bearer" | "basic");
            out.push(if scheme {
                word.to_string()
            } else {
                MASK.to_string()
            });
            mask_next = scheme;
            continue;
        }
        let bare = word.trim_matches(|c: char| !c.is_ascii_alphanumeric() && c != '_' && c != '-');
        let key = bare.to_ascii_lowercase();
        if key == "bearer" || (word.ends_with([':', '=']) && is_secret_key(&key)) {
            out.push(word.to_string());
            mask_next = true;
        } else if let Some(masked) = mask_key_value(word) {
            out.push(masked);
        } else if looks_like_credential(bare) {
            out.push(word.replace(bare, MASK));
        } else {
            out.push(mask_prefixed(word));
        }
    }
    out.join(" ")
}

fn is_secret_key(key: &str) -> bool {
    SECRET_KEYS.iter().any(|k| key.ends_with(k))
}

/// `key=value` or `key:value` in one word, with a secret key. A `::` path
/// separator (`secret::rotate`) is not a key.
fn mask_key_value(word: &str) -> Option<String> {
    let idx = word.find(['=', ':'])?;
    let (key, rest) = word.split_at(idx);
    let value = &rest[1..];
    if value.is_empty() || value.starts_with(':') || key.ends_with(':') {
        return None;
    }
    let key_bare = key.trim_start_matches(|c: char| !c.is_ascii_alphanumeric());
    is_secret_key(&key_bare.to_ascii_lowercase()).then(|| format!("{key}{}{MASK}", &rest[..1]))
}

/// Mask credentials with a known prefix anywhere in a word, when the prefix
/// starts the word or follows a non-alphanumeric char (`auth_with_ghp_...`).
fn mask_prefixed(word: &str) -> String {
    let is_cred = |c: char| c.is_ascii_alphanumeric() || c == '_' || c == '-';
    let mut out = String::with_capacity(word.len());
    let mut rest = word;
    let mut prev_alnum = false;
    while let Some(c) = rest.chars().next() {
        let hit = (!prev_alnum)
            .then(|| SECRET_PREFIXES.iter().find(|p| rest.starts_with(**p)))
            .flatten();
        if let Some(p) = hit {
            let run = rest.find(|c: char| !is_cred(c)).unwrap_or(rest.len());
            if run >= p.len() + 12 {
                out.push_str(MASK);
                rest = &rest[run..];
                prev_alnum = false;
                continue;
            }
        }
        out.push(c);
        prev_alnum = c.is_ascii_alphanumeric();
        rest = &rest[c.len_utf8()..];
    }
    out
}

fn looks_like_credential(token: &str) -> bool {
    token.len() >= 32
        && token
            .chars()
            .all(|c| c.is_ascii_alphanumeric() || "+/=_-".contains(c))
        && token.chars().any(|c| c.is_ascii_uppercase())
        && token.chars().any(|c| c.is_ascii_lowercase())
        && token.chars().any(|c| c.is_ascii_digit())
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{compute_canonical_receipt_hash, evaluate_stop_gate, EvidenceReceipt};

    fn names(raw: &str) -> Vec<String> {
        failing_checks(raw)
    }

    // AH-I002-S01:AC-1, one test per format; samples copied from real runs.
    #[test]
    fn failing_names_from_cargo() {
        let raw = "running 2 tests
test parser::tests::parses_empty ... ok
test parser::tests::rejects_bad_header ... FAILED

failures:

---- parser::tests::rejects_bad_header stdout ----
thread 'parser::tests::rejects_bad_header' panicked at src/parser.rs:42:9:
assertion `left == right` failed
  left: 1
 right: 2

failures:
    parser::tests::rejects_bad_header

test result: FAILED. 1 passed; 1 failed; 0 ignored; 0 measured; 0 filtered out; finished in 0.00s

error: test failed, to rerun pass `--lib`
";
        assert_eq!(names(raw), vec!["parser::tests::rejects_bad_header"]);
    }

    #[test]
    fn failing_names_from_pytest() {
        let raw = "============================= test session starts ==============================
collected 2 items

tests/test_math.py .F                                                    [100%]

=================================== FAILURES ===================================
_________________________________ test_divide __________________________________

    def test_divide():
>       assert divide(4, 2) == 3
E       assert 2.0 == 3

tests/test_math.py:9: AssertionError
=========================== short test summary info ============================
FAILED tests/test_math.py::test_divide - assert 2.0 == 3
========================= 1 failed, 1 passed in 0.03s ==========================
";
        assert_eq!(names(raw), vec!["FAILED tests/test_math.py::test_divide"]);
    }

    #[test]
    fn failing_names_from_exunit() {
        let raw = "Running ExUnit with seed: 1234, max_cases: 16

.

  1) test add/2 sums two numbers (MathTest)
     test/math_test.exs:8
     Assertion with == failed
     code:  assert Math.add(1, 1) == 3
     left:  2
     right: 3
     stacktrace:
       test/math_test.exs:9: (test)


Finished in 0.02 seconds (0.02s async, 0.00s sync)
2 tests, 1 failure
";
        assert_eq!(names(raw), vec!["test add/2 sums two numbers (MathTest)"]);
    }

    #[test]
    fn failing_names_from_bun() {
        let raw = "bun test v1.2.0 (b0c5a765)

a.test.ts:
(pass) planted green [0.08ms]
1 | import { test, expect } from \"bun:test\";
2 | test(\"planted red\", () => expect(1).toBe(2));
                                     ^
error: expect(received).toBe(expected)

Expected: 2
Received: 1

      at <anonymous> (a.test.ts:2:37)
(fail) planted red [0.31ms]

 1 pass
 1 fail
 2 expect() calls
Ran 2 tests across 1 file. [12.00ms]
";
        assert_eq!(names(raw), vec!["planted red"]);
    }

    #[test]
    fn failing_names_from_hkit() {
        let raw = "verdict=FAIL stacks=rust
ratchet complexity: ok (max 12 <= 15)
[HG-RATCHET-FILE-LINES] max_file_lines=763 exceeds budget 750 (hint: split the file)
[hkit HG-VERIFY-CHECK-FAILED] 'false' failed
";
        assert_eq!(
            names(raw),
            vec![
                "[HG-RATCHET-FILE-LINES] max_file_lines=763 exceeds budget 750 (hint: split the file)",
                "[hkit HG-VERIFY-CHECK-FAILED] 'false' failed",
            ]
        );
    }

    #[test]
    fn failing_names_from_compiler() {
        let raw = "   Compiling demo v0.1.0 (/tmp/demo)
warning: unused variable: `x`
 --> src/lib.rs:2:9
  |
error[E0308]: mismatched types
 --> src/lib.rs:5:5
  |
5 |     \"a\"
  |     ^^^ expected `u32`, found `&str`

error: cannot find macro `prnt` in this scope
 --> src/lib.rs:8:5

error: aborting due to 2 previous errors

error: could not compile `demo` (lib) due to 2 previous errors
";
        assert_eq!(
            names(raw),
            vec![
                "error[E0308]: mismatched types",
                "error: cannot find macro `prnt` in this scope",
            ]
        );
    }

    #[test]
    fn format_diff_lines_are_named() {
        assert_eq!(
            names("Diff in src/main.rs:10:\n ok line\n"),
            vec!["Diff in src/main.rs:10:"]
        );
    }

    #[test]
    fn bun_keeps_name_with_inner_brackets() {
        assert_eq!(
            names("(fail) parses [a] list [1.5ms]\n"),
            vec!["parses [a] list"]
        );
    }

    #[test]
    fn passing_line_is_never_returned() {
        let raw = "test unit::fine ... ok\ntest result: ok. 5 passed; 0 failed\n";
        assert!(names(raw).is_empty());
    }

    #[test]
    fn duplicates_are_removed_and_order_kept() {
        let raw = "FAILED a::b - x\nFAILED a::b - y\ntest c::d ... FAILED\nFAILED a::b - z\n";
        assert_eq!(names(raw), vec!["FAILED a::b", "c::d"]);
    }

    #[test]
    fn indented_captured_output_is_not_a_failing_check() {
        assert!(names("    ERROR something captured\n").is_empty());
        assert!(names("  error: captured\n --> src/a.rs:1:1\n").is_empty());
    }

    #[test]
    fn entries_are_cut_to_200_chars() {
        let out = names(&format!("FAILED {} - boom\n", "a".repeat(300)));
        assert_eq!(out.len(), 1);
        assert_eq!(out[0].chars().count(), 200);
    }

    #[test]
    fn more_than_100_entries_shows_summary() {
        let raw: String = (0..105).map(|i| format!("FAILED t{i} - x\n")).collect();
        let out = names(&raw);
        assert_eq!(out.len(), 100);
        assert_eq!(out[99], "+6 more (see .storage/receipts/last-fail.log)");
    }

    fn receipt(failing: Vec<String>) -> EvidenceReceipt {
        let mut r = EvidenceReceipt {
            receipt_id: "rcpt-1".into(),
            git_sha: "abc".into(),
            working_tree_hash: "blake3:tree".into(),
            receipt_hash: String::new(),
            verdict: "FAIL".into(),
            tests_run: 2,
            tests_passed: 1,
            tests_failed: 1,
            stacks_checked: vec![],
            layers_checked: vec![],
            ratchet_status: "FAIL".into(),
            timestamp_utc: "2026-12-23T00:00:00Z".into(),
            epoch_secs: 1000,
            command: "hkit verify".into(),
            summary: "verdict=FAIL, failed=1".into(),
            failing_checks: failing,
            features_profile: None,
        };
        r.receipt_hash = compute_canonical_receipt_hash(&r);
        r
    }

    // AH-I002-S01:AC-4
    #[test]
    fn receipt_without_failing_checks_is_accepted() -> Result<(), serde_json::Error> {
        let with = receipt(vec!["c::d".into()]);
        let without = receipt(vec![]);
        assert_eq!(
            with.receipt_hash, without.receipt_hash,
            "field is not hashed"
        );
        let mut json = serde_json::to_value(&with)?;
        let removed = json
            .as_object_mut()
            .and_then(|o| o.remove("failing_checks"));
        assert!(removed.is_some(), "the new field was serialized");
        let old: EvidenceReceipt = serde_json::from_value(json)?;
        assert!(old.failing_checks.is_empty());
        assert_eq!(compute_canonical_receipt_hash(&old), old.receipt_hash);
        let d = evaluate_stop_gate(Some(&old), "blake3:tree", 600, 1200);
        assert_eq!(
            d.rule_id, "HG-STOP-VERDICT-FAIL",
            "not a tamper deny: {}",
            d.reason
        );
        Ok(())
    }

    // AH-I002-S01:AC-5
    #[test]
    fn failing_names_mask_secrets() -> Result<(), serde_json::Error> {
        let planted = [
            // Split so the secret scanner does not flag this file.
            concat!("gh", "p_Ab12Cd34Ef56Gh78Ij90Kl12Mn34Op56Qr78"),
            concat!("sk", "-proj-Zx9Yw8Vu7Ts6Rq5Po4Nm3Lk2"),
            "hunter2-plain-value",
            "Qm9vYXJTZWNyZXRLZXkxMjM0NTY3ODkwQUJDREVG",
        ];
        let raw = format!(
            "test client::auth_with_{} ... FAILED
FAILED tests/test_api.py::test_call[{}] - assert 401 == 200
[HG-SECRET-ARGV] argv carries password={} (hint: use an env var)
(fail) sends header Authorization: Bearer {} [2.1ms]
",
            planted[0], planted[1], planted[2], planted[3]
        );
        let out = names(&raw);
        assert_eq!(out.len(), 4, "{out:?}");
        let r = receipt(out.clone());
        let stored = serde_json::to_string(&r)?;
        let stop = evaluate_stop_gate(Some(&r), "blake3:tree", 600, 1200).reason;
        for secret in planted {
            assert!(!stored.contains(secret), "receipt leaks {secret}: {stored}");
            assert!(
                !stop.contains(secret),
                "stop message leaks {secret}: {stop}"
            );
        }
        assert!(out.iter().all(|n| n.contains(MASK)), "{out:?}");
        assert!(stop.contains("tests/test_api.py::test_call"), "{stop}");
        Ok(())
    }
}
