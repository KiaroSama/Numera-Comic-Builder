use super::*;

const CONTAINER: &[u8] =
    br#"<container><rootfiles><rootfile full-path="OPS/book.opf"/></rootfiles></container>"#;

fn epub(path: &Path, manifest: &str, spine: &str, files: &[(&str, &[u8])]) -> Result<()> {
    let opf = format!(
        r#"<package xmlns="http://www.idpf.org/2007/opf" xmlns:x="urn:extras">
      <metadata><x:itemref idref="unrelated"/><x:item id="unrelated" href="extra.xhtml"/></metadata>
      <manifest>{manifest}</manifest><spine>{spine}</spine></package>"#
    );
    let mut entries = vec![
        ("META-INF/container.xml", CONTAINER),
        ("OPS/book.opf", opf.as_bytes()),
        ("OPS/extra.xhtml", b"<p>Ignore this metadata</p>".as_slice()),
    ];
    entries.extend_from_slice(files);
    archive(path, &entries)
}

#[test]
fn epub_follows_real_spine_and_fallback_links_without_renumbering() -> Result<()> {
    let dir = tempdir()?;
    let input = dir.path().join("book.epub");
    let book = dir.path().join("project");
    epub(
        &input,
        r#"<item id="a" href="story.bin" media-type="application/x-novel" fallback="b"/>
           <item id="b" href="second.bin" media-type="application/x-alt" fallback="c"/>
           <item id="c" href="text/section%201.xhtml" media-type="application/xhtml+xml"/>
           <item id="d" href="extra.xhtml" media-type="application/xhtml+xml"/>"#,
        r#"<itemref idref="a"/><itemref idref="d" linear="no"/><itemref idref="a"/>"#,
        &[
            ("OPS/story.bin", b"Invalid narrative"),
            ("OPS/second.bin", b"Wrong alternate"),
            (
                "OPS/text/section 1.xhtml",
                b"<html><body><p>Correct chapter</p></body></html>",
            ),
        ],
    )?;
    import(&input, &book, 1, None)?;
    let index = inspect(&book)?;
    assert_eq!(index.total_pages, 3);
    assert_eq!(
        index
            .pages
            .iter()
            .map(|page| page.spans[0].transcription.as_str())
            .collect::<Vec<_>>(),
        ["Correct chapter", "Ignore this metadata", "Correct chapter"]
    );
    assert!(index.pages[0].locator.contains("text/section 1.xhtml"));
    assert!(!index.pages[0].warnings.is_empty());
    assert!(
        index.pages[1]
            .warnings
            .iter()
            .any(|w| w.contains("auxiliary"))
    );
    import(&input, &book, 3, Some(3))?;
    let selected = inspect(&book)?;
    assert_eq!(selected.pages.len(), 1);
    assert_eq!(selected.pages[0].number, 3);
    assert_eq!(selected.pages[0].spans[0].transcription, "Correct chapter");
    Ok(())
}

#[test]
fn invalid_epub_fallback_chains_leave_the_previous_revision_intact() -> Result<()> {
    let dir = tempdir()?;
    let input = dir.path().join("book.epub");
    let book = dir.path().join("project");
    let path = book.join("sources/extraction");
    fs::write(dir.path().join("previous.txt"), "Previous")?;
    import(&dir.path().join("previous.txt"), &book, 1, None)?;
    let revision = builder_store::current::<builder_io::SourceIndex>(&path)?.0;
    for target in ["a", "missing", "b", "end"] {
        epub(
            &input,
            &format!(
                r#"<item id="a" href="a.bin" media-type="application/x-novel" fallback="{target}"/>
              <item id="b" href="b.bin" media-type="application/x-alt" fallback="a"/>
              <item id="end" href="b.bin" media-type="application/x-alt"/>"#
            ),
            "<itemref idref='a'/>",
            &[("OPS/a.bin", b"Bad"), ("OPS/b.bin", b"Wrong")],
        )?;
        let error = import(&input, &book, 1, None).unwrap_err();
        assert!(format!("{error:#}").to_lowercase().contains("fallback"));
        assert_eq!(
            revision,
            builder_store::current::<builder_io::SourceIndex>(&path)?.0
        );
    }
    Ok(())
}

#[test]
fn epub_media_type_supports_extensionless_scans_and_one_review_for_undecoded_images() -> Result<()>
{
    let dir = tempdir()?;
    let input = dir.path().join("book.epub");
    let book = dir.path().join("project");
    let package = br#"<package><manifest><item id="a" href="page" media-type="image/png"/>
        <item id="b" href="damaged.png" media-type="image/png"/></manifest>
        <spine><itemref idref="a"/><itemref idref="b"/></spine></package>"#;
    archive(
        &input,
        &[
            ("META-INF/container.xml", CONTAINER),
            ("OPS/book.opf", package),
            ("OPS/page", SCAN),
            ("OPS/damaged.png", b"incomplete"),
        ],
    )?;
    import(&input, &book, 2, Some(2))?;
    let selected = inspect(&book)?;
    assert_eq!(selected.pages[0].review_regions.len(), 1);
    assert_eq!(
        selected.pages[0].image_positions[0].evidence_id,
        selected.pages[0].review_regions[0].id
    );
    import(&input, &book, 1, Some(1))?;
    let index = inspect(&book)?;
    let page = &index.pages[0];
    assert!(page.spans.is_empty());
    assert_eq!(page.illustrations.len(), 1);
    assert_eq!(page.review_regions.len(), 1);
    assert_eq!(page.illustrations[0].asset, builder_store::digest(SCAN));
    assert_eq!(page.image_positions.len(), 1);
    assert_eq!(
        page.review_regions[0].locator["illustration_id"],
        page.image_positions[0].evidence_id
    );
    assert_eq!(
        page.review_regions[0].locator["asset"],
        page.illustrations[0].asset
    );
    Ok(())
}

#[test]
fn empty_xml_elements_cannot_swallow_rest_of_xhtml_chapters() -> Result<()> {
    check_xhtml_body("")
}

#[test]
fn a_doctype_does_not_let_an_empty_script_hide_the_xhtml_body() -> Result<()> {
    for prolog in [
        "<!DOCTYPE html>",
        r#"<!DOCTYPE html [<!-- ]> --><?reader ]>?><!ELEMENT html ANY><!ENTITY unused "x>y">]>"#,
        r#"<?xml version="1.0"?><!-- <!DOCTYPE decoy> --><?reader flag?><!DOCTYPE html SYSTEM "urn:book:chapter">"#,
        r#"<!DOCTYPE html PUBLIC "-//W3C//DTD XHTML 1.0 Strict//EN" "http://www.w3.org/TR/xhtml1/DTD/xhtml1-strict.dtd">"#,
    ] {
        check_xhtml_body(prolog)?;
    }
    Ok(())
}

fn check_xhtml_body(prolog: &str) -> Result<()> {
    let chapter = format!(
        r#"{prolog}<html xmlns="http://www.w3.org/1999/xhtml"><head><script src="reader.js"/></head><body><p>A<span hidden="hidden"/>B<br/>C</p><p>D<em/>E</p></body></html>"#
    );
    let markup = chapter.as_bytes();
    for format in ["epub", "xhtml"] {
        let dir = tempdir()?;
        let input = dir.path().join(format!("book.{format}"));
        let book = dir.path().join("project");
        if format == "epub" {
            epub(
                &input,
                "<item id='a' href='chapter' media-type='application/xhtml+xml'/>",
                "<itemref idref='a'/>",
                &[("OPS/chapter", markup)],
            )?;
        } else {
            fs::write(&input, markup)?;
        }
        import(&input, &book, 1, None)?;
        let index = inspect(&book)?;
        assert_eq!(
            index.pages[0]
                .spans
                .iter()
                .map(|s| s.transcription.as_str())
                .collect::<Vec<_>>(),
            ["AB\nC", "DE"]
        );
        assert_eq!(
            fs::read(book.join(&index.original_path))?,
            fs::read(&input)?
        );
    }
    Ok(())
}

#[test]
fn fb2_binary_segments_around_comments_all_belong_to_the_same_scan() -> Result<()> {
    use base64::{Engine, engine::general_purpose::STANDARD};
    let data = STANDARD.encode(SCAN);
    let (start, end) = data.split_at(12);
    let xml = format!(
        r##"<FictionBook xmlns:l="http://www.w3.org/1999/xlink"><body><section><p>Start<image l:href="#a"/>End</p></section></body><binary id="a" content-type="image/png">{start}<!-- page scan -->{end}</binary></FictionBook>"##
    );
    for ext in ["fb2", "fb2.zip"] {
        let dir = tempdir()?;
        let input = dir.path().join(format!("book.{ext}"));
        let book = dir.path().join("project");
        if ext == "fb2" {
            fs::write(&input, &xml)?;
        } else {
            archive(&input, &[("chapter.fb2", xml.as_bytes())])?;
        }
        import(&input, &book, 1, None)?;
        let index = inspect(&book)?;
        let page = &index.pages[0];
        assert_eq!(page.illustrations.len(), 1);
        assert_eq!(page.illustrations[0].asset, builder_store::digest(SCAN));
        assert_eq!(page.image_positions[0].preceding_spans, 1);
        assert_eq!(page.review_regions.len(), 1);
    }
    Ok(())
}

#[test]
fn a_reviewed_epub_scan_keeps_its_reading_when_it_gains_an_image_link() -> Result<()> {
    let dir = tempdir()?;
    let input = dir.path().join("scan.epub");
    let book = dir.path().join("project");
    epub(
        &input,
        "<item id='scan' href='scan.png' media-type='image/png'/>",
        "<itemref idref='scan'/>",
        &[("OPS/scan.png", SCAN)],
    )?;
    import(&input, &book, 1, None)?;
    let path = book.join("sources/extraction");
    let (revision, mut old) = builder_store::current::<builder_io::SourceIndex>(&path)?;
    let region = &mut old.pages[0].review_regions[0];
    region.id = "p000001-r0001".into();
    region.reason = "Image-only EPUB spine entry needs transcription or illustration review".into();
    region.locator = json!({"spine":1,"member":"OPS/scan.png"});
    builder_store::publish(&path, &old, Some(&revision))?;
    let receipt = dir.path().join("review.json");
    fs::write(
        &receipt,
        serde_json::to_vec(&json!({
            "source_digest":old.source_digest,"region_id":"p000001-r0001",
            "method":"Visual reading","reviewer":"Reader","disposition":"transcribed",
            "transcription":SCAN_TEXT
        }))?,
    )?;
    apply_ocr(&book, &receipt)?;
    import(&input, &book, 1, None)?;
    let (before, updated) = builder_store::current::<builder_io::SourceIndex>(&path)?;
    let page = &updated.pages[0];
    assert_eq!(page.review_regions.len(), 1);
    assert!(page.review_regions[0].resolution.is_some());
    assert_eq!(page.spans.len(), 1);
    assert_eq!(page.spans[0].transcription, SCAN_TEXT);
    assert_eq!(
        page.spans[0].locator["evidence"]["illustration_id"],
        page.illustrations[0].id
    );
    apply_ocr(&book, &receipt)?;
    import(&input, &book, 1, None)?;
    assert_eq!(
        before,
        builder_store::current::<builder_io::SourceIndex>(&path)?.0
    );
    Ok(())
}
