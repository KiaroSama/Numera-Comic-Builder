use anyhow::{Context, Result};
use builder_host::{accept, budget_status, configure_budget, list, prepare, reconcile};
use serde_json::{Value, json};
use sha2::{Digest, Sha256};
use std::{fs, path::Path, sync::Barrier, thread};
use tempfile::tempdir;

struct Job {
    id: String,
    hash: String,
}

fn make(root: &Path, id: &str, book: &str, chapter: &str, budget: &Value) -> Result<Job> {
    scoped(root, id, book, chapter, (id, None), budget)
}

fn scoped(
    root: &Path,
    id: &str,
    book: &str,
    chapter: &str,
    target: (&str, Option<&str>),
    budget: &Value,
) -> Result<Job> {
    let mut req: Value = serde_json::from_str(include_str!(
        "../../../config/adapters/request.example.json"
    ))?;
    req["job_id"] = json!(id);
    req["page"] = json!(target.0);
    req["panel"] = json!(target.1);
    req["project_id"] = json!(book);
    req["chapter"] = json!(chapter);
    req["budget"] = budget.clone();
    let input = root.join(format!("{id}-request.json"));
    fs::write(&input, serde_json::to_vec(&req)?)?;
    let stored = prepare(root, &input)?;
    Ok(Job {
        id: id.to_owned(),
        hash: stored["request_sha256"]
            .as_str()
            .expect("request digest")
            .to_owned(),
    })
}

fn observe(root: &Path, job: &Job, state: &str) -> Result<Value> {
    let input = root.join(format!("{}-{state}.json", job.id));
    fs::write(
        &input,
        serde_json::to_vec(&json!({"request_sha256":job.hash, "state":state}))?,
    )?;
    reconcile(root, &job.id, &input)
}

fn reserve_at_once(root: &Path, jobs: &[Job]) -> usize {
    let start = Barrier::new(jobs.len());
    thread::scope(|scope| {
        let handles: Vec<_> = jobs
            .iter()
            .map(|job| {
                scope.spawn(|| {
                    start.wait();
                    observe(root, job, "submission_intent").is_ok()
                })
            })
            .collect();
        handles
            .into_iter()
            .map(|h| h.join().expect("reservation worker finished"))
            .filter(|admitted| *admitted)
            .count()
    })
}

fn policy(root: &Path, book: &str, expected_revision: u64, budget: &Value) -> Result<Value> {
    let input = root.join("budget-policy.json");
    fs::write(
        &input,
        serde_json::to_vec(
            &json!({"project_id":book,"expected_revision":expected_revision,
            "owner_id":"fixture-owner","reason":"Owner selected the fixture limits.",
            "chapter_ids":["one","two"],"budget":budget}),
        )?,
    )?;
    configure_budget(root, &input)
}

#[test]
fn manual_settlement_contract() -> Result<()> {
    let temp = tempfile::tempdir()?;
    let root = temp.path();
    let budget =
        json!({"book_images":4,"chapter_images":4,"max_cost_usd":0.30,"max_image_cost_usd":0.10});
    let active = make(root, "active", "book", "one", &budget)?;
    let art = root.join("picture.png");
    image::GrayImage::new(2, 3).save(&art)?;
    let digest = hex::encode(Sha256::digest(fs::read(&art)?));
    let mut receipt = json!({"request_sha256":active.hash,"attempt":1,"provider_id":"host","route_model_id":"host-image-tool","evidence":"manual_import","original":true,"file_sha256":digest,"width":2,"height":3,"reference_sha256":[],"cost_usd":0.0});
    let path = root.join("receipt.json");
    for state in [
        "submission_intent",
        "submitted",
        "running",
        "unknown_outcome",
        "cancel_requested",
    ] {
        observe(root, &active, state)?;
        let before = budget_status(root)?;
        let jobs = list(root)?;
        fs::write(&path, serde_json::to_vec(&receipt)?)?;
        assert!(accept(root, &active.id, &path, &art).is_err());
        assert_eq!(budget_status(root)?, before);
        assert_eq!(list(root)?, jobs);
    }
    receipt["evidence"] = json!("host_reported");
    receipt["cost_usd"] = json!(0.10);
    fs::write(&path, serde_json::to_vec(&receipt)?)?;
    let original = accept(root, &active.id, &path, &art)?;
    assert_eq!(accept(root, &active.id, &path, &art)?, original);
    assert_eq!(budget_status(root)?["usage"]["committed_cost_usd"], 0.10);
    Ok(())
}

#[test]
fn quota_book_identity_spoof_cannot_reset_an_existing_book() -> Result<()> {
    let d = tempdir()?;
    let root = d.path();
    let initial = json!({"book_images":1,"chapter_images":1});
    let first = make(root, "first", "book", "one", &initial)?;
    observe(root, &first, "submission_intent")?;
    observe(root, &first, "failed")?;
    // Reopen a ledger saved in the legacy format, before a book was stored separately.
    let path = root.join("jobs/host/ledger.json");
    let mut legacy: Value = serde_json::from_slice(&fs::read(&path)?)?;
    let top = legacy.as_object_mut().context("Legacy ledger object")?;
    top.remove("book_budget");
    top.remove("attempt_cost_bounds");
    fs::write(path, serde_json::to_vec(&legacy)?)?;

    let larger = json!({"book_images":10,"chapter_images":10,"max_parallel_images":10});
    assert!(make(root, "spoofed", "different-book-id", "one", &larger).is_err());
    let second = make(root, "second", "book", "two", &larger)?;
    assert!(observe(root, &second, "submission_intent").is_err());

    assert!(policy(root, "different-book-id", 0, &larger).is_err());
    assert_eq!(policy(root, "book", 0, &larger)?["policy_revision"], 1);
    assert!(policy(root, "book", 0, &initial).is_err());
    assert!(policy(root, "different-book-id", 1, &larger).is_err());
    assert_eq!(observe(root, &second, "submission_intent")?["attempt"], 1);
    assert_eq!(budget_status(root)?["usage"]["attempts"], 2);
    Ok(())
}

#[test]
fn quota_owner_policy_bounds_price_chapters_deadline_and_retries() -> Result<()> {
    let d = tempdir()?;
    let root = d.path();
    let owner = json!({"book_images":6,"chapter_images":1,"max_attempts":1,
        "max_parallel_images":2,"max_cost_usd":1.0,"max_image_cost_usd":0.6});
    let client = json!({"book_images":90,"chapter_images":90,"max_attempts":3,
        "max_parallel_images":16,"max_image_cost_usd":0.01});
    policy(root, "book", 0, &owner)?;
    let first = make(root, "first", "book", "one", &client)?;
    let second = make(root, "second", "book", "two", &client)?;
    let same_chapter = make(root, "same-chapter", "book", "one", &client)?;
    assert!(
        make(
            root,
            "unregistered-chapter",
            "book",
            "nominal-chapter",
            &client
        )
        .is_err()
    );
    let mut over_limit = client.clone();
    over_limit["max_image_cost_usd"] = json!(0.7);
    let expensive = make(root, "expensive", "book", "two", &over_limit)?;
    assert!(observe(root, &expensive, "submission_intent").is_err());
    observe(root, &first, "submission_intent")?;
    observe(root, &first, "running")?;
    observe(root, &first, "unknown_outcome")?;
    assert!(observe(root, &second, "submission_intent").is_err());
    let pending = budget_status(root)?;
    assert_eq!(pending["usage"]["reserved_upper_bound_usd"], 0.6);
    assert_eq!(pending["usage"]["unknown_cost_attempts"], 0);
    assert_eq!(pending["usage"]["unresolved_attempts"], 1);
    observe(root, &first, "failed")?;
    assert!(observe(root, &second, "submission_intent").is_err());
    let retry = root.join("retry.json");
    fs::write(
        &retry,
        serde_json::to_vec(&json!({
            "request_sha256": first.hash, "state": "submission_intent", "attempt": 2
        }))?,
    )?;
    let error = reconcile(root, &first.id, &retry)
        .err()
        .context("Owner attempt limit did not block a retry")?;
    assert!(error.to_string().contains("Attempt budget exhausted"));
    assert!(observe(root, &same_chapter, "submission_intent").is_err());

    let mut revised = owner;
    revised["max_image_cost_usd"] = json!(0.25);
    revised["deadline_unix_s"] = json!(1);
    policy(root, "book", 1, &revised)?;
    assert!(observe(root, &second, "submission_intent").is_err());
    revised
        .as_object_mut()
        .context("Policy object")?
        .remove("deadline_unix_s");
    policy(root, "book", 2, &revised)?;
    observe(root, &second, "submission_intent")?;
    assert!(observe(root, &same_chapter, "submission_intent").is_err());
    let stats = budget_status(root)?;
    assert_eq!(stats["usage"]["attempts"], 2);
    assert_eq!(stats["usage"]["unreconciled_upper_bound_usd"], 0.6);
    assert_eq!(stats["usage"]["reserved_upper_bound_usd"], 0.25);
    assert_eq!(stats["usage"]["committed_cost_usd"], 0.0);
    Ok(())
}

#[test]
fn quota_reconciles_reported_cost_and_preserves_legacy_unknown_cost() -> Result<()> {
    let d = tempdir()?;
    let root = d.path();
    fs::write(root.join("project.json"), b"{}")?;
    let budget = json!({"book_images":8,"chapter_images":8,"max_parallel_images":2,
        "max_cost_usd":1.0,"max_image_cost_usd":0.6});
    let job = make(root, "actual-cost", "book", "one", &budget)?;
    assert!(observe(root, &job, "submission_intent").is_err());
    policy(root, "book", 0, &budget)?;
    observe(root, &job, "submission_intent")?;
    let png = root.join("accepted.png");
    image::GrayImage::new(8, 8).save(&png)?;
    let sha = hex::encode(Sha256::digest(fs::read(&png)?));
    let receipt = root.join("receipt.json");
    fs::write(
        &receipt,
        serde_json::to_vec(&json!({"request_sha256":job.hash,
        "attempt":1,"provider_id":"host","route_model_id":"host-image-tool",
        "evidence":"host_reported","original":true,"file_sha256":sha,
        "width":8,"height":8,"cost_usd":0.2}))?,
    )?;
    accept(root, &job.id, &receipt, &png)?;
    let second = make(root, "second", "book", "two", &budget)?;
    observe(root, &second, "submission_intent")?;
    let summary = budget_status(root)?;
    assert_eq!(summary["usage"]["committed_cost_usd"], 0.2);
    assert_eq!(summary["usage"]["reserved_upper_bound_usd"], 0.6);

    let legacy = tempdir()?;
    let root = legacy.path();
    let old = make(
        root,
        "old",
        "book",
        "one",
        &json!({"book_images":8,"chapter_images":8}),
    )?;
    observe(root, &old, "submission_intent")?;
    observe(root, &old, "failed")?;
    policy(root, "book", 0, &budget)?;
    let new = make(root, "new", "book", "two", &budget)?;
    let error = observe(root, &new, "submission_intent")
        .err()
        .context("An unknown historical charge was treated as zero")?;
    assert!(error.to_string().contains("Book cost budget unavailable"));
    assert_eq!(budget_status(root)?["usage"]["unknown_cost_attempts"], 1);
    Ok(())
}

#[test]
fn quota_migrates_all_legacy_alias_attempts_and_keeps_pending_jobs_reconcilable() -> Result<()> {
    let d = tempdir()?;
    let alias_dir = tempdir()?;
    let root = d.path();
    let alias_root = alias_dir.path();
    let initial = json!({"book_images":8,"chapter_images":8,"max_image_cost_usd":0.6});
    let first = make(root, "first", "book", "one", &initial)?;
    observe(root, &first, "submission_intent")?;
    observe(root, &first, "failed")?;
    let alias = make(alias_root, "legacy-alias", "old-label", "two", &initial)?;
    observe(alias_root, &alias, "submission_intent")?;
    observe(alias_root, &alias, "unknown_outcome")?;

    let path = root.join("jobs/host/ledger.json");
    let mut legacy: Value = serde_json::from_slice(&fs::read(&path)?)?;
    let top = legacy.as_object_mut().context("Legacy ledger object")?;
    top.remove("book_budget");
    top.remove("attempt_cost_bounds");
    legacy["jobs"][&alias.id] = list(alias_root)?["jobs"][&alias.id].clone();
    fs::write(path, serde_json::to_vec(&legacy)?)?;

    let limits = json!({"book_images":4,"chapter_images":4});
    assert!(make(root, "next", "book", "one", &limits).is_err());
    let migration = policy(root, "book", 0, &limits)?;
    assert_eq!(migration["usage"]["attempts"], 2);
    assert_eq!(migration["usage"]["unresolved_attempts"], 1);
    let next = make(root, "next", "book", "one", &limits)?;
    assert!(observe(root, &next, "submission_intent").is_err());
    assert_eq!(observe(root, &alias, "cancelled")?["attempt"], 1);
    assert!(make(root, "rename", "old-label", "two", &limits).is_err());
    observe(root, &next, "submission_intent")?;
    assert_eq!(budget_status(root)?["usage"]["attempts"], 3);
    Ok(())
}

#[test]
fn omitted_limit_preserves_serial_reservations_and_observation_replay() -> Result<()> {
    let d = tempdir()?;
    let root = d.path();
    let budget = json!({"book_images":8,"chapter_images":8});
    let a = make(root, "first", "book", "one", &budget)?;
    let b = make(root, "second", "book", "one", &budget)?;
    let first = observe(root, &a, "submission_intent")?;
    let replay = observe(root, &a, "submission_intent")?;
    assert_eq!(first["attempt"], 1);
    assert_eq!(first["history"], replay["history"]);
    assert_eq!(replay["attempt"], 1);
    assert!(observe(root, &b, "submission_intent").is_err());
    assert_eq!(list(root)?["jobs"][&b.id]["attempt"], 0);
    observe(root, &a, "failed")?;
    assert_eq!(observe(root, &b, "submission_intent")?["attempt"], 1);
    Ok(())
}

#[test]
fn simultaneous_distinct_jobs_cannot_exceed_the_explicit_limit() -> Result<()> {
    let d = tempdir()?;
    let root = d.path();
    let budget = json!({"book_images":8,"chapter_images":8,"max_parallel_images":2});
    let jobs: Vec<_> = ["first", "second", "third", "fourth"]
        .iter()
        .map(|id| make(root, id, "book", "one", &budget))
        .collect::<Result<_>>()?;
    assert_eq!(reserve_at_once(root, &jobs), 2);
    let ledger = list(root)?;
    assert_eq!(
        ledger["jobs"]
            .as_object()
            .unwrap()
            .values()
            .filter(|j| j["attempt"] == 1 && j["state"] == "submission_intent")
            .count(),
        2
    );
    for bad in [0, 17] {
        let invalid = json!({"book_images":8,"chapter_images":8,"max_parallel_images":bad});
        assert!(make(root, "out-of-range", "book", "one", &invalid).is_err());
    }
    let max = json!({"book_images":8,"chapter_images":8,"max_parallel_images":16});
    make(root, "upper-bound", "book", "one", &max)?;
    Ok(())
}

#[test]
fn strictest_active_limit_applies_across_chapters_until_the_job_finishes() -> Result<()> {
    let d = tempdir()?;
    let root = d.path();
    let two = json!({"book_images":8,"chapter_images":8,"max_parallel_images":2});
    let three = json!({"book_images":8,"chapter_images":8,"max_parallel_images":3});
    let a = make(root, "first", "book", "one", &two)?;
    let b = make(root, "second", "book", "two", &three)?;
    let c = make(root, "third", "book", "three", &three)?;
    let e = make(root, "fourth", "book", "four", &three)?;
    observe(root, &a, "submission_intent")?;
    observe(root, &a, "submitted")?;
    observe(root, &b, "submission_intent")?;
    observe(root, &b, "running")?;
    assert!(observe(root, &c, "submission_intent").is_err());
    observe(root, &a, "failed")?;
    observe(root, &c, "submission_intent")?;
    observe(root, &e, "submission_intent")?;
    Ok(())
}

#[test]
fn sibling_panels_share_slots_but_whole_page_and_same_panel_cannot_overlap() -> Result<()> {
    let d = tempdir()?;
    let root = d.path();
    let budget = json!({"book_images":8,"chapter_images":8,"max_parallel_images":4});
    let panel = |id: &str, target: Option<&str>| {
        scoped(root, id, "book", "one", ("gate-page", target), &budget)
    };
    let left = panel("left", Some("panel-left"))?;
    let duplicate = panel("another-left", Some("panel-left"))?;
    let right = panel("right", Some("panel-right"))?;
    let whole = panel("whole", None)?;
    observe(root, &left, "submission_intent")?;
    assert!(observe(root, &duplicate, "submission_intent").is_err());
    observe(root, &right, "submission_intent")?;
    assert!(observe(root, &whole, "submission_intent").is_err());
    observe(root, &left, "failed")?;
    observe(root, &right, "failed")?;
    observe(root, &whole, "submission_intent")?;
    assert!(observe(root, &duplicate, "submission_intent").is_err());
    assert_eq!(list(root)?["jobs"][&duplicate.id]["attempt"], 0);
    Ok(())
}

#[test]
fn quota_multi_book_isolation_after_unknown_or_cancelling_outcome() -> Result<()> {
    for uncertain in ["unknown_outcome", "cancel_requested"] {
        let d = tempdir()?;
        let project_a = d.path().join("project-a");
        let project_b = d.path().join("project-b");
        fs::create_dir(&project_a)?;
        fs::create_dir(&project_b)?;
        let root = &project_a;
        let budget = json!({"book_images":8,"chapter_images":8,"max_parallel_images":3});
        policy(root, "book-a", 0, &budget)?;
        policy(&project_b, "book-b", 0, &budget)?;
        let a = make(root, "first", "book-a", "one", &budget)?;
        let b = make(root, "second", "book-a", "two", &budget)?;
        let other = make(&project_b, "separate", "book-b", "one", &budget)?;
        observe(root, &a, "submission_intent")?;
        observe(root, &a, "running")?;
        observe(root, &a, uncertain)?;
        assert!(observe(root, &b, "submission_intent").is_err());
        observe(&project_b, &other, "submission_intent")?;
        assert_eq!(list(root)?["jobs"][&b.id]["attempt"], 0);
        observe(root, &a, "cancelled")?;
        observe(root, &b, "submission_intent")?;
    }
    Ok(())
}

#[test]
fn spare_slots_cannot_oversubscribe_image_counts_or_cost() -> Result<()> {
    let cases = [
        (
            json!({"book_images":1,"chapter_images":3,"max_parallel_images":3}),
            "two",
        ),
        (
            json!({"book_images":3,"chapter_images":1,"max_parallel_images":3}),
            "one",
        ),
        (
            json!({"book_images":3,"chapter_images":3,"max_parallel_images":3,"max_cost_usd":1.0,"max_image_cost_usd":0.75}),
            "two",
        ),
    ];
    for (budget, chapter) in cases {
        let d = tempdir()?;
        let root = d.path();
        let jobs = [
            make(root, "first", "book", "one", &budget)?,
            make(root, "second", "book", chapter, &budget)?,
        ];
        assert_eq!(reserve_at_once(root, &jobs), 1);
        let ledger = list(root)?;
        let (spent, waiting) = if ledger["jobs"]["first"]["attempt"] == 1 {
            (&jobs[0], &jobs[1])
        } else {
            (&jobs[1], &jobs[0])
        };
        observe(root, spent, "failed")?;
        assert!(observe(root, waiting, "submission_intent").is_err());
        assert_eq!(list(root)?["jobs"][&waiting.id]["attempt"], 0);
    }
    Ok(())
}
