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
- Not rendered; framing and picking use its placements' bounds (picked like
  a deformer's box, by its axes); *Filter ▸ Generator* covers it.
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
  a Null of one polygon object per piece (named by its letter, word or
  line), at its effected placement.
- Pieces are rebuilt only when the text or its settings change; effectors
  change only placements.

## Grid4D mapping

- Scene: `ObjectKind::Matrix { cloner, object, effectors, show, size }`
  (sharing the Cloner's layouts) and `ObjectKind::TextClones(TextClones)`;
  both in `ObjectKindTag::GENERATORS`.
- Eval: `build_instances` builds Matrix placements first (sources for
  others); a Text Clones' pieces are cached meshes (one `MeshHandle` each),
  its instances owned by it.
- `.g4d` v7 kinds `matrix`, `text_clones` (refused in v6).

## Acceptance criteria

- [ ] A Cloner in Object mode on a Matrix of a 5 × 5 grid makes 25 clones
      at the grid's places; an effector on the Matrix moves them.
- [ ] Text Clones of "AB C" with Letters makes three clones whose meshes
      match an Extrude of the same Text's letters.
- [ ] A Plain effector with a Linear field sweeping across moves letters one
      after another.
- [ ] Make Editable of each gives the documented hierarchy (one undo step).
