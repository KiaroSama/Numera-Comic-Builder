use super::{Edition, Input};
use anyhow::{Context, Result, ensure};
use std::{
    fs::File,
    io::{Read, Seek, SeekFrom, Write},
};
use zip::{CompressionMethod, ZipWriter, write::SimpleFileOptions};

// XML 1.0 forbids some Unicode scalar values even as numeric references.
// Use references for legal whitespace so attribute and line normalization
// cannot change a reader's page label or image description.
fn escape(s: &str, field: &str) -> Result<String> {
    let mut result = String::with_capacity(s.len());
    for c in s.chars() {
        match c {
            '&' => result.push_str("&amp;"),
            '<' => result.push_str("&lt;"),
            '>' => result.push_str("&gt;"),
            '"' => result.push_str("&quot;"),
            '\'' => result.push_str("&apos;"),
            '\t' => result.push_str("&#9;"),
            '\n' => result.push_str("&#10;"),
            '\r' => result.push_str("&#13;"),
            '\u{20}'..='\u{d7ff}' | '\u{e000}'..='\u{fffd}' | '\u{10000}'..='\u{10ffff}' => {
                result.push(c)
            }
            _ => anyhow::bail!("{field} contains U+{:04X}, which XML 1.0 forbids", c as u32),
        }
    }
    Ok(result)
}

struct ArchiveWriter<'a> {
    zip: ZipWriter<&'a mut File>,
    entries: Vec<(String, String)>,
}
impl<'a> ArchiveWriter<'a> {
    fn new(out: &'a mut File) -> Self {
        Self {
            zip: ZipWriter::new(out),
            entries: Vec::new(),
        }
    }
    fn entry(&mut self, name: &str, size: u64) -> Result<()> {
        self.zip.start_file(
            name,
            SimpleFileOptions::default()
                .compression_method(CompressionMethod::Stored)
                .large_file(size >= u64::from(u32::MAX)),
        )?;
        Ok(())
    }
    fn put(&mut self, name: &str, bytes: &[u8]) -> Result<()> {
        self.entry(name, bytes.len() as u64)?;
        self.zip.write_all(bytes)?;
        self.entries
            .push((name.to_owned(), builder_render::raster::sha(bytes)));
        Ok(())
    }
    fn file(
        &mut self,
        name: &str,
        mut input: tempfile::SpooledTempFile,
        expected: &str,
    ) -> Result<()> {
        let size = input.seek(SeekFrom::End(0))?;
        input.rewind()?;
        self.entry(name, size)?;
        let digest = builder_render::raster::copy_hash(input, &mut self.zip)?;
        ensure!(digest == expected, "Archive page bytes differ: {name}");
        self.entries.push((name.to_owned(), digest));
        Ok(())
    }
    fn finish(self) -> Result<()> {
        verify_archive(self.zip.finish()?, &self.entries)
    }
}

fn verify_archive(out: &mut File, entries: &[(String, String)]) -> Result<()> {
    out.rewind()?;
    let mut zip = zip::ZipArchive::new(out)?;
    ensure!(zip.len() == entries.len(), "Archive entry count changed");
    for (index, (name, digest)) in entries.iter().enumerate() {
        let entry = zip.by_index(index)?;
        ensure!(
            entry.name()?.as_ref() == name.as_str()
                && entry.compression() == CompressionMethod::Stored,
            "Archive entry order or encoding differs: {name}"
        );
        ensure!(
            builder_render::raster::copy_hash(entry, std::io::sink())? == *digest,
            "Archive readback differs: {name}"
        );
    }
    Ok(())
}
fn read_metadata(zip: &mut zip::ZipArchive<&mut File>, name: &str) -> Result<String> {
    let mut data = String::new();
    zip.by_name(name)?.read_to_string(&mut data)?;
    Ok(data)
}

fn verify_cbz_order(out: &mut File, pages: usize) -> Result<()> {
    out.rewind()?;
    let mut zip = zip::ZipArchive::new(out)?;
    ensure!(
        zip.len() == pages + 1,
        "CBZ does not contain every approved page"
    );
    for i in 1..=pages {
        ensure!(
            zip.by_index(i - 1)?.name()?.as_ref() == format!("{i:06}.png"),
            "CBZ page order changed"
        );
    }
    let meta = read_metadata(&mut zip, "ComicInfo.xml")?;
    ensure!(
        meta.contains(&format!("<PageCount>{pages}</PageCount>")),
        "CBZ metadata page count changed"
    );
    Ok(())
}

fn next_link<'a>(text: &'a str, link: &str) -> Result<&'a str> {
    text.split_once(link)
        .map(|(_, rest)| rest)
        .with_context(|| format!("EPUB link missing or out of order: {link}"))
}

/// The XML is generated from a restricted, escaped template. Check the
/// generated links against the independent approved page count and order.
fn verify_epub_links(out: &mut File, pages: usize, direction: &str) -> Result<()> {
    out.rewind()?;
    let mut zip = zip::ZipArchive::new(out)?;
    ensure!(
        zip.len() == pages * 2 + 4,
        "EPUB does not contain every approved page"
    );
    {
        let first = zip.by_index(0)?;
        ensure!(
            first.name()?.as_ref() == "mimetype"
                && first.compression() == CompressionMethod::Stored,
            "EPUB mimetype must be first and stored"
        );
    }
    ensure!(
        read_metadata(&mut zip, "mimetype")? == "application/epub+zip",
        "Invalid EPUB mimetype"
    );
    let container = read_metadata(&mut zip, "META-INF/container.xml")?;
    ensure!(
        container.contains("full-path=\"EPUB/book.opf\""),
        "EPUB container does not link to the package"
    );
    let opf = read_metadata(&mut zip, "EPUB/book.opf")?;
    let nav = read_metadata(&mut zip, "EPUB/nav.xhtml")?;
    let manifest = opf
        .split_once("<manifest>")
        .and_then(|(_, tail)| tail.split_once("</manifest>"))
        .context("Missing EPUB manifest")?
        .0;
    let direction = if direction == "rtl" { "rtl" } else { "ltr" };
    let spine_opening = format!("<spine page-progression-direction=\"{direction}\">");
    let spine = opf
        .split_once(&spine_opening)
        .and_then(|(_, tail)| tail.split_once("</spine>"))
        .context("Missing EPUB spine or reading direction")?
        .0;
    ensure!(
        manifest.matches("<item ").count() == pages * 2 + 1
            && spine.matches("<itemref ").count() == pages
            && nav.matches("<a href=").count() == pages,
        "EPUB package, spine or navigation page count differs"
    );
    let mut manifest_tail = next_link(manifest, "<item id=\"nav\" href=\"nav.xhtml\"")?;
    let mut spine_tail = spine;
    let mut nav_tail = nav.as_str();
    for i in 1..=pages {
        let tag = format!("p{i:06}");
        manifest_tail = next_link(
            manifest_tail,
            &format!("<item id=\"{tag}\" href=\"pages/{tag}.xhtml\""),
        )?;
        manifest_tail = next_link(
            manifest_tail,
            &format!("<item id=\"i{i}\" href=\"images/{tag}.png\""),
        )?;
        spine_tail = next_link(spine_tail, &format!("<itemref idref=\"{tag}\"/>"))?;
        nav_tail = next_link(nav_tail, &format!("<a href=\"pages/{tag}.xhtml\">"))?;
        let html = read_metadata(&mut zip, &format!("EPUB/pages/{tag}.xhtml"))?;
        ensure!(
            html.contains(&format!("<img src=\"../images/{tag}.png\"")),
            "EPUB page image link differs: {tag}"
        );
        ensure!(
            zip.by_name(&format!("EPUB/images/{tag}.png")).is_ok(),
            "Missing EPUB image: {tag}"
        );
    }
    Ok(())
}

pub fn cbz(out: &mut File, book: &Input<'_>, edition: Edition) -> Result<()> {
    let title = escape(&book.data.title, "Book title")?;
    let mut z = ArchiveWriter::new(&mut *out);
    for (i, page) in book.data.pages.iter().enumerate() {
        z.file(
            &format!("{:06}.png", i + 1),
            book.asset(page, edition)?,
            book.asset_digest(page, edition),
        )?;
    }
    let meta = format!(
        "<?xml version=\"1.0\" encoding=\"UTF-8\"?><ComicInfo><Title>{}</Title><PageCount>{}</PageCount><LanguageISO>en</LanguageISO><Manga>{}</Manga></ComicInfo>",
        title,
        book.data.pages.len(),
        if book.data.reading_direction == "rtl" {
            "YesAndRightToLeft"
        } else {
            "No"
        }
    );
    z.put("ComicInfo.xml", meta.as_bytes())?;
    z.finish()?;
    verify_cbz_order(out, book.data.pages.len())
}
fn epub_modified(
    epoch: Result<String, std::env::VarError>,
    index_modified: Option<std::time::SystemTime>,
) -> Result<String> {
    use std::time::SystemTime;
    use time::{OffsetDateTime, format_description::parse_strftime_borrowed};

    let seconds = match epoch {
        Ok(raw) => raw.parse::<i64>()?,
        Err(_) => {
            let modified =
                index_modified.context("Read the approved book index modification time")?;
            match modified.duration_since(SystemTime::UNIX_EPOCH) {
                Ok(duration) => i64::try_from(duration.as_secs())?,
                Err(error) => {
                    let duration = error.duration();
                    -i64::try_from(duration.as_secs())? - i64::from(duration.subsec_nanos() != 0)
                }
            }
        }
    };
    let modified =
        OffsetDateTime::from_unix_timestamp(seconds).context("Invalid SOURCE_DATE_EPOCH")?;
    // Retain the timestamp range used by the previous chrono-based releases.
    ensure!(
        (-262_143..=262_142).contains(&modified.year()),
        "Invalid SOURCE_DATE_EPOCH"
    );
    let format = parse_strftime_borrowed("%Y-%m-%dT%H:%M:%SZ")?;
    Ok(modified.format(&format)?)
}

pub fn epub(
    out: &mut File,
    book: &Input<'_>,
    edition: Edition,
    index_modified: Option<std::time::SystemTime>,
    descriptions: &builder_delivery::EpubDescriptions,
) -> Result<()> {
    ensure!(
        !book.data.title.trim().is_empty(),
        "EPUB book title cannot be blank"
    );
    let title = escape(&book.data.title, "Book title")?;
    let mut z = ArchiveWriter::new(&mut *out);
    z.put("mimetype", b"application/epub+zip")?;
    z.put("META-INF/container.xml",br#"<?xml version="1.0" encoding="UTF-8"?><container xmlns="urn:oasis:names:tc:opendocument:xmlns:container" version="1.0"><rootfiles><rootfile full-path="EPUB/book.opf" media-type="application/oebps-package+xml"/></rootfiles></container>"#)?;
    let mut items = String::new();
    let mut spine = String::new();
    let mut navigation = String::new();
    for (i, page) in book.data.pages.iter().enumerate() {
        let n = i + 1;
        let tag = format!("p{n:06}");
        let name = if page.title.trim().is_empty() {
            format!("Page {n}")
        } else {
            escape(&page.title, &format!("Page {n} title"))?
        };
        let alt = descriptions
            .matching(page, edition.label(), "en", &book.data.reading_direction)
            .map(|text| escape(text, &format!("Page {n} description")))
            .transpose()?
            .unwrap_or_else(|| name.clone());
        let asset = book.asset(page, edition)?;
        z.file(
            &format!("EPUB/images/{tag}.png"),
            asset,
            book.asset_digest(page, edition),
        )?;
        let html = format!(
            r#"<?xml version="1.0" encoding="UTF-8"?><html xmlns="http://www.w3.org/1999/xhtml" xml:lang="en"><head><title>{name}</title><meta name="viewport" content="width={}, height={}"/><style>html,body{{padding:0;margin:0}}img{{display:block;width:100%;height:100%}}</style></head><body><img src="../images/{tag}.png" alt="{alt}"/></body></html>"#,
            page.width, page.height
        );
        z.put(&format!("EPUB/pages/{tag}.xhtml"), html.as_bytes())?;
        items.push_str(&format!(r#"<item id="{tag}" href="pages/{tag}.xhtml" media-type="application/xhtml+xml"/><item id="i{n}" href="images/{tag}.png" media-type="image/png"/>"#));
        spine.push_str(&format!(r#"<itemref idref="{tag}"/>"#));
        navigation.push_str(&format!(
            r#"<li><a href="pages/{tag}.xhtml">{name}</a></li>"#
        ));
    }
    let nav = format!(
        r#"<?xml version="1.0" encoding="UTF-8"?><html xmlns="http://www.w3.org/1999/xhtml" xmlns:epub="http://www.idpf.org/2007/ops" xml:lang="en"><head><title>Contents</title></head><body><nav epub:type="toc"><h1>Contents</h1><ol>{navigation}</ol></nav></body></html>"#
    );
    z.put("EPUB/nav.xhtml", nav.as_bytes())?;
    let identifier =
        builder_render::raster::sha(&serde_json::to_vec(&(edition.label(), book.data))?);
    let modified = epub_modified(std::env::var("SOURCE_DATE_EPOCH"), index_modified)?;
    let opf = format!(
        r#"<?xml version="1.0" encoding="UTF-8"?><package xmlns="http://www.idpf.org/2007/opf" version="3.0" unique-identifier="book-id"><metadata xmlns:dc="http://purl.org/dc/elements/1.1/"><dc:identifier id="book-id">urn:sha256:{identifier}</dc:identifier><dc:title>{title}</dc:title><dc:language>en</dc:language><meta property="dcterms:modified">{}</meta><meta property="rendition:layout">pre-paginated</meta></metadata><manifest><item id="nav" href="nav.xhtml" media-type="application/xhtml+xml" properties="nav"/>{items}</manifest><spine page-progression-direction="{}">{spine}</spine></package>"#,
        modified,
        if book.data.reading_direction == "rtl" {
            "rtl"
        } else {
            "ltr"
        }
    );
    z.put("EPUB/book.opf", opf.as_bytes())?;
    z.finish()?;
    verify_epub_links(out, book.data.pages.len(), &book.data.reading_direction)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn epub_clock_boundaries() -> Result<()> {
        use std::time::{Duration, SystemTime};
        let epoch = SystemTime::UNIX_EPOCH;
        let known_mtime = epoch + Duration::new(946_684_800, 123_456_789);
        for (raw, expected) in [
            ("0", "1970-01-01T00:00:00Z"),
            ("-1", "1969-12-31T23:59:59Z"),
            ("1700000000", "2023-11-14T22:13:20Z"),
        ] {
            assert_eq!(
                epub_modified(Ok(raw.to_owned()), Some(known_mtime))?,
                expected
            );
        }
        assert!(epub_modified(Ok("not-an-epoch".to_owned()), Some(known_mtime)).is_err());
        assert_eq!(
            epub_modified(Err(std::env::VarError::NotPresent), Some(known_mtime))?,
            "2000-01-01T00:00:00Z"
        );
        assert_eq!(
            epub_modified(
                Err(std::env::VarError::NotPresent),
                Some(epoch - Duration::from_millis(1))
            )?,
            "1969-12-31T23:59:59Z"
        );
        assert_eq!(
            epub_modified(Ok("-62198755200".into()), None)?,
            "-0001-01-01T00:00:00Z"
        );
        assert_eq!(
            epub_modified(Ok("253402300800".into()), None)?,
            "+10000-01-01T00:00:00Z"
        );
        assert!(epub_modified(Err(std::env::VarError::NotPresent), None).is_err());
        assert!(epub_modified(Ok(i64::MAX.to_string()), None).is_err());
        Ok(())
    }

    #[test]
    fn archive_readback_contract() -> Result<()> {
        let mut output = tempfile::tempfile()?;
        let mut archive = ArchiveWriter::new(&mut output);
        archive.put("first.xhtml", b"first")?;
        archive.put("second.xhtml", b"second")?;
        archive.finish()?;
        let mut expected = vec![
            (
                "first.xhtml".to_owned(),
                builder_render::raster::sha(b"first"),
            ),
            (
                "second.xhtml".to_owned(),
                builder_render::raster::sha(b"second"),
            ),
        ];
        verify_archive(&mut output, &expected)?;
        expected.swap(0, 1);
        assert!(verify_archive(&mut output, &expected).is_err());
        expected.swap(0, 1);
        expected[1].1 = builder_render::raster::sha(b"wrong target");
        assert!(verify_archive(&mut output, &expected).is_err());
        expected.pop();
        assert!(verify_archive(&mut output, &expected).is_err());
        Ok(())
    }
}
