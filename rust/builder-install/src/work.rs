//! Record the private workspace before creating any files in the destination.
use super::{digest, target, transaction::Journal};
use anyhow::{Context, Result, ensure};
use sha2::{Digest, Sha256};
use std::collections::hash_map::RandomState;
use std::fs::{self, File};
use std::hash::BuildHasher;
use std::io::{Read, Seek, SeekFrom, Write};
use std::path::{Path, PathBuf};

const PREFIX: &str = ".numera-stage-";
const RECORD: &str = "reservation";
const DRAFT: &str = "reservation.part";
const MAGIC: &str = "Numera installer workspace v1 ";

pub(crate) struct Record {
    pub journal: Journal,
    directory: PathBuf,
}

pub(crate) enum Reservation {
    Draft(PathBuf, String),
    Ready(Record),
}

fn hash_reader(mut source: impl Read, hash: &mut Sha256) -> Result<()> {
    let mut buffer = [0; 16 * 1024];
    loop {
        let n = source.read(&mut buffer)?;
        if n == 0 {
            return Ok(());
        }
        hash.update(&buffer[..n]);
    }
}

fn namespace(lock: &mut File) -> Result<Sha256> {
    let mut hash = Sha256::new();
    hash.update(MAGIC.as_bytes());
    lock.seek(SeekFrom::Start(0))?;
    hash_reader(lock, &mut hash)?;
    Ok(hash)
}

fn name_with(mut namespace: Sha256, id: &str) -> String {
    namespace.update(id.as_bytes());
    format!("{PREFIX}{id}-{}", hex::encode(namespace.finalize()))
}

pub(crate) fn stage_name(lock: &mut File, id: &str) -> Result<String> {
    Ok(name_with(namespace(lock)?, id))
}

fn header(id: &str) -> Vec<u8> {
    format!("{MAGIC}{id}\n").into_bytes()
}

fn frame(journal: &Journal) -> Result<Vec<u8>> {
    let mut data = header(journal.id()?);
    serde_json::to_writer(&mut data, journal)?;
    let checksum = Sha256::digest(&data);
    data.extend_from_slice(&checksum);
    Ok(data)
}

fn draft_matches(path: &Path, id: &str) -> Result<bool> {
    let header = header(id);
    let mut observed = Vec::new();
    File::open(path)?
        .take(header.len() as u64)
        .read_to_end(&mut observed)?;
    Ok(header.starts_with(&observed))
}

fn read_frame(path: &Path, id: &str) -> Result<Journal> {
    let mut file = File::open(path)?;
    let len = file
        .metadata()?
        .len()
        .checked_sub(32)
        .context("Damaged installer workspace record")?;
    let mut hash = Sha256::new();
    hash_reader((&mut file).take(len), &mut hash)?;
    let mut recorded = [0; 32];
    file.read_exact(&mut recorded)?;
    ensure!(
        hash.finalize()[..] == recorded,
        "Damaged installer workspace record"
    );
    file.seek(SeekFrom::Start(0))?;
    let expected = header(id);
    let mut actual = vec![0; expected.len()];
    file.read_exact(&mut actual)?;
    ensure!(
        actual == expected,
        "Mismatched installer workspace generation"
    );
    let json_len = len
        .checked_sub(expected.len() as u64)
        .context("Damaged installer workspace record")?;
    let journal: Journal = serde_json::from_reader(file.take(json_len))?;
    ensure!(
        journal.id()? == id,
        "Mismatched installer workspace generation"
    );
    Ok(journal)
}

impl Reservation {
    pub fn find(root: &Path, lock: &mut File) -> Result<Option<Self>> {
        let namespace = namespace(lock)?;
        let mut found = None;
        for entry in fs::read_dir(root)? {
            let entry = entry?;
            let name = entry.file_name();
            let Some(name) = name.to_str() else { continue };
            let Some((id, _)) = name.strip_prefix(PREFIX).and_then(|s| s.split_once('-')) else {
                continue;
            };
            if !valid_id(id)
                || name != name_with(namespace.clone(), id)
                || !entry.file_type()?.is_dir()
            {
                continue;
            }
            let dir = entry.path();
            let ready = target(&dir, RECORD)?;
            let draft = target(&dir, DRAFT)?;
            let current = if ready.try_exists()? {
                let journal = read_frame(&ready, id)?;
                Self::Ready(Record {
                    journal,
                    directory: dir,
                })
            } else if draft.try_exists()? {
                ensure!(
                    draft_matches(&draft, id)?,
                    "Unrecognized installer reservation content"
                );
                Self::Draft(dir, id.to_owned())
            } else if fs::read_dir(&dir)?.next().is_none() {
                Self::Draft(dir, id.to_owned())
            } else {
                // A retired workspace can still contain files saved there by its owner.
                continue;
            };
            ensure!(
                found.is_none(),
                "Multiple installer reservations require inspection"
            );
            found = Some(current);
        }
        Ok(found)
    }

    pub fn clear_draft(directory: &Path, id: &str) -> Result<()> {
        let draft = target(directory, DRAFT)?;
        if draft.try_exists()? {
            ensure!(
                draft_matches(&draft, id)?,
                "Unrecognized installer reservation content"
            );
            fs::remove_file(draft)?;
        }
        remove_empty(directory)
    }
}

fn remove_empty(directory: &Path) -> Result<()> {
    if fs::read_dir(directory)?.next().is_none() {
        fs::remove_dir(directory)?;
    }
    Ok(())
}

impl Record {
    pub fn save(root: &Path, lock: &mut File, journal: Journal) -> Result<Self> {
        let id = journal.id()?;
        let directory = target(root, &stage_name(lock, id)?)?;
        let data = frame(&journal)?;
        // mkdir reserves this exact generation atomically. The existing lock is never rewritten.
        create_stage(&directory)?;
        let draft = directory.join(DRAFT);
        let write = (|| -> Result<()> {
            let mut output = private_file(&draft)?;
            output.write_all(&data)?;
            output.sync_all()?;
            drop(output);
            fs::rename(&draft, directory.join(RECORD))?;
            Ok(())
        })();
        if let Err(error) = write {
            Reservation::clear_draft(&directory, id)?;
            return Err(error);
        }
        Ok(Self { journal, directory })
    }

    pub fn private_stage(&self, root: &Path) -> bool {
        root.join(&self.journal.stage) == self.directory
    }

    pub fn clear(self) -> Result<()> {
        fs::remove_file(target(&self.directory, RECORD)?)?;
        remove_empty(&self.directory)
    }
}

pub(crate) fn new_id() -> String {
    let a = RandomState::new().hash_one(std::process::id());
    let b = RandomState::new().hash_one(std::process::id());
    format!("{a:016x}{b:016x}")
}

pub(crate) fn valid_id(id: &str) -> bool {
    id.len() == 32 && id.bytes().all(|c| c.is_ascii_hexdigit())
}

pub(crate) fn copy_at(root: &Path, path: &str, id: &str, index: usize) -> Result<PathBuf> {
    ensure!(valid_id(id), "Invalid installer workspace identifier");
    let name = format!(".numera-copy-{id}-{index}");
    let relative = match path.rsplit_once('/') {
        Some((parent, _)) => format!("{parent}/{name}"),
        None => name,
    };
    target(root, &relative)
}

pub(crate) fn private_options() -> fs::OpenOptions {
    let mut options = fs::OpenOptions::new();
    options.write(true);
    #[cfg(unix)]
    {
        use std::os::unix::fs::OpenOptionsExt;
        options.mode(0o600);
    }
    options
}

pub(crate) fn private_file(path: &Path) -> Result<File> {
    Ok(private_options().create_new(true).open(path)?)
}

pub(crate) fn create_stage(path: &Path) -> Result<()> {
    let mut directory = fs::DirBuilder::new();
    directory.recursive(false);
    #[cfg(unix)]
    {
        use std::os::unix::fs::DirBuilderExt;
        directory.mode(0o700);
    }
    directory.create(path)?;
    Ok(())
}

pub(crate) fn copy_verified(from: &Path, to: &Path, expected: &str) -> Result<()> {
    let mut source = File::open(from)?;
    let mut output = private_file(to)?;
    std::io::copy(&mut source, &mut output)?;
    output.set_permissions(source.metadata()?.permissions())?;
    output.sync_all()?;
    ensure!(
        digest(to)? == expected,
        "Staged bytes changed during installation"
    );
    Ok(())
}

pub(crate) fn same_prefix(part: &Path, whole: &Path) -> Result<bool> {
    let mut part = File::open(part)?;
    let mut whole = File::open(whole)?;
    if part.metadata()?.len() > whole.metadata()?.len() {
        return Ok(false);
    }
    let mut a = [0; 16 * 1024];
    let mut b = [0; 16 * 1024];
    loop {
        let n = part.read(&mut a)?;
        if n == 0 {
            return Ok(true);
        }
        whole.read_exact(&mut b[..n])?;
        if a[..n] != b[..n] {
            return Ok(false);
        }
    }
}

pub(crate) fn retire_copy(path: &Path) -> Result<()> {
    if path.try_exists()? {
        fs::remove_file(path)?;
    }
    Ok(())
}
