use anyhow::Result;
use builder_render::{compose, raster::Raster};
use serde_json::{Value, json};
use std::fs;

#[test]
fn an_unstyled_legacy_manifest_upgrades_text_evidence_without_changing_the_art() -> Result<()> {
    // The previous released CLI composed this 120-by-84 page with an implicit font face.
    let old_revision = "d7d1f20b9eb15ce04e6b1276953a0628f930f9c16e06decdb3a4f104599c9523";
    let clean = "551720028cafcc1f4459ef801582fc6fd3dc570c9146e97a0a90c5eba840cacc";
    let lettered = "07337c7a78fc0f21ff5556847631577465f6368a184acd282ac03d91abfd2dbe";
    let tmp = tempfile::tempdir()?;
    let root = tmp.path();
    let png = hex::decode(concat!(
        "89504e470d0a1a0a0000000d49484452000000780000005408000000006c61ac43",
        "0000003e4944415478daedcd310100000c0220fb47348d31760c0a901e89582c16",
        "8bc562b1582c168bc562b1582c168bc562b1582c168bc562b1582c168bc5bfe2",
        "0103ec89b0b86677260000000049454e44ae426082"
    ))?;
    fs::write(root.join("paper.png"), png)?;
    let input = json!({"title":"Older draft","pages":[{"id":"p","art":"paper.png","regions":[{
        "id":"caption","kind":"on_art_text","text":"Still.","x":10,"y":10,"w":100,"h":60,
        "font_size":20,"min_font_size":20}]}]});
    let manifest = root.join("plan.json");
    fs::write(&manifest, serde_json::to_vec(&input)?)?;
    let book = root.join("book");
    let old_path = format!("pages/p/revisions/{old_revision}");
    fs::create_dir_all(book.join(&old_path))?;
    let old_index = book.join(&old_path).join("index-entry.json");
    let original_index = serde_json::to_vec_pretty(&json!({
        "id":"p", "title":"", "revision":old_revision, "width":120, "height":84,
        "source_pages":[], "clean":format!("{old_path}/clean.png"),
        "lettered":format!("{old_path}/lettered.png"), "text_map":format!("{old_path}/text-map.json"),
        "clean_sha256":clean, "lettered_sha256":lettered,
    }))?;
    fs::write(&old_index, &original_index)?;
    fs::write(
        book.join("pages/p/current.json"),
        serde_json::to_vec(&json!({"revision":old_revision}))?,
    )?;

    compose(&manifest, &book)?;
    let book_index = book.join("book.json");
    let composed = fs::read(&book_index)?;
    let saved: Value = serde_json::from_slice(&composed)?;
    let page: builder_render::ComposedPage = serde_json::from_value(saved["pages"][0].clone())?;
    assert_ne!(page.revision, old_revision);
    // PNG encoders can write different bytes for the same decoded samples.
    assert_eq!(
        Raster::load(&book.join(page.clean))?.pixel_sha(),
        "a3562b7d12f9a3e09dc8f8c101b34cd2e331b37cdef1e6df1ece43d31495c42d"
    );
    assert_eq!(
        Raster::load(&book.join(page.lettered))?.pixel_sha(),
        "3d37a57ed4096f793018d7f2fffa8033df54e1155513f606974ce2ce666d0aa5"
    );
    let map: Value = serde_json::from_slice(&fs::read(book.join(page.text_map))?)?;
    assert_eq!(
        map["regions"][0]["reader_text_evidence"]["schema_version"],
        1
    );
    assert!(
        saved["composition"]["pages"][0]["regions"][0]
            .get("font_face")
            .is_none()
    );
    compose(&manifest, &book)?;
    assert_eq!(fs::read(&book_index)?, composed);
    assert_eq!(fs::read(&old_index)?, original_index);
    Ok(())
}
