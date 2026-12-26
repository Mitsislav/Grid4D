//! Project sculpt detail into the target's UV square. All distances are local cm.
use crate::{
    Bvh, PolyMesh, Smoothing, TriMesh, Triangulator,
    normals::{NormalScratch, corner_normals},
    us, uv,
};
use glam::{Vec2, Vec3};

#[derive(Clone, Copy, Debug, PartialEq, Eq, Default)]
pub enum Maps {
    #[default]
    Normal,
    Displacement,
    Both,
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Settings {
    pub maps: Maps,
    pub width: u32,
    pub height: u32,
    pub padding: u32,
    pub distance: f32,
}
impl Default for Settings {
    fn default() -> Self {
        Self {
            maps: Maps::Normal,
            width: 2048,
            height: 2048,
            padding: 8,
            distance: 10.,
        }
    }
}
impl Settings {
    // Limit both the four-channel working set and subsequent texture decoding.
    pub const MAX_PIXELS: u32 = 4096 * 4096;
    pub fn valid(self) -> bool {
        (1..=16384).contains(&self.width)
            && (1..=16384).contains(&self.height)
            && self.width * self.height <= Self::MAX_PIXELS
            && self.distance.is_finite()
            && self.distance > 0.
            && (self.distance * 2.).is_finite()
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Error {
    Settings,
    MissingUvs,
    NoCoverage,
    Cancelled,
}

#[derive(Debug)]
pub struct Output {
    /// Unit tangent-space normals. Missing texels point straight out.
    pub normals: Option<Vec<Vec3>>,
    /// Signed centimetres. Missing texels have zero displacement.
    pub displacement: Option<Vec<f32>>,
    pub hits: usize,
    pub misses: usize,
}

struct Source<'a> {
    mesh: &'a PolyMesh,
    tree: Bvh,
    normals: Vec<Vec3>,
}
impl Source<'_> {
    fn sample(&self, p: Vec3, n: Vec3, range: f32) -> Option<(f32, Vec3)> {
        let cast = |sign: f32| {
            self.tree
                .cast::<true>(|i| self.mesh.points()[us(i)], p, n * sign, range, |_| true)
                .filter(|(hit, _, _)| hit.t <= range)
                .map(|(hit, indices, weights)| (hit.t * sign, us(hit.face), indices, weights))
        };
        let (distance, face, indices, weights) = [cast(1.), cast(-1.)]
            .into_iter()
            .flatten()
            .min_by(|a, b| a.0.abs().total_cmp(&b.0.abs()))?;
        if self.normals.is_empty() {
            return Some((distance, n));
        }
        let mut normal = Vec3::ZERO;
        // Corners keep the source's smoothing splits across polygon boundaries.
        for (i, w) in indices.into_iter().zip(weights.to_array()) {
            let corner = self
                .mesh
                .corner_range(face)
                .find(|&c| self.mesh.corner_points()[c] == i)?;
            normal += self.normals[corner] * w;
        }
        Some((distance, normal.normalize_or(n)))
    }
}

#[derive(Clone, Copy, PartialEq, Eq)]
enum Coverage {
    Empty,
    Miss,
    Hit,
    Padding,
}

/// The callback returns false to cancel. Overlapping UVs use the first
/// covered triangle in mesh order. Rasterization samples pixel centres.
pub fn project(
    low: &PolyMesh,
    high: &PolyMesh,
    smoothing: Smoothing,
    settings: Settings,
    mut progress: impl FnMut(f32) -> bool,
) -> Result<Output, Error> {
    if !settings.valid() {
        return Err(Error::Settings);
    }
    if low.uvs().is_none() {
        return Err(Error::MissingUvs);
    }
    let mut check = |v| if progress(v) { Ok(()) } else { Err(Error::Cancelled) };
    check(0.)?;
    let mut tri = TriMesh::default();
    Triangulator::new().triangulate(low, smoothing, &mut tri);
    let mut tangents = Vec::new();
    let mut normals = Vec::new();
    if settings.maps != Maps::Displacement {
        uv::tangents(&tri.positions, &tri.normals, &tri.uvs, &tri.indices, &mut tangents);
        check(0.03)?;
        corner_normals(high, smoothing, &mut NormalScratch::default(), &mut normals);
    }
    check(0.07)?;
    let source = Source {
        mesh: high,
        tree: Bvh::build(high),
        normals,
    };
    check(0.15)?;
    let [width, height] = [settings.width, settings.height].map(us);
    let count = width * height;
    let mut out = Output {
        normals: (settings.maps != Maps::Displacement).then(|| vec![Vec3::Z; count]),
        displacement: (settings.maps != Maps::Normal).then(|| vec![0.; count]),
        hits: 0,
        misses: 0,
    };
    let mut coverage = vec![Coverage::Empty; count];
    let size = Vec2::new(width as f32, height as f32);
    let triangles = tri.indices.as_chunks::<3>().0;
    for (index, triangle) in triangles.iter().enumerate() {
        let fraction = |f: f32| 0.15 + 0.75 * (index as f32 + f) / triangles.len() as f32;
        if index % 256 == 0 {
            check(fraction(0.))?;
        }
        let [a, b, c] = triangle.map(us);
        let [u, v, w] = [a, b, c].map(|i| tri.uvs[i] * size);
        let det = (v - u).perp_dot(w - u);
        if det == 0. || !det.is_finite() {
            continue;
        }
        let min = u.min(v).min(w).floor().clamp(Vec2::ZERO, size);
        let max = u.max(v).max(w).ceil().clamp(Vec2::ZERO, size);
        for y in min.y as usize..max.y as usize {
            if y % 8 == 0 {
                check(fraction((y as f32 - min.y) / (max.y - min.y)))?;
            }
            for x in min.x as usize..max.x as usize {
                let i = y * width + x;
                if coverage[i] != Coverage::Empty {
                    continue;
                }
                let at = Vec2::new(x as f32 + 0.5, y as f32 + 0.5) - u;
                let b1 = at.perp_dot(w - u) / det;
                let b2 = (v - u).perp_dot(at) / det;
                let b0 = 1. - b1 - b2;
                if b0.min(b1).min(b2) < -1e-6 {
                    continue;
                }
                let interp = |data: &[Vec3]| data[a] * b0 + data[b] * b1 + data[c] * b2;
                let n = interp(&tri.normals).normalize_or(tri.normals[a]);
                let Some((distance, normal)) = source.sample(interp(&tri.positions), n, settings.distance) else {
                    coverage[i] = Coverage::Miss;
                    out.misses += 1;
                    continue;
                };
                if let Some(values) = &mut out.displacement {
                    values[i] = distance;
                }
                if let Some(values) = &mut out.normals {
                    let t = tangents[a] * b0 + tangents[b] * b1 + tangents[c] * b2;
                    let tangent = (t.truncate() - n * n.dot(t.truncate())).normalize_or_zero();
                    let bitangent = n.cross(tangent) * t.w.signum();
                    values[i] =
                        Vec3::new(normal.dot(tangent), normal.dot(bitangent), normal.dot(n)).normalize_or(Vec3::Z);
                }
                out.hits += 1;
                coverage[i] = Coverage::Hit;
            }
        }
    }
    if out.hits + out.misses == 0 {
        return Err(Error::NoCoverage);
    }
    drop(source);
    if settings.padding > 0 && out.hits > 0 && out.hits + out.misses < count {
        out.pad(width, height, settings.padding, &mut coverage, &mut check)?;
    }
    check(1.)?;
    Ok(out)
}

impl Output {
    /// Grow one ring at a time, never crossing an occupied miss.
    fn pad(
        &mut self,
        width: usize,
        height: usize,
        padding: u32,
        state: &mut [Coverage],
        check: &mut impl FnMut(f32) -> Result<(), Error>,
    ) -> Result<(), Error> {
        let mut frontier = Vec::new();
        let mut next = Vec::new();
        for step in 0..padding {
            let mut spread = |i: usize| {
                if step == 0 && state[i] != Coverage::Hit {
                    return;
                }
                let (x, y) = (i % width, i / width);
                for row in y.saturating_sub(1)..=(y + 1).min(height - 1) {
                    for col in x.saturating_sub(1)..=(x + 1).min(width - 1) {
                        let j = row * width + col;
                        if state[j] != Coverage::Empty {
                            continue;
                        }
                        state[j] = Coverage::Padding;
                        if let Some(v) = &mut self.normals {
                            v[j] = v[i];
                        }
                        if let Some(v) = &mut self.displacement {
                            v[j] = v[i];
                        }
                        next.push(j);
                    }
                }
            };
            // Scan the full image just once, then only the last ring.
            let initial = if step == 0 { width * height } else { 0 };
            for (k, i) in (0..initial).chain(frontier.iter().copied()).enumerate() {
                if k % 16384 == 0 {
                    check(0.9 + 0.1 * step as f32 / padding as f32)?;
                }
                spread(i);
            }
            if next.is_empty() {
                break;
            }
            std::mem::swap(&mut frontier, &mut next);
            next.clear();
        }
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::primitives;

    fn settings() -> Settings {
        Settings {
            maps: Maps::Both,
            width: 16,
            height: 8,
            distance: 2.,
            padding: 0,
        }
    }

    #[test]
    fn flat_patch_and_sloped_source_have_the_renderers_tangent_sign() {
        let low = primitives::plane(4., 4., 1, 1);
        let flat = project(&low, &low, Smoothing::Smooth, settings(), |_| true).expect("flat");
        assert_eq!((flat.hits, flat.misses), (128, 0));
        assert!(flat.normals.expect("normal").iter().all(|n| *n == Vec3::Z));
        assert!(flat.displacement.expect("height").iter().all(|d| *d == 0.));
        let mut high = primitives::plane(4., 4., 4, 4);
        for p in high.points_mut() {
            p.y = p.x * 0.25 + p.z * 0.5;
        }
        let map = project(&low, &high, Smoothing::Smooth, settings(), |_| true).expect("slope");
        let d = map.displacement.expect("height");
        assert!(d[0] < -1. && d[127] > 1.);
        let expected = Vec3::new(-0.25, 0.5, 1.).normalize();
        assert!(map.normals.expect("normal").iter().all(|n| n.distance(expected) < 1e-5));
    }

    #[test]
    fn nearest_surface_in_either_direction_wins_and_misses_stay_neutral() {
        let low = primitives::plane(4., 4., 1, 1);
        let mut high = primitives::plane(4., 4., 1, 1);
        for p in high.points_mut() {
            p.y = 1.;
        }
        for p in low.points() {
            high.add_point(*p - Vec3::Y * 0.25).expect("point");
        }
        high.add_face(&[4, 6, 7, 5]).expect("quad");
        let mut s = settings();
        let map = project(&low, &high, Smoothing::Flat, s, |_| true).expect("near side");
        assert!(map.displacement.expect("height").iter().all(|d| *d == -0.25));
        s.distance = 0.1;
        s.padding = 3;
        let map = project(&low, &high, Smoothing::Flat, s, |_| true).expect("out of reach");
        assert_eq!((map.hits, map.misses), (0, 128));
        assert!(map.displacement.expect("height").iter().all(|d| *d == 0.));
    }

    #[test]
    fn padding_extends_hits_only_into_unoccupied_pixels_and_can_cancel() {
        let mut low = primitives::plane(4., 4., 1, 1);
        let mut high = low.clone();
        for p in high.points_mut() {
            p.y = 1.;
        }
        let uvs = low
            .uvs()
            .expect("UVs")
            .iter()
            .map(|uv| *uv * 0.5 + Vec2::splat(0.25))
            .collect();
        low.set_uvs(Some(uvs)).expect("UVs");
        let s = Settings {
            padding: 1,
            ..settings()
        };
        let map = project(&low, &high, Smoothing::Flat, s, |_| true).expect("island");
        assert_eq!(map.hits, 32);
        assert_eq!(
            map.displacement.expect("height").iter().filter(|&&d| d == 1.).count(),
            60
        );
        assert_eq!(
            project(&low, &high, Smoothing::Flat, s, |f| f < 0.9).err(),
            Some(Error::Cancelled)
        );
        low.set_uvs(None).expect("remove UVs");
        assert_eq!(
            project(&low, &high, Smoothing::Flat, s, |_| true).err(),
            Some(Error::MissingUvs)
        );
    }
}
