//! Changing the weights of joints by hand
//! (`docs/reference/paint-joint-weights.md`): which joint the Paint tool
//! paints, the locks, and the commands that make a side like the other or drop
//! what is next to nothing.

use std::sync::Arc;

use glam::Vec3;
use grid4d_geom::{
    PolyMesh, ops,
    skin_paint::{Mirror, partners, size_of},
    skin_weights::Options,
};
use grid4d_scene::{Axis, Document, Influence, MeshHandle, NodeId, ObjectKind, Scene, SceneEdit, Tag, Tags, Weights};

use crate::{EditorState, TagRef, Tool, i18n::key};

/// A dialog of the Character menu about weights.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Dialog {
    Mirror,
    ClearSmall,
}

/// Mirror Weights…'s options.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct MirrorWeights {
    /// The axis of the mesh that turns over.
    pub axis: Axis,
    /// The side before the plane stays; else the one behind it.
    pub from_front: bool,
}

/// Clear Small Weights…'s options.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct ClearSmall {
    /// 0 – 0.5.
    pub below: f32,
    pub joints_per_point: usize,
}

/// What the Paint tool does with a Weights tag, and the options of its commands.
#[derive(Clone, Debug)]
pub struct JointPaint {
    /// The joint to paint; not among the mesh's: the first one is.
    pub joint: Option<NodeId>,
    /// Every joint in its colour instead of the chosen one's weights.
    pub show_all: bool,
    pub mirror: MirrorWeights,
    pub clear: ClearSmall,
    /// The dialog that is open.
    pub dialog: Option<Dialog>,
    /// The joints that move the point last clicked with the right button.
    pub(crate) here: Vec<(NodeId, f32)>,
}

impl Default for JointPaint {
    fn default() -> Self {
        Self {
            joint: None,
            show_all: false,
            mirror: MirrorWeights {
                axis: Axis::X,
                from_front: true,
            },
            clear: ClearSmall {
                below: 0.01,
                joints_per_point: Options::MAX_JOINTS_PER_POINT,
            },
            dialog: None,
            here: Vec::new(),
        }
    }
}

/// The joint of `weights` the Paint tool paints: the chosen one, else the
/// first that is there and free.
pub(crate) fn chosen(scene: &Scene, weights: &Weights, joint: Option<NodeId>) -> Option<usize> {
    let there = |i: &Influence| i.object.is_some_and(|id| scene.contains(id));
    let all = weights.influences();
    let named = joint.and_then(|id| all.iter().position(|i| i.object == Some(id) && there(i)));
    named
        .or_else(|| all.iter().position(|i| there(i) && !i.locked))
        .or_else(|| all.iter().position(there))
}

/// The meshes among `objects` whose weights the commands change.
pub(crate) fn bound<'a>(
    scene: &'a Scene,
    objects: &'a [NodeId],
) -> impl Iterator<Item = (NodeId, &'a MeshHandle, &'a Arc<Weights>)> {
    objects.iter().filter_map(|&id| {
        let data = &scene.get(id)?.data;
        let ObjectKind::Polygon { mesh, .. } = &data.kind else {
            return None;
        };
        let weights = data.tags.iter().find_map(|t| match t {
            Tag::Weights(weights) => Some(weights),
            _ => None,
        })?;
        (!scene.is_locked(id)).then_some((id, mesh, weights))
    })
}

/// Takes up the Paint tool for the weights of `node`.
pub(crate) fn paint(doc: &Document, editor: &mut EditorState, node: NodeId) {
    let Some(data) = doc.scene.get(node).map(|n| &n.data) else {
        return;
    };
    let Some(index) = data.tags.iter().position(|t| matches!(t, Tag::Weights(_))) else {
        return;
    };
    if editor.selection.active() != Some(node) {
        editor.selection.set_single(node);
    }
    editor.tag_selection = TagRef::at(node, &data.tags, index);
    editor.paint_kind = crate::PaintKind::Joints;
    editor.tool = Tool::Paint;
    editor.brushes.show_options = true;
}

/// Locks or frees one joint of `node`, or (`others`) all but that one.
pub(crate) fn lock(doc: &mut Document, editor: &mut EditorState, node: NodeId, joint: usize, others: bool) {
    let Some(data) = doc.scene.get(node).map(|n| &n.data) else {
        return;
    };
    let Some(weights) = data.tags.weights() else { return };
    let locked = |i: usize| weights.influences().get(i).is_some_and(|i| i.locked);
    let free = |i: usize| i != joint && !locked(i);
    let any_free = (0..weights.influences().len()).any(free);
    let new = weights.with_locks(|i| match (others, i == joint) {
        (false, true) => !locked(i),
        (false, false) => locked(i),
        // The one clicked is left to be painted.
        (true, true) => false,
        (true, false) => any_free,
    });
    let label = if others {
        key("Lock Other Joints")
    } else {
        key("Lock Joint")
    };
    set(doc, editor, label, vec![(node, new)]);
}

/// Puts new weights in place of those of the objects: one undo step.
fn set(doc: &mut Document, editor: &mut EditorState, label: &'static str, new: Vec<(NodeId, Weights)>) {
    let edits = new.into_iter().filter_map(|(id, weights)| {
        let mut data = doc.scene.get(id)?.data.clone();
        let index = data.tags.iter().position(|t| matches!(t, Tag::Weights(_)))?;
        data.tags[index] = Tag::Weights(weights.into());
        Some(SceneEdit::SetData { id, data })
    });
    let edits: Vec<_> = edits.collect();
    if !edits.is_empty() {
        crate::commands::commit(doc, editor, label, edits, |_, _| {});
    }
}

pub(crate) fn places(weights: &Weights) -> Vec<Option<Vec3>> {
    weights.influences().iter().map(Influence::place).collect()
}

const fn normal(axis: Axis) -> Vec3 {
    match axis {
        Axis::X => Vec3::X,
        Axis::Y => Vec3::Y,
        Axis::Z => Vec3::Z,
    }
}

/// How the joints of a mesh lie about a mirror's plane.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub(crate) struct Sides {
    /// Joints with a partner on the other side.
    pub paired: usize,
    /// On the plane: their own partners.
    pub middle: usize,
    pub alone: usize,
}

pub(crate) fn sides(mesh: &PolyMesh, weights: &Weights, axis: Axis) -> Sides {
    let turn = Vec3::ONE - 2.0 * normal(axis);
    let mut sides = Sides::default();
    let found = partners(&places(weights), |p| p * turn, size_of(mesh.points()));
    for (i, partner) in found.iter().enumerate() {
        match partner.map(|p| usize::try_from(p) == Ok(i)) {
            Some(true) => sides.middle += 1,
            Some(false) => sides.paired += 1,
            None => sides.alone += 1,
        }
    }
    sides
}

pub(crate) fn mirror(doc: &mut Document, editor: &mut EditorState) {
    let settings = editor.joint_paint.mirror;
    let done = bound(&doc.scene, editor.selection.as_slice()).filter_map(|(id, mesh, weights)| {
        let points = mesh.mesh().points();
        let nearest = |place: Vec3| mesh.nearest(place);
        let plane = Mirror {
            origin: Vec3::ZERO,
            normal: normal(settings.axis),
            nearest: &nearest,
        };
        let partners = partners(&places(weights), |p| plane.reflect(p), size_of(points));
        let mut shares = weights.shares(points.len());
        shares
            .mirror(mesh.mesh(), &plane, &partners, settings.from_front)
            .then(|| (id, weights.with_shares(&shares)))
    });
    let done = done.collect();
    set(doc, editor, key("Mirror Weights"), done);
}

pub(crate) fn clear_small(doc: &mut Document, editor: &mut EditorState) {
    let ClearSmall {
        below,
        joints_per_point,
    } = editor.joint_paint.clear;
    let done = bound(&doc.scene, editor.selection.as_slice()).filter_map(|(id, mesh, weights)| {
        let mut shares = weights.shares(mesh.mesh().point_count());
        shares
            .clear_small(below.clamp(0.0, 0.5), joints_per_point.max(1))
            .then(|| (id, weights.with_shares(&shares)))
    });
    let done = done.collect();
    set(doc, editor, key("Clear Small Weights"), done);
}

/// Points a modelling tool copied carry the weights of their originals in
/// `before` (the tags of the mesh of `size` it was made from); mirrored
/// `across` a plane (a point of it, its normal), for the joints on the other
/// side.
pub(crate) fn copied(
    tags: &mut [Tag],
    before: &[Tag],
    rebuilt: &ops::Rebuilt,
    across: Option<(Vec3, Vec3)>,
    size: f32,
) {
    let Some(old) = before.weights() else { return };
    let partners = across.map(|(origin, normal)| {
        let nearest = |_: Vec3| None;
        let normal = normal.normalize_or_zero();
        let plane = Mirror {
            origin,
            normal,
            nearest: &nearest,
        };
        partners(&places(old), |p| plane.reflect(p), size)
    });
    for tag in tags {
        if let Tag::Weights(weights) = tag {
            let mut shares = weights.shares(rebuilt.mesh.point_count());
            if shares.copy(old.table(), &rebuilt.copies, partners.as_deref()) {
                *weights = weights.with_shares(&shares).into();
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use grid4d_geom::sculpt::WeightMode;
    use grid4d_scene::{Node, NodeData, ObjectKindTag};

    use super::*;
    use crate::{
        EditMode, EditorCommand,
        binding::tests::{Bench, all_bound, close},
        editor::{MirrorSettings, ToolPlane},
    };

    /// Arms along X from a chest at the origin, and joints for them: the chest,
    /// the front arm and its end, the one behind and its end. `from`: where the
    /// mesh starts; it ends at 100.
    fn figure(from: f32) -> (Bench, NodeId, Vec<NodeId>) {
        let mut bench = Bench::new();
        let size = Vec3::new(100.0 - from, 20.0, 20.0);
        let mut mesh = grid4d_geom::primitives::cube(size, [10, 2, 2]);
        let middle = Vec3::X * (100.0 + from) * 0.5;
        mesh.points_mut().iter_mut().for_each(|p| *p += middle);
        let body = Node::new("Body", ObjectKind::polygon(MeshHandle::new(mesh)));
        let body = bench.add(body, None);
        let mut joints = bench.joints(&[Vec3::ZERO], None);
        for side in [1.0, -1.0] {
            let arm = [Vec3::X * 40.0 * side, Vec3::X * 60.0 * side];
            joints.extend(bench.joints(&arm, Some(joints[0])));
        }
        bench.bind(&[body, joints[0]]);
        assert_eq!(bench.weights(body).influences().len(), 5);
        bench.editor.selection.set_single(body);
        (bench, body, joints)
    }

    fn mesh_of(data: &NodeData) -> &PolyMesh {
        let ObjectKind::Polygon { mesh, .. } = &data.kind else {
            panic!("not a mesh")
        };
        mesh.mesh()
    }

    /// The weights at every point, by joint.
    fn rows(bench: &Bench, id: NodeId) -> Vec<(Vec3, Vec<f32>)> {
        let influences = bench.weights(id).influences();
        let row = |p: usize| influences.iter().map(|i| *i.weights.get(p).unwrap()).collect();
        let points = mesh_of(bench.data(id)).points().iter();
        points.enumerate().map(|(p, &at)| (at, row(p))).collect()
    }

    fn is_symmetric(bench: &Bench, id: NodeId) -> bool {
        let rows = rows(bench, id);
        rows.iter().all(|(at, row)| {
            let there = *at * Vec3::new(-1.0, 1.0, 1.0);
            let (_, image) = rows.iter().find(|(p, _)| p.distance(there) < 1e-2).unwrap();
            let turned = [0, 3, 4, 1, 2].map(|j: usize| image[j]);
            row.iter().zip(turned).all(|(a, b)| (a - b).abs() < 1e-3)
        })
    }

    fn select(bench: &mut Bench, id: NodeId, chosen: impl Fn(Vec3) -> bool) {
        let data = &mut bench.doc.scene.get_mut(id).unwrap().data;
        let points = mesh_of(data).points().to_vec();
        let ObjectKind::Polygon { components, .. } = &mut data.kind else {
            panic!("not a mesh")
        };
        let chosen = points.iter().enumerate().filter(|(_, p)| chosen(**p));
        components.make_mut().selected.points = chosen.map(|(i, _)| i).collect();
    }

    #[test]
    fn one_side_is_made_like_the_other_in_one_step() {
        let (mut bench, body, joints) = figure(-100.0);
        let points = mesh_of(bench.data(body)).point_count();
        // The front arm's end is painted by hand.
        bench.run(EditorCommand::PaintWeights(body));
        assert_eq!(
            (bench.editor.tool, bench.editor.paints(&bench.doc)),
            (Tool::Paint, crate::PaintKind::Joints)
        );
        bench.run(EditorCommand::ChooseJoint(joints[2]));
        select(&mut bench, body, |p| p.x > 70.0);
        bench.editor.weight.mode = WeightMode::Replace;
        bench.editor.weight.weight = 0.75;
        let bound = bench.weights(body).clone();
        bench.run(EditorCommand::FillJointWeights);
        assert_eq!(bench.editor.history.undo_label(), Some("Paint Joint Weights"));
        all_bound(bench.weights(body), points);
        for (at, row) in rows(&bench, body) {
            assert!((row[2] - 0.75).abs() < 1e-4 || at.x <= 70.0, "{at}: {row:?}");
        }
        assert!(!is_symmetric(&bench, body));

        let found = sides(mesh_of(bench.data(body)), bench.weights(body), Axis::X);
        assert_eq!((found.paired, found.middle, found.alone), (4, 1, 0));
        let found = sides(mesh_of(bench.data(body)), bench.weights(body), Axis::Y);
        assert_eq!((found.paired, found.middle, found.alone), (0, 5, 0));
        bench.run(EditorCommand::MirrorWeights);
        assert_eq!(bench.editor.history.undo_label(), Some("Mirror Weights"));
        assert!(is_symmetric(&bench, body));
        all_bound(bench.weights(body), points);
        let steps = bench.editor.history.undo_len();
        bench.run(EditorCommand::MirrorWeights);
        assert_eq!(bench.editor.history.undo_len(), steps, "it is already");
        bench.run(EditorCommand::Undo);
        bench.run(EditorCommand::Undo);
        assert_eq!(*bench.weights(body), bound);
        bench.run(EditorCommand::Redo);
        bench.run(EditorCommand::Redo);
        assert!(is_symmetric(&bench, body));
    }

    #[test]
    fn locks_are_steps_that_the_commands_and_new_weights_respect() {
        let (mut bench, body, joints) = figure(-100.0);
        let locks =
            |bench: &Bench| -> Vec<bool> { bench.weights(body).influences().iter().map(|i| i.locked).collect() };
        let lock = |joint: usize, others: bool| EditorCommand::LockJoint {
            node: body,
            joint,
            others,
        };
        bench.run(lock(1, false));
        assert_eq!(locks(&bench), [false, true, false, false, false]);
        assert_eq!(bench.editor.history.undo_label(), Some("Lock Joint"));
        bench.run(lock(1, true));
        assert_eq!(locks(&bench), [true, false, true, true, true]);
        bench.run(lock(1, true));
        assert_eq!(locks(&bench), [false; 5], "again: all free");
        bench.run(EditorCommand::Undo);
        bench.run(EditorCommand::Undo);
        assert_eq!(locks(&bench), [false, true, false, false, false]);

        let before = bench.weights(body).influences()[1].weights.clone();
        bench.editor.paint_kind = crate::PaintKind::Joints;
        bench.editor.weight.weight = 0.4;
        for (joint, changes) in [(joints[1], false), (joints[0], true)] {
            let steps = bench.editor.history.undo_len();
            bench.run(EditorCommand::ChooseJoint(joint));
            bench.run(EditorCommand::FillJointWeights);
            assert_eq!(bench.editor.history.undo_len() > steps, changes);
        }
        bench.editor.joint_paint.clear.joints_per_point = 1;
        bench.run(EditorCommand::ClearSmallWeights);
        assert_eq!(bench.editor.history.undo_label(), Some("Clear Small Weights"));
        bench.run(EditorCommand::MirrorWeights);
        assert!(bench.weights(body).influences()[1].weights == before);
        all_bound(bench.weights(body), before.len());

        // New weights for all of them; the lock stays.
        bench.run(EditorCommand::CalculateWeights(body));
        bench.wait();
        assert_eq!(locks(&bench), [false, true, false, false, false]);
        assert!(bench.weights(body).points_of(3) > 0);
    }

    #[test]
    fn small_weights_go_and_the_others_fill_up() {
        let (mut bench, body, _) = figure(-100.0);
        let most = |bench: &Bench| {
            rows(bench, body)
                .iter()
                .map(|(_, r)| r.iter().filter(|w| **w > 0.0).count())
                .max()
        };
        assert!(most(&bench) > Some(1));
        bench.editor.joint_paint.clear = ClearSmall {
            below: 0.0,
            joints_per_point: 1,
        };
        bench.run(EditorCommand::ClearSmallWeights);
        assert_eq!(most(&bench), Some(1));
        all_bound(bench.weights(body), mesh_of(bench.data(body)).point_count());
        let steps = bench.editor.history.undo_len();
        bench.run(EditorCommand::ClearSmallWeights);
        assert_eq!(bench.editor.history.undo_len(), steps);
        // Nothing to do without a mesh that is bound.
        bench.editor.selection.clear();
        bench.run(EditorCommand::MirrorWeights);
        bench.run(EditorCommand::ClearSmallWeights);
        assert_eq!(bench.editor.history.undo_len(), steps);
    }

    #[test]
    fn the_new_half_of_a_mirrored_figure_follows_the_other_sides_joints() {
        let (mut bench, body, joints) = figure(0.0);
        let half = mesh_of(bench.data(body)).point_count();
        bench.editor.mode = EditMode::Polygons;
        bench.editor.tool = Tool::Mirror;
        bench.editor.modeling_settings.mirror = MirrorSettings {
            plane: ToolPlane::ObjectZy,
            duplicate: true,
            weld: true,
            tolerance: 0.01,
        };
        bench.run(EditorCommand::ApplyMeshTool);
        let points = mesh_of(bench.data(body)).point_count();
        assert!(points > half && points < half * 2, "welded at the plane");
        all_bound(bench.weights(body), points);
        assert!(is_symmetric(&bench, body));
        // Each arm bends its own side.
        let straight = bench.shown(body);
        bench.turn(joints[3], 0.5);
        let bent = bench.shown(body);
        for (a, b) in straight.iter().zip(&bent) {
            assert!(a.x < 35.0 || a.distance(*b) < 0.5, "{a} moved to {b}");
            assert!(a.x > -60.0 || a.distance(*b) > 1.0, "{a} stayed");
        }
        bench.turn(joints[3], -0.5);
        close(&bench.shown(body), &straight, 1e-2);

        // Copies beside it are moved like their originals.
        bench.editor.tool = Tool::Array;
        let array = &mut bench.editor.modeling_settings.array;
        (array.copies, array.offset) = (2, Vec3::Y * 100.0);
        bench.doc.scene.get_mut(body).unwrap().data.kind = {
            let ObjectKind::Polygon { mesh, .. } = &bench.data(body).kind else {
                panic!("not a mesh")
            };
            ObjectKind::polygon(mesh.clone())
        };
        bench.run(EditorCommand::ApplyMeshTool);
        let rows = rows(&bench, body);
        assert!(rows.len() > points);
        for (at, row) in &rows[points..] {
            let below = *at * Vec3::new(1.0, 0.0, 1.0) + Vec3::Y * ((at.y + 10.0).rem_euclid(100.0) - 10.0);
            let (_, own) = rows[..points].iter().find(|(p, _)| p.distance(below) < 1e-2).unwrap();
            assert!(own.iter().zip(row).all(|(a, b)| (a - b).abs() < 1e-5), "{at}");
        }
    }

    #[test]
    fn the_joint_to_paint_is_one_that_is_there() {
        let (mut bench, body, joints) = figure(-100.0);
        let of = |bench: &Bench, joint| chosen(&bench.doc.scene, bench.weights(body), joint);
        assert_eq!(of(&bench, None), Some(0));
        assert_eq!(of(&bench, Some(joints[3])), Some(3));
        assert_eq!(of(&bench, Some(body)), Some(0), "not one of them");
        bench.run(EditorCommand::LockJoint {
            node: body,
            joint: 0,
            others: false,
        });
        assert_eq!(of(&bench, None), Some(1), "the first that is free");
        assert_eq!(of(&bench, Some(joints[0])), Some(0));
        bench.editor.selection.set_single(joints[1]);
        bench.run(EditorCommand::DeleteSelected);
        assert_eq!(of(&bench, Some(joints[1])), Some(3));
        // A mesh without joints has nothing to paint.
        let other = bench.add(Node::new("Cube", ObjectKindTag::Cube.default_kind()), None);
        bench.editor.selection.set_single(other);
        bench.run(EditorCommand::PaintWeights(other));
        assert_ne!(bench.editor.tool, Tool::Paint);
    }
}
