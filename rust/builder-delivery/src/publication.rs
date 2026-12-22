//! Bind final publication to a verified book, its dependencies and an editorial decision.
use crate::{
    model::{self, Snapshot},
    publication_coverage,
    publication_history::{
        active_repairs, book_scope, has_new_observations, has_observations, read_history,
        recorded_approval, reviewed_evidence,
    },
    verify::verify_with_renderers,
};
use anyhow::{Context, Result, ensure};
use builder_render::{EffectRenderer, raster::file_sha, safe_asset};
use serde::{Serialize, de::DeserializeOwned};
use serde_json::{Value, json};
use std::{
    collections::{BTreeMap, BTreeSet},
    fs,
    path::{Path, PathBuf},
};

/// The extraction is available but still requires a human source review.
#[derive(Debug)]
pub struct PublicationSourcePending;

impl std::fmt::Display for PublicationSourcePending {
    fn fmt(&self, out: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        out.write_str("Publication source still needs review")
    }
}

impl std::error::Error for PublicationSourcePending {}

#[derive(Serialize)]
struct PublicationDependencies {
    schema_version: u32,
    book_digest: String,
    book_scope: String,
    project: BTreeMap<String, String>,
    plans: BTreeMap<String, String>,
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
        let extraction_status = source["extraction_status"].as_str();
        ensure!(
            !matches!(
                extraction_status,
                Some("needs_review" | "blocked_capability")
            ),
            PublicationSourcePending
        );
        ensure!(
            extraction_status == Some("extracted"),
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
        if let Some(pages) = source["pages"].as_array() {
            for region in pages
                .iter()
                .filter_map(|page| page["review_regions"].as_array())
                .flatten()
            {
                if let Some(hash) = region["resolution"]["receipt_digest"].as_str() {
                    checked_asset(project, &format!("assets/sha256/{hash}"), hash, &mut inputs)?;
                }
            }
        }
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
        "plans/story-bible.json",
        "plans/glossary.json",
        "plans/adaptation.json",
        crate::epub_descriptions::PATH,
    ] {
        optional_file(&snapshot.root, path, &mut plans)?;
    }
    for &path in model::EDITABLE_SUPPLEMENTS {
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
    Ok(PublicationDependencies {
        schema_version: 2,
        book_digest: builder_store::digest(&snapshot.book_bytes),
        book_scope: book_scope(project, &snapshot.root)?,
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
        .filter(|event| {
            event["book_scope"] == deps.book_scope
                || (event.get("book_scope").is_none() && event["book_digest"] == deps.book_digest)
        })
        .collect::<Vec<_>>();
    let state = match history.last() {
        Some(event)
            if event["decision"] == "approved"
                && event["dependency_sha256"] == key
                && event["book_digest"] == deps.book_digest =>
        {
            if builder_store::read_asset_if_valid(project, &key)?.is_some()
                && reviewed_evidence(project, event)?
            {
                "approved"
            } else {
                "needs_review"
            }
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
        let (proof, _) = verify_complete(&snapshot)?;
        check_publication(&project, &snapshot, &proof)?;
    }
    Ok(current)
}

fn verify_complete(snapshot: &Snapshot) -> Result<(Value, Vec<EffectRenderer>)> {
    let (proof, renderers) = verify_with_renderers(snapshot)?;
    ensure!(
        proof["pages"].as_array().is_some_and(|pages| pages
            .iter()
            .all(|page| page["page_pointer"] != "differs_from_published_book")),
        "A page repair differs from the published book revision"
    );
    Ok((proof, renderers))
}

fn check_publication(project: &Path, snapshot: &Snapshot, proof: &Value) -> Result<()> {
    publication_coverage::require_current(project, snapshot)?;
    ensure!(
        proof["reader_language"]["status"] == "screened",
        "Final publication requires current English reader-text validation"
    );
    Ok(())
}

pub fn record_repair(project: &Path, book: &Path, finding: &str, worker: &str) -> Result<Value> {
    let finding = finding.trim();
    ensure!(
        !finding.is_empty() && !worker.trim().is_empty(),
        "Finding and worker identifiers are required"
    );
    let snapshot = Snapshot::open(book)?;
    let project = scoped(project, &snapshot.root)?;
    let deps = dependencies(&project, &snapshot)?;
    let (parent, mut events) = read_history(&project)?;
    let rounds = events
        .iter()
        .filter(|event| {
            event["book_scope"] == deps.book_scope
                && event["decision"] == "repair"
                && event["finding"]
                    .as_str()
                    .is_some_and(|saved| saved.trim() == finding)
        })
        .count();
    ensure!(
        rounds < 3,
        "Repair budget exhausted; external review required"
    );
    let event = json!({
        "book_scope":deps.book_scope, "book_digest":deps.book_digest,
        "dependency_sha256":digest(&deps)?, "decision":"repair",
        "finding":finding, "worker":worker.trim(), "round":rounds+1
    });
    events.push(event.clone());
    builder_store::publish(
        &project.join("reviews/history"),
        &events,
        Some(parent.as_deref().unwrap_or("")),
    )?;
    Ok(event)
}

/// Accepted editorial decisions for the receipt writer and command-line parser.
pub const REVIEW_DECISIONS: [&str; 2] = ["approved", "changes_requested"];

pub fn record_review(
    project: &Path,
    book: &Path,
    reviewer: &str,
    decision: &str,
    evidence: &[u8],
) -> Result<Value> {
    ensure!(
        REVIEW_DECISIONS.contains(&decision),
        "Unknown review decision"
    );
    ensure!(!reviewer.trim().is_empty(), "Reviewer identity is required");
    let snapshot = Snapshot::open(book)?;
    let project = scoped(project, &snapshot.root)?;
    let deps = dependencies(&project, &snapshot)?;
    let (structural, _) = verify_complete(&snapshot)?;
    let dependency_sha256 = digest(&deps)?;
    let document: Value = serde_json::from_slice(evidence)?;
    ensure!(
        document["book_digest"] == deps.book_digest
            && document["reviewer"] == reviewer
            && document["dependency_sha256"] == dependency_sha256,
        "Review evidence does not match the current book, dependencies and reviewer"
    );
    let (parent, mut events) = read_history(&project)?;
    let evidence_sha256 = builder_store::digest(evidence);
    let recorded = decision == "approved"
        && recorded_approval(&events, &deps.book_scope, &document, &evidence_sha256);
    ensure!(
        has_new_observations(&document) || (recorded && has_observations(&document)),
        "Expected specific review observations in a nonblank note or observation field"
    );
    let repairs = active_repairs(&project, &events, &deps.book_scope)?;
    if decision == "approved" {
        check_publication(&project, &snapshot, &structural)?;
        ensure!(
            !repairs.iter().any(|item| item["worker"]
                .as_str()
                .is_some_and(|worker| worker.trim().eq_ignore_ascii_case(reviewer.trim()))),
            "A repair requires a distinct reviewer"
        );
    }
    let dependency_bytes = serde_json::to_vec(&deps)?;
    if recorded {
        builder_store::restore_asset(&project, &dependency_sha256, &dependency_bytes)?;
        builder_store::restore_asset(&project, &evidence_sha256, evidence)?;
    } else {
        builder_store::asset(&project, &dependency_bytes)?;
        builder_store::asset(&project, evidence)?;
    }
    let receipt = json!({"book_scope":deps.book_scope,"book_digest":deps.book_digest,"dependency_sha256":dependency_sha256,
        "reviewer":reviewer,"decision":decision,"evidence_sha256":evidence_sha256,
        "structural":structural,"repair_lineage":repairs});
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
    renderers: Vec<EffectRenderer>,
    dependency_sha256: String,
    plans: BTreeMap<String, String>,
}
impl PublicationApproval {
    pub fn book(&self) -> &Path {
        &self.snapshot.root
    }

    /// The page order, revisions and trim dimensions covered by this approval.
    pub fn book_index(&self) -> &builder_render::Book {
        &self.snapshot.book
    }

    /// Modification time of the approved index for EPUB publication metadata.
    pub fn index_modified(&self) -> Option<std::time::SystemTime> {
        self.snapshot.index_modified
    }

    pub(crate) fn snapshot(&self) -> &Snapshot {
        &self.snapshot
    }

    pub(crate) fn supplement_digest(&self, name: &str) -> Option<&str> {
        self.plans.get(name).map(String::as_str)
    }

    pub(crate) fn read_approved_map<T: DeserializeOwned>(
        &self,
        page: &builder_render::ComposedPage,
    ) -> Result<T> {
        let expected = self
            .plans
            .get(&page.text_map)
            .context("Approved text map is missing")?;
        let path = self.snapshot.path(&page.text_map)?;
        let bytes = builder_render::raster::verified_reader(&path, expected)?;
        model::read_json_from(std::io::BufReader::new(bytes), &path)
    }

    /// Deliver the omitted region's native rectangle while verifying a publication derivative.
    pub fn visit_omitted_text(
        &self,
        page_index: usize,
        visit: impl FnMut(
            &str,
            builder_render::InkBounds,
            &builder_render::raster::Raster,
            [u32; 2],
        ) -> Result<()>,
    ) -> Result<()> {
        let page = self
            .snapshot
            .book
            .pages
            .get(page_index)
            .context("Unknown publication page")?;
        let map = self.read_approved_map(page)?;
        crate::verify::visit_omitted_text(
            &self.snapshot,
            page,
            &map,
            self.renderers[page_index],
            visit,
        )
    }

    pub fn check_current(&self) -> Result<()> {
        self.snapshot.finish()?;
        // An approval covers both editions, including pages an export has already written.
        for page in &self.snapshot.book.pages {
            model::match_hash(&self.snapshot, &page.clean, &page.clean_sha256)?;
            model::match_hash(&self.snapshot, &page.lettered, &page.lettered_sha256)?;
        }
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
    let (proof, renderers) = verify_complete(&snapshot)?;
    check_publication(&project, &snapshot, &proof)?;
    let dependency_sha256 = digest(&deps)?;
    Ok(PublicationApproval {
        project,
        snapshot,
        renderers,
        dependency_sha256,
        plans: deps.plans,
    })
}
