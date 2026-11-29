//! Noise for fields and deformers (see `docs/reference/field-sources.md`):
//! the fractal **value** noise the Displace deformer has used since 1.3
//! (moved here unchanged, so its results stay the same) and a Perlin-style
//! **gradient** noise beside it. Both are pure functions of the point and a
//! seed, in 0 – 1.

use glam::Vec3;

/// The most octaves (layers of detail) either noise sums.
pub const MAX_OCTAVES: u32 = 8;

/// Smooth value noise in 0 – 1 (fractal, `octaves` layers, each half the
/// size and half as strong).
#[must_use]
pub fn value(p: Vec3, octaves: u32, seed: u32) -> f32 {
    let mut sum = 0.0;
    let mut weight = 0.5;
    let mut total = 0.0;
    let mut q = p;
    for o in 0..octaves.clamp(1, MAX_OCTAVES) {
        sum += value_noise(q, seed.wrapping_add(o * 7919)) * weight;
        total += weight;
        weight *= 0.5;
        q *= 2.03;
    }
    if total > 0.0 { sum / total } else { 0.5 }
}

/// Smooth gradient noise in 0 – 1 (fractal like [`value`]): no grid look,
/// 0.5 on average.
#[must_use]
pub fn gradient(p: Vec3, octaves: u32, seed: u32) -> f32 {
    let mut sum = 0.0;
    let mut weight = 0.5;
    let mut total = 0.0;
    let mut q = p;
    for o in 0..octaves.clamp(1, MAX_OCTAVES) {
        sum += gradient_noise(q, seed.wrapping_add(o * 7919)) * weight;
        total += weight;
        weight *= 0.5;
        q *= 2.03;
    }
    if total > 0.0 {
        (sum / total * 0.5 + 0.5).clamp(0.0, 1.0)
    } else {
        0.5
    }
}

fn mix_bits(x: i32, y: i32, z: i32, seed: u32) -> u32 {
    let mut h = (x as u32).wrapping_mul(0x8da6_b343)
        ^ (y as u32).wrapping_mul(0xd816_3841)
        ^ (z as u32).wrapping_mul(0xcb1a_b31f)
        ^ seed.wrapping_mul(0x9e37_79b9);
    h ^= h >> 13;
    h = h.wrapping_mul(0x5bd1_e995);
    h ^= h >> 15;
    h
}

/// A random value in 0 – 1 for a lattice point (also the Explode deformer's
/// per-face randoms).
pub(crate) fn hash(x: i32, y: i32, z: i32, seed: u32) -> f32 {
    (mix_bits(x, y, z, seed) & 0x00ff_ffff) as f32 / 16_777_215.0
}

fn value_noise(p: Vec3, seed: u32) -> f32 {
    if !p.is_finite() {
        return 0.5;
    }
    let f = p.floor();
    let t = p - f;
    let s = t * t * (Vec3::splat(3.0) - t * 2.0);
    let (x, y, z) = (f.x as i32, f.y as i32, f.z as i32);
    let c = |dx: i32, dy: i32, dz: i32| hash(x.wrapping_add(dx), y.wrapping_add(dy), z.wrapping_add(dz), seed);
    let lerp = |a: f32, b: f32, t: f32| a + (b - a) * t;
    let x00 = lerp(c(0, 0, 0), c(1, 0, 0), s.x);
    let x10 = lerp(c(0, 1, 0), c(1, 1, 0), s.x);
    let x01 = lerp(c(0, 0, 1), c(1, 0, 1), s.x);
    let x11 = lerp(c(0, 1, 1), c(1, 1, 1), s.x);
    lerp(lerp(x00, x10, s.y), lerp(x01, x11, s.y), s.z)
}

/// The twelve edge directions of a cube (Perlin's improved noise), four
/// repeated so a hash picks one with a mask.
const GRADIENTS: [Vec3; 16] = [
    Vec3::new(1.0, 1.0, 0.0),
    Vec3::new(-1.0, 1.0, 0.0),
    Vec3::new(1.0, -1.0, 0.0),
    Vec3::new(-1.0, -1.0, 0.0),
    Vec3::new(1.0, 0.0, 1.0),
    Vec3::new(-1.0, 0.0, 1.0),
    Vec3::new(1.0, 0.0, -1.0),
    Vec3::new(-1.0, 0.0, -1.0),
    Vec3::new(0.0, 1.0, 1.0),
    Vec3::new(0.0, -1.0, 1.0),
    Vec3::new(0.0, 1.0, -1.0),
    Vec3::new(0.0, -1.0, -1.0),
    Vec3::new(1.0, 1.0, 0.0),
    Vec3::new(-1.0, 1.0, 0.0),
    Vec3::new(0.0, -1.0, 1.0),
    Vec3::new(0.0, -1.0, -1.0),
];

/// A fixed shuffle of 0 – 255 (Perlin's permutation table, made by a
/// Fisher-Yates shuffle with a small LCG at compile time).
const PERMUTATION: [u8; 256] = {
    let mut table = [0u8; 256];
    let mut i = 0;
    while i < 256 {
        table[i] = i as u8;
        i += 1;
    }
    let mut state: u32 = 0x2545_f491;
    let mut i = 255;
    while i > 0 {
        state = state.wrapping_mul(1_664_525).wrapping_add(1_013_904_223);
        let j = (state >> 8) as usize % (i + 1);
        table.swap(i, j);
        i -= 1;
    }
    table
};

fn perm(i: i32) -> i32 {
    i32::from(PERMUTATION[(i & 255) as usize])
}

/// One octave of gradient noise in about −1 … 1. The seed shifts the
/// lattice (a different noise of the same look).
fn gradient_noise(p: Vec3, seed: u32) -> f32 {
    if !p.is_finite() {
        return 0.0;
    }
    let bits = mix_bits(seed as i32, 17, 31, 0x5eed);
    let shift = |k: u32| ((bits >> k) & 255) as i32;
    let f = p.floor();
    let t = p - f;
    // Quintic fade: continuous second derivative.
    let s = t * t * t * (t * (t * 6.0 - Vec3::splat(15.0)) + Vec3::splat(10.0));
    let (x, y, z) = (
        (f.x as i32).wrapping_add(shift(0)),
        (f.y as i32).wrapping_add(shift(8)),
        (f.z as i32).wrapping_add(shift(16)),
    );
    let (a, b) = (perm(x), perm(x.wrapping_add(1)));
    let (aa, ab, ba, bb) = (perm(a + y), perm(a + y + 1), perm(b + y), perm(b + y + 1));
    let corner = |h: i32, d: Vec3| GRADIENTS[(perm(h) & 15) as usize].dot(t - d);
    let lerp = |a: f32, b: f32, t: f32| a + (b - a) * t;
    let x00 = lerp(corner(aa + z, Vec3::ZERO), corner(ba + z, Vec3::X), s.x);
    let x10 = lerp(corner(ab + z, Vec3::Y), corner(bb + z, Vec3::new(1.0, 1.0, 0.0)), s.x);
    let x01 = lerp(
        corner(aa + z + 1, Vec3::Z),
        corner(ba + z + 1, Vec3::new(1.0, 0.0, 1.0)),
        s.x,
    );
    let x11 = lerp(
        corner(ab + z + 1, Vec3::new(0.0, 1.0, 1.0)),
        corner(bb + z + 1, Vec3::ONE),
        s.x,
    );
    // The sum of the corners stays within about ±1 for these gradients.
    lerp(lerp(x00, x10, s.y), lerp(x01, x11, s.y), s.z)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn both_noises_stay_in_range_repeat_and_vary() {
        for noise in [value, gradient] {
            let mut low = 1.0f32;
            let mut high = 0.0f32;
            for i in 0..2000u16 {
                let k = f32::from(i);
                let p = Vec3::new(k * 0.37, k * 0.11 - 40.0, (k * 0.013).sin() * 9.0);
                let v = noise(p, 3, 7);
                assert!((0.0..=1.0).contains(&v), "{v}");
                assert_eq!(v, noise(p, 3, 7), "repeatable");
                low = low.min(v);
                high = high.max(v);
            }
            assert!(high - low > 0.3, "it varies: {low} – {high}");
            let p = Vec3::new(1.3, 2.7, -0.4);
            assert_ne!(noise(p, 3, 7), noise(p, 3, 8), "per seed");
            for bad in [Vec3::NAN, Vec3::INFINITY, Vec3::splat(1e30)] {
                assert!((0.0..=1.0).contains(&noise(bad, 3, 1)), "{bad}");
            }
        }
    }

    #[test]
    fn gradient_noise_is_smooth() {
        // A tiny step changes the value a little only.
        for i in 0..200u16 {
            let p = Vec3::new(f32::from(i) * 0.173, 0.5, -1.25);
            let d = (gradient(p, 1, 3) - gradient(p + Vec3::X * 1e-3, 1, 3)).abs();
            assert!(d < 0.01, "{d}");
        }
    }
}
