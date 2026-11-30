# Fields: Random, Noise, Formula and Picture

> Sources (read 2026-11-29, Cinema 4D 2027 manual): the Random Field's
> *Field* tab (modes, seed, noise type, space, scale, animation speed), the
> Formula Field's *Field* tab (its variables) and the *Field* overview (which
> fields bring their own colours). Written in our own words — no copied text
> or images. The formula language is our own design (D48); the picture field
> is named for what it reads (R8: the reference calls it after shaders).
>
> Covers implementation-plan steps **18.2** (Random, Noise, Formula) and
> **18.3** (Picture). Shapes, remapping and blending: [`field-basics.md`](field-basics.md).

## Purpose

Fields whose value does not come from a shape: random per point, a smooth
noise through space and time, an expression the user types, or a picture.
Each is a field object (placed and animated like the shapes, its space its
own) or an inline layer, and every one goes through the same `Remap`.

## Random

| Name | Type / range | Default | Effect |
|------|--------------|---------|--------|
| Seed | 0 – 9 999 999 | 12 345 *(ours)* | Another seed, another set of values *(18.2: the noise mode is the Noise field; colours come with 18.5's Field colour)* |

- A point's value depends only on its **index** (a clone's number, a mesh
  point's number) and the seed, so it never flickers while things move; the
  same seed gives the same values in the viewport, renders and saved files.
- Points without an index of their own (none today) use their position.

## Noise

| Name | Type / range | Default | Effect |
|------|--------------|---------|--------|
| Type | Value, Gradient | Gradient *(ours)* | Value: the Displace deformer's fractal value noise; Gradient: a Perlin-style gradient noise (smoother, no grid look) |
| Space | Field, World | Field | Field: the noise moves with the field object; World: it stays put and points move through it |
| Scale | cm (> 0) | 100 cm | The size of one noise cell |
| Relative Scale | X / Y / Z % | 100 % each | Stretches the noise along one axis |
| Octaves | 1 – 8 | 3 | Layers of detail (each half the size and half as strong) |
| Speed | cells per second | 0 | Animates the noise through time (it "boils") |
| Seed | 0 – 9 999 999 | 0 | Another noise of the same look |

- The noise is a pure function of the point (in the chosen space), the
  frame's time and the settings: scrubbing gives the same picture as
  playing.
- The Displace deformer's noise moves to `grid4d_geom::noise` unchanged
  (its results stay bit-identical); the gradient noise is added beside it.

## Formula (D48)

| Name | Type / range | Default | Effect |
|------|--------------|---------|--------|
| Formula | text | `0.5 + 0.5 * sin(x / 50 + t * 2)` *(ours)* | The value at each point |
| Frequency | number | 1 | The variable `f`, for a slider to drive the formula |

**The language** (our own, small, the same in the Formula effector):

- numbers (`1`, `0.25`, `1e3`), parentheses, `+ − * / %` (remainder) and
  `^` (power), unary minus; comparisons `< <= > >= == !=` and `&&`, `||`,
  `!` giving 1 or 0; `a ? b : c`;
- **variables**: `x`, `y`, `z` (the point in the field's space, cm), `u`,
  `v` (a clone's place in its layout or the point's UV, 0 – 1, else 0),
  `index`, `count` (the point's or clone's number, how many there are),
  `t` (seconds), `frame`, `value` (the value of the layers below, so a
  formula can reshape it), `f` (Frequency), `pi`;
- **functions**: `sin cos tan asin acos atan atan2 sqrt abs floor ceil
  round fract sign exp log min max clamp mix step smoothstep length noise`
  (`noise(x, y, z)` is the gradient noise; angles in radians);
- the result is clamped to 0 – 1 by the remap as any field's is.

**Errors** are found when the formula is typed, not per point: an unknown
name, a wrong number of arguments or a syntax error is shown under the
field with its place ("column 12: unknown name `tme`"), and the field acts
as 0 until it is fixed. Division by zero, `sqrt` of a negative number and
the like give 0 for that point, never NaN. A formula is parsed and checked
once, compiled to a small stack program and run per point (no allocation
while running); its length is limited to 1 000 characters.

## Picture

| Name | Type / range | Default | Effect |
|------|--------------|---------|--------|
| Texture | a document texture | none | The picture read (the Texture Manager's) |
| Projection | Flat, Cylindrical, Spherical | Flat | How points find their place in the picture, in the field's space: Flat onto its XY plane (+Y up), Cylindrical by the angle round Y and the height, Spherical by the angle round Y and from the top |
| Width, Height | cm | 200, 200 | The picture's size (Flat; Cylindrical uses the height) |
| Tiling, Offset | U / V | 1, 0 | Repeats and moves the picture |

*(18.3a: the value is the picture's brightness; a Channel choice, the UV
and Box projections and the picture's colour wait for 18.4's clone UVs and
18.5's Field colour. A Picture field is a field object only: an inline
layer has no texture of its own.)*

- Pictures come decoded from the editor (the Texture Manager's cache), as
  the Displace deformer's do (D44): the same grey pictures (at most 1 024
  wide); a texture not yet decoded or missing gives 0.
- Read bilinearly, repeating.

## Grid4D mapping

- `grid4d_geom::field`: `FieldKind::{Random, Noise, Formula, Picture}`;
  `grid4d_geom::noise` (value noise moved from `deformers::noise`, gradient
  noise new); `grid4d_geom::formula` (`parse` → `Formula` checked against a
  variable set → `Program`, `Program::run(&Inputs, &mut stack)`); fuzz
  target `formula`.
- Pictures: `grid4d_eval::Pictures` (the deformers' table) gives the field
  its `GreyPicture` / colour picture by texture id.

## Acceptance criteria

- [x] Random values depend only on index and seed (moving a clone keeps its
      value); the same seed gives the same values after save and load.
- [x] The value noise gives exactly what the Displace deformer gave in 1.3.
- [x] Formulas: every operator and function against hand-computed values;
      errors carry their column; malformed and hostile input never panics
      (fuzzed); a formula runs per point without allocating.
- [x] A picture field gives the picture's brightness by its projection
      (18.3a: `a_picture_field_reads_its_picture_by_its_projection`; at
      clones' UVs with 18.4).
- [ ] Changing any setting undoes and redoes exactly.
