use super::{classify_comment, CommentSlop};

// SPEC-H06:AC-11
#[test]
fn test_classify_comment_table() {
    let cases: &[(&str, Option<CommentSlop>)] = &[
        (
            "====================================",
            Some(CommentSlop::Banner),
        ),
        ("------", Some(CommentSlop::Banner)),
        ("🚀 ship it", Some(CommentSlop::DecorativeEmoji)),
        ("ship it ✨", Some(CommentSlop::DecorativeEmoji)),
        ("TODO: improve this", Some(CommentSlop::VagueTodo)),
        ("FIXME cleanup later", Some(CommentSlop::VagueTodo)),
        ("end", Some(CommentSlop::EndMarker)),
        ("END OF FUNCTION", Some(CommentSlop::EndMarker)),
        ("Step 1: load config", Some(CommentSlop::StepNarration)),
        ("2) run the verifier", Some(CommentSlop::StepNarration)),
        (
            "Stripe retries webhooks for 3 days; dedupe by event id.",
            None,
        ),
        (
            "TODO(T12): generate task briefs from the section 4 table",
            None,
        ),
        ("step function for the integrator", None),
        ("✓ passes", None),
        ("", None),
        ("-->", None),
    ];
    for (body, expected) in cases {
        assert_eq!(classify_comment(body), *expected, "body: {body:?}");
    }
}
