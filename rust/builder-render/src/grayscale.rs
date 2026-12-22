//! Derive a monochrome reference while preserving native geometry and straight alpha.
use crate::raster::Raster;
use anyhow::{Result, ensure};
use png::{BitDepth, ColorType, Info};
use std::io::Cursor;

pub(crate) fn intensity(image: &Raster, offset: usize) -> u64 {
    let s = image.bytes_per_sample();
    if image.channels() - usize::from(image.has_alpha()) == 1 {
        return image.sample(offset);
    }
    (299 * image.sample(offset)
        + 587 * image.sample(offset + s)
        + 114 * image.sample(offset + 2 * s)
        + 500)
        / 1000
}

/// Return Gray or GrayAlpha at the original bit depth using BT.601 encoded-sample intensity.
/// Invisible RGB pixels also retain their calculated intensity and their original zero alpha.
pub fn grayscale_reference_png(rgb_png: &[u8]) -> Result<Vec<u8>> {
    ensure!(
        rgb_png.len() <= 128 << 20,
        "Reference PNG exceeds the encoded size limit"
    );
    let image = Raster::read_png(Cursor::new(rgb_png))?;
    ensure!(
        matches!(image.info.color_type, ColorType::Rgb | ColorType::Rgba),
        "Reference derivative requires a color PNG"
    );
    let mut info = Info::with_size(image.info.width, image.info.height);
    info.bit_depth = image.info.bit_depth;
    info.color_type = if image.has_alpha() {
        ColorType::GrayscaleAlpha
    } else {
        ColorType::Grayscale
    };
    // A color ICC profile cannot be assigned to a grayscale PNG. Explicit transfer and
    // physical-pixel metadata continue to describe the derived samples.
    info.srgb = image.info.srgb;
    // The decoder records the encoded gAMA chunk separately from the encoder field.
    info.source_gamma = image.info.source_gamma.or(image.info.gama_chunk);
    info.pixel_dims = image.info.pixel_dims;
    let step = image.bytes_per_sample();
    let stride = image.channels() * step;
    let mut pixels =
        Vec::with_capacity(image.pixels.len() / stride * info.color_type.samples() * step);
    for i in (0..image.pixels.len()).step_by(stride) {
        let val = intensity(&image, i);
        if info.bit_depth == BitDepth::Sixteen {
            pixels.extend_from_slice(&(val as u16).to_be_bytes());
        } else {
            pixels.push(val as u8);
        }
        if image.has_alpha() {
            pixels.extend_from_slice(&image.pixels[i + stride - step..i + stride]);
        }
    }
    let mut bytes = Vec::new();
    Raster { info, pixels }.write_png(&mut bytes)?;
    Ok(bytes)
}
