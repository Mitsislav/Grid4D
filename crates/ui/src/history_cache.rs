//! The history cache (step 18.8, `docs/reference/mograph-history.md`, D49):
//! the frames Delay effectors, Delay and Decay layers and Trails read,
//! stepped from the start frame a little each refresh, like the simulation
//! cache, and dropped when the document changes. Nothing is kept for a
//! document without time-dependent objects.

use std::{
    sync::Arc,
    time::{Duration, Instant},
};

use grid4d_eval::{EvaluatedScene, History};
use grid4d_scene::Document;

/// Stepping time per refresh.
const BUDGET: Duration = Duration::from_millis(8);

/// The editor's history (editor state).
#[derive(Debug, Default)]
pub struct HistoryCache {
    /// The document's revision, start frame and rate the frames were made
    /// for.
    key: Option<(u64, i32, u32)>,
    history: Option<Arc<History>>,
    /// The evaluation that steps it.
    stepper: EvaluatedScene,
    /// The revision last looked at, and whether it needs a history.
    checked: Option<(u64, bool)>,
}

impl HistoryCache {
    /// Brings the history towards `frame` within a refresh's budget (from
    /// the start when the document changed), with `pictures` for the
    /// evaluations. Returns `true` while there is more to do.
    pub fn advance(&mut self, doc: &Document, frame: i32, pictures: &grid4d_eval::Pictures) -> bool {
        // Looked for again only when the document changed.
        let revision = doc.scene.revision();
        if self.checked.is_none_or(|(at, _)| at != revision) {
            self.checked = Some((revision, grid4d_eval::needs_history(&doc.scene)));
        }
        if self.checked.is_some_and(|(_, needed)| !needed) {
            self.key = None;
            self.history = None;
            return false;
        }
        let key = (doc.scene.revision(), doc.time.start(), doc.time.fps());
        if self.key != Some(key) {
            self.key = Some(key);
            self.history = Some(Arc::new(History::new(doc.time.start())));
        }
        let Some(history) = &mut self.history else {
            return false;
        };
        self.stepper.set_pictures(pictures);
        self.stepper.set_fps(doc.time.fps());
        let began = Instant::now();
        while history.next() <= frame && began.elapsed() < BUDGET {
            History::step(history, &doc.scene, &mut self.stepper);
        }
        history.next() <= frame
    }

    /// The frames kept so far (none without time-dependent objects).
    #[must_use]
    pub fn history(&self) -> Option<Arc<History>> {
        self.history.clone()
    }

    /// The last frame kept, while short of `frame` (the status bar's
    /// progress); `None` when it is there.
    #[must_use]
    pub fn behind(&self, frame: i32) -> Option<(i32, i32)> {
        let history = self.history.as_ref()?;
        (history.next() <= frame).then(|| (history.next() - 1, frame))
    }
}

/// `doc`'s history up to `frame` (from its start frame; none without
/// time-dependent objects), for an evaluation of its own (Make Editable,
/// Current State to Object).
pub(crate) fn history_at(doc: &Document, frame: f64, pictures: &grid4d_eval::Pictures) -> Option<Arc<History>> {
    let mut history = None;
    stepped_to(
        &mut history,
        (&doc.scene, doc.time.start(), doc.time.fps()),
        pictures,
        frame as i32,
    )
}

/// A render's own history: `scene` stepped up to `frame` from the start
/// frame (the same frames the editor's gives, as stepping is
/// deterministic).
pub(crate) fn stepped_to(
    history: &mut Option<(Arc<History>, EvaluatedScene)>,
    (scene, start, fps): (&grid4d_scene::Scene, i32, u32),
    pictures: &grid4d_eval::Pictures,
    frame: i32,
) -> Option<Arc<History>> {
    if !grid4d_eval::needs_history(scene) {
        return None;
    }
    let (kept, stepper) = history.get_or_insert_with(|| (Arc::new(History::new(start)), EvaluatedScene::new()));
    stepper.set_pictures(pictures);
    stepper.set_fps(fps);
    // A frame before the steps so far: from the start again.
    if frame < kept.next() - 1 && kept.frame(frame).is_none() {
        *kept = Arc::new(History::new(start));
    }
    History::step_to(kept, frame.saturating_sub(1), scene, stepper);
    Some(Arc::clone(kept))
}

#[cfg(test)]
mod tests {
    #![allow(clippy::unwrap_used, reason = "test code")]

    use grid4d_scene::{Node, ObjectKindTag};

    use super::*;

    #[test]
    fn kept_only_when_needed_stepped_to_the_frame_and_dropped_on_a_change() {
        let mut doc = Document::new("history");
        let pictures = grid4d_eval::Pictures::default();
        let mut cache = HistoryCache::default();
        assert!(!cache.advance(&doc, 10, &pictures));
        assert!(cache.history().is_none(), "nothing time-dependent: nothing kept");
        let delay = doc
            .scene
            .insert(Node::new("Delay", ObjectKindTag::DelayEffector.default_kind()));
        while cache.advance(&doc, 10, &pictures) {}
        let history = cache.history().unwrap();
        assert!(history.frame(10).is_some() && cache.behind(10).is_none());
        // Unchanged: the same frames, nothing stepped again.
        cache.advance(&doc, 5, &pictures);
        assert!(Arc::ptr_eq(&history, &cache.history().unwrap()));
        // A change drops them.
        doc.scene.get_mut(delay).unwrap().data.name = "Later".to_owned();
        cache.advance(&doc, 0, &pictures);
        assert!(cache.history().unwrap().frame(5).is_none(), "from the start again");
        // A render's own history gives the same frames.
        let mut own = None;
        let stepped = stepped_to(&mut own, (&doc.scene, doc.time.start(), doc.time.fps()), &pictures, 10).unwrap();
        while cache.advance(&doc, 10, &pictures) {}
        assert_eq!(stepped.frame(9), cache.history().unwrap().frame(9));
    }
}
