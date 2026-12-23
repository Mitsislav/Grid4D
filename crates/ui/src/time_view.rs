//! The frames the Timeline and the Dope Sheet show: one zoom for both (see
//! `docs/reference/animation-dope-sheet.md`), and the scale and frame numbers
//! both draw with. Editor state.

use egui::{Align2, FontId, Painter, PointerButton, Rect, Response, Stroke, Ui, pos2};
use grid4d_scene::TimeState;

use crate::{keys::whole_frame, theme::palette as p};

/// Zooming in stops at this many frames.
const MIN_SPAN: f64 = 4.0;
/// Zooming out stops at this many times the document's range.
const MAX_ZOOM_OUT: f64 = 4.0;

/// The frames shown: the document's range, until zoomed or moved.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct TimeView {
    shown: Option<(f64, f64)>,
}

impl TimeView {
    /// The first and the last frame shown.
    #[must_use]
    pub fn range(&self, time: &TimeState) -> (f64, f64) {
        self.shown.unwrap_or_else(|| whole_range(time))
    }

    /// `true` while it shows the document's range.
    #[must_use]
    pub const fn is_whole(&self) -> bool {
        self.shown.is_none()
    }

    /// Back to the document's range.
    pub fn reset(&mut self) {
        self.shown = None;
    }

    /// Shows frames `from` to `to` (at least a few).
    pub fn show(&mut self, from: f64, to: f64) {
        let missing = (MIN_SPAN - (to - from)).max(0.0) * 0.5;
        self.shown = Some((from - missing, to + missing));
    }

    /// Shows `factor` times as many frames, `at` staying where it is.
    pub fn zoom(&mut self, time: &TimeState, at: f64, factor: f64) {
        let (from, to) = self.range(time);
        let whole = whole_range(time);
        let span = to - from;
        let most = ((whole.1 - whole.0) * MAX_ZOOM_OUT).max(span);
        let factor = factor.clamp(MIN_SPAN.min(span) / span, most / span);
        if factor != 1.0 {
            self.shown = Some((at + (from - at) * factor, at + (to - at) * factor));
        }
    }

    /// Moves by `frames`.
    pub fn pan(&mut self, time: &TimeState, frames: f64) {
        if frames != 0.0 {
            let (from, to) = self.range(time);
            self.shown = Some((from + frames, to + frames));
        }
    }

    /// The wheel and the middle button over `response`: Ctrl+wheel zooms around
    /// the pointer (so does the wheel alone with `wheel_zooms`), Shift+wheel and
    /// a middle drag move sideways.
    pub(crate) fn navigate(
        &mut self,
        ui: &Ui,
        response: &Response,
        scale: FrameScale,
        time: &TimeState,
        wheel_zooms: bool,
    ) {
        let per_point = 1.0 / f64::from(scale.px_per_frame);
        if response.dragged_by(PointerButton::Middle) {
            self.pan(time, -f64::from(response.drag_delta().x) * per_point);
        }
        let Some(at) = response.hover_pos() else { return };
        let (scroll, zoom) = ui.input(|i| (i.smooth_scroll_delta, i.zoom_delta()));
        if zoom != 1.0 {
            self.zoom(time, scale.frame_at(at.x), 1.0 / f64::from(zoom));
        }
        if scroll.x != 0.0 {
            self.pan(time, -f64::from(scroll.x) * per_point);
        }
        if wheel_zooms && scroll.y != 0.0 {
            self.zoom(time, scale.frame_at(at.x), (-f64::from(scroll.y) * 0.002).exp());
        }
    }
}

fn whole_range(time: &TimeState) -> (f64, f64) {
    let (start, end) = (f64::from(time.start()), f64::from(time.end()));
    (start, end.max(start + 1.0))
}

/// Frames ↔ x positions of a panel showing a [`TimeView`].
#[derive(Clone, Copy, Debug)]
pub(crate) struct FrameScale {
    left: f32,
    start: f64,
    end: f64,
    pub px_per_frame: f32,
}

impl FrameScale {
    /// Frames `range` from `left` to `right`.
    pub(crate) fn new(left: f32, right: f32, (start, end): (f64, f64)) -> Self {
        Self {
            left,
            start,
            end,
            px_per_frame: ((right - left).max(1.0) / (end - start) as f32).max(1e-6),
        }
    }

    pub(crate) fn x(&self, frame: f64) -> f32 {
        self.left + (frame - self.start) as f32 * self.px_per_frame
    }

    /// The frame at `x`, with its fraction.
    pub(crate) fn frame_at(&self, x: f32) -> f64 {
        self.start + f64::from((x - self.left) / self.px_per_frame)
    }

    /// The whole frame nearest to `x`.
    pub(crate) fn frame(&self, x: f32) -> i32 {
        whole_frame(self.frame_at(x)).unwrap_or(0)
    }

    /// `frame` lies in the shown range.
    pub(crate) fn shows(&self, frame: f64) -> bool {
        frame >= self.start && frame <= self.end
    }

    /// Draws ticks along the bottom of `rect` and the frame numbers above them.
    pub(crate) fn paint_ruler(&self, painter: &Painter, rect: Rect) {
        // Labels at least 44 points apart, ticks between them.
        let label_step = [1, 2, 5, 10, 20, 50, 100, 200, 500, 1000, 2000, 5000]
            .into_iter()
            .find(|&s| s as f32 * self.px_per_frame >= 44.0)
            .unwrap_or(10_000);
        let tick_step = if self.px_per_frame >= 6.0 {
            1
        } else {
            (label_step / 5).max(1)
        };
        let (Some(start), Some(end)) = (whole_frame(self.start.ceil()), whole_frame(self.end.floor())) else {
            return;
        };
        let small = FontId::proportional(10.5);
        let mut f = start + (tick_step - start.rem_euclid(tick_step)) % tick_step;
        while f <= end {
            let x = self.x(f64::from(f));
            let major = f % label_step == 0;
            let tick_h = if major { 9.0 } else { 4.0 };
            let color = if major { p().text_faint } else { p().separator };
            painter.line_segment(
                [pos2(x, rect.bottom() - tick_h), pos2(x, rect.bottom())],
                Stroke::new(1.0, color),
            );
            if major {
                painter.text(
                    pos2(x + 3.0, rect.top() + 4.0),
                    Align2::LEFT_TOP,
                    f,
                    small.clone(),
                    p().text_dim,
                );
            }
            f += tick_step;
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn it_follows_the_documents_range_until_zoomed() {
        let mut time = TimeState::default();
        time.set_range(0, 100);
        let mut view = TimeView::default();
        assert_eq!(view.range(&time), (0.0, 100.0));
        time.set_range(0, 200);
        assert_eq!(view.range(&time), (0.0, 200.0));
        view.zoom(&time, 50.0, 0.5);
        assert_eq!(view.range(&time), (25.0, 125.0), "frame 50 stays where it is");
        view.pan(&time, 10.0);
        assert_eq!(view.range(&time), (35.0, 135.0));
        view.reset();
        assert!(view.is_whole());
    }

    #[test]
    fn zooming_stops_at_both_ends() {
        let mut time = TimeState::default();
        time.set_range(0, 100);
        let mut view = TimeView::default();
        for _ in 0..50 {
            view.zoom(&time, 30.0, 0.5);
        }
        let (from, to) = view.range(&time);
        assert!((to - from - MIN_SPAN).abs() < 1e-6 && from <= 30.0 && to >= 30.0);
        for _ in 0..50 {
            view.zoom(&time, 30.0, 2.0);
        }
        let (from, to) = view.range(&time);
        assert!((to - from - 400.0).abs() < 1e-6, "{from} to {to}");
        view.show(7.0, 7.0);
        assert_eq!(view.range(&time), (5.0, 9.0), "one key still gets some room");
    }

    #[test]
    fn the_scale_maps_both_ways() {
        let scale = FrameScale::new(10.0, 210.0, (0.0, 100.0));
        assert_eq!(scale.x(50.0), 110.0);
        assert_eq!(scale.frame_at(110.0), 50.0);
        assert_eq!(scale.frame(112.1), 51);
        assert!(scale.shows(100.0) && !scale.shows(101.0));
    }
}
