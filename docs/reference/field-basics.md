# Fields: shapes, remapping, layers and blending

> Sources (read 2026-11-29, Cinema 4D 2027 manual): the *Field* overview
> (what a field is, what uses field lists, how layers are blended), *Field
> Layers*, the layers' *Blending* tab, the Spherical Field's *Remapping* tab.
> Written in our own words — no copied text or images. Where the manual
> leaves a value or rule open the choice is ours and marked *(ours)*.
>
> Covers implementation-plan steps **18.2** (fields core) and **18.3** (field
> lists in deformers); decision D47, risk R10. Sources of values (random,
> noise, formula, picture) are in [`field-sources.md`](field-sources.md);
> Delay and Decay in [`mograph-history.md`](mograph-history.md).

## Purpose

A **field** says *where and how much*: it gives every point in space a
**value** from 0 to 1 (and, where it has them, a **colour** and a
**direction**). A **field list** stacks fields and modifiers, blended like
layers in a paint program, into one value per point. One field list type
serves effectors (which clones change, and how much), deformers (which
points bend, and how much) and vertex maps (a weight per point). Fields
replace the effectors' single built-in falloff; a 1.3 falloff opens as a
list with one layer that behaves exactly as before.

## Field objects and shapes

A **field object** is an ordinary object (placed, parented, animated,
layered, hidden, deleted and undone like any other) drawn as an outline in
the viewport. One field object can be used by any number of lists. Every
shape works in its own space (the object's matrix at the frame) with an
**inner** part, where the value is 1, falling to 0 at the **outer** edge.

| Shape | Size parameters | Default *(ours)* | The value |
|-------|-----------------|------------------|-----------|
| Linear | Length (along its +Z) | 200 cm | 0 behind the start plane, 1 past the end plane, a ramp between (a direction field: its +Z) |
| Sphere | Radius | 100 cm | 1 at the centre, 0 at the radius |
| Box | Size X / Y / Z | 200 cm each | 1 at the centre, 0 at the faces (by the largest of the three distances) |
| Cylinder | Radius, Height | 100 cm, 200 cm | 1 on the axis, 0 at the curved side or the caps |
| Cone | Radius, Height | 100 cm, 200 cm | 1 on the axis at the base, narrowing to the tip |
| Torus | Ring radius, Pipe radius | 100 cm, 25 cm | 1 on the ring, 0 at the pipe's surface |
| Radial | Start and end angle about its Y, Radius | 0° – 360°, ∞ | a sweep of the angle around the axis: 0 at the start, 1 at the end |

Every shape also has **Inner Offset** (0 – 100 %, default 0 %: how much of
the way from the centre the value stays 1 before falling) and a
**Interpolation** of the fall — Linear, Smooth (smoothstep, the default
*(ours)*), Ease In, Ease Out. Values beyond the outer edge are 0; inside the
inner part, 1.

## Remapping (every field, one `Remap`)

Applied to a field's raw value, in this order:

| Name | Type / range | Default | Effect |
|------|--------------|---------|--------|
| Enabled | on / off | on | Off: the raw value passes unchanged |
| Strength | % (any) | 100 % | Multiplies the remapped value (the field's overall weight) |
| Invert | on / off | off | 1 − value, before the range |
| Inner / Outer Offset | 0 – 100 % | 0 %, 0 % | Raise the low end / lower the high end of the input range, so values reach 1 or 0 sooner |
| Min / Max | % (any) | 0 %, 100 % | The output range the 0 – 1 value is stretched onto |
| Clamp Min / Clamp Max | on / off | on, on *(ours)* | Values outside Min / Max are held at them (off: they extend past) |
| Contour | None, Steps, Curve | None | Steps: the value rounded down to a number of **Steps** (2 – 100, default 4); Curve: through a remap curve (a 0 – 1 → 0 – 1 F-curve, default the identity) |
| Colour | One colour, Gradient | One colour (white) | The field's colour channel: the colour, or the gradient read at the value (for fields that make no colour of their own) |

## Field lists

A field list is an ordered list of **layers**, evaluated **bottom to top**:
each layer combines its value with the result of the layers below it.

| Layer property | Type / range | Default | Effect |
|----------------|--------------|---------|--------|
| Enabled | on / off | on | Off: the layer is skipped |
| Channels | Value, Colour, Direction | the ones the list's user reads | Which channels the layer changes (a deformer's list reads only Value) |
| Opacity | 0 – 100 % | 100 % | How much of the blended result replaces what lay below |
| Blending | Normal, Add, Subtract, Multiply, Max, Min, Screen, Overlay | Normal for the first layer, Add for later ones *(ours)* | How the layer's value `v` combines with the value below `b` |

Blending, with `r` the result before opacity (`b` + (`r` − `b`) × opacity
is what the layer leaves):

| Mode | `r` |
|------|-----|
| Normal | `v` (at 100 % opacity it covers everything below) |
| Add | `b + v` |
| Subtract | `b − v` |
| Multiply | `b × v` (a mask: 0 removes what lay below) |
| Max / Min | the larger / smaller of `b` and `v` |
| Screen | `1 − (1 − b)(1 − v)` (adds without passing 1) |
| Overlay | `2bv` when `b` < 0.5, else `1 − 2(1 − b)(1 − v)` (the middle unchanged, the ends stronger) |

The list's result is clamped to 0 – 1 *(ours: a **Clamp** switch on the
list, on by default)*. An empty list is 1 everywhere (the user acts fully,
as an effector without a falloff did); a list of only disabled layers too.
Colours blend channel by channel with the same rules; directions with
Normal, Add and Multiply (the others act as Normal).

### What a layer can be

- a **field object**, linked by its object (a dangling link does nothing);
- an **inline shape**: one of the shapes above with its own placement
  relative to the list's owner, not an object (what a 1.3 effector's
  falloff becomes: Infinite → an empty list, Sphere / Box / Linear → that
  shape with its size and the soft edge as Inner Offset);
- a **modifier** that only changes the value below it: **Solid** (a
  constant, default 100 %), **Clamp** (to a min and max), **Remap** (a
  `Remap` of its own), **Quantize** (steps), **Invert**, and the
  time-dependent **Delay** and **Decay** ([`mograph-history.md`](mograph-history.md));
- a source field (Random, Noise, Formula, Picture: [`field-sources.md`](field-sources.md)).

## Behaviour

- **Interaction:** Create ▸ Field ▸ … makes a field object; with an
  effector, deformer or Vertex Map tag selected it is also added to that
  owner's list (one undo step). The owner's **Fields** tab in the Attribute
  Manager shows the list: rows bottom-to-top as drawn top-to-bottom (the
  top row is the last applied), each with its switch, name, blending and
  opacity; objects dropped from the Object Manager become layers; a menu
  adds inline shapes and modifiers; rows drag to reorder; Delete removes
  the selected row. Every change is one undo step.
- **Display:** a field object draws its outer edge and, dimmer, its inner
  part (a sphere's three circles, a box, a cylinder, a cone, a torus, a
  Linear's two planes and arrow, a Radial's arc); picked like a deformer's
  box; *Filter ▸ Field* hides them. A **value preview** (on the owner's
  Fields tab) colours clones or the owner's points by the list's value with
  the soft-selection ramp.
- **Sampling:** a list is sampled for many points at once (the clones'
  positions, a mesh's points in world space); layers whose bounds do not
  reach a point add nothing there and are skipped for it.
- **Edge cases:** a zero size makes a shape 0 everywhere (a Linear of zero
  length: a step at its plane); non-finite points give 0; a list may refer
  to the same field object twice (both act); a field object inside a hidden
  layer still acts, one switched off (its check mark) does nothing.

## Grid4D mapping

- `grid4d_geom::field`: `FieldShape`, `Remap`, `Contour`, `Blend`,
  `FieldLayer { kind, blend, opacity, enabled, channels }`, `FieldList`,
  `FieldList::sample(points, &mut values, &mut scratch)` — pure, batched,
  no allocation once its buffers have grown.
- Scene: `ObjectKind::Field(Field)` in a new `ObjectKindTag::FIELDS`;
  layers refer to field objects by `NodeId`. Effectors' `falloff` becomes a
  `FieldList` (the old `Falloff` converted on load, `.g4d` v7).
- Eval: field objects' matrices at the frame are resolved into the lists
  before sampling (like deformer links); outlines are curves
  (`CurveSource::Field`).
- UI: `panels/fields.rs` (the Fields tab, shared by every owner); list edits
  are `SetData` edits pushed as commands.

## Acceptance criteria

- [ ] Each shape's value at its centre, inner edge, outer edge and outside
      matches the table; each blend mode matches its formula; opacity mixes
      linearly (unit tests).
- [ ] An effector loaded from a 1.3 file moves its clones exactly as 1.3 did
      (the v6 fixtures' effectors, compared clone by clone).
- [ ] An empty list acts fully; a Multiply layer of 0 removes everything
      below it; a Normal layer at 100 % covers everything below it.
- [ ] Sampling 10 000 points through a four-layer list allocates nothing in
      steady state and meets the budget (`docs/performance.md` ▸ *Motion
      graphics*).
- [ ] Adding, removing, reordering and changing layers each undo and redo
      exactly (random-command test).
