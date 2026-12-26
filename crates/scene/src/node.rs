use std::f32::consts::{FRAC_PI_2, PI};

use glam::Vec3;
use grid4d_geom::spline::{ArcType, Interpolation, SplinePrimitive, SplineShape, Text};

use crate::{Aabb, Components, LightDetails, LightShadow, LightType, MeshHandle, SplineHandle, Transform};

slotmap::new_key_type! {
    /// Stable, generational handle to a node in a [`Scene`](crate::Scene).
    ///
    /// Handles stay valid across edits and never alias a different node after the
    /// original was removed — store these, never references or raw indices.
    pub struct NodeId;
}

/// Radius (cm) of the viewport marker used to display light objects.
pub const LIGHT_MARKER_RADIUS: f32 = 12.0;
/// Edge length (cm) of the viewport marker used to display camera objects.
pub const CAMERA_MARKER_SIZE: f32 = 40.0;

/// What a node *is*, together with its type-specific parameters.
///
/// Primitive parameters mirror Cinema 4D's "Object" tab: sizes in cm, the axis
/// along +Y, and segment counts that decide how finely the shape is tessellated
/// (geometry comes from `grid4d_geom::primitives`). "Make Editable" turns a
/// primitive into a [`Polygon`](ObjectKind::Polygon) object with its own mesh.
#[derive(Clone, Debug, PartialEq)]
pub enum ObjectKind {
    /// Empty transform used to group other objects.
    Null,
    /// Where a figure bends (step 22.2): an empty transform like a Null, with
    /// a bone drawn to each joint below it.
    Joint(crate::Joint),
    /// Box; `segments` subdivide X, Y and Z.
    Cube { size: Vec3, segments: [u32; 3] },
    /// UV sphere; `segments` around the axis, half as many from pole to pole.
    Sphere { radius: f32, segments: u32 },
    Cylinder {
        radius: f32,
        height: f32,
        rotation_segments: u32,
        height_segments: u32,
    },
    Plane {
        width: f32,
        depth: f32,
        width_segments: u32,
        depth_segments: u32,
    },
    /// Frustum; a zero radius ends in a point.
    Cone {
        bottom_radius: f32,
        top_radius: f32,
        height: f32,
        rotation_segments: u32,
        height_segments: u32,
    },
    /// `ring_radius` to the centre of the tube, `pipe_radius` of the tube.
    Torus {
        ring_radius: f32,
        pipe_radius: f32,
        ring_segments: u32,
        pipe_segments: u32,
    },
    /// Flat ring on the XZ plane; a zero `inner_radius` makes a solid disc.
    Disc {
        inner_radius: f32,
        outer_radius: f32,
        rotation_segments: u32,
        disc_segments: u32,
    },
    /// Cylinder with hemispherical ends; `height` is the total height.
    Capsule {
        radius: f32,
        height: f32,
        rotation_segments: u32,
        height_segments: u32,
        cap_segments: u32,
    },
    Camera {
        fov_y_deg: f32,
        /// Depth of field and the shutter.
        lens: crate::Lens,
    },
    /// `color` is linear RGB; `intensity` is a multiplier (1.0 = 100 %).
    Light {
        color: [f32; 3],
        intensity: f32,
        light_type: LightType,
        /// Cone (spots) and falloff.
        details: LightDetails,
        shadow: LightShadow,
        /// Which objects it lights.
        linking: crate::Linking,
        /// Its light group (empty: none): its light also goes into that
        /// group's pass.
        group: String,
    },
    /// A daylight sky with a sun around the scene
    /// (`docs/reference/render-environment.md`).
    Sky(crate::Sky),
    /// A picture around the scene.
    Environment(crate::Environment),
    /// An editable mesh (C4D's "Polygon Object"), in object space, with its
    /// selected and hidden components (they live in the object, like C4D's, so
    /// they are undoable and saved).
    Polygon { mesh: MeshHandle, components: Components },
    /// Subdivision Surface generator: shows its first child (the cage) smoothed
    /// with Catmull-Clark and hides the cage's own surface.
    SubdivisionSurface {
        /// Levels shown in the viewport (0–6).
        viewport_levels: u32,
        /// Levels for the final renderer (0–6; used from Phase 8).
        render_levels: u32,
        /// Bilinear splits before smoothing (0–6): keeps the result closer to the cage.
        linear_pre: u32,
        boundary: grid4d_geom::subdivision::Boundary,
    },
    /// Extrude generator: pushes its first child spline (with `hierarchical`,
    /// every spline below the first child, each on its own) along a movement
    /// into a solid with caps.
    Extrude {
        extrusion: grid4d_geom::surface::Extrusion,
        hierarchical: bool,
    },
    /// Lathe generator: turns its first child spline around its Y axis.
    Lathe(grid4d_geom::surface::Lathe),
    /// Sweep generator: moves its first child spline (the profile) along its
    /// second (the path).
    Sweep(grid4d_geom::surface::Sweep),
    /// Loft generator: stretches a skin over its child splines, in order.
    Loft(grid4d_geom::surface::Loft),
    /// Boolean generator: its first two children (each with its own
    /// children) combined as solids (`docs/reference/generator-boolean.md`).
    Boolean(crate::Boolean),
    /// Symmetry generator: its children and their mirror image across one of
    /// its planes, welded at the plane.
    Symmetry(grid4d_geom::symmetry::Symmetry),
    /// Shows another object (and its subtree) again at its own placement,
    /// without a copy (`docs/reference/generator-symmetry-instance-join.md`).
    Instance {
        /// The object shown; none or a deleted one shows nothing.
        reference: Option<NodeId>,
    },
    /// Join generator: its children merged into one mesh.
    Join(crate::Join),
    /// Spline Boolean generator: its child splines combined as flat shapes
    /// into a curve (`docs/reference/generator-spline-boolean.md`).
    SplineBoolean(grid4d_geom::spline_boolean::SplineBoolean),
    /// Reduce generator: its children with fewer triangles
    /// (`docs/reference/generator-reduce.md`).
    Reduce(crate::Reduce),
    /// Repeats its children along a line, a circle or a grid
    /// (`docs/reference/mograph-cloner.md`). The clones are instances made by
    /// evaluation, not nodes.
    Cloner {
        cloner: grid4d_geom::cloner::Cloner,
        /// Object mode: the object whose points or polygons carry the clones
        /// (a dangling id gives none).
        object: Option<NodeId>,
        /// The effectors that change the clones, applied in order (dangling
        /// ids do nothing).
        effectors: Vec<NodeId>,
    },
    /// A Cloner's layout and effectors without geometry: placements other
    /// objects use (step 18.6, `docs/reference/mograph-matrix-text.md`);
    /// `object` as a Cloner's, `show` / `size` how the viewport draws them.
    Matrix {
        cloner: grid4d_geom::cloner::Cloner,
        object: Option<NodeId>,
        effectors: Vec<NodeId>,
        show: crate::MatrixShow,
        size: f32,
    },
    /// Extruded text whose letters, words or lines are clones that effectors
    /// move one by one (step 18.6).
    TextClones {
        clones: crate::TextClones,
        effectors: Vec<NodeId>,
    },
    /// Curves along the paths traced objects or clones took, or through
    /// them (step 18.8, `docs/reference/mograph-trails.md`).
    Trails(crate::Trails),
    /// Its children split into pieces that are clones (step 18.7,
    /// `docs/reference/mograph-fracture.md`): `source` gives cells' centres
    /// (Object's Points), `inner` the material of the faces cells make.
    Fracture {
        fracture: crate::Fracture,
        source: Option<NodeId>,
        inner: Option<crate::MaterialId>,
        effectors: Vec<NodeId>,
    },
    /// Moves, turns, scales and colours a Cloner's clones by fixed amounts
    /// (`docs/reference/mograph-effectors.md`), as much as its field list
    /// says where each clone is (`docs/reference/field-basics.md`).
    PlainEffector {
        effector: grid4d_geom::effector::Effector,
        fields: crate::FieldList,
    },
    /// As the Plain effector, by a random part of its amounts per clone.
    RandomEffector {
        effector: grid4d_geom::effector::Effector,
        fields: crate::FieldList,
    },
    /// One of the effectors of step 18.5
    /// (`docs/reference/mograph-effectors-2.md`): the shared settings and
    /// field list, and what it is (`effect`, with its own settings).
    Effector {
        effector: grid4d_geom::effector::Effector,
        fields: crate::FieldList,
        effect: crate::EffectorType,
    },
    /// A field object: a value from 0 to 1 at every point, for the field
    /// lists that name it (`docs/reference/field-basics.md`,
    /// `field-sources.md`); a Picture field reads `texture`.
    Field {
        field: grid4d_geom::field::Field,
        /// A Picture field's texture (none, or another kind: unused).
        texture: Option<crate::TextureId>,
    },
    /// Bend deformer: bends its parent and everything below the parent.
    Bend(grid4d_geom::deform::Bend),
    /// Twist deformer: turns its parent's subtree about Y along the box.
    Twist(grid4d_geom::deform::Twist),
    /// Taper deformer: narrows its parent's subtree towards the box's top.
    Taper(grid4d_geom::deform::Taper),
    /// Bulge deformer: swells its parent's subtree in the box's middle.
    Bulge(grid4d_geom::deform::Bulge),
    /// FFD deformer: its lattice's moved points reshape its parent's subtree.
    /// The lattice is kept as a linear spline's points (with its selected and
    /// hidden points), so Points mode edits it as it edits a spline.
    Ffd {
        ffd: grid4d_geom::deform::Ffd,
        lattice: SplineHandle,
        components: Components,
    },
    /// Wrap deformer: lays a flat region round a cylinder or a sphere
    /// (`docs/reference/deformer-2.md`).
    Wrap(grid4d_geom::deformers::Wrap),
    /// Follow Spline deformer: lays its parent's subtree along a path.
    FollowSpline {
        follow: grid4d_geom::deformers::FollowSpline,
        /// The path (a dangling id or a non-curve does nothing).
        spline: Option<NodeId>,
    },
    /// Displace deformer: moves points by noise or a picture's brightness.
    Displace {
        displace: grid4d_geom::deformers::Displace,
        /// The picture of a Texture source (none: nothing moves).
        texture: Option<crate::TextureId>,
    },
    /// Project to Surface deformer: pulls points onto another object.
    ProjectToSurface {
        project: grid4d_geom::deformers::ProjectToSurface,
        /// The surface (a dangling id or an object without a mesh does nothing).
        target: Option<NodeId>,
    },
    /// Smooth deformer: evens out its parent's subtree's points.
    Smooth(grid4d_geom::deformers::Smooth),
    /// Explode deformer: flings its parent's subtree's polygons apart.
    Explode(grid4d_geom::deformers::Explode),
    /// Point Offsets deformer: edits made on its parent's deformed shape,
    /// kept as an offset per point (`docs/reference/deformer-point-offsets.md`).
    PointOffsets(crate::PointOffsets),
    /// Skin deformer: its parent's subtree's meshes with a Weights tag follow
    /// their joints (`docs/reference/deformer-skin.md`).
    Skin(crate::Skin),
    /// A parametric spline (Circle, Rectangle, Arc, n-Side, Star, Helix,
    /// Flower): a curve, drawn as lines, not rendered.
    SplinePrimitive(SplinePrimitive),
    /// A Text spline: its letters' outlines (from a font, in `grid4d-text`).
    Text(Text),
    /// An editable spline (Make Editable on a spline primitive): its own control
    /// points and tangents, how it is cut into pieces, and its selected and
    /// hidden points (the `points` sets of `components`).
    Spline {
        spline: SplineHandle,
        interpolation: Interpolation,
        components: Components,
    },
    /// An object a plugin makes: its type id and parameter values (what they
    /// build is the plugin's; see `docs/reference/extend-plugins.md`).
    Plugin(crate::PluginObject),
}

/// Field-less discriminant of [`ObjectKind`] — for icons, menus and dispatch tables.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum ObjectKindTag {
    Null,
    Joint,
    Cube,
    Sphere,
    Cylinder,
    Plane,
    Cone,
    Torus,
    Disc,
    Capsule,
    Camera,
    Light,
    Sky,
    Environment,
    Polygon,
    SubdivisionSurface,
    Extrude,
    Lathe,
    Sweep,
    Loft,
    Boolean,
    Symmetry,
    Instance,
    Join,
    SplineBoolean,
    Reduce,
    Cloner,
    Matrix,
    TextClones,
    Fracture,
    Trails,
    PlainEffector,
    RandomEffector,
    PictureEffector,
    FormulaEffector,
    StepEffector,
    TimeEffector,
    LookAtEffector,
    SpacingEffector,
    VolumeEffector,
    AlongSplineEffector,
    CopyFromEffector,
    DelayEffector,
    LinearField,
    SphereField,
    BoxField,
    CylinderField,
    ConeField,
    TorusField,
    RadialField,
    RandomField,
    NoiseField,
    FormulaField,
    PictureField,
    Bend,
    Twist,
    Taper,
    Bulge,
    Ffd,
    Wrap,
    FollowSpline,
    Displace,
    ProjectToSurface,
    Smooth,
    Explode,
    PointOffsets,
    Skin,
    Circle,
    Rectangle,
    Arc,
    NSide,
    Star,
    Helix,
    Flower,
    Text,
    Spline,
    /// Any plugin's object (not in [`ObjectKindTag::ALL`]: plugins are created
    /// by their type id).
    Plugin,
}

impl ObjectKindTag {
    pub const ALL: [Self; 76] = [
        Self::Null,
        Self::Joint,
        Self::Cube,
        Self::Sphere,
        Self::Cylinder,
        Self::Plane,
        Self::Cone,
        Self::Torus,
        Self::Disc,
        Self::Capsule,
        Self::Camera,
        Self::Light,
        Self::Sky,
        Self::Environment,
        Self::Polygon,
        Self::SubdivisionSurface,
        Self::Extrude,
        Self::Lathe,
        Self::Sweep,
        Self::Loft,
        Self::Boolean,
        Self::Symmetry,
        Self::Instance,
        Self::Join,
        Self::SplineBoolean,
        Self::Reduce,
        Self::Cloner,
        Self::Matrix,
        Self::TextClones,
        Self::Fracture,
        Self::Trails,
        Self::PlainEffector,
        Self::RandomEffector,
        Self::PictureEffector,
        Self::FormulaEffector,
        Self::StepEffector,
        Self::TimeEffector,
        Self::LookAtEffector,
        Self::SpacingEffector,
        Self::VolumeEffector,
        Self::AlongSplineEffector,
        Self::CopyFromEffector,
        Self::DelayEffector,
        Self::LinearField,
        Self::SphereField,
        Self::BoxField,
        Self::CylinderField,
        Self::ConeField,
        Self::TorusField,
        Self::RadialField,
        Self::RandomField,
        Self::NoiseField,
        Self::FormulaField,
        Self::PictureField,
        Self::Bend,
        Self::Twist,
        Self::Taper,
        Self::Bulge,
        Self::Ffd,
        Self::Wrap,
        Self::FollowSpline,
        Self::Displace,
        Self::ProjectToSurface,
        Self::Smooth,
        Self::Explode,
        Self::PointOffsets,
        Self::Skin,
        Self::Circle,
        Self::Rectangle,
        Self::Arc,
        Self::NSide,
        Self::Star,
        Self::Helix,
        Self::Flower,
        Self::Text,
        Self::Spline,
    ];

    /// Spline primitives (the "Create ▸ Spline" family).
    pub const SPLINES: [Self; 8] = [
        Self::Circle,
        Self::Rectangle,
        Self::Arc,
        Self::NSide,
        Self::Star,
        Self::Helix,
        Self::Flower,
        Self::Text,
    ];

    /// Generators: objects that build their geometry from their children (the
    /// Cloner repeats them).
    pub const GENERATORS: [Self; 16] = [
        Self::SubdivisionSurface,
        Self::Extrude,
        Self::Lathe,
        Self::Sweep,
        Self::Loft,
        Self::Boolean,
        Self::Symmetry,
        Self::Join,
        Self::SplineBoolean,
        Self::Reduce,
        Self::Instance,
        Self::Cloner,
        Self::Matrix,
        Self::TextClones,
        Self::Fracture,
        Self::Trails,
    ];

    /// Effectors: objects that change a Cloner's clones (the "Create ▸ Effector"
    /// family).
    pub const EFFECTORS: [Self; 12] = [
        Self::PlainEffector,
        Self::RandomEffector,
        Self::PictureEffector,
        Self::FormulaEffector,
        Self::StepEffector,
        Self::TimeEffector,
        Self::LookAtEffector,
        Self::SpacingEffector,
        Self::VolumeEffector,
        Self::AlongSplineEffector,
        Self::CopyFromEffector,
        Self::DelayEffector,
    ];

    /// Field objects (the "Create ▸ Field" family): shapes, then sources.
    pub const FIELDS: [Self; 11] = [
        Self::LinearField,
        Self::SphereField,
        Self::BoxField,
        Self::CylinderField,
        Self::ConeField,
        Self::TorusField,
        Self::RadialField,
        Self::RandomField,
        Self::NoiseField,
        Self::FormulaField,
        Self::PictureField,
    ];

    /// Deformers: objects that reshape their parent and its subtree.
    pub const DEFORMERS: [Self; 13] = [
        Self::Bend,
        Self::Twist,
        Self::Taper,
        Self::Bulge,
        Self::Ffd,
        Self::Wrap,
        Self::FollowSpline,
        Self::Displace,
        Self::ProjectToSurface,
        Self::Smooth,
        Self::Explode,
        Self::PointOffsets,
        Self::Skin,
    ];

    /// Geometric primitives (the "Create ▸ Object" family).
    pub const PRIMITIVES: [Self; 8] = [
        Self::Cube,
        Self::Sphere,
        Self::Cylinder,
        Self::Plane,
        Self::Cone,
        Self::Torus,
        Self::Disc,
        Self::Capsule,
    ];

    #[must_use]
    pub const fn label(self) -> &'static str {
        match self {
            Self::Null => "Null",
            Self::Joint => "Joint",
            Self::Cube => "Cube",
            Self::Sphere => "Sphere",
            Self::Cylinder => "Cylinder",
            Self::Plane => "Plane",
            Self::Cone => "Cone",
            Self::Torus => "Torus",
            Self::Disc => "Disc",
            Self::Capsule => "Capsule",
            Self::Camera => "Camera",
            Self::Light => "Light",
            Self::Sky => "Sky",
            Self::Environment => "Environment",
            Self::Polygon => "Polygon",
            Self::SubdivisionSurface => "Subdivision Surface",
            Self::Extrude => "Extrude",
            Self::Lathe => "Lathe",
            Self::Sweep => "Sweep",
            Self::Loft => "Loft",
            Self::Boolean => "Boolean",
            Self::Symmetry => "Symmetry",
            Self::Instance => "Instance",
            Self::Join => "Join",
            Self::SplineBoolean => "Spline Boolean",
            Self::Reduce => "Reduce",
            Self::Cloner => "Cloner",
            Self::Matrix => "Matrix",
            Self::TextClones => "Text Clones",
            Self::Fracture => "Fracture",
            Self::Trails => "Trails",
            Self::DelayEffector => "Delay",
            Self::PlainEffector => "Plain",
            Self::RandomEffector => "Random",
            Self::PictureEffector => "Picture",
            Self::FormulaEffector => "Formula",
            Self::StepEffector => "Step",
            Self::TimeEffector => "Time",
            Self::LookAtEffector => "Look At",
            Self::SpacingEffector => "Spacing",
            Self::VolumeEffector => "Volume",
            Self::AlongSplineEffector => "Along Spline",
            Self::CopyFromEffector => "Copy From",
            Self::LinearField => "Linear Field",
            Self::SphereField => "Sphere Field",
            Self::BoxField => "Box Field",
            Self::CylinderField => "Cylinder Field",
            Self::ConeField => "Cone Field",
            Self::TorusField => "Torus Field",
            Self::RadialField => "Radial Field",
            Self::RandomField => "Random Field",
            Self::NoiseField => "Noise Field",
            Self::FormulaField => "Formula Field",
            Self::PictureField => "Picture Field",
            Self::Bend => "Bend",
            Self::Twist => "Twist",
            Self::Taper => "Taper",
            Self::Bulge => "Bulge",
            Self::Ffd => "FFD",
            Self::Wrap => "Wrap",
            Self::FollowSpline => "Follow Spline",
            Self::Displace => "Displace",
            Self::ProjectToSurface => "Project to Surface",
            Self::Smooth => "Smooth",
            Self::Explode => "Explode",
            Self::PointOffsets => "Point Offsets",
            Self::Skin => "Skin",
            Self::Circle => "Circle",
            Self::Rectangle => "Rectangle",
            Self::Arc => "Arc",
            Self::NSide => "n-Side",
            Self::Star => "Star",
            Self::Helix => "Helix",
            Self::Flower => "Flower",
            Self::Text => "Text",
            Self::Spline => "Spline",
            Self::Plugin => "Plugin",
        }
    }

    /// Default parameters, matching Cinema 4D's defaults where they exist.
    #[must_use]
    pub fn default_kind(self) -> ObjectKind {
        match self {
            Self::Null => ObjectKind::Null,
            Self::Joint => ObjectKind::Joint(crate::Joint::default()),
            Self::Cube => ObjectKind::Cube {
                size: Vec3::splat(200.0),
                segments: [1, 1, 1],
            },
            Self::Sphere => ObjectKind::Sphere {
                radius: 100.0,
                segments: 24,
            },
            Self::Cylinder => ObjectKind::Cylinder {
                radius: 50.0,
                height: 200.0,
                rotation_segments: 36,
                height_segments: 4,
            },
            Self::Plane => ObjectKind::Plane {
                width: 400.0,
                depth: 400.0,
                width_segments: 20,
                depth_segments: 20,
            },
            Self::Cone => ObjectKind::Cone {
                bottom_radius: 100.0,
                top_radius: 0.0,
                height: 200.0,
                rotation_segments: 36,
                height_segments: 8,
            },
            Self::Torus => ObjectKind::Torus {
                ring_radius: 200.0,
                pipe_radius: 50.0,
                ring_segments: 36,
                pipe_segments: 18,
            },
            Self::Disc => ObjectKind::Disc {
                inner_radius: 0.0,
                outer_radius: 100.0,
                rotation_segments: 36,
                disc_segments: 2,
            },
            Self::Capsule => ObjectKind::Capsule {
                radius: 50.0,
                height: 200.0,
                rotation_segments: 36,
                height_segments: 4,
                cap_segments: 8,
            },
            Self::Camera => ObjectKind::Camera {
                fov_y_deg: 40.0,
                lens: crate::Lens::default(),
            },
            Self::Light => ObjectKind::light([1.0, 1.0, 1.0], 1.0),
            // docs/reference/render-environment.md: a clear day, the sun 45° up.
            Self::Sky => ObjectKind::Sky(crate::Sky::default()),
            // No picture yet: a uniform grey.
            Self::Environment => ObjectKind::Environment(crate::Environment::default()),
            // Empty, like C4D's Create ▸ Polygon Object.
            Self::Polygon => ObjectKind::polygon(MeshHandle::new(grid4d_geom::PolyMesh::new())),
            // The manual states no defaults: 2 / 3 levels are the long-standing
            // convention; corners kept (docs/reference/generator-subdivision-surface.md).
            Self::SubdivisionSurface => ObjectKind::SubdivisionSurface {
                viewport_levels: 2,
                render_levels: 3,
                linear_pre: 0,
                boundary: grid4d_geom::subdivision::Boundary::EdgeAndCorner,
            },
            // docs/reference/generator-extrude.md: Auto, 20 cm, both caps.
            Self::Extrude => ObjectKind::Extrude {
                extrusion: grid4d_geom::surface::Extrusion::default(),
                hierarchical: false,
            },
            // docs/reference/generator-lathe.md: a full turn in 24 steps.
            Self::Lathe => ObjectKind::Lathe(grid4d_geom::surface::Lathe::default()),
            // docs/reference/generator-sweep.md: the whole path, banking on.
            Self::Sweep => ObjectKind::Sweep(grid4d_geom::surface::Sweep::default()),
            // docs/reference/generator-loft.md: 30 × 10, through the sections.
            Self::Loft => ObjectKind::Loft(grid4d_geom::surface::Loft::default()),
            // docs/reference/generator-boolean.md: Subtract, merged, welded.
            Self::Boolean => ObjectKind::Boolean(crate::Boolean::default()),
            // Left and right, welded and held within 0.01 cm.
            Self::Symmetry => ObjectKind::Symmetry(grid4d_geom::symmetry::Symmetry::default()),
            Self::Instance => ObjectKind::Instance { reference: None },
            // Welded within 0.1 cm.
            Self::Join => ObjectKind::Join(crate::Join::default()),
            // docs/reference/generator-spline-boolean.md: Union in XY.
            Self::SplineBoolean => ObjectKind::SplineBoolean(grid4d_geom::spline_boolean::SplineBoolean::default()),
            // docs/reference/generator-reduce.md: half the triangles.
            Self::Reduce => ObjectKind::Reduce(crate::Reduce::default()),
            // docs/reference/mograph-cloner.md: three clones in a row, 250 cm apart.
            Self::Cloner => ObjectKind::cloner(grid4d_geom::cloner::Cloner::default()),
            // docs/reference/mograph-matrix-text.md: our defaults.
            Self::Matrix => ObjectKind::Matrix {
                cloner: grid4d_geom::cloner::Cloner::default(),
                object: None,
                effectors: Vec::new(),
                show: crate::MatrixShow::Axes,
                size: 10.0,
            },
            Self::TextClones => ObjectKind::TextClones {
                clones: crate::TextClones::default(),
                effectors: Vec::new(),
            },
            // docs/reference/mograph-fracture.md: our defaults.
            Self::Fracture => ObjectKind::Fracture {
                fracture: crate::Fracture::default(),
                source: None,
                inner: None,
                effectors: Vec::new(),
            },
            // docs/reference/mograph-effectors.md: the clones lifted 100 cm / moved up to 50 cm.
            // Working everywhere: an empty field list.
            Self::PlainEffector => ObjectKind::PlainEffector {
                effector: grid4d_geom::effector::Effector::plain(),
                fields: crate::FieldList::default(),
            },
            Self::RandomEffector => ObjectKind::RandomEffector {
                effector: grid4d_geom::effector::Effector::random(),
                fields: crate::FieldList::default(),
            },
            // docs/reference/mograph-effectors-2.md: our defaults.
            Self::PictureEffector => ObjectKind::new_effector(crate::EffectorType::Picture {
                picture: grid4d_geom::effector::PictureEffector::default(),
                texture: None,
            }),
            Self::FormulaEffector => ObjectKind::new_effector(crate::EffectorType::Formula(
                grid4d_geom::field::FormulaField::new(crate::FORMULA_EFFECTOR),
            )),
            Self::StepEffector => {
                ObjectKind::new_effector(crate::EffectorType::Step(grid4d_geom::effector::StepEffector {
                    curve: grid4d_geom::field::Interpolation::Linear,
                    reverse: false,
                }))
            }
            Self::TimeEffector => ObjectKind::new_effector(crate::EffectorType::Time),
            Self::LookAtEffector => ObjectKind::new_effector(crate::EffectorType::LookAt {
                look: grid4d_geom::effector::LookAt::default(),
                target: None,
            }),
            Self::SpacingEffector => {
                ObjectKind::new_effector(crate::EffectorType::Spacing(grid4d_geom::effector::Spacing::default()))
            }
            Self::VolumeEffector => ObjectKind::new_effector(crate::EffectorType::Volume {
                volume: grid4d_geom::effector::Volume::default(),
                object: None,
            }),
            Self::AlongSplineEffector => ObjectKind::new_effector(crate::EffectorType::AlongSpline {
                along: grid4d_geom::effector::AlongSplineEffector::default(),
                spline: None,
            }),
            Self::CopyFromEffector => ObjectKind::new_effector(crate::EffectorType::CopyFrom {
                copy: grid4d_geom::effector::CopyFrom::default(),
                source: None,
            }),
            Self::DelayEffector => {
                ObjectKind::new_effector(crate::EffectorType::Delay(grid4d_geom::follow::Follow::default()))
            }
            Self::Trails => ObjectKind::Trails(crate::Trails::default()),
            // docs/reference/field-basics.md: 200 cm shapes fading from the
            // centre; field-sources.md for the sources.
            Self::LinearField
            | Self::SphereField
            | Self::BoxField
            | Self::CylinderField
            | Self::ConeField
            | Self::TorusField
            | Self::RadialField
            | Self::RandomField
            | Self::NoiseField
            | Self::FormulaField
            | Self::PictureField => ObjectKind::field(field_of(self)),
            // docs/reference/deformer-bend.md: a 250 cm box, no strength yet.
            Self::Bend => ObjectKind::Bend(grid4d_geom::deform::Bend::default()),
            // docs/reference/deformer-twist-taper-bulge.md: a 250 cm box, no effect yet.
            Self::Twist => ObjectKind::Twist(grid4d_geom::deform::Twist::default()),
            Self::Taper => ObjectKind::Taper(grid4d_geom::deform::Taper::default()),
            Self::Bulge => ObjectKind::Bulge(grid4d_geom::deform::Bulge::default()),
            // docs/reference/deformer-ffd.md: a 3 × 3 × 3 lattice, unmoved.
            Self::Ffd => ObjectKind::ffd(grid4d_geom::deform::Ffd::default()),
            // docs/reference/deformer-2.md: the tables' defaults.
            Self::Wrap => ObjectKind::Wrap(grid4d_geom::deformers::Wrap::default()),
            Self::FollowSpline => ObjectKind::FollowSpline {
                follow: grid4d_geom::deformers::FollowSpline::default(),
                spline: None,
            },
            Self::Displace => ObjectKind::Displace {
                displace: grid4d_geom::deformers::Displace::default(),
                texture: None,
            },
            Self::ProjectToSurface => ObjectKind::ProjectToSurface {
                project: grid4d_geom::deformers::ProjectToSurface::default(),
                target: None,
            },
            Self::Smooth => ObjectKind::Smooth(grid4d_geom::deformers::Smooth::default()),
            Self::Explode => ObjectKind::Explode(grid4d_geom::deformers::Explode::default()),
            // Nothing moved yet.
            Self::PointOffsets => ObjectKind::PointOffsets(crate::PointOffsets::default()),
            Self::Skin => ObjectKind::Skin(crate::Skin::default()),
            // The manual states no defaults: these are ours (docs/reference/object-spline.md).
            Self::Circle => spline(SplineShape::Circle {
                radius: 200.0,
                ellipse: None,
                ring: None,
            }),
            Self::Rectangle => spline(SplineShape::Rectangle {
                width: 400.0,
                height: 400.0,
                rounding: None,
            }),
            Self::Arc => spline(SplineShape::Arc {
                kind: ArcType::Arc,
                radius: 200.0,
                inner_radius: 100.0,
                start: 0.0,
                end: FRAC_PI_2,
            }),
            Self::NSide => spline(SplineShape::NSide {
                radius: 200.0,
                sides: 6,
                rounding: None,
            }),
            Self::Star => spline(SplineShape::Star {
                inner_radius: 100.0,
                outer_radius: 200.0,
                twist: 0.0,
                points: 8,
            }),
            Self::Helix => spline(SplineShape::Helix {
                start_radius: 200.0,
                start_angle: 0.0,
                end_radius: 200.0,
                end_angle: 4.0 * PI,
                radial_bias: 0.5,
                height: 200.0,
                height_bias: 0.5,
                subdivision: 100,
            }),
            Self::Flower => spline(SplineShape::Flower {
                inner_radius: 100.0,
                outer_radius: 200.0,
                petals: 6,
            }),
            // docs/reference/object-text.md: "Text", 200 cm, left aligned.
            Self::Text => ObjectKind::Text(Text::new("Text")),
            // Empty, like a new polygon object.
            Self::Spline => ObjectKind::Spline {
                spline: SplineHandle::empty(),
                interpolation: Interpolation::default(),
                components: Components::default(),
            },
            // No plugin: made with a type id (`grid4d_plugin::Registry`).
            Self::Plugin => ObjectKind::Plugin(crate::PluginObject::default()),
        }
    }

    /// A spline: a primitive (see [`ObjectKindTag::SPLINES`]) or an editable one.
    #[must_use]
    pub const fn is_spline(self) -> bool {
        matches!(
            self,
            Self::Circle
                | Self::Rectangle
                | Self::Arc
                | Self::NSide
                | Self::Star
                | Self::Helix
                | Self::Flower
                | Self::Text
                | Self::Spline
        )
    }
}

/// A curve's bounds, half a centimetre thicker so flat ones can be hit.
fn curve_bounds(polyline: &grid4d_geom::spline::Polyline) -> Option<Aabb> {
    let (min, max) = polyline.bounds()?;
    Some(Aabb {
        min: min - Vec3::splat(0.5),
        max: max + Vec3::splat(0.5),
    })
}

/// A field object's defaults by its tag (any other tag: a sphere).
fn field_of(tag: ObjectKindTag) -> grid4d_geom::field::Field {
    use grid4d_geom::field::{Field, FieldKind, FormulaField, NoiseField, RandomField, Shape};
    let shape = match tag {
        ObjectKindTag::LinearField => Shape::Linear,
        ObjectKindTag::BoxField => Shape::Box,
        ObjectKindTag::CylinderField => Shape::Cylinder,
        ObjectKindTag::ConeField => Shape::Cone,
        ObjectKindTag::TorusField => Shape::Torus,
        ObjectKindTag::RadialField => Shape::Radial,
        ObjectKindTag::RandomField => return Field::new(FieldKind::Random(RandomField::default())),
        ObjectKindTag::NoiseField => return Field::new(FieldKind::Noise(NoiseField::default())),
        ObjectKindTag::FormulaField => return Field::new(FieldKind::Formula(FormulaField::default())),
        ObjectKindTag::PictureField => {
            return Field::new(FieldKind::Picture(grid4d_geom::field::PictureField::default()));
        }
        _ => Shape::Sphere,
    };
    Field::shape(shape)
}

/// A field's tag by what it is.
const fn field_tag(field: &grid4d_geom::field::Field) -> ObjectKindTag {
    use grid4d_geom::field::{FieldKind, Shape};
    match &field.kind {
        FieldKind::Shape(shape) => match shape.shape {
            Shape::Linear => ObjectKindTag::LinearField,
            Shape::Sphere => ObjectKindTag::SphereField,
            Shape::Box => ObjectKindTag::BoxField,
            Shape::Cylinder => ObjectKindTag::CylinderField,
            Shape::Cone => ObjectKindTag::ConeField,
            Shape::Torus => ObjectKindTag::TorusField,
            Shape::Radial => ObjectKindTag::RadialField,
        },
        FieldKind::Random(_) => ObjectKindTag::RandomField,
        FieldKind::Noise(_) => ObjectKindTag::NoiseField,
        FieldKind::Formula(_) => ObjectKindTag::FormulaField,
        FieldKind::Picture(_) => ObjectKindTag::PictureField,
    }
}

/// A spline primitive of `shape` with the default plane and sampling.
fn spline(shape: SplineShape) -> ObjectKind {
    ObjectKind::SplinePrimitive(SplinePrimitive::new(shape))
}

impl ObjectKind {
    /// An Omni light with the default details.
    #[must_use]
    pub fn light(color: [f32; 3], intensity: f32) -> Self {
        Self::Light {
            color,
            intensity,
            light_type: LightType::Omni,
            details: LightDetails::default(),
            shadow: LightShadow::None,
            linking: crate::Linking::default(),
            group: String::new(),
        }
    }

    /// A polygon object with `mesh` and nothing selected or hidden.
    #[must_use]
    pub fn polygon(mesh: MeshHandle) -> Self {
        Self::Polygon {
            mesh,
            components: Components::default(),
        }
    }

    #[must_use]
    pub const fn tag(&self) -> ObjectKindTag {
        match self {
            Self::Null => ObjectKindTag::Null,
            Self::Joint(_) => ObjectKindTag::Joint,
            Self::Cube { .. } => ObjectKindTag::Cube,
            Self::Sphere { .. } => ObjectKindTag::Sphere,
            Self::Cylinder { .. } => ObjectKindTag::Cylinder,
            Self::Plane { .. } => ObjectKindTag::Plane,
            Self::Cone { .. } => ObjectKindTag::Cone,
            Self::Torus { .. } => ObjectKindTag::Torus,
            Self::Disc { .. } => ObjectKindTag::Disc,
            Self::Capsule { .. } => ObjectKindTag::Capsule,
            Self::Camera { .. } => ObjectKindTag::Camera,
            Self::Light { .. } => ObjectKindTag::Light,
            Self::Sky(_) => ObjectKindTag::Sky,
            Self::Environment(_) => ObjectKindTag::Environment,
            Self::Polygon { .. } => ObjectKindTag::Polygon,
            Self::SubdivisionSurface { .. } => ObjectKindTag::SubdivisionSurface,
            Self::Extrude { .. } => ObjectKindTag::Extrude,
            Self::Lathe(_) => ObjectKindTag::Lathe,
            Self::Sweep(_) => ObjectKindTag::Sweep,
            Self::Loft(_) => ObjectKindTag::Loft,
            Self::Boolean(_) => ObjectKindTag::Boolean,
            Self::Symmetry(_) => ObjectKindTag::Symmetry,
            Self::Instance { .. } => ObjectKindTag::Instance,
            Self::Join(_) => ObjectKindTag::Join,
            Self::SplineBoolean(_) => ObjectKindTag::SplineBoolean,
            Self::Reduce(_) => ObjectKindTag::Reduce,
            Self::Cloner { .. } => ObjectKindTag::Cloner,
            Self::Matrix { .. } => ObjectKindTag::Matrix,
            Self::TextClones { .. } => ObjectKindTag::TextClones,
            Self::Fracture { .. } => ObjectKindTag::Fracture,
            Self::Trails(_) => ObjectKindTag::Trails,
            Self::PlainEffector { .. } => ObjectKindTag::PlainEffector,
            Self::RandomEffector { .. } => ObjectKindTag::RandomEffector,
            Self::Effector { effect, .. } => match effect {
                crate::EffectorType::Picture { .. } => ObjectKindTag::PictureEffector,
                crate::EffectorType::Formula(_) => ObjectKindTag::FormulaEffector,
                crate::EffectorType::Step(_) => ObjectKindTag::StepEffector,
                crate::EffectorType::Time => ObjectKindTag::TimeEffector,
                crate::EffectorType::LookAt { .. } => ObjectKindTag::LookAtEffector,
                crate::EffectorType::Spacing(_) => ObjectKindTag::SpacingEffector,
                crate::EffectorType::Volume { .. } => ObjectKindTag::VolumeEffector,
                crate::EffectorType::AlongSpline { .. } => ObjectKindTag::AlongSplineEffector,
                crate::EffectorType::CopyFrom { .. } => ObjectKindTag::CopyFromEffector,
                crate::EffectorType::Delay(_) => ObjectKindTag::DelayEffector,
            },
            Self::Field { field, .. } => field_tag(field),
            Self::Bend(_) => ObjectKindTag::Bend,
            Self::Twist(_) => ObjectKindTag::Twist,
            Self::Taper(_) => ObjectKindTag::Taper,
            Self::Bulge(_) => ObjectKindTag::Bulge,
            Self::Ffd { .. } => ObjectKindTag::Ffd,
            Self::Wrap(_) => ObjectKindTag::Wrap,
            Self::FollowSpline { .. } => ObjectKindTag::FollowSpline,
            Self::Displace { .. } => ObjectKindTag::Displace,
            Self::ProjectToSurface { .. } => ObjectKindTag::ProjectToSurface,
            Self::Smooth(_) => ObjectKindTag::Smooth,
            Self::Explode(_) => ObjectKindTag::Explode,
            Self::PointOffsets(_) => ObjectKindTag::PointOffsets,
            Self::Skin(_) => ObjectKindTag::Skin,
            Self::SplinePrimitive(primitive) => match primitive.shape {
                SplineShape::Circle { .. } => ObjectKindTag::Circle,
                SplineShape::Rectangle { .. } => ObjectKindTag::Rectangle,
                SplineShape::Arc { .. } => ObjectKindTag::Arc,
                SplineShape::NSide { .. } => ObjectKindTag::NSide,
                SplineShape::Star { .. } => ObjectKindTag::Star,
                SplineShape::Helix { .. } => ObjectKindTag::Helix,
                SplineShape::Flower { .. } => ObjectKindTag::Flower,
            },
            Self::Text(_) => ObjectKindTag::Text,
            Self::Spline { .. } => ObjectKindTag::Spline,
            Self::Plugin(_) => ObjectKindTag::Plugin,
        }
    }

    /// A curve rather than a surface (drawn as lines, not rendered).
    #[must_use]
    pub const fn is_spline(&self) -> bool {
        matches!(self, Self::SplinePrimitive(_) | Self::Text(_) | Self::Spline { .. })
    }

    /// How many of its first children a generator takes as inputs (the Sweep:
    /// profile and path; the Loft: all of them); 0 for other objects.
    #[must_use]
    pub const fn generator_inputs(&self) -> usize {
        match self {
            Self::Loft(_)
            | Self::Cloner { .. }
            | Self::Fracture { .. }
            | Self::Symmetry(_)
            | Self::Join(_)
            | Self::SplineBoolean(_)
            | Self::Reduce(_) => usize::MAX,
            Self::Sweep(_) | Self::Boolean(_) => 2,
            Self::SubdivisionSurface { .. } | Self::Extrude { .. } | Self::Lathe(_) => 1,
            // An Instance shows a linked object, not its children; a Matrix's
            // and a Text Clones' children are ordinary objects.
            Self::Null
            | Self::Joint(_)
            | Self::Instance { .. }
            | Self::Matrix { .. }
            | Self::TextClones { .. }
            | Self::Trails(_)
            | Self::Cube { .. }
            | Self::Sphere { .. }
            | Self::Cylinder { .. }
            | Self::Plane { .. }
            | Self::Cone { .. }
            | Self::Torus { .. }
            | Self::Disc { .. }
            | Self::Capsule { .. }
            | Self::Camera { .. }
            | Self::Light { .. }
            | Self::Sky(_)
            | Self::Environment(_)
            | Self::Polygon { .. }
            | Self::SplinePrimitive(_)
            | Self::Text(_)
            | Self::Spline { .. }
            | Self::Bend(_)
            | Self::Twist(_)
            | Self::Taper(_)
            | Self::Bulge(_)
            | Self::Ffd { .. }
            | Self::Wrap(_)
            | Self::FollowSpline { .. }
            | Self::Displace { .. }
            | Self::ProjectToSurface { .. }
            | Self::Smooth(_)
            | Self::Explode(_)
            | Self::PointOffsets(_)
            | Self::Skin(_)
            | Self::PlainEffector { .. }
            | Self::RandomEffector { .. }
            | Self::Effector { .. }
            | Self::Field { .. }
            | Self::Plugin(_) => 0,
        }
    }

    /// Surrounds the scene at infinity: a Sky or an Environment.
    #[must_use]
    pub const fn is_surround(&self) -> bool {
        matches!(self, Self::Sky(_) | Self::Environment(_))
    }

    /// Reshapes its parent and the parent's subtree (see [`ObjectKindTag::DEFORMERS`]).
    #[must_use]
    pub const fn is_deformer(&self) -> bool {
        matches!(
            self,
            Self::Bend(_)
                | Self::Twist(_)
                | Self::Taper(_)
                | Self::Bulge(_)
                | Self::Ffd { .. }
                | Self::Wrap(_)
                | Self::FollowSpline { .. }
                | Self::Displace { .. }
                | Self::ProjectToSurface { .. }
                | Self::Smooth(_)
                | Self::Explode(_)
                | Self::PointOffsets(_)
                | Self::Skin(_)
        )
    }

    /// A Cloner with no object linked (Object mode shows no clones until one is)
    /// and no effectors.
    #[must_use]
    pub const fn cloner(cloner: grid4d_geom::cloner::Cloner) -> Self {
        Self::Cloner {
            cloner,
            object: None,
            effectors: Vec::new(),
        }
    }

    /// The effectors that change its clones: a Cloner's, a Matrix's, a Text
    /// Clones'; `None` for other objects.
    #[must_use]
    pub const fn effector_list(&self) -> Option<&Vec<NodeId>> {
        match self {
            Self::Cloner { effectors, .. }
            | Self::Matrix { effectors, .. }
            | Self::TextClones { effectors, .. }
            | Self::Fracture { effectors, .. } => Some(effectors),
            _ => None,
        }
    }

    /// [`ObjectKind::effector_list`], to change.
    pub const fn effector_list_mut(&mut self) -> Option<&mut Vec<NodeId>> {
        match self {
            Self::Cloner { effectors, .. }
            | Self::Matrix { effectors, .. }
            | Self::TextClones { effectors, .. }
            | Self::Fracture { effectors, .. } => Some(effectors),
            _ => None,
        }
    }

    /// Changes a Cloner's clones (see [`ObjectKindTag::EFFECTORS`]).
    #[must_use]
    pub const fn is_effector(&self) -> bool {
        matches!(
            self,
            Self::PlainEffector { .. } | Self::RandomEffector { .. } | Self::Effector { .. }
        )
    }

    /// An effector's settings; `None` for other objects.
    #[must_use]
    pub const fn effector(&self) -> Option<&grid4d_geom::effector::Effector> {
        match self {
            Self::PlainEffector { effector, .. }
            | Self::RandomEffector { effector, .. }
            | Self::Effector { effector, .. } => Some(effector),
            _ => None,
        }
    }

    /// An effector of step 18.5 with its shared settings and `effect`, the
    /// clones lifted or not as [`EffectorType::default_effector`] says, its
    /// field list empty.
    ///
    /// [`EffectorType::default_effector`]: crate::EffectorType::default_effector
    #[must_use]
    pub fn new_effector(effect: crate::EffectorType) -> Self {
        Self::Effector {
            effector: effect.default_effector(),
            fields: crate::FieldList::default(),
            effect,
        }
    }

    /// A field object (see [`ObjectKindTag::FIELDS`]).
    #[must_use]
    pub const fn is_field(&self) -> bool {
        matches!(self, Self::Field { .. })
    }

    /// A field object of `field`, linking no texture.
    #[must_use]
    pub const fn field(field: grid4d_geom::field::Field) -> Self {
        Self::Field { field, texture: None }
    }

    /// The field list of an object that has one (an effector).
    #[must_use]
    pub const fn fields(&self) -> Option<&crate::FieldList> {
        match self {
            Self::PlainEffector { fields, .. }
            | Self::RandomEffector { fields, .. }
            | Self::Effector { fields, .. } => Some(fields),
            _ => None,
        }
    }

    /// [`ObjectKind::fields`], to change.
    pub const fn fields_mut(&mut self) -> Option<&mut crate::FieldList> {
        match self {
            Self::PlainEffector { fields, .. }
            | Self::RandomEffector { fields, .. }
            | Self::Effector { fields, .. } => Some(fields),
            _ => None,
        }
    }

    /// An FFD with its regular lattice, nothing selected.
    #[must_use]
    pub fn ffd(ffd: grid4d_geom::deform::Ffd) -> Self {
        let lattice =
            grid4d_geom::spline::Spline::new(grid4d_geom::spline::SplineType::Linear, ffd.grid_points(), false);
        Self::Ffd {
            ffd,
            lattice: SplineHandle::new(lattice),
            components: Components::default(),
        }
    }

    /// The points Points mode edits as a spline's: an editable spline's control
    /// points or an FFD's lattice, with their selected and hidden flags.
    #[must_use]
    pub const fn points(&self) -> Option<(&SplineHandle, &Components)> {
        match self {
            Self::Spline { spline, components, .. }
            | Self::Ffd {
                lattice: spline,
                components,
                ..
            } => Some((spline, components)),
            _ => None,
        }
    }

    /// See [`points`](Self::points).
    pub const fn points_mut(&mut self) -> Option<(&mut SplineHandle, &mut Components)> {
        match self {
            Self::Spline { spline, components, .. }
            | Self::Ffd {
                lattice: spline,
                components,
                ..
            } => Some((spline, components)),
            _ => None,
        }
    }

    /// A deformer's box (its Size), for Fit to Parent; `None` for other objects.
    pub const fn deformer_size_mut(&mut self) -> Option<&mut Vec3> {
        match self {
            Self::Bend(d) => Some(&mut d.size),
            Self::Twist(d) => Some(&mut d.size),
            Self::Taper(d) => Some(&mut d.size),
            Self::Bulge(d) => Some(&mut d.size),
            Self::Ffd { ffd, .. } => Some(&mut ffd.size),
            _ => None,
        }
    }

    /// Builds its geometry from its children (see [`ObjectKindTag::GENERATORS`]:
    /// the Cloner's clones are its children repeated).
    #[must_use]
    pub const fn is_generator(&self) -> bool {
        matches!(
            self,
            Self::SubdivisionSurface { .. }
                | Self::Extrude { .. }
                | Self::Lathe(_)
                | Self::Sweep(_)
                | Self::Loft(_)
                | Self::Boolean(_)
                | Self::Symmetry(_)
                | Self::Join(_)
                | Self::SplineBoolean(_)
                | Self::Reduce(_)
                | Self::Cloner { .. }
        )
    }

    #[must_use]
    pub const fn label(&self) -> &'static str {
        self.tag().label()
    }

    /// Object-space bounds used for framing and picking.
    /// `None` for objects without spatial extent (a Null, an empty mesh).
    #[must_use]
    pub fn local_bounds(&self) -> Option<Aabb> {
        let half = match *self {
            // A generator's extent is its result's: evaluation knows it.
            Self::Null
            | Self::Joint(_)
            | Self::SubdivisionSurface { .. }
            | Self::Extrude { .. }
            | Self::Lathe(_)
            | Self::Sweep(_)
            | Self::Loft(_)
            | Self::Boolean(_)
            | Self::Symmetry(_)
            | Self::Instance { .. }
            | Self::Join(_)
            | Self::SplineBoolean(_)
            | Self::Reduce(_)
            | Self::Cloner { .. }
            | Self::Matrix { .. }
            | Self::TextClones { .. }
            | Self::Fracture { .. }
            | Self::Trails(_)
            // A plugin's mesh: evaluation knows its extent.
            | Self::Plugin(_)
            // At infinity: no extent.
            | Self::Sky(_)
            | Self::Environment(_) => {
                return None;
            }
            Self::Cube { size, .. } => size * 0.5,
            Self::Sphere { radius, .. } => Vec3::splat(radius),
            Self::Cylinder { radius, height, .. } => Vec3::new(radius, height * 0.5, radius),
            // Give infinitely thin shapes 1 cm of thickness so they can be picked edge-on.
            Self::Plane { width, depth, .. } => Vec3::new(width * 0.5, 0.5, depth * 0.5),
            Self::Cone {
                bottom_radius,
                top_radius,
                height,
                ..
            } => {
                let r = bottom_radius.abs().max(top_radius.abs());
                Vec3::new(r, height * 0.5, r)
            }
            Self::Torus {
                ring_radius,
                pipe_radius,
                ..
            } => {
                let r = ring_radius.abs() + pipe_radius.abs();
                Vec3::new(r, pipe_radius, r)
            }
            Self::Disc { outer_radius, .. } => Vec3::new(outer_radius, 0.5, outer_radius),
            // The ends are hemispheres, so a capsule is never shorter than its diameter.
            Self::Capsule { radius, height, .. } => Vec3::new(radius, (height * 0.5).max(radius.abs()), radius),
            Self::Camera { .. } => Vec3::splat(CAMERA_MARKER_SIZE * 0.5),
            Self::Light { .. } => Vec3::splat(LIGHT_MARKER_RADIUS),
            // Exact and not centred: the mesh's own (cached) bounds.
            Self::Polygon { ref mesh, .. } => return mesh.bounds(),
            // The curve's, half a centimetre thicker so flat ones can be hit.
            Self::SplinePrimitive(ref primitive) => return curve_bounds(&primitive.polyline()),
            // A text's extent needs its font: evaluation knows it.
            Self::Text(_) => return None,
            // The deformer's box (unbent).
            Self::Bend(bend) => bend.size * 0.5,
            Self::Twist(d) => d.size * 0.5,
            Self::Taper(d) => d.size * 0.5,
            Self::Bulge(d) => d.size * 0.5,
            Self::Ffd { ffd, .. } => ffd.size * 0.5,
            Self::Wrap(wrap) => Vec3::new(wrap.radius, wrap.height * 0.5, wrap.radius),
            // No box: a marker of the deformers' guide size.
            Self::FollowSpline { .. }
            | Self::Displace { .. }
            | Self::ProjectToSurface { .. }
            | Self::Smooth(_)
            | Self::Explode(_) | Self::PointOffsets(_) | Self::Skin(_) => Vec3::splat(grid4d_geom::deformers::GUIDE_SIZE * 0.5),
            // Its marker, and the inline shapes drawn round it.
            Self::PlainEffector { ref fields, .. }
            | Self::RandomEffector { ref fields, .. }
            | Self::Effector { ref fields, .. } => fields
                .layers
                .iter()
                .filter_map(|l| match &l.source {
                    grid4d_geom::field::LayerSource::Inline(field) => field_half_size(field),
                    _ => None,
                })
                .fold(Vec3::splat(25.0), Vec3::max),
            Self::Field { ref field, .. } => field_half_size(field).unwrap_or(Vec3::splat(50.0)),
            Self::Spline {
                ref spline,
                interpolation,
                ..
            } => return curve_bounds(&spline.spline().sample(interpolation)),
        };
        Some(Aabb::from_half_extents(half.abs()))
    }
}

/// How far a field's outline reaches from its origin (its shape's half
/// size; the box a source draws).
fn field_half_size(field: &grid4d_geom::field::Field) -> Option<Vec3> {
    use grid4d_geom::field::{FieldKind, Shape};
    match &field.kind {
        FieldKind::Shape(shape) => Some(match shape.shape {
            Shape::Torus => {
                let r = shape.size.abs() * 0.5 + Vec3::splat(shape.pipe.abs());
                Vec3::new(r.x, shape.pipe.abs(), r.z)
            }
            Shape::Radial => Vec3::new(shape.size.x.abs() * 0.5, 0.5, shape.size.x.abs() * 0.5),
            _ => shape.size.abs() * 0.5,
        }),
        FieldKind::Picture(picture) if picture.projection == grid4d_geom::field::PictureProjection::Flat => {
            let h = picture.size.abs() * 0.5;
            Some(Vec3::new(h.x, h.y * 1.15, 0.5))
        }
        FieldKind::Random(_) | FieldKind::Noise(_) | FieldKind::Formula(_) | FieldKind::Picture(_) => {
            Some(Vec3::splat(50.0))
        }
    }
}

/// Everything about a node except its place in the hierarchy: the payload that
/// the Attribute Manager and the Object Manager edit.
///
/// Kept separate from the hierarchy links so that a value edit is one cheap
/// snapshot/swap of `NodeData` (the unit of undo for attribute edits) and can
/// never corrupt the parent/child structure.
#[derive(Clone, Debug, PartialEq)]
pub struct NodeData {
    pub name: String,
    pub kind: ObjectKind,
    pub transform: Transform,
    /// Linear RGB colour used by the viewport ("Display Color" in C4D's Basic tab).
    pub display_color: [f32; 3],
    /// Upper traffic-light dot in the Object Manager.
    pub visible_in_editor: bool,
    /// Lower traffic-light dot in the Object Manager.
    pub visible_in_render: bool,
    /// The check mark in the Object Manager.
    pub enabled: bool,
    /// Tags (Phong, Protection, Target …), at most one of each kind, in the order
    /// the Object Manager shows them.
    pub tags: Vec<crate::Tag>,
    /// Animated parameters, at most one track per parameter.
    pub tracks: Vec<crate::Track>,
    /// Animated parameters changed without recording a key (never saved).
    pub unkeyed: Option<crate::Unkeyed>,
    /// Its own layer; `None`: its parent's (see [`crate::Scene::effective_layer`]).
    pub layer: Option<crate::LayerId>,
    /// A deformer's field list: how strongly it acts on each point (empty:
    /// fully; `docs/reference/field-basics.md`, step 18.3). Unused by other
    /// objects.
    pub fields: crate::FieldList,
}

impl NodeData {
    /// Neutral viewport grey (linear RGB).
    pub const DEFAULT_COLOR: [f32; 3] = [0.55, 0.56, 0.58];

    #[must_use]
    pub fn new(name: impl Into<String>, kind: ObjectKind) -> Self {
        Self {
            name: name.into(),
            kind,
            transform: Transform::IDENTITY,
            display_color: Self::DEFAULT_COLOR,
            visible_in_editor: true,
            visible_in_render: true,
            enabled: true,
            tags: Vec::new(),
            tracks: Vec::new(),
            unkeyed: None,
            layer: None,
            fields: crate::FieldList::default(),
        }
    }

    /// World-space bounds given the node's world matrix. Objects without extent
    /// (Nulls) yield a zero-size box at their origin.
    #[must_use]
    pub fn world_bounds(&self, world: &glam::Mat4) -> Aabb {
        match self.kind.local_bounds() {
            Some(local) => local.transformed(world),
            None => {
                let p = world.w_axis.truncate();
                Aabb { min: p, max: p }
            }
        }
    }
}

/// An object in the scene graph: its [`NodeData`] plus hierarchy links.
///
/// Hierarchy links (`parent`, `children`) and the detached flag are owned by the
/// [`Scene`](crate::Scene) and can only be changed through its API, which keeps
/// them consistent.
#[derive(Clone, Debug)]
pub struct Node {
    pub data: NodeData,
    pub(crate) parent: Option<NodeId>,
    pub(crate) children: Vec<NodeId>,
    /// Part of a subtree removed with [`Scene::detach`](crate::Scene::detach):
    /// still stored (so its `NodeId`s survive an undo) but invisible to every
    /// public query.
    pub(crate) detached: bool,
    /// Changes whenever the node may have been modified (see [`Node::revision`]).
    pub(crate) revision: u64,
}

impl Node {
    #[must_use]
    pub fn new(name: impl Into<String>, kind: ObjectKind) -> Self {
        Self::from_data(NodeData::new(name, kind))
    }

    #[must_use]
    pub fn from_data(data: NodeData) -> Self {
        Self {
            data,
            parent: None,
            children: Vec::new(),
            detached: false,
            revision: crate::scene::next_revision(),
        }
    }

    #[must_use]
    pub fn with_transform(mut self, transform: Transform) -> Self {
        self.data.transform = transform;
        self
    }

    #[must_use]
    pub fn with_position(mut self, position: Vec3) -> Self {
        self.data.transform.position = position;
        self
    }

    #[must_use]
    pub fn with_color(mut self, linear_rgb: [f32; 3]) -> Self {
        self.data.display_color = linear_rgb;
        self
    }

    /// See [`NodeData::world_bounds`].
    #[must_use]
    pub fn world_bounds(&self, world: &glam::Mat4) -> Aabb {
        self.data.world_bounds(world)
    }

    #[must_use]
    pub fn parent(&self) -> Option<NodeId> {
        self.parent
    }

    #[must_use]
    pub fn children(&self) -> &[NodeId] {
        &self.children
    }

    /// Changes whenever this node may have been modified: mutable access, insertion,
    /// re-attachment or a move. Values are unique across all scenes, so caches keyed
    /// by revision can never confuse two nodes or two documents.
    #[must_use]
    pub fn revision(&self) -> u64 {
        self.revision
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn half(kind: &ObjectKind) -> Vec3 {
        kind.local_bounds().map_or(Vec3::ZERO, |b| b.max)
    }

    #[test]
    fn every_tag_has_a_matching_default() {
        for tag in ObjectKindTag::ALL {
            assert_eq!(tag.default_kind().tag(), tag);
        }
        assert!(ObjectKindTag::PRIMITIVES.iter().all(|t| ObjectKindTag::ALL.contains(t)));
    }

    #[test]
    fn bounds_of_the_round_primitives() {
        assert_eq!(
            half(&ObjectKindTag::Torus.default_kind()),
            Vec3::new(250.0, 50.0, 250.0)
        );
        assert_eq!(
            half(&ObjectKindTag::Cone.default_kind()),
            Vec3::new(100.0, 100.0, 100.0)
        );
        assert_eq!(half(&ObjectKindTag::Disc.default_kind()), Vec3::new(100.0, 0.5, 100.0));
        let squat = ObjectKind::Capsule {
            radius: 50.0,
            height: 20.0,
            rotation_segments: 8,
            height_segments: 1,
            cap_segments: 4,
        };
        assert_eq!(half(&squat), Vec3::splat(50.0), "never shorter than its diameter");
    }

    #[test]
    fn polygon_objects_use_their_mesh_bounds() {
        assert_eq!(ObjectKindTag::Polygon.default_kind().local_bounds(), None, "empty");
        let mut mesh = grid4d_geom::PolyMesh::new();
        for p in [
            Vec3::new(1.0, 2.0, 3.0),
            Vec3::new(5.0, -2.0, 4.0),
            Vec3::new(2.0, 0.0, 9.0),
        ] {
            mesh.add_point(p).unwrap();
        }
        mesh.add_face(&[0, 1, 2]).unwrap();
        let kind = ObjectKind::polygon(MeshHandle::new(mesh));
        assert_eq!(
            kind.local_bounds(),
            Some(Aabb {
                min: Vec3::new(1.0, -2.0, 3.0),
                max: Vec3::new(5.0, 2.0, 9.0)
            })
        );
        assert_eq!(kind.label(), "Polygon");
    }
}
