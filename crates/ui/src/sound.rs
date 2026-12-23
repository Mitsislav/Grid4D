//! The document's sound (see `docs/reference/animation-sound.md`): its file
//! decoded in the background, and heard along the animation.
//!
//! The timeline leads. [`Player::follow`] says once a frame which second of
//! the sound should be heard now; the [`Voice`], called by the audio device,
//! keeps to it: it plays on by itself, jumps when it is off by more than
//! [`SYNC`], and falls silent when the editor stops saying anything. The
//! device lives on a thread of its own, so one that is slow, missing or
//! unplugged never holds the editor up.

use std::{
    path::PathBuf,
    sync::{
        Arc, Mutex, MutexGuard, PoisonError,
        mpsc::{self, Receiver, RecvTimeoutError, Sender, TryRecvError},
    },
    thread,
    time::{Duration, Instant, SystemTime},
};

use grid4d_io::{IoError, MAX_SOUND_BYTES, Resampler, SoundData};
use grid4d_scene::{Document, Playback, Sound, TextureSource};

use crate::i18n::{key, tr};

/// How often a linked file is checked for changes.
const CHECK_EVERY: Duration = Duration::from_secs(1);
/// The threads that decode sounds: a damaged file that makes a decoder panic
/// there is an error message, not a crash (see [`crate::crash`]).
pub(crate) const READER: &str = "grid4d sound file";

/// Why a sound cannot be used.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Unreadable {
    /// The linked file does not exist.
    Missing,
    /// It exists, but cannot be read as a sound.
    Failed(String),
}

/// Reads and decodes the sound of `source`.
pub fn read(source: &TextureSource) -> Result<SoundData, Unreadable> {
    let source = source.clone();
    let failed = || Unreadable::Failed("the sound could not be read".into());
    thread::Builder::new()
        .name(READER.into())
        .spawn(move || load(&source).0)
        .map_err(|_| failed())?
        .join()
        .unwrap_or_else(|_| Err(failed()))
}

/// The sound of `source`, and when its file was last changed.
fn load(source: &TextureSource) -> (Result<SoundData, Unreadable>, Option<SystemTime>) {
    let failed = |err: IoError| Unreadable::Failed(err.to_string());
    match source {
        TextureSource::Embedded { bytes, .. } => {
            let decoded = grid4d_io::decode_sound(bytes, &source.extension()).map_err(failed);
            (decoded, None)
        }
        TextureSource::Linked(path) => {
            let Ok(about) = std::fs::metadata(path) else {
                return (Err(Unreadable::Missing), None);
            };
            let decoded = if about.len() > MAX_SOUND_BYTES {
                Err(Unreadable::Failed("the file is too large".into()))
            } else {
                grid4d_io::read_file(path)
                    .map_err(failed)
                    .and_then(|bytes| grid4d_io::decode_sound(&bytes.into(), &source.extension()).map_err(failed))
            };
            (decoded, about.modified().ok())
        }
    }
}

/// What is known of the document's sound.
#[derive(Clone, Copy, Debug)]
pub enum Status<'a> {
    /// The document has none.
    None,
    /// Being read and decoded.
    Loading,
    Ready(&'a Arc<SoundData>),
    Missing,
    Failed(&'a str),
}

type Loaded = (Result<SoundData, Unreadable>, Option<SystemTime>);

/// The sound file being kept.
#[derive(Debug)]
struct Entry {
    source: TextureSource,
    /// `None` until the first load is done.
    state: Option<Result<Arc<SoundData>, Unreadable>>,
    /// The load in flight.
    loading: Option<Receiver<Loaded>>,
    /// The file's modification time when it was last read.
    modified: Option<SystemTime>,
    checked: Instant,
}

impl Entry {
    fn new(source: &TextureSource) -> Self {
        let mut entry = Self {
            source: source.clone(),
            state: None,
            loading: None,
            modified: None,
            checked: Instant::now(),
        };
        entry.start();
        entry
    }

    /// Reads the file on a thread; what is known stays until it is done.
    fn start(&mut self) {
        let (sender, receiver) = mpsc::channel();
        let source = self.source.clone();
        // Without a thread the receiver finds its sender gone.
        let _ = thread::Builder::new().name(READER.into()).spawn(move || {
            let _ = sender.send(load(&source));
        });
        self.loading = Some(receiver);
        self.checked = Instant::now();
    }

    /// Takes a finished load; looks at a linked file again now and then.
    fn update(&mut self) {
        if let Some(loading) = &self.loading {
            let (state, modified) = match loading.try_recv() {
                Ok(done) => done,
                Err(TryRecvError::Empty) => return,
                Err(TryRecvError::Disconnected) => {
                    (Err(Unreadable::Failed("the sound could not be read".into())), None)
                }
            };
            self.state = Some(state.map(Arc::new));
            self.modified = modified;
            self.loading = None;
        } else if let TextureSource::Linked(path) = &self.source
            && self.checked.elapsed() >= CHECK_EVERY
        {
            self.checked = Instant::now();
            if std::fs::metadata(path).and_then(|m| m.modified()).ok() != self.modified {
                self.start();
            }
        }
    }
}

/// The document's sound, decoded, and its playing (editor state).
#[derive(Debug)]
pub struct Player {
    /// Play Sound, the speaker beside the Loop button.
    pub on: bool,
    entry: Option<Entry>,
    /// Something to hear it with (the binary's; tests stay silent).
    speakers: bool,
    device: Option<Speakers>,
    shared: Arc<Shared>,
    /// The frame at the last [`Self::follow`], to notice scrubbing.
    seen: Option<i32>,
    /// It said "play" the last time.
    playing: bool,
}

impl Default for Player {
    fn default() -> Self {
        Self {
            on: true,
            entry: None,
            speakers: false,
            device: None,
            shared: Arc::default(),
            seen: None,
            playing: false,
        }
    }
}

impl Player {
    /// Lets sounds be heard: the device opens with the first one.
    pub fn use_speakers(&mut self) {
        self.speakers = true;
    }

    /// Follows the document's sound: loads a new or changed one, forgets one
    /// that is gone. Returns `true` while it is loading (keep repainting).
    pub fn update(&mut self, sound: Option<&Sound>) -> bool {
        match sound {
            None => self.entry = None,
            Some(sound) => match &mut self.entry {
                Some(entry) if entry.source == sound.source => entry.update(),
                entry => *entry = Some(Entry::new(&sound.source)),
            },
        }
        self.entry.as_ref().is_some_and(|entry| entry.loading.is_some())
    }

    #[must_use]
    pub fn status(&self) -> Status<'_> {
        match self.entry.as_ref().map(|entry| &entry.state) {
            None => Status::None,
            Some(None) => Status::Loading,
            Some(Some(Ok(data))) => Status::Ready(data),
            Some(Some(Err(Unreadable::Missing))) => Status::Missing,
            Some(Some(Err(Unreadable::Failed(why)))) => Status::Failed(why),
        }
    }

    /// The linked file of the sound, if it is one.
    #[must_use]
    pub fn file(sound: &Sound) -> Option<&PathBuf> {
        match &sound.source {
            TextureSource::Linked(path) => Some(path),
            TextureSource::Embedded { .. } => None,
        }
    }

    /// Why nothing can be heard, if the device could not be used.
    #[must_use]
    pub fn trouble(&self) -> Option<String> {
        match &*self.shared.device() {
            Device::Failed(why) => Some(tr(why).to_owned()),
            Device::Closed | Device::Open(_) => None,
        }
    }

    /// Says what should be heard now: the sound at the document's time while
    /// it plays forwards, a moment of it when the playhead is `dragged` to
    /// another frame, else nothing.
    pub fn follow(&mut self, doc: &Document, dragged: bool) {
        let frame = doc.time.frame();
        let moved = self.seen.replace(frame).is_some_and(|seen| seen != frame);
        let heard = doc.sound.as_ref().filter(|sound| self.on && sound.volume > 0);
        let data = match self.entry.as_ref().map(|entry| &entry.state) {
            Some(Some(Ok(data))) => Some(data),
            _ => None,
        };
        if self.entry.is_none() && self.device.is_some() {
            // The device, and the decoded sound it holds, go with the sound.
            self.device = None;
            self.shared = Arc::default();
        }
        let (Some(sound), Some(data)) = (heard, data) else {
            self.quiet();
            return;
        };
        if self.speakers && self.device.is_none() {
            self.device = Speakers::new(&self.shared);
        }
        let forwards = doc.time.playback() == Playback::Forward;
        let scrubbed = dragged && moved && !doc.time.is_playing();
        if !forwards && !scrubbed {
            // A scrubbed moment ends by itself.
            if self.playing {
                self.quiet();
            }
            return;
        }
        let Device::Open(rate) = *self.shared.device() else {
            // Opening, or none: another try whenever playing starts.
            self.wake(forwards);
            return;
        };
        let now = Instant::now();
        let mut order = self.shared.order();
        let known = order
            .tune
            .as_ref()
            .is_some_and(|tune| Arc::ptr_eq(&tune.data, data) && tune.rate == rate);
        if !known {
            order.tune = Some(Arc::new(Tune {
                data: Arc::clone(data),
                resampler: Resampler::new(data.rate(), rate),
                rate,
            }));
        }
        order.seconds = sound.seconds_at(doc.time.frame_f64(), doc.time.fps());
        order.said = now;
        order.until = now + if forwards { STALE } else { SCRUB };
        order.gain = sound.gain();
        drop(order);
        self.wake(forwards);
    }

    /// Tells the device's thread that something is to be heard.
    fn wake(&mut self, playing: bool) {
        if (!self.playing || !playing)
            && let Some(device) = &self.device
        {
            let _ = device.news.send(News::Wake);
        }
        self.playing = playing;
    }

    fn quiet(&mut self) {
        let mut order = self.shared.order();
        order.until = order.said;
        drop(order);
        self.playing = false;
    }
}

/// The sound as the device plays it.
#[derive(Debug)]
struct Tune {
    data: Arc<SoundData>,
    /// From its rate to the device's.
    resampler: Resampler,
    rate: u32,
}

/// What should be heard, as the editor said last.
#[derive(Clone, Debug)]
struct Order {
    tune: Option<Arc<Tune>>,
    /// The second of the sound at the moment it was `said`.
    seconds: f64,
    said: Instant,
    /// Silence from here on.
    until: Instant,
    gain: f32,
}

#[derive(Clone, Debug, PartialEq, Eq)]
enum Device {
    /// Not opened, or not yet.
    Closed,
    /// Playing this many samples a second.
    Open(u32),
    Failed(String),
}

#[derive(Debug)]
struct Shared {
    order: Mutex<Order>,
    device: Mutex<Device>,
}

impl Default for Shared {
    fn default() -> Self {
        let now = Instant::now();
        Self {
            order: Mutex::new(Order {
                tune: None,
                seconds: 0.0,
                said: now,
                until: now,
                gain: 1.0,
            }),
            device: Mutex::new(Device::Closed),
        }
    }
}

impl Shared {
    fn order(&self) -> MutexGuard<'_, Order> {
        self.order.lock().unwrap_or_else(PoisonError::into_inner)
    }

    fn device(&self) -> MutexGuard<'_, Device> {
        self.device.lock().unwrap_or_else(PoisonError::into_inner)
    }
}

/// The sound may be this far from the timeline before it jumps, in seconds.
const SYNC: f64 = 0.08;
/// Silence when the editor has said nothing for this long (its playback
/// slows down when a frame takes longer than a quarter of a second).
const STALE: Duration = Duration::from_millis(300);
/// How long a scrubbed frame sounds.
const SCRUB: Duration = Duration::from_millis(80);
/// Seconds from silence to full volume, so that nothing clicks.
const FADE: f32 = 0.005;

/// The sound as it leaves the editor: called by the device whenever it needs
/// more. It never waits: while the editor is saying something new, the last
/// thing it said still holds.
struct Voice {
    shared: Arc<Shared>,
    order: Order,
    rate: u32,
    /// Where it is, in samples of the sound; `None` while silent.
    position: Option<f64>,
    /// From 0 (silent) to 1.
    level: f32,
    gain: f32,
}

impl Voice {
    fn new(shared: Arc<Shared>, rate: u32) -> Self {
        let order = shared.order().clone();
        Self {
            shared,
            order,
            rate,
            position: None,
            level: 0.0,
            gain: 1.0,
        }
    }

    /// Fills `out` (`channels` a sample) with what the device asks for `now`.
    /// It will be heard `ahead` later.
    fn fill(&mut self, out: &mut [f32], channels: usize, now: Instant, ahead: Duration) {
        if let Ok(order) = self.shared.order.try_lock() {
            self.order.clone_from(&order);
        }
        out.fill(0.0);
        let tune = self.order.tune.as_ref().filter(|tune| tune.rate == self.rate);
        let Some(tune) = tune else {
            (self.position, self.level) = (None, 0.0);
            return;
        };
        let own = f64::from(tune.data.rate());
        // Where the timeline is, in the sound's samples.
        let target = (now < self.order.until).then(|| {
            let since = now.saturating_duration_since(self.order.said).as_secs_f64();
            (self.order.seconds + since + ahead.as_secs_f64()) * own
        });
        let step = 1.0 / (FADE * self.rate as f32);
        // Off: it fades out, and in again at the right place.
        let mut jump = match (self.position, target) {
            (Some(position), Some(target)) => (position - target).abs() > SYNC * own,
            _ => target.is_some(),
        };
        if self.position.is_none() {
            self.gain = self.order.gain;
        }
        for (i, frame) in (0u32..).zip(out.chunks_exact_mut(channels.max(1))) {
            if self.level <= 0.0 {
                match target {
                    Some(target) if jump => {
                        let place = target + f64::from(i) * tune.resampler.step();
                        // Equal rates copy whole samples.
                        self.position = Some(place.round());
                        jump = false;
                    }
                    Some(_) => {}
                    None => {
                        self.position = None;
                        return;
                    }
                }
            }
            let Some(position) = &mut self.position else { return };
            let louder = target.is_some() && !jump;
            self.level = (self.level + if louder { step } else { -step }).clamp(0.0, 1.0);
            // A changed volume glides.
            self.gain += (self.order.gain - self.gain) * 0.002;
            let sides = tune
                .resampler
                .at(tune.data.samples(), *position)
                .map(|v| (v * self.gain).clamp(-1.0, 1.0) * self.level);
            *position += tune.resampler.step();
            match frame {
                [one] => *one = (sides[0] + sides[1]) * 0.5,
                [left, right, ..] => (*left, *right) = (sides[0], sides[1]),
                [] => {}
            }
        }
    }
}

/// What the device's thread waits for.
enum News {
    /// Something is to be heard.
    Wake,
    /// The device was lost.
    Lost,
    /// The editor is gone.
    Quit,
}

/// The thread that owns the audio device.
#[derive(Debug)]
struct Speakers {
    news: Sender<News>,
}

impl std::fmt::Debug for News {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str("News")
    }
}

impl Speakers {
    fn new(shared: &Arc<Shared>) -> Option<Self> {
        let (news, inbox) = mpsc::channel();
        let (shared, sender) = (Arc::clone(shared), news.clone());
        thread::Builder::new()
            .name("grid4d sound".into())
            .spawn(move || output::run(&shared, &sender, &inbox))
            .ok()?;
        Some(Self { news })
    }
}

impl Drop for Speakers {
    fn drop(&mut self) {
        let _ = self.news.send(News::Quit);
    }
}

/// The audio device itself (`cpal`: WASAPI, Core Audio, ALSA).
mod output {
    use cpal::{
        ErrorKind, FromSample, OutputCallbackInfo, SampleFormat, SizedSample, Stream, StreamConfig,
        traits::{DeviceTrait, HostTrait, StreamTrait},
    };

    use super::{Arc, Device, Duration, Instant, News, Receiver, RecvTimeoutError, Sender, Shared, Voice, key};

    /// The device rests after this long without anything to play.
    const REST: Duration = Duration::from_secs(5);
    /// The most samples (of all channels) made at a time.
    const PIECE: usize = 4_096;

    /// Keeps the device open and awake while there is something to hear.
    /// Without one it tries again whenever playing starts.
    pub(super) fn run(shared: &Arc<Shared>, news: &Sender<News>, inbox: &Receiver<News>) {
        let mut stream = open(shared, news);
        let mut awake = stream.is_some();
        loop {
            match inbox.recv_timeout(REST) {
                Ok(News::Wake) => {
                    if stream.is_none() {
                        stream = open(shared, news);
                        awake = stream.is_some();
                    } else if let Some(stream) = stream.as_ref().filter(|_| !awake) {
                        awake = stream.play().is_ok();
                    }
                }
                Ok(News::Lost) => {
                    drop(stream.take());
                    // Another device may have taken over.
                    stream = open(shared, news);
                    awake = stream.is_some();
                    if stream.is_none() {
                        log::info!("the sound device is gone");
                    }
                }
                Ok(News::Quit) | Err(RecvTimeoutError::Disconnected) => return,
                Err(RecvTimeoutError::Timeout) => {
                    let idle = shared.order().until + REST < Instant::now();
                    if let Some(stream) = stream.as_ref().filter(|_| awake && idle) {
                        awake = stream.pause().is_err();
                    }
                }
            }
        }
    }

    /// Opens the system's own choice of device, at its own rate.
    fn open(shared: &Arc<Shared>, news: &Sender<News>) -> Option<Stream> {
        let opened = try_open(shared, news);
        *shared.device() = match &opened {
            Ok((_, rate)) => Device::Open(*rate),
            Err(why) => {
                log::warn!("no sound: {why}");
                Device::Failed(why.clone())
            }
        };
        opened.ok().map(|(stream, _)| stream)
    }

    fn try_open(shared: &Arc<Shared>, news: &Sender<News>) -> Result<(Stream, u32), String> {
        let device = cpal::default_host()
            .default_output_device()
            .ok_or(key("there is no sound device"))?;
        let supported = device.default_output_config().map_err(|err| err.to_string())?;
        let config = supported.config();
        let rate = config.sample_rate;
        let voice = Voice::new(Arc::clone(shared), rate);
        let stream = match supported.sample_format() {
            SampleFormat::F32 => build::<f32>(&device, config, voice, news),
            SampleFormat::F64 => build::<f64>(&device, config, voice, news),
            SampleFormat::I8 => build::<i8>(&device, config, voice, news),
            SampleFormat::I16 => build::<i16>(&device, config, voice, news),
            SampleFormat::I24 => build::<cpal::I24>(&device, config, voice, news),
            SampleFormat::I32 => build::<i32>(&device, config, voice, news),
            SampleFormat::U8 => build::<u8>(&device, config, voice, news),
            SampleFormat::U16 => build::<u16>(&device, config, voice, news),
            SampleFormat::U32 => build::<u32>(&device, config, voice, news),
            other => return Err(format!("the sound device takes only {other} samples")),
        }
        .and_then(|stream| stream.play().map(|()| stream))
        .map_err(|err| err.to_string())?;
        Ok((stream, rate))
    }

    fn build<T: SizedSample + FromSample<f32>>(
        device: &cpal::Device,
        config: StreamConfig,
        mut voice: Voice,
        news: &Sender<News>,
    ) -> Result<Stream, cpal::Error> {
        let channels = usize::from(config.channels).max(1);
        let mut piece = vec![0.0f32; PIECE.next_multiple_of(channels)];
        let news = news.clone();
        device.build_output_stream(
            config,
            move |out: &mut [T], info: &OutputCallbackInfo| {
                // When this will come out of the speakers.
                let stamp = info.timestamp();
                let latency = stamp
                    .playback
                    .duration_since(stamp.callback)
                    .min(Duration::from_millis(500));
                let mut now = Instant::now();
                for out in out.chunks_mut(piece.len()) {
                    let piece = &mut piece[..out.len()];
                    voice.fill(piece, channels, now, latency);
                    for (out, &value) in out.iter_mut().zip(piece.iter()) {
                        *out = T::from_sample(value);
                    }
                    let samples = (out.len() / channels) as f64;
                    now += Duration::from_secs_f64(samples / f64::from(voice.rate.max(1)));
                }
            },
            move |err| match err.kind() {
                // It goes on playing.
                ErrorKind::DeviceChanged | ErrorKind::RealtimeDenied | ErrorKind::Xrun => {}
                _ => {
                    log::warn!("sound: {err}");
                    let _ = news.send(News::Lost);
                }
            },
            None,
        )
    }
}

#[cfg(test)]
pub(crate) mod tests {
    use super::*;

    /// A WAV file: `seconds` of a rising line, 8 000 samples a second.
    pub(crate) fn wav(seconds: f64) -> Vec<u8> {
        let count = (seconds * 8_000.0) as u32;
        let mut file = Vec::new();
        file.extend(b"RIFF");
        file.extend((36 + count * 2).to_le_bytes());
        file.extend(b"WAVEfmt ");
        file.extend(16u32.to_le_bytes());
        for value in [1u16, 1] {
            file.extend(value.to_le_bytes());
        }
        file.extend(8_000u32.to_le_bytes());
        file.extend(16_000u32.to_le_bytes());
        for value in [2u16, 16] {
            file.extend(value.to_le_bytes());
        }
        file.extend(b"data");
        file.extend((count * 2).to_le_bytes());
        for i in 0..count {
            file.extend(i16::try_from(i % 32_000).unwrap().to_le_bytes());
        }
        file
    }

    pub(crate) fn embedded(seconds: f64) -> Sound {
        Sound::new(TextureSource::Embedded {
            file_name: "line.wav".into(),
            bytes: wav(seconds).into(),
        })
    }

    fn loaded(player: &mut Player, sound: &Sound) {
        let started = Instant::now();
        while player.update(Some(sound)) {
            assert!(started.elapsed() < Duration::from_secs(20), "the sound loads");
            thread::sleep(Duration::from_millis(1));
        }
    }

    /// The document, its sound loaded, and a "device" of 8 000 samples a
    /// second.
    fn playing(seconds: f64) -> (Document, Player, Voice) {
        let mut doc = Document::new("Sound");
        doc.sound = Some(embedded(seconds));
        let mut player = Player::default();
        loaded(&mut player, doc.sound.as_ref().unwrap());
        *player.shared.device() = Device::Open(8_000);
        let voice = Voice::new(Arc::clone(&player.shared), 8_000);
        (doc, player, voice)
    }

    /// The second of the sound that `value` belongs to.
    fn second(value: f32) -> f64 {
        f64::from(value) * 32_768.0 / 8_000.0
    }

    #[test]
    fn it_plays_what_the_timeline_shows_and_stops_with_it() {
        let (mut doc, mut player, mut voice) = playing(3.0);
        let mut out = [0.0; 1_600];
        // Nothing until it plays.
        player.follow(&doc, false);
        voice.fill(&mut out, 2, Instant::now(), Duration::ZERO);
        assert!(out.iter().all(|v| *v == 0.0));

        doc.time.set_frame(30);
        doc.time.play_forward();
        player.follow(&doc, false);
        let said = player.shared.order().said;
        voice.fill(&mut out, 2, said, Duration::ZERO);
        // A tenth of a second from second 1 on, faded in, both sides alike.
        assert!((second(out[1_598]) - 1.1).abs() < 0.001, "{}", second(out[1_598]));
        assert_eq!(out[1_598], out[1_599]);
        assert!(out[0].abs() < 0.01, "from silence");

        // It goes on by itself, a little late or early.
        voice.fill(&mut out, 2, said + Duration::from_millis(130), Duration::ZERO);
        assert!((second(out[0]) - 1.1).abs() < 0.001);
        // The editor says nothing for a while: silence.
        voice.fill(&mut out, 2, said + Duration::from_millis(400), Duration::ZERO);
        assert!(out[200..].iter().all(|v| *v == 0.0));
        voice.fill(&mut out, 2, said + Duration::from_millis(500), Duration::ZERO);
        assert!(out.iter().all(|v| *v == 0.0));

        // Stopped: silence at once (after the fade).
        player.follow(&doc, false);
        voice.fill(&mut out, 2, Instant::now(), Duration::ZERO);
        doc.time.stop();
        player.follow(&doc, false);
        voice.fill(&mut out, 2, Instant::now(), Duration::ZERO);
        assert!(out[200..].iter().all(|v| *v == 0.0));
    }

    #[test]
    fn a_jump_a_later_start_and_the_volume_are_heard_at_once() {
        let (mut doc, mut player, mut voice) = playing(3.0);
        let mut out = [0.0; 1_600];
        doc.time.play_forward();
        let mut hear = |doc: &Document, voice: &mut Voice| {
            player.follow(doc, false);
            let said = player.shared.order().said;
            voice.fill(&mut out, 2, said, Duration::ZERO);
            out
        };
        hear(&doc, &mut voice);
        // As after a loop, or a click on the ruler.
        doc.time.set_frame(60);
        doc.time.play_forward();
        let heard = hear(&doc, &mut voice);
        assert!((second(heard[1_598]) - 2.1).abs() < 0.001);
        // No step on the way: it fades.
        let step = heard
            .as_chunks::<2>()
            .0
            .iter()
            .map(|s| s[0])
            .collect::<Vec<_>>()
            .windows(2)
            .map(|w| (w[1] - w[0]).abs())
            .fold(0.0, f32::max);
        assert!(step < 0.03, "{step}");

        doc.sound.as_mut().unwrap().start = 30;
        let heard = hear(&doc, &mut voice);
        assert!((second(heard[1_598]) - 1.1).abs() < 0.001);
        // Not begun: silence.
        doc.sound.as_mut().unwrap().start = 90;
        hear(&doc, &mut voice);
        assert!(hear(&doc, &mut voice).iter().all(|v| *v == 0.0));

        doc.sound.as_mut().unwrap().start = 30;
        doc.sound.as_mut().unwrap().volume = 50;
        for _ in 0..5 {
            hear(&doc, &mut voice);
        }
        let heard = hear(&doc, &mut voice);
        assert!(
            (second(heard[1_598]) * 2.0 - 1.1).abs() < 0.01,
            "{}",
            second(heard[1_598])
        );
        doc.sound.as_mut().unwrap().volume = 0;
        hear(&doc, &mut voice);
        assert!(hear(&doc, &mut voice).iter().all(|v| *v == 0.0));
    }

    #[test]
    fn backwards_and_off_are_silent_and_scrubbing_is_a_moment() {
        let (mut doc, mut player, mut voice) = playing(3.0);
        let mut out = [0.0; 800];
        doc.time.set_frame(45);
        doc.time.play_backward();
        player.follow(&doc, false);
        voice.fill(&mut out, 1, Instant::now(), Duration::ZERO);
        assert!(out.iter().all(|v| *v == 0.0), "backwards");
        doc.time.play_forward();
        player.on = false;
        player.follow(&doc, false);
        voice.fill(&mut out, 1, Instant::now(), Duration::ZERO);
        assert!(out.iter().all(|v| *v == 0.0), "off");
        player.on = true;
        doc.time.stop();

        // Another frame without the pointer down says nothing (a new range).
        doc.time.set_frame(50);
        player.follow(&doc, false);
        voice.fill(&mut out, 1, Instant::now(), Duration::ZERO);
        assert!(out.iter().all(|v| *v == 0.0));
        doc.time.set_frame(60);
        player.follow(&doc, true);
        let said = player.shared.order().said;
        voice.fill(&mut out, 1, said, Duration::ZERO);
        assert!((second(out[799]) - 2.1).abs() < 0.001);
        // The pointer rests: the moment ends.
        player.follow(&doc, true);
        voice.fill(&mut out, 1, said + SCRUB, Duration::ZERO);
        assert!(out[100..].iter().all(|v| *v == 0.0));
    }

    #[test]
    fn files_are_loaded_followed_and_forgotten() {
        let dir = std::env::temp_dir().join(format!("grid4d-sound-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();
        let path = dir.join("beat.wav");
        let sound = Sound::new(TextureSource::Linked(path.clone()));
        let mut player = Player::default();
        assert!(matches!(player.status(), Status::None));
        assert!(player.update(Some(&sound)));
        assert!(matches!(player.status(), Status::Loading));
        loaded(&mut player, &sound);
        assert!(matches!(player.status(), Status::Missing));

        // It appears, then changes into something else.
        let again = |player: &mut Player| {
            player.entry.as_mut().unwrap().checked = Instant::now() - CHECK_EVERY;
            assert!(player.update(Some(&sound)), "read again");
            loaded(player, &sound);
        };
        std::fs::write(&path, wav(0.5)).unwrap();
        again(&mut player);
        assert!(matches!(player.status(), Status::Ready(data) if (data.seconds() - 0.5).abs() < 1e-6));
        std::fs::remove_file(&path).unwrap();
        again(&mut player);
        std::fs::write(&path, b"no sound").unwrap();
        again(&mut player);
        assert!(matches!(player.status(), Status::Failed(_)));
        assert!(matches!(read(&sound.source), Err(Unreadable::Failed(_))));

        assert!(!player.update(None));
        assert!(matches!(player.status(), Status::None));
        let _ = std::fs::remove_dir_all(dir);
    }

    /// Plays a second of silence on this machine's own device, if it has one.
    #[test]
    #[ignore = "opens the sound device"]
    fn the_real_device_opens_and_rests() {
        let mut doc = Document::new("Sound");
        let mut sound = embedded(3.0);
        // Far below hearing.
        sound.volume = 1;
        doc.sound = Some(sound);
        let mut player = Player::default();
        player.use_speakers();
        loaded(&mut player, doc.sound.as_ref().unwrap());
        doc.time.play_forward();
        let started = Instant::now();
        while started.elapsed() < Duration::from_secs(2) {
            doc.time.advance(0.01);
            player.follow(&doc, false);
            thread::sleep(Duration::from_millis(10));
        }
        eprintln!("device: {:?}", player.shared.device());
        assert!(*player.shared.device() != Device::Closed);
    }
}
