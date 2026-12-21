//! Source evidence and editorial coverage contracts, independent of rendering and transport.
mod coverage;
mod storyboard;
pub use coverage::{CoverageReport, PageLink, audit, audit_current, page_links, review_coverage};
pub use storyboard::{scene_report, storyboard};

use serde::{Deserialize, Serialize};
use serde_json::Value;

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct SourceIndex {
    pub schema_version: u32,
    pub source_name: String,
    #[serde(default)]
    pub extraction_status: String,
    pub source_digest: String,
    pub format: String,
    pub original_path: String,
    pub total_pages: usize,
    pub selected_range: [usize; 2],
    pub pages: Vec<SourcePage>,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub reference_inventory: Vec<SourceReference>,
    /// Content-addressed review snapshots for pages outside the active range.
    #[serde(default, skip_serializing_if = "std::collections::BTreeMap::is_empty")]
    pub saved_page_reviews: std::collections::BTreeMap<usize, String>,
}
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct SourcePage {
    pub number: usize,
    #[serde(default)]
    pub extraction_status: String,
    pub locator: String,
    pub geometry: Option<Value>,
    pub spans: Vec<SourceSpan>,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub reading_candidates: Vec<ReadingCandidate>,
    pub illustrations: Vec<Illustration>,
    /// Document images in source order, including adjacent images between the same text spans.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub image_positions: Vec<ImagePosition>,
    pub review_regions: Vec<ReviewRegion>,
    /// A floating Word drawing may need a reading-order decision after its text is known.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub deferred_text_box_order: Option<DeferredReview>,
    pub warnings: Vec<String>,
}
impl SourcePage {
    pub fn new(number: usize, locator: impl Into<String>) -> Self {
        Self {
            number,
            extraction_status: String::new(),
            locator: locator.into(),
            geometry: None,
            spans: vec![],
            reading_candidates: vec![],
            illustrations: vec![],
            image_positions: vec![],
            review_regions: vec![],
            deferred_text_box_order: None,
            warnings: vec![],
        }
    }
}
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct SourceSpan {
    pub id: String,
    pub digest: String,
    pub transcription: String,
    pub reading_text: Option<String>,
    pub script: String,
    pub method: String,
    pub kind: String,
    pub locator: Value,
}
/// Alternate page reading. Its evidence spans keep their original text and coordinates.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct ReadingCandidate {
    pub text: String,
    pub sha256: String,
    pub method: String,
    pub source_span_ids: Vec<String>,
}
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct ImagePosition {
    pub evidence_id: String,
    pub preceding_spans: usize,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct Illustration {
    pub id: String,
    pub asset: String,
    pub media_type: String,
    pub locator: Value,
    pub width: u32,
    pub height: u32,
}
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct SourceReference {
    pub id: String,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub asset: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub media_type: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub width: Option<u32>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub height: Option<u32>,
    pub locators: Vec<Value>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub review_required: Option<String>,
}
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct DeferredReview {
    pub position: usize,
    pub region: ReviewRegion,
}
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct ReviewRegion {
    pub id: String,
    pub reason: String,
    pub locator: Value,
    pub resolution: Option<Value>,
}

impl SourceIndex {
    pub fn refresh_status(&mut self) {
        self.extraction_status = "extracted".into();
        for page in &mut self.pages {
            let unresolved = page.review_regions.iter().any(|r| r.resolution.is_none());
            page.extraction_status = match (unresolved, page.spans.is_empty()) {
                (true, true) => "blocked_capability",
                (true, false) => "needs_review",
                _ => "extracted",
            }
            .into();
            if page.extraction_status == "blocked_capability"
                || self.extraction_status == "extracted" && unresolved
            {
                self.extraction_status = page.extraction_status.clone();
            }
        }
    }
}
