mod lettering;

use super::{Edition, Input, Quality};
use anyhow::{Context, Result, bail, ensure};
use builder_delivery::PublicationApproval;
use builder_render::raster::Raster;
use flate2::{Compression, write::ZlibEncoder};
use png::BitDepth;
use std::{
    borrow::Cow,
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
pub(super) fn profile(page: &Raster) -> Result<Option<&[u8]>> {
    let inf = &page.info;
    let n = page.channels() - usize::from(page.has_alpha());
    ensure!(
        !builder_render::raster::requires_color_normalization(inf),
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
                    .as_chunks::<4>()
                    .0
                    .iter()
                    .zip(expected.as_chunks::<4>().0)
                    .all(|(a, b)| u32::from_be_bytes(*a).abs_diff(u32::from_be_bytes(*b)) <= 1),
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
fn raw_channels(page: &Raster) -> (Cow<'_, [u8]>, Vec<u8>) {
    // Opaque pages already store tightly packed color samples; borrow directly with zero copy.
    if !page.has_alpha() {
        return (Cow::Borrowed(&page.pixels), Vec::new());
    }
    let s = page.bytes_per_sample();
    let stride = page.channels() * s;
    let colors = stride - s;
    let mut rgb = Vec::with_capacity(page.pixels.len() / stride * colors);
    let mut alpha = Vec::with_capacity(page.pixels.len() / stride * s);
    for p in page.pixels.chunks_exact(stride) {
        rgb.extend_from_slice(&p[..colors]);
        alpha.extend_from_slice(&p[colors..]);
    }
    (Cow::Owned(rgb), alpha)
}
fn pdf_image(
    pdf: &mut Pdf<'_>,
    page: &Raster,
    quality: Quality,
    jpeg: Option<lettering::Jpeg>,
) -> Result<usize> {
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
    if let Some(encoded) = jpeg {
        let (jw, jh) = (encoded.width, encoded.height);
        pdf.stream(id,&format!("/Type /XObject /Subtype /Image /Width {jw} /Height {jh} /ColorSpace {colorspace} /BitsPerComponent 8 /Interpolate false /Filter /DCTDecode"),&encoded.data)?;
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
    let compressed;
    let content: &[u8] = if quality == Quality::Lossless {
        compressed = flate(&samples)?;
        &compressed
    } else {
        &samples
    };
    pdf.stream(id,&format!("/Type /XObject /Subtype /Image /Width {w} /Height {h} /ColorSpace {colorspace} /BitsPerComponent {bits} /Interpolate false{filter}{mask}"),content)?;
    Ok(id)
}
pub fn write(
    output: &mut File,
    book: &Input<'_>,
    edition: Edition,
    quality: Quality,
    approval: &PublicationApproval,
) -> Result<()> {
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
    for (index, entry) in book.data.pages.iter().enumerate() {
        let asset = book.asset(entry, edition)?;
        let image = Raster::read_png(std::io::BufReader::new(asset))?;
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
        let jpeg = matches!(quality, Quality::Low | Quality::Medium | Quality::High)
            .then(|| lettering::jpeg(&image, quality))
            .transpose()?;
        if matches!(edition, Edition::Lettered) {
            lettering::verify(approval, index, &entry.id, &image, quality, jpeg.as_ref())?;
        }
        let id = pdf_image(&mut pdf, &image, quality, jpeg)?;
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
