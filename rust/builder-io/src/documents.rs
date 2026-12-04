use super::*;
use base64::{Engine, engine::general_purpose::STANDARD};
use document_order::{Paragraphs, review_image};
use scraper::{ElementRef, Html};
use std::collections::HashMap;

const UNDECODED_IMAGE: &str = "Inspect undecoded embedded asset";
const MISSING_IMAGE: &str = "Image resource unavailable";

pub(super) fn inline_image(
    page: &mut SourcePage,
    out: &Path,
    data: &[u8],
    loc: Value,
) -> Result<()> {
    match media::metadata(data) {
        Ok((w, h, orientation, m)) => {
            let mut locator = loc;
            locator["orientation"] = json!(orientation);
            picture(page, out, data, &m, (w, h), locator)?;
            if let Some(id) = page.illustrations.last().map(|image| image.id.clone()) {
                document_order::record(page, id);
            }
        }
        Err(e) => {
            let hash = asset(out, data)?;
            page.warnings.push(format!(
                "Embedded asset retained without a supported image decoder: {e}"
            ));
            review_image(page, UNDECODED_IMAGE, json!({"asset":hash,"source":loc}));
        }
    }
    Ok(())
}

pub(super) fn unavailable_image(region: &ReviewRegion) -> bool {
    matches!(region.reason.as_str(), UNDECODED_IMAGE | MISSING_IMAGE)
}

pub(super) fn review_document_images(
    page: &mut SourcePage,
    empty_reason: &str,
    empty_locator: Value,
) {
    if page.image_positions.is_empty() && page.spans.is_empty() {
        review(page, empty_reason, empty_locator);
    }
    review_illustrations(page, false);
}

fn review_illustrations(page: &mut SourcePage, formerly_page_review: bool) {
    for index in 0..page.illustrations.len() {
        let illustration = &page.illustrations[index];
        let locator = json!({
            "scope": "image_only_narrative",
            "illustration_id": illustration.id,
            "asset": illustration.asset,
            "source": illustration.locator,
        });
        let occurrence = illustration.id.clone();
        review(
            page,
            "Review the image for narrative text or mark it as illustration only",
            locator,
        );
        if formerly_page_review && let Some(region) = page.review_regions.last_mut() {
            // The previous page-wide decision used a plain region ordinal.
            region.id = format!("{occurrence}-ocr");
        }
    }
}

pub(super) fn html_file(
    path: &Path,
    bytes: &[u8],
    out: &Path,
    sel: Selection,
) -> Result<(usize, Vec<SourcePage>)> {
    sel.check(1)?;
    let label = name(path)?;
    let root = path
        .parent()
        .filter(|p| !p.as_os_str().is_empty())
        .unwrap_or(Path::new("."));
    let mut page = html(bytes, &label, 1, out, |local| read_member_path(root, local))?;
    // A standalone HTML file can keep its digest while a local image changes.
    let linked_regions: Vec<_> = page
        .review_regions
        .iter()
        .filter(|region| region.locator["illustration_id"].is_string() || unavailable_image(region))
        .map(|region| (&region.reason, &region.locator))
        .collect();
    if !page.illustrations.is_empty() || !linked_regions.is_empty() {
        let page_images = digest(&serde_json::to_vec(&(&page.illustrations, linked_regions))?);
        let mut renamed = HashMap::new();
        for region in &mut page.review_regions {
            let old_id = region.id.clone();
            let whole_page = (!region.locator["asset"].is_string()).then_some(&page_images);
            let evidence = digest(&serde_json::to_vec(&(
                &region.reason,
                &region.locator,
                whole_page,
            ))?);
            region.id.push('-');
            region.id.push_str(&evidence);
            renamed.insert(old_id, region.id.clone());
        }
        for position in &mut page.image_positions {
            if let Some(bound) = renamed.get(&position.evidence_id) {
                position.evidence_id.clone_from(bound);
            }
        }
    }
    Ok((1, vec![page]))
}
pub(super) fn html<F>(
    bytes: &[u8],
    label: &str,
    number: usize,
    out: &Path,
    mut lookup: F,
) -> Result<SourcePage>
where
    F: FnMut(&str) -> Result<Vec<u8>>,
{
    let content = text::unicode(bytes)?.0;
    let d = Html::parse_document(&content);
    let mut p = SourcePage::new(number, label);
    let mut paragraphs = Paragraphs::default();
    let mut pending = String::new();
    let mut ruby_owners = HashMap::new();
    let mut readings = RubyReadings::default();
    let mut block = None;
    for (i, node) in d.root_element().descendants().enumerate() {
        if node
            .ancestors()
            .filter_map(ElementRef::wrap)
            .any(|ancestor| outside_narrative(ancestor.value().name()))
        {
            continue;
        }
        let text = node.value().as_text();
        let ruby = ElementRef::wrap(node)
            .filter(|element| element.value().name() == "ruby")
            .and_then(|element| ruby_evidence(element, i));
        if text.is_some() || ruby.is_some() {
            let parent = node.ancestors().filter_map(ElementRef::wrap).find(|n| {
                matches!(
                    n.value().name(),
                    "p" | "h1"
                        | "h2"
                        | "h3"
                        | "h4"
                        | "h5"
                        | "h6"
                        | "section"
                        | "li"
                        | "div"
                        | "td"
                        | "caption"
                        | "figcaption"
                        | "body"
                        | "aside"
                        | "blockquote"
                        | "pre"
                )
            });
            let this = parent.map(|n| n.id());
            if this != block && !pending.trim().is_empty() {
                html_span(
                    &mut p,
                    &mut paragraphs,
                    &mut pending,
                    &mut readings,
                    json!({"member":label,"element":format!("{block:?}"),"order":i}),
                );
            }
            if this != block {
                paragraphs.finish();
            }
            block = this;
            if let Some(text) = text {
                if !text.trim().is_empty() {
                    readings.in_span.extend(
                        node.ancestors()
                            .filter_map(|ancestor| ruby_owners.get(&ancestor.id()).copied()),
                    );
                }
                pending.push_str(text);
            }
            if let Some(ruby) = ruby {
                ruby_owners.insert(node.id(), readings.entries.len());
                readings.entries.push((ruby, Vec::new()));
            }
        } else if let Some(el) = ElementRef::wrap(node) {
            let tag = el.value().name();
            if tag == "br" {
                pending.push('\n');
                continue;
            }
            if tag == "img" || tag == "image" {
                let href = el
                    .value()
                    .attr("src")
                    .or_else(|| el.value().attr("href"))
                    .or_else(|| el.value().attr("xlink:href"));
                if let Some(href) = href {
                    html_span(
                        &mut p,
                        &mut paragraphs,
                        &mut pending,
                        &mut readings,
                        json!({"member":label,"element":format!("{block:?}"),"order":i}),
                    );
                    match relative_target(label, href)
                        .and_then(|target| Ok((lookup(&target)?, target)))
                    {
                        Ok((data, target)) => inline_image(
                            &mut p,
                            out,
                            &data,
                            json!({"member":label,"element":i,"asset_member":target,"alt":el.value().attr("alt")}),
                        )?,
                        Err(e) => {
                            p.warnings
                                .push(format!("Image at element {i} was not loaded: {e}"));
                            review_image(
                                &mut p,
                                MISSING_IMAGE,
                                json!({"member":label,"element":i}),
                            );
                        }
                    }
                }
            }
        }
    }
    html_span(
        &mut p,
        &mut paragraphs,
        &mut pending,
        &mut readings,
        json!({"member":label,"element":format!("{block:?}")}),
    );
    let has_ruby = !readings.entries.is_empty();
    if has_ruby {
        let unanchored_ruby = readings.attach(&mut p);
        let candidate = p
            .spans
            .iter()
            .map(|span| span.transcription.trim())
            .collect::<Vec<_>>()
            .join("\n");
        reading::add(&mut p, candidate, "markup_ruby_base");
        let mut locator = json!({"scope":"text_reading_order","member":label,"markup":"ruby"});
        if !unanchored_ruby.is_empty() {
            locator["ruby_without_base_text"] = json!(unanchored_ruby);
        }
        review(
            &mut p,
            "Verify the base reading and any alternate meaning in the ruby annotations",
            locator,
        );
    } else if p.spans.is_empty() && p.image_positions.is_empty() {
        review(
            &mut p,
            "No textual narrative in markup",
            json!({"member":label}),
        );
    }
    let formerly_page_review = !has_ruby && p.spans.is_empty();
    review_illustrations(&mut p, formerly_page_review);
    Ok(p)
}

#[derive(Default)]
struct RubyReadings {
    entries: Vec<(Value, Vec<usize>)>,
    in_span: HashSet<usize>,
}

impl RubyReadings {
    fn attach(self, page: &mut SourcePage) -> Vec<Value> {
        let mut anchored: HashMap<usize, Vec<Value>> = HashMap::new();
        let mut unanchored = Vec::new();
        for (mut evidence, base_spans) in self.entries {
            let Some(&first) = base_spans.first() else {
                unanchored.push(evidence);
                continue;
            };
            if base_spans.len() > 1 {
                evidence["base_span_ids"] = json!(
                    base_spans
                        .iter()
                        .map(|&i| &page.spans[i].id)
                        .collect::<Vec<_>>()
                );
            }
            anchored.entry(first).or_default().push(evidence);
        }
        for (i, evidence) in anchored {
            page.spans[i].locator["ruby"] = json!(evidence);
        }
        unanchored
    }
}

fn html_span(
    page: &mut SourcePage,
    paragraphs: &mut Paragraphs,
    pending: &mut String,
    readings: &mut RubyReadings,
    locator: Value,
) {
    if !pending.trim().is_empty() {
        for i in readings.in_span.drain() {
            readings.entries[i].1.push(page.spans.len());
        }
        paragraphs.text(page, pending, "block", "html", locator);
    }
    pending.clear();
}

fn outside_narrative(tag: &str) -> bool {
    matches!(
        tag,
        "script" | "style" | "head" | "template" | "noscript" | "rt" | "rp" | "rtc"
    )
}

fn ruby_evidence(ruby: ElementRef<'_>, element: usize) -> Option<Value> {
    let mut annotations = Vec::new();
    let mut fallback = Vec::new();
    for part in ruby.descendants().filter_map(ElementRef::wrap) {
        if part
            .ancestors()
            .filter_map(ElementRef::wrap)
            .find(|ancestor| ancestor.value().name() == "ruby")
            .is_none_or(|owner| owner.id() != ruby.id())
        {
            continue;
        }
        match part.value().name() {
            "rt" => annotations.push(part.text().collect::<String>()),
            "rp" => fallback.push(part.text().collect::<String>()),
            "rtc"
                if !part
                    .descendants()
                    .filter_map(ElementRef::wrap)
                    .any(|nested| nested.value().name() == "rt") =>
            {
                annotations.push(part.text().collect::<String>());
            }
            _ => {}
        }
    }
    if annotations.is_empty() && fallback.is_empty() {
        return None;
    }
    let base = ruby
        .descendants()
        .filter_map(|node| {
            let text: &str = node.value().as_text()?;
            (!node
                .ancestors()
                .filter_map(ElementRef::wrap)
                .any(|part| outside_narrative(part.value().name())))
            .then_some(text)
        })
        .collect::<String>();
    Some(json!({"element":element,"base":base,"annotations":annotations,"fallback":fallback}))
}

pub(super) fn fb2(bytes: &[u8], out: &Path, sel: Selection) -> Result<(usize, Vec<SourcePage>)> {
    let s = text::unicode(bytes)?.0;
    let doc = roxmltree::Document::parse(&s)?;
    let mut images = HashMap::new();
    for n in doc.descendants().filter(|n| n.has_tag_name("binary")) {
        if let Some(id) = n.attribute("id") {
            ensure!(images.insert(id, n).is_none(), "Duplicate FB2 binary ID");
        }
    }
    let mut chapters = vec![];
    for body in doc
        .descendants()
        .filter(|n| n.is_element() && n.tag_name().name() == "body")
    {
        let mut roots = Vec::new();
        let mut seen_section = false;
        for child in body.children().filter(|node| node.is_element()) {
            if child.tag_name().name() == "section" {
                if seen_section {
                    chapters.push(std::mem::take(&mut roots));
                }
                seen_section = true;
            }
            roots.push(child);
        }
        // Body titles, epigraphs and opening art belong with the body's first section.
        chapters.push(roots);
    }
    let total = chapters.len();
    sel.check(total)?;
    let mut pages = vec![];
    for (i, roots) in chapters.into_iter().enumerate() {
        if !sel.contains(i + 1) {
            continue;
        }
        let mut page = SourcePage::new(i + 1, format!("fb2:section:{}", i + 1));
        let mut paragraphs = Paragraphs::default();
        let mut current = None;
        let mut pending = String::new();
        for node in roots.iter().flat_map(|root| root.descendants()) {
            if node.is_text() {
                let block = node.ancestors().find(|n| {
                    n.is_element()
                        && matches!(
                            n.tag_name().name(),
                            "p" | "v" | "subtitle" | "text-author" | "th" | "td"
                        )
                });
                if block != current {
                    fb2_span(&mut page, &mut paragraphs, current, &mut pending);
                    paragraphs.finish();
                    current = block;
                }
                if block.is_some() {
                    pending.push_str(node.text().unwrap_or(""));
                }
            } else if node.is_element() && node.tag_name().name() == "image" {
                fb2_span(&mut page, &mut paragraphs, current, &mut pending);
                let id = node
                    .attributes()
                    .find(|a| a.name() == "href")
                    .map(|a| a.value().trim_start_matches('#'))
                    .context("FB2 image lacks a local binding")?;
                let encoded = images
                    .get(id)
                    .context("Missing FB2 illustration")?
                    .text()
                    .unwrap_or("");
                let data = STANDARD.decode(encoded.split_whitespace().collect::<String>())?;
                ensure!(
                    data.len() as u64 <= MAX_ENTRY,
                    "FB2 illustration exceeds size limit"
                );
                let locator = fb2_locator(i + 1, node);
                inline_image(&mut page, out, &data, locator)?;
            }
        }
        fb2_span(&mut page, &mut paragraphs, current, &mut pending);
        let formerly_page_review = page.spans.is_empty();
        if formerly_page_review && page.image_positions.is_empty() {
            review(
                &mut page,
                "No narrative text in section",
                json!({"section":i+1}),
            );
        }
        review_illustrations(&mut page, formerly_page_review);
        pages.push(page);
    }
    Ok((total, pages))
}

fn fb2_locator(section: usize, node: roxmltree::Node<'_, '_>) -> Value {
    json!({"section":section,"element":node.tag_name().name(),"byte_range":[node.range().start,node.range().end],"id":node.attribute("id")})
}

fn fb2_span(
    page: &mut SourcePage,
    paragraphs: &mut Paragraphs,
    node: Option<roxmltree::Node<'_, '_>>,
    pending: &mut String,
) {
    if let Some(node) = node {
        let locator = fb2_locator(page.number, node);
        paragraphs.text(page, pending, "paragraph", "fb2", locator);
    }
    pending.clear();
}
