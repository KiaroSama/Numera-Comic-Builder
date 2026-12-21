use anyhow::{Context, Result, anyhow, ensure};
use serde::Serialize;
use serde_json::{Value, json};
use std::{collections::BTreeMap, fs, io::Write, path::Path};
use tempfile::NamedTempFile;
pub fn read(path: &Path) -> Result<Value> {
    serde_json::from_slice(
        &fs::read(path).with_context(|| format!("Cannot read {}", path.display()))?,
    )
    .context("Invalid JSON document")
}
pub fn write(path: &Path, item: &impl Serialize) -> Result<()> {
    let parent = path.parent().context("Missing output directory")?;
    fs::create_dir_all(parent)?;
    let mut tmp = NamedTempFile::new_in(parent)?;
    serde_json::to_writer_pretty(&mut tmp, item)?;
    tmp.write_all(b"\n")?;
    tmp.as_file().sync_all()?;
    tmp.persist(path).map_err(|e| e.error)?;
    Ok(())
}
pub fn init(root: &Path, title: String, style: String, direction: String) -> Result<Value> {
    ensure!(!title.trim().is_empty(), "Title is required");
    ensure!(
        ["manga", "western-comic", "manhwa", "manhua", "webtoon"].contains(&style.as_str()),
        "Unsupported publication style"
    );
    ensure!(
        ["rtl", "ltr", "vertical"].contains(&direction.as_str()),
        "Invalid reading direction"
    );
    fs::create_dir_all(root)?;
    let settings = json!({"schema_version":1,"title":title,"style":style,"reading_direction":direction,"output_language":"en","color_mode":"monochrome","adaptation_mode":"faithful_full","generation":{"transport":"host","strategy":"whole_page","preserve_originals":true},"review":{"max_repair_rounds":3},"export":{"quality":"max","editions":["lettered","clean"]}});
    let file = root.join("project.json");
    if file.exists() {
        ensure!(
            read(&file)? == settings,
            "Project already exists with different settings"
        );
    } else {
        let mut temp = NamedTempFile::new_in(root)?;
        serde_json::to_writer_pretty(&mut temp, &settings)?;
        temp.as_file().sync_all()?;
        temp.persist_noclobber(&file).map_err(|e| e.error)?;
    }
    Ok(settings)
}
fn state(dir: &Path) -> Result<(Option<String>, Value)> {
    if dir.join("current.json").exists() {
        let (key, v) = builder_store::current::<Value>(dir)?;
        Ok((Some(key), v))
    } else {
        Ok((None, json!([])))
    }
}
pub fn references(root: &Path) -> Result<Value> {
    Ok(state(&root.join("references/history"))?.1)
}
pub fn reference(
    root: &Path,
    character: String,
    input: &Path,
    role: String,
    from: Option<String>,
    until: Option<String>,
    locked: bool,
) -> Result<Value> {
    builder_host::validate_cast_id(&character)?;
    ensure!(
        ["identity", "costume", "location", "prop", "pose", "style"].contains(&role.as_str()),
        "Unknown reference role"
    );
    if locked && role == "identity" {
        builder_host::validate_identity_window(from.as_deref(), until.as_deref())?;
    }
    ensure!(
        fs::metadata(input)?.len() <= 128 * 1024 * 1024,
        "Reference exceeds the size limit"
    );
    let contents = fs::read(input)?;
    let digest = builder_store::asset(root, &contents)?;
    let rec = json!({"character":character,"role":role,"sha256":digest,"valid_from":from,"valid_until":until,"locked":locked});
    let dir = root.join("references/history");
    let (old, mut all) = state(&dir)?;
    let entries = all.as_array_mut().context("Invalid reference history")?;
    if !entries.contains(&rec) {
        entries.push(rec.clone());
        builder_store::publish(&dir, &all, Some(old.as_deref().unwrap_or("")))?;
    }
    Ok(rec)
}
pub fn text_changes(manifest: &Path, changes: &Value) -> Result<Value> {
    let directory = manifest.parent().context("Missing manifest directory")?;
    let parts = changes
        .as_array()
        .context("Text changes must be a JSON array")?;
    ensure!(!parts.is_empty(), "No text changes supplied");
    let _lock = builder_render::lock_layout_after(directory, || {
        apply_text_changes(&mut read(manifest)?, parts).map(|_| ())
    })?;
    // The first edit may have raced with a writer while validating the initial input.
    let mut data = read(manifest)?;
    let changed = apply_text_changes(&mut data, parts)?;
    if changed > 0 {
        write(manifest, &data)?;
    }
    Ok(json!({"changed_regions":changed,"artwork_regenerated":false}))
}

fn apply_text_changes(data: &mut Value, parts: &[Value]) -> Result<usize> {
    let mut targets = BTreeMap::new();
    let mut changed = 0;
    for part in parts {
        let page = part["page"].as_str().context("Missing page identifier")?;
        let region = part["region"]
            .as_str()
            .context("Missing region identifier")?;
        let text = part["text"].as_str().context("Missing new text")?;
        ensure!(text.chars().count() <= 8192, "Text is too long");
        if let Some(previous) = targets.insert((page, region), text) {
            ensure!(
                previous == text,
                "Conflicting edits for page {page}, region {region}"
            );
            continue;
        }
        let p = data["pages"]
            .as_array_mut()
            .context("Missing pages")?
            .iter_mut()
            .find(|p| p["id"] == page)
            .ok_or_else(|| anyhow!("Unknown page {page}"))?;
        let r = p["regions"]
            .as_array_mut()
            .context("Missing regions")?
            .iter_mut()
            .find(|r| r["id"] == region)
            .ok_or_else(|| anyhow!("Unknown region {region}"))?;
        if r["text"] != text {
            r["text"] = json!(text);
            changed += 1;
        }
    }
    let _: builder_render::CompositionInput = serde_json::from_value(data.clone())?;
    Ok(changed)
}
pub fn prepare_plan(root: &Path) -> Result<Value> {
    let index = builder_io::inspect(root)?;
    let plan = json!({"schema_version":1,"source_digest":index.source_digest,"selected_range":index.selected_range,"output_language":"en","work":"host_story_planning","instruction":"For every narrative span, prepare English beats, cast/timeline references and a reviewable page plan. Resolve uncertain reading order against the physical page.","source_pages":index.pages.iter().map(|p|json!({"page":p.number,"locator":p.locator,"span_ids":p.spans.iter().map(|s|&s.id).collect::<Vec<_>>(),"review_regions":p.review_regions})).collect::<Vec<_>>()});
    write(&root.join("planning/source-work.json"), &plan)?;
    Ok(plan)
}
pub fn review_state(root: &Path, book: &Path) -> Result<Value> {
    builder_delivery::publication_status(root, book)
}
pub fn review(
    root: &Path,
    book: &Path,
    reviewer: &str,
    decision: &str,
    evidence: &Path,
) -> Result<Value> {
    builder_delivery::record_review(root, book, reviewer, decision, &fs::read(evidence)?)
}
pub fn repair(root: &Path, book: &Path, finding: &str, worker: &str) -> Result<Value> {
    builder_delivery::record_repair(root, book, finding, worker)
}
