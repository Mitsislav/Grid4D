//! Phase 18's acceptance, as one run through the editor (see
//! `docs/IMPLEMENTATION_PLAN.md`, Phase 18 ▸ Acceptance), at a small size so
//! it runs as a test. A logo reveal without keys on the clones:
//! - a title of Text Clones whose letters a Plain effector with a Linear
//!   field lifts one after another, a Delay effector springing after them;
//! - a ring of spheres along a spline, kept apart by Spacing, waved by a
//!   Formula effector;
//! - a slab fractured into Voronoi pieces a Sphere field pushes out, with a
//!   Rigid Body tag, and Trails of the pieces;
//! - a Bend acting only where a Noise field's Vertex Map lets it;
//! - a Matrix grid a second Cloner fills with cubes.
//!
//! The history gives the same frames scrubbed as played; every step undoes
//! and redoes; it is saved in the current format and opens the same; it renders; and
//! every 1.x file opens.

#![allow(clippy::unwrap_used, reason = "test code")]

use std::{
    path::{Path, PathBuf},
    sync::Arc,
    time::{Duration, Instant},
};

use glam::Vec3;
use grid4d_geom::{
    cloner::{AlongSpline, Cloner, Distribution, GridArray, Layout, Spread, Surface},
    effector::{Effector, Spacing},
    field::{Blend, Field, FieldKind, FieldLayer, FormulaField, LayerSource, Shape},
    follow::{Follow, FollowMode},
};
use grid4d_render::OrbitCamera;
use grid4d_scene::{
    Document, EffectorType, FieldList, Fracture, FractureMode, MapSource, Node, NodeData, NodeId, ObjectKind,
    ObjectKindTag, SceneEdit, Tag, TextClones, Trails, Transform, VertexMap,
};
use grid4d_ui::{EditorCommand, EditorState, ViewportPanel};

const FIXTURES: &str = concat!(env!("CARGO_MANIFEST_DIR"), "/../io/tests/fixtures");

fn folder() -> PathBuf {
    let dir = std::env::temp_dir().join(format!("grid4d-acceptance-18-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(&dir).unwrap();
    dir
}

struct Editor {
    doc: Document,
    editor: EditorState,
    viewport: ViewportPanel,
}

impl Editor {
    fn new(doc: Document) -> Self {
        Self {
            doc,
            editor: EditorState::default(),
            viewport: ViewportPanel::new(None),
        }
    }

    fn run(&mut self, commands: impl IntoIterator<Item = EditorCommand>) {
        for command in commands {
            self.editor.commands.push(command);
            grid4d_ui::commands::apply_pending(&mut self.doc, &mut self.editor, &mut self.viewport);
        }
    }

    /// Adds `data` under `parent` (one undo step) and returns its id.
    fn insert(&mut self, parent: Option<NodeId>, data: NodeData) -> NodeId {
        let name = data.name.clone();
        self.run([EditorCommand::Edit {
            edit: SceneEdit::Insert {
                parent,
                index: usize::MAX,
                data,
            },
            label: "Create Object",
        }]);
        self.doc
            .scene
            .iter()
            .find(|(_, n)| n.data.name == name)
            .unwrap_or_else(|| panic!("{name}"))
            .0
    }

    /// Runs frames until no render runs.
    fn wait(&mut self) {
        let deadline = Instant::now() + Duration::from_secs(300);
        self.run([]);
        grid4d_ui::commands::apply_pending(&mut self.doc, &mut self.editor, &mut self.viewport);
        while self.editor.renders.running_number().is_some() {
            assert!(Instant::now() < deadline, "the render did not end");
            std::thread::sleep(Duration::from_millis(5));
            grid4d_ui::commands::apply_pending(&mut self.doc, &mut self.editor, &mut self.viewport);
        }
        grid4d_ui::commands::apply_pending(&mut self.doc, &mut self.editor, &mut self.viewport);
    }
}

fn node(name: &str, kind: ObjectKind, position: Vec3) -> NodeData {
    Node::new(name, kind).with_position(position).data
}

fn layer(source: LayerSource<NodeId>) -> grid4d_scene::FieldLayer {
    FieldLayer::new(source, Blend::Normal)
}

/// The clones of `owner` at `frame`, evaluated with the history stepped
/// from the start (positions, by clone number).
fn clones_at(doc: &Document, history: &Arc<grid4d_eval::History>, owner: NodeId, frame: i32) -> Vec<Vec3> {
    let mut eval = grid4d_eval::EvaluatedScene::new();
    eval.set_fps(doc.time.fps());
    eval.set_history(Some(Arc::clone(history)));
    eval.set_frame(f64::from(frame));
    eval.update(&doc.scene);
    eval.instances()
        .iter()
        .filter(|c| c.owner == owner)
        .map(|c| c.world.w_axis.truncate())
        .collect()
}

#[test]
#[expect(clippy::too_many_lines, reason = "one walk through the whole phase")]
fn phase_18_a_logo_reveal_made_saved_scrubbed_and_rendered() {
    let dir = folder();

    // Every 1.x file opens (1.3 falloffs become field lists).
    let mut old = Editor::new(Document::new("Start"));
    for file in [
        "full_v6.g4d",
        "full_v5.g4d",
        "full_v4.g4d",
        "full_v3.g4d",
        "demo_v2.g4d",
        "demo_v1.oc4d",
    ] {
        old.run([EditorCommand::OpenFile(Path::new(FIXTURES).join(file))]);
        assert!(old.editor.file.alert.is_none(), "{file}: {:?}", old.editor.file.alert);
    }

    let mut e = Editor::new(Document::new("Reveal"));
    let start = grid4d_io::to_bytes(&e.doc).unwrap();

    // 1. The title: Text Clones lifted letter by letter by a Plain effector
    // with a Linear field, a Delay effector springing after it.
    let mut sweep = Field::shape(Shape::Linear);
    if let FieldKind::Shape(shape) = &mut sweep.kind {
        shape.size = Vec3::new(400.0, 400.0, 400.0);
    }
    let lift = e.insert(
        None,
        node(
            "Lift",
            ObjectKind::PlainEffector {
                effector: Effector::plain(),
                fields: FieldList {
                    layers: vec![layer(LayerSource::Inline(sweep))],
                },
            },
            Vec3::ZERO,
        ),
    );
    let delay = e.insert(
        None,
        node(
            "Spring",
            ObjectKind::new_effector(EffectorType::Delay(Follow {
                mode: FollowMode::Spring,
                ..Follow::default()
            })),
            Vec3::ZERO,
        ),
    );
    let mut title = TextClones::default();
    title.text.text = "GRID".into();
    let text = e.insert(
        None,
        node(
            "Title",
            ObjectKind::TextClones {
                clones: title,
                effectors: vec![lift, delay],
            },
            Vec3::new(0.0, 200.0, 0.0),
        ),
    );

    // 2. A ring of spheres along a circle, kept apart, waved by a formula.
    let circle = e.insert(None, node("Ring", ObjectKindTag::Circle.default_kind(), Vec3::ZERO));
    let spacing = e.insert(
        None,
        node(
            "Apart",
            ObjectKind::new_effector(EffectorType::Spacing(Spacing {
                radius: 20.0,
                ..Spacing::default()
            })),
            Vec3::ZERO,
        ),
    );
    let wave = e.insert(
        None,
        node(
            "Wave",
            ObjectKind::new_effector(EffectorType::Formula(FormulaField::new("0.5 + 0.5 * sin(u * 6.28)"))),
            Vec3::ZERO,
        ),
    );
    let ring = e.insert(
        None,
        node(
            "Spheres",
            ObjectKind::Cloner {
                cloner: Cloner {
                    layout: Layout::AlongSpline(AlongSpline {
                        spread: Spread::Even,
                        count: 24,
                        ..AlongSpline::default()
                    }),
                    ..Cloner::default()
                },
                object: Some(circle),
                effectors: vec![wave, spacing],
            },
            Vec3::ZERO,
        ),
    );
    e.insert(
        Some(ring),
        node("Ball", ObjectKindTag::Sphere.default_kind(), Vec3::ZERO),
    );

    // 3. A slab fractured into cells a Sphere field pushes out, as bodies;
    // Trails of its pieces.
    let push = e.insert(
        None,
        node(
            "Push",
            ObjectKind::PlainEffector {
                effector: Effector::plain(),
                fields: FieldList {
                    layers: vec![layer(LayerSource::Inline(Field::shape(Shape::Sphere)))],
                },
            },
            Vec3::new(600.0, 0.0, 0.0),
        ),
    );
    let mut fracture = node(
        "Shatter",
        ObjectKind::Fracture {
            fracture: Fracture {
                mode: FractureMode::Cells,
                count: 12,
                ..Fracture::default()
            },
            source: None,
            inner: None,
            effectors: vec![push],
        },
        Vec3::new(600.0, 0.0, 0.0),
    );
    fracture.tags.push(Tag::Dynamics(grid4d_scene::Body::rigid()));
    let fracture = e.insert(None, fracture);
    let mut slab = node("Slab", ObjectKindTag::Cube.default_kind(), Vec3::ZERO);
    if let ObjectKind::Cube { size, .. } = &mut slab.kind {
        *size = Vec3::new(300.0, 40.0, 200.0);
    }
    e.insert(Some(fracture), slab);
    let trails = e.insert(
        None,
        node(
            "Streaks",
            ObjectKind::Trails(Trails {
                objects: vec![fracture],
                frames: 10,
                ..Trails::default()
            }),
            Vec3::ZERO,
        ),
    );

    // 4. A Bend acting only where a Noise field's Vertex Map lets it.
    let mut sheet = node(
        "Sheet",
        ObjectKind::polygon(grid4d_scene::MeshHandle::new(grid4d_geom::primitives::plane(
            300.0, 300.0, 12, 12,
        ))),
        Vec3::new(-600.0, 0.0, 0.0),
    );
    sheet.tags.push(Tag::VertexMap(VertexMap {
        name: "Noise".into(),
        source: MapSource::Fields(FieldList {
            layers: vec![layer(LayerSource::Inline(Field::new(FieldKind::Noise(
                grid4d_geom::field::NoiseField::default(),
            ))))],
        }),
    }));
    let sheet = e.insert(None, sheet);
    // Turned to lie in the sheet's plane, bending it half a turn.
    let mut bend = node(
        "Bend",
        ObjectKind::Bend(grid4d_geom::deform::Bend {
            strength: std::f32::consts::PI,
            size: Vec3::new(300.0, 300.0, 300.0),
            ..grid4d_geom::deform::Bend::default()
        }),
        Vec3::ZERO,
    );
    bend.transform.rotation.y = std::f32::consts::FRAC_PI_2;
    bend.fields = FieldList {
        layers: vec![layer(LayerSource::Map("Noise".into()))],
    };
    e.insert(Some(sheet), bend);

    // 5. A Matrix grid a second Cloner fills with cubes.
    let matrix = e.insert(
        None,
        node(
            "Grid",
            ObjectKind::Matrix {
                cloner: Cloner {
                    layout: Layout::Grid(GridArray {
                        count: [4, 1, 4],
                        size: Vec3::splat(80.0),
                        ..GridArray::default()
                    }),
                    ..Cloner::default()
                },
                object: None,
                effectors: vec![wave],
                show: grid4d_scene::MatrixShow::Axes,
                size: 10.0,
            },
            Vec3::new(0.0, 0.0, 600.0),
        ),
    );
    let filler = e.insert(
        None,
        node(
            "Filler",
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
            Vec3::ZERO,
        ),
    );
    e.insert(
        Some(filler),
        node("Box", ObjectKindTag::Cube.default_kind(), Vec3::ZERO),
    );

    // What it shows: four letters, 24 spheres, pieces, a trail, 16 cubes.
    let history = {
        let mut history = Arc::new(grid4d_eval::History::new(e.doc.time.start()));
        let mut stepper = grid4d_eval::EvaluatedScene::new();
        stepper.set_fps(e.doc.time.fps());
        grid4d_eval::History::step_to(&mut history, 40, &e.doc.scene, &mut stepper);
        history
    };
    assert_eq!(clones_at(&e.doc, &history, text, 0).len(), 4, "a clone per letter");
    assert_eq!(clones_at(&e.doc, &history, ring, 0).len(), 24);
    let pieces = clones_at(&e.doc, &history, fracture, 0).len();
    assert!(pieces >= 10, "{pieces} cell parts");
    assert_eq!(
        clones_at(&e.doc, &history, filler, 0).len(),
        16,
        "a cube on each Matrix place"
    );
    let mut evaluated = grid4d_eval::EvaluatedScene::new();
    evaluated.set_history(Some(Arc::clone(&history)));
    evaluated.set_frame(20.0);
    evaluated.update(&e.doc.scene);
    let streaks = evaluated.nodes().iter().find(|n| n.id == trails).unwrap();
    assert!(streaks.drawable.is_some(), "the pieces' trails");
    let bent = evaluated.deformed(sheet).unwrap();
    let flat = grid4d_geom::primitives::plane(300.0, 300.0, 12, 12);
    let moved = bent
        .mesh()
        .points()
        .iter()
        .zip(flat.points())
        .filter(|(a, b)| a.distance(**b) > 1e-2)
        .count();
    assert!(
        moved > 0 && moved < flat.point_count(),
        "bent only where the map lets it: {moved}"
    );

    // 6. Scrubbing gives the frames playing gives: frame 30 after 40 equals
    // frame 30 stepped straight to.
    let played = clones_at(&e.doc, &history, text, 30);
    let mut fresh = Arc::new(grid4d_eval::History::new(e.doc.time.start()));
    let mut stepper = grid4d_eval::EvaluatedScene::new();
    stepper.set_fps(e.doc.time.fps());
    grid4d_eval::History::step_to(&mut fresh, 30, &e.doc.scene, &mut stepper);
    assert_eq!(clones_at(&e.doc, &fresh, text, 30), played);

    // 7. Every step undoes and redoes.
    let end = grid4d_io::to_bytes(&e.doc).unwrap();
    let mut steps = 0;
    while e.editor.history.can_undo() {
        e.run([EditorCommand::Undo]);
        steps += 1;
    }
    assert!(steps >= 15, "{steps} steps");
    assert_eq!(grid4d_io::to_bytes(&e.doc).unwrap(), start, "undone to the start");
    while e.editor.history.can_redo() {
        e.run([EditorCommand::Redo]);
    }
    assert_eq!(grid4d_io::to_bytes(&e.doc).unwrap(), end, "redone to the end");

    // 8. Saved in the current format, it opens the same.
    let path = dir.join("reveal.g4d");
    grid4d_io::save(&e.doc, &path).unwrap();
    let again = grid4d_io::load(&path).unwrap();
    assert_eq!(grid4d_io::to_bytes(&again).unwrap(), end);
    const { assert!(grid4d_io::FORMAT_VERSION >= 7) };

    // 9. It renders at frame 10 (the history stepped by the render itself).
    let look = glam::camera::rh::view::look_at_mat4(Vec3::new(0.0, 900.0, -1800.0), Vec3::ZERO, Vec3::Y);
    let camera = e.insert(
        None,
        Node::new(
            "Camera",
            ObjectKind::Camera {
                fov_y_deg: 50.0,
                lens: grid4d_scene::Lens::default(),
            },
        )
        .with_transform(Transform::from_matrix(&look.inverse()))
        .data,
    );
    e.doc.time.set_frame(10);
    (
        e.doc.render.width,
        e.doc.render.height,
        e.doc.render.samples,
        e.doc.render.save,
    ) = (48, 27, 2, false);
    e.doc.render.adaptive = false;
    let replay = e.editor.simulation.replay(&e.doc);
    let number = e.editor.renders.start(
        &e.doc,
        Default::default(),
        &OrbitCamera::default(),
        Some(camera),
        None,
        replay,
    );
    e.wait();
    let picture = e.editor.renders.picture(number).unwrap();
    assert_eq!(picture.state, grid4d_ui::rendering::RenderState::Finished);
    let (first, rest) = picture.rgb.split_at(3);
    assert!(rest.chunks(3).any(|p| p != first), "something is in the picture");
}
