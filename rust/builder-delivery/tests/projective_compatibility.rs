mod support;
use anyhow::{Context, Result};
use builder_delivery::{
    PublicationApproval, bundle, publication_status, require_publication_approval, verify,
};
use builder_render::{FontFace, compose, raster::sha};
use serde_json::Value;
use std::{fs, io::Cursor, path::Path};

fn read(path: &Path) -> Result<Value> {
    Ok(serde_json::from_slice(&fs::read(path)?)?)
}

// Some JSON editors leave optional fields out when they write a file.
fn omit_empty_settings(input: &mut Value) {
    for page in input["pages"].as_array_mut().unwrap() {
        for region in page["regions"].as_array_mut().unwrap() {
            let fields = region.as_object_mut().unwrap();
            fields.retain(|_, value| !value.is_null());
            if let Some(Value::Object(effect)) = fields.get_mut("effect") {
                effect.retain(|_, value| !value.is_null());
                if effect.get("outline_px").and_then(Value::as_u64) == Some(0) {
                    effect.remove("outline_px");
                }
            }
        }
    }
}

fn check_archives(
    root: &Path,
    original: &[u8],
    approval: &PublicationApproval,
    case: &str,
) -> Result<()> {
    let zip = root.join("editing.zip");
    let extracted = root.join("extracted");
    bundle(approval, &zip, "editable")?;
    zip::ZipArchive::new(fs::File::open(&zip)?)?.extract(&extracted)?;
    let composition = extracted.join("composition.json");
    for variant in ["new-export", "previous-export"] {
        if variant == "previous-export" {
            // Actual index and composition emitted by the original native producer.
            fs::copy(
                root.join("previous-bundle.json"),
                extracted.join("bundle.json"),
            )?;
            fs::copy(root.join("previous-composition.json"), &composition)?;
        }
        let output = root.join(variant);
        assert!(!output.exists());
        compose(&composition, &output)?;
        assert_eq!(
            fs::read(output.join("book.json"))?,
            original,
            "{case}/{variant}"
        );
        assert_eq!(verify(&output)?["book_sha256"], sha(original));
        assert_eq!(publication_status(root, &output)?["status"], "needs_review");
        let bytes = fs::read(&composition)?;
        let mut equivalent: Value = serde_json::from_slice(&bytes)?;
        equivalent["pages"][0]["safe_cuts_y"] = Value::Array(Vec::new());
        if case == "raw-horizon" {
            assert_eq!(
                equivalent["pages"][0]["regions"][0]["font_size"].as_f64(),
                Some(20.0)
            );
            equivalent["pages"][0]["regions"][0]["font_size"] = Value::from(20);
        }
        fs::write(&composition, serde_json::to_vec(&equivalent)?)?;
        let normalized = root.join(format!("{variant}-equivalent"));
        compose(&composition, &normalized)?;
        assert_eq!(
            read(&normalized.join("book.json"))?["pages"],
            read(&output.join("book.json"))?["pages"]
        );
        verify(&normalized)?;
        omit_empty_settings(&mut equivalent);
        fs::write(&composition, serde_json::to_vec(&equivalent)?)?;
        let compact = root.join(format!("{variant}-compact"));
        compose(&composition, &compact)?;
        assert_eq!(
            fs::read(compact.join("book.json"))?,
            original,
            "{case}/{variant}"
        );
        verify(&compact)?;
        fs::write(&composition, bytes)?;
    }
    if case.ends_with("overlap") {
        let shared = root.parent().context("Missing test root")?.join("same-id");
        if case == "raw-overlap" {
            compose(&composition, &shared)?;
        } else {
            let raw = fs::read(shared.join("book.json"))?;
            assert_ne!(raw, original);
            assert!(compose(&composition, &shared).is_err());
            assert_eq!(fs::read(shared.join("book.json"))?, raw);
        }
    }
    if case == "norm-overlap" {
        let mut invalid = read(&composition)?;
        invalid["pages"][0]["regions"][0]["id"] = Value::from("invalid name");
        fs::write(&composition, serde_json::to_vec_pretty(&invalid)?)?;
        let output = root.join("invalid-name");
        let error = compose(&composition, &output).unwrap_err();
        assert!(format!("{error:#}").contains("Invalid or duplicate region id"));
        assert!(!output.exists());
        fs::copy(root.join("previous-composition.json"), &composition)?;
        let mut edited = read(&composition)?;
        omit_empty_settings(&mut edited);
        edited["pages"][0]["regions"][0]["text"] = Value::from("New line");
        fs::write(&composition, serde_json::to_vec_pretty(&edited)?)?;
        let output = root.join("edited");
        compose(&composition, &output)?;
        let new = read(&output.join("book.json"))?;
        let old: Value = serde_json::from_slice(original)?;
        assert_ne!(new["pages"][0]["revision"], old["pages"][0]["revision"]);
        let map = output.join(
            new["pages"][0]["text_map"]
                .as_str()
                .context("Missing map")?,
        );
        assert_eq!(read(&map)?["effect_renderer"], "normalized-projective-v1");
        verify(&output)?;
        assert_eq!(publication_status(root, &output)?["status"], "needs_review");
    }
    if case == "raw-horizon" {
        let index: Value = serde_json::from_slice(original)?;
        let old_map = index["pages"][0]["text_map"]
            .as_str()
            .context("Missing map")?;
        let path = extracted.join("bundle.json");
        let mut partial = read(&path)?;
        let art = old_map.replace("text-map.json", "art.png");
        assert!(
            partial["asset_sha256"]
                .as_object_mut()
                .context("Missing digests")?
                .remove(&art)
                .is_some()
        );
        fs::write(&path, serde_json::to_vec(&partial)?)?;
        let output = root.join("partial");
        assert!(compose(&composition, &output).is_err());
        assert!(!output.join("book.json").exists());
        fs::copy(root.join("previous-bundle.json"), &path)?;
        let manifest = extracted.join(old_map).with_file_name("manifest.json");
        let mut m = read(&manifest)?;
        m["changed_pixels"] = Value::from(1);
        let bytes = serde_json::to_vec(&m)?;
        fs::write(&manifest, &bytes)?;
        // Rehash the invalid record in the packet. Its rendered proof still fails.
        let mut packet = read(&path)?;
        let key = old_map.replace("text-map.json", "manifest.json");
        packet["asset_sha256"][key] = Value::from(sha(&bytes));
        fs::write(path, serde_json::to_vec(&packet)?)?;
        let output = root.join("corrupt");
        assert!(compose(&composition, &output).is_err());
        assert!(!output.join("book.json").exists());
    }
    Ok(())
}

#[test]
fn original_and_normalized_unmarked_books_retain_their_exact_editions() -> Result<()> {
    let dir = tempfile::tempdir()?;
    // Generated by the public raw and unversioned normalized executables respectively.
    let bytes = include_bytes!("fixtures/projective-replay.zip");
    zip::ZipArchive::new(Cursor::new(bytes.as_slice()))?.extract(dir.path())?;
    for case in ["raw-horizon", "norm-sign", "raw-overlap", "norm-overlap"] {
        let root = dir.path().join(case);
        let book = root.join("book");
        let index = book.join("book.json");
        let original = fs::read(&index)?;
        for face in [FontFace::BarlowSemibold, FontFace::BarlowSemiboldItalic] {
            let bytes = face.bytes();
            fs::write(
                book.join("assets/fonts")
                    .join(format!("{}.ttf", sha(bytes))),
                bytes,
            )?;
        }
        let proof = verify(&book)?;
        assert_eq!(proof["book_sha256"], sha(&original), "{case}");
        let approved = require_publication_approval(&root, &book)?;
        let mut visited = Vec::new();
        approved.visit_omitted_text(0, |id, _, raster, origin| {
            visited.push(id.to_owned());
            if id == "line" && case.ends_with("overlap") {
                assert_eq!(origin, [0, 0]);
                assert_eq!(
                    sha(&raster.pixels),
                    fs::read_to_string(root.join("omitted-line.sha256"))?,
                    "{case}"
                );
            }
            Ok(())
        })?;
        assert!(!visited.is_empty());
        if case.ends_with("overlap") {
            assert_eq!(
                visited.iter().filter(|id| id.as_str() == "line").count(),
                1,
                "{case}: {visited:?}"
            );
        }
        check_archives(&root, &original, &approved, case)?;
        drop(approved);
        compose(&root.join("plan.json"), &book)?;
        assert_eq!(fs::read(&index)?, original, "{case}");
        assert_eq!(publication_status(&root, &book)?["status"], "approved");

        let fresh = root.join("fresh");
        let result = compose(&root.join("plan.json"), &fresh);
        if case == "raw-horizon" {
            assert!(result.is_err());
            continue;
        }
        result?;
        let new = read(&fresh.join("book.json"))?;
        let old = read(&index)?;
        let page = &new["pages"][0];
        assert_ne!(page["revision"], old["pages"][0]["revision"]);
        let map = read(&fresh.join(page["text_map"].as_str().context("Missing map")?))?;
        assert_eq!(map["effect_renderer"], "normalized-projective-v1");
        verify(&fresh)?;
        if case == "raw-overlap" {
            let map = book.join(
                old["pages"][0]["text_map"]
                    .as_str()
                    .context("Missing historical map")?,
            );
            let manifest = map.with_file_name("manifest.json");
            let mut record = read(&manifest)?;
            record["changed_pixels"] = Value::from(0);
            fs::write(&manifest, serde_json::to_vec_pretty(&record)?)?;
            assert!(verify(&book).is_err());
            assert!(require_publication_approval(&root, &book).is_err());
            assert!(compose(&root.join("plan.json"), &book).is_err());
            assert_eq!(fs::read(&index)?, original);
        }
    }
    Ok(())
}

#[test]
fn renaming_a_legacy_book_does_not_reproject_unedited_lettering() -> Result<()> {
    let tmp = tempfile::tempdir()?;
    let archive = include_bytes!("fixtures/projective-replay.zip");
    zip::ZipArchive::new(Cursor::new(archive.as_slice()))?.extract(tmp.path())?;
    for name in ["raw-horizon", "raw-overlap", "norm-sign", "norm-overlap"] {
        let root = tmp.path().join(name);
        let book = root.join("book");
        for face in [FontFace::BarlowSemibold, FontFace::BarlowSemiboldItalic] {
            let font = face.bytes();
            fs::write(
                book.join("assets/fonts").join(format!("{}.ttf", sha(font))),
                font,
            )?;
        }
        let file = book.join("book.json");
        let mut old = read(&file)?;
        old.as_object_mut().unwrap().remove("composition");
        fs::write(&file, serde_json::to_vec(&old)?)?;
        let approval = support::approve(&root, &book)?;
        let zip = root.join("old.zip");
        bundle(&approval, &zip, "editable")?;
        let packet = root.join("packet");
        zip::ZipArchive::new(fs::File::open(zip)?)?.extract(&packet)?;
        let input = packet.join("composition.json");
        let mut plan = read(&input)?;
        fs::write(&input, serde_json::to_vec(&plan)?)?;
        let formatted = root.join("formatted");
        compose(&input, &formatted)?;
        assert_eq!(
            fs::read(formatted.join("book.json"))?,
            fs::read(file)?,
            "{name}"
        );
        plan["title"] = Value::from("A new title");
        plan["pages"][0]["safe_cuts_y"] = Value::Array(Vec::new());
        omit_empty_settings(&mut plan);
        fs::write(&input, serde_json::to_vec(&plan)?)?;
        let edited = root.join("retitled");
        compose(&input, &edited)?;
        verify(&edited)?;
        let new = read(&edited.join("book.json"))?;
        assert_eq!(new["title"], plan["title"]);
        assert_eq!(new["pages"], old["pages"], "{name}");
        assert_eq!(
            publication_status(&root, &edited)?["status"],
            "needs_review"
        );
    }
    Ok(())
}

#[test]
fn font_maintenance_contract() -> Result<()> {
    // Capture the shaping inputs and positions that future engine trials must
    // preserve or replay through a versioned legacy path.
    let mut signatures = Vec::new();
    for face in [
        FontFace::BarlowSemibold,
        FontFace::BarlowSemiboldItalic,
        FontFace::DejaVuSansRegular,
        FontFace::DejaVuSansBold,
        FontFace::DejaVuSansOblique,
        FontFace::DejaVuSansBoldOblique,
        FontFace::ComicNeueRegular,
        FontFace::ComicNeueBold,
        FontFace::ComicNeueBoldItalic,
        FontFace::BangersRegular,
        FontFace::KalamBold,
    ] {
        let font = harfrust::Font::new(face.bytes(), 0).context("Missing shaping data")?;
        let shaper = harfrust::ShaperFont::new(&font);
        for text in [
            "AV office",
            "Cafe\u{0301} - 123",
            "\u{0633}\u{0644}\u{0627}\u{0645}",
        ] {
            let mut input = harfrust::Buffer::new();
            input.push_str(text);
            input.guess_segment_properties();
            harfrust::shape(&shaper, &mut input, harfrust::ShapeOptions::default())
                .context("Shape maintenance fixture")?;
            let glyphs: Vec<_> = input
                .glyph_infos()
                .iter()
                .zip(input.glyph_positions())
                .map(|(glyph, position)| {
                    (
                        glyph.glyph_id,
                        glyph.cluster,
                        position.x_advance,
                        position.y_advance,
                        position.x_offset,
                        position.y_offset,
                    )
                })
                .collect();
            assert!(!glyphs.is_empty());
            signatures.push((
                face,
                sha(face.bytes()),
                text,
                i32::from(font.units_per_em()),
                glyphs,
            ));
        }
    }
    let fingerprint = sha(&serde_json::to_vec(&signatures)?);
    assert_eq!(
        fingerprint,
        "71b2a16043e4b2823b07082bdf21696051b2be1de47a0623844109099ee4f4ac"
    );
    // The historical archive binds line placement, masks, image bytes and
    // approved book digests to the currently shipped fonts. The separate
    // roundtrip test exercises editing and reconstruction of these same books.
    let dir = tempfile::tempdir()?;
    let bytes = include_bytes!("fixtures/projective-replay.zip");
    zip::ZipArchive::new(Cursor::new(bytes.as_slice()))?.extract(dir.path())?;
    for case in ["raw-horizon", "norm-sign", "raw-overlap", "norm-overlap"] {
        let root = dir.path().join(case);
        let book = root.join("book");
        for face in [FontFace::BarlowSemibold, FontFace::BarlowSemiboldItalic] {
            let bytes = face.bytes();
            fs::write(
                book.join("assets/fonts")
                    .join(format!("{}.ttf", sha(bytes))),
                bytes,
            )?;
        }
        let original = fs::read(book.join("book.json"))?;
        assert_eq!(verify(&book)?["book_sha256"], sha(&original), "{case}");
        require_publication_approval(&root, &book)?;
    }
    Ok(())
}
