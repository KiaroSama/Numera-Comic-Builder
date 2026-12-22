//! Page evidence shared by composition, archive restoration and delivery.
use crate::{BalloonShape, ComposedPage, Region};
use anyhow::{Context, Result, ensure};
use serde::{Deserialize, Serialize};
use serde_json::{Value, json};

#[derive(Clone, Copy, Deserialize, Serialize, Debug, PartialEq, Eq)]
pub struct Bounds {
    pub x: u32,
    pub y: u32,
    pub width: u32,
    pub height: u32,
}
impl Bounds {
    pub fn fits(self, w: u32, h: u32) -> bool {
        self.width > 0
            && self.height > 0
            && self.x.checked_add(self.width).is_some_and(|v| v <= w)
            && self.y.checked_add(self.height).is_some_and(|v| v <= h)
    }
}
#[derive(Deserialize)]
pub struct Map {
    #[serde(default)]
    pub pixel_hash_version: crate::raster::PixelHashVersion,
    pub effect_renderer: Option<crate::EffectRenderer>,
    pub lettering_version: Option<u32>,
    pub schema_version: u32,
    pub page_id: String,
    pub revision: String,
    pub width: u32,
    pub height: u32,
    pub origin: String,
    pub bounds: String,
    pub source_pages: Vec<u32>,
    #[serde(default)]
    pub source_span_ids: Vec<String>,
    #[serde(default)]
    pub beat_ids: Vec<String>,
    #[serde(default)]
    pub safe_cuts_y: Vec<u32>,
    pub art_sha256: String,
    pub clean_sha256: String,
    pub lettered_sha256: String,
    pub clean_pixel_sha256: String,
    pub lettered_pixel_sha256: String,
    pub text_support: String,
    pub regions: Vec<MappedRegion>,
    pub fonts: Vec<crate::FontDeclaration>,
}
#[derive(Deserialize)]
#[serde(untagged)]
pub enum Transform {
    Affine([f64; 6]),
    Effect {
        homography: [f64; 9],
        local_origin: [u32; 2],
        bend_px: f64,
        outline_px: u8,
        outline_ink: u8,
    },
}
#[derive(Deserialize)]
pub struct MappedRegion {
    pub region_id: String,
    pub kind: String,
    pub speaker: Option<String>,
    pub panel_id: Option<String>,
    pub text: String,
    pub language: String,
    pub reader_text_evidence: Option<crate::ReaderTextEvidence>,
    pub reading_order: usize,
    pub bounds_px: Bounds,
    pub raster_support_px: Option<Bounds>,
    pub font_sha256: String,
    pub font_face: Option<crate::FontFace>,
    pub balloon_shape: Option<BalloonShape>,
    pub font_family: Option<String>,
    pub font_weight: Option<u16>,
    pub font_style: Option<String>,
    pub font_size_px: f32,
    pub lines: Vec<Line>,
    pub alignment: String,
    pub ink: u8,
    pub transform: Transform,
    pub occlusion_asset: Option<String>,
    pub occlusion_sha256: Option<String>,
    pub tail: Option<[u32; 2]>,
    pub source_pages: Vec<u32>,
    pub source_span_ids: Vec<String>,
    pub beat_ids: Vec<String>,
}
impl MappedRegion {
    pub fn editable(&self) -> Region {
        let b = self.bounds_px;
        Region {
            id: self.region_id.clone(),
            kind: self.kind.clone(),
            text: self.text.clone(),
            speaker: self.speaker.clone(),
            x: b.x,
            y: b.y,
            w: b.width,
            h: b.height,
            panel_id: self.panel_id.clone(),
            tail_x: self.tail.map(|xy| xy[0]),
            tail_y: self.tail.map(|xy| xy[1]),
            font_size: Some(self.font_size_px),
            font_face: self.font_face,
            balloon_shape: self.balloon_shape,
            min_font_size: Some(self.font_size_px),
            align: Some(self.alignment.clone()),
            ink: Some(self.ink),
            effect: match &self.transform {
                Transform::Affine(_) => None,
                Transform::Effect {
                    homography,
                    bend_px,
                    outline_px,
                    outline_ink,
                    ..
                } => Some(crate::TextEffect {
                    matrix: *homography,
                    bend_px: *bend_px,
                    outline_px: *outline_px,
                    outline_ink: *outline_ink,
                    occlusion: self.occlusion_asset.clone(),
                }),
            },
            source_pages: self.source_pages.clone(),
            source_span_ids: self.source_span_ids.clone(),
            beat_ids: self.beat_ids.clone(),
        }
    }
}
#[derive(Deserialize)]
pub struct Line {
    pub text: String,
    pub glyphs: Vec<Glyph>,
}
#[derive(Deserialize)]
pub struct Glyph {
    pub id: u16,
    pub x: i32,
    pub y: i32,
    pub width: usize,
    pub height: usize,
}

impl Map {
    pub fn validate_cuts(&self) -> Result<()> {
        if self.safe_cuts_y.is_empty() {
            return Ok(());
        }
        let spans = self
            .regions
            .iter()
            .map(|r| protected_span(r.bounds_px, r.raster_support_px, r.tail))
            .collect::<Result<Vec<_>>>()?;
        validate_cuts(&self.safe_cuts_y, self.height, &spans)
    }

    /// Older books only describe editable inputs in their verified text maps.
    /// Both packaging and per-page comparisons must reconstruct identical values.
    pub fn editable_page(&self, page: &ComposedPage) -> Value {
        let dir = format!("pages/{}/revisions/{}", page.id, page.revision);
        let regions: Vec<_> = self
            .regions
            .iter()
            .map(|r| {
                let mut region = r.editable();
                if let Some(effect) = &mut region.effect
                    && let Some(asset) = &r.occlusion_asset
                {
                    effect.occlusion = Some(format!("{dir}/{asset}"));
                }
                region
            })
            .collect();
        let mut result = json!({"id":page.id,"title":page.title,"art":format!("{dir}/art.png"),
            "source_pages":page.source_pages,"source_span_ids":self.source_span_ids,"beat_ids":self.beat_ids,"regions":regions});
        if !self.safe_cuts_y.is_empty() {
            result["safe_cuts_y"] = json!(self.safe_cuts_y);
        }
        result
    }
}

pub(crate) fn protected_span(
    bounds: Bounds,
    ink: Option<Bounds>,
    tail: Option<[u32; 2]>,
) -> Result<(u32, u32)> {
    let support = ink.unwrap_or(bounds);
    let mut top = bounds.y.min(support.y);
    let mut bottom = bounds
        .y
        .checked_add(bounds.height)
        .context("Invalid text bounds")?
        .max(
            support
                .y
                .checked_add(support.height)
                .context("Invalid ink bounds")?,
        );
    if let Some([_, y]) = tail {
        top = top.min(y);
        bottom = bottom.max(y.checked_add(1).context("Invalid tail")?);
    }
    Ok((top, bottom))
}

pub fn protected_spans(regions: &[Value]) -> Result<Vec<(u32, u32)>> {
    regions
        .iter()
        .map(|r| {
            protected_span(
                Bounds::deserialize(&r["bounds_px"])?,
                Option::<Bounds>::deserialize(&r["raster_support_px"])?,
                Option::<[u32; 2]>::deserialize(&r["tail"])?,
            )
        })
        .collect()
}

/// A boundary lies between two rows. Touching the end of a half-open span is safe.
pub fn validate_cuts(rows: &[u32], height: u32, spans: &[(u32, u32)]) -> Result<()> {
    ensure!(
        rows.iter().all(|&y| y > 0 && y < height),
        "Declared cut outside source page"
    );
    ensure!(
        rows.windows(2).all(|pair| pair[0] < pair[1]),
        "Reviewed cuts must be strictly increasing"
    );
    for &(top, bottom) in spans {
        let next = rows.partition_point(|&row| row <= top);
        ensure!(
            rows.get(next).is_none_or(|&row| row >= bottom),
            "Reviewed cut crosses text, ink or a balloon tail"
        );
    }
    Ok(())
}
