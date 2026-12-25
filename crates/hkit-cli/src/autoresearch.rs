//! `hkit autoresearch check|run` (AH-I011-S01): the thin shell around
//! `hkit_core::autoresearch`. `run` works in a disposable copy of the repo,
//! tries each candidate (a patch, or a model's proposal), keeps or reverts, and
//! writes the ledger.

#[path = "autoresearch_proposer.rs"]
mod proposer;

use crate::cli::AutoresearchAction;
use hkit_core::autoresearch::{
    contract_prose, credential_paths, decide, ledger_row, median, parse_program, scope_verdict,
    seatbelt_profile, Decision, Program, Verdict, LEDGER_HEADER,
};
use hkit_core::autoresearch_proposer::Proposer;
use proposer::ModelProposer;
use std::collections::BTreeMap;
use std::ffi::OsString;
use std::fs;
use std::io::{Read, Write};
use std::os::unix::process::CommandExt;
use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};
use std::time::{Duration, Instant};

pub(crate) fn run(action: AutoresearchAction) -> u8 {
    match action {
        AutoresearchAction::Check { program: path } => {
            let checked = load(&path).and_then(|(program, hash, prose)| {
                proposer::check_first_prompt(&program, &prose, &path).map(|()| hash)
            });
            match checked {
                Ok(hash) => {
                    println!("{hash}");
                    0
                }
                Err(e) => {
                    eprintln!("hkit autoresearch: invalid contract: {e}");
                    2
                }
            }
        }
        AutoresearchAction::Run {
            program,
            repo,
            candidates,
            out,
            require_isolation,
        } => match Supervisor::start(
            &program,
            &repo,
            candidates.as_deref(),
            &out,
            require_isolation,
        ) {
            Ok(mut s) => s.run_all(),
            Err((code, e)) => {
                eprintln!("hkit autoresearch: {e}");
                code
            }
        },
    }
}

/// The contract's program, hash and prose.
fn load(path: &Path) -> Result<(Program, String, String), String> {
    let text = fs::read_to_string(path).map_err(|e| format!("{}: {e}", path.display()))?;
    let (program, hash) = parse_program(&text)?;
    Ok((program, hash, contract_prose(&text).to_string()))
}

/// Outcome of one child command.
enum Child {
    Done { code: Option<i32>, stdout: String },
    TimedOut,
}

/// Run `sh -c cmd` in `dir`, in its own process group, until `deadline`, with
/// only the variables in `env`, under the Seatbelt `profile` when there is one.
fn run_child(
    dir: &Path,
    cmd: &str,
    deadline: Instant,
    env: &[(OsString, OsString)],
    profile: Option<&str>,
) -> Child {
    let mut command = match profile {
        Some(p) => {
            let mut c = Command::new(SANDBOX_EXEC);
            c.args(["-p", p, "sh", "-c", cmd]);
            c
        }
        None => {
            let mut c = Command::new("sh");
            c.args(["-c", cmd]);
            c
        }
    };
    command
        .current_dir(dir)
        .env_clear()
        .envs(env.iter().map(|(k, v)| (k, v)));
    run_group(command, deadline, false)
}

/// Run `command` in its own process group until `deadline`. The whole group is
/// killed afterwards, so nothing it started outlives it, unless `background`:
/// then what a successful command left running stays up and stdout is dropped.
fn run_group(mut command: Command, deadline: Instant, background: bool) -> Child {
    let spawned = command
        .stdin(Stdio::null())
        .stdout(if background {
            Stdio::null()
        } else {
            Stdio::piped()
        })
        .stderr(Stdio::null())
        .process_group(0)
        .spawn();
    let Ok(mut child) = spawned else {
        return Child::Done {
            code: None,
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
    if !(background && status.is_some_and(|s| s.success())) {
        kill_group(pgid);
    }
    let _ = child.wait();
    let stdout = reader.and_then(|r| r.join().ok()).unwrap_or_default();
    match status {
        Some(s) => Child::Done {
            code: s.code(),
            stdout,
        },
        None => Child::TimedOut,
    }
}

const SANDBOX_EXEC: &str = "/usr/bin/sandbox-exec";

/// The forms of an absolute path the sandbox must match: as given and, for
/// macOS's `/private` aliases, also without that prefix (SBPL does not
/// canonicalize).
fn path_forms(p: &Path) -> Vec<String> {
    let s = p.to_string_lossy().into_owned();
    let mut out = vec![s.clone()];
    if let Some(rest) = s.strip_prefix("/private") {
        if rest.starts_with("/var/") || rest.starts_with("/tmp/") {
            out.push(rest.to_string());
        }
    }
    out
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

/// One candidate edit.
enum Change<'a> {
    Patch(&'a Path),
    /// The whole new `target_file`.
    File(String),
}

/// The last non-empty stdout line, cut to a ledger-sized reason.
fn last_line(stdout: &str) -> String {
    let last = stdout.lines().rev().find(|l| !l.trim().is_empty());
    last.unwrap_or("no output").chars().take(120).collect()
}

struct Supervisor {
    program: Program,
    contract: PathBuf,
    contract_rel: Option<String>,
    hash: String,
    candidates: Vec<PathBuf>,
    /// `None` when the candidates are the patch files.
    proposer: Option<ModelProposer>,
    out: PathBuf,
    best: PathBuf,
    cand: PathBuf,
    stdout_log: fs::File,
    ledger: fs::File,
    started: Instant,
    best_median: Option<f64>,
    counts: BTreeMap<&'static str, u32>,
    /// Seatbelt profiles for code run in the candidate and in the best tree;
    /// `None` where Seatbelt does not exist (the post-run checks still apply).
    cand_profile: Option<String>,
    best_profile: Option<String>,
    /// The cleaned environment gates and benches start with.
    env: Vec<(OsString, OsString)>,
}

impl Supervisor {
    fn start(
        contract: &Path,
        repo: &Path,
        cands: Option<&Path>,
        out: &Path,
        require_isolation: bool,
    ) -> Result<Self, (u8, String)> {
        let (program, hash, prose) = load(contract).map_err(|e| (2, e))?;
        if require_isolation && !cfg!(target_os = "macos") {
            let e =
                "--require-isolation: Seatbelt is macOS-only; candidate code would run unisolated";
            return Err((2, e.into()));
        }
        let io = |e: std::io::Error| (1, e.to_string());
        let repo_abs = repo.canonicalize().map_err(io)?;
        let contract_abs = contract.canonicalize().map_err(io)?;
        let contract_rel = contract_abs
            .strip_prefix(&repo_abs)
            .ok()
            .map(|p| p.to_string_lossy().into_owned());
        let mut candidates = Vec::new();
        if program.proposer == Proposer::Patches {
            let cands = cands.ok_or((2, "kind: patches needs --candidates".to_string()))?;
            candidates = fs::read_dir(cands)
                .map_err(io)?
                .filter_map(|e| e.ok().map(|e| e.path()))
                .filter(|p| p.extension().is_some_and(|x| x == "patch"))
                .collect();
            candidates.sort();
        }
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
        let (cand_profile, best_profile) =
            sandbox_profiles(&program, &out, &best, &contract_abs).map_err(|e| (2, e))?;
        let env: Vec<(OsString, OsString)> = std::env::vars_os()
            .filter(|(k, _)| k.to_str().is_some_and(|k| program.env_allowed(k)))
            .collect();
        let proposer = match &program.proposer {
            Proposer::Patches => None,
            Proposer::OpenaiCompatible(endpoint) => {
                let prompts = out.join("prompts");
                fs::create_dir_all(&prompts).map_err(io)?;
                let mut env = env.clone();
                env.push(("AR_OUT_DIR".into(), out.clone().into()));
                Some(ModelProposer {
                    endpoint: endpoint.clone(),
                    prose,
                    dir: contract_abs.parent().unwrap_or(&repo_abs).to_path_buf(),
                    env,
                    prompts,
                    rows: Vec::new(),
                })
            }
        };
        Ok(Self {
            env,
            proposer,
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
            cand_profile,
            best_profile,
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
        let planned = match self.proposer {
            Some(_) => max,
            None => candidates.len().min(max),
        };
        let mut iterations = 0u32;
        for i in 0..planned {
            if self.started.elapsed() >= job {
                self.say(&format!(
                    "job_budget_s {} reached",
                    self.program.job_budget_s
                ));
                break;
            }
            match load(&self.contract) {
                Ok((_, h, _)) if h == self.hash => {}
                _ => {
                    self.say("contract changed during the run; stopping");
                    return 2;
                }
            }
            iterations += 1;
            if let Err(e) = self.iteration(iterations, candidates.get(i)) {
                self.say(&e);
                return 2;
            }
        }
        let _ = git(&self.best, &["worktree", "prune"]);
        let result = serde_json::json!({
            "contract_hash": self.hash,
            "iterations": iterations,
            "verdicts": self.counts,
            "best_median": self.best_median,
            "isolation": if self.cand_profile.is_some() { "seatbelt" } else { "none" },
        });
        self.say(&format!("AH_AUTORESEARCH_RESULT {result}"));
        0
    }

    /// Try one patch, or without one a proposal of the model. `Err` stops the run.
    fn iteration(&mut self, iter: u32, patch: Option<&PathBuf>) -> Result<(), String> {
        let t0 = Instant::now();
        let started_at = crate::format_utc_iso(crate::now_epoch_secs());
        let mut hypothesis = String::new();
        let (name, change) = match (&self.proposer, patch) {
            (Some(proposer), _) => {
                let target = &self.program.target_file;
                let best = fs::read_to_string(self.best.join(target))
                    .map_err(|e| format!("target_file {target}: {e}"))?;
                let job_end = self.started + Duration::from_secs(self.program.job_budget_s);
                let answer = proposer.propose(iter, target, &best, job_end)?;
                hypothesis = answer.hypothesis;
                (format!("model:{iter}"), answer.file.map(Change::File))
            }
            (None, Some(patch)) => {
                let name = patch.file_name().unwrap_or_default().to_string_lossy();
                (name.into_owned(), Ok(Change::Patch(patch)))
            }
            (None, None) => return Err("no candidate for this iteration".into()),
        };
        let budget = Duration::from_secs(self.program.iteration_budget_s);
        let job_left =
            Duration::from_secs(self.program.job_budget_s).saturating_sub(self.started.elapsed());
        // The proposer has its own limits; gates and benches get the whole budget.
        let deadline = Instant::now() + budget.min(job_left);
        let d = match change {
            Ok(change) => self.try_candidate(&change, deadline),
            Err(reason) => Decision::without_samples(Verdict::NoProposal, reason),
        };
        if d.verdict == Verdict::Keep {
            match self.keep(name.trim_end_matches(".patch")) {
                Ok(()) => self.best_median = d.cand_median,
                Err(e) => self.say(&format!("keep failed: {e}")),
            }
        }
        let _ = fs::remove_dir_all(&self.cand);
        let _ = git(&self.best, &["worktree", "prune"]);
        // Where no sandbox stops it, candidate code may have written to the
        // best tree; the verdict is already SCOPE, and the next iteration
        // starts from the last committed best. If that reset fails, the next
        // candidate would start from a tree this one changed, so the run stops
        // after this row.
        let restored = git(&self.best, &["reset", "-q", "--hard", "HEAD"]);
        *self.counts.entry(d.verdict.as_str()).or_default() += 1;
        let seconds = t0.elapsed().as_secs_f64();
        let row = ledger_row(iter, &started_at, &name, &d, seconds, &hypothesis);
        writeln!(self.ledger, "{row}").map_err(|e| format!("ledger write failed: {e}"))?;
        if let Some(proposer) = &mut self.proposer {
            proposer.rows.push(row);
        }
        self.say(&format!(
            "iter {iter} {name}: {} ({})",
            d.verdict.as_str(),
            d.reason
        ));
        restored
            .map(|_| ())
            .map_err(|e| format!("could not restore the best tree: {e}"))
    }

    fn try_candidate(&mut self, change: &Change, deadline: Instant) -> Decision {
        let crash = |r: String| Decision::without_samples(Verdict::Crash, r);
        let cand = self.cand.to_string_lossy().into_owned();
        if let Err(e) = git(
            &self.best,
            &["worktree", "add", "-q", "--detach", &cand, "HEAD"],
        ) {
            return crash(e);
        }
        let applied = match change {
            Change::Patch(patch) => {
                let patch_abs = patch.canonicalize().unwrap_or_else(|_| patch.to_path_buf());
                git(&self.cand, &["apply", &patch_abs.to_string_lossy()])
                    .map(|_| ())
                    .map_err(|e| format!("patch does not apply: {e}"))
            }
            Change::File(text) => fs::write(self.cand.join(&self.program.target_file), text)
                .map_err(|e| format!("write target_file: {e}")),
        };
        if let Err(e) = applied {
            return crash(e);
        }
        if let Err(reason) = self.scope(true) {
            return Decision::without_samples(Verdict::Scope, reason);
        }
        // Gates and the candidate's bench run the candidate's code, which can
        // write to the tree; check scope again after each of them.
        let rescope = |s: &Self, step: &str| {
            s.scope(false)
                .and_then(|()| s.best_unchanged())
                .err()
                .map(|r| Decision::without_samples(Verdict::Scope, format!("after {step}: {r}")))
        };
        let timeout = || {
            let b = self.program.iteration_budget_s;
            Decision::without_samples(Verdict::Timeout, format!("iteration_budget_s {b} exceeded"))
        };
        for gate in &self.program.gate_cmds {
            let profile = self.cand_profile.as_deref();
            match run_child(&self.cand, gate, deadline, &self.env, profile) {
                Child::TimedOut => return timeout(),
                Child::Done { code: Some(0), .. } => {}
                Child::Done { .. } => {
                    return Decision::without_samples(
                        Verdict::Revert,
                        format!("gate failed: {gate}"),
                    )
                }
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
                let (dir, profile) = if is_cand {
                    (&self.cand, self.cand_profile.as_deref())
                } else {
                    (&self.best, self.best_profile.as_deref())
                };
                let bench = &self.program.bench_cmd;
                let stdout = match run_child(dir, bench, deadline, &self.env, profile) {
                    Child::TimedOut => return timeout(),
                    Child::Done {
                        code: Some(0),
                        stdout,
                    } => stdout,
                    Child::Done { stdout, .. } => {
                        return crash(format!("bench_cmd failed: {}", last_line(&stdout)))
                    }
                };
                if is_cand {
                    if let Some(d) = rescope(self, "bench") {
                        return d;
                    }
                } else if let Err(r) = self.best_unchanged() {
                    return crash(format!("after the best bench: {r}"));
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

    /// The best tree's tracked files are as last committed: code run in the
    /// candidate must not reach it (a slower baseline would fake a gain).
    fn best_unchanged(&self) -> Result<(), String> {
        let status = git(
            &self.best,
            &["status", "--porcelain", "--untracked-files=no"],
        )?;
        match status.lines().next() {
            Some(line) => Err(format!("best tree modified: {}", line.trim())),
            None => Ok(()),
        }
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

/// Credential paths under the real `$HOME`, plus the target of each one that is
/// a symlink (Seatbelt matches the resolved path).
fn credential_forms() -> Result<Vec<String>, String> {
    let home = std::env::var_os("HOME").ok_or("HOME is not set; cannot deny credential reads")?;
    let home = fs::canonicalize(&home).map_err(|e| format!("HOME: {e}"))?;
    let mut paths = credential_paths(&home);
    let targets: Vec<PathBuf> = paths
        .iter()
        .filter_map(|p| fs::canonicalize(p).ok())
        .collect();
    paths.extend(targets);
    paths.sort();
    paths.dedup();
    Ok(paths.iter().flat_map(|p| path_forms(p)).collect())
}

/// Seatbelt profiles on macOS: code run in the candidate cannot write the best
/// tree, the frozen files or the run's records; code run in the best tree
/// cannot write the candidate tree, its own frozen files or the records. Neither
/// reaches the network beyond loopback nor reads keys and credentials. Fails
/// closed when Seatbelt is missing or the supervisor already runs sandboxed.
/// Elsewhere there is no sandbox and only the post-run checks apply.
fn sandbox_profiles(
    program: &Program,
    out: &Path,
    best: &Path,
    contract: &Path,
) -> Result<(Option<String>, Option<String>), String> {
    if !cfg!(target_os = "macos") {
        return Ok((None, None));
    }
    if !crate::bronze_os::sandbox_exec_available() {
        return Err(format!(
            "{SANDBOX_EXEC} not found; candidate code would run unisolated"
        ));
    }
    if crate::bronze_os::nested_sandbox() != Some(false) {
        return Err("already inside a sandbox; candidate code would run unisolated".into());
    }
    let cand = out.join("cand");
    let tracked = git(best, &["ls-files"])?;
    let frozen: Vec<&str> = tracked.lines().filter(|p| program.is_frozen(p)).collect();
    let records = [
        out.join("results.tsv"),
        out.join("stdout.log"),
        contract.to_path_buf(),
    ];
    let literals = |tree: &Path| -> Vec<String> {
        frozen
            .iter()
            .map(|p| tree.join(p))
            .chain(records.iter().cloned())
            .flat_map(|p| path_forms(&p))
            .collect()
    };
    let subpaths = |other: &Path| -> Vec<String> {
        [other.to_path_buf(), out.join("kept"), out.join("prompts")]
            .iter()
            .flat_map(|p| path_forms(p))
            .collect()
    };
    // The candidate is a git worktree of the best tree: its per-worktree admin
    // directory (index, HEAD) lives under the best tree and stays writable,
    // because builds may run git there. Objects and refs stay denied.
    let admin: Vec<String> = path_forms(&best.join(".git/worktrees/cand"));
    let creds = credential_forms()?;
    let cand_profile = seatbelt_profile(&subpaths(best), &literals(&cand), &admin, &creds)?;
    let best_profile = seatbelt_profile(&subpaths(&cand), &literals(best), &[], &creds)?;
    Ok((Some(cand_profile), Some(best_profile)))
}
