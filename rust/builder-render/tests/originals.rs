use anyhow::{Context, Result};
use builder_render::{
    assemble_page_assets, grayscale_reference_png,
    raster::{Raster, sha},
};
use image::{
    ExtendedColorType, ImageEncoder,
    codecs::{jpeg::JpegEncoder, webp::WebPEncoder},
};
use serde_json::json;
use std::fs;

#[test]
fn source_encodings_are_retained_and_working_pngs_match_native_decode() -> Result<()> {
    let temp = tempfile::tempdir()?;
    let root = temp.path();
    let mut jpeg = Vec::new();
    JpegEncoder::new_with_quality(&mut jpeg, 90).encode(
        &[231, 47, 18, 0, 108, 254],
        2,
        1,
        ExtendedColorType::Rgb8,
    )?;
    let mut webp = Vec::new();
    WebPEncoder::new_lossless(&mut webp).write_image(
        &[231, 47, 18, 0, 0, 108, 254, 129],
        2,
        1,
        ExtendedColorType::Rgba8,
    )?;
    for (format, bytes) in [("jpg", jpeg), ("webp", webp)] {
        let hash = sha(&bytes);
        let name = format!("fixture-{format}.original");
        fs::write(root.join(&name), &bytes)?;
        let input = json!({"plan_id":"fixture","page_id":"p","width":2,"height":1,"fit":"exact","parts":[{"job_id":"j","request_sha256":hash,"path":name,"sha256":hash,"rect":[0,0,2,1],"panel_ids":["p.1"]}]});
        let assembled = assemble_page_assets(root, &input)?;
        let part = &assembled["parts"][0];
        assert_eq!(part["original_encoding"], format);
        assert_eq!(
            fs::read(root.join(part["art"].as_str().context("original")?))?,
            bytes
        );
        assert_eq!(part["source_sha256"], hash);
        let working = root.join(part["working_png"].as_str().context("working PNG")?);
        let image = Raster::load(&working)?;
        let native = image::load_from_memory(&bytes)?;
        assert_eq!(image.info.width, 2);
        assert_eq!(image.info.height, 1);
        assert_eq!(image.pixels, native.as_bytes());
        assert_eq!(part["working_sha256"], sha(&fs::read(working)?));
        assert_eq!(image.has_alpha(), format == "webp");
        if format == "webp" {
            assert_eq!(image.pixels[3], 0);
            assert_eq!(image.pixels[7], 129);
            let paper = Raster::load(&root.join(assembled["art"].as_str().context("paper")?))?;
            assert_eq!(paper.pixels[0], 255);
        }
    }
    Ok(())
}

#[test]
fn reference_luma_preserves_16bit_hidden_color_and_straight_alpha() -> Result<()> {
    let mut source = Vec::new();
    let mut enc = png::Encoder::new(&mut source, 2, 1);
    enc.set_color(png::ColorType::Rgba);
    enc.set_depth(png::BitDepth::Sixteen);
    let values = [65535u16, 0, 0, 0, 0, 65535, 0, 0x1234];
    let samples: Vec<_> = values.into_iter().flat_map(u16::to_be_bytes).collect();
    let mut writer = enc.write_header()?;
    writer.write_image_data(&samples)?;
    writer.finish()?;
    let before = sha(&source);
    let gray = grayscale_reference_png(&source)?;
    assert_eq!(sha(&source), before);
    let temp = tempfile::tempdir()?;
    let path = temp.path().join("derived.png");
    fs::write(&path, &gray)?;
    let plane = Raster::load(&path)?;
    assert_eq!(plane.info.color_type, png::ColorType::GrayscaleAlpha);
    assert_eq!(plane.info.bit_depth, png::BitDepth::Sixteen);
    assert_eq!((plane.info.width, plane.info.height), (2, 1));
    assert_eq!(plane.sample(0), (65535 * 299 + 500) / 1000);
    assert_eq!(plane.sample(2), 0);
    assert_eq!(plane.sample(4), (65535 * 587 + 500) / 1000);
    assert_eq!(plane.sample(6), 0x1234);
    assert!(grayscale_reference_png(&gray).is_err());
    Ok(())
}
