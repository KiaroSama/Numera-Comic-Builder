#[path = "support/human.rs"]
mod human;
#[path = "support/story.rs"]
mod story;

use anyhow::{Context, Result};
use builder_host::{accept, prepare};
use serde_json::{Value, json};
use story::{cast, digest, put, recipe, request};
use tempfile::tempdir;

fn prompts(recipe: &Value) -> Result<(&str, Vec<&str>)> {
    let args = recipe["argv"]
        .as_array()
        .context("Missing recipe arguments")?;
    let reference = args
        .iter()
        .position(|arg| arg == "--ref_panel_prompt")
        .context("Missing reference prompt flag")?;
    let first = args[reference + 1]
        .as_str()
        .context("Missing reference prompt")?;
    let targets = args
        .iter()
        .position(|arg| arg == "--panel_prompts")
        .context("Missing target prompt flag")?;
    let bottom = args[targets + 1..]
        .iter()
        .map(|arg| arg.as_str().context("Missing target prompt"))
        .collect::<Result<Vec<_>>>()?;
    Ok((first, bottom))
}

#[test]
fn story2board_forwards_current_and_historical_constraints_to_their_own_shots() -> Result<()> {
    let temp = tempdir()?;
    let root = temp.path();
    let mut prior = request(root)?;
    let (binding, reference) = cast(root, "traveller", 100)?;
    prior["cast_ids"] = json!(["traveller"]);
    prior["cast_bindings"] = json!([binding]);
    prior["references"] = json!([reference]);
    for panel in [0, 1] {
        prior["geometry"]["panels"][panel]["subjects"] =
            json!([{"cast_id":"traveller","rect":[0.1,0.1,0.5,0.5]}]);
    }
    let old = ["Keep the gate closed.", "No dialogue lettering."];
    let new = ["Keep the gate open.", "Leave a pause without text."];
    prior["constraints"] = json!(old);
    human::confirm(root, &prior)?;
    let job = prepare(root, &put(root, "prior.json", &prior)?)?;
    let standalone = recipe(root, "courtyard-001", "story2board")?;
    let (first, rest) = prompts(&standalone)?;
    assert_eq!(rest.len(), 1);
    for prompt in std::iter::once(first).chain(rest) {
        for direction in old {
            assert_eq!(prompt.matches(direction).count(), 1);
        }
        assert!(prompt.find(old[0]) < prompt.find(old[1]));
    }
    let diff = recipe(root, "courtyard-001", "diffsensei")?;
    for call in diff["calls"]
        .as_array()
        .context("Missing DiffSensei calls")?
    {
        let prompt = call["kwargs"]["prompt"]
            .as_str()
            .context("Missing prompt")?;
        for direction in old {
            assert_eq!(prompt.matches(direction).count(), 1);
        }
    }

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
    next["job_id"] = json!("next-shot");
    next["page"] = json!("page-02");
    next["constraints"] = json!(new);
    next["references"] = json!([
        reference,
        {"role":"continuity","path":accepted["original"],"sha256":hash}
    ]);
    next["geometry"]["anchor"] = json!({"job_id":"courtyard-001","request_sha256":job["request_sha256"],"original_sha256":hash,"panel_id":"right"});
    human::confirm(root, &next)?;
    prepare(root, &put(root, "next.json", &next)?)?;
    let result = recipe(root, "next-shot", "story2board")?;
    let (anchor, targets) = prompts(&result)?;
    assert_eq!(targets.len(), 2);
    for direction in old {
        assert_eq!(anchor.matches(direction).count(), 1);
        assert!(targets.iter().all(|prompt| !prompt.contains(direction)));
    }
    for direction in new {
        assert!(!anchor.contains(direction));
        assert!(
            targets
                .iter()
                .all(|prompt| prompt.matches(direction).count() == 1)
        );
    }
    assert_eq!(result["continuity_anchor"]["condition"], "text");

    // Empty constraints must not introduce text or mutate the stored source shot.
    next["job_id"] = json!("no-constraints");
    next["page"] = json!("page-03");
    next["constraints"] = json!([]);
    next["geometry"]
        .as_object_mut()
        .context("Missing geometry")?
        .remove("anchor");
    next["references"] = prior["references"].clone();
    human::confirm(root, &next)?;
    prepare(root, &put(root, "empty.json", &next)?)?;
    let empty = recipe(root, "no-constraints", "story2board")?;
    let (first, rest) = prompts(&empty)?;
    assert!(first.starts_with("Walk in the rain."));
    assert!(rest[0].starts_with("Look over one shoulder."));
    for line in old.into_iter().chain(new) {
        assert!(!first.contains(line));
        assert!(!rest[0].contains(line));
    }
    Ok(())
}
