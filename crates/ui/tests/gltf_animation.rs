//! glTF animation (`docs/reference/interchange-gltf.md` ▸ Animation): whatever
//! moves an object — its keys, a tag, the simulation, a Cloner — is in an
//! exported file, frame for frame as the viewport shows it.

#![allow(clippy::unwrap_used, reason = "test code")]

use std::{collections::HashMap, f32::consts::TAU};

use glam::{Mat4, Vec3};
use grid4d_eval::{EvaluatedScene, Overrides, Pictures};
use grid4d_io::Objects;
use grid4d_scene::{
    AlongPath, Axis, Body, Constraint, ConstraintTarget, Curve, Document, Ik, Interpolation, Key, Node, NodeId,
    ObjectKind, ObjectKindTag, ObjectParam, Param, Tag, Track,
};
use grid4d_sim::{Replay, Simulation};
use grid4d_ui::file::exportable_with;

fn track(param: Param, interpolation: Interpolation, keys: &[(f64, f32)]) -> Track {
    Track {
        param,
        curve: Curve::from_keys(keys.iter().map(|&(frame, value)| Key {
            interpolation,
            ..Key::new(frame, value)
        })),
    }
}

/// A dolly carrying a camera that looks at a ball going round a circle, a box
/// falling, a Cloner whose clones fall, an Instance of a spinning group, and
/// an arm that reaches for the ball, holding a cup until it lets it go.
fn scene() -> Document {
    use Interpolation::{Linear, Spline};
    let mut doc = Document::new("moving");
    doc.time.set_range(0, 60);
    let node = |name: &str, tag: ObjectKindTag, at: Vec3| {
        let mut node = Node::new(name, tag.default_kind());
        node.data.transform.position = at;
        node
    };
    let rail = doc
        .scene
        .insert(node("Rail", ObjectKindTag::Circle, Vec3::new(0.0, 100.0, 0.0)));
    let mut ball = node("Ball", ObjectKindTag::Sphere, Vec3::ZERO);
    ball.data.tags.push(Tag::AlongPath(AlongPath {
        spline: Some(rail),
        ..AlongPath::default()
    }));
    ball.data.tracks = vec![track(Param::PathPosition, Linear, &[(0.0, 0.0), (60.0, 1.0)])];
    let ball = doc.scene.insert(ball);

    let mut dolly = node("Dolly", ObjectKindTag::Null, Vec3::new(0.0, 200.0, 800.0));
    dolly.data.tracks = vec![
        track(
            Param::Position(Axis::X),
            Spline,
            &[(0.0, -300.0), (25.0, 100.0), (60.0, 400.0)],
        ),
        track(Param::Rotation(Axis::X), Spline, &[(0.0, 0.0), (60.0, 1.2)]),
    ];
    let dolly = doc.scene.insert(dolly);
    let mut camera = node("Eye", ObjectKindTag::Camera, Vec3::new(0.0, 50.0, 0.0));
    camera.data.tags.push(Tag::Target(grid4d_scene::Target {
        target: Some(ball),
        ..grid4d_scene::Target::default()
    }));
    doc.scene.insert_child(dolly, camera).unwrap();

    let mut floor = node("Floor", ObjectKindTag::Plane, Vec3::ZERO);
    floor.data.tags.push(Tag::Dynamics(Body::collider()));
    doc.scene.insert(floor);
    let mut falling = node("Box", ObjectKindTag::Cube, Vec3::new(20.0, 400.0, 0.0));
    falling.data.transform.rotation = Vec3::new(0.3, 0.4, 0.5);
    falling.data.tags.push(Tag::Dynamics(Body::rigid()));
    doc.scene.insert(falling);

    let mut cloner = node("Cloner", ObjectKindTag::Cloner, Vec3::new(500.0, 300.0, 0.0));
    cloner.data.tags.push(Tag::Dynamics(Body::rigid()));
    let cloner = doc.scene.insert(cloner);
    doc.scene
        .insert_child(cloner, node("Piece", ObjectKindTag::Cube, Vec3::ZERO))
        .unwrap();

    let group = doc
        .scene
        .insert(node("Group", ObjectKindTag::Null, Vec3::new(-600.0, 0.0, 0.0)));
    let mut spinner = node("Spinner", ObjectKindTag::Cone, Vec3::new(0.0, 100.0, 0.0));
    spinner.data.tracks = vec![track(
        Param::Rotation(Axis::Z),
        Linear,
        &[(0.0, 0.0), (60.0, 2.0 * TAU)],
    )];
    spinner
        .data
        .tracks
        .push(track(Param::Scale(Axis::Y), Linear, &[(10.0, 1.0), (50.0, 1.5)]));
    doc.scene.insert_child(group, spinner).unwrap();
    let mut again = Node::new("Again", ObjectKind::Instance { reference: Some(group) });
    again.data.transform.position = Vec3::new(-600.0, 0.0, -500.0);
    doc.scene.insert(again);

    let mut above: Option<NodeId> = None;
    let mut arm = Vec::new();
    for (name, at) in [
        ("Shoulder", Vec3::new(300.0, 80.0, 150.0)),
        ("Elbow", Vec3::new(-120.0, 30.0, 0.0)),
        ("Hand", Vec3::new(-110.0, -20.0, 10.0)),
        ("Finger", Vec3::new(-20.0, 0.0, 0.0)),
    ] {
        let joint = node(name, ObjectKindTag::Joint, at);
        above = Some(match above {
            Some(above) => doc.scene.insert_child(above, joint).unwrap(),
            None => doc.scene.insert(joint),
        });
        arm.extend(above);
    }
    let data = &mut doc.scene.get_mut(arm[0]).unwrap().data;
    data.tags.push(Tag::Ik(Ik {
        end: Some(arm[2]),
        goal: Some(ball),
        ..Ik::default()
    }));
    data.tracks = vec![track(Param::IkStrength, Linear, &[(20.0, 1.0), (40.0, 0.25)])];
    let mut cup = node("Cup", ObjectKindTag::Cylinder, Vec3::new(400.0, 50.0, 200.0));
    cup.data.tags.push(Tag::Constraint(Constraint {
        targets: vec![ConstraintTarget::new(0, Some(arm[2]))],
        ..Constraint::default()
    }));
    cup.data.tracks = vec![track(Param::ConstraintStrength(0), Linear, &[(30.0, 1.0), (45.0, 0.0)])];
    doc.scene.insert(cup);
    doc
}

fn replay(doc: &Document) -> Replay {
    Replay::new(doc.clone(), Simulation::of(doc).cache().clone())
}

/// Where everything is at `frame`, by name (clones as an export names them).
fn worlds(doc: &Document, replay: &mut Replay, frame: i32) -> HashMap<String, Mat4> {
    let mut evaluated = EvaluatedScene::new();
    let mut simulated = Overrides::default();
    replay.overrides(frame, &mut simulated);
    evaluated.set_overrides(&simulated);
    evaluated.set_fps(doc.time.fps());
    evaluated.set_frame(f64::from(frame));
    evaluated.update(&doc.scene);
    let name = |id: NodeId| doc.scene.get(id).unwrap().data.name.clone();
    evaluated
        .nodes()
        .iter()
        .map(|n| (name(n.id), n.world))
        .chain(
            evaluated
                .instances()
                .iter()
                .map(|c| (format!("{}.{}", name(c.source), c.index), c.world)),
        )
        .collect()
}

fn export(doc: &Document) -> Objects {
    exportable_with(doc, Some(replay(doc)), &Pictures::default(), true)
}

#[test]
fn an_exported_file_moves_as_the_viewport_does() {
    let mut doc = scene();
    doc.time.set_frame(17);
    let folder = std::env::temp_dir().join(format!("grid4d-gltf-animation-{}", std::process::id()));
    std::fs::create_dir_all(&folder).unwrap();
    let path = folder.join("moving.glb");
    let objects = export(&doc);
    grid4d_io::export(&objects, &path).unwrap();
    let back = grid4d_io::import(&path, None).unwrap().into_document("back");
    let _ = std::fs::remove_dir_all(&folder);
    assert_eq!((back.time.fps(), back.time.end()), (30, 60));

    let (mut there, mut here) = (replay(&doc), replay(&back));
    let mut compared = 0;
    for frame in 0..=60 {
        let expected = worlds(&doc, &mut there, frame);
        let got = worlds(&back, &mut here, frame);
        for (name, world) in &got {
            let wanted = &expected[name];
            // Points a metre out, so turns count too.
            for p in [Vec3::ZERO, Vec3::X * 100.0, Vec3::Y * 100.0, Vec3::Z * 100.0] {
                let (a, b) = (world.transform_point3(p), wanted.transform_point3(p));
                assert!(a.abs_diff_eq(b, 0.35), "{name} at frame {frame}: {a}, not {b}");
            }
            compared += 1;
        }
    }
    let names: Vec<&str> = back.scene.iter().map(|(_, n)| n.data.name.as_str()).collect();
    for name in [
        "Ball",
        "Eye",
        "Box",
        "Piece.0",
        "Piece.2",
        "Spinner.0",
        "Shoulder",
        "Elbow",
        "Cup",
    ] {
        assert!(names.contains(&name), "{name} in {names:?}");
        let data = &back.scene.iter().find(|(_, n)| n.data.name == name).unwrap().1.data;
        assert!(!data.tracks.is_empty(), "{name} moves");
    }
    assert!(compared > 61 * 10);

    // The objects themselves stand as at the current frame.
    let still = objects.nodes.iter().find(|n| n.data.name == "Dolly").unwrap();
    assert_eq!(
        still.data.transform,
        doc.scene
            .iter()
            .find(|(_, n)| n.data.name == "Dolly")
            .unwrap()
            .1
            .data
            .transform_at(17.0)
    );

    // A camera's lens too.
    let eye = doc.scene.iter().find(|(_, n)| n.data.name == "Eye").unwrap().0;
    doc.scene.get_mut(eye).unwrap().data.tracks = vec![track(
        Param::Object(ObjectParam::FieldOfView),
        Interpolation::Linear,
        &[(0.0, 30.0), (60.0, 90.0)],
    )];
    let zoomed = export(&doc);
    let eye = zoomed.nodes.iter().find(|n| n.data.name == "Eye").unwrap();
    assert!(matches!(eye.data.kind, ObjectKind::Camera { fov_y_deg, .. } if (fov_y_deg - 47.0).abs() < 1e-3));

    // Without movement (an OBJ), nothing is said about it.
    let flat = exportable_with(&doc, Some(replay(&doc)), &Pictures::default(), false);
    assert!(flat.time.is_none() && flat.samples.is_empty());
}

#[test]
fn a_layer_that_does_not_animate_holds_its_objects() {
    let mut doc = scene();
    let mut layers = grid4d_scene::Layers::default();
    let mut layer = grid4d_scene::Layer::new("Held", [1.0; 3]);
    layer.switches.animation = false;
    let held = layers.insert(layer);
    *doc.scene.layers_mut() = layers;
    let dolly = doc.scene.iter().find(|(_, n)| n.data.name == "Dolly").unwrap().0;
    doc.scene.get_mut(dolly).unwrap().data.layer = Some(held);
    let objects = export(&doc);
    let entry = objects.nodes.iter().find(|n| n.data.name == "Dolly").unwrap();
    assert!(entry.data.tracks.is_empty());
    assert_eq!(entry.data.transform, doc.scene.get(dolly).unwrap().data.transform);
}

/// Writes the scene and where its objects are at every fifth frame, to check
/// with other programs: `GRID4D_GLTF=<folder> cargo test … -- --ignored`.
#[test]
#[ignore = "writes files for other programs"]
fn write_a_file_for_other_programs() {
    let Ok(folder) = std::env::var("GRID4D_GLTF") else {
        return;
    };
    let doc = scene();
    let objects = export(&doc);
    let folder = std::path::Path::new(&folder);
    grid4d_io::export(&objects, &folder.join("moving.glb")).unwrap();
    let mut simulation = replay(&doc);
    let frames: Vec<serde_json::Value> = (0..=60)
        .step_by(5)
        .map(|frame| {
            let places: serde_json::Map<String, serde_json::Value> = worlds(&doc, &mut simulation, frame)
                .into_iter()
                .map(|(name, world)| (name, serde_json::json!(world.to_cols_array())))
                .collect();
            serde_json::json!({ "frame": frame, "worlds": places })
        })
        .collect();
    std::fs::write(folder.join("moving.json"), serde_json::to_vec(&frames).unwrap()).unwrap();
}
