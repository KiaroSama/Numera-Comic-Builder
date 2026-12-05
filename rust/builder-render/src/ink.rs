use crate::raster::Raster;
use anyhow::{Result, ensure};

/// A half-open rectangle in native canvas coordinates.
pub type InkBounds = [u32; 4];

/// Paint glyphs in canvas coordinates, optionally into a smaller replay rectangle.
pub struct InkCanvas<'a> {
    raster: &'a mut Raster,
    support: Option<&'a mut [u8]>,
    size: [u32; 2],
    bounds: InkBounds,
}

impl<'a> InkCanvas<'a> {
    pub fn full(raster: &'a mut Raster, support: &'a mut [u8]) -> Self {
        let size = [raster.info.width, raster.info.height];
        Self {
            raster,
            support: Some(support),
            size,
            bounds: [0, 0, size[0], size[1]],
        }
    }

    pub fn dimensions(&self) -> [u32; 2] {
        self.size
    }

    pub fn records_support(&self) -> bool {
        self.support.is_some()
    }

    pub fn bounds(&self) -> InkBounds {
        self.bounds
    }

    pub fn paint(&mut self, x: u32, y: u32, ink: u8, alpha: u8) {
        let [left, top, right, bottom] = self.bounds;
        if alpha == 0 || x < left || x >= right || y < top || y >= bottom {
            return;
        }
        if let Some(support) = &mut self.support {
            let i = y as usize * self.size[0] as usize + x as usize;
            support[i] = support[i].max(alpha);
        }
        self.raster.paint(x - left, y - top, ink, alpha);
    }
}

fn intersects(a: InkBounds, b: InkBounds) -> bool {
    a[0] < b[2] && b[0] < a[2] && a[1] < b[3] && b[1] < a[3]
}

fn rows(raster: &Raster, [left, top, right, bottom]: InkBounds) -> impl Iterator<Item = &[u8]> {
    let stride = raster.bytes_per_sample() * raster.channels();
    let row = raster.info.width as usize * stride;
    raster
        .pixels
        .chunks_exact(row)
        .skip(top as usize)
        .take((bottom - top) as usize)
        .map(move |row| &row[left as usize * stride..right as usize * stride])
}

fn pixels_differ<'a>(
    model: &Raster,
    a: impl Iterator<Item = &'a [u8]>,
    b: impl Iterator<Item = &'a [u8]>,
) -> bool {
    let stride = model.bytes_per_sample() * model.channels();
    let alpha = model.has_alpha().then(|| stride - model.bytes_per_sample());
    a.zip(b).any(|(a, b)| {
        a.chunks_exact(stride)
            .zip(b.chunks_exact(stride))
            .any(|(a, b)| {
                a != b && alpha.is_none_or(|i| a[i..].iter().chain(&b[i..]).any(|&v| v != 0))
            })
    })
}

/// Replay all other intersecting layers on the clean pixels underneath one region.
pub fn visit_omitted_ink(
    clean: &Raster,
    layers: &[(&str, Option<InkBounds>)],
    mut replay: impl FnMut(usize, &mut InkCanvas<'_>) -> Result<()>,
    mut visit: impl FnMut(&str, InkBounds, &Raster, [u32; 2]) -> Result<()>,
) -> Result<()> {
    for (index, &(region_id, extent)) in layers.iter().enumerate() {
        let Some(bounds) = extent else { continue };
        ensure!(
            bounds[0] < bounds[2]
                && bounds[1] < bounds[3]
                && bounds[2] <= clean.info.width
                && bounds[3] <= clean.info.height,
            "Invalid lettering bounds in {region_id}"
        );
        let mut neighbors = layers.iter().enumerate().filter_map(|(i, (_, other))| {
            (i != index && other.is_some_and(|extent| intersects(extent, bounds))).then_some(i)
        });
        let Some(first) = neighbors.next() else {
            visit(region_id, bounds, clean, [bounds[0], bounds[1]])?;
            continue;
        };
        let mut info = clean.info.clone();
        info.width = bounds[2] - bounds[0];
        info.height = bounds[3] - bounds[1];
        let mut comparison = Raster {
            info,
            pixels: rows(clean, bounds).flatten().copied().collect(),
        };
        let mut cropped = InkCanvas {
            raster: &mut comparison,
            support: None,
            size: [clean.info.width, clean.info.height],
            bounds,
        };
        for other in std::iter::once(first).chain(neighbors) {
            replay(other, &mut cropped)?;
        }
        visit(region_id, bounds, &comparison, [0, 0])?;
    }
    Ok(())
}

/// Each region must change a visible final sample relative to omitting its glyphs.
pub fn require_visible_ink(
    page_id: &str,
    clean: &Raster,
    final_page: &Raster,
    layers: &[(&str, Option<InkBounds>)],
    replay: impl FnMut(usize, &mut InkCanvas<'_>) -> Result<()>,
) -> Result<()> {
    visit_omitted_ink(
        clean,
        layers,
        replay,
        |region_id, bounds, comparison, [x, y]| {
            let local = [
                x,
                y,
                x + (bounds[2] - bounds[0]),
                y + (bounds[3] - bounds[1]),
            ];
            ensure!(
                pixels_differ(clean, rows(final_page, bounds), rows(comparison, local)),
                "Page {page_id} region {region_id} has no visible contribution; adjust ink, outline or layer overlap"
            );
            Ok(())
        },
    )
}
