//! Resolve operator-owned identity locks before a drawing request can leave the project.
use crate::cast_types::{Decision, Intent};
use crate::storage::{bounded, content, document, sha, timestamp, with_ledger};
use crate::types::{Job, Ledger, RenderJobRequest, State};
use anyhow::{Context, Result, ensure};
use serde::{Deserialize, Serialize, de::DeserializeOwned};
use serde_json::{Value, json};
use std::collections::{BTreeMap, BTreeSet};
use std::fs;
use std::io::ErrorKind;
use std::path::Path;

#[derive(Deserialize)]
struct Entry {
    character: String,
    role: String,
    sha256: String,
    locked: bool,
    valid_from: Option<String>,
    valid_until: Option<String>,
}

#[derive(Clone, Debug, Deserialize, Serialize, PartialEq, Eq)]
pub(crate) struct Binding {
    registry_sha256: String,
    locks: BTreeMap<String, BTreeSet<String>>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    override_sha256: Option<String>,
}

#[derive(Debug, Deserialize, Serialize)]
pub(crate) struct Override {
    request_sha256: String,
    registry_sha256: String,
    human_id: String,
    reason: String,
    recorded_unix_s: u64,
}

#[derive(Deserialize)]
struct Pointer {
    revision: String,
}

type Locks = BTreeMap<String, BTreeSet<String>>;

fn range(from: Option<&str>, until: Option<&str>) -> Result<(Option<u64>, Option<u64>)> {
    let parse = |value: &str| -> Result<u64> {
        ensure!(
            !value.is_empty() && value.bytes().all(|byte| byte.is_ascii_digit()),
            "Identity lock bounds must be positive story positions"
        );
        let position = value.parse::<u64>()?;
        ensure!(position > 0, "Identity lock bounds must be positive");
        Ok(position)
    };
    let from = from.map(parse).transpose()?;
    let until = until.map(parse).transpose()?;
    ensure!(
        from.zip(until).is_none_or(|(from, until)| from <= until),
        "Identity lock validity begins after it ends"
    );
    Ok((from, until))
}

pub fn validate_identity_window(from: Option<&str>, until: Option<&str>) -> Result<()> {
    range(from, until)?;
    Ok(())
}

fn read_registry<T: DeserializeOwned>(root: &Path) -> Result<(String, T)> {
    let pointer: Pointer = document(&content(root, "references/history/current.json")?)?;
    ensure!(
        crate::valid_hash(&pointer.revision),
        "Invalid reference registry revision"
    );
    let path = format!("references/history/revisions/{}.json", pointer.revision);
    let bytes = bounded(&content(root, &path)?, 8 << 20)?;
    ensure!(
        sha(&bytes) == pointer.revision,
        "Reference registry revision failed integrity verification"
    );
    let entries = serde_json::from_slice(&bytes).context("Invalid reference registry")?;
    Ok((pointer.revision, entries))
}

/// Move legacy registrations to an unused machine ID in a new registry revision.
pub fn rekey_reference(project: &Path, from: &str, to: &str) -> Result<Value> {
    crate::validate_cast_id(to)?;
    ensure!(
        !from.trim().is_empty() && !crate::valid_id(from),
        "Select the exact legacy character ID from reference list"
    );
    let root = project
        .canonicalize()
        .context("Cannot find the project directory")?;
    ensure!(root.is_dir(), "The project must be a directory");
    let history = root.join("references/history");
    let revisions = history.join("revisions");
    ensure!(
        history.canonicalize()? == history && revisions.canonicalize()? == revisions,
        "Reference history must stay in the project registry directory"
    );
    let (previous, mut entries) = read_registry::<Vec<Value>>(&root)?;
    ensure!(
        !entries.iter().any(|entry| entry["character"] == to),
        "Character ID {to} is already used by a reference"
    );
    let mut moved = 0;
    for record in entries
        .iter_mut()
        .filter(|entry| entry["character"] == from)
    {
        let entry: Entry = serde_json::from_value(record.clone())
            .context("Invalid legacy reference registration")?;
        ensure!(
            crate::valid_hash(&entry.sha256),
            "Invalid legacy reference digest"
        );
        let path = content(&root, &format!("assets/sha256/{}", entry.sha256))?;
        ensure!(
            sha(&bounded(&path, crate::cast::MAX_SHEET_BYTES)?) == entry.sha256,
            "Legacy reference bytes failed integrity verification"
        );
        if entry.locked && entry.role == "identity" {
            validate_identity_window(entry.valid_from.as_deref(), entry.valid_until.as_deref())?;
        }
        record["character"] = json!(to);
        moved += 1;
    }
    ensure!(moved > 0, "No registrations match the legacy character ID");
    with_ledger(&root, false, |ledger, _, _| {
        ensure!(
            !ledger.cast.values().any(|cast| cast.contains_key(to))
                && !ledger.jobs.values().any(|job| {
                    job.request
                        .cast_ids
                        .as_ref()
                        .is_some_and(|ids| ids.iter().any(|id| id == to))
                }),
            "Character ID {to} is already used by a cast sheet or drawing request"
        );
        let revision = builder_store::publish(&history, &entries, Some(&previous))?;
        Ok(
            json!({"from":from,"to":to,"moved":moved,"previous_revision":previous,"revision":revision}),
        )
    })
}

fn current_locks(req: &RenderJobRequest, root: &Path) -> Result<Option<(String, Locks)>> {
    let ids = req.cast_ids.as_deref().unwrap_or_default();
    if ids.is_empty() {
        return Ok(None);
    }
    match fs::symlink_metadata(root.join("references/history/current.json")) {
        Ok(_) => {}
        Err(error) if error.kind() == ErrorKind::NotFound => return Ok(None),
        Err(error) => return Err(error.into()),
    }
    let (revision, entries) = read_registry::<Vec<Entry>>(root)?;
    let mut locks = Locks::new();
    for entry in entries
        .into_iter()
        .filter(|e| e.locked && e.role == "identity" && ids.contains(&e.character))
    {
        ensure!(
            crate::valid_hash(&entry.sha256),
            "Invalid locked identity digest for {}",
            entry.character
        );
        let (from, until) = range(entry.valid_from.as_deref(), entry.valid_until.as_deref())
            .with_context(|| format!("Invalid identity lock window for {}", entry.character))?;
        if from.is_some() || until.is_some() {
            let position = req.story_position.filter(|n| *n > 0).with_context(|| {
                format!(
                    "Set story_position for the identity lock on {}",
                    entry.character
                )
            })?;
            if from.is_some_and(|from| position < from)
                || until.is_some_and(|until| position > until)
            {
                continue;
            }
        }
        locks
            .entry(entry.character)
            .or_default()
            .insert(entry.sha256);
    }
    Ok((!locks.is_empty()).then_some((revision, locks)))
}

fn identity(role: &str) -> bool {
    matches!(role, "identity" | "cast_identity")
}

fn derive_from_job(job: &Job, req: &RenderJobRequest, cast: &str, digest: &str) -> bool {
    if job.state != State::Succeeded
        || job.request.intent != Some(Intent::CharacterSheet)
        || job.request.project_id != req.project_id
        || job
            .request
            .cast_ids
            .as_deref()
            .is_none_or(|ids| ids.len() != 1 || ids[0] != cast)
    {
        return false;
    }
    job.result.as_ref().is_some_and(|result| {
        let receipt = &result["receipt"];
        receipt["file_sha256"] == digest
            && receipt["original"] == true
            && receipt["request_sha256"] == job.request_sha256
            && matches!(
                receipt["evidence"].as_str(),
                Some("host_reported" | "local_service_reported")
            )
    })
}

fn latest_sheet<'a>(
    req: &RenderJobRequest,
    ledger: &'a Ledger,
    cast: &str,
) -> Option<&'a crate::cast_types::Revision> {
    ledger
        .cast
        .get(&req.project_id)?
        .get(cast)?
        .iter()
        .rev()
        .find(|version| {
            version.review.as_ref().is_some_and(|review| {
                review.decision == Decision::Accept && crate::cast_variants::reviewed(review)
            })
        })
}

fn ancestry(
    req: &RenderJobRequest,
    ledger: &Ledger,
    root: &Path,
    cast: &str,
    digest: &str,
    locks: &BTreeSet<String>,
) -> Result<BTreeSet<String>> {
    Trace {
        request: req,
        ledger,
        root,
        cast,
        locks,
        active: BTreeSet::new(),
        known: BTreeMap::new(),
    }
    .find(digest)
}

struct Trace<'a> {
    request: &'a RenderJobRequest,
    ledger: &'a Ledger,
    root: &'a Path,
    cast: &'a str,
    locks: &'a BTreeSet<String>,
    active: BTreeSet<String>,
    known: BTreeMap<String, BTreeSet<String>>,
}

impl Trace<'_> {
    fn find(&mut self, digest: &str) -> Result<BTreeSet<String>> {
        if self.locks.contains(digest) {
            return Ok(BTreeSet::from([digest.to_owned()]));
        }
        if let Some(known) = self.known.get(digest) {
            return Ok(known.clone());
        }
        ensure!(
            self.active.len() < 64,
            "Identity derivative ancestry exceeds the supported depth"
        );
        if !self.active.insert(digest.to_owned()) {
            return Ok(BTreeSet::new());
        }
        let matched = self.parents(digest)?;
        self.active.remove(digest);
        self.known.insert(digest.to_owned(), matched.clone());
        Ok(matched)
    }

    fn parents(&mut self, digest: &str) -> Result<BTreeSet<String>> {
        let request = self.request;
        let ledger = self.ledger;
        let cast = self.cast;
        let root = self.root;
        let mut matched = BTreeSet::new();
        if let Some(sheet) = latest_sheet(request, ledger, cast) {
            for view in &sheet.sheet.views {
                if let Some(variants) = &view.variants {
                    for rendition in [&variants.color, &variants.monochrome] {
                        if rendition.sha256 == digest && rendition.source_sha256 != digest {
                            matched.extend(self.find(&rendition.source_sha256)?);
                        }
                    }
                }
            }
        }
        for job in ledger
            .jobs
            .values()
            .filter(|j| derive_from_job(j, request, cast, digest))
        {
            let path = job
                .result
                .as_ref()
                .and_then(|record| record["original"].as_str())
                .context("Accepted identity derivative has no retained original")?;
            ensure!(
                sha(&bounded(
                    &content(root, path)?,
                    crate::cast::MAX_SHEET_BYTES
                )?) == digest,
                "Accepted identity derivative no longer matches its original"
            );
            let mut family = BTreeSet::new();
            for reference in job
                .request
                .references
                .iter()
                .filter(|rf| identity(&rf.role))
            {
                let parent = self.find(&reference.sha256)?;
                if parent.is_empty() {
                    family.clear();
                    break;
                }
                family.extend(parent);
            }
            matched.extend(family);
        }
        Ok(matched)
    }
}

fn verify_locks(req: &RenderJobRequest, ledger: &Ledger, root: &Path, locks: &Locks) -> Result<()> {
    if req.intent != Some(Intent::CharacterSheet) {
        for reference in req.references.iter().filter(|rf| rf.role == "identity") {
            let mut matches_lock = false;
            for (cast, expected) in locks {
                if !ancestry(req, ledger, root, cast, &reference.sha256, expected)?.is_empty() {
                    matches_lock = true;
                    break;
                }
            }
            ensure!(
                matches_lock,
                "identity_reference_conflict: bind supplementary identity images to an applicable locked identity"
            );
        }
    }
    for (cast, expected) in locks {
        let mut matches = BTreeSet::new();
        let sheet = latest_sheet(req, ledger, cast);
        if let Some(sheet) = sheet {
            ensure!(
                crate::cast::sheet_hash(&sheet.sheet)? == sheet.sheet_sha256,
                "Reviewed identity sheet digest changed"
            );
        }
        for reference in req.references.iter().filter(|rf| identity(&rf.role)) {
            let sheet_image = sheet.is_some_and(|sheet| {
                sheet.sheet.views.iter().any(|view| {
                    crate::cast_gate::identity_asset(view, req.preserve_color).is_ok_and(
                        |(path, hash)| {
                            path == reference.path.as_str() && hash == reference.sha256.as_str()
                        },
                    )
                })
            });
            if req.intent != Some(Intent::CharacterSheet) && !sheet_image {
                continue;
            }
            let matched = ancestry(req, ledger, root, cast, &reference.sha256, expected)?;
            ensure!(
                !matched.is_empty(),
                "identity_reference_conflict: use a locked identity or its accepted derivative for {cast}"
            );
            matches.extend(matched);
        }
        ensure!(
            &matches == expected,
            "identity_reference_conflict: attach each applicable locked identity for {cast}, or record an operator override for this request"
        );
    }
    Ok(())
}

pub(crate) fn resolve(
    req: &RenderJobRequest,
    ledger: &Ledger,
    root: &Path,
) -> Result<Option<Binding>> {
    let Some((registry_sha256, locks)) = current_locks(req, root)? else {
        return Ok(None);
    };
    let request_sha256 = sha(&serde_json::to_vec(req)?);
    let key = format!("{request_sha256}:{registry_sha256}");
    let override_sha256 = match ledger.identity_overrides.get(&key) {
        Some(approved)
            if approved.request_sha256 == request_sha256
                && approved.registry_sha256 == registry_sha256 =>
        {
            Some(sha(&serde_json::to_vec(approved)?))
        }
        _ => {
            verify_locks(req, ledger, root, &locks)?;
            None
        }
    };
    Ok(Some(Binding {
        registry_sha256,
        locks,
        override_sha256,
    }))
}

pub(crate) fn require_current(job: &Job, ledger: &Ledger, root: &Path) -> Result<()> {
    let latest = resolve(&job.request, ledger, root)?;
    let equivalent = match (&job.identity_authority, &latest) {
        (None, None) => true,
        (Some(previous), Some(latest)) => {
            previous.locks == latest.locks && previous.override_sha256 == latest.override_sha256
        }
        _ => false,
    };
    ensure!(
        equivalent,
        "identity_reference_conflict: identity authority changed after preparation; prepare a new request revision"
    );
    Ok(())
}

/// Record a human-approved exception for the exact request and identity registry revision.
pub fn approve_identity_override(
    project: &Path,
    manifest: &Path,
    human_id: &str,
    reason: &str,
) -> Result<Value> {
    let req: RenderJobRequest = document(manifest)?;
    ensure!(
        crate::valid_id(human_id) && crate::cast::text(reason),
        "Record the approving person's identifier and their reason"
    );
    with_ledger(project, true, |ledger, root, _| {
        crate::check_request(&req, root)?;
        crate::cast_gate::instructions(&req, ledger, root)?;
        let (registry_sha256, _) = current_locks(&req, root)?
            .context("There is no applicable identity lock for this request")?;
        ensure!(
            req.references
                .iter()
                .any(|reference| identity(&reference.role)),
            "An override needs an explicit replacement identity reference"
        );
        let request_sha256 = sha(&serde_json::to_vec(&req)?);
        let key = format!("{request_sha256}:{registry_sha256}");
        if let Some(previous) = ledger.identity_overrides.get(&key) {
            ensure!(
                previous.human_id == human_id && previous.reason == reason,
                "This exact scope already has an operator decision"
            );
            return Ok(serde_json::to_value(previous)?);
        }
        let override_record = Override {
            request_sha256: request_sha256.clone(),
            registry_sha256,
            human_id: human_id.to_owned(),
            reason: reason.to_owned(),
            recorded_unix_s: timestamp()?,
        };
        let value = json!(override_record);
        ledger.identity_overrides.insert(key, override_record);
        Ok(value)
    })
}
