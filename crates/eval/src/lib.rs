//! # grid4d-eval
//!
//! Turns the document — what the user authored — into what viewers draw and pick
//! this frame: an [`EvaluatedScene`] of visible nodes with world matrices,
//! [`Drawable`]s (unit geometry named by a [`MeshKey`], plus scale and colour)
//! and pick shapes. [`editable_mesh`] is the geometry "Make Editable" bakes;
//! [`generator_mesh`] what a generator (Subdivision Surface) shows.
//!
//! ## Architecture rule
//!
//! Sits between the scene and its consumers:
//!
//! ```text
//! grid4d-geom ◀── grid4d-scene ◀── grid4d-eval ◀── grid4d-render ◀── grid4d-ui
//! ```
//!
//! It reads the scene and never mutates it, and knows nothing about GPUs or UI.
//! Generators, deformers and animation (later phases) evaluate here, so the
//! renderer and picking never need to know about them.
//!
//! [`EvaluatedScene::update`] is on the per-frame hot path: it skips all work
//! when the scene's revision is unchanged and allocates nothing in steady state.

mod curve;
mod deform;
mod drawable;
mod evaluated;
mod fracture;
mod generator;
mod history;
mod key;
mod material_layer;
mod overrides;
mod poses;
mod sculpt;
mod skeleton;
mod skin;
pub mod sky;
mod text_clones;

pub use curve::{CurveHandle, CurveId};
pub use deform::{Pictures, is_deformer};
pub use drawable::{Drawable, Shading, Surface, drawable, editable_mesh};
pub use evaluated::{
    EvaluatedInstance, EvaluatedLight, EvaluatedNode, EvaluatedScene, MAX_LINKED_LIGHTS, PickShape, Purpose,
    value_colour,
};
pub use generator::{
    Built, GeneratorNote, generator_at_level, generator_built, generator_built_with, generator_color, generator_curve,
    generator_mesh,
};
pub use history::{DelayState, History, HistoryFrame, needs_history};
pub use key::{MeshKey, Ratio};
pub use material_layer::{MaterialLayer, MaterialLayers};
pub use overrides::Overrides;
pub use poses::{Poses, ik_chain};
pub use sculpt::{sculpt_mesh, sculpt_surface};
pub use skeleton::{EvaluatedJoint, joint_above};
pub use sky::{Ambient, EvaluatedEnvironment, PictureSurround, SkyModel, Sun, Surround};
