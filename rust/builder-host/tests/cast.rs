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
    Ok(())
}

#[test]
fn human_approval_binds_source_real_views_and_selected_states_and_can_be_revoked() -> Result<()> {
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
    human_approve(root, &put(root, "replay.json", &response)?)?;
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
