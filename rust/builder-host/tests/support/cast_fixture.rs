use anyhow::Result;
use serde_json::{Value, json};
use sha2::{Digest, Sha256};
use std::fs;
use std::path::{Path, PathBuf};

pub fn put(root: &Path, name: &str, doc: &Value) -> Result<PathBuf> {
    let path = root.join(name);
    fs::write(&path, serde_json::to_vec(doc)?)?;
    Ok(path)
}

pub fn sheet(root: &Path) -> Result<(Value, String)> {
    let path = root.join("turnaround.png");
    image::RgbImage::from_fn(90, 60, |x, y| image::Rgb([x as u8, y as u8, 0])).save(&path)?;
    let hash = hex::encode(Sha256::digest(fs::read(path)?));
    let sketch_path = root.join("sketch.png");
    image::GrayImage::from_fn(90, 60, |x, y| image::Luma([if x == y { 0 } else { 255 }]))
        .save(&sketch_path)?;
    let sketch_hash = hex::encode(Sha256::digest(fs::read(sketch_path)?));
    let names = [
        "face_front",
        "face_three_quarter",
        "face_profile",
        "body_front",
        "body_side",
        "body_back",
    ];
    let views:Vec<_>=names.iter().enumerate().map(|(i,v)|json!({"view":v,"path":"turnaround.png","sha256":hash,"sketch":{"path":"sketch.png","sha256":sketch_hash,"source_sha256":hash,"origin":"supplied_sketch"},"rect":[(i%3) as f64/3.,(i/3) as f64/2.,1./3.,0.5]})).collect();
    Ok((
        json!({"source_selection":{"authority":"color","era":"Fixture act I","evidence":"Author-supplied color model sheet"},"project_id":"demo","cast_id":"traveller","revision":1,"artist_id":"test-artist","identity":"Adult traveller with a long nose.","views":views,"states":[{"state_id":"at-gate","costume":"Heavy cloak","lighting":"Light from left","continuity":"Hood down"}],"sources":[{"locator":"fixture://cast-design","sha256":hash,"rights_basis":"original_creation","rights":"Synthetic CI artwork.","path":"turnaround.png"},{"locator":"fixture://sketch","sha256":sketch_hash,"rights_basis":"original_creation","rights":"Synthetic test sketch."}]}),
        hash,
    ))
}

pub fn decision(rev: &Value, reviewer: &str) -> Value {
    json!({"project_id":"demo","cast_id":"traveller","revision":rev["sheet"]["revision"],"sheet_sha256":rev["sheet_sha256"],"reviewer_id":reviewer,"decision":"accept","reviewed_renditions":["color","monochrome","sketch"],"notes":"Verified all six distinct views and the cloak against the source."})
}
