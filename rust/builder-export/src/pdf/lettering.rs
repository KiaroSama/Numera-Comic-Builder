//! Confirm that a region still changes a displayed PDF sample after white matting and encoding.
use super::Quality;
use anyhow::{Context, Result, ensure};
use builder_delivery::PublicationApproval;
use builder_render::{InkBounds, raster::Raster};
use image::{
    ExtendedColorType, ImageFormat, Rgb, RgbImage,
    codecs::jpeg::JpegEncoder,
    imageops::{FilterType, replace, resize},
};

pub(super) struct Jpeg {
    pub data: Vec<u8>,
    pub width: u32,
    pub height: u32,
}

fn paper_pixel(page: &Raster, x: u32, y: u32) -> [u64; 3] {
    let channels = page.channels();
    let colors = channels - usize::from(page.has_alpha());
    let step = page.bytes_per_sample();
    let at = (y as usize * page.info.width as usize + x as usize) * channels * step;
    let max = page.max_sample();
    let alpha = if page.has_alpha() {
        page.sample(at + colors * step)
    } else {
        max
    };
    let flat =
        |channel| (page.sample(at + channel * step) * alpha + max * (max - alpha) + max / 2) / max;
    if colors == 1 {
        [flat(0); 3]
    } else {
        [flat(0), flat(1), flat(2)]
    }
}

fn paper_rgb(page: &Raster, x: u32, y: u32, width: u32, height: u32) -> RgbImage {
    let max = page.max_sample();
    RgbImage::from_fn(width, height, |dx, dy| {
        Rgb(paper_pixel(page, x + dx, y + dy).map(|v| ((v * 255 + max / 2) / max) as u8))
    })
}

fn encode(original: RgbImage, grayscale: bool, quality: Quality) -> Result<Jpeg> {
    let (w, h) = original.dimensions();
    let (bound, q) = match quality {
        Quality::Low => (1200, 65),
        Quality::Medium => (2400, 85),
        _ => (w.max(h), 95),
    };
    let long = w.max(h);
    let img = if long > bound {
        let dim = |n: u32| {
            ((u64::from(n) * u64::from(bound) + u64::from(long) / 2) / u64::from(long)).max(1)
                as u32
        };
        resize(&original, dim(w), dim(h), FilterType::Lanczos3)
    } else {
        original
    };
    let mut data = Vec::new();
    let mut encoder = JpegEncoder::new_with_quality(&mut data, q);
    if grayscale {
        let gray: Vec<_> = img.pixels().map(|p| p[0]).collect();
        encoder.encode(&gray, img.width(), img.height(), ExtendedColorType::L8)?;
    } else {
        encoder.encode(
            img.as_raw(),
            img.width(),
            img.height(),
            ExtendedColorType::Rgb8,
        )?;
    }
    Ok(Jpeg {
        data,
        width: img.width(),
        height: img.height(),
    })
}

pub(super) fn jpeg(page: &Raster, quality: Quality) -> Result<Jpeg> {
    encode(
        paper_rgb(page, 0, 0, page.info.width, page.info.height),
        page.channels() - usize::from(page.has_alpha()) == 1,
        quality,
    )
}

fn decoded(jpeg: &Jpeg) -> Result<RgbImage> {
    Ok(
        image::load_from_memory_with_format(&jpeg.data, ImageFormat::Jpeg)
            .context("Read back PDF JPEG samples")?
            .into_rgb8(),
    )
}

fn differs_on_paper(
    page: &Raster,
    [left, top, right, bottom]: InkBounds,
    without: &Raster,
    [sx, sy]: [u32; 2],
) -> bool {
    (top..bottom).any(|y| {
        (left..right).any(|x| {
            paper_pixel(page, x, y) != paper_pixel(without, sx + (x - left), sy + (y - top))
        })
    })
}

fn differs_in_jpeg(
    page: &Raster,
    bounds: InkBounds,
    without: &Raster,
    source: [u32; 2],
    quality: Quality,
    reader: &RgbImage,
) -> Result<bool> {
    let [left, top, right, bottom] = bounds;
    let (w, h) = (page.info.width, page.info.height);
    let (ow, oh) = reader.dimensions();
    // An unscaled JPEG uses independently quantized aligned blocks. Keep a complete
    // neighboring MCU on every side for chroma interpolation at the comparison edge.
    // Lanczos downsampling needs its original input grid, including its rounding.
    let [x, y, end_x, end_y] = if (w, h) == (ow, oh) {
        [
            (left / 16).saturating_sub(1) * 16,
            (top / 16).saturating_sub(1) * 16,
            ((right.div_ceil(16) + 1) * 16).min(w),
            ((bottom.div_ceil(16) + 1) * 16).min(h),
        ]
    } else {
        [0, 0, w, h]
    };
    let mut comparison = paper_rgb(page, x, y, end_x - x, end_y - y);
    let region = paper_rgb(without, source[0], source[1], right - left, bottom - top);
    replace(
        &mut comparison,
        &region,
        i64::from(left - x),
        i64::from(top - y),
    );
    drop(region);
    let encoded = encode(
        comparison,
        page.channels() - usize::from(page.has_alpha()) == 1,
        quality,
    )?;
    let alternate = decoded(&encoded)?;
    let floor = |v, output, input| (u64::from(v) * u64::from(output) / u64::from(input)) as u32;
    let ceil =
        |v, output, input| (u64::from(v) * u64::from(output)).div_ceil(u64::from(input)) as u32;
    let dx = floor(x, ow, w);
    let dy = floor(y, oh, h);
    Ok((floor(top, oh, h)..ceil(bottom, oh, h)).any(|py| {
        (floor(left, ow, w)..ceil(right, ow, w))
            .any(|px| reader.get_pixel(px, py) != alternate.get_pixel(px - dx, py - dy))
    }))
}

pub(super) fn verify(
    approval: &PublicationApproval,
    index: usize,
    page_id: &str,
    page: &Raster,
    quality: Quality,
    encoded: Option<&Jpeg>,
) -> Result<()> {
    if encoded.is_none() && !page.has_alpha() {
        // Lossless opaque output carries precisely the native samples already verified.
        return Ok(());
    }
    let final_jpeg = encoded.map(decoded).transpose()?;
    approval.visit_omitted_text(index,|id,bounds,without,source|{
        let mut visible=differs_on_paper(page,bounds,without,source);
        if visible && let Some(reader)=&final_jpeg {
            visible=differs_in_jpeg(page,bounds,without,source,quality,reader)?;
        }
        ensure!(visible,"Page {page_id} region {id} has no visible contribution on the white PDF page at this quality");
        Ok(())
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn scaled_pdf_work_contract() -> Result<()> {
        // Width exercises both resampling paths and the unscaled MCU path.
        let mut info = png::Info::with_size(2501, 32);
        info.color_type = png::ColorType::Rgba;
        let mut page = Raster {
            info,
            pixels: vec![255; 2501 * 32 * 4],
        };
        let (width, height) = (23, 11);
        for y in 0..height {
            for x in 0..width {
                let offset = (y * 2501 + x) * 4;
                page.pixels[offset..offset + 4].copy_from_slice(&[0, 0, 0, 128]);
            }
        }
        let mut info = png::Info::with_size(width as u32, height as u32);
        info.color_type = png::ColorType::Rgba;
        let omitted = Raster {
            info,
            pixels: vec![255; width * height * 4],
        };
        let bounds = [0, 0, width as u32, height as u32];
        assert!(differs_on_paper(&page, bounds, &omitted, [0, 0]));
        for quality in [Quality::Low, Quality::Medium, Quality::High] {
            let final_image = decoded(&jpeg(&page, quality)?)?;
            assert!(differs_in_jpeg(
                &page,
                bounds,
                &omitted,
                [0, 0],
                quality,
                &final_image
            )?);
        }
        Ok(())
    }
    #[test]
    fn compare_scaled_page_reuse() -> Result<()> {
        let mut info = png::Info::with_size(2501, 32);
        info.color_type = png::ColorType::Rgba;
        let mut page = Raster {
            info,
            pixels: vec![255; 2501 * 32 * 4],
        };
        let mut info = png::Info::with_size(50, 20);
        info.color_type = png::ColorType::Rgba;
        let omitted = Raster {
            info,
            pixels: vec![255; 50 * 20 * 4],
        };
        let boxes = [
            [0, 0, 23, 11],
            [9, 7, 42, 22],
            [2480, 20, 2501, 32],
            [300, 0, 349, 17],
        ];
        for [x, y, r, b] in boxes {
            for row in y..b {
                for col in x..r {
                    let offset = ((row * 2501 + col) * 4) as usize;
                    page.pixels[offset..offset + 4].copy_from_slice(&[10, 34, 60, 128]);
                }
            }
        }
        for (name, q) in [
            ("low", Quality::Low),
            ("medium", Quality::Medium),
            ("lossless", Quality::Lossless),
        ] {
            let lossless = matches!(q, Quality::Lossless);
            let reference = if lossless {
                None
            } else {
                Some(decoded(&jpeg(&page, q)?)?)
            };
            for regions in [1, boxes.len()] {
                let mut baseline = Vec::new();
                for reuse in [false, true] {
                    let started = std::time::Instant::now();
                    let cache = (reuse && !lossless).then(|| paper_rgb(&page, 0, 0, 2501, 32));
                    let mut verdicts = Vec::new();
                    for &bounds in &boxes[..regions] {
                        let [x, y, r, b] = bounds;
                        let mut visible = differs_on_paper(&page, bounds, &omitted, [0, 0]);
                        if let Some(reader) = &reference {
                            let mut comparison = cache
                                .clone()
                                .unwrap_or_else(|| paper_rgb(&page, 0, 0, 2501, 32));
                            let region = paper_rgb(&omitted, 0, 0, r - x, b - y);
                            replace(&mut comparison, &region, i64::from(x), i64::from(y));
                            let alternate = decoded(&encode(comparison, false, q)?)?;
                            verdicts.push(alternate.into_raw());
                            visible &= differs_in_jpeg(&page, bounds, &omitted, [0, 0], q, reader)?;
                        }
                        assert!(visible);
                    }
                    if reuse {
                        assert_eq!(baseline, verdicts);
                    } else {
                        baseline = verdicts;
                    }
                    eprintln!(
                        "quality={name} regions={regions} reuse={reuse} additional_cached_bytes={} elapsed_us={}",
                        cache.as_ref().map_or(0, |x| x.as_raw().len()),
                        started.elapsed().as_micros()
                    );
                }
            }
        }
        Ok(())
    }
}
