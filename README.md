<img src="assets/icon/grid4d.svg" alt="" width="96" align="right">

# Grid4D

A free, open-source 3D content creation suite for Windows, macOS and Linux:
model, animate, simulate and render in a calm, familiar layout — one viewport,
an Object Manager, an Attribute Manager and a timeline. Written in Rust.

<a href="https://buymeacoffee.com/mitsislav"><img src="https://cdn.buymeacoffee.com/buttons/v2/default-yellow.png" alt="Buy Me a Coffee" height="40"></a>

![The Grid4D workspace: clones moved by an effector, extruded text, a smoothed cube and a bent column, with shadows and ambient occlusion](docs/screenshot.png)

## Download

Get the package for your system from the
[latest release](../../releases/latest):

| System | Package |
|--------|---------|
| Windows 10 or later | `…-windows-x64.msi` (installer) or `…-windows-x64.zip` (unpack and run `grid4d.exe`) |
| macOS 11 or later (Apple silicon and Intel) | `…-macos-universal.dmg` — drag Grid4D into *Applications* |
| Linux (64-bit) | `…-linux-x64.AppImage` (make it executable and run it) or `…-linux-x64.tar.gz` |

The packages are not code-signed yet. On Windows, if SmartScreen warns, choose
**More info ▸ Run anyway**; on macOS, right-click Grid4D in *Applications* and
choose **Open** the first time. You need a graphics card with Vulkan,
Direct3D 12 or Metal (any from the last decade).

## What it does

- **Modelling** — parametric primitives; polygon modelling in Points, Edges
  and Polygons modes (extrude, inset, bevel with custom profiles, bridge,
  loop, line and plane cuts, slide, the Polygon Pen, mirror, array, extrude
  along a spline, weld, melt, dissolve, optimize) with snapping and soft
  selection; live Booleans, Symmetry, Instances, Join and Reduce;
  Subdivision Surfaces with edge creases; hard edges and weighted normals.
- **Sculpting and painting** — shape a mesh in layers with thirteen
  brushes, masks and symmetry. Bake fine detail into normal and
  displacement maps. Paint vertex colours and deformer weights.
  [Try the illustrated walkthrough](docs/manual.md#1117-sculpt-and-paint-a-creature).
- **Splines** — spline shapes, the Pen, point and handle editing; Spline
  Booleans; surfaces from splines: Extrude, Lathe, Sweep, Loft; 3D text.
- **Deformers and clones** — Bend, Twist, Taper, Bulge, FFD, Wrap, Follow
  Spline, Displace, Project to Surface, Smooth, Explode and Point Offsets; a
  Cloner (linear, radial, grid, on a surface or scattered over it, along a
  spline, honeycomb), a Matrix, Text Clones and Fracture, with eleven
  effectors (Plain, Random, Picture, Formula, Step, Time, Look At, Spacing,
  Volume, Along Spline, Copy From, Delay), Clone Selections and Trails —
  all live and non-destructive.
- **Fields** — shapes, random, noise, formula and picture fields stacked
  in layers with blend modes, steering effectors, deformers and Vertex
  Maps.
- **Animation** — keys on positions and on object parameters, Autokeying,
  the timeline, an F-Curve editor and a Dope Sheet with the keys of every
  object; objects and cameras that ride a spline; a sound with its waveform
  under the frames.
  [Make a ten-second title](docs/manual.md#108-a-ten-second-title-step-by-step).
- **Starter scenes** — an animated title, a product turntable, a camera on
  rails, a looping grid and a wall of blocks, ready to change and render.
- **Simulation** — rigid and collider bodies on objects and on clones,
  cached and saved with the document.
- **Materials and UVs** — one principled material with pictures on every
  channel (colour, roughness, metallic, normal and bump, emission, cut-outs,
  glass, clear coat), layered Material tags with projections, a Texture
  Manager, and a UV Editor with unwrapping, relaxing and packing.
- **Rendering** — a viewport with textures, shading modes, shadows, ambient
  occlusion, a daylight sky, up to four views and scene cameras; a built-in
  path tracer that runs on your graphics card, or on the processor with the
  same picture, with area lights, a sky and HDR surroundings, light linking,
  depth of field and motion blur, subsurface scattering and displacement,
  adaptive sampling and a denoiser; an interactive Render View, a render
  region, a Picture Viewer, a Render Queue, stills and animations to PNG or
  OpenEXR with render passes, and movies with sound (MP4, MOV).
- **Workspace** — dockable layouts, Layers, Takes, Preferences, Dark /
  Darker / Light themes, English and Greek.
- **Files** — the documented `.g4d` format; glTF 2.0 and OBJ import and
  export, with materials and pictures, glTF with object animation too.
- **Extending** — scripts in [Rhai](https://rhai.rs) with a Script Manager;
  plugins written in Rust.
- **Peace of mind** — undo for every change, autosave with recovery after a
  crash, local crash reports (never sent anywhere).

![The same scene rendered with the built-in path tracer](docs/images/render.png)

## Documentation

- [User manual](docs/manual.md) — every tool and command, with pictures.
- [Scripting](docs/scripting.md) and [writing plugins](docs/plugins.md).
- [The `.g4d` file format](docs/FILE_FORMAT.md), so other programs can read
  and write it.
- [Changelog](CHANGELOG.md) and the [plan](docs/IMPLEMENTATION_PLAN.md),
  including what comes after 1.7.
- [Architecture](docs/ARCHITECTURE.md) — how the code is organised, for
  contributors; [performance](docs/performance.md) — what is measured.

## Building from source

You need Rust **1.95 or newer** (`rustup update stable`); on Windows also the
MSVC build tools, on Linux the usual X11 / Wayland and ALSA development
packages (`libxkbcommon-dev`, `libwayland-dev`, `libx11-dev`, `libasound2-dev` …). Then:

```bash
cargo run --release
```

The first build takes a few minutes. `cargo test --workspace` runs the tests;
[CONTRIBUTING.md](CONTRIBUTING.md) explains the rest.

## Reporting problems

If something goes wrong or could be better, please
[open an issue](../../issues/new/choose) with your system, graphics card,
the version from **Help ▸ Keyboard Shortcuts & About**, and what you did. If
Grid4D stopped unexpectedly, it wrote a crash report on your computer and
points to it on the next start — attaching it helps a lot.

## Support

Grid4D is free and developed in spare time. If you find it useful, you can
[buy me a coffee](https://buymeacoffee.com/mitsislav) — thank you! Trying it
and reporting what goes wrong helps just as much.

## Legal

Grid4D is an independent open-source project whose workflow is inspired by
Cinema 4D. It is not affiliated with or endorsed by Maxon. Cinema 4D is a
trademark of Maxon Computer GmbH. All icons and artwork in this repository
are original.

Licensed under either of the [Apache License, Version 2.0](LICENSE-APACHE) or
the [MIT license](LICENSE-MIT), at your option. The third-party software
Grid4D contains is listed in
[`assets/THIRD_PARTY_LICENSES.txt`](assets/THIRD_PARTY_LICENSES.txt).
