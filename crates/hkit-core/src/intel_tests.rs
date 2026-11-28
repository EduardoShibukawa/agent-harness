use super::*;

#[test]
fn test_format_jit_context_bounded_on_utf8_boundary() {
    let bundle = JitContextBundle {
        changed_files: vec!["src/lib.rs".to_string()],
        symbols: (0..400u32)
            .map(|i| SymbolSignature {
                path: "src/é.rs".to_string(),
                line: i,
                kind: "fn".to_string(),
                signature: format!("pub fn função_{i}() -> 漢字"),
            })
            .collect(),
        diagnostics: vec![LspDiagnostic {
            path: "src/lib.rs".to_string(),
            line: 3,
            severity: "warning".to_string(),
            message: "unused import".to_string(),
            source: "rust-analyzer".to_string(),
        }],
        co_change_hotspots: vec![CoChangeHotspot {
            file: "a.rs".to_string(),
            partner: "b.rs".to_string(),
            count: 7,
        }],
        lsp_backend: "rust-analyzer".to_string(),
    };
    let rendered = format_jit_context(&bundle, crate::MAX_FAIL_OUTPUT_BYTES);
    assert!(rendered.len() <= crate::MAX_FAIL_OUTPUT_BYTES);
    assert!(std::str::from_utf8(rendered.as_bytes()).is_ok());
    let mut summary = bundle.clone();
    summary.symbols.clear();
    let compact = format_jit_context(&summary, crate::MAX_FAIL_OUTPUT_BYTES);
    assert!(compact.starts_with("changed(1): src/lib.rs"));
    assert!(compact.contains("diag src/lib.rs:3 [warning] unused import"));
    assert!(compact.contains("cochange a.rs <-> b.rs x7"));
    assert!(compact.ends_with("lsp: rust-analyzer"));
    let tiny = format_jit_context(&bundle, 32);
    assert!(tiny.len() <= 32);
    assert_eq!(format_jit_context(&bundle, 0), "");
}

#[test]
fn route_normalization_keeps_real_routes_and_drops_params_and_assets() {
    assert_eq!(normalize_route_key("/health"), Some("/health".to_string()));
    assert_eq!(
        normalize_route_key("/api/customers/{id}?full=1"),
        Some("/api/customers/:".to_string())
    );
    assert_eq!(normalize_route_key("/altpay/:id/"), None);
    assert_eq!(normalize_route_key("/static/app.js"), None);
    assert_eq!(normalize_route_key("api/no-leading-slash"), None);
    assert_eq!(normalize_route_key("/has space/x"), None);
    assert_eq!(normalize_route_key("/"), None);
    assert_eq!(
        compose_router_prefix(Some("/altpay"), "/budget"),
        Some("/altpay/budget".to_string())
    );
    assert_eq!(
        compose_router_prefix(Some("/altpay"), ""),
        Some("/altpay".to_string())
    );
}

#[test]
fn hint_pure_helpers_cover_mode_spans_imports_cochange_and_renderer() {
    assert_eq!(hint_mode(None), HintMode::Search);
    assert_eq!(hint_mode(Some("both")), HintMode::Both);
    assert_eq!(hint_mode(Some("SEARCH")), HintMode::Search);
    assert_eq!(hint_mode(Some("edit")), HintMode::Edit);
    assert_eq!(hint_mode(Some("garbage")), HintMode::Off);
    let spans = vec![
        SymbolSpan {
            path: "a.rs".into(),
            start_line: 1,
            end_line: 100,
            kind: "fn".into(),
            name: "outer".into(),
        },
        SymbolSpan {
            path: "a.rs".into(),
            start_line: 10,
            end_line: 20,
            kind: "fn".into(),
            name: "inner".into(),
        },
    ];
    assert_eq!(
        enclosing_span(&spans, 15).map(|s| s.name.as_str()),
        Some("inner")
    );
    assert_eq!(
        enclosing_span(&spans, 50).map(|s| s.name.as_str()),
        Some("outer")
    );
    assert!(enclosing_span(&spans, 150).is_none());
    assert_eq!(
        normalize_import_path("crates/hkit-cli/src/ast.rs", "../core/lib.rs"),
        "crates/hkit-cli/core/lib.rs".to_string()
    );
    assert_eq!(
        normalize_import_path("src/a.ts", "./b"),
        "src/b".to_string()
    );
    assert_eq!(
        normalize_import_path("src/a.ts", "lodash"),
        "lodash".to_string()
    );
    let commits = vec![
        vec!["src/a.rs".to_string(), "src/b.rs".to_string()],
        vec![
            "src/a.rs".to_string(),
            "src/b.rs".to_string(),
            "src/c.rs".to_string(),
        ],
        (0..25)
            .map(|i| format!("bulk/f{i}.rs"))
            .chain(["src/a.rs".to_string()])
            .collect(),
    ];
    let hot = compute_co_change(&commits, &["src/a.rs".to_string()], 3);
    assert_eq!(hot.len(), 2);
    assert_eq!(hot[0].partner, "src/b.rs");
    assert_eq!(hot[0].count, 2);
    assert_eq!(hot[1].count, 1);
    let rendered = render_post_hint(&["z".into(), "a".into(), "a".into()], 400);
    assert_eq!(rendered.as_deref(), Some("a\nz"));
    assert_eq!(render_post_hint(&[], 400), None);
    assert!(
        render_post_hint(&["x".repeat(300)], 10)
            .unwrap_or_default()
            .len()
            <= 10
    );
}
