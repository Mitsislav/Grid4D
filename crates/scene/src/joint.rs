//! Joints (`docs/reference/object-joint.md`): the points where a figure
//! bends. An object like a Null; these settings are only about how the bones
//! to the joints below it are drawn in the viewport.

/// How a joint's bones are drawn.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Hash)]
pub enum BoneStyle {
    /// A long diamond, thickest near the joint it belongs to.
    #[default]
    Filled,
    Line,
    /// Only the joint itself is seen.
    None,
}

impl BoneStyle {
    pub const ALL: [Self; 3] = [Self::Filled, Self::Line, Self::None];

    #[must_use]
    pub const fn label(self) -> &'static str {
        match self {
            Self::Filled => "Filled",
            Self::Line => "Line",
            Self::None => "None",
        }
    }
}

/// A Joint object's settings.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct Joint {
    pub bone: BoneStyle,
    /// How thick a Filled bone is (cm); `None`: a share of its length.
    pub thickness: Option<f32>,
}

impl Joint {
    /// The largest thickness accepted (cm).
    pub const MAX_THICKNESS: f32 = 10_000.0;
    /// The share of a bone's length it is thick by itself.
    pub const AUTOMATIC: f32 = 0.1;

    /// How thick a bone of this `length` is drawn.
    #[must_use]
    pub fn thickness_of(&self, length: f32) -> f32 {
        self.thickness.unwrap_or(length * Self::AUTOMATIC)
    }
}
