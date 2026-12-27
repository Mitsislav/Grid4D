//! Tags: properties or behaviour added to an object without changing its kind
//! (see `docs/reference/tag-basics.md`). They live in [`NodeData::tags`], so every
//! tag edit is an ordinary data edit (undo, save) of the object.
//!
//! [`NodeData::tags`]: crate::NodeData::tags

use glam::{Affine2, Mat4, Vec2, Vec3};
use grid4d_geom::deformers::AxisDirection;
pub use grid4d_geom::uv::Projection;

use crate::{Constraint, Ik, MaterialId, NodeId, Param, Sculpt, Target, Transform, Weights};

/// Grid4D's smoothing for objects without a Phong tag: 80° (radians).
pub const DEFAULT_PHONG_ANGLE: f32 = 80.0 * std::f32::consts::PI / 180.0;

/// A tag on an object.
#[derive(Clone, Debug, PartialEq)]
pub enum Tag {
    /// A polygon object's sculpted levels and layers (shared: a stroke copies
    /// only the offsets it changes).
    Sculpt(std::sync::Arc<Sculpt>),
    /// How the object's mesh is smoothed. With `angle_limit` off everything
    /// connected is smooth; otherwise edges sharper than `angle` (radians) stay hard.
    /// `weighted`: weighted normals (large faces stay flat, step 17.8).
    Phong {
        angle_limit: bool,
        angle: f32,
        weighted: bool,
    },
    /// Channels of the transform the viewport and the Coordinates fields may not change.
    Protection {
        position: bool,
        scale: bool,
        rotation: bool,
    },
    /// Turns the object to face another one.
    Target(Target),
    /// Bends the chain of joints from the object to another one below it so
    /// that its end stays on a goal (step 22.5, `docs/reference/tag-ik.md`).
    Ik(Ik),
    /// Makes the object follow others (step 22.5,
    /// `docs/reference/tag-constraint.md`); an object may carry several,
    /// applied in order.
    Constraint(Constraint),
    /// Puts the object on a spline (step 20.4,
    /// `docs/reference/tag-along-path.md`).
    AlongPath(AlongPath),
    /// Links a material to the object (and its children without their own)
    /// and says how it lies on the surface. An object may carry several:
    /// later ones lie over earlier ones.
    Material(MaterialTag),
    /// Makes the object a rigid or collider body in the simulation.
    Dynamics(crate::Body),
    /// A weight per point of a polygon object (step 18.3,
    /// `docs/reference/vertex-map.md`); an object may carry several, told
    /// apart by name.
    VertexMap(VertexMap),
    VertexColour(VertexColour),
    /// A set of a Cloner's clones by number (step 18.4,
    /// `docs/reference/mograph-cloner-2.md`): effectors' Clone Selection
    /// layers name it.
    CloneSelection(CloneSelection),
    /// Which joints carry each point of a polygon object (step 22.3,
    /// `docs/reference/deformer-skin.md`); shared: copies cost nothing.
    Weights(std::sync::Arc<Weights>),
}

/// An Along Path tag's settings.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct AlongPath {
    /// The object whose curve is the path.
    pub spline: Option<NodeId>,
    /// Where on the path, as a share of its length (1 = 100 %); animatable
    /// ([`Param::PathPosition`](crate::Param::PathPosition)). Beyond 0 – 1 a
    /// closed path goes round and an open one stops at its ends.
    pub position: f32,
    /// Added to `position`.
    pub offset: f32,
    /// Turns the object along the path.
    pub tangential: bool,
    /// The object's own axis that points along the path.
    pub axis: AxisDirection,
    /// The world direction the object's top leans towards.
    pub up: AxisDirection,
}

impl Default for AlongPath {
    fn default() -> Self {
        Self {
            spline: None,
            position: 0.0,
            offset: 0.0,
            tangential: true,
            axis: AxisDirection::PlusZ,
            up: AxisDirection::PlusY,
        }
    }
}

impl AlongPath {
    /// The settings a new tag gets on an object of `kind`: cameras and lights
    /// look along −Z, everything else goes forward along +Z.
    #[must_use]
    pub fn for_kind(kind: &crate::ObjectKind) -> Self {
        let axis = match kind {
            crate::ObjectKind::Camera { .. } | crate::ObjectKind::Light { .. } => AxisDirection::MinusZ,
            _ => AxisDirection::PlusZ,
        };
        Self {
            axis,
            ..Self::default()
        }
    }

    /// The share of the path's length the object is at.
    #[must_use]
    pub fn share(&self) -> f32 {
        self.position + self.offset
    }
}

/// A Clone Selection tag's settings.
#[derive(Clone, Debug, PartialEq)]
pub struct CloneSelection {
    pub name: String,
    /// The selected clones' numbers (shared: evaluation reads them without a
    /// copy). Numbers past the Cloner's count are kept and do nothing.
    pub clones: std::sync::Arc<grid4d_geom::BitSet>,
}

impl CloneSelection {
    /// The name a new selection gets.
    pub const DEFAULT_NAME: &'static str = "Clone Selection";
}

/// Where a Vertex Map's weights come from.
#[derive(Clone, Debug, PartialEq)]
pub enum MapSource {
    /// A weight per point (0 – 1), kept with the object; `None`: none yet
    /// (every weight 0). Shorter than the mesh: the rest are 0.
    Stored(Option<grid4d_geom::chunked::Chunked<f32>>),
    /// Made by fields at each point (in the world), every frame.
    Fields(crate::FieldList),
}

/// A Vertex Map tag's settings.
#[derive(Clone, Debug, PartialEq)]
pub struct VertexMap {
    /// How deformers' Vertex Map layers name it.
    pub name: String,
    pub source: MapSource,
}

impl VertexMap {
    /// The name a new map gets.
    pub const DEFAULT_NAME: &'static str = "Vertex Map";

    /// Editable point data, zero-padded or truncated to the current mesh.
    /// Field lists have no writable storage.
    #[must_use]
    pub fn stored(&self, count: usize) -> Option<grid4d_geom::chunked::Chunked<f32>> {
        let MapSource::Stored(values) = &self.source else {
            return None;
        };
        match values {
            Some(w) if w.len() == count => Some(w.clone()),
            Some(w) if w.len() > count => w.prefix(count),
            Some(w) => {
                let mut padded = grid4d_geom::chunked::Chunked::filled(count, 0.);
                for (i, &v) in w.iter().enumerate() {
                    if v != 0.
                        && let Some(slot) = padded.get_mut(i)
                    {
                        *slot = v;
                    }
                }
                Some(padded)
            }
            None => Some(grid4d_geom::chunked::Chunked::filled(count, 0.)),
        }
    }

    /// Its stored weight at point `p` (0 when made by fields or past its end).
    #[must_use]
    pub fn weight(&self, p: usize) -> f32 {
        match &self.source {
            MapSource::Stored(Some(weights)) => weights.get(p).copied().unwrap_or(0.0),
            MapSource::Stored(None) | MapSource::Fields(_) => 0.0,
        }
    }
}

/// Linear, unpremultiplied RGBA in polygon point order.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct VertexColour {
    pub name: String,
    pub values: grid4d_geom::chunked::Chunked<[f32; 4]>,
}

impl VertexColour {
    pub const DEFAULT_NAME: &'static str = "Vertex Colour";

    #[must_use]
    pub fn white(count: usize) -> Self {
        Self {
            name: Self::DEFAULT_NAME.into(),
            values: grid4d_geom::chunked::Chunked::filled(count, [1.; 4]),
        }
    }

    #[must_use]
    pub fn at(&self, point: usize) -> [f32; 4] {
        self.values.get(point).copied().unwrap_or([1.; 4])
    }

    /// Makes the layer hold `count` colours: those of the first points stay,
    /// points it has none for are white.
    pub fn fit(&mut self, count: usize) {
        if self.values.len() != count {
            let values: Vec<_> = (0..count).map(|p| self.at(p)).collect();
            self.values = values.as_slice().into();
        }
    }

    /// The subdivision order is original points, edge midpoints, then face centres.
    pub fn refine(&mut self, mesh: &grid4d_geom::PolyMesh) {
        let topology = grid4d_geom::Topology::build(mesh);
        let average = |points: &[u32]| {
            let sum = points
                .iter()
                .map(|&p| glam::Vec4::from_array(self.at(p as usize)))
                .sum::<glam::Vec4>();
            (sum / points.len().max(1) as f32).min(glam::Vec4::ONE).to_array()
        };
        let values: Vec<_> = self
            .values
            .iter()
            .copied()
            .chain(topology.edges().iter().map(|edge| average(edge)))
            .chain(mesh.faces().map(average))
            .collect();
        self.values = values.as_slice().into();
    }
}

/// The kinds of tag, for menus and icons.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum TagKind {
    Phong,
    Protection,
    Target,
    Ik,
    Constraint,
    AlongPath,
    Material,
    Dynamics,
    VertexMap,
    VertexColour,
    CloneSelection,
    Sculpt,
    Weights,
}

impl TagKind {
    pub const ALL: [Self; 13] = [
        Self::Phong,
        Self::Protection,
        Self::Target,
        Self::Ik,
        Self::Constraint,
        Self::AlongPath,
        Self::Material,
        Self::Dynamics,
        Self::VertexMap,
        Self::VertexColour,
        Self::CloneSelection,
        Self::Sculpt,
        Self::Weights,
    ];

    /// An object may carry several of these.
    #[must_use]
    pub const fn repeats(self) -> bool {
        matches!(
            self,
            Self::Material | Self::VertexColour | Self::VertexMap | Self::CloneSelection | Self::Constraint
        )
    }

    #[must_use]
    pub const fn label(self) -> &'static str {
        match self {
            Self::Phong => "Phong",
            Self::Protection => "Protection",
            Self::Target => "Target",
            Self::Ik => "IK",
            Self::Constraint => "Constraint",
            Self::AlongPath => "Along Path",
            Self::Material => "Material",
            Self::Dynamics => "Rigid Body",
            Self::VertexMap => "Vertex Map",
            Self::VertexColour => VertexColour::DEFAULT_NAME,
            Self::CloneSelection => "Clone Selection",
            Self::Sculpt => "Sculpt",
            Self::Weights => "Weights",
        }
    }

    /// A new tag of this kind with its default settings.
    #[must_use]
    pub fn default_tag(self) -> Tag {
        match self {
            Self::Phong => Tag::Phong {
                angle_limit: true,
                angle: DEFAULT_PHONG_ANGLE,
                weighted: false,
            },
            Self::Protection => Tag::Protection {
                position: true,
                scale: true,
                rotation: true,
            },
            Self::Target => Tag::Target(Target::default()),
            Self::Ik => Tag::Ik(Ik::default()),
            Self::Constraint => Tag::Constraint(Constraint::default()),
            Self::AlongPath => Tag::AlongPath(AlongPath::default()),
            Self::Material => Tag::Material(MaterialTag::new(None)),
            Self::Dynamics => Tag::Dynamics(crate::Body::rigid()),
            Self::VertexMap => Tag::VertexMap(VertexMap {
                name: String::new(),
                source: MapSource::Stored(None),
            }),
            Self::VertexColour => Tag::VertexColour(Default::default()),
            Self::Sculpt => Tag::Sculpt(Default::default()),
            Self::Weights => Tag::Weights(Default::default()),
            Self::CloneSelection => Tag::CloneSelection(CloneSelection {
                name: String::new(),
                clones: std::sync::Arc::new(grid4d_geom::BitSet::new()),
            }),
        }
    }
}

impl Tag {
    /// Its number `param`; `None` when that is not this tag's.
    #[must_use]
    pub fn param(&self, param: Param) -> Option<f32> {
        match (self, param) {
            (Self::AlongPath(path), Param::PathPosition) => Some(path.position),
            (Self::Target(target), Param::TargetStrength) => Some(target.strength),
            (Self::Ik(ik), Param::IkStrength) => Some(ik.strength),
            (Self::Constraint(c), Param::ConstraintStrength(id)) if c.id == id => Some(c.strength),
            (Self::Constraint(c), Param::ConstraintWeight(id, target)) if c.id == id => {
                c.target(target).map(|t| t.weight)
            }
            _ => None,
        }
    }

    /// Sets its number `param` (nothing when that is not this tag's).
    pub fn set_param(&mut self, param: Param, value: f32) {
        match (self, param) {
            (Self::AlongPath(path), Param::PathPosition) => path.position = value,
            (Self::Target(target), Param::TargetStrength) => target.strength = value,
            (Self::Ik(ik), Param::IkStrength) => ik.strength = value,
            (Self::Constraint(c), Param::ConstraintStrength(id)) if c.id == id => c.strength = value,
            (Self::Constraint(c), Param::ConstraintWeight(id, target)) if c.id == id => {
                if let Some(target) = c.targets.iter_mut().find(|t| t.id == target) {
                    target.weight = value;
                }
            }
            _ => {}
        }
    }

    /// The numbers of its that can be animated.
    #[must_use]
    pub fn params(&self) -> Vec<Param> {
        match self {
            Self::AlongPath(_) => vec![Param::PathPosition],
            Self::Target(_) => vec![Param::TargetStrength],
            Self::Ik(_) => vec![Param::IkStrength],
            Self::Constraint(c) => std::iter::once(Param::ConstraintStrength(c.id))
                .chain(c.targets.iter().map(|t| Param::ConstraintWeight(c.id, t.id)))
                .collect(),
            _ => Vec::new(),
        }
    }

    /// Whether it says where its object is or how it is turned.
    #[must_use]
    pub const fn poses(&self) -> bool {
        matches!(
            self,
            Self::AlongPath(_) | Self::Target(_) | Self::Ik(_) | Self::Constraint(_)
        )
    }

    /// The objects it reads the places of to pose its own (a chain's end
    /// too: the joints on the way decide how the chain bends).
    #[must_use]
    pub fn posed_by(&self) -> Vec<NodeId> {
        match self {
            Self::AlongPath(path) => path.spline.into_iter().collect(),
            Self::Target(target) => [target.target, target.up].into_iter().flatten().collect(),
            Self::Ik(ik) => [ik.end, ik.goal, ik.pole].into_iter().flatten().collect(),
            Self::Constraint(constraint) => constraint.targets.iter().filter_map(|t| t.object).collect(),
            _ => Vec::new(),
        }
    }

    #[must_use]
    pub const fn kind(&self) -> TagKind {
        match self {
            Self::Phong { .. } => TagKind::Phong,
            Self::Protection { .. } => TagKind::Protection,
            Self::Target(_) => TagKind::Target,
            Self::Ik(_) => TagKind::Ik,
            Self::Constraint(_) => TagKind::Constraint,
            Self::AlongPath(_) => TagKind::AlongPath,
            Self::Material(_) => TagKind::Material,
            Self::Dynamics(_) => TagKind::Dynamics,
            Self::VertexMap(_) => TagKind::VertexMap,
            Self::VertexColour(_) => TagKind::VertexColour,
            Self::CloneSelection(_) => TagKind::CloneSelection,
            Self::Sculpt(_) => TagKind::Sculpt,
            Self::Weights(_) => TagKind::Weights,
        }
    }
}

/// Where a projection's shape sits in the object's space (see
/// `docs/reference/tag-material.md`): its centre, its turn (heading, pitch,
/// bank in radians) and its full size along its own axes.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Placement {
    pub position: Vec3,
    pub rotation: Vec3,
    pub size: Vec3,
}

impl Placement {
    /// The placement that fits the box `min` – `max` (unturned).
    #[must_use]
    pub fn fitted(min: Vec3, max: Vec3) -> Self {
        Self {
            position: (min + max) * 0.5,
            rotation: Vec3::ZERO,
            size: max - min,
        }
    }

    /// From the object's space into the shape's own (the cube −1 … 1).
    #[must_use]
    pub fn to_unit(&self) -> Mat4 {
        let transform = Transform {
            position: self.position,
            rotation: self.rotation,
            scale: (self.size * 0.5).max(Vec3::splat(1e-4)),
        };
        transform.matrix().inverse()
    }
}

/// A Material tag: the material and how it is projected onto the surface.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct MaterialTag {
    pub material: Option<MaterialId>,
    pub projection: Projection,
    /// Added to the coordinates after tiling, in picture widths (U, V).
    pub offset: [f32; 2],
    /// Repeats across the coordinates (U, V); never 0.
    pub tiling: [f32; 2],
    /// Turns the coordinates about the picture's centre (radians).
    pub rotation: f32,
    /// Where the projection's shape sits; `None`: fitted to the bounding box
    /// of each object the tag reaches (follows it as it changes). Unused by UV
    /// and Camera.
    pub placement: Option<Placement>,
    /// Camera projection: the camera object (`None`: the view's camera).
    pub camera: Option<NodeId>,
}

impl MaterialTag {
    /// `material` on the object's own UVs, once.
    #[must_use]
    pub const fn new(material: Option<MaterialId>) -> Self {
        Self {
            material,
            projection: Projection::Uv,
            offset: [0.0; 2],
            tiling: [1.0; 2],
            rotation: 0.0,
            placement: None,
            camera: None,
        }
    }

    /// The change the tag makes to projected coordinates: turned about the
    /// picture's centre, repeated `tiling` times, then shifted by `offset`.
    #[must_use]
    pub fn uv_transform(&self) -> Affine2 {
        Affine2::from_translation(Vec2::from(self.offset))
            * Affine2::from_scale(Vec2::from(self.tiling))
            * Affine2::from_translation(Vec2::splat(0.5))
            * Affine2::from_angle(-self.rotation)
            * Affine2::from_translation(Vec2::splat(-0.5))
    }

    /// From the space of an object it reaches into the projection's shape's
    /// own, for an object with object-space `bounds` (min, max); `None` for UV
    /// and Camera, or a fitted shape on an object without bounds.
    #[must_use]
    pub fn to_unit(&self, bounds: Option<(Vec3, Vec3)>) -> Option<Mat4> {
        if !self.projection.has_shape() {
            return None;
        }
        match self.placement {
            Some(placement) => Some(placement.to_unit()),
            None => bounds.map(|(min, max)| grid4d_geom::uv::fit(min, max)),
        }
    }

    /// Every number, for finiteness checks.
    #[must_use]
    pub fn numbers(&self) -> Vec<f32> {
        let mut out = vec![
            self.offset[0],
            self.offset[1],
            self.tiling[0],
            self.tiling[1],
            self.rotation,
        ];
        if let Some(p) = &self.placement {
            out.extend(p.position.to_array());
            out.extend(p.rotation.to_array());
            out.extend(p.size.to_array());
        }
        out
    }

    /// The tag with a zero tiling made 1 and a placement's size kept positive.
    #[must_use]
    pub fn validated(mut self) -> Self {
        for t in &mut self.tiling {
            if t.abs() < 1e-6 {
                *t = 1.0;
            }
        }
        if let Some(p) = &mut self.placement {
            p.size = p.size.abs();
        }
        self
    }
}

/// Which transform channels are protected (all `false` without a Protection tag).
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Protection {
    pub position: bool,
    pub scale: bool,
    pub rotation: bool,
}

/// Reading an object's tags.
pub trait Tags {
    fn sculpt(&self) -> Option<&std::sync::Arc<Sculpt>>;
    /// Its Weights tag's contents.
    fn weights(&self) -> Option<&std::sync::Arc<Weights>>;
    /// The object's smoothing angle (radians): its Phong tag's, 180° with the
    /// angle limit off, or [`DEFAULT_PHONG_ANGLE`] without a tag.
    fn smoothing_angle(&self) -> f32;
    /// How its normals are made: its smoothing angle, weighted when its
    /// Phong tag asks for weighted normals.
    fn smoothing(&self) -> grid4d_geom::Smoothing;
    fn protection(&self) -> Protection;
    /// Its Target tag's settings, a target named or not (the strength without
    /// animation: see [`NodeData::tag_at`](crate::NodeData::tag_at)).
    fn target(&self) -> Option<&Target>;
    /// Its IK tag's settings, complete or not (the strength without animation).
    fn ik(&self) -> Option<&Ik>;
    /// Its Constraint tags, in order.
    fn constraints(&self) -> impl Iterator<Item = &Constraint>;
    /// Its Along Path tag's settings, a path named or not (Position without
    /// animation: see [`NodeData::along_path_at`](crate::NodeData::along_path_at)).
    fn along_path(&self) -> Option<&AlongPath>;
    /// The index of its tag of `kind`, if it has one.
    fn tag_index(&self, kind: TagKind) -> Option<usize>;
    /// The material it shows: its last Material tag's that links one.
    fn material(&self) -> Option<MaterialId>;
    /// The material of its last Material tag whose link passes `exists`.
    fn material_in(&self, exists: impl Fn(MaterialId) -> bool) -> Option<MaterialId>;
    /// Its Material tags, in order (each later one over the earlier ones).
    fn material_tags(&self) -> impl Iterator<Item = &MaterialTag>;
    /// Its Vertex Map named `name` (the first, if two share it).
    fn vertex_map(&self, name: &str) -> Option<&VertexMap>;
    fn vertex_colour(&self, name: &str) -> Option<&VertexColour>;
    /// Its Clone Selection named `name` (the first, if two share it).
    fn clone_selection(&self, name: &str) -> Option<&CloneSelection>;
}

impl Tags for [Tag] {
    fn sculpt(&self) -> Option<&std::sync::Arc<Sculpt>> {
        self.iter().find_map(|tag| {
            if let Tag::Sculpt(layer) = tag {
                Some(layer)
            } else {
                None
            }
        })
    }
    fn weights(&self) -> Option<&std::sync::Arc<Weights>> {
        self.iter().find_map(|tag| match tag {
            Tag::Weights(weights) => Some(weights),
            _ => None,
        })
    }

    fn smoothing_angle(&self) -> f32 {
        self.iter()
            .find_map(|tag| match *tag {
                Tag::Phong { angle_limit, angle, .. } => Some(if angle_limit {
                    angle.clamp(0.0, std::f32::consts::PI)
                } else {
                    std::f32::consts::PI
                }),
                Tag::Protection { .. }
                | Tag::Target(_)
                | Tag::Ik(_)
                | Tag::Constraint(_)
                | Tag::Material(_)
                | Tag::AlongPath(_)
                | Tag::Dynamics(_)
                | Tag::VertexColour(_)
                | Tag::VertexMap(_)
                | Tag::Sculpt(_)
                | Tag::Weights(_)
                | Tag::CloneSelection(_) => None,
            })
            .unwrap_or(DEFAULT_PHONG_ANGLE)
    }

    fn smoothing(&self) -> grid4d_geom::Smoothing {
        let weighted = self.iter().any(|tag| matches!(tag, Tag::Phong { weighted: true, .. }));
        if weighted {
            grid4d_geom::Smoothing::Weighted(self.smoothing_angle())
        } else {
            grid4d_geom::Smoothing::Angle(self.smoothing_angle())
        }
    }

    fn protection(&self) -> Protection {
        self.iter().fold(Protection::default(), |p, tag| match *tag {
            Tag::Protection {
                position,
                scale,
                rotation,
            } => Protection {
                position: p.position || position,
                scale: p.scale || scale,
                rotation: p.rotation || rotation,
            },
            Tag::Phong { .. }
            | Tag::Target(_)
            | Tag::Ik(_)
            | Tag::Constraint(_)
            | Tag::Material(_)
            | Tag::AlongPath(_)
            | Tag::Dynamics(_)
            | Tag::VertexColour(_)
            | Tag::VertexMap(_)
            | Tag::Sculpt(_)
            | Tag::Weights(_)
            | Tag::CloneSelection(_) => p,
        })
    }

    fn target(&self) -> Option<&Target> {
        self.iter().find_map(|tag| match tag {
            Tag::Target(target) => Some(target),
            _ => None,
        })
    }

    fn ik(&self) -> Option<&Ik> {
        self.iter().find_map(|tag| match tag {
            Tag::Ik(ik) => Some(ik),
            _ => None,
        })
    }

    fn constraints(&self) -> impl Iterator<Item = &Constraint> {
        self.iter().filter_map(|tag| match tag {
            Tag::Constraint(constraint) => Some(constraint),
            _ => None,
        })
    }

    fn along_path(&self) -> Option<&AlongPath> {
        self.iter().find_map(|tag| match tag {
            Tag::AlongPath(path) => Some(path),
            _ => None,
        })
    }

    fn tag_index(&self, kind: TagKind) -> Option<usize> {
        self.iter().position(|tag| tag.kind() == kind)
    }

    fn material(&self) -> Option<MaterialId> {
        self.material_tags().filter_map(|tag| tag.material).last()
    }

    fn material_in(&self, exists: impl Fn(MaterialId) -> bool) -> Option<MaterialId> {
        self.iter().rev().find_map(|tag| match tag {
            Tag::Material(tag) => tag.material.filter(|&m| exists(m)),
            Tag::Phong { .. }
            | Tag::Protection { .. }
            | Tag::Target(_)
            | Tag::Ik(_)
            | Tag::Constraint(_)
            | Tag::AlongPath(_)
            | Tag::Dynamics(_)
            | Tag::VertexColour(_)
            | Tag::VertexMap(_)
            | Tag::Sculpt(_)
            | Tag::Weights(_)
            | Tag::CloneSelection(_) => None,
        })
    }

    fn vertex_colour(&self, name: &str) -> Option<&VertexColour> {
        self.iter().find_map(|tag| match tag {
            Tag::VertexColour(c) if !name.is_empty() && c.name == name => Some(c),
            _ => None,
        })
    }

    fn vertex_map(&self, name: &str) -> Option<&VertexMap> {
        self.iter().find_map(|tag| match tag {
            Tag::VertexMap(map) if map.name == name => Some(map),
            _ => None,
        })
    }

    fn clone_selection(&self, name: &str) -> Option<&CloneSelection> {
        self.iter().find_map(|tag| match tag {
            Tag::CloneSelection(selection) if selection.name == name => Some(selection),
            _ => None,
        })
    }

    fn material_tags(&self) -> impl Iterator<Item = &MaterialTag> {
        self.iter().filter_map(|tag| match tag {
            Tag::Material(tag) => Some(tag),
            Tag::Phong { .. }
            | Tag::Protection { .. }
            | Tag::Target(_)
            | Tag::Ik(_)
            | Tag::Constraint(_)
            | Tag::AlongPath(_)
            | Tag::Dynamics(_)
            | Tag::VertexColour(_)
            | Tag::VertexMap(_)
            | Tag::Sculpt(_)
            | Tag::Weights(_)
            | Tag::CloneSelection(_) => None,
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn defaults_and_readers() {
        let none: &[Tag] = &[];
        assert_eq!(none.smoothing_angle(), DEFAULT_PHONG_ANGLE);
        assert_eq!(none.protection(), Protection::default());
        assert_eq!(none.target(), None);

        let tags = [
            Tag::Phong {
                angle_limit: false,
                angle: 0.3,
                weighted: false,
            },
            TagKind::Protection.default_tag(),
            TagKind::Target.default_tag(),
        ];
        assert_eq!(tags.smoothing_angle(), std::f32::consts::PI, "no limit = 180°");
        assert!(tags.protection().position && tags.protection().rotation);
        assert_eq!(tags.target(), Some(&Target::default()));
        assert_eq!(tags.tag_index(TagKind::Target), Some(2));
        assert_eq!(TagKind::ALL.map(|k| k.default_tag().kind()), TagKind::ALL);
        assert_eq!(tags.material(), None);
        let mut materials = crate::Materials::default();
        let m = materials.insert(crate::Material::new("Mat"));
        let n = materials.insert(crate::Material::new("Label"));
        let with = [Tag::Material(MaterialTag::new(Some(m)))];
        assert_eq!(with.material(), Some(m));
        assert_eq!(TagKind::Material.default_tag(), Tag::Material(MaterialTag::new(None)));
        // Several Material tags: the last that links one is what the object shows.
        let layered = [
            Tag::Material(MaterialTag::new(Some(m))),
            Tag::Material(MaterialTag::new(Some(n))),
            Tag::Material(MaterialTag::new(None)),
        ];
        assert_eq!(layered.material(), Some(n));
        assert_eq!(layered.material_tags().count(), 3);
        assert_eq!(
            layered.material_in(|id| id != n),
            Some(m),
            "a missing material is passed over"
        );
    }

    #[test]
    fn a_material_tag_maps_coordinates_and_places_its_shape() {
        let mut tag = MaterialTag::new(None);
        assert_eq!(tag.uv_transform(), Affine2::IDENTITY);
        assert_eq!(tag.to_unit(Some((Vec3::ZERO, Vec3::ONE))), None, "UV has no shape");
        tag.tiling = [2.0, 3.0];
        tag.offset = [0.25, 0.0];
        let t = tag.uv_transform();
        assert!(
            t.transform_point2(Vec2::new(1.0, 1.0))
                .abs_diff_eq(Vec2::new(2.25, 3.0), 1e-6)
        );
        tag.tiling = [1.0; 2];
        tag.offset = [0.0; 2];
        tag.rotation = std::f32::consts::FRAC_PI_2;
        // A quarter turn keeps the centre and turns the picture.
        let t = tag.uv_transform();
        assert!(t.transform_point2(Vec2::splat(0.5)).abs_diff_eq(Vec2::splat(0.5), 1e-6));
        assert!(
            t.transform_point2(Vec2::new(1.0, 0.5))
                .abs_diff_eq(Vec2::new(0.5, 0.0), 1e-6)
        );

        tag.projection = Projection::Box;
        let fitted = tag
            .to_unit(Some((Vec3::new(-2.0, 0.0, 0.0), Vec3::new(2.0, 2.0, 4.0))))
            .unwrap();
        assert!(
            fitted
                .transform_point3(Vec3::new(2.0, 2.0, 4.0))
                .abs_diff_eq(Vec3::ONE, 1e-6)
        );
        assert_eq!(tag.to_unit(None), None, "fitted to nothing");
        tag.placement = Some(Placement {
            position: Vec3::new(0.0, 10.0, 0.0),
            rotation: Vec3::ZERO,
            size: Vec3::splat(4.0),
        });
        let placed = tag.to_unit(None).unwrap();
        assert!(
            placed
                .transform_point3(Vec3::new(2.0, 12.0, -2.0))
                .abs_diff_eq(Vec3::new(1.0, 1.0, -1.0), 1e-6)
        );
        let box_ = Placement::fitted(Vec3::ZERO, Vec3::new(2.0, 4.0, 6.0));
        assert_eq!(box_.position, Vec3::new(1.0, 2.0, 3.0));
        tag.tiling = [0.0, 2.0];
        assert_eq!(tag.validated().tiling, [1.0, 2.0]);
        assert_eq!(tag.numbers().len(), 14);
    }
}
