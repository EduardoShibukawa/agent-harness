use super::*;
use crate::contract::tests::{base_inputs, check, cite, spec_doc, task_doc, DESIGN_BODY, VALID};
use crate::contract::{evaluate_docs, ContractInputs};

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

fn spec_inputs<S: AsRef<str>>(lines: &[S]) -> ContractInputs {
    base_inputs(vec![("docs/specs/SPEC-V.md", spec_doc(DESIGN_BODY, lines))])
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

// SPEC-H08:AC-6
#[test]
fn ranged_citations_expand_only_when_the_shape_matches() {
    let a01 = gate("A", "01");
    let a07 = gate("A", "07");
    let a52 = gate("A", "52");
    let a007 = gate("A", "007");
    let b03 = gate("B", "03");
    let t01 = gate("T", "01");
    let t04 = gate("T", "04");
    let short = |id: &str| id.trim_start_matches("ATR-").to_string();
    let seven: Vec<String> = (1..=7).map(|n| gate("A", &format!("{n:02}"))).collect();
    let four: Vec<String> = (1..=4).map(|n| gate("T", &format!("{n:02}"))).collect();
    for (text, want) in [
        (format!("// {a01} through {}\n", short(&a07)), seven.clone()),
        (format!("// {a01}..{}\n", short(&a07)), seven.clone()),
        (format!("// {a01}..{a07}\n"), seven),
        (format!("// {t01}-{}\n", short(&t04)), four),
        (format!("// {a01}..{}\n", short(&b03)), vec![a01.clone()]),
        (format!("// {a07}..{}\n", short(&a01)), vec![a07.clone()]),
        (format!("// {a01}..{}\n", short(&a007)), vec![a01.clone()]),
        (format!("// {a01}..{}\n", short(&a52)), vec![a01]),
    ] {
        assert_eq!(gate_citations(&text), want, "text: {text}");
    }
}

// SPEC-H08:AC-7
#[test]
fn test_name_citations_require_letters_after_the_prefix() {
    let a02 = gate("A", "02");
    let k10 = gate("K", "10");
    let lower = format!("test_atr_{}{}", "a", "02");
    let upper = format!("TEST_ATR_{}{}", "K", "10");
    let digits_only = format!("test_atr_{}", "005");
    let no_separator = format!("test_atr{}_a02", "x");
    for (text, want) in [
        (format!("fn {lower}_x() {{}}"), vec![a02]),
        (format!("fn {upper}() {{}}"), vec![k10]),
        (format!("fn {digits_only}_x() {{}}"), Vec::new()),
        (format!("fn {no_separator}() {{}}"), Vec::new()),
    ] {
        assert_eq!(gate_citations(&text), want, "text: {text}");
    }
}

// SPEC-H08:AC-11
#[test]
fn fail_closed_atr_and_status_edges() {
    let atr005 = atr_id("005");
    let atr009 = atr_id("009");
    let k01 = gate("K", "01");
    let good_path = format!("docs/atrs/{atr005}-gates.md");
    for (name, path, doc, fragment) in [
        (
            "id mismatch",
            format!("docs/atrs/{atr009}-gates.md"),
            atr_doc(&atr005, &[k01.as_str()]),
            "differs",
        ),
        (
            "zero gates",
            good_path.clone(),
            atr_doc(&atr005, &[]),
            "no gates",
        ),
    ] {
        let mut inputs = ContractInputs::default();
        inputs.atrs.push((path.clone(), doc));
        let findings = evaluate_docs(&inputs);
        assert!(
            findings.iter().any(|f| {
                f.rule_id == "HG-DOC-CONTRACT-MISSING"
                    && f.path == path
                    && f.message.contains(fragment)
                    && !f.message.contains('\n')
            }),
            "{name}: {findings:?}"
        );
    }

    let mut lines: Vec<String> = VALID.iter().map(|l| l.to_string()).collect();
    lines.push("status: [draft]".to_string());
    let findings = evaluate_docs(&spec_inputs(&lines));
    assert!(
        findings.iter().any(|f| {
            f.rule_id == "HG-DOC-CONTRACT-MISSING"
                && f.message.contains("status")
                && !f.message.contains('\n')
        }),
        "{findings:?}"
    );
}

// SPEC-H08:AC-11
#[test]
fn no_space_gate_row_parses() {
    let k01 = gate("K", "01");
    let atr001 = atr_id("001");
    let path = format!("docs/atrs/{atr001}-gates.md");
    let doc = format!("---\nid: {atr001}\n---\n| Gate |\n| --- |\n|**{k01}**|\n");
    assert_eq!(atr_gates(&doc), vec![k01], "no-space row must parse");
    let mut inputs = ContractInputs::default();
    inputs.atrs.push((path, doc));
    assert!(evaluate_docs(&inputs).is_empty(), "{inputs:?}");
}
