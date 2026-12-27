//! Building skeletons (`docs/reference/object-joint.md`): placing joints,
//! turning them towards each other and mirroring them, as document edits
//! shared by the Joint tool and the Character menu. The arithmetic is in
//! `grid4d_geom::joints`.

use std::collections::{HashMap, HashSet};

use glam::{Mat3, Mat4, Quat, Vec3};
use grid4d_eval::{Poses, ik_chain, joint_above};
use grid4d_geom::{
    ik,
    joints::{self, ChainJoint, TurnedOver},
};
use grid4d_scene::{
    Axis, Curve, Document, Key, NodeData, NodeId, ObjectKind, ObjectKindTag, Param, Scene, SceneEdit, SceneError, Tag,
    Tangents, Track, Transform,
};

use crate::keys::Keying;

/// A light green: apart from meshes, splines, lights and deformers.
pub(crate) const JOINT_COLOR: [f32; 3] = [0.25, 0.75, 0.5];

/// The Joint tool's options.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct JointSettings {
    /// A click on a mesh puts the joint half-way through it.
    pub middle: bool,
    /// Joints turn towards the next one while a chain is drawn.
    pub align: bool,
    /// Dragging a joint takes the ones below along.
    pub move_children: bool,
}

impl Default for JointSettings {
    fn default() -> Self {
        Self {
            middle: true,
            align: true,
            move_children: false,
        }
    }
}

/// Character ▸ Mirror Joints…'s options.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct MirrorSettings {
    /// The axis that turns over.
    pub axis: Axis,
    /// Across the world's origin and axes; else the parent's.
    pub world: bool,
    /// Replaced in the copies' names, either way round.
    pub find: String,
    pub replace: String,
}

impl Default for MirrorSettings {
    fn default() -> Self {
        Self {
            axis: Axis::X,
            world: false,
            find: "Left".to_owned(),
            replace: "Right".to_owned(),
        }
    }
}

/// Edits that need each other's results (an object has no id before it is
/// inserted), applied one after the other as one undo step.
#[derive(Default)]
pub(crate) struct Steps {
    inverses: Vec<SceneEdit>,
}

impl Steps {
    /// Applies `edit`; the node it was about. Nothing is left behind when one fails.
    pub fn apply(&mut self, doc: &mut Document, edit: SceneEdit) -> Result<NodeId, SceneError> {
        match doc.apply(edit) {
            Ok(inverse) => {
                let node = inverse.node();
                self.inverses.push(inverse);
                node.ok_or(SceneError::NodeNotFound)
            }
            Err(err) => {
                for inverse in self.inverses.drain(..).rev() {
                    let _ = doc.apply(inverse);
                }
                Err(err)
            }
        }
    }

    /// The inverses, newest first.
    pub fn finish(mut self) -> Vec<SceneEdit> {
        self.inverses.reverse();
        self.inverses
    }
}

/// Objects made or changed by an edit already applied, with its inverses in
/// undo order.
pub(crate) struct Done {
    pub nodes: Vec<NodeId>,
    pub inverses: Vec<SceneEdit>,
}

/// `id` and everything below it, in Object Manager order.
fn subtree(scene: &Scene, id: NodeId) -> Vec<NodeId> {
    let mut found = Vec::new();
    let mut stack = vec![id];
    while let Some(id) = stack.pop() {
        found.push(id);
        stack.extend(scene.children(id).iter().rev());
    }
    found
}

pub(crate) fn is_joint(scene: &Scene, id: NodeId) -> bool {
    scene
        .get(id)
        .is_some_and(|n| matches!(n.data.kind, ObjectKind::Joint(_)))
}

/// The first joint directly below `id` (Nulls passed through) in Object
/// Manager order.
fn joint_below(scene: &Scene, id: NodeId) -> Option<NodeId> {
    let mut stack: Vec<NodeId> = scene.children(id).iter().rev().copied().collect();
    while let Some(id) = stack.pop() {
        match scene.get(id).map(|n| &n.data.kind) {
            Some(ObjectKind::Joint(_)) => return Some(id),
            Some(ObjectKind::Null) => stack.extend(scene.children(id).iter().rev()),
            _ => {}
        }
    }
    None
}

/// Data for a new joint, drawn like the one `above` it.
fn new_joint(scene: &Scene, above: Option<NodeId>) -> NodeData {
    let like = above.and_then(|id| scene.get(id)).map(|n| &n.data);
    let kind = match like.map(|data| &data.kind) {
        Some(&ObjectKind::Joint(joint)) => ObjectKind::Joint(joint),
        _ => ObjectKindTag::Joint.default_kind(),
    };
    let mut data = NodeData::new(scene.unique_name(ObjectKindTag::Joint.label()), kind);
    data.display_color = like.map_or(JOINT_COLOR, |data| data.display_color);
    data
}

/// Puts a new joint at `place` (world), the child of joint `above` or a new
/// root. With `align` the chain down to it is turned to point along its bones.
pub(crate) fn place_joint(
    doc: &mut Document,
    place: Vec3,
    above: Option<NodeId>,
    align: bool,
) -> Result<Done, SceneError> {
    let frame = f64::from(doc.time.frame());
    let above = above.filter(|&id| is_joint(&doc.scene, id));
    let mut data = new_joint(&doc.scene, above);
    let parent = above.map_or(Mat4::IDENTITY, |id| crate::commands::posed(doc).world(&doc.scene, id));
    data.transform.position = local_place(&parent, place);
    let mut steps = Steps::default();
    let index = usize::MAX;
    let id = steps.apply(
        doc,
        SceneEdit::Insert {
            parent: above,
            index,
            data,
        },
    )?;
    // A branch does not turn a joint that points to another one already.
    if let Some(above) = above.filter(|&above| align && joint_below(&doc.scene, above) == Some(id)) {
        let mut chain = chain_of(&doc.scene, above, frame, true);
        chain.push(id);
        turn(doc, &mut steps, &chain, frame)?;
    }
    Ok(Done {
        nodes: vec![id],
        inverses: steps.finish(),
    })
}

/// Puts a new joint at `place` (world) into the bone that ends at joint
/// `below`: it takes that joint's place in the tree, and that joint becomes
/// its child, where it was.
pub(crate) fn insert_joint(doc: &mut Document, below: NodeId, place: Vec3, align: bool) -> Result<Done, SceneError> {
    let frame = f64::from(doc.time.frame());
    let node = doc.scene.get(below).ok_or(SceneError::NodeNotFound)?;
    let (parent, index) = (node.parent(), doc.scene.index_in_parent(below).unwrap_or(usize::MAX));
    let above = joint_above(&doc.scene, below);
    let mut data = new_joint(&doc.scene, above);
    let at = local_place(&crate::commands::posed(doc).parent_world(&doc.scene, below), place);
    data.transform.position = at;
    // The new joint is not turned: the one below only gets nearer to its parent.
    let mut moved = node.data.clone();
    moved.transform.position -= at;
    let nearer = TurnedOver {
        position: (-at).to_array().map(|by| (1.0, by)),
        rotation: [(1.0, 0.0); 3],
    };
    turn_tracks_over(&mut moved.tracks, &nearer);
    let mut steps = Steps::default();
    let id = steps.apply(doc, SceneEdit::Insert { parent, index, data })?;
    let transform = moved.transform;
    steps.apply(
        doc,
        SceneEdit::Move {
            id: below,
            parent: Some(id),
            index: 0,
            transform,
        },
    )?;
    steps.apply(doc, SceneEdit::SetData { id: below, data: moved })?;
    if align {
        let chain = chain_of(&doc.scene, id, frame, true);
        turn(doc, &mut steps, &chain, frame)?;
    }
    Ok(Done {
        nodes: vec![id],
        inverses: steps.finish(),
    })
}

/// Where `place` (world) is in the space of an object placed at `parent`.
fn local_place(parent: &Mat4, place: Vec3) -> Vec3 {
    if parent.determinant().abs() <= f32::EPSILON {
        return place;
    }
    parent.inverse().transform_point3(place)
}

/// The joints to turn again after the chain at `joint` changed: it (when
/// `always`, or it points along its bone; an end joint when it is turned like
/// the one above), and the ones above it as long as they point along the bone
/// that leads here. Joints turned by hand, and what is above them, are left
/// alone.
fn chain_of(scene: &Scene, joint: NodeId, frame: f64, always: bool) -> Vec<NodeId> {
    let points_along = |id: NodeId| {
        let Some(below) = joint_below(scene, id) else {
            return false;
        };
        let world = scene.world_matrix_at(id, frame);
        let bone = scene.world_matrix_at(below, frame).w_axis - world.w_axis;
        let (bone, z) = (
            bone.truncate().normalize_or_zero(),
            world.z_axis.truncate().normalize_or_zero(),
        );
        z.dot(bone) > 0.9999
    };
    let mut chain = Vec::new();
    let like_above = || {
        joint_below(scene, joint).is_none()
            && joint_above(scene, joint).is_some_and(|above| {
                let turn = |id| rotation_of(&scene.world_matrix_at(id, frame));
                turn(joint).dot(turn(above)).abs() > 0.999_999
            })
    };
    if always || points_along(joint) || like_above() {
        chain.push(joint);
    }
    let mut at = joint;
    while let Some(above) = joint_above(scene, at) {
        if joint_below(scene, above) != Some(at) || !points_along(above) {
            break;
        }
        chain.push(above);
        at = above;
    }
    chain
}

/// Whether turning joint `id` would break its animation, or that of an object
/// directly below it, or its tags hold it.
fn held(scene: &Scene, id: NodeId) -> bool {
    let Some(node) = scene.get(id) else { return true };
    let keyed = |data: &NodeData, position: bool| {
        data.tracks.iter().any(|t| match t.param {
            Param::Rotation(_) => true,
            Param::Position(_) => position,
            _ => false,
        })
    };
    keyed(&node.data, false)
        || node
            .children()
            .iter()
            .any(|&c| scene.get(c).is_some_and(|c| keyed(&c.data, true)))
}

/// The edits that turn `chosen` joints towards the first joint below each,
/// every place kept (see [`joints::aligned`]), and how many of them had to
/// stay as they are because of keys.
pub(crate) fn aligned_edits(scene: &Scene, chosen: &[NodeId], frame: f64) -> (Vec<(NodeId, NodeData)>, usize) {
    let mut wanted: HashSet<NodeId> = HashSet::new();
    let mut tops = chosen.to_vec();
    tops.retain(|&id| is_joint(scene, id) && wanted.insert(id));
    let mut kept = 0;
    let mut edits = Vec::new();
    for top in tops {
        // The whole tree below the topmost ones; the rest come along with them.
        let mut above = joint_above(scene, top);
        let mut nested = false;
        while let Some(id) = above {
            nested |= wanted.contains(&id);
            above = joint_above(scene, id);
        }
        if nested {
            continue;
        }
        let nodes = subtree(scene, top);
        let world = |id: NodeId| scene.world_matrix_at(id, frame);
        let mut list: Vec<ChainJoint> = Vec::new();
        let mut index: HashMap<NodeId, usize> = HashMap::new();
        let joints_here = nodes.iter().copied().filter(|&id| is_joint(scene, id));
        for id in joint_above(scene, top).into_iter().chain(joints_here) {
            let protected = scene.protection(id).rotation;
            // (An IK chain starts from the pose it is given: that can be turned.)
            let tagged = scene
                .get(id)
                .is_some_and(|n| n.data.tags.iter().any(|t| t.poses() && !matches!(t, Tag::Ik(_))));
            let chosen = wanted.contains(&id);
            let held = chosen && held(scene, id);
            kept += usize::from(held);
            let place = world(id);
            index.insert(id, list.len());
            list.push(ChainJoint {
                parent: joint_above(scene, id).and_then(|a| index.get(&a)).copied(),
                place: place.w_axis.truncate(),
                rotation: rotation_of(&place),
                fixed: !chosen || held || protected || tagged,
            });
        }
        let rotations = joints::aligned(&list);
        // The new world placement of every joint that really turned.
        let mut turned: HashMap<NodeId, Mat4> = HashMap::new();
        for &id in &nodes {
            let Some(node) = scene.get(id) else { continue };
            let above = node.parent().and_then(|p| turned.get(&p)).copied();
            let rotation = index
                .get(&id)
                .filter(|&&i| !list[i].fixed && list[i].rotation.angle_between(rotations[i]) > 1e-5)
                .map(|&i| rotations[i]);
            if above.is_none() && rotation.is_none() {
                continue;
            }
            let parent = above.unwrap_or_else(|| scene.parent_world_matrix_at(id, frame));
            let mut shown = node.data.transform_at(frame);
            if above.is_some() {
                let local = parent.inverse() * world(id);
                shown.position = local.w_axis.truncate();
                shown.set_rotation_quat(Transform::from_matrix(&local).rotation_quat());
            }
            if let Some(rotation) = rotation {
                shown.set_rotation_quat(joints::within(Mat3::from_mat4(parent), rotation));
                turned.insert(id, parent * shown.matrix());
            }
            let mut data = node.data.clone();
            data.set_transform_at(&shown, frame, false);
            edits.push((id, data));
        }
    }
    (edits, kept)
}

/// A joint being dragged: the objects that may change with it, as they were.
#[derive(Debug)]
pub(crate) struct JointMove {
    joint: NodeId,
    /// Where it was shown, and what it is inside.
    start: Mat4,
    parent: Mat4,
    /// Joints that keep pointing along their bones (see [`chain_of`]).
    chain: Vec<NodeId>,
    /// Objects directly below the joint that stay where they are.
    stay: Vec<NodeId>,
    before: Vec<(NodeId, NodeData)>,
}

impl JointMove {
    pub fn new(doc: &Document, joint: NodeId, settings: JointSettings) -> Option<Self> {
        let (scene, frame) = (&doc.scene, f64::from(doc.time.frame()));
        let node = scene.get(joint)?;
        let chain = if settings.align {
            chain_of(scene, joint, frame, false)
        } else {
            Vec::new()
        };
        let stay = if settings.move_children {
            Vec::new()
        } else {
            node.children().to_vec()
        };
        let mut touched = vec![joint];
        touched.extend(&stay);
        for &id in &chain {
            touched.push(id);
            touched.extend(scene.children(id));
        }
        let mut seen = HashSet::new();
        touched.retain(|&id| seen.insert(id));
        let poses = Poses::at(scene, frame);
        if poses.decides_position(joint) {
            return None; // a tag puts it where it is
        }
        Some(Self {
            joint,
            start: poses.world(scene, joint),
            parent: poses.parent_world(scene, joint),
            chain,
            stay,
            before: touched
                .into_iter()
                .filter_map(|id| Some((id, scene.get(id)?.data.clone())))
                .collect(),
        })
    }

    /// Where the joint was when the drag began (world).
    pub fn start(&self) -> Vec3 {
        self.start.w_axis.truncate()
    }

    /// Everything as it was when the drag began.
    pub fn restore(&self, scene: &mut Scene) {
        for (id, data) in &self.before {
            if scene.get(*id).is_some_and(|n| n.data != *data)
                && let Some(node) = scene.get_mut(*id)
            {
                node.data = data.clone();
            }
        }
    }

    /// Puts the joint at `place` (world), from how things were at the start.
    pub fn to(&self, doc: &mut Document, place: Vec3, keying: Keying) {
        let scene = &mut doc.scene;
        self.restore(scene);
        if place == self.start() {
            return;
        }
        let frame = keying.frame;
        let Some(node) = scene.get_mut(self.joint) else { return };
        let mut shown = node.data.transform_at(frame);
        shown.position = local_place(&self.parent, place);
        let (old, mut new) = (self.start, self.start);
        new.w_axis = place.extend(1.0);
        node.data.set_transform_at(&shown, frame, keying.autokey);
        for &id in &self.stay {
            let Some(node) = scene.get_mut(id) else { continue };
            let mut shown = node.data.transform_at(frame);
            shown.position = local_place(&new, old.transform_point3(shown.position));
            node.data.set_transform_at(&shown, frame, keying.autokey);
        }
        for (id, data) in aligned_edits(scene, &self.chain, frame).0 {
            if let Some(node) = scene.get_mut(id) {
                node.data = data;
            }
        }
    }

    /// The edits that undo the whole drag.
    pub fn finish(self) -> Vec<SceneEdit> {
        self.before
            .into_iter()
            .map(|(id, data)| SceneEdit::SetData { id, data })
            .collect()
    }
}

fn turn(doc: &mut Document, steps: &mut Steps, chosen: &[NodeId], frame: f64) -> Result<(), SceneError> {
    for (id, data) in aligned_edits(&doc.scene, chosen, frame).0 {
        steps.apply(doc, SceneEdit::SetData { id, data })?;
    }
    Ok(())
}

/// The rotation part of a placement.
fn rotation_of(world: &Mat4) -> Quat {
    joints::facing(world.z_axis.truncate(), world.x_axis.truncate()).unwrap_or(Quat::IDENTITY)
}

/// The joints of `selection` and every joint below them.
pub(crate) fn joints_in(scene: &Scene, selection: &[NodeId]) -> Vec<NodeId> {
    let mut found: Vec<NodeId> = Vec::new();
    let mut seen = HashSet::new();
    for &id in selection {
        found.extend(
            subtree(scene, id)
                .into_iter()
                .filter(|&id| is_joint(scene, id) && seen.insert(id)),
        );
    }
    found
}

/// Copies each joint of `selection` (those inside another one go with it) and
/// all below it to the other side of `settings`' mirror, next to the
/// original; the Nulls their IK chains reach and point to as well. The copies
/// of the selected joints; `None` when none is selected.
pub(crate) fn mirror_joints(
    doc: &mut Document,
    selection: &[NodeId],
    settings: &MirrorSettings,
) -> Result<Option<Done>, SceneError> {
    let tops: Vec<NodeId> = selection
        .iter()
        .copied()
        .filter(|&id| is_joint(&doc.scene, id))
        .filter(|&id| {
            !selection
                .iter()
                .any(|&other| other != id && doc.scene.is_ancestor_of(other, id))
        })
        .collect();
    if tops.is_empty() {
        return Ok(None);
    }
    let poses = crate::commands::posed(doc);
    let mut steps = Steps::default();
    let mut copies: HashMap<NodeId, NodeId> = HashMap::new();
    let mut made = Vec::new();
    for &top in &tops {
        let above = poses.parent_world(&doc.scene, top);
        let across = joints::mirror(settings.axis.index(), &above, settings.world);
        for id in subtree(&doc.scene, top) {
            let Some(node) = doc.scene.get(id) else { continue };
            let mut data = node.data.clone();
            let (parent, index) = if id == top {
                match TurnedOver::across(&across) {
                    Some(numbers) => turn_over(&mut data, &numbers),
                    None => turn_askew(&mut data, &across),
                }
                let index = doc.scene.index_in_parent(id).map_or(usize::MAX, |i| i + 1);
                (node.parent(), index)
            } else {
                turn_over(&mut data, &TurnedOver::BELOW);
                (node.parent().and_then(|p| copies.get(&p)).copied(), usize::MAX)
            };
            data.name = doc
                .scene
                .unique_name(&other_side(&data.name, &settings.find, &settings.replace));
            let copy = steps.apply(doc, SceneEdit::Insert { parent, index, data })?;
            copies.insert(id, copy);
            if id == top {
                made.push(copy);
            }
        }
        // Across the same plane, seen from what each goal or pole is in.
        let plane = above * across * above.inverse();
        for id in ik_nulls(&doc.scene, top) {
            let own = |&other: &NodeId| other == id || doc.scene.is_ancestor_of(other, id);
            if copies.contains_key(&id) || tops.iter().any(own) {
                continue;
            }
            let Some(node) = doc.scene.get(id) else { continue };
            let inside = poses.parent_world(&doc.scene, id);
            let across = inside.inverse() * plane * inside;
            if !across.is_finite() {
                continue; // in something without size: shared
            }
            let mut data = node.data.clone();
            match TurnedOver::across(&across) {
                Some(numbers) => turn_over(&mut data, &numbers),
                None => turn_askew(&mut data, &across),
            }
            let name = other_side(&data.name, &settings.find, &settings.replace);
            data.name = doc.scene.unique_name(&name);
            let parent = node.parent();
            let index = doc.scene.index_in_parent(id).map_or(usize::MAX, |i| i + 1);
            copies.insert(id, steps.apply(doc, SceneEdit::Insert { parent, index, data })?);
        }
    }
    // Links between copied objects point to the copies.
    for &copy in copies.values() {
        let Some(node) = doc.scene.get(copy) else { continue };
        if grid4d_io::refers_to_objects(&node.data) {
            let mut data = node.data.clone();
            grid4d_io::remap_objects(&mut data, |old| Some(copies.get(&old).copied().unwrap_or(old)));
            if data != node.data {
                steps.apply(doc, SceneEdit::SetData { id: copy, data })?;
            }
        }
    }
    Ok(Some(Done {
        nodes: made,
        inverses: steps.finish(),
    }))
}

/// The Nulls that IK tags on `top` and the joints below it reach or point to.
fn ik_nulls(scene: &Scene, top: NodeId) -> Vec<NodeId> {
    let mut found = Vec::new();
    for id in subtree(scene, top) {
        for tag in scene.get(id).map_or(&[][..], |n| &n.data.tags) {
            let Tag::Ik(ik) = tag else { continue };
            for id in [ik.goal, ik.pole].into_iter().flatten() {
                let null = scene.get(id).is_some_and(|n| matches!(n.data.kind, ObjectKind::Null));
                if null && !found.contains(&id) {
                    found.push(id);
                }
            }
        }
    }
    found
}

/// The first and the last joint of the chain that Add IK works on: the
/// selected joints' topmost and lowest, all on one way down; from a single one
/// the way goes to the end of its first branch. `None` when there is no such
/// chain, or its first joint has an IK tag already.
#[must_use]
pub(crate) fn ik_ends(scene: &Scene, selection: &[NodeId]) -> Option<(NodeId, NodeId)> {
    let mut joints: Vec<NodeId> = selection.iter().copied().filter(|&id| is_joint(scene, id)).collect();
    let depth = |id: NodeId| std::iter::successors(Some(id), |&id| scene.get(id)?.parent()).count();
    joints.sort_by_key(|&id| depth(id));
    let root = *joints.first()?;
    let end = if joints.len() == 1 {
        let mut end = root;
        while let Some(below) = joint_below(scene, end) {
            end = below;
        }
        end
    } else {
        *joints.last()?
    };
    let one_way = joints.windows(2).all(|pair| scene.is_ancestor_of(pair[0], pair[1]));
    let tagged = scene.get(root)?.data.tags.iter().any(|t| matches!(t, Tag::Ik(_)));
    (root != end && one_way && !tagged).then_some((root, end))
}

/// Gives the chain from joint `root` down to `end` an IK tag, a goal (a Null
/// where the end is, turned like it) and, with a joint between them, a pole in
/// front of the middle one. Nothing that is shown moves.
pub(crate) fn add_ik(doc: &mut Document, root: NodeId, end: NodeId) -> Result<Done, SceneError> {
    let scene = &doc.scene;
    let poses = crate::commands::posed(doc);
    let chain = ik_chain(scene, root, end);
    let name = scene.get(end).ok_or(SceneError::NodeNotFound)?.data.name.clone();
    let places: Vec<Vec3> = chain
        .iter()
        .map(|&id| poses.world(scene, id).w_axis.truncate())
        .collect();
    let null = |name: String, place: Vec3| {
        let mut data = NodeData::new(name, ObjectKind::Null);
        data.transform.position = place;
        data
    };
    let there = poses.world(scene, end);
    let mut goal = null(format!("{name} Goal"), there.w_axis.truncate());
    goal.transform.set_rotation_quat(rotation_of(&there));
    let pole = places
        .get(places.len() / 2)
        .filter(|_| places.len() > 2)
        .and_then(|&middle| {
            let (from, to) = (*places.first()?, *places.last()?);
            let side = ik::side(&places, rotation_of(&poses.world(scene, root)) * Vec3::X)?;
            // In front of the middle joint, seen from the line between the ends.
            let along = (to - from).normalize_or_zero();
            let on_line = from + along * (middle - from).dot(along);
            let length: f32 = places.windows(2).map(|p| p[0].distance(p[1])).sum();
            Some(null(
                format!("{name} Pole"),
                on_line + side * ((middle - on_line).dot(side).max(0.0) + length * 0.5),
            ))
        });
    // At the top of the tree, after what the chain is in: a goal inside the
    // chain would move with it.
    let mut top = root;
    while let Some(above) = scene.get(top).and_then(grid4d_scene::Node::parent) {
        top = above;
    }
    let index = scene.index_in_parent(top).map_or(usize::MAX, |i| i + 1);
    let mut steps = Steps::default();
    let mut insert = |doc: &mut Document, mut data: NodeData, index: usize| {
        data.name = doc.scene.unique_name(&data.name);
        let parent = None;
        steps.apply(doc, SceneEdit::Insert { parent, index, data })
    };
    let goal = insert(doc, goal, index)?;
    let pole = match pole {
        Some(pole) => Some(insert(doc, pole, index.saturating_add(1))?),
        None => None,
    };
    let mut data = doc.scene.get(root).ok_or(SceneError::NodeNotFound)?.data.clone();
    data.tags.push(Tag::Ik(grid4d_scene::Ik {
        end: Some(end),
        goal: Some(goal),
        pole,
        ..grid4d_scene::Ik::default()
    }));
    steps.apply(doc, SceneEdit::SetData { id: root, data })?;
    Ok(Done {
        nodes: vec![goal],
        inverses: steps.finish(),
    })
}

/// The name of a joint's mirror image: `find` and `replace` exchanged,
/// whichever it has; else the name without its number.
fn other_side(name: &str, find: &str, replace: &str) -> String {
    if !find.is_empty() && name.contains(find) {
        name.replace(find, replace)
    } else if !replace.is_empty() && name.contains(replace) {
        name.replace(replace, find)
    } else {
        match name.rsplit_once('.') {
            Some((base, number)) if !number.is_empty() && number.bytes().all(|b| b.is_ascii_digit()) => base.to_owned(),
            _ => name.to_owned(),
        }
    }
}

/// Turns the numbers of an object's place over, its keys with them.
fn turn_over(data: &mut NodeData, numbers: &TurnedOver) {
    for axis in 0..3 {
        let (factor, plus) = numbers.position[axis];
        data.transform.position[axis] = data.transform.position[axis] * factor + plus;
        let (factor, plus) = numbers.rotation[axis];
        data.transform.rotation[axis] = data.transform.rotation[axis] * factor + plus;
    }
    turn_tracks_over(&mut data.tracks, numbers);
}

fn turn_tracks_over(tracks: &mut [Track], numbers: &TurnedOver) {
    for track in tracks {
        let (factor, plus) = match track.param {
            Param::Position(axis) => numbers.position[axis.index()],
            Param::Rotation(axis) => numbers.rotation[axis.index()],
            _ => continue,
        };
        track.curve = Curve::from_keys(track.curve.keys().iter().map(|key| Key {
            value: key.value * factor + plus,
            tangents: match key.tangents {
                Tangents::Auto => Tangents::Auto,
                Tangents::Manual { left, right } => Tangents::Manual {
                    left: (left.0, left.1 * factor),
                    right: (right.0, right.1 * factor),
                },
            },
            ..*key
        }));
    }
}

/// Mirrors an object whose mirror lies askew to its parent's axes: its
/// numbers mix, so it gets a key in all six at every frame that had one.
fn turn_askew(data: &mut NodeData, across: &Mat4) {
    let moves = |t: &Track| matches!(t.param, Param::Position(_) | Param::Rotation(_));
    let mut times: Vec<Key> = data
        .tracks
        .iter()
        .filter(|t| moves(t))
        .flat_map(|t| t.curve.keys().iter().copied())
        .collect();
    times.sort_by(|a, b| a.frame.total_cmp(&b.frame));
    times.dedup_by(|a, b| a.frame == b.frame);
    let mirrored = |place: &Transform, like: Option<Vec3>| {
        let mut made = Transform::from_matrix(&joints::mirrored(across, &place.matrix()));
        made.scale = place.scale;
        if let Some(like) = like {
            // Continuous angles: no jump from 180° to −180°.
            for i in 0..3 {
                let turns = ((like[i] - made.rotation[i]) / std::f32::consts::TAU).round();
                made.rotation[i] += turns * std::f32::consts::TAU;
            }
        }
        made
    };
    let mut tracks: Vec<Track> = Vec::new();
    let mut like = None;
    for time in &times {
        let mut place = data.transform;
        for track in &data.tracks {
            if let Some(value) = track.curve.value_at(time.frame) {
                track.param.set(&mut place, value);
            }
        }
        let place = mirrored(&place, like);
        like = Some(place.rotation);
        for param in Axis::ALL
            .map(Param::Position)
            .into_iter()
            .chain(Axis::ALL.map(Param::Rotation))
        {
            let Some(value) = param.get(&place) else { continue };
            let key = Key {
                interpolation: time.interpolation,
                ..Key::new(time.frame, value)
            };
            match tracks.iter_mut().find(|t| t.param == param) {
                Some(track) => track.curve.set_key(key),
                None => tracks.push(Track {
                    param,
                    curve: Curve::from_keys([key]),
                }),
            }
        }
    }
    data.transform = mirrored(&data.transform, None);
    data.tracks.retain(|t| !moves(t));
    tracks.append(&mut data.tracks);
    data.tracks = tracks;
}

/// Whether Align Joints and Mirror Joints… have something to work on.
#[must_use]
pub(crate) fn any_joint(scene: &Scene, selection: &[NodeId]) -> bool {
    selection.iter().any(|&id| is_joint(scene, id))
}

#[cfg(test)]
mod tests {
    use grid4d_scene::{Joint, Node, ObjectKind, Tag};

    use super::*;

    const FRAME: f64 = 0.0;

    /// Joints below each other at `places` (world).
    fn chain(doc: &mut Document, places: &[Vec3]) -> Vec<NodeId> {
        let mut ids: Vec<NodeId> = Vec::new();
        for &place in places {
            let done = place_joint(doc, place, ids.last().copied(), true).unwrap();
            ids.extend(done.nodes);
        }
        ids
    }

    fn places(doc: &Document, ids: &[NodeId]) -> Vec<Vec3> {
        ids.iter()
            .map(|&id| doc.scene.world_matrix(id).w_axis.truncate())
            .collect()
    }

    fn close(a: &[Vec3], b: &[Vec3]) {
        assert_eq!(a.len(), b.len());
        for (a, b) in a.iter().zip(b) {
            assert!(a.abs_diff_eq(*b, 1e-2), "{a} is not {b}");
        }
    }

    /// Every joint with one below points to it.
    fn points_along_bones(doc: &Document, ids: &[NodeId]) {
        for &id in ids {
            let Some(below) = joint_below(&doc.scene, id) else {
                continue;
            };
            let world = doc.scene.world_matrix(id);
            let bone = doc.scene.world_matrix(below).w_axis - world.w_axis;
            let z = world.z_axis.truncate().normalize();
            assert!(z.dot(bone.truncate().normalize()) > 0.9999, "{z}");
        }
    }

    fn undo(doc: &mut Document, inverses: Vec<SceneEdit>) {
        for inverse in inverses {
            doc.apply(inverse).unwrap();
        }
    }

    const LEG: [Vec3; 4] = [
        Vec3::new(10.0, 90.0, 0.0),
        Vec3::new(11.0, 50.0, 4.0),
        Vec3::new(12.0, 10.0, 0.0),
        Vec3::new(12.0, 2.0, 14.0),
    ];

    #[test]
    fn a_drawn_chain_stays_where_it_was_clicked_and_points_along_its_bones() {
        let mut doc = Document::new("leg");
        let ids = chain(&mut doc, &LEG);
        close(&places(&doc, &ids), &LEG);
        points_along_bones(&doc, &ids);
        assert_eq!(joint_above(&doc.scene, ids[2]), Some(ids[1]));
        let names: Vec<&str> = ids
            .iter()
            .map(|&id| doc.scene.get(id).unwrap().data.name.as_str())
            .collect();
        assert_eq!(names, ["Joint", "Joint.1", "Joint.2", "Joint.3"]);
        // The end joint is turned like the one above it.
        let end = doc.scene.get(ids[3]).unwrap().data.transform.rotation_quat();
        assert!(end.angle_between(Quat::IDENTITY) < 1e-3);
        // P alone bends the knee: its rest rotation has no heading.
        let knee = doc.scene.get(ids[1]).unwrap().data.transform.rotation;
        assert!(knee.x.abs() < 1e-3, "{knee}");

        // Without Align the joints are not turned.
        let mut doc = Document::new("leg");
        let first = place_joint(&mut doc, LEG[0], None, false).unwrap().nodes[0];
        place_joint(&mut doc, LEG[1], Some(first), false).unwrap();
        assert_eq!(doc.scene.get(first).unwrap().data.transform.rotation, Vec3::ZERO);
    }

    #[test]
    fn a_branch_leaves_the_joint_it_starts_from_alone() {
        let mut doc = Document::new("spine");
        let ids = chain(&mut doc, &[Vec3::ZERO, Vec3::Y * 40.0, Vec3::Y * 80.0]);
        let before = doc.scene.get(ids[1]).unwrap().data.clone();
        place_joint(&mut doc, Vec3::new(20.0, 60.0, 0.0), Some(ids[1]), true).unwrap();
        assert_eq!(doc.scene.get(ids[1]).unwrap().data, before);
        points_along_bones(&doc, &ids);
    }

    #[test]
    fn a_joint_put_into_a_bone_leaves_every_other_in_its_place() {
        let mut doc = Document::new("leg");
        let ids = chain(&mut doc, &LEG);
        // The knee moves up and down in time: its keys go with it.
        let knee = &mut doc.scene.get_mut(ids[1]).unwrap().data;
        let at = knee.transform.position.z;
        knee.tracks.push(Track {
            param: Param::Position(Axis::Z),
            curve: Curve::from_keys([Key::new(0.0, at), Key::new(10.0, at + 5.0)]),
        });
        let before = grid4d_io::to_bytes(&doc).unwrap();
        let later = |doc: &Document| doc.scene.world_matrix_at(ids[2], 10.0).w_axis.truncate();
        let foot = later(&doc);
        let middle = LEG[0].lerp(LEG[1], 0.4);
        let done = insert_joint(&mut doc, ids[1], middle, true).unwrap();
        let new = done.nodes[0];
        close(&places(&doc, &ids), &LEG);
        close(&places(&doc, &[new]), &[middle]);
        assert!(later(&doc).abs_diff_eq(foot, 1e-2));
        assert_eq!(joint_above(&doc.scene, new), Some(ids[0]));
        assert_eq!(joint_above(&doc.scene, ids[1]), Some(new));
        undo(&mut doc, done.inverses);
        assert_eq!(grid4d_io::to_bytes(&doc).unwrap(), before);
    }

    #[test]
    fn aligning_turns_joints_without_moving_anything() {
        let mut doc = Document::new("arm");
        let mut ids: Vec<NodeId> = Vec::new();
        for (k, place) in LEG.iter().enumerate() {
            let done = place_joint(&mut doc, *place, ids.last().copied(), false).unwrap();
            ids.extend(done.nodes);
            // Turned at random, with something held by each joint.
            let data = &mut doc.scene.get_mut(ids[k]).unwrap().data;
            data.transform.rotation = Vec3::new(0.3, -0.8, 1.1) * f32::from(u8::try_from(k).unwrap());
        }
        let mut held = Node::new("Boot", ObjectKind::Null);
        held.data.transform = Transform::from_position(Vec3::new(1.0, 2.0, 3.0));
        held.data.transform.rotation.y = 0.4;
        let held = doc.scene.insert_child(ids[2], held).unwrap();
        let before: Vec<Vec3> = places(&doc, &ids);
        let boot = doc.scene.world_matrix(held);
        let (edits, kept) = aligned_edits(&doc.scene, &joints_in(&doc.scene, &ids[..1]), FRAME);
        assert_eq!(kept, 0);
        for (id, data) in edits {
            doc.scene.get_mut(id).unwrap().data = data;
        }
        close(&places(&doc, &ids), &before);
        points_along_bones(&doc, &ids);
        assert!(doc.scene.world_matrix(held).abs_diff_eq(boot, 1e-2));
        // Nothing left to turn.
        assert!(aligned_edits(&doc.scene, &ids, FRAME).0.is_empty());
    }

    #[test]
    fn keys_keep_a_joint_as_it_is_and_the_count_says_so() {
        let mut doc = Document::new("leg");
        let ids = chain(&mut doc, &LEG);
        for &id in &ids {
            doc.scene.get_mut(id).unwrap().data.transform.rotation += Vec3::new(0.0, 0.4, 0.0);
        }
        doc.scene.get_mut(ids[1]).unwrap().data.tracks.push(Track {
            param: Param::Rotation(Axis::Y),
            curve: Curve::from_keys([Key::new(0.0, 0.5)]),
        });
        // The knee turns in time, and the hip would carry it along: both stay.
        let keyed = doc.scene.get(ids[1]).unwrap().data.clone();
        let hip = doc.scene.get(ids[0]).unwrap().data.clone();
        let (edits, kept) = aligned_edits(&doc.scene, &ids, FRAME);
        assert_eq!(kept, 2);
        assert!(!edits.is_empty(), "the ankle is turned");
        for (id, data) in edits {
            doc.scene.get_mut(id).unwrap().data = data;
        }
        assert_eq!(doc.scene.get(ids[1]).unwrap().data, keyed);
        assert_eq!(doc.scene.get(ids[0]).unwrap().data, hip);
    }

    #[test]
    fn a_mirrored_leg_bends_like_the_first() {
        let mut doc = Document::new("legs");
        let mut hips = NodeData::new("Hips", ObjectKind::Joint(Joint::default()));
        hips.transform = Transform::from_position(Vec3::new(5.0, 100.0, -3.0));
        hips.transform.rotation = Vec3::new(0.4, 0.1, -0.2);
        let hips = doc.scene.insert(Node::from_data(hips));
        let mut ids = vec![hips];
        for place in LEG {
            let above = ids.last().copied();
            ids.extend(place_joint(&mut doc, place, above, true).unwrap().nodes);
        }
        let leg = ids[1];
        for (id, name) in ids[1..]
            .iter()
            .zip(["Left Hip", "Left Knee", "Left Ankle", "Left Toes"])
        {
            doc.scene.get_mut(*id).unwrap().data.name = name.to_owned();
        }
        // The knee is animated.
        doc.scene.get_mut(ids[2]).unwrap().data.tracks.push(Track {
            param: Param::Rotation(Axis::Y),
            curve: Curve::from_keys([Key::new(0.0, 0.2), Key::new(20.0, 1.2)]),
        });
        // A tag that names another joint of the leg.
        doc.scene
            .get_mut(hips)
            .unwrap()
            .data
            .tags
            .push(Tag::Target(grid4d_scene::Target {
                target: None,
                up: Some(ids[4]),
                ..grid4d_scene::Target::default()
            }));
        doc.scene
            .get_mut(ids[3])
            .unwrap()
            .data
            .tags
            .push(Tag::Target(grid4d_scene::Target {
                target: None,
                up: Some(ids[4]),
                ..grid4d_scene::Target::default()
            }));

        for (world, axis) in [(false, Axis::X), (true, Axis::X), (true, Axis::Z)] {
            let settings = MirrorSettings {
                axis,
                world,
                ..MirrorSettings::default()
            };
            let done = mirror_joints(&mut doc, &[leg], &settings).unwrap().unwrap();
            let copies = subtree(&doc.scene, done.nodes[0]);
            assert_eq!(copies.len(), 4);
            assert_eq!(doc.scene.get(copies[1]).unwrap().data.name, "Right Knee");
            assert_eq!(doc.scene.index_in_parent(copies[0]), Some(1), "next to the original");
            let across = if world {
                Mat4::IDENTITY
            } else {
                doc.scene.world_matrix(hips)
            };
            let mut scale = Vec3::ONE;
            scale[axis.index()] = -1.0;
            let mirror = across * Mat4::from_scale(scale) * across.inverse();
            for frame in [0.0, 7.0, 20.0] {
                for (&id, &copy) in ids[1..].iter().zip(&copies) {
                    let there = mirror.transform_point3(doc.scene.world_matrix_at(id, frame).w_axis.truncate());
                    let here = doc.scene.world_matrix_at(copy, frame).w_axis.truncate();
                    assert!(here.abs_diff_eq(there, 1e-2), "{here} is not {there}");
                }
            }
            // The same P bends both.
            for id in [ids[3], copies[2]] {
                doc.scene.get_mut(id).unwrap().data.transform.rotation.y += 0.7;
            }
            let toes = mirror.transform_point3(doc.scene.world_matrix(ids[4]).w_axis.truncate());
            assert!(
                doc.scene
                    .world_matrix(copies[3])
                    .w_axis
                    .truncate()
                    .abs_diff_eq(toes, 1e-2)
            );
            for id in [ids[3], copies[2]] {
                doc.scene.get_mut(id).unwrap().data.transform.rotation.y -= 0.7;
            }
            let up = |id: NodeId| match doc.scene.get(id).unwrap().data.tags.first() {
                Some(Tag::Target(target)) => target.up,
                _ => None,
            };
            assert_eq!((up(copies[2]), up(ids[3])), (Some(copies[3]), Some(ids[4])));
            undo(&mut doc, done.inverses);
        }
        assert_eq!(doc.scene.len(), 5, "undone");
    }

    #[test]
    fn names_change_sides_either_way_round() {
        let other = |name: &str| other_side(name, "Left", "Right");
        assert_eq!(other("Left Knee"), "Right Knee");
        assert_eq!(other("Right Knee"), "Left Knee");
        assert_eq!(other("Joint.12"), "Joint");
        assert_eq!(other("Spine"), "Spine");
        assert_eq!(other_side("L_Hand", "L_", "R_"), "R_Hand");
        assert_eq!(other_side("Hand", "", ""), "Hand");
    }

    #[test]
    fn a_dragged_joint_leaves_the_others_or_takes_them_along() {
        let mut doc = Document::new("leg");
        let ids = chain(&mut doc, &LEG);
        let before = grid4d_io::to_bytes(&doc).unwrap();
        let keying = Keying {
            frame: FRAME,
            autokey: false,
        };
        let to = Vec3::new(20.0, 55.0, 18.0);
        let moved = JointMove::new(&doc, ids[1], JointSettings::default()).unwrap();
        moved.to(&mut doc, Vec3::ONE, keying);
        moved.to(&mut doc, to, keying);
        close(&places(&doc, &ids), &[LEG[0], to, LEG[2], LEG[3]]);
        points_along_bones(&doc, &ids);
        undo(&mut doc, moved.finish());
        assert_eq!(grid4d_io::to_bytes(&doc).unwrap(), before);

        let settings = JointSettings {
            move_children: true,
            ..JointSettings::default()
        };
        let moved = JointMove::new(&doc, ids[1], settings).unwrap();
        moved.to(&mut doc, to, keying);
        let by = to - LEG[1];
        close(&places(&doc, &ids), &[LEG[0], to, LEG[2] + by, LEG[3] + by]);
        points_along_bones(&doc, &ids);
        moved.restore(&mut doc.scene);
        assert_eq!(grid4d_io::to_bytes(&doc).unwrap(), before);
    }

    /// Hip, knee, ankle and toes, bent, inside a moved group.
    fn leg(doc: &mut Document) -> Vec<NodeId> {
        chain(
            doc,
            &[
                Vec3::new(10.0, 90.0, 0.0),
                Vec3::new(10.0, 48.0, 5.0),
                Vec3::new(10.0, 8.0, 0.0),
                Vec3::new(10.0, 0.0, 14.0),
            ],
        )
    }

    #[test]
    fn add_ik_takes_the_joints_from_the_first_selected_to_the_last() {
        let mut doc = Document::new("Leg");
        let joints = leg(&mut doc);
        let scene = &doc.scene;
        assert_eq!(ik_ends(scene, &[joints[2], joints[0]]), Some((joints[0], joints[2])));
        assert_eq!(ik_ends(scene, &joints[1..]), Some((joints[1], joints[3])));
        assert_eq!(ik_ends(scene, &joints[..1]), Some((joints[0], joints[3])), "to its end");
        assert_eq!(ik_ends(scene, &joints[3..]), None, "nothing below");
        assert_eq!(ik_ends(scene, &[]), None);
        let other = place_joint(&mut doc, Vec3::X * 40.0, Some(joints[0]), false)
            .unwrap()
            .nodes[0];
        assert_eq!(ik_ends(&doc.scene, &[joints[2], other]), None, "two branches");
    }

    #[test]
    fn add_ik_moves_nothing_and_the_foot_then_stays_on_its_goal() {
        let mut doc = Document::new("Leg");
        let joints = leg(&mut doc);
        let group = doc
            .scene
            .insert(Node::new("Body", ObjectKind::Null).with_position(Vec3::new(-20.0, 3.0, 8.0)));
        doc.scene.get_mut(group).unwrap().data.transform.rotation.x = 0.4;
        doc.scene.reparent(joints[0], Some(group), false).unwrap();
        let shown = |doc: &Document| {
            let poses = Poses::at(&doc.scene, FRAME);
            joints
                .iter()
                .map(|&id| poses.world(&doc.scene, id))
                .collect::<Vec<Mat4>>()
        };
        let before = shown(&doc);
        let start = doc.scene.len();
        let done = add_ik(&mut doc, joints[0], joints[2]).unwrap();
        let goal = done.nodes[0];
        let after = Poses::at(&doc.scene, FRAME);
        for (now, was) in shown(&doc).into_iter().zip(&before) {
            assert!(now.abs_diff_eq(*was, 2e-2), "{now} was {was}");
        }
        assert_eq!(doc.scene.len(), start + 2, "a goal and a pole");
        assert_eq!(doc.scene.roots()[1], goal, "next to the character");
        let Some(&Tag::Ik(ik)) = doc.scene.get(joints[0]).unwrap().data.tags.first() else {
            panic!("no IK tag");
        };
        assert_eq!((ik.end, ik.goal), (Some(joints[2]), Some(goal)));
        let knee = after.world(&doc.scene, joints[1]).w_axis.truncate();
        let pole = after.world(&doc.scene, ik.pole.unwrap()).w_axis.truncate();
        let front = after.world(&doc.scene, group).z_axis.truncate();
        assert!((pole - knee).dot(front) > 30.0, "in front of the knee: {pole} {knee}");
        assert_eq!(ik_ends(&doc.scene, &joints), None, "it has its IK now");

        // The hips go down: the foot stays, the toes with it.
        doc.scene.get_mut(joints[0]).unwrap().data.transform.position.y -= 25.0;
        for (now, was) in shown(&doc).into_iter().zip(&before).skip(2) {
            assert!(now.abs_diff_eq(*was, 2e-2), "{now} was {was}");
        }
        doc.scene.get_mut(joints[0]).unwrap().data.transform.position.y += 25.0;
        for inverse in done.inverses {
            doc.apply(inverse).unwrap();
        }
        assert_eq!(doc.scene.len(), start);
        assert!(doc.scene.get(joints[0]).unwrap().data.tags.is_empty());
    }

    #[test]
    fn a_mirrored_leg_gets_its_own_goal_and_pole() {
        let mut doc = Document::new("Legs");
        let joints = leg(&mut doc);
        for (id, name) in joints.iter().zip(["Left Hip", "Left Knee", "Left Ankle", "Left Toes"]) {
            doc.scene.get_mut(*id).unwrap().data.name = name.to_owned();
        }
        let goal = add_ik(&mut doc, joints[0], joints[2]).unwrap().nodes[0];
        doc.scene.get_mut(goal).unwrap().data.transform.position += Vec3::new(4.0, 12.0, 20.0);
        let count = doc.scene.len();
        let done = mirror_joints(&mut doc, &joints[..1], &MirrorSettings::default())
            .unwrap()
            .unwrap();
        assert_eq!(
            doc.scene.len(),
            count + joints.len() + 2,
            "the joints, a goal and a pole"
        );
        let named = |name: &str| doc.scene.iter().find(|(_, n)| n.data.name == name).unwrap().0;
        let Some(&Tag::Ik(ik)) = doc.scene.get(done.nodes[0]).unwrap().data.tags.first() else {
            panic!("no IK tag");
        };
        assert_eq!(ik.end, Some(named("Right Ankle")));
        assert_eq!(
            (ik.goal, ik.pole),
            (Some(named("Right Ankle Goal")), Some(named("Right Ankle Pole")))
        );
        // Bent alike, on the other side.
        let poses = Poses::at(&doc.scene, FRAME);
        let across = Vec3::new(-1.0, 1.0, 1.0);
        for name in ["Hip", "Knee", "Ankle", "Toes"] {
            let place = |side: &str| {
                poses
                    .world(&doc.scene, named(&format!("{side} {name}")))
                    .w_axis
                    .truncate()
            };
            let (left, right) = (place("Left"), place("Right"));
            assert!(right.abs_diff_eq(left * across, 2e-2), "{name}: {left} {right}");
        }
    }

    #[test]
    fn a_chain_of_one_bone_gets_no_pole() {
        let mut doc = Document::new("Bone");
        let joints = chain(&mut doc, &[Vec3::ZERO, Vec3::X * 20.0]);
        add_ik(&mut doc, joints[0], joints[1]).unwrap();
        let tag = doc.scene.get(joints[0]).unwrap().data.tags[0].clone();
        assert!(matches!(tag, Tag::Ik(ik) if ik.goal.is_some() && ik.pole.is_none()));
    }
}
