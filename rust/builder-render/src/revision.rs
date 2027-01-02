use crate::{
    ComposedPage, EffectRenderer, FontFace, InkBounds, InkCanvas, PageEvidence, PageInput,
    fonts::FontSet,
    lettering,
    output::Directory,
    raster::{PixelHashVersion, Raster, file_sha, reader_sha, sha, write_mask},
    require_visible_ink, safe_asset,
    text_sheets::{SHEET_V2_MARKER, write_text_sheets},
};
use anyhow::{Context, Result, ensure};
use serde::Serialize;
use serde_json::{Value, json};
use sha2::{Digest, Sha256};
use std::{
    fs::File,
    io::{self, BufReader, BufWriter, Read, Seek, Write},
    path::{Path, PathBuf},
};

struct Revision<'a> {
    page: &'a PageInput,
    fonts: &'a FontSet,
    evidence: &'a PageEvidence,
    art: (PathBuf, String),
    occlusions: Vec<Option<(PathBuf, String)>>,
    face_record: Vec<Value>,
    id: String,
    versioned_effects: bool,
    pixel_hash_version: PixelHashVersion,
    modern_lettering: bool,
    legacy_layout: bool,
    layout_plate: Option<&'a crate::layout::PlateBinding>,
}

struct SelectedRevision {
    id: String,
    saved: Option<Directory>,
    versioned_effects: bool,
    pixel_hash_version: PixelHashVersion,
}

fn select_revision(
    parent: &Directory,
    mut id: String,
    has_effects: bool,
    archived: Option<&crate::archived::ArchivedPage<'_>>,
) -> Result<SelectedRevision> {
    if let Some(source) = archived {
        id = source.entry.revision.clone();
        return Ok(SelectedRevision {
            saved: parent.open_dir(&id)?,
            id,
            versioned_effects: source.marker.is_some(),
            pixel_hash_version: source.pixel_hash_version,
        });
    }
    let mut saved = parent.open_dir(&id)?;
    // A saved unmarked revision must match the full output of a historical renderer.
    let versioned_effects = has_effects && saved.is_none();
    if versioned_effects {
        id = sha(&serde_json::to_vec(&(EffectRenderer::Normalized, &id))?);
        saved = parent.open_dir(&id)?;
    }
    let pixel_hash_version = if saved.is_none() {
        id = sha(&serde_json::to_vec(&("color-metadata-v2", &id))?);
        saved = parent.open_dir(&id)?;
        PixelHashVersion::ColorAware
    } else {
        PixelHashVersion::Legacy
    };
    Ok(SelectedRevision {
        id,
        saved,
        versioned_effects,
        pixel_hash_version,
    })
}

pub(crate) fn render_one(
    base: &Path,
    (page_dir, font_dir): (&Directory, &Directory),
    p: &PageInput,
    fonts: &FontSet,
    evidence: &PageEvidence,
    archived: Option<&crate::archived::ArchivedPage<'_>>,
    layout_plate: Option<&crate::layout::PlateBinding>,
) -> Result<ComposedPage> {
    let input = safe_asset(base, &p.art)?;
    let art_hash = file_sha(&input)?;
    if let Some(plate) = layout_plate {
        ensure!(
            art_hash == plate.sha256,
            "Plate changed for page {}; re-layout the book",
            p.id
        );
    }
    let occlusions: Vec<_> = p
        .regions
        .iter()
        .map(|r| {
            r.effect
                .as_ref()
                .and_then(|effect| effect.occlusion.as_ref())
                .map(|name| {
                    let path = safe_asset(base, name)?;
                    let digest = file_sha(&path)?;
                    Ok::<_, anyhow::Error>((path, digest))
                })
                .transpose()
        })
        .collect::<Result<_>>()?;
    let occlusion_hashes = occlusions
        .iter()
        .map(|asset| asset.as_ref().map(|(_, digest)| digest))
        .collect::<Vec<_>>();
    let face_record = fonts.page_record(p);
    let has_reader_text = p
        .regions
        .iter()
        .any(|region| !region.text.trim().is_empty());
    let mut id = if p.regions.iter().any(|r| r.font_face.is_some()) {
        let renderer = if has_reader_text {
            "renderer-6-styled-reader-text"
        } else {
            "renderer-5-font-faces"
        };
        sha(&serde_json::to_vec(&(
            renderer,
            evidence,
            &occlusion_hashes,
            p,
            &art_hash,
            &face_record,
        ))?)
    } else {
        let renderer = if has_reader_text {
            "renderer-6-reader-text"
        } else {
            "renderer-4"
        };
        sha(&serde_json::to_vec(&(
            renderer,
            evidence,
            &occlusion_hashes,
            p,
            &art_hash,
            &fonts.get(FontFace::BarlowSemibold).hash,
            &fonts.get(FontFace::BarlowSemiboldItalic).hash,
        ))?)
    };
    // The historical renderer recorded right alignment while centering it.
    // Give new right-aligned revisions a distinct identity without changing all
    // pre-existing left/center revision identifiers.
    let uses_right = p
        .regions
        .iter()
        .any(|region| region.align.as_deref() == Some("right"));
    let modern_lettering = archived.map_or(uses_right, |source| source.modern_lettering);
    let legacy_layout = archived.is_some_and(|source| !source.modern_lettering);
    if uses_right && archived.is_none() {
        id = sha(&serde_json::to_vec(&("right-alignment-v2", &id))?);
    }
    let parent = page_dir.make_dir("revisions")?;
    let has_effects = p.regions.iter().any(|r| r.effect.is_some());
    let SelectedRevision {
        id,
        saved,
        versioned_effects,
        pixel_hash_version,
    } = select_revision(&parent, id, has_effects, archived)?;
    let revision = Revision {
        page: p,
        fonts,
        evidence,
        art: (input, art_hash),
        occlusions,
        face_record,
        id,
        versioned_effects,
        pixel_hash_version,
        modern_lettering,
        legacy_layout,
        layout_plate,
    };
    let declared = (versioned_effects || !has_effects).then_some(EffectRenderer::Normalized);
    if let Some(dir) = saved {
        let renderer = if let Some(source) = archived {
            source.verify_files(p, None)?;
            let (entry, mode) = EffectRenderer::verify_recorded(declared, |mode| {
                revision.check(&source.dir, false, mode)
            })
            .context("Verify archived page against its rendered evidence")?;
            ensure!(
                &entry == source.entry,
                "Archived page differs from the book index"
            );
            Some(mode)
        } else {
            declared
        };
        return (|| -> Result<ComposedPage> {
            fonts.verify_page(font_dir, p)?;
            let (entry, _) = EffectRenderer::verify_recorded(renderer, |mode| {
                revision.check(&dir, false, mode)
            })?;
            ensure!(
                archived.is_none_or(|source| &entry == source.entry),
                "Destination contains a different archived edition"
            );
            dir.ensure_attached()?;
            Ok(entry)
        })()
        .with_context(|| format!("Immutable page revision {} is corrupt", revision.id));
    }
    parent.ensure_attached()?;
    let stage = tempfile::tempdir_in(parent.path())?;
    let stage_name = stage.path().file_name().context("Missing stage name")?;
    let stage_dir = parent.open_dir(stage_name)?.context("Missing page stage")?;
    let entry = if let Some(source) = archived {
        source.verify_files(p, Some(&stage_dir))?;
        let (entry, _) = EffectRenderer::verify_recorded(declared, |mode| {
            revision.check(&stage_dir, false, mode)
        })?;
        ensure!(
            &entry == source.entry,
            "Restored page differs from the book index"
        );
        entry
    } else {
        revision.check(&stage_dir, true, EffectRenderer::Normalized)?
    };
    stage_dir.ensure_attached()?;
    drop(stage_dir);
    parent.publish_revision(stage.path(), &revision.id)?;
    Ok(entry)
}

fn validate_regions(p: &PageInput, width: u32, height: u32) -> Result<()> {
    for r in &p.regions {
        ensure!(
            r.w > 0
                && r.h > 0
                && r.x.checked_add(r.w).is_some_and(|b| b <= width)
                && r.y.checked_add(r.h).is_some_and(|b| b <= height),
            "Region {} exceeds {} × {} canvas",
            r.id,
            width,
            height
        );
        ensure!(
            r.tail_x.is_some() == r.tail_y.is_some()
                && r.tail_x.is_none_or(|x| x < width)
                && r.tail_y.is_none_or(|y| y < height),
            "Invalid balloon tail in {}",
            r.id
        );
        ensure!(
            r.text.chars().count() <= 16384,
            "Text region {} exceeds the length limit",
            r.id
        );
    }
    Ok(())
}

fn read_png(dir: &Directory, name: &str) -> Result<(Raster, String)> {
    // Buffer smaller PNGs once in memory so hashing (including trailing bytes) and decoding share one read.
    let mut file = dir.read(name)?;
    let size = file.metadata()?.len();
    if size <= 16 * 1024 * 1024 {
        let mut bytes = Vec::with_capacity(size as usize);
        file.read_to_end(&mut bytes)?;
        let digest = sha(&bytes);
        let pixels =
            Raster::read_png(io::Cursor::new(&bytes)).with_context(|| format!("Decode {name}"))?;
        return Ok((pixels, digest));
    }
    let mut file = BufReader::new(file);
    let digest = reader_sha(&mut file)?;
    file.rewind()?;
    let pixels = Raster::read_png(file).with_context(|| format!("Decode {name}"))?;
    Ok((pixels, digest))
}

fn read_original(
    dir: &Directory,
    name: &str,
    original: &(PathBuf, String),
    stage: bool,
) -> Result<Raster> {
    if stage {
        let mut destination = dir.create_file(name)?;
        io::copy(&mut File::open(&original.0)?, &mut destination)?;
        destination.sync_all()?;
    }
    let (raster, digest) = read_png(dir, name)?;
    ensure!(
        digest == original.1,
        "Original asset digest mismatch in {name}"
    );
    Ok(raster)
}

fn check_edition(
    dir: &Directory,
    name: &str,
    expected: &Raster,
    stage: bool,
    pixel_hash_version: PixelHashVersion,
) -> Result<(Raster, String, String)> {
    if stage {
        let mut file = BufWriter::new(dir.create_file(name)?);
        expected.write_png(&mut file)?;
        file.flush()?;
        file.get_ref().sync_all()?;
    }
    let (raster, checksum) = read_png(dir, name)?;
    let pixel_sha = raster.pixel_sha_for(pixel_hash_version)?;
    ensure!(
        pixel_sha == expected.pixel_sha_for(pixel_hash_version)?,
        "Pixel readback differs from the rendered page in {name}"
    );
    Ok((raster, checksum, pixel_sha))
}

fn check_json(
    dir: &Directory,
    name: &str,
    expected: &impl Serialize,
    stage: bool,
) -> Result<String> {
    let check = || -> Result<String> {
        if stage {
            let mut file = BufWriter::new(dir.create_file(name)?);
            serde_json::to_writer_pretty(&mut file, expected)?;
            writeln!(file)?;
            file.flush()?;
            file.get_ref().sync_all()?;
        }
        let mut file = BufReader::new(dir.read(name)?);
        let actual: Value = serde_json::from_reader(&mut file)?;
        let expected = serde_json::from_slice::<Value>(&serde_json::to_vec(expected)?)?;
        ensure!(
            actual == expected,
            "Contents differ from the rendered revision"
        );
        file.rewind()?;
        reader_sha(file)
    };
    check().with_context(|| format!("Verify {name}"))
}

#[derive(Default)]
struct HashWriter(Sha256);

impl Write for HashWriter {
    fn write(&mut self, data: &[u8]) -> io::Result<usize> {
        self.0.update(data);
        Ok(data.len())
    }

    fn flush(&mut self) -> io::Result<()> {
        Ok(())
    }
}

fn check_sheets(
    dir: &Directory,
    page: &PageInput,
    map: &Value,
    stage: bool,
) -> Result<([String; 2], bool)> {
    let names = ["text-map.csv", "text-map.md"];
    let modern = if stage {
        true
    } else {
        let mut marker = [0; SHEET_V2_MARKER.len()];
        let mut file = dir.read(names[1])?;
        file.read_exact(&mut marker).is_ok() && marker == SHEET_V2_MARKER.as_bytes()
    };
    if stage {
        let mut csv = BufWriter::new(dir.create_file(names[0])?);
        let mut md = BufWriter::new(dir.create_file(names[1])?);
        write_text_sheets(&mut csv, &mut md, page, map, modern)?;
        csv.flush()?;
        md.flush()?;
        csv.get_ref().sync_all()?;
        md.get_ref().sync_all()?;
    }
    let mut csv = HashWriter::default();
    let mut md = HashWriter::default();
    write_text_sheets(&mut csv, &mut md, page, map, modern)?;
    let expected = [hex::encode(csv.0.finalize()), hex::encode(md.0.finalize())];
    for (name, hash) in names.into_iter().zip(&expected) {
        ensure!(
            reader_sha(dir.read(name)?)? == *hash,
            "Readable text sheet differs from the rendered revision in {name}"
        );
    }
    Ok((expected, modern))
}

fn check_mask(dir: &Directory, w: u32, h: u32, mask: &[u8], stage: bool) -> Result<String> {
    let name = "text-mask.png";
    if stage {
        let file = dir.create_file(name)?;
        write_mask(BufWriter::new(&file), w, h, mask)?;
        file.sync_all()?;
    }
    let (recorded, digest) = read_png(dir, name)?;
    ensure!(
        (recorded.info.width, recorded.info.height) == (w, h)
            && recorded.info.color_type == png::ColorType::Grayscale
            && recorded.info.bit_depth == png::BitDepth::Eight
            && recorded.pixels == mask,
        "Stored coverage differs from rendered glyphs in {name}"
    );
    Ok(digest)
}

impl Revision<'_> {
    fn check(
        &self,
        dir: &Directory,
        stage: bool,
        renderer: EffectRenderer,
    ) -> Result<ComposedPage> {
        let p = self.page;
        let evidence = self.evidence;
        let revision = &self.id;
        let rel = format!("pages/{}/revisions/{revision}", p.id);
        let art_hash = &self.art.1;
        let face_record = &self.face_record;
        let mut page = read_original(dir, "art.png", &self.art, stage)?;
        if stage {
            ensure!(
                !crate::raster::requires_color_normalization(&page.info),
                "Page {} HDR/CICP artwork requires explicit color normalization before composition",
                p.id
            );
        }
        let w = page.info.width;
        let h = page.info.height;
        if let Some(plate) = self.layout_plate {
            ensure!(
                (w, h) == (plate.width, plate.height),
                "Plate dimensions changed for page {}; re-layout the book",
                p.id
            );
        }
        validate_regions(p, w, h)?;
        for r in &p.regions {
            lettering::paint_shell(&mut page, r);
        }
        let (clean, clean_sha256, clean_pixels) =
            check_edition(dir, "clean.png", &page, stage, self.pixel_hash_version)?;
        let layers = if stage {
            dir.make_dir("layers")?
        } else {
            dir.open_dir("layers")?
                .context("Missing revision layers directory")?
        };
        let mut mask = vec![0u8; w as usize * h as usize];
        let mut regions = Vec::with_capacity(p.regions.len());
        let draw =
            |n: usize, target: &mut InkCanvas<'_>, stage| -> Result<(Value, Option<InkBounds>)> {
                let r = &p.regions[n];
                let occlusion_name = format!("{}-occlusion.png", r.id);
                let occlusion = self.occlusions[n]
                    .as_ref()
                    .map(|asset| read_original(&layers, &occlusion_name, asset, stage))
                    .transpose()?;
                let font = self.fonts.get(FontFace::for_region(r));
                lettering::letter(
                    target,
                    r,
                    font,
                    n,
                    occlusion.as_ref(),
                    renderer,
                    self.legacy_layout,
                )
            };
        let mut ink_layers = Vec::with_capacity(p.regions.len());
        let mut target = InkCanvas::full(&mut page, &mut mask);
        for (n, (r, original)) in p.regions.iter().zip(&self.occlusions).enumerate() {
            let (mut region, bounds) = draw(n, &mut target, stage)?;
            ink_layers.push((r.id.as_str(), bounds));
            if let Some(face) = r.font_face {
                region["font_face"] = json!(face);
                region["font_family"] = json!(face.family());
                region["font_weight"] = json!(face.weight());
                region["font_style"] = json!(face.style());
            }
            if let Some((_, digest)) = original {
                region["occlusion_asset"] = json!(format!("layers/{}-occlusion.png", r.id));
                region["occlusion_sha256"] = json!(digest);
            }
            regions.push(region);
        }
        require_visible_ink(&p.id, &clean, &page, &ink_layers, |n, target| {
            draw(n, target, false).map(|_| ())
        })?;
        let stride = page.bytes_per_sample() * page.channels();
        let mut changed = 0usize;
        for ((a, b), &coverage) in clean
            .pixels
            .chunks_exact(stride)
            .zip(page.pixels.chunks_exact(stride))
            .zip(&mask)
        {
            if a != b {
                ensure!(coverage > 0, "Unmasked change in page {}", p.id);
                changed += 1;
            }
        }
        drop(clean);
        let (_, lettered_sha256, lettered_pixels) =
            check_edition(dir, "lettered.png", &page, stage, self.pixel_hash_version)?;
        let mask_sha = check_mask(&layers, w, h, &mask, stage)?;
        if !p.safe_cuts_y.is_empty() {
            let spans = crate::text_map::protected_spans(&regions)?;
            crate::text_map::validate_cuts(&p.safe_cuts_y, h, &spans)?;
        }
        let mut map = json!({"schema_version":1,"page_id":p.id,"revision":revision,"width":w,"height":h,"origin":"top-left","bounds":"half-open",
            "source_pages":p.source_pages,"source_span_ids":evidence.source_span_ids,"beat_ids":evidence.beat_ids,"title":p.title,
            "art_sha256":art_hash,"clean_sha256":clean_sha256,"lettered_sha256":lettered_sha256,
            "clean_pixel_sha256":clean_pixels,"lettered_pixel_sha256":lettered_pixels,"regions":regions,"text_support":"layers/text-mask.png","fonts":face_record});
        if !p.safe_cuts_y.is_empty() {
            map["safe_cuts_y"] = json!(p.safe_cuts_y);
        }
        if self.versioned_effects {
            map["effect_renderer"] = json!(EffectRenderer::Normalized);
        }
        if self.modern_lettering {
            map["lettering_version"] = json!(2);
        }
        if self.pixel_hash_version == PixelHashVersion::ColorAware {
            map["pixel_hash_version"] = json!(2);
        }
        let map_sha = check_json(dir, "text-map.json", &map, stage)?;
        let ([csv_sha, md_sha], modern_sheet) = check_sheets(dir, p, &map, stage)?;
        let mut manifest = json!({"schema_version":1,"page_id":p.id,"revision":revision,"art_sha256":art_hash,
            "clean_sha256":clean_sha256,"lettered_sha256":lettered_sha256,"source_pages":p.source_pages,
            "bits_per_component":page.info.bit_depth as u8,"color_type":format!("{:?}",page.info.color_type),
            "text_map_sha256":map_sha,"text_map_md_sha256":md_sha,"text_map_csv_sha256":csv_sha,
            "mask_sha256":mask_sha,"unmasked_changed_pixels":0,"changed_pixels":changed,"width":w,"height":h});
        if modern_sheet {
            manifest["text_sheet_version"] = json!(2);
        }
        check_json(dir, "manifest.json", &manifest, stage)?;
        let entry = ComposedPage {
            id: p.id.clone(),
            title: p.title.clone(),
            revision: revision.clone(),
            width: w,
            height: h,
            source_pages: p.source_pages.clone(),
            clean: format!("{rel}/clean.png"),
            lettered: format!("{rel}/lettered.png"),
            text_map: format!("{rel}/text-map.json"),
            clean_sha256,
            lettered_sha256,
        };
        check_json(dir, "index-entry.json", &entry, stage)?;
        layers.ensure_attached()?;
        Ok(entry)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn color_aware_revision_selection_preserves_both_historical_identities() -> Result<()> {
        let temporary = tempfile::tempdir()?;
        let parent = Directory::existing(temporary.path())?;
        let base = sha(b"synthetic page");
        let normalized = sha(&serde_json::to_vec(&(EffectRenderer::Normalized, &base))?);
        let new = select_revision(&parent, base.clone(), true, None)?;
        assert_eq!(new.pixel_hash_version, PixelHashVersion::ColorAware);
        assert!(new.versioned_effects);
        assert!(new.saved.is_none());
        assert_ne!(new.id, base);
        assert_ne!(new.id, normalized);

        parent.make_dir(&new.id)?;
        let cached = select_revision(&parent, base.clone(), true, None)?;
        assert_eq!(cached.id, new.id);
        assert_eq!(cached.pixel_hash_version, PixelHashVersion::ColorAware);
        assert!(cached.saved.is_some());

        parent.make_dir(&normalized)?;
        let historical = select_revision(&parent, base.clone(), true, None)?;
        assert_eq!(historical.id, normalized);
        assert_eq!(historical.pixel_hash_version, PixelHashVersion::Legacy);
        assert!(historical.versioned_effects && historical.saved.is_some());

        parent.make_dir(&base)?;
        let historical = select_revision(&parent, base.clone(), true, None)?;
        assert_eq!(historical.id, base);
        assert_eq!(historical.pixel_hash_version, PixelHashVersion::Legacy);
        assert!(!historical.versioned_effects && historical.saved.is_some());
        let historical = select_revision(&parent, base.clone(), false, None)?;
        assert_eq!(historical.id, base);
        assert_eq!(historical.pixel_hash_version, PixelHashVersion::Legacy);
        assert!(historical.saved.is_some());
        Ok(())
    }
}
