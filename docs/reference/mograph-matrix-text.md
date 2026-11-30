# Matrix and Text Clones

> Sources (read 2026-11-29, Cinema 4D 2027 manual): the *Matrix Object*
> page (a Cloner's layouts making placements without geometry, used by a
> Cloner's Object mode) and the motion-graphics *Text* object's page
> (extruded text whose letters, words or lines are clones for effectors).
> Written in our own words — no copied text or images. **Text Clones** is
> our name (R8); **Matrix** is kept as the plain word for a placement.
>
> Covers implementation-plan step **18.6**.

## Matrix

### Purpose

The Cloner's layouts and effectors without any geometry: a set of
**placements** (matrices with clone data) that other objects use — a
Cloner's Object mode puts its clones on them, Copy From copies them, Look
At and Along Spline can aim at them. Cheap to draw and to change.

### Parameters

Everything a Cloner's Object tab has — Mode (Linear, Radial, Grid Array,
Object, Along Spline, On Surface, Honeycomb) and its settings, the
Effectors list — and:

| Name | Type | Default *(ours)* | Effect |
|------|------|------------------|--------|
| Show | Axes, Points, None | Axes | How the placements are drawn in the viewport (small RGB axes of Size; dots) |
| Size | cm | 10 cm | The axes' length |

### Behaviour

- A Matrix has no children of its own that it clones (children it has are
  ordinary objects, not hidden).
- **As a source:** a Cloner in Object mode linked to a Matrix puts one clone
  on each placement (in order), taking its colour and visibility; hidden
  placements make no clone. A Copy From effector reads its placements by
  number.
- Not rendered; framing uses its placements' bounds; it is drawn over the
  view (axes or dots) and picked in the Object Manager *(18.6: not by its
  axes in the view)*; *Filter ▸ Generator* covers it.
- **Order:** objects that use a Matrix read the placements it made in the
  same evaluation: Matrices are built before Cloners and Text Clones.
- **Make Editable / Current State to Object:** a Null with one Null child per
  visible placement, at its place (one undo step).
- **Dynamics:** none (a Matrix has no shape).

## Text Clones

### Purpose

A title whose **letters** (or **words**, or **lines**) are separate
extruded solids that effectors move one by one: a logo reveal where letters
fly in, a line of text that waves.

### Parameters

| Name | Type / range | Default *(ours)* | Effect |
|------|--------------|------------------|--------|
| Text, Height, Align, Spacing, Line Spacing | as the Text spline ([`object-text.md`](object-text.md)) | "Text", 100 cm, Left, 0, 0 | The outline |
| Depth | cm | 20 cm | The extrusion along −Z |
| Subdivision | 1 – 100 | 1 | Segments along the depth |
| Caps | Both, Front, Back, None | Both | Which ends are closed (caps with holes) |
| Clones are | Letters, Words, Lines, All | Letters | What becomes one clone |
| Effectors | a list | empty | As a Cloner's |

### Behaviour

- Each clone's **pivot** is the centre of its piece's outline bounds on the
  baseline *(ours: the bottom centre, so a scale grows letters from the
  line)*; effectors move, turn and scale each piece around it; colour,
  weight and visibility as for clones.
- A space makes no clone; numbering follows the text (letters left to right,
  line by line).
- Outlines from `grid4d-text`, solids from `surface::extrude`, so the
  pieces look exactly like an Extrude of a Text with the same settings.
- Rendered, picked (each piece by the object), framed; Make Editable gives
  a Null of one polygon object per piece (named `Text Clones.0`, … *(18.6:
  by number rather than by its letter)*), at its effected placement.
- **Settings:** the Text's (its plane XY, Reverse not used) and an
  Extrude's (direction, offset, subdivision, caps) settings, stored as
  those objects' are.
- Pieces are rebuilt only when the text or its settings change; effectors
  change only placements.

## Grid4D mapping

- Scene: `ObjectKind::Matrix { cloner, object, effectors, show: MatrixShow,
  size }` (sharing the Cloner's layouts) and `ObjectKind::TextClones {
  clones: TextClones { text, extrusion, pieces: TextPieces }, effectors }`;
  both in `ObjectKindTag::GENERATORS` (not `is_generator`);
  `ObjectKind::effector_list(_mut)`.
- `grid4d_text::text_letters` (each letter's contours, word, line);
  `grid4d_geom::cloner::Input::Placements`.
- Eval: `build_instances` builds Matrices first (their finals kept with
  colour, UV, visibility); a Cloner in Object mode on a Matrix takes its
  shown placements; a Text Clones' pieces (`text_clones.rs`: grouped
  letters, extruded about their pivot) are cached per object and settings,
  their meshes registered for drawing and picking, its instances owned by
  it (kind `TextClones`); `EvaluatedScene::matrix_placements`.
- UI: `viewport/clone_tools.rs::paint_matrices`; Make Editable and Current
  State through `current_state::clone_objects`.
- `.g4d` v7 kinds `matrix` (the Cloner's fields + `show`, `size`) and
  `text_clones` (`text` and `extrude` as those kinds, `pieces`,
  `effectors`); refused in v6.

## Acceptance criteria

- [x] A Cloner in Object mode on a Matrix of a 5 × 5 grid makes 25 clones
      at the grid's places; an effector on the Matrix moves them
      (`a_matrix_places_a_cloners_clones_and_text_clones_move_letter_by_letter`).
- [x] Text Clones of "AB C" with Letters makes three clones whose meshes
      match an Extrude of the same Text's letters (`text_clones::tests`).
- [x] An effector moves letters one after another (a Step effector in the
      same test; a field sweeping works through the shared effector code).
- [x] Make Editable of each gives the documented hierarchy (one undo step)
      (`make_editable_on_a_matrix_and_text_clones_gives_nulls_and_pieces`).
