mod support;

use anyhow::{Context, Result};
use builder_render::{
    FontFace, compose,
    raster::{Raster, file_sha, save_mask, sha},
};
use serde_json::{Value, json};
use std::{
    fs::{self, File},
    io::Cursor,
    path::{Path, PathBuf},
};

const PAGE_WIDTH: u32 = 320;
const PAGE_HEIGHT: u32 = 160;

fn fixture(root: &Path) -> Result<PathBuf> {
    let samples = vec![200; (PAGE_WIDTH * PAGE_HEIGHT) as usize];
    save_mask(&root.join("art.png"), PAGE_WIDTH, PAGE_HEIGHT, &samples)?;
    Ok(root.join("plan.json"))
}

fn write_plan(plan: &Path, region: &Value) -> Result<()> {
    write_regions(plan, std::slice::from_ref(region))
}

fn write_regions(plan: &Path, regions: &[Value]) -> Result<()> {
    let input = json!({
        "title": "Rain story",
        "pages": [{"id": "p1", "art": "art.png", "regions": regions}]
    });
    fs::write(plan, serde_json::to_vec(&input)?)?;
    Ok(())
}

#[test]
fn matching_ink_cannot_publish_with_or_without_a_visible_neighbor() -> Result<()> {
    let temp = tempfile::tempdir()?;
    let root = temp.path();
    let plan = fixture(root)?;
    let book = root.join("book");
    let mut wham = sfx("WHAM", 0, None);
    let mut tap = sfx("TAP", 0, None);
    tap["id"] = json!("tap");
    tap["x"] = json!(220);
    tap["w"] = json!(98);
    write_regions(&plan, &[wham.clone(), tap.clone()])?;
    compose(&plan, &book)?;
    let before = builder_delivery::verify(&book)?;
    assert!(before["pages"][0]["changed_pixels"].as_u64().unwrap_or(0) > 0);
    let index = read_json(&book.join("book.json"))?;
    let hashes = ["book.json", "pages/p1/current.json"]
        .into_iter()
        .chain(["clean", "lettered"].map(|key| index["pages"][0][key].as_str().unwrap_or_default()))
        .map(|name| Ok((book.join(name), file_sha(&book.join(name))?)))
        .collect::<Result<Vec<_>>>()?;
    let approval = support::approve(root, &book)?;
    let export = root.join("reviewed.zip");
    builder_delivery::bundle(&approval, &export, "editable")?;
    let original_export = file_sha(&export)?;
    drop(approval);

    wham["ink"] = json!(200);
    for regions in [vec![wham.clone()], vec![wham, tap]] {
        write_regions(&plan, &regions)?;
        let error = compose(&plan, &book).unwrap_err();
        let message = format!("{error:#}");
        assert!(message.contains("p1") && message.contains("sound"));
        assert!(message.contains("no visible contribution"));
        for (path, expected) in &hashes {
            assert_eq!(file_sha(path)?, *expected);
        }
        assert_eq!(file_sha(&export)?, original_export);
        assert_eq!(builder_delivery::verify(&book)?, before);
        builder_delivery::require_publication_approval(root, &book)?.check_current()?;
    }
    Ok(())
}

#[test]
fn outline_contributes_even_when_fill_matches_the_art() -> Result<()> {
    let temp = tempfile::tempdir()?;
    let root = temp.path();
    let plan = fixture(root)?;
    let book = root.join("book");
    let mut region = sfx("WHAM", 0, None);
    region["ink"] = json!(200);
    region["effect"]["outline_px"] = json!(2);
    region["effect"]["outline_ink"] = json!(19);
    let mut silent = caption(" ");
    silent["x"] = json!(220);
    silent["w"] = json!(98);
    write_regions(&plan, &[region, silent])?;
    compose(&plan, &book)?;
    let report = builder_delivery::verify(&book)?;
    assert!(report["pages"][0]["changed_pixels"].as_u64().unwrap_or(0) > 0);
    let (_, map) = text_map(&book)?;
    assert!(map["regions"][1]["raster_support_px"].is_null());
    Ok(())
}

#[test]
fn overlapping_text_must_contribute_in_the_final_layer_order() -> Result<()> {
    let temp = tempfile::tempdir()?;
    let root = temp.path();
    let plan = fixture(root)?;
    let mut first = sfx("WHAM", 0, None);
    first["ink"] = json!(199);
    let book = root.join("book");
    write_plan(&plan, &first)?;
    compose(&plan, &book)?;
    let report = builder_delivery::verify(&book)?;
    assert!(report["pages"][0]["changed_pixels"].as_u64().unwrap_or(0) > 0);

    let mut second = first.clone();
    second["id"] = json!("duplicate");
    write_regions(&plan, &[first.clone(), second.clone()])?;
    let error = compose(&plan, &book).unwrap_err();
    let message = format!("{error:#}");
    assert!(message.contains("sound") && message.contains("no visible contribution"));

    second["text"] = json!("TAP");
    second["ink"] = json!(19);
    second["effect"]["matrix"][2] = json!(24);
    write_regions(&plan, &[first, second])?;
    compose(&plan, &book)?;
    assert_eq!(builder_delivery::verify(&book)?["status"], "verified");
    Ok(())
}

#[test]
fn matching_color_on_transparent_art_contributes_visible_alpha() -> Result<()> {
    let temp = tempfile::tempdir()?;
    let root = temp.path();
    let plan = fixture(root)?;
    let mut art = Raster::load(&root.join("art.png"))?;
    art.info.color_type = png::ColorType::GrayscaleAlpha;
    art.pixels = art.pixels.iter().flat_map(|&ink| [ink, 0]).collect();
    art.save(&root.join("art.png"))?;
    let mut region = sfx("WHAM", 0, None);
    region["ink"] = json!(200);
    write_plan(&plan, &region)?;
    compose(&plan, &root.join("book"))?;
    let report = builder_delivery::verify(&root.join("book"))?;
    assert!(report["pages"][0]["changed_pixels"].as_u64().unwrap_or(0) > 0);
    Ok(())
}

#[test]
fn legacy_book_with_invisible_lettering_fails_independent_verification() -> Result<()> {
    let temp = tempfile::tempdir()?;
    let book = temp.path().join("legacy");
    // This edition was composed and approved by the 944701a CLI on synthetic art.
    let archive = include_bytes!("fixtures/legacy-neighbor.zip");
    zip::ZipArchive::new(Cursor::new(archive))?.extract(&book)?;
    let fonts = book.join("assets/fonts");
    fs::create_dir_all(&fonts)?;
    for face in [FontFace::BarlowSemibold, FontFace::BarlowSemiboldItalic] {
        let bytes = face.bytes();
        fs::write(fonts.join(format!("{}.ttf", sha(bytes))), bytes)?;
    }
    let index = book.join("book.json");
    let digest = file_sha(&index)?;
    let failure = builder_delivery::verify(&book).unwrap_err();
    assert!(failure.is::<builder_delivery::BookValidationFailure>());
    let message = format!("{failure:#}");
    assert!(message.contains("Verify page p1"));
    assert!(message.contains("wham") && message.contains("no visible contribution"));
    assert_eq!(file_sha(&index)?, digest);
    Ok(())
}

fn sfx(text: &str, shift: u32, occlusion: Option<&str>) -> Value {
    json!({
        "id": "sound", "kind": "sfx", "text": text, "font_face": "dejavu_sans_regular",
        "x": 10, "y": 20, "w": 200, "h": 100, "font_size": 24, "min_font_size": 24,
        "effect": {
            "matrix": [1, 0, shift, 0, 1, 0, 0, 0, 1], "occlusion": occlusion
        }
    })
}

fn caption(text: &str) -> Value {
    json!({
        "id": "caption", "kind": "caption", "text": text, "font_face": "dejavu_sans_regular",
        "x": 20, "y": 20, "w": 280, "h": 100, "font_size": 24, "min_font_size": 24
    })
}

fn read_json(path: &Path) -> Result<Value> {
    Ok(serde_json::from_reader(File::open(path)?)?)
}

fn text_map(book: &Path) -> Result<(PathBuf, Value)> {
    let index = read_json(&book.join("book.json"))?;
    let name = index["pages"][0]["text_map"]
        .as_str()
        .context("Text map path")?;
    let path = book.join(name);
    let data = read_json(&path)?;
    Ok((path, data))
}

fn rewrite_map(path: &Path, data: &Value) -> Result<()> {
    fs::write(path, serde_json::to_vec(data)?)?;
    let manifest = path
        .parent()
        .context("Revision directory")?
        .join("manifest.json");
    let mut metadata = read_json(&manifest)?;
    metadata["text_map_sha256"] = json!(file_sha(path)?);
    fs::write(manifest, serde_json::to_vec(&metadata)?)?;
    Ok(())
}

#[test]
fn shifted_or_fully_occluded_sound_effect_has_no_visible_glyphs() -> Result<()> {
    let temp = tempfile::tempdir()?;
    let root = temp.path();
    let plan = fixture(root)?;
    let mask = vec![255; (PAGE_WIDTH * PAGE_HEIGHT) as usize];
    save_mask(&root.join("cover.png"), PAGE_WIDTH, PAGE_HEIGHT, &mask)?;
    for region in [sfx("WHAM", 300, None), sfx("WHAM", 0, Some("cover.png"))] {
        write_plan(&plan, &region)?;
        let book = root.join("book");
        let err = compose(&plan, &book).unwrap_err();
        assert!(format!("{err:#}").contains("has no visible glyph ink"));
        assert!(!book.join("book.json").exists());
    }
    Ok(())
}

#[test]
fn verifier_checks_glyph_visibility_in_an_existing_revision() -> Result<()> {
    let temp = tempfile::tempdir()?;
    let root = temp.path();
    let plan = fixture(root)?;
    let shown = root.join("shown");
    write_plan(&plan, &sfx("WHAM", 0, None))?;
    compose(&plan, &shown)?;
    let (_, shown_map) = text_map(&shown)?;

    let book = root.join("book");
    write_plan(&plan, &sfx("", 300, None))?;
    compose(&plan, &book)?;
    let (map_path, mut data) = text_map(&book)?;
    let shifted = &mut data["regions"][0];
    for field in ["text", "lines", "language", "reader_text_evidence"] {
        shifted[field] = shown_map["regions"][0][field].clone();
    }
    rewrite_map(&map_path, &data)?;
    let err = builder_delivery::verify(&book).unwrap_err();
    assert!(format!("{err:#}").contains("has no visible glyph ink"));
    Ok(())
}

#[test]
fn partially_clipped_sound_and_empty_caption_are_still_composable() -> Result<()> {
    let temp = tempfile::tempdir()?;
    let root = temp.path();
    let plan = fixture(root)?;
    let book = root.join("book");
    let input = json!({
        "title": "Rain story",
        "pages": [{"id": "p1", "art": "art.png", "regions": [sfx("WHAM", 235, None), caption("  ")]}]
    });
    fs::write(&plan, serde_json::to_vec(&input)?)?;
    compose(&plan, &book)?;
    let (_, map) = text_map(&book)?;
    assert!(map["regions"][0]["raster_support_px"].is_object());
    assert!(map["regions"][1]["raster_support_px"].is_null());
    let report = builder_delivery::verify(&book)?;
    assert_eq!(report["pages"][0]["ink_at_canvas_edge"], json!(["sound"]));
    Ok(())
}

#[test]
fn visible_persian_text_has_structural_proof_and_cannot_be_approved_as_english() -> Result<()> {
    let temp = tempfile::tempdir()?;
    let root = temp.path();
    let plan = fixture(root)?;
    let book = root.join("book");
    write_plan(&plan, &caption("باران می بارد."))?;
    compose(&plan, &book)?;
    let (_, map) = text_map(&book)?;
    assert_eq!(map["regions"][0]["language"], "und");
    let report = builder_delivery::verify(&book)?;
    assert_eq!(report["status"], "verified");
    assert_eq!(report["reader_language"]["status"], "script_conflict");
    let err = support::approve(root, &book)
        .err()
        .context("Unexpected approval")?;
    assert!(format!("{err:#}").contains("English reader-text validation"));
    Ok(())
}

#[test]
fn relettering_proves_the_new_text_and_requires_a_new_book_approval() -> Result<()> {
    let temp = tempfile::tempdir()?;
    let root = temp.path();
    let plan = fixture(root)?;
    let book = root.join("book");
    write_plan(&plan, &caption("Zoë left at 7."))?;
    compose(&plan, &book)?;
    let approval = support::approve(root, &book)?;
    let initial = read_json(&book.join("book.json"))?;
    let (_, old) = text_map(&book)?;
    approval.check_current()?;
    drop(approval);

    write_plan(&plan, &caption("José left at 8."))?;
    compose(&plan, &book)?;
    let next = read_json(&book.join("book.json"))?;
    let (_, new) = text_map(&book)?;
    assert_eq!(
        initial["pages"][0]["clean_sha256"],
        next["pages"][0]["clean_sha256"]
    );
    assert_ne!(
        old["regions"][0]["reader_text_evidence"]["text_sha256"],
        new["regions"][0]["reader_text_evidence"]["text_sha256"]
    );
    assert_eq!(
        builder_delivery::verify(&book)?["reader_language"]["status"],
        "screened"
    );
    assert!(builder_delivery::require_publication_approval(root, &book).is_err());
    support::approve(root, &book)?;
    Ok(())
}

#[test]
fn a_legacy_map_can_be_inspected_and_requires_current_reader_text_evidence() -> Result<()> {
    let temp = tempfile::tempdir()?;
    let root = temp.path();
    let plan = fixture(root)?;
    let book = root.join("book");
    write_plan(&plan, &caption("Read the old draft."))?;
    compose(&plan, &book)?;
    let (map_path, mut map) = text_map(&book)?;
    map["regions"][0]["reader_text_evidence"]["text_sha256"] = json!("0".repeat(64));
    rewrite_map(&map_path, &map)?;
    let err = builder_delivery::verify(&book).unwrap_err();
    assert!(format!("{err:#}").contains("differs from the current text"));
    map["regions"][0]
        .as_object_mut()
        .context("Region record")?
        .remove("reader_text_evidence");
    rewrite_map(&map_path, &map)?;
    let report = builder_delivery::verify(&book)?;
    assert_eq!(report["status"], "verified");
    assert_eq!(report["reader_language"]["status"], "needs_review");
    assert!(support::approve(root, &book).is_err());
    Ok(())
}

#[test]
fn projectively_equivalent_text_matrices_render_identical_ink() -> Result<()> {
    let temp = tempfile::tempdir()?;
    let root = temp.path();
    let plan = fixture(root)?;
    let matrix = [1.0, 0.04, 10.0, -0.01, 1.0, 2.0, 0.0004, 0.0001, 1.0];
    let mut rendered = Vec::new();
    for factor in [1.0, 2.0, -1.0, 0.0001] {
        let mut region = sfx("WHAM", 0, None);
        region["effect"]["matrix"] = json!(matrix.map(|v| v * factor));
        write_plan(&plan, &region)?;
        let book = root.join("book");
        compose(&plan, &book)?;
        builder_delivery::verify(&book)?;
        let index = read_json(&book.join("book.json"))?;
        rendered.push(index["pages"][0]["lettered_sha256"].clone());
    }
    assert!(rendered.iter().all(|sha| sha == &rendered[0]));
    Ok(())
}
