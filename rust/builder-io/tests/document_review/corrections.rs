use super::*;
use serde_json::Value;

fn apply(book: &Path, review: &Value) -> Result<()> {
    let receipt = book.join("correction.json");
    fs::write(&receipt, serde_json::to_vec(review)?)?;
    apply_ocr(book, &receipt)
}

fn visible(page: &builder_io::SourcePage) -> Vec<&str> {
    page.spans
        .iter()
        .map(|s| s.reading_text.as_deref().unwrap_or(&s.transcription))
        .filter(|s| !s.is_empty())
        .collect()
}

fn revised_chapter(
    root: &Path,
    sibling_first: bool,
) -> Result<(std::path::PathBuf, std::path::PathBuf, Vec<Value>)> {
    let source = root.join("chapter.html");
    let book = root.join("book");
    let sibling = "<img src='sibling.png'>";
    // The final correction appears before its targets in the source.
    let signs = "<img src='final.png'><img src='middle.png'><img src='first.png'>";
    let body = if sibling_first {
        format!("{sibling}{signs}")
    } else {
        format!("{signs}{sibling}")
    };
    fs::write(&source, format!("<p>Start{body}End</p>"))?;
    for file in ["first.png", "middle.png", "final.png", "sibling.png"] {
        fs::write(root.join(file), SCAN)?;
    }
    import(&source, &book, 1, None)?;
    let index = inspect(&book)?;
    let mut receipts = Vec::new();
    let mut previous = None;
    for (name, text) in [
        ("first.png", "Old"),
        ("middle.png", "Revision"),
        ("final.png", "Final"),
    ] {
        let region = index.pages[0]
            .review_regions
            .iter()
            .find(|r| r.locator["source"]["asset_member"] == name)
            .unwrap();
        let mut decision = json!({
            "source_digest":index.source_digest,"region_id":region.id,"reviewer":"Reader",
            "method":"Compare captions","disposition":"transcribed","transcription":text
        });
        if let Some(id) = previous {
            decision["replaces_span_ids"] = json!([id]);
        } else {
            decision["additional_text"] = json!(true);
        }
        apply(&book, &decision)?;
        let updated = inspect(&book)?;
        previous = Some(
            updated.pages[0]
                .spans
                .iter()
                .find(|s| s.transcription == text)
                .unwrap()
                .id
                .clone(),
        );
        receipts.push(decision);
    }
    assert_eq!(
        visible(&inspect(&book)?.pages[0]),
        ["Start", "Final", "End"]
    );
    Ok((source, book, receipts))
}

#[test]
fn an_unrelated_scan_change_keeps_every_link_in_a_correction_chain() -> Result<()> {
    for removed in [false, true] {
        let d = tempdir()?;
        let (source, book, receipts) = revised_chapter(d.path(), removed)?;
        let sibling = d.path().join("sibling.png");
        if removed {
            fs::remove_file(&sibling)?;
        } else {
            image::GrayImage::from_pixel(12, 10, image::Luma([77])).save(&sibling)?;
        }
        import(&source, &book, 1, None)?;
        let history = book.join("sources/extraction");
        let (revision, index) = builder_store::current::<builder_io::SourceIndex>(&history)?;
        let page = &index.pages[0];
        assert_eq!(visible(page), ["Start", "Final", "End"]);
        assert_eq!(
            page.review_regions
                .iter()
                .filter(|r| r.resolution.is_some())
                .count(),
            3
        );
        assert_eq!(
            page.spans
                .iter()
                .filter(|s| s.reading_text.as_deref() == Some(""))
                .count(),
            2
        );
        for receipt in &receipts {
            apply(&book, receipt)?;
        }
        import(&source, &book, 1, None)?;
        assert_eq!(
            builder_store::current::<builder_io::SourceIndex>(&history)?.0,
            revision
        );
        if removed {
            for data in [b"incomplete".as_slice(), SCAN] {
                fs::write(&sibling, data)?;
                import(&source, &book, 1, None)?;
                let restored = inspect(&book)?;
                let page = &restored.pages[0];
                assert_eq!(visible(page), ["Start", "Final", "End"]);
                assert_eq!(
                    page.review_regions
                        .iter()
                        .filter(|r| r.resolution.is_some())
                        .count(),
                    3
                );
            }
        }
    }
    Ok(())
}

#[test]
fn a_changed_target_drops_only_dependent_corrections() -> Result<()> {
    for (file, remaining) in [
        ("first.png", None),
        ("middle.png", Some("Old")),
        ("final.png", Some("Revision")),
    ] {
        let d = tempdir()?;
        let (source, book, receipts) = revised_chapter(d.path(), false)?;
        image::GrayImage::from_pixel(12, 10, image::Luma([44])).save(d.path().join(file))?;
        import(&source, &book, 1, None)?;
        let history = book.join("sources/extraction");
        let (revision, index) = builder_store::current::<builder_io::SourceIndex>(&history)?;
        let expected = ["Start"]
            .into_iter()
            .chain(remaining)
            .chain(["End"])
            .collect::<Vec<_>>();
        assert_eq!(visible(&index.pages[0]), expected, "{file}");
        assert!(apply(&book, &receipts[2]).is_err());
        assert_eq!(
            builder_store::current::<builder_io::SourceIndex>(&history)?.0,
            revision
        );
    }
    Ok(())
}

#[test]
fn a_correction_requires_both_its_native_and_reviewed_targets() -> Result<()> {
    let dir = tempdir()?;
    let root = dir.path();
    let book = root.join("book");
    let input = root.join("story.html");
    fs::write(
        &input,
        "<p>Original<img src='one.png'><img src='two.png'>End<img src='three.png'></p>",
    )?;
    for name in ["one.png", "two.png", "three.png"] {
        fs::write(root.join(name), SCAN)?;
    }
    import(&input, &book, 1, None)?;
    let source = inspect(&book)?;
    let page = &source.pages[0];
    let first = json!({"source_digest":source.source_digest,"region_id":page.review_regions[0].id,
        "method":"Observed image","reviewer":"Reader","transcription":"First",
        "disposition":"transcribed","additional_text":true});
    apply(&book, &first)?;
    let reviewed = inspect(&book)?;
    let reading = reviewed.pages[0]
        .spans
        .iter()
        .find(|s| s.kind == "reviewed_transcription")
        .unwrap();
    let second = json!({"source_digest":source.source_digest,"region_id":page.review_regions[1].id,
        "method":"Corrected caption","reviewer":"Reader","transcription":"Final",
        "disposition":"transcribed","replaces_span_ids":[page.spans[0].id,reading.id]});
    apply(&book, &second)?;
    for file in ["three.png", "one.png"] {
        image::GrayImage::from_pixel(8, 8, image::Luma([44])).save(root.join(file))?;
        import(&input, &book, 1, None)?;
        let current = inspect(&book)?;
        if file == "three.png" {
            assert_eq!(visible(&current.pages[0]), ["Final", "End"]);
            apply(&book, &second)?;
        } else {
            assert_eq!(visible(&current.pages[0]), ["Original", "End"]);
            assert!(apply(&book, &second).is_err());
        }
    }
    Ok(())
}

#[test]
fn an_upgrade_cannot_move_a_review_to_another_copy_of_the_same_scan() -> Result<()> {
    check_upgrade(false)
}

#[test]
fn a_missing_scan_cannot_make_a_new_occurrence_match_the_old_ordinal() -> Result<()> {
    check_upgrade(true)
}

fn check_upgrade(remove_first: bool) -> Result<()> {
    let dir = tempdir()?;
    let book = dir.path().join("book");
    let input = dir.path().join("chapter.xhtml");
    let markup = r#"<html xmlns="http://www.w3.org/1999/xhtml"><body><p><em/><img src="same.png"/></p><p><img src="same.png"/></p><p><img src="same.png"/></p><p><img src="same.png"/></p></body></html>"#;
    let first = dir.path().join("first.png");
    let markup = if remove_first {
        fs::write(&first, SCAN)?;
        markup.replacen("same.png", "first.png", 1)
    } else {
        markup.to_owned()
    };
    fs::write(&input, &markup)?;
    fs::write(dir.path().join("same.png"), SCAN)?;
    import(&input, &book, 1, None)?;
    let path = book.join("sources/extraction");
    let (revision, mut old) = builder_store::current::<builder_io::SourceIndex>(&path)?;
    let page = &mut old.pages[0];
    // Recreate the previous reader's tree from exactly the same bytes. It let
    // the HTML parser handle <em/> and duplicate the formatting element.
    let legacy: Vec<_> = scraper::Html::parse_document(&markup)
        .root_element()
        .descendants()
        .enumerate()
        .filter_map(|(i, node)| {
            (scraper::ElementRef::wrap(node)?.value().name() == "img").then_some(i)
        })
        .collect();
    assert_eq!(legacy.len(), 4);
    assert_eq!(page.illustrations[3].locator["element"], json!(legacy[2]));
    let text_map = builder_store::digest(b"[]");
    for (i, element) in legacy.into_iter().enumerate() {
        let image = &mut page.illustrations[i];
        image.locator["element"] = json!(element);
        let region = &mut page.review_regions[i];
        region.locator["source"] = image.locator.clone();
        let key = builder_store::digest(&serde_json::to_vec(&(
            &region.reason,
            &region.locator,
            None::<&str>,
            &text_map,
        ))?);
        region.id = format!("{}-ocr-{key}", image.id);
    }
    let page_id = page.illustrations[2].id.clone();
    let reading = json!({"source_digest":old.source_digest,"region_id":page.review_regions[2].id,
        "method":"Read the third occurrence","reviewer":"Reader","disposition":"transcribed",
        "transcription":"Third sign"});
    builder_store::publish(&path, &old, Some(&revision))?;
    apply(&book, &reading)?;
    assert!(
        inspect(&book)?.pages[0].review_regions[2]
            .resolution
            .is_some()
    );
    if remove_first {
        fs::remove_file(first)?;
    }
    import(&input, &book, 1, None)?;
    let (before, current) = builder_store::current::<builder_io::SourceIndex>(&path)?;
    let updated = &current.pages[0];
    assert_eq!(updated.review_regions.len(), 4);
    assert_eq!(updated.image_positions.len(), 4);
    if remove_first {
        // Both the decoded ordinal and the old element now match picture four.
        assert_eq!(updated.illustrations.len(), 3);
        assert_eq!(updated.image_positions[3].evidence_id, page_id);
        assert_eq!(
            updated.illustrations[2].locator,
            old.pages[0].illustrations[2].locator
        );
    }
    assert!(
        updated
            .review_regions
            .iter()
            .all(|r| r.resolution.is_none())
    );
    assert!(updated.spans.is_empty());
    assert!(apply(&book, &reading).is_err());
    assert_eq!(
        builder_store::current::<builder_io::SourceIndex>(&path)?.0,
        before
    );
    import(&input, &book, 1, None)?;
    assert_eq!(
        builder_store::current::<builder_io::SourceIndex>(&path)?.0,
        before
    );
    Ok(())
}
