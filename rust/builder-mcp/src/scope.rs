//! Pin the directory used for intentional new exports. Clients can only name one file.
use anyhow::{Context, Result, bail, ensure};
use std::{
    fs::{self, File},
    path::{Path, PathBuf},
};

pub(crate) struct Output {
    anchor: PathBuf,
    // The handles keep the capability alive until publication has finished.
    _held: Vec<File>,
}

impl Output {
    pub fn bind(project: &Path, selected: &Path) -> Result<Self> {
        let dir = fs::canonicalize(project.join(selected))
            .context("Output root must be an existing directory")?;
        ensure!(
            dir.is_dir() && dir != project && dir.starts_with(project),
            "Output root must be a directory below the bound project"
        );
        Self::pin(project, &dir)
    }

    #[cfg(target_os = "linux")]
    fn pin(_project: &Path, dir: &Path) -> Result<Self> {
        use std::os::fd::AsRawFd;
        let handle = File::open(dir)?;
        let anchor = PathBuf::from(format!("/proc/self/fd/{}", handle.as_raw_fd()));
        ensure!(
            fs::canonicalize(&anchor)? == dir,
            "Cannot pin selected output root"
        );
        Ok(Self {
            anchor,
            _held: vec![handle],
        })
    }

    #[cfg(windows)]
    fn pin(project: &Path, dir: &Path) -> Result<Self> {
        use std::os::windows::fs::OpenOptionsExt;
        let mut path = project.to_path_buf();
        let hold_directory = |p: &Path| -> Result<File> {
            let f = fs::OpenOptions::new()
                .read(true)
                .share_mode(3)
                .custom_flags(0x02000000 | 0x00200000)
                .open(p)?;
            let meta = f.metadata()?;
            ensure!(
                meta.is_dir() && !meta.file_type().is_symlink(),
                "Output root contains a directory link"
            );
            Ok(f)
        };
        let mut held = vec![hold_directory(&path)?];
        for step in dir.strip_prefix(project)?.components() {
            path.push(step);
            held.push(hold_directory(&path)?);
        }
        Ok(Self {
            anchor: dir.to_path_buf(),
            _held: held,
        })
    }

    #[cfg(not(any(target_os = "linux", windows)))]
    fn pin(_project: &Path, _dir: &Path) -> Result<Self> {
        bail!("Export-directory pinning is unavailable on this platform")
    }

    pub fn occupied(&self, filename: &str) -> Result<bool> {
        match fs::symlink_metadata(self.anchor.join(filename)) {
            Ok(_) => Ok(true),
            Err(error) if error.kind() == std::io::ErrorKind::NotFound => Ok(false),
            Err(error) => Err(error.into()),
        }
    }

    pub fn validate_destination(&self, book: &Path, filename: &str) -> Result<()> {
        builder_delivery::publication_path(book, &self.anchor.join(filename))?;
        Ok(())
    }

    pub fn publish(
        &self,
        approval: &builder_delivery::PublicationApproval,
        filename: &str,
        edition: &str,
        quality: &str,
    ) -> Result<u64> {
        let target = self.anchor.join(filename);
        ensure!(!self.occupied(filename)?, "Output already exists");
        let stage = tempfile::Builder::new()
            .prefix(".numera-export-")
            .tempdir_in(&self.anchor)?;
        let prepared = stage.path().join(filename);
        builder_export::export(approval, &prepared, edition, quality)?;
        let bytes = fs::metadata(&prepared)?.len();
        // Hard-link creation is atomic, and fails if a concurrent writer won the name.
        approval.check_current()?;
        fs::hard_link(&prepared, &target)
            .context("Publish new export without overwriting an existing file")?;
        Ok(bytes)
    }
}

pub(crate) fn filename(name: &str) -> Result<()> {
    ensure!(
        !name.ends_with(".webtoon.zip"),
        "The .webtoon.zip route is available through CLI export only"
    );
    let (stem, ext) = name
        .rsplit_once('.')
        .context("A publication filename needs an extension")?;
    ensure!(
        (1..=96).contains(&stem.len())
            && stem
                .bytes()
                .all(|c| c.is_ascii_alphanumeric() || matches!(c, b'-' | b'_')),
        "Use a single portable filename containing letters, digits, hyphens or underscores"
    );
    let upper = stem.to_ascii_uppercase();
    if matches!(upper.as_str(), "CON" | "PRN" | "AUX" | "NUL")
        || (upper.len() == 4
            && (upper.starts_with("COM") || upper.starts_with("LPT"))
            && upper.as_bytes()[3].is_ascii_digit())
    {
        bail!("Reserved output filename");
    }
    ensure!(
        matches!(ext, "pdf" | "cbz" | "epub" | "zip" | "png"),
        "Unsupported publication extension"
    );
    Ok(())
}
