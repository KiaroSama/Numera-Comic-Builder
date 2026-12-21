//! Original, independently licensed font faces used by the lettering engine.
use crate::{PageInput, Region, lettering::Typeface, output::Directory};
use anyhow::{Context, Result, ensure};
use serde::{Deserialize, Serialize};
use serde_json::{Value, json};
use std::{
    collections::{BTreeMap, BTreeSet},
    io::{Read, Write},
};

#[derive(Clone, Copy, Debug, Deserialize, Serialize, PartialEq, Eq, PartialOrd, Ord)]
pub enum FontFace {
    #[serde(rename = "barlow_semibold")]
    BarlowSemibold,
    #[serde(rename = "barlow_semibold_italic")]
    BarlowSemiboldItalic,
    #[serde(rename = "dejavu_sans_regular")]
    DejaVuSansRegular,
    #[serde(rename = "dejavu_sans_bold")]
    DejaVuSansBold,
    #[serde(rename = "dejavu_sans_oblique")]
    DejaVuSansOblique,
    #[serde(rename = "dejavu_sans_bold_oblique")]
    DejaVuSansBoldOblique,
    #[serde(rename = "comic_neue_regular")]
    ComicNeueRegular,
    #[serde(rename = "comic_neue_bold")]
    ComicNeueBold,
    #[serde(rename = "comic_neue_bold_italic")]
    ComicNeueBoldItalic,
    #[serde(rename = "bangers_regular")]
    BangersRegular,
    #[serde(rename = "kalam_bold")]
    KalamBold,
}

/// Font table row in a composed page. Older maps identify their Barlow faces by SHA only.
#[derive(Deserialize)]
pub struct FontDeclaration {
    pub sha256: String,
    pub font_face: Option<FontFace>,
    pub family: Option<String>,
    pub weight: Option<u16>,
    pub style: Option<String>,
}

impl FontDeclaration {
    pub fn notices(&self) -> &'static [FontNotice] {
        self.font_face.unwrap_or(FontFace::BarlowSemibold).notices()
    }
}

pub type FontNotice = (&'static str, &'static [u8]);
const BARLOW_NOTICES: &[FontNotice] = &[("OFL.txt", include_bytes!("../assets/OFL.txt"))];
const DEJAVU_NOTICES: &[FontNotice] = &[
    (
        "DejaVu-LICENSE.txt",
        include_bytes!("../assets/DejaVu-LICENSE.txt"),
    ),
    (
        "DejaVu-AUTHORS.txt",
        include_bytes!("../assets/DejaVu-AUTHORS.txt"),
    ),
];
const COMIC_NEUE_NOTICES: &[FontNotice] = &[(
    "ComicNeue-OFL.txt",
    include_bytes!("../assets/ComicNeue-OFL.txt"),
)];
const BANGERS_NOTICES: &[FontNotice] = &[(
    "Bangers-OFL.txt",
    include_bytes!("../assets/Bangers-OFL.txt"),
)];
const KALAM_NOTICES: &[FontNotice] =
    &[("Kalam-OFL.txt", include_bytes!("../assets/Kalam-OFL.txt"))];
pub(crate) const DEFAULT_FACES: [FontFace; 2] =
    [FontFace::BarlowSemibold, FontFace::BarlowSemiboldItalic];

impl FontFace {
    pub fn bytes(self) -> &'static [u8] {
        match self {
            Self::BarlowSemibold => include_bytes!("../assets/BarlowSemiCondensed-SemiBold.ttf"),
            Self::BarlowSemiboldItalic => {
                include_bytes!("../assets/BarlowSemiCondensed-SemiBoldItalic.ttf")
            }
            Self::DejaVuSansRegular => include_bytes!("../assets/DejaVuSans.ttf"),
            Self::DejaVuSansBold => include_bytes!("../assets/DejaVuSans-Bold.ttf"),
            Self::DejaVuSansOblique => include_bytes!("../assets/DejaVuSans-Oblique.ttf"),
            Self::DejaVuSansBoldOblique => include_bytes!("../assets/DejaVuSans-BoldOblique.ttf"),
            Self::ComicNeueRegular => include_bytes!("../assets/ComicNeue-Regular.ttf"),
            Self::ComicNeueBold => include_bytes!("../assets/ComicNeue-Bold.ttf"),
            Self::ComicNeueBoldItalic => include_bytes!("../assets/ComicNeue-BoldItalic.ttf"),
            Self::BangersRegular => include_bytes!("../assets/Bangers-Regular.ttf"),
            Self::KalamBold => include_bytes!("../assets/Kalam-Bold.ttf"),
        }
    }

    pub fn family(self) -> &'static str {
        match self {
            Self::BarlowSemibold | Self::BarlowSemiboldItalic => "Barlow Semi Condensed",
            Self::DejaVuSansRegular
            | Self::DejaVuSansBold
            | Self::DejaVuSansOblique
            | Self::DejaVuSansBoldOblique => "DejaVu Sans",
            Self::ComicNeueRegular | Self::ComicNeueBold | Self::ComicNeueBoldItalic => {
                "Comic Neue"
            }
            Self::BangersRegular => "Bangers",
            Self::KalamBold => "Kalam",
        }
    }

    pub fn weight(self) -> u16 {
        match self {
            Self::BarlowSemibold | Self::BarlowSemiboldItalic => 600,
            Self::DejaVuSansBold
            | Self::DejaVuSansBoldOblique
            | Self::ComicNeueBold
            | Self::ComicNeueBoldItalic
            | Self::KalamBold => 700,
            Self::DejaVuSansRegular
            | Self::DejaVuSansOblique
            | Self::ComicNeueRegular
            | Self::BangersRegular => 400,
        }
    }

    pub fn style(self) -> &'static str {
        match self {
            Self::BarlowSemiboldItalic | Self::ComicNeueBoldItalic => "italic",
            Self::DejaVuSansOblique | Self::DejaVuSansBoldOblique => "oblique",
            _ => "normal",
        }
    }

    pub fn notices(self) -> &'static [FontNotice] {
        match self {
            Self::BarlowSemibold | Self::BarlowSemiboldItalic => BARLOW_NOTICES,
            Self::DejaVuSansRegular
            | Self::DejaVuSansBold
            | Self::DejaVuSansOblique
            | Self::DejaVuSansBoldOblique => DEJAVU_NOTICES,
            Self::ComicNeueRegular | Self::ComicNeueBold | Self::ComicNeueBoldItalic => {
                COMIC_NEUE_NOTICES
            }
            Self::BangersRegular => BANGERS_NOTICES,
            Self::KalamBold => KALAM_NOTICES,
        }
    }

    pub fn default_for_kind(kind: &str) -> Self {
        if matches!(kind, "thought" | "sfx") {
            Self::BarlowSemiboldItalic
        } else {
            Self::BarlowSemibold
        }
    }

    pub(crate) fn for_region(region: &Region) -> Self {
        region
            .font_face
            .unwrap_or_else(|| Self::default_for_kind(&region.kind))
    }
}

/// The exact historical Windows Barlow notice is an accepted immutable asset.
pub fn matches_font_notice(name: &str, expected: &[u8], actual: &[u8]) -> bool {
    if actual == expected {
        return true;
    }
    if name != "OFL.txt" || expected != BARLOW_NOTICES[0].1 {
        return false;
    }
    let mut crlf = Vec::with_capacity(expected.len());
    for &byte in expected {
        if byte == b'\n' {
            crlf.push(b'\r');
        }
        crlf.push(byte);
    }
    actual == crlf
}

fn verify_asset(dir: &Directory, name: &str, bytes: &[u8]) -> Result<()> {
    let max = if name == "OFL.txt" {
        bytes.len() * 2
    } else {
        bytes.len()
    };
    let mut actual = Vec::new();
    dir.read(name)?
        .take(max as u64 + 1)
        .read_to_end(&mut actual)?;
    ensure!(
        matches_font_notice(name, bytes, &actual),
        "Immutable font asset differs: {name}"
    );
    Ok(())
}

fn write_asset(dir: &Directory, name: &str, bytes: &[u8]) -> Result<()> {
    if dir.regular_file_exists(name)? {
        return verify_asset(dir, name, bytes);
    }
    dir.ensure_attached()?;
    let mut tmp = tempfile::NamedTempFile::new_in(dir.path())?;
    tmp.write_all(bytes)?;
    tmp.as_file().sync_all()?;
    tmp.persist_noclobber(dir.path().join(name))
        .with_context(|| format!("Store font asset {name}"))?;
    verify_asset(dir, name, bytes)
}

pub(crate) struct FontSet {
    faces: BTreeMap<FontFace, Typeface>,
}
impl FontSet {
    pub(crate) fn load(pages: &[PageInput]) -> Result<Self> {
        let used: BTreeSet<_> = pages.iter().flat_map(Self::page_faces).collect();
        let faces = used
            .into_iter()
            .map(|id| Ok((id, Typeface::new(id.bytes())?)))
            .collect::<Result<_>>()?;
        Ok(Self { faces })
    }

    pub(crate) fn get(&self, face: FontFace) -> &Typeface {
        &self.faces[&face]
    }

    pub(crate) fn page_faces(page: &PageInput) -> BTreeSet<FontFace> {
        if page.regions.iter().any(|r| r.font_face.is_some()) {
            page.regions.iter().map(FontFace::for_region).collect()
        } else {
            // Previous render revisions always recorded the two Barlow faces in this order.
            DEFAULT_FACES.into()
        }
    }

    pub(crate) fn page_record(&self, page: &PageInput) -> Vec<Value> {
        if page.regions.iter().all(|r| r.font_face.is_none()) {
            return vec![
                json!({"family":"Barlow Semi Condensed SemiBold","sha256":self.get(FontFace::BarlowSemibold).hash}),
                json!({"family":"Barlow Semi Condensed SemiBold Italic","sha256":self.get(FontFace::BarlowSemiboldItalic).hash}),
            ];
        }
        Self::page_faces(page).into_iter().map(|face| {
            json!({"font_face":face,"family":face.family(),"weight":face.weight(),"style":face.style(),"sha256":self.get(face).hash})
        }).collect()
    }

    pub(crate) fn verify_page(&self, dir: &Directory, page: &PageInput) -> Result<()> {
        let mut notices = BTreeMap::new();
        for face in Self::page_faces(page) {
            let font = self.get(face);
            verify_asset(dir, &format!("{}.ttf", font.hash), face.bytes())?;
            notices.extend(face.notices().iter().copied());
        }
        for (name, bytes) in notices {
            verify_asset(dir, name, bytes)?;
        }
        Ok(())
    }

    pub(crate) fn store(&self, dir: &Directory) -> Result<()> {
        let mut notices = BTreeMap::new();
        for (face, font) in &self.faces {
            write_asset(dir, &format!("{}.ttf", font.hash), face.bytes())?;
            notices.extend(face.notices().iter().copied());
        }
        for (name, bytes) in notices {
            write_asset(dir, name, bytes)?;
        }
        Ok(())
    }
}
