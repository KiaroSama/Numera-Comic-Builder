//! All boxes use a top-left origin and half-open bounds.
use crate::Region;
use anyhow::{Context, Result, bail, ensure};
use serde::Deserialize;
use serde_json::{Map, Value, json};

#[derive(Clone, Copy)]
pub(super) struct BoxPx {
    pub x: u32,
    pub y: u32,
    pub w: u32,
    pub h: u32,
}
impl BoxPx {
    pub fn new(x: u32, y: u32, w: u32, h: u32) -> Result<Self> {
        ensure!(
            w > 0 && h > 0 && x.checked_add(w).is_some() && y.checked_add(h).is_some(),
            "Invalid pixel box"
        );
        Ok(Self { x, y, w, h })
    }
    pub fn from_array(a: [u32; 4]) -> Result<Self> {
        Self::new(a[0], a[1], a[2], a[3])
    }
    pub fn array(self) -> [u32; 4] {
        [self.x, self.y, self.w, self.h]
    }
    pub fn within(self, w: u32, h: u32) -> Result<Self> {
        ensure!(
            self.x + self.w <= w && self.y + self.h <= h,
            "Pixel box leaves the canvas"
        );
        Ok(self)
    }
    pub fn overlaps(self, b: Self) -> bool {
        self.x < b.x + b.w && b.x < self.x + self.w && self.y < b.y + b.h && b.y < self.y + self.h
    }
}
#[derive(Deserialize)]
pub(super) struct Placement {
    pub rect: [f64; 4],
    pub space: Option<String>,
    pub tail: Option<[f64; 2]>,
    pub tail_space: Option<String>,
    #[serde(flatten)]
    pub fields: Map<String, Value>,
}
pub(super) struct Spaces<'a> {
    pub page: BoxPx,
    pub header: Option<BoxPx>,
    pub footer: Option<BoxPx>,
    pub art: Option<BoxPx>,
    pub caption: Option<BoxPx>,
    pub panel: Option<&'a str>,
}
impl Spaces<'_> {
    fn get(&self, name: &str) -> Result<BoxPx> {
        match name {
            "page" => Some(self.page),
            "header" => self.header,
            "footer" => self.footer,
            "art" => self.art,
            "caption" => self.caption,
            _ => bail!("Unknown lettering space {name}"),
        }
        .with_context(|| format!("No {name} space reserved for this text"))
    }
    pub fn place(&self, placement: &Placement) -> Result<Region> {
        let name = placement
            .space
            .as_deref()
            .unwrap_or(if self.panel.is_some() { "art" } else { "page" });
        let parent = self.get(name)?;
        let [x, y, w, h] = placement.rect;
        ensure!(
            [x, y, w, h]
                .iter()
                .all(|v| v.is_finite() && (0.0..=1.0).contains(v))
                && w > 0.0
                && h > 0.0
                && x + w <= 1.0 + 1e-12
                && y + h <= 1.0 + 1e-12,
            "Invalid normalized lettering rectangle"
        );
        let dx = |u: f64| (u.min(1.0) * f64::from(parent.w)).round() as u32;
        let dy = |u: f64| (u.min(1.0) * f64::from(parent.h)).round() as u32;
        let (left, top) = (dx(x), dy(y));
        let (width, height) = (dx(x + w) - left, dy(y + h) - top);
        ensure!(
            width > 0 && height > 0,
            "Lettering box collapses after rounding to pixels"
        );
        let mut props = placement.fields.clone();
        ensure!(
            ["x", "y", "w", "h", "tail_x", "tail_y"]
                .iter()
                .all(|k| !props.contains_key(*k)),
            "Normalized lettering must use rect and tail fields"
        );
        props.extend([
            ("x".into(), json!(parent.x + left)),
            ("y".into(), json!(parent.y + top)),
            ("w".into(), json!(width)),
            ("h".into(), json!(height)),
        ]);
        if let Some(id) = self.panel {
            if let Some(declared) = props.get("panel_id") {
                ensure!(
                    declared.as_str() == Some(id),
                    "Lettering panel_id disagrees with its panel"
                );
            }
            props.insert("panel_id".into(), json!(id));
        }
        if let Some([tx, ty]) = placement.tail {
            ensure!(
                [tx, ty]
                    .iter()
                    .all(|v| v.is_finite() && (0.0..=1.0).contains(v)),
                "Invalid normalized balloon tail"
            );
            let space = self.get(placement.tail_space.as_deref().unwrap_or(name))?;
            let at = |v: f64, n: u32| ((v * f64::from(n)).floor() as u32).min(n - 1);
            props.insert("tail_x".into(), json!(space.x + at(tx, space.w)));
            props.insert("tail_y".into(), json!(space.y + at(ty, space.h)));
        } else {
            ensure!(placement.tail_space.is_none(), "tail_space requires a tail")
        }
        Ok(serde_json::from_value(Value::Object(props))?)
    }
}
