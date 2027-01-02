#[path = "support/human.rs"]
mod human;
use anyhow::{Context, Result};
use builder_host::{
    accept, budget_status, page_preflight, page_prepare, prepare, provider_request,
};
use serde_json::{Value, json};
use std::fs;
use tempfile::tempdir;

#[path = "support/story.rs"]
mod story;
use story::{cast, digest, put, recipe, request};

#[test]
fn native_preflight_checks_plan_and_diffsensei_enforces_its_own_slot_limits() -> Result<()> {
    let d = tempdir()?;
    let root = d.path();
    let mut r = request(root)?;
    human::confirm(root, &r)?;
    let spec = json!({"base":r,"panels":[{"id":"right","rect":[8,0,13,16],"prompt":"Walk in the rain."},{"id":"left","rect":[0,0,8,16],"prompt":"Look over one shoulder."}]});
    assert_eq!(
        page_preflight(root, &put(root, "page.json", &spec)?)?["mode"],
        "page"
    );
    let mut split = spec.clone();
    split["base"]["geometry"]["art_only"] = json!(true);
    split["fit"] = json!("cover");
    split["panels"][0]["crop"] = json!([0, 0, 13, 16]);
    split["panels"][1]["crop"] = json!([0, 0, 8, 16]);
    let split = page_preflight(root, &put(root, "page.json", &split)?)?;
    assert_eq!(split["mode"], "panels");
    for (i, width) in [13, 8].into_iter().enumerate() {
        assert_eq!(split["jobs"][i]["geometry"]["art_only"], true);
        let local = split["jobs"][i]["geometry"]["panels"].as_array().unwrap();
        assert_eq!(local.len(), 1);
        assert_eq!(local[0]["frame"], json!([0, 0, width, 16]));
        assert_eq!(local[0]["id"], spec["panels"][i]["id"]);
    }
    let mut altered = spec;
    altered["panels"][1]["rect"] = json!([0, 0, 7, 16]);
    assert!(page_preflight(root, &put(root, "page.json", &altered)?).is_err());
    let mut bindings = Vec::new();
    let mut refs = Vec::new();
    let mut ids = Vec::new();
    let mut subjects = Vec::new();
    for (i, id) in ["a", "b", "c", "d", "e"].into_iter().enumerate() {
        let (b, rf) = cast(root, id, i as u8)?;
        bindings.push(b);
        refs.push(rf);
        ids.push(id);
        subjects.push(json!({"cast_id":id,"rect":[0.0,0.0,0.5,0.5]}));
    }
    r["cast_bindings"] = json!(bindings);
    r["cast_ids"] = json!(ids);
    r["references"] = json!(refs);
    r["geometry"]["panels"][0]["subjects"] = json!(subjects);
    human::confirm(root, &r)?;
    prepare(root, &put(root, "req.json", &r)?)?;
    assert!(
        recipe(root, "courtyard-001", "diffsensei")
            .unwrap_err()
            .to_string()
            .contains("four identities")
    );
    let mut over = request(root)?;
    over["job_id"] = json!("nine-boxes");
    over["geometry"]["panels"][0]["dialogue"] = json!(vec![[0.0, 0.0, 0.2, 0.3]; 9]);
    prepare(root, &put(root, "req.json", &over)?)?;
    assert!(
        recipe(root, "nine-boxes", "diffsensei")
            .unwrap_err()
            .to_string()
            .contains("eight dialogue")
    );
    Ok(())
}

#[test]
fn google_preflight_keeps_valid_panels_when_whole_page_exceeds_identity_limit() -> Result<()> {
    let project = tempdir()?;
    let root = project.path();
    let mut base = request(root)?;
    base["provider_id"] = json!("google");
    base["canonical_model_id"] = json!("gemini-3.1-flash-image");
    base["route_model_id"] = json!("gemini-3.1-flash-image");
    base["canvas"] = json!({"width":848,"height":1264});
    base["geometry"] = Value::Null;
    base["capabilities"] = json!({"max_references":4,"reference_inputs":"supported",
        "evidence":"Fixture route has separate total and identity limits"});
    let ids = ["a", "b", "c", "d", "e"];
    let mut bindings = Vec::new();
    for (i, id) in ids.iter().enumerate() {
        bindings.push(cast(root, id, 20 + 23 * i as u8)?.0);
    }
    base["cast_ids"] = json!(ids);
    human::confirm(root, &base)?;
    let panels: Vec<_> = [
        (0, 0, &bindings[0..2]),
        (424, 0, &bindings[2..3]),
        (0, 632, &bindings[3..4]),
        (424, 632, &bindings[4..5]),
    ]
    .into_iter()
    .enumerate()
    .map(|(i, (x, y, local))| {
        json!({"id":format!("panel-{i}"),"rect":[x,y,424,632],
            "prompt":"Keep these identities distinct.","cast_bindings":local})
    })
    .collect();
    let mut spec = json!({"base":base,"panels":panels});
    let path = put(root, "page.json", &spec)?;
    let baseline = page_preflight(root, &path)?;
    assert_eq!(baseline["mode"], "panels");
    spec["base"]["capabilities"]["max_references"] = json!(14);
    let prepared = page_prepare(root, &put(root, "page.json", &spec)?)?;
    assert_eq!(prepared["mode"], "panels");
    let jobs = prepared["jobs"].as_array().context("Missing panel jobs")?;
    assert_eq!(jobs.len(), 4);
    assert_eq!(jobs[0]["references"].as_array().map(Vec::len), Some(2));
    let id = jobs[0]["job_id"].as_str().context("Missing panel job ID")?;
    assert_eq!(
        provider_request(root, id)?["transport"]["body"]["generationConfig"]["imageConfig"],
        json!({"aspectRatio":"2:3","imageSize":"512"})
    );

    let mut long = spec.clone();
    let panel_prompt = format!("{}!", "章".repeat(5_740));
    assert_eq!(panel_prompt.len(), 17_221);
    for panel in long["panels"]
        .as_array_mut()
        .context("Missing test panels")?
    {
        panel["prompt"] = json!(panel_prompt);
    }
    let baseline_jobs = baseline["jobs"]
        .as_array()
        .context("Missing baseline panel jobs")?;
    let ledger = root.join("jobs/host/ledger.json");
    for (revision, capacity) in [(2, 4), (3, 14)] {
        long["base"]["revision"] = json!(revision);
        long["base"]["capabilities"]["max_references"] = json!(capacity);
        let before = fs::read(&ledger)?;
        let budget = budget_status(root)?;
        let path = put(root, "long-page.json", &long)?;
        let preview = page_preflight(root, &path)?;
        assert_eq!(preview["mode"], "panels");
        let jobs = preview["jobs"]
            .as_array()
            .context("Missing long panel jobs")?;
        assert_eq!(jobs.len(), 4);
        for ((job, previous), panel) in jobs
            .iter()
            .zip(baseline_jobs)
            .zip(["panel-0", "panel-1", "panel-2", "panel-3"])
        {
            assert_eq!(job["panel"], panel);
            assert_eq!(job["references"], previous["references"]);
            assert!(
                job["prompt"]
                    .as_str()
                    .is_some_and(|s| s.contains(&panel_prompt))
            );
        }
        assert_eq!(fs::read(&ledger)?, before);
        assert_eq!(budget_status(root)?, budget);
        assert_eq!(page_prepare(root, &path)?, preview);
    }

    spec["panels"][0]["cast_bindings"] = json!(&bindings);
    let error = page_preflight(root, &put(root, "page.json", &spec)?)
        .err()
        .context("Five identities in one panel cannot fit this route")?;
    assert!(format!("{error:#}").contains("unsupported_provider_references"));
    Ok(())
}

#[test]
fn only_a_current_hash_bound_accepted_original_can_anchor_a_new_scope() -> Result<()> {
    let d = tempdir()?;
    let root = d.path();
    let r = request(root)?;
    human::confirm(root, &r)?;
    let job = prepare(root, &put(root, "req.json", &r)?)?;
    let png = root.join("prior.png");
    image::GrayImage::new(21, 16).save(&png)?;
    let hash = digest(&png)?;
    let mut next = r.clone();
    next["job_id"] = json!("next-shot");
    next["page"] = json!("page-02");
    next["geometry"]["panels"][0]["visual_checks"] = json!([
        {"kind":"prop_state","note":"Keep the umbrella half open.","anchor_required":true}
    ]);
    let missing = prepare(root, &put(root, "next.json", &next)?)
        .err()
        .context("The check accepted a missing anchor")?;
    assert!(missing.to_string().contains("needs a continuity anchor"));

    next["geometry"]["anchor"] = json!({"job_id":"courtyard-001","request_sha256":job["request_sha256"],"original_sha256":hash,"panel_id":"right"});
    let same_bytes = json!({"role":"continuity","path":"prior.png","sha256":hash});
    next["references"] = json!([same_bytes]);
    let pending = prepare(root, &put(root, "next.json", &next)?)
        .err()
        .context("The check accepted an unaccepted anchor")?;
    assert!(pending.to_string().contains("accepted current story job"));

    let ack = json!({"request_sha256":job["request_sha256"],"attempt":0,"provider_id":"host","route_model_id":"host-image-tool","evidence":"manual_import","original":true,"file_sha256":hash,"width":21,"height":16,"reference_sha256":[]});
    let accepted = accept(root, "courtyard-001", &put(root, "ack.json", &ack)?, &png)?;
    let original = &accepted["original"];
    let wrong_path = prepare(root, &put(root, "next.json", &next)?)
        .err()
        .context("Matching bytes were accepted at the wrong path")?;
    assert!(
        wrong_path
            .to_string()
            .contains("Attach the accepted anchor original")
    );

    next["references"] = json!([same_bytes,{"role":"continuity","path":original,"sha256":hash}]);
    next["page"] = r["page"].clone();
    assert!(prepare(root, &put(root, "next.json", &next)?).is_err());
    next["page"] = json!("page-02");
    prepare(root, &put(root, "next.json", &next)?)?;
    let payload = provider_request(root, "next-shot")?;
    let prompt = payload["transport"]["arguments"]["prompt"]
        .as_str()
        .context("Anchored prompt is missing")?;
    assert!(prompt.contains("Continuity reference 2 shows panel right"));
    assert!(prompt.contains("Visual check for panel right (prop state) against continuity reference 2. Keep the umbrella half open."));
    let original = root.join(original.as_str().context("Accepted path is missing")?);
    let bytes = fs::read(&original)?;
    fs::write(&original, b"corrupt")?;
    assert!(provider_request(root, "next-shot").is_err());
    fs::write(&original, bytes)?;
    let mut revision = r;
    revision["job_id"] = json!("courtyard-r2");
    revision["revision"] = json!(2);
    prepare(root, &put(root, "rev.json", &revision)?)?;
    assert!(recipe(root, "next-shot", "diffsensei").is_err());
    Ok(())
}

#[test]
fn native_anchor_scales_only_when_authorized_and_exactly_same_aspect() -> Result<()> {
    for (native, width, height) in [(true, 42, 32), (true, 42, 33), (false, 42, 32)] {
        let directory = tempdir()?;
        let root = directory.path();
        let mut prior = request(root)?;
        prior["canvas"]["accept_native_dimensions"] = json!(native);
        human::confirm(root, &prior)?;
        let job = prepare(root, &put(root, "req.json", &prior)?)?;
        let png = root.join("prior.png");
        image::GrayImage::new(width, height).save(&png)?;
        let hash = digest(&png)?;
        let ack = json!({"request_sha256":job["request_sha256"],"attempt":0,"provider_id":"host","route_model_id":"host-image-tool","evidence":"manual_import","original":true,"file_sha256":hash,"width":width,"height":height,"reference_sha256":[]});
        let receipt_path = put(root, "ack.json", &ack)?;
        let accepted = accept(root, "courtyard-001", &receipt_path, &png);
        if !native {
            assert!(
                accepted.is_err(),
                "Native dimensions require explicit permission"
            );
            continue;
        }
        let accepted = accepted?;
        let original = accepted["original"].as_str().context("Missing original")?;

        let mut next = prior.clone();
        next["job_id"] = json!("next-shot");
        next["page"] = json!("page-02");
        next["canvas"] = json!({"width":21,"height":16});
        next["geometry"]["anchor"] = json!({"job_id":"courtyard-001","request_sha256":job["request_sha256"],"original_sha256":hash,"panel_id":"right"});
        next["references"] = json!([{"role":"continuity","path":original,"sha256":hash}]);
        let next_path = put(root, "next.json", &next)?;
        if height != 32 {
            let error = prepare(root, &next_path).unwrap_err();
            assert!(format!("{error:#}").contains("aspect ratio"));
            continue;
        }
        let mut wrong_reference = next.clone();
        wrong_reference["references"][0]["path"] = json!("prior.png");
        let error = prepare(root, &put(root, "wrong.json", &wrong_reference)?).unwrap_err();
        assert!(format!("{error:#}").contains("Attach the accepted anchor original"));
        prepare(root, &next_path)?;
        let payload = provider_request(root, "next-shot")?;
        let prompt = payload["transport"]["arguments"]["prompt"]
            .as_str()
            .context("Missing prompt")?;
        assert!(
            prompt.contains(
                "Continuity reference 1 shows panel right at pixel frame [16, 0, 26, 32]"
            )
        );
        assert!(prompt.contains("Panel right at [8, 0, 13, 16]"));
        assert!(prompt.contains("Reserve [0.0, 0.0, 0.5, 0.25] for dialogue."));

        let ledger_path = root.join("jobs/host/ledger.json");
        let original_ledger = fs::read(&ledger_path)?;
        let mut ledger: Value = serde_json::from_slice(&original_ledger)?;
        // A receipt cannot redefine coordinates for unchanged original bytes.
        ledger["jobs"]["courtyard-001"]["result"]["receipt"]["width"] = json!(21);
        ledger["jobs"]["courtyard-001"]["result"]["receipt"]["height"] = json!(16);
        fs::write(&ledger_path, serde_json::to_vec(&ledger)?)?;
        assert!(provider_request(root, "next-shot").is_err());
        fs::write(&ledger_path, original_ledger)?;
        assert_eq!(provider_request(root, "next-shot")?, payload);

        let path = root.join(original);
        let original_bytes = fs::read(&path)?;
        fs::write(&path, b"corrupt")?;
        assert!(provider_request(root, "next-shot").is_err());
        fs::write(&path, original_bytes)?;
    }
    Ok(())
}
