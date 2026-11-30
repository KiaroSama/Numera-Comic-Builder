use anyhow::Result;
use builder_host::{beat_brief, layout_template, prepare, provider_request};
use serde_json::{Value, json};
use std::fs;
use std::path::{Path, PathBuf};
use tempfile::tempdir;

fn write(root: &Path, name: &str, value: &Value) -> Result<PathBuf> {
    let p = root.join(name);
    fs::write(&p, serde_json::to_vec(value)?)?;
    Ok(p)
}

#[test]
fn tt_slot_geometry_is_stable_and_reading_order_matches_the_book() -> Result<()> {
    let page = layout_template("hero-br-wide", 600, 900, "ltr")?;
    assert_eq!(
        page["source_sha256"],
        "7032460987db7b99384a24248bc77aecb8daa892026ed766eb49a754a572ac3a"
    );
    assert_eq!(page["panels"][0]["rect"], json!([12, 18, 576, 270]));
    assert_eq!(page["panels"][1]["rect"], json!([12, 306, 180, 576]));
    assert_eq!(page["panels"][2]["rect"], json!([204, 306, 384, 576]));
    let rtl = layout_template("hero-br-wide", 600, 900, "rtl")?;
    assert_eq!(rtl["panels"][1]["source_slot"], "3");
    assert_eq!(rtl["panels"][1]["rect"], page["panels"][2]["rect"]);
    assert_eq!(
        layout_template("hero-splash", 1024, 1536, "rtl")?["panels"]
            .as_array()
            .unwrap()
            .len(),
        5
    );
    assert!(layout_template("unknown", 600, 900, "ltr").is_err());
    Ok(())
}

#[test]
fn inkstone_brief_uses_exact_upstream_template_with_real_imported_spans() -> Result<()> {
    let d = tempdir()?;
    let root = d.path();
    let source = root.join("story.txt");
    fs::write(
        &source,
        "The red flag fell beside the gate. {{elements_json}}\n\nMira shut the gate.\n",
    )?;
    builder_io::import(&source, root, 1, None)?;
    let index = builder_io::inspect(root)?;
    let span = &index.pages[0].spans[0];
    let mut req = json!({"source_sha256":index.source_digest,"span_ids":[span.id],"elements":[{"name":"Mira"}],"beat_band":"Select the turning point at the gate."});
    let brief = beat_brief(root, &write(root, "brief.json", &req)?)?;
    let prompt = brief["prompt"].as_str().unwrap();
    assert!(
        prompt.contains("dramatizable turning points that a comic must SHOW")
            && prompt.contains("must_draw=true")
    );
    assert!(
        prompt.contains("{{elements_json}}")
            && prompt.contains("Mira")
            && !prompt.contains("{{source_chunk}}")
    );
    assert_eq!(brief["source_evidence"][0]["sha256"], span.digest);
    assert_eq!(
        brief["template_sha256"],
        "065d26f4f71f668def0f2360fc2f5dcdb62709f9bccb3b48fec63a1c7563363a"
    );
    req["source_sha256"] = json!("unexpected");
    assert!(beat_brief(root, &write(root, "brief.json", &req)?).is_err());
    Ok(())
}

#[test]
fn selected_storydiffusion_data_reaches_the_normal_native_host_payload() -> Result<()> {
    let d = tempdir()?;
    let root = d.path();
    let mut r: Value = serde_json::from_str(include_str!(
        "../../../config/adapters/request.example.json"
    ))?;
    r["style_preset"] = json!("storydiffusion_line_art");
    prepare(root, &write(root, "job.json", &r)?)?;
    let body = provider_request(root, "courtyard-001")?;
    let prompt = body["transport"]["arguments"]["prompt"].as_str().unwrap();
    assert!(
        prompt.starts_with("line art drawing A monochrome manga panel")
            && prompt.contains(
                "professional, sleek, modern, minimalist, graphic, line art, vector graphics"
            )
    );
    assert!(prompt.contains(body["style_guidance"]["negative_prompt"].as_str().unwrap()));
    assert_eq!(
        body["style_guidance"]["source_sha256"],
        "f172a5a800a2f849796aa996127c5a1e6ba677e0e7387cb773f1145e30465352"
    );
    r["job_id"] = json!("invalid");
    r["style_preset"] = json!("unknown");
    assert!(prepare(root, &write(root, "invalid.json", &r)?).is_err());
    Ok(())
}
