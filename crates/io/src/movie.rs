//! Movie files: pictures one after another in a single file (see
//! `docs/reference/render-movie.md`).
//!
//! * **MP4** with AV1 video, encoded by `rav1e` — small, for watching;
//! * **MOV** with Motion JPEG video — every frame a picture of its own, for
//!   editing.
//!
//! Both containers are the same family of nested boxes (a 32-bit size, a
//! four-letter name, the content), written here from the published
//! descriptions of the ISO base media file format, its AV1 and FLAC bindings
//! and the QuickTime file format. The video goes first, as it is encoded, with
//! the sound a second at a time between (FLAC in an MP4, plain samples in a
//! MOV; see `docs/reference/animation-sound.md`); the index
//! (`moov`) follows when the movie is finished. Until then the file has a
//! temporary name beside its own, so a movie that exists is complete.

use std::{
    fs,
    io::{self, BufWriter, Seek as _, SeekFrom, Write},
    path::{Path, PathBuf},
    sync::Arc,
};

use image::codecs::jpeg::JpegEncoder;
use rav1e::{
    color::{
        ChromaSampling, ColorDescription, ColorPrimaries, MatrixCoefficients, PixelRange, TransferCharacteristics,
    },
    config::SpeedSettings,
    data::{EncoderStatus, FrameType, Rational},
};

use crate::{
    IoError, flac,
    sound::{Resampler, SoundData},
    temp_path,
};

/// The kinds of movie file.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum MovieFormat {
    /// AV1 video in an MP4.
    Mp4,
    /// Motion JPEG video in a MOV.
    Mov,
}

/// What a movie is like.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct MovieSettings {
    pub format: MovieFormat,
    pub width: u32,
    pub height: u32,
    /// Frames of the document per second.
    pub fps: u32,
    /// How many of the document's frames each picture stays (the render's
    /// Frame Step), so a movie of every second frame keeps its duration.
    pub step: u32,
    /// How close the video stays to the pictures, in percent (1…100).
    pub quality: u32,
}

impl MovieSettings {
    /// The smallest side a movie can have (AV1's smallest picture).
    pub const MIN_SIDE: u32 = 16;

    fn check(&self) -> Result<(), IoError> {
        let side = Self::MIN_SIDE..=u32::from(u16::MAX);
        if !side.contains(&self.width) || !side.contains(&self.height) {
            return Err(IoError::Invalid(format!(
                "a movie needs pictures of at least {0} × {0} pixels, not {1} × {2}",
                Self::MIN_SIDE,
                self.width,
                self.height
            )));
        }
        if self.fps == 0 || self.step == 0 {
            return Err(IoError::Invalid("a movie needs a frame rate".into()));
        }
        Ok(())
    }

    /// The bytes of one picture (sRGB, three per pixel).
    fn frame_bytes(&self) -> usize {
        self.width as usize * self.height as usize * 3
    }
}

/// The sound of a movie.
#[derive(Clone, Debug)]
pub struct MovieSound {
    pub data: Arc<SoundData>,
    /// Percent of the volume it has.
    pub volume: u32,
    /// The second of the sound heard with the first picture; negative when
    /// the sound begins later.
    pub from: f64,
}

/// One encoded picture in the file.
#[derive(Clone, Copy, Debug)]
struct Sample {
    offset: u64,
    size: u32,
    /// Shown without the pictures before it.
    key: bool,
}

/// Where the encoded pictures go: the file so far and its index.
struct Track {
    file: BufWriter<fs::File>,
    position: u64,
    samples: Vec<Sample>,
}

impl Track {
    fn write(&mut self, bytes: &[u8]) -> io::Result<()> {
        self.file.write_all(bytes)?;
        self.position += bytes.len() as u64;
        Ok(())
    }

    fn sample(&mut self, bytes: &[u8], key: bool) -> Result<(), IoError> {
        let size = u32::try_from(bytes.len()).map_err(|_| IoError::Invalid("a movie frame is too large".into()))?;
        let offset = self.position;
        self.write(bytes)?;
        self.samples.push(Sample { offset, size, key });
        Ok(())
    }
}

/// A movie's sound as it is written: 48 000 samples a second.
struct SoundTrack {
    sound: MovieSound,
    resampler: Resampler,
    /// FLAC frames instead of plain samples.
    flac: bool,
    /// Samples written so far.
    written: u64,
    /// Where each piece lies, and how many FLAC frames (or samples) it holds.
    chunks: Vec<(u64, u32)>,
    /// The size of each FLAC frame.
    sizes: Vec<u32>,
}

impl SoundTrack {
    /// Samples written at a time: a little over a second.
    const CHUNK: usize = 12 * flac::BLOCK;

    fn new(sound: MovieSound, format: MovieFormat) -> Self {
        Self {
            resampler: Resampler::new(sound.data.rate(), flac::RATE),
            sound,
            flac: format == MovieFormat::Mp4,
            written: 0,
            chunks: Vec::new(),
            sizes: Vec::new(),
        }
    }

    /// Writes the sound up to sample `end`: whole pieces, or, at the movie's
    /// `last` picture, everything.
    fn write(&mut self, end: u64, last: bool, track: &mut Track) -> Result<(), IoError> {
        let samples = self.sound.data.samples();
        let start = self.sound.from * f64::from(self.sound.data.rate());
        #[expect(clippy::cast_precision_loss, reason = "0 to some hundreds")]
        let gain = self.sound.volume as f32 / 100.0;
        loop {
            let left = usize::try_from(end.saturating_sub(self.written)).unwrap_or(usize::MAX);
            if left == 0 || (left < Self::CHUNK && !last) {
                return Ok(());
            }
            let piece: Vec<[i16; 2]> = (self.written..)
                .take(left.min(Self::CHUNK))
                .map(|i| {
                    self.resampler
                        .at_16(samples, start + i as f64 * self.resampler.step(), gain)
                })
                .collect();
            let place = track.position;
            let count = if self.flac {
                let blocks = piece.chunks(flac::BLOCK);
                let count = blocks.len();
                for block in blocks {
                    let number = u32::try_from(self.sizes.len()).unwrap_or(u32::MAX);
                    let frame = flac::frame(number, block);
                    track.write(&frame)?;
                    self.sizes.push(frame.len() as u32);
                }
                count
            } else {
                let bytes: Vec<u8> = piece.iter().flatten().flat_map(|v| v.to_le_bytes()).collect();
                track.write(&bytes)?;
                piece.len()
            };
            self.chunks.push((place, count as u32));
            self.written += piece.len() as u64;
        }
    }

    /// The table of its samples (`stbl`).
    fn table(&self, total: u32) -> Vec<u8> {
        let entry = boxed(if self.flac { *b"fLaC" } else { *b"sowt" }, |b| {
            b.extend([0; 6]);
            b.extend(1u16.to_be_bytes());
            b.extend([0; 8]);
            // Two channels of 16 bits.
            b.extend(2u16.to_be_bytes());
            b.extend(16u16.to_be_bytes());
            b.extend([0; 4]);
            b.extend((flac::RATE << 16).to_be_bytes());
            if self.flac {
                b.extend(full(*b"dfLa", 0, |b| {
                    b.extend(flac::stream_info(u64::from(total), self.sizes.iter().copied()));
                }));
            }
        });
        let block = flac::BLOCK as u32;
        boxed(*b"stbl", |b| {
            b.extend(full(*b"stsd", 0, |b| {
                b.extend(1u32.to_be_bytes());
                b.extend(&entry);
            }));
            // How long each lasts: a FLAC frame its block, a sample 1.
            b.extend(full(*b"stts", 0, |b| {
                let lengths: &[(u32, u32)] = &match (self.flac, total / block, total % block) {
                    (false, ..) => [(total, 1), (0, 0)],
                    (true, whole, rest) => [(whole, block), (u32::from(rest > 0), rest)],
                };
                put_runs(b, lengths);
            }));
            // How many each piece holds, where that changes.
            b.extend(full(*b"stsc", 0, |b| {
                let mut runs: Vec<[u32; 3]> = Vec::new();
                for (number, &(_, count)) in (1u32..).zip(&self.chunks) {
                    if runs.last().is_none_or(|run| run[1] != count) {
                        runs.push([number, count, 1]);
                    }
                }
                b.extend((runs.len() as u32).to_be_bytes());
                for value in runs.into_iter().flatten() {
                    b.extend(value.to_be_bytes());
                }
            }));
            b.extend(full(*b"stsz", 0, |b| {
                if self.flac {
                    put_sizes(b, &self.sizes);
                } else {
                    // All of four bytes.
                    b.extend(4u32.to_be_bytes());
                    b.extend(total.to_be_bytes());
                }
            }));
            b.extend(places(self.chunks.iter().map(|chunk| chunk.0)));
        })
    }
}

/// The encoder of a movie's pictures.
enum Encoder {
    Av1(Box<Av1>),
    Jpeg { quality: u8, buffer: Vec<u8> },
}

/// A movie being written: [`create`](Self::create), then
/// [`add_frame`](Self::add_frame) for each picture in order, then
/// [`finish`](Self::finish). Dropped before that, it leaves no file.
pub struct MovieWriter {
    settings: MovieSettings,
    path: PathBuf,
    /// The file while it is written; `None` once finished.
    temp: Option<PathBuf>,
    track: Track,
    encoder: Encoder,
    sound: Option<SoundTrack>,
    /// Pictures added so far.
    added: u32,
    /// Where the video's box (`mdat`) starts.
    video: u64,
}

impl std::fmt::Debug for MovieWriter {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("MovieWriter")
            .field("settings", &self.settings)
            .field("path", &self.path)
            .field("frames", &self.track.samples.len())
            .finish_non_exhaustive()
    }
}

impl MovieWriter {
    /// Starts a movie that will be at `path` (whose folder exists) once
    /// finished, with `sound` if it has one.
    pub fn create(path: &Path, settings: MovieSettings, sound: Option<MovieSound>) -> Result<Self, IoError> {
        settings.check()?;
        let encoder = match settings.format {
            MovieFormat::Mp4 => Encoder::Av1(Box::new(Av1::new(&settings)?)),
            MovieFormat::Mov => Encoder::Jpeg {
                quality: jpeg_quality(settings.quality),
                buffer: Vec::new(),
            },
        };
        let temp = temp_path(path);
        let file = BufWriter::new(fs::File::create(&temp)?);
        let mut movie = Self {
            settings,
            path: path.to_path_buf(),
            temp: Some(temp),
            track: Track {
                file,
                position: 0,
                samples: Vec::new(),
            },
            encoder,
            sound: sound.map(|sound| SoundTrack::new(sound, settings.format)),
            added: 0,
            video: 0,
        };
        let kind = match settings.format {
            MovieFormat::Mp4 => boxed(*b"ftyp", |b| {
                b.extend(b"isom");
                b.extend(512u32.to_be_bytes());
                b.extend(b"isomiso2av01mp41");
            }),
            MovieFormat::Mov => boxed(*b"ftyp", |b| {
                b.extend(b"qt  ");
                b.extend(512u32.to_be_bytes());
                b.extend(b"qt  ");
            }),
        };
        movie.track.write(&kind)?;
        movie.video = movie.track.position;
        // The video's box, with a 64-bit size set at the end.
        movie.track.write(&1u32.to_be_bytes())?;
        movie.track.write(b"mdat")?;
        movie.track.write(&0u64.to_be_bytes())?;
        Ok(movie)
    }

    /// Adds a picture: sRGB, three bytes per pixel, rows from the top.
    pub fn add_frame(&mut self, rgb: &[u8]) -> Result<(), IoError> {
        let expected = self.settings.frame_bytes();
        if rgb.len() != expected {
            return Err(IoError::Invalid(format!(
                "a movie frame needs {expected} bytes, not {}",
                rgb.len()
            )));
        }
        match &mut self.encoder {
            Encoder::Av1(av1) => av1.add_frame(rgb, &mut self.track)?,
            Encoder::Jpeg { quality, buffer } => {
                buffer.clear();
                JpegEncoder::new_with_quality(&mut *buffer, *quality)
                    .encode(
                        rgb,
                        self.settings.width,
                        self.settings.height,
                        image::ExtendedColorType::Rgb8,
                    )
                    .map_err(|err| IoError::Invalid(format!("the movie frame could not be encoded: {err}")))?;
                self.track.sample(buffer, true)?;
            }
        }
        self.added += 1;
        self.write_sound(false)
    }

    /// Writes the sound of the pictures so far (see [`SoundTrack::write`]).
    fn write_sound(&mut self, last: bool) -> Result<(), IoError> {
        let end = self.sound_samples(self.added);
        match &mut self.sound {
            Some(sound) => sound.write(end, last, &mut self.track),
            None => Ok(()),
        }
    }

    /// Samples of sound as long as `count` pictures.
    fn sound_samples(&self, count: u32) -> u64 {
        let MovieSettings { fps, step, .. } = self.settings;
        u64::from(count) * u64::from(step) * u64::from(flac::RATE) / u64::from(fps)
    }

    /// Completes the file and gives it its name; returns how many pictures it
    /// holds. A movie without pictures is an error, and leaves no file.
    pub fn finish(mut self) -> Result<u32, IoError> {
        if let Encoder::Av1(av1) = &mut self.encoder {
            av1.flush(&mut self.track)?;
        }
        self.write_sound(true)?;
        let count = u32::try_from(self.track.samples.len())
            .ok()
            .filter(|&count| count > 0 && count.checked_mul(self.settings.step).is_some())
            .ok_or_else(|| IoError::Invalid("a movie needs pictures".into()))?;
        let end = self.track.position;
        let index = self.index(count)?;
        self.track.write(&index)?;
        let file = &mut self.track.file;
        file.seek(SeekFrom::Start(self.video + 8))?;
        file.write_all(&(end - self.video).to_be_bytes())?;
        file.flush()?;
        file.get_ref().sync_all()?;
        let Some(temp) = self.temp.take() else {
            return Ok(count);
        };
        if let Err(err) = fs::rename(&temp, &self.path) {
            // Dropping removes the temporary file.
            self.temp = Some(temp);
            return Err(err.into());
        }
        Ok(count)
    }

    /// The `moov` box: how the pictures are encoded, where each lies and how
    /// long it is shown.
    fn index(&self, count: u32) -> Result<Vec<u8>, IoError> {
        let MovieSettings {
            format,
            width,
            height,
            fps,
            step,
            ..
        } = self.settings;
        let quicktime = format == MovieFormat::Mov;
        let duration = count * step;
        let samples = &self.track.samples;
        let entry = self.sample_entry()?;
        let table = boxed(*b"stbl", |b| {
            b.extend(full(*b"stsd", 0, |b| {
                b.extend(1u32.to_be_bytes());
                b.extend(&entry);
            }));
            // Every picture is shown for `step` frames.
            b.extend(full(*b"stts", 0, |b| put_runs(b, &[(count, step)])));
            // The pictures shown without the ones before (all, when absent).
            if samples.iter().any(|s| !s.key) {
                b.extend(full(*b"stss", 0, |b| {
                    let keys = samples.iter().filter(|s| s.key).count();
                    b.extend((keys as u32).to_be_bytes());
                    for (number, _) in (1u32..).zip(samples).filter(|(_, s)| s.key) {
                        b.extend(number.to_be_bytes());
                    }
                }));
            }
            // Each picture is a chunk of its own.
            b.extend(full(*b"stsc", 0, |b| {
                for value in [1u32, 1, 1, 1] {
                    b.extend(value.to_be_bytes());
                }
            }));
            b.extend(full(*b"stsz", 0, |b| {
                let sizes: Vec<u32> = samples.iter().map(|s| s.size).collect();
                put_sizes(b, &sizes);
            }));
            b.extend(places(samples.iter().map(|s| s.offset)));
        });
        let video = track(
            1,
            duration,
            (width, height),
            &media(quicktime, (fps, duration), *b"vide", &table),
        );
        let sound = self
            .sound
            .as_ref()
            .filter(|sound| sound.written > 0)
            .map(|sound| {
                let total = u32::try_from(sound.written)
                    .map_err(|_| IoError::Invalid("the movie's sound is too long".into()))?;
                let length = (flac::RATE, total);
                Ok::<_, IoError>(track(
                    2,
                    duration,
                    (0, 0),
                    &media(quicktime, length, *b"soun", &sound.table(total)),
                ))
            })
            .transpose()?;
        Ok(boxed(*b"moov", |b| {
            b.extend(full(*b"mvhd", 0, |b| {
                for value in [0, 0, fps, duration, 0x0001_0000] {
                    b.extend(value.to_be_bytes());
                }
                b.extend([1, 0]);
                b.extend([0; 10]);
                b.extend(matrix());
                b.extend([0; 24]);
                // The next track's number.
                b.extend((if sound.is_some() { 3u32 } else { 2 }).to_be_bytes());
            }));
            b.extend(&video);
            b.extend(sound.iter().flatten());
        }))
    }

    /// How the pictures are encoded (the entry of `stsd`).
    fn sample_entry(&self) -> Result<Vec<u8>, IoError> {
        let side = |v: u32| u16::try_from(v).unwrap_or(u16::MAX).to_be_bytes();
        let (width, height) = (side(self.settings.width), side(self.settings.height));
        let entry = |name: [u8; 4], extra: &dyn Fn(&mut Vec<u8>)| {
            boxed(name, |b| {
                b.extend([0; 6]);
                b.extend(1u16.to_be_bytes());
                b.extend([0; 16]);
                b.extend(width);
                b.extend(height);
                // 72 pixels per inch, both ways.
                b.extend(0x0048_0000u32.to_be_bytes());
                b.extend(0x0048_0000u32.to_be_bytes());
                b.extend([0; 4]);
                b.extend(1u16.to_be_bytes());
                let mut name = [0u8; 32];
                name[..7].copy_from_slice(b"\x06Grid4D");
                b.extend(name);
                b.extend(24u16.to_be_bytes());
                b.extend(u16::MAX.to_be_bytes());
                extra(b);
            })
        };
        Ok(match &self.encoder {
            Encoder::Av1(av1) => {
                let configuration = av1.configuration()?;
                entry(*b"av01", &|b| {
                    b.extend(boxed(*b"av1C", |b| b.extend(&configuration)));
                    // BT.709 colours, limited range.
                    b.extend(boxed(*b"colr", |b| {
                        b.extend(b"nclx");
                        b.extend([0, 1, 0, 1, 0, 1, 0]);
                    }));
                })
            }
            // JPEG's own colours (BT.601 matrix, full range).
            Encoder::Jpeg { .. } => entry(*b"jpeg", &|b| {
                b.extend(boxed(*b"colr", |b| {
                    b.extend(b"nclc");
                    b.extend([0, 1, 0, 1, 0, 6]);
                }));
            }),
        })
    }
}

impl Drop for MovieWriter {
    /// A movie never finished leaves no file.
    fn drop(&mut self) {
        if let Some(temp) = self.temp.take() {
            let _ = fs::remove_file(temp);
        }
    }
}

/// A box: its size, `name` and what `content` writes.
fn boxed(name: [u8; 4], content: impl FnOnce(&mut Vec<u8>)) -> Vec<u8> {
    let mut bytes = vec![0; 4];
    bytes.extend(name);
    content(&mut bytes);
    // An index of 4 GiB would need a hundred million frames.
    let size = u32::try_from(bytes.len()).unwrap_or(u32::MAX);
    bytes[..4].copy_from_slice(&size.to_be_bytes());
    bytes
}

/// A box that starts with a version (0) and `flags`.
fn full(name: [u8; 4], flags: u8, content: impl FnOnce(&mut Vec<u8>)) -> Vec<u8> {
    boxed(name, |b| {
        b.extend([0, 0, 0, flags]);
        content(b);
    })
}

/// Runs of equal lengths (`stts`): how many, and each one's length.
fn put_runs(b: &mut Vec<u8>, runs: &[(u32, u32)]) {
    let runs = runs.iter().filter(|run| run.0 > 0);
    b.extend((runs.clone().count() as u32).to_be_bytes());
    for (count, length) in runs {
        b.extend(count.to_be_bytes());
        b.extend(length.to_be_bytes());
    }
}

/// A size each (`stsz`).
fn put_sizes(b: &mut Vec<u8>, sizes: &[u32]) {
    b.extend(0u32.to_be_bytes());
    b.extend((sizes.len() as u32).to_be_bytes());
    for size in sizes {
        b.extend(size.to_be_bytes());
    }
}

/// Where the data lies: 32-bit places when they fit (every program reads
/// those), else 64-bit ones.
fn places(offsets: impl Iterator<Item = u64> + Clone) -> Vec<u8> {
    let count = (offsets.clone().count() as u32).to_be_bytes();
    let small: Option<Vec<u32>> = offsets.clone().map(|offset| u32::try_from(offset).ok()).collect();
    match small {
        Some(small) => full(*b"stco", 0, |b| {
            b.extend(count);
            for offset in small {
                b.extend(offset.to_be_bytes());
            }
        }),
        None => full(*b"co64", 0, |b| {
            b.extend(count);
            for offset in offsets {
                b.extend(offset.to_be_bytes());
            }
        }),
    }
}

/// Track `number` (`trak`), shown for `duration` frames; a sound has no size.
fn track(number: u32, duration: u32, (width, height): (u32, u32), media: &[u8]) -> Vec<u8> {
    boxed(*b"trak", |b| {
        // Enabled, in the movie and its preview.
        b.extend(full(*b"tkhd", 7, |b| {
            for value in [0, 0, number, 0, duration] {
                b.extend(value.to_be_bytes());
            }
            b.extend([0; 12]);
            // A sound's volume: full.
            b.extend([u8::from(width == 0), 0, 0, 0]);
            b.extend(matrix());
            b.extend((width << 16).to_be_bytes());
            b.extend((height << 16).to_be_bytes());
        }));
        b.extend(media);
    })
}

/// A track's data (`mdia`) of a `kind`, `length` long in units of `scale` a
/// second.
fn media(quicktime: bool, (scale, length): (u32, u32), kind: [u8; 4], table: &[u8]) -> Vec<u8> {
    boxed(*b"mdia", |b| {
        b.extend(full(*b"mdhd", 0, |b| {
            for value in [0, 0, scale, length] {
                b.extend(value.to_be_bytes());
            }
            // No language ("und").
            b.extend([0x55, 0xC4, 0, 0]);
        }));
        b.extend(handler(quicktime, *b"mhlr", kind));
        b.extend(boxed(*b"minf", |b| {
            if kind == *b"soun" {
                b.extend(full(*b"smhd", 0, |b| b.extend([0; 4])));
            } else {
                b.extend(full(*b"vmhd", 1, |b| b.extend([0; 8])));
            }
            if quicktime {
                b.extend(handler(true, *b"dhlr", *b"url "));
            }
            b.extend(boxed(*b"dinf", |b| {
                b.extend(full(*b"dref", 0, |b| {
                    b.extend(1u32.to_be_bytes());
                    // The data is in this file.
                    b.extend(full(*b"url ", 1, |_| ()));
                }));
            }));
            b.extend(table);
        }));
    })
}

/// What kind of data a track or its place holds.
fn handler(quicktime: bool, component: [u8; 4], kind: [u8; 4]) -> Vec<u8> {
    full(*b"hdlr", 0, |b| {
        b.extend(if quicktime { component } else { [0; 4] });
        b.extend(kind);
        b.extend([0; 12]);
        // Its name: counted in a MOV, ended by zero in an MP4.
        b.extend(if quicktime { b"\x06Grid4D" } else { b"Grid4D\0" });
    })
}

/// No rotation, no scale.
fn matrix() -> [u8; 36] {
    let mut bytes = [0; 36];
    for (at, value) in [(0, 0x0001_0000u32), (16, 0x0001_0000), (32, 0x4000_0000)] {
        bytes[at..at + 4].copy_from_slice(&value.to_be_bytes());
    }
    bytes
}

/// JPEG's quality for a movie's: an editing format starts high.
fn jpeg_quality(quality: u32) -> u8 {
    u8::try_from(60 + quality.min(100) * 2 / 5).unwrap_or(100)
}

/// AV1's quantizer for a movie's quality: 0 loses nothing, 255 the most.
fn quantizer(quality: u32) -> usize {
    220 - quality.clamp(1, 100) as usize * 2
}

/// The AV1 level a movie needs, by the size and rate of its pictures (31,
/// "no limits", past the last): players decide by it whether they can keep up.
fn level(settings: &MovieSettings) -> u8 {
    /// Index, largest picture, width and height, brightness samples a second.
    const LEVELS: [(u8, u64, u32, u32, u64); 12] = [
        (0, 147_456, 2048, 1152, 4_423_680),
        (1, 278_784, 2816, 1584, 8_363_520),
        (4, 665_856, 4352, 2448, 19_975_680),
        (5, 1_065_024, 5504, 3096, 31_950_720),
        (8, 2_359_296, 6144, 3456, 70_778_880),
        (9, 2_359_296, 6144, 3456, 141_557_760),
        (12, 8_912_896, 8192, 4352, 267_386_880),
        (13, 8_912_896, 8192, 4352, 534_773_760),
        (14, 8_912_896, 8192, 4352, 1_069_547_520),
        (16, 35_651_584, 16384, 8704, 1_069_547_520),
        (17, 35_651_584, 16384, 8704, 2_139_095_040),
        (18, 35_651_584, 16384, 8704, 4_278_190_080),
    ];
    let &MovieSettings {
        width,
        height,
        fps,
        step,
        ..
    } = settings;
    let size = u64::from(width) * u64::from(height);
    let rate = (size * u64::from(fps)).div_ceil(u64::from(step));
    LEVELS
        .iter()
        .find(|&&(_, picture, w, h, samples)| size <= picture && width <= w && height <= h && rate <= samples)
        .map_or(31, |level| level.0)
}

/// The AV1 encoder and its picture buffers.
struct Av1 {
    context: rav1e::Context<u8>,
    width: usize,
    height: usize,
    /// One plane of brightness and two of colour at half the size.
    planes: [Vec<u8>; 3],
    /// The stream's first unit, which says how to decode the rest.
    sequence: Vec<u8>,
}

impl Av1 {
    /// Fast enough beside a path-traced frame; slower settings save little.
    const SPEED: u8 = 8;

    fn new(settings: &MovieSettings) -> Result<Self, IoError> {
        let (width, height) = (settings.width as usize, settings.height as usize);
        let mut encoder = rav1e::EncoderConfig::with_speed_preset(Self::SPEED);
        encoder.speed_settings = SpeedSettings::from_preset(Self::SPEED);
        encoder.width = width;
        encoder.height = height;
        encoder.time_base = Rational::new(u64::from(settings.step), u64::from(settings.fps));
        encoder.chroma_sampling = ChromaSampling::Cs420;
        encoder.pixel_range = PixelRange::Limited;
        encoder.color_description = Some(ColorDescription {
            color_primaries: ColorPrimaries::BT709,
            transfer_characteristics: TransferCharacteristics::BT709,
            matrix_coefficients: MatrixCoefficients::BT709,
        });
        // Pictures leave in the order they come.
        encoder.low_latency = true;
        encoder.quantizer = quantizer(settings.quality);
        encoder.level_idx = Some(level(settings));
        // A place to jump to at least every two seconds.
        let seconds = u64::from(2 * settings.fps / settings.step).max(1);
        encoder.set_key_frame_interval(seconds.min(12), seconds);
        // Parts of the picture encoded side by side.
        encoder.tiles = (width * height / (320 * 180)).clamp(1, 16);
        let context = rav1e::Config::new()
            .with_encoder_config(encoder)
            .new_context()
            .map_err(|err| IoError::Invalid(format!("the movie cannot be encoded: {err}")))?;
        let colour = width.div_ceil(2) * height.div_ceil(2);
        Ok(Self {
            context,
            width,
            height,
            planes: [vec![0; width * height], vec![0; colour], vec![0; colour]],
            sequence: Vec::new(),
        })
    }

    fn add_frame(&mut self, rgb: &[u8], track: &mut Track) -> Result<(), IoError> {
        to_yuv420(rgb, self.width, self.height, &mut self.planes);
        let mut frame = self.context.new_frame();
        let strides = [self.width, self.width.div_ceil(2), self.width.div_ceil(2)];
        for ((plane, pixels), stride) in frame.planes.iter_mut().zip(&self.planes).zip(strides) {
            plane.copy_from_raw_u8(pixels, stride, 1);
        }
        self.context.send_frame(frame).map_err(encoding)?;
        self.receive(track)
    }

    /// Encodes the pictures still waiting.
    fn flush(&mut self, track: &mut Track) -> Result<(), IoError> {
        self.context.flush();
        self.receive(track)
    }

    /// Writes the pictures the encoder has finished.
    fn receive(&mut self, track: &mut Track) -> Result<(), IoError> {
        loop {
            match self.context.receive_packet() {
                Ok(packet) => {
                    let mut data = Vec::with_capacity(packet.data.len());
                    for (kind, unit) in units(&packet.data)? {
                        // The container says where pictures start.
                        if kind == TEMPORAL_DELIMITER {
                            continue;
                        }
                        if kind == SEQUENCE_HEADER && self.sequence.is_empty() {
                            self.sequence = unit.to_vec();
                        }
                        data.extend(unit);
                    }
                    track.sample(&data, packet.frame_type == FrameType::KEY)?;
                }
                Err(EncoderStatus::Encoded) => {}
                Err(EncoderStatus::NeedMoreData | EncoderStatus::LimitReached) => return Ok(()),
                Err(status) => return Err(encoding(status)),
            }
        }
    }

    /// The decoder's configuration (`av1C`): the stream's profile and level,
    /// then its first unit.
    fn configuration(&self) -> Result<Vec<u8>, IoError> {
        let mut bytes = self.context.container_sequence_header();
        let level = sequence_level(&self.sequence);
        match (bytes.get_mut(1), level) {
            (Some(byte), Some(level)) => *byte = (*byte & 0xE0) | level,
            _ => return Err(IoError::Invalid("the encoder gave no sequence header".into())),
        }
        bytes.extend(&self.sequence);
        Ok(bytes)
    }
}

fn encoding(status: EncoderStatus) -> IoError {
    IoError::Invalid(format!("the movie frame could not be encoded: {status}"))
}

const SEQUENCE_HEADER: u8 = 1;
const TEMPORAL_DELIMITER: u8 = 2;

/// The units (OBUs) of an AV1 picture: each one's type, and its bytes with
/// its header.
fn units(mut data: &[u8]) -> Result<Vec<(u8, &[u8])>, IoError> {
    let damaged = || IoError::Invalid("the encoder gave a damaged frame".into());
    let mut out = Vec::new();
    while let Some(&header) = data.first() {
        // Our encoder always says each unit's size.
        if header & 0b10 == 0 {
            return Err(damaged());
        }
        let mut at = if header & 0b100 == 0 { 1 } else { 2 };
        // The size, seven bits a byte, the lowest first.
        let (mut size, mut shift) = (0usize, 0);
        loop {
            let byte = *data.get(at).filter(|_| shift < 32).ok_or_else(damaged)?;
            at += 1;
            size |= usize::from(byte & 0x7F) << shift;
            shift += 7;
            if byte & 0x80 == 0 {
                break;
            }
        }
        let end = at
            .checked_add(size)
            .filter(|&end| end <= data.len())
            .ok_or_else(damaged)?;
        let (unit, rest) = data.split_at(end);
        out.push(((header >> 3) & 0xF, unit));
        data = rest;
    }
    Ok(out)
}

/// The level a sequence header names (its first operating point's).
fn sequence_level(unit: &[u8]) -> Option<u8> {
    let start = 1 + unit.get(1..)?.iter().position(|b| b & 0x80 == 0)? + 1;
    let payload = unit.get(start..start + 4)?;
    let bits = u32::from_be_bytes(payload.try_into().ok()?);
    // Profile (3), still picture (1), reduced header (1), timing (1), delay
    // (1), operating points less one (5), the first one's layers (12), level (5).
    // A reduced header or timing would shift them; the encoder writes neither.
    if (bits >> 26) & 0b11 != 0 {
        return None;
    }
    u8::try_from((bits >> 3) & 0x1F).ok()
}

/// sRGB pictures as BT.709 brightness and colour in the limited range, the
/// colour averaged over two by two pixels.
fn to_yuv420(rgb: &[u8], width: usize, height: usize, [y_plane, u_plane, v_plane]: &mut [Vec<u8>; 3]) {
    const KR: f32 = 0.2126;
    const KB: f32 = 0.0722;
    const KG: f32 = 1.0 - KR - KB;
    let byte = |v: f32| {
        #[expect(
            clippy::cast_possible_truncation,
            clippy::cast_sign_loss,
            reason = "clamped to a byte"
        )]
        let byte = v.round().clamp(0.0, 255.0) as u8;
        byte
    };
    let at = |x: usize, y: usize| {
        let i = (y * width + x) * 3;
        [rgb[i], rgb[i + 1], rgb[i + 2]].map(|v| f32::from(v) / 255.0)
    };
    for y in 0..height {
        for x in 0..width {
            let [r, g, b] = at(x, y);
            y_plane[y * width + x] = byte(16.0 + 219.0 * (KR * r + KG * g + KB * b));
        }
    }
    let colour_width = width.div_ceil(2);
    for y in 0..height.div_ceil(2) {
        for x in 0..colour_width {
            // The last column and row repeat in a picture of odd size.
            let (x0, y0) = (x * 2, y * 2);
            let (x1, y1) = ((x0 + 1).min(width - 1), (y0 + 1).min(height - 1));
            let mut mean = [0.0; 3];
            for pixel in [at(x0, y0), at(x1, y0), at(x0, y1), at(x1, y1)] {
                for (sum, value) in mean.iter_mut().zip(pixel) {
                    *sum += value / 4.0;
                }
            }
            let [r, g, b] = mean;
            let brightness = KR * r + KG * g + KB * b;
            let i = y * colour_width + x;
            u_plane[i] = byte(128.0 + 224.0 * (b - brightness) / (2.0 * (1.0 - KB)));
            v_plane[i] = byte(128.0 + 224.0 * (r - brightness) / (2.0 * (1.0 - KR)));
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn folder(test: &str) -> PathBuf {
        let dir = std::env::temp_dir().join(format!("grid4d-movie-{}-{test}", std::process::id()));
        let _ = fs::remove_dir_all(&dir);
        fs::create_dir_all(&dir).unwrap();
        dir
    }

    fn settings(format: MovieFormat) -> MovieSettings {
        MovieSettings {
            format,
            width: 64,
            height: 48,
            fps: 25,
            step: 2,
            quality: 75,
        }
    }

    /// A bright square moving over a gradient.
    fn picture(settings: &MovieSettings, frame: u32) -> Vec<u8> {
        let mut rgb = Vec::new();
        for y in 0..settings.height {
            for x in 0..settings.width {
                let inside = (frame * 3..frame * 3 + 16).contains(&x) && (10..26).contains(&y);
                rgb.extend(if inside {
                    [230, 40, 30]
                } else {
                    [u8::try_from(x * 2).unwrap(), 90, u8::try_from(y * 3).unwrap()]
                });
            }
        }
        rgb
    }

    fn write(path: &Path, settings: MovieSettings, frames: u32) -> Vec<u8> {
        let mut movie = MovieWriter::create(path, settings, None).unwrap();
        for frame in 0..frames {
            movie.add_frame(&picture(&settings, frame)).unwrap();
        }
        assert!(!path.exists(), "the file gets its name when complete");
        assert_eq!(movie.finish().unwrap(), frames);
        assert!(!temp_path(path).exists());
        fs::read(path).unwrap()
    }

    /// The content of the box at `path` of names from `bytes`.
    fn find<'a>(mut bytes: &'a [u8], path: &[&[u8; 4]]) -> &'a [u8] {
        let Some((name, rest)) = path.split_first() else {
            return bytes;
        };
        while bytes.len() >= 8 {
            let size = u32::from_be_bytes(bytes[..4].try_into().unwrap());
            let (head, size) = if size == 1 {
                (16, u64::from_be_bytes(bytes[8..16].try_into().unwrap()) as usize)
            } else {
                (8, size as usize)
            };
            assert!(size >= head && size <= bytes.len(), "a box within its parent");
            if &bytes[4..8] == *name {
                return find(&bytes[head..size], rest);
            }
            bytes = &bytes[size..];
        }
        panic!("no {}", String::from_utf8_lossy(*name));
    }

    fn numbers(content: &[u8]) -> Vec<u32> {
        content[4..]
            .as_chunks::<4>()
            .0
            .iter()
            .map(|b| u32::from_be_bytes(*b))
            .collect()
    }

    const TABLE: [&[u8; 4]; 5] = [b"moov", b"trak", b"mdia", b"minf", b"stbl"];

    /// Each picture's bytes, by the file's own index.
    fn samples(file: &[u8]) -> Vec<&[u8]> {
        let table = find(file, &TABLE);
        let sizes = numbers(find(table, &[b"stsz"]));
        let places = numbers(find(table, &[b"stco"]));
        assert_eq!(sizes[1], places[0], "as many places as sizes");
        sizes[2..]
            .iter()
            .zip(&places[1..])
            .map(|(&size, &at)| &file[at as usize..(at + size) as usize])
            .collect()
    }

    #[test]
    fn a_mov_holds_every_picture_as_a_jpeg_shown_for_its_step() {
        let dir = folder("mov");
        let settings = settings(MovieFormat::Mov);
        let file = write(&dir.join("shot.mov"), settings, 5);
        assert_eq!(&file[4..12], b"ftypqt  ");
        let table = find(&file, &TABLE);
        assert_eq!(numbers(find(table, &[b"stts"])), [1, 5, 2]);
        // Ten frames at 25 a second.
        let movie = numbers(find(&file, &[b"moov", b"mvhd"]));
        assert_eq!(&movie[2..4], [25, 10]);
        let samples = samples(&file);
        assert_eq!(samples.len(), 5);
        for (frame, jpeg) in (0..).zip(&samples) {
            let decoded = image::load_from_memory_with_format(jpeg, image::ImageFormat::Jpeg)
                .unwrap()
                .to_rgb8();
            assert_eq!(decoded.dimensions(), (64, 48));
            // Close to the picture given: its mean difference.
            let expected = picture(&settings, frame);
            let difference: u32 = decoded
                .as_raw()
                .iter()
                .zip(&expected)
                .map(|(a, b)| u32::from(a.abs_diff(*b)))
                .sum();
            let mean = difference / u32::try_from(expected.len()).unwrap();
            assert!(mean <= 4, "frame {frame}: {mean}");
        }
        let _ = fs::remove_dir_all(dir);
    }

    #[test]
    fn an_mp4_holds_av1_pictures_with_their_configuration() {
        let dir = folder("mp4");
        let settings = MovieSettings {
            fps: 10,
            step: 1,
            ..settings(MovieFormat::Mp4)
        };
        // More than two seconds: a second place to jump to.
        let file = write(&dir.join("shot.mp4"), settings, 25);
        assert_eq!(&file[4..12], b"ftypisom");
        let table = find(&file, &TABLE);
        assert_eq!(numbers(find(table, &[b"stts"])), [1, 25, 1]);
        let keys = numbers(find(table, &[b"stss"]));
        assert!(keys[0] >= 2 && keys[1] == 1, "{keys:?}");
        assert_eq!(keys.len(), 1 + keys[0] as usize);
        let samples = samples(&file);
        assert_eq!(samples.len(), 25);
        for (i, sample) in samples.iter().enumerate() {
            let kinds: Vec<u8> = units(sample).unwrap().iter().map(|u| u.0).collect();
            assert!(!kinds.contains(&TEMPORAL_DELIMITER), "the container separates pictures");
            assert!(!kinds.is_empty());
            let key = keys[1..].contains(&(u32::try_from(i).unwrap() + 1));
            assert_eq!(kinds.contains(&SEQUENCE_HEADER), key, "a jump starts with the sequence");
        }
        // The configuration names the stream's own first unit.
        let entry = find(table, &[b"stsd"]);
        let at = entry.windows(4).position(|w| w == b"av1C").unwrap() + 4;
        assert_eq!(entry[at], 0x81, "marker and version");
        let first = units(samples[0]).unwrap()[0].1;
        assert!(entry[at + 4..].starts_with(first));
        assert_eq!(Some(entry[at + 1] & 0x1F), sequence_level(first));
        let _ = fs::remove_dir_all(dir);
    }

    #[test]
    fn quality_makes_larger_files() {
        let dir = folder("quality");
        for format in [MovieFormat::Mp4, MovieFormat::Mov] {
            let size = |quality| {
                write(
                    &dir.join(format!("{format:?} {quality}.movie")),
                    MovieSettings {
                        quality,
                        ..settings(format)
                    },
                    4,
                )
                .len()
            };
            let (low, high) = (size(1), size(100));
            assert!(low < high, "{format:?}: {low} < {high}");
        }
        let _ = fs::remove_dir_all(dir);
    }

    #[test]
    fn a_movie_not_finished_leaves_nothing_and_an_old_one_stays() {
        let dir = folder("dropped");
        let path = dir.join("shot.mov");
        fs::write(&path, b"yesterday's").unwrap();
        let settings = settings(MovieFormat::Mov);
        let mut movie = MovieWriter::create(&path, settings, None).unwrap();
        movie.add_frame(&picture(&settings, 0)).unwrap();
        assert!(temp_path(&path).exists());
        drop(movie);
        assert!(!temp_path(&path).exists());
        // Without pictures there is no movie.
        for format in [MovieFormat::Mp4, MovieFormat::Mov] {
            let empty = MovieWriter::create(&path, MovieSettings { format, ..settings }, None).unwrap();
            assert!(empty.finish().is_err());
        }
        assert_eq!(fs::read(&path).unwrap(), b"yesterday's");
        assert_eq!(fs::read_dir(&dir).unwrap().count(), 1);
        let _ = fs::remove_dir_all(dir);
    }

    /// A movie of `frames` pictures with `sound`, and its sound decoded by a
    /// reader that is not ours.
    fn with_sound(settings: MovieSettings, sound: MovieSound, frames: u32) -> (Vec<u8>, SoundData) {
        let dir = folder(&format!("sound {:?} {frames} {}", settings.format, sound.volume));
        let path = dir.join("shot.movie");
        let mut movie = MovieWriter::create(&path, settings, Some(sound)).unwrap();
        for frame in 0..frames {
            movie.add_frame(&picture(&settings, frame)).unwrap();
        }
        movie.finish().unwrap();
        let file = fs::read(&path).unwrap();
        let _ = fs::remove_dir_all(dir);
        let decoded = crate::decode_sound(&file.as_slice().into(), "mp4").unwrap();
        (file, decoded)
    }

    #[test]
    fn both_formats_carry_the_sound_exactly_as_long_as_the_pictures() {
        let samples = crate::sound::tests::tone(48_000, 440.0, 10.0);
        let data = Arc::new(SoundData::new(48_000, samples.clone()));
        for format in [MovieFormat::Mp4, MovieFormat::Mov] {
            // Every second frame of 25 a second: 45 pictures last 3.6 s.
            let settings = settings(format);
            let sound = |from, volume| MovieSound {
                data: Arc::clone(&data),
                volume,
                from,
            };
            let (file, heard) = with_sound(settings, sound(1.5, 100), 45);
            assert_eq!(heard.rate(), 48_000);
            assert!(heard.samples() == &samples[72_000..72_000 + 172_800], "{format:?}");
            let movie = numbers(find(&file, &[b"moov", b"mvhd"]));
            assert_eq!(&movie[2..4], [25, 90], "as long as without a sound");
            assert_eq!(movie.last(), Some(&3), "the next track's number");
            // The sound lies between the pictures, not after them.
            let index = find(&file, &[b"moov"]);
            let second = &index[index.windows(4).rposition(|w| w == b"trak").unwrap() - 4..];
            let places = numbers(find(second, &[b"trak", b"mdia", b"minf", b"stbl", b"stco"]));
            assert_eq!(places[0], 4, "a piece for each second and the rest");
            let last_picture = *numbers(find(&file, &[b"moov", b"trak", b"mdia", b"minf", b"stbl", b"stco"]))
                .last()
                .unwrap();
            assert!(places[1] < last_picture, "{places:?} before {last_picture}");

            // Begins half a second later, at half the volume.
            let (_, heard) = with_sound(settings, sound(-0.5, 50), 20);
            let heard = heard.samples();
            assert_eq!(heard.len(), 76_800);
            assert!(heard[..24_000].iter().all(|s| *s == [0, 0]));
            for (heard, original) in heard[24_000..].iter().zip(&samples) {
                assert!((i32::from(heard[0]) * 2 - i32::from(original[0])).abs() <= 1);
            }
            // Past its end there is silence, still as long as the pictures.
            let (_, heard) = with_sound(settings, sound(9.9, 100), 25);
            assert_eq!(heard.samples().len(), 96_000);
            assert!(heard.samples()[4_800..].iter().all(|s| *s == [0, 0]));
        }
    }

    #[test]
    fn a_sound_of_another_rate_keeps_its_pitch() {
        let data = Arc::new(SoundData::new(44_100, crate::sound::tests::tone(44_100, 440.0, 2.0)));
        for format in [MovieFormat::Mp4, MovieFormat::Mov] {
            let sound = MovieSound {
                data: Arc::clone(&data),
                volume: 100,
                from: 0.0,
            };
            let (_, heard) = with_sound(settings(format), sound, 10);
            let crossings = heard
                .samples()
                .windows(2)
                .filter(|pair| pair[0][0] < 0 && pair[1][0] >= 0)
                .count();
            // 0.8 seconds of 440 waves.
            assert!((350..=353).contains(&crossings), "{crossings}");
        }
    }

    #[test]
    fn sizes_a_movie_cannot_have_are_errors_and_odd_ones_work() {
        let dir = folder("sizes");
        let path = dir.join("shot.mp4");
        for (width, height) in [(8, 64), (64, 0), (70_000, 64)] {
            for format in [MovieFormat::Mp4, MovieFormat::Mov] {
                let settings = MovieSettings {
                    width,
                    height,
                    ..settings(format)
                };
                assert!(matches!(
                    MovieWriter::create(&path, settings, None),
                    Err(IoError::Invalid(_))
                ));
            }
        }
        assert_eq!(fs::read_dir(&dir).unwrap().count(), 0);
        for format in [MovieFormat::Mp4, MovieFormat::Mov] {
            let settings = MovieSettings {
                width: 33,
                height: 17,
                ..settings(format)
            };
            write(&path, settings, 3);
            fs::remove_file(&path).unwrap();
            let mut movie = MovieWriter::create(&path, settings, None).unwrap();
            assert!(movie.add_frame(&[0; 12]).is_err(), "a picture of another size");
        }
        let _ = fs::remove_dir_all(dir);
    }

    #[test]
    fn the_level_follows_the_size_and_rate() {
        let level = |width, height, fps, step| {
            level(&MovieSettings {
                width,
                height,
                fps,
                step,
                ..settings(MovieFormat::Mp4)
            })
        };
        assert_eq!(level(64, 48, 25, 1), 0);
        assert_eq!(level(1280, 720, 30, 1), 5);
        assert_eq!(level(1920, 1080, 30, 1), 8);
        assert_eq!(level(1920, 1080, 60, 1), 9);
        assert_eq!(level(1920, 1080, 60, 2), 8, "every second frame");
        assert_eq!(level(1080, 1920, 30, 1), 8, "upright");
        assert_eq!(level(3840, 2160, 60, 1), 13);
        assert_eq!(level(16_384, 16_384, 30, 1), 31);
    }

    #[test]
    fn colours_become_limited_range_bt709() {
        let mut planes = [vec![0; 4], vec![0; 1], vec![0; 1]];
        let mut of = |rgb: [u8; 3]| {
            to_yuv420(&rgb.repeat(4), 2, 2, &mut planes);
            [planes[0][0], planes[1][0], planes[2][0]]
        };
        assert_eq!(of([0, 0, 0]), [16, 128, 128]);
        assert_eq!(of([255, 255, 255]), [235, 128, 128]);
        // The standard's own primaries.
        assert_eq!(of([255, 0, 0]), [63, 102, 240]);
        assert_eq!(of([0, 255, 0]), [173, 42, 26]);
        assert_eq!(of([0, 0, 255]), [32, 240, 118]);
    }
}
