//! The dialogs of Character ▸ Mirror Weights… and Clear Small Weights…: the
//! options, then OK runs the command (see
//! `docs/reference/paint-joint-weights.md`).

use egui::{Button, DragValue, Grid, Id, Modal, RichText, Ui};
use grid4d_geom::skin_weights::Options;
use grid4d_scene::{Axis, Document};

use crate::{
    EditorCommand, EditorState,
    i18n::{key, tr, trf},
    joint_weights::{Dialog, bound, sides},
    theme::palette as p,
};

pub fn show(ctx: &egui::Context, doc: &Document, editor: &mut EditorState) {
    let Some(dialog) = editor.joint_paint.dialog else {
        return;
    };
    let (title, about) = match dialog {
        Dialog::Mirror => (
            key("Mirror Weights"),
            key("Makes one side of the selected mesh's weights like the other"),
        ),
        Dialog::ClearSmall => (
            key("Clear Small Weights"),
            key("Drops the weights that hardly move anything"),
        ),
    };
    let mut run = false;
    let response = Modal::new(Id::unique("grid4d.weights")).show(ctx, |ui| {
        ui.set_width(440.0);
        ui.label(RichText::new(tr(title)).size(16.0).strong().color(p().text_strong));
        ui.label(RichText::new(tr(about)).color(p().text_dim));
        ui.add_space(6.0);
        Grid::new("grid4d.weights.options")
            .num_columns(2)
            .spacing([12.0, 6.0])
            .show(ui, |ui| match dialog {
                Dialog::Mirror => mirror_rows(ui, editor),
                Dialog::ClearSmall => clear_rows(ui, editor),
            });
        let mesh = bound(&doc.scene, editor.selection.as_slice()).next();
        ui.add_space(4.0);
        if let Some((_, mesh, weights)) = mesh {
            if dialog == Dialog::Mirror {
                let found = sides(mesh.mesh(), weights, editor.joint_paint.mirror.axis);
                let text = trf(
                    "Joints with a partner on the other side: {0} · on the plane: {1} · without a partner: {2}",
                    &[&found.paired, &found.middle, &found.alone],
                );
                ui.label(RichText::new(text).color(p().text_dim));
            }
        } else {
            ui.label(RichText::new(tr("Select a mesh that is bound to joints")).color(p().warning));
        }
        ui.add_space(8.0);
        ui.horizontal(|ui| {
            run = ui.add_enabled(mesh.is_some(), Button::new(tr("OK"))).clicked();
            run || ui.button(tr("Cancel")).clicked()
        })
        .inner
    });
    if run {
        editor.commands.push(match dialog {
            Dialog::Mirror => EditorCommand::MirrorWeights,
            Dialog::ClearSmall => EditorCommand::ClearSmallWeights,
        });
    }
    if response.inner || response.should_close() {
        editor.joint_paint.dialog = None;
    }
}

fn mirror_rows(ui: &mut Ui, editor: &mut EditorState) {
    let settings = &mut editor.joint_paint.mirror;
    ui.label(tr("Plane"));
    ui.horizontal(|ui| {
        for (axis, name) in [(Axis::X, "X"), (Axis::Y, "Y"), (Axis::Z, "Z")] {
            ui.selectable_value(&mut settings.axis, axis, name);
        }
    })
    .response
    .on_hover_text(tr("The axis of the mesh that turns over"));
    ui.end_row();
    ui.label(tr("From"));
    ui.horizontal(|ui| {
        for (front, name) in [(true, "+"), (false, "−")] {
            ui.selectable_value(&mut settings.from_front, front, name);
        }
    })
    .response
    .on_hover_text(tr("The side that stays; the other one is made like it"));
    ui.end_row();
}

fn clear_rows(ui: &mut Ui, editor: &mut EditorState) {
    let settings = &mut editor.joint_paint.clear;
    let label = ui.label(tr("Below"));
    let mut percent = settings.below * 100.0;
    let field = DragValue::new(&mut percent)
        .range(0.0..=50.0)
        .speed(0.05)
        .max_decimals(1)
        .suffix(" %");
    if ui
        .add(field)
        .labelled_by(label.id)
        .on_hover_text(tr("Weights under this are set to 0; the others of the point fill up"))
        .changed()
    {
        settings.below = percent / 100.0;
    }
    ui.end_row();
    let label = ui.label(tr("Joints per Point"));
    ui.add(
        DragValue::new(&mut settings.joints_per_point)
            .range(1..=Options::MAX_JOINTS_PER_POINT)
            .speed(0.05),
    )
    .labelled_by(label.id)
    .on_hover_text(tr(
        "At most this many joints move a point; the smallest weights are dropped",
    ));
    ui.end_row();
}
