//! The Dope Sheet (see `docs/reference/animation-dope-sheet.md`): the keys of
//! every animated object over the frames, to time a whole scene. Keys of any
//! objects are selected, moved, copied, scaled, pasted and deleted together.
//!
//! Drags write the tracks live and record one undo step when they end
//! (`EditorCommand::CommitLiveAll`); menu commands, Paste and Delete are
//! `EditorCommand::EditDopeKeys`. The rows are listed again only when the
//! scene, the listed objects or the folding change, and only those in view are
//! drawn.

use std::{
    collections::{HashMap, HashSet},
    ops::Range,
};

use egui::{
    Align2, CornerRadius, CursorIcon, Event, FontId, PointerButton, Pos2, Rect, Response, RichText, ScrollArea, Sense,
    Shape, Stroke, StrokeKind, Ui, UiBuilder, pos2, vec2,
};
use grid4d_scene::{Curve, Document, Interpolation, NodeData, NodeId, Param, SceneEdit};

use crate::i18n::{key, tr, trf};
use crate::{
    CurveKey, EditorCommand, EditorState, FrameCurves, SelectMode,
    icons::{self, Icon},
    keys::{DopeOp, KeyClipboard, KeySet, Retime, curve_of, key_exists, track_order, whole_frame},
    panels::sound_strip::{self, SoundStrip},
    theme::{metrics, palette as p},
    time_view::FrameScale,
    widgets::{header_row, key_menus, param_color},
};

const LIST_WIDTH: f32 = 190.0;
const RULER_HEIGHT: f32 = 20.0;
/// The selection range under the frame numbers.
const BAND_HEIGHT: f32 = 12.0;
const ROW: f32 = metrics::ROW_HEIGHT - 3.0;
/// Room for the scroll bar right of the keys.
const SCROLL_BAR: f32 = 12.0;
const SIDE_MARGIN: f32 = 12.0;
/// Half a key mark's height.
const MARK: f32 = 4.5;
/// A key mark is hit within this many points of the pointer.
const PICK: f32 = 6.0;
/// The width of the grips at the selection range's ends.
const GRIP: f32 = 7.0;

/// What a row lists.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
enum RowOf {
    /// The keys of every listed object.
    All,
    /// An object's keys, on all its tracks.
    Object(NodeId),
    Track(NodeId, Param),
}

/// A row, and where its frames with keys are in [`Rows::frames`].
#[derive(Clone, Debug)]
struct Row {
    of: RowOf,
    frames: Range<usize>,
}

/// What the rows were listed for.
#[derive(Clone, Debug, PartialEq)]
struct RowsKey {
    revision: u64,
    /// The selected objects, when only they are listed.
    only: Option<Vec<NodeId>>,
    folded: HashSet<NodeId>,
}

/// The rows, listed again only when [`RowsKey`] changes.
#[derive(Debug, Default)]
struct Rows {
    key: Option<RowsKey>,
    rows: Vec<Row>,
    /// Each row's frames with keys, sorted, and how many keys are there.
    frames: Vec<(f64, u32)>,
    /// The listed objects, in order.
    nodes: Vec<NodeId>,
}

impl Rows {
    /// Lists the rows again if something changed; `true` if it did.
    fn update(&mut self, doc: &Document, editor: &EditorState, folded: &HashSet<NodeId>) -> bool {
        let only = editor.dope.only_selected.then(|| editor.selection.as_slice());
        let same = self.key.as_ref().is_some_and(|key| {
            key.revision == doc.scene.revision() && key.only.as_deref() == only && key.folded == *folded
        });
        if same {
            return false;
        }
        self.key = Some(RowsKey {
            revision: doc.scene.revision(),
            only: only.map(<[NodeId]>::to_vec),
            folded: folded.clone(),
        });
        self.rows.clear();
        self.frames.clear();
        self.nodes.clear();
        self.rows.push(Row {
            of: RowOf::All,
            frames: 0..0,
        });
        let mut all: Vec<f64> = Vec::new();
        let mut frames: Vec<f64> = Vec::new();
        // In the Object Manager's order, without what it leaves out.
        let mut stack: Vec<NodeId> = doc.scene.roots().iter().rev().copied().collect();
        while let Some(id) = stack.pop() {
            let Some(node) = doc.scene.get(id) else { continue };
            if !doc.scene.layer_switches(id).manager {
                continue;
            }
            stack.extend(node.children().iter().rev());
            let listed = !editor.dope.only_selected || editor.selection.contains(id);
            if !listed || node.data.tracks.is_empty() {
                continue;
            }
            self.nodes.push(id);
            frames.clear();
            for track in &node.data.tracks {
                frames.extend(track.curve.keys().iter().map(|k| k.frame));
            }
            all.extend_from_slice(&frames);
            let range = self.push_frames(&mut frames);
            self.rows.push(Row {
                of: RowOf::Object(id),
                frames: range,
            });
            if folded.contains(&id) {
                continue;
            }
            for param in track_order(&node.data) {
                frames.clear();
                if let Some(curve) = curve_of(doc, id, param) {
                    frames.extend(curve.keys().iter().map(|k| k.frame));
                }
                let range = self.push_frames(&mut frames);
                self.rows.push(Row {
                    of: RowOf::Track(id, param),
                    frames: range,
                });
            }
        }
        self.rows[0].frames = self.push_frames(&mut all);
        true
    }

    /// Adds a row's key frames, equal ones counted together.
    fn push_frames(&mut self, frames: &mut [f64]) -> Range<usize> {
        frames.sort_by(f64::total_cmp);
        let start = self.frames.len();
        for &frame in &*frames {
            match self.frames[start..].last_mut() {
                Some((last, count)) if *last == frame => *count += 1,
                _ => self.frames.push((frame, 1)),
            }
        }
        start..self.frames.len()
    }

    fn frames_of(&self, row: &Row) -> &[(f64, u32)] {
        self.frames.get(row.frames.clone()).unwrap_or_default()
    }

    /// The curves of `of`.
    fn tracks(&self, doc: &Document, of: RowOf) -> Vec<(NodeId, Param)> {
        let nodes: &[NodeId] = match &of {
            RowOf::All => &self.nodes,
            RowOf::Object(id) => std::slice::from_ref(id),
            RowOf::Track(id, param) => return vec![(*id, *param)],
        };
        nodes
            .iter()
            .filter_map(|&id| Some((id, doc.scene.get(id)?)))
            .flat_map(|(id, node)| node.data.tracks.iter().map(move |t| (id, t.param)))
            .collect()
    }

    /// The keys of `of` at the frames `at` accepts.
    fn keys(&self, doc: &Document, of: RowOf, at: impl Fn(f64) -> bool) -> Vec<CurveKey> {
        let mut keys = Vec::new();
        for (node, param) in self.tracks(doc, of) {
            if let Some(curve) = curve_of(doc, node, param) {
                let frames = curve.keys().iter().map(|k| k.frame).filter(|&f| at(f));
                keys.extend(frames.map(|frame| CurveKey { node, param, frame }));
            }
        }
        keys
    }
}

/// How many of a mark's keys are selected.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Picked {
    None,
    Some,
    All,
}

/// What a drag of the selected keys holds.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Hold {
    /// A key, or the selection range: moves.
    Keys,
    /// The selection range's first or last frame: scales.
    First,
    Last,
}

#[derive(Clone, Debug)]
enum Drag {
    Keys {
        hold: Hold,
        /// The objects' data and the selected keys before, and the keys' span.
        before: Vec<(NodeId, NodeData)>,
        keys: KeySet,
        span: (f64, f64),
        /// The frame under the pointer at the press.
        from: f64,
        /// What the document shows now.
        applied: Option<Retime>,
    },
    /// Selecting in a box: corners as (frame, height below the first row's
    /// top), so it stays put while the rows scroll.
    Box {
        from: (f64, f32),
        to: (f64, f32),
        mode: SelectMode,
    },
}

/// Where things are this frame.
#[derive(Clone, Copy, Debug)]
struct Places {
    scale: FrameScale,
    /// The keys in view, right of the list.
    keys: Rect,
    /// The top of the first row (above `keys` when scrolled).
    top: f32,
}

impl Places {
    fn row_at(&self, y: f32) -> Option<usize> {
        let row = ((y - self.top) / ROW).floor();
        #[expect(
            clippy::cast_possible_truncation,
            clippy::cast_sign_loss,
            reason = "checked not negative"
        )]
        let index = row as usize;
        (row >= 0.0).then_some(index)
    }

    fn center(&self, row: usize) -> f32 {
        self.top + (row as f32 + 0.5) * ROW
    }
}

#[derive(Debug, Default)]
pub struct DopeSheetPanel {
    rows: Rows,
    folded: HashSet<NodeId>,
    drag: Option<Drag>,
    sound: SoundStrip,
    /// The rows' scroll offset, to pan them with the middle button.
    scroll: f32,
    /// Where things were last frame (tests point at keys with it).
    #[cfg(test)]
    places: Option<Places>,
    #[cfg(test)]
    band: Option<Rect>,
}

impl DopeSheetPanel {
    pub fn show(&mut self, ui: &mut Ui, doc: &mut Document, editor: &mut EditorState) {
        ui.spacing_mut().item_spacing.y = 0.0;
        self.follow_document(doc, editor);
        let hovered = ui.rect_contains_pointer(ui.max_rect());
        if ui.input(|i| i.pointer.any_pressed()) {
            editor.dope.focused = hovered;
        }

        let header = header_row(ui);
        self.header(ui, header, editor);
        let body = ui.available_rect_before_wrap();
        ui.allocate_rect(body, Sense::hover());
        let list = LIST_WIDTH.min(body.width() * 0.4);
        let time = Rect::from_min_max(pos2(body.left() + list, body.top()), body.max);
        if time.width() < 60.0 || time.height() < RULER_HEIGHT + BAND_HEIGHT + 4.0 {
            return;
        }
        self.keyboard(ui, hovered, doc, editor);

        let ruler = Rect::from_min_size(time.min, vec2(time.width() - SCROLL_BAR, RULER_HEIGHT));
        // The document's sound under the frame numbers, where there is room.
        let sound = (doc.sound.is_some() && time.height() > RULER_HEIGHT + sound_strip::HEIGHT + 60.0)
            .then(|| Rect::from_min_size(ruler.left_bottom(), vec2(ruler.width(), sound_strip::HEIGHT)));
        let above = sound.unwrap_or(ruler);
        let band = Rect::from_min_size(above.left_bottom(), vec2(ruler.width(), BAND_HEIGHT));
        let scale = FrameScale::new(
            ruler.left() + SIDE_MARGIN,
            ruler.right() - SIDE_MARGIN,
            editor.time_view.range(&doc.time),
        );
        ui.painter_at(body).rect_filled(body, CornerRadius::ZERO, p().bg_panel);
        time_ruler(ui, ruler, scale, doc, editor);
        if let Some(rect) = sound {
            let frame = f64::from(doc.time.frame());
            let line = scale.shows(frame).then(|| scale.x(frame));
            self.sound
                .show(ui, rect, "grid4d.dope.sound", (scale, line), doc, editor);
        }
        self.band(ui, band, scale, doc, editor);
        let below = Rect::from_min_max(pos2(body.left(), band.bottom()), body.max);
        self.rows_area(ui, below, list, scale, doc, editor);
    }

    /// Lists the rows again after a change, and drops selected keys that are no
    /// longer there (undo, a deleted object, one that is not listed any more).
    fn follow_document(&mut self, doc: &Document, editor: &mut EditorState) {
        if self.rows.update(doc, editor, &self.folded) && self.drag.is_none() && !editor.dope.keys.is_empty() {
            let listed: HashSet<NodeId> = self.rows.nodes.iter().copied().collect();
            editor
                .dope
                .keys
                .retain(|k| listed.contains(&k.node) && key_exists(doc, k));
        }
    }

    /// What to list, and what is selected or how far it was dragged.
    fn header(&self, ui: &mut Ui, header: Rect, editor: &mut EditorState) {
        let inner = header.shrink2(vec2(6.0, 0.0));
        ui.scope_builder(
            UiBuilder::new()
                .max_rect(inner)
                .layout(egui::Layout::left_to_right(egui::Align::Center)),
            |ui| {
                ui.checkbox(&mut editor.dope.only_selected, tr("Selected Objects Only"))
                    .on_hover_text(tr("List only the objects selected in the Object Manager"));
            },
        );
        let keys = &editor.dope.keys;
        let mut text = match keys.span() {
            None => tr("No key selected").to_owned(),
            Some((first, last)) => {
                let (first, last) = (whole_frame(first).unwrap_or(0), whole_frame(last).unwrap_or(0));
                trf("{0} keys selected · frames {1} to {2}", &[&keys.len(), &first, &last])
            }
        };
        if let Some(Drag::Keys { applied: Some(how), .. }) = &self.drag {
            let change = match *how {
                Retime::Move { by, copy } => {
                    let by = format!("{by:+} F");
                    if copy { trf("Copy {0}", &[&by]) } else { by }
                }
                Retime::Scale { factor, .. } => format!("{:.0} %", factor * 100.0),
            };
            text = format!("{change} · {text}");
        }
        ui.scope_builder(
            UiBuilder::new()
                .max_rect(inner)
                .layout(egui::Layout::right_to_left(egui::Align::Center)),
            |ui| {
                ui.label(RichText::new(text).color(p().text_dim).size(11.5));
            },
        );
    }

    /// Ctrl+C and Ctrl+V, and what `shortcuts::handle` asked for.
    fn keyboard(&mut self, ui: &Ui, hovered: bool, doc: &Document, editor: &mut EditorState) {
        if let Some(all) = editor.dope.select_all.take() {
            editor.dope.keys = if all {
                self.rows.keys(doc, RowOf::All, |_| true).into_iter().collect()
            } else {
                KeySet::default()
            };
        }
        if let Some(request) = editor.dope.frame.take() {
            self.frame(doc, editor, request);
        }
        if !(hovered || editor.dope.focused) || self.drag.is_some() || ui.ctx().egui_wants_keyboard_input() {
            return;
        }
        let (copy, paste) = ui.input(|i| {
            (
                i.events.iter().any(|e| matches!(e, Event::Copy)),
                i.events.iter().any(|e| matches!(e, Event::Paste(_))),
            )
        });
        if copy {
            copy_keys(ui, doc, editor);
        }
        if paste && !editor.dope.clipboard.is_empty() {
            editor.commands.push(EditorCommand::EditDopeKeys {
                op: DopeOp::Paste { onto_selected: false },
            });
        }
    }

    /// Shows all keys and the whole range, or the selected keys.
    fn frame(&self, doc: &Document, editor: &mut EditorState, request: FrameCurves) {
        match request {
            FrameCurves::All => {
                editor.time_view.reset();
                let (start, end) = editor.time_view.range(&doc.time);
                // The All Objects row's.
                let frames = self
                    .rows
                    .rows
                    .first()
                    .map(|r| self.rows.frames_of(r))
                    .unwrap_or_default();
                if let (Some(&(first, _)), Some(&(last, _))) = (frames.first(), frames.last())
                    && (first < start || last > end)
                {
                    editor.time_view.show(first.min(start), last.max(end));
                }
            }
            FrameCurves::Selected => {
                if let Some((first, last)) = editor.dope.keys.span() {
                    let margin = (last - first) * 0.06;
                    editor.time_view.show(first - margin, last + margin);
                }
            }
        }
    }

    /// The selection range: drag it to move the selected keys, its ends to
    /// scale them.
    fn band(&mut self, ui: &Ui, rect: Rect, scale: FrameScale, doc: &mut Document, editor: &mut EditorState) {
        #[cfg(test)]
        {
            self.band = Some(rect);
        }
        let response = ui.interact(rect, egui::Id::unique("grid4d.dope.range"), Sense::drag());
        let painter = ui.painter_at(rect);
        painter.rect_filled(rect, CornerRadius::ZERO, p().bg_header);
        if response.drag_started_by(PointerButton::Primary)
            && let Some(press) = ui.input(|i| i.pointer.press_origin())
            && let Some(span) = editor.dope.keys.span()
            && let Some(hold) = RangeBar::new(rect, scale, span).hold_at(press)
        {
            self.begin(hold, press, scale, doc, editor);
        }
        if response.is_pointer_button_down_on() || response.drag_stopped() {
            self.follow_drag(ui, &response, scale, doc, editor);
        }
        let Some(span) = editor.dope.keys.span() else { return };
        let bar = RangeBar::new(rect, scale, span);
        painter.rect_filled(bar.bar, CornerRadius::same(2), p().highlight.gamma_multiply(0.45));
        if let Some((first, last)) = bar.grips {
            for grip in [first, last] {
                painter.rect_filled(grip, CornerRadius::same(2), p().highlight);
            }
        }
        if let Some(at) = response.hover_pos() {
            match bar.hold_at(at) {
                Some(Hold::Keys) => {
                    ui.set_cursor_icon(CursorIcon::Grab);
                    editor.status_hint = Some("Drag to move the selected keys · Ctrl copies them");
                }
                Some(Hold::First | Hold::Last) => {
                    ui.set_cursor_icon(CursorIcon::ResizeHorizontal);
                    editor.status_hint = Some(key(
                        "Drag to scale the selected keys about the other end · Shift: about the time slider",
                    ));
                }
                None => {}
            }
        }
    }

    fn rows_area(
        &mut self,
        ui: &mut Ui,
        below: Rect,
        list: f32,
        scale: FrameScale,
        doc: &mut Document,
        editor: &mut EditorState,
    ) {
        let total = self.rows.rows.len() as f32 * ROW;
        let mut area = ScrollArea::vertical()
            .id_salt("grid4d.dope.rows")
            .auto_shrink([false; 2]);
        // A middle drag pans the rows (the offset is the area's own otherwise).
        let panned = ui.input(|i| {
            let from = i.pointer.press_origin()?;
            (i.pointer.middle_down() && below.contains(from)).then(|| i.pointer.delta().y)
        });
        if let Some(by) = panned {
            let most = (total - below.height()).max(0.0);
            area = area.vertical_scroll_offset((self.scroll - by).clamp(0.0, most));
        }
        let output = ui.scope_builder(UiBuilder::new().max_rect(below), |ui| {
            area.show_viewport(ui, |ui, view| {
                ui.set_height(total.max(view.height()));
                let top = ui.min_rect().top();
                let shown = Rect::from_min_size(pos2(below.left(), top + view.top()), below.size());
                let places = Places {
                    scale,
                    keys: Rect::from_min_max(
                        pos2(below.left() + list, shown.top()),
                        pos2(below.right() - SCROLL_BAR, shown.bottom()),
                    ),
                    top,
                };
                #[cfg(test)]
                {
                    self.places = Some(places);
                }
                self.keys_area(ui, places, doc, editor);
                let names = Rect::from_min_max(shown.min, pos2(places.keys.left() - 1.0, shown.bottom()));
                self.names(ui, names, places, doc, editor);
            })
        });
        self.scroll = output.inner.state.clamped_offset().y;
    }

    /// Which rows are in view.
    fn visible(&self, places: Places) -> Range<usize> {
        let count = self.rows.rows.len();
        let first = places.row_at(places.keys.top()).unwrap_or(0);
        let last = places.row_at(places.keys.bottom()).map_or(0, |r| r + 1);
        first.min(count)..last.min(count)
    }

    /// The objects and tracks: fold arrows, names; a click selects their keys.
    fn names(&mut self, ui: &Ui, rect: Rect, places: Places, doc: &Document, editor: &mut EditorState) {
        let painter = ui.painter_at(rect);
        painter.rect_filled(rect, CornerRadius::ZERO, p().bg_panel);
        let mode = SelectMode::from_modifiers(ui.input(|i| i.modifiers));
        let mut picked = None;
        for index in self.visible(places) {
            let Some(row) = self.rows.rows.get(index) else { continue };
            let of = row.of;
            let y = places.center(index);
            let area = Rect::from_x_y_ranges(rect.x_range(), y - ROW * 0.5..=y + ROW * 0.5);
            let hit = area.intersect(rect);
            if !hit.is_positive() {
                continue;
            }
            let response = ui.interact(hit, egui::Id::unique("grid4d.dope.row").with(of), Sense::click());
            let track;
            let (name, indent, strong) = match of {
                RowOf::All => (tr("All Objects"), 20.0, true),
                RowOf::Object(id) => (doc.scene.get(id).map_or("", |n| n.data.name.as_str()), 20.0, true),
                RowOf::Track(id, param) => {
                    let data = doc.scene.get(id).map(|n| &n.data);
                    track = data.map(|data| crate::keys::track_name(&doc.scene, data, param));
                    (track.as_deref().unwrap_or(""), 46.0, false)
                }
            };
            response.widget_info(|| {
                let mut info = egui::WidgetInfo::new(egui::accesskit::Role::ListItem);
                info.label = Some(name.to_owned());
                info
            });
            let fill = match of {
                RowOf::Object(id) if editor.selection.contains(id) => p().accent_bg,
                _ if response.hovered() => p().bg_hover,
                RowOf::All | RowOf::Object(_) => p().bg_header,
                RowOf::Track(..) => p().bg_panel,
            };
            painter.rect_filled(area, CornerRadius::ZERO, fill);
            match of {
                RowOf::All => {}
                RowOf::Object(id) => {
                    let arrow = Rect::from_center_size(pos2(rect.left() + 10.0, y), vec2(12.0, 12.0));
                    let fold = ui
                        .interact(
                            arrow.expand(2.0).intersect(rect),
                            egui::Id::unique("grid4d.dope.fold").with(id),
                            Sense::click(),
                        )
                        .on_hover_text(tr("Show or hide the object's tracks"));
                    let icon = if self.folded.contains(&id) {
                        Icon::FoldRight
                    } else {
                        Icon::FoldDown
                    };
                    let tint = if fold.hovered() { p().text_strong } else { p().text_dim };
                    icons::paint(&painter, arrow, icon, tint);
                    if fold.clicked() && !self.folded.remove(&id) {
                        self.folded.insert(id);
                    }
                }
                RowOf::Track(_, param) => {
                    let swatch = Rect::from_center_size(pos2(rect.left() + 34.0, y), vec2(10.0, 3.0));
                    painter.rect_filled(swatch, CornerRadius::ZERO, param_color(param));
                }
            }
            painter.text(
                pos2(rect.left() + indent, y),
                Align2::LEFT_CENTER,
                name,
                FontId::proportional(12.0),
                if strong { p().text_strong } else { p().text },
            );
            if response.clicked() {
                picked = Some(of);
            }
            if response.hovered() {
                editor.status_hint = Some(key(
                    "Click a name to select all its keys · Shift adds · Ctrl toggles · Delete removes the keys",
                ));
            }
        }
        if let Some(of) = picked {
            pick(&mut editor.dope.keys, &self.rows.keys(doc, of, |_| true), mode);
            if let RowOf::Object(id) = of {
                editor.commands.push(EditorCommand::Select { id, mode });
            }
        }
    }

    fn keys_area(&mut self, ui: &Ui, places: Places, doc: &mut Document, editor: &mut EditorState) {
        let response = ui.interact(
            places.keys,
            egui::Id::unique("grid4d.dope.keys"),
            Sense::click_and_drag(),
        );
        self.interact(ui, &response, places, doc, editor);
        self.paint(ui, places, doc, editor);
        editor.time_view.navigate(ui, &response, places.scale, &doc.time, false);
        self.context_menu(&response, doc, editor);
        if response.hovered() {
            editor.status_hint = Some(
                "Dope Sheet: click or drag to select keys · drag a key to move, Ctrl copies · Ctrl+click adds a key · Ctrl+wheel zooms · middle drag pans · H / S frame",
            );
        }
    }

    /// The row and the frame of the key mark under `at`.
    fn hit(&self, places: Places, at: Pos2) -> Option<(RowOf, f64)> {
        let row = self.rows.rows.get(places.row_at(at.y)?)?;
        self.rows
            .frames_of(row)
            .iter()
            .map(|&(f, _)| (f, (places.scale.x(f) - at.x).abs()))
            .filter(|&(_, d)| d <= PICK)
            .min_by(|a, b| a.1.total_cmp(&b.1))
            .map(|(f, _)| (row.of, f))
    }

    fn interact(&mut self, ui: &Ui, response: &Response, places: Places, doc: &mut Document, editor: &mut EditorState) {
        let modifiers = ui.input(|i| i.modifiers);
        let mode = SelectMode::from_modifiers(modifiers);
        if response.drag_started_by(PointerButton::Primary)
            && let Some(press) = ui.input(|i| i.pointer.press_origin())
        {
            if let Some((of, frame)) = self.hit(places, press) {
                let keys = self.rows.keys(doc, of, |f| f == frame);
                // Dragging a selected key takes the whole selection with it.
                if picked(&editor.dope.keys, &keys) != Picked::All {
                    let mode = if mode == SelectMode::Replace {
                        mode
                    } else {
                        SelectMode::Add
                    };
                    pick(&mut editor.dope.keys, &keys, mode);
                }
                self.begin(Hold::Keys, press, places.scale, doc, editor);
            } else {
                let from = (places.scale.frame_at(press.x), press.y - places.top);
                self.drag = Some(Drag::Box { from, to: from, mode });
            }
        }
        if let (Some(Drag::Box { to, .. }), Some(pointer)) = (&mut self.drag, response.interact_pointer_pos()) {
            *to = (places.scale.frame_at(pointer.x), pointer.y - places.top);
        }
        if response.is_pointer_button_down_on() || response.drag_stopped() {
            self.follow_drag(ui, response, places.scale, doc, editor);
        }
        if response.drag_stopped()
            && let Some(Drag::Box { from, to, mode }) = self.drag.take()
        {
            self.pick_box(places, from, to, mode, doc, editor);
        }
        let Some(at) = response.interact_pointer_pos() else {
            return;
        };
        if response.clicked() {
            match self.hit(places, at) {
                Some((of, frame)) => {
                    let keys = self.rows.keys(doc, of, |f| f == frame);
                    pick(&mut editor.dope.keys, &keys, mode);
                }
                None if modifiers.command => {
                    // A new key on the curve (on all the row's curves).
                    if let Some(row) = places.row_at(at.y).and_then(|r| self.rows.rows.get(r)) {
                        editor.commands.push(EditorCommand::EditDopeKeys {
                            op: DopeOp::Add {
                                tracks: self.rows.tracks(doc, row.of),
                                frame: f64::from(places.scale.frame(at.x)),
                            },
                        });
                    }
                }
                None if !modifiers.shift => editor.dope.keys.clear(),
                None => {}
            }
        }
        // A right-click on an unselected key selects it for the menu.
        if response.secondary_clicked()
            && let Some((of, frame)) = self.hit(places, at)
        {
            let keys = self.rows.keys(doc, of, |f| f == frame);
            if picked(&editor.dope.keys, &keys) != Picked::All {
                pick(&mut editor.dope.keys, &keys, SelectMode::Replace);
            }
        }
    }

    /// Selects the keys in a box.
    fn pick_box(
        &self,
        places: Places,
        from: (f64, f32),
        to: (f64, f32),
        mode: SelectMode,
        doc: &Document,
        editor: &mut EditorState,
    ) {
        // A mark counts when the box reaches it, not only its centre.
        let reach = f64::from(MARK * 0.5 / places.scale.px_per_frame);
        let (first, last) = (from.0.min(to.0) - reach, from.0.max(to.0) + reach);
        let (top, bottom) = (from.1.min(to.1) - MARK * 0.5, from.1.max(to.1) + MARK * 0.5);
        let mut found = KeySet::default();
        for (index, row) in self.rows.rows.iter().enumerate() {
            let y = (index as f32 + 0.5) * ROW;
            if y >= top && y <= bottom {
                for key in self.rows.keys(doc, row.of, |f| f >= first && f <= last) {
                    found.insert(key);
                }
            }
        }
        let selected = &mut editor.dope.keys;
        if mode == SelectMode::Replace {
            selected.clear();
        }
        for key in found.iter() {
            if mode == SelectMode::Toggle && selected.contains(key.node, key.param, key.frame) {
                selected.remove(key);
            } else {
                selected.insert(key);
            }
        }
    }

    /// Starts dragging the selected keys.
    fn begin(&mut self, hold: Hold, press: Pos2, scale: FrameScale, doc: &Document, editor: &EditorState) {
        let keys = editor.dope.keys.clone();
        let Some(span) = keys.span() else { return };
        let before = keys
            .nodes()
            .into_iter()
            .filter_map(|id| Some((id, doc.scene.get(id)?.data.clone())))
            .collect();
        self.drag = Some(Drag::Keys {
            hold,
            before,
            keys,
            span,
            from: scale.frame_at(press.x),
            applied: None,
        });
    }

    /// Retimes the dragged keys for where the pointer is now; Esc puts them
    /// back, letting go records the step.
    fn follow_drag(
        &mut self,
        ui: &Ui,
        response: &Response,
        scale: FrameScale,
        doc: &mut Document,
        editor: &mut EditorState,
    ) {
        let Some(Drag::Keys {
            hold,
            before,
            keys,
            span,
            from,
            applied,
        }) = &mut self.drag
        else {
            return;
        };
        let (modifiers, cancelled) = ui.input(|i| (i.modifiers, i.key_pressed(egui::Key::Escape)));
        if cancelled {
            write_tracks(doc, before, keys, None);
            editor.dope.keys = std::mem::take(keys);
            self.drag = None;
            return;
        }
        if let Some(pointer) = response.interact_pointer_pos() {
            // `+ 0.0`: never the negative zero.
            let by = (scale.frame_at(pointer.x) - *from).round() + 0.0;
            let how = match hold {
                Hold::Keys => Retime::Move {
                    by,
                    copy: modifiers.command,
                },
                Hold::First | Hold::Last => {
                    let (end, other) = if *hold == Hold::First { *span } else { (span.1, span.0) };
                    let pivot = if modifiers.shift {
                        f64::from(doc.time.frame())
                    } else {
                        other
                    };
                    Retime::Scale {
                        pivot,
                        factor: scale_factor(end, pivot, by),
                    }
                }
            };
            if *applied != Some(how) {
                *applied = Some(how);
                write_tracks(doc, before, keys, Some(how));
                editor.dope.keys = how.moved(keys);
            }
        }
        if response.drag_stopped()
            && let Some(Drag::Keys { before, applied, .. }) = self.drag.take()
            && let Some(how) = applied
        {
            editor.commands.push(EditorCommand::CommitLiveAll {
                inverses: before
                    .into_iter()
                    .map(|(id, data)| SceneEdit::SetData { id, data })
                    .collect(),
                label: how.label(),
            });
        }
    }

    fn context_menu(&mut self, response: &Response, doc: &Document, editor: &mut EditorState) {
        response.context_menu(|ui| {
            let any = !editor.dope.keys.is_empty();
            let mut op = None;
            let copy = egui::Button::new(tr("Copy")).shortcut_text("Ctrl+C");
            if ui.add_enabled(any, copy).clicked() {
                copy_keys(ui, doc, editor);
                ui.close();
            }
            let paste = egui::Button::new(tr("Paste")).shortcut_text("Ctrl+V");
            if ui
                .add_enabled(!editor.dope.clipboard.is_empty(), paste)
                .on_hover_text(tr(
                    "On the objects they were copied from, the first key at the time slider",
                ))
                .clicked()
            {
                op = Some(DopeOp::Paste { onto_selected: false });
            }
            let one = editor.dope.clipboard.single_source().is_some() && !editor.selection.is_empty();
            if ui
                .add_enabled(one, egui::Button::new(tr("Paste to Selected Objects")))
                .on_disabled_hover_text(tr(
                    "Copy keys of one object, then select the objects to get them in the Object Manager",
                ))
                .clicked()
            {
                op = Some(DopeOp::Paste { onto_selected: true });
            }
            ui.separator();
            ui.add_enabled_ui(any, |ui| {
                ui.menu_button(tr("Scale about the Time Slider"), |ui| {
                    for (label, factor) in [
                        (key("Half (50 %)"), 0.5),
                        (key("Double (200 %)"), 2.0),
                        (key("Reverse"), -1.0),
                    ] {
                        if ui.button(tr(label)).clicked() {
                            op = Some(DopeOp::Scale { factor });
                        }
                    }
                });
                if let Some(picked) = key_menus(ui) {
                    op = Some(DopeOp::Curve(picked));
                }
            });
            if let Some(op) = op {
                editor.commands.push(EditorCommand::EditDopeKeys { op });
                ui.close();
            }
            ui.separator();
            if ui.button(tr("Expand All")).clicked() {
                self.folded.clear();
                ui.close();
            }
            if ui.button(tr("Collapse All")).clicked() {
                self.folded.extend(self.rows.nodes.iter().copied());
                ui.close();
            }
            ui.separator();
            if ui.add(egui::Button::new(tr("Frame All")).shortcut_text("H")).clicked() {
                self.frame(doc, editor, FrameCurves::All);
                ui.close();
            }
            let selected = egui::Button::new(tr("Frame Selected")).shortcut_text("S");
            if ui.add_enabled(any, selected).clicked() {
                self.frame(doc, editor, FrameCurves::Selected);
                ui.close();
            }
        });
    }

    fn paint(&self, ui: &Ui, places: Places, doc: &Document, editor: &EditorState) {
        let Places { scale, keys: area, .. } = places;
        let painter = ui.painter_at(area);
        painter.rect_filled(area, CornerRadius::ZERO, p().bg_well);
        for index in self.visible(places) {
            let y = places.center(index);
            let row = Rect::from_x_y_ranges(area.x_range(), y - ROW * 0.5..=y + ROW * 0.5);
            if !matches!(self.rows.rows[index].of, RowOf::Track(..)) {
                painter.rect_filled(row, CornerRadius::ZERO, p().bg_header);
            }
            painter.hline(area.x_range(), row.bottom(), Stroke::new(1.0, p().bg_panel));
        }
        // Outside the document's range.
        let shade = p().border.gamma_multiply(0.35);
        let start = scale.x(f64::from(doc.time.start())) - MARK;
        let end = scale.x(f64::from(doc.time.end())) + MARK;
        for (left, right) in [(area.left(), start), (end, area.right())] {
            if right > left {
                let outside = Rect::from_x_y_ranges(left..=right, area.y_range());
                painter.rect_filled(outside, CornerRadius::ZERO, shade);
            }
        }
        let frame = f64::from(doc.time.frame());
        if scale.shows(frame) {
            painter.vline(scale.x(frame), area.y_range(), Stroke::new(1.5, p().accent));
        }
        for index in self.visible(places) {
            self.paint_keys(&painter, places, index, doc, editor);
        }
        if let Some(Drag::Box { from, to, .. }) = &self.drag {
            let corner = |c: &(f64, f32)| pos2(scale.x(c.0), places.top + c.1);
            let area = Rect::from_two_pos(corner(from), corner(to));
            painter.rect_filled(area, CornerRadius::ZERO, p().accent.gamma_multiply(0.2));
            painter.rect_stroke(
                area,
                CornerRadius::ZERO,
                Stroke::new(1.0, p().accent),
                StrokeKind::Inside,
            );
        }
        if self.rows.nodes.is_empty() {
            let text = if editor.dope.only_selected {
                key("The selected objects are not animated: record keys with F9")
            } else {
                key("Nothing is animated yet: select an object and record keys with F9")
            };
            painter.text(
                area.center(),
                Align2::CENTER_CENTER,
                tr(text),
                FontId::proportional(13.0),
                p().text_dim,
            );
        }
    }

    /// The key marks of row `index`.
    fn paint_keys(&self, painter: &egui::Painter, places: Places, index: usize, doc: &Document, editor: &EditorState) {
        let Some(row) = self.rows.rows.get(index) else { return };
        let (scale, area, y) = (places.scale, places.keys, places.center(index));
        let selected = &editor.dope.keys;
        if let RowOf::Track(id, param) = row.of
            && let Some(curve) = curve_of(doc, id, param)
        {
            for (i, pair) in curve.keys().windows(2).enumerate() {
                let (x0, x1) = (scale.x(pair[0].frame), scale.x(pair[1].frame));
                if x1 >= area.left() && x0 <= area.right() && holds(curve, i) {
                    let bar = Rect::from_x_y_ranges(x0..=x1, y - 1.5..=y + 1.5);
                    painter.rect_filled(bar, CornerRadius::ZERO, p().key.gamma_multiply(0.4));
                }
            }
        }
        // The All Objects row counts the selected keys by frame; the others ask
        // each of their few tracks.
        let mut counts: HashMap<u64, u32> = HashMap::new();
        let tracks = if row.of == RowOf::All {
            for key in selected.iter() {
                *counts.entry(key.frame.to_bits()).or_default() += 1;
            }
            Vec::new()
        } else {
            self.rows.tracks(doc, row.of)
        };
        let hollow = !matches!(row.of, RowOf::Track(..));
        let frames = self.rows.frames_of(row);
        let first = frames.partition_point(|&(f, _)| scale.x(f) < area.left() - MARK);
        let mut last: Option<(f32, Picked)> = None;
        for &(frame, total) in &frames[first..] {
            let x = scale.x(frame);
            if x > area.right() + MARK {
                break;
            }
            let chosen = if row.of == RowOf::All {
                counts.get(&frame.to_bits()).copied().unwrap_or(0)
            } else {
                let on = tracks
                    .iter()
                    .filter(|&&(id, param)| selected.contains(id, param, frame));
                u32::try_from(on.count()).unwrap_or(u32::MAX)
            };
            let state = match chosen {
                0 => Picked::None,
                n if n >= total => Picked::All,
                _ => Picked::Some,
            };
            // Zoomed far out, marks on the same spot are drawn once.
            if last.is_some_and(|(lx, ls)| ls == state && x - lx < 1.0) {
                continue;
            }
            last = Some((x, state));
            paint_mark(painter, pos2(x, y), state, hollow);
        }
    }
}

/// The selection range's bar and the grips at its ends (none for one frame).
struct RangeBar {
    bar: Rect,
    grips: Option<(Rect, Rect)>,
}

impl RangeBar {
    fn new(rect: Rect, scale: FrameScale, (first, last): (f64, f64)) -> Self {
        let (x0, x1) = (scale.x(first), scale.x(last));
        let part = |left: f32, right: f32| Rect::from_x_y_ranges(left..=right, rect.top() + 2.0..=rect.bottom() - 2.0);
        if last > first {
            // The grips sit outside, so a short range can still be moved.
            Self {
                bar: part(x0, x1),
                grips: Some((part(x0 - GRIP - 1.0, x0 - 1.0), part(x1 + 1.0, x1 + GRIP + 1.0))),
            }
        } else {
            Self {
                bar: part(x0 - MARK, x0 + MARK),
                grips: None,
            }
        }
    }

    fn hold_at(&self, at: Pos2) -> Option<Hold> {
        match self.grips {
            Some((first, _)) if first.expand(1.0).contains(at) => Some(Hold::First),
            Some((_, last)) if last.expand(1.0).contains(at) => Some(Hold::Last),
            _ => self.bar.expand(1.0).contains(at).then_some(Hold::Keys),
        }
    }
}

/// The frame numbers; click or drag sets the current frame.
fn time_ruler(ui: &Ui, rect: Rect, scale: FrameScale, doc: &mut Document, editor: &mut EditorState) {
    let response = ui.interact(rect, egui::Id::unique("grid4d.dope.ruler"), Sense::click_and_drag());
    let painter = ui.painter_at(rect);
    painter.rect_filled(rect, CornerRadius::ZERO, p().bg_well);
    scale.paint_ruler(&painter, rect);
    if (response.clicked() || response.dragged_by(PointerButton::Primary))
        && let Some(pointer) = response.interact_pointer_pos()
    {
        doc.time.stop();
        doc.time.set_frame(scale.frame(pointer.x));
    }
    let frame = f64::from(doc.time.frame());
    if scale.shows(frame) {
        painter.vline(scale.x(frame), rect.y_range(), Stroke::new(1.5, p().accent));
    }
    editor.time_view.navigate(ui, &response, scale, &doc.time, true);
    if response.hovered() {
        editor.status_hint = Some("Click or drag to set the current frame · wheel zooms · H shows all keys");
    }
}

/// A key's diamond: filled with the highlight when selected, its right half when
/// some of its keys are; hollow for the rows that stand for others.
fn paint_mark(painter: &egui::Painter, at: Pos2, state: Picked, hollow: bool) {
    let (top, bottom) = (at - vec2(0.0, MARK), at + vec2(0.0, MARK));
    let (left, right) = (at - vec2(MARK, 0.0), at + vec2(MARK, 0.0));
    let (fill, edge) = match state {
        Picked::All => (p().highlight, p().border),
        Picked::None | Picked::Some if hollow => (p().bg_well, p().key),
        Picked::None | Picked::Some => (p().key, p().border),
    };
    painter.add(Shape::convex_polygon(
        vec![top, right, bottom, left],
        fill,
        Stroke::new(1.0, edge),
    ));
    if state == Picked::Some {
        painter.add(Shape::convex_polygon(
            vec![top, right, bottom],
            p().highlight,
            Stroke::NONE,
        ));
    }
}

/// `true` if the value stays the same from key `i` to the next.
fn holds(curve: &Curve, i: usize) -> bool {
    let (Some(a), Some(b)) = (curve.keys().get(i), curve.keys().get(i + 1)) else {
        return false;
    };
    match a.interpolation {
        Interpolation::Step => true,
        Interpolation::Linear => a.value == b.value,
        Interpolation::Spline => a.value == b.value && curve.handles(i).1.1 == 0.0 && curve.handles(i + 1).0.1 == 0.0,
    }
}

/// How many of `keys` are in `selected`.
fn picked(selected: &KeySet, keys: &[CurveKey]) -> Picked {
    let count = keys
        .iter()
        .filter(|k| selected.contains(k.node, k.param, k.frame))
        .count();
    match count {
        0 => Picked::None,
        n if n == keys.len() => Picked::All,
        _ => Picked::Some,
    }
}

/// Selects `keys` as a click with `mode` does; Ctrl on keys that are all
/// selected takes them out.
fn pick(selected: &mut KeySet, keys: &[CurveKey], mode: SelectMode) {
    let remove = match mode {
        SelectMode::Replace => {
            selected.clear();
            false
        }
        SelectMode::Add => false,
        SelectMode::Toggle => picked(selected, keys) == Picked::All,
        SelectMode::Remove => true,
    };
    for &key in keys {
        if remove {
            selected.remove(key);
        } else {
            selected.insert(key);
        }
    }
}

/// How much moving `end` by `by` frames scales times about `pivot`. It never
/// reaches the pivot: a drag does not turn the keys round or crush them.
fn scale_factor(end: f64, pivot: f64, by: f64) -> f64 {
    let length = (end - pivot).abs();
    if length < 1.0 {
        return 1.0;
    }
    let to = length + by * (end - pivot).signum();
    to.max(1.0) / length
}

/// Writes the tracks of `before` with `keys` retimed (`None`: as they were).
fn write_tracks(doc: &mut Document, before: &[(NodeId, NodeData)], keys: &KeySet, how: Option<Retime>) {
    for (id, data) in before {
        let mut tracks = data.tracks.clone();
        if let Some(how) = how {
            how.apply(*id, &mut tracks, keys);
        }
        if doc.scene.get(*id).is_some_and(|n| n.data.tracks != tracks)
            && let Some(node) = doc.scene.get_mut(*id)
        {
            node.data.tracks = tracks;
        }
    }
}

/// Copies the selected keys. The system's clipboard gets a line about them, so
/// that Ctrl+V has something to paste (egui reports no paste without text).
fn copy_keys(ui: &Ui, doc: &Document, editor: &mut EditorState) {
    if editor.dope.keys.is_empty() {
        return;
    }
    editor.dope.clipboard = KeyClipboard::copy(doc, &editor.dope.keys);
    ui.copy_text(trf("{0} Grid4D keys", &[&editor.dope.clipboard.len()]));
}

#[cfg(test)]
mod tests {
    use egui::{Modifiers, MouseWheelSource, MouseWheelUnit, RawInput, TouchPhase, Vec2};
    use grid4d_scene::{Axis, Key, Node, ObjectKind};

    use super::*;

    const PX: Param = Param::Position(Axis::X);
    const SY: Param = Param::Scale(Axis::Y);

    struct Harness {
        ctx: egui::Context,
        time: f64,
        doc: Document,
        editor: EditorState,
        panel: DopeSheetPanel,
        a: NodeId,
        b: NodeId,
    }

    impl Harness {
        /// Two animated objects and a still one, none selected: rows All,
        /// a, a's Position . X (0, 10, 30), b, b's Scale . Y (10, 20).
        fn new() -> Self {
            let mut doc = Document::default();
            doc.time.set_range(0, 40);
            let mut a = Node::new("a", ObjectKind::Null);
            for (frame, value) in [(0.0, 0.0), (10.0, 5.0), (30.0, 5.0)] {
                a.data.insert_key(PX, Key::new(frame, value));
            }
            let mut b = Node::new("b", ObjectKind::Null);
            for (frame, value) in [(10.0, 1.0), (20.0, 2.0)] {
                b.data.insert_key(SY, Key::new(frame, value));
            }
            let a = doc.scene.insert(a);
            doc.scene.insert(Node::new("still", ObjectKind::Null));
            let b = doc.scene.insert(b);
            let mut h = Self {
                ctx: egui::Context::default(),
                time: 0.0,
                doc,
                editor: EditorState::default(),
                panel: DopeSheetPanel::default(),
                a,
                b,
            };
            h.frame(vec![]);
            h.frame(vec![]);
            h
        }

        fn frame(&mut self, events: Vec<Event>) {
            self.time += 1.0 / 60.0;
            let input = RawInput {
                screen_rect: Some(Rect::from_min_size(Pos2::ZERO, vec2(1000.0, 300.0))),
                time: Some(self.time),
                events,
                ..RawInput::default()
            };
            let (doc, editor, panel) = (&mut self.doc, &mut self.editor, &mut self.panel);
            self.ctx
                .run_ui(input, |ui| panel.show(ui, doc, editor))
                .drop_without_applying_deltas();
            crate::commands::apply_pending(doc, editor, &mut crate::ViewportPanel::new(None));
        }

        /// Where `frame` is on row `row`.
        fn at(&self, row: usize, frame: f64) -> Pos2 {
            let places = self.panel.places.unwrap();
            pos2(places.scale.x(frame), places.center(row))
        }

        fn frames(&self, node: NodeId, param: Param) -> Vec<f64> {
            curve_of(&self.doc, node, param).map_or(Vec::new(), |c| c.keys().iter().map(|k| k.frame).collect())
        }

        /// The keys of `a` and of `b`.
        fn both(&self) -> (Vec<f64>, Vec<f64>) {
            (self.frames(self.a, PX), self.frames(self.b, SY))
        }

        fn button(pos: Pos2, pressed: bool, modifiers: Modifiers) -> Event {
            Event::PointerButton {
                pos,
                button: PointerButton::Primary,
                pressed,
                modifiers,
            }
        }

        fn click(&mut self, pos: Pos2, modifiers: Modifiers) {
            self.frame(vec![Event::ModifiersChanged(modifiers), Event::PointerMoved(pos)]);
            self.frame(vec![Self::button(pos, true, modifiers)]);
            self.frame(vec![Self::button(pos, false, modifiers)]);
            self.frame(vec![Event::ModifiersChanged(Modifiers::NONE)]);
            // Not a double click with the next one.
            self.time += 1.0;
        }

        /// Presses at `from` and moves to `to`, without letting go.
        fn hold(&mut self, from: Pos2, to: Pos2, modifiers: Modifiers) {
            self.frame(vec![Event::ModifiersChanged(modifiers), Event::PointerMoved(from)]);
            self.frame(vec![Self::button(from, true, modifiers)]);
            for i in 1..=8 {
                let t = i as f32 / 8.0;
                self.frame(vec![Event::PointerMoved(from + (to - from) * t)]);
            }
        }

        fn drag(&mut self, from: Pos2, to: Pos2, modifiers: Modifiers) {
            self.hold(from, to, modifiers);
            self.frame(vec![Self::button(to, false, modifiers)]);
            self.frame(vec![Event::ModifiersChanged(Modifiers::NONE)]);
        }

        fn undo(&mut self) {
            self.editor.commands.push(EditorCommand::Undo);
            self.frame(vec![]);
        }

        fn run(&mut self, op: DopeOp) {
            self.editor.commands.push(EditorCommand::EditDopeKeys { op });
            self.frame(vec![]);
        }
    }

    #[test]
    fn every_animated_object_is_listed_whatever_is_selected() {
        let mut h = Harness::new();
        let rows = |h: &Harness| h.panel.rows.rows.iter().map(|r| r.of).collect::<Vec<_>>();
        let all = [
            RowOf::All,
            RowOf::Object(h.a),
            RowOf::Track(h.a, PX),
            RowOf::Object(h.b),
            RowOf::Track(h.b, SY),
        ];
        assert_eq!(rows(&h), all);
        let marks = h.panel.rows.frames_of(&h.panel.rows.rows[0]);
        assert_eq!(
            marks,
            [(0.0, 1), (10.0, 2), (20.0, 1), (30.0, 1)],
            "keys counted by frame"
        );

        h.editor.dope.select_all = Some(true);
        h.frame(vec![]);
        assert_eq!(h.editor.dope.keys.len(), 5);
        h.editor.selection.set_single(h.b);
        h.editor.dope.only_selected = true;
        h.frame(vec![]);
        assert_eq!(rows(&h), [RowOf::All, RowOf::Object(h.b), RowOf::Track(h.b, SY)]);
        assert_eq!(
            h.editor.dope.keys.nodes(),
            [h.b],
            "keys no longer listed are not selected"
        );

        // The arrow folds the tracks away; the object's marks stay.
        let arrow = pos2(10.0, h.at(1, 0.0).y);
        h.click(arrow, Modifiers::NONE);
        h.frame(vec![]);
        assert_eq!(rows(&h), [RowOf::All, RowOf::Object(h.b)]);
    }

    #[test]
    fn marks_stand_for_the_keys_below_them() {
        let mut h = Harness::new();
        h.click(h.at(0, 10.0), Modifiers::NONE);
        assert_eq!(h.editor.dope.keys.len(), 2, "both objects' keys at frame 10");
        assert!(h.editor.dope.focused, "Delete removes keys now");
        h.click(h.at(4, 10.0), Modifiers::COMMAND);
        let at_ten = h.panel.rows.keys(&h.doc, RowOf::All, |f| f == 10.0);
        assert_eq!(picked(&h.editor.dope.keys, &at_ten), Picked::Some);
        h.click(h.at(0, 10.0), Modifiers::COMMAND);
        assert_eq!(
            picked(&h.editor.dope.keys, &at_ten),
            Picked::All,
            "Ctrl fills it up first"
        );
        h.click(h.at(3, 20.0), Modifiers::SHIFT);
        assert_eq!(h.editor.dope.keys.len(), 3);
        h.click(h.at(2, 25.0), Modifiers::NONE);
        assert!(h.editor.dope.keys.is_empty(), "a click on empty space clears");

        // Names: a track's keys; an object's, which selects it too.
        h.click(pos2(100.0, h.at(2, 0.0).y), Modifiers::NONE);
        assert_eq!(h.editor.dope.keys.len(), 3);
        assert!(h.editor.selection.is_empty());
        h.click(pos2(100.0, h.at(3, 0.0).y), Modifiers::SHIFT);
        assert_eq!(h.editor.dope.keys.len(), 5);
        assert_eq!(h.editor.selection.as_slice(), [h.b]);
    }

    #[test]
    fn a_box_takes_keys_of_several_objects_and_a_drag_moves_them_as_one_step() {
        let mut h = Harness::new();
        h.drag(h.at(2, 5.0), h.at(4, 22.0), Modifiers::NONE);
        assert_eq!(h.editor.dope.keys.len(), 3, "a at 10, b at 10 and 20");
        let before = h.both();
        let steps = h.editor.history.undo_len();
        h.drag(h.at(4, 10.0), h.at(4, 15.0), Modifiers::NONE);
        assert_eq!(h.both(), (vec![0.0, 15.0, 30.0], vec![15.0, 25.0]));
        assert_eq!(h.editor.dope.keys.span(), Some((15.0, 25.0)), "the selection follows");
        assert_eq!(h.editor.history.undo_len(), steps + 1);
        assert_eq!(h.editor.history.undo_label(), Some("Move Keys"));
        h.undo();
        assert_eq!(h.both(), before);

        // Ctrl leaves the keys where they are, too.
        h.click(h.at(3, 10.0), Modifiers::NONE);
        h.drag(h.at(3, 10.0), h.at(3, 35.0), Modifiers::COMMAND);
        assert_eq!(h.both().1, [10.0, 20.0, 35.0]);
        assert_eq!(h.editor.history.undo_label(), Some("Copy Keys"));
    }

    #[test]
    fn escape_puts_dragged_keys_back() {
        let mut h = Harness::new();
        let (before, steps) = (h.both(), h.editor.history.undo_len());
        let (from, to) = (h.at(0, 10.0), h.at(0, 17.0));
        h.hold(from, to, Modifiers::NONE);
        assert_eq!(h.both(), (vec![0.0, 17.0, 30.0], vec![17.0, 20.0]), "live");
        h.frame(vec![Event::Key {
            key: egui::Key::Escape,
            physical_key: None,
            pressed: true,
            repeat: false,
            modifiers: Modifiers::NONE,
        }]);
        h.frame(vec![Harness::button(to, false, Modifiers::NONE)]);
        h.frame(vec![]);
        assert_eq!(h.both(), before);
        assert_eq!(h.editor.dope.keys.span(), Some((10.0, 10.0)));
        assert_eq!(h.editor.history.undo_len(), steps, "nothing to undo");
    }

    #[test]
    fn the_selection_range_moves_and_scales_the_keys() {
        let mut h = Harness::new();
        h.editor.dope.select_all = Some(true);
        h.frame(vec![]);
        let band = h.panel.band.unwrap().center().y;
        let grip = |h: &Harness, frame: f64, side: f32| pos2(h.at(0, frame).x + side * 5.0, band);
        let by = |h: &Harness, frames: f64| vec2(h.at(0, frames).x - h.at(0, 0.0).x, 0.0);

        // The last frame from 30 to 15: half, about the first.
        let from = grip(&h, 30.0, 1.0);
        let to = from - by(&h, 15.0);
        h.drag(from, to, Modifiers::NONE);
        assert_eq!(h.both(), (vec![0.0, 5.0, 15.0], vec![5.0, 10.0]));
        assert_eq!(h.editor.history.undo_label(), Some("Scale Keys"));
        h.undo();

        // Shift: about the time slider.
        h.editor.dope.select_all = Some(true);
        h.doc.time.set_frame(10);
        h.frame(vec![]);
        let from = grip(&h, 30.0, 1.0);
        let to = from - by(&h, 10.0);
        h.drag(from, to, Modifiers::SHIFT);
        assert_eq!(h.both(), (vec![5.0, 10.0, 20.0], vec![10.0, 15.0]));
        h.undo();

        // The bar itself moves them.
        h.editor.dope.select_all = Some(true);
        h.frame(vec![]);
        let from = pos2(h.at(0, 15.0).x, band);
        let to = from + by(&h, 4.0);
        h.drag(from, to, Modifiers::NONE);
        assert_eq!(h.both(), (vec![4.0, 14.0, 34.0], vec![14.0, 24.0]));
        // A drag past the other end neither reverses nor crushes the keys.
        assert_eq!(scale_factor(30.0, 0.0, -100.0), 1.0 / 30.0);
        assert_eq!(scale_factor(0.0, 30.0, 15.0), 0.5);
        assert_eq!(scale_factor(10.0, 10.0, 5.0), 1.0, "on the pivot: nothing to scale");
    }

    #[test]
    fn keys_are_added_copied_pasted_and_deleted() {
        let mut h = Harness::new();
        h.click(h.at(3, 15.0), Modifiers::COMMAND);
        assert_eq!(h.both().1, [10.0, 15.0, 20.0], "Ctrl+click adds a key on the curve");
        assert_eq!(h.editor.dope.keys.len(), 1);
        h.editor.dope.select_all = Some(true);
        h.frame(vec![]);
        h.frame(vec![Event::Copy]);
        assert_eq!(h.editor.dope.clipboard.len(), 6);
        h.doc.time.set_frame(40);
        h.frame(vec![Event::Paste("6 Grid4D keys".to_owned())]);
        h.frame(vec![]);
        assert_eq!(h.editor.history.undo_label(), Some("Paste Keys"));
        assert_eq!(h.both().0, [0.0, 10.0, 30.0, 40.0, 50.0, 70.0]);
        assert_eq!(h.both().1, [10.0, 15.0, 20.0, 50.0, 55.0, 60.0]);
        assert_eq!(h.editor.dope.keys.span(), Some((40.0, 70.0)));
        h.run(DopeOp::Curve(crate::keys::CurveOp::Delete));
        assert_eq!(h.both().0, [0.0, 10.0, 30.0]);
        assert!(h.editor.dope.keys.is_empty());
    }

    #[test]
    fn it_shares_its_frames_with_the_timeline() {
        let mut h = Harness::new();
        let at = h.at(2, 10.0);
        h.frame(vec![Event::PointerMoved(at)]);
        h.frame(vec![Event::Zoom(2.0)]);
        h.frame(vec![]);
        let (from, to) = h.editor.time_view.range(&h.doc.time);
        assert!((to - from - 20.0).abs() < 0.1, "half as many frames: {from} to {to}");
        assert!((h.at(2, 10.0).x - at.x).abs() < 1.0, "zoomed around the pointer");
        // The wheel alone scrolls rows here: the frames stay.
        h.frame(vec![Event::MouseWheel {
            unit: MouseWheelUnit::Point,
            delta: Vec2::new(0.0, -30.0),
            phase: TouchPhase::Move,
            source: MouseWheelSource::Unknown,
            modifiers: Modifiers::NONE,
        }]);
        assert_eq!(h.editor.time_view.range(&h.doc.time), (from, to));

        // H: everything, also keys past the range; S: the selected keys.
        h.doc.time.set_range(0, 20);
        h.editor.dope.frame = Some(FrameCurves::All);
        h.frame(vec![]);
        assert_eq!(h.editor.time_view.range(&h.doc.time), (0.0, 30.0));
        h.click(h.at(4, 10.0), Modifiers::NONE);
        h.click(h.at(4, 20.0), Modifiers::SHIFT);
        h.editor.dope.frame = Some(FrameCurves::Selected);
        h.frame(vec![]);
        let (from, to) = h.editor.time_view.range(&h.doc.time);
        assert!(from < 10.0 && from > 8.0 && to > 20.0 && to < 22.0);
    }

    #[test]
    fn values_that_hold_are_told_apart() {
        let h = Harness::new();
        let curve = curve_of(&h.doc, h.a, PX).unwrap();
        assert!(!holds(curve, 0));
        assert!(holds(curve, 1), "5 to 5");
        let mut stepped = curve.clone();
        stepped.set_interpolation(0.0, Interpolation::Step);
        assert!(holds(&stepped, 0));
    }

    /// `cargo test --release -p grid4d-ui dope_sheet_frame_times -- --ignored --nocapture`
    #[test]
    #[ignore = "prints timings"]
    fn dope_sheet_frame_times() {
        let mut h = Harness::new();
        for i in 0..1000 {
            let mut node = Node::new(format!("o{i}"), ObjectKind::Null);
            for param in Param::TRANSFORM {
                for k in 0..10 {
                    let frame = f64::from(k * 4);
                    node.data.insert_key(param, Key::new(frame, frame as f32));
                }
            }
            h.doc.scene.insert(node);
        }
        let time = |label: &str, h: &mut Harness| {
            let start = std::time::Instant::now();
            for _ in 0..10 {
                h.frame(vec![]);
            }
            println!("{label}: {:.2} ms", start.elapsed().as_secs_f64() * 100.0);
        };
        h.frame(vec![]);
        time("idle", &mut h);
        h.editor.dope.select_all = Some(true);
        h.frame(vec![]);
        println!("{} keys selected", h.editor.dope.keys.len());
        time("all selected", &mut h);
        let (from, to) = (h.at(0, 20.0), h.at(0, 25.0));
        let start = std::time::Instant::now();
        h.drag(from, to, Modifiers::NONE);
        println!("a drag of 12 frames: {:.0} ms", start.elapsed().as_secs_f64() * 1000.0);
    }
}
