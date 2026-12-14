//! Step 19.1. Run in release mode on an idle machine with a native adapter.
//! cargo test --release -p grid4d-render --lib sculpt_budget -- --ignored --nocapture

use std::time::{Duration, Instant};

use glam::Vec3;
use grid4d_geom::{Smoothing, primitives};
use grid4d_scene::MeshHandle;

use super::{Part, upload};
use crate::{TessellationScratch, tessellate};

#[test]
#[ignore = "timing on one million quads, needs a GPU"]
fn sculpt_budget() -> Result<(), Box<dyn std::error::Error>> {
    let instance = wgpu::Instance::default();
    let adapter = pollster::block_on(instance.request_adapter(&wgpu::RequestAdapterOptions {
        power_preference: wgpu::PowerPreference::HighPerformance,
        ..Default::default()
    }))?;
    let info = adapter.get_info();
    println!("{} ({:?})", info.name, info.backend);
    let (device, queue) = pollster::block_on(adapter.request_device(&wgpu::DeviceDescriptor::default()))?;

    let base = MeshHandle::new(primitives::plane(1000.0, 1000.0, 1000, 1000));
    let mut scratch = TessellationScratch::default();
    let mut vertices = Vec::new();
    let mut indices = Vec::new();
    let mut samples = Vec::new();

    for pass in 0..=5 {
        // PointEdit's mesh branch, one selected point. A new handle each
        // time forces the first pick and surface upload to do the full work.
        let start = Instant::now();
        let moved = {
            let mut points = base.mesh().points().to_vec();
            let centre = points.len() / 2;
            points[centre].y += 0.1;
            base.with_points(&points)
        };
        let drag = start.elapsed();

        let start = Instant::now();
        let hit = moved.raycast(Vec3::new(0.1, 50.0, 0.1), -Vec3::Y);
        let bvh = start.elapsed();
        assert!(hit.is_some());

        let start = Instant::now();
        tessellate(
            moved.mesh(),
            Smoothing::Smooth,
            None,
            false,
            &mut scratch,
            &mut vertices,
            &mut indices,
        );
        let surface = start.elapsed();
        assert_eq!((vertices.len(), indices.len()), (4_000_000, 6_000_000));

        let start = Instant::now();
        let part = upload(&device, "grid4d.mesh", &vertices, &indices);
        queue.submit([]);
        device.poll(wgpu::PollType::wait_indefinitely())?;
        let transfer = start.elapsed();
        assert!(matches!(part, Part::Ready(_)));
        if pass != 0 {
            samples.push([drag, bvh, surface, transfer]);
        }
    }

    println!("Median of five after warm-up, one million quads");
    for (column, label) in ["Point edit", "First pick (BVH)", "Tessellate", "Upload and wait"]
        .iter()
        .enumerate()
    {
        let mut times: Vec<Duration> = samples.iter().map(|s| s[column]).collect();
        times.sort_unstable();
        println!("{label}: {:.2} ms", times[times.len() / 2].as_secs_f64() * 1000.0);
    }
    Ok(())
}

/// One brush refresh at a fixed zoom, then a release with no new dabs.
/// Include page construction, normal evaluation and submission in patch.
#[test]
#[ignore = "timing on 1.5 million quads, needs a GPU"]
fn sculpt_patch_and_handover() -> Result<(), Box<dyn std::error::Error>> {
    use super::{DrawKey, UvKey, ViewportRenderer, ViewportTarget};
    use grid4d_eval::{MeshKey, Shading};
    use grid4d_geom::sculpt::{PAGE, Settings, Surface};
    let instance = wgpu::Instance::default();
    let adapter = pollster::block_on(instance.request_adapter(&wgpu::RequestAdapterOptions {
        power_preference: wgpu::PowerPreference::HighPerformance,
        ..Default::default()
    }))?;
    let mut desc = wgpu::DeviceDescriptor::default();
    desc.required_limits.max_buffer_size = adapter.limits().max_buffer_size.min(512 << 20);
    let (device, queue) = pollster::block_on(adapter.request_device(&desc))?;
    println!("{} {:?}", adapter.get_info().name, adapter.get_info().backend);
    let target = ViewportTarget::new(&device, [64, 64], 1);
    let mut renderer = ViewportRenderer::new(&device, &target.config());
    let base = MeshHandle::new(primitives::cube(Vec3::splat(500.), [500; 3]));
    assert_eq!(base.mesh().face_count(), 1_500_000);
    let mut surface = Surface::new(base.mesh().clone());
    let shading = Shading::default();
    let key = DrawKey {
        sculpt: true,
        mesh: MeshKey::Polygon(base.id()),
        shading,
        boxed: false,
        uvs: UvKey::Own,
        tangents: false,
    };
    renderer.set_sculpt_target(Some(base.id()));
    renderer.patch_mesh(&device, &queue, &base, shading, &surface, None);
    let buffer = renderer.meshes[&key].faces.get().ok_or("no faces")?.vertices.clone();
    queue.submit([]);
    device.poll(wgpu::PollType::wait_indefinitely())?;
    for radius in [25., 50., 100.] {
        let settings = Settings {
            radius,
            ..Settings::default()
        };
        let mut elapsed = Vec::new();
        for pass in 0..=7 {
            let start = Instant::now();
            let at = surface.hit(Vec3::Y * 500., -Vec3::Y).ok_or("no hit")?;
            surface.dab(at, settings.dab(None, false, false));
            let cpu = start.elapsed();
            renderer.patch_mesh(&device, &queue, &base, shading, &surface, None);
            queue.submit([]);
            let total = start.elapsed();
            device.poll(wgpu::PollType::wait_indefinitely())?;
            if pass > 0 {
                elapsed.push((total, cpu));
            }
            if pass == 7 {
                elapsed.sort_unstable();
                let (total, cpu) = elapsed[3];
                let pages = surface.corner_pages().len();
                println!(
                    "radius {radius} cm, {} points, {pages} pages ({} bytes), CPU {cpu:?}, patch {:?}, total {total:?}",
                    surface.changed().count(),
                    pages * PAGE * size_of::<crate::Vertex>(),
                    total - cpu
                );
            }
            surface.clear_pages();
            surface.finish(true);
            renderer.patch_mesh(&device, &queue, &base, shading, &surface, None);
            queue.submit([]);
            device.poll(wgpu::PollType::wait_indefinitely())?;
            surface.clear_pages();
        }
    }
    let start = Instant::now();
    let adopted = MeshHandle::new(surface.mesh().clone());
    renderer.patch_mesh(&device, &queue, &base, shading, &surface, Some(adopted.id()));
    println!("Adopt positions and re-key {:?}", start.elapsed());
    assert!(!renderer.meshes.contains_key(&key));
    let new_key = DrawKey {
        mesh: MeshKey::Polygon(adopted.id()),
        ..key
    };
    assert_eq!(
        &buffer,
        &renderer.meshes[&new_key].faces.get().ok_or("faces lost")?.vertices
    );
    Ok(())
}
