# Changelog

Notable changes to Grid4D, newest first. Versions follow
[Semantic Versioning](https://semver.org/): a minor version adds features and
opens every file of the same major version; the plugin and script interfaces
may grow in a minor version and change only in a major one.

## [Unreleased]

### Added

- Joints, for the skeletons of figures: Character ▸ Joint Tool draws a chain of
  them through the middle of a mesh, one Ctrl+click each. Bones are seen through
  meshes and never rendered. Align Joints turns a chain along its bones, and
  Mirror Joints builds the other arm or leg from the first.
- Meshes that follow their joints: Character ▸ Bind to Joints finds by itself
  how much each joint moves each point, along the surface, so that legs side by
  side do not pull on each other. The new Skin deformer bends the mesh in one of
  two ways: Linear, as games and glTF do, or Volume, which keeps a twisted arm
  round. A bound mesh can still be modelled.
- Weights are painted with the brush on the bent mesh, which follows while you paint:
  Character ▸ Paint Weights. Every point keeps a total of 100 %, joints can be locked,
  Mirror X paints both sides, and Mirror Weights and Clear Small Weights do a whole mesh
  at once.
- IK for legs, arms and tails: Character ▸ Add IK gives a chain of joints a goal its end
  reaches for and a pole its knee points to, both with handles in the view. Feet stay
  on the floor while the hips move. Strength is animated to change between IK and
  posing by hand. Mirror Joints copies the goal and the pole too.
- The Constraint tag: an object follows up to eight others like a child, or only their
  place or their rotation, without being inside them. The shares are animated, so
  that an object passes from one hand to the other. Choosing what to follow moves
  nothing.
- The Target tag has an Axis, for joints and models that look along another side, and
  an animated Strength.
- Documents are saved as version 10 of `.g4d`. Files of every earlier version
  still open; Grid4D 1.7 and older cannot open the new ones.

### Changed

- What tags do to an object is known before anything is built from it. Generators,
  deformers, skins, Cloners' objects and paths now see objects where Along Path and
  Target tags put them, wherever they are in the Object Manager.
- A hidden target works: an object with a Target tag faces it, where it used to
  ignore it. Documents that relied on hiding a target to switch it off need the tag's
  Strength at 0 %.
- Move and Rotate are not offered where a tag decides an object's place or rotation.
- Trails can no longer be the path of an Along Path tag. Make them editable first.
- Meshes that change shape while playing (under a deformer or a Skin) are drawn
  much faster: only their points are sent to the graphics card again.

## [1.7.0] - 2026-12-26

Rendering on the graphics card: the same picture as before, several times
sooner, for final renders and for the Render View. There is nothing to set up;
[the manual](docs/manual.md#207-rendering-with-the-graphics-card) tells what it
gains. Documents are the same as in 1.6.

### Added

- Final renders and the Render View use the graphics card when there is one
  that can, often several times sooner than the processor, with the same
  picture. Every scene renders there, with all materials, lights and render
  passes, unless it is too large for the card's memory. Preferences ▸ Render ▸
  Render With chooses: Automatic, Graphics Card or Processor. The Picture Viewer
  names what rendered each picture.
- The Render View prepares only what a change touches, on the card and on the
  processor alike, and shows a picture for every step while you drag, instead
  of when you pause.

### Changed

- The denoiser takes a quarter of the time, with the same result to the last bit.
- Materials with subsurface scattering render faster on the processor, with the
  same picture.

### Fixed

- Adaptive sampling took more samples than it needed: after the minimum,
  final renders hardly ever checked again which pixels were clean. They now
  check at every step as intended and finish sooner, at the noise the
  threshold asks for.
- Motion blur: the light of a glowing object that grows or shrinks while the
  shutter is open is worked out from its size at each moment, no longer from
  its size at the frame.
- The Picture Viewer's window no longer grows by itself when the line at its
  bottom needs a second row, as with a long file name.
- The Render View follows a new or changed picture of a Displace deformer, a
  Picture field or a Picture effector. It kept showing the one it had started
  with.
- A change made while the Render View was still preparing a scene is followed
  at once, no longer after the last sample of the old one.
- The time shown in the Render View stops with its last sample.

## [1.6.0] - 2026-12-23

Animation and movies: open a starter scene, time it to a sound, move things
along paths, arrange every key in one place and render a movie file. The
[illustrated walkthrough](docs/manual.md#108-a-ten-second-title-step-by-step)
makes a ten-second title from start to finish.

### Added

- Render an animation to a movie: MP4 (AV1) to watch and share, or MOV
  (Motion JPEG) to edit. Choose it in Render Settings ▸ Save ▸ Format, with
  a Movie Quality. A stopped render still leaves a movie that plays, and the
  Render Queue writes movies too.
- The Dope Sheet: the keys of every animated object in one panel. Select keys
  across objects, move, copy, scale, reverse, paste and delete them together,
  each as one undo step. In a layout you arranged yourself, open it from the
  Window menu.
- The Along Path tag moves an object along a spline by one animated Position:
  cameras on rails, cars on roads. It can turn the object along the path, go
  round a closed spline, and work together with a Target tag.
- Sound: add a WAV, AIFF, MP3, FLAC or Ogg Vorbis file to a document (Animate ▸
  Sound, or drop it on the window). Its waveform shows under the ruler of the
  timeline and the Dope Sheet, it plays with the animation and while you drag
  the playhead, and movies carry it.
- Animation in glTF files. Export writes how objects move — their Position,
  Scale and Rotation keys, Target and Along Path tags, simulated objects and
  clones — and Open and Merge bring a file's keys in.
- Five starter scenes in **File ▸ New from Example**: an animated title, a
  product turntable, a camera on rails, a looping grid and a wall of blocks.
  Each moves, and renders to a movie as it is.
- Render presets: Quick Test, HD, Vertical and Square set the size and the
  quality of a render in one step (Render ▸ Render Preset, or Presets in the
  Render Settings).
- The timeline zooms with the wheel and pans with the middle button; **H** over
  it shows the whole range.

### Changed

- Building on Linux needs the ALSA development package (`libasound2-dev`).
- Exported models (glTF and OBJ) show animated objects and objects with a Target
  tag as they are at the current frame.
- **Tab** over the timeline goes to the Dope Sheet, then to the F-Curve editor.
- Documents are saved as `.g4d` version 9. Files of every earlier version
  open as before; Grid4D 1.5 and older cannot open version 9 files.

### Fixed

- Text Clones and Fractures were exported without their letters and pieces.
- Opening a document while looking through a camera could link the view to an
  object of the new document and move it.
- Clones shrunk to nothing disappeared for good under a Delay effector, and
  made renders very slow.

## [1.5.1] - 2026-12-16

A security update for 1.5.0, which brought sculpting and painting.
Documents and features stay the same.

### Security

- A maliciously crafted glTF file, or a `.g4d` labelled as an older
  version, could overflow the stack and crash Grid4D while opening. The
  JSON library is updated to a version that limits the nesting
  ([RUSTSEC-2026-0650](https://rustsec.org/advisories/RUSTSEC-2026-0650)).
  The update also covers RUSTSEC-2026-0649 and RUSTSEC-2026-0659, and
  five library versions withdrawn by their authors are replaced.

## [1.5.0] - 2026-12-16

Sculpt on multiple levels, bake detail into textures and paint point
colours or deformer weights. The [illustrated walkthrough](docs/manual.md#1117-sculpt-and-paint-a-creature)
covers a complete workflow.

### Added

- Paint stored Vertex Maps with live deformer feedback, a blue-to-yellow
  preview and a selection fill. Scripts can inspect sculpt levels and
  layers and read or set named point weights and colours.
- Paint linear RGBA colours on polygon points, fill a selection and
  multiply a material's Base Color by a named Vertex Colour tag.
  Exchange these colours with glTF (RGBA) and OBJ (RGB).
- Bake Sculpt Maps projects fine detail onto a lower level's UVs as
  tangent normals and signed displacement. Keep the results embedded or
  linked, optionally assign a UV material and undo the bake in one step.
- Sculpt masks protect points across layers and levels. Paint, blur or
  invert protection and exchange it with point selections and stored
  Vertex Maps. Mirror strokes across any local axis and optionally
  restrict them to front-facing points.
- The Sculpt layout adds a Brushes panel with thirteen tools and named
  presets. Clay, Layer, Flatten, Fill, Scrape, Pinch, Crease and Erase join
  the first four brushes. Strokes support rotating texture stamps, custom
  falloff, lazy motion and accumulation controls.
- Mesh ▸ Sculpt provides Draw, Smooth, Inflate and Grab on editable polygon
  objects. A stroke adds local offsets to the Sculpt tag. Press Esc to
  cancel or undo the entire stroke in one step.
- Sculpt levels and layers: Subdivide adds finer levels (up to six) whose
  detail follows the surface when lower levels change; the Sculpt tag
  chooses the level the brushes edit, the viewport shows and renders and
  exports use. Layers can be switched off and faded. Apply to Base and
  Bake Level to Object turn sculpting into plain geometry, as does Make
  Editable. A sculpted object's faces stay locked until then.

### Changed

- Saving a document now writes `.g4d` version 8. All earlier versions
  still open. Keep a separate copy for use with Grid4D 1.4 or earlier.

### Fixed

- A Sculpt tag in another Take now protects the shared mesh from edits
  that would make its point offsets invalid.

### Known limitations

- On dense meshes a wide view can bring drawing below 30 fps. Zoom in
  or reduce the radius to cover fewer points. See the [viewport measurements](docs/performance.md#release-measurements-199).
- Pressure was tested with simulated input. Verification with a Windows
  pen is pending.
- Sculpt layer strength cannot be animated. When exporting a generator,
  its sculpted inputs use their View level.

## [1.4.0] - 2026-12-01

Fields and motion graphics: fields that say where and how much effectors
and deformers act, Vertex Maps, new Cloner modes, nine new effectors, the
Matrix, Text Clones, Fracture and Trails, and results that remember earlier
frames. Every 1.0 – 1.3 document opens as before (1.3 effectors' falloffs
become fields that act exactly the same).

- **Fields** — field objects say where and how much an effector works:
  Linear, Sphere, Box, Cylinder, Cone, Torus and Radial shapes, and Random,
  Noise and Formula sources, each with its remapping (strength, invert,
  offsets, range, steps). An effector's new **Fields** tab stacks fields and
  modifiers (Solid, Clamp, Remap, Quantize, Invert) with blend modes and
  opacity, and **Show Values** colours its clones by the result. A Formula
  field reads an expression of the clone's place, number and the time, with
  mistakes shown where they are. Fields replace the effectors' single
  falloff: a 1.3 effector's falloff opens as one field of the same shape and
  moves its clones exactly as before. Deformers have a Fields tab too: a
  Bend can bend only what lies inside a field. A **Picture** field reads a
  texture's brightness.
- **Vertex Maps** — a new tag keeps a weight per point (from the selected
  points, or made by fields every frame); a deformer's Vertex Map layer
  bends each point only as much as its weight says. The weights follow the
  points through modelling; Mesh ▸ Vertex Map selects by weight, sets
  weights from the selection, inverts and clears them.
- **Point Offsets** — a deformer that keeps hand edits of a deformed shape:
  with it under an object, Points mode shows the deformed points, and
  moving them is kept as offsets while the other deformers stay live.
- **Cloner** — new modes: **Along Spline** (by count, evenly or every so
  many centimetres, slid along by an animatable offset), **Honeycomb**
  (offset rows, in a rectangle or a circle) and, in Object mode, clones
  scattered over a surface by area. A **Clone Selection** tag keeps clones
  picked by hand in the view; an effector's Clone Selection layer limits it
  to them. Effectors can add **weight** to clones and **hide** or show them;
  a Formula field reads each clone's place in the layout (`u`, `v`).
- **Effectors** — nine more: **Picture** (a texture says how much, and can
  colour the clones), **Formula**, **Step** (more on each next clone),
  **Time** (keeps turning or moving without keys), **Look At**, **Spacing**
  (pushes crowded clones apart, shrinks or hides them), **Volume** (only
  inside an object), **Along Spline** and **Copy From** (another Cloner's
  placements). Each works through its fields and Clone Selections like the
  Plain effector.
- **Matrix** — a Cloner's layout and effectors without shapes: a Cloner
  in Object mode or a Copy From effector uses its places.
- **Text Clones** — extruded text whose letters, words or lines are clones
  that effectors move one by one.
- **Fracture** — the objects under it become pieces that effectors push
  and Dynamics drop: their separate parts, or a shatter into Voronoi cells
  cut exactly, every piece closed, the inside faces in their own material.
- **Delay, Decay and Trails** — results that remember earlier frames: a
  Delay effector makes clones follow late or spring after their effectors;
  Delay and Decay field layers make values arrive late or fade slowly;
  Trails draws the paths objects and clones travel (or joins clones into a
  curve). They are worked out from the start frame, so playing, scrubbing
  and rendering agree.
- **Files** — documents are saved in `.g4d` format version 7, which holds
  everything above; it is frozen with this release. Every earlier file opens
  unchanged; Grid4D 1.3 cannot open version 7 files and says they come from
  a newer Grid4D.
- **Interface** — the effectors share one toolbar button that lists them
  all.

## [1.3.0] - 2026-11-26

Modelling: live Booleans, Symmetry, Instances, Join and Reduce; Spline
Booleans; soft selection, Slide and new modelling tools; edge creases, hard
edges and weighted normals; six new deformers. Every 1.0, 1.1 and 1.2
document opens as before.

- **Boolean** — a new generator combines its first two children as solids,
  live: Subtract (holes and cut-outs), Union, Intersect, or Without (the
  first's surface outside the second, left open). Either input may be a
  group or another generator (a Boolean of a Boolean); cut faces are merged
  back into clean polygons with their texture coordinates; Make Editable
  leaves the cut edges selected. Coplanar faces, shared edges and touching
  shapes are handled exactly. A very heavy Boolean keeps its last result
  while you drag and updates when you let go.
- **Symmetry, Instance and Join** — three new objects. The Symmetry shows
  its children with their mirror image, welded at the mirror plane, while
  you keep modelling the half. The Instance shows another object again at
  its own place without copying it (a thousand cost almost nothing). The
  Join merges its children into one mesh, so another generator can take
  them as one: a Subdivision Surface over separate parts, a Boolean cutting
  with several shapes.
- **Spline Boolean** — closed splines combined as flat shapes, live:
  Union, Subtract, Intersect or Exclusive. The result is a spline that an
  Extrude, Lathe, Sweep or Loft takes like any other: a plate with holes, a
  logo outline. Make Editable turns it into an editable spline.
- **Reduce** — its children with fewer polygons, keeping their shape, their
  open borders and their texture seams. After the first calculation,
  dragging Keep is immediate; Keep can be animated.
- **Soft selection** — moving, scaling or rotating points, edges or
  polygons can pull the points around them along, less the farther they
  are (a radius, four falloffs, distance through space or along the
  surface); the points it reaches are tinted before you drag. Tweak uses it
  too.
- **Slide** — a new tool (Mesh ▸ Slide) moves points along their edges and
  edge loops across their neighbours, keeping the surface's shape;
  optionally along the curve, or leaving the loop and sliding a new one.
- **More modelling tools** — **Plane Cut** cuts an object with one or more
  parallel planes (optionally splitting it); the **Polygon Pen** draws new
  polygons on points, edges or the surface, and pulls quads out of open
  edges; **Extrude along Spline** extrudes polygons along a spline's shape
  with twist and taper; **Mirror** and **Array** mirror or repeat polygons
  inside an object. **Bevel** gains a Custom profile (with Chamfer, Step
  and Cove presets) and Patch mitres that turn a rounded profile round a
  corner.
- **Creases, hard edges, weighted normals** — edges of a Subdivision
  Surface's cage can be creased (Mesh ▸ Crease) so they stay sharp; edges
  can be made hard (Mesh ▸ Normals) so the shading splits along them, also
  in exported files; the Phong tag's Weighted Normals keep large flat faces
  flat next to bevels. A Boolean can mark its cut edges hard, and the
  Reduce keeps hard edges.
- **Six new deformers** — **Wrap** lays a flat object round a cylinder or a
  sphere; **Follow Spline** lays an object along a spline (animate Path
  Offset to send it along); **Displace** pushes points by noise or by a
  picture's brightness; **Project to Surface** pulls an object onto
  another; **Smooth** evens out points, keeping volume and borders if
  asked; **Explode** flings polygons apart as its Strength rises.
- **Fixes** — an empty object link (an Instance's reference, a deformer's
  spline or target) reads "None" in the chosen language; the Boolean's
  warning wraps instead of running out of the Attribute Manager. The `url`
  library is updated to 2.5.9 for RUSTSEC-2026-0592 (Grid4D itself never
  reads a URL it was given).
- **Files** — documents are saved in `.g4d` format version 6, which holds
  the Boolean, Symmetry, Instance, Join, Spline Boolean and Reduce, creases,
  hard edges, weighted normals and the new deformers, and is now final
  (frozen). Every earlier file opens unchanged; Grid4D 1.2 cannot open
  version 6 files and says they come from a newer Grid4D.

## [1.2.0] - 2026-11-09

Render quality: area lights, a daylight sky and HDR surroundings, light
linking, depth of field and motion blur, render passes in multi-layer
OpenEXR, adaptive sampling and a denoiser, a render region, a Render Queue,
an interactive Render View, subsurface scattering and displacement. Every
1.0 and 1.1 document opens and renders as before; new documents start with
adaptive sampling and the denoiser on.

- **Glowing surfaces light the scene** — in renders, surfaces whose
  material has Emission are now real light sources, sampled like lights:
  soft light from a glowing panel or screen with far less noise. Render
  Settings ▸ Sampling gains *Emissive Surfaces Light the Scene* and *Clamp
  Indirect* (both on; off gives 1.1's behaviour). Scenes without glowing
  surfaces render exactly as before.
- **Area lights** — a fourth light type shines from a shape: a rectangle,
  a disc, a sphere or a tube, with its size, optionally seen in renders and
  reflections, one- or two-sided. Soft light and shadows from the shape; a
  larger light is softer, not brighter. The viewport draws the shape and
  lights the scene approximately; glTF export writes a spot or point light.
- **Sky and Environment** — two new objects surround the scene: a daylight
  Sky with its sun (placed by elevation and azimuth or by turning the
  object; haze, size and brightness of the sun) and an Environment showing
  a panorama picture, best an HDR or EXR. They light renders from every
  direction — a bright window or the sun in a panorama is sampled where it
  is, so its shadows come out clean — show behind the scene and in
  reflections, and in the viewport show as the background and light the
  objects softly; the Sky's sun lights and shadows the view like an
  Infinite light. The topmost visible one is used. View ▸ Filter ▸ Sky
  hides the background in a view.
- **Light linking** — a light can light only the objects in its list
  (Include) or everything but them (Exclude), children included; objects
  it does not light cast no shadow of it, in renders and in the viewport.
  Lights, Skies and Environments have a Light Group name.
- **Depth of field and motion blur** — a camera object has a lens: Depth
  of Field with a focus distance or a focus object, F-Stop and a round or
  bladed aperture (out-of-focus highlights take its shape); and a shutter
  (how long, centred on the frame or opening or closing at it). With Motion
  Blur on in the Render Settings, moving objects, deforming and simulated
  surfaces, clones and the camera itself smear over the shutter time.
  Renders without them come out exactly as before.
- **Render passes** — Render Settings ▸ Passes picks pieces of the picture
  to save beside it for compositing: Alpha, Depth, Normal, Position,
  Albedo, Emission, Background, Diffuse and Specular (direct and indirect),
  Transmission, Object and Material IDs, and one pass per light group. The
  lighting passes, and the light-group passes, add up to the picture. With
  OpenEXR they all go into the one file (half-float colour, float data,
  the IDs' names listed in the file); with PNG each can be a file of its
  own. The Picture Viewer shows any pass of a render. Renders without
  passes come out exactly as before.
- **Adaptive sampling** — Render Settings ▸ Sampling ▸ Adaptive spends
  samples where the picture is still noisy: every pixel gets Minimum
  Samples, then pixels whose noise is below the Noise Threshold stop and
  the rest get more, up to Samples. On for new documents (with up to 128
  samples); documents from earlier versions keep it off. The Picture
  Viewer shows the samples per pixel on average and as a map.
- **Denoiser** — Render Settings ▸ Sampling ▸ Denoise cleans finished
  renders of the noise that is left (and, if asked, the Render View),
  guided by each pixel's surface colour, direction and distance so edges,
  textures and shadows stay; Denoise Strength blends it with the original.
  On for new documents; the picture before denoising is kept as a pass.
- **Subsurface scattering** — a material's Subsurface lets light go in,
  wander and come out elsewhere: skin, wax, marble and leaves glow at thin
  edges and look soft. Subsurface Color and a radius per colour say what
  colour comes back and how far light travels. Renders show it; the
  viewport shows a softer matte shading.
- **Displacement** — a material's Bump picture can move the surface in
  renders (Displace in Renders, Mid Level, Subdivision): bricks, rocks and
  carving cast shadows and show in silhouette. Render Settings ▸ Sampling
  ▸ Triangle Budget keeps renders within memory. OBJ `disp` reads and
  writes it.
- **Interactive Render View** — the Render View (Ctrl+R) keeps rendering
  while you work: orbiting re-renders at once from the scene already
  prepared, edits prepare it again in the background, and the old picture
  stays until a quick first one of the new arrives, so the view never goes
  blank. Render ▸ Interactive Render View turns it off (1.1's behaviour).
- **Render region** — Render ▸ Render Region: drag a rectangle in the
  view and the Render View renders only inside it; drag its edges to
  change it. Saved with the document; with Use for Final Render, final
  renders render only the region too.
- **Render Queue** — Render ▸ Render Queue… renders saved documents one
  after another in the background: whole documents, all their takes or
  chosen ones, their own frames or output; Stop and Start go on from the
  first missing frame; a document that cannot be read is an error and the
  queue goes on. The list is kept between sessions.
- **Faster renders** — the renderer's ray-casting hierarchy is built by the
  surface-area heuristic: the same pictures 20 – 40 % sooner.
- **Merge** — an Environment's picture, lights' links and cameras' focus
  objects survive merging.
- **Renders** — lights that are sampled directly (glowing surfaces, area
  lights) no longer lose a little light at the last bounce.
- **Files** — documents are saved in `.g4d` format version 5, which holds
  Grid4D 1.2's additions as they come. Every earlier file opens unchanged;
  Grid4D 1.1 cannot open version 5 files and says they come from a newer
  Grid4D.

## [1.1.0] - 2026-11-07

Materials, UVs and textures: pictures on every channel of a material, UVs on
everything with a UV Editor and unwrapping, textures in the viewport and in
renders, and materials with their pictures through glTF and OBJ.

- **UVs** — every primitive and generator (Extrude, Lathe, Sweep, Loft,
  Subdivision Surface) has texture coordinates, kept by Make Editable and
  written by glTF and OBJ export.
- **Textures** — a Texture Manager lists the pictures a document uses (PNG,
  JPEG, TIFF, WebP, HDR, OpenEXR), loaded in the background: add them or drop
  them on the window, link them (paths inside the document's folder stay
  relative) or embed them in the document, relink missing ones, one by one
  or by folder. Missing pictures never stop a document from opening.
- **Material channels** — a material is now one set of channels: Base
  Color, Metallic, Roughness, Specular, Normal and Bump, Emission (with a
  strength), Opacity, Transmission and IOR, Clearcoat, Two-Sided; each can
  take a texture with its tiling, offset, range and strength, or Load… a
  picture straight onto it.
- **Material tags** — a tag now says how its material lies on the object:
  UV, Box, Spherical, Cylindrical, Flat or Camera projection, with offset,
  tiling, rotation and a placement that fits the object or is set by hand.
  An object can carry several Material tags, one over the other (Shift +
  drop adds one); Bake to UVs writes a projection into a polygon object's
  UVs.
- **Material previews** — every material shows as a ball rendered by the
  path tracer, in the Material Manager and the Attribute Manager, made in
  the background and again after each change.
- **Textures in the viewport** — Base Color, Metallic, Roughness, Specular,
  Emission, Normal and Bump pictures and Opacity cut-outs show in the
  viewport through each object's Material tags and their projections, one
  layer over another; missing pictures show as a magenta checker.
- **UV Editor** — a pane (Window ▸ UV Editor; beside the viewport in the
  Modeling layout) that shows the active object's UVs over its picture,
  coloured by stretch if asked, with seams; selection is shared with the
  viewport (double-click selects an island); Move, Scale and Rotate drag
  UVs; H / S frame.
- **UV tools** — Mesh ▸ UV unwraps a polygon object's selected polygons
  (cutting along seams, flattening each piece with little stretching and
  packing the pieces), relaxes, packs islands, projects, flips and marks or
  clears seams; seams are saved with the object and survive modelling.
- **Textures in renders** — renders and preview balls show every channel's
  picture through the Material tags, normal and bump pictures, Opacity
  cut-outs (shadows pass through them too), glass that bends light by its
  IOR and casts lighter, tinted shadows, and a clear coat; Camera
  projections look through their camera object.
- **glTF materials and pictures** — glTF files bring their pictures (inside
  the file or next to it) on every channel glTF has, with their offset and
  scale, transmission, IOR, specular, clear coat and emission strength;
  export writes them all, the pictures inside the file. A channel texture
  can read a picture's red, green, blue or alpha (glTF packs roughness and
  metallic in one picture). Merging a document brings its pictures too.
- **OBJ materials and pictures** — `.mtl` files bring and take their
  pictures (colour, emission, cut-out, bump, normal, roughness, metallic)
  with their scale, offset and picture channel, and the PBR numbers
  (roughness, metallic, clear coat, IOR); embedded pictures are written
  next to an exported OBJ.
- **Files** — documents are saved in `.g4d` format version 4, now final
  (frozen like version 3). Every file of Grid4D 1.0 (version 3) opens
  unchanged; Grid4D 1.0 cannot open version 4 files and says they come from
  a newer Grid4D.

## [1.0.0] - 2026-11-02

The first stable release: installable packages for Windows, macOS and Linux,
a frozen and documented file format, and everything below.

**What is in it**

- **Modelling** — parametric primitives; polygon modelling with Points,
  Edges and Polygons modes (extrude, inset, bevel, bridge, loop and line
  cuts, weld, melt, dissolve, connect, optimize; loop, ring, grow, shrink and
  connected selections); snapping; Subdivision Surfaces.
- **Splines** — spline primitives, the Pen, point and handle editing;
  Extrude, Lathe, Sweep and Loft; 3D text.
- **Deformers and motion graphics** — Bend, Twist, Taper, Bulge and FFD; a
  Cloner (linear, radial, grid, on a surface) with Plain and Random effectors.
- **Animation** — keys on transforms and object parameters, Autokeying, the
  timeline and an F-Curve editor.
- **Simulation** — rigid and collider bodies on objects and clones, cached
  and saved with the document.
- **Rendering** — materials and lights; a viewport with display modes,
  shadows, ambient occlusion, up to four views and scene cameras; a path
  tracer with an interactive Render View, a Picture Viewer, and stills and
  animations to PNG or OpenEXR.
- **Workspace** — dockable layouts, Layers and Takes, Preferences (units,
  undo depth, autosave, Dark / Darker / Light), English and Greek.
- **Files** — the `.g4d` format, version 3, frozen and documented
  ([`docs/FILE_FORMAT.md`](docs/FILE_FORMAT.md)); glTF 2.0 and OBJ import
  and export.
- **Extending** — Rhai scripts with a Script Manager; plugins written in Rust.
- **Dependability** — undo for every change; autosave with recovery after a
  crash; local crash reports (never sent anywhere); a measured performance
  budget ([`docs/performance.md`](docs/performance.md)).

**Since 1.0.0-rc.1** — the documentation for 1.0: a new README with fresh
pictures, this changelog, a review of names and wording.

**Installing** — download the package for your system from the release's
files. They are not code-signed yet: on Windows choose *More info ▸ Run
anyway*; on macOS right-click `Grid4D.app` and choose *Open*. Every
download's SHA-256 is in `SHA256SUMS.txt`.

## [1.0.0-rc.1] - 2026-11-02

The first release candidate: the packages for Windows (`.zip`, `.msi`),
macOS (`.dmg`, Apple silicon and Intel) and Linux (`.tar.gz`, AppImage), built
by the release workflow, for trying everything before 1.0.

## The road to 1.0

Before 1.0 Grid4D was built in phases, one version each; the details are in
the [progress log](docs/progress.md).

| Version | What it brought |
|---------|-----------------|
| 1.0 (Phase 14) | Stabilisation: supply-chain checks, the frozen file format with property tests and fuzzing, robustness (crash reports, failures told in words), the performance budget measured, interface tests, packages and the release workflow |
| 0.13 (Phase 13) | Plugins built in through a plugin API; Rhai scripts as one undo step; the Script Manager |
| 0.12 (Phase 12) | Docking layouts, Preferences, Layers, Takes, the interface in Greek |
| 0.11 (Phase 11) | Rigid-body simulation on objects and clones |
| 0.10 (Phase 10) | Animated object parameters; deformers; Current State to Object; the Cloner and effectors |
| 0.9 (Phase 9) | Splines, the Pen, Extrude / Lathe / Sweep / Loft, text |
| 0.8 (Phase 8) | The path tracer: Render View, Picture Viewer, PNG and OpenEXR |
| 0.7 (Phase 7) | Scene cameras, four views, display modes, lights, snapping |
| 0.6 (Phase 6) | Keyframes and F-curves, tags, materials, the Coordinate and Material Managers |
| 0.5 (Phase 5) | glTF 2.0 and OBJ import and export |
| 0.4 (Phase 4) | Polygon modelling and the Subdivision Surface |
| 0.3 (Phase 3) | Primitives with segments, Make Editable, the offscreen viewport |
| 0.2 (Phases 1 – 2) | Undo and redo; saving and opening documents |
| 0.1 | The editor shell: layout, viewport, Object and Attribute Managers |
