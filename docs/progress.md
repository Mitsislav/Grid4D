# Grid4D — Progress log

What was built in each step, and the problems we met along the way and how we
solved them. Newest steps at the bottom of each phase.

- **Where we are going**: [`IMPLEMENTATION_PLAN.md`](IMPLEMENTATION_PLAN.md). The
  plan's step tables carry the detailed technical notes.
- **How to use what exists**: [`manual.md`](manual.md).
- **Every detail of a step**: its commit message (`git log`).

## Status

| | |
|-|-|
| Current phase | 22 — Characters (v1.8), started 2026-12-26 |
| Last release | 1.7.0, tag `v1.7.0` (2026-12-26): all checks passed, packages built for Windows, macOS and Linux and sent to itch.io |
| Current step | 22.5 — poses worked out before shapes: IK, the Constraint tag, an axis and a strength for the Target tag. R12 and R13 remain open |
| Next implementation | 22.6, Morph ([plan](IMPLEMENTATION_PLAN.md#phase-22--characters-v18)) |
| Tests | 1502 workspace tests passed, 82 ignored. Of the ignored checks, the manual's pictures of IK, constraints and tags and the measurements of posed characters ran for 22.5, the measurement of painting weights for 22.4, those of a changing mesh, reused buffers and a bound mesh on both graphics cards for 22.3; the others with the graphics card last ran for 21.7. Clippy, rustfmt and the documents' links clean. |

---

## Baseline — v0.1 editor shell (2026-10-18)

The starting point, `64d00bf`:

- the Standard layout (menu bar, palettes, viewport, Object and Attribute
  Managers, timeline, status bar);
- a scene graph of primitives, nulls, cameras and lights;
- a wgpu viewport with a grid;
- object selection, and Move/Scale/Rotate gizmos.

## Phase 0 — Foundations (2026-10-18)

**0.1–0.7** (`2a192a8`)

*Built:*
- dual MIT/Apache licence, CONTRIBUTING, LF line endings everywhere;
- GitHub Actions CI (rustfmt, clippy, tests on Windows/Linux/macOS, MSRV 1.95);
- the first unit tests for commands and selection (38 tests).

*Problems and solutions:*
- **Selection lookups were linear on the render path.** Every frame asked "is this
  node selected?" for every node, which made Select All quadratic. The selection now
  keeps an O(1) membership index next to its ordered list.
- **The gizmo geometry was built twice per frame.** It is now built once and shared
  by interaction and drawing.
- **`_ =>` match arms hid new variants.** They were replaced by exhaustive matches,
  so adding a tool or object type points the compiler at every place to update.

## Phase 1 — Undo/redo (2026-10-18)

| Step | Built | Tests |
|------|-------|-------|
| 1.1 (`821bd61`) | Node data split from hierarchy links; soft delete (`detach`/`attach`); ordered moves | 46 |
| 1.2 (`45eaa0d`) | `SceneEdit` + `Document::apply` returning the exact inverse; atomic batches | 56 |
| 1.3 (`0a5730c`) | `History` with undo groups; create, delete and re-parent as undo steps | 66 |
| 1.4 (`b6fe0fa`) | Undo for live edits: gizmo drags, attribute fields, settings, Object Manager | 76 |
| 1.5 (`082fe45`) | Undo/redo buttons, Edit menu, Ctrl+Z / Ctrl+Y | 78 |

*Problems and solutions:*
- **Undoing a delete had to bring back the very same objects** (same IDs, so later
  steps still refer to them). Deleting became a *soft* delete: the nodes stay stored
  but invisible, and undo re-attaches them. They are purged only when no step can
  restore them any more.
- **Fields and gizmos write the scene every frame** while you drag, but one drag must
  be one undo step. The `LiveEdit` tracker records the value at the start of an
  interaction (mouse held or text focused) and commits a single step at the end.
- **Ctrl+Z in the middle of a drag** would have undone underneath a live edit. Undo
  shortcuts are ignored while a mouse button is held.

## Phase 2 — Files (2026-10-18)

| Step | Built | Tests |
|------|-------|-------|
| 2.1 (`bc9e68e`) | Versioned document format (JSON, then a zip in v3) with golden test files | 90 |
| 2.2 (`77164ec`) | Open / Save / Save As with native dialogs; "Save changes?" prompts | 104 |
| 2.3 (`02e1a85`) | Recent files; window and panel layout remembered | 110 |
| 2.4 (`9b90a30`) | Open a document by dropping it on the window | 113 |

*Problems and solutions:*
- **The file format must never change by accident.** Every format version has a
  golden fixture file that the tests compare exactly. Released versions are
  frozen; a change means a new version with a migration.
- **A crash during saving could destroy the document.** Saving writes a temporary
  file and renames it over the old one.
- **JSON cannot store NaN or infinity.** Non-finite numbers are rejected when saving
  and when loading.
- **"Unsaved changes" had to survive undo.** A document counts as changed when the
  history state differs from the state at the last save, so undoing back to it is
  clean again.
- **A stray control character (BEL) slipped into a docs file.** Every commit is now
  scanned for CR and control bytes first.

## Phase 3 — Geometry core and viewport (2026-10-18 – 19)

| Step | Built | Tests |
|------|-------|-------|
| 3.1 (`54cd6c7`) | `grid4d-geom`: n-gon meshes, topology, normals, triangulation | 134 |
| 3.2 (`903b846`) | Parametric primitives with segments (+ cone, torus, disc, capsule), instanced drawing | 150 |
| — (`cb64445`) | Start maximized; never open a window larger than the screen | 150 |
| 3.3 (`2fa364a`) | `grid4d-eval`: evaluated scene with revisions; render and picking read it | 164 |
| 3.5 (`07809ef`) | The viewport renders into its own offscreen target (MSAA, depth) | 166 |
| — (`2532c1a`) | Renamed OpenC4D → Grid4D; original app icon; `.g4d` files | 168 |
| 3.6 (`287fdfb`) | Polygon objects, Make Editable, BVH picking, file format v3 (zip) | 194 |

*Problems and solutions:*
- **The window did not fit a 1080p screen at 125 % scaling.** The title bar pushed the
  timeline behind the taskbar. Grid4D now starts maximized, and a restored size is
  clamped to the screen.
- **Idle frames must cost nothing.** Every scene change bumps a revision, and
  evaluation is skipped while it is unchanged. The Attribute Manager used to write
  the scene every frame, which bumped revisions for nothing. It now writes only real
  changes, and a test renders every panel for idle frames and fails if the revision
  moves.
- **Colours came out wrong in the offscreen target**, because egui samples textures
  as gamma-encoded. The target is `Rgba8Unorm` and the shaders encode sRGB
  themselves.
- **The rename must not break existing files.** Old `.oc4d` documents still open;
  the format tag inside released versions stays as it was.
- **The icon had to be original**: a sphere on a perspective grid, deliberately
  unlike Maxon's sphere-in-a-cube logo.
- **Picking huge meshes**: a BVH makes a pick on a million triangles take under a
  microsecond after the first build.

## Phase 4 — Polygon modelling (2026-10-19 – )

| Step | Built | Tests |
|------|-------|-------|
| 4.1 (`4133bb3`) | Points/Edges/Polygons modes: display, picking and selection of components | 218 |
| 4.2 (`e428034`) | Live, Rectangle, Loop and Ring selection; the Select menu commands | 240 |
| 4.3 (`15aba27`) | The gizmo moves, scales and rotates components; Tweak mode | 246 |
| 4.4 (`93d0ffb`) | Extrude and Inset (drag or Apply); fixes from testing the app | 269 |
| 4.5 (`781e547`) | Delete, Melt, Dissolve, Connect, Loop/Path Cut, Line Cut; two-key shortcuts | 292 |
| docs (`163ac7c`) | The user manual and this progress log; the shortcuts dialog fits small windows again | 292 |
| 4.6 (`c73d732`) | Bevel (edges and points, rounded profile), Bridge (polygons, border edges), Weld, Optimize (dialog) | 308 |
| 4.7 (`d0047fc`) | Generators; the Subdivision Surface (Catmull-Clark on n-gons, Linear Pre-Subdivision, border rules); Alt-create wraps the selection, Q switches, Make Editable bakes | 328 |
| 4.8 (`babca6d`) | Snapping (Shift+S): vertex, edge, edge mid point, polygon centre, surface, axis, grid point and line; 2D/3D; the Move handles and Tweak; highlight with the target's name; settings in the palette menu, Tools ▸ Snap and the Move tool. Phase 4 acceptance test: box → extrude → loop cut → bevel → Subdivision Surface, each step undone and redone, saved and reloaded | 342 |

Before each step we write a behaviour spec in [`reference/`](reference/README.md) from
Maxon's public manual, in our own words (clean-room).

*Problems and solutions:*
- **Selections must survive mesh edits.**
  - Selecting never creates a new mesh: selected and hidden components are stored
    next to the mesh, not in it.
  - Extrude and Inset keep every existing index and append new ones.
  - Operations that remove or split components (4.5) return the mesh together with
    the origin of each point and polygon, and selections are carried across through
    it.
- **Dragging components creates a new mesh every frame.** Old meshes would have piled
  up on the GPU, so the renderer frees a polygon object's mesh as soon as a frame no
  longer draws it.
- **Shortcuts must match Cinema 4D.** We bind a key only after checking it against
  Maxon's documentation. The official shortcut list confirmed `0`, `U~L`, `K~L`,
  `M~M` and others. The two-key chords needed a small state machine, with the pending
  key shown in the status bar.
- **Extrude on a piece that touches itself at one point** produced a non-manifold
  wall: four walls met on one edge. Points on the outline now get one copy per time
  the outline passes through them.
- **Testing the real application.** We drive the app with posted Windows messages
  and capture the window.
  - Clicks and keys are reliable, but drags are not: Windows reports the pointer as
    "left" between posted moves.
  - So drags are verified with headless egui tests that run the real panels; on
    screen we use clicks, keys and the Apply buttons.

*Bugs found by testing the app on screen, and fixed:*
- **4.4 — A new camera filled the viewport with grey.** It is created at the view,
  and its marker cube enclosed the eye. Markers are no longer drawn while the eye is
  inside them.
- **4.4 — Hidden polygons were still drawn shaded.** The viewport now draws (and
  picks) a cached copy of the mesh without them, rebuilt only when the hidden set
  changes.
- **4.5 — A Loop/Path Cut click selected the edge instead of cutting** when the
  pointer left the view in the same frame. The cut now uses the click position, like
  picking does.
- **4.5 (while writing the manual) — the shortcuts dialog no longer fit a 1280 × 800
  window**, and "⌫" showed as an empty box (the font has no such glyph). The list now
  scrolls inside the dialog, and the key is written "Backspace".
- **Open question settled (4.5):** Delete in Edges mode removes the edges' polygons,
  as the manual says. Melt and Dissolve keep them.

*Step 4.6 — problems and solutions:*
- **Filling the holes a bevel leaves** at corners, at the ends of a bevelled edge
  inside a surface and at the border needed one general rule rather than a case per
  shape. After the strips are built, the edges among the new points of each replaced
  point that no polygon has from the other side form the hole's outline. Each closed
  outline becomes one polygon; an open one (at the border) needs none.
- **A rounded bevel ending at a flat side** leaves a thin region between the curved
  end and the side's straight edge. It becomes its own polygon, in the side's plane,
  so it looks seamless (merging it into the side is a possible refinement).
- **Bridging polygons whose points are already joined** (the top and bottom of a
  1-segment cube) puts the new walls on the existing vertical edges, four polygons per
  edge. The spec's example was wrong and now uses the middle polygons of a segmented
  cube.
- **With "Delete Original Polygons" off**, the band must run the other way round,
  because it sits next to the two polygons instead of replacing them. A test caught
  this bug.
- **Optimize's "Polygons" option** (removing one- and two-point polygons) is always on
  in Grid4D, which cannot store such polygons.
- **On-screen testing**: Shift cannot be sent as posted input (winit reads the real
  keyboard state), and posted mouse-wheel scrolling was unreliable this time. The
  tools' results were therefore checked by opening documents built with the real
  algorithms, and the interaction by the headless tests, which run the real viewport
  code.

*Step 4.7 — problems and solutions:*
- **Where a generator's result lives.** The scene stays plain data: a generator is an
  object kind with parameters and nothing else. The evaluation layer builds the result
  and keeps it per generator. It rebuilds only when an input changes: the cage's
  meshes (by id), primitive parameters, their placement relative to the generator,
  or the options. Idle frames, moving the generator itself and selecting cage
  components rebuild nothing.
- **The cage is hidden but must stay editable.** Its objects stay in the evaluated
  scene (component modes and framing use them) but are neither drawn nor picked.
  In component modes the cage's points and edges are drawn over the smooth surface.
- **A disabled generator** acts as a plain group, so its cage shows as it is; a
  hidden one hides everything below it.
- **The Make Editable button asks every frame** whether the selection can be made
  editable. A first version answered by baking the meshes, which would have
  subdivided every frame. The check is cheap again; only the command bakes.
- **Make Editable with the cage selected as well** would have converted the cage and
  then removed it. Objects inside a cage that is being removed are now skipped.
- **Alt-create is two structural edits** (insert the generator where the object was,
  move the object under it). They are recorded as a single undo step.
- **Defaults the reference does not document**: 2 viewport and 3 render levels and
  the *Edge and Corner* border rule are our choice, written down in the spec. `Q`
  was verified in Maxon's shortcut list before binding it.
- **Screenshots.** The Attribute Manager is too short at 1280 × 800 for all the
  parameters, so the window was maximised for one capture. The app remembers the
  window state, so it was restored afterwards. Reducing the large smooth gradients
  to a 256-colour palette produced bands, so the manual's images are now dithered.

*Step 4.8 — problems and solutions:* (see also the bugs list above)
- **Where to look for targets.** The first version looked around the position the
  moved element would have without snapping. On screen the result was confusing: the
  target was highlighted somewhere between the gizmo and the cursor. The reference
  describes the snap radius as an area around the *cursor*, so targets are now
  looked for under the cursor: you point at what to snap to, and the element lines
  up with it along the dragged axis.
- **Precision of the ray under the cursor.** Inverting the camera matrix in single
  precision (near plane 2 cm, far plane 2 km) put a 2D snap 0.03 px off. The
  ray is now computed in double precision.
- **A layout bug found while taking screenshots.** A long hint in the Attribute
  Manager's Tool mode does not wrap inside its grid, so it widened the whole right
  panel. The app remembers panel sizes, so the wider panel was saved. The hint now
  wraps, and the panel was dragged back to its old size.
- **Screen coordinates.** The test machine runs at 125 % display scaling. egui works in
  points (pixels ÷ 1.25), which at first made the highlight look misplaced in the
  captures. A temporary log of the cursor and target positions showed the snap was
  correct.
- **On-screen testing.** Snapping needs real drags. Posted mouse messages are not
  enough, so these captures move the real cursor over the window for a moment
  (and put it back). Posted right-clicks do not open menus at all, so the snap
  button's menu is checked by a headless test instead.

## Phase 5 — Interchange (2026-10-20 – )

| Step | Built | Tests |
|------|-------|-------|
| 5.1 (`02b7d94`) | glTF 2.0 import (`.gltf` + `.bin`, embedded buffers, `.glb`): hierarchy, transforms, meshes (welded, with UVs), base colours, cameras, lights; Open makes a new document, File ▸ Merge (Ctrl+Shift+O) and drag and drop add to the current one (one undo step); Merge also takes `.g4d` files | 354 |
| 5.2 (`e54fbdb`) | glTF 2.0 export (File ▸ Export…, `.glb` or `.gltf` + `.bin`): hierarchy, transforms, triangulated meshes with the viewport's normals and UVs, primitives and Subdivision Surfaces baked, colours as materials, cameras, lights; checked in the app by exporting, validating, reopening and merging | 362 |
| 5.3 (`f6c67ab`) | Wavefront OBJ import and export: polygons keep their corners both ways, per-corner UVs (V flipped), colours through `.mtl`, objects split by `o`/`g`; Open, Merge, drop and Export accept `.obj`; exported generators take their cage's colour | 368 |

*Problems and solutions:*
- **The `gltf` crate's default features decode textures** (they pull in an image
  library). We use it only to parse the file. Buffers are loaded by our own code:
  the `.glb` binary chunk, `data:` URIs (a small base64 decoder) and files next to
  the glTF, by relative path only, so a file cannot make Grid4D read anything else.
- **Exporters split vertices** at every normal or UV seam, so a glTF cube has 24
  vertices. Objects as they are, the faces would not be connected and modelling
  tools or the Subdivision Surface would tear them apart (the reference's manual
  suggests running Optimize afterwards). Identical positions are now merged on
  import; the UVs live per corner, so the seams survive.
- **Merging must be one undo step**, but each new object needs its parent's id,
  which exists only after the parent is inserted. The objects are inserted one by one
  and the inverses recorded as a single step. If one insert fails, the earlier ones
  are taken back.
- **A broken file must never hang or crash the app.** Node graphs with cycles are cut
  (each node read once). Short buffers, out-of-range indices, non-finite numbers
  and absolute or remote URIs are errors, shown in an alert. Tests feed such files.
- **Display scaling bit us again on screen.** An earlier panel resize had left the
  right panel 10 px narrower; it was dragged back to its original width.

*Step 5.2 — problems and solutions:*
- **Exporting needs baked geometry, but `grid4d-io` must not depend on evaluation.**
  The UI first bakes the document into an object list (`file::exportable`):
  primitives become their meshes and generators their results without the cage.
  `grid4d-io` then only writes polygon objects, cameras, lights and empty nodes.
  The importer's object list (renamed `Objects`) serves both directions.
- **glTF forbids empty arrays and a scene needs nodes.** An empty document is
  written without them, and the tests check that.
- **Testing in the app.** The demo with a Subdivision Surface was exported through
  File ▸ Export (both `.glb` and `.gltf` with a space in its name). Each file was
  checked by a separate Python script: GLB layout, buffer bounds, min/max,
  indices, unit normals, the hierarchy. The file was then opened again and merged
  into the original: the smoothed object came back with exactly its 98 points and
  192 triangles. The imported table scene, exported again, keeps every node's
  transform to within 5·10⁻⁸.
- **That round trip found a bug in the 5.1 importer.** Welding compared positions
  bit by bit, so `0.0` and `-0.0` counted as different points. A sphere's pole,
  written with zeros of both signs, was only partly merged and kept degenerate
  triangles. Zeros are now normalised before comparing (a test covers it).

*Step 5.3 — problems and solutions:*
- **OBJ has no transforms or hierarchy.** Objects are written with their points in
  world space (from the object list's parents). An object mirrored by a negative
  scale has its polygons written in reverse order, so they still face outwards.
- **The `tobj` reader invents texture coordinates.** For faces without `vt`, in a
  file that has some elsewhere, it repeats one stand-in value. A constant UV map
  carries nothing, so it is dropped on import.
- **The reader numbers points in the order faces use them**, not as in the file.
  The round-trip tests therefore compare point sets, not indices.
- **Testing in the app found an inconsistency in both exporters.** A Subdivision
  Surface was written in its own display colour, while the viewport draws its
  result in the cage's. Exports now use the cage's colour.
- **Checks in the app:**
  - the demo with a Subdivision Surface, exported to OBJ through File ▸ Export,
    passed an independent Python check (references in range, unit normals, every
    material defined);
  - it kept its polygons: 96 quads, and two 36-sided caps on the cylinder;
  - opened again, the smoothed object came back with 98 points and 96 polygons;
  - merged into the original, every object lay on its original;
  - the imported table scene (hierarchy, rotations), exported to OBJ, matched
    world-space positions computed straight from the glTF to 3·10⁻⁶ cm.

## Phase 6 — Tags, animation, materials, managers (2026-10-20 – )

| Step | Built | Tests |
|------|-------|-------|
| 6.1 (`becd43a`) | Tags on objects (saved, undoable): Phong (smoothing angle, in the viewport and in exports), Protection (no gizmo, read-only Coordinates for protected channels), Target (turns the object's −Z towards another object, children follow); icons in the Object Manager, the tag view in the Attribute Manager, Tags menu, Delete removes a selected tag | 378 |
| 6.2 (`2e1086a`) | Animation data: tracks of keys per object (position, rotation, scale), Spline / Linear / Step with clamped auto or manual tangents, evaluated at the current frame (children follow, the document untouched), saved in `.g4d` | 386 |
| 6.3 (`09acb58`) | Recording keys: Record Active Objects (F9), Autokeying (Ctrl+F9, red view frame), key buttons in the Coord. tab, temporary (unrecorded) changes, the timeline's key strip (select, move, delete, Ctrl+click records), previous / next key (Ctrl+F / Ctrl+G); the gizmo and the Coordinates work at the current frame | 403 |
| 6.4 (`4724314`) | The F-Curve editor, a tab beside the Timeline (Tab switches): track list, curves with keys, selecting (click, Ctrl, box, curve), moving keys (Shift constrains), tangent handles (Shift breaks), Ctrl+click adds a key, interpolation and tangent presets, zoom, pan, H / S framing, the selected key's frame and value | 415 |
| 6.5 (`dfdc469`) | The Coordinate Manager, a tab beside the Attribute Manager (Shift+F7 / Shift+F5): position, scale / size / size+ and rotation of the active object in object or world space, or of the selected points, edges or polygons (centre, size, relative rotation); Apply | 421 |
| 6.6 (`4745867`) | Materials: the Material Manager (a bottom tab, Shift+F2), materials with colour, roughness, metallic and luminance, Material tags (drag a material onto an object, Apply), inheritance by children, the viewport in the material's colour, saved in `.g4d` and carried by glTF and OBJ; Merge keeps materials and object references | 434 |

*Problems and solutions:*
- **Where tags live.** Tags sit in `NodeData`, the unit of attribute edits. Adding,
  editing and removing them are therefore ordinary data edits: undo and saving
  needed no new machinery.
- **A per-object Phong angle with cached GPU meshes.** Meshes are cached on the GPU
  by their key, and before 6.1 the smoothing was the same for everything. The
  cache key is now the mesh key plus the shading angle (kept as bits, so it can be
  hashed). Two cubes with the default angle still share one instanced mesh; a
  flat-shaded one gets its own.
- **Target without changing the document.** The tag is evaluated: the evaluated
  world matrix of the tagged object is replaced, and a correction matrix is passed
  down its subtree so children follow. The document's rotation values stay as the
  user set them. Targets that are hidden, missing, the object itself or inside it
  are ignored.
- **Tags refer to other objects.** In the file they are stored by object index:
  every object is indexed first, then written. On load the references are resolved
  once all objects exist, and an index that names nothing is dropped.
- **Two deliberate differences from the reference**, written in the spec and the
  manual:
  - objects without a Phong tag keep Grid4D's 80° smoothing, so existing
    documents look unchanged;
  - the Target tag aims −Z, the axis Grid4D's cameras look along.
- **Checked in the app:**
  - the tag icons appear;
  - a click on a tag shows its settings, and clicking the name shows the object
    again;
  - a tag added from the Tags menu is selected, and Delete removes only the tag;
  - a sphere tagged Phong 0° is flat-shaded;
  - a protected box has no Move gizmo and grey Coordinates.

*Step 6.2 — problems and solutions:*
- **Tracks belong to their object.** The plan sketched one list of tracks naming
  their nodes. Storing them in the object's data instead keeps the animation with
  its object through deletes, undo, merges and saving, with no extra bookkeeping.
- **Playback must not touch the document.** The evaluation computes animated world
  matrices in pre-order, so children follow, and leaves the object's own values
  alone. It re-evaluates on a frame change only if the last evaluation found
  animation; a static scene costs nothing during playback.
- **Spline segments as functions of time.** A Bézier segment is a curve in
  (frame, value). Its parameter is found by bisection on the frame, and the
  handles are kept within their segment so the frame always increases.
  - Auto tangents use the slope through the neighbouring keys, with handles a third
    of the way to each neighbour, so the curve is smooth through every key.
  - Clamping flattens peaks, dips and equal neighbours, so a bouncing ball never
    goes through the floor. Tests check both.
- **Checked in the app:** a document with a bouncing, squashing ball and a turning
  bar carrying a sphere, stepped with G to frames 8, 15 and 30. Every object was
  where its curves put it, and the child turned with its parent.

*Step 6.3 — problems and solutions:*
- **Editing an animated object while playback never writes the document.** Before
  6.3 the gizmo and the Coordinates fields worked on the object's own values, which
  an animated parameter ignores, so a drag moved nothing. Now everything the user
  sees and edits is the transform *at the current frame*, and one function writes
  an edit back: a key with Autokeying, otherwise a **temporary value**.
- **Where a temporary value lives.** The reference keeps a changed but unrecorded
  value until the time moves. Grid4D keeps it in the object's base transform (unused
  by an animated parameter) with the frame it belongs to, so the evaluation shows
  it only at that frame and undo covers it. When the frame changes, the command
  step drops it (not an undo step); it is never saved.
- **The gizmo sat at the document's position**, not the animated one: it now uses
  world matrices at the current frame.
- **Rotation keys from the gizmo.** Converting the rotation back to H/P/B angles
  jumps from 180° to −180°, and keys would then spin the object the long way round.
  The gizmo keeps each angle within half a turn of its previous value.
- **Undo labels for the key buttons.** The Attribute Manager records its edits per
  tab; a key button click reports its own label ("Set Key", "Delete Track").
- **Idle frames between keys.** A test now runs every panel on a document animated
  between two keys and checks that nothing is written while nothing happens.
- **A bigger `NodeData`** (the temporary value) made `EditorCommand` larger, and
  clippy flagged the chord table that holds one. It is built per key press and
  never stored, so the lint is acknowledged there.
- **Deliberate differences from the reference**, written in the spec: a track whose
  last key is deleted goes (the reference keeps it empty), and the key strip shows
  the keys of all selected objects merged per frame.

*Bugs found by testing the app on screen, and fixed:*
- **The transport buttons ran into the range fields** at 1280 × 800 (125 %
  scaling), now that there are nine of them. They shrink to fit narrow windows.
- **A key at the current frame hid under the playhead.** The playhead is now drawn
  under the key marks.
- **On-screen testing:** the first posted click after the app starts is lost, so
  runs now begin with a harmless click on the status bar. The scenario (F9 at frame
  0, frame 31, a gizmo drag, F9, frame 16, select the key, Autokeying) showed every
  state: the yellow ring, red dots, the in-between value, the selected mark and the
  red frame.

*Step 6.4 — problems and solutions:*
- **One drag, several objects.** Moving keys can change several objects at once,
  but a live edit recorded one object's previous data. A new command records the
  previous data of all of them as one undo step (and nothing when nothing
  changed).
- **Tab switches the panel, but egui uses Tab to move keyboard focus.** Handled
  like other shortcuts, the key arrived after egui had already given focus to the
  first widget (the File menu), which then swallowed every shortcut. Tab is now
  taken out of the window's input before egui sees it, only while the pointer is
  over the bottom panel and nothing has focus.
- **Ctrl+wheel arrives as a zoom gesture and Shift+wheel as sideways scrolling**
  in egui. The graph reads both: Ctrl zooms time only, Shift values only.
- **Values of very different sizes share one graph.** Rotations are shown in
  degrees, so a quarter turn (90) sits next to positions in centimetres instead of
  1.57 next to 100.
- **Handles stay inside their segment.** Manual handles are stored as dragged; the
  curve shortens them to the segment when it evaluates, as since 6.2, so dragging
  one far past the next key cannot make the curve go back in time.
- **Two details found on screen:** the axis showed "-0" for values a hair below
  zero, and keys at the edge of the range sat under the frame of the graph. Labels
  now round to zero, and framing leaves a wider margin.
- **On-screen testing:** the scenario recorded keys at frames 0 and 31, opened the
  F-Curve tab, selected the last key (its frame and value appeared in the header)
  and dragged its handle with the real cursor: the curve took the new shape. The
  rest (Ctrl+click, boxes, Shift, menus, which posted input cannot reach) is
  covered by headless tests of the real panel.

*Step 6.5 — problems and solutions:*
- **World values do not round-trip exactly.** Converting a world position or
  rotation to the parent's space and back changes the last digits, so writing the
  fields as shown would have changed the object (and, with Autokeying, keyed every
  channel). Only the columns the user changed are written; entering the values
  shown changes nothing, which a test checks for every mode.
- **A size is not a parameter of every object.** Sizes are reached through the
  object's scale (a new size multiplies the scale by new ÷ old), so it works the
  same for primitives, polygon objects and generators' cages. Objects without
  extent (Nulls) show no size; Size+ measures the children in the object's own
  space.
- **Component rotations are relative.** The fields read 0; an edit turns the
  selection from the mesh as it was when the interaction began, so a drag never
  accumulates rounding, and the field reads 0 again afterwards.
- **The panel did not fit** the default 1280 × 800 window: the mode lists were cut
  off at the bottom. The heading went and the fields scroll when the manager is
  short.
- **On-screen testing:** the fields, the mode lists and a typed value were checked
  in the app; the Box inside the Group showed its world position (the Group's plus
  its own) and its 80 cm size. Typing through posted key messages doubles
  characters (the same happens in the Attribute Manager), so typed values are
  checked by the tests instead.

*Step 6.6 — problems and solutions:*
- **Where materials live.** Materials belong to the document, but evaluation only
  sees the scene, and skips frames by the scene's revision. The table sits in the
  scene, so editing a material re-colours the viewport through the usual revision
  check, with nothing new to watch.
- **Undo without new machinery.** The whole table is replaced by one edit (it is
  small), ids included, so tags keep pointing at the same materials across undo
  and redo. A deleted material's id is never reused, so a tag left pointing at it
  simply shows nothing until undo brings the material back.
- **Inheritance on the hot path.** Children without a Material tag show their
  parent's. The evaluation already walks the scene in order, so it keeps a stack of
  the materials of the current ancestors, reused every frame (no allocation).
  Exporters, which get flat object lists, compute the same from the parents.
- **Merging a document mixed up references.** A merged object's tags kept the ids
  of the other document; a Target tag could point at an unrelated object of this
  one (a bug since 6.1, found while adding materials). Object lists now carry their
  source ids and materials: merging adds the materials (with unique names) and
  points the tags at the new materials and objects, all in one undo step.
- **Drag and drop between panels.** A material is dragged from the bottom panel to
  the Object Manager (drawn before it) or the viewport (drawn after it). The drag is
  shared editor state; every panel can drop it on the frame of the release, and it
  ends the frame after.
- **Two details from testing:** a swatch could not start a drag in the frame it
  first appeared (nothing can be hit before it has been laid out once), and the
  large preview in the Attribute Manager pushed the settings out of a small window;
  it is smaller now.
- **On-screen testing:** a material was made from the Create menu, coloured with
  the colour picker, and dragged with the real cursor onto the Sphere's row and the
  Group's row: the Sphere and the Group's Cylinder and Box turned yellow and the tags
  showed the colour. Posted double-clicks do not reach the app (the second click is
  lost), so the double-click and Ctrl+N are covered by headless tests.

Phase 6 is complete except one part of its acceptance test: glTF export does not
write animation yet (planned).

## Phase 7 — Viewport: cameras, lights, 4-view, shading (2026-10-21 – )

| Step | Built | Tests |
|------|-------|-------|
| 7.1 (`ed7102e`) | Scene cameras: look through a camera (Cameras ▸ Use Camera, a double-click on its icon) or any object, with its position, bank and field of view; navigation moves it (one undo step per gesture, Autokeying, Protection); wire pyramids for the other cameras; new cameras clone the view | 441 |
| 7.2 (`ebbf93b`) | Four views (Perspective, Top, Right, Front) with orthographic projections: Panel menu arrangements, F1–F4 / F5, middle click shows a view alone; every view has its own camera, projection (Cameras menu) and Options; the active view takes input and a click elsewhere activates and acts; the grid lies in the view's plane | 448 |
| 7.3 (`96cc183`) | Display modes per view (Display menu, N~ chords): Gouraud, Quick and Constant Shading, each also with lines, Hidden Line and Lines; Wireframe (polygon edges) or Box (each object as its bounding box); selected objects' lines in orange | 452 |
| 7.4 (`6a7846c`) | Lights light the viewport: Omni, Spot (cone with inner and outer angle) and Infinite lights with falloff, the default light when there are none, Quick Shading always with it; materials' roughness, metallic and luminance shade the surfaces; spot cones and infinite arrows in the view | 459 |
| 7.5 (`88e2579`) | The Filter menu per view: Polygon, Generator, Subdivision Surface, Camera and Light objects, World Grid, World Axis and HUD on or off; All, None, Ctrl+click keeps one; hidden types are neither drawn nor picked or snapped to | 464 |
| 7.6 (`6e2c2d2`) | Shadows and SSAO per view (Options menu): the key light — the first with a Shadow, soft or hard — casts shadows (Spot, Infinite, Omni); ambient occlusion darkens contact areas and corners; the light's Shadow setting | 469 |

*Problems and solutions:*
- **The view camera had no bank.** The turntable camera kept world Y up, so a banked
  scene camera could not be shown. It now has a roll angle that its right and up
  vectors, the view matrix and the picking rays all follow, plus conversions to and
  from an object's world matrix (tested to round-trip, bank included).
- **One source of truth.** The view does not keep a copy of the camera object: every
  frame it takes the object's evaluated placement (so animation and Target tags are
  followed), and when navigation moved the view it writes the object back through
  the same path as the gizmo (temporary values, Autokeying, one undo step per
  gesture). Framing (H, O) happens outside the viewport's frame; a view that differs
  from what was last taken from the object is written back first.
- **Idle frames stay idle.** Writing only when the view actually moved keeps the
  document untouched while looking through a camera; a test covers it.
- **Unlinking** (Default Camera, or the object deleted) restores the editor camera
  where it was before linking.
- **On-screen testing:** the scene's Camera was linked through Cameras ▸ Use Camera:
  the view showed the scene from it, with its name as the title and its icon
  highlighted; dragging the orbit icon moved the camera object (the document became
  modified) and the view stayed on it; Default Camera brought the editor view back.
  The wire pyramid of the camera was visible from the editor view. Posted Alt and
  double-clicks do not reach the app, so Alt-navigation, the icon double-click and
  Protection are covered by headless tests.
- **One panel, four views, no duplicated tools.** The viewport's tools (gizmo,
  selection, modelling, snapping) all read the panel's camera and rectangle. Rather
  than threading a view index through all of them, the panel keeps the active
  view's state in its own fields and swaps another view's state in while that one
  is drawn. Only the active view handles input, so the tools never see a
  half-swapped state.
- **Orthographic cameras.** A parallel projection has no eye position, but the
  overlays, occlusion tests and snapping all use one. The camera puts its eye far
  behind the target (50 000 cm) and uses `distance` as the zoom (the visible
  height); occlusion and snapping cast rays from the view plane along the viewing
  direction instead of from the eye, and overlay lines are pulled a fixed distance
  towards the viewer (a share of the distance would shift them sideways). A test
  checks that a top view picks the corner on top of two corners on one pixel.
- **The grid in the view's plane.** The grid shader now takes the plane (XZ, XY or
  ZY) and a parallel flag in a spare uniform component, and picks the axis colours
  for that plane; fading towards the horizon is off in parallel views. Grid
  snapping still assumed the floor, so in Front and side views (whose rays run
  parallel to the floor) it never found the grid — it now uses the same plane.
- **One renderer for all views.** Pipelines and the GPU mesh cache are shared; each
  view has its own offscreen target and egui texture, made on first use. Views
  render one after another, each submitting its own pass.
- **Narrow headers.** With four views on a small window the navigation icons were
  drawn over the Panel menu. They are left out when there is no room.
- **Bug found on screen: a click did not activate another view.** The test driver's
  move, press and release can arrive in one frame together with the pointer leaving
  the window, so the pointer's last position was already empty at the end of the
  frame. The activation now takes the position from the press event itself.
- **On-screen testing:** F5 showed the four views with the demo scene exact from
  every side; a click in the Front view made it active (blue frame) and deselected;
  a click on the cylinder in the Top view selected it, with the gizmo in all four
  views; F4 / F3 showed Front / Right alone; a middle click showed Top alone and a
  second one brought the four back; the Panel and Cameras menus and the
  side-by-side arrangement worked. Posted Alt does not reach the app, so
  Alt-panning in orthographic views is covered by a headless test.
- **Lines without a new per-frame cost.** A wireframe built from the scene every
  frame would grow with the scene's edge count. Instead each mesh key gets a line
  list (its polygons' edges, from the topology) next to its triangles, built the
  first time a frame draws lines, and the line pass draws it instanced with the
  same per-object data as the surfaces. Edges come from the polygons, not the
  triangles, so n-gons show their outline.
- **Box mode** builds a second mesh per key, its bounding box, shaded or as
  twelve edges. A flat object (a plane) gets a hair of thickness so every side
  has a normal.
- **Hidden Line** draws the surfaces into the depth buffer only, then the lines:
  what is behind a surface is hidden, and the background (and the grid's
  depth test) show through.
- **Lines against their own surfaces.** Edges lie exactly on their polygons, so
  they would flicker against them; the line shader pulls them a tiny share of
  their distance towards the viewer (a fixed distance in parallel views, like the
  component overlay).
- **One cache, several views.** Views can now draw the same polygon mesh in
  different ways (as is, as a box). Polygon meshes used to be freed as soon as one
  render did not draw them, which would rebuild them every frame with mixed
  styles; they now stay for a few renders.
- **On-screen testing:** N~B, N~C, N~E, N~F, N~G, N~K and N~A were pressed in
  turn in the perspective view: lines over shaded surfaces (the selected cube's in
  orange), the flatter Quick Shading, flat Constant Shading, Hidden Line with the
  back edges and the grid hidden behind the surfaces, all lines in Lines, wire
  boxes, then shaded boxes. With four views, the Top view showed Lines, Front
  Hidden Line and Right Gouraud Shading (Lines) next to the shaded perspective
  view; the Display menu marked each view's own mode.
- **Lights needed more than colour and intensity.** A viewport lit by point lights
  only would not show what a scene's lighting is about, so the Light object got
  its type (Omni, Spot, Infinite) and the cone and falloff of the reference's
  Details tab. They are stored next to colour and intensity; the file format
  writes them only when they differ from the defaults, so every existing file —
  and the golden test file — stays byte for byte the same.
- **Lights where they really are.** Lights are collected after animation and
  Target tags have placed everything, so an animated or aimed spot lights the
  scene from where it is drawn. Like cameras, lights shine along −Z.
- **Any number of lights, no per-frame cost.** The lights go to the GPU in a
  storage buffer that only grows (to the next power of two) and is rewritten each
  frame from a reused list; the bind group is rebuilt only when the buffer grows.
- **Materials in the viewport.** Each instance now carries its material's
  roughness, metallic and luminance (160 bytes per instance). The shader sums the
  lights with a highlight whose size follows the roughness; metals have no
  diffuse colour and tint their highlights.
- **Black metal.** Under a single light a chrome sphere was almost black, because
  a metal only reflects and there was nothing to reflect. A dim studio reflection,
  brighter overhead, now shows on metals (dielectrics barely reflect it).
- **Bug found on screen: selecting a light made the document "modified".** egui's
  colour button converts the colour on every frame and writes it back (0.9 becomes
  0.90000004), so showing a light's colour — or a material's, or an object's
  display colour — changed the document, recorded an undo step and asked to save
  on closing. The swatch now writes back only when the user changes the colour;
  tests show every light setup and a colour without changing them.
- **On-screen testing:** a test scene (a floor, chrome, glossy red and matte blue
  spheres, a glowing cube, a spot light pointing down and a bluish Infinite light)
  showed the spot's soft-edged pool of light, the highlights following roughness,
  the chrome reflecting and the cube glowing; Quick Shading lit everything evenly
  with the default light; the demo scene is now lit by its light. The Spot's
  Type, Use Inner, angles and Falloff showed in the Attribute Manager, and the
  document stayed unmodified.
- **One filter for drawing, picking and snapping.** The evaluated nodes now carry
  their object kind, and a small bit set per view (`ViewFilter`) says which kinds
  and elements it shows. The same value goes to the frame extraction, picking,
  rectangle selection, snapping and the overlays, so a hidden type can never be
  clicked or snapped to in the view that hides it, and the views stay
  independent. The grid, triad and HUD toggles became entries of the same filter
  (Cinema 4D keeps them in Filter too), so All and None cover them.
- **On-screen testing:** the Filter menu listed the entries with their checks;
  turning Camera off removed the camera pyramid, World Grid the grid, None
  everything but the selected cube's gizmo. With four views, Generator off in
  the Top view removed the primitives there only, while its light marker and the
  other views stayed. (A menu closes after each choice, so each toggle is one
  click on the menu.)
- **Shadows without a fixed scene size.** A shadow map only works if it covers
  the scene tightly. The frame now gathers the world bounds of what it draws
  (markers left out), and the key light's views are fitted to them: an
  orthographic box along an Infinite light, a perspective view through a spot's
  cone, six views for an Omni light — slightly wider than 90° each, so filtering
  near a face's edge stays on that face. The main pass picks the face by the
  dominant axis, so one depth array texture serves every light type.
- **Acne and gaps.** Surfaces shadowing themselves are avoided by a slope-scaled
  depth bias in the shadow pass plus an offset along the normal of 1.5 shadow
  texels (computed at the scene's centre), which keeps contact shadows where
  objects meet the floor.
- **Markers cast nothing.** A light's own marker sphere would have put the whole
  scene in its shadow. Instances now flag markers, and the shadow and SSAO
  passes clip them.
- **SSAO needs depth and normals the main pass does not keep.** The main pass is
  multisampled and discards its depth, so a single-sample pre-pass writes
  view-space normals and depth; the occlusion and blur passes run on that, at
  the view's size. Their textures belong to each view's target (made the first
  time SSAO is on), so four views of different sizes never thrash shared
  textures. Parallel views reconstruct positions with their orthographic
  projection.
- **SSAO that shows.** Darkening only the soft light was correct but nearly
  invisible in scenes lit by their own lights (the soft light is weak there).
  It now also darkens the direct light by 60 %, closer to how the reference
  shows it.
- **Bug found on screen: the app did not start.** wgpu rejected the placeholder
  occlusion texture, made without the usage flag that lets shaders read it. The
  GPU passes are only checked by wgpu when the app runs; the WGSL is validated
  by the tests.
- **On-screen testing:** with Shadows on, a spot light with soft shadows put a
  soft shadow behind each sphere; an Omni light with hard shadows cast sharp
  shadows in every direction (below, beside and behind the objects); SSAO
  darkened the bases of the spheres and the cube; with four views, the Top view
  (orthographic) showed both effects while the Right and Front views, without
  them, stayed plain.

Phase 7 is complete.

## Phase 8 — Offline renderer (2026-10-21 – )

| Step | Built | Tests |
|------|-------|-------|
| 8.1 | The path tracer core: a new crate `grid4d-raytrace` that renders the scene (render visibility and levels) through a camera — every light with its Shadow setting, diffuse and glossy/metal materials, luminance, two bounces, the automatic light, a transparent background — repeatably and in parallel; an example renders documents to PNG; a reference-image test | 485 |
| 8.2 | Render Settings (Ctrl+B, Render menu, toolbar): a window with Output (size, presets, Lock Ratio, frame range and step), Save (file, PNG, alpha), Sampling (samples, bounces) and Options (Auto Light) pages; the settings live in the document, are undoable and saved in `.g4d`; the renderer and its example take them | 499 |
| 8.3 | The Picture Viewer (Shift+R, Render menu, toolbar): renders run in the background and sharpen pass by pass, can be stopped, are saved where Render Settings say, and stay in a history; zoom, pan, Save As | 511 |
| 8.4 | The Render View (Ctrl+R, Render menu, toolbar): the active view rendered in place at its size, sharpening pass by pass, cleared by Esc or as soon as the view, the scene, the settings or the frame change | 514 |
| 8.5 | Frame ranges and OpenEXR: Render to Picture Viewer renders every frame of the Render Settings' range (at its step, through a linked camera that may move) and saves each finished frame as a numbered PNG or OpenEXR file (Format, Name on the Save page) | 521 |

*Problems and solutions:*
- **What the renderer sees.** The evaluation was built for the viewport (editor
  visibility, viewport levels). It now has a purpose: `EvaluatedScene::for_render`
  takes the objects visible in the renderer and builds Subdivision Surfaces at
  their render level, through the same code and caches.
- **One BVH for the whole scene.** Picking keeps a BVH per mesh in object space;
  a path tracer wants one over everything in world space. The renderer bakes
  every triangle into world space as its own face of a single `PolyMesh` and
  reuses `grid4d-geom`'s tested BVH; the polygon a ray hits is then the
  triangle, whose barycentric weights interpolate the smoothed normals.
- **The same brightness as the viewport.** A light of strength 1 on a white
  matte surface facing it shows 1 in both: the renderer's reflection carries the
  factor π that makes its physically based material match the viewport's
  simpler one, and colours are linear until the sRGB conversion at the end.
- **Repeatable in parallel.** Each pixel sample draws from its own random
  stream seeded by the pixel, the sample number and the render's seed, so the
  picture is identical whether one thread or sixteen render the rows (a test
  renders both ways).
- **Fireflies.** Bounces that landed on the sharp highlight of a glossy or
  metal sphere left bright specks on the floor. Light picked up after a bounce
  is now capped, which removes them at the cost of a little caustic light.
- **Reference images across machines.** Floating-point details differ slightly
  between processors, so the reference test compares within a tolerance (a
  mean difference of at most 2 of 255, at most 1 % of values off by more than
  32) rather than exactly; `GRID4D_UPDATE_REFERENCE=1` rewrites the picture
  after an intended change.
- **Checking the result:** the example rendered the demo scene through its
  camera (lit by its light, without shadows, as its Shadow is None) and the
  test scenes: soft spot-light shadows, hard Omni shadows in every direction,
  the chrome sphere reflecting the floor and the other spheres, the glossy red
  highlight, the glowing cube, a transparent background. 960 × 540 at 64
  samples took under half a second on 16 threads for these small scenes.

**8.2 — Render Settings**

*Problems and solutions:*
- **Where the settings live.** They describe the document, not the editor, so
  `RenderSettings` is a field of `Document` next to the time settings, changed
  through a new `SceneEdit::SetRender` that validates (clamps) every value — so
  an undo step and a loaded file can never hold an impossible size or sample
  count. The random undo/redo test now also changes render settings.
- **The file format without a new version.** Version 3 grows additively: a
  `render` entry is written only when the settings differ from the defaults, so
  every existing file — and the golden test file — stays byte for byte the
  same, and files without it load with the defaults.
- **A window, not a modal dialog.** Like the reference, the settings stay open
  beside the workspace. Its fields write the document live and record one undo
  step per interaction (`LiveEdit`); closing the window in the middle of typing
  records that change too.
- **Lock Ratio without drift.** Recomputing the other side from the current
  proportions on every step of a drag would let rounding creep in (1280 × 720
  dragged slowly would end up taller than 16:9). The proportions are taken from
  before the interaction, with integer arithmetic.
- **A window that jumps.** Centred on its middle, the window moved whenever a
  page of another height was shown, so the next click landed elsewhere. It is now
  placed by its top-left corner (centred the first time) and every page is as
  tall as the tallest.
- **A separator that stretched the window.** A vertical separator between the
  page list and the page grew to the window's full height, which in turn grew the
  window. The page list is now a well of its own height.
- **Paths that travel.** Choosing the file with **…** stores a path relative to
  the document's folder (with `/`) when the file is inside it, so a project
  folder can move or change machines; a relative path needs the document saved
  before a render can be saved.
- **Testing the window headless.** egui gives no access to where a widget is, so
  the UI tests reach fields with Tab (close button, title bar, the page buttons,
  then the fields) and type into them: a typed Samples value is one undo step, a
  typed Width with Lock Ratio sets the Height, a typed From frame makes the range
  Manual.
- **On-screen testing:** the gear button and Ctrl+B open and close the window;
  Lock Ratio on and Width 1920 gave a Height of 1080 and the Preset showed HD
  1080; All Frames showed 91 frames (0 to 90); the Save page took
  `renders/shot` and explained it waits for the document to be saved; each
  change marked the document modified and could be undone. The example
  renderer took the demo document's settings (1280 × 720, 16 samples, an RGB
  PNG without alpha).
- **Driving the app:** the first click after the window appears is swallowed,
  and posted drags do not reach egui's drag values; a harmless first click and
  typing into fields worked instead.

**8.3 — The Picture Viewer**

*Problems and solutions:*
- **A picture that sharpens without changing the result.** Rendering in passes
  would normally give a slightly different picture than one render, because
  floating-point sums depend on their order. The renderer now keeps, per
  pixel, the running sum of its samples and adds each pass's samples in sample
  order — exactly what a single render does — so the finished picture is
  identical (a test compares them byte for byte), and the reference image
  still matches. `render` itself is now one pass of that.
- **Never blocking the editor.** A render works on its own thread over a copy of
  the scene (meshes are shared handles, so the copy is cheap); it evaluates the
  scene for the renderer there, so even a heavy Subdivision Surface does not
  pause the UI. The editor takes the worker's news once a frame and, while a
  render runs, asks egui to repaint every 100 ms even with the window closed,
  so a finished render is saved without waiting for the mouse to move.
- **Stopping at once.** Every row checks a shared flag before it starts, so
  Stop takes effect within a row; the pass that was cut short is dropped and
  the picture keeps the last complete pass. A render that is replaced or
  dropped stops its worker the same way.
- **Passes that stay frequent.** Passes of 1, 1, 2, 4 … samples, at most 32,
  show a first picture at once and keep refreshing on long renders; each pass
  sends two 8-bit pictures (with and without transparency).
- **Where the file goes is decided at the start.** The document may be saved
  elsewhere or its settings changed while a render runs, so the target (or the
  reason it is not saved) is fixed when the render starts. A missing folder
  (`renders/`) is created.
- **Paths with mixed separators.** On Windows `renders/shot` showed as
  `…\renders/shot.png`; typed paths are now rebuilt from their parts.
- **PNG writing.** `png` moved from the renderer's examples into `grid4d-io`
  (`save_png`, atomic like documents), the crate that writes files.
- **On-screen testing:** the toolbar button opened the window and rendered the
  demo through the editor camera (1280 × 720, 16 samples in 0.5 s); with 4096
  samples the picture sharpened while the bar and the history entry counted the
  samples, and Stop kept the picture at 320 samples, marked stopped and not
  saved; a second render joined the history, newest first; 100 % showed one
  picture pixel per screen pixel. Without a file in the Render Settings the
  status line said so.
- **Driving the app:** the display now runs at 100 % scaling, so last week's
  click positions (125 %) landed elsewhere — one created a sphere in a run that
  was then discarded. Posted mouse-wheel messages did not reach the viewer, so
  the wheel zoom is checked by a headless test instead.

**8.4 — The Render View**

*Problems and solutions:*
- **One worker, two uses.** The Picture Viewer's job was taught to spawn and
  drain generically, so the Render View is a second job beside it with its own
  picture; both can run at once and neither waits for the other. The view's
  picture is never saved and stays out of the history.
- **Knowing when the picture is no longer true.** Rather than reacting to each
  kind of change, the Render View remembers what it was made of — the view, its
  camera, its size in pixels, the scene's revision, the render settings and the
  frame — and the viewport compares that with the present at the start of every
  frame; any difference clears it and stops its worker. Selection lives outside
  the scene's revision, so selecting keeps it, as intended. An edit applied at
  the end of a frame is noticed on the next one.
- **Exactly the view.** The render uses the view's own camera and pixel size,
  so the picture lines up with the overlays drawn over it (a test compares it
  with a full render at that size, and on screen the gizmo and the selection
  corners sat on the rendered cube).
- **Esc without stealing it from tools.** Esc clears the Render View only when
  no mouse button is held; drags (Live Selection, mesh tools) keep using Esc
  to cancel themselves, and a pending chord takes it first.
- **On-screen testing:** the toolbar button rendered the perspective view in
  0.1 s at its size (16 samples), with the status line in the corner and the
  button lit; Esc brought the normal view back. Clearing on camera moves, edits,
  settings, frames and view changes is covered by a headless viewport test.

**8.5 — Frame ranges and OpenEXR**

*Problems and solutions:*
- **OpenEXR without a heavy dependency.** The format's simplest form — one
  part, scanlines, 16-bit floats, ZIP blocks of 16 lines — is written by hand
  (about a hundred lines): the header attributes, an offset table filled in as
  blocks are written, and each block's bytes split into even and odd halves and
  delta-coded before zlib, as the format expects. zlib comes from `flate2` with
  the pure-Rust backend `zip` already uses, half floats from `half` (both were
  already in the dependency tree). A writer checked only against itself proves
  little, so the tests decode the files with the independent `exr` crate (dev
  only): every value, both channel sets, a short last block, clamping.
- **Linear light for EXR, screen colours for PNG.** The worker now hands every
  finished frame back in the renderer's own linear, premultiplied values; the
  editor converts to sRGB bytes only for PNG, and writes EXR straight from them,
  so highlights brighter than white survive.
- **Saving as frames finish.** Each frame is saved the moment it is done, not
  at the end, so a long animation that is stopped (or a crash) keeps what was
  rendered; a failing folder shows one alert, not one per frame.
- **Animated cameras.** A render that looks through a camera object follows
  it: the worker evaluates the scene at each frame and places the camera where
  it is drawn then (animation, Target tags), falling back to the view's camera
  if it was deleted. A test renders three frames of a moving camera and gets
  three different pictures.
- **Older files.** Documents saved with 8.2's Render Settings have no format or
  naming; both are optional in the file (omitted while default), so those files
  load with PNG and `Name0000`, and the golden file is unchanged.
- **One frame, no number.** Numbering only when the range gives several
  pictures, so a still keeps the plain name it had in 8.3 (`shot.png`).
- **On-screen testing:** a document with Frame Range 0–4, Frame Step 2,
  OpenEXR, Name.0000, Alpha Channel and File `anim/shot` rendered three frames
  in 0.3 s and wrote `anim/shot.0000.exr`, `shot.0002.exr`, `shot.0004.exr`
  next to it; the Picture Viewer showed one History entry ("3 frames"), the
  frame count, and the transparent background over the checkerboard; the Save
  page said "Saves 3 frames as …shot.0000.exr …".
- **Driving the app:** posted key presses go through the user's (Greek)
  keyboard layout, which added Greek letters to a typed path, and character
  messages alone are ignored; the test document was prepared instead (the
  golden file with Render Settings added) and opened from the command line.

Phase 8 is complete.

---

## Phase 9 — Splines & spline generators (2026-10-29 – )

| Step | Built | Tests |
|------|-------|-------|
| — | Phase 9 planned in detail: splines, point editing and the Pen, Extrude / Lathe / Sweep / Loft, Text (`IMPLEMENTATION_PLAN.md`) | 521 |
| 9.1 | Spline primitives: Circle, Rectangle, Arc, n-Side, Star, Helix and Flower — curves with a plane, Reverse and intermediate points; drawn as lines in every display mode, picked near their line, framed, filtered, undone and saved | 540 |
| 9.2 | Editable splines: Make Editable on spline primitives; Points mode on a spline — click, rectangle and brush selection, the gizmo on points (tangents along), Bezier handle drags (Shift breaks them), Delete, Select All / Invert; Type and Close Spline in the Attribute Manager | 548 |
| 9.3 | Spline commands and the Pen: Mesh ▸ Spline — Hard / Soft Interpolation, Reverse Sequence, Set First Point (selection follows the points); the Pen tool — click adds a point on the grid's plane, a drag pulls its tangents, a click on the first point closes, Esc / Enter finish, Type option; one undo step per point | 552 |
| 9.4 | Extrude generator: a spline pushed along Auto / X / Y / Z / Custom / Absolute by an offset, subdivided; start and end caps (N-Gons or Triangles) with holes cut out (even-odd nesting, hole bridging), outward whichever way the outlines run; Reverse Normals, Hierarchical; Alt wraps the selected spline, Make Editable bakes the solid; saved; rendered | 564 |
| 9.5 | Lathe generator: a profile turned around the Lathe's Y axis — angle, subdivision, movement (screws, springs), scaling (spirals), Reverse Normals, caps where a closed profile's turn stays open; a full turn closes and shares the points on the axis; saved; rendered | 572 |
| 9.6 | Sweep generator: a profile moved along a path — banking (parallel transport), level or parallel movement, constant cross section at corners, end scale and rotation, start / end growth, caps; Alt wraps two selected splines as profile and path; Make Editable removes both; saved; rendered | 582 |
| 9.7 | Loft generator: a skin over child splines in order — Subdivision U / V, through the sections (Catmull-Rom) or Organic (B-spline), Linear, Per Segment, Loop, caps; sections turned the same way round; Alt wraps every selected spline in selection order; Make Editable removes them; saved; rendered | 589 |
| — | Phase 9 review: export leaves every generator input out and uses the colour shown; only the Subdivision Surface hides its first child; generators follow animated inputs (placed at the evaluated frame) | 592 |
| 9.8 | Text spline: letters' outlines from the built-in font (Ubuntu Light) as closed Bezier segments — multi-line text, Align, Height, Horizontal / Vertical Spacing, plane, reverse; Extrude makes solid letters with their holes; Make Editable; saved; framing (H / O) uses evaluated bounds for texts and generator results | 600 |

**9.1 — Spline primitives**

*Problems and solutions:*
- **Five curve types, one sampler.** Linear, Cubic (Catmull-Rom), Akima, B-Spline
  and Bezier splines are all turned into chains of cubic Bezier spans — Hermite
  tangents become Bezier controls, a B-spline span's four points convert
  exactly — so the intermediate-point modes (Natural, Uniform, Adaptive,
  Subdivided) are written once. Natural and Uniform give the reference's
  documented point counts; Adaptive measures how far each span turns and cuts
  it into just enough even pieces (a circle at 5° gets 72), rather than halving
  pieces, which would give powers of two.
- **Primitives that stay editable.** Each primitive builds a real control
  spline — a circle is four Bezier points with tangents, rounded corners are
  Bezier quarter arcs between straight sides — so Make Editable (9.2) can keep
  it as a spline instead of a polyline. A general corner rounder serves the
  Rectangle and the n-Side, clamping the radius so neighbouring roundings never
  overlap.
- **Seven kinds, one variant.** Adding seven object kinds would have meant
  seven new arms in a dozen exhaustive matches. Splines are one
  `ObjectKind::SplinePrimitive` holding a shape, while `ObjectKindTag` keeps a
  tag per shape for names, icons and menus.
- **Lines in every mode.** The renderer already drew polygon edges with an
  instanced line pipeline; curves reuse it, with a line list built once per
  sampled curve (named by a `CurveId`, like a polygon object's `MeshId`), drawn
  even in shaded modes and in the object's own colour (the shader's unlit
  flag), never filled, never in shadows, ambient occlusion or the path tracer.
- **Picking thin things.** A ray almost never hits a curve, so splines are
  picked on screen: the pointer's distance to the projected polyline, within
  the same few pixels as component picking. A spline under the pointer wins
  over the surface behind it.
- **Files.** The spline kind is additive in version 3; plane, Reverse and the
  intermediate points are left out while default, angles are radians like
  rotations, and counts (sides, points, subdivision) are clamped on loading.
- **On-screen testing:** a document with all seven primitives (made with
  Python's zipfile, since typing letters into the app is unreliable with the
  Greek layout) showed every curve, their icons in the Object Manager, the Star
  in the selection colour with its gizmo and its parameters, and the toolbar's
  spline list.

**9.2 — Editable splines**

*Problems and solutions:*
- **Polygon tools everywhere.** Points mode, its picking, the GPU overlay, the
  selection tools and the commands were all written around polygon meshes.
  Rather than threading splines through every mesh tool, splines got a small
  parallel path: `spline_target` (Points mode on an editable spline), points and
  handles picked and drawn on screen in 2D, and spline branches in the few
  commands that apply (selection, Select All / Invert, Delete). Clicks, frames
  and brush strokes still end in the same `SelectComponents` command, so undo
  and the stored selection work as for polygon points.
- **One point edit for meshes and splines.** The gizmo's `PointEdit` kept the
  original `MeshHandle`; it now keeps either that or a `SplineHandle`. A
  spline's moved points take their tangents along — transformed by the edit's
  linear part — so rotating or scaling points keeps the curve's shape around
  them.
- **Handles that stay smooth.** Dragging a handle moves it in the plane through
  it facing the view; the opposite handle turns to stay in line and keeps its
  own length (Shift breaks the pair). The drag writes live and records one
  "Move Tangent" step; Esc restores the spline as it was.
- **Hot path discipline.** The first version boxed a sampling closure in
  `EvaluatedScene::update`, which the rules forbid on the per-frame path; the
  curve source is now a small enum, sampled by a plain function only when it
  changed.
- **Make Editable keeps the curve exactly.** A primitive's control spline (with
  its plane and Reverse applied) becomes the editable spline, so its samples
  are identical — a test compares them.
- **On-screen testing:** the Circle in the spline test document became a
  "Spline Object" with four points in Points mode; a click selected one, which
  showed its two handles and the gizmo; the Object tab showed Type (Bezier) and
  Close Spline; Delete removed the point and the curve closed through the other
  three. Handle drags, frames and the gizmo's rotation of tangents are checked
  by headless tests (posted drags do not reach egui).

**9.3 — Spline commands and the Pen**

*Problems and solutions:*
- **Selections that follow the points.** Reverse Sequence and Set First Point
  renumber points. The geometry functions return the new spline together with
  an old → new index map, and the command moves the selected and hidden flags
  through it, so the same points stay selected (a test checks it after Set
  First Point).
- **Commands that change nothing.** Set First Point on a point that is already
  first, or Hard on corners, would have made empty undo steps; the command
  compares the result with the spline and its components and records nothing
  when they are equal.
- **Underflow in Set First Point.** `(old - first + n) % n` underflows `usize`
  for points before the new first one; reordered to `(old + n - first) % n`,
  and then rewritten over the map's slice to satisfy clippy's range-loop lint.
- **A click in one frame.** On screen the Pen first added nothing and the click
  deselected the cube: posted clicks arrive as press and release in the same
  egui frame, and by then the pointer's press origin is cleared, so the Pen
  ignored the press and the click fell through to object picking. The Pen now
  falls back to the pointer position and takes every click in the view while
  it is the tool; a headless test sends a one-frame click.
- **When drawing ends.** "Finished" is editor state (`pen_finished`, the spline
  the Pen will not extend). It is cleared as soon as another object becomes
  active, so selecting a spline and picking the Pen again continues it.
- **On-screen testing:** Create ▸ Spline ▸ Pen, four clicks on the floor made a
  Spline object with four points; a click on the first point closed it. In
  Points mode, Select All and Mesh ▸ Spline ▸ Soft Interpolation turned the
  corners into a smooth curve with handles; Mode ▸ Tool showed the Pen's Type
  option. The preview line follows hover, which posted mouse moves do not
  produce in egui; a headless test checks where the cursor meets the floor.

**9.4 — Extrude generator**

*Problems and solutions:*
- **Generators with spline inputs.** The generator code knew only the
  Subdivision Surface (its options were `SubdivisionOptions`, its inputs
  meshes). It now carries `Options::{Subdivision, Extrude}` and `Source` gained
  spline primitives (by parameters) and editable splines (by id and
  interpolation), so the same cache decides when an Extrude is rebuilt: moving
  the Extrude or selecting points changes nothing, a parameter or the spline's
  placement under it does.
- **Which way is out.** A spline can be drawn either way round, and an outline
  can hold holes. The solid projects every closed segment onto the plane across
  the movement, counts how many other segments contain it (even: an outline,
  odd: a hole) and turns outlines counter-clockwise and holes clockwise around
  the movement. Walls built from that order face outwards, and so do caps
  triangulated in the same plane; tests check the enclosed volume for all four
  combinations of outline and hole directions.
- **Caps with holes.** The triangulator only cut simple polygons. Holes are now
  joined to their outline by a bridge from the hole's rightmost point to a
  point of the outline it can see (Eberly's method), and the ear clipper runs
  on the resulting ring, whose bridge points repeat; it already skipped points
  equal to the ear's corners. Triangles that would repeat a point are dropped.
- **The input stays visible.** Generators hide their cage. A spline under an
  Extrude must stay drawn and pickable (it is what you edit), so curves inside a
  generator keep their line and pick shape.
- **On-screen testing:** a document with five Extrudes (a Circle with Ring, a
  rounded Rectangle, a Star, a Flower with three subdivisions and an open Arc)
  showed a tube with a hole, solid shapes and a wall without caps; selecting an
  Extrude showed its Object properties. The same file rendered with the path
  tracer (3110 triangles). Posted drags still do not move egui's panel
  dividers, so the lower Attribute Manager rows were checked headless.

**9.5 — Lathe generator**

*Problems and solutions:*
- **One profile code for two generators.** The Extrude's nesting, outward
  ordering and caps were inside `extrude`. They moved into `profile` (runs
  projected by a closure, nested even-odd, ordered outwards), `caps` (cap
  polygons with holes, counter-clockwise in the projected plane) and `assemble`
  (repeated corners dropped); the Extrude's tests passed unchanged.
- **Which way is out on a lathe.** The profile is measured as (distance from
  the axis, height), so it may lie in any plane through Y. A counter-clockwise
  profile turned the positive way faces the axis, so the shell is flipped for
  positive angles; caps at the start face against the turn. Open profiles are
  ordered by the sign of the area between them and the axis (∑ ρ dy), so a cup
  drawn either way has an outward wall and a downward bottom; tests check
  volumes for both directions and both angle signs.
- **Points on the axis.** A full turn would stack 24 copies of a vase's centre
  point and make zero-area quads. Points on the axis keep one index on every
  ring while nothing but the angle moves them (no Movement, Scaling 100 %);
  faces then lose the repeated corners and become triangles (or vanish).
- **On-screen testing:** a document with five Lathes (a vase from a cubic
  spline, a torus, a four-turn screw with 180 cm of movement, a half turn of a
  rounded rectangle with caps, a spiral shrinking to 25 %) showed all five as
  expected, with the profiles still drawn; the path tracer rendered the same
  file (30 568 triangles).

**9.6 — Sweep generator**

*Problems and solutions:*
- **Two inputs.** Generators took their first child; the Sweep needs the
  first two (profile, path). `ObjectKind::generator_inputs` says how many, so
  Make Editable removes both and nothing inside them is baked on its own;
  `gather_sweep` reads the profile in its own space (moving it changes nothing)
  and the path in the generator's. Alt + create wraps the first two selected
  objects in selection order, moved in one undo step.
- **A frame that does not twist.** Banking transports the profile's X axis from
  one station to the next by the rotation between the path directions, starting
  in the path's mean plane (Newell's normal, largest component made positive,
  so a path on the floor starts level). On a closed path the frame comes back
  turned; the leftover angle is spread evenly round the loop. A saddle-shaped
  loop in the tests has no jump at its seam.
- **Corners.** At a corner the direction is the average of the two edges, and
  the profile is stretched across the corner by 1 / cos(half the turn), so a
  bar swept round a square keeps its width (√2 across the corner); a hairpin is
  limited to 5×.
- **Growth on a closed path.** Partial growth cuts a loop open (once round, by
  length) and it gets caps; end scale and rotation keep following the whole
  path's length.
- **A test that measured the wrong thing.** The closed-tube test first
  compared the seam gap with a step *within* the profile; it now compares it
  with the step between rings, which is what "the seam lines up" means.
- **A panel that grew.** On screen, selecting a Sweep widened the right panel by
  about 16 px: the hint line under its parameters was longer than the panel.
  It now reads "Child 1: profile; child 2: path".
- **On-screen testing:** a document with four Sweeps (a circle along a helix,
  a rectangle along a rectangle, a star along an arc tapering to 15 % with half
  a turn of twist, a ring along a hexagon grown to 70 %) showed a spring, a
  frame, a horn and an open, capped tube; a probe confirmed the horn's
  cross-section (57 cm at the start, 8 cm at the end). The path tracer
  rendered the file (60 296 triangles).

**9.7 — Loft generator**

*Problems and solutions:*
- **Matching sections.** Sections have different point counts and shapes
  (a circle and a square). Each is resampled into the same number of points,
  evenly by length from its first point, so point *j* of every section lines up;
  a closed section gets U − 1 points (its last would repeat the first). Closed
  sections drawn the other way round are turned (keeping their first point)
  so they all run counter-clockwise around the direction of the skin, which
  also makes the skin face outwards; tests loft a frustum with either circle
  reversed and check its volume.
- **Through the sections, or near them.** "Organic Form" was read as an
  approximating surface: the sections become control shapes of a uniform cubic
  B-spline. Mirroring the sections beyond the ends (2·P₀ − P₁) makes both the
  Catmull-Rom and the B-spline curves start and end exactly on the first and
  last section; a test checks that the default skin passes through a narrow
  middle section and the organic one does not.
- **Every child an input.** `generator_inputs` became exhaustive over every
  object kind (no `_` arm) and returns "all" for the Loft, so Make Editable
  removes every section; Alt + create wraps every selected object, in selection
  order, none inside another.
- **On-screen testing:** a document with four Lofts (a vase from four circles
  in the XZ plane, a circle-to-square piece, a looped ring of six sections
  turned around Y, a sheet over four arcs) showed all four as expected with the
  sections drawn; the path tracer rendered the file (6316 triangles).

**Phase 9 review (after 9.7)**

A careful pass over the spline generators before 9.8 found three bugs, all
fixed with tests (592 tests):
- **Export kept the inputs.** `file::exportable` left out only a generator's
  first child and painted the result in that child's colour — right for the
  Subdivision Surface, wrong for the spline generators: a Sweep's path and a
  Loft's other sections were written as empty objects, and every solid came out
  in the splines' light grey. It now leaves out every input
  (`generator_inputs`) and takes the colour the viewport shows
  (`grid4d_eval::generator_color`: the cage's for the Subdivision Surface, the
  generator's own for the others).
- **Unused children hidden.** Every generator hid its first child's subtree as
  a cage; a cube placed under an Extrude disappeared without being used. Only
  the Subdivision Surface hides its cage now.
- **Animated inputs ignored.** Generators read their inputs' placement from
  the base transforms, so an animated Loft section or Sweep path did not move
  the result during playback or in renders. Inputs are now placed at the
  evaluated frame (`Scene::world_matrix_at`), and Make Editable and export bake
  the current frame (`generator_mesh(scene, id, frame)`).
- Docs: the manual's Filter and glTF export sections and the filter spec name
  the spline generators; §12 points to §13.4–13.7.

**9.8 — Text spline**

*Problems and solutions:*
- **A font without a new licence.** The plan asked for a bundled open font.
  egui already embeds Ubuntu Light in Grid4D for its own interface
  (`epaint_default_fonts`, Ubuntu Font Licence), and `ttf-parser` 0.25 was
  already in the dependency tree; using both adds no font file and no licence
  to the repository.
- **Keeping geometry "glam only".** Font parsing went into a new crate,
  `grid4d-text`, between `grid4d-geom` and `grid4d-eval`; the scene stores only
  the parameters (`geom::spline::Text`), with the string as `Arc<str>` so that
  evaluation's per-update clones of curve sources and generator inputs do not
  allocate.
- **Glyph outlines as splines.** TrueType contours mix lines and quadratic
  curves: each quadratic span becomes the equal cubic Bezier (control points
  two thirds of the way to the quadratic one); a contour whose last point lands
  on its first is merged into it. Holes keep the font's direction; the
  generators nest contours even-odd, so "o", "B", "4" and "D" extrude with
  their holes.
- **Bounds the document does not know.** A text's extent needs its font, so
  `ObjectKind::local_bounds` is `None` for it, and evaluation now takes every
  spline's bounds from its cached curve (no longer re-sampling primitives each
  update). On screen, **H** then framed nothing and reset the view: framing
  walked the document, where neither the text nor the Extrude around it has an
  extent. Framing now uses the evaluated bounds of such objects (texts,
  generator results), so H and O frame extruded letters; a test frames an
  Extrude of a text 2000 cm away.
- **A wrong count in a test.** "Text" has five contours (T, x, t and e with its
  hole), not four.
- **On-screen testing:** a document with an Extrude of "Grid4D" (centred, 160 cm)
  and a two-line text showed solid letters with their holes and the outline;
  H framed both; typing into the Text field changed the spline live. The path
  tracer rendered the letters (1728 triangles).

Phase 9 is complete.

---

## Phase 10 — Deformers & MoGraph (2026-10-29 – )

| Step | Built | Tests |
|------|-------|-------|
| — | Phase 10 planned in detail: animated parameters, Bend / Twist / Taper / Bulge / FFD, Current State to Object, Cloner (Linear, Radial, Grid, Object) and Plain / Random effectors; Phases 11–13 (simulation, workspace, extensibility) sketched (`IMPLEMENTATION_PLAN.md`) | 600 |
| 10.1 | Animated parameters: every real-valued Object-tab parameter keyable — key buttons beside the fields, Autokeying and temporary values, F-Curve editor and key strip; evaluated at the frame everywhere (viewport, generators, renders); Make Editable bakes the frame; saved by name | 609 |
| 10.2 | Deformers and the Bend: a deformer reshapes its parent and the parent's subtree (deepest first), inside a cage before smoothing or beside it on the result; Bend with Mode, Strength, Angle, Keep Y-Axis Length, Origin; its box drawn bent and picked; Shift + create under the selection, Fit to Parent; cached; animatable; saved; rendered | 621 |
| 10.3 | Twist, Taper and Bulge (curvature, fillet) beside the Bend; an orange strength handle on the selected deformer, dragged in the view (Shift steps, one undo step, Esc), before the gizmo; animatable; saved; rendered | 629 |
| 10.4 | FFD: a lattice (2–20 points per axis) over the box whose moved points reshape the object by Bernstein blending; edited in Points mode like a spline's points (selection, gizmo, Tweak); Reset Lattice; Size scales it, a new grid regrids it; Delete leaves it; saved with its selection; rendered | 635 |
| 10.5 | Current State to Object (Mesh ▸ Conversion): a polygon copy of what the viewport shows at the current frame (deformers, generators, animation), hierarchy kept, deformers and consumed inputs left out, after the original, selected, one undo step; export writes deformed shapes | 638 |
| 10.6 | Cloner: Linear, Radial and Grid Array layouts, Iterate / Random children, Reset Coordinates; clones as instances drawn in shared batches (1 000 cubes, one draw), picked and selected as the Cloner, framed, filtered, rendered; Make Editable / Current State / export as one object per clone; saved | 649 |
| 10.7 | Cloner Object mode (clones on another object's points or polygon centres, aligned to the normals; the object linked, saved and remapped; hidden objects still carry clones); child groups cloned whole; Cloners inside Cloners cloned with their clones | 653 |
| 10.8 | Plain and Random effectors: Strength, Position / Scale / Rotation, colour, seed, falloff (Infinite, Sphere, Box, Linear; soft edge) drawn as lines; linked through the Cloner's Effectors list (added when created with a Cloner selected); applied in order to clones' placements and colours; saved; rendered | 658 |

**10.1 — Animated parameters**

*Problems and solutions:*
- **Naming parameters.** Tracks needed to name "the radius" of any object
  without a field index that would break when kinds change. `ObjectParam` is
  one closed enum named by meaning (39 values; Radius, Height, Offset, …), with
  `ObjectKind::slot` mapping a (kind, parameter) pair to its field; files store
  the names (`"radius"`, `"size_y"`). A track an object does not have a
  parameter for is ignored.
- **A set of parameters outgrew its bits.** Temporary values are marked in a
  `ParamSet`, a 16-bit mask over the nine transform channels; with 39 object
  parameters after them it became a `u128`. That made `NodeData` larger, and
  clippy then flagged the F-Curve editor's drag enum for very unequal variant
  sizes; the tangent drag now boxes its saved `NodeData`.
- **Evaluation without copies.** Every update reads each object's kind at the
  frame; `NodeData::kind_at` returns the stored kind borrowed (`Cow`) unless a
  parameter is animated, so the hot path still allocates nothing.
- **Which rows get key buttons.** The Object tab is drawn by shared row helpers;
  they now take a `KeyRows` that finds a row's parameter by its label and draws
  the key button after the field (so the label column keeps its alignment).
  A test draws the Object tab of every object and requires exactly one button
  per parameter. It found three real mismatches — a light's falloff radius
  exists only with a falloff, an Extrude's offset and movement depend on its
  Direction, an Arc's inner radius exists only as a Ring — and one label
  clash: the rounding radius row was also labelled "Radius" (now "Rounding
  Radius").
- **Writing edits back.** `NodeData::set_kind_at` keeps animated parameters'
  base values and sends their changes through keys (Autokeying) or temporary
  values, while choices, counts and unanimated numbers are set for all frames.
- **A cut that took too much.** Restricting the falloff radius first went
  through a scripted edit whose end marker matched too late and removed a
  stretch of `param.rs`; the compiler caught it and the code was restored.
- **On-screen testing:** a document with a sphere whose radius is keyed 30 → 110
  over 30 frames, an Extrude of a Star with an animated offset and a Lathe with
  an animated angle: at frame 15 all three were half way, the Radius field read
  70 cm beside a red ring; a click on the ring set a key (red disc, the title
  marked unsaved) and the F-Curve editor showed the Radius curve through three
  keys.

**10.2 — Deformer framework and Bend**

*Problems and solutions:*
- **Who is deformed, cheaply.** The scene walk is pre-order, so a node's
  deformer children are known before its subtree: each visited node pushes its
  switched-on deformer children onto a stack tagged with its depth, and the
  stack is cut back on the way to the next sibling (as the material stack is).
  An object's chain is the stack read deepest group first, siblings in order;
  links hold the matrices into each deformer's space at the frame, so moving or
  animating a deformer is a changed chain.
- **Caching.** Deformed meshes are cached per node by (source mesh id or the
  primitive's parameters, links); idle frames and unrelated edits rebuild
  nothing, and a test moves an unrelated object to prove it. A deformed
  primitive is drawn from its own mesh instead of the shared unit mesh.
- **Generators.** A Bend inside a Subdivision Surface's cage must bend the cage
  before smoothing; generator inputs now carry the chain of deformers between
  them and the generator, applied as the cage is merged. A Bend beside the cage
  is simply in the generator's own chain and bends the result.
- **Drawing the box.** Instead of a new overlay, the box is a polyline: its
  twelve edges cut into pieces and bent by the deformer itself, cached and
  drawn by the curve pipeline and picked like a spline — so the bend shows even
  before an object is attached.
- **Bend maths.** A column turns through `strength · s / height` on a circle of
  radius `height / strength` (keep length) or with its chord the height; points
  to the side follow at their distance, points past the box continue along the
  end's tangent (Limited). Centre origins bend both halves by half the
  strength, mirrored (C) or point-mirrored (S). Strength is stated in degrees,
  not the reference's percentage, and the spec says so.
- **A filter mask one bit short.** The Filter menu's "hide everything" value
  was a fixed nine-bit mask; with the new Deformer entry the existing test of
  every entry failed until it covered ten.
- **Stale menu entries.** Create ▸ Generator still listed Extrude, Lathe, Loft
  and Sweep as greyed "planned" items beside the real ones (left over from
  Phase 9); only the Cloner is planned now, and Create ▸ Deformer lists Twist,
  Taper, Bulge and FFD as planned.
- **A panel that grew, again.** The hint under the Bend's parameters widened the
  right panel by about 46 px on screen; shortened to "Bends its parent's
  subtree".
- **On-screen testing:** a tube bent 120° into an arch, a column curled into an S
  (Center S-Shape, 180°) and a Subdivision Surface bent towards −Z (Angle 90°)
  showed with their boxes bent alike; selecting a Bend showed its rows with key
  buttons. The path tracer rendered the three shapes (6272 triangles).

**10.3 — Twist, Taper, Bulge and the strength handle**

*Problems and solutions:*
- **No formulas to follow.** The manual names the parameters and their effects
  but not the shapes, so the spec states ours: a Twist turns by
  `Angle · t`, a Taper scales distances from the axis by `1 − Strength · g(t)`
  with `g = t^(1 + Curvature)`, a Bulge by `1 + Strength · b(t)` with
  `b = 1 − |2t − 1|^(2 + 2·Curvature)`; Fillet eases with `3x² − 2x³`. The tests
  check the described effects (top to a point, middle doubled, ends kept).
- **Two strengths.** The Bend's strength is an angle, the Taper's and Bulge's a
  percentage; since an `ObjectParam` has one unit, the percentages are a new
  `Amount` parameter labelled "Strength" (labels only need to be unique within
  an object, which the key-button test checks).
- **One handle model.** Each deformer says where its handle is, which plane it
  moves in and what strength a point in that plane means; the viewport code is
  the same for all four. The Bend's inverse has no closed form, so it searches
  along the arc (two turns each way, then halving steps).
- **The gizmo got there first.** A headless drag on a Bend's handle did nothing:
  the gizmo, handled before the other tools, took the press because the
  handle sat on its Y arrow. The handle is now tried before the gizmo, which is
  what a user grabbing it expects.
- **A test with a wrong premise.** "The bounds change" fails for a Taper, whose
  base keeps its width; the test compares the deformed points instead.
- **On-screen testing:** a twisted column (180°), a tapered cylinder (80 %,
  curvature 60 %) and a bulging one (60 %, fillet) showed correctly, the
  selected Bulge with its handle on the X arrow; the path tracer rendered all
  three. Posted mouse drags do not reach the viewport (a gizmo drag did not move
  an object either), so dragging the handle is checked by the headless test.

**10.4 — FFD**

*Problems and solutions:*
- **Editing a lattice without a new editing path.** The plan expected a third
  case in the gizmo's point edits. Instead the lattice is stored as a linear
  spline's points (`SplineHandle`) with `Components`, and
  `ObjectKind::{points, points_mut}` gives "the points Points mode edits as a
  spline's" for both editable splines and FFDs; the point drawing, picking,
  click / rectangle / Live Selection, Select All / Invert, the gizmo and Tweak
  all work on the lattice with a handful of changed matches. Delete is the one
  command kept away from it (removing lattice points would break the grid).
- **A deformer that carries data.** The other deformers are `Copy`; the FFD's
  chain entry holds its lattice (a shared handle), so `Deformer`, `Link` and
  `Active` became `Clone` — still no allocation per update.
- **Size versus lattice.** Lattice points are stored in the deformer's space,
  so a new Size scales them (Fit to Parent too), and a new grid starts a
  regular lattice and clears its selection, since the old points no longer
  correspond.
- **The maths.** Bernstein weights per axis (computed into stack arrays of 20)
  blend each lattice point's offset from its grid place; a test lifts one
  corner and checks that corner moves by the full amount and the opposite one
  not at all. Clippy asked for the weight loops to iterate the weights directly.
- **On-screen testing:** a sphere under an FFD whose top-middle point is lifted
  and one side pushed out became an egg-like shape; in Points mode the 27
  lattice points and their lines showed over it. The path tracer rendered it.

**10.5 — Current State to Object**

*Problems and solutions:*
- **Where the shown shape lives.** Deformed meshes exist only in the
  evaluation's cache. Rather than deforming again in the UI, the command builds
  an `EvaluatedScene` at the current frame and reads what each node draws: a
  generator's result through its drawable's mesh key, and a deformed shape
  through the new `EvaluatedScene::deformed(id)`, which checks the cached mesh
  is still in use (the cache keeps entries for one revision, so a frame change
  alone could leave a stale one).
- **Selections on the copy.** Deforming moves points only, so a deformed
  polygon object keeps its selections and hidden elements — unless hidden
  polygons were left out of the shape, then they are dropped.
- **Inserting a hierarchy as one step.** Children need their parent's new
  `NodeId`, so the copies are applied one by one (parents first) and recorded
  together, newest first, with all-or-nothing rollback, as Merge does.
- **Export.** It now uses the same evaluation for deformed shapes, which the
  10.2 notes left for this step.
- **On-screen testing:** a cube under a Twist, then Mesh ▸ Conversion ▸
  Current State to Object: a polygon "Cube" appeared after the original,
  selected and twisted; switching the Twist off straightened the original while
  the copy stayed twisted. (Typing into the Coordinates fields does not reach
  the app through posted messages, so the copy was not moved aside.)

**10.6 — Cloner framework**

*Problems and solutions:*
- **Clones beside the nodes, not among them.** Making clones extra
  `EvaluatedNode`s would have broken everything that looks a node up by id
  (animation, Target tags, the gizmo). They are a second list,
  `EvaluatedScene::instances()`, built after animation and aims so they follow
  the Cloner; consumers chain it after the nodes (`objects.chain(clones)`), so
  drawing, picking and the path tracer each needed a few lines and no
  allocation.
- **Hiding the children but keeping their shapes.** During the walk the
  Cloner's direct children record what they would draw (drawable, pick shape,
  bounds) as `Source`s, then are hidden like a cage; the instances reuse those
  drawables, so a deformed child or a generator child is cloned as shown, and
  same-shape clones land in one batch.
- **Selecting and framing a Cloner** without a surface of its own: its bounds
  become the union of its clones' (so selection boxes and H / O work
  unchanged), and a new `PickShape::Clones` lets rectangle selection take it
  while a ray never hits the empty space between clones.
- **A disabled Cloner hid its children**: evaluation treated "disabled and not
  a mesh generator" as hidden. The test now asks `is_generator()`, which
  includes the Cloner.
- **Export wrote the child as well as the clones**: the exporter skips a
  generator's inputs only when it has a mesh; a Cloner's children are skipped
  explicitly. Found by the export test.
- **The Attribute Manager widened** with a long hint under the Cloner's rows;
  shortened.
- **On-screen testing:** a Radial Cloner of a cube and a sphere (12 clones,
  aligned) and a 4 × 4 × 4 Grid Array picking children at random; clicking a
  clone selected its Cloner; the path tracer rendered all 10 156 triangles.

**10.7 — Cloner Object mode, groups, nested cloners**

*Problems and solutions:*
- **An object link in a geometry type.** `grid4d-geom` cannot name a
  `NodeId`, so the layout (`Layout::Object(Surface)`) holds only how clones
  sit on a surface, and the link lives in the scene:
  `ObjectKind::Cloner { cloner, object }` (a constructor, `ObjectKind::cloner`,
  kept the 10.6 call sites short). The file stores it by object index and
  resolves it after every object exists, like Target tags; Merge remaps it.
- **Groups and nesting in one rule.** Instead of only the Cloner's children,
  every object inside an enabled Cloner is recorded (its nearest Cloner, and
  whether it is a child), so a clone of a child brings the parts below it.
  Cloners are built deepest first; when an outer Cloner meets an inner one
  among its parts it copies the inner one's instances (already built) under
  its own placement, and the inner ones are then dropped from the list — one
  `retain`, no allocation.
- **The object's shape.** Shown objects give the mesh the viewport draws (a
  generator's result, a deformed shape); a hidden polygon object or primitive
  still works through its own mesh, the primitive's built once and cached
  while its parameters stay the same.
- **Normals on points** are the area-weighted sums of the polygons' Newell
  vectors, accumulated in a reused buffer; Align turns the clone's Y axis
  onto them, transformed by the inverse transpose so scaled objects keep
  correct normals.
- **On-screen testing:** cones on every polygon of a sphere (Object mode,
  Polygon Center, aligned) and ten towers of four turning, shrinking cubes (a
  Linear Cloner inside a Radial one); the path tracer rendered both.

**10.8 — Effectors**

*Problems and solutions:*
- **Where effects go.** An effector changes the clone's layout placement, so
  it is applied to `cloner world × placement` (the falloff weighed at that
  point, in the effector's space), and only then the child's own placement
  and the parts of a cloned group follow — a lifted clone lifts its whole
  group.
- **Colours across parts without allocating.** Several effectors blend one
  after another; the chain collapses to `colour × keep + tint` per clone (two
  numbers kept while the effectors run), applied to every part and to the
  clones of an inner Cloner.
- **Randomness that never flickers.** Random values come from a hash of the
  seed and the clone's number, not from a running generator, so a clone keeps
  its values whatever else changes.
- **A name clash in the file format.** Lights already had a `FalloffDto`; the
  effector's is `EffectorFalloffDto`. Its serde default first gave a zero-size
  falloff when omitted — the round-trip test caught it; it now defaults to the
  effector's own default.
- **Linking in one undo step.** A new effector needs its id before it can join
  a Cloner's list, so `create_effector` applies the insert, then the lists,
  and records the inverses together (as wrapping in a generator does).
- **On-screen testing:** an 11 × 11 grid of cubes, a Random effector scattering
  and turning them and a Plain effector with a soft Sphere falloff lifting,
  enlarging and reddening those near it; the falloff's circles drawn; the path
  tracer rendered the colours.

Phase 10 is complete: deformers, the Cloner and effectors, with animated
parameters, are undoable, saved, picked, exported and rendered.

---

## Phase 11 — Simulation (2026-10-30 – )

| Step | What was built | Tests |
|------|----------------|-------|
| — | Phase 11 planned in detail: rigid and collider bodies as a Dynamics tag, `rapier3d` 0.36 in a new `grid4d-sim` crate (metres inside, arrays at its edge), a per-frame cache in editor state keyed by the simulation's inputs, evaluation overrides, clones as bodies, saved caches (`IMPLEMENTATION_PLAN.md`) | 658 |
| 11.1 | Rigid Body / Collider Body (one Dynamics tag: motion, shape, bounce, friction, mass, damping, start velocity) from the Tags menus, edited, saved; Simulation settings in the Project settings, undoable, saved; the `grid4d-sim` crate on `rapier3d` 0.36: a ball falls ½ g t² and rests on a collider, deterministically | 665 |
| 11.2 | The simulation core: bodies from tagged objects as the viewport shows them at the start frame (Compound groups, box / sphere / convex hull / mesh shapes, mass, bounce, friction, damping, start velocity), stepped in sub-steps with animated colliders following their keys, recorded per frame; not yet shown in the viewport (11.3) | 671 |
| 11.3 | The simulation in the viewport: simulated as the frame advances (a budget per refresh), cached and shown at once when revisited (a green bar on the timeline), dropped only when the motion's inputs change; Bake Simulation (progress, Esc) and Clear Simulation Cache; renders, Current State to Object and export show it | 677 |
| 11.4 | Clones as bodies: a Rigid / Collider Body tag on a Cloner makes every clone a body (a cloned group one piece), colliding with each other and with everything; clones start where the layout and effectors put them; shown, rendered, baked and exported where the simulation has them | 680 |
| 11.5 | Simulated frames saved with the document and shown at once when reopened (kept only if the bodies still start the same); Cache Memory limit with a status-bar warning; a benchmark of 1 000 falling cubes; the manual's Simulation chapter | 683 |

**Planning notes:**
- **The engine's maths library.** `rapier3d` 0.36 (the latest, 2026-10) uses
  glam 0.33 through `glamx`; we are on glam 0.34. Rather than hold glam back
  or write a solver, the physics lives in its own crate and talks to the rest
  through plain arrays (decision D10).
- **Keeping evaluation independent.** The simulation needs evaluated meshes,
  and evaluation must show simulated poses; a general override hook in
  `grid4d-eval` (world matrices by node or clone) keeps the arrow one way:
  eval ◀ sim ◀ ui.

**11.1 — Scene data and the physics crate**

*Problems and solutions:*
- **Two glam versions.** Rapier 0.36 builds on glam 0.33 (via `glamx`); ours
  is 0.34. The engine lives in `grid4d-sim` and every value crosses its edge
  as an array (`convert.rs`), converting centimetres to metres on the way; a
  test checks the round trip.
- **Less glue than expected.** Rapier 0.36 ships a `PhysicsWorld` holding the
  pipeline, sets and solvers, so the crate's `World` is a thin layer: bodies
  from a `Body` (dynamic or kinematic, restitution, friction, density or mass,
  start velocity), a frame of sub-steps, poses back in centimetres.
- **Presets of one tag kind.** Rigid Body and Collider Body are one Dynamics
  tag (an object has at most one of each kind), so `EditorCommand::AddTag`
  now carries the tag to add rather than its kind; the Object Manager's
  right-click menu passes menu entries by index, since its actions are `Copy`.
- **Clippy:** a helper placed after the test module was moved above it.
- **On-screen testing:** a sphere with a Rigid Body tag above a floor with a
  Collider Body tag: the tag icons in the Object Manager, the tag's settings
  in the Attribute Manager, the Project settings. (Scrolling to the Simulation
  section does not reach the app through posted messages; it is covered by
  the undo test.)

**11.2 — Simulation core**

*Problems and solutions:*
- **Scale.** Engine bodies have a position and a rotation only, so each
  object's world matrix is split: the scale goes into the collider points
  (every part mapped into the body's unscaled space), and the cache keeps the
  start scale to rebuild full matrices.
- **Custom Mass and Rotational Mass.** The engine takes a density or a mass
  per collider, but a body can have several parts and Rotational Mass has no
  setting. Each collider's mass properties are computed here instead: a
  Custom Mass is spread over the parts by their volume, and Rotational Mass
  divides the inverse inertia. A test checks a 100 cm cube at density 1
  weighs 1 kg and a custom 7 kg holds whatever the size.
- **Combining surfaces.** Bounce takes the higher of two bodies' values and
  friction their product (as the spec says), set as the engine's combine
  rules on every collider.
- **Animated colliders** are kinematic: before every sub-step they are moved
  to where their keys put them at that sub-step's end, so a paddle sweeping
  through a box pushes it along.
- **Speed:** the dev profile optimises dependencies, so the physics tests run
  in milliseconds.
- **On-screen testing:** nothing to see yet — the cache reaches the viewport
  in 11.3; the step is covered by its physics tests.

**11.3 — Playback, cache and renders**

*Problems and solutions:*
- **Showing poses without evaluation knowing about physics.** `grid4d-eval`
  got a general `Overrides` (world matrices by node) applied after animation
  and Target tags; an overridden node's change is carried to its subtree as a
  delta matrix, so a simulated object's children follow it. Setting the same
  overrides again costs nothing (no re-evaluation), so idle frames stay free.
- **When is the cache stale?** Comparing whole documents would drop it on
  every selection. The key holds only what can change the motion: the
  settings, the frame rate and start, and for each body its start world
  matrix, its subtree's data (names left out) and what above it animates or
  hides it. It is rebuilt only when the scene revision changes.
- **Simulating without freezing the UI.** No worker thread: the engine is
  fast, so the viewport advances the simulation within 8 ms per refresh
  (40 ms while baking) and asks for another refresh while frames are missing.
- **Renders on their own thread** cannot borrow the editor's simulation. They
  take a `Replay`: a copy of the cache plus the document, which simulates any
  missing frame itself — the same motion, since a run is deterministic. A test
  renders frame 40 from a cache holding only the start and finds the cube
  fallen out of view.
- **Baking simulated poses.** Current State to Object and export now take the
  overrides too, turning a simulated world matrix back into a transform under
  the object's (evaluated) parent.
- **On-screen testing:** five cubes and a ball dropped on a floor: scrubbing to
  frame 61 showed them settled with the cache bar to 61; Simulate ▸ Bake
  Simulation filled the bar to frame 90; scrubbing back to 37 showed the
  cached frame at once. (Ctrl+R cannot be sent by the test driver; the render
  path is covered by the test above.)

**11.4 — Clones as bodies**

*Problems and solutions:*
- **A clone has no node.** Clones are instances, rebuilt with every
  evaluation, so they cannot be "placed" like objects. A simulated clone is
  given its **change since the start** (`world(f) × world(start)⁻¹`), applied
  to all its parts after the instances are built — a cloned group keeps its
  arrangement and the layout is not stored twice.
- **The Cloner's bounds** (selection box, framing) were computed from the
  layout; they are made again from the moved clones whenever a clone moves.
- **One body per clone with several parts:** the body is framed by the
  clone's first part, and every part's shown mesh becomes a collider in that
  frame, so a group of a cube and a sphere tumbles as one piece.
- **What else a clone's start depends on:** a tagged Cloner's effectors and
  Object mode object are not below it, so the inputs key now also holds their
  start place and data; moving an effector re-simulates.
- **On-screen testing:** a tagged 5 × 3 × 5 Grid Array of cubes and spheres
  dropped onto a tilted ramp: baked to frame 120, the clones slid off the ramp
  and scattered on the floor; scrubbing showed the cached frames.

**11.5 — Saved caches and limits**

*Problems and solutions:*
- **Where a saved cache lives.** It is not part of the document's undoable
  data, so it travels beside it: `grid4d_io::save_with_cache` /
  `load_with_cache` take and give a `SimulationCache` (plain scene data, so
  `grid4d-io` needs no physics), while `save` / `load` stay as they were.
- **Never trusting a file.** The poses' entry is read against the size the
  description claims (frames × bodies × 28 bytes), capped at 2 GiB; a file
  claiming one frame more than it holds is refused (a test edits the claim).
- **Is a saved cache still right?** The engine's state cannot be saved, and a
  file edited elsewhere could hold frames of another scene. On opening, a
  fresh simulation of the document is built (frame 0 only) and the saved
  frames are kept only if they agree with it: same bodies, scales and start
  poses. Past the saved frames the fresh simulation runs on — the same motion,
  being deterministic (a test compares frame 50 both ways).
- **The memory limit** is a setting that changes no motion, so it is left out
  of the inputs key: raising it keeps what is cached.
- **The benchmark** uses `criterion` without its default features (no plots,
  no thread pool): building 1 000 bodies takes ≈ 2.3 ms, a frame of 1 000
  cubes falling into a box ≈ 4.6 ms with 5 sub-steps.
- **Clippy** asked for `is_multiple_of`.
- **On-screen testing:** five cubes and a ball baked and saved with File ▸
  Save: the file held `simulation.bin` (17 836 bytes: 91 frames × 7 bodies);
  reopened, the cache bar was full at once.

Phase 11 is complete: rigid and collider bodies on objects and clones,
simulated with rapier3d, cached, baked, saved, rendered and exported.

---

## Phase 12 — Workspace (2026-10-30 – )

| Step | What was built | Tests |
|------|----------------|-------|
| — | Phase 12 planned in detail: docking layouts on `egui_tiles` with Standard / Modeling / Animate presets, Preferences (units, undo depth, autosave, viewport defaults), Dark / Darker / Light themes, Layers, Takes (the document holds the active take; switching is an undoable swap; Auto Take), the interface in Greek (`tr` with English keys) (`IMPLEMENTATION_PLAN.md`) | 683 |
| 12.1 | Docking layouts on `egui_tiles`: every manager and the viewport a pane that docks as a tab or a split, closes and reopens from the Window menu; Standard / Modeling / Animate layouts, Reset Layout; the arrangement remembered between runs | 689 |
| 12.2 | Preferences (Edit ▸ Preferences…): the length unit for every length field and the grid HUD (typed units converted), Undo Depth, Autosave with crash recovery, view defaults; saved between runs | 697 |
| 12.3 | Dark, Darker and Light themes (Preferences ▸ Interface ▸ Theme) for every panel, menu, window and icon; the 3D view keeps its own colours; a contrast test for every theme | 699 |
| 12.4 | Layers: a coloured, named table in the document with Solo, View, Render, Manager, Locked, Animation, Generators and Deformers switches; objects on a layer (children inherit it); the Layer Manager, layer chips in the Object Manager, a Layer field; saved and merged | 708 |
| 12.5 | Takes: variations of the document (transform, visibility, parameters, tags, display colour, a camera, render settings) recorded automatically in the active take, switched as undo steps, rendered by choice; the Take Manager; saved | 713 |
| 12.6 | The interface in Greek (Preferences ▸ Interface ▸ Language; English by default): 1 012 texts through `tr`, switched at once; a test that no shown text lacks Greek | 716 |

**Planning notes:**
- **The docking library.** The plan named `egui_dock`, to be checked against
  egui 0.37 first: its newest release (0.21.1) still needs egui 0.36. Rather
  than write a splitter tree, Phase 12 uses `egui_tiles` 0.18, released for
  egui 0.37 by egui's own authors, which also serialises its layout
  (decision D13).
- **Takes without take-aware panels.** Keeping the active take's state in the
  document and making a switch one undoable swap means the panels, the
  evaluation and the path tracer need no changes; only edits (recorded as
  overrides while a take is active) and renders (which apply a take to their
  copy) know about takes (decision D14).

**12.1 — Docking layouts**

*Problems and solutions:*
- **Panels that showed their own tabs.** The Object, Attribute and Coordinate
  Managers and the timeline, F-Curve editor and Material Manager each drew a
  tab strip and kept which tab was in front in editor state
  (`ManagerTab`, `BottomPanel`). Those strips are gone: each panel now draws
  only its contents and the tile tree owns the tabs; the F-Curve editor kept
  its header row (`widgets::header_row`).
- **Keys meant for a manager.** Delete, Ctrl+N, H, S and Tab asked which
  bottom tab or manager was in front. They now ask `EditorState::panes`: the
  panes drawn this frame (`is_shown`) and the one under the pointer
  (`hovered`), both marked by the tile `Behavior` while it draws them.
  Shortcuts that show a manager set a request (`panes.show`) that the
  workspace handles at the start of the next frame.
- **Where a reopened pane goes.** Each pane names the panes it usually sits
  with (`Pane::neighbours`); a reopened pane joins the first of their groups
  that is still open, or wraps the whole tree in a split when none is.
- **A saved tree from elsewhere.** A saved arrangement may hold a pane twice
  or nothing at all (another version); `Workspace::repaired` gives the preset
  back then, and adds the Viewport if it is missing. A first version also
  added every missing pane — which would have reopened closed managers on
  every start; closed panes now stay closed (a test saves and loads one).
- **Name clashes.** `egui::Layout` and the workspace's `Layout` meet in the
  menu bar (imported as `PaneLayout`); `Tree::new` needs a stable `Id`.
- **Clicks on tabs in the on-screen driver.** Posted mouse messages open menus
  but never reached the tabs (which sense both clicks and drags), so a test
  clicks them instead: it finds the Coordinates tab and its × through egui's
  accessibility tree and sends real pointer events — the tab comes to the
  front, the × closes it.
- **On-screen testing:** Standard, Modeling and Animate switched from the
  Layout menu; the Window menu highlights the panes that are showing; after a
  restart the Modeling arrangement came back as it was left.

**12.2 — Preferences**

*Problems and solutions:*
- **Units without threading them through every panel.** Lengths are edited in
  dozens of row helpers that never see the editor state. The unit is put on
  the egui context each frame (`preferences::set_units`) and read by
  `widgets::length`, a `DragValue` over the stored centimetres with a custom
  formatter and parser; tests that never set it see centimetres. Ranges and
  drag speeds stay in centimetres, so no caller changed beyond the widget.
- **Decimals.** A centimetre field with two decimals would show metres to the
  centimetre only; each unit adds the decimals it needs (metres and feet two,
  inches one) and trailing zeros are dropped, so what a field shows reads back
  as the same length (a round-trip test over every unit).
- **Whose recovery copy is it?** A copy found at startup could belong to
  another Grid4D still running. Each session holds a lock on its own
  `.lock` file (`File::try_lock`, in std since Rust 1.89); the system releases
  it when the process ends however it ends, so a copy whose lock can be taken
  is a crashed session's. A recovered copy becomes this session's own (renamed
  and locked), so it survives a second crash before the next autosave.
- **Writing without a hitch.** The copy is written by a thread from a clone of
  the document (cheap: meshes are shared handles), to a `.part` name renamed
  when complete. The app asks to be woken when the next copy is due, so an
  idle window still autosaves.
- **The undo depth** changes outside commands, so `commands::apply_pending`
  compares it with the history's limit each frame and trims at once, purging
  deleted objects only the dropped steps could restore.
- **Clippy** asked for a by-value `ShadingMode` in the serde helper, whose
  signature serde fixes (an `expect` with the reason).
- **On-screen testing:** Edit ▸ Preferences… opened the window; choosing
  Metres turned the Cube's P.Y into "1 m" and the HUD into "Grid Spacing : 1
  m"; the grid switched off with Apply to Views and stayed off after a restart.
  With Autosave at one minute, a new cube left a copy after a minute; the app
  was then ended abruptly, and on the next start *Recover Unsaved Work?* came
  up; Recover brought the document back with the extra cube and an asterisk
  in the title.

**12.3 — Themes**

*Problems and solutions:*
- **Constants everywhere.** About 270 uses of `theme::palette::NAME` in 26
  files read compile-time constants. They became fields of a `Palette` value
  returned by `theme::palette()`, which reads the theme from an atomic (no
  lock, no allocation, so hot paths are unaffected); the rewrite was a single
  mechanical substitution (`p::TEXT_DIM` → `p().text_dim`). One binding named
  `p` in the F-Curve editor shadowed the function and was renamed.
- **The view in a light theme.** The view's background stays a darker grey (as
  in the reference), so dark text or light-theme accents drawn over it would
  vanish. What is painted over the view — the HUD, the axis triad, the
  gizmo, spline and deformer handles, the Pen, snapping marks and the
  component colours — reads `theme::view_palette()`: the Dark palette in
  Light, the Darker palette in Darker.
- **Contrast.** A test computes WCAG contrast for every theme. It caught the
  Light theme's orange highlight at 2.9 : 1 against the headers; it was
  darkened to pass 3 : 1.
- **egui's own theme.** Light installs its style in egui's light slot
  (`dark_mode` off), so egui's built-in widgets (combo arrows, check marks,
  text cursors) pick light-theme defaults too.
- **On-screen testing:** Preferences ▸ Theme switched to Light at once
  (panels, menus, icons; the view unchanged), it was still Light after a
  restart, and Darker deepened every panel and the view.

**12.4 — Layers**

*Problems and solutions:*
- **Inheritance without walking up for every object.** The evaluation walk
  already keeps a stack of inherited materials; layers got the same stack, so
  each object's effective layer costs nothing extra. Code that looks at one
  object on its own (deformers, the gizmo, the Object Manager) asks
  `Scene::effective_layer`, which walks up the hierarchy — but returns at once
  while the document has no layers.
- **Inside generators.** A generator's inputs are read by their own walks,
  which only reach objects under a shown generator: there an object without
  a layer of its own shows like its parent, so only its own layer needs a
  check (`Layers::shows_own`).
- **Animation off everywhere.** World matrices are computed in two places —
  the evaluation's animation pass and `Scene::world_matrix_at`, which the
  gizmo, deformers and generator inputs use. Both read the document's own
  transform for objects on a layer whose Animation is off, so what is drawn
  and where the gizmo sits agree.
- **Locked.** Rather than teach every tool about locking, a locked layer's
  objects get no pick shape (so clicks and rectangle selection pass them by;
  they can still be snapped to), and `Scene::protection` reports every channel protected, so the
  gizmo and the Coordinate Manager leave them alone. The Object Manager still
  selects them.
- **Dragging between panels.** The Object Manager keeps its drag to itself;
  it now reports it as `EditorState::object_drag`, set at the start of each
  frame, so the Layer Manager sees it on the frame the button is released,
  whichever pane is drawn first.
- **Saving a broken colour.** The round-trip test found that a non-finite
  layer colour was written without complaint (only reading refused it); saving
  now refuses it too, as for materials.
- **Layout.** The first Layer Manager placed its columns with `add_sized`,
  which centred names and let the switch columns drift; rows now place the
  chip, the name and each switch at fixed positions from the right edge.
- **On-screen testing:** a scene with three layers (Set locked, Props, Proxies
  hidden): the Proxy Box was hidden and its chip shown; clicking V showed it;
  S on Props left only the crate and the ball; clicking the locked floor
  selected nothing, clicking the cone selected it. Dragging rows cannot be
  driven by posted mouse messages, so the drop onto a layer is tested in
  code.

**12.5 — Takes**

*Problems and solutions:*
- **Panels that know nothing about takes.** The document always holds the
  active take's values (decision D14); Main's values for what that take
  overrides wait beside it in `Takes`. Switching is one swap, so every panel,
  the evaluation, the simulation and the path tracer work unchanged.
- **Recording without touching every tool.** All undo steps pass through
  `History::record`, so Auto Take lives there: it compares each step's
  inverses (`SetData`, `Move`, `SetRender`) with the document and writes what
  changed into the active take, as one more edit of the same step. Edits of
  the takes themselves (clearing an override) use `record_as_is`, or clearing
  would be recorded as a new override.
- **An exact undo for switching.** Storing the document's values back into
  the take when leaving it (as first written) would let switching away and
  back change the take, so switching is a pure swap — the take already holds
  those values, since edits are recorded as they happen — and the random
  undo/redo test records in the take like the editor does.
- **Objects deleted while overridden.** A deleted object is only detached
  (undo can bring it back); the swap writes into detached objects too, so
  Main's values are not lost while it is away. The random test caught a
  second case: Main's parameters of an object whose kind had changed were
  skipped and so lost; Auto Take now drops parameter overrides when an
  object becomes another kind (Make Editable), and the swap always writes.
- **Rendering another take.** The render job gets a copy of the document
  switched to that take — the active take stays as it is; a take's camera is
  the one the render looks through.
- **On-screen testing:** New Take made a take active; unticking Visible in
  Editor in the Basic tab hid the cube and the Take Manager listed
  "Cube · Visibility"; clicking Main showed the cube, clicking the take hid it
  again.

**12.6 — Greek**

*Problems and solutions:*
- **Finding every text.** About a thousand texts lived in 40 files. Scripts
  wrapped the literals passed straight to egui widgets in `tr(…)`, enum labels
  where they are shown, and the `format!` texts became `trf` with numbered
  placeholders (Greek word order differs: "{0} Object" became
  "Αντικείμενο {0}"). The label-drawing helpers translate their argument
  themselves, which keeps the Attribute Manager's key buttons on their
  English row names. Texts in constants and `match` arms are marked with
  `key(…)` (a `const fn`) and translated where they are shown.
- **A test instead of a list.** A scanner reads the sources and gathers what
  the interface shows: `tr`/`trf`/`key` literals, the first literal of the
  label helpers, undo step and alert names, and every literal in the bodies
  of `fn label`, `fn hint`, `fn title` (in this crate and the crates whose
  labels it shows). It fails on any text without Greek and on any Greek no
  code uses. Two traps it met: files with an early `#[cfg(test)]` item (cut
  at the test module instead) and Rust's `\` line continuation inside a
  string (the key is the joined text).
- **A check that compared English text.** Saving a failed render looked for
  a note starting with "Not saved"; with Greek notes it never would. It now
  compares with the translated prefix.
- **Longer labels.** Greek labels are often longer than the 128-point label
  column; labels are now clipped to their column and show in full on hover,
  and the Preferences window is wider.
- **Tests never switch the language.** The language is one atomic for the
  whole process, so a test switching it could change another test's texts
  running at the same time; the tests check the table directly instead.
- **On-screen testing:** Preferences ▸ Language ▸ Ελληνικά switched the menus,
  managers, tabs, tooltips and status bar at once; Greek came back after a
  restart; the Basic tab's long labels were clipped neatly.

Phase 12 is complete: docking layouts, Preferences, themes, layers, takes and
the interface in Greek.

---

## Phase 13 — Extensibility (2026-10-30 – )

| Step | What was built | Tests |
|------|----------------|-------|
| — | Phase 13 planned in detail: plugins as Rust crates built in and registered from a list (`grid4d-plugin`: parameter schema, generator, deformer and command traits; `ObjectKind::Plugin`; missing plugins kept), scripting in Rhai through `SceneEdit`s (one undo step per run, an operations limit), the Script Manager, SDK documentation (`IMPLEMENTATION_PLAN.md`) | 716 |
| 13.1 | Plugins: the `grid4d-plugin` API (parameter descriptions, generator plugins, the registry), plugin objects in documents (kept when their plugin is missing), Create ▸ Plugins, parameters in the Attribute Manager, the example Gear | 726 |
| 13.2 | Deformer plugins (in the deformer chain, their box, a handle, Shift-create under the selection, Fit to Parent) and keyed plugin numbers (key buttons, F-Curves, files, takes); the example Wave | 732 |
| 13.3 | Command plugins: the Plugins menu, an options dialog from the plugin's description, changes applied as one undo step (or the plugin's message); the example Scatter | 737 |
| 13.4 | Scripting core: Rhai scripts on a copy of the document (objects, placement, parameters, hierarchy, materials and layers, plugin commands), one undo step, errors with line and column, an operations limit; Script ▸ Run Script File… | 743 |
| 13.5 | The Script Manager: the script library with five examples, the editor with line numbers, Run and Ctrl+Enter, the console; Script ▸ lists the library | 749 |
| 13.6 | Guides for plugin and script writers (`plugins.md`, `scripting.md`, its examples tested), the manual's Plugins and Scripts chapters, the Greek checked on screen, the phase's acceptance; Phase 13 complete | 751 |

**Planning notes:**
- **Why plugins are built in.** Loading plugin libraries at run time would
  need `unsafe` (forbidden in the workspace) and a stable ABI Rust does not
  have; plugins are crates the binary lists, and the plugin API is a crate of
  its own, so a plugin depends on nothing else of Grid4D (decision D16).
- **Why Rhai, not Python.** Rhai 1.27 (released 2026-10-21) is pure Rust,
  sandboxed and needs nothing installed; Python through `pyo3` 0.30 would
  need a Python runtime found or bundled on every platform and a more complex
  build (decision D17).
- **Plugins without plugin awareness.** Plugin objects are one more
  `ObjectKind` with a type id and values, so undo, takes, layers, animation,
  files and the path tracer handle them like any object; only evaluation and
  the Attribute Manager ask the registry.

**Fix (12.2's autosave, found by CI on Linux and macOS):** a recovery
session was named after the process and the millisecond it started; two
sessions made within one millisecond (as the recovery test does, quickly on
fast runners) got the same name, so discarding treated the other's copy as
its own and left it. Names now also count the sessions of the process; a
test makes fifty at once.

**13.1 — Plugin API and generator plugins**

*Problems and solutions:*
- **One more kind, no plugin awareness.** `ObjectKind::Plugin` holds only a
  type id and values by name, so undo, takes, layers, Merge and the file
  format needed no plugin knowledge; the exhaustive matches pointed at the
  ten places that had to say what a plugin object is (none, a group, or "a
  generator" for the view filter).
- **Where the registry lives.** Evaluation runs in library code that the
  path tracer, exports and tests call, so the plugins are installed once
  into a `OnceLock` by the binary (`src/plugins.rs`), and each test binary
  installs the Gear once through a `std::sync::Once`.
- **Values by name, checked when read.** Documents keep values as they
  were set; `Values` gives the plugin each one in range, or its default
  when it is missing or of another type, so plugins can change their
  parameters without breaking old files — and values a plugin does not know
  survive a save.
- **The gear's faces.** The outline is built counter-clockwise seen from +Y;
  a test checks with Newell's normals that every wall, cap and the hole face
  outwards, with and without a hole (a fan around a centre point without).
- **Translating plugins' texts.** Plugin names, descriptions, parameter
  names, hints and choices are English keys too; the translation scanner
  now reads the `plugins/` crates.
- **On screen:** a long "missing plugin" sentence widened the Attribute
  Manager's label column and pushed the values out of sight; it became a
  "Missing Plugin" row with the type id, the explanation in its tooltip.
- **On-screen testing:** Create ▸ Plugins ▸ Gear made a shaded gear with its
  hole and twelve teeth, titled "Gear Object", its parameters in centimetres
  and percent; a document naming a plugin Grid4D lacks opened with the
  object's values listed under "Missing Plugin".

**13.2 — Deformer plugins and animated plugin parameters**

*Problems and solutions:*
- **A deformer the scene cannot recognise.** `ObjectKind::is_deformer` lives
  in `grid4d-scene`, which knows nothing of plugins, so evaluation and the
  interface ask `grid4d_eval::is_deformer` (built-in or an installed
  deformer plugin) wherever deformers are treated apart: the box curve,
  bounds, cloned sources, Current State to Object and the handle.
- **One value lookup per point.** A plugin reads its values by name; doing
  that for every point would cost a search per point. `deform` takes the
  whole list of points, and the chain now runs link by link over all the
  points (the same result as point by point through every link).
- **Animating values the scene does not describe.** `ObjectParam::Plugin(i)`
  names a value by its place in the object's list, so the scene reads and
  writes it with no plugin knowledge; labels come from the value's name
  (`ObjectKind::param_label`) and units from the plugin's description where
  the interface shows them. Files keep tracks by name and find the place
  again when loading. `ParamSet` holds 128 bits: values past the first 64
  are not keyed, and its bit is now checked so that no index can overflow.
- **`impl dyn DeformerPlugin`** means `+ 'static`; the registry hands out
  borrowed plugins, so the helpers are on `dyn DeformerPlugin + '_`.
- **Translations:** the Wave's directions were in a constant the
  translation scanner does not read; they are written in the `Choice(&[…])`
  itself, as the scanner expects.
- **On screen:** the Object tab's title said "Plugin Object" for the Wave
  (the name was looked up among generators only); it now says "Wave Object".
- **On-screen testing:** a plane with a Wave under it (Radial, Phase keyed)
  showed the ripples, the wavy box and the handle; the Object tab showed
  key buttons on the numbers (Phase keyed), the F-Curve editor a "Phase"
  track; Create ▸ Plugins listed Gear, a line, Wave. Shift + click and the
  handle drag cannot be posted to the window; tests cover them.

**13.3 — Command plugins**

*Problems and solutions:*
- **New objects have no ids yet.** A command returns `Changes`, not
  `SceneEdit`s alone: an insert's parent can be the root, an existing object
  or a `NewObject` — one the command added earlier, by its order. Grid4D
  applies the list one change at a time (ids appear as it goes), takes all
  of it back if any change is refused, and records the inverses as one step
  (Auto Take included, through `History::record`).
- **Shapes without evaluation.** `grid4d-plugin` cannot depend on
  `grid4d-eval` (evaluation depends on it), so a command's `Context` carries
  a function from the interface that gives an object's shape — a polygon
  object's mesh, a generator's result, a primitive's or a plugin's mesh.
- **One set of fields.** The options dialog and the Object tab draw a
  plugin's parameters the same way: the fields moved into
  `widgets::plugin_value` (with `colour_button`, which both use).
- **Translating messages.** A command's message is shown translated; the
  scanner reads the strings inside `Err(…)` in plugin crates, so messages are
  written there rather than in constants.
- **On-screen testing:** a small cube and a sphere, Select All (the sphere
  active), Plugins ▸ Scatter… showed its options (Count, Seed, Align to
  Surface, Random Rotation 180°, Scale Variation); OK made a "Scatter" Null
  with 20 copies standing on the sphere, selected. With only the sphere
  selected it said "Select the objects to scatter, then the surface last"
  and the document stayed unchanged. Typing into the dialog's fields cannot
  be posted to the window; tests set options directly.

**13.4 — Scripting core**

*Problems and solutions:*
- **All or nothing without recording forward edits.** A script works on a
  clone of the document (meshes are shared handles, so the clone is cheap)
  through `Document::apply`, keeping the inverses. When it finishes, the
  clone *is* the new document and the inverses, reversed, are the undo
  step; on an error the clone is dropped and the user's document was never
  touched. The ids the script made are the clone's, so nothing has to be
  mapped back.
- **Rhai's functions must own what they use.** The registered closures are
  `'static`, so the copy lives in an `Rc<RefCell<State>>` each closure
  holds, and the shapes for plugin commands are a plain function pointer
  (`commands::shape_of`) evaluated on the copy's scene.
- **One way to apply a command's changes.** Scripts run plugin commands too,
  so the all-or-nothing application of `Changes` moved from the interface
  into `grid4d_plugin::Changes::apply` (with `Applied`: inverses, new
  objects, top-level ones).
- **Errors where they happened.** Rhai fills in the call's position for
  errors raised by our functions; `take_position` separates it from the
  message, shown as "Line 3, column 9: …".
- **An endless loop** costs 100 million operations before it is stopped:
  about three seconds in a dev build; the document is unchanged.
- **On-screen testing:** Script ▸ Run Script File… opened the system's file
  dialog (filled in by typing); a 5 × 5 grid script on an empty document
  made the Grid Null with 25 coloured cubes, selected, and said "made 25
  cubes"; one Undo removed all of it and the title lost its unsaved mark.

**13.5 — The Script Manager**

*Problems and solutions:*
- **Panels never touch files.** The window edits the script in memory and
  pushes commands (New, Open, Save, Run); `ui/src/scripts.rs` is the only
  code that reads and writes the library, and the menu lists the names it
  keeps (refreshed when the library is made or saved to), so no frame reads
  the folder.
- **Ctrl+Enter, not a new line.** The editor would take the Enter first, so
  the window consumes Ctrl+Enter before drawing the editor, and only while
  the editor has the keyboard.
- **Where output goes.** With the window open, output and errors of every
  run (also Script ▸ a script) go to its console; a message would hide the
  window. With it closed, a message as in 13.4.
- **A Rhai rule met in testing:** a property cannot be set on a call's
  result (`find("Cube").name = …` is a syntax error); the manual says to
  keep the object in a variable first.
- **Examples are tested:** every built-in example runs on the demo scene
  (the Sphere and the Cube selected) without error, changes something and
  prints one line.
- **A backslash in the Greek table** (the characters a name may not
  contain) has to be escaped in the Rust literal; written by hand.
- **On-screen testing:** the first start made the library with the five
  examples, listed in Script ▸; the Script Manager opened with the hint
  script and line numbers; Open ▸ Grid of Cubes, Run made the grid
  ("made 25 cubes" in the console); Random Colours and Spread Selected
  Objects ran on the selected Grid and wrote their lines below.

**13.6 — SDK documentation and finish**

*Problems and solutions:*
- **Guides that stay true.** Every ```` ```rhai ```` block of `scripting.md`
  is run by a test on the demo scene (the Sphere and the Cube selected), and
  the test checks that the five built-in examples appear in the guide word
  for word — an API change that breaks an example fails the build. Blocks
  meant to show errors are marked `text`.
- **Bugs found by testing in Greek:** on a deformer's Object tab (built-in or
  plugin) the key buttons were missing in Greek: the Fit to Parent hint, much
  longer in Greek, sat in the grid's middle column and widened it until the
  key column fell off the panel. The hint now wraps at about a field and a
  half.
- **The phase's acceptance** is a test for the Gear (edit and undo, keys on
  its Radius, a take's Thickness, save and reload with the keys found by
  name, saved back to the same bytes) beside the earlier tests for the Wave,
  Scatter and scripts; the missing-plugin case was checked on screen in 13.1
  and the file layer never asks for plugins.
- **On-screen testing in Greek:** the Wave's Object tab (Πλάτος κύματος,
  Μήκος κύματος, Φάση, Κατεύθυνση: Ακτινικά, key buttons), Script ▸ with
  Διαχείριση scripts… and Εκτέλεση αρχείου script…, and the Script Manager
  (Νέο, Άνοιγμα, Αποθήκευση, Εκτέλεση, Κονσόλα) all read in Greek.

**Phase 13 complete.** Plugins are Rust crates built into Grid4D behind the
`grid4d-plugin` API: generators, deformers (in the deformer chain, with a
box and a handle) and commands (changes as one undo step), their numbers
animated and overridden in takes, documents with missing plugins kept
intact; the Gear, Wave and Scatter examples. Scripts in Rhai run on a copy
of the document as one undo step, with errors at their line, a limit for
endless loops, a library with examples and the Script Manager. Guides:
`plugins.md`, `scripting.md`.

---

## Phase 14 — Stabilisation (2026-11-01 – )

| Step | What was built | Tests |
|------|----------------|-------|
| — | Phase 14 planned in detail: CI on Node 24 with `cargo deny` and third-party licences; the `.g4d` format reviewed, frozen and specified, property-tested and fuzzed; crash reports and a random-command test; the performance budget benchmarked and measured; `egui_kittest` UI tests and a walkthrough in English and Greek; packages for Windows, macOS and Linux from a tagged release; the 1.0 documentation (`IMPLEMENTATION_PLAN.md`) | 751 |
| 14.1 | CI on Node 24; `cargo deny` (licences, advisories, duplicates, sources) and the third-party licence list checked in CI; Help ▸ About shows the version, commit and date and a Licences page; version 0.13.0; dependencies updated | 751 |
| 14.2 | `.g4d` v3 reviewed and frozen, specified in `docs/FILE_FORMAT.md`; a golden fixture with everything v3 holds; property-tested round trips; damaged and hostile files; a fuzz target with a CI job and a weekly run; saved rotations kept exact and never NaN | 756 |
| 14.3 | Text outlines read with `skrifa` (egui's own font reader) instead of the unmaintained `ttf-parser`, identical to the byte; local crash reports (a panic hook, the log's last lines, pointed to on the next start, Show Report); the random-command test (long `EditorCommand` sequences with undo / redo); start-up without graphics or a data folder told in words; autosave's first failure an alert; failed saves keep the old file; files too large for memory refused | 767 |
| 14.4 | The performance budget measured and met (`docs/performance.md`): `criterion` benches for geometry, evaluation, extraction, files and the path tracer (built in CI); a counting-allocator test of steady frames; the stress scenes (`examples/stress.rs`); View ▸ Frame Time; topology 10× and the BVH build a fifth faster | 770 |
| 14.5 | The interface pass: the whole interface as one `Shell` driven headless by `egui_kittest` (Shift / Ctrl selection, drag to re-parent, rename, a typed value, a gizmo drag, a Bend handle drag, a menu command, each with undo); one shortcut list for Help and the manual, kept equal by a test; accessible names for fields and Object Manager rows; the interface rendered in English and Greek, Dark and Light, and fixed where it read wrong | 778 |
| 14.7 | Documentation and 1.0: a new README (download table, what Grid4D does, fresh pictures of the workspace and a path-traced render, made headless from a showcase scene), `CHANGELOG.md` with 1.0.0 and the road there by version, CONTRIBUTING (where things go, how releases are made), the names-and-wording review (R2), the manual's last stale notes; version 1.0.0 | 778 |
| 14.6 | Packaging and the release workflow: version 1.0.0-rc.1; icons rendered from the SVG masters (PNG 16 – 1024, `.icns`), the macOS `Info.plist`, the Linux `.desktop` and MIME type, the WiX installer source; `release.yml` (three builds; `.zip`, `.msi`, universal `.dmg`, `.tar.gz`, AppImage; SHA-256 sums; a draft release with the `CHANGELOG.md` section; itch.io with butler when its key exists; a dry run by hand); the Windows `.zip` built and started here | 778 |
| — | The itch.io page prepared ([`assets/itch/page.md`](../assets/itch/page.md): its fields, description and pictures); step 14.6 also pushes the packages there with `butler` | — |

**Planning notes:**
- **What "stable" means here.** No new features: the format frozen and
  written down, inputs that cannot crash the program, work that a crash
  cannot lose, the budget measured rather than assumed, licences in order,
  and packages anyone can install.
- **Why the format is reviewed before it is frozen.** Version 3 grew one
  step at a time for eleven phases; once 1.0 ships, its shape is a promise.
  The review may produce a v4 with a migration — cheaper now than a
  compatibility burden later.
- **Why our own release workflow.** The app bundle, the installer's file
  association and the AppImage need hand-made pieces anyway; a plain
  workflow keeps every step visible (D19).
- **Unsigned for 1.0** (R4): signing needs paid certificates and an Apple
  developer account; the README will explain the warnings.

**After 1.0, planned (2026-11-02):** the plan's new section *After 1.0*
compares Grid4D 1.0 with what artists expect from the established suites and
lays out ten phases, v1.1 – v2.0: materials, UVs and textures (Phase 15,
planned in detail, with `.g4d` v4); render quality; modelling 2; fields and
motion graphics 2; sculpting and painting; characters and animation 2;
simulation 2; nodes; GPU rendering; the pipeline. Decisions D24 – D30 and
risks R5 – R8 go with it.

**14.1 — CI and supply chain**

*Problems and solutions:*
- **Licences outside the list:** the font egui embeds is `Ubuntu-font-1.0`
  (with `OFL-1.1`), allowed; Rhai's `smartstring` is MPL-2.0, a file-level
  copyleft that is fine for a crate used unmodified — allowed for that crate
  only.
- **An unmaintained dependency:** `ttf-parser`, which grid4d-text uses for
  Text outlines, was declared unmaintained (RUSTSEC-2026-0192; no
  vulnerability). Ignored with a reason in `deny.toml`; moving to `skrifa`
  is the follow-up. A yanked `clipboard-win` went with `cargo update`.
- **`cargo-about` without a command:** its binary needs the `cli` feature
  (`cargo install cargo-about --features cli`); CI installs a prebuilt one.
  Its template escaped text as HTML (`&quot;`) until the fields were written
  with triple braces, and some crates' licence files have CR line ends — the
  generation pipes through `tr -d '\r'`, locally and in CI alike, so the
  committed file can be compared byte for byte.
- **A deterministic build identity:** the commit's date, not the build's,
  so two builds of one commit are identical; without git both are empty and
  About shows the version alone.
- **The Licences page:** 365 KB of text shown a row at a time
  (`ScrollArea::show_rows`); wrapped lines broke the row height and widened
  the window, so lines are not wrapped and scroll sideways; the row height
  given to `show_rows` excludes the spacing it adds itself.
- **On-screen testing:** Help ▸ Keyboard Shortcuts & About showed "Version
  0.13.0 (f030cc8, 2026-11-01)", the two pages, and the licence list
  scrolling inside the window.

**14.2 — File format freeze**

*Problems and solutions:*
- **Freeze v3 or write v4?** The review went through every DTO: later
  additions are all optional with defaults, references are indices, units
  are consistent (radians; the two degree fields say `_deg`). Nothing had to
  change, so v3 is frozen as it is — no migration to write.
- **The golden file covered little.** `demo_v3.g4d` is the demo scene with
  one mesh; most of what eleven phases added (splines, deformers, Cloners,
  effectors, plugins, tracks, layers, takes, a saved simulation) was only
  tested by round trips that would accept a silent format change. A second
  fixture, `full_v3.g4d`, pins all of it byte for byte.
- **Bugs found by the new tests:** re-saving a loaded file changed
  `simulation.bin` — loading normalised every quaternion, which moves the
  last bit of ones that were already unit length; and a zero quaternion in a
  file became NaNs. Rotations are now kept exactly when they are unit length,
  normalised when they are off, and the identity when they have no length.
- **The property test's own mistake:** the generator could give a plugin
  object two tracks for one value — a document the application cannot make
  (loading keeps one); the generator was fixed, not the loader.
- **Fuzzing needs nightly** and runs best on Linux, so `cargo fuzz` runs in
  CI (two minutes on every push, an hour weekly or as long as asked by hand)
  and a stable test does the same kind of damage locally on every platform.
- **The disk filled up** while building the release tests: `target/` had
  grown to about 95 GB (57 GB of incremental cache, 36 GB of old test
  binaries). The incremental cache and the half-built release folder were
  deleted (rebuilt as needed); `cargo clean` now and then keeps it in check.

**14.3 — Robustness**

*Problems and solutions:*
- **Replacing `ttf-parser`.** `skrifa` 0.44 was already in the build (egui
  reads its fonts with it), so the change adds no crate. Its metrics follow
  the same rule as before (OS/2 typo metrics when the font asks for them,
  else `hhea`) and its pen gets the same moves, lines and curves: the
  outlines of a set of test strings (Latin, Greek, accents, symbols, several
  lines) were dumped with both libraries and compared — identical byte for
  byte. `ttf-parser` remains in `Cargo.lock` only through winit's Wayland
  decorations on Linux, which `cargo deny` does not count as ours, so the
  advisory needs no exception any more.
- **A panic hook that must not fail.** It runs while the program is already
  in trouble: it never waits for a lock (the panicking thread may hold the
  log's), never panics itself, and writes the report before the default
  hook prints the message. It is tested in an integration test of its own,
  since a hook is installed for the whole process.
- **The log's last lines** need the logger to keep them: `env_logger` is
  built rather than installed and wrapped by a logger that keeps 200 lines.
- **A UTC time without a date crate** — the report's name and header use
  the civil-from-days conversion, checked against known dates (a leap day,
  2100).
- **Messages before the language is known.** The data folder is checked
  before the window opens, when the preferences (and the language) are not
  loaded yet; the check returns the problem, and the app turns it into a
  translated alert on its first frame.
- **No GPU.** eframe's wgpu start-up already falls back to a software
  adapter when it is the only one (WARP on Windows); with none at all
  `run_native` returns an error and the window never opens — now a system
  message box says why. Checked by starting with `WGPU_BACKEND` set to a
  backend the machine lacks (see below).
- **Found on screen: the message box closed itself.** Started with
  `WGPU_BACKEND=metal` (a backend Windows lacks), Grid4D logged the message
  but no box appeared: the failed event loop leaves a quit message in the
  main thread's queue, and `MessageBoxW` returns at once when it sees one.
  The box is now shown from a thread of its own, and stays until OK.
- **The fuzz job failed in CI** (the first run after 14.2): cargo-fuzz
  built for `x86_64-unknown-linux-musl`, which has no standard library on
  the runner and does not allow the address sanitizer. The prebuilt
  cargo-fuzz that the install action fetches is a static musl binary, and
  cargo-fuzz defaults to the target it was itself built for. Both fuzz
  workflows now pass `--target x86_64-unknown-linux-gnu`.
- **The random-command test** found no bug in 120 000 commands (300 seeds
  of 400, frame changes and component modes included) — so it was checked
  against a deliberate one: a command that renamed the document without an
  undo step was caught within 32 commands. Its first runs found two
  mistakes of its own: a selected tag may outlive its object by design
  (undo brings both back; it is only read through `selected_tag`), and a
  sequence ending in undos has its end further on, after redoing.
  Coverage was checked by counting the undo labels it produced: almost
  every command that changes the document, including Extrude, Bevel,
  Bridge, Weld, Loop and Line Cut.

**14.4 — Performance budget**

*Problems and solutions:*
- **A counting allocator without `unsafe`.** Counting allocations needs a
  global allocator, which Rust only lets one write with `unsafe` — forbidden
  in the workspace. `allocation-counter` (MIT / Apache-2.0, no dependencies)
  brings its own; as a dev-dependency used by one integration test, it is
  linked into that test binary alone.
- **A test that passed for the wrong reason.** The first scenes for the
  allocation test and the benches set "animated" values with
  `NodeData::set_value_at`, which only writes a key on a parameter that
  already has a track — so nothing was animated, and "evaluating the next
  frame" measured 12 ns. Noticed from that number; the scenes now push
  tracks, and the test checks that the objects really move between frames.
  With real animation it still allocates nothing.
- **Topology was the slowest thing found** (580 ms for a million triangles,
  on entering a component mode): two hash maps over every corner. Rewritten
  with a counting sort by each edge's lower point: 57 ms, and a test
  compares it with the hashing version on every test shape and on random
  non-manifold meshes (same edges, same order, same orientation verdict).
- **Measuring on screen without a mouse.** Neither posted nor real mouse
  clicks reached the window from the test driver this time (keys did), and
  posted Ctrl combinations arrive without Ctrl. The measurements used keys
  only (F8 to play) and a local build — not committed — with the readout on
  from the start and an environment variable choosing a component mode;
  Select All was timed headless instead, in an ignored test that draws
  every panel.
- **The readout's average hid hitches**, so it also shows the worst frame of
  the last 128 (a fixed ring, nothing allocated).
- **Where the time to open a big file goes:** 0.4 – 0.5 s reading and
  replacing the document, the rest (to 1.3 – 1.7 s) the first frame
  triangulating and uploading about 4.5 million triangles.

**14.5 — The interface pass**

*Problems and solutions:*
- **Driving the interface without a window.** The layout the binary drew
  each frame moved into `grid4d_ui::shell::Shell`, so tests run the very
  same interface; `egui_kittest` feeds it clicks, drags, modifier keys and
  typing through egui's own input, and finds widgets by their accessible
  names.
- **Tests without fonts.** egui 0.37 no longer bundles its fonts by
  default — the application gets them through eframe — so every headless
  test so far had laid text out with no font at all (silently, as empty
  boxes). The interface tests turn egui's `default_fonts` on.
- **Found by the accessibility check:** six Coordinates fields and the
  frame-rate menu had no name, and Object Manager rows were not in the
  accessibility tree at all. Fields are now named by their labels, rows by
  their objects (as tree items, with their selection).
- **Found by laying out every text:** the menu-path arrow "▸" and the
  remove button's "✕" are not in the built-in font; Windows drew them from
  a system font, a system without one would not. Replaced by "›" and "×".
- **Found by reading the pictures:** the Coordinate Manager's column titles
  were not translated (written without `tr`, so the completeness test could
  not see them), and the Optimize dialog was too narrow for its Greek.
- **A false alarm:** in the first Light-theme pictures menus were invisible
  and fields black — the test harness re-applies its own (dark) theme after
  setup; the walkthrough now names the theme to the harness too.
- **The two shortcut lists had drifted** (each had rows the other lacked);
  they are one table now, and the manual's table is checked against it.
- **On-screen driving:** posted (and real) mouse clicks from the test driver
  no longer reach the window, which is why the walkthrough is rendered
  headless rather than clicked through on screen.

**14.6 — Packaging and the release workflow**

*Problems and solutions:*
- **Icons at every size without image tools.** Only a 256-pixel PNG and
  the Windows `.ico` existed. A small throw-away program (the `resvg` crate,
  outside the repository) rendered the SVG masters at 16 – 1024 pixels (the
  small master below 48); the `.icns` is written directly (its PNG entries
  behind a short header). The results are committed, so the workflow needs
  no image tools.
- **Nothing here to build an `.msi`, `.dmg` or AppImage** (no WiX, no Mac,
  no Linux). The workflow therefore has a dry run by hand that builds every
  package as an artifact without publishing anything; the Windows `.zip` was
  built and started here (its file properties say Grid4D 1.0.0-rc.1).
- **Apple silicon refuses an unsigned bundle** whose parts disagree, so
  the universal app gets an ad-hoc signature (not a certificate: R4 holds).
- **An MSI version must be numeric**: the installer takes `1.0.0` from
  `1.0.0-rc.1` and allows a same-version upgrade, so 1.0.0 replaces the
  release candidate.
- **macOS document opening:** the bundle declares `.g4d` documents, but the
  "open document" event macOS sends does not reach the app through eframe
  yet; double-clicking starts Grid4D without the file (written in the manual).
- **Pinned tools:** WiX 5.0.2, appimagetool 1.9.1, and action versions
  checked to exist before use.
- **CI ran out of disk linking the interface tests** (Linux: the linker died
  with a bus error, the usual sign of a full disk): since 14.5 the
  `grid4d-ui` test binary links egui, wgpu and `egui_kittest`. The test job
  now builds with line-table debug information only and, on Linux, first
  removes preinstalled tools Grid4D never uses (Android SDK, .NET, GHC,
  CodeQL).
- **The first dry run** built the macOS and Linux packages at once; the
  `.msi` failed: WiX gives a component a generated GUID only when it holds
  one unversioned file (or a versioned key file), and the licence files
  shared one component. Each has its own now. (A "Re-run jobs" of a failed
  run builds the same old commit again; a new run is needed after a fix.)
  The second dry run built every package: Windows in 18 minutes, macOS in 5,
  Linux in 8.

**14.7 — Documentation and 1.0**

*Problems and solutions:*
- **Pictures for the README without a window.** The old screenshot showed
  a toolbar from months ago. A showcase scene (clones moved by a Random
  effector, extruded text, a Subdivision Surface, a bent column, a light
  with soft shadows) is built in code and rendered headless twice — the
  whole workspace with shadows and ambient occlusion on, and the same view
  through the path tracer (`readme_pictures`, beside the walkthrough).
- **The names-and-wording review (R2):** the interface names no other
  product (only About's "not affiliated" note); the documentation mentions
  Cinema 4D only to describe the workflow it follows, always with the
  trademark note; "MoGraph" (a Maxon product name) was left in the
  changelog and a code comment and is gone. The icons are original.
- **The `.msi` tried by hand:** installed, started from the Start menu and
  uninstalled from Settings ▸ Apps on the reference laptop.

---

## Phase 15 — Materials, UVs and textures (2026-11-06 – )

| Step | What was built | Tests |
|------|----------------|-------|
| 15.1 | Five specs: the format version 4, material channels, textures and the Texture Manager, the Material tag's projections and layers, the UV editor; `.g4d` version 4 written (version 3's module moved to `v4.rs`; `v3.rs` upgrades a version 3 `document.json` as JSON), `FILE_FORMAT.md` for version 4, golden `demo_v4.g4d` / `full_v4.g4d`, the version 3 fixtures frozen and checked to read exactly as before, a property test of documents labelled version 3, the fuzz corpus with both versions; the manual and changelog say what 1.1 files mean for 1.0 | 783 |
| 15.2 | UVs everywhere: `grid4d_geom::uv` (conventions, planar and box projections, mirrored-face check); every primitive (size-independent, so the shared unit meshes stay correct); the walls and caps of Extrude, Lathe, Sweep and Loft; the Subdivision Surface's merged cage keeps its parts' UVs (a Box projection for parts without); plugin generators without UVs get a Box projection; Make Editable, Current State and glTF / OBJ export carry them; the layouts written in `tag-material.md`; the v4 golden files regenerated (the frozen v3 ones compared with UV-less meshes) | 792 |
| 15.3 | Images and textures: the `image` crate (six decoders, no C; licences regenerated, `cargo deny` clean); `grid4d_io::decode_texture` under limits with mip-maps; the document's `Textures` table (`SceneEdit::SetTextures`), linked or embedded; `.g4d` v4 `textures` and `textures/<n>.<ext>` (paths inside the document's folder stored relative); `ui::textures::TextureCache` decoding on a worker thread and noticing changed files; the Texture Manager pane (Add, Relink, Relink Folder, Embed, Unembed, Reveal, Delete, Remove Unused, name and colour space); dropped pictures; the status bar's count of missing pictures; Greek; the manual's §19.1 with a picture rendered headless | 804 |
| 15.4a | The material channels: `Material` gains Specular, Normal / Bump, Emission Strength, Opacity and its threshold, Transmission and IOR, Clearcoat and its roughness, Two-Sided, and a `TextureSlot` (tiling, offset, range, strength) per `Channel`; `.g4d` v4 writes them (each left out at its default) and `maps` by texture index, version 3 files drop them; the Attribute Manager's material page in groups with a texture row per channel and Load…; Remove Unused keeps textures materials use; emission strength reaches the viewport and the path tracer; Greek; the manual's §19 rewritten with a picture | 806 |
| 15.4b | The Material tag's projections and layers: `Tag::Material(MaterialTag)` with a `Projection` (UV, Box, Spherical, Cylindrical, Flat, Camera; `grid4d_geom::uv::project`, `fit`), offset, tiling, rotation, a `Placement` or Fit to Object, and a camera; several Material tags per object, the selected tag a `TagRef` with its `nth`; `MaterialLayer`s per evaluated node and clone (own tags, else inherited, else a generator's cage's); `.g4d` v4 writes the new fields (version 3 drops them, also in takes); Shift + drop adds a layer, a drop on a tag icon changes that tag; Bake to UVs; the script `material` property keeps projections; Greek; manual §19.2 with a picture | 814 |
| 15.4c | Preview balls: `ui::previews::MaterialPreviews` renders each material on a ball with the path tracer (96 px, two lights, a dim grey surrounding for reflections, the ball's coverage from a second render so the background stays transparent) on a worker thread, one at a time, again after each change (the old picture shown meanwhile, a painted ball before the first); the Material Manager, the dragged material and the Attribute Manager's material page show them; the manual's §19 with a picture | 816 |
| 15.5a | Textures in the viewport: GPU vertices carry UVs; a Material tag's shape projection makes per-corner coordinates once per GPU mesh (`UvKey`: projection + matrix), its turn / tiling / offset ride per instance (`InstanceRaw` 192 bytes), Camera projects through the view; the interface hands decoded pictures to the renderer when they arrive (`upload_texture`, sRGB / linear / half float, mip chains; a magenta checker for missing ones); one bind group per textured material (group 2: a uniform of channel settings, a trilinear anisotropic sampler, a picture per channel); Base Color, Metallic, Roughness, Specular and Emission pictures and Opacity cut-out in `mesh.wgsl`; untextured objects batch as before; the allocation test includes textured and projected materials; manual §19 with a picture | 819 |
| 15.5b | Normal and bump maps in the viewport: `grid4d_geom::uv::tangents` (along `u`, shared by vertices at one place with one normal and UV, `w` the side of up the picture), tangents in the vertices of meshes whose material bends normals (`DrawKey::tangents`), tangent-space normal pictures (+Y up) and bump pictures by screen-space derivatives in `mesh.wgsl`; layers: Material tags above the lowest covering one drawn as levels over the surface on its depth (`layer_pipeline`, `@invariant` position), their values from their own material; the picture budget (1 GiB, the device's largest side; smaller mips first); the manual's picture with a label layer and studs | 822 |
| 15.6 | Textures in the path tracer: `RenderScene::textured` with a `Texturing` (materials, `Pictures` — the cache's full-size levels shared, `Pixels` now `Arc` — the render's camera and aspect, camera objects); every Material tag a layer read per hit from the top (`channels.rs` reads channels like the shader); coordinates per triangle corner (shape projections, UVs, the tag's transform) or through a camera; bilinear repeating pictures (8-bit sRGB / linear, half float); normal pictures in the tangent frame, bump by the height's slope; cut-outs for rays and shadows; glass (exact Fresnel, refraction about a microfacet normal, total internal reflection, tinted lighter shadows), a clear coat, Specular; renders and the Render View get the pictures, preview balls too (made again when a picture arrives); the render example decodes a document's textures; a second reference picture; the manual's §20 with a render | 838 |
| 15.7a | The UV algorithms in `grid4d_geom::uv` (now a folder): `layout` (UV vertices and islands by a union-find over corners), `sharp_edges`; `unwrap` (parts across uncut edges, non-discs split by facing, LSCM per part solved by CGLS from a planar guess, scaled to surface area, packed); `relax` (edge springs at the island's scale, steps halved rather than flipping, borders pinned); `pack` (rows, quarter turns, margin after scaling, all in 0 – 1); `flip`; `face_stretch`, `stretch_measure`; the spec corrected after reading the reference (one shared selection, seams of their own, H / S framing) and the step split in three; an unwrap bench | 849 |
| 15.7b | Seams: `ComponentState::seams` (edges by corner), carried through rebuilding operations like the edge selection, written by `.g4d` v4 on polygon kinds (`seams`; dropped from version 3 files; `FILE_FORMAT.md`, the golden `full_v4.g4d` and the property test updated); `EditorCommand::UvCommand(UvOp)` in `ui/src/uv_tools.rs` (Unwrap with seams / selected edges / sharp edges, Relax, Pack, Project, Flip U / V, Mark / Clear Seams; selected visible polygons or all; one undo step); `UvSettings` in the editor; Mesh ▸ UV; the random-command test; Greek; the manual's §19.3 | 854 |
| 15.7c | The UV Editor pane (`panels/uv_editor.rs`, `Pane::UvEditor` in every layout, beside the viewport in Modeling): the material's Base Color picture at its tiling and offset, dimmed; the unit grid; stretch colours; edges, seams, selection; read-only UVs of primitives; wheel zoom, middle / Alt pan, H / S framing (`EditorState::uv_frame`, the shortcut table); click / frame / double-click (island) selection shared with the viewport; a 2D Move / Scale / Rotate handle moving the selection's UV vertices live (`MeshHandle::with_uvs`), one undo step, Esc restores; the UV and Options menus (the UV menu shared with Mesh ▸ UV through `widgets::uv_menu`); unwrapped parts turned upright before packing; an interface test; Greek; the manual's §19.4 with a picture | 857 |
| 15.8a | glTF materials and pictures: images as textures (embedded from buffer views and `data:` URIs, linked when relative; one per colour space), every core channel, alpha Mask / Blend as a cut-out from the base colour's alpha, `KHR_texture_transform` offset / scale, `KHR_materials_transmission` / `_ior` / `_emissive_strength` / `_specular`, clear coat from the raw extension, `doubleSided`; export writes them back with the pictures inside the buffer (PNG / JPEG) and lists the extensions; `PictureChannel` on texture slots (`.g4d` v4 `channel`; viewport, path tracer, Attribute Manager); `Objects::textures` and Merge bringing pictures; tests with a hand-written sample | 861 |
| 15.8b | OBJ `.mtl` materials and pictures: `Kd` / `Ke` / `Ni`, the PBR extension's `Pr` / `Pm` / `Pc` / `Pcr` (roughness from `Ns` without `Pr`), pictures `map_Kd` / `map_Ke` / `map_d` / `bump` / `norm` / `map_Pr` / `map_Pm` with `-s`, `-o` (V turned round), `-bm`, `-imfchan` (`MapLine`), linked next to the OBJ; export writes the same and puts embedded pictures next to the OBJ; tests | 864 |
| 15.9a | The manual's §19 as "Materials and textures" with an overview and a walk-through from a model to a render (§19.5); the review walkthrough (EN / EL × Dark / Light) with the UV Editor, a material page with a texture, a Material tag and the UV Editor's menus (one Greek label shortened); Phase 15's acceptance as an integration test (glTF in, Box photo, seam unwrap and pack, glass and brushed metal, a render with pictures, v4 save and reopen, glTF out and back, a 1.0 file); textured stress scenes and a GPU timing of the viewport, plain and textured (`docs/performance.md`) | 865 |
| 15.9b | Release 1.1.0 prepared: the workspace version 1.1.0 (the lockfile's own crates; the licence list unchanged, `cargo deny` clean), the changelog's `[1.1.0]` section, `.g4d` version 4 frozen (`FILE_FORMAT.md`, `v4.rs`, the golden test's notes, the v4 spec), the README's and the itch.io page's features, the release spec's version list, the plan's next action | 865 |

**15.1 — Specs and the format version 4**

*Problems and solutions:*
- **A new version without a second copy of the format.** Version 3's
  module was the whole reader and writer (4,000 lines besides its tests).
  A frozen copy beside a new one would have doubled it and let the two
  drift apart. Version 4 only adds to version 3, so the module became
  `v4.rs`, and version 3 is now an upgrade of the parsed JSON before
  version 4's types read it: it removes every field version 4 adds
  (Grid4D 1.0 ignored unknown fields) and will convert any value whose form
  changes. What a version 3 file means is pinned by its fixtures: the
  frozen `full_v3.g4d`, loaded and saved, must give exactly what the same
  document gives when written now.
- **Errors without a position.** Read from JSON already parsed, serde knows
  no line or column; such errors (only in upgraded files) show the message
  alone.
- **The plan's "Texture tag".** Grid4D already has a Material tag that
  links a material; a second tag doing the same with a projection would
  raise the question of which wins. The spec grows the Material tag instead
  (projections, several per object layered in order), as the reference's
  own tag does.
- **Version 4 holds no new data yet.** The plan puts the format first; the
  data arrives with the steps that make it (textures 15.3, channels and
  projections 15.4, seams 15.7), each adding to version 4 while it is open
  and listing the addition in `v3.rs` and `FILE_FORMAT.md`. Version 4 is
  frozen when 1.1 ships.

**15.2 — UVs from every primitive and generator**

*Problems and solutions:*
- **One rule for "the right way round".** UVs can be valid numbers and still
  show the picture mirrored. The convention is written once in
  `grid4d_geom::uv` (`u` right, `v` down the picture, as glTF and image files
  store rows) with `winding` and `flipped_faces`, and every test of every
  kind asserts no face is mirrored — which caught nothing in the primitives
  but decided each generator's `v` direction (and its flip with Reverse
  Normals) before the code was written.
- **Primitives are drawn from shared unit meshes, scaled per instance.** So
  their UVs must not depend on size: round bodies use fractions around and
  arc length along the profile; the cube takes its UVs from its lattice, so
  a cube flattened to zero height still gets a whole picture per side.
- **Seams.** Points are shared where a body closes (sphere, torus, a closed
  spline's wall, a full Lathe); UVs are per corner, so the closing step
  gets `u = 1` while its point is the first one again.
- **A merged cage lost its UVs.** The Subdivision Surface merges its cage's
  parts into one mesh, and the merge kept only points and faces. It now
  keeps UVs; a part without (an imported mesh) gets a Box projection of its
  own, so the result always has them. A part under a mirroring transform
  shows its picture mirrored, as a mirror would — the test counts exactly
  those faces.
- **The frozen version 3 files have meshes without UVs.** The demo's cube
  now has UVs, so the v4 golden files were regenerated (v4 is still open)
  and the v3 comparisons build their reference documents with UV-less
  meshes, as Grid4D 1.0 made them.

**15.3 — Images, the document's textures and the Texture Manager**

*Problems and solutions:*
- **Relative paths without rewriting the document.** A Save As to another
  folder would otherwise have to change every linked path (a document change
  outside undo). Instead the document always holds the path as chosen, and
  only the file stores paths inside its folder relative: `grid4d_io::save`
  writes them against the folder it saves into, `load` reads them against
  the folder it opens from. Autosave copies (no folder) keep paths whole.
- **One more image library?** `image` 0.25 was already in the build through
  eframe (PNG and TIFF for the clipboard); turning on JPEG, WebP, HDR and
  OpenEXR added one crate (`image-webp`) to the lock file and a few licences
  (`exr` and its helpers, used only in tests before). `cargo deny` is clean.
- **Hostile pictures.** The decoder runs under limits (16 384 pixels a side,
  1 GiB); a PNG claiming 100 000 × 100 000 pixels is refused before
  anything is allocated (a test).
- **Wide pictures in memory.** 16-bit, HDR and OpenEXR pictures are kept as
  half floats (half the memory of `f32`), the rest as 8-bit RGBA; mip-maps
  average sRGB colour in linear light (black and white make 188, not 128).
- **A reload that looked finished.** Reading a changed file again kept the
  old picture on screen (no flicker), so "is anything loading" could not be
  read from the shown state; each entry now compares the ticket of the load
  it shows with the latest one asked for.
- **Undo labels the translation test could not see.** Texture changes go
  through small helpers (`edit_textures`, `push_change`); the completeness
  test now reads their label argument like `commit`'s.
- **Bug found by the new picture test:** with nothing selected the Attribute
  Manager's Project page had ten fields without accessible names (Name, FPS,
  the time range, Loop Playback, the simulation's settings); `egui_kittest`
  refused the frame. They are named now, and so is every row drawn with
  `check_row` and `bounded_count_row` elsewhere.
- **The manual's picture without a window**: an ignored test builds a
  document with drawn pictures (planks, a checker, a sky; one missing),
  saves it, opens it in the headless interface (so paths show relative to
  its folder, not the temp folder's full path), waits for the loads and
  renders the Animate layout with the Textures tab in front.

**15.4a — The material channels**

*Problems and solutions:*
- **A large step split in three.** 15.4 (channels, the Material tag's
  projections and layers, preview balls) touches the scene, the file, the
  evaluation and three panels; it is built and committed as 15.4a, b and c.
- **New channels without touching every reader.** The four 1.0 fields stay
  (`color`, `roughness`, `metallic`, `emission`) as the values of their
  channels, so the viewport, the path tracer, glTF and OBJ keep reading them
  unchanged; the new values and the texture slots are added beside them, and
  the slots live in an array indexed by `Channel` (exhaustive matches show
  every place a channel is named).
- **Textures before materials when reading.** Materials refer to textures by
  index, so a file's textures are now read into their own table first and
  the table handed to the document whole (ids kept).
- **Version 3 stays version 3.** Each material's added fields are listed in
  `v3.rs` and dropped from a version 3 file, as the document's are.
- **Load… is two changes** (a texture added, a material's slot set); they are
  committed together, one undo step, and a picture already in the table is
  reused rather than added twice.

**15.4b — The Material tag's projections and layers**

*Problems and solutions:*
- **"One tag of each kind" was everywhere.** The selected tag was named by
  its kind alone; with several Material tags it is now a `TagRef` with the
  kind and which one of that kind (`nth`), and Delete Tag removes that one.
  Adding a Material tag always adds (on top); other kinds still select the
  one already there.
- **Coordinates depend on the mesh that is drawn.** A primitive is drawn as
  a unit mesh scaled per instance, so evaluation cannot keep per-corner
  coordinates without building every mesh at size. It keeps, per node and
  clone, a run of `MaterialLayer`s (material, projection, the tag's 2D
  transform, placement) in one reused list — no allocation in steady state —
  and `MaterialLayer::corners` makes the coordinates for whoever draws.
- **Fitting per object.** A tag without a placement is fitted to the bounds
  of each object it reaches, so children can share their parent's layers
  (the placement stays `None` in the layer and the reader fits it).
- **Seams.** Spherical and Cylindrical faces across the seam got `u` from
  both ends of the picture; a face whose `u`s spread more than half a turn
  has its small ones moved past 1, and corners on the axis take their
  face's mean `u`. Tests check that no face of a sphere or cylinder is
  mirrored or torn.
- **Replace or add on drop.** The spec's draft added a tag on every drop;
  keeping 1.0's behaviour (the last tag gets the material, keeping its
  projection) and adding with Shift avoids piling up tags by accident.
- **Version 3 files.** The tag fields version 4 adds are dropped from every
  `tags` list of a version 3 file, objects' and takes' alike (a recursive
  walk over the JSON, so no path is missed).
- **A pattern rewritten by a search-and-replace** (`let [Tag::Material { material:
  Some(m) }]`) became an invalid call in a pattern; written back as a struct
  pattern with `..`.

**15.4c — Preview balls**

*Problems and solutions:*
- **Metals looked black.** The path tracer has no surroundings yet, so a
  metal ball only showed the lights' highlights. The preview scene puts the
  ball inside a large, dimly glowing grey sphere; to keep the thumbnails
  round on the panel's own background, a second render without it gives
  the ball's coverage, which becomes the picture's alpha.
- **Edits during a drag.** Rendering every intermediate value would queue
  dozens of pictures; only one is ever in flight, and when it comes back the
  first material whose picture shows another state is rendered next — a
  drag ends with a picture of its last value.
- **GPU pictures outside the panels.** The previews keep their own egui
  texture handles (uploaded on first draw after each new picture), so the
  Material Manager and the Attribute Manager share one upload.
- **Manual pictures waited for nothing.** The walkthrough now runs frames
  until every preview is current before it saves the material pictures.

**15.5a — Textures in the viewport**

*Problems and solutions:*
- **Another large step split in two.** 15.5 (pictures on the GPU, every
  channel, normal maps, layers, a memory budget) is built as 15.5a (the
  pipeline and the value channels) and 15.5b (tangents, normal and bump,
  layers, the budget).
- **Projections need the drawn mesh at its size.** Primitives are drawn as
  unit meshes scaled per instance, so a shape projection's matrix is the
  placement (or fitted box) times the instance's scale; the projection and
  that matrix (as bits) key the GPU mesh, so moving and turning an object
  reuse its coordinates. Such meshes are dropped as soon as no frame draws
  them, like edited polygon meshes.
- **The renderer may not see the interface's picture cache.** It takes
  pictures through `upload_texture` (levels as bytes and a texel format) and
  `missing_texture`; the interface's glue compares versions each frame and
  copies nothing while all are current.
- **No queue when the renderer is made.** The white picture bound for empty
  channels is created then and written on the first frame.
- **Untextured scenes unchanged.** Only materials with a picture (or a
  cut-out) get a bind group and their own batches; everything else batches
  and draws as in 1.0, with a default group whose channels have strength 0.
- **Sampling in uniform control flow.** Every channel's picture is read at
  the start of the fragment shader (a white one where there is none), before
  the cut-out's `discard`.
- **Sixteen vertex attributes.** Three per vertex and twelve per instance:
  one left for 15.5b's tangents.

**15.5b — Normal and bump maps, layers, the texture budget**

*Problems and solutions:*
- **Tangents cost time on big meshes.** Grouping vertices by place, normal
  and UV needs a hash map; a component drag on a million-triangle mesh
  rebuilds its GPU mesh every frame. Only meshes drawn with a material that
  has a Normal or Bump picture get tangents (part of the GPU mesh's key).
- **Which way is up in a normal picture.** Our `v` runs down the picture
  (glTF's way) and glTF's normal pictures point +Y up the picture, so the
  bitangent is "towards smaller `v`"; a test checks the sign on a plain and a
  mirrored quad, and the studs in the manual's picture are lit from above.
  Mirrored objects flip it again in the shader (negative determinant).
- **Drawing a layer on exactly the surface's depth.** The layer is the same
  mesh drawn again; the clip position is `@invariant`, the layer pipeline
  tests less-or-equal and writes no depth, so it lands where the surface is
  and nowhere else; lowest levels are drawn first.
- **Layers nobody sees.** Tags below the last one that covers the whole
  surface (no Opacity picture, opacity at its threshold or above) are not
  drawn: the usual one-tag object draws once, as before.
- **Bump without tangents.** Height pictures use the pixel's derivatives of
  height and position (Mikkelsen's method), computed before the cut-out's
  `discard` so they stay in uniform control flow.
- **A Flat projection repeats.** In the manual's first try the label's Flat
  projection tiled across the cube's other sides (the sampler repeats, as
  the tiling setting says); the picture uses the cube's UVs instead. A
  "decal" switch that limits a projection to its shape is noted as later.
- clippy asked for `as_chunks::<3>()` and for the batch's material to pass
  by reference (392 bytes).

**15.6 — Textures, glass and layers in the path tracer**

*Problems and solutions:*
- **Pictures without copies or a file crate.** The path tracer must not
  depend on `grid4d-io`, and copying every picture per render would double
  its memory. `grid4d_io::Pixels` now holds `Arc`s; the texture cache makes
  a `grid4d_raytrace::Picture` (its own `Texels`: sRGB 8-bit, linear 8-bit,
  half float) from the full-size level on its worker thread, sharing the
  pixels, and works out once whether it is grey.
- **No mip-maps needed.** A render already averages many samples per pixel,
  so pictures are read bilinearly from the full-size level only.
- **The old pictures must not change.** The material model gained glass, a
  coat and Specular; for surfaces with neither the random numbers are drawn
  in the same order and the numbers are the same (8 % × 0.5 = 4 %), so the
  demo's reference picture still matches as it was.
- **Where glass leads.** Normals are turned towards the viewer for two-sided
  shading, so whether a refracted path enters or leaves an object is told by
  the triangle's own front (counter-clockwise) side before turning; a
  refracted path starts just past the surface.
- **Shadows through glass were black.** Shadow rays now ask how much light
  passes (`transmittance`): nothing through opaque surfaces, everything
  through cut-outs, Base Color × transmission through each glass surface.
  Caustics are left out (noted in the manual).
- **The sun in the glass.** The first glass test looked straight down with
  the sun straight above: the sun's mirror image in the glass filled the
  pixel. The test tilts the sun by 15°.
- **A flat bump.** Central differences one whole texel either way read the
  same value on a two-texel test picture (it repeats); half a texel either
  way measures the slope of the cell being read, which also suits real
  pictures.
- **Previews behind their pictures.** A preview made while a picture was
  still loading kept the plain colour; the cache's version per slot is part
  of what a preview shows, so the ball is made again when the picture comes.
- clippy asked to allow `unwrap` in the reference test's helper (now shared
  by two tests).

**15.7a — The UV algorithms**

*Problems and solutions:*
- **What a UV point is.** The reference keeps UV points apart per island
  and a separate UV selection; Grid4D keeps one selection shared with the
  viewport (decided in the spec), and finds UV vertices and islands from the
  UVs themselves: corners of one point joined across an edge whose two
  sides agree in UV.
- **Parts that cannot lie flat.** A sphere with no seams, or a tube with no
  cut, is not a disc; LSCM would fold it. Parts whose Euler characteristic
  is not 1 are split by the axis their faces face (as a Box projection
  would), which always leaves open pieces.
- **Which way round.** The Cauchy-Riemann rows are written in each
  triangle's own frame (counter-clockwise from its front) with `v` up, so
  the result is unmirrored once `v` is turned to run down; a part that still
  comes out mirrored as a whole is turned over.
- **A solver that would not stop.** On a flat grid the planar first guess
  is already the answer, and a stopping rule relative to the first residual
  made CGLS chase rounding for 49 s (65 536 quads). Measured against the
  problem's own size (the gradient from nothing) it stops in 0.4 s; at
  10⁻⁶ the result is the same to the eye and the test tolerances.
- **Large curved parts are slow.** CGLS with column scaling needs about
  1 500 rounds for 16 384 quads over hills (1.8 s); larger single parts take
  tens of seconds. Seams keep parts small in practice; a stronger
  preconditioner (or running Unwrap off the interface thread) is noted for
  later.
- **The margin is in the final size.** Packing scales everything at the
  end, so the gap before scaling is found in a few rounds (gap = margin ×
  layout size).
- clippy asked for iterators over index loops and a derived `Default`.

**15.7b — Seams in the document and the UV commands**

*Problems and solutions:*
- **Where seams live.** As a third set beside the selection and the hidden
  flags, edges by corner like the edge selection, so rebuilding operations
  carry them with the same code (`Rebuilt::carry`) and the file stores them
  with the same ranges.
- **A version 3 file must mean what it meant.** `seams` is new in version 4
  and sits inside an object's kind, so the upgrade walks the document (and
  takes' overrides) and removes it from every kind whose type is `polygon`.
- **Which polygons a tool works on.** The selected polygons that are not
  hidden; with none, every visible polygon; with everything hidden,
  nothing (no undo step).
- **Selected edges as cuts.** An old edge selection would cut unexpectedly
  in Polygons mode, so Unwrap counts the selected edges only in Edges mode.
- **The Greek table has entries on several lines.** A helper that inserted
  new pairs looked only at one-line entries and put two of them out of
  order; it now reads both forms.
- The test of seams through an Extrude first undid too few steps: selecting
  polygons is a step of its own.

**15.7c — The UV Editor pane**

*Problems and solutions:*
- **Panels never call panels.** The UV menu is needed in Mesh ▸ UV and in
  the pane: it moved to `widgets::uv_menu`. Placed after the widgets' test
  module at first, its texts went unseen by the translation test (which
  stops reading at the tests); it now sits above them.
- **Moving a polygon must not tear its island.** A drag moves the UV
  vertices of the selection (every corner joined to a selected one in UV),
  so the neighbouring polygons stretch with it.
- **A new mesh every frame of a drag.** `MeshHandle::with_uvs` keeps the
  topology (UVs cannot change it), as `with_points` does for the gizmo.
- **Parts lay crooked.** LSCM pins the two farthest points along U, so
  square-ish parts came out turned 45° and packed loosely. Each part is
  now turned (whole degrees) to its smallest box first.
- **The picture drowned the lines.** It is drawn dimmed under the UVs.
- **A triple click.** The interface test's double-click came too soon after
  a single click and counted as a triple; the test waits between them.

**15.8a — glTF materials and pictures**

*Problems and solutions:*
- **glTF packs two numbers in one picture.** Roughness lives in a picture's
  green and metallic in its blue, while Grid4D's number channels read red.
  Rather than splitting pictures on import (which would mean re-encoding
  them), a texture slot now says which picture channel it reads; cut-outs
  read the base colour picture's alpha the same way.
- **Factors times pictures.** glTF multiplies a factor by its picture;
  Grid4D maps a picture onto a range: a factor becomes the range's top
  (0 … factor). Colour pictures replace a colour value, so a base colour or
  emissive factor other than white is approximated.
- **One picture, two colour spaces.** A colour space belongs to the texture,
  so an image used for colour and for data becomes two textures.
- **Where exported pictures go.** Pictures are put in the binary buffer as
  views with a MIME type — valid in `.glb` and `.gltf` alike — so a `.gltf`
  export still writes one `.bin` and nothing else. Only PNG and JPEG (by
  their first bytes) can go; other pictures are left out and the material
  keeps its values.
- **Clear coat has no feature in the glTF crate.** It is read from the raw
  extension JSON (the `extensions` feature); the other extensions come from
  the crate's features, which add no dependencies.
- **Merging a document lost its pictures.** `Objects` had no texture table,
  so merged materials pointed at nothing; now the textures join the
  document's in the same undo step and the slots are remapped.

**15.8b — OBJ `.mtl` pictures**

*Problems and solutions:*
- **`tobj` knows only part of the `.mtl`.** It reads `map_Kd`, `map_d` and
  `bump` (which it files as a "normal" texture, though OBJ bumps are height
  pictures) and keeps the rest (`norm`, `map_Ke`, `Pr`, `Pm`, `map_Pr`, …)
  as unknown parameters, whole lines included: a small parser (`MapLine`)
  reads the options and takes the rest of the line as the file, so names
  with spaces work.
- **V runs the other way.** OBJ's texture origin is the bottom left, so a
  picture's `-o` offset in V becomes 1 − scale − offset in Grid4D (and back
  on export); a test checks the round trip.
- **Embedded pictures have no place in an OBJ.** They are written next to it
  under their file names (made unique), and the `.mtl` names them there.
- **Roughness from older files.** Without `Pr`, Phong's shininess `Ns` gives
  a roughness of √(2 / (Ns + 2)).
- clippy asked for a name for the type of the pictures to write.

**15.9a — The chapter, the review, the acceptance test, the budget**

*Problems and solutions:*
- **No screen to read Frame Time from.** The 1.0 budget was read from the
  running app; this session has no access to the screen, so the viewport's
  work is timed without a window, waiting for the GPU each frame (an upper
  bound), plain and textured side by side.
- **A software GPU.** The first timing ran at a second and a half a frame:
  `egui_kittest`'s own setup prefers a CPU rasteriser (its pictures must be
  the same everywhere). The measurement chooses the discrete GPU itself.
- **The whole interface is not a fair stopwatch.** Drawing every panel in the
  test harness also builds the accessibility tree of 10 000 Object Manager
  rows each frame; the timing covers the viewport's own parts instead.
- **A cut Greek label.** The review pictures showed "Υφή βασικού χρώματος"
  clipped by its column; it is now "Υφή χρώματος βάσης".
- **The acceptance in one test.** Phase 15's acceptance runs through the
  editor's commands (Merge, Make Editable, selections, Mark Seams, Unwrap,
  Pack) plus a render and file round trips; it passed at the first run.

**15.9b — Release 1.1.0**

*Problems and solutions:*
- **Freezing version 4.** As with version 3 at 1.0: the format text, the
  module and the golden test now say version 4 never changes; new data
  means a version 5 with a migration and fixtures of its own, and the v4
  fixtures stay as they are.
- **The tag waits.** Tagging `v1.1.0` starts the release workflow and the
  itch.io uploads, so it is left for the user's go-ahead.

---

## Phase 17 — Modelling 2 (2026-11-09 – 2026-11-26)

| Step | What was built | Tests |
|------|----------------|-------|
| — | Phase 17 planned in detail (`docs/IMPLEMENTATION_PLAN.md`): live Boolean, Symmetry, Instance, Join, Spline Boolean and Reduce generators; soft selection, Slide, Plane Cut, the Polygon Pen, Extrude along Spline, Mirror, Array, bevel profiles; edge creases, hard edges and weighted normals; Wrap, Follow Spline, Displace, Project to Surface, Smooth and Explode deformers; `.g4d` v6; decisions D38 – D45, risk R9; a boolean spike (17.2) before any interface | 961 |
| 17.1 | Nine specs (the format version 6, the Boolean, Symmetry / Instance / Join, the Spline Boolean, Reduce, soft selection, the modelling tools 2, creases and normals, the deformers 2); the names reviewed (R8: plain words kept, the reference's own names replaced — Join, Spline Boolean, Reduce, Crease, Hard Edges, Follow Spline, Displace, Project to Surface, Explode, Point Offsets); `.g4d` version 6 written (version 5's module moved to `v6.rs`; `v5.rs` and `v4.rs` now only list what the next version adds, applied by the shared `upgrade.rs`; versions 3 – 5 upgraded one at a time); `FILE_FORMAT.md` for version 6, golden `demo_v6.g4d` / `full_v6.g4d`, the version 5 fixtures frozen and checked to read exactly as before, the property tests relabel documents as version 5 too; the modelling budget measured (`grid4d-eval` example `modeling_budget`, `docs/performance.md`) and targets set for the Boolean, Symmetry and Reduce | 966 |
| 17.2 | The boolean spike: `grid4d-geom::exact` (intervals rounded outwards as a filter, Shewchuk's expansions for exact signs) and `grid4d-geom::boolean` — one pipeline (box-touching triangle pairs, triangles cut by the other input's planes into convex pieces bounded by planes, equal points joined exactly, points on edges stitched in exact order, groups classified by the generalised winding number, pieces in the other's surface by the mode's rule, face origins) with two ways to hold the points a cut makes: implicit (three planes, plane-based) or rounded; a corpus of 14 hard cases, an open cutter, property tests (20 000 random pairs checked closed and by volume identities; garbage meshes never panic), a `boolean` cargo-fuzz target in CI and the weekly Fuzz workflow; both timed (`modeling_budget`). **D39: the plane-based method** — the only one passing everything (rounding: 4 of 14 cases and 185 of 1 000 random pairs wrong) and faster on large inputs; its speed (29 – 38 ms for the product shell, target 8) is 17.3's work | 979 |
| 17.3 | The Boolean generator. Geometry: only triangles near the other input are cut (faces with no cut pass through whole, getting the cut's points on their edges by lookup), equal support planes shared, one edge plane and partner plane per input edge (an edge's crossings are then one point from both sides), known incidences, equality tested by sides, a small hasher; kept pieces merged back into polygons per face, UVs interpolated (turned faces' pictures mirrored back), cut edges listed, a weld that splits pinched faces so closed stays closed; the spike's rounded method removed; the shell 38 → 11 ms, 50k spheres 0.67 → 0.18 s, a million triangles 11 → 4 s. The object: `ObjectKind::Boolean` (Mode, Merge Faces, Select Cut Edges, Weld), its operands each a subtree, another generator as an input (nested Booleans), both hidden, a note when an input is missing; the drag fallback (R9: a rebuild over 33 ms keeps the last result while a pointer is held, the status bar says so); Make Editable selects the cut edges; `.g4d` v6 `boolean` (refused in v5), golden fixtures, property tests; renders see it; icon, page, tooltip, Greek; the manual's §12.5 with a picture | 990 |
| 17.4 | Symmetry, Instance and Join. `grid4d_geom::symmetry` (`Symmetry`, `MirrorPlane`, `mirror`: the half and its image wound the other way, welded and held at the plane, faces in the plane not doubled, the mirror's U turned round, the half's point numbers kept; 5.1 ms for a 100 000-point half); `ObjectKind::{Symmetry, Join}` take all their children (`gather_solids`, hidden as cages), the Join merged and welded; a Subdivision Surface's cage may now be a Join, Symmetry or Boolean; `ObjectKind::Instance { reference }` shows its reference's subtree as clones owned by the Instance (its Cloners' clones and nested Instances too, chains up to 16, cycles show nothing, its own material over them; 0.17 ms to evaluate a thousand), created linked to the selection; Make Editable, Current State and export bake all three; `.g4d` v6 `symmetry`, `instance` (by index), `join`, refused in v5; icons, pages, tooltips, Greek; the manual's §12.6 with a picture | 999 |
| 17.5 | The Spline Boolean and Reduce. `grid4d_geom::spline_boolean` (closed outlines flattened onto a plane, edges cut where they cross or touch by exact orientation tests, merged within 0.001 cm, each classified by a ray and chained into outlines and holes; Union, Subtract, Intersect, Exclusive; 71 ms for a hundred circles; a fuzz target in CI); the first generator whose result is a curve, drawn and picked as one, its splines hidden, read by Extrude, Lathe, Sweep, Loft and another Spline Boolean (D45); `grid4d_geom::reduce` (`CollapseOrder`: triangles and UV wedges, quadric costs, borders and seams held by constraint planes, half-edge collapses so the points and UVs are the input's own, no flips, pinches or doubled faces; `replay` merges numbers only: 3.8 s for the order of a million triangles, 24 ms for a replay to 10 %); `ObjectKind::Reduce` with Keep (animatable), borders, seams, children together or apart, the order kept while only Keep changes; Make Editable (a Linear spline; a mesh), Current State and export; `.g4d` v6 `spline_boolean`, `reduce`, track `keep`, refused in v5; icons, pages, tooltips, Greek; the manual's §12.7 and §13.9 with pictures | 1017 |
| 17.6 | Soft selection and Slide. `grid4d_geom::soft` (four falloffs, distance through space by a grid of cells or along the edges by Dijkstra, hidden points weigh nothing); `TransformSettings::soft` on the Move, Scale and Rotate tool pages; the gizmo's point edits and Tweak move, turn and scale each point by its weight (world-space distances); the ramp on the points (a weight in the overlay's point flags, mixed in the shader; the viewport recomputes the weights only when something changed; the allocation-free frame test runs with it on). `grid4d_geom::ops::slide` (rails of points and loops, the loop's two sides from its faces, Clamp, Keep Curvature, Duplicate through Loop/Path Cut); `Tool::Slide` in the Mesh menu, a drag or Apply, one undo step; Greek; the manual's §11.4 with a picture and §11.8 | 1029 |
| 17.7 | Modelling tools 2. Plane Cut (`ops::plane_cut`: Line Cut's cutting code shared, several parallel cuts composed, Split doubling the points on the planes, Selected Only), object or world axis planes moved by a drag; the Polygon Pen (`viewport/polygon_pen.rs`: corners on points, edges, the surface or the view's plane, closed on the first, Backspace, Esc; `ops::pen_polygon` wound with its neighbours; Ctrl + drag pulls a quad out of a border edge); Extrude along Spline (`ops::extrude_along`: the path resampled, parallel transport, twist, end scale; indices kept); Mirror and Array (`ops::{mirror, array}`, images' UVs turned, welds); Bevel's Custom profile (presets Chamfer, Step, Cove; points edited in the Tool page) and Patch mitres; `modeling::Context` (world matrix, path); a randomized test of carried points; Greek; the manual's §11.9 – §11.11 with a picture | 1039 |
| 17.8 | Edge creases, hard edges, weighted normals. `ComponentState::{creases, hard}` (by corner; carried across rebuilding operations); semi-sharp Catmull-Clark (`subdivision::subdivide_creased`: sharpness 6 × the share, crease rules for edge and point, the halves carrying one level less, 100 % sharp throughout), the Subdivision Surface reading its cage's creases (`Source::Mesh` with `EdgeMarks`); hard edges drawn and exported as a mesh split along them (`split_hard_edges`, eval's shown mesh, `file::exportable`); `Smoothing::Weighted` (the strongest faces by area × angle), the Phong tag's Weighted Normals, the shading key's flag, glTF / OBJ export; the Crease tool, Mesh ▸ Normals (Make Hard, Make Soft, Hard from Angle, Clear Hard Edges), the edges' colours; the Boolean's Hard Cut Edges, the Reduce's Keep Hard Edges; `.g4d` v6 `creases`, `hard`, `weighted` (dropped from a v5 file), `hard_cut_edges`, `keep_hard`; Greek; the manual's §12.3 with a picture and §18.1 | 1046 |
| 17.9 | Deformers 2. `grid4d_geom::deformers`: Wrap (cylinder or sphere), Follow Spline (parallel-transport frames, Keep Length / Fit to Spline, Path Offset), Displace (fractal value noise or a grey picture, UV or flat, along normals or an axis), Project to Surface (nearest point via the new `Bvh::nearest`, along −Z, along normals), Smooth (Taubin, borders kept), Explode (polygons split and flown out, spun, scaled); the deformer stack hands whole meshes; links resolved while walking (a path in the deformer's space, a target mesh, a picture); `EvaluatedScene::set_pictures` with grey pictures the editor makes from its decoded textures (renders make theirs); keyed values incl. the new Path Offset; attribute pages, icons, tooltips, Greek; `.g4d` v6 kinds and links (refused in v5), golden fixture, a property test; the manual's §14.6 with a picture. Point Offsets moved to 1.4 (R5) | 1055 |
| 17.10a | Phase 17's acceptance as an integration test (`crates/ui/tests/acceptance_17.rs`: every 1.x file opens; a box bevelled with a Cove profile and cut by a live Boolean, a cutter moved (the result follows, closed); half a handle completed by a Symmetry (closed) and its top extruded along a spline; a cage creased under a Subdivision Surface keeps its corners; a soft-selection dent; an imported OBJ scan reduced to 10 % with its outline and UVs; a label wrapped round a bottle and a decal projected onto the shell; weighted normals; every step undone and redone; saved as v6 and reopened the same; rendered). The review walkthrough with Phase 17's object and tool pages; fixes: object links' "None" translated, the Boolean's note wrapped, three Greek labels shortened. The nearest-point search visits the nearer child first with a fixed stack (Project to Surface 180 → 24 ms); the deformers in the modelling budget, Phase 17's targets re-measured in `performance.md`; the manual's §11 opens with where to find what | 1056 |
| 17.10b | Release 1.3.0 prepared: the workspace version 1.3.0 (the lockfile's own crates), `url` 2.5.9 for RUSTSEC-2026-0592 (the licence list regenerated, `cargo deny` clean), the changelog's `[1.3.0]` section: modelling; `.g4d` version 6 frozen (`FILE_FORMAT.md`, `v6.rs`, the golden test's notes, the v6 spec); the README's and the itch.io page's features, the release spec's version list, the plan's next action (Phase 18); clippy clean on Rust 1.100, the Spline Boolean's grid (and three others) safe from huge coordinates (found by CI's fuzzer) | 1057 |

**17.1 — Specs, the format version 6, the modelling budget**

*Problems and solutions:*
- **The same move a third time, with less copying.** Version 5's module
  became `v6.rs`, as in 15.1 and 16.1. Version 4's upgrade module held both
  its lists and the code that applies them; a second copy for version 5
  would have been 300 lines kept in step by hand. The code moved to
  `upgrade.rs` (its error now names the version it reads), and `v4.rs` and
  `v5.rs` hold only their lists; `lib.rs` upgrades an old file one version
  at a time, so version 3 goes through three small steps.
- **A fixture written while another test read it.** Writing the new golden
  files with `GRID4D_UPDATE_FIXTURES=1` ran the test that loads the demo
  fixture in parallel with the one that writes it; it failed once on the
  missing file and passed on the next run. Fixtures are written in a run of
  their own before the full suite.
- **Tool options are not document data.** D38 put "the new tool settings" in
  version 6, but soft selection and the modelling tools' options are editor
  state (as `ModelingSettings` is); the format spec lists only what objects
  and tags hold, and the plan says so.
- **Specs that cite only what was read.** The reference's pages were read for
  its legacy Boolean (modes, single object, hidden edges, breaks and
  selection at the cut, point merging), its newer Boolean's parameter list,
  the Instance, the Connect object and the polygon-reduction generator;
  the Symmetry page was not found where expected, and the other tools and
  deformers follow no page — their specs say so and describe them by what
  they do to points, with options of our own. The algorithms come from
  public papers (Shewchuk's predicates, generalised winding numbers,
  plane-based booleans, Martínez's polygon booleans, Garland and Heckbert's
  quadrics, DeRose's semi-sharp creases, Taubin's smoothing).
- **What to measure before the live objects exist.** A budget needs numbers
  each of them can be held to: a live Subdivision Surface under a drag (the
  cost a live Boolean is weighed against), what any boolean of two
  50 000-triangle spheres must at least do (triangulate, BVH, topology:
  36 ms), Symmetry done by hand with Optimize (21 ms for 200 000 points) and
  a million-triangle scan's topology and BVH (0.35 s). The specs' targets
  follow from them, with risk R9's fallback above 33 ms.

**17.2 — The boolean spike**

*Problems and solutions:*
- **Two candidates, one pipeline.** Building a triangle arrangement and a
  plane-based kernel separately would have compared two programs, not two
  methods. Both run the same pipeline and differ only in how a point made by
  a cut is held — as the meeting point of three input planes, or rounded to
  `f64` when made — so the comparison measures exactly that. The
  arrangement's own step (a constrained triangulation per triangle) needs
  rounded points too, so its weakness is the rounded method's.
- **Exact signs without a big-number library.** Grid4D's coordinates are
  `f32`, exact in `f64`; Shewchuk's expansions (sums and products of
  non-overlapping `f64`s, a product made exact by a fused multiply-add) give
  every sign exactly, and intervals rounded outwards (`next_up` /
  `next_down`) decide almost all of them first. One generic formula serves
  both number types.
- **Points 10⁻¹⁶ apart are real.** The first random failure: a sphere and a
  hexagonal cylinder, both turned in `f32`, so each side quad became two
  triangles a hair out of one plane. An edge line crossing such a pair meets
  it at two distinct points 10⁻¹⁶ apart; stitching sorted the points it
  inserted by their approximate position, and the two sides of the edge
  disagreed on the order. Found by dumping the failing shapes and listing
  the result's unbalanced edges with the pieces using them; points along an
  edge are now ordered exactly by their coordinate along its main axis.
- **A quick filter that was too quick.** The next failure was the same pair
  of points seen from the other edge: the point lay 10⁻¹⁶ from the edge's
  end and its approximate position rounded to just past it, so the
  candidate filter dropped it before the exact test could say yes. Quick
  filters now allow the tolerance at both ends.
- **A sliver outvoted its group.** In a box whose bottom face B's corner
  pokes through, the inside region's group held a sliver of 10⁻¹⁶ cm²
  whose centre lay a hair outside B; the rule "the winding number farthest
  from ½ wins" let its 0 beat the large pieces' 1 (both exactly ½ away).
  The largest piece answers now, and smaller ones only when its answer is
  unclear.
- **The stitching grid's cells.** The first million-triangle run spent
  15.7 of its 21 s stitching: the grid's cell was the involved triangles'
  average size, and the drill's 300-unit sides made every cell hold
  thousands of points. The median size brought it to 2.5 s.
- **Rounded points fail where it matters.** Rounding left 4 of the 14
  corpus cases and 185 of 1 000 random pairs open or wrong, and was slower
  on large inputs: near-misses make more pieces, and classifying them
  through tolerances took 104 of its 120 s on the million triangles.
- **What is not done.** The spike visits every triangle of both inputs and
  allocates per piece; the product shell takes 29 – 38 ms against a target
  of 8. Working only near the cut, reusing buffers and merging pieces back
  into n-gons are 17.3's first tasks.
- **The fuzzer cannot run here.** libFuzzer needs nightly, which this
  machine lacks; the target is checked to compile, and its two halves have
  stable counterparts in `cargo test` (closed shapes stay closed; any
  points and faces never panic, 5 000 cases run once).

**17.3 — The Boolean generator**

*Problems and solutions:*
- **Fast enough meant working only where the cut is.** The spike gave every
  triangle planes, pieces, stitching and a place in the classification. Now
  triangles whose boxes miss the other input are never looked at, and faces
  with no cut triangle pass through as their own polygons — quads stay
  quads. Such a face still needs the points a neighbouring cut put on its
  shared edge; they come from a table of points inside input edges, filled
  while stitching, not from geometry.
- **Most exact signs were true zeros.** No filter can decide a point lying
  on a plane. Three fixes removed most of them: coplanar triangles share one
  plane; every input edge has one edge plane and one partner plane, so the
  point where a cut crosses an edge is the same point (the same three
  planes) from both triangles beside it; and (point, plane) incidences are
  noted when they are known by construction or found once. Point equality
  became "does it lie on the other's three planes". The shell's exact signs
  fell from 8 068 to 526.
- **Two measured traps.** Classifying the million triangles took 5.6 s
  because the drill's long side triangles each touched thousands of the
  sphere's, and every edge of their pieces was tested exactly against all of
  them; a box test first took it to 0.3 s. And the "largest piece first"
  rule still computed four winding numbers per group, 30 ms each against a
  million triangles.
- **A weld must not open what was closed.** Welding the result made some
  faces visit a point twice; dropping such a face left a hole. Splitting it
  at the repeated point into the loops either side keeps every edge, so a
  closed surface stays closed by construction.
- **Turned faces showed mirrored pictures.** The UV test every generator
  passes found that B's faces in Subtract, turned to face the hole, had
  their UVs turned with them; their U is now mirrored back.
- **Two cages, and generators inside them.** The walk hid one cage (the
  Subdivision Surface's first child); the Boolean has two, and a Boolean
  inside its first input would have overwritten the outer one's pending
  second. Cages now wait in a small list.
- **The note needed a way to the Attribute Manager.** Only the viewport's
  evaluation knows a generator's note, and panels never call each other;
  the viewport copies the notes (and whether a slow result was kept) into
  the editor state each frame.
- **The 8 ms target is not met** (11 ms for the shell). Stitching is the
  largest stage; indexing points by the planes they lie on would remove its
  grid search, but finding every point that way is not yet proven complete.
  The drag fallback covers slow cases; at 11 ms a drag still runs at about
  60 fps.
- **Builds broke twice from locked files** (the linker's 1181, then
  unreadable metadata); a clean build fixed them.

**17.4 — Symmetry, Instance and Join**

*Problems and solutions:*
- **The half's points must keep their numbers.** A selection made on the
  half has to name the same points after Make Editable. The first version
  dropped every point no face used, which renumbered a half cut out of a
  larger mesh; now all the half's points stay as they are and only unused
  mirror points are left out.
- **The mirror showed its pictures backwards.** The test every generator
  passes (no face with a mirrored picture) caught it: the mirror half now
  reads its UVs with U turned round, as the Boolean's turned faces do.
- **12.8 ms against a target of 10.** Building a vector per face and a list
  of lists for the mesh cost more than the mirroring; points and faces are
  now written straight into the mesh with one reused buffer: 5.1 ms.
- **A Subdivision Surface over a Join showed nothing.** The cage walk left
  out every generator inside it. A cage may now be a generator of solids (a
  Join, Symmetry or Boolean), taken through its own inputs like a Boolean's.
- **Where an Instance of an Instance stands.** The test expected the first
  Instance's offset to add up; by the spec's rule an Instance's placement
  *replaces* its reference's, so the chained copy stands at the second
  Instance alone. The test was wrong, not the code.
- **An Instance draws without copies.** Its shapes go into the list the
  Cloner's clones are in, owned by the Instance, so the viewport, picking,
  the renderer, Current State and export already knew what to do; the
  expansion runs only when the scene has an Instance and reuses its scratch
  space.
- **A file held open.** rustfmt once could not write a source file another
  program had open; running it again wrote it.

**17.5 — the Spline Boolean and Reduce**

*Problems and solutions:*
- **A simpler Spline Boolean than the sweep.** Cutting every edge where it
  crosses another (the crossing decided exactly, its point in `f64`),
  merging points within 0.001 cm and classifying each edge with a ray from
  its middle gives the same results for overlapping, coincident and touching
  shapes with far less code. Chaining the kept edges by the sharpest right
  turn keeps two squares that touch at a corner as two outlines.
- **A line of three points emptied an Intersect.** An outline with no area
  is now no shape at all.
- **The Reduce's replay read the order's working copy.** Building the order
  marked removed triangles in the same list the replay starts from; the
  work now has a copy of its own.
- **Large triangles near a sphere's poles.** Area-weighted errors took the
  small polar triangles first; unweighted ones (the paper's) spread the
  loss: within 1.3 % of the radius at 10 % (the target is 2 %).
- **A sphere's pole locked its first ring.** Every polar edge splits the
  UVs at the pole, so each point of the first ring had one seam edge and
  could not move. An edge now holds only the end where the UVs split; a
  collapse that would give a UV two places to go is refused instead.
- **The cube's sides share UVs by chance.** The test cube's sides each show
  the whole picture, so points on their edges have equal UVs on both sides
  and are not seams. The test now gives every side an island of its own.
- **Keep dragged with the pointer down.** R9 keeps a slow generator's
  result while a pointer is held; a change of Keep only replays, so it is
  never kept back, and the order's own time is remembered for the next
  change of the inputs.
- **18 s for a million triangles against a target of 5.** Finding a
  point's neighbours searched a list (a fine sphere's pole has a thousand),
  and 95 % of what came out of the heap was out of date. Sorting the
  neighbours, one entry per edge, and checking an entry's cost when it
  comes out (costs only grow) brought it to 3.8 s; a replay takes 24 ms.
- **A label too long.** "Reduce Children Together" did not fit the
  Attribute Manager's label column; the row is "Children Together".
- **The Boolean's fuzz target no longer built** since 17.3 changed the
  Boolean's options; it was brought up to date with the new Spline Boolean
  target.

**17.6 — soft selection and Slide**

*Problems and solutions:*
- **Where the weights live.** Distances are taken between the object's
  points placed in the world, so a radius means the same on a scaled
  object; the gizmo computes them once at the press and keeps them beside
  the points it moves.
- **Showing the ramp without new buffers.** The overlay's point already has
  a flags word; a soft flag and an 8-bit weight in it let the shader mix
  the wire and selection colours, and Edges and Polygons modes draw only
  the points soft selection reaches. The viewport recomputes the weights
  only when the mesh, its selection, its placement, the mode or the
  settings change, so the steady-frame allocation test stays at zero with
  it on.
- **Which side of a loop is which.** Faces around the loop are grouped:
  across a loop edge they are on opposite sides, across another edge at a
  loop point on the same one. Each point then has one rail per side.
- **The harness has no GPU**, so the ramp's weights are checked through the
  viewport's cache directly, and the shader's mix through the overlay's
  flags.
- **8-byte settings by value.** Clippy asks for `SoftSelection` to be
  passed by value; it is.

**17.7 — modelling tools 2**

*Problems and solutions:*
- **Plane Cut is a Line Cut without ends.** Line Cut already split faces
  along a plane, paired crossings and recorded the new edges; its core
  became `cut_by_plane`, which both call. Several cuts run one after
  another; their origins and new edges are carried through each step.
- **World planes on moved objects.** The plane is taken into the object's
  space (its point by the inverse matrix, its normal by the transpose); a
  test cuts an object raised by 50 cm with the world's XZ plane at 10 cm.
- **Tools with nothing to drag.** Mirror, Array and Extrude along Spline
  have no single amount, so a viewport drag does nothing for them and
  Apply runs them; the drag starts only for tools with an Offset.
- **Extrude along Spline keeps the numbers.** Like Extrude it appends the
  rings and moves the region's own faces to the end, so the region's
  selection is the end afterwards.
- **A cove's last point showed "-0.00".** cos 90° is not exactly 0 in f32;
  the presets' ends are set exactly.

**17.8 — edge creases, hard edges, weighted normals**

*Problems and solutions:*
- **Hard edges without new plumbing.** Rather than teach the renderer, the
  path tracer and both exporters about per-edge flags, a polygon object with
  hard edges is drawn (and exported) through a copy whose points are doubled
  along them: every consumer's normals then split there by themselves.
- **One hard edge splits nothing.** A test marked a single cube edge hard
  and found no split: the faces round each end still join the other way
  round. That is how hard edges work; the test now marks a loop.
- **Weighted normals were nearly the old ones.** 1.2's normals already
  weighed faces by area, so area × angle changed a bevelled box by a
  degree or two; weighted normals now count only the strongest faces (at
  least half the largest weight), which keeps the big faces exactly flat.
- **"50 % in between" at two levels.** Creases are measured in levels
  (6 × the share); at two levels anything from 34 % is fully sharp. The
  test checks the in-between case at four levels.
- **A struct's attributes moved.** Inserting the crease type between
  `SetDto`'s derive line and its definition took the derive with it; the
  compiler's flood of errors pointed straight at it.

**17.10b — Release 1.3.0 prepared**

*Problems and solutions:*
- **A new advisory.** `cargo deny` reported RUSTSEC-2026-0592 in `url`
  (through eframe's link opener): updated to 2.5.9, the licence list
  regenerated.
- **The first CI run of Phase 17 failed twice over.** Rust 1.100 (out on
  2026-11-09; the machine still had 1.99) widened two clippy lints: five
  loops that indexed by face now walk the islands or groups they index, and
  three clones that were not needed went. The fuzzer, which had never run
  the Spline Boolean target in CI, found a crash: points near the largest
  `f32` put the merge grid's cells at the end of the integer range, and
  looking at the next cell overflowed. Neighbouring cells are now found with
  saturating arithmetic — also in the mesh Boolean's grid, Optimize's weld
  and soft selection's cells, where the same could happen — and a test
  keeps huge coordinates.
- **The macOS package did not fit its own disk image.** The release run
  built every package but stopped at the `.dmg`: `hdiutil` sizes the image
  from the folder by its own guess, which came out too small for 1.3's
  larger universal binary ("No space left on device"). The workflow now
  gives the size (the folder plus half again and 20 MB) and HFS+, and
  tries again if the disk-image service is still busy.

**17.10a — Acceptance, walkthrough, the budget**

*Problems and solutions:*
- **Bevel and Crease need a selection.** Unlike Extrude, which works on
  every polygon when none is selected, Bevel and Crease work only on
  selected edges (bevelling a whole mesh by accident would be costly); the
  acceptance run selects all edges first, as a user would.
- **A slow projection.** The budget put Project to Surface at 180 ms a
  frame: the nearest-point search walked the hierarchy in a fixed order and
  allocated a stack for every point. Visiting the nearer child first, with
  a fixed stack, brought it to 65 ms; most of what remains is the distance
  the points travel (24 ms at 2 cm).
- **"None" in English.** The walkthrough's Greek pages showed the object
  links' empty choice untranslated (the Instance's too, since 17.4): the
  list wrote the key instead of its translation.
- **Clipped text.** The Boolean's warning ran out of the panel, and three
  Greek labels were cut off; the note now wraps and the labels are shorter.

**17.9 — the deformers**

*Problems and solutions:*
- **Points were not enough.** The deformer stack handed each deformer the
  points only; Displace needs normals and UVs, Smooth the edges, Explode
  the polygons (and makes new points). Each deformer now gets the whole
  mesh in its own space; the box deformers and plugins still touch only
  the points.
- **Links in a cached chain.** A deformer's path, target and picture live
  outside it, but the chain is compared to decide whether a deformed mesh
  is still good. Links are resolved while walking into values that compare
  cheaply: the path as a curve in the deformer's space, the target as a
  mesh handle (or a primitive's parameters) with its matrix, the picture
  by identity.
- **Pictures cannot come from the renderer.** Evaluation may not depend on
  the path tracer, whose picture type the texture cache holds. The editor
  turns the pictures a Displace reads into plain grey pictures (at most
  1024 wide, converted again only when a picture changes) and hands them
  in; a new set of pictures means a new evaluation.
- **Seven arguments.** Threading the pictures through the generators' input
  gathering pushed two functions over clippy's argument limit; they say
  why they take them apart.
- **A helper after the tests.** The new nearest-point helper landed after
  `bvh.rs`'s test module, which clippy refuses; it moved above it.

## Phase 16 — Render quality (2026-11-07 – 2026-11-09)

| Step | What was built | Tests |
|------|----------------|-------|
| 16.1 | Eight specs (the format version 5, area lights with light transport, linking and groups, the Sky and Environment, lens and shutter, passes and multi-layer OpenEXR, adaptive sampling and the denoiser, the Render Queue with the region and the interactive Render View, subsurface and displacement); `.g4d` version 5 written (version 4's module moved to `v5.rs`; `v4.rs` upgrades a version 4 `document.json` as JSON, dropping fields version 5 adds by place and refusing values it adds; version 3 goes through both upgrades); `FILE_FORMAT.md` for version 5, golden `demo_v5.g4d` / `full_v5.g4d`, the version 4 fixtures frozen and checked to read exactly as before, the property test relabels documents as version 4 too; the render-time budget measured on four reference scenes (`examples/budget.rs`, `docs/performance.md`) | 871 |
| 16.2a | Light transport: emitting triangles in a table by power (four points' brightness × area), one sampled at every surface with a shadow ray (stopped by glass, which refracted paths cross instead), weighed against the material's own bounce by multiple importance sampling (the power heuristic; `Material::pdf`, the mixture of its lobes); Omni / Spot / Infinite unchanged, so scenes without emitters render exactly as in 1.1; Render Settings ▸ Sampling: Clamp Indirect and Emissive Surfaces Light the Scene (`.g4d` v5 `clamp_indirect`, `emissive_lights`; dropped from a v4 file); Greek; the manual's §20.1 with a before / after picture; the studio scene re-measured | 877 |
| 16.3 | The Sky and Environment objects (`ObjectKind::{Sky, Environment}`, `SunPlacement`; Elevation, Azimuth, Turbidity, Intensity, Rotation animate): the Preetham daylight model and the sun's colour from Rayleigh and haze transmittance (`grid4d-eval::sky`, pure; 1.0 = 100 000 lux), the topmost visible one chosen by evaluation; in the tracer the surround met by rays and sampled as a light — the sun as a disc, the rest by importance over an equirectangular table (`environment.rs`) — with MIS, Auto Light off, and the last bounce followed one ray further for lights sampled directly; in the viewport a background pass (`sky.wgsl`) behind perspective views and spherical-harmonic ambient light in Gouraud shading (a Sky's made when it changes, a picture's on the texture loader's thread), the sun as an Infinite light with the view's shadow; View ▸ Filter ▸ Sky; `.g4d` v5 kinds `sky` / `environment` (refused in a version 4 file); the Attribute Manager's rows and the "Not used" note; Create ▸ Sky / Environment, icons, Greek; two reference pictures (daylight, a panorama-lit still life); the manual's §4.2 | 908 |
| 16.5 | Lens and shutter: `Lens` on cameras (depth of field, focus distance or object, F-Stop, blades and their turn, shutter length and position; focus, F-Stop and blade turn animate) and Render Settings ▸ Motion Blur with Segments; in the tracer a thin lens (`ThinLens`: a real-sized aperture, round or bladed) and motion blur — the scene evaluated at moments of the shutter (`RenderScene::moving`: corners and normals per moment, blended at each sample's time; `Bvh::build_swept` / `raycast_by`), a moving camera, simulations blended between cached frames (`Replay::overrides_at`); time and aperture drawn only when used, so other renders are unchanged; the camera's focus plane in the viewport; `.g4d` v5 `lens`, `motion_blur`, `segments` (stripped from a version 4 file); the Attribute Manager's Lens rows, the Sampling page's rows; Greek; two reference pictures; the manual's §3.1 and §20.1 | 923 |
| 16.6 | Render passes: `RenderSettings::passes` (a set of `Pass`) and `png_passes`; in the tracer each bounce names its lobe and each contribution goes to Emission, Background, Diffuse / Specular Direct / Indirect or Transmission and to its light group, data passes (depth, normal, position, albedo) from the first hit, Object / Material IDs by a running majority vote (`passes.rs`: a `Layout` of only the chosen passes' floats per pixel; `Progressive::with_passes`, `Image::passes`); renders without passes unchanged bit for bit; multi-channel OpenEXR (`save_exr_layers`: half and float channels, the IDs' names as string attributes; the single-layer writer goes through it unchanged); PNG One File per Pass; the Render Settings' Passes page, the Picture Viewer's Pass menu; `.g4d` v5 `passes`, `png_passes` (stripped from a version 4 file); Greek; the manual's §20.1 and §20.2 with a picture of seven passes (an ignored test renders it) | 932 |
| 16.7a | Adaptive sampling: `RenderSettings::{adaptive, min_samples, noise_threshold}` (`NoiseThreshold` in thousandths, so settings stay hashable), `RenderOptions::adaptive`; `Progressive` keeps per pixel the odd samples' sum, its count and whether it goes on, decides at Minimum Samples and every half as many again (even counts), a pixel stopping when its noise and its neighbours' are below the threshold; progress in pixel samples; `Image::sample_counts`; renders without it unchanged; the Picture Viewer's average and Samples per Pixel map; new documents Adaptive with 128 samples; `grid4d_geom::BvhSplit` and `Bvh::build_with` (binned surface-area build, nearer child first, ties to the lower polygon, box tests with an ulp of slack) used by the renderer: 23 – 43 % faster; `.g4d` v5 `adaptive`, `min_samples`, `noise_threshold`; Greek; the budget re-measured | 940 |
| 16.7b | The denoiser: `RenderSettings::{denoise: Denoise (Off, Final Picture, Final and Render View), denoise_strength}`; `grid4d_raytrace::denoise(&mut Image, strength)` (`denoise.rs`): five à-trous rounds (B3 kernel, holes 1 – 16), weights from normals, depth against its gradient, albedo and brightness within 4 σ of the noise (filtered along), light divided by albedo and multiplied back, background pixels untouched, lighting and group passes filtered with the picture's weights, the picture before kept as a `Noisy` pass; `Progressive::with_denoising` gathers albedo / normal / depth and each pixel's noise (`Image::guides`); renders denoise each finished frame, the Render View from 4 samples when asked; new documents Final Picture; `.g4d` v5 `denoise`, `denoise_strength`; Greek; the manual's §20.1 with a picture; the budget with the denoiser | 940 |
| 16.8a | The render region: `RenderSettings::{region: Option<RenderRegion>, region_final}` (`RenderRegion` in ten-thousandths of the picture, `pixels(width, height)`); `RenderOptions::region` and `rendered` / `pixel_count`: `Progressive` samples only inside (inside pixels exactly those of a whole render; adaptive states inactive outside), progress counts only the region; Render ▸ Render Region / Clear Render Region (`EditorCommand::{DrawRenderRegion, ClearRenderRegion}`, `EditorState::drawing_region`); `viewport/render_region.rs`: drawn by a drag, edges and corners reshaped (cursor shows which), Esc restores, one `CommitLive` per drag, a dashed frame; the Render View draws only its region over the view; the Output page's Render Region row and Use for Final Render; `.g4d` v5 `region`, `region_final`; Greek; the manual's §20.4 with a picture (walkthrough) | 944 |
| 16.8b | The Render Queue: `ui::render_queue` (`RenderQueue`, `QueueJob` with take — Render Take, Main or by name —, frames — from the document or manual —, own output, status and message); a loader thread per job reads the file, switches the take, decodes its pictures (`textures::decode_all`) and prepares its simulation, then `Renders::start_frames` renders it as Shift+R does (a Stopped job skips frames whose file exists); `RenderQueue::update` once a frame after the frames are saved; Shift+R refused while it runs, Start refused while a Picture Viewer render runs; the window (`panels/render_queue.rs`: Start, Stop, Add Current Document, Add All Takes, Add Files…, per row Up / Down / Duplicate / Remove / Reset / Show), Render ▸ Render Queue… and Window ▸ Render Queue; the job list kept by the binary in eframe storage (Rendering comes back Stopped); `FileDialogs::pick_documents`; Greek; the manual's §20.5 with a picture | 948 |
| 16.9 | The interactive Render View: a worker per Render View (`rendering.rs`: `ViewJob`, `view_worker`, `ViewOrder::{Scene, Camera}`) that keeps its built scene; `build_frame` shared with final renders; each start sends `Update::Restart` and renders a quarter-size picture first (`Image::scaled_nearest`), then sharpens (denoised as the settings say); the editor cancels the running pass when it sends something; `ViewportPanel::follow_render_view` sends a camera when only the view's camera moved, else the scene (`Renders::view_camera` / `view_scene`), keeps the picture meanwhile, clears it for another view; Ctrl+R stops it, Esc and a new document clear it; Render ▸ Interactive Render View (`EditorState::interactive_render_view`, off: 1.1's behaviour); `Picture::builds`; Greek; the manual's §20.3 | 949 |
| 16.10a | Subsurface scattering: `Material::{subsurface, subsurface_color, subsurface_radius, subsurface_scale}`; the tracer's `Lobe::Subsurface` (chosen beside the matte part as often as it scatters; no random number drawn without it, so other pictures are unchanged), `subsurface.rs` (`Medium` by van de Hulst's relation inverted, `walk`: flights drawn by a colour chosen as often as it carries light, isotropic scattering, Russian roulette), the exit lit as a white matte surface through `light_at` (the surface lighting moved into a method shared by both) and the path going on from there; the viewport wraps the matte lighting round (`MaterialUniform::shape.z`); the material page's Subsurface section; `.g4d` v5 fields; Greek; a reference picture (`subsurface_reference.png`) and the manual's §19 with a picture | 954 |
| 16.10b | Displacement: `Material::{displace, displacement_mid, displacement_level}` (the Bump picture as height, the Bump Height as amount), `RenderSettings::displacement_budget`; `grid4d_geom::displace` (`subdivide_flat` with every UV set, `displacement_directions` weighed by angle, `displace` with normals found again up to 60°); the tracer's `Build::add` reworked (layers and their coordinates first, the object in world space, `Build::displace` by the top displacing layer within the budget, bump no longer bending a displaced layer), `Texturing::displacement_budget`, `RenderOptions::displacement_budget`, `RenderScene::split_less`; the material page's Displace rows, the Sampling page's Triangle Budget; OBJ `disp` both ways; `.g4d` v5 fields; Greek; a reference picture (`displacement_reference.png`) and the manual's §19 with a picture | 960 |
| 16.11a | Phase 16's acceptance as an integration test (`crates/ui/tests/acceptance_16.rs`: a 1.1 file opens at 1.1's behaviour and a 1.0 one opens; a product shot — a panorama, a rectangle light, a glass bottle in focus, a spinning wheel with motion blur — rendered adaptively and denoised comes within a set error of 1024 samples and beats the same samples plain; its passes in one OpenEXR; saved as v5 and reopened the same; two takes queued and rendered; a daylight Sky); the Picture Viewer now shows the finished frame as saved (denoised); the review walkthrough with the Render Queue and the Render Settings' Sampling and Passes pages (Greek "Denoise Strength" shortened; "Displacement Budget" renamed Triangle Budget, which fits); the manual's §20 opens with what goes into a render and where, and shows the Sampling page; the render budget against 1.1 (`docs/performance.md`) | 961 |
| 16.11b | Release 1.2.0 prepared: the workspace version 1.2.0 (the lockfile's own crates; the licence list unchanged, `cargo deny` clean), the changelog's `[1.2.0]` section, `.g4d` version 5 frozen (`FILE_FORMAT.md`, `v5.rs`, the golden test's notes, the v5 spec), the README's and the itch.io page's features, the release spec's version list, the plan's next action | 961 |
| 16.4 | Light linking and the light-group name: `Linking { mode: Exclude / Include, objects }` and `group` on lights (`group` on the Sky and Environment too); evaluation gives each linked light a bit (the first 64) and every object and clone a mask of the linked lights that skip it (`link_lights`, allocation-free); renders skip those lights and let their shadow rays through such objects (`RenderScene::lit_by`); the viewport carries the mask in `InstanceRaw::normal`'s free `w`s (24 bits each), each light its bit (`LightRaw` 112 bytes) and the shadow pass the key light's; `.g4d` v5 `linking` (object indices) and `group` (stripped from a version 4 file); Merge keeps links and, newly, an Environment's picture; the Attribute Manager's Linking, Objects and Light Group rows; Greek; the manual's §4.1 with a picture | 912 |
| 16.2b | Area lights: `LightType::Area` and `AreaShape` (Rectangle, Disc, Sphere, Tube) with Size X / Y (animatable as `Size . X / Y`), Visible in Render and Two-Sided in `LightDetails`; `.g4d` v5 `light_type: "area"` and an `area` object (a version 4 file with them is refused / stripped); the Attribute Manager's rows; glTF export as a wide spot or a point; in the tracer one power table for area lights and emitting triangles (`lights.rs`: `AreaLight`, `LightTable`), a Sphere sampled over the cone it fills and a Tube over its facing half, visible lights seen by camera rays and bounces with MIS, others sampled only; brightness matched to an Omni light with Inverse Square falloff at 500 cm; in the viewport the shapes as lines and an approximate light from the shape's nearest point (`LightRaw` 96 bytes); a third reference picture; Greek; the manual's §4.1 with a render | 887 |

**16.1 — Specs, the format version 5, the render-time budget**

*Problems and solutions:*
- **The same move as 15.1.** Version 4's module became `v5.rs`; version 4
  is now an upgrade of the parsed JSON. Version 3 files take both upgrades
  in turn, so each frozen version keeps exactly one small module that says
  what the next one adds.
- **New values are not new fields.** Removing unknown fields keeps a version
  4 file's meaning, but a version 4 file naming a kind of object that only
  version 5 knows (a Sky) was an error for 1.1 and must stay one; the
  upgrade has a second list, of values it refuses.
- **Additions live in many places.** Phase 16 adds fields to the render
  settings (also inside takes), to materials, to two kinds of object and
  perhaps to tags. Rather than a hand-written walk per step, the upgrade
  takes a list of (place, fields), and its tests try every place with a
  trial list while the real one is still empty.
- **A test that read from the fixtures folder.** Loading the frozen
  `full_v4.g4d` by path made its linked texture absolute (paths are read
  against the file's folder); the comparison reads the bytes without a
  folder, as the version 3 one should have — it passed only because its
  document has no textures.
- **Specs that cite only what was read.** The reference's pages were read
  for area lights, the camera's physical settings, multi-pass, the Render
  Queue, the sky objects, the render region and displacement; sampling and
  denoising follow no page (their settings are the common ones, named
  plainly), and the specs say so. The plan's Alt+R for the region is not in
  the reference's region page, so the spec leaves it unbound until it is
  verified.
- **What to measure before changing the renderer.** A budget needs scenes
  that will show each change of the phase: the demo (1.1's reference), a
  studio product shot (glass, metals, a coat, a glowing panel that today
  lights only through bounces), a closed room lit by one small lamp (almost
  all light bounced) and a million-triangle ball (the BVH). For each: build
  time, a 1280 × 720 render at 16 samples, and at 320 × 180 the time and
  error of 16, 64 and 256 samples against a 4096-sample render with another
  seed.

**16.2a — Light transport: emitting surfaces as lights**

*Problems and solutions:*
- **A large step split in two.** 16.2 (light transport, emitting surfaces,
  area lights in the scene, file, panels, viewport and tracer) is built as
  16.2a (the tracer's light transport) and 16.2b (area lights).
- **Not every light belongs in the table.** The plan put every light in one
  table, one chosen per surface. Omni, Spot and Infinite lights cannot be
  met by a ray, so multiple importance sampling has nothing to weigh for
  them, and choosing one of a few would only add noise; they are sampled
  each, as in 1.1. The table holds lights with a surface. A scene without
  emitters draws the same random numbers in the same order, so both 1.1
  reference pictures still match exactly.
- **A third of the shadow rays stopped at the light itself.** The shadow
  ray left the lifted point (off the surface, against self-hits) but kept
  the direction from the unlifted one, so at grazing angles it met the
  emitter's plane a fraction of a millimetre before its end and counted the
  emitter as an obstacle: the floor got 80 % of its light. Found by
  checking one point: the sampled irradiance was right, the traced pixel
  was not. The ray now runs from the lifted point to a point lifted off the
  emitter on its side.
- **Light counted twice through glass.** A shadow ray towards a light passes
  glass tinted (point lights cannot be reached by refraction); towards an
  emitting surface it would add light that refracted paths also bring.
  Such shadow rays stop at glass, and a test with a glass slab between a
  panel and a floor checks that sampled and found light agree.
- **The clamp made the two estimates differ.** Light found after a bounce is
  capped (Clamp Indirect), light sampled directly at a surface is not, so a
  bright panel looked brighter when sampled. Correct for the clamp's
  purpose; the comparisons run unclamped, and the manual says what the
  clamp costs.
- **The pdf of a mixture.** A bounce picks a lobe (coat, glass, highlight,
  matte) and then a direction; the density MIS needs is the mixture of
  them all, each as often as it is picked. A test integrates it over the
  sphere and compares with how often bounces reflect, for matte, metal,
  coated and half-glass surfaces.
- **Texts in a helper.** The translation test reads labels only from the
  helpers it knows; the new check-box helper's texts are marked with
  `key(…)`.
- **Faster to clean, slower per sample.** A sample costs half as much again
  (a shadow ray towards an emitter at every surface), but the studio scene
  reaches 1.1's 256-sample cleanliness at 64 samples, in a third of the
  time.

**16.2b — Area lights**

*Problems and solutions:*
- **Where the shape's settings live.** `LightType` is a closed set that is
  hashed and compared; giving its Area variant numbers would have cost it
  both. The shape, size and switches went into `LightDetails`, beside the
  cone and the falloff, as the reference keeps them on the same tab. In the
  file they are written apart (`area`), so the version 4 upgrade can drop
  them by name and refuse the `area` type.
- **Animation without new parameters.** Size X and Size Y are the existing
  `Size . X / Y` parameters (a cube's), so tracks, takes and the file needed
  nothing new; a test requires a key button for each on every shape.
- **How bright is an area light?** The spec asked for power independent of
  size and an exposure close to an Omni light's. Radiance = intensity × π ×
  500² ÷ the area seen face on makes a small light at 500 cm match an Omni
  light with Inverse Square falloff at its default radius exactly; a test
  checks every shape at 500 and 250 cm, and a large light against a small
  one.
- **A noisy sphere looked like a wrong one.** The first test of a small
  Sphere came out 20 % dark. Its direct estimate at one point was right: the
  render was noise, because half of a sphere's evenly spread points face
  away. It is now sampled over the cone of directions it fills from the
  shading point (and a Tube over its facing half), with a density function
  that matches it for multiple importance sampling; a test integrates it.
- **A test that looked at a tube end on.** The near-distance check stood on
  the tube's axis, where it shows less area than side on; it now stands
  beside it.
- **A script that emptied a file.** A one-line rewrite of `v5.rs` opened it
  for writing before reading it; the file was restored from the last
  commit (16.2a had just been committed) and the edits applied again.
- **The shadow map read the type by thresholds.** "Above 1.5" meant
  Infinite, which an Area code of 3 would have matched; types are compared
  exactly now, and an area light's shadow is cast from its centre like an
  Omni light's.
- **The Greek table's long entries.** A helper placed "Tube" after a
  three-line entry it did not recognise; entries are now found in both
  forms. "Area" (light type and shadow) reads "Επιφάνεια" rather than
  "Εμβαδόν".

**16.3 — The Sky and the Environment**

*Problems and solutions:*
- **What 1.0 of sky is.** The daylight model gives luminance in kcd/m²; the
  renderer's lights have no physical unit. Taking 1.0 of irradiance as
  100 000 lux — the sun at noon on a clear day — makes the Sky's sun light a
  white floor about as an Infinite light of 100 % does, the sky add a fifth
  or so, as outdoors; a test checks both against the model.
- **The sun's disc was π times too dim.** Its radiance was set to its
  irradiance over the disc's solid angle, but a surface lit by a light of
  radiance L over a solid angle Ω shows L·Ω / π in Grid4D's units (as an
  Infinite light of colour E shows E). Found by integrating the light on a
  surface facing the sun in a unit test; the disc now gives π E / Ω.
- **A bright texel spreads.** The picture is read between texels, so one
  bright texel lights a little of its neighbours' cells too, which the
  importance table had marked dark: the estimate came out at 56 % with huge
  noise. Each cell now takes the brightest texel of its 3 × 3 neighbourhood
  (round the picture's seam).
- **A test of 1 / density that could not pass.** Checking that the density
  integrates to one by averaging 1 / pdf over samples has enormous variance
  when the table is very peaked (one bright texel); the check uses a
  gradient picture, and the peaked case is tested by the light it gives.
- **Light lost at the last bounce (also in 16.2).** At the last surface the
  direct sample is weighed against a bounce that was never traced, so part
  of the light of every light sampled directly was missing — little for a
  small area light, a few per cent under a sky. With lights to weigh, the
  last surface's bounce is now followed one ray further for the light it
  meets alone; renders without such lights draw exactly as before (the
  demo and textured references are unchanged, the area-light one was
  rewritten).
- **Noise taken for bias.** A furnace test (a white ball under a uniform
  surround should show its value) read 7 % high at one pixel; the BSDF-only
  estimate was exact and the light-only one 22 % high at that pixel but right
  on average. Under a uniform surround cosine sampling has no variance and
  light sampling a lot; the test now averages 25 pixels.
- **The ambient light of a panorama.** Nine spherical-harmonic numbers per
  colour are projected from the picture's level at most 256 texels wide on
  the texture loader's thread (each texel averages the full picture's, so a
  small sun keeps its energy); they stay in the picture's own frame, and
  the shader turns the normal into it, so turning an Environment costs
  nothing. A Sky's are made from the model when the Sky changes (a cache in
  `FrameData`); the steady-frame test now holds a Sky whose sun rises over
  the frames and still allocates nothing.
- **A new Sky with its sun on the horizon.** Placed by the object, a Sky
  created at the origin shines along −Z: a sunset. The default places the
  sun by its angles (45° up in the south-east); From Object is the other
  choice.
- **Kinds the frozen fixtures must not grow.** The version 3 and 4 "every
  kind" documents loop over all kinds; they now leave out the kinds version
  5 adds, which the version 5 document adds by hand, and the property
  tests' random kinds do the same (version 5's get a strategy of their own,
  with a version 4 label refused).
- **The Greek table's long entries, again.** New entries landed after a
  multi-line one; the table is now re-sorted by a script that reads both
  forms.

**16.11a — Acceptance, walkthrough, the budget**

*Problems and solutions:*
- **The viewer showed the noisy picture.** The acceptance test compared
  the Picture Viewer's picture of a denoised render with a plain one and
  found them equally noisy: the viewer kept the last pass, while the file
  had the denoised frame. A finished frame now replaces the picture when it
  was denoised (a test checks the viewer shows what was saved).
- **Clipped labels.** The walkthrough's pictures showed "Displacement
  Budget" cut off in English and "Denoise Strength" in Greek; the setting
  is now *Triangle Budget* and the Greek label shorter.
- **A test that runs in seconds.** The plan's acceptance renders at
  1280 × 720 against 4096 samples; the test does the same at 96 × 54
  against 1024, with each feature in the shot, in about two seconds.

**16.10b — Displacement**

*Problems and solutions:*
- **One picture, two uses.** A separate Displacement channel would need a
  new picture binding in the viewport (it binds one per channel); the Bump
  picture is already the height the viewport shows, so Displace in Renders
  makes the renderer move the surface by it instead (and stops it bending
  the shading there).
- **Coordinates after the split.** A layer's coordinates were made while
  its triangles were stored; displacement needs them before, and every
  layer's must follow the split. The object's layers are now planned first
  (material, coordinates), the mesh moved to world space (displacement is
  in cm of the world), split and displaced, and then stored.
- **Tilted corners.** A cube's corner first moved off its diagonal: each
  face is two triangles, and weighing normals by area counted one face
  twice where its diagonal met the corner. Weighed by the angle each
  triangle has there, a face counts the same however it was split.
- **Inside out.** A mirrored object's triangles wind the other way, so the
  directions and the new normals are turned round for it.
- **Soft bricks.** At level 7 the pavement's two triangles had fewer
  points than the picture has texels, and the bricks came out rounded; the
  picture's scene uses level 8 (131 072 triangles).

**16.10a — Subsurface scattering**

*Problems and solutions:*
- **Split again.** 16.10 (subsurface scattering and displacement) is built
  as 16.10a and 16.10b.
- **Values, not pictures.** Subsurface and its colour could have been new
  channels with pictures, but the viewport's material binds one picture
  per channel already (ten); they are plain values for now, said in the
  spec.
- **Light lost at 78 %.** A thick white slab came back at most 78 % as
  bright as a matte one, whatever its colour: the light gathered where the
  walk came out was counted as light after a bounce and capped by Clamp
  Indirect, and the walk's weights (up to three in one colour) went over
  the cap. It belongs to the surface the light went into: uncapped, the
  slab gives back its colour within a few % (a test).
- **Coloured speckles.** A walk flies by one colour at a time, as often as
  that colour still carries light; a long walk often keeps only red, so
  few samples look speckled red. It is the method's noise, not an error:
  the manual's picture is denoised, and the manual says so.
- **Nothing else may change.** The subsurface lobe draws its random number
  only when a material scatters inside, and the viewport's wrap is 0
  without it: every earlier reference picture still matches exactly.

**16.9 — The interactive Render View**

*Problems and solutions:*
- **A render that outlives a change.** The Render View was a job that
  rendered one picture and ended; it is now a worker that lives as long as
  the view's render and waits for what comes next. The editor tells it a
  new camera or a new scene and cancels the pass running; the worker takes
  only the newest, so a fast drag never piles up work.
- **What may skip the rebuild.** Only the view's own camera moving keeps
  the built scene; a camera object the view looks through is part of the
  scene (it moves through an edit), and a Camera projection without a
  camera object projects through the render's camera, so then the scene is
  built again too.
- **Never blank, yet quick.** Nothing is drawn anew until the first pass
  of the new start is in, and that pass is a quarter-size picture with one
  sample, shown scaled up, so it arrives at once; the full-size passes
  follow. A size change shows the old picture stretched meanwhile.
- **The same building for both.** Building a frame's render scene (motion
  blur moments, the simulation, the camera) moved out of the final
  render's loop into `build_frame`, used by both.
- **Tests that waited for the end.** The Render View no longer "ends": the
  tests wait until it is not rendering (every sample in), and count builds
  (`Picture::builds`) to check that a camera move builds nothing.

**16.8b — The Render Queue**

*Problems and solutions:*
- **Loading must not stop the interface.** A job's document is read, its
  take applied and its pictures decoded on a loader thread; the editor only
  receives the ready document and starts an ordinary render with it, so the
  job shows in the Picture Viewer like any render and is saved by the same
  code.
- **Two takes, one file name.** Skipping frames whose file exists would
  have made the second of two takes saving to the same file render nothing.
  Only a Stopped job skips them (it is continuing); a Ready one renders its
  whole range.
- **Numbering when continuing.** A stopped animation with one frame left
  must still name it `shot0003.png`: whether names carry numbers is decided
  from the whole range, not from the frames left.
- **One render at a time.** Renders has one worker; the queue starts a job
  only when it is free, Shift+R says the queue is rendering, and Start says
  a Picture Viewer render runs.
- **A newline in a translation.** The script that adds Greek wrote a
  message's `\n` as a real line break, which broke the table; fixed by
  hand, and the next texts with escapes go in as raw strings.

**16.8a — The render region**

*Problems and solutions:*
- **Split again.** 16.8 (the Render Queue and the render region) is built
  as 16.8a (the region) and 16.8b (the queue): they share nothing but the
  renders.
- **Hashable fractions.** Render settings are compared and hashed, so the
  region is kept in ten-thousandths of the picture (0.4 pixel at 4K), not
  as floats; a region that rounds to no area is none.
- **The same pixels as a whole render.** Inside the region every pixel is
  sampled exactly as in a render of the whole picture (its random numbers
  depend only on the pixel and the sample); a test checks it pixel for
  pixel. With adaptive sampling only the samples match at the region's
  edge, where a pixel's neighbours outside count as clean.
- **Before the gizmo.** A region drawn over the selected object would have
  moved it; the region's drag is tried first, like a deformer's handle.
- **No shortcut yet.** The plan named Alt+R; the reference names no key for
  the region, so none is bound (the spec says so).
- **"▸" in a label.** The built-in font has no "▸"; the Output page's hint
  uses "›" like the rest of the interface.

**16.7b — The denoiser**

*Problems and solutions:*
- **A test scene with no noise to remove.** The first checker floor was lit
  by the Sky's sun, which shadow rays sample cleanly; what differed from
  the reference was the 4 samples' coarse anti-aliasing at the squares'
  edges, which no denoiser should touch. The tests now use an overcast sky
  (no sun) with the cube hiding part of it, and judge edges and the rest
  apart.
- **Dark squares stayed noisy.** The noise was measured on the picture's
  brightness but the filter compares light divided by the surface colour,
  which on a dark square is ~50 times larger: every neighbour looked too
  different and got no weight. The noise is now divided by the surface
  colour too (squared).
- **Passes must still add up.** The weights come from the picture alone and
  are applied to every lighting and group pass, each divided and multiplied
  by the same colour: a linear filter, so the passes' sum is the filtered
  picture (a test checks it to 1e-3).
- **Worse than no denoiser, on the demo.** The budget showed the clean
  demo scene with more error after denoising. A map of the differences
  pointed at the small folded plane: seen from both sides within a pixel,
  its averaged normal was short, so even the pixel itself got almost no
  weight (its cosine to the 64th power) and came out black. Normals are now
  compared by direction only, and a pixel always counts for itself. Edge
  pixels are also divided by their coverage, so a half-covered pixel
  filters like its neighbours and keeps its soft edge.
- **The background is not noise.** A Sky or a panorama seen directly would
  have been blurred five times over; pixels that met nothing are left as
  they are and never mixed with surfaces.

**16.7a — Adaptive sampling and the surface-area BVH**

*Problems and solutions:*
- **Split in two again.** 16.7 (adaptive sampling, the denoiser, a faster
  hierarchy) is built as 16.7a (sampling and the hierarchy) and 16.7b (the
  denoiser).
- **The same picture however it is cut.** The Picture Viewer asks for 1,
  1, 2, 4 … samples at a time, a plain render for all at once. Which pixels
  go on is decided only at fixed sample counts (Minimum Samples, then half
  as many again each time), never at the caller's, and a pixel's samples
  keep their numbers, so its random numbers are the same as in a render
  without adaptive sampling. A test cuts a render five ways and runs it on
  one thread: identical.
- **A float in hashable settings.** Render settings are compared and
  hashed (a Render View is dropped when they change); the threshold is kept
  as whole thousandths (`NoiseThreshold`), which is also all the field
  shows.
- **Old documents must not change.** A file without the new fields reads
  as Adaptive off; only File ▸ New and the start-up document get
  `RenderSettings::for_new_documents` (Adaptive on, 128 samples).
- **Stopped by luck.** A pixel's own estimate (the difference of two
  half averages) is noisy too: with each pixel judged on its own and its
  neighbours', the map of samples was salt and pepper. The estimate is now
  averaged over 3 × 3 pixels before the neighbourhood test, and the map
  shows areas.
- **Edges on pixel borders.** The first test looked for extra samples on a
  cube's edge that fell exactly between two pixels, so neither was noisy;
  the test view is now 64 pixels wide.
- **Two builds, two answers.** Rays through a polygon's corner found the
  same face at distances one ulp apart depending on the build, because a
  box whose entry was rounded past the best hit was skipped, or its slab
  test came out an ulp the wrong way round. Box tests now allow a relative
  1e-5 of slack, ties go to the lower polygon, and a test casts rays
  through every corner of the test shapes in both builds.
- **Measured, not guessed.** The surface-area build makes renders 23 – 43 %
  faster but takes twice as long for a million triangles; picking, which
  builds on first use, keeps the median build.

**16.6 — Render passes**

*Problems and solutions:*
- **Passes must not change the picture.** Splitting direct light into its
  diffuse and glossy shares needs the diffuse term on its own; it is worked
  out only when a pass wants it, from the same numbers as the total, which
  stays computed exactly as before. A test renders a scene with every kind
  of path with and without passes and compares the pixels bit for bit.
- **Do the passes add up?** Each contribution is put in one category at
  the moment it is added — by the depth it arrives at and the kind of the
  first bounce (matte, glossy, through glass) — so nothing is counted twice
  or lost. A test with glass, a clear-coated cube, a glowing panel, a Sky
  and a light in a group checks that the seven lighting passes, and the
  group passes, each sum to the picture.
- **IDs cannot be averaged.** Averaging object numbers at an edge invents
  a third object. Each pixel keeps a running majority vote (a leader and its
  margin, two floats): the result is the ID more than half the samples met,
  whenever there is one, and costs nothing per sample.
- **Memory only for what is asked.** Every pass would be ~30 floats per
  pixel; the layout holds only the chosen passes, laid out once per render,
  and a render without passes allocates nothing extra.
- **An EXR reader's order.** OpenEXR wants channels sorted by name; the
  picture's `R G B A` sort among `Depth.Z` and the rest, and the writer
  sorts them all (the `exr` crate reads the file back in a test).
- **Clones and IDs.** Clones have no node of their own; they take their
  Cloner's ID, which is also what selecting one in the viewport picks.
- **The Picture Viewer redrew too often.** Each finished frame bumped the
  picture's version even with no passes, re-uploading the texture once
  more; it now changes only when the passes do.

**16.5 — Lens and shutter**

*Problems and solutions:*
- **Nothing else may change.** Depth of field and motion blur each need
  random numbers per camera sample; drawing them always would have changed
  every picture (and the reference tests). They are drawn only when a lens
  is set or something moves, and the five earlier reference pictures still
  match exactly.
- **Moving triangles in a still hierarchy.** Rebuilding the BVH per sample
  is out of the question. Each triangle's box now covers it at every moment
  of the shutter, and the ray cast reads points through a function, blended
  between the two moments around the sample's time; still renders use the
  same code with the stored points.
- **Moments that do not match.** A generator or Cloner may change its
  number of triangles during the shutter; such an object keeps the moment
  nearest the frame (the log says how many), and when the moments do not
  even have the same objects nothing blurs.
- **A test that measured noise.** The first smear test looked at a cube
  moving 100 cm across 36 cm pixels with 32 samples: the smear was 3 pixels
  and its ends were noise. The cube now moves 1000 cm per frame and the test
  measures the span at 128 samples.
- **Simulations between frames.** A simulation is cached per frame; a
  moment between two frames blends the two poses (positions straight,
  rotations along the shorter arc).
- **Thirty more places build a camera.** A script filled in the new fields
  from the compiler's errors, as in 16.4 (its first version wrote the wrong
  fields in two places, put right by hand).
- **Slower, or a slower machine?** The demo render measured 8 % slower than
  at 16.3; the 16.4 commit, measured again the same day, is just as slow, so
  the machine had changed, not the renderer.

**16.4 — Light linking and groups**

*Problems and solutions:*
- **Where the links live.** `LightDetails` and `EvaluatedLight` are plain
  copyable values read every frame; a list of objects in them would have
  made every evaluation allocate. The list and the group name went beside
  them on `ObjectKind::Light`, and evaluation turns them into numbers: a
  bit per linked light and a 64-bit mask per object, filled without
  allocating (the steady-frame test now holds a linked light).
- **Thirty-seven places build a light.** Adding two fields to the variant
  broke every literal and every exhaustive pattern across the crates; a
  script read the compiler's errors and filled in the defaults (or `..` for
  patterns), round after round, and the few kinds it must not touch (a
  Sky, an Environment) were fixed by hand.
- **No room for a mask on the GPU.** Instances already use the 12 vertex
  attributes WebGPU allows. The three columns of the normal matrix are
  padded to four, so the mask rides in their `w`s, as three whole numbers
  of 24 bits (exact in a float, whatever the GPU does with odd bit
  patterns); a test packs and unpacks a mask.
- **Shadows that should not be.** An object a light skips must cast no
  shadow of it: in renders a shadow ray passes such objects as it passes
  cut-outs; in the viewport the shadow pass drops them, its face uniform
  carrying the key light's bit.
- **Light seen after a bounce.** A visible area light met by a bounce from
  an object it does not light would still have lit it; the path now
  remembers the triangle it left.
- **Merge lost references.** Merging rewrote Target tags and a Cloner's
  object, but only when it noticed them: a Cloner with effectors only, a
  Material tag's camera, and now a light's links were missed, and an
  Environment kept the merged file's texture id. One function says whether
  an object refers to others, and textures are remapped for Environments.
- **"Include" with nothing listed** lights nothing, as the words say; the
  default (Exclude, empty) lights everything and needs no bit.

---

## Phase 18 — Fields and motion graphics 2 (2026-11-29 – 2026-12-01)

| Step | What was built | Tests |
|------|----------------|-------|
| — | Phase 18 planned in detail (`docs/IMPLEMENTATION_PLAN.md`): fields (shapes, sources, layers and blending) for effectors, deformers and vertex maps; Vertex Map and Clone Selection tags; the Cloner's Along Spline, On Surface and Honeycomb; nine effectors; Matrix, Text Clones, Fracture, Trails; Point Offsets; the history cache; `.g4d` v7; decisions D46 – D51, risks R10 – R11 | 1057 |
| 18.1 | Eleven specs (the format version 7, field basics, field sources, the Vertex Map, Point Offsets, the Cloner 2, the effectors 2, Matrix and Text Clones, Fracture, the history cache with Delay and Decay, Trails), written from the reference's pages that load (fields, field layers and blending, remapping, the Random and Formula fields, the Push Apart, Delay, Inheritance, Formula, Step and Time effectors, the Vertex Map tag, the Tracer, Fracture, Text and Matrix objects); the names reviewed (R8: Picture, Look At, Spacing, Along Spline, Copy From, Text Clones, Clone Selection, Trails); `.g4d` version 7 written (version 6's module moved to `v7.rs`; `v6.rs` now only lists what version 7 adds; versions 3 – 6 upgraded one at a time); `FILE_FORMAT.md` for version 7, golden `demo_v7.g4d` / `full_v7.g4d`, the version 6 fixtures frozen and checked to read exactly as before, the property tests relabel documents as version 6 too; the motion-graphics budget measured (`grid4d-eval` example `motion_budget`, `docs/performance.md`) and targets set for field lists on clones, deformers and vertex maps | 1061 |
| 18.2 | The fields core. `grid4d_geom::noise` (the Displace deformer's value noise moved unchanged, a gradient noise on a permutation table), `grid4d_geom::formula` (our expression language: lexed, parsed and checked against its user's variables once, compiled to a stack program; errors with their column and a translatable message; non-finite steps give 0; fuzz target `formula`) and `grid4d_geom::field` (seven shapes with one Size, Fade and Interpolation; Random, Noise and Formula sources; `Remap`; modifiers Solid, Clamp, Remap, Quantize, Invert; eight blend modes with opacity; field lists generic over their reference type; batched `sample` with caller-owned buffers). Field objects (`ObjectKind::Field`, ten kinds in `ObjectKindTag::FIELDS`) drawn as outlines, picked, filtered (Filter ▸ Field); effectors now hold a field list in place of their falloff (`Falloff::to_fields` exact); evaluation resolves each list at the frame and samples it once per Cloner for all clones; fields that read the time keep the scene animated; the frame rate reaches evaluation (`set_fps`, renders through `Look`). Create ▸ Field (added to selected effectors' lists), the Fields tab (layers, blending, opacity, order, Add Field / Add Modifier, the selected layer's settings), Show Values (clones coloured by the value). `.g4d` v7: kind `field`, effectors' `fields`; a v6 falloff converted by `v6.rs`. Golden v7 fixtures, a property test, 77 Greek texts; the steady-frame test plays 10 000 clones under three four-layer lists without allocating; the budget re-measured | 1083 |
| 18.3a – b | Fields on deformers and Vertex Maps. A deformer's field list on its node (`NodeData::fields`; the Fields tab for deformers, Create ▸ Field adding to selected deformers): each `Link` mixes its points `p + (deformed − p) × value`, sampled before that deformer; resolved lists kept while unchanged (`deform::Weightings`); fields that read the time keep the scene animated (the frame rate now travels in `grid4d_eval::Pictures`). The **Picture** field (Flat, Cylindrical, Spherical; size, tiling, offset; its texture on the field object, `ObjectKind::Field { field, texture }`; grey pictures shared with the Displace deformer's). The **Vertex Map** tag (stored weights or made by fields; several per object, by name; `TagKind::repeats`): a `Map` layer in a field list takes the deformed object's map (`Weighting::with_maps`; a field-made map as a nested list in the object's space; missing: 1); weights carried through rebuilding operations; Mesh ▸ Vertex Map (Select by Weight, Weights from Selection, Invert, Clear). `.g4d` v7: an object's `fields`, the field type `picture` and a field's `texture`, the tag `vertex_map`, the layer `map` (`Place::Object` in the upgrade); golden fixtures, property test, random-command cases, 22 Greek texts | 1088 |
| 18.3c | Point Offsets: `ObjectKind::PointOffsets` (strength, an offset per point in the object's space), applied by its link where it stands in the chain; under one, component modes show and pick the deformed mesh (`EvaluatedScene::polygon`); the gizmo and Tweak write the moves as offsets of the deformer (`PointEdit::offsets`, `written`: the undo step is the deformer's), the mesh untouched; its Object tab (Strength, Moved Points, Reset Offsets); `.g4d` v7 kind `point_offsets`; golden fixtures, 6 Greek texts | 1090 |
| 18.4 | The Cloner 2. `grid4d_geom::cloner`: **Along Spline** (Count by the curve's parameter, Even by length, Step every so many cm; Start / End, an animatable Path Offset wrapping round closed curves, Align with Y up and the frame carried where the curve runs vertically), **Honeycomb** (columns × rows over width × height, every other row or column shifted, Circle form), Object mode's **Surface** distribution (Count points by area, by seed); `placements` gives every clone a UV (its place in the layout; the surface's UVs in Object mode). Evaluation keeps per-clone UVs, weights and visibility in reused buffers; the spline comes from the evaluated curve cache; effectors gain **Weight** and **Visibility** (Hide / Show past 50 %), hidden clones make no instances (so nothing draws, picks, renders, bakes or simulates them); a Formula field reads `u`, `v`. The **Clone Selection** tag (named, several per Cloner): selected in Model mode, clicks and Rectangle Selection pick clones (`grid4d_render::pick_clone`, one `SelectClones` step each), rings mark them; an effector's map layer is a Clone Selection layer (1 on its clones). `.g4d` v7 layouts, distribution, tag, effector fields (v6: refused / dropped); golden fixtures, a property test, random-command case, 20 Greek texts, the manual's §15.1, §15.4 and new §15.6 (with a picture in §15.1) | 1098 |
| 18.5 | The effectors 2. One new kind, `ObjectKind::Effector { effector, fields, effect: EffectorType }`, for nine effectors with the Plain effector's shared settings: **Picture** (a texture's channel at each clone's UV or flat under the effector scales the change; its colours colour the clones — `GreyPicture` now keeps colours), **Formula** (a formula layer multiplying the field list), **Step** (a curve from the first clone to the last), **Time** (the change times the seconds; keeps the scene animated), **Look At** (turns clones' Z towards a target or the effector, Y up, blended by the amount), **Spacing** (`grid4d_geom::spacing`: push apart in passes, shrink, or hide, over a neighbour grid of cells sorted by key — no allocation once grown, deterministic), **Volume** (inside or outside a linked mesh by ray parity), **Along Spline** (by index or by the field value, aligned), **Copy From** (another Cloner's final clones, offset and wrapping, placement and colour; Cloners now built deepest first, then in Object Manager order). Their rows, icons, toolbar buttons and tooltips; `.g4d` v7 kinds `*_effector` (links by index before their field objects; refused in v6); golden fixtures, a property test, a hand-computed evaluation test, random-command case, 34 Greek texts, the manual's §15.7 | 1102 |
| 18.6 | Matrix and Text Clones. `ObjectKind::Matrix` (a Cloner's layout and effector list without shapes; Show Axes / Points / None, Size) built before Cloners each evaluation; its placements (with colour, UV, visibility) serve a Cloner's Object mode (`cloner::Input::Placements`) and Copy From, drawn over the view (`paint_matrices`), framed by their extent. `ObjectKind::TextClones` (a Text's and an Extrude's settings, Clones are Letters / Words / Lines / All): `grid4d_text::text_letters` gives each letter's contours, word and line; the pieces are extruded about the bottom centre of their outline, cached per object until the settings change, drawn and picked as its clones under its effectors. Make Editable / Current State: a Null of Nulls (Matrix), a Null of polygon pieces (Text Clones). `.g4d` v7 kinds `matrix`, `text_clones` (refused in v6); golden fixtures, a property test, evaluation and Make Editable tests, random-command case, 9 Greek texts, the manual's §15.8 | 1108 |
| 18.7 | Fracture. `grid4d_geom::fracture`: connected parts (faces sharing a point), random centres, Voronoi cells (a box clipped by every bisector, shrunk by the gap, welded closed), `cut` through the exact Boolean's Intersect with the face origins splitting outer and inner faces (inner faces box-mapped), `volume`. `ObjectKind::Fracture` (Children / Connected Parts / Cells; Random or Object's Points centres; Gap; Inner Material; Select Inner Faces; effectors): its children gathered apart and hidden, the pieces cut once per inputs and kept with the Text Clones' pieces, drawn as clones (outer part, inner part in the inner material's colour and surface), under effectors, bodies with a Rigid Body tag. Make Editable: one polygon object per piece, inner faces selected. `.g4d` v7 kind `fracture` (refused in v6); golden fixtures, property test, the slab's 100 cells keep its volume to 0.01 %, garbage never panics, evaluation and Make Editable tests, random-command case, 10 Greek texts, the manual's §15.9 | 1115 |
| 18.8 | Time-dependent results. `grid4d_geom::follow` (Blend, Average, Spring with fixed sub-steps); field modifiers Delay and Decay that remember their values (`ResolvedSource::Memory`, `Scratch::memories`). `grid4d_eval::History` / `HistoryFrame` (frames from the start, stepped by evaluating each with the frame before; `needs_history`); `EvaluatedScene::{set_history, recorded}`. The **Delay** effector (`EffectorType::Delay`, last in the list: clones follow their target late or spring after it; which parts by its switches). **Trails** (`ObjectKind::Trails`: Paths over the recorded frames, the last N, every Step; Connect through clones now; Smooth), drawn and picked as a curve, made editable into a spline. `ui::history_cache::HistoryCache` in editor state, advanced by the viewport within 8 ms a refresh, dropped on any change; renders, Make Editable and Current State step their own. `.g4d` v7 kinds `delay_effector`, `trails`, modifier types `delay`, `decay` (refused in v6); golden fixtures, a property test, history, cache and evaluation tests, random-command case, 16 Greek texts, the manual's §15.10 | 1119 |
| 18.9 | Phase 18's acceptance as an integration test (`crates/ui/tests/acceptance_18.rs`: every 1.x file opens; Text Clones lifted letter by letter by a Plain effector's Linear field with a springy Delay; spheres along a circle kept apart and waved by a formula; a slab fractured into cells pushed by a Sphere field, with a Rigid Body tag and Trails of its pieces; a Bend limited by a Noise field's Vertex Map; a Matrix grid a second Cloner fills; frame 30 the same scrubbed and stepped; every step undone and redone; saved as v7 and reopened the same; rendered at frame 10). The manual's picture of §15.7 – §15.10 (`mograph-motion-2.png`, the walkthrough's `motion_graphics_2_picture`); the effectors share one toolbar button (eleven no longer fit the bar). The budget re-measured (`performance.md` ▸ Step 18.9). Release 1.4.0 prepared: the workspace version 1.4.0, the changelog's `[1.4.0]` section, `.g4d` version 7 frozen (`FILE_FORMAT.md`, `v7.rs`, `lib.rs`, the golden test's notes, the v7 spec), the README's and the itch.io page's features, the release spec's version list; `cargo deny` clean, the licence list unchanged | 1120 |

**18.1 — Specs, the format version 7, the motion-graphics budget**

*Problems and solutions:*
- **The fourth move of the format, now routine.** Version 6's module
  became `v7.rs` as in 15.1, 16.1 and 17.1; since 17.1 the upgrade
  mechanism is shared (`upgrade.rs`), so the new `v6.rs` is only its two
  (still empty) lists and an `upgrade` function, and `lib.rs` gains one
  more step in the chain. Two tests inside the moved module relabelled
  `"version": 6` to older versions; they now start from 7 and also check
  that the same document labelled 6 reads the same.
- **A frozen number in a test.** Phase 17's acceptance test asserted the
  format version equals 6; it now asserts at least 6 (in a `const` block,
  so clippy does not call it a constant assertion).
- **The reference's manual is a script.** Its pages render only in a
  browser, and fetching them returned an empty shell; the in-app browser
  loaded the manual's table of contents and the pages by their resource
  names (`FLINEAR`, `OEPUSHAPART`, …), and their main text was read there.
  The pages for the Cloner's modes, the selection tag, the cell fracture
  and the correction deformer were not found; those specs say so and
  describe the features by what they do, with options of our own.
- **Names.** Plain words stay where they name the general idea (Field,
  Noise, Formula, Step, Time, Volume, Delay, Decay, Matrix, Fracture,
  Honeycomb, Vertex Map); the reference's own names are replaced —
  Picture (Shader), Look At (Target), Spacing (Push Apart), Along Spline
  (Spline), Copy From (Inheritance), Text Clones, Clone Selection, Trails
  (Tracer).
- **What to measure before fields exist.** A playing scene whose Cloner
  does not move does no work at all (evaluation is skipped for an
  unchanged revision and frame), so the first "no effector" line read
  0 ms; the Cloner itself now moves, so every line builds its 10 000 clones
  every frame (0.9 ms; each effector adds about 0.1 ms). The floors under
  the field lists are done by hand with the same batching the specs ask
  for: four layers on 10 000 points 0.17 ms, a sphere field weighting a
  Bend on 100 000 points 0.3 ms beside the Bend's own 5.8 ms. The targets
  follow from them.


**18.2 — The fields core**

*Problems and solutions:*
- **A 1.3 falloff, exactly.** The spec's Inner Offset and a Radius per shape
  would have made the old falloffs' weights come out a rounding away from
  1.3's (`1 − (1 − soft)` is not always `soft`). Shapes keep one Size vector
  (the old falloff's ellipsoid and box) and a **Fade** from the edge, the old
  Soft Edge's meaning, so the converted list computes the same operations in
  the same order: a test compares every shape and soft edge with the old
  weight bit for bit, and a default remap and a single Normal layer at full
  opacity change nothing exactly (opacity 1 takes the layer's value, not
  `b + (v − b)`). The spec says so.
- **References in pure geometry.** A field list names field objects, but
  `grid4d-geom` knows no `NodeId`: the list, its layers and their source are
  generic over the reference type, the scene's aliases use `NodeId`, and the
  file format keeps them as object indices (`link_objects`, as for light
  links; a layer naming a deleted object is left out).
- **Batches across effectors.** Effectors apply in order, each to the
  clones the one before moved, so a whole list cannot be sampled for all
  effectors at once. Clones are now placed first, then each effector samples
  its list for all of them and applies itself: the same operations in the
  same order as before, one batch per effector, buffers kept in `Cloning`.
- **No allocation per frame.** A resolved layer owns a copy of its field;
  a formula's program and a remap curve are shared (`Arc`), so copying a
  field allocates nothing, and the steady-frame test now plays 10 000 clones
  under three four-layer lists (one a moving field object, one a moving
  noise, one a formula of the time) without a single allocation. The
  effector's drawn outline compares a fixed array of its inline shapes, not
  its list.
- **Time without a document.** Evaluation knew frames, not seconds; a
  moving noise or a formula of `t` needs the frame rate. `set_fps` is called
  where a document is at hand, and renders carry the rate in their `Look`.
  A field that reads the time marks the scene animated, so it is evaluated
  every frame even without keys.
- **Translating messages made in geometry.** Formula errors are made in
  `grid4d-geom`, which the translation test does not scan for texts; their
  messages are keys with placeholders (`ERROR_KEYS`), the Attribute Manager
  lists them for translation, and a test keeps the two lists equal.
- **The budget's four-layer target missed.** Three effectors with four
  layers each take 4.80 – 4.91 ms against the 3 ms set in 18.1, whose floor
  used a one-octave hash noise: a three-octave gradient noise is two thirds
  of a list's sampling. The noise now reads a permutation table (0.81 →
  0.63 ms per 10 000 points) and identity remaps are skipped (shapes 0.14 →
  0.08 ms); the frame still fits 60 fps, and `performance.md` says what is
  left.
- **A script and a heredoc.** Large edits went through Python scripts written
  to files: two `bash` heredocs full of backticks failed to parse halfway.


**18.3a – b — Fields on deformers, the Picture field, Vertex Maps**

*Problems and solutions:*
- **Where a deformer's list lives.** Eleven built-in deformers and plugin
  ones would each have needed a field list in their kind; the list sits on
  the node instead (`NodeData::fields`), used only when the object is a
  deformer, so plugin deformers are weighted with no change to the plugin
  API. The Fields tab edits the effector's list in its kind (keyed sizes)
  or the deformer's on its node.
- **A texture in pure geometry.** A Picture field needs a texture, which
  `grid4d-geom` cannot name: the field object carries the link
  (`ObjectKind::Field { field, texture }`) and evaluation hands the field
  its grey picture when it resolves the list, the same pictures the
  Displace deformer reads.
- **Time without a document, again.** Generator inputs build their
  deformer chains far from the `EvaluatedScene` that knows the frame rate;
  the rate now travels with the pictures the editor hands evaluation
  (`Pictures::fps`, set by `set_fps`, kept when the pictures change, left
  out of their comparison so it never forces a rebuild).
- **A Vertex Map is a layer.** A separate "restrict to a map" link would
  have been one more thing on every deformer; as a field-list layer naming
  a map, a map blends with fields like any layer. The deformer's list is
  resolved once; its map layers are noted by place and filled per object
  when its chain is made, from that object's own tags.
- **Weights through modelling.** Rebuilding operations already record each
  point's origin; stored weights are moved through it in `rebuilt_data`
  beside selections and seams, so Delete, Melt, Weld, cuts and Bevel keep
  them; append-only tools keep indices, and new points read 0.
- **Weights in JSON.** Stored weights are a JSON array for now, not a
  binary entry: simpler while version 7 grows, written down in the spec to
  revisit before 1.4 freezes the format.
- **The budget.** A Bend on 99 906 points weighted by a two-layer list (a
  Sphere field object, a linear ramp) takes 9.2 – 9.4 ms a frame while the
  Bend moves, beside 5.8 ms unweighted: just over the 1.5 × target set in
  18.1 (the sampling of 100 000 points and the mix).
- **Scratch files gone.** Another process cleared the session's scratch
  folder halfway; the helper scripts moved to the (ignored) `target/`.


**18.3c — Point Offsets**

*Problems and solutions:*
- **Editing points that are not the mesh's.** Component modes, the gizmo
  and Tweak all read a polygon object's own mesh. Under a Point Offsets
  deformer, evaluation hands component modes the deformed mesh instead (the
  same points and faces, so selections still index it); the gizmo's
  geometry takes that mesh for its centre, and a point edit made there
  writes offsets: the shown point's move, divided by the strength, added to
  the offset it had when the drag began.
- **One undo step on another node.** A drag recorded the dragged node's
  data; it now records the node it writes (`PointEdit::written`), so undo
  restores the deformer's offsets and leaves the mesh alone.
- **Deferred:** the Deformed space (offsets turning with the surface) and
  carrying offsets through rebuilding operations; the spec says so.

**18.4 — The Cloner 2**

*Problems and solutions:*
- **A spline without allocating.** Along Spline reads the evaluated
  scene's cached curve of the linked spline (the one the viewport draws),
  taken into the Cloner's space into a reused buffer; only a spline that is
  not shown (inside a Cloner, say) is sampled afresh.
- **Restricting effectors without a new link.** Rather than a Selection
  field on every effector, a Clone Selection is a layer of the effector's
  field list (the Vertex Map layer of 18.3, read from the Cloner's tags):
  it blends with fields and needed no new file field. The tag keeps its
  set shared (`Arc<BitSet>`), so resolving the layer copies nothing.
- **Hidden clones everywhere at once.** Hidden clones simply make no
  instances: the viewport, picking, the path tracer, Make Editable, export
  and the simulation all read instances, so none needed a change. Clones
  keep their numbers, so selections and random values stay put.
- **Surface's settings survive a mode change.** The scattering's Count and
  Seed are saved whenever they differ from their defaults, not only while
  Surface is chosen (found by the property test).
- **Mode names the Greek test could not see.** The Mode menu's labels came
  from a table, which the translation scanner does not read; `Layout::label`
  now names each mode in a `match`, and a test keeps the table equal.
- **Kept for later:** weight and UV reach effectors that read them with
  18.5 (Copy From, the Picture effector); the Picture field still projects
  by position; Count follows the sampled curve's points, not the spline's
  exact parameter.

**18.5 — The effectors 2**

*Problems and solutions:*
- **Nine kinds without nine times the matches.** One object kind holds an
  `EffectorType` (its own settings and link), so every place that treats
  effectors alike needed one more pattern; nine `ObjectKindTag`s keep menus,
  icons and the file's types apart. Plain and Random stayed as they were.
- **A formula without new sampling code.** The Formula effector adds its
  formula as one more layer of its own field list (Multiply; alone, the
  value), so it reads the same variables as a Formula field.
- **Neighbours without a hash map.** Spacing sorts the clones' numbers by
  cell key once per pass and finds the 27 cells round a clone by binary
  search: nothing is allocated once the buffers have grown, and the order —
  so the result — depends only on the input.
- **Copying from a Cloner not built yet.** Cloners were built deepest first
  in an unspecified order; they now go deepest first, then in the Object
  Manager's order, and each one's final clones are kept for Copy From
  effectors of the Cloners after it.
- **A link in a file before its field objects.** An effector's link and its
  field objects are both objects by index; the link (when there is one) is
  written first, and a null id marks it while the file is read until the
  objects exist.
- **Picture colours.** The grey pictures the editor makes for Displace and
  the Picture field now keep the colours beside the brightness (same size),
  so the Picture effector colours clones without another picture cache.
- **Kept for later:** Look At's line to its target and the links' outlines;
  the budget with the new effectors; Look At with no target looks at the
  effector, as evaluation knows no camera.

**18.6 — Matrix and Text Clones**

*Problems and solutions:*
- **One build loop for three kinds.** Matrices and Text Clones join the
  Cloners' loop: each lays out placements (a layout, or its pieces'
  pivots), runs its effectors the same way, then makes instances (a
  Cloner's children, a Text Clones' pieces) or none (a Matrix). Matrices
  go first, so a Cloner or Copy From built after reads their placements.
- **Which contours make a letter.** The text outline was one spline; the
  layout now notes each letter's contours with its word and line
  (`text_letters`), so pieces group letters without measuring outlines.
- **Pieces that stay put.** A piece is extruded about the bottom centre of
  its outline and placed there, so effectors scale and turn letters about
  their own foot; the meshes are made once per settings and kept, and
  only the placements change from frame to frame.
- **A Text and an Extrude inside one object, in the file.** Text Clones
  store their text and extrusion as nested `text` and `extrude` kinds,
  reusing those kinds' reading, checks and defaults.
- **Kept for later:** picking a Matrix by its axes in the view; naming
  baked pieces by their letters.

**18.7 — Fracture**

*Problems and solutions:*
- **Cells without a geometry library.** A cell is a box clipped by the
  bisector plane of its centre and every other centre (polygons clipped,
  the cut's points closed into a cap sorted round their centre), its points
  welded so the Boolean sees a closed solid; a gap moves every bisector
  back by half of it.
- **Which faces are inside.** The exact Boolean already records where each
  face of its result came from; faces from the cell are the inner ones, so
  a piece splits into outer and inner meshes with no geometric test.
- **One cache for two kinds of pieces.** The Text Clones' cache became a
  piece cache keyed by what the pieces came from (a text's settings, or a
  Fracture's settings, gathered children and centres), so moving a Fracture
  or animating its effectors never cuts again.
- **A material for the inside.** Pieces are drawn as clones; a piece's inner
  faces are a second part of the same clone drawn in the Inner Material's
  colour and surface. Make Editable joins the two and selects the inner
  faces.
- **Kept for later:** R9's fallback while cutting, the inner faces' pictures
  and their material after Make Editable, an end-to-end Dynamics test.

**18.8 — The history: Delay, Decay, Trails**

*Problems and solutions:*
- **One frame from the one before.** An evaluation reads what the frame
  before recorded (a Delay effector's clones, a layer's values, Trails'
  positions) and records its own; a `History` is the list of those records,
  stepped by evaluating each frame in turn with a scratch evaluation. The
  same frames always give the same result, so the editor's cache, a render
  and Make Editable each step their own and agree.
- **Remembering layers in a stateless sampler.** Field sampling is a pure
  function; a Delay or Decay layer becomes a `Memory` source carrying its
  values of the frame before, and the sampler hands its new values back in
  its scratch buffers for the record.
- **Trails need the clones.** They are made in a pass after the clones are
  built, so generators (built earlier, during the walk) cannot take them
  live; Make Editable gives the spline instead (the spec says so).
- **A spring at an unknown rate.** An evaluation without the document's rate
  stepped one second per frame (the spring flew off in the first test); an
  unknown rate now counts as 30 frames a second.
- **Kept for later:** the status bar's progress while stepping, a quaternion
  spring for turns, remembering layers in deformers' lists, live Trails in
  generators.

**18.9 — Acceptance and release 1.4.0**

*Problems and solutions:*
- **A Bend that did nothing.** The acceptance's first Bend had its default
  strength of 0 (and bent the sheet's plane edge-on); it now bends half a
  turn in the sheet's plane, and the test checks that only the points the
  Vertex Map lets through move.
- **A toolbar that overflowed.** Eleven effectors after the generators no
  longer fit a 1600-pixel window (found in the walkthrough picture); they
  now share one button that lists them, like the splines.
- **Still open from Phase 18** (in the specs): the three four-layer lists'
  3 ms target, the history's progress in the status bar, live Trails in
  generators, remembering layers in deformers' lists, the inner faces'
  pictures, R9's fallback while a Fracture cuts.
- **Released.** Tag `v1.4.0` on 6f9d03d (2026-12-01): the Release workflow
  built the Windows, macOS and Linux packages, uploaded them to itch.io and
  made the draft GitHub release, all on the first run.

---

## Phase 19 — Sculpting and painting (2026-12-13 – 2026-12-16)

| Step | What was built | Tests |
|------|----------------|-------|
| Plan | `767f477` (2026-12-01) covers D52–D58, R12–R14 and nine steps for 1.5 | 1120 |
| 19.1 | Seven [behaviour specs](reference/README.md), names and modifier keys reviewed, the v8 writer and v7 upgrade with golden archives and property tests, chunked point data, a pressure probe and the [sculpting budget](performance.md#sculpting) | 1125 |
| 19.2 | Level-zero Sculpt tag in v8, four brushes, a live viewport session with a refitted BVH, incremental normals, GPU page updates and chunked undo | 1138 |
| 19.3 | `grid4d_geom::multires` levels with offsets in local frames, Edit / View / Render levels, sculpt layers, Subdivide / Remove Highest Level / Apply to Base / Bake Level to Object, the locked base, renders / export / Make Editable / Current State at the Render level, v8 levels and layers | 1153 |
| 19.4 | Review of 19.3, eight new brushes, rotating stamps, custom falloff, lazy strokes and accumulation, Brushes pane, named preferences presets, Sculpt layout and Greek UI | 1164 |
| 19.5 | `382ae63` Mask brush and filters, shared level masks in v8, selection and Vertex Map transfers, shaded preview, local mirror planes and front-face filtering | 1171 |
| 19.6 | `cb8fc75` Bake Sculpt Maps, tangent normals and signed heights on a worker, edge padding, linear 16-bit PNG and float EXR, linked or embedded textures and optional material assignment | 1182 |
| 19.7 | `8a21d89` Named RGBA tags, Paint and selection Fill, material colour in the viewport and tracer, glTF and OBJ colours, binary v8 entries and the v7 upgrade | 1193 |
| 19.8 | `4aeaa29` Weight painting, live deformer feedback, the field ramp, scripting, random command coverage and shared topology protection across Takes | 1201 |
| 19.9 | `v1.5.0` Guardian walkthrough and example, end-to-end sculpt and paint tests, native timing and the v8 freeze | 1205 |

**19.1 — Preparing for the first brush stroke**

- **Names and controls.** Use Sculpt, Draw, Clay, Crease, Mask, Paint,
  Vertex Colour and Vertex Map. The reference's Sculpt shortcuts confirm
  Ctrl for inversion and Shift for smoothing. Shift softens a mask.
- **Frozen documents.** The current DTOs moved to `v8.rs`. The two
  upgrade lists in `v7.rs` start empty. All nine entries across the demo
  and full archives match v7 after decompression apart from the two
  version numbers. During generation a reader test raced the first write
  of the demo archive. One test now writes, compares and loads it in order.
- **Loader checks.** The load target uses all 15 fixtures. The local
  Windows run also replayed 1,000 v7/v8 archives with changed JSON
  numbers. This was a stable Rust smoke test without coverage or sanitizers.
  The nightly Linux job runs the instrumented target.
- **Undo memory.** `Chunked<T>` snapshots share the chunk table and the
  data. A stroke changing three offsets across a boundary in a million
  points detaches two 48 KiB chunks and the table. The other 243 chunks
  stay shared. A second write to the same chunk reuses its storage.
- **Pressure.** The [probe](reference/sculpt-brushes.md#windows-pressure-check-r13)
  distinguishes reported contact force from fallback pressure. No pen was
  detected on the Windows machine. Record the real device and pressure
  range before closing R13.
- **Frame time.** The benchmark times the mesh edit, first pick, surface
  rebuild and actual viewport buffer uploads independently. Step 19.2
  needs local updates for all four operations.

**19.2 — The first live stroke (2026-12-13)**

- **Editing.** Mesh ▸ Sculpt works on editable polygons. Draw, Smooth,
  Inflate and Grab share the radius, falloff, spacing and pressure controls.
  A headless viewport test sends touch force with synthetic mouse events,
  checks that the brush applies once and verifies zero pressure. A separate
  stroke test compares document bytes before and after Esc, Undo and Redo.
- **History and files.** Release adds or updates the Sculpt tag in one
  command. The v8 fixture contains a displaced point. Tests reject a broken
  offset entry and a v7 file claiming the new tag. Generators receive the
  displaced shape. Component tools keep the base. Basic topology-changing
  rebuilds are blocked while the tag is present. The full lock and the
  commands to bake or apply a level belong to 19.3.
- **Live geometry.** Tests compare refitted picks and local corner normals
  with full rebuilds. Adjacent dirty pages share a buffer write. After
  warm-up all four brush paths passed the zero allocation check. The
  release snapshot shares connectivity and UVs. The GPU test verifies the
  buffer identity across the change of mesh ID.
- **Measurements.** Plane segments are capped at 1,000 per axis, so the
  [benchmark](performance.md#level-zero-draw-measurements-192) now checks
  the exact face count on a subdivided cube. Its vertex buffer exceeded
  the default device limit. The native app and test request up to 512 MiB
  when available. Dense dabs exceeded the 8 ms target. Continuous full
  viewport timing (R12) and a physical pen (R13) remain open.

**19.3 — Levels and layers (2026-12-14)**

- **One subdivision, two uses.** The Subdivision Surface's level step was
  split into edge sharpness, carried creases, point rules over a given
  topology and the face split, so `multires::Levels` reuses each level's
  topology and only reruns the point rules. A test keeps its levels equal
  to `subdivide_creased`, creases included.
- **Frames before moves.** The first reconstruction read each point's
  frame after earlier points had already moved, so detail drifted on
  curved parts. All frames of a level now come from the plain subdivided
  shape first, then the offsets are added. A rigid turn of the base turns
  the finest detail with it (test), and so does a change on level 1.
- **The locked base.** Rebuilding tools already refused a sculpted mesh
  silently. The rule now lives in the scene: `SetData` refuses a polygon
  object whose faces no longer fit its Sculpt tag
  (`SceneError::SculptedMesh`), and the commands that would change faces
  show an alert before doing anything, so the history stays unchanged
  (test). The tag stays a lock when switched off: its offsets are numbered
  by the points.
- **Which level where.** Evaluation keeps one cached mesh per sculpted
  object at the level its use asks for; the object being sculpted shows
  Edit with its frames, so a stroke at level 2 writes offsets in the right
  frames divided by the layer's strength. Export and Current State ask
  for Render through `EvaluatedScene::set_sculpt_level`. Generator inputs
  in an export still come at View: left for later, with animated layer
  strengths.
- **Files.** The v8 Sculpt tag gained optional levels (one entry per
  level, `null` when all zero), layers and the level choices; counts are
  computed from the base's connectivity before any entry is read. The full
  fixture holds two levels and a second layer at 40 %.
- **Memory.** The first full test run failed to link with "the paging
  file is too small"; it passed with `cargo test --workspace -j 4`.

**19.4 — Brush set and review of 19.3 (2026-12-14)**

- **Review of `7f2e917`.** A change to hard edges alone could leave a
  previous level in the cache. The key now includes hard edges as well
  as creases. Export, Current State and Make Editable pass the requested
  level through nested generator inputs before cache comparison. The
  scene also checks strength and level ranges and the base point count.
  Animation of layer strengths is still deferred.
- **Shapes.** Clay builds towards a plane. Layer limits height from the
  stroke's start. Flatten, Fill and Scrape share a local plane. Pinch
  and Crease pull across it. Erase works back towards the position
  without the active layer's contribution. A viewport test exercises
  a layer at 40% on level 1 and compares the other offsets and undo.
- **Stroke.** The lazy filter precedes spacing. Stamp coordinates follow
  pointer travel and sample the cached luminance of a texture. Custom
  falloff interpolates three interior values. Without accumulation each
  point remembers its strongest influence until release. The warm
  allocation test now exercises all twelve brushes.
- **Interface.** The Sculpt layout opens the Brushes pane and the tool's
  options. Named presets are shared with Preferences. A stamp is resolved
  by name and occurrence in the document. Missing pictures suspend the
  brush. The status bar shows edit level and point count. Mask status
  belongs to 19.5.
- **Verification.** Both the icon and the text exposed the same accessible
  name. The interface test selects the button by role and name, switches
  brushes, saves and reloads a preset and checks unchanged document bytes.

**19.5 — Masks and symmetry (2026-12-14)**

- **Protection.** One mask per level serves all layers. Ctrl removes
  protection and Shift blurs the previous values under the brush.
  Invert, Clear, Grow, Shrink, Blur and Sharpen live on the tag beside
  transfers to and from selections and stored Vertex Maps. A selection
  uses the 50% threshold. Maps preserve fractional weights.
- **Levels and storage.** Old points keep their indices. Complete chunks
  can be shared downwards and interpolation writes only changed values
  upwards. Version 8 adds optional binary masks. The v7 reader already
  rejects the whole Sculpt variant. The full v8 fixture includes masks
  and the property test varies their weights.
- **One gesture.** The BVH finds neighbours independently at each
  reflected centre. Overlapping copies split at the local planes and
  points on a seam receive one dab. The camera test uses the eye for
  perspective and a parallel direction for orthographic views.
- **Viewport.** A mask stroke changes corner shading pages without
  moving geometry. A separate GPU cache key keeps the preview out of
  normal draws. The status bar counts protected points during a stroke.
- **Verification.** Interpolation rounded one fifth to 0.19999999.
  The blur test now allows one floating-point epsilon. The viewport test
  checks a four-way mask stroke, Escape and byte-exact Undo and Redo.
  The geometry tests cover different slopes on the two sides of a mesh.
  All thirteen warm brushes pass the CPU allocation check. The complete
  workspace including doctests passed after regenerating the v8 fixture
  and rebuilding together.

**19.6 — Baking sculpt maps (2026-12-14)**

- **Projection.** The BVH used to report the polygon and distance alone.
  Its internal ray query now also returns the triangle and barycentric
  weights for interpolating the source's corner normals. At level zero
  the target shares the renderer's hard-edge splits and hidden faces.
  Padding grows into unused UV space and leaves missed rays neutral.
- **Output.** The worker checks cancellation while projecting and
  padding. A linked bake creates fresh files and removes them if the
  job fails, is cancelled or the object has changed. Accepted files
  stay on disk for Redo. PNG heights include midpoint and scale metadata.
  EXR stores signed centimetres.
- **Scene and UI.** Selecting a tag on the current object now switches
  the Attribute Manager from tool options to the tag. Connect Material
  copies the effective material, including inherited settings, and sets
  the Render level to the target. Textures, material and tag edits share
  one undo step.
- **Verification.** Tests compare a high-level slope render with its
  normal-mapped base, decode positive and negative heights in both
  formats, reopen the document and check byte-exact Undo and Redo.
  The interface test opens the dialog, selects both maps and cancels.
  A fully unoptimised run exceeded the time limits for Boolean rebuilds
  and several render tests. The full workspace passed with the geometry
  crate at its usual optimisation level 1 and other crates at level 0.

**19.7 — Vertex colours (2026-12-15)**

- **Painting.** Sculpt and Paint share the same mirrored point queries,
  pressure, spacing, stamp and falloff. The first sampled stroke creates
  a white layer on release. A zero-strength dab, cancellation or opening
  the tool leaves no tag. The active layer is explicit when several
  exist. Smooth reads the neighbours before any point changes.
- **Point order.** A UV seam can give one point several drawn corners.
  Evaluation supplies each corner with the same RGBA and follows the
  original corner order across hard edges. Subdivision preserves the
  original points, then averages edges and faces. A modelling rebuild
  carries colours by point origin. New points default to opaque white.
- **Materials and exchange.** A named layer tints the textured base
  colour by its alpha. The viewport fetches data from a storage buffer
  by vertex index. The tracer interpolates the same samples at the hit.
  glTF welding includes the colour so coincident points with different
  colours stay distinct. OBJ carries RGB. The full v8 fixture includes
  a colour layer and material link.
- **Verification.** A native viewport test on an NVIDIA GeForce RTX 3050
  Laptop GPU read the pixel at the triangle's quarter coordinates. Its
  sRGB value agreed with the tracer's linear result before lighting.
  The interface tests exercise the Brushes pane, cancellation, reload
  and Undo and Redo. File tests reject malformed binary entries and
  round-trip a painted cube through GLB and OBJ. A concurrent build
  replaced libraries needed by rustdoc. A separate workspace run passed
  including doctests, with geometry at optimisation level 1 and other
  crates at level 0.

**19.8 — Weight painting and scripting (2026-12-15)**

- **Weights.** Paint targets the selected Vertex Map or the only map
  on the object. Add and Subtract saturate, Replace interpolates and
  Smooth reads the previous neighbourhood. Fill uses the point selection
  or the full mesh. A zero-effect stroke leaves no new tag. Field-made
  maps remain read only. Stored weights share chunks across snapshots
  and keep the v7 representation in the v8 archive.
- **Live preview.** The viewport displays weights on the field ramp.
  A moving Bend changes the evaluated mesh during a stroke. Keeping
  the starting hit surface preserves the brush path until release.
  Each changed frame publishes the map. One inverse restores the whole
  stroke. The viewport test checks the shape while the button is down
  and again after Escape. A field-made map can read a stored input
  directly, without following cycles through other field-made maps.
- **Scripts and plugins.** Rhai reads Sculpt levels and layers, and
  gets or sets named point colours and weights. Command plugins and
  scripts that call them see the sculpted polygon at its View level.
- **Takes.** The expanded random command test found a switch that
  applied a 485-point Sculpt tag to a 487-point plane. Geometry is
  shared across Takes. The scene and UI now check the other Takes
  before changing topology. The random test checks that each Sculpt
  tag fits after every command, Undo and Redo.
- **Verification.** All 1,201 workspace tests passed with 30 ignored.
  The local test profile used optimisation level 1 for geometry and
  level 0 elsewhere. Clippy passed with warnings denied and the format
  check passed.

**19.9 — Guardian and Grid4D 1.5.0 (2026-12-16)**

- **Walkthrough.** The [illustrated chapter](manual.md#1117-sculpt-and-paint-a-creature)
  starts with [Guardian](examples/guardian.g4d), a 1,500-quad head
  with six UV islands. The native walkthrough test generates the file
  and the three views. Four subdivisions give 384,000 quads. The
  separate timing scene starts at 5,890 to reach 1,507,840.
- **Acceptance.** The editor test drives mirrored strokes, masked eyes,
  wrinkles following a coarse jaw edit and a scar layer at half strength.
  It bakes both maps at levels 0 and 1. At 80 × 80 and four samples,
  the mean absolute RGB difference between the level 4 render and
  baked level 1 was 0.56 on a 0–255 scale. It checks skin colour,
  weighted Bend, undo, redo and a byte-for-byte v8 round trip.
  The editor also opens all 15 fixtures from versions 1 to 8.
- **Budget.** The [native measurements](performance.md#release-measurements-199)
  reached 195.56, 58.56 and 25.44 fps with the same 200 px brush
  at increasing viewing distances. R12 stays open for the wide view.
  A warm stroke on a million quads made zero tracked CPU allocations.
  Guardian peaked at 516.38 MiB of working set. The separate 100-step
  history used 33.97 MiB.
- **Colours in Takes.** The release review found a document that would
  not save. Paint colours in a take, return to Main and cut the mesh.
  The take kept one colour per old point and the v8 writer refused it.
  Saving now fits such layers to the mesh, keeping the first points'
  colours, and a stroke starts from the fitted layer. An editor test
  covers the cut, the save and the reopened take.
- **Remaining checks.** Pressure used synthetic touch events. A real
  Windows pen was unavailable (R13). Animated layer strengths and the
  export of sculpted generator inputs at Render level remain deferred.
- **Release.** The 15 workspace packages move to 1.5.0. The v8 format
  and fixtures are frozen. The local workspace run used optimisation
  level 1 for geometry and 0 elsewhere. The native timing, patch and
  vertex colour checks used a release build.

**1.5.1 — Library security update (2026-12-16)**

- CI's advisory check failed after 1.5.0 was tagged. Three advisories
  against serde_json 1.0.154 had been published. One applies to Grid4D:
  a crafted glTF or older `.g4d` could overflow the stack while opening
  (RUSTSEC-2026-0650). serde_json moves to 1.0.157.
- serde, serde_core, serde_derive, owned_ttf_parser and pin-project-lite
  move off withdrawn versions. The licence list is regenerated.
- The first tagged build failed on Linux, so no package came out of it.
  owned_ttf_parser 0.25.3 made a field private that ab_glyph 0.2.32
  reads. Only Linux uses the pair (window decorations), so Windows
  checks could not show it. ab_glyph moves to 0.2.33.
- Push a dependency update to `main` and wait for CI on all three
  systems before tagging.
- Run `cargo deny check` to the end before tagging a release. The Release
  workflow does not wait for CI.

## Phase 20 — Animation and movies (from 2026-12-22)

The phases after 1.5 were put in a new order on 2026-12-22: what lets an
artist finish and share a film comes first, GPU rendering next, characters
after them ([plan](IMPLEMENTATION_PLAN.md)).

**20.1 — The plan and `.g4d` version 9 (2026-12-22)**

- `v9.rs` reads and writes. `v8.rs` lists what version 9 adds, dropped or
  refused in version 8 files. The v8 fixtures stay as 1.5 wrote them.
- The AV1 encoder was measured before choosing it. At 1280 × 720 on 16
  threads one tile took 0.8 to 2 s per frame, 16 tiles 0.17 to 0.34 s.
  Movies use up to 16 tiles at speed 8.

**20.2 — Movies (2026-12-22)**

- **Files.** `grid4d_io::MovieWriter` encodes AV1 with `rav1e` or JPEG with
  the `image` crate, and writes the MP4 and MOV boxes itself. The file has a
  temporary name until it is complete.
- **Renders.** The render's worker adds each frame and completes the movie
  when it ends. Stop and quit leave a file that plays. A new render of the
  same file waits for the stopped one.
- **Render Queue.** A job that cannot write its movie is an Error. As
  *Stopped* it would have been picked up again and again.
- **Level.** The encoder wrote level 31, "no limits", which a hardware
  decoder may refuse. The writer now names the level that fits the size and
  the frame rate.
- **Licences.** `rav1e` names `libfuzzer-sys` (NCSA) for its own fuzzing
  builds. `deny.toml` and `about.toml` allow it for that crate alone. The
  loader's fuzz target still builds with it.
- **Checked** with ffprobe and ffmpeg: size, frame count, duration, colours
  and level, decoded without a warning. The MP4 played in a Chromium browser.
  Not checked: hardware players, QuickTime and editing programs.

**20.3 — The dope sheet (2026-12-22)**

- **Pane.** `panels/dope_sheet.rs`: rows for all objects, each object and
  each track. They are listed again only when the scene, the selection
  or the folding changes, and only those in view are drawn.
- **Keys.** `keys.rs` has the operations both the drags and the commands use:
  `Retime` (move, copy, scale), `KeyClipboard` and `DopeOp`. Selected keys are
  a hash set. `Curve::scale_keys` scales the tangents too, and a negative
  factor mirrors them.
- **Shared frames.** The timeline and the Dope Sheet use one `TimeView`, so
  the timeline gained zoom and pan.
- **Clipboard.** egui sends no Paste event when the system clipboard has no
  text. Copying keys therefore writes a short line there as well.
- **Speed.** In a development build with 1,000 objects and 90,000 selected
  keys a frame takes 2.3 ms, 0.06 ms with none selected.
- **Not checked:** the pane by hand in the app window. The interface tests
  drive it with pointer events, and the pictures were rendered off screen.

**20.4 — Along Path (2026-12-22)**

- **The tag.** `Tag::AlongPath` puts its object on a spline at evaluation
  (`apply_paths`, after animation and before the Target tag). The document's
  transform never changes. `Param::PathPosition` is the first animatable
  number that belongs to a tag; deleting the tag deletes its track.
- **Direction.** `grid4d_geom::path` blends the directions of a sampled
  curve's pieces, so a camera does not turn in steps; corners over 45° stay.
- **Where an object shows.** The gizmo, the views' cameras, framing, export and
  Current State to Object read places from the document. They now ask the
  evaluated scene when a path moves the object or one above it.
- **Colliders.** The simulation moved animated colliders by the document's
  transforms, so one on a path would have jumped off it. When a collider rides
  a path the scene is evaluated at each sub-step, and the path is part of what
  the simulation's cache depends on.
- **Not checked:** the tag by hand in the app window. The interface tests set
  it with typed values, and the pictures were rendered off screen.

**20.5 — Sound (2026-12-22)**

- **The spike.** `symphonia` reads the five formats, `cpal` opens the system's
  device. AAC needs a licensed encoder and Opus has none in safe Rust, so an
  MP4 carries FLAC, written by our own encoder (`io/src/flac.rs`), and a MOV
  plain samples.
- **The timeline leads.** Each frame the editor says which second should be
  heard. The voice plays on by itself between frames, jumps when it is off
  by more than 0.08 s, always through a 5 ms fade, and goes silent when the editor
  says nothing for 0.3 s.
- **A panic in a decoder.** A damaged WAV made `symphonia` overflow in a debug
  build. Decoding catches it and reports a damaged file, and the crash
  reporter leaves that thread alone.
- **A device takes 0.9 s to open** on the reference machine, so a thread of
  its own does it. It rests after 5 s of silence.
- **Movies fail early.** A missing or unreadable sound stops the render before
  its first frame instead of leaving a long render silent.
- **Checked:** 91 frames with a beat every half second, starting at frame
  10, rendered to both formats. ffmpeg reads the same samples from the two. A
  browser plays the MP4 to its end, and the beats lie at 0.333 s, 0.833 s and so
  on, as set. Windows opens the MOV with its picture and sound. The real
  device opened and played for two seconds, far below hearing.
- **Not checked:** listening to playback in the app window, a sound device on
  macOS and Linux, and unplugging one while it plays.
- **Building on Linux** needs `libasound2-dev` now: in the workflows,
  `README.md` and `CONTRIBUTING.md`.

**20.6 — glTF animation (2026-12-22)**

- **Two kinds of keys.** Grid4D animates each axis with HPB angles; glTF a whole
  position, quaternion or scale. Position and Scale go out exactly (Step, Linear,
  Spline with Auto-length handles; keys of one axis are added to the others
  without bending them). Rotation, tags, simulation and clones are sampled at every
  frame, and samples on a straight line are dropped.
- **Angles that do not jump.** A quaternion has two sets of angles, each up to whole
  turns. The importer takes the nearest to the key before, keeps the bank at
  ±90° of pitch, and adds keys where turning evenly would leave the file's arc.
- **Frame rate.** glTF has none: keys at 0, 0.5 and 1 s fit 30 fps as well as 24. An
  export notes its own rate in the animation's extras; for other files the
  first usual rate that fits every key is used.
- **Found on the way:** an exported object stood at its base transform instead
  of where its keys put it at the current frame, Target tags were ignored, and
  Text Clones and Fractures were written empty. All fixed, for OBJ too.
- **A limit:** a camera with a Target tag inside an unevenly stretched parent
  is sheared in the viewport, which glTF cannot hold.
- **Checked:** a scene with a dolly, an aimed camera, a ball on a path, falling boxes
  and clones and an Instance, compared with the viewport's evaluation at all 61
  frames after a trip through a `.glb`. three.js plays the same file within
  0.04 cm, and the Khronos validator finds no errors or warnings.
- **Not checked:** a file made by another program (the importer's tests write
  theirs by hand from the specification), and an export in Blender.

**20.7 — Starter scenes and render presets (2026-12-23)**

- **Five scenes, built in code** (`ui/src/examples.rs`), so there is nothing to
  install, link or migrate: Animated Title, Product Turntable, Camera on Rails,
  Looping Grid, Wall of Blocks. File ▸ New from Example opens one untitled, seen
  through its camera, with the object to change first selected.
- **Render presets**: Quick Test, HD, Vertical and Square change the size and the
  sampling only, as one undo step (Render ▸ Render Preset; Presets in the
  Render Settings).
- **Quality of the scenes as they open:** at 1080 lines and the quality of a new
  document one frame took about 50 – 75 s here, so a four-second movie took
  hours. They open at 720 lines with 8 – 32 samples: 6 – 10 s a frame, hard to
  tell apart from the slow ones.
- **Found by looking at the pictures: the title was empty.** Its letters start at
  scale 0. The turn of such a matrix is not a number, a Delay effector carried
  that on for ever, and the renderer spent 50 s a frame on triangles without a
  place. `effector::placement_parts` now takes placements apart (no size: no
  turn, the one before or the other one's counts), for the Delay, blends, Look
  At, Along Spline and simulated clones. Clones under a Cloner scaled to 0, and
  Instances of objects of no size, are not shown at all.
- **Found by a test:** the view's link to a camera outlived its document. After
  File ▸ New or Open it could reach an object with the same id in the next
  document and move it. Every replaced document now ends the link.
- **Checked:** frames across each scene rendered and looked at, one frame of
  each at both qualities, and the interface with each scene open (the title was
  cut off in the narrower view: its lens is wider now); the menus clicked in the
  interface tests; Looping Grid saved and rendered to its MP4 (Quick Test,
  90 frames, 3.0 s of AV1). In the viewport the scenes take 0.8 – 4.6 ms a frame
  on the reference machine (`tests/budget.rs`).
- **Not checked:** the other four scenes as whole movies, and the program itself
  on screen (the pictures come from the headless interface).

**20.8 — The manual, acceptance and Grid4D 1.6 (2026-12-23)**

- **Acceptance** (`crates/ui/tests/acceptance_20.rs`): one run through the
  editor's commands makes the plan's ten-second title. The example with other
  words, twelve letters of their own, a sound whose beats are found in its
  waveform, the letters' keys moved onto a beat in one undo step, the camera on
  a circle by its Position, a ten-second MP4 with its sound, a playable half
  when stopped, the letters moving the same in a glTF file, everything undone,
  redone, saved and opened again. Both golden files of versions 3 – 8 open.
- **Manual:** §10.8 walks through the same title. Its first draft said Ctrl+A in
  the Dope Sheet; the picture showed that this takes the camera's keys too, so
  the steps turn on Selected Objects Only first. §24 no longer lists things
  that have been there since 1.4 (fields, Honeycomb, Point Offsets, pasting
  keys).
- **`.g4d` version 9 is frozen**, with its two golden files.
- **Found by looking at the movie:** the first full-size render was a correct
  file of the wrong thing. The camera went round the back of the set: a circle
  on the floor has its front at 75 %, not 25 %. The manual had the same numbers.
  The test had asked only for a picture that is not black; now it asks for the
  camera in front and the pale letters in the last frame. A small render first
  (`GRID4D_ACCEPTANCE_HEIGHT=270`, a minute and a half) shows such a mistake
  before the long one.
- **The movie:** 1920 × 1080, 300 frames at 4 samples in 20 minutes on the
  reference laptop, with other work running; 10.0 s of AV1 with its FLAC sound,
  2 MB. It decodes without errors and plays with its sound in a Chromium
  browser, no frame dropped.
- **Budget** ([20.8](performance.md#animation-and-movies-grid4d-16-step-208)): the
  first timings were twice as slow because the laptop was on battery. Plugged
  in, 1.5.1 and 1.6 measured in turns are equal.
- **The release program** started, opened the title, drew it on the graphics
  card and closed cleanly. In a low Timeline there is no room for the waveform,
  so the manual says to drag its edge up.
- **Found by CI on macOS:** the acceptance test failed when Stop came just as a
  frame ended. The movie then holds that frame too (151), and the picture's
  saved count says so, but the test compared the file with the frames the editor
  had heard of before Stop (150). It now reads the saved count. The program was
  right.
- **Not checked:** the glTF file in another program, the macOS and Linux
  packages on real machines, and listening to the movie by ear.

## Phase 21 — GPU rendering (v1.7) (from 2026-12-24)

**21.1 — The prototype, the plan and the spec (2026-12-24)**

- **Built:** `grid4d-raytrace` packs a scene into plain tables (`pack.rs`), and
  a new crate, `grid4d-raytrace-gpu`, follows the processor's paths in a compute
  shader (`path.wgsl`) with the same random numbers. Meshes, clones, metal,
  glass, coat, cut-outs, every light, linking, both projections and the render
  region work. The rest is refused by name. The program does not use it yet, so
  nothing changes for the user, and the manual is unchanged.
- **Measured** ([21.1](performance.md#rendering-on-the-graphics-card-grid4d-17-step-211)):
  2 – 18 times as fast as the processor on an entry-level laptop card, with at
  most 0.02 % of the pixels different.
- **Planned:** Phase 21 in seven steps, decisions D66 – D71, risks R18 – R20,
  the spec [render-gpu.md](reference/render-gpu.md).
- **Glass shadows without their tint, on AMD only.** The picture was 0.37 %
  too bright, and stayed so from 4 to 256 samples, so it was no noise. The
  difference picture showed the glass ball's shadow. The function that looks for
  what is in the way answered correctly. AMD's Vulkan driver of 2022 built the
  line that read its answer wrong. Written as two plain questions it is right.
- **The first test limits would have missed it** (5 % of the pixels, 0.5 % of
  the brightness; the fault was at 3.1 % and 0.37 %). They are 0.2 % and 0.05 %
  now, and the old shader was run against them to see them fail.
- **Windows' software card swaps colours** (blue shows red's value) and leaves
  some scenes black, without an error. Software cards are never chosen, and a
  card will have to prove itself on a small scene first (D70).
- **DirectX 12 needs up to 49 s to build the shader**, Vulkan 1 – 3 s: Vulkan
  comes first on Windows (D69).
- **Slower than hoped at first** (1.5 – 5 times). Visiting the boxes first and
  the triangles after made it 1.4 – 3.1 times faster. A leaf then has to fit its
  triangle count in 3 bits, but triangles on top of each other share a leaf of
  any size: such leaves are split while packing, with a test of up to 1 000.
- **The pace of the work got stuck** at one sample a dispatch: the first one
  finds the card asleep, and the next size was rounded down to the same. It now
  counts the work done, and prefers many samples over a narrow band. A test
  walks it through both cases.
- **"Vulkan could not be loaded"**, now and then: two threads opened a card at
  once. Four runs of four failed with a test made for it, none of four since cards are
  opened one at a time.
- **Wrong timings:** a game editor in the background took up to 97 % of the
  card. The first figures were thrown away, and only runs without another
  program on the card count.
- **A stack with a ceiling** (found on reading the code again): scenes deeper
  than 96 boxes would have lost geometry without a word. The shader now gets as
  much room as the scene asks for.
- **Out of memory while building** the tests with 16 jobs beside the game
  editor: four jobs were enough.
- **The checks on GitHub failed after the push**, on all three systems: Rust
  1.101 had come out 40 minutes earlier, and its Clippy is stricter about two
  old places (a closure in the Line Cut, a test module in the middle of
  `textures.rs`). Both are changed, without a change in what they do. GitHub
  always takes the newest stable Rust, so a red check on untouched code can
  mean a new release: update the local one first.
- **Not checked:** macOS (Metal), Linux, Intel cards; a scene larger than the
  card's memory; a card that is lost half-way.

**21.2 — The graphics card in the program (2026-12-25)**

- **Built:** final renders use the graphics card when it can render the scene,
  else the processor, with the same picture. The processor's own `Progressive`
  stays in charge: it says which pixels go on (region, Adaptive), and the card
  hands it the sums it needs for the picture, the denoiser and the passes
  Alpha, Depth, Normal and Albedo. Stopping, progress, animations, the Render
  Queue and movies work as before.
- **For the user:** Preferences ▸ Render ▸ Render With (Automatic, Graphics
  Card, Processor); the Picture Viewer names what rendered each picture and
  says why it was not the card; messages when a card fails; a chapter in the
  manual.
- **The card proves itself** before its first render: a small scene with every
  type of light, glass, metal and clear coat, compared with the processor's
  picture by the limits of 21.1.
- **A card that fails half-way** costs time and nothing else: the processor
  renders that frame again from its first sample, and the rest of the render.
  The tests play such a card, since a real one does not fail when asked.
- **An old fault in adaptive sampling, found by the comparison.** With
  Adaptive 0.27 % of the pixels were off, over the limit of 0.2 %. Every one
  of them had more samples on the card than on the processor, so it was no
  rounding. The card was right. The processor's renderer placed the next check
  half as many samples on from the samples *taken so far*, so a pass that ended
  between two checks put the next one off. The Picture Viewer renders in
  passes of at most 32, so since 16.7 its renders hardly checked again after
  Minimum Samples: clean pictures, but more samples than needed. The checks
  now have fixed places. The old test had missed it, because in its scene a
  pixel stops at once or never; the new one fails on the old code. Adaptive
  renders now finish sooner than in 1.2 – 1.6, at the noise the threshold asks
  for.
- **The Picture Viewer grew by itself** when its last line needed two rows,
  which the card's name made common in Greek. It happened before with long
  file names. The line now gets its room before the picture does (a test
  watches the window's height: 520 grew to 820 without the fix).
- **A crash on reading back nothing:** a part of the sums that was not asked for
  is an empty piece of memory, which lies nowhere in particular, and the
  conversion to numbers insists on a proper address. Empty parts are answered
  for themselves now.
- **Out of memory while building** again, beside the game editor, now with six
  jobs: three or four for the interface's tests.
- **Checked:** eleven comparisons on an NVIDIA and an AMD card through Vulkan,
  two through DirectX 12: at most 0.01 % of the pixels off, and with Adaptive
  no pixel stopped at another count. An animation with Adaptive, the denoiser,
  passes and a region came out the same through the program. A 4K render lets
  go of the card 12 ms after Stop. Windows' software card failed the trial, as
  it should (56 % of the pixels off). The interface was looked at in English
  and Greek with the real card.
- **Not checked:** speed (a game editor kept the card busy at 97 %, so 21.1's
  figures stand); a real card that is lost during a render; macOS, Linux and
  Intel cards. The new job on GitHub that runs the comparison on Linux with a
  software Vulkan has not run yet, so its result does not count for now.

**21.3 — Materials on the card (2026-12-25)**

- **Built:** the card reads everything a material has but subsurface
  scattering: a picture on each channel with its tiling, range, strength and
  source, every projection, layers, cut-outs, Normal and Bump pictures,
  displacement and vertex colours. The scene's layers, materials and corners'
  coordinates are packed in one table (`details.rs`), the pictures' texels in
  another. The shader blends the texels itself, so that a cut-out's edge lies
  where the processor has it.
- **For the user:** nothing to set. Scenes with pictures now render on the
  card, and the Picture Viewer says so.
- **Pictures stay on the card** from frame to frame of an animation, and leave
  it when the render ends.
- **Cut-outs were nearly three times slower than need be.** The first version
  followed the processor: behind each hole the ray starts again. For a tree
  of 1 500 leaves cut out of squares that is a new walk through the whole
  hierarchy per leaf. Asking about the hole in the middle of the walk was
  2.2 times as fast there, but made glass scenes without a hole 35 % slower.
  What works for both: the walk stops with the question, and goes on where it
  was with the answer. Shadow rays work the same way, so glass no longer needs
  its second walk, and the scenes of 21.1 render faster than before too
  ([measurements](performance.md#pictures-on-the-card-step-213)).
- **No wavefront** (D68): reading pictures costs the card 24 % more time, less
  than it adds on the processor. Holes still cost 2.2 × (the processor 1.5 ×),
  because neighbouring rays stop at different leaves. Queues by kind of
  material would not change that, so foliage is looked at again in 21.7.
- **1 % of the pixels off in the first comparison, and nobody wrong.** They
  lay where a glass block stands in the floor's plane: which of two surfaces
  in the same place a ray meets first is a matter of rounding. A test with
  1 024 samples showed that the two devices mix them differently there and
  agree a pixel further on. The compared scenes no longer have such places.
- **The same on steep bumps:** with a hard, 1.5 cm deep pattern on a wall
  2.5 % of the pixels differed at 8 samples. Single samples showed why: the
  first surface agrees to four digits, but the bounce that leaves it meets
  another plank of the floor. The brightness is the same to 0.002 %, so it is
  noise against noise. The new scene for timings has gentler bumps.
- **The trial scene** grew: a picture on every channel, 8-bit and half-float,
  through three projections. It caught each of my half-finished shaders.
- **On GitHub** the comparison with a software Vulkan passed for 21.2, in under
  two minutes with building. It counts from now on, and compares pictures and
  displacement too.
- **Checked:** fourteen comparisons on an NVIDIA and an AMD card through
  Vulkan, at most 0.11 % of the pixels off; one on each through DirectX 12,
  where building the shader now takes about a minute; an animation with
  pictures and holes through the program. All tests of the workspace, Clippy,
  rustfmt, `cargo deny` and the licence list.
- **Not checked:** macOS, Linux on a real card and Intel cards; pictures larger
  than the card's memory (the refusal is the one tested for large pictures to
  render).

**21.4 — Surroundings and the camera on the card (2026-12-25)**

- **Built:** a Sky, an Environment with its picture, depth of field (round and
  bladed apertures) and motion blur of objects and of the camera render on the
  graphics card. For the user there is nothing to set: such scenes no longer go
  to the processor.
- **How:** the shader evaluates the sky's formula itself and draws directions
  from the same table of brightness as the processor. Only triangles that move
  are packed once more per moment of the shutter. Scenes where some do get a
  shader of their own, so the question "does this one move?" costs the others
  nothing: the five scenes of 21.3 take the same time as before.
- **Four trial scenes** instead of one: a Sky through a bladed lens from a moving
  camera, an Environment through a round one, and things that move.
- **Angles by our own arc tangent.** The one built into cards may be off by a
  texel in a large picture, so the shader has its own polynomial.
- **Sunlight lost to rounding.** Whether a direction lies in the sun's disc,
  half a degree wide, is decided in the seventh digit. The processor drew
  directions from the disc and then asked whether they were in it: up to about
  one in a thousand was not. What was drawn from the disc now counts as inside, on both
  devices.
- **A small fault of the processor's** found on the way: a glowing object that
  grows while the shutter is open was weighed by its size at the frame. It is
  weighed by its size at each moment now.
- **One dispatch took 340 ms instead of 60.** Pixels went to the card from top
  to bottom. Empty sky taught it to take a lot at once, and the next lot was
  glass. On the slower card a 4K picture could have reached the two seconds
  after which Windows resets a card. The weakness was there since 21.1. The
  pixels now go in pieces from all over the picture: 60 to 150 ms, for about
  5 % more time ([measurements](performance.md#surroundings-lens-and-motion-step-214)).
- **AMD's DirectX 12 driver of 2022** does not come back from the shader for
  moving things, and Windows resets the card (twice out of two, once with
  nothing else running). Through Vulkan, which Grid4D prefers, the same card
  passes every comparison. The trial catches it and the processor renders. The
  cause inside the driver was not looked for, since each try resets the card.
- **Out of memory while building** the interface's tests with eight jobs, once
  more: four are enough.
- **Checked:** all seventeen comparisons on an NVIDIA and an AMD card through
  Vulkan, at most 0.10 % of the pixels off and 0.02 % in the new scenes; the new
  scenes on the NVIDIA card through DirectX 12; two animations through the
  program, one with a Sky, a lens and a camera that moves. All tests of the
  workspace, Clippy, rustfmt, `cargo deny` and the licence list. On GitHub, the
  checks of 21.3 passed, its comparisons on a software Vulkan among them; the
  new scenes are compared there too from now on.
- **Not checked:** the 4K case above was worked out, not provoked; macOS, Linux
  on a real card and Intel cards.

**21.5 — Everything on the card (2026-12-25)**

- **Built:** subsurface scattering, all fifteen render passes, light groups and
  Object and Material IDs render on the graphics card. No scene goes to the
  processor any more for what is in it, only for its size. The words for what "the
  card cannot render yet" are gone from the program.
- **Scattered light:** a walk inside an object is a part of the path like a
  bounce outside, one step at a time. So the shader needs no second way through
  the hierarchy, and pixels inside wax go on beside pixels on the floor.
- **Passes:** the card adds up exactly the sums the processor keeps, in the same
  places. Light is added to its part and its light group where a path finds it.
  IDs are voted for sample by sample, in the processor's order.
- **Shaders for what a render asks for:** moving triangles, scattering and
  splitting the light each make a shader of their own when needed. Asking about
  scattering everywhere would have cost all other scenes 2 – 4 %.
- **A fifth trial scene** of wax, with a coat, glass, a picture and holes, and
  three light groups. A shader that splits the light is tried with all passes.
- **Right at the first run:** the new shader passed on both cards at once,
  because it follows the processor's steps and random numbers one by one. What
  failed was a count in a test: the scene has four light groups, not
  three (the lights without a group are one).
- **Slow:** wax takes the NVIDIA card four times as long as the same scene
  without it, the processor 1.6 times. It is still 4.7 times as fast as the
  processor; the AMD unit built into the processor takes twice the processor's
  time ([measurements](performance.md#wax-and-render-passes-step-215)).
  Noted for 21.7.
- **Checked:** all nineteen comparisons on an NVIDIA and an AMD card through
  Vulkan: at most 0.10 % of the pixels off, 0.02 % in the new scenes, 0.01 % of a
  pass. The new scenes on the NVIDIA card through DirectX 12. An animation with all
  passes, a region, Adaptive and the denoiser through the program. All passes at
  3840 × 2160 on a card with 4 GB. All tests of the workspace, Clippy,
  rustfmt, `cargo deny` and the licence list. On GitHub, the checks of 21.4
  passed; the new scenes are compared there too from now on.
- **Not checked:** the new shaders on the AMD card through DirectX 12; macOS,
  Linux on a real card and Intel cards.

**21.6 — The Render View on the card (2026-12-26)**

- **Built:** the interactive Render View renders on the graphics card. A change
  costs what it touches: turning the view copies a few numbers, a material's
  values or a light a small table, and only an object's shape or place makes the
  triangles' hierarchy again. The processor's renderer keeps the same things, and
  so do the frames of an animation in which nothing but the camera, lights or
  materials change.
- **The worker** of the Render View has a file of its own
  (`ui/src/render_view.rs`). A card is got ready on a thread beside it: the
  processor shows the first pictures, and the card takes over when it can.
- **No rasterised preview** (D72): the Render View is quick enough. From a change to a
  whole picture at 1280 × 720 it takes 16 – 79 ms on the reference laptop's
  card, where 100 were wanted; wax starts with a small one after 22 ms
  ([measurements](performance.md#the-render-view-step-216)). Only moving an
  object in a scene of a million triangles takes a second, and a preview in the
  viewport would not have helped there.
- **Problem: a dragged value showed nothing until the hand paused.** Every change
  cut short the render of the one before, first picture included. The first
  picture of a start is now always finished.
- **Problem: while something was dragged, only the small, blocky picture came**,
  although the whole one takes 50 ms. How long a scene takes was learnt only
  from whole pictures, and none was ever finished. It is now learnt from the small
  ones too.
- **Problem: the card came late**, 6 – 8 seconds after the first Render View of a
  session. The processor rendered at full tilt meanwhile and held up the building
  of the shader. It now pauses between its passes, and the card is there after
  about 5. The driver keeps the shader, so later sessions take one second.
- **Two old faults found on the way.** An order that came while the scene was still
  being built was noticed only after the last sample of the old picture. And a
  Displace deformer kept the picture it had when the Render View started. Both
  have tests that fail without the correction.
- **A third, rare one:** if the last sample came in just as something changed, the
  program took the Render View for finished while it was rendering again.
- **A fourth, seen in the program's window:** the time in the Render View's line
  went on after the last sample.
- **Tests that waited for the clock** failed once with the machine busy. They now
  wait for what the worker says, and passed 48 times in a row, four at once.
- **A test scene that was wrong:** after the camera moved, 1.2 % of the pixels
  differed between card and processor. The glass block stood exactly on the
  floor, two surfaces in one place, and rounding decided which one a ray met. It
  now floats 1 cm above it. The limit was not loosened.
- **Checked:** all twenty comparisons on an NVIDIA and an AMD card through
  Vulkan, among them nine changes one after another, each against a frame made
  from nothing: at most 0.10 % of the pixels off. In the Render View itself, after
  a changed camera, colour and object, no pixel differed from the processor's. In the
  program's own window: started, a cube moved, the picture followed. All tests of
  the workspace, Clippy, rustfmt and the documents' links.
- **Not checked:** dragging in the real window (the tests send the changes without it),
  DirectX 12 (the shader did not change), macOS, Linux on a real card and Intel
  cards.

**21.7 — Acceptance, measurements and version 1.7.0 (2026-12-26)**

- **Built:** the manual's section on the graphics card has steps to try, what
  each kind of scene gains and what helps when the processor renders instead. An
  [acceptance test](../crates/ui/tests/acceptance_21.rs) opens the *Animated
  Title*, saves it and renders its movie with the processor and with the card.
- **Problem: the movie was only 1.7 times as fast** in the first, short run of
  that test, and three times was the goal. The card needed 0.5 s for a frame's
  samples; the processor then took 1 s to denoise it and 0.4 s for the pictures shown
  on the way. Three things made it faster, for renders on the processor too:
  the denoiser weighs each neighbour once instead of twice and takes 0.22 s
  instead of 0.8 s with the same result to the last bit; the pictures on the way are
  made without the denoiser's data; both share their work between the threads.
- **Wax** renders 1.7 times as fast on the card and 1.2 times on the processor. A
  ray inside a wax object looked for the next surface as far as the end of the
  scene; it now looks as far as its step goes.
- **Problem: that change made the processor 5 % slower** in scenes without wax,
  because every ray was asked how far it looks. Rays inside have their own
  function now, and the processor is as fast as in 1.6 with the same pictures, byte
  for byte.
- **Foliage and moving things** were looked at again and left as they are
  ([measurements](performance.md#grid4d-17-step-217)): what could be gained
  is not worth what it costs (D68).
- **The viewport beside a render** has a test of its own in the repository. The number
  of 21.6 came from a trial program, for the Render View only. With 10 000 objects
  the viewport draws 34 frames a second beside a final render on the same card.
- **Seen in the manual's picture:** while a render ran, the bottom line of the Picture
  Viewer was cut off before the name of the card. How the samples were spent now
  comes with the finished picture.
- **Trouble with measuring:** times rose by half in the middle of the work; other
  programs were busy. Measurements were repeated once the machine was quiet, and
  versions compared by taking turns.
- **Checked:** the acceptance test with 40 frames of the movie: 5.0 times as fast as
  the processor, at most 0.004 % of the pixels off. All twenty comparisons on an
  NVIDIA and an AMD card through Vulkan with the final code: at most 0.10 % off.
  Four scenes rendered by the processor of 1.6 and of 1.7: the same bytes. A card
  that fails half-way, and four checks with the real card in the program. All tests of
  the workspace, Clippy, rustfmt, `cargo deny`, the licence list and the documents'
  links.
- **Not the same as in 1.6 on purpose:** final renders with Adaptive take fewer
  samples since the correction of 21.2.
- **Not checked:** all 120 frames of the movie in one go, DirectX 12 with the
  changed shader, macOS, Linux on a real card and Intel cards, and the packages, which
  the release workflow builds from the tag.

## Phase 22 — Characters (v1.8) (from 2026-12-26)

**22.1 — The plan, version 10 of the file and the first specs (2026-12-26)**

- **Built:** the phase [planned in ten steps](IMPLEMENTATION_PLAN.md#phase-22--characters-v18)
  with its decisions (D73 – D84) and risks (R21 – R23). Specs for
  [joints](reference/object-joint.md), [skins](reference/deformer-skin.md) and
  [version 10 of the file](reference/app-format-v10.md). Version 9 is read-only now,
  as Grid4D 1.6 and 1.7 write it. Version 10 says the same with another number, until
  the next steps add to it.
- **Found while planning: an arm moved by IK would leave its skin behind.** What
  tags do to an object (Along Path, Target) is worked out after the shapes are
  built, so nothing that builds shapes sees it. Joints would make this visible
  everywhere. The plan works poses out first, in a pass of their own (D77).
- **Measured: bending a mesh is cheap, preparing it for the card is not.** With
  50 000 polygons the deformer takes 4 ms and the rest 23 ms
  ([numbers](performance.md#characters-grid4d-18-step-221-before-phase-22)), because a mesh that
  only moved is triangulated and sent again from nothing. Bending on the graphics card
  would not have helped with that; keeping what did not change will (D84, with 22.3).
- **Checked:** the frozen files of version 9 open as the documents they were made
  from; random documents marked as version 9 are read the same, with every kind of
  object, movies, sound and paths. All tests of the workspace, Clippy, rustfmt and the
  documents' links.
- **Not checked:** the fuzz target was changed in its comment only and not run here; CI
  runs it.

**22.2 — Joints and the Joint tool (2026-12-26)**

- **Built:** the first piece of a character, its skeleton. A joint is an object like the
  others, with bones drawn to the joints below it, over the meshes they lie in. The
  **Joint tool** draws a chain through the middle of a limb with one Ctrl+click per
  joint, puts a joint into a bone and moves one without the rest. The new **Character**
  menu has it, *Align Joints* and *Mirror Joints…*. Manual:
  [24](manual.md#24-characters).
- **A joint looks ahead to the next bend.** Turning each one only towards the next left
  its other axes to chance, so a knee needed two or three numbers to bend. Now they
  follow the plane the limb folds in, and *P* alone bends it. A straight chain takes the
  turn that changes least.
- **The other leg bends with the same numbers.** A mirrored rotation is not a rotation, so
  a copy turned over as a picture would bend backwards. The copies are turned so that the same
  *P* gives the mirrored pose. Keys are turned over number by number; only a mirror
  askew to the parent needs new keys.
- **Aligning stops at keys.** Turning a keyed joint, or one above keyed objects, would
  break the animation. Such joints stay, and a message says how many.
- **Two texts for translation were wrong.** The bone style "Solid" would have shown the
  Greek of a field's "Solid" (constant), so it is called *Filled*. A label of the new
  dialog was missing from the list of texts to translate.
- **An older test failed on a busy machine.** It took for granted that a small Boolean is
  rebuilt within 33 ms. It now sets that time itself.
- **Checked:** a leg drawn with real clicks through a bent mesh: four joints at most
  0.7 cm from where they were wanted. Three clicks along a cylinder are three undo steps,
  and undoing them leaves nothing behind. A joint put into a bone, aligned or mirrored
  moves no other. The same *P* on both knees gives mirrored feet, also with keys and
  below a turned parent. Long random runs of commands with undo and redo. 200 joints
  playing over a mesh allocate nothing per frame. Joints survive saving, are in no render,
  and go to glTF as plain nodes. In the real window: the menu, the dialog, the tool's
  options and a joint dragged. All tests of the workspace, Clippy, rustfmt and the
  documents' links.
- **Not checked:** skeletons of real characters, made by an artist; Ctrl+click in the
  real window (the tests send it to the interface itself); macOS and Linux.

**22.3 — Skin: meshes that follow their joints (2026-12-27)**

- **Built:** *Character ▸ Bind to Joints…* finds how much each joint moves each point,
  puts it into a **Weights** tag and bends the mesh with a **Skin** deformer. Two
  methods: *Linear*, as in games and glTF, and *Volume*, which keeps a twisted arm
  round. The tag's page lists the joints and has *Set Bind Pose*, *Go to Bind Pose*
  and *Calculate…*. Bound meshes can still be modelled, painted and sculpted. Manual:
  [24.4](manual.md#244-binding-a-mesh).
- **Weights spread over the surface, not through the air.** Two legs side by side do not
  pull on each other. Every bone warms the skin it can reach without leaving the
  body, and the skin passes the warmth on. For 60 joints it takes 0.4 s with 50 000
  polygons and about 2 s with 200 000, beside the window and with *Cancel*.
- **A mesh that moves keeps its triangles on the graphics card** (D84). Before, a shape that
  changed was cut into triangles and sent from nothing in every frame. Now it takes over the
  buffers of the one before, and only its points and normals are written. A bound mesh of
  50 000 polygons and 60 joints plays at 7 – 9 ms a frame (the target was 16.7), and one
  under a Bend takes 8 ms instead of 27
  ([numbers](performance.md#with-skins-step-223)).
- **Problem: flat neighbours shared too much.** For bump maps, corners at one place with
  one normal share a direction. Which ones do was remembered from the straight mesh, where two
  faces of a flat ring lie in one plane; bent, they do not, and the light on them was off.
  They are now told apart by the normals of the moment. A new test found it.
- **Problem: the final picture would have been cut differently.** A bent quad is folded
  along one of its diagonals, and which one used to depend on its shape. With the
  viewport keeping the triangles of the straight mesh, the path tracer had to do the
  same, or the two would show slightly different creases.
- **Checked:** binding moves no point, whatever the places, turns and scales of mesh and
  joints. A cylinder bends at its joint and its ends stay stiff; twisted a quarter turn it
  keeps its radius with *Volume* and loses what the mathematics says with *Linear*. Two tubes
  close together take no weight from each other's bone, and a mirrored figure gets mirrored
  weights. Meshes with holes and loose parts end with weights or a message. Extrude, Inset,
  Bevel, Loop Cut, Weld and Delete keep a mesh bound, and undoing them gives the same weights
  back. A figure merged into its own document follows its own joints. The final render of a bent
  leg is the same on the processor and on both graphics cards, and the shape is the
  viewport's. Reused buffers draw the same pixels as new ones. Evaluating a skin that plays
  allocates nothing per frame. In the real window: a leg bound from the menu and played.
  All tests of the workspace, Clippy, rustfmt and the documents' links.
- **Not checked:** the skeleton and skin of a real character, made by an artist; macOS and
  Linux.

**22.4 — Painting the weights of joints (2026-12-27)**

- **Built:** the Paint tool has a third target, *Joint Weights*. The brush gives points to
  the chosen joint on the mesh as it is bent, and the mesh follows during the stroke. Joints
  are chosen from a list or by a right click on the mesh, and locked with a padlock. *All
  Joints* shows each in its own colour. *Mirror Weights…* and *Clear Small Weights…* work
  on the whole mesh. Manual: [24.7](manual.md#247-painting-weights).
- **The total of a point stays at 100 %.** What one joint gains the others lose, in
  proportion to what they have, and locked ones never change. Where nobody could take what
  a joint loses, it stays: otherwise the point would be left behind by the whole figure.
- **Both sides in any pose.** *Mirror X* paints the other arm for the other arm's joints.
  The partners are looked up on the unbent mesh and by the joints' places at binding, so
  one arm may be raised while the other hangs, and names do not matter. The modelling tool
  *Mirror* does the same for a half that is bound before it is doubled.
- **Problem: a bag on one hip.** The point nearest to a mirrored place is not always its
  partner: a part that is on one side only would have taken weights from whatever is
  nearest on the other. A partner must now be no further away than the edges there are long.
- **Problem: the surface under the brush.** The brush must not chase a point that its own
  stroke moves, so it keeps the surface of the moment of pressing. Between strokes that
  surface has to follow a new pose; it now moves the points of the one it has instead of
  being made anew, and only when the pointer is over the view.
- **Measured:** 50 000 polygons and 60 joints, painted while the mesh bends with them: 10 ms a
  frame, 11.5 ms with all joints shown (the target was 16.7), with another 3D program
  keeping the card over 80 % busy. The first press with a mirror takes 44 ms, once
  ([numbers](performance.md#painting-weights-step-224)).
- **Checked:** random runs of strokes, fills, mirrors and clearings leave every total at
  100 % and locked joints exactly as they were. A figure painted with *Mirror X* stays
  symmetric with one arm raised. A side copied onto one with other polygons gets mixed weights
  without gaps, and copying twice changes nothing more. A bent mesh follows the brush,
  *Esc* restores weights and shape, and undo and redo give the same file. A lock survives
  saving. Long random runs of commands with undo and redo.
  In the real window: a limb bound from the menu, bent, painted with two strokes, and the
  joints listed by a right click. That showed that the status bar still spoke of colours when
  the pointer was beside the view; it now names what is painted. All tests of the workspace,
  Clippy, rustfmt and the documents' links.
- **Not checked:** a pen on a real tablet; the weights of a real character, made by an
  artist; macOS and Linux.

**22.5 — Poses: IK, constraints and the new Target (2026-12-27)**

- **Built:** IK for chains of joints with a goal and a pole, and *Character ▸ Add IK* that
  makes them; a Constraint tag that follows up to eight objects like a child, or only their
  place or rotation; an axis and a strength for the Target tag. All strengths and weights
  are keyed. Goals and poles have handles in the views, and *Mirror Joints* copies them.
  Manual: [18.8](manual.md#188-constraint) and
  [24.8](manual.md#248-ik-feet-that-stay-on-the-floor).
- **What tags do is known before anything is built.** Along Path and Target were applied
  after generators and deformers had read their inputs, so an arm moved by IK would have
  left its skin behind (D77). Now one place, `grid4d_eval::Poses`, works out every tag first,
  each after what it refers to, wherever that is in the Object Manager. Everything else asks
  it: the viewport, renders, exports, the simulation, snapping, painting, plugins.
- **Two bones are solved exactly, more by bending the pose they have.** The usual ways for
  long chains (step by step from joint to joint) depend on the frame before or crumple a tail
  into a zigzag. Here every bend of the joints' own pose is made stronger or weaker by the
  same share until the end is as far away as the goal. The same frame always gives the same
  pose, and an even curve stays even.
- **Problem: circles.** Two objects can follow each other, and a goal can lie inside its own
  chain. Such tags do nothing, and their pages say so. A target with 0 % is not waited for,
  so a cup may follow a hand that followed the cup a moment before.
- **Problem: a numbered row that is deleted.** Weights are animated per target. By place in
  the list, deleting the first would have handed its keys to the second, so tags and rows
  carry numbers they keep.
- **Changed on purpose:** a hidden target counts. Before, a Target tag ignored it, but aims
  are nearly always Nulls nobody wants to see.
- **Nothing else moved (R22).** Every place in all starter scenes and in the reference files
  of the format, every fifth frame, was written down before the change and again after it:
  32 407 lines, the shapes of deformed meshes among them. All are the same within rounding.
- **A name for each weight.** With two hands holding a cup, the F-Curve editor listed two
  curves called the same. They now say whose they are: *Weight of Left Hand*.
- **Measured:** all tags of one character with 60 joints take 0.02 ms a frame, those of a
  hundred characters 1.7 ms, and 10 000 objects without tags 0.015 ms
  ([numbers](performance.md#poses-ik-constraints-and-target-tags-step-225)). Playing them allocates
  nothing.
- **Tried in the program:** *Add IK* on a hip from the menu, the goal dragged up by its arrow
  while the knee bent, then the joint and its tag's page chosen by clicking.

---

## How this file is kept

After every step (and every fix worth noting) this file gets the new step in its
phase's table, its problems and solutions, and an updated Status block. The manual is
updated in the same change.
