//! Native end-to-end stroke timing, including the editor and presentation.
//! Run with cargo run --release --example sculpt_view on an idle desktop.
use std::{sync::Arc, time::Instant};

use glam::Vec3;
use grid4d_scene::{Document, MeshHandle, Node, ObjectKind, Sculpt, Tag, Tags};
use grid4d_ui::{
    EditorState, Tool, ViewportPanel,
    shell::Shell,
    workspace::{Layout, Workspace},
};

const WARM: usize = 12;
const SAMPLES: usize = 120;

struct Run {
    shell: Shell,
    frame: usize,
    last: Instant,
    intervals: Vec<f64>,
}

impl Run {
    fn new(cc: &eframe::CreationContext<'_>) -> Self {
        let gpu = cc.wgpu_render_state.as_ref().expect("native wgpu");
        println!("{:?}", gpu.adapter.get_info());
        let mut doc = Document::new("Sculpt timing");
        let mesh = MeshHandle::new(grid4d_geom::primitives::cube(Vec3::splat(500.), [31, 31, 32]));
        let base = mesh.mesh();
        let counts = grid4d_geom::multires::point_counts(
            base.point_count(),
            mesh.topology().edge_count(),
            base.face_count(),
            base.corner_count(),
            4,
        )
        .expect("four levels");
        let mut tag = Sculpt::zero(counts[0]);
        for &count in &counts[1..] {
            tag = tag.subdivided(count);
        }
        println!("Level 4: {} quads, {} points", base.face_count() * 256, counts[4]);
        let mut node = Node::new("Level four", ObjectKind::polygon(mesh));
        node.data.tags.push(Tag::Sculpt(tag.into()));
        let id = doc.scene.insert(node);
        let mut editor = EditorState::default();
        editor.selection.set_single(id);
        editor.tool = Tool::Sculpt;
        let mut viewport = ViewportPanel::new(Some(gpu));
        viewport.show_views(Some(3));
        // Frame a smaller region for the close-up. The optional argument
        // changes zoom without changing the model or the brush diameter.
        let width = std::env::args()
            .nth(1)
            .map_or(148., |arg| arg.parse::<f32>().expect("framing width in cm"));
        let mut framing = Document::new("Framing");
        framing.scene.insert(Node::new(
            "Bounds",
            ObjectKind::polygon(MeshHandle::new(grid4d_geom::primitives::cube(
                Vec3::splat(width),
                [1; 3],
            ))),
        ));
        viewport.frame_scene(&framing.scene);
        let shell = Shell::new(doc, editor, viewport, Workspace::new(Layout::Sculpt));
        Self {
            shell,
            frame: 0,
            last: Instant::now(),
            intervals: Vec::with_capacity(SAMPLES),
        }
    }
}

impl eframe::App for Run {
    fn raw_input_hook(&mut self, ctx: &egui::Context, input: &mut egui::RawInput) {
        use egui::{Event, Modifiers, PointerButton};
        let now = Instant::now();
        let i = self.frame;
        self.frame += 1;
        input.focused = true;
        input.events.clear();
        let scale = ctx.pixels_per_point();
        self.shell.editor.sculpt.radius = 100. / scale;
        if (WARM + 1..=WARM + SAMPLES).contains(&i) {
            self.intervals.push((now - self.last).as_secs_f64() * 1000.);
        }
        self.last = now;
        if i < 2 {
            return;
        }
        let view = &self.shell.panels.viewport;
        let origin = view.screen_position(Vec3::ZERO).expect("visible centre");
        if i == 3 {
            let right = view.screen_position(Vec3::X * 100.).expect("visible reference");
            println!(
                "200 px diameter, {:.3} cm/px, scale {scale}",
                100. / (origin.distance(right) * scale)
            );
        }
        // A 90 px circle at just over one default spacing per refresh.
        let angle = f32::from(u16::try_from(i.saturating_sub(3)).expect("short run")) * 0.224;
        let pos = origin + egui::Vec2::angled(angle) * (90. / scale);
        input.events.push(Event::PointerMoved(pos));
        if i == 3 || i == WARM + SAMPLES + 1 {
            input.events.push(Event::PointerButton {
                pos,
                button: PointerButton::Primary,
                pressed: i == 3,
                modifiers: Modifiers::NONE,
            });
        }
    }

    fn ui(&mut self, ui: &mut egui::Ui, _frame: &mut eframe::Frame) {
        self.shell.ui(ui);
        if self.frame == 5 {
            println!(
                "Tool {:?}, view {:?}, hint {:?}, pointer down {}",
                self.shell.editor.tool,
                self.shell.panels.viewport.view_kind(),
                self.shell.editor.status_hint,
                ui.input(|s| s.pointer.primary_down())
            );
        }
        if self.frame == WARM + SAMPLES + 2 {
            let id = self.shell.doc.scene.roots()[0];
            let tag = self
                .shell
                .doc
                .scene
                .get(id)
                .expect("object")
                .data
                .tags
                .sculpt()
                .expect("tag");
            let moved = tag.layers[0].levels[4].iter().filter(|v| **v != Vec3::ZERO).count();
            assert!(
                moved > 0 && self.shell.editor.history.undo_len() == 1,
                "no complete stroke: {moved} points and {} undo steps",
                self.shell.editor.history.undo_len()
            );
            self.intervals.sort_unstable_by(f64::total_cmp);
            let ms = self.intervals.iter().sum::<f64>() / 120.;
            println!(
                "{moved} points moved, {SAMPLES} frames, mean {ms:.2} ms, median {:.2} ms, p95 {:.2} ms, {:.2} fps",
                self.intervals[SAMPLES / 2],
                self.intervals[SAMPLES * 95 / 100 - 1],
                1000. / ms
            );
            self.shell.editor.file.mark_saved(&self.shell.editor.history);
            ui.ctx().send_viewport_cmd(egui::ViewportCommand::Close);
        }
        ui.ctx().request_repaint();
    }
}

fn main() -> eframe::Result {
    let mut options = eframe::NativeOptions {
        viewport: egui::ViewportBuilder::default().with_inner_size([1280., 720.]),
        persist_window: false,
        ..Default::default()
    };
    if let eframe::egui_wgpu::WgpuSetup::CreateNew(setup) = &mut options.wgpu_options.wgpu_setup {
        let original = Arc::clone(&setup.device_descriptor);
        setup.device_descriptor = Arc::new(move |adapter| {
            let mut desc = original(adapter);
            desc.required_limits.max_buffer_size = adapter.limits().max_buffer_size.min(512 << 20);
            desc
        });
    }
    eframe::run_native(
        "Grid4D sculpt timing",
        options,
        Box::new(|cc| Ok(Box::new(Run::new(cc)))),
    )
}
