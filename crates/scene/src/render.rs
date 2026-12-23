//! How the document is rendered (see `docs/reference/render-settings.md`):
//! picture size, quality, frames and where the picture is saved.

use std::{
    ops::RangeInclusive,
    path::{Path, PathBuf},
};

use crate::TimeState;

/// Which frames an animation render renders.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Hash)]
pub enum FrameRange {
    /// The frame at the time slider.
    #[default]
    Current,
    /// The document's range (Minimum to Maximum Time).
    All,
    /// `from` to `to`, both included (`to` is never before `from`).
    Manual { from: i32, to: i32 },
}

impl FrameRange {
    /// The choices of the Frame Range list, Manual with its range.
    #[must_use]
    pub const fn label(self) -> &'static str {
        match self {
            Self::Current => "Current Frame",
            Self::All => "All Frames",
            Self::Manual { .. } => "Manual",
        }
    }
}

/// The file format of saved pictures and movies.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Hash)]
pub enum ImageFormat {
    /// sRGB, 8 bits per channel.
    #[default]
    Png,
    /// OpenEXR: linear light in 16-bit floats (values above 1 kept).
    Exr,
    /// One movie file: AV1 video in an MP4 (small, for watching).
    Mp4,
    /// One movie file: Motion JPEG video in a MOV (large, for editing).
    Mov,
}

impl ImageFormat {
    pub const ALL: [Self; 4] = [Self::Png, Self::Exr, Self::Mp4, Self::Mov];

    #[must_use]
    pub const fn label(self) -> &'static str {
        match self {
            Self::Png => "PNG (8 bit)",
            Self::Exr => "OpenEXR (16-bit float)",
            Self::Mp4 => "MP4 Movie (AV1)",
            Self::Mov => "MOV Movie (Motion JPEG)",
        }
    }

    /// Whether every frame goes into one file.
    #[must_use]
    pub const fn is_movie(self) -> bool {
        matches!(self, Self::Mp4 | Self::Mov)
    }

    /// The file extension, without the dot.
    #[must_use]
    pub const fn extension(self) -> &'static str {
        match self {
            Self::Png => "png",
            Self::Exr => "exr",
            Self::Mp4 => "mp4",
            Self::Mov => "mov",
        }
    }
}

/// How frame numbers join the file name of an animation's pictures.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Hash)]
pub enum FrameNaming {
    /// `shot0012.png`
    #[default]
    Name0000,
    /// `shot.0012.png`
    NameDot0000,
    /// `shot_0012.png`
    NameUnderscore0000,
}

impl FrameNaming {
    pub const ALL: [Self; 3] = [Self::Name0000, Self::NameDot0000, Self::NameUnderscore0000];

    #[must_use]
    pub const fn label(self) -> &'static str {
        match self {
            Self::Name0000 => "Name0000",
            Self::NameDot0000 => "Name.0000",
            Self::NameUnderscore0000 => "Name_0000",
        }
    }

    /// What follows the name for `frame`: four digits at least, a minus sign
    /// before negative frames.
    #[must_use]
    pub fn number(self, frame: i32) -> String {
        let sign = if frame < 0 { "-" } else { "" };
        let digits = frame.unsigned_abs();
        match self {
            Self::Name0000 => format!("{sign}{digits:04}"),
            Self::NameDot0000 => format!(".{sign}{digits:04}"),
            Self::NameUnderscore0000 => format!("_{sign}{digits:04}"),
        }
    }
}

/// The document's render settings. Change them through
/// [`SceneEdit::SetRender`](crate::SceneEdit::SetRender), which keeps them
/// [`validated`](Self::validated).
#[derive(Clone, Debug, PartialEq, Eq, Hash)]
pub struct RenderSettings {
    /// Picture size in pixels (1…[`Self::MAX_SIZE`] each).
    pub width: u32,
    pub height: u32,
    /// Changing one side of the picture changes the other with it (the panel's
    /// behaviour; stored so it stays on).
    pub lock_ratio: bool,
    pub frames: FrameRange,
    /// Every n-th frame of the range (1…[`Self::MAX_FRAME_STEP`]).
    pub frame_step: u32,
    /// Samples per pixel (1…[`Self::MAX_SAMPLES`]).
    pub samples: u32,
    /// Light bounces between surfaces (0…[`Self::MAX_BOUNCES`]).
    pub bounces: u32,
    /// A scene without lights is lit by the automatic light.
    pub auto_light: bool,
    /// A finished render is saved to [`Self::output`].
    pub save: bool,
    /// Where the picture is saved, as typed: absolute, or relative to the
    /// document's folder (see [`Self::output_path`]). Empty: nowhere.
    pub output: String,
    /// The saved picture keeps its transparency; otherwise the background is black.
    pub alpha: bool,
    /// The file format of saved pictures.
    pub format: ImageFormat,
    /// How frame numbers join the file names of an animation's pictures.
    pub naming: FrameNaming,
    /// Light found after a bounce is capped (fewer bright specks, slightly
    /// darker caustics), as in Grid4D 1.0 – 1.1; off: unbiased, noisier.
    pub clamp_indirect: bool,
    /// Surfaces with Emission are sampled as lights; off: they glow and reach
    /// others only through bounces, as in Grid4D 1.1.
    pub emissive_lights: bool,
    /// Renders over the camera's shutter interval.
    pub motion_blur: bool,
    /// How many moments of the shutter interval are evaluated
    /// ([`Self::MIN_SEGMENTS`] … [`Self::MAX_SEGMENTS`]).
    pub segments: u32,
    /// The render passes written beside the picture (see
    /// `docs/reference/render-passes.md`).
    pub passes: Passes,
    /// With PNG: the picture only, or a file per pass beside it.
    pub png_passes: PngPasses,
    /// Samples go where the picture is still noisy: every pixel gets
    /// [`Self::min_samples`], then only pixels whose noise is above
    /// [`Self::noise_threshold`] get more, up to [`Self::samples`]. Off:
    /// every pixel gets `samples`, as in Grid4D 1.1 (see
    /// `docs/reference/render-sampling.md`).
    pub adaptive: bool,
    /// With [`Self::adaptive`]: the samples every pixel gets first
    /// (1…[`Self::MAX_SAMPLES`]; at most `samples` when rendered).
    pub min_samples: u32,
    /// With [`Self::adaptive`]: a pixel stops once its estimated noise is
    /// below this.
    pub noise_threshold: NoiseThreshold,
    /// Which pictures the denoiser cleans.
    pub denoise: Denoise,
    /// How much of the denoised picture is used, in percent (0…100; the
    /// rest is the noisy one).
    pub denoise_strength: u32,
    /// Only this part of the picture is rendered: by the Render View
    /// always, by final renders with [`Self::region_final`] (see
    /// `docs/reference/render-queue.md`).
    pub region: Option<RenderRegion>,
    /// Final renders (Shift+R, the Render Queue) render only the region too.
    pub region_final: bool,
    /// The most triangles displacement may make in a render, in millions
    /// (1 … [`Self::MAX_DISPLACEMENT_BUDGET`]): objects are split less beyond.
    pub displacement_budget: u32,
    /// How close a movie stays to the pictures, in percent (1…100): more is
    /// a larger file (see `docs/reference/render-movie.md`).
    pub movie_quality: u32,
}

/// Render ▸ Render Preset: a size and a quality in one step
/// (`docs/reference/app-starter-scenes.md`).
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum RenderPreset {
    /// Small and rough, in the picture's own proportions.
    QuickTest,
    Hd,
    Vertical,
    Square,
}

impl RenderPreset {
    pub const ALL: [Self; 4] = [Self::QuickTest, Self::Hd, Self::Vertical, Self::Square];

    /// Quick Test's longer side (pixels).
    pub const TEST_SIDE: u32 = 640;

    #[must_use]
    pub const fn label(self) -> &'static str {
        match self {
            Self::QuickTest => "Quick Test",
            Self::Hd => "HD (1920 × 1080)",
            Self::Vertical => "Vertical (1080 × 1920)",
            Self::Square => "Square (1080 × 1080)",
        }
    }

    /// `settings` with the preset's size and sampling; everything else stays.
    #[must_use]
    pub fn applied(self, settings: &RenderSettings) -> RenderSettings {
        let full = RenderSettings::for_new_documents();
        let (width, height) = match self {
            Self::QuickTest => test_size(settings.width, settings.height),
            Self::Hd => (1920, 1080),
            Self::Vertical => (1080, 1920),
            Self::Square => (1080, 1080),
        };
        let (min_samples, samples, noise_threshold) = match self {
            Self::QuickTest => (8, 16, NoiseThreshold::from_thousandths(50)),
            Self::Hd | Self::Vertical | Self::Square => (full.min_samples, full.samples, full.noise_threshold),
        };
        RenderSettings {
            width,
            height,
            samples,
            min_samples,
            noise_threshold,
            adaptive: full.adaptive,
            denoise: full.denoise,
            ..settings.clone()
        }
    }
}

/// `width` × `height` made [`RenderPreset::TEST_SIDE`] long on its longer side,
/// in even numbers; a picture that small already keeps its size.
fn test_size(width: u32, height: u32) -> (u32, u32) {
    let (side, longer) = (u64::from(RenderPreset::TEST_SIDE), u64::from(width.max(height).max(1)));
    if longer <= side {
        return (width, height);
    }
    let scaled = |v: u32| {
        // Rounded to the nearest even number.
        let half = (u64::from(v) * side + longer) / (2 * longer);
        u32::try_from(half.max(1) * 2).unwrap_or(RenderPreset::TEST_SIDE)
    };
    (scaled(width), scaled(height))
}

/// A rectangle of the picture, in ten-thousandths of its width and height
/// from the top left (0…[`Self::WHOLE`]), so settings stay comparable and
/// hashable. Never empty.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub struct RenderRegion {
    left: u16,
    top: u16,
    right: u16,
    bottom: u16,
}

impl RenderRegion {
    /// The whole width or height.
    pub const WHOLE: u16 = 10_000;

    /// The rectangle between two corners given as fractions of the picture
    /// (0…1, in any order), kept inside it; `None` when it has no area.
    #[must_use]
    pub fn from_fractions(a: [f32; 2], b: [f32; 2]) -> Option<Self> {
        let part = |v: f32| -> Option<u16> {
            v.is_finite().then(|| {
                let scaled = (v.clamp(0.0, 1.0) * f32::from(Self::WHOLE)).round();
                // Within 0…10000 after the clamp.
                #[expect(clippy::cast_possible_truncation, clippy::cast_sign_loss, reason = "clamped")]
                let whole = scaled as u16;
                whole
            })
        };
        let (ax, ay, bx, by) = (part(a[0])?, part(a[1])?, part(b[0])?, part(b[1])?);
        Self::new(ax.min(bx), ay.min(by), ax.max(bx), ay.max(by))
    }

    /// The rectangle from `left`, `top` to `right`, `bottom` in
    /// ten-thousandths; `None` when it has no area or leaves the picture.
    #[must_use]
    pub fn new(left: u16, top: u16, right: u16, bottom: u16) -> Option<Self> {
        (left < right && top < bottom && right <= Self::WHOLE && bottom <= Self::WHOLE).then_some(Self {
            left,
            top,
            right,
            bottom,
        })
    }

    /// Left, top, right, bottom as fractions of the picture (0…1).
    #[must_use]
    pub fn fractions(self) -> [f32; 4] {
        [self.left, self.top, self.right, self.bottom].map(|v| f32::from(v) / f32::from(Self::WHOLE))
    }

    /// Left, top, right, bottom in ten-thousandths.
    #[must_use]
    pub const fn parts(self) -> [u16; 4] {
        [self.left, self.top, self.right, self.bottom]
    }

    /// The pixels it covers in a `width` × `height` picture: the first
    /// column and row, and one past the last (at least one pixel).
    #[must_use]
    pub fn pixels(self, width: u32, height: u32) -> [u32; 4] {
        let at = |part: u16, size: u32, up: bool| -> u32 {
            let whole = u64::from(part) * u64::from(size);
            let (q, r) = (whole / u64::from(Self::WHOLE), whole % u64::from(Self::WHOLE));
            u32::try_from(if up && r > 0 { q + 1 } else { q }).unwrap_or(size)
        };
        let (x0, y0) = (at(self.left, width, false), at(self.top, height, false));
        let (x1, y1) = (at(self.right, width, true), at(self.bottom, height, true));
        let x0 = x0.min(width.saturating_sub(1));
        let y0 = y0.min(height.saturating_sub(1));
        [
            x0,
            y0,
            x1.clamp(x0 + 1, width.max(x0 + 1)),
            y1.clamp(y0 + 1, height.max(y0 + 1)),
        ]
    }
}

/// Which pictures the denoiser cleans (see
/// `docs/reference/render-sampling.md`).
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Hash)]
pub enum Denoise {
    /// None, as in Grid4D 1.1.
    #[default]
    Off,
    /// Finished renders (each frame of an animation).
    Final,
    /// Finished renders and the Render View while it sharpens.
    FinalAndView,
}

impl Denoise {
    pub const ALL: [Self; 3] = [Self::Off, Self::Final, Self::FinalAndView];

    #[must_use]
    pub const fn label(self) -> &'static str {
        match self {
            Self::Off => "Off",
            Self::Final => "Final Picture",
            Self::FinalAndView => "Final and Render View",
        }
    }
}

/// How much noise adaptive sampling leaves in a pixel, relative to the
/// square root of its brightness: kept in thousandths
/// ([`Self::MIN`]…[`Self::MAX`]), so settings stay comparable and hashable.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub struct NoiseThreshold(u32);

impl NoiseThreshold {
    /// 0.001.
    pub const MIN: u32 = 1;
    /// 0.5.
    pub const MAX: u32 = 500;

    /// The threshold of `thousandths` / 1000, kept in range.
    #[must_use]
    pub const fn from_thousandths(thousandths: u32) -> Self {
        Self(if thousandths < Self::MIN {
            Self::MIN
        } else if thousandths > Self::MAX {
            Self::MAX
        } else {
            thousandths
        })
    }

    /// The threshold nearest `value`, kept in range (not finite: the default).
    #[must_use]
    pub fn from_f32(value: f32) -> Self {
        if !value.is_finite() {
            return Self::default();
        }
        let thousandths = (value * 1000.0).round().clamp(0.0, 1_000_000.0);
        // In range after the clamp: exact as a whole number.
        #[expect(
            clippy::cast_possible_truncation,
            clippy::cast_sign_loss,
            reason = "clamped whole number"
        )]
        let thousandths = thousandths as u32;
        Self::from_thousandths(thousandths)
    }

    #[must_use]
    pub const fn thousandths(self) -> u32 {
        self.0
    }

    #[must_use]
    pub fn get(self) -> f32 {
        f32::from(u16::try_from(self.0).unwrap_or(u16::MAX)) / 1000.0
    }
}

impl Default for NoiseThreshold {
    /// 0.01.
    fn default() -> Self {
        Self(10)
    }
}

/// A render pass: a piece of the picture for compositing.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum Pass {
    /// Coverage.
    Alpha,
    /// Distance from the camera along its axis (cm).
    Depth,
    /// The shading normal (world).
    Normal,
    /// The world position of the first hit (cm).
    Position,
    /// The surface's base colour.
    Albedo,
    /// Light given off by surfaces seen (and visible lights).
    Emission,
    /// The Sky or Environment seen directly.
    Background,
    DiffuseDirect,
    DiffuseIndirect,
    SpecularDirect,
    SpecularIndirect,
    /// Light through glass.
    Transmission,
    /// The object most of a pixel's samples met.
    ObjectId,
    /// Its material.
    MaterialId,
    /// One pass per light group in use, and Default.
    LightGroups,
}

impl Pass {
    pub const ALL: [Self; 15] = [
        Self::Alpha,
        Self::Depth,
        Self::Normal,
        Self::Position,
        Self::Albedo,
        Self::Emission,
        Self::Background,
        Self::DiffuseDirect,
        Self::DiffuseIndirect,
        Self::SpecularDirect,
        Self::SpecularIndirect,
        Self::Transmission,
        Self::ObjectId,
        Self::MaterialId,
        Self::LightGroups,
    ];

    /// The lighting passes, which add up to the picture.
    pub const LIGHTING: [Self; 7] = [
        Self::Emission,
        Self::Background,
        Self::DiffuseDirect,
        Self::DiffuseIndirect,
        Self::SpecularDirect,
        Self::SpecularIndirect,
        Self::Transmission,
    ];

    #[must_use]
    pub const fn label(self) -> &'static str {
        match self {
            Self::Alpha => "Alpha",
            Self::Depth => "Depth",
            Self::Normal => "Normal",
            Self::Position => "Position",
            Self::Albedo => "Albedo",
            Self::Emission => "Emission",
            Self::Background => "Background",
            Self::DiffuseDirect => "Diffuse Direct",
            Self::DiffuseIndirect => "Diffuse Indirect",
            Self::SpecularDirect => "Specular Direct",
            Self::SpecularIndirect => "Specular Indirect",
            Self::Transmission => "Transmission",
            Self::ObjectId => "Object ID",
            Self::MaterialId => "Material ID",
            Self::LightGroups => "Light Groups",
        }
    }

    /// Its name in files (OpenEXR layers, PNG file names, `.g4d`).
    #[must_use]
    pub const fn name(self) -> &'static str {
        match self {
            Self::Alpha => "Alpha",
            Self::Depth => "Depth",
            Self::Normal => "Normal",
            Self::Position => "Position",
            Self::Albedo => "Albedo",
            Self::Emission => "Emission",
            Self::Background => "Background",
            Self::DiffuseDirect => "DiffuseDirect",
            Self::DiffuseIndirect => "DiffuseIndirect",
            Self::SpecularDirect => "SpecularDirect",
            Self::SpecularIndirect => "SpecularIndirect",
            Self::Transmission => "Transmission",
            Self::ObjectId => "ObjectID",
            Self::MaterialId => "MaterialID",
            Self::LightGroups => "Group",
        }
    }

    const fn bit(self) -> u32 {
        1 << (self as u32)
    }
}

/// A set of passes.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Hash)]
pub struct Passes(u32);

impl Passes {
    /// No pass beyond the picture.
    pub const NONE: Self = Self(0);

    #[must_use]
    pub const fn contains(self, pass: Pass) -> bool {
        self.0 & pass.bit() != 0
    }

    pub const fn set(&mut self, pass: Pass, on: bool) {
        if on {
            self.0 |= pass.bit();
        } else {
            self.0 &= !pass.bit();
        }
    }

    #[must_use]
    pub const fn is_empty(self) -> bool {
        self.0 == 0
    }

    /// The passes in it, in [`Pass::ALL`]'s order.
    pub fn iter(self) -> impl Iterator<Item = Pass> {
        Pass::ALL.into_iter().filter(move |&p| self.contains(p))
    }
}

impl FromIterator<Pass> for Passes {
    fn from_iter<I: IntoIterator<Item = Pass>>(iter: I) -> Self {
        let mut passes = Self::NONE;
        for pass in iter {
            passes.set(pass, true);
        }
        passes
    }
}

/// How passes are saved with PNG pictures.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Hash)]
pub enum PngPasses {
    /// The picture only.
    #[default]
    BeautyOnly,
    /// Each pass beside it as `<name>_<pass>.png`.
    OneFilePerPass,
}

impl PngPasses {
    pub const ALL: [Self; 2] = [Self::BeautyOnly, Self::OneFilePerPass];

    #[must_use]
    pub const fn label(self) -> &'static str {
        match self {
            Self::BeautyOnly => "Picture Only",
            Self::OneFilePerPass => "One File per Pass",
        }
    }
}

impl Default for RenderSettings {
    fn default() -> Self {
        Self {
            width: 1280,
            height: 720,
            lock_ratio: false,
            frames: FrameRange::Current,
            frame_step: 1,
            samples: 16,
            bounces: 2,
            auto_light: true,
            save: true,
            output: String::new(),
            alpha: false,
            format: ImageFormat::Png,
            naming: FrameNaming::Name0000,
            clamp_indirect: true,
            emissive_lights: true,
            motion_blur: false,
            segments: 3,
            passes: Passes::NONE,
            png_passes: PngPasses::BeautyOnly,
            adaptive: false,
            min_samples: 16,
            noise_threshold: NoiseThreshold::default(),
            denoise: Denoise::Off,
            denoise_strength: 100,
            region: None,
            region_final: false,
            displacement_budget: 20,
            movie_quality: 75,
        }
    }
}

impl RenderSettings {
    pub const MAX_SIZE: u32 = 16_384;
    pub const MAX_SAMPLES: u32 = 4096;
    pub const MAX_BOUNCES: u32 = 64;
    pub const MAX_FRAME_STEP: u32 = 10_000;
    pub const MIN_SEGMENTS: u32 = 2;
    pub const MAX_SEGMENTS: u32 = 8;
    pub const MAX_DISPLACEMENT_BUDGET: u32 = 100;

    /// The settings a new document starts with: the defaults (what a file
    /// without these settings means) with Adaptive on and the final
    /// picture denoised.
    #[must_use]
    pub fn for_new_documents() -> Self {
        Self {
            adaptive: true,
            samples: 128,
            denoise: Denoise::Final,
            ..Self::default()
        }
    }

    /// The settings with every value in its range.
    #[must_use]
    pub fn validated(mut self) -> Self {
        self.width = self.width.clamp(1, Self::MAX_SIZE);
        self.height = self.height.clamp(1, Self::MAX_SIZE);
        self.frame_step = self.frame_step.clamp(1, Self::MAX_FRAME_STEP);
        self.samples = self.samples.clamp(1, Self::MAX_SAMPLES);
        self.bounces = self.bounces.min(Self::MAX_BOUNCES);
        self.segments = self.segments.clamp(Self::MIN_SEGMENTS, Self::MAX_SEGMENTS);
        self.min_samples = self.min_samples.clamp(1, Self::MAX_SAMPLES);
        self.noise_threshold = NoiseThreshold::from_thousandths(self.noise_threshold.thousandths());
        self.denoise_strength = self.denoise_strength.min(100);
        self.displacement_budget = self.displacement_budget.clamp(1, Self::MAX_DISPLACEMENT_BUDGET);
        self.movie_quality = self.movie_quality.clamp(1, 100);
        if let FrameRange::Manual { from, to } = &mut self.frames {
            *to = (*to).max(*from);
        }
        self
    }

    /// The first and last frame of the range for a document with `time`.
    #[must_use]
    pub fn frame_span(&self, time: &TimeState) -> RangeInclusive<i32> {
        match self.frames {
            FrameRange::Current => time.frame()..=time.frame(),
            FrameRange::All => time.start()..=time.end(),
            FrameRange::Manual { from, to } => from..=to.max(from),
        }
    }

    /// The frames to render, in order: the span, every [`Self::frame_step`]-th.
    pub fn frames(&self, time: &TimeState) -> impl Iterator<Item = i32> {
        let step = usize::try_from(self.frame_step.max(1)).unwrap_or(1);
        self.frame_span(time).step_by(step)
    }

    /// How many pictures [`Self::frames`] gives.
    #[must_use]
    pub fn frame_count(&self, time: &TimeState) -> u64 {
        let span = self.frame_span(time);
        let length = i64::from(*span.end()) - i64::from(*span.start());
        u64::try_from(length).map_or(1, |length| length / u64::from(self.frame_step.max(1)) + 1)
    }

    /// Whether the range gives several pictures, saved as numbered files.
    #[must_use]
    pub fn is_animation(&self, time: &TimeState) -> bool {
        self.frame_count(time) > 1
    }

    /// The file a single finished picture is saved to: [`Self::output_file`]
    /// without a frame number.
    #[must_use]
    pub fn output_path(&self, document: Option<&Path>) -> Option<PathBuf> {
        self.output_file(document, None)
    }

    /// The file a finished picture is saved to, for a document saved at
    /// `document` (`None`: not saved yet): File, with `frame`'s number by
    /// [`Self::naming`] for an animation's pictures (a movie is one file,
    /// without a number), and the [`Self::format`]'s extension (a typed one
    /// of any format, like `.png`, is replaced). `None` when Save is off, File is
    /// empty, or File is relative and the document has no folder yet.
    #[must_use]
    pub fn output_file(&self, document: Option<&Path>, frame: Option<i32>) -> Option<PathBuf> {
        let typed = self.output.trim();
        if !self.save || typed.is_empty() {
            return None;
        }
        // Rebuilt from its parts: `renders/shot` shows with the platform's separators.
        let typed: PathBuf = Path::new(typed).components().collect();
        let mut path = if typed.is_absolute() {
            typed
        } else {
            document?.parent()?.join(typed)
        };
        let typed_image = path.extension().is_some_and(|ext| {
            ImageFormat::ALL
                .iter()
                .any(|format| ext.eq_ignore_ascii_case(format.extension()))
        });
        if typed_image {
            path.set_extension("");
        }
        let mut name = path.into_os_string();
        if let Some(frame) = frame.filter(|_| !self.format.is_movie()) {
            name.push(self.naming.number(frame));
        }
        name.push(".");
        name.push(self.format.extension());
        Some(PathBuf::from(name))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_movie_is_one_file_without_a_frame_number() {
        let mut settings = RenderSettings {
            output: "out/shot.png".into(),
            format: ImageFormat::Mp4,
            ..RenderSettings::default()
        };
        let document = Path::new("folder/scene.g4d");
        let file = settings.output_file(Some(document), Some(7)).unwrap();
        assert!(file.ends_with("out/shot.mp4"), "{}", file.display());
        settings.output = "out/shot.MOV".into();
        assert!(
            settings
                .output_file(Some(document), Some(7))
                .unwrap()
                .ends_with("shot.mp4")
        );
        settings.format = ImageFormat::Mov;
        assert!(
            settings
                .output_file(Some(document), None)
                .unwrap()
                .ends_with("shot.mov")
        );
        assert_eq!(ImageFormat::ALL.map(ImageFormat::is_movie), [false, false, true, true]);
        settings.movie_quality = 0;
        assert_eq!(settings.clone().validated().movie_quality, 1);
        settings.movie_quality = 900;
        assert_eq!(settings.validated().movie_quality, 100);
    }

    #[test]
    fn a_region_is_kept_inside_the_picture_and_covers_its_pixels() {
        let region = RenderRegion::from_fractions([0.75, 0.5], [0.25, 0.1]).unwrap();
        assert_eq!(region.parts(), [2500, 1000, 7500, 5000]);
        assert_eq!(region.pixels(100, 50), [25, 5, 75, 25]);
        // Partly covered pixels are in; at least one pixel.
        assert_eq!(region.pixels(3, 3), [0, 0, 3, 2]);
        let thin = RenderRegion::new(5000, 5000, 5001, 5001).unwrap();
        assert_eq!(thin.pixels(10, 10), [5, 5, 6, 6]);
        assert!(
            RenderRegion::from_fractions([0.3, 0.2], [0.3, 0.9]).is_none(),
            "no area"
        );
        assert!(RenderRegion::from_fractions([f32::NAN, 0.0], [1.0, 1.0]).is_none());
        let outside = RenderRegion::from_fractions([-1.0, -1.0], [2.0, 2.0]).unwrap();
        assert_eq!(outside.pixels(8, 4), [0, 0, 8, 4]);
    }

    #[test]
    fn validation_clamps_every_value() {
        let settings = RenderSettings {
            width: 0,
            height: 99_999,
            frame_step: 0,
            samples: 100_000,
            bounces: 1000,
            frames: FrameRange::Manual { from: 10, to: 3 },
            ..RenderSettings::default()
        }
        .validated();
        assert_eq!((settings.width, settings.height), (1, RenderSettings::MAX_SIZE));
        assert_eq!(settings.frame_step, 1);
        assert_eq!(settings.samples, RenderSettings::MAX_SAMPLES);
        assert_eq!(settings.bounces, RenderSettings::MAX_BOUNCES);
        assert_eq!(settings.frames, FrameRange::Manual { from: 10, to: 10 });
        assert_eq!(RenderSettings::default().validated(), RenderSettings::default());
    }

    #[test]
    fn frames_follow_the_range_and_step() {
        let mut time = TimeState::default();
        time.set_range(0, 90);
        time.set_frame(12);
        let mut settings = RenderSettings::default();
        assert_eq!(settings.frames(&time).collect::<Vec<_>>(), [12]);
        assert_eq!(settings.frame_count(&time), 1);

        settings.frames = FrameRange::All;
        assert_eq!(settings.frame_count(&time), 91);
        settings.frame_step = 10;
        assert_eq!(
            settings.frames(&time).collect::<Vec<_>>(),
            [0, 10, 20, 30, 40, 50, 60, 70, 80, 90]
        );
        assert_eq!(settings.frame_count(&time), 10);

        settings.frames = FrameRange::Manual { from: -5, to: 7 };
        settings.frame_step = 4;
        assert_eq!(settings.frames(&time).collect::<Vec<_>>(), [-5, -1, 3, 7]);
        assert_eq!(settings.frame_count(&time), 4);
    }

    #[test]
    fn presets_change_the_size_and_the_sampling_only() {
        let settings = RenderSettings {
            width: 1080,
            height: 1920,
            frames: FrameRange::All,
            bounces: 7,
            format: ImageFormat::Mp4,
            output: "film".to_owned(),
            motion_blur: true,
            denoise: Denoise::Off,
            ..RenderSettings::default()
        };
        for preset in RenderPreset::ALL {
            let applied = preset.applied(&settings);
            assert_eq!(applied, applied.clone().validated(), "{preset:?}");
            let back = RenderSettings {
                width: settings.width,
                height: settings.height,
                samples: settings.samples,
                min_samples: settings.min_samples,
                noise_threshold: settings.noise_threshold,
                adaptive: settings.adaptive,
                denoise: settings.denoise,
                ..applied
            };
            assert_eq!(back, settings, "{preset:?}");
        }
        let test = |width, height| {
            let settings = RenderSettings {
                width,
                height,
                ..RenderSettings::default()
            };
            let applied = RenderPreset::QuickTest.applied(&settings);
            (applied.width, applied.height)
        };
        assert_eq!(test(1080, 1920), (360, 640));
        assert_eq!(test(1920, 1080), (640, 360));
        assert_eq!(test(1000, 1000), (640, 640));
        assert_eq!(test(2048, 858), (640, 268));
        assert_eq!(test(16_384, 1), (640, 2));
        assert_eq!(test(320, 181), (320, 181), "small already");
    }

    #[test]
    fn output_paths_resolve_against_the_document() {
        let document = Path::new("/projects/shot/scene.g4d");
        let mut settings = RenderSettings::default();
        assert_eq!(settings.output_path(Some(document)), None, "empty: nowhere");

        settings.output = "render".to_owned();
        assert_eq!(
            settings.output_path(Some(document)),
            Some(PathBuf::from("/projects/shot/render.png"))
        );
        assert_eq!(settings.output_path(None), None, "relative needs a saved document");

        settings.output = "out/final.PNG".to_owned();
        assert_eq!(
            settings.output_path(Some(document)),
            Some(PathBuf::from("/projects/shot/out/final.png")),
            "a typed image extension gives way to the format's"
        );
        settings.output = "take.v2".to_owned();
        assert_eq!(
            settings.output_path(Some(document)),
            Some(PathBuf::from("/projects/shot/take.v2.png")),
            "appended, not replaced"
        );

        let absolute = std::env::temp_dir().join("still");
        settings.output = absolute.to_string_lossy().into_owned();
        assert_eq!(settings.output_path(None), Some(absolute.with_extension("png")));

        settings.save = false;
        assert_eq!(settings.output_path(None), None, "Save off");
    }

    #[test]
    fn animations_are_numbered_files() {
        let document = Path::new("/projects/shot/scene.g4d");
        let mut settings = RenderSettings {
            output: "renders/shot.png".to_owned(),
            ..RenderSettings::default()
        };
        let file = |settings: &RenderSettings, frame| settings.output_file(Some(document), frame).unwrap();
        assert_eq!(
            file(&settings, Some(12)),
            PathBuf::from("/projects/shot/renders/shot0012.png")
        );
        assert_eq!(file(&settings, None), PathBuf::from("/projects/shot/renders/shot.png"));
        settings.naming = FrameNaming::NameDot0000;
        settings.format = ImageFormat::Exr;
        assert_eq!(
            file(&settings, Some(12345)),
            PathBuf::from("/projects/shot/renders/shot.12345.exr")
        );
        settings.naming = FrameNaming::NameUnderscore0000;
        assert_eq!(
            file(&settings, Some(-3)),
            PathBuf::from("/projects/shot/renders/shot_-0003.exr")
        );

        let mut time = TimeState::default();
        time.set_range(0, 90);
        assert!(!settings.is_animation(&time), "the current frame");
        settings.frames = FrameRange::Manual { from: 10, to: 10 };
        assert!(!settings.is_animation(&time), "a range of one frame");
        settings.frames = FrameRange::All;
        assert!(settings.is_animation(&time));
    }
}
