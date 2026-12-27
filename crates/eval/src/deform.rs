//! Deformers in evaluation (see `docs/reference/deformer-basics.md`): which
//! deformers reach an object, the chain of them it goes through, and the
//! deformed mesh, cached per node and rebuilt only when the chain or the
//! source changes. Deformer plugins (`grid4d-plugin`) take their place in the
//! chain like the built-in ones.

use std::{collections::HashMap, sync::Arc};

use glam::{Mat3, Mat4, Vec3};
use grid4d_geom::{
    PolyMesh,
    deform::{Bend, Bulge, Ffd, Taper, Twist},
    deformers::{Displace, Explode, FollowSpline, GreyPicture, ProjectToSurface, Smooth, Surface, Wrap, marker_guide},
    field::{Context, Resolved, ResolvedSource},
    spline::Polyline,
};
use grid4d_plugin::DeformerPlugin;
use grid4d_scene::{
    FieldList, MeshHandle, NodeData, NodeId, ObjectKind, PluginObject, Scene, Skin, SplineHandle, TextureId, Weights,
};

use crate::{
    Poses,
    skin::{Carried, Skins},
};

/// What the editor hands evaluation (see
/// [`crate::EvaluatedScene::set_pictures`]): the grey pictures Displace
/// deformers and Picture fields read (by texture; a texture missing here
/// gives nothing), and the frame rate fields that move with time need.
/// Two are equal when their pictures are (the frame rate is set apart).
#[derive(Clone, Debug, Default)]
pub struct Pictures(HashMap<TextureId, SharedPicture>, u32);

impl PartialEq for Pictures {
    fn eq(&self, other: &Self) -> bool {
        self.0 == other.0
    }
}

impl Pictures {
    /// Gives `texture` its picture (replacing one it had).
    pub fn insert(&mut self, texture: TextureId, picture: Arc<GreyPicture>) {
        self.0.insert(texture, SharedPicture(picture));
    }

    /// `texture`'s picture for a Picture field.
    #[must_use]
    pub fn grey(&self, texture: TextureId) -> Option<grid4d_geom::field::SharedGrey> {
        self.0
            .get(&texture)
            .map(|p| grid4d_geom::field::SharedGrey(Arc::clone(&p.0)))
    }

    /// The frame rate (0 until set: 30).
    #[must_use]
    pub const fn fps(&self) -> u32 {
        self.1
    }

    pub const fn set_fps(&mut self, fps: u32) {
        self.1 = fps;
    }

    /// The seconds at `frame`.
    #[must_use]
    pub fn seconds(&self, frame: f64) -> f32 {
        let fps = if self.1 == 0 { 30 } else { self.1 };
        (frame / f64::from(fps)) as f32
    }

    /// `texture`'s picture, if it has one.
    #[must_use]
    pub fn get(&self, texture: TextureId) -> Option<&Arc<GreyPicture>> {
        self.0.get(&texture).map(|p| &p.0)
    }

    #[must_use]
    pub fn is_empty(&self) -> bool {
        self.0.is_empty()
    }
}

/// A picture compared by identity (the same decoded picture), so comparing
/// chains stays cheap.
#[derive(Clone, Debug)]
pub struct SharedPicture(Arc<GreyPicture>);

impl PartialEq for SharedPicture {
    fn eq(&self, other: &Self) -> bool {
        Arc::ptr_eq(&self.0, &other.0)
    }
}

/// What a Project to Surface deformer pulls points onto: a polygon
/// object's mesh (compared by id) or a primitive's (made when applied),
/// with the matrix from the deformer's space into the target's.
#[derive(Clone, Debug, PartialEq)]
pub(crate) struct Target {
    shape: TargetShape,
    into: Mat4,
}

#[derive(Clone, Debug, PartialEq)]
enum TargetShape {
    Mesh(MeshHandle),
    // Boxed: an object kind is large beside the other deformers.
    Primitive(Box<ObjectKind>),
}

/// A target placed in the deformer's space, for [`ProjectToSurface::apply`].
struct Placed<'a> {
    mesh: &'a MeshHandle,
    into: Mat4,
    back: Mat4,
    normals: Mat3,
}

impl Placed<'_> {
    fn normal(&self, face: u32) -> Vec3 {
        let face = usize::try_from(face).unwrap_or(usize::MAX);
        if face >= self.mesh.mesh().face_count() {
            return Vec3::ZERO;
        }
        (self.normals * self.mesh.mesh().face_normal(face)).normalize_or_zero()
    }
}

impl Surface for Placed<'_> {
    fn nearest(&self, point: Vec3) -> Option<(Vec3, Vec3)> {
        let (at, face) = self.mesh.nearest(self.into.transform_point3(point))?;
        Some((self.back.transform_point3(at), self.normal(face)))
    }

    fn cast(&self, origin: Vec3, dir: Vec3) -> Option<(Vec3, Vec3)> {
        let local_origin = self.into.transform_point3(origin);
        let local_dir = self.into.transform_vector3(dir);
        let hit = self.mesh.raycast(local_origin, local_dir)?;
        let at = local_origin + local_dir * hit.t;
        Some((self.back.transform_point3(at), self.normal(hit.face)))
    }
}

/// `true` if `kind` deforms: a built-in deformer, or an object of an installed
/// deformer plugin.
#[must_use]
pub fn is_deformer(kind: &ObjectKind) -> bool {
    kind.is_deformer()
        || matches!(kind, ObjectKind::Plugin(o) if grid4d_plugin::registry().deformer(&o.type_id).is_some())
}

/// A deformer plugin's object, with its plugin (shared: cloning a chain does
/// not copy its values). Two are equal when their values are.
#[derive(Clone)]
pub(crate) struct PluginDeformer {
    plugin: &'static dyn DeformerPlugin,
    object: Arc<PluginObject>,
}

impl PartialEq for PluginDeformer {
    fn eq(&self, other: &Self) -> bool {
        self.object == other.object
    }
}

impl std::fmt::Debug for PluginDeformer {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        self.object.fmt(f)
    }
}

/// A deformer's parameters, as a chain applies them.
#[derive(Clone, Debug, PartialEq)]
pub(crate) enum Deformer {
    Bend(Bend),
    Twist(Twist),
    Taper(Taper),
    Bulge(Bulge),
    /// With its lattice (shared: cloning does not copy it).
    Ffd(Ffd, SplineHandle),
    Wrap(Wrap),
    /// With its path in the deformer's space (none: nothing moves).
    FollowSpline(FollowSpline, Option<Arc<Polyline>>),
    /// With its picture (none: a Texture source moves nothing).
    Displace(Displace, Option<SharedPicture>),
    /// With its target (none: nothing moves).
    Project(ProjectToSurface, Option<Target>),
    Smooth(Smooth),
    Explode(Explode),
    /// Offsets by point (shared), in the deformed object's space, and their
    /// strength.
    PointOffsets(f32, Arc<[Vec3]>),
    /// With the deformed object's joints and shares (none: not made for an
    /// object yet).
    Skin(Skin, Option<Carried>),
    Plugin(PluginDeformer),
}

impl Deformer {
    /// The deformer `kind` is, if it is one.
    pub(crate) fn of(kind: &ObjectKind) -> Option<Self> {
        match kind {
            ObjectKind::Bend(d) => Some(Self::Bend(*d)),
            ObjectKind::Twist(d) => Some(Self::Twist(*d)),
            ObjectKind::Taper(d) => Some(Self::Taper(*d)),
            ObjectKind::Bulge(d) => Some(Self::Bulge(*d)),
            ObjectKind::Ffd { ffd, lattice, .. } => Some(Self::Ffd(*ffd, lattice.clone())),
            ObjectKind::Wrap(d) => Some(Self::Wrap(*d)),
            ObjectKind::FollowSpline { follow, .. } => Some(Self::FollowSpline(*follow, None)),
            ObjectKind::Displace { displace, .. } => Some(Self::Displace(*displace, None)),
            ObjectKind::ProjectToSurface { project, .. } => Some(Self::Project(*project, None)),
            ObjectKind::Smooth(d) => Some(Self::Smooth(*d)),
            ObjectKind::Explode(d) => Some(Self::Explode(*d)),
            ObjectKind::PointOffsets(d) => Some(Self::PointOffsets(d.strength, Arc::clone(&d.offsets))),
            ObjectKind::Skin(skin) => Some(Self::Skin(*skin, None)),
            ObjectKind::Plugin(object) => grid4d_plugin::registry().deformer(&object.type_id).map(|plugin| {
                Self::Plugin(PluginDeformer {
                    plugin,
                    object: Arc::new(object.clone()),
                })
            }),
            _ => None,
        }
    }

    /// Its box as drawn (deformed by itself).
    pub(crate) fn box_lines(&self) -> Polyline {
        match self {
            Self::Bend(d) => d.box_lines(),
            Self::Twist(d) => d.box_lines(),
            Self::Taper(d) => d.box_lines(),
            Self::Bulge(d) => d.box_lines(),
            Self::Ffd(d, lattice) => d.lattice_lines(&lattice.spline().points),
            Self::Wrap(d) => d.guide(),
            Self::FollowSpline(..)
            | Self::Displace(..)
            | Self::Project(..)
            | Self::Smooth(_)
            | Self::Explode(_)
            | Self::PointOffsets(..)
            | Self::Skin(..) => marker_guide(),
            Self::Plugin(d) => d.plugin.box_lines(&d.object),
        }
    }

    /// The deformer `kind` is (placed by `world_inverse`), with
    /// what it links to resolved: a path in its space, a picture, a target.
    fn resolved(
        scene: &Scene,
        kind: &ObjectKind,
        poses: &Poses,
        world_inverse: Mat4,
        pictures: &Pictures,
    ) -> Option<Self> {
        let mut deformer = Self::of(kind)?;
        match (&mut deformer, kind) {
            (
                Self::FollowSpline(_, path),
                ObjectKind::FollowSpline {
                    spline: Some(spline), ..
                },
            ) => {
                *path = path_of(scene, *spline, poses.frame()).map(|mut line| {
                    let into = world_inverse * poses.world(scene, *spline);
                    line.points.iter_mut().for_each(|p| *p = into.transform_point3(*p));
                    Arc::new(line)
                });
            }
            (
                Self::Displace(_, picture),
                ObjectKind::Displace {
                    texture: Some(texture), ..
                },
            ) => {
                *picture = pictures.0.get(texture).cloned();
            }
            (Self::Project(_, target), ObjectKind::ProjectToSurface { target: Some(node), .. }) => {
                let shape = scene.get(*node).and_then(|n| match &*n.data.kind_at(poses.frame()) {
                    ObjectKind::Polygon { mesh, .. } => Some(TargetShape::Mesh(mesh.clone())),
                    kind => crate::generator::editable_mesh_exists(kind)
                        .then(|| TargetShape::Primitive(Box::new(kind.clone()))),
                });
                *target = shape.map(|shape| Target {
                    shape,
                    into: poses.world(scene, *node).inverse() * world_inverse.inverse(),
                });
            }
            _ => {}
        }
        Some(deformer)
    }

    /// `mesh`, in the deformer's space, deformed.
    fn apply(&self, mesh: &mut PolyMesh) {
        match self {
            Self::Bend(d) => mesh.points_mut().iter_mut().for_each(|p| *p = d.apply(*p)),
            Self::Twist(d) => mesh.points_mut().iter_mut().for_each(|p| *p = d.apply(*p)),
            Self::Taper(d) => mesh.points_mut().iter_mut().for_each(|p| *p = d.apply(*p)),
            Self::Bulge(d) => mesh.points_mut().iter_mut().for_each(|p| *p = d.apply(*p)),
            Self::Ffd(d, lattice) => {
                let lattice = &lattice.spline().points;
                mesh.points_mut().iter_mut().for_each(|p| *p = d.apply(lattice, *p));
            }
            Self::Wrap(d) => mesh.points_mut().iter_mut().for_each(|p| *p = d.apply(*p)),
            Self::FollowSpline(d, path) => {
                if let Some(path) = path {
                    d.apply(mesh.points_mut(), path);
                }
            }
            Self::Displace(d, picture) => d.apply(mesh, picture.as_ref().map(|p| &*p.0)),
            Self::Project(d, Some(target)) => {
                let built;
                let handle = match &target.shape {
                    TargetShape::Mesh(handle) => handle,
                    TargetShape::Primitive(kind) => {
                        let Some(made) = crate::editable_mesh(kind) else { return };
                        built = MeshHandle::new(made);
                        &built
                    }
                };
                let back = target.into.inverse();
                let placed = Placed {
                    mesh: handle,
                    into: target.into,
                    back,
                    normals: Mat3::from_mat4(back).inverse().transpose(),
                };
                d.apply(mesh, &placed);
            }
            Self::Project(_, None) => {}
            Self::Smooth(d) => d.apply(mesh),
            Self::Explode(d) => *mesh = d.apply(mesh),
            // Applied by their link, in the object's space.
            Self::PointOffsets(..) | Self::Skin(..) => {}
            // All at once: a plugin reads its values once per mesh.
            Self::Plugin(d) => {
                d.plugin.deform_checked(&d.object, mesh.points_mut());
            }
        }
    }
}

/// The curve an object rides along: a spline's ([`path_of`]) or an enabled
/// Spline Boolean's, in its own space.
pub(crate) fn path_curve(scene: &Scene, id: NodeId, poses: &Poses) -> Option<Polyline> {
    path_of(scene, id, poses.frame()).or_else(|| {
        scene.get(id).filter(|n| n.data.enabled)?;
        crate::generator::curve_with(scene, id, poses)
    })
}

/// The curve of spline object `id` at `frame`, in its own space: a spline
/// primitive's, a text's or an editable spline's; `None` for other objects.
pub(crate) fn path_of(scene: &Scene, id: NodeId, frame: f64) -> Option<Polyline> {
    let data = &scene.get(id)?.data;
    match &*data.kind_at(frame) {
        ObjectKind::SplinePrimitive(primitive) => Some(primitive.polyline()),
        ObjectKind::Text(text) => Some(grid4d_text::text_spline(text).sample(text.interpolation)),
        ObjectKind::Spline {
            spline, interpolation, ..
        } => Some(spline.spline().sample(*interpolation)),
        _ => None,
    }
}

/// A deformer's field list resolved in its own space: how strongly it acts
/// on each point (step 18.3, `docs/reference/field-basics.md`). Shared, so
/// cloning a chain copies nothing.
#[derive(Clone, Debug, PartialEq)]
pub(crate) struct Weighting {
    layers: Arc<[Resolved]>,
    /// Its Vertex Map layers: their place in `layers` and the map's name,
    /// filled from each deformed object's tags when its chain is made.
    maps: Arc<[(usize, String)]>,
    /// The time its fields read (0 when none moves with time, so the chain
    /// stays equal from frame to frame).
    time: f32,
    frame: f32,
}

/// A deformer's own field list (on its node) resolved with `poses`: field
/// objects where they are then (a Picture field with its picture), inline
/// ones in the deformer's space; `None` for an empty list, so an unweighted
/// deformer works exactly as before. The second value: a field reads the time.
pub(crate) fn weighting(
    scene: &Scene,
    fields: &FieldList,
    deformer_world: Mat4,
    poses: &Poses,
    pictures: &Pictures,
) -> (Option<Weighting>, bool) {
    if fields.layers.is_empty() {
        return (None, false);
    }
    let mut layers = Vec::with_capacity(fields.layers.len());
    let mut maps = Vec::new();
    let timed = resolve_layers(
        scene,
        fields,
        (deformer_world, poses.frame(), pictures),
        |id| poses.world(scene, id),
        &mut layers,
        Some(&mut maps),
    );
    let (time, at) = if timed {
        (pictures.seconds(poses.frame()), poses.frame() as f32)
    } else {
        (0.0, 0.0)
    };
    (
        Some(Weighting {
            layers: layers.into(),
            maps: maps.into(),
            time,
            frame: at,
        }),
        timed,
    )
}

/// `list` (of an owner at `owner_world`) as layers ready to sample in the
/// owner's space, appended to `layers`; a field object is placed by
/// `world_of` and, a Picture field, given its picture. A Vertex Map layer
/// is 1 everywhere until its object's map fills it (`maps`: its place and
/// name are noted there). Returns whether any layer reads the time.
pub(crate) fn resolve_layers(
    scene: &Scene,
    list: &FieldList,
    (owner_world, frame, pictures): (Mat4, f64, &Pictures),
    world_of: impl Fn(NodeId) -> Mat4,
    layers: &mut Vec<Resolved>,
    mut maps: Option<&mut Vec<(usize, String)>>,
) -> bool {
    use grid4d_geom::field::{FieldKind, LayerSource};
    let mut timed = false;
    for layer in list.layers.iter().filter(|l| l.enabled) {
        let source = match &layer.source {
            LayerSource::Inline(field) => {
                timed |= field.reads_time();
                ResolvedSource::Field(field.clone(), None)
            }
            LayerSource::Modifier(modifier) => ResolvedSource::Modifier(modifier.clone()),
            LayerSource::Map(name) => {
                if let Some(maps) = maps.as_deref_mut() {
                    maps.push((layers.len(), name.clone()));
                }
                ResolvedSource::Modifier(grid4d_geom::field::Modifier::Solid(1.0))
            }
            LayerSource::Object(id) => {
                let Some(node) = scene.get(*id).filter(|n| n.data.enabled) else {
                    continue;
                };
                let kind = node.data.kind_at(frame);
                let ObjectKind::Field { field, texture } = &*kind else {
                    continue;
                };
                let mut field = field.clone();
                if let FieldKind::Picture(picture) = &mut field.kind {
                    picture.picture = texture.and_then(|t| pictures.grey(t));
                }
                let to_local = if field.in_world() {
                    owner_world
                } else {
                    world_of(*id).inverse() * owner_world
                };
                timed |= field.reads_time();
                ResolvedSource::Field(field, Some(to_local))
            }
        };
        layers.push(Resolved {
            source,
            blend: layer.blend,
            opacity: layer.opacity.clamp(0.0, 1.0),
        });
    }
    timed
}

/// The deformed object a chain is made for: its tags (its Vertex Maps), and
/// what a map made by fields needs to be resolved.
pub(crate) struct Object<'a> {
    pub(crate) scene: &'a Scene,
    pub(crate) tags: &'a [grid4d_scene::Tag],
    /// Its Weights tag, and the shares of the points it is deformed with.
    pub(crate) weights: Option<(&'a Weights, Arc<grid4d_geom::skin::Table>)>,
    /// Where everything is, and at which frame.
    pub(crate) poses: &'a Poses,
    pub(crate) pictures: &'a Pictures,
}

impl Weighting {
    /// How strongly the deformer acts at each of `points` (in its space).
    fn values(&self, points: &[Vec3]) -> Vec<f32> {
        let mut values = Vec::with_capacity(points.len());
        let context = Context {
            count: u32::try_from(points.len()).unwrap_or(u32::MAX),
            time: self.time,
            frame: self.frame,
            uvs: &[],
        };
        grid4d_geom::field::sample(
            &self.layers,
            points,
            context,
            &mut values,
            &mut grid4d_geom::field::Scratch::default(),
        );
        values
    }

    /// The weighting with its Vertex Map layers filled from `object`'s maps
    /// (an object at `world`): stored weights by point, a map made by
    /// fields as a list of its own in the object's space; a missing map
    /// stays 1. Unchanged (shared) without map layers.
    fn with_maps(&self, object: &Object<'_>, world: Mat4) -> Self {
        use grid4d_scene::{MapSource, Tags};
        if self.maps.is_empty() {
            return self.clone();
        }
        let mut layers = self.layers.to_vec();
        for (at, name) in self.maps.iter() {
            let (Some(layer), Some(map)) = (layers.get_mut(*at), object.tags.vertex_map(name)) else {
                continue;
            };
            layer.source = match &map.source {
                MapSource::Stored(weights) => ResolvedSource::Weights(weights.clone().unwrap_or_default()),
                MapSource::Fields(list) => {
                    let mut inner = Vec::new();
                    let mut inputs = Vec::new();
                    resolve_layers(
                        object.scene,
                        list,
                        (world, object.poses.frame(), object.pictures),
                        |id| object.poses.world(object.scene, id),
                        &mut inner,
                        Some(&mut inputs),
                    );
                    // A field-made map may read painted weights. Only follow
                    // stored inputs so a reference cycle cannot recurse.
                    for (index, input) in inputs {
                        if let Some(map) = object.tags.vertex_map(&input)
                            && let MapSource::Stored(values) = &map.source
                        {
                            inner[index].source = ResolvedSource::Weights(values.clone().unwrap_or_default());
                        }
                    }
                    // Placed in the object's space by `Link::new`.
                    ResolvedSource::List(inner.into(), None)
                }
            };
        }
        Self {
            layers: layers.into(),
            maps: Arc::clone(&self.maps),
            time: self.time,
            frame: self.frame,
        }
    }
}

/// One deformer of an object's chain: how to get from the object's space into
/// the deformer's and back.
#[derive(Clone, Debug, PartialEq)]
pub(crate) struct Link {
    to: Mat4,
    from: Mat4,
    deformer: Deformer,
    weighting: Option<Weighting>,
}

impl Link {
    fn new(deformer_world_inverse: Mat4, object_world: Mat4, deformer: Deformer, weighting: Option<Weighting>) -> Self {
        let to = deformer_world_inverse * object_world;
        let from = to.inverse();
        // A map made by fields is sampled in the object's space.
        let weighting = weighting.map(|mut w| {
            if w.layers
                .iter()
                .any(|l| matches!(l.source, ResolvedSource::List(_, None)))
            {
                let layers: Vec<Resolved> = w
                    .layers
                    .iter()
                    .map(|l| match &l.source {
                        ResolvedSource::List(inner, None) => Resolved {
                            source: ResolvedSource::List(Arc::clone(inner), Some(from)),
                            ..l.clone()
                        },
                        _ => l.clone(),
                    })
                    .collect();
                w.layers = layers.into();
            }
            w
        });
        Self {
            to,
            from,
            deformer,
            weighting,
        }
    }

    /// The offsets it adds, when it is a Point Offsets deformer.
    pub(crate) fn offsets(&self) -> Option<(f32, &[Vec3])> {
        match &self.deformer {
            Deformer::PointOffsets(strength, offsets) => Some((*strength, offsets)),
            _ => None,
        }
    }

    /// The deformer for `object` (at `world`): a Skin with its joints and
    /// shares; `None` for a Skin and an object without weights.
    fn deformer_for(deformer: &Deformer, object: &Object<'_>, world: Mat4, skins: &mut Skins) -> Option<Deformer> {
        let Deformer::Skin(skin, _) = deformer else {
            return Some(deformer.clone());
        };
        let (weights, table) = object.weights.as_ref()?;
        let pose = skins.pose(object.scene, weights, skin.method, (world, object.poses));
        let table = Arc::clone(table);
        pose.moves()
            .then(|| Deformer::Skin(*skin, Some(Carried { table, pose })))
    }

    /// The same for a mesh whose shares `change` makes from the object's own.
    pub(crate) fn reshared(&self, change: impl Fn(&grid4d_geom::skin::Table) -> grid4d_geom::skin::Table) -> Self {
        let mut out = self.clone();
        if let Deformer::Skin(_, Some(carried)) = &mut out.deformer {
            carried.table = Arc::new(change(&carried.table));
        }
        out
    }

    /// `mesh`, in the object's space, through the deformer and back. A
    /// weighted deformer moves each point by its share: `p + (deformed − p)
    /// × value` (a deformer that changes the point count, Explode, works
    /// fully).
    fn apply(&self, mesh: &mut PolyMesh) {
        // A Skin: by point number too, from the object's space into itself.
        if let Deformer::Skin(_, carried) = &self.deformer {
            let Some(Carried { table, pose }) = carried else {
                return;
            };
            let Some(weighting) = &self.weighting else {
                pose.apply(table, mesh.points_mut());
                return;
            };
            let before = mesh.points().to_vec();
            pose.apply(table, mesh.points_mut());
            let seen: Vec<Vec3> = before.iter().map(|p| self.to.transform_point3(*p)).collect();
            for ((p, b), w) in mesh.points_mut().iter_mut().zip(&before).zip(weighting.values(&seen)) {
                *p = *b + (*p - *b) * w;
            }
            return;
        }
        // Point Offsets: in the object's own space, by point number.
        if let Some((strength, offsets)) = self.offsets() {
            for (p, offset) in mesh.points_mut().iter_mut().zip(offsets) {
                *p += *offset * strength;
            }
            return;
        }
        mesh.points_mut()
            .iter_mut()
            .for_each(|p| *p = self.to.transform_point3(*p));
        let before = self.weighting.as_ref().map(|_| mesh.points().to_vec());
        self.deformer.apply(mesh);
        if let (Some(weighting), Some(before)) = (&self.weighting, before)
            && before.len() == mesh.point_count()
        {
            for ((p, b), w) in mesh.points_mut().iter_mut().zip(&before).zip(weighting.values(&before)) {
                *p = *b + (*p - *b) * w;
            }
        }
        mesh.points_mut()
            .iter_mut()
            .for_each(|p| *p = self.from.transform_point3(*p));
    }
}

/// A deformer that reaches the objects below its parent, while walking the scene.
#[derive(Clone, Debug)]
pub(crate) struct Active {
    /// The depth of its parent: it applies to nodes at this depth or deeper.
    depth: u32,
    world_inverse: Mat4,
    deformer: Deformer,
    weighting: Option<Weighting>,
}

/// The resolved field lists of weighted deformers, kept from one evaluation
/// to the next so an unchanged list is not built again.
#[derive(Debug, Default)]
pub(crate) struct Weightings {
    kept: HashMap<NodeId, Weighting>,
    scratch: Vec<Resolved>,
    names: Vec<(usize, String)>,
}

impl Weightings {
    /// `id`'s weighting at `frame` (see [`weighting`]), the kept one when
    /// nothing in it changed; and whether it reads the time.
    fn of(
        &mut self,
        scene: &Scene,
        (id, data): (NodeId, &NodeData),
        world: Mat4,
        poses: &Poses,
        pictures: &Pictures,
    ) -> (Option<Weighting>, bool) {
        if data.fields.layers.is_empty() {
            self.kept.remove(&id);
            return (None, false);
        }
        self.scratch.clear();
        self.names.clear();
        let timed = resolve_layers(
            scene,
            &data.fields,
            (world, poses.frame(), pictures),
            |f| poses.world(scene, f),
            &mut self.scratch,
            Some(&mut self.names),
        );
        let (time, at) = if timed {
            (pictures.seconds(poses.frame()), poses.frame() as f32)
        } else {
            (0.0, 0.0)
        };
        if let Some(kept) = self.kept.get(&id)
            && *kept.layers == *self.scratch
            && *kept.maps == *self.names
            && kept.time == time
            && kept.frame == at
        {
            return (Some(kept.clone()), timed);
        }
        let fresh = Weighting {
            layers: self.scratch.as_slice().into(),
            maps: self.names.as_slice().into(),
            time,
            frame: at,
        };
        self.kept.insert(id, fresh.clone());
        (Some(fresh), timed)
    }
}

/// Pushes the switched-on deformer children of `id` (at `depth`), in Object
/// Manager order, placed as `poses` say, each with its field list.
/// Returns whether a field list reads the time.
pub(crate) fn push_children(
    scene: &Scene,
    (id, depth): (NodeId, u32),
    poses: &Poses,
    pictures: &Pictures,
    weightings: &mut Weightings,
    active: &mut Vec<Active>,
) -> bool {
    let mut timed = false;
    for &child in scene.children(id) {
        // Switched off, or on a layer whose deformers are off: it does nothing.
        let Some(data) = scene
            .get(child)
            .map(|n| &n.data)
            .filter(|d| d.enabled && scene.layer_switches(child).deformers)
        else {
            continue;
        };
        let world = poses.world(scene, child);
        let world_inverse = world.inverse();
        if let Some(deformer) = Deformer::resolved(scene, &data.kind_at(poses.frame()), poses, world_inverse, pictures)
        {
            let (weighting, reads) = weightings.of(scene, (child, data), world, poses, pictures);
            timed |= reads;
            active.push(Active {
                depth,
                world_inverse,
                deformer,
                weighting,
            });
        }
    }
    timed
}

/// Drops the deformers that do not reach a node at `depth` (those of earlier
/// siblings' subtrees).
pub(crate) fn leave(active: &mut Vec<Active>, depth: u32) {
    while active.last().is_some_and(|a| a.depth >= depth) {
        active.pop();
    }
}

/// The chain for an object at `world` (cleared first): the deepest deformers
/// first, siblings in Object Manager order.
pub(crate) fn chain(active: &[Active], (world, object): (Mat4, Object<'_>), skins: &mut Skins, out: &mut Vec<Link>) {
    out.clear();
    let mut end = active.len();
    while end > 0 {
        let depth = active[end - 1].depth;
        let mut start = end;
        while start > 0 && active[start - 1].depth == depth {
            start -= 1;
        }
        out.extend(active[start..end].iter().filter_map(|a| {
            let deformer = Link::deformer_for(&a.deformer, &object, world, skins)?;
            let weighting = a.weighting.as_ref().map(|w| w.with_maps(&object, world));
            Some(Link::new(a.world_inverse, world, deformer, weighting))
        }));
        end = start;
    }
}

/// The chain for `node` inside generator `generator`'s input: the deformers
/// below the generator on the way up from `node` (deepest first), placed by
/// `poses`, as seen from `node`.
pub(crate) fn input_chain(
    scene: &Scene,
    node: NodeId,
    generator: NodeId,
    poses: &Poses,
    pictures: &Pictures,
) -> Vec<Link> {
    use grid4d_scene::Tags;
    let mut links = Vec::new();
    let world = poses.world(scene, node);
    let tags = scene.get(node).map_or(&[][..], |n| &n.data.tags);
    let mut skins = Skins::default();
    let mut at = Some(node);
    while let Some(current) = at.filter(|&c| c != generator) {
        for &child in scene.children(current) {
            let Some(data) = scene
                .get(child)
                .map(|n| &n.data)
                .filter(|d| d.enabled && scene.layer_switches(child).deformers)
            else {
                continue;
            };
            let deformer_world = poses.world(scene, child);
            let world_inverse = deformer_world.inverse();
            if let Some(deformer) =
                Deformer::resolved(scene, &data.kind_at(poses.frame()), poses, world_inverse, pictures)
            {
                let (weighting, _) = weighting(scene, &data.fields, deformer_world, poses, pictures);
                let object = Object {
                    scene,
                    tags,
                    weights: tags.weights().map(|w| (&**w, Arc::clone(w.table()))),
                    poses,
                    pictures,
                };
                let Some(deformer) = Link::deformer_for(&deformer, &object, world, &mut skins) else {
                    continue;
                };
                let weighting = weighting.map(|w| w.with_maps(&object, world));
                links.push(Link::new(world_inverse, world, deformer, weighting));
            }
        }
        at = scene.get(current).and_then(grid4d_scene::Node::parent);
    }
    links
}

/// `mesh` with every point passed through `links` in turn.
pub(crate) fn deform_mesh(mesh: &PolyMesh, links: &[Link]) -> PolyMesh {
    let mut out = mesh.clone();
    for link in links {
        link.apply(&mut out);
    }
    out
}

/// What a deformed mesh was made from.
#[derive(Clone, Debug, PartialEq)]
pub(crate) enum Base {
    /// A polygon object's or a generator's mesh (compared by id).
    Mesh(MeshHandle),
    /// A primitive's parameters (its mesh is made when needed).
    Primitive(ObjectKind),
}

/// A node's deformed mesh and what it was made from.
#[derive(Debug)]
pub(crate) struct Deformed {
    base: Base,
    /// The mesh of `base`.
    rest: MeshHandle,
    links: Vec<Link>,
    pub(crate) mesh: MeshHandle,
    /// The mesh before this one: its memory serves the next, once the frame
    /// that shows it is gone.
    spare: Option<MeshHandle>,
    /// The scene revision of the last update that used it.
    pub(crate) seen: u64,
}

/// `id`'s deformed mesh, rebuilt only when `base` or `links` changed; `None`
/// when the base has no mesh.
pub(crate) fn deformed<'a>(
    cache: &'a mut HashMap<NodeId, Deformed>,
    id: NodeId,
    base: Base,
    links: &[Link],
    revision: u64,
) -> Option<&'a Deformed> {
    let moving = |mesh: &mut PolyMesh| links.iter().for_each(|link| link.apply(mesh));
    match cache.get_mut(&id).filter(|entry| entry.base == base) {
        Some(entry) if entry.links == links => {}
        Some(entry) => {
            let mesh = MeshHandle::moved(&entry.rest, entry.spare.take(), moving);
            entry.spare = Some(std::mem::replace(&mut entry.mesh, mesh));
            entry.links.clear();
            entry.links.extend_from_slice(links);
        }
        None => {
            let rest = match &base {
                Base::Mesh(handle) => handle.clone(),
                Base::Primitive(kind) => MeshHandle::new(crate::editable_mesh(kind)?),
            };
            let mesh = MeshHandle::moved(&rest, None, moving);
            let entry = Deformed {
                base,
                rest,
                links: links.to_vec(),
                mesh,
                spare: None,
                seen: revision,
            };
            cache.insert(id, entry);
        }
    }
    let entry = cache.get_mut(&id)?;
    entry.seen = revision;
    Some(entry)
}
