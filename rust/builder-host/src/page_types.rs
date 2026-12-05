use crate::types::{CastBinding, Reference, RenderJobRequest};
use serde::{Deserialize, Serialize};

pub(crate) type Rect = [u32; 4];
#[derive(Clone, Copy, Deserialize, Serialize, PartialEq, Eq, Default)]
#[serde(rename_all = "snake_case")]
pub(crate) enum Fit {
    #[default]
    Exact,
    Contain,
    Cover,
}

#[derive(Clone, Deserialize, Serialize)]
#[serde(deny_unknown_fields)]
pub(crate) struct Panel {
    pub id: String,
    pub rect: Rect,
    pub prompt: String,
    #[serde(default)]
    pub cast_bindings: Vec<CastBinding>,
    #[serde(default)]
    pub references: Vec<Reference>,
    #[serde(default)]
    pub crop: Option<Rect>,
}
#[derive(Deserialize, Serialize)]
#[serde(deny_unknown_fields)]
pub(crate) struct PageSpec {
    pub base: RenderJobRequest,
    pub panels: Vec<Panel>,
    #[serde(default)]
    pub fit: Fit,
    #[serde(default)]
    pub crop: Option<Rect>,
}
#[derive(Clone, Deserialize, Serialize, PartialEq, Eq)]
pub(crate) struct Part {
    pub job_id: String,
    pub request_sha256: String,
    pub rect: Rect,
    pub crop: Option<Rect>,
    pub panel_ids: Vec<String>,
    pub reference_count: usize,
}
#[derive(Clone, Deserialize, Serialize)]
pub(crate) struct Plan {
    pub plan_id: String,
    pub project_id: String,
    pub chapter: String,
    pub scene: String,
    pub page_id: String,
    pub revision: u64,
    pub width: u32,
    pub height: u32,
    pub fit: Fit,
    pub mode: String,
    pub capacity: usize,
    pub parts: Vec<Part>,
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub preserve_color: bool,
}
