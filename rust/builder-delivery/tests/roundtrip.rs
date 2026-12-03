mod support;
use anyhow::Result;
use builder_delivery::{bundle, verify};
use builder_render::{
    compose,
    raster::{Raster, file_sha},
};
use serde_json::{Value, json};
use std::{
    fs::{self, File},
    io::Read,
    path::Path,
};

fn fixture(root: &Path) -> Result<std::path::PathBuf> {
    let art = root.join("original.png");
    let mut enc = png::Encoder::new(File::create(&art)?, 200, 140);
    enc.set_color(png::ColorType::Grayscale);
    enc.set_depth(png::BitDepth::Eight);
    let mut w = enc.write_header()?;
    w.write_image_data(&vec![200; 200 * 140])?;
    w.finish()?;
    let occlusion = root.join("foreground.png");
    let mut cover = Raster::load(&art)?;
    cover.pixels.fill(0);
    for row in cover.pixels.as_chunks_mut::<200>().0 {
        row[95..105].fill(255);
    }
    cover.save(&occlusion)?;
    let plan = root.join("composition.json");
    fs::write(
        &plan,
        serde_json::to_vec(&json!({
        "title":"Proof","publication_mode":"manual","pages":[{"id":"p1","art":"original.png","source_pages":[4],"regions":[
          {"id":"r1","panel_id":"panel1","kind":"dialogue","text":"Look.","x":10,"y":12,"w":160,"h":72,
          "tail_x":70,"tail_y":115,"font_size":18,"min_font_size":14},
          {"id":"s1","kind":"sfx","text":"CLACK","x":25,"y":84,"w":155,"h":42,"font_size":22,
          "effect":{"matrix":[1,0.08,0,-0.05,1,2,0.0001,0,1],"bend_px":4,"outline_px":2,
          "outline_ink":255,"occlusion":"foreground.png"}}]}]}))?,
    )?;
    let out = root.join("book");
    compose(&plan, &out)?;
    Ok(out)
}
fn json_file(path: &Path) -> Result<Value> {
    Ok(serde_json::from_reader(File::open(path)?)?)
}
#[test]
fn native_editable_roundtrip_preserves_both_page_editions() -> Result<()> {
    let tmp = tempfile::tempdir()?;
    let book = fixture(tmp.path())?;
    assert_eq!(verify(&book)?["page_count"], 1);
    let archive = tmp.path().join("sample.zip");
    let approval = support::approve(tmp.path(), &book)?;
    bundle(&approval, &archive, "editable")?;
    let files = tmp.path().join("extracted");
    let mut zip = zip::ZipArchive::new(File::open(archive)?)?;
    zip.extract(&files)?;
    assert_eq!(verify(&files)?["page_count"], 1);
    let next = tmp.path().join("edited");
    compose(&files.join("composition.json"), &next)?;
    let old = json_file(&book.join("book.json"))?;
    let new = json_file(&next.join("book.json"))?;
    for field in ["clean_sha256", "lettered_sha256"] {
        assert_eq!(old["pages"][0][field], new["pages"][0][field]);
    }
    let web = tmp.path().join("webtoon.zip");
    bundle(&approval, &web, "webtoon")?;
    let mut z = zip::ZipArchive::new(File::open(web)?)?;
    let m: Value = serde_json::from_reader(z.by_name("webtoon.json")?)?;
    assert_eq!(m["slices"][0]["source_offset_y"], 0);
    let maps: Value = serde_json::from_reader(z.by_name("slices/s000001/text-map.json")?)?;
    let sfx = &maps["regions"][1];
    assert_eq!(sfx["transform"]["local_origin"], json!([25, 84]));
    assert_eq!(sfx["transform"]["outline_px"], 2);
    assert!(sfx["raster_support_px"]["width"].as_u64().unwrap_or(0) > 10);
    let mut bytes = Vec::new();
    z.by_name("slices/s000001/clean.png")?
        .read_to_end(&mut bytes)?;
    let clean_png = tmp.path().join("exported.png");
    fs::write(&clean_png, bytes)?;
    let expected = Raster::load(&book.join(old["pages"][0]["clean"].as_str().unwrap()))?;
    assert_eq!(Raster::load(&clean_png)?.pixel_sha(), expected.pixel_sha());
    Ok(())
}
#[test]
fn even_a_rehashed_forged_mask_is_rejected() -> Result<()> {
    let tmp = tempfile::tempdir()?;
    let book = fixture(tmp.path())?;
    let approval = support::approve(tmp.path(), &book)?;
    let idx = json_file(&book.join("book.json"))?;
    let map = book.join(idx["pages"][0]["text_map"].as_str().unwrap());
    let revision = map.parent().unwrap();
    let mask = revision.join("layers/text-mask.png");
    let mut ras = Raster::load(&mask)?;
    ras.pixels.fill(255);
    ras.save(&mask)?;
    let path = revision.join("manifest.json");
    let mut m = json_file(&path)?;
    m["mask_sha256"] = json!(file_sha(&mask)?);
    fs::write(path, serde_json::to_vec(&m)?)?;
    assert!(format!("{:#}", verify(&book).unwrap_err()).contains("union of rendered glyph"));
    let target = tmp.path().join("existing.zip");
    fs::write(&target, b"previous output")?;
    assert!(bundle(&approval, &target, "editable").is_err());
    assert_eq!(fs::read(target)?.as_slice(), b"previous output");
    Ok(())
}
#[test]
fn an_interrupted_page_pointer_does_not_mix_published_revisions() -> Result<()> {
    let tmp = tempfile::tempdir()?;
    let book = fixture(tmp.path())?;
    fs::write(
        book.join("pages/p1/current.json"),
        br#"{"revision":"candidate"}"#,
    )?;
    let report = verify(&book)?;
    assert_eq!(
        report["pages"][0]["page_pointer"],
        "differs_from_published_book"
    );
    Ok(())
}
