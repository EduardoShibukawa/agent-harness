use super::*;
use std::fs;
use std::path::PathBuf;

fn repo(tag: &str, extra: &str) -> PathBuf {
    let dir = std::env::temp_dir().join(format!("hkit-shadow-state-{tag}-{}", std::process::id()));
    let _ = fs::remove_dir_all(&dir);
    let _ = fs::create_dir_all(&dir);
    let _ = fs::write(
        dir.join("harness.yaml"),
        format!("version: 1\nproject_name: t06\n{extra}"),
    );
    dir
}

#[test]
fn t06_receipt_mode_changes_the_profile_but_absent_and_always_do_not() {
    let _guard = crate::tests::ENV_LOCK
        .lock()
        .unwrap_or_else(|err| err.into_inner());
    let absent = repo("absent", "");
    let always = repo("always", "completion_proof_auto_verify: always\n");
    let receipt = repo("receipt", "completion_proof_auto_verify: receipt\n");

    assert_eq!(
        auto_verify_mode(&absent),
        hkit_core::config::CompletionProofAutoVerify::Always
    );
    assert_eq!(
        auto_verify_mode(&always),
        hkit_core::config::CompletionProofAutoVerify::Always
    );
    assert_eq!(
        auto_verify_mode(&receipt),
        hkit_core::config::CompletionProofAutoVerify::Receipt
    );

    assert_eq!(
        profile(&absent),
        profile(&always),
        "absent and `always` must keep today's profile hash"
    );
    assert_ne!(
        profile(&absent),
        profile(&receipt),
        "`receipt` must be attributable in the profile"
    );
    for dir in [&absent, &always, &receipt] {
        let _ = fs::remove_dir_all(dir);
    }
}
