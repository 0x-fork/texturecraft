//! Pack the document's exact scalar channels and its baked occlusion into RGB8 for export.
use crate::cached_pipelines::CachedPipelines;
use crate::gpu_memory::StagingBudget;
use crate::gpu_trace::scoped;
use std::borrow::Cow;
use std::sync::{
    Arc, Mutex, OnceLock, Weak,
    atomic::{AtomicU64, Ordering},
};
use texturecraft_compose::orm_export::{OrmExport, OrmExportDevice, OrmSources};
use texturecraft_texel::{TILE, TILE_AREA, TileIdentity, TileImage};

pub struct GpuOrmExport {
    device: wgpu::Device,
    queue: wgpu::Queue,
    pipeline: OnceLock<wgpu::ComputePipeline>,
    inputs: Mutex<Option<ResidentInputs>>,
    budget: AtomicU64,
}

struct ResidentInputs {
    size: (u32, u32),
    channels: [Option<TileIdentity>; 3],
    bake: Option<Weak<Vec<f32>>>,
    tiles: wgpu::Buffer,
    occlusion: wgpu::Buffer,
}

impl ResidentInputs {
    fn matches(&self, input: &OrmExport<'_>) -> bool {
        self.size == (input.width, input.height)
            && self.channels.iter().zip(input.channels).all(|(id, image)| match (id, image) {
                (Some(id), Some(image)) => image.matches_identity(id),
                (None, None) => true,
                _ => false,
            })
            && match (&self.bake, input.baked_ao) {
                (Some(saved), Some(bake)) => std::ptr::eq(saved.as_ptr(), Arc::as_ptr(bake)),
                (None, None) => true,
                _ => false,
            }
    }
}

impl GpuOrmExport {
    pub fn new(device: wgpu::Device, queue: wgpu::Queue) -> Self {
        Self { device, queue, pipeline: OnceLock::new(), inputs: Mutex::default(), budget: AtomicU64::new(u64::MAX) }
    }

    fn inputs(&self, input: &OrmExport<'_>, limit: u64) -> Option<ResidentInputs> {
        let cols = input.width.div_ceil(TILE);
        let rows = input.height.div_ceil(TILE);
        let slots = usize::try_from(u64::from(cols) * u64::from(rows)).ok()?;
        let mut table = vec![0u32; slots.checked_mul(3)?];
        let mut tiles = Vec::new();
        let mut words = table.len();
        for ty in 0..rows {
            for tx in 0..cols {
                let first = ((ty * cols + tx) as usize) * 3;
                for (channel, image) in input.channels.iter().enumerate() {
                    if let Some(data) = image.and_then(|image| image.tile(tx, ty)) {
                        if data.len() != TILE_AREA {
                            return None;
                        }
                        table[first + channel] = u32::try_from(words).ok()?;
                        words = words.checked_add(TILE_AREA / 2)?;
                        tiles.push(data);
                    }
                }
            }
        }
        let bytes = u64::try_from(words).ok()?.checked_mul(4)?;
        if bytes > limit {
            return None;
        }

        // Copy allocated native u16 tiles directly, without expanding missing tiles or repacking texels.
        let mut packed = Vec::new();
        packed.try_reserve_exact(usize::try_from(bytes).ok()?).ok()?;
        packed.extend_from_slice(bytemuck::cast_slice(&table));
        for tile in tiles {
            packed.extend_from_slice(bytemuck::cast_slice(tile));
        }
        let usage = wgpu::BufferUsages::STORAGE;

        let bake = input.baked_ao.map_or(&[1.0][..], |plane| plane.as_slice());
        let (tiles, occlusion) = StagingBudget::default()
            .upload_mesh(&self.device, &self.queue, "ORM export inputs", |staging| {
                let tiles = staging.upload_buffer(&self.device, &self.queue, "tc_orm_tiles", &packed, usage)?;
                let occlusion = staging.upload_buffer(&self.device, &self.queue, "tc_orm_bake", bytemuck::cast_slice(bake), usage)?;
                Ok((tiles, occlusion))
            })
            .ok()?;
        Some(ResidentInputs {
            size: (input.width, input.height),
            channels: input.channels.map(|image| image.map(TileImage::identity)),
            bake: input.baked_ao.map(Arc::downgrade),
            tiles,
            occlusion,
        })
    }

    fn pipeline(&self) -> Option<&wgpu::ComputePipeline> {
        if self.pipeline.get().is_none() {
            let pipeline = scoped(&self.device, "ORM export pipeline", || {
                let shader = self.device.create_shader_module(wgpu::ShaderModuleDescriptor {
                    label: Some("tc_export_orm"),
                    source: wgpu::ShaderSource::Wgsl(include_str!("shaders/export_orm.wgsl").into()),
                });
                self.device.cached_compute_pipeline(wgpu::ComputePipelineDescriptor {
                    label: Some("tc_export_orm"),
                    layout: None,
                    module: &shader,
                    entry_point: Some("pack"),
                    compilation_options: Default::default(),
                    cache: None,
                })
            })
            .ok()?;
            let _ = self.pipeline.set(pipeline);
        }
        self.pipeline.get()
    }
}

impl OrmExportDevice for GpuOrmExport {
    fn set_memory_budget(&self, bytes: u64) {
        if bytes < self.budget.swap(bytes, Ordering::Relaxed)
            && let Ok(mut cache) = self.inputs.lock()
        {
            *cache = None;
        }
    }

    fn pack_orm(&self, input: OrmExport<'_>) -> Option<Vec<u8>> {
        let pixels = u64::from(input.width) * u64::from(input.height);
        // Four consecutive texels form three tightly packed u32 output words.
        if pixels == 0 || !pixels.is_multiple_of(4) || pixels > u64::from(u32::MAX) {
            return None;
        }
        let limits = self.device.limits();
        let limit = limits.max_storage_buffer_binding_size.min(limits.max_buffer_size);
        let (num_sources, source_bytes) = match input.sources {
            OrmSources::Coverage(mask) => (mask.len(), pixels.div_ceil(32) * 4),
            OrmSources::Padding { flat, .. } => (flat.len(), pixels * 4),
        };
        if num_sources as u64 != pixels
            || input.baked_ao.is_some_and(|p| p.len() as u64 != pixels)
            || source_bytes > limit
            || pixels * 3 > limit
            || input.baked_ao.is_some() && pixels * 4 > limit
            || limits.max_storage_buffers_per_shader_stage < 4
            || limits.max_compute_invocations_per_workgroup < 64
            || limits.max_compute_workgroup_size_x < 64
            || input.channels.iter().flatten().any(|img| img.width() != input.width || img.height() != input.height || img.comps() != 1)
        {
            return None;
        }
        let output_size = pixels * 3;
        let bake_size = if input.baked_ao.is_some() { pixels * 4 } else { 4 };
        let available = self.budget.load(Ordering::Relaxed).checked_sub(source_bytes + 2 * output_size + bake_size + 16 + StagingBudget::BYTES as u64)?;
        let mut cache = self.inputs.lock().ok()?;
        let pipeline = self.pipeline()?;
        if !cache.as_ref().is_some_and(|c| c.matches(&input)) {
            *cache = None;
            *cache = self.inputs(&input, available.min(limit));
        }
        let resident = cache.as_ref()?;
        if resident.tiles.size() > available {
            return None;
        }
        let max_groups = limits.max_compute_workgroups_per_dimension;
        let groups = u32::try_from(pixels.div_ceil(256)).ok()?;
        let cols = groups.min(max_groups);
        if cols == 0 || groups.div_ceil(cols) > max_groups {
            return None;
        }
        // A no-padding export only needs a coverage bit per pixel. Allocate seam overrides
        // or this packed mask only after adapter limits and the full working budget pass.
        let (indices, masked): (Cow<'_, [u32]>, bool) = match input.sources {
            OrmSources::Coverage(mask) => {
                let mut bits = Vec::new();
                bits.try_reserve_exact(mask.len().div_ceil(32)).ok()?;
                bits.extend(mask.chunks(32).map(|px| px.iter().enumerate().fold(0, |word, (i, &set)| word | (u32::from(set) << i))));
                (Cow::Owned(bits), true)
            }
            OrmSources::Padding { flat, crossed: [] } => (Cow::Borrowed(flat), false),
            OrmSources::Padding { flat, crossed } => {
                let mut indices = Vec::new();
                indices.try_reserve_exact(flat.len()).ok()?;
                indices.extend_from_slice(flat);
                for &(pixel, source) in crossed {
                    let index = indices.get_mut(pixel as usize)?;
                    if *index != u32::MAX && *index != pixel {
                        *index = source;
                    }
                }
                (Cow::Owned(indices), false)
            }
        };
        let flags = u32::from(input.baked_ao.is_some()) | (u32::from(masked) << 1);
        let (sources, params) = StagingBudget::for_frame()
            .upload_mesh(&self.device, &self.queue, "ORM export parameters", |staging| {
                let sources =
                    staging.upload_buffer(&self.device, &self.queue, "tc_orm_sources", bytemuck::cast_slice(&indices), wgpu::BufferUsages::STORAGE)?;
                let params = staging.upload_buffer(
                    &self.device,
                    &self.queue,
                    "tc_orm_params",
                    bytemuck::cast_slice(&[input.width, input.height, input.background, flags]),
                    wgpu::BufferUsages::UNIFORM,
                )?;
                Ok((sources, params))
            })
            .ok()?;
        let staging = scoped(&self.device, "ORM export", || {
            let buffer =
                |label, usage| self.device.create_buffer(&wgpu::BufferDescriptor { label: Some(label), size: output_size, usage, mapped_at_creation: false });
            let output = buffer("tc_orm_rgb", wgpu::BufferUsages::STORAGE | wgpu::BufferUsages::COPY_SRC);
            let staging = buffer("tc_orm_readback", wgpu::BufferUsages::COPY_DST | wgpu::BufferUsages::MAP_READ);
            let buffers = [&params, &resident.tiles, &resident.occlusion, &sources, &output];
            let group = self.device.create_bind_group(&wgpu::BindGroupDescriptor {
                label: Some("tc_export_orm"),
                layout: &pipeline.get_bind_group_layout(0),
                entries: &std::array::from_fn::<_, 5, _>(|i| wgpu::BindGroupEntry { binding: i as u32, resource: buffers[i].as_entire_binding() }),
            });
            let mut encoder = self.device.create_command_encoder(&Default::default());
            {
                let mut pass = encoder.begin_compute_pass(&Default::default());
                pass.set_pipeline(pipeline);
                pass.set_bind_group(0, &group, &[]);
                pass.dispatch_workgroups(cols, groups.div_ceil(cols), 1);
            }
            encoder.copy_buffer_to_buffer(&output, 0, &staging, 0, output_size);
            let index = self.queue.submit([encoder.finish()]);
            (staging, index)
        })
        .ok()?;
        let (staging, submission) = staging;
        let (tx, rx) = std::sync::mpsc::channel();
        staging.slice(..).map_async(wgpu::MapMode::Read, move |r| {
            let _ = tx.send(r);
        });
        self.device.poll(wgpu::PollType::Wait { submission_index: Some(submission), timeout: None }).ok()?;
        rx.recv().ok()?.ok()?;
        let bytes = staging.slice(..).get_mapped_range().ok()?.to_vec();
        staging.unmap();
        Some(bytes)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use texturecraft_texel::from_u16;

    #[test]
    fn orm_export_packs_native_tiles_defaults_bake_and_updated_inputs() {
        let Some(gpu) = crate::headless::Headless::for_required_tests() else { return };
        let device = GpuOrmExport::new(gpu.device.clone(), gpu.queue.clone());
        let width = 128;
        let mut ao = TileImage::new(width, 1, 1);
        let mut roughness = TileImage::new(width, 1, 1);
        for x in 0..64 {
            ao.set(x, 0, &[(x * 997 + 47) as u16]);
            roughness.set(x, 0, &[(x * 853 + 97) as u16]);
        }
        let mut bake = Arc::new((0..width).map(|x| (x as f32 + 1.0) / width as f32).collect::<Vec<_>>());
        let mut sources: Vec<_> = (0..width).collect();
        sources[0] = u32::MAX;
        sources[1] = 65;
        sources[120] = 3;
        let check = |ao: &TileImage, bake: &Arc<Vec<f32>>| {
            let input = OrmExport {
                width,
                height: 1,
                channels: [Some(ao), Some(&roughness), None],
                baked_ao: Some(bake),
                sources: OrmSources::Padding { flat: &sources, crossed: &[] },
                background: 0x0080ff,
            };
            let pixels = device.pack_orm(input).expect("GPU should handle this export");
            let quantize = |v: f32| (v * 255.0 + 0.5) as u8;
            let expected: Vec<_> = sources
                .iter()
                .flat_map(|&src| {
                    if src == u32::MAX {
                        return [255, 128, 0];
                    }
                    let paint = if src < 64 { from_u16(ao.get(src, 0)[0]) } else { 1.0 };
                    let rough = if src < 64 { from_u16(roughness.get(src, 0)[0]) } else { 0.5 };
                    [quantize(paint * bake[src as usize]), quantize(rough), 0]
                })
                .collect();
            assert_eq!(pixels, expected);
        };
        check(&ao, &bake);
        check(&ao, &bake);
        ao.set(42, 0, &[u16::MAX]);
        check(&ao, &bake);
        Arc::make_mut(&mut bake)[65] = 0.0;
        check(&ao, &bake);
        device.set_memory_budget(1);
        assert!(device.inputs.lock().unwrap().is_none());
    }
}

#[cfg(test)]
mod export_tests;
