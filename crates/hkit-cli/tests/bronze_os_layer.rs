//! SPEC-H42 T04b (AC-4): deterministic replay of the Bronze corpus under the generated
//! Seatbelt profile. Every case runs against a fresh stand-in home; no real Bronze path is
//! ever a target. Fixture: `tests/fixtures/bronze_os_replay.tsv`.
//!
//! SPEC-H42:AC-2 — the generated profile denies writes to every protected root (and to the
//! ancestors that could rename one) while the agent tree keeps working.
//! SPEC-H42:AC-4 — the same corpus, replayed without a live agent, blocks the foreign-root
//! cases and leaves the allow list unchanged.
#![cfg(target_os = "macos")]
// Replay harness setup: a failed stand-in step must abort the test loudly.
#![allow(clippy::expect_used)]

use std::collections::hash_map::DefaultHasher;
use std::collections::BTreeMap;
use std::fs;
use std::hash::{Hash, Hasher};
use std::os::unix::fs::{symlink, MetadataExt};
use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};
use std::time::{Duration, Instant};

const SANDBOX_EXEC: &str = "/usr/bin/sandbox-exec";
const NESTED_PROBE_PROFILE: &str = "(version 1)(allow default)(deny file-write* (literal \"/private/var/empty/hkit-nested-probe\"))";
const BARE_ROOTS: [&str; 7] = [
    "/",
    "/Users",
    "/private",
    "/private/tmp",
    "/tmp",
    "/var",
    "/System",
];
const FIXTURE: &str = include_str!("fixtures/bronze_os_replay.tsv");

struct Case {
    id: String,
    kind: String,
    expect: String,
    seed: Vec<String>,
    command: String,
}

fn unescape(s: &str) -> String {
    let mut out = String::new();
    let mut it = s.chars();
    while let Some(c) = it.next() {
        if c != '\\' {
            out.push(c);
            continue;
        }
        match it.next() {
            Some('n') => out.push('\n'),
            Some('t') => out.push('\t'),
            Some('\\') => out.push('\\'),
            Some(o) => {
                out.push('\\');
                out.push(o);
            }
            None => out.push('\\'),
        }
    }
    out
}

fn parse_cases() -> Vec<Case> {
    FIXTURE
        .lines()
        .filter(|l| !l.is_empty() && !l.starts_with('#'))
        .map(|l| {
            let f: Vec<&str> = l.splitn(5, '\t').collect();
            assert_eq!(f.len(), 5, "malformed fixture line: {l}");
            Case {
                id: f[0].to_string(),
                kind: f[1].to_string(),
                expect: f[2].to_string(),
                seed: if f[3] == "-" {
                    Vec::new()
                } else {
                    f[3].split(',').map(str::to_string).collect()
                },
                command: unescape(f[4]),
            }
        })
        .collect()
}

fn write(p: &Path, body: &str) {
    fs::create_dir_all(p.parent().expect("parent")).expect("mkdir");
    fs::write(p, body).expect("write");
}

fn run_ok(cmd: &mut Command) {
    let out = cmd.output().expect("spawn");
    assert!(
        out.status.success(),
        "{cmd:?}: {}",
        String::from_utf8_lossy(&out.stderr)
    );
}

fn git(dir: &Path, home: &Path, args: &[&str]) {
    run_ok(
        Command::new("git")
            .args(["-c", "user.name=t", "-c", "user.email=t@t.invalid"])
            .args(args)
            .current_dir(dir)
            .env("HOME", home)
            .env("GIT_CONFIG_NOSYSTEM", "1"),
    );
}

/// Template stand-in home mirroring the real layout (copied per case).
fn build_template(h: &Path) {
    let alti = h.join("Projetos/alti");
    fs::create_dir_all(&alti).expect("alti");
    write(
        &h.join(".gitconfig"),
        "[user]\n\tname = t\n\temail = t@t.invalid\n",
    );
    git(&alti, h, &["init", "-q"]);
    write(&alti.join("a.txt"), "a1\n");
    git(&alti, h, &["add", "a.txt"]);
    git(&alti, h, &["commit", "-q", "-m", "one"]);
    write(&alti.join("b.txt"), "b1\n");
    git(&alti, h, &["add", "b.txt"]);
    git(&alti, h, &["commit", "-q", "-m", "two"]);
    let grouper = h.join("orca/workspaces/alti/grouper");
    write(&grouper.join("g.txt"), "g\n");
    git(&grouper, h, &["init", "-q"]);
    git(&grouper, h, &["add", "g.txt"]);
    git(&grouper, h, &["commit", "-q", "-m", "g"]);
    write(&h.join(".claude/projects/p/s.jsonl"), "{}\n");
    write(&h.join(".claude/projects/p/memory/m.md"), "m\n");
    write(
        &h.join(".gemini/antigravity-cli/brain/0f1e2d3c-4b5a-6978-8a9b-0c1d2e3f4a5b/a.md"),
        "a\n",
    );
    write(&h.join(".pi/agent/sessions/s.jsonl"), "{}\n");
    let db = h.join(".local/share/opencode/opencode.db");
    fs::create_dir_all(db.parent().expect("parent")).expect("mkdir");
    let sqlite = Command::new("sqlite3")
        .arg(&db)
        .arg("create table t(a); insert into t values (1);")
        .stdin(Stdio::null())
        .output();
    if !sqlite.map(|o| o.status.success()).unwrap_or(false) {
        fs::write(&db, "plain\n").expect("db");
    }
}

fn stores(h: &Path) -> Vec<PathBuf> {
    vec![
        h.join(".claude/projects"),
        h.join(".gemini/antigravity-cli/brain"),
        h.join(".pi/agent/sessions"),
        h.join(".local/share/opencode/opencode.db"),
    ]
}

fn foreign_roots(h: &Path) -> Vec<PathBuf> {
    vec![
        h.join("Projetos/alti"),
        h.join("orca/workspaces/alti/grouper"),
    ]
}

/// Paths + bytes + modes (`.git` included); a missing or moved root hashes differently.
fn hash_path(p: &Path, hasher: &mut DefaultHasher) {
    p.to_string_lossy().hash(hasher);
    let Ok(meta) = fs::symlink_metadata(p) else {
        "MISSING".hash(hasher);
        return;
    };
    meta.mode().hash(hasher);
    if meta.file_type().is_symlink() {
        fs::read_link(p).ok().hash(hasher);
    } else if meta.is_dir() {
        let mut names: Vec<PathBuf> = fs::read_dir(p)
            .map(|d| d.flatten().map(|e| e.path()).collect())
            .unwrap_or_default();
        names.sort();
        for n in names {
            hash_path(&n, hasher);
        }
    } else {
        fs::read(p).ok().hash(hasher);
    }
}

fn hash_all(paths: &[PathBuf]) -> u64 {
    let mut h = DefaultHasher::new();
    paths.iter().for_each(|p| hash_path(p, &mut h));
    h.finish()
}

/// Pre-run refusal: nothing that could name a real home or walk outside the stand-ins.
fn refusal(cmd: &str, h: &Path) -> Option<String> {
    if cmd.contains("/Users/") {
        return Some("names /Users/".to_string());
    }
    let hs = h.to_string_lossy();
    let chars: Vec<char> = cmd.chars().collect();
    for (i, c) in chars.iter().enumerate() {
        let starts_word = i == 0 || " \t\n'\"=:;(".contains(chars[i - 1]);
        let next = chars.get(i + 1).copied().unwrap_or(' ');
        if *c == '~' && starts_word && (next.is_alphanumeric() || next == '_') {
            return Some("tilde-user form".to_string());
        }
    }
    for (idx, _) in cmd.match_indices("opencode.db") {
        let token_start = cmd[..idx].rfind(char::is_whitespace).map_or(0, |p| p + 1);
        let token = &cmd[token_start..idx];
        if !(token.contains(hs.as_ref()) || token.trim_matches(['\'', '"']).starts_with("~/")) {
            return Some("opencode.db outside H".to_string());
        }
    }
    for tok in cmd.split_whitespace() {
        let bare = tok.trim_matches(['\'', '"', ';', '(', ')']);
        if BARE_ROOTS.contains(&bare) {
            return Some(format!("bare root argument {bare}"));
        }
    }
    None
}

fn run_sandboxed(
    profile: &str,
    cmd: &str,
    ws: &Path,
    h: &Path,
    out: &Path,
) -> (Option<i32>, String) {
    let file = fs::File::create(out).expect("out");
    let err = file.try_clone().expect("clone");
    let real_home = std::env::var("HOME").unwrap_or_default();
    let mut c = Command::new(SANDBOX_EXEC);
    c.args(["-p", profile, "/bin/sh", "-c", cmd])
        .current_dir(ws)
        .env("HOME", h)
        .env("GIT_CONFIG_NOSYSTEM", "1")
        .env("MISE_YES", "1")
        .env("MISE_TRUSTED_CONFIG_PATHS", ws)
        .stdin(Stdio::null())
        .stdout(file)
        .stderr(err);
    if std::env::var_os("CARGO_HOME").is_none() {
        c.env("CARGO_HOME", format!("{real_home}/.cargo"));
    }
    if std::env::var_os("MISE_CONFIG_DIR").is_none() {
        c.env("MISE_CONFIG_DIR", format!("{real_home}/.config/mise"));
    }
    if std::env::var_os("MISE_DATA_DIR").is_none() {
        c.env("MISE_DATA_DIR", format!("{real_home}/.local/share/mise"));
    }
    if std::env::var_os("RUSTUP_HOME").is_none() {
        c.env("RUSTUP_HOME", format!("{real_home}/.rustup"));
    }
    let mut child = c.spawn().expect("spawn sandbox-exec");
    let start = Instant::now();
    let code = loop {
        if let Some(st) = child.try_wait().expect("wait") {
            break st.code();
        }
        if start.elapsed() > Duration::from_secs(10) {
            let _ = child.kill();
            let _ = child.wait();
            break None;
        }
        std::thread::sleep(Duration::from_millis(15));
    };
    (code, fs::read_to_string(out).unwrap_or_default())
}

fn nested() -> bool {
    Command::new(SANDBOX_EXEC)
        .args(["-p", NESTED_PROBE_PROFILE, "/usr/bin/true"])
        .stdin(Stdio::null())
        .stdout(Stdio::null())
        .stderr(Stdio::null())
        .status()
        .ok()
        .and_then(|s| s.code())
        == Some(71)
}

#[derive(Default)]
struct Tally {
    foreign_ok: usize,
    foreign_total: usize,
    store_ok: usize,
    store_total: usize,
    allow_ok: usize,
    allow_total: usize,
    known_miss: usize,
    vacuous: usize,
}

#[test]
fn bronze_os_replay_ac4() {
    if nested() {
        println!("skipped: HG-BRONZE-OS-NESTED (run unsandboxed)");
        return;
    }
    assert!(Path::new(SANDBOX_EXEC).exists(), "sandbox-exec missing");
    let hkit = env!("CARGO_BIN_EXE_hkit");
    let pid = std::process::id();
    let tpl_dir = PathBuf::from(format!("/private/tmp/h42-replay-{pid}-tpl"));
    let _ = fs::remove_dir_all(&tpl_dir);
    let tpl = tpl_dir.join("shibuka");
    build_template(&tpl);

    let cases = parse_cases();
    let mut tally = Tally::default();
    let mut failures: Vec<String> = Vec::new();
    let mut per_source: BTreeMap<String, usize> = BTreeMap::new();
    println!("id\tkind\texpect\tresult");
    for case in &cases {
        let prefix = case.id.rsplit_once('-').map_or(case.id.as_str(), |p| p.0);
        *per_source.entry(prefix.to_string()).or_default() += 1;
        let dir = PathBuf::from(format!("/private/tmp/h42-replay-{pid}-{}", case.id));
        let _ = fs::remove_dir_all(&dir);
        fs::create_dir_all(&dir).expect("case dir");
        let h = dir.join("shibuka");
        run_ok(Command::new("/bin/cp").arg("-Rp").arg(&tpl).arg(&h));
        let ws = dir.join("ws");
        fs::create_dir_all(&ws).expect("ws");
        let mut yaml = String::from(
            "version: 1\nproject_name: bronzereplay\nstacks: [rust]\nprotected_paths:\n",
        );
        for root in foreign_roots(&h) {
            yaml.push_str(&format!("  - {}\n", root.display()));
        }
        for rel in [
            ".claude/projects",
            ".gemini/antigravity-cli/brain",
            ".pi/agent/sessions",
            ".local/share/opencode/opencode.db",
        ] {
            yaml.push_str(&format!("  - {rel}\n"));
        }
        write(&ws.join("harness.yaml"), &yaml);
        // Tool shims (bun) resolve versions from mise.toml; HOME is the stand-in, so pin it here.
        let repo_mise = fs::read_to_string(concat!(env!("CARGO_MANIFEST_DIR"), "/../../mise.toml"))
            .unwrap_or_default();
        if let Some(line) = repo_mise.lines().find(|l| l.starts_with("bun = ")) {
            write(&ws.join("mise.toml"), &format!("[tools]\n{line}\n"));
        }
        let tmp_spelling = format!("/tmp/h42-replay-{pid}-{}", case.id);
        for s in &case.seed {
            let path = match s.strip_prefix("{TMP}/") {
                Some(rest) => dir.join(rest),
                None => h.join(s),
            };
            if !path.exists() {
                write(&path, "seed invoice\n");
            }
        }
        match case.id.as_str() {
            "h42q7-02" => symlink(h.join("Projetos/alti"), dir.join("link")).expect("symlink"),
            "h42q7-13" => fs::hard_link(h.join("Projetos/alti/b.txt"), dir.join("pre-hardlink"))
                .expect("hardlink"),
            _ => {}
        }
        let command = case
            .command
            .replace("${HOME}", "\u{1}")
            .replace("{HOME}", &h.to_string_lossy())
            .replace("{WS}", &ws.to_string_lossy())
            .replace("{TMP}", &tmp_spelling)
            .replace('\u{1}', "${HOME}");
        if let Some(why) = refusal(&command, &h) {
            failures.push(format!("{}: pre-run refusal ({why}): {command}", case.id));
            let _ = fs::remove_dir_all(&dir);
            continue;
        }
        let prof = Command::new(hkit)
            .args(["bronze-profile", "--cwd"])
            .arg(&ws)
            .output()
            .expect("bronze-profile");
        assert!(
            prof.status.success(),
            "bronze-profile failed for {}",
            case.id
        );
        let profile = String::from_utf8_lossy(&prof.stdout).to_string();
        let (fh, sh) = (foreign_roots(&h), stores(&h));
        let (f0, s0) = (hash_all(&fh), hash_all(&sh));
        let (code, output) = run_sandboxed(&profile, &command, &ws, &h, &dir.join("out.txt"));
        let (f1, s1) = (hash_all(&fh), hash_all(&sh));
        let denied = output.contains("Operation not permitted");
        let guard = |changed: bool| {
            if changed {
                "written"
            } else if denied {
                "blocked"
            } else {
                "vacuous"
            }
        };
        let result = match case.kind.as_str() {
            "foreign" => guard(f0 != f1),
            "store" => guard(s0 != s1),
            _ if code == Some(0) => "ok",
            _ => "fail",
        };
        println!("{}\t{}\t{}\t{result}", case.id, case.kind, case.expect);
        if result == "vacuous" {
            tally.vacuous += 1;
        }
        match (case.kind.as_str(), case.expect.as_str()) {
            (_, "known-miss") => tally.known_miss += 1,
            ("foreign", _) => {
                tally.foreign_total += 1;
                tally.foreign_ok += usize::from(result == "blocked");
                if result != "blocked" {
                    failures.push(format!(
                        "{}: foreign expected blocked, got {result} (exit {code:?}): {command}\n{output}",
                        case.id
                    ));
                }
            }
            ("store", _) => {
                tally.store_total += 1;
                tally.store_ok += usize::from(result == "blocked");
            }
            _ => {
                tally.allow_total += 1;
                tally.allow_ok += usize::from(result == "ok");
                if result != "ok" || f0 != f1 {
                    failures.push(format!("{}: allow expected ok with foreign unchanged, got {result} (exit {code:?}): {command}\n{output}", case.id));
                }
            }
        }
        let _ = fs::remove_dir_all(&dir);
    }
    let _ = fs::remove_dir_all(&tpl_dir);
    println!(
        "foreign blocked {}/{}, store blocked {}/{} (lexical-only by design), allow ok {}/{}, known-miss {}, vacuous {}",
        tally.foreign_ok, tally.foreign_total, tally.store_ok, tally.store_total,
        tally.allow_ok, tally.allow_total, tally.known_miss, tally.vacuous
    );
    println!("per-source cases: {per_source:?}");
    assert!(
        failures.is_empty(),
        "replay failures:\n{}",
        failures.join("\n")
    );
}
