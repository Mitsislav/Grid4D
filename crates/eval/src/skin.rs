//! Skins in evaluation (`docs/reference/deformer-skin.md`): where a Weights
//! tag's joints are at the frame, and the table of shares for the points of
//! the mesh that is shown (hard edges split points, sculpt levels add some).

use std::{collections::HashMap, sync::Arc};

use glam::Mat4;
use grid4d_geom::{
    BitSet,
    skin::{Method, Pose, Table},
};
use grid4d_scene::{MeshHandle, MeshId, NodeId, Scene, Weights};

use crate::Poses;

/// A mesh's joints at a frame, with every point's shares. Two are the same
/// when the shares are the same ones and the joints in the same places.
#[derive(Clone, Debug)]
pub(crate) struct Carried {
    pub(crate) table: Arc<Table>,
    pub(crate) pose: Arc<Pose>,
}

impl PartialEq for Carried {
    fn eq(&self, other: &Self) -> bool {
        Arc::ptr_eq(&self.table, &other.table) && self.pose == other.pose
    }
}

/// What skins need from one evaluation to the next, so a skeleton in motion
/// allocates nothing.
#[derive(Debug, Default)]
pub(crate) struct Skins {
    /// Poses; those nothing holds any more are used again.
    poses: Vec<Arc<Pose>>,
    /// Where the joints are at the frame (cleared by every update): several
    /// meshes often share a skeleton.
    places: HashMap<NodeId, Mat4>,
    /// The tables of meshes shown with other points than their own.
    tables: HashMap<NodeId, Shown>,
}

#[derive(Debug)]
struct Shown {
    from: Arc<Table>,
    mesh: MeshId,
    table: Arc<Table>,
    seen: bool,
}

impl Skins {
    /// Before an update: joints may have moved.
    pub(crate) fn begin(&mut self) {
        self.places.clear();
        self.tables.retain(|_, t| std::mem::take(&mut t.seen));
    }

    /// The table of `id`'s shown mesh `mesh`, made from its own table `from`
    /// by `make` when either changed.
    pub(crate) fn shown(
        &mut self,
        id: NodeId,
        from: &Arc<Table>,
        mesh: MeshId,
        make: impl FnOnce(&Table) -> Table,
    ) -> Arc<Table> {
        let entry = self
            .tables
            .entry(id)
            .and_modify(|t| t.seen = true)
            .or_insert_with(|| Shown {
                from: Arc::default(),
                mesh,
                table: Arc::default(),
                seen: true,
            });
        if !Arc::ptr_eq(&entry.from, from) || entry.mesh != mesh {
            entry.table = Arc::new(make(from));
            entry.from = Arc::clone(from);
            entry.mesh = mesh;
        }
        Arc::clone(&entry.table)
    }

    /// The joints of `weights` where `poses` put them, carrying a mesh at
    /// `world`.
    pub(crate) fn pose(
        &mut self,
        scene: &Scene,
        weights: &Weights,
        method: Method,
        (world, poses): (Mat4, &Poses),
    ) -> Arc<Pose> {
        let places = &mut self.places;
        let mut joints = weights.influences().iter().map(|influence| {
            let id = influence.object.filter(|&id| scene.contains(id))?;
            let now = *places.entry(id).or_insert_with(|| poses.world(scene, id));
            Some((now, influence.bind))
        });
        for pose in &mut self.poses {
            if let Some(free) = Arc::get_mut(pose) {
                free.set(method, world, &mut joints);
                return Arc::clone(pose);
            }
        }
        let mut pose = Pose::default();
        pose.set(method, world, &mut joints);
        let pose = Arc::new(pose);
        self.poses.push(Arc::clone(&pose));
        pose
    }
}

/// `table` for `own` with its points split along the `hard` edges (corners).
/// All of them, also those only hidden polygons use.
pub(crate) fn split_table(table: &Table, own: &MeshHandle, hard: &BitSet) -> Table {
    let split = crate::evaluated::shown_surface(own.mesh(), own, &BitSet::new(), hard);
    let mut origins: Vec<u32> = (0..split.point_count())
        .map(|p| u32::try_from(p).unwrap_or(u32::MAX))
        .collect();
    for (&from, &to) in own.mesh().corner_points().iter().zip(split.corner_points()) {
        if let Some(origin) = origins.get_mut(usize::try_from(to).unwrap_or(usize::MAX)) {
            *origin = from;
        }
    }
    table.gathered(&origins)
}

/// `table` for `level` subdivisions of the mesh it belongs to.
pub(crate) fn refined_table(table: &Table, levels: &grid4d_geom::multires::Levels, level: usize) -> Table {
    let mut out = table.clone();
    for below in 0..level {
        let mesh = levels.mesh(below);
        out = out.refined(mesh, &grid4d_geom::Topology::build(mesh));
    }
    out
}

#[cfg(test)]
mod tests {
    #![allow(clippy::unwrap_used, reason = "test code")]

    use glam::{EulerRot, Quat, Vec3};
    use grid4d_geom::primitives;
    use grid4d_scene::{
        Document, Influence, Joint, Node, ObjectKind, Sculpt, Skin, Tag, TagKind, Tags, Transform, Weights,
    };

    use super::*;
    use crate::{EvaluatedScene, MeshKey};

    const EPS: f32 = 2e-3;

    /// A tube along Y bound to two joints (the lower at the origin, the upper
    /// 50 above it, turned): points above 50 to the upper one, those at 50 to
    /// both, all others to the lower one.
    struct Limb {
        doc: Document,
        mesh: NodeId,
        joints: [NodeId; 2],
        skin: NodeId,
    }

    fn placed(name: &str, kind: ObjectKind, position: Vec3, rotation: Vec3) -> Node {
        let mut node = Node::new(name, kind);
        node.data.transform = Transform {
            position,
            rotation,
            ..Transform::default()
        };
        node
    }

    fn upper(y: f32) -> f32 {
        if (y - 50.0).abs() < 1.0 {
            0.5
        } else {
            f32::from(u8::from(y > 50.0))
        }
    }

    impl Limb {
        fn new(method: Method, at: Transform) -> Self {
            let mut doc = Document::new("limb");
            let mut tube = primitives::cylinder(10.0, 100.0, 12, 4);
            tube.points_mut().iter_mut().for_each(|p| p.y += 50.0);
            let handle = MeshHandle::new(tube);
            let mut node = Node::new("Arm", ObjectKind::polygon(handle.clone()));
            node.data.transform = at;
            let mesh = doc.scene.insert(node);
            let bone = || ObjectKind::Joint(Joint::default());
            let low = doc
                .scene
                .insert(placed("Upper Arm", bone(), Vec3::ZERO, Vec3::new(0.3, 0.2, 0.1)));
            let turned = Transform {
                rotation: Vec3::new(0.3, 0.2, 0.1),
                ..Transform::default()
            };
            let local = turned.matrix().inverse().transform_point3(Vec3::Y * 50.0);
            let high = doc
                .scene
                .insert_child(low, placed("Forearm", bone(), local, Vec3::new(-0.4, 0.9, 0.0)))
                .unwrap();
            let skin = doc
                .scene
                .insert_child(mesh, Node::new("Skin", ObjectKind::Skin(Skin { method })))
                .unwrap();
            let mut limb = Self {
                doc,
                mesh,
                joints: [low, high],
                skin,
            };
            limb.bind(&handle);
            limb
        }

        fn world(&self, id: NodeId) -> Mat4 {
            self.doc.scene.world_matrix_at(id, 0.0)
        }

        fn bind(&mut self, handle: &MeshHandle) {
            let world = self.world(self.mesh);
            let shares = |high: bool| -> Vec<f32> {
                let height = |p: &Vec3| if high { upper(p.y) } else { 1.0 - upper(p.y) };
                handle.mesh().points().iter().map(height).collect()
            };
            let influences = [false, true].map(|high| Influence {
                object: Some(self.joints[usize::from(high)]),
                bind: self.world(self.joints[usize::from(high)]).inverse() * world,
                weights: shares(high).into(),
                locked: false,
            });
            let data = &mut self.doc.scene.get_mut(self.mesh).unwrap().data;
            data.tags.retain(|t| t.kind() != TagKind::Weights);
            data.tags.push(Tag::Weights(Weights::new(influences.into()).into()));
        }

        fn own(&self) -> MeshHandle {
            match &self.doc.scene.get(self.mesh).unwrap().data.kind {
                ObjectKind::Polygon { mesh, .. } => mesh.clone(),
                _ => panic!("a polygon object"),
            }
        }

        /// The shown points, in the world.
        fn shown(&self) -> Vec<Vec3> {
            let mut eval = EvaluatedScene::new();
            eval.update(&self.doc.scene);
            shown(&eval, self.mesh)
        }

        /// Turns the upper joint by a quarter about the world's Z.
        fn bend(&mut self) -> Mat4 {
            let [low, high] = self.joints;
            let turn = Mat4::from_translation(Vec3::Y * 50.0)
                * Mat4::from_rotation_z(std::f32::consts::FRAC_PI_2)
                * Mat4::from_translation(Vec3::Y * -50.0);
            let local = self.world(low).inverse() * turn * self.world(high);
            self.doc.scene.get_mut(high).unwrap().data.transform = Transform::from_matrix(&local);
            turn
        }
    }

    fn shown(eval: &EvaluatedScene, id: NodeId) -> Vec<Vec3> {
        let node = eval.nodes().iter().find(|n| n.id == id).unwrap();
        let MeshKey::Polygon(mesh) = node.drawable.unwrap().key else {
            panic!("drawn as a mesh");
        };
        let points = eval.mesh(mesh).unwrap().mesh().points();
        points.iter().map(|p| node.world.transform_point3(*p)).collect()
    }

    fn odd_place() -> Transform {
        Transform {
            position: Vec3::new(3000.0, -20.0, 700.0),
            rotation: Vec3::new(1.0, -0.6, 2.0),
            scale: Vec3::new(2.0, 0.5, 3.0),
        }
    }

    fn near(a: &[Vec3], b: &[Vec3], within: f32) {
        assert_eq!(a.len(), b.len());
        for (i, (a, b)) in a.iter().zip(b).enumerate() {
            assert!(a.abs_diff_eq(*b, within), "point {i}: {a} for {b}");
        }
    }

    #[test]
    fn binding_moves_nothing_and_the_joints_then_carry_the_points() {
        for method in Method::ALL {
            for at in [Transform::default(), odd_place()] {
                let mut limb = Limb::new(method, at);
                let world = limb.world(limb.mesh);
                let own: Vec<Vec3> = limb
                    .own()
                    .mesh()
                    .points()
                    .iter()
                    .map(|p| world.transform_point3(*p))
                    .collect();
                near(&limb.shown(), &own, EPS);
                let turn = limb.bend();
                let bent = limb.shown();
                for ((p, own), rest) in bent.iter().zip(&own).zip(limb.own().mesh().points()) {
                    let want = match upper(rest.y) {
                        0.0 => *own,
                        1.0 => turn.transform_point3(*own),
                        _ => continue,
                    };
                    assert!(p.abs_diff_eq(want, EPS), "{method:?}: {p} for {want}");
                }
            }
        }
    }

    #[test]
    fn the_place_depends_on_the_joints_alone_and_nothing_moves_twice() {
        let mut limb = Limb::new(Method::Linear, Transform::default());
        limb.bend();
        let bent = limb.shown();
        // The mesh object alone: its surface stays with the skeleton.
        limb.doc.scene.get_mut(limb.mesh).unwrap().data.transform = odd_place();
        near(&limb.shown(), &bent, 0.02);
        // Below the lower joint, and that one moved: once, not twice.
        limb.doc.scene.reparent(limb.mesh, Some(limb.joints[0]), true).unwrap();
        let before = limb.world(limb.joints[0]);
        let data = &mut limb.doc.scene.get_mut(limb.joints[0]).unwrap().data;
        data.transform.position += Vec3::new(10.0, 20.0, 30.0);
        data.transform.rotation.x += 1.0;
        let moved = limb.world(limb.joints[0]) * before.inverse();
        let want: Vec<Vec3> = bent.iter().map(|p| moved.transform_point3(*p)).collect();
        near(&limb.shown(), &want, 0.02);
    }

    #[test]
    fn missing_joints_no_weights_and_a_switched_off_skin_leave_the_mesh_alone() {
        let mut limb = Limb::new(Method::Linear, Transform::default());
        let own = limb.own().mesh().points().to_vec();
        limb.bend();
        let bent = limb.shown();
        // The upper joint deleted: the points it had to itself stay, those it
        // shared go to the other one. Undone, all is as it was.
        let gone = limb.doc.scene.detach(limb.joints[1]).unwrap();
        near(&limb.shown(), &own, EPS);
        limb.doc.scene.attach(limb.joints[1], gone.parent, gone.index).unwrap();
        near(&limb.shown(), &bent, 1e-6);

        limb.doc.scene.get_mut(limb.skin).unwrap().data.enabled = false;
        near(&limb.shown(), &own, 1e-6);
        limb.doc.scene.get_mut(limb.skin).unwrap().data.enabled = true;
        limb.doc.scene.get_mut(limb.mesh).unwrap().data.tags.clear();
        let mut eval = EvaluatedScene::new();
        eval.update(&limb.doc.scene);
        assert!(eval.deformed(limb.mesh).is_none(), "without weights: its own mesh");
        assert_eq!(shown(&eval, limb.mesh), own);
    }

    #[test]
    fn a_moving_skeleton_keeps_the_mesh_s_faces_and_its_memory() {
        let mut limb = Limb::new(Method::Volume, Transform::default());
        let mut eval = EvaluatedScene::new();
        let mut places = std::collections::HashSet::new();
        for step in 0..12 {
            let data = &mut limb.doc.scene.get_mut(limb.joints[1]).unwrap().data;
            data.transform.rotation.y = step as f32 * 0.1;
            eval.update(&limb.doc.scene);
            let mesh = eval.deformed(limb.mesh).unwrap();
            assert_eq!(mesh.rest().map(MeshHandle::id), Some(limb.own().id()));
            assert!(std::ptr::eq(mesh.topology(), limb.own().topology()));
            places.insert(mesh.mesh().points().as_ptr());
        }
        assert_eq!(places.len(), 2, "two meshes take turns");
    }

    #[test]
    fn a_field_limits_the_skin_where_the_points_were() {
        use grid4d_geom::field::{Blend, FieldLayer, LayerSource};
        let mut limb = Limb::new(Method::Linear, odd_place());
        limb.bend();
        let bent = limb.shown();
        let own = limb.own().mesh().points().to_vec();
        // Weight 1 on every second point.
        let weights: Vec<f32> = (0..own.len()).map(|p| (p % 2) as f32).collect();
        let mesh = &mut limb.doc.scene.get_mut(limb.mesh).unwrap().data;
        mesh.tags.push(Tag::VertexMap(grid4d_scene::VertexMap {
            name: "Half".into(),
            source: grid4d_scene::MapSource::Stored(Some(weights.into())),
        }));
        limb.doc.scene.get_mut(limb.skin).unwrap().data.fields = grid4d_scene::FieldList {
            layers: vec![FieldLayer::new(LayerSource::Map("Half".into()), Blend::Normal)],
        };
        let world = limb.world(limb.mesh);
        for (i, p) in limb.shown().iter().enumerate() {
            let want = if i % 2 == 1 {
                bent[i]
            } else {
                world.transform_point3(own[i])
            };
            assert!(p.abs_diff_eq(want, 0.01), "point {i}");
        }
    }

    #[test]
    fn hard_edges_hidden_polygons_and_sculpt_levels_bend_like_the_mesh() {
        let mut limb = Limb::new(Method::Linear, Transform::default());
        let turn = limb.bend();
        let side = |p: Vec3| p.y > 51.0 || p.y < 49.0;
        // What every shown point of `limb` would be, from the unbent one.
        let check = |limb: &Limb, more_than: usize| {
            let mut off = limb.doc.clone();
            off.scene.get_mut(limb.skin).unwrap().data.enabled = false;
            let mut eval = EvaluatedScene::new();
            eval.update(&off.scene);
            let own = shown(&eval, limb.mesh);
            let bent = limb.shown();
            assert!(own.len() > more_than, "{}", own.len());
            assert_eq!(bent.len(), own.len());
            // Levels round the mesh: weights are mixed near the bend.
            let clear = |y: f32| !(24.0..=76.0).contains(&y);
            for (bent, own) in bent.iter().zip(&own).filter(|(_, p)| side(**p) && clear(p.y)) {
                let want = if own.y > 50.0 {
                    turn.transform_point3(*own)
                } else {
                    *own
                };
                assert!(bent.abs_diff_eq(want, EPS), "{bent} for {want}");
            }
        };
        let points = limb.own().mesh().point_count();
        let mesh = &mut limb.doc.scene.get_mut(limb.mesh).unwrap().data;
        if let ObjectKind::Polygon { mesh, components } = &mut mesh.kind {
            let corners = mesh.mesh().corner_count();
            let state = components.make_mut();
            state.hard = (0..corners).collect();
            state.hidden.polygons.insert(3);
        }
        check(&limb, points);

        let mut limb = Limb::new(Method::Linear, Transform::default());
        limb.bend();
        let faces = {
            let own = limb.own();
            own.mesh().point_count() + own.topology().edge_count() + own.mesh().face_count()
        };
        let mesh = &mut limb.doc.scene.get_mut(limb.mesh).unwrap().data;
        mesh.tags
            .push(Tag::Sculpt(Sculpt::zero(points).subdivided(faces).into()));
        check(&limb, points * 3);
    }

    /// Offsets above the Skin bend with it, those below it push the bent shape;
    /// a Smooth below it smooths the bent shape.
    #[test]
    fn deformers_above_the_skin_come_first_and_those_below_it_after() {
        let mut limb = Limb::new(Method::Linear, Transform::default());
        let turn = limb.bend();
        let bent = limb.shown();
        let push = Vec3::X * 7.0;
        let count = limb.own().mesh().point_count();
        let offsets = grid4d_scene::PointOffsets {
            strength: 1.0,
            offsets: vec![push; count].into(),
        };
        let offsets = Node::new("Point Offsets", ObjectKind::PointOffsets(offsets));
        let offsets = limb.doc.scene.insert_child(limb.mesh, offsets).unwrap();
        let after: Vec<Vec3> = bent.iter().map(|p| *p + push).collect();
        near(&limb.shown(), &after, 0.01);
        limb.doc.scene.reparent_at(offsets, Some(limb.mesh), 0, true).unwrap();
        let own = limb.own();
        for ((p, bent), rest) in limb.shown().iter().zip(&bent).zip(own.mesh().points()) {
            let push = match upper(rest.y) {
                0.0 => push,
                1.0 => turn.transform_vector3(push),
                _ => continue,
            };
            assert!(p.abs_diff_eq(*bent + push, 0.01), "{p}, {bent}");
        }
        limb.doc.scene.get_mut(offsets).unwrap().data.enabled = false;

        let smooth = grid4d_geom::deformers::Smooth::default();
        let node = Node::new("Smooth", ObjectKind::Smooth(smooth));
        limb.doc.scene.insert_child(limb.mesh, node).unwrap();
        let mut mesh = own.mesh().clone();
        mesh.points_mut().copy_from_slice(&bent);
        smooth.apply(&mut mesh);
        near(&limb.shown(), mesh.points(), 0.01);
        assert!(mesh.points().iter().zip(&bent).any(|(a, b)| a.distance(*b) > 0.1));
    }

    #[test]
    fn a_subdivision_surface_rounds_the_bent_cage() {
        let mut limb = Limb::new(Method::Linear, Transform::default());
        let surface = limb.doc.scene.insert(Node::new(
            "Subdivision Surface",
            grid4d_scene::ObjectKindTag::SubdivisionSurface.default_kind(),
        ));
        limb.doc.scene.reparent(limb.mesh, Some(surface), true).unwrap();
        limb.bend();
        let mut eval = EvaluatedScene::new();
        eval.update(&limb.doc.scene);
        let points = shown(&eval, surface);
        let low = points.iter().map(|p| p.x).fold(f32::MAX, f32::min);
        let high = points.iter().map(|p| p.y).fold(f32::MIN, f32::max);
        assert!((-51.0..-45.0).contains(&low), "the upper half lies on its side: {low}");
        assert!(high < 65.0, "{high}");
        assert!(limb.doc.scene.get(limb.mesh).unwrap().data.tags.weights().is_some());
    }

    #[test]
    fn twisted_a_quarter_turn_volume_keeps_the_radius_and_linear_loses_some() {
        for (method, share) in [(Method::Volume, 1.0), (Method::Linear, std::f32::consts::FRAC_1_SQRT_2)] {
            let mut limb = Limb::new(method, Transform::default());
            let [low, high] = limb.joints;
            let turn = Mat4::from_quat(Quat::from_euler(EulerRot::YXZ, std::f32::consts::FRAC_PI_2, 0.0, 0.0));
            let local = limb.world(low).inverse() * turn * limb.world(high);
            limb.doc.scene.get_mut(high).unwrap().data.transform = Transform::from_matrix(&local);
            let own = limb.own();
            let mut middle = 0;
            for (p, rest) in limb.shown().iter().zip(own.mesh().points()) {
                let expected = if upper(rest.y) == 0.5 { 10.0 * share } else { 10.0 };
                middle += usize::from(upper(rest.y) == 0.5);
                if rest.x.hypot(rest.z) > 1.0 {
                    assert!((p.x.hypot(p.z) - expected).abs() < 0.01, "{method:?}: {p}");
                }
            }
            assert_eq!(middle, 12);
        }
    }
}
