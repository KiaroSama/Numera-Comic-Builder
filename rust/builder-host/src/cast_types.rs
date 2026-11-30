use serde::{Deserialize, Serialize};
use std::collections::BTreeMap;

#[derive(Clone, Debug, Deserialize, Serialize, PartialEq, Eq)]
#[serde(deny_unknown_fields)]
pub struct CastBinding {
    pub cast_id: String,
    pub state_id: String,
    pub revision: u64,
    pub sheet_sha256: String,
}

#[derive(Clone, Copy, Debug, Deserialize, Serialize, PartialEq, Eq)]
#[serde(rename_all = "snake_case")]
pub enum Intent {
    StoryPanel,
    StoryPage,
    Environment,
    CharacterSheet,
}

#[derive(Clone, Copy, Debug, Deserialize, Serialize, PartialEq, Eq, PartialOrd, Ord)]
#[serde(rename_all = "snake_case")]
pub(crate) enum ViewName {
    FaceFront,
    FaceThreeQuarter,
    FaceProfile,
    BodyFront,
    BodySide,
    BodyBack,
}

#[derive(Clone, Debug, Deserialize, Serialize)]
#[serde(deny_unknown_fields)]
pub(crate) struct View {
    pub view: ViewName,
    pub path: String,
    pub sha256: String,
    pub rect: [f64; 4],
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub color: Option<Companion>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub sketch: Option<Companion>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub variants: Option<Variants>,
}

#[derive(Clone, Debug, Deserialize, Serialize)]
#[serde(deny_unknown_fields)]
pub(crate) struct Appearance {
    pub state_id: String,
    pub costume: String,
    pub lighting: String,
    pub continuity: String,
}

#[derive(Clone, Copy, Debug, Deserialize, Serialize)]
#[serde(rename_all = "snake_case")]
pub(crate) enum RightsBasis {
    UserAuthorized,
    OriginalCreation,
    Licensed,
    PublicDomain,
}

#[derive(Clone, Debug, Deserialize, Serialize)]
#[serde(deny_unknown_fields)]
pub(crate) struct Source {
    pub locator: String,
    pub sha256: String,
    pub rights_basis: RightsBasis,
    pub rights: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub path: Option<String>,
}

#[derive(Clone, Debug, Deserialize, Serialize)]
#[serde(deny_unknown_fields)]
pub(crate) struct Sheet {
    pub project_id: String,
    pub cast_id: String,
    pub revision: u64,
    pub artist_id: String,
    pub identity: String,
    pub views: Vec<View>,
    pub states: Vec<Appearance>,
    pub sources: Vec<Source>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub source_selection: Option<Selection>,
}

#[derive(Clone, Copy, Debug, Deserialize, Serialize, PartialEq, Eq)]
#[serde(rename_all = "snake_case")]
pub(crate) enum Decision {
    Accept,
    Reject,
}

#[derive(Clone, Debug, Deserialize, Serialize, PartialEq, Eq)]
#[serde(deny_unknown_fields)]
pub(crate) struct Review {
    pub project_id: String,
    pub cast_id: String,
    pub revision: u64,
    pub sheet_sha256: String,
    pub reviewer_id: String,
    pub decision: Decision,
    pub notes: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub reviewed_renditions: Option<Vec<String>>,
}

#[derive(Clone, Debug, Deserialize, Serialize)]
pub(crate) struct Revision {
    pub sheet: Sheet,
    pub sheet_sha256: String,
    pub registered_unix_s: u64,
    pub reviewed_unix_s: Option<u64>,
    pub review: Option<Review>,
}

pub(crate) type CastLedger = BTreeMap<String, BTreeMap<String, Vec<Revision>>>;

#[derive(Clone, Copy, Debug, PartialEq, Eq, Deserialize, Serialize)]
#[serde(rename_all = "snake_case")]
pub(crate) enum Authority {
    Color,
    Monochrome,
}
#[derive(Clone, Debug, Deserialize, Serialize)]
#[serde(deny_unknown_fields)]
pub(crate) struct Selection {
    pub authority: Authority,
    pub era: String,
    pub evidence: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub achromatic_reason: Option<String>,
}
#[derive(Clone, Copy, Debug, PartialEq, Eq, Deserialize, Serialize)]
#[serde(rename_all = "snake_case")]
pub(crate) enum Origin {
    AuthoritativeInput,
    NativeBt601,
    HostColorized,
    HostSketch,
    SuppliedSketch,
}
#[derive(Clone, Debug, Deserialize, Serialize)]
#[serde(deny_unknown_fields)]
pub(crate) struct Companion {
    pub path: String,
    pub sha256: String,
    pub origin: Origin,
    pub source_sha256: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub job_id: Option<String>,
}
#[derive(Clone, Debug, Deserialize, Serialize)]
#[serde(deny_unknown_fields)]
pub(crate) struct Rendition {
    pub path: String,
    pub sha256: String,
    pub origin: Origin,
    pub source_sha256: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub job_id: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub job_request_sha256: Option<String>,
}
#[derive(Clone, Debug, Deserialize, Serialize)]
#[serde(deny_unknown_fields)]
pub(crate) struct Variants {
    pub color: Rendition,
    pub monochrome: Rendition,
    pub sketch: Rendition,
    pub width: u32,
    pub height: u32,
}
