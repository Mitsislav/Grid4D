//! The arithmetic of skeletons (see `docs/reference/object-joint.md`): turning
//! joints towards the next one, mirroring them, and finding the middle of a
//! limb under the cursor.
//!
//! A joint's **Z axis points along its bone** and its X axis lies across the
//! plane the chain bends in, so that *P* bends a limb and *B* twists it.

use glam::{Mat3, Mat4, Quat, Vec3};

/// Two joints nearer than this are in the same place: there is no bone.
const SAME_PLACE: f32 = 1e-4;
/// The sine of the smallest angle that counts as a bend (one degree).
const BEND: f32 = 0.0175;

/// A joint as [`aligned`] reads it, in world space.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct ChainJoint {
    /// The joint above, by its index in the same list.
    pub parent: Option<usize>,
    pub place: Vec3,
    pub rotation: Quat,
    /// Its rotation stays (it has rotation keys, or was not chosen).
    pub fixed: bool,
}

/// The world rotations of `joints` after turning each towards the first joint
/// below it. Parents come before their children; the places stay.
///
/// X lies across the plane of the next bend down the chain, on the side the
/// joint above has it. A chain without a bend takes the smallest turn from
/// the joint above. An end joint has the rotation of the joint above; a joint
/// with its first child in the same place, and one alone, keep theirs.
#[must_use]
pub fn aligned(joints: &[ChainJoint]) -> Vec<Quat> {
    let mut below: Vec<Option<usize>> = vec![None; joints.len()];
    for (i, joint) in joints.iter().enumerate() {
        if let Some(slot) = joint.parent.filter(|&p| p < i).and_then(|p| below.get_mut(p)) {
            slot.get_or_insert(i);
        }
    }
    let bone = |i: usize| -> Option<Vec3> {
        let to = joints.get((*below.get(i)?)?)?.place - joints.get(i)?.place;
        (to.length() > SAME_PLACE).then(|| to.normalize())
    };
    // From the ends up: the axis each joint's next bend turns about.
    let mut across: Vec<Option<Vec3>> = vec![None; joints.len()];
    for i in (0..joints.len()).rev() {
        let Some(child) = below[i] else { continue };
        let bend = bone(i).zip(bone(child)).map(|(a, b)| a.cross(b));
        across[i] = bend
            .filter(|n| n.length() > BEND)
            .map(Vec3::normalize)
            .or_else(|| across[child]);
    }
    let mut rotations: Vec<Quat> = Vec::with_capacity(joints.len());
    for (i, joint) in joints.iter().enumerate() {
        let above = joint.parent.and_then(|p| rotations.get(p)).copied();
        let rotation = if joint.fixed {
            joint.rotation
        } else {
            match (below[i], bone(i)) {
                (None, _) => above.unwrap_or(joint.rotation),
                (Some(_), None) => joint.rotation,
                (Some(_), Some(bone)) => {
                    let from = above.unwrap_or(joint.rotation);
                    across[i]
                        .map(|x| if x.dot(from * Vec3::X) < -1e-3 { -x } else { x })
                        .and_then(|x| facing(bone, x))
                        .unwrap_or_else(|| (Quat::from_rotation_arc(from * Vec3::Z, bone) * from).normalize())
                }
            }
        };
        rotations.push(rotation);
    }
    rotations
}

/// The rotation whose Z axis points along `z`, its X axis as near to `x` as
/// that allows. `None` when they are parallel or have no length.
#[must_use]
pub fn facing(z: Vec3, x: Vec3) -> Option<Quat> {
    let z = z.try_normalize()?;
    let x = x.try_normalize()?;
    let x = x - z * x.dot(z);
    let x = (x.length_squared() > 1e-8).then(|| x.normalize())?;
    Some(Quat::from_mat3(&Mat3::from_cols(x, z.cross(x), z)).normalize())
}

/// The local rotation that gives a child of an object with the axes `parent`
/// the world rotation `world`: its Z axis exactly, its X axis as near as a
/// stretched parent allows.
#[must_use]
pub fn within(parent: Mat3, world: Quat) -> Quat {
    if parent.determinant().abs() <= f32::EPSILON {
        return world;
    }
    let back = parent.inverse();
    facing(back * (world * Vec3::Z), back * (world * Vec3::X)).unwrap_or(world)
}

/// The mirror that turns `axis` (0 = X, 1 = Y, 2 = Z) over, as seen by the
/// children of an object placed at `parent`: across the parent's own origin
/// and axes, or the world's.
#[must_use]
pub fn mirror(axis: usize, parent: &Mat4, world: bool) -> Mat4 {
    let mut turned = Vec3::ONE;
    if let Some(value) = turned.as_mut().get_mut(axis) {
        *value = -1.0;
    }
    let plain = Mat4::from_scale(turned);
    if world && parent.determinant().abs() > f32::EPSILON {
        parent.inverse() * plain * *parent
    } else {
        plain
    }
}

/// Where the mirror image of a joint placed at `local` stands. Its own X axis
/// is turned over too, so it is a rotation again and the same P bends it the
/// mirrored way.
#[must_use]
pub fn mirrored(mirror: &Mat4, local: &Mat4) -> Mat4 {
    *mirror * *local * Mat4::from_scale(Vec3::new(-1.0, 1.0, 1.0))
}

/// How each number of an object's place turns over: `value × factor + plus`.
/// Animation keys turn over the same way, which keeps their curves' shapes.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct TurnedOver {
    /// X, Y, Z.
    pub position: [(f32, f32); 3],
    /// H, P, B (radians).
    pub rotation: [(f32, f32); 3],
}

impl TurnedOver {
    /// For everything below a mirrored joint: X, H and B change sign.
    pub const BELOW: Self = Self {
        position: [(-1.0, 0.0), (1.0, 0.0), (1.0, 0.0)],
        rotation: [(-1.0, 0.0), (1.0, 0.0), (-1.0, 0.0)],
    };

    /// For the mirrored joint itself. `None` when the mirror lies askew to the
    /// parent's axes: the numbers then mix, and [`mirrored`] has to be asked
    /// for each place.
    #[must_use]
    pub fn across(mirror: &Mat4) -> Option<Self> {
        use std::f32::consts::PI;
        let turn = Mat3::from_mat4(*mirror);
        let plus = mirror.w_axis.truncate();
        let axis = (0..3).find(|&axis| {
            let mut diagonal = Vec3::ONE;
            diagonal[axis] = -1.0;
            turn.abs_diff_eq(Mat3::from_diagonal(diagonal), 1e-4)
        })?;
        let mut position = plus.to_array().map(|p| (1.0, p));
        position[axis].0 = -1.0;
        let rotation = match axis {
            0 => Self::BELOW.rotation,
            1 => [(1.0, 0.0), (-1.0, 0.0), (-1.0, PI)],
            _ => [(-1.0, PI), (1.0, 0.0), (-1.0, 0.0)],
        };
        Some(Self { position, rotation })
    }
}

/// Where along a ray the middle of the first solid it meets lies: half-way
/// between where the ray goes in and where it comes out again. `next(from)`
/// gives the nearest hit at or after `from` and whether the ray goes in
/// there. A surface that is not left again gives the hit itself; so does one
/// first met from behind.
#[must_use]
pub fn middle(mut next: impl FnMut(f32) -> Option<(f32, bool)>) -> Option<f32> {
    /// Surfaces looked at before giving up on finding the far side.
    const MOST: usize = 256;
    let (start, into) = next(0.0)?;
    if !into {
        return Some(start);
    }
    let mut inside = 1_u32;
    let mut at = start;
    let mut left = None;
    for _ in 0..MOST {
        // Past this hit, and past the triangle next to it on a shared edge.
        let Some((t, into)) = next(at + (at * 4e-6).max(1e-4)) else {
            break;
        };
        at = t;
        if into {
            inside += 1;
        } else {
            left = Some(t);
            inside -= 1;
            if inside == 0 {
                break;
            }
        }
    }
    Some(left.map_or(start, |end| f32::midpoint(start, end)))
}

/// The share of the way from `a` to `b` (0 – 1) where the segment comes
/// nearest to the ray from `origin` along `dir`.
#[must_use]
pub fn nearest_share(a: Vec3, b: Vec3, origin: Vec3, dir: Vec3) -> f32 {
    let (ab, from) = (b - a, a - origin);
    let (along, slant, length) = (ab.length_squared(), ab.dot(dir), dir.length_squared());
    let square = along * length - slant * slant;
    if square <= 1e-6 * along * length || along <= f32::EPSILON {
        return 0.5; // parallel: any point is as near as another
    }
    ((slant * from.dot(dir) - length * from.dot(ab)) / square).clamp(0.0, 1.0)
}

#[cfg(test)]
mod tests {
    use std::f32::consts::FRAC_PI_2;

    use glam::EulerRot;

    use super::*;

    fn hpb(h: f32, p: f32, b: f32) -> Quat {
        Quat::from_euler(EulerRot::YXZ, h, p, b)
    }

    /// A single chain through `places`, every joint free and unturned.
    fn chain(places: &[Vec3]) -> Vec<ChainJoint> {
        places
            .iter()
            .enumerate()
            .map(|(i, &place)| ChainJoint {
                parent: i.checked_sub(1),
                place,
                rotation: Quat::IDENTITY,
                fixed: false,
            })
            .collect()
    }

    fn points_along(joints: &[ChainJoint], rotations: &[Quat]) {
        for (i, joint) in joints.iter().enumerate() {
            let Some(parent) = joint.parent else { continue };
            let first = joints.iter().position(|j| j.parent == Some(parent));
            if first == Some(i) {
                let bone = (joint.place - joints[parent].place).normalize();
                let z = rotations[parent] * Vec3::Z;
                assert!(z.abs_diff_eq(bone, 1e-5), "joint {parent}: {z} along {bone}");
            }
        }
    }

    #[test]
    fn a_leg_bends_with_p_alone() {
        // Hip, knee (a little forward), ankle, toes: all in the YZ plane.
        let joints = chain(&[
            Vec3::new(10.0, 90.0, 0.0),
            Vec3::new(10.0, 50.0, 4.0),
            Vec3::new(10.0, 10.0, 0.0),
            Vec3::new(10.0, 2.0, 15.0),
        ]);
        let turned = aligned(&joints);
        points_along(&joints, &turned);
        for pair in turned.windows(2) {
            let (h, p, b) = (pair[0].inverse() * pair[1]).to_euler(EulerRot::YXZ);
            assert!(h.abs() < 1e-4 && b.abs() < 1e-4, "only P: {h} {p} {b}");
        }
        // More P at the knee bends it further the way it already bends.
        let knee = turned[0].inverse() * turned[1];
        let p = knee.to_euler(EulerRot::YXZ).1;
        assert!(p > 0.0, "{p}");
        assert_eq!(turned[3], turned[2], "an end joint is turned like the one above");
    }

    #[test]
    fn a_straight_leg_takes_its_plane_from_the_next_bend() {
        // Straight at the knee, bent at the ankle.
        let joints = chain(&[
            Vec3::new(0.0, 90.0, 0.0),
            Vec3::new(0.0, 50.0, 0.0),
            Vec3::new(0.0, 10.0, 0.0),
            Vec3::new(0.0, 5.0, 15.0),
        ]);
        let turned = aligned(&joints);
        points_along(&joints, &turned);
        for rotation in &turned {
            assert!((*rotation * Vec3::X).x.abs() > 0.9999, "X lies across the leg");
        }
    }

    #[test]
    fn a_straight_chain_turns_as_little_as_it_can() {
        let joints = chain(&[Vec3::ZERO, Vec3::X * 10.0, Vec3::X * 20.0]);
        let turned = aligned(&joints);
        points_along(&joints, &turned);
        assert!((turned[0] * Vec3::Y).abs_diff_eq(Vec3::Y, 1e-5), "Y stays up");
        assert!(turned[1].abs_diff_eq(turned[0], 1e-5));
    }

    #[test]
    fn a_chain_that_bends_both_ways_does_not_flip_over() {
        let joints = chain(&[
            Vec3::ZERO,
            Vec3::new(0.0, 5.0, 10.0),
            Vec3::new(0.0, 0.0, 20.0),
            Vec3::new(0.0, 5.0, 30.0),
            Vec3::new(0.0, 0.0, 40.0),
        ]);
        let turned = aligned(&joints);
        points_along(&joints, &turned);
        for pair in turned.windows(2) {
            assert!((pair[0] * Vec3::X).dot(pair[1] * Vec3::X) > 0.999);
        }
    }

    #[test]
    fn branches_point_to_their_first_child_and_fixed_joints_stay() {
        let mut joints = chain(&[Vec3::ZERO, Vec3::Y * 10.0, Vec3::Y * 20.0]);
        joints.push(ChainJoint {
            parent: Some(0),
            place: Vec3::X * 10.0,
            ..joints[0]
        });
        let kept = hpb(0.3, 0.2, 0.1);
        joints[1].fixed = true;
        joints[1].rotation = kept;
        let turned = aligned(&joints);
        assert!((turned[0] * Vec3::Z).abs_diff_eq(Vec3::Y, 1e-5), "the first child wins");
        assert_eq!(turned[1], kept);
        assert_eq!(turned[2], kept, "an end below it follows it");
        assert_eq!(turned[3], turned[0]);
    }

    #[test]
    fn joints_in_one_place_and_lone_joints_keep_their_rotation() {
        let kept = hpb(1.0, 0.5, -0.4);
        let mut joints = chain(&[Vec3::ONE, Vec3::ONE, Vec3::ONE * 3.0]);
        joints[0].rotation = kept;
        let turned = aligned(&joints);
        assert_eq!(turned[0], kept);
        assert!((turned[1] * Vec3::Z).abs_diff_eq(Vec3::ONE.normalize(), 1e-5));
        assert_eq!(aligned(&joints[..1]), [kept]);
        assert!(aligned(&[]).is_empty());
    }

    #[test]
    fn a_rotation_within_a_stretched_parent_still_points_along_the_bone() {
        let parent = Mat3::from_quat(hpb(0.4, -0.7, 0.2)) * Mat3::from_diagonal(Vec3::new(1.0, 3.0, 0.5));
        let world = facing(Vec3::new(1.0, 2.0, -1.0), Vec3::X).unwrap();
        let z = (parent * (within(parent, world) * Vec3::Z)).normalize();
        assert!(z.abs_diff_eq(world * Vec3::Z, 1e-5), "{z}");
        // An unstretched parent gives the rotation itself back.
        let plain = Mat3::from_quat(hpb(0.4, -0.7, 0.2)) * 2.0;
        let back = hpb(0.4, -0.7, 0.2) * within(plain, world);
        assert!(back.dot(world).abs() > 0.99999);
        assert_eq!(within(Mat3::ZERO, world), world);
    }

    /// The numbers of a place (as the scene's transform keeps them).
    fn matrix(position: Vec3, rotation: [f32; 3]) -> Mat4 {
        Mat4::from_rotation_translation(hpb(rotation[0], rotation[1], rotation[2]), position)
    }

    fn turn(channels: [(f32, f32); 3], values: [f32; 3]) -> [f32; 3] {
        std::array::from_fn(|i| values[i] * channels[i].0 + channels[i].1)
    }

    #[test]
    fn numbers_turn_over_as_the_places_do() {
        let (position, rotation) = (Vec3::new(12.0, 80.0, -3.0), [0.4, -0.9, 0.3]);
        let parent = matrix(Vec3::new(5.0, 6.0, 7.0), [0.0, FRAC_PI_2, 0.0]);
        for axis in 0..3 {
            for world in [false, true] {
                let across = mirror(axis, &parent, world);
                let place = mirrored(&across, &matrix(position, rotation));
                assert!(
                    (place.determinant() - 1.0).abs() < 1e-4,
                    "a rotation, not a mirror image"
                );
                let numbers = TurnedOver::across(&across).unwrap();
                let made = matrix(
                    Vec3::from_array(turn(numbers.position, position.to_array())),
                    turn(numbers.rotation, rotation),
                );
                assert!(made.abs_diff_eq(place, 1e-3), "axis {axis}, world {world}");
                // Mirrored twice, everything is back.
                let twice = mirrored(&across, &place);
                assert!(twice.abs_diff_eq(matrix(position, rotation), 1e-3));
            }
        }
        // Askew to the parent, the numbers mix.
        let askew = matrix(Vec3::ZERO, [0.5, 0.0, 0.0]);
        assert_eq!(TurnedOver::across(&mirror(0, &askew, true)), None);
        assert!(TurnedOver::across(&mirror(0, &askew, false)).is_some());
    }

    #[test]
    fn the_same_bend_gives_the_mirrored_pose() {
        // Shoulder, elbow, hand below a chest that is turned itself.
        let chest = matrix(Vec3::new(0.0, 120.0, 5.0), [0.0, -FRAC_PI_2, 0.0]);
        let shoulder = matrix(Vec3::new(18.0, 2.0, 30.0), [1.2, 0.3, -0.2]);
        let hand = matrix(Vec3::new(1.0, 0.5, 25.0), [0.0; 3]);
        for axis in 0..3 {
            let across = mirror(axis, &chest, false);
            let flip = TurnedOver::BELOW;
            for bend in [0.0, 0.6, 1.9] {
                let elbow = |p| matrix(Vec3::new(0.0, 0.0, 30.0), [0.1, p, 0.05]);
                let other = |p| {
                    matrix(
                        Vec3::from_array(turn(flip.position, [0.0, 0.0, 30.0])),
                        turn(flip.rotation, [0.1, p, 0.05]),
                    )
                };
                let place = shoulder * elbow(bend) * hand;
                let hand = mirrored(&mirror(0, &Mat4::IDENTITY, false), &hand);
                let image = mirrored(&across, &shoulder) * other(bend) * hand;
                let expected = (across * place).w_axis;
                assert!(image.w_axis.abs_diff_eq(expected, 1e-3), "axis {axis}, bend {bend}");
            }
        }
    }

    #[test]
    fn the_middle_lies_between_going_in_and_coming_out() {
        let through = |hits: &'static [(f32, bool)]| middle(move |from| hits.iter().copied().find(|&(t, _)| t >= from));
        assert_eq!(through(&[]), None);
        assert_eq!(through(&[(10.0, true), (14.0, false)]), Some(12.0));
        // Two solids that overlap are one limb; one farther away is not.
        let overlapping = &[
            (10.0, true),
            (12.0, true),
            (14.0, false),
            (18.0, false),
            (50.0, true),
            (60.0, false),
        ];
        assert_eq!(through(overlapping), Some(14.0));
        // An open surface, from either side.
        assert_eq!(through(&[(7.0, true)]), Some(7.0));
        assert_eq!(through(&[(7.0, false), (9.0, true)]), Some(7.0));
        // A solid left open inside: the last way out.
        assert_eq!(through(&[(10.0, true), (12.0, true), (20.0, false)]), Some(15.0));
        // Two triangles met on their shared edge count once.
        assert_eq!(through(&[(10.0, true), (10.000_01, true), (14.0, false)]), Some(12.0));
    }

    #[test]
    fn the_nearest_share_follows_the_ray() {
        let (a, b) = (Vec3::ZERO, Vec3::X * 10.0);
        let share = |x: f32| nearest_share(a, b, Vec3::new(x, 3.0, 50.0), Vec3::NEG_Z);
        assert!((share(2.5) - 0.25).abs() < 1e-5);
        assert_eq!(share(-4.0), 0.0);
        assert_eq!(share(40.0), 1.0);
        assert_eq!(nearest_share(a, b, Vec3::Y, Vec3::X), 0.5, "looking along the bone");
        assert_eq!(nearest_share(a, a, Vec3::Y, Vec3::X), 0.5);
    }
}
