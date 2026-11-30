use super::schema::*;
use anyhow::{Context, Result};
use serde_json::{Value, json};
use std::collections::{BTreeMap, BTreeSet};

const SCENE: &str =
    include_str!("../../../../skills/numera-comic-builder/references/upstream/mangaflow/scene.txt");
const ITEM: &str =
    include_str!("../../../../skills/numera-comic-builder/references/upstream/mangaflow/item.txt");

// Substitute only placeholders in the original template. Braces in a user's description are literal.
fn fill(template: &str, values: &[(&str, &str)]) -> Result<String> {
    let mut output = String::new();
    let mut rest = template;
    while let Some((before, suffix)) = rest.split_once("{{") {
        let (key, after) = suffix
            .split_once("}}")
            .context("Invalid bundled prompt template")?;
        let (_, value) = values
            .iter()
            .find(|(name, _)| *name == key)
            .with_context(|| format!("No binding for bundled prompt field {key}"))?;
        output.push_str(before);
        output.push_str(value);
        rest = after;
    }
    output.push_str(rest);
    Ok(output)
}

#[derive(Default)]
pub(super) struct SceneUse<'a> {
    pub cast: BTreeSet<&'a str>,
    pub props: BTreeSet<&'a str>,
}

pub(super) fn briefs(board: &Board, use_by_scene: BTreeMap<&str, SceneUse<'_>>) -> Result<Value> {
    let mut out = BTreeMap::new();
    for (id, usage) in use_by_scene {
        let scene = &board.scenes[id];
        let background = &board.references[&scene.background_id];
        let desc = if scene.description.trim().is_empty() {
            &background.description
        } else {
            &scene.description
        };
        let desc = if desc.trim().is_empty() { id } else { desc };
        let props: BTreeMap<_, _> = usage
            .props
            .iter()
            .map(|&key| (key, &board.references[key].description))
            .collect();
        let prop_data = serde_json::to_string(&props)?;
        let cast_data = serde_json::to_string(&usage.cast)?;
        let section_data = json!([{"id":id,"description":desc}]).to_string();
        let bg = fill(
            SCENE,
            &[
                ("scene", desc),
                ("section_name", id),
                ("section_id", id),
                ("key_items_json", &prop_data),
                ("section_characters_json", &cast_data),
                ("story_sections_json", &section_data),
                ("tone", &board.tone),
                ("time_weather", &scene.time_weather),
                ("comic_style", &board.style),
            ],
        )?;
        let mut objects = BTreeMap::new();
        for (key, description) in props {
            objects.insert(
                key,
                fill(
                    ITEM,
                    &[
                        ("item_name", key),
                        ("item_description", description),
                        ("section_name", id),
                        ("tone", &board.tone),
                        ("comic_style", &board.style),
                    ],
                )?,
            );
        }
        out.insert(id, json!({"background_brief":bg,"prop_briefs":objects}));
    }
    Ok(
        json!({"upstream":"flare200020/MangaFlow","commit":"b517986089c0a726d0ff90a46911098d2af289b3",
        "scene_template_sha256":builder_store::digest(SCENE.as_bytes()),"item_template_sha256":builder_store::digest(ITEM.as_bytes()),"scenes":out}),
    )
}
