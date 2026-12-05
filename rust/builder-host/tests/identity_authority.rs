use anyhow::{Context, Result};
use builder_host::{accept, approve_identity_override, list, prepare, provider_request, reconcile};
use serde_json::{Value, json};
use std::{
    fs,
    path::{Path, PathBuf},
};
use tempfile::tempdir;

#[test]
fn failed_reference_migration_leaves_unmanaged_directories_untouched() -> Result<()> {
    let temp = tempdir()?;
    let root = temp.path();
    assert!(builder_host::rekey_reference(root, "旅人", "traveller").is_err());
    assert_eq!(fs::read_dir(root)?.count(), 0);
    let history = root.join("references/history");
    fs::create_dir_all(history.join("revisions"))?;
    fs::write(history.join("current.json"), b"incomplete backup")?;
    assert!(builder_host::rekey_reference(root, "旅人", "traveller").is_err());
    assert!(!root.join("jobs").exists());
    assert_eq!(
        fs::read(history.join("current.json"))?,
        b"incomplete backup"
    );
    let registered = tempdir()?;
    let root = registered.path();
    let revision = lock_registry(root, &json!([]))?;
    let failure = builder_host::rekey_reference(root, "旅人", "traveller").unwrap_err();
    assert!(failure.to_string().contains("No registrations match"));
    assert!(!root.join("jobs").exists());
    assert_eq!(
        builder_store::current::<Value>(&root.join("references/history"))?.0,
        revision
    );
    Ok(())
}

fn write(root: &Path, name: &str, value: &Value) -> Result<PathBuf> {
    let path = root.join(name);
    fs::write(&path, serde_json::to_vec(value)?)?;
    Ok(path)
}

fn image(root: &Path, name: &str, tone: u8) -> Result<String> {
    let path = root.join(name);
    image::RgbImage::from_pixel(8, 12, image::Rgb([tone, 40, 70])).save(&path)?;
    builder_store::asset(root, &fs::read(path)?)
}

fn reference(role: &str, digest: &str) -> Value {
    json!({"role":role,"path":format!("assets/sha256/{digest}"),"sha256":digest})
}

fn lock(digest: &str, from: Option<&str>, until: Option<&str>) -> Value {
    json!({"character":"traveller","role":"identity","sha256":digest,"locked":true,
        "valid_from":from,"valid_until":until})
}

fn lock_registry(root: &Path, rows: &Value) -> Result<String> {
    builder_store::publish(&root.join("references/history"), rows, None)
}

fn request(id: &str, refs: Vec<Value>) -> Result<Value> {
    let mut request: Value = serde_json::from_str(include_str!(
        "../../../config/adapters/request.example.json"
    ))?;
    request["job_id"] = json!(id);
    request["page"] = json!(id);
    request["intent"] = json!("character_sheet");
    request["cast_ids"] = json!(["traveller"]);
    request["canvas"] = json!({"width":8,"height":12});
    request["capabilities"] = json!({"evidence":"Fixture host accepts ordered references",
        "reference_inputs":"supported","max_references":5});
    request["references"] = json!(refs);
    Ok(request)
}

#[test]
fn current_lock_controls_preparation_payload_and_budget_reservation() -> Result<()> {
    let dir = tempdir()?;
    let root = dir.path();
    let a = image(root, "a.png", 12)?;
    let b = image(root, "b.png", 16)?;
    let old_req = request("old", vec![reference("identity", &b)])?;
    let old_path = write(root, "old.json", &old_req)?;
    let old = prepare(root, &old_path)?;
    assert_eq!(
        prepare(root, &old_path)?["request_sha256"],
        old["request_sha256"]
    );
    assert!(old.get("identity_authority").is_none());
    let registry = lock_registry(root, &json!([lock(&a, None, None)]))?;

    assert!(provider_request(root, "old").is_err());
    let intent = json!({"request_sha256":old["request_sha256"],"state":"submission_intent"});
    assert!(reconcile(root, "old", &write(root, "intent.json", &intent)?).is_err());
    assert_eq!(list(root)?["jobs"]["old"]["attempt"], 0);
    assert!(prepare(root, &old_path).is_err());

    let invalid = request("different", vec![reference("identity", &b)])?;
    let failure = prepare(root, &write(root, "different.json", &invalid)?)
        .err()
        .context("An unlocked replacement must not supersede the authoritative identity")?;
    assert!(failure.to_string().contains("identity_reference_conflict"));

    let valid = request(
        "supported",
        vec![reference("identity", &a), reference("pose", &b)],
    )?;
    let job = prepare(root, &write(root, "supported.json", &valid)?)?;
    assert_eq!(job["identity_authority"]["registry_sha256"], registry);
    let payload = provider_request(root, "supported")?;
    let references = payload["transport"]["arguments"]["referenced_image_paths"]
        .as_array()
        .context("The checked references must reach the payload")?;
    assert_eq!(references.len(), 2);
    assert!(
        references[0]
            .as_str()
            .is_some_and(|p| p.ends_with(a.as_str()))
    );
    assert!(
        references[1]
            .as_str()
            .is_some_and(|p| p.ends_with(b.as_str()))
    );
    let invalid_role = request("pose-only", vec![reference("pose", &a)])?;
    assert!(prepare(root, &write(root, "pose-only.json", &invalid_role)?).is_err());
    Ok(())
}

#[test]
fn chronological_locks_and_operator_approval_are_scoped() -> Result<()> {
    let dir = tempdir()?;
    let root = dir.path();
    let a = image(root, "a.png", 12)?;
    let b = image(root, "b.png", 16)?;
    lock_registry(
        root,
        &json!([lock(&a, Some("1"), Some("9")), lock(&b, Some("10"), None)]),
    )?;
    let req = request("no-time", vec![reference("identity", &b)])?;
    assert!(prepare(root, &write(root, "no-time.json", &req)?).is_err());

    let mut early = request("early", vec![reference("identity", &a)])?;
    early["story_position"] = json!(9);
    prepare(root, &write(root, "early.json", &early)?)?;
    let mut late = request("late", vec![reference("identity", &b)])?;
    late["story_position"] = json!(10);
    prepare(root, &write(root, "late.json", &late)?)?;

    let mut replacement = request("replacement", vec![reference("identity", &b)])?;
    replacement["story_position"] = json!(9);
    let path = write(root, "replacement.json", &replacement)?;
    assert!(prepare(root, &path).is_err());
    let approved = approve_identity_override(
        root,
        &path,
        "owner",
        "Owner reviewed this exact alternate appearance.",
    )?;
    let prepared = prepare(root, &path)?;
    assert_eq!(prepared["request_sha256"], approved["request_sha256"]);
    assert!(provider_request(root, "replacement").is_ok());
    replacement["job_id"] = json!("other");
    assert!(prepare(root, &write(root, "other.json", &replacement)?).is_err());
    lock_registry(
        root,
        &json!([
            lock(&a, Some("1"), Some("9")),
            lock(&b, Some("10"), Some("20"))
        ]),
    )?;
    assert!(provider_request(root, "replacement").is_err());
    Ok(())
}

#[test]
fn accepted_original_preserves_the_exact_identity_parent() -> Result<()> {
    let dir = tempdir()?;
    let root = dir.path();
    let a = image(root, "a.png", 12)?;
    let atlas = image(root, "atlas.png", 16)?;
    lock_registry(root, &json!([lock(&a, None, None)]))?;
    let base = request("original-turn", vec![reference("identity", &a)])?;
    let job = prepare(root, &write(root, "original.json", &base)?)?;
    let intent = json!({"request_sha256":job["request_sha256"],"state":"submission_intent"});
    reconcile(root, "original-turn", &write(root, "intent.json", &intent)?)?;
    let receipt = json!({"request_sha256":job["request_sha256"],"attempt":1,
        "provider_id":"host","route_model_id":"host-image-tool","evidence":"host_reported",
        "original":true,"file_sha256":atlas,"width":8,"height":12,"reference_sha256":[a]});
    let accepted = accept(
        root,
        "original-turn",
        &write(root, "receipt.json", &receipt)?,
        &root.join("atlas.png"),
    )?;
    let mut variant = reference("identity", &atlas);
    variant["path"] = accepted["original"].clone();
    let child = request("from-atlas", vec![variant])?;
    prepare(root, &write(root, "derived.json", &child)?)?;
    assert!(provider_request(root, "from-atlas").is_ok());
    Ok(())
}
