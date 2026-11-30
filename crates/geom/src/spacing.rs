//! The Spacing effector's work (step 18.5,
//! `docs/reference/mograph-effectors-2.md`): clones closer than twice a
//! radius pushed apart, shrunk or hidden. Neighbours are found in a grid of
//! cells a diameter wide, kept as clone numbers sorted by cell, so nothing is
//! allocated once the buffers have grown, and the result depends only on
//! the input.

use glam::Vec3;

/// Buffers the spacing functions reuse.
#[derive(Clone, Debug, Default)]
pub struct Scratch {
    /// (cell key, clone) sorted by key.
    cells: Vec<(u64, u32)>,
    moves: Vec<Vec3>,
}

/// A cell's key: its three coordinates packed (each wrapped to 21 bits).
fn key(cell: [i64; 3]) -> u64 {
    let part = |c: i64| (c as u64) & 0x1F_FFFF;
    part(cell[0]) | part(cell[1]) << 21 | part(cell[2]) << 42
}

fn cell_of(p: Vec3, size: f32) -> [i64; 3] {
    let c = (p / size).floor();
    // Far-off or non-finite points land in cell 0; they find no neighbours
    // there that are not close anyway.
    [c.x, c.y, c.z].map(|v| if v.is_finite() { v as i64 } else { 0 })
}

/// `points`' clone numbers sorted by cell, into `cells`.
fn build(cells: &mut Vec<(u64, u32)>, points: &[Vec3], size: f32) {
    cells.clear();
    cells.extend(
        points
            .iter()
            .enumerate()
            .map(|(i, &p)| (key(cell_of(p, size)), u32::try_from(i).unwrap_or(u32::MAX))),
    );
    cells.sort_unstable();
}

/// Every clone in the 27 cells round `p`, by number.
fn near(cells: &[(u64, u32)], p: Vec3, size: f32, mut each: impl FnMut(usize)) {
    let [x, y, z] = cell_of(p, size);
    for dz in -1..=1 {
        for dy in -1..=1 {
            for dx in -1..=1 {
                let k = key([x + dx, y + dy, z + dz]);
                let start = cells.partition_point(|&(c, _)| c < k);
                for &(c, i) in &cells[start..] {
                    if c != k {
                        break;
                    }
                    each(i as usize);
                }
            }
        }
    }
}

/// Push: `iterations` passes moving each pair of clones closer than
/// `2 × radius` apart along the line between them, each by its share of the
/// overlap times its weight (0: stays, 1: moves fully). Clones on the same
/// spot part along a direction from their numbers.
pub fn push(points: &mut [Vec3], weights: &[f32], radius: f32, iterations: u32, scratch: &mut Scratch) {
    if !(radius.is_finite() && radius > 0.0) {
        return;
    }
    let diameter = 2.0 * radius;
    for _ in 0..iterations.min(crate::effector::Spacing::MAX_ITERATIONS) {
        let Scratch { cells, moves } = &mut *scratch;
        build(cells, points, diameter);
        moves.clear();
        moves.resize(points.len(), Vec3::ZERO);
        let mut moved = false;
        for (i, &p) in points.iter().enumerate() {
            let wi = weights.get(i).copied().unwrap_or(0.0).clamp(0.0, 1.0);
            if wi == 0.0 {
                continue;
            }
            near(cells, p, diameter, |j| {
                if j == i {
                    return;
                }
                let away = p - points[j];
                let distance = away.length();
                if distance >= diameter {
                    return;
                }
                let direction = if distance > 1e-6 {
                    away / distance
                } else {
                    // The same spot: a direction from the pair's numbers.
                    let (a, b) = (i.min(j) as f32, i.max(j) as f32);
                    let d = Vec3::new((a * 12.9898 + b * 78.233).sin(), 1.0, (a * 39.346 + b * 11.135).cos())
                        .normalize_or(Vec3::X);
                    if i < j { d } else { -d }
                };
                moves[i] += direction * (diameter - distance) * 0.5 * wi;
                moved = true;
            });
        }
        if !moved {
            break;
        }
        for (p, m) in points.iter_mut().zip(moves.iter()) {
            *p += *m;
        }
    }
}

/// Scale: each clone's size factor so that it and its nearest neighbour
/// (closer than `2 × radius`) would just touch (1 when none is that close),
/// into `out`.
pub fn shrink(points: &[Vec3], radius: f32, scratch: &mut Scratch, out: &mut Vec<f32>) {
    out.clear();
    out.resize(points.len(), 1.0);
    if !(radius.is_finite() && radius > 0.0) {
        return;
    }
    let diameter = 2.0 * radius;
    build(&mut scratch.cells, points, diameter);
    for (i, &p) in points.iter().enumerate() {
        let mut nearest = diameter;
        near(&scratch.cells, p, diameter, |j| {
            if j != i {
                nearest = nearest.min((p - points[j]).length());
            }
        });
        out[i] = nearest / diameter;
    }
}

/// Hide: in number order, a clone that `may` hide (its amount passes 50 %)
/// is hidden when a clone before it that is still shown lies closer than
/// `2 × radius`; `shown` is updated.
pub fn thin_out(points: &[Vec3], radius: f32, may: impl Fn(usize) -> bool, scratch: &mut Scratch, shown: &mut [bool]) {
    if !(radius.is_finite() && radius > 0.0) {
        return;
    }
    let diameter = 2.0 * radius;
    build(&mut scratch.cells, points, diameter);
    for (i, &p) in points.iter().enumerate() {
        if !shown.get(i).copied().unwrap_or(false) || !may(i) {
            continue;
        }
        let mut crowded = false;
        near(&scratch.cells, p, diameter, |j| {
            crowded |= j < i && shown[j] && (p - points[j]).length() < diameter;
        });
        if crowded {
            shown[i] = false;
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// A repeatable scatter of `n` points in a box `size` wide.
    fn scatter(n: usize, size: f32) -> Vec<Vec3> {
        (0..n)
            .map(|i| {
                let h = |k: u32| {
                    ((i as f32 * 12.9898 + k as f32 * 78.233).sin() * 43_758.547)
                        .fract()
                        .abs()
                };
                Vec3::new(h(1), h(2), h(3)) * size
            })
            .collect()
    }

    fn closest(points: &[Vec3]) -> f32 {
        let mut best = f32::MAX;
        for (i, a) in points.iter().enumerate() {
            for b in &points[i + 1..] {
                best = best.min((*a - *b).length());
            }
        }
        best
    }

    #[test]
    fn pushing_spreads_a_scatter_and_repeats_exactly() {
        let start = scatter(200, 300.0);
        assert!(closest(&start) < 20.0);
        let weights = vec![1.0; start.len()];
        let mut scratch = Scratch::default();
        let mut pushed = start.clone();
        push(&mut pushed, &weights, 10.0, 100, &mut scratch);
        assert!(closest(&pushed) > 19.0, "closest {}", closest(&pushed));
        let mut again = start.clone();
        push(&mut again, &weights, 10.0, 100, &mut scratch);
        assert_eq!(pushed, again, "the same input, the same result");
        // Weight 0: nothing moves.
        let mut still = start.clone();
        push(&mut still, &vec![0.0; start.len()], 10.0, 10, &mut scratch);
        assert_eq!(still, start);
        // Two on one spot part.
        let mut twins = vec![Vec3::ZERO, Vec3::ZERO];
        push(&mut twins, &[1.0, 1.0], 5.0, 1, &mut scratch);
        assert!(((twins[0] - twins[1]).length() - 10.0).abs() < 1e-3, "{twins:?}");
    }

    #[test]
    fn scaling_and_hiding_look_at_the_nearest_neighbours() {
        let points = [Vec3::ZERO, Vec3::X * 10.0, Vec3::X * 100.0];
        let mut scratch = Scratch::default();
        let mut factors = Vec::new();
        shrink(&points, 10.0, &mut scratch, &mut factors);
        assert_eq!(factors, [0.5, 0.5, 1.0]);
        let mut shown = [true; 3];
        thin_out(&points, 10.0, |_| true, &mut scratch, &mut shown);
        assert_eq!(shown, [true, false, true], "the later of the pair");
        let mut kept = [true; 3];
        thin_out(&points, 10.0, |i| i != 1, &mut scratch, &mut kept);
        assert_eq!(kept, [true; 3], "only clones it works on");
    }
}
