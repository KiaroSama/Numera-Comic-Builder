use crate::{
    model::{self, Snapshot},
    verify::verify_snapshot,
    webtoon,
};
use anyhow::{Context, Result, bail, ensure};
use builder_render::{PageInput, raster};
use serde_json::{Value, json};
use sha2::{Digest, Sha256};
use std::{
    collections::{BTreeMap, BTreeSet},
    fs::{self, File},
    io::{Read, Write},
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
    pub fn file(&mut self, name: &str, path: &Path) -> Result<()> {
        let mut f = File::open(path)?;
        self.entry(name, f.metadata()?.len())?;
        let digest = copy_hash(&mut f, &mut self.zip)?;
        self.hashes.insert(name.to_owned(), digest);
        Ok(())
    }
    fn finish(self) -> Result<BTreeMap<String, String>> {
        self.zip.finish()?;
        Ok(self.hashes)
    }
}
fn copy_hash(mut from: impl Read, mut to: impl Write) -> Result<String> {
    let mut h = Sha256::new();
    let mut buf = [0u8; 32768];
    loop {
        let n = from.read(&mut buf)?;
        if n == 0 {
            break;
        }
        to.write_all(&buf[..n])?;
        h.update(&buf[..n]);
    }
    Ok(format!("{:x}", h.finalize()))
}

fn editable(s: &Snapshot, z: &mut Packet<'_>, kind: &str) -> Result<()> {
    z.bytes("book.json", &s.book_bytes)?;
    let mut fonts = BTreeSet::new();
    let mut inputs = Vec::new();
    for page in &s.book.pages {
        let dir = model::revision_dir(page);
        let map = s.map(page)?;
        for f in [
            "art.png",
            "clean.png",
            "lettered.png",
            "text-map.json",
            "text-map.md",
            "text-map.csv",
            "layers/text-mask.png",
            "index-entry.json",
            "manifest.json",
        ] {
            let name = format!("{dir}/{f}");
            z.file(&name, &s.path(&name)?)?;
        }
        for r in &map.regions {
            if let Some(asset) = &r.occlusion_asset {
                let name = format!("{dir}/{asset}");
                z.file(&name, &s.path(&name)?)?;
            }
        }
        for f in map.fonts {
            fonts.insert(f.sha256);
        }
        z.json(
            &format!("pages/{}/current.json", page.id),
            &json!({"revision":page.revision}),
        )?;
        inputs.push(PageInput {
            id: page.id.clone(),
            title: page.title.clone(),
            art: format!("{dir}/art.png"),
            source_pages: page.source_pages.clone(),
            regions: map.regions.iter().map(|r| r.editable()).collect(),
        });
    }
    for hash in fonts {
        let n = format!("assets/fonts/{hash}.ttf");
        z.file(&n, &s.path(&n)?)?;
    }
    let notice = "assets/fonts/OFL.txt";
    z.file(notice, &s.path(notice)?)?;
    let fallback = json!({"title":s.book.title,"reading_direction":s.book.reading_direction,"dpi":s.book.dpi,"pages":inputs});
    z.json(
        "composition.json",
        s.book.composition.as_ref().unwrap_or(&fallback),
    )?;
    let mut supplementary = Vec::new();
    for n in [
        "bibles/characters.json",
        "bibles/locations.json",
        "bibles/props.json",
        "bibles/style.json",
        "plans/story.json",
        "plans/coverage.json",
        "plans/storyboard.json",
        "plans/continuity.json",
    ] {
        if s.root.join(n).exists() {
            let file = s.path(n)?;
            let _: Value = model::read_json(&file)?;
            z.file(n, &file)?;
            supplementary.push(n);
        }
    }
    z.json("bundle.json",&json!({"schema_version":1,"kind":kind,"snapshot_sha256":raster::sha(&s.book_bytes),
        "book":"book.json","editable_input":"composition.json","supplementary_files":supplementary,
        "excluded":["Original novel and private source material","Prior revisions, credentials and transient provider URLs"],
        "asset_sha256":z.hashes}))?;
    Ok(())
}
/// Export `editable`, `png` (combined PNG package), or `webtoon` to a checked ZIP archive.
pub fn bundle(book_dir: &Path, output: &Path, kind: &str) -> Result<()> {
    ensure!(
        matches!(kind, "editable" | "png" | "webtoon"),
        "Unknown bundle kind {kind}"
    );
    let s = Snapshot::open(book_dir)?;
    verify_snapshot(&s)?;
    let parent = output
        .parent()
        .filter(|p| !p.as_os_str().is_empty())
        .unwrap_or_else(|| Path::new("."));
    fs::create_dir_all(parent)?;
    let abs =
        fs::canonicalize(parent)?.join(output.file_name().context("Missing bundle filename")?);
    if let Ok(rel) = abs.strip_prefix(&s.root) {
        let first = rel
            .components()
            .next()
            .context("Cannot replace the book directory")?
            .as_os_str();
        if [
            "book.json",
            ".compose.lock",
            "pages",
            "assets",
            "bibles",
            "plans",
        ]
        .iter()
        .any(|x| first == *x)
        {
            bail!("Cannot replace a book asset with a bundle");
        }
    }
    let mut tmp = tempfile::NamedTempFile::new_in(parent)?;
    let mut z = Packet::new(tmp.as_file_mut());
    if kind == "webtoon" {
        webtoon::write(&s, &mut z, parent)?
    } else {
        editable(&s, &mut z, kind)?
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
                copy_hash(f, std::io::sink())? == digest,
                "ZIP readback mismatch for {name}"
            );
        }
    }
    s.finish()?;
    tmp.persist(output)?;
    Ok(())
}
