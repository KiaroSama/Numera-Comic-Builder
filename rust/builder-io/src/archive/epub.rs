use super::*;
use references::{Inventory, member_target, visual_xml};

const SVG: &str = "http://www.w3.org/2000/svg";
const XLINK: &str = "http://www.w3.org/1999/xlink";

pub(super) fn ingest(entries: &Entries, out: &Path, sel: Selection) -> Result<ArchiveContents> {
    if entries.0.contains_key("META-INF/encryption.xml") {
        let d = xml(entries.get("META-INF/encryption.xml")?)?;
        for alg in d
            .descendants()
            .filter(|n| tag(*n, "EncryptionMethod"))
            .filter_map(|n| n.attribute("Algorithm"))
        {
            ensure!(
                matches!(
                    alg,
                    "http://www.idpf.org/2008/embedding" | "http://ns.adobe.com/pdf/enc#RC"
                ),
                "DRM-protected EPUB content is unsupported"
            );
        }
    }
    let d = xml(entries.get("META-INF/container.xml")?)?;
    let opf = d
        .descendants()
        .find(|n| tag(*n, "rootfile"))
        .and_then(|n| n.attribute("full-path"))
        .context("EPUB container has no package")?;
    let package = xml(entries.get(opf)?)?;
    let mut manifest = HashMap::new();
    for (id, href) in package
        .descendants()
        .filter(|n| tag(*n, "item"))
        .filter_map(|item| Some((item.attribute("id")?, item.attribute("href")?)))
    {
        ensure!(
            manifest.insert(id, href).is_none(),
            "Duplicate EPUB manifest ID"
        );
    }
    let spine: Vec<_> = package
        .descendants()
        .filter(|n| tag(*n, "itemref"))
        .collect();
    let total = spine.len();
    sel.check(total)?;
    let mut pages = vec![];
    for (i, item) in spine.into_iter().enumerate() {
        if !sel.contains(i + 1) {
            continue;
        }
        let id = item
            .attribute("idref")
            .context("EPUB spine item lacks ID")?;
        let key = relative_target(
            opf,
            manifest
                .get(id)
                .context("EPUB spine target missing from manifest")?,
        )?;
        let bytes = entries.get(&key)?;
        if media::image_ext(&extension(Path::new(&key))) {
            let mut page = SourcePage::new(i + 1, &key);
            documents::inline_image(&mut page, out, bytes, json!({"spine":i+1,"member":key}))?;
            review(
                &mut page,
                "Image-only EPUB spine entry needs transcription or illustration review",
                json!({"spine":i+1,"member":key}),
            );
            pages.push(page);
        } else {
            let mut page = documents::html(bytes, &key, i + 1, out, |relative| {
                Ok(entries.get(relative)?.to_vec())
            })?;
            page.locator = format!("epub:spine:{}:{key}", i + 1);
            pages.push(page)
        }
    }
    let mut inventory = Inventory::default();
    collect_references(entries, out, opf, &package, &mut inventory)?;
    Ok((total, pages, inventory.finish()))
}

fn collect_references(
    entries: &Entries,
    out: &Path,
    opf: &str,
    package: &roxmltree::Document<'_>,
    inventory: &mut Inventory,
) -> Result<()> {
    let mut inspected_markup = HashSet::new();
    let mut legacy_ids = package
        .descendants()
        .filter(|n| tag(*n, "meta") && n.attribute("name") == Some("cover"))
        .filter_map(|n| n.attribute("content"))
        .collect::<std::collections::BTreeSet<_>>();
    for item in package.descendants().filter(|n| tag(*n, "item")) {
        if inventory.at_limit() {
            break;
        }
        let id = item.attribute("id").unwrap_or("");
        let legacy = legacy_ids.remove(id);
        let epub3 = item
            .attribute("properties")
            .is_some_and(|p| p.split_ascii_whitespace().any(|name| name == "cover-image"));
        let cover = legacy || epub3;
        let href = item.attribute("href").unwrap_or("");
        let mime = item.attribute("media-type");
        let ext = extension(Path::new(href.split(['?', '#']).next().unwrap_or("")));
        let image =
            mime.is_some_and(|m| m.starts_with("image/")) || media::image_ext(&ext) || ext == "svg";
        if !cover && !image {
            continue;
        }
        let locator = json!({
            "role": if cover { "epub_cover" } else { "epub_manifest_image" },
            "declaration": if epub3 { "epub3_cover_image" } else if legacy { "epub2_cover_meta" } else { "manifest" },
            "package": opf,
            "item_id": bounded_id(id),
        });
        let Ok(member) = member_target(opf, href) else {
            inventory.unresolved(
                "An EPUB illustration points to an unavailable or external member",
                locator,
            )?;
            continue;
        };
        if image {
            inventory.member_image(entries, out, &member, mime, locator)?;
        } else if inspected_markup.insert(member.clone()) {
            cover_markup(entries, out, &member, locator, inventory)?;
        }
    }
    for id in legacy_ids {
        if inventory.at_limit() {
            break;
        }
        inventory.unresolved(
            "The EPUB cover declaration has no matching manifest item",
            json!({"role":"epub_cover","declaration":"epub2_cover_meta","package":opf,"item_id":bounded_id(id)}),
        )?;
    }
    for reference in package
        .descendants()
        .filter(|n| tag(*n, "reference") && n.attribute("type") == Some("cover"))
    {
        if inventory.at_limit() {
            break;
        }
        let locator = json!({"role":"epub_cover","declaration":"epub2_guide","package":opf});
        let Ok(member) = member_target(opf, reference.attribute("href").unwrap_or("")) else {
            inventory.unresolved(
                "The EPUB cover guide points to an unavailable or external member",
                locator,
            )?;
            continue;
        };
        let ext = extension(Path::new(&member));
        if media::image_ext(&ext) || ext == "svg" {
            inventory.member_image(entries, out, &member, None, locator)?;
        } else if inspected_markup.insert(member.clone()) {
            cover_markup(entries, out, &member, locator, inventory)?;
        }
    }
    Ok(())
}

fn cover_markup(
    entries: &Entries,
    out: &Path,
    member: &str,
    mut locator: Value,
    inventory: &mut Inventory,
) -> Result<()> {
    locator["member"] = json!(member);
    let Ok(bytes) = entries.get(member) else {
        return inventory.unresolved("The EPUB cover markup is missing", locator);
    };
    let Ok(markup) = visual_xml(bytes) else {
        return inventory.unresolved("Inspect the original EPUB cover markup", locator);
    };
    let mut found = false;
    for node in markup.descendants().filter(|n| n.is_element()) {
        if inventory.at_limit() {
            return Ok(());
        }
        let mut source = locator.clone();
        let range = node.range();
        if node.has_tag_name((SVG, "svg"))
            && !node
                .ancestors()
                .skip(1)
                .any(|n| n.has_tag_name((SVG, "svg")))
        {
            source["byte_range"] = json!([range.start, range.end]);
            inventory.vector(out, &bytes[range], source)?;
            found = true;
            continue;
        }
        let link = match node.tag_name().name() {
            "img" => node.attribute("src"),
            "image" => node
                .attribute("href")
                .or_else(|| node.attribute((XLINK, "href"))),
            "object"
                if node
                    .attribute("type")
                    .is_some_and(|m| m.starts_with("image/")) =>
            {
                node.attribute("data")
            }
            _ => None,
        };
        if let Some(link) = link {
            found = true;
            source["cover_member"] = json!(member);
            source["byte_range"] = json!([range.start, range.end]);
            match member_target(member, link) {
                Ok(target) => {
                    inventory.member_image(entries, out, &target, node.attribute("type"), source)?
                }
                Err(_) => inventory.unresolved(
                    "The EPUB cover references an unavailable or external image",
                    source,
                )?,
            }
        }
    }
    if !found {
        inventory.unresolved(
            "No supported visual source was found in the EPUB cover markup",
            locator,
        )?;
    }
    Ok(())
}

fn bounded_id(id: &str) -> Option<&str> {
    (!id.is_empty() && id.len() <= 256).then_some(id)
}
