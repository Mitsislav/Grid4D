//! The Joint tool (Character ▸ Joint Tool; see
//! `docs/reference/object-joint.md`): Ctrl+click places joints and puts them
//! into bones (commands, one undo step each), a drag moves a joint, a click
//! selects one. Also how joints and bones are drawn, over the 3D view.

use egui::{Color32, Key, Mesh, Painter, PointerButton, Pos2, Rect, Response, Shape, Stroke, Ui};
use glam::Vec3;
use grid4d_render::{BoneShape, FilterItem, JointHit, pick_joint, place_in_mesh};
use grid4d_scene::{BoneStyle, Document, NodeId, SceneEdit};

use super::{ViewportPanel, local, project, snapping, to_ndc};
use crate::{
    EditorCommand, EditorState, SelectMode, Tool,
    keys::Keying,
    skeleton::JointMove,
    theme::{metrics, view_palette as p},
};

/// A joint's ball on the screen, in points.
const BALL: f32 = 4.0;

/// The Joint tool's input state.
#[derive(Debug, Default)]
pub(super) struct JointToolState {
    drag: Option<JointDrag>,
    /// The press now held has placed a joint: its release selects nothing.
    placed: bool,
    /// What is under the cursor.
    hover: Option<JointHit>,
    /// Ctrl is held over the view: a click would place a joint here.
    aim: Option<Pos2>,
}

/// A joint being dragged.
#[derive(Debug)]
struct JointDrag {
    moved: JointMove,
    /// Where the pointer took hold of it, in the plane it moves in.
    grabbed: Vec3,
    last: Option<Pos2>,
    skip: Vec<NodeId>,
}

impl ViewportPanel {
    /// The joint or bone at `at`, over everything else.
    pub(super) fn joint_at(&self, rect: Rect, at: Pos2) -> Option<JointHit> {
        let (view, at) = (self.screen_view(rect), local(at, rect));
        pick_joint(&self.evaluated, &view, at, metrics::COMPONENT_PICK_RADIUS, self.filter)
    }

    /// Handles the Joint tool. Returns `true` while it is the tool: it takes
    /// every click in the view.
    pub(super) fn joint_tool(
        &mut self,
        ui: &Ui,
        response: &Response,
        rect: Rect,
        doc: &mut Document,
        editor: &mut EditorState,
    ) -> bool {
        if editor.tool != Tool::Joint {
            self.joint_tool = JointToolState::default();
            return false;
        }
        let (pressed, down, escape, modifiers, pointer, origin) = ui.input(|i| {
            (
                i.pointer.primary_pressed(),
                i.pointer.primary_down(),
                i.key_pressed(Key::Escape),
                i.modifiers,
                i.pointer.interact_pos(),
                i.pointer.press_origin(),
            )
        });
        if self.joint_tool.drag.is_some() {
            self.drag_joint(rect, doc, editor, pointer, down, escape);
            return true;
        }
        let over = response.hover_pos();
        self.joint_tool.hover = over.and_then(|at| self.joint_at(rect, at));
        self.joint_tool.aim = over.filter(|_| modifiers.command && !modifiers.alt);
        if modifiers.alt {
            return true;
        }
        // A press and release in one frame leave no press origin.
        let press = origin
            .or(pointer)
            .filter(|at| pressed && rect.contains(*at) && response.hovered());
        if let Some(at) = press.filter(|_| modifiers.command) {
            self.joint_tool.placed = true;
            self.place_at(rect, editor, at);
        }
        if self.joint_tool.placed {
            self.joint_tool.placed = down;
            return true;
        }
        if response.drag_started_by(PointerButton::Primary) {
            if let Some(at) = origin
                && let Some(JointHit::Joint(joint)) = self.joint_at(rect, at)
            {
                self.start_joint_drag(rect, doc, editor, joint, at);
            }
        } else if response.clicked_by(PointerButton::Primary)
            && let Some(at) = pointer
        {
            let mode = SelectMode::from_modifiers(modifiers);
            match self.joint_at(rect, at) {
                Some(hit) => editor.commands.push(EditorCommand::Select { id: hit.joint(), mode }),
                None if mode == SelectMode::Replace => editor.commands.push(EditorCommand::DeselectAll),
                None => {}
            }
        }
        true
    }

    /// Ctrl+click at `at`: on a joint selects it (the next joint goes on from
    /// there), on a bone's middle line puts a joint into it, else places one.
    fn place_at(&self, rect: Rect, editor: &mut EditorState, at: Pos2) {
        let ray = self.camera.ray_from_ndc(to_ndc(at, rect), rect.aspect_ratio());
        let place_of = |id: NodeId| {
            let joint = self.evaluated.joints().iter().find(|j| j.id == id)?;
            Some(joint.place)
        };
        match self.joint_at(rect, at) {
            Some(JointHit::Joint(id)) => {
                let mode = SelectMode::Replace;
                editor.commands.push(EditorCommand::Select { id, mode });
                return;
            }
            Some(JointHit::Bone {
                joint,
                below,
                share,
                distance,
            }) if distance <= metrics::COMPONENT_PICK_RADIUS => {
                if let (Some(a), Some(b)) = (place_of(joint), place_of(below)) {
                    let place = a.lerp(b, share);
                    editor.commands.push(EditorCommand::InsertJoint { below, place });
                }
                return;
            }
            Some(JointHit::Bone { .. }) | None => {}
        }
        let above = editor.selection.active().filter(|&id| place_of(id).is_some());
        let surface = !editor.joint_settings.middle;
        let place = place_in_mesh(&self.evaluated, ray, self.filter, surface).or_else(|| {
            let last = above.and_then(place_of);
            match last {
                Some(last) => self.in_view_plane(rect, at, last),
                None => self
                    .pen_plane(rect, at)
                    .or_else(|| self.in_view_plane(rect, at, self.camera.target)),
            }
        });
        if let Some(place) = place {
            editor.commands.push(EditorCommand::PlaceJoint { place, above });
        }
    }

    /// Where the screen position `at` meets the plane through `through` that
    /// faces the view.
    fn in_view_plane(&self, rect: Rect, at: Pos2, through: Vec3) -> Option<Vec3> {
        let ray = self.camera.ray_from_ndc(to_ndc(at, rect), rect.aspect_ratio());
        let normal = self.camera.forward();
        let along = ray.dir.dot(normal);
        if along.abs() <= 1e-6 {
            return None;
        }
        let t = (through - ray.origin).dot(normal) / along;
        (t > 0.0).then(|| ray.origin + ray.dir * t)
    }

    fn start_joint_drag(&mut self, rect: Rect, doc: &Document, editor: &mut EditorState, joint: NodeId, at: Pos2) {
        if !editor.selection.contains(joint) || editor.selection.active() != Some(joint) {
            let mode = SelectMode::Replace;
            editor.commands.push(EditorCommand::Select { id: joint, mode });
        }
        if doc.scene.protection(joint).position {
            return;
        }
        let Some(moved) = JointMove::new(doc, joint, editor.joint_settings) else {
            return;
        };
        let Some(grabbed) = self.in_view_plane(rect, at, moved.start()) else {
            return;
        };
        let mut skip = snapping::generators_above(&doc.scene, joint);
        skip.push(joint);
        self.joint_tool.drag = Some(JointDrag {
            moved,
            grabbed,
            last: None,
            skip,
        });
    }

    /// One frame of a drag: over the plane facing the view, onto a snap target.
    fn drag_joint(
        &mut self,
        rect: Rect,
        doc: &mut Document,
        editor: &mut EditorState,
        pointer: Option<Pos2>,
        down: bool,
        escape: bool,
    ) {
        let Some(mut drag) = self.joint_tool.drag.take() else {
            return;
        };
        if escape {
            drag.moved.restore(&mut doc.scene);
            // The rest of this press does nothing.
            self.joint_tool.placed = down;
            return;
        }
        if pointer.is_some()
            && pointer != drag.last
            && let Some(at) = pointer
            && let Some(met) = self.in_view_plane(rect, at, drag.moved.start())
        {
            let wanted = drag.moved.start() + met - drag.grabbed;
            let mut snapper = snapping::Snapper {
                settings: editor.snap,
                scene: &self.evaluated,
                view: self.screen_view(rect),
                rect,
                cache: &mut self.snap_cache,
                grid_spacing: self.camera.grid_spacing(),
                shown: self.filter,
                hit: None,
            };
            let to = snapper.snap(at, wanted, None, &drag.skip, None);
            self.snap_hit = snapper.hit;
            drag.moved.to(doc, to, Keying::of(doc, editor));
            drag.last = pointer;
        }
        if down {
            self.joint_tool.drag = Some(drag);
        } else {
            let inverses: Vec<SceneEdit> = drag.moved.finish();
            editor.commands.push(EditorCommand::CommitLiveAll {
                inverses,
                label: "Move Joint",
            });
        }
    }

    /// Every joint the view shows and the bones between them, seen through
    /// the meshes they lie in; selected ones in the highlight colour.
    /// While weights are painted the chosen joint, or each in the colour it has
    /// in the list.
    pub(super) fn paint_joints(
        &self,
        painter: &Painter,
        rect: Rect,
        doc: &Document,
        editor: &EditorState,
        interactive: bool,
    ) {
        let joints = self.evaluated.joints();
        if joints.is_empty() && editor.tool != Tool::Joint || !self.filter.shows(FilterItem::Joint) {
            return;
        }
        let view_proj = self.camera.view_projection(rect.aspect_ratio());
        let screen = |q: Vec3| project(&view_proj, rect, q);
        let hover = self
            .joint_tool
            .hover
            .filter(|_| interactive && editor.tool == Tool::Joint);
        let target = if editor.tool == Tool::Paint {
            crate::painting::Target::find(doc, editor)
        } else {
            None
        };
        let painted = target.and_then(|t| t.joints());
        let place = |id: NodeId| {
            let (weights, chosen) = painted?;
            let place = weights.influences().iter().position(|i| i.object == Some(id))?;
            Some((place, place == chosen))
        };
        let is_painted = |id: NodeId| place(id).is_some_and(|(_, chosen)| chosen);
        let colour = |id: NodeId, own: [f32; 3]| {
            if editor.joint_paint.show_all
                && let Some((place, _)) = place(id)
            {
                crate::theme::joint_color(place)
            } else if editor.selection.contains(id) || is_painted(id) {
                p().highlight
            } else if hover.is_some_and(|h| h.joint() == id) {
                crate::icons::linear(own).lerp_to_gamma(Color32::WHITE, 0.5)
            } else {
                crate::icons::linear(own)
            }
        };
        let toward = -self.camera.forward();
        let mut faces = Mesh::default();
        let mut edges: Vec<([Pos2; 2], Stroke)> = Vec::new();
        for below in joints {
            let Some(joint) = below.above.and_then(|i| joints.get(i)) else {
                continue;
            };
            let colour = colour(joint.id, joint.color);
            let line = Stroke::new(1.0, colour.gamma_multiply(0.9));
            match joint.settings.bone {
                BoneStyle::None => {}
                BoneStyle::Line => {
                    if let (Some(a), Some(b)) = (screen(joint.place), screen(below.place)) {
                        edges.push(([a, b], Stroke::new(1.5, colour)));
                    }
                }
                BoneStyle::Filled => {
                    let thickness = joint.settings.thickness_of(joint.place.distance(below.place));
                    let Some(shape) = BoneShape::new(joint.place, below.place, joint.side, thickness) else {
                        continue;
                    };
                    for side in shape.sides() {
                        let [Some(a), Some(b), Some(c)] = side.map(screen) else {
                            continue;
                        };
                        // Its near sides only: counter-clockwise on a screen
                        // whose Y points down.
                        if (b - a).x * (c - a).y - (b - a).y * (c - a).x >= 0.0 {
                            continue;
                        }
                        let [q, r, s] = side;
                        let normal = (r - q).cross(s - q).normalize_or_zero();
                        let light = 0.45 + 0.55 * normal.dot(toward).abs();
                        let fill = Color32::BLACK.lerp_to_gamma(colour, light).gamma_multiply(0.45);
                        let first = u32::try_from(faces.vertices.len()).unwrap_or(0);
                        for at in [a, b, c] {
                            faces.colored_vertex(at, fill);
                        }
                        faces.add_triangle(first, first + 1, first + 2);
                        for ends in [[a, b], [b, c], [c, a]] {
                            edges.push((ends, line));
                        }
                    }
                }
            }
        }
        if !faces.is_empty() {
            painter.add(Shape::mesh(faces));
        }
        for (ends, stroke) in edges {
            painter.line_segment(ends, stroke);
        }
        for joint in joints {
            let Some(at) = screen(joint.place) else { continue };
            let colour = if is_painted(joint.id) {
                p().highlight
            } else {
                colour(joint.id, joint.color)
            };
            painter.circle(at, BALL, colour.gamma_multiply(0.35), Stroke::new(1.5, colour));
        }
        if interactive && editor.tool == Tool::Joint {
            self.paint_joint_aim(painter, rect, editor);
        }
    }

    /// While Ctrl is held: the bone a click would make, to the cursor.
    fn paint_joint_aim(&self, painter: &Painter, rect: Rect, editor: &EditorState) {
        let Some(at) = self.joint_tool.aim else { return };
        // On a joint or into a bone: what is there lights up instead.
        let into = match self.joint_tool.hover {
            Some(JointHit::Joint(_)) => return,
            Some(JointHit::Bone { distance, .. }) => distance <= metrics::COMPONENT_PICK_RADIUS,
            None => false,
        };
        let stroke = Stroke::new(1.0, p().highlight);
        painter.circle_stroke(at, BALL, stroke);
        let last = editor
            .selection
            .active()
            .and_then(|id| self.evaluated.joints().iter().find(|j| j.id == id));
        if let Some(from) = last
            .filter(|_| !into)
            .and_then(|j| project(&self.camera.view_projection(rect.aspect_ratio()), rect, j.place))
        {
            painter.line_segment([from, at], stroke);
        }
    }

    /// The joints whose place lies in `frame` (screen).
    pub(super) fn joints_in_frame(&self, rect: Rect, frame: Rect) -> Vec<NodeId> {
        if !self.filter.shows(FilterItem::Joint) {
            return Vec::new();
        }
        let view_proj = self.camera.view_projection(rect.aspect_ratio());
        self.evaluated
            .joints()
            .iter()
            .filter(|j| project(&view_proj, rect, j.place).is_some_and(|at| frame.contains(at)))
            .map(|j| j.id)
            .collect()
    }
}
