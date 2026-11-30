//! Original, independently licensed font faces used by the lettering engine.
use crate::{PageInput, Region, lettering::Typeface};
use anyhow::Result;
use serde::{Deserialize, Serialize};
use serde_json::{Value, json};
use std::{
    collections::{BTreeMap, BTreeSet},
    fs,
    io::Write,
    path::Path,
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
        }
    }

    pub fn family(self) -> &'static str {
        match self {
            Self::BarlowSemibold | Self::BarlowSemiboldItalic => "Barlow Semi Condensed",
            _ => "DejaVu Sans",
        }
    }

    pub fn weight(self) -> u16 {
        match self {
            Self::BarlowSemibold | Self::BarlowSemiboldItalic => 600,
            Self::DejaVuSansBold | Self::DejaVuSansBoldOblique => 700,
            Self::DejaVuSansRegular | Self::DejaVuSansOblique => 400,
        }
    }

    pub fn style(self) -> &'static str {
        match self {
            Self::BarlowSemiboldItalic => "italic",
            Self::DejaVuSansOblique | Self::DejaVuSansBoldOblique => "oblique",
            _ => "normal",
        }
    }

    pub fn notices(self) -> &'static [FontNotice] {
        match self {
            Self::BarlowSemibold | Self::BarlowSemiboldItalic => BARLOW_NOTICES,
            _ => DEJAVU_NOTICES,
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

fn write_asset(dir: &Path, name: &str, bytes: &[u8]) -> Result<()> {
    let path = dir.join(name);
    if path.try_exists()? && fs::read(&path)? == bytes {
        return Ok(());
    }
    let mut tmp = tempfile::NamedTempFile::new_in(dir)?;
    tmp.write_all(bytes)?;
    tmp.as_file().sync_all()?;
    tmp.persist(path)?;
    Ok(())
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

    pub(crate) fn store(&self, out: &Path) -> Result<()> {
        let dir = out.join("assets/fonts");
        fs::create_dir_all(&dir)?;
        let mut notices = BTreeMap::new();
        for (face, font) in &self.faces {
            write_asset(&dir, &format!("{}.ttf", font.hash), face.bytes())?;
            notices.extend(face.notices().iter().copied());
        }
        for (name, bytes) in notices {
            write_asset(&dir, name, bytes)?;
        }
        Ok(())
    }
}
