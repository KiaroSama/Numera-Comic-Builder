use crate::model::{self, Snapshot};
use anyhow::{Context, Result, ensure};
use builder_core::{CoverageReport, SourceIndex, page_links, review_coverage};
use builder_render::{PublicationMode, safe_asset};
use serde_json::Value;
use std::{fs, path::Path};

/// Check the source mapping and coverage needed before a reviewer can approve a book.
pub fn coverage_readiness(project: &Path, book: &Path) -> Result<()> {
    let snapshot = Snapshot::open(book)?;
    let project = fs::canonicalize(project)?;
    ensure!(
        snapshot.root != project && snapshot.root.starts_with(&project),
        "The book must be inside its publication project"
    );
    require_current(&project, &snapshot)
}

pub(super) fn require_current(project: &Path, snapshot: &Snapshot) -> Result<()> {
    let source_dir = project.join("sources/extraction");
    if !source_dir.join("current.json").try_exists()? {
        let source_free = match snapshot.book.publication_mode {
            Some(PublicationMode::Manual) => true,
            Some(PublicationMode::SourceLinked) => false,
            None => snapshot
                .book
                .pages
                .iter()
                .all(|page| page.source_pages.is_empty()),
        };
        ensure!(
            source_free
                && !project.join("sources").try_exists()?
                && !project.join("planning/source-work.json").try_exists()?
                && !snapshot.root.join("plans/coverage.json").try_exists()?
                && snapshot
                    .book
                    .composition
                    .as_ref()
                    .is_none_or(|composition| {
                        composition["pages"].as_array().is_some_and(|pages| {
                            pages.iter().all(|page| {
                                page.get("source_span_ids")
                                    .is_none_or(|spans| spans.as_array().is_some_and(Vec::is_empty))
                            })
                        })
                    }),
            "Source-linked publication requires a current extraction"
        );
        return Ok(());
    }

    ensure!(
        snapshot.book.publication_mode != Some(PublicationMode::Manual),
        "A book with imported source cannot use manual publication mode"
    );
    let (revision, source) = builder_store::current::<SourceIndex>(&source_dir)?;
    ensure!(
        source.extraction_status == "extracted",
        "Publication source still needs review"
    );
    let plan_bytes = fs::read(
        safe_asset(&snapshot.root, "plans/story.json")
            .context("Final publication requires current plans/story.json")?,
    )
    .context("Final publication requires current plans/story.json")?;
    let plan: Value = serde_json::from_slice(&plan_bytes)?;
    ensure!(
        plan["source_digest"].as_str() == Some(source.source_digest.as_str()),
        "Publication story plan must name the current source digest"
    );
    let report: CoverageReport = model::read_json(
        &safe_asset(&snapshot.root, "plans/coverage.json")
            .context("Final publication requires current plans/coverage.json")?,
    )
    .context("Final publication requires a typed current coverage report (plans/coverage.json)")?;
    let current = review_coverage(&source, &revision, &plan_bytes)?;
    ensure!(
        report == current,
        "Publication coverage is stale or differs from the current plan"
    );
    ensure!(
        current.pending_regions.is_empty(),
        "Publication coverage still has pending regions"
    );
    ensure!(
        current.unmapped_pages.is_empty(),
        "Publication coverage still has unmapped pages"
    );
    ensure!(
        current.unmapped_span_ids.is_empty(),
        "Publication coverage still has unmapped source text"
    );

    let composition = snapshot
        .book
        .composition
        .as_ref()
        .context("Source-linked publication requires an ordered composition")?;
    let composed_links = page_links(composition)?;
    let planned_links = page_links(&plan)?;
    ensure!(
        composed_links == planned_links
            && composed_links.len() == snapshot.book.pages.len()
            && composed_links
                .iter()
                .zip(&snapshot.book.pages)
                .all(|(link, page)| {
                    link.id == page.id
                        && link
                            .source_pages
                            .iter()
                            .copied()
                            .eq(page.source_pages.iter().map(|&number| number as usize))
                }),
        "The composed book does not match the audited source mapping"
    );
    for (link, page) in composed_links.iter().zip(&snapshot.book.pages) {
        let map = snapshot.map(page)?;
        ensure!(
            map.source_span_ids == link.source_span_ids && map.beat_ids == link.beat_ids,
            "Page {} does not contain the audited span and beat evidence",
            page.id
        );
    }
    Ok(())
}
