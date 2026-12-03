//! Content-addressed project files and crash-safe revision publication.
mod diagnostics;

use anyhow::{Context, Result, ensure};
use serde::{Serialize, de::DeserializeOwned};
use sha2::{Digest, Sha256};
use std::{
    fs::{self, OpenOptions},
    io::Write,
    path::Path,
};
use tempfile::NamedTempFile;

pub use diagnostics::sanitize_diagnostic;

pub fn digest(data: &[u8]) -> String {
    hex::encode(Sha256::digest(data))
}

fn valid_digest(key: &str) -> bool {
    key.len() == 64
        && key
            .bytes()
            .all(|b| b.is_ascii_hexdigit() && !b.is_ascii_uppercase())
}

fn stage(path: &Path, data: &[u8]) -> Result<NamedTempFile> {
    let dir = path.parent().context("Missing parent for project file")?;
    fs::create_dir_all(dir)?;
    let mut file = NamedTempFile::new_in(dir)?;
    file.write_all(data)?;
    file.as_file().sync_all()?;
    Ok(file)
}

pub fn immutable(path: &Path, data: &[u8]) -> Result<()> {
    if !path.exists() {
        match stage(path, data)?.persist_noclobber(path) {
            Ok(_) => return Ok(()),
            Err(e) if e.error.kind() == std::io::ErrorKind::AlreadyExists => {}
            Err(e) => return Err(e.error.into()),
        }
    }
    ensure!(
        fs::read(path)? == data,
        "Stored asset failed integrity verification: {}",
        path.display()
    );
    Ok(())
}

pub fn asset(project: &Path, bytes: &[u8]) -> Result<String> {
    let key = digest(bytes);
    immutable(&project.join("assets/sha256").join(&key), bytes)?;
    Ok(key)
}

pub fn read_asset(project: &Path, key: &str) -> Result<Vec<u8>> {
    ensure!(valid_digest(key), "Invalid asset digest");
    let bytes = fs::read(project.join("assets/sha256").join(key))?;
    ensure!(digest(&bytes) == key, "Damaged asset {key}");
    Ok(bytes)
}

#[derive(serde::Deserialize, Serialize)]
struct Pointer {
    revision: String,
}

pub fn current<T: DeserializeOwned>(dir: &Path) -> Result<(String, T)> {
    let pointer: Pointer = serde_json::from_slice(
        &fs::read(dir.join("current.json")).context("No published revision")?,
    )?;
    ensure!(valid_digest(&pointer.revision), "Invalid revision digest");
    let data = fs::read(
        dir.join("revisions")
            .join(format!("{}.json", pointer.revision)),
    )?;
    ensure!(
        digest(&data) == pointer.revision,
        "Revision failed integrity verification"
    );
    Ok((pointer.revision, serde_json::from_slice(&data)?))
}

/// Readers see a complete old or new generation. An expected revision protects edits against stale writers.
pub fn publish<T: Serialize>(dir: &Path, value: &T, expected: Option<&str>) -> Result<String> {
    fs::create_dir_all(dir)?;
    let guard = OpenOptions::new()
        .create(true)
        .truncate(false)
        .read(true)
        .write(true)
        .open(dir.join("writer.lock"))?;
    guard.lock()?;
    let path = dir.join("current.json");
    let previous = match fs::read(&path) {
        Ok(data) => Some(serde_json::from_slice::<Pointer>(&data)?.revision),
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => None,
        Err(e) => return Err(e.into()),
    };
    if let Some(expected) = expected {
        ensure!(
            previous.as_deref().unwrap_or("") == expected,
            "The current revision changed; reload before editing"
        );
    }
    let data = serde_json::to_vec_pretty(value)?;
    let key = digest(&data);
    immutable(&dir.join("revisions").join(format!("{key}.json")), &data)?;
    if previous.as_deref() != Some(&key) {
        let bytes = serde_json::to_vec(&Pointer {
            revision: key.clone(),
        })?;
        stage(&path, &bytes)?.persist(&path).map_err(|e| e.error)?;
        #[cfg(unix)]
        std::fs::File::open(dir)?.sync_all()?;
    }
    Ok(key)
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn revisions_reject_stale_edits_and_corruption() -> Result<()> {
        let tmp = tempfile::tempdir()?;
        let a = publish(tmp.path(), &"first", None)?;
        let b = publish(tmp.path(), &"second", Some(&a))?;
        assert!(publish(tmp.path(), &"stale", Some(&a)).is_err());
        assert_eq!(current::<String>(tmp.path())?.1, "second");
        fs::write(
            tmp.path().join("revisions").join(format!("{b}.json")),
            b"null",
        )?;
        assert!(current::<String>(tmp.path()).is_err());
        Ok(())
    }
}
