# The `.g4d` format, version 7

> Sources: none outside Grid4D — this is our own file format. Decisions D24
> (one new version per release that adds document data) and D46 (version 7
> holds Phase 18's data) in [`IMPLEMENTATION_PLAN.md`](../IMPLEMENTATION_PLAN.md).
> Written 2026-11-29.
>
> Covers implementation-plan step **18.1**; steps 18.2 – 18.8 add their data
> to it as they arrive.

- **Frozen since 1.4 (2026-12-01).** What follows held during Phase 18.

## Purpose

Grid4D 1.4 keeps data that 1.3 could not: field objects and field lists,
the new effectors and motion-graphics objects, the Cloner's new modes,
Vertex Map and Clone Selection tags, deformers' field lists and maps, and
Point Offsets. Version 6 is frozen (Grid4D 1.3), so 1.4 writes **version
7**, opens every older file, and 1.3 refuses the new files with its existing
"newer version" message rather than losing what it does not understand.

## What version 7 is

- **The same container** as versions 3 – 6: a zip archive with
  `document.json`, `meshes/<n>.bin`, `simulation.bin`, `textures/<n>.<ext>`,
  with the same rules (fixed timestamps, little-endian, zip64 for large
  entries, no trusted sizes). Step 18.3 may add `weights/<n>.bin` (stored
  vertex maps) and step 18.3 `offsets/<n>.bin` (Point Offsets), each sized
  from `document.json` and checked like a mesh.
- **Version 6 plus additions.** Everything version 6 holds is written the
  same way in version 7; the header says `"version": 7`. What Phase 18
  adds, by step (planned; each step fills in its row and the exact names):

| Step | Addition | Where in the file |
|------|----------|-------------------|
| 18.1 | nothing yet but the version number | — |
| 18.2 | **field objects** (`type: "field"`, its `field` with a `type` of shape or source and a `remap`); **field lists** (`fields: [layers]`, each a field object by index, an inline field or a modifier, with `blend`, `opacity`, `enabled`); effectors' `fields` (done) | a new kind (refused in version 6); a new field on the effector kinds (dropped). A version 6 effector's `falloff` is **converted** to a list with one inline layer (Infinite: an empty list), so it acts as before |
| 18.3 | deformers' `fields` (on the object) and Vertex Map layers (`map`), done in 18.3a – b; the **Vertex Map** tag (`type: "vertex_map"`, stored weights or a field list); the **Picture** field source; **Point Offsets** (`point_offsets`, done in 18.3c) | fields on the deformer kinds (dropped from a version 6 file); a new tag type and kind (refused) |
| 18.4 | the Cloner's **Along Spline** and **Honeycomb** layouts and the Object layout's **Surface** distribution (`count`, `seed`); the **Clone Selection** tag (an effector's `map` layer names one); effectors' `weight`, `visibility` (done) | new layout values and a tag type (refused in version 6); fields on effectors (dropped) |
| 18.5 | the **Picture**, **Formula**, **Step**, **Time**, **Look At**, **Spacing**, **Volume**, **Along Spline**, **Copy From** effectors (`*_effector`, the shared settings in `effector`), done | new kinds (refused in version 6); links by index, written before their field objects |
| 18.6 | **Matrix** and **Text Clones** (`matrix`, `text_clones`), done | new kinds (refused) |
| 18.7 | **Fracture** (`fracture`; its inner material by index), done | a new kind (refused) |
| 18.8 | the **Delay** effector (`delay_effector`, `follow`), the **Delay** and **Decay** field layers (modifier types `delay`, `decay`), **Trails** (`trails`), done | new kinds and layer types (refused) |

New keyable parameters (a field's size, an effector's strength) are new
values of a track's parameter name; each is listed with its step.

- **Additive until 1.4 ships.** During Phase 18 version 7 grows only by
  optional fields left out while they have their default, and by new types
  and values. A document that uses none of Phase 18's features writes
  exactly what version 6 wrote, apart from the version number — with one
  planned exception: an effector's falloff is written as a field list from
  18.2 on (the old form is read, never written). When 1.4 is released
  version 7 is frozen like version 6: later data needs version 8.

## Reading older files

- **Version 6** is read by turning its `document.json` into version 7's (a
  change of the JSON, before the document is built), then reading it as
  version 7, by the shared mechanism (`upgrade.rs`) with `v6.rs`'s lists:
  - every **field** version 7 adds is **removed** from a version 6 file —
    at the document, render settings, materials, object kinds of a given
    type (on objects and in takes' overrides) and tags of a given type;
    Grid4D 1.3 ignored unknown fields, so the file means what it meant to
    1.3;
  - every **value** version 7 adds to a closed set (a new object or tag
    `type`, a layout, a parameter name) stays an **error** in a version 6
    file, as it was for 1.3 ("… is not part of format version 6");
  - where version 7 writes an old value in a new form (the effectors'
    falloffs), the conversion is part of the upgrade, written in `v6.rs`.
- **Versions 3, 4 and 5** are first upgraded to version 6 (unchanged since
  1.3), then to version 7 the same way. **Versions 1 and 2** (JSON) are
  read as before.
- Errors in an upgraded file read without a line and column (the JSON was
  already parsed).

## Writing

- Grid4D 1.4 always writes version 7. A document opened from version 6 or
  older and saved becomes version 7 (it no longer opens in 1.3; nothing
  tells the user beforehand, as for every earlier version change).
- Grid4D 1.3 opening a version 7 file shows its existing message: the file
  is from a newer Grid4D (version 7; it reads up to 6).

## Grid4D mapping

| Piece | Where |
|-------|-------|
| The current format (read and write) | `grid4d-io` `v7.rs` (version 6's module, moved and renamed) |
| Version 6, read only | `grid4d-io` `v6.rs`: `upgrade`, the lists `ADDED` and `NEW_VALUES`, `falloff_to_fields` (18.2, through `upgrade.rs::rewrite_kinds`) |
| Versions 5, 4, 3, read only | `v5.rs`, `v4.rs` (their lists, unchanged since 1.3), `v3.rs` |
| The upgrade mechanism | `upgrade.rs` (`Place`, `Added`, `NewValue`, `additions`), shared |
| Dispatch by version | `lib.rs` (`read_bytes`, `upgraded`: 3 → 4 → 5 → 6 → 7 as needed) |
| The specification | `docs/FILE_FORMAT.md` (version 7 current; what version 6 lacks) |
| Golden fixtures | `demo_v7.g4d`, `full_v7.g4d` (regenerated while version 7 grows); the version 6 ones frozen with 1.3, version 5's with 1.2, version 4's with 1.1, version 3's with 1.0 |

## Acceptance criteria

- [x] Grid4D writes `"version": 7`; the v7 golden fixtures pin the bytes.
- [x] Every version 6 fixture loads and, saved again, gives exactly what the
      same document gives when written now (version 6's meaning has not
      moved); the version 5, 4 and 3 fixtures still do too.
- [x] Random documents labelled version 6 (with Phase 17's data), 5, 4 and 3
      read the same (property tests).
- [x] Damaged and hostile files of every version are errors, never panics
      (`damaged.rs` reads every fixture; the fuzz target's seed corpus is
      the fixtures folder, which now holds version 7 and the frozen 6).
- [x] A version newer than 7 is refused with both version numbers.
- [x] Each later step lists its additions in `v6.rs` and `FILE_FORMAT.md`,
      extends `full_v7.g4d` and the property tests (18.2 – 18.8).
- [x] 18.2: every 1.3 effector's falloff, converted, gives exactly its old
      weight (`field::tests::a_1_3_falloff_converted_gives_exactly_its_weight`
      on every shape and soft edge; the JSON conversion in `v6.rs`'s tests,
      in objects and takes).
