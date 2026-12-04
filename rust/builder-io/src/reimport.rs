//! Carry reviewed evidence across reimports and changes to the selected range.
use super::*;
use std::collections::HashMap;

pub(super) fn restore(
    project: &Path,
    previous: &SourceIndex,
    fresh: &mut SourceIndex,
) -> Result<()> {
    fresh
        .saved_page_reviews
        .clone_from(&previous.saved_page_reviews);
    let [first, last] = fresh.selected_range;
    let mut active = HashMap::new();
    for page in &previous.pages {
        if (first..=last).contains(&page.number) {
            active.insert(page.number, page);
        } else if page.review_regions.iter().any(|r| r.resolution.is_some()) {
            let snapshot = asset(project, &serde_json::to_vec(page)?)?;
            fresh.saved_page_reviews.insert(page.number, snapshot);
        }
    }
    for page in &mut fresh.pages {
        let saved = fresh.saved_page_reviews.remove(&page.number);
        let snapshot: SourcePage;
        let prior = if let Some(prior) = active.get(&page.number) {
            *prior
        } else if let Some(hash) = saved {
            snapshot = serde_json::from_slice(&builder_store::read_asset(project, &hash)?)?;
            ensure!(
                snapshot.number == page.number,
                "Review snapshot belongs to a different page"
            );
            &snapshot
        } else {
            continue;
        };
        restore_page(prior, page);
    }
    Ok(())
}

fn restore_page(previous: &SourcePage, fresh: &mut SourcePage) {
    let raw = |span: &SourceSpan| span.kind != "reviewed_transcription";
    let unchanged_text = previous
        .spans
        .iter()
        .filter(|s| raw(s))
        .map(|s| (&s.id, &s.digest, &s.locator))
        .eq(fresh.spans.iter().map(|s| (&s.id, &s.digest, &s.locator)));
    if !unchanged_text {
        return;
    }
    let unchanged_images = previous
        .illustrations
        .iter()
        .map(|i| (&i.asset, &i.locator))
        .eq(fresh.illustrations.iter().map(|i| (&i.asset, &i.locator)))
        && previous
            .review_regions
            .iter()
            .filter(|r| {
                matches!(
                    r.reason.as_str(),
                    "Inspect undecoded embedded asset" | "Image resource unavailable"
                )
            })
            .map(|r| &r.locator)
            .eq(fresh
                .review_regions
                .iter()
                .filter(|r| {
                    matches!(
                        r.reason.as_str(),
                        "Inspect undecoded embedded asset" | "Image resource unavailable"
                    )
                })
                .map(|r| &r.locator));
    let old_regions: HashMap<_, _> = previous
        .review_regions
        .iter()
        .filter(|r| r.resolution.is_some())
        .map(|r| (r.id.as_str(), r))
        .collect();
    let reviewed: HashMap<_, _> = previous
        .spans
        .iter()
        .filter(|s| !raw(s))
        .filter_map(|s| Some((s.locator["region"].as_str()?, s)))
        .collect();
    let base_ids: HashSet<_> = fresh.spans.iter().map(|s| s.id.as_str()).collect();
    let mut retained = HashMap::new();
    for region in &mut fresh.review_regions {
        let found = old_regions.get(region.id.as_str()).or_else(|| {
            // Legacy HTML receipts used the ordinal alone. Carry an accepted decision
            // forward only when the original image evidence still agrees.
            let (ordinal, hash) = region.id.rsplit_once('-')?;
            (unchanged_images && hash.len() == 64)
                .then(|| old_regions.get(ordinal))
                .flatten()
        });
        let Some(old) = found else { continue };
        if old.reason != region.reason || old.locator != region.locator {
            continue;
        }
        // On a mixed HTML page, keep only decisions about this unchanged asset.
        // A replacement of another reviewed reading needs the full page evidence.
        if !unchanged_images
            && (!region.locator["asset"].is_string()
                || !independent_image_review(
                    old,
                    reviewed.get(old.id.as_str()).copied(),
                    &base_ids,
                ))
        {
            continue;
        }
        retained.insert(old.id.as_str(), region.id.clone());
        region.resolution.clone_from(&old.resolution);
    }
    if unchanged_images {
        for candidate in &previous.reading_candidates {
            if !fresh.reading_candidates.contains(candidate) {
                fresh.reading_candidates.push(candidate.clone());
            }
        }
    }
    if retained.is_empty() {
        return;
    }
    let mut suppressed = HashSet::new();
    for region in retained.keys() {
        if let Some(ids) = reviewed
            .get(region)
            .and_then(|s| s.locator["replaces"].as_array())
        {
            suppressed.extend(ids.iter().filter_map(Value::as_str));
        }
    }
    fresh.spans = previous
        .spans
        .iter()
        .filter_map(|old| {
            let mut span = old.clone();
            if !raw(old) {
                let old_region = old.locator["region"].as_str()?;
                span.locator["region"] = json!(retained.get(old_region)?);
            }
            if span.reading_text.as_deref() == Some("") && !suppressed.contains(span.id.as_str()) {
                span.reading_text = None;
            }
            Some(span)
        })
        .collect();
}

fn independent_image_review(
    region: &ReviewRegion,
    span: Option<&SourceSpan>,
    base_ids: &HashSet<&str>,
) -> bool {
    match region
        .resolution
        .as_ref()
        .and_then(|r| r["disposition"].as_str())
    {
        Some("illustration_only" | "blank") => true,
        Some("transcribed") => span
            .and_then(|s| s.locator["replaces"].as_array())
            .is_some_and(|ids| {
                ids.iter()
                    .all(|id| id.as_str().is_some_and(|id| base_ids.contains(id)))
            }),
        _ => false,
    }
}
