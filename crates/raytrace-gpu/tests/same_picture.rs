//! The graphics card and the processor render the same picture: the same
//! paths with the same random numbers, so pixels differ by rounding alone
//! but for the few paths it sends another way. They need a card:
//!
//! ```text
//! cargo test --release -p grid4d-raytrace-gpu --test same_picture -- --ignored
//! ```
//!
//! `GRID4D_GPU` picks another than the fastest: `vulkan`, `dx12` or `metal`,
//! with `software` or `economical` after it (`dx12 software`).

#![allow(clippy::unwrap_used, reason = "test code")]

use glam::Vec3;
use grid4d_eval::EvaluatedScene;
use grid4d_raytrace::{
    CameraProjection, Image, Pictures, RenderCamera, RenderControl, RenderOptions, RenderScene, Texturing, ThinLens,
    pack::Unsupported, render,
};
use grid4d_raytrace_gpu::{Choice, GpuError, GpuRenderer};
use grid4d_scene::{
    AreaShape, Document, LightDetails, LightShadow, LightType, LinkMode, Linking, Material, MaterialTag, Node, NodeId,
    ObjectKind, Sky, Tag, Transform,
};

#[path = "../../raytrace/examples/shared/scenes.rs"]
#[allow(dead_code, reason = "shared with the examples")]
mod scenes;

fn card() -> GpuRenderer {
    let wanted = std::env::var("GRID4D_GPU").unwrap_or_default();
    let has = |word: &str| wanted.split_whitespace().any(|w| w == word);
    let backends = if has("vulkan") {
        Some(wgpu::Backends::VULKAN)
    } else if has("dx12") {
        Some(wgpu::Backends::DX12)
    } else if has("metal") {
        Some(wgpu::Backends::METAL)
    } else {
        None
    };
    let choice = if has("software") {
        Choice::Software
    } else if has("economical") {
        Choice::Economical
    } else {
        Choice::Fastest
    };
    let card = match backends {
        Some(backends) => GpuRenderer::new(choice, backends),
        None => GpuRenderer::find(choice),
    }
    .unwrap();
    println!("{}", card.name());
    card
}

/// The average of the pictures' linear values.
fn mean(image: &Image) -> f64 {
    let values = image.pixels.iter().flat_map(|p| p.iter().take(3));
    values.map(|&v| f64::from(v)).sum::<f64>() / (image.pixels.len() * 3) as f64
}

/// At most this share of the pixels (percent) more than 2 levels of 255
/// apart: 20 times what was measured, a fifteenth of what a glass shadow
/// without its tint gave.
const OFF: f64 = 0.2;
/// At most this much brighter or darker on average (a share).
const BRIGHTER: f64 = 0.0005;

/// Both pictures of `scene`, compared.
fn assert_same(scene: &RenderScene, camera: &RenderCamera, options: &RenderOptions, name: &str) {
    let expected = render(scene, camera, options);
    let card = card();
    let got = card
        .render(scene, camera, options, &RenderControl::default())
        .unwrap()
        .image;
    let (a, b) = (got.to_rgb8(), expected.to_rgb8());
    let apart = a
        .as_chunks::<3>()
        .0
        .iter()
        .zip(b.as_chunks::<3>().0)
        .filter(|(x, y)| x.iter().zip(*y).any(|(x, y)| x.abs_diff(*y) > 2))
        .count() as f64
        / expected.pixels.len() as f64
        * 100.0;
    let brighter = mean(&got) / mean(&expected) - 1.0;
    println!(
        "{name}: {apart:.2} % off, {:+.3} % brighter, {:.3} apart",
        brighter * 100.0,
        scenes::rmse(&got, &expected)
    );
    assert!(apart <= OFF, "{name}: {apart:.2} % of the pixels differ");
    assert!(brighter.abs() < BRIGHTER, "{name}: {:+.3} % brighter", brighter * 100.0);
    // Coverage too: which samples met a surface.
    let covered = |image: &Image| image.pixels.iter().map(|p| f64::from(p[3])).sum::<f64>();
    assert!((covered(&got) - covered(&expected)).abs() < 1.0, "{name}: coverage");
}

fn budget_scene(make: fn() -> scenes::Scene) {
    let scene = make();
    let built = scenes::build(&scene, 16.0 / 9.0);
    let options = scenes::options(&scene, 320, 180, 16, 3);
    assert_same(&built, &scene.camera, &options, scene.name);
}

#[test]
#[ignore = "needs a graphics card"]
fn the_demo_scene() {
    budget_scene(scenes::demo);
}

#[test]
#[ignore = "needs a graphics card"]
fn glass_metal_coat_and_a_glowing_panel() {
    budget_scene(scenes::studio);
}

#[test]
#[ignore = "needs a graphics card"]
fn a_room_lit_by_bounces() {
    budget_scene(scenes::interior);
}

#[test]
#[ignore = "needs a graphics card"]
fn a_million_triangles() {
    budget_scene(scenes::dense);
}

fn build(doc: &Document, camera: RenderCamera) -> RenderScene {
    let mut evaluated = EvaluatedScene::for_render();
    evaluated.update(&doc.scene);
    RenderScene::textured(
        &evaluated,
        &Texturing {
            materials: doc.scene.materials(),
            pictures: &Pictures::new(),
            camera,
            aspect: 16.0 / 9.0,
            cameras: &[],
            displacement_budget: 1_000_000,
        },
    )
}

fn add(doc: &mut Document, kind: ObjectKind, at: Vec3, edit: impl FnOnce(&mut Material)) -> NodeId {
    let mut material = Material::new("Material");
    material.color = [0.6, 0.6, 0.6];
    material.roughness = 0.6;
    edit(&mut material);
    let id = doc.scene.materials_mut().insert(material);
    let mut node = Node::new("Object", kind).with_position(at);
    node.data.tags = vec![Tag::Material(MaterialTag::new(Some(id)))];
    doc.scene.insert(node)
}

fn sphere(radius: f32) -> ObjectKind {
    ObjectKind::Sphere { radius, segments: 32 }
}

/// Every kind of light with every shape and shadow, one of them not lighting
/// an object, over a floor, glass, coated plastic and a cut-out ball.
fn every_light() -> (RenderScene, RenderCamera, RenderOptions) {
    let mut doc = Document::new("lights");
    let floor = ObjectKind::Plane {
        width: 900.0,
        depth: 900.0,
        width_segments: 1,
        depth_segments: 1,
    };
    add(&mut doc, floor, Vec3::ZERO, |_| {});
    let red = add(&mut doc, sphere(45.0), Vec3::new(-110.0, 45.0, 20.0), |m| {
        m.color = [0.7, 0.1, 0.08];
        m.clearcoat = 0.8;
    });
    add(&mut doc, sphere(40.0), Vec3::new(0.0, 40.0, 60.0), |m| {
        m.color = [0.85, 0.95, 0.9];
        m.roughness = 0.1;
        m.transmission = 0.9;
    });
    add(&mut doc, sphere(50.0), Vec3::new(110.0, 50.0, 0.0), |m| {
        m.color = [0.9, 0.7, 0.35];
        m.roughness = 0.25;
        m.metallic = 1.0;
    });
    // In front of everything, but not there.
    add(&mut doc, sphere(60.0), Vec3::new(40.0, 60.0, 150.0), |m| {
        m.opacity = 0.0
    });
    let mut light = |light_type, details: LightDetails, shadow, intensity, linking, transform| {
        let kind = ObjectKind::Light {
            color: [1.0, 0.95, 0.9],
            intensity,
            light_type,
            details,
            shadow,
            linking,
            group: String::new(),
        };
        doc.scene.insert(Node::new("Light", kind).with_transform(transform));
    };
    let at = |x: f32, y: f32, z: f32| Transform::from_position(Vec3::new(x, y, z));
    let plain = LightDetails::default();
    let area = |shape, size, visible, two_sided| LightDetails {
        area_shape: shape,
        area_size: size,
        area_visible: visible,
        two_sided,
        ..plain
    };
    let open = Linking::default;
    light(
        LightType::Omni,
        plain,
        LightShadow::ShadowMaps,
        0.15,
        open(),
        at(-200.0, 300.0, 200.0),
    );
    light(
        LightType::Spot,
        plain,
        LightShadow::Raytraced,
        0.3,
        Linking {
            mode: LinkMode::Exclude,
            objects: vec![red],
        },
        at(0.0, 400.0, 100.0).with_rotation_deg(Vec3::new(0.0, -75.0, 0.0)),
    );
    light(
        LightType::Infinite,
        plain,
        LightShadow::Area,
        0.15,
        open(),
        at(0.0, 0.0, 0.0).with_rotation_deg(Vec3::new(40.0, -50.0, 0.0)),
    );
    let turned = at(-300.0, 150.0, 0.0).with_rotation_deg(Vec3::new(-90.0, 0.0, 0.0));
    light(
        LightType::Area,
        area(AreaShape::Rectangle, [160.0, 100.0], true, true),
        LightShadow::Area,
        0.2,
        open(),
        turned,
    );
    light(
        LightType::Area,
        area(AreaShape::Disc, [90.0, 90.0], false, false),
        LightShadow::Area,
        0.2,
        open(),
        at(150.0, 350.0, 0.0).with_rotation_deg(Vec3::new(0.0, -90.0, 0.0)),
    );
    light(
        LightType::Area,
        area(AreaShape::Sphere, [30.0, 30.0], true, false),
        LightShadow::Area,
        0.05,
        Linking {
            mode: LinkMode::Exclude,
            objects: vec![red],
        },
        at(210.0, 60.0, -120.0),
    );
    light(
        LightType::Area,
        area(AreaShape::Tube, [8.0, 160.0], true, false),
        LightShadow::None,
        0.05,
        open(),
        at(0.0, 15.0, -160.0).with_rotation_deg(Vec3::new(90.0, 0.0, 0.0)),
    );
    let camera = RenderCamera::framing(Vec3::new(-200.0, 0.0, -160.0), Vec3::new(220.0, 110.0, 120.0), 0.75);
    let options = RenderOptions {
        width: 320,
        height: 180,
        samples: 16,
        bounces: 3,
        ..RenderOptions::default()
    };
    (build(&doc, camera), camera, options)
}

#[test]
#[ignore = "needs a graphics card"]
fn every_kind_of_light() {
    let (scene, camera, options) = every_light();
    assert_same(&scene, &camera, &options, "lights");
}

#[test]
#[ignore = "needs a graphics card"]
fn a_parallel_camera_a_region_and_no_scene() {
    let (scene, _, options) = every_light();
    let camera = RenderCamera::still(
        glam::Mat4::from_translation(Vec3::new(0.0, 60.0, 400.0)),
        CameraProjection::Parallel { half_height: 120.0 },
    );
    let region = RenderOptions {
        region: Some([33, 20, 250, 131]),
        clamp_indirect: false,
        ..options
    };
    assert_same(&scene, &camera, &region, "parallel, region");
    let empty = build(&Document::new("nothing"), camera);
    let image = card()
        .render(&empty, &camera, &options, &RenderControl::default())
        .unwrap()
        .image;
    assert!(
        image.pixels.iter().all(|p| *p == [0.0; 4]),
        "an empty scene is transparent"
    );
}

/// Opening a card loads its driver, which is not safe to do twice at once.
#[test]
#[ignore = "needs a graphics card"]
fn cards_open_side_by_side() {
    for _ in 0..4 {
        let threads: Vec<_> = (0..6).map(|_| std::thread::spawn(card)).collect();
        for thread in threads {
            assert!(!thread.join().unwrap().name().is_empty());
        }
    }
}

/// What has no packed form is said, not rendered wrong.
#[test]
fn what_the_card_cannot_render_yet_is_refused() {
    let mut doc = Document::new("refused");
    add(&mut doc, sphere(50.0), Vec3::ZERO, |m| m.subsurface = 0.5);
    let camera = RenderCamera::framing(Vec3::splat(-50.0), Vec3::splat(50.0), 0.75);
    let options = RenderOptions::default();
    let refused = |doc: &Document, camera: &RenderCamera| build(doc, *camera).packed(camera, &options).err();
    assert_eq!(refused(&doc, &camera), Some(Unsupported::Subsurface));
    let mut doc = Document::new("sky");
    assert_eq!(refused(&doc, &camera), None);
    let lens = RenderCamera {
        lens: Some(ThinLens {
            radius: 1.0,
            focus_distance: 100.0,
            blades: 0,
            rotation: 0.0,
        }),
        ..camera
    };
    assert_eq!(refused(&doc, &lens), Some(Unsupported::DepthOfField));
    let moving = RenderCamera {
        end: Some(camera.world),
        ..camera
    };
    assert_eq!(refused(&doc, &moving), Some(Unsupported::MotionBlur));
    doc.scene.insert(Node::new("Sky", ObjectKind::Sky(Sky::default())));
    assert_eq!(refused(&doc, &camera), Some(Unsupported::Environment));
    assert_eq!(
        GpuError::from(Unsupported::Environment).to_string(),
        "not rendered on the graphics card yet: Environment"
    );
}
