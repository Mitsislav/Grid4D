//! Windows pen-pressure probe (step 19.1). Run with cargo run --example pen_pressure.
//! Drag lightly, then firmly. Look for a range of reported values in one
//! stroke. Mouse events and missing force never count as pressure samples.

use egui::{Event, TouchPhase};

#[derive(Default)]
struct Probe {
    contacts: usize,
    reported: usize,
    min: f32,
    max: f32,
    last: Option<f32>,
}

impl Probe {
    fn observe(&mut self, event: &Event) {
        // egui-winit also emits pointer events for a touch. Counting those
        // would mix synthetic mouse pressure into the observed range.
        if let Event::Touch {
            phase: TouchPhase::Start | TouchPhase::Move,
            force,
            ..
        } = event
        {
            self.contacts += 1;
            self.last = force.filter(|p| (0.0..=1.0).contains(p));
            if let Some(value) = self.last {
                if self.reported == 0 {
                    self.min = value;
                }
                self.reported += 1;
                self.min = self.min.min(value);
                self.max = self.max.max(value);
            }
        }
    }
}

impl eframe::App for Probe {
    fn logic(&mut self, ctx: &egui::Context, _: &mut eframe::Frame) {
        ctx.input(|input| {
            for event in &input.events {
                self.observe(event);
            }
        });
    }

    fn ui(&mut self, ui: &mut egui::Ui, _: &mut eframe::Frame) {
        ui.heading("Pen pressure");
        ui.label("Use the pen alone. Draw here with light and heavy pressure.");
        ui.label(format!(
            "Contact samples: {}   With pressure: {}",
            self.contacts, self.reported
        ));
        if self.reported > 0 {
            ui.label(format!("Range: {:.4} to {:.4}", self.min, self.max));
        }
        if let Some(value) = self.last {
            ui.add(egui::ProgressBar::new(value).show_percentage());
        } else {
            ui.label("No force reported. Brush fallback is full pressure.");
        }
        if ui.button("Reset").clicked() {
            *self = Self::default();
        }
    }
}

fn main() -> eframe::Result {
    eframe::run_native(
        "Grid4D pen probe",
        eframe::NativeOptions::default(),
        Box::new(|_| Ok(Box::<Probe>::default())),
    )
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn only_valid_contact_force_counts() {
        let mut probe = Probe::default();
        probe.observe(&Event::PointerMoved(egui::Pos2::ZERO));
        for (phase, force) in [
            (TouchPhase::Start, None),
            (TouchPhase::Move, Some(0.75)),
            (TouchPhase::Move, Some(0.25)),
            (TouchPhase::Move, Some(f32::NAN)),
            (TouchPhase::End, Some(0.0)),
        ] {
            probe.observe(&Event::Touch {
                device_id: egui::TouchDeviceId(0),
                id: egui::TouchId(1),
                phase,
                pos: egui::Pos2::ZERO,
                force,
            });
        }
        assert_eq!((probe.contacts, probe.reported), (4, 2));
        assert_eq!((probe.min, probe.max, probe.last), (0.25, 0.75, None));
    }
}
