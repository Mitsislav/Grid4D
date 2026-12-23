# The Dope Sheet

> Sources (read 2026-12-22): Cinema 4D S22 manual —
> [Keys Area](https://help.maxon.net/c4d/s22/us/html/10608.html) (keys in
> order of time; a parent's *master keys* stand for the keys below them at the
> same time and tell all / some / none selected apart; box selection, Ctrl
> toggles; dragging moves, Ctrl copies; Ctrl+click on a track adds a key, on a
> master track to every track below it),
> [Objects Area](https://help.maxon.net/c4d/s22/us/html/10606.html) (a
> foldable hierarchy of objects and tracks; picking an item selects its keys),
> [Timeline Ruler](https://help.maxon.net/c4d/s22/us/html/10607.html) (the
> *selection range* under the frame numbers: drag it to move the selected
> keys, its ends to scale them) and the
> [keyboard shortcuts](https://help.maxon.net/c4d/en-us/Content/html/Shortcuts.html)
> (Tab switches modes, H shows all, S the selection). Blender manual —
> [Dope Sheet](https://docs.blender.org/manual/en/latest/editors/dope_sheet/introduction.html)
> (an overview of the scene's keyframes; a bar between keys that hold a value)
> and [Editing F-Curves](https://docs.blender.org/manual/en/latest/editors/graph_editor/fcurves/editing.html)
> (paste puts the first copied key at the current frame, keeps the values and
> replaces only keys at the same frames; mirroring about the current frame).
> Written in our own words.
>
> Covers implementation-plan step **20.3** (decision D61). Keys and curves are
> [`animation-keys.md`](animation-keys.md); the timeline's key strip is
> [`animation-recording.md`](animation-recording.md); values and tangents are
> [`animation-fcurves.md`](animation-fcurves.md).

## Purpose

Timing a whole scene: every key of every object in one place, so several
objects can be started later, slowed down or repeated together. The F-Curve
editor answers *how* a value changes; the Dope Sheet answers *when* things
happen.

## Layout

A pane, **Dope Sheet**, beside the Timeline and the F-Curve editor.

- **Header**: *Selected Objects Only* (off: all animated objects); on the
  right how many keys are selected and their first and last frames — during a
  drag, how far they moved or how much they were scaled.
- **Rows**, in the Object Manager's order (an object whose layer is hidden in
  the managers is left out): first **All Objects**, then each animated object
  with its tracks under it, named and coloured as in the F-Curve editor. An
  object folds its tracks away.
- **Frame numbers** above the keys; under them the **selection range**: a bar
  from the first to the last selected key, with a grip at each end.
- **Keys**: a diamond per key. A row above the tracks (an object, All Objects)
  shows a mark at each frame where a track below it has a key; it is filled
  when all of those keys are selected and half-coloured when only some are.
  A thin bar joins two keys between which the value does not change.
- The current frame is a vertical line; frames outside the document's range
  are darker.

The shown frames are **shared with the Timeline** (editor state): zooming in
one zooms the other. By default both show the document's range.

## Behaviour

| Action | Result |
|--------|--------|
| Click a key | selects it alone (on an object's row: every key of the object at that frame); **Shift** adds, **Ctrl** toggles; on empty space clears |
| Drag on empty space | selects the keys in the box, over any rows (Shift adds, Ctrl toggles) |
| Click a track's name | selects all its keys (Shift adds, Ctrl toggles) |
| Click an object's name | the same for all its keys, and selects the object |
| Drag a key | moves all selected keys by whole frames; **Ctrl** held: copies them; **Esc** puts them back |
| Drag the selection range | moves the selected keys (Ctrl copies) |
| Drag a grip | scales the times of the selected keys about the other end; **Shift** held: about the time slider |
| **Ctrl+click** beside the keys of a row | adds a key there on the curve (an object's row: on all its tracks) |
| **Delete** after a click in the pane | deletes the selected keys |
| **Ctrl+C / Ctrl+V** | copies the selected keys / pastes them: the first one at the time slider, each on the object and value it came from |
| **Ctrl+A / Ctrl+Shift+A**, pointer over the pane | selects all shown keys / none |
| Wheel | scrolls the rows; Shift: sideways; **Ctrl**: zooms around the pointer; middle drag pans |
| **H / S**, pointer over the pane | shows all keys and the whole range / the selected keys |
| Click or drag on the frame numbers | sets the current frame |
| Right-click | Copy, Paste, Paste to Selected Objects · Scale about the Time Slider: Half, Double, Reverse · Interpolation, Tangents · Delete Keys · Expand / Collapse All, Frame All / Selected |

On the Timeline (one row, nothing to scroll) the wheel zooms, Shift+wheel and
a middle drag move sideways, and **H** or *Show Whole Range* (right-click)
shows the whole range again.

- Moved or scaled keys land on **whole frames** (scaled ones are rounded) and
  replace unselected keys of the same track there. Scaling so far that
  selected keys of a track meet leaves one of them.
- Scaling scales the manual tangents' lengths too, so the curve keeps its
  shape. **Reverse** mirrors the keys, their tangents and the interpolation
  between them about the time slider.
- **Paste to Selected Objects** (keys copied from one object) puts the keys on
  every selected object, on the values it has (a sphere has no Extrude
  offset). Pasting on a value without a track makes one. What was pasted is
  selected.
- Opening another document forgets the copied keys: they name its objects.
- Each gesture and menu command is **one undo step**, however many objects it
  changes.
- An object with a locked or hidden layer is edited like in the Object
  Manager; Protection guards placements, not keys (as on the timeline).

## Grid4D mapping

| Piece | Where |
|-------|-------|
| Scaling keys, adding one with its tangents | `grid4d-scene::anim` (`Curve::scale_keys`, `NodeData::insert_key`) |
| Retiming, copying, pasting | `ui/src/keys.rs` (`Retime`, `KeyClipboard`, `DopeOp`; one `SetData` per object) |
| Selection, clipboard, options | `EditorState::dope` (`DopeSheet`; keys in a `KeySet`, a hash set: thousands of keys stay quick) |
| Shown frames | `EditorState::time_view` (`ui/src/time_view.rs`), with the frame scale and ticks both panes draw |
| Menu commands, Delete, Paste | `EditorCommand::EditDopeKeys { op }`, one `commit` |
| Drags | written live, then `EditorCommand::CommitLiveAll` |
| Pane | `ui/src/panels/dope_sheet.rs`, `Pane::DopeSheet`; rows rebuilt only when the scene, the selection or the folding changes, and only those in view are drawn |

The file format is untouched: the curves are the only data.

Deliberate differences: rows for objects only, not a group per vector
(Position, Rotation); the key selection is the pane's own, not the F-Curve
editor's, which shows other objects' curves; no markers, no ripple editing, no
per-key colours; dragging whole tracks onto another object is *Paste to
Selected Objects*.

## Acceptance criteria

- [x] All animated objects are listed with their tracks and keys, whatever is
      selected; *Selected Objects Only* narrows the list.
- [x] Keys of several objects are selected together (mark, box, name, All
      Objects), moved, copied, scaled and deleted; each is one undo step that
      restores the exact previous state.
- [x] A mark tells all / some / none of its keys selected apart.
- [x] Scaling keeps a curve's shape; Reverse twice gives the curve back.
- [x] Paste puts the first key at the time slider, on the same objects or on
      the selected ones.
- [x] The Timeline and the Dope Sheet show the same frames after a zoom.
- [x] An idle pane does not touch the document.
