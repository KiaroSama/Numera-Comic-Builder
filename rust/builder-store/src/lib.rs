//! Content-addressed project files and crash-safe revision publication.
mod diagnostics;

use anyhow::{Context, Result, ensure};
use serde::{Serialize, de::DeserializeOwned};
use sha2::{Digest, Sha256};
use std::{
    fs::{self, OpenOptions},
    io::{self, Write},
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
    matching_asset_bytes(project, key)?.with_context(|| format!("Damaged asset {key}"))
}

/// A missing asset, invalid digest or checksum mismatch yields no verified bytes.
pub fn read_asset_if_valid(project: &Path, key: &str) -> io::Result<Option<Vec<u8>>> {
    if !valid_digest(key) {
        return Ok(None);
    }
    match matching_asset_bytes(project, key) {
        Err(error) if error.kind() == io::ErrorKind::NotFound => Ok(None),
        result => result,
    }
}

/// Atomically restores damaged bytes when the replacement matches the recorded digest.
pub fn restore_asset(project: &Path, key: &str, bytes: &[u8]) -> Result<()> {
    ensure!(
        digest(bytes) == key,
        "Replacement bytes differ from asset {key}"
    );
    let directory = project.join("assets/sha256");
    let path = directory.join(key);
    match matching_asset_bytes(project, key) {
        Ok(Some(stored)) => ensure!(stored == bytes, "Conflicting content for asset {key}"),
        Ok(None) => {
            stage(&path, bytes)?.persist(&path).map_err(|e| e.error)?;
            #[cfg(unix)]
            fs::File::open(directory)?.sync_all()?;
        }
        Err(error) if error.kind() == io::ErrorKind::NotFound => immutable(&path, bytes)?,
        Err(error) => return Err(error.into()),
    }
    Ok(())
}

fn matching_asset_bytes(project: &Path, key: &str) -> io::Result<Option<Vec<u8>>> {
    let bytes = fs::read(project.join("assets/sha256").join(key))?;
    Ok((digest(&bytes) == key).then_some(bytes))
}

#[derive(serde::Deserialize, Serialize)]
struct Pointer {
    revision: String,
}

pub fn current<T: DeserializeOwned>(dir: &Path) -> Result<(String, T)> {
    let pointer: Pointer = serde_json::from_slice(
        &fs::read(dir.join("current.json")).context("No published revision")?,
    )?;
    let mut key = [0_u8; 32];
    hex::decode_to_slice(&pointer.revision, &mut key).context("Invalid revision digest")?;
    ensure!(
        hex::encode(key) == pointer.revision,
        "Invalid revision digest"
    );
    let revision = dir
        .join("revisions")
        .join(format!("{}.json", hex::encode(key)));
    let resolved = revision.canonicalize()?;
    ensure!(
        resolved.parent() == Some(dir.canonicalize()?.join("revisions").as_path())
            && !revision.is_symlink(),
        "Revision path leaves the revision store"
    );
    let data = fs::read(resolved)?;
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
    #[cfg(unix)]
    #[test]
    fn revisions_do_not_follow_external_links() -> Result<()> {
        let base = tempfile::tempdir()?;
        let root = base.path().join("index");
        let key = publish(&root, &"first", None)?;
        let path = root.join("revisions").join(format!("{key}.json"));
        let external = base.path().join("external.json");
        fs::rename(&path, &external)?;
        std::os::unix::fs::symlink(external, path)?;
        assert!(current::<String>(&root).is_err());
        Ok(())
    }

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
