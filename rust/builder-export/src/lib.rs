//! Stream one frozen book revision to a portable publication format.
mod archive;
mod pdf;
use anyhow::{Context, Result, bail, ensure};
use builder_render::{Book, ComposedPage, raster::file_sha, safe_asset};
use std::{
    fs::{self, File},
    io::{self, Read, Seek, SeekFrom},
    path::{Path, PathBuf},
};
#[derive(Clone, Copy)]
enum Edition {
    Clean,
    Lettered,
}
impl Edition {
    fn label(self) -> &'static str {
        match self {
            Self::Clean => "clean",
            Self::Lettered => "lettered",
        }
    }
}
#[derive(Clone, Copy, PartialEq)]
enum Quality {
    Low,
    Medium,
    High,
    Lossless,
    Max,
}
struct Input {
    root: PathBuf,
    data: Book,
}
impl Input {
    fn asset(&self, p: &ComposedPage, e: Edition) -> Result<PathBuf> {
        let (name, digest) = match e {
            Edition::Clean => (&p.clean, &p.clean_sha256),
            Edition::Lettered => (&p.lettered, &p.lettered_sha256),
        };
        let path = safe_asset(&self.root, name)?;
        ensure!(
            file_sha(&path)? == *digest,
            "Stored {} page {} failed SHA-256 verification",
            e.label(),
            p.id
        );
        Ok(path)
    }
}
pub fn export(
    approval: &builder_delivery::PublicationApproval,
    output: &Path,
    edition: &str,
    quality: &str,
) -> Result<()> {
    let book_dir = approval.book();
    let ed = match edition {
        "clean" | "empty" => Edition::Clean,
        "lettered" | "reader" => Edition::Lettered,
        _ => bail!("Unknown edition {edition}"),
    };
    let q = match quality.to_ascii_lowercase().as_str() {
        "low" => Quality::Low,
        "medium" => Quality::Medium,
        "high" => Quality::High,
        "lossless" => Quality::Lossless,
        "max" => Quality::Max,
        _ => bail!("Unknown quality {quality}"),
    };
    let data: Book = serde_json::from_reader(
        File::open(book_dir.join("book.json")).context("Open the composed book index")?,
    )?;
    ensure!(
        data.schema_version == 1 && !data.pages.is_empty(),
        "Unsupported or empty book index"
    );
    ensure!(data.dpi.is_finite() && data.dpi > 0.0, "Invalid book DPI");
    let book = Input {
        root: fs::canonicalize(book_dir)?,
        data,
    };
    let output = builder_delivery::publication_path(&book.root, output)?;
    let name = output
        .file_name()
        .and_then(|v| v.to_str())
        .unwrap_or_default();
    // Older snapshots can point directly to page files outside the standard revision tree.
    if output.try_exists()?
        && let Ok(published) = fs::canonicalize(&output)
        && published.starts_with(&book.root)
    {
        for page in &book.data.pages {
            for source in [&page.clean, &page.lettered, &page.text_map] {
                ensure!(
                    published != safe_asset(&book.root, source)?,
                    "Cannot replace a published page asset"
                );
            }
        }
    }
    let parent = output.parent().context("Missing output parent")?;
    fs::create_dir_all(parent)?;
    let ext = output
        .extension()
        .and_then(|v| v.to_str())
        .unwrap_or("")
        .to_ascii_lowercase();
    if ext == "zip" {
        let kind = if name.to_ascii_lowercase().ends_with(".webtoon.zip") {
            "webtoon"
        } else {
            "png"
        };
        return builder_delivery::bundle(approval, &output, kind);
    }
    if ext == "pdf" && q == Quality::Max {
        let mut need = 65536u64;
        for page in &book.data.pages {
            let file = book.asset(page, ed)?;
            let reader = png::Decoder::new(io::BufReader::new(File::open(file)?)).read_info()?;
            let n = reader.info();
            let bytes = n.color_type.samples() as u64 * (n.bit_depth as u64).div_ceil(8);
            let size = u64::from(n.width)
                .checked_mul(u64::from(n.height))
                .and_then(|n| n.checked_mul(bytes))
                .context("Estimated PDF size exceeds 64 bits")?;
            need = need
                .checked_add(size)
                .and_then(|n| n.checked_add(8192))
                .context("Estimated PDF size exceeds 64 bits")?;
        }
        ensure!(
            fs2::available_space(parent)? >= need,
            "MAX PDF needs about {need} free bytes"
        );
    }
    let mut tmp = tempfile::NamedTempFile::new_in(parent)?;
    match ext.as_str() {
        "pdf" => pdf::write(tmp.as_file_mut(), &book, ed, q)?,
        "cbz" => archive::cbz(tmp.as_file_mut(), &book, ed)?,
        "epub" => archive::epub(tmp.as_file_mut(), &book, ed)?,
        "png" => {
            ensure!(
                book.data.pages.len() == 1,
                "Use a ZIP bundle for multiple PNG pages"
            );
            io::copy(
                &mut File::open(book.asset(&book.data.pages[0], ed)?)?,
                tmp.as_file_mut(),
            )?;
        }
        _ => bail!("Choose .pdf, .png, .cbz, .epub, .zip or .webtoon.zip"),
    }
    tmp.as_file().sync_all()?;
    if ext == "pdf" {
        let f = tmp.as_file_mut();
        ensure!(f.metadata()?.len() > 64, "PDF is truncated");
        f.seek(SeekFrom::End(-6))?;
        let mut tail = [0; 6];
        f.read_exact(&mut tail)?;
        ensure!(&tail == b"%%EOF\n", "PDF trailer is incomplete");
    } else if matches!(ext.as_str(), "cbz" | "epub") {
        tmp.as_file_mut().rewind()?;
        let archive = zip::ZipArchive::new(tmp.as_file_mut())?;
        ensure!(!archive.is_empty(), "Archive is empty");
    }
    approval.check_current()?;
    tmp.persist(&output)
        .with_context(|| format!("Publish {}", output.display()))?;
    Ok(())
}
