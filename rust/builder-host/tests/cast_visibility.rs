#[path = "support/cast_fixture.rs"]
mod cast_fixture;
use anyhow::Result;
use builder_host::{accept, cast_list, cast_register, cast_review, prepare};
use cast_fixture::{decision, put, sheet};
use serde_json::{Value, json};
use sha2::{Digest, Sha256};
use std::fs;
use std::path::Path;
use tempfile::tempdir;

fn bind_source(root: &Path, request: &mut Value) -> Result<()> {
    let path = root.join("authored-test-source.txt");
    fs::write(&path, "A traveller visits the courtyard.")?;
    builder_io::import(&path, root, 1, None)?;
    request["source_sha256"] = json!(builder_io::inspect(root)?.source_digest);
    Ok(())
}

#[test]
fn sheet_chroma_contract() -> Result<()> {
    let d = tempdir()?;
    let root = d.path();
    let png = root.join("test.png");
    let mut bytes = image::RgbaImage::from_pixel(2, 2, image::Rgba([50, 50, 50, 255]));
    bytes.put_pixel(0, 0, image::Rgba([10, 20, 30, 0]));
    bytes.save(&png)?;
    assert_eq!(
        builder_host::sheet_chroma(&png)?["monochrome_authority_allowed"],
        true
    );
    bytes.put_pixel(1, 0, image::Rgba([50, 51, 50, 1]));
    bytes.save(&png)?;
    let report = builder_host::sheet_chroma(&png)?;
    assert_eq!(report["first_unequal_visible_rgb_pixel"], json!([1, 0]));
    assert_eq!(report["bit_depth"], 8);
    assert_eq!(report["unequal_visible_rgb_pixels"], 1);
    let mut wide = image::ImageBuffer::<image::Rgba<u16>, Vec<u16>>::from_pixel(
        2,
        2,
        image::Rgba([1000, 1000, 1000, 65535]),
    );
    wide.put_pixel(0, 1, image::Rgba([1000, 1001, 1000, 65535]));
    wide.save(&png)?;
    let report = builder_host::sheet_chroma(&png)?;
    assert_eq!(report["first_unequal_visible_rgb_pixel"], json!([0, 1]));
    assert_eq!(report["bit_depth"], 16);
    assert_eq!(report["unequal_visible_rgb_pixels"], 1);
    // Preserve native alpha precision: alpha == 1 in a single pixel is
    // visible even when an eight-bit conversion would round it to zero.
    for alpha in [0u16, 1, u16::MAX] {
        let a8 = if alpha == u16::MAX {
            u8::MAX
        } else {
            alpha as u8
        };
        for image in [
            image::DynamicImage::ImageLumaA8(image::ImageBuffer::from_fn(3, 2, |x, y| {
                image::LumaA([90u8, if (x, y) == (1, 1) { a8 } else { 0 }])
            })),
            image::DynamicImage::ImageLumaA16(image::ImageBuffer::from_fn(3, 2, |x, y| {
                image::LumaA([9000u16, if (x, y) == (1, 1) { alpha } else { 0 }])
            })),
            image::DynamicImage::ImageRgba8(image::RgbaImage::from_fn(3, 2, |x, y| {
                image::Rgba([90, 100, 110, if (x, y) == (1, 1) { a8 } else { 0 }])
            })),
            image::DynamicImage::ImageRgba16(image::ImageBuffer::from_fn(3, 2, |x, y| {
                image::Rgba([9000, 10000, 11000, if (x, y) == (1, 1) { alpha } else { 0 }])
            })),
        ] {
            image.save(&png)?;
            let original = fs::read(&png)?;
            if alpha == 0 {
                let error = builder_host::sheet_chroma(&png).unwrap_err();
                assert!(error.to_string().contains("no visible pixels"));
            } else {
                let report = builder_host::sheet_chroma(&png)?;
                assert_eq!(report["width"], 3);
                assert_eq!(report["height"], 2);
            }
            assert_eq!(fs::read(&png)?, original);
        }
    }
    image::GrayImage::from_pixel(3, 2, image::Luma([0])).save(&png)?;
    assert!(builder_host::sheet_chroma(&png).is_ok());
    image::RgbImage::from_pixel(3, 2, image::Rgb([0, 0, 0])).save(&png)?;
    assert!(builder_host::sheet_chroma(&png).is_ok());
    assert!(!root.join("jobs").exists());
    assert!(!root.join("assets").exists());

    // An invisible sketch with valid source provenance and a different digest
    // must not qualify as a distinct drawn companion to the six-view sheet.
    let (mut candidate, _) = sheet(root)?;
    let sketch = root.join("sketch.png");
    image::RgbaImage::from_pixel(90, 60, image::Rgba([255, 255, 255, 0])).save(&sketch)?;
    let blank = fs::read(&sketch)?;
    let hash = hex::encode(Sha256::digest(&blank));
    candidate["sources"][1]["sha256"] = json!(hash);
    for view in candidate["views"].as_array_mut().unwrap() {
        view["sketch"]["sha256"] = json!(hash);
    }
    let error = cast_register(root, &put(root, "blank-sketch.json", &candidate)?).unwrap_err();
    assert!(error.to_string().contains("no visible pixels"));
    assert_eq!(fs::read(&sketch)?, blank);
    assert!(cast_list(root)?["cast"].as_object().unwrap().is_empty());
    Ok(())
}

#[test]
fn cast_review_gallery_contract() -> Result<()> {
    let temp = tempdir()?;
    let root = temp.path();
    let (mut model, _) = sheet(root)?;
    model["identity"] = json!("Traveller <rain> & coat");
    let revision = cast_register(root, &put(root, "sheet.json", &model)?)?;
    cast_review(
        root,
        &put(root, "review.json", &decision(&revision, "art-reviewer"))?,
    )?;
    let mut request = json!({"project_id":"demo","cast_ids":["traveller"]});
    bind_source(root, &mut request)?;
    let scope = put(root, "scope.json", &request)?;
    let packet = builder_host::approval_packet(root, &scope)?;
    let exact = put(root, "packet.json", &packet)?;
    let ledger = root.join("jobs/host/ledger.json");
    let before = fs::read(&ledger)?;
    let result = builder_host::cast_review_gallery(root, &exact, Path::new("gallery.html"))?;
    assert_eq!(result["packet_sha256"], packet["packet_sha256"]);
    let html = fs::read_to_string(root.join("gallery.html"))?;
    assert!(html.contains(" — Traveller") && html.contains(" · Sheet <code>"));
    assert_eq!(html.matches("class=\"view-crop sheet-").count(), 18);
    assert_eq!(html.matches("class=\"full-sheet sheet-").count(), 3);
    assert!(html.contains("Traveller &lt;rain&gt; &amp; coat"));
    assert!(html.contains("default-src 'none'; img-src data:"));
    assert!(!html.contains("<script") && !html.contains("<form"));
    let mut changed = packet.clone();
    changed["cast"][0]["identity"] = json!("Edited description");
    assert!(
        builder_host::cast_review_gallery(
            root,
            &put(root, "changed.json", &changed)?,
            Path::new("changed.html")
        )
        .is_err()
    );
    assert!(!root.join("changed.html").exists());
    assert_eq!(
        builder_host::cast_review_gallery(root, &exact, Path::new("gallery.html"))?,
        result
    );
    let image = root.join(
        packet["cast"][0]["views"][0]["variants"]["color"]["path"]
            .as_str()
            .ok_or_else(|| anyhow::anyhow!("Missing color path"))?,
    );
    fs::remove_file(image)?;
    assert!(builder_host::cast_review_gallery(root, &exact, Path::new("missing.html")).is_err());
    assert!(!root.join("missing.html").exists());
    assert_eq!(fs::read(ledger)?, before);
    Ok(())
}

#[test]
fn cast_registration_checks_each_authority_and_sketch_crop_at_native_alpha_precision() -> Result<()>
{
    // Each sheet has six distinct 30x30 view rectangles. The last has
    // no visible sample or exactly one native alpha=1 sample.
    for depth in [8, 16] {
        for role in ["authority", "sketch"] {
            for last_alpha in [0, 1] {
                let d = tempdir()?;
                let root = d.path();
                let (mut candidate, _) = sheet(root)?;
                let name = if role == "authority" {
                    "turnaround.png"
                } else {
                    "sketch.png"
                };
                let inside = |x, y| x >= 60 && y >= 30;
                let a8 = |x, y| {
                    if !inside(x, y) {
                        u8::MAX
                    } else if (x, y) == (89, 59) {
                        last_alpha as u8
                    } else {
                        0
                    }
                };
                let a16 = |x, y| {
                    if !inside(x, y) {
                        u16::MAX
                    } else if (x, y) == (89, 59) {
                        last_alpha as u16
                    } else {
                        0
                    }
                };
                match (depth, role) {
                    (8, "authority") => image::RgbaImage::from_fn(90, 60, |x, y| {
                        image::Rgba([x as u8 + 1, y as u8 + 2, 3, a8(x, y)])
                    })
                    .save(root.join(name))?,
                    (16, "authority") => {
                        image::ImageBuffer::<image::Rgba<u16>, Vec<u16>>::from_fn(
                            90,
                            60,
                            |x, y| image::Rgba([x as u16 * 257 + 1, y as u16 * 257, 3, a16(x, y)]),
                        )
                        .save(root.join(name))?;
                    }
                    (8, _) => {
                        image::ImageBuffer::<image::LumaA<u8>, Vec<u8>>::from_fn(90, 60, |x, y| {
                            image::LumaA([if x == y { 0 } else { 255 }, a8(x, y)])
                        })
                        .save(root.join(name))?
                    }
                    _ => image::ImageBuffer::<image::LumaA<u16>, Vec<u16>>::from_fn(
                        90,
                        60,
                        |x, y| image::LumaA([if x == y { 0 } else { 65535 }, a16(x, y)]),
                    )
                    .save(root.join(name))?,
                }
                let original = fs::read(root.join(name))?;
                let hash = hex::encode(Sha256::digest(&original));
                let source_index = if role == "authority" { 0 } else { 1 };
                candidate["sources"][source_index]["sha256"] = json!(hash);
                for view in candidate["views"].as_array_mut().unwrap() {
                    if role == "authority" {
                        view["sha256"] = json!(hash);
                        view["sketch"]["source_sha256"] = json!(hash);
                    } else {
                        view["sketch"]["sha256"] = json!(hash);
                    }
                }
                let request = put(root, "crop-alpha.json", &candidate)?;
                if last_alpha == 0 {
                    let err = cast_register(root, &request).unwrap_err();
                    assert!(
                        err.to_string()
                            .contains(&format!("Cast {role} view contains no visible pixels")),
                        "{depth}-bit {role}: {err:#}"
                    );
                    assert!(cast_list(root)?["cast"].as_object().unwrap().is_empty());
                } else {
                    let revision = cast_register(root, &request)?;
                    let view = &revision["sheet"]["views"][5]["variants"];
                    let rendition = if role == "authority" {
                        "color"
                    } else {
                        "sketch"
                    };
                    assert_eq!(
                        fs::read(root.join(view[rendition]["path"].as_str().unwrap()))?,
                        original
                    );
                }
                assert_eq!(fs::read(root.join(name))?, original);
            }
        }
    }
    Ok(())
}

#[test]
fn cast_registration_checks_host_color_companion_crop() -> Result<()> {
    for last_alpha in [0, 1] {
        let d = tempdir()?;
        let root = d.path();
        let (mut s, _) = sheet(root)?;
        let bw_path = root.join("authoritative-bw.png");
        image::GrayImage::from_fn(90, 60, |x, y| image::Luma([((x + y) % 250) as u8]))
            .save(&bw_path)?;
        let bw = hex::encode(Sha256::digest(fs::read(&bw_path)?));
        let color_path = root.join("turnaround.png");
        image::RgbaImage::from_fn(90, 60, |x, y| {
            let alpha = if x < 60 || y < 30 {
                u8::MAX
            } else if (x, y) == (89, 59) {
                last_alpha
            } else {
                0
            };
            image::Rgba([x as u8 + 1, y as u8 + 2, 3, alpha])
        })
        .save(&color_path)?;
        let original = fs::read(&color_path)?;
        let colorhash = hex::encode(Sha256::digest(&original));
        s["source_selection"] = json!({"authority":"monochrome","era":"Fixture act II","evidence":"Only the licensed black-and-white source sheet is available in this era."});
        s["sources"][0]["sha256"] = json!(bw);
        s["sources"][0]["path"] = json!("authoritative-bw.png");
        for v in s["views"].as_array_mut().unwrap() {
            v["path"] = json!("authoritative-bw.png");
            v["sha256"] = json!(bw);
            v["color"] = json!({"path":"turnaround.png","sha256":colorhash,"origin":"host_colorized","source_sha256":bw,"job_id":"color-job"});
            v["sketch"]["source_sha256"] = json!(bw);
        }
        let mut req: Value = serde_json::from_str(include_str!(
            "../../../config/adapters/request.example.json"
        ))?;
        req["intent"] = json!("character_sheet");
        req["cast_ids"] = json!(["traveller"]);
        req["job_id"] = json!("color-job");
        req["capabilities"] = json!({"evidence":"Synthetic fixture route","reference_inputs":"supported","max_references":1});
        req["references"] = json!([{"path":"authoritative-bw.png","role":"source","sha256":bw}]);
        let job = prepare(root, &put(root, "input.json", &req)?)?;
        let intent = json!({"state":"submission_intent","request_sha256":job["request_sha256"]});
        builder_host::reconcile(root, "color-job", &put(root, "intent.json", &intent)?)?;
        let receipt = json!({"request_sha256":job["request_sha256"],"attempt":1,"provider_id":"host","route_model_id":"host-image-tool","evidence":"host_reported","original":true,"file_sha256":colorhash,"width":90,"height":60,"reference_sha256":[bw]});
        accept(
            root,
            "color-job",
            &put(root, "returned.json", &receipt)?,
            &color_path,
        )?;
        let request = put(root, "sheet.json", &s)?;
        if last_alpha == 0 {
            let err = cast_register(root, &request).unwrap_err();
            assert!(
                err.to_string()
                    .contains("Cast color view contains no visible pixels"),
                "{err:#}"
            );
            assert!(cast_list(root)?["cast"].as_object().unwrap().is_empty());
        } else {
            let rev = cast_register(root, &request)?;
            let color = &rev["sheet"]["views"][5]["variants"]["color"];
            assert_eq!(
                fs::read(root.join(color["path"].as_str().unwrap()))?,
                original
            );
        }
        assert_eq!(fs::read(&color_path)?, original);
    }
    Ok(())
}
