//! Install/uninstall of the host-level opencode trace shim (`~/.opencode/bin/opencode`).
//! Install context is fail-closed; the shim itself is fail-open at runtime.
#![forbid(unsafe_code)]
#![deny(clippy::unwrap_used, clippy::expect_used, clippy::panic)]
use std::fs;
use std::path::Path;

const OPENCODE_SHIM_TEMPLATE: &str = include_str!("../../../adapters/opencode_shim.sh");
/// Current shim marker (see `HKIT_OPENCODE_SHIM=1` in the template) and the legacy
/// unversioned shim's header line, so `install-user` refreshes both idempotently.
const SHIM_MARKERS: [&str; 2] = [
    "HKIT_OPENCODE_SHIM=1",
    "Host-level trace wrapper (hkit fix)",
];

fn is_our_shim(content: &str) -> bool {
    SHIM_MARKERS.iter().any(|m| content.contains(m))
}

/// Install the opencode shim, renaming the existing real binary to `opencode.real`.
/// Fails closed when no real binary exists or a foreign `opencode` file would
/// force clobbering an existing `opencode.real`.
pub(crate) fn install_opencode_shim(home: &Path) -> Result<(), String> {
    let bin_dir = home.join(".opencode/bin");
    let shim_path = bin_dir.join("opencode");
    let real_path = bin_dir.join("opencode.real");
    if shim_path.exists() {
        let content = fs::read_to_string(&shim_path)
            .map_err(|e| format!("failed to read {}: {e}", shim_path.display()))?;
        if !is_our_shim(&content) {
            if real_path.exists() {
                return Err(format!(
                    "refusing: {} is not the hkit shim and {} already exists; \
                     remove one manually to proceed",
                    shim_path.display(),
                    real_path.display()
                ));
            }
            fs::rename(&shim_path, &real_path)
                .map_err(|e| format!("failed to rename existing opencode binary: {e}"))?;
        }
    } else if !real_path.exists() {
        return Err(format!(
            "missing binary: neither {} nor {} exists; install opencode first",
            shim_path.display(),
            real_path.display()
        ));
    }
    fs::create_dir_all(&bin_dir)
        .map_err(|e| format!("failed to create {}: {e}", bin_dir.display()))?;
    let shim = bin_dir.join("opencode");
    fs::write(&shim, OPENCODE_SHIM_TEMPLATE)
        .map_err(|e| format!("failed to write {}: {e}", shim.display()))?;
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        fs::set_permissions(&shim, fs::Permissions::from_mode(0o755))
            .map_err(|e| format!("failed to chmod {}: {e}", shim.display()))?;
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::path::PathBuf;

    fn temp_dir(tag: &str) -> PathBuf {
        let dir = std::env::temp_dir().join(format!("hkit-ocshim-{tag}-{}", std::process::id()));
        let _ = fs::remove_dir_all(&dir);
        let _ = fs::create_dir_all(&dir);
        dir
    }

    fn seed_real(home: &Path) {
        let bin = home.join(".opencode/bin");
        let _ = fs::create_dir_all(&bin);
        let _ = fs::write(bin.join("opencode"), "#!/bin/sh\necho FAKE_REAL \"$@\"\n");
    }

    #[test]
    fn test_install_shim_renames_real_is_idempotent_and_never_clobbers_real() {
        let home = temp_dir("flow");
        seed_real(&home);
        assert_eq!(install_opencode_shim(&home), Ok(()));
        let bin = home.join(".opencode/bin");
        assert_eq!(
            fs::read_to_string(bin.join("opencode.real")).unwrap_or_default(),
            "#!/bin/sh\necho FAKE_REAL \"$@\"\n",
            "original binary must be preserved as opencode.real"
        );
        let shim = fs::read_to_string(bin.join("opencode")).unwrap_or_default();
        assert!(is_our_shim(&shim), "installed shim must carry the marker");
        // Idempotence: second run must not touch opencode.real.
        assert_eq!(install_opencode_shim(&home), Ok(()));
        assert_eq!(
            fs::read_to_string(bin.join("opencode.real")).unwrap_or_default(),
            "#!/bin/sh\necho FAKE_REAL \"$@\"\n"
        );
        let _ = fs::remove_dir_all(&home);
    }

    #[test]
    fn test_install_shim_fails_closed_on_missing_binary_and_foreign_opencode() {
        let home = temp_dir("missing");
        assert!(
            install_opencode_shim(&home).is_err(),
            "no binary at all must fail closed"
        );
        let bin = home.join(".opencode/bin");
        let _ = fs::create_dir_all(&bin);
        let _ = fs::write(bin.join("opencode"), "#!/bin/sh\necho FOREIGN \"$@\"\n");
        let _ = fs::write(bin.join("opencode.real"), "#!/bin/sh\necho OTHER \"$@\"\n");
        assert!(
            install_opencode_shim(&home).is_err(),
            "foreign opencode with existing opencode.real must be refused"
        );
        assert_eq!(
            fs::read_to_string(bin.join("opencode")).unwrap_or_default(),
            "#!/bin/sh\necho FOREIGN \"$@\"\n",
            "refuse path must not modify the foreign file"
        );
        assert_eq!(
            fs::read_to_string(bin.join("opencode.real")).unwrap_or_default(),
            "#!/bin/sh\necho OTHER \"$@\"\n",
            "refuse path must never clobber opencode.real"
        );
        let _ = fs::remove_dir_all(&home);
    }
}
