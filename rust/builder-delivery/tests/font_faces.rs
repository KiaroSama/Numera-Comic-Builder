use anyhow::{Context, Result};
use builder_delivery::{bundle, verify};
use builder_render::{
    compose,
    raster::{Raster, file_sha, save_mask},
};
use serde_json::{Value, json};
use std::{
    collections::BTreeSet,
    fs::{self, File},
    path::{Path, PathBuf},
};

struct Face {
    name: &'static str,
    family: &'static str,
    weight: u16,
    style: &'static str,
    sha256: &'static str,
}

const FACES: [Face; 5] = [
    Face {
        name: "dejavu_sans_regular",
        family: "DejaVu Sans",
        weight: 400,
        style: "normal",
        sha256: "7da195a74c55bef988d0d48f9508bd5d849425c1770dba5d7bfc6ce9ed848954",
    },
    Face {
        name: "dejavu_sans_bold",
        family: "DejaVu Sans",
        weight: 700,
        style: "normal",
        sha256: "e6476c1b80502924294eed40894c5b18e06c181444ca953e5334262df9c27724",
    },
    Face {
        name: "dejavu_sans_oblique",
        family: "DejaVu Sans",
        weight: 400,
        style: "oblique",
        sha256: "4af75fa16ee6d3ad43e1ecec41862c24954af26a55c6bb1ebb27bd486a50f5f4",
    },
    Face {
        name: "dejavu_sans_bold_oblique",
        family: "DejaVu Sans",
        weight: 700,
        style: "oblique",
        sha256: "eb436dca0c2594b73d8b603b892e374fdfd8d885d25ffb4f18df4c4c0b49e50f",
    },
    Face {
        name: "barlow_semibold_italic",
        family: "Barlow Semi Condensed",
        weight: 600,
        style: "italic",
        sha256: "8d06b9fba9eea0e4f4eddfc81af1f88781b0754e8648323de573e85040b59dda",
    },
];

fn write_plan(root: &Path, names: &[&str]) -> Result<PathBuf> {
    let (width, height) = (400u32, 120u32);
    let art = vec![227; (width * height) as usize];
    save_mask(&root.join("art.png"), width, height, &art)?;
    let pages: Vec<_> = names
        .iter()
        .map(|&name| {
            json!({"id":name,"art":"art.png","source_pages":[1],"regions":[{
                "id":"question","kind":"on_art_text","text":"Why did you stay?",
                "x":10,"y":10,"w":380,"h":100,"font_size":26,"min_font_size":26,"font_face":name
            }]})
        })
        .collect();
    let path = root.join("plan.json");
    fs::write(
        &path,
        serde_json::to_vec(&json!({"title":"Faces","pages":pages}))?,
    )?;
    Ok(path)
}

fn rendered_pages(book: &Path, original_pixels: &str) -> Result<Vec<String>> {
    assert_eq!(verify(book)?["page_count"], FACES.len());
    let index: Value = serde_json::from_reader(File::open(book.join("book.json"))?)?;
    let pages = index["pages"].as_array().context("missing pages")?;
    assert_eq!(pages.len(), FACES.len());
    let mut rendered = Vec::new();
    for (page, face) in pages.iter().zip(&FACES) {
        assert_eq!(page["id"], face.name);
        let map_path = page["text_map"].as_str().context("missing text map")?;
        let map: Value = serde_json::from_reader(File::open(book.join(map_path))?)?;
        let region = &map["regions"][0];
        assert_eq!(region["font_face"], face.name);
        assert_eq!(region["font_family"], face.family);
        assert_eq!(region["font_weight"], face.weight);
        assert_eq!(region["font_style"], face.style);
        assert_eq!(region["font_size_px"].as_f64(), Some(26.0));
        assert_eq!(region["font_sha256"], face.sha256);
        assert_eq!(region["text"], "Why did you stay?");
        let clean = book.join(page["clean"].as_str().context("missing clean page")?);
        let lettered = book.join(page["lettered"].as_str().context("missing lettered page")?);
        assert_eq!(Raster::load(&clean)?.pixel_sha(), original_pixels);
        let pixels = Raster::load(&lettered)?.pixel_sha();
        assert_ne!(pixels, original_pixels);
        rendered.push(pixels);
    }
    assert_eq!(rendered.iter().collect::<BTreeSet<_>>().len(), FACES.len());
    Ok(rendered)
}

#[test]
fn chosen_faces_preserve_original_art_distinct_glyphs_and_editable_font_files() -> Result<()> {
    let original = tempfile::tempdir()?;
    let names = FACES.each_ref().map(|face| face.name);
    let plan = write_plan(original.path(), &names)?;
    let original_pixels = Raster::load(&original.path().join("art.png"))?.pixel_sha();
    let book = original.path().join("book");
    compose(&plan, &book)?;
    let expected = rendered_pages(&book, &original_pixels)?;

    let copy = tempfile::tempdir()?;
    let archive = copy.path().join("editable.zip");
    bundle(&book, &archive, "editable")?;
    original.close()?;
    let extracted = copy.path().join("extracted");
    zip::ZipArchive::new(File::open(archive)?)?.extract(&extracted)?;
    let fonts = extracted.join("assets/fonts");
    for face in &FACES {
        let ttf = fonts.join(format!("{}.ttf", face.sha256));
        assert_eq!(file_sha(&ttf)?, face.sha256);
    }
    assert_eq!(
        fs::read(fonts.join("DejaVu-LICENSE.txt"))?,
        include_bytes!("../../builder-render/assets/DejaVu-LICENSE.txt").as_slice()
    );
    assert_eq!(
        fs::read(fonts.join("DejaVu-AUTHORS.txt"))?,
        include_bytes!("../../builder-render/assets/DejaVu-AUTHORS.txt").as_slice()
    );
    assert_eq!(verify(&extracted)?["page_count"], FACES.len());
    let rebuilt = copy.path().join("rebuilt");
    compose(&extracted.join("composition.json"), &rebuilt)?;
    assert_eq!(rendered_pages(&rebuilt, &original_pixels)?, expected);
    Ok(())
}

#[test]
fn unknown_face_fails_before_book_is_published() -> Result<()> {
    let tmp = tempfile::tempdir()?;
    let plan = write_plan(tmp.path(), &["unknown_italic"])?;
    let book = tmp.path().join("book");
    let error = compose(&plan, &book).unwrap_err();
    assert!(format!("{error:#}").contains("unknown_italic"));
    assert!(!book.join("book.json").exists());
    Ok(())
}
