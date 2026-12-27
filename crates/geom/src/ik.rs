//! Bending a chain of joints so that its end reaches a goal (inverse
//! kinematics, see `docs/reference/tag-ik.md`). Two bones have one answer,
//! found with the law of cosines. A longer chain has many: here every bend of
//! the pose it starts from grows or shrinks by the same factor, so the shape
//! an animator gave a tail or a spine stays recognisable. The answer depends
//! on nothing but the arguments, never on an earlier answer.

use std::f32::consts::PI;

use glam::{Mat3, Quat, Vec3};

/// Joints nearer than this are in the same place: there is no bone.
const SAME_PLACE: f32 = 1e-4;
/// The sine of the smallest angle that counts as a bend (one degree).
const BEND: f32 = 0.0175;
/// How near a longer chain's end comes to the goal, as a share of its length.
const NEAR: f32 = 1e-5;

/// A chain in world space.
#[derive(Clone, Copy, Debug)]
pub struct Chain<'a> {
    /// The joints' places before it bends, the first one's to the end's.
    pub places: &'a [Vec3],
    /// The axis a straight chain bends about.
    pub across: Vec3,
    /// Where the end should be.
    pub goal: Vec3,
    /// The side the middle joints bend towards; `None`: as they do now.
    pub pole: Option<Vec3>,
}

/// What [`reach`] works in, kept so that a chain in motion allocates nothing.
#[derive(Debug, Default)]
pub struct Scratch {
    /// The joints with a bone before them (and the first), by number.
    joints: Vec<usize>,
    /// Their bones: length and direction.
    bones: Vec<(f32, Vec3)>,
    /// Each bone's angle to the chain's direction and the axis it is about.
    bends: Vec<(f32, Vec3)>,
    places: Vec<Vec3>,
}

/// Fills `turns` with how each joint turns in the world for the end to come to
/// the goal, or as near as the bones allow: its new rotation is its turn times
/// its old one. The bones keep their lengths and the first joint its place.
/// The end turns with the bone before it. `false` when nothing turns: a chain
/// of no length, or places that are no numbers.
pub fn reach(chain: &Chain<'_>, scratch: &mut Scratch, turns: &mut Vec<Quat>) -> bool {
    turns.clear();
    turns.resize(chain.places.len(), Quat::IDENTITY);
    let Some(&root) = chain.places.first() else {
        return false;
    };
    if !chain.goal.is_finite() || !chain.places.iter().all(|p| p.is_finite()) {
        return false;
    }
    let Scratch {
        joints,
        bones,
        bends,
        places,
    } = scratch;
    joints.clear();
    bones.clear();
    let mut last = root;
    joints.push(0);
    for (i, &place) in chain.places.iter().enumerate().skip(1) {
        let bone = place - last;
        let length = bone.length();
        if length > SAME_PLACE {
            joints.push(i);
            bones.push((length, bone / length));
            last = place;
        }
    }
    let goal = chain.goal - root;
    let pole = chain.pole.filter(|p| p.is_finite()).map(|p| p - root);
    match **bones {
        [] => return false,
        [(_, bone)] => {
            let to = goal.try_normalize().unwrap_or(bone);
            turns.fill(arc(bone, to, any_across(bone, chain.across)));
            return true;
        }
        [upper, lower] => {
            let (first, second) = two_bones(upper, lower, chain.across, goal, pole);
            let middle = joints.get(1).copied().unwrap_or(0);
            for (i, turn) in turns.iter_mut().enumerate() {
                *turn = if i < middle { first } else { second };
            }
            return true;
        }
        _ => {}
    }
    let whole = many_bones(bones, bends, places, chain.across, goal, pole);
    // From the bones' new directions (in `places`) to the joints' turns.
    let mut turn = whole;
    let mut from = 0;
    for (k, (&(_, old), &new)) in bones.iter().zip(places.iter()).enumerate() {
        let now = turn * old;
        turn = (arc(now, new, any_across(now, chain.across)) * turn).normalize();
        let until = joints.get(k + 1).copied().unwrap_or(turns.len());
        if let Some(turns) = turns.get_mut(from..until) {
            turns.fill(turn);
        }
        from = until;
    }
    if let Some(rest) = turns.get_mut(from..) {
        rest.fill(turn);
    }
    true
}

/// The turns of a two-bone chain's upper and lower bone.
fn two_bones(
    (a, upper): (f32, Vec3),
    (b, lower): (f32, Vec3),
    across: Vec3,
    goal: Vec3,
    pole: Option<Vec3>,
) -> (Quat, Quat) {
    let distance = goal.length().clamp((a - b).abs(), a + b);
    // The plane the chain bends in, by its normal.
    let bend = upper.cross(lower);
    let normal = if bend.length() > BEND {
        bend.normalize()
    } else {
        any_across(upper, across)
    };
    // How much the lower bone turns away from the upper one, and the upper one
    // from the line to the goal: the triangle's angles by its half angles,
    // exact for a stretched or folded chain, where an arc cosine is not.
    let root = |v: f32, w: f32| (v.max(0.0) * w.max(0.0)).sqrt();
    let (around, spare) = (a + b + distance, a + b - distance);
    let (past_upper, past_lower) = (distance + b - a, distance + a - b);
    let away = 2.0 * root(around, spare).atan2(root(past_upper, past_lower));
    let lean = if distance > SAME_PLACE {
        2.0 * root(past_upper, spare).atan2(root(around, past_lower))
    } else {
        PI / 2.0
    };
    let bent = Quat::from_axis_angle(normal, away) * upper;
    let straight = Quat::from_axis_angle(normal, lean) * upper;
    let to = goal.try_normalize().unwrap_or(straight);
    let first = turned(straight, normal, to, pole);
    // Along the bend it has, so a full fold does not pick another way round.
    let now = bend.dot(normal).atan2(upper.dot(lower));
    let in_plane = Quat::from_axis_angle(normal, now) * upper;
    let second = Quat::from_axis_angle(normal, away - now) * arc(lower, in_plane, normal);
    debug_assert!((second * lower).abs_diff_eq(bent, 1e-2));
    (first, (first * second).normalize())
}

/// The directions of a longer chain's `bones` when its end reaches `goal`, in
/// `places`; and how the chain turned as a whole.
fn many_bones(
    bones: &[(f32, Vec3)],
    bends: &mut Vec<(f32, Vec3)>,
    places: &mut Vec<Vec3>,
    across: Vec3,
    goal: Vec3,
    pole: Option<Vec3>,
) -> Quat {
    let length: f32 = bones.iter().map(|b| b.0).sum();
    let end = |directions: &[Vec3]| bones.iter().zip(directions).map(|(b, d)| *d * b.0).sum::<Vec3>();
    places.clear();
    places.extend(bones.iter().map(|b| b.1));
    let first = places.first().copied().unwrap_or(Vec3::Z);
    let whole = end(places);
    let along = if whole.length() > length * 1e-3 {
        whole.normalize()
    } else {
        first
    };
    let normal = bent_about(places, along, across);
    bends.clear();
    bends.extend(bones.iter().map(|&(_, direction)| {
        let axis = along.cross(direction);
        let angle = axis.length().atan2(along.dot(direction));
        (angle, axis.try_normalize().unwrap_or(normal))
    }));
    if bends.iter().all(|b| b.0 < BEND) {
        // Straight: an even curve to the side its joints bend to.
        let mut before = 0.0;
        for (bend, bone) in bends.iter_mut().zip(bones) {
            *bend = (((before + bone.0 * 0.5) / length - 0.5) * 0.5, normal);
            before += bone.0;
        }
    }
    let most = bends.iter().map(|b| b.0.abs()).fold(0.0, f32::max);
    // A bone longer than all the others together keeps the end away.
    let longest = bones.iter().map(|b| b.0).fold(0.0, f32::max);
    let distance = goal.length().clamp((2.0 * longest - length).max(0.0), length);
    // The bends `factor` times as strong.
    let shape = |factor: f32, places: &mut Vec<Vec3>| {
        places.clear();
        places.extend(
            bends
                .iter()
                .map(|&(angle, axis)| Quat::from_axis_angle(axis, angle * factor) * along),
        );
    };
    if distance >= length * (1.0 - 1e-6) {
        shape(0.0, places);
    } else {
        // From its own pose outwards or inwards to the first factor that fits.
        shape(1.0, places);
        let own = end(places).length();
        let last = if own < distance { 0.0 } else { (PI / most).max(1.0) };
        let (mut inside, mut outside) = (1.0, last);
        let mut found = false;
        for step in 1..=STEPS {
            let factor = 1.0 + (last - 1.0) * f32::from(step) / f32::from(STEPS);
            shape(factor, places);
            if (end(places).length() < distance) != (own < distance) {
                outside = factor;
                found = true;
                break;
            }
            inside = factor;
        }
        if found {
            for _ in 0..32 {
                let middle = f32::midpoint(inside, outside);
                shape(middle, places);
                if (end(places).length() < distance) == (own < distance) {
                    inside = middle;
                } else {
                    outside = middle;
                }
            }
        }
        if (end(places).length() - distance).abs() > length * NEAR {
            come_nearer(bones, places, distance, along);
        }
    }
    let straight = end(places);
    let straight = if straight.length() > length * 1e-4 {
        straight.normalize()
    } else {
        along
    };
    let normal = square(normal, straight).unwrap_or_else(|| any_across(straight, across));
    let to = goal.try_normalize().unwrap_or(straight);
    let whole = turned(straight, normal, to, pole);
    places.iter_mut().for_each(|d| *d = whole * *d);
    whole
}

/// The axis (square to `along`) that bones with these `directions` bend about:
/// their bends added up; a straight chain's is `across`.
fn bent_about(directions: &[Vec3], along: Vec3, across: Vec3) -> Vec3 {
    let normal = directions.windows(2).map(|pair| pair[0].cross(pair[1])).sum::<Vec3>();
    square(normal, along)
        .filter(|_| normal.length() > BEND)
        .unwrap_or_else(|| any_across(along, across))
}

/// The side of the line between its ends that a chain's middle joints are on,
/// or would bend to: a pole there changes nothing. Square to the line; `None`
/// for a chain of no length.
#[must_use]
pub fn side(places: &[Vec3], across: Vec3) -> Option<Vec3> {
    let mut directions = Vec::with_capacity(places.len());
    let mut last = *places.first()?;
    for &place in places {
        let bone = place - last;
        if bone.length() > SAME_PLACE {
            directions.push(bone.normalize());
            last = place;
        }
    }
    let whole = last - *places.first()?;
    let along = whole.try_normalize().or_else(|| directions.first().copied())?;
    Some(along.cross(bent_about(&directions, along, across)))
}

/// Factors tried on the way from a chain's own bends to none or the most.
const STEPS: u8 = 24;

/// Moves the bones' `directions` until the chain's end is `distance` from its
/// start, for shapes no common factor brings there: from the end back and from
/// the start out, each joint towards where it was (Aristidou and Lasenby's
/// "forward and backward reaching", 2011).
fn come_nearer(bones: &[(f32, Vec3)], directions: &mut [Vec3], distance: f32, along: Vec3) {
    let length: f32 = bones.iter().map(|b| b.0).sum();
    let end = |directions: &[Vec3]| bones.iter().zip(directions).map(|(b, d)| *d * b.0).sum::<Vec3>();
    let goal = end(directions).try_normalize().unwrap_or(along) * distance;
    for _ in 0..64 {
        // Back from the goal: where each bone starts.
        let mut to = goal;
        let mut start = end(directions);
        for ((size, _), direction) in bones.iter().zip(directions.iter_mut()).rev() {
            start -= *direction * *size;
            *direction = (to - start).try_normalize().unwrap_or(*direction);
            to -= *direction * *size;
        }
        // Out from the start, which that moved to `to`.
        let mut at = Vec3::ZERO;
        for ((size, _), direction) in bones.iter().zip(directions.iter_mut()) {
            let next = to + *direction * *size;
            to = next;
            *direction = (next - at).try_normalize().unwrap_or(*direction);
            at += *direction * *size;
        }
        if at.distance(goal) < length * NEAR {
            return;
        }
    }
    fold_once(bones, directions, distance, along);
}

/// Bends the chain at the one joint that has the least to turn for its end to
/// be `distance` from its start, both sides of it kept as they are: exact where
/// reaching back and forth takes too long, close to a chain folded flat.
fn fold_once(bones: &[(f32, Vec3)], directions: &mut [Vec3], distance: f32, along: Vec3) {
    let part =
        |bones: &[(f32, Vec3)], directions: &[Vec3]| bones.iter().zip(directions).map(|(b, d)| *d * b.0).sum::<Vec3>();
    let mut best: Option<(usize, f32, Vec3)> = None;
    for joint in 1..directions.len() {
        let before = part(&bones[..joint], &directions[..joint]);
        let after = part(&bones[joint..], &directions[joint..]);
        let (a, b) = (before.length(), after.length());
        if a.min(b) <= SAME_PLACE || distance < (a - b).abs() || distance > a + b {
            continue;
        }
        let root = |v: f32, w: f32| (v.max(0.0) * w.max(0.0)).sqrt();
        let wanted = 2.0 * root(a + b + distance, a + b - distance).atan2(root(distance + a - b, distance + b - a));
        let axis = before.cross(after);
        let more = wanted - axis.length().atan2(before.dot(after));
        if best.is_none_or(|(_, least, _)| more.abs() < least.abs()) {
            let axis = axis
                .try_normalize()
                .unwrap_or_else(|| any_across(before / a, along.any_orthonormal_vector()));
            best = Some((joint, more, axis));
        }
    }
    if let Some((joint, more, axis)) = best {
        let turn = Quat::from_axis_angle(axis, more);
        directions[joint..].iter_mut().for_each(|d| *d = turn * *d);
    }
}

/// The turn from a chain that runs along `from`, bent about `normal` (square
/// to it), to one along `to`, its middle on the side of `pole` if there is one.
fn turned(from: Vec3, normal: Vec3, to: Vec3, pole: Option<Vec3>) -> Quat {
    let side = pole.and_then(|p| square(p, to).filter(|_| (p - to * p.dot(to)).length() > p.length() * 1e-3));
    match side {
        Some(side) => {
            let frame = |x: Vec3, y: Vec3| Quat::from_mat3(&Mat3::from_cols(x, y, x.cross(y)));
            (frame(to, side.cross(to)) * frame(from, normal).inverse()).normalize()
        }
        None => arc(from, to, normal),
    }
}

/// The shortest turn from `from` to `to` (unit vectors); between opposite ones
/// about `axis`.
fn arc(from: Vec3, to: Vec3, axis: Vec3) -> Quat {
    if from.dot(to) < -0.999_999 {
        Quat::from_axis_angle(axis, PI)
    } else {
        // (glam's own leaves out angles below 0.04°, which add up in a chain.)
        let axis = from.cross(to);
        Quat::from_xyzw(axis.x, axis.y, axis.z, 1.0 + from.dot(to)).normalize()
    }
}

/// `v` made square to the unit vector `along`, of length 1; `None` when they
/// are parallel.
fn square(v: Vec3, along: Vec3) -> Option<Vec3> {
    let v = v.try_normalize()?;
    let flat = v - along * v.dot(along);
    (flat.length() > 1e-4).then(|| flat.normalize())
}

/// `across` made square to `along`, or any vector that is.
fn any_across(along: Vec3, across: Vec3) -> Vec3 {
    square(across, along).unwrap_or_else(|| along.any_orthonormal_vector())
}

#[cfg(test)]
mod tests {
    use super::*;

    /// The places of `chain` after it reached.
    fn reached(chain: &Chain<'_>) -> Vec<Vec3> {
        let mut turns = Vec::new();
        assert!(reach(chain, &mut Scratch::default(), &mut turns));
        assert_eq!(turns.len(), chain.places.len());
        let mut out = vec![chain.places[0]];
        for (pair, turn) in chain.places.windows(2).zip(&turns) {
            assert!(turn.is_normalized(), "{turn}");
            out.push(*out.last().unwrap() + *turn * (pair[1] - pair[0]));
        }
        assert_eq!(
            turns.last(),
            turns.get(turns.len().wrapping_sub(2)),
            "the end turns along"
        );
        out
    }

    fn leg() -> [Vec3; 3] {
        [
            Vec3::new(10.0, 90.0, 0.0),
            Vec3::new(10.0, 50.0, 4.0),
            Vec3::new(10.0, 5.0, 0.0),
        ]
    }

    /// A random number in −1 … 1, the same in every run.
    fn number(seed: &mut u32) -> f32 {
        *seed = seed.wrapping_mul(1_664_525).wrapping_add(1_013_904_223);
        f32::from(u16::try_from(*seed >> 16).unwrap()) / 32_767.5 - 1.0
    }

    #[test]
    fn a_pole_on_its_own_side_changes_nothing() {
        let leg = leg();
        let straight = [Vec3::ZERO, Vec3::Z * 20.0, Vec3::Z * 45.0];
        let tail = [
            Vec3::ZERO,
            Vec3::new(3.0, 10.0, 1.0),
            Vec3::new(9.0, 18.0, 0.0),
            Vec3::new(19.0, 22.0, -3.0),
            Vec3::new(30.0, 21.0, -4.0),
        ];
        for places in [&leg[..], &straight, &tail] {
            let side = side(places, Vec3::X).unwrap();
            assert!(side.is_normalized());
            let last = places[places.len() - 1];
            let chain = Chain {
                places,
                across: Vec3::X,
                goal: last,
                pole: Some(places[0].midpoint(last) + side * 40.0),
            };
            for (now, before) in reached(&chain).iter().zip(places) {
                assert!(now.distance(*before) < 0.02, "{now} was {before}");
            }
        }
        // A leg's knee is in front, and a straight chain bends about X.
        assert!(side(&leg, Vec3::X).unwrap().z > 0.9);
        assert!(side(&straight, Vec3::X).unwrap().abs_diff_eq(Vec3::Y, 1e-6));
        assert_eq!(side(&[Vec3::ONE; 3], Vec3::X), None);
    }

    #[test]
    fn two_bones_reach_the_goal_and_the_knee_points_at_the_pole() {
        let places = leg();
        let mut seed = 7;
        for _ in 0..500 {
            let to = Vec3::new(number(&mut seed), number(&mut seed), number(&mut seed));
            let goal = places[0] + to.normalize() * (20.0 + 30.0 * (number(&mut seed) + 1.0));
            let pole = places[0] + 100.0 * Vec3::new(number(&mut seed), number(&mut seed), number(&mut seed));
            for pole in [None, Some(pole)] {
                let out = reached(&Chain {
                    places: &places,
                    across: Vec3::X,
                    goal,
                    pole,
                });
                assert!(out[2].abs_diff_eq(goal, 0.02), "{} is not {goal}", out[2]);
                let Some(pole) = pole else { continue };
                let line = (goal - places[0]).normalize();
                let side = |p: Vec3| (p - places[0]) - line * (p - places[0]).dot(line);
                let (knee, wanted) = (side(out[1]), side(pole));
                if knee.length() > 1.0 && wanted.length() > 5.0 {
                    let off = knee.angle_between(wanted);
                    assert!(off < 0.01, "the knee is {off} off");
                }
            }
        }
    }

    #[test]
    fn a_goal_out_of_reach_stretches_the_chain_and_one_too_near_folds_it() {
        let places = leg();
        let chain = |goal, places| Chain {
            places,
            across: Vec3::X,
            goal,
            pole: None,
        };
        let far = Vec3::new(10.0, -200.0, 0.0);
        let out = reached(&chain(far, &places));
        let (a, b) = (places[0].distance(places[1]), places[1].distance(places[2]));
        assert!(
            out[2].abs_diff_eq(Vec3::new(10.0, 90.0 - a - b, 0.0), 0.02),
            "{}",
            out[2]
        );
        // The lower bone is longer: the end cannot come to the start.
        let out = reached(&chain(places[0], &places));
        assert!((out[2].distance(places[0]) - (a - b).abs()).abs() < 0.02);
        // Bones of equal length can.
        let even = [Vec3::ZERO, Vec3::Y * -40.0, Vec3::Y * -80.0];
        let out = reached(&chain(Vec3::ZERO, &even));
        assert!(out[2].length() < 0.05, "{}", out[2]);
    }

    #[test]
    fn a_straight_leg_bends_about_its_joints_axis() {
        let places = [Vec3::Y * 80.0, Vec3::Y * 40.0, Vec3::ZERO];
        for across in [Vec3::X, Vec3::NEG_X, Vec3::Z] {
            let out = reached(&Chain {
                places: &places,
                across,
                goal: Vec3::Y * 20.0,
                pole: None,
            });
            assert!(out[2].abs_diff_eq(Vec3::Y * 20.0, 0.02));
            // Down turns towards the knee's side about `across`.
            let side = Vec3::NEG_Y.cross(across);
            let knee = out[1] - Vec3::Y * 50.0;
            assert!(knee.normalize().abs_diff_eq(side, 1e-3), "{across}: {knee}");
        }
    }

    #[test]
    fn the_knee_does_not_jump_as_the_foot_moves() {
        // From folded to stretched and past it, in small steps.
        let places = [Vec3::Y * 80.0, Vec3::new(0.0, 40.0, 0.5), Vec3::ZERO];
        let mut before: Option<Vec<Vec3>> = None;
        for step in 0..=400u16 {
            let goal = Vec3::new(0.0, 60.0 - f32::from(step) * 0.2, 1.0);
            let out = reached(&Chain {
                places: &places,
                across: Vec3::X,
                goal,
                pole: Some(Vec3::new(0.0, 40.0, 100.0)),
            });
            assert!(out[1].z > -1e-2, "the knee stays in front: {}", out[1]);
            if let Some(before) = &before {
                // Near full reach the knee moves fastest: a square root.
                assert!(out[1].distance(before[1]) < 4.5, "step {step}");
            }
            before = Some(out);
        }
    }

    #[test]
    fn longer_chains_reach_and_keep_their_bones() {
        let mut seed = 21;
        for bones in 3..=9usize {
            for _ in 0..120 {
                let mut places = vec![Vec3::new(5.0, 0.0, -3.0)];
                for _ in 0..bones {
                    let bend = Vec3::new(number(&mut seed), 0.0, number(&mut seed)) * 0.6;
                    let length = 12.0 + 8.0 * number(&mut seed);
                    places.push(*places.last().unwrap() + (Vec3::Y + bend).normalize() * length);
                }
                let length: f32 = places.windows(2).map(|p| p[0].distance(p[1])).sum();
                let to = Vec3::new(number(&mut seed), number(&mut seed), number(&mut seed)).normalize();
                let share = 0.525 + 0.47 * number(&mut seed);
                let goal = places[0] + to * length * share;
                let chain = Chain {
                    places: &places,
                    across: Vec3::X,
                    goal,
                    pole: (seed % 2 == 0).then_some(Vec3::splat(200.0)),
                };
                let out = reached(&chain);
                let longest = places.windows(2).map(|p| p[0].distance(p[1])).fold(0.0, f32::max);
                let nearest = (2.0 * longest - length).max(0.0);
                let goal = places[0] + to * (length * share).max(nearest);
                let off = out[bones].distance(goal);
                assert!(
                    off < length * 1e-4,
                    "{bones} bones, {share}: {off} of {length}, nearest {nearest}"
                );
                for (old, new) in places.windows(2).zip(out.windows(2)) {
                    assert!((old[0].distance(old[1]) - new[0].distance(new[1])).abs() < 1e-2);
                }
            }
        }
    }

    #[test]
    fn a_longer_chain_moves_evenly_and_a_straight_one_curls() {
        // A straight tail bends as one arc to the side of its joints.
        let places: Vec<Vec3> = (0..=6u16).map(|i| Vec3::Z * f32::from(i) * 10.0).collect();
        let mut before: Option<Vec<Vec3>> = None;
        for step in 0..=300u16 {
            let goal = Vec3::Z * (62.0 - f32::from(step) * 0.2);
            let out = reached(&Chain {
                places: &places,
                across: Vec3::X,
                goal,
                pole: None,
            });
            let end = goal.length().min(60.0);
            assert!((out[6].length() - end).abs() < 0.02, "step {step}: {}", out[6]);
            assert!(out.iter().all(|p| p.x.abs() < 1e-3), "it stays in its plane");
            if let Some(before) = &before {
                let most = out.iter().zip(before).map(|(a, b)| a.distance(*b)).fold(0.0, f32::max);
                assert!(most < 4.0, "step {step} jumps by {most}");
            }
            before = Some(out);
        }
    }

    #[test]
    fn joints_in_one_place_and_chains_of_no_length_are_no_trouble() {
        // A Null at the knee: it turns with the bone after it.
        let places = [Vec3::Y * 80.0, Vec3::Y * 40.0, Vec3::Y * 40.0, Vec3::ZERO, Vec3::ZERO];
        let goal = Vec3::new(20.0, 20.0, 5.0);
        let chain = Chain {
            places: &places,
            across: Vec3::X,
            goal,
            pole: None,
        };
        let mut turns = Vec::new();
        assert!(reach(&chain, &mut Scratch::default(), &mut turns));
        assert_eq!(turns[1], turns[2]);
        assert_eq!(turns[3], turns[4]);
        let out = reached(&chain);
        assert!(out[4].abs_diff_eq(goal, 0.02));
        for places in [
            &[][..],
            &[Vec3::ONE][..],
            &[Vec3::ONE; 4][..],
            &[Vec3::ONE, Vec3::NAN][..],
        ] {
            let chain = Chain { places, ..chain };
            assert!(!reach(&chain, &mut Scratch::default(), &mut turns), "{places:?}");
            assert!(turns.iter().all(|t| *t == Quat::IDENTITY));
        }
        // One bone points at the goal.
        let out = reached(&Chain {
            places: &[Vec3::ZERO, Vec3::Y * 10.0],
            across: Vec3::X,
            goal: Vec3::Y * -50.0,
            pole: None,
        });
        assert!(out[1].abs_diff_eq(Vec3::Y * -10.0, 1e-3));
    }
}
