#[path = "support/human.rs"]
mod human;
use anyhow::Result;
use builder_host::{accept, list, page_assets, page_preflight, page_prepare};
use serde_json::{Value, json};
use sha2::{Digest, Sha256};
use std::fs;
use std::path::{Path, PathBuf};
use tempfile::tempdir;

fn write(root: &Path, name: &str, doc: &Value) -> Result<PathBuf> {
    let path = root.join(name);
    fs::write(&path, serde_json::to_vec(doc)?)?;
    Ok(path)
}

fn plan(root: &Path) -> Result<Value> {
    let mut base: Value = serde_json::from_str(include_str!(
        "../../../config/adapters/request.example.json"
    ))?;
    base["intent"] = json!("story_page");
    human::bind_source(root, &mut base)?;
    human::confirm(root, &base)?;
    base["canvas"] = json!({"width":8,"height":4});
    base["capabilities"] = json!({"reference_inputs":"supported","max_references":24,"evidence":"Test host accepts up to five PNG paths"});
    let mut refs = Vec::new();
    for i in 0..6u8 {
        let name = format!("view-{i}.png");
        image::RgbImage::from_pixel(4, 4, image::Rgb([i, 0, 0])).save(root.join(&name))?;
        let hash = hex::encode(Sha256::digest(fs::read(root.join(&name))?));
        refs.push(json!({"role":"environment","path":name,"sha256":hash}));
    }
    Ok(
        json!({"base":base,"panels":[{"id":"right","rect":[4,0,4,4],"prompt":"Draw the right courtyard.","references":&refs[..3]},{"id":"left","rect":[0,0,4,4],"prompt":"Draw the left courtyard.","references":&refs[3..]}]}),
    )
}

#[test]
fn six_references_split_without_loss_and_only_checked_accepted_originals_can_be_assembled()
-> Result<()> {
    let dir = tempdir()?;
    let root = dir.path();
    let mut spec = plan(root)?;
    spec["base"]["preserve_color"] = json!(true);
    let file = write(root, "layout.json", &spec)?;
    let preview = page_preflight(root, &file)?;
    assert_eq!(preview["capacity"], 5);
    assert_eq!(preview["mode"], "panels");
    assert!(list(root)?["jobs"].as_object().unwrap().is_empty());
    let prepared = page_prepare(root, &file)?;
    assert_eq!(preview, prepared);
    let id = prepared["plan_id"].as_str().unwrap();
    assert!(page_assets(root, id).is_err());
    let jobs = prepared["jobs"].as_array().unwrap();
    let parts = prepared["parts"].as_array().unwrap();
    for (i, (job, part)) in jobs.iter().zip(parts).enumerate() {
        assert_eq!(job["references"], spec["panels"][i]["references"]);
        let original = root.join(format!("view-{i}.png"));
        let hash = hex::encode(Sha256::digest(fs::read(&original)?));
        let refs: Vec<_> = job["references"]
            .as_array()
            .unwrap()
            .iter()
            .map(|r| r["sha256"].clone())
            .collect();
        let r = json!({"request_sha256":part["request_sha256"],"attempt":0,"provider_id":"host","route_model_id":"host-image-tool","evidence":"manual_import","original":true,"file_sha256":hash,"width":4,"height":4,"reference_sha256":refs});
        accept(
            root,
            part["job_id"].as_str().unwrap(),
            &write(root, "ack.json", &r)?,
            &original,
        )?;
    }
    let assets = page_assets(root, id)?;
    assert_eq!(assets["preserve_color"], true);
    assert_eq!(assets["parts"][0]["rect"], spec["panels"][0]["rect"]);
    let first = assets["parts"][0]["path"].as_str().unwrap();
    assert_eq!(
        fs::read(root.join(first))?,
        fs::read(root.join("view-0.png"))?
    );
    fs::write(root.join(first), b"damaged bytes")?;
    assert!(page_assets(root, id).is_err());
    Ok(())
}

#[test]
fn exactly_five_fit_one_page_and_an_oversized_panel_reports_its_id() -> Result<()> {
    let dir = tempdir()?;
    let root = dir.path();
    let mut spec = plan(root)?;
    let mut refs = spec["panels"][0]["references"].as_array().unwrap().clone();
    refs.extend(spec["panels"][1]["references"].as_array().unwrap().clone());
    spec["panels"][1]["references"] = json!(&refs[2..5]);
    let ok = page_preflight(root, &write(root, "plan.json", &spec)?)?;
    assert_eq!(ok["mode"], "page");
    assert_eq!(ok["parts"][0]["reference_count"], 5);
    spec["panels"][1]["references"] = json!(refs);
    let error = page_prepare(root, &write(root, "plan.json", &spec)?)
        .unwrap_err()
        .to_string();
    assert!(error.contains("Panel left requires 6 distinct reference files, route capacity is 5"));
    assert!(list(root)?["jobs"].as_object().unwrap().is_empty());
    Ok(())
}
