//! Edit ▸ Preferences…: the user's settings, written at once (they are not
//! document data, so not undoable). Spec: `docs/reference/workspace-preferences.md`.

use egui::{ComboBox, DragValue, Grid, Id, RichText, Ui, Window};
use grid4d_raytrace_gpu::GpuError;
use grid4d_render::ShadingMode;

use crate::i18n::{key, tr, trf};
use crate::{
    EditorCommand, EditorState,
    i18n::Language,
    panels::viewport::shading_label,
    preferences::{Preferences, Units},
    render_card::{RenderWith, reason},
    theme::{ColorTheme, palette as p},
    widgets::{attr_label, section_heading},
};

const LABEL_WIDTH: f32 = 150.0;
const WINDOW_WIDTH: f32 = 370.0;

pub fn show(ctx: &egui::Context, editor: &mut EditorState) {
    if !editor.show_preferences {
        return;
    }
    let mut open = true;
    let mut apply_views = false;
    Window::new(tr("Preferences"))
        .id(Id::unique("grid4d.preferences"))
        .open(&mut open)
        .collapsible(false)
        .resizable(false)
        .default_width(WINDOW_WIDTH)
        .default_pos(ctx.content_rect().center() - egui::vec2(WINDOW_WIDTH * 0.5, 200.0))
        .show(ctx, |ui| {
            ui.set_width(WINDOW_WIDTH);
            let card = editor.renders.cards().status(editor.preferences.render_with);
            apply_views = contents(ui, &mut editor.preferences, card);
            ui.collapsing(tr("Brush Presets"), |ui| {
                egui::ScrollArea::vertical()
                    .max_height(160.)
                    .show(ui, |ui| super::brushes::presets(ui, editor, true));
            });
        });
    if apply_views {
        editor.commands.push(EditorCommand::ApplyViewDefaults);
    }
    editor.show_preferences = open;
}

/// The settings; returns whether Apply to Views was clicked. `card`: the
/// graphics card renders use, or why none, once one was looked for.
fn contents(ui: &mut Ui, prefs: &mut Preferences, card: Option<Result<(String, String), GpuError>>) -> bool {
    section_heading(ui, "Interface");
    Grid::new("grid4d.preferences.interface").num_columns(2).show(ui, |ui| {
        attr_label(ui, "Theme", LABEL_WIDTH);
        ComboBox::from_id_salt("grid4d.preferences.theme")
            .selected_text(tr(prefs.theme.label()))
            .show_ui(ui, |ui| {
                for theme in ColorTheme::ALL {
                    ui.selectable_value(&mut prefs.theme, theme, tr(theme.label()));
                }
            });
        ui.end_row();
        attr_label(ui, "Language", LABEL_WIDTH);
        ComboBox::from_id_salt("grid4d.preferences.language")
            .selected_text(prefs.language.label())
            .show_ui(ui, |ui| {
                // Each language in itself.
                for language in Language::ALL {
                    ui.selectable_value(&mut prefs.language, language, language.label());
                }
            });
        ui.end_row();
    });

    section_heading(ui, "Units");
    Grid::new("grid4d.preferences.units").num_columns(2).show(ui, |ui| {
        attr_label(ui, "Length Unit", LABEL_WIDTH);
        ComboBox::from_id_salt("grid4d.preferences.length_unit")
            .selected_text(format!("{} ({})", tr(prefs.units.label()), prefs.units.symbol()))
            .show_ui(ui, |ui| {
                for units in Units::ALL {
                    ui.selectable_value(
                        &mut prefs.units,
                        units,
                        format!("{} ({})", tr(units.label()), units.symbol()),
                    );
                }
            });
        ui.end_row();
    });

    section_heading(ui, "Undo");
    Grid::new("grid4d.preferences.undo").num_columns(2).show(ui, |ui| {
        attr_label(ui, "Undo Depth", LABEL_WIDTH);
        ui.add(
            DragValue::new(&mut prefs.undo_depth)
                .speed(1.0)
                .range(Preferences::UNDO_DEPTH)
                .suffix(format!(" {}", tr("steps"))),
        )
        .on_hover_text(tr(
            "How many steps Undo can go back; lowering it drops the oldest at once",
        ));
        ui.end_row();
    });

    section_heading(ui, "Autosave");
    Grid::new("grid4d.preferences.autosave").num_columns(2).show(ui, |ui| {
        attr_label(ui, "Autosave", LABEL_WIDTH);
        ui.checkbox(&mut prefs.autosave, "")
            .on_hover_text(tr("Keep a recovery copy of unsaved work, offered after a crash"));
        ui.end_row();
        attr_label(ui, "Every", LABEL_WIDTH);
        ui.add_enabled(
            prefs.autosave,
            DragValue::new(&mut prefs.autosave_minutes)
                .speed(0.2)
                .range(Preferences::AUTOSAVE_MINUTES)
                .suffix(format!(" {}", tr("min"))),
        );
        ui.end_row();
    });

    section_heading(ui, "Render");
    Grid::new("grid4d.preferences.rendering").num_columns(2).show(ui, |ui| {
        attr_label(ui, "Render With", LABEL_WIDTH);
        let combo = ComboBox::from_id_salt("grid4d.preferences.render_with")
            .selected_text(tr(prefs.render_with.label()))
            .width(180.0)
            .show_ui(ui, |ui| {
                for with in RenderWith::ALL {
                    ui.selectable_value(&mut prefs.render_with, with, tr(with.label()));
                }
            })
            .response;
        ui.ctx()
            .accesskit_node_builder(combo.id, |node| node.set_label(tr("Render With")));
        combo.on_hover_text(tr(
                "What renders the final pictures and the Render View. Automatic: the graphics card when it can render the scene, else the processor. The picture is the same",
            ));
        ui.end_row();
    });
    let status = match (prefs.render_with, card) {
        (RenderWith::Processor, _) => None,
        (_, None) => Some(tr("The graphics card is tried by the first render.").to_owned()),
        (_, Some(Ok((name, backend)))) => Some(format!("{name} ({backend})")),
        (_, Some(Err(error))) => Some(trf("Processor: {0}", &[&reason(&error)])),
    };
    if let Some(status) = status {
        ui.label(RichText::new(status).size(11.0).color(p().text_dim));
    }

    section_heading(ui, "Views");
    let views = &mut prefs.views;
    Grid::new("grid4d.preferences.views").num_columns(2).show(ui, |ui| {
        attr_label(ui, "Shading", LABEL_WIDTH);
        ComboBox::from_id_salt("grid4d.preferences.shading")
            .selected_text(tr(shading_label(views.shading)))
            .width(180.0)
            .show_ui(ui, |ui| {
                for mode in ShadingMode::ALL {
                    ui.selectable_value(&mut views.shading, mode, tr(shading_label(mode)));
                }
            });
        ui.end_row();
        for (label, value) in [
            (key("Grid"), &mut views.grid),
            (key("World Axis"), &mut views.world_axis),
            (key("HUD"), &mut views.hud),
        ] {
            attr_label(ui, label, LABEL_WIDTH);
            ui.checkbox(value, "");
            ui.end_row();
        }
    });
    ui.add_space(4.0);
    ui.horizontal(|ui| {
        ui.add_space(LABEL_WIDTH + 8.0);
        ui.button(tr("Apply to Views"))
            .on_hover_text(tr("Views get these settings when Grid4D starts; this applies them now"))
            .clicked()
    })
    .inner
}
