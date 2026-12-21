//! `hkit setup`: print a project harness plan and write it only with `--apply`.

use crate::cli::{SetupArgs, SetupLayout};
use hkit_core::{parse_harness_config, PathCommandRule};
use serde::Serialize;
use std::{
    fs,
    path::{Component, Path, PathBuf},
};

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
    /// Resolved config path `--apply` writes (SPEC-H72 AC-6).
    pub(crate) path: PathBuf,
    pub(crate) text: String,
}

/// Resolve the config path for the selected layout, fail-closed (SPEC-H72).
///
/// `legacy` keeps `harness.yaml` at the repo root; `dot-harness` writes
/// `.harness/config.yaml`, or `.harness/<app>/config.yaml` for `--app`.
fn config_path(repo: &Path, args: &SetupArgs) -> Result<PathBuf, String> {
    if args.app.is_some() && args.layout != SetupLayout::DotHarness {
        return Err("--app requires --layout dot-harness".to_string());
    }
    match args.layout {
        SetupLayout::Legacy => Ok(repo.join("harness.yaml")),
        SetupLayout::DotHarness => {
            let Some(app) = args
                .app
                .as_deref()
                .map(str::trim)
                .filter(|app| !app.is_empty())
            else {
                return Ok(repo.join(".harness").join("config.yaml"));
            };
            let rel = Path::new(app);
            for component in rel.components() {
                if !matches!(component, Component::Normal(_)) {
                    return Err(format!(
                        "--app must be a relative path inside .harness/: '{app}'"
                    ));
                }
            }
            Ok(repo.join(".harness").join(rel).join("config.yaml"))
        }
    }
}

/// Build and fail-closed validate the plan; nothing is written here.
pub(crate) fn build_plan(args: &SetupArgs) -> Result<SetupPlan, String> {
    let repo = crate::util::canonical_repo(&args.repo);
    if !repo.is_dir() {
        return Err(format!("target repo does not exist: {}", repo.display()));
    }
    let path = config_path(&repo, args)?;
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
    .map_err(|err| format!("cannot render harness config: {err}"))?;
    let cfg = parse_harness_config(&text)?;
    Ok(SetupPlan {
        profile: cfg.resolved_profile(),
        path,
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

/// Short intent document written by `--apply` and linked from `AGENTS.md` (AC-6).
const INTENT_DOC: &str = "docs/intent.md";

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
        println!(
            "plan only; rerun with --apply to write {}",
            plan.path.display()
        );
        return 0;
    }
    let repo = crate::util::canonical_repo(&args.repo);
    let config = plan.path.clone();
    if config.exists() && !args.force {
        eprintln!(
            "FAIL {} exists; use --apply --force to overwrite",
            config.display()
        );
        return 1;
    }
    if let Err(err) = write_atomic(&config, &plan.text) {
        eprintln!("FAIL cannot write {}: {err}", config.display());
        return 1;
    }
    println!("wrote {}", config.display());
    if let Some(intent) = args
        .intent
        .as_deref()
        .map(str::trim)
        .filter(|i| !i.is_empty())
    {
        let doc = repo.join(INTENT_DOC);
        match write_atomic(&doc, &intent_document(intent, &args.non_goals)) {
            Ok(()) => println!("wrote {}", doc.display()),
            Err(err) => {
                eprintln!("FAIL cannot write intent doc: {err}");
                return 1;
            }
        }
    }
    println!(
        "\nPaste into AGENTS.md:\n\n{}",
        agents_snippet(plan.profile)
    );
    0
}

/// The one place agent-facing docs link config, profile and intent (AC-6).
fn agents_snippet(profile: &str) -> String {
    format!(
        "## Project harness\n\
         - Config: `harness.yaml`; profile name from its `profile:` field (`{}` here).\n\
         - Intent: `{}`, written by `hkit setup --apply`.\n\
         - Fixed floor: bronze read-only, secret redaction, fail-closed verification.",
        profile, INTENT_DOC
    )
}

/// Render the short intent document setup writes next to the config.
fn intent_document(intent: &str, non_goals: &[String]) -> String {
    let mut text = format!("# Project intent\n\n{intent}\n");
    if !non_goals.is_empty() {
        text.push_str("\n## Non-goals\n\n");
        for goal in non_goals {
            text.push_str(&format!("- {goal}\n"));
        }
    }
    text
}

/// Write via a sibling temp file so a failure leaves no partial file.
fn write_atomic(path: &Path, text: &str) -> Result<(), String> {
    if let Some(parent) = path.parent().filter(|p| !p.as_os_str().is_empty()) {
        fs::create_dir_all(parent)
            .map_err(|err| format!("cannot create {}: {err}", parent.display()))?;
    }
    let tmp = path.with_extension("tmp");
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
    println!("{}", file_line(plan));
}

/// One line naming the resolved output path (SPEC-H72 AC-6).
fn file_line(plan: &SetupPlan) -> String {
    format!(
        "  file: {} ({}); fixed floor: bronze read-only, secret redaction, loop/write guards, fail-closed verify, receipts",
        plan.path.display(),
        if plan.path.exists() { "overwrite" } else { "create" }
    )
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

#[cfg(test)]
mod snippet_tests {
    use super::*;

    #[test]
    fn snippet_names_config_profile_and_intent() {
        let snippet = agents_snippet("middle");
        assert!(snippet.contains("`harness.yaml`"), "{snippet}");
        assert!(snippet.contains("`profile:` field"), "{snippet}");
        assert!(snippet.contains("`docs/intent.md`"), "{snippet}");
        assert!(snippet.contains("middle"), "{snippet}");
    }

    #[test]
    fn intent_document_lists_non_goals() {
        let doc = intent_document("Ship setup", &["No core edits".into()]);
        assert!(doc.starts_with("# Project intent\n\nShip setup\n"), "{doc}");
        assert!(doc.contains("## Non-goals\n\n- No core edits\n"), "{doc}");
    }
}
