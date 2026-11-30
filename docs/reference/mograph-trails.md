# Trails

> Sources (read 2026-11-29, Cinema 4D 2027 manual): the *Tracer* object's
> page (splines made from the paths of objects, clones or points, usable
> wherever a spline is — in a Sweep —, limited to the last frames, made
> editable into splines). Written in our own words — no copied text or
> images. **Trails** is our name (R8: the reference's name is its own).
>
> Covers implementation-plan step **18.8**; decision D49 (history),
> [`mograph-history.md`](mograph-history.md).

## Purpose

Draw the **paths** things have travelled — light trails behind flying
pieces, a signature written by a moving point — as curves that a Sweep
turns into tubes; or **join clones** in their order into one curve (a
necklace through a Cloner's clones).

## Parameters

| Name | Type / range | Default *(ours)* | Effect |
|------|--------------|------------------|--------|
| Objects | a list of objects | empty | What is traced (an object's origin; a Cloner's, Matrix's, Fracture's or Text Clones' clones: one trail per clone) |
| Mode | Paths, Connect | Paths | Paths: each traced thing's positions over time; Connect: one curve through all traced things at the current frame, in order |
| Last Frames Only | on / off | on | Paths: only the most recent frames (else from the start frame) |
| Frames | 1 – 1 000 | 30 | Last frames: how many |
| Step | 1 – 100 frames | 1 | Paths: a point every Step frames |
| Smooth | on / off | off | A Catmull-Rom curve through the points, four samples a span (else straight lines) |
| Close | on / off | off | Connect: the curve closes |

## Behaviour

- **A curve** (D45): it draws and picks as a curve; it renders only through
  what uses it (curves are not rendered). *(18.8: it is made after the
  clones, so generators — Sweep, Extrude, Loft — and Along Spline cannot
  take it live yet; Make Editable gives a spline they can.)*
- **Paths need history** (D49): positions of earlier frames come from the
  history cache, stepped from the start frame; scrubbing back recomputes
  from the start within the frame budget, with progress in the status bar
  (R11). A scene without Trails (or Delay layers / effectors) pays nothing.
- A traced thing that disappears (a hidden clone, a clone count that
  shrinks) ends its trail; one that appears starts one.
- **Make Editable / Current State:** an editable spline with one segment per
  trail (Linear), at the current frame.
- Settings undo and redo; the trail itself is not document data.

## Grid4D mapping

- Scene: `ObjectKind::Trails(Trails { objects, mode: TrailMode, last_frames,
  frames, step, smooth, close })` in `GENERATORS`.
- Eval: `evaluated::trails_pass` after the clones: the traced things'
  positions recorded (`HistoryFrame::traces`), the curve made from the
  recorded frames before and the current one, shown as the node's curve;
  Connect needs no history.
- `.g4d` v7 kind `trails` (refused in v6).

## Acceptance criteria

- [x] A sphere moving along a key path gives a trail through its positions
      at each frame; Last 10 frames keeps 10 points
      (`history_delays_clones_decays_values_and_draws_trails`).
- [ ] Trails of a Cloner's 5 clones give 5 segments (one per clone, by the
      same code); swept live with a circle (waits: see above).
- [x] Scrubbing gives the same curve as playing from the start (the frames
      come from the kept history).
- [ ] Connect through a Linear Cloner's clones (by the same code; no test
      of its own).
