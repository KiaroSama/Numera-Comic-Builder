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

mod support;

struct Face {
    name: &'static str,
    family: &'static str,
    weight: u16,
    style: &'static str,
    sha256: &'static str,
}

const FACES: [Face; 10] = [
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
    Face {
        name: "comic_neue_regular",
        family: "Comic Neue",
        weight: 400,
        style: "normal",
        sha256: "a0ee5a37c8b27c4db0700137d928598b1e23b0089e1546a8961909176b779360",
    },
    Face {
        name: "comic_neue_bold",
        family: "Comic Neue",
        weight: 700,
        style: "normal",
        sha256: "3e7e5fccfd7e0788f317b43312151c1bd5cf058c9697a8d83eac3939050bd61e",
    },
    Face {
        name: "comic_neue_bold_italic",
        family: "Comic Neue",
        weight: 700,
        style: "italic",
        sha256: "5c312c2a2fa64eee82f3b87fcfab8f3b12a5e59b043124401d322eb323cfbf16",
    },
    Face {
        name: "bangers_regular",
        family: "Bangers",
        weight: 400,
        style: "normal",
        sha256: "4160a7311de9342674cce9160cde9fcbb30f48190397d86ff1b70b455af65824",
    },
    Face {
        name: "kalam_bold",
        family: "Kalam",
        weight: 700,
        style: "normal",
        sha256: "2f6576601db015d4f6c08678120277fc8510b98c06e932ce7a6a9cbff4cbdded",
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
    let approval = support::approve(original.path(), &book)?;
    bundle(&approval, &archive, "editable")?;
    drop(approval);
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
    for (name, original) in [
        (
            "ComicNeue-OFL.txt",
            include_bytes!("../../builder-render/assets/ComicNeue-OFL.txt").as_slice(),
        ),
        (
            "Bangers-OFL.txt",
            include_bytes!("../../builder-render/assets/Bangers-OFL.txt").as_slice(),
        ),
        (
            "Kalam-OFL.txt",
            include_bytes!("../../builder-render/assets/Kalam-OFL.txt").as_slice(),
        ),
    ] {
        assert_eq!(fs::read(fonts.join(name))?, original);
    }
    assert_eq!(verify(&extracted)?["page_count"], FACES.len());
    let rebuilt = copy.path().join("rebuilt");
    compose(&extracted.join("composition.json"), &rebuilt)?;
    assert_eq!(rendered_pages(&rebuilt, &original_pixels)?, expected);
    Ok(())
}

#[test]
fn oval_speech_shell_is_shared_by_the_clean_and_editable_editions() -> Result<()> {
    let tmp = tempfile::tempdir()?;
    let root = tmp.path();
    let (width, height) = (360u32, 260u32);
    save_mask(
        &root.join("art.png"),
        width,
        height,
        &vec![170; (width * height) as usize],
    )?;
    let source = json!({"title":"Manga lettering","pages":[{"id":"p1","art":"art.png","regions":[
        {"id":"speech","kind":"dialogue","text":"Stay close.","x":30,"y":20,"w":180,"h":100,
        "tail_x":190,"tail_y":140,"font_size":23,"min_font_size":23,"balloon_shape":"oval"}
    ]}]});
    let plan = root.join("plan.json");
    fs::write(&plan, serde_json::to_vec(&source)?)?;
    let book = root.join("book");
    compose(&plan, &book)?;
    assert_eq!(verify(&book)?["page_count"], 1);
    let index: Value = serde_json::from_reader(File::open(book.join("book.json"))?)?;
    let page = &index["pages"][0];
    let path = |key| -> Result<PathBuf> {
        Ok(book.join(page[key].as_str().context("missing page asset")?))
    };
    let clean = Raster::load(&path("clean")?)?;
    let lettered = Raster::load(&path("lettered")?)?;
    let pixel = |r: &Raster, x: usize, y: usize| r.pixels[y * width as usize + x];
    assert_eq!(pixel(&clean, 50, 30), 170);
    assert_eq!(pixel(&clean, 120, 70), 255);
    assert_eq!(pixel(&clean, 180, 130), 255);
    assert_eq!(pixel(&lettered, 180, 130), pixel(&clean, 180, 130));
    let map: Value = serde_json::from_reader(File::open(path("text_map")?)?)?;
    assert_eq!(map["regions"][0]["balloon_shape"], "oval");
    assert_eq!(map["regions"][0]["shell"], "ellipse");

    let archive = root.join("editable.zip");
    let approval = support::approve(root, &book)?;
    bundle(&approval, &archive, "editable")?;
    let extracted = root.join("extracted");
    zip::ZipArchive::new(File::open(archive)?)?.extract(&extracted)?;
    let rebuilt = root.join("rebuilt");
    compose(&extracted.join("composition.json"), &rebuilt)?;
    let rebuilt_index: Value = serde_json::from_reader(File::open(rebuilt.join("book.json"))?)?;
    assert_eq!(
        rebuilt_index["pages"][0]["clean_sha256"],
        page["clean_sha256"]
    );
    assert_eq!(
        rebuilt_index["pages"][0]["lettered_sha256"],
        page["lettered_sha256"]
    );
    Ok(())
}

#[test]
fn outlined_manga_effect_is_detachable_from_the_original_art() -> Result<()> {
    let tmp = tempfile::tempdir()?;
    let root = tmp.path();
    let (width, height) = (360u32, 260u32);
    let original = vec![170; (width * height) as usize];
    save_mask(&root.join("art.png"), width, height, &original)?;
    let matrix = [0.96, 0.28, -7.0, -0.28, 0.96, 24.0, 0.0, 0.0, 1.0];
    let source = json!({"title":"Sound effect","pages":[{"id":"p1","art":"art.png","regions":[
        {"id":"sound","kind":"sfx","text":"CLACK","x":145,"y":157,"w":150,"h":60,
        "font_size":36,"min_font_size":36,"font_face":"bangers_regular","ink":19,
        "effect":{"matrix":matrix,"bend_px":3,"outline_px":3,"outline_ink":255}}
    ]}]});
    let plan = root.join("plan.json");
    fs::write(&plan, serde_json::to_vec(&source)?)?;
    let book = root.join("book");
    compose(&plan, &book)?;
    assert_eq!(verify(&book)?["page_count"], 1);
    let index: Value = serde_json::from_reader(File::open(book.join("book.json"))?)?;
    let page = &index["pages"][0];
    let path = |key| -> Result<PathBuf> {
        Ok(book.join(page[key].as_str().context("missing page asset")?))
    };
    let clean = Raster::load(&path("clean")?)?;
    assert_eq!(clean.pixels, original);
    let lettered = Raster::load(&path("lettered")?)?;
    let map_path = path("text_map")?;
    let map: Value = serde_json::from_reader(File::open(&map_path)?)?;
    let mask = Raster::load(
        &map_path
            .parent()
            .context("missing revision directory")?
            .join("layers/text-mask.png"),
    )?;
    assert_eq!(map["regions"][0]["transform"]["homography"], json!(matrix));
    assert_eq!(map["regions"][0]["transform"]["outline_px"], 3);
    assert!(map["regions"][0]["raster_support_px"].is_object());
    assert!(lettered.pixels.iter().any(|&p| p < 120));
    assert!(lettered.pixels.iter().any(|&p| p > 210));
    for ((&clean, &lettered), &support) in
        clean.pixels.iter().zip(&lettered.pixels).zip(&mask.pixels)
    {
        assert!(clean == lettered || support > 0);
    }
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
