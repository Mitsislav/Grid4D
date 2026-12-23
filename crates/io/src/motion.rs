//! Object animation between Grid4D and glTF (see `docs/reference/interchange-gltf.md`):
//! Grid4D's tracks — one curve per axis, rotation as HPB angles, on frames — and
//! glTF's channels — a position, quaternion or scale per key, in seconds, with one
//! interpolation for all. Nothing here knows the file: `gltf_export` writes the
//! [`Channel`]s, `gltf_import` reads them.

use std::f32::consts::{FRAC_PI_2, PI, TAU};

use glam::{EulerRot, Quat, Vec3, Vec4};
use grid4d_scene::{Axis, Curve, Interpolation, Key, NodeData, Param, Tangents, TimeSettings, Track, Tracks};

use crate::import::{Objects, Samples};

/// glTF metres → Grid4D centimetres.
const UNIT: f32 = 100.0;
/// How far a left out sample may be from the line between its neighbours:
/// centimetres, a share of the scale, radians.
const POSITION_TOLERANCE: f32 = 1e-3;
const SCALE_TOLERANCE: f32 = 1e-5;
const TURN_TOLERANCE: f32 = 3.5e-4;
/// How far evenly turning angles may stray from the file's arc (0.1°).
const ANGLE_TOLERANCE: f32 = 1.75e-3;
/// How far from a whole frame a key still is on it.
const ON_FRAME: f64 = 0.01;
/// Keys further apart than this many frames get none in between.
const MAX_FRAMES: f64 = 100_000.0;
/// The latest time read from a file, in seconds.
pub(crate) const MAX_SECONDS: f32 = 1e6;
/// The frame rates tried for an opened file, the likeliest first.
const RATES: [u32; 8] = [30, 24, 25, 60, 50, 48, 120, 15];

/// What a channel moves.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub(crate) enum Property {
    Translation,
    Rotation,
    Scale,
}

impl Property {
    pub(crate) const ALL: [Self; 3] = [Self::Translation, Self::Rotation, Self::Scale];

    fn param(self, axis: Axis) -> Param {
        match self {
            Self::Translation => Param::Position(axis),
            Self::Rotation => Param::Rotation(axis),
            Self::Scale => Param::Scale(axis),
        }
    }

    /// The tolerance for left out samples of `values`.
    fn tolerance(self, values: &[Vec4]) -> f32 {
        let largest = values.iter().fold(0.0_f32, |m, v| m.max(v.abs().max_element()));
        match self {
            // Far from the origin the numbers themselves are coarser.
            Self::Translation => POSITION_TOLERANCE.max(largest * 2e-6),
            Self::Rotation => TURN_TOLERANCE,
            Self::Scale => SCALE_TOLERANCE * largest.max(1e-3),
        }
    }

    fn between(self, a: Vec4, b: Vec4, t: f32) -> Vec4 {
        match self {
            Self::Rotation => slerp(a, b, t),
            Self::Translation | Self::Scale => a.lerp(b, t),
        }
    }

    fn distance(self, a: Vec4, b: Vec4) -> f32 {
        match self {
            Self::Rotation => angle(a, b),
            Self::Translation | Self::Scale => (a - b).abs().max_element(),
        }
    }
}

/// How a channel goes from a key to the next.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum Mode {
    Step,
    Linear,
    /// Three values a key: the tangent before it, its value, the one after.
    Cubic,
}

/// Keys over time: seconds from the animation's start, ascending; values with
/// `w` = 0 for positions (in centimetres) and scales, `xyzw` for quaternions.
#[derive(Clone, Debug, PartialEq)]
pub(crate) struct Keys {
    pub mode: Mode,
    pub times: Vec<f32>,
    pub values: Vec<Vec4>,
}

/// One object's position, rotation or scale over time.
#[derive(Clone, Debug, PartialEq)]
pub(crate) struct Channel {
    /// Its index in [`Objects::nodes`].
    pub node: usize,
    pub property: Property,
    pub keys: Keys,
}

fn quat(v: Vec4) -> Quat {
    let q = Quat::from_vec4(v);
    if q.length_squared() > 1e-12 {
        q.normalize()
    } else {
        Quat::IDENTITY
    }
}

/// The angle between two rotations (exact for small ones, where it matters).
fn angle(a: Vec4, b: Vec4) -> f32 {
    let b = if a.dot(b) < 0.0 { -b } else { b };
    2.0 * (a - b).length()
}

/// Along the shorter arc.
fn slerp(a: Vec4, b: Vec4, t: f32) -> Vec4 {
    let dot = a.dot(b);
    let (b, dot) = if dot < 0.0 { (-b, -dot) } else { (b, dot) };
    if dot > 0.999_99 {
        return a.lerp(b, t).normalize_or_zero();
    }
    let whole = dot.min(1.0).acos();
    (a * ((1.0 - t) * whole).sin() + b * (t * whole).sin()) / whole.sin()
}

/// Which of `values`, one a frame, are needed: the others lie on the way from
/// one kept to the next (the straight line, or the arc), within `tolerance`.
/// Always the first and the last.
fn thin(values: &[Vec4], property: Property, tolerance: f32) -> Vec<usize> {
    let Some(last) = values.len().checked_sub(1) else {
        return Vec::new();
    };
    let mut kept = vec![false; values.len()];
    kept[0] = true;
    kept[last] = true;
    let mut stack = vec![(0, last)];
    while let Some((from, to)) = stack.pop() {
        let mut worst = (tolerance, None);
        for i in from + 1..to {
            let t = (i - from) as f32 / (to - from) as f32;
            let off = property.distance(property.between(values[from], values[to], t), values[i]);
            // (NaN never is: values are finite.)
            if off > worst.0 {
                worst = (off, Some(i));
            }
        }
        if let Some(i) = worst.1 {
            kept[i] = true;
            stack.push((from, i));
            stack.push((i, to));
        }
    }
    (0..values.len()).filter(|&i| kept[i]).collect()
}

// ---- Out ------------------------------------------------------------------

/// How one curve goes from a key to the next, for glTF.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Segment {
    /// The value does not change: any interpolation says it.
    Flat,
    Step,
    Linear,
    /// A Spline whose handles are a third of the way: a cubic in time.
    Cubic,
    /// A Spline with other handles.
    Free,
}

fn segments(curve: &Curve) -> impl Iterator<Item = Segment> + '_ {
    curve.keys().windows(2).enumerate().map(|(i, pair)| {
        let (a, b) = (pair[0], pair[1]);
        let same = a.value == b.value;
        match a.interpolation {
            Interpolation::Step | Interpolation::Linear if same => Segment::Flat,
            Interpolation::Step => Segment::Step,
            Interpolation::Linear => Segment::Linear,
            Interpolation::Spline => {
                let ((_, out), (into, _)) = (curve.handles(i), curve.handles(i + 1));
                let third = (b.frame - a.frame) / 3.0;
                let near = |frames: f64| (frames - third).abs() <= 1e-6 * third;
                if same && out.1 == 0.0 && into.1 == 0.0 {
                    Segment::Flat
                } else if near(out.0) && near(into.0) {
                    Segment::Cubic
                } else {
                    Segment::Free
                }
            }
        }
    })
}

/// The slope of `curve` just before or just after `frame`, per frame.
fn slope(curve: &Curve, frame: f64, after: bool) -> f64 {
    let keys = curve.keys();
    let next = if after {
        keys.partition_point(|k| k.frame <= frame)
    } else {
        keys.partition_point(|k| k.frame < frame)
    };
    let (Some(i), Some(b)) = (next.checked_sub(1), keys.get(next)) else {
        return 0.0; // held outside the keys
    };
    let a = keys[i];
    let span = b.frame - a.frame;
    let (from, to) = (f64::from(a.value), f64::from(b.value));
    match a.interpolation {
        Interpolation::Step => 0.0,
        Interpolation::Linear => (to - from) / span,
        Interpolation::Spline => {
            let ((_, out), (into, _)) = (curve.handles(i), curve.handles(next));
            let u = (frame - a.frame) / span;
            let v = 1.0 - u;
            let (p1, p2) = (from + f64::from(out.1), to - f64::from(into.1));
            3.0 * (v * v * (p1 - from) + 2.0 * v * u * (p2 - p1) + u * u * (to - p2)) / span
        }
    }
}

/// `data`'s own three curves for `property` (none for an axis that stands
/// still) and the values of the others.
struct Curves<'a> {
    moving: [Option<&'a Curve>; 3],
    still: [f32; 3],
}

impl<'a> Curves<'a> {
    fn of(data: &'a NodeData, property: Property, start: f64) -> Self {
        let mut curves = Self {
            moving: [None; 3],
            still: [0.0; 3],
        };
        for axis in Axis::ALL {
            let param = property.param(axis);
            let curve = data.tracks.track(param).map(|t| &t.curve);
            curves.moving[axis.index()] = curve.filter(|c| segments(c).any(|s| s != Segment::Flat));
            curves.still[axis.index()] = curve
                .and_then(|c| c.value_at(start))
                .unwrap_or_else(|| data.base_value(param));
        }
        curves
    }

    fn at(&self, frame: f64) -> Vec3 {
        Vec3::from_array(std::array::from_fn(|i| {
            self.moving[i].and_then(|c| c.value_at(frame)).unwrap_or(self.still[i])
        }))
    }

    fn slope(&self, frame: f64, after: bool) -> Vec3 {
        Vec3::from_array(std::array::from_fn(|i| {
            self.moving[i].map_or(0.0, |c| slope(c, frame, after) as f32)
        }))
    }

    fn value(&self, property: Property, frame: f64) -> Vec4 {
        let v = self.at(frame);
        match property {
            Property::Rotation => Vec4::from(Quat::from_euler(EulerRot::YXZ, v.x, v.y, v.z)),
            Property::Translation | Property::Scale => v.extend(0.0),
        }
    }
}

/// The document's range, as the exporter needs it.
#[derive(Clone, Copy)]
struct Range {
    start: i32,
    end: i32,
    fps: f64,
}

impl Range {
    fn seconds(self, frame: f64) -> f32 {
        ((frame - f64::from(self.start)) / self.fps) as f32
    }
}

/// Everything that moves in `objects` over their document's range: by their
/// samples, else by their own tracks. At most one channel per object and
/// property.
pub(crate) fn channels(objects: &Objects) -> Vec<Channel> {
    let Some(time) = objects.time else {
        return Vec::new();
    };
    let range = Range {
        start: time.start,
        end: time.end,
        fps: f64::from(time.fps.max(1)),
    };
    let samples: std::collections::HashMap<usize, &Samples> = objects.samples.iter().map(|s| (s.node, s)).collect();
    let mut out = Vec::new();
    for (node, entry) in objects.nodes.iter().enumerate() {
        for property in Property::ALL {
            let sampled = samples
                .get(&node)
                .map(|s| s.values(property))
                .filter(|values| !values.is_empty());
            let keys = match sampled {
                Some(values) => sampled_keys(values, property, range),
                None => own_keys(&entry.data, property, range),
            };
            if let Some(keys) = keys {
                out.push(Channel { node, property, keys });
            }
        }
    }
    out
}

/// `data`'s own animation of `property`; `None` when it does not move in the range.
fn own_keys(data: &NodeData, property: Property, range: Range) -> Option<Keys> {
    let (start, end) = (f64::from(range.start), f64::from(range.end));
    let curves = Curves::of(data, property, start);
    let mut kinds = [false; 4];
    for segment in curves.moving.iter().flatten().flat_map(|c| segments(c)) {
        match segment {
            Segment::Flat => {}
            Segment::Step => kinds[0] = true,
            Segment::Linear => kinds[1] = true,
            Segment::Cubic => kinds[2] = true,
            Segment::Free => kinds[3] = true,
        }
    }
    let [step, linear, cubic, free] = kinds;
    let turning = property == Property::Rotation;
    let mode = match (step, linear, cubic, free) {
        (false, false, false, false) => return None,
        (true, false, false, false) => Mode::Step,
        (false, true, false, false) if !turning => Mode::Linear,
        (false, _, true, false) if !turning => Mode::Cubic,
        _ => {
            let values = (range.start..=range.end)
                .map(|f| curves.value(property, f64::from(f)))
                .collect();
            return sampled_keys(values, property, range);
        }
    };
    // Every key any axis has, cut at the ends of the range.
    let mut frames: Vec<f64> = curves
        .moving
        .iter()
        .flatten()
        .flat_map(|c| c.keys())
        .map(|k| k.frame.clamp(start, end))
        .collect();
    frames.sort_by(f64::total_cmp);
    frames.dedup();
    let mut keys = Keys {
        mode,
        times: Vec::with_capacity(frames.len()),
        values: Vec::new(),
    };
    for &frame in &frames {
        // Closer than a time in 32 bits can tell: one key.
        let time = range.seconds(frame);
        if keys.times.last().is_some_and(|&last| time <= last) {
            continue;
        }
        keys.times.push(time);
        let value = curves.value(property, frame);
        if mode == Mode::Cubic {
            let tangent = |after| (curves.slope(frame, after) * range.fps as f32).extend(0.0);
            let ends = (Some(&frame) == frames.first(), Some(&frame) == frames.last());
            keys.values.push(if ends.0 { Vec4::ZERO } else { tangent(false) });
            keys.values.push(value);
            keys.values.push(if ends.1 { Vec4::ZERO } else { tangent(true) });
        } else {
            keys.values.push(value);
        }
    }
    keys.moves().then_some(keys)
}

/// `values`, one a frame from the range's start, as linear keys without those
/// that say nothing; `None` when nothing moves.
fn sampled_keys(mut values: Vec<Vec4>, property: Property, range: Range) -> Option<Keys> {
    if property == Property::Rotation {
        // The same way round from each to the next.
        for i in 1..values.len() {
            if values[i].dot(values[i - 1]) < 0.0 {
                values[i] = -values[i];
            }
        }
    }
    let tolerance = property.tolerance(&values);
    let mut kept = thin(&values, property, tolerance);
    // Standing still at either end needs one key, not two.
    let still = |a: usize, b: usize| property.distance(values[a], values[b]) <= tolerance;
    while let [.., a, b] = kept[..]
        && still(a, b)
    {
        kept.pop();
    }
    let first = kept.windows(2).take_while(|pair| still(pair[0], pair[1])).count();
    kept.drain(..first);
    if kept.len() < 2 {
        return None;
    }
    Some(Keys {
        mode: Mode::Linear,
        times: kept.iter().map(|&i| (i as f64 / range.fps) as f32).collect(),
        values: kept.iter().map(|&i| values[i]).collect(),
    })
}

impl Keys {
    /// Whether the value ever changes.
    fn moves(&self) -> bool {
        let (step, at) = if self.mode == Mode::Cubic { (3, 1) } else { (1, 0) };
        let mut values = self.values.iter().skip(at).step_by(step);
        let Some(first) = values.next() else { return false };
        values.any(|v| v != first)
            || (self.mode == Mode::Cubic
                && self
                    .values
                    .iter()
                    .enumerate()
                    .any(|(i, v)| i % 3 != 1 && *v != Vec4::ZERO))
    }

    /// Key `i`'s value.
    fn value(&self, i: usize) -> Vec4 {
        self.values[if self.mode == Mode::Cubic { 3 * i + 1 } else { i }]
    }

    /// The value at `time`, as glTF defines it.
    fn at(&self, time: f32, property: Property) -> Vec4 {
        let next = self.times.partition_point(|&t| t <= time);
        let Some(i) = next.checked_sub(1) else {
            return self.value(0);
        };
        if next == self.times.len() {
            return self.value(i);
        }
        let span = self.times[next] - self.times[i];
        let t = (time - self.times[i]) / span;
        let (a, b) = (self.value(i), self.value(next));
        match self.mode {
            Mode::Step => a,
            Mode::Linear => property.between(a, b, t),
            Mode::Cubic => {
                let (out, into) = (self.values[3 * i + 2] * span, self.values[3 * next] * span);
                let (t2, t3) = (t * t, t * t * t);
                a * (2.0 * t3 - 3.0 * t2 + 1.0)
                    + out * (t3 - 2.0 * t2 + t)
                    + b * (3.0 * t2 - 2.0 * t3)
                    + into * (t3 - t2)
            }
        }
    }
}

// ---- In -------------------------------------------------------------------

/// The frame `time` falls on, and whether it is a whole one.
fn frame_of(time: f32, fps: f64) -> (f64, bool) {
    let frame = f64::from(time) * fps;
    let whole = frame.round();
    // A time in 32 bits is coarser the later it is.
    let near = (frame - whole).abs() <= ON_FRAME.max(frame.abs() * 2e-7);
    (if near { whole } else { frame }, near)
}

/// The rate of a file whose keys are at `times`: the first at which every key
/// is on a whole frame, else 30.
pub(crate) fn rate_of<'a>(times: impl Iterator<Item = &'a f32> + Clone) -> u32 {
    RATES
        .into_iter()
        .find(|&fps| times.clone().all(|&t| frame_of(t, f64::from(fps)).1))
        .unwrap_or(RATES[0])
}

/// The last frame of keys that end at `time` at `fps` (at least 1).
pub(crate) fn last_frame(time: f32, fps: u32) -> i32 {
    // Within `MAX_SECONDS` at `MAX_FPS`: far inside an i32.
    frame_of(time, f64::from(fps)).0.ceil().clamp(1.0, 1e9) as i32
}

/// One axis' key while it is made.
#[derive(Clone, Copy)]
struct Placed {
    frame: f64,
    value: Vec3,
    interpolation: Interpolation,
    /// Tangent handles' value changes (a third of the way).
    handles: Option<(Vec3, Vec3)>,
}

/// Gives `data` `keys` as its tracks for `property` (frames from
/// `time.start`); an axis that never changes just gets its value.
pub(crate) fn set_tracks(data: &mut NodeData, property: Property, keys: &Keys, time: TimeSettings) {
    if keys.times.is_empty() {
        return;
    }
    let placed = placed_keys(keys, property, f64::from(time.fps.max(1)));
    let Some(first) = placed.first().copied() else { return };
    let still = match property {
        Property::Translation => 1e-4,
        Property::Rotation => 2e-5,
        Property::Scale => 1e-6,
    };
    for axis in Axis::ALL {
        let param = property.param(axis);
        let i = axis.index();
        param.set(&mut data.transform, first.value[i]);
        let changes = placed.iter().any(|k| {
            (k.value[i] - first.value[i]).abs() > still
                || k.handles.is_some_and(|(l, r)| l[i].abs().max(r[i].abs()) > still)
        });
        if !changes {
            continue;
        }
        let curve = axis_curve(&placed, i, f64::from(time.start));
        data.tracks.retain(|t| t.param != param);
        data.tracks.push(Track { param, curve });
    }
}

/// Axis `i` of `placed` as a curve, `start` frames later; tangents that Auto
/// gives anyway stay Auto.
fn axis_curve(placed: &[Placed], i: usize, start: f64) -> Curve {
    let mut curve = Curve::from_keys(placed.iter().map(|k| Key {
        interpolation: k.interpolation,
        ..Key::new(k.frame + start, k.value[i])
    }));
    let (low, high) = placed.iter().fold((f32::MAX, f32::MIN), |(low, high), k| {
        (low.min(k.value[i]), high.max(k.value[i]))
    });
    let near = (high - low) * 1e-4 + 1e-6;
    let mut manual = Vec::new();
    // (Whole frames are apart, so the keys are still one to one.)
    for (n, key) in placed.iter().enumerate().take(curve.keys().len()) {
        let Some((left, right)) = key.handles else { continue };
        let ((frames_left, auto_left), (frames_right, auto_right)) = curve.handles(n);
        if (auto_left - left[i]).abs() > near || (auto_right - right[i]).abs() > near {
            manual.push((
                key.frame + start,
                Tangents::Manual {
                    left: (frames_left, left[i]),
                    right: (frames_right, right[i]),
                },
            ));
        }
    }
    for (frame, tangents) in manual {
        curve.set_tangents(frame, tangents);
    }
    curve
}

fn placed_keys(keys: &Keys, property: Property, fps: f64) -> Vec<Placed> {
    let frames: Vec<(f64, bool)> = keys.times.iter().map(|&t| frame_of(t, fps)).collect();
    let (Some(first), Some(last)) = (frames.first(), frames.last()) else {
        return Vec::new();
    };
    let whole = frames.iter().all(|f| f.1);
    // Keys between frames: the motion at every frame instead.
    if !whole && keys.mode != Mode::Step && last.0 - first.0 <= MAX_FRAMES {
        let (from, to) = (first.0.floor(), last.0.ceil());
        let count = (to - from) as usize + 1;
        let all: Vec<f64> = (0..count).map(|i| from + i as f64).collect();
        let values: Vec<Vec4> = all.iter().map(|&f| keys.at((f / fps) as f32, property)).collect();
        if property == Property::Rotation {
            let turned = turns(&all, |i| values[i], Interpolation::Linear, |_| Vec4::W);
            let flat: Vec<Vec4> = turned.iter().map(|k| k.value.extend(0.0)).collect();
            return thin(&flat, Property::Scale, ANGLE_TOLERANCE)
                .into_iter()
                .map(|i| turned[i])
                .collect();
        }
        return thin(&values, property, property.tolerance(&values))
            .into_iter()
            .map(|i| linear(all[i], values[i].truncate()))
            .collect();
    }
    let frames: Vec<f64> = frames.iter().map(|f| f.0.round()).collect();
    if property == Property::Rotation {
        let interpolation = if keys.mode == Mode::Step {
            Interpolation::Step
        } else {
            Interpolation::Linear
        };
        return turns(
            &frames,
            |i| keys.value(i),
            interpolation,
            |f| keys.at((f / fps) as f32, property),
        );
    }
    (0..frames.len())
        .map(|i| {
            let value = keys.value(i).truncate();
            // A tangent (per second) as a handle a third of the way to key `j`.
            let handle = |tangent: usize, j: Option<usize>| {
                j.and_then(|j| keys.times.get(j)).map_or(Vec3::ZERO, |&t| {
                    keys.values[tangent].truncate() * ((t - keys.times[i]).abs() / 3.0)
                })
            };
            Placed {
                frame: frames[i],
                value,
                interpolation: match keys.mode {
                    Mode::Step => Interpolation::Step,
                    Mode::Linear => Interpolation::Linear,
                    Mode::Cubic => Interpolation::Spline,
                },
                handles: (keys.mode == Mode::Cubic)
                    .then(|| (handle(3 * i, i.checked_sub(1)), handle(3 * i + 2, Some(i + 1)))),
            }
        })
        .collect()
}

const fn linear(frame: f64, value: Vec3) -> Placed {
    Placed {
        frame,
        value,
        interpolation: Interpolation::Linear,
        handles: None,
    }
}

/// Rotations at `frames` as HPB angles that never jump: with keys added in
/// between (thinned) where turning the angles evenly strays from `at`, the
/// file's rotation at a frame.
fn turns(
    frames: &[f64],
    value: impl Fn(usize) -> Vec4,
    interpolation: Interpolation,
    at: impl Fn(f64) -> Vec4,
) -> Vec<Placed> {
    let mut out: Vec<Placed> = Vec::with_capacity(frames.len());
    for (i, &frame) in frames.iter().enumerate() {
        let rotation = quat(value(i));
        let Some(before) = out.last().copied() else {
            out.push(Placed {
                interpolation,
                ..linear(frame, angles_near(rotation, Vec3::ZERO))
            });
            continue;
        };
        let direct = angles_near(rotation, before.value);
        let between = (frame - before.frame - 1.0).max(0.0);
        let strays = interpolation == Interpolation::Linear && between <= MAX_FRAMES && {
            (1..=between as u32).any(|n| {
                let t = f64::from(n) / (frame - before.frame);
                let v = before.value.lerp(direct, t as f32);
                let even = Quat::from_euler(EulerRot::YXZ, v.x, v.y, v.z);
                angle(Vec4::from(even), Vec4::from(quat(at(before.frame + f64::from(n))))) > ANGLE_TOLERANCE
            })
        };
        if !strays {
            out.push(Placed {
                interpolation,
                ..linear(frame, direct)
            });
            continue;
        }
        // Frame by frame, each the nearest angles to the ones before.
        let mut angles = vec![before.value];
        for n in 1..=between as u32 {
            let last = angles.last().copied().unwrap_or(before.value);
            angles.push(angles_near(quat(at(before.frame + f64::from(n))), last));
        }
        let last = angles.last().copied().unwrap_or(before.value);
        angles.push(angles_near(rotation, last));
        let flat: Vec<Vec4> = angles.iter().map(|a| a.extend(0.0)).collect();
        out.extend(
            thin(&flat, Property::Scale, ANGLE_TOLERANCE)
                .into_iter()
                .skip(1)
                .map(|n| linear(before.frame + n as f64, angles[n])),
        );
    }
    out
}

/// The HPB angles of `rotation` closest to `near`: the same rotation has two
/// sets of angles, each up to whole turns, and at ±90° of pitch any heading
/// with the right bank.
fn angles_near(rotation: Quat, near: Vec3) -> Vec3 {
    let (h, p, b) = rotation.to_euler(EulerRot::YXZ);
    let wrapped = |v: f32, to: f32| v + TAU * ((to - v) / TAU).round();
    if FRAC_PI_2 - p.abs() < 1e-3 {
        // Heading and bank turn about the same axis here: keep the bank.
        let heading = if p > 0.0 { h - b + near.z } else { h + b - near.z };
        return Vec3::new(wrapped(heading, near.x), wrapped(p, near.y), near.z);
    }
    let nearest = |h: f32, p: f32, b: f32| Vec3::new(wrapped(h, near.x), wrapped(p, near.y), wrapped(b, near.z));
    let (one, other) = (nearest(h, p, b), nearest(h + PI, PI - p, b + PI));
    if (one - near).abs().element_sum() <= (other - near).abs().element_sum() {
        one + Vec3::ZERO
    } else {
        other
    }
}

/// Metres to centimetres for positions; other properties as they are.
pub(crate) fn from_file(property: Property, value: Vec4) -> Vec4 {
    if property == Property::Translation {
        value * UNIT
    } else {
        value
    }
}

/// [`from_file`] back.
pub(crate) fn to_file(property: Property, value: Vec4) -> Vec4 {
    if property == Property::Translation {
        value / UNIT
    } else {
        value
    }
}

#[cfg(test)]
mod tests {
    use std::f32::consts::FRAC_PI_4;

    use grid4d_scene::{Document, Node, ObjectKind, Transform};
    use serde_json::{Value, json};

    use super::*;
    use crate::{glb_bytes, gltf_document, import_gltf};

    fn curve(keys: &[(f64, f32, Interpolation)]) -> Curve {
        Curve::from_keys(keys.iter().map(|&(frame, value, interpolation)| Key {
            interpolation,
            ..Key::new(frame, value)
        }))
    }

    /// A document of one Null with `tracks`, over frames 0 – 60.
    fn document(tracks: Vec<(Param, Curve)>) -> Document {
        let mut doc = Document::new("motion");
        doc.time.set_range(0, 60);
        let mut node = Node::new("Mover", ObjectKind::Null);
        node.data.tracks = tracks
            .into_iter()
            .map(|(param, curve)| Track { param, curve })
            .collect();
        doc.scene.insert(node);
        doc
    }

    fn objects(tracks: Vec<(Param, Curve)>) -> Objects {
        Objects::from_document(&document(tracks))
    }

    fn json_of(objects: &Objects) -> Value {
        serde_json::from_slice(&gltf_document(objects, None).unwrap().0).unwrap()
    }

    fn there_and_back(objects: &Objects) -> Objects {
        import_gltf(&glb_bytes(objects).unwrap(), None, None).unwrap()
    }

    /// The largest difference of node 0's rotation at any quarter frame.
    fn turned_apart(a: &NodeData, b: &NodeData) -> f32 {
        (0..=240)
            .map(|q| {
                let f = f64::from(q) / 4.0;
                let at = |d: &NodeData| Vec4::from(d.transform_at(f).rotation_quat());
                angle(at(a), at(b))
            })
            .fold(0.0, f32::max)
    }

    const X: Param = Param::Position(Axis::X);
    const Y: Param = Param::Position(Axis::Y);
    const H: Param = Param::Rotation(Axis::X);
    const P: Param = Param::Rotation(Axis::Y);
    const B: Param = Param::Rotation(Axis::Z);

    #[test]
    fn positions_and_scales_come_back_as_the_same_curves() {
        use Interpolation::{Linear, Spline, Step};
        let tracks = vec![
            (
                X,
                curve(&[
                    (0.0, 0.0, Spline),
                    (20.0, 100.0, Spline),
                    (45.0, 250.0, Spline),
                    (60.0, 40.0, Spline),
                ]),
            ),
            (
                Param::Scale(Axis::Y),
                curve(&[(0.0, 1.0, Linear), (30.0, 2.0, Linear), (60.0, 0.5, Linear)]),
            ),
        ];
        let original = objects(tracks);
        let json = json_of(&original);
        let samplers = json["animations"][0]["samplers"].as_array().unwrap();
        assert_eq!(samplers.len(), 2);
        assert_eq!(samplers[0]["interpolation"], "CUBICSPLINE");
        assert_eq!(samplers[1]["interpolation"], "LINEAR");
        let back = there_and_back(&original);
        assert_eq!(back.time.map(|t| (t.fps, t.start, t.end)), Some((30, 0, 60)));
        let (a, b) = (&original.nodes[0].data, &back.nodes[0].data);
        assert_eq!(b.tracks.len(), 2, "axes that stand still get no track");
        for (one, other) in a.tracks.iter().zip(&b.tracks) {
            assert_eq!(one.param, other.param);
            for (k, l) in one.curve.keys().iter().zip(other.curve.keys()) {
                assert_eq!((k.frame, k.interpolation), (l.frame, l.interpolation));
                assert!((k.value - l.value).abs() < 1e-3);
                assert_eq!(k.tangents, l.tangents, "Auto stays Auto");
            }
            assert_eq!(one.curve.keys().len(), other.curve.keys().len());
        }

        // Step.
        let stepped = objects(vec![(
            X,
            curve(&[(0.0, 0.0, Step), (10.0, 5.0, Step), (30.0, 9.0, Step)]),
        )]);
        assert_eq!(
            json_of(&stepped)["animations"][0]["samplers"][0]["interpolation"],
            "STEP"
        );
        let back = there_and_back(&stepped);
        let track = back.nodes[0].data.tracks.track(X).unwrap();
        assert_eq!(track.curve.value_at(29.0), Some(5.0));
        assert_eq!(track.curve.keys().len(), 3);
    }

    #[test]
    fn axes_with_keys_of_their_own_keep_their_curves() {
        use Interpolation::{Linear, Spline};
        // A Spline and a Linear axis with keys at different frames, one of them
        // before the range: a cubic with the keys of both, cut at the range.
        let mut original = objects(vec![
            (
                X,
                curve(&[(-20.0, -50.0, Spline), (25.0, 80.0, Spline), (60.0, 0.0, Spline)]),
            ),
            (Y, curve(&[(10.0, 0.0, Linear), (40.0, 90.0, Linear)])),
        ]);
        let back = there_and_back(&original);
        let (a, b) = (&original.nodes[0].data, &back.nodes[0].data);
        for q in 0..=240 {
            let f = f64::from(q) / 4.0;
            let (one, other) = (a.transform_at(f).position, b.transform_at(f).position);
            assert!(one.abs_diff_eq(other, 2e-2), "frame {f}: {one} {other}");
        }
        let frames: Vec<f64> = b
            .tracks
            .track(X)
            .unwrap()
            .curve
            .keys()
            .iter()
            .map(|k| k.frame)
            .collect();
        assert_eq!(frames, [0.0, 10.0, 25.0, 40.0, 60.0]);

        // Handles of other lengths have no equal: sampled, right at every frame.
        let mut free = curve(&[(0.0, 0.0, Spline), (60.0, 100.0, Spline)]);
        free.set_tangents(
            0.0,
            Tangents::Manual {
                left: (0.0, 0.0),
                right: (45.0, 0.0),
            },
        );
        original = objects(vec![(X, free)]);
        assert_eq!(
            json_of(&original)["animations"][0]["samplers"][0]["interpolation"],
            "LINEAR"
        );
        let back = there_and_back(&original);
        for f in 0..=60 {
            let at = |o: &Objects| o.nodes[0].data.transform_at(f64::from(f)).position.x;
            assert!((at(&original) - at(&back)).abs() < 5e-3, "frame {f}");
        }
    }

    #[test]
    fn turns_keep_their_way_round() {
        use Interpolation::{Linear, Spline, Step};
        // Two full turns; a bank at the same time; a pass through the pitch's pole.
        for (tracks, end) in [
            (
                vec![(H, curve(&[(0.0, 0.0, Linear), (60.0, 2.0 * TAU, Linear)]))],
                Some((H, 2.0 * TAU)),
            ),
            (
                vec![(H, curve(&[(0.0, 0.0, Spline), (60.0, -1.5 * PI, Spline)]))],
                Some((H, -1.5 * PI)),
            ),
            (
                vec![
                    (H, curve(&[(0.0, 0.0, Spline), (60.0, 2.0, Spline)])),
                    (B, curve(&[(0.0, 0.3, Spline), (60.0, -1.0, Spline)])),
                ],
                None,
            ),
            (vec![(P, curve(&[(0.0, 0.0, Linear), (60.0, PI, Linear)]))], None),
            (
                vec![
                    (P, curve(&[(0.0, 0.2, Linear), (60.0, 2.9, Linear)])),
                    (H, curve(&[(0.0, 0.5, Linear), (60.0, 1.5, Linear)])),
                ],
                None,
            ),
        ] {
            let original = objects(tracks);
            let back = there_and_back(&original);
            let apart = turned_apart(&original.nodes[0].data, &back.nodes[0].data);
            assert!(apart < ANGLE_TOLERANCE + 1e-3, "{apart}");
            if let Some((param, value)) = end {
                let last = back.nodes[0].data.value_at(param, 60.0);
                assert!((last - value).abs() < 2e-3, "{last} {value}");
            }
        }
        // An even turn needs few keys.
        let even = objects(vec![(H, curve(&[(0.0, 0.0, Linear), (60.0, FRAC_PI_2, Linear)]))]);
        assert_eq!(
            there_and_back(&even).nodes[0]
                .data
                .tracks
                .track(H)
                .unwrap()
                .curve
                .keys()
                .len(),
            2
        );
        // Steps stay steps.
        let stepped = objects(vec![(H, curve(&[(0.0, 0.0, Step), (30.0, 1.0, Step)]))]);
        let back = there_and_back(&stepped);
        assert!(back.nodes[0].data.value_at(H, 29.0).abs() < 1e-6);
        assert!((back.nodes[0].data.value_at(H, 30.0) - 1.0).abs() < 1e-5);
    }

    #[test]
    fn what_stands_still_gets_no_channel_and_shows_its_track() {
        let mut original = objects(vec![(X, curve(&[(10.0, 70.0, Interpolation::Spline)]))]);
        original.nodes[0].data.transform.position.x = 5.0;
        let json = json_of(&original);
        assert!(json.get("animations").is_none());
        assert_eq!(json["nodes"][0]["translation"][0], json!(0.7_f32));
        let back = there_and_back(&original);
        assert_eq!(back.time, None);
        assert!(back.nodes[0].data.tracks.is_empty());
        // Without a time there is no animation.
        let mut original = objects(vec![(
            X,
            curve(&[(0.0, 0.0, Interpolation::Linear), (9.0, 9.0, Interpolation::Linear)]),
        )]);
        assert!(json_of(&original).get("animations").is_some());
        original.time = None;
        assert!(json_of(&original).get("animations").is_none());
    }

    #[test]
    fn samples_replace_an_objects_own_keys_and_are_thinned() {
        let mut original = objects(vec![(
            X,
            curve(&[(0.0, 0.0, Interpolation::Linear), (60.0, 60.0, Interpolation::Linear)]),
        )]);
        original.samples = vec![Samples {
            node: 0,
            translations: (0..=60).map(|f| Vec3::new(0.0, (f as f32 - 30.0).abs(), 0.0)).collect(),
            rotations: Vec::new(),
            scales: vec![Vec3::ONE; 61],
        }];
        let back = there_and_back(&original);
        let data = &back.nodes[0].data;
        assert_eq!(data.tracks.len(), 1);
        let keys: Vec<(f64, f32)> = data
            .tracks
            .track(Y)
            .unwrap()
            .curve
            .keys()
            .iter()
            .map(|k| (k.frame, k.value))
            .collect();
        assert_eq!(keys.iter().map(|k| k.0).collect::<Vec<_>>(), [0.0, 30.0, 60.0]);
        assert!(keys[1].1.abs() < 1e-4 && (keys[2].1 - 30.0).abs() < 1e-4);
    }

    /// A `.gltf` of `nodes` empty nodes with `animations`: each a list of
    /// (node, path, interpolation, times, values).
    type Raw<'a> = (usize, &'a str, &'a str, &'a [f32], &'a [f32]);

    fn file(nodes: usize, animations: &[&[Raw<'_>]]) -> Value {
        let mut bin: Vec<u8> = Vec::new();
        let (mut views, mut accessors, mut out) = (Vec::new(), Vec::new(), Vec::new());
        for animation in animations {
            let (mut channels, mut samplers) = (Vec::new(), Vec::new());
            for &(node, path, interpolation, times, values) in *animation {
                let (kind, width) = if path == "rotation" { ("VEC4", 4) } else { ("VEC3", 3) };
                for (numbers, kind, count) in [(times, "SCALAR", times.len()), (values, kind, values.len() / width)] {
                    views.push(json!({ "buffer": 0, "byteOffset": bin.len(), "byteLength": numbers.len() * 4 }));
                    bin.extend(numbers.iter().flat_map(|v| v.to_le_bytes()));
                    accessors.push(json!({
                        "bufferView": views.len() - 1, "componentType": 5126, "count": count, "type": kind,
                        "min": vec![0.0; if kind == "SCALAR" { 1 } else { width }],
                        "max": vec![0.0; if kind == "SCALAR" { 1 } else { width }],
                    }));
                }
                channels.push(json!({ "sampler": samplers.len(), "target": { "node": node, "path": path } }));
                samplers.push(json!({
                    "input": accessors.len() - 2, "interpolation": interpolation, "output": accessors.len() - 1,
                }));
            }
            out.push(json!({ "channels": channels, "samplers": samplers }));
        }
        let base64: String = {
            const ALPHABET: &[u8; 64] = b"ABCDEFGHIJKLMNOPQRSTUVWXYZabcdefghijklmnopqrstuvwxyz0123456789+/";
            bin.chunks(3)
                .flat_map(|c| {
                    let n = c.iter().fold(0u32, |n, &b| (n << 8) | u32::from(b)) << (8 * (3 - c.len()));
                    (0..4).map(move |k| {
                        if k <= c.len() {
                            char::from(ALPHABET[((n >> (18 - 6 * k)) & 63) as usize])
                        } else {
                            '='
                        }
                    })
                })
                .collect()
        };
        json!({
            "asset": { "version": "2.0" },
            "scene": 0,
            "scenes": [{ "nodes": (0..nodes).collect::<Vec<_>>() }],
            "nodes": (0..nodes).map(|n| json!({ "name": format!("N{n}") })).collect::<Vec<_>>(),
            "buffers": [{ "byteLength": bin.len(), "uri": format!("data:application/octet-stream;base64,{base64}") }],
            "bufferViews": views,
            "accessors": accessors,
            "animations": out,
        })
    }

    fn read(file: &Value, into: Option<TimeSettings>) -> Result<Objects, crate::IoError> {
        import_gltf(&serde_json::to_vec(file).unwrap(), None, into)
    }

    #[test]
    fn a_files_rate_is_found_and_a_merge_keeps_its_timing() {
        // Every frame of a second at 24 fps, along a curve.
        let times: Vec<f32> = (0..=24).map(|f| f as f32 / 24.0).collect();
        let values: Vec<f32> = times.iter().flat_map(|t| [t * t, 0.0, 0.0]).collect();
        let file = file(1, &[&[(0, "translation", "LINEAR", &times, &values)]]);
        let opened = read(&file, None).unwrap();
        assert_eq!(opened.time.map(|t| (t.fps, t.end)), Some((24, 24)));
        assert_eq!(opened.nodes[0].data.tracks[0].curve.keys().len(), 25, "the file's keys");
        let doc = opened.into_document("Clip");
        assert_eq!((doc.time.fps(), doc.time.start(), doc.time.end()), (24, 0, 24));

        // Into 30 fps from frame 100: on whole frames, at the same seconds.
        let into = TimeSettings {
            fps: 30,
            start: 100,
            end: 150,
            looping: true,
        };
        let merged = read(&file, Some(into)).unwrap();
        assert_eq!(merged.time, Some(into));
        let curve = &merged.nodes[0].data.tracks[0].curve;
        assert!(curve.keys().iter().all(|k| k.frame.fract() == 0.0));
        for f in 0..=30 {
            let t = f as f32 / 30.0;
            let at = curve.value_at(f64::from(100 + f)).unwrap();
            assert!((at - 100.0 * t * t).abs() < 0.06, "{f}: {at}");
        }
    }

    #[test]
    fn cubic_tangents_and_rotations_follow_the_specification() {
        // Tangents per second: out 3 m/s, in 0; two seconds.
        let values = [
            0.0, 0.0, 0.0, 0.0, 0.0, 0.0, 3.0, 0.0, 0.0, 0.0, 0.0, 0.0, 1.0, 0.0, 0.0, 0.0, 0.0, 0.0,
        ];
        let turn = [
            0.0,
            0.0,
            0.0,
            0.0,
            0.0,
            0.0,
            0.0,
            1.0,
            0.0,
            0.8,
            0.0,
            0.0,
            0.0,
            0.0,
            0.0,
            0.0,
            0.0,
            FRAC_PI_4.sin(),
            0.0,
            FRAC_PI_4.cos(),
            0.0,
            0.0,
            0.0,
            0.0,
        ];
        let file = file(
            1,
            &[&[
                (0, "translation", "CUBICSPLINE", &[0.0, 2.0], &values),
                (0, "rotation", "CUBICSPLINE", &[0.0, 2.0], &turn),
            ]],
        );
        let back = read(&file, None).unwrap();
        let data = &back.nodes[0].data;
        for f in 0..=60 {
            let t = f as f32 / 60.0;
            let (h10, h01) = (t * t * t - 2.0 * t * t + t, 3.0 * t * t - 2.0 * t * t * t);
            let x = 100.0 * (2.0 * h10 * 3.0 + h01);
            let shown: Transform = data.transform_at(f64::from(f));
            assert!((shown.position.x - x).abs() < 2e-2, "{f}: {} {x}", shown.position.x);
            let h00 = 1.0 - h01;
            let q = Quat::from_xyzw(
                0.0,
                2.0 * h10 * 0.8 + h01 * FRAC_PI_4.sin(),
                0.0,
                h00 + h01 * FRAC_PI_4.cos(),
            )
            .normalize();
            assert!(angle(Vec4::from(q), Vec4::from(shown.rotation_quat())) < 3e-3, "{f}");
        }
    }

    #[test]
    fn later_animations_join_unless_they_move_the_same_objects() {
        let line = |to: f32| [0.0, 0.0, 0.0, to, 0.0, 0.0];
        let (one, two, other) = (line(1.0), line(2.0), line(9.0));
        let times = [0.0, 1.0];
        let file = file(
            2,
            &[
                &[(0, "translation", "LINEAR", &times, &one)],
                &[
                    (0, "translation", "LINEAR", &times, &other),
                    (1, "translation", "LINEAR", &times, &other),
                ],
                &[(1, "translation", "LINEAR", &times, &two)],
            ],
        );
        let back = read(&file, None).unwrap();
        let ends: Vec<f32> = back.nodes.iter().map(|n| n.data.value_at(X, 30.0)).collect();
        assert!(
            (ends[0] - 100.0).abs() < 1e-3 && (ends[1] - 200.0).abs() < 1e-3,
            "{ends:?}"
        );
    }

    #[test]
    fn broken_animations_are_errors() {
        let good = |times: &[f32], values: &[f32]| file(1, &[&[(0, "translation", "LINEAR", times, values)]]);
        let six = [0.0; 6];
        assert!(read(&good(&[0.0, 1.0], &six), None).is_ok());
        assert!(
            read(&good(&[1.0, 0.0], &[1.0, 0.0, 0.0, 0.0, 0.0, 0.0]), None).is_ok(),
            "out of order: sorted"
        );
        assert!(read(&good(&[0.0, f32::NAN], &six), None).is_err());
        assert!(read(&good(&[0.0, 1e30], &six), None).is_err());
        assert!(read(&good(&[0.0, 1.0], &[0.0, 0.0, 0.0, f32::INFINITY, 0.0, 0.0]), None).is_err());
        assert!(read(&good(&[0.0, 1.0, 2.0], &six), None).is_err(), "counts");
        for (accessor, key, value) in [
            (0, "componentType", json!(5123)),
            (0, "type", json!("VEC2")),
            (1, "type", json!("VEC4")),
            (1, "componentType", json!(5121)),
            (1, "count", json!(4_000_000_000_u32)),
            (0, "bufferView", json!(7)),
        ] {
            let mut file = good(&[0.0, 1.0], &six);
            file["accessors"][accessor][key] = value.clone();
            assert!(read(&file, None).is_err(), "{accessor} {key} {value}");
        }
        // Two keys two weeks apart: no frames made in between.
        let far = [0.0, 0.0, 0.0, 1.0, 0.0, 1.0, 0.0, 0.0];
        let file = file(1, &[&[(0, "rotation", "LINEAR", &[0.0, 900_000.1], &far)]]);
        let back = read(&file, None).unwrap();
        assert!(back.nodes[0].data.tracks.iter().all(|t| t.curve.keys().len() <= 3));
    }

    #[test]
    fn a_non_finite_key_is_not_written() {
        let broken = objects(vec![(
            X,
            curve(&[
                (0.0, 0.0, Interpolation::Linear),
                (9.0, f32::NAN, Interpolation::Linear),
            ]),
        )]);
        assert!(glb_bytes(&broken).is_err());
    }
}
