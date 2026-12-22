use super::*;

fn files(paths: &[&str]) -> BTreeSet<String> {
    paths.iter().map(|p| p.to_string()).collect()
}

fn doc(path: &str, text: &str) -> Vec<(String, String)> {
    vec![(path.to_string(), text.to_string())]
}

fn messages(findings: &[ContractFinding]) -> Vec<(usize, String)> {
    findings
        .iter()
        .map(|f| (f.line.unwrap_or_default(), f.message.clone()))
        .collect()
}

#[test]
fn moved_spec_link_is_reported_with_line_and_resolved_path() {
    let repo = files(&["docs/INDEX.md", "docs/apps/hkit/specs/SPEC-H06-x.md"]);
    let text = "# Index\n\n[H06](specs/SPEC-H06-x.md)\n[ok](apps/hkit/specs/SPEC-H06-x.md)\n";
    let found = dead_links(&doc("docs/INDEX.md", text), &repo, &[]);
    assert_eq!(
        messages(&found),
        vec![(
            3,
            "link 'specs/SPEC-H06-x.md' resolves to missing 'docs/specs/SPEC-H06-x.md'".to_string()
        )]
    );
    assert!(found
        .iter()
        .all(|f| f.rule_id == "HG-DOC-LINK" && !f.skipped));
}

#[test]
fn parent_dirs_anchors_dirs_root_and_encoded_names_resolve() {
    let repo = files(&[
        "AGENTS.md",
        "docs/a b.md",
        "docs/adr/ADR-H01.md",
        "docs/apps/hkit/specs/S.md",
    ]);
    let text = "[up](../../../../AGENTS.md#invariants) [dir](../../../../docs/adr/) \
                [root](/docs/adr/ADR-H01.md) [sp](<../../../../docs/a b.md>) \
                [enc](../../../../docs/a%20b.md \"title\") ![img](S.md?raw=1)";
    let found = dead_links(&doc("docs/apps/hkit/specs/S.md", text), &repo, &[]);
    assert_eq!(messages(&found), vec![]);
}

#[test]
fn urls_anchors_and_code_are_not_links_to_check() {
    let text = "[web](https://example.com/x) [mail](mailto:a@b.c) [here](#top)\n\
                `[code](missing.md)`\n```md\n[fenced](missing.md)\n```\n\
                ~~~\n[tilde](missing.md)\n~~~\n";
    assert_eq!(relative_links(text), vec![]);
}

#[test]
fn link_after_a_closed_fence_is_checked() {
    let text = "```\n[in](a.md)\n```\n[out](b.md)\n";
    assert_eq!(relative_links(text), vec![(4, "b.md".to_string())]);
}

#[test]
fn link_above_the_root_is_reported() {
    let found = dead_links(
        &doc("README.md", "[x](../other/README.md)"),
        &files(&[]),
        &[],
    );
    assert_eq!(
        messages(&found),
        vec![(
            1,
            "link '../other/README.md' leaves the repository".to_string()
        )]
    );
}

#[test]
fn legacy_docs_are_skipped() {
    let legacy = vec!["specs/*.md".to_string()];
    let found = dead_links(
        &doc("specs/OLD.md", "[gone](nope.md)"),
        &files(&[]),
        &legacy,
    );
    assert_eq!(found, vec![]);
}

#[test]
fn resolve_walks_dot_segments() {
    assert_eq!(
        resolve("docs/a", "./b/../c.md").as_deref(),
        Some("docs/a/c.md")
    );
    assert_eq!(resolve("docs", "/x.md").as_deref(), Some("x.md"));
    assert_eq!(resolve("", "../x.md"), None);
}
