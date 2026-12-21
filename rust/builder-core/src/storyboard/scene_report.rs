//! Optional editorial judgments over explicitly linked facts and panels.
use super::*;
use serde::{Deserialize, Serialize};

#[derive(Deserialize, Serialize, PartialEq, Eq)]
#[serde(rename_all = "snake_case")]
enum Disposition {
    Depicted,
    Paraphrased,
    IntentionallyOmitted,
    Unresolved,
}

#[derive(Deserialize, Serialize)]
struct Judgment {
    fact_id: String,
    panel_id: String,
    source_sha256: String,
    page_sha256: String,
    disposition: Disposition,
    reviewer: String,
    #[serde(default)]
    note: String,
}

/// This report does not approve a storyboard, change span coverage or write
/// editorial decisions. It compares explicit judgments with current evidence.
pub fn scene_report(
    index: &SourceIndex,
    project: &Path,
    board_path: &Path,
    reviews_path: Option<&Path>,
) -> Result<Value> {
    let board: Board = serde_json::from_slice(&fs::read(board_path)?)?;
    let validated = storyboard_report(index, project, &board)?;
    let source = Source::new(index)?;
    let mut reviews = BTreeMap::new();
    if let Some(path) = reviews_path {
        let judgments: Vec<Judgment> =
            serde_json::from_slice(&fs::read(path)?).context("Read scene fidelity judgments")?;
        for judgment in judgments {
            ensure!(
                !judgment.fact_id.trim().is_empty()
                    && !judgment.panel_id.trim().is_empty()
                    && !judgment.reviewer.trim().is_empty()
                    && sha(&judgment.source_sha256)
                    && sha(&judgment.page_sha256)
                    && (judgment.disposition != Disposition::IntentionallyOmitted
                        || !judgment.note.trim().is_empty()),
                "Invalid scene fidelity judgment for fact {}",
                judgment.fact_id
            );
            let key = (judgment.fact_id.clone(), judgment.panel_id.clone());
            ensure!(
                reviews.insert(key, judgment).is_none(),
                "Duplicate fact and panel judgment"
            );
        }
    }
    let mut fact_digests = BTreeMap::new();
    for (id, fact) in &board.facts {
        let evidence: Vec<_> = fact.source_span_ids.iter().map(|id| {
            let span = source.spans[id.as_str()];
            json!({"id":span.id,"raw_sha256":span.digest,"reading":span.reading_text.as_deref().unwrap_or(&span.transcription),"locator":span.locator})
        }).collect();
        fact_digests.insert(
            id.as_str(),
            builder_store::digest(&serde_json::to_vec(
                &json!({"source_digest":index.source_digest,"fact":fact,"evidence":evidence}),
            )?),
        );
    }
    let panels: BTreeMap<_, _> = validated["panels"]
        .as_array()
        .context("Missing storyboard panel reports")?
        .iter()
        .filter_map(|panel| Some((panel["id"].as_str()?, panel)))
        .collect();
    let mut mapped = BTreeSet::new();
    let mut facts = Vec::new();
    for page in &board.pages {
        let mut visuals = Vec::new();
        for panel in &page.panels {
            let report = panels[panel.id.as_str()];
            let scope = PanelScope::resolve(&board, panel)?;
            visuals.push(
                json!({"panel_id":panel.id,"art_sha256":report["art_sha256"],
                "references":report["references"],"scene":board.scenes[&panel.scene_id],
                "beats":scope.beats,"cast":scope.cast}),
            );
        }
        // Page evidence is independent of source readings, so editing one
        // fact's reading does not reopen every unrelated fact on the page.
        let page_sha256 = builder_store::digest(&serde_json::to_vec(&json!({
            "page":page,"style":board.style,"tone":board.tone,"visuals":visuals
        }))?);
        for panel in &page.panels {
            let scope = PanelScope::resolve(&board, panel)?;
            for id in scope.facts {
                let fact = &board.facts[id];
                let source_sha256 = &fact_digests[id];
                mapped.insert(id);
                let review = reviews.remove(&(id.to_owned(), panel.id.clone()));
                let pending = fact
                    .source_span_ids
                    .iter()
                    .any(|id| source.pending.contains(id.as_str()));
                let status = match &review {
                    Some(r)
                        if r.source_sha256 != *source_sha256 || r.page_sha256 != page_sha256 =>
                    {
                        "stale"
                    }
                    _ if pending => "source_pending",
                    Some(_) => "current",
                    None => "unresolved",
                };
                facts.push(json!({
                    "fact_id":id,"fact":fact.text,"source_span_ids":fact.source_span_ids,
                    "panel_id":panel.id,"page_id":page.id,"source_sha256":source_sha256,
                    "page_sha256":page_sha256,"status":status,"review":review
                }));
            }
        }
    }
    for (id, fact) in &board.facts {
        if !mapped.contains(id.as_str()) {
            facts.push(json!({
                "fact_id":id,"fact":fact.text,"source_span_ids":fact.source_span_ids,
                "source_sha256":fact_digests[id.as_str()],"status":"unmapped","review":null
            }));
        }
    }
    Ok(json!({
        "schema_version":1,"source_digest":index.source_digest,
        "facts":facts,"stale_reviews":reviews.into_values().collect::<Vec<_>>(),
        "editorial_status":"needs_independent_review"
    }))
}
