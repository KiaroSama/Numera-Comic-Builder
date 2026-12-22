//! Recover unchanged page revisions from an editable package's verified contents.
use crate::{
    Book, ComposedPage, CompositionInput, EffectRenderer, PageInput, output::Directory, raster,
    safe_asset,
};
use anyhow::{Context, Result, ensure};
use serde::Deserialize;
use serde_json::Value;
use std::{
    collections::BTreeMap,
    fs,
    path::{Path, PathBuf},
};

#[derive(Deserialize)]
struct Packet {
    schema_version: u32,
    kind: String,
    book: String,
    editable_input: String,
    snapshot_sha256: String,
    asset_sha256: BTreeMap<String, String>,
}

pub(crate) struct Archive {
    root: PathBuf,
    packet: Packet,
    book: Book,
    book_bytes: Vec<u8>,
    input_unchanged: bool,
    canonical: Option<Value>,
}

// Restore the exporter's spelling of known fields, including omitted nulls,
// defaults and floating-point values. Preserve all extra keys at every level.
// A typed round trip alone would discard page-level source links.
fn apply_serialized_fields(raw: &mut Value, typed: Value) {
    match (raw, typed) {
        (Value::Object(fields), Value::Object(values)) => {
            for (key, value) in values {
                apply_serialized_fields(fields.entry(key).or_insert(Value::Null), value);
            }
        }
        (Value::Array(items), Value::Array(values)) if items.len() == values.len() => {
            for (item, value) in items.iter_mut().zip(values) {
                apply_serialized_fields(item, value);
            }
        }
        (field, value) => *field = value,
    }
}

/// Preserve explicitly supported editorial annotations when rebuilding an index.
/// Unknown local metadata is omitted, and its contents are never logged.
pub(crate) fn retain_editor_metadata(raw: &Value, output: &mut Value) {
    let mut omitted = raw.as_object().map_or(0, |fields| {
        fields
            .keys()
            .filter(|key| {
                output.get(key.as_str()).is_none()
                    && !matches!(
                        key.as_str(),
                        "editor_metadata"
                            | "font_face"
                            | "balloon_shape"
                            | "safe_cuts_y"
                            | "layout_receipt"
                            | "layout_receipt_sha256"
                            | "preserve_color"
                            | "publication_mode"
                    )
            })
            .count()
    });
    let Some(metadata) = raw.get("editor_metadata") else {
        if omitted != 0 {
            eprintln!("Ignored {omitted} unsupported editor metadata fields");
        }
        return;
    };
    let Some(fields) = metadata.as_object() else {
        eprintln!("Ignored unsupported editor metadata value");
        return;
    };
    let mut retained = serde_json::Map::new();
    for (key, value) in fields {
        let valid = match key.as_str() {
            "note" | "label" => value.is_string(),
            "tags" => value
                .as_array()
                .is_some_and(|tags| tags.iter().all(Value::is_string)),
            _ => {
                omitted += 1;
                continue;
            }
        };
        if valid {
            retained.insert(key.clone(), value.clone());
        } else {
            omitted += 1;
        }
    }
    if omitted != 0 {
        eprintln!("Ignored {omitted} unsupported editor metadata fields");
    }
    output["editor_metadata"] = Value::Object(retained);
}

fn canonical_input(raw: &Value, input: &CompositionInput) -> Result<Value> {
    let mut result = raw.clone();
    if raw.get("dpi").is_some() {
        result["dpi"] = Value::from(input.dpi);
    }
    for (i, page) in input.pages.iter().enumerate() {
        let value = &mut result["pages"][i];
        apply_serialized_fields(value, serde_json::to_value(page)?);
        if page.safe_cuts_y.is_empty()
            && let Some(fields) = value.as_object_mut()
        {
            fields.remove("safe_cuts_y");
        }
        // These optional fields are omitted by the exporter when unset.
        for (j, region) in page.regions.iter().enumerate() {
            if let Some(fields) = value["regions"][j].as_object_mut() {
                if region.font_face.is_none() {
                    fields.remove("font_face");
                }
                if region.balloon_shape.is_none() {
                    fields.remove("balloon_shape");
                }
            }
        }
    }
    Ok(result)
}

impl Archive {
    pub fn open(
        manifest: &Path,
        base: &Path,
        input: &CompositionInput,
        raw: &Value,
    ) -> Result<Option<Self>> {
        if manifest.file_name().and_then(|s| s.to_str()) != Some("composition.json")
            || !input.pages.iter().any(|p| {
                p.art
                    .strip_prefix(&format!("pages/{}/revisions/", p.id))
                    .and_then(|path| path.strip_suffix("/art.png"))
                    .is_some_and(|revision| !revision.is_empty() && !revision.contains('/'))
            })
            || !base.join("bundle.json").try_exists()?
        {
            return Ok(None);
        }
        let packet: Packet =
            serde_json::from_reader(fs::File::open(safe_asset(base, "bundle.json")?)?)?;
        ensure!(
            packet.schema_version == 1
                && matches!(packet.kind.as_str(), "editable" | "png")
                && packet.book == "book.json"
                && packet.editable_input == "composition.json",
            "Invalid editable package index"
        );
        let book_bytes = fs::read(safe_asset(base, "book.json")?)?;
        ensure!(
            packet.asset_sha256.get("book.json") == Some(&packet.snapshot_sha256)
                && raster::sha(&book_bytes) == packet.snapshot_sha256,
            "Editable package book digest mismatch"
        );
        let book: Book = serde_json::from_slice(&book_bytes)?;
        ensure!(book.schema_version == 1, "Unsupported archived book format");
        let expected_input = packet
            .asset_sha256
            .get("composition.json")
            .context("Missing archived composition digest")?;
        // An editor can change JSON indentation without changing the approved input.
        let same_digest = expected_input == &raster::file_sha(manifest)?
            || expected_input == &raster::sha(&serde_json::to_vec_pretty(raw)?);
        let canonical = (!same_digest)
            .then(|| canonical_input(raw, input))
            .transpose()?;
        let candidate = canonical.as_ref().unwrap_or(raw);
        let input_unchanged = (same_digest
            || expected_input == &raster::sha(&serde_json::to_vec_pretty(candidate)?))
            && book.composition.as_ref().is_none_or(|v| v == candidate)
            && book.title == input.title
            && book.reading_direction == input.reading_direction
            && book.dpi == input.dpi
            && book.publication_mode == input.publication_mode;
        Ok(Some(Self {
            root: base.to_owned(),
            packet,
            book,
            book_bytes,
            input_unchanged,
            canonical,
        }))
    }

    pub fn page(
        &self,
        index: usize,
        page: &PageInput,
        raw: &Value,
    ) -> Result<Option<ArchivedPage<'_>>> {
        let Some(entry) = self
            .book
            .pages
            .get(index)
            .filter(|p| p.id == page.id)
            .or_else(|| self.book.pages.iter().find(|p| p.id == page.id))
        else {
            return Ok(None);
        };
        let prefix = format!("pages/{}/revisions/{}", page.id, entry.revision);
        if page.art != format!("{prefix}/art.png") {
            return Ok(None);
        }
        ensure!(
            entry.revision.len() == 64
                && entry
                    .revision
                    .bytes()
                    .all(|b| b.is_ascii_digit() || (b'a'..=b'f').contains(&b)),
            "Invalid archived revision identity"
        );
        let equivalent = |saved: &Value| {
            saved == raw
                || self
                    .canonical
                    .as_ref()
                    .is_some_and(|v| saved == &v["pages"][index])
        };
        if !self.input_unchanged
            && let Some(composition) = &self.book.composition
        {
            let matches = composition["pages"].as_array().is_some_and(|pages| {
                pages.get(index).is_some_and(equivalent) || pages.iter().any(equivalent)
            });
            if !matches {
                return Ok(None);
            }
        }
        let map_name = format!("{prefix}/text-map.json");
        let expected = self
            .packet
            .asset_sha256
            .get(&map_name)
            .context("Missing archived text map digest")?;
        let map: crate::text_map::Map = serde_json::from_reader(raster::verified_reader(
            &safe_asset(&self.root, &map_name)?,
            expected,
        )?)?;
        if !self.input_unchanged
            && self.book.composition.is_none()
            && !equivalent(&map.editable_page(entry))
        {
            return Ok(None);
        }
        // Editing artwork or an occlusion mask creates a new revision.
        for input in std::iter::once(page.art.as_str()).chain(
            page.regions
                .iter()
                .filter_map(|r| r.effect.as_ref()?.occlusion.as_deref()),
        ) {
            let hash = raster::file_sha(&safe_asset(&self.root, input)?)?;
            let expected = self
                .packet
                .asset_sha256
                .get(input)
                .with_context(|| format!("Missing archived digest for {input}"))?;
            if expected != &hash {
                return Ok(None);
            }
        }
        let marker = map.effect_renderer;
        ensure!(
            map.lettering_version.is_none_or(|version| version == 2),
            "Unsupported archived lettering version"
        );
        Ok(Some(ArchivedPage {
            entry,
            dir: Directory::existing(&safe_asset(&self.root, &prefix)?)?,
            prefix,
            marker,
            modern_lettering: map.lettering_version == Some(2),
            pixel_hash_version: map.pixel_hash_version,
            hashes: &self.packet.asset_sha256,
        }))
    }

    pub fn exact_index(&self, entries: &[ComposedPage]) -> Option<&[u8]> {
        (self.input_unchanged && entries == self.book.pages.as_slice())
            .then_some(self.book_bytes.as_slice())
    }
}

pub(crate) struct ArchivedPage<'a> {
    pub entry: &'a ComposedPage,
    pub dir: Directory,
    pub marker: Option<EffectRenderer>,
    pub modern_lettering: bool,
    pub pixel_hash_version: raster::PixelHashVersion,
    prefix: String,
    hashes: &'a BTreeMap<String, String>,
}

impl ArchivedPage<'_> {
    pub fn verify_files(&self, page: &PageInput, target: Option<&Directory>) -> Result<()> {
        let layers = self
            .dir
            .open_dir("layers")?
            .context("Missing archived layers")?;
        let target_layers = target.map(|dir| dir.make_dir("layers")).transpose()?;
        let file =
            |source: &Directory, dest: Option<&Directory>, sub: &str, name: &str| -> Result<()> {
                let path = format!("{}/{sub}{name}", self.prefix);
                let expected = self
                    .hashes
                    .get(&path)
                    .with_context(|| format!("Missing archived digest for {path}"))?;
                let input = source.read(name)?;
                let found = if let Some(dest) = dest {
                    let mut output = dest.create_file(name)?;
                    let digest = raster::copy_hash(input, &mut output)?;
                    output.sync_all()?;
                    digest
                } else {
                    raster::reader_sha(input)?
                };
                ensure!(&found == expected, "Archived bytes differ for {path}");
                Ok(())
            };
        for name in [
            "art.png",
            "clean.png",
            "lettered.png",
            "text-map.json",
            "text-map.csv",
            "text-map.md",
            "manifest.json",
            "index-entry.json",
        ] {
            file(&self.dir, target, "", name)?;
        }
        file(&layers, target_layers.as_ref(), "layers/", "text-mask.png")?;
        for r in &page.regions {
            if r.effect.as_ref().is_some_and(|e| e.occlusion.is_some()) {
                file(
                    &layers,
                    target_layers.as_ref(),
                    "layers/",
                    &format!("{}-occlusion.png", r.id),
                )?;
            }
        }
        if let Some(target_layers) = target_layers {
            target_layers.ensure_attached()?;
        }
        layers.ensure_attached()
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    #[test]
    fn normalizing_editor_defaults_preserves_links_and_unrecognized_fields() -> Result<()> {
        let raw = json!({"title":"Book","pages":[{
            "id":"A","art":"art.png","source_span_ids":["s1"],"beat_ids":["b2"],
            "regions":[{"id":"R","kind":"sfx","x":1,"y":2,"w":16,"h":10,"text":"Bell",
                        "font_face":null,"balloon_shape":null,"font_size":20,"editor":"keep",
                        "effect":{"outline_px":2,"custom":3}}]
        }]});
        let normalized = canonical_input(&raw, &CompositionInput::deserialize(&raw)?)?;
        let page = &normalized["pages"][0];
        let region = &page["regions"][0];
        assert_eq!(page["source_span_ids"], json!(["s1"]));
        assert_eq!(page["beat_ids"], json!(["b2"]));
        assert_eq!(region["editor"], "keep");
        assert_eq!(region["effect"]["custom"], 3);
        assert_eq!(region["effect"]["outline_px"], 2);
        assert_eq!(region["effect"].get("occlusion"), Some(&Value::Null));
        assert_eq!(region.get("speaker"), Some(&Value::Null));
        assert!(region.get("font_face").is_none());
        assert!(region.get("balloon_shape").is_none());
        assert_eq!(region["font_size"], json!(20.0));
        Ok(())
    }
}
