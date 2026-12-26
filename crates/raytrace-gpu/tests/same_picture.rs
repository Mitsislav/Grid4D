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
//! `GRID4D_PICTURES=<folder>` keeps both pictures of each scene there.

#![allow(clippy::unwrap_used, reason = "test code")]

use std::{
    sync::Arc,
    time::{Duration, Instant},
};

use glam::Vec3;
use grid4d_eval::EvaluatedScene;
use grid4d_raytrace::{
    Adaptive, CameraProjection, Image, Pictures, Progressive, RenderCamera, RenderControl, RenderOptions, RenderScene,
    Texturing, denoise,
    proof::{self, Apart},
    render,
};
use grid4d_raytrace_gpu::{Choice, GpuError, GpuRenderer};
use grid4d_scene::{
    Channel, Document, Material, MaterialTag, Node, NodeId, ObjectKind, ObjectKindTag, Pass, Passes, Tag,
};

#[path = "../../raytrace/examples/shared/scenes.rs"]
#[allow(dead_code, reason = "shared with the examples")]
mod scenes;
#[path = "../../raytrace/tests/shared/mod.rs"]
#[allow(dead_code, reason = "shared with the reference pictures")]
mod shared;

fn card() -> Arc<GpuRenderer> {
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
    println!("{} ({})", card.name(), card.backend());
    card
}

/// The processor's picture and the card's, gathering `passes` (and what the
/// denoiser needs), the card's taking `step` samples at a time.
fn both(
    scene: &RenderScene,
    camera: &RenderCamera,
    options: &RenderOptions,
    passes: Passes,
    denoised: bool,
    step: u32,
) -> (Image, Image) {
    let empty = || {
        let picture = Progressive::with_passes(options, passes, scene);
        if denoised { picture.with_denoising() } else { picture }
    };
    let mut expected = empty();
    expected.add_samples(scene, camera, options, u32::MAX, &RenderControl::default());

    let card = card();
    let (mut got, control) = (empty(), RenderControl::default());
    let mut frame = card.frame(scene, camera, options, &got).unwrap();
    while !got.is_complete(options) {
        assert!(frame.add_samples(&mut got, options, step, &control).unwrap());
    }
    let work = options.pixel_count() * u64::from(options.samples);
    assert_eq!(control.progress(), work, "every pixel's samples count, taken or saved");
    (got.image(), expected.image())
}

/// Both pictures of `scene`, compared.
fn assert_same(scene: &RenderScene, camera: &RenderCamera, options: &RenderOptions, name: &str) {
    let (got, expected) = both(scene, camera, options, Passes::NONE, false, u32::MAX);
    if let Some(folder) = std::env::var_os("GRID4D_PICTURES").map(std::path::PathBuf::from) {
        scenes::save(&expected, &folder.join(format!("{name}-processor.png"))).unwrap();
        scenes::save(&got, &folder.join(format!("{name}-card.png"))).unwrap();
    }
    assert_apart(&got, &expected, name);
}

fn assert_apart(got: &Image, expected: &Image, name: &str) {
    let apart = Apart::of(got, expected);
    println!(
        "{name}: {:.2} % off, {:+.3} % brighter, {:.2} % of a pass, {:.3} apart",
        apart.off * 100.0,
        apart.brighter * 100.0,
        apart.passes * 100.0,
        scenes::rmse(got, expected)
    );
    assert!(apart.is_rounding(), "{name}: {apart:?}");
    // Coverage too: which samples met a surface.
    let covered = |image: &Image| image.pixels.iter().map(|p| f64::from(p[3])).sum::<f64>();
    assert!((covered(got) - covered(expected)).abs() < 1.0, "{name}: coverage");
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

/// The scene a card is tried with, larger and with every sample.
fn every_light() -> (RenderScene, RenderCamera, RenderOptions) {
    let (scene, camera, options) = proof::scene();
    let options = RenderOptions {
        width: 320,
        height: 180,
        adaptive: None,
        ..options
    };
    (scene, camera, options)
}

#[test]
#[ignore = "needs a graphics card"]
fn every_kind_of_light() {
    let (scene, camera, options) = every_light();
    assert_same(&scene, &camera, &options, "lights");
}

#[test]
#[ignore = "needs a graphics card"]
fn large_pictures_and_leaves_cut_out() {
    budget_scene(scenes::pictured);
}

/// The reference picture of materials: tiles, planks from the sides of a box
/// under a label with holes, a bump picture under a clear coat, glass.
#[test]
#[ignore = "needs a graphics card"]
fn the_textured_reference() {
    let (mut doc, pictures) = shared::textured_scene();
    // The glass block stands in the floor's plane there: which of the two a
    // ray meets first is a matter of rounding, on the processor as well.
    let block = doc
        .scene
        .iter()
        .find(|(_, node)| matches!(node.data.kind, ObjectKind::Cube { size, .. } if size.x < 100.0));
    let block = block.unwrap().0;
    doc.scene.get_mut(block).unwrap().data.transform.position.y += 0.5;
    let (scene, camera, options) = shared::textured_view(&doc, &pictures);
    let options = RenderOptions {
        width: 320,
        height: 180,
        ..options
    };
    assert_same(&scene, &camera, &options, "textured");
}

/// The pictures of a scene are copied once for all frames of a render.
#[test]
#[ignore = "needs a graphics card"]
fn pictures_stay_on_the_card_until_it_rests() {
    let (doc, pictures) = shared::textured_scene();
    let (scene, camera, options) = shared::textured_view(&doc, &pictures);
    let card = card();
    let copied = |scene: &RenderScene| {
        let picture = Progressive::new(&options);
        let frame = card.frame(scene, &camera, &options, &picture).unwrap();
        frame.timing().pictures
    };
    let first = copied(&scene);
    assert_eq!(first, (8 * 8 + 3 * 16 * 16) * 4);
    // The next frame's scene is another one, its pictures are not.
    let (next, ..) = shared::textured_view(&doc, &pictures);
    assert_eq!(copied(&next), 0);
    // Others take their place, and come back.
    assert_eq!(copied(&proof::scene().0), proof_bytes());
    assert_eq!(copied(&scene), first);
    card.rest();
    assert_eq!(copied(&scene), first);
}

/// One change after another, as in a Render View: only what is not the same is
/// copied, and the card's picture stays the processor's.
#[test]
#[ignore = "needs a graphics card"]
fn changes_one_after_another() {
    fn paint(doc: &mut Document, name: &str, edit: impl FnOnce(&mut Material)) {
        let id = doc.scene.materials().iter().find(|(_, m)| m.name == name).unwrap().0;
        edit(doc.scene.materials_mut().get_mut(id).unwrap());
    }
    fn nudge(doc: &mut Document, kind: ObjectKindTag, by: Vec3) {
        let (id, _) = doc.scene.iter().find(|(_, node)| node.data.kind.tag() == kind).unwrap();
        doc.scene.get_mut(id).unwrap().data.transform.position += by;
    }
    /// The most of the scene's tables that may be copied again (a Sky brings
    /// its table of where it is bright), and the change.
    type Change = (
        &'static str,
        f64,
        fn(&mut Document, &mut RenderCamera, &mut RenderOptions),
    );
    let changes: [Change; 9] = [
        ("the camera", 0.0, |_, camera, _| camera.world.w_axis.y += 40.0),
        ("the size", 0.0, |_, _, options| options.width = 176),
        ("a colour", 0.05, |doc, _, _| {
            paint(doc, "Ball", |m| m.color = [0.8, 0.3, 0.1])
        }),
        ("a clear one", 0.35, |doc, _, _| {
            paint(doc, "Ball", |m| m.transmission = 0.8)
        }),
        ("a light", 0.05, |doc, _, _| {
            let (id, _) = doc.scene.iter().find(|(_, n)| n.data.name == "Sun").unwrap();
            doc.scene.get_mut(id).unwrap().data.transform.rotation.x += 0.6;
        }),
        ("a glowing one", 0.35, |doc, _, _| {
            paint(doc, "Glass", |m| m.emission = [2.0, 1.0, 0.5])
        }),
        ("a picture's place", 0.05, |doc, _, _| {
            paint(doc, "Floor", |m| {
                m.map_mut(Channel::BaseColor).as_mut().unwrap().tiling = [2.0, 2.0]
            });
        }),
        ("a surround", 0.25, |doc, _, _| {
            doc.scene.insert(Node::new("Sky", ObjectKindTag::Sky.default_kind()));
        }),
        ("an object's place", 1.01, |doc, _, _| {
            nudge(doc, ObjectKindTag::Sphere, Vec3::new(0.0, 30.0, 20.0))
        }),
    ];
    let (mut doc, pictures) = shared::textured_scene();
    // The glass off the floor: where two surfaces lie in one place, rounding
    // decides which one a ray meets.
    let glass = doc
        .scene
        .iter()
        .find(|(_, n)| n.data.transform.position.x > 200.0)
        .unwrap()
        .0;
    doc.scene.get_mut(glass).unwrap().data.transform.position.y += 1.0;
    let card = card();
    let (mut scene, mut camera, mut options) = shared::textured_view(&doc, &pictures);
    let mut picture = Progressive::new(&options);
    let mut frame = card.frame(&scene, &camera, &options, &picture).unwrap();
    frame.answer_within(Duration::from_millis(15));
    let control = RenderControl::default();
    // What a frame left unfinished does not show in the next one.
    assert!(frame.add_samples(&mut picture, &options, 2, &control).unwrap());
    for (what, share, change) in changes {
        change(&mut doc, &mut camera, &mut options);
        if share > 0.0 {
            scene = shared::textured_view_after(&doc, &pictures, Some(scene.kept())).0;
        }
        picture = Progressive::new(&options);
        frame = frame.next(&scene, &camera, &options, &picture).unwrap();
        let all = card.frame(&scene, &camera, &options, &picture).unwrap().timing().tables;
        let timing = frame.timing();
        #[expect(clippy::cast_precision_loss, reason = "a share")]
        let copied = timing.tables as f64 / all as f64;
        println!("{what}: {:.1} % of {all} bytes copied", copied * 100.0);
        assert!(copied <= share && timing.pictures == 0, "{what}: {copied} {timing:?}");
        assert!(frame.add_samples(&mut picture, &options, u32::MAX, &control).unwrap());
        let (kept, anew) = (
            picture.image(),
            card.render(&scene, &camera, &options, &control).unwrap(),
        );
        // As if nothing had been there. (Samples are added up in the pieces a
        // dispatch takes, so their sum may be rounded otherwise.)
        let pairs = kept.pixels.iter().flatten().zip(anew.image.pixels.iter().flatten());
        let most = pairs.map(|(a, b)| (a - b).abs() / b.abs().max(1.0)).fold(0.0, f32::max);
        assert!(most < 1e-5, "{what}: {most:e} from one made anew");
        assert_apart(&kept, &render(&scene, &camera, &options), what);
    }
}

/// The bytes the pictures of the trial scene take.
fn proof_bytes() -> u64 {
    let (scene, camera, options) = proof::scene();
    let pictures = scene.packed(&camera, &options).pictures;
    pictures.iter().map(|picture| picture.words() * 4).sum()
}

/// A tube bent by the joints it is bound to.
#[test]
#[ignore = "needs a graphics card"]
fn a_bound_mesh() {
    let (doc, _) = shared::bent_scene();
    let camera = RenderCamera::framing(Vec3::splat(-90.0), Vec3::splat(90.0), 0.7);
    let options = RenderOptions {
        width: 320,
        height: 180,
        samples: 16,
        bounces: 3,
        ..RenderOptions::default()
    };
    assert_same(&build(&doc, camera), &camera, &options, "bound");
}

/// Bricks under a Sky, raised by their height picture, which then bends
/// nothing more.
#[test]
#[ignore = "needs a graphics card"]
fn displaced_bricks() {
    let (doc, pictures) = shared::bricks_scene();
    let camera = RenderCamera::framing(Vec3::new(-150.0, 0.0, -60.0), Vec3::new(150.0, 90.0, 120.0), 0.7);
    let mut evaluated = EvaluatedScene::for_render();
    evaluated.update(&doc.scene);
    let texturing = Texturing {
        materials: doc.scene.materials(),
        pictures: &pictures,
        camera,
        aspect: 16.0 / 9.0,
        cameras: &[],
        displacement_budget: 1_000_000,
    };
    let scene = RenderScene::textured(&evaluated, &texturing);
    assert!(scene.triangle_count() > 100_000);
    let options = RenderOptions {
        width: 320,
        height: 180,
        samples: 16,
        bounces: 3,
        ..RenderOptions::default()
    };
    assert_same(&scene, &camera, &options, "displaced");
}

/// A Sky and an Environment's picture as lights and background, through a lens,
/// from a camera that moves, with and without things that move: the scenes a
/// card is tried with, larger.
#[test]
#[ignore = "needs a graphics card"]
fn surroundings_a_lens_and_the_shutter() {
    for (sky, moving, name) in [
        (true, false, "sky"),
        (false, false, "environment"),
        (false, true, "environment, moving"),
        (true, true, "sky, moving"),
    ] {
        let (scene, camera, options) = proof::surrounded(sky, moving);
        let options = RenderOptions {
            width: 320,
            height: 180,
            ..options
        };
        assert_same(&scene, &camera, &options, name);
    }
}

/// An Environment without a picture, seen by a mirrored camera that turns.
#[test]
#[ignore = "needs a graphics card"]
fn grey_all_round_and_a_mirrored_camera() {
    let mut doc = Document::new("grey");
    add(&mut doc, sphere(50.0), Vec3::ZERO, |m| m.metallic = 0.5);
    let grey = ObjectKind::Environment(grid4d_scene::Environment::default());
    doc.scene.insert(Node::new("Grey", grey));
    let still = RenderCamera::framing(Vec3::splat(-60.0), Vec3::splat(60.0), 0.75);
    let turned = |angle: f32| still.world * glam::Mat4::from_rotation_y(angle);
    let mirrored = glam::Mat4::from_scale(Vec3::new(-1.0, 1.0, 1.0));
    let camera = RenderCamera {
        world: still.world * mirrored,
        end: Some(turned(0.4) * mirrored),
        ..still
    };
    let options = RenderOptions {
        width: 320,
        height: 180,
        samples: 16,
        bounces: 2,
        ..RenderOptions::default()
    };
    assert_same(&build(&doc, camera), &camera, &options, "grey, mirrored");
}

fn all_passes() -> Passes {
    Pass::ALL.into_iter().collect()
}

/// Light that is scattered inside: the scene a card is tried with, larger, and
/// a ball of wax so large that its walks end for good after many steps.
#[test]
#[ignore = "needs a graphics card"]
fn light_scattered_inside() {
    let (scene, camera, options) = proof::waxen();
    let larger = RenderOptions {
        width: 320,
        height: 180,
        ..options
    };
    assert_same(&scene, &camera, &larger, "wax");
    budget_scene(scenes::wax);
    let mut doc = Document::new("milk");
    let ball = |edit: fn(&mut Material), doc: &mut Document, x: f32| {
        add(doc, sphere(50.0), Vec3::new(x, 0.0, 0.0), |m| {
            m.color = [0.98, 0.98, 0.96];
            m.subsurface = 1.0;
            edit(m);
        })
    };
    ball(|m| m.subsurface_radius = [0.5, 0.4, 0.3], &mut doc, -60.0);
    // Nearly clear: most light flies straight through.
    ball(|m| m.subsurface_radius = [500.0, 200.0, 100.0], &mut doc, 60.0);
    let camera = RenderCamera::framing(Vec3::new(-110.0, -50.0, -50.0), Vec3::new(110.0, 50.0, 50.0), 0.75);
    assert_same(&build(&doc, camera), &camera, &larger, "milk");
}

/// Every pass at once, over every light, over wax, and over things that move, with Adaptive and in uneven steps: votes and sums go on
/// where they were.
#[test]
#[ignore = "needs a graphics card"]
fn all_passes_light_groups_and_ids() {
    let adaptive = Some(Adaptive {
        min_samples: 8,
        threshold: 0.05,
    });
    let trials = [
        (proof::scene(), "lights", 3),
        (proof::waxen(), "wax", 4),
        (proof::surrounded(true, true), "sky, moving", 1),
    ];
    for ((scene, camera, options), name, groups) in trials {
        let options = RenderOptions {
            width: 320,
            height: 180,
            samples: 32,
            adaptive,
            ..options
        };
        let (got, expected) = both(&scene, &camera, &options, all_passes(), false, 5);
        assert_eq!(got.passes.len(), 14 + groups, "{name}");
        // Only in the first scene nothing is around: no Background.
        for pass in &expected.passes {
            let empty = pass.values.iter().all(|&v| v == 0.0);
            assert_eq!(
                empty,
                name == "lights" && pass.name == "Background",
                "{name}: {}",
                pass.name
            );
        }
        assert_apart(&got, &expected, name);
        // The parts, and the groups, add up to the picture.
        for sum_of in [
            &["Group."][..],
            &["Emission", "Background", "Diffuse", "Specular", "Transmission"],
        ] {
            let parts = got
                .passes
                .iter()
                .filter(|p| sum_of.iter().any(|name| p.name.starts_with(name)));
            let sum: f64 = parts.flat_map(|p| &p.values).map(|&v| f64::from(v)).sum();
            let light = got
                .pixels
                .iter()
                .flat_map(|p| &p[..3])
                .map(|&v| f64::from(v))
                .sum::<f64>();
            assert!((sum / light - 1.0).abs() < 1e-4, "{name}: {sum} of {light}");
        }
    }
}

/// The denoiser's data and Adaptive where nothing stands still: depth and
/// normals are those of each sample's moment.
#[test]
#[ignore = "needs a graphics card"]
fn adaptive_sampling_of_things_that_move() {
    let (scene, camera, options) = proof::surrounded(true, true);
    let options = RenderOptions {
        width: 320,
        height: 180,
        samples: 64,
        adaptive: Some(Adaptive {
            min_samples: 16,
            threshold: 0.05,
        }),
        ..options
    };
    let (got, expected) = both(&scene, &camera, &options, data_passes(), true, 13);
    assert_apart(&got, &expected, "adaptive, moving");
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

fn data_passes() -> Passes {
    let mut passes = Passes::NONE;
    for pass in [Pass::Alpha, Pass::Depth, Pass::Normal, Pass::Albedo] {
        passes.set(pass, true);
    }
    passes
}

/// Adaptive sampling stops the same pixels, and what the denoiser needs is
/// the same, however the samples are cut into passes.
#[test]
#[ignore = "needs a graphics card"]
fn adaptive_sampling_passes_and_the_denoisers_data() {
    let (scene, camera, options) = every_light();
    let options = RenderOptions {
        samples: 64,
        adaptive: Some(Adaptive {
            min_samples: 16,
            threshold: 0.03,
        }),
        region: Some([10, 7, 301, 160]),
        ..options
    };
    let (mut got, mut expected) = both(&scene, &camera, &options, data_passes(), true, 7);
    assert_eq!(got.passes.len(), 4, "Alpha and the three");
    assert_apart(&got, &expected, "adaptive");
    let fewer = expected.sample_counts.iter().filter(|&&n| n > 0 && n < 64).count();
    assert!(fewer > 10_000, "{fewer} pixels stopped early");
    let differ = got.sample_counts.iter().zip(&expected.sample_counts);
    let differ = differ.filter(|(a, b)| a != b).count();
    println!("{fewer} pixels stopped early, {differ} at another count");
    assert!(differ < 58, "{differ} pixels stopped at another count");
    assert!(denoise(&mut got, 1.0) && denoise(&mut expected, 1.0));
    assert_apart(&got, &expected, "denoised");
}

/// A render that is stopped ends within a dispatch, and the next one is not
/// disturbed by it.
#[test]
#[ignore = "needs a graphics card"]
fn a_stopped_render() {
    let (scene, camera, options) = every_light();
    let options = RenderOptions {
        width: 1920,
        height: 1080,
        samples: 4096,
        ..options
    };
    let card = card();
    let control = Arc::new(RenderControl::default());
    let stopper = std::thread::spawn({
        let control = Arc::clone(&control);
        move || {
            while control.progress() == 0 {
                std::thread::sleep(Duration::from_millis(1));
            }
            control.cancel();
            Instant::now()
        }
    });
    let mut picture = Progressive::new(&options);
    let mut frame = card.frame(&scene, &camera, &options, &picture).unwrap();
    assert!(!frame.add_samples(&mut picture, &options, u32::MAX, &control).unwrap());
    let waited = stopper.join().unwrap().elapsed();
    assert!(waited < Duration::from_millis(500), "{waited:?}");
    drop(frame);
    let small = RenderOptions {
        width: 160,
        height: 90,
        samples: 4,
        ..options
    };
    let got = card.render(&scene, &camera, &small, &RenderControl::default()).unwrap();
    assert_apart(
        &got.image,
        &render(&scene, &camera, &small),
        "after one that was stopped",
    );
}

/// A picture too large for the card says so, and the card goes on.
#[test]
#[ignore = "needs a graphics card"]
fn a_picture_the_card_has_no_room_for() {
    let (scene, camera, options) = every_light();
    let card = card();
    let huge = RenderOptions {
        width: 16_384,
        height: 16_384,
        ..options
    };
    // 268 million pixels of 16 bytes: more than any card binds at once. (The
    // sums on the processor are not made: only the size counts here.)
    let small = Progressive::new(&options);
    let refused = card.frame(&scene, &camera, &huge, &small).unwrap_err();
    assert!(
        matches!(refused, GpuError::TooLarge { .. } | GpuError::OutOfMemory),
        "{refused}"
    );
    let got = card
        .render(&scene, &camera, &options, &RenderControl::default())
        .unwrap();
    assert_apart(&got.image, &render(&scene, &camera, &options), "after one too large");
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
