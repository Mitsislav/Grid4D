//! Changing the weights of a skin by hand (step 22.4,
//! `docs/reference/paint-joint-weights.md`): what a joint gains at a point
//! its other joints lose, locked ones apart, so the total stays at 100 %;
//! and the other side of a figure — which joint and which points lie there.

use std::sync::Arc;

use glam::Vec3;

use crate::{
    BitSet, PolyMesh, Topology,
    chunked::Chunked,
    sculpt::{WeightMode, WeightPaint},
    skin::{Changes, Share, Table, level},
    skin_weights::Options,
    u32_index, us,
};

/// Shares smaller than this are left out when others change.
const DUST: f32 = 1e-4;
/// Shares this close are the same: rounding alone is no change.
const SAME: f32 = 1e-6;

/// What a brush asks of one point for one joint.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Touch {
    pub point: u32,
    pub joint: u32,
    /// 0 – 1.
    pub strength: f32,
}

/// The weights of a mesh while they are changed: by joint, as a document
/// keeps them, and by point.
#[derive(Clone, Debug, Default)]
pub struct Shares {
    columns: Vec<Chunked<f32>>,
    table: Arc<Table>,
    locked: BitSet,
}

impl Shares {
    /// The weights of a mesh of `points` points: `columns` by joint with
    /// their `table`; the `locked` joints never change.
    #[must_use]
    pub fn new(points: usize, columns: Vec<Chunked<f32>>, table: &Arc<Table>, locked: BitSet) -> Self {
        let fits = table.point_count() == points && columns.iter().all(|c| c.len() == points);
        if fits {
            return Self {
                columns,
                table: Arc::clone(table),
                locked,
            };
        }
        let fitted = |column: &Chunked<f32>| -> Chunked<f32> {
            let values = column.iter().copied().chain(std::iter::repeat(0.0));
            values.take(points).collect::<Vec<f32>>().into()
        };
        let columns: Vec<_> = columns.iter().map(fitted).collect();
        let table = Table::new(points, &columns.iter().collect::<Vec<_>>());
        Self {
            columns,
            table: table.into(),
            locked,
        }
    }

    /// Every joint's weight by point.
    #[must_use]
    pub fn columns(&self) -> &[Chunked<f32>] {
        &self.columns
    }

    /// Every point's joints and their shares.
    #[must_use]
    pub fn table(&self) -> &Arc<Table> {
        &self.table
    }

    #[must_use]
    pub fn is_locked(&self, joint: usize) -> bool {
        self.locked.contains(joint)
    }

    /// What the locked joints of `point` hold.
    fn held(&self, point: usize) -> f32 {
        let locked = self
            .table
            .of(point)
            .iter()
            .filter(|s| self.locked.contains(us(s.joint)));
        locked.map(|s| s.weight).sum::<f32>().min(1.0)
    }

    /// Puts the rows of `changes` in place of those there; whether anything
    /// but rounding is different.
    fn put(&mut self, changes: &Changes) -> bool {
        if changes.is_empty() {
            return false;
        }
        for (point, row) in changes.iter() {
            let old = self.table.of(point);
            let gone = old.iter().filter(|o| row.iter().all(|s| s.joint != o.joint));
            let gone = gone.map(|o| Share { weight: 0.0, ..*o });
            for share in row.iter().copied().chain(gone) {
                let Some(column) = self.columns.get_mut(us(share.joint)) else {
                    continue;
                };
                let Some(&before) = column.get(point) else { continue };
                // A locked joint's weight only when the weights did not add
                // up to 1 before.
                let as_it_is = if self.locked.contains(us(share.joint)) {
                    (before - share.weight).abs() <= DUST
                } else {
                    before.to_bits() == share.weight.to_bits()
                };
                if !as_it_is && let Some(slot) = column.get_mut(point) {
                    *slot = share.weight;
                }
            }
        }
        self.table = Arc::new(self.table.replaced(changes));
        true
    }

    /// Adds `row` for `point` to `changes`, unless it is what is there.
    fn note(&self, changes: &mut Changes, point: usize, row: &mut [Share]) {
        level(row);
        let old = self.table.of(point);
        let same = old.len() == row.len()
            && row.iter().all(|s| {
                let before = old.iter().find(|o| o.joint == s.joint);
                before.is_some_and(|o| (o.weight - s.weight).abs() <= SAME)
            });
        if !same {
            changes.push(point, row);
        }
    }

    /// Makes the unlocked shares of `row` add up to what the locked ones of
    /// `point` leave, without those that are next to nothing (`kept` ones
    /// stay). `false`: `row` has nothing that could be raised.
    fn settle(&self, point: usize, row: &mut Vec<Share>, kept: impl Fn(u32) -> bool) -> bool {
        let locked = |s: &Share| self.locked.contains(us(s.joint));
        row.retain(|s| !locked(s) && s.weight > 0.0);
        let largest = row.iter().map(|s| s.weight).fold(0.0, f32::max);
        row.retain(|s| s.weight >= DUST || s.weight >= largest || kept(s.joint));
        let sum: f32 = row.iter().map(|s| s.weight).sum();
        let free = 1.0 - self.held(point);
        if sum <= 0.0 && free > SAME {
            return false;
        }
        row.iter_mut().for_each(|s| s.weight *= free / sum);
        row.retain(|s| s.weight > 0.0);
        row.extend(self.table.of(point).iter().filter(|s| locked(s)));
        true
    }

    /// One dab: `paint` for every one of `touches` (sorted here; of several
    /// for the same point and joint the strongest). Reads everything before it
    /// writes. Whether anything changed.
    pub fn paint(&mut self, touches: &mut Vec<Touch>, paint: WeightPaint, topology: &Topology) -> bool {
        if !paint.weight.is_finite() {
            return false;
        }
        touches.retain(|t| t.strength > 0.0 && !self.locked.contains(us(t.joint)));
        touches.sort_unstable_by(|a, b| {
            let by_place = (a.point, a.joint).cmp(&(b.point, b.joint));
            by_place.then(b.strength.total_cmp(&a.strength))
        });
        touches.dedup_by_key(|t| (t.point, t.joint));
        let mut changes = Changes::default();
        let mut row = Vec::new();
        for touched in touches.chunk_by(|a, b| a.point == b.point) {
            let point = us(touched[0].point);
            let done = if paint.mode == WeightMode::Smooth {
                let strongest = touched.iter().map(|t| t.strength).fold(0.0, f32::max);
                self.smoothed(point, strongest.min(1.0), topology, &mut row)
            } else {
                self.given(point, touched, paint, &mut row)
            };
            if done {
                self.note(&mut changes, point, &mut row);
            }
        }
        self.put(&changes)
    }

    /// The shares of `point` after its joints got what `touched` asks; the
    /// others keep their proportions in what is left.
    fn given(&self, point: usize, touched: &[Touch], paint: WeightPaint, row: &mut Vec<Share>) -> bool {
        row.clear();
        row.extend_from_slice(self.table.of(point));
        let target = paint.weight.clamp(0.0, 1.0);
        let is_asked = |joint: u32| touched.iter().any(|t| t.joint == joint);
        let free = 1.0 - self.held(point);
        let mut asked = 0.0;
        for touch in touched {
            let strength = touch.strength.min(1.0);
            let place = row.iter().position(|s| s.joint == touch.joint);
            let from = place.map_or(0.0, |i| row[i].weight);
            let weight = match paint.mode {
                WeightMode::Add => from + target * strength,
                WeightMode::Subtract => from - target * strength,
                WeightMode::Replace | WeightMode::Smooth => from + (target - from) * strength,
            };
            let weight = weight.clamp(0.0, free);
            asked += weight;
            match place {
                Some(i) => row[i].weight = weight,
                None => row.push(Share {
                    joint: touch.joint,
                    weight,
                }),
            }
        }
        let other = |s: &Share| !is_asked(s.joint) && !self.locked.contains(us(s.joint));
        let others: f32 = row.iter().filter(|s| other(s)).map(|s| s.weight).sum();
        if others > 0.0 {
            // What they ask for together at most fills what is free.
            let given = asked.min(free);
            let (more, less) = (if asked > 0.0 { given / asked } else { 0.0 }, (free - given) / others);
            for share in row.iter_mut() {
                if is_asked(share.joint) {
                    share.weight *= more;
                } else if !self.locked.contains(us(share.joint)) {
                    share.weight *= less;
                }
            }
        }
        // With nobody else to take the rest they get all that is free.
        self.settle(point, row, is_asked)
    }

    /// The shares of `point` drawn towards the mean of its neighbours'.
    fn smoothed(&self, point: usize, strength: f32, topology: &Topology, row: &mut Vec<Share>) -> bool {
        row.clear();
        let mut count = 0.0;
        for &edge in topology.point_edges(point) {
            let [a, b] = topology.edges()[us(edge)];
            let near = self.table.of(us(if us(a) == point { b } else { a }));
            count += f32::from(u8::from(!near.is_empty()));
            near.iter().for_each(|&share| add(row, share, 1.0));
        }
        if count == 0.0 {
            return false;
        }
        row.iter_mut().for_each(|s| s.weight *= strength / count);
        self.table.of(point).iter().for_each(|&s| add(row, s, 1.0 - strength));
        level(row);
        self.limit(row, 0.0, Options::MAX_JOINTS_PER_POINT);
        self.settle(point, row, |_| false)
    }

    /// Takes the unlocked shares under `below`, and those past the `at_most`
    /// largest, out of `row` (the largest first); the largest of all stays,
    /// and one unlocked one if there was any.
    fn limit(&self, row: &mut Vec<Share>, below: f32, at_most: usize) {
        let locked = |s: &Share| self.locked.contains(us(s.joint));
        let mut room = at_most.saturating_sub(row.iter().filter(|s| locked(s)).count()).max(1);
        let mut first = true;
        row.retain(|s| {
            if locked(s) {
                return true;
            }
            let stays = std::mem::take(&mut first) || (room > 0 && s.weight >= below);
            room -= usize::from(stays && room > 0);
            stays
        });
    }

    /// Sets every point's weights under `below` to nothing, and all but its
    /// `at_most` largest. Whether anything changed.
    pub fn clear_small(&mut self, below: f32, at_most: usize) -> bool {
        let mut changes = Changes::default();
        let mut row = Vec::new();
        for point in 0..self.table.point_count() {
            row.clear();
            row.extend_from_slice(self.table.of(point));
            let before = row.len();
            self.limit(&mut row, below, at_most);
            if row.len() < before && self.settle(point, &mut row, |_| true) {
                self.note(&mut changes, point, &mut row);
            }
        }
        self.put(&changes)
    }

    /// Makes one side of `mirror` like the other: the points before the plane
    /// (`from_front`) stay, those behind it get the shares of the place their
    /// image lies at, for the partners; points on the plane the mean of both.
    /// Whether anything changed.
    pub fn mirror(&mut self, mesh: &PolyMesh, mirror: &Mirror<'_>, partners: &[Option<u32>], from_front: bool) -> bool {
        let points = mesh.points();
        let on_plane = mirror.on_plane(points);
        let count = self.table.point_count().min(points.len());
        let image = |point: usize, out: &mut Vec<Share>| {
            out.clear();
            let distance = mirror.distance(points[point]) * if from_front { 1.0 } else { -1.0 };
            if distance.abs() <= on_plane {
                self.table.of(point).iter().for_each(|&s| add(out, s, 0.5));
                self.partners_of(point, 0.5, partners, out);
            } else if distance < 0.0 {
                let place = mirror.reflect(points[point]);
                let Some((face, at)) = mirror.near(mesh, place) else {
                    return false;
                };
                // The nearer a corner, the more it counts; one that is hit
                // alone.
                let near = |&p: &u32| points[us(p)].distance_squared(at);
                let hit = face.iter().find(|&p| near(p) <= on_plane * on_plane);
                let corners = hit.map_or(face, std::slice::from_ref);
                for p in corners {
                    let part = if hit.is_some() { 1.0 } else { 1.0 / near(p) };
                    self.partners_of(us(*p), part, partners, out);
                }
            } else {
                return false;
            }
            level(out);
            !out.is_empty()
        };
        // Looking for the nearest places takes the time: on several threads.
        let this = &*self;
        let found = on_threads(count, |points| {
            let mut changes = Changes::default();
            let mut row = Vec::new();
            for point in points {
                if image(point, &mut row) {
                    this.limit(&mut row, 0.0, Options::MAX_JOINTS_PER_POINT);
                    if this.settle(point, &mut row, |_| false) {
                        this.note(&mut changes, point, &mut row);
                    }
                }
            }
            changes
        });
        let mut changes = Changes::default();
        found.iter().for_each(|part| changes.append(part));
        self.put(&changes)
    }

    /// Adds `part` of the shares of `point` to `out`, each to the joint's
    /// partner; shares of joints without one are left out.
    fn partners_of(&self, point: usize, part: f32, partners: &[Option<u32>], out: &mut Vec<Share>) {
        for share in self.table.of(point) {
            if let Some(&Some(joint)) = partners.get(us(share.joint)) {
                add(out, Share { joint, ..*share }, part);
            }
        }
    }

    /// The shares of points an operation copied: each of `copies` those its
    /// original has in `table` — with `partners` for the joints of the other
    /// side; a joint without one keeps them —, one on the mirror's plane the
    /// mean of both.
    pub fn copy(&mut self, table: &Table, copies: &[crate::ops::Copied], partners: Option<&[Option<u32>]>) -> bool {
        let mut copies = copies.to_vec();
        copies.sort_unstable_by_key(|c| c.point);
        copies.dedup_by_key(|c| c.point);
        let mut changes = Changes::default();
        let mut row = Vec::new();
        for copy in copies {
            row.clear();
            let here = us(copy.point);
            if here >= self.table.point_count() {
                continue;
            }
            for &share in table.of(us(copy.of)) {
                let other = partners.and_then(|p| p.get(us(share.joint)).copied().flatten());
                let joint = other.unwrap_or(share.joint);
                add(&mut row, Share { joint, ..share }, 1.0);
                if copy.on_plane {
                    add(&mut row, share, 1.0);
                }
            }
            level(&mut row);
            self.note(&mut changes, here, &mut row);
        }
        self.put(&changes)
    }
}

/// `work` on the ranges that make up `0..count`, each on its own thread; the
/// results in order.
fn on_threads<T: Send>(count: usize, work: impl Fn(std::ops::Range<usize>) -> T + Sync) -> Vec<T> {
    let threads = std::thread::available_parallelism().map_or(1, usize::from).min(16);
    let each = count.div_ceil(threads).max(1024);
    std::thread::scope(|scope| {
        let work = &work;
        let mut workers = Vec::with_capacity(threads);
        for start in (0..count).step_by(each) {
            workers.push(scope.spawn(move || work(start..(start + each).min(count))));
        }
        let done = workers.into_iter().map(std::thread::ScopedJoinHandle::join);
        done.map(|result| result.unwrap_or_else(|panic| std::panic::resume_unwind(panic)))
            .collect()
    })
}

/// Adds `part` of `share` to its joint's in `row`.
fn add(row: &mut Vec<Share>, share: Share, part: f32) {
    let weight = share.weight * part;
    match row.iter_mut().find(|s| s.joint == share.joint) {
        Some(known) => known.weight += weight,
        None if weight > 0.0 => row.push(Share { weight, ..share }),
        None => {}
    }
}

/// Points this close to a mirror plane, as a share of the mesh's size, lie
/// on it.
const ON_PLANE: f32 = 1e-4;
/// How far from its mirrored place a joint's partner may be, as a share of
/// the mesh's size.
const PARTNER: f32 = 0.02;

/// The size of the box around `points`: its diagonal.
#[must_use]
pub fn size_of(points: &[Vec3]) -> f32 {
    let (low, high) = points
        .iter()
        .filter(|p| p.is_finite())
        .fold((Vec3::INFINITY, Vec3::NEG_INFINITY), |(low, high), &p| {
            (low.min(p), high.max(p))
        });
    if low.x <= high.x { (high - low).length() } else { 0.0 }
}

/// For every joint (at its place when the mesh was bound; `None`: missing) the
/// one on the other side of a mirror: the nearest to its mirrored place, not
/// further than 2 % of `size`, each the partner of one only — of joints in the
/// same place the first with the first. A joint on the plane is its own.
#[must_use]
pub fn partners(places: &[Option<Vec3>], reflect: impl Fn(Vec3) -> Vec3, size: f32) -> Vec<Option<u32>> {
    let within = size * PARTNER;
    let mut pairs: Vec<(u32, u32, u32)> = Vec::new();
    for (i, a) in places.iter().enumerate() {
        let Some(image) = a.map(&reflect) else { continue };
        for (j, b) in places.iter().enumerate().skip(i) {
            if let Some(distance) = b.map(|b| b.distance(image))
                && distance <= within
            {
                // In steps, so rounding does not decide between equals.
                let step = if within > 0.0 { distance / within * 64.0 } else { 0.0 };
                pairs.push((step.round() as u32, u32_index(i), u32_index(j)));
            }
        }
    }
    pairs.sort_unstable();
    let mut partners = vec![None; places.len()];
    for (_, i, j) in pairs {
        if partners[us(i)].is_none() && partners[us(j)].is_none() {
            partners[us(i)] = Some(j);
            partners[us(j)] = Some(i);
        }
    }
    partners
}

/// The point of a mesh's surface nearest to a place, with its polygon.
pub type Nearest<'a> = &'a (dyn Fn(Vec3) -> Option<(Vec3, u32)> + Sync);

/// A plane a mesh is mirrored at.
#[derive(Clone, Copy)]
pub struct Mirror<'a> {
    pub origin: Vec3,
    /// Of length 1; towards the front.
    pub normal: Vec3,
    pub nearest: Nearest<'a>,
}

impl Mirror<'_> {
    #[must_use]
    pub fn distance(&self, place: Vec3) -> f32 {
        (place - self.origin).dot(self.normal)
    }

    #[must_use]
    pub fn reflect(&self, place: Vec3) -> Vec3 {
        place - self.normal * (2.0 * self.distance(place))
    }

    fn on_plane(&self, points: &[Vec3]) -> f32 {
        size_of(points) * ON_PLANE
    }

    /// See [`near`].
    fn near<'m>(&self, mesh: &'m PolyMesh, place: Vec3) -> Option<(&'m [u32], Vec3)> {
        near(mesh, self.nearest, place)
    }
}

/// The corners of the polygon nearest to `place` and the point of the surface
/// there, unless it is further away than the polygon's longest edge: then
/// nothing of the mesh is there.
fn near<'m>(mesh: &'m PolyMesh, nearest: Nearest<'_>, place: Vec3) -> Option<(&'m [u32], Vec3)> {
    let (at, face) = nearest(place)?;
    let corners = mesh.face(us(face));
    let point = |i: usize| mesh.points()[us(corners[i % corners.len()])];
    let longest = (0..corners.len()).map(|i| point(i).distance_squared(point(i + 1)));
    (at.distance_squared(place) <= longest.fold(0.0, f32::max)).then_some((corners, at))
}

/// What the brush's mirrors need to paint the other sides of a mesh: which
/// points and joints lie there. Made of the mesh's own shape, so it holds in
/// every pose.
#[derive(Clone, Debug, Default)]
pub struct OtherSides {
    axes: [bool; 3],
    /// By point: before (1), on (0) or behind (−1) each axis's plane.
    sides: Vec<[i8; 3]>,
    ways: Vec<Way>,
}

/// One combination of mirrors.
#[derive(Clone, Debug, Default)]
struct Way {
    flipped: [bool; 3],
    partners: Vec<Option<u32>>,
    /// Which points get what is painted at each point: `points` from
    /// `starts[p]` to `starts[p + 1]`.
    starts: Vec<u32>,
    points: Vec<u32>,
}

impl OtherSides {
    /// For the mirrors across the mesh's own axes that are on in `axes`;
    /// `joints`: their places when the mesh was bound.
    #[must_use]
    pub fn new(mesh: &PolyMesh, nearest: Nearest<'_>, axes: [bool; 3], joints: &[Option<Vec3>]) -> Self {
        let points = mesh.points();
        let size = size_of(points);
        let on_plane = size * ON_PLANE;
        let side = |v: f32| i8::from(v > on_plane) - i8::from(v < -on_plane);
        let ways = (1..8u8).filter_map(|bits| {
            let flipped = [0, 1, 2].map(|axis| bits & (1 << axis) != 0);
            (0..3).all(|a| axes[a] || !flipped[a]).then(|| {
                let sign = Vec3::from_array(flipped.map(|f| if f { -1.0 } else { 1.0 }));
                let nearest_point = |q: &Vec3| -> u32 {
                    let place = *q * sign;
                    let Some((corners, at)) = near(mesh, nearest, place) else {
                        return u32::MAX;
                    };
                    let far = |p: &&u32| points[us(**p)].distance_squared(at);
                    let first = corners.iter().min_by(|a, b| far(a).total_cmp(&far(b)));
                    first.copied().unwrap_or(u32::MAX)
                };
                let images = on_threads(points.len(), |part| {
                    points[part].iter().map(nearest_point).collect::<Vec<_>>()
                })
                .concat();
                let mut starts = vec![0u32; points.len() + 1];
                for &p in images.iter().filter(|&&p| p != u32::MAX) {
                    starts[us(p) + 1] += 1;
                }
                for i in 0..points.len() {
                    starts[i + 1] += starts[i];
                }
                let mut next = starts.clone();
                let mut taken = vec![0u32; us(starts[points.len()])];
                for (q, &p) in images.iter().enumerate().filter(|(_, p)| **p != u32::MAX) {
                    taken[us(next[us(p)])] = u32_index(q);
                    next[us(p)] += 1;
                }
                Way {
                    flipped,
                    partners: partners(joints, |place| place * sign, size),
                    starts,
                    points: taken,
                }
            })
        });
        Self {
            axes,
            sides: points.iter().map(|p| p.to_array().map(side)).collect(),
            ways: ways.collect(),
        }
    }

    /// The side `corners` (of a polygon) lie on together.
    #[must_use]
    pub fn side_of(&self, corners: &[u32]) -> [i8; 3] {
        [0, 1, 2].map(|axis| {
            let sides = corners.iter().filter_map(|&p| self.sides.get(us(p)));
            let sum: i32 = sides.map(|s| i32::from(s[axis])).sum();
            i8::from(sum > 0) - i8::from(sum < 0)
        })
    }

    /// What `samples` (points with their strengths) of a dab whose centre is on
    /// the side `home` ask for `joint`: each point's own on that side, and its
    /// images' on the others.
    pub fn touch(&self, samples: &[(u32, f32)], joint: u32, home: [i8; 3], out: &mut Vec<Touch>) {
        let side = |p: u32| self.sides.get(us(p)).copied().unwrap_or_default();
        for &(point, strength) in samples {
            let own = side(point);
            if (0..3).any(|a| self.axes[a] && own[a] * home[a] < 0) {
                continue;
            }
            out.push(Touch { point, joint, strength });
            for way in &self.ways {
                let Some(&Some(joint)) = way.partners.get(us(joint)) else {
                    continue;
                };
                let (Some(&from), Some(&to)) = (way.starts.get(us(point)), way.starts.get(us(point) + 1)) else {
                    continue;
                };
                for &point in &way.points[us(from)..us(to)] {
                    let there = side(point);
                    if (0..3).all(|a| !way.flipped[a] || there[a] * home[a] <= 0) {
                        out.push(Touch { point, joint, strength });
                    }
                }
            }
        }
    }
}

#[cfg(test)]
mod tests {
    #![allow(clippy::unwrap_used, reason = "test code")]

    use proptest::prelude::*;

    use super::*;
    use crate::{Bvh, primitives, sculpt};

    const ADD: WeightPaint = WeightPaint {
        mode: WeightMode::Add,
        weight: 1.0,
    };

    fn shares(rows: &[&[f32]], locked: &[usize]) -> Shares {
        let joints = rows.iter().map(|r| r.len()).max().unwrap_or(0);
        let column = |j: usize| {
            rows.iter()
                .map(|r| r.get(j).copied().unwrap_or(0.0))
                .collect::<Vec<f32>>()
        };
        let columns: Vec<Chunked<f32>> = (0..joints).map(|j| column(j).into()).collect();
        let table = Table::new(rows.len(), &columns.iter().collect::<Vec<_>>());
        Shares::new(rows.len(), columns, &table.into(), locked.iter().copied().collect())
    }

    fn row(shares: &Shares, point: usize) -> Vec<f32> {
        shares.columns.iter().map(|c| *c.get(point).unwrap()).collect()
    }

    fn is(found: &[f32], expected: &[f32]) {
        assert_eq!(found.len(), expected.len());
        let near = found.iter().zip(expected).all(|(a, b)| (a - b).abs() < 1e-5);
        assert!(near, "{found:?} is not {expected:?}");
    }

    /// The table says what the columns do.
    fn agrees(shares: &Shares) -> Result<(), TestCaseError> {
        let again = Table::new(shares.table.point_count(), &shares.columns.iter().collect::<Vec<_>>());
        for point in 0..shares.table.point_count() {
            let (known, right) = (shares.table.of(point), again.of(point));
            prop_assert_eq!(known.len(), right.len());
            for share in known {
                let other = right.iter().find(|s| s.joint == share.joint).unwrap();
                prop_assert!((share.weight - other.weight).abs() < 1e-5);
            }
        }
        Ok(())
    }

    fn touch(point: u32, joint: u32, strength: f32) -> Touch {
        Touch { point, joint, strength }
    }

    fn dab(shares: &mut Shares, touches: &[Touch], mode: WeightMode, weight: f32) -> bool {
        let line = Topology::build(&primitives::plane(10.0, 10.0, 4, 4));
        shares.paint(&mut touches.to_vec(), WeightPaint { mode, weight }, &line)
    }

    #[test]
    fn what_a_joint_gains_the_others_lose_in_proportion() {
        let mut s = shares(&[&[0.4, 0.4, 0.2]], &[]);
        assert!(dab(&mut s, &[touch(0, 0, 0.3)], WeightMode::Add, 1.0));
        is(&row(&s, 0), &[0.7, 0.2, 0.1]);
        assert!(dab(&mut s, &[touch(0, 0, 1.0)], WeightMode::Subtract, 0.4));
        is(&row(&s, 0), &[0.3, 0.466_667, 0.233_333]);
        assert!(dab(&mut s, &[touch(0, 2, 0.5)], WeightMode::Replace, 1.0));
        is(&row(&s, 0), &[0.15, 0.233_333, 0.616_667]);
        assert!(dab(&mut s, &[touch(0, 1, 1.0)], WeightMode::Add, 1.0));
        is(&row(&s, 0), &[0.0, 1.0, 0.0]);
        // Nobody else is there to take it.
        assert!(!dab(&mut s, &[touch(0, 1, 1.0)], WeightMode::Subtract, 0.5));
        assert!(!dab(&mut s, &[touch(0, 1, 1.0)], WeightMode::Add, 0.5));
        assert!(!dab(&mut s, &[touch(0, 0, 0.0)], WeightMode::Add, 0.5));
    }

    #[test]
    fn a_locked_joint_keeps_its_share_and_cannot_be_painted() {
        let mut s = shares(&[&[0.5, 0.3, 0.2]], &[0]);
        assert!(dab(&mut s, &[touch(0, 1, 1.0)], WeightMode::Add, 1.0));
        is(&row(&s, 0), &[0.5, 0.5, 0.0]);
        assert!(!dab(&mut s, &[touch(0, 0, 1.0)], WeightMode::Add, 1.0));
        // Only the locked one could take it.
        assert!(!dab(&mut s, &[touch(0, 1, 1.0)], WeightMode::Subtract, 1.0));
        is(&row(&s, 0), &[0.5, 0.5, 0.0]);
        // Everything is locked away.
        let mut s = shares(&[&[1.0, 0.0]], &[0]);
        assert!(!dab(&mut s, &[touch(0, 1, 1.0)], WeightMode::Add, 1.0));
    }

    #[test]
    fn the_first_joint_painted_on_a_free_point_gets_it_whole() {
        let mut s = shares(&[&[0.0, 0.0], &[0.0, 0.0]], &[]);
        assert!(!dab(&mut s, &[touch(1, 1, 0.3)], WeightMode::Subtract, 1.0));
        assert!(dab(&mut s, &[touch(1, 1, 0.3)], WeightMode::Add, 1.0));
        is(&row(&s, 1), &[0.0, 1.0]);
        is(&row(&s, 0), &[0.0, 0.0]);
        assert!(s.table().of(0).is_empty());
    }

    #[test]
    fn two_joints_asked_for_at_one_point_are_served_alike() {
        let mut s = shares(&[&[0.3, 0.3, 0.4]], &[]);
        let both = [touch(0, 1, 0.1), touch(0, 0, 0.1), touch(0, 0, 0.05)];
        assert!(dab(&mut s, &both, WeightMode::Add, 1.0));
        is(&row(&s, 0), &[0.4, 0.4, 0.2]);
        assert!(dab(&mut s, &both[..2], WeightMode::Add, 1.0));
        assert!(!dab(&mut s, &both[..2], WeightMode::Add, 1.0));
        is(&row(&s, 0), &[0.5, 0.5, 0.0]);
    }

    #[test]
    fn smoothing_leads_to_the_neighbours_mean_and_leaves_locked_joints() {
        // A strip of three points in a row, seen as a plane of 2 × 1 squares.
        let mesh = primitives::plane(20.0, 10.0, 2, 1);
        let topology = Topology::build(&mesh);
        let one = |p: Vec3| if p.x > 1.0 { [0.0, 1.0, 0.0] } else { [0.8, 0.0, 0.2] };
        let rows: Vec<_> = mesh.points().iter().map(|&p| one(p)).collect();
        let rows: Vec<&[f32]> = rows.iter().map(|r| &r[..]).collect();
        let middle = mesh.points().iter().position(|p| p.x.abs() < 1.0).unwrap();
        for (locked, expected) in [
            (vec![], [0.533_333, 0.333_333, 0.133_333]),
            (vec![2], [0.492_3, 0.307_7, 0.2]),
        ] {
            let mut s = shares(&rows, &locked);
            let smooth = WeightPaint {
                mode: WeightMode::Smooth,
                weight: 0.0,
            };
            assert!(s.paint(&mut vec![touch(u32_index(middle), 0, 1.0)], smooth, &topology));
            let found = row(&s, middle);
            let near = found.iter().zip(expected).all(|(a, b)| (a - b).abs() < 1e-3);
            assert!(near, "{found:?} is not {expected:?}");
        }
    }

    #[test]
    fn small_weights_are_cleared_but_never_the_last() {
        let mut s = shares(
            &[
                &[0.9, 0.005, 0.095],
                &[0.3, 0.3, 0.4],
                &[0.004, 0.996, 0.0],
                &[0.0, 0.0, 0.0],
            ],
            &[0],
        );
        assert!(s.clear_small(0.01, 8));
        is(&row(&s, 0), &[0.9, 0.0, 0.1]);
        is(&row(&s, 1), &[0.3, 0.3, 0.4]);
        is(&row(&s, 2), &[0.004, 0.996, 0.0]);
        assert!(!s.clear_small(0.01, 8), "again: nothing left to clear");
        assert!(s.clear_small(0.0, 2));
        is(&row(&s, 1), &[0.3, 0.0, 0.7]);
        assert!(!s.clear_small(0.9, 1), "each keeps an unlocked joint, if it has one");
    }

    #[test]
    fn a_stroke_copies_only_the_pieces_it_touches() {
        let points = crate::chunked::CHUNK_SIZE * 3;
        let column = |w: f32| Chunked::filled(points, w);
        let columns = vec![column(0.5), column(0.5), column(0.0)];
        let table = Table::new(points, &columns.iter().collect::<Vec<_>>()).into();
        let before = Shares::new(points, columns, &table, BitSet::new());
        let mut after = before.clone();
        assert!(dab(&mut after, &[touch(5, 0, 1.0)], WeightMode::Add, 0.2));
        let shared = |j: usize| {
            let pieces = before.columns[j].chunks().zip(after.columns[j].chunks());
            pieces.map(|(a, b)| a.as_ptr() == b.as_ptr()).collect::<Vec<_>>()
        };
        assert_eq!([shared(0), shared(1)], [[false, true, true], [false, true, true]]);
        assert!(before.columns[2].shares(&after.columns[2]), "not touched at all");
        is(&row(&before, 5), &[0.5, 0.5, 0.0]);
    }

    #[test]
    fn weights_shorter_or_longer_than_the_mesh_are_fitted() {
        let s = shares(&[&[0.5, 0.5], &[1.0, 0.0]], &[]);
        let longer = Shares::new(4, s.columns.clone(), &s.table, BitSet::new());
        assert_eq!((longer.columns[1].len(), longer.table.point_count()), (4, 4));
        assert_eq!(longer.table.of(0), s.table.of(0));
        assert!(longer.table.of(3).is_empty());
        let shorter = Shares::new(1, s.columns.clone(), &s.table, BitSet::new());
        assert_eq!((shorter.columns[0].len(), shorter.table.point_count()), (1, 1));
    }

    #[test]
    fn partners_are_found_by_place() {
        let at = |x: f32, y: f32| Some(Vec3::new(x, y, 0.0));
        let places = [
            at(0.0, 100.0),  // 0 spine: its own
            at(10.0, 90.0),  // 1 left hip
            at(10.0, 90.0),  // 2 left hip's twist, in the same place
            at(-10.1, 90.2), // 3 right hip
            at(-10.1, 90.2), // 4 right hip's twist
            at(40.0, 10.0),  // 5 only on one side
            None,            // 6 missing
            at(0.0, 100.0),  // 7 a second one in the spine's place
        ];
        let flip = |p: Vec3| p * Vec3::new(-1.0, 1.0, 1.0);
        let found = partners(&places, flip, 200.0);
        assert_eq!(
            found,
            [Some(0), Some(3), Some(4), Some(1), Some(2), None, None, Some(7)]
        );
        assert_eq!(
            partners(&places[..2], flip, 0.0),
            [Some(0), None],
            "a mesh without size"
        );
    }

    /// A tube along X with joints at −50, 0 and 50, moved by the height given.
    fn tube(segments: u32) -> (PolyMesh, Bvh) {
        let mut mesh = primitives::cylinder(10.0, 100.0, 12, segments);
        mesh.points_mut()
            .iter_mut()
            .for_each(|p| *p = Vec3::new(p.y, -p.x, p.z));
        let bvh = Bvh::build(&mesh);
        (mesh, bvh)
    }

    const JOINTS: [Option<Vec3>; 3] = [
        Some(Vec3::new(-50.0, 0.0, 0.0)),
        Some(Vec3::ZERO),
        Some(Vec3::new(50.0, 0.0, 0.0)),
    ];

    fn image_of(mesh: &PolyMesh, point: usize) -> usize {
        let place = mesh.points()[point] * Vec3::new(-1.0, 1.0, 1.0);
        mesh.points().iter().position(|p| p.distance(place) < 1e-2).unwrap()
    }

    fn is_symmetric(mesh: &PolyMesh, s: &Shares) -> bool {
        (0..mesh.point_count()).all(|p| {
            let [a, b, c] = row(s, p)[..] else { panic!() };
            let there = row(s, image_of(mesh, p));
            there.iter().zip([c, b, a]).all(|(a, b)| (a - b).abs() < 1e-4)
        })
    }

    #[test]
    fn a_mirrored_brush_paints_the_partner_on_the_other_side_in_every_pose() {
        let (mesh, bvh) = tube(10);
        let nearest = |p: Vec3| bvh.nearest(mesh.points(), p);
        let others = OtherSides::new(&mesh, &nearest, [true, false, false], &JOINTS);
        let middle: Vec<&[f32]> = vec![&[0.0, 1.0, 0.0]; mesh.point_count()];
        let mut s = shares(&middle, &[]);
        // Bent: only the front half has moved.
        let mut bent = mesh.clone();
        for p in bent.points_mut() {
            if p.x > 0.0 {
                *p = Vec3::new(0.0, p.x, 0.0) + Vec3::new(-p.y, 0.0, p.z);
            }
        }
        let mut surface = sculpt::Surface::new(bent);
        let brush = sculpt::Settings {
            radius: 35.0,
            strength: 1.0,
            world_units: true,
            ..sculpt::Settings::default()
        };
        let brush = brush.dab(None, false, false);
        let end = Vec3::new(0.0, 50.0, 0.0);
        assert!(surface.paint_shares(end, brush, None, (2, ADD), Some(&others), &mut s));
        let tip = (0..mesh.point_count()).find(|&p| mesh.points()[p].x > 49.0).unwrap();
        assert!(row(&s, tip)[2] > 0.5);
        assert!(is_symmetric(&mesh, &s));
        // On the plane the brush serves both sides, and the middle joint its own.
        surface.finish(false);
        for joint in [2, 1] {
            let at = Vec3::new(1.0, 10.0, 0.0);
            surface.paint_shares(at, brush, None, (joint, ADD), Some(&others), &mut s);
            surface.finish(false);
            assert!(is_symmetric(&mesh, &s), "joint {joint}");
        }
        // Without partners the other side stays as it is.
        let alone = OtherSides::new(&mesh, &nearest, [true, false, false], &JOINTS[1..]);
        let first: Vec<&[f32]> = vec![&[1.0, 0.0]; mesh.point_count()];
        let mut s = shares(&first, &[]);
        assert!(surface.paint_shares(end, brush, None, (1, ADD), Some(&alone), &mut s));
        assert!(row(&s, tip)[1] > 0.5);
        assert_eq!(row(&s, image_of(&mesh, tip)), [1.0, 0.0]);
    }

    #[test]
    fn a_side_is_made_like_the_other_and_stays_so() {
        let (mesh, bvh) = tube(10);
        let nearest = |p: Vec3| bvh.nearest(mesh.points(), p);
        let mirror = Mirror {
            origin: Vec3::ZERO,
            normal: Vec3::X,
            nearest: &nearest,
        };
        let partners = partners(&JOINTS, |p| mirror.reflect(p), size_of(mesh.points()));
        let of = |p: &Vec3| {
            let end = (p.x / 50.0).clamp(0.0, 1.0);
            [0.0, 1.0 - end, end]
        };
        let rows: Vec<_> = mesh.points().iter().map(of).collect();
        let rows: Vec<&[f32]> = rows.iter().map(|r| &r[..]).collect();
        for from_front in [true, false] {
            let mut s = shares(&rows, &[]);
            assert!(!is_symmetric(&mesh, &s));
            assert!(s.mirror(&mesh, &mirror, &partners, from_front));
            assert!(is_symmetric(&mesh, &s));
            let tip = (0..mesh.point_count()).find(|&p| mesh.points()[p].x < -49.0).unwrap();
            is(
                &row(&s, tip),
                if from_front { &[1.0, 0.0, 0.0] } else { &[0.0, 1.0, 0.0] },
            );
            assert!(!s.mirror(&mesh, &mirror, &partners, from_front), "again: no change");
        }
        // A locked joint keeps its weights where it has them.
        let mut s = shares(&rows, &[1]);
        let before: Vec<f32> = s.columns[1].iter().copied().collect();
        s.mirror(&mesh, &mirror, &partners, true);
        assert!(s.columns[1].iter().copied().eq(before));
    }

    #[test]
    fn sides_with_other_polygons_are_mixed_from_what_lies_there() {
        // The front half with 10 rings, the back one with 7: joined as two
        // loose parts.
        let half = |rings: u32, sign: f32| {
            let mut m = primitives::plane(20.0, 100.0, 2, rings);
            m.points_mut()
                .iter_mut()
                .for_each(|p| *p = Vec3::new(sign * (p.z + 50.0), p.x, 0.0));
            m
        };
        let (front, back) = (half(10, 1.0), half(7, -1.0));
        let points: Vec<Vec3> = front.points().iter().chain(back.points()).copied().collect();
        let shift = u32_index(front.point_count());
        let moved = back.faces().map(|f| f.iter().map(|p| p + shift).collect::<Vec<_>>());
        let faces: Vec<Vec<u32>> = front.faces().map(<[u32]>::to_vec).chain(moved).collect();
        let mesh = PolyMesh::from_faces(points, faces).unwrap();
        let bvh = Bvh::build(&mesh);
        let nearest = |p: Vec3| bvh.nearest(mesh.points(), p);
        let mirror = Mirror {
            origin: Vec3::ZERO,
            normal: Vec3::X,
            nearest: &nearest,
        };
        let joints = [
            Some(Vec3::new(-100.0, 0.0, 0.0)),
            Some(Vec3::ZERO),
            Some(Vec3::new(100.0, 0.0, 0.0)),
        ];
        let partners = partners(&joints, |p| mirror.reflect(p), size_of(mesh.points()));
        assert_eq!(partners, [Some(2), Some(1), Some(0)]);
        let rows: Vec<_> = mesh
            .points()
            .iter()
            .map(|p| {
                if p.x > 0.0 {
                    [0.0, 1.0 - p.x / 100.0, p.x / 100.0]
                } else {
                    [0.0, 1.0, 0.0]
                }
            })
            .collect();
        let mut s = shares(&rows.iter().map(|r| &r[..]).collect::<Vec<_>>(), &[]);
        assert!(s.mirror(&mesh, &mirror, &partners, true));
        for (p, place) in mesh.points().iter().enumerate().filter(|(_, p)| p.x < -1.0) {
            let found = row(&s, p);
            assert!((found.iter().sum::<f32>() - 1.0).abs() < 1e-5);
            assert!((found[0] + place.x / 100.0).abs() < 0.06, "{place}: {found:?}");
            assert_eq!(found[2], 0.0);
        }
    }

    #[test]
    fn a_part_on_one_side_only_takes_nothing_from_the_other() {
        let (tube, _) = tube(4);
        // A bag of its own far below the back half.
        let bag = primitives::cube(Vec3::splat(6.0), [1, 1, 1]);
        let shift = u32_index(tube.point_count());
        let points = tube.points().iter().copied();
        let points: Vec<_> = points
            .chain(bag.points().iter().map(|&p| p + Vec3::new(-30.0, -80.0, 0.0)))
            .collect();
        let faces = bag.faces().map(|f| f.iter().map(|p| p + shift).collect::<Vec<_>>());
        let faces: Vec<_> = tube.faces().map(<[u32]>::to_vec).chain(faces).collect();
        let mesh = PolyMesh::from_faces(points, faces).unwrap();
        let bvh = Bvh::build(&mesh);
        let nearest = |p: Vec3| bvh.nearest(mesh.points(), p);
        let others = OtherSides::new(&mesh, &nearest, [true, false, false], &JOINTS);
        let all: Vec<_> = (0..shift).map(|p| (p, 1.0)).collect();
        let mut out = Vec::new();
        others.touch(&all, 2, [1, 0, 0], &mut out);
        assert!(out.iter().all(|t| t.point < shift));
        assert!(out.iter().any(|t| t.joint == 0) && out.iter().any(|t| t.joint == 2));
    }

    #[test]
    fn copies_take_their_originals_shares() {
        let old = shares(&[&[0.6, 0.0, 0.4], &[0.5, 0.5, 0.0]], &[]);
        let mut new = shares(&[&[0.6, 0.0, 0.4], &[0.5, 0.5, 0.0], &[1.0, 0.0, 0.0], &[0.0; 3]], &[]);
        let copied = |point, of, on_plane| crate::ops::Copied { point, of, on_plane };
        let partners = [Some(1), Some(0), None];
        assert!(new.copy(&old.table, &[copied(3, 1, false), copied(2, 0, false)], None));
        is(&row(&new, 2), &[0.6, 0.0, 0.4]);
        is(&row(&new, 3), &[0.5, 0.5, 0.0]);
        assert!(new.copy(&old.table, &[copied(2, 0, false), copied(0, 0, true)], Some(&partners)));
        is(&row(&new, 2), &[0.0, 0.6, 0.4]);
        is(&row(&new, 0), &[0.3, 0.3, 0.4]);
    }

    #[test]
    fn a_surface_follows_a_pose() {
        let (mesh, _) = tube(10);
        let mut surface = sculpt::Surface::new(mesh.clone());
        let moved: Vec<Vec3> = mesh.points().iter().map(|p| p.rotate_z(0.7) + Vec3::Y * 40.0).collect();
        assert!(surface.follow(&moved));
        assert!(!surface.follow(&moved[1..]));
        let mut there = mesh;
        there.points_mut().copy_from_slice(&moved);
        let fresh = sculpt::Surface::new(there);
        for i in 0..40 {
            let origin = Vec3::new(i as f32 * 3.0 - 60.0, 45.0, 100.0);
            let (a, b) = (surface.hit(origin, -Vec3::Z), fresh.hit(origin, -Vec3::Z));
            assert_eq!(a.is_some(), b.is_some());
            assert!(a.zip(b).is_none_or(|(a, b)| a.distance(b) < 1e-3));
            assert_eq!(surface.point_at(origin, -Vec3::Z), fresh.point_at(origin, -Vec3::Z));
        }
    }

    fn any_mode() -> impl Strategy<Value = WeightMode> {
        prop::sample::select(WeightMode::ALL.to_vec())
    }

    proptest! {
        #![proptest_config(ProptestConfig::with_cases(48))]
        #[test]
        fn totals_stay_whole_and_locked_joints_as_they_were(
            seed in prop::collection::vec(prop::collection::vec(0.0f32..1.0, 5), 25),
            locked in prop::collection::btree_set(0usize..5, 0..3),
            strokes in prop::collection::vec(
                (any_mode(), 0u32..5, 0.0f32..=1.0, prop::collection::vec((0u32..25, 0.0f32..=1.0), 1..12), 0u8..8), 1..12),
        ) {
            let mesh = primitives::plane(100.0, 100.0, 4, 4);
            let topology = Topology::build(&mesh);
            let bvh = Bvh::build(&mesh);
            let nearest = |p: Vec3| bvh.nearest(mesh.points(), p);
            let rows: Vec<Vec<f32>> = seed.iter().map(|r| {
                // Some joints absent, everything adding up to 1.
                let r: Vec<f32> = r.iter().map(|&w| if w < 0.4 { 0.0 } else { w }).collect();
                let sum: f32 = r.iter().sum();
                if sum > 0.0 { r.iter().map(|w| w / sum).collect() } else { r }
            }).collect();
            let rows: Vec<&[f32]> = rows.iter().map(|r| &r[..]).collect();
            let locked: Vec<usize> = locked.into_iter().collect();
            let mut s = shares(&rows, &locked);
            let start = s.clone();
            for (mode, joint, weight, touched, other) in strokes {
                let mut touches: Vec<_> = touched.iter().map(|&(p, w)| touch(p, joint, w)).collect();
                s.paint(&mut touches, WeightPaint { mode, weight }, &topology);
                match other {
                    0 => { s.clear_small(weight * 0.5, 1 + us(joint)); }
                    1 | 2 => {
                        let mirror = Mirror { origin: Vec3::ZERO, normal: Vec3::X, nearest: &nearest };
                        s.mirror(&mesh, &mirror, &[Some(1), Some(0), Some(2), None, Some(4)], other == 1);
                    }
                    _ => {}
                }
                for p in 0..mesh.point_count() {
                    let found = row(&s, p);
                    let sum: f32 = found.iter().sum();
                    prop_assert!(found.iter().all(|w| (0.0..=1.0).contains(w)), "{found:?}");
                    prop_assert!((sum - 1.0).abs() < 2e-4 || (sum == 0.0 && row(&start, p).iter().sum::<f32>() == 0.0), "{found:?}");
                }
                for &j in &locked {
                    prop_assert!(s.columns[j] == start.columns[j]);
                }
                agrees(&s)?;
            }
        }
    }
}
