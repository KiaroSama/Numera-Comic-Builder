use anyhow::Result;
use builder_io::{SourceIndex, apply_ocr, import, inspect};
use serde_json::json;
use std::{fs, io::Write as _, path::Path};
use tempfile::tempdir;
use zip::{CompressionMethod, ZipWriter, write::SimpleFileOptions};

const SCAN: &[u8] = include_bytes!("fixtures/reaudit-readable-scan.png");

fn source(path: &Path, entries: &[(&str, &[u8])]) -> Result<()> {
    if path.extension().is_none() {
        fs::create_dir_all(path)?;
        for (name, data) in entries {
            let target = path.join(name);
            fs::create_dir_all(target.parent().unwrap())?;
            fs::write(target, data)?;
        }
    } else {
        let mut archive = ZipWriter::new(fs::File::create(path)?);
        let options = SimpleFileOptions::default().compression_method(CompressionMethod::Stored);
        for &(name, data) in entries {
            archive.start_file(name, options)?;
            archive.write_all(data)?;
        }
        archive.finish()?;
    }
    Ok(())
}

fn members(index: &SourceIndex) -> Vec<&str> {
    index
        .pages
        .iter()
        .map(|p| p.illustrations[0].locator["member"].as_str().unwrap())
        .collect()
}

#[test]
fn decimal_runs_determine_the_page_range_without_changing_the_names() -> Result<()> {
    for name in ["Scans", "Scans.cbz", "Scans.zip"] {
        let dir = tempdir()?;
        let file = dir.path().join(name);
        let book = dir.path().join("project");
        let names = [
            "Chapter ۲ page ٠٢.png",
            "Chapter ۲ page 𝟛.png",
            "Chapter 2 page ９.png",
            "Chapter ۲ page ۱۰.png",
            "Chapter ۲ page 1۲.png",
            "Chapter ۲ page 99999999999999999999.png",
            "Chapter ۲ page ۱00000000000000000000.png",
            "Chapter １０ page 1.png",
        ];
        let entries: Vec<_> = names.iter().rev().map(|&n| (n, SCAN)).collect();
        source(&file, &entries)?;
        import(&file, &book, 2, Some(5))?;
        let selected = inspect(&book)?;
        assert_eq!(selected.total_pages, names.len());
        assert_eq!(members(&selected), &names[1..5], "{name}");
        import(&file, &book, 1, None)?;
        let all = inspect(&book)?;
        assert_eq!(members(&all), names);
        for (i, page) in all.pages.iter().enumerate() {
            assert_eq!(page.number, i + 1);
            assert_eq!(page.illustrations[0].asset, builder_store::digest(SCAN));
        }
    }
    Ok(())
}

#[test]
fn one_utf8_signature_is_allowed_on_an_exact_order_manifest() -> Result<()> {
    for name in ["Scans", "Scans.cbz", "Scans.zip"] {
        let dir = tempdir()?;
        let file = dir.path().join(name);
        let book = dir.path().join("project");
        let write = |manifest: &str| {
            source(
                &file,
                &[
                    ("۲.png", SCAN),
                    ("۱۰.png", SCAN),
                    ("order.json", manifest.as_bytes()),
                ],
            )
        };
        write("\u{feff}[\"۱۰.png\",\"۲.png\"]")?;
        import(&file, &book, 1, None)?;
        assert_eq!(members(&inspect(&book)?), ["۱۰.png", "۲.png"]);
        let path = book.join("sources/extraction");
        let before = builder_store::current::<SourceIndex>(&path)?.0;
        for invalid in [
            "\u{feff}[\"۲.png\",\"۲.png\"]",
            "\u{feff}[\"۲.png\"]",
            "\u{feff}[\"2.png\",\"۱۰.png\"]",
            "\u{feff}\u{feff}[\"۲.png\",\"۱۰.png\"]",
        ] {
            write(invalid)?;
            assert!(import(&file, &book, 1, None).is_err());
            assert_eq!(builder_store::current::<SourceIndex>(&path)?.0, before);
        }
    }
    Ok(())
}

fn apple_double() -> Vec<u8> {
    // Version 2, one Finder Info entry, 32 bytes at offset 38.
    let mut data = vec![0, 5, 0x16, 7, 0, 2, 0, 0];
    data.resize(24, 0);
    data.extend_from_slice(&[0, 1, 0, 0, 0, 9, 0, 0, 0, 38, 0, 0, 0, 32]);
    data.resize(70, 0);
    data
}

#[test]
fn metadata_is_not_an_extra_scan_and_a_dot_underscore_can_be_a_real_page() -> Result<()> {
    for name in ["Scans", "Scans.cbz", "Scans.zip"] {
        let dir = tempdir()?;
        let file = dir.path().join(name);
        let book = dir.path().join("project");
        let sidecar = if name == "Scans" {
            "._page.png"
        } else {
            "__MACOSX/._page.png"
        };
        let meta = apple_double();
        source(
            &file,
            &[
                (sidecar, &meta),
                ("page.png", SCAN),
                ("._real.png", SCAN),
                ("order.json", br#"["page.png","._real.png"]"#),
            ],
        )?;
        import(&file, &book, 1, None)?;
        let saved = inspect(&book)?;
        assert_eq!(members(&saved), ["page.png", "._real.png"]);
        if name != "Scans" {
            assert_eq!(fs::read(&file)?, fs::read(book.join(&saved.original_path))?);
        }
        let path = book.join("sources/extraction");
        let before = builder_store::current::<SourceIndex>(&path)?.0;
        source(
            &file,
            &[
                ("page.png", SCAN),
                ("._real.png", b"damaged image"),
                ("order.json", br#"["page.png","._real.png"]"#),
            ],
        )?;
        assert!(import(&file, &book, 1, None).is_err());
        assert_eq!(builder_store::current::<SourceIndex>(&path)?.0, before);
    }
    Ok(())
}

#[test]
fn an_apple_double_entry_does_not_count_as_a_second_fictionbook() -> Result<()> {
    let dir = tempdir()?;
    let file = dir.path().join("story.fb2.zip");
    let book = dir.path().join("project");
    let fb2 = b"<FictionBook><body><section><p>Visible chapter</p></section></body></FictionBook>";
    source(
        &file,
        &[
            ("story.fb2", fb2),
            ("__MACOSX/._story.fb2", &apple_double()),
        ],
    )?;
    import(&file, &book, 1, None)?;
    assert_eq!(
        inspect(&book)?.pages[0].spans[0].transcription,
        "Visible chapter"
    );
    source(&file, &[("story.fb2", fb2), ("._second.fb2", fb2)])?;
    assert!(import(&file, &book, 1, None).is_err());
    Ok(())
}

#[test]
fn an_old_page_number_cannot_approve_a_different_member_of_the_same_archive() -> Result<()> {
    for name in ["pages.cbz", "pages.zip"] {
        let dir = tempdir()?;
        let file = dir.path().join(name);
        let book = dir.path().join("project");
        source(&file, &[("۱۰.png", SCAN), ("۲.png", SCAN)])?;
        import(&file, &book, 1, None)?;
        let path = book.join("sources/extraction");
        let (before, index) = builder_store::current::<SourceIndex>(&path)?;
        let receipt = dir.path().join("old.json");
        fs::write(
            &receipt,
            serde_json::to_vec(&json!({"source_digest":index.source_digest,
            "region_id":"p000001-r0001","reviewer":"Reader","method":"Visual reading",
            "disposition":"transcribed","transcription":"Page ten"}))?,
        )?;
        assert!(apply_ocr(&book, &receipt).is_err());
        assert_eq!(builder_store::current::<SourceIndex>(&path)?.0, before);
        assert_eq!(members(&index), ["۲.png", "۱۰.png"]);
    }
    Ok(())
}

#[test]
fn saved_scan_reviews_upgrade_only_if_the_original_member_still_matches() -> Result<()> {
    for moved in [false, true] {
        let dir = tempdir()?;
        let file = dir.path().join("pages.cbz");
        let book = dir.path().join("project");
        source(&file, &[("۲.png", SCAN), ("۱۰.png", SCAN)])?;
        import(&file, &book, 1, None)?;
        let path = book.join("sources/extraction");
        let (before, mut old) = builder_store::current::<SourceIndex>(&path)?;
        let page = &mut old.pages[0];
        let legacy = if moved { "۱۰.png" } else { "۲.png" };
        page.locator = legacy.into();
        page.geometry.as_mut().unwrap()["member"] = json!(legacy);
        page.illustrations[0].locator["member"] = json!(legacy);
        let region = &mut page.review_regions[0];
        region.id = "p000001-r0001".into();
        region.locator["source"]["member"] = json!(legacy);
        let receipt = dir.path().join("old.json");
        fs::write(
            &receipt,
            serde_json::to_vec(&json!({"source_digest":old.source_digest,
            "region_id":region.id,"reviewer":"Reader","method":"Visual reading",
            "disposition":"transcribed","transcription":"Reviewed scan"}))?,
        )?;
        builder_store::publish(&path, &old, Some(&before))?;
        apply_ocr(&book, &receipt)?;
        import(&file, &book, 1, None)?;
        let (revision, index) = builder_store::current::<SourceIndex>(&path)?;
        assert_eq!(
            index.pages[0].review_regions[0].resolution.is_some(),
            !moved
        );
        assert_eq!(index.pages[0].spans.is_empty(), moved);
        assert!(index.pages[1].review_regions[0].resolution.is_none());
        assert_eq!(apply_ocr(&book, &receipt).is_err(), moved);
        import(&file, &book, 1, None)?;
        assert_eq!(builder_store::current::<SourceIndex>(&path)?.0, revision);
    }
    Ok(())
}

#[test]
fn mixed_script_digit_ties_keep_both_members_and_have_a_repeatable_order() -> Result<()> {
    let dir = tempdir()?;
    let book = dir.path().join("project");
    let names = [
        "Ch2/02.png",
        "Ch2/2.png",
        "Ch2/٢.png",
        "Ch2/۲.png",
        "Ch2/２.png",
        "Ch10/1.png",
    ];
    for reverse in [false, true] {
        let mut entries: Vec<_> = names.iter().map(|&name| (name, SCAN)).collect();
        if reverse {
            entries.reverse();
        }
        let input = dir.path().join("pages.cbz");
        source(&input, &entries)?;
        import(&input, &book, 1, None)?;
        let index = inspect(&book)?;
        assert_eq!(members(&index), names);
        let mut ids = std::collections::HashSet::new();
        for page in &index.pages {
            assert!(ids.insert(&page.review_regions[0].id));
        }
    }
    Ok(())
}

#[test]
fn mixed_script_padding_breaks_ties_by_original_name_only_after_all_numbers() -> Result<()> {
    let names = [
        "0.png",
        "٠0.png",
        "02.png",
        "2.png",
        "٠2.png",
        "۰۲.png",
        "Vol ٠2 Page 3.png",
        "Vol 2 Page 10.png",
    ];
    let entries: Vec<_> = names.iter().rev().map(|&n| (n, SCAN)).collect();
    for input in ["Scans", "Scans.zip", "Scans.cbz"] {
        let dir = tempdir()?;
        let file = dir.path().join(input);
        let book = dir.path().join("project");
        source(&file, &entries)?;
        import(&file, &book, 4, Some(5))?;
        assert_eq!(members(&inspect(&book)?), ["2.png", "٠2.png"], "{input}");
        import(&file, &book, 1, None)?;
        assert_eq!(members(&inspect(&book)?), names, "{input}");
    }
    Ok(())
}

#[test]
fn nested_chapter_folders_have_the_same_ranges_and_manifest_as_archives() -> Result<()> {
    let names = ["Ch۲/02.png", "Ch۲/2.png", "Ch۲/۱۰.png", "Ch10/1.png"];
    let order = [names[3], names[1], names[0], names[2]];
    let manifest = serde_json::to_vec(&order)?;
    let meta = apple_double();
    for name in ["Scans", "Scans.zip", "Scans.cbz"] {
        let dir = tempdir()?;
        let file = dir.path().join(name);
        let book = dir.path().join("project");
        let mut entries: Vec<_> = names.iter().rev().map(|&n| (n, SCAN)).collect();
        entries.push(("__MACOSX/Ch۲/._2.png", &meta));
        source(&file, &entries)?;
        import(&file, &book, 2, Some(3))?;
        let ranged = inspect(&book)?;
        assert_eq!(ranged.total_pages, 4);
        assert_eq!(members(&ranged), &names[1..3]);
        assert_eq!(ranged.pages[0].number, 2);
        entries.push(("order.json", &manifest));
        source(&file, &entries)?;
        import(&file, &book, 1, None)?;
        assert_eq!(members(&inspect(&book)?), order);
    }
    Ok(())
}

#[test]
fn scan_discovery_skips_the_nested_output_project_and_directory_links() -> Result<()> {
    let dir = tempdir()?;
    let scans = dir.path().join("Scans");
    let book = scans.join("project");
    source(
        &scans,
        &[
            ("cover.png", SCAN),
            ("Chapter/1.png", SCAN),
            ("project/proof.png", SCAN),
        ],
    )?;
    #[cfg(unix)]
    std::os::unix::fs::symlink(&scans, scans.join("Chapter/loop"))?;
    import(&scans, &book, 1, None)?;
    assert_eq!(members(&inspect(&book)?), ["Chapter/1.png", "cover.png"]);
    Ok(())
}

#[test]
fn a_damaged_pixel_stream_cannot_replace_a_valid_reading() -> Result<()> {
    let mut broken = SCAN.to_vec();
    let data = broken.windows(4).position(|w| w == b"IDAT").unwrap() + 4;
    broken[data] = 0;
    assert!(
        image::ImageReader::new(std::io::Cursor::new(&broken))
            .with_guessed_format()?
            .into_dimensions()
            .is_ok()
    );
    assert!(image::load_from_memory(&broken).is_err());
    for name in ["Scans", "Scans.zip", "Scans.cbz"] {
        let dir = tempdir()?;
        let file = dir.path().join(name);
        let book = dir.path().join("project");
        source(&file, &[("1.png", SCAN), ("2.png", SCAN)])?;
        import(&file, &book, 1, None)?;
        source(&file, &[("1.png", SCAN), ("2.png", &broken)])?;
        import(&file, &book, 1, Some(1))?;
        let path = book.join("sources/extraction");
        let before = builder_store::current::<SourceIndex>(&path)?.0;
        assert!(import(&file, &book, 2, Some(2)).is_err());
        assert_eq!(builder_store::current::<SourceIndex>(&path)?.0, before);
        assert_eq!(members(&inspect(&book)?), ["1.png"]);
    }
    Ok(())
}

#[test]
fn selecting_a_tiff_frame_keeps_its_physical_number_and_original_bytes() -> Result<()> {
    use tiff::encoder::{TiffEncoder, colortype::Gray8};
    let mut data = std::io::Cursor::new(Vec::new());
    {
        let mut writer = TiffEncoder::new(&mut data)?;
        writer.write_image::<Gray8>(2, 1, &[40, 41])?;
        writer.write_image::<Gray8>(1, 2, &[50, 51])?;
    }
    let dir = tempdir()?;
    let file = dir.path().join("chapter.tiff");
    let book = dir.path().join("project");
    fs::write(&file, data.get_ref())?;
    import(&file, &book, 2, Some(2))?;
    let index = inspect(&book)?;
    assert_eq!(index.total_pages, 2);
    assert_eq!(index.pages.len(), 1);
    assert_eq!(index.pages[0].number, 2);
    let image = &index.pages[0].illustrations[0];
    assert_eq!(image.locator["frame"], 2);
    assert_eq!(image.locator["rect"], json!([0, 0, 1, 2]));
    assert_eq!(image.asset, builder_store::digest(data.get_ref()));
    Ok(())
}
