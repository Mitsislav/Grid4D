//! The Matrix and Text Clones objects of step 18.6
//! (`docs/reference/mograph-matrix-text.md`): their own settings beside the
//! Cloner's layouts and effector lists.

use grid4d_geom::{
    spline::{SplinePlane, Text},
    surface::Extrusion,
};

/// How a Matrix shows its placements in the viewport.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Hash)]
pub enum MatrixShow {
    /// Small red, green and blue axes.
    #[default]
    Axes,
    /// A dot each.
    Points,
    /// Nothing (the Matrix still works).
    None,
}

impl MatrixShow {
    pub const ALL: [Self; 3] = [Self::Axes, Self::Points, Self::None];

    #[must_use]
    pub const fn label(self) -> &'static str {
        match self {
            Self::Axes => "Axes",
            Self::Points => "Points",
            Self::None => "None",
        }
    }
}

/// What becomes one clone of a Text Clones object.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Hash)]
pub enum TextPieces {
    #[default]
    Letters,
    Words,
    Lines,
    /// The whole text, one clone.
    All,
}

impl TextPieces {
    pub const ALL: [Self; 4] = [Self::Letters, Self::Words, Self::Lines, Self::All];

    #[must_use]
    pub const fn label(self) -> &'static str {
        match self {
            Self::Letters => "Letters",
            Self::Words => "Words",
            Self::Lines => "Lines",
            Self::All => "All",
        }
    }
}

/// A Text Clones object's settings: the text, how it is extruded, and what
/// its clones are.
#[derive(Clone, Debug, PartialEq)]
pub struct TextClones {
    pub text: Text,
    pub extrusion: Extrusion,
    pub pieces: TextPieces,
}

impl Default for TextClones {
    fn default() -> Self {
        Self {
            text: Text {
                height: 100.0,
                plane: SplinePlane::XY,
                ..Text::new("Text")
            },
            extrusion: Extrusion::default(),
            pieces: TextPieces::Letters,
        }
    }
}
