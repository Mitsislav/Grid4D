# The Cloner 2: Along Spline, On Surface, Honeycomb, clone data, Clone Selection

> Sources: the Step effector's page (read 2026-11-29: how clones are
> numbered in a grid, on a mesh and on a spline); the pages of the
> reference's Cloner modes and its selection tag were not read for this
> spec. The modes below are described by what they do to placements, in our
> own words, with options of our own (marked *(ours)* where a choice was
> made). **Clone Selection** is our name (R8). The first Cloner spec is
> [`mograph-cloner.md`](mograph-cloner.md).
>
> Covers implementation-plan step **18.4**.

## Purpose

Lay clones **along a spline** (a row of lamps on a curve), **scatter them
over a surface** by area (pebbles on the ground), or in a **honeycomb**
(offset rows); give every clone **data** beside its placement that
effectors read and write (a colour, a weight, a visibility, a UV); and keep
a **set of clones** chosen by hand that effectors can be restricted to.

## New modes

| Mode | Parameters | Defaults *(ours)* | Placement |
|------|------------|-------------------|-----------|
| Along Spline | Spline (a link: a spline object or a curve generator such as a Spline Boolean), Distribution (Count, Step, Even), Count, Step, Offset (%), Start / End (%), Align (on / off), Up vector (Y) | Count, 10, 20 cm, 0 %, 0 % – 100 %, on | Count: clones at equal parameter steps between Start and End; Step: one every Step centimetres along the curve; Even: Count clones at equal **lengths**. Offset slides them all along (wrapping on closed splines, animatable). Align turns each clone's +Z along the curve with Y towards the up vector (parallel transport where the curve is vertical) |
| On Surface | Object (a link), Count, Seed | 100, 1 234 567 | Count points scattered over the object's surface by **area** (each triangle chosen by its share of the area, a point inside it uniformly), aligned to the surface normal; the same seed gives the same points |
| Honeycomb | Form (Rectangle, Circle), Columns × Rows, Width × Height (cm), Offset direction (Rows, Columns), Offset (%) | Rectangle, 5 × 5, 200 × 200 cm, Rows, 50 % | A grid in the Cloner's XZ plane whose every other row (or column) is shifted by Offset of a cell; Circle keeps only the cells inside the ellipse of Width × Height |

The Object mode keeps its Points and Polygon Centres distributions; On
Surface is its third one *(ours: a separate entry in the Mode menu for
clarity, and a Distribution choice in Object mode, the same code)*.
Splines and objects are read at the frame in the Cloner's space; a dangling
or empty link gives no clones. Counts are limited like the other modes
(`Cloner::MAX_COUNT` per row, 10 000 in all).

**Numbering:** Along Spline from the curve's start; On Surface in the order
the seed makes them; Honeycomb row by row from −X −Z.

## Clone data

Each clone carries, beside its matrix:

| Data | Range | Starts as | Read by |
|------|-------|-----------|---------|
| Colour | linear RGB | the child's display colour | the viewport, renders |
| Weight | 0 – 1 *(ours: clamped)* | 0 | effectors that "use weight"; Copy From |
| Visible | on / off | on | the viewport, picking, renders, Current State, simulation (hidden clones are no bodies) |
| UV | 0 – 1, 0 – 1 | its place in the layout (Linear / Along Spline: u along, v 0; Grid / Honeycomb: x and z across the grid; Radial: u around; Object / On Surface: the surface's UV at the clone) | Picture field and effector, formulas (`u`, `v`) |

Effectors may change weight and visibility (a **Weight** amount and a
**Visibility** threshold: a clone whose effect amount passes 50 % is hidden
or shown *(ours)*). Data lives in buffers each Cloner reuses frame to frame
(no allocation in steady state).

## Clone Selection tag

| Name | Type | Default | Effect |
|------|------|---------|--------|
| Name | text | "Clone Selection" | How effectors refer to it |
| Clones | a set of clone numbers | empty | The selected clones |

- Tags ▸ Clone Selection on a Cloner. With the tag selected, the viewport's
  **Clone Selection tool** *(ours: Tool ▸ Select Clones, no shortcut until
  verified)* picks clones by click and rectangle (Shift adds, Ctrl removes);
  each stroke is one undo step; the selected clones are outlined.
- An effector's **Selection** field names a Clone Selection tag of the
  Cloner it acts on: it changes only those clones (a missing tag: all).
- Numbers beyond the current count are kept but do nothing (the count may
  grow back).

## Behaviour

- Everything that reads clones (viewport, picking, framing, the path tracer,
  Make Editable, Current State to Object, export, Dynamics) sees the new
  modes, hidden clones left out.
- Changing a mode, a link, a count or a selection is one undo step; Offset
  and counts are animatable.

## Grid4D mapping

- `grid4d_geom::cloner`: `Layout::{AlongSpline(AlongSpline),
  Honeycomb(Honeycomb)}`, `Distribution::Surface { count, seed }`;
  `CloneData { color, weight, visible, uv }`.
- Eval: `build_instances` fills per-Cloner `CloneData` buffers; the spline
  link is resolved like a Follow Spline's (curve generators through
  `curve_source`); `EvaluatedInstance` gains `visible` and data.
- Scene: `Tag::CloneSelection { name, clones: BitSet }`; effectors gain
  `selection: Option<String>`.
- `.g4d` v7: new layout `type`s and the tag (refused in v6).

## Acceptance criteria

- [ ] Along Spline: Even spacing gives equal arc lengths (within 0.1 %); a
      closed spline's Offset wraps; Align keeps clones tangent.
- [ ] On Surface: the same seed gives the same clones; a plane twice as
      large gets twice as many clones per side as a half-size one (by area).
- [ ] Honeycomb: alternate rows shifted by the offset; Circle keeps only
      cells inside.
- [ ] A Plain effector restricted to a Clone Selection moves only its clones.
- [ ] Hidden clones are not drawn, picked, rendered or baked.
- [ ] 10 000 clones with data stay allocation-free in steady state.
