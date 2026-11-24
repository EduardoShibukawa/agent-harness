//! WS5: ptop background capture, single-slot gate and OTel resource spans.
//!
//! Invokes the `ptop` binary directly (`PTOP_BIN` → PATH → `~/.local/bin/ptop`
//! → `/tmp/ptop/ptop`), parses its JSON report into the flat hkit profile
//! contract, and appends the resulting `resource.profile` span to the run's
//! OTLP JSONL trace. All knobs are env-overridable for deterministic tests.
#![forbid(unsafe_code)]
#![deny(clippy::unwrap_used, clippy::expect_used, clippy::panic)]

use crate::derive_span_id;
use crate::run::RunAgent;
use crate::util::enhanced_path;
use serde_json::{json, Value};
use std::fs::{self, File, OpenOptions};
use std::io::Write;
use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};
use std::time::Duration;

/// Default capture window: five minutes, ptop's `--for` maximum.
pub(crate) const DEFAULT_DURATION: &str = "300s";
/// RSS ceiling for one local model slot on a 48 GB M3 Max.
pub(crate) const SINGLE_SLOT_MAX_RSS_GB: f64 = 26.0;
/// ptop reports `memory.rssBytes`; the hkit contract exposes GB.
const BYTES_PER_GB: f64 = 1024.0 * 1024.0 * 1024.0;

/// Ornith/Qwen run on the single local GPU slot; the cloud agents do not.
pub(crate) fn is_local_worker(agent: RunAgent) -> bool {
    matches!(agent, RunAgent::Ornith | RunAgent::Qwen)
}

/// Discover ollama server/runner PIDs via `pgrep -fl`, de-duplicated.
///
/// `HKIT_PTOP_PIDS` (comma-separated) overrides host scanning, which keeps
/// tests deterministic and lets an operator pin a capture target. An empty
/// override clears any inherited value, so the tests can force "no model".
pub(crate) fn find_ollama_pids() -> Vec<u32> {
    // An explicitly set (even empty) override wins, so tests and operators can
    // force "no model" deterministically regardless of host processes.
    let forced = std::env::var("HKIT_PTOP_PIDS").ok();
    if let Some(forced) = forced {
        let mut pids: Vec<u32> = forced
            .split(',')
            .filter_map(|s| s.trim().parse::<u32>().ok())
            .collect();
        pids.sort_unstable();
        pids.dedup();
        return pids;
    }
    let output = Command::new("pgrep")
        .arg("-fl")
        .arg("ollama")
        .env("PATH", enhanced_path())
        .output();
    let Ok(output) = output else {
        return Vec::new();
    };
    if !output.status.success() {
        return Vec::new();
    }
    let mut pids: Vec<u32> = String::from_utf8_lossy(&output.stdout)
        .lines()
        .filter_map(|line| line.split_whitespace().next())
        .filter_map(|token| token.parse::<u32>().ok())
        .collect();
    pids.sort_unstable();
    pids.dedup();
    pids
}

/// Return the child of `parent` with the highest (recent) CPU utilisation.
///
/// Reads the host process table via `ps`; fail-open (returns `None` when the
/// table cannot be read or `parent` has no children). Used to target the
/// dominant build/test process in addition to the local model slot.
pub(crate) fn dominant_child_pid(parent: u32) -> Option<u32> {
    if let Ok(forced) = std::env::var("HKIT_PTOP_CHILDREN") {
        let mut best: Option<(u32, f64)> = None;
        for entry in forced.split(',') {
            let entry = entry.trim();
            if entry.is_empty() {
                continue;
            }
            let (pid_str, cpu_str) = match entry.split_once(':') {
                Some((p, c)) => (p.trim(), c.trim()),
                None => (entry, "0"),
            };
            let Ok(pid) = pid_str.parse::<u32>() else {
                continue;
            };
            let cpu: f64 = cpu_str.parse().unwrap_or(0.0);
            match best {
                Some((_, best_cpu)) if cpu <= best_cpu => {}
                _ => best = Some((pid, cpu)),
            }
        }
        return best.map(|(pid, _)| pid);
    }
    let output = Command::new("ps")
        .args(["-axo", "pid=,ppid=,pcpu="])
        .env("PATH", enhanced_path())
        .output()
        .ok()?;
    if !output.status.success() {
        return None;
    }
    let mut best: Option<(u32, f64)> = None;
    for line in String::from_utf8_lossy(&output.stdout).lines() {
        let mut parts = line.split_whitespace();
        let pid: u32 = match parts.next().and_then(|t| t.parse().ok()) {
            Some(v) => v,
            None => continue,
        };
        let ppid: u32 = match parts.next().and_then(|t| t.parse().ok()) {
            Some(v) => v,
            None => continue,
        };
        let cpu: f64 = match parts.next().and_then(|t| t.parse().ok()) {
            Some(v) => v,
            None => continue,
        };
        if ppid != parent || pid == parent {
            continue;
        }
        match best {
            Some((_, best_cpu)) if cpu <= best_cpu => {}
            _ => best = Some((pid, cpu)),
        }
    }
    best.map(|(pid, _)| pid)
}

/// Parent PID of `pid` via `ps`; fail-open.
fn parent_pid_of(pid: u32) -> Option<u32> {
    let output = Command::new("ps")
        .args(["-o", "ppid=", "-p", &pid.to_string()])
        .env("PATH", enhanced_path())
        .output()
        .ok()?;
    if !output.status.success() {
        return None;
    }
    String::from_utf8_lossy(&output.stdout)
        .split_whitespace()
        .next()
        .and_then(|t| t.parse::<u32>().ok())
}

/// Is `path` a regular executable file? Mirrors the wrapper's `os.access(X_OK)`.
fn is_executable(path: &Path) -> bool {
    if !path.is_file() {
        return false;
    }
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        fs::metadata(path)
            .map(|meta| meta.permissions().mode() & 0o111 != 0)
            .unwrap_or(false)
    }
    #[cfg(not(unix))]
    {
        true
    }
}

/// Resolve the ptop binary in the wrapper's original precedence order:
/// `$PTOP_BIN`, `ptop` on the enhanced PATH, `~/.local/bin/ptop`, `/tmp/ptop/ptop`.
/// An explicit but invalid `$PTOP_BIN` fails closed (no PATH fallthrough).
fn find_ptop() -> Option<PathBuf> {
    if let Ok(explicit) = std::env::var("PTOP_BIN") {
        if !explicit.is_empty() {
            let path = PathBuf::from(explicit);
            return is_executable(&path).then_some(path);
        }
    }
    if let Some(found) = which("ptop", &enhanced_path()) {
        return Some(found);
    }
    let home = std::env::var("HOME").unwrap_or_default();
    [
        PathBuf::from(format!("{home}/.local/bin/ptop")),
        PathBuf::from("/tmp/ptop/ptop"),
    ]
    .into_iter()
    .find(|candidate| is_executable(candidate))
}

fn which(name: &str, path: &str) -> Option<PathBuf> {
    std::env::split_paths(path)
        .map(|dir| dir.join(name))
        .find(|candidate| is_executable(candidate))
}

/// Capture window; `HKIT_PTOP_DURATION` overrides the 5-minute default.
pub(crate) fn capture_duration() -> String {
    std::env::var("HKIT_PTOP_DURATION").unwrap_or_else(|_| DEFAULT_DURATION.to_string())
}

/// Extra argv flags passed to ptop (e.g. `--no-ebpf`).
fn ptop_flags() -> Vec<&'static str> {
    let mut flags = Vec::new();
    if std::env::var("HKIT_PTOP_NO_EBPF").as_deref() == Ok("1") {
        flags.push("--no-ebpf");
    }
    flags
}

/// Exact argv the wrapper used for the binary invocation. macOS has no eBPF,
/// so `--no-ebpf` is always appended there (without duplicating the flag).
fn ptop_argv(pid: u32, duration: &str) -> Option<(PathBuf, Vec<String>)> {
    let binary = find_ptop()?;
    let flags = ptop_flags();
    let pid_text = pid.to_string();
    let mut args: Vec<String> = [
        "--for",
        duration,
        "--pid",
        &pid_text,
        "--probes",
        "cpu,memory",
    ]
    .iter()
    .map(|arg| (*arg).to_string())
    .collect();
    args.extend(flags.iter().map(|flag| (*flag).to_string()));
    if cfg!(target_os = "macos") && !flags.contains(&"--no-ebpf") {
        args.push("--no-ebpf".to_string());
    }
    Some((binary, args))
}

fn ptop_command(pid: u32, duration: &str) -> Option<Command> {
    let (binary, args) = ptop_argv(pid, duration)?;
    let mut cmd = Command::new(binary);
    cmd.args(&args).env("PATH", enhanced_path());
    Some(cmd)
}

/// Validate single-slot before a local worker starts; `pids` is injectable.
/// Returns `(false, reason)` on 2+ models or an over-cap RSS probe.
pub(crate) fn check_single_slot_with(pids: Option<&[u32]>) -> (bool, String) {
    let pids = pids.map(std::borrow::Cow::Borrowed).unwrap_or_else(|| {
        let found = find_ollama_pids();
        std::borrow::Cow::Owned(found)
    });
    if pids.len() > 1 {
        return (false, format!("multiple local ollama processes: {pids:?}"));
    }
    let Some(pid) = pids.first() else {
        return (true, "no local model running".to_string());
    };
    if std::env::var("HKIT_PTOP_SKIP_RSS").as_deref() == Ok("1") {
        return (
            true,
            format!("RSS check skipped by HKIT_PTOP_SKIP_RSS (pid {pid})"),
        );
    }
    let Some((binary, args)) = ptop_argv(*pid, "10s") else {
        return (false, "ptop binary not found (set PTOP_BIN)".to_string());
    };
    // The 10s probe gets the wrapper's 30s grace period before failing closed.
    let budget = Duration::from_secs(40);
    let args_refs: Vec<&str> = args.iter().map(String::as_str).collect();
    let binary_str = binary.to_string_lossy();
    let (ok, stdout) =
        crate::util::run_cmd_bounded(Path::new("."), &binary_str, &args_refs, budget);
    if !ok {
        return (false, format!("ptop RSS probe failed for pid {pid}"));
    }
    let profile = match parse_ptop_report(&stdout) {
        Ok(profile) => profile,
        Err(err) => return (false, format!("ptop RSS probe: {err}")),
    };
    match profile.get("memory.rss_gb").and_then(Value::as_f64) {
        Some(rss) if rss >= SINGLE_SLOT_MAX_RSS_GB => (
            false,
            format!("RSS {rss:.1}GB exceeds 26GB single-slot cap"),
        ),
        Some(rss) => (true, format!("OK: RSS {rss:.1}GB")),
        None => (
            false,
            "ptop RSS probe returned no memory.rss_gb".to_string(),
        ),
    }
}

/// Read one statistic from a ptop section object (`max`, then `mean`).
fn stat_number(root: &Value, section: &str, key: &str, preferred: &[&str]) -> Option<f64> {
    let node = root.get(section)?.get(key)?.as_object()?;
    preferred
        .iter()
        .find_map(|name| node.get(*name).and_then(Value::as_f64))
}

fn round4(value: f64) -> f64 {
    (value * 10_000.0).round() / 10_000.0
}

/// Translate a raw ptop report into the flat JSON contract hkit consumes.
pub(crate) fn parse_ptop_report(raw: &str) -> Result<Value, String> {
    let start = raw.find('{').ok_or("no JSON object in ptop output")?;
    let report: Value = serde_json::from_str(&raw[start..])
        .map_err(|err| format!("could not parse ptop JSON: {err}"))?;
    let rss_bytes = stat_number(&report, "memory", "rssBytes", &["max", "mean"])
        .ok_or("ptop report has no memory.rssBytes")?;
    let rss_gb = rss_bytes / BYTES_PER_GB;
    let mut out = json!({
        "memory.rss_gb": round4(rss_gb),
        "single_slot_valid": rss_gb < SINGLE_SLOT_MAX_RSS_GB,
    });
    if let Some(cpu) = stat_number(&report, "cpu", "usagePct", &["mean"]) {
        out["cpu.utilization_percent"] = json!(round4(cpu));
    }
    if let Some(version) = report
        .get("target")
        .and_then(|node| node.get("ptop"))
        .and_then(|node| node.get("version"))
        .and_then(Value::as_str)
    {
        if !version.is_empty() {
            out["ptop.version"] = json!(version);
        }
    }
    Ok(out)
}

/// Rewrite a captured raw ptop report into the flat profile contract.
/// Fail-open: already-flat or unparseable files are left untouched.
fn normalize_capture(path: &Path) {
    let Ok(raw) = fs::read_to_string(path) else {
        return;
    };
    let Ok(profile) = parse_ptop_report(&raw) else {
        return;
    };
    if let Ok(json) = serde_json::to_string(&profile) {
        let _ = fs::write(path, json);
    }
}

/// Spawn a background ptop capture to `out`; return the child PID for `meta.json`.
pub(crate) fn launch_capture(out: &Path) -> Result<u32, String> {
    let pid = *find_ollama_pids()
        .first()
        .ok_or("no ollama pid to capture")?;
    let file = File::create(out).map_err(|e| format!("create {}: {e}", out.display()))?;
    let mut cmd = ptop_command(pid, &capture_duration())
        .ok_or("ptop binary not found (set PTOP_BIN, or install to ~/.local/bin/ptop)")?;
    cmd.stdout(Stdio::from(file)).stderr(Stdio::null());
    let child = cmd.spawn().map_err(|e| format!("spawn ptop: {e}"))?;
    let primary = child.id();
    // Best-effort: also capture the dominant child process of this run's parent
    // when a build/test subcommand is driving the host. Fail-open on any error.
    let parent = parent_pid_of(std::process::id()).unwrap_or(0);
    let sidecar_target = if parent != 0 {
        dominant_child_pid(parent).unwrap_or(pid)
    } else {
        pid
    };
    let sidecar_out = out.with_file_name("resource_profile_raw.child.json");
    if let Ok(file) = File::create(&sidecar_out) {
        let Some(mut cmd) = ptop_command(sidecar_target, &capture_duration()) else {
            return Ok(primary);
        };
        cmd.stdout(Stdio::from(file)).stderr(Stdio::null());
        if let Ok(child) = cmd.spawn() {
            let _ = fs::write(
                out.with_file_name("resource_profile_raw.child.pid"),
                child.id().to_string(),
            );
        }
    }
    Ok(primary)
}

/// Wait for a single background capture file to contain non-empty JSON.
fn wait_for_one(out: &Path, capture_pid: Option<u32>, duration: Option<&str>) {
    let duration = duration
        .map(str::to_string)
        .unwrap_or_else(capture_duration);
    let secs = duration
        .strip_suffix('s')
        .and_then(|n| n.parse::<u64>().ok())
        .unwrap_or(60);
    let interval = std::time::Duration::from_millis(250);
    let deadline = std::time::Instant::now() + std::time::Duration::from_secs(secs);
    while std::time::Instant::now() < deadline {
        if let Ok(raw) = std::fs::read_to_string(out) {
            if !raw.trim().is_empty() {
                return;
            }
        }
        if let Some(pid) = capture_pid {
            if !process_alive(pid) {
                eprintln!("hkit ptop: capture pid {pid} exited without a profile");
                return;
            }
        }
        std::thread::sleep(interval);
    }
    eprintln!(
        "hkit ptop: capture at {} not complete after {}s",
        out.display(),
        secs
    );
}

/// Wait for the background capture to contain non-empty JSON, up to the
/// configured capture duration. Stops early if the capture process exits,
/// then normalizes the raw ptop reports into the flat profile contract.
pub(crate) fn wait_for_capture(out: &Path, capture_pid: Option<u32>, duration: Option<&str>) {
    wait_for_one(out, capture_pid, duration);
    normalize_capture(out);
    // Best-effort: also wait for the secondary (dominant child) capture.
    let dir = out.parent().unwrap_or_else(|| Path::new("."));
    let sidecar_pid_path = dir.join("resource_profile_raw.child.pid");
    let sidecar_out = dir.join("resource_profile_raw.child.json");
    if let Ok(pid_str) = fs::read_to_string(&sidecar_pid_path) {
        if let Ok(pid) = pid_str.trim().parse::<u32>() {
            wait_for_one(&sidecar_out, Some(pid), duration);
            normalize_capture(&sidecar_out);
        }
    }
    promote_child_samples(dir);
}

/// Promote the secondary (dominant child) capture into an extra OTLP span,
/// fail-open. Idempotent via a marker file.
fn promote_child_samples(dir: &Path) {
    let sidecar_out = dir.join("resource_profile_raw.child.json");
    let marker = dir.join("resource_profile_raw.child.appended");
    if marker.exists() {
        return;
    }
    if let Ok(raw) = fs::read_to_string(&sidecar_out) {
        if let Ok(value) = serde_json::from_str::<Value>(&raw) {
            if value.get("memory.rss_gb").is_some() {
                let meta_path = dir.join("meta.json");
                let tp = fs::read_to_string(&meta_path)
                    .ok()
                    .and_then(|raw| serde_json::from_str::<Value>(&raw).ok())
                    .and_then(|m| {
                        m.get("traceparent")
                            .and_then(Value::as_str)
                            .map(str::to_string)
                    })
                    .unwrap_or_default();
                if !tp.is_empty() {
                    let _ = append_resource_span(dir, &tp, &value);
                    let _ = fs::write(&marker, "1");
                }
            }
        }
    }
}

/// `/bin/kill -0` is a portable liveness probe that needs no libc crate.
fn process_alive(pid: u32) -> bool {
    std::process::Command::new("/bin/kill")
        .arg("-0")
        .arg(pid.to_string())
        .stdout(Stdio::null())
        .stderr(Stdio::null())
        .status()
        .map(|s| s.success())
        .unwrap_or(false)
}

/// Read the capture result left by the background process, if complete.
pub(crate) fn collect_capture(run_dir: &Path) -> Option<Value> {
    let raw = fs::read_to_string(run_dir.join("resource_profile.json")).ok()?;
    let value: Value = serde_json::from_str(&raw).ok()?;
    value.get("memory.rss_gb").and_then(Value::as_f64)?;
    promote_child_samples(run_dir);
    Some(value)
}

/// Append one `resource.profile` OTLP/JSON span to the run's trace file,
/// correlated to the run via the root `traceparent` from `meta.json`.
pub(crate) fn append_resource_span(
    run_dir: &Path,
    traceparent: &str,
    profile: &Value,
) -> Result<(), String> {
    let parts: Vec<&str> = traceparent.trim().split('-').collect();
    if parts.len() < 3 {
        return Err(format!("malformed traceparent: {traceparent}"));
    }
    let trace_id = parts[1];
    let parent_span_id = parts[2];
    let numbers = [
        "cpu.utilization_percent",
        "memory.rss_gb",
        "memory.vss_gb",
        "gpu.vram_gb",
        "heap.allocations_per_sec",
    ];
    let attrs: Vec<Value> = numbers
        .iter()
        .filter_map(|key| {
            profile
                .get(*key)
                .and_then(Value::as_f64)
                .map(|n| json!({"key": key, "value": {"doubleValue": n}}))
        })
        .collect();
    let mut attrs = attrs;
    if let Some(valid) = profile.get("single_slot_valid").and_then(Value::as_bool) {
        attrs.push(json!({
            "key": "single_slot_valid",
            "value": {"boolValue": valid},
        }));
    }
    let now = crate::util::now_epoch_secs() as u128 * 1_000_000_000;
    let span = json!({
        "name": "resource.profile",
        "traceId": trace_id,
        "spanId": derive_span_id(parent_span_id, "resource.profile"),
        "parentSpanId": parent_span_id,
        "flags": 1,
        "startTimeUnixNano": now.to_string(),
        "endTimeUnixNano": (now + 1_000_000).to_string(),
        "attributes": attrs,
        "events": [],
        "status": {"code": 1},
    });
    let payload = json!({
        "resourceSpans": [{
            "scopeSpans": [{
                "scope": {"name": "hkit.ptop"},
                "spans": [span],
            }],
            "resource": {"attributes": []},
        }]
    });
    let mut file = OpenOptions::new()
        .create(true)
        .append(true)
        .open(run_dir.join("trace.otlp.json"))
        .map_err(|e| format!("open trace: {e}"))?;
    let line = serde_json::to_string(&payload).map_err(|e| e.to_string())?;
    writeln!(file, "{line}").map_err(|e| format!("write trace: {e}"))
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::os::unix::fs::PermissionsExt;

    fn temp_dir(tag: &str) -> PathBuf {
        let dir = std::env::temp_dir().join(format!("hkit-ptop-{tag}-{}", std::process::id()));
        let _ = fs::remove_dir_all(&dir);
        let _ = fs::create_dir_all(&dir);
        dir
    }

    fn env_lock() -> std::sync::MutexGuard<'static, ()> {
        crate::tests::ENV_LOCK
            .lock()
            .unwrap_or_else(|e| e.into_inner())
    }

    fn install_fake_ptop(dir: &Path, script: &str) -> Result<PathBuf, String> {
        let bin = dir.join("ptop");
        fs::write(&bin, script).map_err(|e| format!("write fake ptop: {e}"))?;
        fs::set_permissions(&bin, fs::Permissions::from_mode(0o755))
            .map_err(|e| format!("chmod fake ptop: {e}"))?;
        Ok(bin)
    }

    #[test]
    fn local_worker_gate_only_blocks_local_agents() -> Result<(), String> {
        assert!(is_local_worker(RunAgent::Ornith));
        assert!(is_local_worker(RunAgent::Qwen));
        assert!(!is_local_worker(RunAgent::Centai));
        assert!(!is_local_worker(RunAgent::Opencode));
        Ok(())
    }

    #[test]
    fn parse_ptop_report_extracts_flat_contract() -> Result<(), String> {
        let raw = r#"ptop log prefix {"memory":{"rssBytes":{"max":12884901888}},"cpu":{"usagePct":{"mean":45.23456}},"target":{"ptop":{"version":"0.9.1"}}}"#;
        let profile = parse_ptop_report(raw).map_err(|err| err.to_string())?;
        assert_eq!(profile["memory.rss_gb"], json!(12.0));
        assert_eq!(profile["single_slot_valid"], json!(true));
        assert_eq!(profile["cpu.utilization_percent"], json!(45.2346));
        assert_eq!(profile["ptop.version"], json!("0.9.1"));
        let over_cap = r#"{"memory":{"rssBytes":{"max":32212254720}}}"#;
        let profile = parse_ptop_report(over_cap).map_err(|err| err.to_string())?;
        assert_eq!(profile["memory.rss_gb"], json!(30.0));
        assert_eq!(profile["single_slot_valid"], json!(false));
        assert!(parse_ptop_report("not json").is_err());
        assert!(parse_ptop_report(r#"{"cpu":{}}"#).is_err());
        Ok(())
    }

    #[test]
    fn find_pids_honours_injection_and_dedups() -> Result<(), String> {
        let _guard = env_lock();
        std::env::set_var("HKIT_PTOP_PIDS", "42, 42,not-a-pid,43");
        assert_eq!(find_ollama_pids(), vec![42, 43]);
        std::env::remove_var("HKIT_PTOP_PIDS");
        Ok(())
    }

    #[test]
    fn find_ptop_honours_explicit_override() -> Result<(), String> {
        let _guard = env_lock();
        let dir = temp_dir("bin");
        let bin = install_fake_ptop(&dir, "#!/bin/sh\nexit 0\n")?;
        std::env::set_var("PTOP_BIN", &bin);
        assert_eq!(find_ptop(), Some(bin));
        let missing = dir.join("missing-ptop");
        std::env::set_var("PTOP_BIN", &missing);
        assert_eq!(find_ptop(), None);
        std::env::remove_var("PTOP_BIN");
        let _ = fs::remove_dir_all(&dir);
        Ok(())
    }

    #[test]
    fn check_single_slot_blocks_multiple_models() -> Result<(), String> {
        let (ok, msg) = check_single_slot_with(Some(&[1, 2]));
        assert!(!ok);
        assert!(msg.contains("multiple"));
        Ok(())
    }

    #[test]
    fn check_single_slot_ok_with_no_model() -> Result<(), String> {
        let (ok, msg) = check_single_slot_with(Some(&[]));
        assert!(ok, "an idle host must pass the single-slot gate: {msg}");
        assert!(msg.contains("no local model"));
        Ok(())
    }

    #[test]
    fn check_single_slot_reads_direct_ptop_report() -> Result<(), String> {
        let _guard = env_lock();
        let dir = temp_dir("gate");
        let bin = install_fake_ptop(
            &dir,
            "#!/bin/sh\necho '{\"memory\":{\"rssBytes\":{\"max\":10737418240}},\"cpu\":{\"usagePct\":{\"mean\":1.0}}}'\n",
        )?;
        std::env::set_var("PTOP_BIN", &bin);
        let old_skip = std::env::var_os("HKIT_PTOP_SKIP_RSS");
        std::env::remove_var("HKIT_PTOP_SKIP_RSS");
        let (ok, msg) = check_single_slot_with(Some(&[42]));
        match old_skip {
            Some(value) => std::env::set_var("HKIT_PTOP_SKIP_RSS", value),
            None => std::env::remove_var("HKIT_PTOP_SKIP_RSS"),
        }
        std::env::remove_var("PTOP_BIN");
        assert!(ok, "direct ptop probe must pass under the cap: {msg}");
        assert!(msg.contains("10.0GB"), "{msg}");
        let _ = fs::remove_dir_all(&dir);
        Ok(())
    }

    #[test]
    fn capture_knobs_are_env_overridable() -> Result<(), String> {
        let _guard = env_lock();
        let dir = temp_dir("knobs");
        let bin = install_fake_ptop(&dir, "#!/bin/sh\nexit 0\n")?;
        std::env::set_var("PTOP_BIN", &bin);
        std::env::set_var("HKIT_PTOP_DURATION", "12s");
        std::env::set_var("HKIT_PTOP_NO_EBPF", "1");
        assert_eq!(capture_duration(), "12s");
        assert_eq!(ptop_flags(), vec!["--no-ebpf"]);
        let (resolved, args) = ptop_argv(42, &capture_duration()).ok_or("ptop argv")?;
        assert_eq!(resolved, bin);
        let expected = [
            "--for",
            "12s",
            "--pid",
            "42",
            "--probes",
            "cpu,memory",
            "--no-ebpf",
        ]
        .map(str::to_string)
        .to_vec();
        assert_eq!(args, expected);
        std::env::remove_var("HKIT_PTOP_NO_EBPF");
        let (_, plain_args) = ptop_argv(42, "12s").ok_or("ptop argv")?;
        let no_ebpf = plain_args
            .iter()
            .filter(|arg| arg.as_str() == "--no-ebpf")
            .count();
        assert_eq!(no_ebpf, usize::from(cfg!(target_os = "macos")));
        std::env::remove_var("HKIT_PTOP_DURATION");
        std::env::remove_var("PTOP_BIN");
        let _ = fs::remove_dir_all(&dir);
        Ok(())
    }

    #[test]
    fn wait_for_capture_returns_after_file_is_written() -> Result<(), String> {
        let _guard = env_lock();
        let dir = temp_dir("wait");
        fs::create_dir_all(&dir).map_err(|e| format!("create temp dir: {e:?}"))?;
        let out = dir.join("resource_profile_raw.json");
        std::env::set_var("HKIT_PTOP_DURATION", "2s");
        std::thread::spawn(move || {
            std::thread::sleep(std::time::Duration::from_millis(150));
            let _ = fs::write(&out, r#"{"memory.rss_gb": 1.0}"#);
        });
        wait_for_capture(&dir.join("resource_profile_raw.json"), None, None);
        std::env::remove_var("HKIT_PTOP_DURATION");
        // Promotion mirrors `run_end`: copy the completed raw capture.
        fs::copy(
            dir.join("resource_profile_raw.json"),
            dir.join("resource_profile.json"),
        )
        .map_err(|e| format!("promote capture: {e:?}"))?;
        assert!(collect_capture(&dir).is_some());
        let _ = fs::remove_dir_all(&dir);
        Ok(())
    }

    #[test]
    fn emit_span_is_readable_as_otlp_and_correlated() -> Result<(), String> {
        let dir = temp_dir("span");
        let profile = json!({
            "cpu.utilization_percent": 45.2,
            "memory.rss_gb": 12.5,
            "single_slot_valid": true,
        });
        append_resource_span(
            &dir,
            "00-4bf92f3577b34da6a3ce929d0e0e4736-00f067aa0ba902b7-01",
            &profile,
        )
        .map_err(|e| format!("append span: {e:?}"))?;
        let spans = hkit_core::otel::read_otlp_jsonl(&dir.join("trace.otlp.json"))
            .map_err(|e| format!("read otlp jsonl: {e:?}"))?;
        assert_eq!(spans.len(), 1);
        assert_eq!(spans[0]["name"], "resource.profile");
        assert_eq!(spans[0]["traceId"], "4bf92f3577b34da6a3ce929d0e0e4736");
        assert_eq!(spans[0]["parentSpanId"], "00f067aa0ba902b7");
        let span_id = spans[0]["spanId"].as_str().unwrap_or_default();
        assert_eq!(span_id.len(), 16, "spanId must be 16 hex chars: {span_id}");
        assert!(span_id.chars().all(|c| c.is_ascii_hexdigit()));
        assert_ne!(span_id, "00f067aa0ba902b7");
        assert_eq!(hkit_core::otel::attr_i64(&spans[0], "memory.rss_gb"), 12);
        let _ = fs::remove_dir_all(&dir);
        Ok(())
    }
}
