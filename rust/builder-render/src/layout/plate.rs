//! Stage immutable source PNGs and place their native samples without resampling.
use super::geometry::BoxPx;
use crate::{
    raster::{MAX_PIXELS, Raster, file_sha},
    safe_asset,
};
use anyhow::{Context, Result, ensure};
use png::{BitDepth, ColorType, Info, ScaledFloat, SourceChromaticities, SrgbRenderingIntent};
use std::{
    collections::HashMap,
    fs, io,
    path::{Path, PathBuf},
};
use tempfile::NamedTempFile;

#[derive(Clone)]
pub(super) struct Source {
    pub path: PathBuf,
    pub reference: String,
    pub working: String,
    pub working_sha: String,
    pub encoding: &'static str,
    pub icc_policy: &'static str,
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
                !path.is_symlink() && file_sha(path)? == digest,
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
            "Source image requires a lowercase SHA-256 digest"
        );
        let key = (asset.to_owned(), digest.to_owned());
        if let Some(s) = self.records.get(&key) {
            return Ok(s.clone());
        }
        let s = super::original::stage(self.input, self.output, asset, digest)?;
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
        Ok(source.working)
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
            let dst = ((y + line) as usize * plate.info.width as usize + x as usize)
                * plate.channels()
                * dst_step;
            if plate.info.color_type == ColorType::Rgb {
                paint_rgb_line(plate, img, src, dst, crop.w as usize);
                continue;
            }
            if img.info.color_type == ColorType::Grayscale && src_step == dst_step {
                let length = crop.w as usize * dst_step;
                plate.pixels[dst..dst + length].copy_from_slice(&img.pixels[src..src + length]);
                continue;
            }
            for col in 0..crop.w as usize {
                let i = src + col * src_stride;
                let j = dst + col * dst_step;
                let mono = crate::grayscale::intensity(img, i);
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
fn paint_rgb_line(plate: &mut Raster, image: &Raster, src: usize, dst: usize, width: usize) {
    let input_step = image.bytes_per_sample();
    let output_step = plate.bytes_per_sample();
    if image.info.color_type == ColorType::Rgb && input_step == output_step {
        let len = width * 3 * output_step;
        plate.pixels[dst..dst + len].copy_from_slice(&image.pixels[src..src + len]);
        return;
    }
    let channels = image.channels();
    let alpha = image.has_alpha();
    let gray = channels - usize::from(alpha) == 1;
    let max = image.max_sample();
    let expansion = plate.max_sample() / max;
    for col in 0..width {
        let i = src + col * channels * input_step;
        let opacity = if alpha {
            image.sample(i + (channels - 1) * input_step)
        } else {
            max
        };
        for channel in 0..3 {
            let sample = image.sample(if gray { i } else { i + channel * input_step }) * expansion;
            let j = dst + (3 * col + channel) * output_step;
            let value = (sample * opacity + plate.sample(j) * (max - opacity) + max / 2) / max;
            if output_step == 1 {
                plate.pixels[j] = value as u8;
            } else {
                plate.pixels[j..j + 2].copy_from_slice(&(value as u16).to_be_bytes());
            }
        }
    }
}

#[derive(Default, PartialEq)]
struct ColorDescription {
    icc: Option<std::borrow::Cow<'static, [u8]>>,
    srgb: Option<SrgbRenderingIntent>,
    gamma: Option<ScaledFloat>,
    primaries: Option<SourceChromaticities>,
}

fn color_description(source: &Source) -> Result<Option<ColorDescription>> {
    ensure!(
        source.icc_policy != "retained_in_original_only_incompatible_with_decoded_components",
        "Source ICC color space is incompatible with its decoded samples"
    );
    let mut decoder = png::Decoder::new(io::BufReader::new(fs::File::open(&source.path)?));
    decoder.set_limits(png::Limits {
        bytes: 512 * 1024 * 1024,
    });
    let reader = decoder.read_info()?;
    let info = reader.info();
    ensure!(
        info.coding_independent_code_points.is_none()
            && info.mastering_display_color_volume.is_none()
            && info.content_light_level.is_none(),
        "HDR/CICP artwork requires explicit color normalization"
    );
    let gray = matches!(
        info.color_type,
        ColorType::Grayscale | ColorType::GrayscaleAlpha
    );
    if let Some(icc) = info.icc_profile.as_deref() {
        ensure!(
            !gray
                && icc.len() >= 128
                && icc.get(36..40) == Some(b"acsp")
                && icc.get(16..20) == Some(b"RGB ")
                && info.srgb.is_none(),
            "Source ICC profile cannot describe this RGB plate"
        );
    }
    let (gamma, primaries) = if info.srgb.is_some() {
        let gamma = ScaledFloat::from_scaled(45455);
        let xy = |x, y| (ScaledFloat::from_scaled(x), ScaledFloat::from_scaled(y));
        let expected = SourceChromaticities {
            white: xy(31270, 32900),
            red: xy(64000, 33000),
            green: xy(30000, 60000),
            blue: xy(15000, 6000),
        };
        ensure!(
            info.gama_chunk.is_none_or(|g| g == gamma),
            "Conflicting sRGB and gAMA chunks"
        );
        if let Some(actual) = info.chrm_chunk {
            ensure!(
                actual
                    .to_be_bytes()
                    .as_chunks::<4>()
                    .0
                    .iter()
                    .zip(expected.to_be_bytes().as_chunks::<4>().0)
                    .all(|(a, b)| u32::from_be_bytes(*a).abs_diff(u32::from_be_bytes(*b)) <= 1),
                "Conflicting sRGB and cHRM chunks"
            );
        }
        (Some(gamma), Some(expected))
    } else {
        (
            info.gama_chunk.or(info.source_gamma),
            info.chrm_chunk.or(info.source_chromaticities),
        )
    };
    let description = ColorDescription {
        icc: info.icc_profile.clone(),
        srgb: info.srgb,
        gamma,
        primaries,
    };
    // Untagged gray supplies neutral values to the common RGB paper. Untagged RGB is
    // a distinct description and cannot silently acquire a neighboring panel's profile.
    Ok((!gray || description != ColorDescription::default()).then_some(description))
}

pub(super) fn paper<'a>(
    w: u32,
    h: u32,
    background: u8,
    preserve_color: bool,
    sources: impl Iterator<Item = &'a Source>,
) -> Result<Raster> {
    let n = positive_dimensions(w, h)?;
    let mut info = Info::with_size(w, h);
    let mut sixteen = false;
    let mut selected = None;
    let mut checked = std::collections::HashSet::new();
    for source in sources {
        sixteen |= source.sixteen;
        if preserve_color
            && checked.insert(&source.path)
            && let Some(description) = color_description(source)?
        {
            ensure!(
                selected
                    .as_ref()
                    .is_none_or(|previous| previous == &description),
                "Panel color descriptions disagree; normalize them to the same RGB space before layout"
            );
            selected = Some(description);
        }
    }
    if let Some(color) = selected {
        info.icc_profile = color.icc;
        info.srgb = color.srgb;
        info.source_gamma = color.gamma;
        info.source_chromaticities = color.primaries;
    }
    info.color_type = if preserve_color {
        ColorType::Rgb
    } else {
        ColorType::Grayscale
    };
    info.bit_depth = if sixteen {
        BitDepth::Sixteen
    } else {
        BitDepth::Eight
    };
    let bytes = n * info.color_type.samples() * if sixteen { 2 } else { 1 };
    Ok(Raster {
        info,
        pixels: vec![background; bytes],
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
