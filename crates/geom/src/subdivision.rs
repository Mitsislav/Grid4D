//! Catmull-Clark subdivision on n-gons (see
//! `docs/reference/generator-subdivision-surface.md`): each level turns every
//! face with *k* corners into *k* quads around a new face point, moving the old
//! points towards the smooth limit surface. The bilinear variant splits the same
//! way without moving anything (Linear Pre-Subdivision).

use std::collections::HashMap;

use glam::{Vec2, Vec3};

use crate::{PolyMesh, Topology, u32_index, us};

/// Edge creases for [`subdivide_creased`]: each edge (its two points, smaller
/// first) with its sharpness in levels — [`f32::INFINITY`] sharp at every
/// level (spec `docs/reference/modeling-creases-normals.md`).
pub type Creases = HashMap<[u32; 2], f32>;

/// A crease's sharpness from a percent (1 – 100): 6 × the share, 100 % sharp
/// at every level.
#[must_use]
pub fn sharpness(percent: u8) -> f32 {
    if percent >= 100 {
        f32::INFINITY
    } else {
        f32::from(percent) / 100.0 * MAX_LEVEL as f32
    }
}

/// How points on an open border are smoothed.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Hash)]
pub enum Boundary {
    /// Border points follow the border curve, corners included.
    Edge,
    /// As `Edge`, but a border point used by a single face (a corner) stays put.
    #[default]
    EdgeAndCorner,
}

/// Subdivision options.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub struct SubdivisionOptions {
    /// Smoothing levels (0: the cage itself).
    pub levels: u32,
    /// Bilinear splits before smoothing: keeps the result closer to the cage.
    pub linear_pre: u32,
    pub boundary: Boundary,
}

/// The highest level the UI offers (each level multiplies faces by about 4).
pub const MAX_LEVEL: u32 = 6;

/// `mesh` subdivided `linear_pre` times without smoothing, then `levels` times
/// with Catmull-Clark (both clamped to [`MAX_LEVEL`]).
#[must_use]
pub fn subdivide(mesh: &PolyMesh, options: &SubdivisionOptions) -> PolyMesh {
    subdivide_creased(mesh, options, &Creases::new())
}

/// [`subdivide`] honouring `creases` with the semi-sharp rules: an edge of
/// sharpness *s* ≥ 1 splits at its middle and pulls its points along it, one
/// of 0 < *s* < 1 blends the smooth and sharp rules by *s*, and its halves
/// carry *s* − 1 to the next level (linear levels keep it).
#[must_use]
pub fn subdivide_creased(mesh: &PolyMesh, options: &SubdivisionOptions, creases: &Creases) -> PolyMesh {
    let mut current = mesh.clone();
    let mut creases = creases.clone();
    for _ in 0..options.linear_pre.min(MAX_LEVEL) {
        (current, creases) = level(&current, false, options.boundary, &creases);
    }
    for _ in 0..options.levels.min(MAX_LEVEL) {
        (current, creases) = level(&current, true, options.boundary, &creases);
    }
    current
}

/// One level: face points, edge points and (with `smooth`) moved old points; every
/// face with *k* corners becomes *k* quads (corner, edge point, face point,
/// previous edge point). New points follow: old points, edge points, face points.
fn level(mesh: &PolyMesh, smooth: bool, boundary: Boundary, creases: &Creases) -> (PolyMesh, Creases) {
    let topology = Topology::build(mesh);
    let sharp = edge_sharpness(&topology, creases);
    let mut points = Vec::new();
    refine(mesh, &topology, mesh.points(), smooth, boundary, &sharp, &mut points);
    let next = carried_creases(mesh.point_count(), &topology, smooth, &sharp);
    match split(mesh, &topology, points) {
        Some(result) => (result, next),
        None => (mesh.clone(), Creases::new()), // cannot happen: every quad has four distinct points
    }
}

/// Each edge's sharpness (in `topology`'s edge order) from `creases`.
pub(crate) fn edge_sharpness(topology: &Topology, creases: &Creases) -> Vec<f32> {
    topology
        .edges()
        .iter()
        .map(|e| creases.get(e).copied().unwrap_or(0.0))
        .collect()
}

/// The halves of a creased edge carry its sharpness, one level less (the same
/// with a linear level).
pub(crate) fn carried_creases(points: usize, topology: &Topology, smooth: bool, sharp: &[f32]) -> Creases {
    let n_points = u32_index(points);
    let mut next = Creases::new();
    for (e, &[a, b]) in topology.edges().iter().enumerate() {
        let s = sharp[e];
        let carried = if smooth { s - 1.0 } else { s };
        if carried > 0.0 {
            let middle = n_points + u32_index(e);
            next.insert([a.min(middle), a.max(middle)], carried);
            next.insert([b.min(middle), b.max(middle)], carried);
        }
    }
    next
}

/// The next level's points from `points` on `mesh`'s faces (`topology` their
/// adjacency, `sharp` each edge's crease): old points (moved with `smooth`),
/// then edge points, then face points, written to `out`. The rules are
/// linear in the points, so a level's connectivity can be built once and its
/// points made again from new ones (multi-resolution sculpting).
pub(crate) fn refine(
    mesh: &PolyMesh,
    topology: &Topology,
    points: &[Vec3],
    smooth: bool,
    boundary: Boundary,
    sharp: &[f32],
    out: &mut Vec<Vec3>,
) {
    let n = points.len();
    let edges = topology.edge_count();
    out.clear();
    out.resize(n + edges + mesh.face_count(), Vec3::ZERO);
    let (old, rest) = out.split_at_mut(n);
    let (edge_points, face_points) = rest.split_at_mut(edges);
    for (f, slot) in face_points.iter_mut().enumerate() {
        let corners = mesh.face(f);
        let sum: Vec3 = corners.iter().map(|&p| points[us(p)]).sum();
        *slot = sum / f32::from(u16::try_from(corners.len()).unwrap_or(u16::MAX).max(1));
    }
    for (e, (&[a, b], slot)) in topology.edges().iter().zip(edge_points.iter_mut()).enumerate() {
        let middle = (points[us(a)] + points[us(b)]) * 0.5;
        *slot = match topology.edge_faces(e) {
            &[f, g] if smooth => {
                let soft = (middle * 2.0 + face_points[us(f)] + face_points[us(g)]) * 0.25;
                soft.lerp(middle, sharp[e].clamp(0.0, 1.0))
            }
            _ => middle,
        };
    }
    if smooth {
        for (p, slot) in old.iter_mut().enumerate() {
            let soft = smoothed_point(points, topology, face_points, p, boundary);
            *slot = creased_point(points, topology, p, soft, sharp);
        }
    } else {
        old.copy_from_slice(points);
    }
}

/// The faces (and UVs) of the next level of `mesh`, holding `points` (made by
/// [`refine`]); `None` if a face could not be made.
pub(crate) fn split(mesh: &PolyMesh, topology: &Topology, points: Vec<Vec3>) -> Option<PolyMesh> {
    let n = mesh.point_count();
    let edge_index = |e: u32| u32_index(n + us(e));
    let face_index = |f: usize| u32_index(n + topology.edge_count() + f);
    let mut faces: Vec<[u32; 4]> = Vec::with_capacity(mesh.corner_count());
    let mut uvs: Vec<Vec2> = Vec::new();
    let source_uvs = mesh.uvs();
    for f in 0..mesh.face_count() {
        let range = mesh.corner_range(f);
        let k = range.len();
        let face_uv =
            source_uvs.map(|uv| uv[range.clone()].iter().sum::<Vec2>() / f32::from(u16::try_from(k).unwrap_or(1)));
        for i in 0..k {
            let c = range.start + i;
            let prev = range.start + (i + k - 1) % k;
            let next = range.start + (i + 1) % k;
            let (Some(e_out), Some(e_in)) = (topology.corner_edge(c), topology.corner_edge(prev)) else {
                continue;
            };
            faces.push([
                mesh.corner_points()[c],
                edge_index(e_out),
                face_index(f),
                edge_index(e_in),
            ]);
            if let (Some(uv), Some(centre)) = (source_uvs, face_uv) {
                uvs.extend([uv[c], (uv[c] + uv[next]) * 0.5, centre, (uv[c] + uv[prev]) * 0.5]);
            }
        }
    }
    let mut result = PolyMesh::from_faces(points, faces).ok()?;
    if source_uvs.is_some() {
        result.set_uvs(Some(uvs)).ok()?;
    }
    Some(result)
}

/// Where old point `p` moves with creases: on two creased edges along them
/// (the crease rule), on three or more it stays (a corner), on fewer as
/// `soft` — blended by the creases' mean sharpness below 1.
fn creased_point(points: &[Vec3], topology: &Topology, p: usize, soft: Vec3, sharp: &[f32]) -> Vec3 {
    let mut creased = [(0usize, 0.0f32); 2];
    let mut count = 0usize;
    let mut total = 0.0f32;
    for &e in topology.point_edges(p) {
        let e = us(e);
        let s = sharp[e];
        if topology.edge_faces(e).len() == 2 && s > 0.0 {
            if count < 2 {
                creased[count] = (e, s);
            }
            count += 1;
            total += s.min(1.0);
        }
    }
    if count < 2 {
        return soft;
    }
    let position = points[p];
    let sharp_rule = if count == 2 {
        let other = |e: usize| {
            let [a, b] = topology.edges()[e];
            points[us(if us(a) == p { b } else { a })]
        };
        (other(creased[0].0) + position * 6.0 + other(creased[1].0)) / 8.0
    } else {
        position
    };
    let mean = total / count as f32;
    soft.lerp(sharp_rule, mean.clamp(0.0, 1.0))
}

/// Where old point `p` moves: the Catmull-Clark rule inside the surface, the
/// border-curve rule on borders and non-manifold edges, unchanged at corners
/// with [`Boundary::EdgeAndCorner`] and wherever the rules do not apply.
fn smoothed_point(points: &[Vec3], topology: &Topology, face_points: &[Vec3], p: usize, boundary: Boundary) -> Vec3 {
    let position = points[p];
    let edges = topology.point_edges(p);
    let faces = topology.point_faces(p);
    if edges.is_empty() {
        return position; // unused point
    }
    let other = |e: u32| {
        let [a, b] = topology.edges()[us(e)];
        points[us(if us(a) == p { b } else { a })]
    };
    // Border edges (one face) and non-manifold edges (more than two).
    let mut border = [Vec3::ZERO; 2];
    let mut borders = 0usize;
    for &e in edges {
        if topology.edge_faces(us(e)).len() != 2 {
            if borders < 2 {
                border[borders] = other(e);
            }
            borders += 1;
        }
    }
    if borders == 0 {
        let count = edges.len();
        let n = f32::from(u16::try_from(count).unwrap_or(u16::MAX));
        if count < 3 || faces.is_empty() {
            return position;
        }
        let q = faces.iter().map(|&f| face_points[us(f)]).sum::<Vec3>()
            / f32::from(u16::try_from(faces.len()).unwrap_or(1));
        let r = edges.iter().map(|&e| (position + other(e)) * 0.5).sum::<Vec3>() / n;
        return (q + r * 2.0 + position * (n - 3.0)) / n;
    }
    if boundary == Boundary::EdgeAndCorner && faces.len() == 1 {
        return position; // a corner
    }
    if borders == 2 {
        (border[0] + position * 6.0 + border[1]) / 8.0
    } else {
        position
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::shapes;

    fn options(levels: u32) -> SubdivisionOptions {
        SubdivisionOptions {
            levels,
            linear_pre: 0,
            boundary: Boundary::EdgeAndCorner,
        }
    }

    #[test]
    fn level_zero_is_the_cage() {
        let cube = shapes::cube(2.0);
        assert_eq!(subdivide(&cube, &options(0)), cube);
    }

    #[test]
    fn a_cube_rounds_inside_its_cage() {
        let cube = shapes::cube(2.0);
        let once = subdivide(&cube, &options(1));
        assert_eq!((once.point_count(), once.face_count()), (26, 24));
        let topology = Topology::build(&once);
        assert!(topology.is_closed() && topology.is_manifold());
        for p in once.points() {
            assert!(p.abs().max_element() <= 1.0 + 1e-5, "inside the cage: {p}");
        }
        // The corners move in: a known Catmull-Clark value for a cube's corner.
        let corner = once.points()[0];
        assert!(corner.abs_diff_eq(Vec3::splat(-5.0 / 9.0), 1e-5), "{corner}");
    }

    #[test]
    fn faces_multiply_by_four_after_the_first_level() {
        for (name, mesh) in shapes::closed()
            .into_iter()
            .chain([("l_shape", shapes::l_shape()), ("star", shapes::star())])
        {
            let corners = mesh.corner_count();
            for levels in 1..=3u32 {
                let out = subdivide(&mesh, &options(levels));
                assert_eq!(
                    out.face_count(),
                    corners * 4usize.pow(levels - 1),
                    "{name} at level {levels}"
                );
                assert!(out.points().iter().all(|p| p.is_finite()), "{name}");
                assert!(out.faces().all(|f| f.len() == 4));
            }
        }
    }

    #[test]
    fn an_ngon_becomes_as_many_quads_as_it_has_corners() {
        let cylinder = shapes::cylinder(7);
        let once = subdivide(&cylinder, &options(1));
        assert_eq!(once.face_count(), 7 * 4 + 2 * 7);
    }

    #[test]
    fn unwelded_faces_smooth_into_separate_patches() {
        let cube = shapes::cube(2.0);
        let mut points = Vec::new();
        let mut faces = Vec::new();
        for face in cube.faces() {
            let start = u32_index(points.len());
            points.extend(face.iter().map(|&p| cube.points()[us(p)]));
            faces.push([start, start + 1, start + 2, start + 3]);
        }
        let separate = PolyMesh::from_faces(points, faces).unwrap();
        let out = subdivide(&separate, &options(1));
        let topology = Topology::build(&out);
        assert_eq!(topology.boundary_edge_count(), 6 * 8, "six open patches");
    }

    #[test]
    fn plane_corners_stay_with_edge_and_corner() {
        let plane = shapes::grid(2, 2);
        let corners = [
            Vec3::new(0.0, 0.0, 0.0),
            Vec3::new(2.0, 0.0, 0.0),
            Vec3::new(0.0, 0.0, 2.0),
            Vec3::new(2.0, 0.0, 2.0),
        ];
        let kept = subdivide(&plane, &options(1));
        assert!(corners.iter().all(|c| kept.points().contains(c)), "corners stay");
        let edge = subdivide(
            &plane,
            &SubdivisionOptions {
                boundary: Boundary::Edge,
                ..options(1)
            },
        );
        assert!(corners.iter().all(|c| !edge.points().contains(c)), "corners move");
        assert!(edge.points().iter().all(|p| p.y.abs() < 1e-6), "a plane stays flat");
    }

    #[test]
    fn non_manifold_edges_give_finite_points() {
        // Three quads around one edge (0-1).
        let points = vec![
            Vec3::new(0.0, 0.0, 0.0),
            Vec3::new(1.0, 0.0, 0.0),
            Vec3::new(1.0, 1.0, 0.0),
            Vec3::new(0.0, 1.0, 0.0),
            Vec3::new(1.0, -1.0, 0.0),
            Vec3::new(0.0, -1.0, 0.0),
            Vec3::new(1.0, 0.0, 1.0),
            Vec3::new(0.0, 0.0, 1.0),
        ];
        let mesh = PolyMesh::from_faces(points, [[0u32, 1, 2, 3], [1, 0, 5, 4], [0, 1, 6, 7]]).unwrap();
        let out = subdivide(&mesh, &options(2));
        assert!(out.points().iter().all(|p| p.is_finite()));
        assert_eq!(out.face_count(), 12 * 4);
    }

    #[test]
    fn linear_pre_subdivision_splits_without_smoothing() {
        let cube = shapes::cube(2.0);
        let split = subdivide(
            &cube,
            &SubdivisionOptions {
                levels: 0,
                linear_pre: 1,
                boundary: Boundary::EdgeAndCorner,
            },
        );
        assert_eq!((split.point_count(), split.face_count()), (26, 24));
        assert!(
            split.points()[..8].iter().zip(cube.points()).all(|(a, b)| a == b),
            "old points stay"
        );
        for p in split.points() {
            assert!((p.abs().max_element() - 1.0).abs() < 1e-6, "on the cube's surface: {p}");
        }
    }

    #[test]
    fn uvs_follow_the_corners() {
        let mut quad = shapes::grid(1, 1);
        quad.set_uvs(Some(vec![
            Vec2::new(0.0, 0.0),
            Vec2::new(0.0, 1.0),
            Vec2::new(1.0, 1.0),
            Vec2::new(1.0, 0.0),
        ]))
        .unwrap();
        let out = subdivide(&quad, &options(1));
        let uvs = out.uvs().unwrap();
        assert_eq!(uvs.len(), 16);
        assert!(uvs.contains(&Vec2::splat(0.5)), "the face point's UV is the average");
    }

    #[test]
    fn creases_keep_a_cube_sharp_and_blend_monotonically() {
        let cube = shapes::cube(2.0);
        let topology = Topology::build(&cube);
        let all = |percent: u8| -> Creases { topology.edges().iter().map(|&e| (e, sharpness(percent))).collect() };
        let options = options(2);
        // The farthest any point reaches towards a corner (1, 1, 1).
        let reach = |mesh: &PolyMesh| mesh.points().iter().map(|p| p.x + p.y + p.z).fold(f32::MIN, f32::max);
        let sharp = subdivide_creased(&cube, &options, &all(100));
        assert!((reach(&sharp) - 3.0).abs() < 1e-5, "the corners stay exactly");
        for p in sharp.points() {
            let on_face = [p.x, p.y, p.z].iter().any(|c| (c.abs() - 1.0).abs() < 1e-5);
            assert!(on_face, "every point stays on the cube's faces: {p}");
        }
        let round = subdivide_creased(&cube, &options, &all(0));
        assert_eq!(round, subdivide(&cube, &options), "0 % is today's surface");
        let mut last = reach(&round);
        for percent in [10, 25, 50, 75, 100] {
            let r = reach(&subdivide_creased(&cube, &options, &all(percent)));
            assert!(r >= last - 1e-5, "{percent} %: {r} after {last}");
            last = r;
        }
        // 50 % is sharp for three levels: at four the last one rounds it a little.
        let four = SubdivisionOptions { levels: 4, ..options };
        let half = reach(&subdivide_creased(&cube, &four, &all(50)));
        assert!(
            half < 3.0 - 1e-4 && half > reach(&subdivide(&cube, &four)),
            "50 % in between: {half}"
        );
    }
}
