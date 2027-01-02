//! Render both editions from one immutable art page and atomically publish their index.
mod archived;
mod effects;
mod fonts;
use fonts::FontSet;
pub use fonts::{FontDeclaration, FontFace};
mod grayscale;
pub use grayscale::grayscale_reference_png;
mod ink;
pub use ink::{InkBounds, InkCanvas, require_visible_ink, visit_omitted_ink};
mod layout;
mod lettering;
mod output;
mod reader_text;
pub use reader_text::ReaderTextEvidence;
mod revision;
pub mod text_map;
mod text_sheets;
pub use effects::{
    EffectRenderer, TextEffect, paint_into as paint_text_effect_into,
    paint_versioned as paint_versioned_text_effect, render as paint_text_effect,
};
pub use fonts::matches_font_notice;
pub use layout::{
    assemble_page_assets, lock_layout, lock_layout_after, prepare_layout, prepare_reference_source,
};
pub use lettering::paint_shell;
pub mod raster;
use anyhow::{Context, Result, ensure};
use output::Directory;
use serde::{Deserialize, Serialize};
use serde_json::{Value, json};
use std::{
    collections::HashSet,
    fs::{self, File},
    io::Write,
    path::{Component, Path},
};

#[derive(Clone, Copy, Debug, Deserialize, Serialize, PartialEq, Eq)]
#[serde(rename_all = "snake_case")]
pub enum BalloonShape {
    Oval,
}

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
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub font_face: Option<FontFace>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub balloon_shape: Option<BalloonShape>,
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
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub safe_cuts_y: Vec<u32>,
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
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum PublicationMode {
    Manual,
    SourceLinked,
}

#[derive(Deserialize)]
pub struct CompositionInput {
    pub title: String,
    #[serde(default = "default_direction")]
    pub reading_direction: String,
    #[serde(default = "default_dpi")]
    pub dpi: f64,
    pub pages: Vec<PageInput>,
    pub publication_mode: Option<PublicationMode>,
}
#[derive(Serialize, Deserialize)]
struct PageEvidence {
    #[serde(default)]
    source_span_ids: Vec<String>,
    #[serde(default)]
    beat_ids: Vec<String>,
}
#[derive(Serialize, Deserialize, PartialEq, Eq)]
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
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub publication_mode: Option<PublicationMode>,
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
fn atomic_json(dir: &Directory, name: &str, value: &impl Serialize) -> Result<()> {
    atomic_write(dir, name, |file| {
        serde_json::to_writer_pretty(&mut *file, value)?;
        writeln!(file)?;
        Ok(())
    })
}

fn atomic_write(
    dir: &Directory,
    name: &str,
    write: impl FnOnce(&mut File) -> Result<()>,
) -> Result<()> {
    dir.ensure_attached()?;
    dir.regular_file_exists(name)?;
    let mut f = tempfile::NamedTempFile::new_in(dir.path())?;
    write(f.as_file_mut())?;
    f.as_file().sync_all()?;
    dir.ensure_attached()?;
    f.persist(dir.path().join(name))?;
    dir.ensure_attached()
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
    ensure!(
        matches!(input.reading_direction.as_str(), "rtl" | "ltr" | "vertical"),
        "Unknown reading direction"
    );
    let mut ids = HashSet::new();
    for p in &input.pages {
        ensure!(valid_id(&p.id), "Invalid page id {}", p.id);
        ensure!(ids.insert(&p.id), "Duplicate page id {}", p.id);
        let mut region_ids = HashSet::new();
        for r in &p.regions {
            ensure!(
                valid_id(&r.id) && region_ids.insert(&r.id),
                "Invalid or duplicate region id {}",
                r.id
            );
        }
    }
    let layout_plates = layout::plate_bindings(base, &input, &raw)?;
    let source_archive = archived::Archive::open(&path, base, &input, &raw)?;
    let out = Directory::output(out)?;
    let _lock = out.lock()?;
    let pages = out.make_dir("pages")?;
    let font_dir = out.make_dir("assets")?.make_dir("fonts")?;
    let fonts = FontSet::load(&input.pages)?;
    fonts.store(&font_dir)?;
    let entries = if source_archive.is_none() && input.pages.len() >= 2 {
        let mut evidences = Vec::with_capacity(input.pages.len());
        let mut page_dirs = Vec::with_capacity(input.pages.len());
        for (i, p) in input.pages.iter().enumerate() {
            evidences.push(PageEvidence::deserialize(&raw["pages"][i])?);
            page_dirs.push(pages.make_dir(&p.id)?);
        }
        let next = std::sync::atomic::AtomicUsize::new(0);
        let workers = std::thread::available_parallelism()
            .map_or(1, |n| n.get())
            .clamp(1, 4)
            .min(input.pages.len());
        let mut ordered: Vec<Option<Result<ComposedPage>>> =
            (0..input.pages.len()).map(|_| None).collect();
        let batches: Vec<Vec<(usize, Result<ComposedPage>)>> = std::thread::scope(|scope| {
            let handles: Vec<_> = (0..workers)
                .map(|_| {
                    scope.spawn(|| {
                        let mut local = Vec::new();
                        loop {
                            let i = next.fetch_add(1, std::sync::atomic::Ordering::Relaxed);
                            if i >= input.pages.len() {
                                break;
                            }
                            let p = &input.pages[i];
                            let res = revision::render_one(
                                base,
                                (&page_dirs[i], &font_dir),
                                p,
                                &fonts,
                                &evidences[i],
                                None,
                                layout_plates.get(&p.id),
                            )
                            .with_context(|| format!("Compose page {}", p.id));
                            local.push((i, res));
                        }
                        local
                    })
                })
                .collect();
            handles
                .into_iter()
                .map(|h| h.join().expect("compose worker panicked"))
                .collect()
        });
        for batch in batches {
            for (i, res) in batch {
                ordered[i] = Some(res);
            }
        }
        let mut out_entries = Vec::with_capacity(input.pages.len());
        for slot in ordered {
            out_entries.push(slot.context("Missing composed page result")??);
        }
        out_entries
    } else {
        let mut out_entries = Vec::with_capacity(input.pages.len());
        for (i, p) in input.pages.iter().enumerate() {
            let evidence = PageEvidence::deserialize(&raw["pages"][i])?;
            let page_dir = pages.make_dir(&p.id)?;
            let archived = source_archive
                .as_ref()
                .map(|a| a.page(i, p, &raw["pages"][i]))
                .transpose()?
                .flatten();
            out_entries.push(
                revision::render_one(
                    base,
                    (&page_dir, &font_dir),
                    p,
                    &fonts,
                    &evidence,
                    archived.as_ref(),
                    layout_plates.get(&p.id),
                )
                .with_context(|| format!("Compose page {}", p.id))?,
            );
        }
        out_entries
    };
    for e in &entries {
        let page_dir = pages
            .open_dir(&e.id)?
            .context("Missing composed page directory")?;
        let revisions = page_dir
            .open_dir("revisions")?
            .context("Missing page revisions")?;
        let revision = revisions
            .open_dir(&e.revision)?
            .context("Missing composed page revision")?;
        atomic_json(&page_dir, "current.json", &json!({"revision":e.revision}))?;
        revision.ensure_attached()?;
    }
    if let Some(archive) = &source_archive
        && let Some(bytes) = archive.exact_index(&entries)
    {
        font_dir.ensure_attached()?;
        pages.ensure_attached()?;
        return atomic_write(&out, "book.json", |f| {
            f.write_all(bytes)?;
            Ok(())
        });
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
        archived::retain_editor_metadata(&raw["pages"][i], &mut page_data);
        page_data["art"] = json!(format!("{prefix}/art.png"));
        for (n, region) in source.regions.iter().enumerate() {
            let raw_region = &raw["pages"][i]["regions"][n];
            archived::retain_editor_metadata(raw_region, &mut page_data["regions"][n]);
            if region.effect.is_some() {
                archived::retain_editor_metadata(
                    &raw_region["effect"],
                    &mut page_data["regions"][n]["effect"],
                );
            }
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
    let mut composition = json!({"title":input.title,"reading_direction":input.reading_direction,"dpi":input.dpi,"pages":editable});
    archived::retain_editor_metadata(&raw, &mut composition);
    if let Some(mode) = input.publication_mode {
        composition["publication_mode"] = serde_json::to_value(mode)?;
    }
    font_dir.ensure_attached()?;
    pages.ensure_attached()?;
    atomic_json(
        &out,
        "book.json",
        &Book {
            schema_version: 1,
            title: input.title,
            reading_direction: input.reading_direction,
            dpi: input.dpi,
            pages: entries,
            composition: Some(composition),
            publication_mode: input.publication_mode,
        },
    )
}
