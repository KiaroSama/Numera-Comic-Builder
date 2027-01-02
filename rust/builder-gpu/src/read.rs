//! Decoding stays at source precision. Published page masters are single-frame PNG.
use anyhow::{Context, Result, ensure};
use png::{BitDepth, ColorType, Info, Reader};
use std::{fs::File, io::BufReader, path::Path};

#[cfg(feature = "hardware")]
use crate::Pixel;
use crate::TILE_PIXELS;

type Rows = Reader<BufReader<File>>;

// Three decoder scanlines plus a fixed-size compute tile, independent of page height.
const MAX_ROW_BYTES: usize = 8 * 1024 * 1024;

pub(crate) struct Pages {
    clean: Rows,
    lettered: Rows,
    mask: Rows,
    pub width: u32,
    pub height: u32,
    pub bits: BitDepth,
    pub color: ColorType,
    page_stride: usize,
    mask_stride: usize,
}

fn open(path: &Path) -> Result<Rows> {
    let file = File::open(path).with_context(|| format!("Open {}", path.display()))?;
    let mut decoder = png::Decoder::new(BufReader::new(file));
    decoder.set_limits(png::Limits { bytes: 32 << 20 });
    decoder.set_transformations(png::Transformations::IDENTITY);
    let reader = decoder
        .read_info()
        .with_context(|| format!("Read PNG header {}", path.display()))?;
    let info = reader.info();
    ensure!(
        !info.interlaced,
        "Page verification requires non-interlaced publication PNGs: {}",
        path.display()
    );
    ensure!(
        info.animation_control.is_none(),
        "A publication page must have one frame"
    );
    ensure!(
        matches!(info.bit_depth, BitDepth::Eight | BitDepth::Sixteen),
        "Expected 8- or 16-bit publication PNG samples"
    );
    ensure!(
        info.color_type != ColorType::Indexed,
        "A publication page must have direct samples"
    );
    let stride = stride(info);
    ensure!(
        u64::from(info.width) * stride as u64 <= MAX_ROW_BYTES as u64,
        "PNG scanline exceeds the verification memory limit"
    );
    Ok(reader)
}

fn stride(info: &Info<'_>) -> usize {
    info.color_type.samples()
        * if info.bit_depth == BitDepth::Sixteen {
            2
        } else {
            1
        }
}

fn valid_srgb_fallback(info: &Info<'_>) -> bool {
    let Some(expected) = info.chromaticities() else {
        return false;
    };
    info.icc_profile.is_none()
        && [info.gama_chunk, info.source_gamma]
            .into_iter()
            .flatten()
            .all(|gamma| Some(gamma) == info.gamma())
        && [info.chrm_chunk, info.source_chromaticities]
            .into_iter()
            .flatten()
            .all(|primaries| {
                primaries
                    .to_be_bytes()
                    .as_chunks::<4>()
                    .0
                    .iter()
                    .zip(expected.to_be_bytes().as_chunks::<4>().0)
                    .all(|(a, b)| u32::from_be_bytes(*a).abs_diff(u32::from_be_bytes(*b)) <= 1)
            })
}

fn comparable(a: &Info<'_>, b: &Info<'_>) -> bool {
    a.bit_depth == b.bit_depth
        && a.color_type == b.color_type
        && a.sbit == b.sbit
        && a.trns == b.trns
        && a.srgb == b.srgb
        && if a.srgb.is_some() {
            valid_srgb_fallback(a) && valid_srgb_fallback(b)
        } else {
            a.source_gamma == b.source_gamma
                && a.source_chromaticities == b.source_chromaticities
                && a.gama_chunk == b.gama_chunk
                && a.chrm_chunk == b.chrm_chunk
        }
        && a.icc_profile == b.icc_profile
        && a.coding_independent_code_points == b.coding_independent_code_points
        && a.mastering_display_color_volume == b.mastering_display_color_volume
        && a.content_light_level == b.content_light_level
}

impl Pages {
    pub fn open(clean: &Path, lettered: &Path, mask: &Path) -> Result<Self> {
        let clean = open(clean)?;
        let lettered = open(lettered)?;
        let mask = open(mask)?;
        let a = clean.info();
        let b = lettered.info();
        let m = mask.info();
        let (width, height) = (a.width, a.height);
        ensure!(
            (width, height) == (b.width, b.height) && (width, height) == (m.width, m.height),
            "Clean page, lettered page and text mask dimensions must match"
        );
        ensure!(
            comparable(a, b),
            "Page sample type, alpha semantics or color profile differs between editions"
        );
        ensure!(
            m.color_type == ColorType::Grayscale && m.trns.is_none(),
            "Text mask must have one grayscale channel and no transparent key"
        );
        Ok(Self {
            width,
            height,
            bits: a.bit_depth,
            color: a.color_type,
            page_stride: stride(a),
            mask_stride: stride(m),
            clean,
            lettered,
            mask,
        })
    }

    /// Direct CPU scanline comparison avoiding per-pixel packing into GPU `Pixel` structs.
    pub fn scan_cpu(&mut self) -> Result<(u64, u64, u64, u64, Option<u64>, u64)> {
        let mut offset = 0u64;
        let mut changed = 0u64;
        let mut outside = 0u64;
        let mut covered = 0u64;
        let mut first = None;
        let width = self.width as usize;
        let p_stride = self.page_stride;
        let m_stride = self.mask_stride;
        for _ in 0..self.height {
            let a = self.clean.next_row()?.context("Clean PNG ended early")?;
            let b = self
                .lettered
                .next_row()?
                .context("Lettered PNG ended early")?;
            let m = self.mask.next_row()?.context("Text mask ended early")?;
            let ad = a.data();
            let bd = b.data();
            let md = m.data();
            ensure!(
                ad.len() == width * p_stride
                    && bd.len() == width * p_stride
                    && md.len() == width * m_stride,
                "Unexpected PNG scanline length"
            );
            // Unchanged rows only need covered mask counts.
            if ad == bd {
                if m_stride == 1 {
                    covered += md.iter().filter(|&&v| v != 0).count() as u64;
                } else {
                    for mp in md.chunks_exact(m_stride) {
                        if mp.iter().any(|&v| v != 0) {
                            covered += 1;
                        }
                    }
                }
                offset += width as u64;
                continue;
            }
            if m_stride == 1 {
                for (col, ((ap, bp), &mv)) in ad
                    .chunks_exact(p_stride)
                    .zip(bd.chunks_exact(p_stride))
                    .zip(md.iter())
                    .enumerate()
                {
                    let mask_on = mv != 0;
                    if mask_on {
                        covered += 1;
                    }
                    if ap != bp {
                        changed += 1;
                        if !mask_on {
                            outside += 1;
                            first.get_or_insert(offset + col as u64);
                        }
                    }
                }
            } else {
                for (col, ((ap, bp), mp)) in ad
                    .chunks_exact(p_stride)
                    .zip(bd.chunks_exact(p_stride))
                    .zip(md.chunks_exact(m_stride))
                    .enumerate()
                {
                    let mask_on = mp.iter().any(|&v| v != 0);
                    if mask_on {
                        covered += 1;
                    }
                    if ap != bp {
                        changed += 1;
                        if !mask_on {
                            outside += 1;
                            first.get_or_insert(offset + col as u64);
                        }
                    }
                }
            }
            offset += width as u64;
        }
        self.clean.finish()?;
        self.lettered.finish()?;
        self.mask.finish()?;
        let cpu_tiles = offset.div_ceil(TILE_PIXELS as u64);
        Ok((offset, changed, outside, covered, first, cpu_tiles))
    }

    #[cfg(feature = "hardware")]
    pub fn scan(&mut self, mut visit: impl FnMut(&[Pixel]) -> Result<()>) -> Result<()> {
        let mut tile = Vec::with_capacity(TILE_PIXELS);
        for _ in 0..self.height {
            let a = self.clean.next_row()?.context("Clean PNG ended early")?;
            let b = self
                .lettered
                .next_row()?
                .context("Lettered PNG ended early")?;
            let m = self.mask.next_row()?.context("Text mask ended early")?;
            let width = self.width as usize;
            ensure!(
                a.data().len() == width * self.page_stride
                    && b.data().len() == width * self.page_stride
                    && m.data().len() == width * self.mask_stride,
                "Unexpected PNG scanline length"
            );
            for ((a, b), m) in a
                .data()
                .chunks_exact(self.page_stride)
                .zip(b.data().chunks_exact(self.page_stride))
                .zip(m.data().chunks_exact(self.mask_stride))
            {
                tile.push(Pixel::new(a, b, m.iter().any(|&v| v != 0)));
                if tile.len() == TILE_PIXELS {
                    visit(&tile)?;
                    tile.clear();
                }
            }
        }
        if !tile.is_empty() {
            visit(&tile)?;
        }
        self.clean.finish()?;
        self.lettered.finish()?;
        self.mask.finish()?;
        Ok(())
    }
}
