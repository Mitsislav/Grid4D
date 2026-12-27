//! IK chains in the 3D view (`docs/reference/tag-ik.md`): goals and poles that
//! are Nulls, which show nothing of their own, are drawn as handles to click
//! and move; dashed lines join them to the chain they belong to while one of
//! its objects is selected.

use egui::{Color32, Painter, Pos2, Rect, Shape, Stroke, pos2};
use glam::Vec3;
use grid4d_render::FilterItem;
use grid4d_scene::{Document, Ik, NodeId, ObjectKindTag, Tag};

use super::{ViewportPanel, project};
use crate::{
    EditorState,
    theme::{metrics, view_palette as p},
};

/// Half the size of a handle on the screen, in points (a joint's ball lies
/// inside a goal).
const HALF: f32 = 8.0;

/// A Null that is an IK tag's goal or pole.
#[derive(Clone, Copy, Debug)]
struct Handle {
    id: NodeId,
    place: Vec3,
    goal: bool,
    color: [f32; 3],
}

impl ViewportPanel {
    /// The IK tags of the scene, with their objects.
    fn ik_tags<'a>(&'a self, doc: &'a Document) -> impl Iterator<Item = (NodeId, &'a Ik)> {
        self.evaluated
            .poses()
            .chains()
            .iter()
            .filter_map(|&(id, tag)| match doc.scene.get(id)?.data.tags.get(tag)? {
                Tag::Ik(ik) => Some((id, ik)),
                _ => None,
            })
    }

    /// The goals and poles to draw: shown Nulls (whatever else is linked draws
    /// itself), each once.
    fn ik_handles(&self, doc: &Document) -> Vec<Handle> {
        let mut found: Vec<Handle> = Vec::new();
        if self.evaluated.poses().chains().is_empty() || !self.filter.shows(FilterItem::Joint) {
            return found;
        }
        let mut wanted: Vec<(NodeId, bool)> = Vec::new();
        for (_, ik) in self.ik_tags(doc) {
            for (id, goal) in [(ik.goal, true), (ik.pole, false)] {
                if let Some(id) = id.filter(|id| wanted.iter().all(|(other, _)| other != id)) {
                    wanted.push((id, goal));
                }
            }
        }
        for node in self.evaluated.nodes().iter().filter(|n| n.kind == ObjectKindTag::Null) {
            if let Some(&(id, goal)) = wanted.iter().find(|(id, _)| *id == node.id) {
                found.push(Handle {
                    id,
                    place: node.world.w_axis.truncate(),
                    goal,
                    color: doc.scene.get(id).map_or([0.5; 3], |n| n.data.display_color),
                });
            }
        }
        found
    }

    /// The goal or pole whose handle is at `at`: over joints, since a goal
    /// lies on the end of its chain.
    pub(super) fn ik_handle_at(&self, rect: Rect, doc: &Document, at: Pos2) -> Option<NodeId> {
        let view_proj = self.camera.view_projection(rect.aspect_ratio());
        self.ik_handles(doc)
            .iter()
            .filter(|handle| !doc.scene.is_locked(handle.id))
            .filter_map(|handle| {
                let distance = project(&view_proj, rect, handle.place)?.distance(at);
                Some((handle.id, distance))
            })
            .filter(|(_, distance)| *distance <= HALF.max(metrics::COMPONENT_PICK_RADIUS))
            .min_by(|a, b| a.1.total_cmp(&b.1))
            .map(|(id, _)| id)
    }

    /// The goals and poles in `frame` (screen).
    pub(super) fn ik_handles_in_frame(&self, rect: Rect, doc: &Document, frame: Rect) -> Vec<NodeId> {
        let view_proj = self.camera.view_projection(rect.aspect_ratio());
        self.ik_handles(doc)
            .iter()
            .filter(|h| !doc.scene.is_locked(h.id))
            .filter(|h| project(&view_proj, rect, h.place).is_some_and(|at| frame.contains(at)))
            .map(|h| h.id)
            .collect()
    }

    /// The handles, and the lines of the chains something is selected of.
    pub(super) fn paint_ik(&self, painter: &Painter, rect: Rect, doc: &Document, editor: &EditorState) {
        let handles = self.ik_handles(doc);
        let view_proj = self.camera.view_projection(rect.aspect_ratio());
        let screen = |q: Vec3| project(&view_proj, rect, q);
        let poses = self.evaluated.poses();
        if self.filter.shows(FilterItem::Joint) {
            for (root, ik) in self.ik_tags(doc) {
                let own = [Some(root), ik.end, ik.goal, ik.pole];
                if !own.iter().flatten().any(|&id| editor.selection.contains(id)) {
                    continue;
                }
                let place = |id: NodeId| {
                    let there = doc.scene.contains(id);
                    there.then(|| poses.world(&doc.scene, id).w_axis.truncate())
                };
                let Some(end) = ik.end else { continue };
                let chain = grid4d_eval::ik_chain(&doc.scene, root, end);
                let knee = chain.get(chain.len() / 2).copied().filter(|_| chain.len() > 2);
                let line = |from: Option<NodeId>, to: Option<NodeId>| {
                    let (Some(a), Some(b)) = (from.and_then(place), to.and_then(place)) else {
                        return;
                    };
                    if let (Some(a), Some(b)) = (screen(a), screen(b)) {
                        let stroke = Stroke::new(1.0, p().highlight.gamma_multiply(0.8));
                        painter.extend(Shape::dashed_line(&[a, b], stroke, 5.0, 4.0));
                    }
                };
                line(Some(end), ik.goal);
                line(knee, ik.pole);
            }
        }
        for handle in &handles {
            let Some(at) = screen(handle.place) else { continue };
            let colour = if editor.selection.contains(handle.id) {
                p().highlight
            } else {
                crate::icons::linear(handle.color).lerp_to_gamma(Color32::WHITE, 0.25)
            };
            // Seen on a light mesh too.
            let edge = Stroke::new(4.0, Color32::from_black_alpha(130));
            let stroke = Stroke::new(1.5, colour);
            if handle.goal {
                // A frame with its corners open: what it holds stays seen.
                for (x, y) in [(-1.0, -1.0), (1.0, -1.0), (1.0, 1.0), (-1.0, 1.0)] {
                    let corner = pos2(at.x + x * HALF, at.y + y * HALF);
                    let beside = pos2(corner.x - x * HALF * 0.6, corner.y);
                    let below = pos2(corner.x, corner.y - y * HALF * 0.6);
                    for stroke in [edge, stroke] {
                        painter.line(vec![beside, corner, below], stroke);
                    }
                }
            } else {
                let corners = [(0.0, -1.0), (1.0, 0.0), (0.0, 1.0), (-1.0, 0.0)]
                    .map(|(x, y)| pos2(at.x + x * HALF * 0.8, at.y + y * HALF * 0.8));
                painter.add(Shape::closed_line(corners.to_vec(), edge));
                painter.add(Shape::convex_polygon(
                    corners.to_vec(),
                    colour.gamma_multiply(0.3),
                    stroke,
                ));
            }
        }
    }
}
