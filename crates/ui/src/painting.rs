//! Colours stay private until release. A weight stroke publishes its changed
//! chunks once per frame so dependent fields and deformers see them.
use crate::{EditorState, i18n::key};
use grid4d_geom::chunked::Chunked;
use grid4d_render::PaintPreview;
use grid4d_scene::{Document, NodeData, NodeId, ObjectKind, SceneEdit, Tag, TagKind, VertexColour};
use grid4d_scene::{MapSource, VertexMap};

#[derive(Debug)]
pub(crate) struct Stroke {
    id: NodeId,
    before: NodeData,
    index: usize,
    pub layer: PaintPreview,
    name: String,
    live: Option<NodeData>,
    pub sampled: bool,
}

/// Resolve the target without copying node data or allocating a white array on idle frames.
pub(crate) struct Target<'a> {
    id: NodeId,
    data: &'a NodeData,
    index: usize,
    count: usize,
    weights: bool,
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
        let weights = editor.paints_weights(doc);
        let kind = if weights {
            TagKind::VertexMap
        } else {
            TagKind::VertexColour
        };
        let selected = editor
            .tag_selection
            .filter(|tag| tag.node == id && tag.kind == kind)
            .and_then(|tag| tag.index_in(&data.tags));
        let mut layers = data
            .tags
            .iter()
            .enumerate()
            .filter_map(|(i, t)| (t.kind() == kind).then_some(i));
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
        if matches!(
            data.tags.get(index),
            Some(Tag::VertexMap(VertexMap {
                source: MapSource::Fields(_),
                ..
            }))
        ) {
            return None;
        }
        Some(Self {
            weights,
            id,
            data,
            index,
            count: mesh.mesh().point_count(),
        })
    }

    pub fn name(&self) -> &str {
        match self.data.tags.get(self.index) {
            Some(Tag::VertexColour(c)) => &c.name,
            Some(Tag::VertexMap(m)) => &m.name,
            _ if self.weights => VertexMap::DEFAULT_NAME,
            _ => VertexColour::DEFAULT_NAME,
        }
    }

    pub fn preview(&self) -> (NodeId, PaintPreview) {
        let layer = match self.data.tags.get(self.index) {
            Some(Tag::VertexColour(c)) => PaintPreview::Colour(c.clone()),
            Some(Tag::VertexMap(VertexMap {
                source: MapSource::Stored(Some(w)),
                ..
            })) => PaintPreview::Weights(w.clone()),
            _ if self.weights => PaintPreview::Weights(Default::default()),
            _ => PaintPreview::Colour(Default::default()),
        };
        (self.id, layer)
    }

    pub fn start(&self) -> Stroke {
        let layer = match self.data.tags.get(self.index) {
            Some(Tag::VertexMap(map)) => PaintPreview::Weights(map.stored(self.count).unwrap_or_default()),
            // A take's colours can be older than the mesh it shares with Main.
            Some(Tag::VertexColour(c)) => {
                let mut c = c.clone();
                c.fit(self.count);
                PaintPreview::Colour(c)
            }
            _ if self.weights => PaintPreview::Weights(Chunked::filled(self.count, 0.)),
            _ => PaintPreview::Colour(VertexColour::white(self.count)),
        };
        Stroke {
            id: self.id,
            before: self.data.clone(),
            index: self.index,
            layer,
            name: self.name().to_owned(),
            sampled: false,
            live: None,
        }
    }
}

impl Stroke {
    pub fn preview(&self) -> (NodeId, PaintPreview) {
        (self.id, self.layer.clone())
    }

    pub fn matches(&self, target: &Target<'_>) -> bool {
        self.id == target.id
            && self.index == target.index
            && matches!(self.layer, PaintPreview::Weights(_)) == target.weights
            && target.data == self.live.as_ref().unwrap_or(&self.before)
    }

    fn data(&self) -> NodeData {
        let mut data = self.before.clone();
        let tag = match &self.layer {
            PaintPreview::Colour(c) => Tag::VertexColour(c.clone()),
            PaintPreview::Weights(w) => Tag::VertexMap(VertexMap {
                name: self.name.clone(),
                source: MapSource::Stored(Some(w.clone())),
            }),
        };
        if let Some(slot) = data.tags.get_mut(self.index) {
            *slot = tag;
        } else {
            data.tags.push(tag);
        }
        data
    }

    pub fn publish(&mut self, doc: &mut Document) {
        if self.sampled && matches!(self.layer, PaintPreview::Weights(_)) {
            let data = self.data();
            if doc
                .apply(SceneEdit::SetData {
                    id: self.id,
                    data: data.clone(),
                })
                .is_ok()
            {
                self.live = Some(data);
                self.sampled = false;
            }
        }
    }

    pub fn cancel(self, doc: &mut Document) {
        if let Some(live) = self.live
            && doc.scene.get(self.id).is_some_and(|n| n.data == live)
        {
            let _ = doc.apply(SceneEdit::SetData {
                id: self.id,
                data: self.before,
            });
        }
    }

    pub fn commit(self, doc: &mut Document, editor: &mut EditorState) {
        if let Some(live) = self.live {
            if live != self.before {
                editor.commands.push(crate::EditorCommand::CommitLive {
                    inverse: SceneEdit::SetData {
                        id: self.id,
                        data: self.before,
                    },
                    label: key("Paint Vertex Weights"),
                });
            }
            return;
        }
        if !self.sampled
            || doc.scene.is_locked(self.id)
            || !doc.scene.get(self.id).is_some_and(|n| n.data == self.before)
        {
            return;
        }
        let data = self.data();
        if data == self.before {
            return;
        }
        let label = match self.layer {
            PaintPreview::Colour(_) => key("Paint Vertex Colours"),
            PaintPreview::Weights(_) => key("Paint Vertex Weights"),
        };
        crate::commands::commit(
            doc,
            editor,
            label,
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
    stroke.sampled = match &mut stroke.layer {
        PaintPreview::Colour(c) => fill_values(&mut c.values, selected, editor.paint.rgba),
        PaintPreview::Weights(w) => fill_values(w, selected, editor.weight.weight.clamp(0., 1.)),
    };
    stroke.commit(doc, editor);
}

fn fill_values<T: Copy + PartialEq>(values: &mut Chunked<T>, selected: &grid4d_geom::BitSet, value: T) -> bool {
    if selected.is_empty() {
        if values.iter().all(|&v| v == value) {
            return false;
        }
        *values = Chunked::filled(values.len(), value);
        return true;
    }
    let mut changed = false;
    for i in selected.iter() {
        if values.get(i) != Some(&value)
            && let Some(slot) = values.get_mut(i)
        {
            *slot = value;
            changed = true;
        }
    }
    changed
}

/// Keep the prefix on operations which append new points without an origin table.
pub(crate) fn resize(data: &mut NodeData) {
    let ObjectKind::Polygon { mesh, .. } = &data.kind else {
        return;
    };
    let points = data.tags.iter().find_map(|tag| match tag {
        Tag::Weights(weights) => Some(weights.table().point_count()),
        _ => None,
    });
    if let Some(points) = points.filter(|&points| points != mesh.mesh().point_count()) {
        crate::binding::carry(&mut data.tags, mesh.mesh(), |p| (p < points).then_some(p));
    }
    for tag in &mut data.tags {
        if let Tag::VertexColour(c) = tag {
            c.fit(mesh.mesh().point_count());
        }
    }
}

/// A snapshot or export can have extra sculpt or hard-edge points.
/// Its evaluated corners supply the colour of each new point. What a skin
/// did is in the shape already: the copy is not bound.
pub(crate) fn snapshot(data: &mut NodeData, eval: &grid4d_eval::EvaluatedScene, id: NodeId) {
    data.tags.retain(|t| !matches!(t, Tag::Weights(_)));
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
    fn weight_fill_respects_selection_and_leaves_field_maps_intact() {
        use grid4d_geom::field::{Blend, FieldLayer, LayerSource};
        let mut doc = Document::new("Weights");
        let mut editor = EditorState::default();
        let mut node = Node::new(
            "Quad",
            ObjectKind::polygon(MeshHandle::new(grid4d_geom::primitives::plane(2., 2., 1, 1))),
        );
        if let ObjectKind::Polygon { components, .. } = &mut node.data.kind {
            components.make_mut().selected.points.insert(1);
        }
        let driven = Tag::VertexMap(VertexMap {
            name: "Driven".into(),
            source: MapSource::Fields(grid4d_scene::FieldList {
                layers: vec![FieldLayer::new(LayerSource::Map("Stored".into()), Blend::Normal)],
            }),
        });
        node.data.tags = vec![
            driven.clone(),
            Tag::VertexMap(VertexMap {
                name: "Stored".into(),
                source: MapSource::Stored(None),
            }),
        ];
        let id = doc.scene.insert(node);
        editor.selection.set_single(id);
        editor.weight.weight = 0.25;
        for i in [0, 1] {
            editor.tag_selection = crate::TagRef::at(id, &doc.scene.get(id).unwrap().data.tags, i);
            fill(&mut doc, &mut editor);
            assert_eq!(editor.history.undo_len(), i);
        }
        let tags = &doc.scene.get(id).unwrap().data.tags;
        assert_eq!(tags[0], driven);
        let stored = tags.vertex_map("Stored").unwrap();
        assert_eq!(stored.weight(1), 0.25);
        assert_eq!(stored.weight(0), 0.);
        if let ObjectKind::Polygon { components, .. } = &mut doc.scene.get_mut(id).unwrap().data.kind {
            components.make_mut().selected.points = Default::default();
        }
        editor.weight.weight = 0.8;
        fill(&mut doc, &mut editor);
        let tags = &doc.scene.get(id).unwrap().data.tags;
        assert_eq!(tags[0], driven);
        let stored = tags.vertex_map("Stored").unwrap();
        assert!((0..4).all(|p| stored.weight(p) == 0.8));
        fill(&mut doc, &mut editor);
        assert_eq!(editor.history.undo_len(), 2, "repeated fill changes nothing");
    }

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
