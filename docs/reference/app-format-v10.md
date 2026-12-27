# The .g4d format, version 10

Grid4D's own format, specified 2026-12-26 for step 22.1. See
[Phase 22](../IMPLEMENTATION_PLAN.md#phase-22--characters-v18) and the
[file format](../FILE_FORMAT.md).

## Purpose

Hold what Phase 22 adds: skeletons, skins and their weights, shapes, IK and
constraints, motions. Grid4D 1.6 and 1.7 warn about a newer file instead of
losing it.

## Contents

| Step | Addition | Default on opening an older scene |
|------|----------|-----------------------------------|
| 22.1 | Version number 10 in document.json, same zip entries as v9 | No change to the scene |
| 22.2 | The object kind `joint` (see [object-joint.md](object-joint.md)) | No joints |
| 22.3 | The object kind `skin`, the tag `weights` and its entries `weights/<n>.bin` (see [deformer-skin.md](deformer-skin.md)) | No skin |
| 22.4 | `locked` on the joints of a `weights` tag (see [paint-joint-weights.md](paint-joint-weights.md)) | Not locked |
| 22.5 | The tags `ik` and `constraint`, `axis` and `strength` on `target`, track parameters for the tags' numbers (see [tag-ik.md](tag-ik.md), [tag-constraint.md](tag-constraint.md)) | None; Target tags aim as before |
| 22.6 | The object kind `morph`, its entries and a track parameter per shape | None |
| 22.7 | The document's table of motions, the tag that places clips | None |

22.1 – 22.5 are written so far. Each later step fixes its fields here and in
[FILE_FORMAT.md](../FILE_FORMAT.md) when it lands. The version is frozen when
Grid4D 1.8 is released; until then builds between releases may write files that
1.8 does not read.

## Reading and writing

- grid4d-io writes v10 on every save. `v10.rs` owns the current types.
- `v9.rs` is read-only. It lists new fields in `ADDED` (dropped from v9
  input, as Grid4D 1.7 ignored them) and new values in `NEW_VALUES`
  (refused, also inside takes).
- Older archives pass through every upgrade in turn. JSON v1 and v2 keep
  their own readers.
- The fixtures of versions 1 through 9 are never rewritten. Those of version 10
  are, until it is frozen.
- Binary entries give their sizes in document.json, and a reader checks them
  against the entry before it reserves memory.

## Acceptance criteria

- [x] The demo and full v10 fixtures match the writer entry by entry.
- [x] Both frozen v9 fixtures load as their original scenes.
- [x] Random documents labelled version 9 read the same.
- [ ] Every addition of the table round-trips, and a version 9 file that names a
      new value is refused.
- [ ] Frozen with Grid4D 1.8: the writer, the upgrade lists, the tests and the golden
      archives.
