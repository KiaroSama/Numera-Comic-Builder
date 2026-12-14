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
            fs::remove_file(sibling)?;
        } else {
            image::GrayImage::from_pixel(12, 10, image::Luma([77])).save(sibling)?;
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
