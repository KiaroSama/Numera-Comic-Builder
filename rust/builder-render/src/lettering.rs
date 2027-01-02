use crate::{BalloonShape, InkBounds, InkCanvas, Region, raster::Raster};
use anyhow::{Context, Result, bail, ensure};
use fontdue::{Font, FontSettings};
use serde_json::{Value, json};

pub struct Typeface {
    font: Font,
    face: harfrust::Font,
    pub hash: String,
}
impl Typeface {
    pub fn new(bytes: &'static [u8]) -> Result<Self> {
        let font = Font::from_bytes(bytes, FontSettings::default()).map_err(anyhow::Error::msg)?;
        let face = harfrust::Font::new(bytes, 0).context("Bundled typeface is unreadable")?;
        Ok(Self {
            font,
            face,
            hash: crate::raster::sha(bytes),
        })
    }
    fn shape(&self, s: &str, px: f32) -> (f32, Vec<(u16, f32, f32)>) {
        if s.is_empty() {
            return (0.0, Vec::new());
        }
        let shaper = harfrust::ShaperFont::new(&self.face);
        let mut buf = harfrust::Buffer::new();
        buf.push_str(s);
        buf.guess_segment_properties();
        if harfrust::shape(&shaper, &mut buf, harfrust::ShapeOptions::default()).is_err() {
            return (0.0, Vec::new());
        }
        let scale = px / f32::from(self.face.units_per_em());
        let mut cursor = 0.0;
        let mut glyphs = Vec::new();
        for (g, pos) in buf.glyph_infos().iter().zip(buf.glyph_positions()) {
            glyphs.push((
                g.glyph_id as u16,
                cursor + pos.x_offset as f32 * scale,
                pos.y_offset as f32 * scale,
            ));
            cursor += pos.x_advance as f32 * scale;
        }
        (cursor, glyphs)
    }
    fn wrap(&self, text: &str, size: f32, limit: f32) -> Option<Vec<String>> {
        let mut lines = Vec::new();
        for paragraph in text.split('\n') {
            let mut line = String::new();
            for word in paragraph.split_whitespace() {
                if self.shape(word, size).0 > limit {
                    return None;
                }
                let next = if line.is_empty() {
                    word.to_owned()
                } else {
                    format!("{line} {word}")
                };
                if self.shape(&next, size).0 <= limit {
                    line = next;
                } else {
                    lines.push(std::mem::take(&mut line));
                    line = word.to_owned();
                }
            }
            lines.push(line);
        }
        Some(lines)
    }
}

fn naked(kind: &str) -> bool {
    matches!(
        kind,
        "sfx"
            | "sign"
            | "label"
            | "on_art_text"
            | "on-art"
            | "title"
            | "heading"
            | "page_number"
            | "embedded"
            | "baked"
    )
}
fn caption(kind: &str) -> bool {
    matches!(
        kind,
        "narration" | "caption" | "narrator" | "electronic" | "radio"
    )
}
fn radius(r: &Region) -> f32 {
    if caption(&r.kind) {
        (r.h as f32 * 0.045).clamp(1.0, 9.0)
    } else {
        (r.h.min(r.w) as f32 * 0.34).max(2.0)
    }
}
fn shell_distance(r: &Region, x: f32, y: f32) -> f32 {
    let rad = radius(r);
    let halfx = r.w as f32 * 0.5;
    let halfy = r.h as f32 * 0.5;
    if r.balloon_shape == Some(BalloonShape::Oval) {
        let dx = (x - r.x as f32 - halfx) / halfx;
        let dy = (y - r.y as f32 - halfy) / halfy;
        // Divide the ellipse equation by the gradient to measure its edge in pixels.
        let gradient = (dx / halfx).hypot(dy / halfy).max(f32::EPSILON);
        return (dx * dx + dy * dy - 1.0) / (2.0 * gradient);
    }
    if matches!(r.kind.as_str(), "thought" | "shout") {
        let dx = (x - r.x as f32 - halfx) / halfx;
        let dy = (y - r.y as f32 - halfy) / halfy;
        let angle = dy.atan2(dx);
        let perimeter = if r.kind == "shout" {
            0.88 + 0.12 * (angle * 9.).cos().abs()
        } else {
            0.965 + 0.035 * (angle * 12.).cos()
        };
        return (dx.hypot(dy) - perimeter) * halfx.min(halfy);
    }
    let dx = (x - r.x as f32 - halfx).abs() - halfx + rad;
    let dy = (y - r.y as f32 - halfy).abs() - halfy + rad;
    dx.max(0.0).hypot(dy.max(0.0)) + dx.max(dy).min(0.0) - rad
}
fn shell_name(r: &Region) -> &'static str {
    if naked(&r.kind) {
        "none"
    } else if r.balloon_shape == Some(BalloonShape::Oval) {
        "ellipse"
    } else {
        match r.kind.as_str() {
            "thought" => "scalloped-ellipse",
            "shout" => "burst-ellipse",
            _ => "rounded-rectangle",
        }
    }
}
fn opacity(distance: f32) -> u8 {
    ((0.5 - distance).clamp(0.0, 1.0) * 255.0).round() as u8
}

pub fn paint_shell(page: &mut Raster, r: &Region) {
    if naked(&r.kind) {
        return;
    }
    let stroke = (page.info.width as f32 / 600.0).clamp(1.0, 5.0);
    let tail = r.tail_x.zip(r.tail_y);
    let mut x0 = r.x;
    let mut y0 = r.y;
    let mut x1 = r.x + r.w;
    let mut y1 = r.y + r.h;
    if let Some((x, y)) = tail {
        x0 = x0.min(x);
        y0 = y0.min(y);
        x1 = x1.max(x.saturating_add(1)).min(page.info.width);
        y1 = y1.max(y.saturating_add(1)).min(page.info.height);
    }
    let cx = r.x as f32 + r.w as f32 / 2.0;
    let cy = r.y as f32 + r.h as f32 / 2.0;
    for y in y0..y1 {
        for x in x0..x1 {
            let px = x as f32 + 0.5;
            let py = y as f32 + 0.5;
            let mut d = shell_distance(r, px, py);
            if let Some((tx, ty)) = tail {
                let vx = tx as f32 - cx;
                let vy = ty as f32 - cy;
                let len = vx.hypot(vy);
                if len > 0.1 {
                    let t = ((px - cx) * vx + (py - cy) * vy) / (len * len);
                    if (0.0..=1.0).contains(&t) {
                        let side = ((px - cx) * vy - (py - cy) * vx).abs() / len;
                        let half = (r.w.min(r.h) as f32 * 0.23).clamp(5.0, 42.0) * (1.0 - t);
                        d = d.min(side - half);
                    }
                }
            }
            let outer = opacity(d);
            if outer != 0 {
                let dash =
                    ((py - cy).atan2(px - cx) * r.w.min(r.h) as f32 * 0.55).rem_euclid(stroke * 7.);
                let ink = if r.kind == "whisper" && dash > stroke * 4.5 {
                    255
                } else {
                    22
                };
                page.paint(x, y, ink, outer);
            }
            let inner = opacity(d + stroke);
            if inner != 0 {
                page.paint(x, y, 255, inner);
                if matches!(r.kind.as_str(), "radio" | "electronic") {
                    let ring = opacity((d + stroke * 3.2).abs() - stroke * 0.4);
                    page.paint(x, y, 40, ring);
                }
            }
        }
    }
}

struct Placed {
    id: u16,
    x: i32,
    y: i32,
    width: usize,
    height: usize,
    bitmap: Vec<u8>,
}
struct Layout {
    size: f32,
    leading: f32,
    lines: Vec<Value>,
    glyphs: Vec<Placed>,
}

fn try_layout(
    face: &Typeface,
    r: &Region,
    size: f32,
    legacy_layout: bool,
) -> Result<Option<Layout>> {
    let widths: &[f32] = if naked(&r.kind) || caption(&r.kind) {
        &[1.0]
    } else {
        &[1.0, 0.93, 0.86, 0.79, 0.72, 0.65]
    };
    for &fraction in widths {
        if let Some(layout) = layout_at_width(face, r, size, fraction, legacy_layout)? {
            return Ok(Some(layout));
        }
    }
    Ok(None)
}

fn layout_at_width(
    face: &Typeface,
    r: &Region,
    size: f32,
    fraction: f32,
    legacy_layout: bool,
) -> Result<Option<Layout>> {
    let framed = !naked(&r.kind);
    let pady = if framed {
        (r.h as f32 * 0.075).clamp(4.0, 15.0)
    } else {
        2.0
    };
    let padx = if framed {
        (r.w as f32 * 0.055).clamp(6.0, 24.0)
    } else {
        2.0
    };
    let Some(lines) = face.wrap(&r.text, size, (r.w as f32 - 2.0 * padx) * fraction) else {
        return Ok(None);
    };
    let metrics = face
        .font
        .horizontal_line_metrics(size)
        .context("Font has no horizontal metrics")?;
    let leading = size * 1.13;
    let asc = metrics.ascent;
    let desc = metrics.descent;
    let total = asc - desc + (lines.len().saturating_sub(1) as f32) * leading;
    if total > r.h as f32 - 2.0 * pady {
        return Ok(None);
    }
    let mut baseline = r.y as f32 + (r.h as f32 - total) * 0.5 + asc;
    let mut placed = Vec::new();
    let mut line_info = Vec::new();
    for line in lines {
        let (w, glyphs) = face.shape(&line, size);
        let left = match r.align.as_deref() {
            Some("left") => r.x as f32 + padx,
            Some("right") if !legacy_layout => r.x as f32 + r.w as f32 - padx - w,
            _ => r.x as f32 + (r.w as f32 - w) * 0.5,
        };
        let mut glyph_info = Vec::new();
        for (id, dx, dy) in glyphs {
            ensure!(id != 0, "Font has no glyph for text in region {}", r.id);
            let (m, bitmap) = face.font.rasterize_indexed(id, size);
            let x = (left + dx).round() as i32 + m.xmin;
            let y = (baseline - dy).round() as i32 - m.ymin - m.height as i32;
            if m.width != 0 && m.height != 0 {
                let right = x + m.width as i32 - 1;
                let bottom = y + m.height as i32 - 1;
                if x < r.x as i32
                    || y < r.y as i32
                    || right >= (r.x + r.w) as i32
                    || bottom >= (r.y + r.h) as i32
                {
                    return Ok(None);
                }
                if framed
                    && [(x, y), (right, y), (x, bottom), (right, bottom)]
                        .iter()
                        .any(|&(gx, gy)| shell_distance(r, gx as f32 + 0.5, gy as f32 + 0.5) > -2.0)
                {
                    return Ok(None);
                }
            }
            glyph_info.push(json!({"id":id,"x":x,"y":y,"width":m.width,"height":m.height}));
            placed.push(Placed {
                id,
                x,
                y,
                width: m.width,
                height: m.height,
                bitmap,
            });
        }
        line_info
            .push(json!({"text":line,"baseline_px":{"x":left,"y":baseline},"glyphs":glyph_info}));
        baseline += leading;
    }
    Ok(Some(Layout {
        size,
        leading,
        lines: line_info,
        glyphs: placed,
    }))
}

pub fn letter(
    page: &mut InkCanvas<'_>,
    r: &Region,
    font: &Typeface,
    order: usize,
    occlusion: Option<&Raster>,
    renderer: crate::EffectRenderer,
    legacy_layout: bool,
) -> Result<(Value, Option<InkBounds>)> {
    ensure!(
        r.balloon_shape.is_none() || !naked(&r.kind),
        "Balloon shape requires a framed text region: {}",
        r.id
    );
    let [canvas, _] = page.dimensions();
    let mut size = r
        .font_size
        .unwrap_or_else(|| (canvas as f32 * 0.027).clamp(16.0, 70.0));
    ensure!(
        legacy_layout
            || r.min_font_size
                .is_none_or(|min| min.is_finite() && min <= size),
        "Region {} minimum font size {:?} exceeds or conflicts with starting size {size}",
        r.id,
        r.min_font_size
    );
    ensure!(
        legacy_layout || matches!(r.align.as_deref(), None | Some("left" | "center" | "right")),
        "Unknown text alignment in region {}",
        r.id
    );
    let min = r
        .min_font_size
        .unwrap_or_else(|| (canvas as f32 * 0.016).clamp(11.0, 35.0))
        .min(size);
    ensure!(
        size.is_finite() && min.is_finite() && min >= 6.0 && size <= 512.0,
        "Invalid font size in region {}",
        r.id
    );
    let layout = loop {
        if let Some(layout) = try_layout(font, r, size, legacy_layout)? {
            break layout;
        }
        if size <= min {
            bail!(
                "Text does not fit region {} at minimum {} px; expand the region or edit the wording",
                r.id,
                min
            );
        }
        size = (size - 0.5).max(min);
    };
    let mut base = r
        .effect
        .as_ref()
        .map(|_| vec![0u8; r.w as usize * r.h as usize]);
    let mut bounds = (u32::MAX, u32::MAX, 0u32, 0u32);
    let mut painted = false;
    for g in &layout.glyphs {
        debug_assert_eq!(g.width * g.height, g.bitmap.len());
        debug_assert_ne!(g.id, 0);
        for (offset, &a) in g.bitmap.iter().enumerate() {
            if a == 0 {
                continue;
            }
            let x = (g.x + (offset % g.width) as i32) as u32;
            let y = (g.y + (offset / g.width) as i32) as u32;
            if let Some(base) = &mut base {
                let local = (y - r.y) as usize * r.w as usize + (x - r.x) as usize;
                base[local] = base[local].max(a);
                continue;
            }
            page.paint(x, y, r.ink.unwrap_or(19), a);
            bounds = (
                bounds.0.min(x),
                bounds.1.min(y),
                bounds.2.max(x + 1),
                bounds.3.max(y + 1),
            );
            painted = true;
        }
    }
    if let (Some(effect), Some(raw)) = (&r.effect, base) {
        ensure!(naked(&r.kind), "Warped text requires an on-art text region");
        if let Some(b) = crate::effects::paint_versioned(page, r, effect, raw, occlusion, renderer)?
        {
            bounds = (b[0], b[1], b[2], b[3]);
            painted = true;
        }
    }
    if !page.records_support() {
        return Ok((Value::Null, None));
    }
    ensure!(
        r.text.trim().is_empty() || painted,
        "Text region {} has no visible glyph ink",
        r.id
    );
    let support = painted.then(
        || json!({"x":bounds.0,"y":bounds.1,"width":bounds.2-bounds.0,"height":bounds.3-bounds.1}),
    );
    let evidence = crate::ReaderTextEvidence::assess(&r.text);
    let language = evidence.as_ref().map_or(
        crate::ReaderTextEvidence::TARGET_LANGUAGE,
        crate::ReaderTextEvidence::language,
    );
    let mut record = json!({"region_id":r.id,"panel_id":r.panel_id,"kind":r.kind,"speaker":r.speaker,"text":r.text,"language":language,"reading_order":order+1,
       "bounds_px":{"x":r.x,"y":r.y,"width":r.w,"height":r.h},"raster_support_px":support,"font_sha256":font.hash,"font_size_px":layout.size,
       "line_height_px":layout.leading,"lines":layout.lines,"alignment":r.align.as_deref().unwrap_or("center"),"transform":r.effect.as_ref().map_or_else(||json!([1,0,0,1,0,0]),|e|json!({"homography":e.matrix,"local_origin":[r.x,r.y],"bend_px":e.bend_px,"outline_px":e.outline_px,"outline_ink":e.outline_ink})),"ink":r.ink.unwrap_or(19),
       "tail":r.tail_x.zip(r.tail_y),"shell":shell_name(r),"corner_radius":if r.balloon_shape.is_some(){0.0}else{radius(r)},"z_index":order+1,
       "source_pages":r.source_pages,"source_span_ids":r.source_span_ids,"beat_ids":r.beat_ids});
    if let Some(evidence) = evidence {
        record["reader_text_evidence"] = json!(evidence);
    }
    if let Some(shape) = r.balloon_shape {
        record["balloon_shape"] = json!(shape);
    }
    Ok((
        record,
        painted.then_some([bounds.0, bounds.1, bounds.2, bounds.3]),
    ))
}
