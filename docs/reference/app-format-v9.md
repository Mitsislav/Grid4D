# The .g4d format, version 9

Grid4D's own format, specified 2026-12-22 for step 20.1. See
[Phase 20](../IMPLEMENTATION_PLAN.md) and the [file format](../FILE_FORMAT.md).

## Purpose

Hold what Phase 20 adds: movies as a render's output, objects that follow a
path, and sound. Grid4D 1.5 warns about a newer file instead of losing it.

## Contents

| Step | Addition | Default on opening an older scene |
|------|----------|-----------------------------------|
| 20.1 | Version number 9 in document.json, same zip entries as v8 | No change to the scene |
| 20.2 | Render settings: `format` may be `mp4` or `mov`, and `movie_quality` (percent) | 75, left out while default |
| 20.4 | The tag type `along_path` and the track parameter `path_position` (see [tag-along-path.md](tag-along-path.md)) | No tag |
| 20.5 | `document.sound` and the archive entry `sound/0.<ext>` (see [animation-sound.md](animation-sound.md)) | No sound |

Version 9 is frozen with Grid4D 1.6 (2026-12-23): anything more needs a
version 10.

## Reading and writing

- grid4d-io writes v9 on every save. `v9.rs` owns the current types. Version 9
  and its two golden archives are frozen with Grid4D 1.6.
- `v8.rs` is read-only. It lists new fields in `ADDED` (dropped from v8
  input, as Grid4D 1.5 ignored them) and new values in `NEW_VALUES`
  (refused, also inside takes).
- Older archives pass through every upgrade in turn. JSON v1 and v2 keep
  their own readers.
- The fixtures of versions 1 through 9 are never rewritten.

## Acceptance criteria

- [x] The demo and full v9 fixtures match the writer entry by entry.
- [x] Both frozen v8 fixtures load as their original scenes.
- [x] Random documents labelled version 8 read the same. Movie formats
      labelled version 8 are refused, and a stray quality is dropped.
- [x] Along Path tags and their keys round-trip. Version 8 files that name
      them are refused.
- [x] A linked and an embedded sound round-trip. In a version 8 file it is
      dropped.
- [x] Frozen with Grid4D 1.6 on 2026-12-23: the writer, the upgrade lists, the
      tests and the golden archives.
