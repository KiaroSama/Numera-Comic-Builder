//! Render both editions from one immutable art page and atomically publish their index.
mod effects;
mod grayscale;
pub use grayscale::grayscale_reference_png;
mod layout;
mod lettering;
pub use effects::{TextEffect, render as paint_text_effect};
pub use layout::{assemble_page_assets, prepare_layout};
pub use lettering::paint_shell;
pub mod raster;
use anyhow::{Context, Result, ensure};
use lettering::{ITALIC, ROMAN, Typeface};
use raster::{Raster, file_sha, sha};
use serde::{Deserialize, Serialize};
use serde_json::{Value, json};
use std::{
    collections::HashSet,
    fs::{self, File, OpenOptions},
    io::Write,
    path::{Component, Path},
};

#[derive(Deserialize, Serialize)]
pub struct Region {
    pub id: String,
    pub kind: String,
    pub text: String,
    #[serde(default)]
    pub speaker: Option<String>,
    pub x: u32,
    pub y: u32,
    pub w: u32,
    pub h: u32,
    #[serde(default)]
    pub panel_id: Option<String>,
    #[serde(default)]
    pub tail_x: Option<u32>,
    #[serde(default)]
    pub tail_y: Option<u32>,
    #[serde(default)]
    pub font_size: Option<f32>,
    #[serde(default)]
    pub min_font_size: Option<f32>,
    #[serde(default)]
    pub align: Option<String>,
    #[serde(default)]
    pub ink: Option<u8>,
    #[serde(default)]
    pub source_pages: Vec<u32>,
    #[serde(default)]
    pub source_span_ids: Vec<String>,
    #[serde(default)]
    pub beat_ids: Vec<String>,
    #[serde(default)]
    pub effect: Option<TextEffect>,
}

#[derive(Serialize, Deserialize)]
pub struct PageInput {
    pub id: String,
    #[serde(default)]
    pub title: String,
    pub art: String,
    #[serde(default)]
    pub source_pages: Vec<u32>,
    #[serde(default)]
    pub regions: Vec<Region>,
}
fn default_dpi() -> f64 {
    300.0
}
fn default_direction() -> String {
    "rtl".to_owned()
}
#[derive(Deserialize)]
pub struct CompositionInput {
    pub title: String,
    #[serde(default = "default_direction")]
    pub reading_direction: String,
    #[serde(default = "default_dpi")]
    pub dpi: f64,
    pub pages: Vec<PageInput>,
}
#[derive(Serialize, Deserialize)]
struct PageEvidence {
    #[serde(default)]
    source_span_ids: Vec<String>,
    #[serde(default)]
    beat_ids: Vec<String>,
}
#[derive(Serialize, Deserialize)]
pub struct ComposedPage {
    pub id: String,
    pub title: String,
    pub revision: String,
    pub width: u32,
    pub height: u32,
    pub source_pages: Vec<u32>,
    pub clean: String,
    pub lettered: String,
    pub text_map: String,
    pub clean_sha256: String,
    pub lettered_sha256: String,
}
#[derive(Serialize, Deserialize)]
pub struct Book {
    pub schema_version: u32,
    pub title: String,
    #[serde(default = "default_direction")]
    pub reading_direction: String,
    pub dpi: f64,
    pub pages: Vec<ComposedPage>,
    #[serde(default)]
    pub composition: Option<Value>,
}
pub fn safe_asset(root: &Path, reference: &str) -> Result<std::path::PathBuf> {
    let p = Path::new(reference);
    ensure!(
        !reference.is_empty()
            && p.components()
                .all(|x| matches!(x, Component::Normal(_) | Component::CurDir)),
        "Asset must use a contained relative path: {reference}"
    );
    let file =
        fs::canonicalize(root.join(p)).with_context(|| format!("Resolve asset {reference}"))?;
    ensure!(
        file.starts_with(fs::canonicalize(root)?),
        "Asset resolves outside the book"
    );
    Ok(file)
}
fn valid_id(s: &str) -> bool {
    !s.is_empty()
        && s.len() <= 128
        && s.bytes()
            .all(|b| b.is_ascii_alphanumeric() || b == b'-' || b == b'_')
}
fn atomic_json(path: &Path, value: &impl Serialize) -> Result<()> {
    let mut f =
        tempfile::NamedTempFile::new_in(path.parent().context("Missing parent directory")?)?;
    serde_json::to_writer_pretty(&mut f, value)?;
    writeln!(f)?;
    f.as_file().sync_all()?;
    f.persist(path)?;
    Ok(())
}
fn write_text_sheets(dir: &Path, page: &PageInput, map: &Value) -> Result<()> {
    let mut csv = File::create(dir.join("text-map.csv"))?;
    let mut md = File::create(dir.join("text-map.md"))?;
    writeln!(
        csv,
        "order,region_id,panel_id,kind,speaker,text,x,y,width,height"
    )?;
    writeln!(
        md,
        "# {}\n\nCanvas {} × {} pixels. Coordinates start at the top left.\n",
        page.id, map["width"], map["height"]
    )?;
    let quote = |s: &str| format!("\"{}\"", s.replace('"', "\"\""));
    for (i, r) in page.regions.iter().enumerate() {
        let panel = r.panel_id.as_deref().unwrap_or("");
        let speaker = r.speaker.as_deref().unwrap_or("");
        writeln!(
            csv,
            "{},{},{},{},{},{},{},{},{},{}",
            i + 1,
            quote(&r.id),
            quote(panel),
            quote(&r.kind),
            quote(speaker),
            quote(&r.text),
            r.x,
            r.y,
            r.w,
            r.h
        )?;
        writeln!(
            md,
            "## {} · {}\n\n{} {} · panel {} · x {} y {} width {} height {}\n\n{}\n",
            i + 1,
            r.id,
            r.kind,
            speaker,
            panel,
            r.x,
            r.y,
            r.w,
            r.h,
            r.text
        )?;
    }
    Ok(())
}
fn render_one(
    base: &Path,
    out: &Path,
    p: &PageInput,
    roman: &Typeface,
    italic: &Typeface,
    evidence: &PageEvidence,
) -> Result<ComposedPage> {
    ensure!(valid_id(&p.id), "Invalid page id {}", p.id);
    let input = safe_asset(base, &p.art)?;
    let art_hash = file_sha(&input)?;
    let occlusions: Vec<_> = p
        .regions
        .iter()
        .map(|r| {
            r.effect
                .as_ref()
                .and_then(|e| e.occlusion.as_ref())
                .map(|name| {
                    let path = safe_asset(base, name)?;
                    let digest = file_sha(&path)?;
                    Ok::<_, anyhow::Error>((path, digest))
                })
                .transpose()
        })
        .collect::<Result<_>>()?;
    let revision = sha(&serde_json::to_vec(&(
        "renderer-4",
        evidence,
        occlusions
            .iter()
            .map(|p| p.as_ref().map(|(_, digest)| digest))
            .collect::<Vec<_>>(),
        p,
        &art_hash,
        &roman.hash,
        &italic.hash,
    ))?);
    let rel = format!("pages/{}/revisions/{revision}", p.id);
    let dest = out.join(&rel);
    let parent = dest.parent().context("Missing revision directory")?;
    fs::create_dir_all(parent)?;
    if dest.is_dir() {
        let entry: ComposedPage =
            serde_json::from_reader(File::open(dest.join("index-entry.json"))?)?;
        ensure!(
            entry.revision == revision
                && entry.id == p.id
                && entry.clean == format!("{rel}/clean.png")
                && entry.lettered == format!("{rel}/lettered.png"),
            "Stored page index does not match its revision"
        );
        ensure!(
            file_sha(&dest.join("clean.png"))? == entry.clean_sha256
                && file_sha(&dest.join("lettered.png"))? == entry.lettered_sha256
                && file_sha(&dest.join("art.png"))? == art_hash,
            "Stored revision is corrupt for page {}",
            p.id
        );
        return Ok(entry);
    }
    let temp = tempfile::tempdir_in(parent)?;
    let dir = temp.path();
    fs::create_dir(dir.join("layers"))?;
    fs::copy(input, dir.join("art.png"))?;
    ensure!(
        file_sha(&dir.join("art.png"))? == art_hash,
        "Artwork changed during composition"
    );
    let mut page = Raster::load(&dir.join("art.png"))?;
    let w = page.info.width;
    let h = page.info.height;
    let mut ids = HashSet::new();
    for r in &p.regions {
        ensure!(
            valid_id(&r.id) && ids.insert(&r.id),
            "Invalid or duplicate region id {}",
            r.id
        );
        ensure!(
            r.w > 0
                && r.h > 0
                && r.x.checked_add(r.w).is_some_and(|b| b <= w)
                && r.y.checked_add(r.h).is_some_and(|b| b <= h),
            "Region {} exceeds {} × {} canvas",
            r.id,
            w,
            h
        );
        ensure!(
            r.tail_x.is_some() == r.tail_y.is_some()
                && r.tail_x.is_none_or(|x| x < w)
                && r.tail_y.is_none_or(|y| y < h),
            "Invalid balloon tail in {}",
            r.id
        );
        ensure!(
            r.text.chars().count() <= 16384,
            "Text region {} exceeds the length limit",
            r.id
        );
        lettering::paint_shell(&mut page, r);
    }
    let clean = dir.join("clean.png");
    page.save(&clean)?;
    let clean_sha256 = file_sha(&clean)?;
    let clean_pixels = page.pixel_sha();
    let mut mask = vec![0u8; w as usize * h as usize];
    let mut regions = Vec::new();
    for (n, r) in p.regions.iter().enumerate() {
        let font = if matches!(r.kind.as_str(), "thought" | "sfx") {
            italic
        } else {
            roman
        };
        let occlusion = if let Some((path, digest)) = &occlusions[n] {
            let job = dir.join("layers").join(format!("{}-occlusion.png", r.id));
            fs::copy(path, &job)?;
            ensure!(
                file_sha(&job)? == *digest,
                "Occlusion changed during composition"
            );
            Some(Raster::load(&job)?)
        } else {
            None
        };
        let mut region = lettering::letter(&mut page, &mut mask, r, font, n, occlusion.as_ref())?;
        if let Some((_, digest)) = &occlusions[n] {
            region["occlusion_asset"] = json!(format!("layers/{}-occlusion.png", r.id));
            region["occlusion_sha256"] = json!(digest);
        }
        regions.push(region);
    }
    let lettered = dir.join("lettered.png");
    page.save(&lettered)?;
    let lettered_sha256 = file_sha(&lettered)?;
    let lettered_pixels = page.pixel_sha();
    let clean_again = Raster::load(&clean)?;
    let stride = page.bytes_per_sample() * page.channels();
    let mut changed = 0usize;
    for ((a, b), &m) in clean_again
        .pixels
        .chunks_exact(stride)
        .zip(page.pixels.chunks_exact(stride))
        .zip(&mask)
    {
        if a != b {
            ensure!(m > 0, "Unmasked change in page {}", p.id);
            changed += 1;
        }
    }
    ensure!(
        clean_again.pixel_sha() == clean_pixels,
        "Clean PNG readback differs from its raster"
    );
    drop(clean_again);
    ensure!(
        Raster::load(&lettered)?.pixel_sha() == lettered_pixels,
        "Lettered PNG readback differs from its raster"
    );
    raster::save_mask(&dir.join("layers/text-mask.png"), w, h, &mask)?;
    let map = json!({"schema_version":1,"page_id":p.id,"revision":revision,"width":w,"height":h,"origin":"top-left","bounds":"half-open",
     "source_pages":p.source_pages,"source_span_ids":evidence.source_span_ids,"beat_ids":evidence.beat_ids,"title":p.title,"art_sha256":art_hash,"clean_sha256":clean_sha256,"lettered_sha256":lettered_sha256,
     "clean_pixel_sha256":clean_pixels,"lettered_pixel_sha256":lettered_pixels,"regions":regions,"text_support":"layers/text-mask.png",
     "fonts":[{"family":"Barlow Semi Condensed SemiBold","sha256":roman.hash},{"family":"Barlow Semi Condensed SemiBold Italic","sha256":italic.hash}]});
    atomic_json(&dir.join("text-map.json"), &map)?;
    write_text_sheets(dir, p, &map)?;
    atomic_json(
        &dir.join("manifest.json"),
        &json!({"schema_version":1,"page_id":p.id,"revision":revision,"art_sha256":art_hash,
        "clean_sha256":clean_sha256,"lettered_sha256":lettered_sha256,"source_pages":p.source_pages,"bits_per_component":page.info.bit_depth as u8,"color_type":format!("{:?}",page.info.color_type),
        "text_map_sha256":file_sha(&dir.join("text-map.json"))?,"text_map_md_sha256":file_sha(&dir.join("text-map.md"))?,"text_map_csv_sha256":file_sha(&dir.join("text-map.csv"))?,
        "mask_sha256":file_sha(&dir.join("layers/text-mask.png"))?,"unmasked_changed_pixels":0,"changed_pixels":changed,"width":w,"height":h}),
    )?;
    let entry = ComposedPage {
        id: p.id.clone(),
        title: p.title.clone(),
        revision,
        width: w,
        height: h,
        source_pages: p.source_pages.clone(),
        clean: format!("{rel}/clean.png"),
        lettered: format!("{rel}/lettered.png"),
        text_map: format!("{rel}/text-map.json"),
        clean_sha256,
        lettered_sha256,
    };
    atomic_json(&dir.join("index-entry.json"), &entry)?;
    fs::rename(dir, &dest)?;
    Ok(entry)
}
pub fn compose(manifest: &Path, out: &Path) -> Result<()> {
    let path = fs::canonicalize(manifest)?;
    let base = path
        .parent()
        .context("Manifest requires a containing directory")?;
    let raw: Value = serde_json::from_reader(File::open(&path)?)?;
    let input = CompositionInput::deserialize(&raw)?;
    ensure!(!input.pages.is_empty(), "Book has no pages");
    ensure!(
        input.dpi.is_finite() && input.dpi > 0.0,
        "DPI must be finite and positive"
    );
    fs::create_dir_all(out)?;
    let lock = OpenOptions::new()
        .create(true)
        .truncate(false)
        .read(true)
        .write(true)
        .open(out.join(".compose.lock"))?;
    lock.lock()?;
    let roman = Typeface::new(ROMAN)?;
    let italic = Typeface::new(ITALIC)?;
    ensure!(
        matches!(input.reading_direction.as_str(), "rtl" | "ltr" | "vertical"),
        "Unknown reading direction"
    );
    let mut ids = HashSet::new();
    let mut entries = Vec::new();
    for (i, p) in input.pages.iter().enumerate() {
        ensure!(ids.insert(&p.id), "Duplicate page id {}", p.id);
        let evidence = PageEvidence::deserialize(&raw["pages"][i])?;
        entries.push(
            render_one(base, out, p, &roman, &italic, &evidence)
                .with_context(|| format!("Compose page {}", p.id))?,
        );
    }
    for (font, bytes) in [(&roman, ROMAN), (&italic, ITALIC)] {
        let fonts = out.join("assets/fonts");
        fs::create_dir_all(&fonts)?;
        fs::write(fonts.join(format!("{}.ttf", font.hash)), bytes)?;
        fs::write(fonts.join("OFL.txt"), include_bytes!("../assets/OFL.txt"))?;
    }
    for e in &entries {
        atomic_json(
            &out.join("pages").join(&e.id).join("current.json"),
            &json!({"revision":e.revision}),
        )?;
    }
    let mut editable = Vec::with_capacity(entries.len());
    for (i, (source, page)) in input.pages.iter().zip(&entries).enumerate() {
        let prefix = format!("pages/{}/revisions/{}", page.id, page.revision);
        let mut page_data = serde_json::to_value(source)?;
        for key in ["source_span_ids", "beat_ids"] {
            if let Some(value) = raw["pages"][i].get(key) {
                page_data[key] = value.clone();
            }
        }
        page_data["art"] = json!(format!("{prefix}/art.png"));
        for (n, region) in source.regions.iter().enumerate() {
            if region
                .effect
                .as_ref()
                .is_some_and(|e| e.occlusion.is_some())
            {
                page_data["regions"][n]["effect"]["occlusion"] =
                    json!(format!("{prefix}/layers/{}-occlusion.png", region.id));
            }
        }
        editable.push(page_data);
    }
    let composition = json!({"title":input.title,"reading_direction":input.reading_direction,"dpi":input.dpi,"pages":editable});
    atomic_json(
        &out.join("book.json"),
        &Book {
            schema_version: 1,
            title: input.title,
            reading_direction: input.reading_direction,
            dpi: input.dpi,
            pages: entries,
            composition: Some(composition),
        },
    )
}
