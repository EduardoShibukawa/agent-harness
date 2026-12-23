//! `hkit autoresearch check|run` (AH-I011-S01): the thin shell around
//! `hkit_core::autoresearch`. `run` works in a disposable copy of the repo,
//! tries each candidate patch, keeps or reverts, and writes the ledger.

use crate::cli::AutoresearchAction;
use hkit_core::autoresearch::{
    decide, ledger_row, median, parse_program, scope_verdict, Decision, Program, Verdict,
    LEDGER_HEADER,
};
use std::collections::BTreeMap;
use std::fs;
use std::io::{Read, Write};
use std::os::unix::process::CommandExt;
use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};
use std::time::{Duration, Instant};

pub(crate) fn run(action: AutoresearchAction) -> u8 {
    match action {
        AutoresearchAction::Check { program } => match load(&program) {
            Ok((_, hash)) => {
                println!("{hash}");
                0
            }
            Err(e) => {
                eprintln!("hkit autoresearch: invalid contract: {e}");
                2
            }
        },
        AutoresearchAction::Run {
            program,
            repo,
            candidates,
            out,
        } => match Supervisor::start(&program, &repo, &candidates, &out) {
            Ok(mut s) => s.run_all(),
            Err((code, e)) => {
                eprintln!("hkit autoresearch: {e}");
                code
            }
        },
    }
}

fn load(path: &Path) -> Result<(Program, String), String> {
    let text = fs::read_to_string(path).map_err(|e| format!("{}: {e}", path.display()))?;
    parse_program(&text)
}

/// Outcome of one child command.
enum Child {
    Done { ok: bool, stdout: String },
    TimedOut,
}

/// Run `sh -c cmd` in `dir`, in its own process group, until `deadline`.
/// The whole group is killed afterwards, so nothing it started outlives it.
fn run_child(dir: &Path, cmd: &str, deadline: Instant) -> Child {
    let spawned = Command::new("sh")
        .args(["-c", cmd])
        .current_dir(dir)
        .stdin(Stdio::null())
        .stdout(Stdio::piped())
        .stderr(Stdio::null())
        .process_group(0)
        .spawn();
    let Ok(mut child) = spawned else {
        return Child::Done {
            ok: false,
            stdout: String::new(),
        };
    };
    let pgid = child.id();
    let reader = child.stdout.take().map(|mut out| {
        std::thread::spawn(move || {
            let mut s = String::new();
            let _ = out.read_to_string(&mut s);
            s
        })
    });
    let status = loop {
        match child.try_wait() {
            Ok(Some(status)) => break Some(status),
            Ok(None) if Instant::now() < deadline => std::thread::sleep(Duration::from_millis(20)),
            _ => break None,
        }
    };
    kill_group(pgid);
    let _ = child.wait();
    let stdout = reader.and_then(|r| r.join().ok()).unwrap_or_default();
    match status {
        Some(s) => Child::Done {
            ok: s.success(),
            stdout,
        },
        None => Child::TimedOut,
    }
}

fn kill_group(pgid: u32) {
    let _ = Command::new("kill")
        .args(["-KILL", "--", &format!("-{pgid}")])
        .stderr(Stdio::null())
        .status();
}

fn git(dir: &Path, args: &[&str]) -> Result<String, String> {
    let out = Command::new("git")
        .args([
            "-c",
            "user.name=hkit-autoresearch",
            "-c",
            "user.email=autoresearch@localhost",
        ])
        .args(args)
        .current_dir(dir)
        .output()
        .map_err(|e| format!("git: {e}"))?;
    if out.status.success() {
        Ok(String::from_utf8_lossy(&out.stdout).into_owned())
    } else {
        Err(format!(
            "git {}: {}",
            args.join(" "),
            String::from_utf8_lossy(&out.stderr).trim()
        ))
    }
}

/// Copy `src` into `dst` (files and directories), leaving out a top-level `.git`.
fn copy_tree(src: &Path, dst: &Path, top: bool) -> std::io::Result<()> {
    fs::create_dir_all(dst)?;
    for entry in fs::read_dir(src)? {
        let entry = entry?;
        let name = entry.file_name();
        if top && name == ".git" {
            continue;
        }
        let kind = entry.file_type()?;
        if kind.is_dir() {
            copy_tree(&entry.path(), &dst.join(&name), false)?;
        } else if kind.is_file() {
            fs::copy(entry.path(), dst.join(&name))?;
        }
    }
    Ok(())
}

/// Read the metric at a dotted `path` from the last non-empty stdout line.
fn read_metric(stdout: &str, path: &str) -> Option<f64> {
    let last = stdout.lines().rev().find(|l| !l.trim().is_empty())?;
    let json: serde_json::Value = serde_json::from_str(last.trim()).ok()?;
    path.split('.')
        .try_fold(&json, |v, key| v.get(key))?
        .as_f64()
}

struct Supervisor {
    program: Program,
    contract: PathBuf,
    contract_rel: Option<String>,
    hash: String,
    candidates: Vec<PathBuf>,
    out: PathBuf,
    best: PathBuf,
    cand: PathBuf,
    stdout_log: fs::File,
    ledger: fs::File,
    started: Instant,
    best_median: Option<f64>,
    counts: BTreeMap<&'static str, u32>,
}

impl Supervisor {
    fn start(contract: &Path, repo: &Path, cands: &Path, out: &Path) -> Result<Self, (u8, String)> {
        let (program, hash) = load(contract).map_err(|e| (2, e))?;
        let io = |e: std::io::Error| (1, e.to_string());
        let repo_abs = repo.canonicalize().map_err(io)?;
        let contract_abs = contract.canonicalize().map_err(io)?;
        let contract_rel = contract_abs
            .strip_prefix(&repo_abs)
            .ok()
            .map(|p| p.to_string_lossy().into_owned());
        let mut candidates: Vec<PathBuf> = fs::read_dir(cands)
            .map_err(io)?
            .filter_map(|e| e.ok().map(|e| e.path()))
            .filter(|p| p.extension().is_some_and(|x| x == "patch"))
            .collect();
        candidates.sort();
        fs::create_dir_all(out.join("kept")).map_err(io)?;
        let out = out.canonicalize().map_err(io)?;
        let best = out.join("tree");
        if best.exists() {
            return Err((1, format!("{} already exists", best.display())));
        }
        copy_tree(&repo_abs, &best, true).map_err(io)?;
        let init = |args: &[&str]| git(&best, args).map_err(|e| (1, e));
        init(&["init", "-q"])?;
        init(&["add", "-A"])?;
        init(&["commit", "-q", "-m", "autoresearch: baseline"])?;
        let mut ledger = fs::File::create(out.join("results.tsv")).map_err(io)?;
        writeln!(ledger, "{LEDGER_HEADER}").map_err(io)?;
        Ok(Self {
            program,
            contract: contract_abs,
            contract_rel,
            hash,
            candidates,
            stdout_log: fs::File::create(out.join("stdout.log")).map_err(io)?,
            cand: out.join("cand"),
            best,
            out,
            ledger,
            started: Instant::now(),
            best_median: None,
            counts: BTreeMap::new(),
        })
    }

    fn say(&mut self, line: &str) {
        println!("{line}");
        let _ = writeln!(self.stdout_log, "{line}");
    }

    fn run_all(&mut self) -> u8 {
        let job = Duration::from_secs(self.program.job_budget_s);
        let max = self.program.max_iterations as usize;
        let candidates = self.candidates.clone();
        let mut iterations = 0u32;
        for patch in candidates.iter().take(max) {
            if self.started.elapsed() >= job {
                self.say(&format!(
                    "job_budget_s {} reached",
                    self.program.job_budget_s
                ));
                break;
            }
            match load(&self.contract) {
                Ok((_, h)) if h == self.hash => {}
                _ => {
                    self.say("contract changed during the run; stopping");
                    return 2;
                }
            }
            iterations += 1;
            self.iteration(iterations, patch);
        }
        let _ = git(&self.best, &["worktree", "prune"]);
        let result = serde_json::json!({
            "contract_hash": self.hash,
            "iterations": iterations,
            "verdicts": self.counts,
            "best_median": self.best_median,
        });
        self.say(&format!("AH_AUTORESEARCH_RESULT {result}"));
        0
    }

    fn iteration(&mut self, iter: u32, patch: &Path) {
        let t0 = Instant::now();
        let started_at = crate::format_utc_iso(crate::now_epoch_secs());
        let name = patch
            .file_name()
            .map(|n| n.to_string_lossy().into_owned())
            .unwrap_or_default();
        let budget = Duration::from_secs(self.program.iteration_budget_s);
        let job_left =
            Duration::from_secs(self.program.job_budget_s).saturating_sub(self.started.elapsed());
        let deadline = t0 + budget.min(job_left);
        let d = self.try_candidate(patch, deadline);
        if d.verdict == Verdict::Keep {
            match self.keep(name.trim_end_matches(".patch")) {
                Ok(()) => self.best_median = d.cand_median,
                Err(e) => self.say(&format!("keep failed: {e}")),
            }
        }
        let _ = fs::remove_dir_all(&self.cand);
        let _ = git(&self.best, &["worktree", "prune"]);
        *self.counts.entry(d.verdict.as_str()).or_default() += 1;
        let row = ledger_row(iter, &started_at, &name, &d, t0.elapsed().as_secs_f64());
        let _ = writeln!(self.ledger, "{row}");
        self.say(&format!(
            "iter {iter} {name}: {} ({})",
            d.verdict.as_str(),
            d.reason
        ));
    }

    fn try_candidate(&mut self, patch: &Path, deadline: Instant) -> Decision {
        let crash = |r: String| Decision::without_samples(Verdict::Crash, r);
        let cand = self.cand.to_string_lossy().into_owned();
        if let Err(e) = git(
            &self.best,
            &["worktree", "add", "-q", "--detach", &cand, "HEAD"],
        ) {
            return crash(e);
        }
        let patch_abs = patch.canonicalize().unwrap_or_else(|_| patch.to_path_buf());
        if let Err(e) = git(&self.cand, &["apply", &patch_abs.to_string_lossy()]) {
            return crash(format!("patch does not apply: {e}"));
        }
        if let Err(reason) = self.scope(true) {
            return Decision::without_samples(Verdict::Scope, reason);
        }
        // Gates and the candidate's bench run the candidate's code, which can
        // write to the tree; check scope again after each of them.
        let rescope = |s: &Self, step: &str| {
            s.scope(false)
                .err()
                .map(|r| Decision::without_samples(Verdict::Scope, format!("after {step}: {r}")))
        };
        let timeout = || {
            let b = self.program.iteration_budget_s;
            Decision::without_samples(Verdict::Timeout, format!("iteration_budget_s {b} exceeded"))
        };
        for gate in &self.program.gate_cmds {
            match run_child(&self.cand, gate, deadline) {
                Child::TimedOut => return timeout(),
                Child::Done { ok: false, .. } => {
                    return Decision::without_samples(
                        Verdict::Revert,
                        format!("gate failed: {gate}"),
                    )
                }
                Child::Done { ok: true, .. } => {}
            }
            if let Some(d) = rescope(self, "gate") {
                return d;
            }
        }
        let (mut best, mut cands) = (Vec::new(), Vec::new());
        for rep in 0..self.program.reps {
            let order = if rep % 2 == 0 {
                [false, true]
            } else {
                [true, false]
            };
            for is_cand in order {
                let dir = if is_cand { &self.cand } else { &self.best };
                let stdout = match run_child(dir, &self.program.bench_cmd, deadline) {
                    Child::TimedOut => return timeout(),
                    Child::Done { ok: false, .. } => return crash("bench_cmd failed".into()),
                    Child::Done { ok: true, stdout } => stdout,
                };
                if is_cand {
                    if let Some(d) = rescope(self, "bench") {
                        return d;
                    }
                }
                let Some(v) = read_metric(&stdout, &self.program.metric.path) else {
                    return crash(format!("bench output has no {}", self.program.metric.path));
                };
                if is_cand {
                    cands.push(v)
                } else {
                    best.push(v)
                }
            }
        }
        self.best_median = Some(median(&best));
        decide(
            &best,
            &cands,
            self.program.metric.direction,
            self.program.min_gain,
        )
    }

    /// Changed and untracked paths in the candidate tree, and frozen hashes.
    /// Right after the patch, any untracked file is out of scope; after a gate
    /// or bench, untracked files (build output) are allowed unless frozen.
    fn scope(&self, untracked_counts: bool) -> Result<(), String> {
        let status = git(&self.cand, &["status", "--porcelain", "-uall"])?;
        let (mut changed, mut untracked) = (Vec::new(), Vec::new());
        for line in status.lines().filter(|l| l.len() > 3) {
            let path = line[3..].rsplit(" -> ").next().unwrap_or("").to_string();
            if line.starts_with("??") {
                untracked.push(path)
            } else {
                changed.push(path)
            }
        }
        let mut program = self.program.clone();
        program.frozen.extend(self.contract_rel.clone());
        let tracked = git(&self.best, &["ls-files"])?;
        let paths: Vec<&str> = tracked
            .lines()
            .chain(untracked.iter().map(String::as_str))
            .collect();
        let hashes = |root: &Path| -> BTreeMap<String, String> {
            paths
                .iter()
                .filter(|p| program.is_frozen(p))
                .map(|p| {
                    let h = fs::read(root.join(p))
                        .map(|b| blake3::hash(&b).to_hex().to_string())
                        .unwrap_or_else(|_| "missing".into());
                    (p.to_string(), h)
                })
                .collect()
        };
        let no_untracked: &[String] = &[];
        scope_verdict(
            &program,
            &changed,
            if untracked_counts {
                &untracked
            } else {
                no_untracked
            },
            &hashes(&self.best),
            &hashes(&self.cand),
        )
    }

    /// Commit only `target_file`, move the best tree to it, and save the patch.
    fn keep(&mut self, name: &str) -> Result<(), String> {
        let target = self.program.target_file.clone();
        git(&self.cand, &["add", "--", &target])?;
        git(
            &self.cand,
            &["commit", "-q", "-m", &format!("autoresearch: keep {name}")],
        )?;
        let touched = git(&self.cand, &["diff", "--name-only", "HEAD~1", "HEAD"])?;
        if touched.lines().any(|p| p != target) {
            return Err(format!("kept commit touches more than {target}"));
        }
        let sha = git(&self.cand, &["rev-parse", "HEAD"])?;
        let sha = sha.trim();
        git(&self.best, &["reset", "-q", "--hard", sha])?;
        let kept = self.out.join("kept").to_string_lossy().into_owned();
        git(&self.best, &["format-patch", "-q", "-1", sha, "-o", &kept]).map(|_| ())
    }
}
