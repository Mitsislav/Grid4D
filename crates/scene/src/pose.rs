//! The settings of the tags that pose an object (step 22.5): Target, IK and
//! Constraint. What they do is worked out in evaluation; the document keeps
//! the object's own place. Specs: `docs/reference/tag-basics.md`, `tag-ik.md`
//! and `tag-constraint.md`.

use glam::{Mat4, Quat, Vec3};
use grid4d_geom::{deformers::AxisDirection, effector::placement_parts};

use crate::{NodeId, ObjectKind, Tag};

/// A Target tag's settings: the object turns to face another one.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Target {
    /// The object it faces.
    pub target: Option<NodeId>,
    /// The object its top leans towards (`None`: upwards).
    pub up: Option<NodeId>,
    /// Off: it only turns about the vertical axis.
    pub pitch: bool,
    /// The object's own axis that points at the target.
    pub axis: AxisDirection,
    /// From its own turn (0) to facing the target (1); animatable
    /// ([`Param::TargetStrength`](crate::Param::TargetStrength)).
    pub strength: f32,
}

impl Default for Target {
    fn default() -> Self {
        Self {
            target: None,
            up: None,
            pitch: true,
            axis: AxisDirection::MinusZ,
            strength: 1.0,
        }
    }
}

impl Target {
    /// The settings a new tag gets on an object of `kind`: a joint's Z axis
    /// lies along its bone; everything else faces its target with −Z, as
    /// cameras and lights do.
    #[must_use]
    pub fn for_kind(kind: &ObjectKind) -> Self {
        let axis = match kind {
            ObjectKind::Joint(_) => AxisDirection::PlusZ,
            _ => AxisDirection::MinusZ,
        };
        Self {
            axis,
            ..Self::default()
        }
    }
}

/// An IK tag's settings, on the first joint of a chain: the chain bends so
/// that its end stays on the goal.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Ik {
    /// The last joint of the chain, somewhere below the tag's object.
    pub end: Option<NodeId>,
    /// Where the end should be.
    pub goal: Option<NodeId>,
    /// What the knee points to (`None`: it bends as the pose has it).
    pub pole: Option<NodeId>,
    /// The end takes the goal's rotation too.
    pub turn_end: bool,
    /// From the joints' own rotations (0) to the goal (1); animatable
    /// ([`Param::IkStrength`](crate::Param::IkStrength)).
    pub strength: f32,
}

impl Default for Ik {
    fn default() -> Self {
        Self {
            end: None,
            goal: None,
            pole: None,
            turn_end: true,
            strength: 1.0,
        }
    }
}

/// What a Constraint tag takes from its targets.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Hash)]
pub enum ConstraintMode {
    /// Place and turn, as if the object were inside the target.
    #[default]
    Parent,
    Position,
    Rotation,
}

impl ConstraintMode {
    pub const ALL: [Self; 3] = [Self::Parent, Self::Position, Self::Rotation];

    #[must_use]
    pub const fn label(self) -> &'static str {
        match self {
            Self::Parent => "Like a Child",
            Self::Position => "Position",
            Self::Rotation => "Rotation",
        }
    }

    /// It decides where the object is.
    #[must_use]
    pub const fn places(self) -> bool {
        !matches!(self, Self::Rotation)
    }

    /// It decides how the object is turned.
    #[must_use]
    pub const fn turns(self) -> bool {
        !matches!(self, Self::Position)
    }
}

/// One of a Constraint's targets.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct ConstraintTarget {
    /// Its number, by which its keys find it: below
    /// [`Constraint::MAX_TARGETS`], no other target of the tag has it.
    pub id: u8,
    pub object: Option<NodeId>,
    /// Its share among the targets; animatable
    /// ([`Param::ConstraintWeight`](crate::Param::ConstraintWeight)).
    pub weight: f32,
    /// How far from the target the object stays: in the target's own space
    /// for Parent, along the world's axes for Position.
    pub offset_position: Vec3,
    /// How the object is turned against the target.
    pub offset_rotation: Quat,
}

impl ConstraintTarget {
    /// A target with the full weight, the object right on it.
    #[must_use]
    pub const fn new(id: u8, object: Option<NodeId>) -> Self {
        Self {
            id,
            object,
            weight: 1.0,
            offset_position: Vec3::ZERO,
            offset_rotation: Quat::IDENTITY,
        }
    }

    /// Whether the object is put right on the target.
    #[must_use]
    pub fn is_snapped(&self) -> bool {
        self.offset_position == Vec3::ZERO && self.offset_rotation == Quat::IDENTITY
    }

    /// Without an offset: the object goes right to the target.
    pub fn snap(&mut self) {
        self.offset_position = Vec3::ZERO;
        self.offset_rotation = Quat::IDENTITY;
    }

    /// Sets the offset that leaves an object now at `object` where it is,
    /// with the target at `target`.
    pub fn keep(&mut self, mode: ConstraintMode, object: Mat4, target: Mat4) {
        self.snap();
        let (_, own, place) = placement_parts(object);
        let (_, turn, at) = placement_parts(target);
        match mode {
            ConstraintMode::Parent if target.determinant().abs() > f32::EPSILON => {
                self.offset_position = target.inverse().transform_point3(place);
            }
            ConstraintMode::Parent | ConstraintMode::Position => self.offset_position = place - at,
            ConstraintMode::Rotation => {}
        }
        if mode.turns() {
            self.offset_rotation = (turn.unwrap_or_default().inverse() * own.unwrap_or_default()).normalize();
        }
        if !self.offset_position.is_finite() || !self.offset_rotation.is_finite() {
            self.snap();
        }
    }

    /// Where the target alone would put the object.
    #[must_use]
    pub fn place(&self, mode: ConstraintMode, target: Mat4) -> Vec3 {
        match mode {
            ConstraintMode::Parent => target.transform_point3(self.offset_position),
            ConstraintMode::Position | ConstraintMode::Rotation => target.w_axis.truncate() + self.offset_position,
        }
    }

    /// How the target alone would turn the object; `None` for a target
    /// scaled to nothing.
    #[must_use]
    pub fn turn(&self, target: Mat4) -> Option<Quat> {
        placement_parts(target)
            .1
            .map(|turn| (turn * self.offset_rotation).normalize())
    }
}

/// A Constraint tag's settings: the object follows its targets. An object may
/// carry several; they act in order.
#[derive(Clone, Debug, PartialEq)]
pub struct Constraint {
    /// Its number, by which its keys find it: below [`Constraint::MAX`], no
    /// other Constraint tag of the object has it.
    pub id: u8,
    pub mode: ConstraintMode,
    /// From the object's own place (0) to the targets' (1); animatable
    /// ([`Param::ConstraintStrength`](crate::Param::ConstraintStrength)).
    pub strength: f32,
    pub targets: Vec<ConstraintTarget>,
}

impl Default for Constraint {
    fn default() -> Self {
        Self {
            id: 0,
            mode: ConstraintMode::default(),
            strength: 1.0,
            targets: vec![ConstraintTarget::new(0, None)],
        }
    }
}

impl Constraint {
    /// Constraint tags an object can carry.
    pub const MAX: u8 = 8;
    /// Targets a tag can have.
    pub const MAX_TARGETS: u8 = 8;

    /// The smallest number no Constraint among `tags` has; `None` when there
    /// is no room for another.
    #[must_use]
    pub fn free_id(tags: &[Tag]) -> Option<u8> {
        (0..Self::MAX).find(|id| !tags.iter().any(|t| matches!(t, Tag::Constraint(c) if c.id == *id)))
    }

    /// The smallest number none of its targets has; `None` when it is full.
    #[must_use]
    pub fn free_target(&self) -> Option<u8> {
        (0..Self::MAX_TARGETS).find(|id| self.targets.iter().all(|t| t.id != *id))
    }

    #[must_use]
    pub fn target(&self, id: u8) -> Option<&ConstraintTarget> {
        self.targets.iter().find(|t| t.id == id)
    }

    /// Its numbers are in range and no two targets share one.
    #[must_use]
    pub fn is_valid(&self) -> bool {
        self.id < Self::MAX
            && self
                .targets
                .iter()
                .enumerate()
                .all(|(i, t)| t.id < Self::MAX_TARGETS && self.targets.iter().take(i).all(|other| other.id != t.id))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_kept_offset_leaves_the_object_where_it_is() {
        let object = Mat4::from_scale_rotation_translation(
            Vec3::new(1.0, 2.0, 1.0),
            Quat::from_rotation_y(0.7) * Quat::from_rotation_x(0.3),
            Vec3::new(30.0, 5.0, -8.0),
        );
        let target = Mat4::from_scale_rotation_translation(
            Vec3::splat(2.0),
            Quat::from_rotation_z(1.1),
            Vec3::new(-4.0, 60.0, 2.0),
        );
        let (_, turn, place) = placement_parts(object);
        for mode in ConstraintMode::ALL {
            let mut to = ConstraintTarget::new(3, None);
            assert!(to.is_snapped());
            to.keep(mode, object, target);
            if mode.places() {
                assert!(to.place(mode, target).abs_diff_eq(place, 1e-3), "{mode:?}");
            }
            if mode.turns() {
                let off = to.turn(target).unwrap().angle_between(turn.unwrap());
                assert!(off < 1e-3, "{mode:?}");
            }
            // Position keeps its distance along the world's axes; Parent
            // goes round with the target.
            let turned = Mat4::from_rotation_y(1.0) * target;
            let moved = to.place(mode, turned) - to.place(mode, target);
            let of_target = (turned.w_axis - target.w_axis).truncate();
            assert_eq!(
                moved.abs_diff_eq(of_target, 1e-3),
                mode != ConstraintMode::Parent,
                "{mode:?}"
            );
            to.snap();
            assert_eq!(to.place(ConstraintMode::Parent, target), target.w_axis.truncate());
        }
    }

    #[test]
    fn numbers_are_given_out_and_checked() {
        let mut constraint = Constraint::default();
        assert!(constraint.is_valid());
        for wanted in 1..Constraint::MAX_TARGETS {
            let id = constraint.free_target().unwrap();
            assert_eq!(id, wanted);
            constraint.targets.push(ConstraintTarget::new(id, None));
        }
        assert!(constraint.is_valid() && constraint.free_target().is_none());
        constraint.targets.remove(2);
        assert_eq!(constraint.free_target(), Some(2));
        constraint.targets.push(ConstraintTarget::new(5, None));
        assert!(!constraint.is_valid(), "two targets called 5");
        constraint.targets.pop();
        constraint.id = Constraint::MAX;
        assert!(!constraint.is_valid());
    }
}
