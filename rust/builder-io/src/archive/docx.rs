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
        let paragraphs: Vec<_> = d.descendants().filter(|n| tag(*n, "p")).collect();
        let ordinals: HashMap<_, _> = paragraphs
            .iter()
            .enumerate()
            .map(|(index, paragraph)| (paragraph.id(), index + 1))
            .collect();
        let mut uncertain_order = Vec::new();
        let mut paragraphs_in_order = document_order::Paragraphs::default();
        for (j, p) in paragraphs.into_iter().enumerate() {
            let mut para = String::new();
            let kind = if key == DOCUMENT { "paragraph" } else { "note" };
            let mut locator = json!({"part":key,"paragraph":j+1});
            let anchor = containing_paragraph(p);
            if let Some(anchor) = anchor {
                locator["anchor_paragraph"] = json!(
                    ordinals
                        .get(&anchor.id())
                        .context("Missing DOCX text box anchor")?
                );
                locator["byte_range"] = json!([p.range().start, p.range().end]);
            }
            let first_span = page.spans.len();
            for n in p
                .descendants()
                .filter(|n| n.is_element() && containing_paragraph(*n) == Some(p))
            {
                match n.tag_name().name() {
                    "t" => para.push_str(n.text().unwrap_or("")),
                    "tab" => para.push('\t'),
                    "br" | "cr" => para.push('\n'),
                    "footnoteReference" | "endnoteReference" => {
                        let id = n
                            .attributes()
                            .find(|a| a.name() == "id")
                            .map(|a| a.value())
                            .unwrap_or("?");
                        para.push_str(&format!(" [{id}]"));
                    }
                    "blip" | "svgBlip" | "imagedata" => {
                        paragraphs_in_order.text(&mut page, &para, kind, "ooxml", locator.clone());
                        para.clear();
                        if let Some(id) = image_relation(n) {
                            let mut loc = json!({"part":key,"paragraph":j+1,"relationship":id,"markup":n.tag_name().name()});
                            match resolve_image(entries, key, &rels, id) {
                                Ok((member, bytes)) => {
                                    loc["member"] = json!(member);
                                    documents::inline_image(&mut page, out, bytes, loc)?;
                                }
                                Err(_) => document_order::review_image(
                                    &mut page,
                                    "Inspect the unavailable DOCX illustration",
                                    loc,
                                ),
                            }
                        } else {
                            document_order::review_image(
                                &mut page,
                                "Inspect the unsupported DOCX picture markup",
                                json!({"part":key,"paragraph":j+1,"markup":n.tag_name().name()}),
                            );
                        }
                    }
                    _ => {}
                }
            }
            paragraphs_in_order.text(&mut page, &para, kind, "ooxml", locator.clone());
            paragraphs_in_order.finish();
            if page.spans.len() > first_span
                && anchor.is_some_and(|anchor| ambiguous_text_box(p, anchor))
            {
                uncertain_order.push(locator);
            }
        }
        if !uncertain_order.is_empty() {
            review(
                &mut page,
                "Verify the reading order of the anchored DOCX text boxes",
                json!({"scope":"text_reading_order","part":key,"text_boxes":uncertain_order}),
            );
        }
        documents::review_document_images(
            &mut page,
            "Empty or unsupported DOCX part",
            json!({"part":key}),
        );
        pages.push(page)
    }
    let mut inventory = Inventory::default();
    collect_references(entries, out, &mut inventory)?;
    Ok((total, pages, inventory.finish()))
}

fn containing_paragraph<'a, 'input>(node: Node<'a, 'input>) -> Option<Node<'a, 'input>> {
    std::iter::successors(node.parent(), |parent| parent.parent()).find(|node| tag(*node, "p"))
}

fn ambiguous_text_box<'a, 'input>(paragraph: Node<'a, 'input>, anchor: Node<'a, 'input>) -> bool {
    let mut has_text_box = false;
    let mut floating = false;
    for node in std::iter::successors(paragraph.parent(), |parent| parent.parent())
        .take_while(|node| *node != anchor)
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
    // The initial reading places an inline text box after its containing paragraph.
    // Following text or floating placement needs an explicit reading-order decision.
    has_text_box
        && (floating
            || anchor.descendants().any(|node| {
                tag(node, "t")
                    && node.range().start >= paragraph.range().end
                    && containing_paragraph(node) == Some(anchor)
                    && node.text().is_some_and(|text| !text.trim().is_empty())
            }))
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
