use anyhow::Result;
use builder_io::{apply_ocr, import, inspect};
use serde_json::json;
use std::{
    fmt::Write as _,
    fs,
    io::{Cursor, Write as _},
    path::Path,
};
use tempfile::tempdir;
use zip::{CompressionMethod, ZipWriter, write::SimpleFileOptions};

const SCAN: &[u8] = include_bytes!("fixtures/reaudit-readable-scan.png");
const SCAN_TEXT: &str = "Chapter 1.\nShe opened the gate.\nThe warning bell rang twice.";
const DOCX_TYPES: &[u8] = br#"<Types xmlns="http://schemas.openxmlformats.org/package/2006/content-types">
<Default Extension="rels" ContentType="application/vnd.openxmlformats-package.relationships+xml"/>
<Default Extension="xml" ContentType="application/xml"/>
<Default Extension="png" ContentType="image/png"/>
<Override PartName="/word/document.xml" ContentType="application/vnd.openxmlformats-officedocument.wordprocessingml.document.main+xml"/>
</Types>"#;
const DOCX_ROOT_RELS: &[u8] = br#"<Relationships xmlns="http://schemas.openxmlformats.org/package/2006/relationships">
<Relationship Id="document" Type="http://schemas.openxmlformats.org/officeDocument/2006/relationships/officeDocument" Target="word/document.xml"/>
</Relationships>"#;
const DOCX_IMG_RELS: &[u8] = br#"<Relationships xmlns="http://schemas.openxmlformats.org/package/2006/relationships">
<Relationship Id="scan" Type="http://schemas.openxmlformats.org/officeDocument/2006/relationships/image" Target="media/scan.png"/>
</Relationships>"#;

fn archive(path: &Path, entries: &[(&str, &[u8])]) -> Result<()> {
    let mut writer = ZipWriter::new(Cursor::new(Vec::new()));
    let options = SimpleFileOptions::default().compression_method(CompressionMethod::Stored);
    for (name, contents) in entries {
        writer.start_file(*name, options)?;
        writer.write_all(contents)?;
    }
    fs::write(path, writer.finish()?.into_inner())?;
    Ok(())
}

fn docx(path: &Path, body: &str, scan: Option<&[u8]>) -> Result<()> {
    let document = format!(
        r#"<w:document xmlns:w="http://schemas.openxmlformats.org/wordprocessingml/2006/main"
 xmlns:r="http://schemas.openxmlformats.org/officeDocument/2006/relationships"
 xmlns:a="http://schemas.openxmlformats.org/drawingml/2006/main"
 xmlns:wp="http://schemas.openxmlformats.org/drawingml/2006/wordprocessingDrawing"
 xmlns:pic="http://schemas.openxmlformats.org/drawingml/2006/picture"
 xmlns:v="urn:schemas-microsoft-com:vml">
 <w:body>{body}</w:body></w:document>"#
    );
    let mut entries = vec![
        ("[Content_Types].xml", DOCX_TYPES),
        ("_rels/.rels", DOCX_ROOT_RELS),
        ("word/document.xml", document.as_bytes()),
    ];
    if let Some(scan) = scan {
        entries.extend([
            ("word/_rels/document.xml.rels", DOCX_IMG_RELS),
            ("word/media/scan.png", scan),
        ]);
    }
    archive(path, &entries)
}

fn scanned_document(path: &Path, format: &str, scan: &[u8]) -> Result<()> {
    match format {
        "docx" => docx(
            path,
            r#"<w:p><w:r><w:drawing><wp:inline>
<wp:extent cx="5029200" cy="2057400"/>
<wp:docPr id="1" name="Narrative scan"/>
<a:graphic><a:graphicData uri="http://schemas.openxmlformats.org/drawingml/2006/picture">
<pic:pic>
<pic:nvPicPr><pic:cNvPr id="0" name="scan.png"/><pic:cNvPicPr/></pic:nvPicPr>
<pic:blipFill><a:blip r:embed="scan"/><a:stretch><a:fillRect/></a:stretch></pic:blipFill>
<pic:spPr><a:xfrm><a:off x="0" y="0"/><a:ext cx="5029200" cy="2057400"/></a:xfrm>
<a:prstGeom prst="rect"><a:avLst/></a:prstGeom></pic:spPr>
</pic:pic>
</a:graphicData></a:graphic></wp:inline></w:drawing></w:r></w:p>"#,
            Some(scan),
        ),
        "rtf" => {
            let mut text = String::from(
                r"{\rtf1\ansi{\pict\pngblip\picw1100\pich450\picwgoal7920\pichgoal3240 ",
            );
            for byte in scan {
                write!(text, "{byte:02x}")?;
            }
            text.push_str("}}");
            fs::write(path, text)?;
            Ok(())
        }
        _ => anyhow::bail!("Unsupported fixture format: {format}"),
    }
}

#[test]
fn image_only_documents_keep_source_evidence_and_require_review() -> Result<()> {
    let tmp = tempdir()?;
    for format in ["docx", "rtf"] {
        let input = tmp.path().join(format!("scan.{format}"));
        let book = tmp.path().join(format!("book-{format}"));
        let receipt = tmp.path().join(format!("receipt-{format}.json"));
        scanned_document(&input, format, SCAN)?;
        import(&input, &book, 1, None)?;
        let index = inspect(&book)?;
        let page = &index.pages[0];
        assert_eq!(index.extraction_status, "blocked_capability", "{format}");
        assert!(page.spans.is_empty());
        assert_eq!(page.illustrations.len(), 1);
        assert_eq!(page.review_regions.len(), 1);
        let illustration = &page.illustrations[0];
        let region = &page.review_regions[0];
        assert_eq!(region.locator["asset"], illustration.asset);
        assert_eq!(region.locator["source"], illustration.locator);
        assert_eq!(
            fs::read(book.join("assets/sha256").join(&illustration.asset))?,
            SCAN
        );
        assert_eq!(fs::read(book.join(index.original_path))?, fs::read(&input)?);
        let mut decision = json!({
            "source_digest": index.source_digest,
            "region_id": region.id,
            "reviewer": "Test editor",
            "method": "Visual reading",
            "disposition": "transcribed",
            "transcription": SCAN_TEXT
        });
        fs::write(&receipt, serde_json::to_vec(&decision)?)?;
        apply_ocr(&book, &receipt)?;
        import(&input, &book, 1, None)?;
        let reviewed = inspect(&book)?;
        assert_eq!(reviewed.extraction_status, "extracted");
        assert_eq!(reviewed.pages[0].spans[0].transcription, SCAN_TEXT);
        assert!(reviewed.pages[0].review_regions[0].resolution.is_some());

        let mut edited = image::load_from_memory(SCAN)?.to_rgba8();
        edited.get_pixel_mut(0, 0).0[0] ^= 1;
        let mut changed = Cursor::new(Vec::new());
        image::DynamicImage::ImageRgba8(edited).write_to(&mut changed, image::ImageFormat::Png)?;
        scanned_document(&input, format, changed.get_ref())?;
        import(&input, &book, 1, None)?;
        let changed = inspect(&book)?;
        assert_ne!(
            changed.pages[0].illustrations[0].asset,
            reviewed.pages[0].illustrations[0].asset
        );
        assert_eq!(changed.extraction_status, "blocked_capability");
        assert!(changed.pages[0].review_regions[0].resolution.is_none());
        assert!(apply_ocr(&book, &receipt).is_err());
        decision["source_digest"] = json!(changed.source_digest);
        decision["region_id"] = json!(changed.pages[0].review_regions[0].id);
        decision["disposition"] = json!("illustration_only");
        decision["transcription"] = serde_json::Value::Null;
        fs::write(&receipt, serde_json::to_vec(&decision)?)?;
        apply_ocr(&book, &receipt)?;
        import(&input, &book, 1, None)?;
        let illustrated = inspect(&book)?;
        assert_eq!(illustrated.extraction_status, "extracted");
        assert!(illustrated.pages[0].spans.is_empty());
        assert_eq!(
            illustrated.pages[0].review_regions[0]
                .resolution
                .as_ref()
                .map(|resolution| &resolution["disposition"]),
            Some(&json!("illustration_only"))
        );
    }
    Ok(())
}

#[test]
fn docx_textbox_order_preserves_intentional_repetition() -> Result<()> {
    let tmp = tempdir()?;
    let input = tmp.path().join("textbox.docx");
    let book = tmp.path().join("book");
    docx(
        &input,
        r#"<w:p><w:r><w:t xml:space="preserve">She reads the note: </w:t></w:r>
<w:r><w:pict><v:rect style="width:200pt;height:50pt"><v:textbox><w:txbxContent>
<w:p><w:r><w:t>Meet me at dawn.</w:t></w:r></w:p>
</w:txbxContent></v:textbox></v:rect></w:pict></w:r></w:p>
<w:p><w:r><w:t>Meet me at dawn.</w:t></w:r></w:p>"#,
        None,
    )?;
    import(&input, &book, 1, None)?;
    let index = inspect(&book)?;
    let page = &index.pages[0];
    let text: Vec<_> = page
        .spans
        .iter()
        .map(|span| span.transcription.as_str())
        .collect();
    assert_eq!(
        text,
        [
            "She reads the note: ",
            "Meet me at dawn.",
            "Meet me at dawn."
        ]
    );
    assert_eq!(page.spans[1].locator["anchor_paragraph"], 1);
    assert_ne!(page.spans[1].locator, page.spans[2].locator);
    assert!(page.review_regions.is_empty());
    Ok(())
}

#[test]
fn floating_docx_textbox_requires_reading_order_review() -> Result<()> {
    let tmp = tempdir()?;
    let input = tmp.path().join("floating.docx");
    let book = tmp.path().join("book");
    docx(
        &input,
        r#"<w:p><w:r><w:t>Look in the margin.</w:t></w:r>
<w:r><w:pict><v:rect style="position:absolute;left:3pt;top:2pt"><v:textbox><w:txbxContent>
<w:p><w:r><w:t>Remember the key.</w:t></w:r></w:p>
</w:txbxContent></v:textbox></v:rect></w:pict></w:r></w:p>"#,
        None,
    )?;
    import(&input, &book, 1, None)?;
    let index = inspect(&book)?;
    assert_eq!(index.extraction_status, "needs_review");
    let page = &index.pages[0];
    assert_eq!(page.spans[1].transcription, "Remember the key.");
    assert_eq!(
        page.review_regions[0].locator["scope"],
        "text_reading_order"
    );
    Ok(())
}

#[test]
fn epub_ruby_keeps_annotations_separate_and_supports_reviewed_base_text() -> Result<()> {
    let tmp = tempdir()?;
    let input = tmp.path().join("ruby.epub");
    let book = tmp.path().join("book");
    archive(
        &input,
        &[
            ("mimetype", b"application/epub+zip"),
            ("META-INF/container.xml", br#"<container xmlns="urn:oasis:names:tc:opendocument:xmlns:container" version="1.0"><rootfiles><rootfile full-path="OPS/book.opf" media-type="application/oebps-package+xml"/></rootfiles></container>"#),
            ("OPS/book.opf", br#"<package xmlns="http://www.idpf.org/2007/opf" version="3.0" unique-identifier="id"><metadata xmlns:dc="http://purl.org/dc/elements/1.1/"><dc:identifier id="id">urn:example:ruby</dc:identifier><dc:title>Ruby fixture</dc:title><dc:language>ja</dc:language><meta property="dcterms:modified">2026-12-03T00:00:00Z</meta></metadata><manifest><item id="nav" href="nav.xhtml" media-type="application/xhtml+xml" properties="nav"/><item id="chapter" href="chapter.xhtml" media-type="application/xhtml+xml"/></manifest><spine><itemref idref="chapter"/></spine></package>"#),
            ("OPS/nav.xhtml", br#"<html xmlns="http://www.w3.org/1999/xhtml" xmlns:epub="http://www.idpf.org/2007/ops"><head><title>Contents</title></head><body><nav epub:type="toc"><h1>Contents</h1><ol><li><a href="chapter.xhtml">Chapter</a></li></ol></nav></body></html>"#),
            ("OPS/chapter.xhtml", r#"<html xmlns="http://www.w3.org/1999/xhtml" xml:lang="ja"><head><title>Chapter</title></head><body><p><ruby><rb>東</rb><rb>京</rb><rp>(</rp><rt>とうきょう</rt><rp>)</rp></ruby>へ向かった。</p><p>Diary: <ruby>未来<rt>あした</rt></ruby>だ。</p></body></html>"#.as_bytes()),
        ],
    )?;
    import(&input, &book, 1, None)?;
    let index = inspect(&book)?;
    assert_eq!(fs::read(book.join(index.original_path))?, fs::read(&input)?);
    assert_eq!(index.extraction_status, "needs_review");
    let page = &index.pages[0];
    assert_eq!(page.spans[0].transcription, "東京へ向かった。");
    assert_eq!(page.spans[1].transcription, "Diary: 未来だ。");
    let first = &page.spans[0].locator["ruby"][0];
    let second = &page.spans[1].locator["ruby"][0];
    assert_eq!(first["base"], "東京");
    assert_eq!(first["annotations"], json!(["とうきょう"]));
    assert_eq!(first["fallback"], json!(["(", ")"]));
    assert_eq!(second["base"], "未来");
    assert_eq!(second["annotations"], json!(["あした"]));
    let candidate = &page.reading_candidates[0];
    assert_eq!(candidate.text, "東京へ向かった。\nDiary: 未来だ。");
    assert_eq!(
        candidate.source_span_ids,
        [page.spans[0].id.clone(), page.spans[1].id.clone()]
    );
    let receipt = tmp.path().join("ruby-receipt.json");
    fs::write(
        &receipt,
        serde_json::to_vec(&json!({
            "source_digest": index.source_digest,
            "region_id": page.review_regions[0].id,
            "reviewer": "Test editor",
            "method": "Bilingual review",
            "disposition": "reviewed_candidate",
            "candidate_sha256": candidate.sha256
        }))?,
    )?;
    apply_ocr(&book, &receipt)?;
    import(&input, &book, 1, None)?;
    let reviewed = inspect(&book)?;
    assert_eq!(reviewed.extraction_status, "extracted");
    assert_eq!(reviewed.pages[0].spans[0].transcription, candidate.text);
    assert_eq!(reviewed.pages[0].spans[1].locator["ruby"][0], *first);
    Ok(())
}
