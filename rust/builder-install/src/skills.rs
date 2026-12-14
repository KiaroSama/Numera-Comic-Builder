//! Install standalone skill folders without taking ownership of a client's project.
use crate::{
    contained_file, digest, file_list, manifests::SKILLS, target,
    transaction::move_without_replacing, verify_plugins, work,
};
use anyhow::{Context, Result, bail, ensure};
use serde_json::{Value, json};
use std::{
    collections::BTreeMap,
    fs,
    path::{Path, PathBuf},
};

fn location(client: &str) -> Result<&'static str> {
    Ok(match client {
        "claude" => ".claude/skills",
        "codex" | "antigravity" | "pi" | "gemini" => ".agents/skills",
        "cursor" => ".cursor/skills",
        "kiro" => ".kiro/skills",
        "cline" => ".cline/skills",
        "hermes" => ".hermes/skills",
        "opencode" => ".opencode/skills",
        "copilot" | "vscode" => ".github/skills",
        "openclaw" => "skills",
        _ => bail!("Unknown skill client: {client}"),
    })
}

type Inventory = BTreeMap<PathBuf, String>;

fn matches_folder(dir: &Path, expected: &Inventory) -> Result<bool> {
    let mut pending = vec![dir.to_owned()];
    let mut count = 0;
    while let Some(folder) = pending.pop() {
        for item in fs::read_dir(folder)? {
            let entry = item?;
            let path = entry.path();
            let name = path.strip_prefix(dir)?;
            let kind = entry.file_type()?;
            if kind.is_dir() && expected.keys().any(|file| file.starts_with(name)) {
                pending.push(path);
            } else if kind.is_file() && expected.get(name) == Some(&digest(&path)?) {
                count += 1;
            } else {
                return Ok(false);
            }
        }
    }
    Ok(count == expected.len())
}

fn publish(directory: &Path, source: &Path, plan: &[(&str, Inventory)]) -> Result<()> {
    let stage = tempfile::Builder::new()
        .prefix(".numera-skills-")
        .tempdir_in(directory)?;
    for (skill, files) in plan {
        let input = source.join("skills").join(skill);
        let dest = stage.path().join(skill);
        for (path, hash) in files {
            let file = dest.join(path);
            fs::create_dir_all(file.parent().context("Missing skill parent")?)?;
            work::copy_verified(&input.join(path), &file, hash)?;
        }
    }
    for (i, (skill, _)) in plan.iter().enumerate() {
        let dest = directory.join(skill);
        if let Err(error) = move_without_replacing(&stage.path().join(skill), &dest) {
            // A published folder belongs to the workspace immediately. Moving it back
            // to the temporary tree could discard an edit made after verification.
            let retained: Vec<_> = plan[..i]
                .iter()
                .map(|(name, _)| directory.join(name).display().to_string())
                .collect();
            return Err(error).with_context(|| format!(
                "Could not install {}. Previously installed folders remain in place: {retained:?}. Resolve the conflict and retry.",
                dest.display()
            ));
        }
    }
    Ok(())
}

/// Copy the five skill trees to one explicit, existing client workspace.
pub fn install_skills(source: &Path, project: &Path, client: &str, dry_run: bool) -> Result<Value> {
    let folder = location(client)?;
    ensure!(
        project.is_dir() && !project.is_symlink(),
        "Choose an existing workspace directory"
    );
    let root = source.canonicalize()?;
    let project = project.canonicalize()?;
    ensure!(
        !project.starts_with(&root),
        "Choose a workspace outside the package"
    );
    let directory = target(&project, folder)?;
    ensure!(
        !root.starts_with(&directory),
        "Skill destination contains the source package"
    );
    if directory.try_exists()? {
        ensure!(directory.is_dir(), "Invalid skill directory");
    }
    verify_plugins(&root)?;
    let paths = file_list(&root)?;
    let mut plan = Vec::new();
    for skill in SKILLS {
        let prefix = format!("skills/{skill}/");
        let mut files = Inventory::new();
        for path in &paths {
            if let Some(relative) = path.strip_prefix(&prefix) {
                files.insert(
                    PathBuf::from(relative),
                    digest(&contained_file(&root, path)?)?,
                );
            }
        }
        let dir = target(&directory, skill)?;
        if dir.try_exists()? {
            ensure!(
                dir.is_dir() && matches_folder(&dir, &files)?,
                "Existing skill differs from the package: {skill}"
            );
        } else {
            plan.push((skill, files));
        }
    }
    if !dry_run && !plan.is_empty() {
        let mut created = Vec::new();
        let result = (|| {
            let mut path = project.clone();
            for part in folder.split('/') {
                path.push(part);
                if !path.try_exists()? {
                    work::create_stage(&path)?;
                    created.push(path.clone());
                }
            }
            publish(&target(&project, folder)?, &root, &plan)
        })();
        if let Err(error) = result {
            for path in created.iter().rev() {
                if let Err(cleanup) = fs::remove_dir(path) {
                    if cleanup.kind() == std::io::ErrorKind::DirectoryNotEmpty {
                        break;
                    }
                    return Err(error)
                        .context(format!("Workspace cleanup needs review: {cleanup}"));
                }
            }
            return Err(error);
        }
    }
    Ok(
        json!({"client":client,"destination":directory,"dry_run":dry_run,"skills":SKILLS,"changes":plan.len()}),
    )
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_late_collision_keeps_every_published_folder_in_place() -> Result<()> {
        let temp = tempfile::tempdir()?;
        let source = temp.path().join("package");
        let destination = temp.path().join("project");
        let mut plan = Vec::new();
        for name in ["first", "second"] {
            let folder = source.join("skills").join(name);
            fs::create_dir_all(&folder)?;
            let path = folder.join("SKILL.md");
            fs::write(&path, name)?;
            plan.push((
                name,
                Inventory::from([(PathBuf::from("SKILL.md"), digest(&path)?)]),
            ));
        }
        // A writer claims the second name after the empty destinations were checked.
        fs::create_dir_all(destination.join("second"))?;
        fs::write(destination.join("second/SKILL.md"), "other writer")?;
        let error = publish(&destination, &source, &plan).unwrap_err();
        assert!(error.to_string().contains("first"));
        assert_eq!(fs::read(destination.join("first/SKILL.md"))?, b"first");
        assert_eq!(
            fs::read(destination.join("second/SKILL.md"))?,
            b"other writer"
        );
        assert_eq!(fs::read_dir(destination)?.count(), 2);
        Ok(())
    }
}
