//! PNG sample storage. Compositing operates on straight alpha at the source precision.
use anyhow::{Context, Result, ensure};
use png::{BitDepth, ColorType, Info};
use serde::{Deserialize, Deserializer};
use sha2::{Digest, Sha256};
use std::{
    fs::File,
    io::{BufRead, BufReader, BufWriter, Read, Seek, Write},
    path::Path,
};

pub const MAX_PIXELS: usize = 64 * 1024 * 1024;

/// The absence of a version in a historical text map selects the original digest.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum PixelHashVersion {
    #[default]
    Legacy,
    ColorAware,
}

impl<'de> Deserialize<'de> for PixelHashVersion {
    fn deserialize<D: Deserializer<'de>>(deserializer: D) -> Result<Self, D::Error> {
        let value = u32::deserialize(deserializer)?;
        match value {
            2 => Ok(Self::ColorAware),
            _ => Err(serde::de::Error::custom(format!(
                "Unsupported pixel hash version {value}"
            ))),
        }
    }
}

/// HDR/CICP tags require an explicit color normalization before a new
/// portable composition. Historical sample hashes keep their old definition.
pub fn requires_color_normalization(info: &Info<'_>) -> bool {
    info.coding_independent_code_points.is_some()
        || info.mastering_display_color_volume.is_some()
        || info.content_light_level.is_some()
}

pub struct Raster {
    pub info: Info<'static>,
    pub pixels: Vec<u8>,
}

pub fn sha(bytes: &[u8]) -> String {
    hex::encode(Sha256::digest(bytes))
}

pub fn file_sha(path: &Path) -> Result<String> {
    reader_sha(File::open(path)?)
}

pub(crate) fn reader_sha(file: impl Read) -> Result<String> {
    copy_hash(file, std::io::sink())
}

/// Copy and hash the same byte stream, including bytes after the last PNG chunk.
pub fn copy_hash(mut file: impl Read, mut destination: impl Write) -> Result<String> {
    let mut hash = Sha256::new();
    let mut buffer = [0; 32768];
    loop {
        let n = file.read(&mut buffer)?;
        if n == 0 {
            break;
        }
        destination.write_all(&buffer[..n])?;
        hash.update(&buffer[..n]);
    }
    Ok(hex::encode(hash.finalize()))
}

/// Return a private copy of the exact approved file. Large pages spill to disk.
pub fn verified_reader(path: &Path, expected: &str) -> Result<tempfile::SpooledTempFile> {
    let source = File::open(path).with_context(|| format!("Open {}", path.display()))?;
    let mut snapshot = tempfile::spooled_tempfile(4 * 1024 * 1024);
    let digest = copy_hash(source, &mut snapshot)?;
    ensure!(digest == expected, "SHA-256 mismatch: {}", path.display());
    snapshot.rewind()?;
    Ok(snapshot)
}

impl Raster {
    /// Decode only the verified bytes, even if the source changes while decoding.
    pub fn load_verified(path: &Path, expected: &str) -> Result<Self> {
        Self::read_png(BufReader::new(verified_reader(path, expected)?))
    }

    pub fn load(path: &Path) -> Result<Self> {
        Self::read_png(BufReader::new(
            File::open(path).with_context(|| format!("Open {}", path.display()))?,
        ))
    }
    /// Decode a PNG from the supplied reader using the native page limits.
    pub fn read_png(reader: impl BufRead + Seek) -> Result<Self> {
        let mut decoder = png::Decoder::new(reader);
        decoder.set_limits(png::Limits {
            bytes: 512 * 1024 * 1024,
        });
        decoder.set_transformations(png::Transformations::EXPAND);
        let mut reader = decoder.read_info()?;
        let mut info = reader.info().clone();
        ensure!(
            info.animation_control.is_none(),
            "Animated PNG requires an explicit frame selection"
        );
        let count = (info.width as usize)
            .checked_mul(info.height as usize)
            .context("Image size overflows")?;
        ensure!(
            count > 0 && count <= MAX_PIXELS,
            "PNG exceeds the per-page pixel limit"
        );
        let mut pixels = vec![
            0;
            reader
                .output_buffer_size()
                .context("Unsupported PNG buffer length")?
        ];
        let output = reader.next_frame(&mut pixels)?;
        reader.finish()?;
        pixels.truncate(output.buffer_size());
        ensure!(
            matches!(output.bit_depth, BitDepth::Eight | BitDepth::Sixteen),
            "Expected 8- or 16-bit expanded PNG"
        );
        ensure!(
            output.color_type != ColorType::Indexed,
            "Palette expansion failed"
        );
        if output.color_type != info.color_type || output.bit_depth != info.bit_depth {
            info.sbit = None;
            info.bkgd = None;
        }
        info.color_type = output.color_type;
        info.bit_depth = output.bit_depth;
        info.trns = None;
        info.palette = None;
        info.interlaced = false;
        Ok(Self { info, pixels })
    }
    pub fn save(&self, path: &Path) -> Result<()> {
        let mut sink = BufWriter::new(File::create(path)?);
        self.write_png(&mut sink)?;
        sink.flush()?;
        Ok(())
    }
    pub(crate) fn write_png(&self, output: impl Write) -> Result<()> {
        let mut info = self.info.clone();
        // png decodes actual chunks into different fields from those its encoder reads.
        info.source_gamma = info.source_gamma.or(info.gama_chunk);
        info.source_chromaticities = info.source_chromaticities.or(info.chrm_chunk);
        let mut writer = png::Encoder::with_info(output, info)?.write_header()?;
        writer.write_image_data(&self.pixels)?;
        writer.finish()?;
        Ok(())
    }
    pub fn has_alpha(&self) -> bool {
        matches!(
            self.info.color_type,
            ColorType::GrayscaleAlpha | ColorType::Rgba
        )
    }
    pub fn bytes_per_sample(&self) -> usize {
        if self.info.bit_depth == BitDepth::Sixteen {
            2
        } else {
            1
        }
    }
    pub fn channels(&self) -> usize {
        self.info.color_type.samples()
    }
    pub fn max_sample(&self) -> u64 {
        if self.bytes_per_sample() == 2 {
            65535
        } else {
            255
        }
    }
    pub fn sample(&self, byte: usize) -> u64 {
        if self.bytes_per_sample() == 1 {
            u64::from(self.pixels[byte])
        } else {
            u64::from(u16::from_be_bytes([
                self.pixels[byte],
                self.pixels[byte + 1],
            ]))
        }
    }
    fn write_sample(&mut self, byte: usize, v: u64) {
        if self.bytes_per_sample() == 1 {
            self.pixels[byte] = v as u8;
        } else {
            self.pixels[byte..byte + 2].copy_from_slice(&(v as u16).to_be_bytes());
        }
    }
    pub fn paint(&mut self, x: u32, y: u32, ink: u8, coverage: u8) {
        if coverage == 0 {
            return;
        }
        let ch = self.channels();
        let step = self.bytes_per_sample();
        let base = (y as usize * self.info.width as usize + x as usize) * ch * step;
        let alpha = self.has_alpha();
        if !alpha {
            if coverage == 255 {
                if step == 1 {
                    let c = base;
                    for i in 0..ch {
                        self.pixels[c + i] = ink;
                    }
                } else {
                    let v = (u16::from(ink) * 257).to_be_bytes();
                    for i in 0..ch {
                        let b = base + i * 2;
                        self.pixels[b..b + 2].copy_from_slice(&v);
                    }
                }
                return;
            }
            if step == 1 {
                let cov = u32::from(coverage);
                let inv = 255 - cov;
                let src = u32::from(ink) * cov;
                for i in 0..ch {
                    let b = base + i;
                    let dst = u32::from(self.pixels[b]);
                    self.pixels[b] = ((src + dst * inv + 127) / 255) as u8;
                }
                return;
            }
            let src = u32::from(ink) * 257;
            let sa = u32::from(coverage) * 257;
            let inv = 65535 - sa;
            for i in 0..ch {
                let b = base + i * 2;
                let dst = u32::from(u16::from_be_bytes([self.pixels[b], self.pixels[b + 1]]));
                let v = ((src * sa + dst * inv + 32767) / 65535) as u16;
                self.pixels[b..b + 2].copy_from_slice(&v.to_be_bytes());
            }
            return;
        }
        let max = self.max_sample();
        let colors = ch - 1;
        let sa = u64::from(coverage) * max / 255;
        let da = self.sample(base + colors * step);
        let denominator = sa * max + da * (max - sa);
        let src = u64::from(ink) * max / 255;
        for c in 0..colors {
            let b = base + c * step;
            let v =
                (src * sa * max + self.sample(b) * da * (max - sa) + denominator / 2) / denominator;
            self.write_sample(b, v);
        }
        self.write_sample(base + colors * step, (denominator + max / 2) / max);
    }
    pub fn pixel_sha(&self) -> String {
        let mut h = Sha256::new();
        h.update(b"NumeraPNG-v1/straight-alpha/big-endian");
        h.update(self.info.width.to_be_bytes());
        h.update(self.info.height.to_be_bytes());
        h.update([self.info.color_type as u8, self.info.bit_depth as u8]);
        if let Some(p) = &self.info.icc_profile {
            h.update(b"icc");
            h.update(Sha256::digest(p));
        }
        if let Some(v) = self.info.srgb {
            h.update(b"srgb");
            h.update([v as u8]);
        }
        if let Some(v) = self.info.source_gamma {
            h.update(b"gamma");
            h.update(v.into_scaled().to_be_bytes());
        }
        if let Some(v) = self.info.source_chromaticities {
            h.update(b"chrm");
            h.update(v.to_be_bytes());
        }
        h.update(&self.pixels);
        hex::encode(h.finalize())
    }

    /// Select the digest recorded by a page revision or its derivative.
    pub fn pixel_sha_for(&self, version: PixelHashVersion) -> Result<String> {
        if version == PixelHashVersion::Legacy {
            return Ok(self.pixel_sha());
        }
        let info = &self.info;
        ensure!(
            !requires_color_normalization(info),
            "HDR/CICP artwork requires explicit color normalization"
        );
        let gamma = info.gama_chunk.or(info.source_gamma);
        let chromaticities = info.chrm_chunk.or(info.source_chromaticities);
        ensure!(
            info.gama_chunk
                .zip(info.source_gamma)
                .is_none_or(|(a, b)| a == b)
                && info
                    .chrm_chunk
                    .zip(info.source_chromaticities)
                    .is_none_or(|(a, b)| a == b),
            "Conflicting PNG color metadata"
        );
        let (gamma, chromaticities) = if info.srgb.is_some() {
            ensure!(
                info.icc_profile.is_none(),
                "Conflicting sRGB and ICC profile"
            );
            ensure!(
                gamma.is_none_or(|value| Some(value) == info.gamma()),
                "Conflicting sRGB and gAMA chunks"
            );
            if let Some(actual) = chromaticities {
                let expected = info
                    .chromaticities()
                    .context("Missing sRGB chromaticities")?;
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
            // Optional equivalent gAMA/cHRM fallbacks may be omitted by the encoder.
            (None, None)
        } else {
            (gamma, chromaticities)
        };
        let mut hash = Sha256::new();
        hash.update(b"NumeraPNG-v2/straight-alpha/big-endian");
        hash.update(info.width.to_be_bytes());
        hash.update(info.height.to_be_bytes());
        hash.update([info.color_type as u8, info.bit_depth as u8]);
        hash.update([u8::from(info.icc_profile.is_some())]);
        if let Some(profile) = &info.icc_profile {
            hash.update(Sha256::digest(profile));
        }
        hash.update([u8::from(info.srgb.is_some())]);
        if let Some(intent) = info.srgb {
            hash.update([intent as u8]);
        }
        hash.update([u8::from(gamma.is_some())]);
        if let Some(gamma) = gamma {
            hash.update(gamma.into_scaled().to_be_bytes());
        }
        hash.update([u8::from(chromaticities.is_some())]);
        if let Some(chromaticities) = chromaticities {
            hash.update(chromaticities.to_be_bytes());
        }
        hash.update(&self.pixels);
        Ok(hex::encode(hash.finalize()))
    }
}

pub fn save_mask(path: &Path, width: u32, height: u32, bytes: &[u8]) -> Result<()> {
    write_mask(BufWriter::new(File::create(path)?), width, height, bytes)
}

pub(crate) fn write_mask(
    mut file: impl Write,
    width: u32,
    height: u32,
    bytes: &[u8],
) -> Result<()> {
    let mut enc = png::Encoder::new(&mut file, width, height);
    enc.set_color(ColorType::Grayscale);
    enc.set_depth(BitDepth::Eight);
    let mut w = enc.write_header()?;
    w.write_image_data(bytes)?;
    w.finish()?;
    file.flush()?;
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    fn reference_opaque_paint(dst: u64, ink: u8, coverage: u8, max: u64) -> u64 {
        let sa = u64::from(coverage) * max / 255;
        let da = max;
        let denominator = sa * max + da * (max - sa);
        let src = u64::from(ink) * max / 255;
        (src * sa * max + dst * da * (max - sa) + denominator / 2) / denominator
    }

    #[test]
    fn opaque_paint_fast_path_matches_reference() {
        for (color, depth) in [
            (ColorType::Grayscale, BitDepth::Eight),
            (ColorType::Rgb, BitDepth::Eight),
        ] {
            let mut info = Info::with_size(1, 1);
            info.color_type = color;
            info.bit_depth = depth;
            let ch = color.samples();
            for ink in (0..=255u8).step_by(17) {
                for dst in (0..=255u8).step_by(17) {
                    for cov in 0..=255u8 {
                        let mut r = Raster {
                            info: info.clone(),
                            pixels: vec![dst; ch],
                        };
                        r.paint(0, 0, ink, cov);
                        let expected = reference_opaque_paint(u64::from(dst), ink, cov, 255) as u8;
                        assert_eq!(
                            r.pixels,
                            vec![expected; ch],
                            "ink={ink} dst={dst} cov={cov}"
                        );
                    }
                }
            }
        }
        let mut info = Info::with_size(1, 1);
        info.color_type = ColorType::Grayscale;
        info.bit_depth = BitDepth::Sixteen;
        for ink in [0u8, 1, 64, 127, 128, 200, 254, 255] {
            for dst in [0u16, 1, 257, 16384, 32767, 32768, 50000, 65534, 65535] {
                for cov in [0u8, 1, 2, 64, 127, 128, 200, 254, 255] {
                    let mut r = Raster {
                        info: info.clone(),
                        pixels: dst.to_be_bytes().to_vec(),
                    };
                    r.paint(0, 0, ink, cov);
                    let got = u16::from_be_bytes([r.pixels[0], r.pixels[1]]);
                    let expected = reference_opaque_paint(u64::from(dst), ink, cov, 65535) as u16;
                    assert_eq!(got, expected, "16-bit ink={ink} dst={dst} cov={cov}");
                }
            }
        }
    }
}
