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
| Length | Whole, Last frames | Last frames | Paths: from the start frame, or only the most recent frames |
| Frames | 1 – 1 000 | 30 | Last frames: how many |
| Step | 1 – 100 frames | 1 | Paths: a point every Step frames |
| Interpolation | Linear, Smooth | Linear | The curve's kind (Smooth: a Catmull-Rom through the points, sampled like splines) |
| Close | on / off | off | Connect: the curve closes |

## Behaviour

- **A curve generator** (D45): Sweep, Extrude, Loft and the Along Spline
  modes take it as their spline; it draws and picks as a curve; it renders
  only through them (curves are not rendered).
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

- Scene: `ObjectKind::Trails(Trails { objects, mode, length, frames, step,
  interpolation, close })`, a curve generator like the Spline Boolean
  (`Options::Trails`, `Built::curve`).
- Eval: positions from `History` (editor state, [`mograph-history.md`](mograph-history.md)),
  fed through `EvaluatedScene::set_history`; Connect needs none.
- `.g4d` v7 kind `trails` (refused in v6).

## Acceptance criteria

- [ ] A sphere moving along a key path gives a trail through its positions
      at each frame; Last 10 frames keeps 10 points.
- [ ] Trails of a Cloner's 5 clones give 5 segments; Swept with a circle,
      tubes that render.
- [ ] Scrubbing from frame 90 to 10 and back to 90 gives the same curve as
      playing from the start.
- [ ] Connect through a Linear Cloner's clones is a polyline through their
      positions, in order.
