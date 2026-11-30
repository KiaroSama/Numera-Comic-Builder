use super::{Edition, Input};
use anyhow::{Context, Result, ensure};
use std::{
    collections::BTreeMap,
    fs::File,
    io::{self, Write},
    path::Path,
};
use zip::{CompressionMethod, ZipWriter, write::SimpleFileOptions};
fn escape(s: &str) -> String {
    s.replace('&', "&amp;")
        .replace('<', "&lt;")
        .replace('>', "&gt;")
        .replace('"', "&quot;")
        .replace('\'', "&apos;")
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
fn file(zip: &mut ZipWriter<&mut File>, name: &str, path: &Path) -> Result<()> {
    let mut f = File::open(path)?;
    entry(zip, name, f.metadata()?.len())?;
    io::copy(&mut f, zip)?;
    Ok(())
}
pub fn cbz(out: &mut File, book: &Input, edition: Edition) -> Result<()> {
    let mut z = ZipWriter::new(out);
    for (i, page) in book.data.pages.iter().enumerate() {
        file(
            &mut z,
            &format!("{:06}.png", i + 1),
            &book.asset(page, edition)?,
        )?;
    }
    let meta = format!(
        "<?xml version=\"1.0\" encoding=\"UTF-8\"?><ComicInfo><Title>{}</Title><PageCount>{}</PageCount><LanguageISO>en</LanguageISO><Manga>{}</Manga></ComicInfo>",
        escape(&book.data.title),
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
pub fn epub(out: &mut File, book: &Input, edition: Edition) -> Result<()> {
    let mut z = ZipWriter::new(out);
    put(&mut z, "mimetype", b"application/epub+zip")?;
    put(&mut z,"META-INF/container.xml",br#"<?xml version="1.0" encoding="UTF-8"?><container xmlns="urn:oasis:names:tc:opendocument:xmlns:container" version="1.0"><rootfiles><rootfile full-path="EPUB/book.opf" media-type="application/oebps-package+xml"/></rootfiles></container>"#)?;
    let mut items = String::new();
    let mut spine = String::new();
    let mut navigation = String::new();
    let title = escape(&book.data.title);
    for (i, page) in book.data.pages.iter().enumerate() {
        let n = i + 1;
        let tag = format!("p{n:06}");
        let name = if page.title.is_empty() {
            format!("Page {n}")
        } else {
            escape(&page.title)
        };
        let asset = book.asset(page, edition)?;
        file(&mut z, &format!("EPUB/images/{tag}.png"), &asset)?;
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
        builder_render::raster::sha(&serde_json::to_vec(&(edition.label(), &book.data))?);
    let modified: chrono::DateTime<chrono::Utc> = match std::env::var("SOURCE_DATE_EPOCH") {
        Ok(raw) => chrono::DateTime::from_timestamp(raw.parse()?, 0)
            .context("Invalid SOURCE_DATE_EPOCH")?,
        Err(_) => std::fs::metadata(book.root.join("book.json"))?
            .modified()?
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
#[derive(serde::Deserialize)]
struct PageFontTable {
    fonts: Vec<builder_render::FontDeclaration>,
}

pub fn bundle(out: &mut File, book: &Input) -> Result<()> {
    let mut z = ZipWriter::new(out);
    put(&mut z, "book.json", &serde_json::to_vec_pretty(&book.data)?)?;
    if let Some(composition) = &book.data.composition {
        put(
            &mut z,
            "composition.json",
            &serde_json::to_vec_pretty(composition)?,
        )?;
    }
    let mut font_assets = BTreeMap::new();
    for page in &book.data.pages {
        book.asset(page, Edition::Clean)?;
        book.asset(page, Edition::Lettered)?;
        let map_file = builder_render::safe_asset(&book.root, &page.text_map)?;
        let font_table: PageFontTable = serde_json::from_reader(File::open(map_file)?)?;
        for entry in font_table.fonts {
            ensure!(
                entry.sha256.len() == 64 && entry.sha256.bytes().all(|c| c.is_ascii_hexdigit()),
                "Invalid font digest"
            );
            for (name, contents) in entry.notices() {
                font_assets.insert(
                    format!("assets/fonts/{name}"),
                    builder_render::raster::sha(contents),
                );
            }
            font_assets.insert(format!("assets/fonts/{}.ttf", entry.sha256), entry.sha256);
        }
        let local = Path::new(&page.text_map)
            .parent()
            .context("Missing revision path")?;
        for f in [
            "art.png",
            "clean.png",
            "lettered.png",
            "text-map.json",
            "text-map.md",
            "text-map.csv",
            "manifest.json",
            "index-entry.json",
        ] {
            let name = format!("{}/{f}", local.to_string_lossy().replace('\\', "/"));
            file(
                &mut z,
                &name,
                &builder_render::safe_asset(&book.root, &name)?,
            )?;
        }
        let layer_dir = local.join("layers");
        let mut files =
            std::fs::read_dir(book.root.join(&layer_dir))?.collect::<io::Result<Vec<_>>>()?;
        files.sort_by_key(|f| f.file_name());
        for entry in files {
            ensure!(
                entry.file_type()?.is_file(),
                "Unexpected non-file in layer directory"
            );
            let rel = layer_dir
                .join(entry.file_name())
                .to_string_lossy()
                .replace('\\', "/");
            file(&mut z, &rel, &builder_render::safe_asset(&book.root, &rel)?)?;
        }
    }
    for (name, digest) in font_assets {
        let path = builder_render::safe_asset(&book.root, &name)?;
        ensure!(
            builder_render::raster::file_sha(&path)? == digest,
            "Font asset changed: {name}"
        );
        file(&mut z, &name, &path)?;
    }
    z.finish()?;
    Ok(())
}
