//! Phase 21's acceptance (see `docs/IMPLEMENTATION_PLAN.md`, Phase 21 ▸
//! Acceptance), through the editor as an artist goes: File ▸ New from Example ▸
//! Animated Title, save, Shift+R.
//!
//! The first test runs everywhere: without a card, *Render With* changes
//! nothing. The second needs a card that can render and an idle machine:
//!
//! ```text
//! cargo test --release -p grid4d-ui --test acceptance_21 -- --ignored --nocapture
//! ```
//!
//! It renders forty frames of the movie with the processor and with the card, and
//! wants the card done in a third of the time with the same pictures.
//! `GRID4D_ACCEPTANCE_FRAMES=<count>` renders that many (120: the whole movie),
//! `GRID4D_ACCEPTANCE=<folder>` keeps the files.
//!
//! The rest of the acceptance is tested where it can be reached: every reference
//! picture on the card in `grid4d-raytrace-gpu`'s `tests/same_picture.rs`, a card
//! that fails half-way in `rendering.rs`, and the viewport beside a card at work in
//! `tests/budget.rs`.

#![allow(clippy::unwrap_used, reason = "test code")]

use std::{
    path::{Path, PathBuf},
    time::{Duration, Instant},
};

use grid4d_scene::{ColorSpace, Document, FrameRange, ImageFormat, RenderSettings, SceneEdit};
use grid4d_ui::{
    EditorCommand, EditorState, FileDialogs, ViewportPanel,
    commands::apply_pending,
    examples::Example,
    render_card::{RenderWith, RenderedBy},
    rendering::RenderState,
};

/// Saves where it is told.
#[derive(Debug)]
struct SaveAt(PathBuf);

impl FileDialogs for SaveAt {
    fn pick_open(&mut self, _: Option<&Path>) -> Option<PathBuf> {
        None
    }

    fn pick_save(&mut self, _: Option<&Path>, _: &str) -> Option<PathBuf> {
        Some(self.0.clone())
    }
}

struct Editor {
    doc: Document,
    editor: EditorState,
    viewport: ViewportPanel,
}

/// What came of a render.
struct Rendered {
    by: Option<RenderedBy>,
    took: Duration,
    /// The files written, in order.
    files: Vec<PathBuf>,
}

impl Editor {
    /// The *Animated Title*, saved in `folder`.
    fn with_title(folder: &Path, with: RenderWith) -> Self {
        let mut e = Self {
            doc: Document::with_demo_scene(),
            editor: EditorState::default(),
            viewport: ViewportPanel::new(None),
        };
        e.editor.preferences.render_with = with;
        e.run(EditorCommand::NewFromExample(Example::AnimatedTitle));
        e.editor.file.dialogs = Box::new(SaveAt(folder.join("title.g4d")));
        e.run(EditorCommand::Save);
        assert!(e.editor.file.path().is_some());
        // One look through the example's camera.
        let ctx = egui::Context::default();
        for _ in 0..2 {
            let mut output = ctx.run_ui(egui::RawInput::default(), |ui| {
                e.viewport.show(ui, &mut e.doc, &mut e.editor);
            });
            output.textures_delta.clear();
        }
        e
    }

    fn run(&mut self, command: EditorCommand) {
        self.editor.commands.push(command);
        self.refresh();
        assert!(self.editor.file.alert.is_none(), "{:?}", self.editor.file.alert);
    }

    fn refresh(&mut self) {
        apply_pending(&mut self.doc, &mut self.editor, &mut self.viewport);
    }

    /// Changes the Render Settings and presses Shift+R.
    fn render(&mut self, folder: &Path, change: impl FnOnce(&mut RenderSettings)) -> Rendered {
        let files = || -> Vec<PathBuf> {
            let entries = std::fs::read_dir(folder).unwrap().map(|e| e.unwrap().path());
            let mut files: Vec<_> = entries.filter(|p| p.extension().is_none_or(|e| e != "g4d")).collect();
            files.sort();
            files
        };
        let before = files();
        let mut render = self.doc.render.clone();
        change(&mut render);
        self.run(EditorCommand::Edit {
            edit: SceneEdit::SetRender(render),
            label: "Render Settings",
        });
        let started = Instant::now();
        self.run(EditorCommand::RenderToPictureViewer);
        let number = self.editor.renders.running_number().unwrap();
        while self.editor.renders.is_busy() {
            assert!(started.elapsed() < Duration::from_secs(3600), "the render did not end");
            std::thread::sleep(Duration::from_millis(2));
            self.refresh();
        }
        let took = started.elapsed();
        self.refresh();
        let picture = self.editor.renders.picture(number).unwrap();
        assert_eq!(picture.state, RenderState::Finished, "{}", picture.note);
        assert!(!picture.failed, "{}", picture.note);
        Rendered {
            by: picture.by.clone(),
            took,
            files: files().into_iter().filter(|f| !before.contains(f)).collect(),
        }
    }
}

/// A new folder for `name`'s files: in the one named, or one for this run.
fn folder(name: &str) -> PathBuf {
    let base = std::env::var_os("GRID4D_ACCEPTANCE").map_or_else(
        || std::env::temp_dir().join(format!("grid4d-acceptance-21-{}", std::process::id())),
        PathBuf::from,
    );
    let folder = base.join(name);
    assert!(!folder.exists(), "{} has files already", folder.display());
    std::fs::create_dir_all(&folder).unwrap();
    folder
}

fn pixels(path: &Path) -> Vec<u8> {
    let bytes = std::fs::read(path).unwrap();
    let picture = grid4d_io::decode_texture(&bytes, ColorSpace::Srgb).unwrap();
    picture.levels[0].bytes().into_owned()
}

#[test]
fn without_a_card_render_with_changes_nothing() {
    let small = |render: &mut RenderSettings| {
        (render.width, render.height) = (128, 72);
        render.frames = FrameRange::Manual { from: 60, to: 61 };
        render.format = ImageFormat::Png;
        render.samples = 8;
    };
    let rendered = RenderWith::ALL.map(|with| {
        let folder = folder(with.label());
        let got = Editor::with_title(&folder, with).render(&folder, small);
        assert!(matches!(got.by, Some(RenderedBy::Processor(_))), "{:?}", got.by);
        assert_eq!(got.files.len(), 2, "{:?}", got.files);
        got.files.iter().map(|f| std::fs::read(f).unwrap()).collect::<Vec<_>>()
    });
    assert!(rendered[0][0] != rendered[0][1], "the letters move");
    assert!(rendered.iter().all(|files| *files == rendered[0]));
}

#[test]
#[ignore = "needs a graphics card and an idle machine: a minute or more"]
fn the_card_renders_the_titles_movie_in_a_third_of_the_time() {
    let frames = std::env::var("GRID4D_ACCEPTANCE_FRAMES").map_or(40, |n| n.parse::<i32>().unwrap());
    let one = |with: RenderWith| {
        let folder = folder(with.label());
        let mut e = Editor::with_title(&folder, with);
        e.editor.renders.use_graphics_cards();
        // Where the letters land: neither the empty beginning nor the still end.
        let start = 60.min(120 - frames);
        let movie = e.render(&folder, |render| {
            assert_eq!(render.format, ImageFormat::Mp4);
            render.frames = FrameRange::Manual {
                from: start,
                to: start + frames - 1,
            };
        });
        let pictures = e.render(&folder, |render| {
            render.frames = FrameRange::Manual { from: 75, to: 77 };
            render.format = ImageFormat::Png;
        });
        println!(
            "{}: {frames} frames in {:.2?} ({:?})",
            with.label(),
            movie.took,
            movie.by
        );
        assert_eq!((movie.files.len(), pictures.files.len()), (1, 3));
        (movie, pictures)
    };
    let (movie, pictures) = one(RenderWith::Processor);
    let (card_movie, card_pictures) = one(RenderWith::Automatic);
    assert_eq!(movie.by, Some(RenderedBy::Processor(None)));
    for by in [&card_movie.by, &card_pictures.by] {
        assert!(matches!(by, Some(RenderedBy::Card(_))), "{by:?}");
    }
    for (card, processor) in card_pictures.files.iter().zip(&pictures.files) {
        let (a, b) = (pixels(card), pixels(processor));
        assert_eq!(a.len(), b.len());
        let off = a
            .chunks(4)
            .zip(b.chunks(4))
            .filter(|(a, b)| a.iter().zip(*b).any(|(a, b)| a.abs_diff(*b) > 2));
        let share = off.count() as f64 / (a.len() / 4) as f64;
        println!("{}: {:.4} % of the pixels off", card.display(), share * 100.0);
        assert!(share <= grid4d_raytrace::proof::Apart::OFF, "{share}");
    }
    let times = movie.took.as_secs_f64() / card_movie.took.as_secs_f64();
    println!("{times:.1} times as fast");
    assert!(times >= 3.0, "only {times:.1} times as fast");
}
