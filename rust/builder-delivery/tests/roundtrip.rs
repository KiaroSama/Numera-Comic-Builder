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
fn editable_consistency_contract() -> Result<()> {
    let temp = tempfile::tempdir()?;
    let book = fixture(temp.path())?;
    let index = book.join("book.json");
    let original = fs::read(&index)?;
    let data: Value = serde_json::from_slice(&original)?;
    for mutation in ["text", "art", "order"] {
        let mut changed = data.clone();
        let page = &mut changed["composition"]["pages"][0];
        match mutation {
            "text" => page["regions"][0]["text"] = json!("Wrong words."),
            "art" => page["art"] = json!("wrong.png"),
            "order" => page["regions"].as_array_mut().unwrap().swap(0, 1),
            _ => unreachable!(),
        }
        fs::write(&index, serde_json::to_vec(&changed)?)?;
        assert!(verify(&book).is_err(), "accepted {mutation} mutation");
    }
    fs::write(&index, &original)?;
    verify(&book)?;
    let mut legacy = data;
    legacy["composition"] = Value::Null;
    fs::write(&index, serde_json::to_vec(&legacy)?)?;
    verify(&book)?;
    Ok(())
}

#[test]
fn barlow_license_contract() -> Result<()> {
    let temp = tempfile::tempdir()?;
    let book = fixture(temp.path())?;
    let notice = book.join("assets/fonts/OFL.txt");
    let canonical = fs::read_to_string(&notice)?;
    let legacy = canonical.replace("\r\n", "\n").replace("\n", "\r\n");
    fs::write(&notice, &legacy)?;
    compose(&temp.path().join("composition.json"), &book)?;
    verify(&book)?;
    let approval = support::approve(temp.path(), &book)?;
    let output = temp.path().join("legacy.zip");
    bundle(&approval, &output, "editable")?;
    let mut zip = zip::ZipArchive::new(File::open(output)?)?;
    let mut saved = Vec::new();
    zip.by_name("assets/fonts/OFL.txt")?
        .read_to_end(&mut saved)?;
    assert_eq!(saved, legacy.as_bytes());
    assert_eq!(fs::read(&notice)?, saved);
    let mut changed = saved;
    changed[0] ^= 1;
    fs::write(&notice, changed)?;
    assert!(verify(&book).is_err());
    Ok(())
}

#[test]
fn bundle_replay_contract() -> Result<()> {
    let temp = tempfile::tempdir()?;
    let book = fixture(temp.path())?;
    let output = temp.path().join("book.zip");
    let approval = support::approve(temp.path(), &book)?;
    bundle(&approval, &output, "editable")?;
    let original = fs::read(&output)?;
    let index = json_file(&book.join("book.json"))?;
    let page = book.join(index["pages"][0]["clean"].as_str().unwrap());
    let mut pixels = Raster::load(&page)?;
    pixels.pixels[0] ^= 1;
    pixels.save(&page)?;
    assert!(bundle(&approval, &output, "editable").is_err());
    assert_eq!(fs::read(&output)?, original);
    assert!(approval.check_current().is_err());
    Ok(())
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

#[test]
fn legacy_editable_manifest_restores_relative_assets_manual_mode_and_page_links() -> Result<()> {
    let tmp = tempfile::tempdir()?;
    let root = tmp.path();
    let book = fixture(root)?;
    let plan = root.join("composition.json");
    let mut source = json_file(&plan)?;
    source["pages"][0]["beat_ids"] = json!(["pier"]);
    fs::write(&plan, serde_json::to_vec(&source)?)?;
    compose(&plan, &book)?;
    let file = book.join("book.json");
    let mut index = json_file(&file)?;
    index.as_object_mut().unwrap().remove("composition");
    fs::write(file, serde_json::to_vec(&index)?)?;
    let approval = support::approve(root, &book)?;
    let path = root.join("old.zip");
    bundle(&approval, &path, "editable")?;
    let extracted = root.join("extracted");
    zip::ZipArchive::new(File::open(&path)?)?.extract(&extracted)?;
    let recovered = extracted.join("composition.json");
    let manifest = json_file(&recovered)?;
    assert_eq!(manifest["publication_mode"], "manual");
    assert_eq!(manifest["pages"][0]["beat_ids"], json!(["pier"]));
    let mask = manifest["pages"][0]["regions"][1]["effect"]["occlusion"]
        .as_str()
        .unwrap();
    assert!(extracted.join(mask).is_file());
    let rebuilt = root.join("rebuilt");
    compose(&recovered, &rebuilt)?;
    let next = json_file(&rebuilt.join("book.json"))?;
    for key in ["clean_sha256", "lettered_sha256"] {
        assert_eq!(index["pages"][0][key], next["pages"][0][key]);
    }
    support::approve(root, &rebuilt)?;
    let mut renamed = manifest;
    renamed["title"] = json!("The Pier");
    fs::write(&recovered, serde_json::to_vec(&renamed)?)?;
    compose(&recovered, &rebuilt)?;
    assert_eq!(
        json_file(&rebuilt.join("book.json"))?["pages"],
        index["pages"]
    );
    renamed["pages"][0]["regions"][0]["text"] = json!("Run!");
    fs::write(&recovered, serde_json::to_vec(&renamed)?)?;
    compose(&recovered, &rebuilt)?;
    verify(&rebuilt)?;
    let edited = json_file(&rebuilt.join("book.json"))?;
    assert_ne!(
        edited["pages"][0]["lettered_sha256"],
        index["pages"][0]["lettered_sha256"]
    );
    Ok(())
}

#[test]
fn effect_free_editable_books_retain_the_index_and_each_unchanged_page() -> Result<()> {
    let tmp = tempfile::tempdir()?;
    let root = tmp.path();
    let book = fixture(root)?;
    let input = root.join("composition.json");
    let mut plan = json_file(&input)?;
    let mut first = plan["pages"][0].clone();
    first["regions"].as_array_mut().unwrap().truncate(1);
    fs::create_dir(root.join("pages"))?;
    fs::copy(root.join("original.png"), root.join("pages/portrait.png"))?;
    first["art"] = json!("pages/portrait.png");
    // An authored composition may sit beside an unrelated bundle index.
    fs::write(root.join("bundle.json"), b"{}")?;
    let mut second = first.clone();
    second["id"] = json!("p2");
    plan["pages"] = json!([first, second]);
    fs::write(&input, serde_json::to_vec(&plan)?)?;
    compose(&input, &book)?;
    let captured = fs::read(book.join("book.json"))?;
    let old: Value = serde_json::from_slice(&captured)?;
    let approval = support::approve(root, &book)?;
    let archive = root.join("plain.zip");
    bundle(&approval, &archive, "editable")?;
    let files = root.join("extracted");
    zip::ZipArchive::new(File::open(archive)?)?.extract(&files)?;
    let editable = files.join("composition.json");
    let restored = root.join("restored");
    compose(&editable, &restored)?;
    assert_eq!(fs::read(restored.join("book.json"))?, captured);
    assert_eq!(verify(&restored)?["page_count"], 2);
    assert_eq!(
        builder_delivery::publication_status(root, &restored)?["status"],
        "needs_review"
    );
    let mut revised = json_file(&editable)?;
    revised["pages"][1]["regions"][0]["text"] = json!("Wait.");
    fs::write(&editable, serde_json::to_vec(&revised)?)?;
    compose(&editable, &restored)?;
    let updated = json_file(&restored.join("book.json"))?;
    assert_eq!(updated["pages"][0], old["pages"][0]);
    assert_ne!(updated["pages"][1]["revision"], old["pages"][1]["revision"]);
    assert_ne!(
        updated["pages"][1]["lettered_sha256"],
        old["pages"][1]["lettered_sha256"]
    );
    revised["pages"].as_array_mut().unwrap().swap(0, 1);
    fs::write(&editable, serde_json::to_vec(&revised)?)?;
    compose(&editable, &restored)?;
    let index = restored.join("book.json");
    let previous = fs::read(&index)?;
    let swapped: Value = serde_json::from_slice(&previous)?;
    assert_eq!(swapped["pages"][1], old["pages"][0]);
    assert_eq!(swapped["pages"][0], updated["pages"][1]);
    let map = files.join(old["pages"][0]["text_map"].as_str().unwrap());
    let valid = fs::read(&map)?;
    fs::write(&map, b"{}")?;
    assert!(compose(&editable, &restored).is_err());
    assert_eq!(fs::read(&index)?, previous);
    fs::write(&map, valid)?;
    compose(&editable, &restored)?;
    assert_eq!(fs::read(&index)?, previous);
    verify(&restored)?;
    Ok(())
}

#[test]
fn existing_revisions_check_the_same_archive_bytes_as_a_fresh_restore() -> Result<()> {
    let tmp = tempfile::tempdir()?;
    let root = tmp.path();
    let book = fixture(root)?;
    let approval = support::approve(root, &book)?;
    let archive = root.join("book.zip");
    bundle(&approval, &archive, "editable")?;
    let files = root.join("extracted");
    zip::ZipArchive::new(File::open(archive)?)?.extract(&files)?;
    let editable = files.join("composition.json");
    let restored = root.join("restored");
    compose(&editable, &restored)?;
    let index = restored.join("book.json");
    let original = fs::read(&index)?;
    let model: Value = serde_json::from_slice(&original)?;
    let map = model["pages"][0]["text_map"].as_str().unwrap();
    for name in ["manifest.json", "index-entry.json"] {
        let source = files.join(map).with_file_name(name);
        let destination = restored.join(map).with_file_name(name);
        let unchanged = fs::read(&source)?;
        let mut revised = unchanged.clone();
        revised.push(b'\n');
        fs::write(&source, &revised)?;
        for out in [&restored, &root.join("fresh")] {
            let error = compose(&editable, out).unwrap_err();
            assert!(
                format!("{error:#}").contains("Archived bytes differ"),
                "{error:#}"
            );
        }
        assert_eq!(fs::read(&index)?, original);
        assert_eq!(fs::read(&destination)?, unchanged);
        assert!(!root.join("fresh/book.json").exists());
        fs::write(&source, &unchanged)?;
    }
    compose(&editable, &restored)?;
    assert_eq!(fs::read(index)?, original);
    verify(&restored)?;
    Ok(())
}
