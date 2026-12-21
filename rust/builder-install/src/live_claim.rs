//! Claim live bytes on their own filesystem before publishing a replacement.
use super::{Journal, current, move_without_replacing, target};
use anyhow::{Context, Result, ensure};
use sha2::{Digest, Sha256};
use std::fs;
use std::path::{Path, PathBuf};

impl Journal {
    fn live_claim(&self, root: &Path, i: usize, prefix: &str) -> Result<PathBuf> {
        let path = target(root, &self.changes[i].path)?;
        // The stage name also identifies legacy journals without a copy generation.
        let generation = hex::encode(Sha256::digest(self.stage.as_bytes()));
        let name = format!(".numera-live-{generation}-{prefix}-{i}");
        let relative = match self.changes[i].path.rsplit_once('/') {
            Some((parent, _)) => format!("{parent}/{name}"),
            None => name,
        };
        let claim = target(root, &relative)?;
        ensure!(
            claim.parent() == path.parent(),
            "Installer claim must remain on the destination filesystem"
        );
        Ok(claim)
    }

    pub(super) fn inspect_live_claims(&self, root: &Path, i: usize) -> Result<bool> {
        let change = &self.changes[i];
        let mut held = false;
        for (prefix, expected) in [("new", &change.old), ("old", &change.new)] {
            let claim = self.live_claim(root, i, prefix)?;
            if let Some(actual) = current(&claim)? {
                ensure!(
                    Some(&actual) == expected.as_ref(),
                    "A file changed during installation: {}. Its bytes are preserved at {}",
                    change.path,
                    claim.display()
                );
                held = true;
            }
        }
        Ok(held)
    }

    pub(super) fn claim_live(&self, root: &Path, i: usize, prefix: &str, dst: &Path) -> Result<()> {
        let change = &self.changes[i];
        let expected = if prefix == "new" {
            &change.old
        } else {
            &change.new
        };
        let held = self.inspect_live_claims(root, i)?;
        if let Some(expected) = expected {
            let claim = self.live_claim(root, i, prefix)?;
            // A rollback may resume after either the forward or reverse claim removed the live name.
            if prefix == "old" && held && current(dst)?.is_none() {
                return Ok(());
            }
            move_without_replacing(dst, &claim).with_context(|| {
                format!(
                    "Could not claim live file {} at {}",
                    dst.display(),
                    claim.display()
                )
            })?;
            ensure!(
                current(&claim)?.as_ref() == Some(expected),
                "Live file {} was edited. Its bytes are preserved at {}",
                dst.display(),
                claim.display()
            );
        } else {
            ensure!(
                current(dst)?.is_none(),
                "A file appeared during installation: {}",
                dst.display()
            );
        }
        Ok(())
    }

    pub(super) fn retire_live_claims(&self, root: &Path, i: usize) -> Result<()> {
        self.inspect_live_claims(root, i)?;
        for prefix in ["old", "new"] {
            let claim = self.live_claim(root, i, prefix)?;
            if current(&claim)?.is_some() {
                self.inspect_live_claims(root, i)?;
                fs::remove_file(&claim)?;
            }
        }
        Ok(())
    }
}
