//! Select the final, visible Word content before assigning spans and reviews.
use super::*;
use roxmltree::NodeId;

const MC: &str = "http://schemas.openxmlformats.org/markup-compatibility/2006";
const WORD: &str = "http://schemas.openxmlformats.org/wordprocessingml/2006/main";
const STRICT_WORD: &str = "http://purl.oclc.org/ooxml/wordprocessingml/main";

fn supported_choice(choice: Node<'_, '_>) -> bool {
    let Some(requires) = choice.attribute("Requires") else {
        return false;
    };
    !requires.trim().is_empty()
        && requires.split_ascii_whitespace().all(|prefix| {
            matches!(
                choice.lookup_namespace_uri(Some(prefix)),
                Some(
                    WORD | STRICT_WORD
                        | VML
                        | "http://schemas.microsoft.com/office/word/2010/wordprocessingShape"
                        | "http://schemas.microsoft.com/office/word/2010/wordprocessingGroup"
                        | "http://schemas.openxmlformats.org/drawingml/2006/main"
                        | "http://schemas.openxmlformats.org/drawingml/2006/picture"
                        | "http://schemas.openxmlformats.org/drawingml/2006/wordprocessingDrawing"
                )
            )
        })
}

fn omitted(node: Node<'_, '_>) -> bool {
    if !matches!(
        node.tag_name().namespace(),
        Some(WORD | STRICT_WORD | "urn:w") | None
    ) {
        return false;
    }
    match node.tag_name().name() {
        "del" | "moveFrom" | "pPr" | "rPr" => true,
        "r" => node
            .children()
            .filter(|child| tag(*child, "rPr"))
            .flat_map(|p| p.children())
            .any(|prop| {
                tag(prop, "vanish")
                    && !prop
                        .attributes()
                        .any(|a| a.name() == "val" && matches!(a.value(), "0" | "false" | "off"))
            }),
        _ => false,
    }
}

#[derive(Default)]
pub(super) struct Content {
    hidden: HashSet<NodeId>,
    skip_picture: HashSet<NodeId>,
    pub(super) unresolved: HashSet<NodeId>,
}

impl Content {
    pub(super) fn select(
        doc: &roxmltree::Document<'_>,
        key: &str,
        entries: &Entries,
        rels: &HashMap<String, Relationship>,
    ) -> Self {
        let mut content = Self::default();
        let mut previews = HashMap::new();
        for node in doc.descendants().filter(|n| n.is_element()) {
            if node
                .parent()
                .is_some_and(|p| content.hidden.contains(&p.id()))
                || omitted(node)
            {
                content.hidden.insert(node.id());
                continue;
            }
            if content.hidden.contains(&node.id()) {
                continue;
            }
            if node.has_tag_name((MC, "AlternateContent")) {
                let selected = node
                    .children()
                    .find(|n| n.has_tag_name((MC, "Choice")) && supported_choice(*n))
                    .or_else(|| node.children().find(|n| n.has_tag_name((MC, "Fallback"))));
                if selected.is_none() {
                    content.unresolved.insert(node.id());
                }
                for branch in node
                    .children()
                    .filter(|n| n.is_element() && Some(*n) != selected)
                {
                    content.hidden.insert(branch.id());
                }
            }
            if tag(node, "svgBlip")
                && let Some(parent) = node.ancestors().find(|n| tag(*n, "blip"))
            {
                // The two relations describe one drawing. Prefer the readable
                // raster copy, otherwise retain the vector for visual review.
                let vector = image_relation(node)
                    .is_some_and(|id| resolve_image(entries, key, rels, id).is_ok());
                // A valid header can hide a corrupt pixel stream. Only decode
                // paired previews, once per member, after the dimension check.
                let raster = vector
                    && image_relation(parent)
                        .and_then(|id| resolve_image(entries, key, rels, id).ok())
                        .is_some_and(|(member, bytes)| {
                            *previews.entry(member).or_insert_with(|| {
                                media::metadata(bytes).is_ok()
                                    && image::load_from_memory(bytes).is_ok()
                            })
                        });
                let skip = if vector && !raster { parent } else { node };
                content.skip_picture.insert(skip.id());
            }
        }
        content
    }

    pub(super) fn includes(&self, node: Node<'_, '_>) -> bool {
        !self.hidden.contains(&node.id()) && !self.skip_picture.contains(&node.id())
    }
}
