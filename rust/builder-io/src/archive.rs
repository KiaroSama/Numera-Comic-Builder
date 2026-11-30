use super::*;
use std::collections::{BTreeMap, HashMap};
use zip::ZipArchive;

pub(super) struct Entries(BTreeMap<String, Vec<u8>>);
impl Entries {
    pub fn get(&self, key: &str) -> Result<&[u8]> {
        self.0
            .get(key)
            .map(Vec::as_slice)
            .with_context(|| format!("Archive member is missing: {key}"))
    }
    fn parse(bytes: &[u8]) -> Result<Self> {
        let mut zip = ZipArchive::new(Cursor::new(bytes))?;
        ensure!(zip.len() <= 20_000, "Archive contains too many members");
        let mut all = BTreeMap::new();
        let mut folded = HashSet::new();
        let mut total = 0u64;
        for i in 0..zip.len() {
            let mut f = zip.by_index(i)?;
            let raw = f
                .name()
                .context("Invalid ZIP member filename")?
                .into_owned();
            ensure!(
                f.enclosed_name().is_some()
                    && !raw.contains(['\\', ':', '\0'])
                    && !raw.split('/').any(|p| p == ".."),
                "Unsafe archive path: {raw}"
            );
            ensure!(!f.encrypted(), "Encrypted archive members cannot be read");
            if f.is_dir() {
                continue;
            }
            ensure!(
                f.is_file() && f.unix_mode().is_none_or(|m| m & 0o170000 != 0o120000),
                "Archive contains a link or non-file entry"
            );
            ensure!(
                folded.insert(raw.to_lowercase()),
                "Duplicate or case-colliding archive member: {raw}"
            );
            ensure!(
                f.size() <= MAX_ENTRY && f.size() <= MAX_FILE - total,
                "Archive exceeds decompression bounds"
            );
            let limit = (MAX_FILE - total).min(MAX_ENTRY);
            let expected = f.size();
            let data = bounded(&mut f, limit)?;
            ensure!(
                data.len() as u64 == expected,
                "Invalid decompressed length for {raw}"
            );
            total += data.len() as u64;
            all.insert(raw, data);
        }
        Ok(Self(all))
    }
}
fn xml(bytes: &[u8]) -> Result<roxmltree::Document<'_>> {
    Ok(roxmltree::Document::parse(
        std::str::from_utf8(bytes)?.trim_start_matches('\u{feff}'),
    )?)
}
fn tag<'a, 'b>(n: roxmltree::Node<'a, 'b>, name: &str) -> bool {
    n.is_element() && n.tag_name().name() == name
}

pub(super) fn ingest(
    bytes: &[u8],
    ext: &str,
    out: &Path,
    sel: Selection,
) -> Result<(usize, Vec<SourcePage>)> {
    let entries = Entries::parse(bytes)?;
    match ext {
        "epub" => epub(&entries, out, sel),
        "docx" => docx(&entries, out, sel),
        _ => {
            let books = entries
                .0
                .keys()
                .filter(|p| p.to_ascii_lowercase().ends_with(".fb2"))
                .collect::<Vec<_>>();
            if ext == "zip" && !books.is_empty() {
                ensure!(books.len() == 1, "Archive has multiple FB2 books");
                return documents::fb2(entries.get(books[0])?, out, sel);
            }
            let names = entries
                .0
                .keys()
                .filter(|n| media::image_ext(&extension(Path::new(n))))
                .cloned()
                .collect::<Vec<_>>();
            ensure!(
                !names.is_empty(),
                "Archive contains no supported image pages or FB2 document"
            );
            let mut count = 0;
            let mut pages = vec![];
            for key in media::ordered(names, entries.0.get("order.json").map(Vec::as_slice))? {
                count +=
                    media::append_image(entries.get(&key)?, out, sel, &key, count, &mut pages)?;
            }
            Ok((count, pages))
        }
    }
}
fn epub(entries: &Entries, out: &Path, sel: Selection) -> Result<(usize, Vec<SourcePage>)> {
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
    for item in package.descendants().filter(|n| tag(*n, "item")) {
        if let (Some(id), Some(href)) = (item.attribute("id"), item.attribute("href")) {
            ensure!(
                manifest.insert(id, href).is_none(),
                "Duplicate EPUB manifest ID"
            );
        }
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
    Ok((total, pages))
}
fn docx(entries: &Entries, out: &Path, sel: Selection) -> Result<(usize, Vec<SourcePage>)> {
    let mut parts = vec!["word/document.xml"];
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
        let relpath = format!(
            "word/_rels/{}.rels",
            key.rsplit('/').next().context("Invalid DOCX part")?
        );
        let mut relmap = HashMap::new();
        if let Some(rel) = entries.0.get(&relpath) {
            let rd = xml(rel)?;
            for n in rd.descendants().filter(|n| tag(*n, "Relationship")) {
                if n.attribute("TargetMode") == Some("External") {
                    continue;
                }
                if let (Some(id), Some(t)) = (n.attribute("Id"), n.attribute("Target")) {
                    relmap.insert(id.to_owned(), t.to_owned());
                }
            }
        }
        for (j, p) in d.descendants().filter(|n| tag(*n, "p")).enumerate() {
            let mut para = String::new();
            for n in p.descendants().filter(|n| n.is_element()) {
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
                    "blip" => {
                        if let Some(id) = n
                            .attributes()
                            .find(|a| a.name() == "embed")
                            .map(|a| a.value())
                        {
                            let target = relmap.get(id).context("Missing image relationship")?;
                            let asset_path = relative_target(key, target)?;
                            documents::inline_image(
                                &mut page,
                                out,
                                entries.get(&asset_path)?,
                                json!({"part":key,"paragraph":j+1,"relationship":id,"member":asset_path}),
                            )?;
                        }
                    }
                    _ => {}
                }
            }
            let kind = if key == "word/document.xml" {
                "paragraph"
            } else {
                "note"
            };
            span(
                &mut page,
                &para,
                kind,
                "ooxml",
                json!({"part":key,"paragraph":j+1}),
            );
        }
        if page.spans.is_empty() && page.illustrations.is_empty() {
            review(
                &mut page,
                "Empty or unsupported DOCX part",
                json!({"part":key}),
            );
        }
        pages.push(page)
    }
    Ok((total, pages))
}
