//! Objects moving between a document and another format: read from a file to add
//! to a document (File ▸ Merge) or to make a new one from (File ▸ Open), or taken
//! from a document to write (File ▸ Export). A flat list in Object Manager
//! pre-order, each node naming its parent by index.

use std::{collections::HashMap, path::Path};

use glam::{Quat, Vec3, Vec4};
use grid4d_scene::{
    Channel, Document, Layers, MaterialId, MaterialTag, Materials, Node, NodeData, NodeId, ObjectKind, Tag, TextureId,
    Textures, TimeSettings,
};

use crate::{IoError, OPEN_EXTENSIONS, gltf_export, gltf_import, load, motion::Property, obj};

/// Exchange formats carry one layer. Prefer the one the material uses.
pub(crate) fn exchange_colours<'a>(
    data: &'a NodeData,
    material: Option<&grid4d_scene::Material>,
) -> Option<&'a grid4d_scene::VertexColour> {
    use grid4d_scene::Tags;
    if let Some(m) = material
        && !m.vertex_colour.is_empty()
    {
        return data.tags.vertex_colour(&m.vertex_colour);
    }
    data.tags
        .iter()
        .find_map(|tag| if let Tag::VertexColour(c) = tag { Some(c) } else { None })
}

pub(crate) fn link_colours(data: &mut NodeData, materials: &mut Materials) {
    use grid4d_scene::{Tags, VertexColour};
    if data.tags.vertex_colour(VertexColour::DEFAULT_NAME).is_none() {
        return;
    }
    let id = data.tags.material().unwrap_or_else(|| {
        let mut m = grid4d_scene::Material::new(materials.unique_name(VertexColour::DEFAULT_NAME));
        m.color = [1.; 3];
        let id = materials.insert(m);
        data.tags.push(Tag::Material(MaterialTag::new(Some(id))));
        id
    });
    if let Some(m) = materials.get_mut(id) {
        m.vertex_colour = VertexColour::DEFAULT_NAME.into();
    }
}

/// Extensions of the formats [`import`] reads besides Grid4D documents.
pub const IMPORT_EXTENSIONS: [&str; 3] = ["gltf", "glb", "obj"];
/// Extensions of the formats [`export`] writes.
pub const EXPORT_EXTENSIONS: [&str; 3] = ["glb", "gltf", "obj"];

/// Objects read from a file, or to write to one.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Objects {
    /// In Object Manager pre-order: every parent comes before its children.
    pub nodes: Vec<ObjectEntry>,
    /// The materials the nodes' Material tags refer to (their ids are this
    /// table's, not a document's).
    pub materials: Materials,
    /// The textures the materials' channels refer to (their ids are this
    /// table's).
    pub textures: Textures,
    /// The layers the nodes are on (their ids are this table's).
    pub layers: Layers,
    /// For objects taken from a document: each node's id there (parallel to
    /// `nodes`), so object references in tags can be carried over. Empty
    /// otherwise.
    pub sources: Vec<NodeId>,
    /// The frame rate and range the nodes' tracks (and `samples`) are on;
    /// `None` when nothing is animated.
    pub time: Option<TimeSettings>,
    /// To write: the movement of nodes that something else than their own
    /// tracks places (a tag, a simulation, a Cloner).
    pub samples: Vec<Samples>,
}

/// Where a node is at every frame of [`Objects::time`]'s range, in its parent's
/// space, instead of where its own tracks put it. An empty list leaves that
/// property to the tracks.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Samples {
    /// Index in [`Objects::nodes`].
    pub node: usize,
    /// Centimetres.
    pub translations: Vec<Vec3>,
    pub rotations: Vec<Quat>,
    pub scales: Vec<Vec3>,
}

impl Samples {
    pub(crate) fn values(&self, property: Property) -> Vec<Vec4> {
        match property {
            Property::Translation => self.translations.iter().map(|v| v.extend(0.0)).collect(),
            Property::Rotation => self.rotations.iter().map(|&q| Vec4::from(q)).collect(),
            Property::Scale => self.scales.iter().map(|v| v.extend(0.0)).collect(),
        }
    }
}

/// One object of an [`Objects`] list.
#[derive(Clone, Debug, PartialEq)]
pub struct ObjectEntry {
    /// Index of the parent in [`Objects::nodes`] (always an earlier one); `None`
    /// for a top-level object.
    pub parent: Option<usize>,
    pub data: NodeData,
}

impl Objects {
    /// Every object of `doc`, in Object Manager order, with its materials.
    #[must_use]
    pub fn from_document(doc: &Document) -> Self {
        let mut nodes = Vec::new();
        let mut sources = Vec::new();
        let mut index_of: HashMap<NodeId, usize> = HashMap::new();
        let mut stack: Vec<NodeId> = doc.scene.roots().iter().rev().copied().collect();
        while let Some(id) = stack.pop() {
            let Some(node) = doc.scene.get(id) else { continue };
            let parent = node.parent().and_then(|p| index_of.get(&p).copied());
            index_of.insert(id, nodes.len());
            nodes.push(ObjectEntry {
                parent,
                data: node.data.clone(),
            });
            sources.push(id);
            stack.extend(node.children().iter().rev());
        }
        Self {
            nodes,
            materials: doc.scene.materials().clone(),
            textures: doc.scene.textures().clone(),
            layers: doc.scene.layers().clone(),
            sources,
            time: Some(doc.time.settings()),
            samples: Vec::new(),
        }
    }

    /// A new document named `name` holding these objects and materials.
    #[must_use]
    pub fn into_document(self, name: &str) -> Document {
        let mut doc = Document::new(name);
        // A new document: the tables move over with their ids, so tags and
        // channels stay valid.
        *doc.scene.materials_mut() = self.materials;
        *doc.scene.textures_mut() = self.textures;
        *doc.scene.layers_mut() = self.layers;
        if let Some(time) = self.time {
            doc.time.set_settings(time);
        }
        let mut ids: Vec<NodeId> = Vec::with_capacity(self.nodes.len());
        for node in self.nodes {
            let parent = node.parent.and_then(|p| ids.get(p).copied());
            let id = match parent {
                // The parent was just inserted, so this cannot fail; fall back to the top level.
                Some(parent) => doc
                    .scene
                    .insert_child(parent, Node::from_data(node.data.clone()))
                    .unwrap_or_else(|_| doc.scene.insert(Node::from_data(node.data))),
                None => doc.scene.insert(Node::from_data(node.data)),
            };
            ids.push(id);
        }
        let objects: HashMap<NodeId, NodeId> = self.sources.iter().copied().zip(ids.iter().copied()).collect();
        for &id in &ids {
            if let Some(node) = doc.scene.get_mut(id) {
                remap_objects(&mut node.data, |old| objects.get(&old).copied());
            }
        }
        doc
    }

    /// Each node's effective material (its own Material tag's, else its nearest
    /// ancestor's), for exporters.
    #[must_use]
    pub fn effective_materials(&self) -> Vec<Option<MaterialId>> {
        let mut effective: Vec<Option<MaterialId>> = Vec::with_capacity(self.nodes.len());
        for node in &self.nodes {
            let own = grid4d_scene::Tags::material_in(node.data.tags.as_slice(), |m| self.materials.contains(m));
            let inherited = node.parent.and_then(|p| effective.get(p).copied().flatten());
            effective.push(own.or(inherited));
        }
        effective
    }
}

/// What an exported mesh looks like: a material, or a plain display colour (as
/// bits, so it can be a key).
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub(crate) enum Look {
    Material(MaterialId),
    Colour([u32; 3]),
}

/// Rewrites the object references in `data` (tags, a Cloner's object and
/// effectors, a light's linked objects, a camera's focus object) through `map` (a reference `map` does
/// not know is dropped).
pub fn remap_objects(data: &mut NodeData, map: impl Fn(NodeId) -> Option<NodeId>) {
    for tag in &mut data.tags {
        match tag {
            Tag::Target(target) => {
                target.target = target.target.and_then(&map);
                target.up = target.up.and_then(&map);
            }
            Tag::Ik(ik) => {
                for link in [&mut ik.end, &mut ik.goal, &mut ik.pole] {
                    *link = link.and_then(&map);
                }
            }
            Tag::Constraint(constraint) => {
                for target in &mut constraint.targets {
                    target.object = target.object.and_then(&map);
                }
            }
            Tag::Material(tag) => tag.camera = tag.camera.and_then(&map),
            Tag::AlongPath(path) => path.spline = path.spline.and_then(&map),
            Tag::Weights(weights) => *weights = weights.relinked(&map).into(),
            Tag::VertexMap(grid4d_scene::VertexMap {
                source: grid4d_scene::MapSource::Fields(list),
                ..
            }) => remap_list(list, &map),
            Tag::Phong { .. }
            | Tag::Protection { .. }
            | Tag::Dynamics(_)
            | Tag::VertexColour(_)
            | Tag::VertexMap(_)
            | Tag::Sculpt(_)
            | Tag::CloneSelection(_) => {}
        }
    }
    remap_list(&mut data.fields, &map);
    match &mut data.kind {
        ObjectKind::Cloner { object, effectors, .. } | ObjectKind::Matrix { object, effectors, .. } => {
            *object = object.and_then(&map);
            effectors.retain_mut(|id| map(*id).map(|new| *id = new).is_some());
        }
        ObjectKind::TextClones { effectors, .. } => {
            effectors.retain_mut(|id| map(*id).map(|new| *id = new).is_some());
        }
        ObjectKind::Fracture { source, effectors, .. } => {
            *source = source.and_then(&map);
            effectors.retain_mut(|id| map(*id).map(|new| *id = new).is_some());
        }
        ObjectKind::Trails(trails) => {
            trails.objects.retain_mut(|id| map(*id).map(|new| *id = new).is_some());
        }
        ObjectKind::Light { linking, .. } => {
            linking.objects.retain_mut(|id| map(*id).map(|new| *id = new).is_some());
        }
        ObjectKind::PlainEffector { fields, .. } | ObjectKind::RandomEffector { fields, .. } => {
            remap_list(fields, &map);
        }
        ObjectKind::Effector { fields, effect, .. } => {
            remap_list(fields, &map);
            if let Some(link) = effect.link_mut() {
                *link = link.and_then(&map);
            }
        }
        ObjectKind::Camera { lens, .. } => lens.focus_object = lens.focus_object.and_then(&map),
        ObjectKind::Instance { reference }
        | ObjectKind::FollowSpline { spline: reference, .. }
        | ObjectKind::ProjectToSurface { target: reference, .. } => *reference = reference.and_then(&map),
        _ => {}
    }
}

/// A field list's object layers through `map` (a layer naming an object `map`
/// does not know is dropped).
fn remap_list(list: &mut grid4d_scene::FieldList, map: impl Fn(NodeId) -> Option<NodeId>) {
    list.layers.retain_mut(|layer| match &mut layer.source {
        grid4d_scene::LayerSource::Object(id) => map(*id).map(|new| *id = new).is_some(),
        _ => true,
    });
}

/// Whether `data` refers to other objects (see [`remap_objects`]).
#[must_use]
pub fn refers_to_objects(data: &NodeData) -> bool {
    let tags = data.tags.iter().any(|t| {
        matches!(
            t,
            Tag::Target(grid4d_scene::Target { target: Some(_), .. })
                | Tag::Target(grid4d_scene::Target { up: Some(_), .. })
                | Tag::Ik(grid4d_scene::Ik { end: Some(_), .. })
                | Tag::Ik(grid4d_scene::Ik { goal: Some(_), .. })
                | Tag::Ik(grid4d_scene::Ik { pole: Some(_), .. })
                | Tag::AlongPath(grid4d_scene::AlongPath { spline: Some(_), .. })
                | Tag::Material(MaterialTag { camera: Some(_), .. })
        ) || matches!(t, Tag::Constraint(c) if c.targets.iter().any(|t| t.object.is_some()))
            || matches!(t, Tag::Weights(w) if w.influences().iter().any(|i| i.object.is_some()))
            || matches!(t, Tag::VertexMap(grid4d_scene::VertexMap {
            source: grid4d_scene::MapSource::Fields(list),
            ..
        }) if list.objects().next().is_some())
    }) || data.fields.objects().next().is_some();
    let kind = match &data.kind {
        ObjectKind::Cloner { object, effectors, .. } | ObjectKind::Matrix { object, effectors, .. } => {
            object.is_some() || !effectors.is_empty()
        }
        ObjectKind::TextClones { effectors, .. } => !effectors.is_empty(),
        ObjectKind::Fracture { source, effectors, .. } => source.is_some() || !effectors.is_empty(),
        ObjectKind::Trails(trails) => !trails.objects.is_empty(),
        ObjectKind::Light { linking, .. } => !linking.objects.is_empty(),
        ObjectKind::PlainEffector { fields, .. } | ObjectKind::RandomEffector { fields, .. } => {
            fields.objects().next().is_some()
        }
        ObjectKind::Effector { fields, effect, .. } => effect.link().is_some() || fields.objects().next().is_some(),
        ObjectKind::Camera { lens, .. } => lens.focus_object.is_some(),
        ObjectKind::Instance { reference }
        | ObjectKind::FollowSpline { spline: reference, .. }
        | ObjectKind::ProjectToSurface { target: reference, .. } => reference.is_some(),
        _ => false,
    };
    tags || kind
}

/// Rewrites an Environment's, a Displace's, a Picture field's or a Picture
/// effector's texture in `data` through `map`
/// (a reference `map` does not know is dropped).
pub fn remap_object_textures(data: &mut NodeData, map: impl Fn(TextureId) -> Option<TextureId>) {
    match &mut data.kind {
        ObjectKind::Environment(environment) => environment.texture = environment.texture.and_then(map),
        ObjectKind::Displace { texture, .. }
        | ObjectKind::Field { texture, .. }
        | ObjectKind::Effector {
            effect: grid4d_scene::EffectorType::Picture { texture, .. },
            ..
        } => *texture = texture.and_then(map),
        _ => {}
    }
}

/// Rewrites the material references in `data`'s tags through `map` (a reference
/// `map` does not know is dropped).
pub fn remap_materials(data: &mut NodeData, map: impl Fn(MaterialId) -> Option<MaterialId>) {
    for tag in &mut data.tags {
        if let Tag::Material(tag) = tag {
            tag.material = tag.material.and_then(&map);
        }
    }
    if let ObjectKind::Fracture { inner, .. } = &mut data.kind {
        *inner = inner.and_then(&map);
    }
}

/// Rewrites the texture references of `materials`' channels through `map` (a
/// reference `map` does not know is dropped).
pub fn remap_textures(materials: &mut Materials, map: impl Fn(TextureId) -> Option<TextureId>) {
    let ids: Vec<MaterialId> = materials.ids().to_vec();
    for id in ids {
        let Some(material) = materials.get_mut(id) else {
            continue;
        };
        for channel in Channel::ALL {
            let slot = material.map_mut(channel);
            *slot = slot.and_then(|s| map(s.texture).map(|texture| grid4d_scene::TextureSlot { texture, ..s }));
        }
    }
}

/// `true` if `path` has an extension of [`IMPORT_EXTENSIONS`] (any letter case).
#[must_use]
pub fn is_importable(path: &Path) -> bool {
    has_extension(path, &IMPORT_EXTENSIONS)
}

fn has_extension(path: &Path, extensions: &[&str]) -> bool {
    path.extension()
        .is_some_and(|ext| extensions.iter().any(|known| ext.eq_ignore_ascii_case(known)))
}

/// The objects of a glTF (`.gltf`, `.glb`) or Wavefront OBJ file, or of a Grid4D
/// document. `into` is the time of the document they go in: a glTF file's
/// animation (in seconds) becomes keys at its rate, from its first frame. With
/// `None` the file's own rate is found and [`Objects::time`] says it.
///
/// # Errors
///
/// [`IoError`] if the file cannot be read, is not in a supported format or is
/// broken (see `docs/reference/interchange-gltf.md`).
pub fn import(path: &Path, into: Option<TimeSettings>) -> Result<Objects, IoError> {
    if has_extension(path, &OPEN_EXTENSIONS) {
        return load(path).map(|doc| Objects::from_document(&doc));
    }
    if !is_importable(path) {
        return Err(IoError::Invalid(format!(
            "unsupported file type (Grid4D reads .{}, .gltf, .glb and .obj)",
            crate::EXTENSION
        )));
    }
    let bytes = crate::read_file(path)?;
    if has_extension(path, &["obj"]) {
        let name = path
            .file_stem()
            .map_or_else(|| "Object".into(), |s| s.to_string_lossy());
        return obj::import_obj(&bytes, path.parent(), &name);
    }
    gltf_import::import_gltf(&bytes, path.parent(), into)
}

/// Writes `objects` to `path` in the format its extension names: `.glb`, `.gltf`
/// (+ `.bin`) or `.obj` (+ `.mtl`).
///
/// # Errors
///
/// [`IoError::Invalid`] for an unknown extension or non-finite numbers,
/// [`IoError::Io`] if a file cannot be written.
pub fn export(objects: &Objects, path: &Path) -> Result<(), IoError> {
    if has_extension(path, &["obj"]) {
        obj::export_obj(objects, path)
    } else if has_extension(path, &["glb", "gltf"]) {
        gltf_export::export_gltf(objects, path)
    } else {
        Err(IoError::Invalid("export as .glb, .gltf or .obj".to_owned()))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn vertex_colour_exchange_preserves_glb_alpha_and_obj_rgb_across_uv_seams() {
        use grid4d_scene::{MeshHandle, Tags, VertexColour};
        let mut doc = Document::new("Colours");
        let mesh = grid4d_geom::primitives::cube(Vec3::splat(2.), [1, 1, 1]);
        let mut layer = VertexColour::white(mesh.point_count());
        for (i, p) in mesh.points().iter().enumerate() {
            *layer.values.get_mut(i).unwrap() = [p.x, p.y, p.z, 0.5].map(|v| v * 0.5 + 0.5);
        }
        let mut node = Node::new("Painted", ObjectKind::polygon(MeshHandle::new(mesh)));
        node.data.tags.push(Tag::VertexColour(layer));
        doc.scene.insert(node);
        let objects = Objects::from_document(&doc);
        let glb = gltf_export::glb_bytes(&objects).unwrap();
        let (obj, _) = obj::obj_text(&objects, None).unwrap();
        for (back, alpha) in [
            (gltf_import::import_gltf(&glb, None, None).unwrap(), 0.75),
            (obj::import_obj(obj.as_bytes(), None, "Cube").unwrap(), 1.),
        ] {
            let data = &back.nodes[0].data;
            let ObjectKind::Polygon { mesh, .. } = &data.kind else {
                panic!("mesh")
            };
            let material = back.materials.get(data.tags.material().unwrap()).unwrap();
            let colours = data.tags.vertex_colour(&material.vertex_colour).unwrap();
            assert_eq!(colours.values.len(), 8);
            for (i, p) in mesh.mesh().points().iter().enumerate() {
                let rgb = p.to_array().map(|v| v * 0.5 + 0.5);
                assert_eq!(colours.at(i), [rgb[0], rgb[1], rgb[2], alpha]);
            }
        }
    }

    #[test]
    fn a_document_round_trips_through_its_object_list() {
        let doc = Document::with_demo_scene();
        let imported = Objects::from_document(&doc);
        assert_eq!(imported.nodes.len(), doc.scene.len());
        let group = imported.nodes.iter().position(|n| n.data.name == "Group").unwrap();
        let children: Vec<&str> = imported
            .nodes
            .iter()
            .filter(|n| n.parent == Some(group))
            .map(|n| n.data.name.as_str())
            .collect();
        assert_eq!(children, ["Cylinder", "Box"]);
        assert!(
            imported
                .nodes
                .iter()
                .enumerate()
                .all(|(i, n)| n.parent.is_none_or(|p| p < i))
        );

        let back = imported.clone().into_document("Copy");
        assert_eq!(Objects::from_document(&back), imported);
        assert_eq!(back.name, "Copy");
    }

    #[test]
    fn materials_are_inherited_and_carried_into_new_documents() {
        use grid4d_scene::{Material, Tag};
        let mut doc = Document::with_demo_scene();
        let red = doc.scene.materials_mut().insert(Material::new("Red"));
        let id = |doc: &Document, name: &str| doc.scene.iter().find(|(_, n)| n.data.name == name).unwrap().0;
        let (group, cube, boxed) = (id(&doc, "Group"), id(&doc, "Cube"), id(&doc, "Box"));
        doc.scene.get_mut(group).unwrap().data.tags = vec![Tag::Material(MaterialTag::new(Some(red)))];
        // The Cube aims at the Box: an object reference.
        doc.scene.get_mut(cube).unwrap().data.tags = vec![Tag::Target(grid4d_scene::Target {
            target: Some(boxed),
            ..grid4d_scene::Target::default()
        })];
        let objects = Objects::from_document(&doc);
        let effective = objects.effective_materials();
        for (node, material) in objects.nodes.iter().zip(&effective) {
            let expected = matches!(node.data.name.as_str(), "Group" | "Cylinder" | "Box").then_some(red);
            assert_eq!(*material, expected, "{}", node.data.name);
        }

        let copy = objects.into_document("Copy");
        let copy_group = id(&copy, "Group");
        assert_eq!(copy.scene.effective_material(id(&copy, "Box")), Some(red));
        assert_eq!(copy.scene.materials().get(red).unwrap().name, "Red");
        assert_eq!(copy.scene.get(copy_group).unwrap().data.tags.len(), 1);
        let aim = grid4d_scene::Tags::target(copy.scene.get(id(&copy, "Cube")).unwrap().data.tags.as_slice());
        assert_eq!(
            aim.and_then(|a| a.target),
            Some(id(&copy, "Box")),
            "the reference follows its object"
        );
    }

    #[test]
    fn importable_paths_and_unsupported_ones() {
        assert!(is_importable(Path::new("model.GLB")));
        assert!(is_importable(Path::new("dir/model.gltf")));
        assert!(is_importable(Path::new("model.OBJ")));
        assert!(!is_importable(Path::new("model.fbx")));
        let err = import(Path::new("model.fbx"), None).unwrap_err();
        assert!(err.to_string().contains("unsupported"), "{err}");
    }
}
