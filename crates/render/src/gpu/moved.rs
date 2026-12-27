//! A mesh that changes shape keeps its buffers on the card (D84): the picture
//! must be the one a renderer seeing that shape for the first time draws.
//! cargo test -p grid4d-render --lib moved -- --ignored

use std::error::Error;

use glam::Vec3;
use grid4d_eval::{EvaluatedScene, MeshKey};
use grid4d_geom::{Component, primitives};
use grid4d_scene::{
    Axis, Curve, Document, Influence, Joint, Key, MeshHandle, Node, NodeId, ObjectKind, ObjectKindTag, Param, Tag,
    Track, Weights,
};

use super::{Part, ViewportRenderer, ViewportTarget};
use crate::{DisplayMode, DisplayStyle, FrameData, OrbitCamera, ShadingMode};

const SIZE: u32 = 256;

/// A tube bent by three joints over frames 0 to 90.
fn tube() -> Document {
    let mut doc = Document::new("Tube");
    let mesh = primitives::cylinder(25.0, 200.0, 24, 20);
    let mut above: Option<NodeId> = None;
    let mut influences = Vec::new();
    for i in 0..3u8 {
        let mut joint = Node::new("Joint", ObjectKind::Joint(Joint::default()));
        joint.data.transform.position = Vec3::Y * if i == 0 { -100.0 } else { 70.0 };
        joint.data.tracks.push(Track {
            param: Param::Rotation(Axis::Y),
            curve: Curve::from_keys([Key::new(0.0, 0.0), Key::new(90.0, 0.8)]),
        });
        let id = match above {
            Some(above) => doc.scene.insert_child(above, joint).unwrap(),
            None => doc.scene.insert(joint),
        };
        above = Some(id);
        let along = f32::from(i) * 70.0 - 100.0;
        let weight = |p: &Vec3| (1.0 - (p.y - along).abs() / 100.0).max(0.0);
        influences.push(Influence {
            object: Some(id),
            bind: glam::Mat4::from_translation(Vec3::Y * -along),
            weights: mesh.points().iter().map(weight).collect::<Vec<_>>().as_slice().into(),
            locked: false,
        });
    }
    let mut bound = Node::new("Bound", ObjectKind::polygon(MeshHandle::new(mesh)));
    bound.data.tags = vec![Tag::Weights(Weights::new(influences).into())];
    let bound = doc.scene.insert(bound);
    let skin = Node::new("Skin", ObjectKindTag::Skin.default_kind());
    doc.scene.insert_child(bound, skin).unwrap();
    doc
}

fn pixels(device: &wgpu::Device, queue: &wgpu::Queue, target: &ViewportTarget) -> Result<Vec<u8>, Box<dyn Error>> {
    let readback = device.create_buffer(&wgpu::BufferDescriptor {
        label: None,
        size: u64::from(SIZE * SIZE * 4),
        usage: wgpu::BufferUsages::COPY_DST | wgpu::BufferUsages::MAP_READ,
        mapped_at_creation: false,
    });
    let mut encoder = device.create_command_encoder(&Default::default());
    encoder.copy_texture_to_buffer(
        target.view().texture().as_image_copy(),
        wgpu::TexelCopyBufferInfo {
            buffer: &readback,
            layout: wgpu::TexelCopyBufferLayout {
                offset: 0,
                bytes_per_row: Some(SIZE * 4),
                rows_per_image: None,
            },
        },
        target.view().texture().size(),
    );
    queue.submit([encoder.finish()]);
    let (send, received) = std::sync::mpsc::channel();
    readback.slice(..).map_async(wgpu::MapMode::Read, move |status| {
        let _ = send.send(status);
    });
    device.poll(wgpu::PollType::wait_indefinitely())?;
    received.recv()??;
    Ok(readback.slice(..).get_mapped_range()?.to_vec())
}

/// The vertex buffers of the moving mesh's faces.
fn buffers(renderer: &ViewportRenderer) -> Vec<wgpu::Buffer> {
    let polygons = renderer
        .meshes
        .iter()
        .filter(|(key, _)| matches!(key.mesh, MeshKey::Polygon(_)));
    polygons
        .filter_map(|(_, mesh)| match &mesh.faces {
            Part::Ready(faces) => Some(faces.vertices.clone()),
            Part::NotBuilt | Part::Empty => None,
        })
        .collect()
}

#[test]
#[ignore = "draws on a native viewport adapter"]
fn a_moving_mesh_keeps_its_buffers_and_draws_what_a_new_one_does() -> Result<(), Box<dyn Error>> {
    let instance = wgpu::Instance::default();
    let adapter = pollster::block_on(instance.request_adapter(&wgpu::RequestAdapterOptions::default()))?;
    let (device, queue) = pollster::block_on(adapter.request_device(&wgpu::DeviceDescriptor::default()))?;
    println!("{}", adapter.get_info().name);
    let doc = tube();
    let mut evaluated = EvaluatedScene::new();
    let camera = OrbitCamera::default();
    for (shading, style) in [
        (ShadingMode::GouraudLines, DisplayStyle::Wireframe),
        (ShadingMode::Lines, DisplayStyle::Wireframe),
        (ShadingMode::Gouraud, DisplayStyle::Box),
    ] {
        let mut target = ViewportTarget::new(&device, [SIZE, SIZE], 1);
        let mut playing = ViewportRenderer::new(&device, &target.config());
        let mut seen: Vec<wgpu::Buffer> = Vec::new();
        let mut last = Vec::new();
        for frame in (0..=90).step_by(10) {
            evaluated.set_frame(f64::from(frame));
            evaluated.update(&doc.scene);
            let mut data = FrameData::new();
            data.display = DisplayMode { shading, style };
            data.set_camera(&camera, 1.0);
            data.extract_with_materials(&evaluated, Some(doc.scene.materials()), |_| false);
            data.extract_components(&evaluated, None::<(NodeId, Component)>, &[], None);
            playing.render(&device, &queue, &data, &mut target);
            let drawn = pixels(&device, &queue, &target)?;
            for buffer in buffers(&playing) {
                if !seen.contains(&buffer) {
                    seen.push(buffer);
                }
            }
            let mut fresh = ViewportRenderer::new(&device, &target.config());
            fresh.render(&device, &queue, &data, &mut target);
            let expected = pixels(&device, &queue, &target)?;
            let apart = drawn.iter().zip(&expected).filter(|(a, b)| a != b).count();
            assert_eq!(apart, 0, "{shading:?} {style:?}, frame {frame}: {apart} values differ");
            assert_ne!(drawn, last, "{shading:?} {style:?}: it moves");
            last = drawn;
        }
        if style == DisplayStyle::Wireframe {
            assert!(seen.len() <= 2, "{shading:?}: {} buffers for ten shapes", seen.len());
        }
    }
    Ok(())
}
