use anyhow::Result;
use builder_render::compose;
use serde_json::{Value, json};
use std::fs;

#[test]
fn an_unstyled_pre_font_selection_manifest_keeps_its_published_revision() -> Result<()> {
    // The previous released CLI composed this original 120-by-84 gray test page.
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
    compose(&manifest, &book)?;
    let saved: Value = serde_json::from_slice(&fs::read(book.join("book.json"))?)?;
    assert_eq!(
        saved["pages"][0]["revision"],
        "d7d1f20b9eb15ce04e6b1276953a0628f930f9c16e06decdb3a4f104599c9523"
    );
    assert!(
        saved["composition"]["pages"][0]["regions"][0]
            .get("font_face")
            .is_none()
    );
    Ok(())
}
