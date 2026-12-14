//! The Sculpt tag's commands (step 19.3, spec `docs/reference/sculpt-basics.md`):
//! levels added and removed, the level-0 detail folded into the base mesh, a
//! level baked into an object of its own, layers added and removed.
//! `commands::apply` records each as one undo step.

use std::sync::Arc;

use grid4d_geom::multires;
use grid4d_scene::{Components, MapSource, MeshHandle, NodeData, ObjectKind, Sculpt, Tag};

use crate::i18n::key;

/// A Sculpt tag command.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum SculptOp {
    /// A finer level above the highest (zero offsets in every layer).
    Subdivide,
    /// The highest level and its detail removed.
    RemoveHighestLevel,
    /// The level-0 offsets of the layers that count moved into the object's
    /// points (finer detail rides along: it lies in the surface's frames).
    ApplyToBase,
    /// The Edit level as it shows, a polygon object of its own after the
    /// original, without the tag.
    BakeLevelToObject,
    /// A new layer of zero offsets, made active.
    AddLayer,
    /// The active layer removed (never the Base layer).
    RemoveLayer,
}

impl SculptOp {
    /// The undo step's name.
    #[must_use]
    pub const fn label(self) -> &'static str {
        match self {
            Self::Subdivide => "Subdivide",
            Self::RemoveHighestLevel => "Remove Highest Level",
            Self::ApplyToBase => "Apply to Base",
            Self::BakeLevelToObject => "Bake Level to Object",
            Self::AddLayer => "Add Sculpt Layer",
            Self::RemoveLayer => "Remove Sculpt Layer",
        }
    }
}

/// What a command makes of a sculpted object.
#[derive(Debug)]
pub(crate) enum Outcome {
    /// The object changed.
    Changed(NodeData),
    /// A new object to insert after it.
    Baked(NodeData),
}

/// Why a command did nothing: a message key.
pub(crate) const NO_FINER_LEVEL: &str = key("The mesh cannot be subdivided further: the next level would be too large");
pub(crate) const NO_LEVEL: &str = key("The tag has no level above the base mesh");
pub(crate) const TOO_MANY_LAYERS: &str = key("A Sculpt tag holds at most 32 layers");
pub(crate) const BASE_LAYER_STAYS: &str = key("The Base layer cannot be removed");

/// The polygon object's mesh, components and Sculpt tag (its place in the tags).
fn parts(data: &NodeData) -> Option<(&MeshHandle, &Components, usize, &Arc<Sculpt>)> {
    let ObjectKind::Polygon { mesh, components } = &data.kind else {
        return None;
    };
    let (index, tag) = data.tags.iter().enumerate().find_map(|(i, t)| match t {
        Tag::Sculpt(tag) => Some((i, tag)),
        _ => None,
    })?;
    Some((mesh, components, index, tag))
}

/// `op` on polygon object `data`'s Sculpt tag: `Ok(None)` when it has none,
/// `Err` with a message key when the command cannot be done.
pub(crate) fn apply(data: &NodeData, op: SculptOp) -> Result<Option<Outcome>, &'static str> {
    let Some((mesh, components, index, tag)) = parts(data) else {
        return Ok(None);
    };
    let with_tag = |tag: Sculpt| {
        let mut changed = data.clone();
        changed.tags[index] = Tag::Sculpt(Arc::new(tag));
        changed
    };
    let outcome = match op {
        SculptOp::Subdivide => {
            let level = tag.highest() + 1;
            let points = multires::count_at(mesh.mesh(), mesh.topology(), level).ok_or(NO_FINER_LEVEL)?;
            Outcome::Changed(with_tag(tag.subdivided(points)))
        }
        SculptOp::RemoveHighestLevel => Outcome::Changed(with_tag(tag.without_highest().ok_or(NO_LEVEL)?)),
        SculptOp::ApplyToBase => {
            let (base, tag) = tag.applied_to_base(mesh);
            let mut changed = with_tag(tag);
            changed.kind = ObjectKind::Polygon {
                mesh: base,
                components: components.clone(),
            };
            Outcome::Changed(changed)
        }
        SculptOp::BakeLevelToObject => {
            let level = tag.level(grid4d_scene::SculptLevel::Edit);
            let baked = grid4d_eval::sculpt_mesh(mesh, components, tag, level).ok_or(NO_FINER_LEVEL)?;
            Outcome::Baked(without_tag(data, index, MeshHandle::new(baked), level == 0))
        }
        SculptOp::AddLayer => Outcome::Changed(with_tag(tag.with_layer(tag.new_layer_name()).ok_or(TOO_MANY_LAYERS)?)),
        SculptOp::RemoveLayer => Outcome::Changed(with_tag(tag.without_layer(tag.active).ok_or(BASE_LAYER_STAYS)?)),
    };
    Ok(Some(outcome))
}

/// `data` holding `mesh` without its Sculpt tag (at `tags[index]`). With
/// `same_points` (level 0) its components and Vertex Maps still fit and are
/// kept; otherwise its selections, hidden parts, creases and seams are gone
/// and stored Vertex Maps start empty.
pub(crate) fn without_tag(data: &NodeData, index: usize, mesh: MeshHandle, same_points: bool) -> NodeData {
    let mut baked = data.clone();
    baked.tags.remove(index);
    let components = match &data.kind {
        ObjectKind::Polygon { components, .. } if same_points => components.clone(),
        _ => Components::default(),
    };
    if !same_points {
        for tag in &mut baked.tags {
            if let Tag::VertexMap(map) = tag
                && let MapSource::Stored(weights) = &mut map.source
            {
                *weights = None;
            }
        }
    }
    baked.kind = ObjectKind::Polygon { mesh, components };
    baked
}

/// Object `data` as its Sculpt tag shows it at the Render level, the tag
/// gone (Make Editable); `None` without an enabled tag or when the level
/// cannot be built.
pub(crate) fn baked_for_render(data: &NodeData) -> Option<NodeData> {
    let (mesh, components, index, tag) = parts(data)?;
    if !tag.enabled {
        return None;
    }
    let level = tag.level(grid4d_scene::SculptLevel::Render);
    let baked = grid4d_eval::sculpt_mesh(mesh, components, tag, level)?;
    Some(without_tag(data, index, MeshHandle::new(baked), level == 0))
}

#[cfg(test)]
mod tests {
    use super::*;
    use glam::Vec3;
    use grid4d_scene::{Sculpt, SculptLevel};

    fn sculpted() -> NodeData {
        let mesh = grid4d_geom::primitives::cube(Vec3::splat(100.0), [1, 1, 1]);
        let points = mesh.point_count();
        let mut data = NodeData::new(
            "Cube",
            ObjectKind::Polygon {
                mesh: MeshHandle::new(mesh),
                components: Components::default(),
            },
        );
        data.tags.push(Tag::Sculpt(Arc::new(Sculpt::zero(points))));
        data
    }

    fn tag(data: &NodeData) -> &Sculpt {
        parts(data).map(|(_, _, _, t)| t.as_ref()).expect("a tag")
    }

    fn changed(outcome: Result<Option<Outcome>, &'static str>) -> NodeData {
        match outcome {
            Ok(Some(Outcome::Changed(data))) => data,
            other => panic!("not changed: {other:?}"),
        }
    }

    #[test]
    fn levels_come_and_go_and_layers_too() {
        let data = sculpted();
        assert_eq!(apply(&data, SculptOp::RemoveHighestLevel).err(), Some(NO_LEVEL));
        let one = changed(apply(&data, SculptOp::Subdivide));
        let two = changed(apply(&one, SculptOp::Subdivide));
        assert_eq!(tag(&two).highest(), 2);
        assert_eq!(tag(&two).level(SculptLevel::Edit), 2);
        assert_eq!(tag(&two).layers[0].levels[2].len(), 98);
        let back = changed(apply(&two, SculptOp::RemoveHighestLevel));
        assert_eq!(tag(&back).highest(), 1);

        let layered = changed(apply(&back, SculptOp::AddLayer));
        assert_eq!(tag(&layered).layers.len(), 2);
        assert_eq!(tag(&layered).active, 1);
        assert_eq!(tag(&layered).layers[1].name, "Layer 1");
        let removed = changed(apply(&layered, SculptOp::RemoveLayer));
        assert_eq!(tag(&removed).layers.len(), 1);
        assert_eq!(apply(&removed, SculptOp::RemoveLayer).err(), Some(BASE_LAYER_STAYS));
    }

    #[test]
    fn apply_to_base_moves_the_points_and_clears_level_zero() {
        let mut data = sculpted();
        let mut sculpt = tag(&data).clone();
        *sculpt.layers[0].levels[0].get_mut(0).expect("a point") = Vec3::Y * 5.0;
        data.tags[0] = Tag::Sculpt(Arc::new(sculpt));
        let applied = changed(apply(&data, SculptOp::ApplyToBase));
        let ObjectKind::Polygon { mesh, .. } = &applied.kind else {
            panic!("a polygon object");
        };
        let ObjectKind::Polygon { mesh: before, .. } = &data.kind else {
            panic!("a polygon object");
        };
        assert_eq!(mesh.mesh().points()[0], before.mesh().points()[0] + Vec3::Y * 5.0);
        assert!(mesh.mesh().same_faces(before.mesh()));
        assert_eq!(tag(&applied).layers[0].levels[0].get(0), Some(&Vec3::ZERO));
    }

    #[test]
    fn fading_a_layer_leaves_the_others_intact() {
        let data = changed(apply(
            &changed(apply(&sculpted(), SculptOp::Subdivide)),
            SculptOp::AddLayer,
        ));
        let mut sculpt = tag(&data).clone();
        *sculpt.layers[0].levels[1].get_mut(0).expect("a point") = Vec3::Y * 4.0;
        *sculpt.layers[1].levels[1].get_mut(0).expect("a point") = Vec3::Y * 2.0;
        let shown = |sculpt: &Sculpt| {
            let mut data = data.clone();
            data.tags[0] = Tag::Sculpt(Arc::new(sculpt.clone()));
            let ObjectKind::Polygon { mesh, .. } = baked_for_render(&data).expect("baked").kind else {
                panic!("a polygon object");
            };
            mesh.mesh().points()[0]
        };
        let plain = {
            let mut zero = sculpt.clone();
            zero.layers.iter_mut().for_each(|l| l.enabled = false);
            shown(&zero)
        };
        assert!((shown(&sculpt) - plain).length() > 5.9);
        sculpt.layers[1].strength = 0.5;
        assert!(((shown(&sculpt) - plain).length() - 5.0).abs() < 1e-3);
        sculpt.layers[1].enabled = false;
        assert!(((shown(&sculpt) - plain).length() - 4.0).abs() < 1e-3);
    }

    #[test]
    fn a_level_bakes_into_an_object_without_the_tag() {
        let one = changed(apply(&sculpted(), SculptOp::Subdivide));
        let Ok(Some(Outcome::Baked(baked))) = apply(&one, SculptOp::BakeLevelToObject) else {
            panic!("baked");
        };
        assert!(baked.tags.is_empty());
        let ObjectKind::Polygon { mesh, .. } = &baked.kind else {
            panic!("a polygon object");
        };
        assert_eq!(mesh.mesh().point_count(), 26);
        assert_eq!(mesh.mesh().face_count(), 24);
        let editable = baked_for_render(&one).expect("baked for render");
        assert!(editable.tags.is_empty());
    }
}
