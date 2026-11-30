//! Cloner layouts (see `docs/reference/mograph-cloner.md` and
//! `mograph-cloner-2.md`): where each clone goes, in the cloner's space, its
//! place in the layout as a UV, and which child it repeats.

use std::f32::consts::TAU;

use glam::{EulerRot, Mat3, Mat4, Quat, Vec2, Vec3};

use crate::{PolyMesh, spline::SplinePlane};

/// How Linear and Grid Array values are read.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Hash)]
pub enum StepMode {
    /// From one clone to the next.
    #[default]
    PerStep,
    /// From the first clone to the last (Grid Array: the whole grid's size).
    EndPoint,
}

impl StepMode {
    pub const ALL: [Self; 2] = [Self::PerStep, Self::EndPoint];

    #[must_use]
    pub const fn label(self) -> &'static str {
        match self {
            Self::PerStep => "Per Step",
            Self::EndPoint => "End Point",
        }
    }
}

/// Clones in a row.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Linear {
    pub count: u32,
    /// Steps skipped at the start (the row begins further along).
    pub offset: u32,
    pub mode: StepMode,
    /// Position change (cm).
    pub position: Vec3,
    /// Rotation change, HPB (radians).
    pub rotation: Vec3,
    /// Scale change (1.0 = 100 %).
    pub scale: Vec3,
}

impl Default for Linear {
    fn default() -> Self {
        Self {
            count: 3,
            offset: 0,
            mode: StepMode::PerStep,
            position: Vec3::new(0.0, 250.0, 0.0),
            rotation: Vec3::ZERO,
            scale: Vec3::ONE,
        }
    }
}

/// Clones on a circle around the cloner.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Radial {
    pub count: u32,
    pub radius: f32,
    pub plane: SplinePlane,
    /// Each clone turned about the circle's axis by its angle.
    pub align: bool,
    /// Radians.
    pub start_angle: f32,
    /// Radians.
    pub end_angle: f32,
    /// Every clone moved along the circle (radians).
    pub offset: f32,
}

impl Default for Radial {
    fn default() -> Self {
        Self {
            count: 6,
            radius: 400.0,
            plane: SplinePlane::XZ,
            align: true,
            start_angle: 0.0,
            end_angle: TAU,
            offset: 0.0,
        }
    }
}

/// Clones in a box-shaped grid, centred on the cloner.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct GridArray {
    /// Clones along X, Y and Z.
    pub count: [u32; 3],
    pub mode: StepMode,
    /// Per Step: the spacing; End Point: the whole grid's size (cm).
    pub size: Vec3,
}

impl Default for GridArray {
    fn default() -> Self {
        Self {
            count: [3, 3, 3],
            mode: StepMode::PerStep,
            size: Vec3::splat(250.0),
        }
    }
}

/// Where on an object Object mode puts the clones.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Hash)]
pub enum Distribution {
    /// On every point.
    #[default]
    Vertex,
    /// On every polygon's centre.
    PolygonCenter,
    /// [`Surface::count`] points scattered over the surface by area (step
    /// 18.4), the same for the same [`Surface::seed`].
    Surface,
}

impl Distribution {
    pub const ALL: [Self; 3] = [Self::Vertex, Self::PolygonCenter, Self::Surface];

    #[must_use]
    pub const fn label(self) -> &'static str {
        match self {
            Self::Vertex => "Vertex",
            Self::PolygonCenter => "Polygon Center",
            Self::Surface => "Surface",
        }
    }
}

/// Clones on another object's surface (which object is the scene's business).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Surface {
    pub distribution: Distribution,
    /// Each clone's Y axis turned along the surface's normal there.
    pub align: bool,
    /// [`Distribution::Surface`]: how many clones.
    pub count: u32,
    /// [`Distribution::Surface`]: which points.
    pub seed: u32,
}

impl Default for Surface {
    fn default() -> Self {
        Self {
            distribution: Distribution::Vertex,
            align: true,
            count: 100,
            seed: 1_234_567,
        }
    }
}

/// How Along Spline spreads its clones between Start and End.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Hash)]
pub enum Spread {
    /// Count clones at equal steps of the curve's parameter.
    #[default]
    Count,
    /// One every Step centimetres along the curve.
    Step,
    /// Count clones at equal lengths along the curve.
    Even,
}

impl Spread {
    pub const ALL: [Self; 3] = [Self::Count, Self::Step, Self::Even];

    #[must_use]
    pub const fn label(self) -> &'static str {
        match self {
            Self::Count => "Count",
            Self::Step => "Step",
            Self::Even => "Even",
        }
    }
}

/// Clones along a spline (which spline is the scene's business; step 18.4).
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct AlongSpline {
    pub spread: Spread,
    pub count: u32,
    /// [`Spread::Step`]: centimetres from one clone to the next.
    pub step: f32,
    /// Every clone slid along the curve (a share of it; wraps round a closed
    /// curve, clones past an open one's ends are left out).
    pub offset: f32,
    /// Where the clones begin and end (shares of the curve, 0 – 1).
    pub start: f32,
    pub end: f32,
    /// Each clone's Z axis along the curve, its Y towards the Cloner's Y.
    pub align: bool,
}

impl Default for AlongSpline {
    fn default() -> Self {
        Self {
            spread: Spread::Count,
            count: 10,
            step: 20.0,
            offset: 0.0,
            start: 0.0,
            end: 1.0,
            align: true,
        }
    }
}

/// The outline a Honeycomb's cells are kept inside.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Hash)]
pub enum Form {
    #[default]
    Rectangle,
    /// The ellipse of Width × Height.
    Circle,
}

impl Form {
    pub const ALL: [Self; 2] = [Self::Rectangle, Self::Circle];

    #[must_use]
    pub const fn label(self) -> &'static str {
        match self {
            Self::Rectangle => "Rectangle",
            Self::Circle => "Circle",
        }
    }
}

/// Which lines of a Honeycomb are shifted.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Hash)]
pub enum OffsetDirection {
    /// Every other row (along X).
    #[default]
    Rows,
    /// Every other column (along Z).
    Columns,
}

impl OffsetDirection {
    pub const ALL: [Self; 2] = [Self::Rows, Self::Columns];

    #[must_use]
    pub const fn label(self) -> &'static str {
        match self {
            Self::Rows => "Rows",
            Self::Columns => "Columns",
        }
    }
}

/// Clones in offset rows on the Cloner's XZ plane, centred on it (step 18.4).
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Honeycomb {
    pub form: Form,
    /// Cells along X and along Z.
    pub columns: u32,
    pub rows: u32,
    /// The whole layout's size along X and Z (cm).
    pub width: f32,
    pub height: f32,
    pub direction: OffsetDirection,
    /// How far every other row (or column) is shifted, as a share of a cell.
    pub offset: f32,
}

impl Default for Honeycomb {
    fn default() -> Self {
        Self {
            form: Form::Rectangle,
            columns: 5,
            rows: 5,
            width: 200.0,
            height: 200.0,
            direction: OffsetDirection::Rows,
            offset: 0.5,
        }
    }
}

/// The layout.
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Layout {
    Linear(Linear),
    Radial(Radial),
    Grid(GridArray),
    Object(Surface),
    AlongSpline(AlongSpline),
    Honeycomb(Honeycomb),
}

/// What a layout is laid on, in the cloner's space.
#[derive(Clone, Copy, Debug)]
pub enum Input<'a> {
    None,
    /// Object mode's object: its mesh and the matrix into the cloner's space.
    Surface(&'a PolyMesh, Mat4),
    /// Along Spline's curve: its points (already in the cloner's space) and
    /// whether it closes.
    Curve(&'a [Vec3], bool),
    /// Object mode on a Matrix (step 18.6): its placements, already in the
    /// cloner's space, and their UVs.
    Placements(&'a [Mat4], &'a [Vec2]),
}

/// Buffers [`Cloner::placements`] reuses.
#[derive(Clone, Debug, Default)]
pub struct Scratch {
    normals: Vec<Vec3>,
    point_uvs: Vec<Vec2>,
    lengths: Vec<f32>,
    triangles: Vec<[usize; 3]>,
}

impl Layout {
    /// The labels the Mode menu shows, in order.
    pub const LABELS: [&'static str; 6] = ["Linear", "Radial", "Grid Array", "Object", "Along Spline", "Honeycomb"];

    #[must_use]
    pub const fn label(&self) -> &'static str {
        match self {
            Self::Linear(_) => "Linear",
            Self::Radial(_) => "Radial",
            Self::Grid(_) => "Grid Array",
            Self::Object(_) => "Object",
            Self::AlongSpline(_) => "Along Spline",
            Self::Honeycomb(_) => "Honeycomb",
        }
    }

    #[must_use]
    pub const fn index(&self) -> usize {
        match self {
            Self::Linear(_) => 0,
            Self::Radial(_) => 1,
            Self::Grid(_) => 2,
            Self::Object(_) => 3,
            Self::AlongSpline(_) => 4,
            Self::Honeycomb(_) => 5,
        }
    }

    /// The default layout of mode `index` (see [`Layout::LABELS`]).
    #[must_use]
    pub fn of_index(index: usize) -> Self {
        match index {
            1 => Self::Radial(Radial::default()),
            2 => Self::Grid(GridArray::default()),
            3 => Self::Object(Surface::default()),
            4 => Self::AlongSpline(AlongSpline::default()),
            5 => Self::Honeycomb(Honeycomb::default()),
            _ => Self::Linear(Linear::default()),
        }
    }
}

/// Which child each clone repeats.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Hash)]
pub enum CloneOrder {
    /// The children in turn.
    #[default]
    Iterate,
    /// A child picked at random (by the seed) for each clone.
    Random,
}

impl CloneOrder {
    pub const ALL: [Self; 2] = [Self::Iterate, Self::Random];

    #[must_use]
    pub const fn label(self) -> &'static str {
        match self {
            Self::Iterate => "Iterate",
            Self::Random => "Random",
        }
    }
}

/// A Cloner's settings.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Cloner {
    pub layout: Layout,
    pub clones: CloneOrder,
    pub seed: u32,
    /// The children's own placement is ignored (each clone sits exactly where
    /// the layout puts it); off, it is added on top.
    pub reset_coordinates: bool,
}

impl Default for Cloner {
    fn default() -> Self {
        Self {
            layout: Layout::Linear(Linear::default()),
            clones: CloneOrder::Iterate,
            seed: 1_234_567,
            reset_coordinates: true,
        }
    }
}

impl Cloner {
    /// Most clones per axis and per row or circle; the grid at most this many
    /// in all.
    pub const MAX_COUNT: u32 = 10_000;

    /// How many clones Linear, Radial and Grid Array make (the other layouts
    /// depend on what they are laid on, so 0 here — see
    /// [`Cloner::placements`]).
    #[must_use]
    pub fn count(&self) -> usize {
        let count = match self.layout {
            Layout::Linear(linear) => linear.count,
            Layout::Radial(radial) => radial.count,
            Layout::Grid(grid) => grid
                .count
                .iter()
                .fold(1u32, |n, &c| n.saturating_mul(c))
                .min(Self::MAX_COUNT),
            Layout::Object(_) | Layout::AlongSpline(_) | Layout::Honeycomb(_) => 0,
        };
        usize::try_from(count.min(Self::MAX_COUNT)).unwrap_or(0)
    }

    /// Every clone's placement in the cloner's space into `out`, and its
    /// place in the layout as a UV into `uvs` (0 – 1). Object mode needs
    /// `Input::Surface`, Along Spline `Input::Curve` (without them there are
    /// no clones). At most [`Cloner::MAX_COUNT`]; allocates nothing once the
    /// buffers have grown.
    pub fn placements(&self, input: Input<'_>, scratch: &mut Scratch, out: &mut Vec<Mat4>, uvs: &mut Vec<Vec2>) {
        out.clear();
        uvs.clear();
        match (self.layout, input) {
            (Layout::Object(layout), Input::Surface(mesh, to_cloner)) => {
                surface_placements(mesh, to_cloner, layout, scratch, out, uvs);
            }
            (Layout::Object(_), Input::Placements(placements, layout_uvs)) => {
                let max = Self::MAX_COUNT as usize;
                out.extend(placements.iter().take(max));
                uvs.extend((0..out.len()).map(|i| layout_uvs.get(i).copied().unwrap_or(Vec2::ZERO)));
            }
            (Layout::AlongSpline(layout), Input::Curve(points, closed)) => {
                spline_placements(layout, points, closed, &mut scratch.lengths, out, uvs);
            }
            (Layout::Honeycomb(layout), _) => honeycomb_placements(layout, out, uvs),
            (Layout::Object(_) | Layout::AlongSpline(_), _) => {}
            (Layout::Linear(_) | Layout::Radial(_) | Layout::Grid(_), _) => {
                let n = self.count();
                out.extend((0..n).map(|i| self.matrix(i)));
                uvs.extend((0..n).map(|i| self.uv(i, n)));
            }
        }
    }

    /// Clone `index`'s place in a Linear, Radial or Grid Array layout of `n`
    /// clones: along a row, round a circle, across the grid's X and Z.
    fn uv(&self, index: usize, n: usize) -> Vec2 {
        let share = |i: usize, n: usize| if n > 1 { i as f32 / (n - 1) as f32 } else { 0.0 };
        match self.layout {
            Layout::Linear(_) => Vec2::new(share(index, n), 0.0),
            Layout::Radial(_) => Vec2::new(index as f32 / n.max(1) as f32, 0.0),
            Layout::Grid(grid) => {
                let [nx, ny, nz] = grid.count.map(|c| c.max(1) as usize);
                Vec2::new(share(index % nx, nx), share(index / (nx * ny) % nz, nz))
            }
            Layout::Object(_) | Layout::AlongSpline(_) | Layout::Honeycomb(_) => Vec2::ZERO,
        }
    }

    /// Clone `index`'s placement in the cloner's space (Linear, Radial and Grid
    /// Array; the other layouts' come from [`Cloner::placements`]).
    #[must_use]
    pub fn matrix(&self, index: usize) -> Mat4 {
        let i = index as f32;
        let n = self.count();
        match self.layout {
            Layout::Linear(linear) => {
                // How far along: steps, or the fraction of the way to the end.
                let k = match linear.mode {
                    StepMode::PerStep => i + linear.offset as f32,
                    StepMode::EndPoint => (i + linear.offset as f32) / (n.max(2) - 1) as f32,
                };
                let rotation = linear.rotation * k;
                let scale = match linear.mode {
                    StepMode::PerStep => linear.scale.powf(k),
                    StepMode::EndPoint => Vec3::ONE.lerp(linear.scale, k),
                };
                Mat4::from_scale_rotation_translation(
                    scale,
                    Quat::from_euler(EulerRot::YXZ, rotation.x, rotation.y, rotation.z),
                    linear.position * k,
                )
            }
            Layout::Radial(radial) => {
                let span = radial.end_angle - radial.start_angle;
                // A full circle spaces the clones evenly round it; an arc puts
                // the last one at its end.
                let full = (span.abs() - TAU).abs() < 1e-4 || span.abs() > TAU;
                let steps = if full { n.max(1) } else { n.max(2) - 1 };
                let angle = radial.start_angle + radial.offset + span * i / steps as f32;
                let axis = radial.plane.place(Vec3::Z);
                let position = radial.plane.place(Vec3::new(angle.cos(), angle.sin(), 0.0)) * radial.radius;
                let rotation = if radial.align {
                    Quat::from_axis_angle(axis, angle)
                } else {
                    Quat::IDENTITY
                };
                Mat4::from_rotation_translation(rotation, position)
            }
            Layout::Grid(grid) => {
                let [nx, ny, nz] = grid.count.map(|c| c.max(1) as usize);
                let at = [index % nx, (index / nx) % ny, index / (nx * ny) % nz];
                let mut position = Vec3::ZERO;
                for axis in 0..3 {
                    let count = [nx, ny, nz][axis];
                    let step = match grid.mode {
                        StepMode::PerStep => grid.size[axis],
                        StepMode::EndPoint if count > 1 => grid.size[axis] / (count - 1) as f32,
                        StepMode::EndPoint => 0.0,
                    };
                    position[axis] = (at[axis] as f32 - (count - 1) as f32 * 0.5) * step;
                }
                Mat4::from_translation(position)
            }
            Layout::Object(_) | Layout::AlongSpline(_) | Layout::Honeycomb(_) => Mat4::IDENTITY,
        }
    }

    /// Which of `children` children clone `index` repeats.
    #[must_use]
    pub fn source(&self, index: usize, children: usize) -> usize {
        if children == 0 {
            return 0;
        }
        match self.clones {
            CloneOrder::Iterate => index % children,
            CloneOrder::Random => {
                let hash = mix(u64::from(self.seed) ^ (index as u64).wrapping_mul(0x9E37_79B9_7F4A_7C15));
                usize::try_from(hash % children as u64).unwrap_or(0)
            }
        }
    }
}

/// Object mode: a placement on every point (its normal: the area-weighted
/// mean of its polygons') or polygon centre of `mesh`, or scattered over it by
/// area, taken into the cloner's space by `to_cloner`; each with the mesh's UV
/// there (0 without UVs).
fn surface_placements(
    mesh: &PolyMesh,
    to_cloner: Mat4,
    layout: Surface,
    scratch: &mut Scratch,
    out: &mut Vec<Mat4>,
    uvs: &mut Vec<Vec2>,
) {
    let linear = Mat3::from_mat4(to_cloner);
    let normal_matrix = if linear.determinant().abs() > f32::EPSILON {
        linear.inverse().transpose()
    } else {
        Mat3::IDENTITY
    };
    let place = |point: Vec3, normal: Vec3| {
        let normal = (normal_matrix * normal).normalize_or_zero();
        let rotation = if layout.align && normal != Vec3::ZERO {
            Quat::from_rotation_arc(Vec3::Y, normal)
        } else {
            Quat::IDENTITY
        };
        Mat4::from_rotation_translation(rotation, to_cloner.transform_point3(point))
    };
    let max = usize::try_from(Cloner::MAX_COUNT).unwrap_or(usize::MAX);
    let corner_uvs = mesh.uvs();
    let corner_uv = |corner: usize| corner_uvs.and_then(|u| u.get(corner)).copied().unwrap_or(Vec2::ZERO);
    let Scratch {
        normals,
        point_uvs,
        lengths,
        triangles,
    } = scratch;
    match layout.distribution {
        Distribution::Vertex => {
            normals.clear();
            normals.resize(mesh.point_count(), Vec3::ZERO);
            point_uvs.clear();
            point_uvs.resize(mesh.point_count(), Vec2::ZERO);
            for face in 0..mesh.face_count() {
                let vector = mesh.face_vector(face);
                for (corner, &point) in mesh.corner_range(face).zip(mesh.face(face)) {
                    let Ok(point) = usize::try_from(point) else { continue };
                    if let Some(normal) = normals.get_mut(point) {
                        *normal += vector;
                    }
                    if let Some(uv) = point_uvs.get_mut(point) {
                        *uv = corner_uv(corner);
                    }
                }
            }
            out.extend(
                mesh.points()
                    .iter()
                    .zip(normals.iter())
                    .take(max)
                    .map(|(&point, &normal)| place(point, normal)),
            );
            uvs.extend(point_uvs.iter().take(max));
        }
        Distribution::PolygonCenter => {
            for face in (0..mesh.face_count()).take(max) {
                out.push(place(mesh.face_center(face), mesh.face_normal(face)));
                let range = mesh.corner_range(face);
                let n = range.len().max(1) as f32;
                uvs.push(range.map(corner_uv).sum::<Vec2>() / n);
            }
        }
        Distribution::Surface => {
            // The faces as fans of triangles (by corner), with the running
            // total of their areas to pick one by its share.
            triangles.clear();
            lengths.clear();
            let points = mesh.points();
            let at = |corner: usize| {
                mesh.corner_points()
                    .get(corner)
                    .and_then(|&p| points.get(usize::try_from(p).ok()?))
                    .copied()
                    .unwrap_or(Vec3::ZERO)
            };
            let mut total = 0.0f32;
            for face in 0..mesh.face_count() {
                let range = mesh.corner_range(face);
                for k in range.start + 1..range.end.saturating_sub(1) {
                    let corners = [range.start, k, k + 1];
                    let [a, b, c] = corners.map(at);
                    let area = (b - a).cross(c - a).length() * 0.5;
                    if area.is_finite() && area > 0.0 {
                        total += area;
                        triangles.push(corners);
                        lengths.push(total);
                    }
                }
            }
            if triangles.is_empty() {
                return;
            }
            let count = usize::try_from(layout.count.min(Cloner::MAX_COUNT)).unwrap_or(0);
            for index in 0..count {
                let hash = mix(u64::from(layout.seed) ^ (index as u64).wrapping_mul(0x9E37_79B9_7F4A_7C15));
                let (r0, h1) = (unit(hash), mix(hash));
                let (r1, r2) = (unit(h1), unit(mix(h1)));
                let pick = lengths
                    .partition_point(|&sum| sum <= r0 * total)
                    .min(triangles.len() - 1);
                let corners = triangles[pick];
                let [a, b, c] = corners.map(at);
                // Uniform inside the triangle.
                let s = r1.sqrt();
                let weights = [1.0 - s, s * (1.0 - r2), s * r2];
                let point = a * weights[0] + b * weights[1] + c * weights[2];
                out.push(place(point, (b - a).cross(c - a)));
                uvs.push(
                    corners
                        .iter()
                        .zip(weights)
                        .map(|(&corner, w)| corner_uv(corner) * w)
                        .sum(),
                );
            }
        }
    }
}

/// A number in 0 … 1 (1 excluded) from a hash's top 24 bits.
fn unit(hash: u64) -> f32 {
    u32::try_from(hash >> 40).map_or(0.0, |v| v as f32 / (1u32 << 24) as f32)
}

/// Along Spline: clones on the curve through `points` (closed: the last
/// joined to the first), `lengths` being scratch space. The UV's U is the
/// clone's share of the curve's length.
fn spline_placements(
    layout: AlongSpline,
    points: &[Vec3],
    closed: bool,
    lengths: &mut Vec<f32>,
    out: &mut Vec<Mat4>,
    uvs: &mut Vec<Vec2>,
) {
    let n = points.len();
    if n < 2 {
        return;
    }
    let edges = if closed { n } else { n - 1 };
    lengths.clear();
    lengths.push(0.0);
    let mut total = 0.0f32;
    for e in 0..edges {
        total += (points[(e + 1) % n] - points[e]).length();
        lengths.push(total);
    }
    if !(total.is_finite() && total > 0.0) {
        return;
    }
    let (start, end) = (layout.start.clamp(0.0, 1.0), layout.end.clamp(0.0, 1.0));
    let span = end - start;
    let max = Cloner::MAX_COUNT as usize;
    let count = match layout.spread {
        Spread::Count | Spread::Even => (layout.count as usize).min(max),
        Spread::Step if layout.step > 0.0 && layout.step.is_finite() => {
            let steps = (span.abs() * total / layout.step + 1e-4).floor();
            if steps.is_finite() {
                (steps as usize).saturating_add(1).min(max)
            } else {
                max
            }
        }
        Spread::Step => 1,
    };
    // A full closed loop spaces its clones round it without doubling the
    // first one at the end.
    let whole_loop = closed && (span.abs() - 1.0).abs() < 1e-6;
    let mut up = Vec3::Y;
    for i in 0..count {
        let along = match layout.spread {
            Spread::Step => start + span.signum() * i as f32 * layout.step / total,
            Spread::Count | Spread::Even if whole_loop => start + span * i as f32 / count as f32,
            Spread::Count | Spread::Even if count > 1 => start + span * i as f32 / (count - 1) as f32,
            Spread::Count | Spread::Even => start,
        };
        let mut t = along + layout.offset;
        if closed {
            t = t.rem_euclid(1.0);
        } else if !(-1e-6..=1.0 + 1e-6).contains(&t) {
            continue;
        }
        let t = t.clamp(0.0, 1.0);
        // The edge it falls on and how far along it.
        let (edge, fraction) = match layout.spread {
            Spread::Count => {
                let at = t * edges as f32;
                let edge = (at.floor() as usize).min(edges - 1);
                (edge, at - edge as f32)
            }
            Spread::Step | Spread::Even => {
                let length = t * total;
                let edge = lengths
                    .partition_point(|&l| l <= length)
                    .saturating_sub(1)
                    .min(edges - 1);
                let size = lengths[edge + 1] - lengths[edge];
                (
                    edge,
                    if size > 0.0 {
                        (length - lengths[edge]) / size
                    } else {
                        0.0
                    },
                )
            }
        };
        let (a, b) = (points[edge], points[(edge + 1) % n]);
        let position = a.lerp(b, fraction);
        let rotation = if layout.align {
            let z = (b - a).normalize_or_zero();
            // Y towards the Cloner's Y; where the curve runs along it, the
            // last clone's Y carried over (then any square one).
            let flat = |v: Vec3| (v - z * v.dot(z)).normalize_or_zero();
            let mut y = flat(Vec3::Y);
            if y.length_squared() < 0.5 {
                y = flat(up);
            }
            if y.length_squared() < 0.5 {
                y = z.any_orthonormal_vector();
            }
            up = y;
            if z == Vec3::ZERO {
                Quat::IDENTITY
            } else {
                Quat::from_mat3(&Mat3::from_cols(y.cross(z), y, z))
            }
        } else {
            Quat::IDENTITY
        };
        out.push(Mat4::from_rotation_translation(rotation, position));
        let length = lengths[edge] + (lengths[edge + 1] - lengths[edge]) * fraction;
        uvs.push(Vec2::new(length / total, 0.0));
    }
}

/// The running lengths along the curve through `points` (closed: the last
/// joined to the first) into `lengths` (one more than its edges, from 0);
/// its whole length.
pub fn curve_lengths(points: &[Vec3], closed: bool, lengths: &mut Vec<f32>) -> f32 {
    lengths.clear();
    let n = points.len();
    if n < 2 {
        return 0.0;
    }
    let edges = if closed { n } else { n - 1 };
    lengths.push(0.0);
    let mut total = 0.0f32;
    for e in 0..edges {
        total += (points[(e + 1) % n] - points[e]).length();
        lengths.push(total);
    }
    total
}

/// The point at `share` (0 – 1) of the curve's length and the direction
/// there, from [`curve_lengths`]' `lengths`; `None` for a curve of no
/// length.
#[must_use]
pub fn curve_point(points: &[Vec3], lengths: &[f32], share: f32) -> Option<(Vec3, Vec3)> {
    let n = points.len();
    let total = *lengths.last()?;
    if n < 2 || lengths.len() < 2 || !(total.is_finite() && total > 0.0) {
        return None;
    }
    let edges = lengths.len() - 1;
    let length = share.clamp(0.0, 1.0) * total;
    let edge = lengths
        .partition_point(|&l| l <= length)
        .saturating_sub(1)
        .min(edges - 1);
    let size = lengths[edge + 1] - lengths[edge];
    let fraction = if size > 0.0 {
        (length - lengths[edge]) / size
    } else {
        0.0
    };
    let (a, b) = (points[edge], points[(edge + 1) % n]);
    Some((a.lerp(b, fraction), (b - a).normalize_or_zero()))
}

/// The turn of a clone aligned to a curve running along `tangent`: its Z
/// along it, its Y towards +Y (`up`, the last Y, where the curve runs along
/// Y; then any square one); `up` becomes its Y.
pub fn along_frame(tangent: Vec3, up: &mut Vec3) -> Quat {
    let z = tangent.normalize_or_zero();
    if z == Vec3::ZERO {
        return Quat::IDENTITY;
    }
    let flat = |v: Vec3| (v - z * v.dot(z)).normalize_or_zero();
    let mut y = flat(Vec3::Y);
    if y.length_squared() < 0.5 {
        y = flat(*up);
    }
    if y.length_squared() < 0.5 {
        y = z.any_orthonormal_vector();
    }
    *up = y;
    Quat::from_mat3(&Mat3::from_cols(y.cross(z), y, z))
}

/// Honeycomb: cells row by row from −X −Z, every other row (or column)
/// shifted; Circle keeps the cells inside the ellipse.
fn honeycomb_placements(layout: Honeycomb, out: &mut Vec<Mat4>, uvs: &mut Vec<Vec2>) {
    let max = Cloner::MAX_COUNT as usize;
    let columns = (layout.columns as usize).clamp(1, max);
    // At most four times the clones' limit of cells looked at.
    let rows = (layout.rows as usize).clamp(1, (4 * max / columns).max(1));
    let (width, height) = (layout.width, layout.height);
    let (cell_x, cell_z) = (width / columns as f32, height / rows as f32);
    let share = |i: usize, n: usize| if n > 1 { i as f32 / (n - 1) as f32 } else { 0.0 };
    for row in 0..rows {
        for column in 0..columns {
            if out.len() >= max {
                return;
            }
            let mut x = (column as f32 + 0.5) * cell_x - width * 0.5;
            let mut z = (row as f32 + 0.5) * cell_z - height * 0.5;
            match layout.direction {
                OffsetDirection::Rows if row % 2 == 1 => x += layout.offset * cell_x,
                OffsetDirection::Columns if column % 2 == 1 => z += layout.offset * cell_z,
                OffsetDirection::Rows | OffsetDirection::Columns => {}
            }
            if layout.form == Form::Circle {
                let (a, b) = (width.abs() * 0.5, height.abs() * 0.5);
                let inside = a > 0.0 && b > 0.0 && (x / a).powi(2) + (z / b).powi(2) <= 1.0 + 1e-6;
                if !inside {
                    continue;
                }
            }
            out.push(Mat4::from_translation(Vec3::new(x, 0.0, z)));
            uvs.push(Vec2::new(share(column, columns), share(row, rows)));
        }
    }
}

/// A well-mixed 64-bit hash (SplitMix64's finaliser).
const fn mix(mut z: u64) -> u64 {
    z = z.wrapping_add(0x9E37_79B9_7F4A_7C15);
    z = (z ^ (z >> 30)).wrapping_mul(0xBF58_476D_1CE4_E5B9);
    z = (z ^ (z >> 27)).wrapping_mul(0x94D0_49BB_1331_11EB);
    z ^ (z >> 31)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn position(cloner: &Cloner, index: usize) -> Vec3 {
        cloner.matrix(index).w_axis.truncate()
    }

    #[test]
    fn a_linear_row_steps_or_spreads_to_its_end() {
        let mut linear = Linear {
            count: 4,
            position: Vec3::new(100.0, 0.0, 0.0),
            scale: Vec3::splat(0.5),
            ..Linear::default()
        };
        let cloner = |linear| Cloner {
            layout: Layout::Linear(linear),
            ..Cloner::default()
        };
        let row = cloner(linear);
        assert_eq!(row.count(), 4);
        assert!(position(&row, 3).abs_diff_eq(Vec3::new(300.0, 0.0, 0.0), 1e-4));
        let (scale, _, _) = row.matrix(2).to_scale_rotation_translation();
        assert!(scale.abs_diff_eq(Vec3::splat(0.25), 1e-5), "halved per step: {scale}");
        linear.mode = StepMode::EndPoint;
        let spread = cloner(linear);
        assert!(
            position(&spread, 3).abs_diff_eq(Vec3::new(100.0, 0.0, 0.0), 1e-4),
            "the last at the end"
        );
        assert!(position(&spread, 0).abs_diff_eq(Vec3::ZERO, 1e-4));
        linear.offset = 1;
        linear.mode = StepMode::PerStep;
        assert!(position(&cloner(linear), 0).abs_diff_eq(Vec3::new(100.0, 0.0, 0.0), 1e-4));
    }

    #[test]
    fn a_radial_ring_is_even_and_an_arc_ends_at_its_end() {
        let ring = Cloner {
            layout: Layout::Radial(Radial {
                count: 4,
                radius: 100.0,
                ..Radial::default()
            }),
            ..Cloner::default()
        };
        // On the floor (XZ): every clone 100 cm out, at Y = 0, a quarter turn apart.
        for i in 0..4 {
            let p = position(&ring, i);
            assert!((p.length() - 100.0).abs() < 1e-3 && p.y.abs() < 1e-4, "{p}");
        }
        assert!(position(&ring, 0).abs_diff_eq(Vec3::new(100.0, 0.0, 0.0), 1e-3));
        assert!(position(&ring, 2).abs_diff_eq(Vec3::new(-100.0, 0.0, 0.0), 1e-3));
        // Aligned: the clone's X axis turns with it.
        let x = ring.matrix(2).transform_vector3(Vec3::X);
        assert!(x.abs_diff_eq(Vec3::NEG_X, 1e-4), "{x}");
        let arc = Cloner {
            layout: Layout::Radial(Radial {
                count: 3,
                radius: 100.0,
                plane: SplinePlane::XY,
                end_angle: std::f32::consts::PI,
                ..Radial::default()
            }),
            ..Cloner::default()
        };
        assert!(position(&arc, 1).abs_diff_eq(Vec3::new(0.0, 100.0, 0.0), 1e-3));
        assert!(position(&arc, 2).abs_diff_eq(Vec3::new(-100.0, 0.0, 0.0), 1e-3));
    }

    #[test]
    fn a_grid_is_centred_and_end_point_fits_its_size() {
        let mut grid = GridArray {
            count: [3, 2, 1],
            size: Vec3::splat(100.0),
            ..GridArray::default()
        };
        let cloner = |grid| Cloner {
            layout: Layout::Grid(grid),
            ..Cloner::default()
        };
        let per_step = cloner(grid);
        assert_eq!(per_step.count(), 6);
        assert!(position(&per_step, 0).abs_diff_eq(Vec3::new(-100.0, -50.0, 0.0), 1e-4));
        assert!(position(&per_step, 5).abs_diff_eq(Vec3::new(100.0, 50.0, 0.0), 1e-4));
        grid.mode = StepMode::EndPoint;
        let fitted = cloner(grid);
        assert!(position(&fitted, 5).abs_diff_eq(Vec3::new(50.0, 50.0, 0.0), 1e-4));
        grid.count = [Cloner::MAX_COUNT; 3];
        assert_eq!(cloner(grid).count(), Cloner::MAX_COUNT as usize, "capped");
    }

    /// Every placement and UV of `cloner` laid on `input`.
    fn laid(cloner: &Cloner, input: Input<'_>) -> (Vec<Mat4>, Vec<Vec2>) {
        let (mut out, mut uvs) = (Vec::new(), Vec::new());
        cloner.placements(input, &mut Scratch::default(), &mut out, &mut uvs);
        assert_eq!(out.len(), uvs.len(), "a UV per clone");
        (out, uvs)
    }

    #[test]
    fn object_mode_places_clones_on_points_or_polygon_centres_along_normals() {
        let cube = crate::shapes::cube(100.0);
        let cloner = |distribution, align| Cloner {
            layout: Layout::Object(Surface {
                distribution,
                align,
                ..Surface::default()
            }),
            ..Cloner::default()
        };
        let lifted = Mat4::from_translation(Vec3::Y * 10.0);
        let (out, _) = laid(
            &cloner(Distribution::PolygonCenter, true),
            Input::Surface(&cube, lifted),
        );
        assert_eq!(out.len(), 6);
        for m in &out {
            // Each clone's Y axis points out of its face, from the face's centre.
            let (centre, up) = (m.w_axis.truncate() - Vec3::Y * 10.0, m.transform_vector3(Vec3::Y));
            assert!((centre.length() - 50.0).abs() < 1e-3, "{centre}");
            assert!(up.abs_diff_eq(centre / 50.0, 1e-4), "{up} at {centre}");
        }
        let (out, _) = laid(
            &cloner(Distribution::Vertex, true),
            Input::Surface(&cube, Mat4::IDENTITY),
        );
        assert_eq!(out.len(), 8);
        let corner = out[0].w_axis.truncate();
        let up = out[0].transform_vector3(Vec3::Y);
        assert!(
            up.abs_diff_eq(corner.normalize(), 1e-4),
            "a corner's normal points out of it"
        );
        let (out, _) = laid(
            &cloner(Distribution::Vertex, false),
            Input::Surface(&cube, Mat4::IDENTITY),
        );
        assert_eq!(out[0].transform_vector3(Vec3::Y), Vec3::Y, "unaligned");
        assert!(
            laid(&cloner(Distribution::Vertex, true), Input::None).0.is_empty(),
            "no object, no clones"
        );
        assert_eq!(laid(&Cloner::default(), Input::None).0.len(), 3);
    }

    #[test]
    fn on_surface_scatters_by_area_and_repeats_by_seed() {
        // Two squares on the floor, the second four times the first's area.
        let mut mesh = PolyMesh::from_faces(
            vec![
                Vec3::new(0.0, 0.0, 0.0),
                Vec3::new(0.0, 0.0, 100.0),
                Vec3::new(100.0, 0.0, 100.0),
                Vec3::new(100.0, 0.0, 0.0),
                Vec3::new(500.0, 0.0, 0.0),
                Vec3::new(500.0, 0.0, 200.0),
                Vec3::new(700.0, 0.0, 200.0),
                Vec3::new(700.0, 0.0, 0.0),
            ],
            [[0u32, 1, 2, 3], [4, 5, 6, 7]],
        )
        .expect("a valid mesh");
        mesh.set_uvs(Some(vec![
            Vec2::ZERO,
            Vec2::Y,
            Vec2::ONE,
            Vec2::X,
            Vec2::ZERO,
            Vec2::Y,
            Vec2::ONE,
            Vec2::X,
        ]))
        .expect("a UV per corner");
        let mut surface = Surface {
            distribution: Distribution::Surface,
            count: 10_000,
            ..Surface::default()
        };
        let cloner = |surface| Cloner {
            layout: Layout::Object(surface),
            ..Cloner::default()
        };
        let (out, uvs) = laid(&cloner(surface), Input::Surface(&mesh, Mat4::IDENTITY));
        assert_eq!(out.len(), 10_000);
        let large = out.iter().filter(|m| m.w_axis.x >= 500.0).count();
        assert!((7_700..=8_300).contains(&large), "by area: {large} of 10 000");
        for (m, uv) in out.iter().zip(&uvs) {
            let p = m.w_axis.truncate();
            assert!(p.y.abs() < 1e-3, "on the surface");
            let local = if p.x >= 500.0 {
                Vec2::new(p.x - 500.0, p.z) / 200.0
            } else {
                Vec2::new(p.x, p.z) / 100.0
            };
            assert!(uv.abs_diff_eq(Vec2::new(local.x, local.y), 1e-3), "{uv} at {p}");
            assert!(
                m.transform_vector3(Vec3::Y).abs_diff_eq(Vec3::Y, 1e-4),
                "along the normal"
            );
        }
        assert_eq!(
            laid(&cloner(surface), Input::Surface(&mesh, Mat4::IDENTITY)).0,
            out,
            "repeatable"
        );
        surface.seed += 1;
        assert_ne!(
            laid(&cloner(surface), Input::Surface(&mesh, Mat4::IDENTITY)).0,
            out,
            "the seed varies it"
        );
    }

    #[test]
    fn along_spline_spreads_by_parameter_length_or_step() {
        let open = [Vec3::ZERO, Vec3::new(100.0, 0.0, 0.0), Vec3::new(400.0, 0.0, 0.0)];
        let cloner = |along| Cloner {
            layout: Layout::AlongSpline(along),
            ..Cloner::default()
        };
        let xs = |along, points: &[Vec3], closed| {
            laid(&cloner(along), Input::Curve(points, closed))
                .0
                .iter()
                .map(|m| m.w_axis.truncate())
                .collect::<Vec<_>>()
        };
        let three = AlongSpline {
            count: 3,
            ..AlongSpline::default()
        };
        let by_parameter = xs(three, &open, false);
        assert_eq!(
            by_parameter,
            [Vec3::ZERO, Vec3::new(100.0, 0.0, 0.0), Vec3::new(400.0, 0.0, 0.0)]
        );
        let even = xs(
            AlongSpline {
                spread: Spread::Even,
                ..three
            },
            &open,
            false,
        );
        assert!(even[1].abs_diff_eq(Vec3::new(200.0, 0.0, 0.0), 1e-3), "{even:?}");
        let stepped = AlongSpline {
            spread: Spread::Step,
            step: 50.0,
            ..three
        };
        assert_eq!(xs(stepped, &open, false).len(), 9, "every 50 cm of 400");
        // Past an open curve's end the clones are left out.
        assert_eq!(xs(AlongSpline { offset: 0.5, ..three }, &open, false).len(), 2);
        // Round a closed square the offset wraps.
        let square = [
            Vec3::ZERO,
            Vec3::new(100.0, 0.0, 0.0),
            Vec3::new(100.0, 0.0, 100.0),
            Vec3::new(0.0, 0.0, 100.0),
        ];
        let four = AlongSpline {
            spread: Spread::Even,
            count: 4,
            offset: 0.25,
            ..AlongSpline::default()
        };
        let round = xs(four, &square, true);
        assert_eq!(round.len(), 4);
        for (got, want) in round.iter().zip([square[1], square[2], square[3], square[0]]) {
            assert!(got.abs_diff_eq(want, 1e-3), "{round:?}");
        }
        // Aligned: Z along the curve, Y up; the UV's U the share of the length.
        let (out, uvs) = laid(&cloner(three), Input::Curve(&open, false));
        assert!(out[0].transform_vector3(Vec3::Z).abs_diff_eq(Vec3::X, 1e-5));
        assert!(out[0].transform_vector3(Vec3::Y).abs_diff_eq(Vec3::Y, 1e-5));
        assert_eq!(uvs.iter().map(|uv| uv.x).collect::<Vec<_>>(), [0.0, 0.25, 1.0]);
        // A vertical curve still gets a square frame.
        let (up, _) = laid(&cloner(three), Input::Curve(&[Vec3::ZERO, Vec3::Y * 100.0], false));
        let frame = Mat3::from_mat4(up[1]);
        assert!(frame.z_axis.abs_diff_eq(Vec3::Y, 1e-5));
        assert!((frame.determinant() - 1.0).abs() < 1e-4, "a rotation");
        assert!(laid(&cloner(three), Input::None).0.is_empty(), "no spline, no clones");
    }

    #[test]
    fn a_honeycomb_shifts_every_other_line_and_a_circle_keeps_the_inside() {
        let honeycomb = Honeycomb::default();
        let cloner = |honeycomb| Cloner {
            layout: Layout::Honeycomb(honeycomb),
            ..Cloner::default()
        };
        let (out, uvs) = laid(&cloner(honeycomb), Input::None);
        assert_eq!(out.len(), 25);
        let at = |i: usize| out[i].w_axis.truncate();
        assert!(at(0).abs_diff_eq(Vec3::new(-80.0, 0.0, -80.0), 1e-4));
        assert!(
            at(5).abs_diff_eq(Vec3::new(-60.0, 0.0, -40.0), 1e-4),
            "row 1 shifted half a cell"
        );
        assert!(at(10).abs_diff_eq(Vec3::new(-80.0, 0.0, 0.0), 1e-4), "row 2 not");
        assert_eq!(uvs[24], Vec2::ONE);
        let columns = cloner(Honeycomb {
            direction: OffsetDirection::Columns,
            ..honeycomb
        });
        assert!(
            laid(&columns, Input::None).0[1]
                .w_axis
                .truncate()
                .abs_diff_eq(Vec3::new(-40.0, 0.0, -60.0), 1e-4)
        );
        let circle = laid(
            &cloner(Honeycomb {
                form: Form::Circle,
                offset: 0.0,
                ..honeycomb
            }),
            Input::None,
        )
        .0;
        assert_eq!(circle.len(), 21, "the four corners are outside");
        assert!(circle.iter().all(|m| m.w_axis.truncate().length() <= 100.0 + 1e-3));
    }

    #[test]
    fn rows_and_grids_give_their_place_as_a_uv() {
        let (_, uvs) = laid(&Cloner::default(), Input::None);
        assert_eq!(uvs, [Vec2::ZERO, Vec2::new(0.5, 0.0), Vec2::new(1.0, 0.0)]);
        let grid = Cloner {
            layout: Layout::Grid(GridArray {
                count: [2, 1, 3],
                ..GridArray::default()
            }),
            ..Cloner::default()
        };
        let (_, uvs) = laid(&grid, Input::None);
        assert_eq!(uvs[5], Vec2::ONE);
        assert_eq!(uvs[2], Vec2::new(0.0, 0.5));
    }

    #[test]
    fn every_mode_has_its_label_and_index() {
        for (index, label) in Layout::LABELS.into_iter().enumerate() {
            let layout = Layout::of_index(index);
            assert_eq!((layout.index(), layout.label()), (index, label));
        }
    }

    #[test]
    fn clones_iterate_or_pick_children_by_seed() {
        let mut cloner = Cloner::default();
        let order: Vec<usize> = (0..5).map(|i| cloner.source(i, 2)).collect();
        assert_eq!(order, [0, 1, 0, 1, 0]);
        cloner.clones = CloneOrder::Random;
        let a: Vec<usize> = (0..64).map(|i| cloner.source(i, 3)).collect();
        assert!(a.iter().all(|&s| s < 3));
        assert!((0..3).all(|s| a.contains(&s)), "every child used");
        assert_eq!(
            a,
            (0..64).map(|i| cloner.source(i, 3)).collect::<Vec<_>>(),
            "repeatable"
        );
        cloner.seed += 1;
        assert_ne!(
            a,
            (0..64).map(|i| cloner.source(i, 3)).collect::<Vec<_>>(),
            "the seed varies it"
        );
        assert_eq!(cloner.source(3, 0), 0);
    }
}
