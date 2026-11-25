//! Parameterized table-driven contract test for the 5-dialect AST extractor.
#![forbid(unsafe_code)]
#![deny(clippy::unwrap_used, clippy::expect_used, clippy::panic)]

use crate::ast::extract_file_facts;
use hkit_core::RouteRole;

type SpanCase = (u32, u32, &'static str);
type RouteCase = (RouteRole, &'static str, Option<&'static str>);
type Case<'a> = (
    &'a str,
    &'a str,
    &'a [SpanCase],
    &'a [&'a str],
    &'a [RouteCase],
);

#[test]
fn ast_extracts_spans_imports_and_routes_for_all_dialects() {
    // (path, source, spans [(line, end, name)], imports, routes [(role, key, method)])
    let cases: &[Case<'_>] = &[
        (
            "src/lib.rs",
            "use crate::b;\nmod helper;\npub struct Config { x: u8 }\npub fn alpha() {\n  let _ = 1;\n}\n",
            &[(2, 2, "helper"), (3, 3, "Config"), (4, 6, "alpha")],
            &["crate::b", "helper"],
            &[],
        ),
        (
            "src/api.py",
            "from fastapi import APIRouter\nimport os\nrouter = APIRouter(prefix=\"/api\")\n@router.get(\"/health\")\ndef health():\n    return 1\n\nclass Service:\n    def run(self):\n        return \"/other/path\"\n",
            &[(4, 6, "health"), (8, 10, "Service"), (9, 10, "run")],
            &["fastapi", "os"],
            &[
                (RouteRole::Declares, "/api/health", Some("GET")),
                (RouteRole::Uses, "/other/path", None),
            ],
        ),
        (
            "src/app.js",
            "import x from './x.js';\nconst alpha = (v) => {\n  return v.map(i => i + 1);\n};\nexport const beta = () => 2;\nclass Widget {\n  render = () => {\n    return \"/ui/page\";\n  };\n}\n",
            &[(2, 4, "alpha"), (5, 5, "beta"), (6, 10, "Widget"), (7, 9, "render")],
            &["./x.js"],
            &[(RouteRole::Uses, "/ui/page", None)],
        ),
        (
            "src/app.ts",
            "import { y } from './y';\nexport const alpha = (v: number): number => {\n  return v;\n};\nclass Widget {\n  render = () => \"/ts/page\";\n}\n",
            &[(2, 4, "alpha"), (5, 7, "Widget"), (6, 6, "render")],
            &["./y"],
            &[(RouteRole::Uses, "/ts/page", None)],
        ),
        (
            "src/app.tsx",
            "import z from './z';\nconst Comp = () => {\n  return <div>{\"/tsx/page\"}</div>;\n};\nclass Box {\n  view = () => \"/tsx/box\";\n}\n",
            &[(2, 4, "Comp"), (5, 7, "Box"), (6, 6, "view")],
            &["./z"],
            &[
                (RouteRole::Uses, "/tsx/box", None),
                (RouteRole::Uses, "/tsx/page", None),
            ],
        ),
    ];
    for (path, src, spans, imports, routes) in cases {
        let facts = extract_file_facts(path, src);
        let got_spans: Vec<(u32, u32, &str)> = facts
            .spans
            .iter()
            .map(|s| (s.start_line, s.end_line, s.name.as_str()))
            .collect();
        assert_eq!(&got_spans[..], *spans, "spans for {path}");
        let got_imports: Vec<&str> = facts.imports.iter().map(String::as_str).collect();
        assert_eq!(&got_imports[..], *imports, "imports for {path}");
        let got_routes: Vec<(RouteRole, &str, Option<&str>)> = facts
            .routes
            .iter()
            .map(|r| (r.role, r.key.as_str(), r.method.as_deref()))
            .collect();
        assert_eq!(&got_routes[..], *routes, "routes for {path}");
    }
}
