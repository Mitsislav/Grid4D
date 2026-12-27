//! Bottom status line: contextual help on the left, scene/GPU info on the right.

use egui::{Align, Layout, RichText, Ui};
use grid4d_scene::Document;

use crate::i18n::{tr, trf};
use crate::{EditorState, theme::palette as p};

pub fn show(ui: &mut Ui, doc: &Document, editor: &EditorState) {
    ui.horizontal_centered(|ui| {
        let hint = editor
            .chord
            .map(crate::shortcuts::Chord::hint)
            .or(editor.status_hint)
            .unwrap_or_else(|| match editor.tool {
                crate::Tool::Paint => editor.paints(doc).hint(),
                tool => tool.hint(),
            });
        let hint = tr(hint);
        match editor.simulation.baking() {
            Some((done, target)) => ui.label(
                RichText::new(trf("Simulating: frame {0} of {1} — Esc stops", &[&done, &target]))
                    .color(p().text_strong)
                    .size(11.5),
            ),
            None if editor.simulation.is_full() => ui.label(
                RichText::new(trf(
                    "The simulation cache is full ({0} MB): raise Cache Memory in the Project settings",
                    &[&doc.simulation.memory_limit_mb],
                ))
                .color(p().warning)
                .size(11.5),
            ),
            None if editor.generators_waiting => ui.label(
                RichText::new(tr("A slow generator updates when you release"))
                    .color(p().text_strong)
                    .size(11.5),
            ),
            None => ui.label(RichText::new(hint).color(p().text_dim).size(11.5)),
        };
        ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
            ui.label(
                RichText::new(editor.renderer_info.as_str())
                    .color(p().text_faint)
                    .size(11.0),
            );
            ui.separator();
            // Linked pictures that are not where the document says.
            let missing = editor.textures.missing(doc.scene.textures());
            if missing > 0 {
                ui.label(
                    RichText::new(trf("Missing textures: {0}", &[&missing]))
                        .color(p().warning)
                        .size(11.0),
                )
                .on_hover_text(tr(
                    "Window › Texture Manager shows them; Relink… or Relink Folder… finds them",
                ));
                ui.separator();
            }
            if matches!(editor.tool, crate::Tool::Sculpt | crate::Tool::Paint)
                && let Some(data) = editor
                    .selection
                    .active()
                    .and_then(|id| doc.scene.get(id))
                    .map(|n| &n.data)
                && let grid4d_scene::ObjectKind::Polygon { mesh, .. } = &data.kind
            {
                use grid4d_scene::Tags;
                let tag = data
                    .tags
                    .sculpt()
                    .filter(|t| t.enabled && editor.tool == crate::Tool::Sculpt);
                let level = tag.map_or(0, |t| t.level(grid4d_scene::SculptLevel::Edit));
                let points = tag
                    .and_then(|t| t.active_layer())
                    .and_then(|l| l.levels.get(level))
                    .map_or_else(|| mesh.mesh().point_count(), |offsets| offsets.len());
                ui.label(
                    RichText::new(trf(
                        "Level {0} / {1} points / {2} masked",
                        &[&level, &points, &editor.brushes.masked],
                    ))
                    .color(p().text_dim)
                    .size(11.),
                );
                return;
            }
            let objects = doc.scene.len();
            let selected = editor.selection.len();
            ui.label(
                RichText::new(trf("{0} objects · {1} selected", &[&objects, &selected]))
                    .color(p().text_dim)
                    .size(11.0),
            );
        });
    });
}
