//! Shared filesystem / process helpers plus the project Gold-directory resolver.
#![forbid(unsafe_code)]
#![deny(clippy::unwrap_used, clippy::expect_used, clippy::panic)]
use serde_json::{json, Map, Value};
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
/// Read the raw `project_name:` value from `harness.yaml` (line scan).
pub(crate) fn project_name(repo: &Path) -> String {
    let raw = fs::read_to_string(repo.join("harness.yaml")).unwrap_or_default();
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
/// Priority: `<repo>/data-ml`, then `HKIT_DATA_ML_DIR`, then the compile-time
/// `CARGO_MANIFEST_DIR/../.. /data-ml` (the harness checkout). External `--repo`
/// targets such as `alti` do not ship `data-ml`, so this lets `hkit curate`
/// refresh Medallion from the harness source instead of skipping.
pub(crate) fn data_ml_dir(repo: &Path) -> Option<PathBuf> {
    let local = repo.join("data-ml");
    if local.join("pyproject.toml").is_file() {
        return Some(local);
    }
    // An explicit override is authoritative: if it has no pyproject, do not
    // silently fall through to the compile-time harness checkout.
    if let Some(dir) = env::var_os("HKIT_DATA_ML_DIR") {
        let dir = PathBuf::from(dir);
        return dir.join("pyproject.toml").is_file().then_some(dir);
    }
    option_env!("CARGO_MANIFEST_DIR")
        .map(Path::new)
        .and_then(|m| m.parent())
        .and_then(|p| p.parent())
        .map(|p| p.join("data-ml"))
        .filter(|p| p.join("pyproject.toml").is_file())
}

/// Resolve `uv run python` cwd: the data-ml project when it has a pyproject, else the repo root.
pub(crate) fn uv_work_dir(repo: &Path) -> PathBuf {
    if repo.join("data-ml/pyproject.toml").is_file() {
        repo.join("data-ml")
    } else {
        repo.to_path_buf()
    }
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

/// Run `uv run python -c <script>` and parse the last stdout line as a JSON array, else empty.
pub(crate) fn run_uv_json_array(work_dir: &Path, script: &str) -> Vec<Value> {
    let (ok, out) = run_cmd_in(work_dir, "uv", &["run", "python", "-c", script]);
    if !ok {
        return Vec::new();
    }
    let Some(Value::Array(rows)) = out
        .lines()
        .rev()
        .find_map(|line| serde_json::from_str::<Value>(line.trim()).ok())
    else {
        return Vec::new();
    };
    rows
}

/// Drain a child's stdout into an mpsc channel in bounded chunks.
pub(crate) fn pump_stdout(mut stdout: impl Read, tx: mpsc::Sender<Vec<u8>>) {
    let mut chunk = [0u8; 8192];
    loop {
        match stdout.read(&mut chunk) {
            Ok(0) | Err(_) => break,
            Ok(n) => {
                if tx.send(chunk[..n].to_vec()).is_err() {
                    break;
                }
            }
        }
    }
}

pub(crate) fn collect_changed_paths(repo: &Path) -> Vec<String> {
    let mut out = Vec::new();
    let (_, status) = run_cmd_in(repo, "git", &["status", "--porcelain"]);
    for line in status.lines() {
        if line.len() > 3 {
            out.push(line[3..].trim().to_string());
        }
    }
    let (_, diff_names) = run_cmd_in(repo, "git", &["diff", "--name-only", "HEAD"]);
    for line in diff_names.lines() {
        let trimmed = line.trim();
        if !trimmed.is_empty() {
            out.push(trimmed.to_string());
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

/// Append a JIT hotspot warning to an allowed PreToolUse decision's reason.
/// Extracts the session id from the payload; kept here so hook dispatch stays small.
pub(crate) fn augment_pre_decision(
    repo: &Path,
    payload: Option<&Value>,
    touched: Option<&str>,
    decision: &mut hkit_core::HookDecision,
) {
    if decision.decision != hkit_core::Decision::Allow {
        return;
    }
    let session = payload.and_then(|val| {
        val.get("session_id")
            .and_then(Value::as_str)
            .or_else(|| val.get("sessionId").and_then(Value::as_str))
    });
    let Some(warning) = jit_hotspot_warning(repo, touched, session, now_epoch_secs()) else {
        return;
    };
    if decision.reason.is_empty() {
        decision.reason = warning;
    } else {
        decision.reason.push_str(" | ");
        decision.reason.push_str(&warning);
    }
}

/// Render the Antigravity `allow` shape. When a JIT hotspot warning was added
/// to the reason, carry a compact `reason`; otherwise keep the baseline
/// `{"decision":"allow"}` shape byte-for-byte for backward compatibility.
pub(crate) fn agy_allow_json(reason: &str) -> Value {
    const MARKER: &str = "JIT hotspot [";
    if reason.contains(MARKER) {
        json!({"decision": "allow", "reason": reason})
    } else {
        json!({"decision": "allow"})
    }
}

/// Best-effort JIT hotspot warning for an allowed PreToolUse edit.
///
/// Reads `.storage/curator_hotspots.json`; when the touched path matches a
/// hotspot module (by path suffix or filename) returns a compact warning.
/// Throttled to once per session per file with a 24h rolling prune. All I/O is
/// best-effort: a missing/corrupt file simply yields no warning (never blocks).
fn jit_hotspot_warning(
    repo: &Path,
    touched_path: Option<&str>,
    session_id: Option<&str>,
    now: u64,
) -> Option<String> {
    let touched = touched_path.map(str::trim).filter(|s| !s.is_empty())?;
    let raw = fs::read_to_string(repo.join(".storage/curator_hotspots.json")).ok()?;
    let value = serde_json::from_str::<Value>(&raw).ok()?;
    let hotspots = value.get("hotspots")?.as_array()?;
    let matched = hotspots.iter().find(|h| {
        h.get("module")
            .and_then(Value::as_str)
            .is_some_and(|module| path_hotspot_match(touched, module))
    })?;
    let session = session_id.filter(|s| !s.is_empty()).unwrap_or("default");
    let key = format!("{session}|{touched}");
    if !claim_hotspot_warning(repo, &key, now) {
        return None;
    }
    Some(hotspot_warning_text(matched))
}

fn path_hotspot_match(touched: &str, module: &str) -> bool {
    let norm = |s: &str| s.replace('\\', "/");
    let t = norm(touched);
    let m = norm(module);
    if t == m || t.ends_with(&format!("/{m}")) || m.ends_with(&format!("/{t}")) {
        return true;
    }
    let tbase = t.rsplit('/').next().unwrap_or(&t);
    let mbase = m.rsplit('/').next().unwrap_or(&m);
    !t.is_empty() && tbase == mbase
}

fn hotspot_warning_text(hotspot: &Value) -> String {
    let module = hotspot.get("module").and_then(Value::as_str).unwrap_or("?");
    let decision = hotspot
        .get("decision")
        .and_then(Value::as_str)
        .unwrap_or("?");
    let reason = hotspot.get("reason").and_then(Value::as_str).unwrap_or("");
    let mut warning = format!("JIT hotspot [{decision}]: {module}");
    if !reason.is_empty() {
        let short: String = reason.chars().take(80).collect();
        warning.push_str(&format!(" — {short}"));
    }
    warning.push_str("; prefer targeted edits and run tests.");
    const MAX: usize = 200;
    if warning.len() <= MAX {
        warning
    } else {
        let mut cut: String = warning.chars().take(MAX).collect();
        while !cut.is_char_boundary(cut.len()) {
            cut.pop();
        }
        cut.push_str("...");
        cut
    }
}

/// Best-effort claim of a `<session>|<path>` slot for 24h; true if newly claimed.
fn claim_hotspot_warning(repo: &Path, key: &str, now: u64) -> bool {
    let path = repo.join(".storage/jit_hotspot_warnings.json");
    let mut map: Map<String, Value> = fs::read_to_string(&path)
        .ok()
        .and_then(|raw| serde_json::from_str::<Value>(&raw).ok())
        .and_then(|v| v.as_object().cloned())
        .unwrap_or_default();
    let cutoff = now.saturating_sub(86_400);
    map.retain(|_, v| v.as_u64().is_some_and(|t| t >= cutoff));
    if map.get(key).is_some() {
        return false;
    }
    map.insert(key.to_string(), Value::from(now));
    if let Some(parent) = path.parent() {
        let _ = fs::create_dir_all(parent);
    }
    if let Ok(json) = serde_json::to_string_pretty(&Value::Object(map)) {
        let _ = fs::write(&path, json);
    }
    true
}

#[cfg(test)]
#[allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]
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
    fn jit_warning_matches_module_and_throttles_per_session() {
        use super::augment_pre_decision;
        use hkit_core::{Decision, HookDecision};

        let dir = temp_dir("jit-warn");
        let _ = fs::create_dir_all(dir.join(".storage"));
        let hotspots = serde_json::json!({
            "hotspots": [{
                "module": "crates/hkit-cli/src/hook.rs",
                "decision": "escalate",
                "reason": "high rework",
                "file_lines": 640
            }]
        });
        let _ = fs::write(
            dir.join(".storage/curator_hotspots.json"),
            hotspots.to_string(),
        );
        let payload = serde_json::json!({"session_id": "s1"});
        let mut allow = HookDecision::allow("RULE", "ok");
        augment_pre_decision(
            &dir,
            Some(&payload),
            Some("crates/hkit-cli/src/hook.rs"),
            &mut allow,
        );
        assert_eq!(allow.decision, Decision::Allow);
        assert!(allow.reason.contains("JIT hotspot"));
        assert!(allow.reason.contains("hook.rs"));

        // Second call for same session|path is throttled -> reason unchanged.
        let mut second = HookDecision::allow("RULE", "ok");
        augment_pre_decision(
            &dir,
            Some(&payload),
            Some("crates/hkit-cli/src/hook.rs"),
            &mut second,
        );
        assert_eq!(second.reason, "ok");

        // A deny decision is never augmented.
        let mut deny = HookDecision::deny("RULE", "blocked", "fix it");
        augment_pre_decision(&dir, Some(&payload), Some("hook.rs"), &mut deny);
        assert!(deny.reason.contains("blocked"));
        assert!(!deny.reason.contains("JIT hotspot"));

        // Throttle state lives only under .storage/.
        assert!(dir.join(".storage/jit_hotspot_warnings.json").exists());
        let _ = fs::remove_dir_all(&dir);
    }

    #[test]
    fn run_cmd_unwrapped_in_injects_hkit_no_wrap() {
        let dir = temp_dir("unwrapped-env");
        let probe = dir.join("probe.sh");
        // A fake utility binary that reports the HKIT_NO_WRAP value it sees.
        fs::write(
            &probe,
            "#!/bin/sh\necho \"NO_WRAP=${HKIT_NO_WRAP-unset}\"\n",
        )
        .unwrap();
        use std::os::unix::fs::PermissionsExt;
        fs::set_permissions(&probe, fs::Permissions::from_mode(0o755)).unwrap();
        let (ok, out) = run_cmd_unwrapped_in(&dir, "./probe.sh", &[]);
        assert!(ok);
        assert_eq!(out.trim(), "NO_WRAP=1");
        let _ = fs::remove_dir_all(&dir);
    }

    #[test]
    fn agy_allow_baseline_shape_is_preserved_without_warning() {
        use super::agy_allow_json;
        assert_eq!(
            agy_allow_json("ok"),
            serde_json::json!({"decision": "allow"})
        );
        let warned = agy_allow_json("ok | JIT hotspot [escalate]: hook.rs — rework");
        assert_eq!(warned["decision"], "allow");
        assert!(warned["reason"]
            .as_str()
            .is_some_and(|s| s.contains("JIT hotspot")));
    }
}
