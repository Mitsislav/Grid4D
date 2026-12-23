//! File ▸ New from Example: every starter scene opens, moves, loops and renders
//! (`docs/reference/app-starter-scenes.md`).
//!
//! Pictures to look at (six small ones of each scene; with
//! `GRID4D_EXAMPLES_FULL=1` one as its movie has it):
//! `GRID4D_EXAMPLES=<folder> cargo test --release -p grid4d-ui --test examples -- --ignored`

#![allow(clippy::unwrap_used, reason = "test code")]

use std::{
    collections::HashSet,
    path::{Path, PathBuf},
    time::{Duration, Instant},
};

use grid4d_eval::EvaluatedScene;
use grid4d_scene::{Document, FrameRange, ImageFormat, ObjectKind, RenderPreset, Tag};
use grid4d_ui::{
    EditorCommand, EditorState, FileDialogs, UnsavedChoice, ViewportPanel, commands::apply_pending, examples::Example,
};

struct Editor {
    doc: Document,
    editor: EditorState,
    viewport: ViewportPanel,
}

impl Editor {
    fn new() -> Self {
        Self {
            doc: Document::with_demo_scene(),
            editor: EditorState::default(),
            viewport: ViewportPanel::new(None),
        }
    }

    fn run(&mut self, commands: impl IntoIterator<Item = EditorCommand>) {
        for command in commands {
            self.editor.commands.push(command);
            apply_pending(&mut self.doc, &mut self.editor, &mut self.viewport);
        }
    }

    /// Renders the frames `from`, `from + step`, … ≤ `to` through the scene's
    /// camera into `<folder>/<name>NNNN.png`.
    fn render(&mut self, folder: &Path, name: &str, frames: (i32, i32, u32), side: u32) -> Vec<PathBuf> {
        let settings = &mut self.doc.render;
        let shape = f64::from(settings.height) / f64::from(settings.width);
        settings.width = side;
        settings.height = (f64::from(side) * shape).round() as u32;
        settings.format = ImageFormat::Png;
        settings.output = folder.join(name).to_string_lossy().into_owned();
        settings.frames = FrameRange::Manual {
            from: frames.0,
            to: frames.1,
        };
        settings.frame_step = frames.2;
        let files = settings
            .frames(&self.doc.time)
            .map(|f| settings.output_file(None, Some(f)).unwrap())
            .collect();
        // The view follows the camera when it is shown.
        self.show();
        self.run([EditorCommand::RenderToPictureViewer]);
        let deadline = Instant::now() + Duration::from_secs(600);
        while self.editor.renders.running_number().is_some() {
            assert!(Instant::now() < deadline, "the render did not end");
            std::thread::sleep(Duration::from_millis(5));
            self.run([]);
            apply_pending(&mut self.doc, &mut self.editor, &mut self.viewport);
        }
        apply_pending(&mut self.doc, &mut self.editor, &mut self.viewport);
        files
    }

    /// One frame of the viewport.
    fn show(&mut self) {
        let ctx = egui::Context::default();
        for _ in 0..2 {
            let mut output = ctx.run_ui(egui::RawInput::default(), |ui| {
                self.viewport.show(ui, &mut self.doc, &mut self.editor);
            });
            output.textures_delta.clear();
        }
    }
}

/// Every place shown at `frame`: objects and clones. Nothing that depends on
/// the frames before (the simulation, a Delay) is in it.
fn places(doc: &Document, frame: i32) -> Vec<[f32; 16]> {
    let mut evaluated = EvaluatedScene::for_render();
    evaluated.set_fps(doc.time.fps());
    evaluated.set_frame(f64::from(frame));
    evaluated.update(&doc.scene);
    let nodes = evaluated.nodes().iter().map(|n| n.world);
    nodes
        .chain(evaluated.instances().iter().map(|i| i.world))
        .map(|m| m.to_cols_array())
        .collect()
}

/// The largest difference between two lists of places.
fn apart(a: &[[f32; 16]], b: &[[f32; 16]]) -> f32 {
    assert_eq!(a.len(), b.len());
    a.iter()
        .flatten()
        .zip(b.iter().flatten())
        .map(|(a, b)| (a - b).abs())
        .fold(0.0, f32::max)
}

#[test]
fn every_example_opens_untitled_through_its_camera() {
    for example in Example::ALL {
        let mut e = Editor::new();
        e.run([EditorCommand::NewFromExample(example)]);
        assert_eq!(e.doc.name, example.label());
        assert_eq!(e.editor.file.path(), None);
        assert!(!e.editor.file.is_dirty(&e.editor.history), "{example:?}");
        assert!(e.editor.history.undo_label().is_none());
        let camera = e.editor.view_camera.unwrap();
        let node = e.doc.scene.get(camera).unwrap();
        assert!(matches!(node.data.kind, ObjectKind::Camera { .. }));
        let selected = e.editor.selection.active().unwrap();
        assert!(e.doc.scene.contains(selected));
        // Showing it changes nothing.
        let before = e.doc.scene.revision();
        e.show();
        assert_eq!(e.doc.scene.revision(), before, "{example:?}");
        assert_eq!(e.editor.view_camera, Some(camera));
        assert!(e.editor.file.recent.is_empty());
    }
}

#[test]
fn an_example_asks_before_it_replaces_unsaved_work() {
    let mut e = Editor::new();
    e.run([
        EditorCommand::SelectAll,
        EditorCommand::DeleteSelected,
        EditorCommand::NewFromExample(Example::LoopingGrid),
    ]);
    assert!(e.editor.file.pending().is_some());
    assert_ne!(e.doc.name, "Looping Grid");
    e.run([EditorCommand::AnswerUnsaved(UnsavedChoice::Discard)]);
    assert_eq!(e.doc.name, "Looping Grid");
}

#[test]
fn a_new_document_is_never_seen_through_the_old_ones_camera() {
    // One example after another, the view linked each time: ids repeat, so a
    // link that stayed would move an object of the next scene.
    let mut e = Editor::new();
    for example in Example::ALL {
        e.run([EditorCommand::NewFromExample(example)]);
        let fresh = example.open();
        e.show();
        let data = |doc: &Document| doc.scene.iter().map(|(_, n)| n.data.transform).collect::<Vec<_>>();
        assert_eq!(data(&e.doc), data(&fresh.doc), "{example:?}");
    }
    e.run([EditorCommand::NewDocument]);
    assert_eq!(e.editor.view_camera, None);
    e.show();
    assert_eq!(e.editor.view_camera, None);
}

#[test]
fn examples_are_whole_and_survive_a_file() {
    let folder = std::env::temp_dir().join(format!("grid4d-examples-{}", std::process::id()));
    std::fs::create_dir_all(&folder).unwrap();
    for example in Example::ALL {
        let opened = example.open();
        let doc = &opened.doc;
        assert_eq!(doc.render, doc.render.clone().validated(), "{example:?}");
        assert!(doc.render.is_animation(&doc.time));
        // Names are unique, links and materials exist.
        let mut names = HashSet::new();
        for (id, node) in doc.scene.iter() {
            assert!(names.insert(node.data.name.clone()), "{example:?}: {}", node.data.name);
            for tag in &node.data.tags {
                match tag {
                    Tag::Target { target, .. } => assert!(doc.scene.contains(target.unwrap())),
                    Tag::AlongPath(path) => assert!(doc.scene.contains(path.spline.unwrap())),
                    Tag::Material(tag) => assert!(doc.scene.materials().contains(tag.material.unwrap())),
                    _ => {}
                }
            }
            for effector in node.data.kind.effector_list().into_iter().flatten() {
                assert!(doc.scene.contains(*effector) && *effector != id);
            }
        }
        let path = folder.join("example.g4d");
        grid4d_io::save(doc, &path).unwrap();
        let loaded = grid4d_io::load(&path).unwrap();
        assert_eq!(loaded.render, doc.render);
        assert_eq!(loaded.time.settings(), doc.time.settings());
        for frame in [0, doc.time.end() / 2] {
            assert!(
                apart(&places(doc, frame), &places(&loaded, frame)) < 1e-3,
                "{example:?}"
            );
        }
    }
    let _ = std::fs::remove_dir_all(&folder);
}

#[test]
fn looping_examples_meet_their_start_after_their_end() {
    for example in [Example::ProductTurntable, Example::CameraOnRails, Example::LoopingGrid] {
        let doc = example.open().doc;
        let (start, end) = (doc.time.start(), doc.time.end());
        let first = places(&doc, start);
        let seam = apart(&first, &places(&doc, end + 1));
        assert!(seam < 0.05, "{example:?}: {seam} cm at the seam");
        assert!(apart(&first, &places(&doc, end)) > 0.05, "{example:?} moves to the end");
        assert!(apart(&first, &places(&doc, end / 2)) > 1.0, "{example:?} moves");
    }
}

#[test]
fn the_titles_letters_stand_up_and_stay() {
    let doc = Example::AnimatedTitle.open().doc;
    let mut history = std::sync::Arc::new(grid4d_eval::History::new(doc.time.start()));
    grid4d_eval::History::step_to(&mut history, doc.time.end(), &doc.scene, &mut EvaluatedScene::new());
    let heights = |frame: i32| {
        let mut evaluated = EvaluatedScene::for_render();
        evaluated.set_fps(doc.time.fps());
        evaluated.set_history(Some(std::sync::Arc::clone(&history)));
        evaluated.set_frame(f64::from(frame));
        evaluated.update(&doc.scene);
        let tops = evaluated
            .instances()
            .iter()
            .map(|i| i.world.y_axis.y)
            .collect::<Vec<_>>();
        assert_eq!(tops.len(), 9, "frame {frame}: a clone per letter");
        tops
    };
    assert!(heights(0).iter().all(|h| h.abs() < 0.01), "nothing at first");
    let half = heights(30);
    assert!(half[0] > 0.9 && half[8] < 0.1, "from the left: {half:?}");
    assert!(heights(doc.time.end()).iter().all(|h| (h - 1.0).abs() < 0.02));
}

#[test]
fn every_example_renders_a_lit_picture() {
    let folder = std::env::temp_dir().join(format!("grid4d-examples-render-{}", std::process::id()));
    std::fs::create_dir_all(&folder).unwrap();
    for example in Example::ALL {
        let mut e = Editor::new();
        e.run([
            EditorCommand::NewFromExample(example),
            EditorCommand::ApplyRenderPreset(RenderPreset::QuickTest),
        ]);
        let frame = e.doc.time.end() * 2 / 3;
        let files = e.render(&folder, "shot", (frame, frame + 1, 1), 64);
        for file in files {
            let decoder = png::Decoder::new(std::io::BufReader::new(std::fs::File::open(&file).unwrap()));
            let mut reader = decoder.read_info().unwrap();
            let mut pixels = vec![0; reader.output_buffer_size().unwrap()];
            reader.next_frame(&mut pixels).unwrap();
            let mean = pixels.iter().map(|&p| f64::from(p)).sum::<f64>() / pixels.len() as f64;
            assert!((40.0..225.0).contains(&mean), "{example:?}: mean {mean}");
            let spread = pixels.iter().map(|&p| (f64::from(p) - mean).abs()).sum::<f64>() / pixels.len() as f64;
            assert!(spread > 10.0, "{example:?}: flat ({spread})");
            std::fs::remove_file(&file).unwrap();
        }
    }
    let _ = std::fs::remove_dir_all(&folder);
}

#[test]
fn a_render_preset_is_one_undo_step() {
    let mut e = Editor::new();
    let before = e.doc.render.clone();
    e.run([EditorCommand::ApplyRenderPreset(RenderPreset::Vertical)]);
    assert_eq!((e.doc.render.width, e.doc.render.height), (1080, 1920));
    assert_eq!(e.editor.history.undo_label(), Some("Render Preset"));
    // The same again changes nothing.
    let state = e.editor.history.state_id();
    e.run([EditorCommand::ApplyRenderPreset(RenderPreset::Vertical)]);
    assert_eq!(e.editor.history.state_id(), state);
    e.run([EditorCommand::Undo]);
    assert_eq!(e.doc.render, before);
}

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

/// What the manual says: open an example, save it, press Shift+R.
#[test]
#[ignore = "renders a whole movie: minutes"]
fn a_saved_example_renders_to_its_movie() {
    let folder = std::env::var_os("GRID4D_EXAMPLES").map_or_else(
        || std::env::temp_dir().join(format!("grid4d-example-{}", std::process::id())),
        PathBuf::from,
    );
    std::fs::create_dir_all(&folder).unwrap();
    let mut e = Editor::new();
    e.run([EditorCommand::NewFromExample(Example::LoopingGrid)]);
    e.editor.file.dialogs = Box::new(SaveAt(folder.join("grid.g4d")));
    e.run([
        EditorCommand::ApplyRenderPreset(RenderPreset::QuickTest),
        EditorCommand::Save,
    ]);
    assert!(e.editor.file.path().is_some());
    e.show();
    e.run([EditorCommand::RenderToPictureViewer]);
    let started = Instant::now();
    while e.editor.renders.is_busy() {
        assert!(started.elapsed() < Duration::from_secs(1800), "the render did not end");
        std::thread::sleep(Duration::from_millis(20));
        e.run([]);
        apply_pending(&mut e.doc, &mut e.editor, &mut e.viewport);
    }
    let movie = folder.join("Looping Grid.mp4");
    let size = std::fs::metadata(&movie).unwrap().len();
    println!("{} in {:.1?}: {size} bytes", movie.display(), started.elapsed());
    assert!(size > 10_000);
}

#[test]
#[ignore = "renders pictures of the starter scenes to look at"]
fn render_the_examples_for_review() {
    let Some(folder) = std::env::var_os("GRID4D_EXAMPLES").map(PathBuf::from) else {
        return;
    };
    std::fs::create_dir_all(&folder).unwrap();
    for example in Example::ALL {
        let mut e = Editor::new();
        e.run([EditorCommand::NewFromExample(example)]);
        // Full quality only when asked: `GRID4D_EXAMPLES_FULL=1`.
        if std::env::var_os("GRID4D_EXAMPLES_FULL").is_none() {
            e.run([EditorCommand::ApplyRenderPreset(RenderPreset::QuickTest)]);
        }
        let started = Instant::now();
        let step = u32::try_from(e.doc.time.end() / 5).unwrap();
        let name = example.label().to_lowercase().replace(' ', "-");
        let end = e.doc.time.end();
        let files = if std::env::var_os("GRID4D_EXAMPLES_FULL").is_none() {
            e.render(&folder, &name, (0, end, step), 480)
        } else {
            let side = e.doc.render.width;
            e.render(&folder, &name, (end / 2, end / 2, 1), side)
        };
        println!("{example:?}: {} pictures in {:.1?}", files.len(), started.elapsed());
    }
}
