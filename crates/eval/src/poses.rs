//! Where objects are at a frame (step 22.5, D77): their keys, and what the
//! tags that pose them say — Along Path, Constraint, IK and Target, in that
//! order on an object. Worked out once, before anything reads a place: skins,
//! deformers and generators' inputs then see the objects where they are shown.
//! An object whose tag refers to another waits for that one, so the order of
//! the Object Manager does not matter. Tags that wait for each other in a
//! circle do nothing, and say so ([`Poses::is_waiting`]).
//!
//! Every object with such a tag (a *poser*) takes two steps: its place (Along
//! Path, Constraint) and its turn (all four). Two cameras that look at each
//! other need only each other's places: no circle.

use std::collections::HashMap;

use glam::{Mat4, Quat, Vec3};
use grid4d_geom::{
    cloner,
    deformers::AxisDirection,
    effector::placement_parts,
    ik,
    path::{path_point, path_rotation},
};
use grid4d_scene::{Constraint, Ik, Node, NodeId, ObjectKind, Param, Scene, Tag, Target};

use crate::CurveHandle;

/// Every object's place at a frame.
#[derive(Debug, Default)]
pub struct Poses {
    frame: f64,
    /// Where tags put objects, in the world.
    placed: HashMap<NodeId, Posed>,
    /// Joints an IK chain bends: their own matrices, in place of their keys'.
    bent: HashMap<NodeId, Mat4>,
    /// The tags in a circle: the object and the tag's place among its tags.
    waiting: Vec<(NodeId, usize)>,
    /// The IK tags, by object and place among its tags.
    chains: Vec<(NodeId, usize)>,
    work: Work,
}

/// A place tags gave an object, and what of it they decide.
#[derive(Clone, Copy, Debug, Default)]
struct Posed {
    world: Mat4,
    position: bool,
    rotation: bool,
}

/// Buffers kept from frame to frame.
#[derive(Debug, Default)]
struct Work {
    posers: Vec<Poser>,
    /// A poser's number by its object.
    index: HashMap<NodeId, usize>,
    /// Step → the step it waits for, sorted by the former.
    edges: Vec<Edge>,
    /// Where each step's edges start.
    first: Vec<usize>,
    circles: Circles,
    path: Path,
    chain: ChainWork,
}

/// An object with a tag that poses it. Its place is step `2 × number`, its
/// turn the one after.
#[derive(Clone, Copy, Debug)]
struct Poser {
    id: NodeId,
    depth: u32,
    /// How its path turns it.
    along: Option<Quat>,
}

#[derive(Clone, Copy, Debug)]
struct Edge {
    from: usize,
    to: usize,
    /// The tag that refers to another object; `None`: the object itself waits.
    tag: Option<usize>,
}

/// The last path read, in the world.
#[derive(Debug, Default)]
struct Path {
    points: Vec<Vec3>,
    lengths: Vec<f32>,
    /// Its spline, where that was, and whether it closes.
    read: Option<(NodeId, Mat4, bool)>,
}

/// An IK chain: its joints from the tag's object to the end.
#[derive(Debug, Default)]
struct ChainWork {
    joints: Vec<NodeId>,
    places: Vec<Vec3>,
    /// Their rotations in the world, before.
    turns: Vec<Quat>,
    reached: Vec<Quat>,
    scratch: ik::Scratch,
}

/// The spline `id`'s curve in its own space, with the poses worked out so far.
pub(crate) type CurveOf<'a> = dyn FnMut(&Poses, NodeId) -> Option<CurveHandle> + 'a;

impl Poses {
    /// Where the objects of `scene` are at `frame`.
    #[must_use]
    pub fn at(scene: &Scene, frame: f64) -> Self {
        let mut poses = Self::default();
        poses.evaluate(scene, frame);
        poses
    }

    /// Works out where the objects of `scene` are at `frame`, in the buffers
    /// of the time before.
    pub fn evaluate(&mut self, scene: &Scene, frame: f64) {
        self.update(scene, frame, &mut |poses, id| {
            crate::deform::path_curve(scene, id, poses).map(CurveHandle::new)
        });
    }

    /// The frame they are of.
    #[must_use]
    pub const fn frame(&self) -> f64 {
        self.frame
    }

    /// The world matrix of `id`.
    #[must_use]
    pub fn world(&self, scene: &Scene, id: NodeId) -> Mat4 {
        let mut m = Mat4::IDENTITY;
        let mut at = Some(id);
        while let Some(current) = at {
            if let Some(posed) = self.placed.get(&current) {
                return posed.world * m;
            }
            let Some(node) = scene.get(current) else { break };
            m = self.local(scene, current, node) * m;
            at = node.parent();
        }
        m
    }

    /// The world matrix of what `id` is inside (identity for objects at the
    /// top).
    #[must_use]
    pub fn parent_world(&self, scene: &Scene, id: NodeId) -> Mat4 {
        scene
            .get(id)
            .and_then(Node::parent)
            .map_or(Mat4::IDENTITY, |parent| self.world(scene, parent))
    }

    /// Where the values of `id` put it: its own transform at the frame, inside
    /// its parent where that is shown. What a tag of its own says is left out.
    #[must_use]
    pub fn own_world(&self, scene: &Scene, id: NodeId) -> Mat4 {
        let own = scene
            .get(id)
            .map_or(Mat4::IDENTITY, |node| keyed(scene, id, node, self.frame));
        self.parent_world(scene, id) * own
    }

    /// Whether a tag puts `id` elsewhere than its keys do (the objects above
    /// it aside).
    #[must_use]
    pub fn is_posed(&self, id: NodeId) -> bool {
        self.decides_position(id) || self.decides_rotation(id)
    }

    /// Whether a tag decides where `id` is.
    #[must_use]
    pub fn decides_position(&self, id: NodeId) -> bool {
        self.placed.get(&id).is_some_and(|p| p.position)
    }

    /// Whether a tag decides how `id` is turned.
    #[must_use]
    pub fn decides_rotation(&self, id: NodeId) -> bool {
        self.placed.get(&id).is_some_and(|p| p.rotation) || self.bent.contains_key(&id)
    }

    /// The objects tags pose, in no order.
    pub fn posed(&self) -> impl Iterator<Item = NodeId> + '_ {
        let placed = self.placed.keys().filter(|&&id| self.is_posed(id));
        placed
            .chain(self.bent.keys().filter(|id| !self.placed.contains_key(id)))
            .copied()
    }

    /// Whether tags pose anything at all.
    #[must_use]
    pub fn is_empty(&self) -> bool {
        self.placed.is_empty()
    }

    /// Whether tag number `tag` of `id` does nothing because it waits for
    /// itself: what it refers to moves with the object, or waits for it.
    #[must_use]
    pub fn is_waiting(&self, id: NodeId, tag: usize) -> bool {
        self.waiting.contains(&(id, tag))
    }

    /// Every IK tag there is: its object and its place among the tags.
    #[must_use]
    pub fn chains(&self) -> &[(NodeId, usize)] {
        &self.chains
    }

    /// Where the targets of `id`'s Constraint tag number `tag` have it, by
    /// their weights, and how they turn it (`None`: they do not say). What
    /// Strength makes of it is left out.
    #[must_use]
    pub fn followed(&self, scene: &Scene, id: NodeId, tag: usize) -> (Option<Vec3>, Option<Quat>) {
        match scene.get(id).map(|node| (node, node.data.tags.get(tag))) {
            Some((node, Some(Tag::Constraint(constraint)))) => (
                self.followed_place(scene, id, node, constraint),
                self.followed_turn(scene, id, node, constraint),
            ),
            _ => (None, None),
        }
    }

    /// `node`'s matrix in its parent's space: bent by an IK chain, or by its keys.
    pub(crate) fn local(&self, scene: &Scene, id: NodeId, node: &Node) -> Mat4 {
        match self.bent.get(&id) {
            Some(bent) => *bent,
            None => keyed(scene, id, node, self.frame),
        }
    }

    /// Where `id` is by a tag, if one poses it.
    pub(crate) fn placed(&self, id: NodeId) -> Option<Mat4> {
        self.placed.get(&id).map(|p| p.world)
    }

    /// Works everything out for `frame`; `curve_of` reads the paths.
    pub(crate) fn update(&mut self, scene: &Scene, frame: f64, curve_of: &mut CurveOf<'_>) {
        self.frame = frame;
        self.placed.clear();
        self.bent.clear();
        self.waiting.clear();
        self.chains.clear();
        let mut work = std::mem::take(&mut self.work);
        work.posers.clear();
        work.posers.extend(
            scene
                .iter()
                .filter(|(_, node)| node.data.tags.iter().any(Tag::poses))
                .map(|(id, _)| Poser {
                    id,
                    depth: depth(scene, id),
                    along: None,
                }),
        );
        if !work.posers.is_empty() {
            work.order(scene, frame);
            self.waiting.extend(work.waiting());
            for poser in &work.posers {
                let tags = scene.get(poser.id).map_or(&[][..], |node| &node.data.tags);
                let chains = tags.iter().enumerate().filter(|(_, tag)| matches!(tag, Tag::Ik(_)));
                self.chains.extend(chains.map(|(tag, _)| (poser.id, tag)));
            }
            for at in 0..work.circles.order.len() {
                let step = work.circles.order[at];
                if step.is_multiple_of(2) {
                    self.place(scene, step / 2, &mut work, curve_of);
                } else {
                    self.turn(scene, step / 2, &mut work);
                }
            }
        }
        self.work = work;
    }

    /// The first step of poser `number`: where it is.
    fn place(&mut self, scene: &Scene, number: usize, work: &mut Work, curve_of: &mut CurveOf<'_>) {
        let id = work.posers[number].id;
        let Some(node) = scene.get(id) else { return };
        let parent = node.parent().map_or(Mat4::IDENTITY, |p| self.world(scene, p));
        let mut posed = Posed {
            world: parent * self.local(scene, id, node),
            ..Posed::default()
        };
        let frame = self.frame;
        let value = |param| number_at(scene, id, node, param, frame);
        for (tag, setting) in node.data.tags.iter().enumerate() {
            let Tag::AlongPath(along) = setting else { continue };
            let Some(spline) = along.spline.filter(|_| !self.is_waiting(id, tag)) else {
                continue;
            };
            let along = grid4d_scene::AlongPath {
                position: value(Param::PathPosition),
                ..*along
            };
            let Some(closed) = work.path.read(self, scene, spline, curve_of) else {
                continue;
            };
            let Path { points, lengths, .. } = &work.path;
            let Some((point, tangent)) = path_point(points, closed, lengths, along.share()) else {
                continue;
            };
            posed.world.w_axis = point.extend(1.0);
            posed.position = true;
            work.posers[number].along = along
                .tangential
                .then(|| path_rotation(tangent, along.axis, along.up))
                .flatten();
        }
        for (tag, constraint) in constraints(node) {
            let strength = value(Param::ConstraintStrength(constraint.id)).clamp(0.0, 1.0);
            if strength == 0.0 || self.is_waiting(id, tag) {
                continue;
            }
            if let Some(place) = self.followed_place(scene, id, node, constraint) {
                let place = posed.world.w_axis.truncate().lerp(place, strength);
                posed.world.w_axis = place.extend(1.0);
                posed.position = true;
            }
        }
        self.placed.insert(id, posed);
    }

    /// The second step of poser `number`: how it is turned, and the chain
    /// below it.
    fn turn(&mut self, scene: &Scene, number: usize, work: &mut Work) {
        let Poser { id, along, .. } = work.posers[number];
        let (Some(node), Some(mut posed)) = (scene.get(id), self.placed.get(&id).copied()) else {
            return;
        };
        let frame = self.frame;
        let value = |param| number_at(scene, id, node, param, frame);
        if let Some(rotation) = along {
            posed.turn_to(rotation, 1.0);
        }
        for (tag, constraint) in constraints(node) {
            let strength = value(Param::ConstraintStrength(constraint.id)).clamp(0.0, 1.0);
            if strength > 0.0
                && !self.is_waiting(id, tag)
                && let Some(turn) = self.followed_turn(scene, id, node, constraint)
            {
                posed.turn_to(turn, strength);
            }
        }
        self.placed.insert(id, posed);
        for (tag, setting) in node.data.tags.iter().enumerate() {
            let Tag::Ik(chain) = setting else { continue };
            let chain = Ik {
                strength: value(Param::IkStrength).clamp(0.0, 1.0),
                ..*chain
            };
            if !self.is_waiting(id, tag)
                && let Some(rotation) = self.bend(scene, id, &chain, &mut work.chain)
            {
                posed.turn_to(rotation, chain.strength);
            }
        }
        for (tag, setting) in node.data.tags.iter().enumerate() {
            let Tag::Target(target) = setting else { continue };
            let strength = value(Param::TargetStrength).clamp(0.0, 1.0);
            if strength > 0.0
                && !self.is_waiting(id, tag)
                && let Some(rotation) = self.facing(scene, target, posed.world.w_axis.truncate())
            {
                posed.turn_to(rotation, strength);
            }
        }
        self.placed.insert(id, posed);
    }

    /// Where `constraint`'s targets have `node` (its number `id`).
    fn followed_place(&self, scene: &Scene, id: NodeId, node: &Node, constraint: &Constraint) -> Option<Vec3> {
        if !constraint.mode.places() {
            return None;
        }
        let (mut sum, mut total) = (Vec3::ZERO, 0.0);
        for (target, weight, world) in self.targets(scene, id, node, constraint) {
            sum += target.place(constraint.mode, world) * weight;
            total += weight;
        }
        (total > 0.0 && sum.is_finite()).then(|| sum / total)
    }

    /// How `constraint`'s targets turn `node`.
    fn followed_turn(&self, scene: &Scene, id: NodeId, node: &Node, constraint: &Constraint) -> Option<Quat> {
        if !constraint.mode.turns() {
            return None;
        }
        let mut mean: Option<Quat> = None;
        for (target, weight, world) in self.targets(scene, id, node, constraint) {
            let Some(turn) = target.turn(world) else { continue };
            // The same rotation has two quaternions: the one on this side.
            let side = if mean.is_some_and(|m| m.dot(turn) < 0.0) {
                -weight
            } else {
                weight
            };
            mean = Some(mean.map_or(turn * side, |m| m + turn * side));
        }
        mean.filter(|m| m.length() > 1e-6).map(Quat::normalize)
    }

    /// `constraint`'s targets that count, their weights and places.
    fn targets<'a>(
        &'a self,
        scene: &'a Scene,
        id: NodeId,
        node: &'a Node,
        constraint: &'a Constraint,
    ) -> impl Iterator<Item = (&'a grid4d_scene::ConstraintTarget, f32, Mat4)> {
        constraint.targets.iter().filter_map(move |target| {
            let object = target.object.filter(|&o| scene.contains(o))?;
            let weight = number_at(
                scene,
                id,
                node,
                Param::ConstraintWeight(constraint.id, target.id),
                self.frame,
            );
            (weight > 0.0).then(|| (target, weight, self.world(scene, object)))
        })
    }

    /// The rotation that faces `target` from `place`.
    fn facing(&self, scene: &Scene, target: &Target, place: Vec3) -> Option<Quat> {
        let at = |id: Option<NodeId>| {
            id.filter(|&id| scene.contains(id))
                .map(|id| self.world(scene, id).w_axis.truncate())
        };
        let mut forward = at(target.target)? - place;
        if !target.pitch {
            forward.y = 0.0;
        }
        let up = at(target.up).map_or(Vec3::Y, |up| up - place);
        look_rotation(forward, up).map(|rotation| match target.axis {
            AxisDirection::MinusZ => rotation,
            axis => rotation * from_axis(axis),
        })
    }

    /// Bends the chain from `root` to `ik`'s end towards its goal: the joints
    /// below the root in [`bent`](Self::bent), the root's new rotation
    /// returned (all as strong as the tag says, the root's left to the caller).
    fn bend(&mut self, scene: &Scene, root: NodeId, ik: &Ik, work: &mut ChainWork) -> Option<Quat> {
        let goal = ik.goal.filter(|&g| scene.contains(g))?;
        if ik.strength == 0.0 || !chain_of(scene, root, ik.end?, &mut work.joints) {
            return None;
        }
        work.places.clear();
        work.turns.clear();
        let mut world = self.world(scene, root);
        let mut turn = placement_parts(world).1.unwrap_or_default();
        let across = turn * Vec3::X;
        for (i, &joint) in work.joints.iter().enumerate() {
            if i > 0 {
                let local = scene.get(joint).map(|node| self.local(scene, joint, node))?;
                world *= local;
                turn = (turn * placement_parts(local).1.unwrap_or_default()).normalize();
            }
            work.places.push(world.w_axis.truncate());
            work.turns.push(turn);
        }
        let goal = self.world(scene, goal);
        let pole = ik
            .pole
            .filter(|&p| scene.contains(p))
            .map(|p| self.world(scene, p).w_axis.truncate());
        let chain = ik::Chain {
            places: &work.places,
            across,
            goal: goal.w_axis.truncate(),
            pole,
        };
        if !ik::reach(&chain, &mut work.scratch, &mut work.reached) {
            return None;
        }
        let last = work.joints.len() - 1;
        let new = |i: usize| (work.reached[i] * work.turns[i]).normalize();
        let end = placement_parts(goal).1.filter(|_| ik.turn_end);
        for (i, &joint) in work.joints.iter().enumerate().skip(1) {
            if i == last && end.is_none() {
                break; // it keeps its own turn against the last bone
            }
            let Some(node) = scene.get(joint) else { continue };
            let (scale, own, place) = placement_parts(self.local(scene, joint, node));
            let above = new(i - 1);
            let wanted = above.inverse() * end.filter(|_| i == last).unwrap_or_else(|| new(i));
            let rotation = part_way(own.unwrap_or_default(), wanted.normalize(), ik.strength);
            self.bent
                .insert(joint, Mat4::from_scale_rotation_translation(scale, rotation, place));
        }
        Some(new(0))
    }
}

impl Posed {
    /// Turns it `strength` of the way to `rotation`.
    fn turn_to(&mut self, rotation: Quat, strength: f32) {
        let (scale, own, place) = placement_parts(self.world);
        let rotation = part_way(own.unwrap_or(rotation), rotation, strength);
        self.world = Mat4::from_scale_rotation_translation(scale, rotation, place);
        self.rotation = true;
    }
}

impl Path {
    /// Reads `spline`'s curve (kept while it is the same one in the same
    /// place). Whether it closes; `None` without a curve.
    fn read(&mut self, poses: &Poses, scene: &Scene, spline: NodeId, curve_of: &mut CurveOf<'_>) -> Option<bool> {
        if !scene.contains(spline) {
            return None;
        }
        let world = poses.world(scene, spline);
        if let Some((from, at, closed)) = self.read
            && from == spline
            && at == world
        {
            return Some(closed);
        }
        self.read = None;
        let handle = curve_of(poses, spline)?;
        let (points, closed) = handle.polyline().runs().next()?;
        self.points.clear();
        self.points.extend(points.iter().map(|&p| world.transform_point3(p)));
        cloner::curve_lengths(&self.points, closed, &mut self.lengths);
        self.read = Some((spline, world, closed));
        Some(closed)
    }
}

impl Work {
    /// Puts the steps in an order in which each comes after those it waits
    /// for (in `circles.order`).
    fn order(&mut self, scene: &Scene, frame: f64) {
        let Self {
            posers,
            index,
            edges,
            first,
            circles,
            path,
            ..
        } = self;
        path.read = None;
        index.clear();
        index.extend(posers.iter().enumerate().map(|(i, p)| (p.id, i)));
        edges.clear();
        // The step that says where `id` is (`turned`: and how it is turned).
        let step_of = |id: NodeId, turned: bool| {
            let mut at = Some(id);
            while let Some(current) = at {
                if let Some(&number) = index.get(&current) {
                    // Turning an object does not move it, only what is inside.
                    return Some(2 * number + usize::from(turned || current != id));
                }
                at = scene.get(current)?.parent();
            }
            None
        };
        for (number, poser) in posers.iter().enumerate() {
            let (place, turn) = (2 * number, 2 * number + 1);
            let Some(node) = scene.get(poser.id) else { continue };
            let mut wait = |from: usize, to: Option<usize>, tag: Option<usize>| {
                edges.extend(to.map(|to| Edge { from, to, tag }));
            };
            wait(turn, Some(place), None);
            wait(place, node.parent().and_then(|p| step_of(p, true)), None);
            let there = |id: Option<NodeId>| id.filter(|&id| scene.contains(id));
            let value = |param| number_at(scene, poser.id, node, param, frame);
            for (tag, setting) in node.data.tags.iter().enumerate() {
                let tag = (tag, Some(tag));
                match setting {
                    Tag::AlongPath(along) => {
                        let Some(spline) = there(along.spline) else { continue };
                        // (A spline inside the object is a circle even when
                        // it would come out right: it moves with the object.)
                        wait(place, step_of(spline, true), tag.1);
                        if scene
                            .get(spline)
                            .is_some_and(|n| matches!(n.data.kind, ObjectKind::SplineBoolean(_)))
                        {
                            // Its curve is made of what is inside it.
                            for (inner, other) in posers.iter().enumerate() {
                                if scene.is_ancestor_of(spline, other.id) {
                                    wait(place, Some(2 * inner + 1), tag.1);
                                }
                            }
                        }
                    }
                    Tag::Constraint(constraint) => {
                        if value(Param::ConstraintStrength(constraint.id)) <= 0.0 {
                            continue;
                        }
                        for target in &constraint.targets {
                            let Some(object) = there(target.object) else { continue };
                            if value(Param::ConstraintWeight(constraint.id, target.id)) <= 0.0 {
                                continue;
                            }
                            let mode = constraint.mode;
                            if mode.places() {
                                wait(place, step_of(object, mode.turns()), tag.1);
                            }
                            if mode.turns() {
                                wait(turn, step_of(object, true), tag.1);
                            }
                        }
                    }
                    Tag::Ik(ik) => {
                        let Some(goal) = there(ik.goal).filter(|_| value(Param::IkStrength) > 0.0) else {
                            continue;
                        };
                        wait(turn, step_of(goal, ik.turn_end), tag.1);
                        wait(turn, there(ik.pole).and_then(|p| step_of(p, false)), tag.1);
                    }
                    Tag::Target(target) => {
                        let Some(aim) = there(target.target).filter(|_| value(Param::TargetStrength) > 0.0) else {
                            continue;
                        };
                        wait(turn, step_of(aim, false), tag.1);
                        wait(turn, there(target.up).and_then(|u| step_of(u, false)), tag.1);
                    }
                    _ => {}
                }
            }
        }
        edges.sort_unstable_by_key(|e| (e.from, e.to, e.tag));
        first.clear();
        let mut at = 0;
        for step in 0..=2 * posers.len() {
            while edges.get(at).is_some_and(|e| e.from < step) {
                at += 1;
            }
            first.push(at);
        }
        circles.find(edges, first);
        // Inside a circle: as if the tags in it were not there.
        circles.sort_each(|step| (posers[step / 2].depth, step % 2, step));
    }

    /// The tags whose references close a circle.
    fn waiting(&self) -> impl Iterator<Item = (NodeId, usize)> + '_ {
        self.edges.iter().filter_map(|edge| {
            let tag = edge.tag?;
            let circle = &self.circles.circle;
            (circle[edge.from] == circle[edge.to]).then_some((self.posers[edge.from / 2].id, tag))
        })
    }
}

/// The steps in the order to take them, and which of them wait for each other
/// (Tarjan's strongly connected components, without recursion).
#[derive(Debug, Default)]
struct Circles {
    order: Vec<usize>,
    /// The number of each step's circle; steps in none have one of their own.
    circle: Vec<usize>,
    /// Where each circle starts in `order`.
    starts: Vec<usize>,
    /// When each step was first reached (0: not yet), and the earliest one it
    /// leads back to.
    reached: Vec<usize>,
    lowest: Vec<usize>,
    open: Vec<usize>,
    calls: Vec<(usize, usize)>,
}

impl Circles {
    fn find(&mut self, edges: &[Edge], first: &[usize]) {
        const NONE: usize = usize::MAX;
        let count = first.len().saturating_sub(1);
        self.order.clear();
        self.starts.clear();
        self.open.clear();
        self.calls.clear();
        for (list, value) in [(&mut self.circle, NONE), (&mut self.reached, 0), (&mut self.lowest, 0)] {
            list.clear();
            list.resize(count, value);
        }
        let mut time = 0;
        for start in 0..count {
            if self.reached[start] != 0 {
                continue;
            }
            self.calls.push((start, first[start]));
            while let Some(&(step, edge)) = self.calls.last() {
                if self.reached[step] == 0 {
                    time += 1;
                    self.reached[step] = time;
                    self.lowest[step] = time;
                    self.open.push(step);
                }
                if edge < first[step + 1] {
                    if let Some(call) = self.calls.last_mut() {
                        call.1 += 1;
                    }
                    let to = edges[edge].to;
                    if self.reached[to] == 0 {
                        self.calls.push((to, first[to]));
                    } else if self.circle[to] == NONE {
                        self.lowest[step] = self.lowest[step].min(self.reached[to]);
                    }
                    continue;
                }
                self.calls.pop();
                if let Some(&(caller, _)) = self.calls.last() {
                    self.lowest[caller] = self.lowest[caller].min(self.lowest[step]);
                }
                if self.lowest[step] == self.reached[step] {
                    let number = self.starts.len();
                    self.starts.push(self.order.len());
                    while let Some(member) = self.open.pop() {
                        self.circle[member] = number;
                        self.order.push(member);
                        if member == step {
                            break;
                        }
                    }
                }
            }
        }
    }

    /// Orders the steps of each circle by `key`.
    fn sort_each<K: Ord>(&mut self, key: impl Fn(usize) -> K) {
        for i in 0..self.starts.len() {
            let end = self.starts.get(i + 1).copied().unwrap_or(self.order.len());
            self.order[self.starts[i]..end].sort_unstable_by_key(|&step| key(step));
        }
    }
}

/// `node`'s matrix in its parent's space by its keys (a layer with Animation
/// off shows its objects unanimated).
fn keyed(scene: &Scene, id: NodeId, node: &Node, frame: f64) -> Mat4 {
    if scene.animates(id) {
        node.data.transform_at(frame)
    } else {
        node.data.transform
    }
    .matrix()
}

/// A tag's number `param` at `frame`.
fn number_at(scene: &Scene, id: NodeId, node: &Node, param: Param, frame: f64) -> f32 {
    if scene.animates(id) {
        node.data.value_at(param, frame)
    } else {
        node.data.base_value(param)
    }
}

fn constraints(node: &Node) -> impl Iterator<Item = (usize, &Constraint)> {
    node.data.tags.iter().enumerate().filter_map(|(i, tag)| match tag {
        Tag::Constraint(constraint) => Some((i, constraint)),
        _ => None,
    })
}

fn depth(scene: &Scene, id: NodeId) -> u32 {
    let mut depth = 0;
    let mut at = scene.get(id).and_then(Node::parent);
    while let Some(current) = at {
        depth += 1;
        at = scene.get(current).and_then(Node::parent);
    }
    depth
}

/// Fills `out` with the objects from `root` down to `end`; `false` if `end`
/// is not below it.
fn chain_of(scene: &Scene, root: NodeId, end: NodeId, out: &mut Vec<NodeId>) -> bool {
    out.clear();
    let mut at = Some(end);
    while let Some(current) = at {
        out.push(current);
        if current == root {
            out.reverse();
            return out.len() > 1;
        }
        at = scene.get(current).and_then(Node::parent);
    }
    false
}

/// The objects an IK tag on `root` with this `end` bends, the end among them;
/// empty when `end` is not below `root`.
#[must_use]
pub fn ik_chain(scene: &Scene, root: NodeId, end: NodeId) -> Vec<NodeId> {
    let mut out = Vec::new();
    if !chain_of(scene, root, end, &mut out) {
        out.clear();
    }
    out
}

/// `strength` of the way from `from` to `to`, the short way round.
fn part_way(from: Quat, to: Quat, strength: f32) -> Quat {
    if strength >= 1.0 {
        to
    } else {
        from.slerp(to, strength).normalize()
    }
}

/// The rotation whose −Z axis points along `forward` and whose Y axis leans towards
/// `up`; `None` if `forward` has no length.
pub(crate) fn look_rotation(forward: Vec3, up: Vec3) -> Option<Quat> {
    let back = (-forward).try_normalize()?;
    // An up direction along the line of sight: fall back to another axis.
    let side = up
        .cross(back)
        .try_normalize()
        .or_else(|| Vec3::Z.cross(back).try_normalize())
        .or_else(|| Vec3::X.cross(back).try_normalize())?;
    let true_up = back.cross(side);
    Some(Quat::from_mat3(&glam::Mat3::from_cols(side, true_up, back)))
}

/// The turn that brings `axis` to −Z, where [`look_rotation`] points: about
/// the Y axis, so Y stays the top; an object that points with its Y axis has
/// its back (Z) on top.
fn from_axis(axis: AxisDirection) -> Quat {
    let vector = axis.vector();
    let top = if vector.y == 0.0 { Vec3::Y } else { Vec3::Z };
    let from = glam::Mat3::from_cols(vector, top, vector.cross(top));
    let to = glam::Mat3::from_cols(Vec3::NEG_Z, Vec3::Y, Vec3::NEG_Z.cross(Vec3::Y));
    Quat::from_mat3(&(to * from.transpose())).normalize()
}

#[cfg(test)]
mod tests {
    #![allow(clippy::unwrap_used, reason = "test code")]

    use grid4d_scene::{
        AlongPath, Axis, ConstraintMode, ConstraintTarget, Curve, Document, Joint, Key, NodeData, ObjectKindTag, Tags,
        Track, Transform,
    };

    use super::*;
    use crate::EvaluatedScene;

    fn at(place: Vec3) -> Node {
        Node::new("Null", ObjectKind::Null).with_position(place)
    }

    fn turned(place: Vec3, rotation: Vec3) -> Node {
        let mut node = at(place);
        node.data.transform.rotation = rotation;
        node
    }

    fn place(poses: &Poses, doc: &Document, id: NodeId) -> Vec3 {
        poses.world(&doc.scene, id).w_axis.truncate()
    }

    fn rotation(poses: &Poses, doc: &Document, id: NodeId) -> Quat {
        placement_parts(poses.world(&doc.scene, id)).1.unwrap()
    }

    fn data(doc: &mut Document, id: NodeId) -> &mut NodeData {
        &mut doc.scene.get_mut(id).unwrap().data
    }

    fn follow(mode: ConstraintMode, objects: &[NodeId]) -> Constraint {
        Constraint {
            mode,
            targets: (0u8..)
                .zip(objects)
                .map(|(i, &o)| ConstraintTarget::new(i, Some(o)))
                .collect(),
            ..Constraint::default()
        }
    }

    fn track(param: Param, keys: &[(f64, f32)]) -> Track {
        Track {
            param,
            curve: Curve::from_keys(keys.iter().map(|&(frame, value)| Key {
                interpolation: grid4d_scene::Interpolation::Linear,
                ..Key::new(frame, value)
            })),
        }
    }

    /// Hips 90 above the floor with a leg: thigh, shin, foot; the knee a
    /// little in front (+Z).
    struct Leg {
        doc: Document,
        hips: NodeId,
        thigh: NodeId,
        shin: NodeId,
        foot: NodeId,
        goal: NodeId,
        pole: NodeId,
    }

    impl Leg {
        fn new() -> Self {
            let mut doc = Document::new("leg");
            let goal = doc.scene.insert(at(Vec3::new(10.0, 8.0, 0.0)));
            let pole = doc.scene.insert(at(Vec3::new(10.0, 50.0, 100.0)));
            let hips = doc.scene.insert(at(Vec3::new(0.0, 90.0, 0.0)));
            let joint = |place| {
                let mut node = at(place);
                node.data.kind = ObjectKind::Joint(Joint::default());
                node
            };
            let thigh = doc.scene.insert_child(hips, joint(Vec3::new(10.0, -5.0, 0.0))).unwrap();
            let shin = doc
                .scene
                .insert_child(thigh, joint(Vec3::new(0.0, -40.0, 3.0)))
                .unwrap();
            let foot = doc
                .scene
                .insert_child(shin, joint(Vec3::new(0.0, -37.0, -3.0)))
                .unwrap();
            data(&mut doc, thigh).tags = vec![Tag::Ik(Ik {
                end: Some(foot),
                goal: Some(goal),
                pole: Some(pole),
                ..Ik::default()
            })];
            Self {
                doc,
                hips,
                thigh,
                shin,
                foot,
                goal,
                pole,
            }
        }

        fn poses(&self) -> Poses {
            Poses::at(&self.doc.scene, 0.0)
        }

        fn ik(&mut self) -> &mut Ik {
            let thigh = self.thigh;
            match &mut data(&mut self.doc, thigh).tags[0] {
                Tag::Ik(ik) => ik,
                other => panic!("{other:?}"),
            }
        }
    }

    #[test]
    fn without_tags_everything_is_where_its_keys_put_it() {
        let mut doc = Document::with_demo_scene();
        let ids: Vec<NodeId> = doc.scene.iter().map(|(id, _)| id).collect();
        for (i, &id) in ids.iter().enumerate() {
            data(&mut doc, id).tracks = vec![track(Param::Rotation(Axis::X), &[(0.0, 0.0), (10.0, i as f32)])];
        }
        let poses = Poses::at(&doc.scene, 4.0);
        assert!(poses.is_empty());
        for id in ids {
            assert_eq!(poses.world(&doc.scene, id), doc.scene.world_matrix_at(id, 4.0));
            assert!(!poses.is_posed(id));
        }
    }

    #[test]
    fn the_feet_stay_on_the_floor_while_the_hips_go_down() {
        let mut leg = Leg::new();
        // The goal stands where the foot is: nothing moves.
        let poses = leg.poses();
        for id in [leg.thigh, leg.shin, leg.foot] {
            let own = leg.doc.scene.world_matrix(id);
            assert!(poses.world(&leg.doc.scene, id).abs_diff_eq(own, 2e-3), "{own}");
        }
        for down in [0.0, 10.0, 30.0, 60.0] {
            let hips = leg.hips;
            data(&mut leg.doc, hips).transform.position.y = 90.0 - down;
            let poses = leg.poses();
            let [thigh, knee, foot] = [leg.thigh, leg.shin, leg.foot].map(|id| place(&poses, &leg.doc, id));
            assert!(foot.abs_diff_eq(Vec3::new(10.0, 8.0, 0.0), 1e-2), "{down}: {foot}");
            assert!(thigh.abs_diff_eq(Vec3::new(10.0, 85.0 - down, 0.0), 1e-3));
            assert!((thigh.distance(knee) - Vec3::new(0.0, 40.0, 3.0).length()).abs() < 1e-2);
            assert!(
                knee.z > 2.0 && (knee.x - 10.0).abs() < 1e-2,
                "the knee points forward: {knee}"
            );
            assert!(poses.decides_rotation(leg.thigh) && poses.decides_rotation(leg.shin));
            assert!(!poses.decides_position(leg.thigh) && !poses.is_posed(leg.hips));
            // The foot stays flat, as the goal is.
            assert!(rotation(&poses, &leg.doc, leg.foot).angle_between(Quat::IDENTITY) < 1e-3);
        }
        // The document keeps the pose it was given.
        assert_eq!(leg.doc.scene.get(leg.shin).unwrap().data.transform.rotation, Vec3::ZERO);
    }

    #[test]
    fn strength_poles_and_the_ends_turn() {
        let mut leg = Leg::new();
        let hips = leg.hips;
        data(&mut leg.doc, hips).transform.position.y = 60.0;
        let own = leg.doc.scene.world_matrix(leg.foot).w_axis.truncate();
        let full = place(&leg.poses(), &leg.doc, leg.foot);
        leg.ik().strength = 0.5;
        let half = place(&leg.poses(), &leg.doc, leg.foot);
        assert!(own.y < half.y && half.y < full.y, "{own} {half} {full}");
        leg.ik().strength = 0.0;
        let poses = leg.poses();
        assert_eq!(place(&poses, &leg.doc, leg.foot), own);
        assert!(!poses.is_posed(leg.shin));

        // The pole behind: the knee bends the other way.
        *leg.ik() = Ik {
            strength: 1.0,
            ..*leg.ik()
        };
        let pole = leg.pole;
        data(&mut leg.doc, pole).transform.position.z = -100.0;
        assert!(place(&leg.poses(), &leg.doc, leg.shin).z < -2.0);
        // None: as it is bent already.
        leg.ik().pole = None;
        assert!(place(&leg.poses(), &leg.doc, leg.shin).z > 2.0);

        // A turned goal turns the foot, or does not.
        let goal = leg.goal;
        data(&mut leg.doc, goal).transform.rotation = Vec3::new(0.6, 0.0, 0.0);
        let turned = rotation(&leg.poses(), &leg.doc, leg.foot);
        assert!(turned.angle_between(Quat::from_rotation_y(0.6)) < 1e-3);
        leg.ik().turn_end = false;
        let poses = leg.poses();
        let local = poses.world(&leg.doc.scene, leg.shin).inverse() * poses.world(&leg.doc.scene, leg.foot);
        let own = leg.doc.scene.get(leg.foot).unwrap().data.transform.matrix();
        assert!(local.abs_diff_eq(own, 1e-3), "it keeps its turn against the shin");
        assert!(!poses.is_posed(leg.foot));
        assert!(place(&poses, &leg.doc, leg.foot).abs_diff_eq(Vec3::new(10.0, 8.0, 0.0), 1e-2));

        // An end elsewhere, or none: no chain.
        for end in [None, Some(leg.hips), Some(leg.goal), Some(leg.thigh)] {
            leg.ik().end = end;
            assert!(!leg.poses().is_posed(leg.thigh), "{end:?}");
        }
        assert_eq!(
            ik_chain(&leg.doc.scene, leg.thigh, leg.foot),
            [leg.thigh, leg.shin, leg.foot]
        );
        assert!(ik_chain(&leg.doc.scene, leg.shin, leg.thigh).is_empty());
    }

    #[test]
    fn a_skin_a_cup_and_a_camera_follow_the_leg_wherever_they_are_listed() {
        let mut leg = Leg::new();
        let hips = leg.hips;
        data(&mut leg.doc, hips).transform.position.y = 60.0;
        let toes = leg
            .doc
            .scene
            .insert_child(leg.foot, at(Vec3::new(0.0, -5.0, 12.0)))
            .unwrap();
        // Both listed before and after the leg: neither order matters.
        let mut riders = Vec::new();
        for first in [true, false] {
            let index = if first { 0 } else { usize::MAX };
            let cup = leg.doc.scene.insert_at(None, index, at(Vec3::splat(3.0))).unwrap();
            data(&mut leg.doc, cup).tags = vec![Tag::Constraint(follow(ConstraintMode::Parent, &[toes]))];
            let camera = leg
                .doc
                .scene
                .insert_at(None, index, at(Vec3::new(200.0, 50.0, 0.0)))
                .unwrap();
            data(&mut leg.doc, camera).tags = vec![Tag::Target(Target {
                target: Some(cup),
                ..Target::default()
            })];
            riders.push((cup, camera));
        }
        let mut eval = EvaluatedScene::new();
        eval.update(&leg.doc.scene);
        let shown = |id| eval.nodes().iter().find(|n| n.id == id).unwrap().world;
        for (cup, camera) in riders {
            assert!(shown(cup).abs_diff_eq(shown(toes), 1e-3));
            assert!(shown(cup).w_axis.y < 5.0, "with the foot, not where the keys have it");
            let to_cup = (shown(cup).w_axis - shown(camera).w_axis).truncate().normalize();
            let forward = shown(camera).transform_vector3(Vec3::NEG_Z);
            assert!(forward.abs_diff_eq(to_cup, 1e-4));
        }
        for node in eval.nodes() {
            let same = eval.poses().world(&leg.doc.scene, node.id);
            assert!(node.world.abs_diff_eq(same, 1e-3));
        }
    }

    #[test]
    fn constraints_follow_in_their_three_ways() {
        let mut doc = Document::new("constraints");
        let parent = doc
            .scene
            .insert(turned(Vec3::new(50.0, 0.0, 0.0), Vec3::new(0.0, 0.0, 0.4)));
        let target = doc.scene.insert_child(parent, at(Vec3::new(0.0, 20.0, 0.0))).unwrap();
        let mut own = turned(Vec3::new(-30.0, 10.0, 5.0), Vec3::new(0.3, 0.2, 0.0));
        own.data.transform.scale = Vec3::new(1.0, 2.0, 3.0);
        let object = doc.scene.insert(own);
        let start = doc.scene.world_matrix(object);
        let was = doc.scene.world_matrix(target);
        for mode in ConstraintMode::ALL {
            data(&mut doc, parent).transform = Transform {
                position: Vec3::new(50.0, 0.0, 0.0),
                rotation: Vec3::new(0.0, 0.0, 0.4),
                ..Transform::IDENTITY
            };
            let mut constraint = follow(mode, &[target]);
            constraint.targets[0].keep(mode, start, was);
            data(&mut doc, object).tags = vec![Tag::Constraint(constraint)];
            let poses = Poses::at(&doc.scene, 0.0);
            assert!(
                poses.world(&doc.scene, object).abs_diff_eq(start, 1e-3),
                "{mode:?}: it stays"
            );
            assert_eq!(poses.decides_position(object), mode.places());
            assert_eq!(poses.decides_rotation(object), mode.turns());

            data(&mut doc, parent).transform = Transform {
                position: Vec3::new(0.0, 7.0, 0.0),
                rotation: Vec3::new(1.0, 0.0, 0.4),
                ..Transform::IDENTITY
            };
            let now = doc.scene.world_matrix(target);
            let world = Poses::at(&doc.scene, 0.0).world(&doc.scene, object);
            let (scale, turn, at) = placement_parts(world);
            assert!(scale.abs_diff_eq(Vec3::new(1.0, 2.0, 3.0), 1e-3), "its own size");
            // As a child of the target would move.
            let child = now * was.inverse() * start;
            let expected = match mode {
                ConstraintMode::Parent => child.w_axis.truncate(),
                ConstraintMode::Position => (start.w_axis + now.w_axis - was.w_axis).truncate(),
                ConstraintMode::Rotation => start.w_axis.truncate(),
            };
            assert!(at.abs_diff_eq(expected, 1e-3), "{mode:?}: {at}, not {expected}");
            let expected = placement_parts(if mode.turns() { child } else { start }).1.unwrap();
            assert!(turn.unwrap().angle_between(expected) < 2e-3, "{mode:?}");
        }
    }

    #[test]
    fn weights_share_an_object_between_targets_and_can_be_animated() {
        let mut doc = Document::new("two hands");
        let left = doc.scene.insert(at(Vec3::new(-100.0, 0.0, 0.0)));
        let right = doc
            .scene
            .insert(turned(Vec3::new(100.0, 0.0, 0.0), Vec3::new(1.0, 0.0, 0.0)));
        let ball = doc.scene.insert(at(Vec3::new(0.0, 60.0, 0.0)));
        let constraint = follow(ConstraintMode::Parent, &[left, right]);
        let node = data(&mut doc, ball);
        node.tags = vec![Tag::Constraint(constraint)];
        node.tracks = vec![
            track(Param::ConstraintWeight(0, 0), &[(0.0, 1.0), (10.0, 1.0), (20.0, 0.0)]),
            track(Param::ConstraintWeight(0, 1), &[(0.0, 0.0), (10.0, 0.0), (20.0, 1.0)]),
            track(Param::ConstraintStrength(0), &[(20.0, 1.0), (30.0, 0.0)]),
        ];
        let x = |frame| {
            let poses = Poses::at(&doc.scene, frame);
            let heading = rotation(&poses, &doc, ball).angle_between(Quat::IDENTITY);
            (place(&poses, &doc, ball), heading)
        };
        for (frame, wanted, heading) in [
            (0.0, Vec3::new(-100.0, 0.0, 0.0), 0.0),
            (15.0, Vec3::ZERO, 0.5),
            (20.0, Vec3::new(100.0, 0.0, 0.0), 1.0),
            (25.0, Vec3::new(50.0, 30.0, 0.0), 0.5),
            (30.0, Vec3::new(0.0, 60.0, 0.0), 0.0),
        ] {
            let (at, turn) = x(frame);
            assert!(at.abs_diff_eq(wanted, 1e-3), "{frame}: {at}");
            assert!((turn - heading).abs() < 1e-3, "{frame}: {turn}");
        }
        // No weight at all: it is where its keys put it.
        data(&mut doc, ball).tracks.clear();
        if let Tag::Constraint(c) = &mut data(&mut doc, ball).tags[0] {
            c.targets.iter_mut().for_each(|t| t.weight = 0.0);
        }
        assert!(!Poses::at(&doc.scene, 0.0).is_posed(ball));
    }

    #[test]
    fn any_axis_can_face_the_target_and_part_of_the_way() {
        let mut doc = Document::new("aim");
        let target = doc.scene.insert(at(Vec3::new(30.0, 40.0, -50.0)));
        let object = doc
            .scene
            .insert(turned(Vec3::new(1.0, 2.0, 3.0), Vec3::new(0.3, 0.0, 0.0)));
        let to = (Vec3::new(30.0, 40.0, -50.0) - Vec3::new(1.0, 2.0, 3.0)).normalize();
        let aim = |axis, strength| {
            Tag::Target(Target {
                target: Some(target),
                axis,
                strength,
                ..Target::default()
            })
        };
        for axis in AxisDirection::ALL {
            data(&mut doc, object).tags = vec![aim(axis, 1.0)];
            let turn = rotation(&Poses::at(&doc.scene, 0.0), &doc, object);
            assert!((turn * axis.vector()).abs_diff_eq(to, 1e-4), "{axis:?}");
            // Upright, as far as it can be.
            let top = if matches!(axis, AxisDirection::PlusY | AxisDirection::MinusY) {
                Vec3::Z
            } else {
                Vec3::Y
            };
            let up = turn * top;
            assert!(up.y > 0.5 && up.cross(Vec3::Y).cross(to).dot(up).abs() < 1.0);
            assert!((turn * axis.vector().cross(top)).y.abs() < 1e-4, "{axis:?} is level");
        }
        let own = Quat::from_rotation_y(0.3);
        data(&mut doc, object).tags = vec![aim(AxisDirection::MinusZ, 0.25)];
        let part = rotation(&Poses::at(&doc.scene, 0.0), &doc, object);
        data(&mut doc, object).tags = vec![aim(AxisDirection::MinusZ, 1.0)];
        let all = rotation(&Poses::at(&doc.scene, 0.0), &doc, object);
        assert!((own.angle_between(part) - 0.25 * own.angle_between(all)).abs() < 1e-3);
    }

    #[test]
    fn two_that_look_at_each_other_are_no_circle_and_two_that_follow_each_other_are() {
        let mut doc = Document::new("circles");
        let a = doc.scene.insert(at(Vec3::new(10.0, 0.0, 0.0)));
        let b = doc.scene.insert(at(Vec3::new(0.0, 0.0, 20.0)));
        let aim = |target| {
            Tag::Target(Target {
                target: Some(target),
                ..Target::default()
            })
        };
        data(&mut doc, a).tags = vec![aim(b)];
        data(&mut doc, b).tags = vec![aim(a)];
        let poses = Poses::at(&doc.scene, 0.0);
        let forward = |poses: &Poses, doc: &Document, id| rotation(poses, doc, id) * Vec3::NEG_Z;
        assert!(forward(&poses, &doc, a).abs_diff_eq(-forward(&poses, &doc, b), 1e-4));
        assert!(!poses.is_waiting(a, 0) && !poses.is_waiting(b, 0));

        // Following each other: both stay, and say so. What else they carry
        // still works, and so does what follows one of them.
        data(&mut doc, a).tags = vec![aim(b), Tag::Constraint(follow(ConstraintMode::Position, &[b]))];
        data(&mut doc, b).tags = vec![Tag::Constraint(follow(ConstraintMode::Position, &[a]))];
        let c = doc.scene.insert_at(None, 0, at(Vec3::ZERO)).unwrap();
        data(&mut doc, c).tags = vec![Tag::Constraint(follow(ConstraintMode::Position, &[a]))];
        let poses = Poses::at(&doc.scene, 0.0);
        assert!(poses.is_waiting(a, 1) && poses.is_waiting(b, 0));
        assert!(!poses.is_waiting(a, 0) && !poses.is_waiting(c, 0));
        assert_eq!(place(&poses, &doc, a), Vec3::new(10.0, 0.0, 0.0));
        assert_eq!(place(&poses, &doc, b), Vec3::new(0.0, 0.0, 20.0));
        assert_eq!(place(&poses, &doc, c), Vec3::new(10.0, 0.0, 0.0));
        let to = (Vec3::new(0.0, 0.0, 20.0) - Vec3::new(10.0, 0.0, 0.0)).normalize();
        assert!(
            forward(&poses, &doc, a).abs_diff_eq(to, 1e-4),
            "it still faces the other"
        );
        // A strength of 0 opens the circle.
        if let Tag::Constraint(constraint) = &mut data(&mut doc, b).tags[0] {
            constraint.strength = 0.0;
        }
        let poses = Poses::at(&doc.scene, 0.0);
        assert!(!poses.is_waiting(a, 1));
        assert_eq!(place(&poses, &doc, a), Vec3::new(0.0, 0.0, 20.0));

        // Something inside the object moves with it.
        let inside = doc.scene.insert_child(c, at(Vec3::X)).unwrap();
        for tag in [
            aim(inside),
            Tag::Constraint(follow(ConstraintMode::Rotation, &[inside])),
            Tag::Constraint(follow(ConstraintMode::Parent, &[c])),
        ] {
            data(&mut doc, c).tags = vec![tag.clone()];
            let poses = Poses::at(&doc.scene, 0.0);
            assert!(poses.is_waiting(c, 0), "{tag:?}");
            assert!(!poses.is_posed(c));
        }
    }

    #[test]
    fn a_goal_the_chain_moves_is_a_circle() {
        let mut leg = Leg::new();
        let (foot, hips) = (leg.foot, leg.hips);
        let inside = leg.doc.scene.insert_child(foot, at(Vec3::X)).unwrap();
        leg.ik().goal = Some(inside);
        let poses = leg.poses();
        assert!(poses.is_waiting(leg.thigh, 0) && !poses.is_posed(leg.thigh));
        // One beside the leg, under the same hips, is none.
        let beside = leg
            .doc
            .scene
            .insert_child(hips, at(Vec3::new(10.0, -60.0, 10.0)))
            .unwrap();
        leg.ik().goal = Some(beside);
        let poses = leg.poses();
        assert!(!poses.is_waiting(leg.thigh, 0));
        assert!(place(&poses, &leg.doc, foot).abs_diff_eq(Vec3::new(10.0, 30.0, 10.0), 1e-2));
    }

    #[test]
    fn paths_that_move_and_long_rows_of_followers_come_out_in_order() {
        use grid4d_geom::spline::{Interpolation, Spline, SplineType};
        let mut doc = Document::new("row");
        // Each follows the one listed after it; the last rides a path that
        // itself follows a Null.
        let row: Vec<NodeId> = (0..200).map(|_| doc.scene.insert(at(Vec3::ZERO))).collect();
        for pair in row.windows(2) {
            let mut constraint = follow(ConstraintMode::Position, &[pair[1]]);
            constraint.targets[0].offset_position = Vec3::Y;
            data(&mut doc, pair[0]).tags = vec![Tag::Constraint(constraint)];
        }
        let points = vec![Vec3::ZERO, Vec3::X * 100.0];
        let path = doc.scene.insert(Node::new(
            "Path",
            ObjectKind::Spline {
                spline: grid4d_scene::SplineHandle::new(Spline::new(SplineType::Linear, points, false)),
                interpolation: Interpolation::default(),
                components: grid4d_scene::Components::default(),
            },
        ));
        let leader = doc.scene.insert(at(Vec3::Z * 30.0));
        data(&mut doc, path).tags = vec![Tag::Constraint(follow(ConstraintMode::Position, &[leader]))];
        data(&mut doc, row[199]).tags = vec![Tag::AlongPath(AlongPath {
            spline: Some(path),
            position: 0.5,
            ..AlongPath::default()
        })];
        let poses = Poses::at(&doc.scene, 0.0);
        let first = place(&poses, &doc, row[0]);
        assert!(first.abs_diff_eq(Vec3::new(50.0, 199.0, 30.0), 1e-2), "{first}");
        // The whole row in a circle: nothing moves, however long it is.
        data(&mut doc, leader).tags = vec![Tag::Constraint(follow(ConstraintMode::Position, &[row[0]]))];
        let poses = Poses::at(&doc.scene, 0.0);
        assert!(row.iter().all(|&id| poses.is_waiting(id, 0) && !poses.is_posed(id)));
    }

    #[test]
    fn a_path_a_spline_boolean_makes_is_read_with_what_moves_inside_it() {
        let mut doc = Document::new("boolean path");
        let leader = doc.scene.insert(at(Vec3::new(0.0, 0.0, 40.0)));
        let rider = doc.scene.insert(at(Vec3::ZERO));
        let boolean = doc
            .scene
            .insert(Node::new("Path", ObjectKindTag::SplineBoolean.default_kind()));
        let mut circle = Node::new("Circle", ObjectKindTag::Circle.default_kind());
        circle.data.tags = vec![Tag::Constraint(follow(ConstraintMode::Position, &[leader]))];
        doc.scene.insert_child(boolean, circle).unwrap();
        data(&mut doc, rider).tags = vec![Tag::AlongPath(AlongPath {
            spline: Some(boolean),
            ..AlongPath::default()
        })];
        let still = place(&Poses::at(&doc.scene, 0.0), &doc, rider);
        data(&mut doc, leader).transform.position = Vec3::new(25.0, 0.0, 40.0);
        let mut eval = EvaluatedScene::new();
        eval.update(&doc.scene);
        let moved = place(eval.poses(), &doc, rider);
        assert!(moved.abs_diff_eq(still + Vec3::X * 25.0, 0.1), "{still} {moved}");
        assert!(data(&mut doc, rider).tags.along_path().is_some());
        // The same curve is kept while nothing changes.
        let curve = eval.nodes().iter().find(|n| n.id == boolean).unwrap().pick;
        data(&mut doc, leader).name = "Other".to_owned();
        eval.update(&doc.scene);
        assert_eq!(eval.nodes().iter().find(|n| n.id == boolean).unwrap().pick, curve);
    }

    #[test]
    fn a_hidden_skeleton_still_moves_what_is_shown() {
        let mut leg = Leg::new();
        let (hips, goal) = (leg.hips, leg.goal);
        data(&mut leg.doc, goal).tracks = vec![track(Param::Position(Axis::Y), &[(0.0, 8.0), (10.0, 40.0)])];
        data(&mut leg.doc, goal).visible_in_editor = false;
        data(&mut leg.doc, hips).visible_in_editor = false;
        let shoe = leg.doc.scene.insert(at(Vec3::ZERO));
        data(&mut leg.doc, shoe).tags = vec![Tag::Constraint(follow(ConstraintMode::Position, &[leg.foot]))];
        let mut eval = EvaluatedScene::new();
        let mut height = |frame| {
            eval.set_frame(frame);
            eval.update(&leg.doc.scene);
            eval.nodes().iter().find(|n| n.id == shoe).unwrap().world.w_axis.y
        };
        assert!((height(0.0) - 8.0).abs() < 1e-2);
        assert!(
            (height(10.0) - 40.0).abs() < 1e-2,
            "a new frame, though nothing shown has keys"
        );
    }
}
