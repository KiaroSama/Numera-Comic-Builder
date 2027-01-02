//! Exact verification of published PNG pages, using bounded, independent compute tiles.
#[cfg(feature = "hardware")]
mod backend;
mod read;
mod replay;
pub use replay::PageComparator;

use anyhow::{Result, ensure};
use serde_json::{Value, json};
use std::{fmt, path::Path, time::Instant};

const TILE_PIXELS: usize = 16_384;

/// Hardware failures that require a distinct outcome from a page comparison.
#[derive(Debug)]
pub enum DeviceFailure {
    Unavailable,
    Comparison,
}

impl fmt::Display for DeviceFailure {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        formatter.write_str(match self {
            Self::Unavailable => "No usable hardware compute adapter is available",
            Self::Comparison => "The hardware page comparison failed",
        })
    }
}

impl std::error::Error for DeviceFailure {}

#[cfg(feature = "hardware")]
struct Pixel([u32; 5]);
#[cfg(feature = "hardware")]
impl Pixel {
    fn new(clean: &[u8], lettered: &[u8], covered: bool) -> Self {
        let pack = |samples: &[u8]| {
            let mut b = [0; 8];
            b[..samples.len()].copy_from_slice(samples);
            [
                u32::from_le_bytes([b[0], b[1], b[2], b[3]]),
                u32::from_le_bytes([b[4], b[5], b[6], b[7]]),
            ]
        };
        let a = pack(clean);
        let b = pack(lettered);
        Self([a[0], a[1], b[0], b[1], u32::from(covered)])
    }
}

#[cfg(feature = "hardware")]
#[derive(Default)]
struct Counts {
    changed: u32,
    outside: u32,
    first: Option<u32>,
    covered: u32,
}

#[cfg(feature = "hardware")]
fn cpu_count(tile: &[Pixel]) -> Counts {
    let mut counts = Counts::default();
    for (i, p) in tile.iter().enumerate() {
        let [a, b, c, d, m] = p.0;
        counts.covered += m;
        if a != c || b != d {
            counts.changed += 1;
            if m == 0 {
                counts.outside += 1;
                counts.first.get_or_insert(i as u32);
            }
        }
    }
    counts
}

/// Enumerates adapters and their advertised limits. No benchmark or model job is run.
pub fn doctor() -> Value {
    #[cfg(feature = "hardware")]
    {
        backend::adapter_report()
    }
    #[cfg(not(feature = "hardware"))]
    {
        json!({"selected":"cpu","status":"feature_disabled","hardware_compute_candidate":false,"cpu_reference":true,"probed":false})
    }
}

/// Checks each original decoded sample, including invisible color under transparent pixels.
/// A successful call can return `valid: false` when lettering changed an unmasked pixel.
/// Explicit GPU selection returns an error when no hardware compute route succeeds.
pub fn check_page(clean: &Path, lettered: &Path, mask: &Path, device: &str) -> Result<Value> {
    ensure!(
        matches!(device, "cpu" | "gpu" | "auto"),
        "Unknown compute device {device}; use cpu, gpu or auto"
    );
    let started = Instant::now();
    let mut pages = read::Pages::open(clean, lettered, mask)?;
    #[cfg(not(feature = "hardware"))]
    let (fallback, adapter, gpu_tiles) = {
        if device == "gpu" {
            return Err(DeviceFailure::Unavailable.into());
        }
        (
            (device == "auto").then_some("Hardware support is disabled in this build."),
            Value::Null,
            0u64,
        )
    };
    #[cfg(feature = "hardware")]
    let mut fallback = None;
    #[cfg(feature = "hardware")]
    let mut hardware = if device == "cpu" {
        None
    } else {
        match backend::Hardware::open() {
            Ok(gpu) => Some(gpu),
            Err(_) if device == "auto" => {
                fallback = Some(DeviceFailure::Unavailable.to_string());
                None
            }
            Err(e) => return Err(e.context(DeviceFailure::Unavailable)),
        }
    };
    #[cfg(feature = "hardware")]
    let adapter = hardware.as_ref().map(|g| g.info.clone());
    #[cfg(not(feature = "hardware"))]
    let (offset, changed, outside, covered, first, cpu_tiles) = pages.scan_cpu()?;
    #[cfg(feature = "hardware")]
    let (
        mut offset,
        mut changed,
        mut outside,
        mut covered,
        mut first,
        mut cpu_tiles,
        mut gpu_tiles,
    ) = (0u64, 0u64, 0u64, 0u64, None, 0u64, 0u64);
    #[cfg(feature = "hardware")]
    if hardware.is_none() {
        (offset, changed, outside, covered, first, cpu_tiles) = pages.scan_cpu()?;
    } else {
        pages.scan(|tile| {
            let result = if let Some(gpu) = &mut hardware {
                match gpu.count(tile) {
                    Ok(counts) => {
                        gpu_tiles += 1;
                        counts
                    }
                    Err(_) if device == "auto" => {
                        fallback = Some(format!(
                            "Hardware comparison failed at pixel {offset}. The comparison continued on the CPU."
                        ));
                        hardware = None;
                        cpu_tiles += 1;
                        cpu_count(tile)
                    }
                    Err(e) => return Err(e.context(DeviceFailure::Comparison)),
                }
            } else {
                cpu_tiles += 1;
                cpu_count(tile)
            };
            if let Some(i) = result.first {
                first.get_or_insert(offset + u64::from(i));
            }
            changed += u64::from(result.changed);
            outside += u64::from(result.outside);
            covered += u64::from(result.covered);
            offset += tile.len() as u64;
            Ok(())
        })?;
    }
    let width = u64::from(pages.width);
    let selected = match (gpu_tiles, cpu_tiles) {
        (0, _) => "cpu",
        (_, 0) => "gpu",
        _ => "mixed",
    };
    Ok(
        json!({"valid":outside==0,"width":pages.width,"height":pages.height,"color_type":format!("{:?}",pages.color),
        "bits_per_sample":pages.bits as u8,"pixels_checked":offset,"changed_pixels":changed,"mask_pixels":covered,
        "unmasked_changed_pixels":outside,"first_unmasked_change":first.map(|p|json!({"x":p%width,"y":p/width})),
        "requested_device":device,"selected_device":selected,"adapter":adapter,"fallback_reason":fallback,
        "cpu_tiles":cpu_tiles,"gpu_tiles":gpu_tiles,"tile_pixels":TILE_PIXELS,"elapsed_ms":started.elapsed().as_millis() as u64,
        "accelerated_operations":if gpu_tiles>0 {vec!["exact_page_pair_comparison"]}else{Vec::<&str>::new()}}),
    )
}
