use anyhow::{Context, Result};
use base64::{Engine, engine::general_purpose::STANDARD};
use builder_host::{accept, budget_status, list, prepare, provider_request, reconcile};
use serde_json::{Value, json};
use sha2::{Digest, Sha256};
use std::{fs, path::Path};

fn request(root: &Path, id: &str, revision: u32) -> Result<Value> {
    let mut request: Value = serde_json::from_str(include_str!(
        "../../../config/adapters/request.example.json"
    ))?;
    request["job_id"] = json!(id);
    request["revision"] = json!(revision);
    request["budget"]["max_attempts"] = json!(3);
    let path = root.join("request.json");
    fs::write(&path, serde_json::to_vec(&request)?)?;
    prepare(root, &path)
}

fn observe(
    root: &Path,
    job: &Value,
    state: &str,
    attempt: Option<u32>,
    handle: Option<&str>,
) -> Result<Value> {
    let mut observation = json!({"state":state,"request_sha256":job["request_sha256"]});
    if let Some(attempt) = attempt {
        observation["attempt"] = json!(attempt);
    }
    if let Some(handle) = handle {
        observation["handle"] = json!(handle);
    }
    let path = root.join("observation.json");
    fs::write(&path, serde_json::to_vec(&observation)?)?;
    reconcile(
        root,
        job["request"]["job_id"].as_str().context("Job id")?,
        &path,
    )
}

fn returned(root: &Path, job: &Value, attempt: u32) -> Result<Value> {
    let path = root.join("original.png");
    image::GrayImage::new(8, 8).save(&path)?;
    let hash = hex::encode(Sha256::digest(fs::read(&path)?));
    let receipt = root.join("result.json");
    fs::write(
        &receipt,
        serde_json::to_vec(&json!({
            "request_sha256":job["request_sha256"], "attempt":attempt, "provider_id":"host",
            "route_model_id":"host-image-tool", "evidence":"host_reported", "original":true,
            "file_sha256":hash, "width":8, "height":8, "cost_usd":0.25
        }))?,
    )?;
    accept(
        root,
        job["request"]["job_id"].as_str().context("Job id")?,
        &receipt,
        &path,
    )
}

#[test]
fn late_observations_cannot_change_a_retry_or_reserve_it_twice() -> Result<()> {
    let dir = tempfile::tempdir()?;
    let root = dir.path();
    let job = request(root, "drawing", 1)?;
    observe(root, &job, "submission_intent", None, None)?;
    observe(root, &job, "submitted", None, Some("first"))?;
    observe(root, &job, "failed", None, None)?;
    assert!(observe(root, &job, "submission_intent", None, None).is_err());
    assert!(observe(root, &job, "submission_intent", Some(1), None).is_err());
    let second = observe(root, &job, "submission_intent", Some(2), None)?;
    assert_eq!(second["attempt"], 2);
    assert_eq!(
        observe(root, &job, "submission_intent", Some(2), None)?,
        second
    );
    assert!(observe(root, &job, "submitted", Some(1), Some("first")).is_err());
    observe(root, &job, "running", Some(2), Some("second"))?;
    assert!(observe(root, &job, "failed", None, None).is_err());
    assert!(observe(root, &job, "failed", Some(1), None).is_err());
    assert!(observe(root, &job, "failed", Some(2), Some("first")).is_err());
    assert_eq!(list(root)?["jobs"]["drawing"]["state"], "running");
    assert_eq!(budget_status(root)?["usage"]["active_attempts"], 1);
    returned(root, &job, 2)?;
    assert_eq!(budget_status(root)?["usage"]["attempts"], 2);
    Ok(())
}

#[test]
fn a_late_original_settles_only_the_already_submitted_revision() -> Result<()> {
    let dir = tempfile::tempdir()?;
    let root = dir.path();
    let old = request(root, "first-drawing", 1)?;
    observe(root, &old, "submission_intent", None, None)?;
    observe(root, &old, "unknown_outcome", None, Some("first"))?;
    let next = request(root, "replacement", 2)?;
    assert!(observe(root, &next, "submission_intent", None, None).is_err());
    assert!(returned(root, &old, 2).is_err());
    assert_eq!(budget_status(root)?["usage"]["unresolved_attempts"], 1);
    let late = returned(root, &old, 1)?;
    assert_eq!(late["status"], "superseded");
    assert_eq!(returned(root, &old, 1)?, late);
    assert!(provider_request(root, "first-drawing").is_err());
    let stale = root.join("first-request.json");
    fs::write(&stale, serde_json::to_vec(&old["request"])?)?;
    assert!(format!("{:#}", prepare(root, &stale).unwrap_err()).contains("superseded"));
    let usage = budget_status(root)?["usage"].clone();
    assert_eq!(usage["unresolved_attempts"], 0);
    assert_eq!(usage["committed_cost_usd"], 0.25);
    assert_eq!(list(root)?["jobs"]["first-drawing"]["state"], "superseded");
    assert_eq!(
        observe(root, &next, "submission_intent", None, None)?["attempt"],
        1
    );
    Ok(())
}

fn legacy_ledger(root: &Path) -> Result<Vec<u8>> {
    let path = root.join("jobs/host/ledger.json");
    let mut ledger: Value = serde_json::from_slice(&fs::read(&path)?)?;
    ledger["jobs"]["drawing"]["updated_unix_s"] = json!(1);
    let bytes = serde_json::to_vec(&ledger)?;
    fs::write(path, &bytes)?;
    Ok(bytes)
}

#[test]
fn replays_preserve_the_book_review_dependency_and_the_original_handle() -> Result<()> {
    let dir = tempfile::tempdir()?;
    let root = dir.path();
    let job = request(root, "drawing", 1)?;
    observe(root, &job, "submission_intent", None, None)?;
    observe(root, &job, "running", None, Some("first"))?;
    let path = root.join("jobs/host/ledger.json");
    let running = legacy_ledger(root)?;
    assert_eq!(
        prepare(root, &root.join("request.json"))?["handle"],
        "first"
    );
    assert_eq!(fs::read(&path)?, running);
    assert_eq!(
        observe(root, &job, "running", None, None)?["handle"],
        "first"
    );
    assert_eq!(fs::read(&path)?, running);
    let result = returned(root, &job, 1)?;
    let completed = legacy_ledger(root)?;
    assert_eq!(prepare(root, &root.join("request.json"))?["result"], result);
    assert_eq!(returned(root, &job, 1)?, result);
    assert_eq!(fs::read(path)?, completed);
    Ok(())
}

#[test]
fn a_completed_historical_prompt_can_replay_while_a_new_attempt_must_fit() -> Result<()> {
    let dir = tempfile::tempdir()?;
    let root = dir.path();
    let jobs = root.join("jobs/host");
    fs::create_dir_all(&jobs)?;
    // The released 17e405a CLI wrote this ledger. Expand its two identical prompts
    // to restore the saved request hashes and the exact bytes of its completed receipt.
    let saved = include_str!("fixtures/pre-limit-host-ledger.json")
        .replace("\r\n", "\n")
        .replace("<63995 repeated letters a>", &"a".repeat(63_995));
    assert_eq!(
        hex::encode(Sha256::digest(saved.as_bytes())),
        "4e5b3939ebbad337930b43d91d87921329c6e25c9abae03d8ca2ec8406d9362c"
    );
    let path = jobs.join("ledger.json");
    fs::write(&path, &saved)?;
    let art = root.join("plate.png");
    fs::write(
        &art,
        STANDARD.decode(concat!(
            "iVBORw0KGgoAAAANSUhEUgAAAFoAAAAeCAIAAAAjA54vAAAASUlEQVR4nO3QMQ0AMAwE",
            "sVAoyYILym6B0M9g6QCcXOe2poofrAoHDhw4cODAgQMHjnw4cODAgQMHDhw4cOTDgQMH",
            "Dhw4cOD41QOMzuiy/KReygAAAABJRU5ErkJggg=="
        ))?,
    )?;
    let archive: Value = serde_json::from_str(&saved)?;
    let completed = &archive["jobs"]["direct-limit"];
    assert_eq!(completed["state"], "succeeded");
    let original = root.join(
        completed["result"]["original"]
            .as_str()
            .context("Missing original")?,
    );
    fs::create_dir_all(original.parent().context("Missing original directory")?)?;
    fs::copy(&art, &original)?;
    let file = root.join("request.json");
    fs::write(&file, serde_json::to_vec(&completed["request"])?)?;
    assert_eq!(prepare(root, &file)?, *completed);
    let receipt = root.join("receipt.json");
    fs::write(
        &receipt,
        serde_json::to_vec(&completed["result"]["receipt"])?,
    )?;
    assert_eq!(
        accept(root, "direct-limit", &receipt, &art)?,
        completed["result"]
    );
    assert_eq!(fs::read(&original)?, fs::read(&art)?);

    let mut fresh = completed["request"].clone();
    fresh["job_id"] = json!("fresh-limit");
    fs::write(&file, serde_json::to_vec(&fresh)?)?;
    let error = prepare(root, &file).unwrap_err();
    assert!(format!("{error:#}").contains("64000 UTF-8 bytes"));
    let pending = &archive["jobs"]["unsent-limit"];
    assert_eq!(pending["state"], "prepared");
    let error = observe(root, pending, "submission_intent", Some(1), None).unwrap_err();
    assert!(format!("{error:#}").contains("64000 UTF-8 bytes"));
    assert_eq!(fs::read(&path)?, saved.as_bytes());

    let mut revision = pending["request"].clone();
    revision["job_id"] = json!("revision-two");
    revision["revision"] = json!(2);
    revision["prompt"] = json!("Draw the courtyard.");
    fs::write(&file, serde_json::to_vec(&revision)?)?;
    let current = prepare(root, &file)?;
    let mut ledger: Value = serde_json::from_slice(&fs::read(&path)?)?;
    fs::write(&file, serde_json::to_vec(&pending["request"])?)?;
    for (state, attempts) in [("prepared", 0), ("failed", 1)] {
        ledger["jobs"]["unsent-limit"]["state"] = json!(state);
        ledger["jobs"]["unsent-limit"]["attempt"] = json!(attempts);
        let prior = serde_json::to_vec(&ledger)?;
        fs::write(&path, &prior)?;
        let replay = prepare(root, &file).unwrap_err();
        let retry =
            observe(root, pending, "submission_intent", Some(attempts + 1), None).unwrap_err();
        for error in [replay, retry] {
            assert!(format!("{error:#}").contains("superseded"));
        }
        assert_eq!(fs::read(&path)?, prior);
        assert_eq!(fs::read(&original)?, fs::read(&art)?);
    }
    assert_eq!(
        observe(root, &current, "submission_intent", Some(1), None)?["attempt"],
        1
    );
    Ok(())
}
