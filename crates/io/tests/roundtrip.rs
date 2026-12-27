//! Property tests: random documents go through save and load and come back
//! the same — saved again, they give the same bytes. Every kind of object with
//! random parameters, a random hierarchy, transforms, switches, tags,
//! animation, materials, layers and plugin values (see `docs/FILE_FORMAT.md`);
//! the same documents labelled version 9 (Grid4D 1.6), version 8 (Grid4D 1.5),
//! version 7 (Grid4D 1.4),
//! version 6 (Grid4D 1.3), version 5 (Grid4D
//! 1.2), version 4 (Grid4D 1.1) and, without what version 4 added, version 3
//! (Grid4D 1.0) read the same.

#![allow(clippy::unwrap_used, reason = "test code")]

use glam::Vec3;
use grid4d_scene::{
    Axis, Curve, Document, Interpolation, Key, Layer, Material, Node, NodeId, ObjectKind, ObjectKindTag, Param,
    ParamUnit, PluginObject, PluginValue, Tag, Track,
};
use proptest::prelude::*;

/// An object as the strategy makes it, before it is placed in a document.
#[derive(Clone, Debug)]
struct RandomObject {
    name: String,
    kind: ObjectKind,
    position: Vec3,
    rotation: Vec3,
    scale: Vec3,
    color: [f32; 3],
    switches: [bool; 3],
    /// Chooses the parent among the objects before it (or none).
    parent: u32,
    phong: Option<f32>,
    protection: Option<[bool; 3]>,
    material: Option<u32>,
    layer: Option<u32>,
    keys: Vec<(f64, f32, u8)>,
}

fn vector(range: std::ops::Range<f32>) -> impl Strategy<Value = Vec3> {
    (range.clone(), range.clone(), range).prop_map(|(x, y, z)| Vec3::new(x, y, z))
}

fn colour() -> impl Strategy<Value = [f32; 3]> {
    (0.0f32..=1.0, 0.0f32..=1.0, 0.0f32..=1.0).prop_map(|(r, g, b)| [r, g, b])
}

/// The kinds of object version 4 has (version 5's get a strategy of their own).
fn version_4_kinds() -> Vec<ObjectKindTag> {
    ObjectKindTag::ALL
        .into_iter()
        .filter(|t| {
            !matches!(
                t,
                ObjectKindTag::Sky
                    | ObjectKindTag::Environment
                    | ObjectKindTag::Boolean
                    | ObjectKindTag::Symmetry
                    | ObjectKindTag::Instance
                    | ObjectKindTag::Join
                    | ObjectKindTag::SplineBoolean
                    | ObjectKindTag::Reduce
                    | ObjectKindTag::Wrap
                    | ObjectKindTag::FollowSpline
                    | ObjectKindTag::Displace
                    | ObjectKindTag::ProjectToSurface
                    | ObjectKindTag::Smooth
                    | ObjectKindTag::Explode
                    | ObjectKindTag::PointOffsets
                    | ObjectKindTag::Joint
                    | ObjectKindTag::Skin
            ) && !ObjectKindTag::FIELDS.contains(t)
                // Step 18.5's effectors: version 7's (the first two are 1.0's).
                && !ObjectKindTag::EFFECTORS[2..].contains(t)
                && !matches!(
                    t,
                    ObjectKindTag::Matrix
                        | ObjectKindTag::TextClones
                        | ObjectKindTag::Fracture
                        | ObjectKindTag::Trails
                        | ObjectKindTag::DelayEffector
                )
        })
        .collect()
}

/// A field of every kind with random settings (step 18.2).
fn field() -> impl Strategy<Value = grid4d_geom::field::Field> {
    use grid4d_geom::field::{
        Contour, Field, FieldKind, FormulaField, Interpolation, NoiseField, NoiseSpace, NoiseType, RandomField, Remap,
        Shape, ShapeField,
    };
    (
        0usize..11,
        (1.0f32..500.0, 1.0f32..500.0, 1.0f32..500.0),
        (0.0f32..=1.0, 0usize..4, 0.0f32..100.0, -3.0f32..3.0, -3.0f32..6.0),
        (any::<u32>(), any::<bool>(), 0.01f32..300.0, 1u32..=8, -5.0f32..5.0),
        (
            any::<bool>(),
            -2.0f32..2.0,
            any::<bool>(),
            0.0f32..=1.0,
            0.0f32..=1.0,
            0u32..4,
        ),
    )
        .prop_map(|(kind, size, shape, source, remap)| {
            let (fade, interpolation, pipe, start, end) = shape;
            let (seed, value, scale, octaves, speed) = source;
            let kind = match kind {
                0..=6 => FieldKind::Shape(ShapeField {
                    shape: Shape::ALL[kind],
                    size: Vec3::new(size.0, size.1, size.2),
                    fade,
                    interpolation: Interpolation::ALL[interpolation],
                    pipe,
                    start,
                    end,
                }),
                7 => FieldKind::Random(RandomField { seed }),
                8 => FieldKind::Noise(NoiseField {
                    noise: if value { NoiseType::Value } else { NoiseType::Gradient },
                    space: if value { NoiseSpace::World } else { NoiseSpace::Field },
                    scale,
                    relative: Vec3::new(size.0, size.1, size.2) / 100.0,
                    octaves,
                    speed,
                    seed,
                }),
                9 => FieldKind::Picture(grid4d_geom::field::PictureField {
                    projection: grid4d_geom::field::PictureProjection::ALL[interpolation % 3],
                    size: glam::Vec2::new(size.0, size.1),
                    tiling: glam::Vec2::new(start, end),
                    offset: glam::Vec2::new(speed, pipe),
                    picture: None,
                }),
                _ => FieldKind::Formula(FormulaField {
                    frequency: speed,
                    ..FormulaField::new(if value { "x * f + t" } else { "sin(index" })
                }),
            };
            let (invert, strength, clamp, inner, outer, contour) = remap;
            let remap = Remap {
                invert,
                strength,
                clamp_min: clamp,
                inner_offset: inner,
                outer_offset: outer,
                contour: match contour {
                    0 => Contour::None,
                    1 => Contour::Steps(2 + octaves),
                    _ => Contour::Curve(std::sync::Arc::from([
                        glam::Vec2::new(0.0, outer),
                        glam::Vec2::new(1.0, inner),
                    ])),
                },
                ..Remap::default()
            };
            Field { kind, remap }
        })
}

/// A kind of object (one version 4 has) at its defaults, its keyable
/// parameters set at random (within what the object accepts), or a plugin
/// object with random values.
fn kind() -> impl Strategy<Value = ObjectKind> {
    let builtin = (
        prop::sample::select(version_4_kinds()),
        prop::collection::vec(0.0f32..1.0, 8),
    )
        .prop_map(|(tag, values)| {
            let mut kind = tag.default_kind();
            for (param, v) in kind.params().into_iter().zip(values) {
                let value = match param.unit() {
                    ParamUnit::Fraction => v,
                    ParamUnit::Radians => v * 3.0,
                    ParamUnit::Plain => 1.0 + v * 400.0,
                };
                kind.set_param(param, value);
            }
            kind
        });
    let plugin = (
        "[a-z]{1,8}\\.[a-z]{1,8}",
        -1000.0f32..1000.0,
        any::<i32>(),
        any::<bool>(),
        0u32..10,
        vector(-100.0..100.0),
        colour(),
    )
        .prop_map(|(type_id, float, int, flag, choice, vector, color)| {
            let mut object = PluginObject::new(type_id);
            object.set("Float", PluginValue::Float(float));
            object.set("Int", PluginValue::Int(int));
            object.set("Bool", PluginValue::Bool(flag));
            object.set("Choice", PluginValue::Choice(choice));
            object.set("Vector", PluginValue::Vector(vector));
            object.set("Color", PluginValue::Color(color));
            ObjectKind::Plugin(object)
        });
    prop_oneof![4 => builtin, 1 => plugin]
}

fn object() -> impl Strategy<Value = RandomObject> {
    (
        (
            "[A-Za-z0-9 ._-]{0,12}",
            kind(),
            vector(-1000.0..1000.0),
            vector(-6.0..6.0),
            vector(0.1..10.0),
        ),
        (colour(), any::<[bool; 3]>(), any::<u32>()),
        (
            prop::option::of(0.0f32..std::f32::consts::PI),
            prop::option::of(any::<[bool; 3]>()),
            prop::option::of(any::<u32>()),
            prop::option::of(any::<u32>()),
        ),
        prop::collection::vec((0.0f64..200.0, -500.0f32..500.0, 0u8..3), 0..5),
    )
        .prop_map(
            |(
                (name, kind, position, rotation, scale),
                (color, switches, parent),
                (phong, protection, material, layer),
                keys,
            )| RandomObject {
                name,
                kind,
                position,
                rotation,
                scale,
                color,
                switches,
                parent,
                phong,
                protection,
                material,
                layer,
                keys,
            },
        )
}

/// One of `list`, chosen by `n` (none without `n` or an empty list).
fn pick<T: Copy>(list: &[T], n: Option<u32>) -> Option<T> {
    n.and_then(|n| list.get(usize::try_from(n).ok()? % list.len().max(1)).copied())
}

/// Builds the document: the materials and layers, then the objects, each
/// under one of those before it or at the top.
fn document(objects: Vec<RandomObject>, materials: Vec<([f32; 3], f32)>, layers: Vec<[f32; 3]>) -> Document {
    let mut doc = Document::new("random");
    let materials: Vec<_> = materials
        .into_iter()
        .enumerate()
        .map(|(i, (color, roughness))| {
            let mut material = Material::new(format!("Material {i}"));
            material.color = color;
            material.roughness = roughness;
            doc.scene.materials_mut().insert(material)
        })
        .collect();
    let layers: Vec<_> = layers
        .into_iter()
        .enumerate()
        .map(|(i, color)| doc.scene.layers_mut().insert(Layer::new(format!("Layer {i}"), color)))
        .collect();
    let mut ids: Vec<NodeId> = Vec::new();
    for object in objects {
        let mut node = Node::new(object.name, object.kind);
        let data = &mut node.data;
        data.transform.position = object.position;
        data.transform.rotation = object.rotation;
        data.transform.scale = object.scale;
        data.display_color = object.color;
        [data.visible_in_editor, data.visible_in_render, data.enabled] = object.switches;
        if let Some(angle) = object.phong {
            data.tags.push(Tag::Phong {
                angle_limit: true,
                angle,
                weighted: false,
            });
        }
        if let Some([position, scale, rotation]) = object.protection {
            data.tags.push(Tag::Protection {
                position,
                scale,
                rotation,
            });
        }
        if let Some(material) = pick(&materials, object.material) {
            data.tags
                .push(Tag::Material(grid4d_scene::MaterialTag::new(Some(material))));
        }
        data.layer = pick(&layers, object.layer);
        if !object.keys.is_empty() {
            let interpolation = |i: u8| match i {
                0 => Interpolation::Spline,
                1 => Interpolation::Linear,
                _ => Interpolation::Step,
            };
            let keys = object.keys.iter().map(|&(frame, value, i)| Key {
                interpolation: interpolation(i),
                ..Key::new(frame.round(), value)
            });
            data.tracks.push(Track {
                param: Param::Position(Axis::X),
                curve: Curve::from_keys(keys),
            });
            // An object parameter too, when the object has one (a plugin
            // object's first value, `ObjectParam::Plugin(0)`).
            if let Some(&param) = data.kind.params().first() {
                let value = data.kind.param(param).unwrap_or(0.0);
                data.tracks.push(Track {
                    param: Param::Object(param),
                    curve: Curve::from_keys([Key::new(0.0, value), Key::new(10.0, value)]),
                });
            }
        }
        let parent = (!ids.is_empty() && object.parent % 3 != 0)
            .then(|| ids[usize::try_from(object.parent).unwrap() % ids.len()]);
        let id = match parent {
            Some(parent) => doc.scene.insert_child(parent, node).unwrap(),
            None => doc.scene.insert(node),
        };
        ids.push(id);
    }
    doc
}

// 256 documents a run (`PROPTEST_CASES` changes it).
proptest! {
    #[test]
    fn sculpt_offsets_round_trip_and_require_v8(
        values in prop::collection::vec(-100.0f32..100., 25),
        levels in 0usize..3,
        layers in 0usize..3,
        strength in 0.0f32..=1.,
        choices in prop::array::uniform3(0u8..4),
        seed in any::<u64>(),
    ) {
        let mut doc=Document::new("Offsets");
        let mesh=grid4d_scene::MeshHandle::new(grid4d_geom::primitives::plane(4.,4.,4,4));
        let counts=grid4d_geom::multires::point_counts(25, 40, 16, 64, levels).unwrap();
        let mut node=Node::new("Plane",ObjectKind::polygon(mesh));
        let mut tag=grid4d_scene::Sculpt::zero(values.len());
        for &count in &counts[1..] {
            tag=tag.subdivided(count);
        }
        for _ in 0..layers {
            tag=tag.with_layer(tag.new_layer_name()).unwrap();
        }
        let mut state=seed | 1;
        for layer in &mut tag.layers {
            layer.strength=strength;
            for offsets in &mut layer.levels {
                for (i,d) in values.iter().enumerate() {
                    state^=state<<13; state^=state>>7; state^=state<<17;
                    let at=usize::try_from(state%u64::try_from(offsets.len()).unwrap()).unwrap();
                    if i%3==0 {
                        *offsets.get_mut(at).unwrap()=Vec3::new(*d, -d, d*0.1);
                    }
                }
            }
        }
        for mask in &mut tag.masks {
            let at = usize::try_from(state % u64::try_from(mask.len()).unwrap()).unwrap();
            *mask.get_mut(at).unwrap() = strength;
        }
        [tag.edit,tag.view,tag.render]=choices.map(|c| c.min(u8::try_from(levels).unwrap()));
        node.data.tags.push(Tag::Sculpt(tag.into()));
        doc.scene.insert(node);
        let bytes=grid4d_io::to_bytes(&doc).unwrap();
        let loaded=grid4d_io::from_bytes(&bytes).unwrap();
        prop_assert!(grid4d_io::to_bytes(&loaded).unwrap()==bytes);
        for version in [8, 9] {
            let older = grid4d_io::from_bytes(&labelled(&bytes, version)).unwrap();
            prop_assert!(grid4d_io::to_bytes(&older).unwrap() == bytes, "version {version} read differently");
        }
        prop_assert!(grid4d_io::from_bytes(&labelled(&bytes,7)).is_err());
    }

    /// The movie formats round-trip with their quality; a version 8 file
    /// refuses them, and drops a quality it happens to carry.
    #[test]
    fn movies_round_trip_and_a_version_8_file_refuses_them(
        format in prop::sample::select(grid4d_scene::ImageFormat::ALL.to_vec()),
        quality in 1u32..=100,
    ) {
        let mut doc = Document::new("Movie");
        doc.render.format = format;
        doc.render.movie_quality = quality;
        let bytes = grid4d_io::to_bytes(&doc).unwrap();
        prop_assert_eq!(&grid4d_io::from_bytes(&bytes).unwrap().render, &doc.render);
        prop_assert_eq!(&grid4d_io::from_bytes(&labelled(&bytes, 9)).unwrap().render, &doc.render);
        match grid4d_io::from_bytes(&labelled(&bytes, 8)) {
            Ok(older) => {
                prop_assert!(!format.is_movie());
                doc.render.movie_quality = 75;
                prop_assert_eq!(&older.render, &doc.render);
            }
            Err(_) => prop_assert!(format.is_movie()),
        }
    }

    /// The sound round-trips, linked or embedded; a version 8 file drops it.
    #[test]
    fn the_sound_round_trips_and_a_version_8_file_drops_it(
        embedded in prop::option::of(prop::collection::vec(any::<u8>(), 0..200)),
        name in "[A-Za-z][A-Za-z0-9 ]{0,10}[.](wav|MP3|flac|ogg|aiff)",
        start in -1_000_000i32..=1_000_000,
        volume in 0u32..=200,
    ) {
        use grid4d_scene::{Sound, TextureSource};
        let mut doc = Document::new("Sound");
        let source = match embedded {
            Some(bytes) => TextureSource::Embedded { file_name: name, bytes: bytes.into() },
            None => TextureSource::Linked(name.into()),
        };
        doc.sound = Some(Sound { source, start, volume });
        let bytes = grid4d_io::to_bytes(&doc).unwrap();
        prop_assert_eq!(&grid4d_io::from_bytes(&bytes).unwrap().sound, &doc.sound);
        prop_assert_eq!(&grid4d_io::from_bytes(&labelled(&bytes, 9)).unwrap().sound, &doc.sound);
        prop_assert_eq!(&grid4d_io::from_bytes(&labelled(&bytes, 8)).unwrap().sound, &None);
        doc.sound = None;
        let silent = grid4d_io::to_bytes(&doc).unwrap();
        prop_assert!(grid4d_io::from_bytes(&silent).unwrap().sound.is_none());
    }

    /// Along Path tags round-trip with their links and keys; a version 8
    /// file refuses them.
    #[test]
    fn along_path_tags_round_trip_and_a_version_8_file_refuses_them(
        linked in any::<bool>(),
        shares in (-10.0f32..10.0, -1.0f32..1.0),
        tangential in any::<bool>(),
        axes in (0usize..6, 0usize..6),
        keys in prop::collection::vec((0.0f64..200.0, -5.0f32..5.0), 0..4),
    ) {
        use grid4d_geom::deformers::AxisDirection;
        let mut doc = Document::new("Path");
        // The rider before its path: the link is resolved after both exist.
        let rider = doc.scene.insert(Node::new("Rider", ObjectKind::Null));
        let path = doc.scene.insert(Node::new("Path", ObjectKindTag::Helix.default_kind()));
        let tag = grid4d_scene::AlongPath {
            spline: linked.then_some(path),
            position: shares.0,
            offset: shares.1,
            tangential,
            axis: AxisDirection::ALL[axes.0],
            up: AxisDirection::ALL[axes.1],
        };
        let data = &mut doc.scene.get_mut(rider).unwrap().data;
        data.tags.push(Tag::AlongPath(tag));
        if !keys.is_empty() {
            let keys = keys.iter().map(|&(frame, value)| Key::new(frame.round(), value));
            data.tracks.push(Track { param: Param::PathPosition, curve: Curve::from_keys(keys) });
        }
        let tracks = data.tracks.clone();
        let bytes = grid4d_io::to_bytes(&doc).unwrap();
        let loaded = grid4d_io::from_bytes(&bytes).unwrap();
        prop_assert!(grid4d_io::to_bytes(&loaded).unwrap() == bytes);
        let find = |name: &str| loaded.scene.iter().find(|(_, n)| n.data.name == name).unwrap();
        let data = &find("Rider").1.data;
        prop_assert_eq!(&data.tracks, &tracks);
        let spline = linked.then_some(find("Path").0);
        prop_assert_eq!(&data.tags, &vec![Tag::AlongPath(grid4d_scene::AlongPath { spline, ..tag })]);
        let as_v9 = grid4d_io::from_bytes(&labelled(&bytes, 9)).unwrap();
        prop_assert!(grid4d_io::to_bytes(&as_v9).unwrap() == bytes, "version 9 read differently");
        prop_assert!(grid4d_io::from_bytes(&labelled(&bytes, 8)).is_err());
    }

    /// Joints round-trip with their settings and their place in the tree; a
    /// version 9 file refuses them.
    #[test]
    fn joints_round_trip_and_a_version_9_file_refuses_them(
        chain in prop::collection::vec(
            (0usize..3, prop::option::of(0.0f32..500.0), vector(-100.0..100.0), vector(-3.0..3.0)),
            1..6,
        ),
    ) {
        let mut doc = Document::new("Skeleton");
        let mut above = None;
        for &(bone, thickness, position, rotation) in &chain {
            let joint = grid4d_scene::Joint { bone: grid4d_scene::BoneStyle::ALL[bone], thickness };
            let mut node = Node::new(doc.scene.unique_name("Joint"), ObjectKind::Joint(joint));
            node.data.transform.position = position;
            node.data.transform.rotation = rotation;
            above = Some(match above {
                Some(parent) => doc.scene.insert_child(parent, node).unwrap(),
                None => doc.scene.insert(node),
            });
        }
        let bytes = grid4d_io::to_bytes(&doc).unwrap();
        let loaded = grid4d_io::from_bytes(&bytes).unwrap();
        prop_assert!(grid4d_io::to_bytes(&loaded).unwrap() == bytes);
        let mut at = loaded.scene.roots().first().copied();
        for &(bone, thickness, position, rotation) in &chain {
            let node = loaded.scene.get(at.unwrap()).unwrap();
            let joint = grid4d_scene::Joint { bone: grid4d_scene::BoneStyle::ALL[bone], thickness };
            prop_assert_eq!(&node.data.kind, &ObjectKind::Joint(joint));
            prop_assert_eq!(node.data.transform.position, position);
            prop_assert_eq!(node.data.transform.rotation, rotation);
            at = node.children().first().copied();
        }
        prop_assert_eq!(at, None);
        prop_assert!(grid4d_io::from_bytes(&labelled(&bytes, 9)).is_err());
    }

    /// IK, Constraint and Target tags round-trip with their links, whatever
    /// comes first in the tree, and their keys; a version 9 file refuses the
    /// new ones and faces every target with −Z.
    #[test]
    fn posing_tags_round_trip_and_a_version_9_file_refuses_them(
        ends in prop::array::uniform3(prop::option::of(0usize..4)),
        switches in (any::<bool>(), any::<bool>()),
        shares in (0.0f32..=1.0, 0.0f32..=1.0, 0.0f32..=1.0),
        axis in 0usize..6,
        modes in prop::collection::vec(
            (0usize..3, prop::collection::vec(
                (prop::option::of(0usize..4), 0.0f32..=1.0, vector(-500.0..500.0), vector(-3.0..3.0)), 0..5)),
            0..4,
        ),
        keys in prop::collection::vec((0.0f64..200.0, 0.0f32..=1.0), 1..4),
    ) {
        use grid4d_scene::{Constraint, ConstraintMode, ConstraintTarget, Ik, Target};
        let mut doc = Document::new("Poses");
        let root = doc.scene.insert(Node::new("Root", ObjectKind::Null));
        let others: Vec<NodeId> = (0..4)
            .map(|i| doc.scene.insert(Node::new(format!("Other {i}"), ObjectKind::Null)))
            .collect();
        let link = |i: Option<usize>| i.map(|i| others[i]);
        let ik = Ik {
            end: link(ends[0]), goal: link(ends[1]), pole: link(ends[2]),
            turn_end: switches.0, strength: shares.0,
        };
        let target = Target {
            target: link(ends[1]), up: link(ends[0]), pitch: switches.1,
            axis: grid4d_geom::deformers::AxisDirection::ALL[axis], strength: shares.1,
        };
        let mut tags = vec![Tag::Ik(ik), Tag::Target(target)];
        let curve = Curve::from_keys(keys.iter().map(|&(frame, value)| Key::new(frame.round(), value)));
        let mut params = vec![Param::IkStrength, Param::TargetStrength];
        // Numbers from the highest down: they are not places in the lists.
        for (n, (mode, targets)) in modes.iter().enumerate() {
            let id = Constraint::MAX - 1 - u8::try_from(n).unwrap();
            let targets: Vec<ConstraintTarget> = targets.iter().enumerate().map(|(t, &(object, weight, at, turn))| {
                ConstraintTarget {
                    id: Constraint::MAX_TARGETS - 1 - u8::try_from(t).unwrap(),
                    object: link(object),
                    weight,
                    offset_position: at,
                    offset_rotation: glam::Quat::from_scaled_axis(turn).normalize(),
                }
            }).collect();
            params.push(Param::ConstraintStrength(id));
            params.extend(targets.iter().map(|t| Param::ConstraintWeight(id, t.id)));
            tags.push(Tag::Constraint(Constraint { id, mode: ConstraintMode::ALL[*mode], strength: shares.2, targets }));
        }
        let data = &mut doc.scene.get_mut(root).unwrap().data;
        data.tags.clone_from(&tags);
        data.tracks = params.iter().map(|&param| Track { param, curve: curve.clone() }).collect();
        let tracks = data.tracks.clone();
        let bytes = grid4d_io::to_bytes(&doc).unwrap();
        let loaded = grid4d_io::from_bytes(&bytes).unwrap();
        prop_assert!(grid4d_io::to_bytes(&loaded).unwrap() == bytes);
        let find = |name: &str| loaded.scene.iter().find(|(_, n)| n.data.name == name).unwrap();
        let data = &find("Root").1.data;
        prop_assert_eq!(&data.tracks, &tracks);
        let moved = |id: Option<NodeId>| id.map(|id| find(&doc.scene.get(id).unwrap().data.name).0);
        for (tag, was) in data.tags.iter().zip(&tags) {
            match (tag, was) {
                (Tag::Ik(now), Tag::Ik(was)) => prop_assert_eq!(
                    *now, Ik { end: moved(was.end), goal: moved(was.goal), pole: moved(was.pole), ..*was }
                ),
                (Tag::Target(now), Tag::Target(was)) => {
                    prop_assert_eq!(*now, Target { target: moved(was.target), up: moved(was.up), ..*was });
                }
                (Tag::Constraint(now), Tag::Constraint(was)) => {
                    prop_assert_eq!((now.id, now.mode, now.strength), (was.id, was.mode, was.strength));
                    prop_assert_eq!(now.targets.len(), was.targets.len());
                    for (now, was) in now.targets.iter().zip(&was.targets) {
                        prop_assert_eq!((now.id, now.object, now.weight), (was.id, moved(was.object), was.weight));
                        prop_assert_eq!(now.offset_position, was.offset_position);
                        prop_assert!(now.offset_rotation.dot(was.offset_rotation) > 0.999_999);
                    }
                }
                _ => prop_assert!(false, "{:?} came back as {:?}", was, tag),
            }
        }
        prop_assert_eq!(data.tags.len(), tags.len());
        prop_assert!(grid4d_io::from_bytes(&labelled(&bytes, 9)).is_err());
        // A Target tag alone, as Grid4D 1.7 reads it.
        let data = &mut doc.scene.get_mut(root).unwrap().data;
        data.tags = vec![Tag::Target(target)];
        data.tracks.clear();
        let bytes = grid4d_io::to_bytes(&doc).unwrap();
        let old = grid4d_io::from_bytes(&labelled(&bytes, 9)).unwrap();
        let (_, node) = old.scene.iter().find(|(_, n)| n.data.name == "Root").unwrap();
        let Tag::Target(old) = node.data.tags[0] else { panic!("no Target tag") };
        prop_assert_eq!((old.axis, old.strength, old.pitch), (Target::default().axis, 1.0, target.pitch));
    }

    /// Bound meshes round-trip: links to joints before and after the mesh, and
    /// to none, any bind pose and weights, and both methods of the Skin.
    #[test]
    fn weights_round_trip_with_their_joints(
        joints in prop::collection::vec(
            (prop::option::of(0usize..3), vector(-100.0..100.0), vector(-3.0..3.0), prop::collection::vec(0.0f32..=1.0, 24)),
            0..6,
        ),
        volume in any::<bool>(),
    ) {
        let mut doc = Document::new("Bound");
        let mut bone = |name: &str| {
            doc.scene
                .insert(Node::new(name, ObjectKind::Joint(grid4d_scene::Joint::default())))
        };
        let before = [bone("Hip"), bone("Knee")];
        let cube = grid4d_geom::primitives::cube(Vec3::ONE, [1, 1, 1]);
        let points = cube.point_count();
        let body = doc.scene.insert(Node::new("Body", ObjectKind::polygon(grid4d_scene::MeshHandle::new(cube))));
        let after = doc.scene.insert(Node::new("Ankle", ObjectKind::Null));
        let known = [before[0], before[1], after];
        let influences: Vec<_> = joints
            .iter()
            .map(|(object, shift, turn, weights)| grid4d_scene::Influence {
                object: object.map(|i| known[i]),
                bind: grid4d_scene::Transform {
                    position: *shift,
                    rotation: *turn,
                    ..grid4d_scene::Transform::default()
                }
                .matrix(),
                weights: weights[..points].into(),
                locked: shift.x > 0.0,
            })
            .collect();
        let weights = grid4d_scene::Weights::new(influences);
        doc.scene.get_mut(body).unwrap().data.tags.push(Tag::Weights(weights.clone().into()));
        let method = if volume { grid4d_geom::skin::Method::Volume } else { grid4d_geom::skin::Method::Linear };
        let skin = ObjectKind::Skin(grid4d_scene::Skin { method });
        doc.scene.insert_child(body, Node::new("Skin", skin.clone())).unwrap();
        let bytes = grid4d_io::to_bytes(&doc).unwrap();
        let loaded = grid4d_io::from_bytes(&bytes).unwrap();
        prop_assert!(grid4d_io::to_bytes(&loaded).unwrap() == bytes);
        let roots = loaded.scene.roots().to_vec();
        let place = |id| known.iter().position(|&k| k == id).map(|i| roots[[0, 1, 3][i]]);
        let node = loaded.scene.get(roots[2]).unwrap();
        prop_assert_eq!(&**grid4d_scene::Tags::weights(&*node.data.tags).unwrap(), &weights.relinked(place));
        prop_assert_eq!(&loaded.scene.get(node.children()[0]).unwrap().data.kind, &skin);
        prop_assert!(grid4d_io::from_bytes(&labelled(&bytes, 9)).is_err());
    }

    #[test]
    fn random_documents_save_load_and_save_to_the_same_bytes(
        objects in prop::collection::vec(object(), 0..24),
        materials in prop::collection::vec((colour(), 0.0f32..=1.0), 0..3),
        layers in prop::collection::vec(colour(), 0..3),
        textures in prop::collection::vec(
            ("[a-z]{1,8}", prop::option::of(prop::collection::vec(any::<u8>(), 0..32)), any::<bool>()),
            0..4,
        ),
        seams in prop::collection::vec(prop::collection::vec(any::<bool>(), 24), 0..3),
    ) {
        let mut doc = document(objects, materials, layers);
        // UV seams (version 4): cubes whose corners are flagged at random.
        for flags in seams {
            let mut state = grid4d_scene::ComponentState::default();
            state.seams.extend(flags.iter().enumerate().filter(|(_, f)| **f).map(|(c, _)| c));
            state.selected.edges.extend(flags.iter().enumerate().filter(|(_, f)| !**f).map(|(c, _)| c));
            doc.scene.insert(Node::new(
                "Seamed",
                ObjectKind::Polygon {
                    mesh: grid4d_scene::MeshHandle::new(grid4d_geom::primitives::cube(Vec3::splat(10.0), [1, 1, 1])),
                    components: grid4d_scene::Components::new(state),
                },
            ));
        }
        // Textures (version 4): linked by a relative path, or embedded.
        for (name, embedded, linear) in textures {
            let source = match embedded {
                Some(bytes) => grid4d_scene::TextureSource::Embedded {
                    file_name: format!("{name}.png"),
                    bytes: bytes.into(),
                },
                None => grid4d_scene::TextureSource::Linked(format!("maps/{name}.jpg").into()),
            };
            let color_space = if linear { grid4d_scene::ColorSpace::Linear } else { grid4d_scene::ColorSpace::Srgb };
            doc.scene.textures_mut().insert(grid4d_scene::Texture { name, source, color_space });
        }
        // Material channels (version 4): values away from the defaults, and a
        // texture on a channel when there is one.
        let textures: Vec<grid4d_scene::TextureId> = doc.scene.textures().ids().to_vec();
        let ids: Vec<grid4d_scene::MaterialId> = doc.scene.materials().ids().to_vec();
        for (k, id) in ids.into_iter().enumerate() {
            let material = doc.scene.materials_mut().get_mut(id).unwrap();
            let f = f32::from(u8::try_from(k % 10).unwrap()) / 10.0;
            (material.specular, material.transmission, material.clearcoat) = (f, 1.0 - f, f * 0.5);
            material.ior = 1.0 + f;
            material.two_sided = k % 2 == 0;
            if let Some(&texture) = textures.get(k % textures.len().max(1)) {
                let channel = grid4d_scene::Channel::ALL[k % grid4d_scene::Channel::ALL.len()];
                *material.map_mut(channel) = Some(grid4d_scene::TextureSlot {
                    tiling: [1.0 + f, 2.0],
                    source: grid4d_scene::PictureChannel::ALL[k % 4],
                    ..grid4d_scene::TextureSlot::new(texture)
                });
            }
        }
        // Material tags' projections (version 4), and a second tag on some.
        let objects: Vec<NodeId> = doc.scene.iter().map(|(id, _)| id).collect();
        for (k, &id) in objects.iter().enumerate() {
            let camera = objects.first().copied();
            let data = &mut doc.scene.get_mut(id).unwrap().data;
            let f = f32::from(u8::try_from(k % 7).unwrap());
            for tag in &mut data.tags {
                if let Tag::Material(tag) = tag {
                    tag.projection = grid4d_scene::Projection::ALL[k % 6];
                    tag.offset = [f * 0.1, -f];
                    tag.tiling = [1.0 + f, 0.5];
                    tag.rotation = f * 0.2;
                    tag.camera = camera.filter(|_| k % 2 == 0);
                    tag.placement = (k % 3 == 0).then_some(grid4d_scene::Placement {
                        position: Vec3::splat(f),
                        rotation: Vec3::new(0.0, f * 0.1, 0.0),
                        size: Vec3::new(1.0, 2.0, f + 1.0),
                    });
                }
            }
            if k % 3 == 1 && data.tags.iter().any(|t| matches!(t, Tag::Material(_))) {
                data.tags.push(Tag::Material(grid4d_scene::MaterialTag::new(None)));
            }
        }
        let bytes = grid4d_io::to_bytes(&doc).unwrap();
        check_v7(&bytes)?;
        let loaded = grid4d_io::from_bytes(&bytes).unwrap();
        prop_assert_eq!(loaded.scene.len(), doc.scene.len());
        let names = |doc: &Document| {
            let mut out = Vec::new();
            doc.scene.walk(&mut Vec::new(), |_, node, _, depth| {
                out.push((depth, node.data.name.clone()));
                true
            });
            out
        };
        prop_assert_eq!(names(&loaded), names(&doc));
        let again = grid4d_io::to_bytes(&loaded).unwrap();
        prop_assert!(again == bytes, "saved again, the file changed");
        // Written as version 6 (Grid4D 1.3), 5 (Grid4D 1.2) or 4 (Grid4D
        // 1.1) would have: the same document. Everything above is version 4's; Phase 16's and
        // Phase 17's additions get strategies of their own, left out of this
        // check.
        let as_v6 = grid4d_io::from_bytes(&labelled(&bytes, 6)).unwrap();
        prop_assert!(grid4d_io::to_bytes(&as_v6).unwrap() == bytes, "version 6 read differently");
        let as_v5 = grid4d_io::from_bytes(&labelled(&bytes, 5)).unwrap();
        prop_assert!(grid4d_io::to_bytes(&as_v5).unwrap() == bytes, "version 5 read differently");
        let as_v4 = grid4d_io::from_bytes(&labelled(&bytes, 4)).unwrap();
        prop_assert!(grid4d_io::to_bytes(&as_v4).unwrap() == bytes, "version 4 read differently");
    }

    /// What version 5 adds round-trips; labelled version 4, a file reads as
    /// Grid4D 1.1 read it (the additions dropped, at their defaults).
    #[test]
    fn version_5_additions_round_trip_and_a_version_4_file_drops_them(
        objects in prop::collection::vec(object(), 0..8),
        clamp_indirect in any::<bool>(),
        emissive_lights in any::<bool>(),
        area in prop::option::of((0usize..4, 1.0f32..500.0, 1.0f32..500.0, any::<bool>(), any::<bool>())),
        sky in prop::option::of((any::<bool>(), -0.17f32..1.57, 0.0f32..6.0, 1.7f32..10.0, 0.0f32..5.0, any::<bool>(), 0.1f32..20.0, any::<bool>())),
        environment in prop::option::of((any::<bool>(), 0.0f32..5.0, -6.0f32..6.0, any::<bool>())),
        linked in prop::option::of((any::<bool>(), "[A-Za-z]{0,8}")),
        blur in prop::option::of(2u32..9),
        passes in (0u32..1 << 15, any::<bool>()),
        adaptive in prop::option::of((1u32..4097, 1u32..501)),
        denoise in (0usize..3, 0u32..101),
        region in prop::option::of((0u16..5000, 0u16..5000, 5001u16..10001, 5001u16..10001, any::<bool>())),
        subsurface in prop::option::of((0.0f32..=1.0, prop::option::of(colour()), colour(), 0.0f32..=10.0)),
        lens in prop::option::of((any::<bool>(), 1.0f32..5000.0, 0.5f32..64.0, 0u32..17, -6.0f32..6.0, 0.0f32..2.0, 0usize..3, any::<bool>())),
    ) {
        let mut doc = document(objects, Vec::new(), Vec::new());
        // Step 16.2: the light-transport switches, an area light.
        doc.render.clamp_indirect = clamp_indirect;
        doc.render.emissive_lights = emissive_lights;
        if let Some((shape, x, y, visible, two_sided)) = area {
            doc.scene.insert(Node::new(
                "Area",
                ObjectKind::Light {
                    color: [1.0; 3],
                    intensity: 1.0,
                    light_type: grid4d_scene::LightType::Area,
                    details: grid4d_scene::LightDetails {
                        area_shape: grid4d_scene::AreaShape::ALL[shape],
                        area_size: [x, y],
                        area_visible: visible,
                        two_sided,
                        ..grid4d_scene::LightDetails::default()
                    },
                    shadow: grid4d_scene::LightShadow::Area,
                    linking: grid4d_scene::Linking::default(),
                    group: String::new(),
                },
            ));
        }
        // Step 16.5: motion blur, a camera's lens (focused on an object or not).
        if let Some(segments) = blur {
            doc.render.motion_blur = true;
            doc.render.segments = segments;
        }
        // Step 16.6: render passes.
        doc.render.passes = grid4d_scene::Pass::ALL
            .into_iter()
            .enumerate()
            .filter(|(i, _)| passes.0 & (1 << i) != 0)
            .map(|(_, p)| p)
            .collect();
        if passes.1 {
            doc.render.png_passes = grid4d_scene::PngPasses::OneFilePerPass;
        }
        // Step 16.7: adaptive sampling.
        if let Some((min_samples, threshold)) = adaptive {
            doc.render.adaptive = true;
            doc.render.min_samples = min_samples;
            doc.render.noise_threshold = grid4d_scene::NoiseThreshold::from_thousandths(threshold);
        }
        (doc.render.denoise, doc.render.denoise_strength) = (grid4d_scene::Denoise::ALL[denoise.0], denoise.1);
        // Step 16.10: a material scattering inside.
        if let Some((amount, colour, radius, scale)) = subsurface {
            let mut wax = Material::new("Wax");
            wax.subsurface = amount;
            wax.subsurface_color = colour;
            wax.subsurface_radius = radius.map(|r| r * 100.0);
            wax.subsurface_scale = scale;
            (wax.displace, wax.displacement_mid, wax.displacement_level) = (amount > 0.5, amount, 8 - (scale as u32).min(8));
            doc.render.displacement_budget = 1 + (scale as u32) * 9;
            doc.scene.materials_mut().insert(wax);
        }
        // Step 16.8: the render region.
        if let Some((left, top, right, bottom, last)) = region {
            doc.render.region = grid4d_scene::RenderRegion::new(left, top, right, bottom);
            doc.render.region_final = last;
        }
        if let Some((dof, focus_distance, f_stop, blades, blade_rotation, shutter, position, focused)) = lens {
            let focus_object = doc.scene.iter().map(|(id, _)| id).next().filter(|_| focused);
            doc.scene.insert(Node::new(
                "Camera",
                ObjectKind::Camera {
                    fov_y_deg: 40.0,
                    lens: grid4d_scene::Lens {
                        depth_of_field: dof,
                        focus_distance,
                        focus_object,
                        f_stop,
                        blades,
                        blade_rotation,
                        shutter,
                        shutter_position: grid4d_scene::ShutterPosition::ALL[position],
                    },
                },
            ));
        }
        // Step 16.4: a light linked to the objects so far, in a group.
        if let Some((include, group)) = &linked {
            let objects: Vec<_> = doc.scene.iter().map(|(id, _)| id).take(3).collect();
            let mut light = ObjectKind::light([1.0; 3], 1.0);
            if let ObjectKind::Light { linking, group: own, .. } = &mut light {
                linking.mode = if *include { grid4d_scene::LinkMode::Include } else { grid4d_scene::LinkMode::Exclude };
                linking.objects = objects;
                own.clone_from(group);
            }
            doc.scene.insert(Node::new("Linked", light));
        }
        // Step 16.3: a Sky, an Environment (with a texture or none).
        if let Some((angles, elevation, azimuth, turbidity, intensity, sun, sun_size, visible)) = sky {
            doc.scene.insert(Node::new(
                "Sky",
                ObjectKind::Sky(grid4d_scene::Sky {
                    placement: if angles { grid4d_scene::SunPlacement::Angles } else { grid4d_scene::SunPlacement::FromObject },
                    elevation,
                    azimuth,
                    turbidity,
                    intensity,
                    sun,
                    sun_size,
                    sun_intensity: intensity * 0.5,
                    visible,
                    group: String::new(),
                }),
            ));
        }
        if let Some((textured, intensity, rotation, visible)) = environment {
            let texture = textured.then(|| {
                doc.scene
                    .textures_mut()
                    .insert(grid4d_scene::Texture::linked(std::path::PathBuf::from("sky.hdr")))
            });
            doc.scene.insert(Node::new(
                "Environment",
                ObjectKind::Environment(grid4d_scene::Environment { texture, intensity, rotation, visible, group: "Fill".to_owned() }),
            ));
        }
        let bytes = grid4d_io::to_bytes(&doc).unwrap();
        check_v7(&bytes)?;
        let loaded = grid4d_io::from_bytes(&bytes).unwrap();
        prop_assert_eq!(&loaded.render, &doc.render);
        prop_assert!(grid4d_io::to_bytes(&loaded).unwrap() == bytes);
        // Everything here is version 5's: labelled so (or 6), the same
        // document.
        let as_v6 = grid4d_io::from_bytes(&labelled(&bytes, 6)).unwrap();
        prop_assert!(grid4d_io::to_bytes(&as_v6).unwrap() == bytes, "version 6 read differently");
        let as_v5 = grid4d_io::from_bytes(&labelled(&bytes, 5)).unwrap();
        prop_assert!(grid4d_io::to_bytes(&as_v5).unwrap() == bytes, "version 5 read differently");
        let as_v4 = grid4d_io::from_bytes(&labelled(&bytes, 4));
        if area.is_some() || sky.is_some() || environment.is_some() {
            // Grid4D 1.1 refused the Area light type and these kinds of
            // object: so does a version 4 file.
            prop_assert!(as_v4.is_err());
        } else {
            let mut expected = doc.render;
            (expected.clamp_indirect, expected.emissive_lights) = (true, true);
            (expected.motion_blur, expected.segments) = (false, 3);
            (expected.passes, expected.png_passes) = (grid4d_scene::Passes::NONE, grid4d_scene::PngPasses::BeautyOnly);
            (expected.adaptive, expected.min_samples, expected.noise_threshold) =
                (false, 16, grid4d_scene::NoiseThreshold::default());
            (expected.denoise, expected.denoise_strength) = (grid4d_scene::Denoise::Off, 100);
            (expected.region, expected.region_final) = (None, false);
            expected.displacement_budget = 20;
            let as_v4 = as_v4.unwrap();
            prop_assert_eq!(&as_v4.render, &expected);
            // Materials scatter nothing inside.
            for (_, material) in as_v4.scene.materials().iter() {
                prop_assert_eq!(material.subsurface, 0.0);
                prop_assert_eq!(material.subsurface_color, None);
                prop_assert_eq!(material.subsurface_radius, Material::SUBSURFACE_RADIUS);
                prop_assert!(!material.displace);
                prop_assert_eq!((material.displacement_mid, material.displacement_level), (0.5, 3));
            }
            // Lights light everything, in no group; cameras are pinholes.
            for (_, node) in as_v4.scene.iter() {
                if let ObjectKind::Light { linking, group, .. } = &node.data.kind {
                    prop_assert!(linking.is_open() && group.is_empty());
                }
                if let ObjectKind::Camera { lens, .. } = &node.data.kind {
                    prop_assert_eq!(*lens, grid4d_scene::Lens::default());
                }
            }
        }
    }

    /// Step 18.2: field objects and an effector's field list of every kind
    /// of layer round-trip; a version 6 file refuses field objects and drops
    /// an effector's list, as Grid4D 1.3 would have.
    #[test]
    fn fields_round_trip_and_a_version_6_file_refuses_them(
        fields in prop::collection::vec(field(), 1..5),
        layers in prop::collection::vec((0usize..8, 0usize..8, 0.0f32..=1.0, any::<bool>()), 0..8),
    ) {
        use grid4d_geom::field::{Blend, FieldLayer, LayerSource, Modifier, Remap};
        let mut doc = Document::new("fields");
        let ids: Vec<NodeId> = fields
            .iter()
            .map(|f| doc.scene.insert(Node::new("Field", ObjectKind::field(f.clone()))))
            .collect();
        let list = grid4d_scene::FieldList {
            layers: layers
                .iter()
                .map(|&(what, blend, opacity, enabled)| FieldLayer {
                    source: match what {
                        0 => LayerSource::Object(ids[blend % ids.len()]),
                        1 => LayerSource::Inline(fields[blend % fields.len()].clone()),
                        2 => LayerSource::Modifier(Modifier::Solid(opacity)),
                        3 => LayerSource::Modifier(Modifier::Clamp { min: opacity, max: 1.0 }),
                        4 => LayerSource::Modifier(Modifier::Quantize(2 + u32::try_from(blend).unwrap())),
                        5 => LayerSource::Modifier(Modifier::Remap(Remap { invert: enabled, ..Remap::default() })),
                        _ => LayerSource::Modifier(Modifier::Invert),
                    },
                    blend: Blend::ALL[blend],
                    opacity,
                    enabled,
                })
                .collect(),
        };
        let effector = doc.scene.insert(Node::new(
            "Effector",
            ObjectKind::RandomEffector { effector: grid4d_geom::effector::Effector::random(), fields: list.clone() },
        ));
        // Step 18.3: a deformer weighted by the same list.
        let mut bend = Node::new("Bend", ObjectKindTag::Bend.default_kind());
        bend.data.fields = list.clone();
        doc.scene.insert(bend);
        let bytes = grid4d_io::to_bytes(&doc).unwrap();
        check_v7(&bytes)?;
        let loaded = grid4d_io::from_bytes(&bytes).unwrap();
        prop_assert!(grid4d_io::to_bytes(&loaded).unwrap() == bytes, "saved again, the file changed");
        let roots = loaded.scene.roots();
        for (i, f) in fields.iter().enumerate() {
            let ObjectKind::Field { field: back, .. } = &loaded.scene.get(roots[i]).unwrap().data.kind else {
                panic!("a field");
            };
            prop_assert_eq!(back.kind.label(), f.kind.label());
        }
        let back = loaded.scene.get(roots[roots.len() - 2]).unwrap().data.kind.fields().unwrap().clone();
        prop_assert_eq!(back.layers.len(), list.layers.len());
        let bent = &loaded.scene.get(*roots.last().unwrap()).unwrap().data.fields;
        prop_assert_eq!(bent.layers.len(), list.layers.len());
        let _ = effector;
        // Labelled version 6: field objects are refused.
        prop_assert!(grid4d_io::from_bytes(&labelled(&bytes, 6)).is_err());
    }

    /// Step 18.8: Trails with random settings and objects, a Delay effector
    /// and Delay / Decay layers round-trip exactly; a version 6 file refuses
    /// them.
    #[test]
    fn trails_and_delays_round_trip_and_a_version_6_file_refuses_them(
        choice in 0usize..3,
        numbers in (0.0f32..=1.0, 0.0f32..=1.0, 1u32..100, 0.0f32..5.0),
        switches in (any::<bool>(), any::<bool>(), any::<bool>()),
    ) {
        use grid4d_geom::{field::{Blend, FieldLayer, LayerSource, Modifier}, follow::{Follow, FollowMode}};
        use grid4d_scene::{EffectorType, TrailMode, Trails};
        let follow = Follow { mode: FollowMode::ALL[choice], strength: numbers.0, damping: numbers.1, frames: numbers.2 };
        let mut doc = Document::new("history");
        let ball = doc.scene.insert(Node::new("Ball", ObjectKindTag::Sphere.default_kind()));
        let mut delay = ObjectKind::new_effector(EffectorType::Delay(follow));
        if let Some(list) = delay.fields_mut() {
            list.layers = vec![
                FieldLayer::new(LayerSource::Modifier(Modifier::Delay(follow)), Blend::Normal),
                FieldLayer::new(LayerSource::Modifier(Modifier::Decay(numbers.3)), Blend::Max),
            ];
        }
        doc.scene.insert(Node::new("Delay", delay.clone()));
        let trails = Trails {
            objects: if switches.0 { vec![ball] } else { Vec::new() },
            mode: TrailMode::ALL[usize::from(switches.1)],
            last_frames: switches.2,
            frames: numbers.2,
            step: numbers.2 % 7 + 1,
            smooth: switches.0,
            close: switches.1,
        };
        doc.scene.insert(Node::new("Trails", ObjectKind::Trails(trails.clone())));
        let bytes = grid4d_io::to_bytes(&doc).unwrap();
        check_v7(&bytes)?;
        let loaded = grid4d_io::from_bytes(&bytes).unwrap();
        prop_assert!(grid4d_io::to_bytes(&loaded).unwrap() == bytes, "saved again, the file changed");
        let roots = loaded.scene.roots();
        prop_assert_eq!(&loaded.scene.get(roots[1]).unwrap().data.kind, &delay);
        let ObjectKind::Trails(back) = &loaded.scene.get(roots[2]).unwrap().data.kind else { panic!("Trails") };
        let mut want = trails;
        want.objects = want.objects.iter().map(|_| roots[0]).collect();
        prop_assert_eq!(back, &want);
        prop_assert!(grid4d_io::from_bytes(&labelled(&bytes, 6)).is_err());
    }

    /// Step 18.7: a Fracture with random settings, source, inner material and
    /// effector round-trips exactly; a version 6 file refuses it.
    #[test]
    fn fractures_round_trip_and_a_version_6_file_refuses_them(
        choice in 0usize..3,
        numbers in (1u32..2_000, 0u32..9_999_999, 0.0f32..50.0),
        switches in (any::<bool>(), any::<bool>(), any::<bool>()),
    ) {
        use grid4d_scene::{CellPoints, Fracture, FractureMode, Material};
        let mut doc = Document::new("fracture");
        let stone = doc.scene.materials_mut().insert(Material::new("Stone"));
        let effector = doc.scene.insert(Node::new("Plain", ObjectKindTag::PlainEffector.default_kind()));
        let source = doc.scene.insert(Node::new("Points", ObjectKindTag::Sphere.default_kind()));
        let fracture = Fracture {
            mode: FractureMode::ALL[choice],
            points: CellPoints::ALL[usize::from(switches.0)],
            count: numbers.0,
            seed: numbers.1,
            gap: numbers.2,
            select_inner: switches.1,
        };
        let kind = ObjectKind::Fracture {
            fracture,
            source: switches.0.then_some(source),
            inner: switches.2.then_some(stone),
            effectors: vec![effector],
        };
        doc.scene.insert(Node::new("Fracture", kind));
        let bytes = grid4d_io::to_bytes(&doc).unwrap();
        check_v7(&bytes)?;
        let loaded = grid4d_io::from_bytes(&bytes).unwrap();
        prop_assert!(grid4d_io::to_bytes(&loaded).unwrap() == bytes, "saved again, the file changed");
        let roots = loaded.scene.roots();
        let ObjectKind::Fracture { fracture: back, source: back_source, inner, effectors } =
            &loaded.scene.get(roots[2]).unwrap().data.kind
        else {
            panic!("a Fracture");
        };
        prop_assert_eq!(*back, fracture);
        prop_assert_eq!(*back_source, switches.0.then_some(roots[1]));
        prop_assert_eq!(inner.is_some(), switches.2);
        prop_assert_eq!(effectors, &vec![roots[0]]);
        prop_assert!(grid4d_io::from_bytes(&labelled(&bytes, 6)).is_err());
    }

    /// Step 18.6: a Matrix and Text Clones with random settings and links
    /// round-trip exactly; a version 6 file refuses them.
    #[test]
    fn matrix_and_text_clones_round_trip_and_a_version_6_file_refuses_them(
        text in "[A-Za-z \\n]{0,12}",
        choice in 0usize..4,
        numbers in (1.0f32..300.0, 0.0f32..100.0),
        switches in (any::<bool>(), any::<bool>()),
    ) {
        use grid4d_geom::cloner::{Cloner, Layout};
        let mut doc = Document::new("matrix");
        let effector = doc.scene.insert(Node::new("Plain", ObjectKindTag::PlainEffector.default_kind()));
        let target = doc.scene.insert(Node::new("Target", ObjectKindTag::Sphere.default_kind()));
        let matrix = ObjectKind::Matrix {
            cloner: Cloner {
                layout: Layout::of_index(choice),
                ..Cloner::default()
            },
            object: switches.0.then_some(target),
            effectors: if switches.1 { vec![effector] } else { Vec::new() },
            show: grid4d_scene::MatrixShow::ALL[choice % 3],
            size: numbers.1,
        };
        doc.scene.insert(Node::new("Matrix", matrix));
        let mut clones = grid4d_scene::TextClones::default();
        clones.text.text = text.as_str().into();
        clones.text.height = numbers.0;
        clones.extrusion.offset = numbers.1;
        clones.extrusion.start_cap = switches.0;
        clones.pieces = grid4d_scene::TextPieces::ALL[choice];
        doc.scene.insert(Node::new(
            "Title",
            ObjectKind::TextClones {
                clones: clones.clone(),
                effectors: if switches.1 { vec![effector] } else { Vec::new() },
            },
        ));
        let bytes = grid4d_io::to_bytes(&doc).unwrap();
        check_v7(&bytes)?;
        let loaded = grid4d_io::from_bytes(&bytes).unwrap();
        prop_assert!(grid4d_io::to_bytes(&loaded).unwrap() == bytes, "saved again, the file changed");
        let roots = loaded.scene.roots();
        let ObjectKind::Matrix { object, effectors, size, .. } = &loaded.scene.get(roots[2]).unwrap().data.kind else {
            panic!("a Matrix");
        };
        prop_assert_eq!(*object, switches.0.then_some(roots[1]));
        prop_assert_eq!(effectors.len(), usize::from(switches.1));
        prop_assert_eq!(*size, numbers.1);
        let ObjectKind::TextClones { clones: back, .. } = &loaded.scene.get(roots[3]).unwrap().data.kind else {
            panic!("Text Clones");
        };
        prop_assert_eq!(back, &clones);
        prop_assert!(grid4d_io::from_bytes(&labelled(&bytes, 6)).is_err());
    }

    /// Step 18.5: every new effector, its settings random and linked or not,
    /// round-trips exactly; a version 6 file refuses it.
    #[test]
    fn effectors_2_round_trip_and_a_version_6_file_refuses_them(
        which in 0usize..9,
        choice in 0usize..5,
        numbers in (0.0f32..=1.0, 0.0f32..=1.0, 0.1f32..500.0, -2.0f32..2.0),
        switches in (any::<bool>(), any::<bool>()),
        counts in (0u32..100, -50i32..50),
    ) {
        use grid4d_geom::effector as e;
        use grid4d_scene::EffectorType;
        let mut doc = Document::new("effectors 2");
        let linked = doc.scene.insert(Node::new("Linked", ObjectKindTag::Circle.default_kind()));
        let link = switches.1.then_some(linked);
        let effect = match which {
            0 => EffectorType::Picture {
                picture: e::PictureEffector {
                    mapping: e::PictureMapping::ALL[choice % 2],
                    channel: e::PictureChannel::ALL[choice],
                    size: glam::Vec2::new(numbers.2, numbers.2 * 0.5),
                    use_picture_color: switches.0,
                },
                texture: None,
            },
            1 => EffectorType::Formula({
                let mut formula = grid4d_geom::field::FormulaField::new("x + y * index");
                formula.frequency = numbers.3;
                formula
            }),
            2 => EffectorType::Step(e::StepEffector {
                curve: grid4d_geom::field::Interpolation::ALL[choice % 4],
                reverse: switches.0,
            }),
            3 => EffectorType::Time,
            4 => EffectorType::LookAt {
                look: e::LookAt {
                    up: e::LookUp::ALL[choice % 2],
                    reverse: switches.0,
                },
                target: link,
            },
            5 => EffectorType::Spacing(e::Spacing {
                mode: e::SpacingMode::ALL[choice % 3],
                radius: numbers.2,
                iterations: counts.0,
            }),
            6 => EffectorType::Volume {
                volume: e::Volume { outside: switches.0 },
                object: link,
            },
            7 => EffectorType::AlongSpline {
                along: e::AlongSplineEffector {
                    mode: e::AlongMode::ALL[choice % 2],
                    start: numbers.0,
                    end: numbers.1,
                    align: switches.0,
                },
                spline: link,
            },
            _ => EffectorType::CopyFrom {
                copy: e::CopyFrom {
                    mode: e::CopyMode::ALL[choice % 2],
                    offset: counts.1,
                },
                source: link,
            },
        };
        let mut kind = ObjectKind::new_effector(effect);
        if let ObjectKind::Effector { effector, .. } = &mut kind {
            effector.strength = numbers.3;
            effector.weight = numbers.0;
        }
        doc.scene.insert(Node::new("Effector", kind.clone()));
        let bytes = grid4d_io::to_bytes(&doc).unwrap();
        check_v7(&bytes)?;
        let loaded = grid4d_io::from_bytes(&bytes).unwrap();
        prop_assert!(grid4d_io::to_bytes(&loaded).unwrap() == bytes, "saved again, the file changed");
        let roots = loaded.scene.roots();
        let back = &loaded.scene.get(roots[1]).unwrap().data.kind;
        // The link names the loaded document's own object.
        let mut want = kind;
        if let ObjectKind::Effector { effect, .. } = &mut want
            && let Some(slot) = effect.link_mut()
        {
            *slot = slot.map(|_| roots[0]);
        }
        prop_assert_eq!(back, &want);
        prop_assert!(grid4d_io::from_bytes(&labelled(&bytes, 6)).is_err());
    }

    /// Step 18.4: the Cloner's new layouts, Clone Selections and an
    /// effector's weight and visibility round-trip exactly; a version 6 file
    /// refuses the layouts and drops the effector's new settings.
    #[test]
    fn cloner_2_round_trips_and_a_version_6_file_refuses_it(
        mode in 0usize..3,
        choice in 0usize..3,
        counts in (0u32..200, 1u32..50, 1u32..50),
        numbers in (-10.0f32..10.0, 0.0f32..=1.0, 0.0f32..=1.0, 1.0f32..500.0),
        switches in (any::<bool>(), any::<bool>()),
        clones in prop::collection::btree_set(0usize..10_000, 0..20),
        weight in prop_oneof![Just(0.0f32), -1.0f32..=1.0],
    ) {
        use grid4d_geom::cloner::{
            AlongSpline, Cloner, Distribution, Form, Honeycomb, Layout, OffsetDirection, Spread, Surface,
        };
        use grid4d_geom::effector::{Effector, Visibility};
        let layout = match mode {
            0 => Layout::AlongSpline(AlongSpline {
                spread: Spread::ALL[choice],
                count: counts.0,
                step: numbers.3,
                offset: numbers.0,
                start: numbers.1,
                end: numbers.2,
                align: switches.0,
            }),
            1 => Layout::Honeycomb(Honeycomb {
                form: Form::ALL[choice % 2],
                columns: counts.1,
                rows: counts.2,
                width: numbers.3,
                height: numbers.3 * 0.5,
                direction: OffsetDirection::ALL[usize::from(switches.0)],
                offset: numbers.1,
            }),
            _ => Layout::Object(Surface {
                distribution: Distribution::ALL[choice],
                align: switches.0,
                count: counts.0,
                seed: counts.1,
            }),
        };
        let mut doc = Document::new("cloner 2");
        let path = doc.scene.insert(Node::new("Path", ObjectKindTag::Circle.default_kind()));
        let effector = Effector {
            weight,
            visibility: Visibility::ALL[choice],
            ..Effector::plain()
        };
        let effector = doc.scene.insert(Node::new(
            "Effector",
            ObjectKind::PlainEffector { effector, fields: grid4d_scene::FieldList::default() },
        ));
        let mut cloner = Node::new(
            "Cloner",
            ObjectKind::Cloner {
                cloner: Cloner { layout, ..Cloner::default() },
                object: switches.1.then_some(path),
                effectors: vec![effector],
            },
        );
        cloner.data.tags.push(Tag::CloneSelection(grid4d_scene::CloneSelection {
            name: "Picked".into(),
            clones: std::sync::Arc::new(clones.iter().copied().collect()),
        }));
        doc.scene.insert(cloner);
        let bytes = grid4d_io::to_bytes(&doc).unwrap();
        check_v7(&bytes)?;
        let loaded = grid4d_io::from_bytes(&bytes).unwrap();
        prop_assert!(grid4d_io::to_bytes(&loaded).unwrap() == bytes, "saved again, the file changed");
        let roots = loaded.scene.roots();
        let back = &loaded.scene.get(roots[2]).unwrap().data;
        let ObjectKind::Cloner { cloner: back_cloner, object, .. } = &back.kind else {
            panic!("a Cloner");
        };
        prop_assert_eq!(back_cloner.layout, layout);
        prop_assert_eq!(object.is_some(), switches.1);
        let Some(Tag::CloneSelection(selection)) = back.tags.first() else {
            panic!("a Clone Selection");
        };
        prop_assert_eq!(selection.clones.iter().collect::<Vec<_>>(), clones.iter().copied().collect::<Vec<_>>());
        let back_effector = *loaded.scene.get(roots[1]).unwrap().data.kind.effector().unwrap();
        prop_assert_eq!((back_effector.weight, back_effector.visibility), (weight, Visibility::ALL[choice]));
        // Labelled version 6: new layouts and the tag are refused; an
        // effector's weight and visibility alone are dropped.
        prop_assert!(grid4d_io::from_bytes(&labelled(&bytes, 6)).is_err());
    }

    /// What version 6 adds round-trips; a version 5 file naming it is
    /// refused, as Grid4D 1.2 refused it.
    #[test]
    fn version_6_additions_round_trip_and_a_version_5_file_refuses_them(
        objects in prop::collection::vec(object(), 0..6),
        mode in 0usize..4,
        merge_faces in any::<bool>(),
        select_cut_edges in any::<bool>(),
        weld in prop_oneof![Just(0.01f32), 0.0f32..100.0],
        plane in 0usize..3,
        switches in (any::<bool>(), any::<bool>(), any::<bool>(), any::<bool>()),
        tolerance in prop_oneof![Just(0.1f32), 0.0f32..100.0],
        linked in any::<bool>(),
        reduce in (prop_oneof![Just(0.5f32), 0.0f32..=1.0], any::<bool>(), any::<bool>(), any::<bool>()),
        spline_mode in 0usize..4,
    ) {
        let mut doc = document(objects, Vec::new(), Vec::new());
        let boolean = grid4d_scene::Boolean {
            mode: grid4d_scene::BooleanMode::ALL[mode],
            merge_faces,
            select_cut_edges,
            weld,
            hard_cut_edges: switches.0,
        };
        let id = doc.scene.insert(Node::new("Boolean", ObjectKind::Boolean(boolean)));
        let a = doc.scene.insert_child(id, Node::new("A", ObjectKindTag::Cube.default_kind())).unwrap();
        // Step 17.4: a Symmetry, a Join, an Instance (linked or not).
        let symmetry = grid4d_geom::symmetry::Symmetry {
            plane: grid4d_geom::symmetry::MirrorPlane::ALL[plane],
            weld: switches.0,
            tolerance: weld.min(100.0),
            hold: switches.1,
            flip: switches.2,
        };
        doc.scene.insert(Node::new("Symmetry", ObjectKind::Symmetry(symmetry)));
        let join = grid4d_scene::Join { weld: switches.3, tolerance };
        doc.scene.insert(Node::new("Join", ObjectKind::Join(join)));
        let instance = ObjectKind::Instance { reference: linked.then_some(a) };
        doc.scene.insert(Node::new("Instance", instance));
        // Step 17.5: a Spline Boolean and a Reduce (its Keep keyed).
        let spline_boolean = grid4d_geom::spline_boolean::SplineBoolean {
            mode: grid4d_geom::spline_boolean::SplineBooleanMode::ALL[spline_mode],
            plane: grid4d_geom::spline::SplinePlane::ALL[plane],
        };
        doc.scene.insert(Node::new("Spline Boolean", ObjectKind::SplineBoolean(spline_boolean)));
        let reduce = grid4d_scene::Reduce {
            keep: reduce.0,
            keep_borders: reduce.1,
            keep_seams: reduce.2,
            keep_hard: reduce.1,
            together: reduce.3,
        };
        let mut reducer = Node::new("Reduce", ObjectKind::Reduce(reduce));
        reducer.data.tracks.push(Track {
            param: Param::Object(grid4d_scene::ObjectParam::Keep),
            curve: Curve::from_keys([Key::new(0.0, reduce.keep)]),
        });
        doc.scene.insert(reducer);
        let bytes = grid4d_io::to_bytes(&doc).unwrap();
        check_v7(&bytes)?;
        let loaded = grid4d_io::from_bytes(&bytes).unwrap();
        let named = |name: &str| loaded.scene.iter().find(|(_, n)| n.data.name == name).unwrap().1;
        let back = named("Boolean");
        prop_assert_eq!(&back.data.kind, &ObjectKind::Boolean(boolean));
        prop_assert_eq!(&named("Symmetry").data.kind, &ObjectKind::Symmetry(symmetry));
        prop_assert_eq!(&named("Join").data.kind, &ObjectKind::Join(join));
        prop_assert_eq!(&named("Spline Boolean").data.kind, &ObjectKind::SplineBoolean(spline_boolean));
        prop_assert_eq!(&named("Reduce").data.kind, &ObjectKind::Reduce(reduce));
        prop_assert_eq!(named("Reduce").data.tracks.len(), 1);
        let ObjectKind::Instance { reference } = named("Instance").data.kind else {
            panic!("an Instance")
        };
        prop_assert_eq!(reference.and_then(|r| loaded.scene.get(r)).map(|n| n.data.name.as_str()), linked.then_some("A"));
        prop_assert!(grid4d_io::to_bytes(&loaded).unwrap() == bytes);
        // Version 6's own: labelled so (Grid4D 1.3), the same document.
        let as_v6 = grid4d_io::from_bytes(&labelled(&bytes, 6)).unwrap();
        prop_assert!(grid4d_io::to_bytes(&as_v6).unwrap() == bytes, "version 6 read differently");
        prop_assert!(grid4d_io::from_bytes(&labelled(&bytes, 5)).is_err());
    }

    /// Step 17.9: the six deformers, with random settings and links,
    /// round-trip; a version 5 file naming one is refused.
    #[test]
    fn deformers_round_trip_and_a_version_5_file_refuses_them(
        shape in 0usize..2,
        sizes in (1.0f32..500.0, 1.0f32..500.0, 0.0f32..500.0),
        angles in (-6.0f32..6.0, -6.0f32..6.0),
        strength in 0.0f32..=1.0,
        choices in (0usize..6, 0usize..2, 0usize..2, 0usize..2, 0usize..4, 0usize..3),
        counts in (1u32..=8, any::<u32>(), 1u32..=200),
        numbers in (0.01f32..200.0, -50.0f32..50.0, 0.0f32..=1.0),
        switches in (any::<bool>(), any::<bool>(), any::<bool>()),
    ) {
        use grid4d_geom::deformers as d;
        let mut doc = document(Vec::new(), Vec::new(), Vec::new());
        let texture = doc.scene.textures_mut().insert(grid4d_scene::Texture::linked(std::path::PathBuf::from("height.png")));
        let host = doc.scene.insert(Node::new("Host", ObjectKindTag::Plane.default_kind()));
        let path = doc.scene.insert(Node::new("Path", ObjectKindTag::Helix.default_kind()));
        let wrap = ObjectKind::Wrap(d::Wrap {
            shape: d::WrapShape::ALL[shape],
            width: sizes.0,
            height: sizes.1,
            radius: sizes.2,
            start: angles.0,
            end: angles.1,
            strength,
        });
        let follow = ObjectKind::FollowSpline {
            follow: d::FollowSpline {
                axis: d::AxisDirection::ALL[choices.0],
                fit: d::PathFit::ALL[choices.1],
                offset: numbers.2,
                strength,
            },
            spline: switches.0.then_some(path),
        };
        let displace = ObjectKind::Displace {
            displace: d::Displace {
                source: d::DisplaceSource::ALL[choices.2],
                mapping: d::DisplaceMapping::ALL[choices.3],
                noise_scale: numbers.0,
                octaves: counts.0,
                seed: counts.1,
                height: numbers.1,
                mid: numbers.2,
                direction: d::DisplaceDirection::ALL[choices.4],
                strength,
            },
            texture: switches.1.then_some(texture),
        };
        let project = ObjectKind::ProjectToSurface {
            project: d::ProjectToSurface {
                mode: d::ProjectMode::ALL[choices.5],
                offset: numbers.1,
                strength,
            },
            target: switches.2.then_some(host),
        };
        let smooth = ObjectKind::Smooth(d::Smooth {
            iterations: counts.2,
            keep_volume: switches.0,
            keep_borders: switches.1,
            strength,
        });
        let explode = ObjectKind::Explode(d::Explode {
            strength,
            distance: numbers.1,
            variation: numbers.2,
            spin: angles.0,
            end_size: sizes.2 / 100.0,
            seed: counts.1,
        });
        let kinds = [
            ("Wrap", wrap),
            ("Follow Spline", follow),
            ("Displace", displace),
            ("Project to Surface", project),
            ("Smooth", smooth),
            ("Explode", explode),
        ];
        for (name, kind) in &kinds {
            doc.scene.insert_child(host, Node::new(*name, kind.clone())).unwrap();
        }
        let bytes = grid4d_io::to_bytes(&doc).unwrap();
        check_v7(&bytes)?;
        let loaded = grid4d_io::from_bytes(&bytes).unwrap();
        let named = |name: &str| loaded.scene.iter().find(|(_, n)| n.data.name == name).unwrap();
        let (new_host, _) = named("Host");
        let (new_path, _) = named("Path");
        let new_texture = loaded.scene.textures().ids()[0];
        for (name, kind) in kinds {
            // Links point at the loaded document's objects and texture.
            let mut expected = kind;
            match &mut expected {
                ObjectKind::FollowSpline { spline, .. } => *spline = spline.map(|_| new_path),
                ObjectKind::ProjectToSurface { target, .. } => *target = target.map(|_| new_host),
                ObjectKind::Displace { texture, .. } => *texture = texture.map(|_| new_texture),
                _ => {}
            }
            prop_assert_eq!(&named(name).1.data.kind, &expected, "{}", name);
        }
        prop_assert!(grid4d_io::to_bytes(&loaded).unwrap() == bytes);
        // Version 6's own: labelled so (Grid4D 1.3), the same document.
        let as_v6 = grid4d_io::from_bytes(&labelled(&bytes, 6)).unwrap();
        prop_assert!(grid4d_io::to_bytes(&as_v6).unwrap() == bytes, "version 6 read differently");
        prop_assert!(grid4d_io::from_bytes(&labelled(&bytes, 5)).is_err());
    }

    /// Written as version 3 (Grid4D 1.0) would have: the same document comes
    /// back. Every document the strategies make holds only what version 3
    /// holds; Phase 15's additions get strategies of their own.
    #[test]
    fn random_version_3_documents_read_as_the_same_document(
        objects in prop::collection::vec(object(), 0..12),
        materials in prop::collection::vec((colour(), 0.0f32..=1.0), 0..3),
        layers in prop::collection::vec(colour(), 0..3),
    ) {
        let doc = document(objects, materials, layers);
        let bytes = grid4d_io::to_bytes(&doc).unwrap();
        check_v7(&bytes)?;
        let loaded = grid4d_io::from_bytes(&labelled(&bytes, 3)).unwrap();
        prop_assert!(grid4d_io::to_bytes(&loaded).unwrap() == bytes, "version 3 read differently");
    }
}

/// All the strategies for documents through 1.4 also exercise the upgrades
/// from version 7 on.
fn check_v7(bytes: &[u8]) -> Result<(), TestCaseError> {
    for version in [7, 9] {
        let upgraded = grid4d_io::from_bytes(&labelled(bytes, version)).unwrap();
        prop_assert!(
            grid4d_io::to_bytes(&upgraded).unwrap() == bytes,
            "version {version} read differently"
        );
    }
    Ok(())
}

/// The archive `bytes` with its `document.json` labelled `version`.
fn labelled(bytes: &[u8], version: u32) -> Vec<u8> {
    use std::io::{Cursor, Read as _, Write as _};

    let current = format!("\"version\": {}", grid4d_io::FORMAT_VERSION);
    let mut archive = zip::ZipArchive::new(Cursor::new(bytes)).unwrap();
    let mut out = zip::ZipWriter::new(Cursor::new(Vec::new()));
    for i in 0..archive.len() {
        let mut entry = archive.by_index(i).unwrap();
        let name = entry.name().unwrap().into_owned();
        let mut data = Vec::new();
        entry.read_to_end(&mut data).unwrap();
        if name == "document.json" {
            let text = String::from_utf8(data).unwrap();
            assert!(text.contains(&current));
            data = text
                .replacen(&current, &format!("\"version\": {version}"), 1)
                .into_bytes();
        }
        out.start_file(name, zip::write::SimpleFileOptions::default()).unwrap();
        out.write_all(&data).unwrap();
    }
    out.finish().unwrap().into_inner()
}
