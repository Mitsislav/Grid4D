//! The scene as the renderer sees it: every visible surface as world-space
//! triangles in one bounding volume hierarchy, with their materials (Material
//! tags as layers, read at each hit), and the lights.

use std::{collections::HashMap, ops::Range, sync::Arc};

use glam::{Affine2, Mat3, Mat4, Vec2, Vec3, Vec4};
use grid4d_eval::{Drawable, EvaluatedLight, EvaluatedScene, MaterialLayer, MeshKey};
use grid4d_geom::{Bvh, BvhSplit, TriMesh, Triangulator, uv};
use grid4d_scene::{
    Aabb, Channel, Falloff, LightShadow, LightType, MaterialId, Materials, MeshHandle, NodeId, Projection,
};

use crate::environment::EnvironmentLight;
use crate::{
    RenderCamera,
    channels::Channels,
    lights::{AreaLight, Entry, LightTable, SurfacePoint},
    picture::Pictures,
    shape::{CornerSource, Corners, Form, Gathered, Kept, Motion, Place, Relief, Shape, Sources, UvSource, unique},
};

/// How a surface reflects and gives off light at a point: its material there.
#[derive(Clone, Copy, Debug, PartialEq)]
pub(crate) struct Surface {
    /// Linear RGB.
    pub color: Vec3,
    pub roughness: f32,
    pub metallic: f32,
    /// A dielectric's reflection strength (0.5: 4 %).
    pub specular: f32,
    /// Light it gives off, linear RGB.
    pub emission: Vec3,
    /// Light passing through (0 – 1), bent by `ior`.
    pub transmission: f32,
    pub ior: f32,
    /// A varnish over the rest (0 – 1) and its roughness.
    pub clearcoat: f32,
    pub clearcoat_roughness: f32,
    /// How much of the matte part scatters inside (0 – 1), the colour light
    /// takes there and how far each colour travels (cm).
    pub subsurface: f32,
    pub subsurface_color: Vec3,
    pub subsurface_radius: Vec3,
}

impl Surface {
    /// An opaque surface without coat.
    pub(crate) const fn plain(color: Vec3, roughness: f32, metallic: f32, emission: Vec3) -> Self {
        Self {
            color,
            roughness,
            metallic,
            specular: 0.5,
            emission,
            transmission: 0.0,
            ior: 1.5,
            clearcoat: 0.0,
            clearcoat_roughness: 0.03,
            subsurface: 0.0,
            subsurface_color: color,
            subsurface_radius: Vec3::new(1.0, 0.2, 0.1),
        }
    }

    /// How much light passes through it (no metal transmits).
    pub(crate) fn transmitted(&self) -> f32 {
        self.transmission.clamp(0.0, 1.0) * (1.0 - self.metallic.clamp(0.0, 1.0))
    }
}

/// A light as the renderer uses it.
#[derive(Clone, Copy, Debug, PartialEq)]
pub(crate) struct Light {
    pub kind: LightType,
    pub position: Vec3,
    /// The direction it shines in, unit length.
    pub direction: Vec3,
    /// Colour × intensity, linear RGB.
    pub color: Vec3,
    /// Cosines of half the outer and inner cone angles (equal for a hard edge).
    pub cos_outer: f32,
    pub cos_inner: f32,
    pub falloff: Falloff,
    pub radius: f32,
    pub shadow: LightShadow,
    /// Its bit in the objects' `unlit` masks (`None`: it lights everything).
    pub link: Option<u8>,
    /// Its light group (0: none).
    pub group: u16,
}

impl Light {
    fn new(light: &EvaluatedLight) -> Self {
        let details = &light.details;
        let half_cos = |degrees: f32| (degrees.to_radians() * 0.5).cos();
        let cos_outer = half_cos(details.outer_angle_deg);
        Self {
            kind: light.light_type,
            position: light.position,
            direction: light.direction,
            color: Vec3::from(light.color),
            cos_outer,
            cos_inner: if details.use_inner {
                half_cos(details.inner_angle_deg.min(details.outer_angle_deg))
            } else {
                cos_outer
            },
            falloff: details.falloff,
            radius: details.radius,
            shadow: light.shadow,
            link: light.link,
            group: light.group,
        }
    }
}

/// How a picture bends the shading normal at a hit.
#[derive(Clone, Copy, Debug, PartialEq)]
pub(crate) enum Bend {
    None,
    /// A Normal picture: the tangent (world, `w` the side of up the picture)
    /// and the picture's normal in tangent space.
    Normal {
        tangent: Vec4,
        bent: Vec3,
    },
    /// A Bump picture: the surface's change per unit of u and of v (world)
    /// and the height's (cm).
    Bump {
        pu: Vec3,
        pv: Vec3,
        hu: f32,
        hv: f32,
    },
}

impl Bend {
    /// `n` (unit, turned towards the viewer) bent by the picture.
    pub(crate) fn apply(self, n: Vec3) -> Vec3 {
        match self {
            Self::None => n,
            Self::Normal { tangent, bent } => {
                let t = tangent.truncate();
                let Some(t) = (t - n * n.dot(t)).try_normalize() else {
                    return n;
                };
                let b = n.cross(t) * tangent.w;
                (t * bent.x + b * bent.y + n * bent.z).normalize_or(n)
            }
            Self::Bump { pu, pv, hu, hv } => {
                // The bumped surface's tangents p_u + h_u·n and p_v + h_v·n
                // span a normal tilted against the slope.
                let area = pu.cross(pv);
                let length = area.length();
                if length <= f32::MIN_POSITIVE {
                    return n;
                }
                let side = if area.dot(n) < 0.0 { -1.0 } else { 1.0 };
                let tilt = (n.cross(pv) * hu + pu.cross(n) * hv) * (side / length);
                (n + tilt).normalize_or(n)
            }
        }
    }
}

/// Where a ray met a surface.
#[derive(Clone, Copy, Debug)]
pub(crate) struct Hit {
    /// The triangle met (its index in the scene).
    pub triangle: usize,
    pub position: Vec3,
    /// The triangle's own normal (unit; its front, counter-clockwise side).
    pub geometric: Vec3,
    /// The smoothed normal there (unit; either side).
    pub shading: Vec3,
    pub surface: Surface,
    pub bend: Bend,
    /// The moment of the shutter interval (0 – 1) the ray was cast at.
    pub time: f32,
}

impl Motion {
    /// `moments`' value at corner `i`, at `time`.
    fn at(moments: &[Vec<Vec3>], i: usize, time: f32) -> Vec3 {
        let last = moments.len().saturating_sub(1);
        let scaled = time.clamp(0.0, 1.0) * to_f32(last);
        let below = scaled.floor();
        // A moment index below 2¹⁶.
        let k = usize::from(u16::try_from(below as u32).unwrap_or(0)).min(last.saturating_sub(1));
        let f = scaled - to_f32(k);
        let get = |m: usize| {
            moments
                .get(m)
                .and_then(|points| points.get(i))
                .copied()
                .unwrap_or(Vec3::NAN)
        };
        if last == 0 {
            return get(0);
        }
        get(k).lerp(get(k + 1), f)
    }
}

/// A small count as a float.
fn to_f32(n: usize) -> f32 {
    u16::try_from(n).map_or(f32::from(u16::MAX), f32::from)
}

/// What a render reads beyond the evaluated scene to show materials: the
/// document's materials, the pictures of its textures and the cameras that
/// Camera projections look through.
#[derive(Clone, Copy, Debug)]
pub struct Texturing<'a> {
    pub materials: &'a Materials,
    pub pictures: &'a Pictures,
    /// The render's camera: Camera projections without a camera object.
    pub camera: RenderCamera,
    /// The picture's width per unit of height.
    pub aspect: f32,
    /// Camera objects, where they are this frame.
    pub cameras: &'a [(NodeId, RenderCamera)],
    /// The most triangles displacement may make (Render Settings'
    /// Triangle Budget); objects beyond are split less.
    pub displacement_budget: usize,
}

/// Where a layer's texture coordinates come from.
#[derive(Clone, Copy, Debug)]
pub(crate) enum Coords {
    /// Its material reads no picture.
    None,
    /// Three per triangle of the object, from this index of `uvs`.
    Corners(usize),
    /// Seen through a camera, the tag's turn, tiling and offset after.
    Camera(RenderCamera, Affine2),
}

/// One Material tag on an object.
#[derive(Clone, Copy, Debug)]
pub(crate) struct Layer {
    /// Into `RenderScene::materials`.
    pub material: usize,
    pub coords: Coords,
    /// Three per triangle, from this index of `tangents` (Normal pictures).
    pub tangents: Option<usize>,
    /// Its Bump picture moved the surface (it no longer bends the shading).
    pub displaced: bool,
    /// Three per triangle, from this index of `colours` (vertex colours).
    pub colours: Option<usize>,
}

/// One drawn object or clone.
#[derive(Clone, Copy, Debug)]
pub(crate) struct Object {
    /// Without layers: its drawable's surface.
    pub plain: Surface,
    /// Its layers in `RenderScene::layers` (start, end), bottom first.
    layers: (usize, usize),
    first_triangle: usize,
    /// The linked lights that do not light it (bits by their `link`).
    pub unlit: u64,
    /// Render passes: its object ID and its top material's ID (0: none).
    pub object_id: u32,
    pub material_id: u32,
}

/// Everything a render needs from the scene, built once per render.
#[derive(Debug)]
pub struct RenderScene {
    /// Scenes with the same number are the same.
    id: u64,
    /// Where the triangles are.
    shape: Arc<Shape>,
    /// What layers have for the triangles' corners.
    corners: Arc<Corners>,
    /// What both are made from (`None`: it cannot be told, things moved).
    sources: Option<Arc<Sources>>,
    objects: Vec<Object>,
    layers: Vec<Layer>,
    materials: Vec<Channels>,
    aspect: f32,
    lights: Vec<Light>,
    /// The area lights among `lights`.
    areas: Vec<AreaLight>,
    /// Lights with a surface by power: area lights and emitting triangles,
    /// and area lights alone (for renders whose emitting surfaces are not
    /// sampled).
    with_emitters: LightTable,
    areas_only: LightTable,
    /// What surrounds the scene (a Sky or an Environment).
    environment: Option<Arc<EnvironmentLight>>,
    /// Rendered over a shutter interval, though nothing may move in it.
    timed: bool,
    /// Render passes: the object IDs in use and the objects they name.
    object_ids: Vec<(u32, NodeId)>,
    /// The light groups' names (a light's `group` n names entry n − 1).
    light_groups: Vec<String>,
}

/// A point chosen on a light with a surface.
#[derive(Clone, Copy, Debug)]
pub(crate) struct SurfaceSample {
    pub source: Entry,
    pub point: SurfacePoint,
}

/// What the build keeps between objects.
#[derive(Default)]
struct Build {
    /// The triangles; left out when an earlier scene's are taken over.
    gathered: Option<Gathered>,
    corners: Corners,
    materials: Vec<Channels>,
    material_index: HashMap<MaterialId, usize>,
    triangulator: Triangulator,
    tri: TriMesh,
    corner_tangents: Vec<Vec4>,
    /// Triangles displacement may still make.
    budget: usize,
}

/// An object's mesh at unit size.
#[derive(Clone, Copy)]
enum PartMesh<'a> {
    Stored(&'a MeshHandle),
    /// Made from its key when it is needed.
    Primitive(MeshKey),
}

/// One object to add: its mesh and how it is drawn.
struct Part<'a> {
    mesh: PartMesh<'a>,
    world: Mat4,
    draw: Drawable,
    plans: Vec<Plan>,
    /// The layer whose Bump picture moves the surface.
    displacing: Option<usize>,
    unlit: u64,
    object_id: u32,
    material_id: u32,
}

impl Part<'_> {
    /// Whether it is flattened to nothing.
    fn is_flat(&self) -> bool {
        self.model_axes().determinant().abs() <= f32::EPSILON
    }

    /// From the unit mesh into the world.
    fn model(&self) -> Mat4 {
        self.world * Mat4::from_scale(self.draw.scale)
    }

    fn model_axes(&self) -> Mat3 {
        Mat3::from_mat4(self.model())
    }

    /// What its triangles are made from.
    fn form(&self, materials: &[Channels], budget: usize) -> Form {
        let relief = self.displacing.and_then(|layer| {
            let plan = self.plans.get(layer)?;
            let channels = materials.get(plan.slot)?;
            let material = channels.material();
            Some(Relief {
                layer,
                picture: Arc::clone(channels.shared_picture(Channel::Bump)?),
                slot: *material.map(Channel::Bump)?,
                mid_level: material.displacement_mid,
                height: material.bump_height,
                level: channels.displacement_level(),
                uvs: plan.source.uvs?,
                budget,
            })
        });
        Form {
            mesh: self.draw.key,
            world: self.world,
            scale: self.draw.scale,
            shading: self.draw.shading,
            relief,
        }
    }
}

/// A layer of a [`Part`].
struct Plan {
    /// Into the scene's materials.
    slot: usize,
    /// Seen through a camera.
    camera: Option<(RenderCamera, Affine2)>,
    /// What its corners' data are made from.
    source: CornerSource,
}

/// The objects `evaluated` draws, with the layers `texturing` gives them, whose
/// materials go to `b`; and the object IDs in use with the objects they name.
fn parts<'a>(
    evaluated: &'a EvaluatedScene,
    texturing: Option<&Texturing<'_>>,
    b: &mut Build,
) -> (Vec<Part<'a>>, Vec<(u32, NodeId)>) {
    // Object IDs (render passes): the place in the evaluated order + 1;
    // clones take their Cloner's.
    let place: HashMap<NodeId, u32> = evaluated
        .nodes()
        .iter()
        .enumerate()
        .map(|(i, n)| (n.id, u32::try_from(i + 1).unwrap_or(u32::MAX)))
        .collect();
    let id_of = |id: NodeId| place.get(&id).copied().unwrap_or(0);
    // Objects, then clones.
    let objects = evaluated
        .nodes()
        .iter()
        .map(|n| (n.world, n.drawable, n.bounds, n.materials, n.unlit, n.id, n.id));
    let clones = evaluated
        .instances()
        .iter()
        .map(|c| (c.world, c.drawable, c.bounds, c.materials, c.unlit, c.owner, c.source));
    let mut parts = Vec::new();
    let mut object_ids = Vec::new();
    let mut named = std::collections::HashSet::new();
    for (world, drawable, bounds, layers, unlit, owner, source) in objects.chain(clones) {
        let Some(draw) = drawable.filter(|d| !d.marker) else {
            continue;
        };
        if named.insert(owner) {
            object_ids.push((id_of(owner), owner));
        }
        let mesh = match draw.key {
            MeshKey::Polygon(id) => match evaluated.mesh(id) {
                Some(handle) => PartMesh::Stored(handle),
                None => continue,
            },
            MeshKey::Curve(_) => continue,
            key => PartMesh::Primitive(key),
        };
        let layers = evaluated.material_layers(layers);
        let plans: Vec<Plan> = texturing.map_or_else(Vec::new, |texturing| {
            let plans = layers.iter();
            plans
                .filter_map(|layer| b.plan(evaluated, texturing, layer, (source, bounds)))
                .collect()
        });
        let displaces =
            |plan: &Plan| plan.source.uvs.is_some() && b.materials.get(plan.slot).is_some_and(Channels::displaces);
        let part = Part {
            mesh,
            world,
            draw,
            displacing: plans.iter().rposition(displaces),
            plans,
            unlit,
            object_id: id_of(owner),
            material_id: texturing
                .and_then(|t| {
                    let top = layers.last()?;
                    let place = t.materials.ids().iter().position(|&m| m == top.material)?;
                    u32::try_from(place + 1).ok()
                })
                .unwrap_or(0),
        };
        if !part.is_flat() {
            parts.push(part);
        }
    }
    (parts, object_ids)
}

impl RenderScene {
    /// The scene `evaluated` shows — evaluate it with
    /// [`EvaluatedScene::for_render`] for what the renderer shows — in its
    /// objects' colours and surfaces, without pictures or layers. Light and
    /// camera markers are left out.
    #[must_use]
    pub fn new(evaluated: &EvaluatedScene) -> Self {
        Self::build(evaluated, None, None)
    }

    /// The scene `evaluated` shows in its materials: every Material tag of
    /// an object, the later over the earlier where their Opacity lets them,
    /// with their pictures.
    #[must_use]
    pub fn textured(evaluated: &EvaluatedScene, texturing: &Texturing<'_>) -> Self {
        Self::build(evaluated, Some(texturing), None)
    }

    /// Like [`Self::textured`], taking over from an earlier scene what comes out
    /// the same: its triangles and their hierarchy when no object changed its
    /// shape or place, and what corners have for pictures when no layer lies
    /// otherwise.
    #[must_use]
    pub fn textured_after(evaluated: &EvaluatedScene, texturing: &Texturing<'_>, kept: Option<Kept>) -> Self {
        Self::build(evaluated, Some(texturing), kept)
    }

    /// What the next scene may take over from this one.
    #[must_use]
    pub fn kept(&self) -> Kept {
        Kept {
            shape: Arc::clone(&self.shape),
            corners: Arc::clone(&self.corners),
            sources: self.sources.clone(),
            environment: self.environment.clone(),
        }
    }

    fn build(evaluated: &EvaluatedScene, texturing: Option<&Texturing<'_>>, kept: Option<Kept>) -> Self {
        let budget = texturing.map_or(0, |t| t.displacement_budget);
        let mut b = Build {
            budget,
            ..Build::default()
        };
        let (parts, object_ids) = parts(evaluated, texturing, &mut b);
        let forms: Vec<Form> = parts.iter().map(|part| part.form(&b.materials, budget)).collect();
        let sources = Sources {
            forms,
            corners: parts
                .iter()
                .map(|part| part.plans.iter().map(|plan| plan.source.clone()).collect())
                .collect(),
        };
        let (mut kept_shape, mut kept_corners, mut kept_environment) = (None, None, None);
        if let Some(kept) = kept {
            // What does not fit is dropped here, before anything new is made.
            if let Some(from) = kept.sources
                && from.forms == sources.forms
            {
                kept_shape = Some(kept.shape);
                kept_corners = (from.corners == sources.corners).then_some(kept.corners);
            }
            kept_environment = kept.environment;
        }
        if kept_corners.is_none() {
            b.gathered = kept_shape.is_none().then(Gathered::default);
            for part in &parts {
                b.add(part);
            }
        }
        let gathered = b.gathered.unwrap_or_default();
        let shape = kept_shape.unwrap_or_else(|| Arc::new(gathered.finish()));
        let corners = kept_corners.unwrap_or_else(|| {
            let id = unique();
            Arc::new(Corners { id, ..b.corners })
        });

        let mut layers = Vec::with_capacity(corners.places.len());
        let mut places = corners.places.iter().copied();
        let objects = parts.iter().zip(&shape.firsts).map(|(part, &first_triangle)| {
            let start = layers.len();
            layers.extend(part.plans.iter().map(|plan| {
                let place = places.next().unwrap_or_default();
                Layer {
                    material: plan.slot,
                    coords: match (plan.camera, place.uvs) {
                        (Some((camera, transform)), _) => Coords::Camera(camera, transform),
                        (None, Some(start)) => Coords::Corners(start),
                        (None, None) => Coords::None,
                    },
                    tangents: place.tangents,
                    displaced: place.displaced,
                    colours: place.colours,
                }
            }));
            let draw = &part.draw;
            Object {
                plain: Surface::plain(
                    Vec3::from(draw.color),
                    draw.surface.roughness,
                    draw.surface.metallic,
                    Vec3::from(draw.surface.emission),
                ),
                layers: (start, layers.len()),
                first_triangle,
                unlit: part.unlit,
                object_id: part.object_id,
                material_id: part.material_id,
            }
        });
        let objects = objects.collect();
        Self {
            id: unique(),
            objects,
            layers,
            materials: b.materials,
            aspect: texturing.map_or(1.0, |t| t.aspect),
            lights: evaluated.lights().iter().map(Light::new).collect(),
            areas: evaluated.lights().iter().filter_map(AreaLight::new).collect(),
            with_emitters: LightTable::default(),
            areas_only: LightTable::default(),
            environment: evaluated.environment().map(|environment| {
                let pictures = texturing.map(|t| t.pictures);
                Arc::new(EnvironmentLight::new(
                    environment,
                    pictures,
                    kept_environment.as_deref(),
                ))
            }),
            timed: false,
            object_ids,
            light_groups: evaluated.light_groups().to_vec(),
            shape,
            corners,
            sources: Some(Arc::new(sources)),
        }
        .with_light_tables()
    }

    /// The scene over a shutter interval (motion blur) from `moments`, the
    /// scene at moments spread evenly from the interval's opening to its
    /// closing: everything but where the triangles are comes from moment
    /// `base` (the one at the frame). An object whose triangles differ in
    /// number between moments (a changing generator, a Cloner whose count
    /// changes) stays where it is at `base`, as do all objects when the
    /// moments do not have the same objects. Returns the scene and how many
    /// objects stayed still that way.
    #[must_use]
    pub fn moving(mut moments: Vec<Self>, base: usize) -> (Self, usize) {
        if moments.len() < 2 || base >= moments.len() {
            let scene = if base < moments.len() {
                moments.swap_remove(base)
            } else {
                moments
                    .pop()
                    .unwrap_or_else(|| Self::new(&EvaluatedScene::for_render()))
            };
            return (scene, 0);
        }
        if moments.iter().all(|m| Arc::ptr_eq(&m.shape, &moments[base].shape)) {
            // Nothing moves (the camera may).
            let mut scene = moments.swap_remove(base);
            scene.timed = true;
            return (scene, 0);
        }
        let end_of = |s: &Self, i: usize| {
            s.objects
                .get(i + 1)
                .map_or(s.shape.object_of.len(), |o| o.first_triangle)
        };
        let (points, normals, still) = {
            let at_base = &moments[base];
            let (base_points, base_normals) = (at_base.shape.triangles.points(), &at_base.shape.normals);
            let objects = at_base.objects.len();
            let mut still = vec![false; objects];
            let mut points = Vec::with_capacity(moments.len());
            let mut normals = Vec::with_capacity(moments.len());
            for moment in &moments {
                let mut p = base_points.to_vec();
                let mut n = base_normals.clone();
                if moment.objects.len() == objects {
                    for (i, flag) in still.iter_mut().enumerate() {
                        let (from, to) = (at_base.objects[i].first_triangle * 3, end_of(at_base, i) * 3);
                        let (m_from, m_to) = (moment.objects[i].first_triangle * 3, end_of(moment, i) * 3);
                        if to - from == m_to - m_from {
                            p[from..to].copy_from_slice(&moment.shape.triangles.points()[m_from..m_to]);
                            n[from..to].copy_from_slice(&moment.shape.normals[m_from..m_to]);
                        } else {
                            *flag = true;
                        }
                    }
                } else {
                    still.fill(true);
                }
                points.push(p);
                normals.push(n);
            }
            // Still objects: every moment as at `base`.
            for (i, _) in still.iter().enumerate().filter(|(_, s)| **s) {
                let (from, to) = (at_base.objects[i].first_triangle * 3, end_of(at_base, i) * 3);
                for (p, n) in points.iter_mut().zip(normals.iter_mut()) {
                    p[from..to].copy_from_slice(&base_points[from..to]);
                    n[from..to].copy_from_slice(&base_normals[from..to]);
                }
            }
            (points, normals, still)
        };
        let mut scene = moments.swap_remove(base);
        drop(moments);
        let mut shape = Arc::unwrap_or_clone(scene.shape);
        shape.id = unique();
        let refs: Vec<&[Vec3]> = points.iter().map(Vec::as_slice).collect();
        shape.bvh = Bvh::build_with(&shape.triangles, &refs, BvhSplit::SurfaceArea);
        for moment in &points {
            for &p in moment {
                shape.bounds = Some(shape.bounds.map_or((p, p), |(min, max)| (min.min(p), max.max(p))));
            }
        }
        shape.motion = Some(Motion { points, normals });
        scene.shape = Arc::new(shape);
        scene.sources = None;
        (scene, still.iter().filter(|s| **s).count())
    }

    /// The object IDs of the Object ID pass and the objects they name (a
    /// Cloner's for its clones).
    #[must_use]
    pub fn object_ids(&self) -> &[(u32, NodeId)] {
        &self.object_ids
    }

    /// How many objects displacement split less than their materials ask:
    /// the Triangle Budget ran out.
    #[must_use]
    pub fn split_less(&self) -> usize {
        self.shape.split_less
    }

    /// The light groups' names, as the Light Groups pass names its layers
    /// (`Group.<name>`, after `Group.Default`).
    #[must_use]
    pub fn light_groups(&self) -> &[String] {
        &self.light_groups
    }

    /// `triangle`'s object's IDs: (object, material).
    pub(crate) fn ids_of(&self, triangle: usize) -> (u32, u32) {
        self.shape
            .object_of
            .get(triangle)
            .and_then(|&o| self.objects.get(usize::try_from(o).ok()?))
            .map_or((0, 0), |o| (o.object_id, o.material_id))
    }

    /// Whether it is rendered over a shutter interval, in which triangles may
    /// move.
    #[must_use]
    pub fn is_moving(&self) -> bool {
        self.shape.motion.is_some() || self.timed
    }

    /// `triangle`'s corners at `time`.
    fn corner_points(&self, triangle: usize, time: f32) -> Option<[Vec3; 3]> {
        let first = triangle * 3;
        match &self.shape.motion {
            None => {
                let points = self.shape.triangles.points().get(first..first + 3)?;
                Some([points[0], points[1], points[2]])
            }
            Some(motion) => Some(std::array::from_fn(|i| Motion::at(&motion.points, first + i, time))),
        }
    }

    /// `triangle`'s smoothed normals at `time`.
    fn corner_normals(&self, triangle: usize, time: f32) -> Option<[Vec3; 3]> {
        let first = triangle * 3;
        match &self.shape.motion {
            None => {
                let normals = self.shape.normals.get(first..first + 3)?;
                Some([normals[0], normals[1], normals[2]])
            }
            Some(motion) => Some(std::array::from_fn(|i| Motion::at(&motion.normals, first + i, time))),
        }
    }

    /// The nearest triangle hit by the ray at `time`, from `start`.
    fn cast(&self, start: Vec3, dir: Vec3, time: f32) -> Option<grid4d_geom::RayHit> {
        match &self.shape.motion {
            None => self.shape.bvh.raycast(self.shape.triangles.points(), start, dir),
            Some(motion) => self.shape.bvh.raycast_by(
                |p| Motion::at(&motion.points, usize::try_from(p).unwrap_or(usize::MAX), time),
                start,
                dir,
                |_| true,
            ),
        }
    }

    /// Like [`Self::cast`], but a triangle beyond `reach` may be left out.
    fn cast_within(&self, start: Vec3, dir: Vec3, time: f32, reach: f32) -> Option<grid4d_geom::RayHit> {
        let index = |p: u32| usize::try_from(p).unwrap_or(usize::MAX);
        let bvh = &self.shape.bvh;
        match &self.shape.motion {
            None => {
                let points = self.shape.triangles.points();
                let point = |p| points.get(index(p)).copied().unwrap_or(Vec3::NAN);
                bvh.raycast_within(point, start, dir, reach, |_| true)
            }
            Some(motion) => {
                let point = |p| Motion::at(&motion.points, index(p), time);
                bvh.raycast_within(point, start, dir, reach, |_| true)
            }
        }
    }

    /// The scene with its tables of lights with a surface: area lights by
    /// their power, emitting triangles by their area times the brightness of
    /// their emission (the mean of four points, so pictures on Emission count
    /// roughly) in the same units (π × brightness × area × sides).
    fn with_light_tables(mut self) -> Self {
        const POINTS: [Vec3; 4] = [
            Vec3::new(1.0 / 3.0, 1.0 / 3.0, 1.0 / 3.0),
            Vec3::new(0.6, 0.2, 0.2),
            Vec3::new(0.2, 0.6, 0.2),
            Vec3::new(0.2, 0.2, 0.6),
        ];
        let areas: Vec<(Entry, f32)> = self
            .areas
            .iter()
            .enumerate()
            .map(|(i, light)| (Entry::Area(u32::try_from(i).unwrap_or(u32::MAX)), light.power()))
            .filter(|&(_, power)| power > 0.0 && power.is_finite())
            .collect();
        let mut all = areas.clone();
        for (index, object) in self.objects.iter().enumerate() {
            let can_emit = if object.layers.0 == object.layers.1 {
                object.plain.emission.max_element() > 0.0
            } else {
                self.layers
                    .get(object.layers.0..object.layers.1)
                    .into_iter()
                    .flatten()
                    .filter_map(|layer| self.materials.get(layer.material))
                    .any(Channels::can_emit)
            };
            if !can_emit {
                continue;
            }
            let end = self
                .objects
                .get(index + 1)
                .map_or(self.shape.object_of.len(), |next| next.first_triangle);
            for triangle in object.first_triangle..end {
                let Some(corners) = self.shape.triangles.points().get(triangle * 3..triangle * 3 + 3) else {
                    continue;
                };
                let area = (corners[1] - corners[0]).cross(corners[2] - corners[0]).length() * 0.5;
                let brightness = POINTS
                    .iter()
                    .map(|w| corners[0] * w.x + corners[1] * w.y + corners[2] * w.z)
                    .map(|p| crate::shade::luminance(self.emission_at(triangle, p, 0.0)))
                    .sum::<f32>()
                    / 4.0;
                // Emission is two-sided.
                let power = 2.0 * std::f32::consts::PI * area * brightness;
                if power > 0.0 && power.is_finite() {
                    all.push((Entry::Triangle(u32::try_from(triangle).unwrap_or(u32::MAX)), power));
                }
            }
        }
        let (triangles, area_count) = (self.shape.object_of.len(), self.areas.len());
        self.with_emitters = LightTable::new(&all, triangles, area_count);
        self.areas_only = LightTable::new(&areas, triangles, area_count);
        self
    }
}

/// A layer of the object being added: the corners of `Build::tri` as its
/// pictures and colours are read at them.
struct Planned {
    /// Into `Build::materials`.
    slot: usize,
    /// For pictures read through coordinates.
    uvs: Option<Vec<Vec2>>,
    // Two pairs of components follow the same interpolation as UVs during displacement.
    colours: Option<[Vec<Vec2>; 2]>,
}

/// Displaced surfaces: normals averaged across edges up to this angle.
const DISPLACED_SMOOTHING: f32 = 60.0 * std::f32::consts::PI / 180.0;

impl Build {
    /// What `layer` shows on an object (whose vertex colours `source` has and
    /// whose bounds are `bounds`): its material, read when it is first met, and
    /// what its corners' data will be made from. `None` without its material.
    fn plan(
        &mut self,
        evaluated: &EvaluatedScene,
        texturing: &Texturing<'_>,
        layer: &MaterialLayer,
        (source, bounds): (NodeId, Option<Aabb>),
    ) -> Option<Plan> {
        let material = texturing.materials.get(layer.material)?;
        let slot = *self.material_index.entry(layer.material).or_insert_with(|| {
            self.materials.push(Channels::new(material, texturing.pictures));
            self.materials.len() - 1
        });
        let channels = self.materials.get(slot)?;
        let mut plan = Plan {
            slot,
            camera: None,
            source: CornerSource {
                colours: evaluated
                    .vertex_colours(source, &material.vertex_colour)
                    .map(<[_]>::to_vec),
                ..CornerSource::default()
            },
        };
        if !channels.has_pictures() {
            return Some(plan);
        }
        if layer.projection == Projection::Camera {
            let camera = layer
                .camera
                .and_then(|id| texturing.cameras.iter().find(|(c, _)| *c == id))
                .map_or(texturing.camera, |&(_, camera)| camera);
            plan.camera = Some((camera, layer.uv_transform));
        } else {
            plan.source.uvs = Some(UvSource {
                projection: layer.projection,
                to_unit: layer.to_unit(bounds),
                transform: layer.uv_transform,
            });
            plan.source.tangents = channels.has_normal_map();
        }
        Some(plan)
    }

    /// Adds what `part`'s layers have for its triangles' corners, and the
    /// triangles too unless they are taken over: a layer that displaces splits
    /// and moves them first (see
    /// `docs/reference/material-subsurface-displacement.md`).
    fn add(&mut self, part: &Part<'_>) {
        let model = part.model();
        let linear = part.model_axes();
        let mirrored = linear.determinant() < 0.0;
        let normal_matrix = linear.inverse().transpose();
        let made;
        // A deformed mesh is cut into triangles like the one it was made from,
        // as in the viewport: they stay the same while the shutter is open.
        let (mesh, rest) = match part.mesh {
            PartMesh::Stored(handle) => (handle.mesh(), handle.rest().map(MeshHandle::mesh)),
            PartMesh::Primitive(key) => {
                made = key.build().unwrap_or_default();
                (&made, None)
            }
        };
        self.triangulator
            .triangulate_like(rest, mesh, part.draw.shading.smoothing(), &mut self.tri);

        // The layers' corners, on the mesh as triangulated.
        let corners = self.tri.positions.len();
        let coordinates = |tri: &TriMesh, from: &UvSource| {
            // The mesh is the object's at unit size: its scale first.
            let projected = from
                .to_unit
                .map(|to_unit| uv::project(from.projection, mesh, to_unit * Mat4::from_scale(part.draw.scale)))
                .filter(|uvs| uvs.len() == corners);
            let mut uvs = projected.unwrap_or_else(|| tri.uvs.clone());
            if from.transform != Affine2::IDENTITY {
                for uv in &mut uvs {
                    *uv = from.transform.transform_point2(*uv);
                }
            }
            uvs
        };
        let planned = part.plans.iter().map(|plan| Planned {
            slot: plan.slot,
            uvs: plan.source.uvs.as_ref().map(|from| coordinates(&self.tri, from)),
            colours: plan.source.colours.as_ref().filter(|c| c.len() == corners).map(|rgba| {
                [
                    rgba.iter().map(|v| Vec2::new(v[0], v[1])).collect(),
                    rgba.iter().map(|v| Vec2::new(v[2], v[3])).collect(),
                ]
            }),
        });
        let mut planned: Vec<Planned> = planned.collect();

        // In world space from here (displacement is in cm of the world).
        for p in &mut self.tri.positions {
            *p = model.transform_point3(*p);
        }
        for n in &mut self.tri.normals {
            *n = (normal_matrix * *n).normalize_or_zero();
        }
        let displaced = part
            .displacing
            .filter(|&layer| self.displace(&mut planned, layer, mirrored).is_some());

        let tri = &self.tri;
        if let Some(gathered) = &mut self.gathered {
            let index = u32::try_from(gathered.firsts.len()).unwrap_or(u32::MAX);
            gathered.firsts.push(gathered.object_of.len());
            for triangle in tri.indices.as_chunks::<3>().0 {
                for &corner in triangle {
                    let corner = usize::try_from(corner).unwrap_or(usize::MAX);
                    let (Some(&p), Some(&n)) = (tri.positions.get(corner), tri.normals.get(corner)) else {
                        continue;
                    };
                    gathered.points.push(p);
                    gathered.normals.push(n);
                    let around = gathered.bounds.map_or((p, p), |(min, max)| (min.min(p), max.max(p)));
                    gathered.bounds = Some(around);
                }
                gathered.object_of.push(index);
            }
        }

        let stored = &mut self.corners;
        for (i, (plan, planned)) in part.plans.iter().zip(&planned).enumerate() {
            let mut place = Place {
                displaced: displaced == Some(i),
                ..Place::default()
            };
            if let Some(corner_uvs) = &planned.uvs {
                place.uvs = Some(stored.uvs.len());
                for &corner in &tri.indices {
                    let corner = usize::try_from(corner).unwrap_or(usize::MAX);
                    stored.uvs.push(corner_uvs.get(corner).copied().unwrap_or(Vec2::ZERO));
                }
                if plan.source.tangents {
                    // In world space already.
                    uv::tangents(
                        &tri.positions,
                        &tri.normals,
                        corner_uvs,
                        &tri.indices,
                        &mut self.corner_tangents,
                    );
                    place.tangents = Some(stored.tangents.len());
                    for &corner in &tri.indices {
                        let corner = usize::try_from(corner).unwrap_or(usize::MAX);
                        let t = self.corner_tangents.get(corner).copied().unwrap_or(Vec4::X);
                        stored.tangents.push(t);
                    }
                }
            }
            if let Some([rg, ba]) = &planned.colours {
                place.colours = Some(stored.colours.len());
                for &index in &tri.indices {
                    let i = index as usize;
                    stored.colours.push(Vec4::new(rg[i].x, rg[i].y, ba[i].x, ba[i].y));
                }
            }
            stored.places.push(place);
        }
    }

    /// Displaces `self.tri` (in world space) by the Bump picture of layer
    /// `index` of `planned`, read through its coordinates: split to its level
    /// (less when the budget would run out), moved along the smoothed normals,
    /// its normals found again; every layer's coordinates split alike.
    /// `mirrored`: the object is turned inside out (its normals follow the
    /// corners', not the winding).
    fn displace(&mut self, planned: &mut [Planned], index: usize, mirrored: bool) -> Option<()> {
        let wanted = self.materials.get(planned[index].slot)?.displacement_level();
        let triangles = self.tri.indices.len() / 3;
        let made = |level: u32| triangles.saturating_mul(1usize << (2 * level.min(15)));
        let mut level = wanted;
        while level > 0 && made(level) > self.budget {
            level -= 1;
        }
        if level < wanted
            && let Some(gathered) = &mut self.gathered
        {
            gathered.split_less += 1;
        }
        self.budget = self.budget.saturating_sub(made(level));
        // Every layer's coordinates follow the split.
        let mut with_uvs = Vec::new();
        let mut sets = Vec::new();
        for (i, plan) in planned.iter_mut().enumerate() {
            if let Some(uvs) = plan.uvs.take() {
                with_uvs.push(i);
                sets.push(uvs);
            }
        }
        let mut colour_layers = Vec::new();
        for (i, plan) in planned.iter_mut().enumerate() {
            if let Some(pair) = plan.colours.take() {
                colour_layers.push(i);
                sets.extend(pair);
            }
        }
        grid4d_geom::displace::subdivide_flat(&mut self.tri, &mut sets, level);
        for i in colour_layers.into_iter().rev() {
            let ba = sets.pop()?;
            planned[i].colours = Some([sets.pop()?, ba]);
        }
        for (i, uvs) in with_uvs.into_iter().zip(sets) {
            planned[i].uvs = Some(uvs);
        }
        let channels = self.materials.get(planned[index].slot)?;
        let uvs = planned[index].uvs.as_ref()?;
        let mut directions = grid4d_geom::displace::displacement_directions(&self.tri);
        if mirrored {
            for d in &mut directions {
                *d = -*d;
            }
        }
        let offsets: Vec<f32> = uvs.iter().map(|&uv| channels.displacement(uv).unwrap_or(0.0)).collect();
        grid4d_geom::displace::displace(&mut self.tri, &directions, &offsets, DISPLACED_SMOOTHING);
        if mirrored {
            for n in &mut self.tri.normals {
                *n = -*n;
            }
        }
        Some(())
    }
}

/// What [`RenderScene::packed`] reads.
impl RenderScene {
    /// Its number: scenes with the same one are the same.
    pub(crate) const fn id(&self) -> u64 {
        self.id
    }

    /// The number of its shape: where its triangles are.
    pub(crate) fn shape_id(&self) -> u64 {
        self.shape.id
    }

    /// The number of what its layers have for corners.
    pub(crate) fn corners_id(&self) -> u64 {
        self.corners.id
    }

    pub(crate) fn bvh(&self) -> &Bvh {
        &self.shape.bvh
    }

    /// `triangle`'s corners and smoothed normals (standing still) and its
    /// object.
    pub(crate) fn still_triangle(&self, triangle: usize) -> Option<([Vec3; 3], [Vec3; 3], u32)> {
        let first = triangle * 3;
        let points = self.shape.triangles.points().get(first..first + 3)?;
        let normals = self.shape.normals.get(first..first + 3)?;
        let object = *self.shape.object_of.get(triangle)?;
        Some((
            [points[0], points[1], points[2]],
            [normals[0], normals[1], normals[2]],
            object,
        ))
    }

    /// The object of `triangle`.
    pub(crate) fn object_of(&self, triangle: usize) -> Option<usize> {
        let object = self.shape.object_of.get(triangle)?;
        usize::try_from(*object).ok()
    }

    /// At how many moments of the shutter interval the triangles are known (0:
    /// they stand still).
    pub(crate) fn moments(&self) -> usize {
        self.shape.motion.as_ref().map_or(0, |motion| motion.points.len())
    }

    /// `triangle`'s corners and smoothed normals at each moment; none if it
    /// stands still.
    pub(crate) fn moving_triangle(&self, triangle: usize) -> Vec<[[Vec3; 3]; 2]> {
        let first = triangle * 3;
        let of = |values: &[Vec3]| <[Vec3; 3]>::try_from(values.get(first..first + 3)?).ok();
        let Some(motion) = &self.shape.motion else {
            return Vec::new();
        };
        let moments = motion.points.iter().zip(&motion.normals);
        let moments: Vec<_> = moments.filter_map(|(p, n)| Some([of(p)?, of(n)?])).collect();
        if moments.windows(2).all(|pair| pair[0] == pair[1]) {
            return Vec::new();
        }
        moments
    }

    /// The objects, each with its triangles.
    pub(crate) fn objects(&self) -> impl Iterator<Item = (&Object, Range<usize>)> {
        let ends = self.objects.iter().skip(1).map(|next| next.first_triangle);
        let ends = ends.chain(std::iter::once(self.shape.object_of.len()));
        self.objects
            .iter()
            .zip(ends)
            .map(|(object, end)| (object, object.first_triangle..end))
    }

    /// `object`'s layers, bottom first.
    pub(crate) fn layers_of(&self, object: &Object) -> &[Layer] {
        self.layers.get(object.layers.0..object.layers.1).unwrap_or(&[])
    }

    pub(crate) fn material(&self, layer: &Layer) -> Option<&Channels> {
        self.materials.get(layer.material)
    }

    /// What layers' `coords`, `tangents` and `colours` start in.
    pub(crate) fn corner_tables(&self) -> (&[Vec2], &[Vec4], &[Vec4]) {
        (&self.corners.uvs, &self.corners.tangents, &self.corners.colours)
    }

    /// The picture's width per unit of height, for Camera projections.
    pub(crate) const fn aspect(&self) -> f32 {
        self.aspect
    }
}

/// The most cut-out surfaces a ray passes through.
const MAX_CUT_OUTS: u32 = 64;

impl RenderScene {
    /// The world bounds of every surface (min, max); `None` for an empty scene.
    #[must_use]
    pub fn bounds(&self) -> Option<(Vec3, Vec3)> {
        self.shape.bounds
    }

    /// Number of triangles.
    #[must_use]
    pub fn triangle_count(&self) -> usize {
        self.shape.object_of.len()
    }

    pub(crate) fn lights(&self) -> &[Light] {
        &self.lights
    }

    /// What surrounds the scene.
    pub(crate) fn environment(&self) -> Option<&EnvironmentLight> {
        self.environment.as_deref()
    }

    /// The area lights.
    pub(crate) fn areas(&self) -> &[AreaLight] {
        &self.areas
    }

    /// The table of lights with a surface: with emitting triangles or
    /// without.
    pub(crate) fn light_table(&self, emitters: bool) -> &LightTable {
        if emitters {
            &self.with_emitters
        } else {
            &self.areas_only
        }
    }

    /// A point on a light with a surface, chosen from `table` by power (`u`)
    /// and on the light as seen from `from` (`s`, `t`); the density includes
    /// the chance of choosing that light.
    pub(crate) fn sample_surface_light(
        &self,
        table: &LightTable,
        from: Vec3,
        (u, s, t): (f32, f32, f32),
        time: f32,
    ) -> Option<SurfaceSample> {
        let source = table.choose(u)?;
        let point = match source {
            Entry::Triangle(triangle) => {
                let triangle = usize::try_from(triangle).ok()?;
                let corners = self.corner_points(triangle, time)?;
                let cross = (corners[1] - corners[0]).cross(corners[2] - corners[0]);
                let area = cross.length() * 0.5;
                if area <= f32::MIN_POSITIVE {
                    return None;
                }
                // Even over the triangle: the square root folds the unit square onto it.
                let r = s.sqrt();
                let (a, b) = (1.0 - r, r * (1.0 - t));
                SurfacePoint {
                    position: corners[0] * a + corners[1] * b + corners[2] * (1.0 - a - b),
                    normal: cross / (2.0 * area),
                    density: table.triangle_chance(triangle) / area,
                }
            }
            Entry::Area(index) => {
                let index = usize::try_from(index).ok()?;
                let mut point = self.areas.get(index)?.sample(from, s, t);
                point.density *= table.area_chance(index);
                point
            }
        };
        Some(SurfaceSample { source, point })
    }

    /// Whether the light with `link` lights `triangle`'s object (every light
    /// without a link does).
    pub(crate) fn lit_by(&self, triangle: usize, link: Option<u8>) -> bool {
        let Some(bit) = link else {
            return true;
        };
        self.shape
            .object_of
            .get(triangle)
            .and_then(|&o| self.objects.get(usize::try_from(o).ok()?))
            .is_none_or(|object| object.unlit & (1u64 << bit) == 0)
    }

    /// The area of `triangle` at `time`.
    pub(crate) fn triangle_area(&self, triangle: usize, time: f32) -> f32 {
        self.corner_points(triangle, time)
            .map_or(0.0, |c| (c[1] - c[0]).cross(c[2] - c[0]).length() * 0.5)
    }

    /// The light `triangle` gives off at `position` at `time` (none where it
    /// is cut out).
    pub(crate) fn emission_at(&self, triangle: usize, position: Vec3, time: f32) -> Vec3 {
        self.surface_at(triangle, position, time)
            .map_or(Vec3::ZERO, |(surface, _)| surface.emission)
    }

    /// The nearest surface the ray `origin + t · dir` meets at `time` (0 – 1
    /// over the shutter interval; passing where surfaces are cut out).
    pub(crate) fn intersect(&self, origin: Vec3, dir: Vec3, time: f32) -> Option<Hit> {
        self.first_there(origin, dir, time, |start| self.cast(start, dir, time))
    }

    /// Like [`Self::intersect`] for a caller that looks only as far as
    /// `reach`: a surface farther away may be found or not.
    pub(crate) fn intersect_within(&self, origin: Vec3, dir: Vec3, time: f32, reach: f32) -> Option<Hit> {
        self.first_there(origin, dir, time, |start| self.cast_within(start, dir, time, reach))
    }

    /// The first surface along the ray that is not cut out where it is met.
    /// `cast` finds the nearest triangle from a point on.
    #[inline]
    fn first_there(
        &self,
        origin: Vec3,
        dir: Vec3,
        time: f32,
        cast: impl Fn(Vec3) -> Option<grid4d_geom::RayHit>,
    ) -> Option<Hit> {
        let mut start = origin;
        for _ in 0..MAX_CUT_OUTS {
            let hit = cast(start)?;
            let triangle = usize::try_from(hit.face).ok()?;
            let position = start + dir * hit.t;
            if let Some(found) = self.hit(triangle, position, time) {
                return Some(found);
            }
            start = position + dir * crate::trace::offset(position);
        }
        None
    }

    /// How much light passes along `origin + t · dir` before `distance`:
    /// none through an opaque surface, all where surfaces are cut out or
    /// belong to objects the light with `link` does not light (they cast no
    /// shadow of it), tinted through transmitting ones when `through_glass`
    /// (lights: their light cannot reach by refraction), none otherwise
    /// (emitting surfaces: paths refracted through the glass find them).
    pub(crate) fn transmittance(
        &self,
        origin: Vec3,
        dir: Vec3,
        distance: f32,
        through_glass: bool,
        link: Option<u8>,
        time: f32,
    ) -> Vec3 {
        let mut start = origin;
        let mut left = distance;
        let mut passed = Vec3::ONE;
        for _ in 0..MAX_CUT_OUTS {
            let Some(hit) = self.cast(start, dir, time) else {
                return passed;
            };
            if hit.t >= left {
                return passed;
            }
            let Ok(triangle) = usize::try_from(hit.face) else {
                return passed;
            };
            let position = start + dir * hit.t;
            let surface = if self.lit_by(triangle, link) {
                self.surface_at(triangle, position, time)
            } else {
                None
            };
            if let Some((surface, _)) = surface {
                let through = if through_glass { surface.transmitted() } else { 0.0 };
                if through <= 0.0 {
                    return Vec3::ZERO;
                }
                passed *= surface.color * through;
                if passed.max_element() <= 1e-4 {
                    return Vec3::ZERO;
                }
            }
            let step = crate::trace::offset(position);
            start = position + dir * step;
            left -= hit.t + step;
        }
        Vec3::ZERO
    }

    /// The triangle's corners (world) at `time` and its barycentric weights
    /// at `position`.
    fn corners(&self, triangle: usize, position: Vec3, time: f32) -> Option<([Vec3; 3], Vec3)> {
        let points = self.corner_points(triangle, time)?;
        let (a, e1, e2) = (points[0], points[1] - points[0], points[2] - points[0]);
        let p = position - a;
        let (d00, d01, d11) = (e1.dot(e1), e1.dot(e2), e2.dot(e2));
        let (d20, d21) = (p.dot(e1), p.dot(e2));
        let denominator = d00 * d11 - d01 * d01;
        let (wb, wc) = if denominator.abs() > f32::MIN_POSITIVE {
            (
                (d11 * d20 - d01 * d21) / denominator,
                (d00 * d21 - d01 * d20) / denominator,
            )
        } else {
            (0.0, 0.0)
        };
        Some((points, Vec3::new(1.0 - wb - wc, wb, wc)))
    }

    /// The surface where `triangle` is met at `position` and how its pictures
    /// bend the shading; `None` where every layer is cut out.
    fn surface_at(&self, triangle: usize, position: Vec3, time: f32) -> Option<(Surface, Bend)> {
        let object = self
            .shape
            .object_of
            .get(triangle)
            .and_then(|&o| self.objects.get(usize::try_from(o).ok()?))?;
        let layers = self.layers.get(object.layers.0..object.layers.1)?;
        if layers.is_empty() {
            return Some((object.plain, Bend::None));
        }
        let (corners, weights) = self.corners(triangle, position, time)?;
        let points = &corners[..];
        let local = triangle - object.first_triangle;
        // From the top layer down, the first one that is there.
        for layer in layers.iter().rev() {
            let channels = self.materials.get(layer.material)?;
            let corner_uvs = self.layer_uvs(layer, local, points);
            let uv = match layer.coords {
                Coords::None => None,
                Coords::Corners(_) => corner_uvs.map(|[a, b, c]| a * weights.x + b * weights.y + c * weights.z),
                Coords::Camera(camera, transform) => camera
                    .screen(position, self.aspect)
                    .map(|s| transform.transform_point2(Vec2::new(0.5 + s.x * 0.5, 0.5 - s.y * 0.5))),
            };
            if !channels.is_solid(uv) {
                continue;
            }
            let mut surface = channels.surface(uv);
            if let Some(start) = layer.colours {
                let i = start + local * 3;
                let rgba = self.corners.colours[i] * weights.x
                    + self.corners.colours[i + 1] * weights.y
                    + self.corners.colours[i + 2] * weights.z;
                surface.color *= Vec3::ONE.lerp(rgba.truncate(), rgba.w);
            }
            let mut bend = Bend::None;
            if let (Some(uv), Some(corner_uvs)) = (uv, corner_uvs) {
                if let Some(bent) = channels.normal(Some(uv)) {
                    let tangent = layer
                        .tangents
                        .and_then(|start| self.corners.tangents.get(start + local * 3..start + local * 3 + 3))
                        .map(|t| t[0] * weights.x + t[1] * weights.y + t[2] * weights.z)
                        .or_else(|| triangle_tangent(points, corner_uvs));
                    if let Some(tangent) = tangent {
                        bend = Bend::Normal { tangent, bent };
                    }
                } else if !layer.displaced
                    && channels.has_bump_map()
                    && let Some((pu, pv)) = derivatives(points, corner_uvs)
                    && let Some((_, step)) = channels.height(uv)
                {
                    // Half a texel either way: within the cell the picture
                    // is read from, its slope there.
                    let half = step * 0.5;
                    let height = |du: f32, dv: f32| channels.height(uv + Vec2::new(du, dv)).map_or(0.0, |(h, _)| h);
                    let hu = (height(half.x, 0.0) - height(-half.x, 0.0)) / step.x;
                    let hv = (height(0.0, half.y) - height(0.0, -half.y)) / step.y;
                    bend = Bend::Bump { pu, pv, hu, hv };
                }
            }
            return Some((surface, bend));
        }
        None
    }

    /// A layer's coordinates at the triangle's corners (`local`: the
    /// triangle's number in its object); `None` without pictures.
    fn layer_uvs(&self, layer: &Layer, local: usize, points: &[Vec3]) -> Option<[Vec2; 3]> {
        match layer.coords {
            Coords::None => None,
            Coords::Corners(start) => {
                let at = start + local * 3;
                let uvs = self.corners.uvs.get(at..at + 3)?;
                Some([uvs[0], uvs[1], uvs[2]])
            }
            Coords::Camera(camera, transform) => {
                let mut out = [Vec2::ZERO; 3];
                for (uv, &p) in out.iter_mut().zip(points) {
                    let s = camera.screen(p, self.aspect)?;
                    *uv = transform.transform_point2(Vec2::new(0.5 + s.x * 0.5, 0.5 - s.y * 0.5));
                }
                Some(out)
            }
        }
    }

    /// The hit on `triangle` at `position` at `time`; `None` where it is cut
    /// out.
    fn hit(&self, triangle: usize, position: Vec3, time: f32) -> Option<Hit> {
        let (surface, bend) = self.surface_at(triangle, position, time)?;
        let (points, weights) = self.corners(triangle, position, time)?;
        let normals = self.corner_normals(triangle, time)?;
        let geometric = (points[1] - points[0])
            .cross(points[2] - points[0])
            .normalize_or(Vec3::Y);
        let shading =
            (normals[0] * weights.x + normals[1] * weights.y + normals[2] * weights.z).normalize_or(geometric);
        Some(Hit {
            triangle,
            position,
            geometric,
            shading,
            surface,
            bend,
            time,
        })
    }
}

/// How a triangle's world points change per unit of u and of v; `None` when
/// its coordinates have no area.
fn derivatives(points: &[Vec3], uvs: [Vec2; 3]) -> Option<(Vec3, Vec3)> {
    let (dp1, dp2) = (points[1] - points[0], points[2] - points[0]);
    let (d1, d2) = (uvs[1] - uvs[0], uvs[2] - uvs[0]);
    let det = d1.x * d2.y - d1.y * d2.x;
    if det.abs() <= 1e-12 || !det.is_finite() {
        return None;
    }
    let pu = (dp1 * d2.y - dp2 * d1.y) / det;
    let pv = (dp2 * d1.x - dp1 * d2.x) / det;
    Some((pu, pv))
}

/// A triangle's own tangent (along increasing u, `w` the side of up the
/// picture), where no tangents are stored (Camera projections).
fn triangle_tangent(points: &[Vec3], uvs: [Vec2; 3]) -> Option<Vec4> {
    let (pu, pv) = derivatives(points, uvs)?;
    let normal = (points[1] - points[0]).cross(points[2] - points[0]);
    let t = pu.try_normalize()?;
    // Up the picture is decreasing v.
    let w = if normal.cross(t).dot(-pv) < 0.0 { -1.0 } else { 1.0 };
    Some(t.extend(w))
}

#[cfg(test)]
mod tests {
    use grid4d_geom::PolyMesh;
    use grid4d_scene::{Document, Node, ObjectKind, ObjectKindTag};

    use super::*;

    #[test]
    fn vertex_colours_interpolate_at_the_hit_and_multiply_base_colour() {
        use grid4d_scene::{Material, MaterialTag, Tag, VertexColour};
        let mesh = PolyMesh::from_faces(vec![Vec3::ZERO, Vec3::X, Vec3::Y], [[0, 1, 2]]).unwrap();
        let mut doc = Document::new("Triangle");
        let mut node = Node::new("Triangle", ObjectKind::polygon(MeshHandle::new(mesh)));
        let mut layer = VertexColour::white(3);
        for (i, c) in [Vec3::X, Vec3::Y, Vec3::Z].into_iter().enumerate() {
            *layer.values.get_mut(i).unwrap() = c.extend(0.5).to_array();
        }
        let mut m = Material::new("Skin");
        m.vertex_colour = layer.name.clone();
        m.color = [0.8, 0.4, 1.];
        let id = doc.scene.materials_mut().insert(m);
        node.data.tags = vec![Tag::VertexColour(layer), Tag::Material(MaterialTag::new(Some(id)))];
        doc.scene.insert(node);
        let mut eval = EvaluatedScene::for_render();
        eval.update(&doc.scene);
        let scene = RenderScene::textured(
            &eval,
            &Texturing {
                materials: doc.scene.materials(),
                pictures: &Pictures::new(),
                camera: RenderCamera::framing(-Vec3::ONE, Vec3::ONE, 1.),
                aspect: 1.,
                cameras: &[],
                displacement_budget: 0,
            },
        );
        let (s, _) = scene.surface_at(0, Vec3::new(0.25, 0.25, 0.), 0.).unwrap();
        assert!(s.color.abs_diff_eq(Vec3::new(0.6, 0.25, 0.625), 1e-5), "{:?}", s.color);
    }

    #[test]
    fn surfaces_become_world_triangles_and_markers_stay_out() {
        let mut doc = Document::new("scene");
        doc.scene
            .insert(Node::new("Cube", ObjectKindTag::Cube.default_kind()).with_position(Vec3::new(0.0, 100.0, 0.0)));
        doc.scene.insert(Node::new("Light", ObjectKind::light([1.0; 3], 1.0)));
        doc.scene
            .insert(Node::new("Camera", ObjectKindTag::Camera.default_kind()));
        let mut eval = EvaluatedScene::for_render();
        eval.update(&doc.scene);
        let scene = RenderScene::new(&eval);
        assert_eq!(scene.triangle_count(), 12, "the cube only");
        let (min, max) = scene.bounds().unwrap();
        assert!(min.abs_diff_eq(Vec3::new(-100.0, 0.0, -100.0), 1e-3));
        assert!(max.abs_diff_eq(Vec3::new(100.0, 200.0, 100.0), 1e-3));
        assert_eq!(scene.lights().len(), 1);

        // A ray down onto the top face.
        let hit = scene.intersect(Vec3::new(10.0, 500.0, 20.0), Vec3::NEG_Y, 0.0).unwrap();
        assert!(hit.position.abs_diff_eq(Vec3::new(10.0, 200.0, 20.0), 1e-3));
        assert!(hit.geometric.y.abs() > 0.999 && hit.shading.abs_diff_eq(Vec3::Y, 1e-4));
        let above = Vec3::new(10.0, 500.0, 20.0);
        assert_eq!(
            scene.transmittance(above, Vec3::NEG_Y, 400.0, true, None, 0.0),
            Vec3::ZERO
        );
        assert_eq!(
            scene.transmittance(above, Vec3::NEG_Y, 250.0, true, None, 0.0),
            Vec3::ONE
        );
    }

    #[test]
    fn clones_are_rendered() {
        use grid4d_geom::cloner::{Cloner, Layout, Radial};
        let mut doc = Document::new("clones");
        let cloner = doc.scene.insert(Node::new(
            "Cloner",
            ObjectKind::cloner(Cloner {
                layout: Layout::Radial(Radial {
                    count: 8,
                    ..Radial::default()
                }),
                ..Cloner::default()
            }),
        ));
        doc.scene
            .insert_child(cloner, Node::new("Cube", ObjectKindTag::Cube.default_kind()))
            .unwrap();
        let mut eval = EvaluatedScene::for_render();
        eval.update(&doc.scene);
        let scene = RenderScene::new(&eval);
        assert_eq!(scene.triangle_count(), 8 * 12, "eight cubes");
        let (min, max) = scene.bounds().unwrap();
        assert!(min.x < -400.0 && max.x > 400.0, "around the ring: {min} {max}");
    }

    #[test]
    fn clones_take_their_cloners_id_and_materials_their_place() {
        use grid4d_geom::cloner::Cloner;
        use grid4d_scene::{Material, MaterialTag, Tag};
        let mut doc = Document::new("ids");
        let red = doc.scene.materials_mut().insert(Material::new("Red"));
        let blue = doc.scene.materials_mut().insert(Material::new("Blue"));
        let mut plane = Node::new("Plane", ObjectKindTag::Plane.default_kind());
        plane.data.tags = vec![Tag::Material(MaterialTag::new(Some(blue)))];
        doc.scene.insert(plane);
        let mut cloner = Node::new("Cloner", ObjectKind::cloner(Cloner::default()));
        cloner.data.tags = vec![Tag::Material(MaterialTag::new(Some(red)))];
        let cloner = doc.scene.insert(cloner);
        doc.scene
            .insert_child(cloner, Node::new("Cube", ObjectKindTag::Cube.default_kind()))
            .unwrap();
        let mut eval = EvaluatedScene::for_render();
        eval.update(&doc.scene);
        let pictures = Pictures::new();
        let texturing = Texturing {
            materials: doc.scene.materials(),
            pictures: &pictures,
            camera: RenderCamera::framing(Vec3::splat(-1.0), Vec3::ONE, 1.0),
            aspect: 1.0,
            cameras: &[],
            displacement_budget: 20_000_000,
        };
        let scene = RenderScene::textured(&eval, &texturing);
        let id_of = |node| scene.object_ids().iter().find(|&&(_, n)| n == node).map(|&(id, _)| id);
        let cloner_id = id_of(cloner).unwrap();
        let mut seen = Vec::new();
        for triangle in 0..scene.triangle_count() {
            let ids = scene.ids_of(triangle);
            if !seen.contains(&ids) {
                seen.push(ids);
            }
        }
        seen.sort_unstable();
        // The plane (Blue, second in the Material Manager) and every clone
        // as the Cloner (Red, first).
        let plane = seen.iter().find(|&&(id, _)| id != cloner_id).unwrap().0;
        let mut expected = vec![(plane, 2), (cloner_id, 1)];
        expected.sort_unstable();
        assert_eq!(seen, expected);
        // Without materials, no material IDs.
        let plain = RenderScene::new(&eval);
        assert!((0..plain.triangle_count()).all(|t| plain.ids_of(t).1 == 0));
    }

    /// A 100 cm plane whose Bump picture (`texels`, linear grey, `width`
    /// wide, one high) displaces it by 10 cm from mid grey, split `level`
    /// times, within `budget` triangles.
    fn displaced_plane(width: u32, texels: Vec<u8>, level: u32, budget: usize) -> RenderScene {
        use std::sync::Arc;

        use grid4d_scene::{Channel, Material, MaterialTag, Tag, Texture, TextureSlot};

        use crate::picture::{Picture, Texels};

        let mut doc = Document::new("displaced");
        let height = doc.scene.textures_mut().insert(Texture::linked("height.png".into()));
        let mut material = Material::new("Relief");
        *material.map_mut(Channel::Bump) = Some(TextureSlot::new(height));
        (material.displace, material.bump_height, material.displacement_level) = (true, 10.0, level);
        let material = doc.scene.materials_mut().insert(material);
        let mut plane = Node::new(
            "Plane",
            ObjectKind::Plane {
                width: 100.0,
                depth: 100.0,
                width_segments: 1,
                depth_segments: 1,
            },
        );
        plane.data.tags = vec![Tag::Material(MaterialTag::new(Some(material)))];
        doc.scene.insert(plane);
        let mut eval = EvaluatedScene::for_render();
        eval.update(&doc.scene);
        let mut pictures = Pictures::new();
        let rgba: Vec<u8> = texels.iter().flat_map(|&v| [v, v, v, 255]).collect();
        let texels = Texels::Linear8(Arc::from(rgba));
        pictures.insert(height, Arc::new(Picture::new(width, 1, texels).unwrap()));
        let texturing = Texturing {
            materials: doc.scene.materials(),
            pictures: &pictures,
            camera: RenderCamera::framing(Vec3::splat(-1.0), Vec3::ONE, 1.0),
            aspect: 1.0,
            cameras: &[],
            displacement_budget: budget,
        };
        RenderScene::textured(&eval, &texturing)
    }

    #[test]
    fn a_height_picture_raises_and_lowers_the_surface() {
        // Stripes: black, white, black, white across the plane.
        let scene = displaced_plane(8, vec![0, 0, 255, 255, 0, 0, 255, 255], 5, usize::MAX);
        assert_eq!(scene.triangle_count(), 2 * 4usize.pow(5));
        let (min, max) = scene.bounds().unwrap();
        assert!((max.y - 5.0).abs() < 0.2 && (min.y + 5.0).abs() < 0.2, "{min} {max}");
        // A ray straight down on a white stripe meets the ridge's top, on a
        // black one the groove's bottom.
        let across = |x: f32| {
            scene
                .intersect(Vec3::new(x, 50.0, 0.0), Vec3::NEG_Y, 0.0)
                .unwrap()
                .position
                .y
        };
        let (ridge, groove) = (across(-12.5), across(-37.5));
        assert!(
            (ridge - 5.0).abs() < 0.2 && (groove + 5.0).abs() < 0.2,
            "{ridge} {groove}"
        );
        // Mid grey stays where it was.
        let flat = displaced_plane(1, vec![128], 3, usize::MAX);
        let (min, max) = flat.bounds().unwrap();
        assert!(min.y.abs() < 0.05 && max.y.abs() < 0.05, "{min} {max}");
        assert_eq!(flat.split_less(), 0);
    }

    #[test]
    fn the_budget_limits_the_split_and_level_zero_moves_the_points_only() {
        let white = vec![255];
        let limited = displaced_plane(1, white.clone(), 6, 200);
        // 2 × 4³ = 128 fits in 200; 2 × 4⁴ = 512 would not.
        assert_eq!(limited.triangle_count(), 128);
        assert_eq!(limited.split_less(), 1);
        let moved = displaced_plane(1, white, 0, usize::MAX);
        assert_eq!(moved.triangle_count(), 2);
        let (min, max) = moved.bounds().unwrap();
        assert!((min.y - 5.0).abs() < 1e-3 && (max.y - 5.0).abs() < 1e-3, "{min} {max}");
    }

    #[test]
    fn rays_and_shadows_pass_where_surfaces_are_cut_out() {
        use std::sync::Arc;

        use grid4d_scene::{Channel, Material, MaterialTag, Tag, Texture, TextureSlot};

        use crate::picture::{Picture, Texels};

        let mut doc = Document::new("cut");
        let mask = doc.scene.textures_mut().insert(Texture::linked("mask.png".into()));
        let mut material = Material::new("Mask");
        *material.map_mut(Channel::Opacity) = Some(TextureSlot::new(mask));
        let material = doc.scene.materials_mut().insert(material);
        let mut plane = Node::new("Plane", ObjectKindTag::Plane.default_kind());
        plane.data.tags = vec![Tag::Material(MaterialTag::new(Some(material)))];
        doc.scene.insert(plane);
        let mut eval = EvaluatedScene::for_render();
        eval.update(&doc.scene);
        let mut pictures = Pictures::new();
        // Solid on the left half (u < 0.5: x < 0), cut out on the right.
        let texels = Texels::Linear8(Arc::from([255u8, 0, 0, 255, 0, 0, 0, 255]));
        pictures.insert(mask, Arc::new(Picture::new(2, 1, texels).unwrap()));
        let texturing = Texturing {
            materials: doc.scene.materials(),
            pictures: &pictures,
            camera: RenderCamera::framing(Vec3::splat(-1.0), Vec3::ONE, 1.0),
            aspect: 1.0,
            cameras: &[],
            displacement_budget: 20_000_000,
        };
        let scene = RenderScene::textured(&eval, &texturing);
        let (solid, cut) = (Vec3::new(-50.0, 100.0, 0.0), Vec3::new(50.0, 100.0, 0.0));
        assert!(scene.intersect(solid, Vec3::NEG_Y, 0.0).is_some());
        assert_eq!(
            scene.transmittance(solid, Vec3::NEG_Y, 200.0, true, None, 0.0),
            Vec3::ZERO
        );
        assert!(scene.intersect(cut, Vec3::NEG_Y, 0.0).is_none(), "cut out");
        assert_eq!(scene.transmittance(cut, Vec3::NEG_Y, 200.0, true, None, 0.0), Vec3::ONE);
        // Without materials it is whole.
        assert!(RenderScene::new(&eval).intersect(cut, Vec3::NEG_Y, 0.0).is_some());
    }
}
