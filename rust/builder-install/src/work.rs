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

pub(super) fn regular(path: &Path) -> Result<bool> {
    match fs::symlink_metadata(path) {
        Ok(meta) => {
            ensure!(
                meta.file_type().is_file(),
                "Expected a regular installer file at {}",
                path.display()
            );
            Ok(true)
        }
        Err(error) if error.kind() == std::io::ErrorKind::NotFound => Ok(false),
        Err(error) => Err(error.into()),
    }
}

pub(super) fn open_regular(path: &Path) -> Result<File> {
    ensure!(
        regular(path)?,
        "Missing installer file at {}",
        path.display()
    );
    #[cfg(unix)]
    let file = {
        use rustix::fs::{Mode, OFlags, open};
        File::from(open(
            path,
            OFlags::RDONLY | OFlags::NOFOLLOW | OFlags::NONBLOCK | OFlags::CLOEXEC,
            Mode::empty(),
        )?)
    };
    #[cfg(windows)]
    let file = {
        use std::os::windows::fs::OpenOptionsExt;
        const FILE_FLAG_OPEN_REPARSE_POINT: u32 = 0x0020_0000;
        fs::OpenOptions::new()
            .read(true)
            .custom_flags(FILE_FLAG_OPEN_REPARSE_POINT)
            .open(path)?
    };
    #[cfg(not(any(unix, windows)))]
    let file = File::open(path)?;
    ensure!(
        file.metadata()?.file_type().is_file(),
        "Expected a regular installer file at {}",
        path.display()
    );
    Ok(file)
}

fn draft_matches(path: &Path, id: &str) -> Result<bool> {
    let header = header(id);
    let mut observed = Vec::new();
    open_regular(path)?
        .take(header.len() as u64)
        .read_to_end(&mut observed)?;
    Ok(header.starts_with(&observed))
}

fn read_frame(path: &Path, id: &str) -> Result<Journal> {
    let mut file = open_regular(path)?;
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
            let dir = target(root, name)?;
            let ready = target(&dir, RECORD)?;
            let draft = target(&dir, DRAFT)?;
            let has_ready = regular(&ready)?;
            let has_draft = regular(&draft)?;
            ensure!(
                !(has_ready && has_draft),
                "Conflicting installer reservation markers in {}",
                dir.display()
            );
            let current = if has_ready {
                let journal = read_frame(&ready, id)?;
                Self::Ready(Record {
                    journal,
                    directory: dir,
                })
            } else if has_draft {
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
        if regular(&draft)? {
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
        let ready = target(&self.directory, RECORD)?;
        ensure!(
            read_frame(&ready, self.journal.id()?)? == self.journal,
            "Installer reservation changed before cleanup at {}",
            ready.display()
        );
        fs::remove_file(ready)?;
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
    let mut source = open_regular(from)?;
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

pub(super) fn prefix_digest(part: &mut File, complete: &Path) -> Result<Option<String>> {
    part.seek(SeekFrom::Start(0))?;
    let mut whole = open_regular(complete)?;
    if part.metadata()?.len() > whole.metadata()?.len() {
        return Ok(None);
    }
    let mut hash = Sha256::new();
    let mut a = [0; 16 * 1024];
    let mut b = [0; 16 * 1024];
    loop {
        let n = part.read(&mut a)?;
        if n == 0 {
            return Ok(Some(hex::encode(hash.finalize())));
        }
        whole.read_exact(&mut b[..n])?;
        if a[..n] != b[..n] {
            return Ok(None);
        }
        hash.update(&a[..n]);
    }
}

pub(super) fn verified_digest(path: &Path) -> Result<String> {
    let mut hash = Sha256::new();
    hash_reader(open_regular(path)?, &mut hash)?;
    Ok(hex::encode(hash.finalize()))
}
