use anyhow::{Context, Result, bail, ensure};
use serde_json::{Value, json};
use std::{sync::mpsc, time::Duration};
use wgpu::{Adapter, Buffer, BufferUsages, Device, DeviceType, ErrorFilter};

use crate::{Counts, Pixel, TILE_PIXELS};

const TILE_BYTES: u64 = 4 + TILE_PIXELS as u64 * 20;
const COUNTER_BYTES: u64 = 16;
const WAIT: Duration = Duration::from_secs(15);

fn eligible(adapter: &Adapter) -> bool {
    matches!(
        adapter.get_info().device_type,
        DeviceType::IntegratedGpu | DeviceType::DiscreteGpu
    ) && adapter
        .get_downlevel_capabilities()
        .flags
        .contains(wgpu::DownlevelFlags::COMPUTE_SHADERS)
}

fn adapters() -> Vec<Adapter> {
    let mut desc = wgpu::InstanceDescriptor::new_without_display_handle();
    desc.backends = wgpu::Backends::VULKAN | wgpu::Backends::DX12 | wgpu::Backends::METAL;
    let backends = desc.backends;
    let instance = wgpu::Instance::new(desc);
    let mut items = pollster::block_on(instance.enumerate_adapters(backends));
    items.sort_by_key(|a| match a.get_info().device_type {
        DeviceType::DiscreteGpu => 0,
        DeviceType::IntegratedGpu => 1,
        _ => 2,
    });
    items
}

fn details(a: &Adapter) -> Value {
    let i = a.get_info();
    let l = a.limits();
    json!({"name":i.name,"backend":format!("{:?}",i.backend),"device_type":format!("{:?}",i.device_type),"driver":i.driver,"driver_info":i.driver_info,
        "hardware_compute_candidate":eligible(a),"max_storage_binding_bytes":l.max_storage_buffer_binding_size,"max_buffer_bytes":l.max_buffer_size,
        "max_compute_invocations_per_workgroup":l.max_compute_invocations_per_workgroup})
}

pub(crate) fn adapter_report() -> Value {
    let items = adapters();
    json!({"cpu_reference":true,"adapters":items.iter().map(details).collect::<Vec<_>>(),
        "hardware_compute_candidate":items.iter().any(eligible),"operation":"exact_page_pair_comparison","remote_generation_accelerated":false})
}

fn checked<T>(device: &Device, action: impl FnOnce() -> T) -> Result<T> {
    let internal = device.push_error_scope(ErrorFilter::Internal);
    let memory = device.push_error_scope(ErrorFilter::OutOfMemory);
    let validation = device.push_error_scope(ErrorFilter::Validation);
    let value = action();
    let errors = [validation, memory, internal]
        .into_iter()
        .filter_map(|s| pollster::block_on(s.pop()))
        .map(|e| e.to_string())
        .collect::<Vec<_>>();
    ensure!(
        errors.is_empty(),
        "GPU operation failed: {}",
        errors.join("; ")
    );
    Ok(value)
}

pub(crate) struct Hardware {
    device: Device,
    queue: wgpu::Queue,
    pipeline: wgpu::ComputePipeline,
    group: wgpu::BindGroup,
    input: Buffer,
    counts: Buffer,
    readback: Buffer,
    staging: Vec<u8>,
    pub info: Value,
}
impl Hardware {
    pub fn open() -> Result<Self> {
        let mut failures = Vec::new();
        for adapter in adapters().into_iter().filter(eligible) {
            let name = adapter.get_info().name;
            match Self::from_adapter(&adapter) {
                Ok(gpu) => return Ok(gpu),
                Err(e) => failures.push(format!("{name}: {e:#}")),
            }
        }
        if failures.is_empty() {
            bail!("No verified discrete or integrated hardware compute adapter is available");
        }
        bail!(
            "No usable hardware compute adapter: {}",
            failures.join("; ")
        )
    }
    fn from_adapter(adapter: &Adapter) -> Result<Self> {
        let (device, queue) =
            pollster::block_on(adapter.request_device(&wgpu::DeviceDescriptor {
                label: Some("Page comparison"),
                ..Default::default()
            }))?;
        let pipeline = checked(&device, || {
            let shader = device.create_shader_module(wgpu::ShaderModuleDescriptor {
                label: Some("Exact page comparison"),
                source: wgpu::ShaderSource::Wgsl(include_str!("verify.wgsl").into()),
            });
            device.create_compute_pipeline(&wgpu::ComputePipelineDescriptor {
                label: Some("Page comparison"),
                layout: None,
                module: &shader,
                entry_point: Some("verify"),
                compilation_options: Default::default(),
                cache: None,
            })
        })?;
        let (input, counts, readback, group) = checked(&device, || {
            let buffer = |name, size, usage| {
                device.create_buffer(&wgpu::BufferDescriptor {
                    label: Some(name),
                    size,
                    usage,
                    mapped_at_creation: false,
                })
            };
            let input = buffer(
                "Page samples",
                TILE_BYTES,
                BufferUsages::STORAGE | BufferUsages::COPY_DST,
            );
            let counts = buffer(
                "Tile counters",
                COUNTER_BYTES,
                BufferUsages::STORAGE | BufferUsages::COPY_DST | BufferUsages::COPY_SRC,
            );
            let readback = buffer(
                "Counter readback",
                COUNTER_BYTES,
                BufferUsages::COPY_DST | BufferUsages::MAP_READ,
            );
            let group = device.create_bind_group(&wgpu::BindGroupDescriptor {
                label: Some("Page comparison bindings"),
                layout: &pipeline.get_bind_group_layout(0),
                entries: &[
                    wgpu::BindGroupEntry {
                        binding: 0,
                        resource: input.as_entire_binding(),
                    },
                    wgpu::BindGroupEntry {
                        binding: 1,
                        resource: counts.as_entire_binding(),
                    },
                ],
            });
            (input, counts, readback, group)
        })?;
        Ok(Self {
            device,
            queue,
            pipeline,
            group,
            input,
            counts,
            readback,
            staging: Vec::with_capacity(4 + 20 * TILE_PIXELS),
            info: details(adapter),
        })
    }
    fn submit_count(
        &mut self,
        tile: &[Pixel],
        output: &Buffer,
        offset: u64,
    ) -> Result<wgpu::SubmissionIndex> {
        let n = u32::try_from(tile.len())?;
        ensure!(n > 0 && tile.len() <= TILE_PIXELS, "Bad compute tile size");
        let input = &mut self.staging;
        input.clear();
        input.extend_from_slice(&n.to_le_bytes());
        for pixel in tile {
            for word in pixel.0 {
                input.extend_from_slice(&word.to_le_bytes());
            }
        }
        let submission = checked(&self.device, || {
            self.queue.write_buffer(&self.input, 0, input);
            self.queue.write_buffer(
                &self.counts,
                0,
                &[0, 0, 0, 0, 0, 0, 0, 0, 255, 255, 255, 255, 0, 0, 0, 0],
            );
            let mut encoder = self
                .device
                .create_command_encoder(&wgpu::CommandEncoderDescriptor {
                    label: Some("Verify tile"),
                });
            {
                let mut pass = encoder.begin_compute_pass(&wgpu::ComputePassDescriptor {
                    label: Some("Compare original samples"),
                    timestamp_writes: None,
                });
                pass.set_pipeline(&self.pipeline);
                pass.set_bind_group(0, &self.group, &[]);
                pass.dispatch_workgroups(n.div_ceil(64), 1, 1);
            }
            encoder.copy_buffer_to_buffer(&self.counts, 0, output, offset, COUNTER_BYTES);
            self.queue.submit([encoder.finish()])
        })?
        .context("GPU comparison was not submitted")?;
        Ok(submission)
    }
    pub fn count(&mut self, tile: &[Pixel]) -> Result<Counts> {
        let n = u32::try_from(tile.len())?;
        let submission = self.submit_count(tile, &self.readback.clone(), 0)?;
        let slice = self.readback.slice(..);
        let (tx, rx) = mpsc::sync_channel(1);
        slice.map_async(wgpu::MapMode::Read, move |result| {
            let _ = tx.send(result);
        });
        self.device.poll(wgpu::PollType::Wait {
            submission_index: Some(submission),
            timeout: Some(WAIT),
        })?;
        rx.recv_timeout(WAIT)
            .context("GPU counter readback timed out")??;
        let result = {
            let bytes = slice.get_mapped_range()?;
            let (words, remainder) = bytes.as_chunks::<4>();
            ensure!(remainder.is_empty(), "GPU returned a partial counter");
            let counters: &[[u8; 4]; 4] = words.try_into()?;
            let [changed, outside, first, covered] = counters.map(u32::from_le_bytes);
            ensure!(
                outside <= changed
                    && changed <= n
                    && covered <= n
                    && ((outside == 0 && first == u32::MAX) || (outside > 0 && first < n)),
                "GPU returned invalid comparison counters"
            );
            Counts {
                changed,
                outside,
                first: (outside > 0).then_some(first),
                covered,
            }
        };
        self.readback.unmap();
        Ok(result)
    }
}

// Exercise a bounded readback alternative without enabling it for user books.
#[cfg(test)]
mod experiments {
    use super::*;
    use std::time::Instant;

    #[test]
    fn hardware_readback_batches_preserve_tile_order() -> Result<()> {
        let sizes = [TILE_PIXELS, TILE_PIXELS, 129, TILE_PIXELS, 3];
        let tiles: Vec<Vec<Pixel>> = sizes
            .iter()
            .enumerate()
            .map(|(i, &length)| {
                (0..length)
                    .map(|j| Pixel::new(&[0], &[u8::from(j == length - 1)], i % 2 == 0))
                    .collect()
            })
            .collect();
        let expected: Vec<_> = tiles
            .iter()
            .map(|tile| {
                let c = crate::cpu_count(tile);
                [c.changed, c.outside, c.first.unwrap_or(u32::MAX), c.covered]
            })
            .collect();
        assert_eq!(expected[1], [1, 1, TILE_PIXELS as u32 - 1, 0]);
        assert_eq!(expected[4], [1, 0, u32::MAX, 3]);
        if std::env::var("NUMERA_TEST_GPU").as_deref() != Ok("1") {
            return Ok(());
        }
        let mut gpu = Hardware::open()?;
        let counters = gpu.device.create_buffer(&wgpu::BufferDescriptor {
            label: Some("Batch comparison fixture"),
            size: 4 * COUNTER_BYTES,
            usage: BufferUsages::MAP_READ | BufferUsages::COPY_DST,
            mapped_at_creation: false,
        });
        for group_size in [1usize, 4] {
            let mut samples = Vec::new();
            for round in 0..22 {
                let started = Instant::now();
                let mut actual = Vec::new();
                for chunk in tiles.chunks(group_size) {
                    let mut last = None;
                    for (index, tile) in chunk.iter().enumerate() {
                        last = Some(gpu.submit_count(
                            tile,
                            &counters,
                            COUNTER_BYTES * index as u64,
                        )?);
                    }
                    let slice = counters.slice(..COUNTER_BYTES * chunk.len() as u64);
                    let (tx, rx) = mpsc::sync_channel(1);
                    slice.map_async(wgpu::MapMode::Read, move |r| {
                        let _ = tx.send(r);
                    });
                    gpu.device.poll(wgpu::PollType::Wait {
                        submission_index: last,
                        timeout: Some(WAIT),
                    })?;
                    rx.recv_timeout(WAIT)??;
                    {
                        let bytes = slice.get_mapped_range()?;
                        for row in bytes.as_chunks::<16>().0 {
                            let raw: &[[u8; 4]; 4] = row.as_chunks::<4>().0.try_into()?;
                            actual.push(raw.map(u32::from_le_bytes));
                        }
                    }
                    counters.unmap();
                }
                assert_eq!(actual, expected);
                if round >= 2 {
                    samples.push(started.elapsed().as_micros());
                }
            }
            samples.sort_unstable();
            eprintln!(
                "batch={group_size} tiles={} waits={} input_bytes={TILE_BYTES} readback_bytes={} p50_us={} p95_us={}",
                tiles.len(),
                tiles.len().div_ceil(group_size),
                group_size * 16,
                samples[9],
                samples[18]
            );
        }
        Ok(())
    }
}
