# Paint weights

Step 19.8. Reviewed 2026-12-13 using
[Paint](https://help.maxon.net/c4d/en-us/Content/html/TOOLCAPAINT.html)
and [Paint options](https://help.maxon.net/c4d/en-us/Content/html/TOOLCAPAINT-MDATA_MAINGROUP.html).
See [Vertex Map](vertex-map.md) and [brush controls](sculpt-brushes.md).

## Purpose and settings

Paint the influence of a deformer or field on the object's own points.
Grid4D starts in Add mode with a target weight of 100% and the selected
stored Vertex Map. Values are scalar, clamped to 0–1 after each dab.

| Mode | Effect |
|------|--------|
| Add, Subtract | raise or lower the value by the weighted amount |
| Replace | interpolate toward the target by the dab influence |
| Smooth | interpolate toward the previous neighbourhood mean |
| Fill | set the selection to the target, or all points if empty |

## Behaviour and mapping

Paint uses the same spacing, pressure, falloff, stamp and symmetry as
colour strokes. If there is no map, start a stored one at zero on the
first effective edit. A field-driven map is read only here. Explain how
to select or make a stored map without destroying its field list.
Show the active values on the field preview ramp and refresh dependent
deformers and fields live. Higher sculpt levels must be baked to paint
their additional points.

Use chunked weights in grid4d-scene and one CommitLive undo entry per
stroke. Existing Vertex Map consumers and scripts read the edited values.
The v7 meaning of stored weights carries through to v8.

## Acceptance criteria

- [x] Repeated Add and Subtract saturate at 1 and 0.
- [x] Replace with 50% influence moves a zero weight halfway to the target.
- [x] A Bend responds during the stroke. Esc restores the map and shape.
- [x] Undo removes an automatically created map. Redo and save/load
      preserve each value. Field-made maps retain their original lists.
