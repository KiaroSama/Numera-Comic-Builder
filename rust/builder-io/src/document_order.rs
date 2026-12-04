//! Document text and image occurrences share a reading position before reviews arrive.
use super::*;
use builder_core::ImagePosition;
use std::{cmp::Reverse, collections::HashMap};

#[derive(Default)]
pub(super) struct Paragraphs {
    number: usize,
    fragment: usize,
}

impl Paragraphs {
    pub fn following(number: usize) -> Self {
        Self {
            number,
            fragment: 0,
        }
    }

    pub fn finish(&mut self) {
        self.fragment = 0;
    }

    pub fn text(
        &mut self,
        page: &mut SourcePage,
        text: &str,
        kind: &str,
        method: &str,
        locator: Value,
    ) {
        if text.trim().is_empty() {
            return;
        }
        if self.fragment == 0 {
            self.number += 1;
        }
        self.fragment += 1;
        span(page, text, kind, method, locator);
        if let Some(piece) = page.spans.last_mut() {
            piece.id = format!("p{:06}-s{:05}", page.number, self.number);
            if self.fragment > 1 {
                piece.id.push_str(&format!("-part{}", self.fragment));
            }
        }
    }
}

pub(super) fn record(page: &mut SourcePage, evidence_id: String) {
    page.image_positions.push(ImagePosition {
        evidence_id,
        preceding_spans: page.spans.len(),
    });
}

pub(super) fn review_image(page: &mut SourcePage, reason: &str, locator: Value) {
    review(page, reason, locator);
    if let Some(id) = page.review_regions.last().map(|region| region.id.clone()) {
        record(page, id);
    }
}

pub(super) fn arrange(page: &mut SourcePage) {
    if page.image_positions.is_empty()
        || !page
            .spans
            .iter()
            .any(|s| s.kind == "reviewed_transcription")
    {
        return;
    }
    let images: HashMap<_, _> = page
        .image_positions
        .iter()
        .enumerate()
        .map(|(order, image)| {
            (
                image.evidence_id.as_str(),
                (image.preceding_spans, order, Reverse(0usize)),
            )
        })
        .collect();
    let regions: HashMap<_, _> = page
        .review_regions
        .iter()
        .filter_map(|region| {
            let id = region.locator["illustration_id"]
                .as_str()
                .unwrap_or(&region.id);
            Some((region.id.as_str(), *images.get(id)?))
        })
        .collect();
    let mut positions: HashMap<String, _> = page
        .spans
        .iter()
        .filter(|s| s.kind != "reviewed_transcription")
        .enumerate()
        .map(|(n, span)| (span.id.clone(), (n, usize::MAX, Reverse(0usize))))
        .collect();
    // A replacement precedes the spans it supersedes, including another reviewed span.
    for span in page
        .spans
        .iter()
        .rev()
        .filter(|s| s.kind == "reviewed_transcription")
    {
        let targets = span.locator["replaces"].as_array();
        let replaced = targets.and_then(|ids| {
            ids.iter()
                .filter_map(|id| positions.get(id.as_str()?))
                .min()
                .map(|&(n, order, Reverse(depth))| (n, order, Reverse(depth + 1)))
        });
        // A replaced legacy whole-page reading survives only in immutable history.
        let position = replaced.or_else(|| {
            span.locator["region"]
                .as_str()
                .and_then(|region| regions.get(region))
                .copied()
        });
        if let Some(position) = position {
            positions.insert(span.id.clone(), position);
        }
    }
    page.spans.sort_by_cached_key(|s| {
        positions
            .get(&s.id)
            .copied()
            .unwrap_or((usize::MAX, usize::MAX, Reverse(0)))
    });
}
