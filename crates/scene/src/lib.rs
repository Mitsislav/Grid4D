//! # grid4d-scene
//!
//! The document model of Grid4D: the scene graph (objects, hierarchy, transforms),
//! document time and render settings. This crate is the single source of truth
//! for scene data.
//!
//! ## Architecture rule
//!
//! This crate must **never** depend on rendering (`wgpu`) or UI (`egui`) crates.
//! Renderers and panels *read* from it; structural mutations go through its API
//! so that invariants (parent/child links, no cycles) always hold.
//!
//! ## Conventions
//!
//! * Units are centimetres (1.0 = 1 cm), like Cinema 4D.
//! * World space is right-handed and Y-up.
//! * Rotations are stored as HPB Euler angles in radians (see [`Transform`]).
//! * Colours are linear RGB.

mod anim;
mod boolean;
mod bounds;
mod document;
mod dynamics;
mod edit;
mod effector;
mod join;
mod joint;
mod layer;
mod lens;
mod light;
mod material;
mod mesh;
mod mograph;
mod node;
mod param;
mod plugin;
mod pose;
mod reduce;
mod render;
mod scene;
mod sculpt;
mod skin;
mod sky;
mod sound;
mod spline;
mod tag;
mod take;
mod texture;
mod time;
mod transform;

#[cfg(test)]
mod test_util;

pub use anim::{
    Axis, Curve, Interpolation, Key, KeyState, Param, ParamSet, TangentPreset, Tangents, Track, Tracks, Unkeyed,
    scaled_frame,
};
pub use boolean::{Boolean, BooleanMode};
pub use bounds::Aabb;
pub use document::Document;
pub use dynamics::{Body, CachedBody, CollisionShape, Inherit, MassMode, Motion, SimulationCache, SimulationSettings};
pub use edit::SceneEdit;
pub use effector::EffectorType;

/// The formula a new Formula effector shows (ours): a wave running round the
/// clones.
pub const FORMULA_EFFECTOR: &str = "0.5 + 0.5 * sin(index / count * 2 * pi + t * 2)";
pub use join::Join;
pub use joint::{BoneStyle, Joint};
pub use layer::{Layer, LayerId, LayerSwitches, Layers};
pub use lens::{Lens, ShutterPosition};
pub use light::{AreaShape, Falloff, LightDetails, LightShadow, LightType, LinkMode, Linking};
pub use material::{Channel, Material, MaterialId, Materials, PictureChannel, TextureSlot};
pub use mesh::{ComponentState, Components, MeshHandle, MeshId};
pub use mograph::{CellPoints, Fracture, FractureMode, MatrixShow, TextClones, TextPieces, TrailMode, Trails};
pub use node::{CAMERA_MARKER_SIZE, LIGHT_MARKER_RADIUS, Node, NodeData, NodeId, ObjectKind, ObjectKindTag};
pub use param::{ObjectParam, ParamUnit};
pub use plugin::{PluginObject, PluginValue};
pub use pose::{Constraint, ConstraintMode, ConstraintTarget, Ik, Target};
pub use reduce::Reduce;
pub use render::{
    Denoise, FrameNaming, FrameRange, ImageFormat, NoiseThreshold, Pass, Passes, PngPasses, RenderPreset, RenderRegion,
    RenderSettings,
};
pub use scene::{Detached, Scene, SceneError, WalkItem};
pub use sculpt::{BASE_LAYER, MAX_SCULPT_LAYERS, Sculpt, SculptLayer, SculptLevel};
pub use skin::{Influence, Skin, Weights};
pub use sky::{Environment, Sky, SunPlacement};
pub use sound::Sound;
pub use spline::{SplineHandle, SplineId};
pub use tag::{
    AlongPath, CloneSelection, DEFAULT_PHONG_ANGLE, MapSource, MaterialTag, Placement, Projection, Protection, Tag,
    TagKind, Tags, VertexColour, VertexMap,
};
pub use take::{ObjectOverrides, Override, OverrideGroup, Take, TakeId, Takes, overridable};
pub use texture::{ColorSpace, Texture, TextureId, TextureSource, Textures};
pub use time::{Playback, TimeSettings, TimeState};
pub use transform::Transform;

/// A Point Offsets deformer's settings (step 18.3,
/// `docs/reference/deformer-point-offsets.md`): an offset per point of the
/// object it changes, in that object's space, applied where it stands in
/// the chain (last, as a rule), scaled by `strength`.
#[derive(Clone, Debug, PartialEq)]
pub struct PointOffsets {
    /// 1 = 100 %.
    pub strength: f32,
    /// By point number; shorter than the mesh: the rest are not moved.
    pub offsets: std::sync::Arc<[glam::Vec3]>,
}

impl Default for PointOffsets {
    fn default() -> Self {
        Self {
            strength: 1.0,
            offsets: std::sync::Arc::from([]),
        }
    }
}

/// A field list whose layers name field objects by their nodes (see
/// `grid4d_geom::field` and `docs/reference/field-basics.md`).
pub type FieldList = grid4d_geom::field::FieldList<NodeId>;
/// One layer of a [`FieldList`].
pub type FieldLayer = grid4d_geom::field::FieldLayer<NodeId>;
/// What a [`FieldLayer`] is.
pub type LayerSource = grid4d_geom::field::LayerSource<NodeId>;
