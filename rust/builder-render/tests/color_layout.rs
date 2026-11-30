use anyhow::Result;
use builder_render::{
    assemble_page_assets, prepare_layout,
    raster::{Raster, file_sha},
};
use png::{BitDepth, ColorType, Info, SrgbRenderingIntent};
use serde_json::{Value, json};
use std::{fs, path::Path};

fn fixture(root: &Path, name: &str, info: Info<'static>, pixels: &[u8]) -> Result<Value> {
    let path = root.join(name);
    Raster {
        info,
        pixels: pixels.to_vec(),
    }
    .save(&path)?;
    Ok(json!({"id":name,"art":name,"sha256":file_sha(&path)?}))
}

fn rgb_info(width: u32, kind: ColorType, depth: BitDepth) -> Info<'static> {
    let mut info = Info::with_size(width, 1);
    info.color_type = kind;
    info.bit_depth = depth;
    info.srgb = Some(SrgbRenderingIntent::Perceptual);
    info
}

#[test]
fn mixed_layout_preserves_color_precision_flattens_alpha_on_paper_and_keeps_gray_default()
-> Result<()> {
    let directory = tempfile::tempdir()?;
    let root = directory.path();
    let rgba = fixture(
        root,
        "rgba.png",
        rgb_info(2, ColorType::Rgba, BitDepth::Eight),
        &[230, 10, 20, 255, 255, 0, 66, 128],
    )?;
    let rgb = fixture(
        root,
        "rgb.png",
        rgb_info(1, ColorType::Rgb, BitDepth::Sixteen),
        &[0x13, 0xaf, 0x04, 0x01, 0x72, 0x8a],
    )?;
    let gray = fixture(root, "gray.png", Info::with_size(1, 1), &[91])?;
    let plan = json!({"title":"Mixed color","reading_direction":"ltr","background":12,"pages":[
        {"id":"cover","preserve_color":true,"rows":[{"panels":[rgba,rgb,gray]}]},
        {"id":"story","rows":[{"panels":[rgba]}]},
        {"id":"explicit-gray","preserve_color":false,"rows":[{"panels":[rgba]}]}
    ]});
    let path = root.join("plan.json");
    fs::write(&path, serde_json::to_vec(&plan)?)?;
    let out = root.join("layout");
    let result = prepare_layout(&path, &out)?;
    let manifest: Value = serde_json::from_slice(&fs::read(out.join("composition.json"))?)?;
    let pages = &manifest["pages"];
    let color = Raster::load(&out.join(pages[0]["art"].as_str().unwrap()))?;
    assert_eq!(color.info.color_type, ColorType::Rgb);
    assert_eq!(color.info.bit_depth, BitDepth::Sixteen);
    assert_eq!(color.info.srgb, Some(SrgbRenderingIntent::Perceptual));
    let blend = |a: u64| (a * 257 * 128 + 12 * 257 * 127 + 127) / 255;
    let channels = [
        230 * 257,
        10 * 257,
        20 * 257,
        blend(255),
        blend(0),
        blend(66),
        0x13af,
        0x0401,
        0x728a,
        91 * 257,
        91 * 257,
        91 * 257,
    ];
    assert_eq!(color.pixels.len(), channels.len() * 2);
    for (i, expected) in channels.into_iter().enumerate() {
        assert_eq!(color.sample(i * 2), expected);
    }
    assert_eq!(pages[1]["art"], pages[2]["art"]);
    let mono = Raster::load(&out.join(pages[1]["art"].as_str().unwrap()))?;
    assert_eq!(mono.info.color_type, ColorType::Grayscale);
    assert_eq!(mono.pixels[0], 77);
    let proof: Value =
        serde_json::from_slice(&fs::read(result["layout_receipt"].as_str().unwrap())?)?;
    assert_eq!(proof["pages"][0]["preserve_color"], true);
    assert!(proof["pages"][1].get("preserve_color").is_none());
    assert_eq!(proof["pages"][0]["panels"][0]["scale"], 1);
    Ok(())
}

#[test]
fn accepted_job_keeps_rgb_icc_and_rejects_conflicting_or_untagged_color_neighbors() -> Result<()> {
    let directory = tempfile::tempdir()?;
    let root = directory.path();
    let profile = include_bytes!("../../builder-export/assets/sRGB-v4.icc");
    let mut tagged = rgb_info(1, ColorType::Rgb, BitDepth::Eight);
    tagged.srgb = None;
    tagged.icc_profile = Some(profile.as_slice().into());
    let a = fixture(root, "first.png", tagged.clone(), &[5, 90, 201])?;
    let b = fixture(root, "second.png", tagged, &[250, 33, 66])?;
    let part = |sample: &Value, x: u32| json!({"job_id":sample["id"],"request_sha256":sample["sha256"],"path":sample["art"],"sha256":sample["sha256"],"rect":[x,0,1,1],"panel_ids":[sample["id"]]});
    let mut args = json!({"plan_id":"book","page_id":"cover","width":2,"height":1,"fit":"exact","preserve_color":true,"parts":[part(&a,0),part(&b,1)]});
    let result = assemble_page_assets(root, &args)?;
    let plate = Raster::load(&root.join(result["art"].as_str().unwrap()))?;
    assert_eq!(plate.pixels, [5, 90, 201, 250, 33, 66]);
    assert_eq!(plate.info.icc_profile.as_deref(), Some(profile.as_slice()));
    assert_eq!(result["preserve_color"], true);
    assert_eq!(
        file_sha(&root.join("first.png"))?,
        a["sha256"].as_str().unwrap()
    );
    let srgb = rgb_info(1, ColorType::Rgb, BitDepth::Eight);
    let mut untagged = srgb.clone();
    untagged.srgb = None;
    for (name, info) in [("srgb.png", srgb), ("untagged.png", untagged)] {
        let different = fixture(root, name, info, &[4, 5, 6])?;
        args["parts"][1] = part(&different, 1);
        assert!(
            assemble_page_assets(root, &args)
                .unwrap_err()
                .to_string()
                .contains("color descriptions disagree")
        );
    }
    Ok(())
}

#[test]
fn actual_gamma_and_primaries_survive_rgb_assembly_and_png_roundtrip() -> Result<()> {
    let directory = tempfile::tempdir()?;
    let root = directory.path();
    let mut tagged = rgb_info(1, ColorType::Rgba, BitDepth::Eight);
    tagged.srgb = None;
    let gamma = png::ScaledFloat::from_scaled(51000);
    let primaries =
        png::SourceChromaticities::new((0.31, 0.33), (0.64, 0.34), (0.28, 0.59), (0.13, 0.08));
    tagged.source_gamma = Some(gamma);
    tagged.source_chromaticities = Some(primaries);
    let image = fixture(root, "gamma.png", tagged, &[12, 34, 56, 255])?;
    let args = json!({"plan_id":"book","page_id":"cover","width":1,"height":1,"fit":"exact","preserve_color":true,"parts":[{"job_id":"ink","request_sha256":image["sha256"],"path":image["art"],"sha256":image["sha256"],"rect":[0,0,1,1],"panel_ids":["ink"]}]});
    let result = assemble_page_assets(root, &args)?;
    for (name, path) in [
        ("rgba-copy.png", root.join("gamma.png")),
        ("rgb-copy.png", root.join(result["art"].as_str().unwrap())),
    ] {
        let source = Raster::load(&path)?;
        assert_eq!(source.info.gama_chunk, Some(gamma));
        assert_eq!(source.info.chrm_chunk, Some(primaries));
        let out = root.join(name);
        source.save(&out)?;
        let copy = Raster::load(&out)?;
        assert_eq!(copy.info.gama_chunk, Some(gamma));
        assert_eq!(copy.info.chrm_chunk, Some(primaries));
        assert_eq!(copy.pixels, source.pixels);
    }
    Ok(())
}
