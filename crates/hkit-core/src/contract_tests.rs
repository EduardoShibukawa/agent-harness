use super::*;

fn cite(spec: &str, ac: u32) -> String {
    format!("{spec}:AC-{ac}")
}

fn gate(letters: &str, digits: &str) -> String {
    format!("ATR-{letters}{digits}")
}

fn atr_id(digits: &str) -> String {
    format!("ATR-{digits}")
}

fn atr_doc(id: &str, gates: &[&str]) -> String {
    let rows: String = gates
        .iter()
        .map(|g| format!("| **{g}** | covers |\n"))
        .collect();
    format!("---\nid: {id}\n---\n\n| Gate | Note |\n| --- | --- |\n{rows}")
}

fn spec_lines(atrs: &[&str], status: Option<&str>) -> Vec<String> {
    let mut lines: Vec<String> = VALID.iter().map(|l| l.to_string()).collect();
    lines.retain(|l| l != "acs:" && l != "  AC-1: \"one\"");
    if !atrs.is_empty() {
        lines.push(format!("atrs: [{}]", atrs.join(", ")));
    }
    if let Some(status) = status {
        lines.push(format!("status: {status}"));
    }
    lines
}

const VALID: &[&str] = &[
    "type: Spec",
    "id: SPEC-V",
    "horizon: V1",
    "adrs: [ADR-H04]",
    "prd: PRD-001",
    "trd: TRD-001",
    "design_base: docs/DESIGN.md",
    "surfaces: [cli]",
    "acs:",
    "  AC-1: \"one\"",
];
const DESIGN_BODY: &str = "\n## Design\n\nvoice: terse\n";

fn spec_doc<S: AsRef<str>>(body: &str, lines: &[S]) -> String {
    let mut s = String::from("---\n");
    for line in lines {
        s.push_str(line.as_ref());
        s.push('\n');
    }
    s.push_str("---\n\n# Doc\n");
    s.push_str(body);
    s
}

fn with<'a>(lines: &[&'a str], from: &str, to: &'a str) -> Vec<&'a str> {
    lines
        .iter()
        .map(|l| if *l == from { to } else { *l })
        .collect()
}

fn base_inputs(specs: Vec<(&str, String)>) -> ContractInputs {
    ContractInputs {
        specs: specs.into_iter().map(|(p, t)| (p.to_string(), t)).collect(),
        repo_files: BTreeSet::from([
            "docs/adr/ADR-H04-verification-ux-receipts-and-anti-slop-ratchet.md".to_string(),
            "docs/prd/PRD-001-intro.md".to_string(),
            "docs/trd/TRD-001-design.md".to_string(),
            "docs/DESIGN.md".to_string(),
        ]),
        horizons: BTreeSet::from([
            "MVP-0".to_string(),
            "MVP-1".to_string(),
            "V1".to_string(),
            "V2".to_string(),
            "Visão Ideal".to_string(),
        ]),
        ..ContractInputs::default()
    }
}

fn spec_inputs<S: AsRef<str>>(lines: &[S]) -> ContractInputs {
    base_inputs(vec![("docs/specs/SPEC-V.md", spec_doc(DESIGN_BODY, lines))])
}

fn task_doc(spec: &str, ac: &str) -> String {
    format!(
        "---\nspec: {spec}\ntask: T99\nacs: [{ac}]\ntouch: [\"src/a.rs\"]\n\
         tests_frozen: [\"src/contract_tests.rs\"]\n\
         done_when: \"cargo test -p hkit-core contract\"\n---\n\n# T99\n"
    )
}

fn check(name: &str, inputs: &ContractInputs, want: &[&str], absent: &[&str]) {
    let findings = evaluate_docs(inputs);
    for rule in want {
        assert!(
            findings.iter().any(|f| f.rule_id == *rule),
            "{name}: expected {rule}, got {findings:?}"
        );
    }
    for rule in absent {
        assert!(
            !findings.iter().any(|f| f.rule_id == *rule),
            "{name}: unexpected {rule}, got {findings:?}"
        );
    }
}

#[test]
fn parsers_extract_real_frontmatter_design_and_citations() {
    let parsed = parse_frontmatter(&spec_doc(DESIGN_BODY, VALID));
    assert!(parsed.is_some(), "frontmatter must parse");
    if let Some(value) = parsed {
        assert_eq!(value.get("id").and_then(|v| v.as_str()), Some("SPEC-V"));
    }
    assert!(parse_frontmatter("# no frontmatter\n").is_none());

    for (text, want) in [
        ("## Design", true),
        ("## 9. Design", true),
        ("## 2) Design", true),
        ("## 9. Design Notes", false),
        ("### Design", false),
        ("plain Design line", false),
    ] {
        assert_eq!(has_design_section(text), want, "heading: {text}");
    }

    // SPEC-H06:AC-2 — only fully qualified tokens count as citations.
    let v2 = cite("SPEC-V2", 12);
    let text = format!("fn probe() {{ /* SPEC-H06:AC-1, {v2} */ }}\n// bare AC-3 and SPEC-NOPE\n");
    let got = citations(&text);
    assert_eq!(
        got,
        vec![
            ("SPEC-H06".to_string(), "AC-1".to_string()),
            ("SPEC-V2".to_string(), "AC-12".to_string()),
        ]
    );
}

#[test]
fn evaluate_docs_rules_and_clean_case() {
    // SPEC-H06:AC-1 — zero and several matches both dangle.
    let no_adr = with(VALID, "adrs: [ADR-H04]", "adrs: [ADR-H09]");
    let zero = base_inputs(vec![(
        "docs/specs/SPEC-V.md",
        spec_doc(DESIGN_BODY, &no_adr),
    )]);
    check(
        "dangling adr",
        &zero,
        &["HG-DOC-DANGLING"],
        &["HG-DESIGN-MISSING"],
    );
    assert!(evaluate_docs(&zero)
        .iter()
        .any(|f| f.message == "ADR-H09 resolves to 0 files"));

    let mut several = base_inputs(vec![("docs/specs/SPEC-V.md", spec_doc(DESIGN_BODY, VALID))]);
    several
        .repo_files
        .insert("docs/adr/ADR-H04-other.md".into());
    let findings = evaluate_docs(&several);
    assert!(
        findings
            .iter()
            .any(|f| f.message == "ADR-H04 resolves to 2 files"),
        "{findings:?}"
    );

    // SPEC-H06:AC-1 — bad horizon, PRD, TRD and design base all dangle.
    let bad_refs = with(VALID, "horizon: V1", "horizon: V9");
    let bad_refs = with(&bad_refs, "prd: PRD-001", "prd: PRD-999");
    let bad_refs = with(&bad_refs, "trd: TRD-001", "trd: TRD-999");
    let bad_refs = with(
        &bad_refs,
        "design_base: docs/DESIGN.md",
        "design_base: docs/MISSING.md",
    );
    let bad = base_inputs(vec![(
        "docs/specs/SPEC-V.md",
        spec_doc(DESIGN_BODY, &bad_refs),
    )]);
    let dangling: Vec<ContractFinding> = evaluate_docs(&bad)
        .into_iter()
        .filter(|f| f.rule_id == "HG-DOC-DANGLING")
        .collect();
    assert_eq!(dangling.len(), 4, "{dangling:?}");

    // SPEC-H06:AC-1 — a task naming an undeclared spec dangles.
    let mut task_spec = base_inputs(vec![("docs/specs/SPEC-V.md", spec_doc(DESIGN_BODY, VALID))]);
    task_spec.tasks.push((
        "docs/tasks/SPEC-V/T99.md".into(),
        task_doc("SPEC-NOPE", "AC-1"),
    ));
    check("dangling task spec", &task_spec, &["HG-DOC-DANGLING"], &[]);

    // SPEC-H06:AC-1 — tasks fail closed without frontmatter or without spec.
    let mut bad_tasks = base_inputs(vec![("docs/specs/SPEC-V.md", spec_doc(DESIGN_BODY, VALID))]);
    bad_tasks.tasks.push((
        "docs/tasks/SPEC-V/T98.md".into(),
        "# plain markdown, no frontmatter".into(),
    ));
    bad_tasks.tasks.push((
        "docs/tasks/SPEC-V/T97.md".into(),
        "---\ntask: T97\n---\n\n# T97".into(),
    ));
    let findings = evaluate_docs(&bad_tasks);
    assert!(
        findings.iter().any(|f| {
            f.rule_id == "HG-DOC-CONTRACT-MISSING"
                && f.message == "docs/tasks/SPEC-V/T98.md has no task frontmatter"
        }),
        "{findings:?}"
    );
    assert!(
        findings.iter().any(|f| {
            f.rule_id == "HG-DOC-CONTRACT-MISSING"
                && f.message == "docs/tasks/SPEC-V/T97.md has no spec"
        }),
        "{findings:?}"
    );

    // SPEC-H06:AC-5 — non-legacy spec without contract frontmatter fails.
    let bare = spec_doc("", &["type: Spec", "id: SPEC-M"]);
    let missing = base_inputs(vec![("docs/specs/SPEC-M.md", bare.clone())]);
    check(
        "contract missing",
        &missing,
        &["HG-DOC-CONTRACT-MISSING"],
        &[],
    );

    // SPEC-H06:AC-5 — legacy by id reports SKIPPED, not a failure.
    let mut by_id = base_inputs(vec![("docs/specs/SPEC-M.md", bare.clone())]);
    by_id.legacy.push("SPEC-M".into());
    let findings = evaluate_docs(&by_id);
    assert!(
        findings
            .iter()
            .any(|f| f.skipped && f.rule_id == "HG-DOC-SKIPPED"),
        "{findings:?}"
    );
    assert!(
        !findings
            .iter()
            .any(|f| f.rule_id == "HG-DOC-CONTRACT-MISSING"),
        "{findings:?}"
    );

    // SPEC-H06:AC-5 — legacy by glob (one path segment) also skips.
    let mut by_glob = base_inputs(vec![("specs/old.md", bare)]);
    by_glob.legacy.push("specs/*.md".into());
    let findings = evaluate_docs(&by_glob);
    assert!(
        findings.iter().any(|f| f.skipped),
        "glob legacy must skip: {findings:?}"
    );

    // SPEC-H06:AC-5 — a legacy path with no frontmatter skips before parsing.
    let mut no_frontmatter = base_inputs(vec![(
        "specs/ws1.md",
        "# WS1\n\nplain markdown, no frontmatter\n".into(),
    )]);
    no_frontmatter.legacy.push("specs/*.md".into());
    let findings = evaluate_docs(&no_frontmatter);
    assert_eq!(findings.len(), 1, "{findings:?}");
    assert!(
        findings[0].skipped && findings[0].rule_id == "HG-DOC-SKIPPED",
        "{findings:?}"
    );

    // SPEC-H06:AC-7 — surfaces without a Design section fail.
    let design_missing = base_inputs(vec![("docs/specs/SPEC-V.md", spec_doc("", VALID))]);
    check(
        "design missing",
        &design_missing,
        &["HG-DESIGN-MISSING"],
        &[],
    );
    check(
        "design present",
        &base_inputs(vec![("docs/specs/SPEC-V.md", spec_doc(DESIGN_BODY, VALID))]),
        &[],
        &["HG-DESIGN-MISSING"],
    );

    // SPEC-H06:AC-2 — no citation and no task leaves an AC uncovered.
    let uncovered = base_inputs(vec![("docs/specs/SPEC-V.md", spec_doc(DESIGN_BODY, VALID))]);
    let findings = evaluate_docs(&uncovered);
    assert!(
        findings.iter().any(|f| {
            f.rule_id == "HG-AC-UNCOVERED"
                && f.message.contains("no test citation and no task coverage")
        }),
        "{findings:?}"
    );

    // SPEC-H06:AC-2 — either missing half fails; the message names which one.
    let mut cited_only = base_inputs(vec![("docs/specs/SPEC-V.md", spec_doc(DESIGN_BODY, VALID))]);
    cited_only.tests.push((
        "crates/hkit-core/src/contract_tests.rs".into(),
        format!("// {}\nfn probe() {{}}", cite("SPEC-V", 1)),
    ));
    let findings = evaluate_docs(&cited_only);
    assert!(
        findings.iter().any(|f| {
            f.rule_id == "HG-AC-UNCOVERED"
                && f.message.contains("no task coverage")
                && !f.message.contains("no test citation")
        }),
        "{findings:?}"
    );

    let mut task_only = base_inputs(vec![("docs/specs/SPEC-V.md", spec_doc(DESIGN_BODY, VALID))]);
    task_only.tasks.push((
        "docs/tasks/SPEC-V/T99.md".into(),
        task_doc("SPEC-V", "AC-1"),
    ));
    let findings = evaluate_docs(&task_only);
    assert!(
        findings.iter().any(|f| {
            f.rule_id == "HG-AC-UNCOVERED"
                && f.message.contains("no test citation")
                && !f.message.contains("no task coverage")
        }),
        "{findings:?}"
    );

    // SPEC-H06:AC-2 — a test citing an undeclared AC is an orphan.
    let mut orphan = base_inputs(vec![("docs/specs/SPEC-V.md", spec_doc(DESIGN_BODY, VALID))]);
    orphan.tests.push((
        "crates/hkit-core/src/contract_tests.rs".into(),
        format!("fn probe() {{ /* {} */ }}", cite("SPEC-V", 9)),
    ));
    check("orphan", &orphan, &["HG-AC-ORPHAN"], &[]);

    // SPEC-H06:AC-2 — fully covered spec + task + test passes with zero findings.
    let mut clean = base_inputs(vec![("docs/specs/SPEC-V.md", spec_doc(DESIGN_BODY, VALID))]);
    clean.tasks.push((
        "docs/tasks/SPEC-V/T99.md".into(),
        task_doc("SPEC-V", "AC-1"),
    ));
    clean.tests.push((
        "crates/hkit-core/src/contract_tests.rs".into(),
        format!("// {}\nfn probe() {{}}", cite("SPEC-V", 1)),
    ));
    assert!(
        evaluate_docs(&clean).is_empty(),
        "clean fixture must have zero findings"
    );
}

#[test]
fn evaluate_task_diff_rules_and_clean_case() {
    // SPEC-H06:AC-3 — paths outside touch ∪ tests_frozen and frozen edits fail.
    let task = task_doc("SPEC-V", "AC-1");
    let outside = vec!["src/b.rs".to_string()];
    let findings = evaluate_task_diff(&task, &outside, &[]);
    assert!(
        findings
            .iter()
            .any(|f| f.rule_id == "HG-SCOPE-TOUCH" && f.path == "src/b.rs"),
        "{findings:?}"
    );

    let frozen = vec!["src/contract_tests.rs".to_string()];
    let findings = evaluate_task_diff(&task, &[], &frozen);
    assert!(
        findings
            .iter()
            .any(|f| f.rule_id == "HG-FROZEN-TEST" && f.path == "src/contract_tests.rs"),
        "{findings:?}"
    );

    let allowed = vec!["src/a.rs".to_string(), "src/contract_tests.rs".to_string()];
    assert!(
        evaluate_task_diff(&task, &allowed, &[]).is_empty(),
        "in-scope diff with no frozen edit must be clean"
    );

    // SPEC-H06:AC-1 — a malformed task brief fails closed in the diff gate too.
    let findings = evaluate_task_diff("# plain markdown", &[], &[]);
    assert!(
        findings
            .iter()
            .any(|f| f.rule_id == "HG-DOC-CONTRACT-MISSING"),
        "{findings:?}"
    );
}

#[test]
fn real_spec_h06_self_contract_resolves() {
    // SPEC-H06:AC-1, SPEC-H06:AC-7 — the spec dogfoods its own contract.
    let text = include_str!("../../../docs/specs/SPEC-H06-sdlc-doc-chain-and-anti-slop-gates.md");
    let inputs = ContractInputs {
        specs: vec![(
            "docs/specs/SPEC-H06-sdlc-doc-chain-and-anti-slop-gates.md".to_string(),
            text.to_string(),
        )],
        repo_files: BTreeSet::from([String::from(
            "docs/adr/ADR-H04-verification-ux-receipts-and-anti-slop-ratchet.md",
        )]),
        horizons: BTreeSet::from([
            "MVP-0".to_string(),
            "MVP-1".to_string(),
            "V1".to_string(),
            "V2".to_string(),
            "Visão Ideal".to_string(),
        ]),
        ..ContractInputs::default()
    };
    let findings = evaluate_docs(&inputs);
    for rule in [
        "HG-DOC-DANGLING",
        "HG-DOC-CONTRACT-MISSING",
        "HG-DESIGN-MISSING",
    ] {
        assert!(
            !findings.iter().any(|f| f.rule_id == rule),
            "{rule} must not fire: {findings:?}"
        );
    }
    assert!(
        findings.iter().any(|f| f.rule_id == "HG-AC-UNCOVERED"),
        "AC-UNCOVERED is expected before task coverage exists: {findings:?}"
    );
}

#[test]
fn red_subject_task_matches_only_the_exact_shape() {
    // SPEC-H06:AC-4 — lookalike subjects are ordinary commits, not RED commits.
    for (subject, want) in [
        ("test(T04): RED", Some("T04")),
        ("test(T123Ab): RED", Some("T123Ab")),
        ("test(T04):RED", None),
        ("test(T04): red", None),
        ("feat(T04): RED", None),
        ("test(04): RED", None),
        ("test(T): RED", None),
        ("test(T04): RED extra", None),
    ] {
        assert_eq!(
            red_subject_task(subject).as_deref(),
            want,
            "subject: {subject}"
        );
    }
}

#[test]
fn classify_red_requires_failure_and_an_assertion_marker() {
    // SPEC-H06:AC-4 — a build or import error without a marker is not RED proof.
    let markers = vec!["panicked at".to_string(), "assertion".to_string()];
    assert!(classify_red(
        101,
        "thread 'main' panicked at src/lib.rs:3\nassertion `left == right` failed",
        &markers,
    )
    .is_ok());

    for (exit, output, marks, message) in [
        (
            0,
            "panicked at ... assertion failed",
            markers.clone(),
            "RED run passed (exit 0)",
        ),
        (
            1,
            "error[E0433]: failed to resolve: use of undeclared crate",
            markers.clone(),
            "RED run failed without an assertion marker (build or import error?)",
        ),
        (
            101,
            "panicked at ... assertion failed",
            Vec::<String>::new(),
            "pack has no red_assertion_markers",
        ),
    ] {
        let got = classify_red(exit, output, &marks).err();
        assert_eq!(
            got.as_ref().map(|f| f.rule_id.as_str()),
            Some("HG-RED-UNPROVEN")
        );
        assert_eq!(got.as_ref().map(|f| f.message.as_str()), Some(message));
    }
}

#[test]
fn red_commit_allowed_gates_staged_paths_to_frozen_tests() {
    // SPEC-H06:AC-13 — the gate exempts only in-scope frozen test paths.
    let brief = task_doc("SPEC-V", "AC-4");
    let any_task = |_t: &str| Some(brief.clone());
    let staged = vec!["src/contract_tests.rs".to_string()];

    assert!(red_commit_allowed("test(T04): RED", &staged, any_task));
    assert!(!red_commit_allowed(
        "test(T04): RED",
        &[
            "src/contract_tests.rs".to_string(),
            "src/contract.rs".to_string(),
        ],
        any_task,
    ));
    assert!(!red_commit_allowed("test(T04): RED", &[], any_task));

    let no_brief = |_t: &str| None;
    assert!(!red_commit_allowed("test(T04): RED", &staged, no_brief));
    assert!(!red_commit_allowed("feat(T04): RED", &staged, any_task));

    // SPEC-H06:AC-13 — an empty tests_frozen list can never authorize a commit.
    let no_frozen = |_t: &str| Some("---\nspec: SPEC-V\ntests_frozen: []\n---\n".to_string());
    assert!(!red_commit_allowed("test(T04): RED", &staged, no_frozen));

    // The parsed task id reaches the brief lookup.
    let only_t04 = |t: &str| (t == "T04").then(|| brief.clone());
    assert!(!red_commit_allowed("test(T09): RED", &staged, only_t04));
}

// SPEC-H07:AC-1
#[test]
fn atr_gates_reads_bold_gate_cells_only() {
    // Only bold ATR-letters-digits cells are gates; deduped in first-seen order.
    let k01 = gate("K", "01");
    let t02 = gate("T", "02");
    let k03 = gate("K", "03");
    let doc005 = atr_id("005");
    let table = format!(
        "| Gate | Note |\n| **{k01}** | one |\n| **{t02}** | two |\n\
         | {k03} | no bold |\n| **{doc005}** | doc id |\n| **{k01}** | dup |\n"
    );
    assert_eq!(atr_gates(&table), vec![k01, t02]);
}

// SPEC-H07:AC-1
#[test]
fn atr_acceptance_source_resolves_and_dangles() {
    // An atrs entry must resolve to exactly one docs/atrs file.
    let atr = atr_id("005");
    let g = gate("K", "01");
    let lines = spec_lines(&[atr.as_str()], None);
    let mut ok = spec_inputs(&lines);
    let path = format!("docs/atrs/{atr}-gates.md");
    ok.repo_files.insert(path.clone());
    ok.atrs.push((path, atr_doc(&atr, &[g.as_str()])));
    check(
        "atr resolves",
        &ok,
        &[],
        &["HG-DOC-DANGLING", "HG-DOC-CONTRACT-MISSING"],
    );

    let bad = spec_inputs(&lines);
    let findings = evaluate_docs(&bad);
    assert!(
        findings.iter().any(|f| {
            f.rule_id == "HG-DOC-DANGLING" && f.message == format!("{atr} resolves to 0 files")
        }),
        "{findings:?}"
    );
    check(
        "atr dangling",
        &bad,
        &["HG-DOC-DANGLING"],
        &["HG-DOC-CONTRACT-MISSING"],
    );
}

// SPEC-H07:AC-3
#[test]
fn acceptance_source_needs_acs_or_atrs() {
    // A non-empty atrs list alone satisfies the source rule.
    let atr = atr_id("005");
    let lines = spec_lines(&[atr.as_str()], None);
    let mut only_atrs = spec_inputs(&lines);
    only_atrs
        .repo_files
        .insert(format!("docs/atrs/{atr}-gates.md"));
    check("atrs only", &only_atrs, &[], &["HG-DOC-CONTRACT-MISSING"]);

    // Neither source fires the combined message.
    let lines = spec_lines(&[], None);
    let none = spec_inputs(&lines);
    let findings = evaluate_docs(&none);
    assert!(
        findings.iter().any(|f| {
            f.rule_id == "HG-DOC-CONTRACT-MISSING" && f.message.contains("has no acs or atrs")
        }),
        "{findings:?}"
    );
}

// SPEC-H07:AC-9
#[test]
fn draft_skips_uncovered_but_keeps_other_checks() {
    // A draft keeps dangling checks but drops coverage.
    let atr = atr_id("005");
    let g = gate("K", "01");
    let lines = spec_lines(&[atr.as_str()], Some("draft"));
    let mut draft = spec_inputs(&lines);
    let path = format!("docs/atrs/{atr}-gates.md");
    draft.repo_files.insert(path.clone());
    draft.atrs.push((path, atr_doc(&atr, &[g.as_str()])));
    check(
        "draft",
        &draft,
        &[],
        &["HG-AC-UNCOVERED", "HG-DOC-DANGLING"],
    );

    let missing = atr_id("009");
    let lines = spec_lines(&[missing.as_str()], Some("draft"));
    let dangling = spec_inputs(&lines);
    check(
        "draft dangling",
        &dangling,
        &["HG-DOC-DANGLING"],
        &["HG-AC-UNCOVERED"],
    );
}

// SPEC-H07:AC-9
#[test]
fn invalid_status_fails_closed() {
    // Only draft and active are valid status values.
    let mut lines: Vec<String> = VALID.iter().map(|l| l.to_string()).collect();
    lines.push("status: wip".to_string());
    let inputs = spec_inputs(&lines);
    let findings = evaluate_docs(&inputs);
    assert!(
        findings.iter().any(|f| {
            f.rule_id == "HG-DOC-CONTRACT-MISSING"
                && f.message.contains("status must be draft or active")
        }),
        "{findings:?}"
    );
}

// SPEC-H07:AC-2
#[test]
fn gate_citations_cover_or_fail_like_acs() {
    // A gate needs a test citation and a task brief entry.
    let atr = atr_id("005");
    let g = gate("K", "01");
    let lines = spec_lines(&[atr.as_str()], None);
    let make = || {
        let mut inputs = spec_inputs(&lines);
        let path = format!("docs/atrs/{atr}-gates.md");
        inputs.repo_files.insert(path.clone());
        inputs.atrs.push((path, atr_doc(&atr, &[g.as_str()])));
        inputs
            .tests
            .push(("tests/probe.rs".into(), format!("// {g}\nfn probe() {{}}")));
        inputs
    };

    let mut both = make();
    both.tasks
        .push(("docs/tasks/SPEC-V/T99.md".into(), task_doc("SPEC-V", &g)));
    assert!(
        evaluate_docs(&both).is_empty(),
        "covered gate must be clean"
    );

    let no_task = make();
    let findings = evaluate_docs(&no_task);
    assert!(
        findings
            .iter()
            .any(|f| { f.rule_id == "HG-AC-UNCOVERED" && f.message.contains("no task coverage") }),
        "{findings:?}"
    );

    let mut no_citation = make();
    no_citation.tests.clear();
    no_citation
        .tasks
        .push(("docs/tasks/SPEC-V/T99.md".into(), task_doc("SPEC-V", &g)));
    let findings = evaluate_docs(&no_citation);
    assert!(
        findings
            .iter()
            .any(|f| { f.rule_id == "HG-AC-UNCOVERED" && f.message.contains("no test citation") }),
        "{findings:?}"
    );
}

// SPEC-H07:AC-2
#[test]
fn undeclared_gate_citation_is_orphan() {
    // A bare gate no ATR declares is an orphan, but only in a repo that has ATRs.
    let unknown = gate("Z", "09");
    for has_atrs in [true, false] {
        let mut inputs = base_inputs(vec![("docs/specs/SPEC-V.md", spec_doc(DESIGN_BODY, VALID))]);
        let task = task_doc("SPEC-V", "AC-1");
        inputs.tasks.push(("docs/tasks/SPEC-V/T99.md".into(), task));
        let test = format!("// {}\n// {unknown}\nfn probe() {{}}", cite("SPEC-V", 1));
        inputs.tests.push(("tests/probe.rs".into(), test));
        if has_atrs {
            let doc = atr_doc(&atr_id("001"), &[&gate("K", "01")]);
            inputs.atrs.push(("docs/atrs/ATR-001-x.md".into(), doc));
        }
        let findings = evaluate_docs(&inputs);
        let orphan = findings.iter().any(|f| {
            f.rule_id == "HG-AC-ORPHAN" && f.message.contains("is not declared by any ATR")
        });
        assert_eq!(orphan, has_atrs, "{findings:?}");
    }
}

// SPEC-H07:AC-10
#[test]
fn legacy_spec_citations_are_ignored() {
    // A citation of a legacy spec never orphans, by id or by path glob.
    for (legacy, path) in [
        ("SPEC-V", "docs/specs/SPEC-V.md"),
        ("specs/*.md", "specs/old.md"),
    ] {
        let mut inputs = base_inputs(vec![(path, spec_doc(DESIGN_BODY, VALID))]);
        inputs.legacy.push(legacy.to_string());
        inputs.tests.push((
            "tests/probe.rs".into(),
            format!("fn probe() {{ /* {} */ }}", cite("SPEC-V", 1)),
        ));
        let findings = evaluate_docs(&inputs);
        assert!(
            !findings.iter().any(|f| f.rule_id == "HG-AC-ORPHAN"),
            "{legacy}: {findings:?}"
        );
        assert!(
            !findings.iter().any(|f| f.rule_id == "HG-DOC-DANGLING"),
            "{legacy}: {findings:?}"
        );
    }
}
