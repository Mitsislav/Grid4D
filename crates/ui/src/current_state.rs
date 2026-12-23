//! Current State to Object: copies of objects as the viewport shows them at
//! the current frame — deformed, generated, animated — as plain objects.

use std::collections::HashMap;

use glam::Mat4;
use grid4d_eval::{EvaluatedNode, EvaluatedScene, MeshKey, Overrides, PickShape};
use grid4d_scene::{
    Components, Document, MeshHandle, Node, NodeData, NodeId, ObjectKind, Scene, SplineHandle, Tag, TagKind, Tags,
    Transform,
};

/// One copy to insert.
pub(crate) struct Baked {
    /// The copy it goes under (an index into the list), or `None` for a top
    /// copy, placed right after its original.
    pub(crate) parent: Option<usize>,
    pub(crate) original: NodeId,
    pub(crate) data: NodeData,
}

/// The copies of the topmost selected objects and their visible subtrees, in
/// pre-order (parents before children): what the viewport shows at the current
/// frame, frozen. Deformers and the objects enabled generators consume are
/// left out.
/// `simulated`: the simulation's poses at the current frame; `pictures`: the
/// grey pictures Displace deformers read.
pub(crate) fn bake(
    doc: &Document,
    selection: &[NodeId],
    simulated: &Overrides,
    pictures: &grid4d_eval::Pictures,
) -> Vec<Baked> {
    let frame = f64::from(doc.time.frame());
    let mut eval = EvaluatedScene::new();
    eval.set_frame(frame);
    eval.set_fps(doc.time.fps());
    eval.set_overrides(simulated);
    eval.set_pictures(pictures);
    eval.set_history(crate::history_cache::history_at(doc, frame, pictures));
    // Sculpted objects at the level renders show.
    eval.set_sculpt_level(grid4d_scene::SculptLevel::Render);
    eval.update(&doc.scene);
    let nodes = eval.nodes();
    let mut baked = Vec::new();
    for &root in selection {
        if has_selected_ancestor(&doc.scene, selection, root) {
            continue;
        }
        let Some(start) = nodes.iter().position(|n| n.id == root) else {
            continue;
        };
        let top = nodes[start].depth;
        // The copies of the current ancestors, by depth.
        let mut parents: Vec<(u32, usize)> = Vec::new();
        let mut skip_below: Option<u32> = None;
        for (at, node) in nodes[start..].iter().enumerate() {
            if at > 0 && node.depth <= top {
                break;
            }
            if skip_below.is_some_and(|d| node.depth > d) {
                continue;
            }
            skip_below = None;
            while parents.last().is_some_and(|&(d, _)| d >= node.depth) {
                parents.pop();
            }
            let Some(original) = doc.scene.get(node.id) else {
                continue;
            };
            // Deformers live on in the shapes; consumed inputs in the result.
            if grid4d_eval::is_deformer(&original.data.kind) || (at > 0 && consumed(&doc.scene, node.id)) {
                skip_below = Some(node.depth);
                continue;
            }
            let parent = parents.last().map(|&(_, index)| index);
            parents.push((node.depth, baked.len()));
            let copied = baked.len();
            baked.push(Baked {
                parent,
                original: node.id,
                data: copy(&eval, &doc.scene, node, original, frame, simulated),
            });
            // A Cloner's or an Instance's copy (a Null) holds its clones (the
            // shapes it shows) as objects.
            if original.data.enabled
                && matches!(
                    original.data.kind,
                    ObjectKind::Cloner { .. }
                        | ObjectKind::Instance { .. }
                        | ObjectKind::Matrix { .. }
                        | ObjectKind::TextClones { .. }
                        | ObjectKind::Fracture { .. }
                )
            {
                baked.extend(
                    clone_objects(&eval, &doc.scene, node.id, frame)
                        .into_iter()
                        .map(|data| Baked {
                            parent: Some(copied),
                            original: node.id,
                            data,
                        }),
                );
            }
        }
    }
    baked
}

/// The clones `eval` shows for `cloner` as plain objects placed in the
/// Cloner's space, one per shape (a cloned group gives its parts), named after
/// the object shown and the clone's number (`Cube.0`, `Cube.1`, …): polygon
/// objects of their shapes; a clone of a curve keeps the curve; a Matrix's
/// shown placements as Nulls (`Matrix.0`, …). Nothing for a hidden or
/// disabled Cloner.
pub(crate) fn clone_objects(eval: &EvaluatedScene, scene: &Scene, cloner: NodeId, frame: f64) -> Vec<NodeData> {
    clone_parts(eval, scene, cloner, frame)
        .into_iter()
        .map(|(_, data)| data)
        .collect()
}

/// Which of a Cloner's shapes: the object shown, the clone's number and, when
/// it shows that object more than once (Cloners inside Cloners), which time.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub(crate) struct ClonePlace {
    source: NodeId,
    index: u32,
    nth: u32,
}

/// Numbers the shapes of the clones in `eval`'s order.
#[derive(Default)]
struct Places(HashMap<(NodeId, NodeId, u32), u32>);

impl Places {
    fn next(&mut self, clone: &grid4d_eval::EvaluatedInstance) -> ClonePlace {
        let seen = self.0.entry((clone.owner, clone.source, clone.index)).or_default();
        let nth = *seen;
        *seen += 1;
        ClonePlace {
            source: clone.source,
            index: clone.index,
            nth,
        }
    }
}

/// Where every clone `eval` shows is, by its Cloner and [`ClonePlace`].
pub(crate) fn clone_worlds(eval: &EvaluatedScene) -> HashMap<(NodeId, ClonePlace), Mat4> {
    let mut places = Places::default();
    eval.instances()
        .iter()
        .map(|clone| ((clone.owner, places.next(clone)), clone.world))
        .collect()
}

/// [`clone_objects`] with which clone each is.
pub(crate) fn clone_parts(
    eval: &EvaluatedScene,
    scene: &Scene,
    cloner: NodeId,
    frame: f64,
) -> Vec<(ClonePlace, NodeData)> {
    let Some(world) = eval.nodes().iter().find(|n| n.id == cloner).map(|n| n.world) else {
        return Vec::new();
    };
    let inverse = world.inverse();
    if let Some(node) = scene.get(cloner)
        && matches!(node.data.kind, ObjectKind::Matrix { .. })
    {
        return eval
            .matrix_placements(cloner)
            .enumerate()
            .map(|(index, placed)| {
                let mut data = NodeData::new(format!("{}.{index}", node.data.name), ObjectKind::Null);
                data.transform = Transform::from_matrix(&(inverse * placed));
                let place = ClonePlace {
                    source: cloner,
                    index: u32::try_from(index).unwrap_or(u32::MAX),
                    nth: 0,
                };
                (place, data)
            })
            .collect();
    }
    // A Fracture's piece and its inner faces are one object, the inner faces
    // selected (with Select Inner Faces).
    if let Some(node) = scene.get(cloner)
        && let ObjectKind::Fracture { fracture, .. } = &node.data.kind
    {
        let clones: Vec<_> = eval.instances().iter().filter(|c| c.owner == cloner).collect();
        let mut out = Vec::new();
        let mut start = 0;
        while let Some(first) = clones.get(start) {
            let end = start + clones[start..].iter().take_while(|c| c.index == first.index).count();
            let meshes: Vec<&grid4d_geom::PolyMesh> = clones[start..end]
                .iter()
                .filter_map(|c| match c.drawable.map(|d| d.key) {
                    Some(MeshKey::Polygon(id)) => eval.mesh(id).map(MeshHandle::mesh),
                    _ => None,
                })
                .collect();
            start = end;
            let Some((piece, inner_from)) = joined(&meshes) else {
                continue;
            };
            let mut components = Components::default();
            if fracture.select_inner {
                components
                    .make_mut()
                    .selected
                    .polygons
                    .insert_range(inner_from..piece.face_count());
            }
            let mut data = NodeData::new(format!("{}.{}", node.data.name, first.index), ObjectKind::Null);
            data.display_color = node.data.display_color;
            data.tags = node.data.tags.clone();
            data.transform = Transform::from_matrix(&(inverse * first.world));
            data.kind = ObjectKind::Polygon {
                mesh: MeshHandle::new(piece),
                components,
            };
            out.push((Places::default().next(first), data));
        }
        return out;
    }
    let mut places = Places::default();
    eval.instances()
        .iter()
        .filter(|clone| clone.owner == cloner)
        .filter_map(|clone| {
            let place = places.next(clone);
            let source = scene.get(clone.source)?;
            let mut data = source.data.clone();
            data.name = format!("{}.{}", source.data.name, clone.index);
            data.transform = Transform::from_matrix(&(inverse * clone.world));
            data.tracks.clear();
            data.unkeyed = None;
            let kind = source.data.kind_at(frame);
            data.kind = match clone.drawable.map(|d| d.key) {
                Some(MeshKey::Polygon(id)) => ObjectKind::polygon(eval.mesh(id)?.clone()),
                Some(MeshKey::Curve(_)) => kind.into_owned(),
                Some(_) => ObjectKind::polygon(MeshHandle::new(grid4d_eval::editable_mesh(&kind)?)),
                None => ObjectKind::Null,
            };
            crate::painting::snapshot(&mut data, eval, clone.source);
            Some((place, data))
        })
        .collect()
}

/// `meshes` as one, in order, and where the last one's faces begin (a
/// Fracture's piece, then its inner faces); UVs kept when all have them.
fn joined(meshes: &[&grid4d_geom::PolyMesh]) -> Option<(grid4d_geom::PolyMesh, usize)> {
    let first = meshes.first()?;
    let mut points = Vec::new();
    let mut faces: Vec<Vec<u32>> = Vec::new();
    let mut uvs = Vec::new();
    let mut last_from = 0;
    for mesh in meshes {
        last_from = faces.len();
        let offset = u32::try_from(points.len()).ok()?;
        points.extend_from_slice(mesh.points());
        faces.extend(mesh.faces().map(|f| f.iter().map(|&p| p + offset).collect()));
        uvs.extend_from_slice(mesh.uvs().unwrap_or_default());
    }
    let mut out = grid4d_geom::PolyMesh::from_faces(points, faces).ok()?;
    if uvs.len() == out.corner_count() {
        let _ = out.set_uvs(Some(uvs));
    }
    // A single mesh: no inner faces.
    Some((
        out,
        if meshes.len() > 1 {
            last_from
        } else {
            first.face_count()
        },
    ))
}

/// `true` if an ancestor of `id` is selected too (it goes with that one).
fn has_selected_ancestor(scene: &Scene, selection: &[NodeId], id: NodeId) -> bool {
    let mut at = scene.get(id).and_then(Node::parent);
    while let Some(current) = at {
        if selection.contains(&current) {
            return true;
        }
        at = scene.get(current).and_then(Node::parent);
    }
    false
}

/// `true` if `id` is an input an enabled generator consumes (a cage, a profile).
fn consumed(scene: &Scene, id: NodeId) -> bool {
    let Some(parent) = scene.get(id).and_then(Node::parent).and_then(|p| scene.get(p)) else {
        return false;
    };
    parent.data.kind.is_generator()
        && parent.data.enabled
        && scene
            .index_in_parent(id)
            .is_some_and(|index| index < parent.data.kind.generator_inputs())
}

/// `original` as the viewport shows it at `frame`, with no animation.
fn copy(
    eval: &EvaluatedScene,
    scene: &Scene,
    node: &EvaluatedNode,
    original: &Node,
    frame: f64,
    simulated: &Overrides,
) -> NodeData {
    let mut data = original.data.clone();
    data.transform = original.data.transform_at(frame);
    // A simulated object where the simulation put it, under the same parent.
    // So is one on a path, whose copy needs no path any more.
    let on_path = eval.on_path(node.id).then_some(node.world);
    if on_path.is_some() {
        data.tags.retain(|t| !matches!(t, Tag::AlongPath(_)));
    }
    if let Some(world) = simulated.get(node.id).or(on_path) {
        let parent = original
            .parent()
            .and_then(|p| eval.nodes().iter().find(|n| n.id == p))
            .map_or(Mat4::IDENTITY, |n| n.world);
        data.transform = Transform::from_matrix(&(parent.inverse() * world));
    }
    data.tracks.clear();
    data.unkeyed = None;
    let kind = original.data.kind_at(frame);
    // The surface it shows as a mesh (deformed, generated or its own).
    let shown = node
        .drawable
        .filter(|d| !d.unlit && !d.marker)
        .and_then(|d| match d.key {
            MeshKey::Polygon(id) => eval.mesh(id),
            _ => None,
        })
        .cloned();
    data.kind = match &*kind {
        ObjectKind::Polygon { mesh, components } => match eval.deformed(node.id).or_else(|| eval.sculpted(node.id)) {
            None => kind.clone().into_owned(),
            Some(deformed) => {
                // Deforming and sculpting at level 0 move points only:
                // selections still fit unless hidden polygons were left out
                // of the shape (or a finer level shows).
                let fits = components.hidden().polygons.is_empty()
                    && deformed.mesh().face_count() == mesh.mesh().face_count()
                    && deformed.mesh().point_count() == mesh.mesh().point_count();
                ObjectKind::Polygon {
                    mesh: deformed.clone(),
                    components: if fits {
                        components.clone()
                    } else {
                        Components::default()
                    },
                }
            }
        },
        ObjectKind::SplinePrimitive(primitive) => ObjectKind::Spline {
            spline: SplineHandle::new(primitive.spline()),
            interpolation: primitive.interpolation,
            components: Components::default(),
        },
        ObjectKind::Text(text) => ObjectKind::Spline {
            spline: SplineHandle::new(grid4d_text::text_spline(text)),
            interpolation: text.interpolation,
            components: Components::default(),
        },
        // An Instance's shapes are its clones (added by the caller).
        ObjectKind::Instance { .. } => ObjectKind::Null,
        // A generator of curves: the curve it shows, as an editable spline.
        ObjectKind::SplineBoolean(_) | ObjectKind::Trails(_) => match node.pick {
            PickShape::Curve(curve) if original.data.enabled => eval
                .curve(curve)
                .map_or(ObjectKind::Null, |handle| curve_object(handle.polyline())),
            _ => ObjectKind::Null,
        },
        generator if generator.is_generator() => match shown.filter(|_| original.data.enabled) {
            Some(mesh) => {
                if let Some(colour) = grid4d_eval::generator_color(scene, node.id) {
                    data.display_color = colour;
                }
                take_cage_tags(scene, original, &mut data.tags);
                ObjectKind::polygon(mesh)
            }
            // A disabled generator is a group; an empty one shows nothing.
            None => ObjectKind::Null,
        },
        other => match shown.or_else(|| grid4d_eval::editable_mesh(other).map(MeshHandle::new)) {
            Some(mesh) => ObjectKind::polygon(mesh),
            None => other.clone(),
        },
    };
    crate::painting::snapshot(&mut data, eval, node.id);
    // A sculpted object's copy holds the level it shows: the tag is spent.
    if eval.sculpted(node.id).is_some()
        && let Some(index) = data.tags.iter().position(|t| matches!(t, Tag::Sculpt(_)))
        && let ObjectKind::Polygon { mesh, .. } = &data.kind
    {
        let same_points = matches!(&*kind, ObjectKind::Polygon { mesh: base, .. }
            if base.mesh().point_count() == mesh.mesh().point_count());
        let mesh = mesh.clone();
        data = crate::sculpting::without_tag(&data, index, mesh, same_points);
    }
    data
}

/// A curve a generator made (a Spline Boolean's), as an editable spline of
/// straight lines through its points.
pub(crate) fn curve_object(curve: &grid4d_geom::spline::Polyline) -> ObjectKind {
    ObjectKind::Spline {
        spline: SplineHandle::new(grid4d_geom::spline::Spline::from_polyline(curve)),
        interpolation: grid4d_geom::spline::Interpolation::None,
        components: Components::default(),
    }
}

/// A generator shows its cage's Phong tag and Material tags when it has none
/// of its own.
fn take_cage_tags(scene: &Scene, generator: &Node, tags: &mut Vec<Tag>) {
    let Some(cage) = generator.children().first().and_then(|&c| scene.get(c)) else {
        return;
    };
    for kind in [TagKind::Phong, TagKind::Material] {
        if tags.tag_index(kind).is_none() {
            tags.extend(cage.data.tags.iter().filter(|t| t.kind() == kind).cloned());
        }
    }
}
