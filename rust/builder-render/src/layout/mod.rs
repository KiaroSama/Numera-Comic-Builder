//! Place accepted panels at their original pixel scale, then resolve lettering coordinates.
mod geometry;
mod jobs;
mod original;
mod plan;
mod plate;
pub use jobs::assemble_page_assets;
use plan::{Page, Panel, Plan};

use super::{PageInput, Region, atomic_json, default_direction, default_dpi, valid_id};
use anyhow::{Context, Result, ensure};
use geometry::{BoxPx, Placement, Spaces};
use plate::{Assets, Source};
use serde_json::{Value, json};
use std::{
    collections::{BTreeSet, HashMap, HashSet},
    fs::{self, File, OpenOptions},
    path::Path,
};

/// Archive an image at its native stored orientation and expose the verified working PNG.
pub fn prepare_reference_source(project: &Path, path: &str, sha256: &str) -> Result<Value> {
    let root = project.canonicalize()?;
    let source = original::stage(&root, &root, path, sha256)?;
    Ok(json!({
        "working_path":source.working, "working_sha256":source.working_sha,
        "original_snapshot":source.reference, "icc_policy":source.icc_policy,
        "width":source.width, "height":source.height
    }))
}

struct Cell<'a> {
    spec: &'a Panel,
    source: Source,
    crop: BoxPx,
}
struct Tier<'a> {
    cells: Vec<Cell<'a>>,
    width: u32,
    height: u32,
    band: u32,
}
fn panel_id(s: &str) -> bool {
    !s.is_empty()
        && s.len() <= 128
        && s != "."
        && s != ".."
        && s.bytes()
            .all(|c| c.is_ascii_alphanumeric() || b"_-.".contains(&c))
}
fn add(a: u32, b: u32) -> Result<u32> {
    a.checked_add(b).context("Page geometry overflow")
}
fn measure<'a>(page: &'a Page, assets: &mut Assets<'_>, gutter: u32) -> Result<Vec<Tier<'a>>> {
    ensure!(!page.rows.is_empty(), "Page {} has no art rows", page.id);
    let mut ids = HashSet::new();
    let mut used: HashMap<&str, Vec<BoxPx>> = HashMap::new();
    let mut tiers = Vec::new();
    for row in &page.rows {
        ensure!(!row.panels.is_empty(), "Art row has no panels");
        let mut cells = Vec::new();
        let mut width = 0;
        let mut height = 0;
        for panel in &row.panels {
            ensure!(
                panel_id(&panel.id) && ids.insert(&panel.id),
                "Invalid or duplicate panel ID {}",
                panel.id
            );
            let source = assets
                .source(&panel.art, &panel.sha256)
                .with_context(|| format!("Read panel {}", panel.id))?;
            let crop =
                BoxPx::from_array(panel.crop.unwrap_or([0, 0, source.width, source.height]))?
                    .within(source.width, source.height)?;
            let crops = used.entry(panel.sha256.as_str()).or_default();
            ensure!(
                !crops.iter().any(|b| b.overlaps(crop)),
                "Panel {} overlaps another crop of the same source",
                panel.id
            );
            crops.push(crop);
            if !cells.is_empty() {
                width = add(width, gutter)?;
            }
            width = add(width, crop.w)?;
            height = height.max(crop.h);
            cells.push(Cell {
                spec: panel,
                source,
                crop,
            });
        }
        tiers.push(Tier {
            cells,
            width,
            height,
            band: row.caption_height,
        });
    }
    Ok(tiers)
}
fn band(x: u32, y: u32, w: u32, h: u32) -> Result<Option<BoxPx>> {
    if h == 0 {
        Ok(None)
    } else {
        Ok(Some(BoxPx::new(x, y, w, h)?))
    }
}
fn dimensions(plan: &Plan, page: &Page, tiers: &[Tier<'_>]) -> Result<(u32, u32, u32)> {
    let max_width = tiers
        .iter()
        .map(|row| row.width)
        .max()
        .context("Page has no rows")?;
    let mut rows_height = 0;
    for (i, row) in tiers.iter().enumerate() {
        if i > 0 {
            rows_height = add(rows_height, plan.gutter)?;
        }
        rows_height = add(add(rows_height, row.height)?, row.band)?;
    }
    let margins = add(plan.margin, plan.margin)?;
    let natural_w = add(margins, max_width)?;
    let natural_h = add(add(add(margins, page.header)?, page.footer)?, rows_height)?;
    let [w, h] = page.trim.or(plan.trim).unwrap_or([natural_w, natural_h]);
    ensure!(
        w >= natural_w && h >= natural_h,
        "Native rows need {natural_w} × {natural_h} pixels but trim is {w} × {h}"
    );
    plate::positive_dimensions(w, h)?;
    Ok((w, h, rows_height))
}
fn render(
    plan: &Plan,
    page: &Page,
    assets: &mut Assets<'_>,
    out: &Path,
) -> Result<(PageInput, Value)> {
    ensure!(
        page.source_pages.iter().all(|p| *p > 0),
        "Source page numbers must be positive"
    );
    let tiers = measure(page, assets, plan.gutter)?;
    let (w, h, rows_height) = dimensions(plan, page, &tiers)?;
    let page_box = BoxPx::new(0, 0, w, h)?;
    let inner = w - 2 * plan.margin;
    let header = band(plan.margin, plan.margin, inner, page.header)?;
    let footer = band(
        plan.margin,
        h - plan.margin - page.footer,
        inner,
        page.footer,
    )?;
    let places = Spaces {
        page: page_box,
        header,
        footer,
        art: None,
        caption: None,
        panel: None,
    };
    let mut regions: Vec<Region> = page
        .regions
        .iter()
        .map(|p| places.place(p))
        .collect::<Result<_>>()?;
    let sources = tiers
        .iter()
        .flat_map(|t| t.cells.iter().map(|cell| &cell.source));
    let mut canvas = plate::paper(
        w,
        h,
        page.background.unwrap_or(plan.background),
        page.preserve_color,
        sources,
    )?;
    let top = plan.margin + page.header;
    let mut y = top + (h - plan.margin - page.footer - top - rows_height) / 2;
    let mut transforms = Vec::new();
    let tier_count = tiers.len();
    for (tier_index, tier) in tiers.into_iter().enumerate() {
        let start = (w - tier.width) / 2;
        let mut offset = 0;
        for cell in tier.cells {
            let x = if plan.reading_direction == "rtl" {
                start + tier.width - offset - cell.crop.w
            } else {
                start + offset
            };
            offset = add(offset, cell.crop.w)?;
            if offset < tier.width {
                offset = add(offset, plan.gutter)?;
            }
            let dest = BoxPx::new(x, y, cell.crop.w, cell.crop.h)?;
            assets.paint(&mut canvas, &cell.source, cell.crop, x, y)?;
            let caption = band(x, y + tier.height, cell.crop.w, tier.band)?;
            let spaces = Spaces {
                art: Some(dest),
                caption,
                panel: Some(&cell.spec.id),
                ..places
            };
            for reg in &cell.spec.regions {
                regions.push(spaces.place(reg)?);
            }
            transforms.push(json!({"panel_id":cell.spec.id,"source":cell.source.reference,"source_sha256":cell.spec.sha256,"original_encoding":cell.source.encoding,"icc_policy":cell.source.icc_policy,"working_png":cell.source.working,"working_sha256":cell.source.working_sha,"crop":cell.crop.array(),"destination":dest.array(),"caption":caption.map(BoxPx::array),"scale":1}));
        }
        y = add(add(y, tier.height)?, tier.band)?;
        if tier_index + 1 < tier_count {
            y = add(y, plan.gutter)?;
        }
    }
    let mut ids = HashSet::new();
    for region in &mut regions {
        if let Some(mask) = region.effect.as_mut().and_then(|e| e.occlusion.as_mut()) {
            *mask = assets.occlusion(mask, w, h)?;
        }
        ensure!(
            valid_id(&region.id) && ids.insert(&region.id),
            "Invalid or duplicate lettering ID {}",
            region.id
        );
        ensure!(
            region
                .source_pages
                .iter()
                .all(|p| page.source_pages.contains(p)),
            "Region {} refers outside its source page list",
            region.id
        );
        ensure!(
            region.font_size.is_none_or(|v| v.is_finite() && v > 0.)
                && region.min_font_size.is_none_or(|v| v.is_finite() && v > 0.),
            "Invalid pixel font size in {}",
            region.id
        );
    }
    // Validate resolved geometry before committing a replacement layout. Composition
    // checks the final ink too, once the fonts and effects have been rendered.
    if !page.safe_cuts_y.is_empty() {
        use crate::text_map::{Bounds, protected_span, validate_cuts};
        let spans = regions
            .iter()
            .map(|r| {
                let bounds = Bounds {
                    x: r.x,
                    y: r.y,
                    width: r.w,
                    height: r.h,
                };
                protected_span(bounds, None, r.tail_x.zip(r.tail_y).map(|(x, y)| [x, y]))
            })
            .collect::<Result<Vec<_>>>()?;
        validate_cuts(&page.safe_cuts_y, h, &spans)?;
    }
    let (art, digest) = plate::save(out, &canvas)?;
    let mut receipt = json!({"page_id":page.id,"art":art,"sha256":digest,"width":w,"height":h,"bits_per_sample":canvas.info.bit_depth as u8,"panels":transforms});
    if page.preserve_color {
        receipt["preserve_color"] = json!(true);
    }
    Ok((
        PageInput {
            id: page.id.clone(),
            safe_cuts_y: page.safe_cuts_y.clone(),
            title: page.title.clone(),
            source_pages: page.source_pages.clone(),
            art,
            regions,
        },
        receipt,
    ))
}

pub(crate) struct PlateBinding {
    pub sha256: String,
    pub width: u32,
    pub height: u32,
}

/// Read the generated receipt before the compositor publishes new page pointers.
/// Manual composition inputs omit both receipt fields.
pub(crate) fn plate_bindings(
    base: &Path,
    input: &crate::CompositionInput,
    raw: &serde_json::Value,
) -> Result<std::collections::BTreeMap<String, PlateBinding>> {
    let mut bindings = std::collections::BTreeMap::new();
    let path = raw.get("layout_receipt");
    let hash = raw.get("layout_receipt_sha256");
    if path.is_none() && hash.is_none() {
        return Ok(bindings);
    }
    let path = path
        .and_then(serde_json::Value::as_str)
        .context("Missing layout receipt path; re-layout the book")?;
    let hash = hash
        .and_then(serde_json::Value::as_str)
        .context("Missing layout receipt digest; re-layout the book")?;
    let receipt: serde_json::Value = serde_json::from_reader(
        crate::raster::verified_reader(&crate::safe_asset(base, path)?, hash)
            .context("Layout receipt changed; re-layout the book")?,
    )?;
    let records = receipt["pages"]
        .as_array()
        .context("Invalid layout receipt pages; re-layout the book")?;
    ensure!(
        receipt["schema_version"] == 1 && records.len() == input.pages.len(),
        "Layout receipt does not cover the composition; re-layout the book"
    );
    for page in &input.pages {
        let record = records
            .iter()
            .find(|record| record["page_id"] == page.id)
            .with_context(|| {
                format!(
                    "Missing layout receipt for page {}; re-layout the book",
                    page.id
                )
            })?;
        ensure!(
            record["art"] == page.art,
            "Plate path changed for page {}; re-layout the book",
            page.id
        );
        let sha256 = record["sha256"]
            .as_str()
            .context("Missing layout plate digest")?
            .to_owned();
        let width = record["width"]
            .as_u64()
            .and_then(|n| u32::try_from(n).ok())
            .context("Invalid layout plate width")?;
        let height = record["height"]
            .as_u64()
            .and_then(|n| u32::try_from(n).ok())
            .context("Invalid layout plate height")?;
        bindings.insert(
            page.id.clone(),
            PlateBinding {
                sha256,
                width,
                height,
            },
        );
    }
    Ok(bindings)
}

/// Serialize layout generation and in-place lettering edits in one directory.
pub fn lock_layout(directory: &Path) -> Result<File> {
    lock_layout_after(directory, || Ok(()))
}

/// Check a first edit before creating a persistent lock in a new directory.
pub fn lock_layout_after(
    directory: &Path,
    validate_first: impl FnOnce() -> Result<()>,
) -> Result<File> {
    let path = directory.join(".layout.lock");
    if !path.try_exists()? {
        validate_first()?;
    }
    let lock = OpenOptions::new()
        .read(true)
        .write(true)
        .create(true)
        .truncate(false)
        .open(path)?;
    lock.lock()?;
    Ok(lock)
}

/// Prepare every accepted panel before atomically updating the composition manifest.
/// The destination is a directory and its old manifest stays usable after a failed retry.
pub fn prepare_layout(plan: &Path, destination: &Path) -> Result<Value> {
    let input = plan.canonicalize()?;
    let bytes = fs::read(&input)?;
    let plan: Plan = serde_json::from_slice(&bytes)?;
    ensure!(
        !plan.pages.is_empty() && !plan.title.trim().is_empty(),
        "Layout requires a book title and pages"
    );
    ensure!(
        plan.dpi.is_finite() && plan.dpi > 0.,
        "DPI must be finite and positive"
    );
    ensure!(
        matches!(plan.reading_direction.as_str(), "rtl" | "ltr" | "vertical"),
        "Invalid reading direction"
    );
    fs::create_dir_all(destination)?;
    let out = destination.canonicalize()?;
    let _lock = lock_layout(&out)?;
    let mut assets = Assets::new(input.parent().context("Missing plan directory")?, &out);
    let mut ids = HashSet::new();
    let mut prepared = Vec::new();
    let mut records = Vec::new();
    for page in &plan.pages {
        ensure!(
            valid_id(&page.id) && ids.insert(&page.id),
            "Invalid or duplicate layout page ID {}",
            page.id
        );
        let (p, r) = render(&plan, page, &mut assets, &out)
            .with_context(|| format!("Prepare layout page {}", page.id))?;
        let spans: BTreeSet<_> = page
            .source_span_ids
            .iter()
            .chain(p.regions.iter().flat_map(|r| &r.source_span_ids))
            .collect();
        let beats: BTreeSet<_> = page
            .beat_ids
            .iter()
            .chain(p.regions.iter().flat_map(|r| &r.beat_ids))
            .collect();
        let mut entry = serde_json::to_value(&p)?;
        if page.preserve_color {
            entry["preserve_color"] = json!(true);
        }
        entry["source_span_ids"] = json!(spans);
        entry["beat_ids"] = json!(beats);
        prepared.push(entry);
        records.push(r);
    }
    let plan_sha = crate::raster::sha(&bytes);
    let mut receipt = json!({"schema_version":1,"source_plan_sha256":plan_sha,"monochrome":"native grayscale; BT.601 encoded RGB intensity; alpha flattened on white; highest source precision retained","pages":records});
    if plan.pages.iter().any(|p| p.preserve_color) {
        receipt["preserve_color"] = json!(
            "Marked pages retain native RGB samples, with neutral grayscale replicated and straight alpha composited onto paper at the highest source precision."
        );
    }
    let receipt_data = serde_json::to_vec_pretty(&receipt)?;
    let receipt_sha = crate::raster::sha(&receipt_data);
    let dir = plate::checked_dir(&out, "assets/layouts")?;
    let mut tmp = tempfile::NamedTempFile::new_in(dir)?;
    std::io::Write::write_all(&mut tmp, &receipt_data)?;
    let rel = format!("assets/layouts/{receipt_sha}.json");
    plate::keep(tmp, &out.join(&rel), &receipt_sha)?;
    let manifest = json!({"title":plan.title,"dpi":plan.dpi,"reading_direction":plan.reading_direction,"layout_receipt":rel,"layout_receipt_sha256":receipt_sha,"pages":prepared});
    let path = out.join("composition.json");
    let destination = crate::output::Directory::output(destination)?;
    atomic_json(&destination, "composition.json", &manifest)?;
    Ok(
        json!({"composition":path,"sha256":crate::raster::file_sha(&path)?,"pages":plan.pages.len(),"layout_receipt":out.join(rel),"layout_receipt_sha256":receipt_sha}),
    )
}
