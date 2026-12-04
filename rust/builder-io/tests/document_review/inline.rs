use super::*;

#[test]
fn text_box_scans_follow_the_inline_anchor_and_floating_boxes_require_review() -> Result<()> {
    for (shape, inside, tail, floating) in [
        ("inline", "", "", false),
        ("inline", "Inside ", " end.", false),
        ("anchor", "", "", true),
    ] {
        let tmp = tempdir()?;
        let input = tmp.path().join("box.docx");
        let book = tmp.path().join("book");
        let body = format!(
            r#"<w:p><w:r><w:t>Open </w:t></w:r>
<w:r><w:drawing><wp:{shape}><a:graphic><a:graphicData><w:txbxContent>
<w:p><w:r><w:t>{inside}</w:t></w:r><w:r><w:drawing><wp:inline><a:graphic><a:graphicData>
<pic:pic><pic:blipFill><a:blip r:embed="scan"/></pic:blipFill></pic:pic>
</a:graphicData></a:graphic></wp:inline></w:drawing></w:r><w:r><w:t>{tail}</w:t></w:r></w:p>
</w:txbxContent></a:graphicData></a:graphic></wp:{shape}></w:drawing></w:r>
<w:r><w:t> close.</w:t></w:r></w:p><w:p><w:r><w:t>Next.</w:t></w:r></w:p>"#
        );
        docx(&input, &body, Some(SCAN))?;
        import(&input, &book, 1, None)?;
        let index = inspect(&book)?;
        let page = &index.pages[0];
        assert_eq!(
            page.review_regions
                .iter()
                .any(|r| r.locator["scope"] == "text_reading_order"),
            floating
        );
        let scan = page
            .review_regions
            .iter()
            .find(|r| r.locator["asset"].is_string())
            .unwrap();
        let receipt = tmp.path().join("image.json");
        fs::write(
            &receipt,
            serde_json::to_vec(&json!({
                "source_digest":index.source_digest,"region_id":scan.id,"reviewer":"Reader",
                "method":"Compared with the printed scan","disposition":"transcribed","transcription":"Scan.","additional_text":true
            }))?,
        )?;
        apply_ocr(&book, &receipt)?;
        let dir = book.join("sources/extraction");
        let (revision, reviewed) = builder_store::current::<builder_io::SourceIndex>(&dir)?;
        let spans = &reviewed.pages[0].spans;
        let expected = [
            "Open",
            inside.trim(),
            "Scan.",
            tail.trim(),
            "close.",
            "Next.",
        ];
        assert_eq!(
            spans
                .iter()
                .map(|s| s.transcription.trim())
                .collect::<Vec<_>>(),
            expected
                .into_iter()
                .filter(|text| !text.is_empty())
                .collect::<Vec<_>>()
        );
        assert_eq!(
            spans
                .iter()
                .map(|s| &s.id)
                .collect::<std::collections::HashSet<_>>()
                .len(),
            spans.len()
        );
        assert_eq!(spans[spans.len() - 2].id, "p000001-s00001-part2");
        import(&input, &book, 1, None)?;
        assert_eq!(
            builder_store::current::<builder_io::SourceIndex>(&dir)?.0,
            revision
        );
    }
    Ok(())
}

#[test]
fn ruby_with_images_follows_its_actual_base_spans_in_html_and_epub() -> Result<()> {
    let tmp = tempdir()?;
    let markup = r#"<html xmlns="http://www.w3.org/1999/xhtml"><body><ruby><img src="scan.png"/>漢<rt>かん</rt></ruby><p>Outside <ruby><img src="scan.png"/>京<rt>きょう</rt></ruby></p><p><ruby>東<img src="scan.png"/>京<rt>とうきょう</rt></ruby></p><p><ruby>字<img src="scan.png"/><rt>じ</rt></ruby></p><p>Alone <ruby><img src="scan.png"/><rt>no base</rt></ruby></p></body></html>"#;
    fs::write(tmp.path().join("scan.png"), SCAN)?;
    for format in ["html", "epub"] {
        let input = tmp.path().join(format!("ruby.{format}"));
        let book = tmp.path().join(format!("book-{format}"));
        if format == "html" {
            fs::write(&input, markup)?;
        } else {
            archive(&input, &[
                ("META-INF/container.xml", b"<container><rootfile full-path='book.opf'/></container>"),
                ("book.opf", b"<package><manifest><item id='c' href='chapter.xhtml'/></manifest><spine><itemref idref='c'/></spine></package>"),
                ("chapter.xhtml", markup.as_bytes()),
                ("scan.png", SCAN),
            ])?;
        }
        import(&input, &book, 1, None)?;
        let dir = book.join("sources/extraction");
        let (revision, index) = builder_store::current::<builder_io::SourceIndex>(&dir)?;
        let page = &index.pages[0];
        let spans = &page.spans;
        assert_eq!(
            spans
                .iter()
                .map(|s| s.transcription.trim())
                .collect::<Vec<_>>(),
            ["漢", "Outside", "京", "東", "京", "字", "Alone"]
        );
        assert_eq!(spans[0].locator["ruby"][0]["annotations"], json!(["かん"]));
        assert!(spans[1].locator["ruby"].is_null());
        assert_eq!(
            spans[2].locator["ruby"][0]["annotations"],
            json!(["きょう"])
        );
        let split = &spans[3].locator["ruby"][0];
        assert_eq!(split["base"], "東京");
        assert_eq!(split["base_span_ids"], json!([spans[3].id, spans[4].id]));
        assert_eq!(spans[5].locator["ruby"][0]["annotations"], json!(["じ"]));
        assert!(spans[6].locator["ruby"].is_null());
        let order = page
            .review_regions
            .iter()
            .find(|r| r.locator["markup"] == "ruby")
            .unwrap();
        let unanchored = order.locator["ruby_without_base_text"].as_array().unwrap();
        assert_eq!(unanchored.len(), 1);
        assert_eq!(unanchored[0]["base"], "");
        assert_eq!(unanchored[0]["annotations"], json!(["no base"]));
        import(&input, &book, 1, None)?;
        assert_eq!(
            builder_store::current::<builder_io::SourceIndex>(&dir)?.0,
            revision
        );
    }
    Ok(())
}

#[test]
fn floating_word_images_require_order_only_when_the_part_has_readable_words() -> Result<()> {
    let tmp = tempdir()?;
    let shape = r#"<w:p><w:r><w:drawing><wp:anchor><a:graphic><a:graphicData><w:txbxContent>
<w:p><w:r><w:drawing><wp:inline><a:graphic><a:graphicData><pic:pic><pic:blipFill>
<a:blip r:embed="scan"/></pic:blipFill></pic:pic></a:graphicData></a:graphic></wp:inline></w:drawing></w:r></w:p>
</w:txbxContent></a:graphicData></a:graphic></wp:anchor></w:drawing></w:r></w:p>"#;
    for (case, count, transcribe, legacy_batch) in [
        ("decoration", 1, false, false),
        ("two-decorations", 2, false, false),
        ("real-scan", 1, true, false),
        ("legacy-decoration-batch", 1, false, true),
        ("legacy-scan-batch", 2, true, true),
    ] {
        let input = tmp.path().join(format!("{case}.docx"));
        let book = tmp.path().join(case);
        let file = tmp.path().join("receipt.json");
        docx(&input, &shape.repeat(count), Some(SCAN))?;
        import(&input, &book, 1, None)?;
        let index = inspect(&book)?;
        let page = &index.pages[0];
        assert_eq!(page.review_regions.len(), count);
        let make = |id: &str, disposition: &str| {
            json!({
                "source_digest": index.source_digest, "region_id": id, "reviewer": "Reader",
                "method": "Compared the floating drawings in the original document", "disposition": disposition
            })
        };
        // In earlier files the order region preceded the individual image regions.
        let order_id = "p000001-r0001";
        assert_eq!(page.review_regions[0].id, "p000001-r0002");
        let order = make(order_id, "verified_text_order");
        fs::write(&file, serde_json::to_vec(&order)?)?;
        assert!(apply_ocr(&book, &file).is_err());
        let mut batch = Vec::new();
        for region in &page.review_regions {
            let mut r = make(
                &region.id,
                if transcribe {
                    "transcribed"
                } else {
                    "illustration_only"
                },
            );
            if transcribe {
                r["transcription"] = json!("A reading from the scanned sign.");
                r["additional_text"] = json!(true);
            }
            batch.push(r);
        }
        if transcribe && count == 2 {
            fs::write(&file, serde_json::to_vec(&batch[0])?)?;
            apply_ocr(&book, &file)?;
            fs::write(&file, serde_json::to_vec(&order)?)?;
            assert!(apply_ocr(&book, &file).is_err());
        }
        if legacy_batch {
            batch.insert(0, order.clone());
        }
        fs::write(&file, serde_json::to_vec(&batch)?)?;
        apply_ocr(&book, &file)?;
        let reviewed = inspect(&book)?;
        let pending: Vec<_> = reviewed.pages[0]
            .review_regions
            .iter()
            .filter(|r| r.resolution.is_none())
            .collect();
        if transcribe && !legacy_batch {
            assert_eq!(pending.len(), 1);
            assert_eq!(pending[0].id, order_id);
            assert_eq!(reviewed.extraction_status, "needs_review");
            fs::write(&file, serde_json::to_vec(&order)?)?;
            apply_ocr(&book, &file)?;
        } else {
            assert!(pending.is_empty());
        }
        let dir = book.join("sources/extraction");
        let (revision, completed) = builder_store::current::<builder_io::SourceIndex>(&dir)?;
        assert_eq!(completed.extraction_status, "extracted");
        assert_eq!(
            completed.pages[0].spans.len(),
            if transcribe { count } else { 0 }
        );
        fs::write(&file, serde_json::to_vec(&batch)?)?;
        apply_ocr(&book, &file)?;
        import(&input, &book, 1, None)?;
        assert_eq!(
            builder_store::current::<builder_io::SourceIndex>(&dir)?.0,
            revision
        );
    }
    Ok(())
}
