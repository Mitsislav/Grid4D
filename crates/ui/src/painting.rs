//! Vertex colours stay private to a gesture until release.
use crate::{EditorState, i18n::key};
use grid4d_scene::{Document, NodeData, NodeId, ObjectKind, SceneEdit, Tag, TagKind, VertexColour};

#[derive(Debug)]
pub(crate) struct Stroke {
    id: NodeId,
    before: NodeData,
    index: usize,
    pub layer: VertexColour,
    pub sampled: bool,
}

/// Resolve the target without copying node data or allocating a white array on idle frames.
pub(crate) struct Target<'a> {
    id: NodeId,
    data: &'a NodeData,
    index: usize,
    count: usize,
}

impl<'a> Target<'a> {
    pub fn find(doc: &'a Document, editor: &EditorState) -> Option<Self> {
        let id = editor.selection.active()?;
        let data = &doc.scene.get(id)?.data;
        let ObjectKind::Polygon { mesh, .. } = &data.kind else {
            return None;
        };
        if doc.scene.is_locked(id) {
            return None;
        }
        let selected = editor
            .tag_selection
            .filter(|tag| tag.node == id && tag.kind == TagKind::VertexColour)
            .and_then(|tag| tag.index_in(&data.tags));
        let mut layers = data
            .tags
            .iter()
            .enumerate()
            .filter_map(|(i, t)| matches!(t, Tag::VertexColour(_)).then_some(i));
        let index = if let Some(i) = selected {
            i
        } else if let Some(i) = layers.next() {
            if layers.next().is_some() {
                return None;
            }
            i
        } else {
            data.tags.len()
        };
        Some(Self {
            id,
            data,
            index,
            count: mesh.mesh().point_count(),
        })
    }

    fn layer(&self) -> Option<&VertexColour> {
        match self.data.tags.get(self.index) {
            Some(Tag::VertexColour(c)) => Some(c),
            _ => None,
        }
    }

    pub fn name(&self) -> &str {
        self.layer().map_or(VertexColour::DEFAULT_NAME, |c| c.name.as_str())
    }

    pub fn preview(&self) -> (NodeId, VertexColour) {
        (self.id, self.layer().cloned().unwrap_or_default())
    }

    pub fn start(&self) -> Stroke {
        Stroke {
            id: self.id,
            before: self.data.clone(),
            index: self.index,
            layer: self.layer().cloned().unwrap_or_else(|| VertexColour::white(self.count)),
            sampled: false,
        }
    }
}

impl Stroke {
    pub fn preview(&self) -> (NodeId, VertexColour) {
        (self.id, self.layer.clone())
    }

    pub fn commit(self, doc: &mut Document, editor: &mut EditorState) {
        let Some(node) = doc.scene.get(self.id) else { return };
        if node.data != self.before || doc.scene.is_locked(self.id) {
            return;
        }
        let mut data = self.before;
        if let Some(Tag::VertexColour(old)) = data.tags.get_mut(self.index) {
            if *old == self.layer {
                return;
            }
            *old = self.layer;
        } else {
            data.tags.push(Tag::VertexColour(self.layer));
        }
        crate::commands::commit(
            doc,
            editor,
            key("Paint Vertex Colours"),
            vec![SceneEdit::SetData { id: self.id, data }],
            |_, _| {},
        );
    }
}

pub(crate) fn fill(doc: &mut Document, editor: &mut EditorState) {
    let Some(mut stroke) = Target::find(doc, editor).map(|t| t.start()) else {
        return;
    };
    let ObjectKind::Polygon { components, .. } = &stroke.before.kind else {
        return;
    };
    let selected = &components.selected().points;
    if selected.is_empty() {
        stroke.layer.values = grid4d_geom::chunked::Chunked::filled(stroke.layer.values.len(), editor.paint.rgba);
    } else {
        for p in selected.iter() {
            if let Some(slot) = stroke.layer.values.get_mut(p) {
                *slot = editor.paint.rgba;
            }
        }
    }
    stroke.commit(doc, editor);
}

/// Keep the prefix on operations which append new points without an origin table.
pub(crate) fn resize(data: &mut NodeData) {
    let ObjectKind::Polygon { mesh, .. } = &data.kind else {
        return;
    };
    for tag in &mut data.tags {
        if let Tag::VertexColour(c) = tag
            && mesh.mesh().point_count() != c.values.len()
        {
            let rgba: Vec<_> = (0..mesh.mesh().point_count()).map(|i| c.at(i)).collect();
            c.values = rgba.as_slice().into();
        }
    }
}

/// A snapshot or export can have extra sculpt or hard-edge points.
/// Its evaluated corners supply the colour of each new point.
pub(crate) fn snapshot(data: &mut NodeData, eval: &grid4d_eval::EvaluatedScene, id: NodeId) {
    let ObjectKind::Polygon { mesh, .. } = &data.kind else {
        data.tags.retain(|t| !matches!(t, Tag::VertexColour(_)));
        return;
    };
    for tag in &mut data.tags {
        if let Tag::VertexColour(c) = tag
            && mesh.mesh().point_count() != c.values.len()
        {
            let mut rgba: Vec<_> = (0..mesh.mesh().point_count()).map(|p| c.at(p)).collect();
            if let Some(samples) = eval.vertex_colours(id, &c.name) {
                for (&point, &colour) in mesh.mesh().corner_points().iter().zip(samples) {
                    rgba[point as usize] = colour;
                }
            }
            c.values = rgba.as_slice().into();
        }
    }
}

#[cfg(test)]
mod tests {
    #![allow(clippy::unwrap_used, reason = "fixtures")]
    use super::*;
    use grid4d_scene::{MeshHandle, Node, Tags};
    #[test]
    fn paint_fill_changes_only_selected_points_of_the_selected_layer() {
        let mut doc = Document::new("Paint");
        let mut editor = EditorState::default();
        let mut node = Node::new(
            "Quad",
            ObjectKind::polygon(MeshHandle::new(grid4d_geom::primitives::plane(4., 4., 1, 1))),
        );
        if let ObjectKind::Polygon { components, .. } = &mut node.data.kind {
            components.make_mut().selected.points.insert(1);
        }
        let mut second = VertexColour::white(4);
        second.name = "Second".into();
        node.data.tags = vec![Tag::VertexColour(VertexColour::white(4)), Tag::VertexColour(second)];
        let id = doc.scene.insert(node);
        editor.selection.set_single(id);
        editor.paint.rgba = [0.4, 0.2, 0.6, 0.8];
        assert!(Target::find(&doc, &editor).is_none());
        editor.tag_selection = crate::TagRef::at(id, &doc.scene.get(id).unwrap().data.tags, 1);
        fill(&mut doc, &mut editor);
        let tags = &doc.scene.get(id).unwrap().data.tags;
        assert_eq!(tags.vertex_colour("Second").unwrap().at(1), editor.paint.rgba);
        assert_eq!(tags.vertex_colour("Second").unwrap().at(0), [1.; 4]);
        assert_eq!(tags.vertex_colour(VertexColour::DEFAULT_NAME).unwrap().at(1), [1.; 4]);
        assert_eq!(editor.history.undo_len(), 1);
    }
}
