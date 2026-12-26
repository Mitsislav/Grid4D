//! Character ▸ Mirror Joints… dialog: the options, then OK runs the command
//! (see `docs/reference/object-joint.md`).

use egui::{Grid, Id, Modal, RichText, TextEdit};
use grid4d_scene::Axis;

use crate::i18n::{key, tr};
use crate::{EditorCommand, EditorState, theme::palette as p};

pub fn show(ctx: &egui::Context, editor: &mut EditorState) {
    if !editor.show_mirror_joints {
        return;
    }
    let mut run = false;
    let response = Modal::new(Id::unique("grid4d.mirror_joints")).show(ctx, |ui| {
        ui.set_width(440.0);
        ui.label(
            RichText::new(tr("Mirror Joints"))
                .size(16.0)
                .strong()
                .color(p().text_strong),
        );
        ui.label(
            RichText::new(tr(
                "Copies the selected joints and what is below them to the other side.",
            ))
            .color(p().text_dim),
        );
        ui.add_space(6.0);
        let settings = &mut editor.mirror_joints;
        Grid::new("grid4d.mirror_joints.options")
            .num_columns(2)
            .spacing([12.0, 6.0])
            .show(ui, |ui| {
                ui.label(tr("Plane"));
                ui.horizontal(|ui| {
                    for (axis, name) in [(Axis::X, "X"), (Axis::Y, "Y"), (Axis::Z, "Z")] {
                        ui.selectable_value(&mut settings.axis, axis, name);
                    }
                })
                .response
                .on_hover_text(tr("The axis that turns over"));
                ui.end_row();
                ui.label(tr("Across"));
                ui.horizontal(|ui| {
                    ui.selectable_value(&mut settings.world, false, tr("Parent"))
                        .on_hover_text(tr("Through the parent's origin, along its axes"));
                    ui.selectable_value(&mut settings.world, true, tr("World"))
                        .on_hover_text(tr("Through the world's origin, along its axes"));
                });
                ui.end_row();
                for (label, text) in [
                    (key("Find"), &mut settings.find),
                    (key("Replace"), &mut settings.replace),
                ] {
                    let label = ui.label(tr(label));
                    ui.add(TextEdit::singleline(text).desired_width(160.0))
                        .labelled_by(label.id)
                        .on_hover_text(tr("The two are exchanged in the copies' names, whichever a name has"));
                    ui.end_row();
                }
            });
        ui.add_space(8.0);
        ui.horizontal(|ui| {
            run = ui.button(tr("OK")).clicked();
            run || ui.button(tr("Cancel")).clicked()
        })
        .inner
    });
    if run {
        editor.commands.push(EditorCommand::MirrorJoints);
    }
    if response.inner || response.should_close() {
        editor.show_mirror_joints = false;
    }
}
