use super::*;
use std::collections::{BTreeMap, HashMap};
use zip::ZipArchive;

mod docx;
mod epub;
mod references;

type ArchiveContents = (usize, Vec<SourcePage>, Vec<SourceReference>);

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
) -> Result<ArchiveContents> {
    let mut entries = Entries::parse(bytes)?;
    match ext {
        "epub" => epub::ingest(&entries, out, sel),
        "docx" => docx::ingest(&entries, out, sel),
        _ => {
            entries
                .0
                .retain(|name, data| !media::apple_double(name, data));
            let books = entries
                .0
                .keys()
                .filter(|p| p.to_ascii_lowercase().ends_with(".fb2"))
                .collect::<Vec<_>>();
            if ext == "zip" && !books.is_empty() {
                ensure!(books.len() == 1, "Archive has multiple FB2 books");
                let (count, pages) = documents::fb2(entries.get(books[0])?, out, sel)?;
                return Ok((count, pages, Vec::new()));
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
            // The archive digest stays fixed even if a reader upgrade changes
            // the page order. Bind every decision to its member and frame.
            for page in &mut pages {
                documents::bind_review_evidence(page)?;
            }
            Ok((count, pages, Vec::new()))
        }
    }
}
