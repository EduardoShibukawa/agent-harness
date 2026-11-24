//! Sans-IO, idempotent merge of `hkit`-managed tasks into `mise.toml`.
//!
//! The merge is deliberately line-based rather than a full TOML parse: the only
//! lines it ever rewrite are the four `[tasks."hkit:*"]` sections it owns. Every
//! other byte — including `[tools]`, `[env]`, comments, and non-hkit `[tasks.*]`
//! — is copied through verbatim. Re-running the merge produces identical output.

/// Managed task headers and their `run` command, in canonical render order.
pub const HKIT_MISE_TASKS: [(&str, &str, &str); 4] = [
    (
        "[tasks.\"hkit:doctor\"]",
        "hkit environment sanity check",
        "hkit doctor --repo .",
    ),
    (
        "[tasks.\"hkit:verify\"]",
        "hkit fail-closed verification (diff + ratchet, all layers)",
        "hkit verify --diff --ratchet --layer all --repo .",
    ),
    (
        "[tasks.\"hkit:intel\"]",
        "hkit changed-file intelligence (diff + JIT)",
        "hkit intel --diff --jit --repo .",
    ),
    (
        "[tasks.\"hkit:stop\"]",
        "hkit stop hook (continuation / telemetry check)",
        "hkit hook stop --repo .",
    ),
];

fn is_section_header(line: &str) -> bool {
    let t = line.trim();
    t.starts_with('[') && t.ends_with(']') && !t.starts_with("[[")
}

fn is_managed_header(line: &str) -> bool {
    let t = line.trim();
    HKIT_MISE_TASKS.iter().any(|(header, _, _)| t == *header)
}

fn toml_quote(value: &str) -> String {
    let mut out = String::with_capacity(value.len() + 2);
    out.push('"');
    for ch in value.chars() {
        match ch {
            '\\' => out.push_str("\\\\"),
            '"' => out.push_str("\\\""),
            '\n' => out.push_str("\\n"),
            _ => out.push(ch),
        }
    }
    out.push('"');
    out
}

/// Return `content` with all hkit-managed task sections replaced by one canonical
/// block appended at the end. Non-managed content is preserved byte-for-byte.
pub fn sync_mise_tasks(content: &str) -> String {
    let mut out = String::with_capacity(content.len() + 512);
    let mut skipping = false;
    for line in content.split_inclusive('\n') {
        if is_section_header(line) {
            skipping = is_managed_header(line);
        }
        if skipping {
            continue;
        }
        out.push_str(line);
    }
    if !out.is_empty() && !out.ends_with('\n') {
        out.push('\n');
    }
    for (header, description, run) in HKIT_MISE_TASKS {
        out.push_str(header);
        out.push('\n');
        out.push_str("description = ");
        out.push_str(&toml_quote(description));
        out.push('\n');
        out.push_str("run = ");
        out.push_str(&toml_quote(run));
        out.push_str("\n\n");
    }
    out
}

#[cfg(test)]
mod tests {
    use super::{sync_mise_tasks, HKIT_MISE_TASKS};

    #[test]
    fn injects_all_four_tasks_when_absent() {
        let out = sync_mise_tasks("[tools]\nbun = \"1.4.4\"\n");
        for (header, _, run) in HKIT_MISE_TASKS {
            assert!(out.contains(header), "missing {header}");
            assert!(out.contains(run), "missing {run}");
        }
        assert!(out.contains("[tools]\nbun = \"1.4.4\"\n"));
    }

    #[test]
    fn is_idempotent() {
        let seed = "[env]\nFOO = \"bar\"\n\n[tasks.test]\nrun = \"cargo test\"\n";
        let once = sync_mise_tasks(seed);
        let twice = sync_mise_tasks(&once);
        assert_eq!(once, twice);
    }

    #[test]
    fn preserves_non_managed_sections_and_replaces_managed_ones() {
        let seed = concat!(
            "[tools]\npython = \"3.13\"\n\n",
            "[tasks.\"hkit:doctor\"]\nrun = \"STALE\"\n\n",
            "[tasks.test]\nrun = \"cargo test --workspace\"\n\n",
            "[env]\nCI = \"1\"\n",
        );
        let out = sync_mise_tasks(seed);
        assert!(out.contains("[tools]\npython = \"3.13\"\n"));
        assert!(out.contains("[tasks.test]\nrun = \"cargo test --workspace\"\n"));
        assert!(out.contains("[env]\nCI = \"1\"\n"));
        assert!(!out.contains("STALE"));
        assert_eq!(out.matches("[tasks.\"hkit:doctor\"]").count(), 1);
    }

    #[test]
    fn handles_file_without_trailing_newline() {
        let out = sync_mise_tasks("[tools]\nbun = \"1\"");
        assert!(out.starts_with("[tools]\nbun = \"1\"\n"));
        for (header, _, _) in HKIT_MISE_TASKS {
            assert!(out.contains(header));
        }
    }
}
