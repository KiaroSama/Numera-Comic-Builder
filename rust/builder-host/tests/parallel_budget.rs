use anyhow::Result;
use builder_host::{list, prepare, reconcile};
use serde_json::{Value, json};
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
fn ambiguous_or_cancelling_jobs_freeze_only_the_same_book() -> Result<()> {
    for uncertain in ["unknown_outcome", "cancel_requested"] {
        let d = tempdir()?;
        let root = d.path();
        let budget = json!({"book_images":8,"chapter_images":8,"max_parallel_images":3});
        let a = make(root, "first", "book-a", "one", &budget)?;
        let b = make(root, "second", "book-a", "two", &budget)?;
        let other = make(root, "separate", "book-b", "one", &budget)?;
        observe(root, &a, "submission_intent")?;
        observe(root, &a, "running")?;
        observe(root, &a, uncertain)?;
        assert!(observe(root, &b, "submission_intent").is_err());
        observe(root, &other, "submission_intent")?;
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
