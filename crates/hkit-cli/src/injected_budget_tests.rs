//! SPEC-H41 T04 M4: ratchet on hkit's bounded injected surfaces.
//! Idea-level port of atlas tests/surface.rs; no atlas code copied.
use crate::intel::capsule::CAPSULE_MAX_BYTES;
use hkit_core::{
    format_post_compact_capsule, CapsuleFileSummary, DomAnchor, DomAnchorKind, LspDiagnostic,
    PostCompactCapsuleInput, SymbolSignature,
};

/// Raise only with a reason: 2026-12-03 7680 initial (SPEC-H41 M4, idea from atlas tests/surface.rs).
pub(crate) const INJECTED_BUDGET_BYTES: usize = 7680;

#[test]
fn bounded_surface_caps_fit_the_injected_budget() {
    let sum = CAPSULE_MAX_BYTES + crate::hints::MAX_SESSION_BYTES;
    assert!(sum <= INJECTED_BUDGET_BYTES, "bounded sum is {sum} B");
}

#[test]
fn worst_case_capsule_stays_within_its_cap() {
    let long = "x".repeat(512);
    let mut input = PostCompactCapsuleInput {
        verify_commands: (0..64).map(|i| format!("v{i}{long}")).collect(),
        git_status: (0..96).map(|i| format!(" M src/m{i}.rs {long}")).collect(),
        jit_diagnostics: (0..48)
            .map(|i| LspDiagnostic {
                path: format!("src/m{i}.rs"),
                line: i,
                severity: "ERROR".into(),
                message: long.clone(),
                source: "rustc".into(),
            })
            .collect(),
        ..Default::default()
    };
    for i in 0..120u32 {
        let path = format!("src/m{i}.js");
        input.files.push(CapsuleFileSummary {
            path: path.clone(),
            lines: 400,
            anchors: vec![DomAnchor {
                path,
                line: i + 1,
                kind: DomAnchorKind::Id,
                name: long.clone(),
            }],
            symbols: (0..8)
                .map(|j| SymbolSignature {
                    path: format!("src/m{i}.js"),
                    line: j,
                    kind: "fn".into(),
                    signature: long.clone(),
                })
                .collect(),
        });
    }
    let out = format_post_compact_capsule(&input, CAPSULE_MAX_BYTES);
    assert!(out.len() <= CAPSULE_MAX_BYTES, "used {} B", out.len());
}
