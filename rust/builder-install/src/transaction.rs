use super::{RECEIPT, allowed, digest, target};
use anyhow::{Context, Result, ensure};
use serde::{Deserialize, Serialize};
use std::collections::BTreeMap;
use std::fs::{self, File, OpenOptions};
use std::io::{Write, copy};
use std::path::{Path, PathBuf};
use tempfile::{Builder, NamedTempFile};

pub(crate) const JOURNAL: &str = ".numera-transaction.json";
pub(crate) const LOCK: &str = ".numera-installer.lock";
#[derive(Serialize, Deserialize)]
pub(crate) struct Change {
    pub path: String,
    pub old: Option<String>,
    pub new: Option<String>,
}
#[derive(Serialize, Deserialize)]
struct Journal {
    stage: String,
    changes: Vec<Change>,
}

pub(crate) fn lock(root: &Path) -> Result<File> {
    let p = target(root, LOCK)?;
    let f = OpenOptions::new()
        .create(true)
        .truncate(false)
        .read(true)
        .write(true)
        .open(p)?;
    f.lock()?;
    Ok(f)
}
fn current(p: &Path) -> Result<Option<String>> {
    if p.try_exists()? {
        Ok(Some(digest(p)?))
    } else {
        Ok(None)
    }
}
fn replacement(dst: &Path, src: Option<(&Path, &str)>) -> Result<()> {
    if let Some((src, expected)) = src {
        let parent = dst.parent().context("Missing parent directory")?;
        fs::create_dir_all(parent)?;
        let mut temp = NamedTempFile::new_in(parent)?;
        let mut f = File::open(src)?;
        copy(&mut f, &mut temp)?;
        temp.as_file()
            .set_permissions(f.metadata()?.permissions())?;
        temp.as_file().sync_all()?;
        ensure!(
            digest(temp.path())? == expected,
            "Staged bytes changed during installation"
        );
        temp.persist(dst)?;
    } else if dst.try_exists()? {
        fs::remove_file(dst)?;
    }
    Ok(())
}

fn rollback(root: &Path, j: &Journal) -> Result<()> {
    ensure!(
        j.stage.starts_with(".numera-stage-")
            && j.stage.len() > 14
            && j.stage
                .bytes()
                .all(|c| c.is_ascii_alphanumeric() || b".-_".contains(&c)),
        "Invalid staging directory"
    );
    let stage = target(root, &j.stage)?;
    ensure!(stage.is_dir(), "Missing rollback data");
    for (idx, e) in j.changes.iter().enumerate().rev() {
        ensure!(
            allowed(&e.path) || e.path == RECEIPT,
            "Invalid recovery target"
        );
        let dst = target(root, &e.path)?;
        let live = current(&dst)?;
        if live == e.old {
            continue;
        }
        ensure!(
            live == e.new,
            "A file changed outside the installer: {}",
            e.path
        );
        let backup = target(&stage, &format!("old-{idx}"))?;
        replacement(&dst, e.old.as_deref().map(|s| (backup.as_path(), s)))?;
    }
    fs::remove_file(target(root, JOURNAL)?)?;
    // A recovery journal can share its directory with manually saved user files.
    // Delete only snapshots whose bytes still match the recorded package hashes.
    for (i, change) in j.changes.iter().enumerate() {
        for (prefix, hash) in [("old", &change.old), ("new", &change.new)] {
            let snapshot = target(&stage, &format!("{prefix}-{i}"))?;
            if hash.is_some() && current(&snapshot)? == *hash {
                fs::remove_file(snapshot)?;
            }
        }
    }
    if fs::read_dir(&stage)?.next().is_none() {
        fs::remove_dir(stage)?;
    }
    Ok(())
}
pub(crate) fn recover(root: &Path) -> Result<()> {
    let p = target(root, JOURNAL)?;
    if p.try_exists()? {
        let journal: Journal = serde_json::from_slice(&fs::read(&p)?)?;
        rollback(root, &journal)?;
    }
    Ok(())
}
pub(crate) fn commit(
    root: &Path,
    new: &BTreeMap<String, PathBuf>,
    edits: Vec<Change>,
) -> Result<()> {
    let temp = Builder::new().prefix(".numera-stage-").tempdir_in(root)?;
    for (index, change) in edits.iter().enumerate() {
        if let Some(old) = &change.old {
            let src = target(root, &change.path)?;
            replacement(&temp.path().join(format!("old-{index}")), Some((&src, old)))?;
        }
        if let Some(expected) = &change.new {
            let src = new
                .get(&change.path)
                .context("Missing source for staged package file")?;
            replacement(
                &temp.path().join(format!("new-{index}")),
                Some((src, expected)),
            )?;
        }
    }
    let stage_name = temp
        .path()
        .file_name()
        .and_then(|v| v.to_str())
        .context("Invalid staging name")?
        .to_owned();
    let journal = Journal {
        stage: stage_name,
        changes: edits,
    };
    let mut file = NamedTempFile::new_in(root)?;
    serde_json::to_writer(&mut file, &journal)?;
    file.flush()?;
    file.as_file().sync_all()?;
    let p = target(root, JOURNAL)?;
    // Preserve both snapshots across process death as soon as the journal becomes visible.
    let stage = temp.keep();
    if let Err(e) = file.persist_noclobber(&p) {
        fs::remove_dir_all(&stage)?;
        return Err(e.into());
    }
    let apply = (|| -> Result<()> {
        for (i, e) in journal.changes.iter().enumerate() {
            let dst = target(root, &e.path)?;
            ensure!(
                current(&dst)? == e.old,
                "A target changed after the installation plan: {}",
                e.path
            );
            let staged = stage.join(format!("new-{i}"));
            replacement(&dst, e.new.as_deref().map(|h| (staged.as_path(), h)))?;
        }
        Ok(())
    })();
    if let Err(e) = apply {
        rollback(root, &journal).context("Recovery needed; backups retained")?;
        return Err(e);
    }
    fs::remove_file(p)?;
    fs::remove_dir_all(stage)?;
    Ok(())
}
