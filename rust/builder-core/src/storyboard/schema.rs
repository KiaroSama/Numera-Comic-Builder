use serde::{Deserialize, Serialize};
use std::collections::BTreeMap;
pub(super) type Map<T> = BTreeMap<String, T>;

#[derive(Deserialize)]
pub(super) struct Board {
    pub schema_version: u32,
    pub source_digest: String,
    #[serde(default = "default_style")]
    pub style: String,
    #[serde(default = "default_tone")]
    pub tone: String,
    pub facts: Map<Fact>,
    pub cast: Map<Cast>,
    pub references: Map<Reference>,
    pub scenes: Map<Scene>,
    pub beats: Map<Beat>,
    pub pages: Vec<Page>,
    #[serde(default)]
    pub approvals: Map<Approval>,
    #[serde(default)]
    pub sequence_approval: Option<Approval>,
}
fn default_style() -> String {
    "Monochrome manga ink and screentone".into()
}
fn default_tone() -> String {
    "Follow the cited source facts".into()
}

#[derive(Deserialize, Serialize)]
pub(super) struct Fact {
    pub text: String,
    pub source_span_ids: Vec<String>,
}
#[derive(Deserialize, Serialize)]
pub(super) struct Cast {
    pub fact_ids: Vec<String>,
    pub reference_id: String,
}
#[derive(Deserialize, Serialize, PartialEq, Eq, Clone, Copy)]
#[serde(rename_all = "snake_case")]
pub(super) enum Role {
    #[serde(alias = "location")]
    Background,
    Identity,
    Prop,
}
#[derive(Deserialize, Serialize)]
pub(super) struct Reference {
    pub role: Role,
    pub path: String,
    pub approved_sha256: String,
    #[serde(default)]
    pub description: String,
}
#[derive(Deserialize, Serialize)]
pub(super) struct Scene {
    pub background_id: String,
    #[serde(default)]
    pub description: String,
    #[serde(default)]
    pub time_weather: String,
}
#[derive(Deserialize, Serialize)]
pub(super) struct Beat {
    pub text: String,
    pub essential: bool,
    pub source_span_ids: Vec<String>,
    #[serde(default)]
    pub fact_ids: Vec<String>,
}
#[derive(Deserialize, Serialize)]
pub(super) struct Page {
    pub id: String,
    pub panels: Vec<Panel>,
}
#[derive(Deserialize, Serialize)]
pub(super) struct Panel {
    pub id: String,
    pub scene_id: String,
    pub beat_ids: Vec<String>,
    pub cast_ids: Vec<String>,
    pub prop_ids: Vec<String>,
    #[serde(default)]
    pub art_path: Option<String>,
    pub flow: Flow,
}
#[derive(Deserialize, Serialize)]
pub(super) struct Flow {
    pub reader_enters_with: String,
    pub story_job: String,
    pub reader_leaves_with: String,
    pub handoff: String,
}
#[derive(Deserialize)]
pub(super) struct Approval {
    pub dependency_sha256: String,
    pub reviewer: String,
}
