use anyhow::Result;
use builder_io::{apply_ocr, import, inspect};
use serde_json::json;
use std::{
    fs,
    io::{Cursor, Write},
    path::Path,
};
use tempfile::tempdir;
use zip::{ZipWriter, write::SimpleFileOptions};

fn archive(path: &Path, entries: &[(&str, &[u8])]) -> Result<()> {
    let mut w = ZipWriter::new(Cursor::new(Vec::new()));
    for (name, bytes) in entries {
        w.start_file(*name, SimpleFileOptions::default())?;
        w.write_all(bytes)?;
    }
    fs::write(path, w.finish()?.into_inner())?;
    Ok(())
}
#[test]
fn utf16_reports_original_offsets_and_selected_coverage() -> Result<()> {
    let tmp = tempdir()?;
    let input = tmp.path().join("scenes.txt");
    let project = tmp.path().join("book");
    let mut b = vec![255, 254];
    for x in "雨\x0cسلام\n3".encode_utf16() {
        b.extend(x.to_le_bytes())
    }
    fs::write(&input, b)?;
    import(&input, &project, 2, Some(2))?;
    let idx = inspect(&project)?;
    let p = &idx.pages[0];
    assert_eq!(p.number, 2);
    assert_eq!(p.spans[0].transcription, "سلام");
    assert_eq!(p.spans[0].locator["byte_start"], 6);
    assert_eq!(p.spans[0].locator["byte_end"], 14);
    assert!(import(&input, &project, 2, Some(3)).is_err());
    let plan = tmp.path().join("plan.json");
    fs::write(
        &plan,
        serde_json::to_vec(
            &json!({"pages":[{"id":"p1","source_pages":[2],"source_span_ids":[p.spans[0].id]}]}),
        )?,
    )?;
    let audit = builder_core::audit(&idx, &plan)?;
    assert_eq!(audit["source_span_count"], 2);
    assert_eq!(audit["mapped_source_spans"], 1);
    assert_eq!(audit["editorial_status"], "needs_independent_review");
    Ok(())
}

#[test]
fn fb2_locators_follow_the_decoded_unicode_document() -> Result<()> {
    let temp = tempdir()?;
    let prefix = "<FictionBook><body><section><p>雨</p></section><section>";
    let paragraph = "<p>سلام 😀</p>";
    let suffix = "</section></body></FictionBook>";
    for (encoding, signature) in [
        ("utf8", b"".as_slice()),
        ("utf8-bom", b"\xef\xbb\xbf".as_slice()),
        ("utf16-le", b"\xff\xfe".as_slice()),
        ("utf16-be", b"\xfe\xff".as_slice()),
    ] {
        let encode = |value: &str| match encoding {
            "utf16-le" => value.encode_utf16().flat_map(u16::to_le_bytes).collect(),
            "utf16-be" => value.encode_utf16().flat_map(u16::to_be_bytes).collect(),
            _ => value.as_bytes().to_vec(),
        };
        let mut bytes = signature.to_vec();
        bytes.extend(encode(prefix));
        let start = bytes.len();
        let original = encode(paragraph);
        bytes.extend(&original);
        let end = bytes.len();
        bytes.extend(encode(suffix));
        let input = temp.path().join(format!("{encoding}.fb2"));
        let book = temp.path().join(encoding);
        fs::write(&input, &bytes)?;
        import(&input, &book, 2, Some(2))?;
        let index = inspect(&book)?;
        assert_eq!(index.selected_range, [2, 2]);
        assert_eq!(fs::read(book.join(&index.original_path))?, bytes);
        let span = &index.pages[0].spans[0];
        assert_eq!(span.transcription, "سلام 😀");
        let decoded = format!("{prefix}{paragraph}{suffix}");
        let range = span.locator["byte_range"].as_array().unwrap();
        let first = range[0].as_u64().unwrap() as usize;
        let last = range[1].as_u64().unwrap() as usize;
        assert_eq!(&decoded[first..last], paragraph, "{encoding}");
        assert_eq!(&bytes[start..end], original.as_slice());
    }
    Ok(())
}

#[test]
fn epub_uses_spine_order_and_ignores_scripts() -> Result<()> {
    let tmp = tempdir()?;
    let src = tmp.path().join("book.epub");
    let book = tmp.path().join("out");
    archive(&src,&[
        ("META-INF/container.xml",b"<container><rootfiles><rootfile full-path='OPS/content.opf'/></rootfiles></container>"),
        ("OPS/content.opf",b"<package><manifest><item id='a' href='a.xhtml'/><item id='b' href='b.xhtml'/></manifest><spine><itemref idref='b'/><itemref idref='a'/></spine></package>"),
        ("OPS/a.xhtml",b"<html><body><p>Last.</p></body></html>"),
        ("OPS/b.xhtml",b"<html><head><title>Hidden</title></head><body><p>First <em>page</em>.</p><script>hidden()</script></body></html>")])?;
    import(&src, &book, 1, None)?;
    let idx = inspect(&book)?;
    assert_eq!(idx.pages.len(), 2);
    assert_eq!(idx.pages[0].spans[0].transcription, "First page.");
    assert_eq!(idx.pages[1].spans[0].transcription, "Last.");
    let original = fs::read(book.join(idx.original_path))?;
    assert_eq!(original, fs::read(&src)?);
    Ok(())
}
#[test]
fn archive_rejects_case_collisions_and_parent_traversal() -> Result<()> {
    let tmp = tempdir()?;
    let src = tmp.path().join("scan.cbz");
    let out = tmp.path().join("out");
    archive(&src, &[("Pg1.png", b"1"), ("pg1.png", b"2")])?;
    assert!(import(&src, &out, 1, None).is_err());
    archive(&src, &[("../outside.png", b"x")])?;
    assert!(import(&src, &out, 1, None).is_err());
    assert!(!out.join("sources/extraction/current.json").exists());
    Ok(())
}
#[test]
fn reviewed_ocr_binds_to_source_and_is_idempotent() -> Result<()> {
    let tmp = tempdir()?;
    let src = tmp.path().join("scan.png");
    let out = tmp.path().join("out");
    image::GrayImage::from_pixel(4, 3, image::Luma([255])).save(&src)?;
    import(&src, &out, 1, None)?;
    let idx = inspect(&out)?;
    assert_eq!(idx.extraction_status, "blocked_capability");
    let region = &idx.pages[0].review_regions[0];
    let receipt = tmp.path().join("receipt.json");
    let mut value = json!({"source_digest":"wrong","region_id":region.id,"reviewer":"Test reader","method":"bilingual visual review","transcription":"明日","disposition":"transcribed"});
    fs::write(&receipt, serde_json::to_vec(&value)?)?;
    assert!(apply_ocr(&out, &receipt).is_err());
    value["source_digest"] = json!(idx.source_digest);
    fs::write(&receipt, serde_json::to_vec(&value)?)?;
    apply_ocr(&out, &receipt)?;
    apply_ocr(&out, &receipt)?;
    import(&src, &out, 1, None)?;
    let idx = inspect(&out)?;
    assert_eq!(idx.pages[0].spans.len(), 1);
    assert_eq!(idx.pages[0].spans[0].transcription, "明日");
    assert!(idx.pages[0].review_regions[0].resolution.is_some());
    Ok(())
}
#[test]
fn rtf_paragraphs_and_utf16_surrogate_pairs_survive() -> Result<()> {
    let t = tempdir()?;
    let src = t.path().join("input.rtf");
    let out = t.path().join("out");
    fs::write(&src,br"{\rtf1\ansi\ansicpg1252\uc1{\fonttbl{\f0 Secret;}}Snow \u38634?\par Mark \u-10179?\u-8704?\page Second.}")?;
    import(&src, &out, 1, None)?;
    let i = inspect(&out)?;
    assert_eq!(i.pages[0].spans[0].transcription, "Snow 雪");
    assert_eq!(i.pages[0].spans[1].transcription, "Mark 😀");
    assert_eq!(i.pages[1].spans[0].transcription, "Second.");
    Ok(())
}

fn two_page_pdf() -> Vec<u8> {
    let objects:Vec<Vec<u8>>=vec![
        b"<< /Type /Catalog /Pages 2 0 R >>".to_vec(),
        b"<< /Type /Pages /Count 2 /Kids [3 0 R 4 0 R] >>".to_vec(),
        b"<< /Type /Page /Parent 2 0 R /MediaBox [0 0 100 100] /Resources << /Font << /F1 5 0 R >> >> /Contents 6 0 R >>".to_vec(),
        b"<< /Type /Page /Parent 2 0 R /MediaBox [0 0 80 120] /Resources << /XObject << /X 8 0 R >> >> /Contents 7 0 R >>".to_vec(),
        b"<< /Type /Font /Subtype /Type1 /BaseFont /Helvetica >>".to_vec(),
        stream(b"",b"BT /F1 12 Tf 12 50 Td (Original words) Tj ET"),
        stream(b"",b"q 32 0 0 27 5 4 cm /X Do Q"),
        stream(b"/Type /XObject /Subtype /Image /Width 1 /Height 1 /ColorSpace /DeviceGray /BitsPerComponent 8",&[125]),
    ];
    pdf(objects)
}

fn pdf(objects: Vec<Vec<u8>>) -> Vec<u8> {
    let mut output = b"%PDF-1.4\n".to_vec();
    let mut offsets = vec![0];
    for (i, o) in objects.iter().enumerate() {
        offsets.push(output.len());
        output.extend_from_slice(format!("{} 0 obj\n", i + 1).as_bytes());
        output.extend_from_slice(o);
        output.extend_from_slice(b"\nendobj\n");
    }
    let start = output.len();
    output
        .extend_from_slice(format!("xref\n0 {}\n0000000000 65535 f \n", offsets.len()).as_bytes());
    for offset in &offsets[1..] {
        output.extend_from_slice(format!("{offset:010} 00000 n \n").as_bytes());
    }
    output.extend_from_slice(
        format!(
            "trailer\n<< /Root 1 0 R /Size {} >>\nstartxref\n{start}\n%%EOF\n",
            offsets.len()
        )
        .as_bytes(),
    );
    output
}
fn stream(dict: &[u8], data: &[u8]) -> Vec<u8> {
    let mut result = b"<< ".to_vec();
    result.extend_from_slice(dict);
    result.extend_from_slice(format!(" /Length {} >>\nstream\n", data.len()).as_bytes());
    result.extend_from_slice(data);
    result.extend_from_slice(b"\nendstream");
    result
}

#[test]
fn pdf_retains_page_local_geometry_original_stream_and_blocked_scan() -> Result<()> {
    let tmp = tempdir()?;
    let src = tmp.path().join("source.pdf");
    let out = tmp.path().join("book");
    fs::write(&src, two_page_pdf())?;
    import(&src, &out, 1, None)?;
    let idx = inspect(&out)?;
    assert_eq!(idx.total_pages, 2);
    assert!(
        idx.pages[0]
            .spans
            .iter()
            .any(|s| s.transcription.contains("Original"))
    );
    assert!(idx.pages[0].spans[0].locator["rect"].is_array());
    let scan = &idx.pages[1];
    assert_eq!(scan.extraction_status, "blocked_capability");
    assert_eq!(scan.illustrations.len(), 1);
    let art = &scan.illustrations[0];
    assert_eq!(art.width, 1);
    assert!(art.locator["stream_sha256"].is_string());
    assert!(out.join("assets/sha256").join(&art.asset).is_file());
    Ok(())
}

#[test]
fn pdf_vector_mixed_illustration() -> Result<()> {
    let tmp = tempdir()?;
    let src = tmp.path().join("illustrated.pdf");
    let out = tmp.path().join("book");
    let bytes = pdf(vec![
        b"<< /Type /Catalog /Pages 2 0 R >>".to_vec(),
        b"<< /Type /Pages /Count 3 /Kids [3 0 R 4 0 R 5 0 R] >>".to_vec(),
        b"<< /Type /Page /Parent 2 0 R /MediaBox [0 0 160 120] /CropBox [10 15 140 105] /Rotate 90 /Resources << /Font << /F1 6 0 R >> >> /Contents 7 0 R >>".to_vec(),
        b"<< /Type /Page /Parent 2 0 R /MediaBox [0 0 160 120] /Resources << /Font << /F1 6 0 R >> /XObject << /F 9 0 R /X 11 0 R >> >> /Contents 8 0 R >>".to_vec(),
        b"<< /Type /Page /Parent 2 0 R /MediaBox [0 0 80 120] /Resources << /XObject << /X 11 0 R >> >> /Contents 10 0 R >>".to_vec(),
        b"<< /Type /Font /Subtype /Type1 /BaseFont /Helvetica >>".to_vec(),
        stream(b"", b"BT /F1 12 Tf 25 85 Td (Direct vector) Tj ET\n25 25 m 50 50 75 60 95 25 c h f"),
        stream(b"", b"BT /F1 12 Tf 25 85 Td (Form drawing) Tj ET\nq 1 0 0 1 25 20 cm /F Do Q q 8 0 0 8 10 10 cm /X Do Q"),
        stream(b"/Type /XObject /Subtype /Form /FormType 1 /BBox [0 0 70 50] /Resources << >>", b"0 0 m 20 50 55 35 70 0 c h f"),
        stream(b"", b"q 32 0 0 27 5 4 cm /X Do Q"),
        stream(b"/Type /XObject /Subtype /Image /Width 1 /Height 1 /ColorSpace /DeviceGray /BitsPerComponent 8", &[125]),
    ]);
    fs::write(&src, &bytes)?;
    import(&src, &out, 1, None)?;
    let index = inspect(&out)?;
    assert_eq!(fs::read(out.join(&index.original_path))?, bytes);
    assert_eq!(index.total_pages, 3);
    for (page, text) in index.pages.iter().zip(["Direct vector", "Form drawing"]) {
        assert!(page.spans.iter().any(|span| span.transcription == text));
        assert_eq!(page.extraction_status, "needs_review");
        let visual = page
            .review_regions
            .iter()
            .find(|region| region.locator["scope"] == "pdf_visual_inventory")
            .expect("Non-raster graphics must remain visible for review");
        let geometry = page.geometry.as_ref().expect("PDF page geometry");
        assert!(visual.resolution.is_none());
        assert_eq!(visual.locator["page"], page.number);
        assert_eq!(visual.locator["visible_box"], geometry["visible_box"]);
        assert_eq!(visual.locator["rotation"], geometry["rotation"]);
    }
    let cropped = index.pages[0].geometry.as_ref().expect("Crop geometry");
    assert_eq!(cropped["visible_box"], json!([10.0, 15.0, 140.0, 105.0]));
    assert_eq!(cropped["rotation"], 90);
    assert!(index.pages[2].spans.is_empty());
    assert_eq!(index.pages[2].illustrations.len(), 1);
    assert_eq!(index.pages[2].extraction_status, "blocked_capability");

    let extraction = out.join("sources/extraction");
    let (revision, mut legacy) = builder_store::current::<builder_io::SourceIndex>(&extraction)?;
    for page in &mut legacy.pages {
        page.review_regions
            .retain(|region| region.locator["scope"] != "pdf_visual_inventory");
    }
    legacy.refresh_status();
    let image_review_id = legacy.pages[1].review_regions[0].id.clone();
    builder_store::publish(&extraction, &legacy, Some(&revision))?;
    let receipt_path = tmp.path().join("review.json");
    fs::write(
        &receipt_path,
        serde_json::to_vec(&json!({
            "source_digest":legacy.source_digest,
            "region_id":image_review_id,
            "reviewer":"Test reader",
            "method":"original PDF visual review",
            "disposition":"illustration_only",
        }))?,
    )?;
    apply_ocr(&out, &receipt_path)?;
    import(&src, &out, 1, None)?;
    let migrated = inspect(&out)?;
    assert_eq!(migrated.pages[1].review_regions.len(), 2);
    assert_eq!(migrated.pages[1].review_regions[0].id, image_review_id);
    assert!(migrated.pages[1].review_regions[0].resolution.is_some());
    assert!(migrated.pages[1].review_regions[1].resolution.is_none());
    Ok(())
}

#[test]
fn epub_unspined_cover() -> Result<()> {
    let tmp = tempdir()?;
    let cover = tmp.path().join("cover.png");
    image::GrayImage::from_pixel(3, 5, image::Luma([74])).save(&cover)?;
    let image = fs::read(&cover)?;
    let image_href = "OPS/art/cover page.png";
    let container =
        b"<container><rootfiles><rootfile full-path='OPS/content.opf'/></rootfiles></container>";
    for (label, opf) in [
        (
            "epub2",
            "<package version='2.0'><metadata><meta name='cover' content='cover-image'/></metadata><manifest><item id='cover-image' href='art/cover%20page.png' media-type='image/png'/><item id='a' href='text.xhtml'/></manifest><spine><itemref idref='a'/></spine></package>",
        ),
        (
            "epub3",
            "<package version='3.0'><manifest><item id='cover-image' href='art/cover%20page.png' media-type='image/png' properties='cover-image'/><item id='a' href='text.xhtml'/></manifest><spine><itemref idref='a'/></spine></package>",
        ),
    ] {
        let src = tmp.path().join(format!("{label}.epub"));
        let out = tmp.path().join(label);
        archive(
            &src,
            &[
                ("META-INF/container.xml", container),
                ("OPS/content.opf", opf.as_bytes()),
                (
                    "OPS/text.xhtml",
                    b"<html><body><p>Story begins.</p></body></html>",
                ),
                (image_href, &image),
            ],
        )?;
        import(&src, &out, 1, None)?;
        let index = inspect(&out)?;
        assert_eq!(index.total_pages, 1);
        assert_eq!(index.pages[0].spans[0].transcription, "Story begins.");
        assert!(index.pages[0].illustrations.is_empty());
        let expected_asset = builder_store::digest(&image);
        let index = serde_json::to_value(index)?;
        let cover = &index["reference_inventory"][0];
        assert_eq!(cover["asset"], expected_asset);
        assert_eq!(cover["locators"][0]["role"], "epub_cover");
        assert_eq!(cover["locators"][0]["member"], image_href);
        assert_eq!(
            fs::read(out.join("assets/sha256").join(expected_asset))?,
            image
        );
    }
    Ok(())
}

#[test]
fn epub_inline_svg_cover_stays_visible_as_unresolved_source() -> Result<()> {
    let tmp = tempdir()?;
    let src = tmp.path().join("cover.epub");
    let out = tmp.path().join("book");
    let vector = br#"<svg xmlns="http://www.w3.org/2000/svg" width="40" height="50"><path d="M0 0 L40 50"/><image href="https://example.invalid/never-load.png"/></svg>"#;
    let mut cover = b"<html xmlns='http://www.w3.org/1999/xhtml'><body>".to_vec();
    cover.extend_from_slice(vector);
    cover.extend_from_slice(b"</body></html>");
    archive(&src, &[
        ("META-INF/container.xml", b"<container><rootfiles><rootfile full-path='OPS/content.opf'/></rootfiles></container>"),
        ("OPS/content.opf", b"<package version='2.0'><metadata><meta name='cover' content='cover'/></metadata><manifest><item id='cover' href='cover.xhtml' media-type='application/xhtml+xml'/><item id='a' href='text.xhtml'/></manifest><spine><itemref idref='a'/></spine></package>"),
        ("OPS/cover.xhtml", &cover),
        ("OPS/text.xhtml", b"<html><body><p>Story begins.</p></body></html>"),
    ])?;
    import(&src, &out, 1, None)?;
    let index = inspect(&out)?;
    assert_eq!(index.total_pages, 1);
    let index = serde_json::to_value(index)?;
    let asset = builder_store::digest(vector);
    let references = index["reference_inventory"]
        .as_array()
        .expect("Source references");
    let svg = references
        .iter()
        .find(|reference| reference["asset"] == asset)
        .expect("Exact SVG fragment must be retained for review");
    assert_eq!(svg["media_type"], "image/svg+xml");
    assert_eq!(svg["locators"][0]["member"], "OPS/cover.xhtml");
    assert!(svg["review_required"].is_string());
    assert_eq!(
        fs::read(out.join("assets/sha256").join(asset))?.as_slice(),
        vector
    );
    assert!(!serde_json::to_string(&index)?.contains("example.invalid"));
    Ok(())
}

#[test]
fn docx_header_image() -> Result<()> {
    let tmp = tempdir()?;
    let src = tmp.path().join("novel.docx");
    let out = tmp.path().join("book");
    let cover = tmp.path().join("art.png");
    image::GrayImage::from_pixel(2, 4, image::Luma([160])).save(&cover)?;
    let bytes = fs::read(&cover)?;
    archive(&src, &[
        ("word/document.xml", br#"<w:document xmlns:w="urn:w" xmlns:r="http://schemas.openxmlformats.org/officeDocument/2006/relationships"><w:body><w:p><w:r><w:t>Narrative.</w:t></w:r></w:p><w:sectPr><w:headerReference r:id="header"/><w:footerReference r:id="footer"/></w:sectPr></w:body></w:document>"#),
        ("word/footnotes.xml", br#"<w:footnotes xmlns:w="urn:w"><w:footnote w:id="1"><w:p><w:r><w:t>A note.</w:t></w:r></w:p></w:footnote></w:footnotes>"#),
        ("word/_rels/document.xml.rels", br#"<Relationships><Relationship Id="header" Type="http://schemas.openxmlformats.org/officeDocument/2006/relationships/header" Target="parts/header.xml"/><Relationship Id="footer" Type="http://schemas.openxmlformats.org/officeDocument/2006/relationships/footer" Target="footer.xml"/><Relationship Id="unreferenced" Type="http://schemas.openxmlformats.org/officeDocument/2006/relationships/header" Target="missing.xml"/></Relationships>"#),
        ("word/parts/header.xml", br#"<w:hdr xmlns:w="urn:w" xmlns:a="urn:a" xmlns:r="http://schemas.openxmlformats.org/officeDocument/2006/relationships"><w:p><w:r><w:t>Header legend.</w:t><a:blip r:embed="art"/></w:r></w:p></w:hdr>"#),
        ("word/parts/_rels/header.xml.rels", br#"<Relationships><Relationship Id="art" Type="http://schemas.openxmlformats.org/officeDocument/2006/relationships/image" Target="../media/art.png"/></Relationships>"#),
        ("word/footer.xml", br#"<w:ftr xmlns:w="urn:w" xmlns:v="urn:schemas-microsoft-com:vml" xmlns:r="http://schemas.openxmlformats.org/officeDocument/2006/relationships"><w:p><w:r><w:t>Footer legend.</w:t><v:imagedata r:id="local"/><v:imagedata r:id="remote"/></w:r></w:p></w:ftr>"#),
        ("word/_rels/footer.xml.rels", br#"<Relationships><Relationship Id="local" Type="http://schemas.openxmlformats.org/officeDocument/2006/relationships/image" Target="media/same.png"/><Relationship Id="remote" Type="http://schemas.openxmlformats.org/officeDocument/2006/relationships/image" TargetMode="External" Target="https://example.invalid/never-load.png"/></Relationships>"#),
        ("word/media/art.png", &bytes),
        ("word/media/same.png", &bytes),
    ])?;
    import(&src, &out, 1, None)?;
    let index = inspect(&out)?;
    assert_eq!(index.total_pages, 2);
    assert_eq!(index.pages[0].spans.len(), 1);
    assert_eq!(index.pages[0].spans[0].transcription, "Narrative.");
    let expected_asset = builder_store::digest(&bytes);
    let index = serde_json::to_value(index)?;
    let inventory = index["reference_inventory"]
        .as_array()
        .expect("Source references");
    assert_eq!(inventory.len(), 2);
    let art = inventory
        .iter()
        .find(|entry| entry["asset"] == expected_asset)
        .expect("Archive artwork must appear once by digest");
    assert_eq!(art["locators"][0]["part"], "word/parts/header.xml");
    assert_eq!(art["locators"][0]["member"], "word/media/art.png");
    assert_eq!(art["locators"][1]["part"], "word/footer.xml");
    assert_eq!(art["locators"][1]["relationship"], "local");
    assert!(
        inventory
            .iter()
            .any(|entry| entry["review_required"].is_string()
                && entry["locators"][0]["relationship"] == "remote")
    );
    assert!(!serde_json::to_string(&index)?.contains("example.invalid"));
    assert_eq!(
        fs::read(out.join("assets/sha256").join(expected_asset))?,
        bytes
    );
    import(&src, &out, 2, Some(2))?;
    let selected = inspect(&out)?;
    assert_eq!(selected.total_pages, 2);
    assert_eq!(selected.pages.len(), 1);
    assert_eq!(selected.pages[0].spans[0].transcription, "A note.");
    assert_eq!(
        serde_json::to_value(selected)?["reference_inventory"].as_array(),
        Some(inventory)
    );
    Ok(())
}

#[test]
fn docx_keeps_notes_and_relationships_while_fb2_keeps_section_order() -> Result<()> {
    let t = tempdir()?;
    let book = t.path().join("out");
    let src = t.path().join("one.docx");
    archive(&src,&[
        ("word/document.xml",br#"<w:document xmlns:w="urn:w"><w:body><w:p><w:r><w:t>Hello</w:t></w:r><w:r><w:t> there.</w:t></w:r><w:footnoteReference w:id="1"/></w:p></w:body></w:document>"#),
        ("word/footnotes.xml",br#"<w:footnotes xmlns:w="urn:w"><w:footnote w:id="1"><w:p><w:r><w:t>Note.</w:t></w:r></w:p></w:footnote></w:footnotes>"#)])?;
    import(&src, &book, 1, None)?;
    let idx = inspect(&book)?;
    assert_eq!(idx.pages[0].spans[0].transcription, "Hello there. [1]");
    assert_eq!(idx.pages[1].spans[0].kind, "note");
    let fb = t.path().join("story.fb2.zip");
    archive(&fb,&[("story.fb2",br#"<FictionBook xmlns="http://www.gribuser.ru/xml/fictionbook/2.0"><body><section><title><p>One</p></title><p>Body.</p></section><section><p>Two</p></section></body></FictionBook>"#)])?;
    import(&fb, &book, 2, Some(2))?;
    let idx = inspect(&book)?;
    assert_eq!(idx.total_pages, 2);
    assert_eq!(idx.pages[0].number, 2);
    assert_eq!(idx.pages[0].spans[0].transcription, "Two");
    Ok(())
}

#[test]
fn image_archive_orders_numerically_and_supports_an_explicit_manifest() -> Result<()> {
    let t = tempdir()?;
    let src = t.path().join("scan.cbz");
    let out = t.path().join("out");
    let img = t.path().join("pixel.png");
    image::GrayImage::from_pixel(2, 2, image::Luma([128])).save(&img)?;
    let bytes = fs::read(img)?;
    archive(&src, &[("10.png", &bytes), ("2.png", &bytes)])?;
    import(&src, &out, 1, None)?;
    assert_eq!(inspect(&out)?.pages[0].locator, "2.png");
    archive(
        &src,
        &[
            ("10.png", &bytes),
            ("2.png", &bytes),
            ("order.json", br#"["10.png","2.png"]"#),
        ],
    )?;
    import(&src, &out, 1, None)?;
    assert_eq!(inspect(&out)?.pages[0].locator, "10.png");
    Ok(())
}

#[test]
fn mixed_text_line_endings_keep_exact_utf8_and_utf16_source_ranges() -> Result<()> {
    let input = "Skip\u{c}باد\r# One\r\n二\nEnd\r";
    for encoding in ["UTF-8", "UTF-16LE", "UTF-16BE"] {
        let encode = |s: &str| -> Vec<u8> {
            match encoding {
                "UTF-16LE" => s.encode_utf16().flat_map(u16::to_le_bytes).collect(),
                "UTF-16BE" => s.encode_utf16().flat_map(u16::to_be_bytes).collect(),
                _ => s.as_bytes().to_vec(),
            }
        };
        let dir = tempdir()?;
        let source = dir.path().join("chapter.md");
        let book = dir.path().join("book");
        let encoded = encode(&format!("\u{feff}{input}"));
        fs::write(&source, &encoded)?;
        import(&source, &book, 2, Some(2))?;
        let index = inspect(&book)?;
        let spans = &index.pages[0].spans;
        assert_eq!(spans.len(), 4, "{encoding}");
        for (span, expected) in spans.iter().zip(["باد", "# One", "二", "End"]) {
            let start = span.locator["byte_start"].as_u64().unwrap() as usize;
            let end = span.locator["byte_end"].as_u64().unwrap() as usize;
            assert_eq!(&encoded[start..end], encode(expected));
            assert_eq!(span.transcription, expected);
        }
        assert_eq!(spans[1].kind, "heading");
    }
    Ok(())
}
