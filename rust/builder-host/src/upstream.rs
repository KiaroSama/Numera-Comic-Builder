//! Native consumers for licensed upstream geometry, story-planning text and art direction.
use crate::storage::{document, sha};
use crate::types::{Ledger, RenderJobRequest};
use anyhow::{Context, Result, bail, ensure};
use serde::Deserialize;
use serde_json::{Value, json};
use std::collections::BTreeSet;
use std::path::Path;
const LAYOUTS: &str = include_str!(
    "../../../skills/numera-comic-builder/references/upstream/tt-automanga/layouts.json"
);
const STYLES: &str = include_str!(
    "../../../skills/numera-comic-builder/references/upstream/storydiffusion/styles.json"
);
const BEATS: &str =
    include_str!("../../../skills/numera-comic-builder/references/upstream/inkstone/beats.md");
const BEATS_SOURCE: &str = "https://github.com/phaethix/inkstone/blob/c7e1c939e12757ce1b25bea36d3d1751497169ee/core/harness/data/stages/beats.md";

#[derive(Deserialize)]
struct Slot {
    label: String,
    rect_percent: [u32; 4],
}
#[derive(Deserialize)]
struct Layout {
    id: String,
    name: String,
    width: u32,
    height: u32,
    slots: Vec<Slot>,
}
#[derive(Deserialize)]
struct Layouts {
    source: String,
    source_sha256: String,
    layouts: Vec<Layout>,
}

/// Retain the source geometry and map script order onto the selected reading direction.
pub fn layout_template(id: &str, width: u32, height: u32, direction: &str) -> Result<Value> {
    ensure!(
        width > 0 && height > 0 && u64::from(width) * u64::from(height) <= 48_000_000,
        "Unsupported template canvas"
    );
    ensure!(
        matches!(direction, "rtl" | "ltr" | "vertical"),
        "Choose rtl, ltr or vertical reading direction"
    );
    let catalog: Layouts = serde_json::from_str(LAYOUTS)?;
    let mut template =
        catalog.layouts.into_iter().find(|v| v.id == id).context(
            "Unknown TT_AutoManga template; choose hero-br-4, hero-br-wide or hero-splash",
        )?;
    template.slots.sort_by(|a, b| {
        a.rect_percent[1].cmp(&b.rect_percent[1]).then_with(|| {
            if direction == "rtl" {
                b.rect_percent[0].cmp(&a.rect_percent[0])
            } else {
                a.rect_percent[0].cmp(&b.rect_percent[0])
            }
        })
    });
    let scaled = |percent, extent| -> Result<u32> {
        Ok(u32::try_from(
            (u64::from(percent) * u64::from(extent) + 50) / 100,
        )?)
    };
    let mut panels = Vec::new();
    for (n, slot) in template.slots.iter().enumerate() {
        let [x, y, w, h] = slot.rect_percent;
        let left = scaled(x, width)?;
        let right = scaled(x + w, width)?;
        let top = scaled(y, height)?;
        let bottom = scaled(y + h, height)?;
        ensure!(
            right > left && bottom > top,
            "Canvas is too small to represent every template slot"
        );
        panels.push(json!({"id":format!("panel-{:02}",n+1),"source_slot":slot.label,"rect":[left,top,right-left,bottom-top],"rect_percent":slot.rect_percent}));
    }
    Ok(
        json!({"template_id":template.id,"name":template.name,"reference_canvas":[template.width,template.height],"canvas":[width,height],"reading_direction":direction,"panels":panels,"source":catalog.source,"source_sha256":catalog.source_sha256,"catalog_sha256":sha(LAYOUTS.as_bytes())}),
    )
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct BeatRequest {
    source_sha256: String,
    span_ids: Vec<String>,
    #[serde(default)]
    elements: Value,
    #[serde(default)]
    beat_band: String,
}

/// Substitute only template tokens. Source text containing literal braces is never re-evaluated.
fn apply_beats(source: &str, elements: &str, band: &str) -> Result<String> {
    let mut result = String::new();
    let mut rest = BEATS;
    while let Some((before, after)) = rest.split_once("{{") {
        result.push_str(before);
        let (key, tail) = after
            .split_once("}}")
            .context("Invalid bundled beat template")?;
        result.push_str(match key {
            "source_chunk" => source,
            "elements_json" => elements,
            "beat_band" => band,
            _ => bail!("Unknown bundled beat slot"),
        });
        rest = tail;
    }
    result.push_str(rest);
    Ok(result)
}

/// Bind the actual Inkstone beat planner to intact imported spans in source reading order.
pub fn beat_brief(project: &Path, request: &Path) -> Result<Value> {
    let spec: BeatRequest = document(request)?;
    ensure!(
        !spec.span_ids.is_empty() && spec.span_ids.len() <= 4096 && spec.beat_band.len() <= 2_048,
        "Invalid source-span selection or beat guidance"
    );
    let wanted: BTreeSet<_> = spec.span_ids.iter().map(String::as_str).collect();
    ensure!(
        wanted.len() == spec.span_ids.len(),
        "Repeated beat-source span ID"
    );
    let index = builder_io::inspect(project)?;
    ensure!(
        index.source_digest == spec.source_sha256,
        "Beat request targets a different imported source"
    );
    let mut selected = Vec::new();
    let mut evidence = Vec::new();
    let mut seen = BTreeSet::new();
    let mut size = 0usize;
    for p in &index.pages {
        for s in &p.spans {
            if !wanted.contains(s.id.as_str()) {
                continue;
            }
            ensure!(
                seen.insert(s.id.as_str()) && sha(s.transcription.as_bytes()) == s.digest,
                "Source span digest mismatch or duplicate identity: {}",
                s.id
            );
            let reading = s.reading_text.as_deref().unwrap_or(&s.transcription);
            size = size
                .checked_add(reading.len())
                .context("Beat input exceeds supported size")?;
            ensure!(
                size <= 2 << 20,
                "Split large beat requests into chapters or scenes"
            );
            selected.push(json!({"span_id":s.id,"text":reading}));
            evidence.push(
                json!({"span_id":s.id,"sha256":s.digest,"reading_sha256":sha(reading.as_bytes()),"text_field":if s.reading_text.is_some(){"reading_text"}else{"transcription"},"page":p.number,"locator":s.locator}),
            );
        }
    }
    ensure!(
        seen == wanted,
        "Requested span IDs are missing from the current extraction"
    );
    let elements = serde_json::to_string(&spec.elements)?;
    ensure!(
        elements.len() <= 128 << 10,
        "Known elements exceed the beat-planning limit"
    );
    let band = if spec.beat_band.is_empty() {
        String::new()
    } else {
        format!("{}\n", spec.beat_band)
    };
    let prompt = apply_beats(&serde_json::to_string_pretty(&selected)?, &elements, &band)?;
    Ok(
        json!({"stage":"beats","source_sha256":index.source_digest,"source_evidence":evidence,"template_source":BEATS_SOURCE,"template_sha256":sha(BEATS.as_bytes()),"prompt_sha256":sha(prompt.as_bytes()),"prompt":prompt,"execution":"prepared_only"}),
    )
}

pub(crate) fn style(id: &str) -> Result<Value> {
    let catalog: Value = serde_json::from_str(STYLES)?;
    let entries = catalog["styles"]
        .as_array()
        .context("Invalid style catalog")?;
    let entry = entries.iter().find(|s| s["id"] == id).context(
        "Unknown style preset; choose storydiffusion_line_art or storydiffusion_comic_book",
    )?;
    Ok(
        json!({"id":entry["id"],"name":entry["name"],"positive_template":entry["prompt"],"negative_prompt":entry["negative_prompt"],"source":catalog["source"],"source_sha256":catalog["source_sha256"],"catalog_sha256":sha(STYLES.as_bytes())}),
    )
}

pub(crate) fn effective_prompt(
    r: &RenderJobRequest,
    l: &Ledger,
    root: &Path,
) -> Result<(String, Option<Value>)> {
    effective_prompt_with_checks(
        r,
        l,
        root,
        &mut crate::human_review::Verification::default(),
    )
}

pub(crate) fn effective_prompt_with_checks(
    r: &RenderJobRequest,
    l: &Ledger,
    root: &Path,
    checks: &mut crate::human_review::Verification,
) -> Result<(String, Option<Value>)> {
    let selected = r.style_preset.as_deref().map(style).transpose()?;
    let mut prompt = if let Some(s) = &selected {
        let template = s["positive_template"]
            .as_str()
            .context("Missing style prompt")?;
        let negative = s["negative_prompt"]
            .as_str()
            .context("Missing style exclusions")?;
        format!(
            "{}\nVisual exclusions: {negative}",
            template.replace("{prompt}", &r.prompt)
        )
    } else {
        r.prompt.clone()
    };
    prompt.push_str(&crate::cast_gate::instructions_with_checks(
        r, l, root, checks,
    )?);
    for constraint in &r.constraints {
        prompt.push('\n');
        prompt.push_str(constraint);
    }
    crate::check_prompt_size(&prompt)?;
    Ok((prompt, selected))
}
