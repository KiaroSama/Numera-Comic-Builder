use super::{RECEIPT, allowed, digest, target, work};
use anyhow::{Context, Result, ensure};
use serde::{Deserialize, Serialize};
use std::collections::{BTreeMap, BTreeSet};
use std::fs::{self, File};
use std::io::Write;
use std::path::{Path, PathBuf};

#[path = "working_copy.rs"]
mod copies;
use copies::WorkingCopy;
pub(crate) use copies::move_without_replacing;

#[derive(Default)]
struct Preflight {
    restore_bytes: bool,
    copies: BTreeMap<usize, String>,
}

pub(crate) const JOURNAL: &str = ".numera-transaction.json";
pub(crate) const LOCK: &str = ".numera-installer.lock";
const WRITING: &str = "writing";

#[derive(Serialize, Deserialize, Eq, PartialEq)]
pub(crate) struct Change {
    pub path: String,
    pub old: Option<String>,
    pub new: Option<String>,
}

#[derive(Serialize, Deserialize, Eq, PartialEq)]
pub(crate) struct Journal {
    pub(super) stage: String,
    changes: Vec<Change>,
    // Older transactions have only the root stage and no allocated target-local copies.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    copy_id: Option<String>,
}

pub(crate) fn lock(root: &Path) -> Result<File> {
    let p = target(root, LOCK)?;
    ensure!(!p.try_exists()? || p.is_file(), "Invalid installation lock");
    let f = work::private_options()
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

impl Journal {
    fn validate(&self) -> Result<()> {
        ensure!(
            self.stage.starts_with(".numera-stage-")
                && self.stage.len() > 14
                && self
                    .stage
                    .bytes()
                    .all(|c| c.is_ascii_alphanumeric() || b".-_".contains(&c)),
            "Invalid staging directory"
        );
        ensure!(
            self.copy_id.as_deref().is_none_or(work::valid_id),
            "Invalid installer workspace identifier"
        );
        ensure!(!self.changes.is_empty(), "Empty installation journal");
        let mut paths = BTreeSet::new();
        for change in &self.changes {
            ensure!(
                (allowed(&change.path) || change.path == RECEIPT) && paths.insert(&change.path),
                "Invalid recovery target"
            );
        }
        Ok(())
    }

    pub(super) fn id(&self) -> Result<&str> {
        self.copy_id
            .as_deref()
            .context("Missing installer workspace identifier")
    }

    fn reserve_copies(&mut self, root: &Path, id: String) -> Result<()> {
        for (i, change) in self.changes.iter().enumerate() {
            ensure!(
                WorkingCopy::at(root, &change.path, &id, i)?.unallocated()?,
                "Installer working path already exists"
            );
        }
        self.copy_id = Some(id);
        Ok(())
    }

    fn preflight(&self, root: &Path, private_stage: bool) -> Result<Preflight> {
        let mut result = Preflight::default();
        self.validate()?;
        let stage = target(root, &self.stage)?;
        ensure!(stage.is_dir(), "Missing rollback data");
        // Validate every completed private snapshot before changing the first live target.
        self.staged_files(root, private_stage)?;
        for (i, e) in self.changes.iter().enumerate() {
            let live = current(&target(root, &e.path)?)?;
            if live != e.old {
                ensure!(
                    live == e.new,
                    "A file changed outside the installer: {}",
                    e.path
                );
                if let Some(expected) = &e.old {
                    result.restore_bytes = true;
                    let backup = target(&stage, &format!("old-{i}"))?;
                    ensure!(
                        backup.is_file() && digest(&backup)? == *expected,
                        "Missing or damaged rollback data for {}",
                        e.path
                    );
                }
            }
            if let Some(id) = &self.copy_id
                && let Some(hash) = WorkingCopy::at(root, &e.path, id, i)?.observe(&stage, i, e)?
            {
                result.copies.insert(i, hash);
            }
        }
        Ok(result)
    }

    fn finish_rollback(
        &self,
        root: &Path,
        private_stage: bool,
        preflight: &Preflight,
    ) -> Result<()> {
        if let Some(id) = &self.copy_id {
            let copies = self
                .changes
                .iter()
                .enumerate()
                .map(|(i, e)| WorkingCopy::at(root, &e.path, id, i))
                .collect::<Result<Vec<_>>>()?;
            // Complete every claim before destroying evidence or changing a live target.
            for (i, copy) in copies.iter().enumerate() {
                copy.claim(preflight.copies.get(&i).map(String::as_str))?;
            }
            for (i, copy) in copies.iter().enumerate() {
                copy.retire(preflight.copies.get(&i).map(String::as_str))?;
            }
        }
        for (i, e) in self.changes.iter().enumerate().rev() {
            let live = current(&target(root, &e.path)?)?;
            ensure!(
                live == e.old || live == e.new,
                "A file changed outside the installer: {}",
                e.path
            );
            if live != e.old {
                self.replace(root, i, "old", e.old.as_deref())?;
            }
        }
        fs::remove_file(target(root, JOURNAL)?)?;
        self.retire_stage(root, private_stage)
    }

    fn replace(&self, root: &Path, i: usize, prefix: &str, hash: Option<&str>) -> Result<()> {
        let path = &self.changes[i].path;
        let dst = target(root, path)?;
        if let Some(expected) = hash {
            let source = target(&target(root, &self.stage)?, &format!("{prefix}-{i}"))?;
            fs::create_dir_all(dst.parent().context("Missing parent directory")?)?;
            let copy = work::copy_at(root, path, self.id()?, i)?;
            work::copy_verified(&source, &copy, expected)?;
            // The final rename stays on the destination's filesystem even for mounted subdirectories.
            fs::rename(copy, dst)?;
        } else if dst.try_exists()? {
            fs::remove_file(dst)?;
        }
        Ok(())
    }

    fn staged_files(&self, root: &Path, private_stage: bool) -> Result<Vec<PathBuf>> {
        let stage = target(root, &self.stage)?;
        if !stage.try_exists()? {
            return Ok(Vec::new());
        }
        let mut owned = Vec::new();
        for (i, change) in self.changes.iter().enumerate() {
            for (prefix, hash) in [("old", &change.old), ("new", &change.new)] {
                if let Some(hash) = hash {
                    let p = target(&stage, &format!("{prefix}-{i}"))?;
                    if p.try_exists()? {
                        if digest(&p)? == *hash {
                            owned.push(p);
                        } else {
                            ensure!(
                                !private_stage,
                                "A staged snapshot was modified: {}",
                                change.path
                            );
                        }
                    }
                }
            }
        }
        if private_stage {
            // This generation reserved the scratch file used before publishing immutable snapshots.
            let writing = target(&stage, WRITING)?;
            if writing.try_exists()? {
                ensure!(writing.is_file(), "Invalid installer staging file");
                owned.push(writing);
            }
        }
        Ok(owned)
    }

    fn retire_stage(&self, root: &Path, private_stage: bool) -> Result<()> {
        let stage = target(root, &self.stage)?;
        if !stage.try_exists()? {
            return Ok(());
        }
        for file in self.staged_files(root, private_stage)? {
            fs::remove_file(file)?;
        }
        if fs::read_dir(&stage)?.next().is_none() {
            fs::remove_dir(stage)?;
        }
        Ok(())
    }
}

fn published(root: &Path) -> Result<Option<Journal>> {
    let path = target(root, JOURNAL)?;
    if !path.try_exists()? {
        return Ok(None);
    }
    ensure!(path.is_file(), "Invalid installation journal");
    Ok(Some(serde_json::from_reader(File::open(path)?)?))
}

pub(crate) fn check(root: &Path) -> Result<bool> {
    if let Some(j) = published(root)? {
        j.preflight(root, false)?;
        Ok(true)
    } else {
        Ok(false)
    }
}

pub(crate) fn pending(root: &Path) -> Result<bool> {
    if target(root, JOURNAL)?.try_exists()? {
        return Ok(true);
    }
    let path = target(root, LOCK)?;
    if path.try_exists()? {
        return Ok(work::Reservation::find(root, &mut File::open(path)?)?.is_some());
    }
    Ok(false)
}

pub(crate) fn recover(root: &Path, lock: &mut File) -> Result<()> {
    recover_with(root, lock, work::Record::save)
}

fn recover_with(
    root: &Path,
    lock: &mut File,
    reserve: impl FnOnce(&Path, &mut File, Journal) -> Result<work::Record>,
) -> Result<()> {
    let active = published(root)?;
    let record = match work::Reservation::find(root, lock)? {
        Some(work::Reservation::Draft(dir, id)) => {
            if let Some(journal) = &active {
                ensure!(
                    journal.copy_id.is_none(),
                    "Published transaction is missing its workspace record"
                );
                journal.preflight(root, false)?;
            }
            work::Reservation::clear_draft(&dir, &id)?;
            None
        }
        Some(work::Reservation::Ready(record)) => Some(record),
        None => None,
    };
    let Some(mut journal) = active else {
        if let Some(record) = record {
            record.journal.validate()?;
            record
                .journal
                .retire_stage(root, record.private_stage(root))?;
            record.clear()?;
        }
        return Ok(());
    };
    journal.validate()?;
    let (record, preflight) = if let Some(record) = record {
        ensure!(
            record.journal.stage == journal.stage
                && record.journal.changes == journal.changes
                && (journal.copy_id.is_none() || record.journal.copy_id == journal.copy_id),
            "Installation journal differs from its workspace record"
        );
        let preflight = record.journal.preflight(root, record.private_stage(root))?;
        (record, preflight)
    } else {
        ensure!(
            journal.copy_id.is_none(),
            "Published transaction is missing its workspace record"
        );
        let preflight = journal.preflight(root, false)?;
        if !preflight.restore_bytes {
            // Previous first-install journals can reclaim a full filesystem using only deletions.
            return journal.finish_rollback(root, false, &preflight);
        }
        journal.reserve_copies(root, work::new_id())?;
        (reserve(root, lock, journal)?, preflight)
    };
    record
        .journal
        .finish_rollback(root, record.private_stage(root), &preflight)?;
    record.clear()
}

pub(crate) fn commit(
    root: &Path,
    lock: &mut File,
    new: &BTreeMap<String, PathBuf>,
    receipt: Option<&[u8]>,
    edits: Vec<Change>,
) -> Result<()> {
    let id = work::new_id();
    let mut journal = Journal {
        stage: work::stage_name(lock, &id)?,
        changes: edits,
        copy_id: None,
    };
    let stage = target(root, &journal.stage)?;
    ensure!(
        !stage.try_exists()?,
        "Installer staging directory already exists"
    );
    journal.reserve_copies(root, id)?;
    let record = work::Record::save(root, lock, journal)?;
    let apply = (|| -> Result<()> {
        let journal = &record.journal;
        let writing = stage.join(WRITING);
        for (i, e) in journal.changes.iter().enumerate() {
            if let Some(expected) = &e.old {
                work::copy_verified(&target(root, &e.path)?, &writing, expected)?;
                fs::rename(&writing, stage.join(format!("old-{i}")))?;
            }
            if let Some(expected) = &e.new {
                if e.path == RECEIPT {
                    let mut output = work::private_file(&writing)?;
                    output.write_all(receipt.context("Missing installation receipt")?)?;
                    output.sync_all()?;
                } else {
                    let src = new
                        .get(&e.path)
                        .context("Missing source for staged package file")?;
                    work::copy_verified(src, &writing, expected)?;
                }
                fs::rename(&writing, stage.join(format!("new-{i}")))?;
            }
        }
        let mut file = work::private_file(&writing)?;
        serde_json::to_writer(&mut file, journal)?;
        file.sync_all()?;
        drop(file);
        tempfile::TempPath::try_from_path(writing)?.persist_noclobber(target(root, JOURNAL)?)?;
        for (i, e) in journal.changes.iter().enumerate() {
            ensure!(
                current(&target(root, &e.path)?)? == e.old,
                "A target changed after the installation plan: {}",
                e.path
            );
            journal.replace(root, i, "new", e.new.as_deref())?;
        }
        fs::remove_file(target(root, JOURNAL)?)?;
        Ok(())
    })();
    if let Err(error) = apply {
        recover(root, lock).context("Recovery needed; backups retained")?;
        return Err(error);
    }
    record
        .journal
        .retire_stage(root, record.private_stage(root))?;
    record.clear()
}

#[cfg(test)]
#[path = "transaction_tests.rs"]
mod tests;
