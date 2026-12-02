//! Bind visual observations to a retained original and its exact drawing request.
use crate::storage::{bounded, content, document, sha, with_ledger};
use crate::story_geometry::{StoryGeometry, corners};
use crate::types::{Job, Ledger, State};
use crate::{current, valid_hash, valid_id};
use anyhow::{Context, Result, ensure};
use serde::{Deserialize, Serialize};
use serde_json::{Value, json};
use std::{collections::BTreeSet, path::Path};

#[derive(Deserialize, Serialize)]
#[serde(deny_unknown_fields)]
pub(crate) struct Receipt {
    request_sha256: String,
    original_sha256: String,
    reviewer_id: String,
    observations: Vec<Observation>,
}

#[derive(Deserialize, Serialize)]
#[serde(deny_unknown_fields)]
struct Observation {
    panel_id: String,
    check: usize,
    region: [f64; 4],
    passed: bool,
    note: String,
}

fn check_receipt(job: &Job, original: &str, receipt: &Receipt) -> Result<()> {
    ensure!(
        receipt.request_sha256 == job.request_sha256 && receipt.original_sha256 == original,
        "Art review does not match this request and original"
    );
    let planned = job
        .request
        .geometry
        .as_ref()
        .map(StoryGeometry::planned_observations)
        .unwrap_or_default();
    ensure!(!planned.is_empty(), "No planned observations for this job");
    ensure!(
        valid_id(&receipt.reviewer_id),
        "Provide a valid art reviewer ID"
    );
    let expected: BTreeSet<_> = planned.iter().map(|p| (p.panel_id, p.check)).collect();
    let found: BTreeSet<_> = receipt
        .observations
        .iter()
        .map(|o| (o.panel_id.as_str(), o.check))
        .collect();
    ensure!(
        found == expected && found.len() == receipt.observations.len(),
        "Provide one observation for every planned panel edge and acting beat"
    );
    for observation in &receipt.observations {
        ensure!(
            observation.passed,
            "Panel {} check {} did not pass art review",
            observation.panel_id,
            observation.check
        );
        corners(observation.region).context("Invalid art observation region")?;
        ensure!(
            !observation.note.trim().is_empty()
                && observation.note.len() <= 1000
                && !observation
                    .note
                    .chars()
                    .any(|c| c.is_control() || matches!(c, '\u{2028}' | '\u{2029}')),
            "Each art observation needs a specific, single-line note of at most 1000 bytes"
        );
    }
    Ok(())
}

pub(crate) fn require(ledger: &Ledger, job: &Job, original: &str) -> Result<Option<String>> {
    if job
        .request
        .geometry
        .as_ref()
        .is_none_or(|geometry| geometry.planned_observations().is_empty())
    {
        return Ok(None);
    }
    let receipt = ledger
        .art_reviews
        .get(&job.request.job_id)
        .with_context(|| format!("Job {} needs visual art review", job.request.job_id))?;
    check_receipt(job, original, receipt)?;
    Ok(Some(sha(&serde_json::to_vec(receipt)?)))
}

/// Record the reviewer's observations after the job has retained its original.
pub fn art_review(project: &Path, job_id: &str, path: &Path) -> Result<Value> {
    let mut receipt: Receipt = document(path)?;
    receipt
        .observations
        .sort_by(|a, b| (&a.panel_id, a.check).cmp(&(&b.panel_id, b.check)));
    with_ledger(project, true, |ledger, root, _| {
        let job = current(ledger, job_id)?;
        ensure!(
            job.state == State::Succeeded,
            "Art review requires an accepted original"
        );
        let result = job.result.as_ref().context("Missing accepted job result")?;
        let original = result["receipt"]["file_sha256"]
            .as_str()
            .filter(|digest| valid_hash(digest))
            .context("Missing accepted original digest")?;
        let asset = result["original"]
            .as_str()
            .context("Missing original path")?;
        ensure!(
            result["receipt"]["request_sha256"] == job.request_sha256
                && sha(&bounded(&content(root, asset)?, 128 << 20)?) == original,
            "Accepted original changed for {job_id}"
        );
        check_receipt(&job, original, &receipt)?;
        let digest = sha(&serde_json::to_vec(&receipt)?);
        if let Some(previous) = ledger.art_reviews.get(job_id) {
            ensure!(
                digest == sha(&serde_json::to_vec(previous)?),
                "A different art review already exists for this original"
            );
        } else {
            ledger.art_reviews.insert(job_id.to_owned(), receipt);
        }
        Ok(json!({"job_id":job_id,"art_review_sha256":digest,"status":"reviewed"}))
    })
}
