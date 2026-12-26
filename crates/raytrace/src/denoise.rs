//! The denoiser: an edge-avoiding à-trous wavelet filter (after Dammertz et
//! al., 2010) over the finished picture, guided by what the render saw
//! first in each pixel — the surface's colour, which way it faces, how far
//! it is — and by how noisy each pixel still is (see
//! `docs/reference/render-sampling.md`).
//!
//! Light is filtered divided by the surface colour and multiplied back, so
//! textures stay sharp; the lighting and light-group passes are filtered
//! with the picture's own weights, so they still add up to it.

use glam::Vec3;
use rayon::prelude::*;

use crate::{Image, PassLayer, image::ROW};

/// Rounds of the filter; the holes between taps double each round
/// (1, 2, 4, 8, 16 pixels).
const ROUNDS: u32 = 5;
/// The B3 spline's weights for the five taps along each axis.
const KERNEL: [f32; 5] = [1.0 / 16.0, 1.0 / 4.0, 3.0 / 8.0, 1.0 / 4.0, 1.0 / 16.0];
/// How alike two normals must be: their cosine to this power.
const NORMAL_POWER: i32 = 64;
/// Allowed depth difference, relative to the depth's change per pixel.
const DEPTH_SIGMA: f32 = 1.0;
/// Allowed difference of surface colours (squared, per channel summed).
const ALBEDO_SIGMA: f32 = 0.02;
/// Allowed difference of brightness, in standard deviations of the noise.
const LUMINANCE_SIGMA: f32 = 4.0;
/// Surface colours darker than this are not divided by (no light to keep).
const ALBEDO_FLOOR: f32 = 0.02;
/// Depth of pixels that met nothing.
const NOTHING: f32 = f32::MAX;
/// Powers of e below this are zero in an `f32`.
const VANISHES: f32 = -104.0;

/// What the render saw first in each pixel, for the denoiser: averaged
/// over the samples that met a surface.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Guides {
    /// The surface colour, three per pixel.
    pub(crate) albedo: Vec<f32>,
    /// The world normal, three per pixel.
    pub(crate) normal: Vec<f32>,
    /// Distance along the view; [`f32::MAX`] where nothing was met.
    pub(crate) depth: Vec<f32>,
    /// How noisy the pixel's brightness still is: the variance of its
    /// average, estimated from its two halves of samples.
    pub(crate) variance: Vec<f32>,
}

/// The names of the passes filtered with the picture.
fn filtered(layer: &PassLayer) -> bool {
    layer.channels.len() == 3
        && !layer.float
        && (grid4d_scene::Pass::LIGHTING.iter().any(|p| p.name() == layer.name) || layer.name.starts_with("Group."))
}

/// Cleans `image` (rendered with [`Progressive::with_denoising`]
/// (crate::Progressive::with_denoising)), keeping `strength` (0…1) of the
/// result over the noisy picture. The picture before is kept as a pass
/// named `Noisy`. Returns `false`, changing nothing, when the image has no
/// guides.
pub fn denoise(image: &mut Image, strength: f32) -> bool {
    let Some(guides) = image.guides.as_ref() else {
        return false;
    };
    let (w, h) = (
        usize::try_from(image.width).unwrap_or(0),
        usize::try_from(image.height).unwrap_or(0),
    );
    let count = w * h;
    if count == 0 || guides.depth.len() != count {
        return false;
    }
    let strength = strength.clamp(0.0, 1.0);
    // Light divided by the surface colour, for the picture and each
    // filtered pass.
    // Colours are premultiplied by coverage: an edge pixel half over the
    // background holds half its surface's light. Divided by its coverage
    // too, it filters like its neighbours and keeps its soft edge.
    let divisor: Vec<Vec3> = each(count, |i| {
        let a = vec3(&guides.albedo, i);
        let colour = Vec3::select(a.cmplt(Vec3::splat(ALBEDO_FLOOR)), Vec3::ONE, a);
        let coverage = image.pixels.get(i).map_or(1.0, |p| p[3]);
        if coverage > 0.0 { colour * coverage } else { colour }
    });
    let mut layers: Vec<Vec<Vec3>> = Vec::new();
    layers.push(each(count, |i| {
        let p = image.pixels[i];
        Vec3::new(p[0], p[1], p[2]) / divisor[i]
    }));
    let passes: Vec<usize> = (0..image.passes.len())
        .filter(|&i| filtered(&image.passes[i]))
        .collect();
    for &index in &passes {
        let values = &image.passes[index].values;
        layers.push(each(count, |i| vec3(values, i) / divisor[i]));
    }
    // The noise in the same units as the light filtered: divided by the
    // surface colour and coverage too (squared, for a variance).
    let demodulated: Vec<f32> = each(count, |i| {
        let v = guides.variance.get(i).copied().unwrap_or(0.0);
        v / luminance(divisor[i]).max(ALBEDO_FLOOR).powi(2)
    });
    let mut variance = prefiltered(&demodulated, w, h);
    let gradient = depth_gradient(&guides.depth, w, h);
    let mut seen: Vec<Seen> = each(count, |i| Seen {
        // Averaged normals may be short (a thin surface seen from both
        // sides in one pixel): only their directions are compared, and a
        // pixel with none is like any other.
        normal: vec3(&guides.normal, i).normalize_or_zero(),
        depth: guides.depth[i],
        albedo: vec3(&guides.albedo, i),
        light: 0.0,
    });
    let mut next: Vec<Vec<Vec3>> = layers.iter().map(|l| vec![Vec3::ZERO; l.len()]).collect();
    let mut next_variance = vec![0.0; count];
    for round in 0..ROUNDS {
        let light = &layers[0];
        seen.par_iter_mut()
            .zip(light)
            .with_min_len(ROW)
            .for_each(|(seen, &light)| seen.light = luminance(light));
        let filter = Round {
            seen: &seen,
            gradient: &gradient,
            variance: &variance,
            layers: &layers,
            w,
            h,
            taps: taps(1 << round),
        };
        // Pixel by pixel, rows in parallel: the weights once, applied to the
        // noise and to every layer.
        let mut rows: Vec<Row<'_>> = next_variance
            .chunks_mut(w)
            .map(|variance| Row {
                variance,
                layers: Vec::with_capacity(layers.len()),
            })
            .collect();
        for out in &mut next {
            for (row, chunk) in rows.iter_mut().zip(out.chunks_mut(w)) {
                row.layers.push(chunk);
            }
        }
        rows.par_iter_mut().enumerate().for_each(|(y, row)| {
            for x in 0..w {
                filter.apply(x, y, row);
            }
        });
        drop(rows);
        std::mem::swap(&mut layers, &mut next);
        std::mem::swap(&mut variance, &mut next_variance);
    }
    // The noisy picture, kept beside the result.
    let noisy = PassLayer {
        name: "Noisy".to_owned(),
        channels: vec!["R", "G", "B"],
        float: false,
        values: image
            .pixels
            .par_iter()
            .with_min_len(ROW)
            .flat_map_iter(|p| [p[0], p[1], p[2]])
            .collect(),
    };
    let mix = |noisy: Vec3, clean: Vec3| noisy.lerp(clean, strength);
    let pixels = image.pixels.par_iter_mut().enumerate();
    pixels.with_min_len(ROW).for_each(|(i, pixel)| {
        let clean = layers[0][i] * divisor[i];
        let out = mix(Vec3::new(pixel[0], pixel[1], pixel[2]), clean);
        (pixel[0], pixel[1], pixel[2]) = (out.x, out.y, out.z);
    });
    for (k, &index) in passes.iter().enumerate() {
        let values = image.passes[index].values.par_chunks_exact_mut(3).enumerate();
        values.take(count).with_min_len(ROW).for_each(|(i, v)| {
            let out = mix(Vec3::new(v[0], v[1], v[2]), layers[k + 1][i] * divisor[i]);
            v.copy_from_slice(&[out.x, out.y, out.z]);
        });
    }
    image.passes.push(noisy);
    true
}

/// `value(i)` for every pixel, worked out in parallel.
fn each<T: Send>(count: usize, value: impl Fn(usize) -> T + Send + Sync) -> Vec<T> {
    (0..count).into_par_iter().with_min_len(ROW).map(value).collect()
}

/// Three floats of `values` at pixel `i` (zero past the end).
fn vec3(values: &[f32], i: usize) -> Vec3 {
    values
        .get(i * 3..i * 3 + 3)
        .map_or(Vec3::ZERO, |v| Vec3::new(v[0], v[1], v[2]))
}

/// The variance blurred over 3 × 3 pixels: one pixel's estimate is noisy.
fn prefiltered(variance: &[f32], w: usize, h: usize) -> Vec<f32> {
    const WEIGHTS: [f32; 3] = [0.25, 0.5, 0.25];
    (0..w * h)
        .into_par_iter()
        .with_min_len(ROW)
        .map(|i| {
            let (x, y) = (i % w, i / w);
            let (mut sum, mut total) = (0.0, 0.0);
            for (dy, wy) in WEIGHTS.iter().enumerate() {
                for (dx, wx) in WEIGHTS.iter().enumerate() {
                    let (Some(nx), Some(ny)) = ((x + dx).checked_sub(1), (y + dy).checked_sub(1)) else {
                        continue;
                    };
                    if nx < w && ny < h {
                        let weight = wx * wy;
                        sum += variance.get(ny * w + nx).copied().unwrap_or(0.0) * weight;
                        total += weight;
                    }
                }
            }
            if total > 0.0 { sum / total } else { 0.0 }
        })
        .collect()
}

/// How much the depth changes from each pixel to the next (the larger of
/// across and down), so slanted surfaces are not taken for edges.
fn depth_gradient(depth: &[f32], w: usize, h: usize) -> Vec<f32> {
    (0..w * h)
        .into_par_iter()
        .with_min_len(ROW)
        .map(|i| {
            let (x, y) = (i % w, i / w);
            let z = depth[i];
            if z >= NOTHING {
                return 0.0;
            }
            let change = |j: Option<usize>| {
                j.and_then(|j| depth.get(j))
                    .filter(|&&n| n < NOTHING)
                    .map_or(0.0, |&n| (n - z).abs())
            };
            let right = change((x + 1 < w).then_some(i + 1));
            let left = change(x.checked_sub(1).map(|_| i - 1));
            let down = change((y + 1 < h).then_some(i + w));
            let up = change(y.checked_sub(1).map(|_| i - w));
            right.min(left).max(down.min(up))
        })
        .collect()
}

/// What neighbours are compared by, together in memory.
#[derive(Clone, Copy)]
struct Seen {
    /// The normal's direction (zero: none).
    normal: Vec3,
    depth: f32,
    albedo: Vec3,
    /// The brightness of the light (divided by the surface colour) going into
    /// this round.
    light: f32,
}

/// A neighbour's place, from the pixel.
#[derive(Clone, Copy, Default)]
struct Tap {
    across: isize,
    down: isize,
    /// The kernel's weight.
    weight: f32,
    distance: f32,
}

/// The kernel's 25 neighbours, `step` pixels apart.
fn taps(step: u8) -> [Tap; 25] {
    let mut taps = [Tap::default(); 25];
    let places = [-2i8, -1, 0, 1, 2];
    let rows = places.iter().zip(KERNEL);
    let all = rows.flat_map(|(&j, ky)| places.iter().zip(KERNEL).map(move |(&i, kx)| (i, j, kx * ky)));
    for (tap, (i, j, weight)) in taps.iter_mut().zip(all) {
        let (across, down) = (i16::from(i) * i16::from(step), i16::from(j) * i16::from(step));
        *tap = Tap {
            across: isize::from(across),
            down: isize::from(down),
            weight,
            distance: f32::from(across * across + down * down).sqrt(),
        };
    }
    taps
}

/// A row of the picture coming out of a round.
struct Row<'a> {
    variance: &'a mut [f32],
    layers: Vec<&'a mut [Vec3]>,
}

/// One round of the filter.
struct Round<'a> {
    seen: &'a [Seen],
    gradient: &'a [f32],
    variance: &'a [f32],
    /// The picture's light (divided by the surface colour) and the filtered
    /// passes', going in.
    layers: &'a [Vec<Vec3>],
    w: usize,
    h: usize,
    taps: [Tap; 25],
}

fn luminance(c: Vec3) -> f32 {
    c.dot(Vec3::new(0.2126, 0.7152, 0.0722))
}

impl Round<'_> {
    /// The filtered value of every layer at (`x`, `y`), and its noise.
    fn apply(&self, x: usize, y: usize, out: &mut Row<'_>) {
        let p = y * self.w + x;
        // The neighbours that count, and how much.
        let mut near = [(0usize, 0.0f32); 25];
        let mut found = 0;
        self.weigh(x, y, |q, weight| {
            near[found] = (q, weight);
            found += 1;
        });
        let near = &near[..found];
        let (mut noise, mut total) = (0.0, 0.0);
        for &(q, weight) in near {
            noise += weight * weight * self.variance[q];
            total += weight;
        }
        let counts = total > 0.0;
        out.variance[x] = if counts {
            noise / (total * total)
        } else {
            self.variance[p]
        };
        for (out, layer) in out.layers.iter_mut().zip(self.layers) {
            out[x] = if counts {
                let mut sum = Vec3::ZERO;
                for &(q, weight) in near {
                    sum += layer[q] * weight;
                }
                sum / total
            } else {
                layer[p]
            };
        }
    }

    /// Tells `each` how much the neighbours of (`x`, `y`) count that do.
    fn weigh(&self, x: usize, y: usize, mut each: impl FnMut(usize, f32)) {
        let p = y * self.w + x;
        let here = self.seen[p];
        // Pixels that met nothing (a background, maybe a picture) stay as
        // they are, and surfaces do not mix with them.
        let nothing = here.depth >= NOTHING;
        let sigma_light = LUMINANCE_SIGMA * self.variance[p].max(0.0).sqrt() + 1e-4;
        let slope = DEPTH_SIGMA * self.gradient[p];
        let far = 1e-3 * here.depth.abs();
        for tap in &self.taps {
            let place = (x.checked_add_signed(tap.across), y.checked_add_signed(tap.down));
            let (Some(nx), Some(ny)) = place else {
                continue;
            };
            if nx >= self.w || ny >= self.h {
                continue;
            }
            let q = ny * self.w + nx;
            if q == p {
                each(q, tap.weight);
                continue;
            }
            let there = &self.seen[q];
            if nothing || there.depth >= NOTHING {
                continue;
            }
            let normal = if here.normal == Vec3::ZERO || there.normal == Vec3::ZERO {
                1.0
            } else {
                here.normal.dot(there.normal).max(0.0).powi(NORMAL_POWER)
            };
            if normal <= 0.0 {
                continue;
            }
            let depth = (here.depth - there.depth).abs() / (slope * tap.distance + far + 1e-4);
            let albedo = (here.albedo - there.albedo).length_squared() / ALBEDO_SIGMA;
            let light = (here.light - there.light).abs() / sigma_light;
            let unlike = -depth - albedo - light;
            if unlike < VANISHES {
                continue;
            }
            let weight = tap.weight * (normal * unlike.exp());
            if weight > 0.0 {
                each(q, weight);
            }
        }
    }
}
