//! Shared filesystem / process helpers plus the project Gold-directory resolver.
#![forbid(unsafe_code)]
#![deny(clippy::unwrap_used, clippy::expect_used, clippy::panic)]
use serde_json::{json, Value};
use std::env;
use std::fs;
use std::io::Read;
use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};
use std::sync::mpsc;
use std::thread;
use std::time::{Duration, Instant, SystemTime, UNIX_EPOCH};

/// Resolve the project-specific Gold directory under `.storage/medallion/projects/`.
///
/// Reads `project_name:` from `harness.yaml` via a line scan, sanitizes it to
/// `[A-Za-z0-9._-]` (other chars become `-`), and returns
/// `<repo>/.storage/medallion/projects/<safe>/gold` when that directory exists,
/// otherwise the legacy `<repo>/.storage/medallion/gold`.
/// Find the nearest ancestor that owns a `.harness/` directory, stopping at the git root.
fn find_harness_root(start: &Path) -> Option<PathBuf> {
    let mut cur = Some(start);
    while let Some(dir) = cur {
        if dir.join(".harness").is_dir() {
            return Some(dir.to_path_buf());
        }
        if dir.join(".git").exists() {
            break;
        }
        cur = dir.parent();
    }
    None
}

/// Resolve the active harness config and, when it is a per-app config, the
/// root `.harness/config.yaml` it must be merged over.
fn resolve_harness_config(repo: &Path) -> Option<(Option<PathBuf>, PathBuf)> {
    let start = canonical_repo(repo);
    if let Some(root) = find_harness_root(&start) {
        let harness = root.join(".harness");
        let root_cfg = harness.join("config.yaml");
        let root_cfg = root_cfg.is_file().then_some(root_cfg);
        if start != root {
            if let Ok(rel) = start.strip_prefix(&root) {
                let rel_cfg = harness.join(rel).join("config.yaml");
                if rel_cfg.is_file() {
                    return Some((root_cfg, rel_cfg));
                }
                if let Some(first) = rel.components().next() {
                    let first_cfg = harness.join(first.as_os_str()).join("config.yaml");
                    if first_cfg.is_file() {
                        return Some((root_cfg, first_cfg));
                    }
                }
            }
            if let Some(name) = start.file_name() {
                let name_cfg = harness.join(name).join("config.yaml");
                if name_cfg.is_file() {
                    return Some((root_cfg, name_cfg));
                }
            }
        }
        if let Some(root_cfg) = root_cfg {
            return Some((None, root_cfg));
        }
    }
    let legacy = start.join("harness.yaml");
    legacy.is_file().then_some((None, legacy))
}

/// Resolve the active harness config for `repo`.
///
/// Precedence: `.harness/<relative-app-path>/config.yaml`,
/// `.harness/<first-path-segment>/config.yaml`, `.harness/<basename>/config.yaml`,
/// then `.harness/config.yaml`; legacy `harness.yaml` is the fallback when no
/// `.harness/` root exists.
/// Append `line` plus a newline to `path` in one write, creating parent
/// folders; false when the file cannot be opened or written.
pub(crate) fn append_line(path: &Path, line: &str) -> bool {
    use std::io::Write;
    if let Some(parent) = path.parent() {
        let _ = fs::create_dir_all(parent);
    }
    let Ok(mut file) = fs::OpenOptions::new().create(true).append(true).open(path) else {
        return false;
    };
    file.write_all(format!("{line}\n").as_bytes()).is_ok()
}

pub(crate) fn harness_config_path(repo: &Path) -> Option<PathBuf> {
    resolve_harness_config(repo).map(|(_, active)| active)
}

/// Resolve the active harness config plus the root `.harness/config.yaml` when
/// the active config is a per-app config that must be merged over it.
pub(crate) fn harness_config_paths(repo: &Path) -> Option<(Option<PathBuf>, PathBuf)> {
    resolve_harness_config(repo)
}

/// Read the raw `project_name:` value from the active harness config (line scan).
pub(crate) fn project_name(repo: &Path) -> String {
    let raw = harness_config_path(repo)
        .and_then(|path| fs::read_to_string(path).ok())
        .unwrap_or_default();
    raw.lines()
        .find_map(|line| {
            let rest = line.trim_start().strip_prefix("project_name:")?;
            let value = rest
                .split('#')
                .next()
                .unwrap_or(rest)
                .trim()
                .trim_matches(['"', '\'']);
            if value.is_empty() {
                None
            } else {
                Some(value.to_string())
            }
        })
        .unwrap_or_default()
}

pub(crate) fn gold_dir(repo: &Path) -> PathBuf {
    let fallback = repo.join(".storage/medallion/gold");
    let project = project_name(repo);
    if project.is_empty() {
        return fallback;
    }
    let safe: String = project
        .chars()
        .map(|c| {
            if c.is_ascii_alphanumeric() || matches!(c, '.' | '_' | '-') {
                c
            } else {
                '-'
            }
        })
        .collect();
    let project_gold = repo
        .join(".storage/medallion/projects")
        .join(safe)
        .join("gold");
    if project_gold.is_dir() {
        project_gold
    } else {
        fallback
    }
}

pub(crate) fn canonical_repo(repo: &Path) -> PathBuf {
    fs::canonicalize(repo).unwrap_or_else(|_| repo.to_path_buf())
}

/// Resolve the `data-ml` project directory (one containing `pyproject.toml`).
///
/// Priority: `<repo>/data-ml`, then `HKIT_DATA_ML_DIR`. An explicit override
/// without `pyproject.toml` is authoritative and resolves to `None`; no
/// compile-time path is consulted, so an installed binary stays portable.
pub(crate) fn data_ml_dir(repo: &Path) -> Option<PathBuf> {
    let local = repo.join("data-ml");
    if local.join("pyproject.toml").is_file() {
        return Some(local);
    }
    if let Some(dir) = env::var_os("HKIT_DATA_ML_DIR") {
        let dir = PathBuf::from(dir);
        return dir.join("pyproject.toml").is_file().then_some(dir);
    }
    None
}

/// Resolve a Python tool installed next to `hkit`, else on PATH.
pub(crate) fn installed_py_tool(bin: &str) -> Option<PathBuf> {
    let sibling = std::env::current_exe()
        .ok()
        .and_then(|exe| exe.parent().map(|dir| dir.join(bin)))
        .filter(|path| path.is_file());
    sibling.or_else(|| crate::find_in_path(bin))
}

/// Truncate `s` to `max` bytes at a UTF-8 boundary, then append `suffix` if truncated.
pub(crate) fn truncate_utf8(mut s: String, max: usize, suffix: &str) -> String {
    if s.len() <= max {
        return s;
    }
    s.truncate(max);
    while !s.is_char_boundary(s.len()) {
        s.pop();
    }
    s.push_str(suffix);
    s
}

/// Read and parse a Gold JSON projection from `gold_dir(repo)/filename`.
pub(crate) fn read_gold_json(repo: &Path, filename: &str) -> Option<Value> {
    let raw = fs::read_to_string(gold_dir(repo).join(filename)).ok()?;
    serde_json::from_str(&raw).ok()
}

pub(crate) fn collect_changed_paths(repo: &Path) -> Vec<String> {
    let mut out = Vec::new();
    let (ok_status, status) = run_cmd_in(repo, "git", &["status", "--porcelain"]);
    if ok_status {
        for line in status.lines() {
            if line.len() > 3 {
                out.push(line[3..].trim().to_string());
            }
        }
    }
    let (ok_diff, diff_names) = run_cmd_in(repo, "git", &["diff", "--name-only", "HEAD"]);
    if ok_diff {
        for line in diff_names.lines() {
            let trimmed = line.trim();
            if !trimmed.is_empty() {
                out.push(trimmed.to_string());
            }
        }
    }
    out.sort();
    out.dedup();
    out
}

pub(crate) fn collect_repo_source_files(repo: &Path) -> Vec<PathBuf> {
    let mut out = Vec::new();
    let mut stack = vec![repo.to_path_buf()];
    while let Some(dir) = stack.pop() {
        let Ok(entries) = fs::read_dir(&dir) else {
            continue;
        };
        for entry in entries.flatten() {
            let p = entry.path();
            let name = entry.file_name();
            let n = name.to_string_lossy();
            if p.is_dir() {
                if !matches!(
                    n.as_ref(),
                    ".git"
                        | "target"
                        | ".storage"
                        | ".venv"
                        | "node_modules"
                        | "__pycache__"
                        | ".claude"
                        | ".opencode"
                        | ".pi"
                ) {
                    stack.push(p);
                }
            } else if matches!(
                p.extension().and_then(|e| e.to_str()),
                Some("rs" | "py" | "ts" | "tsx" | "js" | "jsx" | "html")
            ) {
                out.push(p);
            }
        }
    }
    out.sort();
    out.dedup();
    out
}

pub(crate) fn enhanced_path() -> String {
    let home = env::var("HOME").unwrap_or_default();
    let existing = env::var("PATH").unwrap_or_default();
    format!("{home}/.cargo/bin:{home}/.opencode/bin:/opt/homebrew/bin:/usr/local/bin:{existing}")
}

/// Run a *utility* command (model discovery, help/version probes, network
/// clients) without letting the host-level agent shim wrap it into a spurious
/// `hkit run wrap` session. The shim checks `HKIT_NO_WRAP=1` at its first gate.
pub(crate) fn run_cmd_unwrapped_in(dir: &Path, bin: &str, args: &[&str]) -> (bool, String) {
    let output = Command::new(bin)
        .args(args)
        .current_dir(dir)
        .env("PATH", enhanced_path())
        .env("HKIT_NO_WRAP", "1")
        .output();
    match output {
        Ok(out) => {
            let mut combined = String::from_utf8_lossy(&out.stdout).to_string();
            let err = String::from_utf8_lossy(&out.stderr);
            if !err.is_empty() {
                if !combined.is_empty() && !combined.ends_with('\n') {
                    combined.push('\n');
                }
                combined.push_str(&err);
            }
            (out.status.success(), combined)
        }
        Err(e) => (false, format!("failed to spawn '{bin}': {e}\n")),
    }
}

pub(crate) fn run_cmd_in(dir: &Path, bin: &str, args: &[&str]) -> (bool, String) {
    let output = Command::new(bin)
        .args(args)
        .current_dir(dir)
        .env("PATH", enhanced_path())
        .output();
    match output {
        Ok(out) => {
            let mut combined = String::from_utf8_lossy(&out.stdout).to_string();
            let err = String::from_utf8_lossy(&out.stderr);
            if !err.is_empty() {
                if !combined.is_empty() && !combined.ends_with('\n') {
                    combined.push('\n');
                }
                combined.push_str(&err);
            }
            (out.status.success(), combined)
        }
        Err(e) => (false, format!("failed to spawn '{bin}': {e}\n")),
    }
}

/// Run a command with a wall-clock deadline using only the standard library.
/// Captures stdout only; stderr is discarded to keep the hook/digest quiet.
/// On timeout the child is killed. Returns (exited_cleanly, captured_stdout).
pub(crate) fn run_cmd_bounded(
    dir: &Path,
    bin: &str,
    args: &[&str],
    budget: Duration,
) -> (bool, String) {
    let spawn = Command::new(bin)
        .args(args)
        .current_dir(dir)
        .env("PATH", enhanced_path())
        .stdout(Stdio::piped())
        .stderr(Stdio::null())
        .spawn();
    let mut child = match spawn {
        Ok(c) => c,
        Err(e) => return (false, format!("failed to spawn '{bin}': {e}")),
    };
    let (tx, rx) = mpsc::channel();
    if let Some(mut out) = child.stdout.take() {
        thread::spawn(move || {
            let mut s = String::new();
            let _ = out.read_to_string(&mut s);
            let _ = tx.send(s);
        });
    } else {
        drop(tx);
    }
    let deadline = Instant::now() + budget;
    loop {
        match child.try_wait() {
            Ok(Some(status)) => {
                let output = rx
                    .recv_timeout(Duration::from_millis(200))
                    .unwrap_or_default();
                return (status.success(), output);
            }
            Ok(None) => {
                if Instant::now() >= deadline {
                    let _ = child.kill();
                    let _ = child.wait();
                    return (false, "timed out".to_string());
                }
                thread::sleep(Duration::from_millis(25));
            }
            Err(e) => {
                let _ = child.kill();
                return (false, format!("wait failed: {e}"));
            }
        }
    }
}

pub(crate) fn git_head_sha(repo: &Path) -> String {
    let (ok, out) = run_cmd_in(repo, "git", &["rev-parse", "HEAD"]);
    let trimmed = out.trim();
    if ok && trimmed.len() >= 7 && trimmed.chars().all(|c| c.is_ascii_hexdigit()) {
        trimmed.to_string()
    } else {
        "0000000".to_string()
    }
}

pub(crate) fn now_epoch_secs() -> u64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|d| d.as_secs())
        .unwrap_or(0)
}

pub(crate) fn format_utc_iso(epoch_secs: u64) -> String {
    let secs_of_day = epoch_secs % 86_400;
    let hour = secs_of_day / 3600;
    let minute = (secs_of_day % 3600) / 60;
    let second = secs_of_day % 60;
    let days = (epoch_secs / 86_400) as i64 + 719_468;
    let era = if days >= 0 { days } else { days - 146_096 } / 146_097;
    let doe = (days - era * 146_097) as u64;
    let yoe = (doe - doe / 1460 + doe / 36524 - doe / 146_096) / 365;
    let y = (yoe as i64) + era * 400;
    let doy = doe - (365 * yoe + yoe / 4 - yoe / 100);
    let mp = (5 * doy + 2) / 153;
    let d = doy - (153 * mp + 2) / 5 + 1;
    let m = if mp < 10 { mp + 3 } else { mp - 9 };
    let year = y + if m <= 2 { 1 } else { 0 };
    format!("{year:04}-{m:02}-{d:02}T{hour:02}:{minute:02}:{second:02}Z")
}

/// Is `b` a Rust/Python/JS identifier byte?
pub(crate) fn is_ident_byte(b: u8) -> bool {
    b.is_ascii_alphanumeric() || b == b'_'
}

/// First index of `needle` in `haystack`, or `None`.
pub(crate) fn find_subslice(haystack: &[u8], needle: &[u8]) -> Option<usize> {
    if needle.is_empty() || needle.len() > haystack.len() {
        return None;
    }
    (0..=haystack.len() - needle.len()).find(|&i| &haystack[i..i + needle.len()] == needle)
}

/// Byte ranges of whole-word occurrences of `needle` in `text`.
pub(crate) fn word_match_ranges(text: &str, needle: &str) -> Vec<(usize, usize)> {
    let mut out = Vec::new();
    if needle.is_empty() {
        return out;
    }
    let bytes = text.as_bytes();
    let nb = needle.as_bytes();
    if nb.len() > bytes.len() {
        return out;
    }
    let mut start = 0;
    while start + nb.len() <= bytes.len() {
        let Some(rel) = find_subslice(&bytes[start..], nb) else {
            break;
        };
        let at = start + rel;
        let before_ok = at == 0 || !is_ident_byte(bytes[at - 1]);
        let after = at + nb.len();
        let after_ok = after == bytes.len() || !is_ident_byte(bytes[after]);
        if before_ok && after_ok {
            out.push((at, after));
        }
        start = at + nb.len().max(1);
    }
    out
}

/// Best-effort: is the byte position inside a line comment or string literal?
pub(crate) fn in_comment_or_string(line: &str, pos: usize, ext: &str) -> bool {
    let bytes = line.as_bytes();
    let mut quote: Option<u8> = None;
    let mut i = 0;
    while i < pos.min(bytes.len()) {
        let b = bytes[i];
        if let Some(q) = quote {
            if b == b'\\' {
                i += 2;
                continue;
            }
            if b == q {
                quote = None;
            }
            i += 1;
            continue;
        }
        if b == b'"' || b == b'\'' || b == b'`' {
            quote = Some(b);
            i += 1;
            continue;
        }
        let line_comment = b == b'/' && bytes.get(i + 1) == Some(&b'/');
        let hash_comment = b == b'#' && ext == "py";
        if line_comment || hash_comment {
            return true;
        }
        i += 1;
    }
    quote.is_some()
}

pub(crate) fn source_ext(path: &Path) -> &'static str {
    match path.extension().and_then(|e| e.to_str()) {
        Some("rs") => "rs",
        Some("py") => "py",
        Some("ts") => "ts",
        Some("tsx") => "tsx",
        Some("js") => "js",
        Some("jsx") => "jsx",
        _ => "other",
    }
}

pub(crate) fn renameable(path: &Path) -> bool {
    matches!(
        path.extension().and_then(|e| e.to_str()),
        Some("rs" | "py" | "ts" | "tsx" | "js" | "jsx")
    )
}

pub(crate) fn rel(repo: &Path, path: &Path) -> String {
    path.strip_prefix(repo)
        .unwrap_or(path)
        .to_string_lossy()
        .to_string()
}

/// Render the Antigravity `allow` shape. Hints are append-only PostToolUse
/// context (PR-2), so `allow` always keeps its baseline byte-for-byte shape.
pub(crate) fn agy_allow_json(_reason: &str) -> Value {
    json!({"decision": "allow"})
}

/// Removes the `.rules-running` marker on drop; owned by the outer verify only.
pub(crate) struct RulesRunningGuard(PathBuf);

impl Drop for RulesRunningGuard {
    fn drop(&mut self) {
        let _ = fs::remove_file(&self.0);
    }
}

/// Mark this process as the outer verify run. Returns `None` when another live
/// verify owns the marker, so a nested `hkit verify` (a rule calling `hkit verify`)
/// skips rules instead of recursing. A marker whose PID is gone is stale: it is
/// replaced, otherwise a killed run would silently skip every stack in later runs.
pub(crate) fn mark_rules_running(repo: &Path) -> Option<RulesRunningGuard> {
    let path = repo.join(".storage/verify/.rules-running");
    let owner = fs::read_to_string(&path)
        .ok()
        .and_then(|text| text.trim().parse::<u32>().ok());
    if owner.is_some_and(process_alive) {
        return None;
    }
    let _ = fs::create_dir_all(path.parent().unwrap_or(repo));
    let _ = fs::write(&path, std::process::id().to_string());
    Some(RulesRunningGuard(path))
}

/// `kill -0` succeeds only while the PID exists and we may signal it.
fn process_alive(pid: u32) -> bool {
    Command::new("kill")
        .arg("-0")
        .arg(pid.to_string())
        .status()
        .is_ok_and(|status| status.success())
}

/// Env vars propagated into an OTLP root trace (shared by `run` and `run wrap`).
pub(crate) fn trace_env_slice() -> Vec<(String, String)> {
    std::env::vars()
        .filter(|(k, _)| {
            matches!(
                k.as_str(),
                "TRACEPARENT"
                    | "TRACESTATE"
                    | "ORCA_AGENT_SESSION_ID"
                    | "ORCA_AGENT_SESSION_SPAWN_TOKEN"
                    | "ORCA_RUN_ID"
                    | "ORCA_WORKSPACE_ID"
                    | "ORCA_AGENT"
            )
        })
        .collect()
}

#[cfg(test)]
mod tests {
    use super::{data_ml_dir, gold_dir, run_cmd_unwrapped_in};
    use std::fs;
    use std::path::PathBuf;

    fn temp_dir(tag: &str) -> PathBuf {
        let dir = std::env::temp_dir().join(format!("hkit-util-{tag}-{}", std::process::id()));
        let _ = fs::remove_dir_all(&dir);
        let _ = fs::create_dir_all(&dir);
        dir
    }

    #[test]
    fn data_ml_dir_prefers_repo_local_project() {
        let dir = temp_dir("dml-local");
        let dml = dir.join("data-ml");
        let _ = fs::create_dir_all(&dml);
        let _ = fs::write(dml.join("pyproject.toml"), "[project]\nname='x'\n");
        assert_eq!(data_ml_dir(&dir), Some(dml));
        let _ = fs::remove_dir_all(&dir);
    }

    #[test]
    fn data_ml_dir_honors_explicit_override() {
        let dir = temp_dir("dml-override");
        let override_dir = temp_dir("dml-override-target");
        let _ = fs::write(
            override_dir.join("pyproject.toml"),
            "[project]\nname='override'\n",
        );
        let old = std::env::var_os("HKIT_DATA_ML_DIR");
        let _guard = crate::tests::ENV_LOCK
            .lock()
            .unwrap_or_else(|e| e.into_inner());
        std::env::set_var("HKIT_DATA_ML_DIR", &override_dir);
        assert_eq!(data_ml_dir(&dir), Some(override_dir.clone()));
        match old {
            Some(v) => std::env::set_var("HKIT_DATA_ML_DIR", v),
            None => std::env::remove_var("HKIT_DATA_ML_DIR"),
        }
        drop(_guard);
        let _ = fs::remove_dir_all(&dir);
        let _ = fs::remove_dir_all(&override_dir);
    }

    #[test]
    fn gold_dir_prefers_project_path_when_present() {
        let dir = temp_dir("gold-prefer");
        let _ = fs::write(
            dir.join("harness.yaml"),
            "version: 1\nproject_name: agent-harness\n",
        );
        let project_gold = dir.join(".storage/medallion/projects/agent-harness/gold");
        let _ = fs::create_dir_all(&project_gold);
        assert_eq!(gold_dir(&dir), project_gold);
        let _ = fs::remove_dir_all(&dir);
    }

    #[test]
    fn gold_dir_falls_back_to_legacy_path() {
        let dir = temp_dir("gold-fallback");
        let _ = fs::write(
            dir.join("harness.yaml"),
            "version: 1\nproject_name: 'my project/name'\n",
        );
        let legacy = dir.join(".storage/medallion/gold");
        assert_eq!(gold_dir(&dir), legacy);
        let _ = fs::remove_dir_all(&dir);
    }

    #[test]
    fn gold_dir_sanitizes_project_name() {
        let dir = temp_dir("gold-sanitize");
        let _ = fs::write(
            dir.join("harness.yaml"),
            "version: 1\nproject_name: a/b c\n",
        );
        let project_gold = dir.join(".storage/medallion/projects/a-b-c/gold");
        let _ = fs::create_dir_all(&project_gold);
        assert_eq!(gold_dir(&dir), project_gold);
        let _ = fs::remove_dir_all(&dir);
    }

    #[test]
    fn run_cmd_unwrapped_in_injects_hkit_no_wrap() {
        let dir = temp_dir("unwrapped-env");
        let probe = dir.join("probe.sh");
        // A fake utility binary that reports the HKIT_NO_WRAP value it sees.
        assert!(fs::write(
            &probe,
            "#!/bin/sh\necho \"NO_WRAP=${HKIT_NO_WRAP-unset}\"\n",
        )
        .is_ok());
        use std::os::unix::fs::PermissionsExt;
        assert!(fs::set_permissions(&probe, fs::Permissions::from_mode(0o755)).is_ok());
        let (ok, out) = run_cmd_unwrapped_in(&dir, "./probe.sh", &[]);
        assert!(ok);
        assert_eq!(out.trim(), "NO_WRAP=1");
        let _ = fs::remove_dir_all(&dir);
    }

    #[test]
    fn agy_allow_shape_is_always_baseline() {
        use super::agy_allow_json;
        assert_eq!(
            agy_allow_json("ok"),
            serde_json::json!({"decision": "allow"})
        );
        assert_eq!(
            agy_allow_json("ok | JIT hotspot [escalate]: hook.rs"),
            serde_json::json!({"decision": "allow"})
        );
    }
}
