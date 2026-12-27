//! Recording and editing keys of the selected objects: Record (F9), the
//! timeline's key strip (select, move, delete) and jumping between keys
//! (see `docs/reference/animation-recording.md`), and the Dope Sheet's edits
//! of any objects' keys (see `docs/reference/animation-dope-sheet.md`). The
//! document edits are built here and committed by `commands::apply`, one undo
//! step each.

use std::{borrow::Cow, collections::HashSet};

use grid4d_scene::{
    Curve, Document, Interpolation, Key, NodeData, NodeId, Param, Scene, SceneEdit, Tag, TangentPreset, Track,
    scaled_frame,
};

use crate::{
    AnimationSettings, CurveKey, EditorState, FrameCurves, Selection,
    i18n::{tr, trf},
};

/// Where edits of what is shown land: the current (whole) frame, and whether
/// changes to animated parameters become keys there.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Keying {
    pub frame: f64,
    pub autokey: bool,
}

impl Keying {
    #[must_use]
    pub fn of(doc: &Document, editor: &EditorState) -> Self {
        Self {
            frame: f64::from(doc.time.frame()),
            autokey: editor.animation.autokey,
        }
    }
}

/// The name of `param`'s curve on an object with `data`: a Constraint's weight
/// says whose it is, since there are several.
#[must_use]
pub fn track_name<'a>(scene: &Scene, data: &'a NodeData, param: Param) -> Cow<'a, str> {
    if let Param::ConstraintWeight(tag, target) = param {
        let object = data.tags.iter().find_map(|t| match t {
            Tag::Constraint(c) if c.id == tag => c.targets.iter().find(|t| t.id == target)?.object,
            _ => None,
        });
        if let Some(node) = object.and_then(|id| scene.get(id)) {
            return Cow::Owned(trf("Weight of {0}", &[&node.data.name]));
        }
    }
    Cow::Borrowed(tr(data.param_label(param)))
}

/// Fills `out` with the frames that hold a key of any selected object, sorted,
/// each once.
pub fn key_frames(scene: &Scene, selection: &Selection, out: &mut Vec<f64>) {
    out.clear();
    for &id in selection.as_slice() {
        if let Some(node) = scene.get(id) {
            for track in &node.data.tracks {
                out.extend(track.curve.keys().iter().map(|k| k.frame));
            }
        }
    }
    out.sort_by(f64::total_cmp);
    out.dedup();
}

/// The nearest whole frame with a key of a selected object after (`forward`)
/// or before `current`.
#[must_use]
pub fn adjacent_key(scene: &Scene, selection: &Selection, current: i32, forward: bool) -> Option<i32> {
    let mut frames = Vec::new();
    key_frames(scene, selection, &mut frames);
    let whole = frames.into_iter().filter_map(whole_frame);
    if forward {
        whole.filter(|&f| f > current).min()
    } else {
        whole.filter(|&f| f < current).max()
    }
}

/// `frame` rounded to a whole frame, if it is within the `i32` range.
#[must_use]
pub fn whole_frame(frame: f64) -> Option<i32> {
    let rounded = frame.round();
    #[expect(clippy::cast_possible_truncation, reason = "checked to be within the i32 range")]
    let whole = (rounded >= f64::from(i32::MIN) && rounded <= f64::from(i32::MAX)).then_some(rounded as i32);
    whole
}

/// Record Active Objects: keys at frame `at` for the enabled channels of every
/// selected object, with the values shown at the current frame.
#[must_use]
pub fn record(doc: &Document, selection: &Selection, settings: &AnimationSettings, at: f64) -> Vec<SceneEdit> {
    let current = f64::from(doc.time.frame());
    let params = Param::TRANSFORM.into_iter().filter(|&p| settings.records(p));
    edit_selected(&doc.scene, selection, |data| data.record(params.clone(), current, at))
}

/// Removes the keys at `frames` from every selected object; parameters left
/// without keys keep the values shown at the current frame.
#[must_use]
pub fn delete(doc: &Document, selection: &Selection, frames: &[f64]) -> Vec<SceneEdit> {
    let current = f64::from(doc.time.frame());
    edit_selected(&doc.scene, selection, |data| {
        data.remove_keys(|_, f| frames.contains(&f), current);
    })
}

/// Moves the keys at `frames` of every selected object by `by` frames.
#[must_use]
pub fn shift(doc: &Document, selection: &Selection, frames: &[f64], by: f64) -> Vec<SceneEdit> {
    edit_selected(&doc.scene, selection, |data| {
        data.move_keys(|f| frames.contains(&f), by)
    })
}

/// What the F-Curve editor's menu and Delete do to the selected keys.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum CurveOp {
    Delete,
    Interpolation(Interpolation),
    Tangents(TangentPreset),
}

impl CurveOp {
    /// The undo label.
    #[must_use]
    pub const fn label(self) -> &'static str {
        match self {
            Self::Delete => "Delete Keys",
            Self::Interpolation(_) => "Set Interpolation",
            Self::Tangents(_) => "Set Tangents",
        }
    }
}

/// `op` applied to `keys`: one `SetData` edit per object that changes.
/// Parameters left without keys keep the values shown at the current frame.
#[must_use]
pub fn curve_edits(doc: &Document, keys: &KeySet, op: CurveOp) -> Vec<SceneEdit> {
    let current = f64::from(doc.time.frame());
    edit_nodes(&doc.scene, &keys.nodes(), |id, data| {
        if op == CurveOp::Delete {
            data.remove_keys(|param, frame| keys.contains(id, param, frame), current);
            return;
        }
        for Track { param, curve } in &mut data.tracks {
            let frames: Vec<f64> = selected_keys(curve, id, *param, keys).map(|k| k.frame).collect();
            for frame in frames {
                match op {
                    CurveOp::Interpolation(interpolation) => curve.set_interpolation(frame, interpolation),
                    CurveOp::Tangents(preset) => curve.apply_tangent_preset(frame, preset),
                    CurveOp::Delete => false,
                };
            }
        }
    })
}

/// A set of keys of any objects. Hashed: the Dope Sheet asks for thousands of
/// keys whether they are selected.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct KeySet {
    /// Frames by their bits, as [`Curve`] tells keys apart.
    keys: HashSet<(NodeId, Param, u64)>,
}

impl KeySet {
    #[must_use]
    pub fn len(&self) -> usize {
        self.keys.len()
    }

    #[must_use]
    pub fn is_empty(&self) -> bool {
        self.keys.is_empty()
    }

    pub fn clear(&mut self) {
        self.keys.clear();
    }

    #[must_use]
    pub fn contains(&self, node: NodeId, param: Param, frame: f64) -> bool {
        self.keys.contains(&(node, param, frame.to_bits()))
    }

    pub fn insert(&mut self, key: CurveKey) {
        self.keys.insert((key.node, key.param, key.frame.to_bits()));
    }

    pub fn remove(&mut self, key: CurveKey) {
        self.keys.remove(&(key.node, key.param, key.frame.to_bits()));
    }

    /// Keeps the keys `keep` accepts.
    pub fn retain(&mut self, mut keep: impl FnMut(CurveKey) -> bool) {
        self.keys.retain(|&(node, param, frame)| {
            keep(CurveKey {
                node,
                param,
                frame: f64::from_bits(frame),
            })
        });
    }

    /// In no particular order.
    pub fn iter(&self) -> impl Iterator<Item = CurveKey> + '_ {
        self.keys.iter().map(|&(node, param, frame)| CurveKey {
            node,
            param,
            frame: f64::from_bits(frame),
        })
    }

    /// The objects the keys belong to, each once, in no particular order.
    #[must_use]
    pub fn nodes(&self) -> Vec<NodeId> {
        let nodes: HashSet<NodeId> = self.keys.iter().map(|k| k.0).collect();
        nodes.into_iter().collect()
    }

    /// The first and the last frame.
    #[must_use]
    pub fn span(&self) -> Option<(f64, f64)> {
        self.keys.iter().map(|k| f64::from_bits(k.2)).fold(None, |span, f| {
            Some(span.map_or((f, f), |(first, last): (f64, f64)| (first.min(f), last.max(f))))
        })
    }
}

impl FromIterator<CurveKey> for KeySet {
    fn from_iter<I: IntoIterator<Item = CurveKey>>(keys: I) -> Self {
        let mut set = Self::default();
        for key in keys {
            set.insert(key);
        }
        set
    }
}

/// `node`'s animated parameters in the order the F-Curve editor and the Dope
/// Sheet list them: the transform first, then the object's own in Attribute
/// Manager order, then any others it has tracks for.
#[must_use]
pub fn track_order(data: &NodeData) -> Vec<Param> {
    let mut order: Vec<Param> = Param::TRANSFORM
        .into_iter()
        .chain(data.kind.params().into_iter().map(Param::Object))
        .filter(|&param| data.tracks.iter().any(|t| t.param == param))
        .collect();
    for track in &data.tracks {
        if !order.contains(&track.param) {
            order.push(track.param);
        }
    }
    order
}

/// The curve of `node`'s `param`, if it is animated.
#[must_use]
pub fn curve_of(doc: &Document, node: NodeId, param: Param) -> Option<&Curve> {
    doc.scene
        .get(node)?
        .data
        .tracks
        .iter()
        .find(|t| t.param == param)
        .map(|t| &t.curve)
}

/// `true` if there is still such a key.
#[must_use]
pub fn key_exists(doc: &Document, key: CurveKey) -> bool {
    curve_of(doc, key.node, key.param).is_some_and(|c| c.key_at(key.frame).is_some())
}

/// The keys of `curve` (`node`'s `param`) that are in `keys`.
fn selected_keys<'a>(
    curve: &'a Curve,
    node: NodeId,
    param: Param,
    keys: &'a KeySet,
) -> impl Iterator<Item = &'a Key> + 'a {
    curve.keys().iter().filter(move |k| keys.contains(node, param, k.frame))
}

/// A change of keys' times.
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Retime {
    /// By whole frames; `copy` leaves the keys where they are too.
    Move { by: f64, copy: bool },
    /// About `pivot`, to whole frames; a negative `factor` reverses.
    Scale { pivot: f64, factor: f64 },
}

impl Retime {
    /// Where a key at `frame` lands.
    #[must_use]
    pub fn frame(self, frame: f64) -> f64 {
        match self {
            Self::Move { by, .. } => frame + by,
            Self::Scale { pivot, factor } => scaled_frame(frame, pivot, factor),
        }
    }

    /// `true` if it changes nothing.
    #[must_use]
    pub fn is_nothing(self) -> bool {
        match self {
            Self::Move { by, .. } => by == 0.0,
            Self::Scale { factor, .. } => factor == 1.0,
        }
    }

    /// The undo label.
    #[must_use]
    pub const fn label(self) -> &'static str {
        match self {
            Self::Move { copy: false, .. } => "Move Keys",
            Self::Move { copy: true, .. } => "Copy Keys",
            Self::Scale { .. } => "Scale Keys",
        }
    }

    /// Retimes `node`'s `keys` in its `tracks`.
    pub fn apply(self, node: NodeId, tracks: &mut [Track], keys: &KeySet) {
        if self.is_nothing() {
            return;
        }
        for Track { param, curve } in tracks {
            let selected = |frame: f64| keys.contains(node, *param, frame);
            match self {
                Self::Move { by, copy: false } => curve.move_keys(selected, by),
                Self::Move { by, copy: true } => {
                    let copies: Vec<Key> = selected_keys(curve, node, *param, keys).copied().collect();
                    for key in copies {
                        curve.set_key(Key {
                            frame: key.frame + by,
                            ..key
                        });
                    }
                }
                Self::Scale { pivot, factor } => curve.scale_keys(selected, pivot, factor),
            }
        }
    }

    /// `keys` where they land.
    #[must_use]
    pub fn moved(self, keys: &KeySet) -> KeySet {
        if self.is_nothing() {
            return keys.clone();
        }
        keys.iter()
            .map(|key| CurveKey {
                frame: self.frame(key.frame),
                ..key
            })
            .collect()
    }
}

/// Keys copied in the Dope Sheet: whose, on which parameter, as they were.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct KeyClipboard {
    keys: Vec<(NodeId, Param, Key)>,
}

impl KeyClipboard {
    /// Copies of the keys `selected` in the document.
    #[must_use]
    pub fn copy(doc: &Document, selected: &KeySet) -> Self {
        let mut keys = Vec::with_capacity(selected.len());
        for node in selected.nodes() {
            let Some(found) = doc.scene.get(node) else { continue };
            for track in &found.data.tracks {
                keys.extend(selected_keys(&track.curve, node, track.param, selected).map(|&k| (node, track.param, k)));
            }
        }
        Self { keys }
    }

    #[must_use]
    pub fn len(&self) -> usize {
        self.keys.len()
    }

    #[must_use]
    pub fn is_empty(&self) -> bool {
        self.keys.is_empty()
    }

    /// The object the keys came from, if it is one alone.
    #[must_use]
    pub fn single_source(&self) -> Option<NodeId> {
        let first = self.keys.first()?.0;
        self.keys.iter().all(|k| k.0 == first).then_some(first)
    }
}

/// The Dope Sheet's state that other parts of the editor act on. Editor state.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct DopeSheet {
    /// Selected keys, of any objects.
    pub keys: KeySet,
    /// What Ctrl+C copied.
    pub clipboard: KeyClipboard,
    /// List the selected objects only.
    pub only_selected: bool,
    /// The last click was in the pane: Delete removes keys.
    pub focused: bool,
    /// A framing request from the keyboard.
    pub frame: Option<FrameCurves>,
    /// A request from the keyboard: select all shown keys (`true`) or none.
    pub select_all: Option<bool>,
}

/// What the Dope Sheet's menu, Delete and Paste do.
#[derive(Clone, Debug, PartialEq)]
pub enum DopeOp {
    /// To the selected keys.
    Curve(CurveOp),
    /// Scales the selected keys' times about the time slider.
    Scale { factor: f64 },
    /// The copied keys, the first at the time slider: on the objects they came
    /// from, or (keys of one object) on every selected object.
    Paste { onto_selected: bool },
    /// Keys on these curves at `frame`, without changing their values.
    Add { tracks: Vec<(NodeId, Param)>, frame: f64 },
}

impl DopeOp {
    /// The undo label.
    #[must_use]
    pub const fn label(&self) -> &'static str {
        match self {
            Self::Curve(op) => op.label(),
            Self::Scale { .. } => "Scale Keys",
            Self::Paste { .. } => "Paste Keys",
            Self::Add { .. } => "Add Key",
        }
    }
}

/// `op` on the document: one `SetData` edit per object that changes, and the
/// keys selected afterwards.
#[must_use]
pub fn dope_edits(doc: &Document, selection: &Selection, dope: &DopeSheet, op: &DopeOp) -> (Vec<SceneEdit>, KeySet) {
    let current = f64::from(doc.time.frame());
    let scene = &doc.scene;
    match op {
        DopeOp::Curve(op) => {
            let after = match op {
                CurveOp::Delete => KeySet::default(),
                CurveOp::Interpolation(_) | CurveOp::Tangents(_) => dope.keys.clone(),
            };
            (curve_edits(doc, &dope.keys, *op), after)
        }
        DopeOp::Scale { factor } => {
            let scale = Retime::Scale {
                pivot: current,
                factor: *factor,
            };
            let edits = edit_nodes(scene, &dope.keys.nodes(), |id, data| {
                scale.apply(id, &mut data.tracks, &dope.keys);
            });
            (edits, scale.moved(&dope.keys))
        }
        DopeOp::Paste { onto_selected } => {
            let copied = &dope.clipboard;
            let first = copied.keys.iter().map(|k| k.2.frame).fold(f64::INFINITY, f64::min);
            // Whole frames stay whole: the time slider is on one.
            let by = current - first;
            let source = copied.single_source();
            let targets = match (onto_selected, source) {
                (true, Some(_)) => selection.as_slice().to_vec(),
                (true, None) => Vec::new(),
                (false, _) => {
                    let mut own: Vec<NodeId> = Vec::new();
                    for key in &copied.keys {
                        // Copied object by object.
                        if own.last() != Some(&key.0) {
                            own.push(key.0);
                        }
                    }
                    own
                }
            };
            let mut pasted = KeySet::default();
            let edits = edit_nodes(scene, &targets, |id, data| {
                for &(node, param, key) in &copied.keys {
                    if (node == id || *onto_selected) && data.has_param(param) {
                        let frame = key.frame + by;
                        data.insert_key(param, Key { frame, ..key });
                        pasted.insert(CurveKey { node: id, param, frame });
                    }
                }
            });
            (edits, pasted)
        }
        DopeOp::Add { tracks, frame } => {
            let mut nodes: Vec<NodeId> = tracks.iter().map(|t| t.0).collect();
            nodes.dedup();
            let wanted: HashSet<(NodeId, Param)> = tracks.iter().copied().collect();
            let edits = edit_nodes(scene, &nodes, |id, data| {
                for track in &mut data.tracks {
                    if wanted.contains(&(id, track.param))
                        && track.curve.key_at(*frame).is_none()
                        && let Some(value) = track.curve.value_at(*frame)
                    {
                        track.curve.set_key(Key::new(*frame, value));
                    }
                }
            });
            let added = tracks.iter().map(|&(node, param)| CurveKey {
                node,
                param,
                frame: *frame,
            });
            (edits, added.collect())
        }
    }
}

/// A `SetData` edit for each of `nodes` that `change` actually changes.
fn edit_nodes(scene: &Scene, nodes: &[NodeId], mut change: impl FnMut(NodeId, &mut NodeData)) -> Vec<SceneEdit> {
    nodes
        .iter()
        .filter_map(|&id| {
            let before = &scene.get(id)?.data;
            let mut data = before.clone();
            change(id, &mut data);
            (data != *before).then_some(SceneEdit::SetData { id, data })
        })
        .collect()
}

/// A `SetData` edit for every selected object that `change` actually changes.
fn edit_selected(scene: &Scene, selection: &Selection, mut change: impl FnMut(&mut NodeData)) -> Vec<SceneEdit> {
    edit_nodes(scene, selection.as_slice(), |_, data| change(data))
}

#[cfg(test)]
mod tests {
    use grid4d_scene::{Axis, Curve, Key, Node, ObjectKind, Track};

    use super::*;

    fn animated_doc() -> (Document, NodeId, NodeId) {
        let mut doc = Document::default();
        let mut a = Node::new("a", ObjectKind::Null);
        a.data.tracks.push(Track {
            param: Param::Position(Axis::X),
            curve: Curve::from_keys([Key::new(0.0, 0.0), Key::new(10.0, 100.0)]),
        });
        let mut b = Node::new("b", ObjectKind::Null);
        b.data.tracks.push(Track {
            param: Param::Scale(Axis::Y),
            curve: Curve::from_keys([Key::new(5.0, 2.0), Key::new(10.0, 3.0)]),
        });
        let (a, b) = (doc.scene.insert(a), doc.scene.insert(b));
        (doc, a, b)
    }

    #[test]
    fn key_frames_merge_the_selected_objects() {
        let (doc, a, b) = animated_doc();
        let mut selection = Selection::default();
        selection.set_all([a, b]);
        let mut frames = Vec::new();
        key_frames(&doc.scene, &selection, &mut frames);
        assert_eq!(frames, [0.0, 5.0, 10.0]);
        selection.set_single(b);
        key_frames(&doc.scene, &selection, &mut frames);
        assert_eq!(frames, [5.0, 10.0], "only the selected objects' keys");
        assert_eq!(adjacent_key(&doc.scene, &selection, 5, true), Some(10));
        assert_eq!(adjacent_key(&doc.scene, &selection, 5, false), None);
        assert_eq!(adjacent_key(&doc.scene, &selection, 7, false), Some(5));
    }

    const PX: Param = Param::Position(Axis::X);
    const SY: Param = Param::Scale(Axis::Y);

    fn frames(doc: &Document, node: NodeId, param: Param) -> Vec<f64> {
        curve_of(doc, node, param).map_or(Vec::new(), |c| c.keys().iter().map(|k| k.frame).collect())
    }

    /// Runs `op` with everything of `a` and `b` selected.
    fn run(doc: &mut Document, selection: &Selection, dope: &mut DopeSheet, op: &DopeOp) -> usize {
        let (edits, keys) = dope_edits(doc, selection, dope, op);
        let changed = edits.len();
        for edit in edits {
            doc.apply(edit).unwrap();
        }
        dope.keys = keys;
        changed
    }

    fn all_keys(doc: &Document) -> KeySet {
        doc.scene
            .iter()
            .flat_map(|(node, n)| {
                n.data.tracks.iter().flat_map(move |t| {
                    t.curve.keys().iter().map(move |k| CurveKey {
                        node,
                        param: t.param,
                        frame: k.frame,
                    })
                })
            })
            .collect()
    }

    #[test]
    fn keys_of_several_objects_move_copy_and_scale_together() {
        let (doc, a, b) = animated_doc();
        let keys = all_keys(&doc);
        assert_eq!((keys.len(), keys.span()), (4, Some((0.0, 10.0))));
        let after = |retime: Retime| {
            let mut doc = doc.clone();
            for id in [a, b] {
                retime.apply(id, &mut doc.scene.get_mut(id).unwrap().data.tracks, &keys);
            }
            let missing = retime.moved(&keys).iter().filter(|&k| !key_exists(&doc, k)).count();
            assert_eq!(missing, 0, "the selection follows the keys: {retime:?}");
            (frames(&doc, a, PX), frames(&doc, b, SY))
        };
        assert_eq!(
            after(Retime::Move { by: 3.0, copy: false }),
            (vec![3.0, 13.0], vec![8.0, 13.0])
        );
        assert_eq!(
            after(Retime::Move { by: 10.0, copy: true }),
            (vec![0.0, 10.0, 20.0], vec![5.0, 10.0, 15.0, 20.0])
        );
        let scale = Retime::Scale {
            pivot: 0.0,
            factor: 1.5,
        };
        assert_eq!(after(scale), (vec![0.0, 15.0], vec![8.0, 15.0]));
        let nothing = Retime::Move { by: 0.0, copy: true };
        assert_eq!(after(nothing), (vec![0.0, 10.0], vec![5.0, 10.0]));
    }

    #[test]
    fn copied_keys_are_pasted_at_the_time_slider() {
        let (mut doc, a, b) = animated_doc();
        let mut dope = DopeSheet {
            keys: all_keys(&doc),
            ..DopeSheet::default()
        };
        dope.clipboard = KeyClipboard::copy(&doc, &dope.keys);
        assert_eq!((dope.clipboard.len(), dope.clipboard.single_source()), (4, None));
        let none = Selection::default();
        doc.time.set_frame(30);
        let paste = DopeOp::Paste { onto_selected: false };
        assert_eq!(run(&mut doc, &none, &mut dope, &paste), 2, "both objects");
        assert_eq!(frames(&doc, a, PX), [0.0, 10.0, 30.0, 40.0]);
        assert_eq!(frames(&doc, b, SY), [5.0, 10.0, 35.0, 40.0], "the same spacing");
        assert_eq!(dope.keys.span(), Some((30.0, 40.0)), "what was pasted is selected");

        // One object's keys onto the others: a track is made where there is none.
        let own = |k: &CurveKey| k.node == a && k.frame < 20.0;
        dope.clipboard = KeyClipboard::copy(&doc, &all_keys(&doc).iter().filter(own).collect());
        assert_eq!(dope.clipboard.single_source(), Some(a));
        let mut selection = Selection::default();
        selection.set_single(b);
        doc.time.set_frame(2);
        let paste = DopeOp::Paste { onto_selected: true };
        assert_eq!(run(&mut doc, &selection, &mut dope, &paste), 1);
        assert_eq!(frames(&doc, b, PX), [2.0, 12.0]);
        assert_eq!(frames(&doc, a, PX), [0.0, 10.0, 30.0, 40.0], "the source stays");
    }

    #[test]
    fn numbers_an_object_does_not_have_are_not_pasted() {
        use grid4d_scene::{ObjectKindTag, ObjectParam};
        let (mut doc, a, _) = animated_doc();
        let radius = Param::Object(ObjectParam::Radius);
        let mut sphere = Node::new("s", ObjectKindTag::Sphere.default_kind());
        sphere.data.insert_key(radius, Key::new(0.0, 5.0));
        let sphere = doc.scene.insert(sphere);
        let key = CurveKey {
            node: sphere,
            param: radius,
            frame: 0.0,
        };
        let mut dope = DopeSheet {
            clipboard: KeyClipboard::copy(&doc, &[key].into_iter().collect()),
            ..DopeSheet::default()
        };
        let mut selection = Selection::default();
        selection.set_single(a);
        let paste = DopeOp::Paste { onto_selected: true };
        assert_eq!(run(&mut doc, &selection, &mut dope, &paste), 0, "a Null has no radius");
        assert!(dope.keys.is_empty());
    }

    #[test]
    fn dope_sheet_edits_add_reverse_and_delete() {
        let (mut doc, a, b) = animated_doc();
        let start = doc.scene.get(a).unwrap().data.tracks[0].curve.clone();
        let none = Selection::default();
        let mut dope = DopeSheet::default();
        let add = DopeOp::Add {
            tracks: vec![(a, PX), (b, SY)],
            frame: 7.0,
        };
        assert_eq!(run(&mut doc, &none, &mut dope, &add), 2);
        assert_eq!(frames(&doc, a, PX), [0.0, 7.0, 10.0]);
        assert_eq!(
            curve_of(&doc, a, PX).unwrap().key_at(7.0).map(|k| k.value),
            start.value_at(7.0),
            "on the curve"
        );
        assert_eq!(dope.keys.len(), 2, "the new keys are selected");
        let delete = DopeOp::Curve(CurveOp::Delete);
        assert_eq!(run(&mut doc, &none, &mut dope, &delete), 2);
        assert_eq!(curve_of(&doc, a, PX), Some(&start));

        doc.time.set_frame(10);
        dope.keys = all_keys(&doc);
        assert_eq!(run(&mut doc, &none, &mut dope, &DopeOp::Scale { factor: -1.0 }), 2);
        assert_eq!(frames(&doc, a, PX), [10.0, 20.0], "about the time slider");
        assert_eq!(frames(&doc, b, SY), [10.0, 15.0]);
        assert!(dope.keys.iter().all(|k| key_exists(&doc, k)));
    }

    #[test]
    fn recording_follows_the_channel_toggles() {
        let (mut doc, a, _) = animated_doc();
        doc.time.set_frame(4);
        let mut selection = Selection::default();
        selection.set_single(a);
        let settings = AnimationSettings {
            scale: false,
            rotation: false,
            ..AnimationSettings::default()
        };
        let edits = record(&doc, &selection, &settings, 20.0);
        let [SceneEdit::SetData { data, .. }] = edits.as_slice() else {
            panic!("one edit");
        };
        assert_eq!(data.tracks.len(), 3, "position X, Y, Z");
        let x = data
            .tracks
            .iter()
            .find(|t| t.param == Param::Position(Axis::X))
            .unwrap();
        assert_eq!(x.curve.keys().len(), 3);
        assert_eq!(
            x.curve.key_at(20.0).map(|k| k.value),
            doc.scene.get(a).unwrap().data.tracks[0].curve.value_at(4.0),
            "the value shown at the current frame, written at the target frame"
        );
        assert!(record(&doc, &Selection::default(), &settings, 0.0).is_empty());
    }
}
