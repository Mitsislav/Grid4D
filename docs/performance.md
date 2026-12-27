# Performance

What Grid4D promises about speed, how it is measured, and what was measured
on the reference machine. The budget itself is part of the release
specification (`reference/app-release.md`); this file holds the numbers.

## The reference machine

| | |
|-|-|
| Processor | AMD Ryzen 7 5800H (8 cores) |
| Graphics | NVIDIA GeForce RTX 3050 Laptop GPU (Vulkan) |
| Memory | 16 GB |
| Display | 240 Hz (frames are not held back to 60) |
| System | Windows 11 Home |
| Build | release (`cargo build --release`), Rust 1.99.1 |

Measured on 2026-11-01, at commit after `d0febb9` (step 14.4).

## The budget and the results

| Scenario | Budget | Measured | |
|----------|--------|----------|-|
| 10 000 primitive objects, playing (1 000 of them animated) | ≥ 60 fps | 150 – 160 fps (6.2 – 6.7 ms a frame; worst frame of two seconds 8.9 – 9.4 ms) | met |
| … the same, steady frames | no memory allocated by evaluation and extraction | 0 allocations (test) | met |
| One mesh of 1 000 000 triangles, redrawn every frame | ≥ 60 fps | 167 – 196 fps | met |
| … in Points / Edges / Polygons mode | ≥ 30 fps | 132 – 189 fps (Points the slowest) | met |
| Select All on 10 000 objects | no frame noticeably slower | one frame of 8.6 ms among frames of 3.4 – 4.3 ms (the whole interface, without the GPU) | met |
| Opening a 50 MB `.g4d` | under 2 s | 0.41 – 0.53 s to read and replace the document; 1.3 – 1.7 s until it is drawn | met |

Nothing missed the budget, so nothing is accepted as an exception.

### How each was measured

- **Frames on screen** — the scenes from `cargo run --release --example
  stress -- <folder>`, opened in a maximised window (1936 × 1048), read
  with **View ▸ Frame Time** while playing (F8). Playing redraws every frame;
  in `stress-10k.g4d` it also evaluates the animated objects whenever the
  document's frame changes, so it costs more than orbiting a still scene.
  The 1-million-triangle sphere was measured at the view's starting
  distance (about a fifth of the view's height); the component modes were
  measured with the sphere active.
- **Allocations** — `crates/render/tests/steady_frame.rs` counts the
  allocations of the viewport's CPU side (evaluation of 10 000 objects with
  1 000 animated, extraction, the component overlay of a polygon object)
  over a whole playback, an orbit and selection changes, after one warm-up
  pass: none. It runs with every `cargo test`.
- **Select All** — `select_all_on_10k_objects_timed` (in
  `crates/ui/src/panels/mod.rs`, ignored by default) draws every panel
  headless and times each frame: `cargo test --release -p grid4d-ui --
  --ignored --nocapture select_all_on_10k`. The frame that draws the new
  selection the first time takes about 5 ms more than its neighbours.
- **Opening** — the time from starting Grid4D with the file to its title
  showing the file, against starting without one (the difference is the
  opening), and the time `file::open_path` took, measured in a local build.

## Textured scenes (Grid4D 1.1, step 15.9)

Measured on 2026-11-07 on the same machine, at the commit after `7bd87a2`.
The 1.0 numbers above were read from the running app; this time there was
no access to the screen, so the viewport's own work was timed without a
window: `crates/ui/tests/budget.rs` (ignored by default) loads the stress
scenes, uploads their pictures as the app does, and for each frame evaluates
the scene, extracts it with its materials and draws it into a viewport
target of 1290 × 900 pixels with 4× MSAA on the RTX 3050 (Vulkan), **waiting
for the GPU to finish every frame** — CPU and GPU never overlap, so these are
upper bounds of the viewport's part of a frame (what View ▸ Frame Time calls
Evaluation, Extraction and Drawing), and they are not comparable one to one
with the on-screen numbers above.

```text
cargo run --release --example stress -- target/stress
cargo test --release -p grid4d-ui --test budget -- --ignored --nocapture
```

| Scene | Plain | Textured (8 materials, 1024-pixel colour and normal pictures) | Budget |
|-------|-------|--------------------------------------------------------------|--------|
| 10 000 primitives, playing (`stress-10k`, Box projections) | 11.7 ms (86 fps), worst 12.7 ms | 13.7 ms (73 fps), worst 16.9 ms | ≥ 60 fps: met |
| One mesh of 1 000 000 triangles (`stress-1m`, its UVs) | 2.6 ms (383 fps), worst 2.9 ms | 2.9 ms (350 fps), worst 3.1 ms | ≥ 60 fps: met |

Textures cost about 2 ms a frame on 10 000 objects (more batches: one per
mesh shape, projection and material) and a tenth of a millisecond on the big
mesh (tangents are made once, with the mesh). The harness's own way to find a
GPU prefers a software rasteriser; the measurement picks the discrete GPU
itself, as the app does.

## Render time (Grid4D 1.2, step 16.1: before Phase 16)

Measured on 2026-11-07 on the same machine (all 16 threads), at the commit
after `a5f1317`, with the path tracer as Grid4D 1.1 ships it. These are the
numbers Phase 16 must beat or keep (spec `reference/render-sampling.md`):
renders without its new features must not get slower, and from step 16.7
adaptive sampling with the denoiser must reach the error of 256 samples
below in less time.

```text
cargo run --release -p grid4d-raytrace --example budget -- [scene …] [--pictures <folder>]
```

The scenes (`crates/raytrace/examples/budget.rs`):

- **demo** — the demo scene through its camera, 2 bounces (1.1's reference
  picture);
- **studio** — a product shot on a floor and backdrop: a glass ball, a
  brushed gold ring, a chrome cylinder, a coated red cube, a soft spot light
  and a glowing panel (which lights the scene only through bounces in 1.1),
  4 bounces;
- **interior** — a closed room lit by one small soft lamp, so almost all
  light has bounced, 4 bounces;
- **dense** — a ball of about a million triangles on a floor in the sun,
  2 bounces;
- **pictures** (since 21.3) — a courtyard of materials with pictures and
  cut-out leaves, 3 bounces
  ([measured there](#pictures-on-the-card-step-213)).

Build is evaluation, triangles and BVH (best of three); each render is the
best of two. The error is the root mean square difference of the 8-bit sRGB
values (0 – 255) from a 4096-sample render with another seed, at
320 × 180.

| Scene | Triangles | Build | 1280 × 720, 16 samples | 16 samples (320 × 180): time / error | 64 | 256 | The 4096-sample reference |
|-------|-----------|-------|------------------------|--------------------------------------|----|-----|---------------------------|
| demo | 908 | < 1 ms | 0.22 s | 15 ms / 1.87 | 57 ms / 0.96 | 0.23 s / 0.54 | 3.5 s |
| studio | 7 310 | 3 ms | 3.0 s | 0.19 s / 24.2 | 0.79 s / 13.6 | 3.2 s / 7.16 | 52 s |
| interior | 1 172 | < 1 ms | 6.8 s | 0.43 s / 17.8 | 1.7 s / 9.36 | 7.4 s / 4.86 | 117 s |
| dense | 998 002 | 0.46 s | 2.2 s | 0.15 s / 4.08 | 0.57 s / 2.05 | 2.2 s / 1.08 | 38 s |

What the numbers show:

- **Time is linear in samples** and the error halves with every four times
  the samples (16 → 64 → 256), as plain Monte Carlo does: no scene gets
  cleaner faster than that today.
- **studio** and **interior** are the noisy ones — the glass and metals, the
  panel found only by chance after a bounce, and a room lit almost entirely
  by bounced light. 256 samples still leave an error of 5 – 7 levels, the
  speckle visible at a glance; these are the scenes light sampling (16.2)
  and the denoiser (16.7) are for.
- **dense**: half a second goes to building the BVH of a million triangles
  (the median split); rays through it cost about as much as the studio's
  per sample. The SAH build (16.7) is measured against both.

### After step 16.2a (emitting surfaces sampled as lights)

Measured on 2026-11-08, same machine. Only **studio** has an emitting
surface (its panel); the other three scenes render exactly as before (same
pictures, same times within measuring noise). The reference picture of the
studio changed too: light from the panel after a bounce was capped before.

| Scene | 1280 × 720, 16 samples | 16 samples: time / error | 64 | 256 | The 4096-sample reference |
|-------|------------------------|--------------------------|----|-----|---------------------------|
| studio, 16.1 | 3.0 s | 0.19 s / 24.2 | 0.79 s / 13.6 | 3.2 s / 7.16 | 52 s |
| studio, 16.2a | 4.5 s | 0.29 s / 11.4 | 1.15 s / 6.19 | 4.8 s / 3.32 | 76 s |

A sample costs half as much again (one more shadow ray at every surface of
every path, towards the panel), but the error halves at every sample count:
1.1's 256-sample cleanliness (7.16) is now reached at 64 samples, in about a
third of the time (1.15 s against 3.2 s).

### After step 16.3 (Sky and Environment)

Measured on 2026-11-08, same machine. None of the four scenes has a Sky or
an Environment. With lights sampled directly, the last surface's bounce is
now followed one ray further for the light it meets (16.2 lost a little of
that light): **demo** renders exactly as before (same errors, same time);
**studio** costs about 5 % more for the same error.

| Scene | 1280 × 720, 16 samples | 16 samples: time / error | 64 | 256 | The 4096-sample reference |
|-------|------------------------|--------------------------|----|-----|---------------------------|
| studio, 16.2a | 4.5 s | 0.29 s / 11.4 | 1.15 s / 6.19 | 4.8 s / 3.32 | 76 s |
| studio, 16.3 | 4.5 s | 0.31 s / 11.4 | 1.24 s / 6.20 | 5.0 s / 3.32 | 81 s |

### After step 16.6 (render passes)

Measured on 2026-11-09, same machine, without passes (as every render
before 16.6): the pictures are bit for bit the same (same errors) and the
times are those of 16.3 within measuring noise (studio: 0.31 s / 11.4,
1.22 s / 6.20, 5.0 s / 3.32 at 16, 64 and 256 samples; demo 18 / 69 /
261 ms). Passes are gathered only when chosen.

### Step 16.7a (adaptive sampling, the surface-area BVH)

Measured on 2026-11-09, same machine, the same day for both builds of the
hierarchy (the machine was faster than at 16.6). The pictures are the same
(same errors); a render takes 23 – 43 % less time with the surface-area
build, which takes about twice as long to build for a million triangles
(the viewport's picking keeps the median build, made on first use):

| Scene | Build | 1280 × 720, 16 samples | 16 samples | 64 | 256 | 4096 |
|-------|-------|------------------------|------------|----|-----|------|
| demo, median | < 1 ms | 270 ms | 18 ms / 1.87 | 68 ms / 0.96 | 276 ms / 0.53 | 4.4 s |
| demo, SAH | 1 ms | 213 ms | 14 ms / 1.87 | 53 ms / 0.96 | 212 ms / 0.53 | 3.4 s |
| studio, median | 3 ms | 5.2 s | 0.32 s / 11.4 | 1.35 s / 6.20 | 5.5 s / 3.32 | 86 s |
| studio, SAH | 4 ms | 3.1 s | 0.19 s / 11.4 | 0.79 s / 6.20 | 3.1 s / 3.32 | 52 s |
| interior, SAH | 1 ms | 3.7 s | 0.22 s / 17.8 | 0.91 s / 9.36 | 3.8 s / 4.86 | 60 s |
| dense, median | 430 ms | 2.5 s | 0.15 s / 4.08 | 0.64 s / 2.05 | 2.5 s / 1.08 | 41 s |
| dense, SAH | 787 ms | 1.6 s | 0.10 s / 4.08 | 0.41 s / 2.05 | 1.6 s / 1.08 | 26 s |

Adaptive sampling from 16 samples up to 1024 (time / error, and the
samples a pixel got on average):

| Scene | Threshold 0.02 | Threshold 0.01 |
|-------|----------------|----------------|
| demo | 81 ms / 0.69 (34) | 135 ms / 0.42 (57) |
| studio | 8.7 s / 2.08 (669) | 11.8 s / 1.87 (927) |
| interior | 15.2 s / 2.66 (1020) | 15.1 s / 2.66 (1024) |
| dense | 1.8 s / 1.23 (131) | 3.9 s / 0.80 (340) |

Where much of the picture is clean and cheap to trace, adaptive sampling
pays: **demo** beats the 256-sample error (0.42 against 0.53) in 60 % of the
time. Where the whole picture is noisy (studio's and interior's indirect
light) nearly every pixel goes on to the maximum and it costs what uniform
sampling costs (no overhead measured). In **dense** the pixels that go on
are the expensive ones (the million-triangle object; the empty background
stops first), so a sample costs more on average and it is about even with
uniform sampling for the same error. The noisy scenes are the denoiser's
(16.7b).

### Step 16.7b (the denoiser)

Measured on 2026-11-09, same machine (time / error against the 4096-sample
reference; the time includes gathering the guides and denoising):

| Scene | 256 samples (1.1's mark) | 16 + denoiser | 64 + denoiser | 128 + denoiser | Adaptive 0.02 + denoiser |
|-------|--------------------------|---------------|---------------|----------------|--------------------------|
| demo | 210 ms / 0.53 | 35 ms / 1.52 | 78 ms / 0.80 | 137 ms / 0.62 | 100 ms / 0.67 |
| studio | 3.2 s / 3.32 | 0.26 s / 4.32 | 0.87 s / 2.84 | — | 8.9 s / 1.52 |
| interior | 3.6 s / 4.86 | 0.29 s / 3.96 | 1.0 s / 2.54 | — | 15.3 s / 1.51 |
| dense | 1.58 s / 1.08 | 0.15 s / 2.21 | 0.46 s / 1.36 | 0.87 s / 1.12 | 1.8 s / 0.81 |

The noisy scenes are where it pays: **interior** at 16 samples denoised is
cleaner than 1.1's 256 in a twelfth of the time, **studio** at 64 in a
quarter. **Demo** (little noise to remove; its error is mostly anti-aliasing
at the edges, which the denoiser leaves) reaches 1.1's mark with adaptive
sampling alone (0.42 in 135 ms). **Dense** comes close: 128 samples denoised
give 1.12 in 55 % of the time 256 take for 1.08 (not quite: the step's
acceptance is met on three scenes of four). Gathering the guides and
denoising cost about 25 ms at 320 × 180.

### Release 1.2 (16.11): the budget against 1.1

Measured on 2026-11-09, same machine (a little slower that hour: the
256-sample renders took 5 – 20 % longer than at 16.7b). The errors are
exactly 16.7b's: steps 16.8 – 16.10 changed no picture that does not use
them.

| Scene | 1.1 (16.1): 256 samples | 1.2: 256 samples | 1.2: the quickest setting at or below 1.1's error |
|-------|-------------------------|------------------|---------------------------------------------------|
| demo | 0.23 s / 0.54 | 0.21 s / 0.53 | Adaptive 0.01: 0.14 s / 0.42 |
| studio | 3.2 s / 7.16 | 3.4 s / 3.32 | 16 + denoiser: 0.27 s / 4.32 |
| interior | 7.4 s / 4.86 | 4.4 s / 4.86 | 16 + denoiser: 0.34 s / 3.96 |
| dense | 2.2 s / 1.08 | 2.1 s / 1.08 | 128 + denoiser: 1.2 s / 1.12 (just above) |

1.1's 256-sample cleanliness now takes 60 % of 1.1's time on demo, a
twelfth on studio and a twentieth on interior; studio's error at the same 256 samples halved
(light from glowing surfaces is sampled directly since 16.2). Dense comes
within 4 % of 1.1's error in about half its time.

## Modelling (Grid4D 1.3, step 17.1: before Phase 17)

Phase 17 adds live modelling objects — a Boolean, Symmetry, Reduce — that
rebuild while their inputs are dragged. Before any of them exists,
`cargo run --release -p grid4d-eval --example modeling_budget` times what
today's modelling costs, so each has a number to beat or keep. Measured on
2026-11-09 on the reference machine (release build), medians, steady over
three runs:

| What | Time |
|------|------|
| A live Subdivision Surface (2 levels) while a cage point is dragged: evaluation per frame, cage of 1 152 faces | 2.2 – 2.4 ms |
| … cage of 4 608 faces (74 000 quads shown) | 8.6 – 8.7 ms |
| Two spheres of 50 000 triangles each: triangulated, BVH and topology built (a floor under any boolean of them) | 35.6 – 36.3 ms |
| Symmetry by hand: a half of 100 000 points mirrored, joined and welded at the plane with Optimize (199 364 points) | 20.5 – 21.4 ms |
| A scan of a million triangles: its topology and BVH (where a reduction starts) | 349 – 351 ms |

The targets the phase's specs set from these (each re-measured when its
step lands; risk R9's fallback — the last result shown during a drag,
rebuilt on release — applies to any rebuild over 33 ms):

| Live object | Case | Target |
|-------------|------|--------|
| Boolean | a bevelled box (≈ 2 000 triangles) minus two cylinders, a cutter dragged | ≤ 8 ms a rebuild (60 fps) |
| Boolean | two spheres of 50 000 triangles | ≤ 150 ms a rebuild |
| Symmetry | a half of 100 000 points | ≤ 10 ms a rebuild (half of doing it by hand) |
| Reduce | a million triangles: the collapse order / a change of Keep | ≤ 5 s once / ≤ 100 ms |
| Every one | idle frames | no rebuild, no allocation (the steady-frame test) |

### Step 17.2: the boolean spike

The same example times the spike's Boolean (Subtract) with both ways of
holding the points a cut makes (`docs/reference/generator-boolean.md` ▸
*The spike*). Ranges over three runs on 2026-11-09; the machine was busier
in the later runs (stages the last change did not touch slowed by a third):

| Case | Exact (chosen) | Rounded |
|------|----------------|---------|
| A box of 1 728 triangles minus two cylinders of 124 | 29 – 38 ms, closed | 37 – 46 ms, **open** |
| Two spheres of 49 728 triangles each | 0.47 – 0.67 s, closed | 1.3 – 1.7 s, **open** |
| A sphere of 998 000 triangles drilled by a cylinder | 10 – 11 s, closed (21 s before the stitching grid took the median triangle's size) | 120 s, **open** |

Per stage (exact, the product shell): preparing 2 – 3 ms, cutting 8 – 13,
joining points 2 – 4, stitching 7 – 9, classifying 7 – 10, building 0.5.
For the million triangles most of the time goes to stitching and
classifying every piece, near the cut or not — 17.3 lets triangles far
from the other input pass through untouched. None of the Boolean's targets
is met yet; they stand for 17.3.

### Step 17.3: the Boolean generator

The same cases, the generator's Boolean (Subtract, faces merged back,
welded at 0.01 cm), on 2026-11-09:

| Case | 17.2 | 17.3 | Target |
|------|------|------|--------|
| A box of 1 728 triangles minus two cylinders of 124 | 29 – 38 ms | 11 ms (918 faces) | ≤ 8 ms: not met |
| Two spheres of 49 728 triangles each | 0.47 – 0.67 s | 0.18 s | ≤ 0.15 s: close |
| A sphere of 998 000 triangles drilled | 10 – 11 s | 4.0 s | finishes |

Per stage for the box (ms): preparing and pairing 1.2, cutting 1.4,
joining points 0.7, stitching 4.7, classifying 1.5, building 1.1. What
helped, in order: working only near the cut (faces with no cut pass
through whole), sharing equal planes and one plane pair per input edge (the
crossings of an edge are then the same point from both sides), noting
known incidences and testing equality by sides (exact signs 8 068 → 526),
box tests before exact surface tests, one winding number per group, a
small hasher. A Boolean slower than 33 ms keeps its result while a pointer
button is held (R9).

### Step 17.4: Symmetry and Instances

| What | 17.1 (by hand) | 17.4 | Target |
|------|----------------|------|--------|
| A half of 100 000 points mirrored and welded at the plane | 21 ms (mirror, join, Optimize) | 5.1 ms (the Symmetry generator) | ≤ 10 ms: met |
| A thousand Instances of a 10 000-triangle ball: evaluating after one moves | — | 0.17 ms, no mesh copied | within the 10 000-object budget |

The Symmetry's first version took 12.8 ms: it built a vector per face; it
now writes points and faces straight into the mesh with one reused buffer.

### Step 17.5: the Reduce and the Spline Boolean

| What | 17.1 (floor) | 17.5 | Target |
|------|--------------|------|--------|
| A scan of a million triangles: the Reduce's collapse order | 0.36 s (topology and BVH alone) | 3.8 s | ≤ 5 s: met |
| The same, Keep changed (a replay to 10 %) | — | 24 ms | ≤ 100 ms: met |
| A hundred overlapping circles of 128 points united (Spline Boolean) | — | 71 ms | — |

The first collapse order took 18 s. Three changes brought it to 3.8 s:
finding a point's neighbours by sorting instead of searching (a fine
sphere's pole has a thousand of them: 12 s → 5 s); one heap entry per edge
instead of per direction, with each triangle's points kept beside its UV
corners; and no re-insertion of every edge of the kept point after a
collapse — costs only grow, so an entry is checked when it comes out and
goes back in only if its cost has risen (5 s → 3.8 s).

### Step 17.10: Phase 17's budget re-measured

The same example on 2026-11-26 (release build, the reference machine;
times move by up to a third between runs while the machine is busy):

| Live object | Case | Target | 1.3 |
|-------------|------|--------|-----|
| Boolean | a bevelled box (1 728 triangles) minus two cylinders | ≤ 8 ms a rebuild | 10.9 ms: not met, but under R9's 33 ms, so it rebuilds live while a cutter is dragged |
| Boolean | two spheres of 50 000 triangles | ≤ 150 ms a rebuild | 160 ms: close; kept during a drag, rebuilt on release (R9) |
| Symmetry | a half of 100 000 points | ≤ 10 ms a rebuild | 5.1 ms: met |
| Reduce | a million triangles: the collapse order / a change of Keep | ≤ 5 s once / ≤ 100 ms | 3.5 s / 30 ms: met |
| Every one | idle frames | no rebuild, no allocation | met (the steady-frame test; generators rebuild only when their inputs change) |

The deformers of 17.9, each under a sphere of 32 768 polygons whose
deformer's Strength changes every frame (what dragging the value costs):

| Deformer | A frame |
|----------|---------|
| Wrap | 1.4 – 2.1 ms |
| Displace (noise, 3 octaves) | 3.8 – 5.1 ms |
| Smooth (10 passes, Keep Volume) | 9.3 – 12 ms |
| Explode (polygons split) | 7.0 – 9.3 ms |
| Project to Surface (Nearest Point, onto a 2 cm smaller sphere of 18 000 triangles) | 24 – 28 ms |

Project to Surface first took 180 ms on a sphere 20 cm away: the
nearest-point search visited the hierarchy in a fixed order and allocated a
stack per point. It now visits the nearer child first, with a fixed stack
(65 ms at 20 cm; 24 ms at 2 cm, where decals and shrink-wrapped shells
are). The search's cost grows with how far the points travel.

## Motion graphics (Grid4D 1.4, step 18.1: before Phase 18)

`cargo run --release -p grid4d-eval --example motion_budget` times what
today's clones and deformers cost, so the field lists of steps 18.2 – 18.3
have numbers to keep (risk R10). Measured on 2026-11-29 on the reference
machine (release build), medians of a frame of playback (`set_frame` +
`update`, the viewport's Evaluation part), steady over three runs:

| What | A frame |
|------|---------|
| 10 000 clones (a moving Cloner's grid of cubes), no effector | 0.88 – 0.90 ms |
| … under one effector (Plain, a moving Sphere falloff) | 0.98 – 0.99 ms |
| … under two (Plain, Random) | 1.03 – 1.07 ms |
| … under three (Plain, Random, Plain with rotation) | 1.13 – 1.16 ms |
| A four-layer field list on 10 000 points by hand — sphere, box, linear, value noise, blended (the floor under 18.2's sampling) | 0.17 ms |
| A Bend on an editable sphere of 99 906 points, moving | 5.7 – 5.9 ms |
| A sphere field weighting it by hand — the points' values and the mix of bent and unbent points (the floor under 18.3) | 0.31 – 0.36 ms |

An effector costs about 0.1 ms per 10 000 clones today (its built-in
falloff included), and a whole four-layer list done by hand costs less than
two effectors. The targets Phase 18's specs set from these (re-measured when
each step lands; the viewport's whole frame for 10 000 objects is 6.2 –
6.7 ms, so these leave the 60 fps budget room):

| Case | Target |
|------|--------|
| 10 000 clones under three effectors, each with a four-layer field list | ≤ 3 ms of evaluation a frame |
| A deformer on 100 000 points weighted by a two-layer field list | ≤ 1.5 × the deformer alone (≈ 9 ms) |
| A Vertex Map made by a field on 100 000 points | ≤ 2 ms a frame while its field moves; nothing when nothing moves |
| Every one | idle frames: no sampling, no allocation (the steady-frame test gains 10 000 clones under three effectors and a four-layer list) |

### Step 18.2: fields

The same example after the fields core (2026-11-30, the reference machine,
release build, medians; three runs within 2 %). Each effector's field list
is now resolved once per frame and sampled once per Cloner for all its
clones; the effectors' 1.3 falloffs are one inline shape each:

| What | A frame |
|------|---------|
| 10 000 clones, no effector | 0.85 ms |
| … under one, two, three effectors (each a 1.3 falloff's field list) | 0.94 / 1.03 / 1.13 ms (as in 1.3) |
| … under three effectors, each with a four-layer list (sphere, a moving Box field object, linear ramp, a moving 3-octave gradient noise) | 4.80 – 4.91 ms |

One layer on 10 000 points (`field::sample`):

| Layer | Time |
|-------|------|
| Sphere / Linear (sampled in the effector's space) | 0.08 / 0.05 ms |
| Box, a field object (one matrix per point) | 0.15 ms |
| Gradient noise, 3 octaves / 1 octave | 0.62 – 0.63 / 0.27 ms |
| Value noise, 3 octaves (the Displace deformer's) | 0.56 ms |
| Formula `0.5 + 0.5 * sin(x / 50 + t * 2)` | 0.52 ms |

**The target of 3 ms for three four-layer lists is not met** (4.80 – 4.91 ms):
the 18.1 floor used a single-octave hash noise, and a fractal noise of three
octaves is about two thirds of each list's own sampling (the table above).
Two things already helped: the gradient noise reads a
permutation table instead of hashing each corner (0.81 → 0.62 ms), and an
identity remap is skipped (shapes 0.14 → 0.08 ms). The frame still fits 60
fps (the viewport's whole frame for 10 000 objects is 6.2 – 6.7 ms), the
steady-frame test plays these lists without allocating, and sampling in
parallel stays the next lever if 18.3's deformer lists need it.

### Step 18.3: fields on deformers

A Bend on an editable sphere of 99 906 points, moving, weighted by a
two-layer list (a Sphere field object, then a linear ramp multiplied): 9.2 – 9.4 ms
a frame, beside 5.8 ms for the Bend alone: **just over** the target of
1.5 × the deformer (≈ 8.7 ms). The two layers' sampling on 100 000 points
(about 2 ms: the field object's matrix per point, then the ramp) and the
copy and mix of the points make the difference. The values are sampled only
when the deformed mesh is built again (the Bend moves every frame here);
parallel sampling would close the gap.

### Step 18.9: Phase 18 done

The same example with all of Phase 18 in (2026-12-01, the reference machine,
release build, medians):

| What | A frame |
|------|---------|
| 10 000 clones, no effector / under one, two, three effectors | 0.87 / 0.96 / 1.06 / 1.14 ms |
| … under three effectors, each with a four-layer field list | 4.76 ms (target 3 ms: not met, as in 18.2) |
| A Bend on 99 906 points, moving / weighted by a two-layer list | 5.24 / 8.37 ms (target ≈ 9 ms: met) |

Clone data (UVs, weights, visibility), the Clone Selection layers, the
Matrix and Text Clones' loop and the history did not move these numbers:
scenes that use none of them pay nothing. The new effectors and the history
cost what they do only where they are used (the history is stepped within
8 ms a refresh); they are not part of this budget yet. The viewport's whole
frame for 10 000 objects stays within 60 fps and the steady-frame test
allocates nothing.

## Sculpting

Step 19.1 measured the point editing path on 2026-12-13 before brush work started.
Reproduce on an idle machine with a native GPU using
`cargo test --release -p grid4d-render --lib sculpt_budget -- --ignored --nocapture`.
Use the median of five passes after one warm-up. Each pass moves the
centre point by 0.1 cm on a 1,000 by 1,000 quad plane with UVs (1,002,001
points and two million triangles). Scratch vectors keep their capacity.

| Work on the reference machine, Vulkan | Median |
|---------------------------------------|--------|
| Copy points, move one, create a new MeshHandle and recompute bounds | 17.45 ms |
| First ray cast on that handle, including the BVH build | 733.93 ms |
| Rebuild the smooth surface with normals and UVs, no tangents | 210.04 ms |
| Create the viewport vertex and index buffers, submit and wait | 154.16 ms |

These are separate wall times. The drag measures the mesh part of PointEdit.
The first pick pays for the tree once per handle. The upload uses the
renderer function with four million 48-byte vertices and six million
32-bit indices (216 MB). It includes host-side buffer initialization and
queue synchronization. No window, draw, shading or presentation is timed.

### Targets for the live stroke

Measure a 200-pixel brush on the 1.5-million-polygon acceptance mesh.
Time a whole refresh including all dabs since the last frame. Aim for
16.7 ms (60 fps) and require at most 33.3 ms (30 fps). Initial targets
for the stroke itself leave time for the rest of the viewport.

| Work per refresh | Target |
|------------------|--------|
| Pick, find affected points, apply falloff and move points | 3 ms |
| Refit affected BVH nodes and recompute local normals | 3 ms |
| Prepare and submit dirty vertex pages | 2 ms |

After warm-up, require zero allocations for dabs and steady frames.
Track dirty bytes and pages. No full BVH build, tessellation or full
upload during a stroke or on release. Measure undo memory over 100
strokes separately, including the table and every detached chunk.

### Level-zero Draw measurements (19.2)

Run `cargo test --workspace --lib sculpt_patch_and_handover -- --ignored --nocapture`
on an idle machine. The optimized test profile on the reference laptop
(RTX 3050, Vulkan, 2026-12-13) used a 500 cm cube with 500 by 500
quads on each side. The test asserts the 1,500,000 face count. It casts
a ray at the top centre and applies one Draw dab with default strength,
falloff and shading. One warm-up precedes seven timed samples at each
radius. The table shows the sample with median total time.

| Radius (cm) | Points moved | Pages of 128 corners | Bytes written | Pick, dab and refit | Normals, page writes and submit | Total |
|-------------|-------------:|---------------------:|--------------:|--------------------:|-------------------------------:|------:|
| 25 | 1,941 | 119 | 731,136 | 0.31 ms | 0.97 ms | 1.28 ms |
| 50 | 7,817 | 363 | 2,230,272 | 1.26 ms | 3.06 ms | 4.32 ms |
| 100 | 31,365 | 1,216 | 7,471,104 | 10.07 ms | 13.96 ms | 24.04 ms |

At 0.5 cm per pixel, a 200 px diameter spans the middle row. At 1 cm
per pixel it spans the last row, which exceeds the 8 ms stroke target.
The screen-space cost depends on zoom, local point density and dabs
per refresh. Keep R12 open. The final acceptance needs full viewport
timing including drawing, presentation and continuous input.
The measurements above exclude initial setup, window rendering and
the wait for completion. Each sample starts from the same surface.
Copying the positions, computing bounds and re-keying the same GPU
buffer took 5.20 ms in a separate release check. Document history and
the rest of scene evaluation are outside that timing.

The first run exposed a buffer limit. Six million corners need
288,000,000 bytes. Grid4D now requests up to 512 MiB per buffer where
the adapter allows it. An individual mesh exceeding the available
buffer limit cannot be drawn.

`steady_frame.rs` checks all thirteen warm brushes as of 19.5, refitting, partial
normals and cancellation with a counting allocator. The test covers
CPU work. GPU driver allocations and the setup of a session are outside
that assertion.

The 100-step history test keeps each version of a 1,500,002-point
Sculpt layer alive. Each edit moves a 51 by 51 patch one row along a
501-point grid. Its retained allocations totalled 35,600,416 bytes
(33.95 MiB) for the new layers, chunk tables and detached chunks.
The initial layer and the vector of history slots are preallocated.
This measures offset storage only. Reproduce with
`cargo test --workspace --test steady_frame a_hundred_sculpt_snapshots -- --nocapture`.

### Release measurements (19.9)

On 2026-12-16 the reference laptop ran Grid4D 1.5.0 with Rust
1.100.0 and NVIDIA driver 610.91 (Vulkan). Run
`cargo run --release --locked --example sculpt_view -- 148` on an
idle desktop. Use 296 or 500 in place of 148 to frame a wider area.
The argument sets the size in cm of a cube used to frame the camera.
The sculpt itself stays at 500 cm with 5,890 base quads and 1,507,840
quads at level 4. The Guardian walkthrough uses a separate 1,500-quad
base, which reaches 384,000 quads after four subdivisions.

The native window uses the Sculpt layout in Front view at 1280 × 720
and 100% scaling. A synthetic pointer traces a circle of radius 90 px,
moving about 20 px per frame with a 200 px diameter Draw brush. After
12 warm-up frames the example times 120 intervals between input hooks,
including the editor, rendering and presentation. It excludes initial
setup and release. The run must move points and produce one undo step.

| Framing (cm) | cm/px | Distinct points moved | Mean | Median | p95 | Mean fps |
|---:|---:|---:|---:|---:|---:|---:|
| 148 | 0.501 | 27,617 | 5.11 ms | 4.94 ms | 6.48 ms | 195.56 |
| 296 | 1.001 | 110,476 | 17.08 ms | 14.67 ms | 24.80 ms | 58.56 |
| 500 | 1.691 | 393,648 | 39.31 ms | 36.95 ms | 69.11 ms | 25.44 |

The close view meets the 60 fps target. The middle view clears the
30 fps minimum. The wide view misses it, so R12 remains open. A fixed
screen diameter covers more of the surface as the camera zooms out.

For comparison, repeat the isolated measurements with
`cargo test --release --locked -p grid4d-render --lib sculpt_budget -- --ignored --nocapture --test-threads=1`.
On the million-quad plane a point edit took 7.96 ms, the first pick
709.75 ms, tessellation 177.89 ms and a full upload with wait 192.36 ms.
On the 1.5-million-quad cube the dirty page counts and bytes matched
19.2. The handover took 6.56 ms.

| Radius (cm) | Pick, dab and refit | Normals, page writes and submit | Total |
|---:|---:|---:|---:|
| 25 | 0.32 ms | 0.73 ms | 1.04 ms |
| 50 | 1.67 ms | 2.29 ms | 3.96 ms |
| 100 | 7.48 ms | 5.89 ms | 13.37 ms |

**Memory.** Run `cargo test --workspace --locked --test steady_frame -- --nocapture --test-threads=1`.
The counting allocator recorded 361.48 MiB retained on the test thread
after building the million-quad CPU surface. Five consecutive warm
dabs, including picking, refits, dirty normals and cancellation, made
zero allocations. The separate 100-step history test retained 33.97 MiB.
For the full Guardian test (`phase_19_creature_bust` run alone), the
Windows process peak working set sampled every 100 ms reached 516.38 MiB.
This includes the editor, baking and CPU rendering. These tests used
the local test profile with optimisation level 1 for geometry and 0
elsewhere. The memory figures exclude GPU memory.

## Animation and movies (Grid4D 1.6, step 20.8)

Measured on 2026-12-23 on the reference laptop, plugged in, with Rust 1.100.0
and NVIDIA driver 610.91 (Vulkan). `crates/ui/tests/budget.rs` as in
[step 15.9](#textured-scenes-grid4d-11-step-159). Grid4D 1.5.1 and 1.6 took turns
on the same files, written by 1.5.1; the numbers are each version's two runs.

| Scene | 1.5.1 | 1.6 | Budget |
|-------|-------|-----|--------|
| 10 000 primitives, playing | 13.4 / 13.6 ms | 13.6 / 13.6 ms (74 fps), worst 14.4 ms | ≥ 60 fps: met |
| … textured | 15.7 / 15.9 ms | 15.5 / 15.7 ms (64 fps), worst 16.8 ms | ≥ 60 fps: met on average, some frames just over 16.7 ms |
| One mesh of 1 000 000 triangles | 2.8 / 2.8 ms | 2.8 / 2.8 ms (358 fps) | ≥ 60 fps: met |
| … textured | 3.0 / 3.0 ms | 3.0 / 3.0 ms (330 fps) | ≥ 60 fps: met |

Along Path, sound and the rest of Phase 20 cost scenes without them nothing.
Both versions are about 2 ms slower on the 10 000 objects than the numbers
recorded for 1.1: the textured scene has little room left.

The starter scenes, playing: Animated Title 0.8 ms, Camera on Rails 1.5 ms,
Wall of Blocks 0.8 ms (one frame of 70 ms in one of two runs), Product Turntable
3.4 ms, Looping Grid 4.5 ms.

`motion_budget` (medians, a frame): 10 000 clones under no / one / two / three
effectors 0.87 / 0.95 / 1.05 / 1.16 ms, with four-layer field lists 4.77 ms, a
Bend on 99 906 points 3.74 ms, weighted 6.76 ms. As in 18.9 or faster.

**On battery** the same laptop holds the graphics card to about 20 W, and the
10 000 objects take 22 – 27 ms. Measure plugged in.

## Rendering on the graphics card (Grid4D 1.7, step 21.1)

Measured on 2026-12-24 on the same machine, plugged in: the four scenes of
[Render time](#render-time-grid4d-12-step-161-before-phase-16) at 1280 × 720
and 16 samples, by the processor (16 threads) and by the
[prototype on the card](reference/render-gpu.md).

```text
cargo run --release -p grid4d-raytrace-gpu --example compare -- [scene …] [option …]
```

| Scene | Processor | NVIDIA RTX 3050 Laptop | | AMD Radeon (built into the processor) | |
|-------|-----------|------------------------|-|---------------------------------------|-|
| demo | 0.22 s | 0.02 – 0.03 s | 7 – 14 × | 0.06 s | 4 × |
| studio | 3.7 s | 0.47 s | 8 × | 2.8 s | 1.3 × |
| interior | 4.0 s | 0.22 s | 18 × | 1.3 s | 3 × |
| dense | 1.7 s | 0.75 s | 2.2 × | 1.3 s | 1.3 × |

The best of the runs in which no other program used the NVIDIA card: a game
editor was open, and runs it took part in were up to three times slower
(`nvidia-smi pmon` before, during and after each run tells them apart). Both
devices of this laptop share its power and cooling.

What the numbers show:

- **interior** gains most: many bounces between a few large triangles.
  **dense** gains least: a million triangles are read from the card's memory
  in no order. It is the one to watch.
- **The order of the work matters more than its amount.** Crossing boxes
  first and testing triangles after was 1.4 – 3.1 times as fast as testing
  them in between. Many samples over a narrow band took less than half the
  time of one sample over the whole picture in interior.
- **The pictures** differ from the processor's in at most 0.02 % of the
  pixels (by more than 2 levels of 255), on both cards, through Vulkan and
  DirectX 12.
- **Building the shader** takes 1 – 3 s the first time through Vulkan, then
  the driver keeps it (about 10 ms). Through DirectX 12 it takes 15 s (demo)
  to 49 s (studio), each time the program starts.
- **Packing** the scene takes 1 ms, 0.1 s for the million triangles of dense.

### Pictures on the card (step 21.3)

Measured on 2026-12-25 with the same command, no other program at work. A
fifth scene joined: **pictures**, a courtyard with six pictures of 2048 × 2048
(100 MB). Its floor of planks has colour, roughness and bends, its wall bumps,
its crate a label with holes, its ball a clear coat over two pictures, and its
tree 1 500 leaves cut out of squares.

| Scene | Processor | NVIDIA RTX 3050 Laptop | 21.2 on the same day | AMD Radeon (built in) | 21.2 on the same day |
|-------|-----------|------------------------|----------------------|-----------------------|----------------------|
| demo | 0.21 s | 0.014 s (15 ×) | 0.016 s | 0.055 s (4 ×) | 0.051 s |
| studio | 3.3 s | 0.34 s (10 ×) | 0.49 s | 2.5 s (1.3 ×) | 2.9 s |
| interior | 4.1 s | 0.19 s (21 ×) | 0.24 s | 1.3 s (3 ×) | 1.2 s |
| dense | 1.7 s | 0.26 s (6 ×) | 0.31 s | 1.4 s (1.2 ×) | 1.3 s |
| pictures | 3.5 s | 0.59 s (6 ×) | — | 4.5 s (0.8 ×) | — |

What pictures cost, on the scene of that name:

| | Processor | NVIDIA |
|-|-----------|--------|
| Without any | 1.83 s | 0.24 s |
| Colour, roughness, bends, … but no holes | 2.67 s (1.5 ×) | 0.30 s (1.24 ×) |
| Holes only | 2.83 s (1.5 ×) | 0.53 s (2.2 ×) |
| All | 3.48 s (1.9 ×) | 0.59 s (2.5 ×) |

- **Reading pictures** is cheap on the card: a quarter more time, half of what
  it adds on the processor. That was the question of D68, and the answer is no
  wavefront.
- **Holes** are dear. Rays go on through them and meet more surfaces, which
  slows the processor down too, and neighbouring rays stop at different leaves.
  It is where a scene full of foliage would gain most from further work.
- **How the holes are asked about** decides the rest (one version of the scene,
  8 samples): the ray started again behind each hole 736 ms; asked in the
  middle of the walk 337 ms, but studio 35 % slower; the walk stopped and went
  on 268 ms, and studio 27 % faster than before.
- **A graphics unit built into the processor** is slower than the processor
  here. *Render With ▸ Processor* is for such machines.
- **DirectX 12** builds the longer shader in about a minute (57 s and 79 s
  until the first picture, both cards tried at once).
- **At most 0.11 % of the pixels** differ from the processor's by more than 2
  levels.

### Surroundings, lens and motion (step 21.4)

Measured on 2026-12-25 with the same command, no other program at work. Two
scenes joined. **daylight** is studio's things outdoors, under a Sky instead of
its lights, through a lens with six blades. **motion** is daylight with
everything but the floor on its way, and the camera too (three moments).

| Scene | Processor | NVIDIA RTX 3050 Laptop | AMD Radeon (built in) |
|-------|-----------|------------------------|-----------------------|
| demo | 0.21 s | 0.02 s (11 ×) | 0.07 s (4 ×) |
| studio | 3.2 s | 0.37 s (9 ×) | 2.6 s (1.5 ×) |
| interior | 3.9 s | 0.19 s (20 ×) | 1.4 s (3 ×) |
| dense | 1.6 s | 0.29 s (6 ×) | 1.5 s (1.2 ×) |
| pictures | 3.5 s | 0.68 s (5 ×) | 4.8 s (0.9 ×) |
| daylight | 1.7 s | 0.16 s (11 ×) | 1.0 s (2 ×) |
| motion | 3.2 s | 0.59 s (5 ×) | 3.8 s (0.9 ×) |
| daylight, 3840 × 2160, 8 samples | 8.4 s | 0.69 s (12 ×) | — |
| motion, 3840 × 2160, 8 samples | 16 s | 2.2 s (7 ×) | — |

- **The new code costs the old scenes nothing**: with the pixels in their old
  order, the five scenes of 21.3 took the same time as before it, within the
  noise of two runs.
- **Motion** costs the card more (3.6 ×) than the processor (1.8 ×): each
  triangle that moves is read at two moments from another place of the memory. It
  is worth another look in 21.7.
- **The order of the pixels** changed, so that every dispatch gets pixels
  from all over the picture. The longest dispatch, meant to take 60 ms:

| | From top to bottom | Pieces of 4 096 pixels, mixed |
|-|--------------------|-------------------------------|
| motion, NVIDIA | 256 – 342 ms | 105 – 136 ms |
| daylight, NVIDIA | 122 – 133 ms | 49 – 61 ms |
| daylight, AMD | 295 ms | 81 – 88 ms |
| motion, AMD | 249 ms | 129 – 152 ms |

  In a 4K picture with much empty sky the old order could have given the slower
  card seconds of work at once, and Windows resets a card after two. This
  was not provoked, only worked out. The price: about 5 % of the time, 15 %
  for motion on the NVIDIA card. Larger pieces are a little faster there, and
  worse on the slower card.
- **DirectX 12** builds each of the two shaders in one and a half to three
  minutes (NVIDIA, four times in ten and a half minutes with other work beside).
- **At most 0.02 % of the pixels** of the two new scenes are off.

### Wax and render passes (step 21.5)

Measured on 2026-12-25 with the same command, no other program at work. A scene
joined: **wax**, which is studio with its glass ball, ring and box made of wax.
`--passes` asks for every render pass beside the picture.

| Scene | Processor | NVIDIA RTX 3050 Laptop | AMD Radeon (built in) |
|-------|-----------|------------------------|-----------------------|
| demo | 0.29 s | 0.02 s (14 ×) | 0.07 s (4 ×) |
| studio | 4.4 s | 0.36 s (12 ×) | 2.7 s (1.6 ×) |
| interior | 5.2 s | 0.20 s (27 ×) | 1.4 s (4 ×) |
| dense | 2.2 s | 0.27 s (8 ×) | — |
| pictures | 4.6 s | 0.66 s (7 ×) | — |
| daylight | 2.4 s | 0.16 s (15 ×) | — |
| motion | 4.4 s | 0.52 s (9 ×) | — |
| wax | 6.9 s | 1.5 s (4.7 ×) | 13 s (0.5 ×) |
| demo, all passes | 0.49 s | 0.07 s (7 ×) | 0.13 s (4 ×) |
| studio, all passes | 4.7 s | 0.46 s (10 ×) | 2.9 s (1.6 ×) |
| daylight, all passes | 2.6 s | 0.22 s (12 ×) | — |
| wax, all passes | 7.4 s | 1.6 s (4.5 ×) | 13.4 s (0.5 ×) |

- **Compare the cards' times with those of 21.4, not the factors.** The processor
  was a third slower than earlier the same day, and so it was with the program
  of 21.4 (studio 4.4 s instead of 3.2 s). Why was not found; the factors
  here flatter the cards by as much.
- **The scenes of before cost the same**: within the noise of repeated runs on
  both cards.
- **Light scattered inside** costs the card four times studio's time, the
  processor 1.6 times. A walk has up to 256 steps, each a ray of its own, and
  neighbouring pixels walk for different lengths. It is worth another look in
  21.7, with foliage and motion. On the graphics unit built into the processor
  such a scene is better left to the processor.
- **All passes** cost 0.05 to 0.14 s at this size, most of it for bringing
  their sums back. They take 439 MB on the card at 1920 × 1080 and 1.76 GB at
  3840 × 2160, which the card with 4 GB rendered.
- **A shader for what is asked**: with the question about scattering in every
  shader, studio, interior and pictures took 2 – 4 % longer.
- **DirectX 12** builds one of these shaders in two and a half to three and a half
  minutes (three at once, beside other work).
- **At most 0.02 % of the pixels** of the new scene are off, and 0.01 % of any
  pass.

### The Render View (step 21.6)

Measured on 2026-12-26 on the NVIDIA card, no other program at work: the time from
a change to the first picture of it, at 1280 × 720, in a view that is rendering
already. Each number is the middle one of five.

```sh
cargo test --release -p grid4d-ui --lib -- --ignored --nocapture how_soon
```

| Scene | Camera | A colour | A light | An object moves |
|-------|--------|----------|---------|-----------------|
| demo | 16 ms | — | 16 ms | 18 ms |
| studio | 48 ms | 40 ms | 41 ms | 46 ms |
| interior | 29 ms | 30 ms | 29 ms | 31 ms |
| pictures | 55 ms | 73 ms | 73 ms | 79 ms |
| daylight | 27 ms | 27 ms | — | 33 ms |
| wax (small picture first) | 22 ms | 21 ms | 22 ms | 27 ms |
| dense (a million triangles) | 35 ms | 35 ms | 35 ms | 1 040 ms |

- **The goal was 100 ms**, so there is no rasterised preview (D72).
- **These are whole pictures** with one sample per pixel. Only wax starts with a
  quarter of the size: a whole sample of it takes the card 85 ms and more.
- **Moving an object** builds the hierarchy over all triangles again, on the
  processor. With a million triangles that is nearly all of the second.
- **The first Render View of a session** shows the processor's picture after 0.17 s.
  The card takes over after 1 s, since the driver keeps the shaders it has seen.
  With a shader it had never seen it took 5 s, and 7 – 8 s without the pauses the
  processor makes for it (these two with a slower build for tests).
- **The interface beside it**: a frame of the viewport with 10 000 objects takes
  16 ms while the card renders in dispatches of 15 ms (20 ms at worst, 9 ms with
  nothing rendering). The goal was 33 ms.

### Grid4D 1.7 (step 21.7)

Measured on 2026-12-26, plugged in, no other program at work: the eight scenes at
1280 × 720 and 16 samples.

| Scene | Processor | NVIDIA RTX 3050 Laptop | AMD Radeon (built in) |
|-------|-----------|------------------------|-----------------------|
| demo | 0.29 s | 0.02 s (17 ×) | 0.07 s (4 ×) |
| studio | 4.5 s | 0.36 s (13 ×) | 2.9 s (1.6 ×) |
| interior | 5.3 s | 0.20 s (27 ×) | 1.4 s (4 ×) |
| dense | 2.1 s | 0.28 s (8 ×) | 1.5 s (1.4 ×) |
| pictures | 4.6 s | 0.64 s (7 ×) | 4.8 s (1.0 ×) |
| daylight | 2.3 s | 0.16 s (14 ×) | 1.1 s (2 ×) |
| motion | 4.3 s | 0.51 s (8 ×) | 3.8 s (1.1 ×) |
| wax | 5.7 s | 0.88 s (6 ×) | 7.2 s (0.8 ×) |

**Changed in this step:**

| | Before | After |
|-|--------|-------|
| wax, NVIDIA | 1.49 s | 0.88 s |
| wax, AMD | 13 s | 7.2 s |
| wax, processor | 7.0 s | 5.7 s |
| The denoiser at 1280 × 720 | 0.8 s | 0.22 s |

- **Wax**: a ray inside looks only as far as its step goes, not for what lies
  behind the object. The pictures are the same.
- **The denoiser** weighed every neighbour twice, once for the light and once for
  its noise. It now does it once, leaves early what cannot count, and shares all
  of its work between the threads. The result is the same to the last bit.
- **The pictures shown while a render runs** are made without the denoiser's
  data, which nobody looks at before the end: at 1280 × 720 that was 0.4 s of each
  frame of a movie.
- **Asking every ray how far it looks** cost the processor 5 % in scenes that have
  no wax. The rays inside have a function of their own instead. Against 1.6, taking
  turns: the title 1.16 s (1.6: 1.19 s), the demo scene 0.54 s (0.56 s), with
  the same pictures to the last byte.

**Looked at and left as it is:**

- **Foliage** (D68). With an experiment that knew the leaves' outline by
  calculation instead of asking the picture, pictures took 0.48 s instead of
  0.66 s. A table of the parts of a leaf known to be there or not would gain less
  than that and need memory and time to build. It is not worth it at 7 times the
  processor's speed.
- **Things that move**: reading a moving triangle's corners in another order took
  0.54 s instead of 0.51 s.

**A movie**, the *Animated Title* of File ▸ New from Example (1280 × 720, 32
samples, denoised, MP4):

```sh
cargo test --release -p grid4d-ui --test acceptance_21 -- --ignored --nocapture
```

| 40 frames, from the 60th on | Time | A frame |
|-----------------------------|------|---------|
| Processor | 225 s | 5.6 s |
| Graphics card, from its first use in the program | 45 s | 1.1 s |

Five times as fast, where three was the goal. Before this step a frame took 7.1 s
and 1.9 s. Of the card's 1.1 s, 0.5 s are the samples; the rest is the
processor's work, half of it the denoiser. In three frames saved as PNG at most
0.004 % of the pixels differ.

**The viewport beside a render**, 10 000 objects on the same card:

```sh
cargo run --release --example stress -- target/stress
cargo test --release -p grid4d-ui --test budget -- --ignored --nocapture the_viewport_beside
```

| | A frame | At worst |
|-|---------|----------|
| Nothing rendering | 14 ms | |
| Beside a final render | 29 ms (34 a second) | 50 ms |
| Beside the Render View | 26 ms (38 a second) | 76 ms |

The goal was 33 ms on average, and it is met. The 16 ms of 21.6 were measured by
a trial program on a day when the card drew the same scene alone in 9 ms; why it
took 14 ms this time was not found. The test is now part of the repository.

## Characters (Grid4D 1.8, step 22.1: before Phase 22)

Measured on 2026-12-26 on the reference laptop, plugged in, with Rust 1.101.0
and NVIDIA driver 610.91 (Vulkan); some other programs were open. One polygon
object under an animated Bend, so its shape changes in every frame as a
character's does, beside a chain of 100 animated objects. The numbers are the
means of two runs of 180 frames, each frame waited for on the card.

```text
cargo test --release -p grid4d-ui --test budget -- --ignored --nocapture a_character
```

| Polygons | Evaluation (the Bend) | Drawing | A frame | |
|----------|-----------------------|---------|---------|-|
| 10 000 | 1.3 / 1.2 ms | 8.6 / 10.9 ms | 9.9 / 12.1 ms | 83 – 101 fps |
| 50 000 | 4.1 / 3.5 ms | 23.5 / 22.7 ms | 27.6 / 26.2 ms | 36 – 38 fps |
| 200 000 | 11.3 / 12.5 ms | 79.4 / 82.7 ms | 90.9 / 95.4 ms | 11 fps |

Bending is not the problem. The card draws a still mesh of 1 000 000 triangles in
2.8 ms ([1.6](#animation-and-movies-grid4d-16-step-208)), so nearly all of
*Drawing* here is the processor preparing the changed mesh: every polygon
triangulated again, its normals found on one thread, and new buffers made for it.

**Target for 1.8:** 50 000 polygons and 60 joints at 60 frames a second
(16.7 ms), with nothing allocated per frame. Step 22.3 keeps the triangles and
buffers of a mesh whose points only moved (D84), which also helps the deformers
that exist.

### With skins (step 22.3)

Measured on 2026-12-27 the same way, twice, while another 3D program kept the card
60 – 80 % busy, so an idle machine is a little faster. The first row of each size is
the object under a Bend from the table above. The others are the same mesh bound to
60 turning joints, at most four a point, with either method of the Skin.

| Polygons | Shape | Evaluation | Drawing | A frame | | Before |
|----------|-------|------------|---------|---------|-|--------|
| 10 000 | Bend | 1.0 / 0.8 ms | 2.5 / 2.2 ms | 3.5 / 3.0 ms | 288 – 337 fps | 9.9 / 12.1 ms |
| | Skin, Linear | 1.0 / 0.8 ms | 2.4 / 2.2 ms | 3.4 / 3.0 ms | 293 – 338 fps | |
| | Skin, Volume | 1.3 / 1.0 ms | 2.6 / 2.3 ms | 3.9 / 3.3 ms | 256 – 305 fps | |
| 50 000 | Bend | 2.5 / 2.3 ms | 5.6 / 5.6 ms | 8.2 / 7.9 ms | 123 – 127 fps | 27.6 / 26.2 ms |
| | Skin, Linear | 1.4 / 1.5 ms | 5.5 / 5.7 ms | 6.9 / 7.2 ms | 139 – 145 fps | |
| | Skin, Volume | 2.6 / 3.2 ms | 5.8 / 6.0 ms | 8.4 / 9.2 ms | 109 – 119 fps | |
| 200 000 | Bend | 8.2 / 10.0 ms | 18.2 / 19.2 ms | 26.4 / 29.2 ms | 34 – 38 fps | 90.9 / 95.4 ms |
| | Skin, Linear | 5.0 / 3.7 ms | 20.0 / 17.4 ms | 25.0 / 21.2 ms | 40 – 47 fps | |
| | Skin, Volume | 10.3 / 9.2 ms | 19.4 / 18.5 ms | 29.7 / 27.6 ms | 34 – 36 fps | |

The target is met with room: 50 000 polygons and 60 joints take 7 – 9 ms of the
16.7. A mesh that moves keeps its triangles and buffers, and only its points and
normals are written, so the Bend plays three times as fast as before. Evaluating a
skin that plays, and getting its frame ready for the renderer, allocates nothing
(`crates/render/tests/steady_frame.rs`).

Automatic weights for the 60 joints, found once when a mesh is bound: 0.06 – 0.08 s
for 10 000 polygons, 0.4 s for 50 000, 2.0 – 2.3 s for 200 000. Meshes of more than
5 000 points are done beside the window, with a bar and *Cancel*.

### Painting weights (step 22.4)

The same mesh of 50 000 polygons and 60 joints, bent, with the brush going round over it
and a new stroke every second. A frame is the whole viewport: input, the dab, the weights
put into the document, the mesh bent and drawn, waited for on the card. Measured on
2026-12-27, twice, with another 3D program keeping the card over 80 % busy.

| Painting | Mean | Slowest | Pressing | Letting go |
|----------|------|---------|----------|------------|
| One joint shown | 10.0 / 10.1 ms | 14.4 / 14.7 ms | 13.8 / 13.1 ms | 12.9 / 13.1 ms |
| All joints shown | 11.4 / 11.6 ms | 17.0 / 19.6 ms | 13.9 / 13.4 ms | 14.9 / 14.7 ms |
| Both sides (Mirror X) | 10.1 / 10.2 ms | 43.6 / 43.9 ms | 43.6 / 43.9 ms | 12.6 / 12.0 ms |

The target was 16.7 ms. The slowest frame of *Both sides* is the first press, which finds
the partner of every point once. It is kept until the mesh changes.

```text
cargo test --release -p grid4d-ui --test budget -- --ignored --nocapture painting_the_weights
```

### Poses: IK, constraints and Target tags (step 22.5)

What working out all tags costs before anything else is evaluated, on one processor
thread. Each character has 60 joints, two legs of two bones and two arms of eleven with a
goal and a pole each, a head that looks at the next character, something held in both
hands, and hips that move, so every pose is new in every frame. Medians of 200 frames,
measured twice on 2026-12-27.

| Scene | Poses | Slowest frame |
|-------|-------|---------------|
| 1 character | 0.02 / 0.02 ms | 0.15 / 0.12 ms |
| 20 characters | 0.33 / 0.33 ms | 0.64 / 0.53 ms |
| 100 characters (6 000 joints) | 1.72 / 1.73 ms | 2.75 / 2.84 ms |
| 10 000 objects without such tags | 0.015 / 0.016 ms | |

The playing character of step 22.3 (50 000 polygons, 60 joints) is as fast as before: with
the card idle this time, 5.6 ms a frame with a Linear skin and 6.6 ms with Volume. Playing a
scene with IK, constraints and Target tags allocates nothing.

```text
cargo test --release -p grid4d-ui --test budget -- --ignored --nocapture a_crowd
```

## Benchmarks

`cargo bench -p <crate>` runs a crate's `criterion` benches (CI only builds
them: `cargo bench --workspace --no-run`). Median times on the reference
machine:

| Bench | Crate | Time |
|-------|-------|------|
| Topology of 1 M triangles | geom | 57 ms (580 ms before 14.4) |
| BVH of 1 M triangles | geom | 270 ms (348 ms before 14.4) |
| Triangulating 1 M triangles (Phong) | geom | 54 ms |
| Subdividing 250 k quads into 1 M | geom | 32 ms (74 ms before 14.4) |
| Unwrapping 16 k quads over hills in one piece (LSCM) | geom | 1.8 s |
| Evaluating 10 000 objects after an edit | eval | 1.2 ms |
| Evaluating the next frame, 1 000 of 10 000 animated | eval | 2.2 ms |
| Subdivision Surface, 3 levels over a 6 × 6 × 6 cube | eval | 3.4 ms |
| Extrude of a 20-letter text | eval | 2.6 ms |
| Cloner of 1 000 cubes after an edit | eval | 0.13 ms |
| Extracting 10 000 objects (orbiting / selection toggled) | render | 1.1 / 1.3 ms |
| Component overlay of 1 M triangles (points / edges / polygons) | render | 14.8 / 10.4 / 8.2 ms, once per change |
| Loading / saving a 50 MB `.g4d` (in memory) | io | 0.45 s / 1.5 s |
| Demo scene: building its BVH / rendering 320 × 180 at 4 samples | raytrace | 0.24 ms / 4.0 ms |
| A thousand falling cubes (one frame) | sim | see `cargo bench -p grid4d-sim` |

## What changed in 14.4

- **Topology without hashing** (`grid4d_geom::Topology::build`): edges were
  found through a hash map of point pairs and orientation through a hash
  set of directed edges — 580 ms for a million triangles, paid the first
  time a mesh enters a component mode or a modelling tool. Corners are now
  grouped by their edge's lower point (a counting sort) and an edge's
  earlier corners found among that point's few: 57 ms, the same edges in
  the same order (a test compares both ways on every test shape and on
  random, non-manifold meshes). Subdivision, which builds topology, went
  from 74 to 32 ms.
- **BVH build** (`grid4d_geom::Bvh::build`): the triangles' boxes now move
  with them while the median split reorders them, instead of being looked
  up through an index on every comparison: 348 → 270 ms (the first click on
  a large mesh).

## Not measured

- The graphics card's own time per frame: the readout's parts are processor
  time; the time between frames includes the card's work only when it is
  the bottleneck (it was not, in any scenario above).
- Scenes filling the whole view with a million triangles: the test driver
  could not move the view (the window took no mouse input from it), so the
  sphere was measured at its starting size.
- macOS and Linux: the budget is promised on the reference machine; other
  systems are expected to be in the same range and are checked when the
  packages are tried (14.6).
