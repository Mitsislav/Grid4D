# Rendering on the graphics card

> Sources (read 2026-12-24): this spec follows no page of the reference;
> which device renders is a choice most renderers offer, named plainly here
> (R8). The methods are published ones in our own code: Aila and Laine,
> *Understanding the Efficiency of Ray Traversal on GPUs* (2009), for the
> order in which boxes and triangles are visited; Möller and Trumbore (1997)
> for the triangle test. The limits and rules of compute shaders are those of
> the [WebGPU](https://www.w3.org/TR/webgpu/) and
> [WGSL](https://www.w3.org/TR/WGSL/) specifications. Written in our own
> words.
>
> Covers Phase **21** ([plan](../IMPLEMENTATION_PLAN.md), D28, D66 – D71).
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

It holds for final renders: Render to Picture Viewer and the Render Queue.
The Render View stays with the processor until 21.6.

## What the user sees

- The Picture Viewer's line names what rendered the frame: the card's name,
  or Processor. Pointing at it says why it was not the card.
- With *Render With* on Graphics Card, the reason stands in the line itself.
- "Preparing the graphics card…" instead of "Preparing the scene…" while the
  card is looked for and tried, the first time in a session.
- A card that is not used because it failed its trial, or that failed during a
  render, is told once in a message. The render goes on.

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

A scene that uses something the card cannot render yet is rendered by the
processor, whole: never a picture with a part missing. `Unsupported` names
the reason, and the list shrinks by step:

| Needs | From |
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
- **The card proves itself** (21.2): each shader that was built renders a small
  built-in scene (glass, metal, clear coat, glowing surfaces, pictures, every type of
  light) before anything else, and the processor renders it too. The two are
  compared by the limits above. A card that fails is not used again until
  Grid4D starts anew. Two of the five combinations of card and driver tried in
  21.1 built the shader wrong without reporting anything (see below).
- **The scene decides per frame.** A frame with something the card cannot
  render goes to the processor, the next one may go to the card again.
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

## Behaviour of a render

- Work is handed over in short dispatches of about 60 ms, so the desktop
  stays responsive and Windows does not reset the card (its limit is 2
  seconds). How much fits is learnt as the render goes: up to 16 samples per
  pixel at once, over as many rows as there is time for.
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
  (Adaptive, the denoiser), what the first surface is (denoiser, passes), and
  the list of the pixels still sampled. Parts not needed take no room.
- **The list** goes 8 × 8 pixels at a time, so pixels side by side in the
  picture are followed together. A render region and Adaptive are both just a
  shorter list: no work is spent on pixels that are done.
- **The shader is built once** per depth of hierarchy (in steps of 16) and kept
  for the session.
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
| Windows' software card (WARP) | The blue channel shows the red one's value; some scenes come out black | Software cards are not used |

## Tests

- `crates/raytrace/src/pack.rs`: every triangle is reached once, whatever the
  leaves' sizes; empty and tiny scenes; the automatic light.
- `crates/raytrace/src/details.rs`: which layers are packed and with which
  flags, a picture once, bumps left out where nothing needs them, vertex
  colours.
- `crates/raytrace-gpu/src/lib.rs`: the shader is valid WGSL, its structs are
  as long as the packed rows, dispatches settle at the time wanted.
- `crates/raytrace/src/proof.rs`: the trial scene can be packed, and pictures
  a little too dark, with specks or with "not a number" do not pass. The scene
  has a picture on every channel, stored in every way.
- `crates/raytrace-gpu/tests/same_picture.rs` (ignored: needs a card): the
  render budget's five scenes, the trial scene and the scenes of the
  processor's reference pictures of materials and displacement, compared with
  the processor; Adaptive, the passes and the denoiser's data, cut into passes
  at odd places; a render that is stopped; a picture too large for the card;
  pictures copied once for all frames. `GRID4D_GPU` chooses the card,
  `GRID4D_PICTURES` keeps the pictures. On GitHub part of it runs on a software
  Vulkan (Mesa).
- `crates/ui/src/render_card.rs` and `rendering.rs`, with a card played by the
  processor: one that fails its trial, one that fails on the way (the pictures
  are the processor's, the progress adds up), what the card cannot render, a
  machine without a card.
- `crates/ui/tests/interface.rs`: Render With in the preferences, and the
  Picture Viewer's line.
- `cargo run --release -p grid4d-raytrace-gpu --example compare` times both
  ([performance](../performance.md#rendering-on-the-graphics-card-grid4d-17-step-211)).
