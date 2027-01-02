//! Stream one frozen book revision to a portable publication format.
mod archive;
mod pdf;
use anyhow::{Context, Result, bail, ensure};
use builder_render::{Book, ComposedPage, raster::verified_reader, safe_asset};
use serde_json::{Value, json};
use std::{
    fs,
    io::{self, Read, Seek, SeekFrom},
    path::Path,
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
struct Input<'a> {
    root: &'a Path,
    data: &'a Book,
}
impl Input<'_> {
    fn asset_digest<'a>(&self, page: &'a ComposedPage, edition: Edition) -> &'a str {
        match edition {
            Edition::Clean => &page.clean_sha256,
            Edition::Lettered => &page.lettered_sha256,
        }
    }
    fn asset(&self, p: &ComposedPage, e: Edition) -> Result<tempfile::SpooledTempFile> {
        let (name, digest) = match e {
            Edition::Clean => (&p.clean, &p.clean_sha256),
            Edition::Lettered => (&p.lettered, &p.lettered_sha256),
        };
        let path = safe_asset(self.root, name)?;
        verified_reader(&path, digest).with_context(|| {
            format!(
                "Stored {} page {} failed SHA-256 verification",
                e.label(),
                p.id
            )
        })
    }
}
fn edition(value: &str) -> Result<Edition> {
    Ok(match value {
        "clean" | "empty" => Edition::Clean,
        "lettered" | "reader" => Edition::Lettered,
        _ => bail!("Unknown edition {value}"),
    })
}

fn quality(value: &str) -> Result<Quality> {
    Ok(match value.to_ascii_lowercase().as_str() {
        "low" => Quality::Low,
        "medium" => Quality::Medium,
        "high" => Quality::High,
        "lossless" => Quality::Lossless,
        "max" => Quality::Max,
        _ => bail!("Unknown quality {value}"),
    })
}

fn output_kind(path: &Path, bundle_kind: Option<&str>) -> Result<(&'static str, &'static str)> {
    let extension = path
        .extension()
        .and_then(|x| x.to_str())
        .unwrap_or("")
        .to_ascii_lowercase();
    if let Some(kind) = bundle_kind {
        ensure!(
            extension == "zip",
            "Explicit bundles require a .zip destination"
        );
        let kind = match kind {
            "editable" => "editable",
            "png" => "png",
            "webtoon" => "webtoon",
            _ => bail!("Unknown bundle kind {kind}"),
        };
        return Ok(("zip", kind));
    }
    Ok(match extension.as_str() {
        "pdf" => ("pdf", "pdf"),
        "png" => ("png", "png"),
        "cbz" => ("cbz", "cbz"),
        "epub" => ("epub", "epub"),
        "zip" => {
            let name = path
                .file_name()
                .and_then(|x| x.to_str())
                .unwrap_or("")
                .to_ascii_lowercase();
            (
                "zip",
                if name.ends_with(".webtoon.zip") {
                    "webtoon"
                } else {
                    "png"
                },
            )
        }
        _ => bail!("Choose .pdf, .png, .cbz, .epub, .zip or .webtoon.zip"),
    })
}

/// Read-only disclosure used by previews and publication callers.
pub fn describe_output(
    book: &Path,
    filename: &str,
    bundle_kind: Option<&str>,
    requested_edition: &str,
    requested_quality: &str,
) -> Result<Value> {
    let selected = edition(requested_edition)?;
    quality(requested_quality)?;
    let (format, kind) = output_kind(Path::new(filename), bundle_kind)?;
    let data: Book = serde_json::from_reader(fs::File::open(safe_asset(book, "book.json")?)?)?;
    if format == "png" {
        ensure!(
            data.pages.len() == 1,
            "Use a ZIP bundle for multiple PNG pages"
        );
    }
    let combined = format == "zip";
    let editable = combined && kind != "webtoon";
    let supplements = if editable {
        builder_delivery::bundle_supplementary_files(book)?
    } else {
        Vec::new()
    };
    let editions = if combined {
        vec!["clean", "lettered"]
    } else {
        vec![selected.label()]
    };
    let warning = if editable {
        Some(
            "This ZIP contains both editions, editable composition, text maps, fonts and applicable supplemental files. Use a single-edition PDF, EPUB, CBZ or PNG for reader-only delivery.",
        )
    } else if combined {
        Some("This webtoon ZIP contains both editions and localized text maps.")
    } else {
        None
    };
    Ok(json!({
        "kind":kind,"format":format,"editions":editions,"editable_content":editable,
        "text_maps":combined,"fonts":editable,"supplementary_files":supplements,
        "quality_applies":format == "pdf","warning":warning
    }))
}

/// Report a PDF color-space incompatibility without writing a publication.
pub fn pdf_color_incompatibility(book: &Path, requested_edition: &str) -> Result<Option<String>> {
    let selected = edition(requested_edition)?;
    let data: Book = serde_json::from_reader(fs::File::open(safe_asset(book, "book.json")?)?)?;
    let input = Input {
        root: book,
        data: &data,
    };
    for page in &data.pages {
        let asset = input.asset(page, selected)?;
        let image = builder_render::raster::Raster::read_png(io::BufReader::new(asset))?;
        if let Err(reason) = pdf::profile(&image) {
            return Ok(Some(format!("Page {}: {reason:#}", page.id)));
        }
    }
    Ok(None)
}

fn max_pdf_page_bytes(info: &png::Info<'_>) -> Result<u64> {
    let bytes = info.color_type.samples() as u64 * (info.bit_depth as u64).div_ceil(8);
    let size = u64::from(info.width)
        .checked_mul(u64::from(info.height))
        .and_then(|n| n.checked_mul(bytes))
        .context("Estimated PDF size exceeds 64 bits")?;
    let profile_bytes = info.icc_profile.as_ref().map_or_else(
        || {
            if info.srgb.is_some() {
                if info.color_type.samples() <= 2 {
                    include_bytes!("../assets/sGrey-v4.icc").len()
                } else {
                    include_bytes!("../assets/sRGB-v4.icc").len()
                }
            } else {
                0
            }
        },
        |profile| profile.len(),
    ) as u64;
    size.checked_add(profile_bytes)
        .and_then(|n| n.checked_add(8192))
        .context("Estimated PDF size exceeds 64 bits")
}

pub fn export(
    approval: &builder_delivery::PublicationApproval,
    output: &Path,
    edition_name: &str,
    quality_name: &str,
) -> Result<()> {
    let ed = edition(edition_name)?;
    let q = quality(quality_name)?;
    let book = Input {
        root: approval.book(),
        data: approval.book_index(),
    };
    let output = builder_delivery::publication_path(book.root, output)?;
    let (ext, kind) = output_kind(&output, None)?;
    if ext == "png" {
        ensure!(
            book.data.pages.len() == 1,
            "Use a ZIP bundle for multiple PNG pages"
        );
    }
    // Older snapshots can point directly to page files outside the standard revision tree.
    if output.try_exists()?
        && let Ok(published) = fs::canonicalize(&output)
        && published.starts_with(book.root)
    {
        for page in &book.data.pages {
            for source in [&page.clean, &page.lettered, &page.text_map] {
                ensure!(
                    published != safe_asset(book.root, source)?,
                    "Cannot replace a published page asset"
                );
            }
        }
    }
    let parent = output.parent().context("Missing output parent")?;
    fs::create_dir_all(parent)?;
    if ext == "zip" {
        return builder_delivery::bundle(approval, &output, kind);
    }
    if ext == "pdf" && q == Quality::Max {
        let mut need = 65536u64;
        for page in &book.data.pages {
            let name = match ed {
                Edition::Clean => &page.clean,
                Edition::Lettered => &page.lettered,
            };
            let header = (|| -> Result<u64> {
                let path = safe_asset(book.root, name)?;
                let reader =
                    png::Decoder::new(io::BufReader::new(fs::File::open(path)?)).read_info()?;
                max_pdf_page_bytes(reader.info())
            })();
            let page_bytes = match header {
                Ok(bytes) => bytes,
                // Fall back to full digest verification so tampered files report SHA-256 errors first.
                Err(_) => {
                    let file = book.asset(page, ed)?;
                    let reader = png::Decoder::new(io::BufReader::new(file)).read_info()?;
                    max_pdf_page_bytes(reader.info())?
                }
            };
            need = need
                .checked_add(page_bytes)
                .context("Estimated PDF size exceeds 64 bits")?;
        }
        ensure!(
            fs2::available_space(parent)? >= need,
            "MAX PDF needs about {need} free bytes"
        );
    }
    let mut tmp = tempfile::NamedTempFile::new_in(parent)?;
    match ext {
        "pdf" => pdf::write(tmp.as_file_mut(), &book, ed, q, approval)?,
        "cbz" => archive::cbz(tmp.as_file_mut(), &book, ed)?,
        "epub" => archive::epub(
            tmp.as_file_mut(),
            &book,
            ed,
            approval.index_modified(),
            &approval.epub_descriptions()?,
        )?,
        "png" => {
            io::copy(&mut book.asset(&book.data.pages[0], ed)?, tmp.as_file_mut())?;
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
    } else if matches!(ext, "cbz" | "epub") {
        tmp.as_file_mut().rewind()?;
        let archive = zip::ZipArchive::new(tmp.as_file_mut())?;
        ensure!(!archive.is_empty(), "Archive is empty");
    }
    approval.check_current()?;
    tmp.persist(&output)
        .with_context(|| format!("Publish {}", output.display()))?;
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn pdf_space_contract() -> Result<()> {
        let mut info = png::Info::with_size(24, 32);
        info.color_type = png::ColorType::Rgba;
        info.bit_depth = png::BitDepth::Sixteen;
        let baseline = max_pdf_page_bytes(&info)?;
        assert_eq!(baseline, 24 * 32 * 8 + 8192);
        info.icc_profile = Some(vec![0; 131072].into());
        let profiled = max_pdf_page_bytes(&info)?;
        assert_eq!(profiled - baseline, 131072);
        assert_eq!(2 * profiled - 2 * baseline, 262144);
        info.width = u32::MAX;
        info.height = u32::MAX;
        assert!(max_pdf_page_bytes(&info).is_err());
        Ok(())
    }
}
