//! Working surface at the active edit level. A weight stroke also drives live deformers.
use std::sync::Arc;

use egui::{Event, Key, Modifiers, PointerButton, Pos2, Rect, Response, TouchPhase, Ui};
use glam::{Mat3, Mat4, Quat, Vec2, Vec3};
use grid4d_eval::{PickShape, Shading};
use grid4d_geom::{
    deformers::GreyPicture,
    sculpt::{Brush, Facing, Settings, Stamp, Stroke, Surface},
    skin_paint::OtherSides,
};
use grid4d_render::OrbitCamera;
use grid4d_scene::{Document, MeshHandle, MeshId, NodeId, ObjectKind, SceneEdit, Sculpt, SculptLevel, Tag, Tags};

use super::{ViewportPanel, overlay, p, to_ndc};
use crate::{EditorCommand, EditorState, PaintKind, Tool, painting::Layer};

struct Target {
    id: NodeId,
    /// The object's own mesh, as the document holds it.
    own: MeshHandle,
    base: MeshHandle,
    shown: MeshHandle,
    /// The level `shown` is (its Sculpt tag's Edit level; 0 without a tag).
    level: usize,
    shading: Shading,
    world: Mat4,
}

struct View<'a> {
    paint: Option<grid4d_geom::sculpt::Paint>,
    weight: grid4d_geom::sculpt::WeightPaint,
    camera: &'a OrbitCamera,
    frames: &'a [Quat],
    level: usize,
    layer: Option<&'a grid4d_scene::SculptLayer>,
    stamp: Option<&'a GreyPicture>,
    rect: Rect,
    world: Mat4,
    inverse: Mat4,
}
impl View<'_> {
    /// Undo only this layer's displacement in the current level's frame.
    fn contribution(&self, i: usize) -> Vec3 {
        let Some(layer) = self.layer else {
            return Vec3::ZERO;
        };
        let Some(d) = layer.levels.get(self.level).and_then(|offsets| offsets.get(i)) else {
            return Vec3::ZERO;
        };
        self.frames.get(i).map_or(*d, |q| *q * *d) * layer.strength
    }

    fn imprint(&self, direction: Vec2) -> Option<Stamp<'_>> {
        let picture = self.stamp?;
        let right = self.camera.right();
        let down = -self.camera.up();
        Some(Stamp {
            picture,
            right: right * direction.x + down * direction.y,
            down: down * direction.x - right * direction.y,
        })
    }

    /// The ray under `pos` in the mesh's space: from where and which way.
    fn ray(&self, pos: Pos2) -> (Vec3, Vec3) {
        let ray = self
            .camera
            .ray_from_ndc(to_ndc(pos, self.rect), self.rect.aspect_ratio());
        (
            self.inverse.transform_point3(ray.origin),
            self.inverse.transform_vector3(ray.dir),
        )
    }

    /// What a dab does to weights while `modifiers` are held.
    fn weight(&self, modifiers: Modifiers) -> grid4d_geom::sculpt::WeightPaint {
        use grid4d_geom::sculpt::WeightMode;
        let mut weight = self.weight;
        if modifiers.shift {
            weight.mode = WeightMode::Smooth;
        } else if modifiers.ctrl {
            weight.mode = match weight.mode {
                WeightMode::Add => WeightMode::Subtract,
                WeightMode::Subtract => WeightMode::Add,
                other => other,
            };
        }
        weight
    }

    fn hit(&self, surface: &Surface, pos: Pos2) -> Option<(Vec3, f32)> {
        if !self.rect.contains(pos) {
            return None;
        }
        let (origin, dir) = self.ray(pos);
        let hit = surface.hit(origin, dir)?;
        let depth = (self.world.transform_point3(hit) - self.camera.eye()).dot(self.camera.forward());
        let pixel = self.camera.world_units_per_pixel(depth, self.rect.height());
        (pixel.is_finite() && pixel > 0.0).then_some((hit, pixel))
    }
}

/// The same polygons, in the same pose or another.
fn same_faces(a: &MeshHandle, b: &MeshHandle) -> bool {
    let rest = |m: &MeshHandle| m.rest().map_or(m.id(), MeshHandle::id);
    rest(a) == rest(b)
}

/// The brush's mirrors for joint weights: made for this mesh, these axes and
/// these places of its joints.
#[derive(Debug)]
struct Others {
    mesh: MeshId,
    axes: [bool; 3],
    joints: Vec<Option<Vec3>>,
    sides: OtherSides,
}

#[derive(Debug)]
pub(super) struct Session {
    paint: Option<crate::painting::Stroke>,
    others: Option<Others>,
    painting: bool,
    source: MeshHandle,
    shading: Shading,
    surface: Surface,
    path: Stroke,
    active: bool,
    grab: Option<(Pos2, f32)>,
    pressure: Option<f32>,
    cursor: Option<(Pos2, f32)>,
}

impl Session {
    pub(super) fn preview(&self) -> Option<(NodeId, grid4d_render::PaintPreview)> {
        self.paint.as_ref().map(crate::painting::Stroke::preview)
    }

    fn new(target: &Target, tag: Option<&Sculpt>, painting: bool) -> Self {
        let mut surface = Surface::new(target.shown.mesh().clone());
        if !painting && let Some(mask) = tag.and_then(|t| t.masks.get(target.level)) {
            surface.load_mask(mask);
        }
        Self {
            source: target.shown.clone(),
            paint: None,
            others: None,
            painting,
            shading: target.shading,
            surface,
            path: Stroke::default(),
            active: false,
            grab: None,
            pressure: None,
            cursor: None,
        }
    }

    /// Joint weights are mirrored to the points and joints that lie on the other
    /// sides of the unbent mesh: which those are is found once.
    fn find_others(&mut self, own: &MeshHandle, axes: [bool; 3]) {
        let Some(Layer::Joints(joints)) = self.paint.as_ref().map(|p| &p.layer) else {
            return;
        };
        if axes == [false; 3] {
            self.others = None;
            return;
        }
        let joints = crate::joint_weights::places(&joints.weights);
        let known = |o: &Others| o.mesh == own.id() && o.axes == axes && o.joints == joints;
        if !self.others.as_ref().is_some_and(known) {
            let nearest = |place: Vec3| own.nearest(place);
            self.others = Some(Others {
                mesh: own.id(),
                axes,
                sides: OtherSides::new(own.mesh(), &nearest, axes, &joints),
                joints,
            });
        }
    }

    fn sample(&mut self, view: &View<'_>, pos: Pos2, settings: Settings, modifiers: Modifiers, press: bool) {
        if let Some((start, pixel)) = self.grab
            && !modifiers.shift
        {
            let d = pos - start;
            let delta = (view.camera.right() * d.x - view.camera.up() * d.y) * pixel;
            self.surface.grab_to(view.inverse.transform_vector3(delta));
            return;
        }
        let Some((at, pixel)) = view.hit(&self.surface, pos) else {
            self.path.break_path();
            return;
        };
        let mut dab = settings.dab(self.pressure, modifiers.ctrl, modifiers.shift);
        if view.paint.is_none() && dab.brush == Brush::Grab {
            if press {
                if !settings.world_units {
                    dab.radius *= pixel;
                }
                self.surface.apply(at, dab, view.imprint(Vec2::X), |_| Vec3::ZERO);
                self.grab = Some((pos, pixel));
            }
            return;
        }
        let radius = if settings.world_units {
            dab.radius / pixel
        } else {
            dab.radius
        };
        let (filtered, direction) = self
            .path
            .motion(Vec2::new(pos.x, pos.y), if settings.lazy { radius * 0.2 } else { 0. });
        let stamp = view.imprint(direction);
        let surface = &mut self.surface;
        let mut missed = false;
        self.path.sample(
            filtered,
            self.pressure.unwrap_or(1.0),
            radius * settings.spacing,
            |xy, force| {
                let Some((at, pixel)) = view.hit(surface, Pos2::new(xy.x, xy.y)) else {
                    missed = true;
                    return;
                };
                let mut dab = settings.dab(Some(force), modifiers.ctrl, modifiers.shift);
                if !settings.world_units {
                    dab.radius *= pixel;
                }
                if let Some(mut paint) = view.paint {
                    if modifiers.shift {
                        paint.mode = grid4d_geom::sculpt::PaintMode::Smooth;
                    } else if modifiers.ctrl {
                        paint.mode = grid4d_geom::sculpt::PaintMode::Erase;
                    }
                    if let Some(stroke) = &mut self.paint {
                        let weight = view.weight(modifiers);
                        stroke.sampled |= match &mut stroke.layer {
                            Layer::Colour(c) => surface.paint(at, dab, stamp, paint, &mut c.values),
                            Layer::Map(values) => surface.paint_weights(at, dab, stamp, weight, values),
                            Layer::Joints(j) => {
                                let others = self.others.as_ref().map(|o| &o.sides);
                                surface.paint_shares(at, dab, stamp, (j.joint, weight), others, &mut j.shares)
                            }
                        };
                    }
                } else {
                    surface.apply(at, dab, stamp, |i| view.contribution(i));
                }
            },
        );
        if missed {
            self.path.break_path();
        }
    }

    fn finish(&mut self, cancel: bool) {
        self.paint = None;
        self.surface.finish(cancel);
        self.active = false;
        self.path.break_path();
        self.pressure = None;
        self.grab = None;
    }

    /// Writes the stroke into the active layer's offsets at the level shown
    /// (moves turned into each point's frame, divided by the layer's
    /// strength): one undo step. `frames`: the level's points' frames (empty
    /// at level 0).
    fn commit(
        &self,
        doc: &mut Document,
        editor: &mut EditorState,
        target: &Target,
        frames: &[Quat],
    ) -> Option<(Arc<Sculpt>, MeshHandle)> {
        let painted = self.surface.mask_changes().next().is_some();
        let moved = self.surface.changed().next().is_some();
        if !painted && !moved {
            return None;
        }
        let id = target.id;
        let mut data = doc.scene.get(id)?.data.clone();
        let base = target.base.mesh();
        let slot = data
            .tags
            .iter_mut()
            .find_map(|t| if let Tag::Sculpt(layer) = t { Some(layer) } else { None });
        let mut sculpt = slot
            .as_deref()
            .map_or_else(|| Sculpt::zero(base.point_count()), |a| (**a).clone());
        let level = sculpt.level(SculptLevel::Edit);
        if level != target.level || (level > 0 && frames.len() != self.surface.mesh().point_count()) {
            return None;
        }
        if painted {
            let mask = sculpt.masks.get_mut(level)?;
            for (i, v) in self.surface.mask_changes() {
                *mask.get_mut(i)? = v;
            }
            sculpt.carry_mask(&target.base, level)?;
        }
        if moved {
            let active = sculpt.active;
            let layer = sculpt.layers.get_mut(active).filter(|l| l.contributes())?;
            let strength = layer.strength;
            let offsets = layer.levels.get_mut(level)?;
            for (i, before, after) in self.surface.changed() {
                let moved = after - before;
                let local = frames.get(i).map_or(moved, |q| q.inverse() * moved) / strength;
                let slot = offsets.get_mut(i)?;
                let offset = *slot + local;
                if !offset.is_finite() {
                    return None;
                }
                *slot = offset;
            }
        }
        let tag = Arc::new(sculpt);
        if let Some(slot) = slot {
            *slot = tag.clone();
        } else {
            data.tags.push(Tag::Sculpt(tag.clone()));
        }
        let inverse = doc.apply(SceneEdit::SetData { id, data }).ok()?;
        editor.commands.push(EditorCommand::CommitLive {
            inverse,
            label: "Sculpt",
        });
        Some((
            tag,
            if moved {
                MeshHandle::new(self.surface.mesh().clone())
            } else {
                target.shown.clone()
            },
        ))
    }
}

/// Why the Sculpt tool cannot work on the active object, for the status bar.
pub(super) fn blocked_hint(doc: &Document, editor: &EditorState) -> &'static str {
    let tag = editor
        .selection
        .active()
        .and_then(|id| doc.scene.get(id))
        .and_then(|node| node.data.tags.sculpt().cloned());
    match tag {
        Some(tag) if !tag.enabled || !tag.active_layer().is_some_and(grid4d_scene::SculptLayer::contributes) => {
            crate::i18n::key("Switch the Sculpt tag and its active layer on, with a strength above 0 %")
        }
        _ => crate::i18n::key("Select an unlocked polygon object without deformers, hidden faces or hard edges"),
    }
}

impl ViewportPanel {
    fn sculpt_target(&self, doc: &Document, editor: &EditorState) -> Option<Target> {
        let id = editor.selection.active()?;
        let (node, base, components) = self.evaluated.polygon(id)?;
        let PickShape::Mesh(mesh) = node.pick else {
            return None;
        };
        let ObjectKind::Polygon { mesh: original, .. } = &doc.scene.get(id)?.data.kind else {
            return None;
        };
        let tag = doc.scene.get(id)?.data.tags.sculpt();
        let painting = editor.tool == Tool::Paint;
        if !painting
            && tag.is_some_and(|t| {
                !t.enabled
                    || editor.sculpt.brush != Brush::Mask
                        && !t.active_layer().is_some_and(grid4d_scene::SculptLayer::contributes)
            })
        {
            return None;
        }
        let level = self.evaluated.sculpt_level_shown(id).unwrap_or(0);
        if !painting && tag.is_some_and(|t| t.level(SculptLevel::Edit) != level) {
            return None;
        }
        // Weights are painted on the mesh as it is bent.
        let weights = painting && editor.paints(doc) != PaintKind::Colour;
        let deformed = self.evaluated.deformed(id);
        if doc.scene.is_locked(id)
            || (!weights && (original.id() != base.id() || mesh == base.id() || deformed.is_some()))
            || !components.hidden().polygons.is_empty()
            || (!painting && !components.state().hard.is_empty())
            || !node.world.inverse().is_finite()
        {
            return None;
        }
        let shown = if weights {
            deformed.or_else(|| self.evaluated.sculpted(id)).unwrap_or(base)
        } else if painting {
            self.evaluated.sculpted(id).unwrap_or(base)
        } else {
            self.evaluated.mesh(mesh)?
        };
        if painting && shown.mesh().point_count() != original.mesh().point_count() {
            return None;
        }
        Some(Target {
            id,
            own: original.clone(),
            base: base.clone(),
            level,
            shown: shown.clone(),
            shading: node.drawable?.shading,
            world: node.world,
        })
    }

    pub(super) fn pause_sculpt(&mut self, doc: &mut Document) {
        if let Some(session) = &mut self.sculpt {
            session.cursor = None;
            if session.active {
                if let Some(stroke) = session.paint.take() {
                    stroke.cancel(doc);
                }
                session.finish(true);
            }
            if !session.surface.corner_pages().is_empty() || !session.surface.point_pages().is_empty() {
                if let Some(gpu) = &mut self.gpu {
                    gpu.patch(&session.source, session.shading, &session.surface, None);
                }
                session.surface.clear_pages();
            }
        }
    }

    pub(super) fn end_sculpt(&mut self, doc: &mut Document) {
        self.pause_sculpt(doc);
        if self.sculpt.take().is_some()
            && let Some(gpu) = &mut self.gpu
        {
            gpu.set_sculpt_target(None);
        }
    }

    pub(super) fn sculpt_tool(
        &mut self,
        ui: &Ui,
        response: &Response,
        rect: Rect,
        doc: &mut Document,
        editor: &mut EditorState,
    ) -> bool {
        let painting = editor.tool == Tool::Paint;
        if !painting && editor.tool != Tool::Sculpt {
            return false;
        }
        editor.brushes.masked = 0;
        if response.secondary_clicked() {
            editor.joint_paint.here.clear();
        }
        let stroke = if painting {
            crate::painting::Target::find(doc, editor)
        } else {
            None
        };
        let Some(target) = self
            .sculpt_target(doc, editor)
            .filter(|_| !painting || stroke.is_some())
        else {
            self.end_sculpt(doc);
            return true;
        };
        let joints = stroke.as_ref().and_then(|t| t.joints()).map(|(w, _)| Arc::clone(w));
        // Between strokes only the pose may have changed: the surface goes
        // along as soon as the brush is over it.
        let posed = |s: &Session| painting && s.painting && !s.active && same_faces(&s.source, &target.shown);
        if let Some(session) = self.sculpt.as_mut().filter(|s| posed(s))
            && session.source.id() != target.shown.id()
            && (response.contains_pointer() || response.is_pointer_button_down_on())
            && session.surface.follow(target.shown.mesh().points())
        {
            session.source = target.shown.clone();
        }
        // Keep the hit surface and peak influence history stable while a
        // live deformer moves the painted points. Refresh on the next press.
        if self.sculpt.as_ref().is_some_and(|s| {
            let same_stroke = s
                .paint
                .as_ref()
                .is_some_and(|p| stroke.as_ref().is_some_and(|t| p.matches(t)));
            (s.source.id() != target.shown.id() && !same_stroke && !posed(s))
                || (s.paint.is_some() && !same_stroke)
                || s.shading != target.shading
                || s.painting != painting
        }) {
            self.end_sculpt(doc);
        }
        let tag = doc.scene.get(target.id).and_then(|n| n.data.tags.sculpt());
        let session = self
            .sculpt
            .get_or_insert_with(|| Session::new(&target, tag.map(AsRef::as_ref), painting));
        editor.brushes.masked = session.surface.masked_count();
        if let Some(gpu) = &mut self.gpu {
            gpu.set_sculpt_target((!painting).then_some(session.source.id()));
        }
        let settings = editor.brushes.effective(editor.sculpt, ui.input(|i| i.modifiers.shift));
        let stamp_key = editor.brushes.stamp(settings.brush);
        let textures = doc.scene.textures();
        let stamp = stamp_key
            .and_then(|key| key.find(textures))
            .and_then(|id| editor.textures.stamp(id, textures.get(id)?));
        if stamp_key.is_some() && stamp.is_none() {
            self.pause_sculpt(doc);
            return true;
        }
        let view = View {
            paint: painting.then_some(editor.paint),
            weight: editor.weight,
            camera: &self.camera,
            frames: self.evaluated.sculpt_frames(target.id),
            level: target.level,
            layer: doc
                .scene
                .get(target.id)
                .and_then(|node| node.data.tags.sculpt())
                .and_then(|tag| tag.active_layer()),
            stamp: stamp.as_deref(),
            rect,
            world: target.world,
            inverse: target.world.inverse(),
        };
        session.surface.set_transform(Mat3::from_mat4(target.world));
        session.surface.mirror = editor.brushes.mirror;
        session.surface.facing = editor.brushes.front_only.then(|| match self.camera.projection {
            grid4d_render::Projection::Perspective => Facing::Eye(view.inverse.transform_point3(self.camera.eye())),
            grid4d_render::Projection::Parallel => {
                Facing::Parallel(view.inverse.transform_vector3(-self.camera.forward()))
            }
        });
        let mut released = false;
        let mut cancel = false;
        ui.input(|i| {
            cancel = i.key_pressed(Key::Escape) || !i.focused;
            if cancel {
                return;
            }
            // winit emits pointer events as well as pen contact events.
            let touch = i.events.iter().any(|e| matches!(e, Event::Touch { .. }));
            for event in &i.events {
                let (pos, press, up, mods) = match *event {
                    Event::Touch { phase, pos, force, .. } => {
                        if phase == TouchPhase::Cancel {
                            cancel = true;
                            break;
                        }
                        if phase != TouchPhase::End {
                            session.pressure = force;
                        }
                        (pos, phase == TouchPhase::Start, phase == TouchPhase::End, i.modifiers)
                    }
                    Event::PointerButton {
                        pos,
                        pressed,
                        button: PointerButton::Primary,
                        modifiers,
                    } if !touch => {
                        session.pressure = None;
                        (pos, pressed, !pressed, modifiers)
                    }
                    Event::PointerMoved(pos) if !touch => (pos, false, false, i.modifiers),
                    _ => continue,
                };
                if press
                    && !session.active
                    && !mods.alt
                    && rect.contains(pos)
                    && (response.contains_pointer() || response.is_pointer_button_down_on())
                {
                    session.active = view.hit(&session.surface, pos).is_some();
                    if session.active && painting {
                        session.paint = crate::painting::Target::find(doc, editor).map(|target| target.start());
                        session.find_others(&target.own, session.surface.mirror);
                    }
                }
                if session.active {
                    session.sample(&view, pos, settings, mods, press);
                    if up {
                        released = true;
                        break;
                    }
                }
            }
            if session.active && !released && !touch && !i.pointer.primary_down() {
                cancel = true;
            }
        });
        // The joints under a right click, for the menu it opens.
        if response.secondary_clicked()
            && let Some(weights) = joints
            && let Some(pos) = response.interact_pointer_pos()
        {
            let (origin, dir) = view.ray(pos);
            let point = session.surface.point_at(origin, dir);
            let table = weights.table();
            let shares = point.map_or(&[][..], |p| table.of(usize::try_from(p).unwrap_or(usize::MAX)));
            let here = &mut editor.joint_paint.here;
            here.extend(shares.iter().filter_map(|share| {
                let influence = weights.influences().get(usize::try_from(share.joint).ok()?)?;
                let id = influence.object.filter(|&id| doc.scene.contains(id))?;
                Some((id, share.weight))
            }));
            here.sort_by(|a, b| b.1.total_cmp(&a.1));
        }
        session.cursor = response.hover_pos().and_then(|pos| {
            let (_, pixel) = view.hit(&session.surface, pos)?;
            let radius = settings
                .dab(if released || cancel { None } else { session.pressure }, false, false)
                .radius;
            Some((pos, if settings.world_units { radius / pixel } else { radius }))
        });
        if !cancel && let Some(stroke) = &mut session.paint {
            stroke.publish(doc);
        }
        let mut adopted = None;
        if session.active && (released || cancel) {
            let frames = self.evaluated.sculpt_frames(target.id);
            if painting {
                if let Some(stroke) = session.paint.take() {
                    if cancel {
                        stroke.cancel(doc);
                    } else {
                        stroke.commit(doc, editor);
                    }
                }
                ui.ctx().request_repaint();
            } else if !cancel && let Some((tag, mesh)) = session.commit(doc, editor, &target, frames) {
                self.evaluated
                    .adopt_sculpt(target.id, target.base.id(), tag, mesh.clone());
                adopted = Some(mesh);
            }
            session.finish(adopted.is_none());
        }
        editor.brushes.masked = session.surface.masked_count();
        if adopted.is_some() || !session.surface.point_pages().is_empty() || !session.surface.corner_pages().is_empty()
        {
            if let Some(gpu) = &mut self.gpu {
                gpu.patch(
                    &session.source,
                    target.shading,
                    &session.surface,
                    adopted.as_ref().map(MeshHandle::id),
                );
            }
            session.surface.clear_pages();
            if let Some(mesh) = adopted {
                session.source = mesh;
            }
            ui.ctx().request_repaint();
        }
        true
    }

    pub(super) fn sculpt_cursor(&self, painter: &egui::Painter, settings: Settings) {
        if let Some((pos, radius)) = self.sculpt.as_ref().and_then(|s| s.cursor) {
            overlay::brush(painter, pos, radius);
            // The inner ring is the half-strength contour of this falloff.
            let mut lo = 0.0;
            let mut hi = 1.0;
            for _ in 0..10 {
                let mid = (lo + hi) * 0.5;
                if settings.weight(mid) > 0.5 {
                    lo = mid;
                } else {
                    hi = mid;
                }
            }
            painter.circle_stroke(pos, radius * lo, egui::Stroke::new(1.0, p().accent));
        }
    }
}
