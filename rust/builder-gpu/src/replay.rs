//! Compare decoded verification buffers without reloading page files.
use crate::DeviceFailure;
#[cfg(feature = "hardware")]
use crate::{Pixel, TILE_PIXELS, backend};
use anyhow::{Result, ensure};
use serde_json::{Value, json};

/// A book keeps its compute pipeline and buffers across page boundaries.
#[derive(Default)]
pub struct PageComparator {
    #[cfg(feature = "hardware")]
    hardware: Option<backend::Hardware>,
    #[cfg(feature = "hardware")]
    tile: Vec<Pixel>,
    gpu_tiles: u64,
}

impl PageComparator {
    pub fn new(device: &str) -> Result<Self> {
        match device {
            "auto" | "cpu" => Ok(Self::default()),
            "gpu" => {
                #[cfg(feature = "hardware")]
                {
                    let hardware = backend::Hardware::open()
                        .map_err(|e| e.context(DeviceFailure::Unavailable))?;
                    Ok(Self {
                        hardware: Some(hardware),
                        tile: Vec::with_capacity(TILE_PIXELS),
                        gpu_tiles: 0,
                    })
                }
                #[cfg(not(feature = "hardware"))]
                Err(DeviceFailure::Unavailable.into())
            }
            _ => anyhow::bail!("Unknown compute device"),
        }
    }

    pub fn report(&self) -> Value {
        json!({"selected_device": if self.gpu_tiles > 0 { "gpu" } else { "cpu" },
               "gpu_tiles":self.gpu_tiles})
    }

    pub fn changed(
        &mut self,
        clean: &[u8],
        painted: &[u8],
        mask: &[u8],
        stride: usize,
    ) -> Result<u64> {
        ensure!(
            (1..=8).contains(&stride)
                && mask.len().checked_mul(stride) == Some(clean.len())
                && painted.len() == clean.len(),
            "Invalid comparison dimensions"
        );
        let mut changed = 0;
        #[cfg(feature = "hardware")]
        if let Some(hw) = &mut self.hardware {
            for (index, coverage) in mask.chunks(TILE_PIXELS).enumerate() {
                self.tile.clear();
                let start = index * TILE_PIXELS * stride;
                let range = start..start + coverage.len() * stride;
                self.tile.extend(
                    clean[range.clone()]
                        .chunks_exact(stride)
                        .zip(painted[range].chunks_exact(stride))
                        .zip(coverage)
                        .map(|((a, b), m)| Pixel::new(a, b, *m != 0)),
                );
                let counts = hw
                    .count(&self.tile)
                    .map_err(|e| e.context(DeviceFailure::Comparison))?;
                ensure!(counts.outside == 0, "Unmasked pixel change");
                changed += u64::from(counts.changed);
                self.gpu_tiles += 1;
            }
            return Ok(changed);
        }
        for ((a, b), m) in clean
            .chunks_exact(stride)
            .zip(painted.chunks_exact(stride))
            .zip(mask)
        {
            if a != b {
                ensure!(*m != 0, "Unmasked pixel change");
                changed += 1;
            }
        }
        Ok(changed)
    }
}

#[test]
fn replay_rejects_truncated_masks_and_unmasked_changes() {
    let mut comparator = PageComparator::default();
    assert!(comparator.changed(&[0, 0], &[0, 1], &[], 2).is_err());
    assert!(comparator.changed(&[0, 0], &[0, 1], &[0], 2).is_err());
    assert_eq!(comparator.changed(&[0, 0], &[0, 1], &[1], 2).unwrap(), 1);
}
