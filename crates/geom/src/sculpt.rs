//! Level-zero sculpting. The surface owns the working positions. It keeps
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
}

impl Brush {
    pub const ALL: [Self; 4] = [Self::Draw, Self::Smooth, Self::Inflate, Self::Grab];
    pub const fn label(self) -> &'static str {
        match self {
            Self::Draw => "Draw",
            Self::Smooth => "Smooth",
            Self::Inflate => "Inflate",
            Self::Grab => "Grab",
        }
    }
}

#[derive(Clone, Copy, Debug)]
pub struct Settings {
    pub brush: Brush,
    pub radius: f32,
    pub world_units: bool,
    pub strength: f32,
    pub spacing: f32,
    pub falloff: Falloff,
    pub pressure_strength: bool,
    pub pressure_radius: bool,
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
        }
    }
}
impl Settings {
    /// Radius and signed strength. Missing pressure (including mouse) is full.
    pub fn dab(self, force: Option<f32>, invert: bool, smooth: bool) -> Dab {
        let pressure = force.filter(|v| v.is_finite()).unwrap_or(1.0).clamp(0.0, 1.0);
        let brush = if smooth { Brush::Smooth } else { self.brush };
        let sign = if invert && matches!(brush, Brush::Draw | Brush::Inflate) {
            -1.0
        } else {
            1.0
        };
        Dab {
            brush,
            falloff: self.falloff,
            radius: self.radius * if self.pressure_radius { pressure } else { 1.0 },
            strength: sign * self.strength.clamp(0.0, 1.0) * if self.pressure_strength { pressure } else { 1.0 },
        }
    }
}

#[derive(Clone, Copy, Debug)]
pub struct Dab {
    pub brush: Brush,
    pub falloff: Falloff,
    pub radius: f32,
    pub strength: f32,
}

/// Distance along the pointer path, in the same units as the sample positions.
#[derive(Debug, Default)]
pub struct Stroke {
    last: Option<(Vec2, f32)>,
    remaining: f32,
}
impl Stroke {
    pub fn break_path(&mut self) {
        self.last = None;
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
    caught: Vec<(u32, f32, Vec3)>,
    seen: Set,
    samples: Vec<(u32, f32)>,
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
            caught: Vec::new(),
            seen: Set::new(n),
            samples: Vec::new(),
            next: Vec::new(),
            world: Mat3::IDENTITY,
            inverse: Mat3::IDENTITY,
            mesh,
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
        if point == &at || !at.is_finite() {
            return;
        }
        if self.touched.insert(p) {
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
        self.caught.clear();
        self.original.clear();
        self.touched.clear();
    }

    /// One dab centred on an object-space hit, with radius in world cm.
    /// Grab captures the press and subsequently uses grab_to.
    pub fn dab(&mut self, centre: Vec3, dab: Dab) {
        if !(dab.radius > 0.0
            && dab.radius.is_finite()
            && centre.is_finite()
            && dab.strength.is_finite()
            && self.inverse.is_finite())
            || dab.strength == 0.0
            || self.inverse == Mat3::ZERO
        {
            return;
        }
        self.samples.clear();
        self.seen.clear();
        let points = self.mesh.points();
        // Infinity norm of the inverse Gram matrix bounds its largest eigenvalue.
        let gram = self.inverse * self.inverse.transpose();
        let bound = (gram.x_axis.abs() + gram.y_axis.abs() + gram.z_axis.abs())
            .max_element()
            .sqrt();
        self.bvh.sphere(points, centre, dab.radius * bound, |p| {
            if self.seen.insert(p) {
                let t = (self.world * (points[us(p)] - centre)).length() / dab.radius;
                let weight = dab.falloff.weight(t) * dab.strength;
                if weight != 0.0 {
                    self.samples.push((p, weight));
                }
            }
        });
        match dab.brush {
            Brush::Grab => {
                self.caught.clear();
                self.caught
                    .extend(self.samples.iter().map(|&(p, w)| (p, w, points[us(p)])));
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
            Brush::Inflate | Brush::Draw => {
                let inverse = self.inverse;
                let normal = |v: Vec3| inverse * (inverse.transpose() * v).normalize_or_zero();
                let area = if dab.brush == Brush::Draw {
                    normal(self.samples.iter().map(|&(p, w)| self.normal(p) * w.abs()).sum())
                } else {
                    Vec3::ZERO
                };
                for i in 0..self.samples.len() {
                    let (p, w) = self.samples[i];
                    let direction = if dab.brush == Brush::Inflate {
                        normal(self.normal(p))
                    } else {
                        area
                    };
                    self.put(p, self.mesh.points()[us(p)] + direction * (w * dab.radius * 0.1));
                }
            }
        }
        self.refresh();
    }

    /// Displacement from the press in object space, even outside the mesh.
    pub fn grab_to(&mut self, delta: Vec3) {
        for i in 0..self.caught.len() {
            let (p, w, origin) = self.caught[i];
            self.put(p, origin + delta * w);
        }
        self.refresh();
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
            radius,
            strength: 1.,
            falloff: Falloff::Smooth,
        }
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
