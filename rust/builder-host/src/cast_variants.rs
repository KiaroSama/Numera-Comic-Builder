//! Preserve the official reference and record how each of the three renditions was made.
use crate::cast::{MAX_SHEET_BYTES, decode_png, text, view_bounds};
use crate::cast_types::{Authority, Companion, Origin, Rendition, Review, Sheet, Variants};
use crate::storage::{bounded, content, sha, subdir, write_atomic};
use crate::types::{Intent, Job, State};
use crate::valid_hash;
use anyhow::{Context, Result, ensure};
use image::{ColorType, DynamicImage};
use serde_json::{Value, json};
use std::collections::{BTreeMap, BTreeSet};
use std::path::Path;

#[derive(Clone)]
struct Picture {
    path: String,
    hash: String,
    dimensions: (u32, u32),
    chroma: Chroma,
    luma: String,
    color: ColorType,
    visible_views: Vec<bool>,
}

#[derive(Clone, Default)]
struct Chroma {
    first: Option<[usize; 2]>,
    count: usize,
    bit_depth: u8,
}

fn chromatic<T: Copy + Default + PartialEq, const N: usize>(
    samples: &[T],
    width: usize,
    bit_depth: u8,
) -> Chroma {
    let mut result = Chroma {
        bit_depth,
        ..Chroma::default()
    };
    for (index, pixel) in samples.as_chunks::<N>().0.iter().enumerate() {
        if (N == 3 || pixel[N - 1] != T::default())
            && (pixel[0] != pixel[1] || pixel[1] != pixel[2])
        {
            result.first.get_or_insert([index % width, index / width]);
            result.count += 1;
        }
    }
    result
}

fn image_chroma(image: &DynamicImage) -> Chroma {
    let width = image.width() as usize;
    match image {
        DynamicImage::ImageRgb8(i) => chromatic::<_, 3>(i.as_raw(), width, 8),
        DynamicImage::ImageRgba8(i) => chromatic::<_, 4>(i.as_raw(), width, 8),
        DynamicImage::ImageRgb16(i) => chromatic::<_, 3>(i.as_raw(), width, 16),
        DynamicImage::ImageRgba16(i) => chromatic::<_, 4>(i.as_raw(), width, 16),
        _ => Chroma {
            bit_depth: (image.color().bits_per_pixel() / u16::from(image.color().channel_count()))
                as u8,
            ..Chroma::default()
        },
    }
}

// Preserve the native alpha threshold when computing the sketch comparison.
// Hidden RGB/gray values under zero alpha cannot constitute distinct visible artwork.
fn zero_hidden_luma<T: Copy + Default + PartialEq, const N: usize>(
    luma: &mut image::GrayImage,
    samples: &[T],
) {
    for (pixel, source) in luma.pixels_mut().zip(samples.as_chunks::<N>().0) {
        if source[N - 1] == T::default() {
            pixel[0] = 0;
        }
    }
}

fn visible_luma_digest(image: &DynamicImage) -> String {
    let mut luma = image.to_luma8();
    match image {
        DynamicImage::ImageLumaA8(i) => zero_hidden_luma::<_, 2>(&mut luma, i.as_raw()),
        DynamicImage::ImageLumaA16(i) => zero_hidden_luma::<_, 2>(&mut luma, i.as_raw()),
        DynamicImage::ImageRgba8(i) => zero_hidden_luma::<_, 4>(&mut luma, i.as_raw()),
        DynamicImage::ImageRgba16(i) => zero_hidden_luma::<_, 4>(&mut luma, i.as_raw()),
        _ => {}
    }
    sha(luma.as_raw())
}

// A sheet may contain visible artwork outside a selected view. Check that view
// in the original sample precision, without allocating a second raster.
fn visible_samples<T: Copy + Default + PartialEq, const N: usize>(
    samples: &[T],
    width: usize,
    bounds: [u32; 4],
) -> bool {
    let [left, top, right, bottom] = bounds.map(|v| v as usize);
    let (pixels, _) = samples.as_chunks::<N>();
    (top..bottom).any(|y| {
        pixels[y * width + left..y * width + right]
            .iter()
            .any(|pixel| pixel[N - 1] != T::default())
    })
}

fn visible_view(image: &DynamicImage, rect: [f64; 4]) -> bool {
    let Ok(bounds) = view_bounds(rect, image.width(), image.height()) else {
        return false;
    };
    if bounds[2] <= bounds[0] || bounds[3] <= bounds[1] {
        return false;
    }
    let w = image.width() as usize;
    match image {
        DynamicImage::ImageLumaA8(i) => visible_samples::<_, 2>(i.as_raw(), w, bounds),
        DynamicImage::ImageLumaA16(i) => visible_samples::<_, 2>(i.as_raw(), w, bounds),
        DynamicImage::ImageRgba8(i) => visible_samples::<_, 4>(i.as_raw(), w, bounds),
        DynamicImage::ImageRgba16(i) => visible_samples::<_, 4>(i.as_raw(), w, bounds),
        _ => true,
    }
}

fn require_visible_view(picture: &Picture, index: usize, role: &str) -> Result<()> {
    ensure!(
        picture.visible_views[index],
        "Cast {role} view contains no visible pixels in its selected rectangle"
    );
    Ok(())
}

/// Inspect authority input before commissioning its two companion renditions.
pub fn sheet_chroma(path: &Path) -> Result<Value> {
    let image = decode_png(&bounded(path, MAX_SHEET_BYTES)?)?;
    let chroma = image_chroma(&image);
    let rgb = matches!(
        image.color(),
        ColorType::Rgb8 | ColorType::Rgba8 | ColorType::Rgb16 | ColorType::Rgba16
    );
    Ok(json!({
        "width": image.width(), "height": image.height(), "bit_depth": chroma.bit_depth,
        "first_unequal_visible_rgb_pixel": chroma.first,
        "unequal_visible_rgb_pixels": chroma.count,
        "monochrome_authority_allowed": chroma.count == 0,
        "color_authority_allowed": rgb && chroma.count > 0,
        "color_authority_requires_achromatic_reason": rgb && chroma.count == 0,
        "coordinate_origin": "zero_based_top_left"
    }))
}

fn persist(root: &Path, bytes: &[u8], hash: &str) -> Result<String> {
    let dir = subdir(&subdir(root, "assets")?, "cast")?;
    let path = dir.join(format!("{hash}.png"));
    ensure!(!path.is_symlink(), "Invalid cast rendition location");
    if path.try_exists()? {
        ensure!(
            sha(&bounded(&path, MAX_SHEET_BYTES)?) == hash,
            "Stored cast rendition has changed"
        );
    } else {
        write_atomic(&path, bytes)?;
    }
    Ok(format!("assets/cast/{hash}.png"))
}

fn picture(
    root: &Path,
    path: &str,
    hash: &str,
    cache: &mut BTreeMap<(String, String), Picture>,
    rects: &[[f64; 4]],
) -> Result<Picture> {
    ensure!(valid_hash(hash), "Invalid rendition hash");
    let key = (path.to_owned(), hash.to_owned());
    if let Some(existing) = cache.get(&key) {
        return Ok(existing.clone());
    }
    let bytes = bounded(&content(root, path)?, MAX_SHEET_BYTES)?;
    ensure!(
        sha(&bytes) == hash,
        "Cast rendition digest mismatch for {path}"
    );
    let image = decode_png(&bytes)?;
    let chroma = image_chroma(&image);
    let p = Picture {
        path: persist(root, &bytes, hash)?,
        hash: hash.to_owned(),
        dimensions: (image.width(), image.height()),
        chroma,
        luma: visible_luma_digest(&image),
        color: image.color(),
        visible_views: rects
            .iter()
            .map(|&rect| visible_view(&image, rect))
            .collect(),
    };
    cache.insert(key, p.clone());
    Ok(p)
}

fn rendition(p: &Picture, origin: Origin, source: &str) -> Rendition {
    Rendition {
        path: p.path.clone(),
        sha256: p.hash.clone(),
        origin,
        source_sha256: source.to_owned(),
        job_id: None,
        job_request_sha256: None,
    }
}

fn companion(
    c: &Companion,
    p: &Picture,
    sheet_id: (&str, &str),
    jobs: &BTreeMap<String, Job>,
    rights: &BTreeSet<String>,
) -> Result<Rendition> {
    let mut r = rendition(p, c.origin, &c.source_sha256);
    if c.origin == Origin::SuppliedSketch {
        ensure!(
            c.job_id.is_none() && rights.contains(&c.sha256),
            "A supplied sketch needs its own matching licensed source row"
        );
    } else {
        let j = c
            .job_id
            .as_ref()
            .and_then(|id| jobs.get(id))
            .context("Host rendition needs an accepted preparatory job")?;
        ensure!(
            j.state == State::Succeeded
                && j.request.intent == Some(Intent::CharacterSheet)
                && j.request.project_id == sheet_id.0
                && j.request
                    .cast_ids
                    .as_deref()
                    .is_some_and(|ids| ids.len() == 1 && ids[0] == sheet_id.1),
            "Rendition job belongs to a different cast, project or intent"
        );
        let result = j.result.as_ref().context("Missing rendition job receipt")?;
        let receipt = &result["receipt"];
        ensure!(
            receipt["file_sha256"] == c.sha256
                && receipt["request_sha256"] == j.request_sha256
                && receipt["original"] == true
                && matches!(
                    receipt["evidence"].as_str(),
                    Some("host_reported" | "local_service_reported")
                )
                && j.request
                    .references
                    .iter()
                    .any(|r| r.sha256 == c.source_sha256),
            "Companion must be the original returned by a host job bound to this source"
        );
        r.job_id = c.job_id.clone();
        r.job_request_sha256 = Some(j.request_sha256.clone());
    }
    Ok(r)
}

pub(crate) fn register(sheet: &mut Sheet, root: &Path, jobs: &BTreeMap<String, Job>) -> Result<()> {
    let selection = sheet
        .source_selection
        .as_ref()
        .context("Missing cast source selection")?;
    ensure!(
        text(&selection.era) && text(&selection.evidence),
        "Identify the story era and evidence for choosing the authoritative source"
    );
    let neutral = selection.achromatic_reason.as_deref().is_some_and(text);
    ensure!(sheet.views.len() == 6, "Supply six cast views");
    let rights = sheet.sources.iter().map(|s| s.sha256.clone()).collect();
    let mut cache = BTreeMap::new();
    let mut derived = BTreeMap::<String, Picture>::new();
    let rects: Vec<_> = sheet.views.iter().map(|v| v.rect).collect();
    for (index, v) in sheet.views.iter_mut().enumerate() {
        let source = picture(root, &v.path, &v.sha256, &mut cache, &rects)?;
        // Preserve the registration geometry check and its established error.
        let bounds = view_bounds(v.rect, source.dimensions.0, source.dimensions.1)?;
        ensure!(
            bounds[2] > bounds[0] && bounds[3] > bounds[1],
            "Cast views must cover distinct, nonempty pixel regions"
        );
        require_visible_view(&source, index, "authority")?;
        let authority = rendition(&source, Origin::AuthoritativeInput, &source.hash);
        let (color, mono, mono_picture) = match selection.authority {
            Authority::Color => {
                ensure!(
                    v.color.is_none()
                        && (source.chroma.count > 0 || neutral)
                        && matches!(
                            source.color,
                            ColorType::Rgb8
                                | ColorType::Rgba8
                                | ColorType::Rgb16
                                | ColorType::Rgba16
                        ),
                    "Color authority needs an RGB(A) source with color or a documented achromatic design"
                );
                let gray = if let Some(g) = derived.get(&source.hash) {
                    g.clone()
                } else {
                    let bytes = bounded(&content(root, &source.path)?, MAX_SHEET_BYTES)?;
                    let working = builder_render::grayscale_reference_png(&bytes)?;
                    let digest = sha(&working);
                    let path = persist(root, &working, &digest)?;
                    let g = picture(root, &path, &digest, &mut cache, &rects)?;
                    derived.insert(source.hash.clone(), g.clone());
                    g
                };
                require_visible_view(&gray, index, "monochrome")?;
                (
                    authority,
                    rendition(&gray, Origin::NativeBt601, &source.hash),
                    gray,
                )
            }
            Authority::Monochrome => {
                ensure!(
                    source.chroma.count == 0,
                    "Monochrome authority contains {} unequal visible RGB pixels ({}-bit; first at zero-based {:?}). Retain the RGB master as color authority or obtain a genuinely neutral original",
                    source.chroma.count,
                    source.chroma.bit_depth,
                    source.chroma.first.unwrap_or_default()
                );
                let c = v
                    .color
                    .as_ref()
                    .context("A monochrome authority requires a host-colorized companion")?;
                ensure!(
                    c.origin == Origin::HostColorized && c.source_sha256 == source.hash,
                    "Colorization must cite the original monochrome source"
                );
                let p = picture(root, &c.path, &c.sha256, &mut cache, &rects)?;
                ensure!(
                    (p.chroma.count > 0 || neutral)
                        && matches!(
                            p.color,
                            ColorType::Rgb8
                                | ColorType::Rgba8
                                | ColorType::Rgb16
                                | ColorType::Rgba16
                        )
                        && p.hash != source.hash
                        && p.dimensions == source.dimensions,
                    "Color companion needs actual color and matching dimensions"
                );
                require_visible_view(&p, index, "color")?;
                (
                    companion(c, &p, (&sheet.project_id, &sheet.cast_id), jobs, &rights)?,
                    authority,
                    source.clone(),
                )
            }
        };
        let s = v
            .sketch
            .as_ref()
            .context("Supply a genuine six-view sketch; a filtered duplicate is insufficient")?;
        ensure!(
            matches!(s.origin, Origin::HostSketch | Origin::SuppliedSketch)
                && (s.source_sha256 == source.hash
                    || s.source_sha256 == color.sha256
                    || s.source_sha256 == mono.sha256),
            "Sketch provenance must identify its source in this turnaround"
        );
        let p = picture(root, &s.path, &s.sha256, &mut cache, &rects)?;
        ensure!(
            p.dimensions == source.dimensions
                && p.hash != color.sha256
                && p.hash != mono.sha256
                && p.luma != mono_picture.luma
                && p.luma != source.luma,
            "Sketch needs distinct drawn artwork at the same dimensions"
        );
        require_visible_view(&p, index, "sketch")?;
        let sketch = companion(s, &p, (&sheet.project_id, &sheet.cast_id), jobs, &rights)?;
        v.path = mono.path.clone();
        v.sha256 = mono.sha256.clone();
        v.variants = Some(Variants {
            color,
            monochrome: mono,
            sketch,
            width: source.dimensions.0,
            height: source.dimensions.1,
        });
        v.color = None;
        v.sketch = None;
    }
    Ok(())
}

pub(crate) fn reviewed(review: &Review) -> bool {
    let Some(list) = &review.reviewed_renditions else {
        return false;
    };
    list.len() == 3
        && ["color", "monochrome", "sketch"]
            .iter()
            .all(|name| list.iter().any(|s| s.as_str() == *name))
}

pub(crate) fn verify(sheet: &Sheet, root: &Path, decode: bool) -> Result<()> {
    ensure!(
        sheet.source_selection.is_some(),
        "Legacy cast sheet has no complete three-rendition review; register a new revision"
    );
    let mut checked = BTreeSet::new();
    for v in &sheet.views {
        let refs = v
            .variants
            .as_ref()
            .context("All three cast renditions are required")?;
        ensure!(
            v.sha256 == refs.monochrome.sha256 && v.path == refs.monochrome.path,
            "Manga view differs from the registered monochrome rendition"
        );
        for r in [&refs.color, &refs.monochrome, &refs.sketch] {
            ensure!(
                valid_hash(&r.sha256) && r.path == format!("assets/cast/{}.png", r.sha256),
                "Invalid cast rendition binding"
            );
            if checked.insert(&r.path) {
                let bytes = bounded(&content(root, &r.path)?, MAX_SHEET_BYTES)?;
                ensure!(
                    sha(&bytes) == r.sha256,
                    "Stored {} rendition changed",
                    r.path
                );
                if decode {
                    let image = decode_png(&bytes)?;
                    ensure!(
                        (image.width(), image.height()) == (refs.width, refs.height),
                        "Cast rendition geometry differs"
                    );
                }
            }
        }
    }
    Ok(())
}
