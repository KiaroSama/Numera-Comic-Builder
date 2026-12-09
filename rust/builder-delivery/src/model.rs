use anyhow::{Context, Result, ensure};
use builder_render::{BalloonShape, Book, ComposedPage, Region, raster, safe_asset};
use serde::{Deserialize, Serialize, de::DeserializeOwned};
use serde_json::Value;
use std::{
    collections::HashSet,
    fmt,
    fs::{self, File},
    io::{self, Read},
    path::{Path, PathBuf},
    time::SystemTime,
};

/// A readable book failed an integrity or content check.
#[derive(Debug)]
pub struct BookValidationFailure;

impl fmt::Display for BookValidationFailure {
    fn fmt(&self, out: &mut fmt::Formatter<'_>) -> fmt::Result {
        out.write_str("Book validation failed")
    }
}

impl std::error::Error for BookValidationFailure {}

pub(crate) fn validated<T>(result: Result<T>) -> Result<T> {
    result.map_err(|error| {
        if error.chain().any(|cause| cause.is::<io::Error>()) {
            error
        } else {
            error.context(BookValidationFailure)
        }
    })
}

pub(crate) fn read_json<T: DeserializeOwned>(path: &Path) -> Result<T> {
    let file = File::open(path).with_context(|| format!("Open {}", path.display()))?;
    read_json_from(file, path)
}
pub(crate) fn read_json_from<T: DeserializeOwned>(input: impl Read, path: &Path) -> Result<T> {
    serde_json::from_reader(input)
        .map_err(|error| {
            if error.is_io() {
                anyhow::Error::from(io::Error::from(error))
            } else {
                anyhow::Error::from(error)
            }
        })
        .with_context(|| format!("Read {}", path.display()))
}
pub(crate) fn is_hash(s: &str) -> bool {
    s.len() == 64
        && s.bytes()
            .all(|b| b.is_ascii_digit() || (b'a'..=b'f').contains(&b))
}
pub(crate) fn valid_id(s: &str) -> bool {
    !s.is_empty()
        && s.len() <= 128
        && s.bytes()
            .all(|b| b.is_ascii_alphanumeric() || b == b'-' || b == b'_')
}
pub(crate) fn revision_dir(p: &ComposedPage) -> String {
    format!("pages/{}/revisions/{}", p.id, p.revision)
}
pub(crate) const EDITABLE_SUPPLEMENTS: &[&str] = &[
    "bibles/characters.json",
    "bibles/locations.json",
    "bibles/props.json",
    "bibles/style.json",
    "plans/story.json",
    "plans/coverage.json",
    "plans/storyboard.json",
    "plans/continuity.json",
];

pub(crate) struct Snapshot {
    pub root: PathBuf,
    pub book: Book,
    pub book_bytes: Vec<u8>,
    pub index_modified: Option<SystemTime>,
    _guard: Option<File>,
}
impl Snapshot {
    pub fn open(dir: &Path) -> Result<Self> {
        let root = fs::canonicalize(dir).with_context(|| format!("Open book {}", dir.display()))?;
        // Exported bundles are immutable and do not carry the publisher's lock file.
        let lock_path = root.join(".compose.lock");
        let guard = if lock_path.exists() {
            let f = File::open(safe_asset(&root, ".compose.lock")?)?;
            f.lock_shared()?;
            Some(f)
        } else {
            None
        };
        let mut index = File::open(safe_asset(&root, "book.json")?)?;
        let index_modified = index.metadata().and_then(|m| m.modified()).ok();
        let mut book_bytes = Vec::new();
        index.read_to_end(&mut book_bytes)?;
        let book: Book = validated(serde_json::from_slice(&book_bytes).context("Read book index"))?;
        validated(Self::check_book(&book))?;
        Ok(Self {
            root,
            book,
            book_bytes,
            index_modified,
            _guard: guard,
        })
    }

    fn check_book(book: &Book) -> Result<()> {
        ensure!(
            book.schema_version == 1 && !book.pages.is_empty(),
            "Unsupported or empty book"
        );
        ensure!(book.dpi.is_finite() && book.dpi > 0.0, "Invalid book DPI");
        let mut ids = HashSet::new();
        for p in &book.pages {
            ensure!(
                valid_id(&p.id) && ids.insert(p.id.as_str()),
                "Invalid or duplicate page ID {}",
                p.id
            );
            ensure!(
                is_hash(&p.revision) && is_hash(&p.clean_sha256) && is_hash(&p.lettered_sha256),
                "Invalid digest on page {}",
                p.id
            );
            let dir = revision_dir(p);
            ensure!(
                p.clean == format!("{dir}/clean.png")
                    && p.lettered == format!("{dir}/lettered.png")
                    && p.text_map == format!("{dir}/text-map.json"),
                "Page {} mixes asset revisions",
                p.id
            );
        }
        Ok(())
    }
    pub fn path(&self, name: &str) -> Result<PathBuf> {
        ensure!(
            !name.contains(['\\', '\0']),
            "Nonportable book path {name:?}"
        );
        safe_asset(&self.root, name)
    }
    pub fn finish(&self) -> Result<()> {
        ensure!(
            fs::read(self.path("book.json")?)? == self.book_bytes,
            "Published book changed during delivery"
        );
        Ok(())
    }
    pub fn map(&self, page: &ComposedPage) -> Result<Map> {
        read_json(&self.path(&page.text_map)?)
    }
}
#[derive(Clone, Copy, Deserialize, Serialize, Debug, PartialEq, Eq)]
pub(crate) struct Bounds {
    pub x: u32,
    pub y: u32,
    pub width: u32,
    pub height: u32,
}
impl Bounds {
    pub fn fits(self, w: u32, h: u32) -> bool {
        self.width > 0
            && self.height > 0
            && self.x.checked_add(self.width).is_some_and(|v| v <= w)
            && self.y.checked_add(self.height).is_some_and(|v| v <= h)
    }
}
#[derive(Deserialize)]
pub(crate) struct Map {
    pub effect_renderer: Option<builder_render::EffectRenderer>,
    pub schema_version: u32,
    pub page_id: String,
    pub revision: String,
    pub width: u32,
    pub height: u32,
    pub origin: String,
    pub bounds: String,
    pub source_pages: Vec<u32>,
    #[serde(default)]
    pub source_span_ids: Vec<String>,
    #[serde(default)]
    pub beat_ids: Vec<String>,
    pub art_sha256: String,
    pub clean_sha256: String,
    pub lettered_sha256: String,
    pub clean_pixel_sha256: String,
    pub lettered_pixel_sha256: String,
    pub text_support: String,
    pub regions: Vec<MappedRegion>,
    pub fonts: Vec<builder_render::FontDeclaration>,
}
#[derive(Deserialize)]
#[serde(untagged)]
pub(crate) enum Transform {
    Affine([f64; 6]),
    Effect {
        homography: [f64; 9],
        local_origin: [u32; 2],
        bend_px: f64,
        outline_px: u8,
        outline_ink: u8,
    },
}
#[derive(Deserialize)]
pub(crate) struct MappedRegion {
    pub region_id: String,
    pub kind: String,
    pub speaker: Option<String>,
    pub panel_id: Option<String>,
    pub text: String,
    pub language: String,
    pub reader_text_evidence: Option<builder_render::ReaderTextEvidence>,
    pub reading_order: usize,
    pub bounds_px: Bounds,
    pub raster_support_px: Option<Bounds>,
    pub font_sha256: String,
    pub font_face: Option<builder_render::FontFace>,
    pub balloon_shape: Option<BalloonShape>,
    pub font_family: Option<String>,
    pub font_weight: Option<u16>,
    pub font_style: Option<String>,
    pub font_size_px: f32,
    pub lines: Vec<Line>,
    pub alignment: String,
    pub ink: u8,
    pub transform: Transform,
    pub occlusion_asset: Option<String>,
    pub occlusion_sha256: Option<String>,
    pub tail: Option<[u32; 2]>,
    pub source_pages: Vec<u32>,
    pub source_span_ids: Vec<String>,
    pub beat_ids: Vec<String>,
}
impl MappedRegion {
    pub fn editable(&self) -> Region {
        let b = self.bounds_px;
        Region {
            id: self.region_id.clone(),
            kind: self.kind.clone(),
            text: self.text.clone(),
            speaker: self.speaker.clone(),
            x: b.x,
            y: b.y,
            w: b.width,
            h: b.height,
            panel_id: self.panel_id.clone(),
            tail_x: self.tail.map(|xy| xy[0]),
            tail_y: self.tail.map(|xy| xy[1]),
            font_size: Some(self.font_size_px),
            font_face: self.font_face,
            balloon_shape: self.balloon_shape,
            min_font_size: Some(self.font_size_px),
            align: Some(self.alignment.clone()),
            ink: Some(self.ink),
            effect: match &self.transform {
                Transform::Affine(_) => None,
                Transform::Effect {
                    homography,
                    bend_px,
                    outline_px,
                    outline_ink,
                    ..
                } => Some(builder_render::TextEffect {
                    matrix: *homography,
                    bend_px: *bend_px,
                    outline_px: *outline_px,
                    outline_ink: *outline_ink,
                    occlusion: self.occlusion_asset.clone(),
                }),
            },
            source_pages: self.source_pages.clone(),
            source_span_ids: self.source_span_ids.clone(),
            beat_ids: self.beat_ids.clone(),
        }
    }
}
#[derive(Deserialize)]
pub(crate) struct Line {
    pub text: String,
    pub glyphs: Vec<Glyph>,
}
#[derive(Deserialize)]
pub(crate) struct Glyph {
    pub id: u16,
    pub x: i32,
    pub y: i32,
    pub width: usize,
    pub height: usize,
}

pub(crate) fn match_hash(book: &Snapshot, path: &str, expected: &str) -> Result<()> {
    ensure!(
        is_hash(expected) && raster::file_sha(&book.path(path)?)? == expected,
        "SHA-256 mismatch: {path}"
    );
    Ok(())
}
pub(crate) fn field<'a>(v: &'a Value, key: &str) -> Result<&'a str> {
    v[key]
        .as_str()
        .with_context(|| format!("Missing string {key}"))
}
