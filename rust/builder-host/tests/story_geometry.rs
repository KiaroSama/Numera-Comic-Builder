#[path = "support/human.rs"]
mod human;
use anyhow::{Context, Result};
use builder_host::{
    accept, art_review, budget_status, geometry_recipe, page_assets, page_preflight, page_prepare,
    prepare, provider_request,
};
use serde_json::{Value, json};
use std::fs;
use tempfile::tempdir;

#[path = "support/story.rs"]
mod story;
use story::{cast, digest, put, recipe, request};

#[test]
fn panel_edges_and_acting_require_observations_on_the_exact_original() -> Result<()> {
    let project = tempdir()?;
    let root = project.path();
    let mut base = request(root)?;
    human::confirm(root, &base)?;
    base["geometry"]["art_only"] = json!(true);
    base["geometry"]["panels"][0]["visual_checks"] = json!([
        {"kind":"panel_edge","note":"A loose scarf crosses the left edge and points toward the next shot."},
        {"kind":"acting_beat","note":"Her fingers tighten on the rail after hearing the footstep."}
    ]);
    let spec = json!({"base":base,"panels":[
        {"id":"right","rect":[8,0,13,16],"prompt":"Walk in the rain."},
        {"id":"left","rect":[0,0,8,16],"prompt":"Look over one shoulder."}
    ]});
    let plan = page_prepare(root, &put(root, "page.json", &spec)?)?;
    assert_eq!(plan["mode"], "page");
    let plan_id = plan["plan_id"].as_str().context("Missing plan ID")?;
    let payload = provider_request(root, "courtyard-001")?;
    let prompt = payload["transport"]["arguments"]["prompt"]
        .as_str()
        .context("Missing prompt")?;
    assert!(prompt.contains("The planning rectangles do not require visible borders"));
    assert!(prompt.contains("(panel edge). A loose scarf crosses the left edge"));
    assert!(prompt.contains("(acting beat). Her fingers tighten"));
    assert!(recipe(root, "courtyard-001", "diffsensei").is_err());

    let mut split = spec.clone();
    split["fit"] = json!("cover");
    split["panels"][0]["crop"] = json!([0, 0, 13, 16]);
    split["panels"][1]["crop"] = json!([0, 0, 8, 16]);
    let error = page_preflight(root, &put(root, "split.json", &split)?)
        .err()
        .context("A planned visible edge should reject split assembly")?;
    assert!(error.to_string().contains("whole-page original"));

    let png = root.join("art.png");
    image::GrayImage::new(21, 16).save(&png)?;
    let hash = digest(&png)?;
    let transport = json!({"request_sha256":payload["request_sha256"],"attempt":0,"provider_id":"host","route_model_id":"host-image-tool","evidence":"manual_import","original":true,"file_sha256":hash,"width":21,"height":16,"reference_sha256":[]});
    let transport_path = put(root, "transport.json", &transport)?;
    let accepted = accept(root, "courtyard-001", &transport_path, &png)?;
    assert_eq!(accepted["planned_observations"][0]["check"], 1);
    assert_eq!(accepted["planned_observations"][1]["kind"], "acting_beat");
    assert!(page_assets(root, plan_id).is_err());

    let mut review = json!({"request_sha256":payload["request_sha256"],"original_sha256":hash,"reviewer_id":"reader","observations":[
        {"panel_id":"right","check":1,"region":[0.25,0.0,0.5,0.5],"passed":true,"note":"The scarf continues through the line toward the other shot."},
        {"panel_id":"right","check":2,"region":[0.5,0.5,0.5,0.5],"passed":true,"note":"Her curled fingers make contact with the upper rail."}
    ]});
    let mut invalid = review.clone();
    invalid["observations"][1]["check"] = json!(1);
    assert!(art_review(root, "courtyard-001", &put(root, "review.json", &invalid)?).is_err());
    invalid = review.clone();
    invalid["original_sha256"] = json!("a".repeat(64));
    assert!(art_review(root, "courtyard-001", &put(root, "review.json", &invalid)?).is_err());
    invalid = review.clone();
    invalid["observations"][1]["passed"] = json!(false);
    assert!(art_review(root, "courtyard-001", &put(root, "review.json", &invalid)?).is_err());
    assert!(page_assets(root, plan_id).is_err());
    review["observations"][1]["region"] = json!([0.9, 0.5, 0.5, 0.5]);
    assert!(art_review(root, "courtyard-001", &put(root, "review.json", &review)?).is_err());
    review["observations"][1]["region"] = json!([0.0, 0.5, 0.25, 0.5]);
    let review_path = put(root, "review.json", &review)?;
    let receipt = art_review(root, "courtyard-001", &review_path)?;
    assert_eq!(receipt["warnings"].as_array().map(Vec::len), Some(1));
    assert_eq!(receipt["warnings"][0]["panel_id"], "right");
    assert_eq!(receipt["warnings"][0]["check"], 2);
    assert_eq!(
        page_assets(root, plan_id)?["parts"][0]["art_review_sha256"],
        receipt["art_review_sha256"]
    );
    assert_eq!(receipt, art_review(root, "courtyard-001", &review_path)?);
    assert_eq!(
        accepted,
        accept(root, "courtyard-001", &transport_path, &png)?
    );
    Ok(())
}

#[test]
fn art_only_payload_reserves_continuous_art_and_keeps_legacy_request_identity() -> Result<()> {
    let project = tempdir()?;
    let root = project.path();
    let mut request = request(root)?;
    human::confirm(root, &request)?;
    let initial = prepare(root, &put(root, "request.json", &request)?)?;
    let legacy = provider_request(root, "courtyard-001")?;
    request["geometry"]["art_only"] = json!(false);
    let legacy_again = prepare(root, &put(root, "request.json", &request)?)?;
    assert_eq!(initial["request_sha256"], legacy_again["request_sha256"]);
    assert_eq!(legacy, provider_request(root, "courtyard-001")?);
    assert!(
        legacy["transport"]["arguments"]["prompt"]
            .as_str()
            .unwrap()
            .contains("leave dialogue boxes unlettered")
    );

    request["geometry"]["art_only"] = json!(true);
    assert!(
        prepare(root, &put(root, "request.json", &request)?)
            .unwrap_err()
            .to_string()
            .contains("Job ID already binds a different request")
    );
    request["job_id"] = json!("art-only");
    prepare(root, &put(root, "request.json", &request)?)?;
    let payload = provider_request(root, "art-only")?;
    let prompt = payload["transport"]["arguments"]["prompt"]
        .as_str()
        .unwrap();
    assert!(prompt.contains("Draw continuous scenery or paper in each reserve"));
    assert!(prompt.contains("without speech or thought balloon outlines"));
    assert!(prompt.contains("Reserve [0.0, 0.0, 0.5, 0.25] for later lettering."));
    assert!(!prompt.contains("empty dialogue boxes"));
    Ok(())
}

#[test]
fn visual_checks_follow_whole_page_and_split_panel_prompts() -> Result<()> {
    let project = tempdir()?;
    let root = project.path();
    let mut base = request(root)?;
    human::confirm(root, &base)?;
    let baseline = prepare(root, &put(root, "request.json", &base)?)?;
    let legacy_prompt = provider_request(root, "courtyard-001")?;
    base["geometry"]["panels"][0]["visual_checks"] = json!([]);
    let empty = prepare(root, &put(root, "request.json", &base)?)?;
    assert_eq!(baseline["request_sha256"], empty["request_sha256"]);
    assert_eq!(legacy_prompt, provider_request(root, "courtyard-001")?);

    base["job_id"] = json!("checked-page");
    base["page"] = json!("page-02");
    base["geometry"]["panels"][0]["visual_checks"] = json!([
        {"kind":"identity","note":"Keep the same notched bronze brooch."},
        {"kind":"posture","note":"Keep her weight on the leading foot."},
        {"kind":"prop_state","note":"Keep the umbrella half open.","anchor_required":false}
    ]);
    base["geometry"]["panels"][1]["visual_checks"] = json!([
        {"kind":"expression","note":"Raise one eyebrow."},
        {"kind":"reflection","note":"Keep the lamp’s reflection beneath the lamp."},
        {"kind":"art_effect","note":"Use short hatching around the reflected glow."}
    ]);
    let mut spec = json!({"base":base,"panels":[{"id":"right","rect":[8,0,13,16],"prompt":"Walk in the rain."},{"id":"left","rect":[0,0,8,16],"prompt":"Look over one shoulder."}]});
    let whole = page_prepare(root, &put(root, "page.json", &spec)?)?;
    assert_eq!(whole["mode"], "page");
    assert!(
        whole["jobs"][0]["geometry"]["panels"][0]["visual_checks"][2]
            .get("anchor_required")
            .is_none()
    );
    let payload = provider_request(root, "checked-page")?;
    let prompt = payload["transport"]["arguments"]["prompt"]
        .as_str()
        .context("Whole-page prompt is missing")?;
    let checks: Vec<_> = prompt
        .lines()
        .filter(|line| line.starts_with("Visual check for panel "))
        .collect();
    assert_eq!(
        checks,
        [
            "Visual check for panel right (identity). Keep the same notched bronze brooch.",
            "Visual check for panel right (posture). Keep her weight on the leading foot.",
            "Visual check for panel right (prop state). Keep the umbrella half open.",
            "Visual check for panel left (expression). Raise one eyebrow.",
            "Visual check for panel left (reflection). Keep the lamp’s reflection beneath the lamp.",
            "Visual check for panel left (art effect). Use short hatching around the reflected glow."
        ]
    );

    spec["base"]["page"] = json!("page-03");
    spec["fit"] = json!("cover");
    spec["panels"][0]["crop"] = json!([0, 0, 13, 16]);
    spec["panels"][1]["crop"] = json!([0, 0, 8, 16]);
    let split = page_prepare(root, &put(root, "page.json", &spec)?)?;
    assert_eq!(split["mode"], "panels");
    let jobs = split["jobs"].as_array().context("Split jobs are missing")?;
    assert_eq!(jobs.len(), 2);
    let (panel_checks, remainder) = checks.as_chunks::<3>();
    assert!(remainder.is_empty());
    for (job, expected) in jobs.iter().zip(panel_checks) {
        let id = job["job_id"].as_str().context("Split job ID is missing")?;
        let payload = provider_request(root, id)?;
        let prompt = payload["transport"]["arguments"]["prompt"]
            .as_str()
            .context("Split-panel prompt is missing")?;
        let actual: Vec<_> = prompt
            .lines()
            .filter(|line| line.starts_with("Visual check for panel "))
            .collect();
        assert_eq!(actual.as_slice(), expected.as_slice());
    }
    Ok(())
}

#[test]
fn visual_check_kinds_and_notes_are_validated_before_preparation() -> Result<()> {
    let project = tempdir()?;
    let root = project.path();
    let mut request = request(root)?;
    human::confirm(root, &request)?;
    for (checks, expected) in [
        (
            json!([{"kind":"other","note":"Keep the lamp steady."}]),
            "unknown variant `other`",
        ),
        (
            json!([{"kind":"posture","note":"   "}]),
            "nonblank single line",
        ),
        (
            json!([{"kind":"posture","note":"Stay seated.\nTurn toward the door."}]),
            "nonblank single line",
        ),
        (
            json!([{"kind":"posture","note":"é".repeat(501)}]),
            "at most 1000 bytes",
        ),
        (
            json!(vec![json!({"kind":"posture","note":"Stay seated."}); 17]),
            "at most 16 visual checks",
        ),
    ] {
        request["geometry"]["panels"][0]["visual_checks"] = checks;
        let failure = prepare(root, &put(root, "request.json", &request)?)
            .err()
            .context("Invalid visual checks were accepted")?;
        assert!(format!("{failure:#}").contains(expected), "{failure:#}");
    }
    Ok(())
}

#[test]
fn color_pages_keep_human_approval_and_select_the_current_color_cast_rendition() -> Result<()> {
    let project = tempdir()?;
    let root = project.path();
    let mut base = request(root)?;
    let action = "Aria approaches the courtyard.";
    base["prompt"] = json!("Aria enters a quiet courtyard in color.");
    base["geometry"] = json!({"panels":[{"id":"wide","frame":[0,0,21,16],"prompt":action,"subjects":[{"cast_id":"aria","rect":[0.0,0.0,0.5,1.0]}]}]});
    base["preserve_color"] = json!(true);
    base["cast_ids"] = json!(["aria"]);
    let (binding, monochrome) = cast(root, "aria", 21)?;
    let mut spec = json!({"base":base,"panels":[{"id":"wide","rect":[0,0,21,16],"prompt":action,"cast_bindings":[binding]}]});
    let file = put(root, "page.json", &spec)?;
    assert!(page_preflight(root, &file).is_err());

    let packet = human::confirm(root, &spec["base"])?;
    let color = &packet["cast"][0]["views"][0]["variants"]["color"];
    let copy = "wardrobe-color-guide.png";
    fs::copy(
        root.join(
            color["path"]
                .as_str()
                .context("Missing approved color path")?,
        ),
        root.join(copy),
    )?;
    let mut color_spec = spec.clone();
    color_spec["base"]["references"] =
        json!([{"role":"costume","path":copy,"sha256":color["sha256"]}]);
    let page = page_prepare(root, &put(root, "color-page.json", &color_spec)?)?;
    assert_eq!(page["preserve_color"], true);
    let references = page["jobs"][0]["references"].as_array().unwrap();
    assert_eq!(references.len(), 1);
    assert_eq!(references[0]["sha256"], color["sha256"]);
    assert_eq!(references[0]["path"], color["path"]);
    assert_eq!(references[0]["role"], "cast_identity");
    let job = page["jobs"][0]["job_id"].as_str().unwrap();
    assert!(
        provider_request(root, job)?["transport"]["arguments"]["prompt"]
            .as_str()
            .unwrap()
            .contains("Render this artwork in color")
    );
    let exported = recipe(root, job, "diffsensei")?;
    assert_eq!(
        exported["calls"][0]["image_inputs"][0]["sha256"],
        color["sha256"]
    );
    assert!(
        exported["calls"][0]["kwargs"]["prompt"]
            .as_str()
            .unwrap()
            .contains("Render in color.")
    );
    let mut wrong = page["jobs"][0].clone();
    wrong["job_id"] = json!("wrong-rendition");
    wrong["references"] = json!([monochrome.clone()]);
    assert!(
        prepare(root, &put(root, "wrong.json", &wrong)?)
            .unwrap_err()
            .to_string()
            .contains("approved color cast rendition")
    );

    spec["base"]
        .as_object_mut()
        .unwrap()
        .remove("preserve_color");
    let legacy = page_preflight(root, &put(root, "legacy.json", &spec)?)?;
    assert!(legacy.get("preserve_color").is_none());
    assert_eq!(legacy["jobs"][0]["references"][0], monochrome);
    Ok(())
}

#[test]
fn native_routes_preserve_subject_order_face_crops_padding_and_recurring_focus() -> Result<()> {
    let d = tempdir()?;
    let root = d.path();
    let mut r = request(root)?;
    let (a, ar) = cast(root, "aria", 21)?;
    let (b, br) = cast(root, "bea", 72)?;
    r["cast_ids"] = json!(["aria", "bea"]);
    r["cast_bindings"] = json!([a, b]);
    r["references"] = json!([ar, br]);
    r["geometry"]["panels"][0]["subjects"] = json!([{"cast_id":"bea","rect":[0.5,0.0,0.5,1.0]},{"cast_id":"aria","rect":[0.0,0.0,0.5,1.0]}]);
    r["geometry"]["panels"][1]["subjects"] = json!([{"cast_id":"aria","rect":[0.0,0.0,1.0,1.0]}]);
    human::confirm(root, &r)?;
    let job = prepare(root, &put(root, "req.json", &r)?)?;
    let payload = provider_request(root, "courtyard-001")?;
    assert!(
        payload["transport"]["arguments"]["prompt"]
            .as_str()
            .unwrap()
            .contains("Place bea at [0.5, 0.0, 1.0, 1.0]")
    );
    let diff = recipe(root, "courtyard-001", "diffsensei")?;
    assert_eq!(diff["request_sha256"], job["request_sha256"]);
    let call = &diff["calls"][0];
    assert_eq!(call["image_inputs"][0]["path"], br["path"]);
    assert_eq!(call["image_inputs"][1]["path"], ar["path"]);
    assert_eq!(
        call["image_inputs"][0]["crop_ltrb_px"],
        json!([0, 0, 10, 10])
    );
    assert_eq!(
        call["kwargs"]["ip_bbox"][0],
        json!([0.40625, 0.0, 0.8125, 1.0])
    );
    assert_eq!(
        call["kwargs"]["dialog_bbox"][0],
        json!([0.0, 0.0, 0.40625, 0.25])
    );
    assert_eq!(call["output_crop_ltrb_px"], json!([0, 0, 13, 16]));
    assert!(recipe(root, "courtyard-001", "story2board").is_err());
    let brief = |id| {
        put(
            root,
            "brief.json",
            &json!({"job_id":"courtyard-001","subject_cast_id":id,"seed":13}),
        )
    };
    assert!(geometry_recipe(root, &brief("bea")?, "story2board").is_err());
    let sb = geometry_recipe(root, &brief("aria")?, "story2board")?;
    // Check every non-prompt argument exactly; the reference and target also
    // retain their own drawing prompt and the request's art constraint.
    let mut argv = sb["argv"].clone();
    for (index, shot) in [(5usize, "Walk in the rain."), (11, "Look over one shoulder.")] {
        let prompt = argv[index].as_str().context("Missing shot prompt")?;
        assert_eq!(prompt.lines().next(), Some(shot));
        assert_eq!(prompt.matches("Keep the stones wet.").count(), 1);
        argv[index] = json!(shot);
    }
    assert_eq!(
        argv,
        json!([
            "python",
            "main.py",
            "--subject",
            "traveller aria",
            "--ref_panel_prompt",
            "Walk in the rain.",
            "--seed",
            "13",
            "--output_dir",
            "outputs/courtyard-001",
            "--panel_prompts",
            "Look over one shoulder."
        ])
    );
    let mut dash = r.clone();
    dash["job_id"] = json!("local-dash-reference");
    dash["geometry"]["panels"][0]["prompt"] = json!("--seed");
    prepare(root, &put(root, "dash.json", &dash)?)?;
    let literal = geometry_recipe(
        root,
        &put(
            root,
            "dash-brief.json",
            &json!({"job_id":"local-dash-reference","subject_cast_id":"aria","seed":13}),
        )?,
        "story2board",
    )?;
    let argv = literal["argv"].as_array().context("Missing recipe arguments")?;
    assert_eq!(
        &argv[..4],
        &json!(["python", "main.py", "--subject", "traveller aria"])
            .as_array()
            .unwrap()[..]
    );
    assert_eq!(
        argv[4].as_str().and_then(|prompt| prompt.lines().next()),
        Some("--ref_panel_prompt=--seed")
    );
    assert_eq!(
        &argv[5..10],
        &json!(["--seed","13","--output_dir","outputs/local-dash-reference","--panel_prompts"])
            .as_array()
            .unwrap()[..]
    );
    assert_eq!(argv.len(), 11);
    assert_eq!(
        argv[10].as_str().and_then(|prompt| prompt.lines().next()),
        Some("Look over one shoulder.")
    );
    r["job_id"] = json!("local-acting");
    r["geometry"]["panels"][1]["visual_checks"] = json!([
        {"kind":"expression","note":"Her pupils slide right before her head turns."},
        {"kind":"posture","note":"One shoulder rises to protect her neck."},
        {"kind":"acting_beat","note":"She turns toward the latch after hearing it click."}
    ]);
    prepare(root, &put(root, "req.json", &r)?)?;
    let local = recipe(root, "local-acting", "diffsensei")?;
    let direction = local["calls"][1]["kwargs"]["prompt"].as_str().unwrap();
    assert!(direction.contains("Her pupils slide right before her head turns."));
    assert!(direction.contains("One shoulder rises to protect her neck."));
    assert_eq!(
        local["calls"][1]["kwargs"]["prompt"]
            .as_str()
            .and_then(|prompt| prompt.lines().nth(3)),
        Some(
            "She turns toward the latch after hearing it click. traveller aria. A wool coat. Daylight. Buttoned collar."
        )
    );
    let local = geometry_recipe(
        root,
        &put(
            root,
            "brief.json",
            &json!({"job_id":"local-acting","subject_cast_id":"aria"}),
        )?,
        "story2board",
    )?;
    let prompt = local["argv"]
        .as_array()
        .and_then(|args| args.last())
        .and_then(Value::as_str)
        .context("Missing acting shot prompt")?;
    assert!(prompt.starts_with("Look over one shoulder.\nKeep the stones wet."));
    assert!(prompt.ends_with(
        "Her pupils slide right before her head turns.\nOne shoulder rises to protect her neck.\nShe turns toward the latch after hearing it click."
    ));
    Ok(())
}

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
            assert!(accepted.is_err(), "Native dimensions require explicit permission");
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
            prompt.contains("Continuity reference 1 shows panel right at pixel frame [16, 0, 26, 32]")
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
