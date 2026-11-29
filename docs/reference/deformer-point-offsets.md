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
| Space | Object, Deformed *(ours)* | Deformed | Object: offsets in the object's space; Deformed: each point's offset turns with the surface around it (a frame from its normal and first edge), so it follows when the deformers above change |
| Fields | a field list | empty | Weights the offsets per point |
| Vertex Map | a map's name | none | Weights the offsets per point |
| Reset | button | — | All offsets to 0 (one undo step) |

## Behaviour

- **Placement:** a child of the polygon object (or generator) it corrects,
  **last** among its deformers: it applies after the deformers listed
  before it. Created with Shift (as a child of the selection).
- **Editing:** with Point Offsets selected, Points mode on its parent shows
  and picks the parent's **deformed** points; moving them (gizmo, Tweak,
  soft selection) writes offsets, one undo step per drag. Other modelling
  tools are unavailable (their message says why).
- **Storage:** an offset per point of the parent's undeformed mesh (zero
  ones need nothing: stored sparse *(ours)*); points added or removed by
  editing the parent later are carried by `Rebuilt::carry`; a count that no
  longer matches drops the offsets beyond it.
- **Generators:** under a generator, its offsets apply to the generator's
  result (points numbered as the result); a change of the result's point
  count drops them (said in its note).
- Picks, renders, Make Editable, Current State and export see the corrected
  shape; switching it off shows the uncorrected one.

## Grid4D mapping

- Scene: `ObjectKind::PointOffsets(PointOffsets { strength, space, offsets:
  Arc<[(u32, Vec3)]>, fields, vertex_map })` in `DEFORMERS`.
- Eval: `Deformer::PointOffsets` at its place in the chain; Deformed space
  uses `grid4d_geom::normals` for the frames.
- UI: `PointEdit` gains a "deformed" target (the shown mesh's points, edits
  turned into offsets through the inverse of the frame).
- `.g4d` v7 kind `point_offsets` (offsets as a binary entry; refused in v6).

## Acceptance criteria

- [ ] A point moved by 10 cm on a bent cylinder stays 10 cm off the bent
      surface; changing the Bend's strength keeps it there (Deformed space).
- [ ] Strength 0 gives the uncorrected shape; Reset clears all.
- [ ] Undo restores the previous offsets exactly; saved and reopened, the
      offsets are bit-identical.
