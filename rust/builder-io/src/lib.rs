//! Native book ingestion with durable per-page source evidence.
mod archive;
mod document_order;
mod documents;
mod media;
mod pdf_visual;
mod reading;
mod reimport;
mod text;
use anyhow::{Context, Result, bail, ensure};
use builder_core::{Illustration, ReviewRegion, SourceReference, SourceSpan};
pub use builder_core::{SourceIndex, SourcePage};
use builder_store::{asset, digest, immutable, publish};
use serde::Deserialize;
use serde_json::{Value, json};
use std::{
    collections::{HashMap, HashSet},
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
    attach_picture(page, &key, media_type, size, locator);
    Ok(key)
}

fn attach_picture(
    page: &mut SourcePage,
    key: &str,
    media_type: &str,
    size: (u32, u32),
    locator: Value,
) {
    page.illustrations.push(Illustration {
        id: format!("p{:06}-i{:04}", page.number, page.illustrations.len() + 1),
        asset: key.to_owned(),
        media_type: media_type.into(),
        width: size.0,
        height: size.1,
        locator,
    });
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
        saved_page_reviews: Default::default(),
    };
    let expected = prior.as_ref().map(|(rev, _)| rev.as_str()).unwrap_or("");
    if let Some((_, old)) = &prior
        && old.source_digest == index.source_digest
        && old.format == index.format
    {
        reimport::restore(out, old, &mut index)?;
    }
    publish_index(&dir, &mut index, expected)
}

fn publish_index(dir: &Path, index: &mut SourceIndex, expected: &str) -> Result<()> {
    if index.format == "docx" {
        for page in &mut index.pages {
            document_order::defer_wordless_order(page);
        }
    }
    index.refresh_status();
    publish(dir, index, Some(expected))?;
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
    let mut batch = match serde_json::from_slice(&bytes)? {
        ReceiptFile::Single(r) => vec![r],
        ReceiptFile::Batch(batch) => batch,
    };
    ensure!(!batch.is_empty(), "OCR receipt batch is empty");
    let dir = project.join("sources/extraction");
    let (revision, mut index) = builder_store::current::<SourceIndex>(&dir)?;
    for page in &mut index.pages {
        reimport::retire_superseded_page_reading(page);
    }
    if index.format == "docx" {
        let mut floating_orders = HashSet::new();
        for page in &mut index.pages {
            document_order::restore_deferred_order(page);
            floating_orders.extend(
                page.review_regions
                    .iter()
                    .filter(|region| document_order::floating_word_order(region))
                    .map(|region| region.id.as_str()),
            );
        }
        // Confirm floating order after the image decisions in this same batch.
        batch.sort_by_key(|receipt| {
            receipt.disposition == "verified_text_order"
                && floating_orders.contains(receipt.region_id.as_str())
        });
    }
    let mut changed_pages = HashSet::new();
    let mut region_pages = HashMap::new();
    let mut known_receipts = HashSet::new();
    let mut page_receipts = Vec::new();
    for (page_index, page) in index.pages.iter().enumerate() {
        let mut receipts = Vec::new();
        for region in &page.review_regions {
            ensure!(
                region_pages.insert(region.id.clone(), page_index).is_none(),
                "Duplicate OCR region ID"
            );
            if let Some(key) = region
                .resolution
                .as_ref()
                .and_then(|r| r["receipt_digest"].as_str())
            {
                known_receipts.insert(key.to_owned());
                receipts.push(key.to_owned());
            }
        }
        page_receipts.push(receipts);
    }
    for r in batch {
        if let Some(page) = apply_receipt(project, &mut index, r, &region_pages, &known_receipts)? {
            changed_pages.insert(page);
            for digest in page_receipts[page].drain(..) {
                known_receipts.remove(&digest);
            }
            page_receipts[page] = receipt_digests(&index.pages[page]);
            known_receipts.extend(page_receipts[page].iter().cloned());
        }
    }
    for page in changed_pages {
        document_order::arrange(&mut index.pages[page]);
    }
    publish_index(&dir, &mut index, &revision)
}

fn active_text(span: &SourceSpan) -> bool {
    !span
        .reading_text
        .as_deref()
        .unwrap_or(&span.transcription)
        .trim()
        .is_empty()
}

fn receipt_digests(page: &SourcePage) -> Vec<String> {
    page.review_regions
        .iter()
        .filter_map(|r| {
            Some(
                r.resolution.as_ref()?["receipt_digest"]
                    .as_str()?
                    .to_owned(),
            )
        })
        .collect()
}

fn apply_receipt(
    project: &Path,
    index: &mut SourceIndex,
    r: OcrReceipt,
    region_pages: &HashMap<String, usize>,
    known_receipts: &HashSet<String>,
) -> Result<Option<usize>> {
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
    // An older receipt can name an ordinal superseded by a different kind of region.
    if known_receipts.contains(&receipt_digest) {
        return Ok(None);
    }
    ensure!(
        !r.additional_text || r.disposition == "transcribed" && r.replaces_span_ids.is_empty(),
        "Independent text must be a transcription without replacement targets"
    );
    if let Some(&page_index) = region_pages.get(&r.region_id) {
        let page = &mut index.pages[page_index];
        let i = page
            .review_regions
            .iter()
            .position(|region| region.id == r.region_id)
            .context("OCR region changed during batch")?;
        let reg = &page.review_regions[i];
        ensure!(
            reg.resolution.is_none(),
            "Conflicting receipt for an already reviewed region"
        );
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
        let legacy = reimport::legacy_page_reading(page);
        let legacy_span = |span: &SourceSpan| legacy.is_some_and(|id| span.locator["region"] == id);
        if r.disposition == "covered_by_text_layer" || r.disposition == "verified_text_order" {
            if r.disposition == "verified_text_order"
                && let Some(complete) = document_order::confirm_wordless_order(page, i)
            {
                ensure!(
                    complete,
                    "Classify every drawing before confirming its reading order"
                );
            } else {
                ensure!(
                    page.spans.iter().any(active_text),
                    "Cannot verify an empty text layer"
                );
            }
            if legacy.is_some() && r.disposition == "covered_by_text_layer" {
                ensure!(
                    page.spans.iter().any(|span| active_text(span)
                        && (span.kind != "reviewed_transcription" || legacy_span(span))),
                    "The whole-page reading was superseded. Transcribe this image separately or mark its own visual content."
                );
            }
        }
        if r.disposition == "transcribed" || alternate {
            ensure!(
                !page
                    .spans
                    .iter()
                    .any(|span| active_text(span) && !legacy_span(span))
                    || !ids.is_empty()
                    || r.additional_text,
                "Identify replaced spans or explicitly attest that the OCR adds independent text"
            );
            // A markup receipt can replace another transcription. A new reading of
            // a changed scan must never inherit the old replacement target.
            let span_id = if matches!(index.format.as_str(), "html" | "htm" | "xhtml" | "epub") {
                format!("p{:06}-ocr-{receipt_digest}", page.number)
            } else {
                // A later review may survive reimport after an earlier image changed.
                let mut ordinal = page.spans.len() + 1;
                let mut id = format!("p{:06}-s{ordinal:05}", page.number);
                while valid.contains(id.as_str()) {
                    ordinal += 1;
                    id = format!("p{:06}-s{ordinal:05}", page.number);
                }
                id
            };
            let parts = if candidate
                .as_ref()
                .is_some_and(|c| c.method == "markup_ruby_base")
                && page
                    .image_positions
                    .iter()
                    .any(|p| p.preceding_spans > 0 && p.preceding_spans < replace_ids.len())
            {
                // The base reading is constructed from native slots. Rebuild
                // each exact slot before suppressing native evidence.
                let pieces = replace_ids
                    .iter()
                    .map(|id| {
                        let source = page
                            .spans
                            .iter()
                            .find(|s| &s.id == id)
                            .context("Missing ruby base slot")?;
                        Ok((source.transcription.trim().to_owned(), vec![id.clone()]))
                    })
                    .collect::<Result<Vec<_>>>()?;
                ensure!(
                    pieces
                        .iter()
                        .map(|(text, _)| text.as_str())
                        .collect::<Vec<_>>()
                        .join("\n")
                        == reading,
                    "Ruby reading has ambiguous inline boundaries; review native slots again"
                );
                pieces
            } else {
                vec![(reading.to_owned(), replace_ids.to_vec())]
            };
            for existing in &mut page.spans {
                if ids.contains(existing.id.as_str()) {
                    ensure!(
                        existing.reading_text.is_none(),
                        "Span already has a reviewed replacement"
                    );
                    existing.reading_text = Some(String::new());
                }
            }
            let split = parts.len() > 1;
            for (n, (piece, targets)) in parts.into_iter().enumerate() {
                let insertion = page
                    .spans
                    .iter()
                    .position(|s| targets.contains(&s.id))
                    .unwrap_or(page.spans.len());
                span(
                    page,
                    &piece,
                    "reviewed_transcription",
                    &r.method,
                    json!({"region":r.region_id,"evidence":loc,"replaces":targets,"candidate_sha256":r.candidate_sha256}),
                );
                let mut new_span = page.spans.pop().context("No reviewed text was produced")?;
                new_span.id = if split {
                    format!("{span_id}-part{}", n + 1)
                } else {
                    span_id.clone()
                };
                page.spans.insert(insertion, new_span);
            }
        }
        asset(project, &bytes)?;
        page.review_regions[i].resolution = Some(
            json!({"receipt_digest":receipt_digest,"reviewer":r.reviewer,"method":r.method,"disposition":r.disposition}),
        );
        if r.disposition == "transcribed" {
            reimport::retire_superseded_page_reading(page);
        }
        return Ok(Some(page_index));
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

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn ocr_intent_contract_legacy_replay() -> Result<()> {
        let tmp = tempfile::tempdir()?;
        let path = tmp.path().join("scan.png");
        let book = tmp.path().join("book");
        fs::write(
            &path,
            include_bytes!("../tests/fixtures/reaudit-readable-scan.png"),
        )?;
        import(&path, &book, 1, None)?;
        let dir = book.join("sources/extraction");
        let (parent, mut index) = builder_store::current::<SourceIndex>(&dir)?;
        let page = &mut index.pages[0];
        span(page, "Original", "paragraph", "native", json!({}));
        let original = page.spans[0].id.clone();
        let region = page.review_regions[0].id.clone();
        let receipt = OcrReceipt {
            source_digest: index.source_digest.clone(),
            region_id: region.clone(),
            reviewer: "Editor".into(),
            method: "Visual".into(),
            transcription: Some("Correction".into()),
            disposition: "transcribed".into(),
            replaces_span_ids: vec![original.clone()],
            additional_text: true,
            candidate_sha256: None,
        };
        let bytes = serde_json::to_vec(&receipt)?;
        let key = asset(&book, &bytes)?;
        page.spans[0].reading_text = Some(String::new());
        span(
            page,
            "Correction",
            "reviewed_transcription",
            "Visual",
            json!({"region":region,"replaces":[original]}),
        );
        page.review_regions[0].resolution = Some(json!({"receipt_digest":key,
            "reviewer":"Editor","method":"Visual","disposition":"transcribed"}));
        publish_index(&dir, &mut index, &parent)?;
        let before = builder_store::current::<SourceIndex>(&dir)?.0;
        let file = tmp.path().join("receipt.json");
        fs::write(&file, bytes)?;
        apply_ocr(&book, &file)?;
        assert_eq!(builder_store::current::<SourceIndex>(&dir)?.0, before);
        Ok(())
    }
}
