//! Static reading order in standalone HTML and EPUB spine documents.
use scraper::ElementRef;
use serde_json::{Value, json};

pub(super) fn block_element(name: &str) -> bool {
    matches!(
        name,
        "body"
            | "main"
            | "article"
            | "section"
            | "aside"
            | "nav"
            | "header"
            | "footer"
            | "address"
            | "div"
            | "p"
            | "pre"
            | "blockquote"
            | "figure"
            | "figcaption"
            | "h1"
            | "h2"
            | "h3"
            | "h4"
            | "h5"
            | "h6"
            | "li"
            | "dl"
            | "dt"
            | "dd"
            | "caption"
            | "th"
            | "td"
            | "summary"
            | "details"
    )
}

pub(super) fn is_svg(el: ElementRef<'_>) -> bool {
    let namespace: &str = el.value().name.ns.as_ref();
    namespace == "http://www.w3.org/2000/svg"
}

fn inert(el: ElementRef<'_>) -> bool {
    let value = el.value();
    value.attr("hidden").is_some()
        || matches!(
            value.name(),
            "script" | "style" | "head" | "template" | "noscript"
        )
        || (is_svg(el)
            && matches!(
                value.name(),
                "title" | "desc" | "defs" | "metadata" | "symbol"
            ))
}

pub(super) fn outside_narrative(el: ElementRef<'_>) -> bool {
    inert(el) || matches!(el.value().name(), "rt" | "rp" | "rtc")
}

pub(super) fn image_link(el: ElementRef<'_>) -> Option<&str> {
    let value = el.value();
    if value.name() == "use" {
        // Resolving a drawing instance requires an SVG renderer.
        return None;
    }
    if value.name() == "img" {
        return value
            .attr("src")
            .or_else(|| value.attr("href"))
            .or_else(|| value.attr("xlink:href"));
    }
    // html5ever expands XLink into a namespace and a local name. attr() only
    // searches unqualified names. SVG 2 gives the ordinary href precedence.
    value
        .attr("href")
        .or_else(|| {
            value
                .attrs
                .iter()
                .find(|(key, _)| {
                    let namespace: &str = key.ns.as_ref();
                    let local: &str = key.local.as_ref();
                    namespace == "http://www.w3.org/1999/xlink" && local == "href"
                })
                .map(|(_, v)| &**v)
        })
        .or_else(|| value.attr("xlink:href"))
        .or_else(|| value.attr("src"))
}

fn visible_annotation(part: ElementRef<'_>) -> String {
    part.descendants()
        .filter_map(|n| {
            let text: &str = n.value().as_text()?;
            (!n.ancestors().filter_map(ElementRef::wrap).any(inert)).then_some(text)
        })
        .collect()
}

pub(super) fn ruby_evidence(ruby: ElementRef<'_>, element: usize) -> Option<Value> {
    let mut annotations = Vec::new();
    let mut fallback = Vec::new();
    for part in ruby.descendants().filter_map(ElementRef::wrap) {
        if inert(part)
            || part.ancestors().filter_map(ElementRef::wrap).any(inert)
            || part
                .ancestors()
                .filter_map(ElementRef::wrap)
                .find(|ancestor| ancestor.value().name() == "ruby")
                .is_none_or(|owner| owner.id() != ruby.id())
        {
            continue;
        }
        match part.value().name() {
            "rt" => annotations.push(visible_annotation(part)),
            "rp" => fallback.push(visible_annotation(part)),
            "rtc"
                if !part
                    .descendants()
                    .filter_map(ElementRef::wrap)
                    .any(|nested| nested.value().name() == "rt") =>
            {
                annotations.push(visible_annotation(part));
            }
            _ => {}
        }
    }
    // An annotation whose entire contents are hidden has no reading to review.
    annotations.retain(|text| !text.trim().is_empty());
    fallback.retain(|text| !text.trim().is_empty());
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
                .any(outside_narrative))
            .then_some(text)
        })
        .collect::<String>();
    Some(json!({"element":element,"base":base,"annotations":annotations,"fallback":fallback}))
}
