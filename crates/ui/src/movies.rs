//! The movie a final render writes (see `docs/reference/render-movie.md`):
//! the render's own worker adds each frame as soon as it is finished, so the
//! editor never waits for the encoder, and completes the file when the render
//! ends — also one stopped early, with the frames it has. What becomes of the
//! file is shared with [`crate::rendering::Renders`], which may have let the
//! render itself go by then.

use std::{
    path::PathBuf,
    sync::{Arc, Condvar, Mutex, MutexGuard, PoisonError},
    time::Duration,
};

use grid4d_io::{MovieSettings, MovieSound, MovieWriter};
use grid4d_scene::Sound;

use crate::{i18n::trf, sound::Unreadable};

/// How long anything waits for a stopped movie to be completed: far longer
/// than its last frame takes.
pub const LIMIT: Duration = Duration::from_secs(60);

/// How a movie ended.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Outcome {
    /// Complete, with this many frames.
    Saved(u32),
    /// Stopped before its first frame: there is no file.
    Nothing,
    /// It could not be written, and why.
    Failed(String),
}

/// How far a movie is.
#[derive(Clone, Debug, Default)]
pub struct Progress {
    /// Frames encoded so far.
    pub frames: u32,
    /// `None` while it is written.
    pub outcome: Option<Outcome>,
}

/// A movie's progress, shared by its worker and the editor.
#[derive(Debug, Default)]
pub struct Movie {
    progress: Mutex<Progress>,
    ended: Condvar,
}

impl Movie {
    fn lock(&self) -> MutexGuard<'_, Progress> {
        self.progress.lock().unwrap_or_else(PoisonError::into_inner)
    }

    #[must_use]
    pub fn progress(&self) -> Progress {
        self.lock().clone()
    }

    fn end(&self, outcome: Outcome) {
        self.lock().outcome = Some(outcome);
        self.ended.notify_all();
    }

    /// Waits until the movie has ended, at most for `limit`.
    pub fn wait(&self, limit: Duration) {
        drop(
            self.ended
                .wait_timeout_while(self.lock(), limit, |progress| progress.outcome.is_none()),
        );
    }
}

/// A movie a render is asked for, handed to its worker.
#[derive(Debug)]
pub struct MovieOrder {
    pub path: PathBuf,
    pub settings: MovieSettings,
    /// The document's sound, and its second heard with the first frame.
    pub sound: Option<(Sound, f64)>,
    pub shared: Arc<Movie>,
    /// Stopped movies of the same file that are still being completed: this
    /// one starts after them.
    pub earlier: Vec<Arc<Movie>>,
}

impl MovieOrder {
    /// Starts the file (on the worker). `None` if it cannot be written.
    pub fn begin(self) -> Option<Recording> {
        for movie in &self.earlier {
            movie.wait(LIMIT);
        }
        // Hours of rendering should not end in a silent movie: a sound that
        // cannot be read stops it here.
        let sound = match self.sound.map(movie_sound).transpose() {
            Ok(sound) => sound,
            Err(why) => {
                self.shared.end(Outcome::Failed(why));
                return None;
            }
        };
        let folder = self.path.parent().filter(|folder| !folder.as_os_str().is_empty());
        let started = folder
            .map_or(Ok(()), std::fs::create_dir_all)
            .map_err(grid4d_io::IoError::from)
            .and_then(|()| MovieWriter::create(&self.path, self.settings, sound));
        match started {
            Ok(writer) => Some(Recording {
                writer: Some(writer),
                shared: self.shared,
            }),
            Err(err) => {
                self.shared.end(Outcome::Failed(err.to_string()));
                None
            }
        }
    }
}

/// Reads the sound of a movie.
fn movie_sound((sound, from): (Sound, f64)) -> Result<MovieSound, String> {
    let name = sound.source.file_name();
    match crate::sound::read(&sound.source) {
        Ok(data) => Ok(MovieSound {
            data: Arc::new(data),
            volume: sound.volume,
            from,
        }),
        Err(Unreadable::Missing) => Err(trf(
            "The document's sound {0} is missing. Replace or remove it, then render again.",
            &[&name],
        )),
        Err(Unreadable::Failed(why)) => Err(trf(
            "The document's sound {0} cannot be read ({1}). Replace or remove it, then render again.",
            &[&name, &why],
        )),
    }
}

/// A movie being written on the render's worker. Dropped — the render ended,
/// in whatever way — it completes the file.
#[derive(Debug)]
pub struct Recording {
    writer: Option<MovieWriter>,
    shared: Arc<Movie>,
}

impl Recording {
    /// Adds a frame (sRGB, three bytes per pixel). `false` if it could not be
    /// written: the movie has failed.
    pub fn add(&mut self, rgb: &[u8]) -> bool {
        let Some(writer) = &mut self.writer else {
            return false;
        };
        match writer.add_frame(rgb) {
            Ok(()) => {
                self.shared.lock().frames += 1;
                true
            }
            Err(err) => {
                self.writer = None;
                self.shared.end(Outcome::Failed(err.to_string()));
                false
            }
        }
    }

    /// Completes the file. `false` if it could not be written.
    pub fn finish(mut self) -> bool {
        self.complete()
    }

    fn complete(&mut self) -> bool {
        let Some(writer) = self.writer.take() else {
            return false;
        };
        if self.shared.progress().frames == 0 {
            // Its temporary file goes with the writer.
            drop(writer);
            self.shared.end(Outcome::Nothing);
            return true;
        }
        let (outcome, saved) = match writer.finish() {
            Ok(frames) => (Outcome::Saved(frames), true),
            Err(err) => (Outcome::Failed(err.to_string()), false),
        };
        self.shared.end(outcome);
        saved
    }
}

impl Drop for Recording {
    fn drop(&mut self) {
        if std::thread::panicking() {
            self.writer = None;
            self.shared
                .end(Outcome::Failed("the render stopped unexpectedly".into()));
        } else {
            self.complete();
        }
    }
}
