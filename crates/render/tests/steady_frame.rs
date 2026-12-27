//! "Zero allocations in a steady frame": once warm, a frame of the viewport's
//! CPU side — evaluation (animated scenes evaluate every frame), extraction
//! and the component overlay — must not allocate, on a scene of the
//! performance budget's size (10 000 objects). Counted per thread by a
//! counting global allocator (`allocation-counter`), linked into this test
//! binary only.

#![allow(clippy::unwrap_used, reason = "test code")]

use glam::Vec3;
use grid4d_eval::EvaluatedScene;
use grid4d_geom::Component;
use grid4d_render::{ComponentHit, FrameData, OrbitCamera, SoftWeights};
use grid4d_scene::{Axis, Curve, Document, Key, Node, NodeData, NodeId, ObjectKind, Param, Track};

/// `count` primitives of every shape in groups of 100, every `animated`-th
/// one moving and turning over frames 0–90, one polygon object, and a Sky
/// whose sun rises over the frames (an Environment under it, unused), a light
/// linked to leave out the first group. The
/// groups take turns at a plain material, a textured one on the objects' UVs
/// and the textured one through a Box projection.
fn scene(count: usize, animated: usize) -> (Document, NodeId) {
    use grid4d_scene::{Channel, Material, MaterialTag, Projection, Tag, Texture, TextureSlot};
    let mut doc = Document::with_demo_scene();
    let wood = doc.scene.textures_mut().insert(Texture::linked("wood.png".into()));
    let plain = doc.scene.materials_mut().insert(Material::new("Plain"));
    let mut oak = Material::new("Oak");
    *oak.map_mut(Channel::BaseColor) = Some(TextureSlot::new(wood));
    let oak = doc.scene.materials_mut().insert(oak);
    let tags = [
        MaterialTag::new(Some(plain)),
        MaterialTag::new(Some(oak)),
        MaterialTag {
            projection: Projection::Box,
            ..MaterialTag::new(Some(oak))
        },
    ];
    let kinds = [
        grid4d_scene::ObjectKindTag::Cube,
        grid4d_scene::ObjectKindTag::Sphere,
        grid4d_scene::ObjectKindTag::Cylinder,
        grid4d_scene::ObjectKindTag::Cone,
        grid4d_scene::ObjectKindTag::Torus,
        grid4d_scene::ObjectKindTag::Capsule,
        grid4d_scene::ObjectKindTag::Plane,
        grid4d_scene::ObjectKindTag::Disc,
    ];
    let mut group = None;
    for k in 0..count {
        if k % 100 == 0 {
            let mut node = Node::new("Group", ObjectKind::Null);
            node.data.tags = vec![Tag::Material(tags[(k / 100) % tags.len()])];
            group = Some(doc.scene.insert(node));
        }
        let mut data = NodeData::new("Object", kinds[k % kinds.len()].default_kind());
        let (x, z) = (k % 100, k / 100);
        let place = |i: usize| f32::from(u16::try_from(i).unwrap()) * 250.0;
        data.transform.position = Vec3::new(place(x), 0.0, place(z));
        data.transform.scale = Vec3::splat(0.5);
        if k % animated == 0 {
            data.tracks.push(track(Param::Position(Axis::Y), 0.0, 300.0));
            data.tracks.push(track(Param::Rotation(Axis::X), 0.0, 3.0));
        }
        let parent = group.unwrap();
        doc.scene.insert_child(parent, Node::from_data(data)).unwrap();
    }
    let sphere = ObjectKind::Sphere {
        radius: 100.0,
        segments: 48,
    };
    let mesh = grid4d_eval::editable_mesh(&sphere).unwrap();
    let polygon = doc.scene.insert(Node::new(
        "Mesh",
        ObjectKind::polygon(grid4d_scene::MeshHandle::new(mesh)),
    ));
    let mut sky = Node::new(
        "Sky",
        ObjectKind::Sky(grid4d_scene::Sky {
            placement: grid4d_scene::SunPlacement::Angles,
            ..grid4d_scene::Sky::default()
        }),
    );
    sky.data
        .tracks
        .push(track(Param::Object(grid4d_scene::ObjectParam::Elevation), 0.1, 1.2));
    doc.scene.insert(sky);
    doc.scene.insert(Node::new(
        "Environment",
        ObjectKind::Environment(grid4d_scene::Environment::default()),
    ));
    // A light that leaves out the first group (linking is resolved on every
    // evaluation).
    let first = doc.scene.roots()[0];
    let mut light = ObjectKind::light([1.0; 3], 1.0);
    if let ObjectKind::Light { linking, .. } = &mut light {
        linking.objects.push(first);
    }
    doc.scene.insert(Node::new("Linked", light));
    // Objects riding a circle, lap after lap (step 20.4).
    let circle = doc
        .scene
        .insert(Node::new("Rail", grid4d_scene::ObjectKindTag::Circle.default_kind()));
    for _ in 0..20 {
        let mut rider = Node::new("Rider", ObjectKind::Null);
        rider.data.tags = vec![Tag::AlongPath(grid4d_scene::AlongPath {
            spline: Some(circle),
            ..grid4d_scene::AlongPath::default()
        })];
        rider.data.tracks.push(track(Param::PathPosition, 0.0, 3.0));
        doc.scene.insert(rider);
    }
    // Ten limbs of twenty joints, each joint turning (step 22.2). The first
    // carries a mesh, bent anew in every frame (step 22.3).
    let mut limb = Vec::new();
    for i in 0..10 {
        let mut above = None;
        for _ in 0..20 {
            let mut joint = Node::new("Joint", ObjectKind::Joint(grid4d_scene::Joint::default()));
            joint.data.transform.position = Vec3::Z * 10.0;
            joint.data.tracks.push(track(Param::Rotation(Axis::Y), 0.0, 0.5));
            above = Some(match above {
                Some(above) => doc.scene.insert_child(above, joint).unwrap(),
                None => doc.scene.insert(joint),
            });
            limb.extend(above.filter(|_| i == 0));
        }
    }
    pose(&mut doc, &limb);
    let mesh = grid4d_geom::primitives::cylinder(5.0, 200.0, 16, 40);
    let influences = limb.iter().enumerate().map(|(i, &joint)| {
        let along = i as f32 * 10.0 - 100.0;
        let weight = |p: &Vec3| (1.0 - (p.y - along).abs() / 20.0).max(0.0);
        grid4d_scene::Influence {
            object: Some(joint),
            bind: glam::Mat4::IDENTITY,
            weights: mesh.points().iter().map(weight).collect::<Vec<_>>().as_slice().into(),
            locked: false,
        }
    });
    let weights = grid4d_scene::Weights::new(influences.collect());
    let mut bound = Node::new("Bound", ObjectKind::polygon(grid4d_scene::MeshHandle::new(mesh)));
    bound.data.tags = vec![Tag::Weights(weights.into())];
    let bound = doc.scene.insert(bound);
    let skin = Node::new("Skin", grid4d_scene::ObjectKindTag::Skin.default_kind());
    doc.scene.insert_child(bound, skin).unwrap();
    (doc, polygon)
}

/// Tags that pose objects (step 22.5): the limb that carries the mesh reaches
/// for a moving goal, ten legs of two bones for theirs, and a row of objects
/// follows one another, every one of them looking at the first.
fn pose(doc: &mut Document, limb: &[NodeId]) {
    use grid4d_scene::{Constraint, ConstraintTarget, Ik, Tag, Target};
    let mut goal = |x: f32| {
        let mut goal = Node::new("Goal", ObjectKind::Null).with_position(Vec3::new(x, 0.0, 60.0));
        goal.data.tracks.push(track(Param::Position(Axis::Y), 0.0, 80.0));
        doc.scene.insert(goal)
    };
    let goals: Vec<NodeId> = (0..11_u8).map(|i| goal(f32::from(i) * 20.0)).collect();
    let reach = |doc: &mut Document, root: NodeId, end: NodeId, goal: NodeId| {
        let ik = Ik {
            end: Some(end),
            goal: Some(goal),
            pole: Some(goals[0]),
            ..Ik::default()
        };
        let data = &mut doc.scene.get_mut(root).unwrap().data;
        data.tags.push(Tag::Ik(ik));
        data.tracks.push(track(Param::IkStrength, 0.5, 1.0));
    };
    reach(doc, limb[0], limb[limb.len() - 1], goals[10]);
    for &goal in &goals[..10] {
        let mut leg = Vec::new();
        for i in 0..3_u8 {
            let joint = Node::new("Leg", ObjectKind::Joint(grid4d_scene::Joint::default())).with_position(Vec3::new(
                0.0,
                f32::from(i % 2) * 5.0,
                40.0,
            ));
            let above = leg.last().copied();
            leg.push(match above {
                Some(above) => doc.scene.insert_child(above, joint).unwrap(),
                None => doc.scene.insert(joint),
            });
        }
        reach(doc, leg[0], leg[2], goal);
    }
    let mut ahead = goals[1];
    for _ in 0..50 {
        let mut follower = Node::new("Follower", ObjectKind::Null);
        let mut to = ConstraintTarget::new(0, Some(ahead));
        to.offset_position = Vec3::Z * 5.0;
        follower.data.tags = vec![
            Tag::Constraint(Constraint {
                targets: vec![to, ConstraintTarget::new(1, Some(goals[2]))],
                ..Constraint::default()
            }),
            Tag::Target(Target {
                target: Some(goals[1]),
                ..Target::default()
            }),
        ];
        follower
            .data
            .tracks
            .push(track(Param::ConstraintWeight(0, 1), 0.0, 0.5));
        ahead = doc.scene.insert(follower);
    }
}

/// A track of `param` from `from` at frame 0 to `to` at frame 90.
fn track(param: Param, from: f32, to: f32) -> Track {
    Track {
        param,
        curve: Curve::from_keys([Key::new(0.0, from), Key::new(90.0, to)]),
    }
}

/// One frame of a view, as the viewport draws it.
struct View {
    evaluated: EvaluatedScene,
    frame: FrameData,
    camera: OrbitCamera,
    /// Soft selection's weights over the polygon object's points.
    soft: Vec<f32>,
}

impl View {
    fn new() -> Self {
        Self {
            evaluated: EvaluatedScene::new(),
            frame: FrameData::new(),
            camera: OrbitCamera::default(),
            soft: Vec::new(),
        }
    }

    fn draw(
        &mut self,
        doc: &Document,
        at: f64,
        selected: &dyn Fn(NodeId) -> bool,
        target: Option<(NodeId, Component)>,
        hover: &[ComponentHit],
    ) {
        self.evaluated.set_frame(at);
        self.evaluated.update(&doc.scene);
        self.frame.set_camera(&self.camera, 16.0 / 9.0);
        self.frame
            .extract_with_materials(&self.evaluated, Some(doc.scene.materials()), selected);
        // Soft selection's ramp shown over the polygon object's points.
        let soft = target.map(|_| SoftWeights {
            weights: &self.soft,
            generation: 1,
        });
        self.frame.extract_components(&self.evaluated, target, hover, soft);
    }
}

#[test]
fn a_steady_frame_allocates_nothing() {
    let (doc, polygon) = scene(10_000, 10);
    let mut view = View::new();
    // Soft selection on: half the polygon object's points tinted.
    if let Some(ObjectKind::Polygon { mesh, .. }) = doc.scene.get(polygon).map(|n| &n.data.kind) {
        let count = mesh.mesh().point_count();
        view.soft = (0..count).map(|p| if p < count / 2 { 0.5 } else { 0.0 }).collect();
    }
    assert!(!view.soft.is_empty());
    let none = |_: NodeId| false;
    let some = |id: NodeId| id == polygon;
    let target = Some((polygon, Component::Point));
    let hover = [ComponentHit::Point(7)];

    // Warm up: every frame once, both selections, the overlay built.
    for at in 0..=90 {
        view.draw(&doc, f64::from(at), &none, None, &[]);
    }
    for at in 0..=90 {
        view.draw(&doc, f64::from(at), &some, target, &hover);
    }

    assert!(view.frame.instance_count() > 10_000, "{}", view.frame.instance_count());
    let counted = allocation_counter::measure(|| {
        std::hint::black_box(Vec::<u8>::with_capacity(16));
    });
    assert_eq!(counted.count_total, 1, "the counter counts");

    assert_eq!(view.evaluated.joints().len(), 230);
    assert_eq!(view.evaluated.poses().chains().len(), 11);

    // The animated objects do move from frame to frame.
    let height = |view: &View| -> f32 { view.evaluated.nodes().iter().map(|n| n.world.w_axis.y).sum() };
    view.draw(&doc, 10.0, &none, None, &[]);
    let early = height(&view);
    view.draw(&doc, 80.0, &none, None, &[]);
    assert!(height(&view) > early + 1000.0, "the scene is animated");

    // Playing: the animated objects evaluate again every frame.
    let playing = allocation_counter::measure(|| {
        for at in 0..=90 {
            view.draw(&doc, f64::from(at), &some, target, &hover);
        }
    });
    assert_eq!(playing.count_total, 0, "playing allocated: {playing:?}");

    // Orbiting a still frame: the camera moves, nothing evaluates.
    let orbiting = allocation_counter::measure(|| {
        for step in 0..100u8 {
            view.camera.yaw = f32::from(step) * 0.05;
            view.draw(&doc, 45.0, &some, target, &hover);
        }
    });
    assert_eq!(orbiting.count_total, 0, "orbiting allocated: {orbiting:?}");

    // Selection changing (Select All, Deselect All): only what is drawn
    // highlighted changes.
    let selecting = allocation_counter::measure(|| {
        for k in 0..20 {
            let selected: &dyn Fn(NodeId) -> bool = if k % 2 == 0 { &|_| true } else { &none };
            view.draw(&doc, 45.0, selected, target, &hover);
        }
    });
    assert_eq!(selecting.count_total, 0, "selecting allocated: {selecting:?}");
}

/// Step 18.2 (risk R10): 10 000 clones under three effectors, each with a
/// four-layer field list (an inline sphere, a moving Box field object, a
/// linear ramp and a noise that moves by itself), played: no frame
/// allocates once warm.
#[test]
fn clones_under_field_lists_allocate_nothing() {
    use grid4d_geom::{
        cloner::{Cloner, GridArray, Layout},
        effector::Effector,
        field::{Blend, Field, FieldKind, FieldLayer, FormulaField, LayerSource, NoiseField, Shape, ShapeField},
    };
    let mut doc = Document::new("clones");
    let mut boxed = Node::new("Box Field", ObjectKind::field(Field::shape(Shape::Box)));
    boxed.data.tracks.push(track(Param::Position(Axis::Y), 0.0, 600.0));
    let boxed = doc.scene.insert(boxed);
    let mut effectors = Vec::new();
    for k in 0..3 {
        let sphere = ShapeField {
            size: Vec3::splat(800.0),
            ..ShapeField::of(Shape::Sphere)
        };
        let linear = ShapeField {
            size: Vec3::splat(2000.0),
            ..ShapeField::of(Shape::Linear)
        };
        let moving = NoiseField {
            speed: 1.0,
            ..NoiseField::default()
        };
        let fourth = if k == 2 {
            FieldKind::Formula(FormulaField::new("0.5 + 0.5 * sin(x / 100 + t)"))
        } else {
            FieldKind::Noise(moving)
        };
        let fields = grid4d_scene::FieldList {
            layers: vec![
                FieldLayer::new(LayerSource::Inline(Field::new(FieldKind::Shape(sphere))), Blend::Normal),
                FieldLayer::new(LayerSource::Object(boxed), Blend::Max),
                FieldLayer::new(
                    LayerSource::Inline(Field::new(FieldKind::Shape(linear))),
                    Blend::Multiply,
                ),
                FieldLayer::new(LayerSource::Inline(Field::new(fourth)), Blend::Add),
            ],
        };
        let mut effector = Node::new(
            "Effector",
            ObjectKind::PlainEffector {
                effector: Effector::plain(),
                fields,
            },
        );
        effector
            .data
            .tracks
            .push(track(Param::Position(Axis::X), -500.0, 500.0));
        effectors.push(doc.scene.insert(effector));
    }
    let mut kind = ObjectKind::cloner(Cloner {
        layout: Layout::Grid(GridArray {
            count: [25, 16, 25],
            size: Vec3::new(2000.0, 1200.0, 2000.0),
            ..GridArray::default()
        }),
        ..Cloner::default()
    });
    if let ObjectKind::Cloner { effectors: list, .. } = &mut kind {
        *list = effectors;
    }
    let cloner = doc.scene.insert(Node::new("Cloner", kind));
    doc.scene
        .insert_child(
            cloner,
            Node::new("Cube", grid4d_scene::ObjectKindTag::Cube.default_kind()),
        )
        .unwrap();

    let mut view = View::new();
    let none = |_: NodeId| false;
    for at in 0..=90 {
        view.draw(&doc, f64::from(at), &none, None, &[]);
    }
    assert_eq!(view.evaluated.instances().len(), 10_000);
    let heights = |view: &View| -> f32 { view.evaluated.instances().iter().map(|c| c.world.w_axis.y).sum() };
    view.draw(&doc, 10.0, &none, None, &[]);
    let early = heights(&view);
    view.draw(&doc, 80.0, &none, None, &[]);
    assert!((heights(&view) - early).abs() > 1000.0, "the fields move the clones");
    let playing = allocation_counter::measure(|| {
        for at in 0..=90 {
            view.draw(&doc, f64::from(at), &none, None, &[]);
        }
    });
    assert_eq!(playing.count_total, 0, "playing allocated: {playing:?}");
}

#[test]
fn warm_sculpt_dabs_and_dirty_normals_allocate_nothing() {
    use grid4d_geom::{
        Smoothing, primitives,
        sculpt::{Brush, PAGE, Settings, Surface},
    };
    let mut surface = Surface::new(primitives::plane(256., 256., 256, 256));
    let mut stroke = || {
        for brush in Brush::ALL {
            let centre = surface.hit(Vec3::Y * 20., -Vec3::Y).unwrap();
            let settings = Settings {
                brush,
                radius: 12.,
                ..Settings::default()
            };
            surface.dab(centre, settings.dab(None, false, false));
            if brush == Brush::Grab {
                surface.grab_to(Vec3::Y);
            }
            for &page in surface.corner_pages() {
                let start = page as usize * PAGE;
                for c in start..start + PAGE {
                    std::hint::black_box(surface.corner_normal(c, Smoothing::Smooth));
                }
            }
            surface.clear_pages();
            surface.finish(true);
            surface.clear_pages();
        }
    };
    stroke();
    let measured = allocation_counter::measure(|| {
        for _ in 0..5 {
            stroke();
        }
    });
    assert_eq!(measured.count_total, 0, "warm stroke allocated {measured:?}");
}

/// A continuous 200 px diameter stroke at 0.5 cm/px. Keep the surface
/// alive across passes and check all work from picking to dirty normals.
#[test]
fn a_warm_stroke_on_a_million_quads_allocates_nothing() {
    use grid4d_geom::{
        Smoothing, primitives,
        sculpt::{PAGE, Settings, Surface},
    };
    let mut surface = None;
    let setup = allocation_counter::measure(|| {
        surface = Some(Surface::new(primitives::plane(1000., 1000., 1000, 1000)));
    });
    println!("Million-quad surface setup {setup:?}");
    let mut surface = surface.unwrap();
    let dab = Settings {
        radius: 50.,
        ..Settings::default()
    }
    .dab(None, false, false);
    let mut pass = || {
        for offset in [-20., -10., 0., 10., 20.] {
            let at = surface.hit(Vec3::new(offset, 100., 0.), -Vec3::Y).unwrap();
            surface.dab(at, dab);
            assert!(!surface.corner_pages().is_empty());
            for &page in surface.corner_pages() {
                let first = page as usize * PAGE;
                for c in first..first + PAGE {
                    std::hint::black_box(surface.corner_normal(c, Smoothing::Smooth));
                }
            }
            surface.clear_pages();
        }
        surface.finish(true);
        surface.clear_pages();
    };
    pass();
    let measured = allocation_counter::measure(pass);
    assert_eq!(measured.count_total, 0, "warm stroke allocated {measured:?}");
}

/// Keep the complete undo history alive. A 51 by 51 area on a mesh with
/// 501 points per row crosses seven or eight chunks depending on alignment.
#[test]
fn a_hundred_sculpt_snapshots_retain_only_the_changed_chunks() {
    use grid4d_scene::Sculpt;
    use std::sync::Arc;
    let mut history = Vec::with_capacity(101);
    history.push(Arc::new(Sculpt::zero(1_500_002)));
    let retained = allocation_counter::measure(|| {
        for step in 0..100 {
            let mut next = history[step].clone();
            let offsets = &mut Arc::make_mut(&mut next).layers[0].levels[0];
            for row in 0..51 {
                for col in 0..51 {
                    *offsets.get_mut((row + step) * 501 + col).unwrap() += Vec3::Y;
                }
            }
            history.push(next);
        }
    });
    println!("100 Sculpt steps retained {} bytes", retained.bytes_current);
    assert!(retained.bytes_current > 0 && retained.bytes_current < 40 * 1024 * 1024);
    assert_eq!(history[0].layers[0].levels[0].get(0), Some(&Vec3::ZERO));
    assert_eq!(history[100].layers[0].levels[0].get(50 * 501), Some(&(Vec3::Y * 51.)));
}
