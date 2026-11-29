# Effectors 2

> Sources (read 2026-11-29, Cinema 4D 2027 manual): the *Push Apart*,
> *Delay*, *Inheritance*, *Formula*, *Step* and *Time* effector pages (what
> each does; Push Apart's push / scale / hide; Step's numbering; Time's
> change per second); the Shader, Target, Volume and Spline effector pages
> exist but were not read for this spec — those effectors are described by
> what they do, with options of our own. Written in our own words — no
> copied text or images. Names reviewed under R8 (below). Delay is in
> [`mograph-history.md`](mograph-history.md).
>
> Covers implementation-plan step **18.5**. The Plain and Random effectors
> are in [`mograph-effectors.md`](mograph-effectors.md).

## Names (R8)

Plain words are kept where they name the general idea: **Formula**,
**Step**, **Time**, **Volume**, **Delay**. Where the reference's name is
its own, Grid4D uses another: **Picture** (its Shader effector), **Look
At** (its Target effector), **Spacing** (its Push Apart effector), **Along
Spline** (its Spline effector), **Copy From** (its Inheritance effector).

## Shared parameters

Every effector, old and new, has:

| Name | Type / range | Default | Effect |
|------|--------------|---------|--------|
| Strength | % (any) | 100 % | Scales everything it does (animatable) |
| Position / Scale (+ Uniform) / Rotation | on / off + values | per effector | The change at full amount, in each clone's own space |
| Colour | Off, On, Field colour | Off | Blends the clone's colour towards the effector's (or the field list's) colour by the amount |
| Weight | % | 0 % | Adds to the clone's weight by the amount (clamped 0 – 1) |
| Visibility | Off, Hide, Show | Off | Hides (or shows) clones whose amount passes 50 % |
| Fields | a field list | empty (everywhere) | Where and how much: the amount = Strength × the list's value at the clone |
| Selection | a Clone Selection's name | none | Only those clones (none: all) |

An effector acts on the Cloners (and Matrix objects, Text Clones,
Fractures) whose Effectors list holds it, in list order, each on the result
of the one before.

## The new effectors

| Effector | Its own parameters | Defaults *(ours)* | What it does |
|----------|--------------------|-------------------|--------------|
| **Picture** | Texture, Projection (UV, Flat in the effector's space), Channel (Luminance, R, G, B, Alpha), Colour (on) | UV, Luminance, on | The picture read at each clone's UV (or position) scales the change (the value × the field's) and gives the clone its colour |
| **Formula** | Formula (the field language, [`field-sources.md`](field-sources.md)), Frequency | `0.5 + 0.5 * sin(index / count * 2 * pi + t * 2)` | The formula's value per clone (variables as in the field, `x y z` the clone's position in the effector's space) scales the change |
| **Step** | Curve (0 – 1 → 0 – 1), Gap (%) | linear, 0 % | Clone `i` of `n` gets the curve's value at `i / (n − 1)`: nothing on the first, the full change on the last |
| **Time** | — | Rotation on, H 90° | The change grows with time: `change × seconds since the start frame × amount` (an endless turn or drift without keys) |
| **Look At** | Target (an object; none: the active camera's eye), Up (Y, Z), Pole (Z, −Z) | none, Y, Z | Turns each clone so its pole axis points at the target, blended by the amount (Position/Scale do nothing) |
| **Spacing** | Mode (Push, Scale, Hide), Radius (cm), Iterations | Push, 25 cm, 10 | Clones closer than twice the radius are pushed apart (Push: along the line between them, in passes), shrunk until they touch (Scale) or hidden in index order (Hide). A uniform grid of cells the radius's size finds neighbours; deterministic (the same input, the same result) |
| **Volume** | Object (a link to a closed mesh), Inside (Inside, Outside) | none, Inside | Clones whose position lies inside (or outside) the object's mesh get the full change; others none (the BVH's inside test by ray parity) |
| **Along Spline** | Spline (a link), Mode (By Index, By Value), Start / End (%), Align (on) | By Index, 0 – 100 %, on | Moves each clone onto the spline (clone `i` at `i / (n − 1)` of the way, or at the field's value), blended by the amount; Align turns it along the curve |
| **Copy From** | Source (a Cloner or Matrix), Mode (Placement, Placement and Colour), Offset (clones) | Placement | Clone `i` takes the source's clone `i + offset` (wrapping) placement, blended by the amount; the source's count may differ |

## Behaviour

- **Order and cost:** effectors run in list order; Spacing looks at every
  clone's neighbours (one pass per iteration, the grid reused frame to
  frame); Volume and Along Spline resolve their link once per frame.
- **Display:** each draws a small icon cross and its field list's outlines;
  Look At a line to its target; Volume and Along Spline outline their link
  while selected.
- **Edge cases:** a dangling or wrong link (a Look At without a camera, a
  Volume on an open mesh — treated by parity, so its holes leak, said in
  its note *(ours)*) does nothing rather than failing; zero clones are
  fine; Step and Along Spline with one clone use 0.
- Every change is one undo step; all parameters except links animate.

## Grid4D mapping

- `grid4d_geom::effector`: `Effector` gains `fields: FieldList`,
  `selection`, `weight`, `visibility`; `EffectorKind::{Plain, Random,
  Picture, Formula, Step, Time, LookAt, Spacing, Volume, AlongSpline,
  CopyFrom}` with their settings; `spacing.rs` (the grid push).
- Scene: `ObjectKind::Effector(EffectorKind…)` replacing the two variants
  *(ours: decided in 18.5 — one kind with a closed enum keeps every match
  short; the file format's types stay as they are)*; `ObjectKindTag::EFFECTORS`.
- Eval: links resolved in `build_instances` (look-at targets' and volumes'
  world matrices, splines' curves, the copy source's placements built
  first).
- `.g4d` v7 kinds `picture_effector`, `formula_effector`, `step_effector`,
  `time_effector`, `look_at_effector`, `spacing_effector`,
  `volume_effector`, `along_spline_effector`, `copy_from_effector` (refused
  in v6).

## Acceptance criteria

- [ ] Each effector against a hand-computed result on a small Cloner
      (Step's first and last clones, Time after 2 seconds, Look At's angle,
      Volume inside a cube, Copy From with an offset).
- [ ] Spacing: no two clones closer than twice the radius after enough
      iterations on a random scatter; the same input gives the same output.
- [ ] Every new effector works through its field list and a Clone Selection.
- [ ] 10 000 clones under three effectors with four-layer lists meet the
      budget; steady frames allocate nothing.
- [ ] Each in the random-command test (create, link, change, undo).
