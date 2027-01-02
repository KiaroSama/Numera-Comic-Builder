//! Map detachable lettering through a local homography and curved baseline.
//! White occlusion-mask pixels hide lettering. Zero leaves it visible.
use super::{InkBounds, InkCanvas, Region, raster::Raster};
use anyhow::{Context, Result, ensure};
use serde::{Deserialize, Serialize};

/// Projection arithmetic used to produce an immutable text layer.
#[derive(Clone, Copy, Debug, Deserialize, Serialize)]
pub enum EffectRenderer {
    /// Only inferred by replaying the complete evidence of an unmarked revision.
    #[serde(skip)]
    Original,
    #[serde(rename = "normalized-projective-v1")]
    Normalized,
}

impl EffectRenderer {
    /// Old books share one revision identity across two renderers. Only the complete
    /// immutable output of a successful replay can identify their arithmetic.
    pub fn verify_recorded<T>(
        declared: Option<Self>,
        mut verify: impl FnMut(Self) -> Result<T>,
    ) -> Result<(T, Self)> {
        let first = declared.unwrap_or(Self::Normalized);
        match verify(first) {
            Ok(value) => Ok((value, first)),
            Err(error)
                if declared.is_none() && !error.chain().any(|e| e.is::<std::io::Error>()) =>
            {
                match verify(Self::Original) {
                    Ok(value) => Ok((value, Self::Original)),
                    Err(legacy) if legacy.chain().any(|e| e.is::<std::io::Error>()) => Err(legacy),
                    Err(legacy) => Err(error.context(format!(
                        "Original projection replay also failed: {legacy:#}"
                    ))),
                }
            }
            Err(error) => Err(error),
        }
    }

    fn matrix(self, coefficients: [f64; 9]) -> Result<[f64; 9]> {
        match self {
            Self::Original => Ok(coefficients),
            Self::Normalized => {
                // A homography is unchanged by multiplication by any nonzero scalar.
                let scale = coefficients[6..]
                    .iter()
                    .copied()
                    .map(f64::abs)
                    .fold(0.0_f64, f64::max)
                    .copysign(coefficients[8]);
                ensure!(scale != 0.0, "Text homography is singular");
                Ok(coefficients.map(|value| value / scale))
            }
        }
    }
}

fn identity() -> [f64; 9] {
    [1., 0., 0., 0., 1., 0., 0., 0., 1.]
}
fn white() -> u8 {
    255
}
#[derive(Serialize, Deserialize)]
pub struct TextEffect {
    #[serde(default = "identity")]
    pub matrix: [f64; 9],
    #[serde(default)]
    pub bend_px: f64,
    #[serde(default)]
    pub outline_px: u8,
    #[serde(default = "white")]
    pub outline_ink: u8,
    #[serde(default)]
    pub occlusion: Option<String>,
}
fn project(m: &[f64; 9], x: f64, y: f64) -> Option<(f64, f64)> {
    let d = m[6] * x + m[7] * y + m[8];
    if d <= 1e-8 {
        return None;
    }
    Some((
        (m[0] * x + m[1] * y + m[2]) / d,
        (m[3] * x + m[4] * y + m[5]) / d,
    ))
}
fn inverse(m: &[f64; 9], renderer: EffectRenderer) -> Result<[f64; 9]> {
    let [a, b, c, d, e, f, g, h, i] = *m;
    let inv = [
        e * i - f * h,
        c * h - b * i,
        b * f - c * e,
        f * g - d * i,
        a * i - c * g,
        c * d - a * f,
        d * h - e * g,
        b * g - a * h,
        a * e - b * d,
    ];
    let det = a * inv[0] + b * inv[3] + c * inv[6];
    let epsilon = match renderer {
        EffectRenderer::Original => 1e-10,
        EffectRenderer::Normalized => {
            f64::EPSILON * ((a * inv[0]).abs() + (b * inv[3]).abs() + (c * inv[6]).abs())
        }
    };
    ensure!(
        det.is_finite() && det.abs() > epsilon,
        "Text homography is singular"
    );
    Ok(inv.map(|v| v / det))
}
fn sample(mask: &[u8], width: usize, height: usize, x: f64, y: f64) -> u8 {
    let x = x - 0.5;
    let y = y - 0.5;
    // The neighboring pixel can still contribute when the floor is one pixel outside.
    if !(-1.0..width as f64).contains(&x) || !(-1.0..height as f64).contains(&y) {
        return 0;
    }
    let ix = x.floor() as i64;
    let iy = y.floor() as i64;
    let dx = x - ix as f64;
    let dy = y - iy as f64;
    let mut v = 0.;
    for (by, fy) in [(0, 1. - dy), (1, dy)] {
        for (bx, fx) in [(0, 1. - dx), (1, dx)] {
            let u = ix + bx;
            let vpos = iy + by;
            if u >= 0 && vpos >= 0 && (u as usize) < width && (vpos as usize) < height {
                v += f64::from(mask[vpos as usize * width + u as usize]) * fx * fy;
            }
        }
    }
    v.round().clamp(0., 255.) as u8
}
pub fn render(
    page: &mut Raster,
    support: &mut [u8],
    r: &Region,
    effect: &TextEffect,
    base: Vec<u8>,
    occlusion: Option<&Raster>,
) -> Result<Option<InkBounds>> {
    paint_into(
        &mut InkCanvas::full(page, support),
        r,
        effect,
        base,
        occlusion,
    )
}

pub fn paint_into(
    page: &mut InkCanvas<'_>,
    r: &Region,
    effect: &TextEffect,
    base: Vec<u8>,
    occlusion: Option<&Raster>,
) -> Result<Option<InkBounds>> {
    paint_versioned(page, r, effect, base, occlusion, EffectRenderer::Normalized)
}

pub fn paint_versioned(
    page: &mut InkCanvas<'_>,
    r: &Region,
    effect: &TextEffect,
    mut base: Vec<u8>,
    occlusion: Option<&Raster>,
    renderer: EffectRenderer,
) -> Result<Option<InkBounds>> {
    ensure!(
        effect.matrix.iter().all(|x| x.is_finite())
            && effect.bend_px.is_finite()
            && effect.outline_px <= 16,
        "Invalid text effect parameters"
    );
    let [canvas_width, canvas_height] = page.dimensions();
    if let Some(m) = occlusion {
        ensure!(
            m.info.width == canvas_width
                && m.info.height == canvas_height
                && m.info.color_type == png::ColorType::Grayscale
                && m.info.bit_depth == png::BitDepth::Eight,
            "Occlusion requires an 8-bit grayscale mask matching the page"
        );
    }
    let matrix = renderer.matrix(effect.matrix)?;
    let inv = inverse(&matrix, renderer)?;
    let rad = usize::from(effect.outline_px);
    let pad = rad + 1;
    let width = r.w as usize + 2 * pad;
    let height = r.h as usize + 2 * pad;
    let len = width
        .checked_mul(height)
        .context("Effect mask exceeds memory limits")?;
    ensure!(
        len <= super::raster::MAX_PIXELS,
        "Effect mask exceeds the per-page pixel limit"
    );
    let mut padded = vec![0; len];
    for (row, src) in base.chunks_exact(r.w as usize).enumerate() {
        let start = (row + pad) * width + pad;
        padded[start..start + src.len()].copy_from_slice(src);
    }
    base.clear();
    drop(base);
    let outline = if rad > 0 {
        // Precompute circular disk row half-widths once instead of calling sqrt per lit pixel.
        let radii: Vec<usize> = (0..=rad)
            .map(|dy| ((rad * rad - dy * dy) as f64).sqrt().floor() as usize)
            .collect();
        let mut mask = vec![0; len];
        for y in pad..height - pad {
            for x in pad..width - pad {
                let cov = padded[y * width + x];
                if cov == 0 {
                    continue;
                }
                for dy in -(rad as isize)..=rad as isize {
                    let radius = radii[dy.unsigned_abs()];
                    let start = (y.wrapping_add_signed(dy)) * width + x - radius;
                    for dst in &mut mask[start..start + radius * 2 + 1] {
                        *dst = (*dst).max(cov);
                    }
                }
            }
        }
        Some(mask)
    } else {
        None
    };
    let outside = pad as f64;
    let left = -outside;
    let right = f64::from(r.w) + outside;
    let top = -outside + effect.bend_px.min(0.);
    let bottom = f64::from(r.h) + outside + effect.bend_px.max(0.);
    let mut bounds = (
        f64::INFINITY,
        f64::INFINITY,
        f64::NEG_INFINITY,
        f64::NEG_INFINITY,
    );
    for (x, y) in [(left, top), (right, top), (right, bottom), (left, bottom)] {
        let (dx, dy) = project(&matrix, x, y).context("Text warp crosses projection horizon")?;
        let px = dx + f64::from(r.x);
        let py = dy + f64::from(r.y);
        ensure!(
            px.is_finite() && py.is_finite(),
            "Text warp has non-finite bounds"
        );
        bounds = (
            bounds.0.min(px),
            bounds.1.min(py),
            bounds.2.max(px),
            bounds.3.max(py),
        );
    }
    let x0 = bounds.0.floor().max(0.) as u32;
    let y0 = bounds.1.floor().max(0.) as u32;
    let x1 = (bounds.2.ceil() as u32).min(canvas_width);
    let y1 = (bounds.3.ceil() as u32).min(canvas_height);
    ensure!(x1 > x0 && y1 > y0, "Text transform lies outside the canvas");
    let [left, top, right, bottom] = page.bounds();
    let mut coverage = [u32::MAX, u32::MAX, 0, 0];
    let mut any = false;
    let mut has_fill = false;
    for y in y0.max(top)..y1.min(bottom) {
        for x in x0.max(left)..x1.min(right) {
            let Some((sx, mut sy)) = project(
                &inv,
                f64::from(x) + 0.5 - f64::from(r.x),
                f64::from(y) + 0.5 - f64::from(r.y),
            ) else {
                continue;
            };
            let t = (sx / f64::from(r.w)).clamp(0., 1.);
            sy -= 4. * effect.bend_px * t * (1. - t);
            let index = y as usize * canvas_width as usize + x as usize;
            let visible = occlusion.map_or(255, |m| 255 - m.pixels[index]);
            let attenuate = |a: u8| ((u16::from(a) * u16::from(visible) + 127) / 255) as u8;
            let outline_alpha = outline.as_ref().map_or(0, |m| {
                attenuate(sample(m, width, height, sx + outside, sy + outside))
            });
            let fill = attenuate(sample(&padded, width, height, sx + outside, sy + outside));
            has_fill |= fill > 0;
            if fill == 0 && outline_alpha == 0 {
                continue;
            }
            page.paint(x, y, effect.outline_ink, outline_alpha);
            page.paint(x, y, r.ink.unwrap_or(19), fill);
            any = true;
            coverage = [
                coverage[0].min(x),
                coverage[1].min(y),
                coverage[2].max(x + 1),
                coverage[3].max(y + 1),
            ];
        }
    }
    ensure!(
        !page.records_support() || r.text.trim().is_empty() || has_fill,
        "Text region {} has no visible glyph ink",
        r.id
    );
    Ok(any.then_some(coverage))
}

#[cfg(test)]
mod tests {
    use super::sample;

    #[test]
    fn bilinear_sampling_preserves_border_weights_and_ignores_outside_points() {
        let mask = [200; 4];
        for (x, y, expected) in [
            (0.5, 0.5, 200),
            (-0.25, 0.5, 50),
            (2.25, 0.5, 50),
            (0.5, -0.25, 50),
            (0.5, 2.25, 50),
            (0.0, 0.0, 50),
            (2.0, 2.0, 50),
        ] {
            assert_eq!(sample(&mask, 2, 2, x, y), expected, "({x}, {y})");
        }
        for outside in [
            -0.5,
            2.5,
            -f64::MAX,
            f64::MAX,
            f64::NEG_INFINITY,
            f64::INFINITY,
            f64::NAN,
        ] {
            assert_eq!(sample(&mask, 2, 2, outside, 0.5), 0);
            assert_eq!(sample(&mask, 2, 2, 0.5, outside), 0);
        }
    }
}
