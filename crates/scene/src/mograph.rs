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

/// What a Fracture's pieces are.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Hash)]
pub enum FractureMode {
    /// Each child (with what is below it) is a piece.
    Children,
    /// Each part of the children's meshes no edge joins.
    #[default]
    ConnectedParts,
    /// Voronoi cells cut from the children.
    Cells,
}

impl FractureMode {
    pub const ALL: [Self; 3] = [Self::Children, Self::ConnectedParts, Self::Cells];

    #[must_use]
    pub const fn label(self) -> &'static str {
        match self {
            Self::Children => "Children",
            Self::ConnectedParts => "Connected Parts",
            Self::Cells => "Cells",
        }
    }
}

/// Where a Fracture's cells' centres come from.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Hash)]
pub enum CellPoints {
    /// Count points at random in the children's bounds.
    #[default]
    Random,
    /// The points of the Source object.
    ObjectPoints,
}

impl CellPoints {
    pub const ALL: [Self; 2] = [Self::Random, Self::ObjectPoints];

    #[must_use]
    pub const fn label(self) -> &'static str {
        match self {
            Self::Random => "Random",
            Self::ObjectPoints => "Object's Points",
        }
    }
}

/// A Fracture's settings (`docs/reference/mograph-fracture.md`); its links
/// are the object's.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Fracture {
    pub mode: FractureMode,
    pub points: CellPoints,
    /// Random: how many cells (1 – [`grid4d_geom::fracture::MAX_CELLS`]).
    pub count: u32,
    pub seed: u32,
    /// Cells shrunk towards their centre by this much (cm).
    pub gap: f32,
    /// Make Editable keeps the inner faces selected.
    pub select_inner: bool,
}

impl Default for Fracture {
    fn default() -> Self {
        Self {
            mode: FractureMode::ConnectedParts,
            points: CellPoints::Random,
            count: 20,
            seed: 1_234_567,
            gap: 0.0,
            select_inner: true,
        }
    }
}

/// What a Trails object draws.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Hash)]
pub enum TrailMode {
    /// Each traced thing's positions over time.
    #[default]
    Paths,
    /// One curve through all traced things now, in order.
    Connect,
}

impl TrailMode {
    pub const ALL: [Self; 2] = [Self::Paths, Self::Connect];

    #[must_use]
    pub const fn label(self) -> &'static str {
        match self {
            Self::Paths => "Paths",
            Self::Connect => "Connect",
        }
    }
}

/// A Trails object's settings (`docs/reference/mograph-trails.md`).
#[derive(Clone, Debug, PartialEq)]
pub struct Trails {
    /// What is traced: objects, or a Cloner's (Matrix's, Fracture's, Text
    /// Clones') clones, one trail each.
    pub objects: Vec<crate::NodeId>,
    pub mode: TrailMode,
    /// Paths: only the last `frames` frames (else from the start frame).
    pub last_frames: bool,
    pub frames: u32,
    /// Paths: a point every `step` frames.
    pub step: u32,
    /// A smooth curve through the points (else straight lines).
    pub smooth: bool,
    /// Connect: the curve closes.
    pub close: bool,
}

impl Trails {
    /// Most frames a trail keeps, and most frames between its points.
    pub const MAX_FRAMES: u32 = 1_000;
    pub const MAX_STEP: u32 = 100;
}

impl Default for Trails {
    fn default() -> Self {
        Self {
            objects: Vec::new(),
            mode: TrailMode::Paths,
            last_frames: true,
            frames: 30,
            step: 1,
            smooth: false,
            close: false,
        }
    }
}
