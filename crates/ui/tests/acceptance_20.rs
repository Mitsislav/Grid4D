//! Phase 20's acceptance, as one run through the editor (see
//! `docs/IMPLEMENTATION_PLAN.md`, Phase 20 ▸ Acceptance), at a small size so
//! it runs as a test. A ten-second title:
//! - the *Animated Title* example with other words, then letters of its own;
//! - a sound whose beats are found in its waveform;
//! - the keys of twelve letters moved onto a beat, in one undo step;
//! - the camera on a spline, by the Position of an Along Path tag;
//! - an MP4 of ten seconds with the sound, and a playable half when stopped;
//! - the moving letters in a glTF file;
//! - everything undone, redone, saved and opened again.
//!
//! `GRID4D_ACCEPTANCE=<folder>` keeps the files there and renders the movie at
//! 1920 × 1080, to play it somewhere else (use `--release`);
//! `GRID4D_ACCEPTANCE_HEIGHT=<pixels>` makes it smaller, for a quick look first.

#![allow(clippy::unwrap_used, reason = "test code")]

use std::{
    path::{Path, PathBuf},
    time::{Duration, Instant},
};

use glam::Vec3;
use grid4d_eval::EvaluatedScene;
use grid4d_geom::spline::{SplinePlane, SplinePrimitive, SplineShape};
use grid4d_scene::{
    AlongPath, Axis, Curve, Document, Interpolation, Key, Node, NodeData, NodeId, ObjectKind, Param, RenderPreset,
    SceneEdit, Tag, Track,
};
use grid4d_ui::{
    CurveKey, EditorCommand, EditorState, FileDialogs, ViewportPanel,
    commands::apply_pending,
    examples::Example,
    keys::{KeySet, Retime},
    rendering::RenderState,
};

const FIXTURES: &str = concat!(env!("CARGO_MANIFEST_DIR"), "/../io/tests/fixtures");
const FPS: i32 = 30;
const FRAMES: i32 = 10 * FPS;

/// Saves and exports where it is told.
#[derive(Debug)]
struct Files(PathBuf);

impl FileDialogs for Files {
    fn pick_open(&mut self, _: Option<&Path>) -> Option<PathBuf> {
        None
    }

    fn pick_save(&mut self, _: Option<&Path>, _: &str) -> Option<PathBuf> {
        Some(self.0.join("title.g4d"))
    }

    fn pick_export(&mut self, _: Option<&Path>, _: &str) -> Option<PathBuf> {
        Some(self.0.join("title.glb"))
    }
}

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

    fn refresh(&mut self) {
        apply_pending(&mut self.doc, &mut self.editor, &mut self.viewport);
    }

    fn run(&mut self, command: EditorCommand) {
        self.editor.commands.push(command);
        self.refresh();
        assert!(self.editor.file.alert.is_none(), "{:?}", self.editor.file.alert);
    }

    fn data(&self, id: NodeId) -> NodeData {
        self.doc.scene.get(id).unwrap().data.clone()
    }

    fn set(&mut self, id: NodeId, change: impl FnOnce(&mut NodeData)) {
        let mut data = self.data(id);
        change(&mut data);
        self.run(EditorCommand::Edit {
            edit: SceneEdit::SetData { id, data },
            label: "Attributes",
        });
    }

    /// Moves `keys` by `by` frames, live; what puts them back.
    fn retime(&mut self, keys: &KeySet, by: f64) -> Vec<SceneEdit> {
        let retime = Retime::Move { by, copy: false };
        keys.nodes()
            .into_iter()
            .map(|id| {
                let data = self.data(id);
                retime.apply(id, &mut self.doc.scene.get_mut(id).unwrap().data.tracks, keys);
                SceneEdit::SetData { id, data }
            })
            .collect()
    }

    fn named(&self, name: &str) -> NodeId {
        let found = self.doc.scene.iter().find(|(_, n)| n.data.name == name);
        found.unwrap_or_else(|| panic!("no {name}")).0
    }

    /// One frame of the viewport: it finds the camera it looks through.
    fn show(&mut self) {
        let ctx = egui::Context::default();
        for _ in 0..2 {
            let mut output = ctx.run_ui(egui::RawInput::default(), |ui| {
                self.viewport.show(ui, &mut self.doc, &mut self.editor);
            });
            output.textures_delta.clear();
        }
    }

    /// Renders to the Picture Viewer, stopping once `stop_after` frames are
    /// done; how it ended and how many frames were.
    fn render(&mut self, stop_after: Option<u32>) -> (RenderState, u32) {
        self.show();
        self.run(EditorCommand::RenderToPictureViewer);
        let number = self.editor.renders.running_number().unwrap();
        let deadline = Instant::now() + Duration::from_secs(3600);
        let mut stopping = false;
        while self.editor.renders.is_busy() {
            assert!(Instant::now() < deadline, "the render did not end");
            std::thread::sleep(Duration::from_millis(2));
            self.refresh();
            let done = self.editor.renders.picture(number).unwrap().frames_done;
            if !stopping && stop_after.is_some_and(|after| done >= after) {
                stopping = true;
                self.run(EditorCommand::StopRender);
            }
        }
        self.refresh();
        let picture = self.editor.renders.picture(number).unwrap();
        assert!(!picture.failed, "{}", picture.note);
        // `frames_done` is what the editor had heard of when it stopped; the
        // worker may have added one more frame by then.
        (picture.state, picture.saved)
    }
}

/// Ten seconds of a click on every second: 16-bit mono at 48 kHz.
fn beats() -> Vec<u8> {
    const RATE: u32 = 48_000;
    let samples: Vec<i16> = (0..RATE * 10)
        .map(|i| {
            let since = f64::from(i % RATE) / f64::from(RATE);
            let wave = (since * 880.0 * std::f64::consts::TAU).sin() * (-since * 40.0).exp();
            // Nothing on the first second: the first beat is at 1 s.
            if i < RATE { 0 } else { (wave * 28_000.0) as i16 }
        })
        .collect();
    let bytes = u32::try_from(samples.len() * 2).unwrap();
    let mut file = Vec::new();
    file.extend(b"RIFF");
    file.extend((36 + bytes).to_le_bytes());
    file.extend(b"WAVEfmt ");
    file.extend(16u32.to_le_bytes());
    file.extend([1u16, 1].map(u16::to_le_bytes).concat());
    file.extend([RATE, RATE * 2].map(u32::to_le_bytes).concat());
    file.extend([2u16, 16].map(u16::to_le_bytes).concat());
    file.extend(b"data");
    file.extend(bytes.to_le_bytes());
    file.extend(samples.iter().flat_map(|s| s.to_le_bytes()));
    file
}

/// The contents of the boxes called `name` in `bytes` (an MP4's), in order.
fn boxes(mut bytes: &[u8], name: [u8; 4]) -> Vec<&[u8]> {
    let mut found = Vec::new();
    while bytes.len() >= 8 {
        let size = u32::from_be_bytes(bytes[..4].try_into().unwrap()) as usize;
        let (head, size) = if size == 1 {
            (16, u64::from_be_bytes(bytes[8..16].try_into().unwrap()) as usize)
        } else {
            (8, size)
        };
        assert!(size >= head && size <= bytes.len(), "a box within its parent");
        if bytes[4..8] == name {
            found.push(&bytes[head..size]);
        }
        bytes = &bytes[size..];
    }
    found
}

/// A movie's length in seconds and its number of tracks.
fn movie(path: &Path) -> (f64, usize) {
    let file = std::fs::read(path).unwrap();
    let index = boxes(&file, *b"moov")[0];
    let header = boxes(index, *b"mvhd")[0];
    let number = |at: usize| u32::from_be_bytes(header[at..at + 4].try_into().unwrap());
    (
        f64::from(number(16)) / f64::from(number(12)),
        boxes(index, *b"trak").len(),
    )
}

/// Where `ids` show at `frame`.
fn places(doc: &Document, ids: &[NodeId], frame: i32) -> Vec<Vec3> {
    let mut evaluated = EvaluatedScene::new();
    evaluated.set_fps(doc.time.fps());
    evaluated.set_frame(f64::from(frame));
    evaluated.update(&doc.scene);
    ids.iter()
        .map(|&id| {
            let node = evaluated.nodes().iter().find(|n| n.id == id).unwrap();
            node.world.w_axis.truncate()
        })
        .collect()
}

#[test]
#[expect(clippy::too_many_lines, reason = "one walk through the whole phase")]
fn phase_20_a_title_timed_to_a_sound_and_rendered_to_a_movie() {
    let kept = std::env::var_os("GRID4D_ACCEPTANCE").map(PathBuf::from);
    let dir = kept
        .clone()
        .unwrap_or_else(|| std::env::temp_dir().join(format!("grid4d-acceptance-20-{}", std::process::id())));
    std::fs::create_dir_all(&dir).unwrap();

    // 7b. Every 1.x file still opens.
    let mut old = Editor::new();
    for version in 3..=8 {
        for name in ["demo", "full"] {
            let file = Path::new(FIXTURES).join(format!("{name}_v{version}.g4d"));
            old.run(EditorCommand::OpenFile(file));
        }
    }

    // 1. The example, with other words.
    let mut e = Editor::new();
    e.editor.file.dialogs = Box::new(Files(dir.clone()));
    e.run(EditorCommand::NewFromExample(Example::AnimatedTitle));
    let title = e.editor.selection.active().unwrap();
    e.set(title, |data| {
        let ObjectKind::TextClones { clones, .. } = &mut data.kind else {
            panic!("the title is selected");
        };
        clones.text.text = "MOTION STUDIO".into();
        clones.text.height = 120.0;
    });
    // Letters of their own, as they stand once the spring is still.
    e.doc.time.set_frame(119);
    e.refresh();
    e.run(EditorCommand::MakeEditable);
    let title = e.editor.selection.active().unwrap();
    let letters = e.doc.scene.get(title).unwrap().children().to_vec();
    assert_eq!(letters.len(), 12, "a letter each, none for the space");

    // 2. The sound, and the beats in its waveform.
    let sound = dir.join("beats.wav");
    std::fs::write(&sound, beats()).unwrap();
    e.run(EditorCommand::SetSoundFile(sound));
    let deadline = Instant::now() + Duration::from_secs(60);
    let heard = loop {
        e.refresh();
        if let grid4d_ui::sound::Status::Ready(data) = e.editor.sound.status() {
            break std::sync::Arc::clone(data);
        }
        assert!(Instant::now() < deadline, "the sound was not read");
        std::thread::sleep(Duration::from_millis(2));
    };
    e.run(EditorCommand::FitRangeToSound);
    assert_eq!((e.doc.time.start(), e.doc.time.end()), (0, FRAMES - 1), "ten seconds");
    let second = |frame: i32| f64::from(frame) / f64::from(FPS);
    let loud: Vec<i32> = (0..FRAMES)
        .filter(|&f| {
            // Peaks are kept in blocks: not up to the next frame's first.
            let peak = |f| heard.peak(second(f), second(f + 1) - 0.01).map_or(0, |[_, high]| high);
            peak(f) > 15_000 && (f == 0 || peak(f - 1) < 5_000)
        })
        .collect();
    assert_eq!(loud, (1..10).map(|s| s * FPS).collect::<Vec<_>>(), "a beat a second");

    // 3. Each letter drops into its place over ten frames; the keys of all
    // twelve move so that they land on the third beat.
    let rest = places(&e.doc, &letters, 0);
    for &letter in &letters {
        e.set(letter, |data| {
            let y = data.transform.position.y;
            data.tracks.push(Track {
                param: Param::Position(Axis::Y),
                curve: Curve::from_keys([Key::new(5.0, y + 700.0), Key::new(15.0, y)]),
            });
        });
    }
    let selected: KeySet = letters
        .iter()
        .flat_map(|&node| {
            [5.0, 15.0].map(|frame| CurveKey {
                node,
                param: Param::Position(Axis::Y),
                frame,
            })
        })
        .collect();
    assert_eq!(selected.len(), 24);
    let by = f64::from(loud[2]) - 15.0;
    let retime = Retime::Move { by, copy: false };
    let steps = e.editor.history.undo_len();
    // As the Dope Sheet does it: live, then one step on release.
    let inverses = e.retime(&selected, by);
    e.run(EditorCommand::CommitLiveAll {
        inverses,
        label: retime.label(),
    });
    assert_eq!(e.editor.history.undo_len(), steps + 1, "twelve objects, one step");
    let landed = |doc: &Document, frame: i32| {
        let now = places(doc, &letters, frame);
        now.iter().zip(&rest).all(|(a, b)| a.abs_diff_eq(*b, 0.01))
    };
    assert!(landed(&e.doc, loud[2]) && !landed(&e.doc, loud[2] - 5));
    e.run(EditorCommand::Undo);
    assert!(landed(&e.doc, 15), "back in one step");
    e.run(EditorCommand::Redo);
    assert!(!landed(&e.doc, 15) && landed(&e.doc, loud[2]));
    // The second word lands two beats later.
    let later: KeySet = retime
        .moved(&selected)
        .iter()
        .filter(|k| letters[6..].contains(&k.node))
        .collect();
    assert_eq!(later.len(), 12);
    let inverses = e.retime(&later, f64::from(loud[4] - loud[2]));
    e.run(EditorCommand::CommitLiveAll {
        inverses,
        label: "Move Keys",
    });
    assert!(!landed(&e.doc, loud[2]) && landed(&e.doc, loud[4]));

    // 4. The camera on a spline, by its Position.
    let mut rail = Node::new(
        "Rail",
        ObjectKind::SplinePrimitive(SplinePrimitive {
            plane: SplinePlane::XZ,
            ..SplinePrimitive::new(SplineShape::Circle {
                radius: 1300.0,
                ellipse: None,
                ring: None,
            })
        }),
    );
    rail.data.transform.position = Vec3::new(0.0, 170.0, 0.0);
    e.run(EditorCommand::Edit {
        edit: SceneEdit::Insert {
            parent: None,
            index: usize::MAX,
            data: rail.data,
        },
        label: "Create Object",
    });
    let rail = e.named("Rail");
    let camera = e.editor.view_camera.unwrap();
    e.set(camera, |data| {
        data.tracks.clear();
        data.tags.push(Tag::AlongPath(AlongPath {
            spline: Some(rail),
            tangential: false,
            ..AlongPath::default()
        }));
        data.tracks.push(Track {
            param: Param::PathPosition,
            curve: Curve::from_keys([(0, 0.71), (FRAMES - 1, 0.79)].map(|(frame, share)| Key {
                interpolation: Interpolation::Linear,
                ..Key::new(f64::from(frame), share)
            })),
        });
    });
    let ride: Vec<Vec3> = [0, FRAMES / 2, FRAMES - 1]
        .map(|f| places(&e.doc, &[camera], f)[0])
        .into();
    assert!(ride[0].distance(ride[2]) > 300.0, "it rides: {ride:?}");
    for at in &ride {
        let from_centre = (*at - Vec3::new(0.0, 170.0, 0.0)).length();
        assert!((from_centre - 1300.0).abs() < 10.0, "on the rail: {at}");
        assert!(at.z > 1000.0, "in front of the letters: {at}");
    }

    // 5. An MP4 of ten seconds, with the sound; half of it when stopped.
    let mut settings = RenderPreset::Hd.applied(&e.doc.render);
    if kept.is_none() {
        (settings.width, settings.height) = (64, 36);
    } else if let Some(height) = std::env::var("GRID4D_ACCEPTANCE_HEIGHT")
        .ok()
        .and_then(|height| height.parse::<u32>().ok())
    {
        (settings.width, settings.height) = (height * 16 / 9, height);
    }
    settings.adaptive = false;
    settings.samples = if kept.is_none() { 1 } else { 4 };
    settings.output = "movie".into();
    e.run(EditorCommand::Edit {
        edit: SceneEdit::SetRender(settings),
        label: "Render Settings",
    });
    e.run(EditorCommand::Save);
    let (state, frames) = e.render(None);
    assert_eq!((state, frames), (RenderState::Finished, 300));
    assert_eq!(movie(&dir.join("movie.mp4")), (10.0, 2), "ten seconds, with the sound");
    let picture = e.editor.renders.shown_picture().unwrap();
    // The letters are the only pale thing in the picture; the backdrop is red.
    let pale = picture.rgb.as_chunks::<3>().0.iter().filter(|c| c[2] > 130).count();
    let share = pale as f64 / f64::from(picture.width * picture.height);
    assert!((0.02..0.3).contains(&share), "the letters in the last frame: {share}");

    let mut half = e.doc.render.clone();
    half.output = "half".into();
    e.run(EditorCommand::Edit {
        edit: SceneEdit::SetRender(half),
        label: "Render Settings",
    });
    let (stop_after, most) = if kept.is_none() { (150, 300) } else { (30, 60) };
    let (state, frames) = e.render(Some(stop_after));
    assert_eq!(state, RenderState::Stopped);
    let (seconds, tracks) = movie(&dir.join("half.mp4"));
    assert!((stop_after..most).contains(&frames) && tracks == 2, "{frames} frames");
    assert!((seconds - f64::from(frames) / f64::from(FPS)).abs() < 1e-6, "{seconds}");
    e.run(EditorCommand::Undo);

    // 6. The letters move in a glTF file.
    e.run(EditorCommand::Export);
    let mut other = Editor::new();
    other.run(EditorCommand::OpenFile(dir.join("title.glb")));
    let there: Vec<NodeId> = letters.iter().map(|&id| other.named(&e.data(id).name)).collect();
    assert_eq!(other.doc.time.fps(), e.doc.time.fps());
    for frame in [0, loud[2] - 5, loud[2], loud[4] - 3, FRAMES - 1] {
        for (a, b) in places(&e.doc, &letters, frame)
            .iter()
            .zip(places(&other.doc, &there, frame))
        {
            assert!(a.abs_diff_eq(b, 0.05), "frame {frame}: {a} and {b}");
        }
    }

    // 7. Saved, it opens the same; undone and redone, too.
    e.run(EditorCommand::Save);
    let bytes = grid4d_io::to_bytes(&e.doc).unwrap();
    let file = dir.join("title.g4d");
    let mut again = Editor::new();
    again.run(EditorCommand::OpenFile(file));
    assert!(again.doc.sound.is_some());
    assert_eq!(again.doc.render, e.doc.render);
    let names = |doc: &Document| doc.scene.iter().map(|(_, n)| n.data.name.clone()).collect::<Vec<_>>();
    assert_eq!(names(&again.doc).len(), names(&e.doc).len());
    let ids: Vec<NodeId> = letters.iter().map(|&id| again.named(&e.data(id).name)).collect();
    for frame in [0, loud[2] - 5, FRAMES - 1] {
        assert_eq!(places(&again.doc, &ids, frame), places(&e.doc, &letters, frame));
    }
    while e.editor.history.can_undo() {
        e.run(EditorCommand::Undo);
    }
    while e.editor.history.can_redo() {
        e.run(EditorCommand::Redo);
    }
    // The last redo is the "half" movie's name, undone above.
    let mut end = e.doc.clone();
    end.render.output = "movie".into();
    assert_eq!(grid4d_io::to_bytes(&end).unwrap(), bytes);

    if kept.is_none() {
        let _ = std::fs::remove_dir_all(dir);
    }
}
