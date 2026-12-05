use anyhow::{Context, Result};
use builder_render::{
    compose,
    raster::{Raster, save_mask},
};
use serde_json::{Value, json};
use std::{fs, path::PathBuf};

struct Fixture {
    _root: tempfile::TempDir,
    plan: PathBuf,
    book: PathBuf,
    revision: PathBuf,
    index: Vec<u8>,
}

impl Fixture {
    fn new() -> Result<Self> {
        let root = tempfile::tempdir()?;
        let dir = root.path();
        save_mask(&dir.join("art.png"), 120, 80, &[210; 120 * 80])?;
        save_mask(&dir.join("foreground.png"), 120, 80, &[0; 120 * 80])?;
        let plan = dir.join("composition.json");
        fs::write(
            &plan,
            serde_json::to_vec(&json!({"title":"Proof","pages":[{
                "id":"p1","art":"art.png","regions":[{
                    "id":"s1","kind":"sfx","text":"CLACK","x":10,"y":12,"w":98,"h":48,
                    "font_size":20,"effect":{"occlusion":"foreground.png"}
                }]
            }]}))?,
        )?;
        let book = dir.join("English edition 校正");
        compose(&plan, &book)?;
        let index = fs::read(book.join("book.json"))?;
        let value: Value = serde_json::from_slice(&index)?;
        let map_path = value["pages"][0]["text_map"]
            .as_str()
            .context("Text map path")?;
        let map = book.join(map_path);
        let revision = map.parent().context("Revision directory")?.to_path_buf();
        Ok(Self {
            _root: root,
            plan,
            book,
            revision,
            index,
        })
    }

    fn assert_cache_error(&self, artifact: &str) -> Result<()> {
        let error =
            compose(&self.plan, &self.book).expect_err("Composition accepted a broken revision");
        assert!(format!("{error:#}").contains(artifact), "{error:#}");
        assert_eq!(fs::read(self.book.join("book.json"))?, self.index);
        Ok(())
    }
}

#[test]
fn cache_text_map_missing() -> Result<()> {
    let f = Fixture::new()?;
    let map = f.revision.join("text-map.json");
    fs::remove_file(&map)?;
    f.assert_cache_error("text-map.json")?;
    assert!(!map.exists());
    Ok(())
}

#[test]
fn cache_mask_tamper() -> Result<()> {
    let f = Fixture::new()?;
    let mask_path = f.revision.join("layers/text-mask.png");
    let mut mask = Raster::load(&mask_path)?;
    mask.pixels[0] = 255;
    mask.save(&mask_path)?;
    let corrupted_mask = fs::read(&mask_path)?;
    f.assert_cache_error("text-mask.png")?;
    assert_eq!(fs::read(&mask_path)?, corrupted_mask);
    Ok(())
}

#[test]
fn cache_requires_manifest_readable_maps_and_occlusion() -> Result<()> {
    let f = Fixture::new()?;
    for artifact in [
        "manifest.json",
        "text-map.csv",
        "text-map.md",
        "layers/s1-occlusion.png",
    ] {
        let path = f.revision.join(artifact);
        let original = fs::read(&path)?;
        fs::write(&path, b"interrupted write")?;
        let name = artifact.rsplit('/').next().context("Artifact name")?;
        f.assert_cache_error(name)?;
        assert_eq!(fs::read(&path)?, b"interrupted write");
        fs::write(path, original)?;
    }
    Ok(())
}

#[test]
fn cache_rejects_corrupt_font_without_replacing_it() -> Result<()> {
    let f = Fixture::new()?;
    let map: Value = serde_json::from_slice(&fs::read(f.revision.join("text-map.json"))?)?;
    let digest = map["fonts"][0]["sha256"].as_str().context("Font digest")?;
    let font = f.book.join("assets/fonts").join(format!("{digest}.ttf"));
    fs::write(&font, b"damaged font")?;
    f.assert_cache_error(".ttf")?;
    assert_eq!(fs::read(font)?, b"damaged font");
    Ok(())
}

#[test]
fn compose_reuses_complete_revision_after_interrupted_staging() -> Result<()> {
    let f = Fixture::new()?;
    let interrupted = f.revision.with_file_name(".tmp-interrupted");
    fs::create_dir(&interrupted)?;
    fs::write(interrupted.join("art.png"), b"partial write")?;
    let pointer = f.book.join("pages/p1/current.json");
    let previous_pointer = fs::read(&pointer)?;
    fs::write(&pointer, br#"{"revision":"uncommitted"}"#)?;
    compose(&f.plan, &f.book)?;
    assert_eq!(fs::read(f.book.join("book.json"))?, f.index);
    assert_eq!(fs::read(pointer)?, previous_pointer);
    assert_eq!(fs::read(interrupted.join("art.png"))?, b"partial write");
    Ok(())
}

#[test]
fn cache_accepts_the_legacy_windows_barlow_notice() -> Result<()> {
    let f = Fixture::new()?;
    let notice = f.book.join("assets/fonts/OFL.txt");
    let text = fs::read_to_string(&notice)?;
    let old_windows = text.replace("\r\n", "\n").replace('\n', "\r\n");
    fs::write(&notice, &old_windows)?;
    compose(&f.plan, &f.book)?;
    assert_eq!(fs::read_to_string(notice)?, old_windows);
    assert_eq!(fs::read(f.book.join("book.json"))?, f.index);
    Ok(())
}

#[test]
fn verified_readers_retain_accepted_bytes_when_the_source_is_replaced() -> anyhow::Result<()> {
    use builder_render::raster::{sha, verified_reader};
    use std::io::Read;

    let temp = tempfile::tempdir()?;
    let file = temp.path().join("page");
    for length in [32, 5 * 1024 * 1024] {
        let original = vec![45; length];
        let digest = sha(&original);
        std::fs::write(&file, &original)?;
        let mut reader = verified_reader(&file, &digest)?;
        std::fs::write(&file, b"revised page")?;
        assert!(verified_reader(&file, &digest).is_err());
        let mut bytes = Vec::new();
        reader.read_to_end(&mut bytes)?;
        assert_eq!(bytes, original);
    }
    Ok(())
}
