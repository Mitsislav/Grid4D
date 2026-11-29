//! The motion-graphics budget (Phase 18, risk R10): what today's clones and
//! deformers cost, measured before fields exist, so the field lists of steps
//! 18.2 – 18.3 have numbers to keep (see `docs/performance.md` ▸ *Motion
//! graphics*).
//!
//! ```text
//! cargo run --release -p grid4d-eval --example motion_budget
//! ```
//!
//! Each line is the median of several frames, each a new frame of playback
//! (`set_frame` + `update`, what the viewport's Evaluation part does):
//!
//! * **10 000 clones** — a moving Cloner's grid of 25 × 16 × 25 cubes, with
//!   no effector, then under one, two and three effectors (Plain, Random,
//!   Plain, each with a Sphere falloff and moving, so every clone changes
//!   every frame);
//! * **what a field list adds per clone** — the floor under 18.2's sampling:
//!   10 000 points through four layers by hand (a sphere, a box, a linear
//!   ramp and a value noise, each blended), no allocation;
//! * **a deformer on 100 000 points** — a Bend on an editable sphere of
//!   about 100 000 points, the Bend moving every frame;
//! * **what a field adds to it** — the floor under 18.3's weighting: the
//!   100 000 points' sphere-field values and the mix of the deformed and
//!   undeformed points, by hand.

use std::{
    error::Error,
    hint::black_box,
    time::{Duration, Instant},
};

use glam::{Vec3, Vec3A};
use grid4d_eval::EvaluatedScene;
use grid4d_geom::{
    cloner::{Cloner, GridArray, Layout},
    deform::Bend,
    effector::{Effector, Falloff, FalloffShape},
    primitives,
};
use grid4d_scene::{Axis, Components, Curve, Document, Key, MeshHandle, Node, NodeId, ObjectKind, Param, Track};

/// Times `run` `count` times and returns the median.
fn median(count: usize, mut run: impl FnMut()) -> Duration {
    let mut times: Vec<Duration> = (0..count)
        .map(|_| {
            let start = Instant::now();
            run();
            start.elapsed()
        })
        .collect();
    times.sort();
    times.get(count / 2).copied().unwrap_or_default()
}

fn ms(duration: Duration) -> String {
    format!("{:8.2} ms", duration.as_secs_f64() * 1000.0)
}

/// A track moving an object up 300 cm over frames 0 – 90.
fn rising() -> Track {
    Track {
        param: Param::Position(Axis::Y),
        curve: Curve::from_keys([Key::new(0.0, 0.0), Key::new(90.0, 300.0)]),
    }
}

/// Plays `frames` frames of `doc` and returns the median evaluation.
fn playback(doc: &Document, frames: usize) -> Duration {
    let mut evaluated = EvaluatedScene::new();
    evaluated.update(&doc.scene);
    let mut frame = 0.0;
    median(frames, || {
        frame += 1.0;
        evaluated.set_frame(frame);
        black_box(evaluated.update(&doc.scene));
        black_box(evaluated.instances().len());
    })
}

/// A Cloner of 10 000 cubes under the first `effectors` of Plain, Random and
/// Plain, each with a moving Sphere falloff.
fn clones(effectors: usize) -> Result<(usize, Duration), Box<dyn Error>> {
    let mut doc = Document::new("clones");
    let mut ids: Vec<NodeId> = Vec::new();
    for k in 0..effectors {
        let mut effector = if k == 1 { Effector::random() } else { Effector::plain() };
        effector.falloff = Falloff {
            shape: FalloffShape::Sphere,
            size: Vec3::splat(800.0),
            soft: 0.8,
        };
        effector.use_rotation = k == 2;
        effector.rotation = Vec3::new(0.5, 0.0, 0.0);
        let kind = if k == 1 {
            ObjectKind::RandomEffector(effector)
        } else {
            ObjectKind::PlainEffector(effector)
        };
        let mut node = Node::new("Effector", kind);
        node.data.tracks.push(rising());
        ids.push(doc.scene.insert(node));
    }
    let mut kind = ObjectKind::cloner(Cloner {
        layout: Layout::Grid(GridArray {
            count: [25, 16, 25],
            size: Vec3::new(2000.0, 1200.0, 2000.0),
            ..GridArray::default()
        }),
        ..Cloner::default()
    });
    if let ObjectKind::Cloner { effectors, .. } = &mut kind {
        *effectors = ids;
    }
    // The Cloner moves too, so even without effectors every frame builds
    // the clones again.
    let mut cloner = Node::new("Cloner", kind);
    cloner.data.tracks.push(rising());
    let cloner = doc.scene.insert(cloner);
    let cube = ObjectKind::Cube {
        size: Vec3::splat(30.0),
        segments: [1, 1, 1],
    };
    doc.scene
        .insert_child(cloner, Node::new("Cube", cube))
        .map_err(|err| format!("{err:?}"))?;
    let mut evaluated = EvaluatedScene::new();
    evaluated.update(&doc.scene);
    let count = evaluated.instances().len();
    Ok((count, playback(&doc, 61)))
}

/// A value in 0 – 1 that falls from 1 at the centre to 0 at `radius`.
fn sphere(p: Vec3A, centre: Vec3A, radius: f32) -> f32 {
    let t = (1.0 - p.distance(centre) / radius).clamp(0.0, 1.0);
    t * t * (3.0 - 2.0 * t)
}

/// A cheap value noise in 0 – 1 (hashed lattice, trilinear), standing in for
/// the noise layer.
fn noise(p: Vec3A) -> f32 {
    let hash = |x: i32, y: i32, z: i32| {
        let mut h = x.wrapping_mul(374_761_393) ^ y.wrapping_mul(668_265_263) ^ z.wrapping_mul(2_147_483_647);
        h = (h ^ (h >> 13)).wrapping_mul(1_274_126_177);
        f32::from(u16::try_from(h & 0xFFFF).unwrap_or(0)) / 65_535.0
    };
    let cell = p.floor();
    let f = p - cell;
    let (x, y, z) = (cell.x as i32, cell.y as i32, cell.z as i32);
    let lerp = |a: f32, b: f32, t: f32| a + (b - a) * t;
    let x0 = lerp(hash(x, y, z), hash(x + 1, y, z), f.x);
    let x1 = lerp(hash(x, y + 1, z), hash(x + 1, y + 1, z), f.x);
    let x2 = lerp(hash(x, y, z + 1), hash(x + 1, y, z + 1), f.x);
    let x3 = lerp(hash(x, y + 1, z + 1), hash(x + 1, y + 1, z + 1), f.x);
    lerp(lerp(x0, x1, f.y), lerp(x2, x3, f.y), f.z)
}

/// Four layers over `points` into `values`, blended as a field list would:
/// a sphere (normal), a box (max), a linear ramp (multiply) and a noise
/// (add, half opacity).
fn four_layers(points: &[Vec3A], values: &mut Vec<f32>, time: f32) {
    values.clear();
    values.resize(points.len(), 0.0);
    let centre = Vec3A::new(time, 0.0, 0.0);
    let half = Vec3A::splat(400.0);
    for (value, &p) in values.iter_mut().zip(points) {
        let mut v = sphere(p, centre, 800.0);
        let d = ((p.abs() - half) / 100.0).max_element();
        v = v.max((1.0 - d).clamp(0.0, 1.0));
        v *= ((p.x + 1000.0) / 2000.0).clamp(0.0, 1.0);
        v += 0.5 * noise(p * 0.01 + Vec3A::splat(time * 0.01));
        *value = v.clamp(0.0, 1.0);
    }
}

/// The floor under a four-layer field list on 10 000 clones.
fn field_floor_clones() -> Duration {
    let points: Vec<Vec3A> = (0..10_000u16)
        .map(|i| {
            let (x, y, z) = (i % 25, (i / 25) % 16, i / 400);
            Vec3A::new(f32::from(x), f32::from(y), f32::from(z)) * 80.0 - Vec3A::new(1000.0, 600.0, 1000.0)
        })
        .collect();
    let mut values = Vec::with_capacity(points.len());
    let mut time = 0.0;
    median(61, || {
        time += 5.0;
        four_layers(&points, &mut values, time);
        black_box(values.first().copied());
    })
}

/// An editable sphere of about 100 000 points under a moving Bend.
fn deformer() -> Result<(usize, Duration), Box<dyn Error>> {
    let mut doc = Document::new("deformer");
    let mesh = primitives::sphere(100.0, 448);
    let points = mesh.point_count();
    let ball = doc.scene.insert(Node::new(
        "Ball",
        ObjectKind::Polygon {
            mesh: MeshHandle::new(mesh),
            components: Components::default(),
        },
    ));
    let mut bend = Node::new(
        "Bend",
        ObjectKind::Bend(Bend {
            strength: 1.2,
            ..Bend::default()
        }),
    );
    bend.data.tracks.push(rising());
    doc.scene.insert_child(ball, bend).map_err(|err| format!("{err:?}"))?;
    Ok((points, playback(&doc, 31)))
}

/// The floor under a sphere field weighting that Bend: each point's value
/// and the mix of the bent and unbent points.
fn field_floor_deformer() -> (usize, Duration) {
    let mesh = primitives::sphere(100.0, 448);
    let before: Vec<Vec3A> = mesh.points().iter().map(|&p| Vec3A::from(p)).collect();
    let bend = Bend {
        strength: 1.2,
        ..Bend::default()
    };
    let after: Vec<Vec3A> = before.iter().map(|&p| Vec3A::from(bend.apply(p.into()))).collect();
    let mut values = Vec::with_capacity(before.len());
    let mut out = Vec::with_capacity(before.len());
    let mut time = 0.0f32;
    let runs = median(31, || {
        time += 2.0;
        let centre = Vec3A::new(0.0, time.sin() * 50.0, 0.0);
        values.clear();
        values.extend(before.iter().map(|&p| sphere(p, centre, 120.0)));
        out.clear();
        out.extend(
            before
                .iter()
                .zip(&after)
                .zip(&values)
                .map(|((&a, &b), &w)| a + (b - a) * w),
        );
        black_box(out.first().copied());
    });
    (before.len(), runs)
}

fn main() -> Result<(), Box<dyn Error>> {
    println!("Motion-graphics budget (medians, a frame of playback)");
    for effectors in 0..=3 {
        let (count, time) = clones(effectors)?;
        println!("  {count} clones under {effectors} effector(s): {} a frame", ms(time));
    }
    println!(
        "  a four-layer field list on 10 000 points, by hand (the floor): {}",
        ms(field_floor_clones())
    );
    let (points, time) = deformer()?;
    println!("  a Bend on a sphere of {points} points, moving: {} a frame", ms(time));
    let (points, time) = field_floor_deformer();
    println!(
        "  a sphere field weighting it ({points} points: values and the mix, by hand): {}",
        ms(time)
    );
    Ok(())
}
