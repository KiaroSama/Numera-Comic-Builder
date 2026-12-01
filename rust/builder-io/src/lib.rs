//! Native book ingestion with durable per-page source evidence.
mod archive;
mod documents;
mod media;
mod pdf_visual;
mod reading;
mod text;
use anyhow::{Context, Result, bail, ensure};
use builder_core::{Illustration, ReviewRegion, SourceReference, SourceSpan};
pub use builder_core::{SourceIndex, SourcePage};
use builder_store::{asset, digest, immutable, publish};
use serde::Deserialize;
use serde_json::{Value, json};
use std::{
    collections::HashSet,
    fs,
    io::{Cursor, Read},
    path::Path,
};
pub(crate) const MAX_FILE: u64 = 512 * 1024 * 1024;
pub(crate) const MAX_ENTRY: u64 = 64 * 1024 * 1024;
pub(crate) const MAX_PIXELS: u64 = 100_000_000;
const MAX_PAGES: usize = 50_000;
#[derive(Clone, Copy)]
struct Selection {
    first: usize,
    last: Option<usize>,
}
impl Selection {
    fn contains(self, n: usize) -> bool {
        n >= self.first && self.last.is_none_or(|x| n <= x)
    }
    fn check(self, total: usize) -> Result<[usize; 2]> {
        let last = self.last.unwrap_or(total);
        ensure!(
            self.first > 0 && self.first <= last && last <= total,
            "Source page range {}..={last} is outside 1..={total}",
            self.first
        );
        ensure!(
            total <= MAX_PAGES,
            "Source exceeds the {MAX_PAGES}-page limit"
        );
        Ok([self.first, last])
    }
}

fn bounded(mut r: impl Read, limit: u64) -> Result<Vec<u8>> {
    let mut bytes = Vec::new();
    (&mut r).take(limit + 1).read_to_end(&mut bytes)?;
    ensure!(
        bytes.len() as u64 <= limit,
        "Input exceeds the {limit}-byte limit"
    );
    Ok(bytes)
}
fn extension(p: &Path) -> String {
    p.extension()
        .and_then(|s| s.to_str())
        .unwrap_or("")
        .to_ascii_lowercase()
}
fn script(text: &str) -> String {
    let mut rtl = false;
    let mut jp = false;
    let mut latin = false;
    for c in text.chars() {
        match c as u32 {
            0x600..=0x6ff | 0x750..=0x77f | 0xfb50..=0xfdff | 0xfe70..=0xfeff => rtl = true,
            0x3040..=0x30ff | 0x3400..=0x9fff => jp = true,
            _ if c.is_ascii_alphabetic() => latin = true,
            _ => {}
        }
    }
    match (rtl, jp, latin) {
        (true, false, false) => "Arabic-script",
        (false, true, false) => "Japanese-or-Han-script",
        (false, false, true) => "Latin",
        (false, false, false) => "undetermined",
        _ => "mixed",
    }
    .into()
}
fn span(page: &mut SourcePage, text: &str, kind: &str, method: &str, locator: Value) {
    if text.trim().is_empty() {
        return;
    }
    page.spans.push(SourceSpan {
        id: format!("p{:06}-s{:05}", page.number, page.spans.len() + 1),
        digest: digest(text.as_bytes()),
        transcription: text.to_owned(),
        reading_text: None,
        script: script(text),
        method: method.into(),
        kind: kind.into(),
        locator,
    });
}
fn review(page: &mut SourcePage, reason: &str, locator: Value) {
    page.review_regions.push(ReviewRegion {
        id: format!("p{:06}-r{:04}", page.number, page.review_regions.len() + 1),
        reason: reason.into(),
        locator,
        resolution: None,
    });
}
fn picture(
    page: &mut SourcePage,
    project: &Path,
    bytes: &[u8],
    media_type: &str,
    size: (u32, u32),
    locator: Value,
) -> Result<String> {
    let key = asset(project, bytes)?;
    page.illustrations.push(Illustration {
        id: format!("p{:06}-i{:04}", page.number, page.illustrations.len() + 1),
        asset: key.clone(),
        media_type: media_type.into(),
        width: size.0,
        height: size.1,
        locator,
    });
    Ok(key)
}
fn original(project: &Path, data: &[u8]) -> Result<String> {
    let path = format!("sources/originals/{}", digest(data));
    immutable(&project.join(&path), data)?;
    Ok(path)
}
fn name(path: &Path) -> Result<String> {
    Ok(path
        .file_name()
        .and_then(|s| s.to_str())
        .context("Source name is not valid Unicode")?
        .to_owned())
}
pub fn import(input: &Path, out: &Path, first: usize, last: Option<usize>) -> Result<()> {
    ensure!(
        first > 0 && last.is_none_or(|n| n >= first),
        "Use a one-based inclusive source page range"
    );
    let dir = out.join("sources/extraction");
    let prior = if dir.join("current.json").try_exists()? {
        Some(builder_store::current::<SourceIndex>(&dir)?)
    } else {
        None
    };
    let sel = Selection { first, last };
    let mut reference_inventory = Vec::new();
    let (format, source_bytes, total_pages, pages) = if input.is_dir() {
        let (bytes, total, pages) = media::folder(input, out, sel)?;
        ("image-folder".to_owned(), bytes, total, pages)
    } else {
        let bytes = bounded(fs::File::open(input)?, MAX_FILE)?;
        let ext = extension(input);
        let (total, pages) = match ext.as_str() {
            "pdf" => media::pdf(&bytes, out, sel)?,
            "txt" | "md" | "markdown" => text::plain(&bytes, sel, &ext)?,
            "html" | "htm" | "xhtml" => documents::html_file(input, &bytes, out, sel)?,
            "fb2" => documents::fb2(&bytes, out, sel)?,
            "rtf" => text::rtf(&bytes, out, sel)?,
            "epub" | "docx" | "zip" | "cbz" => {
                let (total, pages, references) = archive::ingest(&bytes, &ext, out, sel)?;
                reference_inventory = references;
                (total, pages)
            }
            x if media::image_ext(x) => media::single_image(&bytes, out, sel, &name(input)?)?,
            _ => bail!(
                "Unsupported input format '{ext}'. Supply a DRM-free PDF, EPUB, text, or supported image/document."
            ),
        };
        (ext, bytes, total, pages)
    };
    let range = sel.check(total_pages)?;
    ensure!(
        pages.len() == range[1] - range[0] + 1,
        "Extractor returned an incomplete page range"
    );
    let mut index = SourceIndex {
        extraction_status: String::new(),
        schema_version: 1,
        source_name: name(input)?,
        source_digest: digest(&source_bytes),
        format,
        original_path: original(out, &source_bytes)?,
        total_pages,
        selected_range: range,
        pages,
        reference_inventory,
    };
    let expected = prior.as_ref().map(|(rev, _)| rev.as_str()).unwrap_or("");
    if let Some((_, old)) = &prior
        && old.source_digest == index.source_digest
        && old.format == index.format
    {
        for page in &mut index.pages {
            if let Some(previous) = old.pages.iter().find(|p| p.number == page.number) {
                let base: Vec<_> = previous
                    .spans
                    .iter()
                    .filter(|s| s.kind != "reviewed_transcription")
                    .map(|s| (&s.digest, &s.locator))
                    .collect();
                let fresh: Vec<_> = page.spans.iter().map(|s| (&s.digest, &s.locator)).collect();
                let old_assets: Vec<_> = previous.illustrations.iter().map(|i| &i.asset).collect();
                let new_assets: Vec<_> = page.illustrations.iter().map(|i| &i.asset).collect();
                let previous_region_count = previous.review_regions.len();
                // Local HTML images can change while the source HTML bytes stay identical.
                if base == fresh
                    && old_assets == new_assets
                    && previous
                        .review_regions
                        .iter()
                        .map(|r| (&r.reason, &r.locator))
                        .eq(page
                            .review_regions
                            .iter()
                            .take(previous_region_count)
                            .map(|r| (&r.reason, &r.locator)))
                {
                    let candidates = std::mem::take(&mut page.reading_candidates);
                    let new_regions = page.review_regions.split_off(previous_region_count);
                    *page = previous.clone();
                    page.review_regions.extend(new_regions);
                    // Keep accepted historical evidence while discovering fresh candidates.
                    for candidate in candidates {
                        if !page.reading_candidates.contains(&candidate) {
                            page.reading_candidates.push(candidate);
                        }
                    }
                }
            }
        }
    }
    index.refresh_status();
    publish(&dir, &index, Some(expected))?;
    Ok(())
}
pub fn inspect(project: &Path) -> Result<SourceIndex> {
    Ok(builder_store::current(&project.join("sources/extraction"))?.1)
}

#[derive(Deserialize, serde::Serialize)]
struct OcrReceipt {
    source_digest: String,
    region_id: String,
    reviewer: String,
    method: String,
    transcription: Option<String>,
    disposition: String,
    #[serde(default)]
    replaces_span_ids: Vec<String>,
    #[serde(default)]
    additional_text: bool,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    candidate_sha256: Option<String>,
}

#[derive(Deserialize)]
#[serde(untagged)]
enum ReceiptFile {
    Single(OcrReceipt),
    Batch(Vec<OcrReceipt>),
}

/// Validate a whole review batch before advancing the source revision.
pub fn apply_ocr(project: &Path, receipt: &Path) -> Result<()> {
    let bytes = bounded(fs::File::open(receipt)?, MAX_ENTRY)?;
    let batch = match serde_json::from_slice(&bytes)? {
        ReceiptFile::Single(r) => vec![r],
        ReceiptFile::Batch(batch) => batch,
    };
    ensure!(!batch.is_empty(), "OCR receipt batch is empty");
    let dir = project.join("sources/extraction");
    let (revision, mut index) = builder_store::current::<SourceIndex>(&dir)?;
    for r in batch {
        apply_receipt(project, &mut index, r)?;
    }
    index.refresh_status();
    publish(&dir, &index, Some(&revision))?;
    Ok(())
}
fn apply_receipt(project: &Path, index: &mut SourceIndex, r: OcrReceipt) -> Result<()> {
    ensure!(
        index.source_digest == r.source_digest,
        "OCR receipt belongs to a different source"
    );
    ensure!(
        !r.reviewer.trim().is_empty() && !r.method.trim().is_empty(),
        "A reviewer and extraction method are required"
    );
    ensure!(
        matches!(
            r.disposition.as_str(),
            "transcribed"
                | "illustration_only"
                | "blank"
                | "covered_by_text_layer"
                | "verified_text_order"
                | "reviewed_candidate"
        ),
        "Unknown region disposition"
    );
    let t = r.transcription.as_deref().unwrap_or("");
    ensure!(
        (r.disposition == "transcribed") != t.trim().is_empty(),
        "Only a transcribed region can carry nonempty transcription"
    );
    ensure!(
        (r.disposition == "reviewed_candidate") == r.candidate_sha256.is_some(),
        "Selecting an alternate reading requires its exact candidate_sha256"
    );
    let bytes = serde_json::to_vec(&r)?;
    let receipt_digest = digest(&bytes);
    for page in &mut index.pages {
        let Some(i) = page.review_regions.iter().position(|x| x.id == r.region_id) else {
            continue;
        };
        let reg = &page.review_regions[i];
        if let Some(old) = &reg.resolution {
            ensure!(
                old["receipt_digest"] == receipt_digest,
                "Conflicting receipt for an already reviewed region"
            );
            return Ok(());
        }
        let loc = reg.locator.clone();
        let candidate = if let Some(hash) = &r.candidate_sha256 {
            ensure!(
                loc["scope"] == "text_reading_order"
                    && r.replaces_span_ids.is_empty()
                    && !r.additional_text,
                "Select a reading candidate on its whole-page reading-order region"
            );
            let candidate = page
                .reading_candidates
                .iter()
                .find(|candidate| &candidate.sha256 == hash)
                .context("Unknown reading candidate on this page")?;
            ensure!(
                digest(candidate.text.as_bytes()) == *hash,
                "Alternate reading digest mismatch"
            );
            Some(candidate.clone())
        } else {
            None
        };
        let (reading, replace_ids) = candidate
            .as_ref()
            .map_or((t, r.replaces_span_ids.as_slice()), |c| {
                (c.text.as_str(), c.source_span_ids.as_slice())
            });
        let valid: HashSet<_> = page.spans.iter().map(|s| s.id.as_str()).collect();
        let ids: HashSet<_> = replace_ids.iter().map(String::as_str).collect();
        ensure!(
            ids.len() == replace_ids.len() && ids.is_subset(&valid),
            "Replacement refers to a duplicate or unknown span on this page"
        );
        let alternate = candidate.is_some();
        ensure!(
            ids.is_empty() || alternate || r.disposition == "transcribed",
            "Replacing existing spans requires a transcription"
        );
        if matches!(
            r.disposition.as_str(),
            "covered_by_text_layer" | "verified_text_order"
        ) {
            ensure!(!page.spans.is_empty(), "Cannot verify an empty text layer");
        }
        if r.disposition == "transcribed" || alternate {
            ensure!(
                page.spans.is_empty() || !ids.is_empty() || r.additional_text,
                "Identify replaced spans or explicitly attest that the OCR adds independent text"
            );
            let insertion = page
                .spans
                .iter()
                .position(|s| ids.contains(s.id.as_str()))
                .unwrap_or(page.spans.len());
            for existing in &mut page.spans {
                if ids.contains(existing.id.as_str()) {
                    ensure!(
                        existing.reading_text.is_none(),
                        "Span already has a reviewed replacement"
                    );
                    existing.reading_text = Some(String::new());
                }
            }
            span(
                page,
                reading,
                "reviewed_transcription",
                &r.method,
                json!({"region":r.region_id,"evidence":loc,"replaces":replace_ids,"candidate_sha256":r.candidate_sha256}),
            );
            let new_span = page.spans.pop().context("No reviewed text was produced")?;
            page.spans.insert(insertion, new_span);
        }
        asset(project, &bytes)?;
        page.review_regions[i].resolution = Some(
            json!({"receipt_digest":receipt_digest,"reviewer":r.reviewer,"method":r.method,"disposition":r.disposition}),
        );
        return Ok(());
    }
    bail!("Unknown OCR region: {}", r.region_id)
}

fn relative_target(base: &str, link: &str) -> Result<String> {
    let link = link.split(['#', '?']).next().unwrap_or("");
    let link = percent_encoding::percent_decode_str(link).decode_utf8()?;
    ensure!(
        !link.is_empty() && !link.starts_with('/') && !link.contains(['\\', ':', '\0']),
        "Unsupported external or absolute resource path"
    );
    let mut parts: Vec<&str> = base.split('/').filter(|p| !p.is_empty()).collect();
    parts.pop();
    for part in link.split('/') {
        match part {
            "" | "." => {}
            ".." => {
                ensure!(parts.pop().is_some(), "Resource escapes the document root")
            }
            v => parts.push(v),
        }
    }
    Ok(parts.join("/"))
}

fn read_member_path(base: &Path, relative: &str) -> Result<Vec<u8>> {
    let root = base.canonicalize()?;
    let file = root.join(relative).canonicalize()?;
    ensure!(
        file.starts_with(root),
        "Local resource escapes document root"
    );
    bounded(fs::File::open(file)?, MAX_ENTRY)
}
