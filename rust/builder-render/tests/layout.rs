use anyhow::Result;
use builder_render::{
    assemble_page_assets, prepare_layout,
    raster::{Raster, file_sha},
};
use serde_json::{Value, json};
use std::{
    fs::{self, File},
    path::Path,
};

fn sample(dir: &Path) -> Result<String> {
    let path = dir.join("fixture.png");
    let mut enc = png::Encoder::new(File::create(&path)?, 6, 4);
    enc.set_color(png::ColorType::Grayscale);
    enc.set_depth(png::BitDepth::Sixteen);
    let samples: Vec<_> = (0..24u16)
        .flat_map(|v| (0x1234 + v).to_be_bytes())
        .collect();
    let mut writer = enc.write_header()?;
    writer.write_image_data(&samples)?;
    writer.finish()?;
    file_sha(&path)
}
#[test]
fn rtl_crops_keep_native_16bit_samples_and_normalized_bands() -> Result<()> {
    let d = tempfile::tempdir()?;
    let r = d.path();
    let hash = sample(r)?;
    let out = r.join("result");
    let mut plan = json!({"title":"Fixture","trim":[12,16],"margin":1,"pages":[{"id":"p","safe_cuts_y":[13],"source_pages":[3],"header":2,"footer":1,"rows":[{"caption_height":3,"panels":[
        {"id":"right","art":"fixture.png","sha256":hash,"crop":[2,0,4,4],"regions":[{"id":"r","kind":"speech","text":"Hi","source_pages":[3],"font_face":"dejavu_sans_bold_oblique","balloon_shape":"oval","space":"caption","rect":[0.25,0.0,0.50,1.0],"tail":[0.5,1.0],"tail_space":"art"}]},
        {"id":"left","art":"fixture.png","sha256":hash,"crop":[0,0,2,4]}]}]}]});
    let path = r.join("plan.json");
    fs::write(&path, serde_json::to_vec(&plan)?)?;
    let prepared = prepare_layout(&path, &out)?;
    let manifest = out.join("composition.json");
    let before = fs::read(&manifest)?;
    assert_eq!(prepared["sha256"], file_sha(&manifest)?);
    let data: Value = serde_json::from_slice(&before)?;
    let pg = &data["pages"][0];
    assert_eq!(pg["safe_cuts_y"], json!([13]));
    let region = &pg["regions"][0];
    assert_eq!(region["font_face"], "dejavu_sans_bold_oblique");
    assert_eq!(region["balloon_shape"], "oval");
    for (k, n) in [
        ("x", 6),
        ("y", 9),
        ("w", 2),
        ("h", 3),
        ("tail_x", 7),
        ("tail_y", 8),
    ] {
        assert_eq!(region[k], n)
    }
    let p = Raster::load(&out.join(pg["art"].as_str().unwrap()))?;
    assert_eq!(p.info.bit_depth, png::BitDepth::Sixteen);
    for y in 0..4 {
        for x in 0..6 {
            let i = ((y + 5) * 12 + (x + 3)) * 2;
            assert_eq!(p.sample(i), 0x1234 + (y * 6 + x) as u64);
        }
    }
    for cuts in [
        json!([0]),
        json!([16]),
        json!([9]),
        json!([11]),
        json!([13, 13]),
        json!([14, 13]),
    ] {
        plan["pages"][0]["safe_cuts_y"] = cuts.clone();
        fs::write(&path, serde_json::to_vec(&plan)?)?;
        assert!(prepare_layout(&path, &out).is_err(), "{cuts}");
        assert_eq!(fs::read(&manifest)?, before);
    }
    plan["pages"][0]["safe_cuts_y"] = json!([8, 12, 13]);
    fs::write(&path, serde_json::to_vec(&plan)?)?;
    prepare_layout(&path, &out)?;
    let before = fs::read(&manifest)?;
    plan["trim"] = json!([2, 2]);
    fs::write(&path, serde_json::to_vec(&plan)?)?;
    assert!(prepare_layout(&path, &out).is_err());
    assert_eq!(fs::read(&manifest)?, before);
    Ok(())
}
#[test]
fn layout_receipt_contract() -> Result<()> {
    let temp = tempfile::tempdir()?;
    let root = temp.path();
    let hash = sample(root)?;
    let plan = root.join("plan.json");
    let layout = root.join("layout");
    let book = root.join("book");
    fs::write(
        &plan,
        serde_json::to_vec(
            &json!({"title":"Receipt","pages":[{"id":"p","rows":[{"panels":[{"id":"panel","art":"fixture.png","sha256":hash}]}]}]}),
        )?,
    )?;
    prepare_layout(&plan, &layout)?;
    let input = layout.join("composition.json");
    builder_render::compose(&input, &book)?;
    let intact = fs::read(book.join("book.json"))?;
    let raw: Value = serde_json::from_slice(&fs::read(&input)?)?;
    let receipt = layout.join(raw["layout_receipt"].as_str().unwrap());
    let original = fs::read(&receipt)?;
    fs::write(&receipt, b"wrong receipt")?;
    assert!(builder_render::compose(&input, &book).is_err());
    assert_eq!(fs::read(book.join("book.json"))?, intact);
    fs::write(&receipt, original)?;
    let art = layout.join(raw["pages"][0]["art"].as_str().unwrap());
    let mut raster = Raster::load(&art)?;
    raster.pixels[0] ^= 1;
    raster.save(&art)?;
    assert!(builder_render::compose(&input, &book).is_err());
    assert_eq!(fs::read(book.join("book.json"))?, intact);
    Ok(())
}

#[test]
fn job_assembly_checks_accepted_hash_crop_and_clip() -> Result<()> {
    let d = tempfile::tempdir()?;
    let r = d.path();
    let hash = sample(r)?;
    let mut assets = json!({"plan_id":"fixture","page_id":"p1","width":9,"height":7,"fit":"contain","parts":[{"job_id":"j","request_sha256":hash,"path":"fixture.png","sha256":hash,"rect":[0,0,9,7],"panel_ids":["p1"]}]});
    let accepted = assemble_page_assets(r, &assets)?;
    let gray = Raster::load(&r.join(accepted["art"].as_str().unwrap()))?;
    assert_eq!(gray.sample((9 + 1) * 2), 0x1234);
    assert_eq!(gray.sample(0), 65535);
    assets["fit"] = json!("cover");
    assert!(assemble_page_assets(r, &assets).is_err());
    assets["width"] = json!(2);
    assets["height"] = json!(2);
    assets["parts"][0]["rect"] = json!([0, 0, 2, 2]);
    assets["parts"][0]["crop"] = json!([2, 1, 2, 2]);
    let clipped = assemble_page_assets(r, &assets)?;
    let gray = Raster::load(&r.join(clipped["art"].as_str().unwrap()))?;
    assert_eq!(gray.sample(0), 0x1234 + 8);
    assets["parts"][0]["sha256"] = json!("1".repeat(64));
    assert!(assemble_page_assets(r, &assets).is_err());
    assets["parts"][0]["path"] = json!("../outside.png");
    assert!(assemble_page_assets(r, &assets).is_err());
    Ok(())
}
