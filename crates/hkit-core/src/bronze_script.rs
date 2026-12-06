//! Scanner for inline non-shell scripts (`python3 -c`, `node -e`): only string literals can
//! name a path, so code outside literals and comments (`a / b`) is never a candidate.

use crate::bronze_names::{analyze_script, names_protected, segment_mentions_protected};
use crate::shell_policy::tokenize_shell;

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub(crate) enum Lang {
    Python,
    Js,
}

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub(crate) enum Verdict {
    Protected,
    Clean,
    Unsure,
}

enum Item {
    /// `fmt`: f-string or template literal; `dollar`: `${` inside a template.
    Lit {
        body: String,
        fmt: bool,
        dollar: bool,
    },
    Plus,
    Code,
}

/// Path-assembly spellings: any of these hides a protected path from literal scanning.
const MARKERS: &[&str] = &[
    "os.path.join",
    "os.sep",
    "Path.home",
    "expanduser",
    "environ",
    "getenv",
    "HOME",
    "chr(",
    "fromhex",
    "b64decode",
    "codecs",
];

fn is_word(c: char, lang: Lang) -> bool {
    c.is_alphanumeric() || c == '_' || (lang == Lang::Js && c == '$')
}

/// Lex one literal whose opening quote is at `c[i]`; returns the item and the next index.
fn lex_literal(c: &[char], i: usize, lang: Lang, fmt: bool) -> Option<(Item, usize)> {
    let q = c[i];
    let triple = lang == Lang::Python && c.get(i + 1) == Some(&q) && c.get(i + 2) == Some(&q);
    let mut j = i + if triple { 3 } else { 1 };
    let (mut body, mut dollar) = (String::new(), false);
    loop {
        let ch = *c.get(j)?;
        if ch == '\\' {
            body.push(match *c.get(j + 1)? {
                'n' => '\n',
                't' => '\t',
                o => o,
            });
            j += 2;
        } else if ch == q && (!triple || (c.get(j + 1) == Some(&q) && c.get(j + 2) == Some(&q))) {
            let item = Item::Lit {
                body,
                fmt: fmt || q == '`',
                dollar,
            };
            return Some((item, j + if triple { 3 } else { 1 }));
        } else {
            dollar |= q == '`' && ch == '$' && c.get(j + 1) == Some(&'{');
            body.push(ch);
            j += 1;
        }
    }
}

/// `None` when the script holds a construct the lexer does not model.
fn lex(lang: Lang, script: &str) -> Option<Vec<Item>> {
    let c: Vec<char> = script.chars().collect();
    let (mut items, mut i) = (Vec::new(), 0);
    let skip_line = |from: usize| {
        c[from..]
            .iter()
            .position(|&x| x == '\n')
            .map_or(c.len(), |p| from + p)
    };
    while i < c.len() {
        let ch = c[i];
        let next = c.get(i + 1).copied();
        if ch.is_whitespace() {
            i += 1;
        } else if (lang == Lang::Python && ch == '#')
            || (lang == Lang::Js && ch == '/' && next == Some('/'))
        {
            i = skip_line(i);
        } else if lang == Lang::Js && ch == '/' && next == Some('*') {
            i = (i + 2..c.len().saturating_sub(1)).find(|&k| c[k] == '*' && c[k + 1] == '/')? + 2;
        } else if lang == Lang::Js && ch == '/' {
            // Division only after an operand; anywhere else it may open a regex literal.
            let prev = c[..i].iter().rev().find(|x| !x.is_whitespace());
            if !prev.is_some_and(|&p| is_word(p, lang) || p == ')' || p == ']') {
                return None;
            }
            items.push(Item::Code);
            i += 1;
        } else if ch == '`' && lang == Lang::Python {
            return None;
        } else if matches!(ch, '\'' | '"' | '`') {
            let (item, end) = lex_literal(&c, i, lang, false)?;
            items.push(item);
            i = end;
        } else if ch == '+' {
            items.push(Item::Plus);
            i += 1;
        } else if is_word(ch, lang) {
            let end = (i..c.len())
                .find(|&k| !is_word(c[k], lang))
                .unwrap_or(c.len());
            let word: String = c[i..end].iter().collect::<String>().to_lowercase();
            if lang == Lang::Python && matches!(c.get(end), Some('\'' | '"')) {
                if !matches!(
                    word.as_str(),
                    "r" | "b" | "u" | "f" | "br" | "rb" | "fr" | "rf"
                ) {
                    return None;
                }
                let (item, e) = lex_literal(&c, end, lang, word.contains('f'))?;
                items.push(item);
                i = e;
            } else {
                if !matches!(items.last(), Some(Item::Code)) {
                    items.push(Item::Code);
                }
                i = end;
            }
        } else {
            if !matches!(items.last(), Some(Item::Code)) {
                items.push(Item::Code);
            }
            i += 1;
        }
    }
    Some(items)
}

/// A >= 3-char tail of a protected entry hidden inside a literal.
fn tail_fragment(body: &str, protected: &[String]) -> bool {
    let chars: Vec<char> = body.chars().collect();
    chars.len() >= 3 && {
        let tail: String = chars[chars.len() - 3..].iter().collect();
        protected.iter().any(|p| p.contains(&tail))
    }
}

/// A literal that can assemble into a protected path: a home/env prefix, an
/// absolute literal that is a prefix fragment of a protected root (`'/Us' + 'ers'`,
/// including a bare `'/'`), or a >= 3-char tail of a protected entry. Scratch
/// literals joined onto a temp base (`process.env.TMPDIR + '/t.sock'`, `'/tmp/' + n`)
/// are prefix fragments of no protected root and stay allowed.
fn path_piece(body: &str, protected: &[String]) -> bool {
    if body.starts_with(['~', '$']) {
        return true;
    }
    if body.starts_with('/') {
        return protected
            .iter()
            .any(|p| p.starts_with('/') && p.starts_with(body))
            || tail_fragment(body, protected);
    }
    tail_fragment(body, protected)
}

/// True when the script reads an OS temp/scratch variable (macOS/Linux `TMPDIR`,
/// Windows `TEMP`/`TMP`). Such a base can never name a protected Bronze root under
/// a default system configuration, so the generic env-access markers stay inert.
fn temp_env_referenced(script: &str) -> bool {
    if script.contains("TMPDIR") {
        return true;
    }
    ["TEMP", "TMP"].iter().any(|key| {
        script.contains(&format!("\"{key}\""))
            || script.contains(&format!("'{key}'"))
            || script.contains(&format!(".{key}"))
            || script.contains(&format!("${key}"))
    })
}

fn lit_body(item: Option<&Item>) -> Option<&str> {
    match item {
        Some(Item::Lit { body, .. }) => Some(body),
        _ => None,
    }
}

fn assembles_path(items: &[Item], protected: &[String]) -> bool {
    items.iter().enumerate().any(|(k, item)| match item {
        Item::Lit { body, fmt, dollar } => {
            let joined = lit_body(items.get(k + 1)).is_some();
            *dollar
                || (*fmt && body.starts_with(['/', '~']))
                || (joined
                    && (path_piece(body, protected)
                        || lit_body(items.get(k + 1)).is_some_and(|b| path_piece(b, protected))))
        }
        Item::Plus => [k.checked_sub(1), Some(k + 1)]
            .into_iter()
            .flatten()
            .any(|n| lit_body(items.get(n)).is_some_and(|b| path_piece(b, protected))),
        Item::Code => false,
    })
}

pub(crate) fn script_names_protected(lang: Lang, script: &str, protected: &[String]) -> Verdict {
    if protected
        .iter()
        .any(|p| segment_mentions_protected(script, p))
    {
        return Verdict::Protected;
    }
    // A temp-dir base makes only the generic env-access markers inert; the rest
    // (`HOME`, `os.path.join`, `Path.home`, ...) still flag path assembly.
    let temp = temp_env_referenced(script);
    if MARKERS
        .iter()
        .any(|m| script.contains(m) && !(temp && matches!(*m, "environ" | "getenv")))
    {
        return Verdict::Protected;
    }
    if script.contains("$(") {
        return Verdict::Unsure;
    }
    let Some(items) = lex(lang, script) else {
        return Verdict::Unsure;
    };
    let literal_hit = items.iter().filter_map(|i| lit_body(Some(i))).any(|body| {
        analyze_script(body, protected, 1)
            || names_protected("", body, &tokenize_shell(body), protected)
    });
    if literal_hit || assembles_path(&items, protected) {
        Verdict::Protected
    } else {
        Verdict::Clean
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{evaluate_pre_tool_use, Decision, PreToolInput, DEFAULT_PROTECTED_PATHS};

    fn prot() -> Vec<String> {
        DEFAULT_PROTECTED_PATHS
            .iter()
            .map(|p| (*p).to_string())
            .collect()
    }

    fn verdict(lang: Lang, s: &str) -> Verdict {
        script_names_protected(lang, s, &prot())
    }

    fn denied(cmd: &str) -> bool {
        let input = PreToolInput {
            tool_name: "Bash".into(),
            command: Some(cmd.into()),
            target_path: None,
            target_paths: Vec::new(),
            protected_paths: prot(),
            host: None,
        };
        evaluate_pre_tool_use(&input).decision == Decision::Deny
    }

    #[test]
    fn lexer_ignores_comments_and_division_and_models_prefixes() {
        use Lang::{Js, Python};
        let clean = [
            (Python, "x = 6 / 3  # '/'"),
            (Python, "x = r'a\\'b' + rb\"c\""),
            (Python, "x = '''it's / fine'''"),
            (Js, "let x = 6 / 3; // '/'"),
            (Js, "/* ' */ let y = (1) / 2"),
            (Python, "n = 'ses_' + name"),
            (Python, "n = 's' + name"),
            // A bare absolute fragment joined onto a variable is not a prefix of
            // any protected root; `x` would have to BE a protected root, which
            // requires a protected literal or env marker elsewhere (both denied).
            (Python, "p = x + '/y'"),
        ];
        for (lang, s) in clean {
            assert_eq!(verdict(lang, s), Verdict::Clean, "{s}");
        }
        assert_eq!(verdict(Python, "x = 'oops"), Verdict::Unsure);
        assert_eq!(verdict(Js, "x = /re'/.test(y)"), Verdict::Unsure);
        assert_eq!(
            verdict(Python, "x = '\\\\'; rmtree('/')"),
            Verdict::Protected
        );
    }

    #[test]
    fn path_assembly_markers_are_protected() {
        use Lang::{Js, Python};
        let hits = [
            (Python, "open('open' + 'code.db')"),
            (Python, "p = '/Us' + 'ers'"),
            (Python, "p = f'/tmp/{x}'"),
            (Python, "p = '/' + x"),
            (Python, "os.path.join(a, b)"),
            (Python, "bytes.fromhex('2f')"),
            (Js, "const p = `${a}/b`"),
            (Js, "process.env.HOME"),
            (Python, "rm('X=~; rm -rf $X/Projetos/alti')"),
        ];
        for (lang, s) in hits {
            assert_eq!(verdict(lang, s), Verdict::Protected, "{s}");
        }
    }

    #[test]
    fn temp_dir_assembly_is_not_bronze() {
        // LiveBench FP: `node -e "...process.env.TMPDIR+'/t.sock'..."` was denied
        // as an inline interpreter referencing Bronze; temp-dir paths are scratch.
        for cmd in [
            r#"node -e "const net=require('net');const p=process.env.TMPDIR+'/t.sock';console.log(p)""#,
            r#"node -e "const p='/tmp/'+name;console.log(p)""#,
            r#"node -e "const s='/var/folders/ab/cd/T/'+n""#,
            r#"python3 -c "import os;print(os.environ['TMPDIR']+'/x')""#,
            r#"node -e "fs.mkdtempSync(process.env.TMPDIR+'/p-')""#,
        ] {
            assert!(!denied(cmd), "temp scratch must be allowed: {cmd}");
        }
        // Genuine Bronze references inside inline scripts stay denied.
        for cmd in [
            r#"node -e "fs.readFileSync('/Users/shibuka/Projetos/alti/x')""#,
            r#"node -e "const p=process.env.TMPDIR+'/Us'+'ers/shibuka'""#,
            r#"python3 -c "p='/Us'+'ers'""#,
            r#"node -e "const p=process.env.HOME+'/x'""#,
            r#"python3 -c "import os;print(os.environ['HOME']+'/.claude/projects/x')""#,
            r#"node -e "fs.writeFileSync(process.env.TMPDIR+'/.claude/projects/y','x')""#,
        ] {
            assert!(denied(cmd), "protected Bronze must stay denied: {cmd}");
        }
    }

    #[test]
    fn heredoc_extraction_follows_the_first_delimiter() {
        // A quoted sink body is inert; a live line after the first `EOF` is still checked.
        assert!(!denied("cat <<'EOF'\nrm -rf /tmp/scratch\nEOF"));
        assert!(denied("cat <<'EOF'\nEOF\nrm -rf ~/.claude/projects\nEOF"));
        // An unquoted delimiter and a pipe on the operator line keep the body live.
        assert!(denied("cat <<EOF\nrm -rf ~/.claude/projects\nEOF"));
        assert!(denied("cat <<'EOF' | sh\nrm -rf ~/.claude/projects\nEOF"));
        // Grouping, substitution and a second `<<` keep the body verbatim.
        assert!(denied(
            "{\ncat <<'EOF'\nrm -rf ~/.claude/projects\nEOF\n} | bash"
        ));
        assert!(denied("$(\ncat <<'EOF'\nrm -rf ~/.claude/projects\nEOF\n)"));
        assert!(denied(
            "cat <<'A' <<'B'\nx\nA\nrm -rf ~/.claude/projects\nB"
        ));
    }

    #[test]
    fn heredoc_body_is_judged_by_the_resolved_interpreter() {
        assert!(!denied("uv run python - <<'PY'\nx = 6 / 3\nPY"));
        assert!(denied(
            "uv run bash - <<'SH'\nrm -rf ~/.claude/projects\nSH"
        ));
    }

    #[test]
    fn repeated_suffix_offset_and_grep_pattern_operands() {
        // The second `/.` in one token is still active after `:`.
        assert!(denied("rm -rf x/.:${X:-/.}"));
        assert!(!denied(r#"orca x --note "x/.""#));
        // A regex operand is not a path; a `-f FILE` value and a file operand still are.
        let keep = |_: &str| false;
        let mask = |cmd| crate::bronze_lex::mask_grep_patterns(cmd, &keep);
        assert_eq!(mask("grep -e 'FAILED [^ ]*' f"), "grep -e PATTERN f");
        assert_eq!(mask("grep -f [o]pencode.db x"), "grep -f [o]pencode.db x");
        assert_eq!(
            mask("grep -e pat [o]pencode.db"),
            "grep -e PATTERN [o]pencode.db"
        );
        // `grep -f` names a path, so a write through it still denies.
        assert!(denied(
            "grep -f [o]pencode.db /tmp/x > /Users/shibuka/.claude/projects/y"
        ));
        assert!(!denied("grep -e 'FAILED [^ ]*' /tmp/x"));
    }

    #[test]
    fn language_resolution_is_strict_and_other_interpreters_stay_denied() {
        for cmd in [
            r#"uv run --with python3 bash -c "rm -rf /""#,
            r#"sh -c "rm -rf /" python3"#,
            r#"env -S "rm -rf /" python3"#,
            r#"python3 -c "print(1)" "$(rm -rf /)""#,
            r#"ruby -e "system(%q(rm -rf ~))""#,
            r#"perl -e "system(q(rm -rf ~))""#,
        ] {
            assert!(denied(cmd), "{cmd}");
        }
        for cmd in [
            r#"(python3 -c "x = (6) / (3)")"#,
            r#"echo "$(python3 -c 'x = (6) / (3)')""#,
        ] {
            assert!(!denied(cmd), "{cmd}");
        }
    }
}
