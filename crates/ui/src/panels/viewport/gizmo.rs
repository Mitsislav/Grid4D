//! Move / Scale / Rotate manipulator for the active object — or, in a component
//! mode, for the selected points, edges or polygons of the active polygon object.
//!
//! All gizmo geometry is computed on the CPU in screen space and drawn with the
//! egui painter as an overlay, so it is always on top and resolution-independent.

use std::f32::consts::{PI, TAU};

use egui::{Color32, CornerRadius, PointerButton, Pos2, Rect, Response, Shape, Stroke, Ui, Vec2};
use glam::{Mat3, Mat4, Quat, Vec3};
use grid4d_eval::EvaluatedScene;
use grid4d_geom::{
    BitSet, Component, Topology, selection,
    soft::{SoftScratch, SoftSelection, soft_weights},
};
use grid4d_render::OrbitCamera;
use grid4d_scene::{MeshHandle, NodeData, NodeId, ObjectKind, Scene, SceneEdit, SplineHandle, Tags};

use super::{
    project,
    snapping::{Snapper, generators_above},
};
use crate::i18n::key;
use crate::{CommandQueue, EditorCommand, EditorState, Tool, keys::Keying, theme::view_palette as p};

/// On-screen length of the axis handles, in points.
const HANDLE_PX: f32 = 90.0;
const RING_SEGMENTS: usize = 64;
const PICK_TOLERANCE: f32 = 8.0;

/// What the gizmo transforms.
#[derive(Clone, Copy, Debug, PartialEq)]
enum Target {
    /// The active object's transform.
    Object,
    /// The selected components of the active polygon object (`world`: its
    /// world matrix); the gizmo sits at the centre of their points.
    Components { component: Component, world: Mat4 },
}

/// Screen-space description of the gizmo for the current frame.
pub(super) struct GizmoGeometry {
    node: NodeId,
    tool: Tool,
    target: Target,
    /// World position of the gizmo's centre (the pivot).
    pub(super) origin: Vec3,
    origin_px: Pos2,
    /// World-space unit axes the handles follow.
    axes: [Vec3; 3],
    /// World length of a handle (so that it is `HANDLE_PX` long on screen).
    length: f32,
    ends_px: [Option<Pos2>; 3],
    rings: [Option<[Pos2; RING_SEGMENTS]>; 3],
    /// Whether each axis points towards the camera (flips rotation direction).
    toward_camera: [bool; 3],
    enabled: [bool; 3],
    parent_world: Mat4,
    /// The deformed mesh a Point Offsets deformer edits (see [`Self::new`]).
    shown: Option<MeshHandle>,
}

/// Where an object is shown when it or an object above it rides a path (its
/// own transform does not say): see [`Placed::of`].
#[derive(Clone, Copy, Debug)]
pub(super) struct Placed {
    pub(super) world: Mat4,
    pub(super) parent_world: Mat4,
    /// The object's own Along Path tag places it, and turns it along the path.
    pub(super) on_path: bool,
    pub(super) turned: bool,
}

impl Placed {
    /// `None` when no path moves `id`.
    pub(super) fn of(evaluated: &EvaluatedScene, scene: &Scene, id: NodeId, frame: f64) -> Option<Self> {
        let mut chain = std::iter::successors(Some(id), |&at| scene.get(at)?.parent());
        if !chain.any(|at| evaluated.on_path(at)) {
            return None;
        }
        let world_of = |id| evaluated.nodes().iter().find(|n| n.id == id).map(|n| n.world);
        let node = scene.get(id)?;
        let on_path = evaluated.on_path(id);
        let parent_world = node.parent().and_then(world_of).unwrap_or(Mat4::IDENTITY);
        // Its own transform as the document has it now (a drag may just have
        // changed it), under the parent where the path put that.
        let own = scene.parent_world_matrix_at(id, frame).inverse() * scene.world_matrix_at(id, frame);
        Some(Self {
            world: world_of(id).filter(|_| on_path).unwrap_or(parent_world * own),
            parent_world,
            on_path,
            turned: on_path && node.data.tags.along_path().is_some_and(|path| path.tangential),
        })
    }
}

impl GizmoGeometry {
    /// Builds the gizmo for the active object, if the active tool has one, where
    /// it is shown at `frame` (animation). In a component mode it works on the
    /// selected components (centred on them) and is absent when nothing is
    /// selected.
    /// `shown`: the active object's deformed mesh when a Point Offsets
    /// deformer edits it (its points are where the gizmo works).
    /// `placed`: where a path puts it, if one does.
    pub(super) fn new(
        scene: &Scene,
        shown: Option<&MeshHandle>,
        placed: Option<Placed>,
        editor: &EditorState,
        camera: &OrbitCamera,
        rect: Rect,
        frame: f64,
    ) -> Option<Self> {
        if !editor.tool.has_gizmo() {
            return None;
        }
        let id = editor.selection.active()?;
        let node = scene.get(id)?;
        // A Protection tag keeps the tool's channel of the object as it is; an
        // Along Path tag decides its place (and its turn).
        if editor.mode.component().is_none() {
            // A locked layer protects every channel.
            let protection = scene.protection(id);
            let locked = match editor.tool {
                Tool::Move => protection.position || placed.is_some_and(|p| p.on_path),
                Tool::Scale => protection.scale,
                Tool::Rotate => protection.rotation || placed.is_some_and(|p| p.turned),
                Tool::LiveSelection
                | Tool::RectangleSelection
                | Tool::LoopSelection
                | Tool::RingSelection
                | Tool::Extrude
                | Tool::Inset
                | Tool::LoopCut
                | Tool::LineCut
                | Tool::Bevel
                | Tool::Bridge
                | Tool::Weld
                | Tool::Pen
                | Tool::Slide
                | Tool::PlaneCut
                | Tool::PolygonPen
                | Tool::ExtrudeAlongSpline
                | Tool::Mirror
                | Tool::Array
                | Tool::Crease
                | Tool::Sculpt
                | Tool::Paint
                | Tool::Joint => false,
            };
            if locked {
                return None;
            }
        }

        let world = placed.map_or_else(|| scene.world_matrix_at(id, frame), |p| p.world);
        let (_, rotation, translation) = world.to_scale_rotation_translation();
        let (origin, target) = match editor.mode.component() {
            None => (translation, Target::Object),
            Some(component) => {
                let centre = match &node.data.kind {
                    ObjectKind::Polygon { mesh, components } => {
                        let points = selection::points_of(mesh.mesh(), components.selected().get(component), component);
                        centre_of(shown.unwrap_or(mesh), &points)?
                    }
                    // An editable spline's (or FFD's) points in Points mode: the selected ones.
                    kind if component == Component::Point && kind.points().is_some() => {
                        let (spline, components) = kind.points()?;
                        spline_centre(spline, &components.selected().points)?
                    }
                    _ => return None,
                };
                (world.transform_point3(centre), Target::Components { component, world })
            }
        };
        let use_world_axes = editor.world_coordinates && editor.tool != Tool::Scale;
        let axes = if use_world_axes {
            [Vec3::X, Vec3::Y, Vec3::Z]
        } else {
            [rotation * Vec3::X, rotation * Vec3::Y, rotation * Vec3::Z]
        };

        let view_proj = camera.view_projection(rect.aspect_ratio());
        let origin_px = project(&view_proj, rect, origin)?;
        let depth = (origin - camera.eye()).dot(camera.forward()).max(camera.near);
        let length = camera.world_units_per_pixel(depth, rect.height()) * HANDLE_PX;
        let to_eye = camera.eye() - origin;

        let ends_px = axes.map(|axis| project(&view_proj, rect, origin + axis * length));
        // Only the rotate tool draws and hit-tests the rings.
        let rings = if editor.tool == Tool::Rotate {
            std::array::from_fn(|i| {
                let (u, v) = (axes[(i + 1) % 3], axes[(i + 2) % 3]);
                let mut ring = [Pos2::ZERO; RING_SEGMENTS];
                for (k, point) in ring.iter_mut().enumerate() {
                    let a = TAU * k as f32 / RING_SEGMENTS as f32;
                    let world_point = origin + (u * a.cos() + v * a.sin()) * length * 0.85;
                    *point = project(&view_proj, rect, world_point)?;
                }
                Some(ring)
            })
        } else {
            [None; 3]
        };

        Some(Self {
            node: id,
            tool: editor.tool,
            target,
            origin,
            origin_px,
            axes,
            length,
            ends_px,
            rings,
            toward_camera: axes.map(|a| a.dot(to_eye) > 0.0),
            enabled: editor.axes,
            parent_world: placed.map_or_else(|| scene.parent_world_matrix_at(id, frame), |p| p.parent_world),
            shown: shown.cloned(),
        })
    }

    /// A point on the Move/Scale handle of `axis` and the handle's screen direction.
    #[cfg(test)]
    pub(super) fn handle_for_test(&self, axis: usize) -> Option<(Pos2, Vec2)> {
        let end = self.ends_px[axis]?;
        let along = end - self.origin_px;
        Some((self.origin_px + along * 0.6, along.normalized()))
    }

    /// The handle under `pointer`, if any.
    fn hit(&self, pointer: Pos2) -> Option<usize> {
        let mut best: Option<(f32, usize)> = None;
        for axis in 0..3 {
            if !self.enabled[axis] {
                continue;
            }
            let distance = match self.tool {
                Tool::Rotate => self.rings[axis].as_ref().map(|ring| polyline_distance(ring, pointer)),
                _ => self.ends_px[axis].map(|end| {
                    let start = self.origin_px + (end - self.origin_px) * 0.15;
                    segment_distance(start, end, pointer)
                }),
            };
            if let Some(d) = distance
                && d < PICK_TOLERANCE
                && best.is_none_or(|(bd, _)| d < bd)
            {
                best = Some((d, axis));
            }
        }
        best.map(|(_, axis)| axis)
    }

    pub(super) fn paint(&self, painter: &egui::Painter, hot: Option<usize>) {
        for axis in 0..3 {
            if !self.enabled[axis] {
                continue;
            }
            let color = if hot == Some(axis) {
                p().highlight
            } else {
                p().axis[axis]
            };
            let stroke = Stroke::new(2.2, color);
            match self.tool {
                Tool::Rotate => {
                    if let Some(ring) = &self.rings[axis] {
                        painter.add(Shape::closed_line(ring.to_vec(), stroke));
                    }
                }
                Tool::Move | Tool::Scale => {
                    let Some(end) = self.ends_px[axis] else { continue };
                    let dir = end - self.origin_px;
                    if dir.length() < 6.0 {
                        continue; // Axis points straight at the camera.
                    }
                    painter.line_segment([self.origin_px, end], stroke);
                    if self.tool == Tool::Move {
                        arrow_head(painter, end, dir.normalized(), 13.0, color);
                    } else {
                        painter.rect_filled(
                            Rect::from_center_size(end, Vec2::splat(9.0)),
                            CornerRadius::same(1),
                            color,
                        );
                    }
                }
                Tool::LiveSelection
                | Tool::RectangleSelection
                | Tool::LoopSelection
                | Tool::RingSelection
                | Tool::Extrude
                | Tool::Inset
                | Tool::LoopCut
                | Tool::LineCut
                | Tool::Bevel
                | Tool::Bridge
                | Tool::Weld
                | Tool::Pen
                | Tool::Slide
                | Tool::PlaneCut
                | Tool::PolygonPen
                | Tool::ExtrudeAlongSpline
                | Tool::Mirror
                | Tool::Array
                | Tool::Crease
                | Tool::Sculpt
                | Tool::Paint
                | Tool::Joint => {}
            }
        }
        painter.circle_filled(self.origin_px, 3.5, p().text_strong);
        painter.circle_stroke(self.origin_px, 3.5, Stroke::new(1.0, Color32::from_black_alpha(160)));
    }
}

#[derive(Debug, Clone)]
struct Drag {
    node: NodeId,
    /// The node the drag changes: `node`, or its Point Offsets deformer.
    written: NodeId,
    axis: usize,
    last_pointer: Pos2,
    /// The node's data when the drag started: the whole drag is one undo step.
    before: NodeData,
    label: &'static str,
    /// For a component transform: the points it moves.
    points: Option<PointEdit>,
    /// World position of the gizmo's centre when the drag started.
    start: Vec3,
    /// Move of an object: the world offset so far, before snapping.
    free: Vec3,
    /// What moves with the drag besides the dragged element (snapping ignores it).
    skip: Vec<NodeId>,
}

/// What a point edit changes: a polygon object's mesh or a spline's curve, as
/// it was when the edit started.
#[derive(Debug, Clone)]
enum Original {
    Mesh(MeshHandle),
    Spline(SplineHandle),
    /// A Point Offsets deformer's offsets: the deformed mesh as shown (its
    /// points are edited), the offsets and strength when the edit started,
    /// and the deformer written.
    Offsets {
        shown: MeshHandle,
        base: std::sync::Arc<[Vec3]>,
        strength: f32,
        deformer: NodeId,
    },
}

/// A transform of some of a polygon object's (or editable spline's) points,
/// accumulated over a drag and applied to the points as they were when it
/// started — so nothing drifts, and each frame writes a new mesh (new `MeshId`)
/// or spline whose selection is untouched. A spline's moved points take their
/// tangents along (turned and scaled with them).
#[derive(Debug, Clone)]
pub(super) struct PointEdit {
    original: Original,
    points: Vec<u32>,
    /// How much each of `points` follows (1 for the selection; less around
    /// it with soft selection).
    weights: Vec<f32>,
    /// The object's world matrix (unchanged by the edit).
    world: Mat4,
    /// World position the edit scales and rotates around.
    pub(super) pivot: Vec3,
    /// So far: world translation, scale factor, rotation angle.
    pub(super) moved: Vec3,
    factor: f32,
    pub(super) angle: f32,
    /// The translation before snapping (`moved` is where snapping put it).
    pub(super) free: Vec3,
    /// The edited points, for snapping to leave out.
    pub(super) moving: BitSet,
}

impl PointEdit {
    /// An edit of `points` of `mesh` (object world matrix `world`) around `pivot`.
    pub(super) fn new(mesh: &MeshHandle, points: &BitSet, world: Mat4, pivot: Vec3) -> Self {
        Self::of(Original::Mesh(mesh.clone()), points, world, pivot)
    }

    /// An edit of `points` of `shown` (an object's deformed mesh) written as
    /// the offsets of Point Offsets deformer `deformer`.
    pub(super) fn offsets(
        shown: &MeshHandle,
        (deformer, settings): (NodeId, &grid4d_scene::PointOffsets),
        points: &BitSet,
        world: Mat4,
        pivot: Vec3,
    ) -> Self {
        let original = Original::Offsets {
            shown: shown.clone(),
            base: std::sync::Arc::clone(&settings.offsets),
            strength: settings.strength,
            deformer,
        };
        Self::of(original, points, world, pivot)
    }

    /// The node the edit writes: a Point Offsets deformer's, or `node`.
    pub(super) const fn written(&self, node: NodeId) -> NodeId {
        match &self.original {
            Original::Offsets { deformer, .. } => *deformer,
            Original::Mesh(_) | Original::Spline(_) => node,
        }
    }

    /// An edit of control points `points` of `spline`.
    pub(super) fn spline(spline: &SplineHandle, points: &BitSet, world: Mat4, pivot: Vec3) -> Self {
        Self::of(Original::Spline(spline.clone()), points, world, pivot)
    }

    fn of(original: Original, selected: &BitSet, world: Mat4, pivot: Vec3) -> Self {
        let points: Vec<u32> = selected.iter().filter_map(|p| u32::try_from(p).ok()).collect();
        Self {
            original,
            weights: vec![1.0; points.len()],
            points,
            world,
            pivot,
            moved: Vec3::ZERO,
            factor: 1.0,
            angle: 0.0,
            free: Vec3::ZERO,
            moving: selected.clone(),
        }
    }

    /// With soft selection on: the points around the edited ones join the
    /// edit, each weighted by its distance (measured in world space; hidden
    /// points stay; `topology` for distance along the surface).
    pub(super) fn soften(mut self, soft: SoftSelection, hidden: &BitSet, topology: Option<&Topology>) -> Self {
        if !soft.enabled {
            return self;
        }
        let positions: Vec<Vec3> = match &self.original {
            Original::Mesh(mesh) | Original::Offsets { shown: mesh, .. } => mesh.mesh().points().to_vec(),
            Original::Spline(spline) => spline.spline().points.clone(),
        };
        let world: Vec<Vec3> = positions.iter().map(|&p| self.world.transform_point3(p)).collect();
        let mut weights = Vec::new();
        soft_weights(
            &world,
            &self.moving,
            hidden,
            topology,
            &soft,
            &mut SoftScratch::default(),
            &mut weights,
        );
        self.points.clear();
        self.weights.clear();
        for (p, &w) in weights.iter().enumerate() {
            if w > 0.0 {
                self.points.push(u32::try_from(p).unwrap_or(u32::MAX));
                self.weights.push(w);
                self.moving.insert(p);
            }
        }
        self
    }

    /// The world-space transform so far, for `tool` along world axis `axis`,
    /// at `weight` (1: the whole transform; less: as much of it).
    fn delta(&self, tool: Tool, axis: Vec3, weight: f32) -> Mat4 {
        let around = |m: Mat4| Mat4::from_translation(self.pivot) * m * Mat4::from_translation(-self.pivot);
        match tool {
            Tool::Scale => {
                // Scale by `factor` along `axis` only: I + (factor − 1) · axis axisᵀ.
                let k = (self.factor - 1.0) * weight;
                let m = Mat3::from_cols(
                    Vec3::X + axis * (k * axis.x),
                    Vec3::Y + axis * (k * axis.y),
                    Vec3::Z + axis * (k * axis.z),
                );
                around(Mat4::from_mat3(m))
            }
            Tool::Rotate => around(Mat4::from_quat(Quat::from_axis_angle(axis, self.angle * weight))),
            Tool::Move
            | Tool::LiveSelection
            | Tool::RectangleSelection
            | Tool::LoopSelection
            | Tool::RingSelection
            | Tool::Extrude
            | Tool::Inset
            | Tool::LoopCut
            | Tool::LineCut
            | Tool::Bevel
            | Tool::Bridge
            | Tool::Weld
            | Tool::Pen
            | Tool::Slide
            | Tool::PlaneCut
            | Tool::PolygonPen
            | Tool::ExtrudeAlongSpline
            | Tool::Mirror
            | Tool::Array
            | Tool::Crease
            | Tool::Sculpt
            | Tool::Paint
            | Tool::Joint => Mat4::from_translation(self.moved * weight),
        }
    }

    /// Writes the original mesh with the transform so far (`tool` along world
    /// axis `axis`) applied to the edited points, each by its weight, to
    /// `node`.
    pub(super) fn apply(&self, tool: Tool, axis: Vec3, scene: &mut Scene, node: NodeId) {
        if self.world.determinant().abs() <= f32::EPSILON {
            return;
        }
        let into = self.world.inverse();
        let whole = into * self.delta(tool, axis, 1.0) * self.world;
        let local_at = |w: f32| {
            if w >= 1.0 {
                whole
            } else {
                into * self.delta(tool, axis, w) * self.world
            }
        };
        match &self.original {
            Original::Mesh(original) => {
                let mut points = original.mesh().points().to_vec();
                for (&p, &w) in self.points.iter().zip(&self.weights) {
                    if let Some(point) = usize::try_from(p).ok().and_then(|p| points.get_mut(p)) {
                        *point = local_at(w).transform_point3(*point);
                    }
                }
                let moved = original.with_points(&points);
                if let Some(node) = scene.get_mut(node)
                    && let ObjectKind::Polygon { mesh, .. } = &mut node.data.kind
                {
                    *mesh = moved;
                }
            }
            Original::Offsets {
                shown,
                base,
                strength,
                deformer,
            } => {
                if strength.abs() < 1e-6 {
                    return;
                }
                let count = shown.mesh().point_count();
                let mut offsets: Vec<Vec3> = (0..count).map(|p| base.get(p).copied().unwrap_or(Vec3::ZERO)).collect();
                for (&p, &w) in self.points.iter().zip(&self.weights) {
                    let Ok(p) = usize::try_from(p) else { continue };
                    let (Some(at), Some(offset)) = (shown.mesh().points().get(p), offsets.get_mut(p)) else {
                        continue;
                    };
                    // The shown point moved by the edit; the offset carries
                    // the move (divided by the strength that scales it).
                    *offset += (local_at(w).transform_point3(*at) - *at) / *strength;
                }
                if let Some(node) = scene.get_mut(*deformer)
                    && let ObjectKind::PointOffsets(settings) = &mut node.data.kind
                {
                    settings.offsets = offsets.into();
                }
            }
            Original::Spline(original) => {
                let mut points = original.spline().points.clone();
                let mut tangents = original.spline().tangents.clone();
                for (&p, &w) in self.points.iter().zip(&self.weights) {
                    let Ok(p) = usize::try_from(p) else { continue };
                    let local = local_at(w);
                    if let Some(point) = points.get_mut(p) {
                        *point = local.transform_point3(*point);
                    }
                    if let Some(pair) = tangents.get_mut(p) {
                        *pair = pair.map(|t| local.transform_vector3(t));
                    }
                }
                let moved = original.with_points(&points, &tangents);
                if let Some(node) = scene.get_mut(node)
                    && let Some((spline, _)) = node.data.kind.points_mut()
                {
                    *spline = moved;
                }
            }
        }
    }
}

/// Centre of the bounding box of control points `points` of `spline` (object
/// space); `None` if none is selected.
pub(super) fn spline_centre(spline: &SplineHandle, points: &BitSet) -> Option<Vec3> {
    let positions = &spline.spline().points;
    let mut found = points.iter().filter_map(|p| positions.get(p).copied());
    let first = found.next()?;
    let (min, max) = found.fold((first, first), |(lo, hi), p| (lo.min(p), hi.max(p)));
    Some((min + max) * 0.5)
}

/// Centre of the bounding box of `points` of `mesh` (object space); `None` if empty.
pub(super) fn centre_of(mesh: &MeshHandle, points: &BitSet) -> Option<Vec3> {
    let positions = mesh.mesh().points();
    let mut found = points.iter().filter_map(|p| positions.get(p).copied());
    let first = found.next()?;
    let (min, max) = found.fold((first, first), |(lo, hi), p| (lo.min(p), hi.max(p)));
    Some((min + max) * 0.5)
}

/// Undo label of a gizmo drag.
const fn drag_label(tool: Tool, target: Target) -> &'static str {
    let Target::Components { component, .. } = target else {
        return tool.label();
    };
    match (tool, component) {
        (Tool::Scale, Component::Point) => key("Scale Points"),
        (Tool::Scale, Component::Edge) => key("Scale Edges"),
        (Tool::Scale, Component::Polygon) => key("Scale Polygons"),
        (Tool::Rotate, Component::Point) => key("Rotate Points"),
        (Tool::Rotate, Component::Edge) => key("Rotate Edges"),
        (Tool::Rotate, Component::Polygon) => key("Rotate Polygons"),
        (_, component) => move_label(component),
    }
}

/// Undo label of moving components (the gizmo, or Tweak).
pub(super) const fn move_label(component: Component) -> &'static str {
    match component {
        Component::Point => key("Move Points"),
        Component::Edge => key("Move Edges"),
        Component::Polygon => key("Move Polygons"),
    }
}

/// Interaction state that survives between frames.
#[derive(Debug, Default)]
pub(super) struct GizmoState {
    hot: Option<usize>,
    drag: Option<Drag>,
}

/// What [`GizmoState::interact`] did this frame.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub(super) struct GizmoInteraction {
    /// The gizmo owns the pointer, so the viewport must not treat the click as a pick.
    pub owns_pointer: bool,
    /// A drag changed the object's transform: geometry built before it is stale.
    pub moved_object: bool,
}

impl GizmoState {
    pub(super) fn hot_axis(&self) -> Option<usize> {
        self.drag.as_ref().map(|d| d.axis).or(self.hot)
    }

    /// Handles hover and drag. The transform is written live while dragging, as
    /// `keying` says (keys or temporary values for animated parameters); when the
    /// drag ends, one undo step for it is pushed to `commands`.
    #[expect(
        clippy::too_many_arguments,
        reason = "one call site; the pieces of one frame's input"
    )]
    pub(super) fn interact(
        &mut self,
        ui: &Ui,
        response: &Response,
        geo: Option<&GizmoGeometry>,
        scene: &mut Scene,
        commands: &mut CommandQueue,
        snapper: &mut Snapper<'_>,
        keying: Keying,
        soft: SoftSelection,
    ) -> GizmoInteraction {
        let alt = ui.input(|i| i.modifiers.alt);

        if let Some(drag) = &mut self.drag {
            let mut moved_object = false;
            if response.dragged_by(PointerButton::Primary)
                && let (Some(geo), Some(pointer)) = (geo, response.interact_pointer_pos())
                && geo.node == drag.node
            {
                moved_object = pointer != drag.last_pointer;
                if drag.points.is_some() {
                    apply_component_drag(geo, drag, pointer, scene, snapper);
                } else {
                    apply_drag(geo, drag, pointer, scene, snapper, keying);
                }
                drag.last_pointer = pointer;
            } else if let Some(done) = self.drag.take() {
                // Recorded only if the drag actually changed something.
                commands.push(EditorCommand::CommitLive {
                    inverse: SceneEdit::SetData {
                        id: done.written,
                        data: done.before,
                    },
                    label: done.label,
                });
            }
            return GizmoInteraction {
                owns_pointer: true,
                moved_object,
            };
        }

        self.hot = match (geo, response.hover_pos()) {
            (Some(geo), Some(pointer)) if !alt => geo.hit(pointer),
            _ => None,
        };

        if response.drag_started_by(PointerButton::Primary) && !alt {
            // Hit-test where the press happened, not where the drag threshold was crossed.
            let press = ui.input(|i| i.pointer.press_origin());
            if let (Some(geo), Some(press)) = (geo, press)
                && let Some(axis) = geo.hit(press)
                && let Some(node) = scene.get(geo.node)
            {
                let points = match (geo.target, &node.data.kind) {
                    (Target::Components { component, world }, ObjectKind::Polygon { mesh, components }) => {
                        let points = selection::points_of(mesh.mesh(), components.selected().get(component), component);
                        let edit = match (&geo.shown, crate::modeling::point_offsets_of(scene, geo.node)) {
                            (Some(shown), Some((deformer, settings))) => {
                                PointEdit::offsets(shown, (deformer, &settings), &points, world, geo.origin)
                            }
                            _ => PointEdit::new(mesh, &points, world, geo.origin),
                        };
                        Some(edit.soften(soft, &components.hidden().points, Some(mesh.topology())))
                    }
                    (Target::Components { world, .. }, kind) => kind.points().map(|(spline, components)| {
                        PointEdit::spline(spline, &components.selected().points, world, geo.origin).soften(
                            soft,
                            &components.hidden().points,
                            None,
                        )
                    }),
                    (Target::Object, _) => None,
                };
                // An object takes its children along; generators above change too.
                let mut skip = generators_above(scene, geo.node);
                if points.is_none() {
                    skip.push(geo.node);
                }
                // A Point Offsets edit writes (and undoes) the deformer.
                let written = points.as_ref().map_or(geo.node, |p| p.written(geo.node));
                let before = scene.get(written).map_or_else(|| node.data.clone(), |n| n.data.clone());
                self.drag = Some(Drag {
                    node: geo.node,
                    written,
                    axis,
                    last_pointer: response.interact_pointer_pos().unwrap_or(press),
                    before,
                    label: drag_label(geo.tool, geo.target),
                    points,
                    start: geo.origin,
                    free: Vec3::ZERO,
                    skip,
                });
                return GizmoInteraction {
                    owns_pointer: true,
                    moved_object: false,
                };
            }
        }
        GizmoInteraction {
            owns_pointer: self.hot.is_some() && response.clicked(),
            moved_object: false,
        }
    }
}

/// How far the pointer moved along a Move/Scale handle, as a share of the handle's
/// on-screen length; `None` if the handle points at the camera.
fn along_handle(geo: &GizmoGeometry, axis: usize, from: Pos2, to: Pos2) -> Option<f32> {
    let end = geo.ends_px[axis]?;
    let screen_axis = end - geo.origin_px;
    let len_px = screen_axis.length();
    (len_px >= 1.0).then(|| (to - from).dot(screen_axis / len_px) / len_px)
}

/// The rotation (radians, about `axis`) of dragging around the gizmo from `from` to `to`.
fn ring_angle(geo: &GizmoGeometry, axis: usize, from: Pos2, to: Pos2) -> Option<f32> {
    let (before, after) = (from - geo.origin_px, to - geo.origin_px);
    if before.length() < 2.0 || after.length() < 2.0 {
        return None;
    }
    let mut delta = after.y.atan2(after.x) - before.y.atan2(before.x);
    if delta > PI {
        delta -= TAU;
    } else if delta < -PI {
        delta += TAU;
    }
    // Screen y points down: clockwise on screen is a negative rotation about an
    // axis that points at the viewer.
    Some(if geo.toward_camera[axis] { -delta } else { delta })
}

/// One frame of a component drag: accumulate, then rewrite the points.
fn apply_component_drag(
    geo: &GizmoGeometry,
    drag: &mut Drag,
    pointer: Pos2,
    scene: &mut Scene,
    snapper: &mut Snapper<'_>,
) {
    let (axis, node, last) = (drag.axis, drag.node, drag.last_pointer);
    let Drag {
        points: Some(edit),
        skip,
        ..
    } = drag
    else {
        return;
    };
    match geo.tool {
        Tool::Move => {
            if let Some(share) = along_handle(geo, axis, last, pointer) {
                edit.free += geo.axes[axis] * (share * geo.length);
            }
            let line = Some((edit.pivot, geo.axes[axis]));
            let to = snapper.snap(pointer, edit.pivot + edit.free, line, skip, Some((node, &edit.moving)));
            edit.moved = to - edit.pivot;
        }
        Tool::Scale => {
            if let Some(share) = along_handle(geo, axis, last, pointer) {
                edit.factor = (edit.factor * (1.0 + share).max(0.01)).max(0.001);
            }
        }
        Tool::Rotate => {
            if let Some(angle) = ring_angle(geo, axis, last, pointer) {
                edit.angle += angle;
            }
        }
        Tool::LiveSelection
        | Tool::RectangleSelection
        | Tool::LoopSelection
        | Tool::RingSelection
        | Tool::Extrude
        | Tool::Inset
        | Tool::LoopCut
        | Tool::LineCut
        | Tool::Bevel
        | Tool::Bridge
        | Tool::Weld
        | Tool::Pen
        | Tool::Slide
        | Tool::PlaneCut
        | Tool::PolygonPen
        | Tool::ExtrudeAlongSpline
        | Tool::Mirror
        | Tool::Array
        | Tool::Crease
        | Tool::Sculpt
        | Tool::Paint
        | Tool::Joint => return,
    }
    edit.apply(geo.tool, geo.axes[axis], scene, node);
}

/// One frame of an object drag: the transform shown at the current frame is
/// changed and written back through `keying` (see `NodeData::set_transform_at`).
fn apply_drag(
    geo: &GizmoGeometry,
    drag: &mut Drag,
    pointer: Pos2,
    scene: &mut Scene,
    snapper: &mut Snapper<'_>,
    keying: Keying,
) {
    let axis = drag.axis;
    if geo.tool == Tool::Move {
        // From the position the drag started at: the unsnapped offset, snapped.
        let Some(share) = along_handle(geo, axis, drag.last_pointer, pointer) else {
            return;
        };
        drag.free += geo.axes[axis] * (share * geo.length);
        let line = Some((drag.start, geo.axes[axis]));
        let to = snapper.snap(pointer, drag.start + drag.free, line, &drag.skip, None);
        let Some(node) = scene.get_mut(drag.node) else { return };
        let mut shown = node.data.transform_at(keying.frame);
        shown.position = drag.before.transform_at(keying.frame).position
            + geo.parent_world.inverse().transform_vector3(to - drag.start);
        node.data.set_transform_at(&shown, keying.frame, keying.autokey);
        return;
    }
    let Some(node) = scene.get_mut(drag.node) else { return };
    let mut shown = node.data.transform_at(keying.frame);
    let t = &mut shown;

    match geo.tool {
        Tool::Scale => {
            let Some(share) = along_handle(geo, axis, drag.last_pointer, pointer) else {
                return;
            };
            let factor = (1.0 + share).max(0.01);
            t.scale[axis] = (t.scale[axis] * factor).max(0.001);
        }
        Tool::Rotate => {
            let Some(angle) = ring_angle(geo, axis, drag.last_pointer, pointer) else {
                return;
            };
            let world_delta = Quat::from_axis_angle(geo.axes[axis], angle);
            let (_, parent_rotation, _) = geo.parent_world.to_scale_rotation_translation();
            let local = parent_rotation.inverse() * world_delta * parent_rotation * t.rotation_quat();
            let previous = t.rotation;
            t.set_rotation_quat(local);
            // Angles stay continuous (no jump from 180° to −180°), so keys interpolate
            // the way the object turned.
            for i in 0..3 {
                t.rotation[i] = previous[i] + wrap_angle(t.rotation[i] - previous[i]);
            }
        }
        Tool::Move
        | Tool::LiveSelection
        | Tool::RectangleSelection
        | Tool::LoopSelection
        | Tool::RingSelection
        | Tool::Extrude
        | Tool::Inset
        | Tool::LoopCut
        | Tool::LineCut
        | Tool::Bevel
        | Tool::Bridge
        | Tool::Weld
        | Tool::Pen
        | Tool::Slide
        | Tool::PlaneCut
        | Tool::PolygonPen
        | Tool::ExtrudeAlongSpline
        | Tool::Mirror
        | Tool::Array
        | Tool::Crease
        | Tool::Sculpt
        | Tool::Paint
        | Tool::Joint => return,
    }
    node.data.set_transform_at(&shown, keying.frame, keying.autokey);
}

/// `angle` brought into `[-π, π]`.
fn wrap_angle(angle: f32) -> f32 {
    (angle + PI).rem_euclid(TAU) - PI
}

fn arrow_head(painter: &egui::Painter, tip: Pos2, dir: Vec2, size: f32, color: Color32) {
    let back = tip - dir * size;
    let side = dir.rot90() * size * 0.42;
    painter.add(Shape::convex_polygon(
        vec![tip + dir * 2.0, back + side, back - side],
        color,
        Stroke::NONE,
    ));
}

fn segment_distance(a: Pos2, b: Pos2, p: Pos2) -> f32 {
    let ab = b - a;
    let t = ((p - a).dot(ab) / ab.length_sq().max(1e-6)).clamp(0.0, 1.0);
    (a + ab * t).distance(p)
}

fn polyline_distance(points: &[Pos2; RING_SEGMENTS], p: Pos2) -> f32 {
    (0..RING_SEGMENTS)
        .map(|i| segment_distance(points[i], points[(i + 1) % RING_SEGMENTS], p))
        .fold(f32::INFINITY, f32::min)
}
