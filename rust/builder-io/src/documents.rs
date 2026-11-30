use super::*;
use base64::{Engine, engine::general_purpose::STANDARD};
use scraper::{ElementRef, Html};
use std::collections::HashMap;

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
        }
        Err(e) => {
            let hash = asset(out, data)?;
            page.warnings.push(format!(
                "Embedded asset retained without a supported image decoder: {e}"
            ));
            review(
                page,
                "Inspect undecoded embedded asset",
                json!({"asset":hash,"source":loc}),
            );
        }
    }
    Ok(())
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
    Ok((
        1,
        vec![html(bytes, &label, 1, out, |local| {
            read_member_path(root, local)
        })?],
    ))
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
    let mut pending = String::new();
    let mut block = None;
    for (i, node) in d.root_element().descendants().enumerate() {
        if node.ancestors().filter_map(ElementRef::wrap).any(|n| {
            matches!(
                n.value().name(),
                "script" | "style" | "head" | "template" | "noscript"
            )
        }) {
            continue;
        }
        if let Some(t) = node.value().as_text() {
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
                span(
                    &mut p,
                    &pending,
                    "block",
                    "html",
                    json!({"member":label,"element":format!("{block:?}"),"order":i}),
                );
                pending.clear()
            }
            block = this;
            pending.push_str(t);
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
                            review(
                                &mut p,
                                "Image resource unavailable",
                                json!({"member":label,"element":i}),
                            );
                        }
                    }
                }
            }
        }
    }
    span(
        &mut p,
        &pending,
        "block",
        "html",
        json!({"member":label,"element":format!("{block:?}")}),
    );
    if p.spans.is_empty() {
        review(
            &mut p,
            "No textual narrative in markup",
            json!({"member":label}),
        );
    }
    Ok(p)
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
        let sections = body
            .children()
            .filter(|n| n.is_element() && n.tag_name().name() == "section")
            .collect::<Vec<_>>();
        if sections.is_empty() {
            chapters.push(body)
        } else {
            chapters.extend(sections)
        }
    }
    let total = chapters.len();
    sel.check(total)?;
    let mut pages = vec![];
    for (i, sec) in chapters.into_iter().enumerate() {
        if !sel.contains(i + 1) {
            continue;
        }
        let mut page = SourcePage::new(i + 1, format!("fb2:section:{}", i + 1));
        for n in sec.descendants().filter(|n| n.is_element()) {
            let loc = json!({"section":i+1,"element":n.tag_name().name(),"byte_range":[n.range().start,n.range().end],"id":n.attribute("id")});
            match n.tag_name().name() {
                "p" | "v" | "subtitle" | "text-author" => {
                    let t = n
                        .descendants()
                        .filter(|c| c.is_text())
                        .filter_map(|c| c.text())
                        .collect::<String>();
                    span(&mut page, &t, "paragraph", "fb2", loc);
                }
                "image" => {
                    let id = n
                        .attributes()
                        .find(|a| a.name() == "href")
                        .map(|a| a.value().trim_start_matches('#'))
                        .context("FB2 image lacks a local binding")?;
                    let b = images
                        .get(id)
                        .context("Missing FB2 illustration")?
                        .text()
                        .unwrap_or("");
                    let data = STANDARD.decode(b.split_whitespace().collect::<String>())?;
                    ensure!(
                        data.len() as u64 <= MAX_ENTRY,
                        "FB2 illustration exceeds size limit"
                    );
                    inline_image(&mut page, out, &data, loc)?;
                }
                _ => {}
            }
        }
        if page.spans.is_empty() {
            review(
                &mut page,
                "No narrative text in section",
                json!({"section":i+1}),
            );
        }
        pages.push(page);
    }
    Ok((total, pages))
}
