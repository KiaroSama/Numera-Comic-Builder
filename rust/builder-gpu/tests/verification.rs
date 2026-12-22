use anyhow::Result;
use builder_gpu::{check_page, doctor};
use png::{BitDepth, ColorType};
use std::{fs::File, path::Path};
use tempfile::tempdir;

fn png(
    path: &Path,
    width: u32,
    height: u32,
    color: ColorType,
    depth: BitDepth,
    bytes: &[u8],
) -> Result<()> {
    let mut enc = png::Encoder::new(File::create(path)?, width, height);
    enc.set_color(color);
    enc.set_depth(depth);
    let mut w = enc.write_header()?;
    w.write_image_data(bytes)?;
    w.finish()?;
    Ok(())
}

#[test]
fn cross_tile_violation_reports_coordinates_and_invisible_16_bit_samples() -> Result<()> {
    let dir = tempdir()?;
    let a = dir.path().join("clean.png");
    let b = dir.path().join("lettered.png");
    let m = dir.path().join("support.png");
    let (w, h) = (8193, 2);
    let n = w as usize * h as usize;
    let clean = vec![0u8; n * 8];
    let mut letters = clean.clone();
    let mut mask = vec![0u8; n];
    // Two 16-bit RGB changes with alpha still zero. One is outside coverage, in another tile.
    letters[1] = 1;
    mask[0] = 1;
    letters[(n - 1) * 8 + 5] = 1;
    png(&a, w, h, ColorType::Rgba, BitDepth::Sixteen, &clean)?;
    png(&b, w, h, ColorType::Rgba, BitDepth::Sixteen, &letters)?;
    png(&m, w, h, ColorType::Grayscale, BitDepth::Eight, &mask)?;
    let v = check_page(&a, &b, &m, "cpu")?;
    assert_eq!(v["valid"], false);
    assert_eq!(v["changed_pixels"], 2);
    assert_eq!(v["mask_pixels"], 1);
    assert_eq!(v["unmasked_changed_pixels"], 1);
    assert_eq!(
        v["first_unmasked_change"],
        serde_json::json!({"x":8192,"y":1})
    );
    assert_eq!(v["cpu_tiles"], 2);
    assert_eq!(v["gpu_tiles"], 0);
    assert!(v["fallback_reason"].is_null());
    Ok(())
}

#[test]
fn coverage_is_an_implication_and_shape_and_sample_type_are_checked() -> Result<()> {
    let dir = tempdir()?;
    let a = dir.path().join("clean.png");
    let b = dir.path().join("lettered.png");
    let m = dir.path().join("mask.png");
    png(&a, 2, 1, ColorType::Grayscale, BitDepth::Eight, &[10, 20])?;
    png(&b, 2, 1, ColorType::Grayscale, BitDepth::Eight, &[10, 21])?;
    png(
        &m,
        2,
        1,
        ColorType::Grayscale,
        BitDepth::Sixteen,
        &[0, 1, 0, 1],
    )?;
    let v = check_page(&a, &b, &m, "cpu")?;
    assert_eq!(v["valid"], true);
    assert_eq!(v["mask_pixels"], 2);
    assert_eq!(v["changed_pixels"], 1);
    assert!(v["first_unmasked_change"].is_null());
    assert!(check_page(&a, &b, &m, "cuda").is_err());
    png(&m, 1, 2, ColorType::Grayscale, BitDepth::Eight, &[1, 1])?;
    assert!(check_page(&a, &b, &m, "cpu").is_err());
    png(&m, 2, 1, ColorType::Grayscale, BitDepth::Eight, &[1, 1])?;
    png(
        &b,
        2,
        1,
        ColorType::Grayscale,
        BitDepth::Sixteen,
        &[0, 10, 0, 21],
    )?;
    assert!(check_page(&a, &b, &m, "cpu").is_err());
    Ok(())
}

#[test]
fn page_comparison_rejects_different_gamma_and_chromaticities() -> Result<()> {
    let dir = tempdir()?;
    let a = dir.path().join("clean.png");
    let b = dir.path().join("lettered.png");
    let m = dir.path().join("mask.png");
    let primaries =
        png::SourceChromaticities::new((0.31, 0.33), (0.64, 0.34), (0.28, 0.59), (0.13, 0.08));
    let other_primaries =
        png::SourceChromaticities::new((0.31, 0.33), (0.63, 0.34), (0.28, 0.59), (0.13, 0.08));
    let write = |path: &Path, gamma, chromaticities| -> Result<()> {
        let mut enc = png::Encoder::new(File::create(path)?, 1, 1);
        enc.set_color(ColorType::Rgb);
        enc.set_source_gamma(png::ScaledFloat::from_scaled(gamma));
        enc.set_source_chromaticities(chromaticities);
        let mut writer = enc.write_header()?;
        writer.write_image_data(&[40, 80, 120])?;
        writer.finish()?;
        Ok(())
    };
    png(&m, 1, 1, ColorType::Grayscale, BitDepth::Eight, &[0])?;
    write(&a, 51000, primaries)?;
    write(&b, 51000, primaries)?;
    assert_eq!(check_page(&a, &b, &m, "cpu")?["valid"], true);
    for (gamma, chromaticities) in [(50000, primaries), (51000, other_primaries)] {
        write(&b, gamma, chromaticities)?;
        // The pair is rejected before device selection, including strict GPU mode.
        for device in ["cpu", "auto", "gpu"] {
            let error = check_page(&a, &b, &m, device)
                .expect_err("Different color interpretations cannot form a matched page pair");
            assert!(error.to_string().contains("color profile"));
        }
    }
    Ok(())
}

#[test]
fn page_comparison_accepts_equivalent_srgb_compatibility_chunks() -> Result<()> {
    let dir = tempdir()?;
    let a = dir.path().join("clean.png");
    let b = dir.path().join("lettered.png");
    let m = dir.path().join("mask.png");
    for (path, use_fallback) in [(&a, false), (&b, true)] {
        let mut info = png::Info::with_size(1, 1);
        info.color_type = ColorType::Rgb;
        info.srgb = Some(png::SrgbRenderingIntent::Perceptual);
        if use_fallback {
            info.source_gamma = info.gamma();
            info.source_chromaticities = info.chromaticities();
        }
        let mut writer = png::Encoder::with_info(File::create(path)?, info)?.write_header()?;
        writer.write_image_data(&[40, 80, 120])?;
        writer.finish()?;
    }
    png(&m, 1, 1, ColorType::Grayscale, BitDepth::Eight, &[0])?;
    assert_eq!(check_page(&a, &b, &m, "cpu")?["valid"], true);
    let mut info = png::Info::with_size(1, 1);
    info.color_type = ColorType::Rgb;
    info.srgb = Some(png::SrgbRenderingIntent::Perceptual);
    let mut writer = png::Encoder::with_info(File::create(&b)?, info)?.write_header()?;
    writer.write_chunk(png::chunk::gAMA, &51000u32.to_be_bytes())?;
    writer.write_image_data(&[40, 80, 120])?;
    writer.finish()?;
    assert!(check_page(&a, &b, &m, "cpu").is_err());
    Ok(())
}

#[test]
fn kernel_is_valid_wgsl() -> Result<()> {
    use naga::valid::{Capabilities, ValidationFlags, Validator};
    let source = include_str!("../src/verify.wgsl");
    let kernel = naga::front::wgsl::parse_str(source)
        .map_err(|e| anyhow::anyhow!("{}", e.emit_to_string(source)))?;
    Validator::new(ValidationFlags::all(), Capabilities::empty()).validate(&kernel)?;
    Ok(())
}

#[test]
fn gpu_mode_is_strict_and_parity_can_be_required_on_a_hardware_runner() -> Result<()> {
    let dir = tempdir()?;
    let a = dir.path().join("clean.png");
    let b = dir.path().join("lettered.png");
    let m = dir.path().join("mask.png");
    png(
        &a,
        4,
        1,
        ColorType::Grayscale,
        BitDepth::Eight,
        &[1, 2, 3, 4],
    )?;
    png(
        &b,
        4,
        1,
        ColorType::Grayscale,
        BitDepth::Eight,
        &[2, 3, 3, 4],
    )?;
    png(
        &m,
        4,
        1,
        ColorType::Grayscale,
        BitDepth::Eight,
        &[128, 0, 255, 0],
    )?;
    let cpu = check_page(&a, &b, &m, "cpu")?;
    let auto = check_page(&a, &b, &m, "auto")?;
    for key in [
        "valid",
        "changed_pixels",
        "mask_pixels",
        "first_unmasked_change",
        "unmasked_changed_pixels",
    ] {
        assert_eq!(auto[key], cpu[key]);
    }
    let gpu_required = std::env::var("NUMERA_TEST_GPU").as_deref() == Ok("1");
    if gpu_required || auto["selected_device"] == "gpu" {
        let gpu = check_page(&a, &b, &m, "gpu")?;
        assert_eq!(gpu["selected_device"], "gpu");
        assert_eq!(gpu["cpu_tiles"], 0);
        assert_eq!(gpu["first_unmasked_change"], cpu["first_unmasked_change"]);
        assert_eq!(gpu["changed_pixels"], 2);
    } else {
        assert!(auto["fallback_reason"].is_string());
        if doctor()["hardware_compute_candidate"] == false {
            assert!(check_page(&a, &b, &m, "gpu").is_err());
        }
    }
    Ok(())
}

#[test]
fn gpu_mode_is_strict_gpu_parity_contract() -> Result<()> {
    let dir = tempdir()?;
    let a = dir.path().join("clean.png");
    let b = dir.path().join("lettered.png");
    let m = dir.path().join("mask.png");
    let (w, h) = (8193, 2);
    let count = w as usize * h as usize;
    let clean = vec![0; count * 8];
    let mut painted = clean.clone();
    painted[1] = 3; // RGB low byte.
    painted[(count - 1) * 8 + 7] = 1; // 16-bit alpha alone, in the tail.
    let mut mask = vec![0; count];
    mask[0] = 255;
    mask[count - 1] = 128;
    png(&a, w, h, ColorType::Rgba, BitDepth::Sixteen, &clean)?;
    png(&b, w, h, ColorType::Rgba, BitDepth::Sixteen, &painted)?;
    png(&m, w, h, ColorType::Grayscale, BitDepth::Eight, &mask)?;

    let cpu = check_page(&a, &b, &m, "cpu")?;
    assert_eq!(cpu["changed_pixels"], 2);
    assert_eq!(cpu["cpu_tiles"], 2);
    assert_eq!(cpu["valid"], true);
    let mut cpu_comparator = builder_gpu::PageComparator::new("cpu")?;
    assert_eq!(cpu_comparator.changed(&clean, &painted, &mask, 8)?, 2);
    assert_eq!(cpu_comparator.changed(&clean, &clean, &mask, 8)?, 0);

    let required = std::env::var("NUMERA_TEST_GPU").as_deref() == Ok("1");
    let auto = check_page(&a, &b, &m, "auto")?;
    let parity = |expected: &serde_json::Value, actual: &serde_json::Value| {
        for key in [
            "valid",
            "changed_pixels",
            "mask_pixels",
            "first_unmasked_change",
            "unmasked_changed_pixels",
        ] {
            assert_eq!(actual[key], expected[key]);
        }
    };
    parity(&cpu, &auto);
    let mut gpu = if required || auto["selected_device"] == "gpu" {
        let verified = check_page(&a, &b, &m, "gpu")?;
        parity(&cpu, &verified);
        assert_eq!(verified["gpu_tiles"], 2);
        let mut comparator = builder_gpu::PageComparator::new("gpu")?;
        assert_eq!(comparator.changed(&clean, &painted, &mask, 8)?, 2);
        assert_eq!(comparator.changed(&clean, &clean, &mask, 8)?, 0);
        assert_eq!(comparator.report()["gpu_tiles"], 4);
        Some(comparator)
    } else {
        assert!(auto["fallback_reason"].is_string());
        if doctor()["hardware_compute_candidate"] == false {
            assert!(builder_gpu::PageComparator::new("gpu").is_err());
        }
        None
    };

    mask[count - 1] = 0;
    png(&m, w, h, ColorType::Grayscale, BitDepth::Eight, &mask)?;
    let cpu = check_page(&a, &b, &m, "cpu")?;
    assert_eq!(cpu["valid"], false);
    assert_eq!(
        cpu["first_unmasked_change"],
        serde_json::json!({"x":8192,"y":1})
    );
    assert!(cpu_comparator.changed(&clean, &painted, &mask, 8).is_err());
    assert_eq!(cpu_comparator.changed(&clean, &clean, &mask, 8)?, 0);
    if let Some(gpu) = &mut gpu {
        let verified = check_page(&a, &b, &m, "gpu")?;
        parity(&cpu, &verified);
        assert_eq!(verified["gpu_tiles"], 2);
        assert!(gpu.changed(&clean, &painted, &mask, 8).is_err());
        assert_eq!(gpu.changed(&clean, &clean, &mask, 8)?, 0);
    }
    Ok(())
}

#[test]
fn gpu_readback_contract() -> Result<()> {
    // Two pages span four complete work tiles and one short tail each.
    let dir = tempdir()?;
    let a = dir.path().join("clean.png");
    let b = dir.path().join("lettered.png");
    let m = dir.path().join("mask.png");
    let (width, height) = (1024, 65);
    let size = width as usize * height as usize;
    let clean = vec![200; size];
    let mut lettered = clean.clone();
    lettered[size - 1] = 0;
    let mask = vec![255; size];
    png(
        &a,
        width,
        height,
        ColorType::Grayscale,
        BitDepth::Eight,
        &clean,
    )?;
    png(
        &b,
        width,
        height,
        ColorType::Grayscale,
        BitDepth::Eight,
        &lettered,
    )?;
    png(
        &m,
        width,
        height,
        ColorType::Grayscale,
        BitDepth::Eight,
        &mask,
    )?;
    let result = check_page(&a, &b, &m, "cpu")?;
    assert_eq!(result["cpu_tiles"], 5);
    assert_eq!(result["changed_pixels"], 1);
    if std::env::var("NUMERA_TEST_GPU").as_deref() == Ok("1") {
        let mut comparator = builder_gpu::PageComparator::new("gpu")?;
        for _ in 0..2 {
            assert_eq!(comparator.changed(&clean, &lettered, &mask, 1)?, 1);
        }
        assert_eq!(comparator.report()["gpu_tiles"], 10);
    }
    Ok(())
}
