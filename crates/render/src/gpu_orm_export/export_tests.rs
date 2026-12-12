use super::*;
use std::sync::atomic::AtomicUsize;
use texturecraft_compose::{BakedMaps, Composite, SeamPaddingInput};
use texturecraft_core::{BakedMap, Channel, ChannelFormat, Project, TextureSet, UvPaddingMode};
use texturecraft_formats::export::{ExportInput, ExportOptions, Padding, list_outputs, render_planned_maps_with_device};
use texturecraft_geom::{NO_TRI, TrianglePartition, UvSeam, UvSeamSide, glam::Vec2, primitives};

struct CountPacks {
    device: GpuOrmExport,
    succeeded: AtomicUsize,
}

impl OrmExportDevice for CountPacks {
    fn pack_orm(&self, input: OrmExport<'_>) -> Option<Vec<u8>> {
        let bytes = self.device.pack_orm(input)?;
        self.succeeded.fetch_add(1, Ordering::Relaxed);
        Some(bytes)
    }
}

#[test]
fn orm_export_streams_the_same_png_with_coverage_seam_padding_or_device_fallback() {
    let Some(headless) = crate::headless::Headless::for_required_tests() else { return };
    let gpu = CountPacks { device: GpuOrmExport::new(headless.device.clone(), headless.queue.clone()), succeeded: 0.into() };
    const RES: u32 = 1024;
    let channels = [Channel::AmbientOcclusion, Channel::Roughness, Channel::Metallic];
    let mut set = TextureSet::new("Body", 0, RES);
    set.channels = channels.into_iter().map(|c| (c, ChannelFormat::default_for(c))).collect();
    set.baked.insert(BakedMap::AmbientOcclusion);
    set.uv_padding = UvPaddingMode::Space3d;
    let mut project = Project::new("ORM export", "builtin:plane");
    project.texture_sets.push(set);
    let mut composite = Composite::new(&channels, RES);
    let roughness = composite.channels.get_mut(&Channel::Roughness).unwrap();
    let triangles: Vec<_> = (0..RES * RES)
        .map(|p| match p % RES {
            4..=11 => 0,
            20..=27 => 1,
            _ => NO_TRI,
        })
        .collect();
    let coverage: Vec<_> = triangles.iter().map(|&id| id != NO_TRI).collect();
    for y in 0..RES {
        for x in 4..28 {
            roughness.set(x, y, &[if x < 16 { 13107 } else { 52428 }]);
        }
    }
    let at = |x, y| Vec2::new(x, y) / RES as f32;
    let left = UvSeamSide { triangle: 0, start: at(12.0, 0.0), end: at(12.0, RES as f32), interior: at(4.0, 0.0) };
    let right = UvSeamSide { triangle: 1, start: at(20.0, 0.0), end: at(20.0, RES as f32), interior: at(28.0, 0.0) };
    let mesh = primitives::plane(1.0, 1);
    let partition = TrianglePartition::new(&mesh, 0, |_, _| Vec::<u32>::new());
    let seams = SeamPaddingInput::new(vec![UvSeam { sides: [left, right] }], &triangles, partition);
    let baked = BakedMaps { resolution: RES, maps: [(BakedMap::AmbientOcclusion, Arc::new(vec![0.4; coverage.len()]))].into() };
    let input = ExportInput { project: &project, ts: 0, composite: &composite, baked: &baked, coverage: &coverage, seams: Some(&seams), mesh_name: "plane" };
    let mut preset = texturecraft_formats::builtin_preset("glTF PBR Metal Roughness").unwrap();
    preset.maps.retain(|map| map.file.contains("OcclusionRoughnessMetallic"));
    assert_eq!(preset.maps.len(), 1);
    let mut options = ExportOptions::new(preset);
    let render = |options: &ExportOptions, device: Option<&dyn OrmExportDevice>| {
        let plans = list_outputs(&project, 0, "plane", options).unwrap();
        let mut files = Vec::new();
        render_planned_maps_with_device(&input, options, plans, 0, device, &mut |batch| {
            files.extend(batch);
            Ok(())
        })
        .unwrap();
        assert_eq!(files.len(), 1);
        files.remove(0)
    };
    for padding in [Padding::None, Padding::DilationDefault(4)] {
        options.padding = padding;
        let reference = render(&options, None);
        let before = gpu.succeeded.load(Ordering::Relaxed);
        assert_eq!(render(&options, Some(&gpu)), reference);
        assert_eq!(gpu.succeeded.load(Ordering::Relaxed), before + 1);
        let rgb = image::load_from_memory(&reference.bytes).unwrap().to_rgb8();
        let near = rgb.get_pixel(8, 30);
        let across = rgb.get_pixel(13, 30);
        let far = rgb.get_pixel(24, 30);
        assert_ne!(near, far);
        if padding == Padding::None {
            assert_eq!(across.0, [0; 3]);
        } else {
            assert_eq!(across, far);
            assert_eq!(rgb.get_pixel(100, 30).0, [255, 128, 0]);
        }
    }
    gpu.device.set_memory_budget(1);
    assert_eq!(render(&options, Some(&gpu)), render(&options, None));
    assert_eq!(gpu.succeeded.load(Ordering::Relaxed), 2);
}
