//! The effectors of step 18.5 (`docs/reference/mograph-effectors-2.md`): one
//! object kind, [`ObjectKind::Effector`](crate::ObjectKind::Effector), whose
//! [`EffectorType`] holds each one's own settings and links beside the
//! shared [`Effector`] settings and field list. The Plain and Random
//! effectors keep their own kinds.

use glam::Vec3;
use grid4d_geom::{
    effector::{AlongSplineEffector, CopyFrom, Effector, LookAt, PictureEffector, Spacing, StepEffector, Volume},
    field::FormulaField,
};

use crate::{NodeId, TextureId};

/// What an [`ObjectKind::Effector`](crate::ObjectKind::Effector) is, with its
/// own settings and links (dangling links do nothing).
#[derive(Clone, Debug, PartialEq)]
pub enum EffectorType {
    /// Works as strongly as its picture is bright at each clone; may colour
    /// the clones with it.
    Picture {
        picture: PictureEffector,
        texture: Option<TextureId>,
    },
    /// Works as strongly as its formula says per clone.
    Formula(FormulaField),
    /// Works more on each next clone.
    Step(StepEffector),
    /// Its change grows with the time.
    Time,
    /// Turns the clones towards `target` (none: the effector itself).
    LookAt { look: LookAt, target: Option<NodeId> },
    /// Moves, shrinks or hides clones that are too close.
    Spacing(Spacing),
    /// Works inside (or outside) `object`'s closed mesh.
    Volume { volume: Volume, object: Option<NodeId> },
    /// Moves the clones onto `spline`.
    AlongSpline {
        along: AlongSplineEffector,
        spline: Option<NodeId>,
    },
    /// Gives the clones another Cloner's clones' placements.
    CopyFrom { copy: CopyFrom, source: Option<NodeId> },
    /// The placement the effectors before it made, arriving late (step
    /// 18.8, `docs/reference/mograph-history.md`): its Position, Scale and
    /// Rotation switches say which parts.
    Delay(grid4d_geom::follow::Follow),
}

impl EffectorType {
    /// The objects it links (none for most).
    #[must_use]
    pub const fn link(&self) -> Option<NodeId> {
        match self {
            Self::LookAt { target, .. } => *target,
            Self::Volume { object, .. } => *object,
            Self::AlongSpline { spline, .. } => *spline,
            Self::CopyFrom { source, .. } => *source,
            Self::Picture { .. }
            | Self::Formula(_)
            | Self::Step(_)
            | Self::Time
            | Self::Spacing(_)
            | Self::Delay(_) => None,
        }
    }

    /// [`EffectorType::link`], to change.
    pub const fn link_mut(&mut self) -> Option<&mut Option<NodeId>> {
        match self {
            Self::LookAt { target, .. } => Some(target),
            Self::Volume { object, .. } => Some(object),
            Self::AlongSpline { spline, .. } => Some(spline),
            Self::CopyFrom { source, .. } => Some(source),
            Self::Picture { .. }
            | Self::Formula(_)
            | Self::Step(_)
            | Self::Time
            | Self::Spacing(_)
            | Self::Delay(_) => None,
        }
    }

    /// The shared settings a new effector of this type starts with (ours):
    /// those that move clones lift them 100 cm, Time turns them 90° a
    /// second, the others change nothing by themselves.
    #[must_use]
    pub fn default_effector(&self) -> Effector {
        let plain = Effector::plain();
        match self {
            Self::Picture { .. } | Self::Formula(_) | Self::Step(_) | Self::Volume { .. } => plain,
            Self::Time => Effector {
                use_position: false,
                use_rotation: true,
                rotation: Vec3::new(std::f32::consts::FRAC_PI_2, 0.0, 0.0),
                ..plain
            },
            Self::Delay(_) => Effector {
                use_position: true,
                use_scale: true,
                use_rotation: true,
                ..plain
            },
            Self::LookAt { .. } | Self::Spacing(_) | Self::AlongSpline { .. } | Self::CopyFrom { .. } => Effector {
                use_position: false,
                ..plain
            },
        }
    }
}
