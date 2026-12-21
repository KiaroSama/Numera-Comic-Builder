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
    if value.name() == "object" {
        return value.attr("data");
    }
    if value.name() == "svg" {
        return None;
    }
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

pub(super) fn opaque_drawing(el: ElementRef<'_>) -> bool {
    let value = el.value();
    if value.name() == "object" {
        return value
            .attr("type")
            .is_some_and(|mime| mime.trim_ascii().to_ascii_lowercase().starts_with("image/"))
            || value.attr("data").is_some_and(|path| {
                let extension = super::extension(std::path::Path::new(
                    path.split(['?', '#']).next().unwrap_or(""),
                ));
                super::media::image_ext(&extension) || extension == "svg"
            });
    }
    value.name() == "svg"
        && is_svg(el)
        && el.descendants().filter_map(ElementRef::wrap).any(|part| {
            is_svg(part)
                && matches!(
                    part.value().name(),
                    "path" | "rect" | "circle" | "ellipse" | "line" | "polygon" | "polyline"
                )
                && !part
                    .ancestors()
                    .filter_map(ElementRef::wrap)
                    .any(outside_narrative)
                && !outside_narrative(part)
        })
}

fn visible_annotation(part: ElementRef<'_>) -> Option<String> {
    let mut visible = String::new();
    let mut hidden = false;
    for node in part.descendants() {
        let Some(text) = node.value().as_text() else {
            continue;
        };
        if node.ancestors().filter_map(ElementRef::wrap).any(inert) {
            hidden = true;
        } else {
            visible.push_str(text);
        }
    }
    // An explicit empty slot keeps later readings aligned with their bases.
    (!hidden || !visible.trim().is_empty()).then_some(visible)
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
            "rt" => annotations.extend(visible_annotation(part)),
            "rp" => fallback.extend(visible_annotation(part)),
            "rtc"
                if !part
                    .descendants()
                    .filter_map(ElementRef::wrap)
                    .any(|nested| nested.value().name() == "rt") =>
            {
                annotations.extend(visible_annotation(part));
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
                .any(outside_narrative))
            .then_some(text)
        })
        .collect::<String>();
    Some(json!({"element":element,"base":base,"annotations":annotations,"fallback":fallback}))
}

// roxmltree rejects even <!DOCTYPE html> by default. Skip a real declaration
// in the prolog. Never load a DTD or expand its entities.
fn xml_after_doctype(content: &str) -> Option<&str> {
    let mut rest = content.trim_start_matches('\u{feff}').trim_start();
    loop {
        rest = if let Some(comment) = rest.strip_prefix("<!--") {
            comment.split_once("-->")?.1.trim_start()
        } else if let Some(pi) = rest.strip_prefix("<?") {
            pi.split_once("?>")?.1.trim_start()
        } else {
            break;
        };
    }
    let Some(mut declaration) = rest.strip_prefix("<!DOCTYPE") else {
        return Some(content);
    };
    // Quotes can contain '>'. An internal subset can contain declarations,
    // comments and processing instructions with their own closing delimiters.
    let mut subset = false;
    while let Some(first) = declaration.chars().next() {
        declaration = match first {
            '"' | '\'' => declaration[1..].split_once(first)?.1,
            '<' if declaration.starts_with("<!--") => declaration[4..].split_once("-->")?.1,
            '<' if declaration.starts_with("<?") => declaration[2..].split_once("?>")?.1,
            '>' if !subset => return Some(&declaration[1..]),
            _ => {
                if matches!(first, '[' | ']') {
                    subset = first == '[';
                }
                &declaration[first.len_utf8()..]
            }
        };
    }
    None
}

// HTML's tree builder ignores the closing slash on non-void HTML elements.
// Expand only real empty XML elements, leaving comments, quotes and foreign
// content untouched. Use the ordinary tolerant reader for non-XML input.
pub(super) enum EmptyElements {
    Unchanged,
    Expanded(String),
    UnsafeFallback,
}

pub(super) fn expand_empty_elements(content: &str) -> EmptyElements {
    if !content.contains("/>") {
        return EmptyElements::Unchanged;
    }
    let Some(xml) = xml_after_doctype(content) else {
        return EmptyElements::UnsafeFallback;
    };
    let offset = content.len() - xml.len();
    let Ok(doc) = roxmltree::Document::parse(xml) else {
        return EmptyElements::UnsafeFallback;
    };
    let mut output = String::new();
    let mut point = offset;
    if offset != 0 {
        // The HTML tokenizer can mistake the end of an internal declaration
        // for the end of the doctype and emit the remaining subset as prose.
        output.push_str("<!DOCTYPE html>");
    }
    for node in doc.descendants().filter(|node| node.is_element()) {
        let name = node.tag_name();
        if !matches!(
            name.namespace(),
            None | Some("http://www.w3.org/1999/xhtml")
        ) || matches!(
            name.name(),
            "area"
                | "base"
                | "br"
                | "col"
                | "embed"
                | "hr"
                | "img"
                | "input"
                | "link"
                | "meta"
                | "param"
                | "source"
                | "track"
                | "wbr"
        ) {
            continue;
        }
        let range = node.range();
        let raw = &xml[range.clone()];
        if !raw.ends_with("/>") {
            continue;
        }
        let end = offset + range.end - 2;
        let Some(qualified) = raw[1..]
            .split(|c: char| c.is_ascii_whitespace() || c == '/')
            .next()
        else {
            return EmptyElements::UnsafeFallback;
        };
        output.push_str(&content[point..end]);
        output.push_str("></");
        output.push_str(qualified);
        output.push('>');
        point = offset + range.end;
    }
    if point == offset && offset == 0 {
        return EmptyElements::Unchanged;
    }
    output.push_str(&content[point..]);
    EmptyElements::Expanded(output)
}
