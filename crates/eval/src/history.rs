//! Time-dependent results (step 18.8, `docs/reference/mograph-history.md`,
//! D49): what Delay effectors, Delay and Decay field layers and Trails need
//! from earlier frames, kept per frame from the start frame on. An
//! evaluation reads the frame before its own and records its own frame; a
//! [`History`] is stepped forward one frame at a time by evaluating each.

use std::sync::Arc;

use glam::{Quat, Vec3};
use grid4d_scene::{EffectorType, NodeId, ObjectKind, Scene, TrailMode};

use crate::EvaluatedScene;

/// One clone under a Delay effector: where it is, how fast it moves, and
/// where the effectors before the Delay put it (its target).
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct DelayState {
    pub position: Vec3,
    pub scale: Vec3,
    pub rotation: Quat,
    pub velocity: Vec3,
    pub scale_velocity: Vec3,
    pub target: (Vec3, Vec3, Quat),
}

/// Each clone under one Delay effector, keyed by (Cloner, effector).
pub type Delays = Vec<((NodeId, NodeId), Arc<[DelayState]>)>;
/// A remembering layer's values and velocities by point, keyed by (Cloner,
/// effector, the layer's place among the remembering layers).
pub type Memories = Vec<((NodeId, NodeId, usize), Arc<[(f32, f32)]>)>;
/// A Trails object's traced things, keyed by the Trails object: (object,
/// clone number) and world position.
pub type Traces = Vec<(NodeId, Arc<[((NodeId, u32), Vec3)]>)>;

/// What one frame's evaluation recorded for the frames after it.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct HistoryFrame {
    /// Delay effectors' clones, by (Cloner, effector).
    pub delays: Delays,
    /// Delay and Decay layers' values and velocities by point, by (Cloner,
    /// effector, the layer's place among its list's remembering layers).
    pub memories: Memories,
    /// Trails' traced things where they were, by Trails object: (object,
    /// clone number), world position.
    pub traces: Traces,
}

impl HistoryFrame {
    pub fn clear(&mut self) {
        self.delays.clear();
        self.memories.clear();
        self.traces.clear();
    }

    pub(crate) fn delay(&self, key: (NodeId, NodeId)) -> Option<&[DelayState]> {
        self.delays.iter().find(|(k, _)| *k == key).map(|(_, s)| &**s)
    }

    pub(crate) fn memory(&self, key: (NodeId, NodeId, usize)) -> Option<&Arc<[(f32, f32)]>> {
        self.memories.iter().find(|(k, _)| *k == key).map(|(_, m)| m)
    }

    pub(crate) fn traces(&self, trails: NodeId) -> Option<&[((NodeId, u32), Vec3)]> {
        self.traces.iter().find(|(k, _)| *k == trails).map(|(_, t)| &**t)
    }
}

/// The frames recorded so far, from `start` on (one per frame).
#[derive(Clone, Debug, Default, PartialEq)]
pub struct History {
    start: i32,
    frames: Vec<Arc<HistoryFrame>>,
}

impl History {
    /// Most frames kept.
    pub const MAX_FRAMES: usize = 100_000;

    #[must_use]
    pub const fn new(start: i32) -> Self {
        Self {
            start,
            frames: Vec::new(),
        }
    }

    #[must_use]
    pub const fn start(&self) -> i32 {
        self.start
    }

    /// The first frame not recorded yet.
    #[must_use]
    pub fn next(&self) -> i32 {
        self.start + i32::try_from(self.frames.len()).unwrap_or(i32::MAX)
    }

    /// What `frame` recorded, if it has been stepped.
    #[must_use]
    pub fn frame(&self, frame: i32) -> Option<&HistoryFrame> {
        let index = usize::try_from(frame.checked_sub(self.start)?).ok()?;
        self.frames.get(index).map(|f| &**f)
    }

    /// Steps one more frame: `scene` evaluated by `eval` (an evaluation of
    /// its own, at the scene's rate) at the next frame with this history,
    /// its record kept.
    pub fn step(history: &mut Arc<Self>, scene: &Scene, eval: &mut EvaluatedScene) {
        if history.frames.len() >= Self::MAX_FRAMES {
            return;
        }
        let next = history.next();
        eval.set_frame(f64::from(next));
        eval.set_history(Some(Arc::clone(history)));
        eval.update(scene);
        let recorded = Arc::new(eval.recorded().clone());
        // The evaluation lets go first, so the frames are not copied.
        eval.set_history(None);
        Arc::make_mut(history).frames.push(recorded);
    }

    /// Steps until `frame` is recorded (or [`History::MAX_FRAMES`]).
    pub fn step_to(history: &mut Arc<Self>, frame: i32, scene: &Scene, eval: &mut EvaluatedScene) {
        while history.next() <= frame && history.frames.len() < Self::MAX_FRAMES {
            Self::step(history, scene, eval);
        }
    }
}

/// Whether anything in `scene` depends on earlier frames: a Delay effector,
/// a Delay or Decay layer in an effector's field list, Trails of paths.
#[must_use]
pub fn needs_history(scene: &Scene) -> bool {
    scene.iter().any(|(_, node)| match &node.data.kind {
        ObjectKind::Effector {
            effect: EffectorType::Delay(_),
            ..
        } => true,
        ObjectKind::Trails(trails) => trails.mode == TrailMode::Paths,
        kind => kind.fields().is_some_and(|list| {
            list.layers
                .iter()
                .any(|l| matches!(&l.source, grid4d_geom::field::LayerSource::Modifier(m) if m.remembers()))
        }),
    })
}
