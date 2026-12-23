//! The document's sound (see `docs/reference/animation-sound.md`): one file,
//! linked or embedded, that begins at a frame. Decoding and playing happen
//! elsewhere (`grid4d-io`, the interface), never here.

use crate::TextureSource;

/// A sound playing along the animation.
#[derive(Clone, Debug, PartialEq)]
pub struct Sound {
    /// The sound file, beside the document or inside it (as a texture's).
    pub source: TextureSource,
    /// The frame at which the sound begins; a negative one skips its beginning.
    pub start: i32,
    /// Percent, 0 – [`Self::MAX_VOLUME`].
    pub volume: u32,
}

impl Sound {
    /// The loudest a sound can be set, in percent.
    pub const MAX_VOLUME: u32 = 200;
    /// The furthest a sound may begin from frame 0, either way.
    pub const MAX_START: i32 = 1_000_000;

    /// `source` from frame 0, as loud as it is.
    #[must_use]
    pub fn new(source: TextureSource) -> Self {
        Self {
            source,
            start: 0,
            volume: 100,
        }
    }

    /// These settings with every value in its range.
    #[must_use]
    pub fn validated(self) -> Self {
        Self {
            start: self.start.clamp(-Self::MAX_START, Self::MAX_START),
            volume: self.volume.min(Self::MAX_VOLUME),
            ..self
        }
    }

    /// The volume as a factor (1 = as recorded).
    #[must_use]
    pub fn gain(&self) -> f32 {
        f32::from(u16::try_from(self.volume.min(Self::MAX_VOLUME)).unwrap_or(100)) / 100.0
    }

    /// The seconds into the sound heard at `frame` (negative: not begun).
    #[must_use]
    pub fn seconds_at(&self, frame: f64, fps: u32) -> f64 {
        (frame - f64::from(self.start)) / f64::from(fps.max(1))
    }

    /// The frame at which `seconds` of the sound are over.
    #[must_use]
    pub fn frame_at(&self, seconds: f64, fps: u32) -> f64 {
        f64::from(self.start) + seconds * f64::from(fps.max(1))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn frames_and_seconds_agree() {
        let mut sound = Sound::new(TextureSource::Linked("beat.wav".into()));
        assert_eq!((sound.start, sound.volume), (0, 100));
        sound.start = 30;
        assert!((sound.seconds_at(45.0, 30) - 0.5).abs() < 1e-12);
        assert!((sound.seconds_at(0.0, 30) + 1.0).abs() < 1e-12, "not begun");
        assert!((sound.frame_at(0.5, 30) - 45.0).abs() < 1e-12);
        sound.volume = 900;
        sound.start = i32::MIN;
        let sound = sound.validated();
        assert_eq!((sound.start, sound.volume), (-Sound::MAX_START, 200));
        assert!((sound.gain() - 2.0).abs() < 1e-6);
    }
}
