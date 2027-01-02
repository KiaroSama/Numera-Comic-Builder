#[path = "support/human.rs"]
mod human;
use anyhow::Result;
use builder_host::{accept, cast_list, cast_register, cast_review, prepare, provider_request};
use serde_json::{Value, json};
use sha2::{Digest, Sha256};
use std::fs;
use std::path::{Path, PathBuf};
use tempfile::tempdir;

fn put(root: &Path, name: &str, doc: &Value) -> Result<PathBuf> {
    let path = root.join(name);
    fs::write(&path, serde_json::to_vec(doc)?)?;
    Ok(path)
}

fn sheet(root: &Path) -> Result<(Value, String)> {
    let path = root.join("turnaround.png");
    image::RgbImage::from_fn(90, 60, |x, y| image::Rgb([x as u8, y as u8, 0])).save(&path)?;
    let hash = hex::encode(Sha256::digest(fs::read(path)?));
    let sketch_path = root.join("sketch.png");
    image::GrayImage::from_fn(90, 60, |x, y| image::Luma([if x == y { 0 } else { 255 }]))
        .save(&sketch_path)?;
    let sketch_hash = hex::encode(Sha256::digest(fs::read(sketch_path)?));
    let names = [
        "face_front",
        "face_three_quarter",
        "face_profile",
        "body_front",
        "body_side",
        "body_back",
    ];
    let views:Vec<_>=names.iter().enumerate().map(|(i,v)|json!({"view":v,"path":"turnaround.png","sha256":hash,"sketch":{"path":"sketch.png","sha256":sketch_hash,"source_sha256":hash,"origin":"supplied_sketch"},"rect":[(i%3) as f64/3.,(i/3) as f64/2.,1./3.,0.5]})).collect();
    Ok((
        json!({"source_selection":{"authority":"color","era":"Fixture act I","evidence":"Author-supplied color model sheet"},"project_id":"demo","cast_id":"traveller","revision":1,"artist_id":"test-artist","identity":"Adult traveller with a long nose.","views":views,"states":[{"state_id":"at-gate","costume":"Heavy cloak","lighting":"Light from left","continuity":"Hood down"}],"sources":[{"locator":"fixture://cast-design","sha256":hash,"rights_basis":"original_creation","rights":"Synthetic CI artwork.","path":"turnaround.png"},{"locator":"fixture://sketch","sha256":sketch_hash,"rights_basis":"original_creation","rights":"Synthetic test sketch."}]}),
        hash,
    ))
}

fn decision(rev: &Value, reviewer: &str) -> Value {
    json!({"project_id":"demo","cast_id":"traveller","revision":rev["sheet"]["revision"],"sheet_sha256":rev["sheet_sha256"],"reviewer_id":reviewer,"decision":"accept","reviewed_renditions":["color","monochrome","sketch"],"notes":"Verified all six distinct views and the cloak against the source."})
}

#[test]
fn complete_reviewed_turnaround_binds_each_visible_identity_and_stales_earlier_work() -> Result<()>
{
    let d = tempdir()?;
    let root = d.path();
    let (mut s, hash) = sheet(root)?;
    s["identity"] = json!("旅人");
    let mut req: Value = serde_json::from_str(include_str!(
        "../../../config/adapters/request.example.json"
    ))?;
    req["intent"] = json!("story_page");
    human::bind_source(root, &mut req)?;
    req["cast_ids"] = json!(["traveller"]);
    assert!(prepare(root, &put(root, "story.json", &req)?).is_err());
    let mut prep = req.clone();
    prep["intent"] = json!("character_sheet");
    prep["job_id"] = json!("turnaround-traveller");
    prepare(root, &put(root, "prep.json", &prep)?)?;
    let rev = cast_register(root, &put(root, "sheet.json", &s)?)?;
    assert_eq!(rev["sheet"]["cast_id"], "traveller");
    assert_eq!(rev["sheet"]["identity"], "旅人");
    assert_eq!(rev, cast_register(root, &put(root, "sheet.json", &s)?)?);
    let mono = &rev["sheet"]["views"][0]["variants"]["monochrome"];
    assert_eq!(
        rev["sheet"]["views"][0]["variants"]["color"]["sha256"],
        hash
    );
    req["references"] =
        json!([{"role":"cast_identity","sha256":mono["sha256"],"path":mono["path"]}]);
    req["capabilities"] = json!({"evidence":"Fixture accepts verified references","reference_inputs":"supported","max_references":1});
    req["cast_bindings"] = json!([{"cast_id":"traveller","state_id":"at-gate","revision":1,"sheet_sha256":rev["sheet_sha256"]}]);
    assert!(prepare(root, &put(root, "story.json", &req)?).is_err());
    assert!(
        cast_review(
            root,
            &put(root, "self.json", &decision(&rev, "TEST-ARTIST"))?
        )
        .is_err()
    );
    cast_review(
        root,
        &put(root, "review.json", &decision(&rev, "visual-reviewer"))?,
    )?;
    let mut wrong = req.clone();
    wrong["cast_bindings"][0]["state_id"] = json!("later");
    assert!(prepare(root, &put(root, "wrong.json", &wrong)?).is_err());
    let mut wrong_ref = req.clone();
    wrong_ref["references"] = json!([]);
    assert!(prepare(root, &put(root, "wrong.json", &wrong_ref)?).is_err());
    let blocked = prepare(root, &put(root, "story.json", &req)?).unwrap_err();
    assert!(
        blocked
            .to_string()
            .contains("Human cast approval is pending")
    );
    let packet = human::confirm(root, &req)?;
    assert_eq!(packet["cast"][0]["sheet_sha256"], rev["sheet_sha256"]);
    for channel in ["color", "monochrome", "sketch"] {
        assert!(
            packet["cast"][0]["views"][0]["variants"][channel]["path"]
                .as_str()
                .is_some_and(|p| root.join(p).is_file())
        );
    }
    let job = prepare(root, &put(root, "story.json", &req)?)?;
    let payload = provider_request(root, "courtyard-001")?;
    assert!(
        payload["transport"]["arguments"]["prompt"]
            .as_str()
            .is_some_and(|p| p.contains("旅人")
                && p.contains("Heavy cloak")
                && p.contains("body_back"))
    );
    let returned = root.join("turnaround.png");
    let receipt = json!({"request_sha256":job["request_sha256"],"attempt":0,"provider_id":"host","route_model_id":"host-image-tool","evidence":"manual_import","original":true,"file_sha256":hash,"width":90,"height":60,"reference_sha256":[mono["sha256"]]});
    s["revision"] = json!(2);
    s["states"][0]["costume"] = json!("Raincoat");
    let next = cast_register(root, &put(root, "sheet2.json", &s)?)?;
    let superseded = provider_request(root, "courtyard-001").unwrap_err();
    assert!(
        superseded
            .to_string()
            .contains("Human cast approval is pending")
    );
    cast_review(
        root,
        &put(root, "review2.json", &decision(&next, "visual-reviewer"))?,
    )?;
    assert!(provider_request(root, "courtyard-001").is_err());
    let mut current_request = req.clone();
    current_request["job_id"] = json!("courtyard-r2");
    current_request["revision"] = json!(2);
    current_request["cast_bindings"][0]["revision"] = json!(2);
    current_request["cast_bindings"][0]["sheet_sha256"] = next["sheet_sha256"].clone();
    let pending = prepare(
        root,
        &put(root, "new-sheet-request.json", &current_request)?,
    )
    .unwrap_err();
    assert!(
        pending
            .to_string()
            .contains("Human cast approval is pending")
    );
    assert!(
        accept(
            root,
            "courtyard-001",
            &put(root, "result.json", &receipt)?,
            &returned
        )
        .is_err()
    );
    assert_eq!(
        cast_list(root)?["cast"]["demo"]["traveller"]
            .as_array()
            .unwrap()
            .len(),
        2
    );
    Ok(())
}

#[test]
fn rejects_missing_crops_reused_pixels_tampered_assets_and_undeclared_jobs() -> Result<()> {
    let d = tempdir()?;
    let root = d.path();
    let (s, hash) = sheet(root)?;
    let mut bad = s.clone();
    bad["views"].as_array_mut().unwrap().pop();
    assert!(cast_register(root, &put(root, "bad.json", &bad)?).is_err());
    let mut bad = s.clone();
    bad["views"][1]["rect"] = bad["views"][0]["rect"].clone();
    assert!(cast_register(root, &put(root, "bad.json", &bad)?).is_err());
    let mut bad = s.clone();
    // The old exact-coordinate check accepted a nearly identical face crop.
    bad["views"][1]["rect"] = json!([1.0 / 90.0, 0., 1. / 3., 0.5]);
    let err = cast_register(root, &put(root, "overlap.json", &bad)?).unwrap_err();
    assert!(err.to_string().contains("reuse at least 90%"));
    let mut bad = s.clone();
    bad["sources"][0]["rights_basis"] = json!("unknown");
    assert!(cast_register(root, &put(root, "bad.json", &bad)?).is_err());
    let mut req: Value = serde_json::from_str(include_str!(
        "../../../config/adapters/request.example.json"
    ))?;
    req.as_object_mut().unwrap().remove("cast_ids");
    req.as_object_mut().unwrap().remove("intent");
    assert!(prepare(root, &put(root, "new.json", &req)?).is_err());
    let rev = cast_register(root, &put(root, "sheet.json", &s)?)?;
    fs::write(root.join(format!("assets/cast/{hash}.png")), b"damaged")?;
    assert!(
        cast_review(
            root,
            &put(root, "review.json", &decision(&rev, "reviewer"))?
        )
        .is_err()
    );
    Ok(())
}

#[test]
fn monochrome_authority_requires_real_colorization_evidence_and_retains_all_three_originals()
-> Result<()> {
    let tmp = tempdir()?;
    let root = tmp.path();
    let (mut s, colorhash) = sheet(root)?;
    let bw_path = root.join("authoritative-bw.png");
    // Some published B&W sheets have identical samples inside an RGB container.
    image::RgbImage::from_fn(90, 60, |x, y| image::Rgb([((x + y) % 250) as u8; 3]))
        .save(&bw_path)?;
    let bw = hex::encode(Sha256::digest(fs::read(&bw_path)?));
    s["source_selection"] = json!({"authority":"monochrome","era":"Fixture act II","evidence":"Only the licensed black-and-white source sheet is available in this era."});
    s["sources"][0]["sha256"] = json!(bw);
    s["sources"][0]["path"] = json!("authoritative-bw.png");
    for v in s["views"].as_array_mut().unwrap() {
        v["path"] = json!("authoritative-bw.png");
        v["sha256"] = json!(bw);
        v["color"] = json!({"path":"turnaround.png","sha256":colorhash,"origin":"host_colorized","source_sha256":bw,"job_id":"color-job"});
        v["sketch"]["source_sha256"] = json!(bw);
    }
    assert!(cast_register(root, &put(root, "sheet.json", &s)?).is_err());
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
        &root.join("turnaround.png"),
    )?;
    let version = cast_register(root, &put(root, "sheet.json", &s)?)?;
    let variants = &version["sheet"]["views"][0]["variants"];
    assert_eq!(variants["monochrome"]["origin"], "authoritative_input");
    assert_eq!(variants["color"]["origin"], "host_colorized");
    assert_eq!(
        variants["color"]["job_request_sha256"],
        job["request_sha256"]
    );
    assert_eq!(variants["sketch"]["origin"], "supplied_sketch");
    for (kind, file) in [
        ("monochrome", "authoritative-bw.png"),
        ("color", "turnaround.png"),
        ("sketch", "sketch.png"),
    ] {
        assert_eq!(
            fs::read(root.join(variants[kind]["path"].as_str().unwrap()))?,
            fs::read(root.join(file))?
        );
    }
    let mut incomplete = decision(&version, "reviewer");
    incomplete["reviewed_renditions"] = json!(["color", "monochrome"]);
    assert!(cast_review(root, &put(root, "review.json", &incomplete)?).is_err());
    cast_review(
        root,
        &put(root, "review.json", &decision(&version, "reviewer"))?,
    )?;
    Ok(())
}

#[test]
fn missing_or_duplicated_sketch_and_unexplained_neutral_authority_are_rejected() -> Result<()> {
    let tmp = tempdir()?;
    let root = tmp.path();
    let (s, _) = sheet(root)?;
    let mut bad = s.clone();
    bad["views"][0].as_object_mut().unwrap().remove("sketch");
    assert!(cast_register(root, &put(root, "sheet.json", &bad)?).is_err());
    let mut bad = s.clone();
    bad["views"][0]["sketch"]["path"] = bad["views"][0]["path"].clone();
    bad["views"][0]["sketch"]["sha256"] = bad["views"][0]["sha256"].clone();
    assert!(cast_register(root, &put(root, "sheet.json", &bad)?).is_err());
    let path = root.join("neutral.png");
    image::RgbImage::from_pixel(90, 60, image::Rgb([120; 3])).save(&path)?;
    let h = hex::encode(Sha256::digest(fs::read(path)?));
    let mut neutral = s;
    for v in neutral["views"].as_array_mut().unwrap() {
        v["path"] = json!("neutral.png");
        v["sha256"] = json!(h);
        v["sketch"]["source_sha256"] = json!(h);
    }
    assert!(cast_register(root, &put(root, "neutral.json", &neutral)?).is_err());
    neutral["source_selection"]["achromatic_reason"] =
        json!("The approved modern color design specifies entirely neutral tones.");
    cast_register(root, &put(root, "neutral.json", &neutral)?)?;

    // A changed PNG digest is not a real sketch if every change is under
    // zero alpha. Test both native PNG sample depths and a visible control.
    for depth in [8, 16] {
        let d = tempdir()?;
        let root = d.path();
        let (mut candidate, _) = sheet(root)?;
        candidate["source_selection"]["achromatic_reason"] =
            json!("The source has a documented neutral palette.");
        for (name, hidden, stroke) in [
            ("alpha-authority.png", false, 0),
            ("alpha-hidden.png", true, 0),
            ("alpha-visible.png", true, 1),
            ("alpha-partial.png", true, 2),
        ] {
            if depth == 8 {
                image::RgbaImage::from_fn(90, 60, |x, y| {
                    let alpha = if x < 9 { 0 } else if x < 18 { 1 } else { 255 };
                    let value = if x < 9 {
                        if hidden { 255 } else { 0 }
                    } else if (stroke == 1 && x == 30 || stroke == 2 && x == 12) && y < 30 {
                        0
                    } else {
                        120
                    };
                    image::Rgba([value, value, value, alpha])
                })
                .save(root.join(name))?;
            } else {
                image::ImageBuffer::<image::Rgba<u16>, Vec<u16>>::from_fn(90, 60, |x, y| {
                    let alpha = if x < 9 { 0 } else if x < 18 { 1 } else { u16::MAX };
                    let value = if x < 9 {
                        if hidden { u16::MAX } else { 0 }
                    } else if (stroke == 1 && x == 30 || stroke == 2 && x == 12) && y < 30 {
                        0
                    } else {
                        30_840
                    };
                    image::Rgba([value, value, value, alpha])
                })
                .save(root.join(name))?;
            }
        }
        let source = hex::encode(Sha256::digest(fs::read(root.join("alpha-authority.png"))?));
        candidate["sources"][0]["sha256"] = json!(source);
        candidate["sources"][0]["path"] = json!("alpha-authority.png");
        for (revision, sketch_path) in [
            (1, "alpha-hidden.png"),
            (1, "alpha-visible.png"),
            (2, "alpha-partial.png"),
        ] {
            let sketch = hex::encode(Sha256::digest(fs::read(root.join(sketch_path))?));
            assert_ne!(source, sketch);
            candidate["revision"] = json!(revision);
            candidate["sources"][1]["sha256"] = json!(sketch);
            for view in candidate["views"].as_array_mut().unwrap() {
                view["path"] = json!("alpha-authority.png");
                view["sha256"] = json!(source);
                view["sketch"]["path"] = json!(sketch_path);
                view["sketch"]["sha256"] = json!(sketch);
                view["sketch"]["source_sha256"] = json!(source);
            }
            let request = put(root, "alpha.json", &candidate)?;
            if sketch_path == "alpha-hidden.png" {
                let error = cast_register(root, &request).unwrap_err();
                assert!(error.to_string().contains("Sketch needs distinct drawn artwork"));
            } else {
                let accepted = cast_register(root, &request)?;
                let renditions = &accepted["sheet"]["views"][0]["variants"];
                assert_eq!(
                    fs::read(root.join(renditions["color"]["path"].as_str().unwrap()))?,
                    fs::read(root.join("alpha-authority.png"))?
                );
                assert_eq!(
                    fs::read(root.join(renditions["sketch"]["path"].as_str().unwrap()))?,
                    fs::read(root.join(sketch_path))?
                );
            }
        }
    }
    Ok(())
}

#[test]
fn human_approval_binds_source_real_views_and_selected_states_and_can_be_revoked_decision_replay_contract()
-> Result<()> {
    use builder_host::{approval_packet, human_approve, reconcile};
    let d = tempdir()?;
    let root = d.path();
    let mut req: Value = serde_json::from_str(include_str!(
        "../../../config/adapters/request.example.json"
    ))?;
    human::bind_source(root, &mut req)?;
    req["intent"] = json!("story_page");
    let empty = json!({"project_id":"demo","source_sha256":req["source_sha256"],"cast_ids":[]});
    let empty_path = put(root, "empty.json", &empty)?;
    let empty_packet = approval_packet(root, &empty_path)?;
    assert_eq!(empty_packet["cast"], json!([]));
    assert!(!root.join("jobs").exists());
    assert!(prepare(root, &put(root, "request.json", &req)?).is_err());
    let (mut model, _) = sheet(root)?;
    model["states"].as_array_mut().unwrap().push(json!({"state_id":"night","costume":"Rain coat","lighting":"Lantern","continuity":"Hood up"}));
    let version = cast_register(root, &put(root, "sheet.json", &model)?)?;
    cast_review(
        root,
        &put(root, "review.json", &decision(&version, "art-reviewer"))?,
    )?;
    let mut scope = empty.clone();
    scope["cast_ids"] = json!(["traveller"]);
    assert!(approval_packet(root, &put(root, "scope.json", &scope)?).is_err());
    scope["state_ids"] = json!({"traveller":["at-gate"]});
    let packet = approval_packet(root, &put(root, "scope.json", &scope)?)?;
    assert_eq!(packet["state_ids"], scope["state_ids"]);
    let mut response = scope.clone();
    response["packet_sha256"] = empty_packet["packet_sha256"].clone();
    response["human_id"] = json!("fixture-reader");
    response["evidence"] = json!("Test reader accepted the daytime six views.");
    response["decision"] = json!("approve");
    assert!(human_approve(root, &put(root, "answer.json", &response)?).is_err());
    response["packet_sha256"] = packet["packet_sha256"].clone();
    human_approve(root, &put(root, "answer.json", &response)?)?;

    let same_decision = human_approve(root, &put(root, "answer.json", &response)?)?;
    assert_eq!(same_decision["replayed"], true);
    assert_eq!(same_decision["active"], true);
    assert_eq!(same_decision["effective_decision"], "approve");

    // A book whose cast has been approved can include an establishing shot.
    req["job_id"] = json!("empty-courtyard");
    prepare(root, &put(root, "request.json", &req)?)?;
    let mono = &version["sheet"]["views"][0]["variants"]["monochrome"];
    req["job_id"] = json!("traveller-arrives");
    req["references"] =
        json!([{"role":"cast_identity","path":mono["path"],"sha256":mono["sha256"]}]);
    req["capabilities"] = json!({"evidence":"Fixture route handles references","reference_inputs":"supported","max_references":1});
    req["cast_ids"] = scope["cast_ids"].clone();
    req["cast_bindings"] = json!([{"cast_id":"traveller","state_id":"night","revision":1,"sheet_sha256":version["sheet_sha256"]}]);
    assert!(prepare(root, &put(root, "request.json", &req)?).is_err());
    req["cast_bindings"][0]["state_id"] = json!("at-gate");
    let job = prepare(root, &put(root, "request.json", &req)?)?;
    assert!(provider_request(root, "traveller-arrives").is_ok());
    let mut reject = response.clone();
    reject["decision"] = json!("reject");
    reject["evidence"] = json!("Test reader withdrew approval for this coat.");
    human_approve(root, &put(root, "answer.json", &reject)?)?;
    let ledger = root.join("jobs/host/ledger.json");
    let before = fs::read(&ledger)?;
    let replay = human_approve(root, &put(root, "replay.json", &response)?)?;
    assert_eq!(replay["replayed"], true);
    assert_eq!(replay["active"], false);
    assert_eq!(replay["effective_decision"], "reject");
    assert_eq!(fs::read(ledger)?, before);
    assert!(provider_request(root, "traveller-arrives").is_err());
    let observation = json!({"state":"submission_intent","request_sha256":job["request_sha256"]});
    assert!(
        reconcile(
            root,
            "traveller-arrives",
            &put(root, "intent.json", &observation)?
        )
        .is_err()
    );
    scope["state_ids"] = json!({"traveller":["night","at-gate"]});
    let both = approval_packet(root, &put(root, "scope.json", &scope)?)?;
    assert_ne!(both["packet_sha256"], packet["packet_sha256"]);
    response["state_ids"] = scope["state_ids"].clone();
    response["packet_sha256"] = both["packet_sha256"].clone();
    response["evidence"] = json!("Test reader accepted both named clothing states.");
    human_approve(root, &put(root, "both.json", &response)?)?;
    assert!(provider_request(root, "traveller-arrives").is_ok());
    let new = root.join("changed.txt");
    fs::write(&new, "The traveller leaves.")?;
    builder_io::import(&new, root, 1, None)?;
    assert!(provider_request(root, "traveller-arrives").is_err());
    assert!(human_approve(root, &put(root, "stale.json", &response)?).is_err());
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
    human::bind_source(root, &mut request)?;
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
                            |x, y| {
                                image::Rgba([x as u16 * 257 + 1, y as u16 * 257, 3, a16(x, y)])
                            },
                        )
                        .save(root.join(name))?;
                    }
                    (8, _) => image::ImageBuffer::<image::LumaA<u8>, Vec<u8>>::from_fn(
                        90,
                        60,
                        |x, y| image::LumaA([if x == y { 0 } else { 255 }, a8(x, y)]),
                    )
                    .save(root.join(name))?,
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
