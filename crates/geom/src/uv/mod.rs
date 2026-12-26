//! Texture coordinates (UVs): what primitives and generators make, and the
//! checks the UV tools rely on (see `docs/reference/tag-material.md` and
//! `manager-uv-editor.md`).
//!
//! ## Conventions
//!
//! A mesh holds one UV per corner ([`PolyMesh::uvs`]), so a point may sit in
//! several places of the picture (a seam). `u` runs to the right of the
//! picture and `v` **down** it (`v = 0` is the top row, as image files and
//! glTF store rows). A face seen from its front shows the picture unmirrored
//! when its UVs wind counter-clockwise in `(u, −v)`: [`winding`] is positive.
//! Projections keep the picture upright: "up" is world +Y, and for faces
//! looking up (down) it is −Z (+Z), so a top face reads like a plan seen from
//! above.
//!
//! ## The UV tools
//!
//! [`layout`] finds a mesh's UV vertices and islands, [`unwrap`] flattens
//! faces with least squares conformal maps, [`relax`] evens out stretching,
//! [`pack`] lays islands into the square and [`flip`] mirrors corners; they
//! return new corner UVs and never touch the mesh itself.

mod islands;
mod pack;
mod relax;
mod unwrap;

use std::f32::consts::TAU;

use std::collections::HashMap;

use glam::{Mat4, Vec2, Vec3, Vec4};

pub use islands::{UvLayout, face_stretch, layout, sharp_edges, stretch_measure};
pub use pack::{PackOptions, pack};
pub use relax::{RelaxOptions, relax};
pub use unwrap::{UnwrapOptions, unwrap};

use crate::PolyMesh;

/// Which way [`flip`] mirrors.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum FlipAxis {
    /// Left and right swap.
    U,
    /// Top and bottom swap.
    V,
}

/// Mirrors the corners `corners` of `uvs` about the middle of their box,
/// across `axis` (their faces then show the picture mirrored).
pub fn flip(uvs: &mut [Vec2], corners: &[usize], axis: FlipAxis) {
    let mut min = Vec2::splat(f32::INFINITY);
    let mut max = Vec2::splat(f32::NEG_INFINITY);
    for uv in corners.iter().filter_map(|&c| uvs.get(c)) {
        min = min.min(*uv);
        max = max.max(*uv);
    }
    if !(min.is_finite() && max.is_finite()) {
        return;
    }
    let sum = min + max;
    for &c in corners {
        if let Some(uv) = uvs.get_mut(c) {
            match axis {
                FlipAxis::U => uv.x = sum.x - uv.x,
                FlipAxis::V => uv.y = sum.y - uv.y,
            }
        }
    }
}

/// How a Material tag gives a surface its texture coordinates (see
/// `docs/reference/tag-material.md`).
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Hash)]
pub enum Projection {
    /// The surface's own UVs ([`box_uvs`] for a mesh without any).
    #[default]
    Uv,
    /// Each face from the side of a box its normal faces most.
    Box,
    /// Longitude and latitude around the centre.
    Spherical,
    /// Around the Y axis; faces looking up or down get a plan.
    Cylindrical,
    /// Straight along -Z onto the XY square.
    Flat,
    /// As a camera sees it (its screen position).
    Camera,
}

impl Projection {
    pub const ALL: [Self; 6] = [
        Self::Uv,
        Self::Box,
        Self::Spherical,
        Self::Cylindrical,
        Self::Flat,
        Self::Camera,
    ];

    #[must_use]
    pub const fn label(self) -> &'static str {
        match self {
            Self::Uv => "UV",
            Self::Box => "Box",
            Self::Spherical => "Spherical",
            Self::Cylindrical => "Cylindrical",
            Self::Flat => "Flat",
            Self::Camera => "Camera",
        }
    }

    /// Whether it projects from a shape that a placement puts somewhere (not
    /// UV, not Camera).
    #[must_use]
    pub const fn has_shape(self) -> bool {
        match self {
            Self::Box | Self::Spherical | Self::Cylindrical | Self::Flat => true,
            Self::Uv | Self::Camera => false,
        }
    }
}

/// The matrix that maps the box `min` – `max` onto the cube −1 … 1 (a flat
/// side keeps a tiny size): the shape fitted to an object's bounds.
#[must_use]
pub fn fit(min: Vec3, max: Vec3) -> Mat4 {
    let half = ((max - min) * 0.5).max(Vec3::splat(1e-4));
    Mat4::from_scale(half.recip()) * Mat4::from_translation(-(min + max) * 0.5)
}

/// One UV per corner of `mesh` by `projection`. `to_unit` maps the mesh's
/// points into the projection's own space, where its shape is the cube
/// −1 … 1 (Box, and Flat's XY square), the sphere of radius 1 (Spherical) or
/// the cylinder of radius 1 from y = −1 to 1 (Cylindrical); for Camera it is
/// the camera's clip space (x, y in −1 … 1 across the picture). UV ignores it.
///
/// The picture keeps the conventions above: upright, unmirrored seen from
/// outside the shape (from in front of the camera). Faces across the seam of a
/// Spherical or Cylindrical projection are kept whole (their `u` may pass 1),
/// and a corner on the axis takes its face's other corners' `u`.
#[must_use]
pub fn project(projection: Projection, mesh: &PolyMesh, to_unit: Mat4) -> Vec<Vec2> {
    if projection == Projection::Uv {
        return mesh.uvs().map_or_else(|| box_uvs(mesh), <[Vec2]>::to_vec);
    }
    let mut uvs = Vec::with_capacity(mesh.corner_count());
    let mut unit = Vec::new();
    for f in 0..mesh.face_count() {
        unit.clear();
        unit.extend(mesh.face(f).iter().map(|&p| {
            let p = mesh.points().get(crate::us(p)).copied().unwrap_or(Vec3::ZERO);
            if projection == Projection::Camera {
                to_unit.project_point3(p)
            } else {
                to_unit.transform_point3(p)
            }
        }));
        let start = uvs.len();
        let normal = newell(&unit);
        match projection {
            Projection::Uv => {}
            Projection::Box => {
                let a = normal.abs();
                let side = if a.x >= a.y && a.x >= a.z {
                    Vec3::X * normal.x.signum()
                } else if a.y >= a.z {
                    Vec3::Y * normal.y.signum()
                } else {
                    Vec3::Z * normal.z.signum()
                };
                uvs.extend(unit.iter().map(|&q| on_side(q, side)));
            }
            Projection::Flat | Projection::Camera => {
                uvs.extend(unit.iter().map(|q| Vec2::new(0.5 + q.x * 0.5, 0.5 - q.y * 0.5)));
            }
            Projection::Spherical => {
                uvs.extend(unit.iter().map(|q| {
                    let v = (q.y / q.length().max(f32::MIN_POSITIVE)).clamp(-1.0, 1.0).acos() / std::f32::consts::PI;
                    Vec2::new(around(*q), v)
                }));
                wrap(&unit, &mut uvs[start..]);
            }
            Projection::Cylindrical => {
                if normal.y.abs() > normal.length() * std::f32::consts::FRAC_1_SQRT_2 {
                    let side = Vec3::Y * normal.y.signum();
                    uvs.extend(unit.iter().map(|&q| on_side(q, side)));
                } else {
                    uvs.extend(unit.iter().map(|q| Vec2::new(around(*q), 0.5 - q.y * 0.5)));
                    wrap(&unit, &mut uvs[start..]);
                }
            }
        }
    }
    uvs
}

/// A face's normal (not normalised) from its points, by Newell's method.
fn newell(points: &[Vec3]) -> Vec3 {
    let n = points.len();
    (0..n).fold(Vec3::ZERO, |acc, i| {
        let (a, b) = (points[i], points[(i + 1) % n]);
        acc + Vec3::new(
            (a.y - b.y) * (a.z + b.z),
            (a.z - b.z) * (a.x + b.x),
            (a.x - b.x) * (a.y + b.y),
        )
    })
}

/// A point of the unit cube seen from its `side` (an axis direction): the
/// side's square spans the picture, upright.
fn on_side(q: Vec3, side: Vec3) -> Vec2 {
    let (right, up) = planar_axes(side).unwrap_or((Vec3::X, Vec3::Y));
    Vec2::new(0.5 + q.dot(right) * 0.5, 0.5 - q.dot(up) * 0.5)
}

/// The turn around the Y axis from +Z towards +X, 0 – 1.
fn around(q: Vec3) -> f32 {
    (q.x.atan2(q.z) / TAU).rem_euclid(1.0)
}

/// Keeps a face that crosses the seam whole (its small `u`s go past 1), and
/// gives corners on the axis (no direction around it) the mean `u` of the
/// face's other corners.
fn wrap(unit: &[Vec3], uvs: &mut [Vec2]) {
    let on_axis = |q: Vec3| q.x.hypot(q.z) <= q.length() * 1e-5;
    let (min, max) = unit
        .iter()
        .zip(uvs.iter())
        .filter(|(q, _)| !on_axis(**q))
        .fold((f32::INFINITY, f32::NEG_INFINITY), |(a, b), (_, uv)| {
            (a.min(uv.x), b.max(uv.x))
        });
    if max - min > 0.5 {
        for (q, uv) in unit.iter().zip(uvs.iter_mut()) {
            if !on_axis(*q) && uv.x < 0.5 {
                uv.x += 1.0;
            }
        }
    }
    let (sum, count) = unit
        .iter()
        .zip(uvs.iter())
        .filter(|(q, _)| !on_axis(**q))
        .fold((0.0, 0.0), |(s, c), (_, uv)| (s + uv.x, c + 1.0));
    if count > 0.0 {
        for (q, uv) in unit.iter().zip(uvs.iter_mut()) {
            if on_axis(*q) {
                uv.x = sum / count;
            }
        }
    }
}

/// The picture's right and up directions on a flat face looking along
/// `normal` (seen from its front, `right × up = normal`); `None` for a zero
/// normal.
#[must_use]
pub fn planar_axes(normal: Vec3) -> Option<(Vec3, Vec3)> {
    let n = normal.try_normalize()?;
    let up = if n.y > 0.9 {
        Vec3::NEG_Z
    } else if n.y < -0.9 {
        Vec3::Z
    } else {
        Vec3::Y
    };
    let right = up.cross(n).try_normalize()?;
    Some((right, n.cross(right)))
}

/// UVs for flat `polygons` (point indices into `points`) that face along
/// `normal`: projected onto their plane, upright, and scaled together so the
/// larger side of their common bounds spans 0 – 1 (no stretching). One list
/// per polygon, in its corners' order.
#[must_use]
pub fn planar(points: &[Vec3], polygons: &[Vec<u32>], normal: Vec3) -> Vec<Vec<Vec2>> {
    let Some((right, up)) = planar_axes(normal) else {
        return polygons.iter().map(|p| vec![Vec2::ZERO; p.len()]).collect();
    };
    let flat = |i: u32| {
        let p = points.get(crate::us(i)).copied().unwrap_or(Vec3::ZERO);
        Vec2::new(p.dot(right), p.dot(up))
    };
    let (mut min, mut max) = (Vec2::splat(f32::INFINITY), Vec2::splat(f32::NEG_INFINITY));
    for &i in polygons.iter().flatten() {
        let q = flat(i);
        min = min.min(q);
        max = max.max(q);
    }
    let extent = (max - min).max_element();
    let scale = if extent.is_finite() && extent > f32::EPSILON {
        extent.recip()
    } else {
        0.0
    };
    polygons
        .iter()
        .map(|polygon| {
            polygon
                .iter()
                .map(|&i| {
                    let q = flat(i);
                    Vec2::new((q.x - min.x) * scale, (max.y - q.y) * scale)
                })
                .collect()
        })
        .collect()
}

/// Box projection: each face takes the side of `mesh`'s bounding box its
/// normal faces most, and that side spans the whole picture (stretched to
/// it). One UV per corner. A cube gets the picture once on each side.
#[must_use]
pub fn box_uvs(mesh: &PolyMesh) -> Vec<Vec2> {
    let mut uvs = Vec::with_capacity(mesh.corner_count());
    let Some((min, max)) = mesh.bounds() else {
        return uvs;
    };
    let (centre, size) = ((min + max) * 0.5, max - min);
    for f in 0..mesh.face_count() {
        let normal = mesh.face_vector(f);
        let a = normal.abs();
        let side = if a.x >= a.y && a.x >= a.z {
            Vec3::X * normal.x.signum()
        } else if a.y >= a.z {
            Vec3::Y * normal.y.signum()
        } else {
            Vec3::Z * normal.z.signum()
        };
        let (right, up) = planar_axes(side).unwrap_or((Vec3::X, Vec3::Y));
        // The box's extent along an axis direction (axes are ±X, ±Y or ±Z).
        let extent = |axis: Vec3| {
            let e = size.dot(axis.abs());
            if e > f32::EPSILON { e.recip() } else { 0.0 }
        };
        let (sx, sy) = (extent(right), extent(up));
        for &p in mesh.face(f) {
            let q = mesh.points()[crate::us(p)] - centre;
            uvs.push(Vec2::new(0.5 + q.dot(right) * sx, 0.5 - q.dot(up) * sy));
        }
    }
    uvs
}

/// Gives `mesh` [`box_uvs`] if it has no UVs of its own.
pub fn ensure_uvs(mesh: &mut PolyMesh) {
    if mesh.uvs().is_none() {
        let uvs = box_uvs(mesh);
        // One per corner by construction; a mismatch leaves the mesh as it was.
        let _ = mesh.set_uvs(Some(uvs));
    }
}

/// Twice the signed area of the UV polygon `uvs` in `(u, −v)`: positive when
/// the picture shows unmirrored on the face's front (see the conventions).
#[must_use]
pub fn winding(uvs: &[Vec2]) -> f32 {
    let n = uvs.len();
    (0..n)
        .map(|i| {
            let (a, b) = (uvs[i], uvs[(i + 1) % n]);
            Vec2::new(a.x, -a.y).perp_dot(Vec2::new(b.x, -b.y))
        })
        .sum()
}

/// How many faces of `mesh` show the picture mirrored (their UVs wind the
/// wrong way); 0 without UVs. Faces whose UVs have no area count as fine.
#[must_use]
pub fn flipped_faces(mesh: &PolyMesh) -> usize {
    let Some(uvs) = mesh.uvs() else {
        return 0;
    };
    (0..mesh.face_count())
        .filter(|&f| winding(&uvs[mesh.corner_range(f)]) < -1e-7)
        .count()
}

/// Tangents for normal maps: one per vertex of a triangulated mesh
/// (`positions`, `normals`, `uvs` per vertex, `indices` three per triangle),
/// into `out` (cleared first). `xyz` runs along increasing `u` in the
/// surface, perpendicular to the vertex normal; `w` (±1) makes
/// `cross(normal, xyz) * w` point up the picture (decreasing `v`), the way
/// glTF's normal maps read. Vertices at the same place with the same normal
/// and UV share theirs (summed over their triangles, by area), so smooth
/// surfaces show no seams; without UVs, or on faces whose UVs have no area,
/// any perpendicular direction with `w` = 1.
pub fn tangents(positions: &[Vec3], normals: &[Vec3], uvs: &[Vec2], indices: &[u32], out: &mut Vec<Vec4>) {
    TangentGroups::new(positions, uvs).tangents(positions, normals, uvs, indices, out);
}

/// Which vertices of a triangulated mesh are at one place with one UV: those
/// of them with one normal are one point of a smooth surface and share a
/// tangent (see [`tangents`]). For a mesh whose points move they are found
/// once, in the shape it was made in.
#[derive(Clone, Debug, Default)]
pub struct TangentGroups {
    /// The vertices, group by group.
    members: Vec<u32>,
    /// Where each group starts in `members`, and the end.
    starts: Vec<u32>,
}

impl TangentGroups {
    #[must_use]
    pub fn new(positions: &[Vec3], uvs: &[Vec2]) -> Self {
        let mut groups: HashMap<[u32; 5], u32> = HashMap::new();
        let vertices = positions.iter().zip(uvs);
        let group_of: Vec<u32> = vertices
            .map(|(p, uv)| {
                let key = [p.x, p.y, p.z, uv.x, uv.y].map(f32::to_bits);
                let next = crate::u32_index(groups.len());
                *groups.entry(key).or_insert(next)
            })
            .collect();
        let mut starts = vec![0; groups.len() + 1];
        for &group in &group_of {
            starts[crate::us(group) + 1] += 1;
        }
        for i in 1..starts.len() {
            starts[i] += starts[i - 1];
        }
        let mut next = starts.clone();
        let mut members = vec![0; group_of.len()];
        for (i, &group) in group_of.iter().enumerate() {
            let at = &mut next[crate::us(group)];
            members[crate::us(*at)] = crate::u32_index(i);
            *at += 1;
        }
        Self { members, starts }
    }

    /// [`tangents`] of the vertices these groups were made for, moved or not.
    pub fn tangents(&self, positions: &[Vec3], normals: &[Vec3], uvs: &[Vec2], indices: &[u32], out: &mut Vec<Vec4>) {
        out.clear();
        let count = positions.len();
        if uvs.len() != count || normals.len() != count || self.members.len() != count {
            out.extend(normals.iter().map(|&n| any_perpendicular(n).extend(1.0)));
            out.resize(count, Vec4::new(1.0, 0.0, 0.0, 1.0));
            return;
        }
        // dP/du and the way up the picture, summed over each vertex's triangles.
        let mut frames = vec![[Vec3::ZERO; 2]; count];
        for triangle in indices.as_chunks::<3>().0 {
            let [a, b, c] = triangle.map(crate::us);
            if a >= count || b >= count || c >= count {
                continue;
            }
            let (e1, e2) = (positions[b] - positions[a], positions[c] - positions[a]);
            let (d1, d2) = (uvs[b] - uvs[a], uvs[c] - uvs[a]);
            let det = d1.x * d2.y - d2.x * d1.y;
            if det.abs() < 1e-12 {
                continue;
            }
            // Times the triangle's UV area (an area weight).
            let t = (e1 * d2.y - e2 * d1.y) * det.signum();
            let v = (e2 * d1.x - e1 * d2.x) * det.signum();
            for i in [a, b, c] {
                frames[i][0] += t;
                frames[i][1] -= v;
            }
        }
        out.resize(count, Vec4::ZERO);
        // The group's normals seen, with their sums, and which of them each member has.
        let mut seen: Vec<(Vec3, [Vec3; 2])> = Vec::new();
        let mut which: Vec<usize> = Vec::new();
        for group in self.starts.windows(2) {
            let members = &self.members[crate::us(group[0])..crate::us(group[1])];
            seen.clear();
            which.clear();
            for &i in members {
                let (n, frame) = (normals[crate::us(i)], frames[crate::us(i)]);
                let at = seen.iter().position(|(other, _)| *other == n).unwrap_or(seen.len());
                if at == seen.len() {
                    seen.push((n, [Vec3::ZERO; 2]));
                }
                let sums = &mut seen[at].1;
                *sums = [sums[0] + frame[0], sums[1] + frame[1]];
                which.push(at);
            }
            for (&i, &at) in members.iter().zip(&which) {
                let (n, [along_u, up]) = seen[at];
                let t = along_u - n * n.dot(along_u);
                out[crate::us(i)] = match t.try_normalize() {
                    Some(t) => t.extend(if n.cross(t).dot(up) < 0.0 { -1.0 } else { 1.0 }),
                    None => any_perpendicular(n).extend(1.0),
                };
            }
        }
    }
}

/// A unit direction perpendicular to `n` (X for a zero normal).
fn any_perpendicular(n: Vec3) -> Vec3 {
    n.try_normalize().map_or(Vec3::X, Vec3::any_orthonormal_vector)
}

#[cfg(test)]
mod tests {
    #[test]
    fn flipping_mirrors_about_the_middle_of_the_corners() {
        let mut uvs = vec![Vec2::new(0.1, 0.2), Vec2::new(0.5, 0.4), Vec2::new(9.0, 9.0)];
        flip(&mut uvs, &[0, 1], FlipAxis::U);
        assert!(uvs[0].abs_diff_eq(Vec2::new(0.5, 0.2), 1e-6) && uvs[1].abs_diff_eq(Vec2::new(0.1, 0.4), 1e-6));
        flip(&mut uvs, &[0, 1], FlipAxis::V);
        assert!(uvs[0].abs_diff_eq(Vec2::new(0.5, 0.4), 1e-6));
        assert_eq!(uvs[2], Vec2::new(9.0, 9.0), "other corners stay");
        flip(&mut uvs, &[], FlipAxis::U);
    }

    use super::*;
    use crate::shapes;

    #[test]
    fn axes_keep_the_picture_upright_and_unmirrored() {
        for normal in [Vec3::X, -Vec3::X, Vec3::Y, -Vec3::Y, Vec3::Z, -Vec3::Z, Vec3::ONE] {
            let (right, up) = planar_axes(normal).unwrap();
            assert!(right.cross(up).abs_diff_eq(normal.normalize(), 1e-6), "{normal}");
        }
        assert_eq!(
            planar_axes(Vec3::Z),
            Some((Vec3::X, Vec3::Y)),
            "a front face: X right, Y up"
        );
        assert_eq!(planar_axes(Vec3::Y), Some((Vec3::X, Vec3::NEG_Z)), "a top face: a plan");
        assert_eq!(planar_axes(Vec3::ZERO), None);
    }

    #[test]
    fn planar_uvs_fill_the_square_without_stretching() {
        // A 4 × 2 rectangle facing +Z.
        let points = [
            Vec3::new(0.0, 0.0, 0.0),
            Vec3::new(4.0, 0.0, 0.0),
            Vec3::new(4.0, 2.0, 0.0),
            Vec3::new(0.0, 2.0, 0.0),
        ];
        let uvs = planar(&points, &[vec![0, 1, 2, 3]], Vec3::Z);
        assert_eq!(
            uvs[0],
            [
                Vec2::new(0.0, 0.5),
                Vec2::new(1.0, 0.5),
                Vec2::new(1.0, 0.0),
                Vec2::new(0.0, 0.0)
            ]
        );
        assert!(winding(&uvs[0]) > 0.0);
        assert!(
            planar(&points, &[vec![0, 1, 2]], Vec3::ZERO)[0]
                .iter()
                .all(|uv| *uv == Vec2::ZERO)
        );
    }

    #[test]
    fn a_box_projection_puts_the_whole_picture_on_each_side_of_a_cube() {
        let mut cube = shapes::cube(2.0);
        ensure_uvs(&mut cube);
        let uvs = cube.uvs().unwrap();
        assert_eq!(uvs.len(), cube.corner_count());
        for f in 0..cube.face_count() {
            let face = &uvs[cube.corner_range(f)];
            let (min, max) = face.iter().fold((Vec2::INFINITY, Vec2::NEG_INFINITY), |(a, b), &uv| {
                (a.min(uv), b.max(uv))
            });
            assert!(
                min.abs_diff_eq(Vec2::ZERO, 1e-6) && max.abs_diff_eq(Vec2::ONE, 1e-6),
                "face {f}"
            );
        }
        assert_eq!(flipped_faces(&cube), 0);

        // Existing UVs are kept.
        let before = cube.uvs().unwrap().to_vec();
        ensure_uvs(&mut cube);
        assert_eq!(cube.uvs().unwrap(), before);
    }

    fn spans(mesh: &PolyMesh, uvs: &[Vec2], f: usize) -> (Vec2, Vec2) {
        uvs[mesh.corner_range(f)]
            .iter()
            .fold((Vec2::INFINITY, Vec2::NEG_INFINITY), |(a, b), &uv| {
                (a.min(uv), b.max(uv))
            })
    }

    fn with(mesh: &PolyMesh, uvs: Vec<Vec2>) -> PolyMesh {
        let mut mesh = mesh.clone();
        mesh.set_uvs(Some(uvs)).unwrap();
        mesh
    }

    #[test]
    fn a_fitted_box_projection_covers_each_side_of_a_box_once() {
        // A 4 x 2 x 6 box away from the origin: fitted, every side spans the picture.
        let mut cube = shapes::cube(2.0);
        for p in cube.points_mut() {
            *p = *p * Vec3::new(2.0, 1.0, 3.0) + Vec3::new(5.0, -1.0, 2.0);
        }
        let (min, max) = cube.bounds().unwrap();
        let uvs = project(Projection::Box, &cube, fit(min, max));
        assert_eq!(uvs.len(), cube.corner_count());
        for f in 0..cube.face_count() {
            let (lo, hi) = spans(&cube, &uvs, f);
            assert!(
                lo.abs_diff_eq(Vec2::ZERO, 1e-5) && hi.abs_diff_eq(Vec2::ONE, 1e-5),
                "face {f}"
            );
        }
        assert_eq!(flipped_faces(&with(&cube, uvs)), 0, "seen from outside, unmirrored");
    }

    #[test]
    fn spherical_and_cylindrical_projections_wrap_once_around_without_mirroring() {
        let sphere = crate::primitives::sphere(1.0, 24);
        let uvs = project(Projection::Spherical, &sphere, Mat4::IDENTITY);
        assert_eq!(flipped_faces(&with(&sphere, uvs.clone())), 0);
        for f in 0..sphere.face_count() {
            let (lo, hi) = spans(&sphere, &uvs, f);
            assert!(hi.x - lo.x < 0.1, "face {f} is kept whole across the seam");
            assert!(lo.y >= -1e-6 && hi.y <= 1.0 + 1e-6);
        }
        // Points on the way round: +Z is the start, +X a quarter.
        let point = |p: Vec3| {
            let tri = PolyMesh::from_faces(vec![p, p + Vec3::Y * 1e-3, p + Vec3::X * 1e-3], [[0u32, 1, 2]]).unwrap();
            project(Projection::Spherical, &tri, Mat4::IDENTITY)[0]
        };
        assert!(point(Vec3::X).abs_diff_eq(Vec2::new(0.25, 0.5), 1e-3));
        assert!(point(Vec3::new(0.0, 1.0, 0.001)).y < 1e-2, "the top is v = 0");

        let cylinder = crate::primitives::cylinder(1.0, 2.0, 16, 1);
        let uvs = project(Projection::Cylindrical, &cylinder, Mat4::IDENTITY);
        assert_eq!(flipped_faces(&with(&cylinder, uvs.clone())), 0, "walls and caps");
        for f in 0..cylinder.face_count() {
            let (lo, hi) = spans(&cylinder, &uvs, f);
            assert!(
                lo.min_element() >= -1e-5 && hi.max_element() <= 1.0 + 1.0 / 16.0 + 1e-5,
                "face {f}"
            );
        }
    }

    #[test]
    fn flat_and_camera_projections_read_the_xy_square() {
        let quad = PolyMesh::from_faces(
            vec![
                Vec3::new(-1.0, -1.0, 0.0),
                Vec3::new(1.0, -1.0, 0.0),
                Vec3::new(1.0, 1.0, 0.0),
                Vec3::new(-1.0, 1.0, 0.0),
            ],
            [[0u32, 1, 2, 3]],
        )
        .unwrap();
        let flat = project(Projection::Flat, &quad, Mat4::IDENTITY);
        assert_eq!(flat, [Vec2::new(0.0, 1.0), Vec2::ONE, Vec2::new(1.0, 0.0), Vec2::ZERO]);
        // A camera 2 units in front, 90 degrees wide: the square fills half the picture.
        let camera = Mat4::from_cols(Vec4::X, Vec4::Y, Vec4::new(0.0, 0.0, 1.0, -1.0), Vec4::ZERO)
            * Mat4::from_translation(Vec3::NEG_Z * 2.0);
        let seen = project(Projection::Camera, &quad, camera);
        assert!(seen[0].abs_diff_eq(Vec2::new(0.25, 0.75), 1e-5), "{seen:?}");
        assert!(seen[2].abs_diff_eq(Vec2::new(0.75, 0.25), 1e-5));
        // UV: the mesh's own, else a box projection.
        assert_eq!(project(Projection::Uv, &quad, Mat4::IDENTITY), box_uvs(&quad));
        let own = with(&quad, vec![Vec2::splat(0.3); 4]);
        assert_eq!(project(Projection::Uv, &own, Mat4::IDENTITY), [Vec2::splat(0.3); 4]);
        assert!(Projection::Box.has_shape() && !Projection::Camera.has_shape());
    }

    #[test]
    fn tangents_follow_u_and_say_which_way_is_up_the_picture() {
        // A quad facing +Z, its UVs the usual way (u right, v down): the
        // tangent is +X and up the picture is +Y, so w = 1.
        let positions = [Vec3::ZERO, Vec3::X, Vec3::new(1.0, 1.0, 0.0), Vec3::Y];
        let normals = [Vec3::Z; 4];
        let uvs = [Vec2::new(0.0, 1.0), Vec2::ONE, Vec2::new(1.0, 0.0), Vec2::ZERO];
        let indices = [0, 1, 2, 0, 2, 3];
        let mut out = Vec::new();
        tangents(&positions, &normals, &uvs, &indices, &mut out);
        assert!(
            out.iter().all(|t| t.abs_diff_eq(Vec4::new(1.0, 0.0, 0.0, 1.0), 1e-6)),
            "{out:?}"
        );
        // A mirrored picture (u to the left) flips both.
        let mirrored = uvs.map(|uv| Vec2::new(1.0 - uv.x, uv.y));
        tangents(&positions, &normals, &mirrored, &indices, &mut out);
        assert!(out.iter().all(|t| t.abs_diff_eq(Vec4::new(-1.0, 0.0, 0.0, -1.0), 1e-6)));
        // Without UVs: perpendicular to the normal.
        tangents(&positions, &normals, &[], &indices, &mut out);
        assert!(out.iter().all(|t| t.truncate().dot(Vec3::Z).abs() < 1e-6 && t.w == 1.0));

        // A smooth sphere: every tangent is perpendicular to its normal and
        // unit length; vertices at one point with one normal and UV agree.
        let mut tri = crate::TriMesh::default();
        crate::Triangulator::default().triangulate(
            &crate::primitives::sphere(1.0, 16),
            crate::Smoothing::default(),
            &mut tri,
        );
        tangents(&tri.positions, &tri.normals, &tri.uvs, &tri.indices, &mut out);
        assert_eq!(out.len(), tri.vertex_count());
        for (t, n) in out.iter().zip(&tri.normals) {
            assert!((t.truncate().length() - 1.0).abs() < 1e-4 && t.truncate().dot(*n).abs() < 1e-4);
        }
    }

    #[test]
    fn mirrored_uvs_are_found() {
        let mut quad = PolyMesh::from_faces(
            vec![Vec3::ZERO, Vec3::X, Vec3::new(1.0, 1.0, 0.0), Vec3::Y],
            [[0u32, 1, 2, 3]],
        )
        .unwrap();
        assert_eq!(flipped_faces(&quad), 0, "no UVs, nothing flipped");
        ensure_uvs(&mut quad);
        assert_eq!(flipped_faces(&quad), 0);
        let mirrored: Vec<Vec2> = quad
            .uvs()
            .unwrap()
            .iter()
            .map(|uv| Vec2::new(1.0 - uv.x, uv.y))
            .collect();
        quad.set_uvs(Some(mirrored)).unwrap();
        assert_eq!(flipped_faces(&quad), 1);
    }
}
