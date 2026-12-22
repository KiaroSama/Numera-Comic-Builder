#[path = "../../builder-delivery/tests/support/mod.rs"]
mod support;
use anyhow::{Context, Result};
use builder_export::export;
use builder_render::{
    Book, compose, prepare_layout,
    raster::{Raster, file_sha},
};
use serde_json::json;
use std::{
    fs::{self, File},
    io::Read,
    path::Path,
};

fn fixture(root: &Path) -> Result<()> {
    let mut e = png::Encoder::new(File::create(root.join("original.png"))?, 240, 144);
    e.set_color(png::ColorType::Rgba);
    e.set_depth(png::BitDepth::Sixteen);
    let mut data = Vec::new();
    for y in 0..144u16 {
        for x in 0..240u16 {
            for sample in [
                x * 113 + 1,
                y * 79 + 3,
                x * 71 + 31,
                if x == 0 { 0 } else { u16::MAX },
            ] {
                data.extend_from_slice(&sample.to_be_bytes());
            }
        }
    }
    let mut f = e.write_header()?;
    f.write_image_data(&data)?;
    f.finish()?;
    let spec = json!({"title":"A & B","dpi":144,"publication_mode":"manual","pages":[{"id":"page-7","title":"Two friends","art":"original.png",
     "regions":[{"id":"r1","kind":"speech","text":"On my way.","x":54,"y":42,"w":150,"h":67,"tail_x":190,"tail_y":122}]}]});
    fs::write(root.join("layout.json"), serde_json::to_vec(&spec)?)?;
    Ok(())
}

#[test]
fn epub_clock_contract() -> Result<()> {
    use std::time::{Duration, SystemTime};
    let dir = tempfile::tempdir()?;
    let root = dir.path();
    fixture(root)?;
    let book = root.join("book");
    compose(&root.join("layout.json"), &book)?;
    let index = book.join("book.json");
    let modified = SystemTime::UNIX_EPOCH + Duration::new(946_684_800, 123_456_789);
    fs::OpenOptions::new()
        .write(true)
        .open(&index)?
        .set_modified(modified)?;
    let approval = support::approve(root, &book)?;
    let original = fs::read(&index)?;
    let actual_mtime = fs::metadata(&index)?.modified()?;
    assert_eq!(
        actual_mtime
            .duration_since(SystemTime::UNIX_EPOCH)?
            .as_secs(),
        946_684_800
    );
    // Respect the runner's environment without mutating it. The unit fixture
    // exercises every override and fallback case explicitly.
    let expected = match std::env::var("SOURCE_DATE_EPOCH") {
        Ok(raw) => raw
            .parse::<i64>()
            .ok()
            .and_then(|seconds| time::OffsetDateTime::from_unix_timestamp(seconds).ok())
            .filter(|date| (-262_143..=262_142).contains(&date.year()))
            .map(|date| {
                let year = match date.year() {
                    y if y < 0 => format!("-{:04}", y.unsigned_abs()),
                    y if y >= 10_000 => format!("+{y}"),
                    y => format!("{y:04}"),
                };
                format!(
                    "{year}-{:02}-{:02}T{:02}:{:02}:{:02}Z",
                    date.month() as u8,
                    date.day(),
                    date.hour(),
                    date.minute(),
                    date.second()
                )
            }),
        Err(_) => Some("2000-01-01T00:00:00Z".to_owned()),
    };
    let output = root.join("reader.epub");
    let result = export(&approval, &output, "lettered", "high");
    if let Some(expected) = expected {
        result?;
        let mut archive = zip::ZipArchive::new(File::open(output)?)?;
        let mut opf = String::new();
        archive.by_name("EPUB/book.opf")?.read_to_string(&mut opf)?;
        let document = roxmltree::Document::parse(&opf)?;
        let timestamp = document
            .descendants()
            .find(|n| n.attribute("property") == Some("dcterms:modified"))
            .context("Missing EPUB date")?;
        assert_eq!(timestamp.text(), Some(expected.as_str()));
    } else {
        assert!(result.is_err());
        assert!(!output.exists());
    }
    assert_eq!(fs::read(&index)?, original);
    assert_eq!(fs::metadata(&index)?.modified()?, actual_mtime);
    Ok(())
}

#[test]
fn epub_title_contract() -> Result<()> {
    let d = tempfile::tempdir()?;
    fixture(d.path())?;
    let input = d.path().join("layout.json");
    let book = d.path().join("book");
    let output = d.path().join("reader.epub");
    let mut spec: serde_json::Value = serde_json::from_slice(&fs::read(&input)?)?;
    fs::write(&output, b"previous delivery")?;
    for title in ["", " \t\n"] {
        spec["title"] = json!(title);
        fs::write(&input, serde_json::to_vec(&spec)?)?;
        compose(&input, &book)?;
        let approval = support::approve(d.path(), &book)?;
        let error = export(&approval, &output, "lettered", "high").unwrap_err();
        assert!(format!("{error:#}").contains("title"));
        assert_eq!(fs::read(&output)?, b"previous delivery");
    }
    Ok(())
}
#[test]
fn accessible_epub_contract() -> Result<()> {
    let temp = tempfile::tempdir()?;
    let root = temp.path();
    fixture(root)?;
    let book = root.join("book");
    compose(&root.join("layout.json"), &book)?;
    let index: Book = serde_json::from_reader(File::open(book.join("book.json"))?)?;
    let page = &index.pages[0];
    let payload = |edition: &str, digest: &str, text: &str| {
        json!({
            "page_id":page.id,"edition":edition,"revision":page.revision,"image_sha256":digest,
            "language":"en","reading_direction":index.reading_direction,"text":text
        })
    };
    let record = |description: serde_json::Value| {
        json!({
            "author":"writer","description":description,
            "review":{"reviewer":"editor","decision":"approved","description":description}
        })
    };
    let lettered = "Two friends meet. One says: A & B.";
    let clean = "Two friends meet.";
    let mut sidecar = json!({"schema_version":1, "descriptions":[
        record(payload("lettered", &page.lettered_sha256, lettered)),
        record(payload("clean", &page.clean_sha256, clean))
    ]});
    let path = book.join("plans/epub-descriptions.json");
    fs::create_dir_all(path.parent().unwrap())?;
    fs::write(&path, serde_json::to_vec(&sidecar)?)?;
    let read_alt = |output: &Path| -> Result<String> {
        let mut zip = zip::ZipArchive::new(File::open(output)?)?;
        let mut html = String::new();
        zip.by_name("EPUB/pages/p000001.xhtml")?
            .read_to_string(&mut html)?;
        let document = roxmltree::Document::parse(&html)?;
        let img = document
            .descendants()
            .find(|node| node.tag_name().name() == "img")
            .context("Page image")?;
        Ok(img
            .attribute("alt")
            .context("Image alternative")?
            .to_owned())
    };
    let approval = support::approve(root, &book)?;
    let reader = root.join("reader.epub");
    let empty = root.join("clean.epub");
    export(&approval, &reader, "lettered", "lossless")?;
    export(&approval, &empty, "clean", "lossless")?;
    assert_eq!(read_alt(&reader)?, lettered);
    assert_eq!(read_alt(&empty)?, clean);

    let bundle = root.join("editable.zip");
    builder_delivery::bundle(&approval, &bundle, "editable")?;
    let mut zip = zip::ZipArchive::new(File::open(bundle)?)?;
    assert!(zip.by_name("plans/epub-descriptions.json").is_err());

    let delivered = fs::read(&reader)?;
    sidecar["descriptions"][0]["description"]["text"] = json!("Unreviewed replacement.");
    fs::write(&path, serde_json::to_vec(&sidecar)?)?;
    assert!(export(&approval, &reader, "lettered", "lossless").is_err());
    assert_eq!(fs::read(&reader)?, delivered);
    drop(approval);
    let approval = support::approve(root, &book)?;
    export(&approval, &reader, "lettered", "lossless")?;
    assert_eq!(read_alt(&reader)?, page.title);
    export(&approval, &empty, "clean", "lossless")?;
    assert_eq!(read_alt(&empty)?, clean);

    // A matching review of a different revision cannot leak into this edition.
    drop(approval);
    sidecar["descriptions"][1]["description"]["revision"] = json!("stale");
    sidecar["descriptions"][1]["review"]["description"] =
        sidecar["descriptions"][1]["description"].clone();
    fs::write(&path, serde_json::to_vec(&sidecar)?)?;
    let approval = support::approve(root, &book)?;
    export(&approval, &empty, "clean", "lossless")?;
    assert_eq!(read_alt(&empty)?, page.title);
    Ok(())
}

#[test]
fn both_editions_share_exact_16_bit_art_and_only_masked_ink_changes() -> Result<()> {
    let d = tempfile::tempdir()?;
    fixture(d.path())?;
    let out = d.path().join("book");
    compose(&d.path().join("layout.json"), &out)?;
    let book: Book = serde_json::from_reader(File::open(out.join("book.json"))?)?;
    let e = &book.pages[0];
    let clean = Raster::load(&out.join(&e.clean))?;
    let reader = Raster::load(&out.join(&e.lettered))?;
    let mask = Raster::load(
        &out.join(&e.clean)
            .parent()
            .context("revision")?
            .join("layers/text-mask.png"),
    )?;
    let art = Raster::load(&d.path().join("original.png"))?;
    assert_eq!(clean.info.bit_depth, png::BitDepth::Sixteen);
    assert_eq!(&clean.pixels[..8], &art.pixels[..8]);
    let mut changed = 0;
    for ((c, r), &m) in clean
        .pixels
        .as_chunks::<8>()
        .0
        .iter()
        .zip(reader.pixels.as_chunks::<8>().0)
        .zip(&mask.pixels)
    {
        if c != r {
            assert_ne!(m, 0);
            changed += 1;
        }
    }
    assert!(changed > 20);
    let before = fs::read(out.join("book.json"))?;
    let mut bad: serde_json::Value =
        serde_json::from_slice(&fs::read(d.path().join("layout.json"))?)?;
    bad["pages"][0]["regions"][0]["w"] = json!(3);
    fs::write(d.path().join("bad.json"), serde_json::to_vec(&bad)?)?;
    assert!(compose(&d.path().join("bad.json"), &out).is_err());
    assert_eq!(fs::read(out.join("book.json"))?, before);
    Ok(())
}
#[test]
fn raw_pdf_has_matching_color_and_alpha_samples_and_resolvable_xref() -> Result<()> {
    let d = tempfile::tempdir()?;
    fixture(d.path())?;
    let out = d.path().join("book");
    compose(&d.path().join("layout.json"), &out)?;
    let book: Book = serde_json::from_reader(File::open(out.join("book.json"))?)?;
    let master = Raster::load(&out.join(&book.pages[0].clean))?;
    let pdf = d.path().join("max.pdf");
    let approval = support::approve(d.path(), &out)?;
    export(&approval, &pdf, "clean", "max")?;
    let bytes = fs::read(pdf)?;
    let color: Vec<u8> = master
        .pixels
        .as_chunks::<8>()
        .0
        .iter()
        .flat_map(|p| p[..6].iter().copied())
        .collect();
    let alpha: Vec<u8> = master
        .pixels
        .as_chunks::<8>()
        .0
        .iter()
        .flat_map(|p| p[6..8].iter().copied())
        .collect();
    fn stream_present(pdf: &[u8], expected: &[u8]) -> bool {
        let marker = b"\nstream\n";
        pdf.windows(marker.len())
            .enumerate()
            .filter(|(_, s)| *s == marker)
            .any(|(i, _)| pdf[i + marker.len()..].starts_with(expected))
    }
    assert!(stream_present(&bytes, &color) && stream_present(&bytes, &alpha));
    assert!(!bytes.windows(7).any(|s| s == b"/Filter"));
    let marker = b"startxref\n";
    let index = bytes
        .windows(marker.len())
        .rposition(|s| s == marker)
        .context("xref")?
        + marker.len();
    let start = std::str::from_utf8(&bytes[index..])?
        .lines()
        .next()
        .context("offset")?
        .parse::<usize>()?;
    assert!(std::str::from_utf8(&bytes[start..start + 35])?.contains("/Type /XRef"));
    for ext in ["cbz", "epub", "zip"] {
        let path = d.path().join(format!("out.{ext}"));
        export(&approval, &path, "clean", "max")?;
        let mut z = zip::ZipArchive::new(File::open(path)?)?;
        if ext == "epub" {
            let mime = z.by_index(0)?;
            assert_eq!(mime.name()?, "mimetype");
            assert_eq!(mime.compression(), zip::CompressionMethod::Stored);
        }
        let mut embedded = Vec::new();
        let name = match ext {
            "cbz" => "000001.png",
            "epub" => "EPUB/images/p000001.png",
            _ => book.pages[0].clean.as_str(),
        };
        z.by_name(name)?.read_to_end(&mut embedded)?;
        assert_eq!(embedded, fs::read(out.join(&book.pages[0].clean))?);
    }
    Ok(())
}

#[test]
fn color_opening_and_monochrome_story_keep_their_samples_and_order_in_both_pdfs() -> Result<()> {
    let project = tempfile::tempdir()?;
    let root = project.path();
    fixture(root)?;
    let monochrome = root.join("story.png");
    let mut strip = png::Encoder::new(File::create(&monochrome)?, 240, 144);
    strip.set_color(png::ColorType::Grayscale);
    let mut encoded = strip.write_header()?;
    encoded.write_image_data(&vec![131; 240 * 144])?;
    encoded.finish()?;

    let caption = json!({"id":"line","kind":"caption","text":"Let's go.","space":"page","rect":[0.2,0.32,0.6,0.42],"font_size":18.0,"min_font_size":15.0});
    let plan = json!({
        "title":"Color opening",
        "pages":[
            {"id":"cover","preserve_color":true,"regions":[caption.clone()],
             "rows":[{"panels":[{"id":"cover-art","art":"original.png","sha256":file_sha(&root.join("original.png"))?}]}]},
            {"id":"story","regions":[caption],
             "rows":[{"panels":[{"id":"story-art","art":"story.png","sha256":file_sha(&monochrome)?}]}]}
        ]
    });
    let spec = root.join("mixed.json");
    fs::write(&spec, serde_json::to_vec(&plan)?)?;
    let native = prepare_layout(&spec, &root.join("layout"))?;
    let manifest = native["composition"].as_str().context("composition")?;
    let book_path = root.join("book");
    compose(Path::new(manifest), &book_path)?;
    let book: Book = serde_json::from_reader(File::open(book_path.join("book.json"))?)?;
    assert_eq!(book.pages[0].id, "cover");
    assert_eq!(book.pages[1].id, "story");
    let cover = Raster::load(&book_path.join(&book.pages[0].clean))?;
    let story = Raster::load(&book_path.join(&book.pages[1].clean))?;
    assert_eq!(cover.info.color_type, png::ColorType::Rgb);
    assert_eq!(cover.info.bit_depth, png::BitDepth::Sixteen);
    assert_eq!(story.info.color_type, png::ColorType::Grayscale);
    let original = Raster::load(&root.join("original.png"))?;
    assert_eq!(&cover.pixels[6..12], &original.pixels[8..14]);
    assert_eq!(&story.pixels[..3], &[131; 3]);
    let verified = builder_delivery::verify(&book_path)?;
    assert_eq!(verified["page_count"], 2);
    assert!(
        verified["pages"]
            .as_array()
            .context("verified pages")?
            .iter()
            .all(|page| page["unmasked_changed_pixels"] == 0)
    );

    let approval = support::approve(root, &book_path)?;
    for edition in ["clean", "lettered"] {
        let path = root.join(format!("{edition}.pdf"));
        export(&approval, &path, edition, "max")?;
        let pdf = fs::read(path)?;
        let marker = |text: &[u8]| pdf.windows(text.len()).position(|w| w == text);
        let rgb = marker(b"/ColorSpace /DeviceRGB /BitsPerComponent 16").context("RGB image")?;
        let gray = marker(b"/ColorSpace /DeviceGray /BitsPerComponent 8").context("gray image")?;
        assert!(rgb < gray);
    }
    Ok(())
}

#[test]
fn projective_sound_effect_keeps_occluded_pixels_and_roundtrips_editable_inputs() -> Result<()> {
    let d = tempfile::tempdir()?;
    fixture(d.path())?;
    // The right half of the frame is held in front of the detachable lettering.
    let mask: Vec<u8> = (0..240 * 144)
        .map(|i| if i % 240 >= 120 { 255 } else { 0 })
        .collect();
    builder_render::raster::save_mask(&d.path().join("cover.png"), 240, 144, &mask)?;
    let spec = json!({"title":"Motion","pages":[{"id":"a","art":"original.png","regions":[{
        "id":"fx","text":"WHAM","kind":"sfx","font_face":"dejavu_sans_bold_oblique","x":32,"y":34,"w":178,"h":88,"font_size":42,
        "effect":{"matrix":[1.0,0.12,-4.0,-0.10,1.0,8.0,0.0002,0.0,1.0],"bend_px":5.0,"outline_px":2,"outline_ink":255,"occlusion":"cover.png"}
    }]}]});
    fs::write(d.path().join("layout.json"), serde_json::to_vec(&spec)?)?;
    let out = d.path().join("book");
    compose(&d.path().join("layout.json"), &out)?;
    let book: Book = serde_json::from_reader(File::open(out.join("book.json"))?)?;
    let p = &book.pages[0];
    let clean = Raster::load(&out.join(&p.clean))?;
    let reader = Raster::load(&out.join(&p.lettered))?;
    assert!(reader.pixels != clean.pixels);
    for ((a, b), &occluded) in clean
        .pixels
        .as_chunks::<8>()
        .0
        .iter()
        .zip(reader.pixels.as_chunks::<8>().0)
        .zip(&mask)
    {
        if occluded == 255 {
            assert_eq!(a, b);
        }
    }
    fs::write(
        out.join("assets/fonts/unreferenced.ttf"),
        b"Unused font bytes",
    )?;
    let archive = d.path().join("bundle.zip");
    let approval = support::approve(d.path(), &out)?;
    export(&approval, &archive, "lettered", "lossless")?;
    let extracted = d.path().join("editable");
    zip::ZipArchive::new(File::open(archive)?)?.extract(&extracted)?;
    assert_eq!(
        fs::read(extracted.join("book.json"))?,
        fs::read(out.join("book.json"))?
    );
    assert_eq!(
        builder_delivery::verify(&extracted)?["book_sha256"],
        file_sha(&out.join("book.json"))?
    );
    assert!(extracted.join("assets/fonts/DejaVu-LICENSE.txt").is_file());
    assert!(extracted.join("assets/fonts/DejaVu-AUTHORS.txt").is_file());
    assert!(!extracted.join("assets/fonts/unreferenced.ttf").exists());
    let revision = d.path().join("edited");
    compose(&extracted.join("composition.json"), &revision)?;
    let next: Book = serde_json::from_reader(File::open(revision.join("book.json"))?)?;
    assert_eq!(p.lettered_sha256, next.pages[0].lettered_sha256);
    Ok(())
}

#[test]
fn manga_portrait_and_double_page_spread_keep_their_own_native_trim() -> Result<()> {
    let dir = tempfile::tempdir()?;
    let root = dir.path();
    let mut pages = Vec::new();
    for (id, width, height, gray) in [("portrait", 180, 270, 56), ("spread", 360, 270, 172)] {
        let art = format!("{id}.png");
        builder_render::raster::save_mask(
            &root.join(&art),
            width,
            height,
            &vec![gray; (width * height) as usize],
        )?;
        pages.push(json!({"id":id,"trim":[width,height],"rows":[{"panels":[{
            "id":format!("{id}-plate"),"art":art,"sha256":file_sha(&root.join(&art))?
        }]}]}));
    }
    let spec = root.join("layouts.json");
    fs::write(
        &spec,
        serde_json::to_vec(
            &json!({"title":"Varied manga plates","dpi":72,"reading_direction":"rtl","pages":pages}),
        )?,
    )?;
    let native = prepare_layout(&spec, &root.join("layout"))?;
    let book = root.join("book");
    compose(
        Path::new(native["composition"].as_str().context("Composition path")?),
        &book,
    )?;
    let approval = support::approve(root, &book)?;
    let output = root.join("varied.pdf");
    export(&approval, &output, "lettered", "lossless")?;
    let pdf = fs::read(output)?;
    let portrait = b"/MediaBox [0 0 180.00000000 270.00000000]";
    let spread = b"/MediaBox [0 0 360.00000000 270.00000000]";
    assert!(pdf.windows(portrait.len()).any(|bytes| bytes == portrait));
    assert!(pdf.windows(spread.len()).any(|bytes| bytes == spread));
    Ok(())
}

fn titled_book(root: &Path, title: &str, page: &str) -> Result<()> {
    fixture(root)?;
    let path = root.join("layout.json");
    let mut layout: serde_json::Value = serde_json::from_reader(File::open(&path)?)?;
    layout["title"] = json!(title);
    layout["pages"][0]["title"] = json!(page);
    fs::write(&path, serde_json::to_vec(&layout)?)?;
    compose(&path, &root.join("book"))?;
    Ok(())
}

#[test]
fn reader_metadata_preserves_unicode_quotes_and_xml_whitespace() -> Result<()> {
    let title = "京 & <A> 'B' \"C\" 📖\r\nNext";
    let page = "A\tB\rC\nD & <E> 'F' \"G\" 📖";
    let tmp = tempfile::tempdir()?;
    let root = tmp.path();
    titled_book(root, title, page)?;
    let approval = support::approve(root, &root.join("book"))?;
    for ext in ["cbz", "epub"] {
        let path = root.join(format!("reader.{ext}"));
        export(&approval, &path, "clean", "max")?;
        let mut zip = zip::ZipArchive::new(File::open(&path)?)?;
        for (file, tag, expected) in [
            ("ComicInfo.xml", "Title", title),
            ("EPUB/book.opf", "title", title),
            ("EPUB/nav.xhtml", "a", page),
            ("EPUB/pages/p000001.xhtml", "title", page),
        ] {
            if (ext == "cbz") != (file == "ComicInfo.xml") {
                continue;
            }
            let mut text = String::new();
            zip.by_name(file)?.read_to_string(&mut text)?;
            let doc = roxmltree::Document::parse(&text)?;
            let node = doc
                .descendants()
                .find(|n| n.has_tag_name(tag))
                .context("Missing reader metadata")?;
            assert_eq!(node.text(), Some(expected), "{file}");
            if file.ends_with("p000001.xhtml") {
                let image = doc
                    .descendants()
                    .find(|n| n.has_tag_name("img"))
                    .context("Page image")?;
                assert_eq!(image.attribute("alt"), Some(page));
            }
        }
    }
    Ok(())
}

#[test]
fn invalid_xml_titles_cannot_replace_a_previous_delivery() -> Result<()> {
    let valid = tempfile::tempdir()?;
    titled_book(valid.path(), "Last edition", "Original")?;
    let previous = support::approve(valid.path(), &valid.path().join("book"))?;
    for (title, page, ext, expected) in [
        ("Bad\u{b}title", "Page", "cbz", "Book title contains U+000B"),
        (
            "Bad\u{fffe}title",
            "Page",
            "epub",
            "Book title contains U+FFFE",
        ),
        ("Book", "Bad\0page", "epub", "Page 1 title contains U+0000"),
        (
            "Book",
            "Bad\u{ffff}page",
            "epub",
            "Page 1 title contains U+FFFF",
        ),
    ] {
        let tmp = tempfile::tempdir()?;
        let root = tmp.path();
        let output = root.join(format!("reader.{ext}"));
        export(&previous, &output, "clean", "max")?;
        let original = fs::read(&output)?;
        titled_book(root, title, page)?;
        let approval = support::approve(root, &root.join("book"))?;
        let err = export(&approval, &output, "lettered", "max").unwrap_err();
        let message = format!("{err:#}");
        assert!(message.contains("XML 1.0"), "{message}");
        assert!(message.contains(expected), "{message}");
        assert_eq!(fs::read(&output)?, original);
    }
    Ok(())
}

#[test]
fn gamma_tagged_pages_require_pdf_normalization_and_keep_prior_deliveries() -> Result<()> {
    let dir = tempfile::tempdir()?;
    let root = dir.path();
    let art = root.join("gray.png");
    let plan = root.join("layout.json");
    let book = root.join("book");
    let write_art = |tagged: bool| -> Result<()> {
        let mut encoder = png::Encoder::new(File::create(&art)?, 16, 12);
        encoder.set_color(png::ColorType::Grayscale);
        if tagged {
            encoder.set_source_gamma(png::ScaledFloat::from_scaled(51000));
        }
        let mut writer = encoder.write_header()?;
        writer.write_image_data(&[120; 16 * 12])?;
        writer.finish()?;
        Ok(())
    };
    write_art(false)?;
    let spec = json!({"title":"Gray studies","pages":[{"id":"one","art":"gray.png"}]});
    fs::write(&plan, serde_json::to_vec(&spec)?)?;
    compose(&plan, &book)?;
    let mut published = Vec::new();
    {
        let approval = support::approve(root, &book)?;
        for edition in ["clean", "lettered"] {
            for quality in ["low", "medium", "high", "lossless", "max"] {
                let output = root.join(format!("{edition}-{quality}.pdf"));
                export(&approval, &output, edition, quality)?;
                let bytes = fs::read(&output)?;
                assert!(bytes.ends_with(b"%%EOF\n"));
                published.push((output, edition, quality, bytes));
            }
        }
    }

    write_art(true)?;
    compose(&plan, &book)?;
    assert_eq!(
        builder_delivery::publication_status(root, &book)?["status"],
        "stale"
    );
    assert!(builder_delivery::require_publication_approval(root, &book).is_err());
    let approval = support::approve(root, &book)?;
    for (output, edition, quality, original) in published {
        let error = export(&approval, &output, edition, quality).unwrap_err();
        assert!(format!("{error:#}").contains("explicit color normalization"));
        assert_eq!(fs::read(&output)?, original);
    }

    let index = approval.book_index();
    let page = &index.pages[0];
    let expected = fs::read(book.join(&page.clean))?;
    let raster = Raster::load(&book.join(&page.clean))?;
    assert_eq!(
        raster.info.gama_chunk,
        Some(png::ScaledFloat::from_scaled(51000))
    );
    let mut archives = Vec::new();
    for (ext, member) in [
        ("epub", "EPUB/images/p000001.png"),
        ("cbz", "000001.png"),
        ("zip", page.clean.as_str()),
    ] {
        let output = root.join(format!("reader.{ext}"));
        export(&approval, &output, "clean", "lossless")?;
        let mut zip = zip::ZipArchive::new(File::open(&output)?)?;
        let mut delivered = Vec::new();
        zip.by_name(member)?.read_to_end(&mut delivered)?;
        assert_eq!(delivered, expected);
        archives.push((output.clone(), fs::read(output)?));
    }
    let output = root.join("reader.png");
    export(&approval, &output, "clean", "lossless")?;
    assert_eq!(fs::read(&output)?, expected);
    archives.push((output, expected));

    // A normal subsequent job updates the dependency evidence. Even a held
    // approval must fail without replacing an already published reader file.
    let ledger = root.join("jobs/host/ledger.json");
    fs::create_dir_all(ledger.parent().context("Missing ledger directory")?)?;
    fs::write(&ledger, br#"{"jobs":[{"id":"next-work"}]}"#)?;
    for (output, original) in archives {
        assert!(export(&approval, &output, "clean", "lossless").is_err());
        assert_eq!(fs::read(&output)?, original);
    }
    Ok(())
}
