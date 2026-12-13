mod support;
use anyhow::Result;
use builder_delivery::{bundle, verify};
use builder_render::{compose, raster::Raster};
use serde_json::{Value, json};
use std::{
    fs::{self, File},
    path::Path,
};

fn manifest(root: &Path, rows: Value) -> Result<()> {
    let mut info = png::Info::with_size(256, 3000);
    info.color_type = png::ColorType::Grayscale;
    info.bit_depth = png::BitDepth::Eight;
    Raster {
        info,
        pixels: vec![172; 256 * 3000],
    }
    .save(&root.join("art.png"))?;
    let data = json!({"title":"Nightfall","publication_mode":"manual","pages":[{
        "id":"p","art":"art.png","safe_cuts_y":rows,"regions":[
        {"id":"a","kind":"dialogue","text":"Hello","x":12,"y":10,"w":190,"h":70,
         "tail_x":65,"tail_y":118,"font_size":18,"min_font_size":14},
        {"id":"b","kind":"dialogue","text":"Below","x":12,"y":1800,"w":190,"h":70,
         "tail_x":65,"tail_y":1908,"font_size":18,"min_font_size":14}]}]});
    fs::write(root.join("composition.json"), serde_json::to_vec(&data)?)?;
    Ok(())
}

fn read(path: &Path) -> Result<Value> {
    Ok(serde_json::from_reader(File::open(path)?)?)
}

#[test]
fn dark_pages_split_at_reviewed_rows_in_both_editions_and_reopen() -> Result<()> {
    let tmp = tempfile::tempdir()?;
    let root = tmp.path();
    let source = root.join("composition.json");
    let book = root.join("book");
    manifest(root, json!([]))?;
    compose(&source, &book)?;
    let original = read(&book.join("book.json"))?;
    assert_eq!(
        builder_delivery::publication_status(root, &book)?["status"],
        "needs_review"
    );
    let web = root.join("reading.zip");
    {
        let approval = support::approve(root, &book)?;
        assert!(bundle(&approval, &web, "webtoon").is_err());
        assert!(!web.exists());
    }
    manifest(root, json!([1500]))?;
    compose(&source, &book)?;
    let after = read(&book.join("book.json"))?;
    let page = &after["pages"][0];
    assert_ne!(original["pages"][0]["revision"], page["revision"]);
    assert_eq!(
        builder_delivery::publication_status(root, &book)?["status"],
        "stale"
    );
    assert!(builder_delivery::require_publication_approval(root, &book).is_err());
    let approval = support::approve(root, &book)?;
    bundle(&approval, &web, "webtoon")?;
    let slices = root.join("sliced");
    zip::ZipArchive::new(File::open(web)?)?.extract(&slices)?;
    let m = read(&slices.join("webtoon.json"))?;
    assert_eq!(m["slices"].as_array().unwrap().len(), 2);
    assert_eq!(m["slices"][1]["source_offset_y"], 1500);
    let map = read(&slices.join("slices/s000002/text-map.json"))?;
    assert_eq!(map["regions"][0]["bounds_px"]["y"], 300);
    assert_eq!(map["regions"][0]["tail"], json!([65, 408]));
    for edition in ["clean", "lettered"] {
        let mut pixels = Vec::new();
        for id in ["s000001", "s000002"] {
            let file = slices.join(format!("slices/{id}/{edition}.png"));
            pixels.extend(Raster::load(&file)?.pixels);
        }
        let src = book.join(page[edition].as_str().unwrap());
        assert_eq!(pixels, Raster::load(&src)?.pixels);
    }
    let packet = root.join("editable.zip");
    bundle(&approval, &packet, "editable")?;
    let editable = root.join("editable");
    zip::ZipArchive::new(File::open(packet)?)?.extract(&editable)?;
    let input = editable.join("composition.json");
    assert_eq!(read(&input)?["pages"][0]["safe_cuts_y"], json!([1500]));
    let restored = root.join("restored");
    compose(&input, &restored)?;
    verify(&restored)?;
    assert_eq!(
        fs::read(book.join("book.json"))?,
        fs::read(restored.join("book.json"))?
    );
    Ok(())
}

#[test]
fn invalid_rows_never_replace_a_good_index() -> Result<()> {
    let tmp = tempfile::tempdir()?;
    let root = tmp.path();
    let book = root.join("book");
    let input = root.join("composition.json");
    manifest(root, json!([119, 1500, 1800]))?;
    compose(&input, &book)?;
    let original = fs::read(book.join("book.json"))?;
    for rows in [
        json!([0]),
        json!([3000]),
        json!([40]),
        json!([96]),
        json!([118]),
        json!([1801]),
        json!([1500, 1500]),
        json!([1800, 1500]),
        json!(["1500"]),
    ] {
        manifest(root, rows.clone())?;
        assert!(compose(&input, &book).is_err(), "{rows}");
        assert_eq!(fs::read(book.join("book.json"))?, original);
    }
    verify(&book)?;
    let mut mismatch: Value = serde_json::from_slice(&original)?;
    mismatch["composition"]["pages"][0]["safe_cuts_y"] = json!([1501]);
    fs::write(book.join("book.json"), serde_json::to_vec(&mismatch)?)?;
    assert!(verify(&book).is_err());
    Ok(())
}
