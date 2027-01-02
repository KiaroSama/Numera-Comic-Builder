//! Persistent, independently reviewed turnaround sheets and named appearance states.
use crate::cast_types::{Decision, Review, Revision, Sheet, ViewName};
use crate::storage::{
    bounded, content, document, sha, subdir, timestamp, with_ledger, write_atomic,
};
use crate::{valid_hash, valid_id, validate_cast_id};
use anyhow::{Context, Result, ensure};
use image::{ImageFormat, ImageReader, Limits};
use serde_json::{Value, json};
use std::collections::{BTreeMap, BTreeSet};
use std::io::Cursor;
use std::path::Path;

pub(crate) const MAX_SHEET_BYTES: usize = 128 << 20;

pub(crate) fn text(value: &str) -> bool {
    !value.trim().is_empty() && value.len() <= 8_192 && !value.contains('\0')
}

pub(crate) fn sheet_hash(sheet: &Sheet) -> Result<String> {
    Ok(sha(&serde_json::to_vec(sheet)?))
}

pub(crate) fn decode_png(bytes: &[u8]) -> Result<image::DynamicImage> {
    ensure!(
        image::guess_format(bytes)? == ImageFormat::Png,
        "Cast references require original PNGs"
    );
    let (w, h) =
        ImageReader::with_format(Cursor::new(bytes), ImageFormat::Png).into_dimensions()?;
    ensure!(
        w > 0 && h > 0 && u64::from(w) * u64::from(h) <= 48_000_000,
        "Unsupported cast sheet dimensions"
    );
    let mut limits = Limits::default();
    limits.max_alloc = Some(384 << 20);
    // Review decisions and visible-pixel digests describe one still raster.
    // The gallery embeds the original bytes, which must not contain other frames.
    {
        let probe =
            image::codecs::png::PngDecoder::with_limits(Cursor::new(bytes), limits.clone())?;
        ensure!(
            !probe.is_apng()?,
            "Cast references require still PNGs, not APNG"
        );
    }
    let mut reader = ImageReader::with_format(Cursor::new(bytes), ImageFormat::Png);
    reader.limits(limits);
    let decoded = reader.decode().context("Could not decode cast sheet PNG")?;
    // Check native alpha samples, without converting away small nonzero values.
    // A different digest or hidden RGB is not evidence of visible artwork.
    let visible = match &decoded {
        image::DynamicImage::ImageLumaA8(i) => i
            .as_raw()
            .as_chunks::<2>()
            .0
            .iter()
            .any(|pixel| pixel[1] != 0),
        image::DynamicImage::ImageLumaA16(i) => i
            .as_raw()
            .as_chunks::<2>()
            .0
            .iter()
            .any(|pixel| pixel[1] != 0),
        image::DynamicImage::ImageRgba8(i) => i
            .as_raw()
            .as_chunks::<4>()
            .0
            .iter()
            .any(|pixel| pixel[3] != 0),
        image::DynamicImage::ImageRgba16(i) => i
            .as_raw()
            .as_chunks::<4>()
            .0
            .iter()
            .any(|pixel| pixel[3] != 0),
        _ => true,
    };
    ensure!(visible, "Cast references contain no visible pixels");
    Ok(decoded)
}

fn validate_sources(sheet: &Sheet, root: &Path) -> Result<()> {
    validate_cast_id(&sheet.cast_id)?;
    ensure!(
        valid_id(&sheet.project_id)
            && valid_id(&sheet.artist_id)
            && sheet.revision > 0
            && text(&sheet.identity),
        "Missing cast identity, artist or revision"
    );
    ensure!(
        !sheet.sources.is_empty() && sheet.sources.len() <= 128,
        "Cast sheets require source and rights provenance"
    );
    for s in &sheet.sources {
        ensure!(
            text(&s.locator) && valid_hash(&s.sha256) && text(&s.rights),
            "Incomplete cast source or rights statement"
        );
        if let Some(path) = &s.path {
            ensure!(
                sha(&bounded(&content(root, path)?, MAX_SHEET_BYTES)?) == s.sha256,
                "Cast source digest changed"
            );
        }
    }
    ensure!(
        !sheet.states.is_empty() && sheet.states.len() <= 256,
        "Missing or excessive cast appearance states"
    );
    let mut ids = BTreeSet::new();
    for s in &sheet.states {
        ensure!(
            valid_id(&s.state_id)
                && ids.insert(&s.state_id)
                && text(&s.costume)
                && text(&s.lighting)
                && text(&s.continuity),
            "Appearance state needs a unique ID, costume, lighting and continuity"
        );
    }
    Ok(())
}

pub(crate) fn view_bounds(rect: [f64; 4], w: u32, h: u32) -> Result<[u32; 4]> {
    let [x, y, width, height] = rect;
    ensure!(
        rect.iter().all(|c| c.is_finite())
            && x >= 0.0
            && y >= 0.0
            && width > 0.0
            && height > 0.0
            && x + width <= 1.0 + f64::EPSILON
            && y + height <= 1.0 + f64::EPSILON,
        "Invalid normalized cast view bounds"
    );
    Ok([
        (x * f64::from(w)).round() as u32,
        (y * f64::from(h)).round() as u32,
        ((x + width) * f64::from(w)).round() as u32,
        ((y + height) * f64::from(h)).round() as u32,
    ])
}

fn verify_views(sheet: &mut Sheet, root: &Path, import: bool) -> Result<()> {
    ensure!(
        sheet.views.len() == 6,
        "Provide all six face and body views"
    );
    let mut names = BTreeSet::new();
    let mut rectangles = Vec::<(String, ViewName, [u32; 4])>::new();
    let mut known = BTreeMap::new();
    let store = subdir(&subdir(root, "assets")?, "cast")?;
    for v in &mut sheet.views {
        ensure!(
            names.insert(v.view) && valid_hash(&v.sha256),
            "Duplicate view name or invalid sheet digest"
        );
        let original = format!("assets/cast/{}.png", v.sha256);
        ensure!(import || v.path == original, "Unbound cast sheet asset");
        let src = content(root, &v.path)?;
        let key = (src.clone(), v.sha256.clone());
        let (w, h) = if let Some(dim) = known.get(&key) {
            *dim
        } else {
            let bytes = bounded(&src, MAX_SHEET_BYTES)?;
            ensure!(sha(&bytes) == v.sha256, "Cast PNG digest mismatch");
            let decoded = decode_png(&bytes)?;
            let dimensions = (decoded.width(), decoded.height());
            if import {
                let dst = store.join(format!("{}.png", v.sha256));
                ensure!(!dst.is_symlink(), "Invalid cast storage path");
                if dst.try_exists()? {
                    ensure!(
                        sha(&bounded(&dst, MAX_SHEET_BYTES)?) == v.sha256,
                        "Stored cast PNG changed"
                    );
                } else {
                    write_atomic(&dst, &bytes)?;
                }
            }
            known.insert(key, dimensions);
            dimensions
        };
        let bounds = view_bounds(v.rect, w, h)?;
        ensure!(
            bounds[2] > bounds[0]
                && bounds[3] > bounds[1]
                && !rectangles
                    .iter()
                    .any(|(digest, _, old)| digest == &v.sha256 && old == &bounds),
            "Cast views must cover distinct, nonempty pixel regions"
        );
        // A one-pixel shift is not a new angle. Compare face views with face
        // views and body views with body views: a face crop inside a full-body
        // view can be legitimate, but nearly identical same-kind crops cannot.
        let is_face = |name: ViewName| {
            matches!(
                name,
                ViewName::FaceFront | ViewName::FaceThreeQuarter | ViewName::FaceProfile
            )
        };
        let area = |r: [u32; 4]| u64::from(r[2] - r[0]) * u64::from(r[3] - r[1]);
        for (digest, name, old) in &rectangles {
            if digest != &v.sha256 || is_face(*name) != is_face(v.view) {
                continue;
            }
            let width = old[2].min(bounds[2]).saturating_sub(old[0].max(bounds[0]));
            let height = old[3].min(bounds[3]).saturating_sub(old[1].max(bounds[1]));
            let overlap = u64::from(width) * u64::from(height);
            ensure!(
                overlap * 10 < area(*old).min(area(bounds)) * 9,
                "Cast angle crops reuse at least 90% of the same pixel region"
            );
        }
        rectangles.push((v.sha256.clone(), v.view, bounds));
        v.path = original;
    }
    sheet.views.sort_by_key(|v| v.view);
    Ok(())
}

pub fn cast_register(project: &Path, request: &Path) -> Result<Value> {
    let mut sheet: Sheet = document(request)?;
    with_ledger(project, true, |l, root, _| {
        validate_sources(&sheet, root)?;
        if sheet.source_selection.is_none() || sheet.views.iter().any(|v| v.variants.is_some()) {
            let old = l
                .cast
                .get(&sheet.project_id)
                .and_then(|c| c.get(&sheet.cast_id))
                .and_then(|vs| vs.iter().find(|v| v.sheet.revision == sheet.revision));
            if let Some(old) = old
                && sheet_hash(&sheet)? == old.sheet_sha256
            {
                return Ok(serde_json::to_value(old)?);
            }
            anyhow::bail!(
                "New cast revisions require source_selection and original color, monochrome and sketch inputs"
            );
        }
        crate::cast_variants::register(&mut sheet, root, &l.jobs)?;
        verify_views(&mut sheet, root, true)?;
        let hash = sheet_hash(&sheet)?;
        let versions = l
            .cast
            .entry(sheet.project_id.clone())
            .or_default()
            .entry(sheet.cast_id.clone())
            .or_default();
        if let Some(v) = versions.iter().find(|v| v.sheet.revision == sheet.revision) {
            ensure!(
                v.sheet_sha256 == hash,
                "A different sheet already owns that revision"
            );
            return Ok(serde_json::to_value(v)?);
        }
        ensure!(
            versions
                .last()
                .is_none_or(|v| sheet.revision > v.sheet.revision),
            "Cast revision was superseded"
        );
        let version = Revision {
            sheet,
            sheet_sha256: hash,
            registered_unix_s: timestamp()?,
            reviewed_unix_s: None,
            review: None,
        };
        let value = serde_json::to_value(&version)?;
        versions.push(version);
        Ok(value)
    })
}

pub fn cast_review(project: &Path, request: &Path) -> Result<Value> {
    let review: Review = document(request)?;
    ensure!(
        valid_id(&review.reviewer_id) && text(&review.notes),
        "Provide reviewer ID and visual review notes"
    );
    with_ledger(project, true, |l, root, _| {
        let v = l
            .cast
            .get_mut(&review.project_id)
            .and_then(|c| c.get_mut(&review.cast_id))
            .and_then(|v| v.last_mut())
            .context("Unknown cast identity")?;
        ensure!(
            v.sheet.revision == review.revision
                && v.sheet_sha256 == review.sheet_sha256
                && sheet_hash(&v.sheet)? == review.sheet_sha256,
            "Review targeted a stale or changed sheet"
        );
        ensure!(
            !v.sheet.artist_id.eq_ignore_ascii_case(&review.reviewer_id),
            "An artist cannot approve their own cast sheet"
        );
        if let Some(prev) = &v.review {
            ensure!(
                prev == &review,
                "This revision has a final review; register a new revision for changes"
            );
            return Ok(serde_json::to_value(v)?);
        }
        if review.decision == Decision::Accept {
            ensure!(
                crate::cast_variants::reviewed(&review),
                "Confirm visual review of color, monochrome and sketch"
            );
            crate::cast_variants::verify(&v.sheet, root, true)?;
            validate_sources(&v.sheet, root)?;
            verify_views(&mut v.sheet, root, false)?;
        }
        v.reviewed_unix_s = Some(timestamp()?);
        v.review = Some(review);
        Ok(serde_json::to_value(v)?)
    })
}

pub fn cast_list(project: &Path) -> Result<Value> {
    with_ledger(project, false, |l, _, _| {
        let mut legacy = Vec::new();
        for casts in l.cast.values() {
            for versions in casts.values() {
                for v in versions
                    .iter()
                    .filter(|v| v.sheet.source_selection.is_none())
                {
                    legacy.push(json!({"project_id":v.sheet.project_id,"cast_id":v.sheet.cast_id,"revision":v.sheet.revision,"sheet_sha256":v.sheet_sha256,"status":"legacy_single_rendition"}));
                }
            }
        }
        Ok(json!({"cast":l.cast,"legacy_sheet_revisions":legacy}))
    })
}
