//! Phase 19 uses the editor's viewport, history, baker and renderer.
#![allow(clippy::unwrap_used, reason = "test fixtures")]

#[path = "../tests/support/bust.rs"]
mod bust;

use crate::{EditorCommand, EditorState, Tool, ViewportPanel, sculpting::SculptOp};
use egui::{Event, TouchPhase};
use glam::Vec3;
use grid4d_geom::{
    bake,
    field::{Blend, FieldLayer, LayerSource},
    sculpt::Brush,
};
use grid4d_scene::{
    Document, Material, MaterialTag, MeshHandle, Node, NodeData, NodeId, ObjectKind, SceneEdit, Sculpt, Tag, TagKind,
    Tags, VertexColour, VertexMap,
};
use std::{
    sync::Arc,
    time::{Duration, Instant},
};

struct Studio {
    doc: Document,
    id: NodeId,
    editor: EditorState,
    view: ViewportPanel,
    ctx: egui::Context,
}

impl Studio {
    fn new() -> Self {
        let mut doc = Document::new("Creature");
        let mut skin = Material::new("Skin");
        skin.vertex_colour = VertexColour::DEFAULT_NAME.into();
        let skin = doc.scene.materials_mut().insert(skin);
        let mut node = Node::new("Guardian", ObjectKind::polygon(MeshHandle::new(bust::head())));
        node.data.tags.push(Tag::Material(MaterialTag::new(Some(skin))));
        let id = doc.scene.insert(node);
        doc.render.width = 80;
        doc.render.height = 80;
        doc.render.samples = 4;
        doc.render.adaptive = false;
        doc.render.save = false;
        let mut view = ViewportPanel::new(None);
        view.show_views(Some(3));
        view.frame_scene(&doc.scene);
        let mut editor = EditorState::default();
        editor.selection.set_single(id);
        editor.tool = Tool::Sculpt;
        editor.sculpt.world_units = true;
        editor.sculpt.strength = 0.6;
        editor.brushes.mirror = [true, false, false];
        Self {
            doc,
            id,
            editor,
            view,
            ctx: egui::Context::default(),
        }
    }

    fn flush(&mut self) {
        crate::commands::apply_pending(&mut self.doc, &mut self.editor, &mut self.view);
    }
    fn run(&mut self, command: EditorCommand) {
        self.editor.commands.push(command);
        self.flush();
    }
    fn op(&mut self, op: SculptOp) {
        self.run(EditorCommand::SculptCommand { node: self.id, op });
    }
    fn data(&self) -> &NodeData {
        &self.doc.scene.get(self.id).unwrap().data
    }
    fn sculpt(&self) -> &Sculpt {
        self.data().tags.sculpt().unwrap()
    }
    fn level(&self, index: usize) -> grid4d_geom::PolyMesh {
        let ObjectKind::Polygon { mesh, components } = &self.data().kind else {
            panic!("bust")
        };
        grid4d_eval::sculpt_mesh(mesh, components, self.sculpt(), index).unwrap()
    }

    fn change(&mut self, f: impl FnOnce(&mut Sculpt)) {
        let mut data = self.data().clone();
        for tag in &mut data.tags {
            if let Tag::Sculpt(s) = tag {
                f(Arc::make_mut(s));
                break;
            }
        }
        self.run(EditorCommand::Edit {
            label: "Sculpt",
            edit: SceneEdit::SetData { id: self.id, data },
        });
    }
    fn frame(&mut self, events: Vec<Event>) {
        let input = egui::RawInput {
            screen_rect: Some(egui::Rect::from_min_size(egui::Pos2::ZERO, egui::vec2(900., 800.))),
            events,
            ..Default::default()
        };
        self.ctx
            .run_ui(input, |ui| {
                egui::CentralPanel::no_frame().show(ui, |ui| self.view.show(ui, &mut self.doc, &mut self.editor));
            })
            .drop_without_applying_deltas();
        self.flush();
    }

    // Exercise the same contact path as a pressure-sensitive pen.
    fn stroke(&mut self, brush: Brush, radius: f32, from: [f32; 2], to: [f32; 2]) {
        let before = self.data().clone();
        let history = self.editor.history.undo_len();
        self.editor.sculpt.brush = brush;
        self.editor.sculpt.radius = radius;
        self.frame(vec![]);
        for (phase, [x, y], force) in [
            (TouchPhase::Start, from, 0.5),
            (TouchPhase::Move, to, 1.),
            (TouchPhase::End, to, 1.),
        ] {
            let pos = self.view.screen_position(Vec3::new(x, y, 0.)).unwrap();
            self.frame(vec![
                Event::PointerMoved(pos),
                Event::Touch {
                    device_id: egui::TouchDeviceId(0),
                    id: egui::TouchId(1),
                    pos,
                    phase,
                    force: Some(if brush == Brush::Mask { 1. } else { force }),
                },
            ]);
        }
        assert_eq!(
            self.editor.history.undo_len(),
            history + 1,
            "{brush:?} on {:?}",
            self.editor.tool
        );
        let after = self.data().clone();
        assert!(after != before);
        self.run(EditorCommand::Undo);
        assert!(self.data() == &before);
        self.run(EditorCommand::Redo);
        assert!(self.data() == &after);
    }

    fn bake(&mut self, target: usize) {
        let count = self.editor.history.undo_len();
        self.run(EditorCommand::BakeSculpt(self.id));
        self.editor.bake.options.target = target;
        self.editor.bake.options.connect = true;
        self.editor.bake.options.settings = bake::Settings {
            maps: bake::Maps::Both,
            width: 256,
            height: 256,
            distance: 18.,
            padding: 3,
        };
        self.editor
            .bake
            .start(&self.doc.scene.get(self.id).unwrap().data, None)
            .unwrap();
        let start = Instant::now();
        while !self.editor.bake.progress().unwrap().1 {
            assert!(start.elapsed() < Duration::from_secs(240));
            std::thread::sleep(Duration::from_millis(5));
        }
        self.run(EditorCommand::FinishSculptBake);
        assert_eq!(
            self.editor.history.undo_len(),
            count + 1,
            "{:?}",
            self.editor.file.alert
        );
        assert_eq!(self.sculpt().render as usize, target);
        let material = self
            .doc
            .scene
            .materials()
            .get(self.data().tags.material().unwrap())
            .unwrap();
        assert!(material.displace && material.map(grid4d_scene::Channel::Normal).is_some());
    }

    fn render(&mut self) -> Vec<u8> {
        let (pictures, errors) = crate::textures::decode_all(self.doc.scene.textures());
        assert!(errors.is_empty(), "{errors:?}");
        let number = self
            .editor
            .renders
            .start(&self.doc, pictures, self.view.camera(), None, None, None);
        let start = Instant::now();
        while self.editor.renders.running_number().is_some() {
            assert!(start.elapsed() < Duration::from_secs(240));
            std::thread::sleep(Duration::from_millis(5));
            self.flush();
        }
        let picture = self.editor.renders.picture(number).unwrap();
        assert_eq!(picture.state, crate::rendering::RenderState::Finished);
        assert_eq!(picture.rgb.len(), 80 * 80 * 3);
        assert!(picture.rgb.chunks(3).any(|p| p != &picture.rgb[..3]));
        picture.rgb.clone()
    }
}

#[test]
fn phase_19_creature_bust() {
    let mut s = Studio::new();
    let start = grid4d_io::to_bytes(&s.doc).unwrap();
    s.run(EditorCommand::AddTag(TagKind::Sculpt.default_tag()));
    s.op(SculptOp::Subdivide);
    s.stroke(Brush::Grab, 35., [52., -16.], [60., -20.]);
    s.stroke(Brush::Draw, 22., [20., 42.], [51., 48.]);
    let level = s.level(1);
    let offsets = &s.sculpt().layers[0].levels[1];
    for side in [-1., 1.] {
        assert!(
            level
                .points()
                .iter()
                .zip(offsets.iter())
                .any(|(p, d)| p.x * side > 10. && d.length() > 0.)
        );
    }
    for _ in 1..4 {
        s.op(SculptOp::Subdivide);
    }
    // Four quad splits turn 1,500 faces into 384,000. The separate
    // presentation benchmark uses a larger cage to reach 1.5 million.
    assert_eq!(s.sculpt().masks[4].len(), 384_002);
    s.stroke(Brush::Crease, 6., [24., -35.], [54., -32.]);
    let creases = s.sculpt().layers[0].levels[4].clone();
    s.editor.sculpt.strength = 1.;
    s.editor.sculpt.curve = Some([1., 0.75, 0.25]);
    s.stroke(Brush::Mask, 17., [29., 28.], [44., 28.]);
    s.editor.sculpt.curve = None;
    s.editor.sculpt.strength = 0.35;
    s.stroke(Brush::Inflate, 35., [33., 7.], [54., 5.]);
    let wrinkles = s.sculpt().layers[0].levels[4].clone();
    let before = s.level(4);
    assert!(s.sculpt().masks[4].iter().any(|&w| w >= 1.));
    for (i, &w) in s.sculpt().masks[4].iter().enumerate() {
        if w >= 1. {
            assert_eq!(wrinkles.get(i), creases.get(i));
        }
    }
    s.change(|t| t.edit = 2);
    s.stroke(Brush::Grab, 45., [42., -39.], [52., -38.]);
    assert!(wrinkles.shares(&s.sculpt().layers[0].levels[4]));
    let after = s.level(4);
    assert!(
        before
            .points()
            .iter()
            .zip(after.points())
            .zip(creases.iter())
            .any(|((a, b), d)| d.length() > 0. && a.distance(*b) > 0.1),
        "the coarse edit carries a wrinkle with it"
    );
    s.change(|t| t.edit = 4);
    s.op(SculptOp::AddLayer);
    s.editor.brushes.mirror = [false; 3];
    s.stroke(Brush::Crease, 6., [44., 4.], [54., -18.]);
    s.change(|t| {
        t.layers[1].name = "Scars".into();
        t.layers[1].strength = 0.5;
    });
    let high = s.render();
    s.bake(0);
    s.run(EditorCommand::Undo);
    s.bake(1);
    let low = s.render();
    let error = high
        .iter()
        .zip(&low)
        .map(|(&a, &b)| usize::from(a.abs_diff(b)))
        .sum::<usize>();
    println!(
        "Level 4 vs baked level 1: {error}/{} absolute RGB error",
        255 * high.len()
    );
    assert!(error < high.len() * 12, "mean absolute error must be below 12/255");

    s.editor.tool = Tool::Paint;
    s.editor.sculpt.strength = 1.;
    s.editor.brushes.mirror = [true, false, false];
    s.editor.paint.rgba = [0.06, 0.65, 0.37, 1.];
    s.stroke(Brush::Draw, 70., [15., 48.], [46., -25.]);
    let mut eval = grid4d_eval::EvaluatedScene::new();
    eval.update(&s.doc.scene);
    assert!(
        eval.vertex_colours(s.id, VertexColour::DEFAULT_NAME)
            .unwrap()
            .iter()
            .any(|v| v[0] < 0.8)
    );
    let painted = s.render();
    assert!(
        painted
            .chunks(3)
            .zip(low.chunks(3))
            .any(|(a, b)| a[0].saturating_add(12) < b[0] && a[1] > a[0])
    );
    s.editor.paint_kind = crate::PaintKind::Map;
    s.stroke(Brush::Draw, 48., [12., -44.], [43., -41.]);
    let map = s.data().tags.vertex_map(VertexMap::DEFAULT_NAME).unwrap();
    let weights: Vec<_> = (0..1502).map(|p| map.weight(p)).collect();
    assert!(weights.iter().any(|&w| w > 0.5));
    let mut bend = Node::new(
        "Jaw bend",
        ObjectKind::Bend(grid4d_geom::deform::Bend {
            strength: 0.65,
            size: Vec3::splat(300.),
            ..Default::default()
        }),
    );
    bend.data.fields.layers.push(FieldLayer::new(
        LayerSource::Map(VertexMap::DEFAULT_NAME.into()),
        Blend::Normal,
    ));
    s.run(EditorCommand::Edit {
        label: "Bend",
        edit: SceneEdit::Insert {
            parent: Some(s.id),
            index: 0,
            data: bend.data,
        },
    });
    eval.set_paint_target(Some(s.id));
    eval.set_sculpt_target(Some(s.id));
    eval.update(&s.doc.scene);
    let base = eval.sculpted(s.id).unwrap().mesh().points();
    let deformed = eval.deformed(s.id).unwrap().mesh().points();
    let mut moved = 0;
    for ((a, b), weight) in base.iter().zip(deformed).zip(weights) {
        if a.distance(*b) > 1e-4 {
            assert!(weight > 0.);
            moved += 1;
        }
    }
    assert!(moved > 0 && moved < base.len());
    let end = grid4d_io::to_bytes(&s.doc).unwrap();
    const { assert!(grid4d_io::FORMAT_VERSION >= 8) };
    assert!(grid4d_io::to_bytes(&grid4d_io::from_bytes(&end).unwrap()).unwrap() == end);
    while s.editor.history.can_undo() {
        s.run(EditorCommand::Undo);
    }
    assert!(grid4d_io::to_bytes(&s.doc).unwrap() == start);
    while s.editor.history.can_redo() {
        s.run(EditorCommand::Redo);
    }
    assert!(grid4d_io::to_bytes(&s.doc).unwrap() == end);
}

#[test]
fn phase_19_opens_the_legacy_corpus() {
    let mut s = Studio::new();
    for file in std::fs::read_dir(concat!(env!("CARGO_MANIFEST_DIR"), "/../io/tests/fixtures")).unwrap() {
        let path = file.unwrap().path();
        if matches!(path.extension().and_then(|v| v.to_str()), Some("g4d" | "oc4d")) {
            s.run(EditorCommand::OpenFile(path.clone()));
            assert!(s.editor.file.alert.is_none(), "{path:?} {:?}", s.editor.file.alert);
        }
    }
}
