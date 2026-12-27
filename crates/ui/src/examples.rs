//! File ▸ New from Example: the starter scenes, built here by code — each shows
//! one idea, moves, and renders as it is (see
//! `docs/reference/app-starter-scenes.md`).

use std::f32::consts::{FRAC_PI_2, TAU};

use glam::Vec3;
use grid4d_geom::{
    cloner::{Cloner, GridArray, Honeycomb, Layout},
    effector::{Effector, Visibility},
    field::{Blend, Field, FieldKind, FieldLayer, FormulaField, LayerSource, Shape, ShapeField},
    follow::{Follow, FollowMode},
    spline::{
        Interpolation as Sampling, Segment, Spline, SplinePlane, SplinePrimitive, SplineShape, SplineType, Text,
        TextAlign,
    },
    surface::{ExtrudeDirection, Extrusion, Lathe, Sweep},
};
use grid4d_scene::{
    AlongPath, AreaShape, Axis, Body, Components, Curve, Document, EffectorType, Environment, FieldList, FrameRange,
    ImageFormat, Interpolation, Key, Lens, LightDetails, LightShadow, LightType, Linking, MassMode, Material,
    MaterialId, MaterialTag, Node, NodeId, NoiseThreshold, ObjectKind, Param, RenderSettings, Sky, SplineHandle, Tag,
    TextClones, TextPieces, TimeSettings, Track, Transform,
};

use crate::i18n::key;

/// A starter scene.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum Example {
    AnimatedTitle,
    ProductTurntable,
    CameraOnRails,
    LoopingGrid,
    WallOfBlocks,
}

/// A starter scene as a new document, and what the editor shows of it.
#[derive(Debug)]
pub struct Opened {
    pub doc: Document,
    /// The camera the view looks through.
    pub camera: NodeId,
    /// The object to change first.
    pub selected: NodeId,
}

impl Example {
    pub const ALL: [Self; 5] = [
        Self::AnimatedTitle,
        Self::ProductTurntable,
        Self::CameraOnRails,
        Self::LoopingGrid,
        Self::WallOfBlocks,
    ];

    /// Its name in the menu (and, in English, the document's).
    #[must_use]
    pub const fn label(self) -> &'static str {
        match self {
            Self::AnimatedTitle => key("Animated Title"),
            Self::ProductTurntable => key("Product Turntable"),
            Self::CameraOnRails => key("Camera on Rails"),
            Self::LoopingGrid => key("Looping Grid"),
            Self::WallOfBlocks => key("Wall of Blocks"),
        }
    }

    /// What it shows.
    #[must_use]
    pub const fn hint(self) -> &'static str {
        match self {
            Self::AnimatedTitle => key("Text Clones: letters that stand up one after another. Type your own text"),
            Self::ProductTurntable => key("An object made of splines turns once under studio lights"),
            Self::CameraOnRails => key("A camera follows a spline over a city of clones, looking at its tower"),
            Self::LoopingGrid => key("A formula moves a grid of clones in a wave that repeats without a seam"),
            Self::WallOfBlocks => key("Simulation: a ball knocks over a wall of clones"),
        }
    }

    /// A new document with the scene.
    #[must_use]
    pub fn open(self) -> Opened {
        match self {
            Self::AnimatedTitle => animated_title(),
            Self::ProductTurntable => product_turntable(),
            Self::CameraOnRails => camera_on_rails(),
            Self::LoopingGrid => looping_grid(),
            Self::WallOfBlocks => wall_of_blocks(),
        }
    }
}

const FPS: u32 = 30;

/// A document of `frames` frames, set to render them all as a movie of
/// `width` × 720: minutes rather than hours (Render ▸ Render Preset has the
/// final sizes and quality).
fn document(example: Example, width: u32, frames: i32) -> Document {
    let mut doc = Document::new(example.label());
    doc.time.set_settings(TimeSettings {
        fps: FPS,
        start: 0,
        end: frames - 1,
        looping: true,
    });
    doc.render = RenderSettings {
        width,
        height: 720,
        frames: FrameRange::All,
        format: ImageFormat::Mp4,
        output: example.label().to_owned(),
        bounces: 3,
        min_samples: 8,
        samples: 32,
        noise_threshold: NoiseThreshold::from_thousandths(20),
        ..RenderSettings::for_new_documents()
    };
    doc
}

fn at(x: f32, y: f32, z: f32) -> Transform {
    Transform::from_position(Vec3::new(x, y, z))
}

/// Adds `kind` under `parent` (at the top level without one).
fn add(doc: &mut Document, parent: Option<NodeId>, name: &str, kind: ObjectKind, transform: Transform) -> NodeId {
    let node = Node::new(name, kind).with_transform(transform);
    match parent {
        // The parents here were just inserted: this cannot fail.
        Some(parent) => doc.scene.insert_child(parent, node).unwrap_or_default(),
        None => doc.scene.insert(node),
    }
}

fn tag(doc: &mut Document, id: NodeId, tag: Tag) {
    if let Some(node) = doc.scene.get_mut(id) {
        node.data.tags.push(tag);
    }
}

fn tint(doc: &mut Document, id: NodeId, color: [f32; 3]) {
    if let Some(node) = doc.scene.get_mut(id) {
        node.data.display_color = color;
    }
}

fn animate(doc: &mut Document, id: NodeId, param: Param, interpolation: Interpolation, keys: &[(f64, f32)]) {
    if let Some(node) = doc.scene.get_mut(id) {
        node.data.tracks.push(Track {
            param,
            curve: Curve::from_keys(keys.iter().map(|&(frame, value)| Key {
                interpolation,
                ..Key::new(frame, value)
            })),
        });
    }
}

fn material(doc: &mut Document, name: &str, color: [f32; 3], roughness: f32) -> MaterialId {
    material_with(doc, name, color, roughness, |_| {})
}

fn material_with(
    doc: &mut Document,
    name: &str,
    color: [f32; 3],
    roughness: f32,
    change: impl FnOnce(&mut Material),
) -> MaterialId {
    let mut material = Material::new(name);
    (material.color, material.roughness) = (color, roughness);
    change(&mut material);
    doc.scene.materials_mut().insert(material)
}

fn paint(doc: &mut Document, id: NodeId, material: MaterialId) {
    tag(doc, id, Tag::Material(MaterialTag::new(Some(material))));
}

/// A rectangular area light at `from`, turned towards `aim`.
fn softbox(doc: &mut Document, name: &str, from: Vec3, aim: NodeId, size: [f32; 2], intensity: f32, color: [f32; 3]) {
    let kind = ObjectKind::Light {
        color,
        intensity,
        light_type: LightType::Area,
        details: LightDetails {
            area_shape: AreaShape::Rectangle,
            area_size: size,
            area_visible: false,
            ..LightDetails::default()
        },
        shadow: LightShadow::Area,
        linking: Linking::default(),
        group: String::new(),
    };
    let light = add(doc, None, name, kind, Transform::from_position(from));
    look_at(doc, light, aim);
}

/// A Target tag that turns `id` towards `aim`.
fn look_at(doc: &mut Document, id: NodeId, aim: NodeId) {
    tag(
        doc,
        id,
        Tag::Target(grid4d_scene::Target {
            target: Some(aim),
            ..grid4d_scene::Target::default()
        }),
    );
}

fn camera(doc: &mut Document, from: Vec3, aim: NodeId, fov_y_deg: f32, lens: Lens) -> NodeId {
    let id = add(
        doc,
        None,
        "Camera",
        ObjectKind::Camera { fov_y_deg, lens },
        Transform::from_position(from),
    );
    look_at(doc, id, aim);
    id
}

/// Even light from everywhere: the background's grey.
fn surroundings(doc: &mut Document, intensity: f32) {
    let kind = ObjectKind::Environment(Environment {
        intensity,
        ..Environment::default()
    });
    add(doc, None, "Surroundings", kind, Transform::default());
}

/// An editable spline of one segment. `points` are (point, incoming tangent,
/// outgoing tangent); the tangents shape a Bezier spline.
fn curve(kind: SplineType, closed: bool, points: &[(Vec3, Vec3, Vec3)]) -> ObjectKind {
    let spline = Spline {
        kind,
        points: points.iter().map(|p| p.0).collect(),
        tangents: points.iter().map(|p| [p.1, p.2]).collect(),
        segments: vec![Segment {
            count: u32::try_from(points.len()).unwrap_or(0),
            closed,
        }],
    };
    ObjectKind::Spline {
        spline: SplineHandle::new(spline),
        interpolation: Sampling::default(),
        components: Components::default(),
    }
}

/// A studio backdrop: a floor that bends up into a wall behind the scene.
fn backdrop(doc: &mut Document, material: MaterialId) {
    const WIDTH: f32 = 4000.0;
    let sheet = Extrusion {
        direction: ExtrudeDirection::Absolute,
        movement: Vec3::new(WIDTH, 0.0, 0.0),
        start_cap: false,
        end_cap: false,
        ..Extrusion::default()
    };
    let extrude = add(
        doc,
        None,
        "Backdrop",
        ObjectKind::Extrude {
            extrusion: sheet,
            hierarchical: false,
        },
        at(-WIDTH * 0.5, 0.0, 0.0),
    );
    let (o, bend) = (Vec3::ZERO, 165.0);
    let outline = curve(
        SplineType::Bezier,
        false,
        &[
            (Vec3::new(0.0, 0.0, 1500.0), o, o),
            (Vec3::new(0.0, 0.0, -300.0), o, Vec3::new(0.0, 0.0, -bend)),
            (Vec3::new(0.0, 300.0, -600.0), Vec3::new(0.0, -bend, 0.0), o),
            (Vec3::new(0.0, 1800.0, -600.0), o, o),
        ],
    );
    add(doc, Some(extrude), "Outline", outline, Transform::default());
    paint(doc, extrude, material);
}

/// A list of one field object.
fn field_list(field: NodeId) -> FieldList {
    FieldList {
        layers: vec![FieldLayer::new(LayerSource::Object(field), Blend::Normal)],
    }
}

fn animated_title() -> Opened {
    let mut doc = document(Example::AnimatedTitle, 1280, 120);

    // The field sweeps to the right: letters it has yet to pass lie flat and
    // tiny, those behind it stand.
    let sweep = Field::new(FieldKind::Shape(ShapeField {
        size: Vec3::new(300.0, 300.0, 220.0),
        ..ShapeField::of(Shape::Linear)
    }));
    let effector = Effector {
        use_position: false,
        use_scale: true,
        uniform_scale: true,
        scale: Vec3::splat(-1.0),
        use_rotation: true,
        rotation: Vec3::new(0.0, -FRAC_PI_2, 0.0),
        ..Effector::plain()
    };
    let title = add(
        &mut doc,
        None,
        "Title",
        ObjectKind::TextClones {
            clones: TextClones {
                text: Text {
                    height: 170.0,
                    align: TextAlign::Center,
                    plane: SplinePlane::XY,
                    horizontal_spacing: 6.0,
                    ..Text::new("Your Title")
                },
                extrusion: Extrusion {
                    offset: 34.0,
                    ..Extrusion::default()
                },
                pieces: TextPieces::Letters,
            },
            effectors: Vec::new(),
        },
        Transform::default(),
    );
    let field = add(
        &mut doc,
        None,
        "Reveal",
        ObjectKind::Field {
            field: sweep,
            texture: None,
        },
        // Its +Z, where it is full, points right.
        at(0.0, 80.0, 0.0).with_rotation_deg(Vec3::new(90.0, 0.0, 0.0)),
    );
    animate(
        &mut doc,
        field,
        Param::Position(Axis::X),
        Interpolation::Linear,
        &[(5.0, -640.0), (55.0, 640.0)],
    );
    let lie_down = add(
        &mut doc,
        None,
        "Lie Down",
        ObjectKind::PlainEffector {
            effector,
            fields: field_list(field),
        },
        Transform::default(),
    );
    let spring = add(
        &mut doc,
        None,
        "Spring",
        ObjectKind::Effector {
            effector: Effector {
                use_position: false,
                use_scale: true,
                use_rotation: true,
                ..Effector::plain()
            },
            fields: FieldList::default(),
            effect: EffectorType::Delay(Follow {
                mode: FollowMode::Spring,
                strength: 0.35,
                damping: 0.3,
                ..Follow::default()
            }),
        },
        Transform::default(),
    );
    if let Some(node) = doc.scene.get_mut(title)
        && let ObjectKind::TextClones { effectors, .. } = &mut node.data.kind
    {
        *effectors = vec![lie_down, spring];
    }

    let letters = material_with(&mut doc, "Letters", [0.92, 0.9, 0.86], 0.4, |m| m.clearcoat = 0.6);
    paint(&mut doc, title, letters);
    let wall = material(&mut doc, "Backdrop", [0.62, 0.07, 0.03], 0.9);
    backdrop(&mut doc, wall);

    let aim = add(&mut doc, None, "Aim", ObjectKind::Null, at(0.0, 95.0, 0.0));
    let camera = camera(&mut doc, Vec3::new(-120.0, 150.0, 1150.0), aim, 29.0, Lens::default());
    animate(
        &mut doc,
        camera,
        Param::Position(Axis::Z),
        Interpolation::Spline,
        &[(0.0, 1250.0), (119.0, 1050.0)],
    );
    let warm = [1.0, 0.95, 0.88];
    softbox(
        &mut doc,
        "Key Light",
        Vec3::new(-420.0, 620.0, 900.0),
        aim,
        [420.0, 420.0],
        4.2,
        warm,
    );
    softbox(
        &mut doc,
        "Fill Light",
        Vec3::new(800.0, 420.0, 760.0),
        aim,
        [600.0, 400.0],
        1.0,
        [0.9, 0.95, 1.0],
    );
    surroundings(&mut doc, 0.35);
    // Opened where it can be read: at the start nothing stands yet.
    doc.time.set_frame(60);
    Opened {
        doc,
        camera,
        selected: title,
    }
}

fn product_turntable() -> Opened {
    const FRAMES: i32 = 120;
    let mut doc = document(Example::ProductTurntable, 1280, FRAMES);
    let turntable = add(&mut doc, None, "Turntable", ObjectKind::Null, Transform::default());
    // A whole turn ends where the next one starts: at the frame after the last.
    animate(
        &mut doc,
        turntable,
        Param::Rotation(Axis::X),
        Interpolation::Linear,
        &[(0.0, 0.0), (f64::from(FRAMES), TAU)],
    );

    let disc = add(
        &mut doc,
        Some(turntable),
        "Pedestal",
        ObjectKind::Cylinder {
            radius: 95.0,
            height: 16.0,
            rotation_segments: 96,
            height_segments: 1,
        },
        at(0.0, 8.0, 0.0),
    );
    let mug = add(&mut doc, Some(turntable), "Mug", ObjectKind::Null, at(0.0, 16.0, 0.0));
    let body = add(
        &mut doc,
        Some(mug),
        "Body",
        ObjectKind::Lathe(Lathe {
            subdivision: 96,
            ..Lathe::default()
        }),
        Transform::default(),
    );
    // Half its outline: up the outside, over the rim, down the inside.
    let (o, v) = (Vec3::ZERO, |x: f32, y: f32| Vec3::new(x, y, 0.0));
    let profile = curve(
        SplineType::Bezier,
        false,
        &[
            (v(0.0, 2.0), o, o),
            (v(28.0, 2.0), o, o),
            (v(30.0, 0.0), o, v(4.0, 0.0)),
            (v(42.0, 12.0), v(0.0, -7.0), o),
            (v(42.0, 97.0), o, v(0.0, 2.6)),
            (v(37.0, 97.0), v(0.0, 2.6), o),
            (v(37.0, 14.0), o, v(0.0, -5.0)),
            (v(28.0, 6.0), v(5.0, 0.0), o),
            (v(0.0, 6.0), o, o),
        ],
    );
    add(&mut doc, Some(body), "Profile", profile, Transform::default());
    let handle = add(
        &mut doc,
        Some(mug),
        "Handle",
        ObjectKind::Sweep(Sweep::default()),
        Transform::default(),
    );
    add(
        &mut doc,
        Some(handle),
        "Handle Profile",
        ObjectKind::SplinePrimitive(SplinePrimitive::new(SplineShape::Circle {
            radius: 7.0,
            ellipse: Some(4.5),
            ring: None,
        })),
        Transform::default(),
    );
    let path = curve(
        SplineType::Bezier,
        false,
        &[
            (v(39.0, 80.0), o, v(22.0, 6.0)),
            (v(74.0, 54.0), v(0.0, 18.0), v(0.0, -18.0)),
            (v(39.0, 24.0), v(22.0, -2.0), o),
        ],
    );
    add(&mut doc, Some(handle), "Handle Path", path, Transform::default());
    let coffee = add(
        &mut doc,
        Some(mug),
        "Coffee",
        ObjectKind::Disc {
            inner_radius: 0.0,
            outer_radius: 37.5,
            rotation_segments: 96,
            disc_segments: 1,
        },
        at(0.0, 84.0, 0.0),
    );

    let glaze = material_with(&mut doc, "Glaze", [0.02, 0.22, 0.24], 0.35, |m| m.clearcoat = 1.0);
    paint(&mut doc, mug, glaze);
    let dark = material(&mut doc, "Coffee", [0.05, 0.02, 0.008], 0.08);
    paint(&mut doc, coffee, dark);
    let stone = material(&mut doc, "Pedestal", [0.75, 0.7, 0.62], 0.6);
    paint(&mut doc, disc, stone);
    let wall = material(&mut doc, "Backdrop", [0.72, 0.5, 0.34], 0.9);
    backdrop(&mut doc, wall);

    let aim = add(&mut doc, None, "Aim", ObjectKind::Null, at(8.0, 58.0, 0.0));
    let lens = Lens {
        depth_of_field: true,
        focus_object: Some(aim),
        f_stop: 1.4,
        ..Lens::default()
    };
    let camera = camera(&mut doc, Vec3::new(0.0, 215.0, 430.0), aim, 24.0, lens);
    softbox(
        &mut doc,
        "Key Light",
        Vec3::new(-330.0, 330.0, 210.0),
        aim,
        [220.0, 220.0],
        0.42,
        [1.0, 0.96, 0.9],
    );
    softbox(
        &mut doc,
        "Rim Light",
        Vec3::new(330.0, 260.0, -170.0),
        aim,
        [90.0, 320.0],
        0.3,
        [0.9, 0.95, 1.0],
    );
    surroundings(&mut doc, 0.45);
    Opened {
        doc,
        camera,
        selected: turntable,
    }
}

fn camera_on_rails() -> Opened {
    const FRAMES: i32 = 240;
    let mut doc = document(Example::CameraOnRails, 1280, FRAMES);

    // Around the city, low along its edge and high over its corners.
    let rail = [
        (1050.0, 330.0, 0.0),
        (760.0, 420.0, 760.0),
        (0.0, 250.0, 980.0),
        (-800.0, 360.0, 700.0),
        (-1000.0, 560.0, 0.0),
        (-620.0, 420.0, -700.0),
        (0.0, 270.0, -1000.0),
        (780.0, 300.0, -780.0),
    ]
    .map(|(x, y, z)| (Vec3::new(x, y, z), Vec3::ZERO, Vec3::ZERO));
    let rail = add(
        &mut doc,
        None,
        "Rail",
        curve(SplineType::Cubic, true, &rail),
        Transform::default(),
    );

    let tower = add(&mut doc, None, "Tower", ObjectKind::Null, Transform::default());
    let shaft = add(
        &mut doc,
        Some(tower),
        "Shaft",
        ObjectKind::Cone {
            bottom_radius: 70.0,
            top_radius: 18.0,
            height: 460.0,
            rotation_segments: 48,
            height_segments: 1,
        },
        at(0.0, 230.0, 0.0),
    );
    let ball = add(
        &mut doc,
        Some(tower),
        "Ball",
        ObjectKind::Sphere {
            radius: 48.0,
            segments: 48,
        },
        at(0.0, 470.0, 0.0),
    );

    let heights = add(
        &mut doc,
        None,
        "Heights",
        ObjectKind::RandomEffector {
            effector: Effector {
                use_position: false,
                use_scale: true,
                scale: Vec3::new(0.25, 0.7, 0.25),
                ..Effector::random()
            },
            fields: FieldList::default(),
        },
        Transform::default(),
    );
    // No buildings where the tower stands.
    let square = Field::new(FieldKind::Shape(ShapeField {
        size: Vec3::splat(420.0),
        fade: 0.0,
        ..ShapeField::of(Shape::Cylinder)
    }));
    let clearing = add(
        &mut doc,
        None,
        "Clearing",
        ObjectKind::PlainEffector {
            effector: Effector {
                use_position: false,
                visibility: Visibility::Hide,
                ..Effector::plain()
            },
            fields: FieldList::inline(square),
        },
        Transform::default(),
    );
    let city = add(
        &mut doc,
        None,
        "City",
        ObjectKind::Cloner {
            cloner: Cloner {
                layout: Layout::Grid(GridArray {
                    count: [13, 1, 13],
                    size: Vec3::new(120.0, 0.0, 120.0),
                    ..GridArray::default()
                }),
                // The building keeps standing on the ground.
                reset_coordinates: false,
                ..Cloner::default()
            },
            object: None,
            effectors: vec![heights, clearing],
        },
        Transform::default(),
    );
    let building = add(&mut doc, Some(city), "Building", ObjectKind::Null, Transform::default());
    add(
        &mut doc,
        Some(building),
        "Block",
        ObjectKind::Cube {
            size: Vec3::new(74.0, 130.0, 74.0),
            segments: [1; 3],
        },
        at(0.0, 65.0, 0.0),
    );
    let ground = add(
        &mut doc,
        None,
        "Ground",
        ObjectKind::Plane {
            width: 400_000.0,
            depth: 400_000.0,
            width_segments: 1,
            depth_segments: 1,
        },
        Transform::default(),
    );

    let plaster = material(&mut doc, "Plaster", [0.78, 0.74, 0.68], 0.8);
    paint(&mut doc, city, plaster);
    let red = material(&mut doc, "Tower", [0.7, 0.09, 0.04], 0.45);
    paint(&mut doc, shaft, red);
    let gold = material_with(&mut doc, "Gold", [0.95, 0.68, 0.3], 0.15, |m| m.metallic = 1.0);
    paint(&mut doc, ball, gold);
    let sand = material(&mut doc, "Ground", [0.42, 0.36, 0.28], 0.95);
    paint(&mut doc, ground, sand);

    add(
        &mut doc,
        None,
        "Sky",
        ObjectKind::Sky(Sky {
            elevation: 32f32.to_radians(),
            azimuth: 130f32.to_radians(),
            intensity: 1.5,
            ..Sky::default()
        }),
        Transform::default(),
    );

    let aim = add(&mut doc, None, "Aim", ObjectKind::Null, at(0.0, 260.0, 0.0));
    let camera = camera(&mut doc, Vec3::new(1050.0, 330.0, 0.0), aim, 42.0, Lens::default());
    tag(
        &mut doc,
        camera,
        Tag::AlongPath(AlongPath {
            spline: Some(rail),
            tangential: false,
            ..AlongPath::default()
        }),
    );
    animate(
        &mut doc,
        camera,
        Param::PathPosition,
        Interpolation::Linear,
        &[(0.0, 0.0), (f64::from(FRAMES), 1.0)],
    );
    Opened {
        doc,
        camera,
        selected: rail,
    }
}

fn looping_grid() -> Opened {
    const FRAMES: i32 = 90;
    let mut doc = document(Example::LoopingGrid, 720, FRAMES);
    // Rings running outwards; one wave takes the whole loop (3 seconds).
    let formula = FormulaField::new("0.5 + 0.5 * sin(sqrt(x * x + z * z) / 75 - t * 2 * pi / 3)");
    let wave = add(
        &mut doc,
        None,
        "Wave",
        ObjectKind::Effector {
            effector: Effector {
                position: Vec3::new(0.0, 110.0, 0.0),
                use_color: true,
                color: [1.0, 0.42, 0.06],
                ..Effector::plain()
            },
            fields: FieldList::default(),
            effect: EffectorType::Formula(formula),
        },
        Transform::default(),
    );
    let grid = add(
        &mut doc,
        None,
        "Grid",
        ObjectKind::Cloner {
            cloner: Cloner {
                layout: Layout::Honeycomb(Honeycomb {
                    columns: 25,
                    rows: 29,
                    width: 1500.0,
                    height: 1455.0,
                    ..Honeycomb::default()
                }),
                reset_coordinates: false,
                ..Cloner::default()
            },
            object: None,
            effectors: vec![wave],
        },
        Transform::default(),
    );
    let cell = add(
        &mut doc,
        Some(grid),
        "Cell",
        ObjectKind::Cylinder {
            radius: 33.0,
            height: 240.0,
            rotation_segments: 6,
            height_segments: 1,
        },
        at(0.0, -120.0, 0.0),
    );
    tint(&mut doc, cell, [0.03, 0.05, 0.16]);

    let aim = add(&mut doc, None, "Aim", ObjectKind::Null, at(0.0, 20.0, 0.0));
    let camera = camera(&mut doc, Vec3::new(0.0, 1250.0, 1050.0), aim, 26.0, Lens::default());
    softbox(
        &mut doc,
        "Key Light",
        Vec3::new(-900.0, 900.0, -500.0),
        aim,
        [500.0, 500.0],
        5.5,
        [1.0, 0.95, 0.9],
    );
    surroundings(&mut doc, 0.6);
    Opened {
        doc,
        camera,
        selected: wave,
    }
}

fn wall_of_blocks() -> Opened {
    const BLOCK: f32 = 40.0;
    let mut doc = document(Example::WallOfBlocks, 1280, 120);
    let colours = add(
        &mut doc,
        None,
        "Colours",
        ObjectKind::RandomEffector {
            effector: Effector {
                strength: 0.65,
                use_position: false,
                use_color: true,
                ..Effector::random()
            },
            fields: FieldList::default(),
        },
        Transform::default(),
    );
    let step = BLOCK + 0.2;
    let wall = add(
        &mut doc,
        None,
        "Wall",
        ObjectKind::Cloner {
            cloner: Cloner {
                layout: Layout::Grid(GridArray {
                    count: [12, 8, 1],
                    size: Vec3::new(step, step, 0.0),
                    ..GridArray::default()
                }),
                ..Cloner::default()
            },
            object: None,
            effectors: vec![colours],
        },
        at(0.0, step * 4.0, 0.0),
    );
    let block = add(
        &mut doc,
        Some(wall),
        "Block",
        ObjectKind::Cube {
            size: Vec3::splat(BLOCK),
            segments: [1; 3],
        },
        Transform::default(),
    );
    tint(&mut doc, block, [0.8, 0.8, 0.8]);
    tag(
        &mut doc,
        wall,
        Tag::Dynamics(Body {
            bounce: 0.1,
            friction: 0.5,
            ..Body::rigid()
        }),
    );
    let ball = add(
        &mut doc,
        None,
        "Ball",
        ObjectKind::Sphere {
            radius: 48.0,
            segments: 64,
        },
        at(-60.0, 130.0, 900.0),
    );
    tag(
        &mut doc,
        ball,
        Tag::Dynamics(Body {
            bounce: 0.2,
            mass_mode: MassMode::CustomMass,
            mass: 4.0,
            initial_velocity: Vec3::new(60.0, 260.0, -1300.0),
            ..Body::rigid()
        }),
    );
    let floor = add(
        &mut doc,
        None,
        "Floor",
        ObjectKind::Plane {
            width: 12_000.0,
            depth: 12_000.0,
            width_segments: 1,
            depth_segments: 1,
        },
        Transform::default(),
    );
    tag(
        &mut doc,
        floor,
        Tag::Dynamics(Body {
            friction: 0.6,
            ..Body::collider()
        }),
    );

    let steel = material_with(&mut doc, "Steel", [0.9, 0.9, 0.92], 0.12, |m| m.metallic = 1.0);
    paint(&mut doc, ball, steel);
    let paper = material(&mut doc, "Floor", [0.72, 0.72, 0.74], 0.85);
    paint(&mut doc, floor, paper);

    let aim = add(&mut doc, None, "Aim", ObjectKind::Null, at(0.0, 110.0, 0.0));
    let camera = camera(&mut doc, Vec3::new(620.0, 300.0, 900.0), aim, 29.0, Lens::default());
    softbox(
        &mut doc,
        "Key Light",
        Vec3::new(-500.0, 900.0, 600.0),
        aim,
        [350.0, 350.0],
        4.0,
        [1.0, 0.96, 0.9],
    );
    surroundings(&mut doc, 0.9);
    Opened {
        doc,
        camera,
        selected: ball,
    }
}
