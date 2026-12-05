use crate::{
    model::{self, Snapshot},
    verify::verify_snapshot,
    webtoon,
};
use anyhow::{Context, Result, ensure};
use builder_render::raster;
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
    Ok(hex::encode(h.finalize()))
}

fn editable(
    s: &Snapshot,
    z: &mut Packet<'_>,
    kind: &str,
    approval: &crate::PublicationApproval,
) -> Result<()> {
    z.bytes("book.json", &s.book_bytes)?;
    let mut fonts = BTreeSet::new();
    let mut notices = BTreeSet::new();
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
        let mut regions = Vec::with_capacity(map.regions.len());
        for r in &map.regions {
            let mut editable = r.editable();
            if let Some(asset) = &r.occlusion_asset {
                let name = format!("{dir}/{asset}");
                z.file(&name, &s.path(&name)?)?;
                if let Some(effect) = &mut editable.effect {
                    effect.occlusion = Some(name);
                }
            }
            regions.push(editable);
        }
        for f in map.fonts {
            notices.extend(f.notices().iter().map(|(name, _)| *name));
            fonts.insert(f.sha256);
        }
        z.json(
            &format!("pages/{}/current.json", page.id),
            &json!({"revision":page.revision}),
        )?;
        inputs.push(json!({"id":page.id,"title":page.title,"art":format!("{dir}/art.png"),
            "source_pages":page.source_pages,"source_span_ids":map.source_span_ids,"beat_ids":map.beat_ids,"regions":regions}));
    }
    for hash in fonts {
        let n = format!("assets/fonts/{hash}.ttf");
        z.file(&n, &s.path(&n)?)?;
    }
    for notice in notices {
        let path = format!("assets/fonts/{notice}");
        z.file(&path, &s.path(&path)?)?;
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
            let bytes = fs::read(s.path(n)?)?;
            ensure!(
                raster::sha(&bytes) == expected,
                "Publication supplement changed: {n}"
            );
            let _: Value = serde_json::from_slice(&bytes)?;
            z.bytes(n, &bytes)?;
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
        webtoon::write(s, &mut z, parent)?
    } else {
        editable(s, &mut z, kind, approval)?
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
    approval.check_current()?;
    tmp.persist(output)?;
    Ok(())
}
