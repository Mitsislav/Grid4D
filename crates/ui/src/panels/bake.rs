//! Settings and cancellable progress for the Sculpt tag's map bake.
use crate::{EditorCommand, EditorState, i18n::tr};
use egui::{DragValue, Grid, Id, Modal, ProgressBar};
use grid4d_geom::bake::Maps;
use grid4d_scene::{Document, Tags};

pub fn show(ctx: &egui::Context, doc: &Document, editor: &mut EditorState) {
    let Some(node) = editor.bake.node else {
        return;
    };
    let Some(data) = doc.scene.get(node).map(|node| &node.data) else {
        editor.bake.cancel();
        return;
    };
    let top = data.tags.sculpt().map_or(0, |t| t.highest());
    let mut run = false;
    let mut cancel = false;
    let progress = editor.bake.progress();
    let response = Modal::new(Id::unique("grid4d.bake")).show(ctx, |ui| {
        ui.set_width(460.);
        ui.heading(tr("Bake Sculpt Maps"));
        ui.label(&data.name);
        if let Some((fraction, _)) = progress {
            ui.add(ProgressBar::new(fraction).show_percentage());
            cancel = ui.button(tr("Cancel")).clicked();
            ctx.request_repaint_after(std::time::Duration::from_millis(50));
            return;
        }
        let options = &mut editor.bake.options;
        let s = &mut options.settings;
        Grid::new("grid4d.bake.settings")
            .num_columns(2)
            .spacing([12., 6.])
            .show(ui, |ui| {
                ui.label(tr("Source Level"));
                ui.add(DragValue::new(&mut options.source).range(0..=top));
                ui.end_row();
                ui.label(tr("Target Level"));
                ui.add(DragValue::new(&mut options.target).range(0..=top));
                ui.end_row();
                ui.label(tr("Maps"));
                ui.horizontal(|ui| {
                    ui.selectable_value(&mut s.maps, Maps::Normal, tr("Normal"));
                    ui.selectable_value(&mut s.maps, Maps::Displacement, tr("Displacement"));
                    ui.selectable_value(&mut s.maps, Maps::Both, tr("Both"));
                });
                ui.end_row();
                ui.label(tr("Resolution"));
                ui.horizontal(|ui| {
                    ui.add(
                        DragValue::new(&mut s.width)
                            .range(1..=grid4d_io::MAX_TEXTURE_SIDE)
                            .suffix(" px"),
                    );
                    ui.label("×");
                    ui.add(
                        DragValue::new(&mut s.height)
                            .range(1..=grid4d_io::MAX_TEXTURE_SIDE)
                            .suffix(" px"),
                    );
                });
                ui.end_row();
                ui.label(tr("Edge Padding"));
                ui.add(
                    DragValue::new(&mut s.padding)
                        .range(0..=grid4d_io::MAX_TEXTURE_SIDE)
                        .suffix(" px"),
                );
                ui.end_row();
                ui.label(tr("Search Distance"));
                ui.add(
                    crate::widgets::length(ui, &mut s.distance)
                        .speed(0.1)
                        .range(0.0001..=65504.),
                );
                ui.end_row();
                if s.maps != Maps::Normal {
                    ui.label(tr("Displacement"));
                    ui.horizontal(|ui| {
                        ui.selectable_value(&mut options.png, false, tr("EXR 32-bit"));
                        ui.selectable_value(&mut options.png, true, tr("PNG 16-bit"));
                    });
                    ui.end_row();
                }
                ui.label(tr("Destination"));
                ui.horizontal(|ui| {
                    ui.selectable_value(&mut options.linked, false, tr("Embedded"));
                    ui.selectable_value(&mut options.linked, true, tr("Linked"));
                });
                ui.end_row();
            });
        ui.checkbox(&mut options.connect, tr("Connect Material"));
        if options.connect {
            ui.label(tr("Assigns a new UV material and sets Render Level to the target."));
        }
        let valid = options.validate(data);
        if let Err(message) = valid {
            ui.colored_label(crate::theme::palette().warning, tr(message));
        }
        ui.horizontal(|ui| {
            run = ui.add_enabled(valid.is_ok(), egui::Button::new(tr("Bake"))).clicked();
            cancel = ui.button(tr("Cancel")).clicked();
        });
    });
    if cancel || response.should_close() {
        editor.bake.cancel();
    } else if progress.is_some_and(|(_, done)| done) {
        editor.commands.push(EditorCommand::FinishSculptBake);
    } else if run {
        let folder = if editor.bake.options.linked {
            let start = editor
                .file
                .path()
                .and_then(std::path::Path::parent)
                .map(std::path::Path::to_path_buf);
            let Some(folder) = editor.file.dialogs.pick_folder(start.as_deref()) else {
                return;
            };
            Some(folder)
        } else {
            None
        };
        if let Err(reason) = editor.bake.start(data, folder) {
            editor.bake.cancel();
            editor.file.alert = Some(crate::file::Alert {
                title: crate::i18n::key("Bake Sculpt Maps"),
                message: tr(reason).into(),
            });
        }
        ctx.request_repaint();
    }
}
