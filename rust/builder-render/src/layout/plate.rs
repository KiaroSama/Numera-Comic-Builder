//! Stage immutable source PNGs and place their grayscale samples without resampling.
use super::geometry::BoxPx;
use crate::{
    raster::{MAX_PIXELS, Raster, file_sha},
    safe_asset,
};
use anyhow::{Context, Result, ensure};
use png::{BitDepth, ColorType, Info};
use std::{
    collections::HashMap,
    fs::{self, File},
    io::{self, BufReader},
    path::{Path, PathBuf},
};
use tempfile::NamedTempFile;

#[derive(Clone)]
pub(super) struct Source {
    pub path: PathBuf,
    pub reference: String,
    pub width: u32,
    pub height: u32,
    pub sixteen: bool,
}

pub(super) fn positive_dimensions(w: u32, h: u32) -> Result<usize> {
    let size = (w as usize)
        .checked_mul(h as usize)
        .context("Artwork size overflows")?;
    ensure!(
        size > 0 && size <= MAX_PIXELS,
        "Artwork dimensions exceed the per-page limit"
    );
    Ok(size)
}
pub(super) fn checked_dir(root: &Path, sub: &str) -> Result<PathBuf> {
    let path = root.join(sub);
    fs::create_dir_all(&path)?;
    ensure!(
        path.canonicalize()?.starts_with(root.canonicalize()?),
        "Output directory leaves the workspace"
    );
    Ok(path)
}

pub(super) fn keep(file: NamedTempFile, path: &Path, digest: &str) -> Result<()> {
    file.as_file().sync_all()?;
    match file.persist_noclobber(path) {
        Ok(_) => Ok(()),
        Err(e) if e.error.kind() == io::ErrorKind::AlreadyExists => {
            ensure!(
                file_sha(path)? == digest,
                "Existing immutable asset is corrupt: {}",
                path.display()
            );
            Ok(())
        }
        Err(e) => Err(e.error.into()),
    }
}

pub(super) struct Assets<'a> {
    input: &'a Path,
    output: &'a Path,
    records: HashMap<(String, String), Source>,
    raster: Option<(PathBuf, Raster)>,
}
impl<'a> Assets<'a> {
    pub fn new(input: &'a Path, output: &'a Path) -> Self {
        Self {
            input,
            output,
            records: HashMap::new(),
            raster: None,
        }
    }
    pub fn source(&mut self, asset: &str, digest: &str) -> Result<Source> {
        ensure!(
            digest.len() == 64
                && digest
                    .bytes()
                    .all(|b| b.is_ascii_digit() || (b'a'..=b'f').contains(&b)),
            "Source PNG requires a lowercase SHA-256 digest"
        );
        let key = (asset.to_owned(), digest.to_owned());
        if let Some(s) = self.records.get(&key) {
            return Ok(s.clone());
        }
        let original = safe_asset(self.input, asset)?;
        let dir = checked_dir(self.output, "assets/originals")?;
        let reference = format!("assets/originals/{digest}.png");
        let path = self.output.join(&reference);
        // Hash the bytes actually copied so a concurrent edit cannot substitute another image.
        if original != path {
            let mut copied = NamedTempFile::new_in(&dir)?;
            io::copy(&mut File::open(original)?, &mut copied)?;
            ensure!(
                file_sha(copied.path())? == digest,
                "PNG digest mismatch for {asset}"
            );
            keep(copied, &path, digest)?;
        } else {
            ensure!(
                file_sha(&path)? == digest,
                "PNG digest mismatch for {asset}"
            );
        }
        let mut decoder = png::Decoder::new(BufReader::new(File::open(&path)?));
        let info = decoder.read_header_info()?;
        positive_dimensions(info.width, info.height)?;
        ensure!(
            info.animation_control.is_none(),
            "Expected one static source PNG"
        );
        let s = Source {
            path,
            reference,
            width: info.width,
            height: info.height,
            sixteen: info.bit_depth == BitDepth::Sixteen,
        };
        self.records.insert(key, s.clone());
        Ok(s)
    }
    pub fn occlusion(&mut self, reference: &str, w: u32, h: u32) -> Result<String> {
        let path = safe_asset(self.input, reference)?;
        let source = self.source(reference, &file_sha(&path)?)?;
        let mask = Raster::load(&source.path)?;
        ensure!(
            mask.info.width == w
                && mask.info.height == h
                && mask.info.bit_depth == BitDepth::Eight
                && mask.info.color_type == ColorType::Grayscale,
            "Layout occlusion must be a full-trim 8-bit grayscale PNG"
        );
        Ok(source.reference)
    }
    pub fn paint(
        &mut self,
        plate: &mut Raster,
        source: &Source,
        crop: BoxPx,
        x: u32,
        y: u32,
    ) -> Result<()> {
        if self.raster.as_ref().is_none_or(|(p, _)| p != &source.path) {
            self.raster = Some((source.path.clone(), Raster::load(&source.path)?));
        }
        let img = &self.raster.as_ref().context("Missing staged raster")?.1;
        crop.within(img.info.width, img.info.height)?;
        BoxPx::new(x, y, crop.w, crop.h)?.within(plate.info.width, plate.info.height)?;
        let src_step = img.bytes_per_sample();
        let dst_step = plate.bytes_per_sample();
        let channels = img.channels();
        let src_stride = channels * src_step;
        let max = img.max_sample();
        for line in 0..crop.h {
            let src =
                ((crop.y + line) as usize * img.info.width as usize + crop.x as usize) * src_stride;
            let dst = ((y + line) as usize * plate.info.width as usize + x as usize) * dst_step;
            if img.info.color_type == ColorType::Grayscale && src_step == dst_step {
                let length = crop.w as usize * dst_step;
                plate.pixels[dst..dst + length].copy_from_slice(&img.pixels[src..src + length]);
                continue;
            }
            for col in 0..crop.w as usize {
                let i = src + col * src_stride;
                let j = dst + col * dst_step;
                let mono = if channels - usize::from(img.has_alpha()) == 1 {
                    img.sample(i)
                } else {
                    (299 * img.sample(i)
                        + 587 * img.sample(i + src_step)
                        + 114 * img.sample(i + 2 * src_step)
                        + 500)
                        / 1000
                };
                let opaque = if img.has_alpha() {
                    let a = img.sample(i + (channels - 1) * src_step);
                    (mono * a + max * (max - a) + max / 2) / max
                } else {
                    mono
                };
                if dst_step == 1 {
                    plate.pixels[j] = opaque as u8
                } else {
                    let val = if src_step == 1 { opaque * 257 } else { opaque };
                    plate.pixels[j..j + 2].copy_from_slice(&(val as u16).to_be_bytes());
                }
            }
        }
        Ok(())
    }
}
pub(super) fn paper(w: u32, h: u32, sixteen: bool, background: u8) -> Result<Raster> {
    let n = positive_dimensions(w, h)?;
    let mut info = Info::with_size(w, h);
    info.color_type = ColorType::Grayscale;
    info.bit_depth = if sixteen {
        BitDepth::Sixteen
    } else {
        BitDepth::Eight
    };
    Ok(Raster {
        info,
        pixels: vec![background; n * if sixteen { 2 } else { 1 }],
    })
}
pub(super) fn save(out: &Path, page: &Raster) -> Result<(String, String)> {
    let dir = checked_dir(out, "assets/assembled")?;
    let tmp = NamedTempFile::new_in(&dir)?;
    page.save(tmp.path())?;
    let hash = file_sha(tmp.path())?;
    let reference = format!("assets/assembled/{hash}.png");
    keep(tmp, &out.join(&reference), &hash)?;
    Ok((reference, hash))
}
