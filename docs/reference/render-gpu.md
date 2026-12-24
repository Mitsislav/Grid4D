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

## What the user chooses (Preferences ▸ Rendering, step 21.2)

| Name | Type / range | Default | Effect |
|------|--------------|---------|--------|
| Render With | Automatic, Graphics Card, Processor | Automatic | Automatic: the card when it can render the scene, else the processor. Graphics Card: the same, and says why when it could not. Processor: never the card |

It is a setting of the machine, not of the document: a file renders the same
picture everywhere, so it stores nothing about it. The Picture Viewer's
information line names what rendered the picture.

## The same picture

- **Same paths, same random numbers.** The shader draws the processor's
  random numbers (its 64-bit generator, in two 32-bit halves) in the same
  order and follows the same steps. A pixel comes out the same but for
  rounding, not only "within noise".
- **How close:** at most 0.2 % of the pixels more than 2 levels of 255
  apart, and the average brightness within 0.05 %. Measured: 0.02 % and
  0.01 % at worst (an NVIDIA and an AMD card, each through Vulkan and DirectX
  12), over glass, metal, clear coat, every type of light, linked
  lights, cut-outs, a parallel camera and a render region.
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
| Adaptive sampling, the denoiser's passes, stopping, frames of an animation | 21.2 |
| Pictures in materials, layers, bump and normal maps, vertex colours | 21.3 |
| Sky, Environment, depth of field, motion blur | 21.4 |
| Subsurface scattering, the remaining passes | 21.5 |

## Choosing the card

- **Its own device**, apart from the viewport's: a long render never holds up
  the window's queue.
- **The fastest card** the system offers, through **Vulkan** or **Metal**.
  DirectX 12 is tried only when there is neither: Windows' built-in shader
  compiler takes 15 – 50 seconds for a shader the others build in 1 – 3.
- **Never a card played by software.** It is slower than the renderer written
  for the processor, and the one in Windows gets colours wrong.
- **The card proves itself** (21.2): before its first render with a driver,
  a small built-in scene is rendered by both and compared by the limits above.
  A card that fails is not used, and the reason is told once. Two of the five
  combinations of card and driver tried in 21.1 built the shader wrong without
  reporting anything (see below).
- **Failing on the way** (memory, a reset, an unplugged card): the frame is
  rendered again by the processor, and the render goes on.

## Behaviour of a render

- Work is handed over in short dispatches of about 60 ms, so the desktop
  stays responsive and Windows does not reset the card (its limit is 2
  seconds). How much fits is learnt as the render goes: up to 16 samples per
  pixel at once, over as many rows as there is time for.
- Stopping takes effect after the current dispatch.
- The scene must fit in the card's memory, each table in the largest buffer
  the card allows. One that does not is rendered by the processor.

## How it works

`grid4d-raytrace` turns a `RenderScene`, a camera and the options into plain
tables (`pack.rs`): the hierarchy's boxes in pairs, triangles in the order of
its leaves, normals, objects, lights. It knows nothing about graphics cards.
`grid4d-raytrace-gpu` uploads them, runs `path.wgsl` and reads the sums back
as the same `Image`.

- **Bindings:** one uniform block and 8 storage buffers, the number every
  card is sure to allow.
- **Traversal:** all the boxes a ray needs until it reaches a leaf, then that
  leaf's triangles, so neighbouring rays do the same work at the same time.
  1.4 – 3.1 times as fast as testing triangles between boxes.
- **Shadow rays** first ask whether anything opaque is in the way, in any
  order. Only those that met glass and nothing else are followed surface by
  surface for the tint.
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

## Known compiler faults

| Where | What happened | What we do |
|-------|---------------|------------|
| AMD, Vulkan driver of 2022 (31.0.12002) | A comparison folded into a `select` under a second comparison took "tinted" for "clear": glass shadows lost their colour | The two questions are asked one after the other in `transmittance` |
| Windows' software card (WARP) | The blue channel shows the red one's value; some scenes come out black | Software cards are not used |

## Tests

- `crates/raytrace/src/pack.rs`: every triangle is reached once, whatever the
  leaves' sizes; empty and tiny scenes; the automatic light.
- `crates/raytrace-gpu/src/lib.rs`: the shader is valid WGSL, its structs are
  as long as the packed rows, dispatches settle at the time wanted.
- `crates/raytrace-gpu/tests/same_picture.rs` (ignored: needs a card): the
  render budget's four scenes and a scene of every light, compared with the
  processor. `GRID4D_GPU` chooses the card.
- `cargo run --release -p grid4d-raytrace-gpu --example compare` times both
  ([performance](../performance.md#rendering-on-the-graphics-card-grid4d-17-step-211)).
