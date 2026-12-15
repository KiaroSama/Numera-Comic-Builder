use anyhow::Result;
use builder_io::{apply_ocr, import, inspect};
use serde_json::json;
use std::{fmt::Write as _, fs};

const SCAN: &[u8] = include_bytes!("fixtures/reaudit-readable-scan.png");

fn hex_picture() -> String {
    let mut picture = String::from(
        r"{\pict{\*\picprop{\sp{\sn description}{\sv A \} mark}}}\pngblip\picw1100\pich450{\*\blipuid 00112233445566778899aabbccddeeff} ",
    );
    for byte in SCAN {
        write!(picture, "{byte:02x}").unwrap();
    }
    picture.push('}');
    picture
}

#[test]
fn nested_picture_properties_keep_the_scan_and_its_review_in_reading_order() -> Result<()> {
    let dir = tempfile::tempdir()?;
    let file = dir.path().join("story.rtf");
    let project = dir.path().join("book");
    let input = format!(r"{{\rtf1 Before{}\u8212?After\page Next}}", hex_picture());
    fs::write(&file, &input)?;
    import(&file, &project, 1, None)?;
    let first = inspect(&project)?;
    assert_eq!(first.total_pages, 2);
    let page = &first.pages[0];
    assert_eq!(page.spans.len(), 2);
    assert_eq!(page.spans[0].transcription, "Before");
    assert_eq!(page.spans[1].transcription, "—After");
    assert_eq!(page.illustrations.len(), 1);
    let scan = &page.illustrations[0];
    assert_eq!(
        scan.locator["byte_range"],
        json!([
            input.find(r"\pict").unwrap() + 5,
            input.find(r"}\u8212").unwrap()
        ])
    );
    assert_eq!(
        fs::read(project.join("assets/sha256").join(&scan.asset))?,
        SCAN
    );
    assert_eq!(page.review_regions.len(), 1);
    let receipt = dir.path().join("decision.json");
    let mut reading = json!({
        "source_digest":first.source_digest,
        "region_id":page.review_regions[0].id,
        "reviewer":"Test editor", "method":"Visual reading",
        "disposition":"transcribed", "transcription":"Chapter 1.\nShe opened the gate.\nThe warning bell rang twice."
    });
    fs::write(&receipt, serde_json::to_vec(&reading)?)?;
    let error = apply_ocr(&project, &receipt).unwrap_err();
    assert!(error.to_string().contains("independent text"));
    assert!(
        inspect(&project)?.pages[0].review_regions[0]
            .resolution
            .is_none()
    );
    reading["additional_text"] = json!(true);
    fs::write(&receipt, serde_json::to_vec(&reading)?)?;
    apply_ocr(&project, &receipt)?;
    import(&file, &project, 2, Some(2))?;
    import(&file, &project, 1, None)?;
    let replay = inspect(&project)?;
    let page = &replay.pages[0];
    assert_eq!(page.spans.len(), 3);
    assert_eq!(page.spans[0].transcription, "Before");
    assert_eq!(
        page.spans[1].transcription,
        "Chapter 1.\nShe opened the gate.\nThe warning bell rang twice."
    );
    assert_eq!(page.spans[2].transcription, "—After");
    assert_eq!(page.illustrations[0].asset, scan.asset);
    assert!(page.review_regions[0].resolution.is_some());
    assert_eq!(replay.pages[1].spans[0].transcription, "Next");
    Ok(())
}

#[test]
fn binary_pictures_use_exact_lengths_and_only_selected_pages_write_assets() -> Result<()> {
    let dir = tempfile::tempdir()?;
    let file = dir.path().join("scan.rtf");
    let project = dir.path().join("book");
    let mut input = format!(
        r"{{\rtf1 Start{{\pict\pngblip{{\*\picprop\bin4 }}\{{x}}\bin{} ",
        SCAN.len()
    )
    .into_bytes();
    input.extend_from_slice(SCAN);
    input.extend_from_slice(br"}End\page Second}");
    fs::write(&file, &input)?;
    import(&file, &project, 2, Some(2))?;
    let second = inspect(&project)?;
    assert_eq!(second.pages[0].spans[0].transcription, "Second");
    let stored = project
        .join("assets/sha256")
        .join(builder_store::digest(SCAN));
    assert!(!stored.exists());
    assert_eq!(fs::read(project.join(second.original_path))?, input);
    import(&file, &project, 1, Some(1))?;
    let first = inspect(&project)?;
    let page = &first.pages[0];
    assert_eq!(fs::read(stored)?, SCAN);
    assert_eq!(page.illustrations.len(), 1);
    assert_eq!(page.review_regions.len(), 1);
    assert_eq!(page.spans.len(), 2);
    assert_eq!(page.spans[0].transcription, "Start");
    assert_eq!(page.spans[1].transcription, "End");
    Ok(())
}

#[test]
fn word_picture_and_compatibility_copy_count_as_one_occurrence() -> Result<()> {
    let dir = tempfile::tempdir()?;
    let file = dir.path().join("word.rtf");
    let png = hex_picture();
    let emf = r"{\pict\emfblip 010203}";
    for (n, (primary, fallback)) in [
        (png.as_str(), String::new()),
        (png.as_str(), format!(r"{{\nonshppict{emf}}}")),
        (emf, format!(r"{{\nonshppict{png}}}")),
        (png.as_str(), format!("\r\n{{\\nonshppict{png}}}")),
    ]
    .into_iter()
    .enumerate()
    {
        let project = dir.path().join(format!("book-{n}"));
        let input =
            format!(r"{{\rtf1{{\header{{\*\shppict{png}}}}}A{{\*\shppict{primary}}}{fallback}B}}");
        fs::write(&file, input)?;
        import(&file, &project, 1, None)?;
        let index = inspect(&project)?;
        let page = &index.pages[0];
        assert_eq!(page.illustrations.len(), 1, "case {n}");
        assert_eq!(page.illustrations[0].asset, builder_store::digest(SCAN));
        assert_eq!(page.review_regions.len(), 1);
        assert_eq!(page.spans.len(), 2);
        assert_eq!(page.spans[0].transcription, "A");
        assert_eq!(page.spans[1].transcription, "B");
    }
    Ok(())
}

#[test]
fn unsupported_picture_is_one_review_and_truncation_preserves_the_current_index() -> Result<()> {
    let dir = tempfile::tempdir()?;
    let file = dir.path().join("story.rtf");
    let project = dir.path().join("book");
    fs::write(
        &file,
        br"{\rtf1 A{\pict\wmetafile8{\*\blipuid deadbeef}abc}B\page C}",
    )?;
    import(&file, &project, 1, None)?;
    let index = inspect(&project)?;
    let page = &index.pages[0];
    assert_eq!(page.review_regions.len(), 1);
    assert!(page.illustrations.is_empty());
    assert_eq!(page.spans.len(), 2);
    assert_eq!(page.spans[1].transcription, "B");
    for bad in [
        r"{\rtf1{\pict\pngblip\bin90 abc}}",
        r"{\rtf1{\pict\pngblip{\*\picprop\bin-1 x}00}}",
        r"{\rtf1{\pict\pngblip{\*\picprop x}00}",
        r"{\rtf1{\pict\pngblip\bin abc}}",
    ] {
        fs::write(&file, bad)?;
        assert!(import(&file, &project, 1, None).is_err(), "{bad}");
        assert_eq!(inspect(&project)?.source_digest, index.source_digest);
    }
    Ok(())
}

#[test]
fn plain_hex_images_outside_the_requested_range_stay_in_the_original_only() -> Result<()> {
    let dir = tempfile::tempdir()?;
    let file = dir.path().join("two.rtf");
    let project = dir.path().join("book");
    let mut input = String::from(r"{\rtf1 First\page {\pict\pngblip ");
    for byte in SCAN {
        write!(input, "{byte:02x}")?;
    }
    input.push_str("}}");
    fs::write(&file, &input)?;
    import(&file, &project, 1, Some(1))?;
    let index = inspect(&project)?;
    let asset = project
        .join("assets/sha256")
        .join(builder_store::digest(SCAN));
    assert_eq!(index.total_pages, 2);
    assert!(!asset.exists());
    assert_eq!(
        fs::read_to_string(project.join(index.original_path))?,
        input
    );
    import(&file, &project, 2, None)?;
    assert_eq!(fs::read(asset)?, SCAN);
    Ok(())
}

#[test]
fn a_word_picture_prefers_the_supported_original_over_a_different_copy() -> Result<()> {
    let dir = tempfile::tempdir()?;
    let file = dir.path().join("fallback.rtf");
    let project = dir.path().join("book");
    let mut jpeg = Vec::new();
    let scan = image::load_from_memory(SCAN)?.to_rgb8();
    image::codecs::jpeg::JpegEncoder::new(&mut jpeg).encode_image(&scan)?;
    let mut input = format!(r"{{\rtf1{{\*\shppict{{\pict\jpegblip\bin{} ", jpeg.len()).into_bytes();
    input.extend_from_slice(&jpeg);
    input.extend_from_slice(br"}}{\nonshppict");
    input.extend_from_slice(hex_picture().as_bytes());
    input.extend_from_slice(b"}}");
    fs::write(&file, input)?;
    import(&file, &project, 1, None)?;
    let index = inspect(&project)?;
    assert_eq!(index.pages[0].illustrations.len(), 1);
    assert_eq!(
        index.pages[0].illustrations[0].asset,
        builder_store::digest(&jpeg)
    );
    assert!(
        !project
            .join("assets/sha256")
            .join(builder_store::digest(SCAN))
            .exists()
    );
    Ok(())
}

#[test]
fn paired_picture_separators_keep_literal_spaces_but_ignore_file_line_breaks() -> Result<()> {
    let dir = tempfile::tempdir()?;
    let file = dir.path().join("word.rtf");
    let png = hex_picture();
    for (n, (separator, after)) in [(" ", " B"), ("  \r\n ", "   B"), ("\r\n", "B")]
        .into_iter()
        .enumerate()
    {
        let project = dir.path().join(format!("book-{n}"));
        let input = format!(r"{{\rtf1 A{{\*\shppict{png}}}{separator}{{\nonshppict{png}}}B}}");
        fs::write(&file, &input)?;
        import(&file, &project, 1, None)?;
        let index = inspect(&project)?;
        let page = &index.pages[0];
        assert_eq!(page.illustrations.len(), 1);
        assert_eq!(page.review_regions.len(), 1);
        assert_eq!(page.spans.len(), 2);
        assert_eq!(page.spans[0].transcription, "A");
        assert_eq!(page.spans[1].transcription, after);
        let offset = page.spans[1].locator["byte_range"][0].as_u64().unwrap() as usize;
        assert_eq!(input.as_bytes()[offset], after.as_bytes()[0]);
    }
    Ok(())
}

#[test]
fn hidden_and_deleted_pictures_do_not_move_the_visible_review() -> Result<()> {
    let dir = tempfile::tempdir()?;
    let file = dir.path().join("chapter.rtf");
    let project = dir.path().join("book");
    let receipt = dir.path().join("receipt.json");
    let picture = hex_picture();
    let input = format!(r"{{\rtf1 A{{\v {picture}\page Draft}}{{\deleted {picture}}}B{picture}C}}");
    fs::write(&file, &input)?;
    import(&file, &project, 1, None)?;
    let index = inspect(&project)?;
    let page = &index.pages[0];
    assert_eq!(index.total_pages, 1);
    assert_eq!(page.review_regions.len(), 1);
    assert_eq!(page.illustrations.len(), 1);
    assert_eq!(page.image_positions[0].preceding_spans, 1);
    assert_eq!(
        page.illustrations[0].locator["byte_range"][0],
        json!(input.rfind(r"\pict").unwrap() + 5)
    );
    assert_eq!(
        fs::read(project.join(&index.original_path))?,
        input.as_bytes()
    );
    let mut reading = json!({"source_digest":index.source_digest,"region_id":"p000001-r0001",
        "reviewer":"Reader","method":"Visual reading","disposition":"transcribed",
        "additional_text":true,"transcription":"Caption"});
    fs::write(&receipt, serde_json::to_vec(&reading)?)?;
    assert!(apply_ocr(&project, &receipt).is_err());
    reading["region_id"] = json!(page.review_regions[0].id);
    fs::write(&receipt, serde_json::to_vec(&reading)?)?;
    apply_ocr(&project, &receipt)?;
    import(&file, &project, 1, None)?;
    apply_ocr(&project, &receipt)?;
    let reviewed = inspect(&project)?;
    assert_eq!(
        reviewed.pages[0]
            .spans
            .iter()
            .map(|s| s.transcription.as_str())
            .collect::<Vec<_>>(),
        ["AB", "Caption", "C"]
    );
    Ok(())
}

#[test]
fn rtf_upgrade_reopens_a_replacement_if_its_target_has_changed() -> Result<()> {
    for changed in [false, true] {
        let dir = tempfile::tempdir()?;
        let file = dir.path().join("chapter.rtf");
        let book = dir.path().join("book");
        fs::write(
            &file,
            format!(r"{{\rtf1 A{{\v Old}}B{}\par C}}", hex_picture()),
        )?;
        import(&file, &book, 1, None)?;
        let path = book.join("sources/extraction");
        let (revision, mut old) = builder_store::current::<builder_io::SourceIndex>(&path)?;
        let page = &mut old.pages[0];
        let old_text = if changed { "AOldB" } else { "AB" };
        page.spans[0].transcription = old_text.into();
        page.spans[0].digest = builder_store::digest(old_text.as_bytes());
        let region = &mut page.review_regions[0];
        region.id = "p000001-r0001".into();
        let receipt = dir.path().join("old.json");
        fs::write(
            &receipt,
            serde_json::to_vec(
                &json!({"source_digest":old.source_digest,"region_id":region.id,
            "reviewer":"Reader","method":"Compare caption","disposition":"transcribed",
            "transcription":"Corrected","replaces_span_ids":[page.spans[0].id]}),
            )?,
        )?;
        builder_store::publish(&path, &old, Some(&revision))?;
        apply_ocr(&book, &receipt)?;
        import(&file, &book, 1, None)?;
        let (before, current) = builder_store::current::<builder_io::SourceIndex>(&path)?;
        let page = &current.pages[0];
        assert_eq!(page.review_regions[0].resolution.is_some(), !changed);
        assert_eq!(
            page.spans
                .iter()
                .map(|s| s.reading_text.as_deref().unwrap_or(&s.transcription))
                .filter(|s| !s.is_empty())
                .collect::<Vec<_>>(),
            [if changed { "AB" } else { "Corrected" }, "C"]
        );
        assert_eq!(apply_ocr(&book, &receipt).is_err(), changed);
        assert_eq!(
            builder_store::current::<builder_io::SourceIndex>(&path)?.0,
            before
        );
    }
    Ok(())
}

#[test]
fn a_corrupt_primary_picture_cannot_hide_a_readable_compatibility_copy() -> Result<()> {
    let dir = tempfile::tempdir()?;
    let file = dir.path().join("drawing.rtf");
    let mut broken = SCAN.to_vec();
    let start = broken.windows(4).position(|w| w == b"IDAT").unwrap() + 4;
    broken[start] = 0;
    for valid_copy in [true, false] {
        let project = dir.path().join(format!("project-{valid_copy}"));
        let mut input =
            format!(r"{{\rtf1 A{{\*\shppict{{\pict\pngblip\bin{} ", broken.len()).into_bytes();
        input.extend_from_slice(&broken);
        input.extend_from_slice(br"}}{\nonshppict{\pict");
        let fallback_at = input.len();
        input.extend_from_slice(format!(r"\pngblip\bin{} ", SCAN.len()).as_bytes());
        input.extend_from_slice(if valid_copy { SCAN } else { &broken });
        input.extend_from_slice(b"}}B}");
        fs::write(&file, &input)?;
        import(&file, &project, 1, None)?;
        let path = project.join("sources/extraction");
        let (revision, index) = builder_store::current::<builder_io::SourceIndex>(&path)?;
        let page = &index.pages[0];
        assert_eq!(page.review_regions.len(), 1);
        assert_eq!(page.image_positions[0].preceding_spans, 1);
        assert_eq!(page.illustrations.len(), usize::from(valid_copy));
        if valid_copy {
            assert_eq!(page.illustrations[0].asset, builder_store::digest(SCAN));
            assert_eq!(page.illustrations[0].locator["byte_range"][0], fallback_at);
        }
        assert_eq!(fs::read(project.join(&index.original_path))?, input);
        import(&file, &project, 1, None)?;
        assert_eq!(
            builder_store::current::<builder_io::SourceIndex>(&path)?.0,
            revision
        );
    }
    Ok(())
}

#[test]
fn a_hidden_sibling_cannot_discard_or_inherit_a_saved_picture_reading() -> Result<()> {
    use builder_io::SourceIndex;
    let scan = hex_picture();
    for hidden_first in [true, false] {
        let dir = tempfile::tempdir()?;
        let file = dir.path().join("chapter.rtf");
        let book = dir.path().join("book");
        let input = if hidden_first {
            format!(r"{{\rtf1 A{{\v {scan}}}{scan}B}}")
        } else {
            format!(r"{{\rtf1 A{scan}{{\v {scan}}}B}}")
        };
        fs::write(&file, &input)?;
        import(&file, &book, 1, None)?;
        let path = book.join("sources/extraction");
        let (revision, mut old) = builder_store::current::<SourceIndex>(&path)?;
        // Recreate the old reader's two pictures at the same byte offsets.
        let legacy = dir.path().join("legacy.rtf");
        let snapshot = dir.path().join("snapshot");
        fs::write(&legacy, input.replacen(r"\v ", r"\b ", 1))?;
        import(&legacy, &snapshot, 1, None)?;
        old.pages = inspect(&snapshot)?.pages;
        assert_eq!(old.pages[0].illustrations.len(), 2);
        let mut receipts = Vec::new();
        for (i, region) in old.pages[0].review_regions.iter_mut().enumerate() {
            region.id = format!("p000001-r{:04}", i + 1);
            receipts.push(
                json!({"source_digest":old.source_digest,"region_id":region.id,
                "reviewer":"Reader","method":"Visual reading","disposition":"transcribed",
                "additional_text":true,"transcription":format!("Scan {i}")}),
            );
        }
        builder_store::publish(&path, &old, Some(&revision))?;
        let receipt = dir.path().join("receipt.json");
        fs::write(&receipt, serde_json::to_vec(&receipts)?)?;
        apply_ocr(&book, &receipt)?;
        import(&file, &book, 1, None)?;
        let (before, current) = builder_store::current::<SourceIndex>(&path)?;
        let page = &current.pages[0];
        let kept = usize::from(hidden_first);
        assert_eq!(page.review_regions.len(), 1);
        assert!(page.review_regions[0].resolution.is_some());
        assert_eq!(page.spans.len(), 3);
        assert_eq!(page.spans[1].transcription, format!("Scan {kept}"));
        assert_eq!(
            page.spans[1].locator["evidence"]["illustration_id"],
            page.illustrations[0].id
        );
        fs::write(&receipt, serde_json::to_vec(&receipts[kept])?)?;
        apply_ocr(&book, &receipt)?;
        fs::write(&receipt, serde_json::to_vec(&receipts[1 - kept])?)?;
        assert!(apply_ocr(&book, &receipt).is_err());
        import(&file, &book, 1, None)?;
        assert_eq!(before, builder_store::current::<SourceIndex>(&path)?.0);
    }
    Ok(())
}
