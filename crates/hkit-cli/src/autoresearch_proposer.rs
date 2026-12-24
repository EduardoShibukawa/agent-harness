//! Model proposer shell (AH-I011-S02): start the server, ask it for one
//! candidate, stop it and make sure it is gone before any gate or bench.
//!
//! This runs in the supervisor, outside the sandbox that holds candidate code.
//! Model text is only ever parsed; the hooks come from the contract.

use super::{run_group, Child};
use hkit_core::autoresearch::Program;
use hkit_core::autoresearch_proposer::{
    build_prompt, parse_answer, response_text, Answer, Endpoint, Proposer,
};
use std::ffi::OsString;
use std::fs;
use std::path::{Path, PathBuf};
use std::process::Command;
use std::time::{Duration, Instant};

/// curl's exit code for a refused connection: nothing listens on the port.
const CURL_REFUSED: i32 = 7;
const POLL: Duration = Duration::from_millis(100);

/// `check`: the first prompt must fit the context. The contract may live
/// outside its repo, so the file is looked for from the contract's directory
/// up to the repo root; without it the check covers the rest of the prompt.
pub(super) fn check_first_prompt(
    program: &Program,
    prose: &str,
    contract: &Path,
) -> Result<(), String> {
    let Proposer::OpenaiCompatible(endpoint) = &program.proposer else {
        return Ok(());
    };
    let contract = contract.canonicalize().map_err(|e| e.to_string())?;
    let mut best = None;
    for dir in contract.ancestors().skip(1) {
        best = fs::read_to_string(dir.join(&program.target_file)).ok();
        if best.is_some() || dir.join(".git").exists() {
            break;
        }
    }
    if best.is_none() {
        eprintln!(
            "hkit autoresearch: {} not found from the contract; its size is not counted here, only in `run`",
            program.target_file
        );
    }
    let best = best.unwrap_or_default();
    endpoint.fits(&build_prompt(prose, &program.target_file, &best, &[]))
}

pub(super) struct ModelProposer {
    pub(super) endpoint: Endpoint,
    pub(super) prose: String,
    /// The contract's directory, where the hooks run.
    pub(super) dir: PathBuf,
    /// The gates' cleaned environment plus `AR_OUT_DIR`.
    pub(super) env: Vec<(OsString, OsString)>,
    pub(super) prompts: PathBuf,
    /// Ledger rows so far.
    pub(super) rows: Vec<String>,
}

impl ModelProposer {
    /// One candidate for `target_file`; an unusable one is a refused `Answer`.
    /// `Err` stops the run: the server must not be up next to the bench.
    pub(super) fn propose(
        &self,
        iter: u32,
        target_file: &str,
        best: &str,
        job_end: Instant,
    ) -> Result<Answer, String> {
        let prompt = build_prompt(&self.prose, target_file, best, &self.rows);
        if let Err(reason) = self.endpoint.fits(&prompt) {
            return Ok(refused(reason));
        }
        let body = self.prompts.join(format!("{iter}.json"));
        fs::write(&body, self.endpoint.request_body(&prompt))
            .map_err(|e| format!("{}: {e}", body.display()))?;
        let answer = match self.ask(&body, job_end) {
            Ok(text) => parse_answer(&text, best),
            Err(reason) => refused(reason),
        };
        // Also after a failed start, which may have left a server behind.
        if let Some(cmd) = &self.endpoint.stop_cmd {
            self.hook(cmd, self.step_end());
        }
        let deadline = self.step_end();
        while self.models(deadline) != Some(CURL_REFUSED) {
            if Instant::now() >= deadline {
                return Err(format!(
                    "the proposer's server still answers at {} after stop_cmd; stopping",
                    self.endpoint.base_url
                ));
            }
            std::thread::sleep(POLL);
        }
        Ok(answer)
    }

    /// Start the server, wait for it and return the model's text, or the
    /// `NOPROPOSAL` reason.
    fn ask(&self, body: &Path, job_end: Instant) -> Result<String, String> {
        let limit = self.endpoint.timeout_s;
        if let Some(cmd) = &self.endpoint.start_cmd {
            match self.hook(cmd, self.step_end().min(job_end)) {
                Child::Done { code: Some(0), .. } => {}
                Child::Done { .. } => return Err("start_cmd failed".into()),
                Child::TimedOut => {
                    return Err(format!("timeout: start_cmd did not return in {limit} s"))
                }
            }
        }
        let deadline = self.step_end().min(job_end);
        while self.models(deadline) != Some(0) {
            if Instant::now() >= deadline {
                return Err(format!("timeout: server not ready in {limit} s"));
            }
            std::thread::sleep(POLL);
        }
        let mut post = self.curl("/chat/completions");
        post.args(["-H", "Content-Type: application/json", "--data-binary"]);
        let mut data = OsString::from("@");
        data.push(body);
        post.arg(data);
        match run_group(post, self.step_end().min(job_end), false) {
            Child::TimedOut => Err(format!("timeout: no answer in {limit} s")),
            Child::Done {
                code: Some(0),
                stdout,
            } => response_text(&stdout)
                .ok_or_else(|| "parse: response has no message content".to_string()),
            Child::Done { code, .. } => Err(format!("request failed: curl exit {code:?}")),
        }
    }

    fn step_end(&self) -> Instant {
        Instant::now() + Duration::from_secs(self.endpoint.timeout_s)
    }

    /// curl on the endpoint, with no config file, proxy or redirect that could
    /// take the request off loopback.
    fn curl(&self, path: &str) -> Command {
        let mut c = Command::new("curl");
        c.args(["-q", "-s", "--fail", "--noproxy", "*", "--proto", "=http"])
            .arg(format!("{}{path}", self.endpoint.base_url));
        c
    }

    /// curl's exit code for `GET <base_url>/models`; `None` past `deadline`.
    fn models(&self, deadline: Instant) -> Option<i32> {
        match run_group(self.curl("/models"), deadline, false) {
            Child::Done { code, .. } => code,
            Child::TimedOut => None,
        }
    }

    fn hook(&self, cmd: &str, deadline: Instant) -> Child {
        let mut c = Command::new("sh");
        c.args(["-c", cmd])
            .current_dir(&self.dir)
            .env_clear()
            .envs(self.env.iter().map(|(k, v)| (k, v)));
        run_group(c, deadline, true)
    }
}

fn refused(reason: String) -> Answer {
    Answer {
        hypothesis: String::new(),
        file: Err(reason),
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::net::TcpListener;

    // AH-I011-S02:AC-4
    #[test]
    fn a_server_left_listening_stops_the_run() -> Result<(), String> {
        let err = |e: std::io::Error| e.to_string();
        let listener = TcpListener::bind("127.0.0.1:0").map_err(err)?;
        let port = listener.local_addr().map_err(err)?.port();
        let dir = std::env::temp_dir().join(format!("hkit-ar-proposer-{}", std::process::id()));
        fs::create_dir_all(&dir).map_err(err)?;
        let proposer = ModelProposer {
            endpoint: Endpoint {
                base_url: format!("http://127.0.0.1:{port}/v1"),
                model: "m".into(),
                max_context_tokens: 4096,
                max_output_tokens: 64,
                timeout_s: 1,
                start_cmd: None,
                stop_cmd: Some("true".into()),
            },
            prose: String::new(),
            dir: dir.clone(),
            env: Vec::new(),
            prompts: dir.clone(),
            rows: Vec::new(),
        };
        let job_end = Instant::now() + Duration::from_secs(60);
        // It accepts connections and never answers: hung, but maybe still on the GPU.
        let hung = proposer.propose(1, "t", "x\n", job_end);
        assert!(
            hung.as_ref().is_err_and(|e| e.contains("still answers")),
            "{hung:?}"
        );
        drop(listener);
        let gone = proposer.propose(2, "t", "x\n", job_end)?;
        assert_eq!(gone.file, Err("timeout: server not ready in 1 s".into()));
        fs::remove_dir_all(&dir).map_err(err)
    }
}
