//! A place on a curve and the turn along it, for objects that ride a path
//! (`docs/reference/tag-along-path.md`). Nothing here allocates.

use glam::{Mat3, Quat, Vec3};

use crate::deformers::AxisDirection;

/// Neighbouring pieces of a curve that turn by less than this (its cosine,
/// 45°) are a sampled bend; sharper turns are corners.
const BEND: f32 = std::f32::consts::FRAC_1_SQRT_2;

/// The point at `share` of the curve's length and the direction there.
/// `lengths` is [`curve_lengths`](crate::cloner::curve_lengths)' of `points`.
/// On a `closed` curve `share` goes round, on an open one it stops at the
/// ends. The direction turns evenly along bends and jumps at corners. `None`
/// for a curve of no length.
#[must_use]
pub fn path_point(points: &[Vec3], closed: bool, lengths: &[f32], share: f32) -> Option<(Vec3, Vec3)> {
    let n = points.len();
    let total = *lengths.last()?;
    let edges = lengths.len().checked_sub(1).filter(|&e| e > 0 && e <= n)?;
    if n < 2 || !(total.is_finite() && total > 0.0 && share.is_finite()) {
        return None;
    }
    let share = if closed {
        share.rem_euclid(1.0)
    } else {
        share.clamp(0.0, 1.0)
    };
    let length = share * total;
    let size = |e: usize| lengths[e + 1] - lengths[e];
    // The edge holding `length`; one with a size (repeated points have none).
    let mut edge = lengths
        .partition_point(|&l| l <= length)
        .saturating_sub(1)
        .min(edges - 1);
    while edge > 0 && size(edge) <= 0.0 {
        edge -= 1;
    }
    if size(edge) <= 0.0 {
        return None;
    }
    let fraction = ((length - lengths[edge]) / size(edge)).clamp(0.0, 1.0);
    let along = |e: usize| (points[(e + 1) % n] - points[e]).normalize_or_zero();
    let direction = along(edge);

    // The next edge with a size on either side, round the end if closed.
    let neighbour = |step: isize| {
        let mut at = edge;
        for _ in 1..edges {
            at = match at.checked_add_signed(step) {
                Some(e) if e < edges => e,
                _ if !closed => return None,
                Some(_) => 0,
                None => edges - 1,
            };
            if size(at) > 0.0 {
                return Some(at);
            }
        }
        None
    };
    // The direction at a shared point: the longer piece's more, so that a
    // straight stays straight up to the bend after it.
    let joined = |other: Option<usize>| {
        other
            .map(|e| (along(e), size(e)))
            .filter(|(d, _)| d.dot(direction) >= BEND)
            .map_or(direction, |(d, s)| {
                (direction * size(edge) + d * s).normalize_or(direction)
            })
    };
    let (start, end) = (joined(neighbour(-1)), joined(neighbour(1)));
    let point = points[edge].lerp(points[(edge + 1) % n], fraction);
    Some((point, start.lerp(end, fraction).normalize_or(direction)))
}

/// The turn that points an object's own `axis` along `tangent`, its top (Y,
/// or Z when `axis` is ±Y) leaning towards the world direction `up`. Where
/// the path runs along `up`, another world axis stands in. `None` for a
/// tangent of no length.
#[must_use]
pub fn path_rotation(tangent: Vec3, axis: AxisDirection, up: AxisDirection) -> Option<Quat> {
    let forward = tangent.try_normalize()?;
    let square = |v: Vec3| {
        let flat = v - forward * v.dot(forward);
        (flat.length_squared() > 1e-8).then(|| flat.normalize())
    };
    let top = square(up.vector())
        .or_else(|| square(Vec3::Z))
        .or_else(|| square(Vec3::X))?;
    let own_forward = axis.vector();
    let own_top = match axis {
        AxisDirection::PlusY | AxisDirection::MinusY => Vec3::Z,
        AxisDirection::PlusX | AxisDirection::MinusX | AxisDirection::PlusZ | AxisDirection::MinusZ => Vec3::Y,
    };
    let world = Mat3::from_cols(top.cross(forward), top, forward);
    let own = Mat3::from_cols(own_top.cross(own_forward), own_top, own_forward);
    Some(Quat::from_mat3(&(world * own.transpose())).normalize())
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::cloner::curve_lengths;

    fn at(points: &[Vec3], closed: bool, share: f32) -> Option<(Vec3, Vec3)> {
        let mut lengths = Vec::new();
        curve_lengths(points, closed, &mut lengths);
        path_point(points, closed, &lengths, share)
    }

    fn circle(n: u16) -> Vec<Vec3> {
        (0..n)
            .map(|i| {
                let a = std::f32::consts::TAU * f32::from(i) / f32::from(n);
                Vec3::new(100.0 * a.cos(), 0.0, 100.0 * a.sin())
            })
            .collect()
    }

    #[test]
    fn equal_shares_are_equal_distances_on_uneven_points() {
        // A straight line with points crowded at its start, one doubled.
        let line = [0.0, 1.0, 1.0, 2.0, 5.0, 100.0].map(|x| Vec3::new(x, 0.0, 0.0));
        for i in 0..=10u8 {
            let share = f32::from(i) / 10.0;
            let (point, direction) = at(&line, false, share).unwrap();
            assert!((point.x - share * 100.0).abs() < 1e-3, "{share}: {point}");
            assert!(direction.abs_diff_eq(Vec3::X, 1e-5), "{share}: {direction}");
        }
    }

    #[test]
    fn open_paths_stop_and_closed_ones_go_round() {
        let line = [Vec3::ZERO, Vec3::X * 10.0];
        assert_eq!(at(&line, false, 1.5), at(&line, false, 1.0));
        assert_eq!(at(&line, false, -0.5), at(&line, false, 0.0));
        let ring = circle(36);
        for (outside, inside) in [(1.25, 0.25), (-0.25, 0.75), (3.5, 0.5), (1.0, 0.0)] {
            let (a, b) = (at(&ring, true, outside).unwrap(), at(&ring, true, inside).unwrap());
            assert!(a.0.abs_diff_eq(b.0, 1e-2) && a.1.abs_diff_eq(b.1, 1e-3), "{outside}");
        }
    }

    #[test]
    fn the_direction_turns_evenly_round_a_circle() {
        let ring = circle(36); // 10° a piece
        let mut last = at(&ring, true, 0.0).unwrap().1;
        for i in 1..=720u16 {
            let (point, direction) = at(&ring, true, f32::from(i) / 720.0).unwrap();
            let turned = last.dot(direction).clamp(-1.0, 1.0).acos().to_degrees();
            assert!((turned - 0.5).abs() < 0.1, "step {i}: {turned}°");
            // Square to the radius.
            assert!(point.normalize().dot(direction).abs() < 0.01);
            last = direction;
        }
    }

    #[test]
    fn corners_stay_corners_and_straights_stay_straight() {
        let square = [Vec3::ZERO, Vec3::X * 10.0, Vec3::new(10.0, 0.0, 10.0), Vec3::Z * 10.0];
        assert_eq!(at(&square, true, 0.2499).unwrap().1, Vec3::X);
        assert_eq!(at(&square, true, 0.2501).unwrap().1, Vec3::Z);
        // A long straight before a small bend hardly turns.
        let road = [Vec3::ZERO, Vec3::X * 1000.0, Vec3::new(1001.0, 0.0, 0.2)];
        let (_, middle) = at(&road, false, 0.5).unwrap();
        assert!(middle.angle_between(Vec3::X).to_degrees() < 0.05);
    }

    #[test]
    fn curves_without_length_are_no_path() {
        assert_eq!(at(&[], false, 0.5), None);
        assert_eq!(at(&[Vec3::ONE], true, 0.5), None);
        assert_eq!(at(&[Vec3::ONE; 4], true, 0.5), None);
        assert_eq!(at(&[Vec3::ZERO, Vec3::X], false, f32::NAN), None);
        // Doubled points at both ends still have a direction.
        let doubled = [Vec3::ZERO, Vec3::ZERO, Vec3::X, Vec3::X];
        assert_eq!(at(&doubled, false, 0.0), Some((Vec3::ZERO, Vec3::X)));
        assert_eq!(at(&doubled, false, 1.0), Some((Vec3::X, Vec3::X)));
    }

    #[test]
    fn every_axis_points_along_the_path_with_its_top_up() {
        let tangents = [
            Vec3::X,
            Vec3::NEG_Z,
            Vec3::new(1.0, 2.0, -3.0),
            Vec3::Y,
            Vec3::NEG_Y,
            Vec3::new(1e-5, 1.0, 0.0),
        ];
        for tangent in tangents {
            for axis in AxisDirection::ALL {
                for up in AxisDirection::ALL {
                    let turn = path_rotation(tangent, axis, up).unwrap();
                    assert!(turn.is_normalized() && turn.is_finite());
                    assert!(
                        (turn * axis.vector()).abs_diff_eq(tangent.normalize(), 1e-4),
                        "{tangent} {axis:?} {up:?}"
                    );
                    let vertical = matches!(axis, AxisDirection::PlusY | AxisDirection::MinusY);
                    let top = turn * if vertical { Vec3::Z } else { Vec3::Y };
                    assert!(top.dot(up.vector()) > -1e-4, "never upside down");
                }
            }
        }
        assert_eq!(
            path_rotation(Vec3::ZERO, AxisDirection::PlusZ, AxisDirection::PlusY),
            None
        );
        // Nothing to turn: +Z along Z, Y up.
        let same = path_rotation(Vec3::Z, AxisDirection::PlusZ, AxisDirection::PlusY).unwrap();
        assert!(same.abs_diff_eq(Quat::IDENTITY, 1e-6));
    }
}
