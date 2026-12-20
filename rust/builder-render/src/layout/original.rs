//! Keep the accepted encoded artifact and derive a separate sample-exact working PNG as needed.
use super::plate::{Source, checked_dir, keep, positive_dimensions};
use crate::{
    raster::{Raster, file_sha},
    safe_asset,
};
use anyhow::{Context, Result, bail, ensure};
use image::{ImageDecoder, ImageFormat, ImageReader, Limits};
use png::{BitDepth, ColorType, Info};
use std::{
    fs::File,
    io::{self, BufReader, Read, Seek},
    path::Path,
};
use tempfile::NamedTempFile;

const ENCODED_LIMIT: u64 = 128 << 20;
const DECODED_LIMIT: u64 = 384 << 20;

fn decode(path: &Path, format: ImageFormat) -> Result<(Raster, &'static str)> {
    let mut reader = ImageReader::with_format(BufReader::new(File::open(path)?), format);
    let mut limits = Limits::default();
    limits.max_alloc = Some(DECODED_LIMIT);
    reader.limits(limits);
    let mut decoder = reader.into_decoder()?;
    let (width, height) = decoder.dimensions();
    positive_dimensions(width, height)?;
    let (kind, bits) = match decoder.color_type() {
        image::ColorType::L8 => (ColorType::Grayscale, BitDepth::Eight),
        image::ColorType::La8 => (ColorType::GrayscaleAlpha, BitDepth::Eight),
        image::ColorType::Rgb8 => (ColorType::Rgb, BitDepth::Eight),
        image::ColorType::Rgba8 => (ColorType::Rgba, BitDepth::Eight),
        image::ColorType::L16 => (ColorType::Grayscale, BitDepth::Sixteen),
        image::ColorType::La16 => (ColorType::GrayscaleAlpha, BitDepth::Sixteen),
        image::ColorType::Rgb16 => (ColorType::Rgb, BitDepth::Sixteen),
        image::ColorType::Rgba16 => (ColorType::Rgba, BitDepth::Sixteen),
        other => bail!("Unsupported native decoded sample type {other:?}"),
    };
    let n = decoder.total_bytes();
    ensure!(
        n <= DECODED_LIMIT,
        "Original exceeds the decoded byte limit"
    );
    let mut info = Info::with_size(width, height);
    info.color_type = kind;
    info.bit_depth = bits;
    let profile = decoder.icc_profile()?;
    let expected = if matches!(kind, ColorType::Grayscale | ColorType::GrayscaleAlpha) {
        b"GRAY"
    } else {
        b"RGB "
    };
    let policy = match profile {
        None => "not_present",
        Some(bytes)
            if bytes.len() >= 128
                && bytes.get(36..40) == Some(b"acsp")
                && bytes.get(16..20) == Some(expected.as_slice()) =>
        {
            info.icc_profile = Some(bytes.into());
            "copied_to_working_png"
        }
        // For instance, the JPEG decoder outputs RGB samples from a CMYK source.
        // The archived original retains its source-device profile.
        Some(_) => "retained_in_original_only_incompatible_with_decoded_components",
    };
    let mut pixels = vec![0; usize::try_from(n)?];
    decoder.read_image(&mut pixels)?;
    if cfg!(target_endian = "little") && bits == BitDepth::Sixteen {
        for component in pixels.as_chunks_mut::<2>().0 {
            component.swap(0, 1);
        }
    }
    Ok((Raster { info, pixels }, policy))
}
pub(super) fn stage(input: &Path, out: &Path, asset: &str, digest: &str) -> Result<Source> {
    let original = safe_asset(input, asset)?;
    let mut stream = File::open(original)?;
    ensure!(
        stream.metadata()?.len() <= ENCODED_LIMIT,
        "Original image exceeds the encoded size limit"
    );
    let mut magic = [0; 16];
    stream.read_exact(&mut magic)?;
    stream.rewind()?;
    let format = image::guess_format(&magic)?;
    let extension = match format {
        ImageFormat::Png => "png",
        ImageFormat::Jpeg => "jpg",
        ImageFormat::WebP => "webp",
        _ => bail!("Unsupported original image format for {asset}"),
    };
    let dir = checked_dir(out, "assets/originals")?;
    let mut copy = NamedTempFile::new_in(&dir)?;
    let n = io::copy(&mut stream.take(ENCODED_LIMIT + 1), &mut copy)?;
    let actual_digest = file_sha(copy.path())?;
    ensure!(
        n <= ENCODED_LIMIT && actual_digest == digest,
        "Original image digest/size mismatch for {asset}"
    );
    let reference = format!("assets/originals/{digest}.{extension}");
    let original_path = dir.join(format!("{actual_digest}.{extension}"));
    if format == ImageFormat::Png {
        // Read the validated temporary file before publishing a permanent name.
        let mut decoder = png::Decoder::new(BufReader::new(copy.reopen()?));
        let info = decoder.read_header_info()?;
        positive_dimensions(info.width, info.height)?;
        keep(copy, &original_path, digest)?;
        return Ok(Source {
            path: original_path,
            reference: reference.clone(),
            working: reference,
            working_sha: digest.to_owned(),
            width: info.width,
            height: info.height,
            sixteen: info.bit_depth == BitDepth::Sixteen,
            encoding: extension,
            icc_policy: "original_png_preserved",
        });
    }
    let (decoded, icc_policy) = decode(copy.path(), format)?;
    keep(copy, &original_path, digest)?;
    let dir = checked_dir(out, "assets/working")?;
    let tmp = NamedTempFile::new_in(&dir)?;
    decoded.save(tmp.path())?;
    let checked = Raster::load(tmp.path()).context("Read back working PNG")?;
    ensure!(
        checked.pixel_sha() == decoded.pixel_sha(),
        "Working PNG differs from the decoded original"
    );
    let working_sha = file_sha(tmp.path())?;
    let working = format!("assets/working/{working_sha}.png");
    let path = out.join(&working);
    keep(tmp, &path, &working_sha)?;
    Ok(Source {
        path,
        reference,
        working,
        working_sha,
        width: decoded.info.width,
        height: decoded.info.height,
        sixteen: decoded.info.bit_depth == BitDepth::Sixteen,
        encoding: extension,
        icc_policy,
    })
}
