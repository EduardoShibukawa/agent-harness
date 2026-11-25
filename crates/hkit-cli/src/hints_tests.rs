//! Realistic host-payload contract tests for PostToolUse location matching.
#![forbid(unsafe_code)]
#![deny(clippy::unwrap_used, clippy::expect_used, clippy::panic)]

use crate::hints::match_locations;
use serde_json::json;
use std::path::Path;

type Location = (String, Option<u32>);

#[test]
fn match_locations_normalizes_claude_opencode_and_pi_payloads() {
    let repo = Path::new("/tmp/hkit-hints-repo");
    let cases: Vec<(serde_json::Value, Vec<Location>)> = vec![
        (
            json!({"tool_name": "Grep", "tool_response": {
                "filenames": ["/tmp/hkit-hints-repo/src/api.rs", "./src/app.ts"],
                "content": "src/api.rs:12:pub fn alpha() {}\nnotes.txt:1:skip"
            }}),
            vec![("src/api.rs".into(), Some(12)), ("src/app.ts".into(), None)],
        ),
        (
            json!({"tool_name": "grep", "output": concat!(
                "file: /tmp/hkit-hints-repo/src/lib.rs\n",
                "  Line 42: pub fn alpha() {}\n",
                "src/other.ts:17:const beta = () => 1;\n"
            )}),
            vec![
                ("src/lib.rs".into(), Some(42)),
                ("src/other.ts".into(), Some(17)),
            ],
        ),
        (
            json!({"tool_name": "grep", "text": "src/api.py:7: @router.get(\"/health\")\nREADME.md:3:not source"}),
            vec![("src/api.py".into(), Some(7))],
        ),
        (
            json!({"tool_name": "grep", "tool_response": concat!(
                "Found 46 matches\n",
                "/tmp/hkit-hints-repo/src/retriever.py:\n",
                "  Line 26: effective_overdue_cents: int\n",
                "  Line 122: effective_is_overdue\n",
            )}),
            vec![("src/retriever.py".into(), Some(26))],
        ),
    ];
    for (payload, expected) in cases {
        let got = match_locations(repo, &payload);
        assert_eq!(got, expected, "payload: {payload}");
    }
}
