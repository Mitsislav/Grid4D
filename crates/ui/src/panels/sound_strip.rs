//! The document's sound over the frames of the Timeline and the Dope Sheet
//! (see `docs/reference/animation-sound.md`): its waveform at the volume set.
//! Dragging it moves the sound in time, live, as one undo step.

use egui::{Align2, Color32, CornerRadius, FontId, Mesh, Painter, PointerButton, Rect, Sense, Shape, Stroke, Ui, pos2};
use grid4d_io::SoundData;
use grid4d_scene::{Document, SceneEdit, Sound};

use crate::{
    EditorCommand, EditorState,
    i18n::{key, tr, trf},
    keys::whole_frame,
    sound::Status,
    theme::palette as p,
    time_view::FrameScale,
};

/// The strip's usual height.
pub(crate) const HEIGHT: f32 = 28.0;

/// A strip's drag: where the pointer pressed, and the sound as it was.
#[derive(Debug, Default)]
pub(crate) struct SoundStrip {
    drag: Option<(f32, Sound)>,
}

impl SoundStrip {
    /// Draws the sound in `rect` and lets it be dragged; `playhead` is where
    /// the current frame's line runs through. Nothing without a sound.
    pub(crate) fn show(
        &mut self,
        ui: &Ui,
        rect: Rect,
        id: &'static str,
        (scale, playhead): (FrameScale, Option<f32>),
        doc: &mut Document,
        editor: &mut EditorState,
    ) {
        if doc.sound.is_none() {
            self.drag = None;
            return;
        }
        let response = ui.interact(rect, egui::Id::unique(id), Sense::click_and_drag());
        self.drag(ui, &response, scale, doc, editor);
        let fps = doc.time.fps();
        let Some(sound) = &doc.sound else { return };

        let painter = ui.painter_at(rect);
        painter.rect_filled(rect, CornerRadius::ZERO, p().bg_well);
        let message = match editor.sound.status() {
            Status::Ready(data) => {
                paint_wave(&painter, rect, scale, (sound, data, fps), editor.sound.on);
                None
            }
            Status::None | Status::Loading => Some(tr("Loading the sound…").to_owned()),
            Status::Missing => Some(trf("The sound file is missing: {0}", &[&sound.source.file_name()])),
            Status::Failed(why) => Some(format!("{}: {why}", sound.source.file_name())),
        };
        if let Some(message) = message {
            painter.text(
                rect.left_center() + egui::vec2(8.0, 0.0),
                Align2::LEFT_CENTER,
                message,
                FontId::proportional(11.0),
                p().text_dim,
            );
        }
        if let Some(x) = playhead {
            painter.vline(x, rect.y_range(), Stroke::new(1.5, p().accent));
        }
        if let Some((_, before)) = &self.drag {
            let by = sound.start - before.start;
            painter.text(
                rect.right_center() - egui::vec2(8.0, 0.0),
                Align2::RIGHT_CENTER,
                format!("{by:+} F"),
                FontId::proportional(11.0),
                p().text_strong,
            );
        }

        editor.time_view.navigate(ui, &response, scale, &doc.time, true);
        response.context_menu(|ui| menu(ui, editor));
        if response.hovered() {
            editor.status_hint = Some(key(
                "Sound: drag to move it in time · right-click for more · wheel zooms",
            ));
            ui.ctx().set_cursor_icon(egui::CursorIcon::ResizeHorizontal);
        }
    }

    fn drag(
        &mut self,
        ui: &Ui,
        response: &egui::Response,
        scale: FrameScale,
        doc: &mut Document,
        editor: &mut EditorState,
    ) {
        if response.drag_started_by(PointerButton::Primary)
            && let Some(at) = ui.input(|i| i.pointer.press_origin())
        {
            self.drag = doc.sound.clone().map(|sound| (at.x, sound));
        }
        let Some((from, before)) = &self.drag else { return };
        if ui.input(|i| i.key_pressed(egui::Key::Escape)) {
            doc.sound = Some(before.clone());
            self.drag = None;
            return;
        }
        if let (Some(at), Some(sound)) = (response.interact_pointer_pos(), &mut doc.sound) {
            let by = whole_frame(f64::from((at.x - from) / scale.px_per_frame)).unwrap_or(0);
            sound.start = before
                .start
                .saturating_add(by)
                .clamp(-Sound::MAX_START, Sound::MAX_START);
        }
        if !response.is_pointer_button_down_on() {
            if doc.sound.as_ref() != Some(before) {
                editor.commands.push(EditorCommand::CommitLive {
                    inverse: SceneEdit::SetSound(Some(before.clone())),
                    label: "Move Sound",
                });
            }
            self.drag = None;
        }
    }
}

/// What a right click on the sound offers.
fn menu(ui: &mut Ui, editor: &mut EditorState) {
    let ready = matches!(editor.sound.status(), Status::Ready(_));
    if ui.button(tr("Sound Settings…")).clicked() {
        show_settings(editor);
        ui.close();
    }
    if ui
        .add_enabled(ready, egui::Button::new(tr("Fit Range to Sound")))
        .clicked()
    {
        editor.commands.push(EditorCommand::FitRangeToSound);
        ui.close();
    }
    ui.separator();
    if ui.button(tr("Remove Sound")).clicked() {
        editor.commands.push(EditorCommand::RemoveSound);
        ui.close();
    }
}

/// Shows the project page of the Attribute Manager, which has the sound's
/// settings.
pub(crate) fn show_settings(editor: &mut EditorState) {
    editor.commands.push(EditorCommand::DeselectAll);
    editor.panes.show = Some(crate::workspace::Pane::Attributes);
}

/// The waveform: for each point across, a line from the lowest to the highest
/// value heard in its time; red where it is cut off.
fn paint_wave(
    painter: &Painter,
    rect: Rect,
    scale: FrameScale,
    (sound, data, fps): (&Sound, &SoundData, u32),
    on: bool,
) {
    // Where the sound begins and ends.
    let clip = |frame: f64| scale.x(frame).clamp(rect.left(), rect.right());
    let span = clip(f64::from(sound.start))..=clip(sound.frame_at(data.seconds(), fps));
    if span.end() - span.start() < 0.5 {
        return;
    }
    painter.rect_filled(
        Rect::from_x_y_ranges(span.clone(), rect.y_range()),
        CornerRadius::ZERO,
        p().bg_header,
    );
    let (wave, cut) = if on && sound.volume > 0 {
        (p().sim_cache, p().record)
    } else {
        (p().text_dim, p().text_dim)
    };
    let (gain, half) = (sound.gain().max(0.02), rect.height() * 0.5 - 1.0);
    let mut mesh = Mesh::default();
    let mut bar = |x: f32, top: f32, bottom: f32, color: Color32| {
        let centre = rect.center().y;
        mesh.add_colored_rect(
            Rect::from_min_max(pos2(x, centre - top * half), pos2(x + 1.0, centre - bottom * half)),
            color,
        );
    };
    let mut x = span.start().floor();
    while x < *span.end() {
        let second = |x: f32| sound.seconds_at(scale.frame_at(x), fps);
        if let Some([low, high]) = data.peak(second(x), second(x + 1.0)) {
            let [low, high] = [low, high].map(|v| f32::from(v) / 32_768.0 * gain);
            // Silence is a thin line.
            let edge = 0.5 / half;
            bar(x, high.min(1.0).max(edge), low.max(-1.0).min(-edge), wave);
            if high > 1.0 {
                bar(x, 1.0, 1.0 - 2.0 / half, cut);
            }
            if low < -1.0 {
                bar(x, 2.0 / half - 1.0, -1.0, cut);
            }
        }
        x += 1.0;
    }
    painter.add(Shape::mesh(mesh));
}
