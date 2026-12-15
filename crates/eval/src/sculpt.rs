//! Sculpted polygon objects (step 19.3, spec `docs/reference/sculpt-basics.md`):
//! the level a use of the object shows, made from its Sculpt tag's offsets
//! with `grid4d_geom::multires`, cached per object.

use std::sync::Arc;

use glam::Quat;
use grid4d_geom::{
    PolyMesh,
    multires::Levels,
    subdivision::{Creases, sharpness},
};
use grid4d_scene::{Components, MeshHandle, MeshId, Sculpt};

/// The creases of `components` on `mesh` (an edge's crease is its corners'
/// largest; hard edges are fully sharp), as the levels' subdivision reads
/// them.
pub(crate) fn creases_of(mesh: &MeshHandle, components: &Components) -> Creases {
    let state = components.state();
    let mut creases = Creases::new();
    if state.creases.is_empty() && state.hard.is_empty() {
        return creases;
    }
    let topology = mesh.topology();
    let creased = state
        .creases
        .iter()
        .filter_map(|(&c, &p)| Some((usize::try_from(c).ok()?, p)));
    let hard = state.hard.iter().map(|corner| (corner, 100));
    for (corner, percent) in creased.chain(hard) {
        if let Some(edge) = topology
            .corner_edge(corner)
            .and_then(|e| topology.edges().get(usize::try_from(e).ok()?).copied())
        {
            let s = sharpness(percent);
            let entry = creases.entry(edge).or_insert(0.0);
            *entry = entry.max(s);
        }
    }
    creases
}

/// The mesh `tag` makes of `base` at `level` — `None` when a level could not
/// be built (too large) — and the levels used, for the next time: `levels`
/// is reused when it was built from the same base and creases. With
/// `frames`, the level's points' frames (empty at level 0).
pub(crate) fn reconstruct(
    base: &MeshHandle,
    creases: &Creases,
    tag: &Sculpt,
    level: usize,
    levels: Option<&Arc<Levels>>,
    frames: Option<&mut Vec<Quat>>,
) -> Option<(PolyMesh, Option<Arc<Levels>>)> {
    if level == 0 {
        if let Some(frames) = frames {
            frames.clear();
        }
        return Some((tag.level_zero(base.mesh()), levels.cloned()));
    }
    let levels = match levels.filter(|l| l.built_from(base.mesh(), creases)) {
        Some(built) if built.depth() >= level => Arc::clone(built),
        Some(built) => Arc::new(built.with_depth(level)?),
        None => Arc::new(Levels::new(base.mesh(), creases, level)?),
    };
    let mesh = levels.reconstruct(base.mesh().points(), level, |n, out| tag.add_offsets(n, out), frames)?;
    Some((mesh, Some(levels)))
}

/// The mesh Sculpt tag `tag` makes of polygon object `base` (its creases in
/// `components`) at `level` (clamped to the tag's highest), switches and
/// strengths applied; `None` when the level is too large to build. What Bake
/// Level to Object and Make Editable keep.
#[must_use]
pub fn sculpt_mesh(base: &MeshHandle, components: &Components, tag: &Sculpt, level: usize) -> Option<PolyMesh> {
    let creases = creases_of(base, components);
    reconstruct(base, &creases, tag, level.min(tag.highest()), None, None).map(|(mesh, _)| mesh)
}

/// Reconstruct the visible surface at a sculpt level for map baking.
/// Only level zero shares the base polygon and corner indices.
#[must_use]
pub fn sculpt_surface(base: &MeshHandle, components: &Components, tag: &Sculpt, level: usize) -> Option<PolyMesh> {
    let mesh = sculpt_mesh(base, components, tag, level)?;
    let hidden = &components.hidden().polygons;
    let hard = &components.state().hard;
    if level.min(tag.highest()) == 0 && !(hidden.is_empty() && hard.is_empty()) {
        Some(crate::evaluated::shown_surface(&mesh, base, hidden, hard))
    } else {
        Some(mesh)
    }
}

/// A sculpted object's shown mesh, kept while its base, tag, creases and
/// level stay the same (also the object being sculpted, tag or not: it gets
/// a mesh of its own the brush may change).
#[derive(Debug)]
pub(crate) struct SculptMesh {
    pub(crate) base: MeshId,
    pub(crate) tag: Option<Arc<Sculpt>>,
    components: Components,
    /// The level asked for, and the level shown (0 if it could not be built).
    level: usize,
    pub(crate) shown: usize,
    /// Whether `frames` were wanted (the object being sculpted).
    framed: bool,
    pub(crate) mesh: MeshHandle,
    pub(crate) frames: Vec<Quat>,
    pub(crate) levels: Option<Arc<Levels>>,
    pub(crate) seen: u64,
}

impl SculptMesh {
    pub(crate) fn build(
        base: &MeshHandle,
        components: &Components,
        tag: Option<&Arc<Sculpt>>,
        level: usize,
        framed: bool,
        old: Option<Self>,
    ) -> Self {
        let (mut frames, mut levels) = old.map(|o| (o.frames, o.levels)).unwrap_or_default();
        frames.clear();
        let mut shown = 0;
        let mesh = match tag {
            None => base.mesh().clone(),
            Some(tag) => {
                let creases = if level > 0 {
                    creases_of(base, components)
                } else {
                    Creases::new()
                };
                let made = reconstruct(
                    base,
                    &creases,
                    tag,
                    level,
                    levels.as_ref(),
                    framed.then_some(&mut frames),
                );
                match made {
                    Some((mesh, used)) => {
                        shown = level;
                        levels = used;
                        mesh
                    }
                    None => {
                        frames.clear();
                        tag.level_zero(base.mesh())
                    }
                }
            }
        };
        Self {
            base: base.id(),
            tag: tag.cloned(),
            components: components.clone(),
            level,
            shown,
            framed,
            mesh: MeshHandle::new(mesh),
            frames,
            levels,
            seen: 0,
        }
    }

    pub(crate) fn matches(
        &self,
        base: &MeshHandle,
        components: &Components,
        tag: Option<&Arc<Sculpt>>,
        level: usize,
        framed: bool,
    ) -> bool {
        self.base == base.id()
            && self.level == level
            && (self.framed == framed || level == 0)
            && (level == 0
                || self.components.same(components)
                || (self.components.state().creases == components.state().creases
                    && self.components.state().hard == components.state().hard))
            && match (self.tag.as_ref(), tag) {
                (None, None) => true,
                (Some(a), Some(b)) => Arc::ptr_eq(a, b),
                _ => false,
            }
    }

    /// The mesh a finished stroke made (equal to a reconstruction from `tag`),
    /// kept instead of making it again; level, frames and levels stay.
    pub(crate) fn adopt(&mut self, base: MeshId, tag: Arc<Sculpt>, mesh: MeshHandle) {
        self.base = base;
        self.tag = Some(tag);
        self.mesh = mesh;
    }
}
