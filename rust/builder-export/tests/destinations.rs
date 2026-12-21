#[path = "../../builder-delivery/tests/support/mod.rs"]
mod support;
use anyhow::Result;
use builder_render::{Book, compose};
use serde_json::{Value, json};
use std::{
    fs::{self, File},
    path::{Path, PathBuf},
};

fn book(root: &Path, height: u32) -> Result<PathBuf> {
    fs::write(root.join("project.json"), b"{}")?;
    let mut enc = png::Encoder::new(File::create(root.join("master.png"))?, 16, height);
    enc.set_color(png::ColorType::Grayscale);
    enc.set_depth(png::BitDepth::Eight);
    let mut image = enc.write_header()?;
    image.write_image_data(&vec![255; 16 * height as usize])?;
    image.finish()?;
    let spec = root.join("composition.json");
    fs::write(
        &spec,
        serde_json::to_vec(
            &json!({"title":"Panels","publication_mode":"manual","pages":[{"id":"p","art":"master.png","regions":[]}]}),
        )?,
    )?;
    let book = root.join("book");
    compose(&spec, &book)?;
    Ok(book)
}

#[test]
fn protected_book_and_project_files_survive_all_export_routes() -> Result<()> {
    let temp = tempfile::tempdir()?;
    let project = temp.path().join("comic");
    fs::create_dir(&project)?;
    let book = book(&project, 96)?;
    let index: Book = serde_json::from_reader(File::open(book.join("book.json"))?)?;
    let master = book.join(&index.pages[0].clean);
    let original = fs::read(&master)?;
    let source_project = temp.path().join("source-project");
    let originals = source_project.join("sources/originals");
    fs::create_dir_all(&originals)?;
    fs::write(source_project.join("project.json"), b"{}")?;
    let source = originals.join("file.pdf");
    fs::write(&source, b"private original")?;
    let approval = support::approve(&project, &book)?;
    for (target, message) in [
        (&master, "over a book asset"),
        (&source, "over project source or evidence"),
    ] {
        let pdf = builder_export::export(&approval, target, "lettered", "lossless").unwrap_err();
        assert!(format!("{pdf:#}").contains(message));
        let archive = builder_delivery::bundle(&approval, target, "editable").unwrap_err();
        assert!(format!("{archive:#}").contains(message));
    }
    assert_eq!(fs::read(master)?, original);
    assert_eq!(fs::read(source)?.as_slice(), b"private original");
    let nested = project.join("sources/new/path/output.pdf");
    let error = builder_export::export(&approval, &nested, "clean", "max").unwrap_err();
    assert!(format!("{error:#}").contains("over project source or evidence"));
    assert!(!project.join("sources/new").exists());
    Ok(())
}

#[test]
fn bundle_disclosure_contract() -> Result<()> {
    let temp = tempfile::tempdir()?;
    let book = book(temp.path(), 96)?;
    for (name, explicit, expected_format, editions, editable) in [
        ("plain.zip", None, "zip", 2, true),
        ("plain.zip", Some("png"), "zip", 2, true),
        ("book.zip", Some("editable"), "zip", 2, true),
        ("book.webtoon.zip", None, "zip", 2, false),
        ("page.png", None, "png", 1, false),
        ("reader.pdf", None, "pdf", 1, false),
        ("reader.epub", None, "epub", 1, false),
        ("reader.cbz", None, "cbz", 1, false),
    ] {
        let description =
            builder_export::describe_output(&book, name, explicit, "clean", "lossless")?;
        assert_eq!(description["format"], expected_format);
        assert_eq!(description["editions"].as_array().unwrap().len(), editions);
        assert_eq!(description["editable_content"], editable);
        assert_eq!(description["quality_applies"], expected_format == "pdf");
        assert_eq!(description["text_maps"], expected_format == "zip");
        assert!(!temp.path().join(name).exists());
    }
    let approval = support::approve(temp.path(), &book)?;
    let path = temp.path().join("plain.zip");
    builder_export::export(&approval, &path, "reader", "lossless")?;
    let mut zip = zip::ZipArchive::new(File::open(path)?)?;
    let manifest: Value = serde_json::from_reader(zip.by_name("bundle.json")?)?;
    let index: Book = serde_json::from_reader(File::open(book.join("book.json"))?)?;
    assert!(zip.by_name(&index.pages[0].clean).is_ok());
    assert!(zip.by_name(&index.pages[0].lettered).is_ok());
    assert!(zip.by_name("composition.json").is_ok());
    assert_eq!(
        manifest["supplementary_files"],
        builder_export::describe_output(&book, "plain.zip", None, "reader", "lossless")?["supplementary_files"]
    );
    Ok(())
}

#[test]
fn webtoon_filename_routes_to_verified_slices() -> Result<()> {
    let temp = tempfile::tempdir()?;
    let book = book(temp.path(), 2100)?;
    let out = temp.path().join("exports/volume.webtoon.zip");
    let approval = support::approve(temp.path(), &book)?;
    builder_export::export(&approval, &out, "clean", "lossless")?;
    let mut zip = zip::ZipArchive::new(File::open(out)?)?;
    let manifest: Value = serde_json::from_reader(zip.by_name("webtoon.json")?)?;
    let slices = manifest["slices"].as_array().unwrap();
    assert_eq!(slices.len(), 2);
    assert_eq!(slices[0]["height"], 2048);
    assert_eq!(slices[1]["source_offset_y"], 2048);
    assert!(!zip.by_name("slices/s000002/text-map.json")?.is_dir());
    Ok(())
}
