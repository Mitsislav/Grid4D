//! Picking clones into a Clone Selection (step 18.4,
//! `docs/reference/mograph-cloner-2.md`): while a Cloner's Clone Selection
//! tag is selected in Model mode, clicks and Rectangle Selection frames pick
//! its clones instead of objects, and the selected clones are marked. Also
//! the Matrix objects' placements drawn over the view (step 18.6).

use egui::{Painter, Pos2, Rect, Stroke};
use grid4d_scene::{Document, MatrixShow, NodeId, ObjectKind, ObjectKindTag, Tag, TagKind, Tags as _};

use super::{ViewportPanel, project};
use crate::{
    editor::{EditMode, EditorState},
    theme,
};

impl ViewportPanel {
    /// The Cloner whose clones clicks pick: the node of the selected Clone
    /// Selection tag, in Model mode, when it is an evaluated Cloner.
    pub(super) fn clone_target(&self, editor: &EditorState) -> Option<NodeId> {
        let tag = editor.tag_selection.filter(|t| t.kind == TagKind::CloneSelection)?;
        (editor.mode == EditMode::Model
            && self
                .evaluated
                .nodes()
                .iter()
                .any(|n| n.id == tag.node && n.kind == ObjectKindTag::Cloner))
        .then_some(tag.node)
    }

    /// The numbers of `owner`'s clones whose centre lies inside `frame` (in
    /// the view `rect`), ascending, each once.
    pub(super) fn clones_in_frame(&self, rect: Rect, frame: Rect, owner: NodeId) -> Vec<u32> {
        let view_proj = self.camera.view_projection(rect.aspect_ratio());
        let mut hits: Vec<u32> = self
            .evaluated
            .instances()
            .iter()
            .filter(|c| c.owner == owner && self.filter.shows_object(c.kind))
            .filter(|c| project(&view_proj, rect, c.world.w_axis.truncate()).is_some_and(|p| frame.contains(p)))
            .map(|c| c.index)
            .collect();
        hits.sort_unstable();
        hits.dedup();
        hits
    }

    /// A ring round each selected clone of the selected Clone Selection.
    pub(super) fn paint_clone_selection(&self, painter: &Painter, rect: Rect, doc: &Document, editor: &EditorState) {
        let Some(owner) = self.clone_target(editor) else {
            return;
        };
        let Some(node) = doc.scene.get(owner) else { return };
        let selection = editor
            .tag_selection
            .and_then(|t| t.index_in(&node.data.tags))
            .and_then(|i| node.data.tags.get(i))
            .or_else(|| {
                node.data
                    .tags
                    .tag_index(TagKind::CloneSelection)
                    .and_then(|i| node.data.tags.get(i))
            });
        let Some(Tag::CloneSelection(selection)) = selection else {
            return;
        };
        let view_proj = self.camera.view_projection(rect.aspect_ratio());
        let palette = theme::view_palette();
        let mut last = None;
        for clone in self.evaluated.instances().iter().filter(|c| c.owner == owner) {
            // A cloned group's parts share the number: one ring each.
            if last == Some(clone.index) || !selection.clones.contains(clone.index as usize) {
                continue;
            }
            last = Some(clone.index);
            if let Some(at) = project(&view_proj, rect, clone.world.w_axis.truncate()) {
                ring(painter, at, palette.highlight);
            }
        }
    }
}

impl ViewportPanel {
    /// Every shown Matrix's placements (step 18.6): small axes of its Size,
    /// or dots, as its Show says.
    pub(super) fn paint_matrices(&self, painter: &Painter, rect: Rect, doc: &Document) {
        if !self.filter.shows_object(ObjectKindTag::Matrix) {
            return;
        }
        let view_proj = self.camera.view_projection(rect.aspect_ratio());
        let palette = theme::view_palette();
        for node in self
            .evaluated
            .nodes()
            .iter()
            .filter(|n| n.kind == ObjectKindTag::Matrix)
        {
            let Some(ObjectKind::Matrix { show, size, .. }) = doc.scene.get(node.id).map(|n| &n.data.kind) else {
                continue;
            };
            for placed in self.evaluated.matrix_placements(node.id) {
                let at = placed.w_axis.truncate();
                let Some(origin) = project(&view_proj, rect, at) else {
                    continue;
                };
                match show {
                    MatrixShow::None => {}
                    MatrixShow::Points => {
                        painter.circle_filled(origin, 2.5, palette.axis_y);
                    }
                    MatrixShow::Axes => {
                        for (axis, colour) in [
                            (placed.x_axis, palette.axis_x),
                            (placed.y_axis, palette.axis_y),
                            (placed.z_axis, palette.axis_z),
                        ] {
                            let tip = at + axis.truncate().normalize_or_zero() * *size;
                            if let Some(tip) = project(&view_proj, rect, tip) {
                                painter.line_segment([origin, tip], Stroke::new(1.5, colour));
                            }
                        }
                    }
                }
            }
        }
    }
}

fn ring(painter: &Painter, at: Pos2, colour: egui::Color32) {
    painter.circle_stroke(at, 7.0, Stroke::new(3.0, egui::Color32::from_black_alpha(140)));
    painter.circle_stroke(at, 7.0, Stroke::new(1.5, colour));
}
