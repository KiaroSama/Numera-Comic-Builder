//! Publication decisions follow current inputs and the repair's book.
use anyhow::{Context, Result, ensure};
use builder_core::{SourceIndex, SourcePage, SourceSpan};
use builder_delivery::{
    publication_status, record_repair, record_review, require_publication_approval,
};
use builder_render::raster::save_mask;
use serde_json::{Value, json};
use std::{fs, path::Path};

fn decision(root: &Path, book: &Path, reviewer: &str, state: &str) -> Result<Value> {
    let status = publication_status(root, book)?;
    let receipt = review_evidence(&status, reviewer)?;
    record_review(root, book, reviewer, state, &receipt)
}

fn review_evidence(status: &Value, reviewer: &str) -> Result<Vec<u8>> {
    Ok(serde_json::to_vec(&json!({
        "book_digest":status["book_digest"],
        "dependency_sha256":status["dependency_sha256"],
        "reviewer":reviewer,
        "observations":["Checked the current page and its inputs."],
    }))?)
}

fn write(path: &Path, value: &Value) -> Result<()> {
    fs::write(path, serde_json::to_vec(value)?)?;
    Ok(())
}

#[test]
fn review_observations_contract() -> Result<()> {
    let temp = tempfile::tempdir()?;
    let root = temp.path();
    let book = root.join("book");
    compose(root, &book, false, 255)?;
    let status = publication_status(root, &book)?;
    let mut evidence: Value = serde_json::from_slice(&review_evidence(&status, "editor")?)?;
    for note in [
        json!({"page":1,"note":" "}),
        json!({"checked":false}),
        json!({}),
    ] {
        evidence["observations"] = json!([note]);
        assert!(
            record_review(
                root,
                &book,
                "editor",
                "approved",
                &serde_json::to_vec(&evidence)?
            )
            .is_err()
        );
    }
    evidence["observations"] =
        json!(["Checked both editions.", {"page":1,"note":"Tail points to the speaker."}]);
    record_review(
        root,
        &book,
        "editor",
        "approved",
        &serde_json::to_vec(&evidence)?,
    )?;
    require_publication_approval(root, &book)?;
    Ok(())
}

#[test]
fn repair_budget_contract() -> Result<()> {
    let temp = tempfile::tempdir()?;
    let root = temp.path();
    let book = root.join("book");
    compose(root, &book, false, 255)?;
    for (index, finding) in ["tail", " tail ", "tail\t"].into_iter().enumerate() {
        let event = record_repair(root, &book, finding, "letterer")?;
        assert_eq!(event["round"], index + 1);
        assert_eq!(event["finding"], "tail");
    }
    assert!(record_repair(root, &book, " tail", "letterer").is_err());
    assert!(record_repair(root, &book, "  ", "letterer").is_err());
    let other = root.join("other");
    compose(root, &other, false, 255)?;
    assert_eq!(record_repair(root, &other, "tail", "letterer")?["round"], 1);
    Ok(())
}

#[test]
fn ledger_invalidation_contract() -> Result<()> {
    let temp = tempfile::tempdir()?;
    let root = temp.path();
    let book = root.join("book");
    let other = root.join("other");
    compose(root, &book, false, 255)?;
    compose(root, &other, false, 255)?;
    decision(root, &book, "editor", "approved")?;
    decision(root, &other, "editor", "approved")?;
    let ledger = root.join("jobs/host/ledger.json");
    fs::create_dir_all(ledger.parent().unwrap())?;
    write(&ledger, &json!({"jobs":[{"id":"unrelated-work"}]}))?;
    assert_eq!(publication_status(root, &book)?["status"], "stale");
    assert_eq!(publication_status(root, &other)?["status"], "stale");
    assert!(require_publication_approval(root, &book).is_err());
    assert!(require_publication_approval(root, &other).is_err());
    decision(root, &book, "editor", "approved")?;
    let approval = require_publication_approval(root, &book)?;
    write(
        &ledger,
        &json!({"jobs":[{"id":"unrelated-work"},{"id":"new-work"}]}),
    )?;
    assert!(approval.check_current().is_err());
    Ok(())
}

#[test]
fn an_empty_finding_never_approves_a_publication() -> Result<()> {
    let temp = tempfile::tempdir()?;
    let root = temp.path();
    let book = root.join("book");
    compose(root, &book, false, 255)?;
    record_repair(root, &book, "caption", "letterer")?;
    let status = publication_status(root, &book)?;
    let mut evidence = json!({
        "reviewer":"editor", "book_digest":status["book_digest"],
        "dependency_sha256":status["dependency_sha256"]
    });
    for empty in [
        json!([]),
        json!(["  "]),
        json!([null]),
        json!([{}]),
        json!(["Checked both editions.", ""]),
    ] {
        evidence["observations"] = empty;
        assert!(
            record_review(
                root,
                &book,
                "editor",
                "approved",
                &serde_json::to_vec(&evidence)?
            )
            .is_err()
        );
    }
    assert!(require_publication_approval(root, &book).is_err());
    evidence["observations"] =
        json!([{"page":"p1","note":"Matched the clean art with the lettered page."}]);
    record_review(
        root,
        &book,
        "editor",
        "approved",
        &serde_json::to_vec(&evidence)?,
    )?;
    require_publication_approval(root, &book)?;

    // An older release could approve a receipt with a blank entry.
    let history_dir = root.join("reviews/history");
    let (revision, mut history) = builder_store::current::<Vec<Value>>(&history_dir)?;
    evidence["observations"] = json!([" "]);
    history.last_mut().context("Expected a previous decision")?["evidence_sha256"] =
        json!(builder_store::asset(root, &serde_json::to_vec(&evidence)?)?);
    builder_store::publish(&history_dir, &history, Some(&revision))?;
    assert_eq!(publication_status(root, &book)?["status"], "needs_review");
    assert!(require_publication_approval(root, &book).is_err());
    assert!(decision(root, &book, "letterer", "approved").is_err());
    let replacement = decision(root, &book, "editor", "approved")?;
    assert_eq!(replacement["repair_lineage"][0]["worker"], "letterer");
    require_publication_approval(root, &book)?;
    Ok(())
}

#[test]
fn an_independent_review_can_replace_missing_or_damaged_evidence() -> Result<()> {
    for missing in [true, false] {
        let temp = tempfile::tempdir()?;
        let root = temp.path();
        let book = root.join("book");
        compose(root, &book, false, 255)?;
        record_repair(root, &book, "layout", "layout-worker")?;
        decision(root, &book, "first-reader", "approved")?;
        let repair = record_repair(root, &book, "caption", "letterer")?;
        let lineage = json!([repair]);
        let previous = decision(root, &book, "second-reader", "approved")?;
        let approval = require_publication_approval(root, &book)?;
        let key = previous["evidence_sha256"]
            .as_str()
            .context("Missing receipt")?;
        let asset = root.join("assets/sha256").join(key);
        if missing {
            fs::remove_file(asset)?;
        } else {
            fs::write(asset, b"partial backup")?;
        }

        assert!(approval.check_current().is_err());
        assert_eq!(publication_status(root, &book)?["status"], "needs_review");
        assert!(require_publication_approval(root, &book).is_err());
        let changes = decision(root, &book, "letterer", "changes_requested")?;
        assert_eq!(changes["repair_lineage"], lineage);
        assert_eq!(
            publication_status(root, &book)?["status"],
            "changes_requested"
        );
        assert!(require_publication_approval(root, &book).is_err());
        let error = decision(root, &book, "letterer", "approved").unwrap_err();
        assert!(error.to_string().contains("distinct reviewer"));
        let replacement = decision(root, &book, "layout-worker", "approved")?;
        assert_eq!(replacement["repair_lineage"], lineage);
        require_publication_approval(root, &book)?;
    }
    Ok(())
}

#[test]
fn only_a_recorded_approval_can_restore_its_damaged_receipt_from_backup() -> Result<()> {
    let temp = tempfile::tempdir()?;
    let root = temp.path();
    let book = root.join("book");
    compose(root, &book, false, 255)?;
    let repair = record_repair(root, &book, "caption", "letterer")?;
    let status = publication_status(root, &book)?;
    let backup = review_evidence(&status, "reader")?;
    let key = builder_store::asset(root, &backup)?;
    let asset = root.join("assets/sha256").join(&key);
    fs::write(&asset, b"partial backup")?;
    assert!(record_review(root, &book, "reader", "approved", &backup).is_err());
    assert_eq!(fs::read(&asset)?, b"partial backup");
    assert!(require_publication_approval(root, &book).is_err());

    fs::write(&asset, &backup)?;
    let previous = record_review(root, &book, "reader", "approved", &backup)?;
    fs::write(&asset, b"partial backup")?;
    assert!(require_publication_approval(root, &book).is_err());
    assert!(builder_store::restore_asset(root, &key, b"unrelated").is_err());
    assert!(builder_store::asset(root, &backup).is_err());
    assert_eq!(fs::read(&asset)?, b"partial backup");
    let replacement = record_review(root, &book, "reader", "approved", &backup)?;
    assert_eq!(replacement["evidence_sha256"], key);
    assert_eq!(builder_store::read_asset(root, &key)?, backup);
    assert_eq!(replacement["repair_lineage"], json!([repair]));
    assert_eq!(publication_status(root, &book)?["history"][1], previous);
    require_publication_approval(root, &book)?;
    Ok(())
}

#[test]
fn storage_errors_preserve_the_published_review_history() -> Result<()> {
    let temp = tempfile::tempdir()?;
    let root = temp.path();
    let book = root.join("book");
    compose(root, &book, false, 255)?;
    let approved = decision(root, &book, "reader", "approved")?;
    let current = publication_status(root, &book)?;
    let replacement = review_evidence(&current, "next-reader")?;
    let key = approved["evidence_sha256"]
        .as_str()
        .context("Missing receipt")?;
    let asset = root.join("assets/sha256").join(key);
    let backup = root.join("receipt-backup");
    let history = root.join("reviews/history");
    let (revision, _) = builder_store::current::<Vec<Value>>(&history)?;
    let pointer = fs::read(history.join("current.json"))?;
    let assert_blocked = || -> Result<()> {
        assert!(publication_status(root, &book).is_err());
        assert!(require_publication_approval(root, &book).is_err());
        assert!(
            record_review(
                root,
                &book,
                "next-reader",
                "changes_requested",
                &replacement
            )
            .is_err()
        );
        assert_eq!(fs::read(history.join("current.json"))?, pointer);
        Ok(())
    };

    fs::rename(&asset, &backup)?;
    fs::create_dir(&asset)?;
    assert_blocked()?;
    fs::remove_dir(&asset)?;
    fs::rename(backup, asset)?;
    require_publication_approval(root, &book)?;

    let published = history.join("revisions").join(format!("{revision}.json"));
    let saved = root.join("history-backup");
    fs::rename(&published, &saved)?;
    assert_blocked()?;
    fs::rename(saved, &published)?;
    fs::write(published, b"partial backup")?;
    assert_blocked()?;
    Ok(())
}

fn compose(root: &Path, book: &Path, linked: bool, revision: u8) -> Result<()> {
    save_mask(&root.join("art.png"), 24, 24, &[revision; 24 * 24])?;
    let page = if linked {
        json!({"id":"p1","art":"art.png","source_pages":[1],"source_span_ids":["s1","s2"]})
    } else {
        json!({"id":"p1","art":"art.png"})
    };
    let manifest = root.join("compose.json");
    write(
        &manifest,
        &json!({"title":"Synthetic publication","pages":[page]}),
    )?;
    builder_render::compose(&manifest, book)
}

fn source(root: &Path) -> Result<SourceIndex> {
    let original = b"The gate closed. The bell rang.";
    let digest = builder_store::asset(root, original)?;
    let mut page = SourcePage::new(1, "page 1");
    page.spans = ["The gate closed.", "The bell rang."]
        .into_iter()
        .enumerate()
        .map(|(i, line)| SourceSpan {
            id: format!("s{}", i + 1),
            digest: builder_store::digest(line.as_bytes()),
            transcription: line.into(),
            reading_text: None,
            script: "Latin".into(),
            method: "text".into(),
            kind: "narrative".into(),
            locator: json!({"line":i+1}),
        })
        .collect();
    let mut index = SourceIndex {
        schema_version: 1,
        source_name: "source.txt".into(),
        extraction_status: String::new(),
        source_digest: digest.clone(),
        format: "txt".into(),
        original_path: format!("assets/sha256/{digest}"),
        total_pages: 1,
        selected_range: [1, 1],
        pages: vec![page],
        reference_inventory: vec![],
        saved_page_reviews: Default::default(),
    };
    index.refresh_status();
    builder_store::publish(&root.join("sources/extraction"), &index, None)?;
    Ok(index)
}

#[test]
fn coverage_must_match_current_extraction_plan_and_book() -> Result<()> {
    let tmp = tempfile::tempdir()?;
    let root = tmp.path();
    let book = root.join("book");
    let mut index = source(root)?;
    compose(root, &book, true, 255)?;
    let plans = book.join("plans");
    fs::create_dir(&plans)?;
    let story = plans.join("story.json");
    let coverage = plans.join("coverage.json");
    let mut plan = json!({"source_digest":index.source_digest,"pages":[
        {"id":"p1","source_pages":[1],"source_span_ids":["s1","s2"]}
    ]});
    write(&story, &plan)?;
    assert!(decision(root, &book, "reader", "approved").is_err());
    write(&coverage, &json!({"unmapped_pages":"[]"}))?;
    assert!(decision(root, &book, "reader", "approved").is_err());
    write(&coverage, &builder_core::audit_current(root, &story)?)?;
    decision(root, &book, "reader", "approved")?;
    require_publication_approval(root, &book)?;
    index.pages[0].spans[0].reading_text = Some("The gate shut.".into());
    builder_store::publish(&root.join("sources/extraction"), &index, None)?;
    assert!(decision(root, &book, "reader", "approved").is_err());
    write(&coverage, &builder_core::audit_current(root, &story)?)?;
    decision(root, &book, "reader", "approved")?;
    plan["pages"][0]["source_span_ids"] = json!(["s1"]);
    write(&story, &plan)?;
    write(&coverage, &builder_core::audit_current(root, &story)?)?;
    assert!(decision(root, &book, "reader", "approved").is_err());
    plan["source_digest"] = json!("superseded");
    write(&story, &plan)?;
    assert!(builder_core::audit_current(root, &story).is_err());
    Ok(())
}

#[test]
fn every_exported_supplement_invalidates_approval() -> Result<()> {
    let tmp = tempfile::tempdir()?;
    let root = tmp.path();
    let book = root.join("book");
    compose(root, &book, false, 255)?;
    fs::create_dir(book.join("bibles"))?;
    fs::create_dir(book.join("plans"))?;
    for name in [
        "bibles/characters.json",
        "bibles/locations.json",
        "bibles/props.json",
        "bibles/style.json",
        "plans/storyboard.json",
        "plans/continuity.json",
    ] {
        decision(root, &book, "reader", "approved")?;
        write(&book.join(name), &json!({"review":"new information"}))?;
        assert_eq!(publication_status(root, &book)?["status"], "stale");
        assert!(require_publication_approval(root, &book).is_err());
        decision(root, &book, "reader", "approved")?;
        write(&book.join(name), &json!({"review":"modified information"}))?;
        assert!(require_publication_approval(root, &book).is_err());
        decision(root, &book, "reader", "approved")?;
        fs::remove_file(book.join(name))?;
        assert!(require_publication_approval(root, &book).is_err());
    }
    Ok(())
}

#[test]
fn a_repair_follows_recomposition_without_blocking_another_book() -> Result<()> {
    let tmp = tempfile::tempdir()?;
    let root = tmp.path();
    let book = root.join("book");
    compose(root, &book, false, 255)?;
    decision(root, &book, "reader", "changes_requested")?;
    record_repair(root, &book, "F-1", "worker")?;
    assert!(decision(root, &book, "worker", "approved").is_err());
    let manifest = root.join("compose.json");
    let mut edited: Value = serde_json::from_slice(&fs::read(&manifest)?)?;
    edited["pages"][0]["regions"] = json!([{
        "id":"caption","kind":"sfx","text":"A","x":0,"y":0,"w":24,"h":24,
        "font_size":10,"min_font_size":8
    }]);
    write(&manifest, &edited)?;
    builder_render::compose(&manifest, &book)?;
    assert!(decision(root, &book, "worker", "approved").is_err());
    edited["pages"][0]["regions"][0]["x"] = json!(1);
    edited["pages"][0]["regions"][0]["w"] = json!(23);
    write(&manifest, &edited)?;
    builder_render::compose(&manifest, &book)?;
    assert!(decision(root, &book, "worker", "approved").is_err());
    compose(root, &book, false, 200)?;
    assert!(decision(root, &book, "worker", "approved").is_err());
    let other = root.join("other book");
    compose(root, &other, false, 200)?;
    ensure!(
        decision(root, &other, "worker", "approved").is_ok(),
        "Unrelated book blocked"
    );
    let receipt = decision(root, &book, "reader", "approved")?;
    assert_eq!(receipt["repair_lineage"][0]["worker"], "worker");
    require_publication_approval(root, &book)?;
    Ok(())
}

#[test]
fn recorded_review_can_recover_its_verified_dependency_manifest() -> Result<()> {
    let tmp = tempfile::tempdir()?;
    let root = tmp.path();
    let book = root.join("book");
    compose(root, &book, false, 240)?;
    let status = publication_status(root, &book)?;
    let receipt = review_evidence(&status, "reader")?;
    let approved = record_review(root, &book, "reader", "approved", &receipt)?;
    let key = approved["dependency_sha256"].as_str().unwrap();
    let path = root.join("assets/sha256").join(key);
    let bytes = fs::read(&path)?;
    fs::write(&path, b"partial backup")?;
    assert_eq!(publication_status(root, &book)?["status"], "needs_review");
    assert!(require_publication_approval(root, &book).is_err());
    let other = review_evidence(&status, "other-reader")?;
    assert!(record_review(root, &book, "other-reader", "approved", &other).is_err());
    assert_eq!(fs::read(&path)?, b"partial backup");
    let restored = record_review(root, &book, "reader", "approved", &receipt)?;
    assert_eq!(restored["evidence_sha256"], approved["evidence_sha256"]);
    assert_eq!(fs::read(&path)?, bytes);
    assert_eq!(publication_status(root, &book)?["history"][0], approved);
    require_publication_approval(root, &book)?;
    Ok(())
}
