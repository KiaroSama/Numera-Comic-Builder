#[path = "support/human.rs"]
mod human;
use anyhow::{Context, Result};
use builder_host::{
    accept, list, page_assets, page_preflight, page_prepare, prepare, provider_request,
};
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
fn crop_preflight_contract() -> Result<()> {
    let temp = tempdir()?;
    let root = temp.path();
    let mut spec = plan(root)?;
    spec["fit"] = json!("cover");
    spec["panels"][0]["crop"] = json!([1, 0, 4, 4]);
    spec["panels"][1]["crop"] = json!([0, 0, 4, 4]);
    let path = write(root, "crop.json", &spec)?;
    assert!(page_preflight(root, &path).is_err());
    assert!(page_prepare(root, &path).is_err());
    assert_eq!(list(root)?["jobs"], json!({}));
    spec["panels"][0]["crop"] = json!([0, 0, 4, 4]);
    assert_eq!(
        page_preflight(root, &write(root, "crop.json", &spec)?)?["mode"],
        "panels"
    );
    spec["panels"][0]["crop"] = json!([1, 0, 4, 4]);
    spec["base"]["canvas"]["accept_native_dimensions"] = json!(true);
    assert_eq!(
        page_preflight(root, &write(root, "crop.json", &spec)?)?["mode"],
        "panels"
    );
    // A provider may return native dimensions, but saved placements still must assemble.
    for (fit, width, height, accepted) in [
        ("exact", 4, 4, true),
        ("exact", 3, 4, false),
        ("exact", 5, 4, false),
        ("contain", 3, 4, true),
        ("contain", 5, 4, false),
        ("contain", 4, 5, false),
        ("cover", 6, 4, true),
        ("cover", 5, 4, false),
    ] {
        let fixture = tempdir()?;
        let project = fixture.path();
        let mut native = plan(project)?;
        native["fit"] = json!(fit);
        native["base"]["canvas"]["accept_native_dimensions"] = json!(true);
        if fit == "cover" {
            native["panels"][0]["crop"] = json!([2, 0, 4, 4]);
            native["panels"][1]["crop"] = json!([0, 0, 4, 4]);
        }
        let prepared = page_prepare(project, &write(project, "native.json", &native)?)?;
        let part = &prepared["parts"][0];
        let job = &prepared["jobs"][0];
        let id = part["job_id"].as_str().unwrap();
        let refs: Vec<_> = job["references"]
            .as_array()
            .unwrap()
            .iter()
            .map(|r| r["sha256"].clone())
            .collect();
        let original = project.join("original.png");
        let import = |width, height| -> Result<Value> {
            image::RgbImage::from_pixel(width, height, image::Rgb([12, 23, 34])).save(&original)?;
            let hash = hex::encode(Sha256::digest(fs::read(&original)?));
            let receipt = json!({"request_sha256":part["request_sha256"],"attempt":0,"provider_id":"host","route_model_id":"host-image-tool","evidence":"manual_import","original":true,"file_sha256":hash,"width":width,"height":height,"reference_sha256":refs});
            accept(
                project,
                id,
                &write(project, "native-ack.json", &receipt)?,
                &original,
            )
        };
        assert_eq!(
            import(width, height).is_ok(),
            accepted,
            "{fit} {width}x{height}"
        );
        if !accepted {
            // Rejecting an incompatible original must leave the job available for a corrected one.
            import(if fit == "cover" { 6 } else { 4 }, 4)?;
        }
    }
    // Whole-page crops are checked against the independently known full canvas.
    spec["base"]["canvas"]["accept_native_dimensions"] = json!(false);
    spec["panels"][0]["crop"] = Value::Null;
    spec["panels"][1]["crop"] = Value::Null;
    spec["panels"][1]["references"] = json!([]);
    spec["crop"] = json!([1, 0, 8, 4]);
    assert!(page_preflight(root, &write(root, "crop.json", &spec)?).is_err());
    spec["crop"] = json!([0, 0, 8, 4]);
    assert_eq!(
        page_preflight(root, &write(root, "crop.json", &spec)?)?["mode"],
        "page"
    );
    Ok(())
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
        let id = spec["panels"][i]["id"]
            .as_str()
            .context("Missing panel ID")?;
        let prompt = job["prompt"].as_str().context("Missing panel prompt")?;
        for n in 1..=3 {
            assert!(prompt.contains(&format!("Reference {n} for panel {id}: role environment.")));
        }
        assert!(!prompt.contains("Reference 4 for panel"));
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
    let accepted = fs::read(root.join(first))?;
    fs::write(root.join(first), b"damaged bytes")?;
    assert!(page_assets(root, id).is_err());
    fs::write(root.join(first), &accepted)?;
    assert_eq!(page_assets(root, id)?, assets);
    spec["base"]["revision"] = json!(2);
    spec["base"]["job_id"] = json!("new-page");
    page_prepare(root, &write(root, "new-page.json", &spec)?)?;
    let superseded = page_assets(root, id).unwrap_err();
    assert!(format!("{superseded:#}").contains("Page plan superseded"));
    for part in assets["parts"].as_array().context("Missing parts")? {
        let bytes = fs::read(root.join(part["path"].as_str().context("Missing original")?))?;
        assert_eq!(
            hex::encode(Sha256::digest(bytes)),
            part["sha256"].as_str().context("Missing original digest")?
        );
    }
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
    spec["base"]["constraints"] = json!([]);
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

#[test]
fn rendered_style_and_constraints_count_toward_the_payload_limit() -> Result<()> {
    let temp = tempdir()?;
    let root = temp.path();
    let mut spec = plan(root)?;
    spec["panels"][1]["references"] = json!([]);
    spec["base"]["style_preset"] = json!("storydiffusion_line_art");
    spec["base"]["constraints"] = json!(["Keep the clock face unlettered."]);
    spec["base"]["preserve_color"] = json!(true);
    let outgoing = |job: &Value| -> Result<usize> {
        let payload = provider_request(root, job["job_id"].as_str().context("Missing job ID")?)?;
        Ok(payload["transport"]["arguments"]["prompt"]
            .as_str()
            .context("Missing payload prompt")?
            .len())
    };
    let first = page_prepare(root, &write(root, "first.json", &spec)?)?;
    let used = outgoing(&first["jobs"][0])?;
    let panel_prompt = spec["panels"][0]["prompt"]
        .as_str()
        .context("Missing panel prompt")?;
    let padding = 64_000 - used;
    let exact = format!(
        "{panel_prompt}{}{}",
        "章".repeat(padding / 3),
        "x".repeat(padding % 3)
    );
    spec["base"]["job_id"] = json!("at-limit");
    spec["base"]["page"] = json!("at-limit");
    spec["panels"][0]["prompt"] = json!(exact);
    let at_limit = page_prepare(root, &write(root, "exact.json", &spec)?)?;
    assert_eq!(at_limit["mode"], "page");
    assert_eq!(outgoing(&at_limit["jobs"][0])?, 64_000);

    spec["base"]["job_id"] = json!("over-limit");
    spec["base"]["page"] = json!("over-limit");
    spec["panels"][0]["prompt"] = json!(format!("{exact}x"));
    let path = write(root, "over.json", &spec)?;
    let preview = page_preflight(root, &path)?;
    assert_eq!(preview["mode"], "panels");
    let prepared = page_prepare(root, &path)?;
    assert_eq!(prepared, preview);
    for job in prepared["jobs"].as_array().context("Missing split jobs")? {
        assert!(outgoing(job)? <= 64_000);
    }

    let mut direct = spec["base"].clone();
    direct["job_id"] = json!("standalone");
    direct["intent"] = json!("environment");
    direct["prompt"] = json!("a".repeat(63_995));
    let before = list(root)?;
    let error = prepare(root, &write(root, "direct.json", &direct)?).unwrap_err();
    assert!(format!("{error:#}").contains("64000 UTF-8 bytes"));
    assert_eq!(list(root)?, before);
    Ok(())
}

#[test]
fn reference_capacity_counts_verified_images_and_preserves_every_role() -> Result<()> {
    let temp = tempdir()?;
    let root = temp.path();
    let mut spec = plan(root)?;
    let mut references = spec["panels"][0]["references"]
        .as_array()
        .context("Missing references")?
        .clone();
    references.extend(
        spec["panels"][1]["references"]
            .as_array()
            .context("Missing references")?[..2]
            .iter()
            .cloned(),
    );
    fs::create_dir(root.join("plates"))?;
    fs::copy(root.join("view-0.png"), root.join("plates/clock.png"))?;
    fs::copy(root.join("view-0.png"), root.join("plates/copy.png"))?;
    references[0]["path"] = json!("plates/clock.png");
    spec["base"]["references"] = json!([references[0]]);
    let mut alias = references[0].clone();
    alias["role"] = json!("prop");
    alias["path"] = json!("plates/./clock.png");
    let mut copy = alias.clone();
    copy["role"] = json!("style");
    copy["path"] = json!("plates/copy.png");
    let mut panel = vec![alias, copy];
    panel.extend_from_slice(&references[1..]);
    spec["panels"][0]["references"] = json!(panel);
    spec["panels"][1]["references"] = json!([]);
    let path = write(root, "aliases.json", &spec)?;
    let plan = page_prepare(root, &path)?;
    assert_eq!(plan["mode"], "page");
    assert_eq!(plan["jobs"][0]["references"], json!(references));
    let payload = provider_request(
        root,
        plan["jobs"][0]["job_id"]
            .as_str()
            .context("Missing job ID")?,
    )?;
    let args = &payload["transport"]["arguments"];
    assert_eq!(
        args["referenced_image_paths"].as_array().map(Vec::len),
        Some(5)
    );
    let prompt = args["prompt"]
        .as_str()
        .context("Missing role instructions")?;
    assert!(prompt.contains("Reference 1 for panel right: role prop."));
    assert!(prompt.contains("Reference 1 for panel right: role style."));
    assert!(prompt.contains("Reference 1 for panel left: role environment."));
    assert!(prompt.contains("Reference 5 for panel right: role environment."));
    assert!(!prompt.contains("plates/clock.png"));
    fs::write(root.join("plates/copy.png"), b"incomplete restored copy")?;
    assert!(page_preflight(root, &path).is_err());
    Ok(())
}

#[test]
fn replanning_cannot_replace_the_parts_bound_to_a_saved_page() -> Result<()> {
    let temp = tempdir()?;
    let root = temp.path();
    let mut spec = plan(root)?;
    let file = write(root, "plan.json", &spec)?;
    let historical = page_prepare(root, &file)?;
    assert_eq!(historical["mode"], "panels");
    spec["panels"][1]["references"] = json!([]);
    let file = write(root, "plan.json", &spec)?;
    let current = page_preflight(root, &file)?;
    assert_eq!(current["mode"], "page");

    // Load the earlier planner's two-part decision under the spec being replayed.
    let ledger_file = root.join("jobs/host/ledger.json");
    let mut ledger: Value = serde_json::from_slice(&fs::read(&ledger_file)?)?;
    let plans = ledger["page_plans"]
        .as_object_mut()
        .context("Missing plans")?;
    let mut previous = plans
        .remove(
            historical["plan_id"]
                .as_str()
                .context("Missing original ID")?,
        )
        .context("Missing original plan")?;
    let id = current["plan_id"].as_str().context("Missing current ID")?;
    previous["plan_id"] = json!(id);
    plans.insert(id.to_owned(), previous);
    let before = serde_json::to_vec(&ledger)?;
    fs::write(&ledger_file, &before)?;
    for apply in [page_preflight, page_prepare] {
        let error = apply(root, &file).unwrap_err();
        assert!(format!("{error:#}").contains("increase the page revision"));
        assert_eq!(fs::read(&ledger_file)?, before);
    }

    spec["base"]["revision"] = json!(2);
    assert_eq!(
        page_prepare(root, &write(root, "new.json", &spec)?)?["mode"],
        "page"
    );
    Ok(())
}
