//! Sound files (see `docs/reference/animation-sound.md`): decoded whole into
//! 16-bit stereo, with the peaks a waveform is drawn from, and heard at any
//! rate through a [`Resampler`].
//!
//! Sizes a file claims are never trusted: what is decoded is counted as it
//! comes, up to [`MAX_SOUND_FRAMES`].

use std::{f64::consts::PI, io::Cursor, sync::Arc};

use symphonia::core::{
    audio::{Channels, Position},
    codecs::audio::AudioDecoderOptions,
    errors::Error,
    formats::{FormatOptions, TrackType, probe::Hint},
    io::MediaSourceStream,
    meta::MetadataOptions,
};

use crate::IoError;

/// The extensions of the sounds Grid4D reads.
pub const SOUND_EXTENSIONS: [&str; 9] = ["wav", "wave", "aif", "aiff", "aifc", "mp3", "flac", "ogg", "oga"];

/// The longest sound, in samples per channel (about 35 minutes at 48 kHz).
pub const MAX_SOUND_FRAMES: usize = 100_000_000;
/// The largest sound file.
pub const MAX_SOUND_BYTES: u64 = 1 << 30;
/// The sample rates a sound can have.
const RATES: std::ops::RangeInclusive<u32> = 1_000..=768_000;

/// `true` if `extension` (without the dot) names a sound Grid4D reads.
#[must_use]
pub fn is_sound_extension(extension: &str) -> bool {
    SOUND_EXTENSIONS.iter().any(|e| extension.eq_ignore_ascii_case(e))
}

/// A decoded sound: left and right, 16 bits each.
#[derive(Clone, PartialEq)]
pub struct SoundData {
    rate: u32,
    samples: Vec<[i16; 2]>,
    /// The lowest and highest value of each block of [`BLOCK`] samples, then
    /// of [`GROUP`] blocks of the level before, and so on.
    peaks: Vec<Vec<[i16; 2]>>,
}

/// Samples in a block of the finest level of peaks.
const BLOCK: usize = 64;
/// Blocks that make one of the next level.
const GROUP: usize = 4;

impl std::fmt::Debug for SoundData {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("SoundData")
            .field("rate", &self.rate)
            .field("samples", &self.samples.len())
            .finish_non_exhaustive()
    }
}

impl SoundData {
    /// A sound of `samples` (left, right) at `rate` a second.
    #[must_use]
    pub fn new(rate: u32, samples: Vec<[i16; 2]>) -> Self {
        let rate = rate.clamp(*RATES.start(), *RATES.end());
        let widen = |a: [i16; 2], b: [i16; 2]| [a[0].min(b[0]), a[1].max(b[1])];
        let mut level: Vec<[i16; 2]> = samples
            .chunks(BLOCK)
            .map(|block| {
                block
                    .iter()
                    .map(|&[l, r]| [l.min(r), l.max(r)])
                    .fold([i16::MAX, i16::MIN], widen)
            })
            .collect();
        let mut peaks = Vec::new();
        while level.len() > 1 {
            let next = level
                .chunks(GROUP)
                .map(|group| group.iter().copied().fold([i16::MAX, i16::MIN], widen))
                .collect();
            peaks.push(std::mem::replace(&mut level, next));
        }
        peaks.push(level);
        Self { rate, samples, peaks }
    }

    /// Samples a second.
    #[must_use]
    pub fn rate(&self) -> u32 {
        self.rate
    }

    /// Left and right, one pair after another.
    #[must_use]
    pub fn samples(&self) -> &[[i16; 2]] {
        &self.samples
    }

    /// How long the sound is.
    #[must_use]
    pub fn seconds(&self) -> f64 {
        self.samples.len() as f64 / f64::from(self.rate)
    }

    /// The lowest and highest value from second `from` to `to`, of both
    /// channels; `None` outside the sound. Reads a few blocks however long
    /// the span is, so a waveform costs the same at every zoom.
    #[must_use]
    pub fn peak(&self, from: f64, to: f64) -> Option<[i16; 2]> {
        let index = |seconds: f64| {
            #[expect(
                clippy::cast_possible_truncation,
                clippy::cast_sign_loss,
                reason = "clamped to the sound's samples"
            )]
            let index = (seconds * f64::from(self.rate)).clamp(0.0, self.samples.len() as f64) as usize;
            index
        };
        if to < 0.0 || from >= self.seconds() {
            return None;
        }
        let start = index(from).min(self.samples.len().saturating_sub(1));
        let end = index(to).clamp(start + 1, self.samples.len().max(start + 1));
        let mut out = [i16::MAX, i16::MIN];
        let mut add = |[low, high]: [i16; 2]| out = [out[0].min(low), out[1].max(high)];
        // The coarsest level whose blocks are still finer than the span.
        let mut size = BLOCK;
        let mut chosen = None;
        for level in &self.peaks {
            if size * 2 > end - start {
                break;
            }
            chosen = Some((level, size));
            size *= GROUP;
        }
        match chosen {
            Some((level, size)) => level
                .get(start / size..end.div_ceil(size))?
                .iter()
                .for_each(|&p| add(p)),
            None => self
                .samples
                .get(start..end)?
                .iter()
                .for_each(|&[l, r]| add([l.min(r), l.max(r)])),
        }
        Some(out)
    }
}

/// Decodes a sound file: WAV, AIFF, MP3, FLAC or Ogg Vorbis. `extension` is a
/// hint; the bytes decide. A file cut short gives what it holds.
pub fn decode_sound(bytes: &Arc<[u8]>, extension: &str) -> Result<SoundData, IoError> {
    // A damaged file can make the decoders panic (found by our tests: a WAV
    // whose sizes multiply past the largest number); that is an error too.
    std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| decode(bytes, extension)))
        .unwrap_or_else(|_| Err(IoError::Invalid("the sound is damaged".into())))
}

fn decode(bytes: &Arc<[u8]>, extension: &str) -> Result<SoundData, IoError> {
    let unreadable = |err: Error| IoError::Invalid(format!("the sound cannot be read: {err}"));
    let stream = MediaSourceStream::new(Box::new(Cursor::new(Arc::clone(bytes))), Default::default());
    let mut hint = Hint::new();
    if is_sound_extension(extension) {
        hint.with_extension(&extension.to_ascii_lowercase());
    }
    let mut format = symphonia::default::get_probe()
        .probe(&hint, stream, FormatOptions::default(), MetadataOptions::default())
        .map_err(unreadable)?;
    let silent = || IoError::Invalid("the file holds no sound".into());
    let track = format.default_track(TrackType::Audio).ok_or_else(silent)?;
    let id = track.id;
    let parameters = track
        .codec_params
        .as_ref()
        .and_then(|parameters| parameters.audio())
        .ok_or_else(silent)?;
    let mut decoder = symphonia::default::get_codecs()
        .make_audio_decoder(parameters, &AudioDecoderOptions::default())
        .map_err(unreadable)?;

    let mut rate = None;
    let mut samples: Vec<[i16; 2]> = Vec::new();
    let mut buffer: Vec<f32> = Vec::new();
    // The end, or whatever cannot be read further, ends the sound.
    while let Ok(Some(packet)) = format.next_packet() {
        if packet.track_id != id {
            continue;
        }
        let decoded = match decoder.decode(&packet) {
            Ok(decoded) => decoded,
            // A damaged part is skipped.
            Err(Error::DecodeError(_) | Error::IoError(_)) => continue,
            Err(_) => break,
        };
        let spec = decoded.spec();
        // A stream that changes its rate ends there.
        if *rate.get_or_insert(spec.rate()) != spec.rate() {
            break;
        }
        if !RATES.contains(&spec.rate()) {
            return Err(IoError::Invalid(format!(
                "{} samples a second are not supported",
                spec.rate()
            )));
        }
        let weights = mix(spec.channels());
        if weights.is_empty() {
            return Err(silent());
        }
        decoded.copy_to_vec_interleaved(&mut buffer);
        for frame in buffer.chunks_exact(weights.len()) {
            let mut sides = [0.0f32; 2];
            for (value, weight) in frame.iter().zip(&weights) {
                sides[0] += value * weight[0];
                sides[1] += value * weight[1];
            }
            samples.push(sides.map(to_i16));
        }
        if samples.len() > MAX_SOUND_FRAMES {
            return Err(IoError::Invalid("the sound is too long".into()));
        }
    }
    match rate {
        Some(rate) if !samples.is_empty() => {
            samples.shrink_to_fit();
            Ok(SoundData::new(rate, samples))
        }
        _ => Err(silent()),
    }
}

/// A value from −1 to 1 as 16 bits; louder ones are cut off. A value that
/// was 16 bits before is the same again.
fn to_i16(value: f32) -> i16 {
    #[expect(clippy::cast_possible_truncation, reason = "clamped; not a number becomes 0")]
    let value = (value * 32_768.0).round().clamp(-32_768.0, 32_767.0) as i16;
    value
}

/// How much of each channel the left and right side get.
fn mix(channels: &Channels) -> Vec<[f32; 2]> {
    /// What both sides share is heard at half the power on each.
    const SHARED: f32 = std::f32::consts::FRAC_1_SQRT_2;
    let count = channels.count();
    match count {
        1 => return vec![[1.0, 1.0]],
        2 => return vec![[1.0, 0.0], [0.0, 1.0]],
        _ => {}
    }
    let left = Position::REAR_LEFT
        | Position::FRONT_LEFT_CENTER
        | Position::SIDE_LEFT
        | Position::TOP_FRONT_LEFT
        | Position::TOP_REAR_LEFT;
    let right = Position::REAR_RIGHT
        | Position::FRONT_RIGHT_CENTER
        | Position::SIDE_RIGHT
        | Position::TOP_FRONT_RIGHT
        | Position::TOP_REAR_RIGHT;
    let mut weights: Vec<[f32; 2]> = match channels {
        Channels::Positioned(positions) => positions
            .iter()
            .map(|p| {
                if p == Position::FRONT_LEFT {
                    [1.0, 0.0]
                } else if p == Position::FRONT_RIGHT {
                    [0.0, 1.0]
                } else if left.contains(p) {
                    [SHARED, 0.0]
                } else if right.contains(p) {
                    [0.0, SHARED]
                } else if p == Position::LFE1 || p == Position::LFE2 {
                    [0.0, 0.0]
                } else {
                    [SHARED, SHARED]
                }
            })
            .collect(),
        // Without places: alternately left and right.
        _ => (0..count)
            .map(|i| if i % 2 == 0 { [1.0, 0.0] } else { [0.0, 1.0] })
            .collect(),
    };
    // Never louder than the loudest channels together can be.
    let sum = |side: usize| weights.iter().map(|w| w[side]).sum::<f32>();
    let most = sum(0).max(sum(1)).max(1.0);
    for weight in &mut weights {
        *weight = weight.map(|w| w / most);
    }
    weights
}

/// Reads a sound at another rate than its own: a windowed sinc filter, its
/// weights worked out once.
#[derive(Clone, Debug)]
pub struct Resampler {
    /// Samples of the sound per sample asked for.
    step: f64,
    /// Samples each side of a place that count; 0: the rates are equal.
    reach: usize,
    /// For [`PHASES`] + 1 places between two samples, the weights of the
    /// `2 × reach` samples around.
    weights: Vec<f32>,
}

const PHASES: usize = 256;

impl Resampler {
    /// From a sound's rate to `to`.
    #[must_use]
    pub fn new(from: u32, to: u32) -> Self {
        /// Zero crossings each side.
        const CROSSINGS: f64 = 16.0;
        let step = f64::from(from.max(1)) / f64::from(to.max(1));
        if from == to {
            return Self {
                step,
                reach: 0,
                weights: Vec::new(),
            };
        }
        // Pitches the slower rate cannot hold are left out.
        let cutoff = 0.95 / step.max(1.0);
        #[expect(
            clippy::cast_possible_truncation,
            clippy::cast_sign_loss,
            reason = "a small positive count"
        )]
        let reach = (CROSSINGS / cutoff).ceil() as usize;
        let mut weights = Vec::with_capacity((PHASES + 1) * reach * 2);
        for phase in 0..=PHASES {
            let fraction = phase as f64 / PHASES as f64;
            let row = weights.len();
            for i in 0..reach * 2 {
                let x = i as f64 - (reach as f64 - 1.0) - fraction;
                let sinc = if x.abs() < 1e-9 {
                    1.0
                } else {
                    (PI * x * cutoff).sin() / (PI * x * cutoff)
                };
                // Blackman's window.
                let t = (x / reach as f64).clamp(-1.0, 1.0) * PI;
                let window = 0.42 + 0.5 * t.cos() + 0.08 * (2.0 * t).cos();
                #[expect(clippy::cast_possible_truncation, reason = "a weight")]
                weights.push((sinc * window) as f32);
            }
            // Each row adds up to 1, so silence and steady values stay.
            let sum: f32 = weights[row..].iter().sum();
            weights[row..].iter_mut().for_each(|w| *w /= sum);
        }
        Self { step, reach, weights }
    }

    /// Samples of the sound per sample asked for.
    #[must_use]
    pub fn step(&self) -> f64 {
        self.step
    }

    /// The sound at `position` (in its own samples), −1 to 1; silent before
    /// its beginning and after its end.
    #[must_use]
    pub fn at(&self, samples: &[[i16; 2]], position: f64) -> [f32; 2] {
        let value = |index: i64| {
            usize::try_from(index)
                .ok()
                .and_then(|i| samples.get(i))
                .map_or([0.0; 2], |s| s.map(|v| f32::from(v) / 32_768.0))
        };
        let reach = i64::try_from(self.reach).unwrap_or(0);
        let margin = self.reach as f64 + 1.0;
        if !position.is_finite() || position < -margin || position > samples.len() as f64 + margin {
            return [0.0; 2];
        }
        #[expect(clippy::cast_possible_truncation, reason = "within the sound")]
        let (nearest, base) = (position.round() as i64, position.floor() as i64);
        if self.reach == 0 {
            return value(nearest);
        }
        let place = (position - base as f64) * PHASES as f64;
        #[expect(
            clippy::cast_possible_truncation,
            clippy::cast_sign_loss,
            reason = "from 0 to PHASES"
        )]
        let phase = (place as usize).min(PHASES - 1);
        #[expect(clippy::cast_possible_truncation, reason = "from 0 to 1")]
        let blend = (place - phase as f64) as f32;
        let width = self.reach * 2;
        let (low, high) = (&self.weights[phase * width..], &self.weights[(phase + 1) * width..]);
        let mut sides = [0.0f32; 2];
        for (i, (a, b)) in (0i64..).zip(low.iter().zip(high).take(width)) {
            let weight = a + (b - a) * blend;
            let sample = value(base - reach + 1 + i);
            sides[0] += sample[0] * weight;
            sides[1] += sample[1] * weight;
        }
        sides
    }

    /// [`Self::at`] at `gain`, as 16 bits.
    #[must_use]
    pub(crate) fn at_16(&self, samples: &[[i16; 2]], position: f64, gain: f32) -> [i16; 2] {
        self.at(samples, position).map(|v| to_i16(v * gain))
    }
}

#[cfg(test)]
pub(crate) mod tests {
    use super::*;

    /// `seconds` of a tone, louder on the left.
    pub(crate) fn tone(rate: u32, pitch: f64, seconds: f64) -> Vec<[i16; 2]> {
        let count = (f64::from(rate) * seconds) as usize;
        (0..count)
            .map(|i| {
                let wave = (2.0 * PI * pitch * i as f64 / f64::from(rate)).sin();
                [(wave * 20_000.0) as i16, (wave * 5_000.0) as i16]
            })
            .collect()
    }

    /// A WAV file of 16-bit values, `channels` interleaved.
    pub(crate) fn wav(rate: u32, channels: u16, values: &[i16]) -> Arc<[u8]> {
        let data: Vec<u8> = values.iter().flat_map(|v| v.to_le_bytes()).collect();
        let length = u32::try_from(data.len()).unwrap();
        let mut file = Vec::new();
        file.extend(b"RIFF");
        file.extend((36 + length).to_le_bytes());
        file.extend(b"WAVEfmt ");
        file.extend(16u32.to_le_bytes());
        file.extend(1u16.to_le_bytes());
        file.extend(channels.to_le_bytes());
        file.extend(rate.to_le_bytes());
        file.extend((rate * u32::from(channels) * 2).to_le_bytes());
        file.extend((channels * 2).to_le_bytes());
        file.extend(16u16.to_le_bytes());
        file.extend(b"data");
        file.extend(length.to_le_bytes());
        file.extend(data);
        file.into()
    }

    /// An AIFF file of 16-bit stereo at 44 100 a second.
    fn aiff(samples: &[[i16; 2]]) -> Arc<[u8]> {
        let data: Vec<u8> = samples.iter().flatten().flat_map(|v| v.to_be_bytes()).collect();
        let length = u32::try_from(data.len()).unwrap();
        let mut file = Vec::new();
        file.extend(b"FORM");
        file.extend((46 + length).to_be_bytes());
        file.extend(b"AIFFCOMM");
        file.extend(18u32.to_be_bytes());
        file.extend(2u16.to_be_bytes());
        file.extend(u32::try_from(samples.len()).unwrap().to_be_bytes());
        file.extend(16u16.to_be_bytes());
        // 44 100 as an 80-bit number.
        file.extend([0x40, 0x0E, 0xAC, 0x44, 0, 0, 0, 0, 0, 0]);
        file.extend(b"SSND");
        file.extend((8 + length).to_be_bytes());
        file.extend([0; 8]);
        file.extend(data);
        file.into()
    }

    #[test]
    fn sixteen_bit_files_decode_exactly() {
        let mut samples = tone(44_100, 440.0, 0.25);
        samples[3] = [i16::MIN, i16::MAX];
        let flat: Vec<i16> = samples.iter().flatten().copied().collect();
        for (bytes, extension) in [
            (wav(44_100, 2, &flat), "wav"),
            (wav(44_100, 2, &flat), "WAV"),
            (wav(44_100, 2, &flat), ""),
            (aiff(&samples), "aiff"),
        ] {
            let sound = decode_sound(&bytes, extension).unwrap();
            assert_eq!(sound.rate(), 44_100);
            assert!(sound.samples() == samples, "{extension}");
            assert!((sound.seconds() - 0.25).abs() < 1e-4);
        }
    }

    #[test]
    fn mono_is_on_both_sides_and_many_channels_become_two() {
        let mono = decode_sound(&wav(8_000, 1, &[100, -200, 300]), "wav").unwrap();
        assert_eq!(mono.samples(), [[100, 100], [-200, -200], [300, 300]]);
        // Three channels: left, right, centre.
        let three = decode_sound(&wav(8_000, 3, &[0, 0, 10_000, 10_000, 0, 0]), "wav").unwrap();
        let [centre, left] = three.samples() else {
            panic!("two samples")
        };
        assert_eq!(centre[0], centre[1]);
        assert!(
            centre[0] > 3_000 && left[0] > 5_000 && left[1] == 0,
            "{centre:?} {left:?}"
        );
    }

    #[test]
    fn what_is_no_sound_is_an_error_and_a_cut_file_gives_what_it_holds() {
        for bytes in [&b""[..], b"RIFF", b"not a sound at all, just text", &[0xFF; 4096]] {
            for extension in SOUND_EXTENSIONS {
                assert!(decode_sound(&bytes.into(), extension).is_err(), "{extension}");
            }
        }
        let flat: Vec<i16> = tone(8_000, 300.0, 1.0).into_iter().flatten().collect();
        let whole = wav(8_000, 2, &flat);
        let half: Arc<[u8]> = whole[..whole.len() / 2].into();
        let sound = decode_sound(&half, "wav").unwrap();
        assert!((0.2..=0.51).contains(&sound.seconds()), "{}", sound.seconds());
        // No samples.
        assert!(decode_sound(&wav(8_000, 2, &[]), "wav").is_err());
    }

    #[test]
    fn peaks_match_the_samples_at_every_width() {
        let samples: Vec<[i16; 2]> = (0..100_000i32)
            .map(|i| {
                let v = (i.wrapping_mul(7919) % 30_011) as i16;
                [v, -v / 2]
            })
            .collect();
        let sound = SoundData::new(1_000, samples.clone());
        for (from, to) in [(0.0, 100.0), (3.25, 3.251), (3.0, 3.4), (10.0, 55.5), (99.9, 200.0)] {
            let [low, high] = sound.peak(from, to).unwrap();
            let (a, b) = ((from * 1000.0) as usize, ((to * 1000.0) as usize).min(100_000));
            let exact = |range: std::ops::Range<usize>| {
                let part = samples[range].iter().flatten();
                (*part.clone().min().unwrap(), *part.max().unwrap())
            };
            let (least, most) = exact(a..b.max(a + 1));
            assert!(low <= least && high >= most, "covers {from}–{to}");
            // At most a block more at each end.
            let slack = ((b - a) / 2 + 1).max(1);
            let (least, most) = exact(a.saturating_sub(slack)..(b + slack).min(100_000));
            assert!(low >= least && high <= most, "no more than near {from}–{to}");
        }
        assert_eq!(sound.peak(-2.0, -1.0), None);
        assert_eq!(sound.peak(100.0, 101.0), None);
        assert!(sound.peak(-1.0, 0.5).is_some());
        assert_eq!(SoundData::new(1_000, Vec::new()).peak(0.0, 1.0), None);
    }

    #[test]
    fn resampling_keeps_the_tone_and_drops_what_does_not_fit() {
        for (from, to) in [(44_100, 48_000), (48_000, 44_100), (96_000, 48_000), (8_000, 48_000)] {
            let resampler = Resampler::new(from, to);
            let sound = tone(from, 1_000.0, 0.5);
            // The same wave, to a few thousandths.
            for i in to / 8..to * 3 / 8 {
                let value = resampler.at(&sound, f64::from(i) * resampler.step());
                let t = f64::from(i) / f64::from(to);
                let wave = (2.0 * PI * 1_000.0 * t).sin() * 20_000.0 / 32_768.0;
                assert!((f64::from(value[0]) - wave).abs() < 2e-3, "{from} → {to} at {i}");
            }
        }
        // 30 kHz cannot be held at 48 000 a second.
        let resampler = Resampler::new(96_000, 48_000);
        let sound = tone(96_000, 30_000.0, 0.5);
        for i in 4_000..16_000 {
            let value = resampler.at(&sound, f64::from(i) * 2.0);
            assert!(value[0].abs() < 2e-3, "{value:?} at {i}");
        }
    }

    #[test]
    fn equal_rates_copy_and_outside_is_silent() {
        let resampler = Resampler::new(48_000, 48_000);
        let sound = [[100, -100], [i16::MAX, i16::MIN]];
        assert_eq!(resampler.at_16(&sound, 0.0, 1.0), [100, -100]);
        assert_eq!(resampler.at_16(&sound, 1.0, 1.0), [i16::MAX, i16::MIN]);
        assert_eq!(resampler.at_16(&sound, 1.0, 2.0), [i16::MAX, i16::MIN], "cut off");
        assert_eq!(resampler.at_16(&sound, 0.0, 0.5), [50, -50]);
        for position in [-1.0, 2.0, 1e12, -1e12, f64::NAN] {
            assert_eq!(resampler.at_16(&sound, position, 1.0), [0, 0]);
        }
        let other = Resampler::new(44_100, 48_000);
        for position in [-40.0, 60.0, f64::INFINITY] {
            assert_eq!(other.at_16(&sound, position, 1.0), [0, 0]);
        }
    }

    #[test]
    fn damaged_files_never_panic() {
        let flat: Vec<i16> = tone(8_000, 300.0, 0.1).into_iter().flatten().collect();
        let samples: Vec<[i16; 2]> = tone(48_000, 300.0, 0.3);
        let files = [
            (wav(8_000, 2, &flat), "wav"),
            (aiff(&samples), "aiff"),
            (crate::flac::file(&samples).into(), "flac"),
        ];
        let mut state = 0x9E37_79B9u32;
        let mut next = || {
            state ^= state << 13;
            state ^= state >> 17;
            state ^= state << 5;
            state as usize
        };
        for (file, extension) in files {
            for _ in 0..150 {
                let mut bytes = file.to_vec();
                for _ in 0..=next() % 4 {
                    // Mostly in the headers.
                    let at = next() % if next() % 2 == 0 { 64 } else { bytes.len() };
                    bytes[at] = u8::try_from(next() % 256).unwrap();
                }
                bytes.truncate(next() % bytes.len() + 1);
                let _ = decode_sound(&bytes.into(), extension);
            }
        }
    }
}
