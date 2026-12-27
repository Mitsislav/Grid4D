//! Skinning: a mesh carried by joints (step 22.3,
//! `docs/reference/deformer-skin.md`).
//!
//! Every point knows its joints and their shares ([`Table`]); a [`Pose`] says
//! where each joint has carried the mesh since it was bound. A point goes
//! where its joints would take it if it were fixed to each, mixed by the
//! shares: their matrices ([`Method::Linear`]) or their turns and shifts as
//! dual quaternions ([`Method::Volume`]; Kavan and others, 2008).

use std::collections::{BTreeMap, HashMap};

use glam::{DMat3, DQuat, Mat3, Mat4, Quat, Vec3, Vec4};

use crate::{PolyMesh, Topology, chunked::Chunked, u32_index, us};

/// How the joints of a point are mixed.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Hash)]
pub enum Method {
    /// Their matrices: what games and glTF do. A half turn pinches.
    #[default]
    Linear,
    /// Their turns: a twisted limb stays round.
    Volume,
}

impl Method {
    pub const ALL: [Self; 2] = [Self::Linear, Self::Volume];
}

/// One joint's share of a point.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Share {
    pub joint: u32,
    pub weight: f32,
}

/// The joints of every point, packed: a point's shares are neighbours in
/// memory, the largest first, and add up to 1. A point may have none.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Table {
    /// Where each point's shares start, and the end of the last one's.
    starts: Vec<u32>,
    shares: Vec<Share>,
}

impl Table {
    /// The table of a mesh of `points` points from each joint's weight by
    /// point (missing ones are 0; negative and non-finite ones count as 0).
    #[must_use]
    pub fn new(points: usize, weights: &[&Chunked<f32>]) -> Self {
        let used = |w: f32| w > 0.0 && w.is_finite();
        let mut starts = vec![0u32; points + 1];
        for joint in weights {
            for (count, &w) in starts[1..].iter_mut().zip(joint.iter()) {
                *count += u32::from(used(w));
            }
        }
        for i in 0..points {
            starts[i + 1] += starts[i];
        }
        let nothing = Share { joint: 0, weight: 0.0 };
        let mut shares = vec![nothing; us(starts[points])];
        let mut next = starts.clone();
        for (j, joint) in weights.iter().enumerate() {
            for (at, &weight) in next[..points].iter_mut().zip(joint.iter()) {
                if used(weight) {
                    shares[us(*at)] = Share {
                        joint: u32_index(j),
                        weight,
                    };
                    *at += 1;
                }
            }
        }
        for i in 0..points {
            level(&mut shares[us(starts[i])..us(starts[i + 1])]);
        }
        Self { starts, shares }
    }

    /// How many points it knows.
    #[must_use]
    pub fn point_count(&self) -> usize {
        self.starts.len().saturating_sub(1)
    }

    /// The joints of `point`, the heaviest first (none past the last point).
    #[must_use]
    pub fn of(&self, point: usize) -> &[Share] {
        match (self.starts.get(point), self.starts.get(point + 1)) {
            (Some(&from), Some(&to)) => &self.shares[us(from)..us(to)],
            _ => &[],
        }
    }

    /// The shares of all points, one after the other.
    #[must_use]
    pub fn shares(&self) -> &[Share] {
        &self.shares
    }

    /// A table whose points each take the mean of the shares of some points
    /// here (`sources` adds them for each of `count` points).
    fn mixed(&self, count: usize, mut sources: impl FnMut(usize, &mut Vec<u32>)) -> Self {
        let mut out = Self {
            starts: Vec::with_capacity(count + 1),
            shares: Vec::with_capacity(self.shares.len()),
        };
        out.starts.push(0);
        let mut from = Vec::new();
        for point in 0..count {
            from.clear();
            sources(point, &mut from);
            let start = out.shares.len();
            for &source in &from {
                for &share in self.of(us(source)) {
                    match out.shares[start..].iter_mut().find(|s| s.joint == share.joint) {
                        Some(known) => known.weight += share.weight,
                        None => out.shares.push(share),
                    }
                }
            }
            level(&mut out.shares[start..]);
            out.starts.push(u32_index(out.shares.len()));
        }
        out
    }

    /// The table of a mesh whose point `i` is a copy of this one's
    /// `origins[i]` (hard edges split a mesh's points).
    #[must_use]
    pub fn gathered(&self, origins: &[u32]) -> Self {
        self.mixed(origins.len(), |i, from| from.push(origins[i]))
    }

    /// This table with the rows of `changes` in place of its own.
    #[must_use]
    pub(crate) fn replaced(&self, changes: &Changes) -> Self {
        let mut out = Self {
            starts: Vec::with_capacity(self.starts.len()),
            shares: Vec::with_capacity(self.shares.len() + changes.shares.len()),
        };
        out.starts.push(0);
        let mut next = 0;
        for (point, row) in changes.iter() {
            out.append(self, next..point);
            out.shares.extend_from_slice(row);
            out.starts.push(u32_index(out.shares.len()));
            next = point + 1;
        }
        out.append(self, next..self.point_count());
        out
    }

    /// Adds the points `range` of `from` at the end.
    fn append(&mut self, from: &Self, range: std::ops::Range<usize>) {
        if range.is_empty() {
            return;
        }
        let (first, last) = (from.starts[range.start], from.starts[range.end]);
        let here = u32_index(self.shares.len());
        self.shares.extend_from_slice(&from.shares[us(first)..us(last)]);
        let ends = &from.starts[range.start + 1..=range.end];
        self.starts.extend(ends.iter().map(|end| end - first + here));
    }

    /// The table one subdivision of `mesh` (the mesh it belongs to) further:
    /// its points, a point on each edge, one in each face.
    #[must_use]
    pub fn refined(&self, mesh: &PolyMesh, topology: &Topology) -> Self {
        let (points, edges) = (mesh.point_count(), topology.edge_count());
        self.mixed(points + edges + mesh.face_count(), |i, from| {
            if i < points {
                from.push(u32_index(i));
            } else if i < points + edges {
                from.extend(topology.edges()[i - points]);
            } else {
                from.extend(mesh.face(i - points - edges));
            }
        })
    }
}

impl Table {
    /// The shares of `joints` joints by point, as [`Self::new`] takes them.
    #[must_use]
    pub fn columns(&self, joints: usize) -> Vec<Chunked<f32>> {
        let mut columns = vec![vec![0.0f32; self.point_count()]; joints];
        for point in 0..self.point_count() {
            for share in self.of(point) {
                if let Some(column) = columns.get_mut(us(share.joint)) {
                    column[point] = share.weight;
                }
            }
        }
        columns.iter().map(|c| c.as_slice().into()).collect()
    }
}

/// New shares for some points of a [`Table`], in ascending order.
#[derive(Clone, Debug, Default)]
pub(crate) struct Changes {
    points: Vec<u32>,
    /// Where each one's shares end.
    ends: Vec<u32>,
    shares: Vec<Share>,
}

impl Changes {
    /// `row` for `point`, which comes after all before it: adding up to 1, the
    /// largest first.
    pub(crate) fn push(&mut self, point: usize, row: &[Share]) {
        self.points.push(u32_index(point));
        self.shares.extend_from_slice(row);
        self.ends.push(u32_index(self.shares.len()));
    }

    /// Adds those of `other`, whose points come after all of these.
    pub(crate) fn append(&mut self, other: &Self) {
        other.iter().for_each(|(point, row)| self.push(point, row));
    }

    pub(crate) fn is_empty(&self) -> bool {
        self.points.is_empty()
    }

    pub(crate) fn iter(&self) -> impl Iterator<Item = (usize, &[Share])> {
        let starts = std::iter::once(&0).chain(&self.ends);
        let rows = starts
            .zip(&self.ends)
            .map(|(&from, &to)| &self.shares[us(from)..us(to)]);
        self.points.iter().map(|&p| us(p)).zip(rows)
    }
}

/// The joints' weights for `mesh`, made from the one `weights` (and their
/// `table`) belong to: `origin` says which of its points each of `mesh` was.
/// A new point (`None`) takes the mean of its neighbours' shares, from the
/// known ones outwards; one without any neighbour gets none.
#[must_use]
pub fn carried(
    table: &Table,
    weights: &[&Chunked<f32>],
    mesh: &PolyMesh,
    origin: impl Fn(usize) -> Option<usize>,
) -> Vec<Chunked<f32>> {
    let points = mesh.point_count();
    let origins: Vec<Option<usize>> = (0..points).map(origin).collect();
    let mut columns: Vec<Vec<f32>> = weights
        .iter()
        .map(|w| {
            let known = |o: &Option<usize>| o.and_then(|o| w.get(o).copied()).unwrap_or(0.0);
            origins.iter().map(known).collect()
        })
        .collect();
    // The new points, each with its neighbours.
    let mut near: BTreeMap<u32, Vec<u32>> = BTreeMap::new();
    for face in mesh.faces() {
        for (i, &a) in face.iter().enumerate() {
            let b = face[(i + 1) % face.len()];
            for (p, q) in [(a, b), (b, a)] {
                if origins[us(p)].is_none() {
                    near.entry(p).or_default().push(q);
                }
            }
        }
    }
    let mut made: HashMap<u32, Vec<Share>> = HashMap::new();
    while !near.is_empty() {
        let mut round: Vec<(u32, Vec<Share>)> = Vec::new();
        near.retain(|&p, neighbours| {
            // A face on either side names an edge's end twice: once is enough.
            neighbours.sort_unstable();
            neighbours.dedup();
            let mut mix: Vec<Share> = Vec::new();
            let mut any = false;
            for q in neighbours.iter() {
                let shares = match origins[us(*q)] {
                    Some(o) => table.of(o),
                    None => match made.get(q) {
                        Some(shares) => shares,
                        None => continue,
                    },
                };
                any = true;
                for &share in shares {
                    match mix.iter_mut().find(|s| s.joint == share.joint) {
                        Some(known) => known.weight += share.weight,
                        None => mix.push(share),
                    }
                }
            }
            if any {
                level(&mut mix);
                mix.truncate(crate::skin_weights::Options::MAX_JOINTS_PER_POINT);
                level(&mut mix);
                round.push((p, mix));
            }
            !any
        });
        if round.is_empty() {
            break;
        }
        for (p, shares) in round {
            for share in &shares {
                if let Some(column) = columns.get_mut(us(share.joint)) {
                    column[us(p)] = share.weight;
                }
            }
            made.insert(p, shares);
        }
    }
    columns.iter().map(|c| c.as_slice().into()).collect()
}

/// `shares` made to add up to 1, the largest first (equal ones by joint).
pub(crate) fn level(shares: &mut [Share]) {
    let sum: f32 = shares.iter().map(|s| s.weight).sum();
    if sum > 0.0 {
        for share in shares.iter_mut() {
            share.weight /= sum;
        }
    }
    shares.sort_by(|a, b| b.weight.total_cmp(&a.weight).then(a.joint.cmp(&b.joint)));
}

/// Where a joint has carried the mesh.
#[derive(Clone, Copy, Debug, PartialEq)]
struct Place {
    /// Linear: from the mesh's space into itself.
    matrix: Mat4,
    /// Volume: the stretch in the mesh's space, then the turn and shift into
    /// the world as a dual quaternion.
    stretch: Mat3,
    turn: Quat,
    shift: Vec4,
}

/// Where every joint has carried the mesh since it was bound.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Pose {
    method: Method,
    /// From the world into the mesh's space.
    back: Mat4,
    /// By joint; `None` for one that is missing.
    places: Vec<Option<Place>>,
}

impl Pose {
    /// Sets the pose of a mesh at `mesh` (its space into the world) whose
    /// `joints` are each given by where it is now and the matrix from the
    /// mesh's space into its own when it was bound; `None`: missing. Keeps
    /// its memory from one pose to the next.
    pub fn set(&mut self, method: Method, mesh: Mat4, joints: impl IntoIterator<Item = Option<(Mat4, Mat4)>>) {
        self.method = method;
        // In double precision: far from the origin the two large shifts
        // cancel, and a mesh in its bind pose must keep its shape.
        let back = mesh.as_dmat4().inverse();
        self.back = back.as_mat4();
        self.places.clear();
        self.places.extend(joints.into_iter().map(|joint| {
            let (now, bind) = joint?;
            let carried = now.as_dmat4() * bind.as_dmat4();
            let place = match method {
                Method::Linear => Place {
                    matrix: (back * carried).as_mat4(),
                    stretch: Mat3::IDENTITY,
                    turn: Quat::IDENTITY,
                    shift: Vec4::ZERO,
                },
                Method::Volume => {
                    let (turn, stretch) = polar(DMat3::from_mat4(carried));
                    let t = carried.w_axis;
                    let shift = DQuat::from_xyzw(t.x, t.y, t.z, 0.0) * turn * 0.5;
                    Place {
                        matrix: Mat4::IDENTITY,
                        stretch: stretch.as_mat3(),
                        turn: turn.as_quat(),
                        shift: shift.as_quat().into(),
                    }
                }
            };
            (place.matrix.is_finite() && place.stretch.is_finite() && place.turn.is_finite() && place.shift.is_finite())
                .then_some(place)
        }));
    }

    /// Whether any joint is here to carry points.
    #[must_use]
    pub fn moves(&self) -> bool {
        self.places.iter().any(Option::is_some)
    }

    /// Carries `points` (in the mesh's space, as many as `table` knows; the
    /// rest stay, as do those whose joints are all missing).
    pub fn apply(&self, table: &Table, points: &mut [Vec3]) {
        for (i, point) in points.iter_mut().enumerate() {
            let shares = table.of(i);
            if let Some(carried) = self.carry(shares, *point) {
                *point = carried;
            }
        }
    }

    /// `point` carried by the joints of `shares`; `None` if none is here.
    #[must_use]
    pub fn carry(&self, shares: &[Share], point: Vec3) -> Option<Vec3> {
        let mut here = shares
            .iter()
            .filter_map(|s| Some((s.weight, self.places.get(us(s.joint))?.as_ref()?)));
        let (weight, first) = here.next()?;
        match self.method {
            Method::Linear => {
                let mut mix = first.matrix * weight;
                let mut total = weight;
                for (weight, place) in here {
                    mix += place.matrix * weight;
                    total += weight;
                }
                Some(mix.transform_point3(point) / total)
            }
            Method::Volume => {
                let mut stretch = first.stretch * weight;
                let mut turn = first.turn * weight;
                let mut shift = first.shift * weight;
                let mut total = weight;
                for (weight, place) in here {
                    stretch += place.stretch * weight;
                    // Turned to the heaviest joint's side: the shorter way.
                    let side = if first.turn.dot(place.turn) < 0.0 {
                        -weight
                    } else {
                        weight
                    };
                    turn += place.turn * side;
                    shift += place.shift * side;
                    total += weight;
                }
                let length = turn.length();
                // Opposite turns that cancel leave no direction: the heaviest.
                let (turn, shift) = if length > total * 1e-4 {
                    (turn / length, shift / length)
                } else {
                    (first.turn, first.shift)
                };
                let (v, w) = (Vec3::new(turn.x, turn.y, turn.z), turn.w);
                let (dv, dw) = (shift.truncate(), shift.w);
                let moved = turn * (stretch * point / total) + 2.0 * (w * dv - dw * v + v.cross(dv));
                Some(self.back.transform_point3(moved))
            }
        }
    }
}

/// `matrix` as a rotation after a stretch (the rotation nearest to it, by
/// Higham's iteration; for a matrix that flattens space some rotation, the
/// product is the matrix in any case).
fn polar(matrix: DMat3) -> (DQuat, DMat3) {
    let mut turn = matrix;
    let mut found = false;
    for _ in 0..32 {
        let determinant = turn.determinant();
        if !determinant.is_finite() || determinant.abs() < 1e-30 {
            break;
        }
        let next = (turn + turn.inverse().transpose()) * 0.5;
        let change = (next - turn).to_cols_array().iter().fold(0.0f64, |m, v| m.max(v.abs()));
        turn = next;
        if change < 1e-12 {
            found = true;
            break;
        }
    }
    if !found {
        turn = DMat3::IDENTITY;
    }
    // Mirrored: the mirror belongs to the stretch.
    if turn.determinant() < 0.0 {
        turn = -turn;
    }
    let turn = DQuat::from_mat3(&turn).normalize();
    (turn, DMat3::from_quat(turn).transpose() * matrix)
}

#[cfg(test)]
mod tests {
    #![allow(clippy::unwrap_used, reason = "test code")]

    use std::f32::consts::{FRAC_PI_2, PI};

    use glam::EulerRot;
    use proptest::prelude::*;

    use super::*;
    use crate::primitives;

    fn table(points: usize, weights: &[Vec<f32>]) -> Table {
        let weights: Vec<Chunked<f32>> = weights.iter().map(|w| w.as_slice().into()).collect();
        Table::new(points, &weights.iter().collect::<Vec<_>>())
    }

    fn turned(axis: Vec3, angle: f32, about: Vec3) -> Mat4 {
        Mat4::from_translation(about) * Mat4::from_axis_angle(axis, angle) * Mat4::from_translation(-about)
    }

    /// A cylinder along Y whose two joints share it evenly from one end to
    /// the other, the lower one still, the upper at `upper` (from identity).
    fn twisted(method: Method, upper: Mat4) -> (Vec<Vec3>, Vec<Vec3>) {
        let mesh = primitives::cylinder(10.0, 100.0, 32, 20);
        let up: Vec<f32> = mesh.points().iter().map(|p| (p.y + 50.0) / 100.0).collect();
        let down: Vec<f32> = up.iter().map(|w| 1.0 - w).collect();
        let table = table(mesh.point_count(), &[down, up]);
        let mut pose = Pose::default();
        pose.set(
            method,
            Mat4::IDENTITY,
            [Some((Mat4::IDENTITY, Mat4::IDENTITY)), Some((upper, Mat4::IDENTITY))],
        );
        let mut points = mesh.points().to_vec();
        pose.apply(&table, &mut points);
        (mesh.points().to_vec(), points)
    }

    #[test]
    fn a_table_orders_and_levels_the_shares_of_each_point() {
        let table = table(
            4,
            &[
                vec![0.2, 0.0, f32::NAN],
                vec![0.6, 0.0, -1.0],
                vec![0.2, 0.0, 0.5, 3.0, 9.0],
            ],
        );
        assert_eq!(table.point_count(), 4);
        let of = |p: usize| table.of(p).iter().map(|s| (s.joint, s.weight)).collect::<Vec<_>>();
        assert_eq!(
            of(0).iter().map(|s| s.0).collect::<Vec<_>>(),
            [1, 0, 2],
            "equal ones by joint"
        );
        assert!((of(0)[0].1 - 0.6).abs() < 1e-6);
        assert!(of(1).is_empty(), "a point without weights");
        assert_eq!(of(2), [(2, 1.0)], "what is no number, or negative, counts as nothing");
        assert_eq!(of(3), [(2, 1.0)], "shares of their sum");
        assert!(of(4).is_empty() && of(usize::MAX - 1).is_empty(), "past the end");
        assert_eq!(Table::default().point_count(), 0);
    }

    #[test]
    fn a_refined_table_mixes_edges_and_faces() {
        let mesh = primitives::plane(2.0, 2.0, 1, 1);
        let table = table(4, &[vec![1.0, 1.0, 0.0, 0.0], vec![0.0, 0.0, 1.0, 1.0]]);
        let topology = Topology::build(&mesh);
        let fine = table.refined(&mesh, &topology);
        assert_eq!(fine.point_count(), 4 + 4 + 1);
        for p in 0..4 {
            assert_eq!(fine.of(p), table.of(p));
        }
        for (e, &[a, b]) in topology.edges().iter().enumerate() {
            let same = table.of(us(a)) == table.of(us(b));
            assert_eq!(fine.of(4 + e).len(), if same { 1 } else { 2 }, "edge {e}");
        }
        assert!(fine.of(8).iter().all(|s| (s.weight - 0.5).abs() < 1e-6));
        let copied = table.gathered(&[3, 0, 9]);
        assert_eq!(
            (copied.of(0), copied.of(1), copied.of(2).len()),
            (table.of(3), table.of(0), 0)
        );
    }

    #[test]
    fn a_twisted_cylinder_keeps_its_radius_with_volume_only() {
        for (angle, loses) in [(FRAC_PI_2, 0.707), (PI * 0.99, 0.02)] {
            let upper = Mat4::from_rotation_y(angle);
            for method in Method::ALL {
                let (before, after) = twisted(method, upper);
                let mut smallest = f32::MAX;
                for (b, a) in before.iter().zip(&after) {
                    let (from, to) = (b.x.hypot(b.z), a.x.hypot(a.z));
                    if from > 1.0 {
                        smallest = smallest.min(to / from);
                    }
                    assert!((a.y - b.y).abs() < 1e-3);
                }
                match method {
                    Method::Volume => assert!(smallest > 0.99, "{angle}: {smallest}"),
                    // Half way the two radii form a triangle: cos(angle / 2).
                    Method::Linear => assert!((smallest - loses).abs() < 0.01, "{angle}: {smallest}"),
                }
            }
        }
    }

    #[test]
    fn volume_takes_the_shorter_way_past_half_a_turn() {
        // 190° one way is 170° the other: half way is at −85°.
        let (before, after) = twisted(Method::Volume, Mat4::from_rotation_y(190f32.to_radians()));
        let middle = before.iter().position(|p| p.y.abs() < 1e-3 && p.x > 9.9).unwrap();
        let expected = Mat4::from_rotation_y((-85f32).to_radians()).transform_point3(before[middle]);
        assert!(after[middle].distance(expected) < 0.01, "{} {expected}", after[middle]);
    }

    #[test]
    fn stiff_ends_follow_their_joint_and_a_stretch_is_mixed() {
        let bend = turned(Vec3::Z, 1.0, Vec3::new(0.0, 0.0, 0.0));
        for method in Method::ALL {
            let (before, after) = twisted(method, bend);
            for (b, a) in before.iter().zip(&after) {
                if b.y > 49.99 {
                    assert!(a.distance(bend.transform_point3(*b)) < 1e-3, "{method:?}");
                } else if b.y < -49.99 {
                    assert!(a.distance(*b) < 1e-3, "{method:?}");
                }
            }
            // The upper joint twice as thick: half way one and a half times.
            let (before, after) = twisted(method, Mat4::from_scale(Vec3::new(2.0, 1.0, 2.0)));
            for (b, a) in before.iter().zip(&after) {
                let thick = 1.0 + (b.y + 50.0) / 100.0;
                assert!(
                    a.distance(Vec3::new(b.x * thick, b.y, b.z * thick)) < 1e-3,
                    "{method:?}"
                );
            }
        }
    }

    #[test]
    fn missing_joints_leave_their_share_to_the_others() {
        let table = table(3, &[vec![0.5, 1.0, 0.0], vec![0.5, 0.0, 1.0]]);
        let up = Mat4::from_translation(Vec3::Y * 3.0);
        for method in Method::ALL {
            let mut pose = Pose::default();
            pose.set(method, Mat4::IDENTITY, [None, Some((up, Mat4::IDENTITY))]);
            let mut points = [Vec3::X; 4];
            pose.apply(&table, &mut points);
            let moved = Vec3::new(1.0, 3.0, 0.0);
            assert!(points[0].distance(moved) < 1e-6 && points[2].distance(moved) < 1e-6);
            assert_eq!((points[1], points[3]), (Vec3::X, Vec3::X), "with the mesh");
            assert!(pose.moves());
            pose.set(method, Mat4::IDENTITY, [None, None]);
            assert!(!pose.moves());
        }
    }

    #[test]
    fn flattened_mirrored_and_broken_joints_never_give_what_is_no_number() {
        let table = table(1, &[vec![0.5], vec![0.5]]);
        for method in Method::ALL {
            for joint in [
                Mat4::from_scale(Vec3::ZERO),
                Mat4::from_scale(Vec3::new(1.0, 0.0, 1.0)),
                Mat4::from_scale(Vec3::new(-1.0, 1.0, 1.0)),
                Mat4::from_translation(Vec3::splat(f32::INFINITY)),
            ] {
                let mut pose = Pose::default();
                pose.set(
                    method,
                    Mat4::IDENTITY,
                    [Some((Mat4::IDENTITY, Mat4::IDENTITY)), Some((joint, Mat4::IDENTITY))],
                );
                let mut points = [Vec3::new(1.0, 2.0, 3.0)];
                pose.apply(&table, &mut points);
                assert!(points[0].is_finite(), "{method:?} {joint}");
            }
        }
    }

    fn placed() -> impl Strategy<Value = Mat4> {
        let angle = -3.0f32..3.0;
        (
            prop::array::uniform3(-300.0f32..300.0),
            prop::array::uniform3(angle),
            prop::array::uniform3(0.3f32..3.0),
        )
            .prop_map(|(t, r, s)| {
                Mat4::from_scale_rotation_translation(
                    Vec3::from_array(s),
                    Quat::from_euler(EulerRot::YXZ, r[0], r[1], r[2]),
                    Vec3::from_array(t),
                )
            })
    }

    proptest! {
        /// Binding changes nothing, moving everything together moves every
        /// point by the same matrix, and the mesh alone changes nothing.
        #[test]
        fn the_joints_alone_decide_the_place(
            mesh in placed(), a in placed(), b in placed(), all in placed(), alone in placed(),
            share in 0.0f32..1.0, volume in any::<bool>(),
        ) {
            let method = if volume { Method::Volume } else { Method::Linear };
            let table = table(1, &[vec![share], vec![1.0 - share]]);
            let bind = [a.inverse() * mesh, b.inverse() * mesh];
            let point = Vec3::new(12.0, -30.0, 7.0);
            let shown = |mesh: Mat4, a: Mat4, b: Mat4| {
                let mut pose = Pose::default();
                pose.set(method, mesh, [Some((a, bind[0])), Some((b, bind[1]))]);
                let mut points = [point];
                pose.apply(&table, &mut points);
                points[0]
            };
            let still = shown(mesh, a, b);
            prop_assert!(still.distance(point) < 0.02, "{still}");
            // Together: a rigid move (a joint's own stretch would be mixed).
            let (_, turn, shift) = all.to_scale_rotation_translation();
            let all = Mat4::from_rotation_translation(turn, shift);
            let together = shown(all * mesh, all * a, all * b);
            prop_assert!(together.distance(point) < 0.02, "{together}");
            // The mesh alone: the same place in the world.
            let bent = a * Mat4::from_rotation_x(0.7);
            let before = mesh.transform_point3(shown(mesh, bent, b));
            let after = alone.transform_point3(shown(alone, bent, b));
            prop_assert!(after.distance(before) < 0.1, "{before} {after}");
        }
    }
}
