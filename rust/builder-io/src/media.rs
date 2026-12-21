use super::*;
use image::{ImageDecoder, ImageReader};
use pdf_oxide::PdfDocument;
use std::cmp::Ordering;
use unicode_properties::{GeneralCategory, UnicodeGeneralCategory};

pub(super) fn image_ext(ext: &str) -> bool {
    matches!(
        ext,
        "jpg" | "jpeg" | "png" | "bmp" | "webp" | "tiff" | "tif"
    )
}
pub(super) fn metadata(bytes: &[u8]) -> Result<(u32, u32, u8, String)> {
    let reader = ImageReader::new(Cursor::new(bytes)).with_guessed_format()?;
    let format = reader.format().context("Unknown image encoding")?;
    let mut decoder = reader.into_decoder()?;
    let (w, h) = decoder.dimensions();
    ensure!(
        w > 0 && h > 0 && u64::from(w) * u64::from(h) <= MAX_PIXELS,
        "Image dimensions exceed the supported bounds"
    );
    let rot = decoder.orientation()?.to_exif();
    Ok((w, h, rot, format.to_mime_type().to_owned()))
}

pub(super) fn readable_raster(bytes: &[u8]) -> bool {
    metadata(bytes).is_ok() && image::load_from_memory(bytes).is_ok()
}

fn frames(bytes: &[u8], sel: Selection, offset: usize) -> Result<Vec<(u32, u32, u8)>> {
    frames_bounded(bytes, sel, offset, MAX_PAGES)
}

fn frames_bounded(
    bytes: &[u8],
    sel: Selection,
    offset: usize,
    limit: usize,
) -> Result<Vec<(u32, u32, u8)>> {
    let remaining = limit
        .checked_sub(offset)
        .filter(|n| *n > 0)
        .context("Source exceeds the page limit")?;
    let (w, h, o, m) = metadata(bytes)?;
    if m != "image/tiff" {
        // Header metadata is enough to count an unselected page. A selected
        // scan must also have readable pixels before it can replace a book.
        if sel.contains(offset + 1) {
            image::load_from_memory(bytes).context("Cannot decode scan pixels")?;
        }
        return Ok(vec![(w, h, o)]);
    }
    let mut d = tiff::decoder::Decoder::new(Cursor::new(bytes))?;
    let mut out = vec![];
    loop {
        ensure!(out.len() < remaining, "Source exceeds the page limit");
        let (width, height) = d.dimensions()?;
        ensure!(
            u64::from(width) * u64::from(height) <= MAX_PIXELS,
            "TIFF frame exceeds pixel limit"
        );
        let orientation = d
            .find_tag_unsigned::<u16>(tiff::tags::Tag::Orientation)?
            .unwrap_or(1);
        ensure!((1..=8).contains(&orientation), "Invalid TIFF orientation");
        out.push((width, height, orientation as u8));
        if sel.contains(offset + out.len()) {
            d.read_image().context("Cannot decode TIFF frame pixels")?;
        }
        if !d.more_images() {
            break;
        }
        ensure!(out.len() < remaining, "Source exceeds the page limit");
        d.next_image()?;
    }
    Ok(out)
}
pub(super) fn append_image(
    bytes: &[u8],
    project: &Path,
    sel: Selection,
    label: &str,
    offset: usize,
    pages: &mut Vec<SourcePage>,
) -> Result<usize> {
    append_image_with(bytes, sel, label, offset, pages, |data| {
        asset(project, data)
    })
}

fn append_image_with(
    bytes: &[u8],
    sel: Selection,
    label: &str,
    offset: usize,
    pages: &mut Vec<SourcePage>,
    store: impl Fn(&[u8]) -> Result<String>,
) -> Result<usize> {
    let fmt = ImageReader::new(Cursor::new(bytes))
        .with_guessed_format()?
        .format()
        .context("Unknown image format")?;
    let frame_data =
        frames(bytes, sel, offset).with_context(|| format!("Cannot read image {label}"))?;
    let count = frame_data.len();
    let mut stored = None;
    for (i, (w, h, orientation)) in frame_data.into_iter().enumerate() {
        let n = offset + i + 1;
        if !sel.contains(n) {
            continue;
        }
        let mut p = SourcePage::new(n, label);
        let loc = json!({"member":label,"frame":i+1,"orientation":orientation,"coordinate_space":"encoded_pixels","rect":[0,0,w,h]});
        p.geometry = Some(loc.clone());
        if stored.is_none() {
            stored = Some(store(bytes)?);
        }
        let key = stored.as_deref().context("Missing stored scan asset")?;
        attach_picture(&mut p, key, fmt.to_mime_type(), (w, h), loc.clone());
        review(
            &mut p,
            "Image page needs vision or reviewed OCR",
            json!({"asset":key,"source":loc}),
        );
        pages.push(p);
    }
    Ok(count)
}
pub(super) fn single_image(
    bytes: &[u8],
    project: &Path,
    sel: Selection,
    label: &str,
) -> Result<(usize, Vec<SourcePage>)> {
    let mut p = vec![];
    let n = append_image(bytes, project, sel, label, 0, &mut p)?;
    Ok((n, p))
}
// Each Unicode decimal set runs from zero through nine in consecutive code
// points. Several sets can be adjacent (e.g. mathematical digits). Only fold
// digits for sorting. The original path identifies the member and its review.
fn sort_digit(c: char) -> char {
    let decimal = |ch: char| ch.general_category() == GeneralCategory::DecimalNumber;
    if c.is_ascii() || !decimal(c) {
        return c;
    }
    let mut first = c as u32;
    while char::from_u32(first - 1).is_some_and(decimal) {
        first -= 1;
    }
    char::from(b'0' + ((c as u32 - first) % 10) as u8)
}

fn natural_key(s: &str) -> Vec<String> {
    let folded: String = s.chars().map(sort_digit).collect();
    let mut out = vec![];
    let mut start = 0;
    let mut prev = None;
    for (i, c) in folded.char_indices() {
        let digit = c.is_ascii_digit();
        if prev.is_some_and(|v| v != digit) {
            out.push(folded[start..i].to_lowercase());
            start = i;
        }
        prev = Some(digit)
    }
    out.push(folded[start..].to_lowercase());
    out
}

fn natural(ac: &[String], bc: &[String]) -> Ordering {
    for (a, b) in ac.iter().zip(bc) {
        let ord = if a.as_bytes().first().is_some_and(u8::is_ascii_digit)
            && b.as_bytes().first().is_some_and(u8::is_ascii_digit)
        {
            let left = a.trim_start_matches('0');
            let right = b.trim_start_matches('0');
            left.len().cmp(&right.len()).then_with(|| left.cmp(right))
        } else {
            a.cmp(b)
        };
        if ord != Ordering::Equal {
            return ord;
        }
    }
    // The keys have already lost the original digit scripts. Leave ties to
    // the caller so a folded leading zero cannot reorder equivalent names.
    ac.len().cmp(&bc.len())
}
pub(super) fn ordered(members: Vec<String>, manifest: Option<&[u8]>) -> Result<Vec<String>> {
    if let Some(bytes) = manifest {
        let bytes = bytes.strip_prefix(b"\xef\xbb\xbf").unwrap_or(bytes);
        let order: Vec<String> = serde_json::from_slice(bytes)
            .context("order.json must contain an array of image names")?;
        ensure!(
            order.len() == members.len()
                && order.iter().collect::<HashSet<_>>() == members.iter().collect(),
            "order.json must list each image exactly once"
        );
        return Ok(order);
    }
    let mut keyed: Vec<_> = members
        .into_iter()
        .map(|name| {
            let key = natural_key(&name);
            (key, name)
        })
        .collect();
    keyed.sort_unstable_by(|(a, left), (b, right)| natural(a, b).then_with(|| left.cmp(right)));
    Ok(keyed.into_iter().map(|(_, name)| name).collect())
}

const APPLE_DOUBLE_HEADER: usize = 26;

// macOS stores resource metadata beside the real file, often in __MACOSX.
// Require both the companion name and a version 1 or 2 AppleDouble header.
pub(super) fn apple_double(name: &str, data: &[u8]) -> bool {
    name.rsplit('/').next().is_some_and(|n| n.starts_with("._"))
        && data.len() >= APPLE_DOUBLE_HEADER
        && matches!(data, [0, 5, 0x16, 7, 0, 1 | 2, 0, 0, ..])
}
// Use the same slash-separated member names as ZIP and CBZ. Ignore links
// and a nested output project so a second import cannot pick up its proofs.
fn folder_members(root: &Path, project: &Path) -> Result<Vec<String>> {
    let root = root.canonicalize()?;
    let output = project
        .try_exists()?
        .then(|| project.canonicalize())
        .transpose()?;
    let mut pending = vec![(root, String::new())];
    let mut directories = 1;
    let mut list = Vec::new();
    while let Some((dir, prefix)) = pending.pop() {
        for entry in fs::read_dir(dir)? {
            let entry = entry?;
            let kind = entry.file_type()?;
            let path = entry.path();
            if kind.is_dir() {
                if output.as_ref() == Some(&path) {
                    continue;
                }
                #[cfg(windows)]
                {
                    use std::os::windows::fs::MetadataExt;
                    // A Windows junction can be a directory reparse point.
                    if entry.metadata()?.file_attributes() & 0x400 != 0 {
                        continue;
                    }
                }
                directories += 1;
                ensure!(directories <= MAX_PAGES, "Too many scan directories");
                let subfolder = format!("{prefix}{}/", name(&path)?);
                pending.push((path, subfolder));
            } else if kind.is_file() && image_ext(&extension(&path)) {
                let label = name(&path)?;
                if label.starts_with("._") && entry.metadata()?.len() >= APPLE_DOUBLE_HEADER as u64
                {
                    let mut header = [0; APPLE_DOUBLE_HEADER];
                    fs::File::open(&path)?.read_exact(&mut header)?;
                    if apple_double(&label, &header) {
                        continue;
                    }
                }
                ensure!(
                    list.len() < MAX_PAGES,
                    "Image folder exceeds the file limit"
                );
                list.push(format!("{prefix}{label}"));
            }
        }
    }
    ensure!(!list.is_empty(), "Image folder is empty");
    Ok(list)
}

pub(super) fn folder(
    root: &Path,
    project: &Path,
    sel: Selection,
) -> Result<(Vec<u8>, usize, Vec<SourcePage>)> {
    let list = folder_members(root, project)?;
    let manifest = root.join("order.json");
    let order = if manifest.is_file() {
        Some(read_member_path(root, "order.json")?)
    } else {
        None
    };
    let mut inventory = vec![];
    let mut pages = vec![];
    let mut total = 0;
    let mut consumed = 0u64;
    for label in ordered(list, order.as_deref())? {
        let bytes = read_member_path(root, &label)?;
        consumed += bytes.len() as u64;
        ensure!(consumed <= MAX_FILE, "Image folder exceeds input limit");
        total += append_image(&bytes, project, sel, &label, total, &mut pages)?;
        let path = original(project, &bytes)?;
        inventory.push(json!({"name":label,"original":path}));
    }
    Ok((serde_json::to_vec(&inventory)?, total, pages))
}

pub(super) fn pdf(
    bytes: &[u8],
    project: &Path,
    sel: Selection,
) -> Result<(usize, Vec<SourcePage>)> {
    let doc = PdfDocument::from_bytes(bytes.to_vec())
        .context("Cannot open PDF; encrypted documents need an authorized unencrypted copy")?;
    ensure!(
        !doc.is_encrypted(),
        "Encrypted PDFs need an authorized unencrypted copy"
    );
    let count = doc.page_count()?;
    let [first, last] = sel.check(count)?;
    let mut pages = vec![];
    for n in first..=last {
        let i = n - 1;
        let mut page = SourcePage::new(n, format!("pdf:page:{n}"));
        let media = doc.get_page_visible_box(i)?;
        let rotation = doc.get_page_rotation(i)?;
        page.geometry = Some(
            json!({"visible_box":[media.0,media.1,media.2,media.3],"units":"points","coordinate_space":"PDF native user space","rotation":rotation}),
        );
        match doc.extract_text_lines(i) {
            Ok(lines) => {
                for (k, line) in lines.into_iter().enumerate() {
                    let b = line.bbox;
                    span(
                        &mut page,
                        &line.text,
                        "unclassified",
                        "pdf_text_layer",
                        json!({"page":n,"line":k+1,"rect":[b.x,b.y,b.width,b.height],"units":"PDF points"}),
                    );
                }
            }
            Err(e) => page
                .warnings
                .push(format!("Text layer could not be decoded: {e}")),
        }
        if page.spans.iter().any(|span| {
            matches!(
                span.script.as_str(),
                "Arabic-script" | "mixed" | "Japanese-or-Han-script"
            )
        }) {
            reading::collect(&doc, i, &mut page, rotation);
            review(
                &mut page,
                "Verify script-specific reading order against the original page",
                json!({"page":n,"scope":"text_reading_order"}),
            );
        }
        let suspicious = page
            .spans
            .iter()
            .any(|s| s.transcription.contains('\u{fffd}'));
        if suspicious {
            review(
                &mut page,
                "Text layer contains unmapped characters",
                json!({"page":n}),
            );
        }
        match doc.page_image_handles(i) {
            Ok(images) => {
                for image in images {
                    let b = image.bbox;
                    let loc = json!({"page":n,"paint_order":image.paint_order,"rect":[b.x,b.y,b.width,b.height],"rotation":image.rotation_degrees,"bits_per_component":image.bits_per_component});
                    let region = json!({"page":n,"image":image.paint_order,"rect":[b.x,b.y,b.width,b.height]});
                    if u64::from(image.width) * u64::from(image.height) > MAX_PIXELS
                        || image.byte_size_compressed > MAX_ENTRY
                    {
                        review(&mut page, "Embedded image exceeds decode limits", region);
                        continue;
                    }
                    let extracted = (|| -> Result<()> {
                        let raw = image.raw_compressed_bytes()?;
                        let raw_hash = asset(project, &raw)?;
                        let mut locator = loc;
                        locator["stream_sha256"] = json!(raw_hash);
                        let (data, kind) = if raw.starts_with(&[255, 216, 255]) {
                            (raw, "image/jpeg")
                        } else {
                            (image.decode()?.to_png_bytes()?, "image/png")
                        };
                        picture(
                            &mut page,
                            project,
                            &data,
                            kind,
                            (image.width, image.height),
                            locator,
                        )?;
                        Ok(())
                    })();
                    if let Err(e) = extracted {
                        page.warnings
                            .push(format!("Embedded image unavailable: {e}"));
                    }
                    review(
                        &mut page,
                        "Classify the image as illustration, scan, or text already covered by the PDF text layer",
                        region,
                    );
                }
            }
            Err(e) => {
                page.warnings
                    .push(format!("PDF image extraction failed: {e}"));
                review(
                    &mut page,
                    "Review PDF visually for unextracted images",
                    json!({"page":n}),
                );
            }
        }
        if page.spans.is_empty() && page.review_regions.is_empty() {
            review(
                &mut page,
                "No usable text; review the rendered page",
                json!({"page":n}),
            );
        }
        pdf_visual::collect(&doc, i, &mut page)?;
        pages.push(page);
    }
    Ok((count, pages))
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::cell::Cell;
    use tiff::encoder::{TiffEncoder, colortype::Gray8};

    fn tiff() -> Result<Vec<u8>> {
        let mut data = Cursor::new(Vec::new());
        {
            let mut writer = TiffEncoder::new(&mut data)?;
            writer.write_image::<Gray8>(2, 1, &[40, 41])?;
            writer.write_image::<Gray8>(1, 2, &[50, 51])?;
        }
        Ok(data.into_inner())
    }

    #[test]
    fn scan_ceiling_contract() -> Result<()> {
        let data = tiff()?;
        let selection = Selection {
            first: 1,
            last: Some(1),
        };
        assert_eq!(frames_bounded(&data, selection, 1, 3)?.len(), 2);
        assert!(frames_bounded(&data, selection, 1, 2).is_err());
        assert!(
            frames_bounded(
                include_bytes!("../tests/fixtures/reaudit-readable-scan.png"),
                selection,
                2,
                2
            )
            .is_err()
        );
        Ok(())
    }

    #[test]
    fn tiff_storage_contract() -> Result<()> {
        let data = tiff()?;
        let stored = Cell::new(0);
        let mut pages = Vec::new();
        let count = append_image_with(
            &data,
            Selection {
                first: 2,
                last: Some(3),
            },
            "scan.tiff",
            1,
            &mut pages,
            |bytes| {
                stored.set(stored.get() + 1);
                Ok(digest(bytes))
            },
        )?;
        assert_eq!(count, 2);
        assert_eq!(stored.get(), 1);
        assert_eq!(pages[0].number, 2);
        assert_eq!(pages[1].number, 3);
        assert_eq!(pages[1].illustrations[0].locator["frame"], 2);
        assert_ne!(pages[0].review_regions[0].id, pages[1].review_regions[0].id);
        assert_eq!(
            pages[0].illustrations[0].asset,
            pages[1].illustrations[0].asset
        );
        let mut unselected = Vec::new();
        append_image_with(
            &data,
            Selection {
                first: 1,
                last: Some(1),
            },
            "unselected.tiff",
            1,
            &mut unselected,
            |_| panic!("Unselected member was stored"),
        )?;
        assert!(unselected.is_empty());
        Ok(())
    }

    #[test]
    fn scan_sort_keys_contract() -> Result<()> {
        let names = [
            "A02.png",
            "a2.png",
            "a٢.png",
            "a9.png",
            "a１０.png",
            "a10000000000000000000000.png",
        ];
        let input = names.iter().rev().map(|x| x.to_string()).collect();
        assert_eq!(ordered(input, None)?, names);
        Ok(())
    }
}
