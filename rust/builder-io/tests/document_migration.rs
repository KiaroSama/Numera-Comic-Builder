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

#[test]
fn an_accepted_legacy_page_review_keeps_its_words_without_clearing_two_images() -> Result<()> {
    let tmp = tempdir()?;
    let source = tmp.path().join("story.html");
    let book = tmp.path().join("book");
    fs::write(&source, "<img src='scan.png'><img src='scan.png'>")?;
    fs::write(tmp.path().join("scan.png"), SCAN)?;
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
    let decision = json!({"disposition":"transcribed","transcription":"The whole page."});
    receipt(&book, &old.source_digest, "p000001-r0001", decision.clone())?;
    let previous = inspect(&book)?;
    import(&source, &book, 1, None)?;
    receipt(&book, &old.source_digest, "p000001-r0001", decision)?;
    let migrated = inspect(&book)?;
    let page = &migrated.pages[0];
    assert_eq!(page.spans.len(), 1);
    assert_eq!(page.spans[0].id, previous.pages[0].spans[0].id);
    assert_eq!(page.spans[0].transcription, "The whole page.");
    assert_eq!(
        page.review_regions
            .iter()
            .filter(|r| r.resolution.is_none())
            .count(),
        2
    );
    assert_eq!(migrated.extraction_status, "needs_review");
    import(&source, &book, 1, None)?;
    assert_eq!(
        serde_json::to_value(inspect(&book)?)?,
        serde_json::to_value(migrated)?
    );
    let checked = inspect(&book)?;
    let occurrence = &checked.pages[0].review_regions[0];
    assert_ne!(occurrence.id, "p000001-r0001");
    receipt(
        &book,
        &checked.source_digest,
        &occurrence.id,
        json!({"disposition":"covered_by_text_layer"}),
    )?;
    assert_eq!(
        inspect(&book)?.pages[0]
            .review_regions
            .iter()
            .filter(|r| r.resolution.is_none())
            .count(),
        1
    );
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
