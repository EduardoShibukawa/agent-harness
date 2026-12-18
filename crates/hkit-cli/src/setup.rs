//! `hkit setup`: print a project harness plan and write it only with `--apply`.

use crate::cli::SetupArgs;
use hkit_core::{parse_harness_config, PathCommandRule};
use serde::Serialize;
use std::{fs, path::Path};

#[derive(Serialize)]
struct SetupConfig<'a> {
    version: u32,
    project_name: &'a str,
    profile: &'a str,
    #[serde(skip_serializing_if = "Option::is_none")]
    model_tier: Option<&'a str>,
    #[serde(skip_serializing_if = "Option::is_none")]
    intent: Option<&'a str>,
    references: &'a Vec<String>,
    non_goals: &'a Vec<String>,
    #[serde(skip_serializing_if = "Vec::is_empty")]
    stacks: &'a Vec<String>,
    protected_paths: &'a Vec<String>,
    verify_rules: &'a Vec<PathCommandRule>,
}

pub(crate) struct SetupPlan {
    pub(crate) profile: &'static str,
    pub(crate) text: String,
}

/// Build and fail-closed validate the plan; nothing is written here.
pub(crate) fn build_plan(args: &SetupArgs) -> Result<SetupPlan, String> {
    let repo = crate::util::canonical_repo(&args.repo);
    if !repo.is_dir() {
        return Err(format!("target repo does not exist: {}", repo.display()));
    }
    let project_name = repo
        .file_name()
        .and_then(|n| n.to_str())
        .unwrap_or("hkit-project");
    if let Some(level) = args.autonomy.as_deref().map(str::trim) {
        if !["spec", "pr", "merge"].contains(&level) {
            return Err(format!("autonomy '{level}' must be one of spec, pr, merge"));
        }
    }
    let tier = args
        .model_tier
        .as_deref()
        .map(str::trim)
        .filter(|tier| !tier.is_empty());
    let profile = match tier {
        Some("frontier") => "frontier",
        Some("middle") => "middle",
        _ => "local",
    };
    let verify_rules = verify_rules(&args.verify_commands);
    let text = yaml_serde::to_string(&SetupConfig {
        version: 1,
        project_name,
        profile,
        model_tier: tier,
        intent: args.intent.as_deref(),
        references: &args.references,
        non_goals: &args.non_goals,
        stacks: &args.stacks,
        protected_paths: &args.protected_paths,
        verify_rules: &verify_rules,
    })
    .map_err(|err| format!("cannot render harness.yaml: {err}"))?;
    let cfg = parse_harness_config(&text)?;
    Ok(SetupPlan {
        profile: cfg.resolved_profile(),
        text,
    })
}

fn verify_rules(commands: &[String]) -> Vec<PathCommandRule> {
    let run: Vec<String> = commands
        .iter()
        .map(|command| command.trim().to_string())
        .filter(|command| !command.is_empty())
        .collect();
    if run.is_empty() {
        return Vec::new();
    }
    vec![PathCommandRule {
        paths: vec!["**".to_string()],
        run,
    }]
}

pub(crate) fn run_setup(args: &SetupArgs) -> u8 {
    let plan = match build_plan(args) {
        Ok(plan) => plan,
        Err(err) => {
            eprintln!("FAIL [HG-CONFIG-INVALID] {err}");
            return 1;
        }
    };
    print_plan(&plan, args);
    if !args.apply {
        println!("plan only; rerun with --apply to write harness.yaml");
        return 0;
    }
    let path = crate::util::canonical_repo(&args.repo).join("harness.yaml");
    if path.exists() && !args.force {
        eprintln!(
            "FAIL {} exists; use --apply --force to overwrite",
            path.display()
        );
        return 1;
    }
    match write_atomic(&path, &plan.text) {
        Ok(()) => {
            println!("wrote {}", path.display());
            0
        }
        Err(err) => {
            eprintln!("FAIL cannot write harness.yaml: {err}");
            1
        }
    }
}

/// Write via a sibling temp file so a failure leaves no partial `harness.yaml`.
fn write_atomic(path: &Path, text: &str) -> Result<(), String> {
    let tmp = path.with_extension("yaml.tmp");
    fs::write(&tmp, text).map_err(|err| format!("cannot write {}: {err}", tmp.display()))?;
    fs::rename(&tmp, path).map_err(|err| {
        let _ = fs::remove_file(&tmp);
        format!("cannot replace {}: {err}", path.display())
    })
}

fn print_plan(plan: &SetupPlan, args: &SetupArgs) {
    let tier = args
        .model_tier
        .as_deref()
        .map(str::trim)
        .unwrap_or("unknown");
    let autonomy = args.autonomy.as_deref().unwrap_or("profile default");
    println!("hkit setup plan for {}", args.repo.display());
    println!("  profile: {} (model tier: {tier})", plan.profile);
    println!("  intent: {}", args.intent.as_deref().unwrap_or("<none>"));
    println!("  autonomy: {autonomy}");
    println!(
        "  craft: stacks=[{}] verify=[{}] protected=[{}] refs=[{}] non-goals=[{}]",
        list(&args.stacks),
        list(&args.verify_commands),
        list(&args.protected_paths),
        list(&args.references),
        list(&args.non_goals)
    );
    println!("  file: harness.yaml ({}); fixed floor: bronze read-only, secret redaction, loop/write guards, fail-closed verify, receipts", if args.repo.join("harness.yaml").exists() { "overwrite" } else { "create" });
}

fn list(items: &[String]) -> String {
    if items.is_empty() {
        return "<none>".to_string();
    }
    items.join(", ")
}

#[cfg(test)]
#[path = "setup_tests.rs"]
mod tests;
