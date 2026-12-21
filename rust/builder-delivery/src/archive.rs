use crate::{
    model::{self, Map},
    verify::verify_snapshot,
    webtoon,
};
use anyhow::{Context, Result, ensure};
use builder_render::raster;
use serde_json::{Value, json};
use std::{
    collections::{BTreeMap, BTreeSet},
    fs::{self, File},
    io::{BufReader, Read, Seek, SeekFrom, Write},
    path::Path,
};
use zip::{CompressionMethod, ZipArchive, ZipWriter, write::SimpleFileOptions};

pub(crate) struct Packet<'a> {
    zip: ZipWriter<&'a mut File>,
    hashes: BTreeMap<String, String>,
}
impl<'a> Packet<'a> {
    fn new(file: &'a mut File) -> Self {
        Self {
            zip: ZipWriter::new(file),
            hashes: BTreeMap::new(),
        }
    }
    fn entry(&mut self, name: &str, size: u64) -> Result<()> {
        ensure!(!self.hashes.contains_key(name), "Duplicate ZIP path {name}");
        self.zip.start_file(
            name,
            SimpleFileOptions::default()
                .compression_method(CompressionMethod::Stored)
                .large_file(size >= u64::from(u32::MAX)),
        )?;
        Ok(())
    }
    pub fn bytes(&mut self, name: &str, bytes: &[u8]) -> Result<()> {
        self.entry(name, bytes.len() as u64)?;
        self.zip.write_all(bytes)?;
        self.hashes.insert(name.to_owned(), raster::sha(bytes));
        Ok(())
    }
    pub fn json(&mut self, name: &str, value: &Value) -> Result<()> {
        self.bytes(name, &serde_json::to_vec_pretty(value)?)
    }
    pub(super) fn input(&mut self, name: &str, mut source: impl Read + Seek) -> Result<String> {
        self.entry(name, source.seek(SeekFrom::End(0))?)?;
        source.rewind()?;
        let digest = raster::copy_hash(source, &mut self.zip)?;
        self.hashes.insert(name.to_owned(), digest.clone());
        Ok(digest)
    }
    fn file(&mut self, name: &str, path: &Path, expected: &str) -> Result<()> {
        let copied = self.input(name, File::open(path)?)?;
        ensure!(copied == expected, "SHA-256 mismatch: {name}");
        Ok(())
    }
    fn finish(self) -> Result<BTreeMap<String, String>> {
        self.zip.finish()?;
        Ok(self.hashes)
    }
}
fn editable(approval: &crate::PublicationApproval, z: &mut Packet<'_>, kind: &str) -> Result<()> {
    let s = approval.snapshot();
    z.bytes("book.json", &s.book_bytes)?;
    let mut fonts = BTreeSet::new();
    let mut notices = BTreeMap::new();
    let mut inputs = Vec::new();
    for page in &s.book.pages {
        let dir = model::revision_dir(page);
        let map: Map = approval.read_approved_map(page)?;
        for (f, expected) in [
            ("art.png", &map.art_sha256),
            ("clean.png", &page.clean_sha256),
            ("lettered.png", &page.lettered_sha256),
        ] {
            let name = format!("{dir}/{f}");
            z.file(&name, &s.path(&name)?, expected)?;
        }
        for f in [
            "text-map.json",
            "text-map.md",
            "text-map.csv",
            "layers/text-mask.png",
            "manifest.json",
        ] {
            let name = format!("{dir}/{f}");
            let expected = approval
                .supplement_digest(&name)
                .with_context(|| format!("Missing approved digest for {name}"))?;
            z.file(&name, &s.path(&name)?, expected)?;
        }
        let name = format!("{dir}/index-entry.json");
        let path = s.path(&name)?;
        let digest = raster::file_sha(&path)?;
        let mut entry = raster::verified_reader(&path, &digest)?;
        let value: Value = model::read_json_from(BufReader::new(&mut entry), &path)?;
        ensure!(
            value == serde_json::to_value(page)?,
            "Revision entry differs from published book"
        );
        z.input(&name, entry)?;
        if s.book.composition.is_none() {
            inputs.push(map.editable_page(page));
        }
        for r in &map.regions {
            if let Some(asset) = &r.occlusion_asset {
                let name = format!("{dir}/{asset}");
                let expected = r
                    .occlusion_sha256
                    .as_deref()
                    .context("Missing approved occlusion digest")?;
                z.file(&name, &s.path(&name)?, expected)?;
            }
        }
        for f in map.fonts {
            notices.extend(f.notices().iter().copied());
            fonts.insert(f.sha256);
        }
        z.json(
            &format!("pages/{}/current.json", page.id),
            &json!({"revision":page.revision}),
        )?;
    }
    for hash in fonts {
        let n = format!("assets/fonts/{hash}.ttf");
        z.file(&n, &s.path(&n)?, &hash)?;
    }
    for (notice, expected) in notices {
        let path = format!("assets/fonts/{notice}");
        let source = s.path(&path)?;
        let bytes = fs::read(&source)?;
        ensure!(
            builder_render::matches_font_notice(notice, expected, &bytes),
            "Font notice differs from the distributed original: {notice}"
        );
        z.file(&path, &source, &raster::sha(&bytes))?;
    }
    let mut fallback = json!({"title":s.book.title,"reading_direction":s.book.reading_direction,"dpi":s.book.dpi,"pages":inputs});
    if let Some(mode) = s.book.publication_mode {
        fallback["publication_mode"] = json!(mode);
    }
    z.json(
        "composition.json",
        s.book.composition.as_ref().unwrap_or(&fallback),
    )?;
    let mut supplementary = Vec::new();
    for &n in model::EDITABLE_SUPPLEMENTS {
        if let Some(expected) = approval.supplement_digest(n) {
            let path = s.path(n)?;
            let mut input = raster::verified_reader(&path, expected)?;
            let _: serde::de::IgnoredAny =
                model::read_json_from(BufReader::new(&mut input), &path)?;
            z.input(n, input)?;
            supplementary.push(n);
        }
    }
    z.json("bundle.json",&json!({"schema_version":1,"kind":kind,"snapshot_sha256":raster::sha(&s.book_bytes),
        "book":"book.json","editable_input":"composition.json","supplementary_files":supplementary,
        "excluded":["Original novel and private source material","Prior revisions, credentials and transient provider URLs"],
        "asset_sha256":z.hashes}))?;
    Ok(())
}
/// Names of supplemental files a native editable or PNG bundle can disclose.
pub fn bundle_supplementary_files(book: &Path) -> Result<Vec<&'static str>> {
    let mut present = Vec::new();
    for &name in model::EDITABLE_SUPPLEMENTS {
        if book.join(name).try_exists()? {
            let path = builder_render::safe_asset(book, name)?;
            ensure!(path.is_file(), "Invalid supplemental file: {name}");
            present.push(name);
        }
    }
    Ok(present)
}

/// Export `editable`, `png` (combined PNG package), or `webtoon` to a checked ZIP archive.
pub fn bundle(approval: &crate::PublicationApproval, output: &Path, kind: &str) -> Result<()> {
    ensure!(
        matches!(kind, "editable" | "png" | "webtoon"),
        "Unknown bundle kind {kind}"
    );
    let s = approval.snapshot();
    verify_snapshot(s)?;
    let output = crate::publication_path(&s.root, output)?;
    let parent = output.parent().context("Missing output parent")?;
    fs::create_dir_all(parent)?;
    let mut tmp = tempfile::NamedTempFile::new_in(parent)?;
    let mut z = Packet::new(tmp.as_file_mut());
    if kind == "webtoon" {
        webtoon::write(approval, &mut z, parent)?
    } else {
        editable(approval, &mut z, kind)?
    }
    let expected = z.finish()?;
    tmp.as_file().sync_all()?;
    {
        let mut checked = ZipArchive::new(File::open(tmp.path())?)?;
        ensure!(
            checked.len() == expected.len(),
            "ZIP entry count changed during serialization"
        );
        for (name, digest) in expected {
            let f = checked.by_name(&name)?;
            ensure!(
                raster::copy_hash(f, std::io::sink())? == digest,
                "ZIP readback mismatch for {name}"
            );
        }
    }
    approval.check_current()?;
    tmp.persist(output)?;
    Ok(())
}

#[cfg(test)]
mod tests;
