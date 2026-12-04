#[path = "support/human.rs"]
mod human;
use anyhow::{Context, Result};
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

#[test]
fn provider_preflight_checks_the_jobs_that_will_actually_be_submitted() -> Result<()> {
    let d = tempdir()?;
    let root = d.path();
    let mut spec = plan(root)?;
    spec["base"]["provider_id"] = json!("google");
    spec["base"]["canonical_model_id"] = json!("gemini-3.1-flash-image");
    spec["base"]["canvas"] = json!({"width":848,"height":1264});
    spec["base"]["capabilities"]["max_references"] = json!(14);
    spec["panels"][0]["rect"] = json!([0, 0, 848, 632]);
    spec["panels"][1]["rect"] = json!([0, 632, 848, 632]);
    let preview = page_preflight(root, &write(root, "layout.json", &spec)?)?;
    assert_eq!(preview["mode"], "page");
    assert_eq!(preview["jobs"][0]["canvas"]["width"], 848);
    spec["base"]["capabilities"]["max_references"] = json!(3);
    let error = page_preflight(root, &write(root, "layout.json", &spec)?).unwrap_err();
    assert!(error.to_string().contains("unsupported_provider_canvas"));
    assert_eq!(list(root)?["jobs"], json!({}));
    Ok(())
}

#[test]
fn the_final_prompt_limit_counts_utf8_bytes_and_preserves_required_whole_pages() -> Result<()> {
    let temp = tempdir()?;
    let root = temp.path();
    let mut spec = plan(root)?;
    spec["panels"][1]["references"] = json!([]);
    let short = page_preflight(root, &write(root, "layout.json", &spec)?)?;
    assert_eq!(short["mode"], "page");
    let used = short["jobs"][0]["prompt"]
        .as_str()
        .context("Missing combined prompt")?
        .len();
    let original = spec["panels"][0]["prompt"]
        .as_str()
        .context("Missing panel prompt")?;
    let padding = 64_000 - used;
    let at_limit = format!(
        "{original}{}{}",
        "章".repeat(padding / 3),
        "x".repeat(padding % 3)
    );
    spec["panels"][0]["prompt"] = json!(at_limit);
    let whole = page_preflight(root, &write(root, "layout.json", &spec)?)?;
    assert_eq!(whole["mode"], "page");
    assert_eq!(
        whole["jobs"][0]["prompt"].as_str().map(str::len),
        Some(64_000)
    );

    let over = format!("{at_limit}x");
    spec["panels"][0]["prompt"] = json!(over);
    let split = page_preflight(root, &write(root, "layout.json", &spec)?)?;
    assert_eq!(split["mode"], "panels");
    assert_eq!(split["jobs"].as_array().map(Vec::len), Some(2));
    assert!(
        split["jobs"][0]["prompt"]
            .as_str()
            .is_some_and(|s| s.contains(&over))
    );

    spec["fit"] = json!("cover");
    spec["crop"] = json!([0, 0, 8, 4]);
    let error = page_preflight(root, &write(root, "layout.json", &spec)?)
        .err()
        .context("Oversized whole-page crop was split")?;
    let reason = format!("{error:#}");
    assert!(reason.contains("page-wide crop"), "{reason}");
    assert!(reason.contains("64000 UTF-8 bytes"), "{reason}");

    spec["fit"] = json!("exact");
    spec["crop"] = Value::Null;
    spec["panels"][0]["prompt"] = json!("章".repeat(21_334));
    let error = page_preflight(root, &write(root, "layout.json", &spec)?)
        .err()
        .context("Oversized individual panel was accepted")?;
    let reason = format!("{error:#}");
    assert!(reason.contains("Panel right"), "{reason}");
    assert!(reason.contains("64000 UTF-8 bytes"), "{reason}");

    spec["base"]["revision"] = json!(0);
    let error = page_preflight(root, &write(root, "layout.json", &spec)?)
        .err()
        .context("An invalid revision was accepted")?;
    assert!(format!("{error:#}").contains("Revision must be positive"));
    assert_eq!(list(root)?["jobs"], json!({}));
    Ok(())
}
