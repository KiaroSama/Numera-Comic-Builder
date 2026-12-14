//! Interrupted copies are moved out of their public name before their bytes can be retired.
use super::{Change, target, work};
use anyhow::{Context, Result, ensure};
use std::fs;
use std::path::{Path, PathBuf};

pub(super) struct WorkingCopy {
    original: PathBuf,
    quarantine: PathBuf,
}

impl WorkingCopy {
    pub fn at(root: &Path, path: &str, id: &str, index: usize) -> Result<Self> {
        let original = work::copy_at(root, path, id, index)?;
        let name = format!(".numera-claim-{id}-{index}");
        let relative = match path.rsplit_once('/') {
            Some((parent, _)) => format!("{parent}/{name}"),
            None => name,
        };
        let quarantine = target(root, &relative)?;
        Ok(Self {
            original,
            quarantine,
        })
    }

    pub fn unallocated(&self) -> Result<bool> {
        Ok(!self.original.try_exists()? && !self.quarantine.try_exists()?)
    }

    fn held(&self) -> Result<Option<(String, PathBuf)>> {
        if !self.quarantine.try_exists()? {
            return Ok(None);
        }
        ensure!(
            fs::symlink_metadata(&self.quarantine)?.is_dir(),
            "Unrecognized installer quarantine at {}",
            self.quarantine.display()
        );
        let mut entries = fs::read_dir(&self.quarantine)?;
        let Some(entry) = entries.next().transpose()? else {
            return Ok(None);
        };
        let name = entry.file_name().into_string().unwrap_or_default();
        ensure!(
            entries.next().transpose()?.is_none()
                && name.len() == 64
                && name.bytes().all(|c| c.is_ascii_hexdigit())
                && entry.file_type()?.is_file(),
            "Unrecognized files in {} for working copy {}",
            self.quarantine.display(),
            self.original.display()
        );
        Ok(Some((name, entry.path())))
    }

    fn check_claim(&self, claimed: &Path, expected: &str) -> Result<()> {
        ensure!(
            work::verified_digest(claimed).with_context(|| format!(
                "Check working copy {} preserved at {}",
                self.original.display(),
                claimed.display()
            ))? == expected,
            "Working copy {} was edited. Its bytes are preserved at {}",
            self.original.display(),
            claimed.display()
        );
        ensure!(
            !self.original.try_exists()?,
            "Working copy {} reappeared. The earlier file is preserved at {}",
            self.original.display(),
            claimed.display()
        );
        Ok(())
    }

    pub fn observe(&self, stage: &Path, index: usize, change: &Change) -> Result<Option<String>> {
        let held = self.held()?;
        let source = if let Some((hash, path)) = &held {
            self.check_claim(path, hash)?;
            path
        } else if work::regular(&self.original)? {
            &self.original
        } else {
            return Ok(None);
        };
        let mut part = work::open_regular(source)?;
        for (prefix, expected) in [("old", &change.old), ("new", &change.new)] {
            if let Some(expected) = expected {
                let snapshot = target(stage, &format!("{prefix}-{index}"))?;
                if work::regular(&snapshot)?
                    && work::verified_digest(&snapshot)? == *expected
                    && let Some(hash) = work::prefix_digest(&mut part, &snapshot)?
                {
                    if let Some((previous, path)) = &held {
                        ensure!(
                            &hash == previous,
                            "Working copy {} was edited. Its bytes are preserved at {}",
                            self.original.display(),
                            path.display()
                        );
                    }
                    return Ok(Some(hash));
                }
            }
        }
        anyhow::bail!(
            "An installer working copy was modified. Original name {}. Preserved at {}",
            self.original.display(),
            source.display()
        );
    }

    pub fn claim(&self, expected: Option<&str>) -> Result<()> {
        let held = self.held()?;
        let Some(expected) = expected else {
            ensure!(
                held.is_none() && !self.original.try_exists()?,
                "Working copy changed after preflight: {}",
                self.original.display()
            );
            return Ok(());
        };
        let claimed = target(&self.quarantine, expected)?;
        if let Some((_, path)) = held {
            ensure!(
                path == claimed,
                "Working copy {} changed after preflight. Preserved at {}",
                self.original.display(),
                path.display()
            );
        } else {
            if !self.quarantine.try_exists()? {
                work::create_stage(&self.quarantine)?;
            }
            move_without_replacing(&self.original, &claimed).with_context(|| {
                format!(
                    "Claim working copy {} at {}",
                    self.original.display(),
                    claimed.display()
                )
            })?;
        }
        self.check_claim(&claimed, expected)
    }

    pub fn retire(&self, expected: Option<&str>) -> Result<()> {
        if let Some(expected) = expected {
            let claimed = target(&self.quarantine, expected)?;
            self.check_claim(&claimed, expected)?;
            fs::remove_file(claimed)?;
        }
        ensure!(
            !self.original.try_exists()?,
            "Working copy changed during recovery: {}",
            self.original.display()
        );
        if self.quarantine.try_exists()? {
            // remove_dir refuses to remove any independent files in this private directory.
            fs::remove_dir(&self.quarantine)?;
        }
        Ok(())
    }
}

pub(crate) fn move_without_replacing(from: &Path, to: &Path) -> Result<()> {
    #[cfg(any(target_os = "linux", target_vendor = "apple"))]
    {
        use rustix::fs::{CWD, RenameFlags, renameat_with};
        renameat_with(CWD, from, CWD, to, RenameFlags::NOREPLACE)?;
    }
    #[cfg(windows)]
    {
        fn absolute_name(path: &Path) -> Result<PathBuf> {
            let parent =
                fs::canonicalize(path.parent().context("Missing working-copy directory")?)?;
            Ok(parent.join(path.file_name().context("Missing working-copy name")?))
        }
        // Canonical parents preserve long Windows paths. The exclusive operation leaves attributes intact.
        renamore::rename_exclusive(absolute_name(from)?, absolute_name(to)?)?;
    }
    #[cfg(not(any(target_os = "linux", target_vendor = "apple", windows)))]
    anyhow::bail!(
        "This filesystem cannot atomically claim {} without replacing {}. The working copy is preserved.",
        from.display(),
        to.display()
    );
    #[cfg(any(target_os = "linux", target_vendor = "apple", windows))]
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn claiming_an_occupied_path_preserves_both_files() -> Result<()> {
        let temp = tempfile::tempdir()?;
        let source = temp.path().join("source");
        let target = temp.path().join("destination");
        fs::write(&source, b"Pending copy")?;
        fs::write(&target, b"Writer's file")?;
        assert!(move_without_replacing(&source, &target).is_err());
        assert_eq!(fs::read(&source)?, b"Pending copy");
        assert_eq!(fs::read(&target)?, b"Writer's file");
        fs::remove_file(&target)?;
        move_without_replacing(&source, &target)?;
        assert!(!source.exists());
        assert_eq!(fs::read(&target)?, b"Pending copy");
        Ok(())
    }
}
