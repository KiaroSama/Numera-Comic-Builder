//! Map explicitly measured views to immutable supplied photographs or illustrations.
use crate::cast::{MAX_SHEET_BYTES, decode_png, text};
use crate::cast_types::ViewName;
use crate::storage::{bounded, content, sha};
use crate::{valid_hash, valid_id, validate_cast_id};
use anyhow::{Context, Result, ensure};
use image::{ImageFormat, ImageReader};
use serde::{Deserialize, Serialize};
use serde_json::{Value, json};
use std::collections::{BTreeMap, BTreeSet};
use std::io::Cursor;
use std::path::Path;

const VIEWS: [ViewName; 6] = [
    ViewName::FaceFront,
    ViewName::FaceThreeQuarter,
    ViewName::FaceProfile,
    ViewName::BodyFront,
    ViewName::BodySide,
    ViewName::BodyBack,
];

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Manifest {
    project_id: String,
    cast_id: String,
    revision: u64,
    images: Vec<Source>,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Source {
    path: String,
    sha256: String,
    locator: String,
    #[serde(default)]
    role: Role,
    #[serde(default)]
    views: Vec<Crop>,
}

#[derive(Clone, Copy, Default, Deserialize, Serialize)]
#[serde(rename_all = "snake_case")]
enum Role {
    #[default]
    Identity,
    Costume,
    Pose,
    Location,
    Prop,
    Style,
}

#[derive(Deserialize, Serialize)]
#[serde(deny_unknown_fields)]
struct Crop {
    view: ViewName,
    rect_px: [u32; 4],
}

fn inspect(root: &Path, source: &Source, bytes: &[u8]) -> Result<(&'static str, u32, u32, Value)> {
    let format = image::guess_format(bytes)?;
    let name = match format {
        ImageFormat::Jpeg => "jpeg",
        ImageFormat::Png => "png",
        ImageFormat::WebP => "webp",
        _ => anyhow::bail!("Reference images must be PNG, JPEG or WebP"),
    };
    let (width, height) = ImageReader::with_format(Cursor::new(bytes), format).into_dimensions()?;
    ensure!(
        width > 0 && height > 0 && u64::from(width) * u64::from(height) <= 48_000_000,
        "Unsupported reference image dimensions"
    );
    let working = if format == ImageFormat::Png {
        decode_png(bytes)?;
        json!({"working_path":source.path, "working_sha256":source.sha256,
               "working_origin":"original_png", "original_snapshot":source.path,
               "icc_policy":"original_png_preserved"})
    } else {
        let mut working =
            builder_render::prepare_reference_source(root, &source.path, &source.sha256)?;
        ensure!(
            working["width"] == width && working["height"] == height,
            "Reference dimensions changed during staging"
        );
        working["working_origin"] = json!("decoded_samples_png");
        working
    };
    Ok((name, width, height, working))
}

/// Report supplied six-view coverage and retain original or losslessly staged PNG inputs.
/// Only identity sources supply turnaround views; input order breaks ties between them.
pub fn cast_reference_plan(project: &Path, manifest: &Path) -> Result<Value> {
    let root = project.canonicalize()?;
    let data = bounded(manifest, 1 << 20)?;
    let input: Manifest = serde_json::from_slice(&data).context("Invalid cast reference plan")?;
    validate_cast_id(&input.cast_id)?;
    ensure!(
        valid_id(&input.project_id) && input.revision > 0,
        "Invalid project or revision"
    );
    ensure!(
        (1..=64).contains(&input.images.len()),
        "Supply between one and 64 reference originals"
    );
    let mut digests = BTreeSet::new();
    let mut selected = BTreeMap::new();
    let mut source_images = Vec::new();
    for (index, source) in input.images.iter().enumerate() {
        ensure!(
            valid_hash(&source.sha256)
                && source.path == format!("assets/sha256/{}", source.sha256)
                && text(&source.locator),
            "Reference {index} requires a managed original path, matching digest and locator"
        );
        ensure!(
            digests.insert(&source.sha256),
            "Repeat views in a single entry for each distinct reference original"
        );
        ensure!(
            source.views.len() <= VIEWS.len(),
            "Too many views in reference {index}"
        );
        let bytes = bounded(&content(&root, &source.path)?, MAX_SHEET_BYTES)?;
        ensure!(
            sha(&bytes) == source.sha256,
            "Reference {index} digest mismatch"
        );
        let (format, width, height, working) = inspect(&root, source, &bytes)
            .with_context(|| format!("Cannot verify reference {index} at {}", source.path))?;
        let mut names = BTreeSet::new();
        let mut rects = BTreeSet::new();
        for crop in &source.views {
            let [x, y, w, h] = crop.rect_px;
            ensure!(
                w > 0
                    && h > 0
                    && x.checked_add(w).is_some_and(|end| end <= width)
                    && y.checked_add(h).is_some_and(|end| end <= height),
                "Reference {index} crop leaves the stored raster"
            );
            ensure!(
                names.insert(crop.view) && rects.insert(crop.rect_px),
                "Duplicate view or physical crop in reference {index}"
            );
            // Supporting material remains visible below but cannot establish this cast identity.
            if !matches!(source.role, Role::Identity) {
                continue;
            }
            selected.entry(crop.view).or_insert_with(|| {
                json!({
                    "source_index":index, "path":source.path, "sha256":source.sha256,
                    "locator":source.locator, "role":source.role, "rect_px":crop.rect_px,
                    "width":width, "height":height,
                    "working_path":working["working_path"], "working_sha256":working["working_sha256"],
                    "working_origin":working["working_origin"],
                    "rect":[f64::from(x)/f64::from(width), f64::from(y)/f64::from(height),
                            f64::from(w)/f64::from(width), f64::from(h)/f64::from(height)]
                })
            });
        }
        source_images.push(json!({
            "index":index, "path":source.path, "sha256":source.sha256, "locator":source.locator,
            "role":source.role, "format":format, "width":width, "height":height,
            "working_path":working["working_path"], "working_sha256":working["working_sha256"],
            "working_origin":working["working_origin"], "original_snapshot":working["original_snapshot"],
            "icc_policy":working["icc_policy"],
            "bytes":bytes.len(), "views":source.views
        }));
    }
    let missing: Vec<_> = VIEWS
        .into_iter()
        .filter(|v| !selected.contains_key(v))
        .collect();
    let views: Vec<_> = VIEWS.into_iter().map(|view| {
        let source = selected.get(&view);
        json!({"view":view, "status":if source.is_some() {"supplied"} else {"missing"}, "source":source})
    }).collect();
    Ok(json!({
        "schema_version":1, "project_id":input.project_id, "cast_id":input.cast_id,
        "revision":input.revision, "manifest_sha256":sha(&data), "rect_space":"stored_raster_pixels",
        "mode":if missing.is_empty() {"reuse_complete"} else {"complete_missing"},
        "views":views, "missing_views":missing, "source_images":source_images
    }))
}
