//! The Sculpt tag's commands (step 19.3, spec `docs/reference/sculpt-basics.md`):
//! levels added and removed, the level-0 detail folded into the base mesh, a
//! level baked into an object of its own, layers added and removed.
//! `commands::apply` records each as one undo step.

use std::sync::Arc;

use grid4d_geom::{Topology, chunked::Chunked, multires, sculpt::MaskOp};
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
    Mask(MaskOp),
    FromSelection,
    ToSelection,
    FromMap(usize),
    ToMap(Option<usize>),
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
            Self::Mask(MaskOp::Clear) => "Clear Mask",
            Self::Mask(MaskOp::Invert) => "Invert Mask",
            Self::Mask(MaskOp::Grow) => "Grow Mask",
            Self::Mask(MaskOp::Shrink) => "Shrink Mask",
            Self::Mask(MaskOp::Sharpen) => "Sharpen Mask",
            Self::Mask(MaskOp::Blur) => "Blur Mask",
            Self::FromSelection => "Selection to Mask",
            Self::ToSelection => "Mask to Selection",
            Self::FromMap(_) => "Vertex Map to Mask",
            Self::ToMap(Some(_)) => "Mask to Vertex Map",
            Self::ToMap(None) => "Mask to New Vertex Map",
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
            let mut next = tag.subdivided(points);
            if tag.masks[tag.highest()].iter().any(|&v| v != 0.) {
                next.carry_mask(mesh, tag.highest()).ok_or(NO_FINER_LEVEL)?;
            }
            Outcome::Changed(with_tag(next))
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
        SculptOp::Mask(operation) => {
            let level = tag.level(grid4d_scene::SculptLevel::Edit);
            let old = &tag.masks[level];
            let mut next = (**tag).clone();
            if operation == MaskOp::Clear {
                for mask in &mut next.masks {
                    *mask = Chunked::filled(mask.len(), 0.);
                }
            } else {
                let mask = &mut next.masks[level];
                let fine;
                let topology = if level > 0 && matches!(operation, MaskOp::Blur | MaskOp::Grow | MaskOp::Shrink) {
                    let levels =
                        multires::Levels::new(mesh.mesh(), &Default::default(), level).ok_or(NO_FINER_LEVEL)?;
                    fine = Topology::build(levels.mesh(level));
                    &fine
                } else {
                    mesh.topology()
                };
                let read = |i| old.get(i).copied().unwrap_or_default();
                for i in 0..old.len() {
                    let v = operation.value(topology, i, read);
                    if v != read(i)
                        && let Some(slot) = mask.get_mut(i)
                    {
                        *slot = v;
                    }
                }
                next.carry_mask(mesh, level).ok_or(NO_FINER_LEVEL)?;
            }
            Outcome::Changed(with_tag(next))
        }
        SculptOp::FromSelection | SculptOp::FromMap(_) => {
            let mut next = (**tag).clone();
            let weights: Vec<f32> = match op {
                SculptOp::FromMap(i) => {
                    let Some(Tag::VertexMap(map)) = data.tags.get(i) else {
                        return Ok(None);
                    };
                    if !matches!(map.source, MapSource::Stored(_)) {
                        return Ok(None);
                    }
                    (0..mesh.mesh().point_count())
                        .map(|p| map.weight(p).clamp(0., 1.))
                        .collect()
                }
                _ => (0..mesh.mesh().point_count())
                    .map(|p| {
                        if components.selected().points.contains(p) {
                            1.
                        } else {
                            0.
                        }
                    })
                    .collect(),
            };
            next.masks[0] = Chunked::from(weights.as_slice());
            next.carry_mask(mesh, 0).ok_or(NO_FINER_LEVEL)?;
            Outcome::Changed(with_tag(next))
        }
        SculptOp::ToSelection => {
            let mut changed = data.clone();
            if let ObjectKind::Polygon { components, .. } = &mut changed.kind {
                components.make_mut().selected.points = tag.masks[0]
                    .iter()
                    .enumerate()
                    .filter_map(|(i, &v)| (v >= 0.5).then_some(i))
                    .collect();
            }
            Outcome::Changed(changed)
        }
        SculptOp::ToMap(destination) => {
            let mut changed = data.clone();
            let source = MapSource::Stored(Some(tag.masks[0].clone()));
            if let Some(i) = destination {
                let Some(Tag::VertexMap(map)) = changed.tags.get_mut(i) else {
                    return Ok(None);
                };
                if !matches!(map.source, MapSource::Stored(_)) {
                    return Ok(None);
                }
                map.source = source;
            } else {
                let name = crate::commands::unique_tag_name(data, grid4d_scene::TagKind::VertexMap, "Mask");
                changed
                    .tags
                    .push(Tag::VertexMap(grid4d_scene::VertexMap { name, source }));
            }
            Outcome::Changed(changed)
        }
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
        // A skin's weights go on to the points of the level.
        if let ObjectKind::Polygon { mesh: base, .. } = &data.kind
            && baked.tags.iter().any(|t| matches!(t, Tag::Weights(_)))
            && let Some(level) = (1..=multires::MAX_LEVELS).find(|&level| {
                multires::count_at(base.mesh(), base.topology(), level) == Some(mesh.mesh().point_count())
            })
            && let Some(levels) = multires::Levels::new(base.mesh(), &Default::default(), level - 1)
        {
            crate::binding::refine(&mut baked.tags, &levels, level);
        }
        for tag in &mut baked.tags {
            if let Tag::VertexColour(layer) = tag
                && layer.values.len() != mesh.mesh().point_count()
                && let ObjectKind::Polygon { mesh: base, .. } = &data.kind
                && let Some(Tag::Sculpt(sculpt)) = data.tags.get(index)
                && let Some(level) = (1..=sculpt.highest()).find(|&level| {
                    sculpt
                        .masks
                        .get(level)
                        .is_some_and(|mask| mask.len() == mesh.mesh().point_count())
                })
                && let Some(levels) = multires::Levels::new(base.mesh(), &Default::default(), level - 1)
            {
                for i in 0..level {
                    layer.refine(levels.mesh(i));
                }
            }
            if let Tag::VertexMap(map) = tag
                && let MapSource::Stored(weights) = &mut map.source
            {
                *weights = None;
            }
        }
    }
    baked.kind = ObjectKind::Polygon { mesh, components };
    crate::painting::resize(&mut baked);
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
    #![allow(clippy::unwrap_used, reason = "test fixtures")]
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
    fn selection_and_stored_maps_transfer_through_base_points() {
        let mut data = sculpted();
        let ObjectKind::Polygon { components, .. } = &mut data.kind else {
            panic!()
        };
        components.make_mut().selected.points.insert(0);
        let masked = changed(apply(&data, SculptOp::FromSelection));
        let fine = changed(apply(&masked, SculptOp::Subdivide));
        let values = &tag(&fine).masks[1];
        assert_eq!(values.iter().filter(|&&m| m == 0.5).count(), 3);
        assert_eq!(values.iter().filter(|&&m| m == 0.25).count(), 3);
        let exported = changed(apply(&fine, SculptOp::ToMap(None)));
        let cleared = changed(apply(&exported, SculptOp::Mask(MaskOp::Clear)));
        let empty = changed(apply(&cleared, SculptOp::ToSelection));
        assert!(parts(&empty).unwrap().1.selected().points.is_empty());
        let restored = changed(apply(&empty, SculptOp::FromMap(1)));
        assert_eq!(tag(&restored).masks, tag(&fine).masks);
        let selected = changed(apply(&restored, SculptOp::ToSelection));
        assert_eq!(
            parts(&selected).unwrap().1.selected().points.iter().collect::<Vec<_>>(),
            [0]
        );
        let inverted = changed(apply(&selected, SculptOp::Mask(MaskOp::Invert)));
        let replaced = changed(apply(&inverted, SculptOp::ToMap(Some(1))));
        let Tag::VertexMap(map) = &replaced.tags[1] else {
            panic!()
        };
        assert_eq!((map.weight(0), map.weight(1)), (0., 1.));
    }

    #[test]
    fn mask_filters_read_the_complete_previous_ring() {
        let mut data = sculpted();
        let Tag::Sculpt(tag) = &mut data.tags[0] else { panic!() };
        *Arc::make_mut(tag).masks[0].get_mut(0).unwrap() = 1.;
        let run = |d: &NodeData, op| changed(apply(d, SculptOp::Mask(op)));
        let count = |d: &NodeData, value| parts(d).unwrap().3.masks[0].iter().filter(|&&m| m == value).count();
        let grown = run(&data, MaskOp::Grow);
        assert_eq!(count(&grown, 1.), 4);
        assert_eq!(run(&grown, MaskOp::Shrink), data);
        let blurred = run(&data, MaskOp::Blur);
        assert_eq!(count(&blurred, 0.25), 4);
        assert_eq!(count(&run(&blurred, MaskOp::Sharpen), 0.), 8);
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
    fn vertex_colours_follow_the_baked_sculpt_level() {
        let mut data = sculpted();
        let mut c = grid4d_scene::VertexColour::white(8);
        *c.values.get_mut(0).unwrap() = [0.; 4];
        data.tags.push(Tag::VertexColour(c));
        let one = changed(apply(&data, SculptOp::Subdivide));
        let baked = baked_for_render(&one).unwrap();
        let Tag::VertexColour(layer) = &baked.tags[0] else {
            panic!("point colours")
        };
        assert_eq!(layer.values.len(), 26);
        assert_eq!(layer.at(0), [0.; 4]);
        assert_eq!(layer.values.iter().filter(|&&v| v == [0.5; 4]).count(), 3);
        assert_eq!(layer.values.iter().filter(|&&v| v == [0.75; 4]).count(), 3);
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
