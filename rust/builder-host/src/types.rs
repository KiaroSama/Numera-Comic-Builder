pub use crate::cast_types::{CastBinding, Intent};
use serde::{Deserialize, Serialize};
use serde_json::Value;
use std::collections::BTreeMap;

#[derive(Clone, Debug, Deserialize, Serialize)]
#[serde(deny_unknown_fields)]
pub struct Reference {
    pub role: String,
    pub path: String,
    pub sha256: String,
}

#[derive(Clone, Debug, Deserialize, Serialize)]
#[serde(deny_unknown_fields)]
pub struct Canvas {
    pub width: u32,
    pub height: u32,
    #[serde(default)]
    pub accept_native_dimensions: bool,
}

#[derive(Clone, Copy, Debug, Default, Deserialize, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum GenerationQuality {
    Low,
    Medium,
    #[default]
    High,
    Xhigh,
    Max,
    Auto,
}

#[derive(Clone, Debug, Deserialize, Serialize)]
#[serde(deny_unknown_fields)]
pub struct Budget {
    pub book_images: u32,
    pub chapter_images: u32,
    #[serde(default)]
    pub max_cost_usd: Option<f64>,
    #[serde(default)]
    pub max_image_cost_usd: Option<f64>,
    #[serde(default)]
    pub deadline_unix_s: Option<u64>,
    #[serde(default = "one_attempt")]
    pub max_attempts: u32,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub max_parallel_images: Option<u32>,
}

fn one_attempt() -> u32 {
    1
}

#[derive(Clone, Copy, Debug, Default, Deserialize, Serialize, PartialEq, Eq)]
#[serde(rename_all = "snake_case")]
pub enum Support {
    Supported,
    Unsupported,
    #[default]
    Unknown,
}

#[derive(Clone, Debug, Default, Deserialize, Serialize)]
#[serde(default, deny_unknown_fields)]
pub struct Capabilities {
    pub evidence: Option<String>,
    pub observed_unix_s: Option<u64>,
    pub planning: Support,
    pub ocr: Support,
    pub vision: Support,
    pub generation: Support,
    pub editing: Support,
    pub reference_inputs: Support,
    pub max_references: Option<usize>,
    pub original_retrieval: Support,
    pub cancellation: Support,
    pub idempotency: Support,
    pub independent_review: Support,
}

#[derive(Clone, Debug, Deserialize, Serialize)]
#[serde(deny_unknown_fields)]
pub struct RenderJobRequest {
    pub job_id: String,
    pub project_id: String,
    pub chapter: String,
    pub scene: String,
    pub page: String,
    #[serde(default)]
    pub panel: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub geometry: Option<crate::story_geometry::StoryGeometry>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub story_position: Option<u64>,
    pub revision: u64,
    pub source_sha256: String,
    pub bible_sha256: String,
    pub layout_sha256: String,
    pub provider_id: String,
    #[serde(default)]
    pub canonical_model_id: Option<String>,
    pub route_model_id: String,
    pub prompt: String,
    #[serde(default)]
    pub constraints: Vec<String>,
    pub canvas: Canvas,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub generation_quality: Option<GenerationQuality>,
    #[serde(default)]
    pub references: Vec<Reference>,
    pub budget: Budget,
    #[serde(default)]
    pub capabilities: Capabilities,
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub live_smoke: bool,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub intent: Option<Intent>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub cast_ids: Option<Vec<String>>,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub cast_bindings: Vec<CastBinding>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub style_preset: Option<String>,
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub preserve_color: bool,
}

#[derive(Clone, Copy, Debug, Deserialize, Eq, PartialEq, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum State {
    Prepared,
    SubmissionIntent,
    Submitted,
    Running,
    UnknownOutcome,
    CancelRequested,
    Cancelled,
    Failed,
    Succeeded,
    Superseded,
}

#[derive(Clone, Debug, Deserialize, Serialize)]
#[serde(deny_unknown_fields)]
pub struct Observation {
    pub request_sha256: String,
    /// A submission intent names the attempt to reserve. Other states name the current attempt.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub attempt: Option<u32>,
    pub state: State,
    #[serde(default)]
    pub handle: Option<String>,
}

#[derive(Clone, Copy, Debug, Deserialize, Eq, PartialEq, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum Evidence {
    ManualImport,
    HostReported,
    LocalServiceReported,
}

#[derive(Clone, Debug, Deserialize, Serialize)]
#[serde(deny_unknown_fields)]
pub struct ResultReceipt {
    pub request_sha256: String,
    pub attempt: u32,
    pub provider_id: String,
    pub route_model_id: String,
    #[serde(default)]
    pub canonical_model_id: Option<String>,
    pub evidence: Evidence,
    pub original: bool,
    pub file_sha256: String,
    pub width: u32,
    pub height: u32,
    #[serde(default)]
    pub reference_sha256: Vec<String>,
    #[serde(default)]
    pub cost_usd: Option<f64>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub service_response_sha256: Option<String>,
}

#[derive(Clone, Debug, Deserialize, Serialize)]
pub struct Job {
    pub request: RenderJobRequest,
    pub request_sha256: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub(crate) identity_authority: Option<crate::authority::Binding>,
    pub prompt_sha256: String,
    pub state: State,
    pub attempt: u32,
    pub updated_unix_s: u64,
    pub handle: Option<String>,
    pub result: Option<Value>,
    #[serde(default)]
    pub history: Vec<Value>,
}

#[derive(Default, Deserialize, Serialize)]
pub(crate) struct Ledger {
    pub jobs: BTreeMap<String, Job>,
    #[serde(default, skip_serializing_if = "BTreeMap::is_empty")]
    pub art_reviews: BTreeMap<String, crate::art_review::Receipt>,
    #[serde(default, skip_serializing_if = "BTreeMap::is_empty")]
    pub identity_overrides: BTreeMap<String, crate::authority::Override>,
    #[serde(default)]
    pub cast: crate::cast_types::CastLedger,
    #[serde(default)]
    pub page_plans: BTreeMap<String, crate::page_types::Plan>,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub human_cast_decisions: Vec<crate::human_review::Recorded>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub book_budget: Option<crate::quota::BookBudget>,
    #[serde(default, skip_serializing_if = "BTreeMap::is_empty")]
    pub attempt_cost_bounds: BTreeMap<String, Vec<Option<f64>>>,
}
