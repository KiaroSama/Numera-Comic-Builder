//! File-backed exchange between a book project and its image-generation host.
mod art_review;
mod artifact;
mod authority;
mod cast;
mod cast_gallery;
mod cast_gate;
mod cast_types;
mod cast_variants;
pub use cast_variants::sheet_chroma;
mod human_review;
mod local;
mod page_types;
mod pages;
mod provider;
mod quota;
mod reference_plan;
mod storage;
mod storage_report;
pub mod story_geometry;
pub mod types;
mod upstream;

use anyhow::{Context, Result, bail, ensure};
use serde_json::{Value, json};
use std::{fmt, path::Path};
use storage::{bounded, content, document, sha, timestamp, update_ledger, with_ledger};
use types::{Job, Ledger, Observation, RenderJobRequest, State};

pub use art_review::art_review;
pub use artifact::accept;
pub use authority::{approve_identity_override, rekey_reference, validate_identity_window};
pub use cast::{cast_list, cast_register, cast_review};
pub use cast_gallery::cast_review_gallery;
pub use human_review::{approval_packet, human_approve};
pub use local::{UnresolvedSubmission, submit_local};
pub use pages::{page_assets, page_preflight, page_prepare};
pub use provider::{ProviderPreflightError, provider_request};
pub use quota::{budget_status, configure_budget};
pub use reference_plan::cast_reference_plan;
pub use storage_report::storage_report;
pub use story_geometry::geometry_recipe;
pub use upstream::{beat_brief, layout_template};

fn valid_id(id: &str) -> bool {
    !id.is_empty()
        && id.len() <= 128
        && id
            .bytes()
            .all(|v| v.is_ascii_alphanumeric() || b"_-.".contains(&v))
        && id != "."
        && id != ".."
}

/// Check the machine ID shared by reference registration, cast records and drawing requests.
pub fn validate_cast_id(id: &str) -> Result<()> {
    ensure!(
        valid_id(id),
        "Invalid character ID. Use 1 to 128 ASCII letters, digits, periods, underscores or hyphens, such as traveller-1."
    );
    Ok(())
}

fn valid_hash(h: &str) -> bool {
    h.len() == 64
        && h.bytes()
            .all(|b| b.is_ascii_digit() || (b'a'..=b'f').contains(&b))
}

const MAX_PROMPT_BYTES: usize = 64_000;

#[derive(Debug)]
struct PromptTooLong(usize);

impl fmt::Display for PromptTooLong {
    fn fmt(&self, out: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(
            out,
            "Drawing prompt is {} UTF-8 bytes. The limit is {MAX_PROMPT_BYTES} UTF-8 bytes.",
            self.0
        )
    }
}

impl std::error::Error for PromptTooLong {}

fn check_prompt_size(prompt: &str) -> Result<()> {
    if prompt.len() > MAX_PROMPT_BYTES {
        return Err(PromptTooLong(prompt.len()).into());
    }
    Ok(())
}

fn check_reference(reference: &types::Reference, root: &Path) -> Result<()> {
    ensure!(
        valid_id(&reference.role) && valid_hash(&reference.sha256),
        "Invalid reference binding"
    );
    let path = content(root, &reference.path)?;
    ensure!(
        sha(&bounded(&path, 128 << 20)?) == reference.sha256,
        "Reference bytes changed for {}",
        reference.path
    );
    Ok(())
}

fn check_request(req: &RenderJobRequest, root: &Path) -> Result<()> {
    for s in [
        &req.job_id,
        &req.project_id,
        &req.chapter,
        &req.scene,
        &req.page,
        &req.provider_id,
    ] {
        ensure!(
            valid_id(s),
            "Invalid job, book, scene, page or provider identifier"
        );
    }
    if let Some(style) = req.style_preset.as_deref() {
        upstream::style(style)?;
    }
    if let Some(s) = &req.panel {
        ensure!(valid_id(s), "Invalid panel identifier");
    }
    ensure!(
        req.story_position.is_none_or(|position| position > 0),
        "Story position must be positive"
    );
    ensure!(req.revision > 0, "Revision must be positive");
    ensure!(!req.prompt.trim().is_empty(), "Drawing prompt is required");
    check_prompt_size(&req.prompt)?;
    ensure!(
        !req.route_model_id.trim().is_empty() && req.route_model_id.len() <= 256,
        "Missing or invalid route model"
    );
    for h in [&req.source_sha256, &req.bible_sha256, &req.layout_sha256] {
        ensure!(valid_hash(h), "Invalid plan digest");
    }
    if req.provider_id == "openai" {
        ensure!(
            req.canonical_model_id.as_deref() == Some("gpt-image-2.6-sunburst"),
            "Expected the canonical Sunburst image model"
        );
    }
    if req.provider_id == "google" {
        ensure!(
            req.canonical_model_id.as_deref() == Some("gemini-3.1-flash-image"),
            "Expected the canonical Gemini image model"
        );
    }
    ensure!(
        req.canvas.width > 0
            && req.canvas.height > 0
            && u64::from(req.canvas.width) * u64::from(req.canvas.height) <= 48_000_000,
        "Unsupported canvas dimensions"
    );
    quota::validate_budget(&req.budget)?;
    if !req.references.is_empty() {
        ensure!(
            pages::reference_capacity(req).is_some_and(|max| max >= req.references.len()),
            "Reference support or capacity is unverified for this route"
        );
    }
    ensure!(
        req.capabilities.generation != types::Support::Unsupported
            && req.capabilities.original_retrieval != types::Support::Unsupported,
        "Route lacks image generation or original artifact retrieval"
    );
    ensure!(req.references.len() <= 64, "Too many reference bindings");
    for r in &req.references {
        check_reference(r, root)?;
    }
    Ok(())
}

fn same_scope(r: &RenderJobRequest, q: &RenderJobRequest) -> bool {
    q.project_id == r.project_id && same_book_scope(r, q)
}

fn same_book_scope(r: &RenderJobRequest, q: &RenderJobRequest) -> bool {
    let character_sheet = Some(types::Intent::CharacterSheet);
    q.chapter == r.chapter
        && q.scene == r.scene
        && q.page == r.page
        && (q.intent == character_sheet) == (r.intent == character_sheet)
        && (r.intent != character_sheet || q.cast_ids == r.cast_ids)
        && (q.panel == r.panel || q.panel.is_none() || r.panel.is_none())
}

fn superseded(l: &Ledger, r: &RenderJobRequest) -> bool {
    let stale = l.jobs.values().any(|other| {
        let q = &other.request;
        q.revision > r.revision && same_scope(r, q)
    });
    let planned_stale = r.intent != Some(types::Intent::CharacterSheet)
        && l.page_plans.values().any(|p| {
            p.project_id == r.project_id
                && p.chapter == r.chapter
                && p.scene == r.scene
                && p.page_id == r.page
                && p.revision > r.revision
        });
    stale || planned_stale
}

pub(crate) fn current(l: &Ledger, id: &str) -> Result<Job> {
    let j = l
        .jobs
        .get(id)
        .with_context(|| format!("Unknown job {id}"))?;
    ensure!(
        !superseded(l, &j.request),
        "A newer page revision superseded this request"
    );
    Ok(j.clone())
}

fn prepare_request(req: RenderJobRequest, l: &mut Ledger, root: &Path) -> Result<Job> {
    prepare_request_with_checks(req, l, root, &mut human_review::Verification::default())
}

fn prepare_request_with_checks(
    req: RenderJobRequest,
    l: &mut Ledger,
    root: &Path,
    checks: &mut human_review::Verification,
) -> Result<Job> {
    let hash = sha(&serde_json::to_vec(&req)?);
    if let Some(job) = l.jobs.get(&req.job_id) {
        ensure!(
            job.request_sha256 == hash,
            "Job ID already binds a different request"
        );
        let job = current(l, &req.job_id)?;
        if req.intent.is_some() || req.cast_ids.is_some() {
            check_request(&req, root)?;
            if matches!(job.state, State::Prepared | State::Failed) {
                upstream::effective_prompt_with_checks(&req, l, root, checks)?;
            } else {
                // Replaying an already reserved or closed attempt only returns its saved state.
                cast_gate::instructions_with_checks(&req, l, root, checks)?;
            }
        }
        authority::require_current(&job, l, root)?;
        return Ok(job);
    }
    check_request(&req, root)?;
    quota::check_identity(l, &req)?;
    provider::check_transport(&req, root)?;
    upstream::effective_prompt_with_checks(&req, l, root, checks)?;
    let identity_authority = authority::resolve(&req, l, root)?;
    quota::bind(l, root, &req)?;
    let job = Job {
        prompt_sha256: sha(req.prompt.as_bytes()),
        request: req,
        request_sha256: hash,
        identity_authority,
        state: State::Prepared,
        attempt: 0,
        updated_unix_s: timestamp()?,
        handle: None,
        result: None,
        history: Vec::new(),
    };
    let id = job.request.job_id.clone();
    l.jobs.insert(id.clone(), job);
    current(l, &id)
}

pub fn prepare(project: &Path, request_json: &Path) -> Result<Value> {
    let req: RenderJobRequest = document(request_json)?;
    update_ledger(project, |l, root, _| {
        let is_new = !l.jobs.contains_key(&req.job_id);
        let job = prepare_request(req, l, root)?;
        Ok((serde_json::to_value(job)?, is_new))
    })
}

pub fn list(project: &Path) -> Result<Value> {
    with_ledger(project, false, |l, _, _| Ok(json!({"jobs":l.jobs})))
}

pub(crate) fn validate_handle(handle: &str) -> Result<()> {
    ensure!(
        !handle.trim().is_empty()
            && handle.len() <= 512
            && !handle.contains("://")
            && !handle.chars().any(char::is_control),
        "Invalid opaque handle"
    );
    Ok(())
}

pub(crate) fn observed(project: &Path, id: &str, obs: Observation, strict: bool) -> Result<Job> {
    update_ledger(project, |l, root, _| {
        use State::*;
        let mut job = if obs.state == State::SubmissionIntent {
            current(l, id)?
        } else {
            l.jobs
                .get(id)
                .cloned()
                .ok_or_else(|| anyhow::anyhow!("Unknown job {id}"))?
        };
        ensure!(
            job.request_sha256 == obs.request_sha256,
            "Observation targets a different request"
        );
        let reserving = matches!(job.state, Prepared | Failed) && obs.state == SubmissionIntent;
        let attempt = if reserving {
            job.attempt
                .checked_add(1)
                .context("Attempt count exhausted")?
        } else {
            job.attempt
        };
        ensure!(
            obs.attempt.map_or(attempt <= 1, |number| number == attempt),
            "Observation must identify attempt {attempt}"
        );
        if let Some(handle) = &obs.handle {
            validate_handle(handle)?;
            if !reserving && let Some(old) = &job.handle {
                ensure!(old == handle, "Observation changed an existing handle");
            }
        }
        if job.state == obs.state {
            ensure!(!strict, "This attempt has already been reserved");
            if obs.handle.is_none() || obs.handle == job.handle {
                return Ok((job, false));
            }
        } else {
            match (job.state, obs.state) {
                (Prepared | Failed, SubmissionIntent) => {
                    check_request(&job.request, root)?;
                    provider::check_submission(&job.request, root)?;
                    upstream::effective_prompt(&job.request, l, root)?;
                    authority::require_current(&job, l, root)?;
                    quota::reserve(l, &job, root)?;
                }
                (
                    SubmissionIntent,
                    Submitted | Running | UnknownOutcome | Failed | CancelRequested,
                )
                | (Submitted, Running | UnknownOutcome | Failed | CancelRequested)
                | (Running, UnknownOutcome | Failed | CancelRequested)
                | (UnknownOutcome, Submitted | Running | Failed | CancelRequested | Cancelled)
                | (CancelRequested, Cancelled | Running | UnknownOutcome | Failed)
                | (Prepared, Cancelled) => {}
                _ => bail!("Invalid job transition {:?} -> {:?}", job.state, obs.state),
            }
        }
        job.updated_unix_s = timestamp()?;
        job.history.push(json!({"previous":job.state,"observed":obs.state,"attempt":attempt,"previous_handle":job.handle,"handle":obs.handle,"unix_s":job.updated_unix_s}));
        job.attempt = attempt;
        if reserving || obs.handle.is_some() {
            job.handle = obs.handle;
        }
        job.state = obs.state;
        l.jobs.insert(id.to_owned(), job.clone());
        Ok((job, true))
    })
}

pub fn reconcile(project: &Path, job_id: &str, observation_json: &Path) -> Result<Value> {
    let obs = document(observation_json)?;
    Ok(serde_json::to_value(observed(
        project, job_id, obs, false,
    )?)?)
}
