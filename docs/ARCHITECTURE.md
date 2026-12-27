# Grid4D architecture

How Grid4D is put together, the rules every change follows, and where to add
things. For what is planned next, see [`IMPLEMENTATION_PLAN.md`](IMPLEMENTATION_PLAN.md);
for how to use the application, the [manual](manual.md).

## The crates

Grid4D is a Cargo workspace. Each layer is a crate, and dependencies point one
way only — from the interface down to geometry — so the compiler enforces the
layering. The main line:

```
grid4d-geom ◀── grid4d-scene ◀── grid4d-eval ◀── grid4d-render ◀── grid4d-ui ◀── grid4d
 (geometry)       (document)      (evaluation)      (viewport)      (interface)   (binary)
```

| Crate | What it does | Uses (Grid4D crates) |
|-------|--------------|----------------------|
| `grid4d-geom` | Geometry: polygon meshes (n-gons), topology, normals, triangulation, BVH (median or surface-area build), primitives, splines, the maths of deformers, Cloner layouts (rows, circles, grids, honeycombs, points on a surface or scattered over it by area, along a curve; each clone's place as a UV), surfaces from splines, mesh operations (extrude, bevel, cuts, …), UVs (projections, checks, islands, unwrapping by LSCM, relax, pack), mesh booleans (`boolean`: plane-based, every sign exact through `exact`'s intervals and expansions; only the triangles near the cut are cut, faces merged back), mirroring welded at a plane (`symmetry`), flat shapes combined from closed splines (`spline_boolean`), meshes made lighter by quadric edge collapses, ordered once and replayed to any share (`reduce`), soft-selection weights by distance through space or along the edges (`soft`), points and loops slid along their edges (`ops::slide`), plane cuts, mirrors, arrays, extrusions along a path and drawn polygons (`ops::plane_cut`, `ops::shape`), bevel profiles and patched mitres, semi-sharp creases in subdivision, weighted normals and meshes split along hard edges, the whole-mesh deformers (`deformers`: wrap, path following, noise and picture displacement, projection onto a surface, Taubin smoothing, explosion), the effectors' settings and the Spacing effector's neighbour grid (`effector`, `spacing`), following a target late or with a spring (`follow`), Voronoi cells and fracture pieces (`fracture`), noise (`noise`: value and gradient), fields and field lists sampled in batches with caller-owned buffers (`field`: shapes, sources, remapping, modifiers, blend modes; a list's layers name field objects by their owner's reference type), and the formula language compiled once to a stack program (`formula`) | — |
| `grid4d-text` | Glyph outlines of the built-in font, for Text splines | geom |
| `grid4d-scene` | The document — the single source of truth: the scene graph, object kinds and parameters, tags, animation tracks, materials, textures, layers, takes, render and simulation settings, and `SceneEdit` (every undoable change). No GPU, no interface, no file formats | geom |
| `grid4d-plugin` | The plugin API: parameter descriptions, generator / deformer / command traits, the registry | geom, scene |
| `grid4d-eval` | What is shown at a frame: world matrices, drawables, pick shapes, the Material tags reaching each object (material layers), generated and deformed meshes (deformers get the whole mesh and their links resolved: a path, a target, a grey picture handed in by the editor), clones of Cloners, Matrices (placements only, built first) , Text Clones (letters, words or lines extruded once per settings) and Fractures (connected parts or Voronoi cells cut once per inputs) (each effector's field list resolved — field objects where they are at the frame, Clone Selection layers from the Cloner's tags — and sampled once per Cloner for all its clones, then each effector's own rule: a picture, a step, time, a volume, turning towards a target, spacing, a spline, another Cloner's clones; per-clone UVs, weights and visibility in reused buffers, hidden clones making no instances), lights (and which linked lights skip each object: a 64-bit mask), the surround (the topmost visible Sky or Environment; `sky`: the daylight model, equirectangular mapping, spherical-harmonic ambient light) — cached, and skipped when nothing changed | geom, text, scene, plugin |
| `grid4d-render` | The wgpu viewport: per-frame extraction, mesh cache, shading modes, textures (pictures handed over by the interface, a bind group per textured material), shadows, SSAO, a Sky's or Environment's background pass and ambient light, picking, snapping. Reads the evaluated scene, never the document (the materials' texture slots come with the frame) | geom, scene, eval |
| `grid4d-raytrace` | The final renderer: a deterministic CPU path tracer over the evaluated scene, with the document's materials (Material tags as layers), the texture pictures the interface hands over and glass; lights with a surface (area lights, glowing surfaces) sampled from one table by power, and the surround (Sky, Environment) by importance over its brightness, with multiple importance sampling; a thin lens and motion blur (triangles at moments of the shutter, blended per sample); render passes gathered beside the picture (light by kind and by light group, first-hit data, IDs by vote); adaptive sampling (pixels stop once clean); a denoiser (an à-trous filter guided by the first surface's colour, normal and depth); the scene packed as plain tables for the graphics card (`pack.rs`; layers, materials and pictures in `details.rs`; only what moves is there once more per moment of the shutter). A scene built after another takes over what is the same (`shape.rs`: the triangles in the world and their hierarchy, the corners' data, a surround's table) | geom, scene, eval |
| `grid4d-raytrace-gpu` | The same path tracer on the graphics card: `path.wgsl` follows the processor's paths with its random numbers, in short dispatches on a device of its own, and adds the samples to the processor's own `Progressive`, which decides (adaptive sampling) and makes the picture. Pictures of materials stay on the card between the frames of a render, and a frame made from the one before (`Frame::next`) copies only the tables that changed. A shader is built for what a render needs (triangles that move, light scattered inside objects, light split for the passes), so the rest does not pay for it. Each is used only after it rendered the trial scenes (`grid4d_raytrace::proof`) as the processor does ([spec](reference/render-gpu.md)) | raytrace, scene |
| `grid4d-sim` | Rigid-body simulation, cached per frame; the only crate that sees `rapier3d` | geom, scene, eval |
| `grid4d-io` | `.g4d` files (a versioned zip: JSON, binary meshes, embedded pictures), glTF (with object animation) and OBJ import / export, PNG and multi-layer OpenEXR out, texture pictures in (decoded with mip-maps) | geom, scene |
| `grid4d-script` | Rhai scripts working on a copy of the document | geom, scene, plugin |
| `grid4d-ui` | The egui interface: panels, theme, icons, shortcuts, commands, undo history, translations, autosave, crash reports, texture pictures loaded and material previews rendered in the background, the UV Editor, renders in the background and the Render Queue (kept by the app) | all of the above |
| `grid4d` | The binary: the window, start-up (the logger and the panic hook first), settings kept between sessions, the list of built-in plugins — the interface itself is `grid4d_ui::shell::Shell` | ui, scene, plugin, plugins |
| `plugins/*` | The example plugins: Gear, Wave, Scatter | plugin, geom, scene |

## How a frame works

1. **Input** — panels draw with egui and, instead of changing the document
   structurally, push `EditorCommand`s (create, delete, select, reparent, run a
   tool …). Plain value edits (a field being dragged) may write the document
   directly, and are recorded as one undo step when the interaction ends.
2. **Commands** — once per frame, `commands::apply_pending` applies the
   queued commands. Every document change becomes `SceneEdit`s applied through
   `Document::apply`, which returns the exact inverse; `History` keeps the
   inverses as undo steps.
3. **Evaluation** — `EvaluatedScene::update` re-evaluates only when the
   document's revision or the frame changed: animation, generators, deformers,
   clones, the simulation's poses.
4. **Rendering** — `FrameData::extract` turns the evaluated scene into GPU
   instances; `ViewportRenderer::render` draws each view into its own texture,
   which egui shows.

## Rules

**One source of truth.** The document (`grid4d-scene`) holds the data; the
editor's own state — selection, tool, modes, undo history — lives in
`EditorState`. Nothing else keeps copies that could drift.

**Every change undoes.** A document change is a `SceneEdit` (add a variant and
a case in the random undo / redo test for a new kind of change), recorded
through `commit` as one step. A panel never changes the document without
either an `EditorCommand` or a live edit followed by `CommitLive`. A second
random test (`crates/ui/src/random_commands.rs`) drives long sequences of
`EditorCommand`s, undos and redos through `commands::apply_pending` and
checks that a history state always shows the same document — add a case
there for a new command.

**Read without touching.** Code that only reads uses `Scene::get`, never
`get_mut`: every `get_mut` bumps the revision and makes evaluation run again.
A test draws every panel on idle frames and fails if the revision moves.

**Objects by id.** Objects are referred to by `NodeId` (a generational key),
never by index or reference. Deleting is a soft delete (`detach`), so undo
brings back the same ids.

**The hot path does not allocate.** Everything that runs every frame for the
viewport — evaluation, extraction, the renderer, picking, gizmo maths —
reuses its buffers (`clear()` keeps capacity), never calls `format!`,
`collect()` or `Box::new`, and grows GPU buffers geometrically. Tests guard
the buffers (`extract_reuses_capacity`), and `crates/render/tests/steady_frame.rs`
counts allocations over whole frames of 10 000 objects (playing, orbiting,
selecting): there must be none. The budget (frame rates, opening times) and
its measurements are in [`performance.md`](performance.md); `criterion`
benches live in each crate's `benches/` (`cargo bench -p <crate>`), and
`cargo run --release --example stress` writes the scenes it is measured on.

**Safe and explicit Rust.** No `unsafe` (forbidden workspace-wide), no
`unwrap()` / `expect()` outside tests, conversions with `try_from` unless
lossless, closed sets as enums matched exhaustively (no `_ =>` that would hide
a new variant). `cargo clippy -- -D warnings` must pass.

**Shaders** are WGSL files validated in `cargo test`; every `#[repr(C)]` struct
shared with a shader has a size test.

**One picture, two renderers.** `path.wgsl` mirrors `grid4d-raytrace` step by
step. A change to how light is computed is made in both, and the pictures are
compared pixel by pixel on a real card before it lands:
`cargo test --release -p grid4d-raytrace-gpu -- --ignored`. The card renders
every scene and every pass; something new in the processor's renderer comes with
its counterpart in the shader and, when it is a new kind of thing, with a place
in the trial scenes (`proof.rs`).

**The card is a help, never a condition.** Final renders ask
`ui/src/render_card.rs` for a card frame by frame (`Device`); whatever goes
wrong there, the processor renders the frame from its first sample and the
render finishes. Tests have no cards (`Renders::use_graphics_cards` is called
by the binary alone); they play one with the `Card` trait, a failing one too.

**From a change to a picture.** The Render View's worker
(`ui/src/render_view.rs`) keeps the built scene and the card's frame, and makes
the next ones from them. What is the same is found by comparing what it is made
from, never by what the user did. A card is got ready on a thread of its own
while the processor renders, and the first picture of a start is always
finished, so a drag is followed instead of waited for.

**Per-point snapshots.** For sculpt and paint data, `grid4d_geom::chunked`
shares a table of reference-counted slices. Each slice holds 4,096 values
except for a possible shorter tail. The first write after a snapshot
detaches the table and the touched slice. Mesh handles keep their existing
whole-mesh snapshots. The file format is independent of chunk size.

**Live sculpting.** The active viewport owns a `sculpt::Session`.
`grid4d_geom::sculpt::Surface` holds the working positions, edge and
face adjacency, a triangle BVH and its point-to-leaf index. Each dab
refits affected leaves and ancestors. Incident faces refresh their
area vectors and unit normals. The renderer coalesces adjacent dirty
pages of 128 corners or line vertices before writing to the GPU.
The document stays unchanged until release. Esc restores each touched
point from its first value in the stroke and patches the same buffers.

A completed stroke writes the changed offsets and any new tag in one
`SetData` recorded by `CommitLive`. The session snapshots positions
once on release. Mesh clones share face indices, face starts and UVs
until those arrays change. Evaluation adopts the snapshot for that base
mesh and tag, and the renderer re-keys the existing buffers. Component
editing keeps the original mesh. Generator inputs include the Sculpt tag
so a change invalidates their results too.

**Brush settings.** `ui::brushes::BrushBank` remembers settings and a
stamp choice per brush for the session. Named presets live in
`Preferences`. They identify a texture by name and occurrence, so no
document ID enters preferences. `TextureCache` converts the selected
picture once per texture version. Pointer motion is filtered before
spacing and supplies the orientation of the image. `Surface::apply`
reads a stamp and a callback for the active layer's contribution. Erase
subtracts that contribution from each touched point's initial position.
Layer and non-accumulating strokes track peak influence until release.

`examples/sculpt_view.rs` drives the native editor with a continuous
Draw stroke. It checks that release produces a single undo step and
measures [frame times at three zoom levels](performance.md#release-measurements-199).

**Masks and symmetry.** Each Sculpt level has one shared
`Chunked<f32>` mask. A session tracks the original weights of touched
points until release. Mask strokes update dirty corner pages without
refitting positions or replacing the evaluated mesh. A separate GPU
draw key isolates the working surface. Sculpt vertices encode protection
outside the tangent handedness range, decoded before interpolation.
The shader darkens shaded fragments. The document keeps no viewport
colour changes. The common brush query reflects centres in object space,
partitions overlapping neighbourhoods at the planes and filters normals
against the local camera. All copies sample before the first write.
`Sculpt::carry_mask` shares complete chunks downwards and interpolates
edge and face weights upwards. Transfers and whole-mask operations use
the same undoable tag commands as levels and layers.

**Vertex colours.** Each named `VertexColour` holds a chunked array of
linear RGBA values in base point order. The Paint session shares the
sculpt stroke sampler and mirrored point queries. Smooth collects all
neighbour values before writing. Release commits the changed tag and
Escape discards the private snapshot. Modelling follows the point origins
in `Rebuilt`, with white for a new point. Finer sculpt levels retain the
old points and average colours for new edge and face points.

Evaluation expands point values in drawn corner order, retaining the
same value on both sides of UV seams and hard edges. The viewport batches
each source and material once in a vertex-stage storage buffer. The
instance colour's fourth component holds the negated offset or 1 for an
ordinary draw. The shader adds the vertex index to the offset. The tracer
keeps colour samples in triangle order, interpolating them with the hit
weights. Both multiply the textured base by the interpolation from white
to RGB at the sampled alpha. Paint displays the layer unlit on white.

**Weight painting.** Stored Vertex Maps and resolved weight layers share
`Chunked<f32>` buffers. The archive still uses the v7 list of floats and
a missing tail means zero. A field-driven map has no writable buffer.
`ui::painting` resolves the selected tag or a unique layer of the requested
kind. Each changed frame publishes a `SetData` edit, which invalidates
dependent field evaluations. A field-driven map can also read a stored
map. Resolving only stored inputs inside such a list prevents cycles.
The stroke keeps its starting hit mesh so a new deformed mesh cannot
reset the spacing or peak influence history.
Release records the original data once through `CommitLive`. Cancellation
reinstates it immediately. `PaintPreview` expands weights in face corner
order through the field preview's `value_colour` ramp. Scripts use the
same tag data through the document copy's reversible edits.
A Sculpt tag in any Take keeps the shared base topology locked, including
when a tag override hides that Sculpt tag in the current Take.

**Sculpt baking.** `ui::baking` snapshots the polygon object and validates
the level pair, UVs and image size before starting a worker. It builds both
levels through `grid4d_eval::sculpt_surface`, sharing the renderer's
level-zero hard edges and hidden faces. `geom::bake::project` samples the
low mesh at pixel centres using the renderer's corner normals and UV
tangents. The high mesh BVH supplies triangle indices and barycentric
weights for the closer of the two opposite rays. Padding grows from hits
into empty pixels and leaves misses neutral. The worker reports progress
and checks for cancellation between stages, during projection and while
growing the padding.

`io::picture` encodes linear 16-bit PNGs and signed float EXR heights.
The existing texture table carries both embedded and linked outputs.
Only the completion command can apply results. It checks the input object
again, groups texture, material and node edits into one atomic history
step and releases ownership of the new files. Dropping a rejected result
removes files created for that job. Undo keeps accepted files for Redo.

**Sculpt levels.** `grid4d_geom::multires::Levels` subdivides a base mesh
up to six times (Catmull-Clark, creases and hard edges kept, old points
first) and keeps each level's topology, crease sharpness and faces;
`reconstruct` rebuilds a level from base points and per-level offsets,
turning finer offsets from the smooth surface's local frames. The scene's
`Sculpt` tag holds layers of offsets per level (`Chunked<Vec3>`) and the
Edit, View and Render choices; `SceneEdit::SetData` refuses a mesh whose
faces would no longer fit the tag. Evaluation keeps one `SculptMesh` per
sculpted object (its `Levels` reused while base and creases stay) at the
level its use asks for: View in the editor, Render for renders and
whatever `EvaluatedScene::set_sculpt_level` says (export, Current State),
Edit for the object being sculpted. The UI's `sculpting.rs` turns the
tag's commands into document edits. Generator inputs, including nested
generators and Fracture pieces, use the requested sculpt level before
the cache lookup. Hard edge changes invalidate the subdivision cache.

**Joints.** A joint is an ordinary object (`ObjectKind::Joint`) without a
mesh. Evaluation lists the shown ones with the joint above each
(`EvaluatedScene::joints`); the viewport paints bones from that list over the
finished picture and picks them on the screen, so renders never see them. The
maths of aligning and mirroring is pure (`grid4d_geom::joints`);
`ui/src/skeleton.rs` turns it into edits. A joint's Z axis points along its
bone, so that P bends a limb; a mirrored joint takes the same P.

**Poses.** Along Path, Constraint, IK and Target tags change where an object is
shown, never the document. `grid4d_eval::Poses` (`poses.rs`) works out all of
them before the walk that builds meshes, so generators, deformers, skins and
renders read one answer. Each tag waits for the objects it refers to, found by
following their links; tags that wait for each other in a circle do nothing and
are reported (`Poses::is_waiting`), and the tags' pages say so. Code that asks
where an object *is shown* asks the poses, not `Scene::world_matrix_at`: the UI
gets them with `commands::posed` or from the viewport's evaluated scene.
`Poses::own_world` is the place without the object's own tags, which its numbers
and the gizmos of what no tag decides belong to. The maths is pure: `grid4d_geom::ik`
bends chains, `scene/pose.rs` holds the tags and how a Constraint keeps its
distance. The simulation comes after the poses and is laid on top.

**Skins.** A Weights tag on a mesh holds, for each joint, the place it had when
the mesh was bound and its share of every point, in blocks that copies of the
mesh share (`geom::Chunked`). The Skin deformer turns the tag into a table once
(`grid4d_geom::skin::Table`) and moves the points with it in every frame.
Automatic weights (`skin_weights.rs`) spread from the bones over the surface: a
sparse system per joint, solved on background threads (`ui/src/binding.rs`).
Painting them is the brush of vertex colours and maps with another target
(`PaintKind::Joints` in `ui/src/painting.rs`): a dab gives a point's share to one
joint and takes it from the others (`grid4d_geom::skin_paint`), on the mesh as it is
bent; the other side is found on the unbent one. `ui/src/joint_weights.rs` holds
what works on a whole tag: locks, mirroring, clearing small weights.
Modelling tools carry the weights as they carry selections. A mesh a deformer
moved remembers the one it was made from (`MeshHandle::rest`), so the viewport
keeps its triangles and buffers and sends only the vertices again
(`ViewportRenderer::take_over`); the path tracer cuts it into the same triangles.

**Files.** A released `.g4d` version never changes. The current module
(`io/src/v10.rs`) reads and writes. Older archives pass through JSON
upgrades one version at a time (`v3.rs` through `v9.rs`). Each frozen
version describes how to reach the next. The shared `upgrade.rs` drops
fields ignored by the old reader and rejects new enum values.
Loading never trusts sizes a file claims and rejects
numbers that are not finite. Files are read through `grid4d_io::read_file`
(the memory reserved first, so a file too large is an error, not an abort)
and written to a temporary file that replaces the old one only when complete.

**Movies.** `grid4d_io::MovieWriter` encodes one picture at a time (AV1 with
`rav1e`, or JPEG) and writes the MP4 or MOV container itself. A render's
worker owns the writer (`ui/src/movies.rs`) and adds each frame as it
finishes, so the interface never waits for the encoder. `Renders` keeps a
shared progress of every movie until it has ended. A stopped render, and
quitting, therefore still leave a complete file, and a new render of the
same file starts after the stopped one is complete.

**Sound.** `grid4d_io::decode_sound` turns a file into 16-bit stereo with a
pyramid of peaks, so the waveform never scans the whole sound. The editor
decodes on a thread of its own (`ui/src/sound.rs`). Each frame `Player::follow`
says which second of the sound belongs to the current frame. The `Voice`,
called by the audio device, plays on from there and jumps only when it is off
by more than 0.08 s: the timeline leads, never the sound. Another thread owns the
device (`cpal`), so a slow or missing one never holds the interface up. Tests
drive the `Voice` without a device. A movie's worker decodes the sound again
and hands it to the `MovieWriter`, which writes a second track (FLAC in MP4,
plain samples in MOV).

**Starter scenes.** File ▸ New from Example builds a document in code
(`ui/src/examples.rs`): one function per scene, no files. A new scene is a
variant of `Example`; the tests in `ui/tests/examples.rs` then check that it is
whole, saves, moves, loops where it should and renders a lit picture.

**Failures are told, locally.** A panic writes a crash report into the data
folder (`ui/src/crash.rs`; nothing is sent anywhere) and the next start
points to it; start-up without graphics or without a writable data folder
says so (`ui/src/startup.rs`). Errors the user can act on are alerts
(`EditorState::file.alert`), not log lines.

**Every text the interface shows is translated**: `i18n::tr("English text")`,
with the Greek in `crates/ui/src/i18n/el.rs`; a test lists what is missing.
Document data (names) is never translated. Texts use only characters of the
built-in font (Ubuntu Light and egui's icons), and widgets have accessible
names (a field is `labelled_by` its label).

**The interface is tested headless.** `crates/ui/tests/interface.rs` drives
the whole `Shell` with `egui_kittest` (clicks, drags, keys, typing — through
egui's input, as a user would); `crates/ui/tests/walkthrough.rs` (run by
hand) renders it in both languages and themes for review. Each phase's
acceptance runs through the editor's commands as one test
(`crates/ui/tests/acceptance*.rs`, `crates/ui/src/acceptance_19.rs`). Shortcuts live in
one table, `shortcuts::TABLE`: Help ▸ About shows it and a test keeps the
manual's list equal to it.

**Releases** are built by `.github/workflows/release.yml` on a `v*` tag (or
as a dry run by hand): packages for Windows (`.zip`, WiX `.msi`), macOS
(universal `.dmg`) and Linux (`.tar.gz`, AppImage) from the files in
`assets/` (icons, `Info.plist`, `.desktop`, MIME type, WiX source), a draft
GitHub Release with the version's `CHANGELOG.md` section, and itch.io when a
`BUTLER_API_KEY` secret exists. The tag must equal the workspace version.

**Inspired by, never copied.** The workflow follows Cinema 4D's; no Maxon
icons, artwork, trademarks or file formats, and behaviour specs in
`docs/reference/` are written in our own words from public documentation.

## Conventions

- Units: centimetres. World space: right-handed, Y up.
- Rotations: H, P, B Euler angles in radians (heading about Y, pitch about X,
  bank about Z, in that order), shown in degrees.
- Colours in the document are linear RGB.
- Duplicate names follow Cinema 4D: `Cube`, `Cube.1`, `Cube.2`.
- Shortcuts follow Cinema 4D's where one exists.

## Where to add things

**A panel** — `crates/ui/src/panels/<name>.rs` with a `show` function (or a
`<Name>Panel` struct), exported in `panels/mod.rs`, then a `Pane` in
`ui/src/workspace.rs` (title, place in every preset). Panels never call each
other and never touch files.

**A kind of object** — `ObjectKind` and `ObjectKindTag` in
`scene/src/node.rs`; its geometry in `geom` if it is a new shape; a `MeshKey`
in `eval`; the file format's `KindDto` in `io`; an icon in `ui/src/icons.rs`;
its parameters in `ui/src/panels/attributes.rs`. Exhaustive matches point at
every other place.

**A command** — a variant of `EditorCommand`, handled in `commands::apply`;
if it changes the document, through `commit`, with an undo / redo test.

**A plugin** — see [`plugins.md`](plugins.md). **A script** — see
[`scripting.md`](scripting.md).

**A feature users see** — a behaviour spec in `docs/reference/` first, then
its chapter in the [manual](manual.md) (with a screenshot when it helps) and
its row in [`progress.md`](progress.md).
