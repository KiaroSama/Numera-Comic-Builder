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

#[test]
fn text_alongside_scans_still_requires_an_image_decision() -> Result<()> {
    use base64::{Engine, engine::general_purpose::STANDARD};

    let temp = tempdir()?;
    fs::write(temp.path().join("scan.png"), SCAN)?;
    let html = b"<html><body><h1>Chapter seven</h1><img src='scan.png'/></body></html>";
    for format in ["docx", "rtf", "html", "epub", "fb2"] {
        let source = temp.path().join(format!("chapter.{format}"));
        let project = temp.path().join(format!("book-{format}"));
        match format {
            "docx" => docx(
                &source,
                r#"<w:p><w:r><w:t>Chapter seven</w:t></w:r></w:p>
                <w:p><w:r><w:drawing><wp:inline><a:graphic><a:graphicData>
                <pic:pic><pic:blipFill><a:blip r:embed="scan"/></pic:blipFill></pic:pic>
                </a:graphicData></a:graphic></wp:inline></w:drawing></w:r></w:p>"#,
                Some(SCAN),
            )?,
            "rtf" => {
                scanned_document(&source, format, SCAN)?;
                let rtf = fs::read_to_string(&source)?.replacen(
                    r"\ansi",
                    r"\ansi Chapter seven\par",
                    1,
                );
                fs::write(&source, rtf)?;
            }
            "html" => fs::write(&source, html)?,
            "epub" => archive(&source, &[
                ("META-INF/container.xml", b"<container><rootfile full-path='book.opf'/></container>"),
                ("book.opf", b"<package><manifest><item id='c' href='chapter.xhtml'/></manifest><spine><itemref idref='c'/></spine></package>"),
                ("chapter.xhtml", html),
                ("scan.png", SCAN),
            ])?,
            "fb2" => fs::write(&source, format!(
                r##"<FictionBook xmlns="http://www.gribuser.ru/xml/fictionbook/2.0" xmlns:l="http://www.w3.org/1999/xlink"><body><section><p>Chapter seven</p><image l:href="#scan"/></section></body><binary id="scan" content-type="image/png">{}</binary></FictionBook>"##,
                STANDARD.encode(SCAN)
            ))?,
            _ => unreachable!(),
        }
        import(&source, &project, 1, None)?;
        let index = inspect(&project)?;
        let page = &index.pages[0];
        assert_eq!(index.extraction_status, "needs_review", "{format}");
        assert_eq!(page.spans[0].transcription, "Chapter seven", "{format}");
        assert_eq!(page.review_regions.len(), 1, "{format}");
        let region = &page.review_regions[0];
        assert_eq!(
            region.locator["asset"], page.illustrations[0].asset,
            "{format}"
        );
        let receipt = temp.path().join("mixed-review.json");
        fs::write(
            &receipt,
            serde_json::to_vec(&json!({
                "source_digest": index.source_digest, "region_id": region.id,
                "reviewer": "Reader", "method":"Visual reading", "disposition":"transcribed",
                "transcription": SCAN_TEXT, "additional_text":true,
            }))?,
        )?;
        apply_ocr(&project, &receipt)?;
        import(&source, &project, 1, None)?;
        let reviewed = inspect(&project)?;
        assert_eq!(reviewed.extraction_status, "extracted", "{format}");
        assert_eq!(
            reviewed.pages[0].spans[1].transcription, SCAN_TEXT,
            "{format}"
        );
    }
    Ok(())
}

#[test]
fn html_receipts_reject_changed_linked_bytes_and_retry_unchanged_reviews() -> Result<()> {
    let temp = tempdir()?;
    let source = temp.path().join("chapter.html");
    let image = temp.path().join("scan.png");
    let book = temp.path().join("book");
    let receipt = temp.path().join("review.json");
    fs::write(&source, "<html><body><img src='scan.png'></body></html>")?;
    fs::write(&image, SCAN)?;
    import(&source, &book, 1, None)?;
    let dir = book.join("sources/extraction");
    let (revision, mut legacy) = builder_store::current::<builder_io::SourceIndex>(&dir)?;
    // Before image evidence was bound to the ID, an image-only HTML page used this ordinal.
    legacy.pages[0].review_regions[0].id = "p000001-r0001".into();
    legacy.pages[0].review_regions[0].reason = "No textual narrative in markup".into();
    legacy.pages[0].review_regions[0].locator = json!({"member":"chapter.html"});
    legacy.pages[0].image_positions.clear();
    builder_store::publish(&dir, &legacy, Some(&revision))?;
    fs::write(
        &receipt,
        serde_json::to_vec(&json!({
            "source_digest":legacy.source_digest, "region_id":"p000001-r0001",
            "reviewer":"Reader", "method":"Visual reading", "disposition":"transcribed",
            "transcription":SCAN_TEXT,
        }))?,
    )?;
    apply_ocr(&book, &receipt)?;
    import(&source, &book, 1, None)?;
    apply_ocr(&book, &receipt)?;
    let reviewed = inspect(&book)?;
    let same_region = &reviewed.pages[0].review_regions[0];
    assert_eq!(reviewed.extraction_status, "extracted");
    assert_eq!(reviewed.pages[0].spans[0].transcription, SCAN_TEXT);
    let new_receipt = temp.path().join("new-receipt.json");
    fs::write(
        &new_receipt,
        serde_json::to_vec(&json!({
            "source_digest":reviewed.source_digest, "region_id":same_region.id,
            "reviewer":"New reader", "method":"Visual reading", "disposition":"blank",
        }))?,
    )?;
    image::GrayImage::from_pixel(12, 12, image::Luma([255])).save(&image)?;
    import(&source, &book, 1, None)?;
    let changed = inspect(&book)?;
    assert_eq!(changed.source_digest, reviewed.source_digest);
    assert_ne!(
        changed.pages[0].illustrations[0].asset,
        reviewed.pages[0].illustrations[0].asset
    );
    assert_ne!(changed.pages[0].review_regions[0].id, same_region.id);
    assert_eq!(changed.extraction_status, "blocked_capability");
    assert!(apply_ocr(&book, &receipt).is_err());
    assert!(apply_ocr(&book, &new_receipt).is_err());
    assert!(inspect(&book)?.pages[0].spans.is_empty());
    Ok(())
}

#[test]
fn fb2_body_opening_and_table_cells_preserve_order_and_range_numbers() -> Result<()> {
    let temp = tempdir()?;
    let fb2 = b"<FictionBook xmlns='http://www.gribuser.ru/xml/fictionbook/2.0'><body><title><p>Book one.</p></title><epigraph><p>Before the bell.</p></epigraph><section><p>The map.</p><table><tr><th>Gate</th><td>West <strong>tower</strong>.</td></tr></table></section><section><p>Day two.</p></section></body><body name='notes'><title><p>Notes</p></title><section><p>The tower is locked.</p></section></body></FictionBook>";
    for ext in ["fb2", "fb2.zip"] {
        let path = temp.path().join(format!("story.{ext}"));
        if ext == "fb2" {
            fs::write(&path, fb2)?;
        } else {
            archive(&path, &[("story.fb2", fb2)])?;
        }
        let book = temp.path().join(format!("book-{ext}"));
        import(&path, &book, 1, None)?;
        let full = inspect(&book)?;
        let text = |p: &builder_io::SourcePage| {
            p.spans
                .iter()
                .map(|s| s.transcription.clone())
                .collect::<Vec<_>>()
        };
        assert_eq!(full.total_pages, 3);
        assert_eq!(
            text(&full.pages[0]),
            [
                "Book one.",
                "Before the bell.",
                "The map.",
                "Gate",
                "West tower."
            ]
        );
        assert_eq!(text(&full.pages[2]), ["Notes", "The tower is locked."]);
        import(&path, &book, 2, Some(2))?;
        let selected = inspect(&book)?;
        assert_eq!(selected.selected_range, [2, 2]);
        assert_eq!(text(&selected.pages[0]), ["Day two."]);
    }
    Ok(())
}

#[test]
fn a_review_survives_importing_a_disjoint_range_of_the_same_source() -> Result<()> {
    let temp = tempdir()?;
    let folder = temp.path().join("scans");
    fs::create_dir(&folder)?;
    fs::write(folder.join("1.png"), SCAN)?;
    fs::write(folder.join("2.png"), SCAN)?;
    let book = temp.path().join("book");
    let receipt = temp.path().join("review.json");
    import(&folder, &book, 1, Some(1))?;
    let first = inspect(&book)?;
    fs::write(
        &receipt,
        serde_json::to_vec(&json!({
            "source_digest":first.source_digest, "region_id":first.pages[0].review_regions[0].id,
            "reviewer":"Reader", "method":"Visual reading", "disposition":"transcribed",
            "transcription":SCAN_TEXT,
        }))?,
    )?;
    apply_ocr(&book, &receipt)?;
    import(&folder, &book, 2, Some(2))?;
    let second = inspect(&book)?;
    assert_eq!(second.pages.len(), 1);
    assert_eq!(second.pages[0].number, 2);
    fs::write(
        &receipt,
        serde_json::to_vec(&json!({
            "source_digest":second.source_digest, "region_id":second.pages[0].review_regions[0].id,
            "reviewer":"Reader", "method":"Visual comparison", "disposition":"illustration_only",
        }))?,
    )?;
    apply_ocr(&book, &receipt)?;
    import(&folder, &book, 1, None)?;
    let restored = inspect(&book)?;
    assert_eq!(restored.extraction_status, "extracted");
    assert_eq!(restored.pages[0].spans[0].transcription, SCAN_TEXT);
    assert!(restored.pages[1].spans.is_empty());
    import(&folder, &book, 2, Some(2))?;
    image::GrayImage::from_pixel(8, 8, image::Luma([64])).save(folder.join("1.png"))?;
    import(&folder, &book, 1, Some(1))?;
    let other = inspect(&book)?;
    assert_ne!(other.source_digest, restored.source_digest);
    assert!(other.pages[0].spans.is_empty());
    Ok(())
}

#[test]
fn changing_one_linked_html_image_preserves_the_other_transcription() -> Result<()> {
    let temp = tempdir()?;
    let book = temp.path().join("book");
    let source = temp.path().join("story.html");
    fs::write(
        &source,
        "<p>Chapter seven</p><img src='a.png'><img src='b.png'>",
    )?;
    for file in ["a.png", "b.png"] {
        fs::write(temp.path().join(file), SCAN)?;
    }
    import(&source, &book, 1, None)?;
    let old = inspect(&book)?;
    let decisions: Vec<_> = old.pages[0]
        .review_regions
        .iter()
        .zip(["First", "Second"])
        .map(|(region, text)| {
            json!({"source_digest":old.source_digest,"region_id":region.id,
            "reviewer":"Reader", "method":"Visual reading", "disposition":"transcribed",
            "transcription":text, "additional_text":true})
        })
        .collect();
    assert_eq!(decisions.len(), 2);
    let receipt = temp.path().join("reviews.json");
    fs::write(&receipt, serde_json::to_vec(&decisions)?)?;
    apply_ocr(&book, &receipt)?;
    let old = inspect(&book)?;
    let second_id = &old.pages[0].spans[2].id;
    image::GrayImage::from_pixel(3, 3, image::Luma([64])).save(temp.path().join("a.png"))?;
    import(&source, &book, 1, None)?;
    let changed = inspect(&book)?;
    let page = &changed.pages[0];
    assert_eq!(page.spans.len(), 2);
    assert_eq!(page.spans[1].transcription, "Second");
    assert_eq!(page.spans[1].id, *second_id);
    assert!(page.review_regions[0].resolution.is_none());
    assert!(page.review_regions[1].resolution.is_some());
    let mut updated = decisions[0].clone();
    updated["region_id"] = json!(page.review_regions[0].id);
    updated["transcription"] = json!("Revised first image");
    fs::write(&receipt, serde_json::to_vec(&updated)?)?;
    apply_ocr(&book, &receipt)?;
    let final_index = inspect(&book)?;
    assert_eq!(final_index.extraction_status, "extracted");
    assert_ne!(
        final_index.pages[0].spans[1].id,
        final_index.pages[0].spans[2].id
    );
    assert_eq!(
        final_index.pages[0].spans[1].transcription,
        "Revised first image"
    );
    assert_eq!(final_index.pages[0].spans[2].id, *second_id);
    import(&source, &book, 1, None)?;
    assert_eq!(
        serde_json::to_value(inspect(&book)?)?,
        serde_json::to_value(final_index)?
    );
    Ok(())
}

#[test]
fn adjacent_inline_scans_read_between_their_native_words() -> Result<()> {
    use base64::{Engine, engine::general_purpose::STANDARD};
    let temp = tempdir()?;
    fs::write(temp.path().join("scan.png"), SCAN)?;
    let html = b"<html><body><p>Open <img src='scan.png'/><img src='scan.png'/> close.</p><p>Next.</p></body></html>";
    for format in ["html", "epub", "docx", "rtf", "fb2"] {
        let source = temp.path().join(format!("chapter.{format}"));
        let project = temp.path().join(format!("book-{format}"));
        match format {
            "html" => fs::write(&source, html)?,
            "epub" => archive(&source, &[
                ("META-INF/container.xml", b"<container><rootfile full-path='book.opf'/></container>"),
                ("book.opf", b"<package><manifest><item id='c' href='chapter.xhtml'/></manifest><spine><itemref idref='c'/></spine></package>"),
                ("chapter.xhtml", html), ("scan.png", SCAN),
            ])?,
            "docx" => {
                let image = r#"<w:r><w:drawing><wp:inline><a:graphic><a:graphicData><pic:pic><pic:blipFill><a:blip r:embed="scan"/></pic:blipFill></pic:pic></a:graphicData></a:graphic></wp:inline></w:drawing></w:r>"#;
                docx(&source, &format!(r#"<w:p><w:r><w:t xml:space="preserve">Open </w:t></w:r>{image}{image}<w:r><w:t xml:space="preserve"> close.</w:t></w:r></w:p><w:p><w:r><w:t>Next.</w:t></w:r></w:p>"#), Some(SCAN))?;
            }
            "rtf" => {
                let mut pict = String::from(r"{\pict\pngblip ");
                for byte in SCAN { write!(pict, "{byte:02x}")?; }
                pict.push('}');
                fs::write(&source, format!(r"{{\rtf1\ansi Open {pict}{pict} close.\par Next.}}"))?;
            }
            "fb2" => fs::write(&source, format!(r##"<FictionBook xmlns="http://www.gribuser.ru/xml/fictionbook/2.0" xmlns:l="http://www.w3.org/1999/xlink"><body><section><p>Open <image l:href="#scan"/><image l:href="#scan"/> close.</p><p>Next.</p></section></body><binary id="scan" content-type="image/png">{}</binary></FictionBook>"##, STANDARD.encode(SCAN)))?,
            _ => unreachable!(),
        }
        import(&source, &project, 1, None)?;
        let index = inspect(&project)?;
        let page = &index.pages[0];
        let receipts: Vec<_> = page.review_regions.iter().zip(["Sign A.", "Sign B."]).map(|(r,t)| json!({
            "source_digest":index.source_digest,"region_id":r.id,"reviewer":"Reader","method":"Visual reading",
            "disposition":"transcribed","transcription":t,"additional_text":true
        })).rev().collect();
        assert_eq!(receipts.len(), 2, "{format}");
        let path = temp.path().join("reverse-receipts.json");
        fs::write(&path, serde_json::to_vec(&receipts)?)?;
        apply_ocr(&project, &path)?;
        let read = inspect(&project)?;
        let ordered = |page: &builder_io::SourcePage| {
            page.spans
                .iter()
                .map(|s| s.transcription.trim().to_owned())
                .collect::<Vec<_>>()
        };
        assert_eq!(
            ordered(&read.pages[0]),
            ["Open", "Sign A.", "Sign B.", "close.", "Next."],
            "{format}"
        );
        assert_eq!(read.pages[0].spans[4].id, "p000001-s00002", "{format}");
        import(&source, &project, 1, None)?;
        assert_eq!(
            serde_json::to_value(inspect(&project)?)?,
            serde_json::to_value(&read)?,
            "{format}"
        );
    }
    Ok(())
}

#[test]
fn image_only_markup_requires_a_decision_for_each_occurrence() -> Result<()> {
    use base64::{Engine, engine::general_purpose::STANDARD};
    let temp = tempdir()?;
    fs::write(temp.path().join("scan.png"), SCAN)?;
    let html = b"<html><body><img src='scan.png'/><img src='scan.png'/></body></html>";
    for format in ["html", "epub", "fb2"] {
        let source = temp.path().join(format!("chapter.{format}"));
        let project = temp.path().join(format!("book-{format}"));
        match format {
            "html" => fs::write(&source, html)?,
            "epub" => archive(&source, &[
                ("META-INF/container.xml", b"<container><rootfile full-path='book.opf'/></container>"),
                ("book.opf", b"<package><manifest><item id='c' href='chapter.xhtml'/></manifest><spine><itemref idref='c'/></spine></package>"),
                ("chapter.xhtml", html), ("scan.png", SCAN),
            ])?,
            "fb2" => fs::write(&source, format!(r##"<FictionBook xmlns="http://www.gribuser.ru/xml/fictionbook/2.0" xmlns:l="http://www.w3.org/1999/xlink"><body><section><image l:href="#scan"/><image l:href="#scan"/></section></body><binary id="scan" content-type="image/png">{}</binary></FictionBook>"##, STANDARD.encode(SCAN)))?,
            _ => unreachable!(),
        }
        import(&source, &project, 1, None)?;
        let index = inspect(&project)?;
        let regions = &index.pages[0].review_regions;
        assert_eq!(regions.len(), 2, "{format}");
        assert_ne!(regions[0].id, regions[1].id);
        let obsolete = temp.path().join("aggregate.json");
        fs::write(
            &obsolete,
            serde_json::to_vec(&json!({"source_digest":index.source_digest,
            "region_id":"p000001-r0001","reviewer":"Reader","method":"Visual inspection","disposition":"illustration_only"}))?,
        )?;
        assert!(apply_ocr(&project, &obsolete).is_err(), "{format}");
        for (i, region) in regions.iter().enumerate() {
            let path = temp.path().join("classify.json");
            fs::write(
                &path,
                serde_json::to_vec(&json!({"source_digest":index.source_digest,
                "region_id":region.id,"reviewer":"Reader","method":"Visual inspection","disposition":"illustration_only"}))?,
            )?;
            apply_ocr(&project, &path)?;
            import(&source, &project, 1, None)?;
            let checked = inspect(&project)?;
            assert_eq!(
                checked.pages[0]
                    .review_regions
                    .iter()
                    .filter(|r| r.resolution.is_none())
                    .count(),
                1 - i,
                "{format}"
            );
            assert_eq!(checked.extraction_status == "extracted", i == 1, "{format}");
        }
    }
    Ok(())
}

#[path = "document_review/inline.rs"]
mod inline;

#[path = "document_review/markup.rs"]
mod markup;

#[path = "document_review/chapters.rs"]
mod chapters;
#[path = "document_review/corrections.rs"]
mod corrections;
#[path = "document_review/word.rs"]
mod word;
