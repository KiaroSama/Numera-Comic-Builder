use anyhow::{Context, Result, ensure};
pub(crate) use builder_render::text_map::{Bounds, Map, MappedRegion, Transform};
use builder_render::{Book, ComposedPage, raster, safe_asset};
use serde::de::DeserializeOwned;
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
