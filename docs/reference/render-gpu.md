# Rendering on the graphics card

> Sources (read 2026-12-24): this spec follows no page of the reference;
> which device renders is a choice most renderers offer, named plainly here
> (R8). The methods are published ones in our own code: Aila and Laine,
> *Understanding the Efficiency of Ray Traversal on GPUs* (2009), for the
> order in which boxes and triangles are visited; Möller and Trumbore (1997)
> for the triangle test; the polynomial of the arc tangent is the one of
> Moshier's Cephes library. The limits and rules of compute shaders are those of
> the [WebGPU](https://www.w3.org/TR/webgpu/) and
> [WGSL](https://www.w3.org/TR/WGSL/) specifications. Written in our own
> words.
>
> Covers Phase **21** ([plan](../IMPLEMENTATION_PLAN.md), D28, D66 – D72).
> Builds on [`render-engine.md`](render-engine.md) and
> [`render-sampling.md`](render-sampling.md).

## Purpose

The same final picture, sooner: the path tracer runs on the graphics card
when there is one that can, and on the processor otherwise.

## What the user chooses (Preferences ▸ Render, step 21.2)

| Name | Type / range | Default | Effect |
|------|--------------|---------|--------|
| Render With | Automatic, Graphics Card, Processor | Automatic | Automatic: the card when it can render the scene, else the processor. Graphics Card: the same, and the Picture Viewer says why when it could not; DirectX 12 is tried too. Processor: never the card |

It is a setting of the machine, not of the document: a file renders the same
picture everywhere, so it stores nothing about it. A change counts from the
next render on. Under it the preferences name the card once one was looked
for, or say why there is none.

It holds for Render to Picture Viewer, the Render Queue and, since 21.6, the
Render View. A Render View that shows follows a changed setting with the next
change of the scene or the view.

## What the user sees

- The Picture Viewer's line names what rendered the frame: the card's name,
  or Processor. Pointing at it says why it was not the card.
- With *Render With* on Graphics Card, the reason stands in the line itself.
- "Preparing the graphics card…" instead of "Preparing the scene…" while the
  card is looked for and tried, the first time in a session.
- A card that is not used because it failed its trial, or that failed during a
  render, is told once in a message. The render goes on.
- The Render View says nothing while a card gets ready: the processor renders
  until then (see *The Render View* below).

## The same picture

- **Same paths, same random numbers.** The shader draws the processor's
  random numbers (its 64-bit generator, in two 32-bit halves) in the same
  order and follows the same steps. A pixel comes out the same but for
  rounding, not only "within noise".
- **How close:** at most 0.2 % of the pixels more than 2 levels of 255
  apart, and the average brightness within 0.05 %. Measured: 0.1 % and
  0.01 % at worst (an NVIDIA and an AMD card), over glass, metal, clear coat,
  every type of light, linked lights, pictures on every channel, layers,
  cut-outs, displacement, a parallel camera and a render region.
- **Where rounding shows more:** steep bumps, and patterns finer than a pixel
  seen in a reflection or by bounced light. A ray that leaves such a surface a
  ten-thousandth of a degree aside meets another spot of the pattern far away.
  Up to 2.5 % of the pixels at 8 samples then differ by a grain of noise, to
  both sides alike: the brightness stays within 0.01 %, and more samples bring
  the two together.
- **Why so strict:** an animation can change device half-way without a
  visible seam, and a mistake shows at once. A looser limit (5 % of the
  pixels) would have let a glass shadow without its tint through.
- A change to how light is computed is made in both, in the same step.

## What it renders

Every scene and every pass, since 21.5, if there is room for it on the card.
Until then a scene that used something the card could not render went to the
processor, whole: never a picture with a part missing. The list grew by step:

| What | From |
|-------|------|
| Meshes and clones; colours, metal, glass, coat, emission, cut-outs without pictures; every light, linking; both projections; a region | 21.1 |
| Adaptive sampling, stopping, frames of an animation; the denoiser's data and the passes Alpha, Depth, Normal and Albedo | 21.2 |
| Pictures in materials, layers, bump and normal maps, vertex colours | 21.3 |
| Sky, Environment, depth of field, motion blur | 21.4 |
| Subsurface scattering, the remaining passes | 21.5 |

## Choosing the card

- **Its own device**, apart from the viewport's: a long render never holds up
  the window's queue.
- **The fastest card** the system offers, through **Vulkan** or **Metal**.
- **DirectX 12** is tried only with Graphics Card, when there is neither of
  the two or the card failed its trial there: Windows' built-in shader compiler
  takes a minute or more for a shader the others build in 1 – 3 seconds, too long for
  somebody who chose nothing.
- **Never a card played by software.** It is slower than the renderer written
  for the processor, and the one in Windows gets colours wrong.
- **The card proves itself** (21.2): each shader that was built renders a few
  small built-in scenes before anything else (glass, metal, clear coat, glowing
  surfaces, pictures, every type of light; a Sky and an Environment through a lens;
  some that move, for the shader of moving things; wax, for the shader of
  scattered light), and the processor renders them too. Passes and IDs are
  compared with the picture.
  The two are compared by the limits above. A card that fails is not used again until
  Grid4D starts anew. Two of the five combinations of card and driver tried in
  21.1 built the shader wrong without reporting anything (see below).
- **The scene decides per frame.** A frame too large for the card goes to the
  processor, the next one may go to the card again.
- **Failing on the way** (memory, a reset, an unplugged card): the frame is
  rendered again by the processor from its first sample, and so are the rest
  of that render's frames. The next render looks for a card again; after a
  second failure the card is left alone until Grid4D starts anew.

## Materials (21.3)

Every channel of a material is read as [`material-channels.md`](material-channels.md)
says, through every projection of [`tag-material.md`](tag-material.md): the
picture on it, its tiling, offset, range, strength and source; layers and
cut-outs; Normal and Bump pictures; vertex colours. Displacement has moved the
triangles before they are packed, so nothing is left to do for it but not to
bend the shading a second time.

- **Pictures lie in one table**, as they were decoded: 4 bytes a texel, 8 for
  half floats. The shader blends the four nearest texels itself. The card's own
  texture units would be faster, but they place a point between two texels in
  steps of 1/256 and need all pictures of one size and format in a group: the
  edge of a cut-out would come out a little elsewhere than on the processor.
  Reading several pictures at every surface costs a quarter more time.
- **A picture is there once**, however many channels, materials and objects read
  it, and only if something that can be seen reads it. The height picture of a
  displaced material stays behind: the triangles have it.
- **Layers** are looked at from the top. The first one that is there everywhere
  ends the list, so what it covers costs nothing. An object whose surface is the
  same all over (no picture, no vertex colour that shows) is packed as one
  surface, as in 21.1.
- **Cut-outs:** whether the surface is there is asked where a ray meets it, on
  the way through the hierarchy. The walk stops with the question and goes on
  with the answer. Starting the ray again behind each hole, as the processor
  does, took nearly three times as long for a tree with cut-out leaves; asking
  in the middle of the walk slowed down scenes without a single hole by a third.
- **Between the frames of a render** the pictures stay on the card, so an
  animation copies them once. They leave it when the render ends: the card's
  memory is the viewport's and other programs' too.
- **Pictures count for the memory** (R19). One picture of 4096 × 4096 takes
  64 MB, 128 MB as half floats.

## What is around the scene, and the camera (21.4)

[`render-environment.md`](render-environment.md) and
[`render-lens.md`](render-lens.md) say what these do. On the card:

- **Sky:** the shader evaluates the sky's formula itself for each ray. What
  depends only on the sun and the haze is worked out before and packed.
- **Environment:** its picture lies in the same table as those of materials,
  and stays on the card between frames like them.
- **Both light the scene as on the processor:** one direction per surface, drawn
  from the same table of brightness, which is packed with the scene (2 MB for a
  picture 1024 wide or wider).
- **Angles** are worked out by the shader's own arc tangent. The one built into
  cards may be off by a texel in a large picture.
- **Sunlight** is drawn from a disc half a degree wide. Whether a direction lies in
  it is a question of the seventh digit, so one that was drawn from the disc
  counts as inside, on both devices. (Until 21.4 the processor asked again,
  and rounding cost it up to a thousandth of the sunlight.)
- **Depth of field:** the ray starts at the same point of the aperture, round or
  with blades.
- **Motion blur:** each sample has its moment. Triangles that move are packed once
  more for each moment of the shutter interval, and only those: in a scene
  where a ball flies past a house, the house is there once.
- **A shader of its own** renders scenes with moving triangles, so that asking
  "does this one move?" costs the others nothing. A camera that moves past
  things that stand still does not need it.

## Under the surface (21.5)

[`material-subsurface-displacement.md`](material-subsurface-displacement.md)
says what subsurface scattering does: some of the light goes into the surface,
takes a random walk inside and leaves somewhere else.

- **A walk is part of the path.** Each step inside is a step of the path like a
  bounce outside: the same shader code finds what the ray meets next, inside
  and out. So a pixel whose path is inside wax and its neighbour's, still on the
  floor, go on side by side, and the walk needs no second copy of the way
  through the hierarchy.
- **A ray inside looks only as far as its step** (21.7). Steps are short, a few
  millimetres in wax, so most of the scene need not be searched. Before, each of
  up to 256 rays looked for what lay behind the object too. The processor does the
  same.
- **Where the light leaves** the object it is lit like a white matte surface,
  by the same code as every other surface.
- **What the material needs for it** (how much goes inside, the colour, the
  distances) lies with the layers' materials. An object with subsurface
  scattering is always packed with its layer, even if it looks the same all over.

## Render passes (21.5)

[`render-passes.md`](render-passes.md) says what they hold. The card adds up
exactly what the processor adds up, for all of them:

- **Light by part and by light group.** Each time a path finds light, the shader
  adds it to the pixel's sums of its part (Diffuse Direct, Specular Indirect …)
  and of its light group. Up to 7 parts and 17 groups.
- **Data:** depth, normal, position and albedo of what a sample meets first.
- **Object ID and Material ID** are a vote among the samples, taken one after
  another in the same order as on the processor. The vote so far stays on the
  card between dispatches.
- **Room only for what was asked for.** The sums of a pixel lie as the
  processor's own do (`Layout`), rounded up to four numbers. Every pass at
  1920 × 1080 with two light groups takes about 440 MB on the card, and the same
  in the computer's own memory while the sums are read back.
- **Without passes nothing changes**: a shader of its own gathers them, so
  renders without passes do not pay for the question.

## The Render View (21.6)

[`render-view.md`](render-view.md) and
[`render-queue.md`](render-queue.md#the-interactive-render-view-169) say what it
does: it renders the active view in its place and starts again with every
change. On the card it is meant for looking at materials and lights while they
are changed, so what counts is the time from a change to the first picture.
Wanted: 100 ms at 1280 × 720.

- **A change costs what changed.** What is made from the objects' shapes and
  places (their triangles in the world, the hierarchy over them) is kept from
  one start to the next, in memory and on the card:

  | What changed | What is made again |
  |--------------|--------------------|
  | The view's camera | nothing: a few numbers are copied |
  | A material's values, a light, the Sky, the colour of an object | materials, lights and what surrounds the scene |
  | A material's picture, its projection, vertex colours | the same, and the corners' coordinates |
  | An object's shape or place, a clone, displacement | everything |

  Whether something is the same is asked of what it is made from (which mesh,
  where, with which smoothing and displacement), never guessed from what the
  user did.
- **The processor gains too:** it keeps the same things. So do the frames of an
  animation in which only the camera, the lights or the materials change.
- **The first picture** of a start is the whole view at one sample if that is
  known to take less than 100 ms, else a quarter of its size, shown blocky as
  before. How long a sample takes is learnt from every start, from small
  pictures too. The first picture is always finished, even if the next change is
  already there, so the picture follows a drag instead of waiting for its end.
- **Short dispatches** of about 15 ms: a change does not wait long for the work
  before it. Final renders keep their 60 ms.
- **While the card is not ready** (looked for and tried the first time in a
  session, or a shader for something new is being built, 1 – 3 seconds) the
  processor renders, and the card takes over when it is. Its pictures are the
  same, so nobody sees more than the noise going away faster. It shows its
  first picture once it has as many samples as the one already there. The
  processor pauses between its passes meanwhile: at full tilt it would hold up
  the building of the shader.
- **Giving the memory back:** ten seconds after the last sample the scene leaves
  the card. The next change copies it again.
- **Together with a final render** both use the card in turns. A final render
  that finds too little room goes to the processor as always.
- **Failing on the way:** as in a final render, the processor takes over, here
  with the next start of the Render View on the card again, twice at most.

**No rasterised preview** (D72). The outline of version 1.7 had one: the
surroundings mirrored in the viewport's own drawing. It was to be built only if
the Render View stayed too slow for looking at materials. Measured: a whole
picture comes 16 – 79 ms after a change
([measurements](../performance.md#the-render-view-step-216)), so it is not built.

## Behaviour of a render

- Work is handed over in short dispatches of about 60 ms (15 in the Render
  View), so the desktop stays responsive and Windows does not reset the card
  (its limit is 2 seconds). How much fits is learnt as the render goes: up to 16 samples per
  pixel at once, over as many pixels as there is time for.
- **Every dispatch gets pixels from all over the picture** (21.4), in pieces of
  4 096 neighbours. From top to bottom, a dispatch over empty sky would be
  followed by one of the same size over glass: 340 ms where 60 were meant, and
  in a large picture more than Windows allows. This costs about 5 % of the time,
  up to 15 % where things move.
- Stopping takes effect after the current dispatch.
- **Passes over time**: the picture sharpens as on the processor. A fast card
  takes more samples between two pictures (about four pictures a second), so
  making pictures to look at does not take longer than rendering them. How a
  render is cut into passes never changes the result.
- **Adaptive** decides on the processor, with the same rule and at the same
  sample counts. The card is told which pixels go on.
- **The denoiser** and the passes work on the processor, from the card's sums.
- **Progress** counts pixels × samples as on the processor. A frame that starts
  again takes back what it had counted.
- The scene must fit in the card's memory, each table in the largest buffer
  the card allows. One that does not is rendered by the processor.

## How it works

`grid4d-raytrace` turns a `RenderScene`, a camera and the options into plain
tables (`pack.rs`): the hierarchy's boxes in pairs, triangles in the order of
its leaves, normals, objects, lights. It knows nothing about graphics cards.
`grid4d-raytrace-gpu` uploads them, runs `path.wgsl` and reads the sums back
into the processor's own `Progressive`, which takes the adaptive decisions and
makes the `Image`, its passes and the denoiser's data.

- **Bindings:** one uniform block and 8 storage buffers, the number every
  card is sure to allow. So tables that are read seldom share a buffer: the
  three about lights, and everything about layers, materials and their corners'
  coordinates, tangents and colours (`details`, found by row numbers).
- **Per pixel**, in one buffer: the sum of the samples, of every other sample
  (Adaptive, the denoiser), the passes' (also the denoiser's data), and
  the list of the pixels still sampled. Parts not needed take no room.
- **The list** goes 8 × 8 pixels at a time, so pixels side by side in the
  picture are followed together. A render region and Adaptive are both just a
  shorter list: no work is spent on pixels that are done.
- **The shader is built once** for what a render needs, and kept for the
  session: the depth of its hierarchy (in steps of 16), and with or without
  moving triangles, light scattered inside, and light added up by part. Asking
  about scattering in every shader made scenes without it 2 – 4 % slower.
- **Traversal:** all the boxes a ray needs until it reaches a leaf, then that
  leaf's triangles, so neighbouring rays do the same work at the same time.
  1.4 – 3.1 times as fast as testing triangles between boxes.
- **Shadow rays** take what is in the way in any order. The first thing that
  stops the light ends them; each glass surface multiplies the tint. Until
  21.3 those that met glass were followed a second time from surface to
  surface: a picture full of glass now takes a quarter less time.
- **One shader** follows a path from the camera to its end. Beginning the
  next sample inside the same loop was measured and is no faster. Splitting
  the work into queues by kind (a wavefront) is not done: see D68.
- **Leaves cut out by a picture** (measured again in 21.7) stop the walk at every
  triangle met, to ask the picture. With an experiment that knew the leaves'
  outline by calculation the courtyard took 480 instead of 660 ms: the most that
  a table of known parts could gain. It is not built (D68).
- **Triangles that move** are read at two moments and blended, twice as many reads
  as one that rests. Reading them in another order was tried in 21.7 and is no
  faster.
- **From one start to the next** (21.6): the built scene shares its triangles,
  their hierarchy and the corners' data with the one before when they are made
  from the same (`shape.rs`). Packing says which tables the card already has, and
  the next frame takes over those buffers. The corners' rows lie at the end of
  `details`, so new materials are copied in front of them and the corners' rows
  move on the card itself.
- **The Render View's worker** (`ui/src/render_view.rs`) owns the device. While a
  frame is got ready, a thread of its own has it, so a shader being built holds up
  nothing.
- **Hardware ray tracing** is not used: wgpu marks it experimental and asks
  for `unsafe`, which this project does not allow (D67).

## Edge cases

- An empty scene, one triangle, or hundreds of triangles on top of each other
  (a leaf of any size) render as on the processor.
- Two programs or threads opening Vulkan at once can make its loader fail.
  Cards are opened one at a time.
- A graphics unit built into the processor can be slower than the processor
  itself, most of all with many cut-outs: that is what *Processor* is for.
- **Two surfaces in exactly the same place** (a box standing in the floor's
  plane): which one a ray meets first is a matter of rounding, on the processor
  as on the card, and the two mix them differently there. Lift one a little.
- Where a surface with holes lies exactly on another one, the card shows the
  other one through the holes. The processor starts again a hair's breadth
  behind the hole, and so behind both.

## Known compiler faults

| Where | What happened | What we do |
|-------|---------------|------------|
| AMD, Vulkan driver of 2022 (31.0.12002) | A comparison folded into a `select` under a second comparison took "tinted" for "clear": glass shadows lost their colour | The questions are asked one after the other in `transmittance` |
| AMD, DirectX 12 driver of 2022 (31.0.12002) | The shader for things that move does not come back from the trial scenes: Windows resets the card after two seconds. It happens with an idle machine too. The same card is right through Vulkan, and so is an NVIDIA card through DirectX 12 | The trial fails and the processor renders. Vulkan comes first, so nobody gets there without asking for DirectX 12 |
| Windows' software card (WARP) | The blue channel shows the red one's value; some scenes come out black | Software cards are not used |

## Tests

- `crates/raytrace/src/pack.rs`: every triangle is reached once, whatever the
  leaves' sizes; empty and tiny scenes; the automatic light.
  Triangles that move are there once more per moment, those that stand still
  are not; the lens, the shutter and what surrounds the scene are found where
  the header says.
- `crates/raytrace/src/environment.rs`: a direction drawn from the sun's disc
  always shows the sun.
- `crates/raytrace/src/details.rs`: which layers are packed and with which
  flags, a picture once, bumps left out where nothing needs them, vertex
  colours.
- `crates/raytrace-gpu/src/lib.rs`: the shader is valid WGSL, its structs are
  as long as the packed rows, dispatches settle at the time wanted, and the
  mixed order holds every pixel once.
- `crates/raytrace/src/proof.rs`: the trial scenes ask for the shaders they are
  meant for and show different things, and pictures a little too dark, with specks or with "not a
  number" do not pass. The first scene has a picture on every channel, stored in
  every way.
- `crates/raytrace-gpu/tests/same_picture.rs` (ignored: needs a card): the
  render budget's first five scenes, the trial scenes (a Sky, an Environment, a
  lens, things and a camera that move), a mirrored camera and the scenes of the
  processor's reference pictures of materials and displacement, wax and milk,
  compared with the processor; Adaptive, all passes with light groups and IDs
  (the parts add up to the picture) and the denoiser's data, cut into steps at
  odd places; a render that is stopped; a picture too large for the card;
  pictures copied once for all frames. `GRID4D_GPU` chooses the card,
  `GRID4D_PICTURES` keeps the pictures. On GitHub part of it runs on a software
  Vulkan (Mesa).
- `crates/ui/src/render_card.rs` and `rendering.rs`, with a card played by the
  processor: one that fails its trial, one that fails on the way (the pictures
  are the processor's, the progress adds up), a scene too large for the card,
  every pass from the card, a machine without a card.
- `crates/raytrace/src/shape.rs`: only what a change touches is made again.
  `same_picture.rs` makes nine changes one after another on the card, each
  against a frame made from nothing, and counts the bytes copied.
- `crates/ui/src/render_view.rs`, with a played card: the processor renders until
  the card is ready, a card that comes late or fails, every start shows a
  picture and the newest change wins, a change during a start, the card's memory
  given back, a new picture for a Displace deformer. Ignored: the same changes on a
  real card, and how soon they are seen.
- `crates/ui/tests/interface.rs`: Render With in the preferences, and the
  Picture Viewer's line.
- `cargo run --release -p grid4d-raytrace-gpu --example compare` times both
  ([performance](../performance.md#rendering-on-the-graphics-card-grid4d-17-step-211)).
