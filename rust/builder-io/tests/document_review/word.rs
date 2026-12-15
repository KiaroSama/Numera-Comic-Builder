use super::*;

#[test]
fn docx_keeps_one_supported_choice_and_uses_the_fallback_for_unknown_extensions() -> Result<()> {
    let dir = tempdir()?;
    let input = dir.path().join("word.docx");
    let book = dir.path().join("book");
    docx(
        &input,
        r#"<w:p xmlns:mc="http://schemas.openxmlformats.org/markup-compatibility/2006" xmlns:future="urn:future" xmlns:wps="http://schemas.microsoft.com/office/word/2010/wordprocessingShape">
        <w:r><w:t>Before</w:t></w:r>
        <mc:AlternateContent>
          <mc:Choice Requires="future"><w:r><w:t>Unsupported</w:t></w:r></mc:Choice>
          <mc:Choice Requires="wps"><w:r><w:t> choice</w:t><w:drawing><a:blip r:embed="scan"/></w:drawing></w:r></mc:Choice>
          <mc:Fallback><w:r><w:t> duplicate</w:t><w:pict><v:imagedata r:id="scan"/></w:pict></w:r></mc:Fallback>
        </mc:AlternateContent>
        <mc:AlternateContent>
          <mc:Choice Requires="wps future"><w:r><w:t>Unsupported</w:t></w:r></mc:Choice>
          <mc:Fallback><w:r><w:t>Fallback</w:t></w:r></mc:Fallback>
        </mc:AlternateContent>
        <w:r><w:t> after</w:t></w:r></w:p>"#,
        Some(SCAN),
    )?;
    import(&input, &book, 1, None)?;
    let index = inspect(&book)?;
    let page = &index.pages[0];
    assert_eq!(
        page.spans
            .iter()
            .map(|s| s.transcription.as_str())
            .collect::<Vec<_>>(),
        ["Before choice", "Fallback after"]
    );
    assert_eq!(page.illustrations.len(), 1);
    assert_eq!(page.review_regions.len(), 1);
    assert_eq!(page.illustrations[0].locator["markup"], "blip");
    assert_eq!(page.image_positions[0].preceding_spans, 1);
    assert_ne!(page.review_regions[0].id, "p000001-r0001");
    let review = dir.path().join("review.json");
    let mut decision = json!({"source_digest":index.source_digest,"region_id":"p000001-r0001",
       "reviewer":"Reader","method":"Visual reading","disposition":"transcribed",
       "transcription":SCAN_TEXT,"additional_text":true});
    fs::write(&review, serde_json::to_vec(&decision)?)?;
    assert!(apply_ocr(&book, &review).is_err());
    decision["region_id"] = json!(page.review_regions[0].id);
    fs::write(&review, serde_json::to_vec(&decision)?)?;
    apply_ocr(&book, &review)?;
    import(&input, &book, 1, None)?;
    let reviewed = inspect(&book)?;
    assert_eq!(reviewed.pages[0].spans[1].transcription, SCAN_TEXT);
    assert_eq!(reviewed.extraction_status, "extracted");
    Ok(())
}

#[test]
fn docx_run_visibility_and_paragraph_tab_stops_do_not_leak_into_the_story() -> Result<()> {
    let dir = tempdir()?;
    let input = dir.path().join("word.docx");
    let book = dir.path().join("book");
    docx(
        &input,
        r#"<w:p>
       <w:pPr><w:tabs><w:tab w:val="left" w:pos="720"/></w:tabs></w:pPr>
       <w:r><w:t>North</w:t></w:r>
       <w:r><w:rPr><w:vanish/></w:rPr><w:t>Draft</w:t><a:blip r:embed="scan"/></w:r>
       <w:moveFrom w:id="1"><w:r><w:t>Old</w:t></w:r></w:moveFrom>
       <w:del w:id="2"><w:r><w:delText>Delete</w:delText><a:blip r:embed="scan"/></w:r></w:del>
       <w:moveTo w:id="1"><w:r><w:tab/><w:t>South</w:t></w:r></w:moveTo>
       <w:ins w:id="3"><w:r><w:rPr><w:vanish w:val="0"/></w:rPr><w:t>!</w:t></w:r></w:ins>
       </w:p><w:p><w:r><w:rPr><w:vanish w:val="off"/></w:rPr><w:t>Visible</w:t></w:r></w:p>"#,
        Some(SCAN),
    )?;
    import(&input, &book, 1, None)?;
    let index = inspect(&book)?;
    let page = &index.pages[0];
    assert_eq!(
        page.spans
            .iter()
            .map(|s| s.transcription.as_str())
            .collect::<Vec<_>>(),
        ["North\tSouth!", "Visible"]
    );
    assert!(page.image_positions.is_empty());
    assert!(page.review_regions.is_empty());
    Ok(())
}

#[test]
fn docx_svg_extension_does_not_duplicate_the_visible_raster_picture() -> Result<()> {
    let dir = tempdir()?;
    let input = dir.path().join("word.docx");
    let book = dir.path().join("book");
    docx(
        &input,
        r#"<w:p xmlns:asvg="http://schemas.microsoft.com/office/drawing/2016/SVG/main">
       <w:r><w:t>Map</w:t><w:drawing><a:blip r:embed="scan"><a:extLst><a:ext>
       <asvg:svgBlip r:embed="missing-vector"/></a:ext></a:extLst></a:blip></w:drawing></w:r></w:p>"#,
        Some(SCAN),
    )?;
    import(&input, &book, 1, None)?;
    let index = inspect(&book)?;
    let page = &index.pages[0];
    assert_eq!(page.illustrations.len(), 1);
    assert_eq!(page.review_regions.len(), 1);
    assert_eq!(page.image_positions.len(), 1);
    assert_eq!(
        page.review_regions[0].locator["asset"],
        builder_store::digest(SCAN)
    );
    Ok(())
}

#[test]
fn unknown_word_choice_without_a_fallback_stays_visible_for_review() -> Result<()> {
    let dir = tempdir()?;
    let input = dir.path().join("unsupported.docx");
    let book = dir.path().join("book");
    docx(
        &input,
        r#"<w:p xmlns:mc="http://schemas.openxmlformats.org/markup-compatibility/2006" xmlns:v2="urn:unsupported">
      <w:r><w:t>Before</w:t></w:r><mc:AlternateContent>
      <mc:Choice Requires="v2"><w:r><w:t>Draft</w:t></w:r></mc:Choice>
      </mc:AlternateContent><w:r><w:t>After</w:t></w:r></w:p>"#,
        None,
    )?;
    import(&input, &book, 1, None)?;
    let index = inspect(&book)?;
    let page = &index.pages[0];
    assert_eq!(
        page.spans
            .iter()
            .map(|s| s.transcription.as_str())
            .collect::<Vec<_>>(),
        ["Before", "After"]
    );
    assert_eq!(page.review_regions.len(), 1);
    assert_eq!(page.image_positions[0].preceding_spans, 1);
    assert_eq!(
        page.image_positions[0].evidence_id,
        page.review_regions[0].id
    );
    assert_eq!(index.extraction_status, "needs_review");
    Ok(())
}

#[test]
fn word_uses_the_vector_if_the_preview_has_a_header_but_no_readable_pixels() -> Result<()> {
    let document =
        br#"<w:document xmlns:w="http://schemas.openxmlformats.org/wordprocessingml/2006/main"
      xmlns:a="http://schemas.openxmlformats.org/drawingml/2006/main"
      xmlns:r="http://schemas.openxmlformats.org/officeDocument/2006/relationships"
      xmlns:asvg="http://schemas.microsoft.com/office/drawing/2016/SVG/main">
      <w:body><w:p><w:r><w:t>Map</w:t><w:drawing><a:blip r:embed="scan"><a:extLst><a:ext>
      <asvg:svgBlip r:embed="vector"/></a:ext></a:extLst></a:blip></w:drawing></w:r>
      </w:p></w:body></w:document>"#;
    let rels = br#"<Relationships xmlns="http://schemas.openxmlformats.org/package/2006/relationships">
      <Relationship Id="scan" Type="http://schemas.openxmlformats.org/officeDocument/2006/relationships/image" Target="media/scan.png"/>
      <Relationship Id="vector" Type="http://schemas.openxmlformats.org/officeDocument/2006/relationships/image" Target="media/map.svg"/>
      </Relationships>"#;
    let vector = br#"<svg xmlns="http://www.w3.org/2000/svg"><text x="0" y="12">Map</text></svg>"#;
    let mut broken = SCAN.to_vec();
    let data = broken.windows(4).position(|w| w == b"IDAT").unwrap() + 4;
    broken[data] = 0;
    assert!(
        image::ImageReader::new(Cursor::new(&broken))
            .with_guessed_format()?
            .into_dimensions()
            .is_ok()
    );
    assert!(image::load_from_memory(&broken).is_err());
    for (preview, expected) in [(SCAN, SCAN), (&broken[..], &vector[..])] {
        let dir = tempdir()?;
        let input = dir.path().join("word.docx");
        let book = dir.path().join("book");
        archive(
            &input,
            &[
                ("[Content_Types].xml", DOCX_TYPES),
                ("_rels/.rels", DOCX_ROOT_RELS),
                ("word/document.xml", document),
                ("word/_rels/document.xml.rels", rels),
                ("word/media/scan.png", preview),
                ("word/media/map.svg", vector),
            ],
        )?;
        import(&input, &book, 1, None)?;
        let index = inspect(&book)?;
        let page = &index.pages[0];
        assert_eq!(page.review_regions.len(), 1);
        assert_eq!(page.image_positions.len(), 1);
        assert_eq!(page.image_positions[0].preceding_spans, 1);
        assert_eq!(
            page.review_regions[0].locator["asset"],
            builder_store::digest(expected)
        );
    }
    Ok(())
}
