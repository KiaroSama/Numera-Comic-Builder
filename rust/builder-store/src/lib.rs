//! Content-addressed project files and crash-safe revision publication.
mod diagnostics;

use anyhow::{Context, Result, ensure};
use serde::{Serialize, de::DeserializeOwned};
use sha2::{Digest, Sha256};
use std::{
    fs::{self, OpenOptions},
    io::{self, Read, Write},
    path::Path,
};
use tempfile::NamedTempFile;

pub use diagnostics::sanitize_diagnostic;

pub fn digest(data: &[u8]) -> String {
    hex::encode(Sha256::digest(data))
}

/// Hash a bounded stream without buffering its contents.
pub fn digest_reader(mut reader: impl Read, limit: u64) -> Result<String> {
    let mut hash = Sha256::new();
    let mut buffer = [0; 64 * 1024];
    let mut remaining = limit;
    loop {
        let amount = remaining.saturating_add(1).min(buffer.len() as u64) as usize;
        let count = match reader.read(&mut buffer[..amount]) {
            Err(error) if error.kind() == io::ErrorKind::Interrupted => continue,
            result => result?,
        };
        if count == 0 {
            return Ok(hex::encode(hash.finalize()));
        }
        ensure!(
            count as u64 <= remaining,
            "Input exceeds the {limit}-byte limit"
        );
        remaining -= count as u64;
        hash.update(&buffer[..count]);
    }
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
    publish_with_sync(dir, value, expected, |directory| {
        #[cfg(unix)]
        fs::File::open(directory)?.sync_all()?;
        #[cfg(not(unix))]
        let _ = directory;
        Ok(())
    })
}

fn publish_with_sync<T: Serialize>(
    dir: &Path,
    value: &T,
    expected: Option<&str>,
    sync_directory: impl Fn(&Path) -> io::Result<()>,
) -> Result<String> {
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
    let revisions = dir.join("revisions");
    let new_directory = !revisions.exists();
    immutable(&revisions.join(format!("{key}.json")), &data)?;
    // An identical retry may follow a failed sync, even if its pointer is visible.
    sync_directory(&revisions)?;
    if new_directory {
        sync_directory(dir)?;
    }
    if previous.as_deref() != Some(&key) {
        let bytes = serde_json::to_vec(&Pointer {
            revision: key.clone(),
        })?;
        stage(&path, &bytes)?.persist(&path).map_err(|e| e.error)?;
    }
    sync_directory(dir)?;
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

    #[test]
    fn writer_contention_contract() -> Result<()> {
        let tmp = tempfile::tempdir()?;
        let parent = publish(tmp.path(), &"original", None)?;
        let barrier = std::sync::Barrier::new(2);
        let results = std::thread::scope(|scope| {
            let writer = |payload| {
                barrier.wait();
                publish(tmp.path(), &payload, Some(&parent))
            };
            let first = scope.spawn(move || writer("first"));
            let second = scope.spawn(move || writer("second"));
            [
                first.join().expect("writer panicked"),
                second.join().expect("writer panicked"),
            ]
        });
        let (winner, rejected) = match results {
            [Ok(key), Err(error)] | [Err(error), Ok(key)] => (key, error),
            outcome => panic!("Expected a single writer: {outcome:?}"),
        };
        assert!(rejected.to_string().contains("current revision changed"));
        let (current_key, value) = current::<String>(tmp.path())?;
        assert_eq!(current_key, winner);
        assert!(matches!(value.as_str(), "first" | "second"));
        assert_eq!(
            fs::read(tmp.path().join("revisions").join(format!("{parent}.json")))?,
            b"\"original\""
        );
        Ok(())
    }

    #[test]
    fn revision_durability_contract() -> Result<()> {
        use std::cell::RefCell;
        let tmp = tempfile::tempdir()?;
        let root = tmp.path();
        let old = publish(root, &"first", None)?;
        let revisions = root.join("revisions");
        let error = publish_with_sync(root, &"second", Some(&old), |dir| {
            assert_eq!(dir, revisions);
            Err(io::Error::other("injected sync failure"))
        })
        .expect_err("directory sync failure must stop publication");
        assert!(error.to_string().contains("injected sync failure"));
        assert_eq!(current::<String>(root)?.0, old);
        let trace = RefCell::new(Vec::new());
        let key = publish_with_sync(root, &"second", Some(&old), |dir| {
            let current = current::<String>(root).map_err(io::Error::other)?;
            trace.borrow_mut().push((dir.to_path_buf(), current.1));
            Ok(())
        })?;
        assert_eq!(
            trace.into_inner(),
            [
                (revisions, "first".into()),
                (root.to_path_buf(), "second".into())
            ]
        );
        assert_eq!(current::<String>(root)?.0, key);
        Ok(())
    }

    #[test]
    fn retry_after_pointer_sync_failure_confirms_durability() -> Result<()> {
        let temp = tempfile::tempdir()?;
        let root = temp.path();
        let old = publish(root, &"first", None)?;
        let failure = publish_with_sync(root, &"second", Some(&old), |dir| {
            if dir == root {
                Err(io::Error::other("injected pointer sync failure"))
            } else {
                Ok(())
            }
        });
        assert!(failure.is_err());
        let (key, current_value) = current::<String>(root)?;
        assert_eq!(current_value, "second");
        let pointer = fs::read(root.join("current.json"))?;

        // The visible pointer does not prove the preceding directory sync succeeded.
        let retry = publish_with_sync(root, &"second", Some(&key), |dir| {
            if dir == root {
                Err(io::Error::other("pointer sync still unavailable"))
            } else {
                Ok(())
            }
        });
        assert!(retry.is_err());
        assert_eq!(publish(root, &"second", Some(&key))?, key);
        assert_eq!(fs::read(root.join("current.json"))?, pointer);
        Ok(())
    }

    #[test]
    fn stream_story_assets_contract() -> Result<()> {
        for bytes in [vec![], b"short".to_vec(), vec![42; 120_000]] {
            assert_eq!(
                digest_reader(bytes.as_slice(), bytes.len() as u64)?,
                digest(&bytes)
            );
            assert!(
                digest_reader(bytes.as_slice(), bytes.len().saturating_sub(1) as u64).is_err()
                    || bytes.is_empty()
            );
        }
        struct Failing;
        impl Read for Failing {
            fn read(&mut self, _: &mut [u8]) -> io::Result<usize> {
                Err(io::Error::other("injected read failure"))
            }
        }
        assert!(digest_reader(b"partial".as_slice().chain(Failing), 20).is_err());
        Ok(())
    }
}
