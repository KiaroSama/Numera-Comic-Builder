//! Source evidence and editorial coverage contracts, independent of rendering and transport.
mod storyboard;
pub use storyboard::storyboard;

use anyhow::{Context, Result, ensure};
use serde::{Deserialize, Serialize};
use serde_json::{Value, json};
use std::{
    collections::{BTreeMap, BTreeSet, HashSet},
    fs,
    path::Path,
};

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
    pub review_regions: Vec<ReviewRegion>,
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
            review_regions: vec![],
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

/// A page link is weaker evidence than an explicit mapping to an individual span.
pub fn audit(index: &SourceIndex, plan: &Path) -> Result<Value> {
    let plan: Value = serde_json::from_slice(&fs::read(plan)?)?;
    let pages = plan
        .get("pages")
        .and_then(Value::as_array)
        .context("Plan requires an ordered pages array")?;
    ensure!(!pages.is_empty(), "Plan contains no pages");
    let valid_pages: BTreeSet<_> = index.pages.iter().map(|p| p.number).collect();
    let valid_spans: BTreeSet<_> = index
        .pages
        .iter()
        .flat_map(|p| p.spans.iter().map(|s| s.id.as_str()))
        .collect();
    let span_pages: BTreeMap<_, _> = index
        .pages
        .iter()
        .flat_map(|p| p.spans.iter().map(move |span| (span.id.as_str(), p.number)))
        .collect();
    let mut linked_pages = BTreeSet::new();
    let mut linked_spans = BTreeSet::new();
    let mut ids = HashSet::new();
    for page in pages {
        let id = page
            .get("id")
            .and_then(Value::as_str)
            .context("Missing manga page ID")?;
        ensure!(
            !id.trim().is_empty() && ids.insert(id),
            "Empty or duplicate manga page ID: {id}"
        );
        let nums = page
            .get("source_pages")
            .and_then(Value::as_array)
            .context("Each manga page requires source_pages")?;
        ensure!(!nums.is_empty(), "Manga page {id} has no source pages");
        let mut scope = BTreeSet::new();
        for n in nums {
            let n = n
                .as_u64()
                .and_then(|v| usize::try_from(v).ok())
                .context("Invalid source page number")?;
            ensure!(
                valid_pages.contains(&n),
                "Page {id} references source page {n} outside the selected range"
            );
            linked_pages.insert(n);
            scope.insert(n);
        }
        if let Some(spans) = page.get("source_span_ids") {
            for span in spans
                .as_array()
                .context("source_span_ids must be an array")?
            {
                let span = span.as_str().context("Invalid source span identifier")?;
                ensure!(valid_spans.contains(span), "Unknown source span {span}");
                ensure!(
                    scope.contains(span_pages.get(span).context("Missing span source page")?),
                    "Manga page {id} links span {span} outside its declared source pages"
                );
                linked_spans.insert(span);
            }
        }
    }
    let unresolved: Vec<_> = index
        .pages
        .iter()
        .flat_map(|p| {
            p.review_regions
                .iter()
                .filter(|r| r.resolution.is_none())
                .map(|r| &r.id)
        })
        .collect();
    let missing_pages: Vec<_> = valid_pages.difference(&linked_pages).copied().collect();
    let missing_spans: Vec<_> = valid_spans.difference(&linked_spans).copied().collect();
    Ok(
        json!({"source_digest":index.source_digest,"source_page_count":valid_pages.len(),"mapped_source_pages":linked_pages.len(),"unmapped_pages":missing_pages,"source_span_count":valid_spans.len(),"mapped_source_spans":linked_spans.len(),"unmapped_span_ids":missing_spans,"pending_regions":unresolved,"editorial_status":"needs_independent_review"}),
    )
}
