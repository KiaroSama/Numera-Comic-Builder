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
        assert_eq!(install_skills(&root, &project, client, true)?["changes"], 9);
        assert_eq!(fs::read_dir(&project)?.count(), 0);
        assert_eq!(
            install_skills(&root, &project, client, false)?["changes"],
            9
        );
        assert_eq!(fs::read_dir(&dest)?.count(), 9);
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

#[test]
fn copied_guide_links_stay_inside_the_skill_tree() -> Result<()> {
    let root = package();
    let temp = tempfile::tempdir()?;
    install_skills(&root, temp.path(), "codex", false)?;
    let skills = temp.path().join(".agents/skills").canonicalize()?;
    for path in fs::read_to_string(root.join("install/skill-files.txt"))?
        .lines()
        .filter_map(|line| line.strip_prefix("skills/"))
        .filter(|path| path.ends_with(".md"))
    {
        let guide = skills.join(path);
        for link in fs::read_to_string(&guide)?.split("](").skip(1) {
            let target = link.split([')', '#']).next().unwrap_or_default();
            if target.starts_with("../") {
                let resolved = guide.parent().unwrap().join(target).canonicalize()?;
                assert!(resolved.starts_with(&skills), "{path} links to {target}");
            }
        }
    }
    Ok(())
}

#[test]
fn portable_doc_links_contract() -> Result<()> {
    let root = package();
    let temp = tempfile::tempdir()?;
    let allowlist = fs::read_to_string(root.join("install/skill-files.txt"))?;
    for path in allowlist
        .lines()
        .filter(|p| !p.is_empty() && !p.starts_with('#'))
    {
        let dest = temp.path().join(path);
        fs::create_dir_all(dest.parent().unwrap())?;
        fs::copy(root.join(path), dest)?;
    }
    let staged = temp.path().canonicalize()?;
    let mut checked = 0;
    for path in allowlist.lines().filter(|p| p.ends_with(".md")) {
        let doc = staged.join(path);
        for link in fs::read_to_string(&doc)?.split("](").skip(1) {
            let target = link.split([')', '#']).next().unwrap_or_default();
            if target.is_empty() || target.contains(':') {
                continue;
            }
            let resolved = doc
                .parent()
                .unwrap()
                .join(target)
                .canonicalize()
                .map_err(|error| {
                    anyhow::anyhow!("{path} links to missing packaged target {target}: {error}")
                })?;
            assert!(
                resolved.starts_with(&staged),
                "{path} links outside the release: {target}"
            );
            checked += 1;
        }
    }
    assert!(checked > 0);
    Ok(())
}

#[test]
fn translation_entrypoints_require_all_four_packaged_guides() -> Result<()> {
    let root = package();
    let temp = tempfile::tempdir()?;
    install_skills(&root, temp.path(), "codex", false)?;
    let skills = temp.path().join(".agents/skills");
    let voice = skills.join("numera-comic-builder/references/voice/index.md");
    let workflow = fs::read_to_string(voice)?;
    assert!(workflow.contains("Before every translation or translation review"));
    for guide in [
        "persian",
        "persian-writing",
        "avoid-ai-writing",
        "ux-writing",
    ] {
        assert!(workflow.contains(&format!("../../../{guide}/SKILL.md")));
        assert!(skills.join(guide).join("SKILL.md").is_file());
        assert!(skills.join(guide).join("UPSTREAM.md").is_file());
        assert!(skills.join(guide).join("LICENSE").is_file());
    }
    assert!(workflow.contains("English remains the default publication language"));
    assert!(workflow.contains("apply only rules appropriate"));
    for authoring in [
        "numera-comic-builder",
        "numera-comic-storyboard",
        "numera-comic-lettering",
    ] {
        let instructions = fs::read_to_string(skills.join(authoring).join("SKILL.md"))?;
        assert!(instructions.contains("writing and translation workflow"));
        assert!(instructions.contains("all four"));
    }
    Ok(())
}
