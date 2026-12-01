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
            &json!({"title":"Panels","pages":[{"id":"p","art":"master.png","regions":[]}]}),
        )?,
    )?;
    let book = root.join("book");
    compose(&spec, &book)?;
    Ok(book)
}

#[test]
fn protected_book_and_project_files_survive_all_export_routes() -> Result<()> {
    let temp = tempfile::tempdir()?;
    let book = book(temp.path(), 96)?;
    let index: Book = serde_json::from_reader(File::open(book.join("book.json"))?)?;
    let master = book.join(&index.pages[0].clean);
    let original = fs::read(&master)?;
    let source = temp.path().join("sources/originals/file.pdf");
    fs::create_dir_all(source.parent().unwrap())?;
    fs::write(&source, b"private original")?;
    let approval = support::approve(temp.path(), &book)?;
    for target in [&master, &source] {
        assert!(builder_export::export(&approval, target, "lettered", "lossless").is_err());
        assert!(builder_delivery::bundle(&approval, target, "editable").is_err());
    }
    assert_eq!(fs::read(master)?, original);
    assert_eq!(fs::read(source)?.as_slice(), b"private original");
    let nested = temp.path().join("sources/new/path/output.pdf");
    assert!(builder_export::export(&approval, &nested, "clean", "max").is_err());
    assert!(!temp.path().join("sources/new").exists());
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
