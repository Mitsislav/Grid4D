//! The dialog of Character ▸ Bind to Joints… and of a Weights tag's
//! Calculate…: how the weights are found, then how far they are
//! (see `docs/reference/deformer-skin.md`).

use egui::{Button, DragValue, Grid, Id, Modal, ProgressBar, RichText};
use grid4d_geom::skin_weights::Options;
use grid4d_scene::Document;

use crate::{
    EditorCommand, EditorState,
    binding::{Purpose, WeightsFrom, can_bind},
    i18n::{key, tr},
    theme::palette as p,
};

pub fn show(ctx: &egui::Context, doc: &Document, editor: &mut EditorState) {
    let Some(purpose) = editor.binding.open else { return };
    let progress = editor.binding.progress();
    let mut run = false;
    let response = Modal::new(Id::unique("grid4d.bind_joints")).show(ctx, |ui| {
        ui.set_width(440.0);
        ui.label(
            RichText::new(tr(purpose.label()))
                .size(16.0)
                .strong()
                .color(p().text_strong),
        );
        if let Some((share, _)) = progress {
            ui.label(RichText::new(tr("Finding the weights…")).color(p().text_dim));
            ui.add_space(6.0);
            ui.add(ProgressBar::new(share).show_percentage());
            ui.add_space(8.0);
            ctx.request_repaint_after(std::time::Duration::from_millis(50));
            return ui.button(tr("Cancel")).clicked();
        }
        let about = match purpose {
            Purpose::Bind => key("The selected meshes bend with the selected joints and those below them"),
            Purpose::Calculate(_) => key("New weights for the joints this mesh is bound to, as they were then"),
        };
        ui.label(RichText::new(tr(about)).color(p().text_dim));
        ui.add_space(6.0);
        let settings = &mut editor.binding.settings;
        Grid::new("grid4d.bind_joints.options")
            .num_columns(2)
            .spacing([12.0, 6.0])
            .show(ui, |ui| {
                ui.label(tr("Weights"));
                ui.horizontal(|ui| {
                    for from in WeightsFrom::ALL {
                        ui.selectable_value(&mut settings.weights, from, tr(from.label()))
                            .on_hover_text(tr(from.hint()));
                    }
                });
                ui.end_row();
                let label = ui.label(tr("Joints per Point"));
                ui.add_enabled(
                    settings.weights == WeightsFrom::Automatic,
                    DragValue::new(&mut settings.joints_per_point)
                        .range(1..=Options::MAX_JOINTS_PER_POINT)
                        .speed(0.05),
                )
                .labelled_by(label.id)
                .on_hover_text(tr(
                    "At most this many joints move a point; the smallest weights are dropped",
                ));
                ui.end_row();
            });
        ui.add_space(8.0);
        let possible = match purpose {
            Purpose::Bind => can_bind(&doc.scene, editor.selection.as_slice()),
            Purpose::Calculate(node) => doc.scene.contains(node),
        };
        ui.horizontal(|ui| {
            run = ui.add_enabled(possible, Button::new(tr("OK"))).clicked();
            ui.button(tr("Cancel")).clicked()
        })
        .inner
    });
    if response.inner || response.should_close() {
        editor.binding.cancel();
    } else if progress.is_some_and(|(_, done)| done) {
        editor.commands.push(EditorCommand::FinishBinding);
    } else if run {
        editor.commands.push(match purpose {
            Purpose::Bind => EditorCommand::BindToJoints,
            Purpose::Calculate(node) => EditorCommand::CalculateWeights(node),
        });
    }
}
