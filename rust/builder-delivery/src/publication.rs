//! Bind final publication to a verified book, its dependencies and an editorial decision.
use crate::{
    model::{self, Snapshot},
    verify::verify_snapshot,
};
use anyhow::{Context, Result, ensure};
use builder_render::{raster::file_sha, safe_asset};
use serde::Serialize;
use serde_json::{Value, json};
use std::{
    collections::{BTreeMap, BTreeSet},
    fs,
    path::{Path, PathBuf},
};

#[derive(Serialize)]
struct PublicationDependencies {
    schema_version: u32,
    book_digest: String,
    project: BTreeMap<String, String>,
    plans: BTreeMap<String, String>,
}

fn read_history(project: &Path) -> Result<(Option<String>, Vec<Value>)> {
    let path = project.join("reviews/history");
    if path.join("current.json").try_exists()? {
        let (revision, history) = builder_store::current(&path)?;
        Ok((Some(revision), history))
    } else {
        Ok((None, Vec::new()))
    }
}

fn hash_file(base: &Path, path: &str, files: &mut BTreeMap<String, String>) -> Result<String> {
    if let Some(hash) = files.get(path) {
        return Ok(hash.clone());
    }
    let digest = file_sha(&safe_asset(base, path)?)?;
    files.insert(path.to_owned(), digest.clone());
    Ok(digest)
}

fn optional_file(base: &Path, path: &str, files: &mut BTreeMap<String, String>) -> Result<()> {
    if base.join(path).try_exists()? {
        hash_file(base, path, files)?;
    }
    Ok(())
}

fn checked_asset(
    base: &Path,
    path: &str,
    expected: &str,
    files: &mut BTreeMap<String, String>,
) -> Result<()> {
    ensure!(
        model::is_hash(expected) && hash_file(base, path, files)? == expected,
        "Publication dependency bytes differ at {path}"
    );
    Ok(())
}

fn named_assets(value: &Value, project: &Path, files: &mut BTreeMap<String, String>) -> Result<()> {
    match value {
        Value::Array(values) => {
            for item in values {
                named_assets(item, project, files)?;
            }
        }
        Value::Object(object) => {
            if let Some(asset) = value["asset"].as_str().filter(|s| model::is_hash(s)) {
                checked_asset(project, &format!("assets/sha256/{asset}"), asset, files)?;
            }
            if let (Some(path), Some(hash)) = (value["path"].as_str(), value["sha256"].as_str())
                && (path.starts_with("assets/") || path.starts_with("sources/"))
            {
                checked_asset(project, path, hash, files)?;
            }
            if let (Some(path), Some(hash)) = (
                value["original"].as_str(),
                value["receipt"]["file_sha256"].as_str(),
            ) {
                checked_asset(project, path, hash, files)?;
            }
            for item in object.values() {
                named_assets(item, project, files)?;
            }
        }
        _ => {}
    }
    Ok(())
}

fn scoped(project: &Path, book: &Path) -> Result<PathBuf> {
    let project = fs::canonicalize(project).context("Open the publication project")?;
    ensure!(
        book != project && book.starts_with(&project),
        "The book must be inside its publication project"
    );
    Ok(project)
}

fn dependencies(project: &Path, snapshot: &Snapshot) -> Result<PublicationDependencies> {
    let mut inputs = BTreeMap::new();
    let mut plans = BTreeMap::new();
    let mut suppressed = BTreeSet::new();
    for path in [
        "project.json",
        "storyboard.json",
        "story-bible.json",
        "glossary.json",
        "adaptation.json",
        "planning/source-work.json",
        "planning/storyboard.json",
        "planning/story-bible.json",
        "planning/glossary.json",
        "planning/adaptation.json",
    ] {
        optional_file(project, path, &mut inputs)?;
    }
    let source_dir = project.join("sources/extraction");
    if source_dir.join("current.json").try_exists()? {
        let (revision, source) = builder_store::current::<Value>(&source_dir)?;
        inputs.insert("sources/extraction/revision".into(), revision);
        ensure!(
            source["extraction_status"] == "extracted",
            "Publication source still needs review"
        );
        checked_asset(
            project,
            source["original_path"]
                .as_str()
                .context("Source original path is missing")?,
            source["source_digest"]
                .as_str()
                .context("Source digest is missing")?,
            &mut inputs,
        )?;
        named_assets(&source, project, &mut inputs)?;
        let declared = snapshot
            .book
            .pages
            .iter()
            .flat_map(|page| page.source_pages.iter().copied())
            .collect::<BTreeSet<_>>();
        let expected = source["pages"]
            .as_array()
            .context("Publication source has no page list")?
            .iter()
            .map(|page| u32::try_from(page["number"].as_u64().unwrap_or_default()))
            .collect::<std::result::Result<BTreeSet<_>, _>>()?;
        ensure!(
            expected == declared,
            "Publication pages do not cover the current selected source"
        );
        if let Some(pages) = source["pages"].as_array() {
            for page in pages {
                if let Some(spans) = page["spans"].as_array() {
                    suppressed.extend(
                        spans
                            .iter()
                            .filter(|span| span["reading_text"] == "")
                            .filter_map(|span| span["id"].as_str().map(str::to_owned)),
                    );
                }
            }
        }
    }
    let refs = project.join("references/history");
    if refs.join("current.json").try_exists()? {
        let (revision, items) = builder_store::current::<Vec<Value>>(&refs)?;
        inputs.insert("references/history/revision".into(), revision);
        for item in items {
            let hash = item["sha256"]
                .as_str()
                .context("Reference digest is missing")?;
            checked_asset(project, &format!("assets/sha256/{hash}"), hash, &mut inputs)?;
        }
    }
    let ledger = "jobs/host/ledger.json";
    if project.join(ledger).try_exists()? {
        let path = safe_asset(project, ledger)?;
        let bytes = fs::read(path)?;
        inputs.insert(ledger.into(), builder_store::digest(&bytes));
        named_assets(&serde_json::from_slice(&bytes)?, project, &mut inputs)?;
    }
    for path in [
        "composition.json",
        "plans/story.json",
        "plans/coverage.json",
        "plans/story-bible.json",
        "plans/glossary.json",
        "plans/adaptation.json",
    ] {
        optional_file(&snapshot.root, path, &mut plans)?;
    }
    for page in &snapshot.book.pages {
        let rev = model::revision_dir(page);
        for path in [
            page.text_map.clone(),
            format!("{rev}/manifest.json"),
            format!("{rev}/text-map.csv"),
            format!("{rev}/text-map.md"),
            format!("{rev}/layers/text-mask.png"),
        ] {
            hash_file(&snapshot.root, &path, &mut plans)?;
        }
    }
    if snapshot.root.join("plans/coverage.json").try_exists()? {
        let coverage =
            model::read_json::<Value>(&safe_asset(&snapshot.root, "plans/coverage.json")?)?;
        let native = coverage.get("native_audit").unwrap_or(&coverage);
        for field in ["pending_regions", "unmapped_pages"] {
            ensure!(
                native[field].as_array().is_none_or(Vec::is_empty),
                "Publication coverage still has {field}"
            );
        }
        ensure!(
            native["unmapped_span_ids"]
                .as_array()
                .is_none_or(|spans| spans
                    .iter()
                    .all(|id| id.as_str().is_some_and(|id| suppressed.contains(id)))),
            "Publication coverage still has unmapped source text"
        );
    }
    Ok(PublicationDependencies {
        schema_version: 1,
        book_digest: builder_store::digest(&snapshot.book_bytes),
        project: inputs,
        plans,
    })
}

fn digest(deps: &PublicationDependencies) -> Result<String> {
    Ok(builder_store::digest(&serde_json::to_vec(deps)?))
}

fn status(project: &Path, deps: &PublicationDependencies) -> Result<Value> {
    let key = digest(deps)?;
    let (_, events) = read_history(project)?;
    let history = events
        .iter()
        .filter(|event| event["book_digest"] == deps.book_digest)
        .collect::<Vec<_>>();
    let state = match history.last() {
        Some(event) if event["decision"] == "approved" && event["dependency_sha256"] == key => {
            builder_store::read_asset(project, &key)?;
            let evidence = event["evidence_sha256"]
                .as_str()
                .context("Approved review lacks evidence")?;
            builder_store::read_asset(project, evidence)?;
            "approved"
        }
        Some(event) if event["decision"] == "approved" => "stale",
        Some(event)
            if event["decision"] == "changes_requested" && event["dependency_sha256"] == key =>
        {
            "changes_requested"
        }
        _ => "needs_review",
    };
    Ok(
        json!({"book_digest":deps.book_digest,"dependency_sha256":key,"status":state,"history":history}),
    )
}

pub fn publication_status(project: &Path, book: &Path) -> Result<Value> {
    let snapshot = Snapshot::open(book)?;
    let project = scoped(project, &snapshot.root)?;
    let current = status(&project, &dependencies(&project, &snapshot)?)?;
    if current["status"] == "approved" {
        verify_complete(&snapshot)?;
    }
    Ok(current)
}

fn verify_complete(snapshot: &Snapshot) -> Result<Value> {
    let proof = verify_snapshot(snapshot)?;
    ensure!(
        proof["pages"].as_array().is_some_and(|pages| pages
            .iter()
            .all(|page| page["page_pointer"] != "differs_from_published_book")),
        "A page repair differs from the published book revision"
    );
    Ok(proof)
}

pub fn record_review(
    project: &Path,
    book: &Path,
    reviewer: &str,
    decision: &str,
    evidence: &[u8],
) -> Result<Value> {
    ensure!(
        matches!(decision, "approved" | "changes_requested"),
        "Unknown review decision"
    );
    ensure!(!reviewer.trim().is_empty(), "Reviewer identity is required");
    let snapshot = Snapshot::open(book)?;
    let project = scoped(project, &snapshot.root)?;
    let deps = dependencies(&project, &snapshot)?;
    let structural = verify_complete(&snapshot)?;
    let dependency_sha256 = digest(&deps)?;
    let document: Value = serde_json::from_slice(evidence)?;
    ensure!(
        document["book_digest"] == deps.book_digest
            && document["reviewer"] == reviewer
            && document["dependency_sha256"] == dependency_sha256,
        "Review evidence does not match the current book, dependencies and reviewer"
    );
    ensure!(
        document["observations"]
            .as_array()
            .is_some_and(|notes| !notes.is_empty()),
        "Expected specific review observations"
    );
    let (parent, mut events) = read_history(&project)?;
    if decision == "approved" {
        ensure!(
            !events
                .iter()
                .rev()
                .filter(|item| item["book_digest"] == deps.book_digest)
                .take_while(|item| item["decision"] != "approved")
                .any(|item| item["decision"] == "repair" && item["worker"] == reviewer),
            "A repair requires a distinct reviewer"
        );
    }
    builder_store::asset(&project, &serde_json::to_vec(&deps)?)?;
    let receipt = json!({"book_digest":deps.book_digest,"dependency_sha256":dependency_sha256,
        "reviewer":reviewer,"decision":decision,"evidence_sha256":builder_store::asset(&project,evidence)?,
        "structural":structural});
    ensure!(
        digest(&dependencies(&project, &snapshot)?)? == dependency_sha256,
        "Publication dependencies changed during review"
    );
    events.push(receipt.clone());
    builder_store::publish(
        &project.join("reviews/history"),
        &events,
        Some(parent.as_deref().unwrap_or("")),
    )?;
    Ok(receipt)
}

/// A final publication may only use this verified book while its approval is current.
pub struct PublicationApproval {
    project: PathBuf,
    snapshot: Snapshot,
    dependency_sha256: String,
}
impl PublicationApproval {
    pub fn book(&self) -> &Path {
        &self.snapshot.root
    }

    pub fn check_current(&self) -> Result<()> {
        self.snapshot.finish()?;
        let deps = dependencies(&self.project, &self.snapshot)?;
        ensure!(
            digest(&deps)? == self.dependency_sha256
                && status(&self.project, &deps)?["status"] == "approved",
            "The publication approval changed during export"
        );
        Ok(())
    }
}

pub fn require_publication_approval(project: &Path, book: &Path) -> Result<PublicationApproval> {
    let snapshot = Snapshot::open(book)?;
    let project = scoped(project, &snapshot.root)?;
    let deps = dependencies(&project, &snapshot)?;
    let state = status(&project, &deps)?;
    ensure!(
        state["status"] == "approved",
        "Final publication requires current editorial approval ({})",
        state["status"]
    );
    verify_complete(&snapshot)?;
    Ok(PublicationApproval {
        project,
        snapshot,
        dependency_sha256: digest(&deps)?,
    })
}
