#[path = "../../builder-delivery/tests/support/mod.rs"]
mod support;

use anyhow::Result;
use builder_export::export;
use builder_render::{compose, raster::Raster};
use serde_json::json;
use std::{fs, path::Path};

fn book(root: &Path, transparent: bool, neighbor: bool, ink: u8, size: u32) -> Result<()> {
    let (w, h) = (384, 144);
    let mut info = png::Info::with_size(w, h);
    info.color_type = if transparent {
        png::ColorType::Rgba
    } else {
        png::ColorType::Grayscale
    };
    let pixels = if transparent {
        [255, 255, 255, 0].repeat((w * h) as usize)
    } else {
        vec![200; (w * h) as usize]
    };
    Raster { info, pixels }.save(&root.join("art.png"))?;
    let mut regions = vec![
        json!({"id":"sign","kind":"label","text":"GO!","font_face":"dejavu_sans_regular","x":4,"y":5,"w":145,"h":50,"font_size":size,"min_font_size":size,"ink":ink}),
    ];
    if neighbor {
        regions.push(json!({"id":"neighbor","kind":"label","text":"WAIT!","x":220,"y":10,"w":160,"h":80,"font_size":20,"ink":19}));
    }
    let plan = root.join("plan.json");
    fs::write(
        &plan,
        serde_json::to_vec(
            &json!({"title":"Bridge signs","dpi":72,"pages":[{"id":"p1","art":"art.png","regions":regions}]}),
        )?,
    )?;
    compose(&plan, &root.join("book"))
}

#[test]
fn pdf_checks_each_region_on_white_while_transparent_png_keeps_its_alpha() -> Result<()> {
    for neighbor in [false, true] {
        let tmp = tempfile::tempdir()?;
        let root = tmp.path();
        book(root, true, neighbor, 255, 24)?;
        let approval = support::approve(root, &root.join("book"))?;
        export(&approval, &root.join("sign.png"), "lettered", "lossless")?;
        assert!(Raster::load(&root.join("sign.png"))?.has_alpha());
        for quality in ["low", "medium", "high", "lossless", "max"] {
            let file = root.join("existing.pdf");
            fs::write(&file, b"previous edition")?;
            let error = export(&approval, &file, "lettered", quality).unwrap_err();
            assert!(format!("{error:#}").contains("sign"), "{error:#}");
            assert_eq!(fs::read(&file)?, b"previous edition");
            export(&approval, &root.join("clean.pdf"), "clean", quality)?;
        }
    }
    Ok(())
}

#[test]
fn jpeg_checks_decoded_ink_without_imposing_a_contrast_threshold() -> Result<()> {
    let tmp = tempfile::tempdir()?;
    let root = tmp.path();
    book(root, false, true, 199, 12)?;
    let approval = support::approve(root, &root.join("book"))?;
    for quality in ["low", "medium"] {
        assert!(
            export(&approval, &root.join("lost.pdf"), "lettered", quality).is_err(),
            "{quality}"
        );
    }
    for quality in ["high", "lossless", "max"] {
        export(&approval, &root.join("visible.pdf"), "lettered", quality)?;
    }
    Ok(())
}

#[test]
fn resized_color_pdf_preserves_visible_overlapping_regions() -> Result<()> {
    let tmp = tempfile::tempdir()?;
    let root = tmp.path();
    let (w, h) = (1441, 169);
    let mut info = png::Info::with_size(w, h);
    info.color_type = png::ColorType::Rgb;
    Raster {
        info,
        pixels: [238, 217, 180].repeat((w * h) as usize),
    }
    .save(&root.join("art.png"))?;
    let plan = root.join("plan.json");
    fs::write(
        &plan,
        serde_json::to_vec(
            &json!({"title":"Open gate","pages":[{"id":"p1","art":"art.png","regions":[
                {"id":"bell","kind":"sfx","text":"RING","x":900,"y":12,"w":300,"h":105,"font_size":44,"ink":19},
                {"id":"gate","kind":"sfx","text":"GO!","x":980,"y":28,"w":270,"h":105,"font_size":40,"ink":64}
            ]}]}),
        )?,
    )?;
    let book = root.join("book");
    compose(&plan, &book)?;
    let approval = support::approve(root, &book)?;
    for quality in ["low", "high"] {
        export(&approval, &root.join("visible.pdf"), "lettered", quality)?;
    }
    Ok(())
}

#[test]
fn recomposing_a_restored_book_preserves_exports_from_its_earlier_approval() -> Result<()> {
    let temp = tempfile::tempdir()?;
    let root = temp.path();
    book(root, false, true, 15, 24)?;
    let source = support::approve(root, &root.join("book"))?;
    let package = root.join("original.zip");
    builder_delivery::bundle(&source, &package, "editable")?;
    drop(source);
    let restored = root.join("restored");
    zip::ZipArchive::new(fs::File::open(package)?)?.extract(&restored)?;
    assert!(!restored.join(".compose.lock").try_exists()?);
    let approval = support::approve(root, &restored)?;
    let publish = |name: &str| {
        let output = root.join(name);
        if name == "editable.zip" {
            builder_delivery::bundle(&approval, &output, "editable")
        } else {
            export(&approval, &output, "lettered", "high")
        }
    };
    let mut previous = Vec::new();
    for name in [
        "reader.pdf",
        "reader.png",
        "reader.cbz",
        "reader.epub",
        "reader.zip",
        "reader.webtoon.zip",
        "editable.zip",
    ] {
        publish(name)?;
        previous.push((name, fs::read(root.join(name))?));
    }

    let mut info = png::Info::with_size(32, 8);
    info.color_type = png::ColorType::Grayscale;
    Raster {
        info,
        pixels: vec![180; 32 * 8],
    }
    .save(&root.join("small.png"))?;
    let plan = root.join("small.json");
    fs::write(
        &plan,
        serde_json::to_vec(&json!({"title":"Bridge detail","dpi":72,
        "pages":[{"id":"p1","art":"small.png","regions":[]}]}))?,
    )?;
    compose(&plan, &restored)?;
    assert_eq!(builder_delivery::verify(&restored)?["status"], "verified");
    for (name, bytes) in previous {
        let error = publish(name).unwrap_err();
        assert!(
            format!("{error:#}").contains("Published book changed during delivery"),
            "{name}: {error:#}"
        );
        assert_eq!(fs::read(root.join(name))?, bytes, "{name}");
    }
    let current = support::approve(root, &restored)?;
    let sample = root.join("small-reader.png");
    export(&current, &sample, "lettered", "high")?;
    let image = Raster::load(&sample)?;
    assert_eq!((image.info.width, image.info.height), (32, 8));
    Ok(())
}

#[test]
fn an_approved_pdf_uses_the_recorded_clean_page_for_lettering() -> Result<()> {
    let temp = tempfile::tempdir()?;
    let root = temp.path();
    book(root, false, true, 15, 24)?;
    let dir = root.join("book");
    let approval = support::approve(root, &dir)?;
    let clean = dir.join(&approval.book_index().pages[0].clean);
    let original = fs::read(&clean)?;
    let output = root.join("reader.pdf");
    export(&approval, &output, "lettered", "high")?;
    let previous = fs::read(&output)?;

    let mut revised = Raster::load(&clean)?;
    *revised.pixels.last_mut().unwrap() = 101;
    revised.save(&clean)?;
    for quality in ["low", "medium", "high", "max", "lossless"] {
        let error = export(&approval, &output, "lettered", quality).unwrap_err();
        assert!(
            format!("{error:#}").contains("SHA-256 mismatch"),
            "{quality}: {error:#}"
        );
        assert_eq!(fs::read(&output)?, previous);
    }
    fs::write(&clean, original)?;
    export(&approval, &output, "lettered", "high")?;
    assert_eq!(fs::read(&output)?, previous);
    Ok(())
}
