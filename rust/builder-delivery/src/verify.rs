use crate::model::{self, Bounds, Map, MappedRegion, Snapshot};
use anyhow::{Context, Result, ensure};
use builder_gpu::PageComparator;
use builder_render::{
    ComposedPage, EffectRenderer, FontFace, InkBounds, InkCanvas, ReaderTextEvidence, paint_shell,
    raster::Raster, require_visible_ink,
};
use fontdue::{Font, FontSettings};
use serde_json::{Value, json};
use std::{
    collections::{BTreeMap, HashSet},
    fs,
    path::Path,
};

struct Typeface {
    bytes: Vec<u8>,
    raster: Font,
}
type Fonts = BTreeMap<String, Typeface>;

fn load_fonts(snapshot: &Snapshot, map: &Map, fonts: &mut Fonts) -> Result<()> {
    let mut declared = BTreeMap::new();
    let styled = map.fonts.iter().any(|f| f.font_face.is_some());
    for entry in &map.fonts {
        let key = &entry.sha256;
        ensure!(
            model::is_hash(key) && declared.insert(key.as_str(), entry.font_face).is_none(),
            "Malformed or duplicate font entry"
        );
        if !fonts.contains_key(key) {
            let path = format!("assets/fonts/{key}.ttf");
            let bytes = fs::read(snapshot.path(&path)?)?;
            ensure!(
                builder_render::raster::sha(&bytes) == *key,
                "Font digest mismatch: {path}"
            );
            let raster = Font::from_bytes(bytes.as_slice(), FontSettings::default())
                .map_err(anyhow::Error::msg)?;
            fonts.insert(key.clone(), Typeface { bytes, raster });
        }
        if styled {
            let face = entry
                .font_face
                .context("Font declaration is missing its selected face")?;
            ensure!(
                entry.family.as_deref() == Some(face.family())
                    && entry.weight == Some(face.weight())
                    && entry.style.as_deref() == Some(face.style())
                    && fonts[key].bytes == face.bytes(),
                "Font face or style does not match the declared font file"
            );
        }
    }
    for region in &map.regions {
        let recorded = declared
            .get(region.font_sha256.as_str())
            .context("Region uses an undeclared font")?;
        if let Some(face) = region.font_face {
            ensure!(
                *recorded == Some(face)
                    && region.font_family.as_deref() == Some(face.family())
                    && region.font_style.as_deref() == Some(face.style())
                    && region.font_weight == Some(face.weight()),
                "Region {} declares inconsistent font styling",
                region.region_id
            );
        } else if styled {
            ensure!(
                *recorded == Some(FontFace::default_for_kind(&region.kind)),
                "Region {} uses an unexpected default font",
                region.region_id
            );
        }
    }
    Ok(())
}

fn check_font_notices(snapshot: &Snapshot, map: &Map) -> Result<()> {
    let notices: BTreeMap<_, _> = map
        .fonts
        .iter()
        .flat_map(|entry| entry.notices().iter().copied())
        .collect();
    for (name, expected) in notices {
        let actual = fs::read(snapshot.path(&format!("assets/fonts/{name}"))?)?;
        ensure!(
            builder_render::matches_font_notice(name, expected, &actual),
            "Font notice differs from the distributed original: {name}"
        );
    }
    Ok(())
}

fn replay_region(
    r: &MappedRegion,
    font: &Typeface,
    painted: &mut InkCanvas<'_>,
    occlusion: Option<&Raster>,
    renderer: EffectRenderer,
) -> Result<Option<InkBounds>> {
    let bounds = r.bounds_px;
    ensure!(
        r.font_size_px.is_finite() && (6.0..=512.0).contains(&r.font_size_px),
        "Invalid type size"
    );
    let face =
        harfrust::Font::new(font.bytes.clone(), 0).context("Font shaping data is unreadable")?;
    let shaper = harfrust::ShaperFont::new(&face);
    let editable = r.editable();
    match &r.transform {
        model::Transform::Affine(m) => ensure!(
            *m == [1., 0., 0., 1., 0., 0.],
            "Unsupported affine encoding"
        ),
        model::Transform::Effect { local_origin, .. } => ensure!(
            *local_origin == [bounds.x, bounds.y],
            "Inconsistent local effect origin"
        ),
    }
    let mut base = editable
        .effect
        .as_ref()
        .map(|_| vec![0u8; bounds.width as usize * bounds.height as usize]);
    let mut extent: Option<(u32, u32, u32, u32)> = None;
    let words = r.lines.iter().flat_map(|l| l.text.split_whitespace());
    ensure!(
        words.eq(r.text.split_whitespace()),
        "Line text differs from editable text"
    );
    for line in &r.lines {
        if line.text.is_empty() {
            ensure!(
                line.glyphs.is_empty(),
                "Glyph sequence does not match the font and text"
            );
        } else {
            let mut buf = harfrust::Buffer::new();
            buf.push_str(&line.text);
            buf.guess_segment_properties();
            harfrust::shape(&shaper, &mut buf, harfrust::ShapeOptions::default())
                .context("Shape text line")?;
            ensure!(
                buf.glyph_infos()
                    .iter()
                    .map(|x| x.glyph_id)
                    .eq(line.glyphs.iter().map(|g| u32::from(g.id))),
                "Glyph sequence does not match the font and text"
            );
        }
        for g in &line.glyphs {
            ensure!(g.id != 0, "Unresolved font glyph");
            let (metrics, coverage) = font.raster.rasterize_indexed(g.id, r.font_size_px);
            ensure!(
                (g.width, g.height) == (metrics.width, metrics.height),
                "Glyph dimensions disagree with font"
            );
            if metrics.width == 0 || metrics.height == 0 {
                continue;
            }
            let x = u32::try_from(g.x)?;
            let y = u32::try_from(g.y)?;
            let w = u32::try_from(metrics.width)?;
            let h = u32::try_from(metrics.height)?;
            ensure!(
                x >= bounds.x
                    && y >= bounds.y
                    && x.checked_add(w)
                        .is_some_and(|n| n <= bounds.x + bounds.width)
                    && y.checked_add(h)
                        .is_some_and(|n| n <= bounds.y + bounds.height),
                "Glyph outside its region"
            );
            for (offset, &a) in coverage.iter().enumerate().filter(|(_, a)| **a != 0) {
                let gx = x + (offset % metrics.width) as u32;
                let gy = y + (offset / metrics.width) as u32;
                if let Some(raw) = &mut base {
                    let i =
                        (gy - bounds.y) as usize * bounds.width as usize + (gx - bounds.x) as usize;
                    raw[i] = raw[i].max(a);
                    continue;
                }
                painted.paint(gx, gy, r.ink, a);
                extent = Some(match extent {
                    None => (gx, gy, gx + 1, gy + 1),
                    Some((l, t, rr, b)) => (l.min(gx), t.min(gy), rr.max(gx + 1), b.max(gy + 1)),
                });
            }
        }
    }
    if let (Some(raw), Some(effect)) = (base, &editable.effect) {
        extent = builder_render::paint_versioned_text_effect(
            painted, &editable, effect, raw, occlusion, renderer,
        )?
        .map(|[x, y, right, bottom]| (x, y, right, bottom));
    }
    if !painted.records_support() {
        return Ok(None);
    }
    let support = extent.map(|(x, y, r, b)| Bounds {
        x,
        y,
        width: r - x,
        height: b - y,
    });
    ensure!(
        r.text.trim().is_empty() || support.is_some(),
        "Text region {} has no visible glyph ink",
        r.region_id
    );
    ensure!(
        support == r.raster_support_px,
        "Recorded support bounds differ from actual glyphs"
    );
    Ok(extent.map(|(x, y, right, bottom)| [x, y, right, bottom]))
}

fn replay_mapped(
    s: &Snapshot,
    prefix: &str,
    fonts: &Fonts,
    r: &MappedRegion,
    painted: &mut InkCanvas<'_>,
    renderer: EffectRenderer,
) -> Result<Option<InkBounds>> {
    let font = fonts.get(&r.font_sha256).context("Missing region font")?;
    ensure!(
        r.occlusion_asset.is_some() == r.occlusion_sha256.is_some(),
        "Incomplete occlusion asset digest"
    );
    let occlusion = if let (Some(asset), Some(hash)) = (&r.occlusion_asset, &r.occlusion_sha256) {
        ensure!(
            *asset == format!("layers/{}-occlusion.png", r.region_id),
            "Invalid occlusion asset"
        );
        let path = format!("{prefix}/{asset}");
        Some(Raster::load_verified(&s.path(&path)?, hash)?)
    } else {
        None
    };
    replay_region(r, font, painted, occlusion.as_ref(), renderer)
        .with_context(|| format!("Region {}", r.region_id))
}

/// Provide exact native pixels without each editable text layer to a format-specific proof.
pub(crate) fn visit_omitted_text(
    snapshot: &Snapshot,
    page: &ComposedPage,
    map: &Map,
    renderer: EffectRenderer,
    visit: impl FnMut(&str, InkBounds, &Raster, [u32; 2]) -> Result<()>,
) -> Result<()> {
    let clean = Raster::load_verified(&snapshot.path(&page.clean)?, &page.clean_sha256)?;
    let mut fonts = Fonts::new();
    load_fonts(snapshot, map, &mut fonts)?;
    check_font_notices(snapshot, map)?;
    let mut layers = Vec::with_capacity(map.regions.len());
    for r in &map.regions {
        let extent = if let Some(b) = r.raster_support_px {
            ensure!(
                b.fits(page.width, page.height),
                "Text support is outside page {}",
                page.id
            );
            Some([b.x, b.y, b.x + b.width, b.y + b.height])
        } else {
            None
        };
        layers.push((r.region_id.as_str(), extent));
    }
    let prefix = model::revision_dir(page);
    builder_render::visit_omitted_ink(
        &clean,
        &layers,
        |index, target| {
            replay_mapped(
                snapshot,
                &prefix,
                &fonts,
                &map.regions[index],
                target,
                renderer,
            )
            .map(|_| ())
        },
        visit,
    )
}

fn reader_language(map: &Map) -> Result<Value> {
    let mut conflicts = Vec::new();
    let mut missing_evidence = Vec::new();
    for region in &map.regions {
        let expected = ReaderTextEvidence::assess(&region.text);
        if let Some(recorded) = &region.reader_text_evidence {
            ensure!(
                expected.as_ref() == Some(recorded) && region.language == recorded.language(),
                "Reader-text evidence differs from the current text in region {}",
                region.region_id
            );
        } else {
            ensure!(
                matches!(region.language.as_str(), "en" | "und"),
                "Invalid reader language label in region {}",
                region.region_id
            );
            if expected.is_some() {
                missing_evidence.push(&region.region_id);
            }
        }
        if expected.is_some_and(|e| e.has_script_conflict()) {
            conflicts.push(&region.region_id);
        }
    }
    let status = if !conflicts.is_empty() {
        "script_conflict"
    } else if !missing_evidence.is_empty() {
        "needs_review"
    } else {
        "screened"
    };
    Ok(json!({"status":status,"script_conflicts":conflicts,"missing_evidence":missing_evidence}))
}

fn check_editable_page(
    s: &Snapshot,
    input: &Value,
    index: usize,
    p: &ComposedPage,
    map: &Map,
) -> Result<()> {
    let pages = input["pages"]
        .as_array()
        .context("Missing editable pages")?;
    ensure!(
        input["title"] == s.book.title
            && input["reading_direction"] == s.book.reading_direction
            && input["dpi"].as_f64() == Some(s.book.dpi)
            && input["publication_mode"] == serde_json::to_value(s.book.publication_mode)?
            && pages.len() == s.book.pages.len(),
        "Editable book metadata differs from the publication"
    );
    let raw = &pages[index];
    let page: builder_render::PageInput = serde_json::from_value(raw.clone())?;
    let expected = map.editable_page(p);
    let actual = serde_json::to_value(&page)?;
    for key in ["id", "title", "art", "source_pages"] {
        ensure!(
            actual[key] == expected[key],
            "Editable {key} differs for page {}",
            p.id
        );
    }
    for key in ["source_span_ids", "beat_ids"] {
        ensure!(
            raw.get(key).cloned().unwrap_or_else(|| json!([])) == expected[key],
            "Editable {key} differs for page {}",
            p.id
        );
    }
    ensure!(
        page.safe_cuts_y == map.safe_cuts_y,
        "Reviewed cuts differ from the page map"
    );
    ensure!(
        page.regions.len() == map.regions.len(),
        "Editable region count differs for page {}",
        p.id
    );
    for (i, (region, mapped)) in page.regions.iter().zip(&map.regions).enumerate() {
        let entry = &actual["regions"][i];
        let target = &expected["regions"][i];
        for key in [
            "id",
            "kind",
            "text",
            "speaker",
            "x",
            "y",
            "w",
            "h",
            "panel_id",
            "tail_x",
            "tail_y",
            "balloon_shape",
            "effect",
            "source_pages",
            "source_span_ids",
            "beat_ids",
        ] {
            ensure!(
                entry[key] == target[key],
                "Editable {key} differs in page {} region {}",
                p.id,
                region.id
            );
        }
        ensure!(
            region
                .font_face
                .is_none_or(|face| mapped.font_face == Some(face))
                && region.align.as_deref().unwrap_or("center") == mapped.alignment
                && region.ink.unwrap_or(19) == mapped.ink,
            "Editable lettering style differs in page {} region {}",
            p.id,
            region.id
        );
        let starting = region
            .font_size
            .unwrap_or_else(|| (p.width as f32 * 0.027).clamp(16.0, 70.0));
        let minimum = region
            .min_font_size
            .unwrap_or_else(|| (p.width as f32 * 0.016).clamp(11.0, 35.0));
        // Fitted sizes can be smaller than requested. Historical composers clamped
        // even explicitly contradictory floors to their chosen starting size.
        ensure!(
            starting.is_finite()
                && minimum.is_finite()
                && mapped.font_size_px <= starting + 0.001
                && mapped.font_size_px + 0.001 >= minimum.min(starting),
            "Editable font bounds differ in page {} region {}",
            p.id,
            region.id
        );
    }
    Ok(())
}

fn check_page(
    s: &Snapshot,
    index: usize,
    p: &ComposedPage,
    fonts: &mut Fonts,
    comparator: &mut PageComparator,
) -> Result<(Value, EffectRenderer)> {
    let map = s.map(p)?;
    map.validate_cuts()?;
    let has_effects = map
        .regions
        .iter()
        .any(|r| matches!(r.transform, model::Transform::Effect { .. }));
    let declared = if has_effects {
        map.effect_renderer
    } else {
        Some(EffectRenderer::Normalized)
    };
    let verified = EffectRenderer::verify_recorded(declared, |renderer| {
        check_page_with(s, p, &map, fonts, renderer, comparator)
    })?;
    // Preserve the independent replay's diagnostic even when supplemental
    // notices or an embedded editing recipe are also incomplete or inconsistent.
    check_font_notices(s, &map)?;
    if let Some(input) = &s.book.composition {
        check_editable_page(s, input, index, p, &map)?;
    }
    Ok(verified)
}

fn check_page_with(
    s: &Snapshot,
    p: &ComposedPage,
    map: &Map,
    fonts: &mut Fonts,
    renderer: EffectRenderer,
    comparator: &mut PageComparator,
) -> Result<Value> {
    let prefix = model::revision_dir(p);
    ensure!(
        map.schema_version == 1
            && map.page_id == p.id
            && map.revision == p.revision
            && map.source_pages == p.source_pages
            && (map.width, map.height) == (p.width, p.height),
        "Map does not match published page"
    );
    ensure!(
        map.origin == "top-left"
            && map.bounds == "half-open"
            && map.text_support == "layers/text-mask.png",
        "Unsupported coordinates or mask path"
    );
    let manifest: Value = model::read_json(&s.path(&format!("{prefix}/manifest.json"))?)?;
    let index: Value = model::read_json(&s.path(&format!("{prefix}/index-entry.json"))?)?;
    ensure!(
        index == serde_json::to_value(p)?,
        "Revision entry differs from published book"
    );
    ensure!(
        manifest["page_id"] == p.id
            && manifest["revision"] == p.revision
            && manifest["width"] == p.width
            && manifest["height"] == p.height
            && manifest["source_pages"] == serde_json::to_value(&p.source_pages)?,
        "Manifest belongs to a different revision or canvas"
    );
    let mask_path = format!("{prefix}/{}", map.text_support);
    for (key, expected) in [
        ("clean_sha256", &p.clean_sha256),
        ("lettered_sha256", &p.lettered_sha256),
    ] {
        ensure!(
            model::field(&manifest, key)? == expected,
            "Manifest has a stale {key}"
        );
    }
    ensure!(
        map.clean_sha256 == p.clean_sha256
            && map.lettered_sha256 == p.lettered_sha256
            && map.art_sha256 == model::field(&manifest, "art_sha256")?,
        "Text map has stale asset digests"
    );
    let art_path = format!("{prefix}/art.png");
    for (suffix, digest_key) in [
        ("text-map.json", "text_map_sha256"),
        ("text-map.md", "text_map_md_sha256"),
        ("text-map.csv", "text_map_csv_sha256"),
    ] {
        let name = format!("{prefix}/{suffix}");
        s.path(&name)?;
        if manifest.get(digest_key).is_some() {
            model::match_hash(s, &name, model::field(&manifest, digest_key)?)?;
        }
    }
    load_fonts(s, map, fonts)?;
    let mut canvas = Raster::load_verified(&s.path(&art_path)?, &map.art_sha256)?;
    ensure!(
        (canvas.info.width, canvas.info.height) == (p.width, p.height),
        "Original artwork dimensions differ"
    );
    let mut ids = HashSet::new();
    let mut ink_at_canvas_edge = Vec::new();
    let language = reader_language(map)?;
    for (i, r) in map.regions.iter().enumerate() {
        ensure!(
            model::valid_id(&r.region_id) && ids.insert(&r.region_id),
            "Invalid or duplicate region ID"
        );
        ensure!(
            r.reading_order == i + 1 && r.bounds_px.fits(p.width, p.height),
            "Invalid region order or geometry"
        );
        ensure!(
            r.tail.is_none_or(|[x, y]| x < p.width && y < p.height),
            "Balloon tail outside canvas"
        );
        paint_shell(&mut canvas, &r.editable());
    }
    let clean = Raster::load_verified(&s.path(&p.clean)?, &p.clean_sha256)?;
    ensure!(
        canvas.pixel_sha_for(map.pixel_hash_version)? == map.clean_pixel_sha256
            && clean.pixel_sha_for(map.pixel_hash_version)? == map.clean_pixel_sha256,
        "Disabling text does not reproduce the accepted clean page"
    );
    let mask = Raster::load_verified(
        &s.path(&mask_path)?,
        model::field(&manifest, "mask_sha256")?,
    )?;
    ensure!(
        (mask.info.width, mask.info.height) == (p.width, p.height)
            && mask.info.color_type == png::ColorType::Grayscale
            && mask.info.bit_depth == png::BitDepth::Eight,
        "Text mask must be an 8-bit coverage plane at native size"
    );
    let mut support = vec![0; mask.pixels.len()];
    let replay = |r: &MappedRegion, painted: &mut InkCanvas<'_>| {
        replay_mapped(s, &prefix, fonts, r, painted, renderer)
    };
    let mut ink_layers = Vec::with_capacity(map.regions.len());
    let mut painted = InkCanvas::full(&mut canvas, &mut support);
    for r in &map.regions {
        let bounds = replay(r, &mut painted)?;
        ink_layers.push((r.region_id.as_str(), bounds));
        if r.raster_support_px.is_some_and(|b| {
            b.x == 0 || b.y == 0 || b.x + b.width == p.width || b.y + b.height == p.height
        }) {
            ink_at_canvas_edge.push(&r.region_id);
        }
    }
    ensure!(
        support == mask.pixels,
        "Stored mask differs from the union of rendered glyph coverage"
    );
    require_visible_ink(&p.id, &clean, &canvas, &ink_layers, |i, painted| {
        replay(&map.regions[i], painted).map(|_| ())
    })?;
    let stride = canvas.channels() * canvas.bytes_per_sample();
    let changed = comparator.changed(&clean.pixels, &canvas.pixels, &support, stride)?;
    drop(clean);
    let lettered = Raster::load_verified(&s.path(&p.lettered)?, &p.lettered_sha256)?;
    ensure!(
        canvas.pixel_sha_for(map.pixel_hash_version)? == map.lettered_pixel_sha256
            && lettered.pixel_sha_for(map.pixel_hash_version)? == map.lettered_pixel_sha256,
        "Applying recorded text does not reproduce the accepted lettered page"
    );
    ensure!(
        manifest["bits_per_component"] == canvas.info.bit_depth as u8
            && manifest["color_type"] == format!("{:?}", canvas.info.color_type)
            && manifest["changed_pixels"] == changed
            && manifest["unmasked_changed_pixels"] == 0,
        "Manifest verification totals or sample model disagree"
    );
    let current_path = s.root.join("pages").join(&p.id).join("current.json");
    let pointer_state = if !current_path.exists() {
        "absent"
    } else {
        let pointer: Value = model::read_json(&s.path(&format!("pages/{}/current.json", p.id))?)?;
        if pointer["revision"] == p.revision {
            "current"
        } else {
            "differs_from_published_book"
        }
    };
    Ok(
        json!({"page_id":p.id,"revision":p.revision,"changed_pixels":changed,"unmasked_changed_pixels":0,
            "regions":map.regions.len(),"page_pointer":pointer_state,"reader_language":language,"ink_at_canvas_edge":ink_at_canvas_edge}),
    )
}

pub(crate) fn verify_snapshot(s: &Snapshot) -> Result<Value> {
    Ok(verify_with_renderers(s)?.0)
}

pub(crate) fn verify_with_renderers(s: &Snapshot) -> Result<(Value, Vec<EffectRenderer>)> {
    verify_on(s, &mut PageComparator::default())
}

fn verify_on(
    s: &Snapshot,
    comparator: &mut PageComparator,
) -> Result<(Value, Vec<EffectRenderer>)> {
    let mut fonts = Fonts::new();
    let (pages, renderers): (Vec<_>, Vec<_>) = s
        .book
        .pages
        .iter()
        .enumerate()
        .map(|(index, p)| {
            model::validated(
                check_page(s, index, p, &mut fonts, comparator)
                    .with_context(|| format!("Verify page {}", p.id)),
            )
        })
        .collect::<Result<Vec<_>>>()?
        .into_iter()
        .unzip();
    model::validated(s.finish())?;
    let language = if pages
        .iter()
        .any(|page| page["reader_language"]["status"] == "script_conflict")
    {
        "script_conflict"
    } else if pages
        .iter()
        .any(|page| page["reader_language"]["status"] == "needs_review")
    {
        "needs_review"
    } else {
        "screened"
    };
    Ok((
        json!({"schema_version":1,"status":"verified","book_sha256":builder_render::raster::sha(&s.book_bytes),
        "page_count":pages.len(),"pages":pages,
        "reader_language":{"status":language,"target_language":ReaderTextEvidence::TARGET_LANGUAGE}}),
        renderers,
    ))
}
pub fn verify_with_device(book_dir: &Path, comparator: &mut PageComparator) -> Result<Value> {
    Ok(verify_on(&Snapshot::open(book_dir)?, comparator)?.0)
}

pub fn verify(book_dir: &Path) -> Result<Value> {
    verify_snapshot(&Snapshot::open(book_dir)?)
}
