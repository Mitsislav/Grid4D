//! Brush palette shared with the preset controls in Preferences.
use crate::{
    EditorState, Tool,
    brushes::BrushPreset,
    i18n::tr,
    icons::Icon,
    widgets::{IconStyle, icon_button, section_heading},
};
use egui::{Button, ScrollArea, Ui};
use grid4d_geom::sculpt::Brush;

fn activate(editor: &mut EditorState) {
    editor.tool = Tool::Sculpt;
    editor.brushes.show_options = true;
    editor.panes.show = Some(crate::workspace::Pane::Attributes);
}

pub fn show(ui: &mut Ui, editor: &mut EditorState) {
    ScrollArea::vertical().auto_shrink([false; 2]).show(ui, |ui| {
        section_heading(ui, "Brushes");
        if ui.selectable_label(editor.tool == Tool::Paint, tr("Paint")).clicked() {
            editor.tool = Tool::Paint;
            editor.brushes.show_options = true;
            editor.panes.show = Some(crate::workspace::Pane::Attributes);
        }
        let cols = (ui.available_width() / 145.).floor().max(1.) as usize;
        egui::Grid::new("brush.palette")
            .num_columns(cols)
            .spacing([6., 2.])
            .show(ui, |ui| {
                for (index, brush) in Brush::ALL.into_iter().enumerate() {
                    ui.horizontal(|ui| {
                        let selected = editor.tool == Tool::Sculpt && editor.sculpt.brush == brush;
                        let icon = icon_button(
                            ui,
                            Icon::Brush(brush),
                            IconStyle {
                                selected,
                                size: 32.,
                                ..Default::default()
                            },
                            brush.label(),
                        );
                        let label = ui.selectable_label(selected, tr(brush.label()));
                        if icon.clicked() || label.clicked() {
                            editor.brushes.select(&mut editor.sculpt, brush);
                            activate(editor);
                        }
                    });
                    if (index + 1) % cols == 0 {
                        ui.end_row();
                    }
                }
            });
        ui.separator();
        section_heading(ui, "Brush Presets");
        presets(ui, editor, false);
    });
}

pub(super) fn presets(ui: &mut Ui, editor: &mut EditorState, manage: bool) {
    let name = &mut editor.brushes.name;
    ui.add(
        egui::TextEdit::singleline(name)
            .hint_text(tr("Preset name"))
            .char_limit(64)
            .desired_width(ui.available_width()),
    );
    let list = &mut editor.preferences.brush_presets;
    let existing = list.iter().position(|p| p.name == name.trim());
    let action = if existing.is_some() {
        tr("Update Preset")
    } else {
        tr("Save Preset")
    };
    if ui.add_enabled(!name.trim().is_empty(), Button::new(action)).clicked() {
        let name = std::mem::take(name);
        let preset = BrushPreset::new(&name, editor.sculpt, editor.brushes.stamp(editor.sculpt.brush));
        if let Some(i) = existing {
            list[i] = preset;
        } else {
            list.push(preset);
        }
    }
    let mut load = None;
    let mut remove = None;
    for (index, preset) in list.iter().enumerate() {
        ui.horizontal(|ui| {
            if manage && ui.small_button(tr("Remove")).clicked() {
                remove = Some(index);
            }
            if ui.selectable_label(false, &preset.name).clicked() {
                load = Some(index);
            }
        });
    }
    if let Some(i) = remove {
        list.remove(i);
    } else if let Some(i) = load {
        editor.brushes.load(&mut editor.sculpt, &list[i]);
        activate(editor);
    }
}
