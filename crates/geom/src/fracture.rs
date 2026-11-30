//! Fracture (step 18.7, `docs/reference/mograph-fracture.md`, D51): a mesh
//! split into pieces — the parts no edge joins, or Voronoi cells cut from it
//! by the exact Boolean, so every piece of a closed mesh is closed and the
//! faces the cut made (its inner faces) are known.

use glam::{Vec2, Vec3};

use crate::{
    PolyMesh,
    boolean::{BooleanMode, BooleanOptions, Input, boolean},
};

/// Most cells a fracture cuts.
pub const MAX_CELLS: usize = 2_000;

/// `mesh`'s parts no edge joins (faces sharing a point belong together), each
/// with only its own points, in the order of their first faces.
#[must_use]
pub fn connected_parts(mesh: &PolyMesh) -> Vec<PolyMesh> {
    let n = mesh.point_count();
    let mut parent: Vec<usize> = (0..n).collect();
    fn root(parent: &mut [usize], mut i: usize) -> usize {
        while parent[i] != i {
            parent[i] = parent[parent[i]];
            i = parent[i];
        }
        i
    }
    for face in mesh.faces() {
        let mut corners = face.iter().filter_map(|&p| usize::try_from(p).ok().filter(|&p| p < n));
        let Some(first) = corners.next() else { continue };
        for other in corners {
            let (a, b) = (root(&mut parent, first), root(&mut parent, other));
            if a != b {
                parent[b] = a;
            }
        }
    }
    // Faces by the root of their first point, in the order roots appear.
    let mut roots: Vec<usize> = Vec::new();
    let mut part_of_face = Vec::with_capacity(mesh.face_count());
    for face in mesh.faces() {
        let part = face
            .first()
            .and_then(|&p| usize::try_from(p).ok())
            .filter(|&p| p < n)
            .map(|p| {
                let r = root(&mut parent, p);
                roots.iter().position(|&x| x == r).unwrap_or_else(|| {
                    roots.push(r);
                    roots.len() - 1
                })
            });
        part_of_face.push(part);
    }
    (0..roots.len())
        .map(|part| compact(&mesh.with_faces_where(|f| part_of_face[f] == Some(part))))
        .collect()
}

/// `mesh` with only the points its faces use (UVs kept).
#[must_use]
pub fn compact(mesh: &PolyMesh) -> PolyMesh {
    let mut map = vec![u32::MAX; mesh.point_count()];
    let mut points = Vec::new();
    let mut faces = Vec::with_capacity(mesh.face_count());
    for face in mesh.faces() {
        let corners: Vec<u32> = face
            .iter()
            .filter_map(|&p| {
                let slot = map.get_mut(usize::try_from(p).ok()?)?;
                if *slot == u32::MAX {
                    *slot = u32::try_from(points.len()).ok()?;
                    points.push(mesh.points()[usize::try_from(p).ok()?]);
                }
                Some(*slot)
            })
            .collect();
        faces.push(corners);
    }
    let mut out = PolyMesh::from_faces(points, faces).unwrap_or_default();
    if let Some(uvs) = mesh.uvs() {
        let _ = out.set_uvs(Some(uvs.to_vec()));
    }
    out
}

/// `count` cell centres inside `min` … `max`, the same for the same `seed`.
#[must_use]
pub fn random_centres(min: Vec3, max: Vec3, count: usize, seed: u32) -> Vec<Vec3> {
    let mix = |mut z: u64| {
        z = z.wrapping_add(0x9E37_79B9_7F4A_7C15);
        z = (z ^ (z >> 30)).wrapping_mul(0xBF58_476D_1CE4_E5B9);
        z = (z ^ (z >> 27)).wrapping_mul(0x94D0_49BB_1331_11EB);
        z ^ (z >> 31)
    };
    let unit = |h: u64| u32::try_from(h >> 40).map_or(0.0, |v| v as f32 / (1u32 << 24) as f32);
    (0..count.min(MAX_CELLS))
        .map(|i| {
            let h = mix(u64::from(seed) ^ (i as u64).wrapping_mul(0x9E37_79B9_7F4A_7C15));
            let (h2, h3) = (mix(h), mix(mix(h)));
            min + (max - min) * Vec3::new(unit(h), unit(h2), unit(h3))
        })
        .collect()
}

/// A convex polygon clipped to the side of the plane `normal · p <= d`.
fn clip_polygon(polygon: &[Vec3], normal: Vec3, d: f32, cut: &mut Vec<Vec3>) -> Vec<Vec3> {
    let mut out = Vec::with_capacity(polygon.len() + 1);
    for (i, &a) in polygon.iter().enumerate() {
        let b = polygon[(i + 1) % polygon.len()];
        let (da, db) = (normal.dot(a) - d, normal.dot(b) - d);
        if da <= 0.0 {
            out.push(a);
        }
        if (da < 0.0 && db > 0.0) || (da > 0.0 && db < 0.0) {
            let t = da / (da - db);
            let p = a.lerp(b, t);
            out.push(p);
            cut.push(p);
        } else if da == 0.0 {
            cut.push(a);
        }
    }
    out
}

/// A convex solid as polygons (each counter-clockwise seen from outside).
type Solid = Vec<Vec<Vec3>>;

/// `solid` cut by the plane, keeping `normal · p <= d`, closed with a cap.
fn clip_solid(solid: &Solid, normal: Vec3, d: f32) -> Solid {
    let mut cut = Vec::new();
    let mut out: Solid = solid
        .iter()
        .map(|polygon| clip_polygon(polygon, normal, d, &mut cut))
        .filter(|polygon| polygon.len() >= 3)
        .collect();
    if cut.len() >= 3 {
        // The cap: the cut's points round their centre, facing along `normal`.
        let centre = cut.iter().copied().sum::<Vec3>() / cut.len() as f32;
        let u = normal.any_orthonormal_vector();
        let v = normal.cross(u);
        cut.sort_by(|a, b| {
            let (pa, pb) = (*a - centre, *b - centre);
            pa.dot(v).atan2(pa.dot(u)).total_cmp(&pb.dot(v).atan2(pb.dot(u)))
        });
        cut.dedup_by(|a, b| a.distance_squared(*b) < 1e-10);
        if cut.len() >= 3 {
            out.push(cut);
        }
    }
    out
}

/// `solid` as a mesh with its points welded (so it is closed).
fn solid_mesh(solid: &Solid) -> PolyMesh {
    let mut points: Vec<Vec3> = Vec::new();
    let mut faces = Vec::with_capacity(solid.len());
    for polygon in solid {
        let mut face: Vec<u32> = Vec::with_capacity(polygon.len());
        for &p in polygon {
            let index = points
                .iter()
                .position(|q| q.distance_squared(p) < 1e-8)
                .unwrap_or_else(|| {
                    points.push(p);
                    points.len() - 1
                });
            let index = u32::try_from(index).unwrap_or(u32::MAX);
            if face.last() != Some(&index) && face.first() != Some(&index) {
                face.push(index);
            }
        }
        if face.len() >= 3 {
            faces.push(face);
        }
    }
    PolyMesh::from_faces(points, faces).unwrap_or_default()
}

/// Each centre's Voronoi cell (the points nearer to it than to any other)
/// inside the box `min` … `max`, as a closed convex mesh, shrunk towards its
/// centre by `gap` (a cell that vanishes is `None`).
#[must_use]
pub fn voronoi_cells(centres: &[Vec3], min: Vec3, max: Vec3, gap: f32) -> Vec<Option<PolyMesh>> {
    let corner = |i: u8| {
        Vec3::new(
            if i & 1 == 0 { min.x } else { max.x },
            if i & 2 == 0 { min.y } else { max.y },
            if i & 4 == 0 { min.z } else { max.z },
        )
    };
    // The box, its faces counter-clockwise from outside.
    let quads = [
        [0, 4, 6, 2],
        [1, 3, 7, 5],
        [0, 1, 5, 4],
        [2, 6, 7, 3],
        [0, 2, 3, 1],
        [4, 5, 7, 6],
    ];
    let boxed: Solid = quads.iter().map(|q| q.iter().map(|&i| corner(i)).collect()).collect();
    let half_gap = gap.max(0.0) * 0.5;
    centres
        .iter()
        .take(MAX_CELLS)
        .enumerate()
        .map(|(i, &c)| {
            let mut solid = boxed.clone();
            for (j, &other) in centres.iter().enumerate().take(MAX_CELLS) {
                let away = other - c;
                let length = away.length();
                if j == i || length <= 1e-6 {
                    continue;
                }
                let normal = away / length;
                // The bisector, moved back by half the gap.
                let d = normal.dot((c + other) * 0.5) - half_gap;
                solid = clip_solid(&solid, normal, d);
                if solid.len() < 4 {
                    return None;
                }
            }
            let mesh = solid_mesh(&solid);
            (mesh.face_count() >= 4).then_some(mesh)
        })
        .collect()
}

/// One piece cut from a mesh: its outer faces (the mesh's) and its inner
/// faces (the cell's), each with only its own points.
#[derive(Clone, Debug)]
pub struct Piece {
    pub outer: PolyMesh,
    pub inner: PolyMesh,
}

/// `mesh` ∩ `cell` by the exact Boolean; `None` when they do not meet or the
/// cut fails. The inner faces get box UVs.
#[must_use]
pub fn cut(mesh: &PolyMesh, cell: &PolyMesh) -> Option<Piece> {
    let result = boolean(
        mesh,
        cell,
        BooleanMode::Intersect,
        BooleanOptions {
            merge_faces: true,
            weld: 0.0,
        },
    )
    .ok()?;
    if result.mesh.face_count() == 0 {
        return None;
    }
    let inner_face = |f: usize| result.origins.get(f).is_some_and(|o| o.input == Input::B);
    let outer = compact(&result.mesh.with_faces_where(|f| !inner_face(f)));
    let mut inner = compact(&result.mesh.with_faces_where(inner_face));
    let uvs: Vec<Vec2> = crate::uv::box_uvs(&inner);
    let _ = inner.set_uvs(Some(uvs));
    Some(Piece { outer, inner })
}

/// The volume a closed mesh holds (by its triangles' signed tetrahedra).
#[must_use]
pub fn volume(mesh: &PolyMesh) -> f32 {
    let points = mesh.points();
    let mut sum = 0.0f64;
    for face in mesh.faces() {
        let Some(&a) = face.first().and_then(|&i| points.get(i as usize)) else {
            continue;
        };
        for pair in face[1..].windows(2) {
            let (Some(&b), Some(&c)) = (points.get(pair[0] as usize), points.get(pair[1] as usize)) else {
                continue;
            };
            sum += f64::from(a.dot(b.cross(c)));
        }
    }
    (sum / 6.0) as f32
}

#[cfg(test)]
mod tests {
    use super::*;

    fn moved(mesh: &PolyMesh, by: Vec3) -> PolyMesh {
        let mut mesh = mesh.clone();
        for p in mesh.points_mut() {
            *p += by;
        }
        mesh
    }

    #[test]
    fn garbage_never_panics() {
        // Repeatable junk: triangles at random, some degenerate, some open.
        let mut seed = 12_345u64;
        let mut next = || {
            seed = seed
                .wrapping_mul(6_364_136_223_846_793_005)
                .wrapping_add(1_442_695_040_888_963_407);
            ((seed >> 33) as f32 / (1u64 << 31) as f32 - 0.5) * 200.0
        };
        for round in 0..20 {
            let points: Vec<Vec3> = (0..30).map(|_| Vec3::new(next(), next(), next())).collect();
            let faces: Vec<[u32; 3]> = (0..20u32)
                .map(|i| [i % 30, (i * 7 + round) % 30, (i * 13 + 1) % 30])
                .collect();
            let Ok(junk) = PolyMesh::from_faces(points, faces) else {
                continue;
            };
            let _ = connected_parts(&junk);
            let (min, max) = junk.bounds().unwrap_or((Vec3::ZERO, Vec3::ONE));
            for cell in voronoi_cells(&random_centres(min, max, 5, round), min, max, 2.0)
                .iter()
                .flatten()
            {
                let _ = cut(&junk, cell);
            }
        }
        assert!(voronoi_cells(&[Vec3::ZERO, Vec3::ZERO], Vec3::splat(-1.0), Vec3::ONE, 0.0).len() == 2);
        assert!(connected_parts(&PolyMesh::new()).is_empty());
    }

    #[test]
    fn connected_parts_split_separate_cubes() {
        let cube = crate::shapes::cube(100.0);
        let mut points = Vec::new();
        let mut faces: Vec<Vec<u32>> = Vec::new();
        for k in 0..3 {
            let part = moved(&cube, Vec3::X * 300.0 * k as f32);
            let offset = u32::try_from(points.len()).unwrap();
            points.extend_from_slice(part.points());
            faces.extend(part.faces().map(|f| f.iter().map(|&p| p + offset).collect()));
        }
        let three = PolyMesh::from_faces(points, faces).unwrap();
        let parts = connected_parts(&three);
        assert_eq!(parts.len(), 3);
        for (k, part) in parts.iter().enumerate() {
            assert_eq!((part.point_count(), part.face_count()), (8, 6));
            let (min, _) = part.bounds().unwrap();
            assert!((min.x - (300.0 * k as f32 - 50.0)).abs() < 1e-3);
        }
    }

    #[test]
    fn voronoi_cells_fill_the_box() {
        let (min, max) = (Vec3::splat(-100.0), Vec3::splat(100.0));
        let centres = random_centres(min, max, 12, 7);
        assert_eq!(centres, random_centres(min, max, 12, 7), "the same seed");
        let cells = voronoi_cells(&centres, min, max, 0.0);
        let total: f32 = cells.iter().flatten().map(volume).sum();
        assert!((total - 200.0f32.powi(3)).abs() < 200.0f32.powi(3) * 1e-4, "{total}");
        for (cell, centre) in cells.iter().zip(&centres) {
            let cell = cell.as_ref().unwrap();
            let (lo, hi) = cell.bounds().unwrap();
            assert!(
                centre.cmpge(lo - 1e-3).all() && centre.cmple(hi + 1e-3).all(),
                "its centre inside"
            );
            assert!(volume(cell) > 0.0, "outward faces");
        }
        let gapped: f32 = voronoi_cells(&centres, min, max, 10.0)
            .iter()
            .flatten()
            .map(volume)
            .sum();
        assert!(gapped < total * 0.95, "a gap takes volume away");
    }

    #[test]
    fn cells_cut_a_slab_into_closed_pieces_of_the_same_volume() {
        let slab = crate::primitives::cube(Vec3::new(300.0, 40.0, 200.0), [1, 1, 1]);
        let (min, max) = slab.bounds().unwrap();
        let centres = random_centres(min, max, 100, 1_234_567);
        let pieces: Vec<Piece> = voronoi_cells(&centres, min - 1.0, max + 1.0, 0.0)
            .iter()
            .flatten()
            .filter_map(|cell| cut(&slab, cell))
            .collect();
        assert!(pieces.len() >= 80, "{} pieces", pieces.len());
        let mut total = 0.0;
        for piece in &pieces {
            // Outer and inner together are closed.
            let mut points = piece.outer.points().to_vec();
            let offset = u32::try_from(points.len()).unwrap();
            points.extend_from_slice(piece.inner.points());
            let faces: Vec<Vec<u32>> = piece
                .outer
                .faces()
                .map(<[u32]>::to_vec)
                .chain(piece.inner.faces().map(|f| f.iter().map(|&p| p + offset).collect()))
                .collect();
            let whole = PolyMesh::from_faces(points, faces).unwrap();
            total += volume(&whole);
            assert!(piece.inner.uvs().is_some(), "inner faces have UVs");
        }
        let slab_volume = volume(&slab);
        assert!(
            (total - slab_volume).abs() < slab_volume * 1e-4,
            "{total} vs {slab_volume}"
        );
    }
}
