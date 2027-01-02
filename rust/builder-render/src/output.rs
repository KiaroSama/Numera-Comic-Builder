use anyhow::{Context, Result, ensure};
use std::{
    ffi::OsStr,
    fs::{self, File, Metadata, OpenOptions},
    io::ErrorKind,
    path::{Component, Path, PathBuf},
    sync::Arc,
};

#[derive(Clone)]
pub(crate) struct Directory(Arc<OpenedDirectory>);

struct OpenedDirectory {
    path: PathBuf,
    handle: File,
    parent: Option<(Directory, PathBuf)>,
}

impl Directory {
    pub(crate) fn existing(path: &Path) -> Result<Self> {
        Self::open(path.to_owned(), None)
    }

    pub(crate) fn output(path: &Path) -> Result<Self> {
        let absolute = std::path::absolute(path)?;
        let mut prefix = PathBuf::new();
        let mut current: Option<Self> = None;
        for component in absolute.components() {
            match component {
                Component::Prefix(value) => prefix.push(value.as_os_str()),
                Component::RootDir => {
                    prefix.push(component.as_os_str());
                    current = Some(Self::open(prefix.clone(), None)?);
                }
                Component::Normal(name) => {
                    let parent = current.as_ref().context("Output path needs a root")?;
                    current = Some(parent.make_dir(name)?);
                }
                Component::ParentDir => {
                    if let Some((parent, _)) = current.as_ref().and_then(|d| d.0.parent.as_ref()) {
                        current = Some(parent.clone());
                    }
                }
                Component::CurDir => {}
            }
        }
        current.context("Output path needs a root directory")
    }

    fn open(path: PathBuf, parent: Option<(Self, PathBuf)>) -> Result<Self> {
        let label = path.display().to_string();
        let open = || -> Result<Self> {
            let before = fs::symlink_metadata(&path)?;
            check(&before, true)?;
            let handle = open_directory(&path)?;
            let directory = Self(Arc::new(OpenedDirectory {
                path: anchored_path(path, &handle),
                handle,
                parent,
            }));
            check(&directory.0.handle.metadata()?, true)?;
            directory.check_location()?;
            Ok(directory)
        };
        open().with_context(|| format!("Open output directory {label}"))
    }

    pub(crate) fn path(&self) -> &Path {
        &self.0.path
    }

    pub(crate) fn ensure_attached(&self) -> Result<()> {
        if let Some((parent, _)) = &self.0.parent {
            parent.ensure_attached()?;
        }
        self.check_location()
    }

    fn check_location(&self) -> Result<()> {
        if let Some((parent, child)) = &self.0.parent {
            let path = parent.path().join(child);
            let attached = fs::symlink_metadata(&path)
                .with_context(|| format!("Check output directory {}", child.display()))?;
            check(&attached, true)?;
            #[cfg(unix)]
            {
                use std::os::unix::fs::MetadataExt;
                let opened = self.0.handle.metadata()?;
                ensure!(
                    (attached.dev(), attached.ino()) == (opened.dev(), opened.ino()),
                    "Output directory {} changed during composition",
                    child.display()
                );
            }
        }
        Ok(())
    }

    fn metadata(&self, name: &OsStr) -> Result<Option<Metadata>> {
        let path = self.path().join(name);
        match fs::symlink_metadata(&path) {
            Ok(metadata) => Ok(Some(metadata)),
            Err(error) if error.kind() == ErrorKind::NotFound => Ok(None),
            Err(error) => Err(error).with_context(|| format!("Inspect {}", path.display())),
        }
    }

    pub(crate) fn open_dir(&self, name: impl AsRef<OsStr>) -> Result<Option<Self>> {
        let name = name.as_ref();
        if self.metadata(name)?.is_none() {
            return Ok(None);
        }
        Ok(Some(Self::open(
            self.path().join(name),
            Some((self.clone(), PathBuf::from(name))),
        )?))
    }

    pub(crate) fn make_dir(&self, name: impl AsRef<OsStr>) -> Result<Self> {
        let name = name.as_ref();
        if let Some(dir) = self.open_dir(name)? {
            return Ok(dir);
        }
        let path = self.path().join(name);
        match fs::create_dir(&path) {
            Ok(()) => {}
            Err(error) if error.kind() == ErrorKind::AlreadyExists => {}
            Err(error) => return Err(error).with_context(|| format!("Create {}", path.display())),
        }
        Self::open(path, Some((self.clone(), PathBuf::from(name))))
    }

    pub(crate) fn read(&self, name: &str) -> Result<File> {
        let path = self.path().join(name);
        open_file(&path, false).with_context(|| format!("Read {name}"))
    }

    pub(crate) fn create_file(&self, name: &str) -> Result<File> {
        self.ensure_attached()?;
        OpenOptions::new()
            .write(true)
            .create_new(true)
            .open(self.path().join(name))
            .with_context(|| format!("Create {name}"))
    }

    pub(crate) fn regular_file_exists(&self, name: &str) -> Result<bool> {
        let Some(metadata) = self.metadata(OsStr::new(name))? else {
            return Ok(false);
        };
        check(&metadata, false).with_context(|| format!("Check output file {name}"))?;
        Ok(true)
    }

    pub(crate) fn lock(&self) -> Result<File> {
        let file =
            open_file(&self.path().join(".compose.lock"), true).context("Open composition lock")?;
        file.lock()?;
        self.ensure_attached()?;
        Ok(file)
    }

    pub(crate) fn publish_revision(&self, source: &Path, revision: &str) -> Result<()> {
        self.ensure_attached()?;
        ensure!(
            self.metadata(OsStr::new(revision))?.is_none(),
            "Page revision already exists"
        );
        #[cfg(target_os = "linux")]
        rustix::fs::renameat_with(
            &self.0.handle,
            source.file_name().context("Missing staged revision name")?,
            &self.0.handle,
            revision,
            rustix::fs::RenameFlags::NOREPLACE,
        )?;
        #[cfg(not(target_os = "linux"))]
        fs::rename(source, self.path().join(revision))?;
        Ok(())
    }
}

fn check(metadata: &Metadata, directory: bool) -> Result<()> {
    ensure!(
        !metadata.file_type().is_symlink(),
        "Linked output paths are forbidden"
    );
    #[cfg(windows)]
    {
        use std::os::windows::fs::MetadataExt;
        const FILE_ATTRIBUTE_REPARSE_POINT: u32 = 0x400;
        ensure!(
            metadata.file_attributes() & FILE_ATTRIBUTE_REPARSE_POINT == 0,
            "Output reparse points are forbidden"
        );
    }
    if directory {
        ensure!(metadata.is_dir(), "Expected an output directory");
    } else {
        ensure!(metadata.is_file(), "Expected a regular output file");
    }
    Ok(())
}

fn anchored_path(path: PathBuf, _handle: &File) -> PathBuf {
    #[cfg(target_os = "linux")]
    {
        use std::os::fd::AsRawFd;
        let _ = path;
        // The image and temp-file APIs take paths. Keep them relative to the open directory.
        PathBuf::from(format!("/proc/self/fd/{}", _handle.as_raw_fd()))
    }
    #[cfg(not(target_os = "linux"))]
    path
}

fn open_directory(path: &Path) -> Result<File> {
    #[cfg(target_os = "linux")]
    {
        use rustix::fs::{Mode, OFlags, open};
        Ok(File::from(open(
            path,
            OFlags::PATH | OFlags::DIRECTORY | OFlags::NOFOLLOW | OFlags::CLOEXEC,
            Mode::empty(),
        )?))
    }
    #[cfg(windows)]
    {
        use std::os::windows::fs::OpenOptionsExt;
        const FILE_FLAG_BACKUP_SEMANTICS: u32 = 0x0200_0000;
        let mut options = no_follow_windows();
        // Keep read access without sharing delete so the name cannot be replaced.
        options
            .read(true)
            .custom_flags(FILE_FLAG_BACKUP_SEMANTICS | FILE_FLAG_OPEN_REPARSE_POINT);
        Ok(options.open(path)?)
    }
    #[cfg(not(any(windows, target_os = "linux")))]
    Ok(File::open(path)?)
}

#[cfg(windows)]
const FILE_FLAG_OPEN_REPARSE_POINT: u32 = 0x0020_0000;

#[cfg(windows)]
fn no_follow_windows() -> OpenOptions {
    use std::os::windows::fs::OpenOptionsExt;
    const FILE_SHARE_READ: u32 = 1;
    const FILE_SHARE_WRITE: u32 = 2;
    let mut options = OpenOptions::new();
    options
        .share_mode(FILE_SHARE_READ | FILE_SHARE_WRITE)
        .custom_flags(FILE_FLAG_OPEN_REPARSE_POINT);
    options
}

fn open_file(path: &Path, create: bool) -> Result<File> {
    #[cfg(target_os = "linux")]
    let file = {
        use rustix::fs::{Mode, OFlags, open};
        let open_mode = if create {
            OFlags::CREATE | OFlags::RDWR
        } else {
            OFlags::RDONLY
        };
        File::from(open(
            path,
            open_mode | OFlags::NOFOLLOW | OFlags::NONBLOCK | OFlags::CLOEXEC,
            Mode::RUSR | Mode::WUSR,
        )?)
    };
    #[cfg(windows)]
    let file = no_follow_windows()
        .read(true)
        .write(create)
        .create(create)
        .open(path)?;
    #[cfg(not(any(windows, target_os = "linux")))]
    let file = {
        if !create || path.try_exists()? {
            check(&fs::symlink_metadata(path)?, false)?;
        }
        OpenOptions::new()
            .read(true)
            .write(create)
            .create(create)
            .truncate(false)
            .open(path)?
    };
    check(&file.metadata()?, false)?;
    Ok(file)
}

#[cfg(all(test, any(windows, target_os = "linux")))]
#[path = "output_tests.rs"]
mod tests;
