use crate::{SourceIndex, SourcePage};
use anyhow::{Context, Result, ensure};
use serde::{Deserialize, Serialize};
use serde_json::Value;
use std::{
    collections::{BTreeMap, BTreeSet},
    fs,
    path::Path,
};

#[derive(Debug, Deserialize, PartialEq, Eq)]
pub struct PageLink {
    pub id: String,
    pub source_pages: Vec<usize>,
    #[serde(default)]
    pub source_span_ids: Vec<String>,
    #[serde(default)]
    pub beat_ids: Vec<String>,
}

#[derive(Deserialize)]
struct Plan {
    source_digest: Option<String>,
    selected_range: Option<[usize; 2]>,
    pages: Vec<PageLink>,
}

#[derive(Debug, Deserialize, Serialize, PartialEq, Eq)]
pub struct CoverageReport {
    pub schema_version: u32,
    pub source_digest: String,
    pub extraction_revision: String,
    pub selected_range: [usize; 2],
    pub reading_sha256: String,
    pub plan_sha256: String,
    pub source_page_count: usize,
    pub mapped_source_pages: usize,
    pub unmapped_pages: Vec<usize>,
    pub source_span_count: usize,
    pub mapped_source_spans: usize,
    pub unmapped_span_ids: Vec<String>,
    pub reviewed_excluded_span_ids: Vec<String>,
    /// Historical links are retained as evidence but do not count towards active coverage.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub linked_historical_span_ids: Vec<String>,
    pub pending_regions: Vec<String>,
    pub editorial_status: String,
}

pub fn page_links(value: &Value) -> Result<Vec<PageLink>> {
    Ok(Plan::deserialize(value)?.pages)
}

fn reviewed_replacement(page: &SourcePage, span_id: &str) -> bool {
    page.spans.iter().any(|replacement| {
        replacement.kind == "reviewed_transcription"
            && replacement.locator["replaces"]
                .as_array()
                .is_some_and(|ids| ids.iter().any(|id| id.as_str() == Some(span_id)))
            && page.review_regions.iter().any(|region| {
                replacement.locator["region"] == region.id
                    && region.resolution.as_ref().is_some_and(|resolution| {
                        matches!(
                            resolution["disposition"].as_str(),
                            Some("transcribed" | "reviewed_candidate")
                        ) && resolution["reviewer"]
                            .as_str()
                            .is_some_and(|s| !s.trim().is_empty())
                            && resolution["receipt_digest"].as_str().is_some()
                    })
            })
    })
}

/// A page link is weaker evidence than a mapping to the individual retained spans.
pub fn review_coverage(
    index: &SourceIndex,
    extraction_revision: &str,
    plan_bytes: &[u8],
) -> Result<CoverageReport> {
    let plan: Plan = serde_json::from_slice(plan_bytes).context("Read ordered adaptation plan")?;
    ensure!(
        plan.source_digest
            .as_ref()
            .is_none_or(|digest| *digest == index.source_digest),
        "Adaptation plan belongs to a different source"
    );
    ensure!(
        plan.selected_range
            .is_none_or(|range| range == index.selected_range),
        "Adaptation plan belongs to a different selected range"
    );
    ensure!(!plan.pages.is_empty(), "Plan contains no pages");
    let valid_pages: BTreeSet<_> = index.pages.iter().map(|p| p.number).collect();
    let mut span_pages = BTreeMap::new();
    let mut exclusions = BTreeSet::new();
    let mut readings = Vec::new();
    for page in &index.pages {
        for span in &page.spans {
            ensure!(
                span_pages.insert(span.id.as_str(), page.number).is_none(),
                "Duplicate source span ID {}",
                span.id
            );
            readings.push((
                page.number,
                &span.id,
                &span.digest,
                span.reading_text.as_deref().unwrap_or(&span.transcription),
            ));
            if span.reading_text.as_deref() == Some("") && reviewed_replacement(page, &span.id) {
                exclusions.insert(span.id.as_str());
            }
        }
    }
    let mut linked_pages = BTreeSet::new();
    let mut linked_spans = BTreeSet::new();
    let mut ids = BTreeSet::new();
    for page in &plan.pages {
        ensure!(
            !page.id.trim().is_empty() && ids.insert(&page.id),
            "Empty or duplicate manga page ID: {}",
            page.id
        );
        ensure!(
            !page.source_pages.is_empty(),
            "Manga page {} has no source pages",
            page.id
        );
        for n in &page.source_pages {
            ensure!(
                valid_pages.contains(n),
                "Page {} references source page {n} outside the selected range",
                page.id
            );
            linked_pages.insert(*n);
        }
        for span in &page.source_span_ids {
            let source_page = span_pages
                .get(span.as_str())
                .with_context(|| format!("Unknown source span {span}"))?;
            ensure!(
                page.source_pages.contains(source_page),
                "Manga page {} links span {span} outside its declared source pages",
                page.id
            );
            linked_spans.insert(span.as_str());
        }
    }
    let pending_regions = index
        .pages
        .iter()
        .flat_map(|page| {
            page.review_regions
                .iter()
                .filter(|region| region.resolution.is_none())
                .map(|region| region.id.clone())
        })
        .collect();
    Ok(CoverageReport {
        schema_version: 1,
        source_digest: index.source_digest.clone(),
        extraction_revision: extraction_revision.to_owned(),
        selected_range: index.selected_range,
        reading_sha256: builder_store::digest(&serde_json::to_vec(&readings)?),
        plan_sha256: builder_store::digest(plan_bytes),
        source_page_count: valid_pages.len(),
        mapped_source_pages: linked_pages.len(),
        unmapped_pages: valid_pages.difference(&linked_pages).copied().collect(),
        source_span_count: span_pages.len() - exclusions.len(),
        mapped_source_spans: linked_spans.difference(&exclusions).count(),
        unmapped_span_ids: span_pages
            .keys()
            .filter(|id| !linked_spans.contains(*id) && !exclusions.contains(*id))
            .map(|id| (*id).to_owned())
            .collect(),
        linked_historical_span_ids: linked_spans
            .intersection(&exclusions)
            .map(|id| (*id).to_owned())
            .collect(),
        reviewed_excluded_span_ids: exclusions.into_iter().map(str::to_owned).collect(),
        pending_regions,
        editorial_status: "needs_independent_review".into(),
    })
}

pub fn audit(index: &SourceIndex, plan: &Path) -> Result<Value> {
    let revision = builder_store::digest(&serde_json::to_vec_pretty(index)?);
    Ok(serde_json::to_value(review_coverage(
        index,
        &revision,
        &fs::read(plan)?,
    )?)?)
}

pub fn audit_current(project: &Path, plan: &Path) -> Result<Value> {
    let (revision, index) = builder_store::current(&project.join("sources/extraction"))?;
    Ok(serde_json::to_value(review_coverage(
        &index,
        &revision,
        &fs::read(plan)?,
    )?)?)
}
