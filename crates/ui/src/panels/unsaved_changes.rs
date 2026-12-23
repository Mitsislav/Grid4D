//! "Save changes?" — shown when New, Open or Quit would replace a document
//! with unsaved changes. The answer is queued as a command.

use egui::{Id, Modal, RichText};
use grid4d_scene::Document;

use crate::i18n::{key, tr, trf};
use crate::{
    EditorCommand, EditorState,
    file::{FileAction, UnsavedChoice},
    theme::palette as p,
};

pub fn show(ctx: &egui::Context, doc: &Document, editor: &mut EditorState) {
    let Some(action) = editor.file.pending() else { return };
    let mut choice = None;
    let response = Modal::new(Id::unique("grid4d.unsaved_changes")).show(ctx, |ui| {
        ui.set_width(400.0);
        ui.label(
            RichText::new(trf("Save changes to “{0}”?", &[&editor.file.display_name(doc)]))
                .size(15.0)
                .strong()
                .color(p().text_strong),
        );
        ui.add_space(6.0);
        ui.label(RichText::new(tr(consequence(action))).color(p().text_dim));
        ui.add_space(14.0);
        ui.horizontal(|ui| {
            if ui.button(tr("Save")).clicked() {
                choice = Some(UnsavedChoice::Save);
            }
            if ui.button(tr("Don't Save")).clicked() {
                choice = Some(UnsavedChoice::Discard);
            }
            if ui.button(tr("Cancel")).clicked() {
                choice = Some(UnsavedChoice::Cancel);
            }
        });
    });
    // Escape or a click outside the dialog cancels.
    if choice.is_none() && response.should_close() {
        choice = Some(UnsavedChoice::Cancel);
    }
    if let Some(choice) = choice {
        editor.commands.push(EditorCommand::AnswerUnsaved(choice));
    }
}

const fn consequence(action: &FileAction) -> &'static str {
    match action {
        FileAction::New | FileAction::NewFromExample(_) => {
            key("Your changes will be lost if you start a new document without saving.")
        }
        FileAction::Open | FileAction::OpenPath(_) => {
            key("Your changes will be lost if you open another document without saving.")
        }
        FileAction::Quit => key("Your changes will be lost if you quit without saving."),
    }
}
