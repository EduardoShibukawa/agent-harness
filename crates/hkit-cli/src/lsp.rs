//! Warm LSP daemon: a detached `hkit lsp serve` process holds one rust-analyzer
//! session open behind a std-only Unix socket. `query_delta` is the client; it
//! fails open (returns None, spawning the daemon when absent) so hooks never
//! block. Protocol is one JSON object per line over the socket.
#![forbid(unsafe_code)]
#![deny(clippy::unwrap_used, clippy::expect_used, clippy::panic)]
use crate::{canonical_repo, enhanced_path, run_cmd_in, util::pump_stdout};
use hkit_core::{parse_lsp_diagnostics, LspDiagnostic};
use serde_json::{json, Value};
use std::collections::BTreeMap;
use std::fs;
use std::io::{BufRead, BufReader, BufWriter, Write};
use std::os::unix::net::{UnixListener, UnixStream};
use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};
use std::sync::mpsc;
use std::time::{Duration, Instant, SystemTime, UNIX_EPOCH};

const CONNECT_TIMEOUT_MS: u64 = 60;
const REPLY_TIMEOUT_MS: u64 = 1200;
const RA_TIMEOUT_MS: u64 = 2200;
const MAX_DIAGNOSTICS: usize = 12;
const STALE_SOCKET_SECS: u64 = 300;

fn socket_path(repo: &Path) -> PathBuf {
    repo.join(".storage/harness/lsp.sock")
}

fn pid_path(repo: &Path) -> PathBuf {
    repo.join(".storage/harness/lsp.pid")
}

fn uri_for(path: &Path) -> String {
    format!("file://{}", path.display())
}

fn now_secs() -> u64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|d| d.as_secs())
        .unwrap_or(0)
}

fn rel_path(repo: &Path, path: &Path) -> String {
    path.strip_prefix(repo)
        .unwrap_or(path)
        .to_string_lossy()
        .to_string()
}

/// Ensure the socket's parent directory exists under `.storage/`.
fn ensure_socket_dir(repo: &Path) -> Option<()> {
    let path = socket_path(repo);
    let parent = path.parent()?;
    fs::create_dir_all(parent).ok()
}

/// Best-effort check whether the daemon backing `sock` is still alive, using
/// the recorded pid (no `/proc` dependency). Absent/stale pid => not alive.
fn daemon_alive(repo: &Path, sock: &Path) -> bool {
    if !sock.exists() {
        return false;
    }
    let Ok(raw) = fs::read_to_string(pid_path(repo)) else {
        return false;
    };
    let Ok(pid) = raw.trim().parse::<i32>() else {
        return false;
    };
    if pid <= 0 {
        return false;
    }
    // signal 0 probes existence without delivering a signal.
    let (ok, _) = run_cmd_in(repo, "kill", &["-0", &pid.to_string()]);
    ok
}

/// Spawn `hkit lsp serve` detached so it outlives the calling hook. Fails open:
/// callers ignore the return. Never spawned from tests (guarded at call sites).
pub(crate) fn spawn_daemon(repo: &Path) {
    if cfg!(test) {
        return;
    }
    let Some(()) = ensure_socket_dir(repo) else {
        return;
    };
    let exe = std::env::current_exe().unwrap_or_else(|_| PathBuf::from("hkit"));
    let repo_abs = canonical_repo(repo);
    match Command::new(exe)
        .args(["lsp", "serve", "--repo"])
        .arg(&repo_abs)
        .stdin(Stdio::null())
        .stdout(Stdio::null())
        .stderr(Stdio::null())
        .spawn()
    {
        Ok(child) => {
            let _ = fs::write(pid_path(repo), child.id().to_string());
        }
        Err(_) => {
            let _ = fs::write(pid_path(repo), "0");
        }
    }
}

/// Client: query diagnostics for one file from the warm daemon. Returns None
/// when no daemon is reachable (then spawns one, fail-open). `spawn` is false
/// under tests to avoid detached processes.
pub(crate) fn query_delta(repo: &Path, file: &str, spawn: bool) -> Option<Vec<LspDiagnostic>> {
    let is_rust = Path::new(file).extension().and_then(|e| e.to_str()) == Some("rs");
    if !is_rust || !repo.join("Cargo.toml").exists() {
        return None;
    }
    let sock = socket_path(repo);
    if !sock.exists() && spawn {
        spawn_daemon(repo);
        return None;
    }
    let deadline = Instant::now() + Duration::from_millis(CONNECT_TIMEOUT_MS);
    let stream = loop {
        match UnixStream::connect(&sock) {
            Ok(s) => break s,
            Err(_) => {
                if Instant::now() >= deadline {
                    if spawn {
                        spawn_daemon(repo);
                    }
                    return None;
                }
                std::thread::sleep(Duration::from_millis(10));
            }
        }
    };
    let req = json!({"op": "delta", "file": file});
    let reply = round_trip(stream, &req)?;
    let diags = reply.get("diagnostics")?.as_array()?;
    Some(
        diags
            .iter()
            .take(MAX_DIAGNOSTICS)
            .filter_map(|d| serde_json::from_value::<LspDiagnostic>(d.clone()).ok())
            .collect(),
    )
}

fn round_trip(stream: UnixStream, req: &Value) -> Option<Value> {
    let mut writer = BufWriter::new(stream.try_clone().ok()?);
    let mut line = serde_json::to_string(req).ok()?;
    line.push('\n');
    writer.write_all(line.as_bytes()).ok()?;
    writer.flush().ok()?;
    let mut reader = BufReader::new(stream);
    let mut buf = String::new();
    let deadline = Instant::now() + Duration::from_millis(REPLY_TIMEOUT_MS);
    loop {
        buf.clear();
        let read = reader.read_line(&mut buf).ok()?;
        if read == 0 {
            return None;
        }
        if let Ok(value) = serde_json::from_str::<Value>(buf.trim()) {
            if value.get("op").and_then(Value::as_str) == Some("delta") {
                return Some(value);
            }
        }
        if Instant::now() >= deadline {
            return None;
        }
    }
}

/// Run the daemon accept loop. Reuses one rust-analyzer child across queries,
/// re-sends `didOpen`/`didChange` for the requested file, and returns only
/// diagnostics that changed since the previous reply (delta-only).
pub(crate) fn run_serve(repo: &Path) -> u8 {
    let repo_abs = canonical_repo(repo);
    if ensure_socket_dir(&repo_abs).is_none() {
        return 1;
    }
    let sock = socket_path(&repo_abs);
    let _ = fs::remove_file(&sock);
    let Ok(listener) = UnixListener::bind(&sock) else {
        return 1;
    };
    let _ = fs::write(pid_path(&repo_abs), std::process::id().to_string());

    let mut session = AnalyzerSession::new(repo_abs);
    let mut prev: BTreeMap<String, Vec<String>> = BTreeMap::new();
    for conn in listener.incoming() {
        let Ok(mut stream) = conn else {
            continue;
        };
        let Ok(clone) = stream.try_clone() else {
            continue;
        };
        let mut rb = BufReader::new(clone);
        let mut line = String::new();
        let req: Value = match rb.read_line(&mut line) {
            Ok(0) | Err(_) => continue,
            Ok(_) => serde_json::from_str(line.trim()).unwrap_or_else(|_| json!({})),
        };
        if req.get("op").and_then(Value::as_str) != Some("delta") {
            continue;
        }
        let file = req.get("file").and_then(Value::as_str).unwrap_or("");
        let diagnostics = session.diagnostics_for(file);
        let keys: Vec<String> = diagnostics.iter().map(diag_key).collect();
        let changed: Vec<LspDiagnostic> = diagnostics
            .iter()
            .zip(keys.iter())
            .filter(|(_, k)| prev.get(file).is_none_or(|old| !old.contains(k)))
            .map(|(d, _)| d.clone())
            .take(MAX_DIAGNOSTICS)
            .collect();
        prev.insert(file.to_string(), keys);
        let reply = json!({"op": "delta", "diagnostics": changed});
        let mut out = serde_json::to_string(&reply).unwrap_or_else(|_| "{}".to_string());
        out.push('\n');
        let mut wb = BufWriter::new(&mut stream);
        let _ = wb.write_all(out.as_bytes());
        let _ = wb.flush();
    }
    let _ = fs::remove_file(&sock);
    0
}

fn diag_key(d: &LspDiagnostic) -> String {
    format!("{}:{}:{}:{}", d.path, d.line, d.severity, d.message)
}

/// Owns a single warm `rust-analyzer` process and its stdin. Handles the
/// initialize handshake once; subsequent per-file queries reuse the session.
struct AnalyzerSession {
    repo: PathBuf,
    child: Option<std::process::Child>,
    stdin: Option<std::process::ChildStdin>,
    rx: Option<mpsc::Receiver<Vec<u8>>>,
    buffer: Vec<u8>,
    opened: BTreeMap<String, u64>,
    next_id: u64,
}

impl AnalyzerSession {
    fn new(repo: PathBuf) -> Self {
        Self {
            repo,
            child: None,
            stdin: None,
            rx: None,
            buffer: Vec::new(),
            opened: BTreeMap::new(),
            next_id: 10,
        }
    }

    fn ensure_started(&mut self) -> bool {
        if self.stdin.is_some() {
            return true;
        }
        let mut child = match Command::new("rust-analyzer")
            .current_dir(&self.repo)
            .env("PATH", enhanced_path())
            .stdin(Stdio::piped())
            .stdout(Stdio::piped())
            .stderr(Stdio::null())
            .spawn()
        {
            Ok(c) => c,
            Err(_) => return false,
        };
        let mut stdin = match child.stdin.take() {
            Some(s) => s,
            None => return false,
        };
        let stdout = match child.stdout.take() {
            Some(s) => s,
            None => return false,
        };
        let (tx, rx) = mpsc::channel();
        std::thread::spawn(move || pump_stdout(stdout, tx));
        let init = hkit_core::encode_lsp_frame(&hkit_core::build_lsp_initialize_request(
            1,
            &uri_for(&self.repo),
        ));
        if stdin.write_all(&init).and_then(|_| stdin.flush()).is_err() {
            let _ = child.kill();
            return false;
        }
        let deadline = Instant::now() + Duration::from_millis(RA_TIMEOUT_MS);
        collect_until_id(&rx, &mut self.buffer, 1, deadline);
        let initialized = hkit_core::encode_lsp_frame(&json!({
            "jsonrpc": "2.0", "method": "initialized", "params": {}
        }));
        if stdin
            .write_all(&initialized)
            .and_then(|_| stdin.flush())
            .is_err()
        {
            let _ = child.kill();
            return false;
        }
        self.child = Some(child);
        self.stdin = Some(stdin);
        self.rx = Some(rx);
        true
    }

    fn diagnostics_for(&mut self, file: &str) -> Vec<LspDiagnostic> {
        if file.is_empty() || !self.ensure_started() {
            return Vec::new();
        }
        let path = self.repo.join(file);
        let Ok(text) = fs::read_to_string(&path) else {
            return Vec::new();
        };
        let uri = uri_for(&path);
        let version = self.opened.entry(file.to_string()).or_insert(0);
        *version += 1;
        let method = if *version == 1 {
            "textDocument/didOpen"
        } else {
            "textDocument/didChange"
        };
        let mut payload = if method == "textDocument/didOpen" {
            hkit_core::encode_lsp_frame(&hkit_core::build_lsp_did_open_notification(
                &uri, "rust", &text,
            ))
        } else {
            hkit_core::encode_lsp_frame(&json!({
                "jsonrpc": "2.0",
                "method": method,
                "params": {
                    "textDocument": {"uri": uri, "version": version},
                    "contentChanges": [{"text": text}]
                }
            }))
        };
        self.next_id += 1;
        let id = self.next_id;
        payload.extend(hkit_core::encode_lsp_frame(&json!({
            "jsonrpc": "2.0", "id": id, "method": "textDocument/diagnostic",
            "params": {"textDocument": {"uri": uri}}
        })));
        let Some(stdin) = self.stdin.as_mut() else {
            return Vec::new();
        };
        if stdin
            .write_all(&payload)
            .and_then(|_| stdin.flush())
            .is_err()
        {
            return Vec::new();
        }
        let deadline = Instant::now() + Duration::from_millis(RA_TIMEOUT_MS);
        let (rx, buffer) = match (self.rx.as_ref(), &mut self.buffer) {
            (Some(r), b) => (r, b),
            _ => return Vec::new(),
        };
        let frames = collect_until_id(rx, buffer, id, deadline);
        let mut out = Vec::new();
        for frame in frames {
            // Pull language-server publishDiagnostics for any URI, as well as
            // the pull-diagnostic response for our requested id.
            out.extend(parse_lsp_diagnostics(&frame));
            if frame.get("id").and_then(Value::as_u64) == Some(id) {
                if let Some(items) = frame
                    .get("result")
                    .and_then(|r| r.get("items"))
                    .and_then(Value::as_array)
                {
                    for item in items {
                        out.push(diag_from_lsp_item(item, &rel_path(&self.repo, &path)));
                    }
                }
            }
        }
        dedup_and_bound(out)
    }
}

impl Drop for AnalyzerSession {
    fn drop(&mut self) {
        if let Some(stdin) = self.stdin.as_mut() {
            let shutdown = hkit_core::encode_lsp_frame(&json!({
                "jsonrpc": "2.0", "id": 999999, "method": "shutdown"
            }));
            let _ = stdin.write_all(&shutdown);
        }
        self.stdin = None;
        if let Some(mut child) = self.child.take() {
            let _ = child.kill();
            let _ = child.wait();
        }
    }
}

fn collect_until_id(
    rx: &mpsc::Receiver<Vec<u8>>,
    buffer: &mut Vec<u8>,
    id: u64,
    deadline: Instant,
) -> Vec<Value> {
    loop {
        let frames = hkit_core::decode_lsp_frames(buffer);
        if frames
            .iter()
            .any(|f| f.get("id").and_then(Value::as_u64) == Some(id))
        {
            return frames;
        }
        let remaining = deadline.saturating_duration_since(Instant::now());
        if remaining.is_zero() {
            return frames;
        }
        match rx.recv_timeout(remaining.min(Duration::from_millis(200))) {
            Ok(chunk) => buffer.extend_from_slice(&chunk),
            Err(mpsc::RecvTimeoutError::Timeout) => {}
            Err(mpsc::RecvTimeoutError::Disconnected) => return frames,
        }
    }
}

fn diag_from_lsp_item(item: &Value, path: &str) -> LspDiagnostic {
    let line = item
        .get("range")
        .and_then(|r| r.get("start"))
        .and_then(|s| s.get("line"))
        .and_then(Value::as_u64)
        .unwrap_or(0);
    let severity = match item.get("severity").and_then(Value::as_u64) {
        Some(1) => "error",
        Some(2) => "warning",
        Some(3) => "info",
        Some(4) => "hint",
        _ => "unknown",
    };
    LspDiagnostic {
        path: path.to_string(),
        line: u32::try_from(line).unwrap_or(u32::MAX).max(1),
        severity: severity.to_string(),
        message: item
            .get("message")
            .and_then(Value::as_str)
            .unwrap_or("lsp diagnostic")
            .to_string(),
        source: item
            .get("source")
            .and_then(Value::as_str)
            .unwrap_or("rust-analyzer")
            .to_string(),
    }
}

fn dedup_and_bound(diags: Vec<LspDiagnostic>) -> Vec<LspDiagnostic> {
    let mut seen = std::collections::BTreeSet::new();
    let mut out = Vec::new();
    for d in diags {
        let key = diag_key(&d);
        if seen.insert(key) {
            out.push(d);
        }
        if out.len() >= MAX_DIAGNOSTICS {
            break;
        }
    }
    out
}

/// Report daemon status as compact JSON (for `hkit lsp status`).
pub(crate) fn status(repo: &Path) -> u8 {
    let repo_abs = canonical_repo(repo);
    let sock = socket_path(&repo_abs);
    let alive = daemon_alive(&repo_abs, &sock);
    let mtime = fs::metadata(&sock)
        .and_then(|m| m.modified())
        .ok()
        .and_then(|t| t.duration_since(UNIX_EPOCH).ok())
        .map(|d| d.as_secs())
        .unwrap_or(0);
    let stale = alive && now_secs().saturating_sub(mtime) > STALE_SOCKET_SECS;
    println!(
        "{}",
        json!({
            "socket": sock.to_string_lossy(),
            "exists": sock.exists(),
            "alive": alive && !stale,
        })
    );
    0
}

/// Stop a running daemon and remove its socket/pid files.
pub(crate) fn stop(repo: &Path) -> u8 {
    let repo_abs = canonical_repo(repo);
    if let Ok(raw) = fs::read_to_string(pid_path(&repo_abs)) {
        if let Ok(pid) = raw.trim().parse::<i32>() {
            if pid > 0 {
                let _ = run_cmd_in(&repo_abs, "kill", &[&pid.to_string()]);
            }
        }
    }
    let _ = fs::remove_file(socket_path(&repo_abs));
    let _ = fs::remove_file(pid_path(&repo_abs));
    println!("{}", json!({"stopped": true}));
    0
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn socket_and_pid_paths_live_under_storage() {
        let repo = Path::new("/repo");
        sock_assert(socket_path(repo), ".storage/harness/lsp.sock");
        sock_assert(pid_path(repo), ".storage/harness/lsp.pid");
    }

    fn sock_assert(path: PathBuf, suffix: &str) {
        let rendered = path.to_string_lossy();
        assert!(rendered.ends_with(suffix), "unexpected path: {rendered}");
        assert!(rendered.contains(".storage/"), "must live under .storage/");
    }

    #[test]
    fn diag_key_is_stable_and_delta_detects_changes() {
        let d = LspDiagnostic {
            path: "src/a.rs".to_string(),
            line: 3,
            severity: "warning".to_string(),
            message: "unused".to_string(),
            source: "rust-analyzer".to_string(),
        };
        let k1 = diag_key(&d);
        let mut d2 = d.clone();
        d2.message = "changed".to_string();
        assert_ne!(k1, diag_key(&d2));
        assert_eq!(k1, diag_key(&d));
    }

    #[test]
    fn query_delta_fails_open_without_spawning_in_tests() {
        let dir = std::env::temp_dir().join(format!("hkit-lsp-{}", std::process::id()));
        let _ = fs::remove_dir_all(&dir);
        let _ = fs::create_dir_all(dir.join(".storage/harness"));
        assert!(query_delta(&dir, "src/a.rs", false).is_none());
        let _ = fs::remove_dir_all(&dir);
    }

    #[test]
    fn query_delta_skips_non_rust_files_without_spawning() {
        let dir = std::env::temp_dir().join(format!("hkit-lsp-nonrust-{}", std::process::id()));
        let _ = fs::remove_dir_all(&dir);
        let _ = fs::create_dir_all(&dir);
        assert!(query_delta(&dir, "src/app.py", true).is_none());
        assert!(query_delta(&dir, "web/OverviewView.tsx", true).is_none());
        assert!(!pid_path(&dir).exists());
        let _ = fs::remove_dir_all(&dir);
    }
}
