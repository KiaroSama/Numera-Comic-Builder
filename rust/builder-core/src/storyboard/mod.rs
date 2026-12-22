//! Source-grounded editorial planning with panel-specific approval evidence.
mod briefs;
mod files;
mod scene_report;
mod schema;
use super::{SourceIndex, SourceSpan};
use anyhow::{Context, Result, ensure};
use briefs::SceneUse;
use files::{Files, sha};
pub use scene_report::scene_report;
use schema::*;
use serde_json::{Value, json};
use std::{
    collections::{BTreeMap, BTreeSet},
    fs,
    path::Path,
};

fn unique_ids(ids: &[String], label: &str) -> Result<()> {
    let mut seen = BTreeSet::new();
    ensure!(
        ids.iter()
            .all(|id| !id.trim().is_empty() && seen.insert(id)),
        "Empty or duplicate {label} identifier"
    );
    Ok(())
}

struct Source<'a> {
    spans: BTreeMap<&'a str, &'a SourceSpan>,
    pending: BTreeSet<&'a str>,
}
impl<'a> Source<'a> {
    fn new(index: &'a SourceIndex) -> Result<Self> {
        let mut spans = BTreeMap::new();
        let mut pending = BTreeSet::new();
        for page in &index.pages {
            let unresolved = page.review_regions.iter().any(|r| r.resolution.is_none());
            for span in &page.spans {
                let reading = span.reading_text.as_deref().unwrap_or(&span.transcription);
                if reading.trim().is_empty() {
                    continue;
                }
                ensure!(
                    spans.insert(span.id.as_str(), span).is_none(),
                    "Duplicate source span {}",
                    span.id
                );
                if unresolved {
                    pending.insert(span.id.as_str());
                }
            }
        }
        Ok(Self { spans, pending })
    }
    fn verify(&self, ids: &[String], label: &str) -> Result<()> {
        ensure!(!ids.is_empty(), "{label} has no retained source evidence");
        unique_ids(ids, "source span")?;
        for id in ids {
            ensure!(
                self.spans.contains_key(id.as_str()),
                "{label} refers to an unknown or superseded source span {id}"
            );
        }
        Ok(())
    }
}

fn definitions(board: &Board, source: &Source<'_>) -> Result<()> {
    ensure!(
        !board.pages.is_empty() && !board.beats.is_empty(),
        "Storyboard needs pages and beats"
    );
    for (id, fact) in &board.facts {
        ensure!(
            !id.trim().is_empty() && !fact.text.trim().is_empty(),
            "Empty source fact {id}"
        );
        source.verify(&fact.source_span_ids, id)?;
    }
    for (id, beat) in &board.beats {
        ensure!(
            !id.trim().is_empty() && !beat.text.trim().is_empty(),
            "Empty beat {id}"
        );
        source.verify(&beat.source_span_ids, id)?;
        check_facts(board, &beat.fact_ids)?;
    }
    for (id, cast) in &board.cast {
        ensure!(
            !id.trim().is_empty() && !cast.fact_ids.is_empty(),
            "Cast {id} needs source facts"
        );
        check_facts(board, &cast.fact_ids)?;
    }
    Ok(())
}
fn check_facts(board: &Board, ids: &[String]) -> Result<()> {
    unique_ids(ids, "fact")?;
    for id in ids {
        ensure!(board.facts.contains_key(id), "Unknown source fact {id}");
    }
    Ok(())
}

struct PanelScope<'a> {
    facts: BTreeSet<&'a str>,
    spans: BTreeSet<&'a str>,
    beats: BTreeMap<&'a str, &'a Beat>,
    cast: BTreeMap<&'a str, &'a Cast>,
}
impl<'a> PanelScope<'a> {
    fn resolve(board: &'a Board, panel: &'a Panel) -> Result<Self> {
        ensure!(
            !panel.beat_ids.is_empty(),
            "Panel {} has no narrative beat",
            panel.id
        );
        unique_ids(&panel.beat_ids, "panel beat")?;
        unique_ids(&panel.cast_ids, "pictured cast")?;
        unique_ids(&panel.prop_ids, "pictured prop")?;
        let flow = &panel.flow;
        ensure!(
            [
                &flow.reader_enters_with,
                &flow.story_job,
                &flow.reader_leaves_with,
                &flow.handoff
            ]
            .iter()
            .all(|s| !s.trim().is_empty()),
            "Panel {} has incomplete reader flow",
            panel.id
        );
        let mut scope = Self {
            facts: BTreeSet::new(),
            spans: BTreeSet::new(),
            beats: BTreeMap::new(),
            cast: BTreeMap::new(),
        };
        for id in &panel.beat_ids {
            let b = board
                .beats
                .get(id)
                .with_context(|| format!("Panel {} refers to unknown beat {id}", panel.id))?;
            scope
                .spans
                .extend(b.source_span_ids.iter().map(String::as_str));
            scope.facts.extend(b.fact_ids.iter().map(String::as_str));
            scope.beats.insert(id, b);
        }
        for id in &panel.cast_ids {
            let c = board
                .cast
                .get(id)
                .with_context(|| format!("Panel {} refers to unknown cast {id}", panel.id))?;
            scope.facts.extend(c.fact_ids.iter().map(String::as_str));
            scope.cast.insert(id, c);
        }
        for &id in &scope.facts {
            scope
                .spans
                .extend(board.facts[id].source_span_ids.iter().map(String::as_str));
        }
        Ok(scope)
    }
}

fn panel_report(
    board: &Board,
    source: &Source<'_>,
    files: &mut Files,
    page: &str,
    order: usize,
    panel: &Panel,
) -> Result<Value> {
    let scope = PanelScope::resolve(board, panel)?;
    let scene = board
        .scenes
        .get(&panel.scene_id)
        .with_context(|| format!("Unknown scene {}", panel.scene_id))?;
    let mut problems = Vec::new();
    let mut refs = BTreeMap::new();
    for (id, role) in std::iter::once((&scene.background_id, Role::Background))
        .chain(
            scope
                .cast
                .values()
                .map(|c| (&c.reference_id, Role::Identity)),
        )
        .chain(panel.prop_ids.iter().map(|id| (id, Role::Prop)))
    {
        refs.insert(
            id,
            files.reference(&board.references, id, role, &mut problems)?,
        );
    }
    let art = match &panel.art_path {
        Some(p) => {
            let digest = files.hash(p)?;
            if digest.is_none() {
                problems.push(format!("Missing panel artwork {p}"));
            }
            digest
        }
        None => None,
    };
    let mut evidence = BTreeMap::new();
    for &id in &scope.spans {
        let s = source.spans[id];
        if source.pending.contains(id) {
            problems.push(format!("Source review is pending for {id}"));
        }
        evidence.insert(id,json!({"raw":s.digest,"reading_sha256":builder_store::digest(s.reading_text.as_deref().unwrap_or(&s.transcription).as_bytes()),"locator":s.locator}));
    }
    let facts: BTreeMap<_, _> = scope
        .facts
        .iter()
        .map(|&id| (id, &board.facts[id]))
        .collect();
    let dependency = json!({"contract":1,"source_digest":board.source_digest,"page":page,"panel_order":order,"panel":panel,"scene":scene,"beats":scope.beats,"facts":facts,"cast":scope.cast,"source":evidence,"references":refs,"art_sha256":art,"style":board.style,"tone":board.tone});
    let fingerprint = builder_store::digest(&serde_json::to_vec(&dependency)?);
    let approval = board.approvals.get(&panel.id);
    if let Some(a) = approval {
        ensure!(
            !a.reviewer.trim().is_empty() && sha(&a.dependency_sha256),
            "Invalid approval for panel {}",
            panel.id
        );
    }
    let status = match approval {
        Some(a) if a.dependency_sha256 != fingerprint => "stale",
        _ if !problems.is_empty() => "blocked",
        Some(_) => "approved",
        None => "needs_review",
    };
    Ok(
        json!({"id":panel.id,"page_id":page,"order":order,"status":status,"dependency_sha256":fingerprint,"issues":problems,"references":refs,
        "approved_by":approval.filter(|_|status=="approved").map(|a|&a.reviewer),"beat_ids":panel.beat_ids,"flow":panel.flow,"art_sha256":art}),
    )
}

/// Check a proposed storyboard against the selected source and the actual bytes of its assets.
/// This read-only operation returns scoped fingerprints for an external reviewer to sign off.
pub fn storyboard(index: &SourceIndex, project: &Path, path: &Path) -> Result<Value> {
    let board: Board =
        serde_json::from_slice(&fs::read(path)?).context("Invalid storyboard JSON")?;
    storyboard_report(index, project, &board)
}

fn storyboard_report(index: &SourceIndex, project: &Path, board: &Board) -> Result<Value> {
    ensure!(
        board.schema_version == 1 && board.source_digest == index.source_digest,
        "Storyboard version or source digest does not match the imported book"
    );
    let source = Source::new(index)?;
    definitions(board, &source)?;
    let mut files = Files::new(project)?;
    let mut pages = BTreeSet::new();
    let mut panels = BTreeSet::new();
    let mut by_scene: BTreeMap<&str, SceneUse<'_>> = BTreeMap::new();
    let mut mapped_beats = BTreeSet::new();
    let mut report = vec![];
    for page in &board.pages {
        ensure!(
            !page.id.trim().is_empty() && pages.insert(page.id.as_str()) && !page.panels.is_empty(),
            "Empty or duplicate page {}",
            page.id
        );
        for (order, p) in page.panels.iter().enumerate() {
            ensure!(
                !p.id.trim().is_empty() && panels.insert(p.id.as_str()),
                "Empty or duplicate panel {}",
                p.id
            );
            report.push(panel_report(
                board,
                &source,
                &mut files,
                &page.id,
                order + 1,
                p,
            )?);
            mapped_beats.extend(p.beat_ids.iter().map(String::as_str));
            let usage = by_scene.entry(&p.scene_id).or_default();
            usage.props.extend(p.prop_ids.iter().map(String::as_str));
            usage.cast.extend(p.cast_ids.iter().map(String::as_str));
        }
    }
    for id in board.approvals.keys() {
        ensure!(
            panels.contains(id.as_str()),
            "Approval refers to unknown panel {id}"
        );
    }
    let mut essential_source = BTreeSet::new();
    let mut missing_beats = vec![];
    for (id, b) in &board.beats {
        if b.essential {
            if mapped_beats.contains(id.as_str()) {
                essential_source.extend(b.source_span_ids.iter().map(String::as_str));
            } else {
                missing_beats.push(id);
            }
        }
    }
    let missing_spans: Vec<_> = source
        .spans
        .keys()
        .filter(|id| !essential_source.contains(**id))
        .copied()
        .collect();
    let empty_pending: Vec<_> = index
        .pages
        .iter()
        .filter(|p| p.spans.is_empty() && p.review_regions.iter().any(|r| r.resolution.is_none()))
        .map(|p| p.number)
        .collect();
    let ready = missing_beats.is_empty()
        && missing_spans.is_empty()
        && empty_pending.is_empty()
        && report
            .iter()
            .all(|p| p["issues"].as_array().is_some_and(Vec::is_empty));
    // Page turns are reviewed independently, so moving pages does not discard
    // unchanged panel approvals. The sequence also identifies every handoff.
    let sequence: Vec<_> = board.pages.iter().map(|page| {
        json!({"page":page.id,"panels":page.panels.iter().map(|p| (&p.id,&p.flow)).collect::<Vec<_>>()})
    }).collect();
    let sequence_sha256 = builder_store::digest(&serde_json::to_vec(&sequence)?);
    if let Some(approval) = &board.sequence_approval {
        ensure!(
            !approval.reviewer.trim().is_empty() && sha(&approval.dependency_sha256),
            "Invalid page sequence approval"
        );
    }
    let sequence_status = match &board.sequence_approval {
        Some(a) if a.dependency_sha256 == sequence_sha256 => "approved",
        Some(_) => "stale",
        None if board.pages.len() == 1 => "not_required",
        None => "needs_review",
    };
    let approved = ready
        && report.iter().all(|p| p["status"] == "approved")
        && board
            .sequence_approval
            .as_ref()
            .is_none_or(|_| sequence_status == "approved");
    Ok(
        json!({"schema_version":1,"source_digest":index.source_digest,"missing_essential_beats":missing_beats,"uncovered_source_span_ids":missing_spans,
        "pending_pages_without_text":empty_pending,"ready_for_approval":ready,"approved":approved,"panels":report,
        "sequence_sha256":sequence_sha256,"sequence_status":sequence_status,"reference_briefs":briefs::briefs(board,by_scene)?}),
    )
}
