//! Validate all panel references and create one page job or a set of independent panel jobs.
use crate::cast_types::Decision;
use crate::page_types::{Fit, PageSpec, Panel, Part, Plan, Rect};
use crate::storage::{bounded, content, document, sha, with_ledger};
use crate::types::{CastBinding, Intent, Ledger, Reference, RenderJobRequest, State, Support};
use crate::{
    PromptTooLong, cast_gate, check_request, current, prepare_request_with_checks, valid_hash,
    valid_id,
};
use anyhow::{Context, Result, ensure};
use serde_json::{Value, json};
use std::collections::{BTreeMap, BTreeSet};
use std::fmt::Write;
use std::path::Path;

pub(crate) fn reference_capacity(r: &RenderJobRequest) -> Option<usize> {
    let c = &r.capabilities;
    if c.reference_inputs != Support::Supported
        || c.evidence.as_deref().is_none_or(|s| s.trim().is_empty())
    {
        return None;
    }
    c.max_references.map(|n| match r.provider_id.as_str() {
        "google" | "openai" | "local" => n.min(64),
        _ => n.min(5),
    })
}

fn add_ref(out: &mut Vec<Reference>, r: &Reference, root: &Path) -> Result<()> {
    ensure!(
        valid_id(&r.role) && valid_hash(&r.sha256),
        "Invalid typed reference"
    );
    if let Some(old) = out
        .iter_mut()
        .find(|old| old.path == r.path || old.sha256 == r.sha256)
    {
        ensure!(
            old.sha256 == r.sha256,
            "Conflicting digests for reference {}",
            r.path
        );
        let promote = r.role == "cast_identity"
            || (r.role == "identity" && !matches!(old.role.as_str(), "identity" | "cast_identity"));
        if old.path != r.path {
            // Validate the alternate file before dropping it from the transport.
            crate::check_reference(if promote { &*old } else { r }, root)?;
        }
        if promote {
            *old = r.clone();
        }
    } else {
        out.push(r.clone());
    }
    Ok(())
}

fn intersect(a: Rect, b: Rect) -> bool {
    a[0] < b[0] + b[2] && b[0] < a[0] + a[2] && a[1] < b[1] + b[3] && b[1] < a[1] + a[3]
}

fn validate_panel(p: &Panel, base: &RenderJobRequest) -> Result<()> {
    ensure!(
        valid_id(&p.id) && !p.id.contains('.') && !p.prompt.trim().is_empty(),
        "Panel needs a valid ID and a drawing prompt"
    );
    let [x, y, w, h] = p.rect;
    ensure!(
        w > 0
            && h > 0
            && x.checked_add(w).is_some_and(|n| n <= base.canvas.width)
            && y.checked_add(h).is_some_and(|n| n <= base.canvas.height),
        "Panel {} is outside the canvas",
        p.id
    );
    Ok(())
}

fn references(
    p: &Panel,
    base: &RenderJobRequest,
    l: &Ledger,
    root: &Path,
) -> Result<Vec<Reference>> {
    let mut refs = Vec::new();
    for r in base.references.iter().chain(&p.references) {
        add_ref(&mut refs, r, root)?;
    }
    for b in &p.cast_bindings {
        let cast = l
            .cast
            .get(&base.project_id)
            .and_then(|c| c.get(&b.cast_id))
            .and_then(|v| {
                v.iter().rev().find(|v| {
                    v.review
                        .as_ref()
                        .is_some_and(|r| r.decision == Decision::Accept)
                })
            })
            .with_context(|| format!("Panel {} needs a reviewed sheet for {}", p.id, b.cast_id))?;
        for v in &cast.sheet.views {
            let (path, digest) = cast_gate::identity_asset(v, base.preserve_color)?;
            add_ref(
                &mut refs,
                &Reference {
                    role: "cast_identity".into(),
                    path: path.to_owned(),
                    sha256: digest.to_owned(),
                },
                root,
            )?;
        }
    }
    Ok(refs)
}

fn write_roles(
    prompt: &mut String,
    p: &Panel,
    base: &RenderJobRequest,
    forwarded: &[Reference],
    prefix: &str,
) -> Result<()> {
    for rf in base.references.iter().chain(&p.references) {
        let index = forwarded
            .iter()
            .position(|r| r.sha256 == rf.sha256)
            .context("Missing verified reference for panel role")?;
        writeln!(
            prompt,
            "{prefix}Reference {} for panel {}: role {}.",
            index + 1,
            p.id,
            rf.role
        )?;
    }
    Ok(())
}

fn set_cast(r: &mut RenderJobRequest, bind: Vec<CastBinding>) {
    r.cast_ids = Some(bind.iter().map(|b| b.cast_id.clone()).collect());
    r.cast_bindings = bind;
}

fn part(req: &RenderJobRequest, rect: Rect, crop: Option<Rect>, ids: Vec<String>) -> Result<Part> {
    Ok(Part {
        job_id: req.job_id.clone(),
        request_sha256: sha(&serde_json::to_vec(req)?),
        rect,
        crop,
        panel_ids: ids,
        reference_count: req.references.len(),
    })
}

pub(crate) fn check_crop([x, y, w, h]: Rect, width: u32, height: u32) -> Result<()> {
    ensure!(
        x.checked_add(w).is_some_and(|right| right <= width)
            && y.checked_add(h).is_some_and(|bottom| bottom <= height),
        "Cover crop exceeds the original canvas; replan the placement for its native dimensions"
    );
    Ok(())
}

pub(crate) fn check_native_placement(fit: Fit, part: &Part, width: u32, height: u32) -> Result<()> {
    let [_, _, frame_width, frame_height] = part.rect;
    match fit {
        Fit::Exact => ensure!(
            width == frame_width && height == frame_height,
            "Native source and destination dimensions differ; replan the placement"
        ),
        Fit::Contain => ensure!(
            width <= frame_width && height <= frame_height,
            "Native source does not fit its frame; replan the placement"
        ),
        Fit::Cover => check_crop(
            part.crop
                .context("Cover requires an explicit source crop")?,
            width,
            height,
        )?,
    }
    Ok(())
}

fn layout(
    spec: &PageSpec,
    l: &Ledger,
    root: &Path,
    checks: &mut crate::human_review::Verification,
) -> Result<(Plan, Vec<RenderJobRequest>)> {
    let base = &spec.base;
    ensure!(
        valid_id(&base.job_id)
            && base.canvas.width > 0
            && base.canvas.height > 0
            && u64::from(base.canvas.width) * u64::from(base.canvas.height) <= 48_000_000,
        "Invalid page job ID or canvas dimensions"
    );
    ensure!(
        base.intent == Some(Intent::StoryPage)
            && base.panel.is_none()
            && base.cast_bindings.is_empty(),
        "Use a page base and declare appearance bindings per panel"
    );
    ensure!(
        !spec.panels.is_empty() && spec.panels.len() <= 128,
        "Declare one to 128 panels"
    );
    crate::quota::check_identity(l, base)?;
    ensure!(
        base.references.iter().all(|r| r.role != "cast_identity"),
        "Place cast identities in each visible panel's cast bindings"
    );
    let capacity = reference_capacity(base)
        .unwrap_or(0)
        .min(crate::provider::reference_limit(base));
    if let Some(geometry) = &base.geometry {
        geometry.check_plan(&spec.panels)?;
    }
    let plan_id = sha(&serde_json::to_vec(spec)?);
    let mut refs = Vec::new();
    let mut ids = BTreeSet::new();
    let mut cast = BTreeMap::new();
    let mut different_states = false;
    let mut jobs = Vec::new();
    let mut parts = Vec::new();
    for (i, p) in spec.panels.iter().enumerate() {
        validate_panel(p, base)?;
        ensure!(
            ids.insert(&p.id) && spec.panels[..i].iter().all(|q| !intersect(p.rect, q.rect)),
            "Duplicate or overlapping panel {}",
            p.id
        );
        let mut r = base.clone();
        r.job_id = format!("page-{}-p{}", plan_id, i + 1);
        r.panel = Some(p.id.clone());
        r.intent = Some(Intent::StoryPanel);
        if let Some(geometry) = &base.geometry {
            r.geometry = Some(geometry.for_panel(i));
        }
        set_cast(&mut r, p.cast_bindings.clone());
        r.references = references(p, base, l, root)?;
        r.prompt = format!("{}\nDraw only panel {}. {}", base.prompt, p.id, p.prompt);
        write_roles(&mut r.prompt, p, base, &r.references, "\n")?;
        r.canvas.width = p.rect[2];
        r.canvas.height = p.rect[3];
        ensure!(
            r.references.len() <= capacity,
            "Panel {} requires {} distinct reference files, route capacity is {}: {}",
            p.id,
            r.references.len(),
            capacity,
            r.references
                .iter()
                .map(|x| x.path.as_str())
                .collect::<Vec<_>>()
                .join(", ")
        );
        check_request(&r, root).with_context(|| format!("Panel {}", p.id))?;
        crate::upstream::effective_prompt_with_checks(&r, l, root, checks)
            .with_context(|| format!("Panel {}", p.id))?;
        for rf in &r.references {
            add_ref(&mut refs, rf, root)?;
        }
        for binding in &p.cast_bindings {
            let prev = cast.insert(binding.cast_id.clone(), binding.clone());
            if prev.as_ref().is_some_and(|b| b != binding) {
                different_states = true;
            }
        }
        parts.push(part(&r, p.rect, p.crop, vec![p.id.clone()])?);
        jobs.push(r);
    }
    if let Some(declared) = base.cast_ids.as_ref().filter(|c| !c.is_empty()) {
        let set: BTreeSet<_> = declared.iter().collect();
        ensure!(
            set.len() == declared.len() && set.iter().copied().eq(cast.keys()),
            "Declared page cast differs from the union of visible panel casts"
        );
    }
    let whole_eligible =
        refs.len() <= capacity && !different_states && spec.panels.iter().all(|p| p.crop.is_none());
    let mut full = false;
    let mut whole_error = None;
    if whole_eligible {
        let mut r = base.clone();
        r.references = refs;
        for p in &spec.panels {
            writeln!(
                r.prompt,
                "\nPanel {} at {:?}. {}. Visible cast: {}.",
                p.id,
                p.rect,
                p.prompt,
                p.cast_bindings
                    .iter()
                    .map(|b| b.cast_id.as_str())
                    .collect::<Vec<_>>()
                    .join(", ")
            )?;
            write_roles(&mut r.prompt, p, base, &r.references, "")?;
        }
        set_cast(&mut r, cast.into_values().collect());
        let candidate = check_request(&r, root)
            .and_then(|()| crate::upstream::effective_prompt_with_checks(&r, l, root, checks))
            .and_then(|_| crate::provider::check_transport(&r, root));
        match candidate {
            Ok(()) => {
                parts = vec![part(
                    &r,
                    [0, 0, r.canvas.width, r.canvas.height],
                    spec.crop,
                    spec.panels.iter().map(|p| p.id.clone()).collect(),
                )?];
                jobs = vec![r];
                full = true;
            }
            Err(error)
                if error.downcast_ref::<PromptTooLong>().is_some()
                    || error
                        .downcast_ref::<crate::ProviderPreflightError>()
                        .is_some_and(|e| {
                            matches!(
                                e.code(),
                                "unsupported_provider_canvas"
                                    | "unsupported_provider_references"
                                    | "provider_reference_payload_too_large"
                            )
                        }) =>
            {
                whole_error = Some(error)
            }
            Err(error) => return Err(error),
        }
    }
    if !full {
        let split_error = if base.geometry.as_ref().is_some_and(|g| g.has_panel_edge()) {
            Some("Visible panel-edge planning requires a whole-page original")
        } else if spec.crop.is_some() {
            Some("A page-wide crop cannot be applied to a split page")
        } else {
            None
        };
        if let Some(message) = split_error {
            return Err(whole_error
                .map_or_else(|| anyhow::anyhow!(message), |error| error.context(message)));
        }
        for request in &jobs {
            crate::provider::check_transport(request, root)?;
        }
    }
    for request in &jobs {
        crate::authority::resolve(request, l, root)?;
    }
    for (p, request) in parts.iter().zip(&jobs) {
        ensure!(
            (spec.fit == Fit::Cover) == p.crop.is_some(),
            "Supply an explicit crop for each cover placement and omit it for exact or contain"
        );
        if let Some([x, y, w, h]) = p.crop {
            ensure!(
                x.checked_add(w).is_some()
                    && y.checked_add(h).is_some()
                    && w == p.rect[2]
                    && h == p.rect[3],
                "Crop for {} must match its native placement",
                p.job_id
            );
            if !request.canvas.accept_native_dimensions {
                check_crop([x, y, w, h], request.canvas.width, request.canvas.height)
                    .with_context(|| format!("Crop for {}", p.job_id))?;
            }
        }
    }
    ensure!(
        jobs.len() <= base.budget.book_images as usize
            && jobs.len() <= base.budget.chapter_images as usize,
        "Image budget is smaller than the required page calls"
    );
    ensure!(
        l.page_plans
            .get(&plan_id)
            .is_none_or(|saved| saved.parts == parts),
        "The saved page plan binds different drawing requests. To prepare a new plan, increase the page revision"
    );
    Ok((
        Plan {
            plan_id,
            project_id: base.project_id.clone(),
            chapter: base.chapter.clone(),
            scene: base.scene.clone(),
            page_id: base.page.clone(),
            revision: base.revision,
            width: base.canvas.width,
            height: base.canvas.height,
            fit: spec.fit,
            mode: if full { "page" } else { "panels" }.into(),
            capacity,
            parts,
            preserve_color: base.preserve_color,
        },
        jobs,
    ))
}

fn output(plan: &Plan, jobs: &[RenderJobRequest]) -> Result<Value> {
    let mut out = serde_json::to_value(plan)?;
    out["jobs"] = serde_json::to_value(jobs)?;
    Ok(out)
}

pub fn page_preflight(project: &Path, spec: &Path) -> Result<Value> {
    let spec: PageSpec = document(spec)?;
    with_ledger(project, false, |l, root, _| {
        let mut checks = crate::human_review::Verification::scoped();
        let (plan, jobs) = layout(&spec, l, root, &mut checks)?;
        checks.finish(root)?;
        output(&plan, &jobs)
    })
}

fn same_page(a: &Plan, b: &Plan) -> bool {
    a.project_id == b.project_id
        && a.chapter == b.chapter
        && a.scene == b.scene
        && a.page_id == b.page_id
}

pub fn page_prepare(project: &Path, spec: &Path) -> Result<Value> {
    let spec: PageSpec = document(spec)?;
    with_ledger(project, true, |l, root, _| {
        let mut checks = crate::human_review::Verification::scoped();
        let (plan, jobs) = layout(&spec, l, root, &mut checks)?;
        ensure!(
            l.page_plans.values().all(|q| !same_page(&plan, q)
                || q.revision < plan.revision
                || q.plan_id == plan.plan_id),
            "Different or newer page plan already exists; increase the page revision"
        );
        let out = output(&plan, &jobs)?;
        for r in jobs {
            prepare_request_with_checks(r, l, root, &mut checks)?;
        }
        checks.finish(root)?;
        l.page_plans.insert(plan.plan_id.clone(), plan);
        Ok(out)
    })
}

pub fn page_assets(project: &Path, plan_id: &str) -> Result<Value> {
    with_ledger(project, false, |l, root, _| {
        let plan = l.page_plans.get(plan_id).context("Unknown page plan")?;
        ensure!(
            !l.page_plans
                .values()
                .any(|q| same_page(plan, q) && q.revision > plan.revision),
            "Page plan superseded"
        );
        let mut parts = Vec::new();
        for p in &plan.parts {
            let job = current(l, &p.job_id)?;
            ensure!(
                job.state == State::Succeeded && job.request_sha256 == p.request_sha256,
                "Page part {} has no matching accepted original",
                p.job_id
            );
            check_request(&job.request, root)?;
            cast_gate::instructions(&job.request, l, root)?;
            crate::authority::require_current(&job, l, root)?;
            let result = job.result.as_ref().context("Missing accepted job result")?;
            let width = result["receipt"]["width"]
                .as_u64()
                .and_then(|value| u32::try_from(value).ok())
                .context("Missing accepted original width")?;
            let height = result["receipt"]["height"]
                .as_u64()
                .and_then(|value| u32::try_from(value).ok())
                .context("Missing accepted original height")?;
            check_native_placement(plan.fit, p, width, height)?;
            let path = result["original"]
                .as_str()
                .context("Missing original path")?;
            let hash = result["receipt"]["file_sha256"]
                .as_str()
                .context("Missing original digest")?;
            ensure!(
                result["receipt"]["request_sha256"] == p.request_sha256
                    && sha(&bounded(&content(root, path)?, 128 << 20)?) == hash,
                "Accepted original changed for {}",
                p.job_id
            );
            let mut info = serde_json::to_value(p)?;
            info["path"] = json!(path);
            info["sha256"] = json!(hash);
            if let Some(review) = crate::art_review::require(l, &job, hash)? {
                info["art_review_sha256"] = json!(review);
            }
            parts.push(info);
        }
        let mut result = json!({"plan_id":plan.plan_id,"page_id":plan.page_id,"width":plan.width,"height":plan.height,"fit":plan.fit,"parts":parts});
        if plan.preserve_color {
            result["preserve_color"] = json!(true);
        }
        Ok(result)
    })
}
