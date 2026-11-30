use anyhow::Result;
use builder_io::{apply_ocr, import, inspect};
use serde_json::json;
use std::fs;
use tempfile::tempdir;

#[test]
fn positioned_persian_words_need_review_and_preserve_digits_and_raw_evidence() -> Result<()> {
    let dir = tempdir()?;
    let pdf = dir.path().join("original.pdf");
    let project = dir.path().join("book");
    // This original two-line fixture paints individually positioned words out of reading order.
    fs::write(
        &pdf,
        include_bytes!("fixtures/persian-segmented.pdf.fixture"),
    )?;
    import(&pdf, &project, 1, None)?;
    let index = inspect(&project)?;
    let page = &index.pages[0];
    assert_eq!(page.extraction_status, "needs_review");
    let expected = "سارا ۱۲ کتاب دید.\nدو کتاب آبی بود.";
    let candidate = page
        .reading_candidates
        .iter()
        .find(|candidate| candidate.method == "horizontal_arabic_glyph_positions")
        .expect("a horizontal Persian reading candidate");
    assert_eq!(candidate.text, expected);
    assert!(
        page.reading_candidates
            .iter()
            .any(|c| c.method == "pdf_oxide_reader_assembly")
    );
    assert!(
        page.spans
            .iter()
            .all(|s| s.locator["rect"].is_array() && s.reading_text.is_none())
    );
    let region = page
        .review_regions
        .iter()
        .find(|r| r.locator["scope"] == "text_reading_order")
        .expect("unresolved reading order");
    let receipt = dir.path().join("review.json");
    let mut data = json!({
        "source_digest": index.source_digest, "region_id": region.id,
        "reviewer":"Fixture editor", "method":"compared both lines with original lettering",
        "disposition":"reviewed_candidate", "candidate_sha256":"stale"
    });
    fs::write(&receipt, serde_json::to_vec(&data)?)?;
    assert!(apply_ocr(&project, &receipt).is_err());
    assert_eq!(
        inspect(&project)?.pages[0].extraction_status,
        "needs_review"
    );
    data["candidate_sha256"] = json!(candidate.sha256);
    fs::write(&receipt, serde_json::to_vec(&data)?)?;
    apply_ocr(&project, &receipt)?;
    apply_ocr(&project, &receipt)?;
    import(&pdf, &project, 1, None)?;
    let reviewed = inspect(&project)?;
    let result = &reviewed.pages[0];
    assert_eq!(result.extraction_status, "extracted");
    let readings: Vec<_> = result
        .spans
        .iter()
        .map(|s| s.reading_text.as_deref().unwrap_or(&s.transcription))
        .filter(|s| !s.is_empty())
        .collect();
    assert_eq!(readings, [expected]);
    assert!(page.spans.iter().all(
        |before| result.spans.iter().any(|after| after.id == before.id
            && after.digest == before.digest
            && after.transcription == before.transcription
            && after.locator == before.locator)
    ));
    Ok(())
}
