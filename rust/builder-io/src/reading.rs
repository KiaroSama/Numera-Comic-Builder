//! Alternate readings for explicit comparison against the source page.
use super::*;
use builder_core::ReadingCandidate;
use pdf_oxide::{PdfDocument, layout::TextChar};

pub(super) fn collect(doc: &PdfDocument, index: usize, page: &mut SourcePage, rotation: i32) {
    match doc.extract_text(index) {
        Ok(text) => add(page, text, "pdf_oxide_reader_assembly"),
        Err(e) => page
            .warnings
            .push(format!("Alternate text assembly failed: {e}")),
    }
    if rotation == 0 && page.spans.iter().any(|s| s.script == "Arabic-script") {
        match doc.extract_chars(index) {
            Ok(chars) => {
                if let Some(text) = arabic_geometry(chars) {
                    add(page, text, "horizontal_arabic_glyph_positions");
                }
            }
            Err(e) => page
                .warnings
                .push(format!("Positioned glyph extraction failed: {e}")),
        }
    }
}

pub(super) fn add(page: &mut SourcePage, text: String, method: &str) {
    if text.trim().is_empty() || page.reading_candidates.iter().any(|c| c.text == text) {
        return;
    }
    page.reading_candidates.push(ReadingCandidate {
        sha256: digest(text.as_bytes()),
        text,
        method: method.into(),
        source_span_ids: page.spans.iter().map(|s| s.id.clone()).collect(),
    });
}

fn digit(c: char) -> bool {
    matches!(c, '0'..='9' | '۰'..='۹' | '٠'..='٩')
}

fn punctuation(c: char) -> bool {
    matches!(c, '.' | '،' | '؛' | '؟' | ':' | '!' | '?' | ',')
}

fn supported(c: char) -> bool {
    // Keep mixed-direction runs, combining marks, ligatures and joining controls
    // in the separate reader candidate. Geometric reversal alone is ambiguous.
    digit(c)
        || punctuation(c)
        || matches!(c, 'ء'..='غ' | 'ف'..='ي' | 'پ' | 'چ' | 'ژ' | 'گ' | 'ک' | 'ی' | 'ۀ')
}

fn arabic_geometry(mut chars: Vec<TextChar>) -> Option<String> {
    if chars.len() > 100_000 {
        return None;
    }
    chars.retain(|g| !g.char.is_whitespace());
    if chars.is_empty()
        || chars.iter().any(|g| {
            !supported(g.char)
                || !g.rotation_degrees.is_finite()
                || g.rotation_degrees.abs() > 0.5
                || !g.origin_y.is_finite()
                || !g.bbox.x.is_finite()
                || !g.bbox.width.is_finite()
                || g.bbox.width <= 0.0
                || !g.font_size.is_finite()
                || g.font_size <= 0.0
        })
    {
        return None;
    }
    chars.sort_by(|a, b| b.origin_y.total_cmp(&a.origin_y));
    let mut lines = Vec::new();
    let mut rest = chars.as_mut_slice();
    while let Some(first) = rest.first() {
        let baseline = first.origin_y;
        let tolerance = first.font_size * 0.22;
        let count = rest.partition_point(|g| baseline - g.origin_y <= tolerance);
        let (row, remaining) = rest.split_at_mut(count);
        row.sort_by(|a, b| b.bbox.x.total_cmp(&a.bbox.x));
        lines.push(read_row(row)?);
        rest = remaining;
    }
    Some(lines.join("\n"))
}

fn read_row(row: &[TextChar]) -> Option<String> {
    let mut line = String::new();
    let mut digits = Vec::new();
    let mut previous: Option<&TextChar> = None;
    for glyph in row {
        let mut space = false;
        if let Some(right) = previous {
            let gap = right.bbox.x - glyph.bbox.x - glyph.bbox.width;
            let em = right.font_size.min(glyph.font_size);
            if gap > em * 2.5 {
                // Two spatially separate blocks need an independent layout decision.
                return None;
            }
            space = gap > em * 0.16 && !punctuation(glyph.char);
        }
        if space || !digit(glyph.char) {
            line.extend(digits.drain(..).rev());
        }
        if space {
            line.push(' ');
        }
        if digit(glyph.char) {
            digits.push(glyph.char);
        } else {
            line.push(glyph.char);
        }
        previous = Some(glyph);
    }
    line.extend(digits.into_iter().rev());
    Some(line)
}
