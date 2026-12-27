//! The viewport's part of the performance budget measured without a window
//! (see `docs/performance.md`): the scenes of `cargo run --release --example
//! stress -- <folder>` evaluated, extracted and drawn on the GPU into a
//! viewport target of the reference window's viewport size, frame after
//! frame while the time slider moves, each frame waited for on the GPU — the
//! three parts View ▸ Frame Time shows (the rest of the interface is not
//! drawn). Plain and textured scenes side by side.
//!
//! ```text
//! cargo run --release --example stress -- target/stress
//! cargo test --release -p grid4d-ui --test budget -- --ignored --nocapture
//! ```
//!
//! `GRID4D_STRESS` names another folder.

#![allow(clippy::unwrap_used, reason = "test code")]

use std::{
    path::PathBuf,
    time::{Duration, Instant},
};

use egui_wgpu::wgpu;
use glam::Vec3;
use grid4d_eval::EvaluatedScene;
use grid4d_io::Pixels;
use grid4d_render::{FrameData, OrbitCamera, TexelFormat, TextureLevel, ViewportRenderer, ViewportTarget};
use grid4d_scene::{ColorSpace, Document, TextureSource};

/// The viewport of the reference machine's maximised window, in pixels.
const SIZE: [u32; 2] = [1290, 900];
const WARM_UP: usize = 30;
const FRAMES: usize = 180;

/// Decodes `doc`'s pictures and hands them to `renderer` (as the interface's
/// texture cache does).
fn upload(doc: &Document, renderer: &mut ViewportRenderer, device: &wgpu::Device, queue: &wgpu::Queue) {
    for (id, texture) in doc.scene.textures().iter() {
        let TextureSource::Embedded { bytes, .. } = &texture.source else {
            continue;
        };
        let image = grid4d_io::decode_texture(bytes, texture.color_space).unwrap();
        let format = match image.levels.first().map(|l| &l.pixels) {
            Some(Pixels::RgbaF16(_)) => TexelFormat::Float16,
            _ if texture.color_space == ColorSpace::Linear => TexelFormat::Linear8,
            _ => TexelFormat::Srgb8,
        };
        let bytes: Vec<_> = image.levels.iter().map(grid4d_io::Level::bytes).collect();
        let levels: Vec<TextureLevel<'_>> = image
            .levels
            .iter()
            .zip(&bytes)
            .map(|(level, bytes)| TextureLevel {
                width: level.width,
                height: level.height,
                bytes,
            })
            .collect();
        renderer.upload_texture(device, queue, id, 1, format, &levels);
    }
}

/// The real GPU, as the app picks it: a discrete one first, Vulkan first (the
/// test harness's own choice prefers a software rasteriser).
fn gpu() -> egui_wgpu::WgpuSetup {
    let mut setup = egui_wgpu::WgpuSetupCreateNew::without_display_handle();
    setup.native_adapter_selector = Some(std::sync::Arc::new(|adapters, _surface| {
        let mut adapters: Vec<_> = adapters.iter().collect();
        adapters.sort_by_key(|a| {
            let info = a.get_info();
            let kind = match info.device_type {
                wgpu::DeviceType::DiscreteGpu => 0,
                wgpu::DeviceType::IntegratedGpu => 1,
                wgpu::DeviceType::Other | wgpu::DeviceType::VirtualGpu => 2,
                wgpu::DeviceType::Cpu => 3,
            };
            let backend = match info.backend {
                wgpu::Backend::Vulkan => 0,
                wgpu::Backend::Metal => 0,
                wgpu::Backend::Dx12 => 1,
                wgpu::Backend::Gl | wgpu::Backend::BrowserWebGpu | wgpu::Backend::Noop => 2,
            };
            (kind, backend)
        });
        adapters
            .first()
            .map(|a| (*a).clone())
            .ok_or_else(|| "no GPU".to_owned())
    }));
    egui_wgpu::WgpuSetup::CreateNew(setup)
}

/// Where the stress example wrote its scenes.
fn stress_folder() -> PathBuf {
    std::env::var_os("GRID4D_STRESS").map_or_else(
        || PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../../target/stress"),
        PathBuf::from,
    )
}

/// Mean and worst time of a frame of `name`: evaluation, extraction and the
/// GPU's drawing, waited for.
fn measure(name: &str) -> Option<(Duration, Duration)> {
    let folder = stress_folder();
    let Ok(doc) = grid4d_io::load(&folder.join(name)) else {
        println!(
            "{name}: not found in {} (run the stress example first)",
            folder.display()
        );
        return None;
    };
    Some(measure_document(name, doc, || {}))
}

/// [`measure`] for a document at hand. `between` is called after every frame,
/// off the clock.
fn measure_document(name: &str, mut doc: Document, mut between: impl FnMut()) -> (Duration, Duration) {
    let rs = egui_kittest::wgpu::create_render_state(gpu(), egui_wgpu::RendererOptions::default());
    let info = rs.adapter.get_info();
    println!("{name}: on {} ({:?}, {:?})", info.name, info.backend, info.device_type);
    let (device, queue) = (&rs.device, &rs.queue);
    let samples = ViewportTarget::supported_samples(&rs.adapter);
    let mut target = ViewportTarget::new(device, SIZE, samples);
    let mut renderer = ViewportRenderer::new(device, &target.config());
    upload(&doc, &mut renderer, device, queue);
    let camera = OrbitCamera::default();
    let mut evaluated = EvaluatedScene::new();
    let mut frame = FrameData::new();
    let aspect = f32::from(u16::try_from(SIZE[0]).unwrap()) / f32::from(u16::try_from(SIZE[1]).unwrap());
    let mut times = Vec::with_capacity(FRAMES);
    let mut parts = [Duration::ZERO; 3];
    for k in 0..WARM_UP + FRAMES {
        let start = Instant::now();
        doc.time.set_frame(i32::try_from(k % 90).unwrap());
        evaluated.set_frame(f64::from(doc.time.frame()));
        evaluated.update(&doc.scene);
        let evaluation = start.elapsed();
        frame.set_camera(&camera, aspect);
        frame.extract_with_materials(&evaluated, Some(doc.scene.materials()), |_| false);
        let extraction = start.elapsed();
        renderer.render(device, queue, &frame, &mut target);
        device
            .poll(wgpu::PollType::Wait {
                submission_index: None,
                timeout: Some(Duration::from_secs(30)),
            })
            .unwrap();
        if k >= WARM_UP {
            let all = start.elapsed();
            times.push(all);
            parts[0] += evaluation;
            parts[1] += extraction - evaluation;
            parts[2] += all - extraction;
        }
        between();
    }
    let count = u32::try_from(times.len()).unwrap();
    let [evaluation, extraction, drawing] = parts.map(|part| part / count);
    println!("  evaluation {evaluation:.2?}, extraction {extraction:.2?}, drawing {drawing:.2?}");
    let mean = times.iter().sum::<Duration>() / count;
    let worst = times.iter().copied().max().unwrap_or_default();
    (mean, worst)
}

/// The starter scenes play smoothly (60 fps).
#[test]
#[ignore = "a measurement on the GPU; run by hand in release"]
fn starter_scenes_against_the_budget() {
    for example in grid4d_ui::examples::Example::ALL {
        let (mean, worst) = measure_document(example.label(), example.open().doc, || {});
        println!("  mean {mean:.2?}, worst {worst:.2?}");
        assert!(mean < Duration::from_micros(16_667), "{example:?}: {mean:.2?}");
    }
}

/// The size of a character: `polygons` in one polygon object that changes its
/// shape in every frame, beside a chain of 100 animated objects.
fn character(polygons: u32) -> Document {
    use grid4d_scene::{Axis, Curve, Interpolation, Key, Node, ObjectKind, ObjectKindTag, ObjectParam, Param, Track};
    let swing = |param: Param, by: f32| Track {
        param,
        curve: Curve::from_keys([(0.0, -by), (45.0, by), (90.0, -by)].map(|(frame, value)| Key {
            interpolation: Interpolation::Linear,
            ..Key::new(frame, value)
        })),
    };
    let mut doc = Document::new("character");
    // Twice as many segments around as rings.
    let mesh = grid4d_geom::primitives::sphere(100.0, (polygons * 2).isqrt());
    let mesh = grid4d_scene::MeshHandle::new(mesh);
    let body = doc.scene.insert(Node::new("Body", ObjectKind::polygon(mesh)));
    let mut bend = Node::new("Bend", ObjectKindTag::Bend.default_kind());
    bend.data
        .tracks
        .push(swing(Param::Object(ObjectParam::Strength), std::f32::consts::FRAC_PI_2));
    doc.scene.insert_child(body, bend).unwrap();
    let mut parent = None;
    for i in 0..100 {
        let mut joint = Node::new(format!("Joint.{i}"), ObjectKind::Null);
        joint.data.transform.position.y = 2.0;
        joint.data.tracks.push(swing(Param::Rotation(Axis::X), 0.05));
        parent = Some(match parent {
            Some(parent) => doc.scene.insert_child(parent, joint).unwrap(),
            None => doc.scene.insert(joint),
        });
    }
    doc
}

/// The same mesh bound to 60 joints in six limbs, all turning, bent by a Skin:
/// four joints a point where they mix (step 22.3).
fn skinned(polygons: u32, method: grid4d_geom::skin::Method) -> Document {
    use grid4d_geom::skin_weights::{Bone, Options, find};
    use grid4d_scene::{
        Axis, Curve, Influence, Joint, Key, Node, ObjectKind, ObjectKindTag, Param, Skin, Tag, Track, Weights,
    };
    let mut doc = Document::new("skinned");
    let mesh = grid4d_geom::primitives::sphere(100.0, (polygons * 2).isqrt());
    let (mut joints, mut bones) = (Vec::new(), Vec::new());
    for way in [Vec3::X, Vec3::Y, Vec3::Z, -Vec3::X, -Vec3::Y, -Vec3::Z] {
        let mut above = None;
        for i in 0..10_u8 {
            let mut joint = Node::new("Joint", ObjectKind::Joint(Joint::default()));
            joint.data.transform.position = way * 9.5;
            joint.data.tracks.push(Track {
                param: Param::Rotation(Axis::X),
                curve: Curve::from_keys([(0.0, -0.05), (45.0, 0.05), (90.0, -0.05)].map(|(f, v)| Key::new(f, v))),
            });
            let id = match above {
                Some(above) => doc.scene.insert_child(above, joint).unwrap(),
                None => doc.scene.insert(joint),
            };
            above = Some(id);
            let from = way * 9.5 * f32::from(i + 1);
            bones.push(Bone {
                joint: u32::try_from(joints.len()).unwrap(),
                from,
                to: from + way * 9.0,
            });
            joints.push((id, glam::Mat4::from_translation(-from)));
        }
    }
    let started = Instant::now();
    let weights = find(&mesh, &bones, joints.len(), &Options::default(), &|_| true).unwrap();
    println!(
        "{} points, {} joints: weights in {:.2?}",
        mesh.point_count(),
        joints.len(),
        started.elapsed()
    );
    let influences = joints.iter().zip(weights).map(|(&(joint, bind), weights)| Influence {
        object: Some(joint),
        bind,
        weights,
        locked: false,
    });
    let mut body = Node::new("Body", ObjectKind::polygon(grid4d_scene::MeshHandle::new(mesh)));
    body.data.tags = vec![Tag::Weights(Weights::new(influences.collect()).into())];
    let body = doc.scene.insert(body);
    let mut skin = Node::new("Skin", ObjectKindTag::Skin.default_kind());
    skin.data.kind = ObjectKind::Skin(Skin { method });
    doc.scene.insert_child(body, skin).unwrap();
    doc
}

/// What a character's surface costs while it plays (Phase 22).
#[test]
#[ignore = "a measurement on the GPU; run by hand in release"]
fn a_character_that_changes_shape() {
    for polygons in [10_000, 50_000, 200_000] {
        let (mean, worst) = measure_document(&format!("{polygons} polygons"), character(polygons), || {});
        println!("  mean {mean:.2?}, worst {worst:.2?}");
        for method in grid4d_geom::skin::Method::ALL {
            let doc = skinned(polygons, method);
            let (mean, worst) = measure_document(&format!("{polygons} polygons, {method:?}"), doc, || {});
            println!("  mean {mean:.2?}, worst {worst:.2?}");
            if polygons <= 50_000 {
                assert!(mean < Duration::from_micros(16_667), "{method:?}: {mean:.2?}");
            }
        }
    }
}

/// A crowd of 60-joint characters, each with four IK limbs, a head that looks
/// at the next one and something held in both hands (step 22.5): what working
/// the poses out costs, apart from the rest of the frame.
#[test]
#[ignore = "a measurement; run by hand in release"]
fn a_crowd_that_is_posed() {
    use grid4d_eval::Poses;
    use grid4d_scene::{
        Axis, Constraint, ConstraintTarget, Curve, Ik, Joint, Key, Node, NodeId, ObjectKind, Param, Tag, Target, Track,
    };
    for characters in [1_u16, 20, 100] {
        let mut doc = Document::new("crowd");
        let mut head_before: Option<NodeId> = None;
        for c in 0..characters {
            let start = Vec3::new(f32::from(c % 10) * 120.0, 100.0, f32::from(c / 10) * 120.0);
            let mut hips = Node::new("Hips", ObjectKind::Joint(Joint::default())).with_position(start);
            hips.data.tracks.push(Track {
                param: Param::Position(Axis::Y),
                curve: Curve::from_keys([Key::new(0.0, 100.0), Key::new(45.0, 80.0), Key::new(90.0, 100.0)]),
            });
            let hips = doc.scene.insert(hips);
            let chain = |doc: &mut Document, way: Vec3, count: usize| {
                let mut ids = vec![hips];
                for i in 0..count {
                    let at = way + Vec3::Z * if i % 2 == 0 { 2.0 } else { -2.0 };
                    let joint = Node::new("Joint", ObjectKind::Joint(Joint::default())).with_position(at);
                    let above = ids[ids.len() - 1];
                    ids.push(doc.scene.insert_child(above, joint).unwrap());
                }
                ids
            };
            // 1 + 4 × 12 + 11 = 60 joints.
            let mut hands = Vec::new();
            for (n, way) in [
                Vec3::new(2.0, -7.0, 0.0),
                Vec3::new(-2.0, -7.0, 0.0),
                Vec3::new(5.0, 3.0, 0.0),
                Vec3::new(-5.0, 3.0, 0.0),
            ]
            .into_iter()
            .enumerate()
            {
                let limb = chain(&mut doc, way * 1.2, 12);
                // Two bones for the legs, all twelve for the arms.
                let (root, end) = if n < 2 { (limb[1], limb[3]) } else { (limb[1], limb[12]) };
                let place = doc.scene.world_matrix(end).w_axis.truncate();
                let goal = doc
                    .scene
                    .insert(Node::new("Goal", ObjectKind::Null).with_position(place));
                let pole = doc
                    .scene
                    .insert(Node::new("Pole", ObjectKind::Null).with_position(place + Vec3::Z * 50.0));
                doc.scene.get_mut(root).unwrap().data.tags.push(Tag::Ik(Ik {
                    end: Some(end),
                    goal: Some(goal),
                    pole: Some(pole),
                    ..Ik::default()
                }));
                hands.push(end);
            }
            let spine = chain(&mut doc, Vec3::Y * 6.0, 11);
            let head = spine[11];
            doc.scene.get_mut(head).unwrap().data.tags.push(Tag::Target(Target {
                target: head_before.or(Some(hands[0])),
                ..Target::default()
            }));
            head_before = Some(head);
            let mut held = Node::new("Held", ObjectKind::Null);
            held.data.tags.push(Tag::Constraint(Constraint {
                targets: vec![
                    ConstraintTarget::new(0, Some(hands[2])),
                    ConstraintTarget::new(1, Some(hands[3])),
                ],
                ..Constraint::default()
            }));
            doc.scene.insert(held);
        }
        let mut poses = Poses::default();
        let mut times = Vec::new();
        for k in 0..200_u32 {
            let started = Instant::now();
            poses.evaluate(&doc.scene, f64::from(k % 90));
            times.push(started.elapsed());
        }
        times.sort();
        println!(
            "{characters} characters: poses in {:.2?} (worst {:.2?})",
            times[100], times[199]
        );
        assert!(times[100] < Duration::from_millis(4), "{:.2?}", times[100]);
    }
    // Objects without such tags: only looked through.
    let mut doc = Document::new("plain");
    for _ in 0..10_000 {
        doc.scene.insert(Node::new("Null", ObjectKind::Null));
    }
    let mut poses = Poses::default();
    let started = Instant::now();
    for k in 0..200_u32 {
        poses.evaluate(&doc.scene, f64::from(k));
    }
    println!("10 000 plain objects: {:.2?}", started.elapsed() / 200);
}

/// Painting the weights of 60 joints on 50 000 polygons that bend with them
/// (step 22.4): the viewport as the program shows it, the brush going round and
/// round, a new stroke every second.
#[test]
#[ignore = "a measurement on the GPU; run by hand in release"]
fn painting_the_weights_of_a_character() {
    use egui::{Event, Modifiers, PointerButton, Rect, vec2};
    use grid4d_geom::sculpt::WeightMode;
    use grid4d_ui::{EditorCommand, EditorState, ViewportPanel, commands::apply_pending};

    let rs = egui_kittest::wgpu::create_render_state(gpu(), egui_wgpu::RendererOptions::default());
    let info = rs.adapter.get_info();
    println!("on {} ({:?}, {:?})", info.name, info.backend, info.device_type);
    for (what, all, mirror) in [
        ("one joint", false, false),
        ("all joints shown", true, false),
        ("both sides", false, true),
    ] {
        let mut doc = skinned(50_000, grid4d_geom::skin::Method::Linear);
        doc.time.set_frame(20);
        let named = |name: &str| doc.scene.iter().find(|(_, n)| n.data.name == name).unwrap().0;
        let body = named("Body");
        let (mut editor, mut viewport) = (EditorState::default(), ViewportPanel::new(Some(&rs)));
        editor.joint_paint.show_all = all;
        editor.brushes.mirror = [mirror, false, false];
        editor.weight.weight = 0.3;
        editor.commands.push(EditorCommand::PaintWeights(body));
        editor.commands.push(EditorCommand::FrameScene);
        let ctx = egui::Context::default();
        let mut times = Vec::new();
        for k in 0..60 * 5usize {
            let turn = k as f32 * std::f32::consts::TAU / 60.0;
            let pos = egui::pos2(645.0, 450.0) + vec2(turn.cos(), turn.sin()) * 90.0;
            let mut events = vec![Event::PointerMoved(pos)];
            // Two seconds without the button first.
            if k >= 60 && (k % 60 == 0 || k % 60 == 58) {
                events.push(Event::PointerButton {
                    pos,
                    button: PointerButton::Primary,
                    pressed: k % 60 == 0,
                    modifiers: Modifiers::NONE,
                });
            }
            if k % 60 == 0 {
                let add = k % 120 == 0;
                editor.weight.mode = if add { WeightMode::Add } else { WeightMode::Subtract };
            }
            let input = egui::RawInput {
                screen_rect: Some(Rect::from_min_size(egui::Pos2::ZERO, vec2(1290.0, 900.0))),
                time: Some(k as f64 / 60.0),
                events,
                ..egui::RawInput::default()
            };
            let start = Instant::now();
            let mut output = ctx.run_ui(input, |ui| viewport.show(ui, &mut doc, &mut editor));
            apply_pending(&mut doc, &mut editor, &mut viewport);
            rs.device
                .poll(wgpu::PollType::Wait {
                    submission_index: None,
                    timeout: Some(Duration::from_secs(30)),
                })
                .unwrap();
            times.push(start.elapsed());
            output.textures_delta.clear();
        }
        assert!(
            editor.history.undo_len() >= 3,
            "it painted: {}",
            editor.history.undo_len()
        );
        // What a stroke costs from its first dab to its end, and between two.
        let strokes: Vec<Duration> = (60..times.len()).filter(|k| k % 60 < 58).map(|k| times[k]).collect();
        let mean = strokes.iter().sum::<Duration>() / u32::try_from(strokes.len()).unwrap();
        let worst = strokes.iter().max().unwrap();
        let first = (60..times.len()).step_by(60).map(|k| times[k]).max().unwrap();
        let end = times[60..].chunks(60).flat_map(|c| &c[58..]).max().unwrap();
        println!("{what}: mean {mean:.2?}, worst {worst:.2?}, pressing {first:.2?}, letting go {end:.2?}");
        assert!(mean < Duration::from_micros(16_667), "{what}: {mean:.2?}");
    }
}

/// Phase 21's acceptance: 10 000 objects stay above 30 fps while the same card
/// renders a picture, one of an animation or the Render View's.
#[test]
#[ignore = "a measurement on the GPU; run by hand in release after the stress example"]
fn the_viewport_beside_a_render() {
    use grid4d_ui::{EditorCommand, EditorState, ViewportPanel, commands::apply_pending, render_card::RenderedBy};

    let name = "stress-10k.g4d";
    let Some((alone, _)) = measure(name) else {
        return;
    };
    println!("  nothing rendering: mean {alone:.2?}");
    for (what, command) in [
        ("an animation", EditorCommand::RenderToPictureViewer),
        ("the Render View", EditorCommand::RenderView),
    ] {
        let mut doc = grid4d_ui::examples::Example::AnimatedTitle.open().doc;
        doc.render.output.clear();
        doc.render.format = grid4d_scene::ImageFormat::Png;
        doc.render.samples = 4096;
        doc.render.adaptive = false;
        let (mut editor, mut viewport) = (EditorState::default(), ViewportPanel::new(None));
        let ctx = egui::Context::default();
        editor.renders.use_graphics_cards();
        let mut look = |editor: &mut EditorState, doc: &mut Document| {
            let mut output = ctx.run_ui(egui::RawInput::default(), |ui| viewport.show(ui, doc, editor));
            output.textures_delta.clear();
            apply_pending(doc, editor, &mut viewport);
        };
        look(&mut editor, &mut doc);
        look(&mut editor, &mut doc);
        editor.commands.push(command);
        let started = Instant::now();
        let on_card = |editor: &EditorState| {
            let view = editor.renders.view_render().map(|view| &view.picture);
            let picture = view.or_else(|| editor.renders.shown_picture());
            picture.is_some_and(|p| matches!(p.by, Some(RenderedBy::Card(_))) && p.samples > 0)
        };
        while !on_card(&editor) {
            assert!(started.elapsed() < Duration::from_secs(60), "the card never rendered");
            look(&mut editor, &mut doc);
            std::thread::sleep(Duration::from_millis(5));
        }
        let stress = grid4d_io::load(&stress_folder().join(name)).unwrap();
        let (mean, worst) = measure_document(name, stress, || look(&mut editor, &mut doc));
        println!("  beside {what}: mean {mean:.2?}, worst {worst:.2?}");
        assert!(on_card(&editor), "still rendering there");
        assert!(mean < Duration::from_micros(33_333), "{what}: {mean:.2?}");
    }
}

#[test]
#[ignore = "a measurement on the GPU; run by hand in release after the stress example"]
fn textured_scenes_against_the_budget() {
    for name in [
        "stress-10k.g4d",
        "stress-10k-textured.g4d",
        "stress-1m.g4d",
        "stress-1m-textured.g4d",
    ] {
        if let Some((mean, worst)) = measure(name) {
            let fps = 1.0 / mean.as_secs_f64();
            println!(
                "{name}: {:.2} ms a frame ({fps:.0} fps), worst {:.2} ms",
                mean.as_secs_f64() * 1000.0,
                worst.as_secs_f64() * 1000.0
            );
        }
    }
}
