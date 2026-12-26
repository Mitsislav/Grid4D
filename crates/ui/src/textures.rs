//! The document's texture pictures, loaded in the background (see
//! `docs/reference/material-textures.md`): one worker thread reads and decodes
//! them (`grid4d_io::decode_texture`, mip-maps included) while the interface
//! keeps drawing. [`TextureCache::update`] runs once a frame (from
//! `commands::apply_pending`): it starts loads for new or changed textures,
//! notices files that changed, appeared or vanished on disk (checked at most
//! once a second each), and forgets textures the document no longer has.
//! Loading never changes the document. Each decoded picture also gives the
//! path tracer its full-size level (sharing the pixels): [`TextureCache::pictures`].

use std::{
    collections::HashMap,
    path::PathBuf,
    sync::{
        Arc,
        mpsc::{self, Receiver, Sender},
    },
    thread,
    time::{Duration, Instant, SystemTime},
};

use grid4d_eval::Ambient;
use grid4d_geom::deformers::{DisplaceSource, GreyPicture};
use grid4d_io::{Pixels, TextureImage};
use grid4d_raytrace::{Picture, Pictures, Texels};
use grid4d_scene::{ColorSpace, ObjectKind, Scene, Texture, TextureId, TextureSource, Textures};

/// How often a linked file is checked for changes.
const CHECK_EVERY: Duration = Duration::from_secs(1);

/// What the cache knows of a texture's picture.
#[derive(Clone, Copy, Debug)]
pub enum Status<'a> {
    /// Not there yet (being read and decoded).
    Loading,
    /// Decoded; `version` changes whenever the picture does.
    Ready { image: &'a TextureImage, version: u64 },
    /// A linked file that does not exist.
    Missing,
    /// The file exists but cannot be read as a picture.
    Failed(&'a str),
}

/// Where a load reads from.
#[derive(Clone, Debug)]
enum Input {
    File(PathBuf),
    Bytes(Arc<[u8]>),
}

impl Input {
    fn of(source: &TextureSource) -> Self {
        match source {
            TextureSource::Linked(path) => Self::File(path.clone()),
            TextureSource::Embedded { bytes, .. } => Self::Bytes(Arc::clone(bytes)),
        }
    }

    /// `true` if this is still where `source` reads from (no allocation).
    fn matches(&self, source: &TextureSource) -> bool {
        match (self, source) {
            (Self::File(a), TextureSource::Linked(b)) => a == b,
            (Self::Bytes(a), TextureSource::Embedded { bytes, .. }) => Arc::ptr_eq(a, bytes),
            (Self::File(_), TextureSource::Embedded { .. }) | (Self::Bytes(_), TextureSource::Linked(_)) => false,
        }
    }
}

#[derive(Debug)]
enum State {
    Loading,
    /// Decoded, the full-size level as the path tracer reads it, and the
    /// light it gives all round as an Environment.
    Ready(Arc<TextureImage>, Option<Arc<Picture>>, Option<Ambient>),
    Missing,
    Failed(String),
}

#[derive(Debug)]
struct Entry {
    input: Input,
    color_space: ColorSpace,
    state: State,
    /// The file's modification time when it was last read (`None`: no file).
    modified: Option<SystemTime>,
    checked: Instant,
    /// Bumped with every result, so views can tell a new picture.
    version: u64,
    /// The latest load asked for, to ignore results of older ones.
    ticket: u64,
    /// The load whose result is shown (≠ `ticket`: one is in flight).
    shown: u64,
    used: bool,
}

struct Job {
    id: TextureId,
    ticket: u64,
    input: Input,
    color_space: ColorSpace,
}

struct Done {
    id: TextureId,
    ticket: u64,
    modified: Option<SystemTime>,
    state: State,
}

#[derive(Debug)]
struct Worker {
    jobs: Sender<Job>,
    done: Receiver<Done>,
}

impl std::fmt::Debug for Job {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("Job").field("id", &self.id).finish_non_exhaustive()
    }
}

impl std::fmt::Debug for Done {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("Done").field("id", &self.id).finish_non_exhaustive()
    }
}

/// The decoded pictures of the document's textures (editor state, never saved).
#[derive(Debug, Default)]
pub struct TextureCache {
    stamp: Option<(TextureId, u64, Arc<GreyPicture>)>,
    entries: HashMap<TextureId, Entry>,
    worker: Option<Worker>,
    tickets: u64,
}

impl TextureCache {
    /// One converted picture for the active brush, invalidated on reload.
    pub(crate) fn stamp(&mut self, id: TextureId, texture: &Texture) -> Option<Arc<GreyPicture>> {
        let Status::Ready { version, .. } = self.status(id, texture) else {
            return None;
        };
        if let Some((key, v, picture)) = &self.stamp
            && *key == id
            && *v == version
        {
            return Some(Arc::clone(picture));
        }
        let State::Ready(_, Some(picture), _) = &self.entries.get(&id)?.state else {
            return None;
        };
        let grey = Arc::new(grey_of(picture));
        self.stamp = Some((id, version, Arc::clone(&grey)));
        Some(grey)
    }

    /// Takes finished loads, starts new ones and forgets textures that are
    /// gone. Returns `true` while something is loading (keep repainting).
    pub fn update(&mut self, textures: &Textures) -> bool {
        self.receive();
        for entry in self.entries.values_mut() {
            entry.used = false;
        }
        let now = Instant::now();
        for (id, texture) in textures.iter() {
            let current = self
                .entries
                .get(&id)
                .is_some_and(|e| e.input.matches(&texture.source) && e.color_space == texture.color_space);
            if !current {
                self.start(id, texture, now);
                continue;
            }
            let Some(entry) = self.entries.get_mut(&id) else {
                continue;
            };
            entry.used = true;
            // A linked file is looked at again now and then: changed,
            // appeared or vanished, it is read again.
            let mut changed = false;
            if let Input::File(path) = &entry.input
                && !matches!(entry.state, State::Loading)
                && now.duration_since(entry.checked) >= CHECK_EVERY
            {
                entry.checked = now;
                let modified = std::fs::metadata(path).and_then(|m| m.modified()).ok();
                changed = modified != entry.modified;
            }
            if changed {
                self.start(id, texture, now);
            }
        }
        self.entries.retain(|_, entry| entry.used);
        self.entries.values().any(|e| e.shown != e.ticket)
    }

    /// The picture of `texture` (`id` in the document), as far as it is known.
    #[must_use]
    pub fn status(&self, id: TextureId, texture: &Texture) -> Status<'_> {
        match self.entries.get(&id) {
            Some(entry) if entry.input.matches(&texture.source) && entry.color_space == texture.color_space => {
                match &entry.state {
                    State::Loading => Status::Loading,
                    State::Ready(image, ..) => Status::Ready {
                        image,
                        version: entry.version,
                    },
                    State::Missing => Status::Missing,
                    State::Failed(message) => Status::Failed(message),
                }
            }
            _ => Status::Loading,
        }
    }

    /// The pictures of `textures` decoded so far, for a render (shared, not
    /// copied). Textures still loading, missing or broken have none.
    #[must_use]
    pub fn pictures(&self, textures: &Textures) -> Pictures {
        let mut pictures = Pictures::new();
        for (id, texture) in textures.iter() {
            if let Some(entry) = self.entries.get(&id)
                && entry.input.matches(&texture.source)
                && entry.color_space == texture.color_space
                && let State::Ready(_, Some(picture), _) = &entry.state
            {
                pictures.insert(id, Arc::clone(picture));
            }
        }
        pictures
    }

    /// The light texture `id`'s picture gives all round as an Environment
    /// (in the picture's own frame), once it is decoded.
    #[must_use]
    pub fn ambient(&self, id: TextureId) -> Option<Ambient> {
        match self.entries.get(&id).map(|entry| &entry.state) {
            Some(State::Ready(_, _, ambient)) => *ambient,
            _ => None,
        }
    }

    /// The version of the picture of texture `id` (changes with every
    /// result), if the cache knows the texture.
    #[must_use]
    pub fn version(&self, id: TextureId) -> Option<u64> {
        self.entries.get(&id).map(|entry| entry.version)
    }

    /// How many of `textures` are linked to files that do not exist.
    #[must_use]
    pub fn missing(&self, textures: &Textures) -> usize {
        textures
            .iter()
            .filter(|&(id, texture)| matches!(self.status(id, texture), Status::Missing))
            .count()
    }

    /// Asks the worker to load `texture` (a fresh ticket: older results are
    /// ignored); the entry keeps its last picture until the new one arrives.
    fn start(&mut self, id: TextureId, texture: &Texture, now: Instant) {
        self.tickets += 1;
        let ticket = self.tickets;
        let input = Input::of(&texture.source);
        let job = Job {
            id,
            ticket,
            input: input.clone(),
            color_space: texture.color_space,
        };
        let same = self
            .entries
            .get(&id)
            .is_some_and(|e| e.input.matches(&texture.source) && e.color_space == texture.color_space);
        let entry = self.entries.entry(id).or_insert_with(|| Entry {
            input: input.clone(),
            color_space: texture.color_space,
            state: State::Loading,
            modified: None,
            checked: now,
            version: 0,
            ticket,
            shown: 0,
            used: true,
        });
        if !same {
            // Another file or colour space: what was shown no longer applies.
            entry.input = input;
            entry.color_space = texture.color_space;
            entry.state = State::Loading;
        }
        entry.ticket = ticket;
        entry.checked = now;
        entry.used = true;
        if let Some(job) = self.send(job) {
            // No worker thread: load here (slower, but never stuck).
            let done = load(job);
            self.finish(done);
        }
    }

    /// Hands `job` to the worker (started on first use); gives it back if
    /// there is no worker.
    fn send(&mut self, job: Job) -> Option<Job> {
        if self.worker.is_none() {
            self.worker = spawn();
        }
        let Some(worker) = &self.worker else {
            return Some(job);
        };
        match worker.jobs.send(job) {
            Ok(()) => None,
            Err(mpsc::SendError(job)) => {
                self.worker = None;
                Some(job)
            }
        }
    }

    fn receive(&mut self) {
        let mut finished = Vec::new();
        if let Some(worker) = &self.worker {
            while let Ok(done) = worker.done.try_recv() {
                finished.push(done);
            }
        }
        for done in finished {
            self.finish(done);
        }
    }

    fn finish(&mut self, done: Done) {
        let Some(entry) = self.entries.get_mut(&done.id) else {
            return;
        };
        if entry.ticket != done.ticket {
            return; // an older load of something since changed
        }
        entry.state = done.state;
        entry.modified = done.modified;
        entry.shown = done.ticket;
        entry.version += 1;
    }

    /// Waits (up to ten seconds) until nothing is loading: for tests.
    #[cfg(test)]
    pub(crate) fn wait(&mut self, textures: &Textures) {
        let start = Instant::now();
        while self.update(textures) && start.elapsed() < Duration::from_secs(10) {
            thread::sleep(Duration::from_millis(2));
        }
    }
}

/// The worker thread: loads jobs one after another until the cache is dropped.
fn spawn() -> Option<Worker> {
    let (jobs, inbox) = mpsc::channel::<Job>();
    let (outbox, done) = mpsc::channel::<Done>();
    thread::Builder::new()
        .name("grid4d-textures".to_owned())
        .spawn(move || {
            while let Ok(job) = inbox.recv() {
                if outbox.send(load(job)).is_err() {
                    break;
                }
            }
        })
        .map_err(|err| log::warn!("texture loader not started: {err}"))
        .ok()?;
    Some(Worker { jobs, done })
}

/// Reads and decodes one picture.
fn load(job: Job) -> Done {
    let Job {
        id,
        ticket,
        input,
        color_space,
    } = job;
    let (modified, bytes) = match &input {
        Input::Bytes(bytes) => (None, Ok(Arc::clone(bytes))),
        Input::File(path) => {
            let modified = std::fs::metadata(path).and_then(|m| m.modified()).ok();
            (modified, grid4d_io::read_file(path).map(Arc::<[u8]>::from))
        }
    };
    let state = match bytes {
        Err(grid4d_io::IoError::Io(err)) if err.kind() == std::io::ErrorKind::NotFound => State::Missing,
        Err(err) => State::Failed(err.to_string()),
        Ok(bytes) => match grid4d_io::decode_texture(&bytes, color_space) {
            Ok(image) => {
                let picture = image
                    .levels
                    .first()
                    .and_then(|level| render_picture(level, color_space));
                let ambient = surround_ambient(&image, color_space);
                State::Ready(Arc::new(image), picture, ambient)
            }
            Err(err) => State::Failed(err.to_string()),
        },
    };
    Done {
        id,
        ticket,
        modified,
        state,
    }
}

/// The light `image` gives all round as an Environment's picture (see
/// `docs/reference/render-environment.md`): its spherical harmonics, from
/// the first level at most 256 texels wide (whose texels average the larger
/// ones', so a small sun keeps its light).
fn surround_ambient(image: &TextureImage, color_space: ColorSpace) -> Option<Ambient> {
    let level = image
        .levels
        .iter()
        .find(|level| level.width <= 256)
        .or_else(|| image.levels.last())?;
    let picture = render_picture(level, color_space)?;
    let (width, height) = picture.size();
    Some(Ambient::from_equirect(width, height, |x, y| {
        picture.texel_at(x, y).truncate()
    }))
}

/// Every picture of `textures` read and decoded now, for a render away from
/// the editor (the Render Queue): the path tracer's pictures, and the names
/// of those that could not be read (they render as their channels' values).
#[must_use]
pub fn decode_all(textures: &Textures) -> (Pictures, Vec<String>) {
    let mut pictures = Pictures::new();
    let mut missing = Vec::new();
    for (id, texture) in textures.iter() {
        let bytes = match Input::of(&texture.source) {
            Input::Bytes(bytes) => Ok(bytes),
            Input::File(path) => grid4d_io::read_file(&path).map(Arc::<[u8]>::from),
        };
        let picture = bytes
            .ok()
            .and_then(|bytes| grid4d_io::decode_texture(&bytes, texture.color_space).ok())
            .and_then(|image| render_picture(image.levels.first()?, texture.color_space));
        match picture {
            Some(picture) => {
                pictures.insert(id, picture);
            }
            None => missing.push(texture.source.file_name()),
        }
    }
    (pictures, missing)
}

/// A level of a decoded picture as the path tracer reads it, sharing its
/// pixels.
fn render_picture(level: &grid4d_io::Level, color_space: ColorSpace) -> Option<Arc<Picture>> {
    let texels = match (&level.pixels, color_space) {
        (Pixels::Rgba8(bytes), ColorSpace::Srgb) => Texels::Srgb8(Arc::clone(bytes)),
        (Pixels::Rgba8(bytes), ColorSpace::Linear) => Texels::Linear8(Arc::clone(bytes)),
        (Pixels::RgbaF16(values), _) => Texels::Half(Arc::clone(values)),
    };
    Picture::new(level.width, level.height, texels).map(Arc::new)
}

/// The widest grey picture handed to evaluation (a Displace's picture is
/// read per point, so a smaller level suffices).
const GREY_WIDTH: u32 = 1024;

/// The textures a Displace deformer or a Picture field of `scene` reads,
/// each once.
fn displaced_textures(scene: &Scene, out: &mut Vec<TextureId>) {
    out.clear();
    for (_, node) in scene.iter() {
        let used = match &node.data.kind {
            ObjectKind::Displace {
                displace,
                texture: Some(texture),
            } if displace.source == DisplaceSource::Texture => Some(*texture),
            ObjectKind::Field {
                field:
                    grid4d_geom::field::Field {
                        kind: grid4d_geom::field::FieldKind::Picture(_),
                        ..
                    },
                texture: Some(texture),
            } => Some(*texture),
            ObjectKind::Effector {
                effect:
                    grid4d_scene::EffectorType::Picture {
                        texture: Some(texture), ..
                    },
                ..
            } => Some(*texture),
            _ => None,
        };
        if let Some(texture) = used
            && !out.contains(&texture)
        {
            out.push(texture);
        }
    }
}

/// `picture`'s brightness (luminance), at most [`GREY_WIDTH`] wide.
fn grey_of(picture: &Picture) -> GreyPicture {
    let (width, height) = picture.size();
    let scale = (f64::from(GREY_WIDTH) / f64::from(width.max(1))).min(1.0);
    let to = |side: u32| {
        let scaled = (f64::from(side) * scale).round().max(1.0);
        // At most the picture's own side, which fits in a u32.
        u32::try_from(scaled as u64).unwrap_or(side).clamp(1, side.max(1))
    };
    let (w, h) = (to(width), to(height));
    let size = usize::try_from(u64::from(w) * u64::from(h)).unwrap_or(0);
    let (mut values, mut colours) = (Vec::with_capacity(size), Vec::with_capacity(size));
    for y in 0..h {
        for x in 0..w {
            let uv = glam::Vec2::new((x as f32 + 0.5) / w as f32, (y as f32 + 0.5) / h as f32);
            let texel = picture.sample(uv);
            values.push(0.2126 * texel.x + 0.7152 * texel.y + 0.0722 * texel.z);
            colours.push(texel.to_array());
        }
    }
    GreyPicture {
        width: w,
        height: h,
        values: values.into(),
        colours: colours.into(),
    }
}

/// Grey pictures already made, by the picture they were made from.
pub(crate) type MadeGrey = HashMap<TextureId, (Arc<Picture>, Arc<GreyPicture>)>;

/// The grey pictures `scene`'s Displace deformers read, made from the
/// texture `pictures` (`made` keeps conversions by picture, so an unchanged
/// picture is not converted again).
pub(crate) fn grey_pictures(scene: &Scene, pictures: &Pictures, made: &mut MadeGrey) -> grid4d_eval::Pictures {
    let mut used = Vec::new();
    displaced_textures(scene, &mut used);
    let mut out = grid4d_eval::Pictures::default();
    for id in used {
        let Some(picture) = pictures.get(id) else { continue };
        let grey = match made.get(&id) {
            Some((source, grey)) if Arc::ptr_eq(source, picture) => Arc::clone(grey),
            _ => {
                let grey = Arc::new(grey_of(picture));
                made.insert(id, (Arc::clone(picture), Arc::clone(&grey)));
                grey
            }
        };
        out.insert(id, grey);
    }
    out
}

/// The grey pictures the editor's evaluations hand Displace deformers
/// (editor state): brought up to date by [`update`](Self::update) once a
/// frame, which looks at the document again only when it changed.
#[derive(Debug, Default)]
pub struct GreyPictures {
    revision: Option<u64>,
    used: Vec<TextureId>,
    versions: Vec<Option<u64>>,
    made: MadeGrey,
    current: grid4d_eval::Pictures,
}

impl GreyPictures {
    /// Keeps the pictures in step with `scene` and the decoded `cache`.
    pub fn update(&mut self, scene: &Scene, cache: &TextureCache) {
        let revision = scene.revision();
        let mut changed = false;
        if self.revision != Some(revision) {
            self.revision = Some(revision);
            let before = self.used.clone();
            displaced_textures(scene, &mut self.used);
            changed = before != self.used;
        }
        if self.used.is_empty() {
            if !self.current.is_empty() {
                self.current = grid4d_eval::Pictures::default();
                self.made.clear();
            }
            return;
        }
        let versions_differ = self.versions.len() != self.used.len()
            || self
                .used
                .iter()
                .zip(&self.versions)
                .any(|(&id, &v)| cache.version(id) != v);
        if !changed && !versions_differ {
            return;
        }
        self.versions = self.used.iter().map(|&id| cache.version(id)).collect();
        self.current = grey_pictures(scene, &cache.pictures(scene.textures()), &mut self.made);
        self.made.retain(|id, _| self.used.contains(id));
    }

    /// The pictures, by texture.
    #[must_use]
    pub const fn pictures(&self) -> &grid4d_eval::Pictures {
        &self.current
    }
}

#[cfg(test)]
mod tests {
    #![allow(clippy::unwrap_used, reason = "test code")]

    use super::*;

    /// A fresh folder under the system's temp folder for one test.
    fn folder(test: &str) -> PathBuf {
        let dir = std::env::temp_dir().join(format!("grid4d-ui-textures-{}-{test}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();
        dir
    }

    /// A `width × 1` PNG.
    pub(crate) fn png(width: u32) -> Vec<u8> {
        let pixels = vec![200u8; usize::try_from(width).unwrap() * 4];
        grid4d_io::png_bytes(width, 1, grid4d_io::Channels::Rgba, &pixels).unwrap()
    }

    #[test]
    fn pictures_load_in_the_background_and_missing_files_are_told() {
        let dir = folder("load");
        let path = dir.join("wood.png");
        std::fs::write(&path, png(4)).unwrap();
        let mut textures = Textures::default();
        let wood = textures.insert(Texture::linked(path));
        let gone = textures.insert(Texture::linked(dir.join("gone.png")));
        let broken = textures.insert(Texture::linked(dir.join("broken.png")));
        std::fs::write(dir.join("broken.png"), b"not a picture").unwrap();
        let logo = textures.insert(Texture {
            name: "Logo".to_owned(),
            source: TextureSource::Embedded {
                file_name: "logo.png".to_owned(),
                bytes: png(2).into(),
            },
            color_space: ColorSpace::Srgb,
        });

        let mut cache = TextureCache::default();
        let status = |cache: &TextureCache, textures: &Textures, id| {
            let texture = textures.get(id).unwrap();
            match cache.status(id, texture) {
                Status::Ready { image, .. } => format!("ready {}", image.size().0),
                Status::Loading => "loading".to_owned(),
                Status::Missing => "missing".to_owned(),
                Status::Failed(_) => "failed".to_owned(),
            }
        };
        cache.wait(&textures);
        assert_eq!(status(&cache, &textures, wood), "ready 4");
        let stamp = cache.stamp(wood, textures.get(wood).unwrap()).unwrap();
        assert_eq!(stamp.width, 4);
        assert!(Arc::ptr_eq(
            &stamp,
            &cache.stamp(wood, textures.get(wood).unwrap()).unwrap()
        ));
        assert!(cache.stamp(gone, textures.get(gone).unwrap()).is_none());
        assert_eq!(status(&cache, &textures, gone), "missing");
        assert_eq!(status(&cache, &textures, broken), "failed");
        assert_eq!(status(&cache, &textures, logo), "ready 2");
        assert_eq!(cache.missing(&textures), 1);
        assert!(!cache.update(&textures), "nothing left to load");

        // The missing file appears: seen at the next check.
        std::fs::write(dir.join("gone.png"), png(8)).unwrap();
        cache.entries.get_mut(&gone).unwrap().checked -= CHECK_EVERY;
        assert!(cache.update(&textures), "loading again");
        cache.wait(&textures);
        assert_eq!(status(&cache, &textures, gone), "ready 8");

        // Relinked: the new file is loaded; removed: forgotten.
        textures.get_mut(wood).unwrap().source = TextureSource::Linked(dir.join("gone.png"));
        cache.wait(&textures);
        assert_eq!(status(&cache, &textures, wood), "ready 8");
        assert_eq!(cache.stamp(wood, textures.get(wood).unwrap()).unwrap().width, 8);
        textures.remove(logo);
        cache.update(&textures);
        assert!(!cache.entries.contains_key(&logo));
        let _ = std::fs::remove_dir_all(dir);
    }
}
