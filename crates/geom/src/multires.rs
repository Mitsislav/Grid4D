//! Multi-resolution levels for sculpting (D53, spec
//! `docs/reference/sculpt-basics.md`).
//!
//! Level 0 is a polygon object's own mesh; level *n + 1* is level *n*
//! subdivided by Catmull-Clark (creases respected, corners kept). A point of
//! level *n* keeps its number at level *n + 1*. [`Levels`] builds each
//! level's connectivity once, so a level's points are made again from new
//! coarser points without rebuilding anything ([`Levels::reconstruct`]).
//!
//! Offsets: level 0's are in the object's space. A finer level's offset of a
//! point is measured in that point's frame on the smooth surface the coarser
//! level subdivides into — x along a tangent (towards a fixed neighbour), y
//! along the normal, z across — so reshaping a coarser level turns and
//! carries the finer detail with it.

use std::sync::Arc;

use glam::{Mat3, Quat, Vec3};

use crate::{
    PolyMesh, Topology,
    mesh::newell,
    subdivision::{self, Boundary, Creases},
    us,
};

/// The most levels above the base (level 0).
pub const MAX_LEVELS: usize = 6;

/// The most points a level may have.
pub const MAX_POINTS: usize = 1 << 24;

/// The number of points of levels 0 ..= `depth` of a mesh with `points`,
/// `edges`, `faces` and `corners` (a level's edges are counted from its
/// faces); `None` past [`MAX_LEVELS`], [`MAX_POINTS`] or on overflow.
#[must_use]
pub fn point_counts(points: usize, edges: usize, faces: usize, corners: usize, depth: usize) -> Option<Vec<usize>> {
    if depth > MAX_LEVELS || points > MAX_POINTS {
        return None;
    }
    let (mut p, mut e, mut f, mut c) = (points, edges, faces, corners);
    let mut counts = Vec::with_capacity(depth + 1);
    counts.push(p);
    for _ in 0..depth {
        // Each edge splits in two and each face's corners add as many inner
        // edges; every corner becomes a quad of four corners.
        (p, e, f, c) = (
            p.checked_add(e)?.checked_add(f)?,
            e.checked_mul(2)?.checked_add(c)?,
            c,
            c.checked_mul(4)?,
        );
        if p > MAX_POINTS {
            return None;
        }
        counts.push(p);
    }
    let _ = f;
    Some(counts)
}

/// One level above the base: how its points are made from the coarser
/// level's.
#[derive(Debug)]
struct Level {
    /// The coarser level's adjacency (the rules' neighbours).
    below: Topology,
    /// The coarser level's edges' crease sharpness, in `below`'s edge order.
    sharp: Vec<f32>,
    /// This level's faces and UVs (its points: the plain subdivision of the base).
    mesh: PolyMesh,
    /// For each point a neighbour along an edge, towards which its tangent
    /// points (`u32::MAX`: an unused point).
    neighbour: Vec<u32>,
}

/// The levels of one base mesh's connectivity, up to some depth. Cheap to
/// clone (the levels are shared).
#[derive(Clone, Debug)]
pub struct Levels {
    /// The base's faces and UVs (shared with the object's mesh).
    base: PolyMesh,
    creases: Creases,
    levels: Vec<Arc<Level>>,
    /// The creases the top level passes on, for [`Levels::with_depth`].
    top_creases: Creases,
}

impl Levels {
    /// The levels of `base` (with its edges' `creases`) up to `depth`;
    /// `None` if a level would be too large or could not be built.
    #[must_use]
    pub fn new(base: &PolyMesh, creases: &Creases, depth: usize) -> Option<Self> {
        Self {
            base: base.clone(),
            creases: creases.clone(),
            levels: Vec::new(),
            top_creases: creases.clone(),
        }
        .with_depth(depth)
    }

    /// These levels cut or extended to `depth` (the existing ones shared).
    #[must_use]
    pub fn with_depth(&self, depth: usize) -> Option<Self> {
        if depth > MAX_LEVELS {
            return None;
        }
        let mut levels = self.clone();
        if depth <= levels.depth() {
            levels.levels.truncate(depth);
            levels.top_creases = levels.creases_at(depth);
            return Some(levels);
        }
        while levels.depth() < depth {
            let below = levels.mesh(levels.depth());
            let topology = Topology::build(below);
            let sharp = subdivision::edge_sharpness(&topology, &levels.top_creases);
            let mut points = Vec::new();
            subdivision::refine(
                below,
                &topology,
                below.points(),
                true,
                Boundary::EdgeAndCorner,
                &sharp,
                &mut points,
            );
            let next = subdivision::carried_creases(below.point_count(), &topology, true, &sharp);
            if points.len() > MAX_POINTS {
                return None;
            }
            let count = points.len();
            let mesh = subdivision::split(below, &topology, points)?;
            if mesh.point_count() != count {
                return None;
            }
            let mut neighbour = vec![u32::MAX; count];
            for face in mesh.faces() {
                for (i, &p) in face.iter().enumerate() {
                    let slot = &mut neighbour[us(p)];
                    if *slot == u32::MAX {
                        *slot = face[(i + 1) % face.len()];
                    }
                }
            }
            levels.levels.push(Arc::new(Level {
                below: topology,
                sharp,
                mesh,
                neighbour,
            }));
            levels.top_creases = next;
        }
        Some(levels)
    }

    /// The creases level `depth` passes on (rebuilt from the base's).
    fn creases_at(&self, depth: usize) -> Creases {
        let mut creases = self.creases.clone();
        for (n, level) in self.levels.iter().take(depth).enumerate() {
            let points = self.point_count(n);
            creases = subdivision::carried_creases(points, &level.below, true, &level.sharp);
        }
        creases
    }

    /// The highest level built.
    #[must_use]
    pub fn depth(&self) -> usize {
        self.levels.len()
    }

    /// Whether these levels were built from `base`'s connectivity (the same
    /// storage) and `creases`.
    #[must_use]
    pub fn built_from(&self, base: &PolyMesh, creases: &Creases) -> bool {
        self.base.shares_connectivity(base) && self.creases == *creases
    }

    /// Level `level`'s faces and UVs (0: the base's); its points are those of
    /// the plain subdivision (the base's own at level 0).
    #[must_use]
    pub fn mesh(&self, level: usize) -> &PolyMesh {
        match level.checked_sub(1).and_then(|i| self.levels.get(i)) {
            Some(level) => &level.mesh,
            None => &self.base,
        }
    }

    /// How many points level `level` has.
    #[must_use]
    pub fn point_count(&self, level: usize) -> usize {
        self.mesh(level).point_count()
    }

    /// Level `level` (at most [`depth`](Self::depth)) made from `base`, the
    /// base's points: level 0 is `base` plus its offsets (object space), each
    /// finer level the coarser one subdivided plus its offsets turned into
    /// each point's frame. `offsets(n, out)` adds level *n*'s offsets to
    /// `out` (zeros, one per point of the level). With `frames`, the frames
    /// of the returned level's points (empty at level 0: the object's axes).
    /// `None` for a wrong number of base points.
    pub fn reconstruct(
        &self,
        base: &[Vec3],
        level: usize,
        mut offsets: impl FnMut(usize, &mut [Vec3]),
        mut frames: Option<&mut Vec<Quat>>,
    ) -> Option<PolyMesh> {
        if base.len() != self.base.point_count() {
            return None;
        }
        let level = level.min(self.depth());
        let mut points = base.to_vec();
        let mut add = vec![Vec3::ZERO; points.len()];
        offsets(0, &mut add);
        for (p, a) in points.iter_mut().zip(&add) {
            *p += *a;
        }
        if let Some(frames) = frames.as_deref_mut() {
            frames.clear();
        }
        let mut next = Vec::new();
        let mut normals = Vec::new();
        for n in 1..=level {
            let below = self.mesh(n - 1);
            let step = &self.levels[n - 1];
            subdivision::refine(
                below,
                &step.below,
                &points,
                true,
                Boundary::EdgeAndCorner,
                &step.sharp,
                &mut next,
            );
            add.clear();
            add.resize(next.len(), Vec3::ZERO);
            offsets(n, &mut add);
            let want = n == level && frames.is_some();
            if want || add.iter().any(|a| *a != Vec3::ZERO) {
                point_normals(&step.mesh, &next, &mut normals);
                if want && let Some(frames) = frames.as_deref_mut() {
                    frames.extend((0..next.len()).map(|p| frame_of(&next, &normals, &step.neighbour, p)));
                }
                // Every frame from the smooth surface first, then the moves.
                for (p, a) in add.iter_mut().enumerate() {
                    if *a != Vec3::ZERO {
                        *a = frame_of(&next, &normals, &step.neighbour, p) * *a;
                    }
                }
                for (p, a) in next.iter_mut().zip(&add) {
                    *p += *a;
                }
            }
            std::mem::swap(&mut points, &mut next);
        }
        self.mesh(level).with_point_vec(points)
    }
}

/// Each point's area-weighted normal (not unit length) over `mesh`'s faces
/// holding `points`.
fn point_normals(mesh: &PolyMesh, points: &[Vec3], out: &mut Vec<Vec3>) {
    out.clear();
    out.resize(points.len(), Vec3::ZERO);
    for face in mesh.faces() {
        let vector = newell(face.iter().map(|&p| points[us(p)]));
        for &p in face {
            out[us(p)] += vector;
        }
    }
}

/// Point `p`'s frame: x along the tangent towards its neighbour, y along the
/// normal, z across. A point without a normal keeps the object's axes; one
/// whose neighbour lies along the normal (or on it) takes any tangent.
fn frame_of(points: &[Vec3], normals: &[Vec3], neighbour: &[u32], p: usize) -> Quat {
    let Some(n) = normals[p].try_normalize() else {
        return Quat::IDENTITY;
    };
    let towards = neighbour
        .get(p)
        .and_then(|&q| points.get(us(q)))
        .map_or(Vec3::ZERO, |q| *q - points[p]);
    frame(n, towards)
}

/// The frame with normal `normal` (unit length) and its tangent towards
/// `towards` (projected onto the tangent plane), as a rotation.
#[must_use]
pub fn frame(normal: Vec3, towards: Vec3) -> Quat {
    let t = (towards - normal * normal.dot(towards))
        .try_normalize()
        .unwrap_or_else(|| normal.any_orthonormal_vector());
    let b = t.cross(normal);
    Quat::from_mat3(&Mat3::from_cols(t, normal, b)).normalize()
}

/// Level `level`'s point count from `base`'s connectivity, without building
/// any level.
#[must_use]
pub fn count_at(base: &PolyMesh, topology: &Topology, level: usize) -> Option<usize> {
    point_counts(
        base.point_count(),
        topology.edge_count(),
        base.face_count(),
        base.corner_count(),
        level,
    )
    .and_then(|counts| counts.last().copied())
}

#[cfg(test)]
mod tests {
    #![allow(clippy::unwrap_used, reason = "test code")]

    use super::*;
    use crate::{
        shapes,
        subdivision::{SubdivisionOptions, sharpness, subdivide_creased},
    };

    fn creases_of(mesh: &PolyMesh, every: usize, percent: u8) -> Creases {
        Topology::build(mesh)
            .edges()
            .iter()
            .step_by(every)
            .map(|&e| (e, sharpness(percent)))
            .collect()
    }

    fn zero(_: usize, _: &mut [Vec3]) {}

    #[test]
    fn levels_rebuild_points_exactly_as_subdivision_does() {
        for (name, mesh) in shapes::closed()
            .into_iter()
            .chain([("l_shape", shapes::l_shape()), ("star", shapes::star())])
        {
            for (every, percent) in [(1, 0), (3, 50), (2, 100)] {
                let creases = creases_of(&mesh, every, percent);
                let levels = Levels::new(&mesh, &creases, 3).unwrap();
                let topology = Topology::build(&mesh);
                for level in 0..=3 {
                    let options = SubdivisionOptions {
                        levels: u32::try_from(level).unwrap(),
                        linear_pre: 0,
                        boundary: Boundary::EdgeAndCorner,
                    };
                    let expected = subdivide_creased(&mesh, &options, &creases);
                    let made = levels.reconstruct(mesh.points(), level, zero, None).unwrap();
                    assert_eq!(made, expected, "{name} at level {level}, {percent} %");
                    assert_eq!(count_at(&mesh, &topology, level), Some(made.point_count()));
                }
                // Moved base points make the subdivision of the moved base.
                let moved: Vec<Vec3> = mesh.points().iter().map(|p| *p * 1.5 + Vec3::X).collect();
                let base = mesh.with_point_vec(moved.clone()).unwrap();
                let expected = subdivide_creased(
                    &base,
                    &SubdivisionOptions {
                        levels: 2,
                        linear_pre: 0,
                        boundary: Boundary::EdgeAndCorner,
                    },
                    &creases,
                );
                assert_eq!(levels.reconstruct(&moved, 2, zero, None).unwrap(), expected, "{name}");
            }
        }
    }

    #[test]
    fn depth_grows_and_shrinks_sharing_levels() {
        let cube = shapes::cube(2.0);
        let creases = creases_of(&cube, 2, 60);
        let two = Levels::new(&cube, &creases, 2).unwrap();
        let four = two.with_depth(4).unwrap();
        assert!(Arc::ptr_eq(&two.levels[1], &four.levels[1]));
        let direct = Levels::new(&cube, &creases, 4).unwrap();
        let back = four.with_depth(1).unwrap().with_depth(4).unwrap();
        for level in 0..=4 {
            let a = direct.reconstruct(cube.points(), level, zero, None).unwrap();
            assert_eq!(four.reconstruct(cube.points(), level, zero, None).unwrap(), a);
            assert_eq!(back.reconstruct(cube.points(), level, zero, None).unwrap(), a);
        }
        assert!(two.built_from(&cube, &creases));
        assert!(two.built_from(&cube.with_point_vec(cube.points().to_vec()).unwrap(), &creases));
        assert!(
            !two.built_from(&shapes::cube(2.0), &creases),
            "an equal copy is not the same storage"
        );
        assert!(!two.built_from(&cube, &Creases::new()));
        assert!(Levels::new(&cube, &creases, MAX_LEVELS + 1).is_none());
        assert!(
            Levels::new(&cube, &creases, 1)
                .unwrap()
                .reconstruct(&[Vec3::ZERO], 1, zero, None)
                .is_none()
        );
    }

    #[test]
    fn counts_follow_the_closed_form_and_stop_at_the_limits() {
        assert_eq!(point_counts(8, 12, 6, 24, 2), Some(vec![8, 26, 98]));
        assert_eq!(point_counts(8, 12, 6, 24, MAX_LEVELS + 1), None);
        assert_eq!(
            point_counts(MAX_POINTS, 4 * MAX_POINTS, MAX_POINTS, 4 * MAX_POINTS, 1),
            None
        );
        assert_eq!(point_counts(usize::MAX, usize::MAX, 1, 1, 1), None);
    }

    /// A ridge raised at level 2 along the normal.
    fn ridge(level: usize, out: &mut [Vec3]) {
        if level == 2 {
            for (i, o) in out.iter_mut().enumerate() {
                if i % 7 == 0 {
                    *o = Vec3::new(0.05, 0.3, -0.02);
                }
            }
        }
    }

    #[test]
    fn detail_turns_with_the_coarser_surface() {
        let mesh = shapes::torus(12, 8);
        let levels = Levels::new(&mesh, &Creases::new(), 2).unwrap();
        let shape = levels.reconstruct(mesh.points(), 2, ridge, None).unwrap();
        let plain = levels.reconstruct(mesh.points(), 2, zero, None).unwrap();
        // The ridge stands out along the smooth surface's normals.
        let mut normals = Vec::new();
        point_normals(&plain, plain.points(), &mut normals);
        for i in (0..plain.point_count()).step_by(7) {
            let lift = (shape.points()[i] - plain.points()[i]).dot(normals[i].normalize());
            assert!((lift - 0.3).abs() < 1e-4, "point {i} rose {lift}");
        }
        // Turning, moving and scaling the base carries the ridge with it.
        let turn = glam::Mat4::from_scale_rotation_translation(
            Vec3::ONE,
            Quat::from_euler(glam::EulerRot::YXZ, 0.7, -0.4, 1.1),
            Vec3::new(3.0, -1.0, 2.0),
        );
        let turned: Vec<Vec3> = mesh.points().iter().map(|&p| turn.transform_point3(p)).collect();
        let carried = levels.reconstruct(&turned, 2, ridge, None).unwrap();
        for (i, (&a, &b)) in shape.points().iter().zip(carried.points()).enumerate() {
            let off = turn.transform_point3(a).distance(b);
            assert!(off < 1e-4, "point {i} off by {off}");
        }
        // A level-1 change of shape moves the level-2 detail with it.
        let bent = levels
            .reconstruct(
                mesh.points(),
                2,
                |level, out| {
                    if level == 1 {
                        out.iter_mut().for_each(|o| *o = Vec3::Y * 0.5);
                    }
                    ridge(level, out);
                },
                None,
            )
            .unwrap();
        let bent_plain = levels
            .reconstruct(
                mesh.points(),
                2,
                |level, out| {
                    if level == 1 {
                        out.iter_mut().for_each(|o| *o = Vec3::Y * 0.5);
                    }
                },
                None,
            )
            .unwrap();
        point_normals(&bent_plain, bent_plain.points(), &mut normals);
        for i in (0..plain.point_count()).step_by(7) {
            let lift = (bent.points()[i] - bent_plain.points()[i]).dot(normals[i].normalize());
            assert!((lift - 0.3).abs() < 1e-4, "point {i} rose {lift} after the change");
        }
    }

    #[test]
    fn frames_are_rotations_and_offsets_go_back_through_them() {
        let mesh = shapes::cube(2.0);
        let levels = Levels::new(&mesh, &Creases::new(), 1).unwrap();
        let mut frames = Vec::new();
        let plain = levels.reconstruct(mesh.points(), 1, zero, Some(&mut frames)).unwrap();
        assert_eq!(frames.len(), plain.point_count());
        let shaped = levels
            .reconstruct(
                mesh.points(),
                1,
                |l, out| out.fill(Vec3::splat(f32::from(u8::try_from(l).unwrap()))),
                None,
            )
            .unwrap();
        for (i, q) in frames.iter().enumerate() {
            assert!(q.is_normalized());
            let local = q.inverse() * (shaped.points()[i] - plain.points()[i]);
            assert!(local.abs_diff_eq(Vec3::ONE, 1e-4), "{i}: {local}");
        }
        levels.reconstruct(mesh.points(), 0, zero, Some(&mut frames)).unwrap();
        assert!(frames.is_empty());
        // A tangent with nowhere to point still makes a frame.
        let q = frame(Vec3::Y, Vec3::Y * 2.0);
        assert!(q.is_normalized() && (q * Vec3::Y).abs_diff_eq(Vec3::Y, 1e-6));
        assert_eq!(frame_of(&[Vec3::ZERO], &[Vec3::ZERO], &[0], 0), Quat::IDENTITY);
    }
}
