use anyhow::Result;
use builder_host::cast_reference_plan;
use image::{DynamicImage, ImageFormat, Rgb, RgbImage};
use serde_json::{Value, json};
use sha2::{Digest, Sha256};
use std::fs;
use std::io::Cursor;
use std::path::Path;
use tempfile::tempdir;

const VIEWS: [&str; 6] = [
    "face_front",
    "face_three_quarter",
    "face_profile",
    "body_front",
    "body_side",
    "body_back",
];

fn picture(root: &Path, marker: u8, format: ImageFormat, views: Value) -> Result<Value> {
    let image = RgbImage::from_pixel(60, 40, Rgb([marker, 28, 102]));
    let mut bytes = Cursor::new(Vec::new());
    DynamicImage::ImageRgb8(image).write_to(&mut bytes, format)?;
    let bytes = bytes.into_inner();
    let digest = hex::encode(Sha256::digest(&bytes));
    let path = format!("assets/sha256/{digest}");
    fs::create_dir_all(root.join("assets/sha256"))?;
    fs::write(root.join(&path), bytes)?;
    Ok(
        json!({"path":path,"sha256":digest,"locator":format!("User-supplied study {marker}"),"views":views}),
    )
}

fn plan(root: &Path, images: Value) -> Result<Value> {
    let doc = root.join("references.json");
    fs::write(
        &doc,
        serde_json::to_vec(&json!({
            "project_id":"book","cast_id":"artist","revision":2,"images":images
        }))?,
    )?;
    cast_reference_plan(root, &doc)
}

#[test]
fn unknown_and_partial_photographs_keep_evidence_and_resolve_priority() -> Result<()> {
    let d = tempdir()?;
    let root = d.path();
    let mut unknown = picture(root, 3, ImageFormat::Jpeg, json!([]))?;
    unknown["role"] = json!("costume");
    let empty = plan(root, json!([unknown]))?;
    assert_eq!(empty["mode"], "complete_missing");
    assert_eq!(empty["missing_views"], json!(VIEWS));
    assert_eq!(empty["views"].as_array().unwrap().len(), 6);
    assert!(empty["views"][0]["source"].is_null());
    assert_eq!(empty["source_images"][0]["format"], "jpeg");
    let original = picture(
        root,
        4,
        ImageFormat::Png,
        json!([
            {"view":"face_front","rect_px":[22,2,16,14]},
            {"view":"body_front","rect_px":[0,0,60,40]}
        ]),
    )?;
    let alternative = picture(
        root,
        5,
        ImageFormat::WebP,
        json!([
            {"view":"face_front","rect_px":[0,0,60,40]},{"view":"face_profile","rect_px":[1,1,16,14]}
        ]),
    )?;
    let result = plan(root, json!([unknown, original, alternative]))?;
    assert_eq!(result["views"][0]["source"]["source_index"], 1);
    assert_eq!(result["views"][0]["source"]["path"], original["path"]);
    assert_eq!(
        result["views"][0]["source"]["working_path"],
        original["path"]
    );
    assert_eq!(
        result["views"][0]["source"]["working_sha256"],
        original["sha256"]
    );
    assert_eq!(result["views"][2]["source"]["source_index"], 2);
    assert_eq!(
        result["views"][3]["source"]["rect_px"],
        json!([0, 0, 60, 40])
    );
    assert_eq!(
        result["missing_views"],
        json!(["face_three_quarter", "body_side", "body_back"])
    );
    assert_eq!(result["source_images"][0]["role"], "costume");
    assert_eq!(
        result["source_images"][2]["views"]
            .as_array()
            .unwrap()
            .len(),
        2
    );
    assert_eq!(result["source_images"][2]["format"], "webp");
    for candidate in [&result["source_images"][0], &result["source_images"][2]] {
        let encoded = fs::read(root.join(candidate["path"].as_str().unwrap()))?;
        let working = fs::read(root.join(candidate["working_path"].as_str().unwrap()))?;
        let source = image::load_from_memory(&encoded)?;
        let decoded = image::load_from_memory_with_format(&working, ImageFormat::Png)?;
        assert_eq!(source.color(), decoded.color());
        assert_eq!(source.as_bytes(), decoded.as_bytes());
        assert_eq!(
            candidate["working_sha256"],
            hex::encode(Sha256::digest(&working))
        );
    }
    Ok(())
}

#[test]
fn six_separate_and_an_atlas_are_complete_without_modifying_originals() -> Result<()> {
    let d = tempdir()?;
    let root = d.path();
    let mut images = Vec::new();
    let mut atlas_views = Vec::new();
    for (i, name) in VIEWS.iter().enumerate() {
        images.push(picture(
            root,
            i as u8,
            ImageFormat::Png,
            json!([
                {"view":name,"rect_px":[0,0,60,40]}
            ]),
        )?);
        atlas_views.push(json!({"view":name,"rect_px":[(i%3)*20,(i/3)*20,20,20]}));
    }
    let separate = plan(root, json!(images))?;
    assert_eq!(separate["mode"], "reuse_complete");
    assert_eq!(separate["missing_views"], json!([]));
    let atlas = picture(root, 96, ImageFormat::Jpeg, json!(atlas_views))?;
    let path = root.join(atlas["path"].as_str().unwrap());
    let bytes = fs::read(&path)?;
    let complete = plan(root, json!([atlas]))?;
    assert_eq!(complete, plan(root, json!([atlas]))?);
    assert_eq!(complete["mode"], "reuse_complete");
    for (i, view) in complete["views"].as_array().unwrap().iter().enumerate() {
        assert_eq!(view["view"], VIEWS[i]);
        assert_eq!(view["status"], "supplied");
        assert_eq!(view["source"]["sha256"], atlas["sha256"]);
        assert_eq!(view["source"]["rect_px"], atlas_views[i]["rect_px"]);
    }
    assert_eq!(complete["source_images"][0]["bytes"], bytes.len());
    assert_eq!(fs::read(path)?, bytes);
    assert!(!root.join("jobs").exists());
    Ok(())
}

#[test]
fn invalid_managed_images_and_false_crop_coverage_fail_closed() -> Result<()> {
    let d = tempdir()?;
    let root = d.path();
    let original = picture(root, 4, ImageFormat::Png, json!([]))?;
    assert!(plan(root, json!([original])).is_ok());
    // Two valid 10x10 frames: gray first, red second. A first-frame
    // decode cannot establish the visible authority of the original APNG.
    let animation = hex::decode(concat!(
        "89504e470d0a1a0a0000000d494844520000000a0000000a0802000000025058ea00000008616354",
        "4c0000000200000000f38d93700000001a6663544c000000000000000a0000000a00000000000000",
        "000001000a00002e7c0d020000001449444154789c634c494961c00d98f0c88d60690076510140d0",
        "a690a70000001a6663544c000000010000000a0000000a00000000000000000001000a0000b50fe7",
        "d6000000166664415400000002789c63fccf800f30e1951db1d200412c01138089276d0000000049",
        "454e44ae426082",
    ))?;
    let digest = hex::encode(Sha256::digest(&animation));
    let path = format!("assets/sha256/{digest}");
    fs::write(root.join(&path), &animation)?;
    let animated = json!({"path":path,"sha256":digest,"locator":"Synthetic two-frame PNG",
                          "views":[{"view":"face_front","rect_px":[0,0,10,10]}]});
    let error = plan(root, json!([animated])).unwrap_err();
    assert!(format!("{error:#}").contains("not APNG"));
    let error = builder_host::sheet_chroma(&root.join(&path)).unwrap_err();
    assert!(format!("{error:#}").contains("not APNG"));
    assert_eq!(fs::read(root.join(&path))?, animation);
    let mut altered = original.clone();
    altered["views"] = json!([{"view":"body_back","rect_px":[0,0,60,40]},
                            {"view":"face_front","rect_px":[0,0,60,40]}]);
    assert!(plan(root, json!([altered])).is_err());
    altered["views"] = json!([{"view":"face_front","rect_px":[0,0,64,40]}]);
    assert!(plan(root, json!([altered])).is_err());
    altered["views"] = json!([{"view":"face_front","rect_px":[u32::MAX,0,8,1]}]);
    assert!(plan(root, json!([altered])).is_err());
    altered["views"] = json!([]);
    altered["path"] = json!("../original.png");
    assert!(plan(root, json!([altered])).is_err());
    assert!(plan(root, json!([original, original])).is_err());
    fs::write(
        root.join(original["path"].as_str().unwrap()),
        b"changed original",
    )?;
    assert!(plan(root, json!([original])).is_err());
    Ok(())
}

#[test]
fn supporting_reference_crops_cannot_satisfy_or_preempt_identity_views() -> Result<()> {
    let d = tempdir()?;
    let root = d.path();
    let atlas_views: Vec<_> = VIEWS
        .iter()
        .enumerate()
        .map(|(i, name)| json!({"view":name,"rect_px":[(i%3)*20,(i/3)*20,20,20]}))
        .collect();
    for role in ["costume", "pose", "location", "prop", "style"] {
        let mut support = picture(root, 17, ImageFormat::Png, json!(atlas_views))?;
        support["role"] = json!(role);
        let result = plan(root, json!([support]))?;
        assert_eq!(result["mode"], "complete_missing");
        assert_eq!(result["missing_views"], json!(VIEWS));
        assert_eq!(result["source_images"][0]["role"], role);
        assert_eq!(result["source_images"][0]["views"], json!(atlas_views));
        let identity = picture(root, 18, ImageFormat::Png, json!(atlas_views))?;
        let result = plan(root, json!([support, identity]))?;
        assert_eq!(result["mode"], "reuse_complete");
        for view in result["views"].as_array().unwrap() {
            assert_eq!(view["source"]["source_index"], 1);
            assert_eq!(view["source"]["role"], "identity");
        }
    }
    Ok(())
}
