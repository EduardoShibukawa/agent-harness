use super::*;

// SPEC-H13:AC-1
#[test]
fn ui_spec_reaches_verifier_args_only_with_a_ui_input() {
    use clap::Parser;

    #[derive(Parser)]
    struct VerifyArgs {
        #[command(flatten)]
        layers: LayerInputs,
    }

    fn parse(args: &[&str]) -> LayerInputs {
        let mut argv = vec!["hkit"];
        argv.extend_from_slice(args);
        let parsed = VerifyArgs::try_parse_from(argv);
        assert!(parsed.is_ok(), "argv must parse: {args:?}");
        match parsed {
            Ok(cli) => cli.layers,
            Err(_) => LayerInputs::default(),
        }
    }

    let cwd = Path::new("/workspace");
    let snapshot = cwd.join("s.json").to_string_lossy().into_owned();
    let spec = cwd.join("d.md").to_string_lossy().into_owned();

    let opts = parse(&["--ui-spec", "d.md"]);
    assert!(ui_verifier_args(&opts, cwd).is_none());

    let opts = parse(&["--ui-snapshot", "s.json"]);
    let args = ui_verifier_args(&opts, cwd);
    assert!(args.is_some());
    let Some(args) = args else { return };
    assert_eq!(args, vec!["--snapshot", snapshot.as_str()]);

    let opts = parse(&["--ui-snapshot", "s.json", "--ui-spec", "d.md"]);
    let args = ui_verifier_args(&opts, cwd);
    assert!(args.is_some());
    let Some(args) = args else { return };
    assert_eq!(
        args,
        vec!["--snapshot", snapshot.as_str(), "--spec", spec.as_str()]
    );
}
