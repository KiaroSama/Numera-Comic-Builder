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
    let names = [
        "face_front",
        "face_three_quarter",
        "face_profile",
        "body_front",
        "body_side",
        "body_back",
    ];
    let views:Vec<_>=names.iter().enumerate().map(|(i,v)|json!({"view":v,"path":"turnaround.png","sha256":hash,"rect":[(i%3) as f64/3.,(i/3) as f64/2.,1./3.,0.5]})).collect();
    Ok((
        json!({"project_id":"demo","cast_id":"traveller","revision":1,"artist_id":"test-artist","identity":"Adult traveller with a long nose.","views":views,"states":[{"state_id":"at-gate","costume":"Heavy cloak","lighting":"Light from left","continuity":"Hood down"}],"sources":[{"locator":"fixture://cast-design","sha256":hash,"rights_basis":"original_creation","rights":"Synthetic CI artwork.","path":"turnaround.png"}]}),
        hash,
    ))
}

fn decision(rev: &Value, reviewer: &str) -> Value {
    json!({"project_id":"demo","cast_id":"traveller","revision":rev["sheet"]["revision"],"sheet_sha256":rev["sheet_sha256"],"reviewer_id":reviewer,"decision":"accept","notes":"Verified all six distinct views and the cloak against the source."})
}

#[test]
fn complete_reviewed_turnaround_binds_each_visible_identity_and_stales_earlier_work() -> Result<()>
{
    let d = tempdir()?;
    let root = d.path();
    let (mut s, hash) = sheet(root)?;
    let mut req: Value = serde_json::from_str(include_str!(
        "../../../config/adapters/request.example.json"
    ))?;
    req["intent"] = json!("story_page");
    req["cast_ids"] = json!(["traveller"]);
    assert!(prepare(root, &put(root, "story.json", &req)?).is_err());
    let mut prep = req.clone();
    prep["intent"] = json!("character_sheet");
    prep["job_id"] = json!("turnaround-traveller");
    prepare(root, &put(root, "prep.json", &prep)?)?;
    let rev = cast_register(root, &put(root, "sheet.json", &s)?)?;
    assert_eq!(rev, cast_register(root, &put(root, "sheet.json", &s)?)?);
    req["references"] =
        json!([{"role":"cast_identity","sha256":hash,"path":format!("assets/cast/{hash}.png")}]);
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
    let job = prepare(root, &put(root, "story.json", &req)?)?;
    let payload = provider_request(root, "courtyard-001")?;
    assert!(
        payload["transport"]["arguments"]["prompt"]
            .as_str()
            .is_some_and(|p| p.contains("Heavy cloak") && p.contains("body_back"))
    );
    let returned = root.join("turnaround.png");
    let receipt = json!({"request_sha256":job["request_sha256"],"attempt":0,"provider_id":"host","route_model_id":"host-image-tool","evidence":"manual_import","original":true,"file_sha256":hash,"width":90,"height":60,"reference_sha256":[hash]});
    s["revision"] = json!(2);
    s["states"][0]["costume"] = json!("Raincoat");
    let next = cast_register(root, &put(root, "sheet2.json", &s)?)?;
    assert!(provider_request(root, "courtyard-001").is_ok());
    cast_review(
        root,
        &put(root, "review2.json", &decision(&next, "visual-reviewer"))?,
    )?;
    assert!(provider_request(root, "courtyard-001").is_err());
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
