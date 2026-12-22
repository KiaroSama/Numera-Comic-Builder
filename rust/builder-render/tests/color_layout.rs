use anyhow::Result;
use builder_render::{
    assemble_page_assets, prepare_layout,
    raster::{PixelHashVersion, Raster, file_sha},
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
    // The half-transparent red sample is flattened onto white, not background 12.
    assert_eq!(mono.pixels[1], 169);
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

#[test]
fn grayscale_reference_retains_source_transfer_gamma() -> Result<()> {
    let directory = tempfile::tempdir()?;
    let root = directory.path();
    let mut info = rgb_info(1, ColorType::Rgba, BitDepth::Eight);
    info.srgb = None;
    let gamma = png::ScaledFloat::from_scaled(51000);
    info.source_gamma = Some(gamma);
    fixture(root, "source.png", info, &[120, 120, 120, 0])?;
    let original = fs::read(root.join("source.png"))?;
    let gray = builder_render::grayscale_reference_png(&original)?;
    let decoded = Raster::read_png(std::io::Cursor::new(gray))?;
    assert_eq!(decoded.info.color_type, ColorType::GrayscaleAlpha);
    assert_eq!(decoded.pixels, [120, 0]);
    assert_eq!(decoded.info.gama_chunk, Some(gamma));
    Ok(())
}

#[test]
fn color_aware_direct_grayscale_composition_preserves_color_interpretation() -> Result<()> {
    let gamma = png::ScaledFloat::from_scaled(51000);
    let primaries =
        png::SourceChromaticities::new((0.31, 0.33), (0.64, 0.34), (0.28, 0.59), (0.13, 0.08));
    for color_type in [ColorType::Grayscale, ColorType::GrayscaleAlpha] {
        let directory = tempfile::tempdir()?;
        let root = directory.path();
        let mut info = Info::with_size(120, 80);
        info.color_type = color_type;
        info.source_gamma = Some(gamma);
        info.source_chromaticities = Some(primaries);
        let mut samples = if color_type == ColorType::GrayscaleAlpha {
            [210, 255].repeat(120 * 80)
        } else {
            vec![210; 120 * 80]
        };
        if color_type == ColorType::GrayscaleAlpha {
            samples[1] = 0; // Retain invisible color and straight alpha outside the text.
        }
        fixture(root, "art.png", info, &samples)?;
        let plan = root.join("composition.json");
        fs::write(
            &plan,
            serde_json::to_vec(&json!({"title":"Gray test","pages":[{
                "id":"p1","art":"art.png","regions":[{
                    "id":"s1","kind":"sfx","text":"INK","x":10,"y":12,"w":98,"h":48,
                    "font_size":20
                }]
            }]}))?,
        )?;
        let output = root.join("book");
        builder_render::compose(&plan, &output)?;
        let original_index = fs::read(output.join("book.json"))?;
        let index: Value = serde_json::from_slice(&original_index)?;
        let clean_path = output.join(index["pages"][0]["clean"].as_str().unwrap());
        let lettered_path = output.join(index["pages"][0]["lettered"].as_str().unwrap());
        let art = Raster::load(&clean_path.with_file_name("art.png"))?;
        let clean = Raster::load(&clean_path)?;
        let lettered = Raster::load(&lettered_path)?;
        for edition in [&art, &clean, &lettered] {
            assert_eq!(edition.info.gama_chunk, Some(gamma));
            assert_eq!(edition.info.chrm_chunk, Some(primaries));
            assert_eq!(edition.info.color_type, color_type);
            assert_eq!(edition.info.bit_depth, BitDepth::Eight);
        }
        assert_eq!(art.pixels, clean.pixels);
        assert_ne!(clean.pixels, lettered.pixels);
        if color_type == ColorType::GrayscaleAlpha {
            for (a, b) in clean
                .pixels
                .as_chunks::<2>()
                .0
                .iter()
                .zip(lettered.pixels.as_chunks::<2>().0)
            {
                assert_eq!(a[1], b[1]);
            }
            assert_eq!(&lettered.pixels[..2], &[210, 0]);
        }
        let map_path = output.join(index["pages"][0]["text_map"].as_str().unwrap());
        let map_bytes = fs::read(&map_path)?;
        let map: Value = serde_json::from_slice(&map_bytes)?;
        assert_eq!(map["pixel_hash_version"], 2);
        assert_eq!(
            map["clean_pixel_sha256"],
            clean.pixel_sha_for(PixelHashVersion::ColorAware)?
        );
        assert_eq!(
            map["lettered_pixel_sha256"],
            lettered.pixel_sha_for(PixelHashVersion::ColorAware)?
        );
        let typed: builder_render::text_map::Map = serde_json::from_value(map.clone())?;
        assert_eq!(typed.pixel_hash_version, PixelHashVersion::ColorAware);
        let mut unmarked = map.clone();
        unmarked
            .as_object_mut()
            .unwrap()
            .remove("pixel_hash_version");
        let legacy: builder_render::text_map::Map = serde_json::from_value(unmarked.clone())?;
        assert_eq!(legacy.pixel_hash_version, PixelHashVersion::Legacy);
        fs::write(&map_path, serde_json::to_vec(&unmarked)?)?;
        assert!(builder_render::compose(&plan, &output).is_err());
        assert_eq!(fs::read(output.join("book.json"))?, original_index);
        for invalid in [
            json!(0),
            json!(1),
            json!(3),
            json!(null),
            json!("2"),
            json!(2.0),
        ] {
            let mut broken = map.clone();
            broken["pixel_hash_version"] = invalid;
            assert!(
                serde_json::from_value::<builder_render::text_map::Map>(broken.clone()).is_err()
            );
            fs::write(&map_path, serde_json::to_vec(&broken)?)?;
            assert!(builder_render::compose(&plan, &output).is_err());
            assert_eq!(fs::read(output.join("book.json"))?, original_index);
        }
        fs::write(&map_path, &map_bytes)?;
        builder_render::compose(&plan, &output)?;
        assert_eq!(fs::read(output.join("book.json"))?, original_index);
    }
    Ok(())
}

#[test]
fn color_aware_hash_binds_profiles_and_normalizes_standard_srgb_fallbacks() -> Result<()> {
    let temp = tempfile::tempdir()?;
    let root = temp.path();
    let mut info = rgb_info(1, ColorType::Rgb, BitDepth::Eight);
    let samples = vec![12, 34, 56];
    let load = |name: &str, info: Info<'static>| -> Result<Raster> {
        fixture(root, name, info, &samples)?;
        Raster::load(&root.join(name))
    };
    let srgb = load("srgb.png", info.clone())?;
    info.source_gamma = info.gamma();
    info.source_chromaticities = info.chromaticities();
    let srgb_fallback = load("srgb-fallback.png", info.clone())?;
    let version = PixelHashVersion::ColorAware;
    assert!(srgb.info.gama_chunk.is_none());
    assert!(srgb_fallback.info.gama_chunk.is_some());
    assert_eq!(
        srgb.pixel_sha_for(version)?,
        srgb_fallback.pixel_sha_for(version)?
    );
    let mut conflict = srgb_fallback;
    conflict.info.gama_chunk = Some(png::ScaledFloat::from_scaled(51000));
    assert!(conflict.pixel_sha_for(version).is_err());
    info.srgb = None;
    info.source_gamma = Some(png::ScaledFloat::from_scaled(51000));
    let custom = load("custom.png", info.clone())?;
    info.source_gamma = Some(png::ScaledFloat::from_scaled(50000));
    let other_gamma = load("gamma.png", info.clone())?;
    assert_eq!(custom.pixels, other_gamma.pixels);
    assert_eq!(custom.pixel_sha(), other_gamma.pixel_sha());
    assert_ne!(
        custom.pixel_sha_for(version)?,
        other_gamma.pixel_sha_for(version)?
    );
    info.source_gamma = Some(png::ScaledFloat::from_scaled(51000));
    info.source_chromaticities = Some(png::SourceChromaticities::new(
        (0.31, 0.33),
        (0.64, 0.34),
        (0.28, 0.59),
        (0.13, 0.08),
    ));
    let other_primaries = load("primaries.png", info.clone())?;
    assert_eq!(custom.pixel_sha(), other_primaries.pixel_sha());
    assert_ne!(
        custom.pixel_sha_for(version)?,
        other_primaries.pixel_sha_for(version)?
    );
    info.icc_profile = Some(
        include_bytes!("../../builder-export/assets/sRGB-v4.icc")
            .as_slice()
            .into(),
    );
    let with_icc = load("icc.png", info)?;
    assert_ne!(
        other_primaries.pixel_sha_for(version)?,
        with_icc.pixel_sha_for(version)?
    );
    Ok(())
}

#[test]
fn alpha_paper_contract() -> Result<()> {
    let temp = tempfile::tempdir()?;
    let root = temp.path();
    let rgba = fixture(
        root,
        "alpha.png",
        rgb_info(3, ColorType::Rgba, BitDepth::Eight),
        &[250, 10, 50, 0, 255, 0, 0, 128, 255, 0, 0, 255],
    )?;
    let mut gray16 = Info::with_size(1, 1);
    gray16.bit_depth = BitDepth::Sixteen;
    let gray = fixture(root, "gray16.png", gray16, &[0x33, 0x77])?;
    let path = root.join("plan.json");
    for background in [12, 255] {
        let layout = root.join(format!("layout-{background}"));
        let plan = json!({"title":"Alpha","background":background,"reading_direction":"ltr","pages":[
            {"id":"rgb","preserve_color":true,"rows":[{"panels":[rgba,gray]}]},
            {"id":"mono","rows":[{"panels":[rgba,gray]}]}
        ]});
        fs::write(&path, serde_json::to_vec(&plan)?)?;
        prepare_layout(&path, &layout)?;
        let manifest: Value = serde_json::from_slice(&fs::read(layout.join("composition.json"))?)?;
        let rgb = Raster::load(&layout.join(manifest["pages"][0]["art"].as_str().unwrap()))?;
        let mono = Raster::load(&layout.join(manifest["pages"][1]["art"].as_str().unwrap()))?;
        assert_eq!(rgb.info.bit_depth, BitDepth::Sixteen);
        assert_eq!(mono.info.bit_depth, BitDepth::Sixteen);
        for i in 0..3 {
            assert_eq!(rgb.sample(i * 2), background * 257);
        }
        assert_eq!(
            rgb.sample(6),
            (65535 * 128 + background * 257 * 127 + 127) / 255
        );
        assert_eq!(rgb.sample(12), 65535);
        assert_eq!(mono.sample(0), 65535);
        assert_eq!(mono.sample(2), 165 * 257);
        assert_eq!(mono.sample(4), 76 * 257);
    }
    Ok(())
}

#[test]
fn color_metadata_contract() -> Result<()> {
    let temp = tempfile::tempdir()?;
    let root = temp.path();
    let mut base = rgb_info(1, ColorType::Rgb, BitDepth::Eight);
    base.srgb = None;
    let data = vec![15, 33, 90];
    let raster = Raster {
        info: base.clone(),
        pixels: data.clone(),
    };
    let digest = raster.pixel_sha();
    let mut tagged = base.clone();
    tagged.coding_independent_code_points = Some(png::CodingIndependentCodePoints {
        color_primaries: 1,
        transfer_function: 13,
        matrix_coefficients: 0,
        is_video_full_range_image: true,
    });
    assert_eq!(
        Raster {
            info: tagged,
            pixels: data.clone()
        }
        .pixel_sha(),
        digest
    );
    // The PNG encoder doesn't serialize these newer metadata fields from Info.
    // Write the actual chunk, then prove the decoder sees it before testing policy.
    let png_path = root.join("cicp.png");
    let mut encoder = png::Encoder::new(fs::File::create(&png_path)?, 1, 1);
    encoder.set_color(ColorType::Rgb);
    let mut writer = encoder.write_header()?;
    writer.write_chunk(png::chunk::cICP, &[1, 13, 0, 1])?;
    writer.write_image_data(&data)?;
    writer.finish()?;
    assert!(builder_render::raster::requires_color_normalization(
        &Raster::load(&png_path)?.info
    ));
    let panel = json!({"id":"cicp","art":"cicp.png","sha256":file_sha(&png_path)?});
    let path = root.join("plan.json");
    fs::write(
        &path,
        serde_json::to_vec(&json!({"title":"CICP","pages":[
            {"id":"rgb","preserve_color":true,"rows":[{"panels":[panel]}]}
        ]}))?,
    )?;
    assert!(prepare_layout(&path, &root.join("layout")).is_err());
    let direct = root.join("direct.json");
    fs::write(
        &direct,
        serde_json::to_vec(&json!({"title":"Direct","pages":[
            {"id":"rgb","art":"cicp.png"}
        ]}))?,
    )?;
    let book = root.join("book");
    let error = builder_render::compose(&direct, &book).unwrap_err();
    assert!(format!("{error:#}").contains("normalization"));
    assert!(!book.join("book.json").exists());

    let mut mastering = base.clone();
    mastering.mastering_display_color_volume = Some(png::MasteringDisplayColorVolume {
        chromaticities: png::SourceChromaticities::new(
            (0.3127, 0.3290),
            (0.64, 0.33),
            (0.30, 0.60),
            (0.15, 0.06),
        ),
        max_luminance: 10_000_000,
        min_luminance: 500,
    });
    let mut light_level = base.clone();
    light_level.content_light_level = Some(png::ContentLightLevelInfo {
        max_content_light_level: 10_000_000,
        max_frame_average_light_level: 1_000_000,
    });
    for info in [mastering, light_level] {
        assert!(builder_render::raster::requires_color_normalization(&info));
        assert_eq!(
            Raster {
                info,
                pixels: data.clone()
            }
            .pixel_sha(),
            digest
        );
    }

    base.icc_profile = Some(
        include_bytes!("../../builder-export/assets/sRGB-v4.icc")
            .as_slice()
            .into(),
    );
    assert_ne!(
        Raster {
            info: base,
            pixels: data
        }
        .pixel_sha(),
        digest
    );
    Ok(())
}
