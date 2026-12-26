//! Large symmetric systems of a surface's neighbours (step 22.3): every
//! unknown passes something on to a few others and may be held in place
//! itself. Solved by conjugate gradients, weighed by the same system on ever
//! coarser groups of unknowns (algebraic multigrid with smoothed aggregation;
//! Vaněk, Mandel and Brezina, 1996), so ten times the points take little more
//! than ten times as long.

use crate::{u32_index, us};

/// Rows of (column, value).
#[derive(Debug, Default)]
struct Rows {
    starts: Vec<u32>,
    entries: Vec<(u32, f32)>,
}

impl Rows {
    fn len(&self) -> usize {
        self.starts.len().saturating_sub(1)
    }

    fn row(&self, i: usize) -> &[(u32, f32)] {
        &self.entries[us(self.starts[i])..us(self.starts[i + 1])]
    }

    fn turned(&self, columns: usize) -> Self {
        let mut starts = vec![0u32; columns + 1];
        for &(c, _) in &self.entries {
            starts[us(c) + 1] += 1;
        }
        for i in 0..columns {
            starts[i + 1] += starts[i];
        }
        let mut next = starts.clone();
        let mut entries = vec![(0u32, 0.0f32); self.entries.len()];
        for i in 0..self.len() {
            for &(c, value) in self.row(i) {
                let at = &mut next[us(c)];
                entries[us(*at)] = (u32_index(i), value);
                *at += 1;
            }
        }
        Self { starts, entries }
    }

    /// `self` · `other` (which has `columns` columns).
    fn times(&self, other: &Self, columns: usize) -> Self {
        let mut out = Self {
            starts: Vec::with_capacity(self.starts.len()),
            entries: Vec::with_capacity(self.entries.len()),
        };
        out.starts.push(0);
        let mut sum = vec![0.0f64; columns];
        let mut seen = vec![u32::MAX; columns];
        let mut used: Vec<u32> = Vec::new();
        for i in 0..self.len() {
            used.clear();
            for &(k, a) in self.row(i) {
                for &(c, b) in other.row(us(k)) {
                    if seen[us(c)] != u32_index(i) {
                        seen[us(c)] = u32_index(i);
                        sum[us(c)] = 0.0;
                        used.push(c);
                    }
                    sum[us(c)] += f64::from(a) * f64::from(b);
                }
            }
            used.sort_unstable();
            out.entries.extend(used.iter().map(|&c| (c, sum[us(c)] as f32)));
            out.starts.push(u32_index(out.entries.len()));
        }
        out
    }
}

/// A symmetric matrix: the diagonal apart from the rest.
#[derive(Debug, Default)]
struct Matrix {
    diagonal: Vec<f64>,
    others: Rows,
}

impl Matrix {
    fn len(&self) -> usize {
        self.diagonal.len()
    }

    fn times(&self, x: &[f64], out: &mut [f64]) {
        for (i, out) in out.iter_mut().enumerate() {
            let others: f64 = self.others.row(i).iter().map(|&(j, v)| f64::from(v) * x[us(j)]).sum();
            *out = self.diagonal[i] * x[i] + others;
        }
    }

    /// One unknown after the other set right for `b`, in or against order.
    fn relax(&self, b: &[f64], x: &mut [f64], back: bool) {
        let n = self.len();
        for k in 0..n {
            let i = if back { n - 1 - k } else { k };
            if self.diagonal[i] > 0.0 {
                let others: f64 = self.others.row(i).iter().map(|&(j, v)| f64::from(v) * x[us(j)]).sum();
                x[i] = (b[i] - others) / self.diagonal[i];
            }
        }
    }
}

/// A matrix with the way to and from a coarser one.
#[derive(Debug)]
struct Level {
    matrix: Matrix,
    /// From the coarser unknowns to these, and back.
    fine: Rows,
    coarse: Rows,
}

#[derive(Debug)]
pub(crate) struct System {
    levels: Vec<Level>,
    /// The coarsest matrix.
    last: Matrix,
    /// Its Cholesky factor by rows, when it is small enough.
    factor: Option<Vec<f64>>,
}

/// Coarser until this few unknowns, which are solved at once.
const FEW: usize = 300;
const MOST_LEVELS: usize = 20;
const MOST_ROUNDS: usize = 500;

/// Buffers of one level while solving.
#[derive(Clone, Debug, Default)]
struct Work {
    b: Vec<f64>,
    x: Vec<f64>,
    rest: Vec<f64>,
}

impl System {
    /// `flows` (a, b, how much passes between them: over 0), a ≠ b and each
    /// pair once; `firmness`: how firmly each unknown is held (0 or more).
    pub(crate) fn new(flows: &[(u32, u32, f32)], firmness: &[f64]) -> Self {
        let n = firmness.len();
        let mut starts = vec![0u32; n + 1];
        for &(a, b, _) in flows {
            starts[us(a) + 1] += 1;
            starts[us(b) + 1] += 1;
        }
        for i in 0..n {
            starts[i + 1] += starts[i];
        }
        let mut entries = vec![(0u32, 0.0f32); us(starts[n])];
        let mut next = starts.clone();
        let mut diagonal = firmness.to_vec();
        for &(a, b, flow) in flows {
            for (from, to) in [(a, b), (b, a)] {
                let at = &mut next[us(from)];
                entries[us(*at)] = (to, -flow);
                *at += 1;
                diagonal[us(from)] += f64::from(flow);
            }
        }
        let mut matrix = Matrix {
            diagonal,
            others: Rows { starts, entries },
        };
        let mut levels = Vec::new();
        while matrix.len() > FEW && levels.len() < MOST_LEVELS {
            let weak = 0.08 * 0.5f64.powi(i32::try_from(levels.len()).unwrap_or(i32::MAX));
            match coarsened(matrix, weak) {
                Ok((level, coarser)) => {
                    levels.push(level);
                    matrix = coarser;
                }
                // Nothing left to group: what is here is the coarsest.
                Err(coarsest) => {
                    matrix = coarsest;
                    break;
                }
            }
        }
        let factor = (matrix.len() <= FEW).then(|| cholesky(&matrix)).flatten();
        Self {
            levels,
            last: matrix,
            factor,
        }
    }

    fn matrix(&self) -> &Matrix {
        self.levels.first().map_or(&self.last, |l| &l.matrix)
    }

    /// The solution for `right`, starting from `x`, until the error is
    /// `precision` of the whole. `None` if `go_on` says to stop.
    pub(crate) fn solve(
        &self,
        right: &[f64],
        mut x: Vec<f64>,
        precision: f64,
        go_on: &dyn Fn() -> bool,
    ) -> Option<Vec<f64>> {
        let matrix = self.matrix();
        let n = matrix.len();
        let mut work: Vec<Work> = self
            .levels
            .iter()
            .map(|l| l.matrix.len())
            .chain([self.last.len()])
            .map(|n| Work {
                b: vec![0.0; n],
                x: vec![0.0; n],
                rest: vec![0.0; n],
            })
            .collect();
        let dot = |a: &[f64], b: &[f64]| a.iter().zip(b).map(|(a, b)| a * b).sum::<f64>();
        let mut product = vec![0.0f64; n];
        matrix.times(&x, &mut product);
        let mut rest: Vec<f64> = right.iter().zip(&product).map(|(b, a)| b - a).collect();
        self.weigh(right, &mut work);
        let wanted = dot(right, &work[0].x) * precision * precision;
        self.weigh(&rest, &mut work);
        let mut direction = work[0].x.clone();
        let mut size = dot(&rest, &direction);
        for _ in 0..MOST_ROUNDS {
            if !size.is_finite() || size <= wanted {
                break;
            }
            if !go_on() {
                return None;
            }
            matrix.times(&direction, &mut product);
            let step = size / dot(&direction, &product);
            if !step.is_finite() {
                break;
            }
            for i in 0..n {
                x[i] += step * direction[i];
                rest[i] -= step * product[i];
            }
            self.weigh(&rest, &mut work);
            let next = dot(&rest, &work[0].x);
            let turn = next / size;
            size = next;
            for (d, z) in direction.iter_mut().zip(&work[0].x) {
                *d = z + *d * turn;
            }
        }
        Some(x)
    }

    /// About the solution for `b`, into the first level's `x`: once down to
    /// the coarsest level and back up.
    fn weigh(&self, b: &[f64], work: &mut [Work]) {
        work[0].b.copy_from_slice(b);
        for (i, level) in self.levels.iter().enumerate() {
            let (here, below) = work.split_at_mut(i + 1);
            let (here, below) = (&mut here[i], &mut below[0]);
            here.x.fill(0.0);
            level.matrix.relax(&here.b, &mut here.x, false);
            level.matrix.times(&here.x, &mut here.rest);
            for (rest, b) in here.rest.iter_mut().zip(&here.b) {
                *rest = b - *rest;
            }
            for (c, b) in below.b.iter_mut().enumerate() {
                *b = level
                    .coarse
                    .row(c)
                    .iter()
                    .map(|&(i, v)| f64::from(v) * here.rest[us(i)])
                    .sum();
            }
        }
        if let Some(last) = work.last_mut() {
            last.x.fill(0.0);
            if let Some(factor) = &self.factor {
                substitute(factor, &last.b, &mut last.x);
            } else {
                for back in [false, true] {
                    self.last.relax(&last.b, &mut last.x, back);
                }
            }
        }
        for (i, level) in self.levels.iter().enumerate().rev() {
            let (here, below) = work.split_at_mut(i + 1);
            let (here, below) = (&mut here[i], &below[0]);
            for (i, x) in here.x.iter_mut().enumerate() {
                *x += level
                    .fine
                    .row(i)
                    .iter()
                    .map(|&(c, v)| f64::from(v) * below.x[us(c)])
                    .sum::<f64>();
            }
            level.matrix.relax(&here.b, &mut here.x, true);
        }
    }
}

/// `matrix` with the way to a coarser one, and that one. Neighbours that pass
/// on less than `weak` of what they hold do not group. The matrix back when
/// grouping leaves almost as many unknowns.
fn coarsened(matrix: Matrix, weak: f64) -> Result<(Level, Matrix), Matrix> {
    const ALONE: u32 = u32::MAX;
    const FREE: u32 = u32::MAX - 1;
    let n = matrix.len();
    let strong = |i: usize, (j, v): (u32, f32)| {
        f64::from(v).powi(2) >= weak * weak * matrix.diagonal[i] * matrix.diagonal[us(j)]
    };
    // Each unknown whose neighbours are all free, with them; the others join
    // the group they are tied to most.
    let mut group = vec![FREE; n];
    let mut groups = 0u32;
    for i in 0..n {
        let mut near = matrix.others.row(i).iter().filter(|&&e| strong(i, e)).peekable();
        if near.peek().is_none() {
            group[i] = ALONE; // set right by relaxing alone
        } else if group[i] == FREE && near.all(|&(j, _)| group[us(j)] >= FREE) {
            group[i] = groups;
            for &(j, _) in matrix.others.row(i).iter().filter(|&&e| strong(i, e)) {
                group[us(j)] = groups;
            }
            groups += 1;
        }
    }
    let first = group.clone();
    for (i, own) in group.iter_mut().enumerate() {
        if *own == FREE {
            let near = matrix
                .others
                .row(i)
                .iter()
                .filter(|&&e| strong(i, e) && first[us(e.0)] < FREE);
            if let Some(&(j, _)) = near.max_by(|a, b| a.1.abs().total_cmp(&b.1.abs()).then(b.0.cmp(&a.0))) {
                *own = first[us(j)];
            }
        }
    }
    for i in 0..n {
        if group[i] == FREE {
            group[i] = groups;
            for &(j, _) in matrix.others.row(i).iter().filter(|&&e| strong(i, e)) {
                if group[us(j)] == FREE {
                    group[us(j)] = groups;
                }
            }
            groups += 1;
        }
    }
    let coarse_len = us(groups);
    if coarse_len == 0 || coarse_len * 10 > n * 8 {
        return Err(matrix);
    }
    // From the groups to their members, smoothed by one round of relaxing
    // over the strong neighbours (what is weak counts to the diagonal).
    let mut fine = Rows {
        starts: Vec::with_capacity(n + 1),
        entries: Vec::with_capacity(n * 3),
    };
    fine.starts.push(0);
    let mut row: Vec<(u32, f64)> = Vec::new();
    for i in 0..n {
        row.clear();
        if group[i] != ALONE {
            let mut diagonal = matrix.diagonal[i];
            for &e in matrix.others.row(i) {
                if !strong(i, e) {
                    diagonal += f64::from(e.1);
                }
            }
            let damping = if diagonal > 0.0 { 2.0 / 3.0 / diagonal } else { 0.0 };
            row.push((group[i], 1.0 - damping * diagonal));
            for &e in matrix.others.row(i).iter().filter(|&&e| strong(i, e)) {
                let to = group[us(e.0)];
                if to == ALONE {
                    continue;
                }
                let value = -damping * f64::from(e.1);
                match row.iter_mut().find(|r| r.0 == to) {
                    Some(known) => known.1 += value,
                    None => row.push((to, value)),
                }
            }
        }
        fine.entries.extend(row.iter().map(|&(c, v)| (c, v as f32)));
        fine.starts.push(u32_index(fine.entries.len()));
    }
    let coarse = fine.turned(coarse_len);
    // coarse · matrix · fine, with the diagonal put into the rows and back.
    let mut whole = Rows {
        starts: Vec::with_capacity(n + 1),
        entries: Vec::with_capacity(matrix.others.entries.len() + n),
    };
    whole.starts.push(0);
    for i in 0..n {
        whole.entries.push((u32_index(i), matrix.diagonal[i] as f32));
        whole.entries.extend_from_slice(matrix.others.row(i));
        whole.starts.push(u32_index(whole.entries.len()));
    }
    let product = coarse.times(&whole.times(&fine, coarse_len), coarse_len);
    let mut coarser = Matrix {
        diagonal: vec![0.0; coarse_len],
        others: Rows {
            starts: vec![0],
            entries: Vec::with_capacity(product.entries.len()),
        },
    };
    for i in 0..coarse_len {
        for &(j, v) in product.row(i) {
            if us(j) == i {
                coarser.diagonal[i] = f64::from(v);
            } else if v != 0.0 {
                coarser.others.entries.push((j, v));
            }
        }
        let end = u32_index(coarser.others.entries.len());
        coarser.others.starts.push(end);
    }
    Ok((Level { matrix, fine, coarse }, coarser))
}

/// The lower factor of `matrix`, by rows; `None` if it is not positive (parts
/// that nothing holds are held a little).
fn cholesky(matrix: &Matrix) -> Option<Vec<f64>> {
    let n = matrix.len();
    let mut l = vec![0.0f64; n * n];
    for i in 0..n {
        l[i * n + i] = matrix.diagonal[i] * (1.0 + 1e-9) + 1e-300;
        for &(j, v) in matrix.others.row(i) {
            if us(j) < i {
                l[i * n + us(j)] = f64::from(v);
            }
        }
    }
    for i in 0..n {
        for j in 0..=i {
            let sum: f64 = (0..j).map(|k| l[i * n + k] * l[j * n + k]).sum();
            let rest = l[i * n + j] - sum;
            if i == j {
                if rest <= 0.0 || !rest.is_finite() {
                    return None;
                }
                l[i * n + i] = rest.sqrt();
            } else {
                l[i * n + j] = rest / l[j * n + j];
            }
        }
    }
    Some(l)
}

fn substitute(l: &[f64], b: &[f64], x: &mut [f64]) {
    let n = b.len();
    for i in 0..n {
        let sum: f64 = (0..i).map(|k| l[i * n + k] * x[k]).sum();
        x[i] = (b[i] - sum) / l[i * n + i];
    }
    for i in (0..n).rev() {
        let sum: f64 = (i + 1..n).map(|k| l[k * n + i] * x[k]).sum();
        x[i] = (x[i] - sum) / l[i * n + i];
    }
}

#[cfg(test)]
mod tests {
    #![allow(clippy::unwrap_used, reason = "test code")]

    use super::*;

    /// A sheet of `w` × `h` unknowns with uneven flows, held here and there.
    fn sheet(w: u32, h: u32, firm: f64) -> (Vec<(u32, u32, f32)>, Vec<f64>) {
        let mut flows = Vec::new();
        for y in 0..h {
            for x in 0..w {
                let i = y * w + x;
                let uneven = 0.3 + ((x * 7 + y * 13) % 11) as f32 * 0.2;
                if x + 1 < w {
                    flows.push((i, i + 1, uneven));
                }
                if y + 1 < h {
                    flows.push((i, i + w, 2.0 - uneven * 0.5));
                }
            }
        }
        let firmness = (0..w * h)
            .map(|i| if i % 97 == 5 { firm } else { firm * 1e-3 })
            .collect();
        (flows, firmness)
    }

    #[test]
    fn the_solution_fulfils_the_equations_in_a_few_rounds_whatever_the_size() {
        for (w, h, firm) in [(5, 4, 1.0), (60, 50, 0.1), (200, 150, 1e-3), (300, 2, 1.0)] {
            let (flows, firmness) = sheet(w, h, firm);
            let system = System::new(&flows, &firmness);
            let n = firmness.len();
            let expected: Vec<f64> = (0..n).map(|i| (i as f64 * 0.37).sin()).collect();
            let mut right = vec![0.0; n];
            system.matrix().times(&expected, &mut right);
            let rounds = std::cell::Cell::new(0);
            let going = || {
                rounds.set(rounds.get() + 1);
                true
            };
            let x = system.solve(&right, vec![0.0; n], 1e-9, &going).unwrap();
            let worst = x.iter().zip(&expected).map(|(a, b)| (a - b).abs()).fold(0.0, f64::max);
            assert!(worst < 1e-3, "{w} × {h}: {worst}");
            assert!(rounds.get() < 60, "{w} × {h}: {} rounds", rounds.get());
        }
    }

    #[test]
    fn parts_that_nothing_holds_and_unknowns_alone_do_no_harm() {
        // Two parts, the second without anything to hold it, and one alone.
        let flows = [(0, 1, 1.0), (1, 2, 1.0), (3, 4, 1.0)];
        let system = System::new(&flows, &[1.0, 0.0, 0.0, 0.0, 0.0, 2.0]);
        let x = system
            .solve(&[0.5, 0.0, 0.0, 0.0, 0.0, 1.0], vec![0.0; 6], 1e-9, &|| true)
            .unwrap();
        for (x, expected) in x.iter().zip([0.5, 0.5, 0.5, 0.0, 0.0, 0.5]) {
            assert!((x - expected).abs() < 1e-6, "{x}");
        }
        // Hundreds that pass nothing on: no groups to make.
        let apart = System::new(&[(0, 1, 1.0)], &vec![2.0; 1000]);
        let x = apart.solve(&vec![1.0; 1000], vec![0.0; 1000], 1e-9, &|| true).unwrap();
        assert!(x.iter().all(|x| (x - 0.5).abs() < 1e-6));
        let nothing = System::new(&[], &[]);
        assert_eq!(nothing.solve(&[], Vec::new(), 1e-6, &|| true).unwrap().len(), 0);
        assert!(
            system.solve(&[1.0; 6], vec![0.0; 6], 1e-9, &|| false).is_none(),
            "stopped"
        );
    }
}
