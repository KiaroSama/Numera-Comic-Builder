use super::{Packet, editable};
use crate::{
    PublicationApproval, model::Map, publication_status, record_review,
    require_publication_approval, webtoon,
};
use anyhow::{Context, Result};
use builder_render::{Book, FontFace, compose, raster::Raster};
use serde_json::json;
use std::{fs, path::Path};

fn compose_page(root: &Path, name: &str, shade: u8, text: &str) -> Result<Book> {
    let art = format!("{name}-art.png");
    let mask = format!("{name}-mask.png");
    let mut info = png::Info::with_size(200, 140);
    info.color_type = png::ColorType::Grayscale;
    info.bit_depth = png::BitDepth::Eight;
    let mut image = Raster {
        info,
        pixels: vec![shade; 200 * 140],
    };
    image.save(&root.join(&art))?;
    image.pixels.fill(0);
    for row in image.pixels.as_chunks_mut::<200>().0 {
        row[usize::from(shade / 4)] = 255;
    }
    image.save(&root.join(&mask))?;
    let plan = root.join(format!("{name}.json"));
    let spec = json!({"title":"Bridge signs","publication_mode":"manual","pages":[{"id":"p1",
        "art":art,"regions":[{"id":"sign","kind":"sfx","text":text,"x":10,"y":12,"w":175,"h":80,
            "font_size":20,"effect":{"occlusion":mask}}]}]});
    fs::write(&plan, serde_json::to_vec(&spec)?)?;
    let book = root.join(name);
    compose(&plan, &book)?;
    Ok(serde_json::from_slice(&fs::read(book.join("book.json"))?)?)
}

fn approve(root: &Path, book: &Path) -> Result<PublicationApproval> {
    let state = publication_status(root, book)?;
    let evidence = json!({"book_digest":state["book_digest"], "dependency_sha256":state["dependency_sha256"],
        "reviewer":"reader","observations":["I compared the bridge sign in both editions."]});
    record_review(
        root,
        book,
        "reader",
        "approved",
        &serde_json::to_vec(&evidence)?,
    )?;
    require_publication_approval(root, book)
}

fn write_entries(approval: &PublicationApproval, root: &Path, web: bool) -> Result<()> {
    let mut file = tempfile::tempfile()?;
    let mut packet = Packet::new(&mut file);
    if web {
        webtoon::write(approval, &mut packet, root)?;
    } else {
        editable(approval, &mut packet, "editable")?;
    }
    packet.finish()?;
    Ok(())
}

#[test]
fn zip_writers_consume_the_approved_revision_bytes() -> Result<()> {
    let tmp = tempfile::tempdir()?;
    let root = tmp.path();
    let original = compose_page(root, "first", 200, "LOOK")?;
    let replacement = compose_page(root, "second", 180, "WAIT")?;
    let book = root.join("first");
    let approval = approve(root, &book)?;
    let first = book
        .join("pages/p1/revisions")
        .join(&original.pages[0].revision);
    let second = root
        .join("second/pages/p1/revisions")
        .join(&replacement.pages[0].revision);
    // Exercise the writers after approval and structural preflight have both completed.
    for (name, web) in [
        ("clean.png", true),
        ("lettered.png", true),
        ("text-map.json", true),
        ("layers/sign-occlusion.png", true),
        ("art.png", false),
        ("index-entry.json", false),
        ("manifest.json", false),
        ("text-map.md", false),
        ("text-map.csv", false),
        ("layers/text-mask.png", false),
    ] {
        let path = first.join(name);
        let old = fs::read(&path)?;
        let other = fs::read(second.join(name))?;
        assert_ne!(old, other, "{name}");
        fs::write(&path, other)?;
        assert!(write_entries(&approval, root, false).is_err(), "{name}");
        if web {
            assert!(write_entries(&approval, root, true).is_err(), "{name}");
        }
        fs::write(path, old)?;
    }
    let map: Map = approval.read_approved_map(&original.pages[0])?;
    let font = map.fonts.first().context("Missing approved typeface")?;
    let (notice, _) = font.notices()[0];
    for (name, alternative) in [
        (format!("{}.ttf", font.sha256), FontFace::KalamBold.bytes()),
        (notice.to_owned(), FontFace::KalamBold.notices()[0].1),
    ] {
        let path = book.join("assets/fonts").join(&name);
        let old = fs::read(&path)?;
        assert_ne!(old, alternative, "{name}");
        fs::write(&path, alternative)?;
        assert!(write_entries(&approval, root, false).is_err(), "{name}");
        fs::write(path, old)?;
    }
    for web in [false, true] {
        write_entries(&approval, root, web)
            .context("Restoring the approved bytes must allow export")?;
    }
    Ok(())
}
