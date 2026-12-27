//! Binding meshes to joints (`docs/reference/deformer-skin.md`): which
//! objects take part, finding their weights — large meshes on a thread of
//! their own —, and the poses a bound mesh and its joints were in. The
//! arithmetic is in `grid4d_geom::skin_weights`.

use std::{
    collections::{HashMap, HashSet},
    sync::{
        Arc,
        atomic::{AtomicBool, AtomicU32, Ordering},
    },
    thread::JoinHandle,
};

use glam::{Mat4, Vec3};
use grid4d_eval::joint_above;
use grid4d_geom::{
    PolyMesh,
    chunked::Chunked,
    ops,
    skin::{self, Method},
    skin_weights::{self, Bone, Finding, Options},
};
use grid4d_scene::{
    Document, Influence, MeshHandle, NodeData, NodeId, ObjectKind, ObjectKindTag, Scene, SceneEdit, Skin, Tag, TagKind,
    Tags, Transform, Weights,
};

use crate::{
    EditorState,
    file::Alert,
    i18n::{key, tr, trf},
    keys::Keying,
    skeleton::{Done, Steps, is_joint, joints_in},
};

/// How Bind to Joints… finds the weights.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum WeightsFrom {
    #[default]
    Automatic,
    Nearest,
    /// Only the joints are listed.
    None,
}

impl WeightsFrom {
    pub const ALL: [Self; 3] = [Self::Automatic, Self::Nearest, Self::None];

    #[must_use]
    pub const fn label(self) -> &'static str {
        match self {
            Self::Automatic => key("Automatic"),
            Self::Nearest => key("Nearest Bone"),
            Self::None => key("None"),
        }
    }

    #[must_use]
    pub const fn hint(self) -> &'static str {
        match self {
            Self::Automatic => key("Mixed where bones meet: for skin and cloth"),
            Self::Nearest => key("Every point follows one joint: for stiff parts"),
            Self::None => key("Only lists the joints: the points stay with the mesh"),
        }
    }
}

/// The dialog's settings.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct BindSettings {
    pub weights: WeightsFrom,
    pub joints_per_point: usize,
}

impl Default for BindSettings {
    fn default() -> Self {
        Self {
            weights: WeightsFrom::default(),
            joints_per_point: Options::default().joints_per_point,
        }
    }
}

/// What the dialog is open for.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Purpose {
    /// The selected meshes to the selected joints.
    Bind,
    /// New weights for the joints of this mesh's Weights tag.
    Calculate(NodeId),
}

impl Purpose {
    pub(crate) const fn label(self) -> &'static str {
        match self {
            Self::Bind => key("Bind to Joints"),
            Self::Calculate(_) => key("Calculate Weights"),
        }
    }
}

/// The dialog, and the weights being found.
#[derive(Debug, Default)]
pub struct Binding {
    pub settings: BindSettings,
    pub(crate) open: Option<Purpose>,
    job: Option<Job>,
}

#[derive(Debug, Default)]
struct Control {
    cancel: AtomicBool,
    /// Thousandths.
    progress: AtomicU32,
}

/// The weights of every part, by joint.
type Found = Vec<Vec<Chunked<f32>>>;

#[derive(Debug)]
struct Job {
    purpose: Purpose,
    parts: Vec<Part>,
    control: Arc<Control>,
    worker: JoinHandle<Option<Found>>,
}

/// One mesh about to be bound.
#[derive(Clone, Debug)]
struct Part {
    node: NodeId,
    /// As it was: the result is for this alone.
    input: NodeData,
    /// The same as a polygon object.
    data: NodeData,
    mesh: MeshHandle,
    /// From its own space into the world.
    world: Mat4,
    joints: Vec<(Option<NodeId>, Mat4)>,
    /// Those whose locks stay (new weights are found for them too).
    locked: Vec<bool>,
    bones: Vec<Bone>,
}

/// Meshes with fewer points are done at once.
const AT_ONCE: usize = 5_000;

const NOTHING: &str = key("Select one or more meshes and at least one joint.");
const TOO_MANY: &str = key("A mesh can be bound to at most 4096 joints.");
const UNBOUND: &str = key("The tag names no joint that is still in the scene.");
const STALE: &str = key("The mesh changed meanwhile. Start again.");
const FAILED: &str = key("The weights could not be found.");

impl Drop for Binding {
    fn drop(&mut self) {
        self.cancel();
    }
}

impl Binding {
    /// How far the weights are, and whether they are done; `None`: none are
    /// being found.
    pub(crate) fn progress(&self) -> Option<(f32, bool)> {
        self.job.as_ref().map(|job| {
            let thousandths = job.control.progress.load(Ordering::Relaxed);
            (thousandths as f32 / 1000.0, job.worker.is_finished())
        })
    }

    /// Closes the dialog and stops what it started.
    pub(crate) fn cancel(&mut self) {
        if let Some(job) = self.job.take() {
            job.control.cancel.store(true, Ordering::Relaxed);
        }
        self.open = None;
    }
}

/// `data` as a polygon object: itself, or a primitive made editable.
fn as_mesh(data: &NodeData, frame: f64) -> Option<(NodeData, MeshHandle)> {
    if let ObjectKind::Polygon { mesh, .. } = &data.kind {
        return Some((data.clone(), mesh.clone()));
    }
    let mesh = MeshHandle::new(grid4d_eval::editable_mesh(&data.kind_at(frame))?);
    let mut data = data.clone();
    data.kind = ObjectKind::polygon(mesh.clone());
    Some((crate::commands::without_lost_tracks(data), mesh))
}

fn is_mesh(kind: &ObjectKind) -> bool {
    matches!(kind, ObjectKind::Polygon { .. }) || ObjectKindTag::PRIMITIVES.contains(&kind.tag())
}

/// The meshes of `selection`, and what shall carry them: its joints with all
/// those below them, the joints inside other objects, else those objects
/// themselves.
fn sorted(scene: &Scene, selection: &[NodeId]) -> (Vec<NodeId>, Vec<NodeId>) {
    let (mut meshes, mut joints) = (Vec::new(), Vec::new());
    let mut seen = HashSet::new();
    for &id in selection {
        let Some(node) = scene.get(id) else { continue };
        if is_mesh(&node.data.kind) {
            meshes.push(id);
            continue;
        }
        let inside = joints_in(scene, &[id]);
        let all = if inside.is_empty() { vec![id] } else { inside };
        joints.extend(all.into_iter().filter(|&id| seen.insert(id)));
    }
    (meshes, joints)
}

/// Whether Bind to Joints… has something to do with `selection`.
#[must_use]
pub fn can_bind(scene: &Scene, selection: &[NodeId]) -> bool {
    let (meshes, joints) = sorted(scene, selection);
    !meshes.is_empty() && !joints.is_empty()
}

/// The bones of `joints` (by their number in the list), each joint at the
/// place `at` gives: from a joint to every one directly below it, the
/// upper's. Joints with no other one near them, and other objects, are a bone
/// of no length.
fn bones(scene: &Scene, joints: &[Option<NodeId>], at: impl Fn(usize) -> Vec3) -> Vec<Bone> {
    let number = |id: NodeId| joints.iter().position(|&j| j == Some(id));
    let mut bones = Vec::new();
    let mut joined = vec![false; joints.len()];
    for (i, id) in joints.iter().enumerate() {
        let above = id
            .filter(|&id| is_joint(scene, id))
            .and_then(|id| joint_above(scene, id));
        if let Some(above) = above.and_then(number) {
            (joined[i], joined[above]) = (true, true);
            bones.push(Bone {
                joint: u32::try_from(above).unwrap_or(u32::MAX),
                from: at(above),
                to: at(i),
            });
        }
    }
    for (i, id) in joints.iter().enumerate().filter(|(i, _)| !joined[*i]) {
        if id.is_some() {
            bones.push(Bone {
                joint: u32::try_from(i).unwrap_or(u32::MAX),
                from: at(i),
                to: at(i),
            });
        }
    }
    bones
}

/// What `purpose` is about, or why there is nothing to do.
fn parts(doc: &Document, selection: &[NodeId], purpose: Purpose) -> Result<Vec<Part>, &'static str> {
    let (scene, frame) = (&doc.scene, f64::from(doc.time.frame()));
    let poses = crate::commands::posed(doc);
    let place = |id| poses.world(scene, id);
    match purpose {
        Purpose::Bind => {
            let (meshes, joints) = sorted(scene, selection);
            if joints.len() > Weights::MAX_INFLUENCES {
                return Err(TOO_MANY);
            }
            let parts: Vec<Part> = meshes
                .into_iter()
                .filter_map(|node| {
                    let input = scene.get(node)?.data.clone();
                    let (data, mesh) = as_mesh(&input, frame)?;
                    let world = place(node);
                    // A joint without any size cannot carry anything.
                    let joints: Vec<_> = joints
                        .iter()
                        .filter_map(|&id| Some((Some(id), Influence::bind_of(place(id), world)?)))
                        .collect();
                    let ids: Vec<_> = joints.iter().map(|j| j.0).collect();
                    let at = |i: usize| ids[i].map_or(Vec3::ZERO, |id| place(id).w_axis.truncate());
                    let bones = bones(scene, &ids, at);
                    (!joints.is_empty()).then_some(Part {
                        node,
                        input,
                        data,
                        mesh,
                        world,
                        locked: vec![false; joints.len()],
                        joints,
                        bones,
                    })
                })
                .collect();
            if parts.is_empty() { Err(NOTHING) } else { Ok(parts) }
        }
        Purpose::Calculate(node) => {
            let input = scene.get(node).ok_or(STALE)?.data.clone();
            let (data, mesh) = as_mesh(&input, frame).ok_or(STALE)?;
            let weights = input.tags.weights().ok_or(STALE)?;
            let world = place(node);
            let joints: Vec<_> = weights.influences().iter().map(|i| (i.object, i.bind)).collect();
            let there: Vec<_> = joints.iter().map(|j| j.0.filter(|&id| scene.contains(id))).collect();
            // Where they were when the mesh was bound, around its own shape.
            let at = |i: usize| (world * joints[i].1.inverse()).w_axis.truncate();
            let locked = weights.influences().iter().map(|i| i.locked).collect();
            let bones = bones(scene, &there, at);
            if bones.is_empty() {
                return Err(UNBOUND);
            }
            Ok(vec![Part {
                node,
                input,
                data,
                mesh,
                world,
                joints,
                locked,
                bones,
            }])
        }
    }
}

impl Part {
    fn find(&self, settings: BindSettings, go_on: &(dyn Fn(f32) -> bool + Sync)) -> Option<Vec<Chunked<f32>>> {
        let finding = match settings.weights {
            WeightsFrom::Automatic => Finding::Automatic,
            WeightsFrom::Nearest => Finding::Nearest,
            WeightsFrom::None => {
                let none = Chunked::filled(self.mesh.mesh().point_count(), 0.0);
                return Some(vec![none; self.joints.len()]);
            }
        };
        let options = Options {
            finding,
            joints_per_point: settings.joints_per_point,
        };
        // In the world: the mesh's own scale may be uneven.
        let points = self.mesh.mesh().points().iter();
        let placed = points.map(|p| self.world.transform_point3(*p)).collect();
        let mesh = self.mesh.mesh().with_point_vec(placed)?;
        skin_weights::find(&mesh, &self.bones, self.joints.len(), &options, go_on)
    }

    /// The object with its Weights tag (in the place of an old one).
    fn bound(mut self, found: Vec<Chunked<f32>>) -> NodeData {
        let influences = self.joints.iter().zip(&self.locked).zip(found);
        let influences = influences.map(|((&(object, bind), &locked), weights)| Influence {
            object,
            bind,
            weights,
            locked,
        });
        let tag = Tag::Weights(Weights::new(influences.collect()).into());
        match self.data.tags.tag_index(TagKind::Weights) {
            Some(index) => self.data.tags[index] = tag,
            None => self.data.tags.push(tag),
        }
        self.data
    }
}

fn find_all(parts: &[Part], settings: BindSettings, control: &Control) -> Option<Found> {
    let points = |parts: &[Part]| parts.iter().map(|p| p.mesh.mesh().point_count()).sum::<usize>();
    let all = points(parts).max(1) as f32;
    let one = |(i, part): (usize, &Part)| {
        let (before, own) = (points(&parts[..i]) as f32, points(&parts[i..=i]) as f32);
        part.find(settings, &|share| {
            let done = (before + own * share) / all * 1000.0;
            control.progress.store(done as u32, Ordering::Relaxed);
            !control.cancel.load(Ordering::Relaxed)
        })
    };
    parts.iter().enumerate().map(one).collect()
}

/// Finds the weights `purpose` asks for: small meshes are bound at once, for
/// large ones the dialog shows how far it is ([`finish`] binds them).
pub(crate) fn start(doc: &mut Document, editor: &mut EditorState, purpose: Purpose) {
    if editor.binding.job.is_some() {
        return;
    }
    editor.binding.open = None;
    let parts = match parts(doc, editor.selection.as_slice(), purpose) {
        Ok(parts) => parts,
        Err(reason) => return complain(editor, purpose, reason),
    };
    let (settings, control) = (editor.binding.settings, Arc::new(Control::default()));
    let points: usize = parts.iter().map(|p| p.mesh.mesh().point_count()).sum();
    if points <= AT_ONCE || settings.weights == WeightsFrom::None {
        let found = find_all(&parts, settings, &control);
        return apply(doc, editor, purpose, parts, found);
    }
    let (work, signal) = (parts.clone(), Arc::clone(&control));
    let worker = std::thread::Builder::new()
        .name("weights".into())
        .spawn(move || find_all(&work, settings, &signal));
    match worker {
        Ok(worker) => {
            editor.binding.open = Some(purpose);
            editor.binding.job = Some(Job {
                purpose,
                parts,
                control,
                worker,
            });
        }
        Err(_) => complain(editor, purpose, FAILED),
    }
}

/// Binds with the weights found on the thread, once they are there.
pub(crate) fn finish(doc: &mut Document, editor: &mut EditorState) {
    if !editor.binding.job.as_ref().is_some_and(|job| job.worker.is_finished()) {
        return;
    }
    let Some(job) = editor.binding.job.take() else { return };
    editor.binding.open = None;
    let found = job.worker.join().ok().flatten();
    apply(doc, editor, job.purpose, job.parts, found);
}

fn complain(editor: &mut EditorState, purpose: Purpose, reason: &'static str) {
    editor.file.alert = Some(Alert {
        title: purpose.label(),
        message: tr(reason).to_owned(),
    });
}

fn apply(doc: &mut Document, editor: &mut EditorState, purpose: Purpose, parts: Vec<Part>, found: Option<Found>) {
    let Some(found) = found.filter(|found| found.len() == parts.len()) else {
        return complain(editor, purpose, FAILED);
    };
    if parts
        .iter()
        .any(|part| doc.scene.get(part.node).is_none_or(|node| node.data != part.input))
    {
        return complain(editor, purpose, STALE);
    }
    // One Skin for all: a mesh inside another one of them is reached by its.
    let mut reached: HashSet<NodeId> = HashSet::new();
    let mut edits = Vec::new();
    let mut skins = Vec::new();
    for (part, found) in parts.into_iter().zip(found) {
        let id = part.node;
        if purpose == Purpose::Bind && !has_skin(&doc.scene, id) {
            skins.push(id);
            reached.insert(id);
        }
        edits.push(SceneEdit::SetData {
            id,
            data: part.bound(found),
        });
    }
    for id in skins {
        if ancestors(&doc.scene, id).skip(1).any(|above| reached.contains(&above)) {
            continue;
        }
        let mut data = NodeData::new(
            doc.scene.unique_name(ObjectKindTag::Skin.label()),
            ObjectKind::Skin(Skin {
                method: Method::default(),
            }),
        );
        data.display_color = crate::commands::DEFORMER_COLOR;
        edits.push(SceneEdit::Insert {
            parent: Some(id),
            index: usize::MAX,
            data,
        });
    }
    crate::commands::commit(doc, editor, purpose.label(), edits, |_, _| {});
}

fn ancestors(scene: &Scene, id: NodeId) -> impl Iterator<Item = NodeId> + '_ {
    std::iter::successors(Some(id), |&id| scene.get(id).and_then(grid4d_scene::Node::parent))
}

/// Whether a Skin (switched on or not) is there for `id`: its child, or one
/// of an object above it.
fn has_skin(scene: &Scene, id: NodeId) -> bool {
    ancestors(scene, id).any(|at| {
        let mut children = scene.children(at).iter().filter_map(|&c| scene.get(c));
        children.any(|c| matches!(c.data.kind, ObjectKind::Skin(_)))
    })
}

/// Set Bind Pose: the present places of the joints and of the mesh become
/// those it was bound in.
pub(crate) fn set_bind_pose(doc: &mut Document, editor: &mut EditorState, node: NodeId) {
    let scene = &doc.scene;
    let Some(data) = scene.get(node).map(|n| &n.data) else {
        return;
    };
    let poses = crate::commands::posed(doc);
    let world = poses.world(scene, node);
    let mut data = data.clone();
    let mut changed = false;
    for tag in &mut data.tags {
        let Tag::Weights(weights) = tag else { continue };
        let mut new = (**weights).clone();
        for influence in new.influences_mut() {
            let joint = influence.object.filter(|&id| scene.contains(id));
            let bind = joint.and_then(|id| Influence::bind_of(poses.world(scene, id), world));
            if let Some(bind) = bind.filter(|bind| *bind != influence.bind) {
                influence.bind = bind;
                changed = true;
            }
        }
        *weights = Arc::new(new);
    }
    if changed {
        let edits = vec![SceneEdit::SetData { id: node, data }];
        crate::commands::commit(doc, editor, "Set Bind Pose", edits, |_, _| {});
    }
}

/// Go to Bind Pose: puts the joints back where they were around the mesh when
/// it was bound. A mesh below one of its joints goes with it: then the
/// topmost of those stays where it is.
pub(crate) fn go_to_bind_pose(doc: &mut Document, keying: Keying, node: NodeId) -> Option<Done> {
    let frame = keying.frame;
    let scene = &doc.scene;
    let weights = Arc::clone(scene.get(node)?.data.tags.weights()?);
    let bind_of = |id: NodeId| {
        weights
            .influences()
            .iter()
            .find(|i| i.object == Some(id))
            .map(|i| i.bind)
    };
    let above = ancestors(scene, node).filter_map(|id| Some((id, bind_of(id)?))).last();
    let poses = crate::commands::posed(doc);
    let around = above.map_or_else(|| poses.world(scene, node), |(id, bind)| poses.world(scene, id) * bind);
    let mut wanted: Vec<(usize, NodeId, Mat4)> = weights
        .influences()
        .iter()
        .filter_map(|influence| {
            let id = influence.object.filter(|&id| scene.contains(id))?;
            if above.is_some_and(|(above, _)| above == id) {
                return None;
            }
            let there = around * influence.bind.inverse();
            there.is_finite().then(|| (ancestors(scene, id).count(), id, there))
        })
        .collect();
    // From the top: a joint's place depends on those above it.
    wanted.sort_by_key(|&(depth, ..)| depth);
    let mut steps = Steps::default();
    // Where the joints' own values have them: what tags make of these is left
    // out below the first one.
    let mut placed: HashMap<NodeId, Mat4> = HashMap::new();
    let inside = |scene: &Scene, placed: &HashMap<NodeId, Mat4>, id: NodeId| {
        let mut between = Mat4::IDENTITY;
        for above in ancestors(scene, id).skip(1) {
            if let Some(there) = placed.get(&above) {
                return *there * between;
            }
            let local = scene.get(above).map(|n| n.data.transform_at(frame).matrix());
            between = local.unwrap_or_default() * between;
        }
        poses.parent_world(scene, id)
    };
    for (_, id, there) in wanted {
        let parent = inside(&doc.scene, &placed, id);
        let Some(data) = doc.scene.get(id).map(|n| &n.data) else {
            continue;
        };
        let shown = data.transform_at(frame);
        let now = parent * shown.matrix();
        if parent.determinant().abs() <= f32::EPSILON {
            continue;
        }
        placed.insert(id, there);
        if now.abs_diff_eq(there, 1e-3) {
            continue;
        }
        let mut data = data.clone();
        data.set_transform_at(&near(&shown, &(parent.inverse() * there)), frame, keying.autokey);
        steps.apply(doc, SceneEdit::SetData { id, data }).ok()?;
    }
    let done = Done {
        nodes: Vec::new(),
        inverses: steps.finish(),
    };
    (!done.inverses.is_empty()).then_some(done)
}

/// The placement `local` as a transform: what hardly differs from `shown`
/// stays as it is, so no needless keys are made.
fn near(shown: &Transform, local: &Mat4) -> Transform {
    let mut new = Transform::from_matrix(local);
    if new.position.abs_diff_eq(shown.position, 1e-4) {
        new.position = shown.position;
    }
    if new.scale.abs_diff_eq(shown.scale, 1e-5) {
        new.scale = shown.scale;
    }
    if new.rotation_quat().dot(shown.rotation_quat()).abs() > 1.0 - 1e-7 {
        new.rotation = shown.rotation;
    }
    new
}

/// Weights follow their points through modelling: `origin` says which point
/// of the mesh before each of `mesh` was (`None`: new; it takes the mean of
/// its neighbours').
pub(crate) fn carry(tags: &mut [Tag], mesh: &PolyMesh, origin: impl Fn(usize) -> Option<usize>) {
    for tag in tags {
        let Tag::Weights(weights) = tag else { continue };
        let old: Vec<&Chunked<f32>> = weights.influences().iter().map(|i| &i.weights).collect();
        let columns = skin::carried(weights.table(), &old, mesh, &origin);
        *weights = with_columns(weights, columns);
    }
}

/// The point a rebuilt mesh's point `p` was.
pub(crate) fn origin_in(origins: &[u32], p: usize) -> Option<usize> {
    let origin = *origins.get(p)?;
    (origin != ops::NEW).then_some(origin as usize)
}

/// `weights` for `level` subdivisions of its mesh.
pub(crate) fn refine(tags: &mut [Tag], levels: &grid4d_geom::multires::Levels, level: usize) {
    for tag in tags {
        let Tag::Weights(weights) = tag else { continue };
        let mut table = (**weights.table()).clone();
        for below in 0..level {
            let mesh = levels.mesh(below);
            table = table.refined(mesh, &grid4d_geom::Topology::build(mesh));
        }
        *weights = with_columns(weights, table.columns(weights.influences().len()));
    }
}

fn with_columns(weights: &Weights, columns: Vec<Chunked<f32>>) -> Arc<Weights> {
    let influences = weights.influences().iter().zip(columns);
    let influences = influences.map(|(i, weights)| Influence { weights, ..i.clone() });
    Weights::new(influences.collect()).into()
}

/// How many joints a Weights tag has lost, for its page.
pub(crate) fn missing(scene: &Scene, weights: &Weights) -> usize {
    let influences = weights.influences().iter();
    influences
        .filter(|i| i.object.is_none_or(|id| !scene.contains(id)))
        .count()
}

/// The summary under a Weights tag's joints.
pub(crate) fn summary(scene: &Scene, weights: &Weights) -> String {
    let joints = weights.influences().len();
    match missing(scene, weights) {
        0 => trf("{0} joints", &[&joints]),
        missing => trf("{0} joints, {1} missing", &[&joints, &missing]),
    }
}

#[cfg(test)]
pub(crate) mod tests {
    use grid4d_eval::EvaluatedScene;
    use grid4d_scene::{Joint, Node, Param};

    use super::*;
    use crate::{EditorCommand, ViewportPanel, commands};

    pub(crate) struct Bench {
        pub doc: Document,
        pub editor: EditorState,
        pub viewport: ViewportPanel,
    }

    impl Bench {
        pub fn new() -> Self {
            Self {
                doc: Document::new("bound"),
                editor: EditorState::default(),
                viewport: ViewportPanel::new(None),
            }
        }

        pub fn run(&mut self, command: EditorCommand) {
            self.editor.commands.push(command);
            commands::apply_pending(&mut self.doc, &mut self.editor, &mut self.viewport);
        }

        pub fn add(&mut self, node: Node, parent: Option<NodeId>) -> NodeId {
            match parent {
                Some(parent) => self.doc.scene.insert_child(parent, node).unwrap(),
                None => self.doc.scene.insert(node),
            }
        }

        /// Joints one below the other, each at a place in its parent's space.
        pub fn joints(&mut self, places: &[Vec3], mut parent: Option<NodeId>) -> Vec<NodeId> {
            let mut ids = Vec::new();
            for &place in places {
                let mut joint = Node::new("Joint", ObjectKind::Joint(Joint::default()));
                joint.data.transform.position = place;
                parent = Some(self.add(joint, parent));
                ids.extend(parent);
            }
            ids
        }

        pub fn bind(&mut self, objects: &[NodeId]) {
            self.editor.selection.set_all(objects.iter().copied());
            self.run(EditorCommand::BindToJoints);
            self.wait();
        }

        pub fn wait(&mut self) {
            while let Some((_, done)) = self.editor.binding.progress() {
                if done {
                    self.run(EditorCommand::FinishBinding);
                } else {
                    std::thread::sleep(std::time::Duration::from_millis(2));
                }
            }
        }

        pub fn data(&self, id: NodeId) -> &NodeData {
            &self.doc.scene.get(id).unwrap().data
        }

        pub fn weights(&self, id: NodeId) -> &Weights {
            self.data(id).tags.weights().unwrap()
        }

        /// The points `id` shows, in the world.
        pub fn shown(&self, id: NodeId) -> Vec<Vec3> {
            let mut eval = EvaluatedScene::new();
            eval.set_frame(f64::from(self.doc.time.frame()));
            eval.update(&self.doc.scene);
            let world = eval.nodes().iter().find(|n| n.id == id).unwrap().world;
            let ObjectKind::Polygon { mesh, .. } = &self.data(id).kind else {
                panic!("not a mesh")
            };
            let mesh = eval.deformed(id).unwrap_or(mesh);
            let points = mesh.mesh().points().iter();
            points.map(|&p| world.transform_point3(p)).collect()
        }

        fn alert(&mut self) -> Option<String> {
            self.editor.file.alert.take().map(|a| a.message)
        }

        pub fn turn(&mut self, id: NodeId, by: f32) {
            self.doc.scene.get_mut(id).unwrap().data.transform.rotation.z += by;
        }
    }

    pub(crate) fn close(a: &[Vec3], b: &[Vec3], within: f32) {
        assert_eq!(a.len(), b.len());
        for (i, (a, b)) in a.iter().zip(b).enumerate() {
            assert!(a.abs_diff_eq(*b, within), "point {i}: {a} is not {b}");
        }
    }

    /// Every point's weights add up to 1.
    pub(crate) fn all_bound(weights: &Weights, points: usize) {
        for p in 0..points {
            let sum: f32 = weights.influences().iter().map(|i| i.weights.get(p).unwrap()).sum();
            assert!((sum - 1.0).abs() < 1e-3, "point {p}: {sum}");
        }
    }

    /// A limb along Y from −100 to 100, turned and unevenly scaled, with joints
    /// at its ends and in the middle.
    fn limb() -> (Bench, NodeId, Vec<NodeId>) {
        let mut bench = Bench::new();
        let mut limb = Node::new(
            "Limb",
            ObjectKind::Cylinder {
                radius: 10.0,
                height: 200.0,
                rotation_segments: 16,
                height_segments: 20,
            },
        );
        limb.data.transform.rotation.x = 0.7;
        limb.data.transform.scale = Vec3::new(1.5, 1.0, 0.8);
        let limb = bench.add(limb, None);
        let places = [Vec3::Y * -100.0, Vec3::Y * 100.0, Vec3::Y * 100.0];
        let joints = bench.joints(&places, None);
        (bench, limb, joints)
    }

    #[test]
    fn binding_is_one_step_and_moves_nothing() {
        let (mut bench, limb, joints) = limb();
        let before = bench.data(limb).clone();
        bench.bind(&[limb, joints[0]]);
        assert_eq!(bench.alert(), None);
        let ObjectKind::Polygon { mesh, .. } = &bench.data(limb).kind else {
            panic!("still a primitive")
        };
        let own: Vec<Vec3> = {
            let world = bench.doc.scene.world_matrix(limb);
            mesh.mesh()
                .points()
                .iter()
                .map(|&p| world.transform_point3(p))
                .collect()
        };
        let points = own.len();
        close(&bench.shown(limb), &own, 1e-3);
        // The joints below the selected one came along; the end one has no bone.
        let weights = bench.weights(limb);
        let objects: Vec<_> = weights.influences().iter().map(|i| i.object.unwrap()).collect();
        assert_eq!(objects, joints);
        assert_eq!(weights.points_of(2), 0);
        all_bound(weights, points);
        let skin = bench.data(*bench.doc.scene.children(limb).last().unwrap());
        assert!(matches!(skin.kind, ObjectKind::Skin(_)));
        assert_eq!(bench.editor.history.undo_label(), Some("Bind to Joints"));

        bench.run(EditorCommand::Undo);
        assert_eq!(*bench.data(limb), before);
        assert!(bench.doc.scene.children(limb).is_empty());
        bench.run(EditorCommand::Redo);
        all_bound(bench.weights(limb), points);

        // Bound again: the tag is replaced, no second Skin.
        bench.bind(&[limb, joints[1]]);
        assert_eq!(bench.weights(limb).influences().len(), 2);
        assert_eq!(bench.doc.scene.children(limb).len(), 1);
    }

    #[test]
    fn poses_come_and_go() {
        let (mut bench, limb, joints) = limb();
        bench.bind(&[limb, joints[0]]);
        let straight = bench.shown(limb);
        bench.turn(joints[1], 1.0);
        let bent = bench.shown(limb);
        let moved = |a: &[Vec3], b: &[Vec3]| a.iter().zip(b).filter(|(a, b)| a.distance(**b) > 0.01).count();
        let share = moved(&straight, &bent) * 100 / bent.len();
        assert!((40..=75).contains(&share), "{share} % moved");

        // Back to where it was bound.
        let pose = bench.doc.scene.world_matrix(joints[1]);
        bench.run(EditorCommand::GoToBindPose(limb));
        assert_eq!(bench.editor.history.undo_label(), Some("Go to Bind Pose"));
        close(&bench.shown(limb), &straight, 0.01);
        let first = bench.data(joints[0]).transform;
        assert_eq!((first.position, first.rotation), (Vec3::Y * -100.0, Vec3::ZERO));
        let steps = bench.editor.history.undo_len();
        bench.run(EditorCommand::GoToBindPose(limb));
        assert_eq!(bench.editor.history.undo_len(), steps, "nothing left to move");
        bench.run(EditorCommand::Undo);
        assert!(bench.doc.scene.world_matrix(joints[1]).abs_diff_eq(pose, 1e-4));

        // The bent pose becomes the one it was bound in: straight again.
        bench.run(EditorCommand::SetBindPose(limb));
        close(&bench.shown(limb), &straight, 0.01);
        bench.turn(joints[1], -1.0);
        assert!(moved(&straight, &bench.shown(limb)) > 0);
        bench.run(EditorCommand::GoToBindPose(limb));
        assert!(bench.doc.scene.world_matrix(joints[1]).abs_diff_eq(pose, 1e-3));
    }

    /// With Autokeying the pose becomes keys of the joints that moved alone.
    #[test]
    fn the_bind_pose_is_keyed_like_any_edit() {
        let (mut bench, limb, joints) = limb();
        bench.bind(&[limb, joints[0]]);
        let param = Param::Rotation(grid4d_scene::Axis::Z);
        for (id, by) in [(joints[1], 0.5), (joints[2], 0.0)] {
            bench
                .doc
                .scene
                .get_mut(id)
                .unwrap()
                .data
                .tracks
                .push(grid4d_scene::Track {
                    param,
                    curve: grid4d_scene::Curve::from_keys([grid4d_scene::Key::new(0.0, by)]),
                });
        }
        bench.doc.time.set_frame(10);
        bench.editor.animation.autokey = true;
        bench.run(EditorCommand::GoToBindPose(limb));
        let keys = |id: NodeId| bench.data(id).tracks[0].curve.keys().len();
        assert_eq!((keys(joints[1]), keys(joints[2])), (2, 1));
    }

    #[test]
    fn a_mesh_below_its_joint_is_put_back_around_it() {
        let mut bench = Bench::new();
        let joints = bench.joints(&[Vec3::ZERO, Vec3::Y * 50.0, Vec3::Y * 50.0], None);
        let mut arm = Node::new(
            "Arm",
            ObjectKind::Cylinder {
                radius: 5.0,
                height: 100.0,
                rotation_segments: 8,
                height_segments: 10,
            },
        );
        arm.data.transform.position.y = 50.0;
        let arm = bench.add(arm, Some(joints[0]));
        bench.bind(&[arm, joints[0]]);
        let straight = bench.shown(arm);
        bench.turn(joints[0], 0.8);
        bench.turn(joints[1], 0.8);
        let there = bench.doc.scene.world_matrix(joints[0]);
        bench.run(EditorCommand::GoToBindPose(arm));
        // The joint it hangs from stays; everything is straight around it.
        assert!(bench.doc.scene.world_matrix(joints[0]).abs_diff_eq(there, 1e-4));
        let expected: Vec<Vec3> = straight.iter().map(|&p| there.transform_point3(p)).collect();
        close(&bench.shown(arm), &expected, 0.01);
    }

    #[test]
    fn any_object_can_be_a_bone_and_a_mesh_inside_another_needs_no_skin_of_its_own() {
        let mut bench = Bench::new();
        let ball = || ObjectKind::Sphere {
            radius: 10.0,
            segments: 12,
        };
        let body = bench.add(Node::new("Body", ball()), None);
        let button = bench.add(Node::new("Button", ball()), Some(body));
        let (mut left, mut right) = (
            Node::new("Left", ObjectKind::Null),
            Node::new("Right", ObjectKind::Null),
        );
        left.data.transform.position.x = -10.0;
        right.data.transform.position.x = 10.0;
        let (left, right) = (bench.add(left, None), bench.add(right, None));
        bench.editor.binding.settings.weights = WeightsFrom::Nearest;
        bench.bind(&[body, button, left, right]);
        assert_eq!(bench.alert(), None);
        let skins = |id| {
            let children = bench.doc.scene.children(id).iter();
            children
                .filter(|&&c| matches!(bench.data(c).kind, ObjectKind::Skin(_)))
                .count()
        };
        assert_eq!((skins(body), skins(button)), (1, 0));
        let ObjectKind::Polygon { mesh, .. } = &bench.data(button).kind else {
            panic!("not a mesh")
        };
        for (p, at) in mesh.mesh().points().iter().enumerate().filter(|(_, p)| p.x.abs() > 0.1) {
            let near = usize::from(at.x > 0.0);
            assert_eq!(
                bench.weights(button).influences()[near].weights.get(p),
                Some(&1.0),
                "{at}"
            );
        }

        // Only the joints listed.
        bench.editor.binding.settings.weights = WeightsFrom::None;
        bench.bind(&[body, left]);
        assert_eq!(bench.weights(body).points_of(0), 0);
        let before = bench.shown(body);
        bench.doc.scene.get_mut(left).unwrap().data.transform.position.y = 50.0;
        close(&bench.shown(body), &before, 1e-4);
    }

    #[test]
    fn what_cannot_be_bound_says_so() {
        let (mut bench, limb, joints) = limb();
        assert!(can_bind(&bench.doc.scene, &[limb, joints[2]]));
        for selection in [vec![], vec![limb], joints.clone()] {
            assert!(!can_bind(&bench.doc.scene, &selection));
            bench.bind(&selection);
            assert_eq!(bench.alert().as_deref(), Some(NOTHING));
        }
        bench.bind(&[limb, joints[0]]);
        assert_eq!(missing(&bench.doc.scene, bench.weights(limb)), 0);
        bench.editor.selection.set_single(joints[0]);
        bench.run(EditorCommand::DeleteSelected);
        assert_eq!(missing(&bench.doc.scene, bench.weights(limb)), 3);
        assert_eq!(summary(&bench.doc.scene, bench.weights(limb)), "3 joints, 3 missing");
        let steps = bench.editor.history.undo_len();
        bench.run(EditorCommand::CalculateWeights(limb));
        assert_eq!(bench.alert().as_deref(), Some(UNBOUND));
        bench.run(EditorCommand::GoToBindPose(limb));
        bench.run(EditorCommand::SetBindPose(limb));
        assert_eq!(bench.editor.history.undo_len(), steps);
        // An undone deletion brings them back.
        bench.run(EditorCommand::Undo);
        assert_eq!(missing(&bench.doc.scene, bench.weights(limb)), 0);
    }

    #[test]
    fn large_meshes_are_bound_by_a_thread_that_can_be_stopped() {
        let (mut bench, limb, joints) = limb();
        let kind = ObjectKind::Cylinder {
            radius: 10.0,
            height: 200.0,
            rotation_segments: 64,
            height_segments: 200,
        };
        bench.doc.scene.get_mut(limb).unwrap().data.kind = kind.clone();
        bench.editor.selection.set_all([limb, joints[0]]);
        bench.run(EditorCommand::BindToJoints);
        assert!(bench.editor.binding.progress().is_some());
        assert_eq!(bench.editor.binding.open, Some(Purpose::Bind), "it shows how far it is");
        bench.editor.binding.cancel();
        assert!(bench.editor.binding.progress().is_none() && bench.data(limb).tags.weights().is_none());

        // Changed meanwhile: nothing is bound.
        bench.run(EditorCommand::BindToJoints);
        bench.doc.scene.get_mut(limb).unwrap().data.name = "Other".into();
        bench.wait();
        assert_eq!(bench.alert().as_deref(), Some(STALE));
        assert_eq!((&bench.data(limb).kind, bench.editor.history.undo_len()), (&kind, 0));

        bench.run(EditorCommand::BindToJoints);
        bench.wait();
        assert_eq!((bench.alert(), bench.editor.binding.open), (None, None));
        all_bound(bench.weights(limb), 200 * 64);

        // The same weights, found again in another pose.
        let before = bench.weights(limb).clone();
        bench.turn(joints[1], 1.2);
        bench.run(EditorCommand::CalculateWeights(limb));
        bench.wait();
        for (a, b) in before.influences().iter().zip(bench.weights(limb).influences()) {
            assert_eq!((a.object, a.bind), (b.object, b.bind));
            let apart = a.weights.iter().zip(b.weights.iter()).map(|(a, b)| (a - b).abs());
            assert!(apart.fold(0.0, f32::max) < 0.01);
        }
    }

    #[test]
    fn modelling_keeps_a_mesh_bound() {
        use crate::{Tool, editor::EditMode};
        let (mut bench, limb, joints) = limb();
        bench.bind(&[limb, joints[0]]);
        let bound = bench.weights(limb).clone();
        let faces = |bench: &mut Bench, faces: &[usize]| {
            let data = &mut bench.doc.scene.get_mut(limb).unwrap().data;
            let ObjectKind::Polygon { components, .. } = &mut data.kind else {
                panic!("not a mesh")
            };
            let selected = &mut components.make_mut().selected;
            selected.polygons = faces.iter().copied().collect();
            selected.points = selected.polygons.clone();
        };
        bench.editor.selection.set_single(limb);
        for (tool, mode, picked) in [
            (Tool::Extrude, EditMode::Polygons, [40, 41]),
            (Tool::Inset, EditMode::Polygons, [100, 101]),
            (Tool::Bevel, EditMode::Points, [70, 7]),
        ] {
            bench.editor.mode = mode;
            faces(&mut bench, &picked);
            let before = bench.weights(limb).table().point_count();
            bench.editor.tool = tool;
            bench.run(EditorCommand::ApplyMeshTool);
            let table = bench.weights(limb).table();
            assert!(table.point_count() > before, "{tool:?} did nothing");
            all_bound(bench.weights(limb), table.point_count());
        }
        let before = bench.weights(limb).table().point_count();
        bench.run(EditorCommand::LoopCut {
            node: limb,
            edge: 0,
            fractions: vec![0.5],
        });
        assert!(bench.weights(limb).table().point_count() > before, "a loop more");
        all_bound(bench.weights(limb), bench.weights(limb).table().point_count());
        faces(&mut bench, &[30, 31]);
        let before = bench.weights(limb).table().point_count();
        bench.run(EditorCommand::Weld { node: limb, onto: None });
        assert_eq!(bench.weights(limb).table().point_count(), before - 1);
        all_bound(bench.weights(limb), before - 1);
        bench.editor.mode = EditMode::Polygons;
        faces(&mut bench, &[0, 1, 2]);
        bench.run(EditorCommand::DeleteSelected);
        let ObjectKind::Polygon { mesh, .. } = &bench.data(limb).kind else {
            panic!("not a mesh")
        };
        let points = mesh.mesh().point_count();
        assert_eq!(bench.weights(limb).table().point_count(), points);
        all_bound(bench.weights(limb), points);
        // It still bends, and undo restores the weights as they were.
        bench.turn(joints[1], 1.0);
        let bent = bench.shown(limb);
        assert!(bent.iter().all(|p| p.is_finite()));
        bench.turn(joints[1], -1.0);
        for _ in 0..6 {
            bench.run(EditorCommand::Undo);
        }
        assert_eq!(bench.weights(limb), &bound);
    }

    /// Merged into another document, a figure keeps its shape and follows its
    /// own joints, not those with the same numbers that were there before.
    #[test]
    fn a_merged_figure_follows_its_own_joints() {
        let (mut bench, limb, joints) = limb();
        bench.bind(&[limb, joints[0]]);
        bench.turn(joints[1], 1.0);
        let bent = bench.shown(limb);
        let path = std::env::temp_dir().join(format!("grid4d-merge-bound-{}.g4d", std::process::id()));
        grid4d_io::save(&bench.doc, &path).unwrap();
        bench.run(EditorCommand::MergeFile(path.clone()));
        std::fs::remove_file(&path).unwrap();
        assert_eq!(bench.alert(), None);
        let merged = |bench: &Bench, id: NodeId| {
            let name = &bench.data(id).name;
            let twins = bench.doc.scene.iter().map(|(id, n)| (id, &n.data));
            let of = |d: &NodeData| d.name.split('.').next() == name.split('.').next();
            twins
                .filter(|&(other, d)| other != id && of(d))
                .map(|t| t.0)
                .collect::<Vec<_>>()
        };
        let [copy] = merged(&bench, limb)[..] else {
            panic!("one more limb")
        };
        close(&bench.shown(copy), &bent, 0.01);
        let theirs: Vec<_> = bench
            .weights(copy)
            .influences()
            .iter()
            .map(|i| i.object.unwrap())
            .collect();
        assert_eq!(theirs.len(), joints.len());
        assert!(theirs.iter().all(|id| !joints.contains(id)));
        // Turning the old skeleton moves the old limb only.
        bench.turn(joints[1], 0.5);
        close(&bench.shown(copy), &bent, 0.01);
        bench.turn(theirs[1], 0.5);
        close(&bench.shown(copy), &bench.shown(limb), 0.01);
    }

    /// Copies of the shown shape are bent already: they are not bound.
    #[test]
    fn baked_copies_keep_the_shape_and_lose_the_tag() {
        let (mut bench, limb, joints) = limb();
        bench.bind(&[limb, joints[0]]);
        bench.turn(joints[1], 1.0);
        let bent = bench.shown(limb);
        bench.editor.selection.set_single(limb);
        bench.run(EditorCommand::CurrentStateToObject);
        let copy = bench.editor.selection.active().unwrap();
        assert_ne!(copy, limb);
        assert!(bench.data(copy).tags.weights().is_none());
        close(&bench.shown(copy), &bent, 0.01);

        let written = crate::file::exportable(&bench.doc);
        let data = written
            .nodes
            .iter()
            .map(|n| &n.data)
            .find(|d| d.name == "Limb")
            .unwrap();
        assert!(data.tags.weights().is_none());
        let ObjectKind::Polygon { mesh, .. } = &data.kind else {
            panic!("a mesh is written")
        };
        assert_eq!(mesh.mesh().point_count(), bent.len());
    }
}
