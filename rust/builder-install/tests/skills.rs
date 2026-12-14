use anyhow::Result;
use builder_install::install_skills;
use std::{
    fs,
    path::{Path, PathBuf},
};

fn package() -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR"))
        .join("../..")
        .canonicalize()
        .unwrap()
}

#[test]
fn standalone_routes_install_complete_skills_once() -> Result<()> {
    let root = package();
    let temp = tempfile::tempdir()?;
    for (client, folder) in [
        ("claude", ".claude/skills"),
        ("codex", ".agents/skills"),
        ("cursor", ".cursor/skills"),
        ("cline", ".cline/skills"),
        ("hermes", ".hermes/skills"),
        ("kiro", ".kiro/skills"),
        ("opencode", ".opencode/skills"),
        ("antigravity", ".agents/skills"),
        ("pi", ".agents/skills"),
        ("gemini", ".agents/skills"),
        ("copilot", ".github/skills"),
        ("vscode", ".github/skills"),
        ("openclaw", "skills"),
    ] {
        let project = temp.path().join(format!("new workspace {client}"));
        fs::create_dir(&project)?;
        let dest = project.join(folder);
        assert_eq!(install_skills(&root, &project, client, true)?["changes"], 5);
        assert_eq!(fs::read_dir(&project)?.count(), 0);
        assert_eq!(
            install_skills(&root, &project, client, false)?["changes"],
            5
        );
        assert_eq!(fs::read_dir(&dest)?.count(), 5);
        for file in fs::read_to_string(root.join("install/skill-files.txt"))?
            .lines()
            .filter(|p| p.starts_with("skills/"))
        {
            assert_eq!(fs::read(root.join(file))?, fs::read(dest.join(&file[7..]))?);
        }
        assert_eq!(
            install_skills(&root, &project, client, false)?["changes"],
            0
        );
    }
    Ok(())
}

#[test]
fn standalone_preflight_never_overwrites_a_skill_or_configuration() -> Result<()> {
    let root = package();
    let temp = tempfile::tempdir()?;
    let path = temp.path().join(".agents/skills/numera-comic-lettering");
    fs::create_dir_all(&path)?;
    fs::write(path.join("SKILL.md"), b"user skill")?;
    assert!(install_skills(&root, temp.path(), "codex", false).is_err());
    assert_eq!(fs::read_dir(path.parent().unwrap())?.count(), 1);
    assert_eq!(fs::read(path.join("SKILL.md"))?, b"user skill");
    assert!(install_skills(&root, temp.path(), "../other", false).is_err());
    assert!(install_skills(&root, &root, "openclaw", true).is_err());
    Ok(())
}

#[cfg(unix)]
#[test]
fn standalone_rejects_linked_host_directories() -> Result<()> {
    let temp = tempfile::tempdir()?;
    let other = tempfile::tempdir()?;
    std::os::unix::fs::symlink(other.path(), temp.path().join(".opencode"))?;
    assert!(install_skills(&package(), temp.path(), "opencode", false).is_err());
    assert_eq!(fs::read_dir(other.path())?.count(), 0);
    Ok(())
}
