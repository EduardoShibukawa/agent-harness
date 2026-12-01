use hkit_core::analyze_source_complexity;

fn score(source: &str) -> (u32, u32) {
    let c = analyze_source_complexity("m.py", source);
    (c.max_function_lines, c.max_nesting_depth)
}

#[test]
fn docstring_content_does_not_end_function_early() {
    let src = "def f():\n    \"\"\"Doc.\nNot indented\n    \"\"\"\n    return 1\n";
    assert_eq!(score(src), (4, 1));
}

#[test]
fn def_inside_string_is_not_a_function() {
    let src = "X = \"\"\"\ndef fake():\n    pass\n    pass\n    pass\n\"\"\"\ndef real():\n    return 1\n";
    let c = analyze_source_complexity("m.py", src);
    assert_eq!(c.max_function_lines, 1);
}

#[test]
fn comment_line_between_body_lines_does_not_end_function() {
    let src = "def f():\n    a = 1\n# note\n    b = 2\n";
    let c = analyze_source_complexity("m.py", src);
    assert_eq!(c.max_function_lines, 3);
}

#[test]
fn trailing_blank_and_comment_lines_are_not_counted() {
    let src = "def f():\n    a = 1\n\n\ndef g():\n    b = 1\n    c = 2\n";
    let c = analyze_source_complexity("m.py", src);
    assert_eq!(c.max_function_lines, 2);

    let src = "def f():\n    a = 1\n    # tail\n\n\n";
    let c = analyze_source_complexity("m.py", src);
    assert_eq!(c.max_function_lines, 1);
}

#[test]
fn comment_and_string_lines_do_not_add_nesting() {
    let src = "def f():\n    x = 1\n            # deep comment\n    s = \"\"\"\n            deep text\n    \"\"\"\n";
    assert_eq!(score(src), (5, 1));
}

#[test]
fn existing_analyzer_behavior_is_preserved() {
    let mut src = String::from("def big():\n");
    for _ in 0..40 {
        src.push_str("    x = 1\n");
    }
    src.push_str("def deep():\n");
    for level in 1..=8 {
        for _ in 0..(level * 4) {
            src.push(' ');
        }
        src.push_str("if True:\n");
    }
    let c = analyze_source_complexity("m.py", &src);
    assert_eq!(c.max_function_lines, 40);
    assert!(c.max_nesting_depth >= 8, "depth={}", c.max_nesting_depth);

    let mut src = String::from("async def f():\n");
    for _ in 0..3 {
        src.push_str("    await x()\n");
    }
    let c = analyze_source_complexity("m.py", &src);
    assert_eq!(c.max_function_lines, 3);

    assert_eq!(score(""), (0, 0));

    let c = analyze_source_complexity("m.rs", "fn main() {\n    let x = 1;\n}\n");
    assert_eq!(c.max_function_lines, 3);
}
