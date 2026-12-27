//! Sculpting at the active edit level. The surface owns the working positions. It keeps
//! connectivity and triangle indices fixed throughout the session.
use crate::{Bvh, PolyMesh, Smoothing, Topology, bvh::Refit, soft::Falloff, u32_index, us};
use glam::{Mat3, Vec2, Vec3};

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum Brush {
    #[default]
    Draw,
    Smooth,
    Inflate,
    Grab,
    Clay,
    Layer,
    Flatten,
    Fill,
    Scrape,
    Pinch,
    Crease,
    Erase,
    Mask,
}

impl Brush {
    pub const ALL: [Self; 13] = [
        Self::Draw,
        Self::Smooth,
        Self::Inflate,
        Self::Grab,
        Self::Clay,
        Self::Layer,
        Self::Flatten,
        Self::Fill,
        Self::Scrape,
        Self::Pinch,
        Self::Crease,
        Self::Erase,
        Self::Mask,
    ];
    pub const fn label(self) -> &'static str {
        match self {
            Self::Draw => "Draw",
            Self::Smooth => "Smooth",
            Self::Inflate => "Inflate",
            Self::Grab => "Grab",
            Self::Clay => "Clay",
            Self::Layer => "Layer",
            Self::Flatten => "Flatten",
            Self::Fill => "Fill",
            Self::Scrape => "Scrape",
            Self::Pinch => "Pinch",
            Self::Crease => "Crease",
            Self::Erase => "Erase",
            Self::Mask => "Mask",
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Settings {
    pub brush: Brush,
    pub radius: f32,
    pub world_units: bool,
    pub strength: f32,
    pub spacing: f32,
    pub falloff: Falloff,
    pub pressure_strength: bool,
    pub pressure_radius: bool,
    pub lazy: bool,
    pub accumulate: bool,
    /// Optional values at 25%, 50% and 75% of the radius.
    pub curve: Option<[f32; 3]>,
}
impl Default for Settings {
    fn default() -> Self {
        Self {
            brush: Brush::Draw,
            radius: 50.0,
            world_units: false,
            strength: 0.5,
            spacing: 0.2,
            falloff: Falloff::Smooth,
            pressure_strength: true,
            pressure_radius: false,
            lazy: false,
            accumulate: true,
            curve: None,
        }
    }
}
impl Settings {
    #[must_use]
    pub fn weight(self, t: f32) -> f32 {
        weight(self.falloff, self.curve, t)
    }

    /// Radius and signed strength. Missing pressure (including mouse) is full.
    pub fn dab(self, force: Option<f32>, invert: bool, smooth: bool) -> Dab {
        let pressure = force.filter(|v| v.is_finite()).unwrap_or(1.0).clamp(0.0, 1.0);
        let brush = if smooth && self.brush != Brush::Mask {
            Brush::Smooth
        } else {
            self.brush
        };
        let brush = match (brush, invert) {
            (Brush::Fill, true) => Brush::Scrape,
            (Brush::Scrape, true) => Brush::Fill,
            _ => brush,
        };
        let sign = if invert
            && matches!(
                brush,
                Brush::Draw | Brush::Inflate | Brush::Clay | Brush::Layer | Brush::Pinch | Brush::Crease | Brush::Mask
            ) {
            -1.0
        } else {
            1.0
        };
        Dab {
            brush,
            blur_mask: smooth && brush == Brush::Mask,
            falloff: self.falloff,
            curve: self.curve,
            accumulate: self.accumulate,
            radius: self.radius * if self.pressure_radius { pressure } else { 1.0 },
            strength: sign * self.strength.clamp(0.0, 1.0) * if self.pressure_strength { pressure } else { 1.0 },
        }
    }
}

#[derive(Clone, Copy, Debug)]
pub struct Dab {
    pub blur_mask: bool,
    pub brush: Brush,
    pub falloff: Falloff,
    pub curve: Option<[f32; 3]>,
    pub accumulate: bool,
    pub radius: f32,
    pub strength: f32,
}

fn weight(falloff: Falloff, curve: Option<[f32; 3]>, t: f32) -> f32 {
    let Some([a, b, c]) = curve else {
        return falloff.weight(t);
    };
    if !t.is_finite() || t >= 1. {
        return 0.;
    }
    let y = [1., a, b, c, 0.];
    let x = t.max(0.) * 4.;
    let i = x as usize;
    (y[i] + (y[i + 1] - y[i]) * x.fract()).clamp(0., 1.)
}

/// Screen-aligned image axes in world space, turned with pointer travel.
#[derive(Clone, Copy)]
pub struct Stamp<'a> {
    pub picture: &'a crate::deformers::GreyPicture,
    pub right: Vec3,
    pub down: Vec3,
}

impl Stamp<'_> {
    fn sample(self, relative: Vec3) -> f32 {
        let uv = Vec2::new(relative.dot(self.right), relative.dot(self.down)) * 0.5 + Vec2::splat(0.5);
        // Keep a single imprint. Repeating the opposite edge would leave a seam.
        let margin = Vec2::new(
            0.5 / self.picture.width.max(1) as f32,
            0.5 / self.picture.height.max(1) as f32,
        );
        self.picture.sample(uv.clamp(margin, Vec2::ONE - margin)).clamp(0., 1.)
    }
}

/// Distance along the pointer path, in the same units as the sample positions.
#[derive(Debug, Default)]
pub struct Stroke {
    last: Option<(Vec2, f32)>,
    remaining: f32,
    filtered: Option<Vec2>,
    direction: Vec2,
}
impl Stroke {
    pub fn break_path(&mut self) {
        self.last = None;
        self.filtered = None;
        self.direction = Vec2::X;
    }
    /// Follow the pointer on a leash of length lag. Apply before spacing.
    pub fn motion(&mut self, pos: Vec2, lag: f32) -> (Vec2, Vec2) {
        let Some(last) = self.filtered else {
            self.filtered = Some(pos);
            self.direction = Vec2::X;
            return (pos, self.direction);
        };
        let delta = pos - last;
        let lag = lag.max(0.);
        if delta.length_squared() <= lag * lag {
            return (last, self.direction);
        }
        self.direction = delta.normalize_or_zero();
        let at = pos - self.direction * lag;
        self.filtered = Some(at);
        (at, self.direction)
    }

    pub fn sample(&mut self, pos: Vec2, pressure: f32, step: f32, mut dab: impl FnMut(Vec2, f32)) {
        if !pos.is_finite() || !step.is_finite() {
            self.break_path();
            return;
        }
        let step = step.max(0.5);
        let Some((from, old)) = self.last.replace((pos, pressure)) else {
            self.remaining = step;
            dab(pos, pressure);
            return;
        };
        let len = from.distance(pos);
        if len <= f32::EPSILON || !len.is_finite() {
            return;
        }
        let mut d = self.remaining.min(step);
        // Bound work for synthetic input or discontinuous device coordinates.
        for _ in 0..4096 {
            if d > len {
                break;
            }
            let t = d / len;
            dab(from.lerp(pos, t), old + (pressure - old) * t);
            d += step;
        }
        self.remaining = if d > len { d - len } else { step };
    }
}

pub const PAGE: usize = 128;

/// Mask operations read one immutable pass over the closed edge one-ring.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum MaskOp {
    Clear,
    Invert,
    Grow,
    Shrink,
    Blur,
    Sharpen,
}

impl MaskOp {
    pub fn value(self, topology: &Topology, point: usize, read: impl Fn(usize) -> f32) -> f32 {
        let own = read(point);
        let edges = topology.point_edges(point);
        let ring = edges.iter().map(|&edge| {
            let [a, b] = topology.edges()[us(edge)];
            read(if us(a) == point { us(b) } else { us(a) })
        });
        match self {
            Self::Grow => ring.fold(own, f32::max),
            Self::Shrink => ring.fold(own, f32::min),
            Self::Blur => ((own + ring.sum::<f32>()) / (edges.len() + 1) as f32).min(1.),
            Self::Clear => 0.,
            Self::Invert => 1. - own,
            Self::Sharpen => (2. * own - 0.5).clamp(0., 1.),
        }
    }
}

/// Camera in object space, for point-normal facing tests.
#[derive(Clone, Copy, Debug)]
pub enum Facing {
    Eye(Vec3),
    Parallel(Vec3),
}

/// Each distinct centre occurs once, including hits on a mirror plane.
pub fn reflections(centre: Vec3, axes: [bool; 3]) -> impl Iterator<Item = Vec3> {
    (0..8).filter_map(move |bits| {
        let mut sign = Vec3::ONE;
        for i in 0..3 {
            if bits & (1 << i) != 0 {
                if !axes[i] || centre[i] == 0. {
                    return None;
                }
                sign[i] = -1.;
            }
        }
        Some(sign)
    })
}

/// A list and membership flags allow clearing only the entries just visited.
#[derive(Debug)]
struct Set {
    ids: Vec<u32>,
    flags: Vec<bool>,
}
impl Set {
    fn new(n: usize) -> Self {
        Self {
            ids: Vec::new(),
            flags: vec![false; n],
        }
    }
    fn insert(&mut self, p: u32) -> bool {
        if self.flags[us(p)] {
            return false;
        }
        self.flags[us(p)] = true;
        self.ids.push(p);
        true
    }
    fn clear(&mut self) {
        for &p in &self.ids {
            self.flags[us(p)] = false;
        }
        self.ids.clear();
    }
}

#[derive(Debug)]
pub struct Surface {
    paint_next: Vec<(u32, [f32; 4])>,
    mesh: PolyMesh,
    topology: Topology,
    bvh: Bvh,
    refit: Refit,
    vectors: Vec<Vec3>,
    normals: Vec<Vec3>,
    corner_faces: Vec<u32>,
    // Moved points per dab, their incident faces and the complete normal ring.
    moved: Vec<u32>,
    faces: Set,
    ring: Set,
    corner_pages: Set,
    point_pages: Set,
    // Snapshot only a point's first pre-stroke position.
    touched: Set,
    original: Vec<Vec3>,
    // Index into original when touched, so Layer and Erase have O(1) access.
    slot: Vec<u32>,
    // Without accumulation only a stronger pass adds influence.
    peak: Vec<f32>,
    covered: Vec<u32>,
    caught: Vec<(u32, f32, Vec3, Vec3)>,
    pub mirror: [bool; 3],
    pub facing: Option<Facing>,
    mask: Vec<f32>,
    masked: usize,
    painted: Set,
    old_mask: Vec<f32>,
    next_mask: Vec<f32>,
    seen: Set,
    samples: Vec<(u32, f32)>,
    touches: Vec<crate::skin_paint::Touch>,
    next: Vec<Vec3>,
    world: Mat3,
    inverse: Mat3,
}

impl Surface {
    #[must_use]
    pub fn new(mesh: PolyMesh) -> Self {
        let topology = Topology::build(&mesh);
        let bvh = Bvh::build(&mesh);
        let n = mesh.point_count();
        let refit = bvh.refit_index(n);
        let vectors: Vec<_> = (0..mesh.face_count()).map(|i| mesh.face_vector(i)).collect();
        let corner_faces = mesh
            .faces()
            .enumerate()
            .flat_map(|(i, f)| std::iter::repeat_n(u32_index(i), f.len()))
            .collect();
        Self {
            paint_next: Vec::new(),
            topology,
            bvh,
            refit,
            normals: vectors.iter().map(|n| n.normalize_or_zero()).collect(),
            vectors,
            corner_faces,
            faces: Set::new(mesh.face_count()),
            ring: Set::new(n),
            moved: Vec::new(),
            corner_pages: Set::new(mesh.corner_count().div_ceil(PAGE)),
            point_pages: Set::new(n.div_ceil(PAGE)),
            touched: Set::new(n),
            original: Vec::new(),
            slot: vec![0; n],
            peak: vec![0.; n],
            covered: Vec::new(),
            caught: Vec::new(),
            mirror: [false; 3],
            facing: None,
            mask: vec![0.; n],
            masked: 0,
            painted: Set::new(n),
            old_mask: Vec::new(),
            next_mask: Vec::new(),
            seen: Set::new(n),
            samples: Vec::new(),
            touches: Vec::new(),
            next: Vec::new(),
            world: Mat3::IDENTITY,
            inverse: Mat3::IDENTITY,
            mesh,
        }
    }

    pub fn mask(&self) -> &[f32] {
        &self.mask
    }

    /// Initialise the working copy and upload only pages containing protection.
    pub fn load_mask(&mut self, values: &crate::chunked::Chunked<f32>) {
        for (i, &v) in values.iter().take(self.mask.len()).enumerate() {
            if self.mask[i] != v {
                self.set_mask(i, v.clamp(0., 1.));
            }
        }
    }

    pub fn masked_count(&self) -> usize {
        self.masked
    }

    fn set_mask(&mut self, i: usize, value: f32) {
        self.masked -= usize::from(self.mask[i] > 0.);
        self.masked += usize::from(value > 0.);
        self.mask[i] = value;
        for &face in self.topology.point_faces(i) {
            for c in self.mesh.corner_range(us(face)) {
                if us(self.mesh.corner_points()[c]) == i {
                    self.corner_pages.insert(u32_index(c / PAGE));
                }
            }
        }
    }

    pub fn mask_changes(&self) -> impl Iterator<Item = (usize, f32)> + '_ {
        self.painted.ids.iter().zip(&self.old_mask).filter_map(|(&p, &old)| {
            let value = self.mask[us(p)];
            (value != old).then_some((us(p), value))
        })
    }

    fn paint_mask(&mut self, blur: bool) {
        self.next_mask.clear();
        for &(p, w) in &self.samples {
            let i = us(p);
            let target = if blur {
                MaskOp::Blur.value(&self.topology, i, |j| self.mask[j])
            } else if w < 0. {
                0.
            } else {
                1.
            };
            self.next_mask
                .push((self.mask[i] + (target - self.mask[i]) * w.abs()).clamp(0., 1.));
        }
        for j in 0..self.samples.len() {
            let p = self.samples[j].0;
            let i = us(p);
            if self.mask[i] == self.next_mask[j] {
                continue;
            }
            if self.painted.insert(p) {
                self.old_mask.push(self.mask[i]);
            }
            self.set_mask(i, self.next_mask[j]);
        }
    }

    pub fn mesh(&self) -> &PolyMesh {
        &self.mesh
    }
    pub fn corner_pages(&self) -> &[u32] {
        &self.corner_pages.ids
    }
    pub fn point_pages(&self) -> &[u32] {
        &self.point_pages.ids
    }
    pub fn clear_pages(&mut self) {
        self.corner_pages.clear();
        self.point_pages.clear();
    }
    /// The points this stroke moved: index, place before the stroke, place now.
    pub fn changed(&self) -> impl Iterator<Item = (usize, Vec3, Vec3)> + '_ {
        self.touched.ids.iter().zip(&self.original).filter_map(|(&p, &old)| {
            let at = self.mesh.points()[us(p)];
            (old != at).then_some((us(p), old, at))
        })
    }

    /// The local-to-world linear transform sets the distance metric. A
    /// sphere in world space may be an ellipsoid in the object's space.
    pub fn set_transform(&mut self, world: Mat3) {
        self.world = world;
        self.inverse = if world.determinant() != 0.0 {
            world.inverse()
        } else {
            Mat3::ZERO
        };
    }
    pub fn hit(&self, origin: Vec3, dir: Vec3) -> Option<Vec3> {
        self.bvh
            .raycast(self.mesh.points(), origin, dir)
            .map(|h| origin + dir * h.t)
    }

    fn normal(&self, p: u32) -> Vec3 {
        self.topology
            .point_faces(us(p))
            .iter()
            .map(|&f| self.vectors[us(f)])
            .sum::<Vec3>()
            .normalize_or_zero()
    }

    /// Match the viewport's flat, angle-limited and weighted corner normals.
    pub fn corner_normal(&self, c: usize, smoothing: Smoothing) -> Vec3 {
        let f = self.corner_faces[c];
        let own = self.normals[us(f)];
        let p = self.mesh.corner_points()[c];
        let cos = match smoothing {
            Smoothing::Flat => return own.try_normalize().unwrap_or(Vec3::Y),
            Smoothing::Smooth => -2.0,
            Smoothing::Angle(a) | Smoothing::Weighted(a) => a.clamp(0.0, std::f32::consts::PI).cos(),
        };
        let faces = self
            .topology
            .point_faces(us(p))
            .iter()
            .copied()
            .filter(|&g| g == f || own.dot(self.normals[us(g)]) >= cos);
        let sum = if matches!(smoothing, Smoothing::Weighted(_)) {
            let weight = |g| self.vectors[us(g)].length() * crate::normals::corner_angle(&self.mesh, us(g), p);
            let cutoff = faces.clone().map(weight).fold(0.0, f32::max) * 0.5;
            faces
                .filter(|&g| weight(g) >= cutoff)
                .map(|g| self.normals[us(g)] * weight(g))
                .sum::<Vec3>()
        } else {
            faces.map(|g| self.vectors[us(g)]).sum::<Vec3>()
        };
        sum.try_normalize().or(own.try_normalize()).unwrap_or(Vec3::Y)
    }

    fn refresh(&mut self) {
        self.bvh.refit(self.mesh.points(), &self.moved, &mut self.refit);
        self.faces.clear();
        self.ring.clear();
        for &p in &self.moved {
            self.point_pages.insert(p / PAGE as u32);
            for &f in self.topology.point_faces(us(p)) {
                if self.faces.insert(f) {
                    self.vectors[us(f)] = self.mesh.face_vector(us(f));
                    self.normals[us(f)] = self.vectors[us(f)].normalize_or_zero();
                    for &q in self.mesh.face(us(f)) {
                        self.ring.insert(q);
                    }
                }
            }
        }
        for &p in &self.ring.ids {
            for &f in self.topology.point_faces(us(p)) {
                for c in self.mesh.corner_range(us(f)) {
                    if self.mesh.corner_points()[c] == p {
                        self.corner_pages.insert(u32_index(c / PAGE));
                    }
                }
            }
        }
        self.moved.clear();
    }

    fn put(&mut self, p: u32, at: Vec3) {
        let point = &mut self.mesh.points_mut()[us(p)];
        let mut at = at;
        for axis in 0..3 {
            if self.mirror[axis] && point[axis] == 0. {
                at[axis] = 0.;
            }
        }
        if point == &at || !at.is_finite() {
            return;
        }
        if self.touched.insert(p) {
            self.slot[us(p)] = u32_index(self.original.len());
            self.original.push(*point);
        }
        *point = at;
        self.moved.push(p);
    }

    /// Cancel restores the sparse snapshot and refits the same tree.
    /// After either outcome the session is ready for another stroke.
    pub fn finish(&mut self, cancel: bool) {
        if cancel {
            for (&p, &old) in self.touched.ids.iter().zip(&self.original) {
                self.mesh.points_mut()[us(p)] = old;
                self.moved.push(p);
            }
            self.refresh();
        }
        if cancel {
            for j in 0..self.old_mask.len() {
                let i = us(self.painted.ids[j]);
                self.set_mask(i, self.old_mask[j]);
            }
        }
        self.painted.clear();
        self.old_mask.clear();
        self.caught.clear();
        for &p in &self.covered {
            self.peak[us(p)] = 0.;
        }
        self.covered.clear();
        self.original.clear();
        self.touched.clear();
    }

    /// One dab centred on an object-space hit, with radius in world cm.
    /// Grab captures the press and subsequently uses grab_to.
    pub fn dab(&mut self, centre: Vec3, dab: Dab) {
        self.apply(centre, dab, None, |_| Vec3::ZERO);
    }

    /// The caller supplies only the active layer's contribution in object
    /// space at stroke start. Erase never needs a second reconstructed mesh.
    pub fn apply(&mut self, centre: Vec3, dab: Dab, stamp: Option<Stamp<'_>>, layer: impl Fn(usize) -> Vec3) {
        let mut groups = [(Vec3::ONE, 0); 8];
        let count = self.gather(centre, dab, stamp, &mut groups);
        if count == 0 {
            return;
        }
        let points = self.mesh.points();
        let groups = &groups[..count];
        match dab.brush {
            Brush::Mask => {
                self.paint_mask(dab.blur_mask);
                return;
            }
            Brush::Grab => {
                self.caught.clear();
                let mut start = 0;
                for &(sign, end) in groups {
                    self.caught.extend(
                        self.samples[start..end]
                            .iter()
                            .map(|&(p, w)| (p, w, points[us(p)], sign)),
                    );
                    start = end;
                }
                return;
            }
            Brush::Smooth => {
                for factor in [0.5, -0.53] {
                    self.next.clear();
                    for &(p, w) in &self.samples {
                        let here = self.mesh.points()[us(p)];
                        let edges = self.topology.point_edges(us(p));
                        let sum = edges
                            .iter()
                            .map(|&e| {
                                let [a, b] = self.topology.edges()[us(e)];
                                self.mesh.points()[us(if a == p { b } else { a })] - here
                            })
                            .sum::<Vec3>();
                        self.next.push(here + sum * (w * factor / edges.len().max(1) as f32));
                    }
                    for i in 0..self.next.len() {
                        self.put(self.samples[i].0, self.next[i]);
                    }
                }
            }
            Brush::Erase => {
                for i in 0..self.samples.len() {
                    let (p, w) = self.samples[i];
                    let index = us(p);
                    let here = self.mesh.points()[index];
                    let target = self.start(index) - layer(index);
                    self.put(p, here + (target - here) * w);
                }
            }
            Brush::Clay
            | Brush::Layer
            | Brush::Flatten
            | Brush::Fill
            | Brush::Scrape
            | Brush::Pinch
            | Brush::Crease
            | Brush::Draw => {
                let mut start = 0;
                let mut source = None;
                for &(sign, end) in groups {
                    if start != end {
                        let normal = *source.get_or_insert_with(|| {
                            sign * self.samples[start..end]
                                .iter()
                                .map(|&(p, w)| self.normal(p) * w.abs())
                                .sum::<Vec3>()
                        });
                        self.shape(centre * sign, dab, start..end, normal * sign);
                    }
                    start = end;
                }
            }
            Brush::Inflate => {
                let inverse = self.inverse;
                let normal = |v: Vec3| inverse * (inverse.transpose() * v).normalize_or_zero();
                for i in 0..self.samples.len() {
                    let (p, w) = self.samples[i];
                    let direction = normal(self.normal(p));
                    self.put(p, self.mesh.points()[us(p)] + direction * (w * dab.radius * 0.1));
                }
            }
        }
        self.refresh();
    }

    fn gather(&mut self, centre: Vec3, dab: Dab, stamp: Option<Stamp<'_>>, groups: &mut [(Vec3, usize); 8]) -> usize {
        if !(dab.radius > 0.0
            && dab.radius.is_finite()
            && centre.is_finite()
            && dab.strength.is_finite()
            && self.inverse.is_finite())
            || dab.strength == 0.0
            || self.inverse == Mat3::ZERO
        {
            return 0;
        }
        self.samples.clear();
        let points = self.mesh.points();
        // Infinity norm of the inverse Gram matrix bounds its largest eigenvalue.
        let gram = self.inverse * self.inverse.transpose();
        let bound = (gram.x_axis.abs() + gram.y_axis.abs() + gram.z_axis.abs())
            .max_element()
            .sqrt();
        // Collect every copy before modifying any positions or mask values.
        // Overlapping copies split at the mirror plane. A seam point belongs
        // to the original half only, and put() keeps it on the plane.
        let mut count = 0;
        for sign in reflections(centre, self.mirror) {
            self.seen.clear();
            let hit = centre * sign;
            self.bvh.sphere(points, hit, dab.radius * bound, |p| {
                if self.seen.insert(p) {
                    let i = us(p);
                    if (0..3).any(|axis| {
                        self.mirror[axis]
                            && centre[axis] != 0.
                            && (points[i][axis] * centre[axis] < 0.) != (sign[axis] < 0.)
                    }) {
                        return;
                    }
                    if let Some(view) = self.facing {
                        let toward = match view {
                            Facing::Eye(eye) => eye - points[i],
                            Facing::Parallel(dir) => dir,
                        };
                        let normal: Vec3 = self.topology.point_faces(i).iter().map(|&f| self.vectors[us(f)]).sum();
                        if normal.dot(toward) <= 0. {
                            return;
                        }
                    }
                    let delta = self.world * (points[i] - hit);
                    let mut w = weight(dab.falloff, dab.curve, delta.length() / dab.radius) * dab.strength;
                    if let Some(stamp) = stamp {
                        w *= stamp.sample(self.world * (points[i] * sign - centre) / dab.radius);
                    }
                    if dab.brush != Brush::Mask {
                        w *= 1. - self.mask[i];
                    }
                    if !w.is_finite() || w == 0. {
                        return;
                    }
                    if !dab.accumulate || dab.brush == Brush::Layer {
                        let old = self.peak[i];
                        if w.abs() <= old {
                            return;
                        }
                        if old == 0. {
                            self.covered.push(p);
                        }
                        self.peak[i] = w.abs();
                        // Additive brushes use the difference. Target brushes
                        // interpolate the fraction still missing from the target.
                        w = match dab.brush {
                            Brush::Layer => w,
                            Brush::Draw | Brush::Inflate | Brush::Crease | Brush::Pinch => w.signum() * (w.abs() - old),
                            _ => w.signum() * (w.abs() - old) / (1. - old),
                        };
                    }
                    self.samples.push((p, w));
                }
            });
            groups[count] = (sign, self.samples.len());
            count += 1;
        }
        count
    }

    /// Use the same positions, pressure, falloff, stamp and reflections as sculpting.
    /// All neighbour reads for Smooth precede the first write.
    pub fn paint(
        &mut self,
        centre: Vec3,
        mut dab: Dab,
        stamp: Option<Stamp<'_>>,
        paint: Paint,
        values: &mut crate::chunked::Chunked<[f32; 4]>,
    ) -> bool {
        dab.brush = Brush::Mask;
        if self.gather(centre, dab, stamp, &mut [(Vec3::ONE, 0); 8]) == 0 {
            return false;
        }
        self.paint_next.clear();
        let read = |p: u32| glam::Vec4::from_array(values.get(us(p)).copied().unwrap_or([1.; 4]));
        for &(p, strength) in &self.samples {
            let from = read(p);
            let colour = glam::Vec4::from_array(paint.rgba);
            let target = match paint.mode {
                PaintMode::Mix => colour,
                PaintMode::Add => (from + colour).min(glam::Vec4::ONE),
                PaintMode::Multiply => from * colour,
                PaintMode::Lighten => from.max(colour),
                PaintMode::Darken => from.min(colour),
                PaintMode::Erase => from.with_w(0.),
                PaintMode::Smooth => {
                    let edges = self.topology.point_edges(us(p));
                    if edges.is_empty() {
                        continue;
                    }
                    edges
                        .iter()
                        .map(|&e| {
                            let [a, b] = self.topology.edges()[us(e)];
                            read(if a == p { b } else { a })
                        })
                        .sum::<glam::Vec4>()
                        / edges.len() as f32
                }
            };
            let next = from
                .lerp(target, strength.abs().min(1.))
                .clamp(glam::Vec4::ZERO, glam::Vec4::ONE);
            if next != from {
                self.paint_next.push((p, next.to_array()));
            }
        }
        for &(p, c) in &self.paint_next {
            if let Some(slot) = values.get_mut(us(p)) {
                *slot = c;
            }
        }
        !self.samples.is_empty()
    }

    /// Paint scalar point weights. Read the entire neighbourhood before writing
    /// so smoothing and reflected copies never see a partially updated dab.
    pub fn paint_weights(
        &mut self,
        centre: Vec3,
        mut dab: Dab,
        stamp: Option<Stamp<'_>>,
        paint: WeightPaint,
        values: &mut crate::chunked::Chunked<f32>,
    ) -> bool {
        // Additive dabs take the difference of peak influences when accumulation
        // is disabled. Target modes take the remaining fraction.
        dab.brush = match paint.mode {
            WeightMode::Add | WeightMode::Subtract => Brush::Draw,
            WeightMode::Replace | WeightMode::Smooth => Brush::Mask,
        };
        if !paint.weight.is_finite() || self.gather(centre, dab, stamp, &mut [(Vec3::ONE, 0); 8]) == 0 {
            return false;
        }
        let target = paint.weight.clamp(0., 1.);
        let read = |p| values.get(us(p)).copied().unwrap_or(0.);
        self.next_mask.clear();
        for &(p, strength) in &self.samples {
            let from = read(p);
            let influence = strength.abs().min(1.);
            let next = match paint.mode {
                WeightMode::Add => from + target * influence,
                WeightMode::Subtract => from - target * influence,
                WeightMode::Replace => from + (target - from) * influence,
                WeightMode::Smooth => {
                    let edges = self.topology.point_edges(us(p));
                    if edges.is_empty() {
                        from
                    } else {
                        let sum = edges
                            .iter()
                            .map(|&e| {
                                let [a, b] = self.topology.edges()[us(e)];
                                read(if a == p { b } else { a })
                            })
                            .sum::<f32>();
                        from + (sum / edges.len() as f32 - from) * influence
                    }
                }
            };
            self.next_mask.push(next.clamp(0., 1.));
        }
        let mut changed = false;
        for (&(p, _), &v) in self.samples.iter().zip(&self.next_mask) {
            let i = us(p);
            if values.get(i) != Some(&v)
                && let Some(slot) = values.get_mut(i)
            {
                *slot = v;
                changed = true;
            }
        }
        changed
    }

    /// Paint one `joint`'s share of the points (step 22.4). With `others`,
    /// what is painted is mirrored to the points and joints of the other sides
    /// instead of across this surface, which may be bent.
    pub fn paint_shares(
        &mut self,
        centre: Vec3,
        mut dab: Dab,
        stamp: Option<Stamp<'_>>,
        (joint, paint): (u32, WeightPaint),
        others: Option<&crate::skin_paint::OtherSides>,
        shares: &mut crate::skin_paint::Shares,
    ) -> bool {
        dab.brush = match paint.mode {
            WeightMode::Add | WeightMode::Subtract => Brush::Draw,
            WeightMode::Replace | WeightMode::Smooth => Brush::Mask,
        };
        let mirror = std::mem::take(&mut self.mirror);
        let found = self.gather(centre, dab, stamp, &mut [(Vec3::ONE, 0); 8]);
        self.mirror = mirror;
        if found == 0 {
            return false;
        }
        for sample in &mut self.samples {
            sample.1 = sample.1.abs();
        }
        self.touches.clear();
        if let Some(others) = others {
            let face = self.bvh.nearest(self.mesh.points(), centre);
            let home = face.map_or([0; 3], |(_, face)| others.side_of(self.mesh.face(us(face))));
            others.touch(&self.samples, joint, home, &mut self.touches);
        } else {
            let own = |&(point, strength): &(u32, f32)| crate::skin_paint::Touch { point, joint, strength };
            self.touches.extend(self.samples.iter().map(own));
        }
        shares.paint(&mut self.touches, paint, &self.topology)
    }

    /// The point of the mesh nearest to where a ray meets it.
    pub fn point_at(&self, origin: Vec3, dir: Vec3) -> Option<u32> {
        let points = self.mesh.points();
        let hit = self.bvh.raycast(points, origin, dir)?;
        let at = origin + dir * hit.t;
        let far = |p: &&u32| points[us(**p)].distance_squared(at);
        let corners = self.mesh.face(us(hit.face)).iter();
        corners.min_by(|a, b| far(a).total_cmp(&far(b))).copied()
    }

    /// The same mesh with its points at `points` (one each), between two
    /// strokes: cheaper than another surface when only a pose changed.
    /// `false`: not as many.
    pub fn follow(&mut self, points: &[Vec3]) -> bool {
        if points.len() != self.mesh.point_count() {
            return false;
        }
        self.mesh.points_mut().copy_from_slice(points);
        self.moved.clear();
        self.moved.extend(0..u32_index(points.len()));
        self.bvh.refit(self.mesh.points(), &self.moved, &mut self.refit);
        self.moved.clear();
        for f in 0..self.mesh.face_count() {
            self.vectors[f] = self.mesh.face_vector(f);
            self.normals[f] = self.vectors[f].normalize_or_zero();
        }
        true
    }

    fn start(&self, i: usize) -> Vec3 {
        if self.touched.flags[i] {
            self.original[us(self.slot[i])]
        } else {
            self.mesh.points()[i]
        }
    }

    fn shape(&mut self, centre: Vec3, dab: Dab, range: std::ops::Range<usize>, normal: Vec3) {
        // Fit a weighted plane relative to the hit, in world centimetres.
        let mut sum = Vec3::ZERO;
        let mut total = 0.;
        for &(p, w) in &self.samples[range.clone()] {
            sum += (self.mesh.points()[us(p)] - centre) * w.abs();
            total += w.abs();
        }
        let Some(n) = (self.inverse.transpose() * normal).try_normalize() else {
            return;
        };
        let mean = n.dot(self.world * (sum / total));
        let height = dab.radius * 0.1;
        for i in range {
            let (p, w) = self.samples[i];
            let here = self.mesh.points()[us(p)];
            let v = self.world * (here - centre);
            let above = v.dot(n);
            let plane = mean - above;
            let radial = v - n * above;
            let displacement = match dab.brush {
                Brush::Clay => n * (height - above * w.signum()).max(0.) * w,
                Brush::Layer => {
                    let raised = n.dot(self.world * (here - self.start(us(p))));
                    n * (height * w - raised)
                }
                Brush::Flatten => n * (plane * w),
                Brush::Fill => n * (plane.max(0.) * w),
                Brush::Scrape => n * (plane.min(0.) * w),
                Brush::Pinch => -radial * (0.25 * w),
                Brush::Crease => -(radial * 0.25 + n * height) * w,
                Brush::Draw => n * (height * w),
                Brush::Mask | Brush::Inflate | Brush::Grab | Brush::Smooth | Brush::Erase => return,
            };
            self.put(p, here + self.inverse * displacement);
        }
    }

    /// Displacement from the press in object space, even outside the mesh.
    pub fn grab_to(&mut self, delta: Vec3) {
        for i in 0..self.caught.len() {
            let (p, w, origin, sign) = self.caught[i];
            self.put(p, origin + sign * delta * w);
        }
        self.refresh();
    }
}

#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub enum WeightMode {
    #[default]
    Add,
    Subtract,
    Replace,
    Smooth,
}

impl WeightMode {
    pub const ALL: [Self; 4] = [Self::Add, Self::Subtract, Self::Replace, Self::Smooth];
    pub const fn label(self) -> &'static str {
        match self {
            Self::Add => "Add",
            Self::Subtract => "Subtract",
            Self::Replace => "Replace",
            Self::Smooth => "Smooth",
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq)]
pub struct WeightPaint {
    pub mode: WeightMode,
    pub weight: f32,
}
impl Default for WeightPaint {
    fn default() -> Self {
        Self {
            mode: WeightMode::Add,
            weight: 1.,
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum PaintMode {
    #[default]
    Mix,
    Add,
    Multiply,
    Lighten,
    Darken,
    Erase,
    Smooth,
}

impl PaintMode {
    pub const ALL: [Self; 7] = [
        Self::Mix,
        Self::Add,
        Self::Multiply,
        Self::Lighten,
        Self::Darken,
        Self::Erase,
        Self::Smooth,
    ];
    pub const fn label(self) -> &'static str {
        match self {
            Self::Mix => "Mix",
            Self::Add => "Add",
            Self::Multiply => "Multiply",
            Self::Lighten => "Lighten",
            Self::Darken => "Darken",
            Self::Erase => "Erase",
            Self::Smooth => "Smooth",
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Paint {
    pub mode: PaintMode,
    pub rgba: [f32; 4],
}
impl Default for Paint {
    fn default() -> Self {
        Self {
            mode: PaintMode::Mix,
            rgba: [1.; 4],
        }
    }
}
#[cfg(test)]
mod tests {
    use super::*;
    use crate::{
        normals::{NormalScratch, corner_normals},
        primitives,
    };

    #[test]
    fn lazy_motion_precedes_spacing_and_resets_on_a_miss() {
        let mut path = Stroke::default();
        assert_eq!(path.motion(Vec2::ZERO, 3.), (Vec2::ZERO, Vec2::X));
        assert_eq!(path.motion(Vec2::Y * 2., 3.).0, Vec2::ZERO);
        assert_eq!(path.motion(Vec2::Y * 9., 3.), (Vec2::Y * 6., Vec2::Y));
        path.break_path();
        assert_eq!(path.motion(Vec2::X * 100., 3.).0, Vec2::X * 100.);
    }

    #[test]
    fn layer_caps_height_and_accumulation_resets_on_release() {
        for brush in [Brush::Layer, Brush::Draw] {
            let mut s = Surface::new(primitives::plane(8., 8., 8, 8));
            let mut d = dab(brush, 2.);
            d.accumulate = brush == Brush::Layer;
            s.dab(Vec3::ZERO, d);
            let peak = s.mesh.points()[40].y;
            assert!((peak - 0.2).abs() < 1e-5);
            s.dab(Vec3::Y * peak, d);
            assert!((s.mesh.points()[40].y - peak).abs() < 1e-5);
            s.finish(false);
            s.dab(Vec3::Y * peak, d);
            assert!(s.mesh.points()[40].y > peak);
        }
        let mut s = Surface::new(primitives::plane(8., 8., 8, 8));
        s.dab(Vec3::ZERO, dab(Brush::Draw, 2.));
        s.dab(Vec3::Y * 0.2, dab(Brush::Draw, 2.));
        assert!((s.mesh.points()[40].y - 0.4).abs() < 1e-5);
    }

    #[test]
    fn plane_brushes_select_the_correct_side() {
        for (height, brush, moves) in [
            (0.5, Brush::Scrape, true),
            (0.5, Brush::Fill, false),
            (-0.5, Brush::Fill, true),
            (-0.5, Brush::Scrape, false),
            (0.5, Brush::Flatten, true),
            (-0.5, Brush::Flatten, true),
        ] {
            let mut mesh = primitives::plane(8., 8., 8, 8);
            mesh.points_mut()[40].y = height;
            let mut s = Surface::new(mesh);
            s.dab(Vec3::ZERO, dab(brush, 3.));
            assert_eq!(
                s.mesh.points()[40].y.abs() < height.abs(),
                moves,
                "{brush:?} at {height}"
            );
        }
        let mut s = Surface::new(primitives::plane(8., 8., 8, 8));
        s.dab(Vec3::ZERO, dab(Brush::Clay, 3.));
        assert!((s.mesh.points()[40].y - 0.3).abs() < 1e-5);
        assert!(s.mesh.points()[41].y > 0.);
        s.dab(Vec3::ZERO, dab(Brush::Clay, 3.));
        assert!((s.mesh.points()[40].y - 0.3).abs() < 1e-5);
        assert_eq!(
            Settings {
                brush: Brush::Fill,
                ..Settings::default()
            }
            .dab(None, true, false)
            .brush,
            Brush::Scrape
        );
    }

    #[test]
    fn pinch_and_crease_reverse_their_pull_and_depth() {
        for brush in [Brush::Pinch, Brush::Crease] {
            let mut s = Surface::new(primitives::plane(8., 8., 8, 8));
            let settings = Settings {
                brush,
                radius: 3.,
                ..Settings::default()
            };
            for invert in [false, true] {
                s.dab(Vec3::ZERO, settings.dab(None, invert, false));
                assert_eq!(s.mesh.points()[41].x > 1., invert);
                let centre = s.mesh.points()[40].y;
                if brush == Brush::Crease {
                    assert_eq!(centre > 0., invert);
                } else {
                    assert_eq!(centre, 0.);
                }
                s.finish(true);
            }
        }
    }

    #[test]
    fn a_rotated_stamp_and_custom_falloff_multiply_the_influence() {
        let picture = crate::deformers::GreyPicture {
            width: 2,
            height: 1,
            values: vec![0., 1.].into(),
            colours: Default::default(),
        };
        let mut s = Surface::new(primitives::plane(8., 8., 8, 8));
        let settings = Settings {
            curve: Some([1., 0.75, 0.5]),
            radius: 2.,
            strength: 1.,
            ..Settings::default()
        };
        let d = settings.dab(None, false, false);
        for (right, down) in [(Vec3::X, Vec3::Z), (Vec3::Z, -Vec3::X)] {
            s.apply(
                Vec3::ZERO,
                d,
                Some(Stamp {
                    picture: &picture,
                    right,
                    down,
                }),
                |_| Vec3::ZERO,
            );
            for (p, expected) in [(right, 0.15), (-right, 0.), (Vec3::ZERO, 0.1)] {
                assert!(
                    s.mesh
                        .points()
                        .iter()
                        .any(|&v| v.distance(p + Vec3::Y * expected) < 1e-5)
                );
            }
            s.finish(true);
        }
    }

    #[test]
    fn erase_uses_a_fixed_target_and_does_not_cross_it() {
        let mut s = Surface::new(primitives::plane(8., 8., 8, 8));
        let d = Dab {
            strength: 0.5,
            ..dab(Brush::Erase, 5.)
        };
        for _ in 0..10 {
            s.apply(Vec3::ZERO, d, None, |i| if i == 40 { Vec3::Y } else { Vec3::ZERO });
        }
        assert_eq!(s.changed().count(), 1);
        assert!((-1.0..-0.99).contains(&s.mesh.points()[40].y));
        s.finish(true);
        s.dab(Vec3::ZERO, d);
        assert_eq!(s.changed().count(), 0);
    }

    #[test]
    fn spacing_carries_across_events_and_resets_after_a_miss() {
        let run = |xs: &[f32]| {
            let mut stroke = Stroke::default();
            let mut dabs = Vec::new();
            for &x in xs {
                stroke.sample(Vec2::X * x, x * 0.0625, 4., |p, w| dabs.push((p.x, w)));
            }
            stroke.break_path();
            stroke.sample(Vec2::X * 17., 1., 4., |p, w| dabs.push((p.x, w)));
            dabs
        };
        let expected = vec![(0., 0.), (4., 0.25), (8., 0.5), (12., 0.75), (16., 1.), (17., 1.)];
        assert_eq!(run(&[0., 16.]), expected);
        assert_eq!(run(&[0., 2., 4., 5., 5., 9., 16.]), expected);
    }

    #[test]
    fn pressure_and_modifiers_are_per_sample() {
        let mut settings = Settings::default();
        assert_eq!(settings.dab(None, true, false).strength, -0.5);
        assert_eq!(settings.dab(Some(0.), false, false).strength, 0.);
        settings.pressure_radius = true;
        let smooth = settings.dab(Some(0.5), true, true);
        assert_eq!(
            (smooth.brush, smooth.radius, smooth.strength),
            (Brush::Smooth, 25., 0.25)
        );
        settings.pressure_strength = false;
        let restored = settings.dab(Some(0.25), false, false);
        assert_eq!(
            (restored.brush, restored.radius, restored.strength),
            (Brush::Draw, 12.5, 0.5)
        );
    }

    fn dab(brush: Brush, radius: f32) -> Dab {
        Dab {
            brush,
            blur_mask: false,
            radius,
            strength: 1.,
            falloff: Falloff::Smooth,
            curve: None,
            accumulate: true,
        }
    }

    #[test]
    fn paint_weights_saturate_replace_mirror_and_smooth_simultaneously() {
        let mut s = Surface::new(primitives::plane(2., 2., 1, 1));
        let p = s.mesh().points()[0];
        let mut values = crate::chunked::Chunked::filled(4, 0.);
        let mut d = dab(Brush::Draw, 0.1);
        for (mode, expected) in [(WeightMode::Add, 1.), (WeightMode::Subtract, 0.)] {
            for _ in 0..3 {
                s.paint_weights(p, d, None, WeightPaint { mode, weight: 0.6 }, &mut values);
            }
            assert_eq!(values.get(0), Some(&expected));
        }
        d.strength = 0.5;
        s.mirror = [true, false, false];
        s.paint_weights(
            p,
            d,
            None,
            WeightPaint {
                mode: WeightMode::Replace,
                weight: 1.,
            },
            &mut values,
        );
        assert_eq!(values.iter().filter(|&&w| w == 0.5).count(), 2);
        s.mirror = [false; 3];
        let mut values = crate::chunked::Chunked::from(vec![1., 0., 0., 0.]);
        s.paint_weights(
            p,
            dab(Brush::Draw, 1e6),
            None,
            WeightPaint {
                mode: WeightMode::Smooth,
                weight: 1.,
            },
            &mut values,
        );
        assert_eq!(values.get(0), Some(&0.));
        assert_eq!(values.iter().filter(|&&w| w == 0.5).count(), 2);
    }

    #[test]
    fn paint_modes_blend_linear_channels_and_smooth_from_the_previous_dab() {
        let mut surface = Surface::new(primitives::plane(2., 2., 1, 1));
        let mut values = crate::chunked::Chunked::filled(4, [0.25; 4]);
        let point = surface.mesh().points()[0];
        let paint = |mode| Paint { mode, rgba: [0.5; 4] };
        for (mode, expected) in [
            (PaintMode::Mix, 0.5),
            (PaintMode::Add, 0.75),
            (PaintMode::Multiply, 0.125),
            (PaintMode::Lighten, 0.5),
            (PaintMode::Darken, 0.25),
        ] {
            *values.get_mut(0).unwrap() = [0.25; 4];
            surface.paint(point, dab(Brush::Draw, 0.1), None, paint(mode), &mut values);
            assert_eq!(values.get(0), Some(&[expected; 4]));
        }
        surface.paint(point, dab(Brush::Draw, 0.1), None, paint(PaintMode::Erase), &mut values);
        assert_eq!(values.get(0), Some(&[0.25, 0.25, 0.25, 0.]));
        *values.get_mut(0).unwrap() = [1.; 4];
        surface.paint(
            Vec3::ZERO,
            dab(Brush::Draw, 1e6),
            None,
            paint(PaintMode::Smooth),
            &mut values,
        );
        assert_eq!(values.get(0), Some(&[0.25; 4]));
        assert_eq!(values.get(1), Some(&[0.625; 4]));
    }

    #[test]
    fn mask_scales_draw_and_ctrl_and_shift_edit_protection_only() {
        let mut s = Surface::new(primitives::plane(8., 8., 8, 8));
        let mask = Settings {
            brush: Brush::Mask,
            radius: 0.9,
            strength: 1.,
            ..Settings::default()
        };
        s.dab(Vec3::ZERO, mask.dab(None, false, false));
        assert_eq!(s.masked_count(), 1);
        assert!(s.point_pages().is_empty() && !s.corner_pages().is_empty());
        s.finish(false);
        s.dab(Vec3::ZERO, dab(Brush::Draw, 1.));
        assert_eq!(s.changed().count(), 0);
        s.finish(false);
        s.dab(Vec3::ZERO, mask.dab(None, false, true));
        assert!((s.mask()[40] - 0.2).abs() < f32::EPSILON);
        assert_eq!(s.changed().count(), 0);
        s.finish(true);
        assert_eq!(s.mask()[40], 1.);
        s.dab(Vec3::ZERO, mask.dab(Some(0.5), true, false));
        assert_eq!(s.mask()[40], 0.5);
        s.finish(false);
        s.dab(Vec3::ZERO, dab(Brush::Draw, 1.));
        assert!((s.mesh().points()[40].y - 0.05).abs() < 1e-6);
        s.finish(true);
        s.dab(Vec3::ZERO, mask.dab(None, true, false));
        assert_eq!(s.masked_count(), 0);
    }

    #[test]
    fn draw_reflects_the_source_normal_on_an_uneven_mesh() {
        let mut mesh = primitives::plane(8., 8., 8, 8);
        for p in mesh.points_mut() {
            if p.x > 0. {
                p.y = (p.x - 2.) * 0.5;
            }
        }
        // The other side is flat, with a point near the mirrored hit.
        mesh.points_mut()[38].x -= 0.1;
        let mut s = Surface::new(mesh);
        s.mirror[0] = true;
        s.dab(Vec3::X * 2., dab(Brush::Draw, 0.5));
        assert_eq!(s.changed().count(), 2);
        let direction = |index| {
            let (_, before, after) = s.changed().find(|&(i, _, _)| i == index).expect("a dab on this side");
            (after - before).normalize()
        };
        let original = direction(42);
        assert!(original.x < -0.1 && original.y > 0.);
        assert!((direction(38) - original * Vec3::new(-1., 1., 1.)).length() < 1e-5);
    }

    #[test]
    fn mirror_combinations_move_grab_in_local_axes_and_seams_receive_one_dab() {
        assert_eq!(reflections(Vec3::ONE, [true, true, false]).count(), 4);
        assert_eq!(reflections(Vec3::ONE, [true; 3]).count(), 8);
        assert_eq!(reflections(Vec3::ZERO, [true; 3]).count(), 1);
        let mut s = Surface::new(primitives::plane(8., 8., 8, 8));
        s.mirror = [true, false, true];
        s.dab(Vec3::new(1., 0., 1.), dab(Brush::Grab, 0.5));
        s.grab_to(Vec3::new(0.5, 1., 0.25));
        assert_eq!(s.changed().count(), 4);
        for (_, before, after) in s.changed() {
            assert_eq!(after.abs(), Vec3::new(1.5, 1., 1.25));
            assert_eq!(after.x.signum(), before.x.signum());
        }
        s.finish(true);
        let mut paint = dab(Brush::Mask, 2.);
        paint.strength = 0.5;
        s.dab(Vec3::ZERO, paint);
        assert_eq!(s.mask()[40], 0.5);
        s.finish(true);
        s.dab(Vec3::X, paint);
        assert_eq!(s.mask()[40], 0.25);
        s.finish(true);
        s.facing = Some(Facing::Parallel(-Vec3::Y));
        s.dab(Vec3::ZERO, paint);
        assert_eq!(s.masked_count(), 0);
        s.facing = Some(Facing::Eye(Vec3::Y));
        s.dab(Vec3::ZERO, paint);
        assert!(s.masked_count() > 0);
    }

    #[test]
    fn grab_is_absolute_and_cancel_restores_the_tree() {
        let mesh = primitives::plane(32., 32., 32, 32);
        let mut s = Surface::new(mesh.clone());
        s.set_transform(Mat3::from_diagonal(Vec3::new(2., 1., 1.)));
        s.dab(Vec3::ZERO, dab(Brush::Grab, 1.5));
        s.grab_to(Vec3::Y * 3.);
        s.grab_to(Vec3::Y * 5.);
        assert_eq!(s.changed().count(), 3);
        assert_eq!(s.hit(Vec3::Y * 10., -Vec3::Y), Some(Vec3::Y * 5.));
        let mut near = Vec::new();
        s.bvh
            .sphere(s.mesh.points(), Vec3::Y * 5., 0.1, |point| near.push(point));
        assert!(!near.is_empty() && near.iter().all(|&point| s.mesh.points()[us(point)] == Vec3::Y * 5.));
        s.clear_pages();
        s.finish(true);
        assert!(!s.corner_pages().is_empty());
        assert_eq!(s.mesh, mesh);
        assert_eq!(s.hit(Vec3::Y * 10., -Vec3::Y), Some(Vec3::ZERO));
        assert_eq!(s.changed().count(), 0);
    }

    #[test]
    fn draw_with_world_radius_and_smooth_a_peak() {
        let mut s = Surface::new(primitives::plane(16., 16., 16, 16));
        s.set_transform(Mat3::from_diagonal(Vec3::new(1., 2., 1.)));
        s.dab(Vec3::ZERO, dab(Brush::Draw, 1.));
        assert_eq!(s.changed().count(), 1);
        assert_eq!(s.mesh.points()[144], Vec3::Y * 0.05);
        s.finish(false);
        s.dab(Vec3::ZERO, dab(Brush::Smooth, 2.));
        assert!(s.mesh.points()[144].y < 0.05);
        s.finish(true);
        assert_eq!(s.mesh.points()[144], Vec3::Y * 0.05);
        s.dab(
            Vec3::ZERO,
            Dab {
                strength: -1.,
                ..dab(Brush::Draw, 1.)
            },
        );
        assert!(s.mesh.points()[144].y < 0.05);
    }

    #[test]
    fn inflate_refit_and_dirty_normals_match_a_full_rebuild() {
        let mesh = primitives::sphere(10., 48);
        let mut s = Surface::new(mesh.clone());
        s.dab(Vec3::Y * 10., dab(Brush::Inflate, 4.));
        assert!(s.changed().count() > 10);
        for (i, before, p) in s.changed() {
            assert!(s.point_pages().contains(&u32_index(i / PAGE)));
            assert_eq!(before, mesh.points()[i]);
            assert!(p.length() >= before.length());
        }
        let rebuilt = Bvh::build(s.mesh());
        for x in -5..=5 {
            let origin = Vec3::new(x as f32, 20., 0.05);
            let fresh = rebuilt.raycast(s.mesh.points(), origin, -Vec3::Y).unwrap();
            let local = s.hit(origin, -Vec3::Y).unwrap();
            assert!(local.distance(origin - Vec3::Y * fresh.t) < 1e-4);
        }
        let mut scratch = NormalScratch::default();
        for smoothing in [
            Smoothing::Flat,
            Smoothing::Smooth,
            Smoothing::Angle(0.2),
            Smoothing::Weighted(1.),
        ] {
            let (mut before, mut after) = (Vec::new(), Vec::new());
            corner_normals(&mesh, smoothing, &mut scratch, &mut before);
            corner_normals(&s.mesh, smoothing, &mut scratch, &mut after);
            for (c, n) in after.into_iter().enumerate() {
                if n != before[c] {
                    assert!(s.corner_pages().contains(&u32_index(c / PAGE)));
                }
                assert!(s.corner_normal(c, smoothing).distance(n) < 1e-5);
            }
        }
        assert!(s.corner_pages().len() < mesh.corner_count().div_ceil(PAGE));
    }
}
