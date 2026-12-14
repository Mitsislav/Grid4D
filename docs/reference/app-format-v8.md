# The .g4d format, version 8

Grid4D's own format, specified 2026-12-13 for step 19.1. See
[D52](../IMPLEMENTATION_PLAN.md#phase-19--sculpting-and-painting-v15)
and the [file format](../FILE_FORMAT.md).

## Purpose

Save sculpted detail and painted colours independently of the base mesh.
The version changes before artists can save the first new tag. Grid4D 1.4
will then warn about a newer file instead of silently losing edits.

## Contents

| Step | Addition | Default on opening an older scene |
|------|----------|-----------------------------------|
| 19.1 | Version number 8 in document.json, same zip entries as v7 | No change to the scene |
| 19.2 | Sculpt tag and `sculpt/<n>.bin` with one local f32 triplet per point | No tag |
| 19.3 | Sculpt levels (`levels`, one entry per level) and layers (`layers`, `active`, `base_enabled`, `strength`), `enabled`, `edit` / `view` / `render` | Level zero, Base layer at full strength |
| 19.5 | Shared masks per level, optional `masks` array pointing to `masks/<n>.bin` | All points free |
| 19.7 | Vertex Colour tag and colours/<n>.bin, material vertex_colour link | No tag, no multiplier |
| 19.8 | Stored Vertex Map weights retain their v7 meaning | Existing weights |

The [level-zero layout](../FILE_FORMAT.md#version-8-and-version-7) landed in 19.2. Use little-endian arrays in point order. Validate lengths
against the corresponding level or base, check multiplication and byte
limits before allocating, reject non-finite values and truncated entries.
Chunk boundaries, undo snapshots, derived meshes, brush presets and active
strokes stay out of the archive.

## Reading and writing

- grid4d-io writes v8 on every save. Its v8 module owns the current types.
  Until 1.5 ships, additions must be optional with defaults or new variants.
- Upgrade archived JSON one version at a time through v7, then call
  `v7::upgrade`. List new optional fields in `ADDED` to discard them
  from v7 input. List new enum values in `NEW_VALUES` to reject them
  even inside take overrides. The Sculpt type is the first new value.
- Plain JSON v1 and v2 keep their own readers. Reject a newer version
  with both the found version and the highest supported version.

## Acceptance criteria

- [x] The demo and full v8 fixtures match the writer entry by entry.
- [x] Both frozen v7 fixtures load as their original scenes, including
      the full fixture's simulation cache. Earlier fixtures still load.
- [x] Random v7 scenes including fields and history round-trip through v8.
- [x] Exercise damaged fixtures and seed the load fuzz target with v8.
- [x] Level-zero offsets round-trip. Invalid entries and tags labelled v7 fail.
- [ ] Each later step extends the full v8 fixture, upgrade lists, tests
      and file format together. Freeze v8 at release.
