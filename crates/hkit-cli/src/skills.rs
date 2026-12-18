//! Install/uninstall the five universal `hkit-*` skills into host skill directories.
#![forbid(unsafe_code)]
#![deny(clippy::unwrap_used, clippy::expect_used, clippy::panic)]
use std::fs;
use std::path::{Path, PathBuf};

const SKILLS: [(&str, &str); 6] = [
    (
        "orchestrate",
        include_str!("../../../skills/orchestrate/SKILL.md"),
    ),
    ("reflect", include_str!("../../../skills/reflect/SKILL.md")),
    ("review", include_str!("../../../skills/review/SKILL.md")),
    ("verify", include_str!("../../../skills/verify/SKILL.md")),
    ("release", include_str!("../../../skills/release/SKILL.md")),
    (
        "hook-hints",
        include_str!("../../../skills/hook-hints/SKILL.md"),
    ),
];

/// Skill destinations relative to `$HOME`. Only `hkit-<name>` dirs are ever touched.
const ROOTS: [&str; 3] = [
    ".gemini/config/skills",
    ".claude/skills",
    ".config/opencode/skills",
];

fn skill_dir_name(name: &str) -> String {
    format!("hkit-{name}")
}

/// Write all `hkit-*` skills into every host skill root under `home`.
/// Existing non-`hkit` sibling dirs (e.g. `orca-cli`) are never modified.
pub(crate) fn install_skills(home: &Path) -> Result<Vec<PathBuf>, String> {
    let mut written = Vec::new();
    for root in ROOTS {
        for (name, body) in SKILLS {
            let dir = home.join(root).join(skill_dir_name(name));
            if dir.is_symlink() {
                return Err(format!(
                    "refusing to write through symlink {}",
                    dir.display()
                ));
            }
            fs::create_dir_all(&dir)
                .map_err(|e| format!("failed to create {}: {e}", dir.display()))?;
            let path = dir.join("SKILL.md");
            fs::write(&path, body)
                .map_err(|e| format!("failed to write {}: {e}", path.display()))?;
            written.push(path);
        }
    }
    Ok(written)
}

/// Remove only the `hkit-<name>` skill dirs under every host skill root.
/// Non-`hkit` sibling dirs are left untouched.
pub(crate) fn uninstall_skills(home: &Path) -> Result<usize, String> {
    let mut removed = 0;
    for root in ROOTS {
        let skills_root = home.join(root);
        for (name, _) in SKILLS {
            let dir = skills_root.join(skill_dir_name(name));
            if dir.is_symlink() {
                return Err(format!("refusing to remove symlink {}", dir.display()));
            }
            if dir.exists() {
                fs::remove_dir_all(&dir)
                    .map_err(|e| format!("failed to remove {}: {e}", dir.display()))?;
                removed += 1;
            }
        }
    }
    Ok(removed)
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::Value;

    const ROLES_JSON: &str = include_str!("../../../roles.json");

    fn temp_home(tag: &str) -> PathBuf {
        let dir = std::env::temp_dir().join(format!("hkit-skills-{tag}-{}", std::process::id()));
        let _ = fs::remove_dir_all(&dir);
        let _ = fs::create_dir_all(&dir);
        dir
    }

    #[test]
    fn install_then_uninstall_preserves_sibling_skill_dirs() {
        let home = temp_home("flow");
        let sibling = home.join(".claude/skills/orca-cli");
        let _ = fs::create_dir_all(&sibling);
        let _ = fs::write(sibling.join("SKILL.md"), "user skill");

        let written = install_skills(&home).unwrap_or_default();
        assert_eq!(written.len(), SKILLS.len() * ROOTS.len());
        for root in ROOTS {
            for (name, _) in SKILLS {
                let path = home.join(root).join(skill_dir_name(name)).join("SKILL.md");
                assert!(path.exists(), "installed skill missing: {}", path.display());
            }
        }
        assert_eq!(
            fs::read_to_string(sibling.join("SKILL.md")).unwrap_or_default(),
            "user skill",
            "install must not touch sibling skills"
        );

        let removed = uninstall_skills(&home).unwrap_or_default();
        assert_eq!(removed, SKILLS.len() * ROOTS.len());
        for root in ROOTS {
            for (name, _) in SKILLS {
                assert!(!home.join(root).join(skill_dir_name(name)).exists());
            }
        }
        assert!(sibling.exists(), "uninstall must keep sibling skills");
        assert_eq!(
            fs::read_to_string(sibling.join("SKILL.md")).unwrap_or_default(),
            "user skill"
        );
        let _ = fs::remove_dir_all(&home);
    }

    // SPEC-H35:AC-2 — the post-implementation verify skill stays <= 60 lines.
    #[test]
    fn embedded_skills_have_matching_frontmatter_names() {
        for (name, body) in SKILLS {
            let expected = format!("name: {}", skill_dir_name(name));
            assert!(
                body.lines().take(5).any(|line| line.trim() == expected),
                "skill {name} missing frontmatter `{expected}`"
            );
            assert!(body.lines().count() <= 60, "skill {name} exceeds 60 lines");
        }
    }

    #[test]
    fn roles_json_pools_are_existing_model_pool_variants() {
        let roles: Value = serde_json::from_str(ROLES_JSON).unwrap_or_default();
        let role_map = roles.get("roles").and_then(Value::as_object);
        assert!(role_map.is_some(), "roles.json must contain a roles object");
        let mut seen = 0;
        for role in role_map.into_iter().flatten().map(|(_, v)| v) {
            let pool = role.get("pool").and_then(Value::as_str).unwrap_or_default();
            let parsed: Result<hkit_core::ModelPool, _> = serde_json::from_value(Value::from(pool));
            assert!(parsed.is_ok(), "pool `{pool}` is not a ModelPool variant");
            seen += 1;
        }
        assert!(seen > 0, "roles.json must define at least one role");
    }
}
