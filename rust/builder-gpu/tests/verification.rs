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
