use super::{Edition, Input};
use anyhow::{Context, Result};
use std::{
    fs::File,
    io::{self, Seek, SeekFrom, Write},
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

fn entry(zip: &mut ZipWriter<&mut File>, name: &str, size: u64) -> Result<()> {
    zip.start_file(
        name,
        SimpleFileOptions::default()
            .compression_method(CompressionMethod::Stored)
            .large_file(size >= u64::from(u32::MAX)),
    )?;
    Ok(())
}
fn put(zip: &mut ZipWriter<&mut File>, name: &str, bytes: &[u8]) -> Result<()> {
    entry(zip, name, bytes.len() as u64)?;
    zip.write_all(bytes)?;
    Ok(())
}
fn file(
    zip: &mut ZipWriter<&mut File>,
    name: &str,
    mut f: tempfile::SpooledTempFile,
) -> Result<()> {
    let size = f.seek(SeekFrom::End(0))?;
    f.rewind()?;
    entry(zip, name, size)?;
    io::copy(&mut f, zip)?;
    Ok(())
}
pub fn cbz(out: &mut File, book: &Input<'_>, edition: Edition) -> Result<()> {
    let title = escape(&book.data.title, "Book title")?;
    let mut z = ZipWriter::new(out);
    for (i, page) in book.data.pages.iter().enumerate() {
        file(
            &mut z,
            &format!("{:06}.png", i + 1),
            book.asset(page, edition)?,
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
    put(&mut z, "ComicInfo.xml", meta.as_bytes())?;
    z.finish()?;
    Ok(())
}
pub fn epub(
    out: &mut File,
    book: &Input<'_>,
    edition: Edition,
    index_modified: Option<std::time::SystemTime>,
) -> Result<()> {
    let title = escape(&book.data.title, "Book title")?;
    let mut z = ZipWriter::new(out);
    put(&mut z, "mimetype", b"application/epub+zip")?;
    put(&mut z,"META-INF/container.xml",br#"<?xml version="1.0" encoding="UTF-8"?><container xmlns="urn:oasis:names:tc:opendocument:xmlns:container" version="1.0"><rootfiles><rootfile full-path="EPUB/book.opf" media-type="application/oebps-package+xml"/></rootfiles></container>"#)?;
    let mut items = String::new();
    let mut spine = String::new();
    let mut navigation = String::new();
    for (i, page) in book.data.pages.iter().enumerate() {
        let n = i + 1;
        let tag = format!("p{n:06}");
        let name = if page.title.is_empty() {
            format!("Page {n}")
        } else {
            escape(&page.title, &format!("Page {n} title"))?
        };
        let asset = book.asset(page, edition)?;
        file(&mut z, &format!("EPUB/images/{tag}.png"), asset)?;
        let html = format!(
            r#"<?xml version="1.0" encoding="UTF-8"?><html xmlns="http://www.w3.org/1999/xhtml" xml:lang="en"><head><title>{name}</title><meta name="viewport" content="width={}, height={}"/><style>html,body{{padding:0;margin:0}}img{{display:block;width:100%;height:100%}}</style></head><body><img src="../images/{tag}.png" alt="{name}"/></body></html>"#,
            page.width, page.height
        );
        put(&mut z, &format!("EPUB/pages/{tag}.xhtml"), html.as_bytes())?;
        items.push_str(&format!(r#"<item id="{tag}" href="pages/{tag}.xhtml" media-type="application/xhtml+xml"/><item id="i{n}" href="images/{tag}.png" media-type="image/png"/>"#));
        spine.push_str(&format!(r#"<itemref idref="{tag}"/>"#));
        navigation.push_str(&format!(
            r#"<li><a href="pages/{tag}.xhtml">{name}</a></li>"#
        ));
    }
    let nav = format!(
        r#"<?xml version="1.0" encoding="UTF-8"?><html xmlns="http://www.w3.org/1999/xhtml" xmlns:epub="http://www.idpf.org/2007/ops" xml:lang="en"><head><title>Contents</title></head><body><nav epub:type="toc"><h1>Contents</h1><ol>{navigation}</ol></nav></body></html>"#
    );
    put(&mut z, "EPUB/nav.xhtml", nav.as_bytes())?;
    let identifier =
        builder_render::raster::sha(&serde_json::to_vec(&(edition.label(), book.data))?);
    let modified: chrono::DateTime<chrono::Utc> = match std::env::var("SOURCE_DATE_EPOCH") {
        Ok(raw) => chrono::DateTime::from_timestamp(raw.parse()?, 0)
            .context("Invalid SOURCE_DATE_EPOCH")?,
        Err(_) => index_modified
            .context("Read the approved book index modification time")?
            .into(),
    };
    let opf = format!(
        r#"<?xml version="1.0" encoding="UTF-8"?><package xmlns="http://www.idpf.org/2007/opf" version="3.0" unique-identifier="book-id"><metadata xmlns:dc="http://purl.org/dc/elements/1.1/"><dc:identifier id="book-id">urn:sha256:{identifier}</dc:identifier><dc:title>{title}</dc:title><dc:language>en</dc:language><meta property="dcterms:modified">{}</meta><meta property="rendition:layout">pre-paginated</meta></metadata><manifest><item id="nav" href="nav.xhtml" media-type="application/xhtml+xml" properties="nav"/>{items}</manifest><spine page-progression-direction="{}">{spine}</spine></package>"#,
        modified.format("%Y-%m-%dT%H:%M:%SZ"),
        if book.data.reading_direction == "rtl" {
            "rtl"
        } else {
            "ltr"
        }
    );
    put(&mut z, "EPUB/book.opf", opf.as_bytes())?;
    z.finish()?;
    Ok(())
}
