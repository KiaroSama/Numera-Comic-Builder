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
