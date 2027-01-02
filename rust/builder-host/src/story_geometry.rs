//! Panel-local subject placement and continuity evidence shared by hosted and local renderers.
mod recipes;

use crate::page_types::Panel;
use crate::storage::{bounded, content, sha};
use crate::types::{Intent, Ledger, RenderJobRequest, State};
use crate::{current, valid_id};
use anyhow::{Context, Result, ensure};
use serde::{Deserialize, Serialize};
use std::{collections::BTreeSet, fmt::Write, path::Path};

pub use recipes::geometry_recipe;

const MAX_VISUAL_CHECKS: usize = 16;
const MAX_VISUAL_NOTE_BYTES: usize = 1000;

#[derive(Clone, Debug, Deserialize, Serialize)]
#[serde(deny_unknown_fields)]
pub struct StoryGeometry {
    panels: Vec<Shot>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    anchor: Option<Anchor>,
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    art_only: bool,
}

#[derive(Clone, Debug, Deserialize, Serialize)]
#[serde(deny_unknown_fields)]
struct Shot {
    id: String,
    frame: [u32; 4],
    prompt: String,
    #[serde(default)]
    subjects: Vec<Subject>,
    #[serde(default)]
    dialogue: Vec<[f64; 4]>,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    visual_checks: Vec<VisualCheck>,
}

#[derive(Clone, Debug, Deserialize, Serialize)]
#[serde(deny_unknown_fields)]
struct VisualCheck {
    kind: VisualCheckKind,
    note: String,
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    anchor_required: bool,
}

#[derive(Clone, Copy, Debug, Deserialize, Serialize)]
#[serde(rename_all = "snake_case")]
enum VisualCheckKind {
    Identity,
    Expression,
    Posture,
    PropState,
    Reflection,
    ArtEffect,
    PanelEdge,
    ActingBeat,
}

impl VisualCheckKind {
    fn label(self) -> &'static str {
        match self {
            Self::Identity => "identity",
            Self::Expression => "expression",
            Self::Posture => "posture",
            Self::PropState => "prop state",
            Self::Reflection => "reflection",
            Self::ArtEffect => "art effect",
            Self::PanelEdge => "panel edge",
            Self::ActingBeat => "acting beat",
        }
    }
}

#[derive(Serialize)]
pub(crate) struct PlannedObservation<'a> {
    pub panel_id: &'a str,
    pub check: usize,
    kind: VisualCheckKind,
    note: &'a str,
}

#[derive(Clone, Debug, Deserialize, Serialize)]
#[serde(deny_unknown_fields)]
struct Subject {
    cast_id: String,
    rect: [f64; 4],
}

#[derive(Clone, Debug, Deserialize, Serialize)]
#[serde(deny_unknown_fields)]
struct Anchor {
    job_id: String,
    request_sha256: String,
    original_sha256: String,
    panel_id: String,
}

impl Shot {
    fn cast(&self) -> BTreeSet<&str> {
        self.subjects.iter().map(|s| s.cast_id.as_str()).collect()
    }

    fn has_panel_edge(&self) -> bool {
        self.visual_checks
            .iter()
            .any(|check| matches!(check.kind, VisualCheckKind::PanelEdge))
    }

    fn validate_visual_checks(&self, has_anchor: bool) -> Result<()> {
        ensure!(
            self.visual_checks.len() <= MAX_VISUAL_CHECKS,
            "Panel {} supports at most {MAX_VISUAL_CHECKS} visual checks",
            self.id
        );
        for check in &self.visual_checks {
            ensure!(
                check.note.len() <= MAX_VISUAL_NOTE_BYTES
                    && !check.note.trim().is_empty()
                    && !check
                        .note
                        .chars()
                        .any(|c| c.is_control() || matches!(c, '\u{2028}' | '\u{2029}')),
                "Each visual check in panel {} needs a nonblank single line of at most {MAX_VISUAL_NOTE_BYTES} bytes",
                self.id
            );
            ensure!(
                !check.anchor_required || has_anchor,
                "The {} visual check in panel {} needs a continuity anchor",
                check.kind.label(),
                self.id
            );
        }
        Ok(())
    }
}

impl StoryGeometry {
    pub(crate) fn planned_frame(&self, panel_id: &str) -> Option<[u32; 4]> {
        self.panels
            .iter()
            .find(|panel| panel.id == panel_id)
            .map(|panel| panel.frame)
    }

    pub(crate) fn has_panel_edge(&self) -> bool {
        self.panels.iter().any(Shot::has_panel_edge)
    }

    pub(crate) fn planned_observations(&self) -> Vec<PlannedObservation<'_>> {
        self.panels
            .iter()
            .flat_map(|panel| {
                panel
                    .visual_checks
                    .iter()
                    .enumerate()
                    .filter_map(move |(index, entry)| {
                        matches!(
                            entry.kind,
                            VisualCheckKind::PanelEdge | VisualCheckKind::ActingBeat
                        )
                        .then_some(PlannedObservation {
                            panel_id: &panel.id,
                            check: index + 1,
                            kind: entry.kind,
                            note: entry.note.trim(),
                        })
                    })
            })
            .collect()
    }

    pub(crate) fn check_plan(&self, panels: &[Panel]) -> Result<()> {
        ensure!(
            self.panels.len() == panels.len(),
            "Geometry must describe every planned panel in reading order"
        );
        for (s, p) in self.panels.iter().zip(panels) {
            ensure!(
                s.id == p.id && s.frame == p.rect && s.prompt == p.prompt,
                "Geometry differs from panel {} in ID, frame or drawing prompt",
                p.id
            );
            ensure!(
                s.cast() == p.cast_bindings.iter().map(|b| b.cast_id.as_str()).collect(),
                "Subject placement differs from the visible cast in panel {}",
                p.id
            );
        }
        Ok(())
    }

    pub(crate) fn for_panel(&self, index: usize) -> Self {
        let mut shot = self.panels[index].clone();
        shot.frame[0] = 0;
        shot.frame[1] = 0;
        // Page planning also constructs provisional split candidates for whole-page jobs.
        shot.visual_checks
            .retain(|check| !matches!(check.kind, VisualCheckKind::PanelEdge));
        Self {
            panels: vec![shot],
            anchor: self.anchor.clone(),
            art_only: self.art_only,
        }
    }

    fn validate(&self, r: &RenderJobRequest) -> Result<()> {
        let panel_job = r.intent == Some(Intent::StoryPanel);
        ensure!(
            panel_job || r.intent == Some(Intent::StoryPage),
            "Only a story request may carry subject geometry"
        );
        ensure!(
            (1..=128).contains(&self.panels.len()),
            "Expected one to 128 shot geometries"
        );
        if panel_job {
            ensure!(
                !self.has_panel_edge(),
                "Visible panel-edge planning requires a whole-page original"
            );
            let first = &self.panels[0];
            ensure!(
                self.panels.len() == 1
                    && r.panel.as_deref() == Some(&first.id)
                    && first.frame == [0, 0, r.canvas.width, r.canvas.height],
                "A panel job needs its own full-canvas shot"
            );
        }
        let mut ids = BTreeSet::new();
        let mut cast = BTreeSet::new();
        for (i, s) in self.panels.iter().enumerate() {
            ensure!(
                valid_id(&s.id)
                    && ids.insert(&s.id)
                    && !s.prompt.trim().is_empty()
                    && s.prompt.len() <= 8000,
                "Invalid shot ID or prompt"
            );
            let [x, y, w, h] = s.frame;
            ensure!(
                w > 0
                    && h > 0
                    && x.checked_add(w).is_some_and(|n| n <= r.canvas.width)
                    && y.checked_add(h).is_some_and(|n| n <= r.canvas.height),
                "Shot {} falls outside the canvas",
                s.id
            );
            ensure!(
                self.panels[..i].iter().all(|p| {
                    let [px, py, pw, ph] = p.frame;
                    x + w <= px || px + pw <= x || y + h <= py || py + ph <= y
                }),
                "Overlapping shot frames at {}",
                s.id
            );
            let visible = s.cast();
            ensure!(
                visible.len() == s.subjects.len() && visible.len() <= 64 && s.dialogue.len() <= 64,
                "Duplicate subject or too many boxes in shot {}",
                s.id
            );
            for rect in s.subjects.iter().map(|s| &s.rect).chain(&s.dialogue) {
                corners(*rect)?;
            }
            s.validate_visual_checks(self.anchor.is_some())?;
            cast.extend(visible);
        }
        ensure!(
            cast == r.cast_bindings.iter().map(|b| b.cast_id.as_str()).collect(),
            "The placed subjects must match the request's reviewed cast bindings"
        );
        Ok(())
    }
}

pub(crate) fn corners(rect: [f64; 4]) -> Result<[f64; 4]> {
    let [x, y, w, h] = rect;
    ensure!(
        rect.iter().all(|n| n.is_finite())
            && x >= 0.0
            && y >= 0.0
            && w > 0.0
            && h > 0.0
            && x + w <= 1.0 + f64::EPSILON
            && y + h <= 1.0 + f64::EPSILON,
        "A panel-local box must be positive and within [0,1]"
    );
    // Positive nominal extents can still round or clip to identical endpoints.
    ensure!(
        (x + w).min(1.0) > x && (y + h).min(1.0) > y,
        "A panel-local box must retain positive extent after rounding and clipping"
    );
    Ok([x, y, (x + w).min(1.0), (y + h).min(1.0)])
}

// Map the prior plan's pixel edges into the authorized native original.
// Keeping both edges on one integer lattice prevents adjacent frames diverging
// through independently rounded widths and origins.
fn native_anchor_frame(frame: [u32; 4], planned: [u32; 2], actual: [u32; 2]) -> Result<[u32; 4]> {
    let [x, y, w, h] = frame;
    let [pw, ph] = planned;
    let [aw, ah] = actual;
    ensure!(
        pw > 0
            && ph > 0
            && aw > 0
            && ah > 0
            && u64::from(pw) * u64::from(ah) == u64::from(ph) * u64::from(aw),
        "Native continuity anchor changes aspect ratio; replan"
    );
    let scale = |edge: u32, from: u32, to: u32| -> Result<u32> {
        ensure!(
            edge <= from,
            "Continuity anchor frame falls outside the plan"
        );
        let rounded = u64::from(edge)
            .checked_mul(u64::from(to))
            .and_then(|n| n.checked_add(u64::from(from) / 2))
            .context("Continuity anchor coordinate overflow")?
            / u64::from(from);
        Ok(u32::try_from(rounded)?)
    };
    let left = scale(x, pw, aw)?;
    let top = scale(y, ph, ah)?;
    let right = scale(
        x.checked_add(w)
            .context("Continuity anchor frame overflow")?,
        pw,
        aw,
    )?;
    let bottom = scale(
        y.checked_add(h)
            .context("Continuity anchor frame overflow")?,
        ph,
        ah,
    )?;
    ensure!(
        right > left && bottom > top && right <= aw && bottom <= ah,
        "Continuity anchor frame collapses or falls outside the native original; replan"
    );
    Ok([left, top, right - left, bottom - top])
}

fn anchor_shot(
    r: &RenderJobRequest,
    a: &Anchor,
    l: &Ledger,
    root: &Path,
    checks: &mut crate::human_review::Verification,
) -> Result<(Shot, usize)> {
    let previous = current(l, &a.job_id)?;
    let p = &previous.request;
    let different_scope = p.chapter != r.chapter
        || p.scene != r.scene
        || p.page != r.page
        || p.panel
            .as_ref()
            .zip(r.panel.as_ref())
            .is_some_and(|(a, b)| a != b);
    ensure!(
        p.job_id != r.job_id
            && different_scope
            && p.project_id == r.project_id
            && matches!(p.intent, Some(Intent::StoryPage | Intent::StoryPanel))
            && previous.state == State::Succeeded
            && previous.request_sha256 == a.request_sha256,
        "Continuity anchor needs a different accepted current story job in this project"
    );
    ensure!(
        p.source_sha256 == r.source_sha256,
        "Continuity anchor uses a different source; replan against the current source"
    );
    crate::check_request(p, root).context("Continuity anchor reference changed; replan")?;
    crate::cast_gate::identity_instructions_with_checks(p, l, root, checks)
        .context("Continuity anchor cast permission changed; replan")?;
    crate::authority::require_current(&previous, l, root)
        .context("Continuity anchor identity authority changed; replan")?;
    let result = previous
        .result
        .as_ref()
        .context("Anchor has no accepted original")?;
    let path = result["original"]
        .as_str()
        .context("Anchor original path missing")?;
    let bytes = bounded(&content(root, path)?, 128 << 20)?;
    ensure!(
        result["receipt"]["request_sha256"] == a.request_sha256
            && result["receipt"]["file_sha256"] == a.original_sha256
            && sha(&bytes) == a.original_sha256,
        "Anchor receipt or accepted original changed"
    );
    // Acceptance already fully decoded these hash-bound original bytes.
    // Re-read their dimensions with the same encoding and pixel bounds,
    // rather than treating the mutable receipt as a geometry authority.
    let format = image::guess_format(&bytes)?;
    ensure!(
        matches!(
            format,
            image::ImageFormat::Png | image::ImageFormat::Jpeg | image::ImageFormat::WebP
        ),
        "Unsupported continuity anchor original encoding"
    );
    let (width, height) =
        image::ImageReader::with_format(std::io::Cursor::new(bytes.as_slice()), format)
            .into_dimensions()?;
    ensure!(
        width > 0 && height > 0 && u64::from(width) * u64::from(height) <= 48_000_000,
        "Continuity anchor original exceeds decoded size limits"
    );
    ensure!(
        result["receipt"]["width"] == width && result["receipt"]["height"] == height,
        "Anchor receipt and accepted original dimensions differ"
    );
    let native = width != p.canvas.width || height != p.canvas.height;
    ensure!(
        !native || p.canvas.accept_native_dimensions,
        "Native continuity anchor dimensions require explicit permission; replan"
    );
    crate::art_review::require(l, &previous, &a.original_sha256)?;
    let reference = r
        .references
        .iter()
        .position(|rf| rf.role == "continuity" && rf.path == path && rf.sha256 == a.original_sha256)
        .context("Attach the accepted anchor original as a continuity reference")?;
    let mut shot = p
        .geometry
        .as_ref()
        .and_then(|geometry| geometry.panels.iter().find(|s| s.id == a.panel_id))
        .cloned()
        .context("Anchor panel was not described by the original story job")?;
    for cast in r
        .cast_bindings
        .iter()
        .filter(|b| shot.subjects.iter().any(|s| s.cast_id == b.cast_id))
    {
        ensure!(
            p.cast_bindings.iter().any(|b| b.cast_id == cast.cast_id
                && b.revision == cast.revision
                && b.sheet_sha256 == cast.sheet_sha256),
            "Anchor depicts a superseded sheet for {}",
            cast.cast_id
        );
    }
    if native {
        shot.frame = native_anchor_frame(
            shot.frame,
            [p.canvas.width, p.canvas.height],
            [width, height],
        )?;
    }
    Ok((shot, reference + 1))
}

pub(crate) fn instructions(
    r: &RenderJobRequest,
    l: &Ledger,
    root: &Path,
    checks: &mut crate::human_review::Verification,
) -> Result<String> {
    let Some(g) = &r.geometry else {
        return Ok(String::new());
    };
    g.validate(r)?;
    let (instruction, purpose) = if g.art_only {
        (
            "\nPanel frames use page pixels. Subject placement and lettering reserves use normalized panel-local [left,top,right,bottom]. Draw continuous scenery or paper in each reserve. Draw unlettered artwork without speech or thought balloon outlines, captions, or sound-effect glyphs. The compositor adds these after art review.\n",
            "later lettering",
        )
    } else {
        (
            "\nPanel frames use page pixels. Inside each panel, subject and empty dialogue boxes use normalized [left,top,right,bottom]. Preserve this placement and leave dialogue boxes unlettered.\n",
            "dialogue",
        )
    };
    let mut prompt = String::from(instruction);
    if g.has_panel_edge() {
        prompt.push_str(
            "The planning rectangles do not require visible borders. Use them for camera placement, reading order and lettering reserves. Draw the stated visible edges on a single original, with any specified open areas, oblique divides, overlap or continuation to trim. Keep the center of attention clear in each shot.\n",
        );
    }
    let anchor_reference = if let Some(a) = &g.anchor {
        let (s, reference) = anchor_shot(r, a, l, root, checks)?;
        writeln!(
            prompt,
            "Continuity reference {reference} shows panel {} at pixel frame {:?}: {}.",
            s.id, s.frame, s.prompt
        )?;
        Some(reference)
    } else {
        None
    };
    for s in &g.panels {
        writeln!(prompt, "Panel {} at {:?}: {}", s.id, s.frame, s.prompt)?;
        for subject in &s.subjects {
            writeln!(
                prompt,
                "Place {} at {:?}.",
                subject.cast_id,
                corners(subject.rect)?
            )?;
        }
        for rect in &s.dialogue {
            writeln!(prompt, "Reserve {:?} for {purpose}.", corners(*rect)?)?;
        }
        for check in &s.visual_checks {
            write!(
                prompt,
                "Visual check for panel {} ({})",
                s.id,
                check.kind.label()
            )?;
            if let Some(reference) = anchor_reference.filter(|_| check.anchor_required) {
                write!(prompt, " against continuity reference {reference}")?;
            }
            writeln!(prompt, ". {}", check.note.trim())?;
        }
    }
    Ok(prompt)
}
