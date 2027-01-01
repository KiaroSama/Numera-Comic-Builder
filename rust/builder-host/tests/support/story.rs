use super::human;
use anyhow::Result;
use builder_host::{cast_register, cast_review, geometry_recipe};
use serde_json::{Value, json};
use sha2::{Digest, Sha256};
use std::{
    fs,
    path::{Path, PathBuf},
};

pub fn put(root: &Path, name: &str, doc: &Value) -> Result<PathBuf> {
    let file = root.join(name);
    fs::write(&file, serde_json::to_vec(doc)?)?;
    Ok(file)
}

pub fn digest(path: &Path) -> Result<String> {
    Ok(hex::encode(Sha256::digest(fs::read(path)?)))
}

pub fn cast(root: &Path, id: &str, value: u8) -> Result<(Value, Value)> {
    cast_with_states(
        root,
        id,
        value,
        json!([{"state_id":"day","costume":"A wool coat","lighting":"Daylight","continuity":"Buttoned collar"}]),
    )
}

pub fn cast_with_states(
    root: &Path,
    id: &str,
    value: u8,
    states: Value,
) -> Result<(Value, Value)> {
    let color = format!("{id}-color.png");
    let sketch = format!("{id}-sketch.png");
    image::RgbImage::from_fn(30, 20, |x, y| image::Rgb([value, x as u8, y as u8]))
        .save(root.join(&color))?;
    image::GrayImage::from_fn(30, 20, |x, y| {
        image::Luma([if x == y { value } else { 255 }])
    })
    .save(root.join(&sketch))?;
    let source = digest(&root.join(&color))?;
    let line = digest(&root.join(&sketch))?;
    let names = [
        "face_front",
        "face_three_quarter",
        "face_profile",
        "body_front",
        "body_side",
        "body_back",
    ];
    let views:Vec<_>=names.iter().enumerate().map(|(i,name)|json!({"view":name,"path":color,"sha256":source,"rect":[(i%3) as f64/3.,(i/3) as f64/2.,1./3.,0.5],"sketch":{"origin":"supplied_sketch","path":sketch,"sha256":line,"source_sha256":source}})).collect();
    let sheet = json!({"project_id":"demo","cast_id":id,"artist_id":"artist","revision":1,"identity":format!("traveller {id}"),"source_selection":{"authority":"color","era":"Fixture act I","evidence":"Original fixture color design"},"sources":[{"locator":"fixture://color","sha256":source,"path":color,"rights_basis":"original_creation","rights":"Original test fixture"},{"locator":"fixture://sketch","sha256":line,"path":sketch,"rights_basis":"original_creation","rights":"Original test fixture"}],"states":states,"views":views});
    let rev = cast_register(root, &put(root, "sheet.json", &sheet)?)?;
    let review = json!({"project_id":"demo","cast_id":id,"revision":1,"sheet_sha256":rev["sheet_sha256"],"reviewer_id":"reviewer","decision":"accept","reviewed_renditions":["color","monochrome","sketch"],"notes":"Checked the six fixture angles and all three renditions."});
    cast_review(root, &put(root, "review.json", &review)?)?;
    let mono = &rev["sheet"]["views"][0]["variants"]["monochrome"];
    Ok((
        json!({"cast_id":id,"state_id":"day","revision":1,"sheet_sha256":rev["sheet_sha256"]}),
        json!({"role":"cast_identity","path":mono["path"],"sha256":mono["sha256"]}),
    ))
}

pub fn request(root: &Path) -> Result<Value> {
    let mut r: Value = serde_json::from_str(include_str!(
        "../../../../config/adapters/request.example.json"
    ))?;
    r["intent"] = json!("story_page");
    human::bind_source(root, &mut r)?;
    r["cast_ids"] = json!([]);
    r["canvas"] = json!({"width":21,"height":16});
    r["capabilities"] = json!({"reference_inputs":"supported","max_references":5,"evidence":"Five fixtures supported"});
    r["geometry"] = json!({"panels":[{"id":"right","frame":[8,0,13,16],"prompt":"Walk in the rain.","subjects":[],"dialogue":[[0.0,0.0,0.5,0.25]]},{"id":"left","frame":[0,0,8,16],"prompt":"Look over one shoulder.","subjects":[]}]});
    Ok(r)
}

pub fn recipe(root: &Path, id: &str, dialect: &str) -> Result<Value> {
    geometry_recipe(
        root,
        &put(root, "brief.json", &json!({"job_id":id}))?,
        dialect,
    )
}
