//! Tool settings are editor state. Only explicitly named presets are persisted.
use grid4d_geom::{
    sculpt::{Brush, Settings},
    soft::Falloff,
};
use grid4d_scene::{TextureId, Textures};
use serde::{Deserialize, Serialize};

/// A document-independent reference. Texture IDs change on reload.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct StampKey {
    pub name: String,
    pub occurrence: usize,
}
impl StampKey {
    pub fn find(&self, textures: &Textures) -> Option<TextureId> {
        textures
            .iter()
            .filter(|(_, t)| t.name == self.name)
            .nth(self.occurrence)
            .map(|(id, _)| id)
    }
    pub fn of(textures: &Textures, id: TextureId) -> Option<Self> {
        let name = textures.get(id)?.name.clone();
        let occurrence = textures
            .iter()
            .take_while(|(k, _)| *k != id)
            .filter(|(_, t)| t.name == name)
            .count();
        Some(Self { name, occurrence })
    }
}

/// Keep each brush's last settings, including those used for temporary Smooth.
#[derive(Debug)]
pub struct BrushBank {
    last: [Settings; Brush::ALL.len()],
    stamps: [Option<StampKey>; Brush::ALL.len()],
    pub mirror: [bool; 3],
    pub front_only: bool,
    pub masked: usize,
    pub name: String,
    pub show_options: bool,
}
impl Default for BrushBank {
    fn default() -> Self {
        Self {
            last: Brush::ALL.map(|brush| Settings {
                brush,
                ..Settings::default()
            }),
            stamps: std::array::from_fn(|_| None),
            name: String::new(),
            mirror: [false; 3],
            front_only: false,
            masked: 0,
            show_options: false,
        }
    }
}
impl BrushBank {
    pub fn select(&mut self, current: &mut Settings, brush: Brush) {
        self.last[current.brush as usize] = *current;
        *current = self.last[brush as usize];
    }
    pub fn effective(&self, current: Settings, smooth: bool) -> Settings {
        if smooth && !matches!(current.brush, Brush::Smooth | Brush::Mask) {
            self.last[Brush::Smooth as usize]
        } else {
            current
        }
    }
    pub fn stamp(&self, brush: Brush) -> Option<&StampKey> {
        self.stamps[brush as usize].as_ref()
    }
    pub fn set_stamp(&mut self, brush: Brush, key: Option<StampKey>) {
        self.stamps[brush as usize] = key;
    }
    pub fn load(&mut self, current: &mut Settings, preset: &BrushPreset) {
        if let Some(settings) = preset.settings() {
            self.select(current, settings.brush);
            *current = settings;
            self.set_stamp(current.brush, preset.stamp.clone());
        }
    }
}

/// Stable English keys keep the stored choices independent of order and language.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct BrushPreset {
    pub name: String,
    brush: String,
    radius: f32,
    world_units: bool,
    strength: f32,
    spacing: f32,
    falloff: String,
    curve: Option<[f32; 3]>,
    pressure_strength: bool,
    pressure_radius: bool,
    lazy: bool,
    accumulate: bool,
    stamp: Option<StampKey>,
}

impl BrushPreset {
    pub fn new(name: &str, s: Settings, stamp: Option<&StampKey>) -> Self {
        Self {
            name: name.trim().to_owned(),
            brush: s.brush.label().to_owned(),
            radius: s.radius,
            world_units: s.world_units,
            strength: s.strength,
            spacing: s.spacing,
            falloff: s.falloff.label().to_owned(),
            curve: s.curve,
            pressure_strength: s.pressure_strength,
            pressure_radius: s.pressure_radius,
            lazy: s.lazy,
            accumulate: s.accumulate,
            stamp: stamp.cloned(),
        }
    }
    pub fn settings(&self) -> Option<Settings> {
        if self.name.trim().is_empty()
            || !self.radius.is_finite()
            || !self.strength.is_finite()
            || !self.spacing.is_finite()
            || self
                .curve
                .is_some_and(|[a, b, c]| !(1. >= a && a >= b && b >= c && c >= 0.))
        {
            return None;
        }
        Some(Settings {
            brush: Brush::ALL.into_iter().find(|b| b.label() == self.brush)?,
            falloff: Falloff::ALL.into_iter().find(|f| f.label() == self.falloff)?,
            radius: self.radius.clamp(0.01, 10000.),
            world_units: self.world_units,
            strength: self.strength.clamp(0., 1.),
            spacing: self.spacing.clamp(0.01, 1.),
            curve: self.curve,
            pressure_strength: self.pressure_strength,
            pressure_radius: self.pressure_radius,
            lazy: self.lazy,
            accumulate: self.accumulate,
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::preferences::Preferences;

    #[test]
    fn named_presets_round_trip_and_temporary_smooth_keeps_its_own_settings() {
        let mut bank = BrushBank::default();
        let mut active = Settings::default();
        bank.select(&mut active, Brush::Smooth);
        active.radius = 16.;
        bank.select(&mut active, Brush::Clay);
        active.curve = Some([0.9, 0.6, 0.2]);
        active.lazy = true;
        active.accumulate = false;
        active.strength = 0.8;
        let key = StampKey {
            name: "Grain".into(),
            occurrence: 1,
        };
        bank.set_stamp(Brush::Clay, Some(key.clone()));
        let preset = BrushPreset::new(" Detail ", active, bank.stamp(active.brush));
        let prefs = Preferences {
            brush_presets: vec![preset],
            ..Preferences::default()
        };
        let json = serde_json::to_string(&prefs).unwrap();
        let loaded = serde_json::from_str::<Preferences>(&json).unwrap().checked();
        assert_eq!(loaded, prefs);
        let saved = active;
        bank.select(&mut active, Brush::Grab);
        bank.set_stamp(Brush::Clay, None);
        bank.load(&mut active, &loaded.brush_presets[0]);
        assert_eq!(bank.stamp(active.brush), Some(&key));
        assert_eq!(bank.effective(active, true).radius, 16.);
        assert_eq!(bank.effective(active, false), saved);
    }
}
