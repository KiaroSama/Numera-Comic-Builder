use anyhow::Result;
use builder_io::{SourceIndex, apply_ocr, import, inspect};
use serde_json::{Value, json};
use std::{fs, path::Path};
use tempfile::tempdir;

const SCAN: &[u8] = include_bytes!("fixtures/reaudit-readable-scan.png");

fn receipt(book: &Path, source: &str, region: &str, decision: Value) -> Result<()> {
    let mut receipt = decision;
    receipt["source_digest"] = json!(source);
    receipt["region_id"] = json!(region);
    receipt["reviewer"] = json!("Reader");
    receipt["method"] = json!("Visual reading");
    let path = book.join("review.json");
    fs::write(&path, serde_json::to_vec(&receipt)?)?;
    apply_ocr(book, &path)
}

fn seed_legacy_reading(
    root: &Path,
    count: usize,
) -> Result<(std::path::PathBuf, std::path::PathBuf, SourceIndex, String)> {
    let source = root.join("story.html");
    let book = root.join("book");
    fs::write(&source, "<img src='scan.png'>".repeat(count))?;
    fs::write(root.join("scan.png"), SCAN)?;
    import(&source, &book, 1, None)?;
    let dir = book.join("sources/extraction");
    let (revision, mut old) = builder_store::current::<SourceIndex>(&dir)?;
    let page = &mut old.pages[0];
    page.image_positions.clear();
    page.review_regions.truncate(1);
    let region = &mut page.review_regions[0];
    region.id = "p000001-r0001".into();
    region.reason = "No textual narrative in markup".into();
    region.locator = json!({"member":"story.html"});
    builder_store::publish(&dir, &old, Some(&revision))?;
    receipt(
        &book,
        &old.source_digest,
        "p000001-r0001",
        json!({"disposition":"transcribed","transcription":"First. Second."}),
    )?;
    let (legacy_revision, accepted) = builder_store::current::<SourceIndex>(&dir)?;
    import(&source, &book, 1, None)?;
    Ok((source, book, accepted, legacy_revision))
}

#[test]
fn separate_image_transcriptions_retire_the_legacy_words_and_reopen_dependent_coverage()
-> Result<()> {
    let tmp = tempdir()?;
    let (source, book, old, revision) = seed_legacy_reading(tmp.path(), 2)?;
    let dir = book.join("sources/extraction");
    let digest = &old.source_digest;
    let old_region = &old.pages[0].review_regions[0];
    let receipt_digest = old_region.resolution.as_ref().unwrap()["receipt_digest"]
        .as_str()
        .unwrap();
    let old_receipt = book.join("assets/sha256").join(receipt_digest);
    apply_ocr(&book, &old_receipt)?;
    let migrated = inspect(&book)?;
    let page = &migrated.pages[0];
    assert_eq!(page.spans[0].id, old.pages[0].spans[0].id);
    let pending: Vec<_> = page
        .review_regions
        .iter()
        .filter(|r| r.resolution.is_none())
        .collect();
    assert_eq!(pending.len(), 2);
    let covered = json!({"disposition":"covered_by_text_layer"});
    receipt(&book, digest, &pending[0].id, covered.clone())?;
    receipt(
        &book,
        digest,
        &pending[1].id,
        json!({"disposition":"transcribed","transcription":"Second."}),
    )?;
    let partial = inspect(&book)?;
    assert_eq!(partial.pages[0].spans.len(), 1);
    assert_eq!(partial.pages[0].spans[0].transcription, "Second.");
    assert_eq!(partial.extraction_status, "needs_review");
    assert!(partial.pages[0].review_regions[0].resolution.is_none());
    let error = receipt(&book, digest, &pending[0].id, covered).unwrap_err();
    assert!(
        error
            .to_string()
            .contains("Transcribe this image separately")
    );
    receipt(
        &book,
        digest,
        &pending[0].id,
        json!({"disposition":"transcribed","transcription":"First.","additional_text":true}),
    )?;
    let (final_revision, current) = builder_store::current::<SourceIndex>(&dir)?;
    assert_eq!(current.extraction_status, "extracted");
    assert_eq!(
        current.pages[0]
            .spans
            .iter()
            .map(|s| s.transcription.as_str())
            .collect::<Vec<_>>(),
        ["First.", "Second."]
    );
    import(&source, &book, 1, None)?;
    apply_ocr(&book, &old_receipt)?;
    assert_eq!(
        builder_store::current::<SourceIndex>(&dir)?.0,
        final_revision
    );
    let archived: SourceIndex = serde_json::from_slice(&fs::read(
        dir.join("revisions").join(format!("{revision}.json")),
    )?)?;
    assert_eq!(archived.pages[0].spans[0].transcription, "First. Second.");
    assert_eq!(
        serde_json::from_slice::<Value>(&fs::read(&old_receipt)?)?["transcription"],
        "First. Second."
    );

    // A project saved by an intermediate importer may already contain both readings.
    let mut duplicated = current;
    duplicated.pages[0].spans.push(page.spans[0].clone());
    builder_store::publish(&dir, &duplicated, Some(&final_revision))?;
    import(&source, &book, 1, None)?;
    assert_eq!(
        builder_store::current::<SourceIndex>(&dir)?.0,
        final_revision
    );
    Ok(())
}

#[test]
fn a_single_migrated_image_or_confirmed_page_layer_keeps_its_reading() -> Result<()> {
    for count in [1, 2] {
        let tmp = tempdir()?;
        let (source, book, old, _) = seed_legacy_reading(tmp.path(), count)?;
        let page = &inspect(&book)?.pages[0];
        if count == 2 {
            for region in page
                .review_regions
                .iter()
                .filter(|r| r.resolution.is_none())
            {
                receipt(
                    &book,
                    &old.source_digest,
                    &region.id,
                    json!({"disposition":"covered_by_text_layer"}),
                )?;
            }
        }
        let dir = book.join("sources/extraction");
        let (revision, index) = builder_store::current::<SourceIndex>(&dir)?;
        assert_eq!(index.extraction_status, "extracted");
        assert_eq!(index.pages[0].spans.len(), 1);
        assert_eq!(index.pages[0].spans[0].transcription, "First. Second.");
        import(&source, &book, 1, None)?;
        assert_eq!(builder_store::current::<SourceIndex>(&dir)?.0, revision);
    }
    Ok(())
}

#[test]
fn a_legacy_inline_review_survives_splitting_native_text() -> Result<()> {
    let tmp = tempdir()?;
    let source = tmp.path().join("story.html");
    let book = tmp.path().join("book");
    fs::write(
        &source,
        "<p>Open <img src='scan.png'> close.</p><p>Next.</p>",
    )?;
    fs::write(tmp.path().join("scan.png"), SCAN)?;
    import(&source, &book, 1, None)?;
    let dir = book.join("sources/extraction");
    let (revision, mut old) = builder_store::current::<SourceIndex>(&dir)?;
    let page = &mut old.pages[0];
    page.image_positions.clear();
    page.spans.remove(1);
    page.spans[0].transcription = "Open  close.".into();
    page.spans[0].digest = builder_store::digest(b"Open  close.");
    let region = page.review_regions[0].id.clone();
    builder_store::publish(&dir, &old, Some(&revision))?;
    let decision =
        json!({"disposition":"transcribed","transcription":"Look.","additional_text":true});
    receipt(&book, &old.source_digest, &region, decision.clone())?;
    let previous = inspect(&book)?;
    import(&source, &book, 1, None)?;
    receipt(&book, &old.source_digest, &region, decision)?;
    let migrated = inspect(&book)?;
    let page = &migrated.pages[0];
    assert_eq!(
        page.spans
            .iter()
            .map(|s| s.transcription.trim())
            .collect::<Vec<_>>(),
        ["Open", "Look.", "close.", "Next."]
    );
    assert_eq!(page.spans[1].id, previous.pages[0].spans[2].id);
    assert_eq!(
        page.review_regions[0].resolution,
        previous.pages[0].review_regions[0].resolution
    );
    Ok(())
}

#[test]
fn an_explicit_replacement_stays_at_its_native_span() -> Result<()> {
    let tmp = tempdir()?;
    let source = tmp.path().join("story.html");
    let book = tmp.path().join("book");
    fs::write(
        &source,
        "<p>First.</p><img src='scan.png'><p>Second.</p><img src='scan.png'><p>Third.</p>",
    )?;
    fs::write(tmp.path().join("scan.png"), SCAN)?;
    import(&source, &book, 1, None)?;
    let index = inspect(&book)?;
    let page = &index.pages[0];
    receipt(
        &book,
        &index.source_digest,
        &page.review_regions[1].id,
        json!({"disposition":"transcribed","transcription":"Revised first.","replaces_span_ids":[page.spans[0].id]}),
    )?;
    receipt(
        &book,
        &index.source_digest,
        &page.review_regions[0].id,
        json!({"disposition":"transcribed","transcription":"Sign.","additional_text":true}),
    )?;
    import(&source, &book, 1, None)?;
    let read = inspect(&book)?;
    let page = &read.pages[0];
    assert_eq!(page.spans[0].transcription, "Revised first.");
    assert_eq!(page.spans[1].reading_text.as_deref(), Some(""));
    assert_eq!(page.spans[2].transcription, "Sign.");
    assert_eq!(page.spans[3].transcription, "Second.");
    Ok(())
}
