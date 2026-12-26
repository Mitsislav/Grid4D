use std::{
    collections::HashMap,
    time::{Duration, Instant},
};

use glam::{Mat4, Quat, Vec2, Vec3};
use grid4d_geom::{
    BitSet,
    cloner::{self, Layout},
    effector::{AlongMode, CopyMode, Effector, Randoms, SpacingMode},
    field::{Resolved, ResolvedSource},
    spline::Polyline,
};
use grid4d_scene::{
    Aabb, CellPoints, Components, EffectorType, FractureMode, LIGHT_MARKER_RADIUS, LayerId, LightDetails, LightShadow,
    LightType, MaterialId, MeshHandle, MeshId, NodeId, ObjectKind, ObjectKindTag, Scene, SplineHandle, TagKind, Tags,
    WalkItem,
};

use crate::{
    CurveHandle, CurveId, Drawable, MaterialLayer, MaterialLayers, MeshKey, Shading, Surface,
    curve::{CachedCurve, CurveSource},
    deform::{self, Active, Base, Deformed, Link},
    drawable,
    generator::{self, GeneratorNote, Input, Options},
    sculpt::SculptMesh,
};

/// How picking tests a ray against a node, in its object space.
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum PickShape {
    /// Not pickable in the viewport (a Null): select it in the Object Manager.
    None,
    /// The node's object-space bounds (an oriented box in world space).
    Bounds,
    /// An exact sphere of this radius around the origin.
    Sphere { radius: f32 },
    /// A polygon object's shown mesh, exactly (see [`EvaluatedScene::mesh`]).
    Mesh(MeshId),
    /// A spline's curve: picked a few pixels around its line (see
    /// [`EvaluatedScene::curve`]).
    Curve(CurveId),
    /// A Cloner: picked through its clones (see [`EvaluatedScene::instances`]);
    /// a frame around it (rectangle selection) selects it.
    Clones,
}

type CornerLayers = Vec<(String, Vec<[f32; 4]>)>;

/// One visible node, as viewers see it this frame.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct EvaluatedNode {
    pub id: NodeId,
    /// What kind of object it is (views filter by it).
    pub kind: ObjectKindTag,
    /// Hierarchy depth (0 for top-level objects).
    pub depth: u32,
    pub world: Mat4,
    /// Object-space bounds (framing, picking, selection brackets); `None` for Nulls.
    pub bounds: Option<Aabb>,
    /// What to draw; `None` for objects without geometry.
    pub drawable: Option<Drawable>,
    pub pick: PickShape,
    /// The Material tags it shows, bottom first (see
    /// [`EvaluatedScene::material_layers`]).
    pub materials: MaterialLayers,
    /// The linked lights that do not light it: bit `n` for the light whose
    /// [`EvaluatedLight::link`] is `n`.
    pub unlit: u64,
}

/// One shape of a clone a Cloner makes, as viewers see it this frame: a
/// child (or a part of a child group, or a clone of a Cloner inside it) where
/// the layout puts it — or one shape an Instance shows again. Selected,
/// picked and filtered as its owner.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct EvaluatedInstance {
    /// The Cloner (or Instance).
    pub owner: NodeId,
    /// The clone's number in its Cloner (the parts of a cloned group share it).
    pub index: u32,
    /// The object whose shape it shows.
    pub source: NodeId,
    /// That object's kind.
    pub kind: ObjectKindTag,
    pub world: Mat4,
    /// The child's object-space bounds.
    pub bounds: Option<Aabb>,
    pub drawable: Option<Drawable>,
    pub pick: PickShape,
    /// The Material tags the child shows.
    pub materials: MaterialLayers,
    /// The linked lights that do not light it (as its source's, see
    /// [`EvaluatedNode::unlit`]).
    pub unlit: u64,
}

/// An object inside a Cloner as evaluated: what each clone of it shows.
#[derive(Clone, Copy, Debug)]
struct Source {
    /// The nearest enabled Cloner above it.
    cloner: NodeId,
    /// A child of that Cloner (else a part of the child group above it).
    top: bool,
    /// Its index in `nodes` (its world matrix after animation).
    node: usize,
    kind: ObjectKindTag,
    bounds: Option<Aabb>,
    drawable: Option<Drawable>,
    pick: PickShape,
    materials: MaterialLayers,
}

/// What an evaluation is for: what is visible, and at what detail.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum Purpose {
    /// The viewport: objects visible in the editor, generators at their viewport
    /// levels.
    #[default]
    Editor,
    /// The final render: objects visible in the renderer, generators at their
    /// render levels.
    Render,
}

impl Purpose {
    /// Whether `data`'s object (and so its subtree) is visible for this purpose.
    #[must_use]
    pub const fn shows(self, data: &grid4d_scene::NodeData) -> bool {
        match self {
            Self::Editor => data.visible_in_editor,
            Self::Render => data.visible_in_render,
        }
    }
}

/// A light object as viewers see it this frame (animation and Target tags applied).
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct EvaluatedLight {
    pub id: NodeId,
    /// Its light group (see [`EvaluatedScene::light_groups`]; 0: none).
    pub group: u16,
    pub light_type: LightType,
    /// World position.
    pub position: Vec3,
    /// The direction it shines in (its −Z axis), unit length.
    pub direction: Vec3,
    /// Its own X and Y axes in the world, with its scale: an area light's
    /// Size X and Size Y run along them (a Tube's length along −`direction`).
    pub x_axis: Vec3,
    pub y_axis: Vec3,
    /// The length of its Z axis in the world (its scale along it).
    pub z_scale: f32,
    /// Colour × intensity, linear RGB.
    pub color: [f32; 3],
    pub details: LightDetails,
    pub shadow: LightShadow,
    /// Its bit in the objects' `unlit` masks when it lights only some
    /// objects (the first 64 such lights); `None`: it lights everything.
    pub link: Option<u8>,
}

/// How many lights can light only some objects (the rest light everything).
pub const MAX_LINKED_LIGHTS: usize = 64;

/// The document as viewers see it: every node that is visible in the editor and
/// enabled (a hidden or disabled node hides its whole subtree — except a disabled
/// generator, whose children then show as they are), in Object Manager pre-order,
/// with world matrices.
///
/// A generator draws its result instead of its cage: the cage's nodes stay listed
/// (component modes edit them, framing sees them) but are neither drawn nor picked.
///
/// Animation is applied here, at the frame given to [`EvaluatedScene::set_frame`]:
/// animated objects (and their children) are placed where their curves say. Then
/// a Target tag turns its object's forward axis (−Z) towards the target; the
/// object's children follow. The document's own transforms are left as they are.
///
/// Keep one per document view and call [`EvaluatedScene::update`] each frame
/// before drawing or picking.
#[derive(Debug, Default)]
pub struct EvaluatedScene {
    /// Isolate the edited surface even when two objects share the same base.
    sculpt_target: Option<NodeId>,
    paint_target: Option<NodeId>,
    colours: HashMap<NodeId, CornerLayers>,
    /// The level sculpted objects show when not sculpted (`None`: View in the
    /// editor, Render for renders).
    sculpt_level: Option<grid4d_scene::SculptLevel>,
    /// Sculpted objects' shown meshes (and the object being sculpted).
    sculpted: HashMap<NodeId, SculptMesh>,
    nodes: Vec<EvaluatedNode>,
    /// The enabled Cloners' clones, by Cloner in pre-order.
    instances: Vec<EvaluatedInstance>,
    /// Everything inside enabled Cloners, in pre-order (scratch space for the
    /// instances).
    sources: Vec<Source>,
    /// Scratch space for Cloners: those around the node being visited.
    cloner_stack: Vec<(u32, NodeId)>,
    /// Scratch space for making clones.
    cloning: Cloning,
    /// The visible light objects, in pre-order.
    lights: Vec<EvaluatedLight>,
    /// The visible joints, in pre-order.
    joints: Vec<crate::EvaluatedJoint>,
    /// The topmost visible Sky or Environment.
    environment: Option<crate::EvaluatedEnvironment>,
    /// The light groups' names met so far (a light's `group` is an index
    /// into it + 1). Never shrinks, so an evaluation allocates only when a
    /// new name appears.
    light_groups: Vec<String>,
    /// The meshes of the visible polygon objects as shown (hidden polygons left
    /// out), for drawing and picking.
    meshes: HashMap<MeshId, MeshHandle>,
    /// The visible polygon objects' own meshes and components (component modes).
    polygons: HashMap<NodeId, (MeshHandle, Components)>,
    /// Shown meshes of polygon objects with hidden polygons, kept across updates
    /// so one is built only when the mesh or its hidden polygons change.
    shown: HashMap<NodeId, Shown>,
    /// Each enabled generator's result, rebuilt only when its inputs change.
    generated: HashMap<NodeId, Generated>,
    /// Each plugin object's mesh, built again only when its values change.
    plugin_meshes: HashMap<NodeId, PluginMesh>,
    /// Each Text Clones object's pieces, built again only when its settings
    /// change (step 18.6).
    text_meshes: HashMap<NodeId, crate::text_clones::TextMeshes>,
    /// The earlier frames time-dependent objects read (step 18.8), and what
    /// this evaluation recorded of its own frame.
    history: Option<std::sync::Arc<crate::History>>,
    recorded: crate::HistoryFrame,
    /// The visible splines' sampled curves, by id (drawing and picking).
    curves: HashMap<CurveId, CurveHandle>,
    /// Each spline's curve, sampled again only when the spline changes.
    curve_cache: HashMap<NodeId, CachedCurve>,
    /// The visible editable splines and their components (Points mode).
    splines: HashMap<NodeId, (SplineHandle, Components)>,
    /// Each deformed object's mesh, rebuilt only when its source or chain changes.
    deformed: HashMap<NodeId, Deformed>,
    /// Scratch space for deformers: those reaching the node being visited, and
    /// its chain.
    active: Vec<Active>,
    links: Vec<Link>,
    /// Weighted deformers' resolved field lists, kept while unchanged.
    weightings: deform::Weightings,
    /// The skins' joints and shares.
    skins: crate::skin::Skins,
    /// Scratch space for gathering a generator's inputs.
    inputs: Vec<Input>,
    cage_stack: Vec<NodeId>,
    /// Scratch space: the roots of cages the walk has still to reach (a
    /// Subdivision Surface's first child, a Boolean's first two).
    pending_cages: Vec<(NodeId, bool)>,
    /// While an input is dragged, generators slower than [`SLOW_REBUILD`]
    /// keep their last result ([`set_deferring`](Self::set_deferring)).
    deferring: bool,
    /// Whether a generator kept an out-of-date result in the last update.
    walk_stack: Vec<WalkItem>,
    /// Scratch space for Target tags: node index by id, and the corrections of
    /// turned objects whose subtree is being visited.
    aim_index: HashMap<NodeId, usize>,
    aim_stack: Vec<(u32, Mat4)>,
    /// The curve Along Path tags read, kept between objects and updates.
    riding: Riding,
    /// Scratch space for Instances: node index by id, and the Instances
    /// being expanded (to refuse cycles).
    instance_index: HashMap<NodeId, usize>,
    instance_stack: Vec<NodeId>,
    /// Objects placed by a simulation, and scratch space for applying them.
    overrides: crate::Overrides,
    override_stack: Vec<(u32, Mat4)>,
    /// The pictures Displace deformers read.
    pictures: crate::Pictures,
    /// The frame animation is evaluated at.
    frame: f64,
    /// Frames per second (0: 30), for fields that move with time.
    fps: u32,
    /// The effector whose field values colour its clones (the Fields tab's
    /// Show Values; viewport only).
    field_preview: Option<NodeId>,
    /// Whether the last update found animated objects (only then does a new frame
    /// need a new evaluation).
    animated: bool,
    /// Scratch space for animation: the world matrices of the current ancestors.
    world_stack: Vec<(u32, Mat4)>,
    /// Scratch space for materials: the material and layers each current
    /// ancestor shows (its own Material tags', else inherited).
    material_stack: Vec<(u32, Option<MaterialId>, MaterialLayers)>,
    /// The Material tags the nodes show, each node's a run of them.
    material_layers: Vec<MaterialLayer>,
    /// Scratch space for layers: the layer each current ancestor is on.
    layer_stack: Vec<(u32, Option<LayerId>)>,
    stale: bool,
    /// [`Scene::revision`] of the scene `nodes` were built from.
    revision: Option<u64>,
    /// The viewport, or the final render.
    purpose: Purpose,
}

/// A generator whose last rebuild took longer than this keeps its result
/// while one of its inputs is dragged (risk R9: the drag stays smooth; the
/// result is rebuilt on release).
pub const SLOW_REBUILD: Duration = Duration::from_millis(33);

/// Pushes the layers of `tags`' Material tags that link an existing material
/// onto `layers`; the run they take.
fn own_layers(
    tags: &[grid4d_scene::Tag],
    materials: &grid4d_scene::Materials,
    layers: &mut Vec<MaterialLayer>,
) -> MaterialLayers {
    let start = layers.len();
    for tag in tags.material_tags() {
        if let Some(material) = tag.material.filter(|&m| materials.contains(m)) {
            layers.push(MaterialLayer::new(material, tag));
        }
    }
    MaterialLayers::between(start, layers.len())
}

impl EvaluatedScene {
    #[must_use]
    pub fn new() -> Self {
        Self::default()
    }

    /// An evaluation for the final render: objects visible in the renderer,
    /// generators at their render levels.
    #[must_use]
    pub fn for_render() -> Self {
        Self {
            purpose: Purpose::Render,
            ..Self::default()
        }
    }

    #[must_use]
    pub const fn purpose(&self) -> Purpose {
        self.purpose
    }

    /// Places some objects by `overrides` (a simulation's poses) instead of
    /// their animation; their children follow. The next
    /// [`update`](Self::update) re-evaluates if they changed.
    pub fn set_overrides(&mut self, overrides: &crate::Overrides) {
        if self.overrides != *overrides {
            self.overrides.clone_from(overrides);
            self.revision = None;
        }
    }

    /// The pictures Displace deformers read, by texture (the editor's
    /// decoded textures in grey). Different pictures mean a new evaluation.
    pub fn set_pictures(&mut self, pictures: &crate::Pictures) {
        if self.pictures != *pictures {
            let fps = self.pictures.fps();
            self.pictures.clone_from(pictures);
            self.pictures.set_fps(fps);
            self.revision = None;
        }
    }

    /// The earlier frames Delay effectors, Delay and Decay layers and
    /// Trails read (step 18.8); `None`: each frame on its own (clones at
    /// their targets, trails of the current frame only).
    pub fn set_history(&mut self, history: Option<std::sync::Arc<crate::History>>) {
        let same = match (&self.history, &history) {
            (None, None) => true,
            (Some(a), Some(b)) => std::sync::Arc::ptr_eq(a, b) || **a == **b,
            _ => false,
        };
        if !same {
            self.history = history;
            self.revision = None;
        }
    }

    /// What the last update recorded of its frame for the frames after it.
    #[must_use]
    pub const fn recorded(&self) -> &crate::HistoryFrame {
        &self.recorded
    }

    /// The pictures handed in by [`set_pictures`](Self::set_pictures).
    #[must_use]
    pub const fn pictures(&self) -> &crate::Pictures {
        &self.pictures
    }

    /// While `deferring`, a generator whose last rebuild took longer than
    /// [`SLOW_REBUILD`] keeps its result when its inputs change (the
    /// interface sets it while something is dragged). Ending it re-evaluates
    /// whatever was kept.
    pub fn set_deferring(&mut self, deferring: bool) {
        if self.deferring && !deferring && self.stale {
            self.revision = None;
        }
        self.deferring = deferring;
    }

    /// Whether the last update kept an out-of-date generator result (see
    /// [`set_deferring`](Self::set_deferring)).
    #[must_use]
    pub const fn is_stale(&self) -> bool {
        self.stale
    }

    /// Every generator with something to say about its last result.
    pub fn generator_notes(&self) -> impl Iterator<Item = (NodeId, GeneratorNote)> + '_ {
        self.generated
            .iter()
            .filter_map(|(&id, entry)| entry.note.map(|note| (id, note)))
    }

    /// What generator `id` has to say about its last result, if anything.
    #[must_use]
    pub fn generator_note(&self, id: NodeId) -> Option<GeneratorNote> {
        self.generated.get(&id).and_then(|entry| entry.note)
    }

    /// Sets the frame animation is evaluated at; the next [`update`](Self::update)
    /// re-evaluates if it changed and something is animated.
    pub fn set_frame(&mut self, frame: f64) {
        if self.frame != frame {
            self.frame = frame;
            if self.animated {
                self.revision = None;
            }
        }
    }

    /// The frame animation is evaluated at.
    #[must_use]
    pub const fn frame(&self) -> f64 {
        self.frame
    }

    /// Sets the frame rate, so fields that move with time (a noise's speed,
    /// a formula's `t`) know the seconds (30 until set).
    pub fn set_fps(&mut self, fps: u32) {
        if self.fps != fps {
            self.fps = fps;
            self.pictures.set_fps(fps);
            self.revision = None;
        }
    }

    /// Colours the clones `effector` reaches by its field list's value (a
    /// ramp from blue at 0 to yellow at 1) instead of their colour; `None`:
    /// off.
    pub fn set_field_preview(&mut self, effector: Option<NodeId>) {
        if self.field_preview != effector {
            self.field_preview = effector;
            self.revision = None;
        }
    }

    /// Paint works on the object's own points irrespective of the view level.
    pub fn set_paint_target(&mut self, id: Option<NodeId>) {
        if self.paint_target != id {
            self.paint_target = id;
            self.revision = None;
        }
    }

    /// Per-corner samples for the drawn mesh. A clone uses its source object.
    #[must_use]
    pub fn vertex_colours(&self, id: NodeId, name: &str) -> Option<&[[f32; 4]]> {
        if name.is_empty() {
            return None;
        }
        self.colours
            .get(&id)?
            .iter()
            .find(|(n, _)| n == name)
            .map(|(_, c)| c.as_slice())
    }

    /// Selecting the tool gives even an untagged object a private draw key.
    pub fn set_sculpt_target(&mut self, id: Option<NodeId>) {
        if self.sculpt_target != id {
            self.sculpt_target = id;
            self.revision = None;
        }
    }

    /// Keep the mesh produced on release. No second reconstruction or upload.
    pub fn adopt_sculpt(
        &mut self,
        id: NodeId,
        base: MeshId,
        tag: std::sync::Arc<grid4d_scene::Sculpt>,
        mesh: MeshHandle,
    ) {
        if let Some(entry) = self.sculpted.get_mut(&id) {
            entry.adopt(base, tag, mesh);
        }
        self.revision = None;
    }

    /// Which level sculpted objects show (the object being sculpted always
    /// shows its Edit level). Export, Make Editable and Current State to
    /// Object ask for Render.
    pub fn set_sculpt_level(&mut self, level: grid4d_scene::SculptLevel) {
        if self.sculpt_level != Some(level) {
            self.sculpt_level = Some(level);
            self.revision = None;
        }
    }

    /// Object `id`'s sculpted mesh as shown (before hidden polygons are left
    /// out), when it has an enabled Sculpt tag.
    #[must_use]
    pub fn sculpted(&self, id: NodeId) -> Option<&MeshHandle> {
        self.sculpted.get(&id).filter(|e| e.tag.is_some()).map(|e| &e.mesh)
    }

    /// The level object `id` shows, when it has an enabled Sculpt tag.
    #[must_use]
    pub fn sculpt_level_shown(&self, id: NodeId) -> Option<usize> {
        self.sculpted.get(&id).filter(|e| e.tag.is_some()).map(|e| e.shown)
    }

    /// The frames of the points of the level the object being sculpted shows
    /// (empty at level 0: its own axes), as a brush turns its moves into
    /// offsets.
    #[must_use]
    pub fn sculpt_frames(&self, id: NodeId) -> &[Quat] {
        self.sculpted.get(&id).map_or(&[], |e| e.frames.as_slice())
    }

    /// The seconds at the current frame (from the start of time, frame 0).
    #[must_use]
    pub fn seconds(&self) -> f32 {
        let fps = if self.fps == 0 { 30 } else { self.fps };
        (self.frame / f64::from(fps)) as f32
    }

    /// Brings the evaluation up to date with `scene`. Returns `true` if it was
    /// rebuilt, `false` if the scene had not changed since the last call.
    ///
    /// Hot path: costs nothing for an unchanged scene, and a rebuild reuses every
    /// buffer, so steady state allocates nothing.
    pub fn update(&mut self, scene: &Scene) -> bool {
        if self.revision == Some(scene.revision()) {
            return false;
        }
        self.nodes.clear();
        self.sources.clear();
        self.meshes.clear();
        self.polygons.clear();
        self.colours.clear();
        let (colours, paint_target) = (&mut self.colours, self.paint_target);
        self.curves.clear();
        self.splines.clear();
        let revision = scene.revision();
        let (purpose, frame) = (self.purpose, self.frame);
        let (nodes, meshes, polygons, shown) = (&mut self.nodes, &mut self.meshes, &mut self.polygons, &mut self.shown);
        let (sculpted, sculpt_target) = (&mut self.sculpted, self.sculpt_target);
        let sculpt_choice = self.sculpt_level.unwrap_or(match purpose {
            Purpose::Editor => grid4d_scene::SculptLevel::View,
            Purpose::Render => grid4d_scene::SculptLevel::Render,
        });
        let (curves, curve_cache, splines) = (&mut self.curves, &mut self.curve_cache, &mut self.splines);
        let (generated, inputs, cage_stack) = (&mut self.generated, &mut self.inputs, &mut self.cage_stack);
        let deferring = self.deferring;
        let pictures = &self.pictures;
        let mut stale = false;
        let pending_cages = &mut self.pending_cages;
        pending_cages.clear();
        let plugin_meshes = &mut self.plugin_meshes;
        let text_meshes = &mut self.text_meshes;
        let material_stack = &mut self.material_stack;
        material_stack.clear();
        let material_layers = &mut self.material_layers;
        material_layers.clear();
        let layer_stack = &mut self.layer_stack;
        layer_stack.clear();
        let layers = scene.layers();
        let render = purpose == Purpose::Render;
        let (sources, cloner_stack) = (&mut self.sources, &mut self.cloner_stack);
        cloner_stack.clear();
        let (deformed, active, links) = (&mut self.deformed, &mut self.active, &mut self.links);
        active.clear();
        let weightings = &mut self.weightings;
        let skins = &mut self.skins;
        skins.begin();
        let mut deform_timed = false;
        let materials = scene.materials();
        // The depth of the cage being consumed (its roots wait in
        // `pending_cages`).
        // With whether the cage's curves are hidden too (a Spline Boolean's).
        let mut cage_depth: Option<(u32, bool)> = None;
        scene.walk(&mut self.walk_stack, |id, node, world, depth| {
            if cage_depth.is_some_and(|(d, _)| depth <= d) {
                cage_depth = None;
            }
            while cloner_stack.last().is_some_and(|&(d, _)| d >= depth) {
                cloner_stack.pop();
            }
            deform::leave(active, depth);
            let data = &node.data;
            // Its layer (own, else inherited) may hide it, or switch things off.
            while layer_stack.last().is_some_and(|&(d, _)| d >= depth) {
                layer_stack.pop();
            }
            let layer = if layers.is_empty() {
                None
            } else {
                let inherited = layer_stack.last().and_then(|&(_, l)| l);
                data.layer.filter(|&l| layers.contains(l)).or(inherited)
            };
            if !layers.shows(layer, render) {
                return false;
            }
            let switches = layers.switches(layer);
            // Its own parameters at the frame (borrowed unless animated).
            let kind = if switches.animation {
                data.kind_at(frame)
            } else {
                std::borrow::Cow::Borrowed(&data.kind)
            };
            let generator = generator::options(&kind, purpose).filter(|_| switches.generators);
            // A disabled generator is a plain group: its children show as they are.
            if !purpose.shows(data) || (!data.enabled && !kind.is_generator()) {
                return false;
            }
            layer_stack.push((depth, layer));
            if let Some(at) = pending_cages.iter().position(|&(c, _)| c == id) {
                let (_, curves) = pending_cages.swap_remove(at);
                if cage_depth.is_none() {
                    cage_depth = Some((depth, curves));
                }
            }
            // Its deformer children reach it and everything below it.
            deform_timed |= deform::push_children(scene, (id, depth), frame, pictures, weightings, active);
            // Its Material tags' material and layers, else the nearest ancestor's.
            while material_stack.last().is_some_and(|&(d, _, _)| d >= depth) {
                material_stack.pop();
            }
            let (inherited, inherited_layers) = material_stack
                .last()
                .map_or((None, MaterialLayers::EMPTY), |&(_, m, l)| (m, l));
            let material = data.tags.material_in(|m| materials.contains(m)).or(inherited);
            let mut shown_layers = own_layers(&data.tags, materials, material_layers);
            if shown_layers.is_empty() {
                shown_layers = inherited_layers;
            }
            material_stack.push((depth, material, shown_layers));
            // Markers (cameras, lights) keep their own colour and surface.
            let own_material = material.and_then(|m| materials.get(m));
            let mut drawable = drawable(&kind, data.display_color).map(|d| {
                let material = own_material.filter(|_| !d.marker);
                Drawable {
                    shading: Shading::of(data.tags.smoothing()),
                    color: material.map_or(d.color, |m| m.color),
                    surface: material.map_or(d.surface, Surface::of),
                    ..d
                }
            });
            let mut pick = pick_shape(&kind);
            // The surface deformers would reshape: a polygon object's shown
            // mesh or a generator's result (primitives are made on demand).
            let mut surface: Option<MeshHandle> = None;
            // Its Weights tag, with the shares of the shown mesh's points.
            let mut weights = None;
            if let ObjectKind::Polygon { mesh, components } = &*kind {
                polygons.insert(id, (mesh.clone(), components.clone()));
                let sculpt = data.tags.sculpt().filter(|t| t.enabled);
                let target = sculpt_target == Some(id);
                let mut level = 0;
                let mut colour_levels = None;
                let mesh = if sculpt.is_some() || target {
                    let choice = if target {
                        grid4d_scene::SculptLevel::Edit
                    } else {
                        sculpt_choice
                    };
                    let wanted = if paint_target == Some(id) {
                        0
                    } else {
                        sculpt.map_or(0, |t| t.level(choice))
                    };
                    let entry = match sculpted.remove(&id) {
                        Some(entry) if entry.matches(mesh, components, sculpt, wanted, target) => entry,
                        old => SculptMesh::build(mesh, components, sculpt, wanted, target, old),
                    };
                    let entry = sculpted.entry(id).or_insert(entry);
                    entry.seen = revision;
                    level = entry.shown;
                    colour_levels = entry.levels.as_ref();
                    &entry.mesh
                } else {
                    mesh
                };
                // Hidden polygons and hard edges are numbered on level 0.
                let hidden = &components.hidden().polygons;
                let hard = &components.state().hard;
                let own = mesh;
                let mesh = if level > 0 || (hidden.is_empty() && hard.is_empty()) {
                    mesh
                } else {
                    &shown_mesh(shown, id, mesh, hidden, hard).mesh
                };
                if !active.is_empty()
                    && let Some(tag) = data.tags.weights()
                {
                    let table = match colour_levels {
                        Some(levels) if level > 0 => skins.shown(id, tag.table(), mesh.id(), |table| {
                            crate::skin::refined_table(table, levels, level)
                        }),
                        _ if level == 0 && !hard.is_empty() => skins.shown(id, tag.table(), mesh.id(), |table| {
                            crate::skin::split_table(table, own, hard)
                        }),
                        _ => std::sync::Arc::clone(tag.table()),
                    };
                    weights = Some((&**tag, table));
                }
                for tag in &data.tags {
                    let grid4d_scene::Tag::VertexColour(layer) = tag else {
                        continue;
                    };
                    let mut layer = layer.clone();
                    let base = &polygons[&id].0;
                    if level > 0
                        && let Some(levels) = colour_levels
                    {
                        for i in 0..level {
                            layer.refine(levels.mesh(i));
                        }
                    }
                    // Splitting hard edges preserves corner order. Use the original
                    // indices, skipping the same hidden polygons as the shown mesh.
                    let samples = if level == 0 && (!hard.is_empty() || !hidden.is_empty()) {
                        base.mesh()
                            .faces()
                            .enumerate()
                            .filter(|(i, _)| !hidden.contains(*i))
                            .flat_map(|(_, face)| face)
                            .map(|&p| layer.at(p as usize))
                            .collect()
                    } else {
                        mesh.mesh()
                            .corner_points()
                            .iter()
                            .map(|&p| layer.at(p as usize))
                            .collect()
                    };
                    colours.entry(id).or_default().push((layer.name, samples));
                }
                meshes.insert(mesh.id(), mesh.clone());
                pick = PickShape::Mesh(mesh.id());
                surface = Some(mesh.clone());
                drawable = drawable.filter(|_| mesh.mesh().face_count() > 0).map(|d| Drawable {
                    key: MeshKey::Polygon(mesh.id()),
                    ..d
                });
            }
            let mut bounds_of_curve = None;
            let source = match &*kind {
                ObjectKind::SplinePrimitive(primitive) => Some(CurveSource::Primitive(*primitive)),
                ObjectKind::Text(text) => Some(CurveSource::Text(text.clone())),
                ObjectKind::Spline {
                    spline,
                    interpolation,
                    components,
                } => {
                    splines.insert(id, (spline.clone(), components.clone()));
                    Some(CurveSource::Editable(spline.id(), *interpolation))
                }
                ObjectKind::Ffd {
                    lattice, components, ..
                } => {
                    // Its lattice is edited in Points mode like a spline's points.
                    splines.insert(id, (lattice.clone(), components.clone()));
                    deform::Deformer::of(&kind).map(CurveSource::Deformer)
                }
                kind if deform::is_deformer(kind) => deform::Deformer::of(kind).map(CurveSource::Deformer),
                ObjectKind::PlainEffector { fields, .. }
                | ObjectKind::RandomEffector { fields, .. }
                | ObjectKind::Effector { fields, .. } => {
                    Some(CurveSource::Effector(crate::curve::InlineShapes::of(fields)))
                }
                ObjectKind::Field { field, .. } => Some(CurveSource::Field(crate::curve::FieldOutline::of(field))),
                _ => None,
            };
            if let Some(source) = source {
                let sample = || curve_of(&kind);
                let cached = match curve_cache.entry(id) {
                    std::collections::hash_map::Entry::Occupied(entry) => {
                        let cached = entry.into_mut();
                        cached.refresh(source, sample, revision);
                        cached
                    }
                    std::collections::hash_map::Entry::Vacant(entry) => {
                        entry.insert(CachedCurve::new(source, sample(), revision))
                    }
                };
                let handle = cached.handle.clone();
                pick = PickShape::Curve(handle.id());
                // The cached curve's extent (a text's needs its font).
                bounds_of_curve = handle.polyline().bounds().map(|(min, max)| Aabb {
                    min: min - Vec3::splat(0.5),
                    max: max + Vec3::splat(0.5),
                });
                // Lines in the display colour: a curve has no surface or material.
                drawable = (!handle.polyline().points.is_empty()).then_some(Drawable {
                    key: MeshKey::Curve(handle.id()),
                    shading: Shading::default(),
                    scale: Vec3::ONE,
                    color: data.display_color,
                    surface: Surface::default(),
                    unlit: true,
                    marker: false,
                });
                curves.insert(handle.id(), handle);
            }
            let mut bounds = if let Some(mesh) = &surface {
                mesh.bounds()
            } else if kind.is_spline() || deform::is_deformer(&kind) || kind.is_effector() || kind.is_field() {
                bounds_of_curve
            } else {
                kind.local_bounds()
            };
            // A plugin's mesh, drawn and picked like a polygon object's
            // (nothing when its plugin is missing: it acts as a group).
            if let ObjectKind::Plugin(object) = &*kind
                && let Some(mesh) = plugin_mesh(plugin_meshes, id, object, revision)
            {
                meshes.insert(mesh.id(), mesh.clone());
                bounds = mesh.bounds();
                pick = PickShape::Mesh(mesh.id());
                drawable = Some(Drawable {
                    key: MeshKey::Polygon(mesh.id()),
                    shading: Shading::of(data.tags.smoothing()),
                    scale: Vec3::ONE,
                    color: own_material.map_or(data.display_color, |m| m.color),
                    surface: own_material.map_or_else(Surface::default, Surface::of),
                    unlit: false,
                    marker: false,
                });
                surface = Some(mesh);
            }
            // A Text Clones' or a Fracture's pieces: its clones (made with
            // the Cloners'), its bounds theirs; a Fracture's children are
            // its pieces, not shown themselves.
            let entry = match &*kind {
                ObjectKind::TextClones { clones, .. } if data.enabled => {
                    Some(crate::text_clones::text_meshes(text_meshes, id, clones, revision))
                }
                ObjectKind::Fracture {
                    fracture,
                    source,
                    inner,
                    ..
                } if data.enabled && switches.generators => {
                    pending_cages.extend(scene.children(id).iter().map(|&c| (c, false)));
                    let mut gathered = Vec::new();
                    generator::gather_fracture(scene, id, (purpose, frame, pictures), &mut gathered).map(|_| {
                        generator::set_sculpt_level(&mut gathered, sculpt_choice);
                        let centres = match (fracture.mode, fracture.points, source) {
                            (FractureMode::Cells, CellPoints::ObjectPoints, Some(source)) => {
                                cell_centres(scene, *source, world.inverse(), frame)
                            }
                            _ => Vec::new(),
                        };
                        let key = crate::text_clones::PieceKey::Fracture(*fracture, gathered, centres);
                        let entry = crate::text_clones::piece_meshes(text_meshes, id, key, revision, |key| match key {
                            crate::text_clones::PieceKey::Fracture(settings, inputs, centres) => {
                                crate::fracture::pieces(settings, inputs, centres)
                            }
                            crate::text_clones::PieceKey::Text(_) => (Vec::new(), Vec::new()),
                        });
                        let inner_material = inner.and_then(|m| materials.get(m));
                        // The key is each piece's own, as for the template.
                        entry.inner_template = entry.pieces.first().map(|(first, _)| Drawable {
                            key: MeshKey::Polygon(first.id()),
                            shading: Shading::of(data.tags.smoothing()),
                            scale: Vec3::ONE,
                            color: inner_material.or(own_material).map_or(data.display_color, |m| m.color),
                            surface: inner_material
                                .or(own_material)
                                .map_or_else(Surface::default, Surface::of),
                            unlit: false,
                            marker: false,
                        });
                        entry
                    })
                }
                _ => None,
            };
            if let Some(entry) = entry {
                let mut all: Option<Aabb> = None;
                for mesh in entry.inner.iter().flatten() {
                    meshes.insert(mesh.id(), mesh.clone());
                }
                for (mesh, pivot) in &entry.pieces {
                    meshes.insert(mesh.id(), mesh.clone());
                    if let Some(b) = mesh.bounds() {
                        let b = Aabb {
                            min: b.min + *pivot,
                            max: b.max + *pivot,
                        };
                        all = Some(all.map_or(b, |a| a.union(b)));
                    }
                }
                bounds = all;
                pick = PickShape::Clones;
                // The key is each piece's own (filled in when its clone is made).
                entry.template = entry.pieces.first().map(|(first, _)| Drawable {
                    key: MeshKey::Polygon(first.id()),
                    shading: Shading::of(data.tags.smoothing()),
                    scale: Vec3::ONE,
                    color: own_material.map_or(data.display_color, |m| m.color),
                    surface: own_material.map_or_else(Surface::default, Surface::of),
                    unlit: false,
                    marker: false,
                });
            }
            if let Some(options) = generator.filter(|_| data.enabled) {
                if let Some(result) = generated_mesh(
                    generated,
                    inputs,
                    cage_stack,
                    scene,
                    id,
                    options,
                    revision,
                    purpose,
                    frame,
                    pictures,
                    deferring,
                    self.sculpt_level,
                ) {
                    stale |= result.stale;
                    let mesh = &result.mesh;
                    if mesh.mesh().face_count() > 0 {
                        surface = Some(mesh.clone());
                        meshes.insert(mesh.id(), mesh.clone());
                        bounds = mesh.bounds();
                        pick = PickShape::Mesh(mesh.id());
                        // Its own Phong tag, else the cage's.
                        let cage_tags = scene.children(id).first().and_then(|&c| scene.get(c));
                        let tags = if data.tags.tag_index(TagKind::Phong).is_some() {
                            &data.tags
                        } else {
                            cage_tags.map_or(&data.tags, |cage| &cage.data.tags)
                        };
                        // Its material (own or inherited), else the cage's, else the cage's colour.
                        let cage_material =
                            cage_tags.and_then(|cage| cage.data.tags.material_in(|m| materials.contains(m)));
                        if shown_layers.is_empty()
                            && let Some(cage) = cage_tags
                        {
                            shown_layers = own_layers(&cage.data.tags, materials, material_layers);
                        }
                        let shown = material.or(cage_material).and_then(|m| materials.get(m));
                        drawable = Some(Drawable {
                            key: MeshKey::Polygon(mesh.id()),
                            shading: Shading::of(tags.smoothing()),
                            scale: Vec3::ONE,
                            color: shown.map_or(result.colour, |m| m.color),
                            surface: shown.map_or_else(Surface::default, Surface::of),
                            unlit: false,
                            marker: false,
                        });
                    }
                    // A generator of curves draws and picks its curve.
                    if let Some(handle) = &result.curve {
                        pick = PickShape::Curve(handle.id());
                        bounds = handle.polyline().bounds().map(|(min, max)| Aabb {
                            min: min - Vec3::splat(0.5),
                            max: max + Vec3::splat(0.5),
                        });
                        drawable = (!handle.polyline().points.is_empty()).then_some(Drawable {
                            key: MeshKey::Curve(handle.id()),
                            shading: Shading::default(),
                            scale: Vec3::ONE,
                            color: data.display_color,
                            surface: Surface::default(),
                            unlit: true,
                            marker: false,
                        });
                        curves.insert(handle.id(), handle.clone());
                    }
                }
                // A Subdivision Surface hides its cage, a Boolean its two
                // inputs: the spline generators' inputs are curves, drawn
                // anyway, and anything else under them is not used and stays
                // as it is.
                let solids = |c: &NodeId| (*c, false);
                match options {
                    Options::Subdivision(_) => pending_cages.extend(scene.children(id).first().map(solids)),
                    Options::Boolean(_) => pending_cages.extend(scene.children(id).iter().take(2).map(solids)),
                    Options::Symmetry(_) | Options::Join(_) | Options::Reduce(_) => {
                        pending_cages.extend(scene.children(id).iter().map(solids));
                    }
                    // A Spline Boolean's splines are replaced by its curve.
                    Options::SplineBoolean(_) => pending_cages.extend(scene.children(id).iter().map(|&c| (c, true))),
                    Options::Extrude { .. } | Options::Lathe(_) | Options::Sweep(_) | Options::Loft(_) => {}
                }
            }
            // Deformers reaching it reshape its surface (not a cage's: the
            // generator takes those, nor a deformer's or a curve's).
            if cage_depth.is_none()
                && !active.is_empty()
                && let Some(d) = drawable.filter(|d| !d.unlit && !d.marker)
            {
                let base = match surface.take() {
                    Some(mesh) => Some(Base::Mesh(mesh)),
                    None if !matches!(d.key, MeshKey::Polygon(_)) => Some(Base::Primitive(kind.clone().into_owned())),
                    None => None,
                };
                if let Some(base) = base {
                    let object = deform::Object {
                        scene,
                        tags: &data.tags,
                        weights,
                        frame,
                        pictures,
                    };
                    deform::chain(active, (scene.world_matrix_at(id, frame), object), skins, links);
                    // (None: only a Skin reaches it and it has no weights, or
                    // its joints are where they were.)
                    if !links.is_empty()
                        && let Some(entry) = deform::deformed(deformed, id, base, links, revision)
                    {
                        let mesh = &entry.mesh;
                        meshes.insert(mesh.id(), mesh.clone());
                        // Under a Point Offsets deformer, component modes
                        // show and pick the deformed points (same numbering).
                        if links.iter().any(|l| l.offsets().is_some())
                            && let Some((own, _)) = polygons.get_mut(&id)
                            && own.mesh().point_count() == mesh.mesh().point_count()
                            && own.mesh().face_count() == mesh.mesh().face_count()
                        {
                            *own = mesh.clone();
                        }
                        pick = PickShape::Mesh(mesh.id());
                        bounds = mesh.bounds();
                        drawable = Some(Drawable {
                            key: MeshKey::Polygon(mesh.id()),
                            scale: Vec3::ONE,
                            ..d
                        });
                    }
                }
            }
            if cage_depth.is_some_and(|(_, curves)| curves || !kind.is_spline()) {
                // Part of a cage: the generator shows it. (Splines stay drawn:
                // curves are guides, and an Extrude's input is edited as one.)
                drawable = None;
                pick = PickShape::None;
            }
            if let Some(&(cloner_depth, cloner)) = cloner_stack.last() {
                // Shown by the clones: a child of the Cloner with everything
                // below it (deformers have done their work; light and camera
                // markers are not cloned).
                if !deform::is_deformer(&kind) && !kind.is_effector() && !kind.is_field() {
                    sources.push(Source {
                        cloner,
                        top: depth == cloner_depth + 1,
                        node: nodes.len(),
                        kind: kind.tag(),
                        bounds,
                        drawable: drawable.filter(|d| !d.marker),
                        pick,
                        materials: shown_layers,
                    });
                }
                drawable = None;
                pick = PickShape::None;
            }
            if data.enabled && switches.generators && matches!(*kind, ObjectKind::Cloner { .. }) {
                cloner_stack.push((depth, id));
            }
            // A locked layer's objects cannot be picked in the views.
            if switches.locked {
                pick = PickShape::None;
            }
            nodes.push(EvaluatedNode {
                id,
                kind: kind.tag(),
                depth,
                world: *world,
                bounds,
                drawable,
                pick,
                materials: shown_layers,
                unlit: 0,
            });
            true
        });
        // Deformers' fields that read the time change every frame too.
        self.animated = deform_timed
            || self
                .nodes
                .iter()
                .any(|n| scene.get(n.id).is_some_and(|node| !node.data.tracks.is_empty()));
        if self.animated {
            animate(scene, &mut self.nodes, self.frame, &mut self.world_stack);
        }
        self.riding.riders.clear();
        if self.nodes.iter().any(|n| {
            scene
                .get(n.id)
                .is_some_and(|node| node.data.tags.along_path().is_some())
        }) {
            apply_paths(
                scene,
                self.frame,
                &mut self.nodes,
                &self.curves,
                &mut self.aim_index,
                &mut self.aim_stack,
                &mut self.riding,
            );
        }
        if self
            .nodes
            .iter()
            .any(|n| scene.get(n.id).is_some_and(|node| node.data.tags.aim().is_some()))
        {
            apply_aims(scene, &mut self.nodes, &mut self.aim_index, &mut self.aim_stack);
        }
        // Simulated objects where the simulation put them.
        crate::overrides::apply(&self.overrides, &mut self.nodes, &mut self.override_stack);
        crate::skeleton::joints(scene, &self.nodes, &mut self.joints);
        // Clones follow their Cloner where animation, Target tags and the
        // simulation put it.
        self.instances.clear();
        self.recorded.clear();
        let previous = self
            .history
            .as_deref()
            .and_then(|h| h.frame((self.frame as i32).saturating_sub(1)));
        let timing = Timing {
            fps: self.pictures.fps(),
            previous,
        };
        build_instances(
            scene,
            (self.frame, self.seconds(), self.field_preview),
            (&timing, &mut self.recorded),
            &self.pictures,
            &mut self.nodes,
            (&self.meshes, &self.curves, &self.text_meshes),
            &self.sources,
            &mut self.cloning,
            &mut self.instances,
        );
        // Fields that read the time change every frame.
        self.animated |= self.cloning.timed;
        // Trails of paths and connected clones (step 18.8).
        self.animated |= trails_pass(
            scene,
            self.frame,
            self.history.as_deref(),
            (&mut self.nodes, &self.instances, &mut self.curves),
            &mut self.recorded,
        );
        // Simulated clones where the simulation put them.
        crate::overrides::apply_clones(&self.overrides, &mut self.instances, &mut self.nodes);
        // What Instances show again, the clones included.
        build_object_instances(
            scene,
            &self.nodes,
            &mut self.instance_index,
            &mut self.instance_stack,
            &mut self.instances,
        );
        // The lights where animation and Target tags put them.
        self.lights.clear();
        for node in &self.nodes {
            let Some(kind) = scene.get(node.id).map(|n| n.data.kind_at(self.frame)) else {
                continue;
            };
            let ObjectKind::Light {
                color,
                intensity,
                light_type,
                details,
                shadow,
                ..
            } = *kind
            else {
                continue;
            };
            let group = match &*kind {
                ObjectKind::Light { group, .. } => group_index(&mut self.light_groups, group),
                _ => 0,
            };
            self.lights.push(EvaluatedLight {
                id: node.id,
                group,
                light_type,
                position: node.world.w_axis.truncate(),
                direction: node.world.transform_vector3(Vec3::NEG_Z).normalize_or(Vec3::NEG_Z),
                x_axis: node.world.x_axis.truncate(),
                y_axis: node.world.y_axis.truncate(),
                z_scale: node.world.z_axis.truncate().length(),
                color: color.map(|c| c * intensity),
                details,
                shadow,
                link: None,
            });
        }
        link_lights(scene, &mut self.lights, &mut self.nodes, &mut self.instances);
        // The topmost visible Sky or Environment surrounds the scene.
        self.environment = self.nodes.iter().find_map(|node| {
            let kind = scene.get(node.id).map(|n| n.data.kind_at(self.frame))?;
            let axes = glam::Mat3::from_mat4(node.world);
            match &*kind {
                ObjectKind::Sky(sky) => Some(crate::EvaluatedEnvironment {
                    id: node.id,
                    group: group_index(&mut self.light_groups, &sky.group),
                    visible: sky.visible,
                    surround: crate::Surround::Sky(crate::SkyModel::new(sky, axes.z_axis)),
                }),
                ObjectKind::Environment(environment) => Some(crate::EvaluatedEnvironment {
                    id: node.id,
                    group: group_index(&mut self.light_groups, &environment.group),
                    visible: environment.visible,
                    surround: crate::Surround::Picture(crate::PictureSurround::new(
                        environment,
                        crate::sky::rotation_of(axes),
                    )),
                }),
                _ => None,
            }
        });
        // Objects gone, hidden or with nothing hidden any more.
        self.shown.retain(|_, entry| self.meshes.contains_key(&entry.mesh.id()));
        self.generated.retain(|_, entry| entry.seen == revision);
        self.stale = stale;
        self.plugin_meshes.retain(|_, entry| entry.seen == revision);
        self.text_meshes.retain(|_, entry| entry.seen == revision);
        self.deformed.retain(|_, entry| entry.seen == revision);
        self.sculpted.retain(|_, entry| entry.seen == revision);
        self.curve_cache.retain(|_, entry| entry.seen == revision);
        let used = &self.cloning.used;
        self.cloning.surfaces.retain(|id, _| used.contains(id));
        self.revision = Some(scene.revision());
        true
    }

    /// Visible nodes in Object Manager pre-order.
    #[must_use]
    pub fn nodes(&self) -> &[EvaluatedNode] {
        &self.nodes
    }

    /// The visible joints in Object Manager pre-order, each after the one
    /// above it. For a final render too: nothing there draws them.
    #[must_use]
    pub fn joints(&self) -> &[crate::EvaluatedJoint] {
        &self.joints
    }

    /// Whether `id`'s Along Path tag put it on its path in the last update
    /// (its place then is not its transform's).
    #[must_use]
    pub fn on_path(&self, id: NodeId) -> bool {
        self.riding.riders.contains(&id)
    }

    /// The clones of the visible, enabled Cloners (by Cloner in pre-order, in
    /// clone order).
    #[must_use]
    pub fn instances(&self) -> &[EvaluatedInstance] {
        &self.instances
    }

    /// The Material tags a node or instance shows (its `materials`), bottom
    /// first.
    #[must_use]
    pub fn material_layers(&self, layers: MaterialLayers) -> &[MaterialLayer] {
        let start = usize::try_from(layers.start).unwrap_or(usize::MAX);
        self.material_layers
            .get(start..start.saturating_add(layers.len()))
            .unwrap_or(&[])
    }

    /// The visible light objects, in Object Manager pre-order.
    #[must_use]
    pub fn lights(&self) -> &[EvaluatedLight] {
        &self.lights
    }

    /// The light groups' names: a light's (or surround's) `group` `n` (from
    /// 1) names `light_groups()[n - 1]`; 0 is no group.
    #[must_use]
    pub fn light_groups(&self) -> &[String] {
        &self.light_groups
    }

    /// What surrounds the scene: the topmost visible Sky or Environment in
    /// the Object Manager (the others are ignored).
    #[must_use]
    pub const fn environment(&self) -> Option<&crate::EvaluatedEnvironment> {
        self.environment.as_ref()
    }

    /// The mesh behind a [`MeshKey::Polygon`](crate::MeshKey::Polygon) or
    /// [`PickShape::Mesh`], if a visible object uses it.
    #[must_use]
    pub fn mesh(&self, id: MeshId) -> Option<&MeshHandle> {
        self.meshes.get(&id)
    }

    /// The shown placements of Matrix `id` (world space), in order; none for
    /// other objects (step 18.6).
    pub fn matrix_placements(&self, id: NodeId) -> impl Iterator<Item = Mat4> + '_ {
        let range = self
            .nodes
            .iter()
            .any(|n| n.id == id && n.kind == ObjectKindTag::Matrix)
            .then(|| self.cloning.final_ranges.iter().find(|(owner, _)| *owner == id))
            .flatten()
            .map_or(0..0, |(_, range)| range.clone());
        self.cloning
            .finals
            .get(range)
            .unwrap_or(&[])
            .iter()
            .filter(|f| f.visible)
            .map(|f| f.world)
    }

    /// A visible editable spline's node, curve and components; `None` for
    /// anything else (hidden, not an editable spline).
    #[must_use]
    pub fn spline(&self, id: NodeId) -> Option<(&EvaluatedNode, &SplineHandle, &Components)> {
        let (spline, components) = self.splines.get(&id)?;
        let node = self.nodes.iter().find(|n| n.id == id)?;
        Some((node, spline, components))
    }

    /// A visible spline's sampled curve, by the id its drawable and pick shape
    /// carry.
    #[must_use]
    pub fn curve(&self, id: CurveId) -> Option<&CurveHandle> {
        self.curves.get(&id)
    }

    /// The mesh deformers made of `id` in the last update (its shape as shown);
    /// `None` when no deformer reaches it, or it is hidden.
    #[must_use]
    pub fn deformed(&self, id: NodeId) -> Option<&MeshHandle> {
        self.deformed
            .get(&id)
            .map(|entry| &entry.mesh)
            .filter(|mesh| self.meshes.contains_key(&mesh.id()))
    }

    /// A visible polygon object's node, own mesh (hidden polygons included: the
    /// indices components refer to) and components; `None` for anything else
    /// (hidden, not a polygon object). Under a Point Offsets deformer the
    /// mesh is the deformed one (the same points and faces, where edits of
    /// its points become offsets).
    #[must_use]
    pub fn polygon(&self, id: NodeId) -> Option<(&EvaluatedNode, &MeshHandle, &Components)> {
        let (mesh, components) = self.polygons.get(&id)?;
        let node = self.nodes.iter().find(|n| n.id == id)?;
        Some((node, mesh, components))
    }
}

/// Scratch space and caches for making clones.
#[derive(Debug, Default)]
struct Cloning {
    /// The enabled Cloners, deepest first: (depth, index in `nodes`).
    order: Vec<(u32, usize)>,
    /// The Cloners done so far and their instances' range.
    built: Vec<(NodeId, usize, usize)>,
    /// Cloners inside other Cloners (their clones are their outer Cloner's).
    nested: Vec<NodeId>,
    placements: Vec<Mat4>,
    /// Each placement's UV (its place in the layout), and the layouts'
    /// own buffers.
    uvs: Vec<Vec2>,
    layout: cloner::Scratch,
    /// Along Spline's curve in the Cloner's space.
    curve: Vec<Vec3>,
    /// Per clone of the current Cloner: its weight and whether it shows
    /// (step 18.4; hidden clones make no instances).
    weight: Vec<f32>,
    visible: Vec<bool>,
    /// An effector's Clone Selection layers: their place in `layers`, the
    /// selection's name.
    maps: Vec<(usize, String)>,
    /// Object mode's objects that are primitives, as meshes, kept while used.
    surfaces: HashMap<NodeId, (ObjectKind, MeshHandle)>,
    used: Vec<NodeId>,
    /// The current Cloner's effectors: settings, world → effector space,
    /// what it does, and its field list's resolved layers (a range of
    /// `layers`).
    effects: Vec<(NodeId, Effector, Mat4, Act, std::ops::Range<usize>)>,
    /// Along Spline effectors' curves (world space; `Act::Along` ranges), a
    /// curve's running lengths, the Spacing effector's buffers.
    paths: Vec<Vec3>,
    lengths: Vec<f32>,
    spacing: grid4d_geom::spacing::Scratch,
    factors: Vec<f32>,
    /// Every Cloner, Matrix and Text Clones built so far: its clones' final
    /// placements, colours, UVs and visibility, for Copy From effectors,
    /// Cloners on a Matrix and the viewport's Matrix drawing.
    finals: Vec<Final>,
    final_ranges: Vec<(NodeId, std::ops::Range<usize>)>,
    /// A Matrix's shown placements in a Cloner's space, and their UVs.
    matrix_in: Vec<Mat4>,
    matrix_uvs: Vec<Vec2>,
    /// The previewed effector's values per clone (empty: no preview here).
    shown: Vec<f32>,
    layers: Vec<Resolved>,
    /// Per clone of the current Cloner: its matrix, and its colour as
    /// `colour × keep + tint`.
    clones: Vec<Mat4>,
    keep: Vec<f32>,
    tint: Vec<[f32; 3]>,
    /// Field sampling: the clones in an effector's space, their values.
    points: Vec<Vec3>,
    values: Vec<f32>,
    scratch: grid4d_geom::field::Scratch,
    /// A field list read the time in the last update (a moving noise, a
    /// formula of `t`): every frame needs a new evaluation.
    pub(crate) timed: bool,
}

/// What time-dependent effectors and layers need (step 18.8): the frame
/// rate, and what the frame before recorded (none: the first frame, or no
/// history).
struct Timing<'a> {
    fps: u32,
    previous: Option<&'a crate::HistoryFrame>,
}

impl Timing<'_> {
    /// Seconds per frame (30 frames a second when the rate is unknown).
    fn dt(&self) -> f32 {
        1.0 / if self.fps == 0 { 30 } else { self.fps } as f32
    }
}

/// A clone as built: where it is (world space), its colour as `c × keep +
/// tint`, its UV and whether it shows.
#[derive(Clone, Copy, Debug)]
struct Final {
    world: Mat4,
    keep: f32,
    tint: [f32; 3],
    uv: Vec2,
    visible: bool,
}

/// What an effector does to the clones beside its shared settings, its links
/// resolved for this evaluation (step 18.5).
#[derive(Clone, Debug)]
enum Act {
    Plain,
    Random,
    /// Its picture (none: it does nothing).
    Picture(
        grid4d_geom::effector::PictureEffector,
        Option<grid4d_geom::field::SharedGrey>,
    ),
    Step(grid4d_geom::effector::StepEffector),
    Time,
    /// The point the clones turn towards (world space).
    LookAt(grid4d_geom::effector::LookAt, Vec3),
    Spacing(grid4d_geom::effector::Spacing),
    /// The mesh and the matrix from the world into its space.
    Volume(MeshHandle, Mat4, bool),
    /// Its curve in `paths`, closed or not.
    Along(grid4d_geom::effector::AlongSplineEffector, std::ops::Range<usize>, bool),
    /// The source's clones in `finals`.
    Copy(grid4d_geom::effector::CopyFrom, std::ops::Range<usize>),
    /// The placements before it, arriving late (step 18.8).
    Delay(grid4d_geom::follow::Follow),
    /// A missing link: nothing.
    Nothing,
}

/// One frame of a Delay effector's clone: from `before` towards `target`
/// (Average: the mean of its targets over the last frames, read from the
/// history).
fn delayed(
    follow: &grid4d_geom::follow::Follow,
    before: &crate::history::DelayState,
    target: (Vec3, Vec3, Quat),
    timing: &Timing<'_>,
    _key: (NodeId, NodeId),
    _index: usize,
) -> crate::history::DelayState {
    let dt = timing.dt();
    let goal = match follow.mode {
        // The targets so far are averaged by the step itself: the mean of
        // the last frames' targets, kept as a running mean.
        grid4d_geom::follow::FollowMode::Average => {
            let n = follow.frames.clamp(1, grid4d_geom::follow::Follow::MAX_FRAMES) as f32;
            (
                before.position + (target.0 - before.position) / n,
                before.scale + (target.1 - before.scale) / n,
                before.rotation.slerp(target.2, 1.0 / n),
            )
        }
        grid4d_geom::follow::FollowMode::Blend | grid4d_geom::follow::FollowMode::Spring => target,
    };
    if follow.mode == grid4d_geom::follow::FollowMode::Average {
        return crate::history::DelayState {
            position: goal.0,
            scale: goal.1,
            rotation: goal.2.normalize(),
            velocity: Vec3::ZERO,
            scale_velocity: Vec3::ZERO,
            target,
        };
    }
    let (position, velocity) = follow.step(before.position, before.velocity, goal.0, dt);
    let (scale, scale_velocity) = follow.step(before.scale, before.scale_velocity, goal.1, dt);
    // Turns blend (a spring's share for its stiffness).
    let share = match follow.mode {
        grid4d_geom::follow::FollowMode::Spring => (follow.strength * 0.5).clamp(0.0, 1.0),
        _ => follow.strength.clamp(0.0, 1.0),
    };
    let to = if before.rotation.dot(goal.2) < 0.0 {
        -goal.2
    } else {
        goal.2
    };
    crate::history::DelayState {
        position,
        scale,
        rotation: before.rotation.slerp(to, share).normalize(),
        velocity,
        scale_velocity,
        target,
    }
}

/// Trails (step 18.8): each Trails object's traced things where they are
/// now are recorded, and its curve made — through them (Connect) or along
/// their positions over the recorded frames before (Paths) — and shown as
/// its node's curve. Whether any Trails object exists (it changes with time).
fn trails_pass(
    scene: &Scene,
    frame: f64,
    history: Option<&crate::History>,
    (nodes, instances, curves): (
        &mut [EvaluatedNode],
        &[EvaluatedInstance],
        &mut HashMap<CurveId, CurveHandle>,
    ),
    recorded: &mut crate::HistoryFrame,
) -> bool {
    use grid4d_scene::{TrailMode, Trails};
    let mut any = false;
    for at in 0..nodes.len() {
        if nodes[at].kind != ObjectKindTag::Trails {
            continue;
        }
        let id = nodes[at].id;
        let Some(ObjectKind::Trails(trails)) = scene.get(id).map(|n| n.data.kind_at(frame).into_owned()) else {
            continue;
        };
        any = true;
        // Where each traced thing is now: an object's clones, else its origin.
        let mut now: Vec<((NodeId, u32), Vec3)> = Vec::new();
        for &object in &trails.objects {
            let mut cloned = false;
            for clone in instances.iter().filter(|c| c.owner == object) {
                cloned = true;
                if now.last().is_none_or(|(k, _)| *k != (object, clone.index)) {
                    now.push(((object, clone.index), clone.world.w_axis.truncate()));
                }
            }
            if !cloned && let Some(node) = nodes.iter().find(|n| n.id == object) {
                now.push(((object, 0), node.world.w_axis.truncate()));
            }
        }
        let mut lines = Polyline::default();
        let into = nodes[at].world.inverse();
        let mut push = |points: &[Vec3], closed: bool| {
            if points.len() < 2 {
                return;
            }
            let points: Vec<Vec3> = if trails.smooth {
                catmull_rom(points, closed)
            } else {
                points.to_vec()
            };
            let start = lines.points.len();
            lines.points.extend(points.iter().map(|&p| into.transform_point3(p)));
            lines.segments.push(grid4d_geom::spline::Segment {
                count: u32::try_from(lines.points.len() - start).unwrap_or(u32::MAX),
                closed,
            });
        };
        match trails.mode {
            TrailMode::Connect => {
                let points: Vec<Vec3> = now.iter().map(|(_, p)| *p).collect();
                push(&points, trails.close);
            }
            TrailMode::Paths => {
                let current = frame as i32;
                let first = history.map_or(current, |h| {
                    if trails.last_frames {
                        (current - i32::try_from(trails.frames.clamp(1, Trails::MAX_FRAMES)).unwrap_or(1) + 1)
                            .max(h.start())
                    } else {
                        h.start()
                    }
                });
                let step = i32::try_from(trails.step.clamp(1, Trails::MAX_STEP)).unwrap_or(1);
                for &(key, here) in &now {
                    let mut points: Vec<Vec3> = (first..current)
                        .filter(|g| (g - first) % step == 0)
                        .filter_map(|g| {
                            let traces = history?.frame(g)?.traces(id)?;
                            traces.iter().find(|(k, _)| *k == key).map(|(_, p)| *p)
                        })
                        .collect();
                    points.push(here);
                    push(&points, false);
                }
            }
        }
        recorded.traces.push((id, now.into()));
        let handle = CurveHandle::new(lines);
        let node = &mut nodes[at];
        node.bounds = handle.polyline().bounds().map(|(min, max)| Aabb {
            min: min - Vec3::splat(0.5),
            max: max + Vec3::splat(0.5),
        });
        let colour = scene.get(id).map_or([1.0; 3], |n| n.data.display_color);
        node.drawable = (!handle.polyline().points.is_empty()).then_some(Drawable {
            key: MeshKey::Curve(handle.id()),
            shading: Shading::default(),
            scale: Vec3::ONE,
            color: colour,
            surface: Surface::default(),
            unlit: true,
            marker: false,
        });
        node.pick = PickShape::Curve(handle.id());
        curves.insert(handle.id(), handle);
    }
    any
}

/// A Catmull-Rom curve through `points`, four samples a span.
fn catmull_rom(points: &[Vec3], closed: bool) -> Vec<Vec3> {
    let n = points.len();
    let at = |i: isize| -> Vec3 {
        if closed {
            points[i.rem_euclid(n as isize) as usize]
        } else {
            points[i.clamp(0, n as isize - 1) as usize]
        }
    };
    let spans = if closed { n } else { n - 1 };
    let mut out = Vec::with_capacity(spans * 4 + 1);
    for span in 0..spans {
        let i = span as isize;
        let (p0, p1, p2, p3) = (at(i - 1), at(i), at(i + 1), at(i + 2));
        for k in 0..4 {
            let t = k as f32 / 4.0;
            let (t2, t3) = (t * t, t * t * t);
            out.push(
                ((p1 * 2.0)
                    + (p2 - p0) * t
                    + (p0 * 2.0 - p1 * 5.0 + p2 * 4.0 - p3) * t2
                    + (p1 * 3.0 - p0 - p2 * 3.0 + p3) * t3)
                    * 0.5,
            );
        }
    }
    if !closed {
        out.push(points[n - 1]);
    }
    out
}

/// A Fracture's cells' centres from object `source`: its points (a polygon
/// object's, a primitive's), taken into the Fracture's space by `inverse`.
fn cell_centres(scene: &Scene, source: NodeId, inverse: Mat4, frame: f64) -> Vec<Vec3> {
    let Some(node) = scene.get(source) else {
        return Vec::new();
    };
    let into = inverse * scene.world_matrix_at(source, frame);
    let kind = node.data.kind_at(frame);
    let made;
    let points = match &*kind {
        ObjectKind::Polygon { mesh, .. } => mesh.mesh().points(),
        kind => match crate::editable_mesh(kind) {
            Some(mesh) => {
                made = mesh;
                made.points()
            }
            None => return Vec::new(),
        },
    };
    points
        .iter()
        .take(grid4d_geom::fracture::MAX_CELLS)
        .map(|&p| into.transform_point3(p))
        .collect()
}

/// Whether `point` (world space) lies inside the closed mesh `mesh` placed by
/// the inverse `to_mesh`: an odd number of crossings along a ray.
fn inside(mesh: &MeshHandle, to_mesh: Mat4, point: Vec3) -> bool {
    // An unusual direction, so rays seldom run along edges.
    const DIRECTION: Vec3 = Vec3::new(0.573_462, 0.621_855, 0.533_413);
    let dir = to_mesh.transform_vector3(DIRECTION);
    let mut origin = to_mesh.transform_point3(point);
    let mut crossings = 0u32;
    for _ in 0..256 {
        let Some(hit) = mesh.raycast(origin, dir) else { break };
        crossings += 1;
        origin += dir * (hit.t + 1e-3);
    }
    crossings % 2 == 1
}

/// A field value's preview colour: blue at 0 to yellow at 1 (linear RGB).
pub fn value_colour(value: f32) -> [f32; 3] {
    let v = value.clamp(0.0, 1.0);
    let (low, high) = ([0.05, 0.12, 0.75], [1.0, 0.85, 0.1]);
    [0, 1, 2].map(|i| low[i] + (high[i] - low[i]) * v)
}

/// `list` (of an effector at `owner_world`) as layers ready to sample in the
/// effector's space, appended to `layers`; field objects are read at `frame`
/// where evaluation placed them. Returns whether any reads the time.
fn resolve_fields(
    scene: &Scene,
    (frame, pictures): (f64, &crate::Pictures),
    nodes: &[EvaluatedNode],
    list: &grid4d_scene::FieldList,
    owner_world: Mat4,
    layers: &mut Vec<Resolved>,
    maps: &mut Vec<(usize, String)>,
) -> bool {
    let world_of = |id: NodeId| {
        nodes
            .iter()
            .find(|n| n.id == id)
            .map_or_else(|| scene.world_matrix_at(id, frame), |n| n.world)
    };
    deform::resolve_layers(
        scene,
        list,
        (owner_world, frame, pictures),
        world_of,
        layers,
        Some(maps),
    )
}

/// Along Spline's curve (object `target`'s first run) in the space `inverse`
/// takes the world to, into `out`: the curve evaluation cached for it when
/// it is shown, else made from the object. Whether it closes; `None` when
/// `target` has no curve.
fn curve_into(
    scene: &Scene,
    frame: f64,
    (nodes, curves): (&[EvaluatedNode], &HashMap<CurveId, CurveHandle>),
    target: NodeId,
    inverse: Mat4,
    out: &mut Vec<Vec3>,
) -> Option<bool> {
    let shown = nodes.iter().find(|n| n.id == target);
    path_into(scene, frame, (shown, curves), target, inverse, out)
}

/// [`curve_into`] with `target`'s node already found (`shown`, when visible).
fn path_into(
    scene: &Scene,
    frame: f64,
    (shown, curves): (Option<&EvaluatedNode>, &HashMap<CurveId, CurveHandle>),
    target: NodeId,
    inverse: Mat4,
    out: &mut Vec<Vec3>,
) -> Option<bool> {
    out.clear();
    let world = shown.map_or_else(|| scene.world_matrix_at(target, frame), |n| n.world);
    let into = inverse * world;
    let cached = shown.and_then(|n| match n.pick {
        PickShape::Curve(id) => curves.get(&id),
        _ => None,
    });
    let made;
    let polyline = match cached {
        Some(handle) => handle.polyline(),
        None => {
            made = deform::path_of(scene, target, frame)?;
            &made
        }
    };
    let (points, closed) = polyline.runs().next()?;
    out.extend(points.iter().map(|&p| into.transform_point3(p)));
    Some(closed)
}

/// What clones are made of: the shown meshes, the curves, Text Clones' pieces.
type Shapes<'a> = (
    &'a HashMap<MeshId, MeshHandle>,
    &'a HashMap<CurveId, CurveHandle>,
    &'a HashMap<NodeId, crate::text_clones::TextMeshes>,
);

#[allow(clippy::too_many_arguments, reason = "the evaluation's buffers, borrowed apart")]
fn build_instances(
    scene: &Scene,
    (frame, seconds, preview): (f64, f32, Option<NodeId>),
    (timing, recorded): (&Timing<'_>, &mut crate::HistoryFrame),
    pictures: &crate::Pictures,
    nodes: &mut [EvaluatedNode],
    (meshes, curves, texts): Shapes<'_>,
    sources: &[Source],
    cloning: &mut Cloning,
    instances: &mut Vec<EvaluatedInstance>,
) {
    let Cloning {
        order,
        built,
        nested,
        placements,
        uvs,
        layout: layout_scratch,
        curve,
        weight,
        visible,
        maps,
        surfaces,
        used,
        effects,
        layers,
        clones,
        keep,
        tint,
        points,
        values,
        scratch,
        timed,
        shown,
        paths,
        lengths,
        spacing: spacing_scratch,
        factors,
        finals,
        final_ranges,
        matrix_in,
        matrix_uvs,
    } = cloning;
    *timed = false;
    finals.clear();
    final_ranges.clear();
    order.clear();
    built.clear();
    nested.clear();
    used.clear();
    for (index, node) in nodes.iter().enumerate() {
        if matches!(
            node.kind,
            ObjectKindTag::Cloner | ObjectKindTag::Matrix | ObjectKindTag::TextClones | ObjectKindTag::Fracture
        ) && scene.get(node.id).is_some_and(|n| n.data.enabled)
            && scene.layer_switches(node.id).generators
        {
            order.push((node.depth, index));
        }
    }
    // Matrices first (others place clones on them); then deepest first; at
    // one depth in the order of the Object Manager (a Copy From effector
    // reads what was built before its own).
    order.sort_unstable_by_key(|&(depth, index)| {
        (
            nodes[index].kind != ObjectKindTag::Matrix,
            std::cmp::Reverse(depth),
            index,
        )
    });
    nested.extend(
        sources
            .iter()
            .filter_map(|s| nodes.get(s.node))
            .filter(|n| n.kind == ObjectKindTag::Cloner)
            .map(|n| n.id),
    );
    for &(_, at) in order.iter() {
        let (owner, world) = (nodes[at].id, nodes[at].world);
        let Some(kind) = scene.get(owner).map(|n| n.data.kind_at(frame)) else {
            continue;
        };
        // What it lays out: a Cloner's or Matrix's layout, or a Text Clones'
        // pieces.
        let (cloner, object, effectors, text) = match &*kind {
            ObjectKind::Cloner {
                cloner,
                object,
                effectors,
            }
            | ObjectKind::Matrix {
                cloner,
                object,
                effectors,
                ..
            } => (*cloner, *object, effectors, None),
            ObjectKind::TextClones { effectors, .. } | ObjectKind::Fracture { effectors, .. } => {
                (cloner::Cloner::default(), None, effectors, texts.get(&owner))
            }
            _ => continue,
        };
        let matrix = matches!(&*kind, ObjectKind::Matrix { .. });
        let Some(tags) = scene.get(owner).map(|n| &n.data.tags) else {
            continue;
        };
        // Its enabled effectors, where they are (hidden ones work too), and
        // their field lists.
        effects.clear();
        layers.clear();
        paths.clear();
        for &id in effectors {
            let Some(node) = scene.get(id).filter(|n| n.data.enabled) else {
                continue;
            };
            let effector_kind = node.data.kind_at(frame);
            let (Some(effector), Some(fields)) = (effector_kind.effector(), effector_kind.fields()) else {
                continue;
            };
            let at = nodes
                .iter()
                .find(|n| n.id == id)
                .map_or_else(|| scene.world_matrix_at(id, frame), |n| n.world);
            let start = layers.len();
            maps.clear();
            *timed |= resolve_fields(scene, (frame, pictures), nodes, fields, at, layers, maps);
            let world_of = |target: NodeId| {
                nodes
                    .iter()
                    .find(|n| n.id == target)
                    .map_or_else(|| scene.world_matrix_at(target, frame), |n| n.world)
            };
            let act = match &*effector_kind {
                ObjectKind::RandomEffector { .. } => Act::Random,
                ObjectKind::Effector { effect, .. } => match effect {
                    EffectorType::Picture { picture, texture } => {
                        Act::Picture(*picture, texture.and_then(|t| pictures.grey(t)))
                    }
                    EffectorType::Formula(formula) => {
                        // Its formula multiplies the list's value (or is
                        // the value, alone).
                        let field =
                            grid4d_geom::field::Field::new(grid4d_geom::field::FieldKind::Formula(formula.clone()));
                        *timed |= field.reads_time();
                        layers.push(Resolved {
                            source: ResolvedSource::Field(field, None),
                            blend: if layers.len() == start {
                                grid4d_geom::field::Blend::Normal
                            } else {
                                grid4d_geom::field::Blend::Multiply
                            },
                            opacity: 1.0,
                        });
                        Act::Plain
                    }
                    EffectorType::Step(step) => Act::Step(*step),
                    EffectorType::Time => {
                        *timed = true;
                        Act::Time
                    }
                    EffectorType::LookAt { look, target } => Act::LookAt(
                        *look,
                        target.map_or(at.w_axis.truncate(), |t| world_of(t).w_axis.truncate()),
                    ),
                    EffectorType::Spacing(spacing) => Act::Spacing(*spacing),
                    EffectorType::Volume { volume, object } => object
                        .and_then(|target| {
                            used.push(target);
                            surface_of(scene, frame, nodes, meshes, surfaces, target)
                        })
                        .map_or(Act::Nothing, |(mesh, world)| {
                            Act::Volume(mesh, world.inverse(), volume.outside)
                        }),
                    EffectorType::AlongSpline { along, spline } => {
                        let from = paths.len();
                        let closed = spline.and_then(|target| {
                            curve_into(scene, frame, (nodes, curves), target, Mat4::IDENTITY, curve)
                        });
                        paths.extend_from_slice(curve);
                        closed.map_or(Act::Nothing, |closed| Act::Along(*along, from..paths.len(), closed))
                    }
                    EffectorType::Delay(follow) => {
                        *timed = true;
                        Act::Delay(*follow)
                    }
                    EffectorType::CopyFrom { copy, source } => source
                        .and_then(|s| final_ranges.iter().find(|(id, _)| *id == s))
                        .map_or(Act::Nothing, |(_, range)| Act::Copy(*copy, range.clone())),
                },
                _ => Act::Plain,
            };
            // Delay and Decay layers: their values of the frame before.
            let mut nth = 0;
            for layer in &mut layers[start..] {
                if let ResolvedSource::Modifier(modifier) = &layer.source
                    && modifier.remembers()
                {
                    *timed = true;
                    let previous = timing.previous.and_then(|f| f.memory((owner, id, nth))).cloned();
                    layer.source = ResolvedSource::Memory {
                        modifier: modifier.clone(),
                        previous,
                        dt: timing.dt(),
                    };
                    nth += 1;
                }
            }
            // Clone Selection layers: 1 on the Cloner's selected clones (a
            // missing selection stays 1 everywhere).
            for (place, name) in maps.drain(..) {
                if let (Some(selection), Some(layer)) = (tags.clone_selection(&name), layers.get_mut(place)) {
                    layer.source = ResolvedSource::Selection(selection.clones.clone());
                }
            }
            effects.push((id, *effector, at.inverse(), act, start..layers.len()));
        }
        let inverse = world.inverse();
        // Object mode: the object's shape, in the Cloner's space; Along
        // Spline: the spline's curve.
        let surface = match cloner.layout {
            Layout::Object(_) => object
                .filter(|target| !final_ranges.iter().any(|(id, _)| id == target))
                .and_then(|target| {
                    used.push(target);
                    surface_of(scene, frame, nodes, meshes, surfaces, target)
                }),
            Layout::Linear(_) | Layout::Radial(_) | Layout::Grid(_) | Layout::AlongSpline(_) | Layout::Honeycomb(_) => {
                None
            }
        };
        let closed = match cloner.layout {
            Layout::AlongSpline(_) => {
                object.and_then(|target| curve_into(scene, frame, (nodes, curves), target, inverse, curve))
            }
            Layout::Linear(_) | Layout::Radial(_) | Layout::Grid(_) | Layout::Object(_) | Layout::Honeycomb(_) => None,
        };
        // Object mode on a Matrix: its shown placements.
        let on_matrix = match cloner.layout {
            Layout::Object(_) => object.and_then(|target| final_ranges.iter().find(|(id, _)| *id == target)),
            Layout::Linear(_) | Layout::Radial(_) | Layout::Grid(_) | Layout::AlongSpline(_) | Layout::Honeycomb(_) => {
                None
            }
        };
        if let Some((_, range)) = on_matrix {
            matrix_in.clear();
            matrix_uvs.clear();
            for placed in finals[range.clone()].iter().filter(|f| f.visible) {
                matrix_in.push(inverse * placed.world);
                matrix_uvs.push(placed.uv);
            }
        }
        let input = match (&surface, closed, on_matrix) {
            (_, _, Some(_)) => cloner::Input::Placements(matrix_in, matrix_uvs),
            (Some((mesh, at)), _, None) => cloner::Input::Surface(mesh.mesh(), inverse * *at),
            (None, Some(closed), None) => cloner::Input::Curve(curve, closed),
            (None, None, None) => cloner::Input::None,
        };
        match text {
            // A Text Clones' pieces at their pivots, U along the text.
            Some(entry) => {
                placements.clear();
                uvs.clear();
                let n = entry.pieces.len();
                for (i, (_, pivot)) in entry.pieces.iter().enumerate() {
                    placements.push(Mat4::from_translation(*pivot));
                    uvs.push(Vec2::new(if n > 1 { i as f32 / (n - 1) as f32 } else { 0.0 }, 0.0));
                }
            }
            None if matches!(&*kind, ObjectKind::TextClones { .. } | ObjectKind::Fracture { .. }) => {
                placements.clear();
                uvs.clear();
            }
            None => cloner.placements(input, layout_scratch, placements, uvs),
        }
        // The effectors in order, each on every clone as strongly as its
        // field list says where the clone is (one batch per effector);
        // colours blend into `colour = c × keep + tint`.
        clones.clear();
        clones.extend(placements.iter().map(|p| world * *p));
        keep.clear();
        keep.resize(clones.len(), 1.0);
        tint.clear();
        tint.resize(clones.len(), [0.0; 3]);
        weight.clear();
        weight.resize(clones.len(), 0.0);
        visible.clear();
        visible.resize(clones.len(), true);
        let context = grid4d_geom::field::Context {
            count: u32::try_from(clones.len()).unwrap_or(u32::MAX),
            time: seconds,
            frame: frame as f32,
            uvs,
        };
        shown.clear();
        let count = clones.len();
        for (id, effector, to_effector, act, range) in effects.iter() {
            if matches!(act, Act::Nothing) {
                continue;
            }
            points.clear();
            points.extend(clones.iter().map(|c| to_effector.transform_point3(c.w_axis.truncate())));
            grid4d_geom::field::sample(&layers[range.clone()], points, context, values, scratch);
            // Delay and Decay layers' new values, for the frame after.
            for (nth, kept) in scratch.memories.drain(..).enumerate() {
                recorded.memories.push(((owner, *id, nth), kept.into()));
            }
            // What scales the list's value besides it: a picture's channel,
            // the step's curve, being inside the volume.
            match act {
                Act::Picture(picture, image) => {
                    for ((value, &local), uv) in values.iter_mut().zip(points.iter()).zip(uvs.iter()) {
                        *value *= image.as_ref().map_or(0.0, |image| {
                            picture
                                .channel
                                .of(image.0.colour(picture.uv(local, *uv)))
                                .clamp(0.0, 1.0)
                        });
                    }
                }
                Act::Step(step) => {
                    for (index, value) in values.iter_mut().enumerate() {
                        *value *= step.value(index, count);
                    }
                }
                Act::Volume(mesh, to_mesh, outside) => {
                    for (value, clone) in values.iter_mut().zip(clones.iter()) {
                        if inside(mesh, *to_mesh, clone.w_axis.truncate()) == *outside {
                            *value = 0.0;
                        }
                    }
                }
                Act::Plain
                | Act::Random
                | Act::Time
                | Act::LookAt(..)
                | Act::Spacing(_)
                | Act::Along(..)
                | Act::Copy(..)
                | Act::Delay(_)
                | Act::Nothing => {}
            }
            if preview == Some(*id) {
                shown.clone_from(values);
            }
            // A Delay effector: each clone follows where it was put, from where
            // it was the frame before.
            if let Act::Delay(follow) = act {
                let previous = timing.previous.and_then(|f| f.delay((owner, *id)));
                let mut states = Vec::with_capacity(clones.len());
                for (index, (clone, value)) in clones.iter_mut().zip(values.iter()).enumerate() {
                    let before = previous.and_then(|p| p.get(index));
                    let (scale, rotation, position) = grid4d_geom::effector::placement_parts(*clone);
                    // Shrunk to nothing: it keeps the turn it had.
                    let rotation = rotation.or(before.map(|b| b.rotation)).unwrap_or_default();
                    let target = (position, scale, rotation);
                    let state = match before {
                        None => crate::history::DelayState {
                            position,
                            scale,
                            rotation,
                            velocity: Vec3::ZERO,
                            scale_velocity: Vec3::ZERO,
                            target,
                        },
                        Some(before) => delayed(follow, before, target, timing, (owner, *id), index),
                    };
                    states.push(state);
                    let amount = (effector.strength * value).clamp(0.0, 1.0);
                    let mut late = (position, scale, rotation);
                    if effector.use_position {
                        late.0 = state.position;
                    }
                    if effector.use_scale {
                        late.1 = state.scale;
                    }
                    if effector.use_rotation {
                        late.2 = state.rotation;
                    }
                    let later = Mat4::from_scale_rotation_translation(late.1, late.2, late.0);
                    *clone = grid4d_geom::effector::blend_placement(*clone, later, amount);
                }
                recorded.delays.push(((owner, *id), states.into()));
                continue;
            }
            // Spacing looks at all the clones at once.
            if let Act::Spacing(spacing) = act {
                points.clear();
                points.extend(clones.iter().map(|c| c.w_axis.truncate()));
                for value in values.iter_mut() {
                    *value = (*value * effector.strength).clamp(0.0, 1.0);
                }
                match spacing.mode {
                    SpacingMode::Push => {
                        grid4d_geom::spacing::push(points, values, spacing.radius, spacing.iterations, spacing_scratch);
                        for (clone, &p) in clones.iter_mut().zip(points.iter()) {
                            clone.w_axis = p.extend(1.0);
                        }
                    }
                    SpacingMode::Scale => {
                        grid4d_geom::spacing::shrink(points, spacing.radius, spacing_scratch, factors);
                        for ((clone, &factor), &amount) in clones.iter_mut().zip(factors.iter()).zip(values.iter()) {
                            *clone *= Mat4::from_scale(Vec3::splat(1.0 + (factor - 1.0) * amount));
                        }
                    }
                    SpacingMode::Hide => grid4d_geom::spacing::thin_out(
                        points,
                        spacing.radius,
                        |i| values.get(i).is_some_and(|&v| v > 0.5),
                        spacing_scratch,
                        visible,
                    ),
                }
            }
            // An Along Spline effector's curve, measured once.
            let path = match act {
                Act::Along(_, range, closed) => {
                    let path = &paths[range.clone()];
                    cloner::curve_lengths(path, *closed, lengths);
                    path
                }
                _ => &[],
            };
            let mut up = Vec3::Y;
            for (number, (((clone, value), (keep, tint)), (weight, visible))) in clones
                .iter_mut()
                .zip(values.iter())
                .zip(keep.iter_mut().zip(tint.iter_mut()))
                .zip(weight.iter_mut().zip(visible.iter_mut()))
                .enumerate()
            {
                // Along Spline by value goes where the value says, fully.
                let by_value = matches!(act, Act::Along(along, ..) if along.mode == AlongMode::ByValue);
                let amount = if by_value {
                    effector.strength
                } else if matches!(act, Act::Spacing(_)) {
                    *value
                } else {
                    effector.strength * *value
                };
                if amount == 0.0 {
                    continue;
                }
                if effector.weight != 0.0 {
                    *weight = (*weight + effector.weight * amount).clamp(0.0, 1.0);
                }
                *visible = effector.visibility.apply(*visible, amount);
                let index = u32::try_from(number).unwrap_or(u32::MAX);
                let randoms = if matches!(act, Act::Random) {
                    Randoms::of(effector.seed, index)
                } else {
                    Randoms::NONE
                };
                let mut colour = effector.tint(&randoms);
                match act {
                    Act::Plain | Act::Random | Act::Step(_) | Act::Volume(..) => {
                        *clone *= effector.offset(amount, &randoms);
                    }
                    Act::Picture(picture, image) => {
                        *clone *= effector.offset(amount, &randoms);
                        if picture.use_picture_color
                            && let Some(image) = image
                        {
                            let local = to_effector.transform_point3(clone.w_axis.truncate());
                            let uv = uvs.get(number).copied().unwrap_or(Vec2::ZERO);
                            let rgba = image.0.colour(picture.uv(local, uv));
                            colour = [rgba[0], rgba[1], rgba[2]];
                        }
                    }
                    Act::Time => *clone *= effector.offset(amount * seconds, &randoms),
                    Act::LookAt(look, target) => {
                        let (scale, turn, at) = grid4d_geom::effector::placement_parts(*clone);
                        let turn = turn.unwrap_or_default();
                        if let Some(towards) = look.rotation(at, *target) {
                            let towards = if turn.dot(towards) < 0.0 { -towards } else { towards };
                            let turn = turn.slerp(towards, amount.clamp(0.0, 1.0)).normalize();
                            *clone = Mat4::from_scale_rotation_translation(scale, turn, at);
                        }
                    }
                    Act::Along(along, _, _) => {
                        let share = along.share(number, count, *value);
                        if let Some((at, tangent)) = cloner::curve_point(path, lengths, share) {
                            let (scale, turn, _) = grid4d_geom::effector::placement_parts(*clone);
                            let turn = if along.align {
                                cloner::along_frame(tangent, &mut up)
                            } else {
                                turn.unwrap_or_default()
                            };
                            let target = Mat4::from_scale_rotation_translation(scale, turn, at);
                            *clone = grid4d_geom::effector::blend_placement(*clone, target, amount.clamp(0.0, 1.0));
                        }
                    }
                    Act::Copy(copy, range) => {
                        if let Some(source) = copy
                            .source(number, range.len())
                            .and_then(|i| finals.get(range.start + i))
                        {
                            *clone =
                                grid4d_geom::effector::blend_placement(*clone, source.world, amount.clamp(0.0, 1.0));
                            if copy.mode == CopyMode::PlacementAndColor {
                                let w = amount.clamp(0.0, 1.0);
                                *keep = *keep * (1.0 - w) + source.keep * w;
                                for (t, s) in tint.iter_mut().zip(source.tint) {
                                    *t = *t * (1.0 - w) + s * w;
                                }
                            }
                        }
                    }
                    Act::Spacing(_) | Act::Delay(_) | Act::Nothing => {}
                }
                if effector.use_color {
                    let w = amount.clamp(0.0, 1.0);
                    *keep *= 1.0 - w;
                    for (t, c) in tint.iter_mut().zip(colour) {
                        *t = *t * (1.0 - w) + c * w;
                    }
                }
            }
        }
        // A placement that is no place (numbers too large) shows nothing.
        for (show, clone) in visible.iter_mut().zip(clones.iter()) {
            *show &= clone.is_finite();
        }
        let mine = |s: &&Source| s.cloner == owner;
        let tops = sources.iter().filter(mine).filter(|s| s.top).count();
        let first = instances.len();
        let mut bounds: Option<Aabb> = None;
        if matrix || text.is_some() {
            if let Some(entry) = text {
                let (materials, kind) = (nodes[at].materials, nodes[at].kind);
                for (index, ((mesh, _), clone)) in entry.pieces.iter().zip(clones.iter()).enumerate() {
                    let (Some(template), true) = (entry.template, visible[index]) else {
                        continue;
                    };
                    // The piece, then its inner faces (a Fracture's cell).
                    let inner = entry.inner.get(index).and_then(Option::as_ref);
                    let parts = std::iter::once((mesh, template, materials)).chain(inner.map(|inner| {
                        (
                            inner,
                            entry.inner_template.unwrap_or(template),
                            MaterialLayers::default(),
                        )
                    }));
                    for (part, look, materials) in parts {
                        let colour = [0, 1, 2].map(|i| look.color[i] * keep[index] + tint[index][i]);
                        let instance = EvaluatedInstance {
                            owner,
                            index: u32::try_from(index).unwrap_or(u32::MAX),
                            source: owner,
                            kind,
                            world: *clone,
                            bounds: part.bounds(),
                            drawable: Some(Drawable {
                                key: MeshKey::Polygon(part.id()),
                                color: shown.get(index).map_or(colour, |&v| value_colour(v)),
                                ..look
                            }),
                            pick: PickShape::Mesh(part.id()),
                            materials,
                            unlit: 0,
                        };
                        if let Some(b) = instance.bounds.filter(|b| !b.is_empty()) {
                            let b = b.transformed(&(inverse * instance.world));
                            bounds = Some(bounds.map_or(b, |all| all.union(b)));
                        }
                        instances.push(instance);
                    }
                }
            } else {
                // A Matrix: its shown placements' extent.
                for (clone, _) in clones.iter().zip(visible.iter()).filter(|(_, v)| **v) {
                    let p = inverse.transform_point3(clone.w_axis.truncate());
                    let b = Aabb { min: p, max: p };
                    bounds = Some(bounds.map_or(b, |all| all.union(b)));
                }
            }
        }
        for index in (0..placements.len()).filter(|_| !matrix && text.is_none()) {
            // A hidden clone is not drawn, picked, rendered or baked.
            if !visible[index] {
                continue;
            }
            let pick = cloner.source(index, tops);
            // The chosen child, then the parts below it.
            let Some(start) = sources
                .iter()
                .enumerate()
                .filter(|(_, s)| s.cloner == owner && s.top)
                .nth(pick)
                .map(|(i, _)| i)
            else {
                continue;
            };
            let Some(top) = nodes.get(sources[start].node) else {
                continue;
            };
            let top_inverse = top.world.inverse();
            // Reset Coordinates: the child's own placement is ignored.
            let local = if cloner.reset_coordinates {
                Mat4::IDENTITY
            } else {
                inverse * top.world
            };
            let number = u32::try_from(index).unwrap_or(u32::MAX);
            let (clone, keep, tint) = (clones[index], keep[index], tint[index]);
            let preview_colour = shown.get(index).map(|&v| value_colour(v));
            let coloured = |drawable: Option<Drawable>| {
                drawable.map(|d| Drawable {
                    color: preview_colour.unwrap_or_else(|| [0, 1, 2].map(|i| d.color[i] * keep + tint[i])),
                    ..d
                })
            };
            let placed = clone * local;
            let parts = sources[start..]
                .iter()
                .filter(mine)
                .enumerate()
                .take_while(|(i, s)| *i == 0 || !s.top)
                .map(|(_, s)| s);
            for part in parts {
                let Some(node) = nodes.get(part.node) else { continue };
                let part_world = placed * top_inverse * node.world;
                let mut add = |instance: EvaluatedInstance, instances: &mut Vec<EvaluatedInstance>| {
                    // Under a Cloner or a source of no size there is nothing to show.
                    if !instance.world.is_finite() {
                        return;
                    }
                    if let Some(b) = instance.bounds.filter(|b| !b.is_empty()) {
                        let b = b.transformed(&(inverse * instance.world));
                        bounds = Some(bounds.map_or(b, |all| all.union(b)));
                    }
                    instances.push(instance);
                };
                if let Some(&(_, from, to)) = built.iter().find(|(id, _, _)| *id == node.id) {
                    // A Cloner inside: its clones, carried along.
                    let inner = part_world * node.world.inverse();
                    for i in from..to {
                        let clone = instances[i];
                        add(
                            EvaluatedInstance {
                                owner,
                                index: number,
                                world: inner * clone.world,
                                drawable: coloured(clone.drawable),
                                ..clone
                            },
                            instances,
                        );
                    }
                } else if part.drawable.is_some() || part.pick != PickShape::None {
                    add(
                        EvaluatedInstance {
                            owner,
                            index: number,
                            source: node.id,
                            kind: part.kind,
                            world: part_world,
                            bounds: part.bounds,
                            drawable: coloured(part.drawable),
                            pick: part.pick,
                            materials: part.materials,
                            unlit: 0,
                        },
                        instances,
                    );
                }
            }
        }
        built.push((owner, first, instances.len()));
        let from = finals.len();
        finals.extend(
            clones
                .iter()
                .zip(keep.iter().zip(tint.iter()))
                .zip(uvs.iter().zip(visible.iter()))
                .map(|((&world, (&keep, &tint)), (&uv, &visible))| Final {
                    world,
                    keep,
                    tint,
                    uv,
                    visible,
                }),
        );
        final_ranges.push((owner, from..finals.len()));
        nodes[at].bounds = bounds.filter(|b| b.min.is_finite() && b.max.is_finite());
    }
    if !nested.is_empty() {
        instances.retain(|clone| !nested.contains(&clone.owner));
    }
}

/// Object mode's object: the mesh it shows (or, hidden, its own polygons or
/// primitive shape) and its world matrix.
fn surface_of(
    scene: &Scene,
    frame: f64,
    nodes: &[EvaluatedNode],
    meshes: &HashMap<MeshId, MeshHandle>,
    surfaces: &mut HashMap<NodeId, (ObjectKind, MeshHandle)>,
    target: NodeId,
) -> Option<(MeshHandle, Mat4)> {
    let shown = nodes.iter().find(|n| n.id == target);
    let world = shown.map_or_else(|| scene.world_matrix_at(target, frame), |n| n.world);
    if let Some(mesh) = shown.and_then(|n| n.drawable).and_then(|d| match d.key {
        MeshKey::Polygon(id) => meshes.get(&id),
        _ => None,
    }) {
        return Some((mesh.clone(), world));
    }
    let node = scene.get(target)?;
    let kind = node.data.kind_at(frame);
    if let ObjectKind::Polygon { mesh, .. } = &*kind {
        let shown = node
            .data
            .tags
            .sculpt()
            .filter(|t| t.enabled)
            .map_or_else(|| mesh.clone(), |tag| MeshHandle::new(tag.level_zero(mesh.mesh())));
        return Some((shown, world));
    }
    // A primitive's shape, made once while it stays the same.
    if let Some((made_from, mesh)) = surfaces.get(&target)
        && *made_from == *kind
    {
        return Some((mesh.clone(), world));
    }
    let mesh = MeshHandle::new(crate::editable_mesh(&kind)?);
    surfaces.insert(target, (kind.into_owned(), mesh.clone()));
    Some((mesh, world))
}

/// Recomputes the world matrices in pre-order with every object's animated
/// transform at `frame`, so animated objects and everything below them move.
/// (Every listed node's parent is listed before it: a hidden parent hides its
/// subtree.)
fn animate(scene: &Scene, nodes: &mut [EvaluatedNode], frame: f64, stack: &mut Vec<(u32, Mat4)>) {
    stack.clear();
    for node in nodes {
        while stack.last().is_some_and(|&(d, _)| d >= node.depth) {
            stack.pop();
        }
        let Some(data) = scene.get(node.id).map(|n| &n.data) else {
            continue;
        };
        // Temporary values made at this frame included; a layer with
        // Animation off shows its objects unanimated.
        let local = if scene.animates(node.id) {
            data.transform_at(frame)
        } else {
            data.transform
        }
        .matrix();
        node.world = stack.last().map_or(local, |&(_, parent)| parent * local);
        stack.push((node.depth, node.world));
    }
}

/// The curve of the last path read, in world space.
#[derive(Debug, Default)]
struct Riding {
    points: Vec<Vec3>,
    lengths: Vec<f32>,
    /// The objects the last update put on their path.
    riders: Vec<NodeId>,
}

/// Puts every object with an Along Path tag on its spline (in pre-order, so
/// a moved parent's children follow it, and a spline inside a moved object is
/// read where it went when that object is above). The object keeps its scale
/// and, unless the tag turns it along the path, its rotation. A missing
/// spline, one without a length and one inside the object itself change
/// nothing.
fn apply_paths(
    scene: &Scene,
    frame: f64,
    nodes: &mut [EvaluatedNode],
    curves: &HashMap<CurveId, CurveHandle>,
    index: &mut HashMap<NodeId, usize>,
    stack: &mut Vec<(u32, Mat4)>,
    Riding {
        points,
        lengths,
        riders,
    }: &mut Riding,
) {
    index.clear();
    index.extend(nodes.iter().enumerate().map(|(i, n)| (n.id, i)));
    stack.clear();
    // The path in `points`: its spline, where that was, and whether it closes
    // (objects in a row on one path read it once).
    let mut read: Option<(NodeId, Mat4, bool)> = None;
    for i in 0..nodes.len() {
        let depth = nodes[i].depth;
        while stack.last().is_some_and(|&(d, _)| d >= depth) {
            stack.pop();
        }
        if let Some(&(_, correction)) = stack.last() {
            nodes[i].world = correction * nodes[i].world;
        }
        let id = nodes[i].id;
        let Some(data) = scene.get(id).map(|n| &n.data) else {
            continue;
        };
        // A layer with Animation off shows its objects unanimated.
        let path = if scene.animates(id) {
            data.along_path_at(frame)
        } else {
            data.tags.along_path().copied()
        };
        let Some((path, spline)) = path.and_then(|p| Some((p, p.spline?))) else {
            continue;
        };
        if is_within(scene, spline, id) {
            continue;
        }
        let shown = index.get(&spline).map(|&s| &nodes[s]);
        let place = shown.map_or_else(|| scene.world_matrix_at(spline, frame), |n| n.world);
        let closed = match read {
            Some((from, at, closed)) if from == spline && at == place => closed,
            _ => {
                read = None;
                let Some(closed) = path_into(scene, frame, (shown, curves), spline, Mat4::IDENTITY, points) else {
                    continue;
                };
                cloner::curve_lengths(points, closed, lengths);
                read = Some((spline, place, closed));
                closed
            }
        };
        let Some((point, tangent)) = grid4d_geom::path::path_point(points, closed, lengths, path.share()) else {
            continue;
        };
        let old = nodes[i].world;
        let turn = path
            .tangential
            .then(|| grid4d_geom::path::path_rotation(tangent, path.axis, path.up))
            .flatten();
        let mut new = match turn {
            Some(rotation) => {
                let (scale, _, _) = old.to_scale_rotation_translation();
                Mat4::from_scale_rotation_translation(scale, rotation, point)
            }
            None => old,
        };
        new.w_axis = point.extend(1.0);
        if old.determinant().abs() > f32::EPSILON {
            stack.push((depth, new * old.inverse()));
        }
        nodes[i].world = new;
        riders.push(id);
    }
}

/// Whether `id` is `outer` or below it.
fn is_within(scene: &Scene, id: NodeId, outer: NodeId) -> bool {
    let mut at = Some(id);
    while let Some(current) = at {
        if current == outer {
            return true;
        }
        at = scene.get(current).and_then(grid4d_scene::Node::parent);
    }
    false
}

/// Turns every object with a Target tag towards its target (in pre-order, so a
/// turned parent's children follow it): its forward axis (−Z) faces the target,
/// its up axis leans towards the up object (world up without one); with `pitch`
/// off only the heading changes. Missing or hidden targets, and targets inside the
/// object itself, change nothing.
fn apply_aims(
    scene: &Scene,
    nodes: &mut [EvaluatedNode],
    index: &mut HashMap<NodeId, usize>,
    stack: &mut Vec<(u32, Mat4)>,
) {
    index.clear();
    index.extend(nodes.iter().enumerate().map(|(i, n)| (n.id, i)));
    stack.clear();
    for i in 0..nodes.len() {
        let depth = nodes[i].depth;
        while stack.last().is_some_and(|&(d, _)| d >= depth) {
            stack.pop();
        }
        if let Some(&(_, correction)) = stack.last() {
            nodes[i].world = correction * nodes[i].world;
        }
        let Some(aim) = scene.get(nodes[i].id).and_then(|n| n.data.tags.aim()) else {
            continue;
        };
        let Some(&t) = index.get(&aim.target) else { continue };
        // The object itself, or something inside it, cannot be its target.
        let subtree_end = nodes[i + 1..]
            .iter()
            .position(|n| n.depth <= depth)
            .map_or(nodes.len(), |k| i + 1 + k);
        if (i..subtree_end).contains(&t) {
            continue;
        }
        let old = nodes[i].world;
        let (scale, _, translation) = old.to_scale_rotation_translation();
        let mut forward = nodes[t].world.w_axis.truncate() - translation;
        if !aim.pitch {
            forward.y = 0.0;
        }
        let up = aim
            .up
            .and_then(|u| index.get(&u))
            .map_or(Vec3::Y, |&u| nodes[u].world.w_axis.truncate() - translation);
        let Some(rotation) = look_rotation(forward, up) else {
            continue;
        };
        let new = Mat4::from_scale_rotation_translation(scale, rotation, translation);
        if old.determinant().abs() > f32::EPSILON {
            stack.push((depth, new * old.inverse()));
        }
        nodes[i].world = new;
    }
}

/// The rotation whose −Z axis points along `forward` and whose Y axis leans towards
/// `up`; `None` if `forward` has no length.
fn look_rotation(forward: Vec3, up: Vec3) -> Option<Quat> {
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

/// A plugin object's mesh and the values it was built from.
#[derive(Debug)]
struct PluginMesh {
    object: grid4d_scene::PluginObject,
    /// `None`: its plugin is missing, failed or built nothing.
    mesh: Option<MeshHandle>,
    /// The scene revision of the last update that used it.
    seen: u64,
}

/// `id`'s plugin mesh for `object`, built only when the values changed.
fn plugin_mesh(
    cache: &mut HashMap<NodeId, PluginMesh>,
    id: NodeId,
    object: &grid4d_scene::PluginObject,
    revision: u64,
) -> Option<MeshHandle> {
    let entry = match cache.entry(id) {
        std::collections::hash_map::Entry::Occupied(entry) => {
            let entry = entry.into_mut();
            if entry.object != *object {
                entry.object.clone_from(object);
                entry.mesh = build_plugin(object);
            }
            entry
        }
        std::collections::hash_map::Entry::Vacant(entry) => entry.insert(PluginMesh {
            object: object.clone(),
            mesh: build_plugin(object),
            seen: revision,
        }),
    };
    entry.seen = revision;
    entry.mesh.clone()
}

/// A plugin generator's mesh; a box projection when the plugin made no UVs.
fn build_plugin(object: &grid4d_scene::PluginObject) -> Option<MeshHandle> {
    grid4d_plugin::registry()
        .build(object)
        .filter(|mesh| mesh.face_count() > 0)
        .map(|mut mesh| {
            grid4d_geom::uv::ensure_uvs(&mut mesh);
            MeshHandle::new(mesh)
        })
}

/// How deep a chain of Instances (an Instance of an Instance of …) is followed.
const MAX_INSTANCE_DEPTH: usize = 16;

/// Adds to `instances` the shapes every Instance in `nodes` shows: its
/// reference and the reference's subtree as evaluated, placed by the
/// Instance (the Instance's matrix in place of the reference's), with the
/// clones of Cloners in it and, through Instances in it, what they show.
/// An Instance's own Material tags cover its copies. Cycles (an Instance of
/// itself or of an object above it, a chain that comes back) show nothing.
/// Allocation-free once the scratch space has grown, and free when there is
/// no Instance.
fn build_object_instances(
    scene: &Scene,
    nodes: &[EvaluatedNode],
    index: &mut HashMap<NodeId, usize>,
    stack: &mut Vec<NodeId>,
    instances: &mut Vec<EvaluatedInstance>,
) {
    if !nodes.iter().any(|n| n.kind == ObjectKindTag::Instance) {
        return;
    }
    index.clear();
    index.extend(nodes.iter().enumerate().map(|(i, n)| (n.id, i)));
    let clones = instances.len();
    let materials = scene.materials();
    for top in 0..nodes.len() {
        if nodes[top].kind != ObjectKindTag::Instance {
            continue;
        }
        let owner = nodes[top].id;
        let own = scene.get(owner).and_then(|node| {
            let material = node.data.tags.material_in(|m| materials.contains(m))?;
            Some((nodes[top].materials, materials.get(material)?))
        });
        let start = instances.len();
        stack.clear();
        expand_instance(
            scene,
            nodes,
            index,
            top,
            Mat4::IDENTITY,
            owner,
            clones,
            stack,
            instances,
        );
        if let Some((layers, material)) = own {
            for copy in &mut instances[start..] {
                copy.materials = layers;
                if let Some(drawable) = copy.drawable.as_mut().filter(|d| !d.marker) {
                    drawable.color = material.color;
                    drawable.surface = Surface::of(material);
                }
            }
        }
    }
}

/// The shapes Instance `nodes[at]` shows, placed by `into` × its own
/// placement, added to `instances` as `owner`'s (see
/// [`build_object_instances`]).
#[expect(clippy::too_many_arguments, reason = "the expansion's scratch space, passed apart")]
fn expand_instance(
    scene: &Scene,
    nodes: &[EvaluatedNode],
    index: &HashMap<NodeId, usize>,
    at: usize,
    into: Mat4,
    owner: NodeId,
    clones: usize,
    stack: &mut Vec<NodeId>,
    instances: &mut Vec<EvaluatedInstance>,
) {
    let id = nodes[at].id;
    if stack.len() >= MAX_INSTANCE_DEPTH || stack.contains(&id) {
        return;
    }
    let Some(&ObjectKind::Instance {
        reference: Some(reference),
    }) = scene.get(id).map(|n| &n.data.kind)
    else {
        return;
    };
    // An Instance of itself or of an object above it would contain itself.
    let mut above = Some(id);
    while let Some(current) = above {
        if current == reference {
            return;
        }
        above = scene.get(current).and_then(grid4d_scene::Node::parent);
    }
    let Some(&r) = index.get(&reference) else { return };
    let placement = into * nodes[at].world * nodes[r].world.inverse();
    if !placement.is_finite() {
        return; // An object of no size has no shape to repeat.
    }
    stack.push(id);
    let depth = nodes[r].depth;
    let mut m = r;
    while m < nodes.len() && (m == r || nodes[m].depth > depth) {
        let node = &nodes[m];
        if node.kind == ObjectKindTag::Instance {
            expand_instance(scene, nodes, index, m, placement, owner, clones, stack, instances);
        } else if node.drawable.is_some() || node.pick != PickShape::None {
            instances.push(EvaluatedInstance {
                owner,
                index: 0,
                source: node.id,
                kind: node.kind,
                world: placement * node.world,
                bounds: node.bounds,
                drawable: node.drawable,
                pick: node.pick,
                materials: node.materials,
                unlit: node.unlit,
            });
        }
        if node.kind == ObjectKindTag::Cloner {
            for c in 0..clones {
                if instances[c].owner == node.id {
                    let mut copy = instances[c];
                    copy.owner = owner;
                    copy.world = placement * copy.world;
                    instances.push(copy);
                }
            }
        }
        m += 1;
    }
    stack.pop();
}

/// A generator's result and what it was built from.
#[derive(Debug)]
struct Generated {
    options: Options,
    inputs: Vec<Input>,
    colour: [f32; 3],
    mesh: MeshHandle,
    /// A generator of curves' result.
    curve: Option<CurveHandle>,
    /// A Reduce's collapse orders (a change of Keep only replays them).
    orders: Option<std::sync::Arc<Vec<grid4d_geom::reduce::CollapseOrder>>>,
    note: Option<GeneratorNote>,
    /// How long it took to build.
    took: Duration,
    /// Kept while its inputs changed (see [`SLOW_REBUILD`]).
    stale: bool,
    /// The scene revision of the last update that used it.
    seen: u64,
}

/// The number (from 1) of light group `name` in `groups`, added when new; 0
/// for no group (an empty name).
fn group_index(groups: &mut Vec<String>, name: &str) -> u16 {
    if name.is_empty() {
        return 0;
    }
    let index = groups.iter().position(|g| g == name).unwrap_or_else(|| {
        groups.push(name.to_owned());
        groups.len() - 1
    });
    u16::try_from(index + 1).unwrap_or(0)
}

/// Gives each light that lights only some objects a bit (the first
/// [`MAX_LINKED_LIGHTS`]), and every node and clone the bits of those that
/// do not light it (a clone as the object it shows). Allocation-free.
fn link_lights(
    scene: &Scene,
    lights: &mut [EvaluatedLight],
    nodes: &mut [EvaluatedNode],
    instances: &mut [EvaluatedInstance],
) {
    let mut bit = 0u8;
    for light in lights {
        if usize::from(bit) >= MAX_LINKED_LIGHTS {
            break;
        }
        let Some(ObjectKind::Light { linking, .. }) = scene.get(light.id).map(|n| &n.data.kind) else {
            continue;
        };
        if linking.is_open() {
            continue;
        }
        light.link = Some(bit);
        let mask = 1u64 << bit;
        for node in nodes.iter_mut() {
            if !linking.lights(scene, node.id) {
                node.unlit |= mask;
            }
        }
        for instance in instances.iter_mut() {
            if !linking.lights(scene, instance.source) {
                instance.unlit |= mask;
            }
        }
        bit += 1;
    }
}

/// Generator `id`'s cached result, rebuilt if its options or inputs changed
/// (unless `deferring` and its last build was slow: then kept, marked stale).
/// `None` when it has no cage.
#[expect(clippy::too_many_arguments, reason = "the evaluation's scratch space, passed apart")]
fn generated_mesh<'a>(
    generated: &'a mut HashMap<NodeId, Generated>,
    inputs: &mut Vec<Input>,
    stack: &mut Vec<NodeId>,
    scene: &Scene,
    id: NodeId,
    options: Options,
    revision: u64,
    purpose: Purpose,
    frame: f64,
    pictures: &crate::Pictures,
    deferring: bool,
    choice: Option<grid4d_scene::SculptLevel>,
) -> Option<&'a Generated> {
    let colour = generator::gather(scene, id, &options, purpose, frame, pictures, stack, inputs)?;
    if let Some(level) = choice {
        generator::set_sculpt_level(inputs, level);
    }
    let fresh = generated
        .get(&id)
        .is_some_and(|entry| entry.options == options && entry.inputs == *inputs);
    let keep = deferring
        && generated
            .get(&id)
            .is_some_and(|entry| entry.took > SLOW_REBUILD && entry.options == options);
    if let Some(entry) = generated.get_mut(&id) {
        entry.stale = !fresh && keep;
    }
    if !fresh && !keep {
        // A Reduce with the same inputs and constraints keeps its orders.
        let orders = generated
            .get(&id)
            .filter(|entry| {
                options.order_key().is_some()
                    && entry.options.order_key() == options.order_key()
                    && entry.inputs == *inputs
            })
            .and_then(|entry| entry.orders.clone());
        let replayed = orders.is_some();
        let start = Instant::now();
        let (built, orders) = match options {
            Options::Reduce(reduce) => {
                let orders = orders.unwrap_or_else(|| generator::reduce_orders(inputs, reduce));
                (generator::replay(&orders, reduce.keep), Some(orders))
            }
            _ => (generator::build_all(inputs, &options), None),
        };
        let took = start.elapsed();
        // Hard edges (a Boolean's cut) split the shading: shown with their
        // points doubled.
        let mesh = if built.hard.is_empty() {
            MeshHandle::new(built.mesh)
        } else {
            let topology = grid4d_geom::Topology::build(&built.mesh);
            let wanted: std::collections::HashSet<[u32; 2]> =
                built.hard.iter().map(|&[a, b]| [a.min(b), a.max(b)]).collect();
            let edges: BitSet = (0..topology.edge_count())
                .filter(|&e| wanted.contains(&topology.edges()[e]))
                .collect();
            MeshHandle::new(grid4d_geom::split_hard_edges(&built.mesh, &topology, &edges))
        };
        let entry = generated.entry(id).or_insert_with(|| Generated {
            options,
            inputs: Vec::new(),
            colour,
            mesh: mesh.clone(),
            curve: None,
            orders: None,
            note: None,
            took,
            stale: false,
            seen: revision,
        });
        entry.options = options;
        entry.mesh = mesh;
        entry.curve = built.curve.map(CurveHandle::new);
        entry.orders = orders;
        entry.note = built.note;
        // A replay is fast, but the next change of the inputs builds the
        // order again: remember what that costs (R9).
        entry.took = if replayed { entry.took.max(took) } else { took };
        entry.stale = false;
        // Keep the inputs; the old list (with its capacity) becomes the scratch.
        std::mem::swap(&mut entry.inputs, inputs);
    }
    let entry = generated.get_mut(&id)?;
    entry.colour = colour;
    entry.seen = revision;
    Some(entry)
}

/// A polygon object's mesh as drawn: without its hidden polygons, its points
/// doubled along its hard edges (so shading splits there).
#[derive(Debug)]
struct Shown {
    source: MeshId,
    hidden: BitSet,
    hard: BitSet,
    mesh: MeshHandle,
}

/// Level-zero sculpt offsets move points but preserve the base topology.
/// Use the same corner splits and visible faces for rendering and baking.
pub(crate) fn shown_surface(
    mesh: &grid4d_geom::PolyMesh,
    topology_of: &MeshHandle,
    hidden: &BitSet,
    hard: &BitSet,
) -> grid4d_geom::PolyMesh {
    let split = if hard.is_empty() {
        mesh.clone()
    } else {
        let topology = topology_of.topology();
        let edges = grid4d_geom::selection::edges_from_corners(hard, topology);
        grid4d_geom::split_hard_edges(mesh, topology, &edges)
    };
    if hidden.is_empty() {
        split
    } else {
        split.with_faces_where(|f| !hidden.contains(f))
    }
}

/// The cached shown mesh of `id`, rebuilt if its mesh, hidden polygons or
/// hard edges (by corner) changed.
fn shown_mesh<'a>(
    shown: &'a mut HashMap<NodeId, Shown>,
    id: NodeId,
    mesh: &MeshHandle,
    hidden: &BitSet,
    hard: &BitSet,
) -> &'a Shown {
    let build = || Shown {
        source: mesh.id(),
        hidden: hidden.clone(),
        hard: hard.clone(),
        mesh: MeshHandle::new(shown_surface(mesh.mesh(), mesh, hidden, hard)),
    };
    shown
        .entry(id)
        .and_modify(|entry| {
            if entry.source != mesh.id() || entry.hidden != *hidden || entry.hard != *hard {
                *entry = build();
            }
        })
        .or_insert_with(build)
}

/// A spline's curve cut into pieces; empty for other kinds.
fn curve_of(kind: &ObjectKind) -> Polyline {
    match kind {
        ObjectKind::SplinePrimitive(primitive) => primitive.polyline(),
        ObjectKind::Text(text) => grid4d_text::text_spline(text).sample(text.interpolation),
        kind if deform::is_deformer(kind) => {
            deform::Deformer::of(kind).map_or_else(Polyline::default, |d| d.box_lines())
        }
        ObjectKind::PlainEffector { effector, fields }
        | ObjectKind::RandomEffector { effector, fields }
        | ObjectKind::Effector { effector, fields, .. } => {
            let mut lines = effector.lines();
            for layer in &fields.layers {
                if let grid4d_geom::field::LayerSource::Inline(field) = &layer.source {
                    let outline = field.lines();
                    lines.points.extend_from_slice(&outline.points);
                    lines.segments.extend_from_slice(&outline.segments);
                }
            }
            lines
        }
        ObjectKind::Field { field, .. } => field.lines(),
        ObjectKind::Spline {
            spline, interpolation, ..
        } => spline.spline().sample(*interpolation),
        _ => Polyline::default(),
    }
}

fn pick_shape(kind: &ObjectKind) -> PickShape {
    match *kind {
        // Nothing to pick: at infinity.
        // Joints are picked on the screen (`EvaluatedScene::joints`).
        ObjectKind::Null | ObjectKind::Joint(_) | ObjectKind::Sky(_) | ObjectKind::Environment(_) => PickShape::None,
        ObjectKind::Polygon { ref mesh, .. } => PickShape::Mesh(mesh.id()),
        ObjectKind::Sphere { radius, .. } => PickShape::Sphere { radius },
        ObjectKind::Light { .. } => PickShape::Sphere {
            radius: LIGHT_MARKER_RADIUS,
        },
        ObjectKind::Cube { .. }
        | ObjectKind::Cylinder { .. }
        | ObjectKind::Plane { .. }
        | ObjectKind::Cone { .. }
        | ObjectKind::Torus { .. }
        | ObjectKind::Disc { .. }
        | ObjectKind::Capsule { .. }
        | ObjectKind::Camera { .. } => PickShape::Bounds,
        // Picked by its result, or its curve (set during evaluation).
        ObjectKind::SubdivisionSurface { .. }
        | ObjectKind::Extrude { .. }
        | ObjectKind::Lathe(_)
        | ObjectKind::Sweep(_)
        | ObjectKind::Loft(_)
        | ObjectKind::Boolean(_)
        | ObjectKind::Symmetry(_)
        | ObjectKind::Instance { .. }
        | ObjectKind::Join(_)
        | ObjectKind::SplineBoolean(_)
        | ObjectKind::Reduce(_)
        | ObjectKind::Bend(_)
        | ObjectKind::Twist(_)
        | ObjectKind::Taper(_)
        | ObjectKind::Bulge(_)
        | ObjectKind::Wrap(_)
        | ObjectKind::FollowSpline { .. }
        | ObjectKind::Displace { .. }
        | ObjectKind::ProjectToSurface { .. }
        | ObjectKind::Smooth(_)
        | ObjectKind::Explode(_)
        | ObjectKind::PointOffsets(_)
        | ObjectKind::Skin(_)
        | ObjectKind::Ffd { .. }
        | ObjectKind::SplinePrimitive(_)
        | ObjectKind::Text(_)
        | ObjectKind::Spline { .. }
        // A plugin's mesh is set during evaluation.
        | ObjectKind::Plugin(_) => PickShape::None,
        ObjectKind::Cloner { .. } | ObjectKind::TextClones { .. } | ObjectKind::Fracture { .. } => PickShape::Clones,
        // Picked by its curve (set when its trails are made).
        ObjectKind::Trails(_) => PickShape::None,
        // Picked in the Object Manager (its placements are drawn over the view).
        ObjectKind::Matrix { .. } => PickShape::None,
        // Picked by its lines (set during evaluation).
        ObjectKind::PlainEffector { .. }
        | ObjectKind::RandomEffector { .. }
        | ObjectKind::Effector { .. }
        | ObjectKind::Field { .. } => PickShape::None,
    }
}

#[cfg(test)]
mod tests {
    use grid4d_scene::{DEFAULT_PHONG_ANGLE, Document, Node, Tag};

    use super::*;

    fn id_of(doc: &Document, name: &str) -> NodeId {
        doc.scene.iter().find(|(_, n)| n.data.name == name).unwrap().0
    }

    #[test]
    fn materials_colour_objects_and_their_children() {
        use grid4d_scene::{Material, Tag};
        let mut doc = Document::with_demo_scene();
        let (group, cylinder, light) = (id_of(&doc, "Group"), id_of(&doc, "Cylinder"), id_of(&doc, "Light"));
        let mut red = Material::new("Red");
        red.color = [1.0, 0.0, 0.0];
        let red = doc.scene.materials_mut().insert(red);
        for id in [group, light] {
            doc.scene
                .get_mut(id)
                .unwrap()
                .data
                .tags
                .push(Tag::Material(grid4d_scene::MaterialTag::new(Some(red))));
        }
        let mut eval = EvaluatedScene::new();
        eval.update(&doc.scene);
        let colour = |eval: &EvaluatedScene, id| {
            eval.nodes()
                .iter()
                .find(|n| n.id == id)
                .and_then(|n| n.drawable)
                .map(|d| d.color)
        };
        assert_eq!(
            colour(&eval, cylinder),
            Some([1.0, 0.0, 0.0]),
            "inherited from the group"
        );
        assert_ne!(colour(&eval, light), Some([1.0, 0.0, 0.0]), "markers keep their colour");
        let cube = id_of(&doc, "Cube");
        let cube_colour = doc.scene.get(cube).unwrap().data.display_color;
        assert_eq!(
            colour(&eval, cube),
            Some(cube_colour),
            "no material: the display colour"
        );

        // Editing the material re-evaluates.
        doc.scene.materials_mut().get_mut(red).unwrap().color = [0.0, 1.0, 0.0];
        assert!(eval.update(&doc.scene));
        assert_eq!(colour(&eval, cylinder), Some([0.0, 1.0, 0.0]));
    }

    #[test]
    fn material_tags_layer_and_reach_children_clones_and_generators() {
        use grid4d_scene::{Material, MaterialTag, Node, Projection, Tag};
        let mut doc = Document::new("Layers");
        let paint = doc.scene.materials_mut().insert(Material::new("Paint"));
        let label = doc.scene.materials_mut().insert(Material::new("Label"));
        let gone = doc.scene.materials_mut().insert(Material::new("Gone"));
        doc.scene.materials_mut().remove(gone);
        let group = doc.scene.insert(Node::new("Group", ObjectKind::Null));
        let cube = doc
            .scene
            .insert_child(group, Node::new("Cube", ObjectKindTag::Cube.default_kind()))
            .unwrap();
        let boxed = MaterialTag {
            projection: Projection::Box,
            ..MaterialTag::new(Some(label))
        };
        doc.scene.get_mut(group).unwrap().data.tags = vec![
            Tag::Material(MaterialTag::new(Some(paint))),
            Tag::Material(MaterialTag::new(Some(gone))),
            Tag::Material(boxed),
            Tag::Material(MaterialTag::new(None)),
        ];
        let mut eval = EvaluatedScene::new();
        eval.update(&doc.scene);
        let layers = |eval: &EvaluatedScene, id| {
            let node = eval.nodes().iter().find(|n| n.id == id).unwrap();
            eval.material_layers(node.materials)
                .iter()
                .map(|l| (l.material, l.projection))
                .collect::<Vec<_>>()
        };
        let expected = [(paint, Projection::Uv), (label, Projection::Box)];
        assert_eq!(
            layers(&eval, group),
            expected,
            "in order; missing and empty links skipped"
        );
        assert_eq!(layers(&eval, cube), expected, "inherited");
        let node = eval.nodes().iter().find(|n| n.id == cube).unwrap();
        assert_eq!(
            node.drawable.unwrap().color,
            Material::new("").color,
            "the top layer's material"
        );
        // Its own tag replaces the inherited layers.
        doc.scene.get_mut(cube).unwrap().data.tags = vec![Tag::Material(MaterialTag::new(Some(paint)))];
        eval.update(&doc.scene);
        assert_eq!(layers(&eval, cube), [(paint, Projection::Uv)]);

        // Clones show their source's layers.
        let cloner = doc
            .scene
            .insert(Node::new("Cloner", ObjectKindTag::Cloner.default_kind()));
        doc.scene.reparent(group, Some(cloner), false).unwrap();
        eval.update(&doc.scene);
        let clone = eval.instances().iter().find(|i| i.source == cube).unwrap();
        assert_eq!(
            eval.material_layers(clone.materials)
                .iter()
                .map(|l| l.material)
                .collect::<Vec<_>>(),
            [paint]
        );

        // A Subdivision Surface without tags shows its cage's.
        let subd = doc
            .scene
            .insert(Node::new("SubD", ObjectKindTag::SubdivisionSurface.default_kind()));
        let cage = doc
            .scene
            .insert_child(subd, Node::new("Cage", ObjectKindTag::Cube.default_kind()))
            .unwrap();
        doc.scene.get_mut(cage).unwrap().data.tags = vec![Tag::Material(boxed)];
        eval.update(&doc.scene);
        assert_eq!(layers(&eval, subd), [(label, Projection::Box)]);
    }

    #[test]
    fn animated_objects_and_their_children_move_with_the_frame() {
        use grid4d_scene::{Axis, Curve, Interpolation, Key, Param, Track};
        let mut doc = Document::with_demo_scene();
        let (group, cylinder) = (id_of(&doc, "Group"), id_of(&doc, "Cylinder"));
        let linear = |keys: &[(f64, f32)]| {
            Curve::from_keys(keys.iter().map(|&(f, v)| Key {
                interpolation: Interpolation::Linear,
                ..Key::new(f, v)
            }))
        };
        doc.scene.get_mut(group).unwrap().data.tracks = vec![Track {
            param: Param::Position(Axis::Y),
            curve: linear(&[(0.0, 0.0), (10.0, 300.0)]),
        }];
        let world = |eval: &EvaluatedScene, id| eval.nodes().iter().find(|n| n.id == id).unwrap().world;
        let mut eval = EvaluatedScene::new();
        eval.set_frame(5.0);
        eval.update(&doc.scene);
        assert!(
            (world(&eval, group).w_axis.y - 150.0).abs() < 1e-3,
            "halfway up at frame 5"
        );
        let child = world(&eval, cylinder).w_axis.y;
        assert!((child - (150.0 + 100.0)).abs() < 1e-3, "the child follows: {child}");
        assert_eq!(
            doc.scene.get(group).unwrap().data.transform.position.y,
            0.0,
            "the document is untouched"
        );

        eval.set_frame(10.0);
        assert!(eval.update(&doc.scene), "a new frame re-evaluates an animated scene");
        assert!((world(&eval, group).w_axis.y - 300.0).abs() < 1e-3);
        eval.set_frame(10.0);
        assert!(!eval.update(&doc.scene), "the same frame does not");

        // Without animation a new frame changes nothing and costs nothing.
        doc.scene.get_mut(group).unwrap().data.tracks.clear();
        eval.update(&doc.scene);
        eval.set_frame(42.0);
        assert!(!eval.update(&doc.scene));
    }

    #[test]
    fn a_phong_tag_sets_the_shading_of_its_object_only() {
        let mut doc = Document::with_demo_scene();
        let (cube, sphere) = (id_of(&doc, "Cube"), id_of(&doc, "Sphere"));
        let mut eval = EvaluatedScene::new();
        let shading = |eval: &EvaluatedScene, id| {
            eval.nodes()
                .iter()
                .find(|n| n.id == id)
                .unwrap()
                .drawable
                .unwrap()
                .shading
        };
        eval.update(&doc.scene);
        assert_eq!(
            shading(&eval, cube),
            Shading::from_angle(DEFAULT_PHONG_ANGLE),
            "no tag: the default"
        );

        doc.scene.get_mut(cube).unwrap().data.tags = vec![Tag::Phong {
            angle_limit: true,
            angle: 0.0,
            weighted: false,
        }];
        doc.scene.get_mut(sphere).unwrap().data.tags = vec![Tag::Phong {
            angle_limit: false,
            angle: 0.2,
            weighted: false,
        }];
        eval.update(&doc.scene);
        assert_eq!(shading(&eval, cube), Shading::from_angle(0.0), "flat");
        assert_eq!(
            shading(&eval, sphere),
            Shading::from_angle(std::f32::consts::PI),
            "no limit: all smooth"
        );
        assert_eq!(
            shading(&eval, id_of(&doc, "Box")),
            Shading::default(),
            "others keep the default"
        );
    }

    #[test]
    fn a_target_tag_turns_the_object_and_its_children_follow() {
        let mut doc = Document::new("aim");
        let target = doc.scene.insert(Node::new("Target", ObjectKind::Null));
        let camera = doc.scene.insert(
            Node::new(
                "Cam",
                ObjectKind::Camera {
                    fov_y_deg: 40.0,
                    lens: grid4d_scene::Lens::default(),
                },
            )
            .with_position(Vec3::new(300.0, 200.0, 0.0)),
        );
        let child = doc
            .scene
            .insert_child(
                camera,
                Node::new("Child", ObjectKind::Null).with_position(Vec3::new(0.0, 0.0, -100.0)),
            )
            .unwrap();
        let world = |eval: &EvaluatedScene, id| eval.nodes().iter().find(|n| n.id == id).unwrap().world;
        let aim = |doc: &mut Document, target: Option<NodeId>, pitch: bool| {
            doc.scene.get_mut(camera).unwrap().data.tags = vec![Tag::Target {
                target,
                up: None,
                pitch,
            }];
        };
        let mut eval = EvaluatedScene::new();

        aim(&mut doc, Some(target), true);
        eval.update(&doc.scene);
        let cam = world(&eval, camera);
        let forward = cam.transform_vector3(-Vec3::Z).normalize();
        let expected = (Vec3::ZERO - Vec3::new(300.0, 200.0, 0.0)).normalize();
        assert!(forward.abs_diff_eq(expected, 1e-5), "−Z faces the target: {forward}");
        assert!(cam.transform_vector3(Vec3::Y).y > 0.0, "and stays upright");
        assert!(
            cam.w_axis.truncate().abs_diff_eq(Vec3::new(300.0, 200.0, 0.0), 1e-4),
            "it only turns"
        );
        // The child sits 100 cm in front of the camera, along its line of sight.
        let ahead = world(&eval, child).w_axis.truncate();
        assert!(
            ahead.abs_diff_eq(Vec3::new(300.0, 200.0, 0.0) + expected * 100.0, 1e-3),
            "{ahead}"
        );
        assert_eq!(
            doc.scene.get(camera).unwrap().data.transform.rotation,
            Vec3::ZERO,
            "the document's rotation is untouched"
        );

        aim(&mut doc, Some(target), false);
        eval.update(&doc.scene);
        let level = world(&eval, camera).transform_vector3(-Vec3::Z).normalize();
        assert!(
            level.abs_diff_eq(Vec3::new(-1.0, 0.0, 0.0), 1e-5),
            "Pitch off: level, {level}"
        );

        for ignored in [Some(camera), Some(child), None] {
            aim(&mut doc, ignored, true);
            eval.update(&doc.scene);
            assert_eq!(
                world(&eval, camera),
                doc.scene.world_matrix(camera),
                "{ignored:?} changes nothing"
            );
        }
        aim(&mut doc, Some(target), true);
        doc.scene.get_mut(target).unwrap().data.visible_in_editor = false;
        eval.update(&doc.scene);
        assert_eq!(
            world(&eval, camera),
            doc.scene.world_matrix(camera),
            "a hidden target changes nothing"
        );
    }

    /// A straight path 400 cm long from the origin along +X, its points
    /// unevenly spaced.
    fn straight_path() -> Node {
        let points = [0.0, 10.0, 20.0, 400.0].map(|x| Vec3::new(x, 0.0, 0.0)).to_vec();
        let spline = grid4d_geom::spline::Spline::new(grid4d_geom::spline::SplineType::Linear, points, false);
        Node::new(
            "Path",
            ObjectKind::Spline {
                spline: SplineHandle::new(spline),
                interpolation: grid4d_geom::spline::Interpolation::default(),
                components: Components::default(),
            },
        )
    }

    fn world_of(eval: &EvaluatedScene, id: NodeId) -> Mat4 {
        eval.nodes().iter().find(|n| n.id == id).unwrap().world
    }

    fn place_of(eval: &EvaluatedScene, id: NodeId) -> Vec3 {
        world_of(eval, id).w_axis.truncate()
    }

    #[test]
    fn a_camera_rides_its_path_and_the_document_stays_as_it_was() {
        use grid4d_scene::{AlongPath, Key, Param, Track};
        let mut doc = Document::new("rails");
        let path = doc
            .scene
            .insert(straight_path().with_position(Vec3::new(0.0, 100.0, 0.0)));
        let mut camera = Node::new("Cam", ObjectKindTag::Camera.default_kind()).with_position(Vec3::splat(-50.0));
        camera.data.transform.scale = Vec3::splat(2.0);
        camera.data.tags = vec![Tag::AlongPath(AlongPath {
            spline: Some(path),
            offset: 0.25,
            ..AlongPath::for_kind(&camera.data.kind)
        })];
        camera.data.tracks = vec![Track {
            param: Param::PathPosition,
            curve: grid4d_scene::Curve::from_keys([(0.0, 0.0), (10.0, 0.5)].map(|(f, v)| Key {
                interpolation: grid4d_scene::Interpolation::Linear,
                ..Key::new(f, v)
            })),
        }];
        let camera = doc.scene.insert(camera);
        let child = Node::new("Child", ObjectKind::Null).with_position(Vec3::new(0.0, 0.0, -10.0));
        let child = doc.scene.insert_child(camera, child).unwrap();
        let before = doc.scene.get(camera).unwrap().data.clone();

        let mut eval = EvaluatedScene::new();
        for (frame, x) in [(0.0, 100.0), (5.0, 200.0), (7.5, 250.0), (10.0, 300.0)] {
            eval.set_frame(frame);
            assert!(eval.update(&doc.scene), "a new frame moves it");
            let world = world_of(&eval, camera);
            let at = world.w_axis.truncate();
            assert!(at.abs_diff_eq(Vec3::new(x, 100.0, 0.0), 1e-2), "frame {frame}: {at}");
            // It looks (−Z) along the path, upright, at its own scale.
            assert!(world.transform_vector3(Vec3::NEG_Z).abs_diff_eq(Vec3::X * 2.0, 1e-4));
            assert!(world.transform_vector3(Vec3::Y).abs_diff_eq(Vec3::Y * 2.0, 1e-4));
            let ahead = place_of(&eval, child);
            assert!(
                ahead.abs_diff_eq(at + Vec3::X * 20.0, 1e-2),
                "the child follows: {ahead}"
            );
        }
        assert_eq!(doc.scene.get(camera).unwrap().data, before);
        assert!(eval.on_path(camera) && !eval.on_path(child) && !eval.on_path(path));

        // A moved path takes it along; a hidden one still carries it.
        doc.scene.get_mut(path).unwrap().data.transform.position.y = 0.0;
        doc.scene.get_mut(path).unwrap().data.visible_in_editor = false;
        eval.update(&doc.scene);
        assert!(place_of(&eval, camera).abs_diff_eq(Vec3::X * 300.0, 1e-2));

        // With a Target tag too: the path places it, the target turns it.
        let target = doc
            .scene
            .insert(Node::new("Target", ObjectKind::Null).with_position(Vec3::new(300.0, 0.0, 500.0)));
        doc.scene.get_mut(camera).unwrap().data.tags.push(Tag::Target {
            target: Some(target),
            up: None,
            pitch: true,
        });
        eval.update(&doc.scene);
        let world = world_of(&eval, camera);
        assert!(world.w_axis.truncate().abs_diff_eq(Vec3::X * 300.0, 1e-2));
        assert!(
            world
                .transform_vector3(Vec3::NEG_Z)
                .normalize()
                .abs_diff_eq(Vec3::Z, 1e-3)
        );
    }

    #[test]
    fn a_path_that_cannot_be_followed_changes_nothing() {
        use grid4d_scene::AlongPath;
        let mut doc = Document::new("no path");
        let path = doc.scene.insert(straight_path());
        let null = doc.scene.insert(Node::new("Null", ObjectKind::Null));
        let cube = Node::new("Cube", ObjectKindTag::Cube.default_kind()).with_position(Vec3::splat(7.0));
        let cube = doc.scene.insert(cube);
        let inside = doc.scene.insert_child(cube, straight_path()).unwrap();
        let mut eval = EvaluatedScene::new();
        let ride = |doc: &mut Document, spline, tangential| {
            doc.scene.get_mut(cube).unwrap().data.tags = vec![Tag::AlongPath(AlongPath {
                spline,
                position: 1.0,
                tangential,
                ..AlongPath::default()
            })];
        };
        for ignored in [None, Some(null), Some(cube), Some(inside)] {
            ride(&mut doc, ignored, true);
            eval.update(&doc.scene);
            assert_eq!(world_of(&eval, cube), doc.scene.world_matrix(cube), "{ignored:?}");
            assert!(!eval.on_path(cube));
        }
        // Tangential off: only its place changes.
        doc.scene.get_mut(cube).unwrap().data.transform.rotation.y = 0.5;
        ride(&mut doc, Some(path), false);
        eval.update(&doc.scene);
        let (own, riding) = (doc.scene.world_matrix(cube), world_of(&eval, cube));
        assert_eq!(riding.x_axis, own.x_axis);
        assert_eq!(riding.z_axis, own.z_axis);
        assert!(riding.w_axis.truncate().abs_diff_eq(Vec3::X * 400.0, 1e-2));
        // Its path gone: back where it was.
        doc.scene.remove(path);
        eval.update(&doc.scene);
        assert_eq!(world_of(&eval, cube), doc.scene.world_matrix(cube));
    }

    #[test]
    fn lights_cloners_and_paths_ride_too() {
        use grid4d_scene::AlongPath;
        let mut doc = Document::new("ride");
        let rail = doc.scene.insert(straight_path());
        let riding = |spline, kind: &ObjectKind| {
            Tag::AlongPath(AlongPath {
                spline: Some(spline),
                position: 0.5,
                ..AlongPath::for_kind(kind)
            })
        };
        let mut light = Node::new("Light", ObjectKind::light([1.0; 3], 1.0));
        light.data.tags = vec![riding(rail, &light.data.kind)];
        doc.scene.insert(light);
        let mut cloner = Node::new("Cloner", ObjectKindTag::Cloner.default_kind());
        cloner.data.tags = vec![riding(rail, &cloner.data.kind)];
        let cloner = doc.scene.insert(cloner);
        doc.scene
            .insert_child(cloner, Node::new("Clone", ObjectKindTag::Sphere.default_kind()))
            .unwrap();
        // A path inside a group that rides, with an object on it below.
        let mut group = Node::new("Group", ObjectKind::Null);
        group.data.tags = vec![riding(rail, &group.data.kind)];
        let group = doc.scene.insert(group);
        let carried = doc.scene.insert_child(group, straight_path()).unwrap();
        let mut cube = Node::new("Cube", ObjectKindTag::Cube.default_kind());
        cube.data.tags = vec![riding(carried, &cube.data.kind)];
        let cube = doc.scene.insert(cube);

        let mut eval = EvaluatedScene::new();
        eval.update(&doc.scene);
        let [light] = eval.lights() else { panic!("one light") };
        assert!(light.position.abs_diff_eq(Vec3::X * 200.0, 1e-2));
        assert!(light.direction.abs_diff_eq(Vec3::X, 1e-4), "it shines along the path");
        assert!(!eval.instances().is_empty());
        let mut own = EvaluatedScene::new();
        doc.scene.get_mut(cloner).unwrap().data.tags.clear();
        own.update(&doc.scene);
        let moved = world_of(&eval, cloner) * world_of(&own, cloner).inverse();
        for (a, b) in eval.instances().iter().zip(own.instances()) {
            assert!(a.world.abs_diff_eq(moved * b.world, 1e-2), "every clone moved along");
        }
        // The group turned +Z along X, so its path runs along −Z from (200, 0, 0).
        let at = place_of(&eval, cube);
        assert!(at.abs_diff_eq(Vec3::new(200.0, 0.0, -200.0), 1e-2), "{at}");
    }

    #[test]
    fn visible_lights_are_listed_where_they_shine() {
        use grid4d_scene::Transform;
        let mut doc = Document::new("lights");
        let target = doc
            .scene
            .insert(Node::new("Target", ObjectKind::Null).with_position(Vec3::new(300.0, 0.0, 0.0)));
        let mut spot = Node::new(
            "Spot",
            ObjectKind::Light {
                color: [1.0, 0.5, 0.0],
                intensity: 2.0,
                light_type: LightType::Spot,
                details: LightDetails::default(),
                shadow: LightShadow::None,
                linking: grid4d_scene::Linking::default(),
                group: String::new(),
            },
        )
        .with_transform(Transform::from_position(Vec3::new(0.0, 300.0, 0.0)));
        spot.data.tags = vec![Tag::Target {
            target: Some(target),
            up: None,
            pitch: true,
        }];
        let spot = doc.scene.insert(spot);
        let mut off = Node::new("Off", ObjectKind::light([1.0; 3], 1.0));
        off.data.visible_in_editor = false;
        doc.scene.insert(off);
        let mut eval = EvaluatedScene::new();
        eval.update(&doc.scene);
        let [light] = eval.lights() else {
            panic!("one visible light: {:?}", eval.lights())
        };
        assert_eq!((light.id, light.light_type), (spot, LightType::Spot));
        assert!(light.position.abs_diff_eq(Vec3::new(0.0, 300.0, 0.0), 1e-4));
        let towards_target = (Vec3::new(300.0, 0.0, 0.0) - light.position).normalize();
        assert!(
            light.direction.abs_diff_eq(towards_target, 1e-4),
            "the Target tag aims it"
        );
        assert_eq!(light.color, [2.0, 1.0, 0.0], "colour × intensity");
    }

    #[test]
    fn an_unchanged_scene_is_not_evaluated_again() {
        let mut doc = Document::with_demo_scene();
        let mut eval = EvaluatedScene::new();
        assert!(eval.update(&doc.scene));
        assert!(!eval.update(&doc.scene), "nothing changed");
        let _ = doc.scene.get(id_of(&doc, "Cube"));
        assert!(!eval.update(&doc.scene), "reading is not changing");

        let cube = id_of(&doc, "Cube");
        doc.scene.get_mut(cube).unwrap().data.transform.position.x = 42.0;
        assert!(eval.update(&doc.scene));
        let node = eval.nodes().iter().find(|n| n.id == cube).unwrap();
        assert_eq!(node.world.w_axis.x, 42.0);

        // A replaced document is always re-evaluated.
        doc = Document::with_demo_scene();
        assert!(eval.update(&doc.scene));
    }

    #[test]
    fn steady_state_updates_reuse_capacity() {
        let mut doc = Document::with_demo_scene();
        doc.scene.insert(Node::new("Mesh", polygon_cube()));
        let effector = doc
            .scene
            .insert(Node::new("Random", ObjectKindTag::RandomEffector.default_kind()));
        let cloner = doc.scene.insert(Node::new(
            "Cloner",
            ObjectKind::Cloner {
                cloner: cloner::Cloner::default(),
                object: None,
                effectors: vec![effector],
            },
        ));
        doc.scene
            .insert_child(cloner, Node::new("Clone", ObjectKindTag::Sphere.default_kind()))
            .unwrap();
        let mut eval = EvaluatedScene::new();
        let mut simulated = crate::Overrides::default();
        simulated.set(cloner, Mat4::from_translation(Vec3::Y * 10.0));
        eval.set_overrides(&simulated);
        eval.update(&doc.scene);
        let capacity = |e: &EvaluatedScene| {
            (
                e.nodes.capacity(),
                e.meshes.capacity(),
                e.polygons.capacity(),
                e.shown.capacity(),
                e.walk_stack.capacity(),
                e.instances.capacity(),
                e.sources.capacity(),
                e.cloning.effects.capacity(),
                e.cloning.placements.capacity(),
                e.override_stack.capacity(),
            )
        };
        let before = capacity(&eval);
        let cube = id_of(&doc, "Cube");
        for i in 0..100 {
            doc.scene.get_mut(cube).unwrap().data.transform.position.y = f32::from(u8::try_from(i).unwrap());
            assert!(eval.update(&doc.scene));
        }
        assert_eq!(capacity(&eval), before);
    }

    fn polygon_cube() -> ObjectKind {
        let mesh = crate::editable_mesh(&ObjectKindTag::Cube.default_kind()).unwrap();
        ObjectKind::polygon(MeshHandle::new(mesh))
    }

    #[test]
    fn polygon_objects_expose_their_mesh_while_visible() {
        let mut doc = Document::new("meshes");
        let kind = polygon_cube();
        let ObjectKind::Polygon { mesh, .. } = &kind else {
            unreachable!()
        };
        let mesh = mesh.clone();
        let id = doc.scene.insert(Node::new("Mesh", kind));
        let mut eval = EvaluatedScene::new();
        eval.update(&doc.scene);
        let node = eval.nodes()[0];
        assert_eq!(node.pick, PickShape::Mesh(mesh.id()));
        assert_eq!(node.bounds, mesh.bounds());
        assert_eq!(eval.mesh(mesh.id()), Some(&mesh));
        let (found, found_mesh, components) = eval.polygon(id).unwrap();
        assert_eq!((found.id, found_mesh.id()), (id, mesh.id()));
        assert_eq!(*components, Components::default());

        doc.scene.get_mut(id).unwrap().data.visible_in_editor = false;
        eval.update(&doc.scene);
        assert_eq!(eval.mesh(mesh.id()), None, "hidden objects are not drawn or picked");
        assert!(eval.polygon(id).is_none());
    }

    #[test]
    fn hidden_polygons_are_neither_drawn_nor_picked() {
        let mut doc = Document::new("hidden");
        let kind = polygon_cube();
        let ObjectKind::Polygon { mesh, .. } = &kind else {
            unreachable!()
        };
        let own = mesh.clone();
        let id = doc.scene.insert(Node::new("Mesh", kind));
        let hide = |doc: &mut Document, faces: &[usize]| {
            let ObjectKind::Polygon { components, .. } = &mut doc.scene.get_mut(id).unwrap().data.kind else {
                unreachable!()
            };
            let hidden = &mut components.make_mut().hidden.polygons;
            hidden.clear();
            for &f in faces {
                hidden.insert(f);
            }
        };
        let shown = |eval: &EvaluatedScene| {
            let node = eval.nodes()[0];
            let PickShape::Mesh(pick) = node.pick else {
                panic!("{:?}", node.pick)
            };
            assert_eq!(
                node.drawable.map(|d| d.key),
                Some(MeshKey::Polygon(pick)),
                "drawn as picked"
            );
            eval.mesh(pick).unwrap().clone()
        };
        let mut eval = EvaluatedScene::new();

        hide(&mut doc, &[0, 2]);
        eval.update(&doc.scene);
        let first = shown(&eval);
        assert_ne!(first.id(), own.id());
        assert_eq!(first.mesh().face_count(), 4);
        assert_eq!(first.mesh().face(0), own.mesh().face(1), "the other faces, in order");
        let (_, mesh, _) = eval.polygon(id).unwrap();
        assert_eq!(mesh.id(), own.id(), "components keep the object's own mesh");

        doc.scene.get_mut(id).unwrap().data.transform.position.x = 5.0;
        eval.update(&doc.scene);
        assert_eq!(
            shown(&eval).id(),
            first.id(),
            "built again only when the hidden set changes"
        );

        hide(&mut doc, &[0, 1, 2, 3, 4, 5]);
        eval.update(&doc.scene);
        assert_eq!(eval.nodes()[0].drawable, None, "nothing left to draw");

        hide(&mut doc, &[]);
        eval.update(&doc.scene);
        assert_eq!(shown(&eval).id(), own.id());
        assert!(eval.shown.is_empty(), "the shown mesh is dropped");
    }

    /// A document with a Subdivision Surface whose cage is a polygon cube, plus a
    /// second child (a sphere). Returns (doc, generator, cage, sphere).
    fn generator_scene() -> (Document, NodeId, NodeId, NodeId) {
        let mut doc = Document::new("sds");
        let sds = doc.scene.insert(Node::new(
            "Subdivision Surface",
            ObjectKindTag::SubdivisionSurface.default_kind(),
        ));
        let cage = doc.scene.insert_child(sds, Node::new("Cage", polygon_cube())).unwrap();
        let sphere = doc
            .scene
            .insert_child(sds, Node::new("Sphere", ObjectKindTag::Sphere.default_kind()))
            .unwrap();
        (doc, sds, cage, sphere)
    }

    #[test]
    fn a_render_evaluation_uses_render_visibility_and_levels() {
        let (mut doc, sds, _, sphere) = generator_scene();
        // Default levels: 2 in the viewport, 3 for the renderer.
        let mut editor = EvaluatedScene::new();
        editor.update(&doc.scene);
        let mut render = EvaluatedScene::for_render();
        render.update(&doc.scene);
        assert_eq!(render.purpose(), Purpose::Render);
        let faces = |eval: &EvaluatedScene| result_of(eval, sds).mesh().face_count();
        assert_eq!(faces(&render), faces(&editor) * 4, "one more level");

        // Hidden in the renderer only: gone from the render, still in the editor.
        doc.scene.get_mut(sphere).unwrap().data.visible_in_render = false;
        let mut cube = Node::new("Cube", ObjectKindTag::Cube.default_kind());
        cube.data.visible_in_render = false;
        let cube = doc.scene.insert(cube);
        editor.update(&doc.scene);
        render.update(&doc.scene);
        for id in [cube, sphere] {
            assert!(editor.nodes().iter().any(|n| n.id == id));
            assert!(!render.nodes().iter().any(|n| n.id == id));
        }
    }

    fn node(eval: &EvaluatedScene, id: NodeId) -> &EvaluatedNode {
        eval.nodes().iter().find(|n| n.id == id).unwrap()
    }

    fn result_of(eval: &EvaluatedScene, id: NodeId) -> MeshHandle {
        let PickShape::Mesh(mesh) = node(eval, id).pick else {
            panic!("no result")
        };
        eval.mesh(mesh).unwrap().clone()
    }

    #[test]
    fn sculpt_levels_show_by_use_and_are_kept_until_something_changes() {
        use grid4d_scene::{Sculpt, SculptLevel};
        let mut doc = Document::new("Levels");
        let base = MeshHandle::new(grid4d_geom::primitives::cube(Vec3::splat(100.), [1, 1, 1]));
        let id = doc.scene.insert(Node::new("Cube", ObjectKind::polygon(base.clone())));
        let mut tag = Sculpt::zero(8).subdivided(26).subdivided(98);
        // A bump on level 2, along the normal of a point of the top face.
        let levels = grid4d_geom::multires::Levels::new(base.mesh(), &Default::default(), 2).unwrap();
        let plain = levels.reconstruct(base.mesh().points(), 2, |_, _| {}, None).unwrap();
        let top = (0..98)
            .max_by(|&a, &b| plain.points()[a].y.total_cmp(&plain.points()[b].y))
            .unwrap();
        let rest = plain.points()[top].y;
        *tag.layers[0].levels[2].get_mut(top).unwrap() = Vec3::Y * 5.;
        (tag.edit, tag.view, tag.render) = (2, 1, 2);
        doc.scene
            .get_mut(id)
            .unwrap()
            .data
            .tags
            .push(Tag::Sculpt(tag.clone().into()));
        let shown = |eval: &EvaluatedScene| {
            eval.mesh(match node(eval, id).pick {
                PickShape::Mesh(m) => m,
                _ => panic!("a mesh"),
            })
            .unwrap()
            .clone()
        };
        let mut eval = EvaluatedScene::new();
        eval.update(&doc.scene);
        assert_eq!(
            (shown(&eval).mesh().point_count(), eval.sculpt_level_shown(id)),
            (26, Some(1))
        );
        assert!(eval.sculpt_frames(id).is_empty(), "frames only for the sculpted object");
        assert_eq!(
            eval.polygon(id).unwrap().1.id(),
            base.id(),
            "components stay on the base"
        );
        // An unchanged tag keeps its mesh; the object being sculpted shows Edit with frames.
        let kept = shown(&eval).id();
        doc.scene.get_mut(id).unwrap().data.name = "Renamed".into();
        eval.update(&doc.scene);
        assert_eq!(shown(&eval).id(), kept);
        eval.set_sculpt_target(Some(id));
        eval.update(&doc.scene);
        let edit = shown(&eval);
        assert_eq!((edit.mesh().point_count(), eval.sculpt_frames(id).len()), (98, 98));
        let lift = edit.mesh().points()[top].y;
        assert!((lift - rest - 5.).abs() < 0.01, "the bump stands {lift} over {rest}");
        // Renders and exports show Render; a weaker layer lowers the bump.
        let mut render = EvaluatedScene::for_render();
        render.update(&doc.scene);
        assert_eq!(render.sculpted(id).unwrap().mesh().point_count(), 98);
        let mut export = EvaluatedScene::new();
        export.set_sculpt_level(SculptLevel::Render);
        export.update(&doc.scene);
        assert_eq!(export.sculpted(id).unwrap().mesh(), render.sculpted(id).unwrap().mesh());
        tag.layers[0].strength = 0.5;
        if let [Tag::Sculpt(t)] = doc.scene.get_mut(id).unwrap().data.tags.as_mut_slice() {
            *t = tag.clone().into();
        }
        render.update(&doc.scene);
        let half = render.sculpted(id).unwrap().mesh().points()[top].y;
        assert!((half - (lift - 2.5)).abs() < 0.01, "half the bump: {half} from {lift}");
        // Hidden polygons are numbered on level 0: a finer level shows them all.
        if let ObjectKind::Polygon { components, .. } = &mut doc.scene.get_mut(id).unwrap().data.kind {
            components.make_mut().hidden.polygons.insert(0);
        }
        eval.update(&doc.scene);
        assert_eq!(shown(&eval).mesh().face_count(), 96);
        // Off, the object shows its own mesh.
        tag.enabled = false;
        if let [Tag::Sculpt(t)] = doc.scene.get_mut(id).unwrap().data.tags.as_mut_slice() {
            *t = tag.into();
        }
        eval.set_sculpt_target(None);
        eval.update(&doc.scene);
        assert_eq!(eval.sculpted(id), None);
        assert_eq!(shown(&eval).mesh().face_count(), 5);
    }

    #[test]
    fn sculpt_export_level_reaches_nested_generator_inputs() {
        let mut doc = Document::new("Export");
        let join = || Node::new("Join", ObjectKindTag::Join.default_kind());
        let outer = doc.scene.insert(join());
        let inner = doc.scene.insert_child(outer, join()).unwrap();
        let mut cage = Node::new("Cage", polygon_cube());
        let mut tag = grid4d_scene::Sculpt::zero(8).subdivided(26);
        tag.view = 0;
        cage.data.tags.push(Tag::Sculpt(tag.into()));
        doc.scene.insert_child(inner, cage).unwrap();
        let mut eval = EvaluatedScene::new();
        eval.update(&doc.scene);
        assert_eq!(result_of(&eval, outer).mesh().face_count(), 6);
        eval.set_sculpt_level(grid4d_scene::SculptLevel::Render);
        eval.update(&doc.scene);
        assert_eq!(result_of(&eval, outer).mesh().face_count(), 24);
        let baked = crate::generator_at_level(
            &doc.scene,
            outer,
            0.,
            &crate::Pictures::default(),
            grid4d_scene::SculptLevel::Render,
        )
        .unwrap();
        assert_eq!(&baked.mesh, result_of(&eval, outer).mesh());
    }

    #[test]
    fn changing_hard_edges_rebuilds_sculpt_levels() {
        let mut doc = Document::new("Sharp");
        let mut cage = Node::new("Cage", polygon_cube());
        cage.data
            .tags
            .push(Tag::Sculpt(grid4d_scene::Sculpt::zero(8).subdivided(26).into()));
        let id = doc.scene.insert(cage);
        let mut eval = EvaluatedScene::new();
        eval.update(&doc.scene);
        let before = eval.sculpted(id).unwrap().clone();
        if let ObjectKind::Polygon { components, .. } = &mut doc.scene.get_mut(id).unwrap().data.kind {
            components.make_mut().hard.insert(0);
        }
        eval.update(&doc.scene);
        assert_ne!(before.mesh().points(), eval.sculpted(id).unwrap().mesh().points());
    }

    #[test]
    fn sculpt_changes_generator_inputs_and_preserves_a_shared_base() {
        let (mut doc, sds, cage, _) = generator_scene();
        let kind = doc.scene.get(cage).unwrap().data.kind.clone();
        let ObjectKind::Polygon { mesh: base, .. } = &kind else {
            panic!("polygon")
        };
        let copy = doc.scene.insert(Node::new("Copy", kind.clone()));
        let mut eval = EvaluatedScene::new();
        eval.update(&doc.scene);
        let before = result_of(&eval, sds);
        let mut layer = grid4d_scene::Sculpt::zero(base.mesh().point_count());
        let offsets = &mut layer.layers[0].levels[0];
        for i in 0..offsets.len() {
            *offsets.get_mut(i).unwrap() = Vec3::Y * 10.;
        }
        doc.scene
            .get_mut(cage)
            .unwrap()
            .data
            .tags
            .push(Tag::Sculpt(layer.into()));
        eval.update(&doc.scene);
        let after = result_of(&eval, sds);
        for (&a, &b) in before.mesh().points().iter().zip(after.mesh().points()) {
            assert!(b.distance(a + Vec3::Y * 10.) < 0.001);
        }
        assert_eq!(result_of(&eval, copy).id(), base.id());
        eval.set_sculpt_target(Some(copy));
        eval.update(&doc.scene);
        assert_ne!(result_of(&eval, copy).id(), base.id());
        assert_eq!(eval.polygon(copy).unwrap().1.id(), base.id());
        assert_eq!(result_of(&eval, sds).id(), after.id());
        eval.set_sculpt_target(None);
        doc.scene.get_mut(cage).unwrap().data.tags.clear();
        eval.update(&doc.scene);
        assert_eq!(result_of(&eval, sds).mesh(), before.mesh());
        assert_eq!(result_of(&eval, copy).id(), base.id());
    }

    #[test]
    fn a_generator_shows_its_cage_smoothed_and_hides_the_cage() {
        let (doc, sds, cage, sphere) = generator_scene();
        let mut eval = EvaluatedScene::new();
        eval.update(&doc.scene);
        let result = result_of(&eval, sds);
        assert_eq!(result.mesh().face_count(), 6 * 4 * 4, "two levels on a cube");
        assert_eq!(
            node(&eval, sds).drawable.map(|d| d.key),
            Some(MeshKey::Polygon(result.id()))
        );
        assert_eq!(node(&eval, sds).bounds, result.bounds());
        let cage_node = node(&eval, cage);
        assert_eq!(
            (cage_node.drawable, cage_node.pick),
            (None, PickShape::None),
            "the cage is not drawn"
        );
        assert!(cage_node.bounds.is_some(), "but can still be framed");
        assert!(eval.polygon(cage).is_some(), "and edited in component modes");
        assert!(
            node(&eval, sphere).drawable.is_some(),
            "a second child is drawn as it is"
        );
        assert_eq!(crate::generator_mesh(&doc.scene, sds, 0.0).unwrap(), *result.mesh());
    }

    #[test]
    fn a_generator_rebuilds_only_when_its_inputs_change() {
        let (mut doc, sds, cage, _) = generator_scene();
        let mut eval = EvaluatedScene::new();
        eval.update(&doc.scene);
        let first = result_of(&eval, sds).id();

        doc.scene.get_mut(sds).unwrap().data.transform.position.x = 50.0;
        eval.update(&doc.scene);
        assert_eq!(
            result_of(&eval, sds).id(),
            first,
            "moving the generator changes nothing"
        );
        let ObjectKind::Polygon { components, .. } = &mut doc.scene.get_mut(cage).unwrap().data.kind else {
            unreachable!()
        };
        components.make_mut().selected.points.insert(0);
        eval.update(&doc.scene);
        assert_eq!(
            result_of(&eval, sds).id(),
            first,
            "selecting cage points changes nothing"
        );

        doc.scene.get_mut(cage).unwrap().data.transform.position.y = 10.0;
        eval.update(&doc.scene);
        let moved = result_of(&eval, sds);
        assert_ne!(moved.id(), first, "moving the cage does");
        assert!(
            moved.bounds().unwrap().min.y > -100.0 + 9.0,
            "the result follows the cage"
        );

        let ObjectKind::SubdivisionSurface { viewport_levels, .. } = &mut doc.scene.get_mut(sds).unwrap().data.kind
        else {
            unreachable!()
        };
        *viewport_levels = 1;
        eval.update(&doc.scene);
        assert_eq!(result_of(&eval, sds).mesh().face_count(), 24, "fewer levels");
    }

    #[test]
    fn a_disabled_generator_shows_its_cage_and_a_hidden_one_hides_everything() {
        let (mut doc, sds, cage, _) = generator_scene();
        let mut eval = EvaluatedScene::new();
        doc.scene.get_mut(sds).unwrap().data.enabled = false;
        eval.update(&doc.scene);
        assert_eq!(node(&eval, sds).drawable, None);
        assert!(
            node(&eval, cage).drawable.is_some(),
            "the cage is drawn as a normal object"
        );

        doc.scene.get_mut(sds).unwrap().data.enabled = true;
        doc.scene.get_mut(sds).unwrap().data.visible_in_editor = false;
        eval.update(&doc.scene);
        assert!(eval.nodes().is_empty(), "nothing of it is visible");
    }

    #[test]
    fn a_cage_merges_its_own_children_and_primitives_work() {
        let (mut doc, sds, cage, _) = generator_scene();
        let child = doc
            .scene
            .insert_child(cage, Node::new("Child", polygon_cube()))
            .unwrap();
        doc.scene.get_mut(child).unwrap().data.transform.position.x = 500.0;
        let mut eval = EvaluatedScene::new();
        eval.update(&doc.scene);
        assert_eq!(
            result_of(&eval, sds).mesh().face_count(),
            2 * 96,
            "both cubes, smoothed as one mesh"
        );
        assert_eq!(
            node(&eval, child).drawable,
            None,
            "the cage's child is part of the cage"
        );

        doc.scene.get_mut(cage).unwrap().data.kind = ObjectKindTag::Cube.default_kind();
        eval.update(&doc.scene);
        assert_eq!(
            result_of(&eval, sds).mesh().face_count(),
            2 * 96,
            "a primitive cage too"
        );
    }

    #[test]
    fn steady_state_updates_with_a_generator_reuse_capacity() {
        let (mut doc, sds, _, sphere) = generator_scene();
        let mut eval = EvaluatedScene::new();
        eval.update(&doc.scene);
        let first = result_of(&eval, sds).id();
        let capacity = |e: &EvaluatedScene| (e.generated.capacity(), e.inputs.capacity(), e.cage_stack.capacity());
        // One more update fills the scratch list the first build handed over.
        doc.scene.get_mut(sphere).unwrap().data.transform.position.z = 1.0;
        eval.update(&doc.scene);
        let before = capacity(&eval);
        for i in 0..50 {
            doc.scene.get_mut(sphere).unwrap().data.transform.position.x = f32::from(u8::try_from(i).unwrap());
            eval.update(&doc.scene);
        }
        assert_eq!(capacity(&eval), before);
        assert_eq!(result_of(&eval, sds).id(), first);
    }

    #[test]
    fn world_matrices_and_order_match_the_scene() {
        let doc = Document::with_demo_scene();
        let mut eval = EvaluatedScene::new();
        eval.update(&doc.scene);
        let mut expected = Vec::new();
        doc.scene.walk(&mut Vec::new(), |id, _, world, depth| {
            expected.push((id, depth, *world));
            true
        });
        let got: Vec<_> = eval.nodes().iter().map(|n| (n.id, n.depth, n.world)).collect();
        assert_eq!(got, expected);
        for node in eval.nodes() {
            assert!(node.world.abs_diff_eq(doc.scene.world_matrix(node.id), 1e-4));
        }
    }

    #[test]
    fn hidden_or_disabled_nodes_hide_their_subtree() {
        let mut doc = Document::with_demo_scene();
        let mut eval = EvaluatedScene::new();
        eval.update(&doc.scene);
        let all = eval.nodes().len();

        let group = id_of(&doc, "Group");
        doc.scene.get_mut(group).unwrap().data.visible_in_editor = false;
        eval.update(&doc.scene);
        assert_eq!(eval.nodes().len(), all - 3, "Group, Cylinder and Box");

        doc.scene.get_mut(group).unwrap().data.visible_in_editor = true;
        let light = id_of(&doc, "Light");
        doc.scene.get_mut(light).unwrap().data.enabled = false;
        eval.update(&doc.scene);
        assert_eq!(eval.nodes().len(), all - 1);
    }

    #[test]
    fn nulls_draw_nothing_and_spheres_pick_exactly() {
        let doc = Document::with_demo_scene();
        let mut eval = EvaluatedScene::new();
        eval.update(&doc.scene);
        let node = |name| *eval.nodes().iter().find(|n| n.id == id_of(&doc, name)).unwrap();
        let group = node("Group");
        assert_eq!(
            (group.drawable, group.pick, group.bounds),
            (None, PickShape::None, None)
        );
        assert_eq!(node("Sphere").pick, PickShape::Sphere { radius: 80.0 });
        assert_eq!(node("Cube").pick, PickShape::Bounds);
        assert!(node("Cube").drawable.is_some());
    }

    #[test]
    fn splines_are_curves_sampled_once_per_change() {
        let mut doc = Document::new("t");
        let circle = doc
            .scene
            .insert(Node::new("Circle", ObjectKindTag::Circle.default_kind()));
        let mut eval = EvaluatedScene::new();
        eval.update(&doc.scene);
        let node = eval.nodes()[0];
        let Some(Drawable {
            key: MeshKey::Curve(id),
            unlit: true,
            ..
        }) = node.drawable
        else {
            panic!("a curve drawable: {:?}", node.drawable)
        };
        assert_eq!(node.pick, PickShape::Curve(id));
        assert_eq!(node.kind, ObjectKindTag::Circle);
        let points = eval.curve(id).unwrap().polyline().points.len();
        assert!(points >= 72, "adaptive at 5°: {points}");

        // A move keeps the curve; a new radius samples it again.
        doc.scene.get_mut(circle).unwrap().data.transform.position.x = 50.0;
        eval.update(&doc.scene);
        assert_eq!(eval.nodes()[0].pick, PickShape::Curve(id), "the same curve");
        if let ObjectKind::SplinePrimitive(p) = &mut doc.scene.get_mut(circle).unwrap().data.kind {
            p.shape = grid4d_geom::spline::SplineShape::Circle {
                radius: 10.0,
                ellipse: None,
                ring: None,
            };
        }
        eval.update(&doc.scene);
        let PickShape::Curve(new) = eval.nodes()[0].pick else {
            panic!()
        };
        assert_ne!(new, id, "a changed spline is a new curve");
        assert!(eval.curve(id).is_none(), "the old one is gone");
        let (min, max) = eval.curve(new).unwrap().polyline().bounds().unwrap();
        assert!((max.x - 10.0).abs() < 0.01 && (min.x + 10.0).abs() < 0.01);
    }

    /// An Extrude with a Circle under it, and a Rectangle under the Circle.
    /// Returns (doc, extrude, circle, rectangle).
    fn extrude_scene() -> (Document, NodeId, NodeId, NodeId) {
        let mut doc = Document::new("extrude");
        let extrude = doc
            .scene
            .insert(Node::new("Extrude", ObjectKindTag::Extrude.default_kind()));
        let circle = doc
            .scene
            .insert_child(extrude, Node::new("Circle", ObjectKindTag::Circle.default_kind()))
            .unwrap();
        let mut rectangle = Node::new("Rectangle", ObjectKindTag::Rectangle.default_kind());
        rectangle.data.transform.position.x = 1000.0;
        let rectangle = doc.scene.insert_child(circle, rectangle).unwrap();
        (doc, extrude, circle, rectangle)
    }

    #[test]
    fn an_extrude_pushes_its_spline_into_a_solid_and_keeps_the_spline_drawn() {
        let (mut doc, extrude, circle, rectangle) = extrude_scene();
        let mut eval = EvaluatedScene::new();
        eval.update(&doc.scene);
        let result = result_of(&eval, extrude);
        let bounds = result.bounds().unwrap();
        assert!((bounds.max.x - 200.0).abs() < 1e-3 && (bounds.max.z - 20.0).abs() < 1e-3);
        assert!(bounds.max.x < 500.0, "only the first child without Hierarchical");
        assert_eq!(
            node(&eval, extrude).drawable.map(|d| d.key),
            Some(MeshKey::Polygon(result.id()))
        );
        for id in [circle, rectangle] {
            let shown = node(&eval, id);
            assert!(
                matches!(shown.drawable.map(|d| d.key), Some(MeshKey::Curve(_))),
                "splines under a generator stay drawn"
            );
            assert!(matches!(shown.pick, PickShape::Curve(_)));
        }
        assert_eq!(crate::generator_mesh(&doc.scene, extrude, 0.0).unwrap(), *result.mesh());

        // Moving the generator or selecting it changes nothing; a parameter does.
        doc.scene.get_mut(extrude).unwrap().data.transform.position.y = 70.0;
        eval.update(&doc.scene);
        assert_eq!(result_of(&eval, extrude).id(), result.id());
        let ObjectKind::Extrude { hierarchical, .. } = &mut doc.scene.get_mut(extrude).unwrap().data.kind else {
            unreachable!()
        };
        *hierarchical = true;
        eval.update(&doc.scene);
        let both = result_of(&eval, extrude);
        assert_ne!(both.id(), result.id());
        assert!(both.bounds().unwrap().max.x > 1000.0, "the rectangle too");
        assert!(both.mesh().face_count() > result.mesh().face_count());
        // A disabled Extrude makes nothing.
        doc.scene.get_mut(extrude).unwrap().data.enabled = false;
        eval.update(&doc.scene);
        assert_eq!(node(&eval, extrude).drawable, None);
    }

    #[test]
    fn an_extrude_of_a_spline_moved_under_it_is_built_in_its_space() {
        let (mut doc, extrude, circle, _) = extrude_scene();
        doc.scene.get_mut(circle).unwrap().data.transform.position.y = 300.0;
        let mut eval = EvaluatedScene::new();
        eval.update(&doc.scene);
        let bounds = result_of(&eval, extrude).bounds().unwrap();
        assert!((bounds.min.y - 100.0).abs() < 1e-3, "{bounds:?}");
        // Without a spline: nothing.
        let empty = doc
            .scene
            .insert(Node::new("Extrude", ObjectKindTag::Extrude.default_kind()));
        doc.scene
            .insert_child(empty, Node::new("Cube", ObjectKindTag::Cube.default_kind()))
            .unwrap();
        eval.update(&doc.scene);
        assert_eq!(node(&eval, empty).drawable, None);
    }

    #[test]
    fn a_lathe_turns_its_spline_around_its_y_axis() {
        let mut doc = Document::new("lathe");
        let lathe = doc
            .scene
            .insert(Node::new("Lathe", ObjectKindTag::Lathe.default_kind()));
        let mut circle = Node::new("Circle", ObjectKindTag::Circle.default_kind());
        let ObjectKind::SplinePrimitive(primitive) = &mut circle.data.kind else {
            unreachable!()
        };
        primitive.shape = grid4d_geom::spline::SplineShape::Circle {
            radius: 50.0,
            ellipse: None,
            ring: None,
        };
        circle.data.transform.position.x = 200.0;
        let circle = doc.scene.insert_child(lathe, circle).unwrap();
        let mut eval = EvaluatedScene::new();
        eval.update(&doc.scene);
        let torus = result_of(&eval, lathe);
        let bounds = torus.bounds().unwrap();
        assert!(
            (bounds.max.x - 250.0).abs() < 1.0 && (bounds.min.z + 250.0).abs() < 1.0,
            "{bounds:?}"
        );
        assert!((bounds.max.y - 50.0).abs() < 1e-3);
        assert!(
            matches!(node(&eval, circle).pick, PickShape::Curve(_)),
            "the profile stays"
        );
        assert_eq!(crate::generator_mesh(&doc.scene, lathe, 0.0).unwrap(), *torus.mesh());

        let ObjectKind::Lathe(options) = &mut doc.scene.get_mut(lathe).unwrap().data.kind else {
            unreachable!()
        };
        options.movement = 100.0;
        eval.update(&doc.scene);
        let raised = result_of(&eval, lathe);
        assert_ne!(raised.id(), torus.id());
        assert!((raised.bounds().unwrap().max.y - 150.0).abs() < 1e-3);
    }

    #[test]
    fn a_sweep_moves_its_profile_along_its_path() {
        let mut doc = Document::new("sweep");
        let sweep = doc
            .scene
            .insert(Node::new("Sweep", ObjectKindTag::Sweep.default_kind()));
        let mut profile = Node::new("Circle", ObjectKindTag::Circle.default_kind());
        let ObjectKind::SplinePrimitive(primitive) = &mut profile.data.kind else {
            unreachable!()
        };
        primitive.shape = grid4d_geom::spline::SplineShape::Circle {
            radius: 10.0,
            ellipse: None,
            ring: None,
        };
        let profile = doc.scene.insert_child(sweep, profile).unwrap();
        let mut eval = EvaluatedScene::new();
        eval.update(&doc.scene);
        assert_eq!(node(&eval, sweep).drawable, None, "no path yet");

        let path = doc
            .scene
            .insert_child(sweep, Node::new("Helix", ObjectKindTag::Helix.default_kind()))
            .unwrap();
        eval.update(&doc.scene);
        let tube = result_of(&eval, sweep);
        let bounds = tube.bounds().unwrap();
        // The default helix: radius 200, 200 high along Z; the tube 10 thick.
        assert!((bounds.max.x - 210.0).abs() < 2.0, "{bounds:?}");
        assert!(bounds.min.z < 0.0 && bounds.max.z > 200.0, "{bounds:?}");
        for id in [profile, path] {
            assert!(matches!(node(&eval, id).pick, PickShape::Curve(_)), "inputs stay drawn");
        }
        assert_eq!(crate::generator_mesh(&doc.scene, sweep, 0.0).unwrap(), *tube.mesh());

        // The profile is read in its own space; the path in the generator's.
        doc.scene.get_mut(profile).unwrap().data.transform.position.x = 500.0;
        eval.update(&doc.scene);
        assert_eq!(
            result_of(&eval, sweep).mesh(),
            tube.mesh(),
            "moving the profile changes nothing"
        );
        doc.scene.get_mut(path).unwrap().data.transform.position.y = 300.0;
        eval.update(&doc.scene);
        let moved = result_of(&eval, sweep).bounds().unwrap();
        assert!((moved.min.y - bounds.min.y - 300.0).abs() < 1e-2);
    }

    #[test]
    fn a_loft_skins_its_child_splines_in_order() {
        let mut doc = Document::new("loft");
        let loft = doc.scene.insert(Node::new("Loft", ObjectKindTag::Loft.default_kind()));
        let mut sections = Vec::new();
        for (radius, z) in [(200.0, 0.0), (100.0, 300.0)] {
            let mut circle = Node::new("Circle", ObjectKindTag::Circle.default_kind());
            let ObjectKind::SplinePrimitive(primitive) = &mut circle.data.kind else {
                unreachable!()
            };
            primitive.shape = grid4d_geom::spline::SplineShape::Circle {
                radius,
                ellipse: None,
                ring: None,
            };
            circle.data.transform.position.z = z;
            sections.push(doc.scene.insert_child(loft, circle).unwrap());
        }
        // Not a spline: ignored.
        doc.scene
            .insert_child(loft, Node::new("Cube", ObjectKindTag::Cube.default_kind()))
            .unwrap();
        let mut eval = EvaluatedScene::new();
        eval.update(&doc.scene);
        let skin = result_of(&eval, loft);
        let bounds = skin.bounds().unwrap();
        assert!((bounds.min.z, bounds.max.z) == (0.0, 300.0), "{bounds:?}");
        assert!((bounds.max.x - 200.0).abs() < 1.0);
        for id in &sections {
            assert!(
                matches!(node(&eval, *id).pick, PickShape::Curve(_)),
                "sections stay drawn"
            );
        }
        assert_eq!(crate::generator_mesh(&doc.scene, loft, 0.0).unwrap(), *skin.mesh());
        // Moving a section reshapes the skin.
        doc.scene.get_mut(sections[1]).unwrap().data.transform.position.z = 500.0;
        eval.update(&doc.scene);
        assert!((result_of(&eval, loft).bounds().unwrap().max.z - 500.0).abs() < 1e-3);
    }

    #[test]
    fn only_a_subdivision_surface_hides_its_first_child() {
        let mut doc = Document::new("extrude");
        let extrude = doc
            .scene
            .insert(Node::new("Extrude", ObjectKindTag::Extrude.default_kind()));
        let cube = doc
            .scene
            .insert_child(extrude, Node::new("Cube", ObjectKindTag::Cube.default_kind()))
            .unwrap();
        let mut eval = EvaluatedScene::new();
        eval.update(&doc.scene);
        assert!(node(&eval, cube).drawable.is_some(), "not an input: drawn as it is");
        assert_eq!(node(&eval, extrude).drawable, None, "nothing to extrude");
        assert_eq!(
            crate::generator_color(&doc.scene, extrude),
            Some(doc.scene.get(extrude).unwrap().data.display_color)
        );
    }

    #[test]
    fn generators_follow_animated_inputs() {
        use grid4d_scene::{Axis, Curve, Interpolation, Key, Param, Track};
        let mut doc = Document::new("loft");
        let loft = doc.scene.insert(Node::new("Loft", ObjectKindTag::Loft.default_kind()));
        doc.scene
            .insert_child(loft, Node::new("Circle", ObjectKindTag::Circle.default_kind()))
            .unwrap();
        let mut top = Node::new("Circle", ObjectKindTag::Circle.default_kind());
        top.data.tracks = vec![Track {
            param: Param::Position(Axis::Z),
            curve: Curve::from_keys([0.0, 10.0].into_iter().zip([100.0, 500.0]).map(|(f, v)| Key {
                interpolation: Interpolation::Linear,
                ..Key::new(f, v)
            })),
        }];
        doc.scene.insert_child(loft, top).unwrap();
        let mut eval = EvaluatedScene::new();
        let height = |eval: &EvaluatedScene| result_of(eval, loft).bounds().unwrap().max.z;
        eval.update(&doc.scene);
        assert!((height(&eval) - 100.0).abs() < 1e-3);
        eval.set_frame(5.0);
        eval.update(&doc.scene);
        assert!((height(&eval) - 300.0).abs() < 1e-3, "{}", height(&eval));
        assert_eq!(
            crate::generator_mesh(&doc.scene, loft, 10.0)
                .unwrap()
                .bounds()
                .unwrap()
                .1
                .z,
            500.0,
            "Make Editable bakes the frame it is given"
        );
    }

    #[test]
    fn text_is_drawn_framed_and_extruded_with_its_holes() {
        let mut doc = Document::new("text");
        let text = doc.scene.insert(Node::new("Text", ObjectKindTag::Text.default_kind()));
        let mut eval = EvaluatedScene::new();
        eval.update(&doc.scene);
        let shown = node(&eval, text);
        let Some(PickShape::Curve(curve)) = Some(shown.pick) else {
            unreachable!()
        };
        assert!(matches!(shown.drawable.map(|d| d.key), Some(MeshKey::Curve(id)) if id == curve));
        let bounds = shown.bounds.expect("framed by its curve");
        assert!(bounds.max.x > 200.0 && bounds.max.y > 100.0, "{bounds:?}");
        // Unchanged text: the same curve; another text: a new one.
        eval.update(&doc.scene);
        doc.scene.get_mut(text).unwrap().data.transform.position.x = 5.0;
        eval.update(&doc.scene);
        assert_eq!(
            node(&eval, text).pick,
            PickShape::Curve(curve),
            "moving it keeps the curve"
        );
        let ObjectKind::Text(t) = &mut doc.scene.get_mut(text).unwrap().data.kind else {
            unreachable!()
        };
        t.text = "o".into();
        eval.update(&doc.scene);
        assert_ne!(node(&eval, text).pick, PickShape::Curve(curve));

        // Extruded: "o" is a ring, its hole cut out of both caps.
        let extrude = doc
            .scene
            .insert(Node::new("Extrude", ObjectKindTag::Extrude.default_kind()));
        doc.scene.reparent(text, Some(extrude), true).unwrap();
        eval.update(&doc.scene);
        let ring = result_of(&eval, extrude);
        let topology = grid4d_geom::Topology::build(ring.mesh());
        assert!(topology.is_closed(), "a closed solid");
    }

    #[test]
    fn animated_parameters_change_shapes_and_generators_with_the_frame() {
        use grid4d_scene::{Interpolation, Key, ObjectParam, Param, Track};
        let linear = |keys: [(f64, f32); 2]| {
            grid4d_scene::Curve::from_keys(keys.into_iter().map(|(f, v)| Key {
                interpolation: Interpolation::Linear,
                ..Key::new(f, v)
            }))
        };
        let mut doc = Document::new("params");
        let mut sphere = Node::new("Sphere", ObjectKindTag::Sphere.default_kind());
        sphere.data.tracks.push(Track {
            param: Param::Object(ObjectParam::Radius),
            curve: linear([(0.0, 100.0), (10.0, 200.0)]),
        });
        let sphere = doc.scene.insert(sphere);
        let extrude = doc
            .scene
            .insert(Node::new("Extrude", ObjectKindTag::Extrude.default_kind()));
        doc.scene.get_mut(extrude).unwrap().data.tracks.push(Track {
            param: Param::Object(ObjectParam::Offset),
            curve: linear([(0.0, 20.0), (10.0, 120.0)]),
        });
        doc.scene
            .insert_child(extrude, Node::new("Circle", ObjectKindTag::Circle.default_kind()))
            .unwrap();
        let mut eval = EvaluatedScene::new();
        eval.set_frame(5.0);
        eval.update(&doc.scene);
        assert_eq!(node(&eval, sphere).drawable.unwrap().scale, Vec3::splat(150.0));
        assert!((result_of(&eval, extrude).bounds().unwrap().max.z - 70.0).abs() < 1e-3);
        eval.set_frame(10.0);
        assert!(eval.update(&doc.scene), "a new frame re-evaluates animated parameters");
        assert_eq!(node(&eval, sphere).drawable.unwrap().scale, Vec3::splat(200.0));
        assert!((result_of(&eval, extrude).bounds().unwrap().max.z - 120.0).abs() < 1e-3);
    }

    fn bend_node(strength_degrees: f32) -> Node {
        let mut node = Node::new("Bend", ObjectKindTag::Bend.default_kind());
        let ObjectKind::Bend(bend) = &mut node.data.kind else {
            unreachable!()
        };
        bend.size = Vec3::new(100.0, 200.0, 100.0);
        bend.strength = strength_degrees.to_radians();
        node
    }

    fn tall_cube() -> Node {
        Node::new(
            "Cube",
            ObjectKind::Cube {
                size: Vec3::new(20.0, 200.0, 20.0),
                segments: [1, 20, 1],
            },
        )
    }

    #[test]
    fn a_bend_reshapes_its_parent_and_the_parents_subtree() {
        let mut doc = Document::new("bend");
        let group = doc.scene.insert(Node::new("Group", ObjectKind::Null));
        let a = doc.scene.insert_child(group, tall_cube()).unwrap();
        let b = doc.scene.insert_child(group, tall_cube()).unwrap();
        let bend = doc.scene.insert_child(group, bend_node(90.0)).unwrap();
        let outside = doc.scene.insert(tall_cube());
        let mut eval = EvaluatedScene::new();
        eval.update(&doc.scene);
        for id in [a, b] {
            let shown = node(&eval, id);
            assert!(
                matches!(shown.drawable.unwrap().key, MeshKey::Polygon(_)),
                "drawn from its deformed mesh"
            );
            assert!(
                shown.bounds.unwrap().max.x > 50.0,
                "bent over towards +X: {:?}",
                shown.bounds
            );
        }
        assert!(
            matches!(node(&eval, outside).drawable.unwrap().key, MeshKey::Cube { .. }),
            "out of reach"
        );
        let box_node = node(&eval, bend);
        assert!(
            matches!(box_node.pick, PickShape::Curve(_)),
            "the box is picked like a spline"
        );
        assert_eq!(box_node.kind, ObjectKindTag::Bend);
        assert_eq!(
            doc.scene.get(a).unwrap().data.kind,
            tall_cube().data.kind,
            "the object's own data is untouched"
        );

        // Nothing changed: the same mesh; moving the deformer: a new one.
        let mesh_of = |eval: &EvaluatedScene| match node(eval, a).drawable.unwrap().key {
            MeshKey::Polygon(id) => id,
            other => panic!("{other:?}"),
        };
        let first = mesh_of(&eval);
        doc.scene.get_mut(outside).unwrap().data.transform.position.x = 900.0;
        eval.update(&doc.scene);
        assert_eq!(mesh_of(&eval), first, "unrelated edits rebuild nothing");
        doc.scene.get_mut(bend).unwrap().data.transform.position.y = 30.0;
        eval.update(&doc.scene);
        assert_ne!(mesh_of(&eval), first);

        // Switched off: no deformation.
        doc.scene.get_mut(bend).unwrap().data.enabled = false;
        eval.update(&doc.scene);
        assert!(matches!(node(&eval, a).drawable.unwrap().key, MeshKey::Cube { .. }));
    }

    #[test]
    fn deformers_2_keep_their_input_at_zero_strength_and_follow_their_links() {
        use grid4d_geom::deformers as d;
        use std::sync::Arc;
        let mut doc = Document::new("deformers 2");
        let plane_kind = ObjectKind::Plane {
            width: 200.0,
            depth: 200.0,
            width_segments: 10,
            depth_segments: 10,
        };
        let input = crate::editable_mesh(&plane_kind).unwrap();
        let plane = doc.scene.insert(Node::new("Plane", plane_kind));
        let ball = doc.scene.insert(Node::new(
            "Ball",
            ObjectKind::Sphere {
                radius: 100.0,
                segments: 48,
            },
        ));
        let texture = doc
            .scene
            .textures_mut()
            .insert(grid4d_scene::Texture::linked(std::path::PathBuf::from("bumps.png")));
        let mut eval = EvaluatedScene::new();
        let points = |eval: &EvaluatedScene| eval.deformed(plane).map(|m| m.mesh().points().to_vec());
        let same = |a: &[Vec3], b: &[Vec3]| a.len() == b.len() && a.iter().zip(b).all(|(p, q)| p.distance(*q) < 1e-4);

        // Strength 0: every new deformer leaves the input as it is.
        let zero = [
            ObjectKind::Wrap(d::Wrap {
                strength: 0.0,
                ..d::Wrap::default()
            }),
            ObjectKind::Displace {
                displace: d::Displace {
                    strength: 0.0,
                    ..d::Displace::default()
                },
                texture: None,
            },
            ObjectKind::ProjectToSurface {
                project: d::ProjectToSurface {
                    strength: 0.0,
                    ..d::ProjectToSurface::default()
                },
                target: Some(ball),
            },
            ObjectKind::Smooth(d::Smooth {
                strength: 0.0,
                keep_borders: false,
                ..d::Smooth::default()
            }),
            ObjectKind::Explode(d::Explode::default()),
            ObjectKind::FollowSpline {
                follow: d::FollowSpline::default(),
                spline: None,
            },
        ];
        for kind in zero {
            let label = kind.label();
            let deformer = doc.scene.insert_child(plane, Node::new(label, kind)).unwrap();
            eval.update(&doc.scene);
            assert!(same(&points(&eval).unwrap(), input.points()), "{label}");
            doc.scene.remove(deformer);
        }

        // Displace by a picture: nothing until the picture is handed in.
        let displace = doc
            .scene
            .insert_child(
                plane,
                Node::new(
                    "Displace",
                    ObjectKind::Displace {
                        displace: d::Displace {
                            source: d::DisplaceSource::Texture,
                            height: 20.0,
                            ..d::Displace::default()
                        },
                        texture: Some(texture),
                    },
                ),
            )
            .unwrap();
        eval.update(&doc.scene);
        assert!(same(&points(&eval).unwrap(), input.points()), "no picture yet");
        let mut pictures = crate::Pictures::default();
        pictures.insert(
            texture,
            Arc::new(d::GreyPicture {
                width: 1,
                height: 1,
                values: Arc::from(vec![1.0f32]),
                colours: Arc::from([]),
            }),
        );
        eval.set_pictures(&pictures);
        assert!(eval.update(&doc.scene), "a new picture means a new evaluation");
        let raised = points(&eval).unwrap();
        assert!(
            raised
                .iter()
                .zip(input.points())
                .all(|(p, q)| (p.y - q.y - 10.0).abs() < 1e-4)
        );
        // Idle: nothing is evaluated again; an unrelated edit keeps the mesh.
        let id = eval.deformed(plane).unwrap().id();
        assert!(!eval.update(&doc.scene));
        doc.scene.get_mut(ball).unwrap().data.name = "Globe".to_owned();
        eval.update(&doc.scene);
        assert_eq!(eval.deformed(plane).unwrap().id(), id, "not rebuilt");
        doc.scene.remove(displace);

        // Project to Surface onto the ball (a primitive, made when applied).
        doc.scene
            .insert_child(
                plane,
                Node::new(
                    "Project",
                    ObjectKind::ProjectToSurface {
                        project: d::ProjectToSurface::default(),
                        target: Some(ball),
                    },
                ),
            )
            .unwrap();
        eval.update(&doc.scene);
        for p in points(&eval).unwrap() {
            assert!((p.length() - 100.0).abs() < 1.0, "{p} on the ball's facets");
        }
    }

    #[test]
    fn follow_spline_lays_an_object_along_its_linked_path() {
        use grid4d_geom::deformers as d;
        use grid4d_geom::spline::{Spline, SplineType};
        let mut doc = Document::new("follow");
        let cube_kind = ObjectKind::Cube {
            size: Vec3::splat(100.0),
            segments: [1, 4, 1],
        };
        let cube = doc.scene.insert(Node::new("Cube", cube_kind));
        let line = Spline::new(SplineType::Linear, vec![Vec3::ZERO, Vec3::new(0.0, 0.0, 300.0)], false);
        let mut path = Node::new(
            "Path",
            ObjectKind::Spline {
                spline: SplineHandle::new(line),
                interpolation: grid4d_geom::spline::Interpolation::default(),
                components: Components::default(),
            },
        );
        // The path elsewhere: it is read where it stands.
        path.data.transform.position = Vec3::new(500.0, 0.0, 0.0);
        let path = doc.scene.insert(path);
        doc.scene
            .insert_child(
                cube,
                Node::new(
                    "Follow",
                    ObjectKind::FollowSpline {
                        follow: d::FollowSpline::default(),
                        spline: Some(path),
                    },
                ),
            )
            .unwrap();
        let mut eval = EvaluatedScene::new();
        eval.update(&doc.scene);
        let mesh = eval.deformed(cube).unwrap().mesh().clone();
        let (min, max) = mesh.bounds().unwrap();
        // The cube's Y now runs along the path: Z from 0 to 100, around X = 500.
        assert!(min.z.abs() < 1e-3 && (max.z - 100.0).abs() < 1e-3, "{min} {max}");
        assert!((min.x - 450.0).abs() < 1e-3 && (max.x - 550.0).abs() < 1e-3);
    }

    /// The test plugins, installed once for this test binary.
    fn plugins() {
        static ONCE: std::sync::Once = std::sync::Once::new();
        ONCE.call_once(|| {
            let mut registry = grid4d_plugin::Registry::default();
            registry.add_generator(grid4d_plugin_gear::Gear);
            registry.add_deformer(grid4d_plugin_wave::Wave);
            grid4d_plugin::install(registry);
        });
    }

    /// Every corner has a finite UV in 0 – 1 and no face shows the picture
    /// mirrored.
    fn assert_good_uvs(name: &str, mesh: &grid4d_geom::PolyMesh) {
        assert!(mesh.face_count() > 0, "{name}: empty");
        let uvs = mesh.uvs().unwrap_or_else(|| panic!("{name}: no UVs"));
        assert_eq!(uvs.len(), mesh.corner_count(), "{name}");
        for uv in uvs {
            assert!(uv.is_finite(), "{name}: {uv}");
            assert!(
                uv.cmpge(Vec2::splat(-1e-5)).all() && uv.cmple(Vec2::splat(1.0 + 1e-5)).all(),
                "{name}: {uv}"
            );
        }
        assert_eq!(grid4d_geom::uv::flipped_faces(mesh), 0, "{name}: mirrored faces");
    }

    #[test]
    fn every_kind_that_makes_a_surface_makes_uvs() {
        use grid4d_scene::ObjectKindTag as K;
        plugins();
        let at = |tag: K, position: Vec3| {
            let mut node = Node::new(tag.label(), tag.default_kind());
            node.data.transform.position = position;
            node
        };
        for tag in K::ALL {
            let kind = tag.default_kind();
            match tag {
                K::Cube | K::Sphere | K::Cylinder | K::Plane | K::Cone | K::Torus | K::Disc | K::Capsule => {
                    assert_good_uvs(tag.label(), &crate::editable_mesh(&kind).unwrap());
                }
                K::SubdivisionSurface
                | K::Extrude
                | K::Lathe
                | K::Sweep
                | K::Loft
                | K::Boolean
                | K::Symmetry
                | K::Join
                | K::Reduce => {
                    let mut doc = Document::new("uvs");
                    let id = doc.scene.insert(Node::new(tag.label(), kind));
                    let children = match tag {
                        K::SubdivisionSurface => vec![at(K::Cube, Vec3::ZERO)],
                        K::Extrude => vec![at(K::Rectangle, Vec3::ZERO)],
                        K::Lathe => vec![at(K::Rectangle, Vec3::new(300.0, 0.0, 0.0))],
                        K::Sweep => vec![at(K::Circle, Vec3::ZERO), at(K::Helix, Vec3::ZERO)],
                        K::Boolean => vec![at(K::Cube, Vec3::ZERO), at(K::Sphere, Vec3::new(80.0, 60.0, 40.0))],
                        K::Symmetry => vec![at(K::Cube, Vec3::new(150.0, 0.0, 0.0))],
                        K::Join => vec![at(K::Cube, Vec3::ZERO), at(K::Sphere, Vec3::new(300.0, 0.0, 0.0))],
                        K::Reduce => vec![at(K::Sphere, Vec3::ZERO)],
                        _ => vec![at(K::Circle, Vec3::ZERO), at(K::Circle, Vec3::new(0.0, 0.0, 300.0))],
                    };
                    for child in children {
                        doc.scene.insert_child(id, child).unwrap();
                    }
                    let mesh = crate::generator_mesh(&doc.scene, id, 0.0).unwrap();
                    assert_good_uvs(tag.label(), &mesh);
                }
                // No surface of their own: groups, cameras, lights, curves,
                // deformers and effectors; a polygon object keeps the UVs it
                // has; a Cloner's clones are its children's meshes, an
                // Instance's its reference's.
                K::Null
                | K::Joint
                | K::Instance
                | K::SplineBoolean
                | K::Camera
                | K::Light
                | K::Sky
                | K::Environment
                | K::Polygon
                | K::Cloner
                | K::Matrix
                | K::TextClones
                | K::Fracture
                | K::Trails
                | K::PlainEffector
                | K::RandomEffector
                | K::PictureEffector
                | K::FormulaEffector
                | K::StepEffector
                | K::TimeEffector
                | K::LookAtEffector
                | K::SpacingEffector
                | K::VolumeEffector
                | K::AlongSplineEffector
                | K::CopyFromEffector
                | K::DelayEffector
                | K::LinearField
                | K::SphereField
                | K::BoxField
                | K::CylinderField
                | K::ConeField
                | K::TorusField
                | K::RadialField
                | K::RandomField
                | K::NoiseField
                | K::FormulaField
                | K::PictureField
                | K::Bend
                | K::Twist
                | K::Taper
                | K::Bulge
                | K::Wrap
                | K::FollowSpline
                | K::Displace
                | K::ProjectToSurface
                | K::Smooth
                | K::Explode
                | K::PointOffsets
                | K::Skin
                | K::Ffd
                | K::Circle
                | K::Rectangle
                | K::Arc
                | K::NSide
                | K::Star
                | K::Helix
                | K::Flower
                | K::Text
                | K::Spline
                | K::Plugin => {}
            }
        }
        // A plugin's mesh without UVs gets a box projection.
        let gear = grid4d_plugin::registry().generator("grid4d.gear").unwrap();
        let kind = ObjectKind::Plugin(grid4d_plugin::Registry::new_object(gear));
        assert_good_uvs("Gear", &crate::editable_mesh(&kind).unwrap());

        // A cage of parts with and without UVs: the result has them all.
        let mut doc = Document::new("mixed");
        let sds = doc.scene.insert(Node::new("SDS", K::SubdivisionSurface.default_kind()));
        let group = doc
            .scene
            .insert_child(sds, Node::new("Group", ObjectKind::Null))
            .unwrap();
        let mut bare = crate::editable_mesh(&K::Cube.default_kind()).unwrap();
        bare.set_uvs(None).unwrap();
        doc.scene
            .insert_child(group, Node::new("Bare", ObjectKind::polygon(MeshHandle::new(bare))))
            .unwrap();
        doc.scene
            .insert_child(group, at(K::Sphere, Vec3::new(400.0, 0.0, 0.0)))
            .unwrap();
        let unmirrored = crate::generator_mesh(&doc.scene, sds, 0.0).unwrap();
        assert_good_uvs("mixed cage", &unmirrored);

        // A mirrored part shows its picture mirrored, as a mirror would.
        let mut mirrored = at(K::Sphere, Vec3::new(-400.0, 0.0, 0.0));
        mirrored.data.transform.scale = Vec3::new(-1.0, 1.0, 1.0);
        doc.scene.insert_child(group, mirrored).unwrap();
        let mesh = crate::generator_mesh(&doc.scene, sds, 0.0).unwrap();
        let added = mesh.face_count() - unmirrored.face_count();
        assert_eq!(
            grid4d_geom::uv::flipped_faces(&mesh),
            added,
            "the mirrored sphere's faces"
        );
    }

    #[test]
    fn plugin_objects_draw_their_plugins_mesh_cached_by_values() {
        use grid4d_scene::{PluginObject, PluginValue};
        plugins();
        let gear = grid4d_plugin::registry().generator("grid4d.gear").unwrap();
        let mut doc = Document::new("plugins");
        let id = doc.scene.insert(Node::new(
            "Gear",
            ObjectKind::Plugin(grid4d_plugin::Registry::new_object(gear)),
        ));
        let missing = doc.scene.insert(Node::new(
            "Missing",
            ObjectKind::Plugin(PluginObject::new("nobody.nothing")),
        ));
        let child = doc.scene.insert_child(missing, tall_cube()).unwrap();
        let mut eval = EvaluatedScene::new();
        eval.update(&doc.scene);
        let shown = node(&eval, id);
        let Some(Drawable {
            key: MeshKey::Polygon(first),
            ..
        }) = shown.drawable
        else {
            panic!("drawn as a polygon object")
        };
        assert_eq!(shown.pick, PickShape::Mesh(first));
        assert!((shown.bounds.unwrap().max.x - 100.0).abs() < 1.0);

        // Another edit elsewhere keeps the mesh; a value change builds a new one.
        doc.scene.get_mut(child).unwrap().data.name = "Box".to_owned();
        eval.update(&doc.scene);
        assert_eq!(node(&eval, id).pick, PickShape::Mesh(first), "cached");
        let ObjectKind::Plugin(object) = &mut doc.scene.get_mut(id).unwrap().data.kind else {
            unreachable!()
        };
        object.set("Radius", PluginValue::Float(200.0));
        eval.update(&doc.scene);
        assert_ne!(node(&eval, id).pick, PickShape::Mesh(first));
        // The tips sit a little off the X axis: within 1 %.
        assert!((node(&eval, id).bounds.unwrap().max.x - 200.0).abs() < 2.0);
        assert!(crate::editable_mesh(&doc.scene.get(id).unwrap().data.kind).is_some());

        // A missing plugin: a group, its children shown as they are.
        assert!(node(&eval, missing).drawable.is_none());
        assert_eq!(node(&eval, missing).pick, PickShape::None);
        assert!(node(&eval, child).drawable.is_some());
    }

    #[test]
    fn a_wave_plugin_ripples_its_parent_and_follows_its_keys() {
        use grid4d_scene::{Interpolation, Key, ObjectParam, Param, PluginValue, Track};
        plugins();
        let wave = grid4d_plugin::registry().deformer("grid4d.wave").unwrap();
        let mut doc = Document::new("wave");
        let plane = doc.scene.insert(Node::new(
            "Plane",
            ObjectKind::Plane {
                width: 200.0,
                depth: 200.0,
                width_segments: 40,
                depth_segments: 1,
            },
        ));
        let mut object = grid4d_plugin::Registry::new_object(wave);
        object.set("Amplitude", PluginValue::Float(10.0));
        let phase = object.values.iter().position(|(n, _)| n == "Phase").unwrap();
        let mut node_data = Node::new("Wave", ObjectKind::Plugin(object));
        // Phase keyed from 0 to a quarter turn over ten frames.
        node_data.data.tracks.push(Track {
            param: Param::Object(ObjectParam::Plugin(u8::try_from(phase).unwrap())),
            curve: grid4d_scene::Curve::from_keys([(0.0, 0.0), (10.0, std::f32::consts::FRAC_PI_2)].into_iter().map(
                |(f, v)| Key {
                    interpolation: Interpolation::Linear,
                    ..Key::new(f, v)
                },
            )),
        });
        let deformer = doc.scene.insert_child(plane, node_data).unwrap();
        let mut eval = EvaluatedScene::new();
        eval.update(&doc.scene);

        // At frame 0 the centre stays put and points a quarter wavelength along rise.
        let height_at = |eval: &EvaluatedScene, x: f32| {
            let mesh = eval.deformed(plane).unwrap().mesh().clone();
            mesh.points()
                .iter()
                .find(|p| (p.x - x).abs() < 1e-3)
                .map(|p| p.y)
                .unwrap()
        };
        assert!(height_at(&eval, 0.0).abs() < 1e-3);
        assert!((height_at(&eval, 25.0) - 10.0).abs() < 1e-3);
        let box_node = node(&eval, deformer);
        assert!(
            matches!(box_node.pick, PickShape::Curve(_)),
            "its box, picked like a spline"
        );
        assert!(box_node.drawable.is_some_and(|d| d.unlit));
        assert!(crate::is_deformer(&doc.scene.get(deformer).unwrap().data.kind));

        // Frame 10: the wave has travelled a quarter wavelength.
        eval.set_frame(10.0);
        eval.update(&doc.scene);
        assert!((height_at(&eval, 0.0) - 10.0).abs() < 1e-3, "keys move it");

        // Switched off: the plane is a plane again.
        doc.scene.get_mut(deformer).unwrap().data.enabled = false;
        eval.update(&doc.scene);
        assert!(eval.deformed(plane).is_none());
        assert!(matches!(
            node(&eval, plane).drawable.unwrap().key,
            MeshKey::Plane { .. }
        ));
    }

    #[test]
    fn layers_hide_solo_lock_and_switch_off_animation_generators_and_deformers() {
        use grid4d_scene::{Axis, Curve, Key, Layer, Param, Track};
        let mut doc = Document::with_demo_scene();
        let (cube, sphere, group, box_, light) = (
            id_of(&doc, "Cube"),
            id_of(&doc, "Sphere"),
            id_of(&doc, "Group"),
            id_of(&doc, "Box"),
            id_of(&doc, "Light"),
        );
        let layer = |doc: &mut Document, name: &str, objects: &[NodeId]| {
            let id = doc.scene.layers_mut().insert(Layer::new(name, [1.0; 3]));
            for &object in objects {
                doc.scene.get_mut(object).unwrap().data.layer = Some(id);
            }
            id
        };
        let set = layer(&mut doc, "Set", &[group]);
        let lights = layer(&mut doc, "Lights", &[light]);
        let props = layer(&mut doc, "Props", &[cube, sphere]);
        let shown = |doc: &Document, purpose: Purpose| {
            let mut eval = if purpose == Purpose::Render {
                EvaluatedScene::for_render()
            } else {
                EvaluatedScene::new()
            };
            eval.update(&doc.scene);
            eval.nodes()
                .iter()
                .map(|n| n.id)
                .collect::<std::collections::HashSet<_>>()
        };
        assert_eq!(shown(&doc, Purpose::Editor).len(), doc.scene.len(), "every switch on");

        doc.scene.layers_mut().get_mut(set).unwrap().switches.view = false;
        doc.scene.layers_mut().get_mut(lights).unwrap().switches.render = false;
        let (editor, render) = (shown(&doc, Purpose::Editor), shown(&doc, Purpose::Render));
        assert!(
            !editor.contains(&group) && !editor.contains(&box_),
            "the group's children follow it"
        );
        assert!(render.contains(&box_) && editor.contains(&light) && !render.contains(&light));
        // A child with a layer of its own is on that one.
        doc.scene.get_mut(box_).unwrap().data.layer = Some(props);
        doc.scene.layers_mut().get_mut(set).unwrap().switches.view = true;
        doc.scene.layers_mut().get_mut(props).unwrap().switches.solo = true;
        let editor = shown(&doc, Purpose::Editor);
        assert!(editor.contains(&cube) && editor.contains(&sphere));
        assert!(
            !editor.contains(&light) && !editor.contains(&group),
            "only soloed layers show"
        );
        assert!(!editor.contains(&box_), "inside a group that is not shown");
        doc.scene.layers_mut().get_mut(props).unwrap().switches.solo = false;

        // Locked: not pickable.
        let mut eval = EvaluatedScene::new();
        eval.update(&doc.scene);
        assert_ne!(node(&eval, cube).pick, PickShape::None);
        doc.scene.layers_mut().get_mut(props).unwrap().switches.locked = true;
        eval.update(&doc.scene);
        assert_eq!(node(&eval, cube).pick, PickShape::None);
        assert!(node(&eval, cube).drawable.is_some(), "still drawn");

        // Animation off: shown where the document has it.
        doc.scene.get_mut(cube).unwrap().data.tracks.push(Track {
            param: Param::Position(Axis::X),
            curve: Curve::from_keys([Key::new(0.0, 0.0), Key::new(10.0, 500.0)]),
        });
        eval.set_frame(10.0);
        eval.update(&doc.scene);
        assert_eq!(node(&eval, cube).world.w_axis.x, 500.0);
        doc.scene.layers_mut().get_mut(props).unwrap().switches.animation = false;
        eval.update(&doc.scene);
        let base = doc.scene.get(cube).unwrap().data.transform.position.x;
        assert_eq!(node(&eval, cube).world.w_axis.x, base);
        assert_eq!(doc.scene.world_matrix_at(cube, 10.0).w_axis.x, base);
    }

    #[test]
    fn a_layer_switches_off_its_generators_and_deformers() {
        let mut doc = Document::new("sds");
        let sds = doc.scene.insert(Node::new(
            "Subdivision Surface",
            ObjectKindTag::SubdivisionSurface.default_kind(),
        ));
        let cage = doc.scene.insert_child(sds, tall_cube()).unwrap();
        let bend = doc.scene.insert_child(cage, bend_node(90.0)).unwrap();
        let layer = doc
            .scene
            .layers_mut()
            .insert(grid4d_scene::Layer::new("Proxies", [1.0; 3]));
        let mut eval = EvaluatedScene::new();
        eval.update(&doc.scene);
        let bent = result_of(&eval, sds).bounds().unwrap();
        assert!(node(&eval, cage).drawable.is_none(), "the generator shows the cage");

        doc.scene.get_mut(bend).unwrap().data.layer = Some(layer);
        doc.scene.layers_mut().get_mut(layer).unwrap().switches.deformers = false;
        eval.update(&doc.scene);
        let straight = result_of(&eval, sds).bounds().unwrap();
        assert!(bent.max.x > straight.max.x + 30.0, "the bend did nothing");

        doc.scene.get_mut(sds).unwrap().data.layer = Some(layer);
        doc.scene.get_mut(bend).unwrap().data.layer = None;
        doc.scene.layers_mut().get_mut(layer).unwrap().switches.generators = false;
        eval.update(&doc.scene);
        assert!(node(&eval, sds).drawable.is_none(), "a group now");
        assert!(node(&eval, cage).drawable.is_some(), "the cage shows as it is");
    }

    #[test]
    fn deformers_in_a_cage_shape_the_cage_and_beside_it_the_result() {
        let mut doc = Document::new("sds");
        let sds = doc.scene.insert(Node::new(
            "Subdivision Surface",
            ObjectKindTag::SubdivisionSurface.default_kind(),
        ));
        let cage = doc.scene.insert_child(sds, tall_cube()).unwrap();
        let mut eval = EvaluatedScene::new();
        eval.update(&doc.scene);
        let straight = result_of(&eval, sds).bounds().unwrap();

        let inner = doc.scene.insert_child(cage, bend_node(90.0)).unwrap();
        eval.update(&doc.scene);
        let bent = result_of(&eval, sds).bounds().unwrap();
        assert!(bent.max.x > straight.max.x + 30.0, "the cage bent before smoothing");

        doc.scene.get_mut(inner).unwrap().data.enabled = false;
        doc.scene.insert_child(sds, bend_node(-90.0)).unwrap();
        eval.update(&doc.scene);
        let result = node(&eval, sds).bounds.unwrap();
        assert!(result.min.x < straight.min.x - 30.0, "the result bent the other way");
    }

    #[test]
    fn an_animated_bend_deforms_per_frame() {
        use grid4d_scene::{Interpolation, Key, ObjectParam, Param, Track};
        let mut doc = Document::new("bend");
        let cube = doc.scene.insert(tall_cube());
        let mut bend = bend_node(0.0);
        bend.data.tracks.push(Track {
            param: Param::Object(ObjectParam::Strength),
            curve: grid4d_scene::Curve::from_keys([0.0, 10.0].map(|f: f64| Key {
                interpolation: Interpolation::Linear,
                ..Key::new(f, if f == 0.0 { 0.0 } else { std::f32::consts::PI })
            })),
        });
        doc.scene.insert_child(cube, bend).unwrap();
        let mut eval = EvaluatedScene::new();
        let reach = |eval: &EvaluatedScene| node(eval, cube).bounds.unwrap().max.x;
        eval.update(&doc.scene);
        assert!(reach(&eval) < 11.0, "unbent at frame 0");
        eval.set_frame(10.0);
        eval.update(&doc.scene);
        assert!(reach(&eval) > 50.0, "half a turn at frame 10: {}", reach(&eval));
    }

    #[test]
    fn twist_taper_and_bulge_reshape_their_parent() {
        use grid4d_geom::deform::{Bulge, Taper, Twist};
        let box_size = Vec3::new(100.0, 200.0, 100.0);
        let kinds = [
            ObjectKind::Twist(Twist {
                size: box_size,
                angle: std::f32::consts::FRAC_PI_4,
                ..Twist::default()
            }),
            ObjectKind::Taper(Taper {
                size: box_size,
                strength: 1.0,
                ..Taper::default()
            }),
            ObjectKind::Bulge(Bulge {
                size: box_size,
                strength: 1.0,
                ..Bulge::default()
            }),
        ];
        let straight = crate::editable_mesh(&tall_cube().data.kind).unwrap();
        for kind in kinds {
            let mut doc = Document::new("deform");
            let cube = doc.scene.insert(tall_cube());
            let deformer = doc.scene.insert_child(cube, Node::new("D", kind.clone())).unwrap();
            let mut eval = EvaluatedScene::new();
            eval.update(&doc.scene);
            let MeshKey::Polygon(mesh) = node(&eval, cube).drawable.unwrap().key else {
                panic!("not drawn from a deformed mesh")
            };
            let deformed = eval.mesh(mesh).unwrap().mesh();
            assert_eq!(deformed.point_count(), straight.point_count());
            assert_ne!(
                deformed.points(),
                straight.points(),
                "{:?} changed the shape",
                kind.tag()
            );
            assert!(matches!(node(&eval, deformer).pick, PickShape::Curve(_)));
        }
    }

    #[test]
    fn an_ffds_lattice_reshapes_its_parent_and_is_edited_as_points() {
        use grid4d_geom::deform::Ffd;
        let mut doc = Document::new("ffd");
        let cube = doc.scene.insert(Node::new(
            "Cube",
            ObjectKind::Cube {
                size: Vec3::splat(100.0),
                segments: [2, 2, 2],
            },
        ));
        let ffd = doc
            .scene
            .insert_child(
                cube,
                Node::new(
                    "FFD",
                    ObjectKind::ffd(Ffd {
                        size: Vec3::splat(100.0),
                        ..Ffd::default()
                    }),
                ),
            )
            .unwrap();
        let mut eval = EvaluatedScene::new();
        eval.update(&doc.scene);
        let (_, lattice, _) = eval.spline(ffd).expect("the lattice is edited like a spline's points");
        assert_eq!(lattice.spline().points.len(), 27);
        assert_eq!(
            node(&eval, cube).bounds.unwrap().max,
            Vec3::splat(50.0),
            "unmoved: unchanged"
        );

        let ObjectKind::Ffd { lattice, .. } = &mut doc.scene.get_mut(ffd).unwrap().data.kind else {
            unreachable!()
        };
        *lattice = lattice.edited(|s| s.points[26] += Vec3::Y * 40.0);
        eval.update(&doc.scene);
        assert!(
            (node(&eval, cube).bounds.unwrap().max.y - 90.0).abs() < 1e-3,
            "the corner rose"
        );
    }

    #[test]
    fn a_cloner_repeats_its_children_as_instances_and_hides_them() {
        use grid4d_geom::cloner::{Cloner, Layout, Linear};
        let mut doc = Document::new("clones");
        let cloner = doc.scene.insert(Node::new(
            "Cloner",
            ObjectKind::cloner(Cloner {
                layout: Layout::Linear(Linear {
                    count: 5,
                    position: Vec3::new(100.0, 0.0, 0.0),
                    ..Linear::default()
                }),
                ..Cloner::default()
            }),
        ));
        doc.scene.get_mut(cloner).unwrap().data.transform.position.z = 10.0;
        let mut cube = Node::new("Cube", ObjectKindTag::Cube.default_kind());
        cube.data.transform.position.y = 500.0;
        let cube = doc.scene.insert_child(cloner, cube).unwrap();
        let sphere = doc
            .scene
            .insert_child(cloner, Node::new("Sphere", ObjectKindTag::Sphere.default_kind()))
            .unwrap();
        let mut eval = EvaluatedScene::new();
        eval.update(&doc.scene);
        let clones = eval.instances();
        assert_eq!(clones.len(), 5);
        let sources: Vec<NodeId> = clones.iter().map(|c| c.source).collect();
        assert_eq!(sources, [cube, sphere, cube, sphere, cube], "Iterate");
        assert!(clones.iter().all(|c| c.owner == cloner && c.drawable.is_some()));
        // Reset Coordinates: the cube's own Y is ignored; the Cloner's Z is not.
        assert_eq!(clones[2].world.w_axis.truncate(), Vec3::new(200.0, 0.0, 10.0));
        // The children are not drawn themselves; the Cloner has its clones' bounds.
        assert!(node(&eval, cube).drawable.is_none() && node(&eval, cube).pick == PickShape::None);
        let bounds = node(&eval, cloner).bounds.unwrap();
        assert_eq!((bounds.min.x, bounds.max.x), (-100.0, 500.0));
        assert_eq!(node(&eval, cloner).pick, PickShape::Clones);

        // Off, the child's placement is kept on top of the layout.
        if let ObjectKind::Cloner { cloner: c, .. } = &mut doc.scene.get_mut(cloner).unwrap().data.kind {
            c.reset_coordinates = false;
        }
        eval.update(&doc.scene);
        assert_eq!(eval.instances()[2].world.w_axis.y, 500.0);

        // Disabled, it is a group: its children show as they are.
        doc.scene.get_mut(cloner).unwrap().data.enabled = false;
        eval.update(&doc.scene);
        assert!(eval.instances().is_empty());
        assert!(node(&eval, cube).drawable.is_some());
    }

    fn linear(count: u32, step: Vec3) -> ObjectKind {
        use grid4d_geom::cloner::{Cloner, Layout, Linear};
        ObjectKind::cloner(Cloner {
            layout: Layout::Linear(Linear {
                count,
                position: step,
                ..Linear::default()
            }),
            ..Cloner::default()
        })
    }

    #[test]
    fn a_cloned_group_brings_its_parts_and_a_cloner_inside_brings_its_clones() {
        let mut doc = Document::new("groups");
        let outer = doc
            .scene
            .insert(Node::new("Outer", linear(2, Vec3::new(0.0, 0.0, 1000.0))));
        // A group: a Null with a cube and, 100 cm above, a sphere.
        let group = doc
            .scene
            .insert_child(outer, Node::new("Group", ObjectKind::Null))
            .unwrap();
        let cube = doc
            .scene
            .insert_child(group, Node::new("Cube", ObjectKindTag::Cube.default_kind()))
            .unwrap();
        let sphere = doc
            .scene
            .insert_child(
                group,
                Node::new("Sphere", ObjectKindTag::Sphere.default_kind()).with_position(Vec3::Y * 100.0),
            )
            .unwrap();
        let mut eval = EvaluatedScene::new();
        eval.update(&doc.scene);
        let shapes: Vec<(u32, NodeId, Vec3)> = eval
            .instances()
            .iter()
            .map(|c| (c.index, c.source, c.world.w_axis.truncate()))
            .collect();
        assert_eq!(
            shapes,
            [
                (0, cube, Vec3::ZERO),
                (0, sphere, Vec3::Y * 100.0),
                (1, cube, Vec3::Z * 1000.0),
                (1, sphere, Vec3::new(0.0, 100.0, 1000.0)),
            ],
            "each clone is the whole group, the Null itself drawing nothing"
        );

        // A Cloner of three inside: the outer one repeats its three clones.
        let inner = doc
            .scene
            .insert_child(outer, Node::new("Inner", linear(3, Vec3::X * 300.0)))
            .unwrap();
        doc.scene.detach(group).unwrap();
        doc.scene
            .insert_child(inner, Node::new("Disc", ObjectKindTag::Disc.default_kind()))
            .unwrap();
        eval.update(&doc.scene);
        let clones = eval.instances();
        assert_eq!(clones.len(), 6, "2 × 3");
        assert!(
            clones.iter().all(|c| c.owner == outer),
            "picked and selected as the outer Cloner"
        );
        let at: Vec<Vec3> = clones.iter().map(|c| c.world.w_axis.truncate()).collect();
        assert!(at.contains(&Vec3::new(600.0, 0.0, 1000.0)), "{at:?}");
        assert!(node(&eval, inner).drawable.is_none());
        let bounds = node(&eval, outer).bounds.unwrap();
        assert!(bounds.max.x > 600.0 && bounds.max.z > 1000.0, "{bounds:?}");
    }

    #[test]
    fn object_mode_puts_clones_on_another_objects_points_even_hidden() {
        use grid4d_geom::cloner::{Cloner, Distribution, Layout, Surface};
        let mut doc = Document::new("surface");
        let target = doc.scene.insert(
            Node::new(
                "Cube",
                ObjectKind::Cube {
                    size: Vec3::splat(100.0),
                    segments: [1, 1, 1],
                },
            )
            .with_position(Vec3::X * 500.0),
        );
        let cloner = doc.scene.insert(Node::new(
            "Cloner",
            ObjectKind::Cloner {
                cloner: Cloner {
                    layout: Layout::Object(Surface {
                        distribution: Distribution::PolygonCenter,
                        align: true,
                        ..Surface::default()
                    }),
                    ..Cloner::default()
                },
                object: Some(target),
                effectors: Vec::new(),
            },
        ));
        doc.scene
            .insert_child(cloner, Node::new("Cone", ObjectKindTag::Cone.default_kind()))
            .unwrap();
        let mut eval = EvaluatedScene::new();
        eval.update(&doc.scene);
        let tops: Vec<Vec3> = eval.instances().iter().map(|c| c.world.w_axis.truncate()).collect();
        assert_eq!(tops.len(), 6, "one per face");
        assert!(tops.contains(&Vec3::new(500.0, 50.0, 0.0)), "{tops:?}");
        let up = eval.instances().iter().find(|c| c.world.w_axis.y > 49.0).unwrap();
        assert!(up.world.transform_vector3(Vec3::Y).abs_diff_eq(Vec3::Y, 1e-5));

        // Hidden, it still carries the clones; moved, they follow.
        let node_data = &mut doc.scene.get_mut(target).unwrap().data;
        node_data.visible_in_editor = false;
        node_data.transform.position.x = -500.0;
        eval.update(&doc.scene);
        assert_eq!(eval.instances().len(), 6);
        assert!(eval.instances().iter().all(|c| c.world.w_axis.x < -400.0));

        // No object, no clones.
        if let ObjectKind::Cloner { object, .. } = &mut doc.scene.get_mut(cloner).unwrap().data.kind {
            *object = None;
        }
        eval.update(&doc.scene);
        assert!(eval.instances().is_empty());
    }

    #[test]
    fn field_objects_and_modifiers_shape_where_effectors_work() {
        use grid4d_geom::field::{Blend, Field, FieldKind, FieldLayer, FormulaField, LayerSource, Modifier, Shape};
        use grid4d_scene::FieldList;
        let mut doc = Document::new("fields");
        // A sphere field object of 200 cm with a hard edge, at the second clone.
        let mut sphere = Field::shape(Shape::Sphere);
        if let FieldKind::Shape(shape) = &mut sphere.kind {
            shape.fade = 0.0;
        }
        let mut field = Node::new("Sphere Field", ObjectKind::field(sphere));
        field.data.transform.position = Vec3::Y * 250.0;
        let field = doc.scene.insert(field);
        let fields = FieldList {
            layers: vec![FieldLayer::new(LayerSource::Object(field), Blend::Normal)],
        };
        let effector = doc.scene.insert(Node::new(
            "Plain",
            ObjectKind::PlainEffector {
                effector: Effector::plain(),
                fields,
            },
        ));
        let cloner = doc.scene.insert(Node::new(
            "Cloner",
            ObjectKind::Cloner {
                cloner: cloner::Cloner::default(),
                object: None,
                effectors: vec![effector],
            },
        ));
        doc.scene
            .insert_child(cloner, Node::new("Cube", ObjectKindTag::Cube.default_kind()))
            .unwrap();
        let mut eval = EvaluatedScene::new();
        eval.update(&doc.scene);
        let at = |eval: &EvaluatedScene| -> Vec<f32> { eval.instances().iter().map(|c| c.world.w_axis.y).collect() };
        assert_eq!(at(&eval), [0.0, 350.0, 500.0], "only the clone inside the field");
        assert!(node(&eval, field).drawable.is_some(), "the field draws its outline");
        assert!(matches!(node(&eval, field).pick, PickShape::Curve(_)));

        // Moved, the field reaches another clone.
        doc.scene.get_mut(field).unwrap().data.transform.position = Vec3::Y * 500.0;
        eval.update(&doc.scene);
        assert_eq!(at(&eval), [0.0, 250.0, 600.0]);

        // Inverted by a modifier on top: every other clone.
        let push = |doc: &mut Document, layer: grid4d_scene::FieldLayer| {
            if let Some(list) = doc.scene.get_mut(effector).unwrap().data.kind.fields_mut() {
                list.layers.push(layer);
            }
        };
        push(
            &mut doc,
            FieldLayer::new(LayerSource::Modifier(Modifier::Invert), Blend::Normal),
        );
        eval.update(&doc.scene);
        assert_eq!(at(&eval), [100.0, 350.0, 500.0]);

        // A switched-off field object does nothing (the layer below the
        // modifier gives 0, inverted 1 everywhere).
        doc.scene.get_mut(field).unwrap().data.enabled = false;
        eval.update(&doc.scene);
        assert_eq!(at(&eval), [100.0, 350.0, 600.0]);

        // A formula of the time makes every frame a new evaluation.
        doc.scene.get_mut(field).unwrap().data.enabled = true;
        push(
            &mut doc,
            FieldLayer::new(
                LayerSource::Inline(Field::new(FieldKind::Formula(FormulaField::new("t > 1 ? 1 : 0")))),
                Blend::Normal,
            ),
        );
        eval.set_fps(10);
        eval.update(&doc.scene);
        assert_eq!(at(&eval), [0.0, 250.0, 500.0], "at frame 0, t = 0");
        eval.set_frame(20.0);
        assert!(eval.update(&doc.scene), "the time moved: evaluated again");
        assert_eq!(at(&eval), [100.0, 350.0, 600.0], "2 seconds at 10 fps");
    }

    #[test]
    fn clones_follow_a_spline_and_effectors_pick_hide_and_read_uvs() {
        use grid4d_geom::{
            cloner::{AlongSpline, Spread},
            effector::Visibility,
            field::{Blend, Field, FieldKind, FieldLayer, FormulaField, LayerSource},
        };
        use grid4d_scene::{CloneSelection, FieldList, Tag};
        let mut doc = Document::new("cloner 2");
        // Along Spline on a circle of 200 cm, 4 clones round it.
        let mut circle = Node::new("Circle", ObjectKindTag::Circle.default_kind());
        circle.data.transform.position = Vec3::X * 1000.0;
        let circle = doc.scene.insert(circle);
        let along = doc.scene.insert(Node::new(
            "Along",
            ObjectKind::Cloner {
                cloner: cloner::Cloner {
                    layout: Layout::AlongSpline(AlongSpline {
                        spread: Spread::Even,
                        count: 4,
                        ..AlongSpline::default()
                    }),
                    ..cloner::Cloner::default()
                },
                object: Some(circle),
                effectors: Vec::new(),
            },
        ));
        doc.scene
            .insert_child(along, Node::new("Cube", ObjectKindTag::Cube.default_kind()))
            .unwrap();
        let mut eval = EvaluatedScene::new();
        eval.update(&doc.scene);
        let round: Vec<Vec3> = eval.instances().iter().map(|c| c.world.w_axis.truncate()).collect();
        assert_eq!(round.len(), 4);
        for p in &round {
            assert!(
                ((*p - Vec3::X * 1000.0).length() - 200.0).abs() < 1.0,
                "on the circle: {p}"
            );
        }
        // Hidden, the spline still lays them out; without one, no clones.
        doc.scene.get_mut(circle).unwrap().data.visible_in_editor = false;
        eval.update(&doc.scene);
        assert_eq!(eval.instances().len(), 4, "a hidden spline still counts");
        if let ObjectKind::Cloner { object, .. } = &mut doc.scene.get_mut(along).unwrap().data.kind {
            *object = None;
        }
        eval.update(&doc.scene);
        assert!(eval.instances().is_empty());

        // A row of three with a Clone Selection of the middle one: a Plain
        // effector restricted to it lifts only that clone; Hide hides it.
        let mut doc = Document::new("selection");
        let fields = FieldList {
            layers: vec![FieldLayer::new(LayerSource::Map("Middle".to_owned()), Blend::Normal)],
        };
        let effector = doc.scene.insert(Node::new(
            "Plain",
            ObjectKind::PlainEffector {
                effector: Effector::plain(),
                fields,
            },
        ));
        let mut row = Node::new(
            "Cloner",
            ObjectKind::Cloner {
                cloner: cloner::Cloner::default(),
                object: None,
                effectors: vec![effector],
            },
        );
        row.data.tags.push(Tag::CloneSelection(CloneSelection {
            name: "Middle".to_owned(),
            clones: std::sync::Arc::new([1].into_iter().collect()),
        }));
        let row = doc.scene.insert(row);
        doc.scene
            .insert_child(row, Node::new("Cube", ObjectKindTag::Cube.default_kind()))
            .unwrap();
        let mut eval = EvaluatedScene::new();
        eval.update(&doc.scene);
        let at = |eval: &EvaluatedScene| -> Vec<f32> { eval.instances().iter().map(|c| c.world.w_axis.y).collect() };
        assert_eq!(at(&eval), [0.0, 350.0, 500.0], "only the selected clone");
        let set = |doc: &mut Document, change: &dyn Fn(&mut Effector)| {
            if let ObjectKind::PlainEffector { effector, .. } = &mut doc.scene.get_mut(effector).unwrap().data.kind {
                change(effector);
            }
        };
        set(&mut doc, &|e| e.visibility = Visibility::Hide);
        eval.update(&doc.scene);
        assert_eq!(at(&eval), [0.0, 500.0], "the selected clone hidden");
        assert_eq!(
            eval.instances().iter().map(|c| c.index).collect::<Vec<_>>(),
            [0, 2],
            "the others keep their numbers"
        );
        // A selection the Cloner does not have: every clone.
        if let Some(Tag::CloneSelection(selection)) = doc.scene.get_mut(row).unwrap().data.tags.first_mut() {
            selection.name = "Other".to_owned();
        }
        set(&mut doc, &|e| e.visibility = Visibility::Unchanged);
        eval.update(&doc.scene);
        assert_eq!(at(&eval), [100.0, 350.0, 600.0]);

        // A formula of the clones' UV: the row's U runs 0, ½, 1.
        if let Some(list) = doc.scene.get_mut(effector).unwrap().data.kind.fields_mut() {
            list.layers = vec![FieldLayer::new(
                LayerSource::Inline(Field::new(FieldKind::Formula(FormulaField::new("u")))),
                Blend::Normal,
            )];
        }
        eval.update(&doc.scene);
        assert_eq!(at(&eval), [0.0, 300.0, 600.0]);
    }

    #[test]
    fn the_effectors_of_step_18_5_against_hand_computed_clones() {
        use grid4d_geom::{
            cloner::{Cloner, Layout, Linear},
            effector as e,
            field::{FormulaField, Interpolation},
        };
        use std::sync::Arc;

        use grid4d_scene::{EffectorType, TextureId};
        // A Linear Cloner of three cubes 0, 250, 500 cm up, under `effect`
        // (with its default shared settings, changed by `shared`).
        let scene = |effect: EffectorType, shared: &dyn Fn(&mut Effector)| {
            let mut doc = Document::new("effectors 2");
            let mut kind = ObjectKind::new_effector(effect);
            if let ObjectKind::Effector { effector, .. } = &mut kind {
                shared(effector);
            }
            let effector = doc.scene.insert(Node::new("Effector", kind));
            let cloner = doc.scene.insert(Node::new(
                "Cloner",
                ObjectKind::Cloner {
                    cloner: Cloner::default(),
                    object: None,
                    effectors: vec![effector],
                },
            ));
            doc.scene
                .insert_child(cloner, Node::new("Cube", ObjectKindTag::Cube.default_kind()))
                .unwrap();
            (doc, effector)
        };
        let ys = |eval: &EvaluatedScene| -> Vec<f32> { eval.instances().iter().map(|c| c.world.w_axis.y).collect() };
        let evaluated = |doc: &Document| {
            let mut eval = EvaluatedScene::new();
            eval.update(&doc.scene);
            eval
        };
        let none = |_: &mut Effector| {};

        // Step: nothing on the first, half on the middle, all on the last.
        let step = EffectorType::Step(e::StepEffector {
            curve: Interpolation::Linear,
            reverse: false,
        });
        assert_eq!(ys(&evaluated(&scene(step, &none).0)), [0.0, 300.0, 600.0]);

        // Formula: only the middle clone.
        let formula = EffectorType::Formula(FormulaField::new("index == 1 ? 1 : 0"));
        assert_eq!(ys(&evaluated(&scene(formula, &none).0)), [0.0, 350.0, 500.0]);

        // Time: 90° a second, 2 seconds in: every clone half turned.
        let (doc, _) = scene(EffectorType::Time, &none);
        let mut eval = EvaluatedScene::new();
        eval.set_fps(10);
        eval.set_frame(20.0);
        eval.update(&doc.scene);
        for clone in eval.instances() {
            let x = clone.world.transform_vector3(Vec3::X);
            assert!(x.abs_diff_eq(Vec3::NEG_X, 1e-4), "{x}");
        }
        eval.set_frame(21.0);
        assert!(eval.update(&doc.scene), "time moves it: a new evaluation each frame");

        // Look At: every clone's Z towards a Null far along +X.
        let (mut doc, effector) = scene(
            EffectorType::LookAt {
                look: e::LookAt::default(),
                target: None,
            },
            &none,
        );
        let mut target = Node::new("Target", ObjectKind::Null);
        target.data.transform.position = Vec3::new(10_000.0, 250.0, 0.0);
        let target = doc.scene.insert(target);
        if let ObjectKind::Effector {
            effect: EffectorType::LookAt { target: link, .. },
            ..
        } = &mut doc.scene.get_mut(effector).unwrap().data.kind
        {
            *link = Some(target);
        }
        let eval = evaluated(&doc);
        let middle = eval.instances()[1].world;
        assert!(middle.transform_vector3(Vec3::Z).abs_diff_eq(Vec3::X, 1e-4));
        assert!(
            middle.transform_vector3(Vec3::Y).abs_diff_eq(Vec3::Y, 1e-4),
            "Y kept up"
        );

        // Volume: only the clone inside a 300 cm cube at the origin.
        let (mut doc, effector) = scene(
            EffectorType::Volume {
                volume: e::Volume::default(),
                object: None,
            },
            &none,
        );
        let mut cube = Node::new("Box", ObjectKindTag::Cube.default_kind());
        if let ObjectKind::Cube { size, .. } = &mut cube.data.kind {
            *size = Vec3::splat(300.0);
        }
        let cube = doc.scene.insert(cube);
        let link = |doc: &mut Document, to: NodeId| {
            if let ObjectKind::Effector { effect, .. } = &mut doc.scene.get_mut(effector).unwrap().data.kind
                && let Some(link) = effect.link_mut()
            {
                *link = Some(to);
            }
        };
        link(&mut doc, cube);
        assert_eq!(ys(&evaluated(&doc)), [100.0, 250.0, 500.0]);
        if let ObjectKind::Effector {
            effect: EffectorType::Volume { volume, .. },
            ..
        } = &mut doc.scene.get_mut(effector).unwrap().data.kind
        {
            volume.outside = true;
        }
        assert_eq!(ys(&evaluated(&doc)), [0.0, 350.0, 600.0], "outside");

        // Along Spline: the three clones round a circle, by index.
        let (mut doc, _) = scene(
            EffectorType::AlongSpline {
                along: e::AlongSplineEffector::default(),
                spline: None,
            },
            &none,
        );
        let mut circle = Node::new("Circle", ObjectKindTag::Circle.default_kind());
        circle.data.transform.position = Vec3::new(0.0, 0.0, -1000.0);
        let circle = doc.scene.insert(circle);
        link(&mut doc, circle);
        for clone in evaluated(&doc).instances() {
            let p = clone.world.w_axis.truncate();
            assert!(((p - Vec3::new(0.0, 0.0, -1000.0)).length() - 200.0).abs() < 1.0, "{p}");
        }

        // Copy From: another Cloner's clones, one along (wrapping).
        let (mut doc, effector) = scene(
            EffectorType::CopyFrom {
                copy: e::CopyFrom {
                    offset: 1,
                    ..e::CopyFrom::default()
                },
                source: None,
            },
            &none,
        );
        let source = Node::new(
            "Source",
            ObjectKind::cloner(Cloner {
                layout: Layout::Linear(Linear {
                    count: 3,
                    position: Vec3::new(100.0, 0.0, 0.0),
                    ..Linear::default()
                }),
                ..Cloner::default()
            }),
        );
        // Before the copying Cloner in the Object Manager: built first.
        let source = doc.scene.insert_at(None, 0, source).unwrap();
        doc.scene
            .insert_child(source, Node::new("Ball", ObjectKindTag::Sphere.default_kind()))
            .unwrap();
        let _ = effector;
        link(&mut doc, source);
        let eval = evaluated(&doc);
        let copied: Vec<Vec3> = eval
            .instances()
            .iter()
            .filter(|c| c.kind == ObjectKindTag::Cube)
            .map(|c| c.world.w_axis.truncate())
            .collect();
        assert_eq!(copied, [Vec3::X * 100.0, Vec3::X * 200.0, Vec3::ZERO]);

        // Spacing: three clones 10 cm apart pushed to 50 cm.
        let (mut doc, _) = scene(EffectorType::Spacing(e::Spacing::default()), &none);
        let row = doc.scene.iter().find(|(_, n)| n.data.name == "Cloner").unwrap().0;
        if let ObjectKind::Cloner { cloner, .. } = &mut doc.scene.get_mut(row).unwrap().data.kind {
            cloner.layout = Layout::Linear(Linear {
                count: 3,
                position: Vec3::new(0.0, 10.0, 0.0),
                ..Linear::default()
            });
        }
        let y = ys(&evaluated(&doc));
        assert!(y[1] - y[0] > 49.0 && y[2] - y[1] > 49.0, "{y:?}");

        // Picture: the middle clone's UV is on the bright texel; its colour too.
        let picture = EffectorType::Picture {
            picture: e::PictureEffector::default(),
            texture: Some(TextureId::default()),
        };
        let (doc, _) = scene(picture, &|e| e.use_color = true);
        let mut pictures = crate::Pictures::default();
        pictures.insert(
            TextureId::default(),
            Arc::new(grid4d_geom::deformers::GreyPicture {
                width: 3,
                height: 1,
                values: Arc::from([0.0f32, 1.0, 1.0]),
                colours: Arc::from([[0.0, 0.0, 0.0, 1.0], [1.0, 0.5, 0.0, 1.0], [1.0, 0.5, 0.0, 1.0]]),
            }),
        );
        let mut eval = EvaluatedScene::new();
        eval.set_pictures(&pictures);
        eval.update(&doc.scene);
        let luminance = 0.2126 + 0.7152 * 0.5;
        let got = ys(&eval);
        assert!(
            (got[1] - (250.0 + 100.0 * luminance)).abs() < 1e-3 && got[0] == 0.0 && got[2] == 500.0,
            "{got:?}"
        );
        let colour = eval.instances()[1].drawable.unwrap().color;
        assert!(colour[2] < colour[0], "orange-ish: {colour:?}");
    }

    #[test]
    fn a_matrix_places_a_cloners_clones_and_text_clones_move_letter_by_letter() {
        use grid4d_geom::{
            cloner::{Cloner, Distribution, GridArray, Layout, Surface},
            effector as e,
            field::Interpolation,
        };
        use grid4d_scene::{EffectorType, MatrixShow, TextClones, TextPieces};
        let mut doc = Document::new("matrix");
        let lift = doc
            .scene
            .insert(Node::new("Plain", ObjectKindTag::PlainEffector.default_kind()));
        let matrix = doc.scene.insert(Node::new(
            "Matrix",
            ObjectKind::Matrix {
                cloner: Cloner {
                    layout: Layout::Grid(GridArray {
                        count: [5, 1, 5],
                        ..GridArray::default()
                    }),
                    ..Cloner::default()
                },
                object: None,
                effectors: vec![lift],
                show: MatrixShow::Axes,
                size: 10.0,
            },
        ));
        let cloner = doc.scene.insert(Node::new(
            "Cloner",
            ObjectKind::Cloner {
                cloner: Cloner {
                    layout: Layout::Object(Surface {
                        distribution: Distribution::Vertex,
                        ..Surface::default()
                    }),
                    ..Cloner::default()
                },
                object: Some(matrix),
                effectors: Vec::new(),
            },
        ));
        doc.scene
            .insert_child(cloner, Node::new("Cube", ObjectKindTag::Cube.default_kind()))
            .unwrap();
        let mut eval = EvaluatedScene::new();
        eval.update(&doc.scene);
        let placed: Vec<Mat4> = eval.matrix_placements(matrix).collect();
        assert_eq!(placed.len(), 25);
        assert!(
            eval.instances().iter().all(|c| c.owner == cloner),
            "a Matrix makes no instances"
        );
        assert_eq!(eval.instances().len(), 25, "one clone on each placement");
        for (clone, at) in eval.instances().iter().zip(&placed) {
            assert!(clone.world.w_axis.abs_diff_eq(at.w_axis, 1e-3));
            assert!(
                (clone.world.w_axis.y - 100.0).abs() < 1e-3,
                "lifted by the Matrix's effector"
            );
        }
        assert!(node(&eval, matrix).bounds.is_some(), "framed by its placements");

        // Text Clones of "AB C": three letters, a Step effector lifting each
        // more than the one before.
        let mut doc = Document::new("text clones");
        let mut step = ObjectKind::new_effector(EffectorType::Step(e::StepEffector {
            curve: Interpolation::Linear,
            reverse: false,
        }));
        if let ObjectKind::Effector { effector, .. } = &mut step {
            effector.position = Vec3::new(0.0, 100.0, 0.0);
        }
        let step = doc.scene.insert(Node::new("Step", step));
        let mut settings = TextClones::default();
        settings.text.text = "AB C".into();
        settings.pieces = TextPieces::Letters;
        let text = doc.scene.insert(Node::new(
            "Title",
            ObjectKind::TextClones {
                clones: settings.clone(),
                effectors: vec![step],
            },
        ));
        let mut eval = EvaluatedScene::new();
        eval.update(&doc.scene);
        let pieces = crate::text_clones::pieces(&settings);
        let letters: Vec<_> = eval.instances().iter().filter(|c| c.owner == text).collect();
        assert_eq!(letters.len(), 3);
        for (i, (letter, (mesh, pivot))) in letters.iter().zip(&pieces).enumerate() {
            let lifted = *pivot + Vec3::Y * 50.0 * i as f32;
            assert!(letter.world.w_axis.truncate().abs_diff_eq(lifted, 1e-3), "{i}");
            // Its own piece, which the renderer finds in the evaluated meshes.
            let Some(MeshKey::Polygon(id)) = letter.drawable.map(|d| d.key) else {
                panic!("a polygon piece");
            };
            let shown = eval.mesh(id).unwrap();
            assert_eq!(shown.mesh().point_count(), mesh.mesh().point_count());
        }
        assert_eq!(node(&eval, text).pick, PickShape::Clones);
        // The pieces are made again only when the text changes.
        let first = letters[0].drawable.map(|d| d.key);
        doc.scene.get_mut(text).unwrap().data.transform.position = Vec3::X * 10.0;
        eval.update(&doc.scene);
        assert_eq!(
            eval.instances()[0].drawable.map(|d| d.key),
            first,
            "moved: the same meshes"
        );
        if let ObjectKind::TextClones { clones, .. } = &mut doc.scene.get_mut(text).unwrap().data.kind {
            clones.pieces = TextPieces::Words;
        }
        eval.update(&doc.scene);
        assert_eq!(eval.instances().len(), 2, "two words");
    }

    #[test]
    fn a_fracture_makes_its_childrens_parts_and_cells_clones() {
        use grid4d_scene::{Fracture, FractureMode, Material};
        // Three cubes in one polygon object, under a Fracture of its parts.
        let mut doc = Document::new("fracture");
        let cube = grid4d_geom::primitives::cube(Vec3::splat(100.0), [1, 1, 1]);
        let mut points = Vec::new();
        let mut faces: Vec<Vec<u32>> = Vec::new();
        for k in 0..3u32 {
            let offset = u32::try_from(points.len()).unwrap();
            points.extend(cube.points().iter().map(|&p| p + Vec3::X * 300.0 * k as f32));
            faces.extend(cube.faces().map(|f| f.iter().map(|&p| p + offset).collect::<Vec<_>>()));
        }
        let three = grid4d_geom::PolyMesh::from_faces(points, faces).unwrap();
        let effector = doc
            .scene
            .insert(Node::new("Plain", ObjectKindTag::PlainEffector.default_kind()));
        let fracture = doc.scene.insert(Node::new(
            "Fracture",
            ObjectKind::Fracture {
                fracture: Fracture::default(),
                source: None,
                inner: None,
                effectors: vec![effector],
            },
        ));
        let blocks = doc
            .scene
            .insert_child(
                fracture,
                Node::new("Blocks", ObjectKind::polygon(MeshHandle::new(three))),
            )
            .unwrap();
        let mut eval = EvaluatedScene::new();
        eval.update(&doc.scene);
        let pieces: Vec<Vec3> = eval
            .instances()
            .iter()
            .filter(|c| c.owner == fracture)
            .map(|c| c.world.w_axis.truncate())
            .collect();
        assert_eq!(pieces.len(), 3, "three connected parts");
        for (k, p) in pieces.iter().enumerate() {
            let want = Vec3::new(300.0 * k as f32, 100.0, 0.0);
            assert!(p.abs_diff_eq(want, 1e-3), "{p}: centred and lifted by the effector");
        }
        assert!(
            node(&eval, blocks).drawable.is_none(),
            "the child shows through its pieces"
        );
        assert_eq!(node(&eval, fracture).pick, PickShape::Clones);

        // Cells of a cube: closed pieces whose inner faces wear the Inner
        // Material.
        let mut doc = Document::new("cells");
        let mut stone = Material::new("Stone");
        stone.color = [0.2, 0.9, 0.1];
        let stone = doc.scene.materials_mut().insert(stone);
        let fracture = doc.scene.insert(Node::new(
            "Fracture",
            ObjectKind::Fracture {
                fracture: Fracture {
                    mode: FractureMode::Cells,
                    count: 8,
                    ..Fracture::default()
                },
                source: None,
                inner: Some(stone),
                effectors: Vec::new(),
            },
        ));
        doc.scene
            .insert_child(fracture, Node::new("Cube", ObjectKindTag::Cube.default_kind()))
            .unwrap();
        let mut eval = EvaluatedScene::new();
        eval.update(&doc.scene);
        let clones: Vec<_> = eval.instances().iter().filter(|c| c.owner == fracture).collect();
        let pieces = clones.iter().map(|c| c.index).max().map_or(0, |i| i + 1);
        assert!((6..=8).contains(&pieces), "{pieces} cells reach the cube");
        let inner = clones
            .iter()
            .filter(|c| c.drawable.is_some_and(|d| d.color == [0.2, 0.9, 0.1]))
            .count();
        assert_eq!(inner as u32, pieces, "each piece has its inner faces");
        // Unchanged inputs: the same meshes.
        let keys: Vec<_> = clones.iter().map(|c| c.drawable.map(|d| d.key)).collect();
        doc.scene.get_mut(fracture).unwrap().data.transform.position = Vec3::X;
        eval.update(&doc.scene);
        let again: Vec<_> = eval.instances().iter().map(|c| c.drawable.map(|d| d.key)).collect();
        assert_eq!(keys, again, "moving the Fracture cuts nothing again");
    }

    #[test]
    fn a_delayed_clone_comes_back_from_no_size() {
        use std::sync::Arc;

        use grid4d_geom::effector::Effector;
        use grid4d_scene::{Axis, EffectorType, Key, Param, Track};
        // A Cloner growing from nothing to full size over ten frames, turned by
        // 90°, under a Delay of its scale and rotation.
        let mut doc = Document::new("no size");
        let mut kind = ObjectKind::new_effector(EffectorType::Delay(grid4d_geom::follow::Follow::default()));
        if let ObjectKind::Effector { effector, .. } = &mut kind {
            *effector = Effector {
                use_position: false,
                use_scale: true,
                use_rotation: true,
                ..Effector::plain()
            };
        }
        let delay = doc.scene.insert(Node::new("Delay", kind));
        let mut cloner = Node::new(
            "Cloner",
            ObjectKind::Cloner {
                cloner: cloner::Cloner::default(),
                object: None,
                effectors: vec![delay],
            },
        )
        .with_transform(grid4d_scene::Transform::default().with_rotation_deg(Vec3::new(90.0, 0.0, 0.0)));
        for axis in [Axis::X, Axis::Y, Axis::Z] {
            cloner.data.tracks.push(Track {
                param: Param::Scale(axis),
                curve: grid4d_scene::Curve::from_keys([Key::new(0.0, 0.0), Key::new(10.0, 1.0)]),
            });
        }
        let turned = cloner.data.transform.matrix();
        let cloner = doc.scene.insert(cloner);
        doc.scene
            .insert_child(cloner, Node::new("Cube", ObjectKindTag::Cube.default_kind()))
            .unwrap();
        let mut history = Arc::new(crate::History::new(0));
        crate::History::step_to(&mut history, 60, &doc.scene, &mut EvaluatedScene::new());
        for frame in 0..=60 {
            let mut eval = EvaluatedScene::new();
            eval.set_history(Some(Arc::clone(&history)));
            eval.set_frame(f64::from(frame));
            eval.update(&doc.scene);
            // Nothing at no size, then all three, for good.
            assert_eq!(eval.instances().len(), if frame == 0 { 0 } else { 3 }, "frame {frame}");
            assert!(eval.instances().iter().all(|c| c.world.is_finite()), "frame {frame}");
            if frame == 60 {
                let world = eval.instances()[0].world;
                assert!(world.abs_diff_eq(turned, 1e-2), "{world}");
            }
        }
    }

    #[test]
    fn history_delays_clones_decays_values_and_draws_trails() {
        use std::sync::Arc;

        use grid4d_geom::{
            field::{Blend, FieldLayer, LayerSource, Modifier},
            follow::{Follow, FollowMode},
        };
        use grid4d_scene::{Axis, EffectorType, Interpolation, Key, Param, Track, Trails};
        // A one-clone Cloner whose position steps from 0 to 100 cm in X at
        // frame 1, under a Delay effector springing after it.
        let mut doc = Document::new("history");
        let delay = doc.scene.insert(Node::new(
            "Delay",
            ObjectKind::new_effector(EffectorType::Delay(Follow {
                mode: FollowMode::Spring,
                strength: 0.4,
                damping: 0.15,
                ..Follow::default()
            })),
        ));
        let mut cloner = Node::new(
            "Cloner",
            ObjectKind::Cloner {
                cloner: cloner::Cloner {
                    layout: Layout::Linear(cloner::Linear {
                        count: 1,
                        ..cloner::Linear::default()
                    }),
                    ..cloner::Cloner::default()
                },
                object: None,
                effectors: vec![delay],
            },
        );
        cloner.data.tracks.push(Track {
            param: Param::Position(Axis::X),
            curve: grid4d_scene::Curve::from_keys([(0.0, 0.0), (1.0, 100.0)].into_iter().map(|(f, v)| Key {
                interpolation: Interpolation::Step,
                ..Key::new(f, v)
            })),
        });
        let cloner = doc.scene.insert(cloner);
        doc.scene
            .insert_child(cloner, Node::new("Cube", ObjectKindTag::Cube.default_kind()))
            .unwrap();
        assert!(crate::needs_history(&doc.scene));
        let mut history = Arc::new(crate::History::new(0));
        let mut stepper = EvaluatedScene::new();
        crate::History::step_to(&mut history, 120, &doc.scene, &mut stepper);
        let x_at = |frame: i32, history: &Arc<crate::History>| {
            let mut eval = EvaluatedScene::new();
            eval.set_history(Some(Arc::clone(history)));
            eval.set_frame(f64::from(frame));
            eval.update(&doc.scene);
            eval.instances()[0].world.w_axis.x
        };
        let xs: Vec<f32> = (0..=120).map(|f| x_at(f, &history)).collect();
        assert_eq!(xs[0], 0.0, "at its target at the start");
        assert!(xs[1] < 50.0, "late: {}", xs[1]);
        let peak = xs.iter().copied().fold(0.0f32, f32::max);
        assert!(peak > 110.0, "overshoots: {peak}");
        assert!((xs[120] - 100.0).abs() < 1.0, "settles: {}", xs[120]);
        // The same frames every time, whatever the order they are asked in.
        let mut again = Arc::new(crate::History::new(0));
        crate::History::step_to(&mut again, 120, &doc.scene, &mut EvaluatedScene::new());
        assert_eq!(*again, *history);
        assert_eq!(x_at(90, &history), xs[90]);
        assert_eq!(x_at(10, &history), xs[10]);
        assert_eq!(x_at(90, &history), xs[90], "scrubbed back and forth");

        // A Decay layer on a Plain effector: lifted fully at frame 1 (a
        // Solid that switches off), fading after.
        let mut doc = Document::new("decay");
        let fields = grid4d_scene::FieldList {
            layers: vec![
                FieldLayer::new(LayerSource::Modifier(Modifier::Solid(1.0)), Blend::Normal),
                FieldLayer::new(LayerSource::Modifier(Modifier::Decay(1.0)), Blend::Normal),
            ],
        };
        let plain = doc.scene.insert(Node::new(
            "Plain",
            ObjectKind::PlainEffector {
                effector: Effector::plain(),
                fields,
            },
        ));
        let cloner = doc.scene.insert(Node::new(
            "Cloner",
            ObjectKind::Cloner {
                cloner: cloner::Cloner::default(),
                object: None,
                effectors: vec![plain],
            },
        ));
        doc.scene
            .insert_child(cloner, Node::new("Cube", ObjectKindTag::Cube.default_kind()))
            .unwrap();
        let mut history = Arc::new(crate::History::new(0));
        crate::History::step_to(&mut history, 3, &doc.scene, &mut EvaluatedScene::new());
        assert_eq!(
            history.frame(3).unwrap().memories.len(),
            1,
            "the Decay layer's values kept"
        );

        // Trails of a sphere moving 10 cm a frame: a point a frame, the
        // last 10 frames only.
        let mut doc = Document::new("trails");
        let mut ball = Node::new("Ball", ObjectKindTag::Sphere.default_kind());
        ball.data.tracks.push(Track {
            param: Param::Position(Axis::X),
            curve: grid4d_scene::Curve::from_keys([(0.0, 0.0), (100.0, 1000.0)].into_iter().map(|(f, v)| Key {
                interpolation: Interpolation::Linear,
                ..Key::new(f, v)
            })),
        });
        let ball = doc.scene.insert(ball);
        let trails = doc.scene.insert(Node::new(
            "Trails",
            ObjectKind::Trails(Trails {
                objects: vec![ball],
                frames: 10,
                ..Trails::default()
            }),
        ));
        let mut history = Arc::new(crate::History::new(0));
        crate::History::step_to(&mut history, 30, &doc.scene, &mut EvaluatedScene::new());
        let mut eval = EvaluatedScene::new();
        eval.set_history(Some(Arc::clone(&history)));
        eval.set_frame(30.0);
        eval.update(&doc.scene);
        let PickShape::Curve(id) = node(&eval, trails).pick else {
            panic!("a curve");
        };
        let line = eval.curve(id).unwrap().polyline();
        assert_eq!(line.points.len(), 10, "the last 10 frames");
        assert!(line.points[9].abs_diff_eq(Vec3::new(300.0, 0.0, 0.0), 1e-3));
        assert!(line.points[0].abs_diff_eq(Vec3::new(210.0, 0.0, 0.0), 1e-3));
        // Without history: the current point only, no curve.
        let mut alone = EvaluatedScene::new();
        alone.set_frame(30.0);
        alone.update(&doc.scene);
        assert!(node(&alone, trails).drawable.is_none());
    }

    #[test]
    fn point_offsets_move_points_after_the_other_deformers() {
        let mut doc = Document::new("offsets");
        let mesh = grid4d_geom::primitives::plane(200.0, 200.0, 2, 2);
        let plane = doc
            .scene
            .insert(Node::new("Plane", ObjectKind::polygon(MeshHandle::new(mesh.clone()))));
        let mut offsets = vec![Vec3::ZERO; mesh.point_count()];
        offsets[4] = Vec3::Y * 30.0;
        doc.scene
            .insert_child(
                plane,
                Node::new(
                    "Point Offsets",
                    ObjectKind::PointOffsets(grid4d_scene::PointOffsets {
                        strength: 0.5,
                        offsets: offsets.into(),
                    }),
                ),
            )
            .unwrap();
        let mut eval = EvaluatedScene::new();
        eval.update(&doc.scene);
        let shown = eval.deformed(plane).expect("deformed").mesh().points().to_vec();
        assert!(
            (shown[4] - mesh.points()[4]).abs_diff_eq(Vec3::Y * 15.0, 1e-4),
            "half strength"
        );
        assert_eq!(shown[0], mesh.points()[0]);
        // Component modes work on the shown points (the same numbering).
        let (_, edited, _) = eval.polygon(plane).unwrap();
        assert_eq!(edited.mesh().points(), shown.as_slice());
    }

    #[test]
    fn a_vertex_map_layer_weights_a_deformer_per_point() {
        use grid4d_geom::field::{Blend, FieldLayer, LayerSource};
        use grid4d_scene::{MapSource, Tag, VertexMap};
        let mut doc = Document::new("mapped");
        let mesh = grid4d_geom::primitives::plane(400.0, 400.0, 4, 4);
        let count = mesh.point_count();
        // Weight 1 on the first half of the points, 0 on the rest.
        let weights: Vec<f32> = (0..count).map(|p| if p < count / 2 { 1.0 } else { 0.0 }).collect();
        let mut node = Node::new("Plane", ObjectKind::polygon(MeshHandle::new(mesh.clone())));
        node.data.tags.push(Tag::VertexMap(VertexMap {
            name: "Head".into(),
            source: MapSource::Stored(Some(weights.clone().into())),
        }));
        let plane = doc.scene.insert(node);
        let mut bend = Node::new(
            "Bend",
            ObjectKind::Bend(grid4d_geom::deform::Bend {
                size: Vec3::splat(400.0),
                strength: 1.5,
                mode: grid4d_geom::deform::DeformerMode::Unlimited,
                ..grid4d_geom::deform::Bend::default()
            }),
        );
        bend.data.fields = grid4d_scene::FieldList {
            layers: vec![FieldLayer::new(LayerSource::Map("Head".into()), Blend::Normal)],
        };
        let bend = doc.scene.insert_child(plane, bend).unwrap();
        let mut eval = EvaluatedScene::new();
        eval.update(&doc.scene);
        let shown = eval.deformed(plane).expect("deformed").mesh().points().to_vec();
        let mut unweighted = doc.clone();
        unweighted.scene.get_mut(bend).unwrap().data.fields = grid4d_scene::FieldList::default();
        let mut full = EvaluatedScene::new();
        full.update(&unweighted.scene);
        let bent = full.deformed(plane).expect("deformed").mesh().points().to_vec();
        for p in 0..count {
            let want = if weights[p] > 0.5 { bent[p] } else { mesh.points()[p] };
            assert!(shown[p].distance(want) < 1e-3, "point {p}");
        }
        // The same stored input via a field-driven map, then the next dab.
        let fields = doc.scene.get(bend).unwrap().data.fields.clone();
        doc.scene
            .get_mut(plane)
            .unwrap()
            .data
            .tags
            .push(Tag::VertexMap(VertexMap {
                name: "Driven".into(),
                source: MapSource::Fields(fields),
            }));
        doc.scene.get_mut(bend).unwrap().data.fields.layers[0].source = LayerSource::Map("Driven".into());
        eval.update(&doc.scene);
        assert_eq!(eval.deformed(plane).unwrap().mesh().points(), shown);
        if let Tag::VertexMap(m) = &mut doc.scene.get_mut(plane).unwrap().data.tags[0] {
            m.source = MapSource::Stored(None);
        }
        eval.update(&doc.scene);
        assert_eq!(eval.deformed(plane).unwrap().mesh().points(), mesh.points());
        // A name the object has no map of: everywhere.
        if let Some(LayerSource::Map(name)) = doc
            .scene
            .get_mut(bend)
            .unwrap()
            .data
            .fields
            .layers
            .first_mut()
            .map(|l| &mut l.source)
        {
            *name = "Missing".into();
        }
        eval.update(&doc.scene);
        let everywhere = eval.deformed(plane).expect("deformed").mesh().points().to_vec();
        assert!(everywhere.iter().zip(&bent).all(|(a, b)| a.distance(*b) < 1e-3));
    }

    #[test]
    fn a_deformer_acts_only_where_its_fields_let_it() {
        use grid4d_geom::field::{Blend, Field, FieldKind, FieldLayer, LayerSource, Shape};
        let mut doc = Document::new("weighted");
        let mesh = grid4d_geom::primitives::plane(400.0, 400.0, 8, 8);
        let plane = doc
            .scene
            .insert(Node::new("Plane", ObjectKind::polygon(MeshHandle::new(mesh.clone()))));
        let bend = ObjectKind::Bend(grid4d_geom::deform::Bend {
            size: Vec3::new(400.0, 400.0, 400.0),
            strength: 1.5,
            mode: grid4d_geom::deform::DeformerMode::Unlimited,
            ..grid4d_geom::deform::Bend::default()
        });
        let bend = doc.scene.insert_child(plane, Node::new("Bend", bend)).unwrap();
        let mut eval = EvaluatedScene::new();
        eval.update(&doc.scene);
        let moved = |eval: &EvaluatedScene| -> Vec<bool> {
            let shown = eval.deformed(plane).expect("deformed").mesh().points().to_vec();
            shown
                .iter()
                .zip(mesh.points())
                .map(|(a, b)| a.distance(*b) > 1e-3)
                .collect()
        };
        let all = moved(&eval);
        assert!(
            all.iter().filter(|m| **m).count() > all.len() / 2,
            "unweighted: most points move"
        );

        // A hard-edged sphere field of 200 cm at the plane's +X corner.
        let mut sphere = Field::shape(Shape::Sphere);
        if let FieldKind::Shape(shape) = &mut sphere.kind {
            shape.fade = 0.0;
        }
        let mut field = Node::new("Sphere Field", ObjectKind::field(sphere));
        field.data.transform.position = Vec3::new(200.0, 0.0, 200.0);
        let field = doc.scene.insert(field);
        doc.scene.get_mut(bend).unwrap().data.fields = grid4d_scene::FieldList {
            layers: vec![FieldLayer::new(LayerSource::Object(field), Blend::Normal)],
        };
        eval.update(&doc.scene);
        let weighted = moved(&eval);
        let corner = Vec3::new(200.0, 0.0, 200.0);
        for ((p, m), was) in mesh.points().iter().zip(&weighted).zip(&all) {
            if p.distance(corner) > 101.0 {
                assert!(!m, "{p} outside the field stays");
            } else if p.distance(corner) < 99.0 && *was {
                assert!(m, "{p} inside moves");
            }
        }
        // The field moved: the weighting follows.
        doc.scene.get_mut(field).unwrap().data.transform.position = Vec3::new(-200.0, 0.0, -200.0);
        eval.update(&doc.scene);
        assert_ne!(moved(&eval), weighted);
    }

    #[test]
    fn effectors_move_and_colour_clones_within_their_falloff() {
        use grid4d_geom::effector::{Effector, Falloff, FalloffShape};
        let mut doc = Document::new("effectors");
        let mut plain = Effector {
            use_color: true,
            color: [1.0, 0.0, 0.0],
            ..Effector::plain()
        };
        let effector = doc.scene.insert(Node::new(
            "Plain",
            ObjectKind::PlainEffector {
                effector: plain,
                fields: grid4d_scene::FieldList::default(),
            },
        ));
        let cloner = doc.scene.insert(Node::new(
            "Cloner",
            ObjectKind::Cloner {
                cloner: cloner::Cloner::default(),
                object: None,
                effectors: vec![effector],
            },
        ));
        let mut cube = Node::new("Cube", ObjectKindTag::Cube.default_kind());
        cube.data.display_color = [0.0, 0.0, 1.0];
        doc.scene.insert_child(cloner, cube).unwrap();
        let mut eval = EvaluatedScene::new();
        eval.update(&doc.scene);
        let at = |eval: &EvaluatedScene| -> Vec<f32> { eval.instances().iter().map(|c| c.world.w_axis.y).collect() };
        // The row is 0, 250, 500 cm high; Plain lifts every clone 100 cm and reddens it.
        assert_eq!(at(&eval), [100.0, 350.0, 600.0]);
        assert!(
            eval.instances()
                .iter()
                .all(|c| c.drawable.unwrap().color == [1.0, 0.0, 0.0])
        );
        let bounds = node(&eval, cloner).bounds.unwrap();
        assert_eq!(bounds.max.y, 700.0, "bounds follow the moved clones");

        // A sphere falloff around the origin reaches only the first clone.
        plain.strength = 0.5;
        doc.scene.get_mut(effector).unwrap().data.kind = ObjectKind::PlainEffector {
            effector: plain,
            fields: Falloff {
                shape: FalloffShape::Sphere,
                size: Vec3::splat(200.0),
                soft: 0.0,
            }
            .to_fields(),
        };
        eval.update(&doc.scene);
        assert_eq!(at(&eval), [50.0, 250.0, 500.0]);
        let colour = eval.instances()[0].drawable.unwrap().color;
        assert_eq!(colour, [0.5, 0.0, 0.5], "half way to red");
        assert_eq!(eval.instances()[1].drawable.unwrap().color, [0.0, 0.0, 1.0]);

        // Switched off, it does nothing.
        doc.scene.get_mut(effector).unwrap().data.enabled = false;
        eval.update(&doc.scene);
        assert_eq!(at(&eval), [0.0, 250.0, 500.0]);

        // A Random effector varies each clone, the same way every time.
        doc.scene.get_mut(effector).unwrap().data.kind = ObjectKindTag::RandomEffector.default_kind();
        doc.scene.get_mut(effector).unwrap().data.enabled = true;
        eval.update(&doc.scene);
        let moved: Vec<Vec3> = eval.instances().iter().map(|c| c.world.w_axis.truncate()).collect();
        let offsets = [moved[0], moved[1] - Vec3::Y * 250.0, moved[2] - Vec3::Y * 500.0];
        assert!(
            offsets
                .iter()
                .all(|o| o.abs().max_element() <= 50.0 && *o != Vec3::ZERO),
            "{offsets:?}"
        );
        assert_ne!(offsets[0], offsets[1]);
        doc.scene.get_mut(cloner).unwrap().data.transform.position.x = 0.0;
        eval.update(&doc.scene);
        let again: Vec<Vec3> = eval.instances().iter().map(|c| c.world.w_axis.truncate()).collect();
        assert_eq!(again, moved, "repeatable");
    }

    #[test]
    fn overrides_place_objects_and_their_children_follow() {
        let mut doc = Document::new("overrides");
        let parent = doc
            .scene
            .insert(Node::new("Parent", ObjectKindTag::Cube.default_kind()).with_position(Vec3::Y * 100.0));
        let child = doc
            .scene
            .insert_child(
                parent,
                Node::new("Child", ObjectKindTag::Sphere.default_kind()).with_position(Vec3::X * 50.0),
            )
            .unwrap();
        let other = doc.scene.insert(Node::new("Other", ObjectKindTag::Cube.default_kind()));
        let mut eval = EvaluatedScene::new();
        eval.update(&doc.scene);
        let mut overrides = crate::Overrides::default();
        let turned = Mat4::from_rotation_translation(
            Quat::from_rotation_y(std::f32::consts::FRAC_PI_2),
            Vec3::new(0.0, 20.0, 0.0),
        );
        overrides.set(parent, turned);
        eval.set_overrides(&overrides);
        assert!(eval.update(&doc.scene), "new overrides re-evaluate");
        assert_eq!(node(&eval, parent).world, turned);
        // The child keeps its place relative to its parent: turned a quarter about Y.
        let at = node(&eval, child).world.w_axis.truncate();
        assert!(at.abs_diff_eq(Vec3::new(0.0, 20.0, -50.0), 1e-4), "{at}");
        assert_eq!(node(&eval, other).world, Mat4::IDENTITY, "others untouched");
        eval.set_overrides(&overrides);
        assert!(!eval.update(&doc.scene), "the same overrides change nothing");
        eval.set_overrides(&crate::Overrides::default());
        eval.update(&doc.scene);
        assert_eq!(
            node(&eval, parent).world.w_axis.y,
            100.0,
            "back to the animation's place"
        );
    }

    #[test]
    fn clone_overrides_move_a_clones_parts_and_the_cloners_bounds() {
        let mut doc = Document::new("clones");
        let cloner = doc.scene.insert(Node::new("Cloner", linear(3, Vec3::X * 100.0)));
        let group = doc
            .scene
            .insert_child(cloner, Node::new("Group", ObjectKind::Null))
            .unwrap();
        for y in [0.0, 50.0] {
            doc.scene
                .insert_child(
                    group,
                    Node::new("Cube", ObjectKindTag::Cube.default_kind()).with_position(Vec3::Y * y),
                )
                .unwrap();
        }
        let mut eval = EvaluatedScene::new();
        let mut overrides = crate::Overrides::default();
        overrides.set_clone(cloner, 1, Mat4::from_translation(Vec3::Y * -300.0));
        eval.set_overrides(&overrides);
        eval.update(&doc.scene);
        let heights: Vec<(u32, f32)> = eval.instances().iter().map(|c| (c.index, c.world.w_axis.y)).collect();
        assert_eq!(
            heights,
            [(0, 0.0), (0, 50.0), (1, -300.0), (1, -250.0), (2, 0.0), (2, 50.0)]
        );
        assert_eq!(
            node(&eval, cloner).bounds.unwrap().min.y,
            -400.0,
            "the bounds follow the moved clone"
        );
    }

    #[test]
    fn the_topmost_visible_sky_or_environment_surrounds_the_scene() {
        use grid4d_scene::{Environment, Sky};
        let mut doc = Document::new("surround");
        let group = doc.scene.insert(Node::new("Group", ObjectKind::Null));
        let environment = doc
            .scene
            .insert_child(
                group,
                Node::new("Environment", ObjectKind::Environment(Environment::default()))
                    .with_transform(grid4d_scene::Transform::default().with_rotation_deg(Vec3::new(90.0, 0.0, 0.0))),
            )
            .unwrap();
        let sky = doc.scene.insert(Node::new("Sky", ObjectKind::Sky(Sky::default())));
        let mut eval = EvaluatedScene::new();
        eval.update(&doc.scene);
        let found = eval.environment().unwrap();
        assert_eq!(found.id, environment, "the first in the Object Manager");
        let crate::Surround::Picture(picture) = found.surround else {
            panic!("a picture")
        };
        // The object's turn turns the picture: its centre column (−Z) now
        // looks along −X.
        assert!((picture.direction(Vec2::new(0.5, 0.5)) - Vec3::NEG_X).length() < 1e-4);
        // Hidden (with its group), the next one.
        doc.scene.get_mut(group).unwrap().data.visible_in_editor = false;
        eval.update(&doc.scene);
        assert_eq!(eval.environment().map(|e| e.id), Some(sky));
        doc.scene.get_mut(sky).unwrap().data.enabled = false;
        eval.update(&doc.scene);
        assert_eq!(eval.environment(), None);
    }

    #[test]
    fn linked_lights_get_a_bit_and_objects_the_bits_of_lights_that_skip_them() {
        use grid4d_scene::{LinkMode, Linking};
        let mut doc = Document::new("links");
        let group = doc.scene.insert(Node::new("Group", ObjectKind::Null));
        let inside = doc
            .scene
            .insert_child(group, Node::new("Inside", ObjectKindTag::Cube.default_kind()))
            .unwrap();
        let outside = doc
            .scene
            .insert(Node::new("Outside", ObjectKindTag::Cube.default_kind()));
        let light = |linking: Linking| {
            let mut kind = ObjectKind::light([1.0; 3], 1.0);
            if let ObjectKind::Light { linking: own, .. } = &mut kind {
                *own = linking;
            }
            Node::new("Light", kind)
        };
        doc.scene.insert(light(Linking::default()));
        doc.scene.insert(light(Linking {
            mode: LinkMode::Exclude,
            objects: vec![group],
        }));
        doc.scene.insert(light(Linking {
            mode: LinkMode::Include,
            objects: vec![group],
        }));
        let mut eval = EvaluatedScene::new();
        eval.update(&doc.scene);
        let links: Vec<_> = eval.lights().iter().map(|l| l.link).collect();
        assert_eq!(links, [None, Some(0), Some(1)], "only linked lights get a bit");
        let unlit = |id| eval.nodes().iter().find(|n| n.id == id).unwrap().unlit;
        assert_eq!(unlit(inside), 0b01, "the excluding light skips the group's child");
        assert_eq!(unlit(outside), 0b10, "the including light lights only the group");
    }

    /// A Boolean (Subtract by default) of a cube and a sphere over its
    /// corner, with a third child. Returns (doc, boolean, cube, sphere, third).
    fn boolean_scene() -> (Document, NodeId, NodeId, NodeId, NodeId) {
        let mut doc = Document::new("boolean");
        let boolean = doc
            .scene
            .insert(Node::new("Boolean", ObjectKindTag::Boolean.default_kind()));
        let cube = doc
            .scene
            .insert_child(boolean, Node::new("Cube", ObjectKindTag::Cube.default_kind()))
            .unwrap();
        let mut sphere = Node::new("Sphere", ObjectKindTag::Sphere.default_kind());
        sphere.data.transform.position = Vec3::splat(100.0);
        let sphere = doc.scene.insert_child(boolean, sphere).unwrap();
        let third = doc
            .scene
            .insert_child(boolean, Node::new("Third", ObjectKindTag::Cone.default_kind()))
            .unwrap();
        (doc, boolean, cube, sphere, third)
    }

    #[test]
    fn a_boolean_cuts_its_first_child_by_its_second_and_hides_both() {
        let (doc, boolean, cube, sphere, third) = boolean_scene();
        let mut eval = EvaluatedScene::new();
        eval.update(&doc.scene);
        let result = result_of(&eval, boolean);
        let mesh = result.mesh();
        assert!(grid4d_geom::boolean::is_closed(mesh));
        let cube_volume =
            grid4d_geom::boolean::volume(&crate::editable_mesh(&ObjectKindTag::Cube.default_kind()).unwrap());
        let volume = grid4d_geom::boolean::volume(mesh);
        assert!(
            volume > 0.5 * cube_volume && volume < 0.99 * cube_volume,
            "{volume} of {cube_volume}"
        );
        for input in [cube, sphere] {
            let shown = node(&eval, input);
            assert_eq!(
                (shown.drawable, shown.pick),
                (None, PickShape::None),
                "an input is not drawn"
            );
        }
        assert!(node(&eval, third).drawable.is_some(), "a third child is drawn as it is");
        assert_eq!(eval.generator_note(boolean), None);
        assert!(mesh.uvs().is_some(), "the inputs' UVs carried");
        let built = crate::generator_built(&doc.scene, boolean, 0.0).unwrap();
        assert_eq!(built.mesh, *mesh);
        assert!(!built.cut_edges.is_empty());
    }

    #[test]
    fn a_boolean_with_one_child_shows_it_and_says_why() {
        let (mut doc, boolean, _, sphere, third) = boolean_scene();
        for id in [sphere, third] {
            doc.scene.detach(id).unwrap();
        }
        let mut eval = EvaluatedScene::new();
        eval.update(&doc.scene);
        assert_eq!(result_of(&eval, boolean).mesh().face_count(), 6, "the cube as it is");
        assert_eq!(eval.generator_note(boolean), Some(GeneratorNote::MissingInput));
        assert_eq!(eval.generator_notes().count(), 1);
    }

    #[test]
    fn a_boolean_takes_another_generators_result() {
        let (mut doc, boolean, cube, _, _) = boolean_scene();
        // The cube moves into an inner Boolean (Union with a second cube).
        let inner = doc.scene.insert_child(
            boolean,
            Node::new(
                "Inner",
                ObjectKind::Boolean(grid4d_scene::Boolean {
                    mode: grid4d_scene::BooleanMode::Union,
                    ..grid4d_scene::Boolean::default()
                }),
            ),
        );
        let inner = inner.unwrap();
        doc.scene.reparent_at(inner, Some(boolean), 0, false).unwrap();
        doc.scene.reparent(cube, Some(inner), false).unwrap();
        let mut other = Node::new("Other", ObjectKindTag::Cube.default_kind());
        other.data.transform.position = Vec3::new(-150.0, 0.0, 0.0);
        doc.scene.insert_child(inner, other).unwrap();
        let mut eval = EvaluatedScene::new();
        eval.update(&doc.scene);
        let mesh = result_of(&eval, boolean);
        assert!(grid4d_geom::boolean::is_closed(mesh.mesh()));
        let volume = grid4d_geom::boolean::volume(mesh.mesh());
        let cube_volume = 200.0f64.powi(3);
        assert!(volume > cube_volume, "the union of two cubes, cut: {volume}");
        assert_eq!(node(&eval, inner).drawable, None, "the inner Boolean is an input");
    }

    #[test]
    fn a_slow_boolean_keeps_its_result_while_something_is_dragged() {
        let (mut doc, boolean, _, sphere, _) = boolean_scene();
        let mut eval = EvaluatedScene::new();
        eval.update(&doc.scene);
        let before = result_of(&eval, boolean).id();
        // As if its last rebuild had been slow.
        eval.generated.get_mut(&boolean).unwrap().took = SLOW_REBUILD * 2;
        eval.set_deferring(true);
        doc.scene.get_mut(sphere).unwrap().data.transform.position.x += 20.0;
        eval.update(&doc.scene);
        assert_eq!(result_of(&eval, boolean).id(), before, "kept during the drag");
        assert!(eval.is_stale());
        // Released: rebuilt without any change to the document.
        eval.set_deferring(false);
        assert!(eval.update(&doc.scene), "the release re-evaluates");
        assert_ne!(result_of(&eval, boolean).id(), before);
        assert!(!eval.is_stale());
        // A fast one is never kept (however busy the machine is now).
        eval.generated.get_mut(&boolean).unwrap().took = Duration::ZERO;
        eval.set_deferring(true);
        doc.scene.get_mut(sphere).unwrap().data.transform.position.x += 20.0;
        let fast = result_of(&eval, boolean).id();
        eval.update(&doc.scene);
        assert_ne!(result_of(&eval, boolean).id(), fast);
    }

    #[test]
    fn a_symmetry_shows_its_children_and_their_mirror_welded() {
        let mut doc = Document::new("symmetry");
        let symmetry = doc
            .scene
            .insert(Node::new("Symmetry", ObjectKindTag::Symmetry.default_kind()));
        // The half of a box with x ≥ 0, open at the plane.
        let cube = grid4d_geom::primitives::cube(Vec3::splat(200.0), [2, 1, 1]);
        let half = cube.with_faces_where(|f| cube.face_center(f).x > 0.0);
        let half = doc
            .scene
            .insert_child(symmetry, Node::new("Half", ObjectKind::polygon(MeshHandle::new(half))))
            .unwrap();
        let mut eval = EvaluatedScene::new();
        eval.update(&doc.scene);
        let whole = result_of(&eval, symmetry);
        assert_eq!(whole.mesh().face_count(), 2 * half_faces(&half_of(&doc, half)));
        assert!(grid4d_geom::boolean::is_closed(whole.mesh()), "welded at the plane");
        let shown = node(&eval, half);
        assert_eq!(
            (shown.drawable, shown.pick),
            (None, PickShape::None),
            "the half is not drawn"
        );
        assert!(eval.polygon(half).is_some(), "and edited in component modes");
        assert!((grid4d_geom::boolean::volume(whole.mesh()) - 200.0f64.powi(3)).abs() < 1.0);
    }

    fn half_of(doc: &Document, id: NodeId) -> grid4d_geom::PolyMesh {
        let ObjectKind::Polygon { mesh, .. } = &doc.scene.get(id).unwrap().data.kind else {
            panic!("a polygon object")
        };
        mesh.mesh().clone()
    }

    fn half_faces(mesh: &grid4d_geom::PolyMesh) -> usize {
        mesh.face_count()
    }

    #[test]
    fn a_join_merges_its_children_into_one_welded_mesh() {
        let mut doc = Document::new("join");
        let join = doc.scene.insert(Node::new("Join", ObjectKindTag::Join.default_kind()));
        let a = doc
            .scene
            .insert_child(join, Node::new("A", ObjectKindTag::Cube.default_kind()))
            .unwrap();
        // A second cube touching the first face to face.
        let mut touching = Node::new("B", ObjectKindTag::Cube.default_kind());
        touching.data.transform.position.x = 200.0;
        let b = doc.scene.insert_child(join, touching).unwrap();
        let mut eval = EvaluatedScene::new();
        eval.update(&doc.scene);
        let joined = result_of(&eval, join);
        assert_eq!(joined.mesh().face_count(), 12);
        assert_eq!(joined.mesh().point_count(), 12, "the four shared points welded");
        for child in [a, b] {
            assert_eq!(node(&eval, child).drawable, None, "the children are not drawn");
        }
        // Not welded: sixteen points.
        if let ObjectKind::Join(settings) = &mut doc.scene.get_mut(join).unwrap().data.kind {
            settings.weld = false;
        }
        eval.update(&doc.scene);
        assert_eq!(result_of(&eval, join).mesh().point_count(), 16);
        // A Subdivision Surface over the Join smooths the whole.
        let sds = doc.scene.insert(Node::new(
            "Subdivision Surface",
            ObjectKindTag::SubdivisionSurface.default_kind(),
        ));
        doc.scene.reparent(join, Some(sds), false).unwrap();
        eval.update(&doc.scene);
        assert!(result_of(&eval, sds).mesh().face_count() > 12 * 4);
    }

    #[test]
    fn an_instance_shows_its_reference_again_without_a_copy() {
        let mut doc = Document::new("instance");
        let group = doc.scene.insert(Node::new("Group", ObjectKind::Null));
        let sphere = doc
            .scene
            .insert_child(group, Node::new("Sphere", ObjectKindTag::Sphere.default_kind()))
            .unwrap();
        let mut moved = Node::new("Cube", ObjectKindTag::Cube.default_kind());
        moved.data.transform.position.y = 300.0;
        doc.scene.insert_child(group, moved).unwrap();
        let mut instance = Node::new("Instance", ObjectKind::Instance { reference: Some(group) });
        instance.data.transform.position.x = 500.0;
        let instance = doc.scene.insert(instance);
        let mut eval = EvaluatedScene::new();
        eval.update(&doc.scene);
        let copies: Vec<&EvaluatedInstance> = eval.instances().iter().filter(|c| c.owner == instance).collect();
        assert_eq!(copies.len(), 2, "the sphere and the cube");
        let of_sphere = copies.iter().find(|c| c.source == sphere).unwrap();
        assert_eq!(of_sphere.world.w_axis.truncate(), Vec3::new(500.0, 0.0, 0.0));
        assert_eq!(of_sphere.drawable, node(&eval, sphere).drawable, "the same mesh key");
        assert!(
            node(&eval, sphere).drawable.is_some(),
            "the reference itself still shows"
        );

        // An Instance of an Instance follows the chain.
        let mut second = Node::new(
            "Instance.1",
            ObjectKind::Instance {
                reference: Some(instance),
            },
        );
        second.data.transform.position.z = 400.0;
        let second = doc.scene.insert(second);
        eval.update(&doc.scene);
        let chained: Vec<_> = eval.instances().iter().filter(|c| c.owner == second).collect();
        assert_eq!(chained.len(), 2);
        // Its placement replaces the first Instance's, which replaced the group's.
        assert!(
            chained
                .iter()
                .any(|c| c.world.w_axis.truncate() == Vec3::new(0.0, 0.0, 400.0))
        );

        // Cycles show nothing: an Instance of its own parent, two of each other.
        let looped = doc
            .scene
            .insert_child(
                group,
                Node::new("Looped", ObjectKind::Instance { reference: Some(group) }),
            )
            .unwrap();
        if let ObjectKind::Instance { reference } = &mut doc.scene.get_mut(instance).unwrap().data.kind {
            *reference = Some(second);
        }
        eval.update(&doc.scene);
        for id in [looped, instance, second] {
            assert!(eval.instances().iter().all(|c| c.owner != id), "{id:?} shows nothing");
        }
        // A deleted reference shows nothing either.
        if let ObjectKind::Instance { reference } = &mut doc.scene.get_mut(instance).unwrap().data.kind {
            *reference = Some(sphere);
        }
        doc.scene.detach(sphere).unwrap();
        eval.update(&doc.scene);
        assert!(eval.instances().iter().all(|c| c.owner != instance));
    }

    #[test]
    fn an_instance_with_its_own_material_covers_its_copies() {
        let mut doc = Document::new("instance");
        let mut material = grid4d_scene::Material::new("Red");
        material.color = [1.0, 0.0, 0.0];
        let red = doc.scene.materials_mut().insert(material);
        let sphere = doc
            .scene
            .insert(Node::new("Sphere", ObjectKindTag::Sphere.default_kind()));
        let mut instance = Node::new(
            "Instance",
            ObjectKind::Instance {
                reference: Some(sphere),
            },
        );
        instance.data.tags = vec![Tag::Material(grid4d_scene::MaterialTag::new(Some(red)))];
        let instance = doc.scene.insert(instance);
        let mut eval = EvaluatedScene::new();
        eval.update(&doc.scene);
        let copy = eval.instances().iter().find(|c| c.owner == instance).unwrap();
        assert_eq!(copy.drawable.unwrap().color, [1.0, 0.0, 0.0]);
        assert_ne!(node(&eval, sphere).drawable.unwrap().color, [1.0, 0.0, 0.0]);
    }

    /// An Extrude over a Spline Boolean subtracting a circle of radius 50
    /// from a 400 × 200 rectangle. Returns (doc, extrude, boolean, circle).
    fn plate_scene() -> (Document, NodeId, NodeId, NodeId) {
        use grid4d_geom::spline_boolean::SplineBooleanMode;
        let mut doc = Document::new("plate");
        let extrude = doc
            .scene
            .insert(Node::new("Extrude", ObjectKindTag::Extrude.default_kind()));
        let mut kind = ObjectKindTag::SplineBoolean.default_kind();
        if let ObjectKind::SplineBoolean(settings) = &mut kind {
            settings.mode = SplineBooleanMode::Subtract;
        }
        let boolean = doc
            .scene
            .insert_child(extrude, Node::new("Spline Boolean", kind))
            .unwrap();
        let mut rectangle = ObjectKindTag::Rectangle.default_kind();
        rectangle.set_param(grid4d_scene::ObjectParam::Width, 400.0);
        rectangle.set_param(grid4d_scene::ObjectParam::Height, 200.0);
        doc.scene
            .insert_child(boolean, Node::new("Rectangle", rectangle))
            .unwrap();
        let mut circle = ObjectKindTag::Circle.default_kind();
        circle.set_param(grid4d_scene::ObjectParam::Radius, 50.0);
        let circle = doc.scene.insert_child(boolean, Node::new("Circle", circle)).unwrap();
        (doc, extrude, boolean, circle)
    }

    #[test]
    fn a_spline_boolean_shows_a_curve_and_feeds_an_extrude() {
        use grid4d_geom::spline::SplinePlane;
        let (mut doc, extrude, boolean, circle) = plate_scene();
        let mut eval = EvaluatedScene::new();
        eval.update(&doc.scene);
        let PickShape::Curve(curve) = node(&eval, boolean).pick else {
            panic!("a curve")
        };
        assert!(matches!(node(&eval, boolean).drawable.map(|d| d.key), Some(MeshKey::Curve(id)) if id == curve));
        let polyline = eval.curve(curve).unwrap().polyline().clone();
        assert_eq!(polyline.segments.len(), 2, "an outline and a hole");
        let area = grid4d_geom::spline_boolean::polyline_area(&polyline, SplinePlane::XY);
        let wanted = 80_000.0 - std::f64::consts::PI * 2500.0;
        assert!((area - wanted).abs() < wanted * 0.01, "{area}");
        assert!(node(&eval, boolean).bounds.is_some(), "framed by its curve");
        assert_eq!(
            (node(&eval, circle).drawable, node(&eval, circle).pick),
            (None, PickShape::None),
            "its splines are replaced by its curve"
        );
        assert_eq!(crate::generator_curve(&doc.scene, boolean, 0.0).unwrap(), polyline);
        // The Extrude above makes a closed plate with a round hole.
        let plate = result_of(&eval, extrude);
        assert!(grid4d_geom::boolean::is_closed(plate.mesh()));
        let volume = grid4d_geom::boolean::volume(plate.mesh()).abs();
        assert!((volume - area * 20.0).abs() < 1.0, "{volume}");
        // Moving the circle updates both in the same update; idle updates
        // keep both.
        assert!(!eval.update(&doc.scene));
        doc.scene.get_mut(circle).unwrap().data.transform.position.x = 100.0;
        eval.update(&doc.scene);
        assert_ne!(node(&eval, boolean).pick, PickShape::Curve(curve));
        assert_ne!(result_of(&eval, extrude).id(), plate.id());
        // Disabled, it is a group: its splines show as they are.
        doc.scene.get_mut(boolean).unwrap().data.enabled = false;
        eval.update(&doc.scene);
        assert!(matches!(node(&eval, circle).pick, PickShape::Curve(_)));
    }

    #[test]
    fn spline_generators_read_a_nested_spline_boolean() {
        use grid4d_geom::spline_boolean::SplineBooleanMode;
        // A Lathe of a Spline Boolean of a Spline Boolean of two rectangles.
        let mut doc = Document::new("nested");
        let lathe = doc
            .scene
            .insert(Node::new("Lathe", ObjectKindTag::Lathe.default_kind()));
        let outer = doc
            .scene
            .insert_child(lathe, Node::new("Outer", ObjectKindTag::SplineBoolean.default_kind()))
            .unwrap();
        let mut kind = ObjectKindTag::SplineBoolean.default_kind();
        if let ObjectKind::SplineBoolean(settings) = &mut kind {
            settings.mode = SplineBooleanMode::Union;
        }
        let inner = doc.scene.insert_child(outer, Node::new("Inner", kind)).unwrap();
        for x in [150.0, 200.0] {
            let mut rectangle = Node::new("Rectangle", ObjectKindTag::Rectangle.default_kind());
            rectangle.data.kind.set_param(grid4d_scene::ObjectParam::Width, 100.0);
            rectangle.data.kind.set_param(grid4d_scene::ObjectParam::Height, 100.0);
            rectangle.data.transform.position.x = x;
            doc.scene.insert_child(inner, rectangle).unwrap();
        }
        let mut eval = EvaluatedScene::new();
        eval.update(&doc.scene);
        let ring = result_of(&eval, lathe);
        assert!(ring.mesh().face_count() > 0, "the Lathe turns the nested curve");
        let inner_curve = crate::generator_curve(&doc.scene, inner, 0.0).unwrap();
        assert_eq!(inner_curve.segments.len(), 1, "the two rectangles united");
        assert!(matches!(node(&eval, outer).pick, PickShape::Curve(_)));
        assert_eq!(node(&eval, inner).drawable, None, "the inner one is the outer's input");
    }

    #[test]
    fn a_reduce_replays_its_order_when_only_keep_changes() {
        let mut doc = Document::new("reduce");
        let reduce = doc
            .scene
            .insert(Node::new("Reduce", ObjectKindTag::Reduce.default_kind()));
        let sphere = doc
            .scene
            .insert_child(reduce, Node::new("Sphere", ObjectKindTag::Sphere.default_kind()))
            .unwrap();
        let mut eval = EvaluatedScene::new();
        eval.update(&doc.scene);
        let half = result_of(&eval, reduce);
        let orders = eval.generated[&reduce].orders.clone().unwrap();
        let total = orders[0].triangle_count() as f64;
        assert!((half.mesh().face_count() as f64 - total * 0.5).abs() <= total * 0.01);
        assert_eq!(node(&eval, sphere).drawable, None, "the input is not drawn");
        // Keep changed: the same order replayed, fewer triangles.
        doc.scene
            .get_mut(reduce)
            .unwrap()
            .data
            .kind
            .set_param(grid4d_scene::ObjectParam::Keep, 0.1);
        eval.update(&doc.scene);
        assert!(std::sync::Arc::ptr_eq(
            &orders,
            eval.generated[&reduce].orders.as_ref().unwrap()
        ));
        let tenth = result_of(&eval, reduce);
        assert!((tenth.mesh().face_count() as f64 - total * 0.1).abs() <= total * 0.01);
        assert_eq!(crate::generator_mesh(&doc.scene, reduce, 0.0).unwrap(), *tenth.mesh());
        // Idle: nothing; a constraint changed: a new order.
        assert!(!eval.update(&doc.scene));
        if let ObjectKind::Reduce(settings) = &mut doc.scene.get_mut(reduce).unwrap().data.kind {
            settings.keep_seams = false;
        }
        eval.update(&doc.scene);
        assert!(!std::sync::Arc::ptr_eq(
            &orders,
            eval.generated[&reduce].orders.as_ref().unwrap()
        ));
    }

    #[test]
    fn a_reduce_takes_its_children_together_or_apart() {
        let mut doc = Document::new("apart");
        let mut kind = ObjectKindTag::Reduce.default_kind();
        kind.set_param(grid4d_scene::ObjectParam::Keep, 0.3);
        let reduce = doc.scene.insert(Node::new("Reduce", kind));
        for (k, segments) in [(0.0, 24u32), (300.0, 48)] {
            let mut sphere = Node::new(
                "Sphere",
                ObjectKind::Sphere {
                    radius: 100.0,
                    segments,
                },
            );
            sphere.data.transform.position.x = k;
            doc.scene.insert_child(reduce, sphere).unwrap();
        }
        let mut eval = EvaluatedScene::new();
        eval.update(&doc.scene);
        assert_eq!(eval.generated[&reduce].orders.as_ref().unwrap().len(), 1, "one mesh");
        if let ObjectKind::Reduce(settings) = &mut doc.scene.get_mut(reduce).unwrap().data.kind {
            settings.together = false;
        }
        eval.update(&doc.scene);
        let orders = eval.generated[&reduce].orders.clone().unwrap();
        assert_eq!(orders.len(), 2, "one order per child");
        let wanted: f64 = orders.iter().map(|o| (o.triangle_count() as f64 * 0.3).round()).sum();
        let got = result_of(&eval, reduce).mesh().face_count() as f64;
        assert!((got - wanted).abs() <= wanted * 0.02, "{got} of {wanted}");
    }

    #[test]
    fn creases_reach_the_subdivision_surface_and_hard_edges_split_the_shown_mesh() {
        let mut doc = Document::new("creases");
        let sds = doc.scene.insert(Node::new(
            "Subdivision Surface",
            ObjectKindTag::SubdivisionSurface.default_kind(),
        ));
        let cube = grid4d_geom::primitives::cube(Vec3::splat(200.0), [1, 1, 1]);
        let corners = cube.corner_count();
        let mut state = grid4d_scene::ComponentState::default();
        state
            .creases
            .extend((0..corners).map(|c| (u32::try_from(c).unwrap(), 100u8)));
        let cage = doc
            .scene
            .insert_child(
                sds,
                Node::new(
                    "Cage",
                    ObjectKind::Polygon {
                        mesh: MeshHandle::new(cube.clone()),
                        components: Components::new(state),
                    },
                ),
            )
            .unwrap();
        let mut eval = EvaluatedScene::new();
        eval.update(&doc.scene);
        let smooth = result_of(&eval, sds);
        let reach = smooth
            .mesh()
            .points()
            .iter()
            .map(|p| p.x + p.y + p.z)
            .fold(f32::MIN, f32::max);
        assert!(
            (reach - 300.0).abs() < 1e-3,
            "fully creased: the corners stay ({reach})"
        );
        // A polygon object with a loop of hard edges is drawn split there.
        let topology = grid4d_geom::Topology::build(&cube);
        let mut hard = grid4d_scene::ComponentState::default();
        hard.hard.extend(cube.corner_range(0));
        let _ = topology;
        let object = doc.scene.insert(Node::new(
            "Hard",
            ObjectKind::Polygon {
                mesh: MeshHandle::new(cube.clone()),
                components: Components::new(hard),
            },
        ));
        eval.update(&doc.scene);
        let shown = result_of(&eval, object);
        assert_eq!(
            shown.mesh().point_count(),
            cube.point_count() + 4,
            "points doubled along the loop"
        );
        assert_eq!(
            eval.polygon(object).unwrap().1.mesh().point_count(),
            cube.point_count(),
            "edited as it is"
        );
        let _ = cage;
    }
}
