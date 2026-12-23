//! Effectors (see `docs/reference/mograph-effectors.md`): how a Plain or Random
//! effector changes a clone's placement and colour. Where it works is a
//! field list (`crate::field`, step 18.2) its owner keeps beside it; the
//! single built-in [`Falloff`] of Grid4D 1.3 is kept only to be read from
//! older files and turned into one ([`Falloff::to_fields`]).

use glam::{EulerRot, Mat4, Quat, Vec3};

use crate::{
    field::{Field, FieldKind, FieldList, Interpolation, Shape, ShapeField, push_run},
    spline::Polyline,
};

/// The shape of the region an effector works in, in its own space.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Hash)]
pub enum FalloffShape {
    /// Everywhere, fully.
    #[default]
    Infinite,
    /// Inside an ellipsoid of the size.
    Sphere,
    /// Inside a box of the size.
    Box,
    /// From nothing on the −Z side of the size to fully on its +Z side.
    Linear,
}

impl FalloffShape {
    pub const ALL: [Self; 4] = [Self::Infinite, Self::Sphere, Self::Box, Self::Linear];

    #[must_use]
    pub const fn label(self) -> &'static str {
        match self {
            Self::Infinite => "Infinite",
            Self::Sphere => "Sphere",
            Self::Box => "Box",
            Self::Linear => "Linear",
        }
    }
}

/// Where a Grid4D 1.3 effector worked, and how its edge faded: read from
/// version 6 files and turned into a field list.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Falloff {
    pub shape: FalloffShape,
    /// The shape's extent (cm).
    pub size: Vec3,
    /// How much of the way in from the edge fades (0 – 1; 0: a hard edge).
    pub soft: f32,
}

impl Default for Falloff {
    fn default() -> Self {
        Self {
            shape: FalloffShape::Infinite,
            size: Vec3::splat(200.0),
            soft: 0.5,
        }
    }
}

impl Falloff {
    /// How strongly the effector works at `point` (its own space): 1 inside,
    /// 0 outside, smoothly between across the soft edge.
    #[must_use]
    pub fn weight(&self, point: Vec3) -> f32 {
        let half = (self.size.abs() * 0.5).max(Vec3::splat(1e-4));
        // How far out, as a fraction of the way to the edge (1: on it).
        let out = match self.shape {
            FalloffShape::Infinite => return 1.0,
            FalloffShape::Sphere => (point / half).length(),
            FalloffShape::Box => (point / half).abs().max_element(),
            FalloffShape::Linear => return smoothstep((point.z / half.z + 1.0) * 0.5),
        };
        let soft = self.soft.clamp(0.0, 1.0);
        if soft <= 0.0 {
            return if out <= 1.0 { 1.0 } else { 0.0 };
        }
        smoothstep((1.0 - out) / soft)
    }

    /// The same falloff as a field list: nothing for Infinite (an empty
    /// list works everywhere), else one inline shape whose value is exactly
    /// [`Falloff::weight`].
    #[must_use]
    pub fn to_fields<R>(&self) -> FieldList<R> {
        let shape = match self.shape {
            FalloffShape::Infinite => return FieldList::default(),
            FalloffShape::Sphere => Shape::Sphere,
            FalloffShape::Box => Shape::Box,
            FalloffShape::Linear => Shape::Linear,
        };
        FieldList::inline(Field::new(FieldKind::Shape(ShapeField {
            shape,
            size: self.size,
            fade: self.soft,
            interpolation: Interpolation::Smooth,
            ..ShapeField::default()
        })))
    }
}

/// What an effector does to the clones it reaches.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Effector {
    /// 1.0 = 100 %.
    pub strength: f32,
    pub use_position: bool,
    /// Moved along the clone's own axes (cm).
    pub position: Vec3,
    pub use_scale: bool,
    /// Scale change (0.5: 50 % bigger).
    pub scale: Vec3,
    /// The same scale change on every axis (`scale.x`).
    pub uniform_scale: bool,
    pub use_rotation: bool,
    /// HPB (radians).
    pub rotation: Vec3,
    /// Colours the clones: the effector's colour (Plain) or a random one
    /// (Random), blended by how strongly it works.
    pub use_color: bool,
    pub color: [f32; 3],
    /// Random: the seed of each clone's values.
    pub seed: u32,
    /// Added to each clone's weight, times how strongly the effector works
    /// there (step 18.4; 0: weights untouched).
    pub weight: f32,
    /// Hides or shows the clones it works on at more than half strength.
    pub visibility: Visibility,
}

/// What an effector does to its clones' visibility (step 18.4,
/// `docs/reference/mograph-cloner-2.md`).
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Hash)]
pub enum Visibility {
    /// Leaves it.
    #[default]
    Unchanged,
    /// Hides the clones it works on at more than 50 %.
    Hide,
    /// Shows them again.
    Show,
}

impl Visibility {
    pub const ALL: [Self; 3] = [Self::Unchanged, Self::Hide, Self::Show];

    #[must_use]
    pub const fn label(self) -> &'static str {
        match self {
            Self::Unchanged => "Unchanged",
            Self::Hide => "Hide",
            Self::Show => "Show",
        }
    }

    /// A clone's visibility after an effector working at `amount` on it.
    #[must_use]
    pub fn apply(self, visible: bool, amount: f32) -> bool {
        match self {
            Self::Hide if amount > 0.5 => false,
            Self::Show if amount > 0.5 => true,
            Self::Unchanged | Self::Hide | Self::Show => visible,
        }
    }
}

impl Effector {
    /// A Plain effector's defaults (ours: the clones lifted 100 cm).
    #[must_use]
    pub fn plain() -> Self {
        Self {
            strength: 1.0,
            use_position: true,
            position: Vec3::new(0.0, 100.0, 0.0),
            use_scale: false,
            scale: Vec3::ZERO,
            uniform_scale: false,
            use_rotation: false,
            rotation: Vec3::ZERO,
            use_color: false,
            color: [1.0, 0.3, 0.2],
            seed: 12_345,
            weight: 0.0,
            visibility: Visibility::Unchanged,
        }
    }

    /// A Random effector's defaults (ours: up to 50 cm each way).
    #[must_use]
    pub fn random() -> Self {
        Self {
            position: Vec3::splat(50.0),
            ..Self::plain()
        }
    }

    /// The change for one clone, `amount` being how strongly the effector works
    /// there (strength × falloff) and `random` its random factors in −1 … 1
    /// (Plain: all 1): a matrix to apply in the clone's own space.
    #[must_use]
    pub fn offset(&self, amount: f32, random: &Randoms) -> Mat4 {
        let position = if self.use_position {
            self.position * random.position * amount
        } else {
            Vec3::ZERO
        };
        let rotation = if self.use_rotation {
            self.rotation * random.rotation * amount
        } else {
            Vec3::ZERO
        };
        let scale = if !self.use_scale {
            Vec3::ONE
        } else if self.uniform_scale {
            Vec3::splat(1.0 + self.scale.x * random.uniform * amount)
        } else {
            Vec3::ONE + self.scale * random.scale * amount
        };
        Mat4::from_scale_rotation_translation(
            scale,
            Quat::from_euler(EulerRot::YXZ, rotation.x, rotation.y, rotation.z),
            position,
        )
    }

    /// What the viewport draws: a small cross at the effector's origin (so
    /// one that works everywhere can be seen and picked; its owner adds its
    /// inline fields' outlines).
    #[must_use]
    pub fn lines(&self) -> Polyline {
        let mut lines = Polyline::default();
        for axis in [Vec3::X, Vec3::Y, Vec3::Z] {
            push_run(&mut lines, [axis * -25.0, axis * 25.0], false);
        }
        lines
    }

    /// The colour a clone is blended towards.
    #[must_use]
    pub const fn tint(&self, random: &Randoms) -> [f32; 3] {
        match random.color {
            Some(color) => color,
            None => self.color,
        }
    }
}

/// One clone's random factors from a Random effector (Plain: [`Randoms::NONE`]).
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Randoms {
    pub position: Vec3,
    pub rotation: Vec3,
    pub scale: Vec3,
    pub uniform: f32,
    /// A random colour (Random only).
    pub color: Option<[f32; 3]>,
}

impl Randoms {
    /// Every factor 1: the effector's values as they are.
    pub const NONE: Self = Self {
        position: Vec3::ONE,
        rotation: Vec3::ONE,
        scale: Vec3::ONE,
        uniform: 1.0,
        color: None,
    };

    /// Clone `index`'s factors for `seed`: each in −1 … 1, the colour's
    /// channels in 0 … 1, the same every time.
    #[must_use]
    pub fn of(seed: u32, index: u32) -> Self {
        let mut state = (u64::from(seed) << 32) ^ u64::from(index);
        let mut next = || {
            state = state.wrapping_add(0x9E37_79B9_7F4A_7C15);
            // 24 random bits → 0 … 1.
            (splitmix(state) >> 40) as f32 / (1u64 << 24) as f32
        };
        let mut signed = || next() * 2.0 - 1.0;
        let position = Vec3::new(signed(), signed(), signed());
        let rotation = Vec3::new(signed(), signed(), signed());
        let scale = Vec3::new(signed(), signed(), signed());
        let uniform = signed();
        let color = [next(), next(), next()];
        Self {
            position,
            rotation,
            scale,
            uniform,
            color: Some(color),
        }
    }
}

/// 0 below 0, 1 above 1, smooth between.
fn smoothstep(t: f32) -> f32 {
    let t = t.clamp(0.0, 1.0);
    t * t * (3.0 - 2.0 * t)
}

/// SplitMix64's finaliser.
pub(crate) const fn splitmix(mut z: u64) -> u64 {
    z = (z ^ (z >> 30)).wrapping_mul(0xBF58_476D_1CE4_E5B9);
    z = (z ^ (z >> 27)).wrapping_mul(0x94D0_49BB_1331_11EB);
    z ^ (z >> 31)
}

// ---------------------------------------------------------------------------
// Effectors 2 (step 18.5, `docs/reference/mograph-effectors-2.md`): the
// settings of the nine new effectors beside the shared [`Effector`] ones,
// and the maths each adds. Links to other objects are the scene's business.

/// The channel of its picture a Picture effector reads.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Hash)]
pub enum PictureChannel {
    #[default]
    Luminance,
    Red,
    Green,
    Blue,
    Alpha,
}

impl PictureChannel {
    pub const ALL: [Self; 5] = [Self::Luminance, Self::Red, Self::Green, Self::Blue, Self::Alpha];

    #[must_use]
    pub const fn label(self) -> &'static str {
        match self {
            Self::Luminance => "Luminance",
            Self::Red => "Red",
            Self::Green => "Green",
            Self::Blue => "Blue",
            Self::Alpha => "Alpha",
        }
    }

    /// The channel of a linear RGBA colour.
    #[must_use]
    pub fn of(self, rgba: [f32; 4]) -> f32 {
        match self {
            Self::Luminance => 0.2126 * rgba[0] + 0.7152 * rgba[1] + 0.0722 * rgba[2],
            Self::Red => rgba[0],
            Self::Green => rgba[1],
            Self::Blue => rgba[2],
            Self::Alpha => rgba[3],
        }
    }
}

/// Where a Picture effector reads its picture for a clone.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Hash)]
pub enum PictureMapping {
    /// At the clone's UV (its place in the Cloner's layout).
    #[default]
    Uv,
    /// Projected straight down the effector's Z onto its XY plane, the
    /// picture covering [`PictureEffector::size`] centred on it.
    Flat,
}

impl PictureMapping {
    pub const ALL: [Self; 2] = [Self::Uv, Self::Flat];

    #[must_use]
    pub const fn label(self) -> &'static str {
        match self {
            Self::Uv => "UV",
            Self::Flat => "Flat",
        }
    }
}

/// A Picture effector's own settings.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct PictureEffector {
    pub mapping: PictureMapping,
    pub channel: PictureChannel,
    /// Flat: the picture's width and height in the effector's space (cm).
    pub size: glam::Vec2,
    /// The clones take the picture's colour (as strongly as it works).
    pub use_picture_color: bool,
}

impl Default for PictureEffector {
    fn default() -> Self {
        Self {
            mapping: PictureMapping::Uv,
            channel: PictureChannel::Luminance,
            size: glam::Vec2::splat(400.0),
            use_picture_color: true,
        }
    }
}

impl PictureEffector {
    /// Where a clone at `local` (in the effector's space) with layout UV `uv`
    /// reads the picture.
    #[must_use]
    pub fn uv(&self, local: Vec3, uv: glam::Vec2) -> glam::Vec2 {
        match self.mapping {
            PictureMapping::Uv => uv,
            PictureMapping::Flat => {
                let size = self.size.max(glam::Vec2::splat(1e-3));
                // u right along X, v down: Y up the picture.
                glam::Vec2::new(local.x / size.x + 0.5, 0.5 - local.y / size.y)
            }
        }
    }
}

/// A Step effector's own settings: clone `i` of `n` works at `curve(i / (n −
/// 1))`.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct StepEffector {
    pub curve: Interpolation,
    /// From the last clone to the first instead.
    pub reverse: bool,
}

impl StepEffector {
    /// How strongly it works on clone `index` of `count`.
    #[must_use]
    pub fn value(&self, index: usize, count: usize) -> f32 {
        let t = if count > 1 {
            index as f32 / (count - 1) as f32
        } else {
            0.0
        };
        self.curve.apply(if self.reverse { 1.0 - t } else { t })
    }
}

/// The world axis a Look At effector keeps each clone's Y towards.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Hash)]
pub enum LookUp {
    #[default]
    Y,
    Z,
}

impl LookUp {
    pub const ALL: [Self; 2] = [Self::Y, Self::Z];

    #[must_use]
    pub const fn label(self) -> &'static str {
        match self {
            Self::Y => "Y",
            Self::Z => "Z",
        }
    }
}

/// A Look At effector's own settings.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct LookAt {
    pub up: LookUp,
    /// The clone's −Z points at the target (else its +Z).
    pub reverse: bool,
}

impl LookAt {
    /// The turn that points a clone at `from` towards `target` (its Z, or
    /// −Z reversed), its Y towards the up axis; `None` when they meet.
    #[must_use]
    pub fn rotation(&self, from: Vec3, target: Vec3) -> Option<Quat> {
        let mut z = (target - from).normalize_or_zero();
        if z == Vec3::ZERO {
            return None;
        }
        if self.reverse {
            z = -z;
        }
        let up = match self.up {
            LookUp::Y => Vec3::Y,
            LookUp::Z => Vec3::Z,
        };
        let mut x = up.cross(z).normalize_or_zero();
        if x == Vec3::ZERO {
            x = z.any_orthonormal_vector();
        }
        let y = z.cross(x);
        Some(Quat::from_mat3(&glam::Mat3::from_cols(x, y, z)).normalize())
    }
}

/// What a Spacing effector does to clones that are too close.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Hash)]
pub enum SpacingMode {
    /// Pushes them apart.
    #[default]
    Push,
    /// Shrinks them until they would touch.
    Scale,
    /// Hides the later of each pair.
    Hide,
}

impl SpacingMode {
    pub const ALL: [Self; 3] = [Self::Push, Self::Scale, Self::Hide];

    #[must_use]
    pub const fn label(self) -> &'static str {
        match self {
            Self::Push => "Push",
            Self::Scale => "Scale",
            Self::Hide => "Hide",
        }
    }
}

/// A Spacing effector's own settings (see [`crate::spacing`]).
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Spacing {
    pub mode: SpacingMode,
    /// Each clone's room: clones closer than twice it are too close (cm).
    pub radius: f32,
    /// Push: passes.
    pub iterations: u32,
}

impl Default for Spacing {
    fn default() -> Self {
        Self {
            mode: SpacingMode::Push,
            radius: 25.0,
            iterations: 10,
        }
    }
}

impl Spacing {
    /// Most passes (each looks at every clone's neighbours).
    pub const MAX_ITERATIONS: u32 = 100;
}

/// A Volume effector's own settings.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Volume {
    /// Works on the clones outside the object (else inside).
    pub outside: bool,
}

/// How an Along Spline effector picks where on the spline a clone goes.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Hash)]
pub enum AlongMode {
    /// Clone `i` of `n` at `i / (n − 1)` of the way.
    #[default]
    ByIndex,
    /// At the field list's value (the clone then goes all the way there).
    ByValue,
}

impl AlongMode {
    pub const ALL: [Self; 2] = [Self::ByIndex, Self::ByValue];

    #[must_use]
    pub const fn label(self) -> &'static str {
        match self {
            Self::ByIndex => "By Index",
            Self::ByValue => "By Value",
        }
    }
}

/// An Along Spline effector's own settings.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct AlongSplineEffector {
    pub mode: AlongMode,
    /// The part of the spline used (shares of its length, 0 – 1).
    pub start: f32,
    pub end: f32,
    /// Each clone's Z along the spline, its Y up.
    pub align: bool,
}

impl Default for AlongSplineEffector {
    fn default() -> Self {
        Self {
            mode: AlongMode::ByIndex,
            start: 0.0,
            end: 1.0,
            align: true,
        }
    }
}

impl AlongSplineEffector {
    /// The share of the spline's length clone `index` of `count` goes to
    /// (`value`: its field list's, for By Value).
    #[must_use]
    pub fn share(&self, index: usize, count: usize, value: f32) -> f32 {
        let t = match self.mode {
            AlongMode::ByIndex if count > 1 => index as f32 / (count - 1) as f32,
            AlongMode::ByIndex => 0.0,
            AlongMode::ByValue => value,
        };
        let (start, end) = (self.start.clamp(0.0, 1.0), self.end.clamp(0.0, 1.0));
        start + (end - start) * t.clamp(0.0, 1.0)
    }
}

/// What a Copy From effector takes from its source's clones.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Hash)]
pub enum CopyMode {
    #[default]
    Placement,
    PlacementAndColor,
}

impl CopyMode {
    pub const ALL: [Self; 2] = [Self::Placement, Self::PlacementAndColor];

    #[must_use]
    pub const fn label(self) -> &'static str {
        match self {
            Self::Placement => "Placement",
            Self::PlacementAndColor => "Placement and Color",
        }
    }
}

/// A Copy From effector's own settings.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct CopyFrom {
    pub mode: CopyMode,
    /// Clone `i` takes the source's clone `i + offset` (wrapping round the
    /// source's count).
    pub offset: i32,
}

impl CopyFrom {
    /// The source clone clone `index` takes, of the source's `count`.
    #[must_use]
    pub fn source(&self, index: usize, count: usize) -> Option<usize> {
        let count = i64::try_from(count).ok().filter(|&c| c > 0)?;
        let at = i64::try_from(index).ok()? + i64::from(self.offset);
        usize::try_from(at.rem_euclid(count)).ok()
    }
}

/// A placement's scale, turn and position. A clone shrunk to nothing has no
/// turn of its own (`None`): what it was turned by cannot be told any more.
#[must_use]
pub fn placement_parts(placement: Mat4) -> (Vec3, Option<Quat>, Vec3) {
    let (scale, turn, position) = placement.to_scale_rotation_translation();
    if scale.is_finite() && scale.abs().min_element() > 1e-12 && turn.is_finite() {
        return (scale, Some(turn), position);
    }
    let length = |axis: glam::Vec4| axis.truncate().length();
    let scale = Vec3::new(
        length(placement.x_axis),
        length(placement.y_axis),
        length(placement.z_axis),
    );
    (scale, None, placement.w_axis.truncate())
}

/// `from` moved towards `to` by `amount` (0: `from`, 1: `to`): position and
/// scale in a straight line, the turn along the shortest arc (one of no size
/// takes the other's turn).
#[must_use]
pub fn blend_placement(from: Mat4, to: Mat4, amount: f32) -> Mat4 {
    if amount == 0.0 {
        return from;
    }
    let (s0, r0, t0) = placement_parts(from);
    let (s1, r1, t1) = placement_parts(to);
    let (r0, r1) = (r0.or(r1).unwrap_or_default(), r1.or(r0).unwrap_or_default());
    let r1 = if r0.dot(r1) < 0.0 { -r1 } else { r1 };
    Mat4::from_scale_rotation_translation(
        s0.lerp(s1, amount),
        r0.slerp(r1, amount.clamp(0.0, 1.0)).normalize(),
        t0.lerp(t1, amount),
    )
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_placement_of_no_size_takes_the_others_turn() {
        let turn = Quat::from_rotation_y(1.0);
        let shown = Mat4::from_scale_rotation_translation(Vec3::splat(2.0), turn, Vec3::X * 10.0);
        let nothing = Mat4::from_scale_rotation_translation(Vec3::ZERO, Quat::IDENTITY, Vec3::ZERO);
        assert_eq!(placement_parts(nothing), (Vec3::ZERO, None, Vec3::ZERO));
        let flat = Mat4::from_scale(Vec3::new(3.0, 0.0, 1.0));
        assert_eq!(placement_parts(flat), (Vec3::new(3.0, 0.0, 1.0), None, Vec3::ZERO));
        let half = Mat4::from_scale_rotation_translation(Vec3::ONE, turn, Vec3::X * 5.0);
        assert!(blend_placement(nothing, shown, 0.5).abs_diff_eq(half, 1e-5));
        assert!(blend_placement(shown, nothing, 0.5).abs_diff_eq(half, 1e-5));
        assert!(blend_placement(nothing, nothing, 0.5).is_finite());
    }

    #[test]
    fn falloffs_are_full_inside_empty_outside_and_soft_between() {
        let sphere = Falloff {
            shape: FalloffShape::Sphere,
            size: Vec3::splat(200.0),
            soft: 0.5,
        };
        assert_eq!(sphere.weight(Vec3::ZERO), 1.0);
        assert_eq!(sphere.weight(Vec3::X * 40.0), 1.0, "inside the soft edge");
        let edge = sphere.weight(Vec3::X * 75.0);
        assert!(edge > 0.0 && edge < 1.0, "{edge}");
        assert_eq!(sphere.weight(Vec3::X * 120.0), 0.0);
        let hard = Falloff {
            shape: FalloffShape::Box,
            soft: 0.0,
            ..sphere
        };
        assert_eq!(hard.weight(Vec3::new(99.0, 99.0, 0.0)), 1.0, "a box's corner is inside");
        assert_eq!(hard.weight(Vec3::new(101.0, 0.0, 0.0)), 0.0);
        let linear = Falloff {
            shape: FalloffShape::Linear,
            ..sphere
        };
        assert_eq!(linear.weight(Vec3::Z * -100.0), 0.0);
        assert_eq!(linear.weight(Vec3::Z * 100.0), 1.0);
        assert!((linear.weight(Vec3::ZERO) - 0.5).abs() < 1e-6);
        assert_eq!(Falloff::default().weight(Vec3::splat(1e6)), 1.0, "Infinite");
    }

    #[test]
    fn plain_offsets_scale_with_the_amount_and_random_varies_per_clone() {
        let plain = Effector {
            use_scale: true,
            scale: Vec3::splat(1.0),
            uniform_scale: true,
            ..Effector::plain()
        };
        let half = plain.offset(0.5, &Randoms::NONE);
        assert_eq!(half.w_axis.truncate(), Vec3::new(0.0, 50.0, 0.0));
        let (scale, _, _) = half.to_scale_rotation_translation();
        assert!(scale.abs_diff_eq(Vec3::splat(1.5), 1e-5));
        assert_eq!(plain.offset(0.0, &Randoms::NONE), Mat4::IDENTITY);

        let random = Effector::random();
        let (a, b) = (Randoms::of(random.seed, 0), Randoms::of(random.seed, 1));
        assert_eq!(a, Randoms::of(random.seed, 0), "repeatable");
        assert_ne!(a, b, "per clone");
        assert_ne!(a, Randoms::of(random.seed + 1, 0), "per seed");
        let moved = random.offset(1.0, &a).w_axis.truncate();
        assert!(moved.abs().max_element() <= 50.0 && moved != Vec3::ZERO, "{moved}");
        let all = (0..200).map(|i| Randoms::of(7, i));
        assert!(all.clone().all(|r| r.position.abs().max_element() <= 1.0));
        assert!(all.clone().any(|r| r.position.x < -0.5) && all.clone().any(|r| r.position.x > 0.5));
        assert!(all.flat_map(|r| r.color.unwrap()).all(|c| (0.0..=1.0).contains(&c)));
        assert_eq!(plain.tint(&Randoms::NONE), plain.color);
    }
}
