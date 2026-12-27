//! File-level tests: the golden fixture pins the on-disk format, older fixtures
//! must keep loading, and save/load go through the real filesystem.
//!
//! Versions 1 through 9 are frozen (version 9 with Grid4D 1.6), their fixtures
//! never regenerated. Version 10 grows with Phase 22 until Grid4D 1.8 freezes
//! it: GRID4D_UPDATE_FIXTURES=1 rewrites its fixtures, and only those.
//!
//! The golden archive is compared entry by entry, decompressed: the compressed
//! bytes may legitimately change with the deflate library.

#![allow(clippy::unwrap_used, reason = "test code")]

use std::{
    fs,
    io::{Cursor, Read as _},
    path::{Path, PathBuf},
};

use glam::{Quat, Vec3};
use grid4d_scene::{
    Axis, Body, CachedBody, ComponentState, Components, Curve, Document, Interpolation, Key, Layer, Material,
    MeshHandle, Node, ObjectKind, ObjectKindTag, ObjectParam, Override, Param, PluginObject, PluginValue, SceneEdit,
    SimulationCache, Tag, Take, Tangents, Track,
};
use grid4d_scene::{Channel, ColorSpace, Texture, TextureSlot, TextureSource};

/// Written by the current format version (an archive).
const GOLDEN: &str = "tests/fixtures/demo_v10.g4d";
/// Everything the current version can hold (see `full_document`).
const FULL: &str = "tests/fixtures/full_v10.g4d";
/// `golden_document` as Grid4D 1.6 wrote it (format version 9, frozen).
const DEMO_V9: &str = "tests/fixtures/demo_v9.g4d";
/// Everything version 9 can hold (see `full_v9_document`), frozen with 1.6.
const FULL_V9: &str = "tests/fixtures/full_v9.g4d";
/// `golden_document` as Grid4D 1.5 wrote it (format version 8, frozen).
const DEMO_V8: &str = "tests/fixtures/demo_v8.g4d";
/// Everything version 8 can hold (see `full_v8_document`), frozen with 1.5.
const FULL_V8: &str = "tests/fixtures/full_v8.g4d";
/// `golden_document` as Grid4D 1.4 wrote it (format version 7, frozen).
const DEMO_V7: &str = "tests/fixtures/demo_v7.g4d";
/// Everything version 7 can hold (see `full_v7_document`), frozen with 1.4.
const FULL_V7: &str = "tests/fixtures/full_v7.g4d";
/// `golden_document` as Grid4D 1.3 wrote it (format version 6, frozen).
const DEMO_V6: &str = "tests/fixtures/demo_v6.g4d";
/// Everything version 6 can hold (see `full_v6_document`), frozen with 1.3.
const FULL_V6: &str = "tests/fixtures/full_v6.g4d";
/// `golden_document` as Grid4D 1.2 wrote it (format version 5, frozen).
const DEMO_V5: &str = "tests/fixtures/demo_v5.g4d";
/// Everything version 5 can hold (see `full_v5_document`), frozen with 1.2.
const FULL_V5: &str = "tests/fixtures/full_v5.g4d";
/// `golden_document` as Grid4D 1.1 wrote it (format version 4, frozen).
const DEMO_V4: &str = "tests/fixtures/demo_v4.g4d";
/// Everything version 4 can hold (see `full_v4_document`), frozen with 1.1.
const FULL_V4: &str = "tests/fixtures/full_v4.g4d";
/// `golden_document` as Grid4D 1.0 wrote it (format version 3, frozen).
const DEMO_V3: &str = "tests/fixtures/demo_v3.g4d";
/// Everything version 3 can hold (see `full_v3_document`), frozen with 1.0.
const FULL_V3: &str = "tests/fixtures/full_v3.g4d";
/// Version 3 as first released in step 3.6, before component selections were
/// added (additively): must keep loading.
const DEMO_V3_INITIAL: &str = "tests/fixtures/demo_v3_initial.g4d";
/// Written by format version 2 (JSON, before polygon objects); kept to test migration.
const DEMO_V2: &str = "tests/fixtures/demo_v2.g4d";
/// Written by format version 1 (before segment counts); kept to test migration.
const DEMO_V1: &str = "tests/fixtures/demo_v1.oc4d";

fn fixture_path(relative: &str) -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR")).join(relative)
}

/// A fresh, empty directory under the system temp dir, unique to this test.
fn temp_dir(test: &str) -> PathBuf {
    let dir = std::env::temp_dir().join(format!("grid4d-io-{}-{test}", std::process::id()));
    let _ = fs::remove_dir_all(&dir);
    fs::create_dir_all(&dir).unwrap();
    dir
}

fn outline(doc: &Document) -> Vec<(u32, String)> {
    let mut out = Vec::new();
    doc.scene.walk(&mut Vec::new(), |_, node, _, depth| {
        out.push((depth, node.data.name.clone()));
        true
    });
    out
}

const DEMO_OUTLINE: [(u32, &str); 7] = [
    (0, "Cube"),
    (0, "Sphere"),
    (0, "Group"),
    (1, "Cylinder"),
    (1, "Box"),
    (0, "Light"),
    (0, "Camera"),
];

/// The demo scene with its "Box" made editable — every kind of object, a mesh
/// with UVs — and some of its components selected and hidden.
fn golden_document() -> Document {
    golden_with(grid4d_geom::primitives::cube(Vec3::splat(80.0), [1, 2, 1]))
}

/// `golden_document` as Grid4D 1.0 made it: its cube had no UVs.
fn golden_v3_document() -> Document {
    golden_with(without_uvs(grid4d_geom::primitives::cube(Vec3::splat(80.0), [1, 2, 1])))
}

fn without_uvs(mut mesh: grid4d_geom::PolyMesh) -> grid4d_geom::PolyMesh {
    mesh.set_uvs(None).unwrap();
    mesh
}

fn golden_with(mesh: grid4d_geom::PolyMesh) -> Document {
    let mut doc = Document::with_demo_scene();
    let id = doc.scene.iter().find(|(_, n)| n.data.name == "Box").unwrap().0;
    let mut state = ComponentState::default();
    state.selected.points.extend([0, 1, 2]);
    state.selected.edges.insert_range(0..4);
    state.selected.polygons.insert(1);
    state.hidden.polygons.insert(5);
    doc.scene.get_mut(id).unwrap().data.kind = ObjectKind::Polygon {
        mesh: MeshHandle::new(mesh),
        components: Components::new(state),
    };
    doc
}

/// The kinds of object version 5 adds ([`full_v5_document`] has them).
const VERSION_5_KINDS: [ObjectKindTag; 2] = [ObjectKindTag::Sky, ObjectKindTag::Environment];
/// The kinds of object version 6 adds ([`full_v6_document`] has them).
const VERSION_6_KINDS: [ObjectKindTag; 12] = [
    ObjectKindTag::Boolean,
    ObjectKindTag::Symmetry,
    ObjectKindTag::Instance,
    ObjectKindTag::Join,
    ObjectKindTag::SplineBoolean,
    ObjectKindTag::Reduce,
    ObjectKindTag::Wrap,
    ObjectKindTag::FollowSpline,
    ObjectKindTag::Displace,
    ObjectKindTag::ProjectToSurface,
    ObjectKindTag::Smooth,
    ObjectKindTag::Explode,
];

/// The kinds of object version 10 adds ([`full_document`] has them).
const VERSION_10_KINDS: [ObjectKindTag; 2] = [ObjectKindTag::Joint, ObjectKindTag::Skin];

/// The kinds of object version 7 adds ([`full_v7_document`] has them).
const VERSION_7_KINDS: [ObjectKindTag; 26] = [
    ObjectKindTag::LinearField,
    ObjectKindTag::SphereField,
    ObjectKindTag::BoxField,
    ObjectKindTag::CylinderField,
    ObjectKindTag::ConeField,
    ObjectKindTag::TorusField,
    ObjectKindTag::RadialField,
    ObjectKindTag::RandomField,
    ObjectKindTag::NoiseField,
    ObjectKindTag::FormulaField,
    ObjectKindTag::PictureField,
    ObjectKindTag::PointOffsets,
    ObjectKindTag::Matrix,
    ObjectKindTag::TextClones,
    ObjectKindTag::Fracture,
    ObjectKindTag::Trails,
    ObjectKindTag::PictureEffector,
    ObjectKindTag::FormulaEffector,
    ObjectKindTag::StepEffector,
    ObjectKindTag::TimeEffector,
    ObjectKindTag::LookAtEffector,
    ObjectKindTag::SpacingEffector,
    ObjectKindTag::VolumeEffector,
    ObjectKindTag::AlongSplineEffector,
    ObjectKindTag::CopyFromEffector,
    ObjectKindTag::DelayEffector,
];

/// Everything a version 10 file can hold: version 9's, and what Phase 22 adds
/// as it lands — a leg of joints (22.2), a mesh bound to them (22.3).
fn full_document() -> (Document, SimulationCache) {
    let (mut doc, cache) = full_v9_document();
    // 22.2: every way to draw a bone, an end joint at the defaults.
    let mut above = None;
    let mut leg = Vec::new();
    for (name, y, bone, thickness) in [
        ("Hip", 100.0, grid4d_scene::BoneStyle::Line, None),
        ("Knee", -45.0, grid4d_scene::BoneStyle::Filled, Some(6.5)),
        ("Ankle", -45.0, grid4d_scene::BoneStyle::None, None),
        ("Joint", -5.0, grid4d_scene::BoneStyle::Filled, None),
    ] {
        let joint = grid4d_scene::Joint { bone, thickness };
        let mut node = Node::new(name, ObjectKind::Joint(joint));
        node.data.transform.position = Vec3::Y * y;
        above = Some(match above {
            Some(parent) => doc.scene.insert_child(parent, node).unwrap(),
            None => doc.scene.insert(node),
        });
        leg.extend(above);
    }
    // 22.3: a box bound to two of them and to one that is gone, with a Skin.
    let shin = grid4d_geom::primitives::cube(Vec3::new(10.0, 40.0, 10.0), [1, 2, 1]);
    let height = |low: f32| -> Vec<f32> {
        let points = shin.points().iter();
        points.map(|p| f32::clamp(0.5 + (p.y - low) / 40.0, 0.0, 1.0)).collect()
    };
    let influence = |object, shift: f32, weights: Vec<f32>| grid4d_scene::Influence {
        object,
        bind: glam::Mat4::from_translation(Vec3::Y * shift),
        weights: weights.as_slice().into(),
        // 22.4: the lowest one's weights are locked.
        locked: shift == 20.0,
    };
    let above = height(0.0);
    let below: Vec<f32> = above.iter().map(|w| (1.0 - w) * 0.75).collect();
    let gone: Vec<f32> = above.iter().map(|w| (1.0 - w) * 0.25).collect();
    let weights = grid4d_scene::Weights::new(vec![
        influence(Some(leg[1]), -20.0, above),
        influence(Some(leg[2]), 20.0, below),
        influence(None, 25.0, gone),
    ]);
    let mut node = Node::new("Shin", ObjectKind::polygon(MeshHandle::new(shin.clone())));
    node.data.tags.push(Tag::Weights(weights.into()));
    let shin = doc.scene.insert(node);
    let skin = grid4d_scene::Skin {
        method: grid4d_geom::skin::Method::Volume,
    };
    doc.scene
        .insert_child(shin, Node::new("Skin", ObjectKind::Skin(skin)))
        .unwrap();
    // 22.5: the leg's foot on a goal, a cup handed from one object to another
    // that also turns, and an eye whose X axis looks at it, all keyed.
    let null = |name: &str, x: f32| Node::new(name, ObjectKind::Null).with_position(Vec3::new(x, 0.0, 40.0));
    let (goal, pole) = (doc.scene.insert(null("Goal", 5.0)), doc.scene.insert(null("Pole", 0.0)));
    let keyed = |param, keys: [(f64, f32); 2]| Track {
        param,
        curve: Curve::from_keys(keys.map(|(frame, value)| Key::new(frame, value))),
    };
    let hip = &mut doc.scene.get_mut(leg[0]).unwrap().data;
    hip.tags.push(Tag::Ik(grid4d_scene::Ik {
        end: Some(leg[2]),
        goal: Some(goal),
        pole: Some(pole),
        turn_end: false,
        strength: 0.75,
    }));
    hip.tracks.push(keyed(Param::IkStrength, [(0.0, 0.0), (10.0, 1.0)]));
    let mut cup = Node::new("Cup", ObjectKindTag::Cylinder.default_kind());
    cup.data.tags = vec![
        Tag::Constraint(grid4d_scene::Constraint {
            id: 3,
            mode: grid4d_scene::ConstraintMode::Parent,
            strength: 0.5,
            targets: vec![
                grid4d_scene::ConstraintTarget {
                    id: 1,
                    object: Some(goal),
                    weight: 0.25,
                    offset_position: Vec3::new(1.0, -2.0, 3.0),
                    offset_rotation: Quat::from_xyzw(0.5, -0.5, 0.5, 0.5),
                },
                grid4d_scene::ConstraintTarget::new(0, Some(leg[3])),
            ],
        }),
        Tag::Constraint(grid4d_scene::Constraint {
            mode: grid4d_scene::ConstraintMode::Rotation,
            ..grid4d_scene::Constraint::default()
        }),
        Tag::Constraint(grid4d_scene::Constraint {
            id: 1,
            mode: grid4d_scene::ConstraintMode::Position,
            targets: Vec::new(),
            ..grid4d_scene::Constraint::default()
        }),
    ];
    cup.data.tracks = vec![
        keyed(Param::ConstraintStrength(3), [(0.0, 1.0), (30.0, 0.5)]),
        keyed(Param::ConstraintWeight(3, 1), [(0.0, 1.0), (20.0, 0.0)]),
        keyed(Param::ConstraintWeight(3, 0), [(0.0, 0.0), (20.0, 1.0)]),
    ];
    let cup = doc.scene.insert(cup);
    let mut eye = Node::new("Eye", ObjectKindTag::Sphere.default_kind());
    eye.data.tags = vec![Tag::Target(grid4d_scene::Target {
        target: Some(cup),
        axis: grid4d_geom::deformers::AxisDirection::PlusX,
        strength: 0.5,
        ..grid4d_scene::Target::default()
    })];
    eye.data.tracks = vec![keyed(Param::TargetStrength, [(5.0, 0.0), (15.0, 1.0)])];
    doc.scene.insert(eye);
    (doc, cache)
}

/// Everything a version 9 file can hold: version 8's, and what Phase 20
/// added — movies as the render's format with their quality (20.2), an
/// object on a path (20.4), a sound (20.5).
fn full_v9_document() -> (Document, SimulationCache) {
    let (mut doc, cache) = full_v8_document();
    doc.render.format = grid4d_scene::ImageFormat::Mp4;
    doc.render.movie_quality = 60;
    // 20.4: a camera on rails, its Position keyed.
    let rail = doc
        .scene
        .insert(Node::new("Rail", ObjectKindTag::Circle.default_kind()));
    let mut rider = Node::new("On Rails", ObjectKindTag::Camera.default_kind());
    rider.data.tags = vec![Tag::AlongPath(grid4d_scene::AlongPath {
        spline: Some(rail),
        position: 0.5,
        offset: -0.125,
        tangential: false,
        axis: grid4d_geom::deformers::AxisDirection::MinusZ,
        up: grid4d_geom::deformers::AxisDirection::PlusX,
    })];
    rider.data.tracks = vec![Track {
        param: Param::PathPosition,
        curve: Curve::from_keys([Key::new(0.0, 0.0), Key::new(90.0, 2.0)]),
    }];
    doc.scene.insert(rider);
    // 20.5: a sound inside the file (its bytes are only kept here).
    doc.sound = Some(grid4d_scene::Sound {
        source: TextureSource::Embedded {
            file_name: "Beat.WAV".to_owned(),
            bytes: b"RIFF beat".as_slice().into(),
        },
        start: -12,
        volume: 80,
    });
    (doc, cache)
}

/// Everything a version 8 file can hold: version 7's, and what Phase 19
/// added.
fn full_v8_document() -> (Document, SimulationCache) {
    let (mut doc, cache) = full_v7_document();
    let (id, n) = doc
        .scene
        .iter()
        .find_map(|(id, node)| match &node.data.kind {
            ObjectKind::Polygon { mesh, .. } if mesh.mesh().point_count() > 0 => Some((id, mesh.mesh().point_count())),
            _ => None,
        })
        .unwrap();
    // 19.2: a level-0 offset. 19.3: two levels, a second layer at 40 % and
    // the three level choices.
    let node = doc.scene.get(id).unwrap();
    let ObjectKind::Polygon { mesh, .. } = &node.data.kind else {
        unreachable!()
    };
    let count = |level| grid4d_geom::multires::count_at(mesh.mesh(), mesh.topology(), level).unwrap();
    let mut sculpt = grid4d_scene::Sculpt::zero(n)
        .subdivided(count(1))
        .subdivided(count(2))
        .with_layer("Scars".into())
        .unwrap();
    *sculpt.layers[0].levels[0].get_mut(0).unwrap() = Vec3::new(0.25, -0.5, 1.25);
    *sculpt.layers[0].levels[2].get_mut(1).unwrap() = Vec3::new(0.0, 0.75, 0.0);
    *sculpt.layers[1].levels[1].get_mut(2).unwrap() = Vec3::new(-0.5, 0.125, 0.5);
    sculpt.layers[1].strength = 0.4;
    // 19.5: shared per-level protection and interpolated face and edge points.
    *sculpt.masks[0].get_mut(0).unwrap() = 0.75;
    sculpt.carry_mask(mesh, 0).unwrap();
    (sculpt.edit, sculpt.view, sculpt.render) = (2, 1, 2);
    doc.scene
        .get_mut(id)
        .unwrap()
        .data
        .tags
        .push(Tag::Sculpt(sculpt.into()));
    let mut layer = grid4d_scene::VertexColour::white(n);
    *layer.values.get_mut(0).unwrap() = [0.2, 0.3, 0.4, 0.5];
    let mut material = Material::new("Point colours");
    material.vertex_colour = layer.name.clone();
    let material = doc.scene.materials_mut().insert(material);
    let tags = &mut doc.scene.get_mut(id).unwrap().data.tags;
    tags.push(Tag::VertexColour(layer));
    tags.push(Tag::Material(grid4d_scene::MaterialTag::new(Some(material))));
    (doc, cache)
}

/// Everything a version 7 file can hold (see `docs/FILE_FORMAT.md`): version
/// 6's, and what Phase 18 added — a field object of every
/// kind with its settings changed, one with a remap curve and its Strength
/// keyed, and an effector whose field list has every kind of layer (18.2);
/// a Picture field linking a texture, a Bend weighted by a field list with a
/// Vertex Map layer, bending an object with a stored and a field-made
/// Vertex Map (18.3); an Along Spline, a Honeycomb and an On Surface
/// Cloner with every setting changed, a Clone Selection, an effector's
/// weight and visibility (18.4); the nine new effectors, linked (18.5); a
/// Matrix that a Cloner and an effector use and Text Clones, every setting
/// changed (18.6); a Fracture of cells with every setting changed, its
/// source, inner material and effector (18.7); a Delay effector in Spring
/// mode whose list has Delay and Decay layers, Trails of two objects (18.8).
fn full_v7_document() -> (Document, SimulationCache) {
    use glam::Vec2;
    use grid4d_geom::field::{
        Blend, Contour, Field, FieldKind, FieldLayer, Interpolation, LayerSource, Modifier, NoiseSpace, NoiseType,
        Remap, Shape,
    };
    let (mut doc, cache) = full_v6_document();
    let mut first = None;
    for tag in ObjectKindTag::FIELDS {
        let mut kind = tag.default_kind();
        let texture = doc.scene.textures().ids().first().copied();
        let ObjectKind::Field { field, texture: link } = &mut kind else {
            unreachable!("a field kind")
        };
        match &mut field.kind {
            FieldKind::Shape(shape) => {
                shape.size = Vec3::new(120.0, 80.0, 60.0);
                shape.fade = 0.4;
                shape.interpolation = Interpolation::EaseOut;
                shape.pipe = 15.0;
                if shape.shape == Shape::Radial {
                    shape.start = 0.5;
                    shape.end = 2.0;
                }
            }
            FieldKind::Random(random) => random.seed = 77,
            FieldKind::Noise(noise) => {
                noise.noise = NoiseType::Value;
                noise.space = NoiseSpace::World;
                noise.scale = 40.0;
                noise.relative = Vec3::new(1.0, 2.0, 0.5);
                noise.octaves = 5;
                noise.speed = 0.25;
                noise.seed = 9;
            }
            FieldKind::Formula(formula) => {
                *formula = grid4d_geom::field::FormulaField::new("x / 100 + index * 0.1");
                formula.frequency = 2.0;
            }
            // Step 18.3: a picture by its texture.
            FieldKind::Picture(picture) => {
                picture.projection = grid4d_geom::field::PictureProjection::Cylindrical;
                picture.size = Vec2::new(300.0, 150.0);
                picture.tiling = Vec2::new(2.0, 1.0);
                picture.offset = Vec2::new(0.25, 0.0);
                *link = texture;
            }
        }
        if tag == ObjectKindTag::SphereField {
            field.remap = Remap {
                enabled: true,
                strength: 0.8,
                invert: true,
                inner_offset: 0.1,
                outer_offset: 0.2,
                min: 0.1,
                max: 0.9,
                clamp_min: false,
                clamp_max: true,
                contour: Contour::Curve(std::sync::Arc::from([Vec2::new(0.0, 0.2), Vec2::new(1.0, 0.7)])),
            };
        }
        if tag == ObjectKindTag::BoxField {
            field.remap.contour = Contour::Steps(5);
        }
        let mut node = Node::new(tag.label(), kind);
        if tag == ObjectKindTag::SphereField {
            node.data.tracks.push(Track {
                param: Param::Object(ObjectParam::Amount),
                curve: Curve::from_keys([Key::new(0.0, 0.2), Key::new(30.0, 1.0)]),
            });
        }
        let id = doc.scene.insert(node);
        first.get_or_insert(id);
    }
    let layer = |source, blend, opacity: f32, enabled: bool| FieldLayer {
        source,
        blend,
        opacity,
        enabled,
    };
    let fields = grid4d_scene::FieldList {
        layers: vec![
            layer(LayerSource::Object(first.unwrap()), Blend::Normal, 1.0, true),
            layer(
                LayerSource::Inline(Field::shape(Shape::Cylinder)),
                Blend::Screen,
                0.5,
                true,
            ),
            layer(LayerSource::Modifier(Modifier::Solid(0.3)), Blend::Overlay, 1.0, false),
            layer(
                LayerSource::Modifier(Modifier::Clamp { min: 0.1, max: 0.8 }),
                Blend::Max,
                1.0,
                true,
            ),
            layer(
                LayerSource::Modifier(Modifier::Remap(Remap {
                    invert: true,
                    ..Remap::default()
                })),
                Blend::Multiply,
                0.75,
                true,
            ),
            layer(LayerSource::Modifier(Modifier::Quantize(6)), Blend::Subtract, 1.0, true),
            layer(LayerSource::Modifier(Modifier::Invert), Blend::Min, 1.0, true),
            layer(LayerSource::Inline(Field::shape(Shape::Torus)), Blend::Add, 1.0, true),
        ],
    };
    // Step 18.3: a deformer weighted by a field object and an inline shape.
    let mut bend = Node::new("Weighted Bend", ObjectKindTag::Bend.default_kind());
    bend.data.fields = grid4d_scene::FieldList {
        layers: vec![
            layer(LayerSource::Object(first.unwrap()), Blend::Normal, 1.0, true),
            layer(
                LayerSource::Inline(Field::shape(Shape::Linear)),
                Blend::Multiply,
                0.6,
                true,
            ),
            layer(LayerSource::Map("Stored".into()), Blend::Min, 1.0, true),
        ],
    };
    // Bending an object with two Vertex Maps: one stored, one made by fields.
    let mut mapped = Node::new(
        "Mapped",
        ObjectKind::polygon(MeshHandle::new(grid4d_geom::primitives::plane(100.0, 100.0, 1, 1))),
    );
    mapped.data.tags.push(Tag::VertexMap(grid4d_scene::VertexMap {
        name: "Stored".into(),
        source: grid4d_scene::MapSource::Stored(Some(vec![0.0f32, 0.25, 0.5, 1.0].into())),
    }));
    mapped.data.tags.push(Tag::VertexMap(grid4d_scene::VertexMap {
        name: "Made".into(),
        source: grid4d_scene::MapSource::Fields(grid4d_scene::FieldList {
            layers: vec![layer(LayerSource::Object(first.unwrap()), Blend::Normal, 1.0, true)],
        }),
    }));
    let mapped = doc.scene.insert(mapped);
    doc.scene.insert_child(mapped, bend).unwrap();
    // Point Offsets on the same object, half strength.
    doc.scene
        .insert_child(
            mapped,
            Node::new(
                ObjectKindTag::PointOffsets.label(),
                ObjectKind::PointOffsets(grid4d_scene::PointOffsets {
                    strength: 0.5,
                    offsets: std::sync::Arc::from([Vec3::ZERO, Vec3::new(1.0, 2.0, 3.0)]),
                }),
            ),
        )
        .unwrap();
    let fielded = doc.scene.insert(Node::new(
        "Fielded",
        ObjectKind::PlainEffector {
            effector: grid4d_geom::effector::Effector {
                weight: 0.25,
                visibility: grid4d_geom::effector::Visibility::Hide,
                ..grid4d_geom::effector::Effector::plain()
            },
            fields,
        },
    ));
    // Step 18.4: the Cloner's new layouts, a Clone Selection.
    {
        use grid4d_geom::cloner::{
            AlongSpline, Cloner, Distribution, Form, Honeycomb, Layout, OffsetDirection, Spread, Surface,
        };
        let path = doc.scene.insert(Node::new("Path", ObjectKindTag::Helix.default_kind()));
        let cloner = |layout, object| ObjectKind::Cloner {
            cloner: Cloner {
                layout,
                ..Cloner::default()
            },
            object,
            effectors: vec![fielded],
        };
        let along = Layout::AlongSpline(AlongSpline {
            spread: Spread::Step,
            count: 7,
            step: 12.5,
            offset: 0.25,
            start: 0.1,
            end: 0.9,
            align: false,
        });
        let mut along = Node::new("Along", cloner(along, Some(path)));
        along.data.tags.push(Tag::CloneSelection(grid4d_scene::CloneSelection {
            name: "Picked".into(),
            clones: std::sync::Arc::new([0, 2, 3, 4, 9_000].into_iter().collect()),
        }));
        doc.scene.insert(along);
        let honeycomb = Layout::Honeycomb(Honeycomb {
            form: Form::Circle,
            columns: 7,
            rows: 3,
            width: 300.0,
            height: 150.0,
            direction: OffsetDirection::Columns,
            offset: 0.25,
        });
        doc.scene.insert(Node::new("Honeycomb", cloner(honeycomb, None)));
        let scattered = Layout::Object(Surface {
            distribution: Distribution::Surface,
            align: false,
            count: 50,
            seed: 7,
        });
        doc.scene.insert(Node::new("Scattered", cloner(scattered, Some(path))));
    }
    // Step 18.5: the nine new effectors, every setting changed, linked.
    {
        use glam::Vec2;
        use grid4d_geom::effector as e;
        use grid4d_scene::EffectorType;
        let id = |name: &str| doc.scene.iter().find(|(_, n)| n.data.name == name).unwrap().0;
        let (target, source, volume) = (id("Path"), id("Honeycomb"), id("Mapped"));
        let texture = doc.scene.textures().ids().first().copied();
        let effects = [
            EffectorType::Picture {
                picture: e::PictureEffector {
                    mapping: e::PictureMapping::Flat,
                    channel: e::PictureChannel::Green,
                    size: Vec2::new(300.0, 150.0),
                    use_picture_color: false,
                },
                texture,
            },
            EffectorType::Formula({
                let mut formula = grid4d_geom::field::FormulaField::new("u * v + index");
                formula.frequency = 2.5;
                formula
            }),
            EffectorType::Step(e::StepEffector {
                curve: Interpolation::EaseIn,
                reverse: true,
            }),
            EffectorType::Time,
            EffectorType::LookAt {
                look: e::LookAt {
                    up: e::LookUp::Z,
                    reverse: true,
                },
                target: Some(target),
            },
            EffectorType::Spacing(e::Spacing {
                mode: e::SpacingMode::Hide,
                radius: 12.5,
                iterations: 4,
            }),
            EffectorType::Volume {
                volume: e::Volume { outside: true },
                object: Some(volume),
            },
            EffectorType::AlongSpline {
                along: e::AlongSplineEffector {
                    mode: e::AlongMode::ByValue,
                    start: 0.25,
                    end: 0.75,
                    align: false,
                },
                spline: Some(target),
            },
            EffectorType::CopyFrom {
                copy: e::CopyFrom {
                    mode: e::CopyMode::PlacementAndColor,
                    offset: -3,
                },
                source: Some(source),
            },
        ];
        let first = doc
            .scene
            .iter()
            .find(|(_, n)| n.data.kind.is_field())
            .map(|(id, _)| id)
            .unwrap();
        for (i, effect) in effects.into_iter().enumerate() {
            let mut kind = ObjectKind::new_effector(effect);
            if let ObjectKind::Effector { effector, fields, .. } = &mut kind {
                effector.strength = 0.5 + i as f32 * 0.125;
                effector.weight = 0.25;
                // The field object layer after the link, to check their order.
                fields
                    .layers
                    .push(FieldLayer::new(LayerSource::Object(first), Blend::Normal));
            }
            let name = ObjectKind::tag(&kind).label();
            doc.scene.insert(Node::new(name, kind));
        }
    }
    // Step 18.6: a Matrix (on the path, with the effector) that a Cloner
    // clones onto; Text Clones of words with the same effector.
    {
        use grid4d_geom::cloner::{Cloner, Distribution, Layout, Radial, Surface};
        let id = |doc: &Document, name: &str| doc.scene.iter().find(|(_, n)| n.data.name == name).unwrap().0;
        let (path, effector) = (id(&doc, "Path"), id(&doc, "Fielded"));
        let matrix = doc.scene.insert(Node::new(
            "Matrix",
            ObjectKind::Matrix {
                cloner: Cloner {
                    layout: Layout::Radial(Radial {
                        count: 9,
                        ..Radial::default()
                    }),
                    clones: grid4d_geom::cloner::CloneOrder::Random,
                    seed: 42,
                    ..Cloner::default()
                },
                object: Some(path),
                effectors: vec![effector],
                show: grid4d_scene::MatrixShow::Points,
                size: 25.0,
            },
        ));
        doc.scene.insert(Node::new(
            "On Matrix",
            ObjectKind::Cloner {
                cloner: Cloner {
                    layout: Layout::Object(Surface {
                        distribution: Distribution::Vertex,
                        ..Surface::default()
                    }),
                    ..Cloner::default()
                },
                object: Some(matrix),
                effectors: Vec::new(),
            },
        ));
        let mut clones = grid4d_scene::TextClones::default();
        clones.text.text = "Hello world".into();
        clones.text.height = 80.0;
        clones.text.align = grid4d_geom::spline::TextAlign::Center;
        clones.extrusion.offset = 12.5;
        clones.extrusion.subdivision = 3;
        clones.extrusion.end_cap = false;
        clones.pieces = grid4d_scene::TextPieces::Words;
        let inner = doc.scene.materials().ids().first().copied();
        let fracture = doc.scene.insert(Node::new(
            ObjectKindTag::Fracture.label(),
            ObjectKind::Fracture {
                fracture: grid4d_scene::Fracture {
                    mode: grid4d_scene::FractureMode::Cells,
                    points: grid4d_scene::CellPoints::ObjectPoints,
                    count: 7,
                    seed: 99,
                    gap: 1.5,
                    select_inner: false,
                },
                source: Some(path),
                inner,
                effectors: vec![effector],
            },
        ));
        doc.scene
            .insert_child(fracture, Node::new("Shard", ObjectKindTag::Cube.default_kind()))
            .unwrap();
        // Step 18.8.
        let mut delay = ObjectKind::new_effector(grid4d_scene::EffectorType::Delay(grid4d_geom::follow::Follow {
            mode: grid4d_geom::follow::FollowMode::Spring,
            strength: 0.3,
            damping: 0.45,
            frames: 12,
        }));
        if let Some(list) = delay.fields_mut() {
            list.layers = vec![
                FieldLayer::new(
                    LayerSource::Modifier(Modifier::Delay(grid4d_geom::follow::Follow {
                        strength: 0.25,
                        ..grid4d_geom::follow::Follow::default()
                    })),
                    Blend::Normal,
                ),
                FieldLayer::new(LayerSource::Modifier(Modifier::Decay(0.75)), Blend::Max),
            ];
        }
        doc.scene.insert(Node::new(ObjectKindTag::DelayEffector.label(), delay));
        doc.scene.insert(Node::new(
            ObjectKindTag::Trails.label(),
            ObjectKind::Trails(grid4d_scene::Trails {
                objects: vec![path, fracture],
                mode: grid4d_scene::TrailMode::Paths,
                last_frames: false,
                frames: 45,
                step: 3,
                smooth: true,
                close: true,
            }),
        ));
        doc.scene.insert(Node::new(
            ObjectKindTag::TextClones.label(),
            ObjectKind::TextClones {
                clones,
                effectors: vec![effector],
            },
        ));
    }
    (doc, cache)
}

/// Everything a version 6 file can hold, which 1.3 froze (`full_v6.g4d`; never
/// change it): version 5's, and what Phase 17 added — a Boolean with every setting
/// changed and its two inputs (17.3); a Symmetry and a Join with every
/// setting changed, an Instance of the sphere (17.4); a Spline Boolean and a
/// Reduce with every setting changed, the Reduce's Keep keyed (17.5); a
/// polygon object with creases and hard edges, a weighted Phong tag, the
/// Boolean's hard cut edges and the Reduce's Keep Hard Edges off (17.8);
/// the six new deformers with every setting changed and their links, a
/// Follow Spline's Path Offset keyed (17.9).
fn full_v6_document() -> (Document, SimulationCache) {
    let (mut doc, cache) = full_v5_document();
    let boolean = doc.scene.insert(Node::new(
        "Boolean",
        ObjectKind::Boolean(grid4d_scene::Boolean {
            mode: grid4d_scene::BooleanMode::Intersect,
            merge_faces: false,
            select_cut_edges: false,
            weld: 0.5,
            hard_cut_edges: true,
        }),
    ));
    doc.scene
        .insert_child(boolean, Node::new("Block", ObjectKindTag::Cube.default_kind()))
        .unwrap();
    doc.scene
        .insert_child(boolean, Node::new("Ball", ObjectKindTag::Sphere.default_kind()))
        .unwrap();
    let symmetry = doc.scene.insert(Node::new(
        "Symmetry",
        ObjectKind::Symmetry(grid4d_geom::symmetry::Symmetry {
            plane: grid4d_geom::symmetry::MirrorPlane::Xz,
            weld: false,
            tolerance: 0.25,
            hold: false,
            flip: true,
        }),
    ));
    doc.scene
        .insert_child(symmetry, Node::new("Half", ObjectKindTag::Cube.default_kind()))
        .unwrap();
    let join = doc.scene.insert(Node::new(
        "Join",
        ObjectKind::Join(grid4d_scene::Join {
            weld: false,
            tolerance: 2.5,
        }),
    ));
    doc.scene
        .insert_child(join, Node::new("Part", ObjectKindTag::Cube.default_kind()))
        .unwrap();
    let sphere = doc.scene.iter().find(|(_, n)| n.data.name == "Sphere").unwrap().0;
    doc.scene.insert(Node::new(
        "Instance",
        ObjectKind::Instance {
            reference: Some(sphere),
        },
    ));
    let spline_boolean = doc.scene.insert(Node::new(
        "Spline Boolean",
        ObjectKind::SplineBoolean(grid4d_geom::spline_boolean::SplineBoolean {
            mode: grid4d_geom::spline_boolean::SplineBooleanMode::Exclusive,
            plane: grid4d_geom::spline::SplinePlane::ZY,
        }),
    ));
    for name in ["Ring A", "Ring B"] {
        doc.scene
            .insert_child(spline_boolean, Node::new(name, ObjectKindTag::Circle.default_kind()))
            .unwrap();
    }
    let mut reduce = Node::new(
        "Reduce",
        ObjectKind::Reduce(grid4d_scene::Reduce {
            keep: 0.25,
            keep_borders: false,
            keep_seams: false,
            keep_hard: false,
            together: false,
        }),
    );
    reduce.data.tracks.push(Track {
        param: Param::Object(ObjectParam::Keep),
        curve: Curve::from_keys([Key::new(0.0, 1.0), Key::new(10.0, 0.25)]),
    });
    let reduce = doc.scene.insert(reduce);
    doc.scene
        .insert_child(reduce, Node::new("Heavy", ObjectKindTag::Sphere.default_kind()))
        .unwrap();
    // Step 17.8: creases at two values, hard edges, weighted normals.
    let cube = grid4d_geom::primitives::cube(Vec3::splat(100.0), [1, 1, 1]);
    let mut state = ComponentState::default();
    state.creases.extend([(0u32, 100u8), (1, 100), (5, 35)]);
    state.hard.insert_range(8..12);
    let mut creased = Node::new(
        "Creased",
        ObjectKind::Polygon {
            mesh: MeshHandle::new(cube),
            components: Components::new(state),
        },
    );
    creased.data.tags.push(Tag::Phong {
        angle_limit: true,
        angle: 0.5,
        weighted: true,
    });
    doc.scene.insert(creased);
    // Step 17.9: the deformers under a cube, linked to a circle, the sphere
    // and the first texture.
    use grid4d_geom::deformers as d;
    let host = doc
        .scene
        .insert(Node::new("Deformed", ObjectKindTag::Cube.default_kind()));
    let path = doc
        .scene
        .insert(Node::new("Path", ObjectKindTag::Circle.default_kind()));
    let picture = doc.scene.textures().ids()[0];
    let mut follow = Node::new(
        "Follow Spline",
        ObjectKind::FollowSpline {
            follow: d::FollowSpline {
                axis: d::AxisDirection::MinusZ,
                fit: d::PathFit::FitToSpline,
                offset: 0.25,
                strength: 0.75,
            },
            spline: Some(path),
        },
    );
    follow.data.tracks.push(Track {
        param: Param::Object(ObjectParam::PathOffset),
        curve: Curve::from_keys([Key::new(0.0, 0.0), Key::new(20.0, 1.0)]),
    });
    let deformers = [
        Node::new(
            "Wrap",
            ObjectKind::Wrap(d::Wrap {
                shape: d::WrapShape::Sphere,
                width: 300.0,
                height: 150.0,
                radius: 80.0,
                start: -1.0,
                end: 2.0,
                strength: 0.5,
            }),
        ),
        follow,
        Node::new(
            "Displace",
            ObjectKind::Displace {
                displace: d::Displace {
                    source: d::DisplaceSource::Texture,
                    mapping: d::DisplaceMapping::Flat,
                    noise_scale: 20.0,
                    octaves: 5,
                    seed: 7,
                    height: 12.0,
                    mid: 0.25,
                    direction: d::DisplaceDirection::Y,
                    strength: 0.8,
                },
                texture: Some(picture),
            },
        ),
        Node::new(
            "Project to Surface",
            ObjectKind::ProjectToSurface {
                project: d::ProjectToSurface {
                    mode: d::ProjectMode::AlongNormal,
                    offset: 2.0,
                    strength: 0.9,
                },
                target: Some(sphere),
            },
        ),
        Node::new(
            "Smooth",
            ObjectKind::Smooth(d::Smooth {
                iterations: 25,
                keep_volume: false,
                keep_borders: false,
                strength: 0.6,
            }),
        ),
        Node::new(
            "Explode",
            ObjectKind::Explode(d::Explode {
                strength: 0.4,
                distance: 150.0,
                variation: 0.2,
                spin: 1.5,
                end_size: 0.5,
                seed: 3,
            }),
        ),
    ];
    for deformer in deformers {
        doc.scene.insert_child(host, deformer).unwrap();
    }
    (doc, cache)
}

/// Everything a version 5 file can hold, which 1.2 froze (`full_v5.g4d`; never
/// change it): version 4's, and what Phase 16 added — the light-transport
/// switches off and an area light with every area field set (16.2), a Sky and
/// an Environment (16.3), linking (16.4), a lens and motion blur (16.5),
/// passes (16.6), adaptive sampling and the denoiser (16.7), a region (16.8),
/// subsurface and displacement (16.10).
fn full_v5_document() -> (Document, SimulationCache) {
    let (mut doc, cache) = full_v4_document();
    doc.render.clamp_indirect = false;
    doc.render.emissive_lights = false;
    // Step 16.5: motion blur, a camera with depth of field focused on the
    // sphere and a bladed aperture.
    doc.render.motion_blur = true;
    doc.render.segments = 5;
    // Step 16.6: render passes, PNG passes as files of their own.
    doc.render.passes = [
        grid4d_scene::Pass::Depth,
        grid4d_scene::Pass::DiffuseDirect,
        grid4d_scene::Pass::ObjectId,
        grid4d_scene::Pass::LightGroups,
    ]
    .into_iter()
    .collect();
    doc.render.png_passes = grid4d_scene::PngPasses::OneFilePerPass;
    // Step 16.7: adaptive sampling.
    doc.render.adaptive = true;
    doc.render.min_samples = 8;
    doc.render.noise_threshold = grid4d_scene::NoiseThreshold::from_thousandths(25);
    doc.render.denoise = grid4d_scene::Denoise::Final;
    doc.render.denoise_strength = 80;
    // Step 16.8: a render region, used for final renders too.
    doc.render.region = grid4d_scene::RenderRegion::new(1000, 2000, 6000, 8000);
    doc.render.region_final = true;
    // Step 16.10: a material with subsurface scattering.
    let mut wax = Material::new("Wax");
    wax.subsurface = 0.8;
    wax.subsurface_color = Some([0.9, 0.6, 0.3]);
    wax.subsurface_radius = [2.0, 1.0, 0.5];
    wax.subsurface_scale = 3.0;
    // A displaced material.
    wax.displace = true;
    wax.displacement_mid = 0.25;
    wax.displacement_level = 5;
    doc.render.displacement_budget = 50;
    doc.scene.materials_mut().insert(wax);
    let sphere = doc.scene.iter().find(|(_, n)| n.data.name == "Sphere").unwrap().0;
    doc.scene.insert(Node::new(
        "Lens Camera",
        ObjectKind::Camera {
            fov_y_deg: 30.0,
            lens: grid4d_scene::Lens {
                depth_of_field: true,
                focus_distance: 350.0,
                focus_object: Some(sphere),
                f_stop: 1.4,
                blades: 6,
                blade_rotation: 0.25,
                shutter: 0.75,
                shutter_position: grid4d_scene::ShutterPosition::Closing,
            },
        },
    ));
    doc.scene.insert(Node::new(
        "Area Light",
        ObjectKind::Light {
            color: [1.0, 0.9, 0.8],
            intensity: 2.5,
            light_type: grid4d_scene::LightType::Area,
            details: grid4d_scene::LightDetails {
                area_shape: grid4d_scene::AreaShape::Disc,
                area_size: [80.0, 40.0],
                area_visible: true,
                two_sided: true,
                ..grid4d_scene::LightDetails::default()
            },
            shadow: grid4d_scene::LightShadow::Area,
            // Step 16.4: it lights only the cube and the sphere, in a group.
            linking: grid4d_scene::Linking {
                mode: grid4d_scene::LinkMode::Include,
                objects: ["Cube", "Sphere"]
                    .map(|name| doc.scene.iter().find(|(_, n)| n.data.name == name).unwrap().0)
                    .to_vec(),
            },
            group: "Key".to_owned(),
        },
    ));
    // Step 16.3: a Sky with its sun placed by angles (its elevation keyed)
    // and an Environment showing the embedded texture.
    let mut sky = Node::new(
        "Sky",
        ObjectKind::Sky(grid4d_scene::Sky {
            placement: grid4d_scene::SunPlacement::Angles,
            elevation: 0.5,
            azimuth: 2.0,
            turbidity: 4.5,
            intensity: 1.5,
            sun: true,
            sun_size: 3.0,
            sun_intensity: 0.75,
            visible: false,
            group: "Daylight".to_owned(),
        }),
    );
    sky.data.tracks.push(Track {
        param: Param::Object(ObjectParam::Elevation),
        curve: Curve::from_keys([Key::new(0.0, 0.5), Key::new(10.0, 0.25)]),
    });
    doc.scene.insert(sky);
    let checker = doc.scene.textures().ids()[1];
    doc.scene.insert(Node::new(
        "Environment",
        ObjectKind::Environment(grid4d_scene::Environment {
            texture: Some(checker),
            intensity: 2.0,
            rotation: -1.0,
            visible: true,
            group: String::new(),
        }),
    ));
    (doc, cache)
}

/// Everything a version 4 file can hold, which 1.1 froze (`full_v4.g4d`; never
/// change it): version 3's, and what Phase 15 added — its mesh has UVs (15.2);
/// a linked and an embedded texture (15.3); material channels and Material
/// tags' projections (15.4); seams (15.7b); a texture's picture channel (15.8).
fn full_v4_document() -> (Document, SimulationCache) {
    let (mut doc, cache) = full_v3_document();
    let textures = doc.scene.textures_mut();
    textures.insert(Texture::linked(PathBuf::from("maps/wood.jpg")));
    let pixels = [255u8, 0, 0, 255, 0, 255, 0, 255, 0, 0, 255, 255, 255, 255, 255, 255];
    let png = grid4d_io::png_bytes(2, 2, grid4d_io::Channels::Rgba, &pixels).unwrap();
    textures.insert(Texture {
        name: "Checker".to_owned(),
        source: TextureSource::Embedded {
            file_name: "checker.png".to_owned(),
            bytes: png.into(),
        },
        color_space: ColorSpace::Linear,
    });
    let id = doc.scene.iter().find(|(_, n)| n.data.name == "Mesh").unwrap().0;
    let node = doc.scene.get_mut(id).unwrap();
    let ObjectKind::Polygon { mesh, components } = &mut node.data.kind else {
        unreachable!("the Mesh is a polygon object")
    };
    *mesh = MeshHandle::new(grid4d_geom::primitives::cube(Vec3::splat(80.0), [1, 2, 1]));
    // UV seams around one side (15.7b).
    components.make_mut().seams.insert_range(4..8);

    // A material with every channel away from its default and textures on
    // two channels (15.4).
    let (wood, checker) = {
        let ids = doc.scene.textures().ids();
        (ids[0], ids[1])
    };
    let mut glass = Material::new("Glass");
    glass.specular = 0.7;
    glass.normal_strength = 1.5;
    glass.bump_height = 0.25;
    glass.emission = [0.1, 0.2, 0.3];
    glass.emission_strength = 4.0;
    glass.opacity = 0.9;
    glass.opacity_threshold = 0.25;
    glass.transmission = 1.0;
    glass.ior = 1.33;
    glass.clearcoat = 0.5;
    glass.clearcoat_roughness = 0.1;
    glass.two_sided = true;
    *glass.map_mut(Channel::BaseColor) = Some(TextureSlot::new(wood));
    *glass.map_mut(Channel::Roughness) = Some(TextureSlot {
        tiling: [4.0, 2.0],
        offset: [0.5, 0.25],
        range: [0.2, 0.8],
        strength: 0.75,
        // Its green channel, as glTF packs roughness (15.8).
        source: grid4d_scene::PictureChannel::Green,
        ..TextureSlot::new(checker)
    });
    doc.scene.materials_mut().insert(glass);

    // A second Material tag over the first, every projection field set (15.4).
    let red = doc.scene.materials().ids()[0];
    let sphere = doc.scene.iter().find(|(_, n)| n.data.name == "Sphere").unwrap().0;
    let tagged = doc
        .scene
        .iter()
        .find(|(_, n)| n.data.tags.iter().any(|t| matches!(t, Tag::Material(_))))
        .unwrap()
        .0;
    let tags = &mut doc.scene.get_mut(tagged).unwrap().data.tags;
    let at = tags.iter().position(|t| matches!(t, Tag::Material(_))).unwrap() + 1;
    tags.insert(
        at,
        Tag::Material(grid4d_scene::MaterialTag {
            material: Some(red),
            projection: grid4d_scene::Projection::Box,
            offset: [0.25, -0.5],
            tiling: [2.0, 3.0],
            rotation: 0.5,
            placement: Some(grid4d_scene::Placement {
                position: Vec3::new(1.0, 2.0, 3.0),
                rotation: Vec3::new(0.25, 0.0, 0.0),
                size: Vec3::new(4.0, 5.0, 6.0),
            }),
            camera: Some(sphere),
        }),
    );
    (doc, cache)
}

/// Everything a version 3 file can hold, which 1.0 froze (`full_v3.g4d`; never
/// change it): every kind of object at its defaults, a mesh with
/// selected and hidden components, a plugin object with every kind of value
/// (no plugin needed), a hierarchy, every tag, tracks (transform, an object
/// parameter, a plugin value; every interpolation and manual tangents),
/// materials, layers, takes (one active with Main's values beside it, one
/// with its own overrides), changed render and simulation settings, and a
/// saved simulation with a clone.
fn full_v3_document() -> (Document, SimulationCache) {
    let mut doc = Document::new("Full");
    let mut red = Material::new("Red");
    red.color = [0.8, 0.1, 0.1];
    red.roughness = 0.25;
    red.metallic = 1.0;
    red.emission = [0.5, 0.0, 0.0];
    let red = doc.scene.materials_mut().insert(red);
    let mut props = Layer::new("Props", Layer::COLORS[2]);
    props.switches.locked = true;
    props.switches.render = false;
    let props = doc.scene.layers_mut().insert(props);

    // Every kind version 3 has, at its defaults, inside a group.
    let group = doc.scene.insert(Node::new("Everything", ObjectKind::Null));
    for tag in ObjectKindTag::ALL
        .into_iter()
        .filter(|t| !VERSION_5_KINDS.contains(t) && !VERSION_6_KINDS.contains(t) && !VERSION_7_KINDS.contains(t))
        .filter(|t| !VERSION_10_KINDS.contains(t))
    {
        doc.scene
            .insert_child(group, Node::new(tag.label(), tag.default_kind()))
            .unwrap();
    }
    let id = |doc: &Document, name: &str| doc.scene.iter().find(|(_, n)| n.data.name == name).unwrap().0;

    // A mesh with flagged components.
    let mut state = ComponentState::default();
    state.selected.points.extend([0, 1, 2]);
    state.selected.edges.insert_range(0..4);
    state.hidden.polygons.insert(5);
    doc.scene.insert(Node::new(
        "Mesh",
        ObjectKind::Polygon {
            mesh: MeshHandle::new(without_uvs(grid4d_geom::primitives::cube(Vec3::splat(80.0), [1, 2, 1]))),
            components: Components::new(state),
        },
    ));

    // A plugin object with every kind of value.
    let mut gear = PluginObject::new("example.gear");
    gear.set("Radius", PluginValue::Float(120.0));
    gear.set("Teeth", PluginValue::Int(16));
    gear.set("Hole", PluginValue::Bool(true));
    gear.set("Shape", PluginValue::Choice(2));
    gear.set("Axis", PluginValue::Vector(Vec3::new(0.0, 1.0, 0.0)));
    gear.set("Tint", PluginValue::Color([0.2, 0.4, 0.6]));
    let mut gear = Node::new("Gear", ObjectKind::Plugin(gear));
    gear.data.tracks.push(Track {
        param: Param::Object(ObjectParam::Plugin(0)),
        curve: Curve::from_keys([Key::new(0.0, 120.0), Key::new(30.0, 60.0)]),
    });
    doc.scene.insert(gear);

    // A cube with every tag, on a layer, animated.
    let (cube, sphere) = (id(&doc, "Cube"), id(&doc, "Sphere"));
    let mut data = doc.scene.get(cube).unwrap().data.clone();
    data.layer = Some(props);
    data.transform.rotation = Vec3::new(0.5, 0.25, 0.0);
    data.tags = vec![
        Tag::Phong {
            angle_limit: true,
            angle: 0.6,
            weighted: false,
        },
        Tag::Protection {
            position: true,
            scale: false,
            rotation: true,
        },
        Tag::Target(grid4d_scene::Target {
            target: Some(sphere),
            ..grid4d_scene::Target::default()
        }),
        Tag::Material(grid4d_scene::MaterialTag::new(Some(red))),
        Tag::Dynamics(Body::rigid()),
    ];
    data.tracks = vec![
        Track {
            param: Param::Position(Axis::X),
            curve: Curve::from_keys([
                Key {
                    interpolation: Interpolation::Linear,
                    ..Key::new(0.0, 0.0)
                },
                Key {
                    tangents: Tangents::Manual {
                        left: (4.0, -10.0),
                        right: (6.0, 15.0),
                    },
                    ..Key::new(12.5, 100.0)
                },
                Key {
                    interpolation: Interpolation::Step,
                    ..Key::new(24.0, 50.0)
                },
            ]),
        },
        Track {
            param: Param::Object(ObjectParam::Size(Axis::Y)),
            curve: Curve::from_keys([Key::new(0.0, 200.0), Key::new(10.0, 300.0)]),
        },
    ];
    doc.scene.get_mut(cube).unwrap().data = data;

    // Settings away from their defaults.
    doc.render.width = 640;
    doc.render.height = 360;
    doc.render.samples = 16;
    doc.simulation.enabled = true;
    doc.simulation.gravity = Vec3::new(0.0, -490.0, 0.0);

    // Takes: "Night" active (the cube's colour and size overridden), "Day"
    // with an override of its own.
    let night = doc.takes.insert(Take::new("Night"));
    let day = doc.takes.insert(Take::new("Day"));
    doc.takes.render_take = Some(day);
    doc.apply(SceneEdit::SwitchTake(Some(night))).unwrap();
    let mut data = doc.scene.get(cube).unwrap().data.clone();
    data.display_color = [0.1, 0.1, 0.4];
    data.kind = ObjectKind::Cube {
        size: Vec3::splat(150.0),
        segments: [2, 2, 2],
    };
    let inverse = doc.apply(SceneEdit::SetData { id: cube, data }).unwrap();
    doc.record_in_take(&[inverse]).unwrap();
    let mut moved = doc.scene.get(sphere).unwrap().data.transform;
    moved.position.y = 75.0;
    doc.takes
        .get_mut(day)
        .unwrap()
        .objects
        .insert(sphere, vec![Override::Transform(moved)]);

    // A saved simulation: the cube and a Cloner's clone, two frames.
    let cloner = id(&doc, "Cloner");
    let cache = SimulationCache {
        start: 0,
        bodies: vec![
            CachedBody {
                node: cube,
                clone: None,
                scale: Vec3::ONE,
            },
            CachedBody {
                node: cloner,
                clone: Some(2),
                scale: Vec3::new(1.0, 2.0, 1.0),
            },
        ],
        poses: (0..4)
            .map(|i| {
                let i = f32::from(u8::try_from(i).unwrap());
                (Vec3::new(i, 10.0 - i, 0.0), Quat::from_rotation_y(i * 0.25))
            })
            .collect(),
    };
    (doc, cache)
}

/// An archive's entries, in order, decompressed.
fn entries(bytes: &[u8]) -> Vec<(String, Vec<u8>)> {
    let mut archive = zip::ZipArchive::new(Cursor::new(bytes)).unwrap();
    (0..archive.len())
        .map(|i| {
            let mut entry = archive.by_index(i).unwrap();
            let mut data = Vec::new();
            entry.read_to_end(&mut data).unwrap();
            (entry.name().unwrap().into_owned(), data)
        })
        .collect()
}

#[test]
fn the_golden_document_matches_the_golden_file() {
    let bytes = grid4d_io::to_bytes(&golden_document()).unwrap();
    let path = fixture_path(GOLDEN);
    if std::env::var_os("GRID4D_UPDATE_FIXTURES").is_some() {
        fs::write(&path, &bytes).unwrap();
    }
    // Check reading here too. A separate reader test can race the first
    // generation of this fixture when the format version changes.
    assert_same_entries(&bytes, &fs::read(&path).unwrap());
    let doc = grid4d_io::load(&path).unwrap();
    assert_eq!(outline(&doc), DEMO_OUTLINE.map(|(d, n)| (d, n.to_owned())));
    assert_eq!(doc.time.fps(), 30);
    let reference = golden_document();
    let kind = |doc: &Document| {
        let node = doc.scene.iter().find(|(_, n)| n.data.name == "Box").unwrap().1;
        node.data.kind.clone()
    };
    assert_eq!(kind(&doc), kind(&reference), "the mesh, point for point");
}

/// Compares an archive with a fixture entry by entry (the JSON as text, for a
/// readable diff).
fn assert_same_entries(bytes: &[u8], fixture: &[u8]) {
    let (written, golden) = (entries(bytes), entries(fixture));
    let names = |e: &[(String, Vec<u8>)]| e.iter().map(|(n, _)| n.clone()).collect::<Vec<_>>();
    assert_eq!(names(&written), names(&golden));
    let text = |e: &[(String, Vec<u8>)]| String::from_utf8(e[0].1.clone()).unwrap();
    assert_eq!(
        text(&written),
        text(&golden),
        "the current file format changed; see the note at the top of this file"
    );
    for ((name, a), (_, b)) in written.iter().zip(&golden).skip(1) {
        assert!(a == b, "{name} changed");
    }
}

#[test]
fn everything_version_10_holds_matches_its_golden_file_and_round_trips() {
    let (doc, cache) = full_document();
    let bytes = grid4d_io::to_bytes_with_cache(&doc, Some(&cache)).unwrap();
    let path = fixture_path(FULL);
    if std::env::var_os("GRID4D_UPDATE_FIXTURES").is_some() {
        fs::write(&path, &bytes).unwrap();
    }
    let fixture = fs::read(&path).unwrap();
    assert_same_entries(&bytes, &fixture);
    let json = String::from_utf8(entries(&fixture)[0].1.clone()).unwrap();
    assert!(json.contains("\"version\": 10"), "the current fixture is version 10");
    for kind in ObjectKindTag::ALL {
        let name = format!("\"name\": \"{}\"", kind.label());
        assert!(json.contains(&name), "{name} is in the fixture");
    }

    // Loaded and saved again: the same file, so nothing was lost.
    let (loaded, back) = grid4d_io::from_bytes_with_cache(&fixture).unwrap();
    assert_eq!(loaded.scene.len(), doc.scene.len());
    assert_eq!(loaded.takes.ids().len(), 2);
    let again = grid4d_io::to_bytes_with_cache(&loaded, back.as_ref()).unwrap();
    assert_same_entries(&again, &fixture);
}

#[test]
fn everything_version_9_held_still_loads_the_same() {
    // As for version 7 below.
    let fixture = fs::read(fixture_path(FULL_V9)).unwrap();
    let (loaded, cache) = grid4d_io::from_bytes_with_cache(&fixture).unwrap();
    let (doc, expected_cache) = full_v9_document();
    assert_same_entries(
        &grid4d_io::to_bytes_with_cache(&loaded, cache.as_ref()).unwrap(),
        &grid4d_io::to_bytes_with_cache(&doc, Some(&expected_cache)).unwrap(),
    );
    let json = String::from_utf8(entries(&fixture)[0].1.clone()).unwrap();
    assert!(json.contains("\"version\": 9"), "the frozen file is version 9");
}

#[test]
fn the_version_9_golden_file_still_loads_the_same() {
    let doc = grid4d_io::load(&fixture_path(DEMO_V9)).unwrap();
    assert_eq!(outline(&doc), DEMO_OUTLINE.map(|(d, n)| (d, n.to_owned())));
    assert_same_entries(
        &grid4d_io::to_bytes(&doc).unwrap(),
        &grid4d_io::to_bytes(&golden_document()).unwrap(),
    );
}

#[test]
fn everything_version_8_held_still_loads_the_same() {
    // As for version 7 below.
    let fixture = fs::read(fixture_path(FULL_V8)).unwrap();
    let (loaded, cache) = grid4d_io::from_bytes_with_cache(&fixture).unwrap();
    let (doc, expected_cache) = full_v8_document();
    assert_same_entries(
        &grid4d_io::to_bytes_with_cache(&loaded, cache.as_ref()).unwrap(),
        &grid4d_io::to_bytes_with_cache(&doc, Some(&expected_cache)).unwrap(),
    );
    let json = String::from_utf8(entries(&fixture)[0].1.clone()).unwrap();
    assert!(json.contains("\"version\": 8"), "the frozen file is version 8");
}

#[test]
fn the_version_8_golden_file_still_loads_the_same() {
    let doc = grid4d_io::load(&fixture_path(DEMO_V8)).unwrap();
    assert_eq!(outline(&doc), DEMO_OUTLINE.map(|(d, n)| (d, n.to_owned())));
    assert_same_entries(
        &grid4d_io::to_bytes(&doc).unwrap(),
        &grid4d_io::to_bytes(&golden_document()).unwrap(),
    );
}

#[test]
fn everything_version_7_held_still_loads_the_same() {
    // Read from the frozen file and saved: exactly what the current version
    // writes for the same document, so version 7's meaning has not moved.
    // From bytes, without a folder: the linked texture's path stays relative.
    let fixture = fs::read(fixture_path(FULL_V7)).unwrap();
    let (loaded, cache) = grid4d_io::from_bytes_with_cache(&fixture).unwrap();
    let (doc, expected_cache) = full_v7_document();
    assert_same_entries(
        &grid4d_io::to_bytes_with_cache(&loaded, cache.as_ref()).unwrap(),
        &grid4d_io::to_bytes_with_cache(&doc, Some(&expected_cache)).unwrap(),
    );
    let json = String::from_utf8(entries(&fixture)[0].1.clone()).unwrap();
    assert!(json.contains("\"version\": 7"), "the frozen file is version 7");
}

#[test]
fn the_version_7_golden_file_still_loads_the_same() {
    let doc = grid4d_io::load(&fixture_path(DEMO_V7)).unwrap();
    assert_eq!(outline(&doc), DEMO_OUTLINE.map(|(d, n)| (d, n.to_owned())));
    assert_same_entries(
        &grid4d_io::to_bytes(&doc).unwrap(),
        &grid4d_io::to_bytes(&golden_document()).unwrap(),
    );
}

#[test]
fn everything_version_6_held_still_loads_the_same() {
    // Read from the frozen file and saved: exactly what the current version
    // writes for the same document, so version 6's meaning has not moved.
    // From bytes, without a folder: the linked texture's path stays relative.
    let fixture = fs::read(fixture_path(FULL_V6)).unwrap();
    let (loaded, cache) = grid4d_io::from_bytes_with_cache(&fixture).unwrap();
    let (doc, expected_cache) = full_v6_document();
    assert_same_entries(
        &grid4d_io::to_bytes_with_cache(&loaded, cache.as_ref()).unwrap(),
        &grid4d_io::to_bytes_with_cache(&doc, Some(&expected_cache)).unwrap(),
    );
    let json = String::from_utf8(entries(&fixture)[0].1.clone()).unwrap();
    assert!(json.contains("\"version\": 6"), "the frozen file is version 6");
}

#[test]
fn the_version_6_golden_file_still_loads_the_same() {
    let doc = grid4d_io::load(&fixture_path(DEMO_V6)).unwrap();
    assert_eq!(outline(&doc), DEMO_OUTLINE.map(|(d, n)| (d, n.to_owned())));
    assert_same_entries(
        &grid4d_io::to_bytes(&doc).unwrap(),
        &grid4d_io::to_bytes(&golden_document()).unwrap(),
    );
}

#[test]
fn everything_version_5_held_still_loads_the_same() {
    // Read from the frozen file and saved: exactly what the current version
    // writes for the same document, so version 5's meaning has not moved.
    // From bytes, without a folder: the linked texture's path stays relative.
    let fixture = fs::read(fixture_path(FULL_V5)).unwrap();
    let (loaded, cache) = grid4d_io::from_bytes_with_cache(&fixture).unwrap();
    let (doc, expected_cache) = full_v5_document();
    assert_same_entries(
        &grid4d_io::to_bytes_with_cache(&loaded, cache.as_ref()).unwrap(),
        &grid4d_io::to_bytes_with_cache(&doc, Some(&expected_cache)).unwrap(),
    );
    let json = String::from_utf8(entries(&fixture)[0].1.clone()).unwrap();
    assert!(json.contains("\"version\": 5"), "the frozen file is version 5");
}

#[test]
fn the_version_5_golden_file_still_loads_the_same() {
    let doc = grid4d_io::load(&fixture_path(DEMO_V5)).unwrap();
    assert_eq!(outline(&doc), DEMO_OUTLINE.map(|(d, n)| (d, n.to_owned())));
    assert_same_entries(
        &grid4d_io::to_bytes(&doc).unwrap(),
        &grid4d_io::to_bytes(&golden_document()).unwrap(),
    );
}

#[test]
fn everything_version_4_held_still_loads_the_same() {
    // Read from the frozen file and saved: exactly what the current version
    // writes for the same document, so version 4's meaning has not moved.
    // From bytes, without a folder: the linked texture's path stays relative.
    let fixture = fs::read(fixture_path(FULL_V4)).unwrap();
    let (loaded, cache) = grid4d_io::from_bytes_with_cache(&fixture).unwrap();
    let (doc, expected_cache) = full_v4_document();
    assert_same_entries(
        &grid4d_io::to_bytes_with_cache(&loaded, cache.as_ref()).unwrap(),
        &grid4d_io::to_bytes_with_cache(&doc, Some(&expected_cache)).unwrap(),
    );
    let json = String::from_utf8(entries(&fixture)[0].1.clone()).unwrap();
    assert!(json.contains("\"version\": 4"), "the frozen file is version 4");
}

#[test]
fn the_version_4_golden_file_still_loads_the_same() {
    let doc = grid4d_io::load(&fixture_path(DEMO_V4)).unwrap();
    assert_eq!(outline(&doc), DEMO_OUTLINE.map(|(d, n)| (d, n.to_owned())));
    assert_same_entries(
        &grid4d_io::to_bytes(&doc).unwrap(),
        &grid4d_io::to_bytes(&golden_document()).unwrap(),
    );
}

#[test]
fn everything_version_3_held_still_loads_the_same() {
    // Read from the frozen file and saved: exactly what the current version
    // writes for the same document, so version 3's meaning has not moved.
    let (loaded, cache) = grid4d_io::load_with_cache(&fixture_path(FULL_V3)).unwrap();
    let (doc, expected_cache) = full_v3_document();
    assert_same_entries(
        &grid4d_io::to_bytes_with_cache(&loaded, cache.as_ref()).unwrap(),
        &grid4d_io::to_bytes_with_cache(&doc, Some(&expected_cache)).unwrap(),
    );
}

#[test]
fn the_version_3_golden_file_still_loads_the_same() {
    let doc = grid4d_io::load(&fixture_path(DEMO_V3)).unwrap();
    assert_eq!(outline(&doc), DEMO_OUTLINE.map(|(d, n)| (d, n.to_owned())));
    assert_same_entries(
        &grid4d_io::to_bytes(&doc).unwrap(),
        &grid4d_io::to_bytes(&golden_v3_document()).unwrap(),
    );
}

#[test]
fn the_first_version_3_fixture_still_loads() {
    let doc = grid4d_io::load(&fixture_path(DEMO_V3_INITIAL)).unwrap();
    assert_eq!(outline(&doc), DEMO_OUTLINE.map(|(d, n)| (d, n.to_owned())));
    let node = doc.scene.iter().find(|(_, n)| n.data.name == "Box").unwrap().1;
    let ObjectKind::Polygon { mesh, components } = &node.data.kind else {
        panic!("the Box is a polygon object");
    };
    assert_eq!(mesh.mesh().point_count(), 12);
    assert_eq!(*components, Components::default(), "nothing selected before 4.1");
}

#[test]
fn the_version_2_fixture_still_loads() {
    let doc = grid4d_io::load(&fixture_path(DEMO_V2)).unwrap();
    assert_eq!(outline(&doc), DEMO_OUTLINE.map(|(d, n)| (d, n.to_owned())));
    // Migrating then saving gives exactly what the current version writes.
    assert_eq!(
        grid4d_io::to_bytes(&doc).unwrap(),
        grid4d_io::to_bytes(&Document::with_demo_scene()).unwrap()
    );
}

#[test]
fn the_version_1_fixture_still_loads() {
    let doc = grid4d_io::load(&fixture_path(DEMO_V1)).unwrap();
    assert_eq!(outline(&doc), DEMO_OUTLINE.map(|(d, n)| (d, n.to_owned())));
    let sphere = doc.scene.iter().find(|(_, n)| n.data.name == "Sphere").unwrap().1;
    assert_eq!(
        sphere.data.kind,
        ObjectKind::Sphere {
            radius: 80.0,
            segments: 24
        },
        "migrated with default segments"
    );
    // Migrating then saving gives exactly what the current version writes.
    assert_eq!(
        grid4d_io::to_bytes(&doc).unwrap(),
        grid4d_io::to_bytes(&Document::with_demo_scene()).unwrap()
    );
}

#[test]
fn save_and_load_through_the_filesystem() {
    let dir = temp_dir("save_load");
    let path = dir.join(format!("shot.{}", grid4d_io::EXTENSION));

    let mut doc = Document::with_demo_scene();
    grid4d_io::save(&doc, &path).unwrap();
    // Saving again replaces the file in place.
    doc.name = "Second save".to_owned();
    grid4d_io::save(&doc, &path).unwrap();

    let loaded = grid4d_io::load(&path).unwrap();
    assert_eq!(loaded.name, "Second save");
    assert_eq!(loaded.scene.len(), doc.scene.len());
    let leftovers: Vec<String> = fs::read_dir(&dir)
        .unwrap()
        .map(|e| e.unwrap().file_name().to_string_lossy().into_owned())
        .collect();
    assert_eq!(
        leftovers,
        [format!("shot.{}", grid4d_io::EXTENSION)],
        "no temporary file left behind"
    );
    let _ = fs::remove_dir_all(&dir);
}

#[test]
fn loading_a_missing_file_is_an_io_error() {
    let missing = temp_dir("missing").join("nothing-here.g4d");
    assert!(matches!(grid4d_io::load(&missing), Err(grid4d_io::IoError::Io(_))));
}
