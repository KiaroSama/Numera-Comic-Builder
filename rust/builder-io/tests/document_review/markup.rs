use super::*;

fn chapter(input: &Path, markup: &str) -> Result<()> {
    if input.extension().unwrap() == "epub" {
        archive(input, &[
            ("META-INF/container.xml", b"<container><rootfile full-path='book.opf'/></container>"),
            ("book.opf", b"<package><manifest><item id='c' href='chapter.xhtml' media-type='application/xhtml+xml'/><item id='i' href='scan.png' media-type='image/png'/></manifest><spine><itemref idref='c'/></spine></package>"),
            ("chapter.xhtml", markup.as_bytes()),
            ("scan.png", SCAN),
        ])?;
    } else {
        fs::write(input, markup)?;
        fs::write(input.with_file_name("scan.png"), SCAN)?;
    }
    Ok(())
}

#[test]
fn static_narrative_respects_hidden_content_ruby_and_block_boundaries() -> Result<()> {
    let markup = r#"<html xmlns="http://www.w3.org/1999/xhtml"><body>
        <div hidden="until-found">Old<img src="scan.png"/><ruby>X<rt>Old</rt></ruby></div>
        <p>One<br hidden="hidden"/><span hidden="false">Old</span><em>!</em><img hidden="" src="gone.png"/></p>
        <dl><dt>Who</dt><dd>Jo</dd><dt>Where</dt><dd>Here</dd></dl>
        <table><tr><th>Day</th><th>Gate</th></tr><tr><td>Sun</td><td>East</td></tr></table>
        <article>First<hr/>Next</article><article aria-hidden="true">Visible</article>
        <p><ruby>京<span hidden="">Old</span><rt>き<span hidden="">Old</span>ょう</rt><rt hidden="">Old</rt><rt><span hidden="">Old</span></rt></ruby></p>
        <svg xmlns="http://www.w3.org/2000/svg"><title>Title</title><desc>Desc</desc>
        <defs><image href="scan.png"/></defs><text>Sign</text></svg></body></html>"#;
    for format in ["html", "epub"] {
        let dir = tempdir()?;
        let input = dir.path().join(format!("chapter.{format}"));
        chapter(&input, markup)?;
        let book = dir.path().join("project");
        import(&input, &book, 1, None)?;
        let index = inspect(&book)?;
        let page = &index.pages[0];
        assert!(page.illustrations.is_empty());
        assert!(page.image_positions.is_empty());
        assert_eq!(page.review_regions.len(), 1);
        assert_eq!(
            page.spans
                .iter()
                .map(|s| s.transcription.trim())
                .collect::<Vec<_>>(),
            [
                "One!", "Who", "Jo", "Where", "Here", "Day", "Gate", "Sun", "East", "First",
                "Next", "Visible", "京", "Sign"
            ]
        );
        let ruby = &page.spans[12].locator["ruby"][0];
        assert_eq!(ruby["base"], "京");
        assert_eq!(ruby["annotations"], json!(["きょう"]));
    }
    Ok(())
}

#[test]
fn linked_svg_review_uses_visible_image_evidence_and_survives_reimport() -> Result<()> {
    let markup = r#"<html xmlns="http://www.w3.org/1999/xhtml"><body><p>Start<img src="scan.png" hidden="hidden"/><svg xmlns="http://www.w3.org/2000/svg" xmlns:xlink="http://www.w3.org/1999/xlink"><image xlink:href=" scan.png "/></svg>End</p></body></html>"#;
    for format in ["html", "epub"] {
        let dir = tempdir()?;
        let input = dir.path().join(format!("chapter.{format}"));
        chapter(&input, markup)?;
        let book = dir.path().join("project");
        import(&input, &book, 1, None)?;
        let index = inspect(&book)?;
        let page = &index.pages[0];
        assert_eq!(page.illustrations.len(), 1);
        assert_eq!(page.review_regions.len(), 1);
        assert_eq!(page.image_positions[0].preceding_spans, 1);
        assert_eq!(page.illustrations[0].locator["asset_member"], "scan.png");
        assert_eq!(
            fs::read(
                book.join("assets/sha256")
                    .join(&page.illustrations[0].asset)
            )?,
            SCAN
        );
        let receipt = dir.path().join("review.json");
        let mut review = json!({"source_digest":index.source_digest,"region_id":"p000001-r0001",
            "reviewer":"Reader","method":"Read the visible scan","disposition":"transcribed",
            "additional_text":true,"transcription":SCAN_TEXT});
        fs::write(&receipt, serde_json::to_vec(&review)?)?;
        assert!(apply_ocr(&book, &receipt).is_err());
        review["region_id"] = json!(page.review_regions[0].id);
        fs::write(&receipt, serde_json::to_vec(&review)?)?;
        apply_ocr(&book, &receipt)?;
        import(&input, &book, 1, None)?;
        apply_ocr(&book, &receipt)?;
        let reviewed = inspect(&book)?;
        assert_eq!(reviewed.extraction_status, "extracted");
        assert_eq!(
            reviewed.pages[0]
                .spans
                .iter()
                .map(|s| s.transcription.as_str())
                .collect::<Vec<_>>(),
            ["Start", SCAN_TEXT, "End"]
        );
    }
    Ok(())
}

#[test]
fn modern_svg_href_wins_and_missing_sources_stay_at_their_reading_positions() -> Result<()> {
    let markup = r#"<html xmlns="http://www.w3.org/1999/xhtml"><body><p>A<svg xmlns="http://www.w3.org/2000/svg" xmlns:xlink="http://www.w3.org/1999/xlink"><image xlink:href="gone.png" href="scan.png"/></svg>B<img srcset="other.png 2x"/>C<svg xmlns="http://www.w3.org/2000/svg"><image/></svg>D<svg xmlns="http://www.w3.org/2000/svg"><use href="shapes.svg"/></svg>E</p></body></html>"#;
    for format in ["html", "epub"] {
        let dir = tempdir()?;
        let input = dir.path().join(format!("chapter.{format}"));
        chapter(&input, markup)?;
        let book = dir.path().join("project");
        import(&input, &book, 1, None)?;
        let index = inspect(&book)?;
        let page = &index.pages[0];
        assert_eq!(page.illustrations.len(), 1);
        assert_eq!(page.review_regions.len(), 4);
        assert_eq!(
            page.image_positions
                .iter()
                .map(|p| p.preceding_spans)
                .collect::<Vec<_>>(),
            [1, 2, 3, 4]
        );
        for pos in &page.image_positions[1..] {
            assert!(
                page.review_regions
                    .iter()
                    .any(|r| r.id == pos.evidence_id && r.reason == "Image resource unavailable")
            );
        }
    }
    Ok(())
}

#[test]
fn accepted_epub_ordinal_migrates_only_with_matching_image_evidence() -> Result<()> {
    for moved in [false, true] {
        let dir = tempdir()?;
        let input = dir.path().join("chapter.epub");
        chapter(
            &input,
            r#"<html xmlns="http://www.w3.org/1999/xhtml"><body><p>Start<img src="scan.png"/>End</p></body></html>"#,
        )?;
        let book = dir.path().join("project");
        import(&input, &book, 1, None)?;
        let path = book.join("sources/extraction");
        let (revision, mut old) = builder_store::current::<builder_io::SourceIndex>(&path)?;
        let page = &mut old.pages[0];
        page.review_regions[0].id = "p000001-r0001".into();
        if moved {
            page.illustrations[0].locator["element"] = json!(42);
            page.review_regions[0].locator["source"]["element"] = json!(42);
        }
        builder_store::publish(&path, &old, Some(&revision))?;
        let receipt = dir.path().join("old.json");
        fs::write(
            &receipt,
            serde_json::to_vec(&json!({
                "source_digest":old.source_digest,"region_id":"p000001-r0001","reviewer":"Reader",
                "method":"Read the original scan","disposition":"transcribed","additional_text":true,"transcription":SCAN_TEXT
            }))?,
        )?;
        apply_ocr(&book, &receipt)?;
        import(&input, &book, 1, None)?;
        let current = inspect(&book)?;
        let page = &current.pages[0];
        assert_ne!(page.review_regions[0].id, "p000001-r0001");
        assert_eq!(page.review_regions[0].resolution.is_some(), !moved);
        assert_eq!(
            page.spans.iter().any(|s| s.transcription == SCAN_TEXT),
            !moved
        );
        assert_eq!(apply_ocr(&book, &receipt).is_err(), moved);
    }
    Ok(())
}

#[test]
fn a_legacy_replacement_cannot_hide_a_new_passage_at_the_same_ordinal() -> Result<()> {
    for reflow in [false, true] {
        let dir = tempdir()?;
        let input = dir.path().join("chapter.html");
        chapter(
            &input,
            "<dl><dt>A</dt><dd>B</dd></dl><p>C</p><img src='scan.png'>",
        )?;
        let book = dir.path().join("book");
        import(&input, &book, 1, None)?;
        let path = book.join("sources/extraction");
        let (revision, mut old) = builder_store::current::<builder_io::SourceIndex>(&path)?;
        let page = &mut old.pages[0];
        assert_eq!(
            page.spans
                .iter()
                .map(|s| s.transcription.as_str())
                .collect::<Vec<_>>(),
            ["A", "B", "C"]
        );
        // Recreate the previous standalone HTML ID, which covered the image alone.
        let region = &mut page.review_regions[0];
        let key = builder_store::digest(&serde_json::to_vec(&(
            &region.reason,
            &region.locator,
            None::<&str>,
        ))?);
        region.id = format!("p000001-r0001-{key}");
        if reflow {
            page.spans.remove(1);
            page.spans[0].transcription = "AB".into();
            page.spans[0].digest = builder_store::digest(b"AB");
            page.spans[1].id = "p000001-s00002".into();
            page.image_positions[0].preceding_spans = 2;
        }
        let receipt = dir.path().join("review.json");
        fs::write(
            &receipt,
            serde_json::to_vec(&json!({
                "source_digest":old.source_digest,"region_id":region.id,"reviewer":"Reader",
                "method":"Compared the corrected caption","disposition":"transcribed",
                "transcription":"Corrected C","replaces_span_ids":[page.spans.last().unwrap().id]
            }))?,
        )?;
        builder_store::publish(&path, &old, Some(&revision))?;
        apply_ocr(&book, &receipt)?;
        import(&input, &book, 1, None)?;
        let (before, current) = builder_store::current::<builder_io::SourceIndex>(&path)?;
        let page = &current.pages[0];
        assert_eq!(page.review_regions[0].resolution.is_some(), !reflow);
        assert_eq!(apply_ocr(&book, &receipt).is_err(), reflow);
        assert_eq!(
            before,
            builder_store::current::<builder_io::SourceIndex>(&path)?.0
        );
        let native = page
            .spans
            .iter()
            .filter(|s| s.kind != "reviewed_transcription")
            .collect::<Vec<_>>();
        assert_eq!(native[1].transcription, "B");
        assert!(native[1].reading_text.is_none());
        assert_eq!(native[2].transcription, "C");
        assert_eq!(native[2].reading_text.is_none(), reflow);
    }
    Ok(())
}

#[test]
fn an_old_replacement_cannot_suppress_a_new_image_transcription() -> Result<()> {
    let dir = tempdir()?;
    let input = dir.path().join("chapter.html");
    let book = dir.path().join("book");
    let path = book.join("sources/extraction");
    let first = dir.path().join("first.png");
    fs::write(&first, SCAN)?;
    chapter(&input, "<img src='first.png'><img src='scan.png'>")?;
    import(&input, &book, 1, None)?;
    let old = inspect(&book)?;
    let receipt = dir.path().join("review.json");
    let apply = |decision: &serde_json::Value| -> Result<()> {
        fs::write(&receipt, serde_json::to_vec(decision)?)?;
        apply_ocr(&book, &receipt)
    };
    let mut reading = json!({
        "source_digest":old.source_digest,"region_id":old.pages[0].review_regions[0].id,
        "reviewer":"Reader","method":"Visual reading","disposition":"transcribed",
        "transcription":"First sign"
    });
    apply(&reading)?;
    let original_id = inspect(&book)?.pages[0].spans[0].id.clone();
    let mut correction = json!({
        "source_digest":old.source_digest,"region_id":old.pages[0].review_regions[1].id,
        "reviewer":"Reader","method":"Compare signs","disposition":"transcribed",
        "transcription":"Corrected sign","replaces_span_ids":[original_id]
    });
    apply(&correction)?;
    import(&input, &book, 1, None)?;
    let (revision, accepted) = builder_store::current::<builder_io::SourceIndex>(&path)?;
    assert_eq!(accepted.pages[0].spans[1].reading_text.as_deref(), Some(""));
    apply(&correction)?;
    assert_eq!(
        revision,
        builder_store::current::<builder_io::SourceIndex>(&path)?.0
    );

    image::GrayImage::from_pixel(8, 8, image::Luma([64])).save(&first)?;
    import(&input, &book, 1, None)?;
    let changed = inspect(&book)?;
    assert!(changed.pages[0].spans.is_empty());
    reading["region_id"] = json!(changed.pages[0].review_regions[0].id);
    reading["transcription"] = json!("New sign");
    apply(&reading)?;
    let (before, current) = builder_store::current::<builder_io::SourceIndex>(&path)?;
    let span = &current.pages[0].spans[0];
    assert!(apply(&correction).is_err());
    let (after, preserved) = builder_store::current::<builder_io::SourceIndex>(&path)?;
    assert_eq!(before, after);
    assert_eq!(preserved.pages[0].spans[0].transcription, "New sign");
    assert!(preserved.pages[0].spans[0].reading_text.is_none());
    assert_ne!(span.id, original_id);
    correction["region_id"] = json!(current.pages[0].review_regions[1].id);
    correction["replaces_span_ids"] = json!([span.id]);
    correction["transcription"] = json!("Updated correction");
    apply(&correction)?;
    let reviewed = inspect(&book)?;
    assert_eq!(
        reviewed.pages[0].spans[0].transcription,
        "Updated correction"
    );
    assert_eq!(reviewed.pages[0].spans[1].reading_text.as_deref(), Some(""));
    Ok(())
}

#[test]
fn upgrading_html_keeps_an_independent_review_when_another_image_changes() -> Result<()> {
    let dir = tempdir()?;
    let input = dir.path().join("chapter.html");
    let book = dir.path().join("book");
    let path = book.join("sources/extraction");
    let first = dir.path().join("first.png");
    fs::write(&first, SCAN)?;
    chapter(
        &input,
        "<p>Signs</p><img src='first.png'><img src='scan.png'>",
    )?;
    import(&input, &book, 1, None)?;
    let (revision, mut old) = builder_store::current::<builder_io::SourceIndex>(&path)?;
    let mut decisions = Vec::new();
    for (i, region) in old.pages[0].review_regions.iter_mut().enumerate() {
        let key = builder_store::digest(&serde_json::to_vec(&(
            &region.reason,
            &region.locator,
            None::<&str>,
        ))?);
        region.id = format!("p000001-r{:04}-{key}", i + 1);
        decisions.push(json!({
            "source_digest":old.source_digest,"region_id":region.id,
            "reviewer":"Reader","method":"Visual reading","disposition":"transcribed",
            "transcription":format!("Sign {i}"),"additional_text":true
        }));
    }
    builder_store::publish(&path, &old, Some(&revision))?;
    let receipt = dir.path().join("review.json");
    fs::write(&receipt, serde_json::to_vec(&decisions)?)?;
    apply_ocr(&book, &receipt)?;
    let accepted = inspect(&book)?;
    image::GrayImage::from_pixel(8, 8, image::Luma([64])).save(&first)?;
    import(&input, &book, 1, None)?;
    let (before, current) = builder_store::current::<builder_io::SourceIndex>(&path)?;
    let page = &current.pages[0];
    assert!(page.review_regions[0].resolution.is_none());
    assert!(page.review_regions[1].resolution.is_some());
    assert_eq!(page.spans.len(), 2);
    assert_eq!(page.spans[1].transcription, "Sign 1");
    assert_eq!(page.spans[1].id, accepted.pages[0].spans[2].id);
    fs::write(&receipt, serde_json::to_vec(&decisions[1])?)?;
    apply_ocr(&book, &receipt)?;
    fs::write(&receipt, serde_json::to_vec(&decisions[0])?)?;
    assert!(apply_ocr(&book, &receipt).is_err());
    assert_eq!(
        before,
        builder_store::current::<builder_io::SourceIndex>(&path)?.0
    );
    Ok(())
}

#[test]
fn explicit_empty_ruby_slots_stay_aligned_with_their_bases() -> Result<()> {
    let markup = r#"<html xmlns="http://www.w3.org/1999/xhtml"><body>
        <p><ruby><rb>漢</rb><rb>字</rb><rp></rp><rt></rt><rt>じ</rt><rp>)</rp></ruby></p>
        <p><ruby>京<rt><span hidden="">Old</span></rt><rp><span hidden="">(</span></rp></ruby></p>
    </body></html>"#;
    for format in ["html", "epub"] {
        let dir = tempdir()?;
        let input = dir.path().join(format!("chapter.{format}"));
        let book = dir.path().join("book");
        chapter(&input, markup)?;
        import(&input, &book, 1, None)?;
        let index = inspect(&book)?;
        let spans = &index.pages[0].spans;
        let ruby = &spans[0].locator["ruby"][0];
        assert_eq!(ruby["base"], "漢字");
        assert_eq!(ruby["annotations"], json!(["", "じ"]));
        assert_eq!(ruby["fallback"], json!(["", ")"]));
        assert_eq!(spans[1].transcription.trim(), "京");
        assert!(spans[1].locator["ruby"].is_null());
    }
    Ok(())
}

#[test]
fn changing_an_epub_image_invalidates_reviews_of_the_package() -> Result<()> {
    let dir = tempdir()?;
    let input = dir.path().join("chapter.epub");
    let book = dir.path().join("book");
    let receipt = dir.path().join("review.json");
    let write_package = |extra: &[u8]| {
        archive(&input, &[
            ("META-INF/container.xml", b"<container><rootfile full-path='book.opf'/></container>"),
            ("book.opf", b"<package><manifest><item id='c' href='chapter.xhtml' media-type='application/xhtml+xml'/><item id='i' href='scan.png' media-type='image/png'/><item id='j' href='extra.png' media-type='image/png'/></manifest><spine><itemref idref='c'/></spine></package>"),
            ("chapter.xhtml", b"<html xmlns='http://www.w3.org/1999/xhtml'><body><p><img src='scan.png'/><img src='extra.png'/></p></body></html>"),
            ("scan.png", SCAN),
            ("extra.png", extra),
        ])
    };
    write_package(SCAN)?;
    import(&input, &book, 1, None)?;
    let index = inspect(&book)?;
    let decision = json!({
        "source_digest":index.source_digest,"region_id":index.pages[0].review_regions[0].id,
        "reviewer":"Reader","method":"Visual reading","disposition":"transcribed",
        "transcription":SCAN_TEXT
    });
    fs::write(&receipt, serde_json::to_vec(&decision)?)?;
    apply_ocr(&book, &receipt)?;
    import(&input, &book, 1, None)?;
    assert_eq!(inspect(&book)?.pages[0].spans[0].transcription, SCAN_TEXT);
    let other = dir.path().join("other.png");
    image::GrayImage::from_pixel(8, 8, image::Luma([64])).save(&other)?;
    write_package(&fs::read(other)?)?;
    import(&input, &book, 1, None)?;
    let changed = inspect(&book)?;
    assert_ne!(changed.source_digest, index.source_digest);
    assert_eq!(
        changed.pages[0].illustrations[0].asset,
        index.pages[0].illustrations[0].asset
    );
    assert!(changed.pages[0].review_regions[0].resolution.is_none());
    assert!(changed.pages[0].spans.is_empty());
    assert!(apply_ocr(&book, &receipt).is_err());
    Ok(())
}
