mod visible;
use super::*;
use references::{Inventory, member_target, visual_xml};
use roxmltree::Node;

const DOCUMENT: &str = "word/document.xml";
const OFFICE_REL: &str = "http://schemas.openxmlformats.org/officeDocument/2006/relationships/";
const STRICT_REL: &str = "http://purl.oclc.org/ooxml/officeDocument/relationships/";
const OFFICE_VML: &str = "urn:schemas-microsoft-com:office:office";
const VML: &str = "urn:schemas-microsoft-com:vml";

pub(super) fn ingest(entries: &Entries, out: &Path, sel: Selection) -> Result<ArchiveContents> {
    let mut parts = vec![DOCUMENT];
    for p in ["word/footnotes.xml", "word/endnotes.xml"] {
        if entries.0.contains_key(p) {
            parts.push(p)
        }
    }
    let total = parts.len();
    sel.check(total)?;
    let mut pages = vec![];
    for (i, key) in parts.into_iter().enumerate() {
        if !sel.contains(i + 1) {
            continue;
        }
        let d = xml(entries.get(key)?)?;
        let mut page = SourcePage::new(i + 1, key);
        let rels = relationships(entries, key)?;
        let filtered = read_paragraphs(&d, key, entries, &rels, out, &mut page)?;
        documents::review_document_images(
            &mut page,
            "Empty or unsupported DOCX part",
            json!({"part":key}),
        );
        if filtered {
            // The old paragraph or image ordinal may now refer to another item.
            documents::bind_review_evidence(&mut page)?;
        }
        pages.push(page)
    }
    let mut inventory = Inventory::default();
    collect_references(entries, out, &mut inventory)?;
    Ok((total, pages, inventory.finish()))
}

struct Paragraph {
    locator: Value,
    fragments: document_order::Paragraphs,
    floating: bool,
    has_content: bool,
}

impl Paragraph {
    fn flush(&mut self, page: &mut SourcePage, text: &mut String, kind: &str) {
        if !text.trim().is_empty() {
            self.fragments
                .text(page, text, kind, "ooxml", self.locator.clone());
            self.has_content = true;
        }
        text.clear();
    }
}

fn read_paragraphs(
    document: &roxmltree::Document<'_>,
    key: &str,
    entries: &Entries,
    rels: &HashMap<String, Relationship>,
    out: &Path,
    page: &mut SourcePage,
) -> Result<bool> {
    let content = visible::Content::select(document, key, entries, rels);
    let mut filtered = false;
    let nodes: Vec<_> = document.descendants().filter(|n| tag(*n, "p")).collect();
    let ordinals: HashMap<_, _> = nodes.iter().enumerate().map(|(i, p)| (p.id(), i)).collect();
    // Reserve the same IDs for native paragraphs even if an inner paragraph speaks first.
    let nonempty: HashSet<_> = document
        .descendants()
        .filter(|n| content.includes(*n))
        .filter(|n| {
            tag(*n, "t") && n.text().is_some_and(|s| !s.trim().is_empty())
                || tag(*n, "footnoteReference")
                || tag(*n, "endnoteReference")
                || tag(*n, "noBreakHyphen")
                || tag(*n, "softHyphen")
        })
        .filter_map(containing_paragraph)
        .map(|p| p.id())
        .collect();
    let mut number = 0;
    let mut paragraphs = Vec::with_capacity(nodes.len());
    for (i, p) in nodes.into_iter().enumerate() {
        let mut locator = json!({"part":key,"paragraph":i+1});
        let anchor = containing_paragraph(p);
        if let Some(anchor) = anchor {
            locator["anchor_paragraph"] = json!(ordinals[&anchor.id()] + 1);
            locator["byte_range"] = json!([p.range().start, p.range().end]);
        }
        paragraphs.push(Paragraph {
            locator,
            fragments: document_order::Paragraphs::following(number),
            floating: anchor.is_some() && floating_text_box(p),
            has_content: false,
        });
        number += usize::from(nonempty.contains(&p.id()));
    }
    let kind = if key == DOCUMENT { "paragraph" } else { "note" };
    let mut current: Option<usize> = None;
    let mut text = String::new();
    for n in document.descendants().filter(|n| n.is_element()) {
        let markup = n.tag_name().name();
        let unresolved = content.unresolved.contains(&n.id());
        let picture = unresolved || matches!(markup, "blip" | "svgBlip" | "imagedata");
        if !picture
            && !matches!(
                markup,
                "t" | "tab"
                    | "br"
                    | "cr"
                    | "footnoteReference"
                    | "endnoteReference"
                    | "noBreakHyphen"
                    | "softHyphen"
            )
        {
            continue;
        }
        if !content.includes(n) {
            filtered = true;
            continue;
        }
        filtered |= unresolved;
        let Some(p) = containing_paragraph(n) else {
            if unresolved {
                if let Some(last) = current {
                    paragraphs[last].flush(page, &mut text, kind);
                }
                document_order::review_image(
                    page,
                    "Inspect unsupported Word alternate content",
                    json!({"part":key,"byte_range":[n.range().start,n.range().end]}),
                );
            }
            continue;
        };
        if !picture && !nonempty.contains(&p.id()) {
            continue;
        }
        let i = ordinals[&p.id()];
        if current != Some(i) {
            if let Some(last) = current {
                paragraphs[last].flush(page, &mut text, kind);
            }
            current = Some(i);
        }
        let paragraph = &mut paragraphs[i];
        match markup {
            "t" => text.push_str(n.text().unwrap_or("")),
            "tab" => text.push('\t'),
            "br" | "cr" => text.push('\n'),
            "noBreakHyphen" => text.push('\u{2011}'),
            "softHyphen" => text.push('\u{00ad}'),
            "footnoteReference" | "endnoteReference" => {
                let id = n
                    .attributes()
                    .find(|a| a.name() == "id")
                    .map(|a| a.value())
                    .unwrap_or("?");
                text.push_str(&format!(" [{id}]"));
            }
            _ => {
                paragraph.flush(page, &mut text, kind);
                paragraph.has_content = true;
                let mut loc = json!({"part":key,"paragraph":i+1,"markup":markup});
                if unresolved {
                    loc["byte_range"] = json!([n.range().start, n.range().end]);
                    document_order::review_image(
                        page,
                        "Inspect unsupported Word alternate content",
                        loc,
                    );
                } else if let Some(id) = image_relation(n) {
                    loc["relationship"] = json!(id);
                    match resolve_image(entries, key, rels, id) {
                        Ok((member, bytes)) => {
                            loc["member"] = json!(member);
                            documents::inline_image(page, out, bytes, loc)?;
                        }
                        Err(_) => document_order::review_image(
                            page,
                            "Inspect the unavailable DOCX illustration",
                            loc,
                        ),
                    }
                } else {
                    document_order::review_image(
                        page,
                        "Inspect the unsupported DOCX picture markup",
                        loc,
                    );
                }
            }
        }
    }
    if let Some(last) = current {
        paragraphs[last].flush(page, &mut text, kind);
    }
    let uncertain: Vec<_> = paragraphs
        .into_iter()
        .filter(|p| p.floating && p.has_content)
        .map(|p| p.locator)
        .collect();
    if !uncertain.is_empty() {
        review(
            page,
            "Verify the reading order of the anchored DOCX text boxes",
            json!({"scope":"text_reading_order","part":key,"text_boxes":uncertain}),
        );
    }
    Ok(filtered)
}

fn containing_paragraph<'a, 'input>(node: Node<'a, 'input>) -> Option<Node<'a, 'input>> {
    std::iter::successors(node.parent(), |parent| parent.parent()).find(|node| tag(*node, "p"))
}

fn floating_text_box(paragraph: Node<'_, '_>) -> bool {
    let mut has_text_box = false;
    let mut floating = false;
    for node in std::iter::successors(paragraph.parent(), |parent| parent.parent())
        .filter(|n| n.is_element())
    {
        has_text_box |= tag(node, "txbxContent");
        floating |= tag(node, "anchor")
            || node.tag_name().namespace() == Some(VML)
                && node.attribute("style").is_some_and(|style| {
                    style
                        .split(';')
                        .filter_map(|entry| entry.split_once(':'))
                        .any(|(name, value)| {
                            name.trim().eq_ignore_ascii_case("position")
                                && !value.trim().eq_ignore_ascii_case("static")
                        })
                });
    }
    has_text_box && floating
}

fn collect_references(entries: &Entries, out: &Path, inventory: &mut Inventory) -> Result<()> {
    let Ok(document) = entries.get(DOCUMENT).and_then(visual_xml) else {
        return inventory.unresolved(
            "Inspect the original DOCX for headers and footers",
            json!({"part":DOCUMENT}),
        );
    };
    let mut references = document
        .descendants()
        .filter(|node| tag(*node, "headerReference") || tag(*node, "footerReference"))
        .peekable();
    if references.peek().is_none() {
        return Ok(());
    }
    let Ok(rels) = relationships(entries, DOCUMENT) else {
        return inventory.unresolved(
            "Inspect the original DOCX header and footer relationships",
            json!({"part":DOCUMENT}),
        );
    };
    let mut visited = HashSet::new();
    for node in references {
        if inventory.at_limit() {
            break;
        }
        let (role, kind, root) = if tag(node, "headerReference") {
            ("docx_header", "header", "hdr")
        } else {
            ("docx_footer", "footer", "ftr")
        };
        let id = relationship_attribute(node, "id");
        let mut locator = json!({"role":role,"owner_part":DOCUMENT,"owner_relationship":id});
        let resolved = id
            .and_then(|id| rels.get(id))
            .and_then(|rel| rel.target(DOCUMENT, kind).ok());
        let Some(part) = resolved else {
            inventory.unresolved(
                "The DOCX header or footer has no available local relationship",
                locator,
            )?;
            continue;
        };
        if !visited.insert((role, part.clone())) {
            continue;
        }
        locator["part"] = json!(part);
        let Ok(markup) = entries.get(&part).and_then(visual_xml) else {
            inventory.unresolved("Inspect the original DOCX header or footer markup", locator)?;
            continue;
        };
        if !tag(markup.root_element(), root) {
            inventory.unresolved(
                "The DOCX header or footer refers to an unexpected document part",
                locator,
            )?;
            continue;
        }
        collect_part_images(entries, out, &part, &markup, locator, inventory)?;
    }
    Ok(())
}

fn collect_part_images(
    entries: &Entries,
    out: &Path,
    part: &str,
    markup: &roxmltree::Document<'_>,
    locator: Value,
    inventory: &mut Inventory,
) -> Result<()> {
    let mut images = markup
        .descendants()
        .filter(|node| tag(*node, "blip") || tag(*node, "svgBlip") || tag(*node, "imagedata"))
        .peekable();
    if images.peek().is_none() {
        return Ok(());
    }
    let Ok(rels) = relationships(entries, part) else {
        return inventory.unresolved(
            "Inspect the original DOCX illustration relationships",
            locator,
        );
    };
    for node in images {
        if inventory.at_limit() {
            break;
        }
        let id = image_relation(node);
        let mut source = locator.clone();
        source["relationship"] = json!(id);
        source["markup"] = json!(node.tag_name().name());
        source["byte_range"] = json!([node.range().start, node.range().end]);
        if let Some(member) = id
            .and_then(|id| rels.get(id))
            .and_then(|rel| rel.target(part, "image").ok())
        {
            inventory.member_image(entries, out, &member, None, source)?;
        } else {
            inventory.unresolved(
                "The DOCX illustration has no available local image relationship",
                source,
            )?;
        }
    }
    Ok(())
}

fn resolve_image<'a>(
    entries: &'a Entries,
    part: &str,
    rels: &HashMap<String, Relationship>,
    id: &str,
) -> Result<(String, &'a [u8])> {
    let rel = rels.get(id).context("Missing DOCX image relationship")?;
    let member = rel.target(part, "image")?;
    let bytes = entries.get(&member)?;
    Ok((member, bytes))
}

fn image_relation<'a>(node: Node<'a, '_>) -> Option<&'a str> {
    if tag(node, "imagedata") {
        relationship_attribute(node, "id")
            .or_else(|| node.attribute((OFFICE_VML, "relid")))
            .filter(|id| id.len() <= 256)
    } else {
        relationship_attribute(node, "embed").or_else(|| relationship_attribute(node, "link"))
    }
}

fn relationship_attribute<'a>(node: Node<'a, '_>, name: &str) -> Option<&'a str> {
    node.attribute((OFFICE_REL.trim_end_matches('/'), name))
        .or_else(|| node.attribute((STRICT_REL.trim_end_matches('/'), name)))
        .or_else(|| {
            node.attributes()
                .find(|attr| attr.name() == name)
                .map(|attr| attr.value())
        })
        .filter(|id| id.len() <= 256)
}

struct Relationship {
    target: String,
    relation_type: String,
    external: bool,
}

impl Relationship {
    fn target(&self, parent: &str, kind: &str) -> Result<String> {
        ensure!(!self.external, "External DOCX relationship");
        let name = self
            .relation_type
            .strip_prefix(OFFICE_REL)
            .or_else(|| self.relation_type.strip_prefix(STRICT_REL));
        ensure!(
            name == Some(kind) || kind == "image" && self.relation_type.is_empty(),
            "Unexpected DOCX relationship type"
        );
        if let Some(path) = self.target.strip_prefix('/') {
            member_target("", path)
        } else {
            member_target(parent, &self.target)
        }
    }
}

fn relationships(entries: &Entries, part: &str) -> Result<HashMap<String, Relationship>> {
    let (parent, name) = part.rsplit_once('/').unwrap_or(("", part));
    let prefix = if parent.is_empty() {
        "".into()
    } else {
        format!("{parent}/")
    };
    let path = format!("{prefix}_rels/{name}.rels");
    let mut relationships = HashMap::new();
    let Some(bytes) = entries.0.get(&path) else {
        return Ok(relationships);
    };
    let doc = visual_xml(bytes)?;
    for node in doc.descendants().filter(|node| tag(*node, "Relationship")) {
        let Some(id) = node.attribute("Id").filter(|id| id.len() <= 256) else {
            continue;
        };
        let target = node
            .attribute("Target")
            .filter(|target| target.len() <= 4096)
            .unwrap_or("");
        let relation_type = node
            .attribute("Type")
            .filter(|kind| kind.len() <= 256)
            .unwrap_or("");
        ensure!(
            relationships
                .insert(
                    id.into(),
                    Relationship {
                        target: target.into(),
                        relation_type: relation_type.into(),
                        external: node
                            .attribute("TargetMode")
                            .is_some_and(|mode| mode.eq_ignore_ascii_case("external")),
                    }
                )
                .is_none(),
            "Duplicate DOCX relationship ID"
        );
    }
    Ok(relationships)
}
