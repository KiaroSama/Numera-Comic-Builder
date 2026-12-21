use crate::types::Ledger;
use anyhow::{Context, Result, ensure};
use serde::{Serialize, de::DeserializeOwned};
use sha2::{Digest, Sha256};
use std::fs::{self, File, OpenOptions};
use std::io::{Read, Write};
use std::path::{Component, Path, PathBuf};
use std::time::{SystemTime, UNIX_EPOCH};
use tempfile::NamedTempFile;

pub(crate) const MAX_LEDGER_BYTES: usize = 128 << 20;

pub(crate) fn sha(bytes: &[u8]) -> String {
    hex::encode(Sha256::digest(bytes))
}

pub(crate) fn timestamp() -> Result<u64> {
    Ok(SystemTime::now().duration_since(UNIX_EPOCH)?.as_secs())
}

pub(crate) fn bounded(path: &Path, limit: usize) -> Result<Vec<u8>> {
    let f = File::open(path).with_context(|| format!("Could not open {}", path.display()))?;
    ensure!(
        f.metadata()?.len() <= limit as u64,
        "File exceeds the size limit"
    );
    let mut bytes = Vec::new();
    f.take(limit as u64 + 1).read_to_end(&mut bytes)?;
    ensure!(bytes.len() <= limit, "File grew beyond the size limit");
    Ok(bytes)
}

pub(crate) fn document<T: DeserializeOwned>(path: &Path) -> Result<T> {
    serde_json::from_slice(&bounded(path, 8 << 20)?).context("Invalid JSON document")
}

pub(crate) fn content(root: &Path, name: &str) -> Result<PathBuf> {
    let p = Path::new(name);
    ensure!(
        !name.is_empty()
            && !name.contains(['\\', ':'])
            && p.components().all(|c| matches!(c, Component::Normal(_))),
        "Expected a portable relative file path"
    );
    let target = root.join(p).canonicalize()?;
    ensure!(
        target.starts_with(root) && target.is_file(),
        "Source is outside the project"
    );
    Ok(target)
}

pub(crate) fn subdir(root: &Path, name: &str) -> Result<PathBuf> {
    let dst = root.join(name);
    match fs::create_dir(&dst) {
        Ok(()) => (),
        Err(e) if e.kind() == std::io::ErrorKind::AlreadyExists => (),
        Err(e) => return Err(e.into()),
    }
    ensure!(
        fs::symlink_metadata(&dst)?.is_dir() && dst.canonicalize()?.starts_with(root),
        "Expected project directory"
    );
    Ok(dst)
}

pub(crate) fn write_atomic(path: &Path, data: &[u8]) -> Result<()> {
    let mut temp = NamedTempFile::new_in(path.parent().context("Missing destination parent")?)?;
    temp.write_all(data)?;
    temp.as_file().sync_all()?;
    temp.persist(path)?;
    Ok(())
}

pub(crate) fn json_bytes<T: Serialize>(value: &T) -> Result<Vec<u8>> {
    let mut data = serde_json::to_vec_pretty(value)?;
    data.push(b'\n');
    Ok(data)
}

fn save_ledger(path: &Path, ledger: &Ledger, limit: usize) -> Result<()> {
    let data = json_bytes(ledger)?;
    ensure!(
        data.len() <= limit,
        "Host ledger would exceed its {limit}-byte limit; preserve the existing ledger and its evidence before planning additional work"
    );
    write_atomic(path, &data)
}

pub(crate) fn project_dir(project: &Path) -> Result<(PathBuf, PathBuf)> {
    let root = project
        .canonicalize()
        .context("Cannot find the project directory")?;
    ensure!(root.is_dir(), "The project must be a directory");
    let dir = subdir(&subdir(&root, "jobs")?, "host")?;
    Ok((root, dir))
}

pub(crate) fn with_ledger<T>(
    project: &Path,
    modify: bool,
    op: impl FnOnce(&mut Ledger, &Path, &Path) -> Result<T>,
) -> Result<T> {
    update_ledger(project, |ledger, root, dir| {
        Ok((op(ledger, root, dir)?, modify))
    })
}

/// The callback flags a change. A replay keeps the exact ledger bytes bound to editorial approval.
pub(crate) fn update_ledger<T>(
    project: &Path,
    op: impl FnOnce(&mut Ledger, &Path, &Path) -> Result<(T, bool)>,
) -> Result<T> {
    let (root, dir) = project_dir(project)?;
    let lock_path = dir.join("ledger.lock");
    ensure!(!lock_path.is_symlink(), "Invalid lock path");
    let lock = OpenOptions::new()
        .create(true)
        .truncate(false)
        .read(true)
        .write(true)
        .open(lock_path)?;
    lock.lock()?;
    let path = dir.join("ledger.json");
    ensure!(!path.is_symlink(), "Invalid ledger path");
    let mut ledger = if path.exists() {
        serde_json::from_slice(&bounded(&path, MAX_LEDGER_BYTES)?)?
    } else {
        Ledger::default()
    };
    let (value, modify) = op(&mut ledger, &root, &dir)?;
    if modify {
        save_ledger(&path, &ledger, MAX_LEDGER_BYTES)?;
    }
    Ok(value)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn ledger_ceiling_contract() -> Result<()> {
        let temp = tempfile::tempdir()?;
        let path = temp.path().join("ledger.json");
        let ledger = Ledger::default();
        let bytes = json_bytes(&ledger)?;
        save_ledger(&path, &ledger, bytes.len())?;
        let _: Ledger = serde_json::from_slice(&bounded(&path, bytes.len())?)?;
        assert!(save_ledger(&path, &ledger, bytes.len() - 1).is_err());
        assert_eq!(bounded(&path, bytes.len())?, bytes);
        Ok(())
    }
}
