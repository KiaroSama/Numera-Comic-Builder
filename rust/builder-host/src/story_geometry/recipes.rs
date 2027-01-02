//! Export prepared geometry through the public input contracts of two optional local models.
use super::{Shot, StoryGeometry, anchor_shot, corners};
use crate::cast_types::{Decision, Sheet, ViewName};
use crate::storage::{document, with_ledger};
use crate::types::{Ledger, RenderJobRequest};
use crate::{cast_gate, check_request, current};
use anyhow::{Context, Result, bail, ensure};
use serde::Deserialize;
use serde_json::{Value, json};
use std::path::Path;

const DIFFSENSEI: &str = "9fed2ab50c89f19da12d7796edfa6a41eebf23c8";
const STORY2BOARD: &str = "92ef11077c3a596a32241e434b0c527ec54f2546";

// Run this adapter with a pipeline initialized by the upstream model's own loader.
const PYTHON_LOADER: &str = r"from hashlib import sha256
from io import BytesIO
from pathlib import Path
from PIL import Image

def render_call(pipeline, project, call):
    images = []
    root = Path(project).resolve(strict=True)
    for source in call['image_inputs']:
        path = (root / source['path']).resolve(strict=True)
        if root not in path.parents:
            raise ValueError('Reference is outside the project')
        data = path.read_bytes()
        if sha256(data).hexdigest() != source['sha256']:
            raise ValueError('Subject sheet digest changed')
        with Image.open(BytesIO(data)) as sheet:
            face = sheet.crop(source['crop_ltrb_px'])
            if face.mode.startswith('I;16') or face.mode == 'I':
                face = face.convert('F').point(lambda value: value / 257 + 0.5).convert('L')
            face = face.convert('RGBA')
            paper = Image.new('RGB', face.size, 'white')
            paper.paste(face, mask=face.getchannel('A'))
            images.append(paper)
    args = dict(call['kwargs'])
    args['ip_bbox'] = list(args['ip_bbox'])
    args['dialog_bbox'] = list(args['dialog_bbox'])
    image = pipeline(ip_images=images, **args).images[0]
    return image.crop(call['output_crop_ltrb_px'])
";

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Spec {
    job_id: String,
    #[serde(default)]
    subject_cast_id: Option<String>,
    #[serde(default)]
    seed: Option<u32>,
}

fn sheet<'a>(l: &'a Ledger, r: &RenderJobRequest, id: &str) -> Result<&'a Sheet> {
    let binding = r
        .cast_bindings
        .iter()
        .find(|b| b.cast_id == id)
        .context("The subject is not bound to this job")?;
    let rev = l
        .cast
        .get(&r.project_id)
        .and_then(|book| book.get(id))
        .and_then(|rows| {
            rows.iter().rev().find(|v| {
                v.review
                    .as_ref()
                    .is_some_and(|rev| rev.decision == Decision::Accept)
            })
        })
        .context("No reviewed subject sheet")?;
    ensure!(
        rev.sheet_sha256 == binding.sheet_sha256 && rev.sheet.revision == binding.revision,
        "The subject binding is stale"
    );
    Ok(&rev.sheet)
}

fn reference(l: &Ledger, r: &RenderJobRequest, id: &str) -> Result<Value> {
    let sheet = sheet(l, r, id)?;
    let view = sheet
        .views
        .iter()
        .find(|v| v.view == ViewName::FaceFront)
        .context("Missing reviewed front face")?;
    let variants = view
        .variants
        .as_ref()
        .context("Missing reviewed cast renditions")?;
    let (path, digest) = cast_gate::identity_asset(view, r.preserve_color)?;
    let [x, y, x1, y1] = corners(view.rect)?;
    let w = f64::from(variants.width);
    let h = f64::from(variants.height);
    let crop = [
        (x * w).round() as u32,
        (y * h).round() as u32,
        (x1 * w).round() as u32,
        (y1 * h).round() as u32,
    ];
    Ok(json!({"cast_id":id,"path":path,"sha256":digest,"crop_ltrb_px":crop}))
}

// argparse can interpret a dash-leading single value as another option.
fn push_single_arg(args: &mut Vec<String>, flag: &str, value: String) {
    if value.starts_with('-') {
        args.push(format!("{flag}={value}"));
    } else {
        args.push(flag.to_owned());
        args.push(value);
    }
}

fn shot_prompt(shot: &Shot, r: &RenderJobRequest, art_only: bool) -> Result<String> {
    let mut prompt = shot.prompt.clone();
    for check in &shot.visual_checks {
        prompt.push('\n');
        prompt.push_str(check.note.trim());
    }
    if r.preserve_color {
        prompt.push_str(" Render in color.");
    }
    if art_only {
        prompt.push_str(
            "\nDraw continuous scenery or paper in each reserve. Draw unlettered artwork without speech or thought balloon outlines, captions, or sound-effect glyphs. Lettering is added after art review. Reserves use normalized panel-local [left,top,right,bottom].",
        );
        for rect in &shot.dialogue {
            prompt.push_str(&format!(
                "\nReserve {:?} for later lettering.",
                corners(*rect)?
            ));
        }
    }
    Ok(prompt)
}

fn diffsensei(r: &RenderJobRequest, l: &Ledger, g: &StoryGeometry) -> Result<Value> {
    let mut calls = Vec::new();
    for s in &g.panels {
        ensure!(
            s.subjects.len() <= 4 && s.dialogue.len() <= 8,
            "DiffSensei supports at most four identities and eight dialogue boxes in panel {}",
            s.id
        );
        let [_, _, w, h] = s.frame;
        let width = w.next_multiple_of(8);
        let height = h.next_multiple_of(8);
        ensure!(
            u64::from(width) * u64::from(height) <= 48_000_000,
            "Latent-aligned panel exceeds image area limit"
        );
        let fit = |rect| -> Result<_> {
            let [x, y, x1, y1] = corners(rect)?;
            let sx = f64::from(w) / f64::from(width);
            let sy = f64::from(h) / f64::from(height);
            Ok([x * sx, y * sy, x1 * sx, y1 * sy])
        };
        let inputs: Vec<_> = s
            .subjects
            .iter()
            .map(|subject| reference(l, r, &subject.cast_id))
            .collect::<Result<_>>()?;
        let ip_bbox: Vec<_> = s
            .subjects
            .iter()
            .map(|subject| fit(subject.rect))
            .collect::<Result<_>>()?;
        // DiffSensei dialogue boxes condition balloon placement, not clean art reserves.
        let dialog_bbox: Vec<_> = if g.art_only {
            Vec::new()
        } else {
            s.dialogue
                .iter()
                .map(|rect| fit(*rect))
                .collect::<Result<_>>()?
        };
        let mut prompt = shot_prompt(s, r, g.art_only)?;
        for subject in &s.subjects {
            let b = r
                .cast_bindings
                .iter()
                .find(|b| b.cast_id == subject.cast_id)
                .context("Missing cast state")?;
            let model = sheet(l, r, &subject.cast_id)?;
            let state = model
                .states
                .iter()
                .find(|state| state.state_id == b.state_id)
                .context("Unreviewed cast state")?;
            prompt.push_str(&format!(
                " {}. {}. {}. {}.",
                model.identity, state.costume, state.lighting, state.continuity
            ));
        }
        for constraint in &r.constraints {
            prompt.push('\n');
            prompt.push_str(constraint);
        }
        calls.push(json!({"panel_id":s.id,"output_crop_ltrb_px":[0,0,w,h],"image_inputs":inputs,"kwargs":{"prompt":prompt,"width":width,"height":height,"ip_bbox":ip_bbox,"dialog_bbox":dialog_bbox}}));
    }
    Ok(
        json!({"upstream":"jianzongwu/DiffSensei","revision":DIFFSENSEI,"calls":calls,"python_loader":PYTHON_LOADER}),
    )
}

// Story2Board re-generates its reference panel from text, so bind each shot's own
// approved appearance rather than using only the recurring subject's global identity.
fn shot_with_appearance(shot: &Shot, r: &RenderJobRequest, l: &Ledger) -> Result<Shot> {
    let mut rendered = shot.clone();
    for subject in &shot.subjects {
        let binding = r
            .cast_bindings
            .iter()
            .find(|b| b.cast_id == subject.cast_id)
            .context("Missing cast state")?;
        let model = sheet(l, r, &subject.cast_id)?;
        let state = model
            .states
            .iter()
            .find(|state| state.state_id == binding.state_id)
            .context("Unreviewed cast state")?;
        rendered.prompt.push_str(&format!(
            "\nCharacter {}: {}. Costume: {}. Lighting: {}. Continuity: {}.",
            subject.cast_id, model.identity, state.costume, state.lighting, state.continuity
        ));
    }
    Ok(rendered)
}

fn story2board(
    spec: &Spec,
    r: &RenderJobRequest,
    l: &Ledger,
    root: &Path,
    g: &StoryGeometry,
) -> Result<Value> {
    let subject = match (&spec.subject_cast_id, r.cast_bindings.as_slice()) {
        (Some(id), _) => id.as_str(),
        (None, [binding]) => &binding.cast_id,
        _ => bail!("Choose subject_cast_id for the recurring Story2Board subject"),
    };
    ensure!(
        g.panels.iter().all(|p| p.cast().contains(subject)),
        "The Story2Board subject must appear in every exported panel"
    );
    let model = sheet(l, r, subject)?;
    let first = &g.panels[0];
    let anchored = g
        .anchor
        .as_ref()
        .map(|a| {
            anchor_shot(
                r,
                a,
                l,
                root,
                &mut crate::human_review::Verification::default(),
            )
        })
        .transpose()?;
    let (top, bottoms): (&Shot, &[Shot]) = match &anchored {
        Some((anchor, _)) => (anchor, &g.panels),
        None => (first, &g.panels[1..]),
    };
    // Keep the constraints of the verified historical reference separate from
    // the current page's constraints. Only amend the text copies for Story2Board.
    let constraint_anchor = g
        .anchor
        .as_ref()
        .map(|a| current(l, &a.job_id))
        .transpose()?;
    let reference_constraints = constraint_anchor
        .as_ref()
        .map_or(r.constraints.as_slice(), |job| {
            job.request.constraints.as_slice()
        });
    let with_constraints = |shot: &Shot, constraints: &[String]| {
        let mut shot = shot.clone();
        for constraint in constraints {
            shot.prompt.push('\n');
            shot.prompt.push_str(constraint);
        }
        shot
    };
    let constraint_top = with_constraints(top, reference_constraints);
    let constraint_bottoms: Vec<_> = bottoms
        .iter()
        .map(|shot| with_constraints(shot, &r.constraints))
        .collect();
    let top = &constraint_top;
    let bottoms = constraint_bottoms.as_slice();
    ensure!(
        top.cast().contains(subject) && !bottoms.is_empty(),
        "A Story2Board sequence needs a reference shot containing the subject and at least one further shot"
    );
    ensure!(
        bottoms
            .iter()
            .all(|s| !s.prompt.trim_start().starts_with('-')),
        "Upstream panel prompt arguments cannot start with a dash"
    );
    // The accepted continuity anchor may depict a different approved appearance
    // of the same character. Resolve its own request, not the target's bindings.
    let anchor_job = g
        .anchor
        .as_ref()
        .map(|a| current(l, &a.job_id))
        .transpose()?;
    let top_request = anchor_job.as_ref().map_or(r, |job| &job.request);
    let top_render = shot_with_appearance(top, top_request, l)?;
    let bottom_renders = bottoms
        .iter()
        .map(|s| shot_with_appearance(s, r, l))
        .collect::<Result<Vec<_>>>()?;
    let top = &top_render;
    let bottoms = bottom_renders.as_slice();
    let mut args = vec![
        "python".to_owned(),
        "main.py".into(),
        // Append user-supplied single values through the literal encoder below.
    ];
    push_single_arg(&mut args, "--subject", model.identity.clone());
    push_single_arg(
        &mut args,
        "--ref_panel_prompt",
        shot_prompt(top, r, g.art_only)?,
    );
    args.extend([
        "--seed".into(),
        spec.seed.unwrap_or(42).to_string(),
        "--output_dir".into(),
        format!("outputs/{}", r.job_id),
        "--panel_prompts".into(),
    ]);
    args.extend(
        bottoms
            .iter()
            .map(|s| shot_prompt(s, r, g.art_only))
            .collect::<Result<Vec<_>>>()?,
    );
    Ok(
        json!({"upstream":"DavidDinkevich/Story2Board","revision":STORY2BOARD,"subject_cast_id":subject,"reference_panel_id":top.id,"target_panel_ids":bottoms.iter().map(|s| &s.id).collect::<Vec<_>>(),"reference_condition":"text","argv":args}),
    )
}

/// Prepare a read-only, hash-bound local recipe from a persisted story job.
pub fn geometry_recipe(project: &Path, spec: &Path, dialect: &str) -> Result<Value> {
    let spec: Spec = document(spec)?;
    with_ledger(project, false, |l, root, _| {
        let job = current(l, &spec.job_id)?;
        let r = &job.request;
        check_request(r, root)?;
        cast_gate::instructions(r, l, root)?;
        crate::authority::require_current(&job, l, root)?;
        let g = r.geometry.as_ref().context("Job has no story geometry")?;
        ensure!(
            !g.has_panel_edge(),
            "Visible panel-edge planning requires a whole-page original; this recipe returns independent shots"
        );
        for shot in &g.panels {
            for (index, direction) in shot.visual_checks.iter().enumerate() {
                ensure!(
                    !direction.anchor_required,
                    "Panel {} check {} ({}) needs exact continuity-reference conditioning; use the normal provider payload instead of {dialect}",
                    shot.id,
                    index + 1,
                    direction.kind.label()
                );
            }
        }
        let mut out = match dialect {
            "diffsensei" => {
                ensure!(
                    spec.subject_cast_id.is_none() && spec.seed.is_none(),
                    "DiffSensei geometry uses all bound subjects; its local pipeline controls the generator"
                );
                diffsensei(r, l, g)?
            }
            "story2board" => story2board(&spec, r, l, root, g)?,
            _ => bail!("Choose the diffsensei or story2board dialect"),
        };
        out["job_id"] = json!(r.job_id);
        out["request_sha256"] = json!(job.request_sha256);
        out["execution"] = json!("prepared_only");
        out["identity_condition"] = json!(if dialect == "diffsensei" {
            "approved_face_crop"
        } else {
            "text_only"
        });
        out["visual_directions"] = json!({
            "forwarded": g.panels.iter().flat_map(|shot| shot.visual_checks.iter().enumerate().map(|(index, check)|
                json!({"panel_id":shot.id,"check":index + 1,"kind":check.kind,"condition":"text"}))).collect::<Vec<_>>(),
            "unsupported": ["panel_edge", "exact_continuity_reference_conditioning"]
        });
        if dialect == "story2board" {
            out["visual_directions"]["unsupported"] = json!([
                "panel_edge",
                "exact_continuity_reference_conditioning",
                "exact_identity_reference_conditioning"
            ]);
        }
        if g.art_only {
            // The local models receive text-only lettering reserves, not a verified layout mask.
            out["lettering_condition"] = json!("text_only_reserves");
        }
        if let Some(anchor) = &g.anchor {
            out["continuity_anchor"] = json!({"job_id":anchor.job_id,"request_sha256":anchor.request_sha256,
                "original_sha256":anchor.original_sha256,"panel_id":anchor.panel_id,
                "condition":if dialect == "story2board" { "text" } else { "unsupported" }});
        }
        Ok(out)
    })
}

#[cfg(test)]
mod single_arg_tests {
    use super::push_single_arg;

    #[test]
    fn story2board_single_values_preserve_literal_dashes() {
        for flag in ["--subject", "--ref_panel_prompt"] {
            for value in ["-close-up", "--seed", "-", "-2"] {
                let mut args = Vec::new();
                push_single_arg(&mut args, flag, value.to_owned());
                assert_eq!(args, vec![format!("{flag}={value}")]);
            }
            let value = "traveller aria";
            let mut args = Vec::new();
            push_single_arg(&mut args, flag, value.to_owned());
            assert_eq!(args, vec![flag.to_owned(), value.to_owned()]);
        }
    }
}
