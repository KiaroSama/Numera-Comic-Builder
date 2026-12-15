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
        restore_page(prior, page, fresh.format == "rtf");
        retire_superseded_page_reading(page);
        document_order::arrange(page);
    }
    Ok(())
}

/// Only an old, undivided transcription can stand in for text on several images.
pub(super) fn legacy_page_reading(page: &SourcePage) -> Option<&str> {
    page.review_regions
        .iter()
        .find(|region| {
            region.id.ends_with("-previous-image-review")
                && region
                    .resolution
                    .as_ref()
                    .is_some_and(|r| r["disposition"] == "transcribed")
        })
        .map(|region| region.id.as_str())
}

pub(super) fn retire_superseded_page_reading(page: &mut SourcePage) {
    let Some(legacy) = legacy_page_reading(page) else {
        return;
    };
    if !page.review_regions.iter().any(|region| {
        region.id != legacy
            && region
                .resolution
                .as_ref()
                .is_some_and(|r| r["disposition"] == "transcribed")
    }) {
        return;
    }
    // The receipt asset and previous extraction revisions retain the original words.
    let legacy = legacy.to_owned();
    page.spans.retain(|span| span.locator["region"] != legacy);
    if !page
        .spans
        .iter()
        .any(|span| span.kind != "reviewed_transcription" && active_text(span))
    {
        for region in &mut page.review_regions {
            if region
                .resolution
                .as_ref()
                .is_some_and(|r| r["disposition"] == "covered_by_text_layer")
            {
                region.resolution = None;
            }
        }
    }
}

fn markup_ordinal(id: &str) -> Option<&str> {
    let (ordinal, hash) = id.rsplit_once('-')?;
    (hash.len() == 64 && hash.bytes().all(|byte| byte.is_ascii_hexdigit())).then_some(ordinal)
}

#[derive(PartialEq, Eq, Hash)]
enum Occurrence<'a> {
    Markup(&'a str, u64, &'a str),
    Rtf(u64, u64, &'a str),
}

fn occurrence(region: &ReviewRegion, rtf: bool) -> Option<Occurrence<'_>> {
    let source = &region.locator["source"];
    let asset = region.locator["asset"].as_str()?;
    if rtf {
        let [start, end] = source["byte_range"].as_array()?.as_slice() else {
            return None;
        };
        return Some(Occurrence::Rtf(start.as_u64()?, end.as_u64()?, asset));
    }
    Some(Occurrence::Markup(
        source["member"].as_str()?,
        source["element"].as_u64()?,
        asset,
    ))
}

fn restore_page(previous: &SourcePage, fresh: &mut SourcePage, rtf: bool) {
    let raw = |span: &SourceSpan| span.kind != "reviewed_transcription";
    let unchanged_text = previous
        .spans
        .iter()
        .filter(|s| raw(s))
        .map(|s| (&s.id, &s.digest, &s.locator))
        .eq(fresh.spans.iter().map(|s| (&s.id, &s.digest, &s.locator)));
    let unchanged_images = previous
        .illustrations
        .iter()
        .map(|i| (&i.asset, &i.locator))
        .eq(fresh.illustrations.iter().map(|i| (&i.asset, &i.locator)))
        && previous
            .review_regions
            .iter()
            .filter(|r| documents::unavailable_image(r))
            .map(|r| &r.locator)
            .eq(fresh
                .review_regions
                .iter()
                .filter(|r| documents::unavailable_image(r))
                .map(|r| &r.locator));
    let old_regions: HashMap<_, _> = previous
        .review_regions
        .iter()
        .filter(|r| r.resolution.is_some())
        .map(|r| (r.id.as_str(), r))
        .collect();
    // Earlier markup versions used either a bare ordinal or an image-only hash.
    // These aliases apply only to decisions already stored in this project.
    let mut by_ordinal = HashMap::new();
    let mut by_occurrence = HashMap::new();
    let same_layout = !rtf
        && !unchanged_images
        && !previous.image_positions.is_empty()
        && previous.image_positions.len() == fresh.image_positions.len()
        && documents::markup_layout(previous)
            .is_some_and(|old| documents::markup_layout(fresh).as_ref() == Some(&old));
    for (&id, &region) in &old_regions {
        let ordinal = markup_ordinal(id);
        // Unlike a parsed element number, an RTF byte range is stable in
        // the unchanged source even if a hidden sibling disappears.
        if ((rtf && !unchanged_images) || (same_layout && ordinal.is_some()))
            && let Some(key) = occurrence(region, rtf)
        {
            by_occurrence.insert(key, region);
        }
        // An older HTML hash can still identify an independent image when a
        // sibling changes. The full locator and replacement targets must match below.
        if unchanged_images
            || (same_layout && ordinal.is_some() && region.locator["asset"].is_string())
        {
            by_ordinal.insert(ordinal.unwrap_or(id), region);
        }
    }
    let reviewed: HashMap<_, _> = previous
        .spans
        .iter()
        .filter(|s| !raw(s))
        .filter_map(|s| Some((s.locator["region"].as_str()?, s)))
        .collect();
    let fresh_raw: HashMap<_, _> = fresh.spans.iter().map(|s| (s.id.as_str(), s)).collect();
    let base_ids: HashSet<_> = previous
        .spans
        .iter()
        .filter(|s| raw(s))
        .filter(|old| {
            fresh_raw
                .get(old.id.as_str())
                .is_some_and(|new| old.digest == new.digest && old.locator == new.locator)
        })
        .map(|s| s.id.as_str())
        .collect();
    let mut retained = HashMap::new();
    let aggregate = previous.review_regions.iter().find(|region| {
        unchanged_images
            && unchanged_text
            && fresh.spans.is_empty()
            && !fresh.image_positions.is_empty()
            && (matches!(
                region.reason.as_str(),
                "No textual narrative in markup" | "No narrative text in section"
            ) || (region.reason == documents::EPUB_SCAN
                && fresh.illustrations.len() == 1
                && fresh.image_positions.len() == 1
                && region.locator["member"] == fresh.illustrations[0].locator["member"]
                && region.locator["spine"] == fresh.illustrations[0].locator["spine"]))
            && region.resolution.is_some()
    });
    let mut candidates = Vec::new();
    for (index, region) in fresh.review_regions.iter_mut().enumerate() {
        let found = old_regions
            .get(region.id.as_str())
            .or_else(|| by_ordinal.get(markup_ordinal(&region.id)?));
        let same_region = found
            .copied()
            .filter(|old| old.reason == region.reason && old.locator == region.locator)
            .or_else(|| {
                by_occurrence
                    .get(&occurrence(region, rtf)?)
                    .copied()
                    .filter(|old| {
                        old.reason == region.reason
                            && old.locator["source"] == region.locator["source"]
                            && old.locator["scope"] == region.locator["scope"]
                    })
            });
        let single_image =
            fresh.image_positions.len() == 1 && region.locator["illustration_id"].is_string();
        let Some(old) = same_region.or_else(|| aggregate.filter(|_| single_image)) else {
            continue;
        };
        if !(unchanged_images && unchanged_text) {
            if !region.locator["asset"].is_string() {
                continue;
            }
            match old
                .resolution
                .as_ref()
                .and_then(|r| r["disposition"].as_str())
            {
                Some("illustration_only" | "blank") => {}
                Some("transcribed") => {
                    if let Some(&span) = reviewed.get(old.id.as_str()) {
                        candidates.push((index, old, span));
                    }
                    continue;
                }
                _ => continue,
            }
        }
        retained.insert(old.id.as_str(), region.id.clone());
        region.resolution.clone_from(&old.resolution);
    }
    for (index, old) in supported_corrections(&candidates, &base_ids, &fresh_raw) {
        let region = &mut fresh.review_regions[index];
        retained.insert(old.id.as_str(), region.id.clone());
        region.resolution.clone_from(&old.resolution);
    }
    if let Some(old) = aggregate
        && !retained.contains_key(old.id.as_str())
    {
        // A decision covering several images is still evidence for the whole page.
        // Each occurrence keeps its own pending decision.
        let mut historical = old.clone();
        historical.id = format!("p{:06}-previous-image-review", fresh.number);
        retained.insert(old.id.as_str(), historical.id.clone());
        fresh.review_regions.push(historical);
    }
    if unchanged_images && unchanged_text {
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
    if !unchanged_text {
        // An image newly splits a legacy paragraph. Preserve its independent review,
        // while fresh native fragments retain their own text and source locators.
        for span in &mut fresh.spans {
            if suppressed.contains(span.id.as_str()) {
                span.reading_text = Some(String::new());
            }
        }
    }
    let mut occupied: HashSet<String> = if unchanged_text {
        HashSet::new()
    } else {
        fresh.spans.iter().map(|s| s.id.clone()).collect()
    };
    let current_evidence: HashMap<_, _> = fresh
        .review_regions
        .iter()
        .map(|region| (region.id.as_str(), &region.locator))
        .collect();
    let mut restored = Vec::new();
    for old in &previous.spans {
        if raw(old) && !unchanged_text {
            continue;
        }
        let mut span = old.clone();
        if !raw(old) {
            let Some(region) = old.locator["region"]
                .as_str()
                .and_then(|id| retained.get(id))
            else {
                continue;
            };
            if span.locator["region"] != region.as_str()
                && let Some(evidence) = current_evidence.get(region.as_str())
                && evidence["illustration_id"].is_string()
            {
                span.locator["evidence"] = json!(evidence);
            }
            span.locator["region"] = json!(region);
            if occupied.contains(&span.id) {
                span.id = format!("{region}-text");
            }
        }
        occupied.insert(span.id.clone());
        if span.reading_text.as_deref() == Some("") && !suppressed.contains(span.id.as_str()) {
            span.reading_text = None;
        }
        restored.push(span);
    }
    if unchanged_text {
        fresh.spans = restored;
    } else {
        fresh.spans.extend(restored);
    }
}

// Corrections can point at other reviewed spans in either document order.
// Release each candidate only after every target has survived. Unresolved
// targets and cycles never become ready. Each replacement edge is visited once.
fn supported_corrections<'a>(
    candidates: &[(usize, &'a ReviewRegion, &'a SourceSpan)],
    base_ids: &HashSet<&str>,
    fresh_raw: &HashMap<&str, &SourceSpan>,
) -> Vec<(usize, &'a ReviewRegion)> {
    let mut waiting: HashMap<&str, Vec<usize>> = HashMap::new();
    let mut needed = vec![0usize; candidates.len()];
    let mut ready = Vec::new();
    for (i, (_, _, span)) in candidates.iter().enumerate() {
        let Some(targets) = span.locator["replaces"].as_array() else {
            continue;
        };
        for target in targets {
            if target.as_str().is_some_and(|id| base_ids.contains(id)) {
                continue;
            }
            needed[i] += 1;
            if let Some(id) = target.as_str() {
                waiting.entry(id).or_default().push(i);
            }
        }
        if needed[i] == 0 {
            ready.push(i);
        }
    }
    let mut supported = Vec::new();
    while let Some(i) = ready.pop() {
        let (index, old, span) = candidates[i];
        supported.push((index, old));
        // A legacy span that would need renaming cannot support a correction
        // aimed at an ordinal now assigned to fresh native text.
        if fresh_raw.contains_key(span.id.as_str()) {
            continue;
        }
        if let Some(dependents) = waiting.remove(span.id.as_str()) {
            for next in dependents {
                needed[next] -= 1;
                if needed[next] == 0 {
                    ready.push(next);
                }
            }
        }
    }
    supported
}
