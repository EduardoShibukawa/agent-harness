//! `hkit orchestrate --bot <path>`: roda o loop dreamer → lucid → architect.
//!
//! Cada papel é executado por um LLM real via
//! `opencode run --model <model> --format json --archived --auto <prompt>`.
//! `HKIT_DREAM_OFFLINE=1` troca isso por um backend determinístico para testes
//! rápidos; `HKIT_OPENCODE_BIN` sobrescreve o binário; `HKIT_DREAM_MODEL`
//! sobrescreve o modelo resolvido de `harness.yaml`. Toda iteração é registrada
//! em `.storage/dream_loop/<bot>/iterations.jsonl`.

use crate::dream_llm::{call_llm, resolve_model, LlmOutput};
use crate::{canonical_repo, dream_metrics};
use chrono::Utc;
use serde::{Deserialize, Serialize};
use std::fs::{self, OpenOptions};
use std::io::{self, BufRead, Write};
use std::path::Path;
use std::time::Instant;

#[derive(Debug, Deserialize, Clone)]
struct RoleConfig {
    role: String,
    pool: String,
    prompt: String,
}

#[derive(Debug, Deserialize, Clone)]
struct BotConfig {
    dreamer: RoleConfig,
    lucid: RoleConfig,
    architect: RoleConfig,
    #[serde(rename = "loop")]
    loop_: LoopConfig,
}

#[derive(Debug, Deserialize, Clone)]
struct LoopConfig {
    level: u8,
    max_iters: u8,
    token_budget: u64,
    eval_threshold: f64,
}

#[derive(Debug, Serialize, Deserialize, Clone)]
struct CaseResult {
    case_id: String,
    expected: String,
    matched: bool,
}

#[derive(Debug, Serialize, Deserialize, Clone)]
struct Verdict {
    score: f64,
    pass: bool,
    cases: Vec<CaseResult>,
    rationale: String,
}

/// Registro estruturado de uma iteração do loop (telemetria JSONL).
#[derive(Debug, Serialize, Deserialize, Clone)]
pub(crate) struct IterationRecord {
    pub iteration: u32,
    pub timestamp_utc: String,
    pub version: u32,
    pub score: f64,
    pub pass: bool,
    pub tokens: u64,
    pub cost_usd: f64,
    pub duration_secs: f64,
    pub model: String,
    pub change_type: String,
    pub approved: bool,
}

fn load_config(path: &Path) -> Result<BotConfig, String> {
    let content = fs::read_to_string(path).map_err(|e| format!("falha ao ler bot.yaml: {e}"))?;
    yaml_serde::from_str(&content).map_err(|e| format!("bot.yaml inválido: {e}"))
}

fn env_flag(name: &str) -> bool {
    std::env::var(name).as_deref() == Ok("1")
}

fn resolve_prompt_path(bot_dir: &Path, role: &RoleConfig) -> std::path::PathBuf {
    let candidate = Path::new(&role.prompt);
    if candidate.is_absolute() {
        candidate.to_path_buf()
    } else {
        bot_dir.join(candidate)
    }
}

fn prompt_text(bot_dir: &Path, role: &RoleConfig) -> String {
    let resolved = resolve_prompt_path(bot_dir, role);
    fs::read_to_string(&resolved).unwrap_or_else(|_| role.prompt.clone())
}

fn offline_output(role: &RoleConfig, prompt_body: &str, context: &str) -> LlmOutput {
    let summary = context.lines().next().unwrap_or("");
    let text = format!(
        "# {} (offline backend)\n# role={} pool={}\n# summary: {}\n\n{}\n",
        role.role, role.role, role.pool, summary, prompt_body
    );
    LlmOutput {
        tokens: text.len() as u64,
        text,
        cost_usd: 0.0,
    }
}

fn run_role(
    repo: &Path,
    role: &RoleConfig,
    bot_dir: &Path,
    prompt_override: Option<&str>,
    context: &str,
) -> Result<LlmOutput, String> {
    let owned_body;
    let body = match prompt_override {
        Some(text) => text,
        None => {
            owned_body = prompt_text(bot_dir, role);
            &owned_body
        }
    };
    if env_flag("HKIT_DREAM_OFFLINE") {
        Ok(offline_output(role, body, context))
    } else {
        let model = resolve_model(repo, &role.pool);
        call_llm(repo, &model, &role.role, &role.pool, body, context)
    }
}

fn parse_lucid_verdict(
    lucid_text: &str,
    dreamer_text: &str,
    markers: &[String],
    threshold: f64,
) -> Verdict {
    let mut verdict = score_output(dreamer_text, markers, threshold);
    let trimmed = lucid_text.trim();
    if trimmed.is_empty() {
        return verdict;
    }
    let parsed = serde_json::from_str::<Verdict>(trimmed).ok().or_else(|| {
        let start = trimmed.find('{')?;
        let end = trimmed.rfind('}')?;
        (start < end)
            .then(|| serde_json::from_str::<Verdict>(&trimmed[start..=end]).ok())
            .flatten()
    });
    if let Some(mut v) = parsed {
        v.pass = v.score >= threshold;
        return v;
    }
    verdict.rationale = format!("{} | lucid: {trimmed}", verdict.rationale);
    verdict
}

fn expected_markers(answer_key: &Path) -> Vec<String> {
    let content = fs::read_to_string(answer_key).unwrap_or_default();
    content
        .lines()
        .filter_map(|line| line.trim().strip_prefix("expected:"))
        .map(str::trim)
        .filter(|s| !s.is_empty())
        .map(str::to_string)
        .collect()
}

fn score_output(output: &str, markers: &[String], threshold: f64) -> Verdict {
    let cases: Vec<CaseResult> = markers
        .iter()
        .enumerate()
        .map(|(i, marker)| CaseResult {
            case_id: format!("case-{i}"),
            expected: marker.clone(),
            matched: output.contains(marker),
        })
        .collect();
    let matched = cases.iter().filter(|c| c.matched).count();
    let score = if markers.is_empty() {
        0.0
    } else {
        matched as f64 / markers.len() as f64
    };
    Verdict {
        score,
        pass: score >= threshold,
        cases,
        rationale: format!("matched {matched}/{} expected markers", markers.len()),
    }
}

fn write_verdict(path: &Path, verdict: &Verdict) -> Result<(), String> {
    if let Some(parent) = path.parent() {
        fs::create_dir_all(parent).map_err(|e| format!("criar dir verdict: {e}"))?;
    }
    let json = serde_json::to_string_pretty(verdict).map_err(|e| format!("json verdict: {e}"))?;
    fs::write(path, json).map_err(|e| format!("escrever verdict: {e}"))
}

fn append_iteration(path: &Path, record: &IterationRecord) -> Result<(), String> {
    if let Some(parent) = path.parent() {
        fs::create_dir_all(parent).map_err(|e| format!("criar dir telemetria: {e}"))?;
    }
    let line = serde_json::to_string(record).map_err(|e| format!("json telemetria: {e}"))?;
    let mut file = OpenOptions::new()
        .create(true)
        .append(true)
        .open(path)
        .map_err(|e| format!("abrir telemetria: {e}"))?;
    writeln!(file, "{line}").map_err(|e| format!("escrever telemetria: {e}"))
}

fn read_approval(level: u8) -> bool {
    if env_flag("HKIT_AUTO_APPROVE") || env_flag("HIKIT_AUTO_APPROVE") {
        return true;
    }
    if level < 2 {
        return true;
    }
    let stdin = io::stdin();
    let mut line = String::new();
    if stdin.lock().read_line(&mut line).is_err() {
        return false;
    }
    matches!(
        line.trim().to_lowercase().as_str(),
        "y" | "yes" | "s" | "sim"
    )
}

fn write_output(bot_dir: &Path, text: &str) -> Result<(), String> {
    let path = bot_dir.join("outputs").join("output.md");
    if let Some(parent) = path.parent() {
        fs::create_dir_all(parent).map_err(|e| format!("criar outputs/: {e}"))?;
    }
    fs::write(&path, text).map_err(|e| format!("escrever output.md: {e}"))
}

fn write_version(
    bot_dir: &Path,
    iteration: u32,
    text: &str,
    verdict: &Verdict,
) -> Result<(), String> {
    let dir = bot_dir.join("versions");
    fs::create_dir_all(&dir).map_err(|e| format!("criar versions/: {e}"))?;
    let path = dir.join(format!("v{iteration}-dreamer.md"));
    let content = format!(
        "# v{iteration}-dreamer.md\n\
         # score={:.3} pass={} threshold\n\
         # rationale: {}\n\n{}\n",
        verdict.score, verdict.pass, verdict.rationale, text
    );
    fs::write(&path, content).map_err(|e| format!("escrever versão: {e}"))
}

fn record_iteration(record: &IterationRecord, repo: &Path, bot_name: &str) -> Result<(), String> {
    let path = repo
        .join(".storage/dream_loop")
        .join(bot_name)
        .join("iterations.jsonl");
    append_iteration(&path, record)?;
    dream_metrics::emit_iteration(
        bot_name,
        if record.pass { "success" } else { "fail" },
        record.duration_secs,
        record.tokens,
        record.cost_usd,
        repo,
    );
    dream_metrics::emit_verdict(bot_name, "aggregate", record.score, record.pass, repo);
    if record.change_type != "none" {
        dream_metrics::emit_architect(bot_name, &record.change_type, record.approved, repo);
    }
    Ok(())
}

/// Executa o loop self-improving: dreamer → lucid → architect.
pub(crate) fn run_orchestrate_bot(bot_path: &Path, repo: &Path) -> u8 {
    let repo_abs = canonical_repo(repo);
    let repo = repo_abs.as_path();
    let config = match load_config(bot_path) {
        Ok(c) => c,
        Err(e) => {
            eprintln!("hkit orchestrate: {e}");
            return 1;
        }
    };
    let bot_dir = bot_path.parent().unwrap_or(bot_path).to_path_buf();
    let bot_name = bot_dir
        .file_name()
        .and_then(|s| s.to_str())
        .unwrap_or("bot")
        .to_string();
    let max_iters = config.loop_.max_iters.max(1) as u32;
    let answer_key = bot_dir.join("answer-key.md");
    let answer_key_text = fs::read_to_string(&answer_key).unwrap_or_default();
    let markers = expected_markers(&answer_key);
    let mut active_dreamer = prompt_text(&bot_dir, &config.dreamer);
    let telemetry_path = repo
        .join(".storage/dream_loop")
        .join(&bot_name)
        .join("iterations.jsonl");
    let _ = fs::remove_file(&telemetry_path);

    println!(
        "hkit orchestrate: loop level={} max_iters={} budget={} threshold={:.2}",
        config.loop_.level, max_iters, config.loop_.token_budget, config.loop_.eval_threshold
    );

    let mut last_pass = false;
    let mut total_tokens = 0u64;
    for iteration in 1..=max_iters {
        let started = Instant::now();
        let version = iteration;
        let _ = fs::remove_file(bot_dir.join("outputs").join("output.md"));
        let _ = fs::remove_file(bot_dir.join("verdict.json"));
        let model = resolve_model(repo, &config.dreamer.pool);
        let dreamer = match run_role(
            repo,
            &config.dreamer,
            &bot_dir,
            Some(&active_dreamer),
            &format!("iteration {iteration} version {version}"),
        ) {
            Ok(o) => o,
            Err(e) => {
                eprintln!("hkit orchestrate: dreamer falhou: {e}");
                return 1;
            }
        };
        if let Err(e) = write_output(&bot_dir, &dreamer.text) {
            eprintln!("hkit orchestrate: {e}");
            return 1;
        }
        total_tokens += dreamer.tokens;

        let lucid_ctx = format!(
            "Evaluate dreamer output for iteration {iteration} (threshold={:.2}).\n\n\
             ### outputs/output.md\n{}\n\n### answer-key.md\n{}\n\n\
             Return ONLY valid JSON: \
             {{\"score\": <0..1>, \"pass\": <bool>, \"cases\": [{{\"case_id\": str, \"expected\": str, \"matched\": bool}}], \"rationale\": str}}.",
            config.loop_.eval_threshold, dreamer.text, answer_key_text
        );
        let lucid = match run_role(repo, &config.lucid, &bot_dir, None, &lucid_ctx) {
            Ok(o) => o,
            Err(e) => {
                eprintln!("hkit orchestrate: lucid falhou: {e}");
                return 1;
            }
        };
        total_tokens += lucid.tokens;

        let verdict = parse_lucid_verdict(
            &lucid.text,
            &dreamer.text,
            &markers,
            config.loop_.eval_threshold,
        );
        if let Err(e) = write_verdict(&bot_dir.join("verdict.json"), &verdict) {
            eprintln!("hkit orchestrate: {e}");
            return 1;
        }

        let approved = if verdict.pass {
            read_approval(config.loop_.level)
        } else {
            false
        };
        let mut iter_tokens = dreamer.tokens + lucid.tokens;
        let mut iter_cost = dreamer.cost_usd + lucid.cost_usd;
        let change_type = if verdict.pass {
            "none"
        } else {
            let verdict_json = serde_json::to_string_pretty(&verdict).unwrap_or_default();
            let arch_ctx = format!(
                "Propose improved dreamer prompt v{} after failure.\n\n\
                 ### Current dreamer prompt (v{version})\n{active_dreamer}\n\n\
                 ### verdict.json\n{verdict_json}\n\n\
                 ### answer-key.md\n{answer_key_text}\n\n\
                 Return ONLY the improved dreamer system prompt text.",
                version + 1
            );
            let architect = match run_role(repo, &config.architect, &bot_dir, None, &arch_ctx) {
                Ok(o) => o,
                Err(e) => {
                    eprintln!("hkit orchestrate: architect falhou: {e}");
                    return 1;
                }
            };
            total_tokens += architect.tokens;
            iter_tokens += architect.tokens;
            iter_cost += architect.cost_usd;
            let revised = architect.text.trim();
            if !revised.is_empty() {
                active_dreamer = revised.to_string();
            }
            if let Err(e) = write_version(&bot_dir, version + 1, &active_dreamer, &verdict) {
                eprintln!("hkit orchestrate: {e}");
                return 1;
            }
            "dreamer"
        };

        let record = IterationRecord {
            iteration,
            timestamp_utc: Utc::now().to_rfc3339(),
            version: version + 1,
            score: verdict.score,
            pass: verdict.pass,
            tokens: iter_tokens,
            cost_usd: iter_cost,
            duration_secs: started.elapsed().as_secs_f64(),
            model: model.clone(),
            change_type: change_type.to_string(),
            approved,
        };
        if let Err(e) = record_iteration(&record, repo, &bot_name) {
            eprintln!("hkit orchestrate: {e}");
            return 1;
        }

        println!(
            "  iteração {iteration}: score={:.2} pass={} model={model} change={change_type}",
            verdict.score, verdict.pass
        );
        if total_tokens > config.loop_.token_budget && !verdict.pass {
            println!("  token budget excedido; encerrando");
            break;
        }
        if verdict.pass {
            last_pass = true;
            if approved {
                if iteration > 1 {
                    let target = resolve_prompt_path(&bot_dir, &config.dreamer);
                    if let Err(e) = fs::write(&target, &active_dreamer) {
                        eprintln!("hkit orchestrate: promover dreamer falhou: {e}");
                        return 1;
                    }
                }
                println!("  aprovado: promovendo v{}", version + 1);
            }
            break;
        }
    }

    println!("hkit orchestrate: loop concluído");
    if last_pass {
        0
    } else {
        1
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::path::PathBuf;
    use std::sync::Mutex;

    static ENV_LOCK: Mutex<()> = Mutex::new(());

    fn env_guard() -> std::sync::MutexGuard<'static, ()> {
        ENV_LOCK.lock().unwrap_or_else(|e| e.into_inner())
    }

    fn bot_yaml(level: u8, max_iters: u8) -> String {
        format!(
            "dreamer:\n  role: implementer\n  pool: dreamer\n  prompt: d.md\n\
             lucid:\n  role: reviewer\n  pool: lucid\n  prompt: l.md\n\
             architect:\n  role: curator\n  pool: architect\n  prompt: a.md\n\
             loop:\n  level: {level}\n  max_iters: {max_iters}\n  token_budget: 5000\n  eval_threshold: 0.85\n"
        )
    }

    fn setup(name: &str, yaml: &str, expected: &str) -> Result<PathBuf, String> {
        let tmp = std::env::temp_dir().join(format!("hkit-{name}-{}", std::process::id()));
        let _ = fs::remove_dir_all(&tmp);
        fs::create_dir_all(&tmp).map_err(|e| format!("{e:?}"))?;
        fs::write(tmp.join("harness.yaml"), "version: 1\nproject_name: t\n")
            .map_err(|e| format!("{e:?}"))?;
        let bot_dir = tmp.join(".hkit/bots/test-bot");
        fs::create_dir_all(&bot_dir).map_err(|e| format!("{e:?}"))?;
        fs::write(bot_dir.join("bot.yaml"), yaml).map_err(|e| format!("{e:?}"))?;
        fs::write(bot_dir.join("answer-key.md"), expected).map_err(|e| format!("{e:?}"))?;
        fs::write(bot_dir.join("d.md"), "# dreamer\n").map_err(|e| format!("{e:?}"))?;
        fs::write(bot_dir.join("l.md"), "# lucid\n").map_err(|e| format!("{e:?}"))?;
        fs::write(bot_dir.join("a.md"), "# architect\n").map_err(|e| format!("{e:?}"))?;
        Ok(tmp)
    }

    #[test]
    fn resolves_model_chain() -> Result<(), String> {
        use crate::dream_llm::{harness_model, DEFAULT_MODEL};
        let tmp = std::env::temp_dir().join(format!("hkit-model-{}", std::process::id()));
        fs::create_dir_all(&tmp).map_err(|e| format!("{e:?}"))?;
        fs::write(
            tmp.join("harness.yaml"),
            "version: 1\nproject_name: t\nrouting_overrides:\n  pool_models:\n    dreamer: custom/model\n",
        )
        .map_err(|e| format!("{e:?}"))?;
        assert_eq!(
            harness_model(&tmp, "dreamer").as_deref(),
            Some("custom/model")
        );
        assert_eq!(resolve_model(&tmp, "unknown"), DEFAULT_MODEL);
        let _ = fs::remove_dir_all(&tmp);
        Ok(())
    }

    #[test]
    fn offline_pass_writes_verdict_and_telemetry() -> Result<(), String> {
        let _guard = env_guard();
        let tmp = setup("orch-pass", &bot_yaml(2, 2), "expected: dreamer\n")?;
        std::env::set_var("HKIT_DREAM_OFFLINE", "1");
        std::env::set_var("HIKIT_AUTO_APPROVE", "1");
        let bot_dir = tmp.join(".hkit/bots/test-bot");
        assert_eq!(run_orchestrate_bot(&bot_dir.join("bot.yaml"), &tmp), 0);
        assert!(bot_dir.join("outputs/output.md").exists());
        let verdict: Verdict = serde_json::from_str(
            &fs::read_to_string(bot_dir.join("verdict.json")).map_err(|e| format!("{e:?}"))?,
        )
        .map_err(|e| format!("{e:?}"))?;
        assert!(verdict.pass);
        let telemetry =
            fs::read_to_string(tmp.join(".storage/dream_loop/test-bot/iterations.jsonl"))
                .map_err(|e| format!("{e:?}"))?;
        assert!(telemetry.contains("\"approved\":true"));
        let _ = fs::remove_dir_all(&tmp);
        Ok(())
    }

    #[test]
    fn offline_fail_proposes_version() -> Result<(), String> {
        let _guard = env_guard();
        let tmp = setup("orch-fail", &bot_yaml(1, 2), "expected: missing-marker\n")?;
        std::env::set_var("HKIT_DREAM_OFFLINE", "1");
        std::env::remove_var("HKIT_AUTO_APPROVE");
        std::env::remove_var("HIKIT_AUTO_APPROVE");
        let bot_dir = tmp.join(".hkit/bots/test-bot");
        assert_eq!(run_orchestrate_bot(&bot_dir.join("bot.yaml"), &tmp), 1);
        assert!(bot_dir.join("versions/v2-dreamer.md").exists());
        let _ = fs::remove_dir_all(&tmp);
        Ok(())
    }

    #[test]
    fn real_llm_path_via_fake_opencode() -> Result<(), String> {
        let _guard = env_guard();
        let tmp = setup("orch-llm", &bot_yaml(1, 1), "expected: REAL-LLM-OK\n")?;
        std::env::remove_var("HKIT_DREAM_OFFLINE");
        std::env::remove_var("HKIT_DREAM_MODEL");
        let bin = tmp.join("fake-opencode.sh");
        fs::write(
            &bin,
            "#!/bin/sh\nprintf '%s' '{\"text\":\"REAL-LLM-OK\",\"tokens\":7,\"cost\":0.02}'\n",
        )
        .map_err(|e| format!("{e:?}"))?;
        #[cfg(unix)]
        {
            use std::os::unix::fs::PermissionsExt;
            let mut perms = fs::metadata(&bin)
                .map_err(|e| format!("{e:?}"))?
                .permissions();
            perms.set_mode(0o755);
            fs::set_permissions(&bin, perms).map_err(|e| format!("{e:?}"))?;
        }
        std::env::set_var("HKIT_OPENCODE_BIN", &bin);
        let bot_dir = tmp.join(".hkit/bots/test-bot");
        assert_eq!(run_orchestrate_bot(&bot_dir.join("bot.yaml"), &tmp), 0);
        let telemetry =
            fs::read_to_string(tmp.join(".storage/dream_loop/test-bot/iterations.jsonl"))
                .map_err(|e| format!("{e:?}"))?;
        assert!(telemetry.contains("\"cost_usd\":0.04"));
        std::env::remove_var("HKIT_OPENCODE_BIN");
        let _ = fs::remove_dir_all(&tmp);
        Ok(())
    }

    #[test]
    fn multi_iteration_refines_and_promotes_dreamer_prompt() -> Result<(), String> {
        let _guard = env_guard();
        let tmp = setup("orch-refine", &bot_yaml(2, 2), "expected: GOLD\n")?;
        std::env::remove_var("HKIT_DREAM_OFFLINE");
        std::env::set_var("HKIT_AUTO_APPROVE", "1");
        let bin = tmp.join("fake-opencode");
        let script = r###"#!/usr/bin/env python3
import json, sys
prompt = sys.argv[-1]
def emit(text, tokens=5, cost=0.01):
    print(json.dumps({"type": "text", "part": {"text": text}}))
    print(json.dumps({"type": "step_finish", "part": {"tokens": {"total": tokens}, "cost": cost}}))
if "You are the implementer agent" in prompt:
    emit("GOOD-V2" if "REFINED-V2" in prompt else "BAD-V1")
elif "You are the reviewer agent" in prompt:
    ok = "GOOD-V2" in prompt
    verdict = {"score": 1.0 if ok else 0.0, "pass": ok, "cases": [], "rationale": "checked"}
    emit("```json\n" + json.dumps(verdict) + "\n```")
else:
    emit("# REFINED-V2\n")
"###;
        fs::write(&bin, script).map_err(|e| format!("{e:?}"))?;
        #[cfg(unix)]
        {
            use std::os::unix::fs::PermissionsExt;
            let mut perms = fs::metadata(&bin)
                .map_err(|e| format!("{e:?}"))?
                .permissions();
            perms.set_mode(0o755);
            fs::set_permissions(&bin, perms).map_err(|e| format!("{e:?}"))?;
        }
        std::env::set_var("HKIT_OPENCODE_BIN", &bin);
        let bot_dir = tmp.join(".hkit/bots/test-bot");
        assert_eq!(run_orchestrate_bot(&bot_dir.join("bot.yaml"), &tmp), 0);
        let promoted = fs::read_to_string(bot_dir.join("d.md")).map_err(|e| format!("{e:?}"))?;
        assert_eq!(promoted.trim(), "# REFINED-V2");
        let telemetry =
            fs::read_to_string(tmp.join(".storage/dream_loop/test-bot/iterations.jsonl"))
                .map_err(|e| format!("{e:?}"))?;
        assert_eq!(telemetry.lines().count(), 2);
        std::env::remove_var("HKIT_OPENCODE_BIN");
        std::env::remove_var("HKIT_AUTO_APPROVE");
        let _ = fs::remove_dir_all(&tmp);
        Ok(())
    }
}
