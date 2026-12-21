//! Resolve one reading resource for every selected package spine occurrence.
use super::*;
use roxmltree::Node;

#[derive(Clone, Copy)]
pub(super) struct Item<'a> {
    pub href: &'a str,
    pub media_type: Option<&'a str>,
    fallback: Option<&'a str>,
}

#[derive(Clone, Copy, PartialEq, Eq)]
enum Kind {
    Xhtml,
    Html,
    Svg,
    Image,
    Other,
}

impl Item<'_> {
    fn kind(self) -> Kind {
        let ext = extension(Path::new(self.href.split(['?', '#']).next().unwrap_or("")));
        let media_type = self.media_type.map(mime_name);
        match media_type.as_deref() {
            Some("application/xhtml+xml") => Kind::Xhtml,
            Some("text/html") => Kind::Html,
            Some("image/svg+xml") => Kind::Svg,
            Some("image/png" | "image/jpeg" | "image/webp" | "image/bmp" | "image/tiff") => {
                Kind::Image
            }
            Some(name) if name.starts_with("image/") && self.fallback.is_none() => Kind::Image,
            Some(_) => Kind::Other,
            None if media::image_ext(&ext) => Kind::Image,
            None if ext == "svg" => Kind::Svg,
            None if ext == "xhtml" => Kind::Xhtml,
            None => Kind::Html,
        }
    }

    pub(super) fn image(self) -> bool {
        match self.media_type.map(mime_name) {
            Some(mime) => mime.starts_with("image/"),
            None => matches!(self.kind(), Kind::Image | Kind::Svg),
        }
    }
}

pub(super) fn mime_name(mime: &str) -> String {
    mime.split(';')
        .next()
        .unwrap_or("")
        .trim_ascii()
        .to_ascii_lowercase()
}

impl<'a> Item<'a> {
    pub(super) fn from_node(node: Node<'a, '_>) -> Self {
        Self {
            href: node.attribute("href").unwrap_or("").trim_ascii(),
            media_type: node.attribute("media-type").map(str::trim_ascii),
            fallback: node.attribute("fallback").map(str::trim_ascii),
        }
    }
}

// Scope lookup to OPF children. A metadata extension can use the same local names.
pub(super) fn items<'a, 'input: 'a>(
    root: Node<'a, 'input>,
    section: &'static str,
    name: &'static str,
) -> impl Iterator<Item = Node<'a, 'input>> {
    let ns = root.tag_name().namespace();
    root.children()
        .filter(move |n| tag(*n, section) && n.tag_name().namespace() == ns)
        .flat_map(|part| part.children())
        .filter(move |n| tag(*n, name) && n.tag_name().namespace() == ns)
}

fn resolve<'a>(manifest: &HashMap<&'a str, Item<'a>>, id: &str) -> Result<(Item<'a>, Kind, bool)> {
    let mut current = id;
    let mut visited = HashSet::new();
    loop {
        ensure!(
            visited.insert(current),
            "Cyclic EPUB manifest fallback at '{current}'"
        );
        let item = *manifest.get(current).with_context(|| {
            format!("EPUB spine or fallback target '{current}' missing from manifest")
        })?;
        let kind = item.kind();
        if kind != Kind::Other {
            return Ok((item, kind, current != id));
        }
        current = item.fallback.with_context(|| {
            format!("Unsupported EPUB spine resource '{current}' has no usable fallback")
        })?;
    }
}

pub(super) fn read(
    entries: &Entries,
    out: &Path,
    sel: Selection,
    opf: &str,
    package: &roxmltree::Document<'_>,
) -> Result<(usize, Vec<SourcePage>)> {
    let root = package.root_element();
    let mut manifest = HashMap::new();
    for node in items(root, "manifest", "item") {
        let (Some(id), Some(_)) = (node.attribute("id"), node.attribute("href")) else {
            continue;
        };
        let item = Item::from_node(node);
        ensure!(
            manifest.insert(id.trim_ascii(), item).is_none(),
            "Duplicate EPUB manifest ID"
        );
    }
    let spine: Vec<_> = items(root, "spine", "itemref").collect();
    let total = spine.len();
    sel.check(total)?;
    let mut pages = Vec::new();
    for (i, reference) in spine.into_iter().enumerate() {
        let number = i + 1;
        if !sel.contains(number) {
            continue;
        }
        let id = reference
            .attribute("idref")
            .context("EPUB spine item lacks ID")?
            .trim_ascii();
        let (item, kind, alternative) = resolve(&manifest, id)?;
        let key = member_target(opf, item.href)?;
        let bytes = entries.get(&key)?;
        let mut page = if kind == Kind::Image {
            let mut page = SourcePage::new(number, &key);
            documents::inline_image(&mut page, out, bytes, json!({"spine":number,"member":key}))?;
            documents::review_document_images(
                &mut page,
                documents::EPUB_SCAN,
                json!({"spine":number,"member":key}),
            );
            documents::bind_review_evidence(&mut page)?;
            page
        } else {
            let mut page =
                documents::html(bytes, &key, number, out, kind == Kind::Xhtml, |relative| {
                    Ok(entries.get(relative)?.to_vec())
                })?;
            page.locator = format!("epub:spine:{number}:{key}");
            page
        };
        if alternative {
            page.warnings.push(format!(
                "Read the EPUB fallback '{key}' for spine item '{id}'"
            ));
        }
        if reference.attribute("linear") == Some("no") {
            page.warnings.push(
                "This EPUB spine item is auxiliary content outside the primary reading order"
                    .into(),
            );
        }
        pages.push(page);
    }
    Ok((total, pages))
}
