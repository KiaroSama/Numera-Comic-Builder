use anyhow::Result;
use builder_io::{SourceIndex, apply_ocr, import, inspect};
use serde_json::{Value, json};
use std::{fs, io::Write, path::Path};
use tempfile::tempdir;
use zip::{ZipWriter, write::SimpleFileOptions};

const SCAN: &[u8] = include_bytes!("fixtures/reaudit-readable-scan.png");

fn archive(path: &Path, entries: &[(&str, &[u8])]) -> Result<()> {
    let mut writer = ZipWriter::new(fs::File::create(path)?);
    for (name, data) in entries {
        writer.start_file(*name, SimpleFileOptions::default())?;
        writer.write_all(data)?;
    }
    writer.finish()?;
    Ok(())
}

fn reading(index: &SourceIndex) -> Vec<&str> {
    index.pages[0]
        .spans
        .iter()
        .map(|span| {
            span.reading_text
                .as_deref()
                .unwrap_or(&span.transcription)
                .trim()
        })
        .filter(|text| !text.is_empty())
        .collect()
}

fn receipt(index: &SourceIndex, region: &str, text: &str) -> Value {
    json!({"source_digest":index.source_digest,"region_id":region,"reviewer":"Editor",
          "method":"Visual comparison","disposition":"transcribed","additional_text":true,
          "transcription":text})
}

#[test]
fn ocr_intent_contract() -> Result<()> {
    let tmp = tempdir()?;
    let input = tmp.path().join("source.html");
    let book = tmp.path().join("book");
    let decision = tmp.path().join("decision.json");
    fs::write(tmp.path().join("scan.png"), SCAN)?;
    fs::write(
        &input,
        "<p>Native</p><img src='scan.png'><img src='scan.png'>",
    )?;
    import(&input, &book, 1, None)?;
    let index = inspect(&book)?;
    let page = &index.pages[0];
    let mut invalid = receipt(&index, &page.review_regions[0].id, "Correction");
    invalid["replaces_span_ids"] = json!([page.spans[0].id]);
    let valid = receipt(&index, &page.review_regions[1].id, "Independent");
    let dir = book.join("sources/extraction");
    let old = builder_store::current::<SourceIndex>(&dir)?.0;
    for value in [invalid.clone(), json!([valid, invalid])] {
        fs::write(&decision, serde_json::to_vec(&value)?)?;
        assert!(apply_ocr(&book, &decision).is_err());
        assert_eq!(builder_store::current::<SourceIndex>(&dir)?.0, old);
        assert_eq!(reading(&inspect(&book)?), ["Native"]);
    }
    Ok(())
}

#[test]
fn ruby_inline_order_contract() -> Result<()> {
    let tmp = tempdir()?;
    let input = tmp.path().join("source.html");
    let decision = tmp.path().join("decision.json");
    fs::write(tmp.path().join("scan.png"), SCAN)?;
    fs::write(
        &input,
        "<p><ruby>A<rt>reading</rt></ruby><img src='scan.png'>B</p>",
    )?;
    for reverse in [false, true] {
        let book = tmp.path().join(format!("book-{reverse}"));
        import(&input, &book, 1, None)?;
        let index = inspect(&book)?;
        let page = &index.pages[0];
        let ruby = page
            .review_regions
            .iter()
            .find(|r| r.locator["markup"] == "ruby")
            .unwrap();
        let image = page
            .review_regions
            .iter()
            .find(|r| r.locator["asset"].is_string())
            .unwrap();
        let mut decisions = [
            json!({"source_digest":index.source_digest,"region_id":ruby.id,"reviewer":"Editor",
                   "method":"Visual comparison","disposition":"reviewed_candidate",
                   "candidate_sha256":page.reading_candidates[0].sha256}),
            receipt(&index, &image.id, "X"),
        ];
        if reverse {
            decisions.reverse();
        }
        for item in decisions {
            fs::write(&decision, serde_json::to_vec(&item)?)?;
            apply_ocr(&book, &decision)?;
        }
        assert_eq!(reading(&inspect(&book)?), ["A", "X", "B"]);
        import(&input, &book, 1, None)?;
        assert_eq!(reading(&inspect(&book)?), ["A", "X", "B"]);
        if !reverse {
            // Simulate the old importer: a single combined replacement whose
            // meaning around the image cannot be read from its placement.
            let dir = book.join("sources/extraction");
            let (revision, mut old) = builder_store::current::<SourceIndex>(&dir)?;
            let page = &mut old.pages[0];
            let ruby = page
                .review_regions
                .iter()
                .find(|r| r.locator["markup"] == "ruby")
                .unwrap()
                .id
                .clone();
            let mut combined = page
                .spans
                .iter()
                .find(|s| s.locator["region"] == ruby)
                .unwrap()
                .clone();
            combined.transcription = page.reading_candidates[0].text.clone();
            combined.digest = builder_store::digest(combined.transcription.as_bytes());
            combined.locator["replaces"] = json!(page.reading_candidates[0].source_span_ids);
            combined.id = combined.id.trim_end_matches("-part1").to_owned();
            page.spans.retain(|s| s.locator["region"] != ruby);
            page.spans.insert(0, combined);
            builder_store::publish(&dir, &old, Some(&revision))?;
            import(&input, &book, 1, None)?;
            let fresh = inspect(&book)?;
            assert_eq!(reading(&fresh), ["A", "X", "B"]);
            assert!(
                fresh.pages[0]
                    .review_regions
                    .iter()
                    .find(|r| r.id == ruby)
                    .unwrap()
                    .resolution
                    .is_none()
            );
        }
    }
    Ok(())
}

#[test]
fn drawing_review_contract() -> Result<()> {
    let tmp = tempdir()?;
    let input = tmp.path().join("source.html");
    let book = tmp.path().join("book");
    fs::write(tmp.path().join("scan.png"), SCAN)?;
    fs::write(
        &input,
        "<p>A<svg><defs><path d='M0 0'/></defs><path d='M1 1 L5 5'/></svg>B<object type='image/png' data='scan.png'><img src='scan.png'></object>C</p>",
    )?;
    import(&input, &book, 1, None)?;
    let index = inspect(&book)?;
    assert_eq!(index.pages[0].image_positions.len(), 2);
    assert_eq!(index.pages[0].review_regions.len(), 2);
    assert_eq!(reading(&index), ["A", "B", "C"]);
    Ok(())
}

#[test]
fn epub_inventory_contract() -> Result<()> {
    let tmp = tempdir()?;
    let input = tmp.path().join("source.epub");
    let book = tmp.path().join("book");
    archive(&input, &[
        ("META-INF/container.xml", b"<container><rootfile full-path='book.opf'/></container>"),
        ("book.opf", b"<package><metadata><meta name='cover' content='cover'/></metadata><manifest><item id=' cover ' href=' pixels ' media-type=' IMAGE/PNG ; charset=x'/></manifest><spine><itemref idref='cover'/></spine></package>"),
        ("pixels", SCAN),
    ])?;
    import(&input, &book, 1, None)?;
    let index = inspect(&book)?;
    assert_eq!(index.pages[0].illustrations.len(), 1);
    assert_eq!(index.reference_inventory.len(), 1);
    assert_eq!(
        index.reference_inventory[0].asset.as_deref(),
        Some(index.pages[0].illustrations[0].asset.as_str())
    );
    assert_eq!(
        index.reference_inventory[0].locators[0]["role"],
        "epub_cover"
    );
    Ok(())
}

#[test]
fn xhtml_fallback_contract() -> Result<()> {
    let tmp = tempdir()?;
    let input = tmp.path().join("source.xhtml");
    let book = tmp.path().join("book");
    fs::write(&input, "<html><body>Before<script/>Sentinel</body>")?;
    import(&input, &book, 1, None)?;
    let index = inspect(&book)?;
    assert!(
        reading(&index).iter().any(|s| s.contains("Sentinel"))
            || index.pages[0]
                .review_regions
                .iter()
                .any(|r| r.resolution.is_none())
    );
    Ok(())
}

#[test]
fn reference_decode_contract() -> Result<()> {
    let tmp = tempdir()?;
    let input = tmp.path().join("source.html");
    let book = tmp.path().join("book");
    // Complete PNG header with an incomplete pixel stream. Prove the header
    // actually creates a decoder while a pixel read is rejected.
    let broken = (41..SCAN.len())
        .map(|end| &SCAN[..end])
        .find(|bytes| {
            image::ImageReader::new(std::io::Cursor::new(bytes))
                .with_guessed_format()
                .ok()
                .and_then(|reader| reader.into_decoder().ok())
                .is_some()
                && image::load_from_memory(bytes).is_err()
        })
        .ok_or_else(|| anyhow::anyhow!("Missing header-only fixture"))?;
    fs::write(tmp.path().join("scan.png"), broken)?;
    fs::write(&input, "<p>Native</p><img src='scan.png'>")?;
    import(&input, &book, 1, None)?;
    let index = inspect(&book)?;
    assert!(index.pages[0].illustrations.is_empty());
    let region = &index.pages[0].review_regions[0];
    assert!(region.locator["asset"].is_string());
    let epub = tmp.path().join("source.epub");
    let other = tmp.path().join("archive-book");
    archive(&epub, &[
        ("META-INF/container.xml",b"<container><rootfile full-path='book.opf'/></container>"),
        ("book.opf", b"<package><manifest><item id='p' href='text.xhtml'/><item id='i' href='scan.png' media-type='image/png'/></manifest><spine><itemref idref='p'/></spine></package>"),
        ("text.xhtml",b"<p>Narrative</p>"),
        ("scan.png",broken),
    ])?;
    import(&epub, &other, 1, None)?;
    let index = inspect(&other)?;
    let reference = &index.reference_inventory[0];
    assert!(reference.width.is_some() && reference.height.is_some());
    assert!(
        reference
            .review_required
            .as_deref()
            .is_some_and(|r| r.contains("header"))
    );
    assert_eq!(
        reference.asset.as_deref(),
        Some(builder_store::digest(broken).as_str())
    );
    Ok(())
}

#[test]
fn ocr_batches_contract() -> Result<()> {
    let tmp = tempdir()?;
    let input = tmp.path().join("source.html");
    let sequential = tmp.path().join("sequential");
    let batch = tmp.path().join("batch");
    let path = tmp.path().join("receipt.json");
    fs::write(tmp.path().join("scan.png"), SCAN)?;
    fs::write(&input, "<p>A<img src='scan.png'>B<img src='scan.png'>C</p>")?;
    for book in [&sequential, &batch] {
        import(&input, book, 1, None)?;
    }
    let index = inspect(&sequential)?;
    let page = &index.pages[0];
    let first = receipt(&index, &page.review_regions[0].id, "X");
    let second = receipt(&index, &page.review_regions[1].id, "Y");
    let decisions = [first.clone(), second, first];
    for item in &decisions {
        fs::write(&path, serde_json::to_vec(item)?)?;
        apply_ocr(&sequential, &path)?;
    }
    fs::write(&path, serde_json::to_vec(&decisions)?)?;
    apply_ocr(&batch, &path)?;
    let a = inspect(&sequential)?;
    let b = inspect(&batch)?;
    assert_eq!(reading(&a), ["A", "X", "B", "Y", "C"]);
    assert_eq!(serde_json::to_value(a)?, serde_json::to_value(b)?);
    Ok(())
}

#[test]
fn word_hyphens_contract() -> Result<()> {
    let tmp = tempdir()?;
    let input = tmp.path().join("source.docx");
    let book = tmp.path().join("book");
    archive(&input, &[("word/document.xml", br#"<w:document xmlns:w="http://schemas.openxmlformats.org/wordprocessingml/2006/main"><w:body><w:p>
      <w:r><w:t>Non</w:t></w:r><w:r><w:noBreakHyphen/></w:r><w:r><w:t>breaking</w:t></w:r>
      <w:r><w:rPr><w:vanish/></w:rPr><w:noBreakHyphen/></w:r>
      <w:del><w:r><w:softHyphen/></w:r></w:del>
      <w:r><w:softHyphen/></w:r><w:r><w:t>word</w:t></w:r></w:p></w:body></w:document>"#)])?;
    import(&input, &book, 1, None)?;
    assert_eq!(
        reading(&inspect(&book)?),
        ["Non\u{2011}breaking\u{00ad}word"]
    );
    Ok(())
}
