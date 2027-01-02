#[path = "support/human.rs"]
mod human;
#[path = "support/story.rs"]
mod story;
use anyhow::{Context, Result};
use builder_host::{accept, prepare, provider_request};
use serde_json::{Value, json};
use std::fs;
use story::{cast, digest, put, recipe, request};
use tempfile::tempdir;

#[test]
fn local_art_only_recipes_keep_reserves_unlettered() -> Result<()> {
    let temp = tempdir()?;
    let root = temp.path();
    let mut req = request(root)?;
    let (binding, reference) = cast(root, "traveller", 100)?;
    req["cast_bindings"] = json!([binding]);
    req["cast_ids"] = json!(["traveller"]);
    req["references"] = json!([reference]);
    for panel in [0, 1] {
        req["geometry"]["panels"][panel]["subjects"] =
            json!([{"cast_id":"traveller","rect":[0.1,0.1,0.5,0.5]}]);
    }
    human::confirm(root, &req)?;
    prepare(root, &put(root, "legacy.json", &req)?)?;
    let legacy = recipe(root, "courtyard-001", "diffsensei")?;
    // Legacy local balloon conditioning stays in latent-aligned coordinates.
    assert_eq!(
        legacy["calls"][0]["kwargs"]["dialog_bbox"],
        json!([[0.0, 0.0, 0.40625, 0.25]])
    );

    req["job_id"] = json!("art-only-local");
    req["geometry"]["art_only"] = json!(true);
    prepare(root, &put(root, "art-only.json", &req)?)?;
    let diff = recipe(root, "art-only-local", "diffsensei")?;
    let storyboard = recipe(root, "art-only-local", "story2board")?;
    for call in diff["calls"].as_array().context("Missing local calls")? {
        assert_eq!(call["kwargs"]["dialog_bbox"], json!([]));
        assert_eq!(call["kwargs"]["ip_bbox"].as_array().map(Vec::len), Some(1));
        let prompt = call["kwargs"]["prompt"]
            .as_str()
            .context("Missing prompt")?;
        assert!(prompt.contains("without speech or thought balloon outlines"));
    }
    assert!(
        diff["calls"][0]["kwargs"]["prompt"]
            .as_str()
            .context("Missing first prompt")?
            .contains("Reserve [0.0, 0.0, 0.5, 0.25] for later lettering.")
    );
    let argv = storyboard["argv"]
        .as_array()
        .context("Missing Story2Board argv")?;
    let ref_flag = argv
        .iter()
        .position(|arg| arg == "--ref_panel_prompt")
        .context("Missing reference flag")?;
    let panel_flag = argv
        .iter()
        .position(|arg| arg == "--panel_prompts")
        .context("Missing panel flag")?;
    let reference_prompt = argv[ref_flag + 1]
        .as_str()
        .context("Missing reference prompt")?;
    let panel_prompt = argv[panel_flag + 1]
        .as_str()
        .context("Missing target prompt")?;
    assert!(reference_prompt.contains("Reserve [0.0, 0.0, 0.5, 0.25] for later lettering."));
    for prompt in [reference_prompt, panel_prompt] {
        assert!(prompt.contains("without speech or thought balloon outlines"));
    }
    for output in [diff, storyboard] {
        assert_eq!(output["lettering_condition"], "text_only_reserves");
    }
    Ok(())
}

#[test]
fn recipe_locks_contract_and_recipe_directions_contract() -> Result<()> {
    let temp = tempdir()?;
    let root = temp.path();
    let mut req = request(root)?;
    let (binding, reference) = cast(root, "traveller", 100)?;
    req["cast_bindings"] = json!([binding]);
    req["cast_ids"] = json!(["traveller"]);
    req["references"] = json!([reference]);
    for panel in [0, 1] {
        req["geometry"]["panels"][panel]["subjects"] =
            json!([{"cast_id":"traveller","rect":[0.1,0.1,0.5,0.5]}]);
    }
    let kinds = [
        "identity",
        "expression",
        "posture",
        "prop_state",
        "reflection",
        "art_effect",
        "acting_beat",
    ];
    req["geometry"]["panels"][0]["visual_checks"] = Value::Array(
        kinds
            .iter()
            .enumerate()
            .map(|(index, kind)| json!({"kind":kind,"note":format!("Fixture direction {index}.")}))
            .collect(),
    );
    human::confirm(root, &req)?;
    let ledger = root.join("jobs/host/ledger.json");
    let before = fs::read(&ledger)?;
    for rect in [
        [0.5, 0.5, f64::EPSILON / 8.0, 0.25],
        [0.5, 0.5, 0.25, f64::EPSILON / 8.0],
        [1.0, 0.0, f64::EPSILON, 0.25],
        [0.0, 1.0, 0.25, f64::EPSILON],
    ] {
        for subject in [true, false] {
            let mut invalid = req.clone();
            if subject {
                invalid["geometry"]["panels"][0]["subjects"][0]["rect"] = json!(rect);
            } else {
                invalid["geometry"]["panels"][0]["dialogue"][0] = json!(rect);
            }
            let error = prepare(root, &put(root, "invalid-geometry.json", &invalid)?)
                .err()
                .context("A collapsed panel-local box was accepted")?;
            assert!(format!("{error:#}").contains("positive extent after rounding and clipping"));
            assert_eq!(fs::read(&ledger)?, before);
        }
    }
    // Keep representable narrow boxes and the one-epsilon right/bottom tolerance.
    let mut valid = req.clone();
    valid["job_id"] = json!("valid-geometry");
    valid["page"] = json!("page-geometry");
    valid["geometry"]["panels"][0]["subjects"][0]["rect"] =
        json!([0.5, 0.5, f64::EPSILON / 2.0, 0.25]);
    valid["geometry"]["panels"][0]["dialogue"][0] = json!([
        1.0 - f64::EPSILON,
        1.0 - f64::EPSILON,
        2.0 * f64::EPSILON,
        2.0 * f64::EPSILON
    ]);
    prepare(root, &put(root, "valid-geometry.json", &valid)?)?;
    prepare(root, &put(root, "directions.json", &req)?)?;
    let diff = recipe(root, "courtyard-001", "diffsensei")?;
    let storyboard = recipe(root, "courtyard-001", "story2board")?;
    for (index, _) in kinds.iter().enumerate() {
        let note = format!("Fixture direction {index}.");
        let prompt = diff["calls"][0]["kwargs"]["prompt"]
            .as_str()
            .context("Missing DiffSensei prompt")?;
        assert_eq!(prompt.matches(&note).count(), 1);
        let argv = storyboard["argv"]
            .as_array()
            .context("Missing Story2Board arguments")?;
        let count = argv
            .iter()
            .filter_map(Value::as_str)
            .map(|arg| arg.matches(&note).count())
            .sum::<usize>();
        assert_eq!(count, 1);
    }
    assert_eq!(
        diff["visual_directions"]["forwarded"]
            .as_array()
            .map(Vec::len),
        Some(kinds.len())
    );
    assert_eq!(
        storyboard["visual_directions"]["forwarded"],
        diff["visual_directions"]["forwarded"]
    );
    let png = root.join("new-lock.png");
    image::GrayImage::new(3, 3).save(&png)?;
    let lock = builder_store::asset(root, &fs::read(&png)?)?;
    builder_store::publish(
        &root.join("references/history"),
        &json!([{"character":"traveller","role":"identity","sha256":lock,"locked":true,"valid_from":null,"valid_until":null}]),
        None,
    )?;
    let ledger = root.join("jobs/host/ledger.json");
    let before = fs::read(&ledger)?;
    for dialect in ["diffsensei", "story2board"] {
        assert!(recipe(root, "courtyard-001", dialect).is_err());
    }
    assert!(provider_request(root, "courtyard-001").is_err());
    assert_eq!(fs::read(ledger)?, before);
    Ok(())
}

#[test]
fn anchor_eligibility_contract() -> Result<()> {
    let temp = tempdir()?;
    let root = temp.path();
    let mut prior = request(root)?;
    let (old_cast, old_reference) = cast(root, "traveller", 100)?;
    let (new_cast, new_reference) = cast(root, "companion", 120)?;
    prior["cast_ids"] = json!(["traveller"]);
    prior["cast_bindings"] = json!([old_cast]);
    prior["references"] = json!([old_reference]);
    for panel in [0, 1] {
        prior["geometry"]["panels"][panel]["subjects"] =
            json!([{"cast_id":"traveller","rect":[0.1,0.1,0.5,0.5]}]);
    }
    let packet = human::confirm(root, &prior)?;
    let job = prepare(root, &put(root, "prior.json", &prior)?)?;
    let img = root.join("art.png");
    image::GrayImage::new(21, 16).save(&img)?;
    let hash = digest(&img)?;
    let receipt = json!({"request_sha256":job["request_sha256"],"attempt":0,"provider_id":"host","route_model_id":"host-image-tool","evidence":"manual_import","original":true,"file_sha256":hash,"width":21,"height":16,"reference_sha256":[old_reference["sha256"]]});
    let accepted = accept(
        root,
        "courtyard-001",
        &put(root, "receipt.json", &receipt)?,
        &img,
    )?;
    let mut next = prior.clone();
    next["job_id"] = json!("companion-shot");
    next["page"] = json!("page-02");
    next["cast_ids"] = json!(["companion"]);
    next["cast_bindings"] = json!([new_cast]);
    next["references"] =
        json!([new_reference,{"role":"continuity","path":accepted["original"],"sha256":hash}]);
    next["geometry"]["anchor"] = json!({"job_id":"courtyard-001","request_sha256":job["request_sha256"],"original_sha256":hash,"panel_id":"right"});
    for panel in [0, 1] {
        next["geometry"]["panels"][panel]["subjects"] =
            json!([{"cast_id":"companion","rect":[0.1,0.1,0.5,0.5]}]);
    }
    human::confirm(root, &next)?;
    prepare(root, &put(root, "next.json", &next)?)?;
    assert!(provider_request(root, "companion-shot").is_ok());
    let withdrawn = json!({"project_id":prior["project_id"],"source_sha256":prior["source_sha256"],"cast_ids":prior["cast_ids"],"packet_sha256":packet["packet_sha256"],"human_id":"synthetic-human-reader","decision":"reject","evidence":"Withdrawn earlier cast approval."});
    builder_host::human_approve(root, &put(root, "withdrawn.json", &withdrawn)?)?;
    let rejected = provider_request(root, "companion-shot")
        .err()
        .context("Withdrawn anchor still accepted")?;
    assert!(format!("{rejected:#}").contains("Continuity anchor cast permission changed"));
    Ok(())
}

#[test]
fn observation_placement_preserves_same_aspect_native_page_frame() -> Result<()> {
    for (width, height, warning) in [(21, 16, 2), (42, 32, 2), (42, 24, 1)] {
        let temp = tempdir()?;
        let root = temp.path();
        let mut base = request(root)?;
        human::confirm(root, &base)?;
        base["canvas"]["accept_native_dimensions"] = json!(true);
        base["geometry"]["panels"][0]["visual_checks"] = json!([
            {"kind":"acting_beat","note":"Check the lower-right area of this panel."},
            {"kind":"acting_beat","note":"Check the location relative to the adjoining panel."},
            {"kind":"acting_beat","note":"Check the explicitly observed placement."}
        ]);
        let job = prepare(root, &put(root, "request.json", &base)?)?;
        let picture = root.join("synthetic-art.png");
        image::GrayImage::new(width, height).save(&picture)?;
        let hash = digest(&picture)?;
        let receipt = json!({"request_sha256":job["request_sha256"],"attempt":0,"provider_id":"host","route_model_id":"host-image-tool","evidence":"manual_import","original":true,"file_sha256":hash,"width":width,"height":height,"reference_sha256":[]});
        let accepted = accept(
            root,
            "courtyard-001",
            &put(root, "receipt.json", &receipt)?,
            &picture,
        )?;
        assert_eq!(accepted["receipt"]["width"], width);
        assert_eq!(accepted["receipt"]["height"], height);
        let review = json!({
            "request_sha256":job["request_sha256"],"original_sha256":hash,"reviewer_id":"reader",
            "observations":[
                {"panel_id":"right","check":1,"region":[0.7,0.7,0.1,0.1],"passed":true,"note":"Synthetic region in the lower right."},
                {"panel_id":"right","check":2,"region":[0.25,0.2,0.08,0.1],"passed":true,"note":"Synthetic region toward the left."},
                {"panel_id":"right","check":3,"region":[0.25,0.2,0.08,0.1],"observed_frame":[0.0,0.0,0.5,1.0],"passed":true,"note":"Explicitly recorded alternative panel frame."}
            ]
        });
        let review_path = put(root, "review.json", &review)?;
        let result = builder_host::art_review(root, "courtyard-001", &review_path)?;
        assert_eq!(result["warnings"].as_array().map(Vec::len), Some(1));
        assert_eq!(result["warnings"][0]["code"], "observation_outside_panel");
        assert_eq!(result["warnings"][0]["panel_id"], "right");
        assert_eq!(result["warnings"][0]["check"], warning);
        assert_eq!(
            result,
            builder_host::art_review(root, "courtyard-001", &review_path)?
        );
    }
    Ok(())
}

#[test]
fn observation_placement_contract() -> Result<()> {
    for use_observed_frame in [false, true] {
        let temp = tempdir()?;
        let root = temp.path();
        let mut base = request(root)?;
        human::confirm(root, &base)?;
        base["canvas"]["accept_native_dimensions"] = json!(true);
        base["geometry"]["panels"][0]["visual_checks"] =
            json!([{ "kind":"acting_beat", "note":"Hands tighten on the rail." }]);
        let spec = json!({"base":base,"fit":"cover","panels":[
            {"id":"right","rect":[8,0,13,16],"crop":[2,0,13,16],"prompt":"Walk in the rain."},
            {"id":"left","rect":[0,0,8,16],"crop":[0,0,8,16],"prompt":"Look over one shoulder."}]});
        let plan = builder_host::page_prepare(root, &put(root, "page.json", &spec)?)?;
        let job = plan["parts"][0]["job_id"]
            .as_str()
            .context("Missing panel job")?;
        let request_sha = &plan["parts"][0]["request_sha256"];
        let picture = root.join("return.png");
        image::GrayImage::new(15, 16).save(&picture)?;
        let hash = digest(&picture)?;
        let receipt = json!({"request_sha256":request_sha,"attempt":0,"provider_id":"host","route_model_id":"host-image-tool","evidence":"manual_import","original":true,"file_sha256":hash,"width":15,"height":16,"reference_sha256":[]});
        accept(root, job, &put(root, "receipt.json", &receipt)?, &picture)?;
        let mut review = json!({"request_sha256":request_sha,"original_sha256":hash,"reviewer_id":"reader","observations":[{"panel_id":"right","check":1,"region":[0.0,0.1,0.1,0.2],"passed":true,"note":"The intended frame was checked against the actual original."}]});
        if use_observed_frame {
            review["observations"][0]["observed_frame"] = json!([0.0, 0.0, 0.5, 1.0]);
        }
        let ledger = root.join("jobs/host/ledger.json");
        let before = fs::read(&ledger)?;
        for rect in [
            [0.25, 0.2, f64::EPSILON / 16.0, 0.25],
            [0.25, 0.2, 0.25, f64::EPSILON / 16.0],
            [1.0, 0.2, f64::EPSILON, 0.25],
            [0.25, 1.0, 0.25, f64::EPSILON],
        ] {
            for (field, expected) in [
                ("region", "Invalid art observation region"),
                ("observed_frame", "Invalid observed panel frame"),
            ] {
                let mut invalid = review.clone();
                invalid["observations"][0][field] = json!(rect);
                let error = builder_host::art_review(
                    root,
                    job,
                    &put(root, "invalid-review.json", &invalid)?,
                )
                .err()
                .context("Collapsed review evidence was accepted")?;
                assert!(format!("{error:#}").contains(expected));
                assert!(
                    format!("{error:#}").contains("positive extent after rounding and clipping")
                );
                assert_eq!(fs::read(&ledger)?, before);
            }
        }
        let result = builder_host::art_review(root, job, &put(root, "review.json", &review)?)?;
        assert_eq!(
            result["warnings"].as_array().map(Vec::len),
            Some(if use_observed_frame { 0 } else { 1 })
        );
    }
    Ok(())
}

#[test]
fn story2board_forwards_each_shots_bound_appearance() -> Result<()> {
    let temp = tempdir()?;
    let root = temp.path();
    let mut req = request(root)?;
    let (binding, reference) = cast(root, "traveller", 100)?;
    req["cast_bindings"] = json!([binding]);
    req["cast_ids"] = json!(["traveller"]);
    req["references"] = json!([reference]);
    for panel in [0, 1] {
        req["geometry"]["panels"][panel]["subjects"] =
            json!([{"cast_id":"traveller","rect":[0.1,0.1,0.5,0.5]}]);
    }
    human::confirm(root, &req)?;
    prepare(root, &put(root, "appearance.json", &req)?)?;
    let result = recipe(root, "courtyard-001", "story2board")?;
    let argv = result["argv"]
        .as_array()
        .context("Missing recipe arguments")?;
    let ref_index = argv
        .iter()
        .position(|a| a == "--ref_panel_prompt")
        .context("Missing reference prompt option")?
        + 1;
    let panel_index = argv
        .iter()
        .position(|a| a == "--panel_prompts")
        .context("Missing target prompts option")?
        + 1;
    for index in [ref_index, panel_index] {
        let prompt = argv[index].as_str().context("Missing shot prompt")?;
        for detail in [
            "traveller traveller",
            "A wool coat",
            "Daylight",
            "Buttoned collar",
        ] {
            assert!(prompt.contains(detail), "Shot lost {detail}: {prompt}");
        }
    }
    assert_eq!(result["identity_condition"], "text_only");
    Ok(())
}

#[test]
fn story2board_keeps_historical_anchor_appearance_separate() -> Result<()> {
    let temp = tempdir()?;
    let root = temp.path();
    let mut prior = request(root)?;
    let states = json!([
        {"state_id":"day","costume":"A wool coat","lighting":"Daylight","continuity":"Buttoned collar"},
        {"state_id":"night","costume":"A linen shirt","lighting":"Lantern glow","continuity":"Open collar"}
    ]);
    let (binding, reference) = story::cast_with_states(root, "traveller", 100, states)?;
    prior["cast_ids"] = json!(["traveller"]);
    prior["cast_bindings"] = json!([binding]);
    prior["references"] = json!([reference]);
    for panel in [0, 1] {
        prior["geometry"]["panels"][panel]["subjects"] =
            json!([{"cast_id":"traveller","rect":[0.1,0.1,0.5,0.5]}]);
    }
    // The sheet defines two appearance states, so the approval packet selects both explicitly.
    let scope = put(
        root,
        "scope-states.json",
        &json!({
            "project_id": prior["project_id"],
            "source_sha256": prior["source_sha256"],
            "cast_ids": prior["cast_ids"],
            "state_ids": {"traveller": ["day", "night"]}
        }),
    )?;
    let packet = builder_host::approval_packet(root, &scope)?;
    let approval = put(
        root,
        "human-states.json",
        &json!({
            "project_id": prior["project_id"],
            "source_sha256": prior["source_sha256"],
            "cast_ids": prior["cast_ids"],
            "state_ids": {"traveller": ["day", "night"]},
            "packet_sha256": packet["packet_sha256"],
            "human_id": "synthetic-human-reader",
            "decision": "approve",
            "evidence": "Synthetic integration fixture explicitly approves both day and night states."
        }),
    )?;
    builder_host::human_approve(root, &approval)?;
    let job = prepare(root, &put(root, "prior.json", &prior)?)?;
    let img = root.join("anchor.png");
    image::GrayImage::new(21, 16).save(&img)?;
    let hash = digest(&img)?;
    let receipt = json!({"request_sha256":job["request_sha256"],"attempt":0,"provider_id":"host","route_model_id":"host-image-tool","evidence":"manual_import","original":true,"file_sha256":hash,"width":21,"height":16,"reference_sha256":[reference["sha256"]]});
    let accepted = accept(
        root,
        "courtyard-001",
        &put(root, "receipt.json", &receipt)?,
        &img,
    )?;
    let mut next = prior.clone();
    next["job_id"] = json!("night-shot");
    next["page"] = json!("page-02");
    next["cast_bindings"][0]["state_id"] = json!("night");
    next["references"] = json!([
        reference,
        {"role":"continuity","path":accepted["original"],"sha256":hash}
    ]);
    next["geometry"]["anchor"] = json!({"job_id":"courtyard-001","request_sha256":job["request_sha256"],"original_sha256":hash,"panel_id":"right"});
    prepare(root, &put(root, "next.json", &next)?)?;
    let result = recipe(root, "night-shot", "story2board")?;
    let argv = result["argv"]
        .as_array()
        .context("Missing recipe arguments")?;
    let ref_index = argv
        .iter()
        .position(|a| a == "--ref_panel_prompt")
        .context("Missing reference prompt option")?
        + 1;
    let panel_index = argv
        .iter()
        .position(|a| a == "--panel_prompts")
        .context("Missing target prompts option")?
        + 1;
    let anchor = argv[ref_index].as_str().context("Missing anchor prompt")?;
    assert!(anchor.contains("A wool coat") && !anchor.contains("A linen shirt"));
    for arg in &argv[panel_index..] {
        let prompt = arg.as_str().context("Missing target prompt")?;
        assert!(prompt.contains("A linen shirt") && !prompt.contains("A wool coat"));
        assert!(prompt.contains("Lantern glow") && prompt.contains("Open collar"));
    }
    assert_eq!(result["continuity_anchor"]["condition"], "text");
    Ok(())
}
