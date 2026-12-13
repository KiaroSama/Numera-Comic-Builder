use super::{Placement, default_direction, default_dpi};
use serde::Deserialize;
fn white() -> u8 {
    255
}
#[derive(Deserialize)]
pub(super) struct Plan {
    pub(super) title: String,
    #[serde(default = "default_dpi")]
    pub(super) dpi: f64,
    #[serde(default = "default_direction")]
    pub(super) reading_direction: String,
    pub(super) trim: Option<[u32; 2]>,
    #[serde(default)]
    pub(super) margin: u32,
    #[serde(default)]
    pub(super) gutter: u32,
    #[serde(default = "white")]
    pub(super) background: u8,
    pub(super) pages: Vec<Page>,
}
#[derive(Deserialize)]
pub(super) struct Page {
    #[serde(default)]
    pub(super) preserve_color: bool,
    pub(super) id: String,
    #[serde(default)]
    pub(super) title: String,
    #[serde(default)]
    pub(super) source_pages: Vec<u32>,
    #[serde(default)]
    pub(super) safe_cuts_y: Vec<u32>,
    #[serde(default)]
    pub(super) source_span_ids: Vec<String>,
    #[serde(default)]
    pub(super) beat_ids: Vec<String>,
    pub(super) trim: Option<[u32; 2]>,
    #[serde(default)]
    pub(super) header: u32,
    #[serde(default)]
    pub(super) footer: u32,
    pub(super) background: Option<u8>,
    #[serde(default)]
    pub(super) regions: Vec<Placement>,
    pub(super) rows: Vec<Row>,
}
#[derive(Deserialize)]
pub(super) struct Row {
    #[serde(default)]
    pub(super) caption_height: u32,
    #[serde(default)]
    pub(super) panels: Vec<Panel>,
}
#[derive(Deserialize)]
pub(super) struct Panel {
    pub(super) id: String,
    pub(super) art: String,
    pub(super) sha256: String,
    pub(super) crop: Option<[u32; 4]>,
    #[serde(default)]
    pub(super) regions: Vec<Placement>,
}
