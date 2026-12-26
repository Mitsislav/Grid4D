//! Joints and bones on the screen (`docs/reference/object-joint.md`): the
//! shape a bone is drawn with, which joint or bone is under the cursor, and
//! where a new joint goes inside a mesh. Joints lie inside meshes, so they
//! are drawn and picked over them, by their distance on the screen.

use glam::{Mat4, Vec2, Vec3};
use grid4d_eval::{Drawable, EvaluatedScene, PickShape};
use grid4d_geom::joints::middle;
use grid4d_scene::{BoneStyle, MeshHandle, NodeId, ObjectKindTag};

use crate::{FilterItem, Ray, ScreenView, ViewFilter};

/// How far along a bone its thickest place is (a share of its length).
const WAIST: f32 = 0.12;

/// A solid bone: from the joint, over the four corners of its waist, to the
/// joint below.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct BoneShape {
    pub from: Vec3,
    pub to: Vec3,
    /// Around the bone, a quarter turn apart.
    pub waist: [Vec3; 4],
}

impl BoneShape {
    /// A bone `thickness` thick whose flat sides follow `side` (the joint's
    /// X axis), so its twist can be seen. `None` between joints in one place.
    #[must_use]
    pub fn new(from: Vec3, to: Vec3, side: Vec3, thickness: f32) -> Option<Self> {
        let along = (to - from).try_normalize()?;
        let across = (side - along * side.dot(along))
            .try_normalize()
            .unwrap_or_else(|| along.any_orthonormal_vector());
        let other = along.cross(across);
        let centre = from.lerp(to, WAIST);
        let half = thickness * 0.5;
        Some(Self {
            from,
            to,
            waist: [across, other, -across, -other].map(|d| centre + d * half),
        })
    }

    /// Its eight sides, wound counter-clockwise seen from outside.
    #[must_use]
    pub fn sides(&self) -> [[Vec3; 3]; 8] {
        std::array::from_fn(|i| {
            let (a, b) = (self.waist[i % 4], self.waist[(i + 1) % 4]);
            if i < 4 { [self.from, b, a] } else { [self.to, a, b] }
        })
    }
}

/// What of a skeleton is under the cursor.
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum JointHit {
    Joint(NodeId),
    /// The bone from `joint` to `below`, met at `share` of its length.
    Bone {
        joint: NodeId,
        below: NodeId,
        share: f32,
        /// How far from its middle line the cursor is, on the screen.
        distance: f32,
    },
}

impl JointHit {
    /// The joint a click there selects.
    #[must_use]
    pub const fn joint(self) -> NodeId {
        match self {
            Self::Joint(joint) | Self::Bone { joint, .. } => joint,
        }
    }
}

/// The joint nearest `pointer` (in `view`'s screen coordinates) within
/// `radius`, else the bone there: within `radius` of its middle line, or
/// anywhere on a solid one. `None` when `shown` hides joints.
/// Allocation-free.
#[must_use]
pub fn pick_joint(
    scene: &EvaluatedScene,
    view: &ScreenView,
    pointer: Vec2,
    radius: f32,
    shown: ViewFilter,
) -> Option<JointHit> {
    if !shown.shows(FilterItem::Joint) {
        return None;
    }
    let screen = |p: Vec3| {
        let clip = view.view_proj * p.extend(1.0);
        (clip.w > 1e-6 && clip.z >= 0.0).then(|| view.to_screen(clip))
    };
    let joints = scene.joints();
    let near = |place: Vec3| screen(place).map(|p| p.distance(pointer)).filter(|&d| d <= radius);
    let nearest = joints
        .iter()
        .filter_map(|j| Some((near(j.place)?, j.id)))
        .min_by(|a, b| a.0.total_cmp(&b.0));
    if let Some((_, joint)) = nearest {
        return Some(JointHit::Joint(joint));
    }
    let mut best: Option<(f32, JointHit)> = None;
    for below in joints {
        let Some(joint) = below.above.and_then(|i| joints.get(i)) else {
            continue;
        };
        let bone = joint.settings;
        if bone.bone == BoneStyle::None {
            continue;
        }
        let (Some(a), Some(b)) = (screen(joint.place), screen(below.place)) else {
            continue;
        };
        let ab = b - a;
        if ab.length_squared() <= f32::EPSILON {
            continue;
        }
        let distance = pointer.distance(a + ab * ((pointer - a).dot(ab) / ab.length_squared()).clamp(0.0, 1.0));
        let on = distance <= radius
            || (bone.bone == BoneStyle::Filled && {
                let thickness = bone.thickness_of(joint.place.distance(below.place));
                BoneShape::new(joint.place, below.place, joint.side, thickness).is_some_and(|shape| {
                    shape.sides().into_iter().any(|side| {
                        let [Some(a), Some(b), Some(c)] = side.map(screen) else {
                            return false;
                        };
                        inside(pointer, [a, b, c])
                    })
                })
            });
        if on && best.is_none_or(|(d, _)| distance < d) {
            let hit = JointHit::Bone {
                joint: joint.id,
                below: below.id,
                share: share_at(view, pointer, joint.place, below.place),
                distance,
            };
            best = Some((distance, hit));
        }
    }
    best.map(|(_, hit)| hit)
}

/// Whether `p` lies in a triangle, whichever way it is wound.
fn inside(p: Vec2, [a, b, c]: [Vec2; 3]) -> bool {
    let side = |a: Vec2, b: Vec2| (b - a).perp_dot(p - a);
    let (x, y, z) = (side(a, b), side(b, c), side(c, a));
    (x >= 0.0 && y >= 0.0 && z >= 0.0) || (x <= 0.0 && y <= 0.0 && z <= 0.0)
}

/// Where between `a` and `b` (0 – 1) the ray under `pointer` comes nearest.
fn share_at(view: &ScreenView, pointer: Vec2, a: Vec3, b: Vec3) -> f32 {
    let ndc = Vec2::new(
        pointer.x / view.size.x.max(1e-3) * 2.0 - 1.0,
        1.0 - pointer.y / view.size.y.max(1e-3) * 2.0,
    );
    let back = view.view_proj.inverse();
    let (near, far) = (
        back.project_point3(ndc.extend(0.0)),
        back.project_point3(ndc.extend(0.9)),
    );
    grid4d_geom::joints::nearest_share(a, b, near, (far - near).normalize_or_zero())
}

/// Where a joint placed by `ray` goes in the nearest mesh among the types
/// `shown`: half-way through it, or with `surface` where the ray meets it.
/// `None` when it meets none. Cameras, lights and curves are no meshes.
///
/// Reads each primitive's real mesh, not its box, and builds it anew: for
/// clicks, not for every frame.
#[must_use]
pub fn place_in_mesh(scene: &EvaluatedScene, ray: Ray, shown: ViewFilter, surface: bool) -> Option<Vec3> {
    let nodes = scene
        .nodes()
        .iter()
        .filter(|n| shown.shows_object(n.kind))
        .map(|n| (n.world, n.drawable, n.pick));
    let clones = scene
        .instances()
        .iter()
        .filter(|c| shown.shows_object(ObjectKindTag::Cloner) && shown.shows_object(c.kind))
        .map(|c| (c.world, c.drawable, c.pick));
    let mut best: Option<(f32, Solid)> = None;
    for (world, drawable, pick) in nodes.chain(clones) {
        let Some(solid) = drawable.and_then(|d| Solid::new(scene, ray, world, &d, pick)) else {
            continue;
        };
        if let Some((t, _)) = solid.hit(0.0)
            && best.as_ref().is_none_or(|(nearest, _)| t < *nearest)
        {
            best = Some((t, solid));
        }
    }
    let (first, solid) = best?;
    let t = if surface {
        Some(first)
    } else {
        middle(|from| solid.hit(from))
    }?;
    Some(ray.origin + ray.dir * t)
}

/// A shown mesh and the ray in its own space (where the ray's parameter is
/// the same as in the world).
struct Solid {
    mesh: MeshHandle,
    origin: Vec3,
    dir: Vec3,
}

impl Solid {
    fn new(scene: &EvaluatedScene, ray: Ray, world: Mat4, drawable: &Drawable, pick: PickShape) -> Option<Self> {
        if drawable.unlit || drawable.marker {
            return None;
        }
        let (mesh, world) = match pick {
            PickShape::Mesh(id) => (scene.mesh(id)?.clone(), world),
            _ => (
                MeshHandle::new(drawable.key.build()?),
                world * Mat4::from_scale(drawable.scale),
            ),
        };
        if world.determinant().abs() <= f32::EPSILON {
            return None;
        }
        let back = world.inverse();
        Some(Self {
            mesh,
            origin: back.transform_point3(ray.origin),
            dir: back.transform_vector3(ray.dir),
        })
    }

    /// The nearest hit at or after `from`, and whether the ray goes in there.
    fn hit(&self, from: f32) -> Option<(f32, bool)> {
        let hit = self.mesh.raycast(self.origin + self.dir * from, self.dir)?;
        let normal = self.mesh.mesh().face_normal(usize::try_from(hit.face).ok()?);
        Some((from + hit.t, normal.dot(self.dir) < 0.0))
    }
}

#[cfg(test)]
mod tests {
    use grid4d_scene::{Document, Joint, Node, NodeData, ObjectKind, Transform};

    use super::*;
    use crate::OrbitCamera;

    fn joint(doc: &mut Document, above: Option<NodeId>, x: f32, settings: Joint) -> NodeId {
        let mut data = NodeData::new("Joint", ObjectKind::Joint(settings));
        data.transform.position = Vec3::X * x;
        let node = Node::from_data(data);
        match above {
            Some(above) => doc.scene.insert_child(above, node).unwrap(),
            None => doc.scene.insert(node),
        }
    }

    /// Looking along −Z at the origin; one unit is a point there.
    fn view() -> (OrbitCamera, ScreenView) {
        let mut camera =
            OrbitCamera::from_world(&Mat4::from_translation(Vec3::Z * 1000.0), 60.0_f32.to_radians(), 1000.0);
        camera.fov_y = 2.0 * 0.4_f32.atan(); // 800 cm high at the origin
        let view = ScreenView::new(&camera, Vec2::new(800.0, 800.0));
        (camera, view)
    }

    fn evaluated(doc: &Document) -> EvaluatedScene {
        let mut eval = EvaluatedScene::new();
        eval.update(&doc.scene);
        eval
    }

    #[test]
    fn joints_win_over_bones_and_bones_say_where_they_were_met() {
        let mut doc = Document::new("skeleton");
        let hip = joint(&mut doc, None, -100.0, Joint::default());
        let knee = joint(&mut doc, Some(hip), 200.0, Joint::default());
        let foot = joint(
            &mut doc,
            Some(knee),
            100.0,
            Joint {
                bone: BoneStyle::None,
                ..Joint::default()
            },
        );
        let toes = joint(&mut doc, Some(foot), 100.0, Joint::default());
        let eval = evaluated(&doc);
        let (_, view) = view();
        let at = |x: f32, y: f32| pick_joint(&eval, &view, Vec2::new(400.0 + x, 400.0 - y), 6.0, ViewFilter::ALL);
        assert_eq!(at(-98.0, 2.0), Some(JointHit::Joint(hip)));
        assert_eq!(at(99.0, 0.0), Some(JointHit::Joint(knee)));
        assert_eq!(at(300.0, 0.0), Some(JointHit::Joint(toes)));
        let Some(JointHit::Bone {
            joint, below, share, ..
        }) = at(-50.0, 4.0)
        else {
            panic!("the bone");
        };
        assert_eq!((joint, below), (hip, knee));
        assert!((share - 0.25).abs() < 0.01, "{share}");
        // 20 cm thick at its waist: a solid bone is picked on its whole face.
        assert!(matches!(at(-76.0, 9.0), Some(JointHit::Bone { .. })));
        assert_eq!(at(-76.0, 14.0), None);
        assert_eq!(at(250.0, 0.0), None, "the bone from a joint that draws none");
        let mut hidden = ViewFilter::ALL;
        hidden.set(FilterItem::Joint, false);
        assert_eq!(pick_joint(&eval, &view, Vec2::new(300.0, 400.0), 6.0, hidden), None);
    }

    #[test]
    fn a_bone_is_closed_and_faces_outwards() {
        let shape = BoneShape::new(Vec3::ZERO, Vec3::Z * 50.0, Vec3::X, 5.0).unwrap();
        let centre = Vec3::Z * 10.0;
        for [a, b, c] in shape.sides() {
            let normal = (b - a).cross(c - a);
            assert!(normal.dot((a + b + c) / 3.0 - centre) > 0.0);
        }
        assert!(
            (shape.waist[0] - Vec3::new(2.5, 0.0, 6.0)).length() < 1e-5,
            "along the joint's X"
        );
        assert_eq!(BoneShape::new(Vec3::ONE, Vec3::ONE, Vec3::X, 5.0), None);
        assert!(
            BoneShape::new(Vec3::ZERO, Vec3::X, Vec3::X, 1.0).is_some(),
            "X along the bone"
        );
    }

    #[test]
    fn a_joint_goes_into_the_middle_of_the_nearest_mesh() {
        let mut doc = Document::new("limb");
        let place = |x: f32, z: f32| Transform::from_position(Vec3::new(x, 0.0, z));
        let mut limb = Node::new(
            "Limb",
            ObjectKind::Cylinder {
                radius: 30.0,
                height: 400.0,
                rotation_segments: 64,
                height_segments: 1,
            },
        );
        limb.data.transform = place(50.0, 100.0);
        let limb = doc.scene.insert(limb);
        let mut wall = Node::new(
            "Wall",
            ObjectKind::Cube {
                size: Vec3::splat(500.0),
                segments: [1; 3],
            },
        );
        wall.data.transform = place(0.0, -600.0);
        doc.scene.insert(wall);
        let ray = |x: f32| Ray {
            origin: Vec3::new(x, 5.0, 1000.0),
            dir: Vec3::NEG_Z,
        };
        let eval = evaluated(&doc);
        let at = |x: f32, surface: bool| place_in_mesh(&eval, ray(x), ViewFilter::ALL, surface);
        let middle = at(60.0, false).unwrap();
        assert!(middle.abs_diff_eq(Vec3::new(60.0, 5.0, 100.0), 0.1), "{middle}");
        let skin = at(50.0, true).unwrap();
        assert!((skin.z - 130.0).abs() < 0.1, "{skin}");
        // Beside the limb: the wall behind it.
        assert!((at(-200.0, false).unwrap().z + 600.0).abs() < 0.1);
        assert_eq!(at(700.0, false), None);
        // A hidden mesh is not hit; a filtered one neither.
        doc.scene.get_mut(limb).unwrap().data.visible_in_editor = false;
        let eval = evaluated(&doc);
        let behind = place_in_mesh(&eval, ray(60.0), ViewFilter::ALL, false).unwrap();
        assert!((behind.z + 600.0).abs() < 0.1);
        let only = ViewFilter::only(FilterItem::Joint);
        assert_eq!(place_in_mesh(&eval, ray(60.0), only, false), None);
    }

    #[test]
    fn a_stretched_polygon_object_and_a_clone_have_middles_too() {
        let mut doc = Document::new("limb");
        let mesh = grid4d_geom::primitives::cube(Vec3::splat(10.0), [1; 3]);
        let mut node = Node::new("Box", ObjectKind::polygon(MeshHandle::new(mesh)));
        node.data.transform.scale = Vec3::new(-4.0, 4.0, 8.0); // a mirrored one
        node.data.transform.position = Vec3::Z * 25.0;
        doc.scene.insert(node);
        let ray = Ray {
            origin: Vec3::new(3.0, 1.0, 500.0),
            dir: Vec3::NEG_Z,
        };
        let middle = place_in_mesh(&evaluated(&doc), ray, ViewFilter::ALL, false).unwrap();
        assert!(middle.abs_diff_eq(Vec3::new(3.0, 1.0, 25.0), 0.05), "{middle}");

        let mut doc = Document::new("clones");
        let cloner = doc
            .scene
            .insert(Node::new("Cloner", ObjectKindTag::Cloner.default_kind()));
        doc.scene
            .insert_child(cloner, Node::new("Cube", ObjectKindTag::Cube.default_kind()))
            .unwrap();
        let eval = evaluated(&doc);
        let clone = eval.instances()[0].world.w_axis.truncate();
        let ray = Ray {
            origin: clone + Vec3::new(5.0, 7.0, 900.0),
            dir: Vec3::NEG_Z,
        };
        let middle = place_in_mesh(&eval, ray, ViewFilter::ALL, false).unwrap();
        assert!((middle.z - clone.z).abs() < 0.05, "{middle}");
    }
}
