//! Fields (D47, `docs/reference/field-basics.md`, `field-sources.md`): a
//! value from 0 to 1 at every point, from a **shape** (Linear, Sphere, Box,
//! Cylinder, Cone, Torus, Radial) or a **source** (Random, Noise, Formula),
//! each through a [`Remap`]; and **field lists** that stack fields and
//! modifiers, blended bottom to top, into one value per point.
//!
//! Pure geometry: a list's layers name field objects by whatever reference
//! type their owner uses (`R`; the scene's `NodeId`). Before sampling, the
//! owner resolves its list into [`Resolved`] layers — each field with the
//! matrix from the sampled space into its own — and [`sample`] fills a value
//! per point in one pass per layer, with caller-owned buffers: once they
//! have grown, sampling allocates nothing.

use std::{f32::consts::TAU, sync::Arc};

use glam::{Mat4, Vec2, Vec3};

use crate::{
    deformers::GreyPicture,
    formula::Formula,
    noise,
    spline::{Polyline, Segment},
};

/// The variables a field's formula reads, in this order: the point in the
/// field's space (cm), its UV (0 – 1), its number and how many points there
/// are, the time (seconds), the frame, the value of the layers below, and
/// the Frequency slider.
pub const FORMULA_VARIABLES: [&str; 11] = ["x", "y", "z", "u", "v", "index", "count", "t", "frame", "value", "f"];

/// How a shape's value falls from its inner part (1) to its edge (0).
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Hash)]
pub enum Interpolation {
    Linear,
    /// Smoothstep: flat at both ends.
    #[default]
    Smooth,
    /// Slow from the edge, fast near the inside.
    EaseIn,
    /// Fast from the edge, slow near the inside.
    EaseOut,
}

impl Interpolation {
    pub const ALL: [Self; 4] = [Self::Linear, Self::Smooth, Self::EaseIn, Self::EaseOut];

    #[must_use]
    pub const fn label(self) -> &'static str {
        match self {
            Self::Linear => "Linear",
            Self::Smooth => "Smooth",
            Self::EaseIn => "Ease In",
            Self::EaseOut => "Ease Out",
        }
    }

    /// `t` (clamped to 0 – 1) through the curve.
    #[must_use]
    pub fn apply(self, t: f32) -> f32 {
        let t = t.clamp(0.0, 1.0);
        match self {
            Self::Linear => t,
            Self::Smooth => t * t * (3.0 - 2.0 * t),
            Self::EaseIn => t * t,
            Self::EaseOut => 1.0 - (1.0 - t) * (1.0 - t),
        }
    }
}

/// A field's shape, in its own space.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Hash)]
pub enum Shape {
    /// From 0 behind its start plane (−Z of the size) to 1 past its end
    /// plane (+Z).
    Linear,
    /// An ellipsoid of the size: 1 at the centre.
    #[default]
    Sphere,
    /// A box of the size.
    Box,
    /// Along Y: the size's X and Z across, Y high.
    Cylinder,
    /// Along Y: its base (−Y) the size's X and Z across, narrowing to the tip.
    Cone,
    /// A ring in the XZ plane, the size's X and Z across, `pipe` thick.
    Torus,
    /// A sweep of the angle about Y, from `start` to `end`.
    Radial,
}

impl Shape {
    pub const ALL: [Self; 7] = [
        Self::Linear,
        Self::Sphere,
        Self::Box,
        Self::Cylinder,
        Self::Cone,
        Self::Torus,
        Self::Radial,
    ];

    #[must_use]
    pub const fn label(self) -> &'static str {
        match self {
            Self::Linear => "Linear",
            Self::Sphere => "Sphere",
            Self::Box => "Box",
            Self::Cylinder => "Cylinder",
            Self::Cone => "Cone",
            Self::Torus => "Torus",
            Self::Radial => "Radial",
        }
    }
}

/// A shape field's settings.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct ShapeField {
    pub shape: Shape,
    /// The shape's extent (cm).
    pub size: Vec3,
    /// How much of the way in from the edge the value fades (0 – 1; 0: a
    /// hard edge, 1: from the centre). Linear and Radial fade all the way.
    pub fade: f32,
    pub interpolation: Interpolation,
    /// Torus: the pipe's radius (cm).
    pub pipe: f32,
    /// Radial: where the sweep starts and ends (radians about Y, from +X
    /// towards −Z).
    pub start: f32,
    pub end: f32,
}

impl Default for ShapeField {
    fn default() -> Self {
        Self {
            shape: Shape::Sphere,
            size: Vec3::splat(200.0),
            fade: 1.0,
            interpolation: Interpolation::Smooth,
            pipe: 25.0,
            start: 0.0,
            end: TAU,
        }
    }
}

impl ShapeField {
    /// A shape at its defaults.
    #[must_use]
    pub fn of(shape: Shape) -> Self {
        Self {
            shape,
            ..Self::default()
        }
    }

    /// The value at `point` (the field's space), before remapping.
    #[must_use]
    pub fn value(&self, point: Vec3) -> f32 {
        if !point.is_finite() {
            return 0.0;
        }
        let half = (self.size.abs() * 0.5).max(Vec3::splat(1e-4));
        // How far out, as a fraction of the way to the edge (1: on it).
        let out = match self.shape {
            Shape::Sphere => (point / half).length(),
            Shape::Box => (point / half).abs().max_element(),
            Shape::Linear => return self.interpolation.apply((point.z / half.z + 1.0) * 0.5),
            Shape::Cylinder => {
                let across = Vec2::new(point.x / half.x, point.z / half.z).length();
                across.max((point.y / half.y).abs())
            }
            Shape::Cone => {
                // 0 at the base, 1 at the tip; the radius shrinks to nothing.
                let up = (point.y / half.y + 1.0) * 0.5;
                if !(0.0..=1.0).contains(&up) {
                    return 0.0;
                }
                let across = Vec2::new(point.x / half.x, point.z / half.z).length();
                across / (1.0 - up).max(1e-4)
            }
            Shape::Torus => {
                // Distance from the ring (in units of the ring's radii).
                let ring = Vec2::new(point.x / half.x, point.z / half.z).length();
                let radius = half.x.max(half.z);
                let q = Vec2::new((ring - 1.0) * radius, point.y);
                q.length() / self.pipe.abs().max(1e-4)
            }
            Shape::Radial => {
                let span = self.end - self.start;
                if span.abs() < 1e-6 {
                    return 0.0;
                }
                let angle = (-point.z).atan2(point.x).rem_euclid(TAU);
                let from = (angle - self.start).rem_euclid(TAU);
                if from > span.abs() {
                    return 0.0;
                }
                return self.interpolation.apply(from / span.abs());
            }
        };
        if !out.is_finite() {
            return 0.0;
        }
        let fade = self.fade.clamp(0.0, 1.0);
        if fade <= 0.0 {
            return if out <= 1.0 { 1.0 } else { 0.0 };
        }
        self.interpolation.apply((1.0 - out) / fade)
    }

    /// The shape's outline as lines, in its own space.
    #[must_use]
    pub fn lines(&self) -> Polyline {
        let half = self.size.abs() * 0.5;
        let mut lines = Polyline::default();
        match self.shape {
            Shape::Sphere => {
                for axes in [(Vec3::X, Vec3::Y), (Vec3::X, Vec3::Z), (Vec3::Y, Vec3::Z)] {
                    push_ring(&mut lines, Vec3::ZERO, axes.0 * half, axes.1 * half);
                }
            }
            Shape::Box => push_box(&mut lines, -half, half),
            Shape::Linear => {
                for z in [-half.z, half.z] {
                    let corner = |x: f32, y: f32| Vec3::new(x * half.x, y * half.y, z);
                    push_run(
                        &mut lines,
                        [
                            corner(-1.0, -1.0),
                            corner(1.0, -1.0),
                            corner(1.0, 1.0),
                            corner(-1.0, 1.0),
                        ],
                        true,
                    );
                }
                push_arrow(&mut lines, Vec3::Z * -half.z, Vec3::Z * half.z, half.x.abs());
            }
            Shape::Cylinder => {
                for y in [-half.y, half.y] {
                    push_ring(&mut lines, Vec3::Y * y, Vec3::X * half.x, Vec3::Z * half.z);
                }
                for side in [Vec3::X * half.x, -Vec3::X * half.x, Vec3::Z * half.z, -Vec3::Z * half.z] {
                    push_run(&mut lines, [side - Vec3::Y * half.y, side + Vec3::Y * half.y], false);
                }
            }
            Shape::Cone => {
                push_ring(&mut lines, -Vec3::Y * half.y, Vec3::X * half.x, Vec3::Z * half.z);
                let tip = Vec3::Y * half.y;
                for side in [Vec3::X * half.x, -Vec3::X * half.x, Vec3::Z * half.z, -Vec3::Z * half.z] {
                    push_run(&mut lines, [side - Vec3::Y * half.y, tip], false);
                }
            }
            Shape::Torus => {
                let pipe = self.pipe.abs();
                let radius = half.x.max(half.z).max(1e-4);
                let grow = |by: f32| Vec3::new(half.x * (1.0 + by / radius), 0.0, half.z * (1.0 + by / radius));
                for (by, y) in [(0.0, pipe), (0.0, -pipe), (pipe, 0.0), (-pipe, 0.0)] {
                    let r = grow(by);
                    push_ring(&mut lines, Vec3::Y * y, Vec3::X * r.x, Vec3::Z * r.z);
                }
            }
            Shape::Radial => {
                const STEPS: usize = 48;
                let radius = if half.x > 0.0 { half.x } else { 100.0 };
                let span = self.end - self.start;
                let at = |a: f32| Vec3::new(a.cos(), 0.0, -a.sin()) * radius;
                push_run(&mut lines, [Vec3::ZERO, at(self.start)], false);
                push_run(&mut lines, [Vec3::ZERO, at(self.end)], false);
                push_run(
                    &mut lines,
                    (0..=STEPS).map(|i| at(self.start + span * i as f32 / STEPS as f32)),
                    false,
                );
            }
        }
        lines
    }
}

/// A Random field: a value per point from its number and the seed.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub struct RandomField {
    pub seed: u32,
}

impl Default for RandomField {
    fn default() -> Self {
        Self { seed: 12_345 }
    }
}

impl RandomField {
    /// The value for point number `index`.
    #[must_use]
    pub fn value(self, index: u32) -> f32 {
        let state = ((u64::from(self.seed) << 32) ^ u64::from(index)).wrapping_add(0x9E37_79B9_7F4A_7C15);
        (crate::effector::splitmix(state) >> 40) as f32 / (1u64 << 24) as f32
    }
}

/// Which noise a Noise field reads.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Hash)]
pub enum NoiseType {
    /// The Displace deformer's fractal value noise.
    Value,
    /// Perlin-style gradient noise.
    #[default]
    Gradient,
}

impl NoiseType {
    pub const ALL: [Self; 2] = [Self::Value, Self::Gradient];

    #[must_use]
    pub const fn label(self) -> &'static str {
        match self {
            Self::Value => "Value",
            Self::Gradient => "Gradient",
        }
    }
}

/// Where a Noise field's noise is fixed.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Hash)]
pub enum NoiseSpace {
    /// It moves with the field.
    #[default]
    Field,
    /// It stays in the world; points move through it.
    World,
}

impl NoiseSpace {
    pub const ALL: [Self; 2] = [Self::Field, Self::World];

    #[must_use]
    pub const fn label(self) -> &'static str {
        match self {
            Self::Field => "Field",
            Self::World => "World",
        }
    }
}

/// A Noise field's settings.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct NoiseField {
    pub noise: NoiseType,
    pub space: NoiseSpace,
    /// The size of one noise cell (cm).
    pub scale: f32,
    /// Stretches the noise along each axis (1 = 100 %).
    pub relative: Vec3,
    pub octaves: u32,
    /// Noise cells per second the noise moves through (it "boils").
    pub speed: f32,
    pub seed: u32,
}

impl Default for NoiseField {
    fn default() -> Self {
        Self {
            noise: NoiseType::Gradient,
            space: NoiseSpace::Field,
            scale: 100.0,
            relative: Vec3::ONE,
            octaves: 3,
            speed: 0.0,
            seed: 0,
        }
    }
}

impl NoiseField {
    /// The smallest cell (cm).
    pub const MIN_SCALE: f32 = 0.01;

    /// The value at `point` (its space) at `time` seconds.
    #[must_use]
    pub fn value(&self, point: Vec3, time: f32) -> f32 {
        let cell = (self.relative.abs() * self.scale.abs()).max(Vec3::splat(Self::MIN_SCALE));
        let q = point / cell + Vec3::splat(time * self.speed);
        match self.noise {
            NoiseType::Value => noise::value(q, self.octaves, self.seed),
            NoiseType::Gradient => noise::gradient(q, self.octaves, self.seed),
        }
    }
}

/// A Formula field's settings.
#[derive(Clone, Debug, PartialEq)]
pub struct FormulaField {
    /// Checked against [`FORMULA_VARIABLES`].
    pub formula: Formula,
    /// The variable `f`.
    pub frequency: f32,
}

impl FormulaField {
    /// The formula a new Formula field shows (ours).
    pub const DEFAULT: &'static str = "0.5 + 0.5 * sin(x / 50 + t * 2)";

    /// `source` checked against the field's variables.
    #[must_use]
    pub fn new(source: &str) -> Self {
        Self {
            formula: Formula::new(source, &FORMULA_VARIABLES),
            frequency: 1.0,
        }
    }
}

impl Default for FormulaField {
    fn default() -> Self {
        Self::new(Self::DEFAULT)
    }
}

/// How a Picture field finds a point's place in its picture.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Hash)]
pub enum PictureProjection {
    /// Onto its XY plane: the picture covers the size, centred, +Y up.
    #[default]
    Flat,
    /// Round its Y axis: u by the angle, v down the size's height.
    Cylindrical,
    /// From its centre: u by the angle round Y, v from the top to the bottom.
    Spherical,
}

impl PictureProjection {
    pub const ALL: [Self; 3] = [Self::Flat, Self::Cylindrical, Self::Spherical];

    #[must_use]
    pub const fn label(self) -> &'static str {
        match self {
            Self::Flat => "Flat",
            Self::Cylindrical => "Cylindrical",
            Self::Spherical => "Spherical",
        }
    }
}

/// A decoded grey picture compared by identity (the same picture), so
/// comparing fields stays cheap.
#[derive(Clone, Debug)]
pub struct SharedGrey(pub Arc<GreyPicture>);

impl PartialEq for SharedGrey {
    fn eq(&self, other: &Self) -> bool {
        Arc::ptr_eq(&self.0, &other.0)
    }
}

/// A Picture field: a texture's brightness by a projection in its space.
/// Its picture is handed in by evaluation (the field object names the
/// texture); without one the value is 0.
#[derive(Clone, Debug, PartialEq)]
pub struct PictureField {
    pub projection: PictureProjection,
    /// The picture's extent (cm): Flat's width and height, Cylindrical's
    /// height (X unused).
    pub size: Vec2,
    pub tiling: Vec2,
    pub offset: Vec2,
    pub picture: Option<SharedGrey>,
}

impl Default for PictureField {
    fn default() -> Self {
        Self {
            projection: PictureProjection::Flat,
            size: Vec2::splat(200.0),
            tiling: Vec2::ONE,
            offset: Vec2::ZERO,
            picture: None,
        }
    }
}

impl PictureField {
    /// The point's place in the picture (u right, v down), before tiling.
    #[must_use]
    pub fn uv(&self, p: Vec3) -> Vec2 {
        let size = self.size.abs().max(Vec2::splat(1e-4));
        let around = || ((-p.z).atan2(p.x) / TAU).rem_euclid(1.0);
        match self.projection {
            PictureProjection::Flat => Vec2::new(p.x / size.x + 0.5, 0.5 - p.y / size.y),
            PictureProjection::Cylindrical => Vec2::new(around(), 0.5 - p.y / size.y),
            PictureProjection::Spherical => {
                let length = p.length();
                let down = if length > 0.0 {
                    (p.y / length).clamp(-1.0, 1.0).acos() / std::f32::consts::PI
                } else {
                    0.5
                };
                Vec2::new(around(), down)
            }
        }
    }

    /// The picture's brightness at `p` (its space); 0 without a picture.
    #[must_use]
    pub fn value(&self, p: Vec3) -> f32 {
        let Some(picture) = &self.picture else { return 0.0 };
        if !p.is_finite() {
            return 0.0;
        }
        let uv = self.uv(p) * self.tiling + self.offset;
        picture.0.sample(uv - uv.floor()).clamp(0.0, 1.0)
    }
}

/// Where a field's value comes from.
#[derive(Clone, Debug, PartialEq)]
pub enum FieldKind {
    Shape(ShapeField),
    Random(RandomField),
    Noise(NoiseField),
    Formula(FormulaField),
    /// Only as a field object: its picture comes from the texture it names.
    Picture(PictureField),
}

impl FieldKind {
    /// Its name, for menus and default object names.
    #[must_use]
    pub const fn label(&self) -> &'static str {
        match self {
            Self::Shape(s) => s.shape.label(),
            Self::Random(_) => "Random",
            Self::Noise(_) => "Noise",
            Self::Formula(_) => "Formula",
            Self::Picture(_) => "Picture",
        }
    }
}

/// How a remap shapes values into steps or a curve.
#[derive(Clone, Debug, Default, PartialEq)]
pub enum Contour {
    #[default]
    None,
    /// Rounded down to this many steps (at least 2).
    Steps(u32),
    /// Through a curve: points (input, output) in 0 – 1, sorted by input,
    /// joined by straight lines.
    Curve(Arc<[Vec2]>),
}

impl Contour {
    /// The labels of the Contour menu, in order.
    pub const LABELS: [&'static str; 3] = ["None", "Steps", "Curve"];

    fn apply(&self, v: f32) -> f32 {
        match self {
            Self::None => v,
            Self::Steps(steps) => {
                let n = (*steps).max(2) as f32;
                ((v * n).floor() / (n - 1.0)).min(1.0)
            }
            Self::Curve(points) => {
                let Some(first) = points.first() else { return v };
                if v <= first.x {
                    return first.y;
                }
                for pair in points.windows(2) {
                    let (a, b) = (pair[0], pair[1]);
                    if v <= b.x {
                        let t = if b.x > a.x { (v - a.x) / (b.x - a.x) } else { 1.0 };
                        return a.y + (b.y - a.y) * t;
                    }
                }
                points.last().map_or(v, |p| p.y)
            }
        }
    }
}

/// Remapping: a field's raw value turned into the value it gives.
#[derive(Clone, Debug, PartialEq)]
pub struct Remap {
    pub enabled: bool,
    /// Multiplies the result (1 = 100 %; any value).
    pub strength: f32,
    pub invert: bool,
    /// Raise the input's low end / lower its high end (0 – 1).
    pub inner_offset: f32,
    pub outer_offset: f32,
    /// The output range the 0 – 1 value is stretched onto.
    pub min: f32,
    pub max: f32,
    pub clamp_min: bool,
    pub clamp_max: bool,
    pub contour: Contour,
}

impl Default for Remap {
    fn default() -> Self {
        Self {
            enabled: true,
            strength: 1.0,
            invert: false,
            inner_offset: 0.0,
            outer_offset: 0.0,
            min: 0.0,
            max: 1.0,
            clamp_min: true,
            clamp_max: true,
            contour: Contour::None,
        }
    }
}

impl Remap {
    /// It changes no value in 0 – 1 (off, or the defaults): sampling skips it.
    #[must_use]
    pub fn is_identity(&self) -> bool {
        !self.enabled || *self == Self::default()
    }

    /// `v` remapped. The defaults change nothing (exactly).
    #[must_use]
    pub fn apply(&self, v: f32) -> f32 {
        if !self.enabled {
            return v;
        }
        let mut v = if self.invert { 1.0 - v } else { v };
        let (low, high) = (
            self.outer_offset.clamp(0.0, 1.0),
            1.0 - self.inner_offset.clamp(0.0, 1.0),
        );
        if low != 0.0 || high != 1.0 {
            v = if high > low {
                ((v - low) / (high - low)).clamp(0.0, 1.0)
            } else if v >= low {
                1.0
            } else {
                0.0
            };
        }
        v = self.contour.apply(v);
        if self.min != 0.0 || self.max != 1.0 {
            v = self.min + (self.max - self.min) * v;
        }
        let (lo, hi) = (self.min.min(self.max), self.min.max(self.max));
        if self.clamp_min {
            v = v.max(lo);
        }
        if self.clamp_max {
            v = v.min(hi);
        }
        if self.strength != 1.0 {
            v *= self.strength;
        }
        if v.is_finite() { v } else { 0.0 }
    }
}

/// A field: where its value comes from, and its remapping.
#[derive(Clone, Debug, PartialEq)]
pub struct Field {
    pub kind: FieldKind,
    pub remap: Remap,
}

impl Field {
    /// A field of `kind` with the default remapping.
    #[must_use]
    pub fn new(kind: FieldKind) -> Self {
        Self {
            kind,
            remap: Remap::default(),
        }
    }

    /// A shape field at its defaults.
    #[must_use]
    pub fn shape(shape: Shape) -> Self {
        Self::new(FieldKind::Shape(ShapeField::of(shape)))
    }

    /// Reads the world rather than its own space (a World-space noise): its
    /// owner gives it world points.
    #[must_use]
    pub const fn in_world(&self) -> bool {
        matches!(
            self.kind,
            FieldKind::Noise(NoiseField {
                space: NoiseSpace::World,
                ..
            })
        )
    }

    /// Its value changes with time by itself (a moving noise, a formula of
    /// `t` or `frame`): its user evaluates every frame.
    #[must_use]
    pub fn reads_time(&self) -> bool {
        match &self.kind {
            FieldKind::Noise(noise) => noise.speed != 0.0,
            FieldKind::Formula(formula) => formula.formula.program().is_ok_and(|p| p.uses(7) || p.uses(8)),
            FieldKind::Shape(_) | FieldKind::Random(_) | FieldKind::Picture(_) => false,
        }
    }

    /// What the viewport draws, in the field's space: its shape's outline,
    /// or for a source a box of 100 cm (to see and pick it).
    #[must_use]
    pub fn lines(&self) -> Polyline {
        match &self.kind {
            FieldKind::Shape(shape) => shape.lines(),
            FieldKind::Picture(picture) if picture.projection == PictureProjection::Flat => {
                // The picture's frame and a mark at its top.
                let h = picture.size.abs() * 0.5;
                let mut lines = Polyline::default();
                push_run(
                    &mut lines,
                    [
                        Vec3::new(-h.x, -h.y, 0.0),
                        Vec3::new(h.x, -h.y, 0.0),
                        Vec3::new(h.x, h.y, 0.0),
                        Vec3::new(-h.x, h.y, 0.0),
                    ],
                    true,
                );
                push_run(
                    &mut lines,
                    [
                        Vec3::new(-h.x * 0.2, h.y, 0.0),
                        Vec3::new(0.0, h.y * 1.15, 0.0),
                        Vec3::new(h.x * 0.2, h.y, 0.0),
                    ],
                    false,
                );
                lines
            }
            FieldKind::Random(_) | FieldKind::Noise(_) | FieldKind::Formula(_) | FieldKind::Picture(_) => {
                let mut lines = Polyline::default();
                push_box(&mut lines, Vec3::splat(-50.0), Vec3::splat(50.0));
                lines
            }
        }
    }
}

/// A layer that changes the value of the layers below it.
#[derive(Clone, Debug, PartialEq)]
pub enum Modifier {
    /// A constant (0 – 1).
    Solid(f32),
    /// The value held between a minimum and a maximum.
    Clamp { min: f32, max: f32 },
    /// The value remapped.
    Remap(Remap),
    /// Rounded down to steps (at least 2).
    Quantize(u32),
    /// 1 − the value.
    Invert,
    /// The value below following its own earlier values (step 18.8: needs
    /// the history; without one, the value below).
    Delay(crate::follow::Follow),
    /// The larger of the value below and the last frame's value less the
    /// rate (a share per second): it jumps up and fades down (step 18.8).
    Decay(f32),
}

impl Modifier {
    /// The labels of the Add Modifier menu, in [`Modifier::defaults`] order.
    pub const LABELS: [&'static str; 7] = ["Solid", "Clamp", "Remap", "Quantize", "Invert", "Delay", "Decay"];

    /// Each modifier at its defaults, in menu order.
    #[must_use]
    pub fn defaults() -> [Self; 7] {
        [
            Self::Solid(1.0),
            Self::Clamp { min: 0.0, max: 1.0 },
            Self::Remap(Remap::default()),
            Self::Quantize(4),
            Self::Invert,
            Self::Delay(crate::follow::Follow::default()),
            Self::Decay(0.5),
        ]
    }

    /// Needs the values of the frame before (Delay, Decay).
    #[must_use]
    pub const fn remembers(&self) -> bool {
        matches!(self, Self::Delay(_) | Self::Decay(_))
    }

    #[must_use]
    pub const fn label(&self) -> &'static str {
        match self {
            Self::Solid(_) => "Solid",
            Self::Clamp { .. } => "Clamp",
            Self::Remap(_) => "Remap",
            Self::Quantize(_) => "Quantize",
            Self::Invert => "Invert",
            Self::Delay(_) => "Delay",
            Self::Decay(_) => "Decay",
        }
    }

    fn apply(&self, below: f32) -> f32 {
        match self {
            Self::Solid(v) => *v,
            Self::Clamp { min, max } => below.max(min.min(*max)).min(min.max(*max)),
            Self::Remap(remap) => remap.apply(below),
            Self::Quantize(steps) => Contour::Steps(*steps).apply(below),
            Self::Invert => 1.0 - below,
            Self::Delay(_) | Self::Decay(_) => below,
        }
    }

    /// A remembering modifier's value at one point: from the value `below`
    /// now, its own `previous` value and velocity (none: the first frame),
    /// `dt` seconds on. The new value and velocity.
    #[must_use]
    pub fn remember(&self, below: f32, previous: Option<(f32, f32)>, dt: f32) -> (f32, f32) {
        let Some((value, velocity)) = previous else {
            return (below, 0.0);
        };
        match self {
            Self::Delay(follow) => follow.step_scalar(value, velocity, below, dt),
            Self::Decay(rate) => (below.max(value - rate.max(0.0) * dt.max(0.0)), 0.0),
            Self::Solid(_) | Self::Clamp { .. } | Self::Remap(_) | Self::Quantize(_) | Self::Invert => {
                (self.apply(below), 0.0)
            }
        }
    }
}

/// How a layer's value `v` combines with the value below it `b`.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Hash)]
pub enum Blend {
    /// `v`: covers what lies below.
    #[default]
    Normal,
    Add,
    Subtract,
    Multiply,
    Max,
    Min,
    /// `1 − (1 − b)(1 − v)`.
    Screen,
    /// Multiply below the middle, Screen above it.
    Overlay,
}

impl Blend {
    pub const ALL: [Self; 8] = [
        Self::Normal,
        Self::Add,
        Self::Subtract,
        Self::Multiply,
        Self::Max,
        Self::Min,
        Self::Screen,
        Self::Overlay,
    ];

    #[must_use]
    pub const fn label(self) -> &'static str {
        match self {
            Self::Normal => "Normal",
            Self::Add => "Add",
            Self::Subtract => "Subtract",
            Self::Multiply => "Multiply",
            Self::Max => "Max",
            Self::Min => "Min",
            Self::Screen => "Screen",
            Self::Overlay => "Overlay",
        }
    }

    /// `b` and `v` blended at `opacity` (0 – 1): `b + (r − b) × opacity`,
    /// exactly `r` at full opacity.
    #[must_use]
    pub fn apply(self, b: f32, v: f32, opacity: f32) -> f32 {
        let r = match self {
            Self::Normal => v,
            Self::Add => b + v,
            Self::Subtract => b - v,
            Self::Multiply => b * v,
            Self::Max => b.max(v),
            Self::Min => b.min(v),
            Self::Screen => 1.0 - (1.0 - b) * (1.0 - v),
            Self::Overlay => {
                if b < 0.5 {
                    2.0 * b * v
                } else {
                    1.0 - 2.0 * (1.0 - b) * (1.0 - v)
                }
            }
        };
        if opacity >= 1.0 {
            r
        } else {
            let o = opacity.max(0.0);
            b + (r - b) * o
        }
    }
}

/// What a layer is.
#[derive(Clone, Debug, PartialEq)]
pub enum LayerSource<R> {
    /// A field object, by its owner's reference (a dangling one does nothing).
    Object(R),
    /// A field of the list's own, placed at the owner's origin (what a 1.3
    /// effector's falloff became).
    Inline(Field),
    Modifier(Modifier),
    /// A Vertex Map of the object being sampled, by its name (step 18.3):
    /// its weight at each point (an object without it: 1 everywhere).
    Map(String),
}

/// One layer of a field list.
#[derive(Clone, Debug, PartialEq)]
pub struct FieldLayer<R> {
    pub source: LayerSource<R>,
    pub blend: Blend,
    /// 0 – 1.
    pub opacity: f32,
    pub enabled: bool,
}

impl<R> FieldLayer<R> {
    /// A layer of `source`, enabled, at full opacity, with `blend`.
    #[must_use]
    pub const fn new(source: LayerSource<R>, blend: Blend) -> Self {
        Self {
            source,
            blend,
            opacity: 1.0,
            enabled: true,
        }
    }

    /// Its name in the list: the field's or the modifier's (an object layer
    /// is named after its object by the owner).
    #[must_use]
    pub const fn label(&self) -> Option<&'static str> {
        match &self.source {
            LayerSource::Object(_) => None,
            LayerSource::Inline(field) => Some(field.kind.label()),
            LayerSource::Modifier(modifier) => Some(modifier.label()),
            LayerSource::Map(_) => Some("Vertex Map"),
        }
    }
}

/// Layers, evaluated from the first (the bottom) to the last (the top).
/// An empty list — or one whose layers are all off — is 1 everywhere.
#[derive(Clone, Debug, PartialEq)]
pub struct FieldList<R> {
    pub layers: Vec<FieldLayer<R>>,
}

impl<R> Default for FieldList<R> {
    fn default() -> Self {
        Self { layers: Vec::new() }
    }
}

impl<R> FieldList<R> {
    /// A list of one inline field (Normal, full opacity).
    #[must_use]
    pub fn inline(field: Field) -> Self {
        Self {
            layers: vec![FieldLayer::new(LayerSource::Inline(field), Blend::Normal)],
        }
    }

    /// The blending a layer added on top gets: Normal for the first, Add
    /// after (ours).
    #[must_use]
    pub fn next_blend(&self) -> Blend {
        if self.layers.is_empty() {
            Blend::Normal
        } else {
            Blend::Add
        }
    }

    /// Every field object it refers to.
    pub fn objects(&self) -> impl Iterator<Item = &R> {
        self.layers.iter().filter_map(|l| match &l.source {
            LayerSource::Object(r) => Some(r),
            LayerSource::Inline(_) | LayerSource::Modifier(_) | LayerSource::Map(_) => None,
        })
    }

    /// The first inline shape (a 1.3 falloff's place: its size is the
    /// effector's animated Size).
    pub fn first_shape_mut(&mut self) -> Option<&mut ShapeField> {
        self.layers.iter_mut().find_map(|l| match &mut l.source {
            LayerSource::Inline(Field {
                kind: FieldKind::Shape(shape),
                ..
            }) => Some(shape),
            _ => None,
        })
    }

    /// The same list with its references mapped (`None`: the layer is
    /// dropped).
    pub fn map_refs<S>(&self, mut map: impl FnMut(&R) -> Option<S>) -> FieldList<S> {
        FieldList {
            layers: self
                .layers
                .iter()
                .filter_map(|l| {
                    let source = match &l.source {
                        LayerSource::Object(r) => LayerSource::Object(map(r)?),
                        LayerSource::Inline(field) => LayerSource::Inline(field.clone()),
                        LayerSource::Modifier(m) => LayerSource::Modifier(m.clone()),
                        LayerSource::Map(name) => LayerSource::Map(name.clone()),
                    };
                    Some(FieldLayer {
                        source,
                        blend: l.blend,
                        opacity: l.opacity,
                        enabled: l.enabled,
                    })
                })
                .collect(),
        }
    }
}

/// A layer ready to sample: its field (with the matrix from the sampled
/// space into the field's; `None`: the same space) or its modifier.
#[derive(Clone, Debug, PartialEq)]
pub enum ResolvedSource {
    Field(Field, Option<Mat4>),
    Modifier(Modifier),
    /// A weight per point by its number (a stored Vertex Map; 0 past its
    /// end).
    Weights(crate::chunked::Chunked<f32>),
    /// Another list (a Vertex Map made by fields), with the matrix from the
    /// sampled space into its own.
    List(Arc<[Resolved]>, Option<Mat4>),
    /// A remembering modifier (Delay, Decay) with its values and velocities
    /// of the frame before by point (none: the first frame) and the time
    /// since; its new values are kept in [`Scratch::memories`].
    Memory {
        modifier: Modifier,
        previous: Option<Arc<[(f32, f32)]>>,
        dt: f32,
    },
    /// 1 for the points whose numbers are in the set, else 0 (a Cloner's
    /// Clone Selection, step 18.4).
    Selection(Arc<crate::BitSet>),
}

/// A layer ready to sample (enabled; disabled and dangling ones are left out).
#[derive(Clone, Debug, PartialEq)]
pub struct Resolved {
    pub source: ResolvedSource,
    pub blend: Blend,
    pub opacity: f32,
}

/// What every sampled point shares.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct Context<'a> {
    /// How many points there are in all (the formula's `count`).
    pub count: u32,
    /// Seconds (the formula's `t`, a noise's motion).
    pub time: f32,
    pub frame: f32,
    /// Each point's UV by its number (a clone's, step 18.4: the formula's `u`
    /// and `v`); empty: 0.
    pub uvs: &'a [Vec2],
}

/// Buffers [`sample`] reuses.
#[derive(Clone, Debug, Default)]
pub struct Scratch {
    layer: Vec<f32>,
    stack: Vec<f32>,
    /// Each Memory layer's new values and velocities by point, in the
    /// list's order, from the last [`sample`].
    pub memories: Vec<Vec<(f32, f32)>>,
}

/// The value of `layers` (bottom first) at each of `points` (the sampled
/// space; point `i` is number `i`) into `values`, clamped to 0 – 1.
/// No layers: 1 everywhere.
pub fn sample(
    layers: &[Resolved],
    points: &[Vec3],
    context: Context<'_>,
    values: &mut Vec<f32>,
    scratch: &mut Scratch,
) {
    values.clear();
    if layers.is_empty() {
        values.resize(points.len(), 1.0);
        return;
    }
    values.resize(points.len(), 0.0);
    let Scratch { layer, stack, memories } = scratch;
    memories.clear();
    for resolved in layers {
        layer.clear();
        match &resolved.source {
            ResolvedSource::Field(field, to_local) => {
                field_values(field, *to_local, points, values, context, layer, stack);
            }
            ResolvedSource::Modifier(modifier) => layer.extend(values.iter().map(|&b| modifier.apply(b))),
            ResolvedSource::Weights(weights) => layer.extend((0..points.len()).map(|i| {
                weights
                    .get(i)
                    .copied()
                    .filter(|w| w.is_finite())
                    .unwrap_or(0.0)
                    .clamp(0.0, 1.0)
            })),
            ResolvedSource::Memory { modifier, previous, dt } => {
                let mut kept = Vec::with_capacity(points.len());
                for (i, &below) in values.iter().enumerate() {
                    let before = previous.as_ref().and_then(|p| p.get(i)).copied();
                    let (value, velocity) = modifier.remember(below, before, *dt);
                    layer.push(value);
                    kept.push((value, velocity));
                }
                memories.push(kept);
            }
            ResolvedSource::Selection(set) => {
                layer.extend((0..points.len()).map(|i| if set.contains(i) { 1.0 } else { 0.0 }));
            }
            ResolvedSource::List(inner, to_local) => {
                // A map made by fields: its own list at the same points (in
                // its space); allocates, as it is sampled only when a
                // deformed mesh is built again.
                let moved: Vec<Vec3> = match to_local {
                    Some(m) => points.iter().map(|&p| m.transform_point3(p)).collect(),
                    None => points.to_vec(),
                };
                let mut own = Vec::with_capacity(points.len());
                sample(inner, &moved, context, &mut own, &mut Scratch::default());
                layer.extend_from_slice(&own);
            }
        }
        for (b, &v) in values.iter_mut().zip(layer.iter()) {
            *b = resolved.blend.apply(*b, v, resolved.opacity);
        }
    }
    for v in values.iter_mut() {
        *v = if v.is_finite() { v.clamp(0.0, 1.0) } else { 0.0 };
    }
}

/// `field`'s remapped value at each point into `out` (`below`: the values so
/// far, for a formula's `value`).
fn field_values(
    field: &Field,
    to_local: Option<Mat4>,
    points: &[Vec3],
    below: &[f32],
    context: Context<'_>,
    out: &mut Vec<f32>,
    stack: &mut Vec<f32>,
) {
    let local = |p: Vec3| to_local.map_or(p, |m| m.transform_point3(p));
    let remap = &field.remap;
    match &field.kind {
        // Shapes give 0 – 1, which an identity remap leaves as it is.
        FieldKind::Shape(shape) if remap.is_identity() => match to_local {
            None => out.extend(points.iter().map(|&p| shape.value(p))),
            Some(m) => out.extend(points.iter().map(|&p| shape.value(m.transform_point3(p)))),
        },
        FieldKind::Shape(shape) => out.extend(points.iter().map(|&p| remap.apply(shape.value(local(p))))),
        FieldKind::Random(random) => {
            out.extend((0..points.len()).map(|i| remap.apply(random.value(u32::try_from(i).unwrap_or(u32::MAX)))))
        }
        FieldKind::Noise(noise) if remap.is_identity() => {
            out.extend(points.iter().map(|&p| noise.value(local(p), context.time)));
        }
        FieldKind::Noise(noise) => {
            out.extend(points.iter().map(|&p| remap.apply(noise.value(local(p), context.time))));
        }
        FieldKind::Picture(picture) => out.extend(points.iter().map(|&p| remap.apply(picture.value(local(p))))),
        FieldKind::Formula(formula) => {
            let Ok(program) = formula.formula.program() else {
                out.resize(points.len(), remap.apply(0.0));
                return;
            };
            for (i, &p) in points.iter().enumerate() {
                let q = local(p);
                let uv = context.uvs.get(i).copied().unwrap_or(Vec2::ZERO);
                let values = [
                    q.x,
                    q.y,
                    q.z,
                    uv.x,
                    uv.y,
                    i as f32,
                    context.count as f32,
                    context.time,
                    context.frame,
                    below.get(i).copied().unwrap_or(0.0),
                    formula.frequency,
                ];
                out.push(remap.apply(program.run(&values, stack)));
            }
        }
    }
}

/// Appends one run of points to `lines`.
pub(crate) fn push_run(lines: &mut Polyline, points: impl IntoIterator<Item = Vec3>, closed: bool) {
    let start = lines.points.len();
    lines.points.extend(points);
    let count = u32::try_from(lines.points.len() - start).unwrap_or(u32::MAX);
    lines.segments.push(Segment { count, closed });
}

/// A closed ellipse around `centre` with half-axes `a` and `b`.
fn push_ring(lines: &mut Polyline, centre: Vec3, a: Vec3, b: Vec3) {
    const STEPS: usize = 48;
    let ring = (0..STEPS).map(|i| {
        let t = i as f32 / STEPS as f32 * TAU;
        centre + a * t.cos() + b * t.sin()
    });
    push_run(lines, ring, true);
}

/// An arrow from `from` to `to`, its barbs in the XZ plane.
pub(crate) fn push_arrow(lines: &mut Polyline, from: Vec3, to: Vec3, width: f32) {
    push_run(lines, [from, to], false);
    let barb = (to - from).length().min(width) * 0.2;
    push_run(
        lines,
        [to + Vec3::new(-barb, 0.0, -barb), to, to + Vec3::new(barb, 0.0, -barb)],
        false,
    );
}

/// The twelve edges of the box from `min` to `max`.
pub(crate) fn push_box(lines: &mut Polyline, min: Vec3, max: Vec3) {
    let corner = |i: u8| {
        Vec3::new(
            if i & 1 == 0 { min.x } else { max.x },
            if i & 2 == 0 { min.y } else { max.y },
            if i & 4 == 0 { min.z } else { max.z },
        )
    };
    for (a, b) in [
        (0, 1),
        (2, 3),
        (4, 5),
        (6, 7),
        (0, 2),
        (1, 3),
        (4, 6),
        (5, 7),
        (0, 4),
        (1, 5),
        (2, 6),
        (3, 7),
    ] {
        push_run(lines, [corner(a), corner(b)], false);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn sphere(size: f32) -> ShapeField {
        ShapeField {
            size: Vec3::splat(size),
            ..ShapeField::of(Shape::Sphere)
        }
    }

    fn inline(field: Field, blend: Blend) -> Resolved {
        Resolved {
            source: ResolvedSource::Field(field, None),
            blend,
            opacity: 1.0,
        }
    }

    fn run(layers: &[Resolved], points: &[Vec3]) -> Vec<f32> {
        let mut values = Vec::new();
        sample(layers, points, Context::default(), &mut values, &mut Scratch::default());
        values
    }

    #[test]
    fn each_shape_is_full_inside_and_empty_outside() {
        for shape in Shape::ALL {
            // A Radial of a quarter turn (a whole one has no outside).
            let field = ShapeField {
                end: TAU / 4.0,
                ..ShapeField::of(shape)
            };
            let inside = match shape {
                Shape::Linear => Vec3::Z * 150.0,
                Shape::Cone => Vec3::new(0.0, -99.0, 0.0),
                Shape::Torus => Vec3::X * 100.0,
                Shape::Radial => Vec3::new(1e-3, 0.0, -1.0),
                Shape::Sphere | Shape::Box | Shape::Cylinder => Vec3::ZERO,
            };
            let outside = match shape {
                Shape::Linear => Vec3::Z * -150.0,
                Shape::Torus => Vec3::ZERO,
                Shape::Radial => Vec3::new(-1.0, 0.0, 0.0),
                _ => Vec3::splat(500.0),
            };
            assert!(field.value(inside) > 0.99, "{shape:?} inside: {}", field.value(inside));
            assert_eq!(field.value(outside), 0.0, "{shape:?} outside");
            assert_eq!(field.value(Vec3::NAN), 0.0, "{shape:?} on NaN");
            assert!(!field.lines().points.is_empty(), "{shape:?} draws");
        }
        // The sphere's edge and halfway.
        let s = sphere(200.0);
        assert_eq!(s.value(Vec3::X * 100.0), 0.0);
        assert!((s.value(Vec3::X * 50.0) - 0.5).abs() < 1e-6);
        let hard = ShapeField { fade: 0.0, ..s };
        assert_eq!(hard.value(Vec3::X * 99.0), 1.0);
        assert_eq!(hard.value(Vec3::X * 101.0), 0.0);
        // A Radial sweep of a quarter turn: halfway at 45°.
        let radial = ShapeField {
            end: TAU / 4.0,
            interpolation: Interpolation::Linear,
            ..ShapeField::of(Shape::Radial)
        };
        let at45 = Vec3::new(1.0, 0.0, -1.0);
        assert!((radial.value(at45) - 0.5).abs() < 1e-5);
        assert_eq!(radial.value(Vec3::new(-1.0, 0.0, 0.0)), 0.0);
    }

    #[test]
    fn a_1_3_falloff_converted_gives_exactly_its_weight() {
        use crate::effector::{Falloff, FalloffShape};
        for shape in [FalloffShape::Sphere, FalloffShape::Box, FalloffShape::Linear] {
            for soft in [0.0, 0.3, 0.5, 1.0] {
                let falloff = Falloff {
                    shape,
                    size: Vec3::new(200.0, 120.0, 340.0),
                    soft,
                };
                let list = falloff.to_fields::<()>();
                let [layer] = list.layers.as_slice() else { panic!() };
                let LayerSource::Inline(field) = &layer.source else {
                    panic!()
                };
                let resolved = [inline(field.clone(), layer.blend)];
                let points: Vec<Vec3> = (0..300u16)
                    .map(|i| {
                        let k = f32::from(i);
                        Vec3::new((k * 0.7).sin() * 150.0, (k * 0.3).cos() * 90.0, k - 150.0)
                    })
                    .collect();
                let values = run(&resolved, &points);
                for (p, v) in points.iter().zip(values) {
                    assert_eq!(v, falloff.weight(*p), "{shape:?} soft {soft} at {p}");
                }
            }
        }
        assert!(
            Falloff::default().to_fields::<()>().layers.is_empty(),
            "Infinite: empty"
        );
    }

    #[test]
    fn blend_modes_follow_their_formulas() {
        let (b, v) = (0.25f32, 0.6f32);
        let close = |blend: Blend, want: f32| {
            let got = blend.apply(b, v, 1.0);
            assert!((got - want).abs() < 1e-6, "{blend:?}: {got} ≠ {want}");
        };
        close(Blend::Normal, v);
        close(Blend::Add, b + v);
        close(Blend::Subtract, b - v);
        close(Blend::Multiply, b * v);
        close(Blend::Max, v);
        close(Blend::Min, b);
        close(Blend::Screen, 1.0 - 0.75 * 0.4);
        close(Blend::Overlay, 2.0 * b * v);
        assert!((Blend::Overlay.apply(0.75, 0.6, 1.0) - (1.0 - 2.0 * 0.25 * 0.4)).abs() < 1e-6);
        assert!((Blend::Normal.apply(0.2, 1.0, 0.5) - 0.6).abs() < 1e-6, "opacity mixes");
        assert_eq!(Blend::Add.apply(0.2, 1.0, 0.0), 0.2, "no opacity: nothing");
    }

    #[test]
    fn lists_stack_from_the_bottom() {
        let points = [Vec3::ZERO, Vec3::X * 50.0, Vec3::X * 500.0];
        assert_eq!(run(&[], &points), [1.0; 3], "empty: everywhere");
        let one = inline(Field::new(FieldKind::Shape(sphere(200.0))), Blend::Normal);
        assert_eq!(run(std::slice::from_ref(&one), &points)[2], 0.0);
        // Multiply by nothing removes what lay below.
        let zero = Resolved {
            source: ResolvedSource::Modifier(Modifier::Solid(0.0)),
            blend: Blend::Multiply,
            opacity: 1.0,
        };
        assert_eq!(run(&[one.clone(), zero], &points), [0.0; 3]);
        // A Normal layer at full opacity covers everything.
        let full = Resolved {
            source: ResolvedSource::Modifier(Modifier::Solid(0.3)),
            blend: Blend::Normal,
            opacity: 1.0,
        };
        assert_eq!(run(&[one.clone(), full], &points), [0.3; 3]);
        // Two spheres added, clamped at 1; inverted.
        let values = run(
            &[
                one.clone(),
                inline(Field::new(FieldKind::Shape(sphere(200.0))), Blend::Add),
            ],
            &points,
        );
        assert_eq!(values[0], 1.0);
        assert!((values[1] - 1.0).abs() < 1e-6);
        let inverted = Resolved {
            source: ResolvedSource::Modifier(Modifier::Invert),
            blend: Blend::Normal,
            opacity: 1.0,
        };
        assert_eq!(run(&[one, inverted], &points), [0.0, 0.5, 1.0]);
        // A field object elsewhere: its matrix moves it.
        let moved = Resolved {
            source: ResolvedSource::Field(
                Field::new(FieldKind::Shape(sphere(200.0))),
                Some(Mat4::from_translation(Vec3::X * -500.0)),
            ),
            blend: Blend::Normal,
            opacity: 1.0,
        };
        assert_eq!(run(&[moved], &points), [0.0, 0.0, 1.0]);
    }

    #[test]
    fn remapping_reshapes_values() {
        assert_eq!(Remap::default().apply(0.37), 0.37, "the defaults change nothing");
        assert!(Remap::default().is_identity());
        assert!(
            Remap {
                enabled: false,
                invert: true,
                ..Remap::default()
            }
            .is_identity()
        );
        assert!(
            !Remap {
                invert: true,
                ..Remap::default()
            }
            .is_identity()
        );
        let r = |remap: Remap, v: f32| remap.apply(v);
        assert_eq!(
            r(
                Remap {
                    invert: true,
                    ..Remap::default()
                },
                0.25
            ),
            0.75
        );
        assert_eq!(
            r(
                Remap {
                    strength: 0.5,
                    ..Remap::default()
                },
                0.8
            ),
            0.4
        );
        let offsets = Remap {
            inner_offset: 0.25,
            outer_offset: 0.25,
            ..Remap::default()
        };
        assert_eq!(r(offsets.clone(), 0.2), 0.0);
        assert_eq!(r(offsets.clone(), 0.5), 0.5);
        assert_eq!(r(offsets, 0.8), 1.0);
        let range = Remap {
            min: 0.2,
            max: 0.6,
            ..Remap::default()
        };
        assert!((r(range, 0.5) - 0.4).abs() < 1e-6);
        let open = Remap {
            min: 0.0,
            max: 2.0,
            clamp_max: false,
            ..Remap::default()
        };
        assert_eq!(r(open, 1.0), 2.0);
        assert_eq!(
            r(
                Remap {
                    contour: Contour::Steps(4),
                    ..Remap::default()
                },
                0.6
            ),
            2.0 / 3.0
        );
        assert_eq!(
            r(
                Remap {
                    contour: Contour::Steps(4),
                    ..Remap::default()
                },
                1.0
            ),
            1.0
        );
        let curve = Contour::Curve(Arc::from([Vec2::new(0.0, 1.0), Vec2::new(1.0, 0.0)]));
        assert!(
            (r(
                Remap {
                    contour: curve,
                    ..Remap::default()
                },
                0.25
            ) - 0.75)
                .abs()
                < 1e-6
        );
        assert_eq!(
            r(
                Remap {
                    enabled: false,
                    invert: true,
                    ..Remap::default()
                },
                0.1
            ),
            0.1
        );
    }

    #[test]
    fn sources_give_their_values() {
        let random = RandomField::default();
        assert_eq!(random.value(3), random.value(3), "by number");
        assert_ne!(random.value(3), random.value(4));
        assert_ne!(random.value(3), RandomField { seed: 1 }.value(3));
        let values = run(
            &[inline(Field::new(FieldKind::Random(random)), Blend::Normal)],
            &[Vec3::ZERO, Vec3::ONE, Vec3::X],
        );
        assert!(values.iter().all(|v| (0.0..1.0).contains(v)));
        assert_eq!(values[1], random.value(1));

        let noise = NoiseField {
            noise: NoiseType::Value,
            scale: 50.0,
            ..NoiseField::default()
        };
        assert_eq!(
            noise.value(Vec3::new(30.0, 0.0, 0.0), 0.0),
            noise::value(Vec3::new(0.6, 0.0, 0.0), 3, 0)
        );
        let moving = NoiseField { speed: 1.0, ..noise };
        assert_ne!(moving.value(Vec3::ONE, 0.0), moving.value(Vec3::ONE, 0.5), "it boils");

        let formula = FormulaField::new("index / count + value * 0");
        let mut values = Vec::new();
        let context = Context {
            count: 4,
            ..Context::default()
        };
        sample(
            &[inline(Field::new(FieldKind::Formula(formula)), Blend::Normal)],
            &[Vec3::ZERO; 4],
            context,
            &mut values,
            &mut Scratch::default(),
        );
        assert_eq!(values, [0.0, 0.25, 0.5, 0.75]);
        let broken = FormulaField::new("x +");
        assert!(broken.formula.error().is_some());
        assert_eq!(
            run(
                &[inline(Field::new(FieldKind::Formula(broken)), Blend::Normal)],
                &[Vec3::ONE]
            ),
            [0.0]
        );
        assert!(
            FormulaField::default().formula.error().is_none(),
            "the default formula runs"
        );
    }

    #[test]
    fn a_picture_field_reads_its_picture_by_its_projection() {
        // A 2 × 1 picture: dark left, bright right.
        let grey = GreyPicture {
            width: 2,
            height: 1,
            values: Arc::from([0.0f32, 1.0]),
            colours: Arc::from([]),
        };
        let mut picture = PictureField::default();
        assert_eq!(picture.value(Vec3::ZERO), 0.0, "no picture: nothing");
        picture.picture = Some(SharedGrey(Arc::new(grey)));
        assert!(picture.value(Vec3::new(-50.0, 0.0, 0.0)) < 0.01, "the left half");
        assert!(picture.value(Vec3::new(50.0, 0.0, 0.0)) > 0.99, "the right half");
        assert_eq!(
            picture.uv(Vec3::new(0.0, 100.0, 0.0)),
            Vec2::new(0.5, 0.0),
            "+Y is the top"
        );
        let spherical = PictureField {
            projection: PictureProjection::Spherical,
            ..picture.clone()
        };
        assert_eq!(spherical.uv(Vec3::Y).y, 0.0);
        assert_eq!(spherical.uv(-Vec3::Y).y, 1.0);
        assert!(
            (PictureField {
                projection: PictureProjection::Cylindrical,
                ..picture.clone()
            }
            .uv(Vec3::X)
            .x)
                .abs()
                < 1e-6
        );
        assert_eq!(picture.clone(), picture, "equal by the same picture");
        assert!(!Field::new(FieldKind::Picture(picture)).lines().points.is_empty());
    }

    #[test]
    fn sampling_reuses_its_buffers() {
        let layers = [
            inline(Field::new(FieldKind::Shape(sphere(300.0))), Blend::Normal),
            inline(Field::shape(Shape::Box), Blend::Max),
            inline(Field::new(FieldKind::Noise(NoiseField::default())), Blend::Multiply),
            inline(Field::new(FieldKind::Formula(FormulaField::default())), Blend::Add),
        ];
        let points: Vec<Vec3> = (0..1000u16).map(|i| Vec3::splat(f32::from(i) - 500.0)).collect();
        let (mut values, mut scratch) = (Vec::new(), Scratch::default());
        sample(&layers, &points, Context::default(), &mut values, &mut scratch);
        let capacities = (values.capacity(), scratch.layer.capacity(), scratch.stack.capacity());
        for frame in 0..10u8 {
            let context = Context {
                time: f32::from(frame) / 30.0,
                ..Context::default()
            };
            sample(&layers, &points, context, &mut values, &mut scratch);
            assert_eq!(
                (values.capacity(), scratch.layer.capacity(), scratch.stack.capacity()),
                capacities
            );
        }
        assert!(values.iter().all(|v| (0.0..=1.0).contains(v)));
    }

    #[test]
    fn weights_and_nested_lists_are_layers() {
        let weights = Resolved {
            source: ResolvedSource::Weights(vec![0.25f32, 2.0, f32::NAN].into()),
            blend: Blend::Normal,
            opacity: 1.0,
        };
        assert_eq!(
            run(&[weights], &[Vec3::ZERO; 4]),
            [0.25, 1.0, 0.0, 0.0],
            "clamped, 0 past the end"
        );
        let inner: Arc<[Resolved]> = Arc::from([inline(Field::shape(Shape::Sphere), Blend::Normal)]);
        let nested = Resolved {
            source: ResolvedSource::List(inner, Some(Mat4::from_translation(Vec3::X * 1000.0))),
            blend: Blend::Normal,
            opacity: 1.0,
        };
        assert_eq!(
            run(&[nested], &[Vec3::ZERO, Vec3::X * -1000.0]),
            [0.0, 1.0],
            "in its own space"
        );
    }

    #[test]
    fn references_map_and_drop() {
        let list = FieldList {
            layers: vec![
                FieldLayer::new(LayerSource::Object(1u32), Blend::Normal),
                FieldLayer::new(LayerSource::Object(2u32), Blend::Add),
                FieldLayer::new(LayerSource::Modifier(Modifier::Invert), Blend::Normal),
            ],
        };
        assert_eq!(list.objects().copied().collect::<Vec<_>>(), [1, 2]);
        let mapped = list.map_refs(|r| (*r == 2).then_some("two"));
        assert_eq!(mapped.layers.len(), 2);
        assert_eq!(mapped.objects().copied().collect::<Vec<_>>(), ["two"]);
        assert_eq!(list.next_blend(), Blend::Add);
        assert_eq!(FieldList::<u32>::default().next_blend(), Blend::Normal);
    }
}
