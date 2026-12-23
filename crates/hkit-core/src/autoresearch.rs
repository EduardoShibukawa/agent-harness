//! Autoresearch supervisor core (AH-I011-S01): contract, scope verdict,
//! paired keep-or-revert decision and ledger row. Sans-IO: the CLI runs the
//! commands and passes their results in.

use serde::Deserialize;
use std::collections::BTreeMap;

/// Whether a larger or a smaller metric is better.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum Direction {
    Maximize,
    Minimize,
}

/// The metric read from the bench output's last JSON line.
#[derive(Debug, Clone, PartialEq, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Metric {
    pub name: String,
    /// Dotted path into the bench JSON (`a.b.c`).
    pub path: String,
    pub direction: Direction,
}

/// The `program.md` front matter.
#[derive(Debug, Clone, PartialEq, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Program {
    pub target_file: String,
    pub frozen: Vec<String>,
    pub gate_cmds: Vec<String>,
    pub bench_cmd: String,
    pub metric: Metric,
    pub reps: u32,
    pub min_gain: f64,
    pub iteration_budget_s: u64,
    pub job_budget_s: u64,
    pub max_iterations: u32,
}

impl Program {
    /// Whether `path` (repo-relative) matches a `frozen` glob.
    pub fn is_frozen(&self, path: &str) -> bool {
        self.frozen
            .iter()
            .any(|g| crate::risk::glob_match_path(g, path))
    }
}

/// Parse and validate a contract; returns the program and the 64-hex blake3
/// hash of the whole file.
pub fn parse_program(text: &str) -> Result<(Program, String), String> {
    let body = text
        .strip_prefix("---\n")
        .ok_or("contract must start with a `---` front matter line")?;
    let (front, _prose) = body
        .split_once("\n---\n")
        .or_else(|| body.strip_suffix("\n---").map(|f| (f, "")))
        .ok_or("contract front matter is not closed by `---`")?;
    let program: Program = yaml_serde::from_str(front).map_err(|e| e.to_string())?;
    validate(&program)?;
    Ok((program, blake3::hash(text.as_bytes()).to_hex().to_string()))
}

fn validate(p: &Program) -> Result<(), String> {
    let t = &p.target_file;
    if t.is_empty() || t.starts_with('/') || t.split('/').any(|s| s == ".." || s.is_empty()) {
        return Err(format!("target_file must be one repo-relative path: {t:?}"));
    }
    if let Some(g) = p.frozen.iter().find(|g| crate::risk::glob_match_path(g, t)) {
        return Err(format!("target_file {t} is matched by frozen glob {g}"));
    }
    if p.bench_cmd.trim().is_empty() || p.gate_cmds.iter().any(|c| c.trim().is_empty()) {
        return Err("bench_cmd and every gate_cmds entry must be non-empty".into());
    }
    if p.metric.name.is_empty() || p.metric.path.is_empty() {
        return Err("metric.name and metric.path must be non-empty".into());
    }
    if !(1..=9).contains(&p.reps) {
        return Err(format!("reps must be 1 to 9, got {}", p.reps));
    }
    if !p.min_gain.is_finite() || p.min_gain < 0.0 {
        return Err(format!("min_gain must be at least 0.0, got {}", p.min_gain));
    }
    if p.iteration_budget_s == 0 || p.job_budget_s < p.iteration_budget_s {
        return Err("need 0 < iteration_budget_s <= job_budget_s".into());
    }
    if p.max_iterations == 0 {
        return Err("max_iterations must be at least 1".into());
    }
    Ok(())
}

/// Scope verdict: only `target_file` may change, nothing untracked appears,
/// and every frozen file hashes the same before and after. `Err` names the
/// first offending path.
pub fn scope_verdict(
    program: &Program,
    changed: &[String],
    untracked: &[String],
    frozen_before: &BTreeMap<String, String>,
    frozen_after: &BTreeMap<String, String>,
) -> Result<(), String> {
    let paths = frozen_before.keys().chain(frozen_after.keys());
    if let Some(p) = paths
        .into_iter()
        .find(|p| frozen_before.get(*p) != frozen_after.get(*p))
    {
        return Err(format!("frozen file changed: {p}"));
    }
    if let Some(p) = untracked.first() {
        return Err(format!("untracked file: {p}"));
    }
    if let Some(p) = changed.iter().find(|p| **p != program.target_file) {
        return Err(format!("out of scope: {p}"));
    }
    Ok(())
}

/// Seatbelt (macOS `sandbox-exec`) profile for a gate or bench: everything is
/// allowed except writing under `deny_subpaths` or to `deny_literals`, so the
/// code under test cannot touch the other tree, the frozen files or the run's
/// own records. `allow_subpaths` re-open places inside a denied subpath (SBPL:
/// the last matching rule wins). Paths must be absolute, with no quote,
/// backslash or control character.
pub fn seatbelt_profile(
    deny_subpaths: &[String],
    deny_literals: &[String],
    allow_subpaths: &[String],
) -> Result<String, String> {
    let mut out = String::from("(version 1)\n(allow default)\n");
    for (rule, kind, paths) in [
        ("deny", "subpath", deny_subpaths),
        ("deny", "literal", deny_literals),
        ("allow", "subpath", allow_subpaths),
    ] {
        for p in paths {
            if !p.starts_with('/') || p.chars().any(|c| c == '"' || c == '\\' || c.is_control()) {
                return Err(format!("unsafe path for the sandbox profile: {p:?}"));
            }
            out.push_str(&format!("({rule} file-write* ({kind} \"{p}\"))\n"));
        }
    }
    Ok(out)
}

/// Ledger verdicts, as written in `results.tsv`.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Verdict {
    Keep,
    Revert,
    Scope,
    Timeout,
    Crash,
}

impl Verdict {
    pub fn as_str(self) -> &'static str {
        match self {
            Verdict::Keep => "KEEP",
            Verdict::Revert => "REVERT",
            Verdict::Scope => "SCOPE",
            Verdict::Timeout => "TIMEOUT",
            Verdict::Crash => "CRASH",
        }
    }
}

/// One iteration's decision and the numbers behind it.
#[derive(Debug, Clone, PartialEq)]
pub struct Decision {
    pub verdict: Verdict,
    pub reason: String,
    pub best_median: Option<f64>,
    pub cand_median: Option<f64>,
    pub median_gain: Option<f64>,
    pub pairs_won: u32,
}

impl Decision {
    /// A decision with no measurement (scope, timeout, crash, failed gate).
    pub fn without_samples(verdict: Verdict, reason: impl Into<String>) -> Self {
        Self {
            verdict,
            reason: reason.into(),
            best_median: None,
            cand_median: None,
            median_gain: None,
            pairs_won: 0,
        }
    }
}

/// Median of the samples (0.0 for none).
pub fn median(v: &[f64]) -> f64 {
    let mut s = v.to_vec();
    s.sort_by(f64::total_cmp);
    let n = s.len();
    if n == 0 {
        0.0
    } else if n % 2 == 1 {
        s[n / 2]
    } else {
        (s[n / 2 - 1] + s[n / 2]) / 2.0
    }
}

fn gain(best: f64, cand: f64, direction: Direction) -> f64 {
    let (num, den) = match direction {
        Direction::Maximize => (cand, best),
        Direction::Minimize => (best, cand),
    };
    if den == 0.0 {
        0.0
    } else {
        num / den - 1.0
    }
}

/// `KEEP` when the median per-pair gain is at least `min_gain` and the
/// candidate wins every pair; otherwise `REVERT` with the reason.
pub fn decide(best: &[f64], cand: &[f64], direction: Direction, min_gain: f64) -> Decision {
    let gains: Vec<f64> = best
        .iter()
        .zip(cand)
        .map(|(b, c)| gain(*b, *c, direction))
        .collect();
    let n = gains.len() as u32;
    let won = gains.iter().filter(|g| **g > 0.0).count() as u32;
    let mg = median(&gains);
    let (verdict, reason) = if n == 0 {
        (Verdict::Revert, "no paired samples".to_string())
    } else if mg < min_gain {
        (
            Verdict::Revert,
            format!("median gain {mg:.4} < min_gain {min_gain}"),
        )
    } else if won < n {
        (Verdict::Revert, format!("lost {} of {n} pairs", n - won))
    } else {
        (
            Verdict::Keep,
            format!("median gain {mg:.4} >= min_gain {min_gain}, won {won}/{n} pairs"),
        )
    };
    Decision {
        verdict,
        reason,
        best_median: Some(median(best)),
        cand_median: Some(median(cand)),
        median_gain: Some(mg),
        pairs_won: won,
    }
}

/// Header of `results.tsv`.
pub const LEDGER_HEADER: &str =
    "iter\tstarted_at\tcandidate\tverdict\treason\tbest_median\tcand_median\tmedian_gain\tpairs_won\tseconds";

/// One `results.tsv` row; tabs and newlines in the reason become spaces.
pub fn ledger_row(
    iter: u32,
    started_at: &str,
    candidate: &str,
    d: &Decision,
    seconds: f64,
) -> String {
    let num = |v: Option<f64>| v.map(|x| format!("{x:.6}")).unwrap_or_default();
    let reason: String = d
        .reason
        .chars()
        .map(|c| if c == '\t' || c == '\n' { ' ' } else { c })
        .collect();
    format!(
        "{iter}\t{started_at}\t{candidate}\t{}\t{reason}\t{}\t{}\t{}\t{}\t{seconds:.1}",
        d.verdict.as_str(),
        num(d.best_median),
        num(d.cand_median),
        num(d.median_gain),
        d.pairs_won
    )
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn seatbelt_profile_denies_given_paths_and_rejects_unsafe_ones() {
        let p = seatbelt_profile(
            &["/o/tree".into()],
            &["/o/cand/bench.sh".into()],
            &["/o/tree/.git/worktrees/cand".into()],
        );
        let p = p.unwrap_or_default();
        let deny = p.find("(deny file-write* (subpath \"/o/tree\"))");
        let allow = p.find("(allow file-write* (subpath \"/o/tree/.git/worktrees/cand\"))");
        assert!(
            deny.is_some() && allow > deny,
            "allow must come after deny: {p}"
        );
        assert!(p.contains("(deny file-write* (literal \"/o/cand/bench.sh\"))"));
        assert!(seatbelt_profile(&["rel".into()], &[], &[]).is_err());
        assert!(seatbelt_profile(&[], &["/a\"b".into()], &[]).is_err());
    }

    const GOOD: &str = "---
target_file: target.txt
frozen: [gate.sh, bench.sh, program.md]
gate_cmds: [sh gate.sh]
bench_cmd: sh bench.sh
metric: {name: score, path: score, direction: maximize}
reps: 3
min_gain: 0.02
iteration_budget_s: 30
job_budget_s: 600
max_iterations: 10
---
Make the score go up.
";

    fn program() -> Result<Program, String> {
        parse_program(GOOD).map(|(p, _)| p)
    }

    #[test]
    fn autoresearch_contract_parses_and_hashes() {
        let parsed = parse_program(GOOD);
        assert!(parsed.is_ok(), "{parsed:?}");
        if let Ok((p, hash)) = parsed {
            assert_eq!(p.target_file, "target.txt");
            assert_eq!(hash.len(), 64);
            assert!(hash.chars().all(|c| c.is_ascii_hexdigit()));
        }
    }

    #[test]
    fn autoresearch_contract_rejects_bad_fields() {
        let cases = [
            ("reps: 3", "reps: 3\nextra: 1", "unknown field"),
            (
                "frozen: [gate.sh, bench.sh, program.md]",
                "frozen: [target.txt]",
                "frozen glob",
            ),
            (
                "frozen: [gate.sh, bench.sh, program.md]",
                "frozen: [\"**\"]",
                "frozen glob",
            ),
            ("reps: 3", "reps: 10", "reps must be"),
            ("min_gain: 0.02", "min_gain: -0.1", "min_gain"),
            (
                "job_budget_s: 600",
                "job_budget_s: 10",
                "iteration_budget_s",
            ),
            ("max_iterations: 10\n", "", "missing field"),
        ];
        for (from, to, want) in cases {
            let text = GOOD.replacen(from, to, 1);
            let err = parse_program(&text).err().unwrap_or_default();
            assert!(err.contains(want), "{to:?}: {err}");
        }
    }

    // AH-I011-S01:AC-7
    #[test]
    fn autoresearch_decision_needs_every_pair() -> Result<(), String> {
        let p = program()?;
        let d = decide(
            &[100.0; 3],
            &[110.0, 110.0, 110.0],
            Direction::Maximize,
            p.min_gain,
        );
        assert_eq!(d.verdict, Verdict::Keep, "{}", d.reason);
        assert_eq!(d.pairs_won, 3);
        // Median gain 10% is over min_gain, but one pair is lost.
        let d = decide(
            &[100.0; 3],
            &[110.0, 110.0, 99.0],
            Direction::Maximize,
            0.02,
        );
        assert_eq!(d.verdict, Verdict::Revert);
        assert!(d.reason.contains("lost 1 of 3"), "{}", d.reason);
        let d = decide(&[100.0; 3], &[101.0; 3], Direction::Maximize, 0.02);
        assert_eq!(d.verdict, Verdict::Revert);
        assert!(d.reason.contains("min_gain"), "{}", d.reason);
        Ok(())
    }

    // AH-I011-S01:AC-7
    #[test]
    fn autoresearch_minimize_inverts_the_ratio() {
        let d = decide(&[100.0; 3], &[90.0; 3], Direction::Minimize, 0.1);
        assert_eq!(d.verdict, Verdict::Keep, "{}", d.reason);
        assert!(d
            .median_gain
            .is_some_and(|g| (g - (100.0 / 90.0 - 1.0)).abs() < 1e-9));
        let d = decide(&[100.0; 3], &[110.0; 3], Direction::Minimize, 0.0);
        assert_eq!(d.verdict, Verdict::Revert, "a larger time is worse");
    }

    // AH-I011-S01:AC-7
    #[test]
    fn autoresearch_scope_verdict() -> Result<(), String> {
        let p = program()?;
        let same: BTreeMap<String, String> = [("gate.sh".to_string(), "h1".to_string())].into();
        let target = vec!["target.txt".to_string()];
        assert_eq!(scope_verdict(&p, &target, &[], &same, &same), Ok(()));
        let untracked = vec!["notes.txt".to_string()];
        let r = scope_verdict(&p, &target, &untracked, &same, &same);
        assert_eq!(r, Err("untracked file: notes.txt".to_string()));
        let edited: BTreeMap<String, String> = [("gate.sh".to_string(), "h2".to_string())].into();
        let r = scope_verdict(&p, &target, &[], &same, &edited);
        assert_eq!(r, Err("frozen file changed: gate.sh".to_string()));
        let other = vec!["src/lib.rs".to_string()];
        let r = scope_verdict(&p, &other, &[], &same, &same);
        assert_eq!(r, Err("out of scope: src/lib.rs".to_string()));
        Ok(())
    }

    #[test]
    fn autoresearch_ledger_row_has_ten_columns() {
        let d = decide(&[100.0], &[110.0], Direction::Maximize, 0.02);
        let row = ledger_row(1, "2026-12-23T00:00:00Z", "01-gain.patch", &d, 1.25);
        assert_eq!(row.split('\t').count(), LEDGER_HEADER.split('\t').count());
        assert!(row.starts_with("1\t2026-12-23T00:00:00Z\t01-gain.patch\tKEEP\t"));
    }
}
