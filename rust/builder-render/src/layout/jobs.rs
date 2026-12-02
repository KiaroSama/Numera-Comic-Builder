//! Convert approved provider jobs into one project-relative page plate.
use super::{geometry::BoxPx, plate};
use anyhow::{Context, Result, ensure};
use serde::Deserialize;
use serde_json::{Value, json};
use std::collections::HashSet;
use std::path::Path;

#[derive(Deserialize)]
struct JobAssets {
    #[serde(default)]
    preserve_color: bool,
    plan_id: String,
    page_id: String,
    width: u32,
    height: u32,
    fit: String,
    parts: Vec<Part>,
}
#[derive(Deserialize)]
struct Part {
    job_id: String,
    request_sha256: String,
    path: String,
    sha256: String,
    rect: [u32; 4],
    crop: Option<[u32; 4]>,
    panel_ids: Vec<String>,
    art_review_sha256: Option<String>,
}
pub fn assemble_page_assets(project: &Path, assets: &Value) -> Result<Value> {
    let data: JobAssets = serde_json::from_value(assets.clone())?;
    plate::positive_dimensions(data.width, data.height)?;
    ensure!(
        !data.parts.is_empty(),
        "Page layout has no accepted job parts"
    );
    ensure!(
        matches!(data.fit.as_str(), "exact" | "contain" | "cover"),
        "Unknown native fit policy {}",
        data.fit
    );
    let root = project.canonicalize()?;
    let mut assets = plate::Assets::new(&root, &root);
    let mut placements = Vec::new();
    let mut frames: Vec<BoxPx> = Vec::new();
    let mut seen = HashSet::new();
    for p in &data.parts {
        ensure!(
            !p.panel_ids.is_empty()
                && p.panel_ids
                    .iter()
                    .all(|id| super::panel_id(id) && seen.insert(id)),
            "Missing, invalid or duplicate panel ID in {}",
            p.job_id
        );
        let frame = BoxPx::from_array(p.rect)?.within(data.width, data.height)?;
        ensure!(
            !frames.iter().any(|f| f.overlaps(frame)),
            "Overlapping job parts"
        );
        frames.push(frame);
        let source = assets.source(&p.path, &p.sha256)?;
        let crop = BoxPx::from_array(p.crop.unwrap_or([0, 0, source.width, source.height]))?
            .within(source.width, source.height)?;
        if data.fit == "cover" {
            ensure!(p.crop.is_some(), "cover requires an explicit source crop");
        }
        if data.fit == "contain" {
            ensure!(
                crop.w <= frame.w && crop.h <= frame.h,
                "Native source does not fit its frame"
            );
        } else {
            ensure!(
                crop.w == frame.w && crop.h == frame.h,
                "Native source and destination dimensions differ"
            );
        }
        let x = frame.x + (frame.w - crop.w) / 2;
        let y = frame.y + (frame.h - crop.h) / 2;
        placements.push((source, crop, x, y));
    }
    let mut output = plate::paper(
        data.width,
        data.height,
        255,
        data.preserve_color,
        placements.iter().map(|(source, ..)| source),
    )?;
    let mut traces = Vec::new();
    for (p, (source, crop, x, y)) in data.parts.iter().zip(placements) {
        assets
            .paint(&mut output, &source, crop, x, y)
            .with_context(|| format!("Place job {}", p.job_id))?;
        let mut trace = json!({"job_id":p.job_id,"request_sha256":p.request_sha256,"panel_ids":p.panel_ids,"art":source.reference,"source_sha256":p.sha256,"original_encoding":source.encoding,"icc_policy":source.icc_policy,"working_png":source.working,"working_sha256":source.working_sha,"crop":crop.array(),"destination":[x,y,crop.w,crop.h]});
        if let Some(review) = &p.art_review_sha256 {
            trace["art_review_sha256"] = json!(review);
        }
        traces.push(trace);
    }
    let (art, sha256) = plate::save(&root, &output)?;
    let mut receipt = json!({"plan_id":data.plan_id,"page_id":data.page_id,"art":art,"sha256":sha256,"width":data.width,"height":data.height,"parts":traces});
    if data.preserve_color {
        receipt["preserve_color"] = json!(true);
    }
    Ok(receipt)
}
