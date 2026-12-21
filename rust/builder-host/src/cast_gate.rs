use crate::cast::sheet_hash;
use crate::cast_types::{Decision, Intent, View};
use crate::types::{Ledger, RenderJobRequest};
use crate::validate_cast_id;
use anyhow::{Context, Result, ensure};
use std::collections::BTreeSet;
use std::fmt::Write;
use std::path::Path;

pub(crate) fn identity_asset(view: &View, color: bool) -> Result<(&str, &str)> {
    if !color {
        return Ok((&view.path, &view.sha256));
    }
    let variant = &view
        .variants
        .as_ref()
        .context("A color page needs a reviewed color rendition for every view")?
        .color;
    Ok((&variant.path, &variant.sha256))
}

pub(crate) fn instructions(r: &RenderJobRequest, l: &Ledger, root: &Path) -> Result<String> {
    instructions_with_checks(
        r,
        l,
        root,
        &mut crate::human_review::Verification::default(),
    )
}

pub(crate) fn instructions_with_checks(
    r: &RenderJobRequest,
    l: &Ledger,
    root: &Path,
    checks: &mut crate::human_review::Verification,
) -> Result<String> {
    let geometry_prompt = crate::story_geometry::instructions(r, l, root, checks)?;
    let mut prompt = identity_instructions_with_checks(r, l, root, checks)?;
    prompt.push_str(&geometry_prompt);
    Ok(prompt)
}

// Validate the identities and human permission without constructing earlier shot prompts.
pub(crate) fn identity_instructions_with_checks(
    r: &RenderJobRequest,
    l: &Ledger,
    root: &Path,
    checks: &mut crate::human_review::Verification,
) -> Result<String> {
    ensure!(
        r.intent.is_some() || r.cast_ids.is_some(),
        "Declare visible cast_ids or specify the environment or character_sheet intent before rendering"
    );
    let ids = r.cast_ids.as_deref().unwrap_or_default();
    let declared: BTreeSet<_> = ids.iter().map(String::as_str).collect();
    ensure!(
        declared.len() == ids.len() && ids.len() <= 64,
        "Invalid or duplicate cast ID"
    );
    for id in ids {
        validate_cast_id(id)?;
    }
    match r.intent {
        Some(Intent::CharacterSheet) => {
            ensure!(
                ids.len() == 1 && r.cast_bindings.is_empty(),
                "Each preparatory turnaround must name one character"
            );
            return Ok(String::new());
        }
        Some(Intent::Environment) => ensure!(
            ids.is_empty(),
            "An environment request cannot contain declared characters"
        ),
        Some(Intent::StoryPage | Intent::StoryPanel) => ensure!(
            r.cast_ids.is_some(),
            "Declare every visible character in cast_ids"
        ),
        None => {}
    }
    let bound: BTreeSet<_> = r.cast_bindings.iter().map(|b| b.cast_id.as_str()).collect();
    ensure!(
        declared == bound && bound.len() == r.cast_bindings.len(),
        "Every declared cast ID needs one reviewed appearance binding"
    );
    let mut prompt = String::new();
    if r.preserve_color {
        prompt.push_str(
            "\nRender this artwork in color using the approved color character references.\n",
        );
    }
    let mut required = BTreeSet::new();
    for b in &r.cast_bindings {
        let v = l
            .cast
            .get(&r.project_id)
            .and_then(|c| c.get(&b.cast_id))
            .and_then(|rows| {
                rows.iter().rev().find(|v| {
                    v.review
                        .as_ref()
                        .is_some_and(|rev| rev.decision == Decision::Accept)
                })
            })
            .with_context(|| format!("Missing approved turnaround for {}", b.cast_id))?;
        ensure!(
            v.sheet.revision == b.revision
                && v.sheet_sha256 == b.sheet_sha256
                && sheet_hash(&v.sheet)? == b.sheet_sha256,
            "Turnaround for {} is stale",
            b.cast_id
        );
        ensure!(
            v.review
                .as_ref()
                .is_some_and(crate::cast_variants::reviewed),
            "This legacy cast revision lacks a three-rendition review"
        );
        checks.sheet(&v.sheet, root)?;
        for t in v
            .sheet
            .views
            .iter()
            .filter_map(|view| view.variants.as_ref())
        {
            let (selected, other) = if r.preserve_color {
                (&t.color, &t.monochrome)
            } else {
                (&t.monochrome, &t.color)
            };
            ensure!(
                !r.references.iter().any(|rf| {
                    rf.sha256 != selected.sha256
                        && (rf.sha256 == other.sha256 || rf.sha256 == t.sketch.sha256)
                }),
                "Manga jobs must forward the approved {} cast rendition",
                if r.preserve_color {
                    "color"
                } else {
                    "monochrome"
                }
            );
        }
        let state = v
            .sheet
            .states
            .iter()
            .find(|s| s.state_id == b.state_id)
            .with_context(|| format!("Unknown appearance state for {}", b.cast_id))?;
        writeln!(
            prompt,
            "\nCharacter {}: {}\nState {}. Costume: {}. Lighting: {}. Continuity: {}.",
            b.cast_id,
            v.sheet.identity,
            state.state_id,
            state.costume,
            state.lighting,
            state.continuity
        )?;
        for view in &v.sheet.views {
            let (path, digest) = identity_asset(view, r.preserve_color)?;
            let idx = r
                .references
                .iter()
                .position(|rf| rf.role == "cast_identity" && rf.path == path && rf.sha256 == digest)
                .with_context(|| {
                    format!("Missing approved cast_identity image for {}", b.cast_id)
                })?;
            required.insert((path, digest));
            writeln!(
                prompt,
                "Reference {}: {} in normalized [x,y,width,height] {:?}.",
                idx + 1,
                serde_json::to_value(view.view)?
                    .as_str()
                    .context("Invalid cast angle")?,
                view.rect
            )?;
        }
    }
    ensure!(
        r.references
            .iter()
            .filter(|rf| rf.role == "cast_identity")
            .all(|rf| required.contains(&(rf.path.as_str(), rf.sha256.as_str()))),
        "An identity reference has no approved cast binding"
    );
    crate::human_review::require(r, l, root, checks)?;
    Ok(prompt)
}
