//! The Sculpt tag's data (D53, spec `docs/reference/sculpt-basics.md`):
//! offsets of a polygon object's points at each level of its subdivision,
//! in named layers. The levels' meshes are made in `grid4d-eval` (through
//! `grid4d_geom::multires`); the document keeps only offsets and choices.

use glam::Vec3;
use grid4d_geom::{chunked::Chunked, multires};

use crate::MeshHandle;

/// The most layers a Sculpt tag holds (Base included).
pub const MAX_SCULPT_LAYERS: usize = 32;

/// The name of the layer every Sculpt tag has first.
pub const BASE_LAYER: &str = "Base";

/// Which of the tag's three levels a use of the object shows.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Hash)]
pub enum SculptLevel {
    /// What brushes work on (the viewport while sculpting the object).
    Edit,
    /// What the viewport shows otherwise.
    #[default]
    View,
    /// Renders, export, Make Editable and Current State to Object.
    Render,
}

/// One sculpt layer: its offsets at every level, mixed in by its strength.
#[derive(Clone, Debug, PartialEq)]
pub struct SculptLayer {
    pub name: String,
    pub enabled: bool,
    /// 0 – 1.
    pub strength: f32,
    /// Offsets per level, level 0 first: object space at level 0, each
    /// point's local frame above (x tangent, y normal, z across).
    pub levels: Vec<Chunked<Vec3>>,
}

impl SculptLayer {
    /// A layer of zero offsets on levels of `counts` points.
    #[must_use]
    pub fn zero(name: impl Into<String>, counts: &[usize]) -> Self {
        Self {
            name: name.into(),
            enabled: true,
            strength: 1.0,
            levels: counts.iter().map(|&n| Chunked::filled(n, Vec3::ZERO)).collect(),
        }
    }

    /// Whether the layer adds anything (on, above 0 %).
    #[must_use]
    pub fn contributes(&self) -> bool {
        self.enabled && self.strength > 0.0
    }
}

/// A Sculpt tag: levels above a polygon object's mesh, its layers and which
/// level each use shows. Level 0 is the object's mesh.
#[derive(Clone, Debug, PartialEq)]
pub struct Sculpt {
    /// Off: the object shows its own mesh.
    pub enabled: bool,
    pub edit: u8,
    pub view: u8,
    pub render: u8,
    /// The layer strokes go into.
    pub active: usize,
    /// Never empty; the first is the Base layer, which cannot be removed.
    /// Every layer has the same number of levels.
    pub layers: Vec<SculptLayer>,
    /// Protection per point, shared by every layer. Level zero first.
    pub masks: Vec<Chunked<f32>>,
}

impl Default for Sculpt {
    fn default() -> Self {
        Self::zero(0)
    }
}

impl Sculpt {
    /// Level 0 only, the Base layer at zero, for a mesh of `points` points.
    #[must_use]
    pub fn zero(points: usize) -> Self {
        Self {
            enabled: true,
            edit: 0,
            view: 0,
            render: 0,
            active: 0,
            masks: vec![Chunked::filled(points, 0.)],
            layers: vec![SculptLayer::zero(BASE_LAYER, &[points])],
        }
    }

    /// The highest level (0: no level above the mesh).
    #[must_use]
    pub fn highest(&self) -> usize {
        self.layers.first().map_or(0, |l| l.levels.len().saturating_sub(1))
    }

    /// The level `choice` shows, never above the highest.
    #[must_use]
    pub fn level(&self, choice: SculptLevel) -> usize {
        let level = match choice {
            SculptLevel::Edit => self.edit,
            SculptLevel::View => self.view,
            SculptLevel::Render => self.render,
        };
        usize::from(level).min(self.highest())
    }

    /// The layer strokes go into.
    #[must_use]
    pub fn active_layer(&self) -> Option<&SculptLayer> {
        self.layers.get(self.active)
    }

    /// Adds level `level`'s offsets of every contributing layer, weighed by
    /// its strength, to `out` (one per point of the level).
    pub fn add_offsets(&self, level: usize, out: &mut [Vec3]) {
        for layer in self.layers.iter().filter(|l| l.contributes()) {
            let Some(offsets) = layer.levels.get(level) else {
                continue;
            };
            let mut at = 0;
            for chunk in offsets.chunks() {
                let Some(slots) = out.get_mut(at..at + chunk.len()) else {
                    break;
                };
                for (slot, offset) in slots.iter_mut().zip(chunk) {
                    *slot += *offset * layer.strength;
                }
                at += chunk.len();
            }
        }
    }

    /// Level 0 as the object shows it: its own points moved by the layers'
    /// level-0 offsets (the same points and faces).
    #[must_use]
    pub fn level_zero(&self, base: &grid4d_geom::PolyMesh) -> grid4d_geom::PolyMesh {
        let mut mesh = base.clone();
        let mut offsets = vec![Vec3::ZERO; mesh.point_count()];
        self.add_offsets(0, &mut offsets);
        for (p, offset) in mesh.points_mut().iter_mut().zip(offsets) {
            *p += offset;
        }
        mesh
    }

    /// Whether every layer holds one offset per point of each level of
    /// `counts` (level 0 first), its choices within its levels.
    #[must_use]
    pub fn fits_counts(&self, counts: &[usize]) -> bool {
        !self.layers.is_empty()
            && self.layers.len() <= MAX_SCULPT_LAYERS
            && self.masks.len() == counts.len()
            && self.masks.iter().zip(counts).all(|(m, &n)| m.len() == n)
            && self.active < self.layers.len()
            && [self.edit, self.view, self.render]
                .into_iter()
                .all(|level| usize::from(level) < counts.len())
            && self.layers.iter().all(|layer| {
                layer.levels.len() == counts.len()
                    && layer.levels.iter().zip(counts).all(|(o, &n)| o.len() == n)
                    && (0.0..=1.0).contains(&layer.strength)
            })
    }

    /// Whether the tag fits `mesh`: as many levels as it may have, one offset
    /// per point of each.
    #[must_use]
    pub fn fits(&self, mesh: &MeshHandle) -> bool {
        let base = mesh.mesh();
        multires::point_counts(
            base.point_count(),
            mesh.topology().edge_count(),
            base.face_count(),
            base.corner_count(),
            self.highest(),
        )
        .is_some_and(|counts| self.fits_counts(&counts))
    }

    /// The same tag with one more level above the highest, of `points`
    /// points (zero offsets in every layer); Edit and View move up to it, and
    /// Render if it showed the highest level.
    #[must_use]
    pub fn subdivided(&self, points: usize) -> Self {
        let mut tag = self.clone();
        let highest = self.highest();
        for layer in &mut tag.layers {
            layer.levels.push(Chunked::filled(points, Vec3::ZERO));
        }
        tag.masks.push(Chunked::filled(points, 0.));
        let top = u8::try_from(highest + 1).unwrap_or(u8::MAX);
        tag.edit = top;
        tag.view = top;
        if self.level(SculptLevel::Render) == highest {
            tag.render = top;
        }
        tag
    }

    /// Propagate a changed mask. Subdivision keeps the old points first,
    /// followed by edge midpoints and face centres in topology order.
    /// No fine meshes are needed for strokes on the highest level.
    pub fn carry_mask(&mut self, base: &MeshHandle, from: usize) -> Option<()> {
        let top = self.highest();
        if self.masks.len() != top + 1 || from > top {
            return None;
        }
        for level in 0..from {
            self.masks[level] = self.masks[from].prefix(self.masks[level].len())?;
        }
        if from >= top {
            return Some(());
        }
        let levels = multires::Levels::new(base.mesh(), &Default::default(), top - 1)?;
        for level in from..top {
            let mesh = levels.mesh(level);
            let topology = grid4d_geom::Topology::build(mesh);
            let (lower, higher) = self.masks.split_at_mut(level + 1);
            let mask = &lower[level];
            let next = &mut higher[0];
            let value = |p: u32| mask.get(p as usize).copied().unwrap_or_default();
            let edge_values = topology.edges().iter().map(|&[a, b]| (value(a) + value(b)) * 0.5);
            let face_values = mesh
                .faces()
                .map(|face| (face.iter().copied().map(value).sum::<f32>() / face.len() as f32).min(1.));
            // Keep the previous snapshot's untouched chunks shared with Undo.
            for (i, v) in mask.iter().copied().chain(edge_values).chain(face_values).enumerate() {
                if *next.get(i)? != v {
                    *next.get_mut(i)? = v;
                }
            }
        }
        Some(())
    }

    /// The same tag without its highest level (its detail gone), the three
    /// choices clamped; `None` at level 0 only.
    #[must_use]
    pub fn without_highest(&self) -> Option<Self> {
        let highest = self.highest();
        let top = u8::try_from(highest.checked_sub(1)?).unwrap_or(u8::MAX);
        let mut tag = self.clone();
        for layer in &mut tag.layers {
            layer.levels.truncate(highest);
        }
        tag.masks.truncate(highest);
        tag.edit = tag.edit.min(top);
        tag.view = tag.view.min(top);
        tag.render = tag.render.min(top);
        Some(tag)
    }

    /// The level-0 offsets folded into `base`'s points (what the object shows
    /// at level 0), and the tag with those offsets cleared: contributing
    /// layers' level-0 offsets become zero, the others are kept.
    #[must_use]
    pub fn applied_to_base(&self, base: &MeshHandle) -> (MeshHandle, Self) {
        let mesh = self.level_zero(base.mesh());
        let mut tag = self.clone();
        for layer in tag.layers.iter_mut().filter(|l| l.contributes()) {
            if let Some(level) = layer.levels.first_mut() {
                *level = Chunked::filled(level.len(), Vec3::ZERO);
            }
        }
        (base.with_points(mesh.points()), tag)
    }

    /// A new layer of zero offsets named `name`, made active; `None` when the
    /// tag already holds [`MAX_SCULPT_LAYERS`].
    #[must_use]
    pub fn with_layer(&self, name: String) -> Option<Self> {
        if self.layers.len() >= MAX_SCULPT_LAYERS {
            return None;
        }
        let counts: Vec<usize> = self.layers[0].levels.iter().map(Chunked::len).collect();
        let mut tag = self.clone();
        tag.layers.push(SculptLayer::zero(name, &counts));
        tag.active = tag.layers.len() - 1;
        Some(tag)
    }

    /// The tag without layer `index`; `None` for the Base layer or no layer.
    #[must_use]
    pub fn without_layer(&self, index: usize) -> Option<Self> {
        if index == 0 || index >= self.layers.len() {
            return None;
        }
        let mut tag = self.clone();
        tag.layers.remove(index);
        if tag.active >= index {
            tag.active = tag.active.saturating_sub(1);
        }
        Some(tag)
    }

    /// A layer name not yet taken: "Layer 1", "Layer 2", …
    #[must_use]
    pub fn new_layer_name(&self) -> String {
        (1..)
            .map(|n| format!("Layer {n}"))
            .find(|name| self.layers.iter().all(|l| &l.name != name))
            .unwrap_or_default()
    }
}

#[cfg(test)]
mod tests {
    #![allow(clippy::unwrap_used, reason = "test code")]

    use super::*;

    fn cube() -> MeshHandle {
        MeshHandle::new(grid4d_geom::primitives::cube(Vec3::splat(2.0), [1, 1, 1]))
    }

    #[test]
    fn levels_and_layers_keep_the_counts_and_choices_in_step() {
        let mesh = cube();
        let n = mesh.mesh().point_count();
        let mut tag = Sculpt::zero(n);
        assert!(tag.fits(&mesh));
        assert_eq!(tag.without_highest(), None);
        tag.render = 0;
        tag = tag.subdivided(26);
        assert_eq!((tag.edit, tag.view, tag.render, tag.highest()), (1, 1, 1, 1));
        assert!(tag.fits(&mesh));
        tag = tag.with_layer(tag.new_layer_name()).unwrap();
        assert_eq!((tag.active, tag.layers[1].name.as_str()), (1, "Layer 1"));
        assert_eq!(tag.new_layer_name(), "Layer 2");
        tag.render = 0;
        let up = tag.subdivided(98);
        assert_eq!((up.edit, up.render), (2, 0));
        assert!(up.fits(&mesh) && up.layers.iter().all(|l| l.levels.len() == 3));
        let down = up.without_highest().unwrap();
        assert_eq!(down, tag);
        assert!(tag.without_layer(0).is_none() && tag.without_layer(2).is_none());
        let one = tag.without_layer(1).unwrap();
        assert_eq!((one.active, one.layers.len()), (0, 1));
        // A tag for another mesh does not fit.
        assert!(!up.fits(&MeshHandle::new(grid4d_geom::primitives::plane(2., 2., 3, 3))));
        let mut broken = tag;
        broken.render = 2;
        assert!(!broken.fits(&mesh));
        broken.render = 1;
        broken.layers[0].strength = 1.1;
        assert!(!broken.fits(&mesh));
        broken.layers[0].strength = 0.5;
        broken.active = 5;
        assert!(!broken.fits(&mesh));
    }

    #[test]
    fn strengths_mix_layers_and_apply_to_base_keeps_the_shape() {
        let mesh = cube();
        let n = mesh.mesh().point_count();
        let mut tag = Sculpt::zero(n).with_layer("Scars".into()).unwrap();
        *tag.layers[0].levels[0].get_mut(0).unwrap() = Vec3::X;
        *tag.layers[1].levels[0].get_mut(0).unwrap() = Vec3::Y * 2.0;
        tag.layers[1].strength = 0.5;
        let shown = tag.level_zero(mesh.mesh());
        assert_eq!(shown.points()[0], mesh.mesh().points()[0] + Vec3::new(1.0, 1.0, 0.0));
        tag.layers[1].enabled = false;
        assert_eq!(
            tag.level_zero(mesh.mesh()).points()[0],
            mesh.mesh().points()[0] + Vec3::X
        );
        tag.layers[1].enabled = true;
        let (base, applied) = tag.applied_to_base(&mesh);
        assert_eq!(applied.level_zero(base.mesh()), shown);
        assert!(
            applied
                .layers
                .iter()
                .all(|l| l.levels[0].iter().all(|d| *d == Vec3::ZERO))
        );
        assert!(applied.fits(&base));
    }
}
