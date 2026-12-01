use super::*;
use pdf_oxide::{
    PdfDocument,
    content::{Operator, parse_content_stream},
    object::Object,
};
use std::collections::BTreeSet;

const MAX_VISUAL_STREAM: usize = 512 * 1024;
const MAX_XOBJECT_NAMES: usize = 512;

pub(super) fn collect(doc: &PdfDocument, index: usize, page: &mut SourcePage) -> Result<()> {
    let observation = match observe(doc, index) {
        Ok(Some(observation)) => observation,
        Ok(None) => return Ok(()),
        Err(_) => "visual_inventory_unavailable",
    };
    let mut locator = page
        .geometry
        .clone()
        .context("PDF page geometry is missing")?;
    locator["page"] = json!(page.number);
    locator["scope"] = json!("pdf_visual_inventory");
    locator["observation"] = json!(observation);
    review(
        page,
        "Review the original PDF page for illustrations or other visual content",
        locator,
    );
    Ok(())
}

fn observe(doc: &PdfDocument, index: usize) -> Result<Option<&'static str>> {
    let content = doc.get_page_content_data(index)?;
    if content.len() > MAX_VISUAL_STREAM {
        return Ok(Some("visual_inventory_stream_limit"));
    }
    let mut names = BTreeSet::new();
    for operator in parse_content_stream(&content)? {
        match operator {
            Operator::Stroke
            | Operator::Fill
            | Operator::FillEvenOdd
            | Operator::CloseAndStroke
            | Operator::CloseFillStroke
            | Operator::FillStroke
            | Operator::FillStrokeEvenOdd
            | Operator::CloseFillStrokeEvenOdd
            | Operator::PaintShading { .. } => return Ok(Some("painted_graphics")),
            Operator::Do { name } => {
                names.insert(name);
                if names.len() > MAX_XOBJECT_NAMES {
                    return Ok(Some("visual_inventory_xobject_limit"));
                }
            }
            _ => {}
        }
    }
    if names.is_empty() {
        return Ok(None);
    }
    let page = doc.get_page(index)?;
    let resources = dictionary_entry(&page, "Resources")?;
    let resources = doc.resolve_object(resources)?;
    let objects = dictionary_entry(&resources, "XObject")?;
    let objects = doc.resolve_object(objects)?;
    let mut unsupported = false;
    for name in &names {
        let Some(object) = objects.as_dict().and_then(|d| d.get(name)) else {
            unsupported = true;
            continue;
        };
        // The native probe can identify a Form without decompressing its stream.
        if object
            .as_reference()
            .is_some_and(|id| doc.is_form_xobject(id))
        {
            return Ok(Some("form_xobject_or_unknown_subtype"));
        }
        if object.as_reference().is_none() {
            match dictionary_entry(object, "Subtype")
                .ok()
                .and_then(Object::as_name)
            {
                Some("Form") => return Ok(Some("form_xobject")),
                Some("Image") => {}
                _ => unsupported = true,
            }
        }
    }
    Ok(unsupported.then_some("unresolved_xobject"))
}

fn dictionary_entry<'a>(object: &'a Object, key: &str) -> Result<&'a Object> {
    object
        .as_dict()
        .and_then(|d| d.get(key))
        .context("PDF graphics resource is missing")
}
