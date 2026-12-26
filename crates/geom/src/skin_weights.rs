//! Weights for a skin, found from the mesh and its bones (step 22.3,
//! `docs/reference/deformer-skin.md`).
//!
//! Automatic weights are heat (after Baran and Popović, 2007): every bone
//! warms the surface it is nearest to, the more firmly the nearer it is, and
//! the surface passes the warmth on. One sparse, symmetric system with a right
//! side per joint, solved on several threads; the same mesh and bones always
//! give the same weights.

use std::{
    collections::HashMap,
    sync::atomic::{AtomicBool, AtomicUsize, Ordering},
};

use glam::Vec3;

use crate::{Bvh, PolyMesh, chunked::Chunked, sparse::System, u32_index, us};

/// A piece of a skeleton: from its joint to the next one (both ends in the
/// mesh's space; a bone without length is a point).
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Bone {
    /// The joint that moves it.
    pub joint: u32,
    pub from: Vec3,
    pub to: Vec3,
}

impl Bone {
    fn nearest(&self, point: Vec3) -> Vec3 {
        let along = self.to - self.from;
        let length = along.length_squared();
        if length > 0.0 {
            self.from + along * ((point - self.from).dot(along) / length).clamp(0.0, 1.0)
        } else {
            self.from
        }
    }
}

/// How weights are found.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Hash)]
pub enum Finding {
    /// Spread like heat from the bones.
    #[default]
    Automatic,
    /// Every point to its nearest bone alone: stiff parts.
    Nearest,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Options {
    pub finding: Finding,
    /// At most this many joints move a point.
    pub joints_per_point: usize,
}

impl Options {
    pub const MAX_JOINTS_PER_POINT: usize = 8;
}

impl Default for Options {
    fn default() -> Self {
        Self {
            finding: Finding::default(),
            joints_per_point: 4,
        }
    }
}

/// Weights smaller than this share of a point are dropped.
const SMALLEST: f32 = 0.01;
/// How many of a point's nearest bones are tried before it counts as out of
/// reach of all.
const TRIED: usize = 8;
/// Bones this much farther than the nearest are as near.
const AS_NEAR: f32 = 1.0001;
/// No edge passes on less than this, so the system never falls apart.
const LEAST_FLOW: f64 = 1e-3;
const PRECISION: f64 = 1e-4;

/// The weight of every joint (0 … `joints` − 1) at each point of `mesh`:
/// none negative, adding up to 1 at every point if there is any bone.
/// `go_on` is told how far the work is (0 – 1) from any thread and stops it
/// by returning `false`: then there is no result.
#[must_use]
pub fn find(
    mesh: &PolyMesh,
    bones: &[Bone],
    joints: usize,
    options: &Options,
    go_on: &(dyn Fn(f32) -> bool + Sync),
) -> Option<Vec<Chunked<f32>>> {
    let count = mesh.point_count();
    let bones: Vec<Bone> = bones
        .iter()
        .filter(|b| us(b.joint) < joints && b.from.is_finite() && b.to.is_finite())
        .copied()
        .collect();
    let none = || (0..joints).map(|_| Chunked::filled(count, 0.0)).collect::<Vec<_>>();
    if bones.is_empty() || count == 0 {
        return go_on(1.0).then(none);
    }
    let surface = Surface::new(mesh);
    if !go_on(0.05) {
        return None;
    }
    let warmth = Warmth::new(mesh, &surface, &bones, options.finding)?;
    if !go_on(0.2) {
        return None;
    }
    let shares: Vec<Vec<(u32, f32)>> = match options.finding {
        Finding::Nearest => (0..joints).map(|j| warmth.of(j)).collect(),
        Finding::Automatic => {
            let mut firmness = warmth.firmness.clone();
            firmness.resize(surface.unknowns, 0.0);
            let system = System::new(&surface.flows, &firmness);
            let done = AtomicUsize::new(0);
            each(joints, |j| {
                let source = warmth.of(j);
                let going = || go_on(0.2 + 0.75 * done.load(Ordering::Relaxed) as f32 / joints as f32);
                let solved = if source.is_empty() {
                    Some(Vec::new())
                } else {
                    warmed(&system, &source, (&firmness, surface.places.len()), &going)
                };
                done.fetch_add(1, Ordering::Relaxed);
                solved.filter(|_| going())
            })
            .into_iter()
            .collect::<Option<_>>()?
        }
    };

    // By place: the largest few, without the small ones, raised to 1.
    let places = surface.places.len();
    let mut lists: Vec<Vec<(u32, f32)>> = vec![Vec::new(); places];
    for (j, list) in shares.iter().enumerate() {
        for &(place, weight) in list {
            lists[us(place)].push((u32_index(j), weight));
        }
    }
    let most = options.joints_per_point.clamp(1, Options::MAX_JOINTS_PER_POINT);
    for list in &mut lists {
        list.sort_by(|a, b| b.1.total_cmp(&a.1).then(a.0.cmp(&b.0)));
        let sum: f32 = list.iter().map(|w| w.1).sum();
        list.truncate(most);
        let mut kept = 0;
        list.retain(|w| {
            kept += 1;
            kept == 1 || w.1 >= sum * SMALLEST
        });
        let sum: f32 = list.iter().map(|w| w.1).sum();
        for weight in list.iter_mut() {
            weight.1 /= sum;
        }
    }
    let mut out = none();
    for (point, &place) in surface.place_of.iter().enumerate() {
        for &(joint, weight) in &lists[us(place)] {
            if let Some(slot) = out[us(joint)].get_mut(point) {
                *slot = weight;
            }
        }
    }
    go_on(1.0).then_some(out)
}

/// `make(0)`, …, `make(count − 1)` in order, made on several threads (one
/// core is left to the program).
fn each<T: Send>(count: usize, make: impl Fn(usize) -> T + Sync) -> Vec<T> {
    let threads = std::thread::available_parallelism()
        .map_or(1, |n| n.get().saturating_sub(1))
        .clamp(1, 16)
        .min(count);
    if threads <= 1 {
        return (0..count).map(make).collect();
    }
    let next = AtomicUsize::new(0);
    let failed = AtomicBool::new(false);
    let mut made: Vec<(usize, T)> = Vec::with_capacity(count);
    std::thread::scope(|scope| {
        let workers: Vec<_> = (0..threads)
            .map(|_| {
                scope.spawn(|| {
                    let mut own = Vec::new();
                    loop {
                        let at = next.fetch_add(1, Ordering::Relaxed);
                        if at >= count || failed.load(Ordering::Relaxed) {
                            return own;
                        }
                        own.push((at, make(at)));
                    }
                })
            })
            .collect();
        for worker in workers {
            match worker.join() {
                Ok(own) => made.extend(own),
                Err(panic) => {
                    failed.store(true, Ordering::Relaxed);
                    std::panic::resume_unwind(panic);
                }
            }
        }
    });
    made.sort_by_key(|m| m.0);
    made.into_iter().map(|m| m.1).collect()
}

/// The mesh as heat sees it: points in one place are one place, and flows
/// between neighbours by the shape of the polygons between them.
struct Surface {
    /// Each point's place.
    place_of: Vec<u32>,
    /// Where each place is.
    places: Vec<Vec3>,
    /// The area around each place, and the way out of the surface there
    /// (zero where no polygon is).
    area: Vec<f64>,
    normals: Vec<Vec3>,
    /// How many unknowns: the places, then the middles of the polygons with
    /// more than four corners.
    unknowns: usize,
    /// (a, b, flow), a < b, each pair once.
    flows: Vec<(u32, u32, f32)>,
    /// The longest side of the box around the mesh.
    size: f32,
}

impl Surface {
    fn new(mesh: &PolyMesh) -> Self {
        let points = mesh.points();
        let (min, max) = mesh.bounds().unwrap_or((Vec3::ZERO, Vec3::ZERO));
        let size = (max - min).max_element().max(1e-6);
        let (place_of, places) = same_places(points, min, size * 1e-6);
        let mut area = vec![0.0f64; places.len()];
        let mut normals = vec![Vec3::ZERO; places.len()];
        let mut all: Vec<(u32, u32, f64)> = Vec::new();
        let mut unknowns = places.len();
        let mut middles: Vec<Vec3> = Vec::new();
        let first_middle = places.len();
        let mut corners: Vec<u32> = Vec::new();
        for f in 0..mesh.face_count() {
            corners.clear();
            corners.extend(mesh.face(f).iter().map(|&p| place_of[us(p)]));
            let normal = mesh.face_vector(f);
            for &c in &corners {
                normals[us(c)] += normal;
            }
            let middle = (corners.len() > 4).then(|| {
                middles.push(mesh.face_center(f));
                unknowns += 1;
                u32_index(unknowns - 1)
            });
            let mut triangle = |t: [u32; 3], share: f64| {
                let p = t.map(|i| {
                    if us(i) < first_middle {
                        places[us(i)]
                    } else {
                        middles[us(i) - first_middle]
                    }
                    .as_dvec3()
                });
                if t[0] == t[1] || t[1] == t[2] || t[2] == t[0] {
                    return;
                }
                let double = (p[1] - p[0]).cross(p[2] - p[0]).length();
                for i in 0..3 {
                    let (j, k) = ((i + 1) % 3, (i + 2) % 3);
                    if let Some(area) = area.get_mut(us(t[i])) {
                        *area += double / 6.0 * share;
                    }
                    // The flow along a side by the angle across from it.
                    let cot = (p[j] - p[i]).dot(p[k] - p[i]) / double.max(1e-30);
                    let flow = 0.5 * share * cot.clamp(-1e3, 1e3);
                    all.push((t[j].min(t[k]), t[j].max(t[k]), flow));
                }
            };
            match (corners.as_slice(), middle) {
                (&[a, b, c], _) => triangle([a, b, c], 1.0),
                // Both ways of cutting a quad, so none is preferred: a
                // mirrored mesh gets mirrored weights.
                (&[a, b, c, d], _) => {
                    for t in [[a, b, c], [a, c, d], [a, b, d], [b, c, d]] {
                        triangle(t, 0.5);
                    }
                }
                (corners, Some(m)) => {
                    for i in 0..corners.len() {
                        triangle([corners[i], corners[(i + 1) % corners.len()], m], 1.0);
                    }
                }
                _ => {}
            }
        }
        all.sort_unstable_by_key(|f| (f.0, f.1));
        let flows = all
            .chunk_by(|a, b| (a.0, a.1) == (b.0, b.1))
            .map(|same| {
                let flow: f64 = same.iter().map(|f| f.2).sum();
                (same[0].0, same[0].1, flow.max(LEAST_FLOW) as f32)
            })
            .collect();
        // A place without area still has to hold its warmth.
        let mean = area.iter().sum::<f64>() / area.len().max(1) as f64;
        for area in &mut area {
            *area = area.max(mean * 1e-6).max(1e-12);
        }
        Self {
            place_of,
            places,
            area,
            normals,
            unknowns,
            flows,
            size,
        }
    }
}

/// `points` closer together than `within` as one place each: the place of
/// each point, and where the places are.
fn same_places(points: &[Vec3], min: Vec3, within: f32) -> (Vec<u32>, Vec<Vec3>) {
    let cell = f64::from(within) * 8.0;
    let key = |p: Vec3| ((p - min).as_dvec3() / cell).floor().as_i64vec3();
    let mut in_cell: HashMap<glam::I64Vec3, Vec<u32>> = HashMap::with_capacity(points.len());
    let mut places: Vec<Vec3> = Vec::with_capacity(points.len());
    let mut place_of = Vec::with_capacity(points.len());
    for &p in points {
        let (low, high) = (key(p - Vec3::splat(within)), key(p + Vec3::splat(within)));
        let mut found = None;
        for x in low.x..=high.x {
            for y in low.y..=high.y {
                for z in low.z..=high.z {
                    if let Some(list) = in_cell.get(&glam::I64Vec3::new(x, y, z)) {
                        let near = list.iter().filter(|&&q| places[us(q)].distance(p) <= within);
                        found = near.copied().chain(found).min();
                    }
                }
            }
        }
        place_of.push(found.unwrap_or_else(|| {
            let place = u32_index(places.len());
            places.push(p);
            in_cell.entry(key(p)).or_default().push(place);
            place
        }));
    }
    (place_of, places)
}

/// Which bones warm each place, and how firmly.
struct Warmth {
    /// (place, joint, its share of the place).
    sources: Vec<(u32, u32, f32)>,
    /// How firmly each place is held at its bones' warmth (0: not at all).
    firmness: Vec<f64>,
}

impl Warmth {
    /// `None` only if a mesh this large has no search tree.
    fn new(mesh: &PolyMesh, surface: &Surface, bones: &[Bone], finding: Finding) -> Option<Self> {
        const PIECE: usize = 512;
        let bvh = Bvh::build(mesh);
        let places = &surface.places;
        let pieces = each(places.len().div_ceil(PIECE), |piece| {
            let mut order: Vec<(f32, u32)> = Vec::with_capacity(bones.len());
            let range = piece * PIECE..((piece + 1) * PIECE).min(places.len());
            range
                .map(|i| {
                    let p = places[i];
                    order.clear();
                    order.extend(
                        bones
                            .iter()
                            .enumerate()
                            .map(|(b, bone)| (bone.nearest(p).distance(p), u32_index(b))),
                    );
                    let few = TRIED.min(order.len());
                    if few < order.len() {
                        order.select_nth_unstable_by(few - 1, |a, b| a.0.total_cmp(&b.0).then(a.1.cmp(&b.1)));
                    }
                    let few = &mut order[..few];
                    few.sort_unstable_by(|a, b| a.0.total_cmp(&b.0).then(a.1.cmp(&b.1)));
                    let reach = |b: u32| {
                        let from = bones[us(b)].nearest(p);
                        reaches(mesh, &bvh, from, p, surface.normals[i], surface.size)
                    };
                    let found = few.iter().position(|&(_, b)| reach(b));
                    let mut near = Near::default();
                    // The nearest that reaches it, else (marked) the nearest.
                    let first = found.unwrap_or(0);
                    near.distance = few[first].0;
                    near.reached = found.is_some();
                    for &(d, b) in &few[first..] {
                        if d > near.distance * AS_NEAR + surface.size * 1e-7 {
                            break;
                        }
                        let joint = bones[us(b)].joint;
                        if !near.joints.contains(&joint) && (found.is_none() || reach(b)) {
                            near.joints.push(joint);
                        }
                    }
                    if near.joints.is_empty() {
                        near.joints.push(bones[us(few[first].1)].joint);
                    }
                    near
                })
                .collect::<Vec<_>>()
        });
        let near: Vec<Near> = pieces.into_iter().flatten().collect();

        // Loose parts: one that no bone reaches takes the nearest ones.
        let mut part: Vec<u32> = (0..u32_index(surface.unknowns)).collect();
        fn root(part: &mut [u32], mut i: u32) -> u32 {
            while part[us(i)] != i {
                part[us(i)] = part[us(part[us(i)])];
                i = part[us(i)];
            }
            i
        }
        for &(a, b, _) in &surface.flows {
            let (a, b) = (root(&mut part, a), root(&mut part, b));
            part[us(a.max(b))] = a.min(b);
        }
        let mut reached = vec![false; surface.unknowns];
        for (i, near) in near.iter().enumerate() {
            if near.reached {
                reached[us(root(&mut part, u32_index(i)))] = true;
            }
        }
        let least = f64::from(surface.size) * 1e-4;
        let mut out = Self {
            sources: Vec::with_capacity(near.len()),
            firmness: vec![0.0; near.len()],
        };
        for (i, near) in near.iter().enumerate() {
            let place = u32_index(i);
            if finding == Finding::Nearest {
                let joint = near.joints.iter().min().copied()?;
                out.sources.push((place, joint, 1.0));
                continue;
            }
            if !near.reached && reached[us(root(&mut part, place))] {
                continue; // out of sight: warmed by its neighbours only
            }
            out.firmness[i] = surface.area[i] / (f64::from(near.distance).powi(2) + least * least);
            let share = 1.0 / near.joints.len() as f32;
            out.sources.extend(near.joints.iter().map(|&j| (place, j, share)));
        }
        Some(out)
    }

    /// The places joint `joint` warms, with its share of each.
    fn of(&self, joint: usize) -> Vec<(u32, f32)> {
        self.sources
            .iter()
            .filter(|s| us(s.1) == joint)
            .map(|s| (s.0, s.2))
            .collect()
    }
}

/// The bones nearest to a place.
#[derive(Default)]
struct Near {
    distance: f32,
    reached: bool,
    joints: Vec<u32>,
}

/// Whether the surface point `to` (its way out: `normal`) can be reached from
/// `from` without leaving the mesh: the first polygon on the way is the one
/// it lies on, met from its inner side.
fn reaches(mesh: &PolyMesh, bvh: &Bvh, from: Vec3, to: Vec3, normal: Vec3, size: f32) -> bool {
    let way = to - from;
    let length = way.length();
    if length <= size * 1e-5 {
        return true;
    }
    match bvh.raycast(mesh.points(), from, way) {
        Some(hit) if hit.t <= 1.0 + 1e-3 => {
            // Not from the outside, and nothing in between.
            (1.0 - hit.t) * length <= (length * 1e-3).max(size * 1e-5) && mesh.face_vector(us(hit.face)).dot(way) > 0.0
        }
        // Slipped past the edges that meet there, or an open border.
        _ => normal.dot(way) > 0.0,
    }
}

/// The warmth of every place with the places of `source` held at their shares
/// (as firmly as `firmness` says), without the hardly warm ones. `None`:
/// stopped.
fn warmed(
    system: &System,
    source: &[(u32, f32)],
    (firmness, places): (&[f64], usize),
    go_on: &dyn Fn() -> bool,
) -> Option<Vec<(u32, f32)>> {
    let mut start = vec![0.0f64; firmness.len()];
    let mut right = vec![0.0f64; firmness.len()];
    for &(place, share) in source {
        start[us(place)] = f64::from(share);
        right[us(place)] = f64::from(share) * firmness[us(place)];
    }
    let warmth = system.solve(&right, start, PRECISION, go_on)?;
    // Rounding may leave a hair under 0 or over 1.
    let hardly = f64::from(SMALLEST) * 0.1;
    Some(
        warmth[..places]
            .iter()
            .enumerate()
            .filter(|(_, w)| w.is_finite() && **w > hardly)
            .map(|(i, &w)| (u32_index(i), w.min(1.0) as f32))
            .collect(),
    )
}

#[cfg(test)]
mod tests {
    #![allow(clippy::unwrap_used, reason = "test code")]

    use std::time::Instant;

    use super::*;
    use crate::primitives;

    fn found(mesh: &PolyMesh, bones: &[Bone], joints: usize, options: Options) -> Vec<Vec<f32>> {
        let weights = find(mesh, bones, joints, &options, &|_| true).unwrap();
        assert_eq!(weights.len(), joints);
        weights.iter().map(|w| w.iter().copied().collect()).collect()
    }

    fn sums_to_one(weights: &[Vec<f32>], most: usize) {
        for p in 0..weights[0].len() {
            let sum: f32 = weights.iter().map(|w| w[p]).sum();
            assert!((sum - 1.0).abs() < 1e-5, "point {p}: {sum}");
            assert!(weights.iter().all(|w| w[p] == 0.0 || (0.009..=1.0).contains(&w[p])));
            assert!(weights.iter().filter(|w| w[p] > 0.0).count() <= most, "point {p}");
        }
    }

    fn bone(joint: u32, from: [f32; 3], to: [f32; 3]) -> Bone {
        Bone {
            joint,
            from: from.into(),
            to: to.into(),
        }
    }

    /// Two bones along a cylinder that stands on Y, meeting in its middle.
    fn limb() -> [Bone; 2] {
        [
            bone(0, [0.0, -45.0, 0.0], [0.0, 0.0, 0.0]),
            bone(1, [0.0, 0.0, 0.0], [0.0, 45.0, 0.0]),
        ]
    }

    #[test]
    fn a_limb_is_stiff_along_its_bones_and_mixed_at_the_joint() {
        let mesh = primitives::cylinder(10.0, 100.0, 24, 40);
        let weights = found(&mesh, &limb(), 2, Options::default());
        sums_to_one(&weights, 4);
        for (p, point) in mesh.points().iter().enumerate() {
            // The other joint's share falls by e for each distance to the
            // bone, and ends at 1 %.
            if point.y.abs() > 42.0 {
                assert_eq!(weights[usize::from(point.y > 0.0)][p], 1.0, "{point}");
            } else if point.y.abs() > 30.0 {
                assert!(weights[usize::from(point.y > 0.0)][p] > 0.97, "{point}");
            } else if point.y.abs() < 1e-3 {
                assert!((weights[0][p] - 0.5).abs() < 0.01, "{}", weights[0][p]);
            }
        }
        // It changes steadily from one end to the other.
        let mut side: Vec<(f32, f32)> = mesh
            .points()
            .iter()
            .zip(&weights[1])
            .filter(|(p, _)| p.x > 9.99)
            .map(|(p, &w)| (p.y, w))
            .collect();
        side.sort_by(|a, b| a.0.total_cmp(&b.0));
        assert!(side.windows(2).all(|w| w[1].1 >= w[0].1 - 1e-4), "{side:?}");

        let stiff = found(
            &mesh,
            &limb(),
            2,
            Options {
                finding: Finding::Nearest,
                joints_per_point: 4,
            },
        );
        for (p, point) in mesh.points().iter().enumerate() {
            let upper = point.y > 1e-3;
            assert_eq!(stiff[usize::from(upper)][p], 1.0, "{point}");
            assert_eq!(stiff[usize::from(!upper)][p], 0.0);
        }
    }

    /// `mesh` twice: moved by `a` and by `b`, not connected.
    fn two(mesh: &PolyMesh, a: Vec3, b: Vec3) -> PolyMesh {
        let points = mesh.points();
        let all = points
            .iter()
            .map(|p| *p + a)
            .chain(points.iter().map(|p| *p + b))
            .collect();
        let shift = u32_index(points.len());
        let faces: Vec<Vec<u32>> = mesh
            .faces()
            .map(<[u32]>::to_vec)
            .chain(mesh.faces().map(|f| f.iter().map(|p| p + shift).collect()))
            .collect();
        PolyMesh::from_faces(all, faces).unwrap()
    }

    #[test]
    fn neither_of_two_parallel_tubes_takes_the_others_bone() {
        // Half a centimetre apart: much nearer than their own bones.
        let tube = primitives::cylinder(10.0, 100.0, 24, 20);
        let mesh = two(&tube, Vec3::X * -10.25, Vec3::X * 10.25);
        let bones = [
            bone(0, [-10.25, -45.0, 0.0], [-10.25, 45.0, 0.0]),
            // Close to the wall towards the other tube.
            bone(1, [2.0, -45.0, 0.0], [2.0, 45.0, 0.0]),
        ];
        let weights = found(&mesh, &bones, 2, Options::default());
        let half = tube.point_count();
        for p in 0..2 * half {
            assert_eq!(weights[usize::from(p >= half)][p], 1.0, "point {p}");
        }
    }

    #[test]
    fn a_mirrored_mesh_gets_mirrored_weights() {
        // A cross of a body and two arms, uneven on purpose, and its mirror
        // image with the faces turned round.
        let body = primitives::cylinder(12.0, 80.0, 17, 23);
        let bones = [
            bone(0, [1.0, -30.0, 2.0], [2.0, 5.0, 0.0]),
            bone(1, [2.0, 5.0, 0.0], [6.0, 33.0, 1.0]),
            bone(2, [2.0, 5.0, 0.0], [-6.0, 30.0, -3.0]),
        ];
        let flip = |p: Vec3| Vec3::new(-p.x, p.y, p.z);
        let faces: Vec<Vec<u32>> = body.faces().map(|f| f.iter().rev().copied().collect()).collect();
        let other = PolyMesh::from_faces(body.points().iter().map(|&p| flip(p)).collect(), faces).unwrap();
        let mirrored: Vec<Bone> = bones
            .iter()
            .map(|b| Bone {
                from: flip(b.from),
                to: flip(b.to),
                ..*b
            })
            .collect();
        let (a, b) = (
            found(&body, &bones, 3, Options::default()),
            found(&other, &mirrored, 3, Options::default()),
        );
        sums_to_one(&a, 4);
        for (a, b) in a.iter().zip(&b) {
            for (a, b) in a.iter().zip(b) {
                assert!((a - b).abs() < 2e-3, "{a} {b}");
            }
        }
    }

    #[test]
    fn open_seams_loose_parts_holes_and_points_alone_all_get_weights() {
        // Each face with points of its own: every edge an open seam.
        let whole = primitives::cylinder(10.0, 100.0, 12, 10);
        let points: Vec<Vec3> = whole.corner_points().iter().map(|&p| whole.points()[us(p)]).collect();
        let faces: Vec<Vec<u32>> = (0..whole.face_count())
            .map(|f| whole.corner_range(f).map(u32_index).collect())
            .collect();
        let torn = PolyMesh::from_faces(points, faces).unwrap();
        let (a, b) = (
            found(&whole, &limb(), 2, Options::default()),
            found(&torn, &limb(), 2, Options::default()),
        );
        for (corner, &p) in whole.corner_points().iter().enumerate() {
            assert!((a[1][us(p)] - b[1][corner]).abs() < 1e-4, "the seam does not tear");
        }

        // An eye in the head: no bone inside it, the nearest is taken.
        let eye = primitives::sphere(3.0, 12);
        let inside = two(&eye, Vec3::new(4.0, 40.0, 0.0), Vec3::new(4.0, -40.0, 0.0));
        let weights = found(&inside, &limb(), 2, Options::default());
        sums_to_one(&weights, 4);
        assert!((0..eye.point_count()).all(|p| weights[1][p] == 1.0));
        assert!((eye.point_count()..inside.point_count()).all(|p| weights[0][p] == 1.0));

        // A sheet with a hole in the plane of its bones; points alone.
        let sheet = primitives::plane(100.0, 100.0, 10, 10).with_faces_where(|f| f % 7 != 3);
        let flat = [
            bone(0, [-45.0, 0.0, 0.0], [0.0, 0.0, 0.0]),
            bone(1, [0.0, 0.0, 0.0], [45.0, 0.0, 0.0]),
        ];
        sums_to_one(&found(&sheet, &flat, 2, Options::default()), 4);
        let mut alone = PolyMesh::new();
        for x in 0..5u8 {
            alone.add_point(Vec3::X * (f32::from(x) - 2.0)).unwrap();
        }
        let weights = found(&alone, &flat, 2, Options::default());
        sums_to_one(&weights, 4);
        assert_eq!((weights[0][0], weights[1][4]), (1.0, 1.0));
    }

    #[test]
    fn nothing_to_go_by_gives_no_weights_and_stopping_gives_no_result() {
        let mesh = primitives::sphere(10.0, 12);
        let none = found(&mesh, &[], 2, Options::default());
        assert!(none.iter().flatten().all(|&w| w == 0.0));
        let broken = [bone(0, [f32::NAN; 3], [0.0; 3]), bone(9, [0.0; 3], [0.0; 3])];
        assert!(
            found(&mesh, &broken, 1, Options::default())[0]
                .iter()
                .all(|&w| w == 0.0)
        );
        assert_eq!(found(&PolyMesh::new(), &limb(), 2, Options::default())[0].len(), 0);
        let point = [bone(0, [0.0; 3], [0.0; 3])];
        assert!(found(&mesh, &point, 1, Options::default())[0].iter().all(|&w| w == 1.0));
        for at in [0.0, 0.1, 0.5] {
            assert!(find(&mesh, &limb(), 2, &Options::default(), &|done| done < at).is_none());
        }
    }

    #[test]
    fn no_more_joints_than_wanted_move_a_point() {
        let mesh = primitives::cylinder(10.0, 100.0, 24, 40);
        let bones: Vec<Bone> = (0..10u8)
            .map(|i| {
                let y = f32::from(i) * 9.0 - 45.0;
                bone(u32::from(i), [0.0, y, 0.0], [0.0, y + 9.0, 0.0])
            })
            .collect();
        for most in [1, 2, 3, 8] {
            let options = Options {
                joints_per_point: most,
                ..Options::default()
            };
            let weights = found(&mesh, &bones, 10, options);
            sums_to_one(&weights, most);
        }
    }

    /// `cargo test --release -p grid4d-geom --lib -- --ignored --nocapture skin_weights`
    #[test]
    #[ignore = "timing; run in release"]
    fn how_long_a_character_takes() {
        for (around, along) in [(100, 100), (200, 250), (400, 500)] {
            let mesh = primitives::cylinder(20.0, 180.0, around, along);
            let bones: Vec<Bone> = (0..60u8)
                .map(|i| {
                    let y = f32::from(i) * 3.0 - 90.0;
                    bone(u32::from(i), [0.0, y, 0.0], [0.0, y + 3.0, 0.0])
                })
                .collect();
            let start = Instant::now();
            let weights = find(&mesh, &bones, 60, &Options::default(), &|_| true).unwrap();
            println!(
                "{} polygons, {} joints: {:?}",
                mesh.face_count(),
                weights.len(),
                start.elapsed()
            );
        }
    }
}
