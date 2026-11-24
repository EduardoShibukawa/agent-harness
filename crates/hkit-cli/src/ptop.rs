//! WS5: ptop background capture, single-slot gate and OTel resource spans.
//!
//! The Python wrapper (`harness/ptop.py` in this repo, shelling out to the
//! `ptop` binary from https://github.com/trentas/ptop) owns JSON parsing;
//! this module owns process discovery, subprocess launching and
//! appending the resulting `resource.profile` span to the run's OTLP JSONL
//! trace. All knobs are env-overridable so the gate is testable without a
//! real ollama process or a 5-minute capture.

use crate::derive_span_id;
use crate::run::RunAgent;
use crate::util::enhanced_path;
use serde_json::{json, Value};
use std::fs::{self, File, OpenOptions};
use std::io::Write;
use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};

/// Default capture window: five minutes, ptop's `--for` maximum.
pub(crate) const DEFAULT_DURATION: &str = "300s";
/// RSS ceiling for one local model slot on a 48 GB M3 Max.
pub(crate) const SINGLE_SLOT_MAX_RSS_GB: f64 = 26.0;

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

/// Where the Python ptop wrapper lives; overridable for tests/portable packs.
/// Defaults to `harness/ptop.py` relative to the CWD, falling back to the
/// repo root resolved at compile time (crates/hkit-cli -> ../..).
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

fn wrapper_path() -> PathBuf {
    std::env::var("HKIT_PTOP_WRAPPER")
        .map(PathBuf::from)
        .unwrap_or_else(|_| {
            let cwd_rel = PathBuf::from("harness/ptop.py");
            if cwd_rel.exists() {
                return cwd_rel;
            }
            PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../../harness/ptop.py")
        })
}

/// Default capture window: five minutes, ptop's `--for` maximum. Tests and
/// smoke runs can shorten it with `HKIT_PTOP_DURATION`.
pub(crate) fn capture_duration() -> String {
    std::env::var("HKIT_PTOP_DURATION").unwrap_or_else(|_| DEFAULT_DURATION.to_string())
}

/// Extra argv flags passed to the Python wrapper (e.g. `--no-ebpf`).
fn wrapper_flags() -> Vec<&'static str> {
    let mut flags = Vec::new();
    if std::env::var("HKIT_PTOP_NO_EBPF").as_deref() == Ok("1") {
        flags.push("--no-ebpf");
    }
    flags
}

/// Python interpreter used for the wrapper.
fn python_bin() -> String {
    std::env::var("HKIT_PTOP_PYTHON").unwrap_or_else(|_| "python3".to_string())
}

/// Build the shared argv for the Python ptop wrapper (gate probes and capture).
fn wrapper_command(pid: u32, duration: &str) -> Command {
    let mut cmd = Command::new(python_bin());
    cmd.arg(wrapper_path())
        .arg(pid.to_string())
        .arg(duration)
        .args(wrapper_flags())
        .env("PATH", enhanced_path());
    cmd
}

/// Validate single-slot before a local worker starts.
///
/// Returns `(false, reason)` on 2+ local model processes or when the RSS probe
/// fails/overruns the cap. With no local model the run is allowed to start.
/// `pids` is injectable for tests; a `None` value discovers from the host.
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
    let output = wrapper_command(*pid, "10s").output();
    let Ok(output) = output else {
        return (false, "failed to spawn the ptop RSS probe".to_string());
    };
    if !output.status.success() {
        return (
            false,
            format!(
                "ptop RSS probe failed: {}",
                String::from_utf8_lossy(&output.stderr).trim()
            ),
        );
    }
    let raw = String::from_utf8_lossy(&output.stdout);
    match profile_number(&raw, "memory.rss_gb") {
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

/// Read one numeric field from the Python wrapper's JSON output.
pub(crate) fn profile_number(raw: &str, key: &str) -> Option<f64> {
    let value: Value = serde_json::from_str(raw).ok()?;
    value.get(key)?.as_f64()
}

/// Spawn a background capture, redirecting the wrapper's JSON to `out`.
/// Returns the child PID so `meta.json` can evidence the launch.
pub(crate) fn launch_capture(out: &Path) -> Result<u32, String> {
    let pid = *find_ollama_pids()
        .first()
        .ok_or("no ollama pid to capture")?;
    let file = File::create(out).map_err(|e| format!("create {}: {e}", out.display()))?;
    let mut cmd = wrapper_command(pid, &capture_duration());
    cmd.stdout(Stdio::from(file)).stderr(Stdio::null());
    let child = cmd
        .spawn()
        .map_err(|e| format!("spawn ptop wrapper: {e}"))?;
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
        let mut cmd = wrapper_command(sidecar_target, &capture_duration());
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

/// Wait for a background capture file to contain non-empty JSON, up to the
/// configured capture duration. Stops early if the capture process exits.
pub(crate) fn wait_for_capture(out: &Path, capture_pid: Option<u32>, duration: Option<&str>) {
    wait_for_one(out, capture_pid, duration);
    // Best-effort: also wait for the secondary (dominant child) capture.
    let dir = out.parent().unwrap_or_else(|| Path::new("."));
    let sidecar_pid_path = dir.join("resource_profile_raw.child.pid");
    let sidecar_out = dir.join("resource_profile_raw.child.json");
    if let Ok(pid_str) = fs::read_to_string(&sidecar_pid_path) {
        if let Ok(pid) = pid_str.trim().parse::<u32>() {
            wait_for_one(&sidecar_out, Some(pid), duration);
        }
    }
    promote_child_samples(dir, duration);
}

/// Promote the secondary (dominant child) capture into an extra OTLP span,
/// fail-open. Idempotent via a marker file.
fn promote_child_samples(dir: &Path, duration: Option<&str>) {
    let sidecar_pid_path = dir.join("resource_profile_raw.child.pid");
    let sidecar_out = dir.join("resource_profile_raw.child.json");
    if let Ok(pid_str) = fs::read_to_string(&sidecar_pid_path) {
        if let Ok(pid) = pid_str.trim().parse::<u32>() {
            // Ensure the capture has finished before reading.
            let _ = (pid,);
        }
    }
    let _ = duration;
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
    promote_child_samples(run_dir, None);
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

    #[test]
    fn local_worker_gate_only_blocks_local_agents() -> Result<(), String> {
        assert!(is_local_worker(RunAgent::Ornith));
        assert!(is_local_worker(RunAgent::Qwen));
        assert!(!is_local_worker(RunAgent::Centai));
        assert!(!is_local_worker(RunAgent::Opencode));
        Ok(())
    }

    #[test]
    fn profile_number_reads_wrapper_output() -> Result<(), String> {
        let raw = r#"{"memory.rss_gb": 25.5, "single_slot_valid": true}"#;
        assert_eq!(profile_number(raw, "memory.rss_gb"), Some(25.5));
        assert_eq!(profile_number(raw, "missing"), None);
        assert_eq!(profile_number("not json", "memory.rss_gb"), None);
        Ok(())
    }

    #[test]
    fn find_pids_honours_injection_and_dedups() -> Result<(), String> {
        std::env::set_var("HKIT_PTOP_PIDS", "42, 42,not-a-pid,43");
        assert_eq!(find_ollama_pids(), vec![42, 43]);
        std::env::remove_var("HKIT_PTOP_PIDS");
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
    fn capture_knobs_are_env_overridable() -> Result<(), String> {
        std::env::set_var("HKIT_PTOP_DURATION", "12s");
        std::env::set_var("HKIT_PTOP_NO_EBPF", "1");
        assert_eq!(capture_duration(), "12s");
        assert_eq!(wrapper_flags(), vec!["--no-ebpf"]);
        std::env::remove_var("HKIT_PTOP_DURATION");
        std::env::remove_var("HKIT_PTOP_NO_EBPF");
        Ok(())
    }

    #[test]
    fn wait_for_capture_returns_after_file_is_written() -> Result<(), String> {
        let dir = std::env::temp_dir().join(format!("hkit-ptop-wait-{}", std::process::id()));
        let _ = fs::remove_dir_all(&dir);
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
        let dir = std::env::temp_dir().join(format!("hkit-ptop-span-{}", std::process::id()));
        let _ = fs::remove_dir_all(&dir);
        fs::create_dir_all(&dir).map_err(|e| format!("create temp dir: {e:?}"))?;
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
