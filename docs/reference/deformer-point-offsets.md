# Point Offsets

> Sources: the reference's matching deformer page was not found in the
> manual's index (2026-11-29); this spec describes the idea — editing the
> points of an already deformed mesh, the edits kept as offsets — by what it
> does, with options of our own. **Point Offsets** is our name (R8,
> reviewed in 17.1). Written in our own words.
>
> Covers implementation-plan step **18.3** (moved from 17.9 under R5). The
> deformer stack is described in [`deformer-basics.md`](deformer-basics.md).

## Purpose

Fix up a deformed shape by hand — a bent pipe that bulges wrongly, a
wrapped label that pinches — without giving up the live deformers under it:
the user moves the points they **see**, and the deformer keeps the
difference as a per-point **offset** applied after the deformers before it.

## Parameters

| Name | Type / range | Default | Effect |
|------|--------------|---------|--------|
| Strength | % | 100 % | Scales the offsets (animatable) |
| Reset Offsets | button | — | All offsets to 0 (one undo step) |

*(18.3c: offsets are in the object's space; the Deformed space, which
turns each offset with the surface, and weighting the offsets by fields
wait for a later step.)*

## Behaviour

- **Placement:** a child of the polygon object (or generator) it corrects,
  **last** among its deformers: it applies after the deformers listed
  before it. Created with Shift (as a child of the selection).
- **Editing:** with a switched-on Point Offsets under it, Points mode on a
  polygon object shows and picks the **deformed** points (the object's
  component modes work on the deformed mesh: the same points and faces);
  moving them with the gizmo or Tweak (soft selection included) writes
  offsets, one undo step per drag on the deformer; the mesh is untouched.
  The other modelling tools still edit the mesh itself.
- **Storage:** an offset per point by number (dense; trailing points
  without one are not moved); they stay on their numbers when the parent
  is modelled later *(18.3c; carrying them through rebuilding operations
  can follow the Vertex Maps' way)*.
- **Generators:** offsets apply to polygon objects (a deformer under a
  generator's input works on that input's points).
- Picks, renders, Make Editable, Current State and export see the corrected
  shape; switching it off shows the uncorrected one.

## Grid4D mapping

- Scene: `ObjectKind::PointOffsets(PointOffsets { strength, offsets:
  Arc<[Vec3]> })` in `DEFORMERS`.
- Eval: `Deformer::PointOffsets` at its place in the chain, applied by its
  `Link` in the object's space; under one, `EvaluatedScene::polygon` gives
  the deformed mesh.
- UI: `modeling::point_offsets_of`; `PointEdit::offsets` (`Original::Offsets`:
  the shown mesh, the offsets and strength at the start, the deformer
  written — `PointEdit::written`); the gizmo's geometry takes the shown
  mesh (`ViewportPanel::offsets_shown`); Tweak the same.
- `.g4d` v7 kind `point_offsets` (offsets as JSON; refused in v6).

## Acceptance criteria

- [x] A point moved in Points mode becomes an offset of that point only;
      the mesh is untouched; the shown point moves with it; one undo step
      (`moving_points_under_point_offsets_writes_offsets`).
- [x] Offsets apply after the deformers before it, scaled by the strength
      (`point_offsets_move_points_after_the_other_deformers`).
- [ ] The Deformed space (an offset turning with a bent surface).
- [x] Saved and reopened, the offsets are bit-identical (golden v7).
