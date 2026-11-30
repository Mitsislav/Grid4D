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
| Along Spline | Spline (the Cloner's object link: a spline object, a Text or a curve generator such as a Spline Boolean), Distribution (Count, Step, Even), Count, Step, Path Offset (%), Start / End (%), Align (on / off) | Count, 10, 20 cm, 0 %, 0 % – 100 %, on | Count: clones at equal parameter steps between Start and End (18.4: the sampled curve's points stand for the parameter); Step: one every Step centimetres along the curve; Even: Count clones at equal **lengths**. Path Offset slides them all along (wrapping on closed splines, left out past an open one's ends; animatable). Align turns each clone's +Z along the curve with Y towards the Cloner's +Y (the last clone's Y carried over where the curve runs along Y). The curve's first segment is used *(ours)* |
| Object ▸ Surface | Object (the link), Count, Seed | 100, 1 234 567 | Count points scattered over the object's surface by **area** (each triangle chosen by its share of the area, a point inside it uniformly), aligned to the triangle's normal; the same seed gives the same points |
| Honeycomb | Form (Rectangle, Circle), Columns × Rows, Width × Height (cm), Offset direction (Rows, Columns), Offset (%) | Rectangle, 5 × 5, 200 × 200 cm, Rows, 50 % | A grid in the Cloner's XZ plane whose every other row (or column) is shifted by Offset of a cell; Circle keeps only the cells inside the ellipse of Width × Height |

The Object mode keeps its Vertex and Polygon Center distributions; on the
surface by area is its third one, **Surface** *(ours: a Distribution
choice only, not a separate mode)*.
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

Effectors may change weight and visibility (a **Weight** amount added as
strongly as the effector works on the clone, the sum kept in 0 – 1, and a
**Visibility** of Unchanged, Hide or Show: a clone the effector works on
at more than 50 % is hidden or shown *(ours)*). Data lives in buffers each
Cloner reuses frame to frame (no allocation in steady state). *(18.4: the
colour, weight and UV stay in evaluation's buffers — the colour reaches the
instances as before, the UV the fields' formulas; weight and UV reach
effectors that read them with 18.5. The Picture field still projects by
position: a UV projection for clones comes with the Picture effector.)*

## Clone Selection tag

| Name | Type | Default | Effect |
|------|------|---------|--------|
| Name | text | "Clone Selection" | How effectors refer to it |
| Clones | a set of clone numbers | empty | The selected clones |

- Tags ▸ Clone Selection on a Cloner (a new one gets a name of its own:
  `Clone Selection.1`, …). With the tag selected, in Model mode, clicks
  and Rectangle Selection frames pick the Cloner's clones instead of
  objects *(ours: no separate tool)* (Shift adds, Ctrl removes, empty space
  clears); each click or frame is one undo step; the selected clones are
  ringed. The tag's Object tab shows the count and a Clear button.
- An effector is restricted through a **Clone Selection layer** of its
  field list *(ours, like the Vertex Map layer of 18.3: it blends with
  fields)*: the layer names a Clone Selection of the Cloner the effector
  acts on and is 1 on its clones, 0 elsewhere; a missing selection gives 1
  everywhere.
- Numbers beyond the current count are kept but do nothing (the count may
  grow back).

## Behaviour

- Everything that reads clones (viewport, picking, framing, the path tracer,
  Make Editable, Current State to Object, export, Dynamics) sees the new
  modes, hidden clones left out.
- Changing a mode, a link, a count or a selection is one undo step; Offset
  and counts are animatable.

## Grid4D mapping

- `grid4d_geom::cloner`: `Layout::{AlongSpline(AlongSpline { spread:
  Spread, .. }), Honeycomb(Honeycomb { form: Form, direction:
  OffsetDirection, .. })}`, `Distribution::Surface` with `Surface::{count,
  seed}`; `Cloner::placements(Input::{None, Surface, Curve}, &mut Scratch,
  out, uvs)` gives each clone's UV. `grid4d_geom::effector::{Effector::
  {weight, visibility}, Visibility}`; `field::Context::uvs` (`u`, `v`),
  `ResolvedSource::Selection(Arc<BitSet>)`.
- Eval: `build_instances` keeps `uvs`, `weight`, `visible` per clone;
  hidden clones make no `EvaluatedInstance` (so nothing downstream sees
  them); the spline is the evaluated node's cached curve (`curve_into`,
  `deform::path_of` when not shown); an effector's map layers become
  `Selection`s from the Cloner's tags.
- Scene: `Tag::CloneSelection(CloneSelection { name, clones:
  Arc<BitSet> })`, `Tags::clone_selection`. UI: `EditorCommand::SelectClones`,
  `viewport/clone_tools.rs`, `grid4d_render::pick_clone`.
- `.g4d` v7: layout `mode`s `along_spline`, `honeycomb`, distribution
  `surface` (+ `count`, `seed`), the tag `clone_selection` (ranges) —
  refused in v6; effectors' `weight`, `visibility` — dropped from v6.

## Acceptance criteria

- [x] Along Spline: Even spacing gives equal arc lengths; a closed
      spline's Offset wraps; Align keeps clones tangent
      (`along_spline_spreads_by_parameter_length_or_step`).
- [x] On Surface: the same seed gives the same clones; a square four times
      as large gets four times as many (by area, within 4 %)
      (`on_surface_scatters_by_area_and_repeats_by_seed`).
- [x] Honeycomb: alternate rows shifted by the offset; Circle keeps only
      cells inside.
- [x] A Plain effector restricted to a Clone Selection moves only its
      clones (`clones_follow_a_spline_and_effectors_pick_hide_and_read_uvs`).
- [x] Hidden clones are not drawn, picked, rendered or baked (they make no
      instances).
- [x] 10 000 clones with data stay allocation-free in steady state (the
      steady-frame test's clones now carry UVs, weights and visibility).
