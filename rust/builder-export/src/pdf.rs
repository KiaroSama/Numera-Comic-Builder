use super::{Edition, Input, Quality};
use anyhow::{Context, Result, bail, ensure};
use builder_render::raster::Raster;
use flate2::{Compression, write::ZlibEncoder};
use image::{
    ExtendedColorType, RgbImage,
    codecs::jpeg::JpegEncoder,
    imageops::{FilterType, resize},
};
use png::BitDepth;
use std::{
    fs::File,
    io::{BufWriter, Write},
};

struct Pdf<'a> {
    sink: BufWriter<&'a mut File>,
    pos: u64,
    offsets: Vec<u64>,
}
impl<'a> Pdf<'a> {
    fn new(file: &'a mut File) -> Result<Self> {
        let mut s = Self {
            sink: BufWriter::new(file),
            pos: 0,
            offsets: vec![0],
        };
        s.raw(b"%PDF-1.7\n%\xf0\xf1\xf2\xf3\n")?;
        Ok(s)
    }
    fn reserve(&mut self) -> usize {
        let id = self.offsets.len();
        self.offsets.push(0);
        id
    }
    fn raw(&mut self, bytes: &[u8]) -> Result<()> {
        self.sink.write_all(bytes)?;
        self.pos = self
            .pos
            .checked_add(bytes.len() as u64)
            .context("PDF exceeds 64-bit offset space")?;
        Ok(())
    }
    fn begin(&mut self, id: usize) -> Result<()> {
        ensure!(self.offsets[id] == 0, "Duplicate PDF object {id}");
        self.offsets[id] = self.pos;
        self.raw(format!("{id} 0 obj\n").as_bytes())
    }
    fn end(&mut self) -> Result<()> {
        self.raw(b"\nendobj\n")
    }
    fn object(&mut self, id: usize, data: &str) -> Result<()> {
        self.begin(id)?;
        self.raw(data.as_bytes())?;
        self.end()
    }
    fn stream(&mut self, id: usize, dict: &str, bytes: &[u8]) -> Result<()> {
        self.begin(id)?;
        self.raw(format!("<< {dict} /Length {} >>\nstream\n", bytes.len()).as_bytes())?;
        self.raw(bytes)?;
        self.raw(b"\nendstream")?;
        self.end()
    }
    fn finish(mut self, root: usize, info: usize) -> Result<()> {
        let id = self.reserve();
        let xref = self.pos;
        self.begin(id)?;
        let count = self.offsets.len();
        let length = count.checked_mul(11).context("Too many PDF objects")?;
        self.raw(format!("<< /Type /XRef /Size {count} /Root {root} 0 R /Info {info} 0 R /W [1 8 2] /Length {length} >>\nstream\n").as_bytes())?;
        self.raw(&[0, 0, 0, 0, 0, 0, 0, 0, 0, 255, 255])?;
        for i in 1..count {
            let offset = self.offsets[i];
            ensure!(offset > 0, "Unwritten PDF object {i}");
            self.raw(&[1])?;
            self.raw(&offset.to_be_bytes())?;
            self.raw(&[0, 0])?;
        }
        self.raw(format!("\nendstream\nendobj\nstartxref\n{xref}\n%%EOF\n").as_bytes())?;
        self.sink.flush()?;
        Ok(())
    }
}
fn pdf_text(text: &str) -> String {
    let mut out = String::from("<feff");
    for c in text.encode_utf16() {
        out.push_str(&format!("{c:04x}"));
    }
    out.push('>');
    out
}
fn flate(data: &[u8]) -> Result<Vec<u8>> {
    let mut e = ZlibEncoder::new(Vec::new(), Compression::default());
    e.write_all(data)?;
    Ok(e.finish()?)
}
fn profile(page: &Raster) -> Result<Option<&[u8]>> {
    let inf = &page.info;
    let n = page.channels() - usize::from(page.has_alpha());
    ensure!(
        inf.coding_independent_code_points.is_none()
            && inf.mastering_display_color_volume.is_none()
            && inf.content_light_level.is_none(),
        "HDR/CICP color metadata requires explicit normalization before PDF export"
    );
    if let Some(p) = inf.icc_profile.as_deref() {
        ensure!(
            p.len() >= 128
                && p.get(36..40) == Some(b"acsp")
                && p.get(16..20) == Some(if n == 1 { b"GRAY" } else { b"RGB " }),
            "ICC profile does not match PNG components"
        );
        ensure!(
            inf.srgb.is_none(),
            "PNG declares both ICC and sRGB color spaces"
        );
        return Ok(Some(p));
    }
    if inf.srgb.is_some() {
        if let Some(g) = inf.gama_chunk {
            ensure!(g.into_scaled() == 45455, "sRGB and gAMA chunks conflict");
        }
        if let Some(ch) = inf.chrm_chunk {
            let s = png::SourceChromaticities::new(
                (0.3127, 0.3290),
                (0.64, 0.33),
                (0.30, 0.60),
                (0.15, 0.06),
            );
            let actual = ch.to_be_bytes();
            let expected = s.to_be_bytes();
            ensure!(
                actual
                    .chunks_exact(4)
                    .zip(expected.chunks_exact(4))
                    .all(|(a, b)| u32::from_be_bytes([a[0], a[1], a[2], a[3]])
                        .abs_diff(u32::from_be_bytes([b[0], b[1], b[2], b[3]]))
                        <= 1),
                "sRGB and cHRM chunks conflict"
            );
        }
        let bytes: &[u8] = if n == 1 {
            include_bytes!("../assets/sGrey-v4.icc")
        } else {
            include_bytes!("../assets/sRGB-v4.icc")
        };
        return Ok(Some(bytes));
    }
    if inf.gama_chunk.is_some() || inf.chrm_chunk.is_some() {
        bail!("PNG gamma/chromaticities require an ICC profile or an explicit color normalization");
    }
    Ok(None)
}
fn raw_channels(page: &Raster) -> (Vec<u8>, Vec<u8>) {
    let s = page.bytes_per_sample();
    let stride = page.channels() * s;
    let colors = stride - usize::from(page.has_alpha()) * s;
    let mut rgb = Vec::with_capacity(page.pixels.len() / stride * colors);
    let mut alpha = Vec::with_capacity(page.pixels.len() / stride * (stride - colors));
    for p in page.pixels.chunks_exact(stride) {
        rgb.extend_from_slice(&p[..colors]);
        alpha.extend_from_slice(&p[colors..]);
    }
    (rgb, alpha)
}
fn jpeg(page: &Raster, quality: Quality) -> Result<(Vec<u8>, u32, u32)> {
    let w = page.info.width;
    let h = page.info.height;
    let stride = page.channels() * page.bytes_per_sample();
    let num = page.channels() - usize::from(page.has_alpha());
    let mut buf = Vec::with_capacity(w as usize * h as usize * 3);
    let max = page.max_sample();
    for b in (0..page.pixels.len()).step_by(stride) {
        let s = page.bytes_per_sample();
        let a = if page.has_alpha() {
            page.sample(b + num * s)
        } else {
            max
        };
        for i in 0..3 {
            let c = page.sample(b + (if num == 1 { 0 } else { i }) * s);
            let flat = (c * a + max * (max - a) + max / 2) / max;
            buf.push(((flat * 255 + max / 2) / max) as u8);
        }
    }
    let original = RgbImage::from_raw(w, h, buf).context("Invalid RGB derivative")?;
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
    let mut out = Vec::new();
    let mut encoder = JpegEncoder::new_with_quality(&mut out, q);
    if num == 1 {
        let gray: Vec<u8> = img.as_raw().chunks_exact(3).map(|p| p[0]).collect();
        encoder.encode(&gray, img.width(), img.height(), ExtendedColorType::L8)?;
    } else {
        encoder.encode(
            img.as_raw(),
            img.width(),
            img.height(),
            ExtendedColorType::Rgb8,
        )?;
    }
    Ok((out, img.width(), img.height()))
}
fn pdf_image(pdf: &mut Pdf<'_>, page: &Raster, quality: Quality) -> Result<usize> {
    let w = page.info.width;
    let h = page.info.height;
    let id = pdf.reserve();
    let n = page.channels() - usize::from(page.has_alpha());
    let bits = if page.info.bit_depth == BitDepth::Eight {
        8
    } else {
        16
    };
    let default_space = if n == 1 { "/DeviceGray" } else { "/DeviceRGB" };
    let colorspace = if let Some(bytes) = profile(page)? {
        let icc = pdf.reserve();
        pdf.stream(icc, &format!("/N {n} /Alternate {default_space}"), bytes)?;
        format!("[/ICCBased {icc} 0 R]")
    } else {
        default_space.to_owned()
    };
    if matches!(quality, Quality::Low | Quality::Medium | Quality::High) {
        let (data, jw, jh) = jpeg(page, quality)?;
        pdf.stream(id,&format!("/Type /XObject /Subtype /Image /Width {jw} /Height {jh} /ColorSpace {colorspace} /BitsPerComponent 8 /Interpolate false /Filter /DCTDecode"),&data)?;
        return Ok(id);
    }
    let (samples, alpha) = raw_channels(page);
    let filter = if quality == Quality::Lossless {
        " /Filter /FlateDecode"
    } else {
        ""
    };
    let mask = if !alpha.is_empty() {
        let a = pdf.reserve();
        let content = if quality == Quality::Lossless {
            flate(&alpha)?
        } else {
            alpha
        };
        pdf.stream(a,&format!("/Type /XObject /Subtype /Image /Width {w} /Height {h} /ColorSpace /DeviceGray /BitsPerComponent {bits} /Interpolate false{filter}"),&content)?;
        format!(" /SMask {a} 0 R")
    } else {
        String::new()
    };
    let content = if quality == Quality::Lossless {
        flate(&samples)?
    } else {
        samples
    };
    pdf.stream(id,&format!("/Type /XObject /Subtype /Image /Width {w} /Height {h} /ColorSpace {colorspace} /BitsPerComponent {bits} /Interpolate false{filter}{mask}"),&content)?;
    Ok(id)
}
pub fn write(output: &mut File, book: &Input, edition: Edition, quality: Quality) -> Result<()> {
    let mut pdf = Pdf::new(output)?;
    let catalog = pdf.reserve();
    let tree = pdf.reserve();
    let metadata = pdf.reserve();
    pdf.object(catalog,&format!("<< /Type /Catalog /Pages {tree} 0 R /Lang (en) /ViewerPreferences << /Direction {} >> >>",if book.data.reading_direction=="rtl"{"/R2L"}else{"/L2R"}))?;
    pdf.object(
        metadata,
        &format!(
            "<< /Title {} /Producer (Numera Comic Builder) >>",
            pdf_text(&book.data.title)
        ),
    )?;
    let mut children = String::new();
    for entry in &book.data.pages {
        let path = book.asset(entry, edition)?;
        let image = Raster::load(&path)?;
        ensure!(
            entry.width == image.info.width && entry.height == image.info.height,
            "Page {} dimensions changed",
            entry.id
        );
        let w = f64::from(entry.width) * 72.0 / book.data.dpi;
        let h = f64::from(entry.height) * 72.0 / book.data.dpi;
        ensure!(
            w > 0.0 && h > 0.0 && w <= 14400.0 && h <= 14400.0,
            "Page exceeds PDF 1.7 size limits at chosen DPI"
        );
        let id = pdf_image(&mut pdf, &image, quality)?;
        let content = pdf.reserve();
        let paint = format!("q\n{w:.8} 0 0 {h:.8} 0 0 cm\n/PageImage Do\nQ\n");
        pdf.stream(content, "", paint.as_bytes())?;
        let page = pdf.reserve();
        pdf.object(page,&format!("<< /Type /Page /Parent {tree} 0 R /MediaBox [0 0 {w:.8} {h:.8}] /Resources << /XObject << /PageImage {id} 0 R >> >> /Contents {content} 0 R >>"))?;
        children.push_str(&format!("{page} 0 R "));
    }
    pdf.object(
        tree,
        &format!(
            "<< /Type /Pages /Count {} /Kids [{children}] >>",
            book.data.pages.len()
        ),
    )?;
    pdf.finish(catalog, metadata)
}
