//! File-backed exchange between a book project and its image-generation host.
mod artifact;
mod cast;
mod cast_gate;
mod cast_types;
mod cast_variants;
mod human_review;
mod local;
mod page_types;
mod pages;
mod provider;
mod reference_plan;
mod storage;
pub mod story_geometry;
pub mod types;
mod upstream;

use anyhow::{Result, bail, ensure};
use serde_json::{Value, json};
use std::path::Path;
use storage::{bounded, content, document, sha, timestamp, with_ledger};
use types::{Job, Ledger, Observation, RenderJobRequest, State};

pub use artifact::accept;
pub use cast::{cast_list, cast_register, cast_review};
pub use human_review::{approval_packet, human_approve};
pub use local::submit_local;
pub use pages::{page_assets, page_preflight, page_prepare};
pub use provider::provider_request;
pub use reference_plan::cast_reference_plan;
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

fn valid_hash(h: &str) -> bool {
    h.len() == 64
        && h.bytes()
            .all(|b| b.is_ascii_digit() || (b'a'..=b'f').contains(&b))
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
        req.revision > 0 && !req.prompt.trim().is_empty() && req.prompt.len() <= 64_000,
        "Missing revision or invalid prompt length"
    );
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
    ensure!(
        req.budget.book_images > 0 && req.budget.chapter_images > 0,
        "Image budget is exhausted"
    );
    ensure!(
        req.budget.max_attempts > 0 && req.budget.max_attempts <= 10,
        "Choose one to ten bounded attempts"
    );
    ensure!(
        req.budget
            .max_parallel_images
            .is_none_or(|limit| (1..=16).contains(&limit)),
        "Choose one to sixteen concurrent images"
    );
    for cap in [req.budget.max_cost_usd, req.budget.max_image_cost_usd]
        .into_iter()
        .flatten()
    {
        ensure!(cap.is_finite() && cap >= 0.0, "Invalid image cost limit");
    }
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
        ensure!(
            valid_id(&r.role) && valid_hash(&r.sha256),
            "Invalid reference binding"
        );
        let path = content(root, &r.path)?;
        ensure!(
            sha(&bounded(&path, 128 << 20)?) == r.sha256,
            "Reference bytes changed for {}",
            r.path
        );
    }
    Ok(())
}

fn same_scope(r: &RenderJobRequest, q: &RenderJobRequest) -> bool {
    let character_sheet = Some(types::Intent::CharacterSheet);
    q.project_id == r.project_id
        && q.chapter == r.chapter
        && q.scene == r.scene
        && q.page == r.page
        && (q.intent == character_sheet) == (r.intent == character_sheet)
        && (r.intent != character_sheet || q.cast_ids == r.cast_ids)
        && (q.panel == r.panel || q.panel.is_none() || r.panel.is_none())
}

pub(crate) fn current(l: &Ledger, id: &str) -> Result<Job> {
    let j = l
        .jobs
        .get(id)
        .ok_or_else(|| anyhow::anyhow!("Unknown job {id}"))?;
    let r = &j.request;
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
    ensure!(
        !stale && !planned_stale,
        "A newer page revision superseded this request"
    );
    Ok(j.clone())
}

fn prepare_request(req: RenderJobRequest, l: &mut Ledger, root: &Path) -> Result<Job> {
    let hash = sha(&serde_json::to_vec(&req)?);
    if let Some(job) = l.jobs.get(&req.job_id) {
        ensure!(
            job.request_sha256 == hash,
            "Job ID already binds a different request"
        );
        if req.intent.is_some() || req.cast_ids.is_some() {
            check_request(&req, root)?;
            cast_gate::instructions(&req, l, root)?;
        }
        return current(l, &req.job_id);
    }
    check_request(&req, root)?;
    cast_gate::instructions(&req, l, root)?;
    let job = Job {
        prompt_sha256: sha(req.prompt.as_bytes()),
        request: req,
        request_sha256: hash,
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
    with_ledger(project, true, |l, root, _| {
        Ok(serde_json::to_value(prepare_request(req, l, root)?)?)
    })
}

pub fn list(project: &Path) -> Result<Value> {
    with_ledger(project, false, |l, _, _| Ok(json!({"jobs":l.jobs})))
}

pub(crate) fn reserve(l: &Ledger, j: &Job) -> Result<()> {
    let mut book_count = 0u64;
    let mut chapter_count = 0u64;
    let budget = &j.request.budget;
    let now = timestamp()?;
    ensure!(
        budget.deadline_unix_s.is_none_or(|t| now < t),
        "Image deadline has passed"
    );
    let (mut book_limit, mut chapter_limit) = (budget.book_images, budget.chapter_images);
    let mut total_cost = 0.0f64;
    let mut cost_cap = budget.max_cost_usd;
    let mut unknown_spend = false;
    let mut active_count = 0u32;
    let mut parallel_limit = budget.max_parallel_images.unwrap_or(1);
    for other in l
        .jobs
        .values()
        .filter(|other| other.request.project_id == j.request.project_id)
    {
        let b = &other.request.budget;
        book_limit = book_limit.min(b.book_images);
        if let Some(cap) = b.max_cost_usd {
            cost_cap = Some(cost_cap.map_or(cap, |prev| prev.min(cap)));
        }
        if other.attempt > 0 {
            let expected = b.max_image_cost_usd;
            let actual = other
                .result
                .as_ref()
                .and_then(|v| v.pointer("/receipt/cost_usd"))
                .and_then(Value::as_f64);
            let previous = other.attempt.saturating_sub(1);
            if let Some(value) = actual.or(expected) {
                total_cost += value;
            } else {
                unknown_spend = true;
            }
            if previous > 0 {
                if let Some(limit) = expected {
                    total_cost += limit * f64::from(previous);
                } else {
                    unknown_spend = true;
                }
            }
        }
        book_count += u64::from(other.attempt);
        if other.request.chapter == j.request.chapter {
            chapter_limit = chapter_limit.min(b.chapter_images);
            chapter_count += u64::from(other.attempt);
        }
        match other.state {
            State::UnknownOutcome | State::CancelRequested => {
                bail!("Another image submission is unresolved");
            }
            State::SubmissionIntent | State::Submitted | State::Running => {
                ensure!(
                    !same_scope(&j.request, &other.request),
                    "Another image submission for the same scope is unresolved"
                );
                active_count += 1;
                parallel_limit = parallel_limit.min(b.max_parallel_images.unwrap_or(1));
            }
            _ => {}
        }
    }
    ensure!(
        active_count < parallel_limit,
        "Another image submission is unresolved and the concurrent image limit is reached"
    );
    ensure!(
        book_count < u64::from(book_limit) && chapter_count < u64::from(chapter_limit),
        "Book or chapter image-count budget exhausted"
    );
    if let Some(cap) = cost_cap {
        let amount = budget.max_image_cost_usd.ok_or_else(|| {
            anyhow::anyhow!(
                "A priced route or an explicit upper bound is required to enforce the cost budget"
            )
        })?;
        ensure!(
            !unknown_spend && total_cost + amount <= cap,
            "Book cost budget unavailable or exhausted"
        );
    }
    Ok(())
}

pub(crate) fn observed(project: &Path, id: &str, obs: Observation, strict: bool) -> Result<Job> {
    with_ledger(project, true, |l, root, _| {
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
        if let Some(handle) = &obs.handle {
            ensure!(
                !handle.is_empty()
                    && handle.len() <= 512
                    && !handle.contains("://")
                    && !handle.chars().any(char::is_control),
                "Invalid opaque handle"
            );
            if let Some(old) = &job.handle {
                ensure!(old == handle, "Observation changed an existing handle");
            }
        }
        use State::*;
        if job.state == obs.state {
            ensure!(!strict, "This attempt has already been reserved");
        } else {
            match (job.state, obs.state) {
                (Prepared | Failed, SubmissionIntent) => {
                    ensure!(
                        job.attempt < job.request.budget.max_attempts,
                        "Attempt budget exhausted"
                    );
                    check_request(&job.request, root)?;
                    cast_gate::instructions(&job.request, l, root)?;
                    reserve(l, &job)?;
                    job.attempt += 1;
                    job.handle = None;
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
        if obs.state != job.state || obs.handle != job.handle {
            job.history.push(json!({"previous":job.state,"observed":obs.state,"attempt":job.attempt,"previous_handle":job.handle,"handle":obs.handle,"unix_s":timestamp()?}));
        }
        if obs.handle.is_some() {
            job.handle = obs.handle;
        }
        job.state = obs.state;
        job.updated_unix_s = timestamp()?;
        l.jobs.insert(id.to_owned(), job.clone());
        Ok(job)
    })
}

pub fn reconcile(project: &Path, job_id: &str, observation_json: &Path) -> Result<Value> {
    let obs = document(observation_json)?;
    Ok(serde_json::to_value(observed(
        project, job_id, obs, false,
    )?)?)
}
