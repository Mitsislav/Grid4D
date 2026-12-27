# Grid4D User Manual

How to use Grid4D, feature by feature. This manual describes what the current build
does; features that are planned but not there yet are marked *planned*. The
screenshots come from the application itself.

> Grid4D follows the workflow of Cinema 4D's Standard layout, so the names of tools
> and shortcuts will feel familiar to Cinema 4D users. It is an independent project,
> not affiliated with or endorsed by Maxon; Cinema 4D is a trademark of Maxon
> Computer GmbH.

**Contents**

1. [Getting started](#1-getting-started)
2. [The workspace](#2-the-workspace)
3. [Navigating the viewport](#3-navigating-the-viewport)
4. [Creating objects](#4-creating-objects)
5. [Selecting and transforming objects](#5-selecting-and-transforming-objects)
6. [The Object Manager](#6-the-object-manager)
7. [The Attribute Manager](#7-the-attribute-manager)
8. [Undo and redo](#8-undo-and-redo)
9. [Files](#9-files)
10. [Timeline and playback](#10-timeline-and-playback)
11. [Polygon modelling](#11-polygon-modelling)
    · [Sculpt](#1112-sculpt)
    · [Paint](#1115-paint-vertex-colours)
    · [Creature walkthrough](#1117-sculpt-and-paint-a-creature)
12. [Generators: Subdivision Surface, Boolean, Symmetry, Instance, Join and Reduce](#12-generators-subdivision-surface-boolean-symmetry-instance-join-and-reduce)
13. [Splines](#13-splines)
14. [Deformers](#14-deformers)
15. [The Cloner](#15-the-cloner)
16. [Simulation](#16-simulation)
17. [Snapping](#17-snapping)
18. [Tags](#18-tags)
19. [Materials and textures](#19-materials-and-textures)
20. [Rendering](#20-rendering)
21. [Plugins](#21-plugins)
22. [Scripts](#22-scripts)
23. [Keyboard shortcuts](#23-keyboard-shortcuts)
24. [Characters](#24-characters)
25. [Limitations and what is planned](#25-limitations-and-what-is-planned)

---

## 1. Getting started

**Requirements:** a graphics card with Vulkan, Direct3D 12 or Metal support (any GPU
from the last decade). Grid4D runs on Windows, Linux and macOS. If it cannot
start its graphics (no driver, an unsupported card, a remote session without
graphics), it says so in a message, **Grid4D Cannot Start**, with the reason,
instead of closing silently; updating the graphics driver often helps.

**Installing.** Download the package for your system from the project's
GitHub Releases (or its itch.io page):

| System | Download | How |
|--------|----------|-----|
| Windows 10 or later | `…-windows-x64.msi` | Run it: Grid4D goes into *Program Files* with a Start menu entry, and `.g4d` files open with it. Remove it from *Settings ▸ Apps*. |
| | `…-windows-x64.zip` | Unpack it anywhere and run `grid4d.exe` — nothing is installed. |
| macOS 11 or later | `…-macos-universal.dmg` | Open it and drag **Grid4D** into *Applications*. Runs on Apple silicon and Intel Macs. |
| Linux | `…-linux-x64.AppImage` | Make it executable (`chmod +x`) and run it. |
| | `…-linux-x64.tar.gz` | Unpack it and run `grid4d`; the folder also holds the icons, a `.desktop` launcher and the `.g4d` MIME type to install if you like. |

The packages are not code-signed yet, so the first start asks for a
confirmation: on Windows, if SmartScreen says the publisher is unknown,
choose **More info ▸ Run anyway**; on macOS, if it says the app cannot be
checked, right-click **Grid4D** in *Applications* and choose **Open**, then
**Open** again (once). `SHA256SUMS.txt` beside the downloads lists every
file's checksum.

Your settings, scripts and recovery copies are kept in your user data folder
([§2.2](#22-preferences)), not with the program, so they survive updates and
reinstalls.

**Running from source** (needs the Rust toolchain, 1.95 or newer):

```bash
cargo run --release
```

**Opening a document directly:** pass its path, e.g. `grid4d scene.g4d`. This is
also what "Open with" and file associations use: with the Windows installer
or the Linux launcher, double-clicking a `.g4d` file opens it in Grid4D. On
macOS, double-clicking starts Grid4D; open the file with **File ▸ Open** or
drop it on the window.

Grid4D starts maximized with a small demo scene (a cube, a sphere, a group with a
cylinder and a box, a light and a camera), so there is something to try right away.
For something that moves, choose a scene from **File ▸ New from Example**
([§9.4](#94-starter-scenes)).
Window size, panel sizes and the list of recent files are remembered between
sessions.

## 2. The workspace

![The Grid4D workspace](images/manual/workspace.png)

| # | Area | What it is for |
|---|------|----------------|
| 1 | **Menu bar** | Every command: File, Edit, Create, Modes, Select, Tools, Mesh, Animate, Window, Help. |
| 2 | **Command palette** | Undo/redo, the selection tools, Move/Scale/Rotate, axis locks, World/Object coordinates, render buttons (Render View, Render to Picture Viewer, Render Settings) and buttons that create objects. |
| 3 | **Mode palette** | Make Editable, then the four modes: Model, Points, Edges, Polygons; the snapping toggle ([§17](#17-snapping)). |
| 4 | **Viewport** | The 3D view of the scene, or up to four views ([§3.2](#32-several-views-top-front-and-side)). Each view's header has the View, Cameras, Display, Options, Filter and Panel menus and three navigation icons. |
| 5 | **Object Manager** | The scene's objects as a hierarchy. |
| 6 | **Attribute Manager** | The parameters of the selected object, or the options of the current tool. |
| 7 | **Timeline** | The current frame, playback and the frame range. |
| 8 | **Status bar** | A hint for whatever is under the cursor, the object count and the graphics adapter. |

The panels resize with the window. Drag the border between the viewport and the
managers to make them wider.

![The command palette](images/manual/toolbar.png)

**Hover any button or menu entry**: its tooltip and the status bar explain it.

### 2.1 Arranging the panels and layouts

The viewport and the managers (Objects, Takes, Attributes, Coordinates, Layers,
Timeline, Dope Sheet, F-Curve, Materials, Textures, UV Editor and Brushes) are
**panels** you can move around. Every panel except the viewport has a tab with
its name.

![The Modeling layout with the Window menu open: the panels that are showing are highlighted](images/manual/workspace-layouts.png)

- **Move a panel:** drag its tab. Drop it on another group's tabs to add it
  there as a tab; drop it on the edge of a panel to split that panel and put it
  on that side.
- **Resize:** drag the line between two panels.
- **Close a panel:** click the **×** on its tab (the viewport cannot be closed).
- **Open a panel again:** choose it in the **Window** menu. It comes back as a
  tab beside the panels it usually sits with; if it is open, its tab comes to
  the front. The panels that are showing are highlighted in the menu.
- **Layouts:** the **Layout** menu at the right end of the menu bar switches
  the whole arrangement:
  - **Standard** — the Object Manager above the Attribute Manager on the right,
    the timeline under the viewport;
  - **Modeling** — a larger viewport, the Attribute and Coordinate Managers side
    by side, the Material and Texture Managers as tabs beside the Object Manager
    and a short timeline;
  - **Animate** — the F-Curve editor large under the viewport, with the Dope
    Sheet, the timeline and the Material and Texture Managers as its tabs.
  - **Sculpt** opens Brushes on the left, places the Object and Attribute
    Managers on the right and activates the Sculpt tool.
- **Window ▸ Reset Layout** puts the current layout back the way it was before
  you moved anything.

Grid4D remembers your arrangement and opens with it the next time.

The shortcuts that show a manager (**Shift+F2** Material Manager, **Shift+F5**
Attribute Manager, **Shift+F7** Coordinate Manager, **Tab** over the timeline,
the Dope Sheet or the F-Curve editor) bring its tab to the front, opening it if it
was closed.

### 2.2 Preferences

**Edit ▸ Preferences…** opens your settings. They are yours, not the
document's: they apply to every document and Grid4D keeps them between runs.
Changes take effect at once; close the window with its **×**.

![Preferences with lengths in metres: the Cube's position reads 1 m and the view's grid spacing 1 m; the grid is off for the views](images/manual/preferences.png)

- **Interface ▸ Language** — **English** (the default) or **Ελληνικά**
  (Greek). The menus, managers, tooltips, dialogs and the status bar switch
  at once, no restart needed. Your documents do not change: object, material,
  layer and take names stay as you typed them, and a new cube is still
  called "Cube", so files read the same in either language. This manual is
  in English.

  ![The interface in Greek](images/manual/language.png)
- **Interface ▸ Theme** — **Dark** (the usual look), **Darker** (deeper
  greys, for dim rooms) or **Light** (light panels and dark text). The 3D view
  keeps its grey in every theme, so objects, the grid and the handles look the
  same.

  ![The Light theme](images/manual/themes.png)
- **Units ▸ Length Unit** — Centimetres, Metres, Millimetres, Inches or Feet.
  Every length field (positions, sizes, radii, offsets, the Coordinate Manager,
  speeds and gravity) and the view's *Grid Spacing* show that unit. A number you
  type is in that unit; type a unit after it to use another one: `2 m`, `15mm`,
  `3 in`. Your documents do not change — only how their lengths read.
- **Undo ▸ Undo Depth** — how many steps **Undo** can go back (1 – 10 000,
  100 at first). Lowering it forgets the oldest steps at once.
- **Render ▸ Render With** — what renders your final pictures: **Automatic**
  (your graphics card when it can, else the processor), **Graphics Card** or
  **Processor**. The picture is the same either way; the card is usually
  several times faster. More in [§20.7](#207-rendering-with-the-graphics-card).
- **Autosave** — while a document has unsaved changes, Grid4D keeps a recovery
  copy of it, renewed **Every** few minutes (5 at first). It never touches your
  own file, and it is deleted when you save or when Grid4D closes normally.
  If a copy cannot be written (a full disk, say), **Autosave Failed** tells
  you once, so you know to save your work yourself.

Settings, recovery copies, scripts and crash reports live in Grid4D's **data
folder** (on Windows `%APPDATA%\grid4d\data`, on Linux
`~/.local/share/grid4d`, on macOS `~/Library/Application Support/grid4d`).
If Grid4D cannot write there, it still starts and says so in **Data Folder
Unavailable**: in that session, nothing of those is kept.
- **Views** — the **Shading** and whether the **Grid**, **World Axis** and
  **HUD** show in the views when Grid4D starts. **Apply to Views** gives the
  open views these settings now.

## 3. Navigating the viewport

| Action | Mouse | Alternative |
|--------|-------|-------------|
| Orbit around the scene | **Alt + left drag** | Drag the circular-arrow icon at the top right of the viewport header |
| Pan | **Alt + middle drag** or **middle drag** | Drag the cross icon in the header |
| Zoom | **Alt + right drag** or **mouse wheel** | Drag the magnifier icon in the header |
| Frame the whole scene | **H** | View ▸ Frame Scene |
| Frame the selected objects | **O** | View ▸ Frame Selected Objects |
| Back to the default view | | View ▸ Reset View |

- **Filter** (viewport header) turns the grid, the axis triad (bottom left), the
  HUD and kinds of objects on or off ([§3.4](#34-the-filter-menu)). The HUD shows
  the grid spacing, which adapts to the zoom (1, 10, 100 cm …).
- Units are centimetres; Y points up.

### 3.1 Looking through a camera

The viewport has its own camera (the *default camera*). It can also look through a
camera object of the scene, or through any object. With several views
([§3.2](#32-several-views-top-front-and-side)), this is offered in View 1, the
perspective view at the top left.

![The Cameras menu: Default Camera, Use Camera with the scene's cameras, and Selected Object as Camera](images/manual/cameras_menu.png)

- **Cameras ▸ Use Camera ▸** *a camera*: the view looks through that camera — from
  its position, along its viewing direction, with its bank and field of view. The
  view's title shows the camera's name.
- **Double-click a camera's icon** in the Object Manager to look through it; the
  icon of the camera in use is highlighted. Double-click it again to go back.
- **Cameras ▸ Selected Object as Camera** looks along the active object's −Z axis
  (for example, to see what a light points at). The view keeps its own field of
  view.
- **Cameras ▸ Default Camera** goes back to the view's own camera, where you left
  it.

![Looking through the scene's Camera; its icon in the Object Manager is highlighted](images/manual/camera_view.png)

While the view looks through a camera, **navigating moves the camera**: orbit, pan,
zoom and H / O framing change its position and direction, like moving it with the
gizmo. Each gesture is one undo step. On an animated camera the change is
temporary until you record it, or becomes a key with Autokeying
([§10.2](#102-recording-keys)). A Protection tag on the camera's position or
rotation keeps it — and the view — where it is. An animated camera, or one with a
Target or an Along Path tag ([§18.4](#184-along-path)), is followed while the
animation plays.

Every camera that the view is not looking through is drawn with a **wire pyramid**
showing what it sees (its field of view, at the view's proportions), with a small
triangle marking its top. Selected cameras are drawn in orange.

A **new camera** (Create ▸ Object ▸ Camera) is placed where the view is, looking
the same way, with the same bank and field of view, and focused at the point the
view orbits around.

**Depth of field and motion blur.** A camera object's Object tab also holds its
lens and shutter, which renders use (the viewport stays sharp):

| Setting | What it does |
|---------|--------------|
| Focal Length | Shown for orientation: the lens a 36 × 24 mm camera would need for this field of view. |
| Depth of Field | Renders through a lens with an opening: only what is at the focus distance is sharp. Off (the default): everything is sharp. |
| Focus Object | Focuses on this object, wherever it goes (its distance along the camera's view). |
| Focus Distance | Without a Focus Object: how far ahead the sharp plane lies. |
| F-Stop | The opening: a smaller number gives a shallower depth of field (more blur). As on a real camera, the blur depends on the scene's size: f/2.8 on a 50 mm lens blurs a lot at a few metres. It never changes the brightness. |
| Blades | The opening's shape: 0 is round; 3 or more make a polygon, which out-of-focus highlights take. **Blade Rotation** turns it. |
| Shutter | How long the shutter stays open, in frames: 0.5 (the default) is a classic 180° film shutter; longer smears more. |
| Shutter Position | **Centred** on the frame, **Opening** at it (the smear trails ahead) or **Closing** at it (the smear trails behind). |

The selected camera's pyramid shows its sharp plane as a rectangle, and a
dashed line to its Focus Object. Focus Distance, F-Stop and Blade Rotation can
be animated (a focus pull). The shutter takes effect when **Motion Blur** is
on in the Render Settings ([§20.1](#201-render-settings)); renders through the
view's own camera use a half-frame shutter, centred.

![A render through a six-bladed lens focused on the grey ball (near and far glowing beads blur into hexagons), and a wheel turning during the shutter (its spokes smear into fans)](images/manual/render-lens.png)

### 3.2 Several views: top, front and side

The viewport can show **four views** at once — a perspective view and exact top,
side and front views — to model from several sides.

![Four views: Perspective, Top, Right and Front, with the Cylinder selected in all of them](images/manual/four_views.png)

| View | Shows | Where |
|------|-------|-------|
| View 1 | Perspective | top left |
| View 2 | Top | top right |
| View 3 | Right | bottom left |
| View 4 | Front | bottom right |

- **F5** (or **Panel ▸ All Views**) shows the four views; **F1**–**F4** (Panel ▸
  View 1 … View 4) show one of them alone, filling the viewport.
- **Middle-click a view** (without dragging) to show it alone, and middle-click
  again to put it back among the others.
- **Panel** also offers *Single View*, *2 Views Stacked* (views 1 and 2, one above
  the other) and *2 Views Side-by-Side*. The viewport starts as a single
  perspective view.

![The Panel menu](images/manual/panel_menu.png)

**The active view** has a thin blue frame. It is the one you last clicked or
scrolled in: just click in another view to work there — the same click already
selects, starts a drag or uses the current tool. Selection, the gizmo, the
modelling tools and snapping work in every view; H, O and View ▸ Reset View act on
the active view.

**Each view's Cameras menu** chooses what it shows: *Perspective*, or one of the
orthographic projections *Top*, *Bottom*, *Front*, *Back*, *Left* and *Right*.

![A view's Cameras menu with the projections; Top is in use](images/manual/projections_menu.png)

The orthographic views look straight along a world axis, without perspective, so
sizes and distances can be compared directly (a cube is a square):

- **Front** looks along −Z, with X to the right and Y up; **Back** looks the other
  way. **Right** looks along −X (Z to the left), **Left** the other way. **Top**
  looks down, with X to the right and Z towards the bottom of the view; **Bottom**
  looks up.
- They **cannot orbit**: Alt + left drag pans in them. Panning (middle drag) and
  zooming (wheel, Alt + right drag) work as usual; zooming changes how much of the
  scene is in view.
- The **grid lies in the view's plane**: the XY plane in Front and Back, ZY in
  Left and Right, the ground (XZ) in Top and Bottom. Its axis lines keep their
  colours (X red, Y green, Z blue). Grid snapping uses that plane too.

Every view keeps **its own camera, display mode and Filter** (objects, grid, axis
triad, HUD), and shows its projection — or the name of the camera it looks through — at the top left.
When a view is too narrow for its menus and navigation icons, the icons are left
out; the mouse navigation works as always.

### 3.3 Display modes

Each view's **Display** menu chooses how it draws objects: smooth shading to
judge the form, lines to see how a mesh is built, boxes to keep a heavy scene
quick. Every view has its own mode, so the perspective view can stay shaded
while the top view shows lines.

![The Display menu](images/manual/display_menu.png)

The upper part chooses the **shading**:

| Mode | Shortcut | What you see |
|------|----------|--------------|
| Gouraud Shading | N~A | Smooth surfaces lit by the scene's lights — or by the default light when there are none (the default mode; [§4.1](#41-lights)). |
| Gouraud Shading (Lines) | N~B | The same, with lines over the surfaces. |
| Quick Shading | N~C | Lit by the default light only, whatever lights the scene has. |
| Quick Shading (Lines) | N~D | The same, with lines. |
| Constant Shading | N~E | Flat, in each object's colour, without light and shade. |
| Constant Shading (Lines) | | The same, with lines. |
| Hidden Line | N~F | Only lines, and only those not hidden behind a surface. |
| Lines | N~G | Only lines, all of them — you see through the objects. |

The lower part chooses **what is drawn** of each object:

- **Wireframe** (N~H): the object itself; its lines are the edges of its
  polygons (an n-gon shows its outline, not the triangles it is drawn with).
- **Box** (N~K): each object as a box around it — its bounding box, turned with
  the object. Shaded in a shaded mode, its twelve edges in Hidden Line or Lines.
  Handy when a scene is heavy. Clicking still selects the object by its real
  shape.

![Gouraud Shading (Lines), Constant Shading, Hidden Line, and Lines with Box](images/manual/display_modes.png)

Over shaded surfaces the lines are a dark shade of the object's colour; in
Hidden Line and Lines they take the object's colour. **Selected objects' lines
are orange.**

The N~ shortcuts change the **active view** (press N, then the letter; the
status bar lists the choices while it waits). The menu changes the view it
belongs to.

![Four views, each with its own mode: Gouraud Shading, Lines (Top), Gouraud Shading (Lines) (Right) and Hidden Line (Front)](images/manual/display_per_view.png)

### 3.4 The Filter menu

Each view's **Filter** menu chooses what that view shows — for example, no
cameras and lights while you model, or no grid and HUD for a clean picture.
Everything is shown in a new view.

![The Filter menu](images/manual/filter_menu.png)

- **Object types**: *Polygon* (polygon objects), *Generator* (the parametric
  objects: Cube, Sphere, …, and the Extrude, Lathe, Sweep and Loft),
  *Subdivision Surface*, *Spline*, *Deformer* (their boxes), *Joint* (joints and
  their bones), *Camera*, *Light* and *Sky* (a Sky's or Environment's background). A hidden
  type is neither drawn nor clickable in that view: clicks, rectangle selections
  and snapping go through it. Only the objects of that type are hidden, not their
  children. Hidden lights, skies and environments still light the view.
- **Elements**: *World Grid* (the grid), *World Axis* (the axis triad in the lower
  left corner) and *HUD* (the grid spacing in the lower right corner).
- Click an entry to turn it off or on. **Ctrl+click** shows only that entry and
  hides all the others. **All** shows everything again, **None** hides everything.
- An object you select in the Object Manager while its type is hidden still shows
  its gizmo, so you can move, scale or rotate it; in a component mode its points,
  edges and polygons still show.

![Generator hidden in the Top view only: its primitives are gone there, the other views still show them](images/manual/filter_views.png)

### 3.5 Shadows and ambient occlusion

Each view's **Options** menu has two effects that help judge how objects sit in
the scene. Both are off in a new view and switched per view.

![The Options menu](images/manual/options_menu.png)

**Shadows** — the scene's key light casts shadows: the first light in the
Object Manager whose **Shadow** setting is not *None* ([§4.1](#41-lights)). Set
*Shadow Maps (Soft)* or *Area* for a soft edge, *Raytraced (Hard)* for a sharp
one.

- Every light type casts: a Spot within its cone, an Infinite light over the
  whole scene, an Omni light in every direction.
- Shadows show in **Gouraud Shading** (with or without lines) — the mode lit by
  the scene's lights. Other lights light without shadows; light and camera
  markers cast none.

![Shadows off and on: a soft spot-light shadow behind each sphere](images/manual/shadows.png)

**SSAO** (ambient occlusion) — darkens the shading where surfaces come close:
where objects meet the floor, in inner corners and creases. It works in Gouraud
and Quick Shading. The grid does not count as a surface.

![An Omni light's hard shadows, without and with SSAO: the bases of the objects darken](images/manual/ssao.png)

Both cost some speed in big scenes; switch them on in one view and keep the
others plain.

### 3.6 How fast the view draws

**View ▸ Frame Time** (in any view's **View** menu) shows in the top-right
corner of the active view how long frames take. Choose it again to hide it;
it is off whenever Grid4D starts.

![The frame-time readout over a scene of 10 000 objects while it plays](images/manual/frame-time.png)

- **First line** — the time between frames and the frames per second, and
  the **worst** frame of about the last two seconds: a single slow frame (a
  hitch) shows there even when the average looks fine.
- **Second line** — which of the view's own jobs takes longest, and how
  long: **Evaluation** (animation, generators, deformers, clones),
  **Extraction** (sorting what to draw) or **Drawing** (sending it to the
  graphics card).
- The view only draws when something changes — orbiting, playing, editing.
  When nothing moves, the readout keeps its last values; pauses do not
  count. The rate cannot go above your display's refresh rate.

What to expect on a mid-range laptop (an RTX 3050): 10 000 objects playing,
or a single mesh of a million triangles, draw well above 60 frames a
second, and a 50 MB file opens in under two seconds.

## 4. Creating objects

Click a button on the right side of the command palette, or use **Create ▸ Object**:

| Object | Parameters (Attribute Manager ▸ Object) |
|--------|-------------------------------------------|
| Cube | Size X/Y/Z, Segments X/Y/Z |
| Sphere | Radius, Segments |
| Cylinder | Radius, Height, Rotation and Height segments |
| Plane | Width, Height, Width and Height segments |
| Cone | Top and Bottom radius, Height, segments |
| Torus | Ring radius, Pipe radius, Ring and Pipe segments |
| Disc | Inner and Outer radius, Disc and Rotation segments |
| Capsule | Radius, Height, Height, Cap and Rotation segments |
| Null | An empty object used to group others |
| Camera | Field of view; **created at the current view**, so it frames what you see |
| Light | Colour, Intensity, Type, cone and falloff ([§4.1](#41-lights)) |

New objects are named like Cinema 4D's (`Cube`, `Cube.1`, `Cube.2` …) and become
the selected object. These are **parametric** objects: change their parameters at
any time. To edit their points and polygons, make them editable
([§11.1](#111-make-editable)).

**Generators** (Create ▸ Generator, or the green buttons at the right end of the
command palette) build their shape from their children. The Subdivision Surface
smooths a polygon mesh ([§12](#12-generators-subdivision-surface-boolean-symmetry-instance-join-and-reduce)); the Extrude
turns a spline into a solid ([§13.4](#134-extrude-from-outline-to-solid)) and
the Lathe turns one around an axis ([§13.5](#135-lathe-turning-a-profile)) and
the Sweep moves one along another ([§13.6](#136-sweep-a-profile-along-a-path))
and the Loft stretches a skin over several ([§13.7](#137-loft-a-skin-over-sections)).
The Cloner repeats its children in a row, on a circle or in a grid
([§15](#15-the-cloner)).

**Splines** (Create ▸ Spline, or the circle button) are curves: Circle,
Rectangle, Arc, n-Side, Star, Helix and Flower ([§13](#13-splines)).

### 4.1 Lights

Light objects light the viewport in **Gouraud Shading** — where they are, which
way they point, their colour and strength. A scene without (visible) lights is lit
by the **default light**, which comes from over your shoulder and moves with the
view. **Quick Shading** always uses the default light ([§3.3](#33-display-modes)).

![A spot light shining down on spheres with chrome, glossy red and matte blue materials and a glowing cube; an Infinite light's arrow at the right](images/manual/lights_viewport.png)

The light's settings are on the Attribute Manager's **Object** tab:

![A Spot light's settings](images/manual/light_attributes.png)

| Setting | What it does |
|---------|--------------|
| Color, Intensity | The light's colour and strength (100 % is normal; up to 10 000 %). |
| Type | **Omni**: shines in every direction, like a bulb. **Spot**: shines in a cone. **Infinite**: shines in one direction everywhere, like the sun — only its rotation matters, not its position. **Area**: shines from a shape with a size — a softbox, a window, a strip light, a frosted bulb (see below). |
| Use Inner, Inner Angle, Outer Angle (Spot) | The **Outer Angle** is the cone's opening (default 30°). Inside the **Inner Angle** the light is at full strength; it fades out towards the outer angle. With **Use Inner** off, the whole cone is at full strength and its edge is sharp. |
| Shadow | **None** (the default): no shadow. **Shadow Maps (Soft)** and **Area**: a soft-edged shadow; **Raytraced (Hard)**: a sharp one. The viewport shows the shadow of one light, the first with a shadow, when Options ▸ Shadows is on ([§3.5](#35-shadows-and-ambient-occlusion)). |
| Falloff, Radius/Decay (Omni, Spot) | **None**: as strong at any distance (the default). **Linear**: fades out to nothing at the Radius/Decay distance. **Inverse Square**: exactly the set intensity at Radius/Decay, stronger nearer and weaker farther, like real light. |
| Shape, Size X, Size Y (Area) | **Rectangle** (Size X wide, Size Y high) and **Disc** (Size X across) lie in the light's X–Y plane and shine along its −Z axis; **Sphere** (Size X across) and **Tube** (Size X thick, Size Y long, along the light's Z axis) shine all round. |
| Visible in Render (Area) | The renderer shows the light's shape itself — seen by the camera and in reflections — at its brightness. Off (the default): it lights the scene but is not seen. |
| Two-Sided (Area: Rectangle, Disc) | Shines from both faces, each at full strength; off, only along −Z (it is dark from behind). |
| Linking | **Exclude** (the default): the light lights everything except the objects listed below. **Include**: it lights only the objects listed. |
| Objects | The objects the Linking applies to, each together with its children. Pick one from **Add…**; **×** takes it off the list. A deleted object shows as *(deleted)* and no longer counts. |
| Light Group | A name: lights (and Skies or Environments) with the same name form a group, which renders can output as a pass of its own (the **Light Groups** pass, [§20.1](#201-render-settings)). |

**Light linking.** An object a light does not light gets none of its light
and casts no shadow of it — useful to brighten one product without
flattening the backdrop, or to keep a rim light off the floor. Exclude with
an empty list (the default) lights everything. Renders and the viewport (in
Gouraud Shading, its shadow included) both follow the links. Up to 64 lights
in a scene can be linked; a further linked light lights everything.
Glowing materials, the Sky and the Environment always light everything.

![A light linked to exclude the blue ball: the red ball is lit and casts a shadow, the blue one gets none of the light and casts no shadow; the light's Linking, Objects and Light Group in the Attribute Manager](images/manual/light_linking.png)

**Area lights** give soft light and soft shadows: the larger the shape, the
softer they are. The **size does not change how much light it gives**: a
larger light is softer, not brighter. It falls off with distance by itself,
like real light, so it has no Falloff setting; at 500 cm a small area light
lights a surface facing it as brightly as an Omni light of the same
Intensity with Inverse Square falloff (at its default Radius/Decay of 500
cm), so switching a light's type keeps the scene about as bright. To make
one, create a light (**Create ▸ Light**) and set its **Type** to **Area**.
In the viewport an area light is drawn as its shape (with a short arrow when
it shines one way only) and lights the scene approximately, from the point of
the shape nearest each surface; renders show it exactly.

![A render lit only by area lights: a soft rectangle above, a disc from the left, a small visible sphere at the right and a visible tube behind the cube](images/manual/render-area-lights.png)

- Spot and Infinite lights shine along their **−Z axis**, like cameras look. Turn
  them with the Rotate tool or the Coordinates, or give them a **Target tag** to
  point them at an object ([§18.3](#183-target)). *Cameras ▸ Selected Object as
  Camera* shows what a light points at.
- In the viewport a **Spot** shows its cone, an **Infinite** light an arrow
  along its direction and an **Area** light its shape (orange when selected).
- A light hidden in the editor (the upper dot in the Object Manager) does not
  light the viewport.
- Sides that no light reaches keep a little soft light, so shapes stay readable.

**Materials** show in the lit viewport too ([§19](#19-materials-and-textures)): roughness sets
how sharp the highlights are, metals reflect in their own colour, and luminance
makes a surface glow whatever the light.

### 4.2 Sky and Environment

A **Sky** (**Create ▸ Sky**) surrounds the scene with an open daylight sky
and its sun; an **Environment** (**Create ▸ Environment**) surrounds it with
a photograph all round — a panorama, best an HDR or EXR file. Either one
lights the scene from every direction, shows behind it and in reflections,
and replaces the default light.

![The viewport with a Sky: the blue sky and its sun behind the objects, which are lit by it, and the Sky's settings in the Attribute Manager](images/manual/sky_viewport.png)

The Sky's settings (Object tab):

| Setting | What it does |
|---------|--------------|
| Sun Direction | **Elevation and Azimuth** (the default): the sun stands where the two angles below say. **From Object**: the sun shines along the Sky object's −Z axis — turn the object like an Infinite light. |
| Elevation | How high the sun stands, from −10° (just set) to 90° (straight up). |
| Azimuth | Its compass direction: 0° is along −Z, 90° along +X. |
| Turbidity | Haze, from 1.7 to 10: 2 is a clear mountain sky, 3 a clear day, 6 – 10 hazy. More haze whitens the sky and reddens and dims the sun. |
| Intensity | The brightness of sky and sun together. |
| Sun | The sun itself, as a light and as a disc in the sky. |
| Sun Size | The disc's size compared with the real sun's: larger gives softer shadows. |
| Sun Intensity | The sun's brightness on its own. |
| Visible to Camera | Renders show the sky where nothing else is. Off: the background stays transparent (for compositing); the sky still lights and reflects. |

The sun's colour follows its height and the haze: white at noon, golden low
down, red at sunset; below −2° it is gone, and the sky dims towards −10°.
Below the horizon the sky is a dim ground colour. High up, the sun lights a
white floor about as brightly as an Infinite light of 100 %.

The Environment's settings:

| Setting | What it does |
|---------|--------------|
| Texture | One of the document's textures (add the picture in the Texture Manager first, [§19.1](#191-textures-and-the-texture-manager)). It must be a **latitude-longitude** panorama, twice as wide as it is high. Without one the Environment is a plain grey. |
| Intensity | Its brightness. |
| Rotation | Turns the picture about the vertical axis; turning the Environment object turns it too. |
| Visible to Camera | As for the Sky. |
| Light Group | As for lights ([§4.1](#41-lights)); the Sky has it too. |

- **One at a time**: the first visible Sky or Environment in the Object
  Manager lights the scene; the others are ignored (their Attribute Manager
  says so). Hide one to try another.
- Where it stands and how large it is do not matter: it is infinitely far
  away.
- In the viewport, a **perspective** view shows it behind the objects in
  Gouraud and Quick Shading, and Gouraud Shading lights the objects with its
  soft light all round; the Sky's sun also lights and casts the view's
  shadow like an Infinite light. **View ▸ Filter ▸ Sky** hides the
  background in one view.
- Renders light the scene with it exactly: a bright window or sun in a
  panorama gives clean, sharp shadows even with few samples. **Auto Light**
  stays off while a Sky or Environment lights the scene.
- Elevation, Azimuth, Turbidity, Intensity and Rotation can be animated —
  a sun that sets over the frames, for instance.

![A render under a Sky in the afternoon, and the same objects lit by a studio panorama with one bright softbox](images/manual/render-sky-environment.png)

### 4.3 Plugins

**Create ▸ Plugins** lists the kinds of objects and deformers that plugins
add to Grid4D (it comes with a Gear and a Wave): see [Plugins](#21-plugins).

## 5. Selecting and transforming objects

**Selecting** (in Model mode):

- Click an object in the viewport or in the Object Manager.
- **Shift + click** adds to the selection, **Ctrl + click** toggles.
- Click empty space to deselect; **Ctrl+A** selects everything, **Ctrl+Shift+A**
  nothing.
- With the **Rectangle Selection** tool (**0**), drag a frame: objects whose origin
  is inside are selected.

The last object you selected is the **active** one: the gizmo and the Attribute
Manager work on it. Selected objects get orange corner brackets.

**Transforming:** pick **Move** (**E**), **Scale** (**T**) or **Rotate** (**R**),
then drag a handle of the gizmo.

![Move, Scale and Rotate gizmos](images/manual/gizmos.png)

- **Move**: drag an arrow to move along that axis. **Scale**: drag a handle with a
  square end. **Rotate**: drag a ring.
- The **X / Y / Z** buttons in the command palette lock axes. A disabled axis
  ignores the drag.
- The **World/Object** button next to them switches the gizmo between the world's
  axes and the object's own axes. Scale always uses the object's axes.
- **Alt + drag** always navigates, even over the gizmo.
- For exact values, type them in the Attribute Manager ([§7](#7-the-attribute-manager)).
- To place objects exactly on other objects or on the grid, turn on snapping
  (**Shift+S**, [§17](#17-snapping)).

Every drag is one undo step.

## 6. The Object Manager

![The Object Manager](images/manual/object-manager.png)

- **Hierarchy**: click the fold arrow to open or close a group.
- **Rename**: double-click the name, type, then press Enter (Esc cancels). Or
  right-click ▸ Rename.
- **Visibility dots** (two small dots on the right): the upper one hides the object
  in the viewport, the lower one hides it in renders. A hidden parent hides its
  children.
- **Enable check mark**: turns an object off entirely (it shows a red cross).
- **Re-parent**: drag a row onto another row. The object keeps its position in the
  world. Right-click ▸ *Move to Top Level* takes it out of its group.
- **Search**: type in the search field to show only matching objects.
- **Tags** appear as icons after the name; click one to edit it ([§18](#18-tags)).
- Right-click a row for Rename, Frame Object, Move to Top Level, Add Tag and Delete.
- A small coloured square before the tags shows the object's **layer** (hover
  it for the layer's name; see §6.1).

### 6.1 Layers

Layers sort a scene into groups you can hide, lock or switch off together —
all the lights, the set, the rough proxies — without touching the objects.
Open the **Layers** tab (beside Attributes, or **Window ▸ Layer Manager**).

![The Layer Manager: Props soloed, so only the crate and the ball show; the Set layer is locked, the Proxies layer was hidden](images/manual/layers.png)

- **New Layer** adds a layer, each in a new colour. Click its colour to change
  it; double-click its name to rename it.
- **Put objects on a layer:** drag them from the Object Manager onto the
  layer, or select them and right-click the layer ▸ **Add Selected Objects**.
  An object's own layer can also be picked in the Attribute Manager's
  **Basic** tab (**Layer**). Children are on their parent's layer unless they
  have one of their own.
- **Right-click a layer** for **Add Selected Objects**, **Remove Selected
  Objects**, **Select Objects**, **Rename** and **Delete Layer** (its objects
  are then on no layer).
- **The switches** (click a letter to turn it on or off):

  | | Switch | When on |
  |---|---|---|
  | S | Solo | Only soloed layers' objects show (any layer soloed). |
  | V | View | The objects show in the views. |
  | R | Render | The objects show in renders. |
  | M | Manager | The objects are listed in the Object Manager. |
  | L | Locked | The objects cannot be picked in the views or moved by the tools (select them in the Object Manager). |
  | A | Animation | The objects are animated; off, they stay where they are without animation. |
  | G | Generators | Generators build; off, they act like groups. |
  | D | Deformers | Deformers deform; off, they do nothing. |

Every change to layers is one undo step and is saved with the document;
**File ▸ Merge** brings a file's layers along.

### 6.2 Takes

Takes keep variations of one scene side by side — another camera, a red
material instead of a blue one, an object hidden — without copies of the
file. **Main** is the scene as it is; every other take holds changes to it.
Open the **Takes** tab (beside Objects, or **Window ▸ Take Manager**).

![A take hides the cube: the Take Manager lists its one override; clicking Main shows the cube again](images/manual/takes.png)

- **New Take** adds a take and makes it active (the dot marks the active
  take). Click **Main** or a take to make it active; the views, the managers
  and renders show it. Double-click a take to rename it; right-click it to
  delete it.
- **Changes are recorded automatically.** While a take other than Main is
  active, whatever you change of an object's **position, rotation and
  scale**, its **visibility** (the dots and the check mark), its
  **parameters**, its **tags** (for example which material it uses) or its
  **display colour**, and the **render settings**, belongs to that take; Main
  keeps its own values. Other changes — names, the hierarchy, new objects,
  keys, layers, the materials themselves — apply to every take.
- Under the takes, the active take's **Camera** (the one its renders look
  through; *The view's* by default) and its **overrides**, one line per object
  and group. **Clear** drops an override: the object shows Main's value again.
- **Rendering another take:** Render Settings ▸ **Take** — *Current* (the
  active take) or a take by name. That take is rendered without making it
  active.

Switching takes and every recorded change are undo steps, and takes are
saved with the document.

## 7. The Attribute Manager

![The Attribute Manager](images/manual/attribute-manager.png)

With an object selected it shows three tabs:

- **Basic**: name, editor and render visibility, enabled.
- **Coord.**: position (P), scale (S) and rotation (R, as H/P/B angles in degrees),
  plus *Reset Transform*. The values are those at the current frame; the small
  circle before each field is its key button ([§10.2](#102-recording-keys)).
- **Object**: the object's own parameters (sizes, segments, field of view …).

Drag a value left or right to change it, or click it and type a number. A change
from one drag or one typing session is one undo step.

**With nothing selected** it shows the project settings: the name, the frame rate,
the frame range and the sound ([§10.7](#107-sound)).

**Tool mode:** when you pick a tool that has options (the selection tools,
Extrude, Inset, Bevel, Bridge, Loop/Path Cut, Line Cut), the Attribute Manager switches to that
tool's options. Its **Mode** menu switches between *Objects* and *Tool* by hand.

### 7.1 The Coordinate Manager

The **Coordinates** tab beside **Attributes** (**Shift+F7**; **Shift+F5** goes back
to the Attribute Manager; both are also in the Window menu) is for typing exact
positions, sizes and rotations.

![The Coordinate Manager: the Box inside the Group, in world space, with its size](images/manual/coordinates.png)

- Three columns: **Position**, the middle column, and **Rotation** (H, P, B in
  degrees).
- The list under the fields on the left chooses how values are read:
  - **Object**: in the object's parent, the same values as the Coord. tab.
  - **World**: in the world. Typing a world position puts the object there,
    wherever its parent is.
- The list in the middle chooses the middle column:
  - **Scale**: the object's scale (in World mode, including its parents').
  - **Size**: the object's extent along its own axes, in cm. Typing a size scales
    the object to it.
  - **Size+**: the same, with its children included.
- Drag a value or type one and press Enter: the object changes at once, and each
  change is one undo step. **Apply** writes all the fields as shown.
- **In Points, Edges or Polygons mode** the manager works on the selection:
  Position is the centre of the selected elements, Size the extent of their
  bounding box. Changing them moves or scales the selection around its centre.
  Rotation always shows 0: a value turns the selection by that much around its
  centre, then the field returns to 0.
- Values are those at the current frame. Changing an animated value follows the
  same rules as the gizmo: a temporary value, or a key with Autokeying
  ([§10.2](#102-recording-keys)).
- Channels locked by a Protection tag are greyed out. With several objects selected,
  the manager shows and changes the active one.

## 8. Undo and redo

- **Ctrl+Z** undoes, **Ctrl+Y** or **Ctrl+Shift+Z** redoes. The arrows at the left
  of the command palette do the same, and their tooltips name the step ("Undo Move").
- Everything that changes the document can be undone: creating, deleting and
  re-parenting objects, every drag and typed value, renames, selections of points,
  edges and polygons, and every modelling operation.
- Up to 100 steps are kept; change it in **Edit ▸ Preferences… ▸ Undo Depth**
  ([§2.2](#22-preferences)).

## 9. Files

| Command | Shortcut | Notes |
|---------|----------|-------|
| File ▸ New | Ctrl+N | An empty document. |
| File ▸ New from Example | | One of five ready scenes ([§9.4](#94-starter-scenes)). |
| File ▸ Open… | Ctrl+O | Opens `.g4d` documents (and older `.oc4d` ones), and models (`.gltf`, `.glb`, `.obj`) as new documents. |
| File ▸ Open Recent | | The last ten files. |
| File ▸ Merge… | Ctrl+Shift+O | Adds the objects of a `.g4d`, `.gltf`, `.glb` or `.obj` file to the current document. |
| File ▸ Export… | | Writes the scene as a model for other applications: glTF (`.glb`, or `.gltf` + `.bin`) or OBJ (`.obj` + `.mtl`). |
| File ▸ Save | Ctrl+S | Asks for a name the first time. |
| File ▸ Save As… | Ctrl+Shift+S | |
| File ▸ Quit | | |

- **Drag a `.g4d` file onto the window** to open it; **drag a model** (`.gltf`,
  `.glb` or `.obj`) onto it to merge it into the current document.
- The window title shows the document name and an asterisk (`*`) while there are
  unsaved changes. Undoing back to the saved state clears it again.
- Before anything would discard unsaved changes (New, Open, Quit, closing the
  window), Grid4D asks: **Save**, **Don't Save** or **Cancel**.
- Saving writes a temporary file first and then replaces the old one, so a failed
  save never leaves a broken document behind.
- **After a crash.** With Autosave on ([§2.2](#22-preferences)), Grid4D asks on
  the next start whether to **Recover** the unsaved work it kept or
  **Discard** it. Recovered work opens with unsaved changes (an asterisk in the
  title); **Save** writes it to the file it came from, **Save As** keeps both.
  Press **Esc** to decide on the next start instead.

  ![Recover Unsaved Work? after Grid4D stopped unexpectedly](images/manual/recovery.png)
- **Crash reports.** When Grid4D runs into an internal error it writes a
  crash report, a text file in the `crashes` folder of its data folder (see
  [§2.2](#22-preferences)): the version, the system and graphics card, the
  error and where it happened, and the last lines Grid4D logged — none of
  your document. **Nothing is sent anywhere.** On the next start Grid4D
  points to the report once, in **Recover Unsaved Work?** or in its own
  window, **Grid4D Stopped Unexpectedly**; **Show Report** opens the folder
  with the report selected. If you report the problem, attach the report.
  The newest 20 reports are kept.

  ![Grid4D Stopped Unexpectedly, with the crash report's name and Show Report](images/manual/crash-report.png)
- **A full disk.** If a save cannot be completed, your file stays as it was
  before, **Could Not Save Document** gives the reason, and the document
  keeps its unsaved changes — free some space and save again.
- **Very large files.** A file that needs more memory than the computer
  has is refused with "not enough memory to read this file", and Grid4D
  carries on.
- `.g4d` files keep everything in the document: objects, hierarchy, parameters, the
  meshes of polygon objects, and their selected and hidden points, edges and
  polygons. Editor state (tool, mode, camera) is not saved.

![The File menu](images/manual/menu_file.png)

### 9.1 glTF models

glTF 2.0 is the common format for exchanging 3D models (`.gltf` with its `.bin`
file, or a single `.glb`). Most 3D applications can export it.

- **Open** a glTF file to start a new document from it. The document is named after
  the file; **Save** then asks where to put the `.g4d`.
- **Merge** one (File ▸ Merge… or drag and drop) to add it to the scene you are
  working on. The merged objects are added at the top of the hierarchy and selected,
  and one **Undo** removes all of them.

![A glTF scene opened in Grid4D: its hierarchy, meshes, camera and light](images/manual/gltf_open.png)

What comes in:

| glTF | Grid4D |
|------|--------|
| Node hierarchy, names, position / rotation / scale | The same hierarchy of objects. Metres become centimetres (× 100). |
| Meshes | Polygon objects, ready for modelling. Points that the file repeats at seams are merged, so the mesh is connected. Texture coordinates are kept. |
| Materials | Materials in the Material Manager, linked to the meshes by Material tags: colour, roughness, metallic, emission, and the extensions for transmission, refraction index (IOR), emission strength, specular and clear coat; the base colour also becomes the display colour. |
| Pictures | Textures in the Texture Manager, on the material's channels: base colour, metallic and roughness (glTF keeps them in one picture: roughness in its green, metallic in its blue), normal, emission, and a cut-out from the base colour's alpha (Mask, and Blend, which Grid4D cuts at half). Pictures inside the file are **embedded**; pictures next to it are **linked**. A picture's offset and scale (`KHR_texture_transform`) become the channel's Offset and Tiling. |
| Cameras | Camera objects (field of view). |
| Lights (`KHR_lights_punctual`) | Light objects (colour, intensity): point → Omni, spot → Spot (with its cone), directional → Infinite. |
| Empty nodes | Nulls. |
| Animation | Keys for position, rotation and scale (below). |

**Animation** comes in as keys you can edit in the timeline, the Dope Sheet and
the F-Curve editor:

- **Open** gives the new document the file's frame rate and makes its range as
  long as the animation. glTF files do not name a frame rate, so Grid4D finds
  the one on which all the keys fall.
- **Merge** keeps your document's frame rate and range, and the animation starts
  at your first frame. If it is longer than your range, set a later end in the
  Project settings to see all of it.
- A file can hold several animations. The first one is read, and others only
  if they move different objects.

Not yet: skinning, morph targets and compressed meshes (Draco);
a picture's turn (`KHR_texture_transform` rotation), ambient occlusion
pictures and pictures linked by an absolute path are left out. Shading comes from Grid4D's own smoothing, not from the file's
normals. Points the file has at *almost* the same place (not exactly) stay separate;
run **Optimize** (U~O) on such an object to merge them.

### 9.2 Exporting glTF

**File ▸ Export…** writes the whole scene as a glTF model that other applications
(Blender, game engines, web viewers, …) can read. Pick the file type in the dialog:

- **glTF Binary (`.glb`)**: one file with everything in it (the default).
- **glTF (`.gltf` + `.bin`)**: a text file plus a `.bin` file of the same name next
  to it. Keep the two together.

What goes out:

- Every object in its hierarchy, with names and positions (centimetres become
  metres).
- Polygon objects as meshes, split into triangles, with the smoothing you see in
  the viewport and their UVs. **Primitives** are written in their current shape.
  Primitives and generators always have UVs (texture coordinates), so a model
  exported from Grid4D can be textured in another program straight away: round
  shapes are unrolled around their axis, a cube carries the whole picture on
  each side, flat shapes and caps are laid out as seen from the front, and
  the walls of an Extrude, Lathe, Sweep or Loft run along their splines.
  A **Subdivision Surface** is written as its smooth result at the viewport level,
  without its cage; an **Extrude**, **Lathe**, **Sweep** or **Loft** as its
  solid at the current frame, without the splines it is made from. Objects
  changed by **deformers** are written in their deformed shape. A
  switched-off generator is written as an empty object with its children as
  they are. Splines themselves are written as empty objects.
- Materials (one a mesh inherits from a parent included) with every channel glTF
  has a place for: colour, roughness, metallic, emission and its strength, the
  normal picture, a cut-out from the base colour's alpha, transmission, IOR,
  specular, clear coat and Two-Sided. Their **pictures go inside the file**
  (PNG and JPEG; glTF has no place for the other formats, so those are left
  out), with each channel's Tiling and Offset. Roughness and metallic
  pictures are written when both read one picture's green and blue (as
  pictures from glTF do). Objects without a material get a simple material in
  their display colour. Cameras and lights.
- **Animation**: how every object moves between the document's first and last
  frame — its position, rotation and scale keys, its Target and Along Path tags,
  the simulation, and the clones of Cloners, Text Clones, Fractures and
  Instances. The objects themselves are written as they are at the current frame.

Only movement goes out. What changes an object's **shape** or look (deformers,
animated parameters such as a radius, colours, a camera's lens) is written as it is
at the current frame, and a clone that an effector hides for a while stays where
it was. Long animations with a simulation or many clones take a while to export,
because every frame is worked out.

Exporting does not change the document: there is nothing to undo, and the title's
`*` stays as it was.

![Top: the document; bottom: the exported .glb opened again. The Subdivision Surface arrives as one polygon object with the same shape](images/manual/gltf_export.png)

Opening an exported file brings back the hierarchy, names, positions, cameras,
lights and animation. Position and scale keys come back as they were, unless
you gave them tangents of your own; rotations and everything placed by a tag, the
simulation or a Cloner come back as keys on as many frames as the movement
needs. Every mesh comes back as a triangulated polygon object, since glTF
stores only triangles.

### 9.3 OBJ files

OBJ (Wavefront) is the oldest common mesh format; nearly every 3D application
reads and writes it. It stores **meshes only**, with no hierarchy, cameras or
lights. Unlike glTF, it keeps polygons with any number of corners. Open, merge
and drop `.obj` files like glTF files, and pick the `.obj` type in
**File ▸ Export…**.

- **Importing:** every object or group in the file becomes a polygon object, placed
  at the origin. Quads and n-gons stay as they are. Texture coordinates are kept,
  and the materials of the `.mtl` file named in the OBJ become materials linked
  by Material tags, their colours also the display colours: colour, emission,
  roughness and metallic (`Pr`, `Pm`, else a roughness from the shininess
  `Ns`), clear coat, IOR, and their **pictures** — colour (`map_Kd`), emission
  (`map_Ke`), cut-out (`map_d`), bump (`bump` with its `-bm` height), normal
  (`norm`), roughness and metallic (`map_Pr`, `map_Pm`), each with its `-s`
  scale and `-o` offset and the picture channel `-imfchan` names. The
  pictures are **linked**, found next to the OBJ for relative paths.
  OBJ has no units: 1 unit is read as 1 cm.
- **Exporting:** every mesh (primitives, generators and deformed shapes included,
  as for glTF) becomes one OBJ object, with its points where they are in the scene (OBJ
  has no positions or hierarchy of its own). Polygons keep all their corners.
  Normals follow the viewport's smoothing. Materials (under their names, with the
  same values and pictures), or display colours, go to a `.mtl` file of the same
  name next to the `.obj`; keep them together. Linked pictures are named by
  their path (relative when they are in the `.obj`'s folder); **embedded
  pictures are written next to the `.obj`** as files. Cameras, lights and Nulls
  are left out.

![Top: the document; bottom: its OBJ export opened again. One polygon object per mesh, in the same places, quads intact](images/manual/obj_export.png)

**The file format** is documented in [`FILE_FORMAT.md`](FILE_FORMAT.md), so
other programs can read and write `.g4d` files; from Grid4D 1.0 a released
version of it never changes, and every Grid4D opens the files of every
earlier version.

**Files and Grid4D versions.** Each Grid4D opens every file an earlier one
saved, unchanged, and saves in its own version of the format, which holds
what it adds: Grid4D 1.1 saves version 4, Grid4D 1.2 version 5, Grid4D 1.3
version 6, Grid4D 1.4 version 7 and Grid4D 1.5 version 8. Grid4D 1.6 writes
**version 9**. To keep working in 1.5 as well, use **Save As** in 1.6 and
choose a different name. Grid4D 1.5 cannot open a version 9 file, even if you
only changed the name of an object.

### 9.4 Starter scenes

**File ▸ New from Example** opens a small animated scene as a new document.
Take it apart to see how it works, or change it into your own.

![The five starter scenes, rendered](images/manual/starter-scenes.png)

| Scene | What it shows | Change this first |
|-------|---------------|-------------------|
| **Animated Title** | letters that stand up one after another, with a spring | the **Text** of the selected object |
| **Product Turntable** | a mug on a turning table under studio lights | put your own object under the turntable in place of the mug |
| **Camera on Rails** | a camera that follows a spline around a tower and keeps looking at it | the points of the path; the Along Path tag's Position |
| **Looping Grid** | hexagons moved and coloured by a formula, in an endless loop | the formula, the colours, the shape inside the Cloner |
| **Wall of Blocks** | blocks that fall when a ball hits them | the wall's counts, the speed and mass of the ball |

- Press **F8** to play. You look through the scene's own camera: moving
  the view moves the camera. To look around freely, choose
  **Cameras ▸ Default Camera** in the viewport's menu.
- To make the movie, save the document and press **Shift+R**: an MP4 of
  720 lines with the scene's name is written beside it. For the final size
  and quality choose a render preset first ([§20.1](#201-render-settings)).
- The scene is untitled and nothing in it is a link to a file, so you can
  open it again whenever you like.

## 10. Timeline and playback

![The timeline](images/manual/timeline.png)

| Action | Shortcut |
|--------|----------|
| Play forwards / backwards | F8 / F6 |
| Stop | F7 |
| Previous / next frame | F / G |
| Previous / next key of the selected objects | Ctrl+F / Ctrl+G |
| Go to start / end | the outer transport buttons |
| Record Active Objects | F9 (the red button) |
| Autokeying on / off | Ctrl+F9 (the button with an A) |

- Click or drag on the ruler to scrub, or type a frame number.
- Under the ruler, the **key strip** shows the keys of the selected objects
  ([§10.3](#103-keys-on-the-timeline)).
- The two fields on the right set the frame range; the drop-down sets the frame
  rate. The loop button (also Animate ▸ Loop Playback) makes playback start over at
  the end.

### 10.1 Animation

Objects in a document can be **animated**: their position, rotation and scale can
change over time. While you play or step through the frames, the viewport shows
every animated object where it is at the current frame, and its children move with
it.

![An animated document at frames 0, 8, 15 and 30: a ball bouncing (and squashing at the bottom) and a turning bar carrying a sphere](images/manual/animation_frames.png)

- Each animated value has **keys**: a value at a frame. Between keys the value
  changes smoothly (*Spline*, the default), in a straight line (*Linear*) or
  holds and then jumps (*Step*). Smooth curves never shoot past a highest or
  lowest key. Before the first key and after the last one, the value stays put.
- The Coordinates fields and the gizmo show and change the values **at the
  current frame**.
- Animation is saved with the document.

### 10.2 Recording keys

1. Select the objects to animate and go to a frame.
2. Place them: move, scale or rotate them with the gizmo or the Coordinates fields.
3. Press **F9** (*Record Active Objects*: the red button under the timeline, or
   Animate ▸ Record Active Objects). Every selected object gets keys for its
   position, scale and rotation at this frame.
4. Go to another frame, change them again, press F9 again, and so on.

Animate ▸ Record chooses which of **Position**, **Scale** and **Rotation** F9
records (all three by default).

**Key buttons.** In the Attribute Manager's Coord. tab, the circle before each
field tells you about that value:

| Circle | Meaning |
|--------|---------|
| grey ring | not animated |
| red ring | animated, no key at this frame |
| red dot | a key at this frame |
| yellow ring / dot | changed here but not recorded (no key / a key at this frame) |

- **Click** a circle to set a key for just that value at the current frame. Click a
  red dot to remove that key.
- **Shift+Ctrl+click** removes all the value's keys; it keeps the value it shows.

**Changes that are not recorded.** If you change an animated value without
recording, the change is temporary: the circle turns yellow, and the object stays
where you put it only at this frame. Press F9 (or click the circle) to keep it;
going to another frame drops it.

![The cube moved at frame 31 but not recorded: P . X shows a yellow ring](images/manual/animation_unkeyed.png)

![After F9 at frame 31: keys at frames 0 and 31 on the timeline, red dots in the Coordinates](images/manual/animation_record.png)

**Autokeying** (**Ctrl+F9**, the button with an A, or Animate ▸ Autokeying) records
for you: while it is on, the viewport has a red frame, and every change to an
**animated** value becomes a key at the current frame. Values that are not animated
yet change without a key, so record them once with F9 first. Switch Autokeying off
when you are done, so later edits do not overwrite your animation.

![Autokeying on: the viewport is framed in red](images/manual/animation_autokey.png)

Every recording, key click and Autokeying drag is one undo step.

### 10.3 Keys on the timeline

The strip under the frame ruler shows a mark at every frame where a selected object
has keys.

- **Click** a mark to select it (orange); **Shift+click** adds or removes marks.
  **Drag across empty space** to select all the marks in that range. A click on
  empty space clears the selection.
- **Drag a mark** to move the selected keys by whole frames. Keys already at the
  frames they land on are replaced.
- **Delete** (or Backspace) right after clicking in the strip deletes the selected
  keys; so do the strip's right-click menu and Animate ▸ Delete Keys. Once you click
  elsewhere, Delete works on objects again.
- **Ctrl+click** in the strip records keys at that frame without moving the time
  (with the values shown at the current frame).
- **Ctrl+F / Ctrl+G** (Animate ▸ Go to Previous / Next Key) jump to the previous or
  next frame with a key.
- **Zoom**: the wheel over the timeline zooms around the pointer; Shift+wheel or
  a drag with the middle button moves sideways. **H** with the pointer over the
  timeline, or *Show Whole Range* in the right-click menu, shows the whole range
  again. The Dope Sheet always shows the same frames.

### 10.4 The F-Curve editor

The **F-Curve** tab beside **Timeline** (**Tab** with the pointer over the
timeline goes to the Dope Sheet, then here) shows every animated value of the
selected objects as a curve: time from left to right, the value from bottom to top. Rotations are shown in degrees. Drag
the top edge of the panel to make it taller.

![The F-Curve editor: the cube's tracks on the left, their curves on the right; the selected key (orange) shows its tangent handle, and the header its frame and value](images/manual/fcurve.png)

- **The track list** on the left names each animated value with its colour. Click
  one to show only its curve, Shift+click to add or remove more, and click the
  object's name to show them all again.
- **Select keys**: click a key; **Ctrl+click** adds or removes keys; drag a box
  around keys; click a curve between keys to select all of its keys. A click on
  empty space clears the selection.
- **Move keys**: drag a selected key. All selected keys move, in whole frames and
  freely in value. Hold **Shift** to keep the move horizontal or vertical.
- **Edit a key exactly**: with one key selected, the header shows its frame and
  value; drag or type them.
- **Shape the curve**: a selected key shows its **tangent handles**. Drag one to
  change the slope; the other side follows so the curve stays smooth. Hold
  **Shift** to move one side alone (a sharp corner).
- **Add a key**: **Ctrl+click** on a curve adds a key there, without changing the
  curve's shape.
- **Right-click** for **Interpolation** (Spline, Linear, Step), **Tangents** (Auto
  Tangents, Zero Angle for flat handles, Zero Length for a straight segment),
  **Delete Keys**, **Frame All** and **Frame Selected**.
- **Delete** after a click in the graph deletes the selected keys.
- **Navigate**: the wheel zooms around the pointer (Ctrl+wheel zooms time only,
  Shift+wheel values only); drag with the middle button (or Alt + left) to pan.
  **H** frames all curves, **S** the selected keys, while the pointer is over the
  graph. The view frames the curves by itself when you select other objects.
- Click or drag on the frame numbers at the top to set the current frame.

![Dragging the handle down: the curve now rises steadily into the key](images/manual/fcurve_tangent.png)

Every drag, typed value and menu command is one undo step.

### 10.5 Animating an object's parameters

Not only position, rotation and scale can change over time: an object's own
numbers can too — a sphere's radius, an Extrude's offset, a Lathe's angle, a
Sweep's growth, a light's intensity or a camera's field of view.

![A sphere's radius keyed at frames 0, 15 and 30: the key button beside the field is filled at frame 15, and the F-Curve editor shows the Radius curve](images/manual/animation_parameters.png)

In the Attribute Manager's **Object** tab, every parameter that can be animated
has a small **key button** after its field — the same as beside the
Coordinates fields:

- **Click** it to set a key at the current frame with the value shown (or to
  remove the key that is there). **Shift+Ctrl+click** deletes the parameter's
  whole track. Each click is one undo step.
- The button shows the state: grey ring (not animated), red ring (animated, no
  key here), red disc (a key at this frame), yellow (changed but not recorded).
- With **Autokeying** on, changing an animated parameter writes a key at the
  current frame. With it off, the change is temporary: it shows only at that
  frame and is dropped when the frame changes (the yellow button) — click the
  button to keep it.

The fields always show the values at the current frame. Parameter tracks
appear in the **F-Curve editor** under the object, after its position,
rotation and scale (angles in degrees, percentages in percent), and their keys
on the timeline's key strip, where they move and delete like the others.
**Record** (F9) still records only position, scale and rotation.

Counts (segments, sides, subdivisions) and choices (types, check boxes) cannot
be animated yet. **Make Editable** bakes the shape at the current frame.

### 10.6 The Dope Sheet

The timeline and the F-Curve editor show the selected objects. The **Dope Sheet**
shows the keys of **every animated object** in the scene, one row each, so you can
time them against each other: start one later, slow a few down, repeat a move.

Open it with its tab beside **Timeline**, with **Tab** while the pointer is over the
timeline, or from the **Window** menu (a layout you arranged in an earlier version
does not have its tab yet).

![Four objects that come in one after the other. The keys of the Sphere and the Group between frames 25 and 60 are selected; the orange bar above them is their range](images/manual/dope-sheet.png)

- **Rows**: *All Objects* first, then each animated object with its values under it.
  The arrow folds an object's values away. A hollow mark on an object's row stands
  for all its keys at that frame; it is filled orange when all of them are selected
  and half orange when only some are. A line between two keys means the value does
  not change there.
- **Selected Objects Only** lists only the objects selected in the Object Manager.
- **Select keys**: click a mark, or drag a box over any rows. **Shift** adds,
  **Ctrl** toggles. A click on a name selects all its keys; **Ctrl+A** with the
  pointer over the panel selects every key it lists.
- **Move keys**: drag a selected key, or the orange bar. All selected keys move
  together by whole frames, whichever object they are on. Hold **Ctrl** to leave
  the originals and move copies. **Esc** during the drag puts everything back.
- **Make a move slower or faster**: drag an end of the orange bar. The other end
  stays; with **Shift**, the current frame does.
- **Copy and paste**: **Ctrl+C**, set the current frame, **Ctrl+V**. The first key
  lands at the current frame, on the same objects and values. To give one object's
  keys to others, copy them, select the others in the Object Manager and choose
  right-click ▸ **Paste to Selected Objects**.
- **Add a key**: **Ctrl+click** on empty space in a row adds a key on the curve
  there. On an object's row it adds one on each of its values.
- **Right-click** also has **Scale about the Time Slider** (half, double, or
  *Reverse* to run the keys backwards), **Interpolation**, **Tangents**, **Delete
  Keys** and **Expand / Collapse All**.
- **Delete** after a click in the panel deletes the selected keys.
- **Navigate**: the wheel scrolls the rows, **Ctrl+wheel** zooms the frames,
  **Shift+wheel** moves sideways and a drag with the middle button does both
  directions. **H** shows all keys, **S** the selected ones. Click or drag on the
  frame numbers to set the current frame.

Moved keys replace keys already at the frames they land on. Every drag and menu
command is one undo step, however many objects it changes.

### 10.7 Sound

Add music or a voice to time the animation to it. A document has one sound.

1. Choose **Animate ▸ Sound ▸ Add Sound…**, or drop a sound file on the
   window. Grid4D reads WAV, AIFF, MP3, FLAC and Ogg Vorbis, up to about 35
   minutes.
2. Its waveform appears under the ruler of the Timeline and the Dope Sheet:
   each beat is a peak over its frame. (A very low Timeline has no room for
   it: drag its top edge up.) Press **F8** to hear it with the
   animation.
3. Put your keys on the peaks.

![The sound under the ruler of the timeline, and its settings](images/manual/sound.png)

- **Move it:** drag the waveform left or right (**Esc** while dragging puts it
  back).
- **Settings:** right-click the waveform ▸ **Sound Settings…**, or deselect
  everything and look for *Sound* in the Attribute Manager. **Start** is the
  frame where the sound begins; a negative one skips its beginning. **Sound
  Volume** goes from 0 to 200 %; red tips on the waveform show where it is too
  loud and gets cut off.
- **Fit Range to Sound** ends the document's frame range where the sound ends.
- **Listen while you search:** drag the playhead, and each frame sounds
  briefly. Played backwards, the animation is silent.
- **The speaker** beside the loop button turns the sound off while you work. It
  changes neither the document nor your movies.
- **Replace…** keeps the Start and the Sound Volume.
- **The file:** the document only points to it, so keep it beside the document.
  **Embed** keeps the sound inside the document, and **Unembed…** writes it to
  a file again.

When a scene is too heavy to play at full speed, the sound has gaps: it waits
for the picture so that the two stay together. For the real timing, render a
small movie; movies carry the sound ([§20.6](#206-rendering-a-movie)).

If nothing can be heard, hover the speaker: it says when there is no sound
device.

### 10.8 A ten-second title, step by step

This walk-through takes a starter scene to a finished movie: two words that
land on the beats of a sound, while the camera glides past them. Any sound
with a clear beat will do.

**1. Start from the example.** Choose **File ▸ New from Example ▸ Animated
Title**. The title is selected: type *MOTION STUDIO* in its **Text** field and
set **Height** to 120 cm so that it fits the picture. Save the document
(**Ctrl+S**).

**2. Add the sound.** Drop the sound file on the window. Right-click its
waveform and choose **Fit Range to Sound**, or type 299 as the last frame: ten
seconds at 30 frames a second. Each peak in the waveform is a beat.

**3. Take the title apart.** The example moves its letters with effectors. To
time them by hand, go to frame 119, where they all stand still, and press **C**
(*Make Editable*). The title becomes a group with one object per letter.

**4. Make the letters fall.** Open the group in the Object Manager, click the
first letter and **Shift+click** each of the others.

- Go to frame 15 and press **F9**: this is where they land.
- Go to frame 5, drag the green arrow up until they are out of the picture, and
  press **F9** again.

**5. Put them on the beat.** Open the **Dope Sheet** ([§10.6](#106-the-dope-sheet)).
Turn on **Selected Objects Only**: every letter has a row, with its two keys.
(Right-click ▸ **Collapse All** folds their values away.)

- Press **Ctrl+A** and drag any key to the right until the second one is under a
  peak. All twelve letters move together, and one **Ctrl+Z** puts them back.
- Click empty space to select nothing, drag a box over the six rows of the second
  word, and drag those keys on to a later beat.

![The letters' keys under the beats of the sound; those of the second word are selected](images/manual/title-dope-sheet.png)

Press **F8** to watch and listen.

**6. Send the camera past them.**

- Create a **Circle** (Create ▸ Spline), set its **Plane** to XZ and its
  **Radius** to 1300 cm, and lift it to **P . Y** 170 cm.
- Select the Camera, choose **Tags ▸ Along Path** and link the Circle in the
  tag's **Spline** field. Turn **Tangential** off: the camera keeps looking at
  the title through the Target tag it already has.
- At frame 0 set **Position** to 71 % and click the key button beside it; at
  frame 299 set it to 79 % and click again. The camera passes in front of the
  title on a gentle arc ([§18.4](#184-along-path)).

**7. Render it.** Choose **Render ▸ Render Preset ▸ Quick Test** for a small
first version, and press **Shift+R**. The movie appears beside the document,
with its sound. When the timing is right, choose **HD** and render again: the
final version takes a while, so leave it running.

![Four frames of the movie: before the first beat, the first word falling, the second word on its beat, and the end of the camera's ride](images/manual/title-movie.png)

To carry on in another program instead, choose **File ▸ Export…** and pick
glTF: the letters and the camera keep their movement
([§9.2](#92-exporting-gltf)). The sound stays behind; glTF has no place for it.

## 11. Polygon modelling

Modelling works on **polygon objects**: meshes of points, edges and polygons that
you shape directly.

Where to find what, for a typical hard-surface model:

| To … | Use | See |
|------|-----|-----|
| shape points, edges and polygons, softly or exactly | the move, scale and rotate tools with **Soft Selection**, **Slide** | §11.4, §11.8 |
| add detail | **Extrude**, **Inset**, **Bevel** (with a **Custom** profile), **Loop/Path Cut**, **Plane Cut**, the **Polygon Pen** | §11.5 – §11.10 |
| repeat or mirror part of a mesh, or run it along a path | **Mirror**, **Array**, **Extrude along Spline** | §11.11 |
| cut solids into each other, live | the **Boolean** | §12.5 |
| model half and see the whole | the **Symmetry** | §12.6 |
| smooth with sharp corners | the **Subdivision Surface** with **creases** | §12.3 |
| make a heavy mesh lighter | the **Reduce** | §12.7 |
| clean shading on flat panels | **hard edges** and **Weighted Normals** (Phong tag) | §18.1 |
| bend, wrap, displace or project a whole object | the **deformers** | §14 |

### 11.1 Make Editable

Select a primitive and press **C** (or click the top button of the mode palette, or
Mesh ▸ Conversion ▸ Make Editable). It becomes a polygon object that looks exactly
the same: same name, position and place in the hierarchy. Its icon changes to a
triangle. One undo step turns it back into the parametric object. On a Subdivision
Surface, Make Editable keeps the smooth result
([§12.4](#124-switching-it-off-and-baking-it)). To keep the original and get a
polygon copy of what you see instead — deformers and animation included — use
**Current State to Object** ([§14.7](#147-current-state-to-object)).

### 11.2 Component modes

The mode palette switches between **Model** (whole objects) and the three component
modes: **Points**, **Edges** and **Polygons** (Modes menu too). In a component
mode the **active polygon object** shows its components: blue points or edges, and
selected ones in orange. A click selects what is under the cursor. Components
hidden by surfaces in front are not picked.

| Click | Effect |
|-------|--------|
| Click | Select that point / edge / polygon |
| Shift + click | Add it |
| Ctrl + click | Remove it |
| Click on empty space | Deselect all |

Each mode keeps its own selection. **Convert a selection** to another mode: Shift +
click that mode's button (tolerant, everything touched), or Ctrl + click it (strict:
only what is fully selected).

### 11.3 Selection tools and commands

![Points selected; an edge loop; an edge ring; a grown polygon selection](images/manual/components.png)

| Tool | Shortcut | How |
|------|----------|-----|
| Live Selection | 9 | Paint over components. **Middle drag** changes the brush size. Esc cancels the stroke. |
| Rectangle Selection | 0 | Drag a frame. Esc cancels. |
| Loop Selection | U~L | The loop under the cursor is highlighted; click to select it. |
| Ring Selection | U~B | The same for rings (the parallel edges across a strip). |

Options (Attribute Manager, Tool mode):

- **Only Select Visible Elements**: ignore what lies behind the surface.
- **Tolerant Selection**: anything the brush or frame touches counts.
- **Stop at Selections / Non-Quads / Poles**: where loops and rings end.

**Double-click** with the Move tool: on an edge it selects its loop, on a polygon
all connected polygons.

![The Select menu](images/manual/menu-select.png)

The **Select** menu also has:

- **Invert** (U~I), **Select Connected** (U~W), **Grow** (U~Y) and **Shrink** (U~K)
  Selection, and *Grow Using Edges Only*.
- **Hide Selected / Hide Unselected / Unhide All**. Hidden polygons disappear from
  the viewport and cannot be picked or changed until you unhide them; use this to
  work on one part of a mesh.

![Before and after Hide Selected](images/manual/hide.png)

### 11.4 Transforming components

In a component mode the Move, Scale and Rotate gizmo appears at the centre of the
selection. Drag it to move, scale or rotate the selected points, edges or polygons
together. Each drag is one undo step, and the selection stays as it was.

**Tweak Mode** (option of the Move tool): with nothing selected, drag any point,
edge or polygon to move just that one, without selecting it.

**Soft Selection** (in the Attribute Manager's **Mode ▸ Tool** page of Move,
Scale and Rotate) lets the points around the selection follow it, less and
less the farther they are — for dents, bulges and gentle reshaping without
an exact selection. While it is on, the points it reaches are tinted in the
component modes, from the selection's colour to the mesh's, so you see its
reach before you drag.

![A plane with its centre point selected and Soft Selection on: the points around it tinted by how much they follow](images/manual/soft_selection.png)

| Option | Meaning |
|--------|---------|
| Soft Selection | Turns it on for every move, scale and rotation in the component modes, and for Tweak. |
| Radius | How far from the selection points still follow (50 cm at first). |
| Falloff | How the pull fades: **Linear** (straight), **Smooth** (eased at both ends), **Dome** (round near the selection) or **Sharp** (dropping quickly). |
| Distance | **Volume** measures straight through space; **Surface** measures along the mesh's edges, so the other side of a thin part does not follow. |

A rotation turns each point by part of the angle, a scale scales it part of
the way. Hidden points never follow. The settings belong to the tool, not to
the document; each drag is still one undo step.

### 11.5 Extrude and Inset

![Extrude options, and a box after extrude, inset and extrude again](images/manual/extrude.png)

- **Extrude** (**D**) pushes the selected polygons out of the surface and builds
  walls around them. In Edges mode it grows new polygons from selected **border**
  edges.
- **Inset** (**I**) shrinks the selected polygons inside their outline and fills the
  gap with a ring of polygons (Polygons mode).

**Using them:**

1. Select what to work on. With nothing selected, the tool works on everything
   visible.
2. Press D or I (or pick it from the Mesh menu).
3. **Drag left or right anywhere in the viewport.** Right is outwards (Extrude) or
   inwards (Inset). The model follows live; release to finish, Esc to cancel.

Or set the options and click **Apply** in the Attribute Manager. Every drag or Apply
is a new operation, so dragging again extrudes again. The moved polygons stay
selected.

| Option | Meaning |
|--------|---------|
| Offset | Distance (negative goes the other way). A drag writes it here. |
| Subdivision | Extra rows of polygons along the walls (Extrude) or rings (Inset). |
| Create N-gons | One polygon per wall or ring side instead of rows. |
| Create Caps | (Extrude) keeps a copy at the start, so the result encloses a volume. |
| Preserve Groups | Neighbouring polygons move as one piece. Off: each polygon on its own. |
| Maximum Angle | With Preserve Groups: neighbours bent more than this are split. |
| Rotation (Edges) | (Extrude) tilts the new edge polygons around their edge. |

Typical box modelling: select the top polygon, **I** (inset), **D** (extrude),
repeat.

### 11.6 Loop/Path Cut and Line Cut

![Loop/Path Cut options and a loop cut around a cube](images/manual/loop-cut.png)

**Loop/Path Cut** (**K~L**) adds an edge loop all the way round:

1. Pick a component mode and press K, then L.
2. Hover an edge: an orange preview shows the loop that would be cut, at the
   cursor's position along the edge.
3. Click to cut.

| Option | Meaning |
|--------|---------|
| Offset | Where the cut crosses the edge, in percent. The click sets it. |
| Number of Cuts | Several loops, evenly spaced. |
| Select Cuts | The new edges become the edge selection. |

The loop runs through quads and stops at borders and at polygons that are not quads.

**Line Cut** (**K~K**), the knife: drag a line across the object. When you release,
every polygon it crosses is cut. Esc cancels.

![Line Cut options](images/manual/line-cut-options.png)

| Option | Meaning |
|--------|---------|
| Visible Only | Cut only what you can see, not the back of the object. |
| Infinite Cut | The cut continues beyond the line's ends. |
| Connect Cut Edges | Split the polygons. Off: only add points on the cut edges. |
| Select Cuts | The new edges become the edge selection. |

### 11.7 Connect, Melt, Dissolve and Delete

These commands work on the selection of the current mode (Mesh menu, or the
shortcuts). Each is one undo step.

![The Mesh menu](images/manual/menu-mesh.png)

| Command | Shortcut | Points | Edges | Polygons |
|---------|----------|--------|-------|----------|
| **Connect Points/Edges** | M~M | Joins selected points that share a polygon with new edges | Puts a point in the middle of each selected edge and joins them (on an edge ring: a loop through the middle) | — |
| **Melt** | U~Z, Alt+Backspace | Removes the points, merging their polygons | Merges the two polygons of each edge (points stay) | Merges each connected group into one polygon |
| **Dissolve** | M~N, Ctrl+Backspace | As Melt | As Melt, and removes the points left over in the middle of a merged side | As Melt |
| **Delete** | Delete, Backspace | Removes the points and the polygons using them | Removes the polygons using the edges | Removes the polygons |

![Deleting a corner point removes it and its three polygons](images/manual/delete-point.png)

- A merged region must have a single outline: a ring of polygons around a hole
  cannot become one polygon, so Melt leaves it alone.
- Points that no polygon uses any more are removed automatically.
- In Model mode, Delete removes the selected objects instead.

### 11.8 Slide

**Slide** (Mesh ▸ Slide) moves points or edge loops along the edges next to
them, so the surface keeps its shape: tighten a loop towards a corner, or
move a point along its edge.

- In **Points** mode, drag left or right: each selected point slides along
  its edge that points most nearly the way you drag.
- In **Edges** mode, select a loop (double-click an edge, or Loop
  Selection) and drag: the whole loop moves across the edges that cross it,
  towards the side you drag, every point on its own edge.

| Option | Meaning |
|--------|---------|
| Offset | How far, as a share of the edges (100 % reaches the neighbouring points); a drag sets it, **Apply** uses it. |
| Clamp | Stops at the neighbouring points. Off, a drag can go beyond them. |
| Keep Curvature | Moves along the curve through the neighbours instead of the straight edge, so a rounded surface stays round. |
| Duplicate | Edges: leaves the loop where it is and slides a new one out of it (a loop inserted beside it). |

Each drag, or **Apply**, is one undo step; **Esc** during a drag puts
everything back.

### 11.9 Bevel, Bridge, Weld and Optimize

![Results: a cube with every edge bevelled and rounded, a hole bridged through a cube, a cube with one edge welded into a wedge](images/manual/bevel-bridge-weld.png)

**Bevel** (**M~S**) rounds or chamfers the selected **edges** (Edges mode), or cuts
off the selected **points** (Points mode):

1. Select the edges or points to bevel.
2. Press M, then S (or Mesh ▸ Bevel).
3. Drag left or right in the viewport (Esc cancels), or click **Apply** in the
   Attribute Manager.

![Bevel options](images/manual/bevel.png)

| Option | Meaning |
|--------|---------|
| Offset | Width of the bevel. A drag writes it here. |
| Subdivision | 0 gives a flat chamfer; more gives rows across the bevel, along a rounded profile. |
| Depth | How round the profile is: 100 % round, 0 % flat, negative hollow. |
| Limit | Keeps the new points from passing each other (no overlapping polygons). |
| Profile | **Round**: Subdivision and Depth shape it. **Custom**: the rows follow the points listed below it (Subdivision is then not used). |
| Preset | Custom only: fills the points with **Chamfer** (a straight cut), **Step** (a step into the edge) or **Cove** (a hollow curve). |
| Point 1, 2, … | Custom only: each point of the profile, from the first polygon's side (1, 0) to the second's (0, 1), measured from the original edge. **×** removes a point, **Add Point** adds one before the last. |
| Mitres | Where three or more bevelled edges meet: **Default** closes the corner with one polygon; **Patch** fills it with triangles to a point pulled towards the corner, so a rounded profile turns the corner. |

![The top edges of a box bevelled with the Cove preset; the Custom profile's points in the Bevel tool's page](images/manual/bevel_profile.png)

- Where three bevelled edges meet (a cube's corner) a small polygon closes the
  corner (or a patch, with Patch mitres).
- Border edges (edges with a single polygon) are not bevelled.
- The long edges of the new strips become the selection, so another bevel can round
  them further.

**Bridge** (**B**, or M~B) joins two components with new polygons:

- **Polygons mode**: drag from one polygon to another. A band of polygons joins
  their outlines, and the two polygons are removed, so the bridge opens through them
  (a hole through an object, a handle between two parts). They need the same number
  of points.
- **Edges mode**: drag from one border edge to another. One polygon fills the gap.
- Or select the two polygons or edges and click **Apply**.
- Options: **Subdivision** (rows along the bridge), **Spin Steps** (turns the band
  if it comes out twisted), **Delete Original Polygons**.

**Weld** (Mesh ▸ Weld) merges points:

1. Select the points (in Edges or Polygons mode, the points of the selection count).
2. With the Weld tool, **click one of the selected points** to weld everything onto
   it, or **click anywhere else** to weld at their centre.

Polygons that collapse are removed.

**Optimize** (**U~O**, Mesh ▸ Optimize…) cleans up a mesh:

![The Optimize dialog](images/manual/optimize.png)

- **Points** merges points closer than **Tolerance**. Use it after modelling steps
  that leave points on top of each other, or to close an editable cylinder's
  separate caps.
- **Unused Points** removes points that no polygon uses.
- It works on the selected points (or those of the selected edges or polygons), or
  on the whole object when nothing is selected.

### 11.10 Plane Cut and Polygon Pen

**Plane Cut** (Mesh ▸ Plane Cut) cuts the object with flat planes: every
polygon a plane crosses is split along it, and the cut edges become the
selection. Drag left or right in the viewport to move the plane along its
direction, or set it and click **Apply**.

| Option | Meaning |
|--------|---------|
| Plane | One of the object's axis planes (**Object XY / ZY / XZ**) or the world's (**World XY / ZY / XZ**), through the origin. |
| Offset | How far the plane is moved along its direction (a drag sets it). |
| Cuts / Spacing | Several parallel cuts, this far apart, centred on the plane. |
| Selected Only | In Polygons mode: cut only the selected polygons. |
| Split | The pieces come apart at the cut (the points on it are doubled). |

To cut along a line you draw instead, use Line Cut with **Infinite Cut** on
(§11.6).

**Polygon Pen** (Mesh ▸ Polygon Pen) draws new polygons onto a polygon
object, in any component mode:

- **Click** an existing point to use it, an edge to put a new point on it
  (the polygons beside the edge gain the point too), the surface to place a
  point there, or empty space to place one in the plane through the object
  facing you. **Snap Distance** is how near (in points on screen) a click
  must be to a point or edge.
- **Click the first point** again to close the polygon: it is added in one
  undo step and selected. **Backspace** takes back the last point; **Esc**
  drops them all.
- **Ctrl + drag** an open border edge to pull a new quad out of it (one undo
  step; Esc during the drag puts it back).

### 11.11 Extrude along Spline, Mirror and Array

**Extrude along Spline** (Mesh ▸ Extrude along Spline) extrudes the selected
polygons along the shape of a spline: pick the spline in the tool's
**Spline** field, set the options and click **Apply**. The spline's shape
starts at the selection's centre, along its direction; where the spline
itself lies does not matter.

| Option | Meaning |
|--------|---------|
| Spline | The path: any spline, Text or Spline Boolean. |
| Steps | Rows of side polygons along it. |
| Twist | How much the profile turns over the whole path. |
| End Scale | The profile's size at the end (it changes evenly along the way). |
| Follow Path | On: the profile turns with the path. Off: it only moves. |

**Mirror** (Mesh ▸ Mirror) mirrors the selected polygons (the whole object
when none are selected, or outside Polygons mode) across a plane, with
**Apply**: **Plane** as for Plane Cut; **Duplicate** keeps the original and
adds the mirror image (off: turns the polygons over to the other side);
**Weld** joins points that meet at the plane within **Tolerance**. The
mirror image comes out the right way round, textures included.

**Array** (Mesh ▸ Array) makes copies of the selected polygons (or the whole
object), each one **Offset** further, turned by **Rotation** (H, P, B, about
the selection's centre) and sized by **Scale** more than the last;
**Copies** sets how many. **Weld** joins points of neighbouring copies that
touch. The copies are new pieces of the same object, and they become the
selection.

### 11.12 Sculpt

Start with a Plane with 100 segments in each direction. Press **C** to
make it editable, select the polygon object and choose **Mesh ▸ Sculpt**.
The outer circle shows the radius. The inner circle marks half strength.
Drag across the surface. The brush moves existing points, so a coarse
mesh may need a larger brush.

In the Attribute Manager choose **Mode ▸ Tool** to return to the brush
options. **Draw** raises points along a common normal. **Inflate** follows
each point's own normal. Hold **Ctrl** with either brush to push in.
**Smooth** evens out neighbouring points. Hold **Shift** to smooth
temporarily. **Grab** moves the points under the initial press with the
pointer, even if it leaves the surface.

**Radius** starts at 50 screen pixels. Enable **World Units** to size the
brush in centimetres. **Strength** starts at 50%. **Falloff** sets how
quickly the effect fades towards the rim. **Spacing** sets the distance
between dabs as a percentage of the radius. If a tablet reports pressure,
**Pressure Strength** and **Pressure Radius** let it control either or
both. A mouse always uses full pressure.

Release to keep the stroke or press **Esc** while dragging to discard it.
The first change adds the **Sculpt** tag. One **Undo** removes that stroke
and its new tag together. Removing the tag restores the original mesh.
Save as a version 8 document to keep the offsets.

Sculpt works on unlocked polygon objects. Use a mesh without hidden
faces, hard edges or active deformers. While sculpting, the viewport uses
the object's own UVs. Switch tools to see projected textures and
tangent-space shading again.

#### Brushes and presets

Choose **Layout ▸ Sculpt** or open **Window ▸ Brushes**. Click a brush icon
or its name to activate it and see its settings in the Attribute Manager.
The status bar shows the edit level, total points and points with any protection.

| Brush | Effect |
|-------|--------|
| Draw | Raises points along a common normal. |
| Smooth | Softens bumps. Hold Shift to borrow this brush and its settings. |
| Inflate | Pushes each point out along its own normal. |
| Grab | Drags the points caught at the press. |
| Clay | Builds towards a plane above the surface. |
| Layer | Limits the height added in one stroke. Lift and start again to add height. |
| Flatten | Brings both peaks and hollows towards the local average plane. |
| Fill | Raises only the parts below that plane. |
| Scrape | Lowers only the parts above it. |
| Pinch | Pulls points together across the surface. |
| Crease | Pinches points together and presses in a fold. |
| Erase | Reduces the active layer's offsets at the current edit level. |
| Mask | Paints protection. Hold Ctrl to remove it or Shift to blur it. |

Hold **Ctrl** to reverse Draw, Inflate, Clay, Layer, Pinch or Crease.
Ctrl exchanges Fill and Scrape. **Shift** takes priority.

- Turn on **Custom Falloff** to set the influence at a quarter, half and
  three quarters of the radius. Values decrease from the centre to the rim.
- **Lazy Stroke** lets the brush trail the pointer by a fifth of its radius,
  filtering small movements before spacing the dabs.
- Turn **Accumulate** off to limit each point to the strongest pass in a
  stroke. Layer always limits height. Grab uses the initial press.
- For a **Stamp**, choose a picture from the document or use **Add…** and
  then choose the new texture. White gives full effect and black gives
  none. The stamp turns with the stroke. If the picture is missing, choose
  another one or **None** before continuing.
- Each brush remembers its settings during the session. To keep them,
  enter a name under **Brush Presets** and click **Save Preset**.
  Click a saved name to recall it. Enter the same name to update it.
  **Edit ▸ Preferences ▸ Brush Presets** also lets you remove presets.
  Presets belong to your preferences. Each stamped preset looks up its
  picture by texture name in the current document. Give textures unique
  names when sharing a preset across projects.

#### Masks and symmetry

Choose **Mask** in Brushes and paint over the area you want to keep.
Protected points darken in the shaded viewport. Try **Draw** across the
boundary. A fully protected point stays put, and 50% protection halves
the strength of a dab. **Ctrl** removes protection and **Shift** blurs
it while Mask is selected. Press **Esc** to cancel a stroke.

Select the **Sculpt** tag to edit its mask. All layers share it.

- **Invert Mask** exchanges free and protected areas. **Clear Mask**
  removes protection on all levels.
- **Grow Mask** and **Shrink Mask** extend or contract the protected
  area by one edge. **Blur Mask** averages each point with its neighbours.
  **Sharpen Mask** increases contrast around 50%.
- **Selection to Mask** protects selected base points and clears the rest.
  **Mask to Selection** selects base points with at least 50% protection.
- **Mask to New Vertex Map** creates a stored map. Click an existing
  stored map's name to copy its weights into the mask or replace them
  with the mask. Each transfer has its own Undo step.

Transfers use level 0. When you edit a finer mask, shared points keep
their new protection at lower levels. Editing a coarser mask recalculates
finer masks. New edge and face points take the average of their source
points. Switching levels alone preserves fine detail.

In **Mode ▸ Tool**, enable any combination of **Mirror X**, **Mirror Y**
and **Mirror Z**. Each uses the object's local coordinates. For example,
Mirror X reflects across the local YZ plane. Try drawing one cheek with
Mirror X enabled. One Undo removes both strokes. **Front faces only**
skips points whose normals face away from the camera, useful on thin
surfaces. These switches start off and apply across brushes.

### 11.13 Sculpt levels and layers

A coarse mesh holds the large shapes; finer detail needs more points.
Select the **Sculpt** tag in the Object Manager to see its page in the
Attribute Manager.

- **Subdivide** adds a finer level above the highest, smoothed like a
  Subdivision Surface (creases and hard edges stay sharp). The brushes
  then work on that level. A level has about four times the faces of the
  one below, and up to six levels can be added.
- **Edit Level** is the level the Sculpt tool works on, **View Level** the
  one the viewport shows otherwise, **Render Level** the one renders,
  exports, **Make Editable** and **Current State to Object** use. Lower
  the Edit Level to change the large shapes: detail sculpted on finer
  levels follows the surface as it turns and bends.
- **Remove Highest Level** removes the finest level and its detail.
- **Apply to Base** moves the object's own points to where the level-0
  sculpting puts them; finer detail stays as it is.
- **Bake Level to Object** adds a new polygon object holding the Edit
  level as it shows, without the tag, right after the original.

**Layers** keep separate pieces of work apart. The tag starts with
**Base**; **Add Sculpt Layer** adds an empty one and makes it active (the
round button), so the brushes change only it. Its switch turns it off
and its percentage fades it in or out without changing the other layers.
Rename the active layer in **Layer Name**. **Remove Sculpt Layer** removes the
active layer; Base stays. **Enabled** turns the whole tag off and shows
the original mesh.

An object's faces are shared by all Takes. A Sculpt tag in any Take,
including Main, locks the faces. Grid4D blocks Delete, Melt, cuts,
Extrude, Bridge, Weld, Optimize and the Polygon Pen. Moving points,
selections and the other tags still work. To model the faces again,
bake a level to a new object or remove the tag from each Take. Press
**C** (**Make Editable**) to turn a sculpted object into plain polygons at
its Render Level.

### 11.14 Bake sculpt maps

Use **Bake Sculpt Maps…** to put fine sculpt detail on a lower level of
the same object. Start with a polygon object that has UVs and at least
one subdivision on its Sculpt tag. Lay out the UV islands inside the
unit square without overlaps. Where islands overlap, the first triangle
covering a pixel wins.

1. Select the **Sculpt** tag in the Object Manager. In the Attribute
   Manager click **Bake Sculpt Maps…**. Choose a **Source Level** above
   the **Target Level**. The defaults are the finest level and level 0.
2. Choose **Normal**, **Displacement** or **Both**. A normal map changes
   the shading. Displacement can change the silhouette in a final render.
3. Set **Resolution** in pixels. Start with 2048 × 2048. The limit is
   16,777,216 pixels in total and 16,384 along either side.
   **Edge Padding** extends island colours into empty pixels to prevent
   seams when filtering the map. The default is 8 pixels.
4. Set **Search Distance** to cover the deepest recess or highest ridge.
   The search starts at the target surface and takes the nearest hit
   within that distance in either direction along its normal. If the
   result reports misses, try increasing the distance from the default
   10 cm. A missed pixel keeps a neutral normal or zero height.
5. Choose **Embedded** to keep the maps in the document or **Linked** to
   choose a folder when you click **Bake**. Existing files are preserved.
   New files get numbered names when necessary.
6. Optionally enable **Connect Material**. This assigns a new UV material
   based on the object's current material and changes **Render Level** to
   the target. It leaves the original material available for other objects.
   To preview the low mesh, also set **View Level** to the target and
   switch out of Sculpt. The viewport shows displacement as bump.

Click **Bake** and follow the progress bar. **Cancel** or **Esc** discards
the job. On success the Texture Manager lists the maps. A single **Undo**
removes the textures and restores the previous material assignment and
render level. Linked files stay on disk so **Redo** can use them.

All maps use **Linear** colour space. The tangent-space normal map is a
16-bit RGB PNG with positive Y pointing up the picture. For manual
connection, put it in **Normal**. Put the height map in **Bump** and
enable **Displace**. Use these settings for the height format you chose.

| Height format | Mid Level | Bump Height |
|---|---:|---:|
| EXR 32-bit, signed centimetres | 0% | 1 cm |
| PNG 16-bit, grey midpoint | 50% | Twice the search distance |

### 11.15 Paint vertex colours

Select an unlocked, editable polygon object and choose **Mesh ▸ Paint**
or **Paint** in the **Brushes** pane. Unhide any hidden faces and disable
deformers before painting. Paint shows the object's own points at level 0.
For more points, use **Bake Level to Object** on a finer sculpt level and
paint the resulting object.

1. In the Attribute Manager's **Tool** view, choose **Colour**, **Alpha**,
   **Radius** and **Strength**. The first stroke creates a white **Vertex
   Colour** tag. Each point has one colour, even where the UVs split.
2. Drag to paint. Hold **Shift** to smooth or **Ctrl** to erase.
   **Esc** cancels the stroke. Undo restores the whole stroke at once.
   Paint shares the sculpt brush controls for spacing, pressure, falloff,
   stamps, lazy strokes, front faces and the three mirror planes.
3. Use **Fill** to set the chosen colour and alpha on the selected points.
   With no point selection, Fill covers the whole object.
4. To keep several colour sets, add another **Vertex Colour Tag** from
   **Tags** in the Object Manager. Give the tags distinct names. Click
   the one you want to paint, then choose **Tool** in the Attribute
   Manager to return to the brush settings.

| Mode | Effect at full strength |
|---|---|
| Mix | Replace the point colour with the chosen colour. |
| Add | Add each channel, up to 100%. |
| Multiply | Multiply each channel by the chosen value. |
| Lighten / Darken | Choose the higher / lower value in each channel. |
| Erase | Reduce alpha, keeping RGB for later editing. |
| Smooth | Average the colours of neighbouring points. |

Paint previews the tag directly. To use it with lighting and in a final
render, assign a material and enter the tag's exact name in **Base ▸
Vertex Colour**. Leave **Base Color** white for the original colours.
Otherwise the paint tints the material, including its Base Color texture.
Alpha controls how much tint is visible. Zero alpha reveals the original
material. A blank or missing tag name leaves the material unchanged.

**Exchange.** glTF and GLB carry one RGBA set in `COLOR_0`. OBJ carries
RGB after each vertex position and imports it with full alpha. Export
uses the layer named by the material or, when the field is empty, the
first colour tag. Import links the colours to a material automatically.
Keep a Grid4D document to preserve every named layer.

### 11.16 Paint vertex weights

Select an unlocked polygon object with all faces visible. Choose **Mesh ▸
Paint** and switch to **Vertex Map** in the Attribute Manager's **Tool**
view. You can also click a Vertex Map tag to target it directly. With
several maps, select the one you want. If a map uses Fields, choose
**Add Stored Map** to keep its field list intact and paint a separate map.

1. Choose **Add** and leave **Weight** at 100% to start. Drag on the
   object. The first change creates a map if needed, with untouched points
   at zero. Blue means zero influence and yellow means full influence.
2. **Add** and **Subtract** increase or decrease the weight, stopping at
   100% and 0%. **Ctrl** swaps the two. **Replace** moves towards the
   chosen weight. At 50% strength, one full-pressure dab at the centre
   moves a zero weight halfway towards the target. **Smooth** or **Shift**
   blends towards the average of neighbouring points.
3. **Fill** sets selected points to the chosen weight in one step. With
   no points selected it sets every point. Brush strength has no effect
   on Fill.
4. To see the effect on a Bend, add a **Vertex Map** layer to the Bend's
   Fields and enter the name of the painted map. The shape updates as
   you drag. **Esc** restores the map and shape. A finished stroke takes
   one Undo, including any map it created.

Spacing, pen pressure, stamps, falloff and mirror planes work as for
colour painting. The brush follows the surface as it was at the start
of each stroke. Paint works at level 0. Use **Bake Level to Object** to
paint additional points from a finer sculpt level.

### 11.17 Sculpt and paint a creature

Open [Guardian](examples/guardian.g4d) in Grid4D 1.5. Save a working
copy before starting. The head has 1,500 quads and six UV islands with
space between them. The steps below take it from a smooth base to a
painted character with a jaw that bends independently.

**Shape the face.** Select Guardian. Choose **Layout ▸ Sculpt** and
press **F4** for the front view. Press **H** to frame the scene. Add a
**Sculpt** tag from the Object Manager's **Tags** menu and click
**Subdivide** once. Choose **Grab** in Brushes and turn on **Mirror X**.
Pull one cheek out a little. Both cheeks should widen in one stroke.
Switch to **Draw** and build up the brows. Use **Shift** to soften a
ridge. Try Undo and Redo to check both sides together.

**Keep the sockets clear.** Choose **Mask** at full strength and paint
one eye. Look for a matching dark patch over the other eye. Switch to
**Inflate**, reduce Strength to about 35% and stroke across the cheek
towards the lower eyelid. The masked points stay in place.

![Sculpt layout with Inflate, Mirror X and both eye sockets masked](images/manual/sculpt.png)

**Add detail and revise the jaw.** Subdivide until the tag shows level
4. Each subdivision splits a quad into four, giving 384,000 faces here.
Draw short wrinkles beside the mouth with a small **Crease** brush.
Set **Edit Level** to 2, widen the jaw with **Grab**, then return to
level 4. The wrinkles follow the new shape. Turn off **Mirror X**,
choose **Add Sculpt Layer**, name it *Scars* and add a single crease.
Set that layer's strength to 50% to soften just the scar.

**Bake a lighter version.** Save the sculpt. In **Bake Sculpt Maps…**
choose level 4 as the source, level 1 as the target and **Both** maps.
Choose **Embedded** and **Connect Material**. Click **Bake**, then
render. The new material supplies the detail while the render uses
level 1. Use Undo and render again to compare with the original level
4 surface. Redo restores the baked maps. For maps on the original
1,500 quads, repeat with target level 0.

**Colour the skin.** Choose **Paint ▸ Vertex Colour** in the Tool view.
Deselect all points. Use **Fill** for the base colour, then **Mix** to
paint a lighter muzzle and contrasting marks. Name the Vertex Colour
tag *Lagoon*. In the baked material, enter *Lagoon* in **Base ▸ Vertex
Colour** and set **Base Color** to white. Render to check the tint.

![Paint in Mix mode with the Lagoon colour set on the base points](images/manual/paint-colours.png)

**Isolate the jaw.** Switch Paint to **Vertex Map**. Enable **Mirror X**
and brush the chin with **Add** at 100% weight. Name the map *Jaw*.
Add a **Bend** as a child of Guardian. In the Bend's **Fields** tab,
add a **Vertex Map** layer named *Jaw*. Give the Bend a small,
nonzero strength. Select Guardian again and paint the yellow area
out towards the cheeks. Check that the blue forehead stays put.
Press **Esc** during a stroke to restore the previous bend. Save and
reopen the working copy to pick up where you left off.

![The Jaw map with full weight at the chin fading to zero above the mouth](images/manual/paint-weights.png)

## 12. Generators: Subdivision Surface, Boolean, Symmetry, Instance, Join and Reduce

A **generator** is an object that builds its shape from its children. This
section covers the **Subdivision Surface**, the **Boolean** (§12.5), the
**Symmetry**, **Instance** and **Join** (§12.6) and the **Reduce** (§12.7); the
spline generators (Extrude, Lathe, Sweep, Loft) and the Spline Boolean are in
[§13.4–13.9](#134-extrude-from-outline-to-solid).
The Subdivision Surface turns a coarse polygon mesh, the **cage**,
into a smooth, rounded surface. The result updates live while you keep modelling
the few points of the cage.

![A cube smoothed by a Subdivision Surface, with its parameters in the Attribute Manager](images/manual/sds_object.png)

### 12.1 Creating one

- Select the object to smooth, then **Alt + click** the Subdivision Surface button
  (the green button at the right end of the command palette), or hold Alt while you
  choose **Create ▸ Generator ▸ Subdivision Surface**. The generator takes the
  object's place in the hierarchy and the object becomes its child. The object
  stays where it was. This is one undo step.
- Without Alt you get an empty generator at the top of the Object Manager. To give
  it a cage, drag an object onto it in the Object Manager.

![Create ▸ Generator](images/manual/menu_generator.png)

What gets smoothed:

- The generator smooths its **first child**, the cage. The cage can be a polygon
  object or a primitive (a Cube works without Make Editable).
- If the cage has children of its own, they are merged with it and smoothed as one
  mesh.
- Further children of the generator are drawn as they are.
- Pieces of the cage that are not joined are smoothed separately, for example the
  caps of an editable cylinder. Run **Optimize** (U~O) on the cage first to merge
  them.

### 12.2 Working with the cage

- In Model mode, clicking the smooth surface selects the **generator**: move it, or
  change its parameters.
- To reshape the result, select the **cage** in the Object Manager and switch to
  Points, Edges or Polygons mode. The cage's points and edges are drawn over the
  smooth surface, every modelling tool works on them, and the surface follows each
  change at once.

![Editing the cage in Points mode: the cage's points and edges around the smooth surface](images/manual/sds_cage.png)

### 12.3 Parameters

Select the generator and open **Attribute Manager ▸ Object**:

| Parameter | Meaning |
|-----------|---------|
| Type | **Catmull-Clark (N-Gons)**: every polygon with *n* corners becomes *n* quads, then the surface is smoothed. It is the only type for now. |
| Subdivision Viewport | How many times the viewport subdivides (0 shows the cage itself, 6 at most). Each level multiplies the polygons by about four, so keep it low (2) while modelling. |
| Subdivision Renderer | The level for final renders ([§20](#20-rendering)). |
| Linear Pre-Subdivision | Splits the cage this many times *without* smoothing before the smoothing levels, which keeps the result closer to the cage. |
| Boundary Interpolation | How open borders (the edge of a plane) are smoothed. **Edge and Corner** keeps a border's corners in place; **Edge** rounds them off as well. |

**Creases** keep chosen edges of the cage sharp without extra edge loops.
Select the cage's edges in Edges mode and pick **Mesh ▸ Crease**: drag left
or right in the view to set their crease (from 0 %, round as usual, to 100 %,
sharp at every level), or type it in the tool's **Crease** field and click
**Apply**. Creased edges are tinted in Edges mode. A crease below 100 % stays
sharp for the first levels and rounds off after them (each 1/6 of the crease
is one level), so a softer crease makes a softer edge.

![A box under a Subdivision Surface, its top edges creased to 100 %](images/manual/crease.png)

### 12.4 Switching it off and baking it

- **Q** switches the generator off and on, and so does its check mark in the Object
  Manager. While it is off, the cage shows as a normal object. If the cage (or
  anything else inside the generator) is selected, Q switches the generator above
  it.

  ![The generator switched off with Q: the cage shows as a plain cube, and the Object Manager marks the generator with a red cross](images/manual/sds_disabled.png)

- **Make Editable** (C) on the generator replaces it with one polygon object holding
  the smooth mesh, at the **Subdivision Viewport** level. The cage is removed. One
  undo step brings both back. A generator that is switched off is left as it is.

### 12.5 Boolean: cutting and joining solids

The **Boolean** combines two objects as solids, live: a block with holes
drilled by cylinders, two parts joined into one, the piece two shapes share.
The objects stay ordinary objects — move, turn, scale or reshape either, and
the result follows.

![A block with two holes: the Boolean's second input is a group of two cylinders](images/manual/boolean.png)

**Creating one**: select the object to cut and **Alt + click** the Boolean
button in the command palette (or hold Alt while choosing **Create ▸
Generator ▸ Boolean**): the Boolean takes the object's place and the object
becomes its first child. Then drag the cutting object onto the Boolean in the
Object Manager, below the first. Without Alt you get an empty Boolean to drag
both onto.

What it uses:

- Its **first child** is the object that is kept (A), its **second child**
  the one that cuts or joins (B). Each counts **with its own children**: to
  cut several holes at once, put the cutters in a group (a Null) and make
  the group the second child, as in the picture.
- Either input may be any object with a surface — a primitive, a polygon
  object, a deformed object, or **another generator**, such as a second
  Boolean or a Subdivision Surface. Further children are drawn as they are.
- Both inputs are hidden while the Boolean is on; switch it off (**Q**, or
  its check mark) to see and edit them as they are.

Its settings, in **Attribute Manager ▸ Object**:

| Parameter | Meaning |
|-----------|---------|
| Mode | **Subtract** (the default): A with B's volume cut away, closed where B cut. **Union**: everything inside either, as one surface. **Intersect**: only what is inside both. **Without**: A's surface outside B, left **open** where B cut it (no walls from B). |
| Merge Faces | The pieces each face was cut into become polygons again, so a cut square stays a few clean polygons. Off: triangles. |
| Select Cut Edges | Make Editable leaves the edges along the cut selected, ready for a bevel. |
| Weld | Points of the result closer than this are joined (0.01 cm). |

Good to know:

- The inputs should be **closed** solids, facing out. Slightly open ones
  (a missing cap, small gaps) still work: what counts as inside is decided
  the way a closed one would be.
- Faces lying in each other's plane, shared edges, inputs that only touch:
  all are handled exactly, never by guessing.
- When something is wrong — fewer than two inputs with a surface, a broken
  input — the Boolean shows its first input as it is, and the line under its
  settings says why.
- The result's texture coordinates come from the inputs' own.
- A very heavy Boolean (one that takes longer than about a thirtieth of a
  second to rebuild) keeps its last result **while you drag** one of its
  inputs, and rebuilds when you let go; the status bar says *A slow
  generator updates when you release*. Light ones follow every movement.
- **Make Editable** (C) replaces the Boolean with one polygon object (its cut
  edges selected when *Select Cut Edges* is on) and removes both inputs; one
  undo step brings everything back. **Current State to Object** makes a copy
  and keeps the Boolean. Renders and exported files use the result.

### 12.6 Symmetry, Instance and Join

Three small helpers that keep modelling quick and undoable.

![A cone as one half; the Symmetry adds its mirror image](images/manual/symmetry.png)

**Symmetry** — model one half, see the whole. Select the half and **Alt +
click** the Symmetry button (or Alt with **Create ▸ Generator ▸ Symmetry**):
its children are shown together with their mirror image, joined where they
meet the mirror plane.

| Parameter | Meaning |
|-----------|---------|
| Mirror Plane | **ZY** mirrors left and right (the default), **XY** front and back, **XZ** up and down — the Symmetry's own planes, so turning or moving it moves the mirror. |
| Weld Points | Points of the half and of its mirror that meet at the plane become one point, so the whole has no seam. |
| Tolerance | How near the plane a point counts as on it (0.01 cm). |
| Hold Points on Plane | Points within the tolerance are moved exactly onto the plane, so a point that is a hair off never opens a gap. |
| Flip | The mirror image comes first: the shape is the same, the order of its points changes. |

Keep modelling the half: its points, edges and polygons stay editable in the
component modes while the mirror follows each change. The mirror half's
textures are mirrored back so they read the right way round. **Make Editable**
(C) bakes the whole into one polygon object, the half's points first, so a
selection you made on the half still names the same points.

**Instance** — the same object shown again, without a copy. Select an object
and click the Instance button (**Create ▸ Generator ▸ Instance**): the new
Instance shows that object and everything below it — deformed, animated, a
generator's result — at its own place. Change the original and every
Instance follows. A thousand Instances cost almost nothing, since no shape is
copied. Pick another object in **Reference Object** (Attribute Manager ▸
Object) to show something else.

- An Instance with its own material shows its copy in that material; without
  one the copy keeps the original's.
- Clicking a copy in the view selects the Instance.
- An Instance of itself, of an object above it, or a chain of Instances that
  comes back to its start shows nothing; so does one whose object was
  deleted (undo brings it back).
- **Make Editable** (C) turns an Instance into a group of real copies;
  **Current State to Object** and exported files do the same.

**Join** — its children as one mesh. Select the objects (or their group)
and **Alt + click** the Join button: they are merged into one polygon mesh,
and points closer than **Tolerance** (0.1 cm) are joined when **Weld** is on.
As the input of another generator the Join counts as one object: put it in a
Subdivision Surface to smooth separate parts together, or make it a
Boolean's second input to cut with several shapes at once. **Make Editable**
gives one polygon object.

### 12.7 Reduce: fewer polygons

The **Reduce** makes heavy meshes lighter — a scan, an imported model, a
finely subdivided shape — while keeping their form. Select the object and
**Alt + click** the Reduce button (or Alt with **Create ▸ Generator ▸ Reduce**):
the Reduce shows its children with a share of their triangles.

![A sphere kept at 8 % by a Reduce, beside the whole sphere](images/manual/reduce.png)

| Parameter | Meaning |
|-----------|---------|
| Keep | The share of the triangles kept, 0 – 100 % (50 % at first). It can be animated with its key button. |
| Keep Borders | Open edges (holes, the rim of a plane) keep their outline. |
| Keep UV Seams | Where the texture is cut, the cut stays, so the picture does not tear. |
| Children Together | On: all its children are reduced as one mesh. Off: each child keeps its own share. |

The first result takes a moment on a large mesh (a million triangles takes
a few seconds); after that, dragging **Keep** is immediate, because only the
share changes. The points that remain are the original's own, with their
texture coordinates. The result is made of triangles. **Make Editable** (C)
bakes it into a polygon object; **Current State to Object** copies it.

## 13. Splines

A **spline** is a curve: an outline, a path or a profile. Splines are drawn as
lines in every display mode and are not visible in a render; the generators
Extrude, Lathe, Sweep and Loft turn them into surfaces (§13.4–13.7); the
Spline Boolean combines them into new outlines (§13.9).

![The seven spline primitives, the Star selected; the toolbar's spline button opened](images/manual/splines.png)

**Creating**: **Create ▸ Spline ▸ …**, or the spline button in the command
palette (the circle after the Light button), which opens the list of splines.
A new spline lies in the **XY plane** — facing the front view — at the origin,
and is selected.

| Spline | Parameters (Attribute Manager ▸ Object) |
|--------|-------------------------------------------|
| Circle | Radius; **Ellipse** (a second radius, along Y); **Ring** (an inner circle, Inner Radius) |
| Rectangle | Width, Height; **Rounding** with its Rounding Radius |
| Arc | **Type**: Arc (the open curve), Sector (closed through the centre), Segment (closed by a straight line), Ring (the band between Radius and Inner Radius); Start and End Angle (0° points along +X) |
| n-Side | Radius, Sides; Rounding with its Rounding Radius |
| Star | Inner and Outer Radius, Twist (turns the inner points), Points |
| Helix | Start and End Radius, Start and End Angle (the difference sets the turns: 720° = two), Radial Bias and Height Bias (50 % = even), Height, Subdivision (points along the coil) |
| Flower | Inner and Outer Radius, Petals |
| Text | The text itself (several lines), Align, Height, Horizontal and Vertical Spacing — see [§13.8](#138-text) |

Every spline also has:

- **Plane**: XY (facing the front), ZY (facing the side) or XZ (lying on the
  floor). A helix rises along the plane's normal.
- **Reverse**: runs the curve the other way (it looks the same; generators use
  the direction).
- **Intermediate Points**: how the curve is cut into straight pieces —
  **Adaptive** (the default: a new piece where the curve turns by more than
  Angle, 5°), **Natural** and **Uniform** (Number points between each pair of the
  spline's points: at even steps, or evenly spaced along the curve),
  **Subdivided** (Adaptive, and no piece longer than Maximum Length) or **None**
  (only the spline's own points). Smaller angles and larger numbers give
  smoother curves.

**Selecting**: click on or near the line (a few pixels away is enough); a click
inside a closed spline selects what is behind it. A selected spline is drawn in
the selection colour, with the gizmo at its axis. Splines can be moved, rotated
and scaled, framed (H, O), hidden from a view with **Filter ▸ Spline**, undone
and saved like every other object.

### 13.1 Editing a spline's points

**Make Editable** (**C**, or the top button of the mode palette) turns a spline
into an editable **Spline** object: the same curve, now made of its own points
(a circle has four, with Bezier tangents). The plane and Reverse are built into
the points; the intermediate points stay.

![An editable circle in Points mode: the selected point with its two tangent handles and the gizmo; Type and Close Spline in the Attribute Manager](images/manual/spline-points.png)

In **Points mode** the spline's points show as small squares:

- **Click** a point to select it; **Shift** adds, **Ctrl** removes, a click on
  empty space clears. The **Rectangle Selection** tool takes the points inside
  its frame; the **Live Selection** tool those its brush passes over.
  **Select ▸ Select All**, **Deselect All** and **Invert** work on the points.
- The **gizmo** sits at the centre of the selected points: **Move**, **Scale**
  and **Rotate** them; their tangents turn and scale with them.
- On a **Bezier** spline each selected point shows its two **tangent handles**
  (the small dots at the ends of the thin lines). **Drag a handle** to bend the
  curve: the opposite handle turns with it so the curve stays smooth. Hold
  **Shift** while dragging to move one handle alone and make a corner. **Esc**
  cancels a drag.
- **Delete** removes the selected points; the curve closes through the others.

The **Object** tab of an editable spline has **Type** (Linear, Cubic, Akima,
B-Spline, Bezier — changing to Bezier gives points without handles smooth ones),
**Close Spline**, the Intermediate Points, and the number of points and
segments. Every change is one undo step, and the selected points are saved with
the document.

### 13.2 Drawing splines with the Pen

**Create ▸ Spline ▸ Pen** picks the **Pen** tool. Its option, in the Attribute
Manager's **Mode ▸ Tool**, is the **Type** of the spline it starts (Bezier,
unless you choose Linear, Cubic, Akima or B-Spline).

![A spline drawn with the Pen and smoothed with Soft Interpolation; the Pen's Type option in the Attribute Manager](images/manual/spline-pen.png)

- **Click** in the viewport to add a point. The first click makes a new
  **Spline** object (selected, at the origin); every click after it adds a
  point to its end.
- **Click and drag** to add a point and pull out its tangents: the curve leaves
  the point in the direction you drag.
- Points land on the **grid**: the floor in the perspective view, the view's own
  plane in the Top, Front and Right views.
- **Click the first point** (with at least three points drawn) to close the
  spline. **Esc** or **Enter** finishes an open spline; so does choosing another
  tool. The next click then starts a new spline.
- With an editable spline selected, the Pen adds to it: a new segment if it is
  closed.
- Each point is one undo step (**Ctrl+Z** removes the last one).

### 13.3 Spline commands

**Mesh ▸ Spline** works on the selected editable spline, on the points selected
in Points mode:

- **Hard Interpolation** removes the points' tangents: sharp corners.
- **Soft Interpolation** gives the points smooth tangents, following their
  neighbours.
- **Reverse Sequence** runs the spline the other way (only the segments with
  selected points, or all of them when no point is selected). The curve looks
  the same; its direction matters to generators such as Sweep.
- **Set First Point** makes the selected point the first of its closed segment.

The selection stays on the same points, and each command is one undo step.

### 13.4 Extrude: from outline to solid

The **Extrude** generator pushes a spline along a direction and closes it with
lids, so a flat outline becomes a solid: a Circle becomes a disc, a Circle with
a Ring a tube, a Star a star-shaped block.

![Five splines extruded: a ring, a rounded rectangle, a star, a flower and an open arc; the Extrude's Object properties](images/manual/spline-extrude.png)

1. Select the spline and hold **Alt** while you choose **Create ▸ Generator ▸
   Extrude** (or the Extrude button in the toolbar). The Extrude takes the
   spline's place and the spline becomes its child. Without Alt you get an
   empty Extrude: drag a spline onto it in the Object Manager.
2. The spline stays visible as a line: click it to select it, edit its points
   or change its parameters, and the solid follows.

The Attribute Manager's **Object** tab:

- **Direction**: **Auto** pushes the spline straight out of its plane (a spline
  in the XY plane goes along Z). **X**, **Y** and **Z** push along that axis of
  the Extrude. **Custom** pushes along the **Movement** vector's direction;
  **Absolute** moves the spline by exactly the **Movement** vector.
- **Offset**: how far (20 cm by default). A negative offset goes the other way.
- **Subdivision**: how many rings of polygons the walls have along the way.
- **Reverse Normals**: turns the walls inside out (for open splines, whose
  outside the Extrude cannot know). The lids are not affected.
- **Hierarchical**: off, only the Extrude's first child is extruded; on, every
  spline under it is, each on its own (put several splines under a Null).
- **Start Cap** / **End Cap**: the lids at the start and at the end. Only closed
  splines get lids; an open one (an Arc) gives just a wall.
- **Caps Type**: **N-Gons** makes each lid one polygon, **Triangles** cuts it into
  triangles.

**Holes**: a spline with an outline inside another (a Circle with **Ring**, a
Rectangle and a smaller one in one editable spline) gets lids with the inner
outline cut out; an outline inside a hole is filled again. Whichever way the
outlines were drawn, the solid faces outwards.

As with every generator, **Q** switches it on and off, and **Make Editable** (C)
turns the solid into one polygon object (the spline goes with it). Renders show
the solid; the spline itself is never rendered.

### 13.5 Lathe: turning a profile

The **Lathe** generator spins a spline around its own **Y axis**, the way a
lathe turns wood: draw half the outline of a vase, a glass or a bottle and get
the whole object.

![A vase, a torus, a screw, a half turn with caps and a shrinking spiral, all made with the Lathe; its Object properties](images/manual/spline-lathe.png)

1. Draw the profile in the **XY** plane (the Front view), to the right of the Y
   axis. A profile that starts on the axis closes the bottom.
2. Select it and hold **Alt** while you choose **Create ▸ Generator ▸ Lathe**
   (or the Lathe button in the toolbar). The profile becomes the Lathe's child
   and stays visible as a line, so you can keep editing it.
3. To move the profile away from the axis (a ring, a torus), move the spline
   under the Lathe, not the Lathe itself: the axis goes where the Lathe goes.

The Attribute Manager's **Object** tab:

- **Angle**: how far the profile turns (360° is a full turn; 180° half). Angles
  over 360° wind round again.
- **Subdivision**: steps along the turn: more steps, rounder result.
- **Movement**: how far the profile rises along Y from start to end. With an
  angle of several turns this makes a screw thread or a spring.
- **Scaling**: the profile's size at the end, in percent. Less than 100 %
  shrinks it as it turns (a snail's shell); it grows and shrinks around the
  Lathe's centre.
- **Reverse Normals**: turns the surface inside out (caps unaffected).
- **Start Cap** / **End Cap** and **Caps Type**: when a closed profile does not
  come back to where it started (less than a full turn, a Movement or a
  Scaling), its two ends get lids, as with the Extrude.

A full turn closes on itself and shares the points on the axis, so a vase's
bottom has one centre point. Q, Make Editable and rendering work as for the
Extrude.

### 13.6 Sweep: a profile along a path

The **Sweep** generator moves a cross-section (the **profile**) along a
**path**: a small circle along a helix becomes a spring, a rectangle along a
larger rectangle a picture frame, a star along an arc a twisted horn.

![A spring, a picture frame, a tapering twisted horn and a partly grown tube, all Sweeps; the Sweep's Object properties](images/manual/spline-sweep.png)

1. Draw the profile in the **XY** plane (the Front view), centred on its own
   origin, and the path anywhere.
2. Select the **profile first**, then **Shift+click** the path, and hold **Alt**
   while you choose **Create ▸ Generator ▸ Sweep** (or the Sweep button in the
   toolbar). Both become the Sweep's children: the **first child is the
   profile, the second the path**. You can also drag them onto an empty Sweep in
   that order.
3. Both stay visible as lines. Editing or moving the path reshapes the result;
   moving the profile object does not (only its shape counts).

The Attribute Manager's **Object** tab:

- **End Scale**: the profile's size at the end of the path (it changes evenly
  from 100 % at the start). Use it to make the shape taper.
- **End Rotation**: how far the profile has turned about the path by its end:
  a twist.
- **Start Growth** / **End Growth**: sweep only part of the path, by length.
  Animate End Growth from 0 % to 100 % to "draw" a tube along its path.
- **Parallel Movement**: the profile keeps its orientation and is only moved.
- **Constant Cross Section**: at sharp corners of the path the profile is
  stretched so the walls keep their thickness (on by default).
- **Banking**: on, the profile turns with the path as little as possible from
  point to point, starting in the path's own plane; off, it stays level (its X
  axis horizontal), which can twist it where the path rises steeply.
- **Reverse Normals** and the **Caps**: as for the Extrude. A closed path makes
  a closed ring without caps (unless only part of it is swept).

Q, Make Editable (the profile and path go with it) and rendering work as for
the other generators.

### 13.7 Loft: a skin over sections

The **Loft** generator stretches a skin over a row of splines, its
**sections**: circles of different sizes make a vase, a circle and a square a
transition piece, open arcs a curved sheet.

![A vase from four circles, a circle-to-square piece, a looped ring and a sheet over four arcs, all Lofts; the Loft's Object properties](images/manual/spline-loft.png)

1. Draw the sections and place them where the skin should pass (for a vase:
   circles in the **XZ** plane, one above the other).
2. Select them **in the order the skin should pass through them** (click the
   first, Shift+click the others) and hold **Alt** while you choose **Create ▸
   Generator ▸ Loft**. They become the Loft's children in that order. You can
   also drag splines onto a Loft; their order in the Object Manager is the
   order of the skin.
3. The sections stay visible: move, scale or edit one and the skin follows.

The Attribute Manager's **Object** tab:

- **Subdivision U**: points around each section (a closed section gets one
  fewer, since its last point would be its first). Sections are spaced
  evenly by length from their **first point**: if the skin twists, line the
  first points up with **Mesh ▸ Spline ▸ Set First Point**.
- **Subdivision V**: rings along the skin, spread by the distance between
  sections; every section gets a ring. **Per Segment** spreads them evenly
  between each pair of sections instead.
- **Organic Form**: off, the skin passes exactly through every section; on,
  it becomes looser and smoother and only touches the first and last.
- **Loop**: joins the last section back to the first, for a closed ring.
- **Linear Interpolation**: straight lines between sections instead of curves.
- **Reverse Normals** and the **Caps**: as for the Extrude; the first and last
  sections get caps when they are closed and the skin is not looped.

A Loft with a single closed section covers it with a flat cap. Q, Make Editable
(every section goes with it) and rendering work as for the other generators.

### 13.8 Text

**Create ▸ Spline ▸ Text** (or Text in the toolbar's spline list) writes text as
splines: the outline of every letter, with the holes of letters such as *o*,
*a* and *B*. Put it under an **Extrude** for solid 3D letters.

![Extruded text and a two-line Text spline; its Object properties with the text field](images/manual/spline-text.png)

The Attribute Manager's **Object** tab:

- **Text**: type the text; **Enter** starts a new line. The splines change as
  you type.
- **Font**: Ubuntu Light, the typeface of Grid4D's own interface (other fonts
  are planned).
- **Align**: **Left** (lines start at the object's origin), **Center** (lines are
  centred on it) or **Right** (lines end at it).
- **Height**: the font size, in centimetres (200 cm by default).
- **Horizontal Spacing**: extra space between letters (negative values pull
  them together). **Vertical Spacing**: extra space between lines.
- **Plane**, **Reverse** and **Intermediate Points**: as for the other splines.

The first line sits on the object's X axis (its baseline), further lines go
downwards. **Make Editable** (C) turns the text into an editable spline with
one closed segment per contour, so single letters can be edited point by
point.

### 13.9 Spline Boolean: shapes from shapes

The **Spline Boolean** combines closed splines as flat shapes, live, and
gives a spline: put circles, rectangles and text under it and get a logo
outline, a gasket with holes or a cookie-cutter profile. Select the splines
and **Alt + click** the Spline Boolean button (or Alt with **Create ▸
Generator ▸ Spline Boolean**).

![A plate extruded from a rectangle minus two circles](images/manual/spline_boolean.png)

| Parameter | Meaning |
|-----------|---------|
| Mode | **Union**: inside any of the shapes. **Subtract**: the first child minus all the others. **Intersect**: inside all of them. **Exclusive**: inside an odd number of them. |
| Plane | **XY**, **ZY** or **XZ**: the plane, in the Spline Boolean's own axes, the shapes are laid flat on. A child turned out of the plane is pressed flat onto it. |

- Only **closed** splines count; open ones are ignored. Holes inside one
  child (the hole of an *O* in a Text) stay holes.
- Its children are hidden; the Spline Boolean draws the result in its own
  colour, outlines and holes as separate closed parts. Edges that lie on top
  of each other and shapes that touch at a corner give clean outlines.
- Put it under an **Extrude**, **Lathe**, **Sweep** or **Loft** like any
  spline: a plate with round holes is a rectangle minus circles, extruded.
  Moving a child updates everything above it at once. A Spline Boolean may
  also hold another Spline Boolean.
- **Make Editable** (C) turns it into an editable spline of straight lines
  through the same points; **Current State to Object** copies it. Exported
  files leave it out, like every spline.

## 14. Deformers

A **deformer** changes the shape of other objects without touching their
points: bend a tube into an arch, curl a column into an S — and keep editing the
original or animate the deformer. There are thirteen: **Bend**, **Twist**,
**Taper**, **Bulge** and **FFD**, which work through a box, and **Wrap**,
**Follow Spline**, **Displace**, **Project to Surface**, **Smooth** and
**Explode** (§14.6). **Point Offsets** (§14.6a) keeps changes made by hand, and the
**Skin** (§24.5) bends a mesh with its joints.

![Three Bends: a tube bent into an arch, a column curled into an S, a Subdivision Surface bent towards the back; the selected Bend's box and its Object properties](images/manual/deformer-bend.png)

### 14.1 How deformers work

- A deformer changes its **parent** and **everything below the parent**. To
  bend one object, put the deformer under it; to bend several together, put
  them and the deformer under one Null.
- **Creating:** **Create ▸ Deformer ▸ …** or a deformer button in the
  toolbar adds a deformer at the top of the Object Manager. Hold **Shift** to add
  it **under the selected object, sized to it** — the quickest way to bend one
  object.
- The deformer's **box** is drawn as lines (violet, orange when selected),
  bent the way it bends. Click near its lines to select it. Move, rotate and
  scale the deformer to place its effect; the box is never rendered.
- Several deformers apply one after another: the ones under the object first,
  then those further up.
- With a **Subdivision Surface**, a deformer under the cage bends the cage
  before it is smoothed; a deformer under the Subdivision Surface itself,
  beside the cage, bends the smooth result.
- The check mark in the Object Manager switches a deformer off; hiding it only
  hides its box. The deformed object's own points never change: Make Editable
  keeps the undeformed shape.
- **Filter ▸ Deformer** hides the boxes in a view (the deformation stays).
- **Fields** limit where a deformer works: its **Fields** tab is the same
  as an effector's (§15.5). With no fields it bends everything fully; with
  a Sphere field, say, only the points inside the sphere bend, and those
  near its edge partly, as far as the field's value says. Move the field
  and the bend follows. With a deformer selected, **Create ▸ Field** adds
  the new field to it at once. (The Explode deformer, which splits the
  mesh, always works fully.)

### 14.2 Bend

The Attribute Manager's **Object** tab:

- **Size**: the box. Its height (Y) is the part that bends.
- **Mode**: **Limited** bends what is inside the box and carries the rest along
  straight; **Within Box** bends only what is inside the box and leaves the rest
  where it is; **Unlimited** bends the whole object.
- **Strength**: how far the box's height bends round, in degrees: 90° is a
  quarter circle, 360° a full ring; negative values bend the other way.
- **Angle**: the direction of the bend around the deformer's Y axis (0° towards
  its X axis).
- **Keep Y-Axis Length**: on, the bent part keeps its length; off, its two ends
  stay the box's height apart, so it stretches as it bends.
- **Origin**: where the bend starts — **Bottom** (the top bends over), **Top**
  (the bottom bends), **Center C-Shape** (both halves curl the same way) or
  **Center S-Shape** (they curl opposite ways).
- **Fit to Parent**: sizes the box to the parent and centres it there.

Strength, Angle and Size have key buttons: animate Strength to make an object
bend over time. Objects need enough segments along the bend to look smooth (a
Cube with one height segment cannot bend).

### 14.3 Twist, Taper and Bulge

![A twisted column, a tapered cylinder and a bulging one; the selected Bulge shows its orange handle](images/manual/deformer-twist-taper-bulge.png)

All three work along the deformer's Y axis, through the box's height, and have
the same **Size**, **Mode** and **Fit to Parent** as the Bend.

- **Twist** turns the object about Y, more and more towards the top of the box:
  **Angle** is how far the top turns relative to the bottom (720° = two turns).
- **Taper** narrows the object towards the top of the box: **Strength** 100 %
  brings the top to a point, negative values widen it. **Curvature** makes the
  narrowing curve (slow at the bottom, fast at the top); **Fillet** eases it in
  and out at both ends.
- **Bulge** swells the middle of the box: **Strength** 100 % doubles the width
  in the middle, negative values pinch it. **Curvature** makes the swell flatter
  and wider; **Fillet** softens it where it meets the top and bottom.

Size, Angle, Strength and Curvature have key buttons.

### 14.4 The strength handle

With a deformer selected (Model mode), an **orange handle** sits on its box —
at the bent end of a Bend, at the top of a Twist or Taper, at the middle of a
Bulge. **Drag it** to change the strength in the view: the Bend follows the
pointer along its arc, the Twist turns with it around the axis (winding on past
a full turn), Taper and Bulge follow its distance from the axis. Hold **Shift**
to step the value (5° or 5 %). Each drag is one undo step; **Esc** while
dragging puts it back. The handle wins over the move arrows when it sits on
one.

### 14.5 FFD

The **FFD** surrounds the object with a **lattice** of points; moving its points
reshapes the object smoothly, like pushing soft clay — lift the middle of the
top to make an egg, push one side out, pinch a waist.

![An FFD in Points mode: its lattice points over a sphere, the top's middle point lifted and one side pushed out](images/manual/deformer-ffd.png)

1. Add an FFD under the object (**Shift** + **Create ▸ Deformer ▸ FFD** with the
   object selected): its box and lattice fit around it.
2. Select the FFD and switch to **Points** mode. The lattice points appear;
   select them as you select a spline's points (click, Shift / Ctrl, rectangle
   or Live Selection, Select All) and move, scale or rotate them with the
   gizmo. The object follows, most strongly near the points you move.

The Attribute Manager's **Object** tab:

- **Size** and **Mode**: as for every deformer. Changing Size scales the lattice
  with the box.
- **Grid Points X / Y / Z** (2 – 20): how many lattice points along each axis.
  Changing them starts a new, regular lattice.
- **Reset Lattice**: puts every point back on its grid.
- **Fit to Parent**: as for every deformer (the lattice is scaled to the new
  box).

Lattice points cannot be deleted, and the lattice is edited rather than
animated.

### 14.6 Wrap, Follow Spline, Displace, Project to Surface, Smooth and Explode

![A plane wrapped round a cylinder, a bar laid round a circle, a plane displaced by noise, a cube pulled towards a sphere and an exploding sphere; the Displace's Object properties](images/manual/deformers-2.png)

These six are created and placed like the others (**Create ▸ Deformer ▸ …**,
**Shift** to put one under the selected object) and change their parent and
everything below it. Except for the Wrap, they have no box: they show a small
violet cross where they stand. Every one has a **Strength** (0 – 100 %, with
a key button): 0 % leaves the object as it is, 100 % applies the full effect,
anything between blends the two.

**Wrap** lays a flat object round a cylinder or a sphere — a label round a
bottle, a map round a globe.

- **Shape**: **Cylinder** or **Sphere**, drawn as circles round the deformer's
  Y axis.
- **Width** and **Height**: the flat region, in the deformer's X and Y, that
  goes round the shape. **Width** is spread from **Start Angle** to **End
  Angle** (−180° to 180°: once round); on a Sphere, Height goes from pole to
  pole.
- **Radius**: the shape's radius. What sticks out of the flat region (along
  the deformer's Z) stands off the shape by as much.
- Radius, Start Angle and End Angle have key buttons: animate End Angle to roll
  a sheet up.

**Follow Spline** lays an object along a spline — a train along its track, a
ribbon along a path.

- **Spline**: the path (pick any spline object in the list). Without one,
  nothing happens.
- **Axis**: the object's own axis that is laid along the path (+Y by default).
- **Fit**: **Keep Length** keeps the object as long as it is; **Fit to
  Spline** stretches it over the whole path.
- **Path Offset**: where along the path the object starts, as a share of the
  path's length. Animate it (it has a key button) to send the object along
  the path; on a closed path it goes round and round.

**Displace** pushes points in or out — by noise, for rough rock or water, or
by the brightness of a picture.

- **Source**: **Noise** or **Texture**.
- With Noise: **Noise Scale** (the size of the bumps), **Octaves** (how many
  layers of finer detail, 1 – 8) and **Seed** (another pattern).
- With Texture: **Texture** (a picture added in the Texture Manager) and
  **Mapping**: **UV** reads it through the object's UVs, **Flat** lays it
  across the deformer's X and Y, 100 cm a picture. Until the picture has
  loaded, nothing moves.
- **Height**: how far a white point moves; **Mid Level**: the brightness that
  stays where it is (points darker than it move in, brighter ones out).
- **Direction**: along each point's **Normal**, or along X, Y or Z.

The object needs enough points to show the detail: a plane with many
segments, or a Subdivision Surface around the Displace's parent.

**Project to Surface** pulls points onto another object — a decal onto a
car body, a road onto a terrain.

- **Target**: the object to pull onto (a polygon object or a primitive).
- **Mode**: **Nearest Point** (each point to the nearest place on the target),
  **Along Direction** (straight down the deformer's −Z axis: point the
  deformer at the target) or **Along Normal** (along each point's normal,
  whichever side is nearer). Points that find nothing stay where they are.
- **Offset**: how far the points stay off the target's surface.

**Smooth** evens out an object's points, rounding off sharp bumps.

- **Iterations** (1 – 200): how many smoothing passes.
- **Keep Volume**: on, the object keeps its size; off, it shrinks as it
  smooths.
- **Keep Borders**: on, open borders (the edge of a plane) do not move.

**Explode** flings an object's polygons apart, outward from the deformer.

- **Strength** is how far the explosion has gone: animate it from 0 % to
  100 %. At 0 % the object is whole.
- **Distance**: how far the polygons have flown at 100 %; **Variation**:
  how much that differs from polygon to polygon.
- **Spin**: how far each polygon has turned at 100 %; **End Size**: each
  polygon's size at 100 % (0 % shrinks them away); **Seed**: another
  pattern.

Current State to Object (§14.7) keeps any of these effects as a polygon
object; a deformer inside a generator's input (a Subdivision Surface's cage,
for example) changes the input before the generator uses it.

### 14.6a Point Offsets

**Point Offsets** keeps hand edits of a deformed shape — a bent pipe that
pinches, a wrapped label that creases — while the deformers stay live.

1. Select the polygon object and add **Create ▸ Deformer ▸ Point Offsets**
   with **Shift** (under the object). Put it **after** the object's other
   deformers in the Object Manager.
2. In **Points** mode the object's points are now shown where the
   deformers put them. Move them (the Move, Scale and Rotate handles, or
   Tweak; soft selection works too): the mesh itself does not change — the
   move is kept in the Point Offsets as an offset per point, and the
   deformed surface follows. Each drag is one undo step.
3. Its **Strength** scales the offsets (animatable); **Moved Points** says
   how many points it moves; **Reset Offsets** puts every point back.
   Switched off, it shows the shape without the edits.

Offsets belong to point numbers: modelling the object later (adding or
removing points) leaves them on the numbers they had.

### 14.7 Current State to Object

A deformed object stays editable: its own points never change. When you want
the deformed shape itself — to model it further, or to keep it while you change
the deformer — select the object and choose **Mesh ▸ Conversion ▸ Current State
to Object**.

![A cube twisted by a Twist and, below it in the Object Manager, its Current State copy: a polygon object of the twisted shape, selected](images/manual/current-state.png)

A copy of the object appears right below it in the Object Manager, selected,
with the same name: a polygon object of exactly what the viewport shows at the
current frame. The original, its deformers and their settings are left as they
were. **Ctrl+Z** removes the copy.

- **Children** are copied too, as a hierarchy: each in its shown shape.
- **Deformers** are not copied — their effect is in the shapes.
- A **generator** (Subdivision Surface, Extrude, Lathe, Sweep, Loft) becomes one
  polygon object of its result; the cage or splines it is made from are not
  copied. A switched-off generator becomes a Null holding its children's copies.
- **Primitives** become polygon objects; spline primitives and Texts editable
  splines; Nulls, cameras and lights are copied as they are.
- **Animation** is frozen: the copies stand where the objects are at the
  current frame and have no keys.
- Objects hidden in the viewport are left out.

Unlike **Make Editable** (C), which converts the object itself, this always
adds a copy.

## 15. The Cloner

The **Cloner** repeats objects: put objects under it and it shows copies of
them — **clones** — in a row, on a circle, in a grid, along a spline, over a
surface or in a honeycomb. Change one value and
every clone follows; edit a child and all its clones change with it.

![A ring of twelve clones alternating a cube and a sphere, and a 4 × 4 × 4 grid of spheres and cubes picked at random, each from a Cloner with two children](images/manual/mograph-cloner.png)

1. Select an object and hold **Alt** while you choose **Create ▸ Generator ▸
   Cloner** (or Alt + click the Cloner button at the end of the generator
   buttons): the object goes under a new Cloner. Without Alt you get an empty
   Cloner; drag objects onto it in the Object Manager.
2. The objects under the Cloner are no longer drawn themselves — the clones
   are. Select a child in the Object Manager to edit it: its clones follow.

### 15.1 Modes

Choose the layout in the Object tab's **Mode**:

- **Linear**: a row starting at the Cloner. **Count** clones; **P**, **S**
  and **R** are the position, scale and rotation change from one clone to the
  next (**Spacing: Per Step**) or from the first to the last (**End Point**).
  **Offset** starts the row further along. A scale below 100 % per step makes
  each clone smaller than the one before; a rotation curls the row.
- **Radial**: a circle around the Cloner. **Count**, **Radius**, the **Plane**
  it lies in (XZ: on the floor), **Align** (each clone turned to face the same
  way relative to the centre), **Start / End Angle** for a part of the circle
  and **Offset** to turn them all along it.
- **Grid Array**: a box-shaped grid centred on the Cloner. **Count** along X,
  Y and Z, and **Size**: the distance between neighbours (Per Step) or the
  whole grid's size (End Point).
- **Object**: on another object's surface. Choose the object in **Object** (a
  list of the document's objects), then the **Distribution**: a clone on every
  point (**Vertex**) or on every polygon's centre (**Polygon Center**). With
  **Align Clone** on, each clone stands up along the surface — a cone's tip
  points outwards like a spike. The clones follow the object as it moves or
  changes, even while it is hidden. The third distribution, **Surface**,
  scatters **Count** clones over the surface by area — a large polygon gets
  more of them than a small one — each standing on the surface; another
  **Seed** gives another scattering, the same seed always the same one.
- **Along Spline**: along a spline. Choose it in **Spline** (a spline
  object, a Text, or a generator that makes a curve such as a Spline
  Boolean), then the **Distribution**: **Count** clones at equal steps of the
  spline's own parameter (closer where its points are closer), **Even**:
  Count clones at equal distances along it, or **Step**: one every **Step**
  centimetres. **Start** and **End** keep them to a part of the spline;
  **Path Offset** slides them all along it (animatable: round a closed spline
  they wrap, past an open one's end they disappear). With **Align** on each
  clone's Z axis follows the spline and its Y axis points up.
- **Honeycomb**: offset rows on the Cloner's floor plane, centred on it.
  **Columns** × **Rows** cells over **Width** × **Height**; every other row
  (or column, **Offset Direction**) is shifted by **Offset** of a cell (50 %:
  a honeycomb, 0 %: a plain grid). **Form ▸ Circle** keeps only the cells
  inside the ellipse of Width × Height.

![Cubes evenly along a helix, a honeycomb of spheres in a circle whose ringed Clone Selection a Plain effector lifts and colours, and cones scattered over a plane by area](images/manual/mograph-cloner-2.png)

![Cones on every polygon of a sphere from a Cloner in Object mode, and a ring of ten small towers: a Linear Cloner of turning, shrinking cubes inside a Radial Cloner](images/manual/mograph-cloner-object.png)

### 15.2 Which child, and where

- **Clones**: with several children, **Iterate** uses them in turn (cube,
  sphere, cube, …); **Random** picks one for each clone — change the **Seed**
  for another mix.
- **Reset Coordinates** (on): every clone sits exactly where the layout puts
  it. Switch it off to keep the child's own position, rotation and scale on top
  — move a child up and all its clones rise.
- **Groups**: a child with children of its own is cloned whole — put a cube
  and a sphere under a Null, the Null under the Cloner, and every clone is the
  pair.
- **Cloners inside Cloners**: put a Cloner under another one and the outer
  Cloner repeats all of the inner one's clones — a row of four cubes inside a
  ring of ten makes ten towers.

### 15.3 Working with clones

- **Clicking a clone** selects the Cloner. Its selection box surrounds all the
  clones, and **H** / **O** frame them.
- **Q** or the check mark switches the Cloner off: its children then show as
  they are.
- Radius, Start / End Angle, Size, Path Offset and a Honeycomb's Width and
  Height have key buttons: animate them like other parameters.
- **Make Editable** (C) turns the Cloner into a Null holding one polygon object
  per clone (`Cube.0`, `Cube.1`, …); **Current State to Object**
  ([§14.7](#147-current-state-to-object)) adds the same as a copy.
- Clones are rendered, and glTF and OBJ export write the Cloner as a group of
  its clones.
- A Cloner makes at most 10 000 clones.

### 15.4 Effectors

**Effectors** change a Cloner's clones: lift them, scale them, turn them,
colour them — everywhere, or only near the effector.

![A grid of cubes: a Random effector scatters and turns them, a Plain effector with a Sphere falloff lifts, enlarges and reddens those near it](images/manual/mograph-effectors.png)

1. Select the Cloner and choose **Create ▸ Effector ▸ Plain** (or **Random**,
   or the orange effector button after the Cloner's, which lists them all):
   the effector is created and
   added to the Cloner's **Effectors** list. (Created with no Cloner
   selected, add it later from the Cloner's Object tab: **Effectors ▸ Add…**;
   **✕** removes one.)
2. Set what it does in its Object tab:
   - **Strength**: how much of it applies (animatable).
   - **Position**, **Scale** and **Rotation**, each switched on with its
     check box: the move (along each clone's own axes), size change (+50 %
     makes it half as large again; **Uniform Scale** uses one value) and turn.
   - **Color**: blends the clones towards the **Effector Color** (Random:
     towards a random colour each).
   - **Seed** (Random only): another set of random values.
   - **Weight**: added to each clone's weight (0 – 100 %), as strongly as
     the effector works there. Effectors coming later can read it.
   - **Visibility**: **Hide** hides the clones it works on at more than
     half strength (with a Sphere field, a hole opens in the clones where the
     field is); **Show** shows them again; **Unchanged** leaves them.
     Hidden clones are not drawn, picked, rendered, simulated or kept by Make
     Editable.
3. Where it works is its **Fields** tab (below): with no fields it works
   everywhere, fully. Move the effector to move its own fields — the clones
   near them react.

The **Plain** effector applies its values as they are; the **Random** effector
applies a different random part of them (between minus and plus the value) to
each clone — always the same for the same seed. Effectors apply in the list's
order. The viewport shows each effector as a small cross with the outlines of
its own fields; **Filter ▸ Effector** hides them. Switch an effector off (its
check mark) to stop it.

Documents from Grid4D 1.3 open as before: an effector's old falloff becomes
one field of the same shape in its Fields tab, and an animated falloff size
keeps its keys (on that field's **Size**).

### 15.5 Fields

A **field** says *where and how much*: it gives every point in space a value
from 0 (nothing) to 1 (fully). An effector works on each clone as strongly
as its fields say there.

**Field objects.** **Create ▸ Field** makes one: the shapes **Linear**
(nothing behind it, fully in front, along its Z axis), **Sphere**, **Box**,
**Cylinder**, **Cone**, **Torus** and **Radial** (a sweep of an angle around
its Y axis), and the sources **Random** (a value per clone, the same for the
same seed), **Noise** (a smooth noise through space), **Formula** (a
value you type) and **Picture** (a texture's brightness). A field object is placed, parented, animated and deleted
like any object, drawn as a pale yellow outline (**Filter ▸ Field** hides
them), and one field object can serve many effectors. With effectors
selected, a new field is added to their Fields at once.

A field object's **Object** tab:

- a shape's **Size** (animatable), **Fade** (how much of the way in from
  the edge the value falls; 0 %: a hard edge) and **Interpolation** (how it
  falls: Linear, Smooth, Ease In, Ease Out); a Torus's **Pipe Radius**; a
  Radial's **Start** and **End Angle**;
- Random's **Seed**; Noise's **Noise** (Value or Gradient), **Space**
  (*Field*: the noise moves with the object; *World*: it stays, the clones
  move through it), **Scale** (one cell), **Relative X / Y / Z**, **Octaves**
  (detail), **Speed** (cells per second: the noise moves by itself) and
  **Seed**;
- a Formula's **Formula** and **Frequency** (see below);
- a Picture's **Texture** (one of the Texture Manager's), **Projection**
  (*Flat* onto its XY plane, *Cylindrical* round its Y axis, *Spherical*
  from its centre), **Width** and **Height** (the picture's size, cm),
  **Tiling U / V** and **Offset U / V**; bright is 1, black 0;
- **Remap**: **Strength** (animatable), **Invert**, **Inner** and **Outer
  Offset** (values reach 1 or 0 sooner), **Min** and **Max** (the range the
  value is stretched onto, kept within it by **Clamp Min / Max**) and
  **Contour** (*Steps* rounds the value down to a number of **Steps**).

**An effector's Fields tab** lists its fields from the top (applied last)
to the bottom (applied first):

1. **Add Field** adds a field of the effector's own (a shape or a source
   placed at the effector, moving with it) or, under *Field objects*, one
   of the scene's field objects. **Add Modifier** adds a layer that changes
   the value of the layers below it: **Solid** (a fixed value), **Clamp**,
   **Remap**, **Quantize** (steps) or **Invert**.
2. Each row has its switch, its name, its **blending** and its **opacity**.
   Blending says how the layer's value combines with what lies below:
   *Normal* (covers it, at full opacity), *Add*, *Subtract*, *Multiply* (a
   mask: 0 removes what lay below), *Max*, *Min*, *Screen* (adds without
   passing 1) and *Overlay*. The first layer is added as Normal, later ones
   as Add.
3. **+** and **−** move a layer up or down, **×** removes it. Click a row's
   name to show its settings below the list (a field object's are on the
   object itself).
4. **Show Values** colours the effector's clones in the view by the
   fields' value — blue at 0, yellow at 1 — while you shape the fields.
   Click it again to see the clones' own colours.

The value of all the layers is kept between 0 and 1. Every change is one
undo step.

**Formulas.** A Formula field's value is an expression of:

- `x`, `y`, `z` — the clone's place in the field's space (cm); `u`, `v` —
  its place in the Cloner's layout, 0 to 1 (along a row or spline; across a
  grid's or honeycomb's X and Z; round a circle; the surface's UVs in Object
  mode); `index` and `count` — the clone's number and how many there are; `t` — the time in
  seconds; `frame`; `value` — the value of the layers below; `f` — the
  Frequency; `pi`;
- numbers, `+ - * / %`, `^` (power), comparisons `< <= > >= == !=` and `&&`,
  `||`, `!` (giving 1 or 0), and `condition ? a : b`;
- `sin cos tan asin acos atan atan2 sqrt abs floor ceil round fract sign
  exp log min max clamp mix step smoothstep length noise` (angles in
  radians; `noise(x, y, z)` is a smooth noise).

For example `0.5 + 0.5 * sin(x / 50 + t * 2)` makes waves that travel, and
`index < count / 2 ? 1 : 0` picks the first half of the clones. A mistake is
shown under the formula with its column ("Column 5: unknown name `tme`"),
and the field gives 0 until it is fixed; a division by zero gives 0 for that
clone. Fields that change by themselves (a Noise with a Speed, a formula of
`t` or `frame`) are evaluated every frame, also in renders.

### 15.6 Clone Selection

A **Clone Selection** tag keeps a set of a Cloner's clones, picked by hand,
so an effector can work on just those.

1. Select the Cloner and choose **Tags ▸ Clone Selection**. The new tag is
   selected (a second one is named `Clone Selection.1`, …).
2. While the tag is selected, in Model mode, **click** a clone to select it,
   or drag a **Rectangle Selection** frame around several: **Shift** adds,
   **Ctrl** removes, a click in empty space clears. Each click or frame is
   one undo step. The selected clones are marked with a ring.
3. In an effector's **Fields** tab choose **Add Clone Selection**: a layer
   that is 1 on the clones of the selection with that name (type the tag's
   name) and 0 elsewhere. Alone in the list it limits the effector to those
   clones; like any layer it blends with fields (Multiply it with a Sphere
   field to limit that field to the selection).

The tag's Object tab shows how many clones it holds; **Clear** empties it.
A selection keeps its numbers when the Cloner's count shrinks, so the
clones come back selected when it grows again.

### 15.7 More effectors

![Text Clones lifted letter by letter by a Step effector, a cube shattered into cells whose pieces near a Sphere field fly up and shrink, and a Matrix grid filled with small cubes joined by Trails](images/manual/mograph-motion-2.png)

**Create ▸ Effector** has nine more effectors besides Plain and Random. Each
has the same **Strength**, **Fields** tab (and Clone Selection layers),
**Color**, **Weight** and **Visibility** as the Plain effector
([§15.4](#154-effectors)); what sets them apart:

| Effector | What it does | Its own settings |
|----------|--------------|------------------|
| **Picture** | A picture says how much each clone changes: its **Channel** (brightness, red, green, blue or alpha) where the clone lies on it. With **Picture Color** on (and Color on), the clones take the picture's colours | **Texture** (from the Texture Manager); **Mapping**: **UV** (each clone's place in the Cloner's layout — a grid's columns and rows across the picture) or **Flat** (straight down the effector's Z, **Width** × **Height**) |
| **Formula** | A formula of the clone says how much it changes — the field language of [§15.5](#155-fields) (`x y z` in the effector's space, `u v`, `index`, `count`, `t`, …) | **Formula**, **Frequency** |
| **Step** | Nothing on the first clone, the whole change on the last, growing in between | **Curve** (Linear, Smooth, Ease In, Ease Out), **Reverse** |
| **Time** | The change applies again every second: Rotation H 90° keeps the clones turning a quarter turn a second, without keys | — |
| **Look At** | Turns each clone so its Z points at the **Target** object (none: at the effector itself), its Y kept up | **Up** (Y or Z), **Reverse** (point the −Z) |
| **Spacing** | Clones closer than twice the **Radius**: **Push** moves them apart (**Iterations** passes), **Scale** shrinks them until they would touch, **Hide** hides the later of each pair | **Mode**, **Radius**, **Iterations** |
| **Volume** | Changes only the clones inside the **Object**'s surface (**Outside**: only those outside). The object should be closed | **Object**, **Outside** |
| **Along Spline** | Moves the clones onto the **Spline**: **By Index** spreads them from **Start** to **End**; **By Value** puts each where its Fields' value says (0: Start, 1: End). **Align** turns them along it | **Spline**, **Mode**, **Start**, **End**, **Align** |
| **Copy From** | Gives each clone the placement of another Cloner's clone (**Offset** further along, wrapping); **Placement and Color** takes its colour too. The **Source** Cloner must come before this one in the Object Manager | **Source**, **Mode**, **Offset** |

Strength blends: at 50 % a Look At turns the clones halfway, an Along Spline
moves them halfway to the spline. Effectors that move clones by their own
rule (Look At, Spacing, Along Spline, Copy From) have no Position, Scale or
Rotation rows.

### 15.8 Matrix and Text Clones

A **Matrix** (**Create ▸ Generator ▸ Matrix**) lays out places the way a
Cloner does — the same **Mode** and settings, the same **Effectors** list —
but shows no shapes: only small axes at each place (**Show**: Axes, Points
or None; **Size**: the axes' length). Use it as a skeleton for other
objects:

- a **Cloner** in **Object** mode whose **Object** is the Matrix puts one
  clone on each of its places (effectors on the Matrix move them all;
  places the Matrix's effectors hide get no clone);
- a **Copy From** effector whose **Source** is the Matrix gives clones its
  places.

The Matrix must come before the objects that use it in the Object Manager
(or deeper in it). It is not rendered. **Make Editable** turns it into a
Null with one Null per place (`Matrix.0`, `Matrix.1`, …).

**Text Clones** (**Create ▸ Generator ▸ Text Clones**) is extruded text —
the **Text**, **Height**, **Align**, spacing and extrusion settings of a Text
under an Extrude — whose pieces are clones: **Clones** picks **Letters**,
**Words**, **Lines** or **All**. Add effectors to its **Effectors** list
(or create an effector with it selected): each piece moves, turns and
scales about the bottom centre of its outline, so a Step effector with a
lift raises the letters one after another and a Plain effector with a
Linear field sweeping across makes them jump in turn. Spaces make no
piece. **Make Editable** gives a Null with one polygon object per piece
(`Text Clones.0`, …).

### 15.9 Fracture

A **Fracture** turns the objects under it into **pieces** that are clones,
so effectors can push the pieces of a wall apart and Dynamics can let them
fall.

1. Select an object and hold **Alt** while you choose **Create ▸ Generator ▸
   Fracture**: the object goes under a new Fracture. Its children are no
   longer drawn themselves — their pieces are.
2. Choose the **Mode**:
   - **Children**: each child (with what is below it) is one piece;
   - **Connected Parts** (the default): each part of the children's meshes
     that no edge joins to the rest is a piece — a model of separate stones
     becomes one piece per stone;
   - **Cells**: the children are cut into Voronoi cells — a shatter. Every
     piece of a closed object is closed. **Points** says where the cells'
     centres are: **Random** (**Count** centres in the children's box, another
     **Seed** for another shatter) or **Object's Points** (the points of the
     **Source** object, where they are). **Gap** shrinks each cell towards
     its centre for visible cracks. The faces the cuts make get the **Inner
     Material** (its colour and surface in the view and in renders).
3. Add effectors to its **Effectors** list (or create one with the Fracture
   selected): each piece moves, turns and scales about its centre. A Sphere
   field on a Plain effector pushes the pieces near it out of the wall.
4. Add a **Rigid Body** tag to the Fracture to make every piece a body that
   falls and collides.

Cutting many cells takes a moment; the pieces are cut again only when the
children, the centres or the settings change — moving the Fracture or its
effectors does not cut anything. **Make Editable** gives a Null with one
polygon object per piece (`Fracture.0`, …), the inner faces selected when
**Select Inner Faces** is on.

### 15.10 Delay, Decay and Trails

Some results depend on what happened in **earlier frames**. Grid4D works
them out frame by frame from the start frame and keeps them, so playing,
scrubbing and rendering show the same thing. When you change the scene they
are worked out again; for a moment the view may show the clones at their
targets while it catches up.

- **Delay effector** (**Create ▸ Effector ▸ Delay**): put it **last** in a
  Cloner's Effectors list. The clones follow where the effectors before it
  (and the Cloner's own animation) put them, late. **Mode**: **Blend**
  (each frame they cover **Strength** of the way), **Average** (they follow
  the mean of the last **Frames** frames) or **Spring** (they overshoot and
  settle: **Strength** is the spring's stiffness, **Damping** how quickly
  the swing dies). Its **Position**, **Scale** and **Rotation** switches say
  which parts are delayed; its own Strength and Fields say how much (the
  rest of the way the clone keeps its target).
- **Delay** and **Decay** layers (**Add Modifier** in an effector's Fields
  tab): **Delay** makes the value below arrive late (Blend or Spring, like
  the effector); **Decay** makes it jump up at once and fade by **Rate** each
  second — a Sphere field moving through clones leaves a wake behind it.
  They work in effectors' field lists.
- **Trails** (**Create ▸ Generator ▸ Trails**): curves along the paths things
  travelled. Add objects to its **Objects** list (an object traces its
  origin; a Cloner, Matrix, Fracture or Text Clones traces each clone).
  **Mode ▸ Paths** draws where each has been since the start frame, or only
  over the **Frames** before (**Last Frames Only**), a point every **Step**
  frames; **Mode ▸ Connect** draws one curve through them now, in order
  (**Close** joins its ends). **Smooth** rounds the curve. **Make Editable**
  turns Trails into an editable spline (to sweep a profile along it, say).

## 16. Simulation

Objects can fall, collide, bounce and come to rest. Give an object a **Rigid
Body** tag and it moves under gravity; give one a **Collider Body** tag and
rigid bodies hit it. Nothing else is needed: play the animation.

### 16.1 Rigid Body and Collider Body

A **Rigid Body** falls under
gravity, collides, bounces and comes to rest; a **Collider Body** is something
rigid bodies hit — a floor, a bowl, a moving paddle — and is never pushed
itself. Both are the same tag (*Dynamics*; one per object): choose **Rigid
Body Tag** or **Collider Body Tag** in the Tags menu, or switch **Dynamic**
between *Dynamic* and *Collider* later.

![A sphere with a Rigid Body tag above a floor with a Collider Body tag; the Rigid Body tag's settings](images/manual/tags_dynamics.png)

- **Enabled**: off, the object takes no part.
- **Inherit Tag**: *Compound* makes the object and its visible children one
  body.
- **Shape**: what collides — *Automatic* (a convex hull for a rigid body, the
  exact mesh for a collider), *Box*, *Sphere*, *Convex Hull* or *Static Mesh*
  (colliders only). Shapes come from the object as it is shown, deformers and
  generators included.
- **Bounce** and **Friction**: how much speed survives a hit, and how much
  sliding is resisted.
- **Mass** (rigid bodies): *Global Density* (a 100 cm cube weighs 1 kg),
  *Custom Density* or *Custom Mass*; **Rotational Mass** makes it harder or
  easier to set spinning; **Linear / Angular Damping** slow it down as air
  would.
- **Velocity** and **Spin**: how it is moving at the start frame.

### 16.2 Simulation settings

The document's **Simulation** settings are in the Project settings (click an
empty spot in the Object Manager): **Enabled**, **Gravity** (cm/s², 981 down
by default), **Steps per Frame** (more for fast or small objects), **Solver
Iterations** (steadier stacks), **Time Scale** (below 1: slow motion) and
**Cache Memory** (how much memory the simulated frames may take, 256 MB by
default; when it is reached the status bar says so and no more frames are
simulated — raise it to go on).

### 16.3 Playing, baking and saving

Set the scene up at the start frame (Minimum Time) — that is where every body
starts. Then play, or drag the time slider
forward: the bodies fall, collide and settle, simulated as you go. Simulated
frames are kept (a green bar under the timeline's ruler shows them), so going
back or playing again shows them at once.

![Five cubes and a ball dropped onto a floor, at frame 61: they have fallen, bounced and settled; the green bar under the ruler shows the simulated frames](images/manual/simulation-playback.png)

- Changing anything that affects the motion — a body's place, size, shape,
  tag or animation, or the Simulation settings — starts the simulation over.
  Selecting, renaming, or editing objects that are not bodies keeps it.
- **Simulate ▸ Bake Simulation** simulates the whole range now; the status bar
  shows how far it is, **Esc** stops it. **Simulate ▸ Clear Simulation Cache**
  forgets the simulated frames.
- The **Render View**, **Render to Picture Viewer** (every frame of an
  animation), **Current State to Object** and **File ▸ Export** all show the
  bodies where the simulation has them at their frame.
- Editing a body while the time slider is past the start frame changes its
  start: the viewport shows the simulation again from there.
- **Saving:** the simulated frames are saved with the document (**File ▸
  Save**), so a baked simulation plays at once when the file is opened again.
  If the file was changed elsewhere so that the bodies no longer start where
  they did, the saved frames are left out and the simulation runs again.

### 16.4 Clones as bodies

Put the Rigid Body tag on a **Cloner** (not on its children), and every clone becomes a body of its own — a grid of cubes
collapses, a ring of spheres rolls apart. Each clone keeps its shape (a cloned
group moves as one piece), clones collide with each other and with every other
body, and they start where the Cloner and its effectors place them at the
start frame. A Collider Body tag on a Cloner makes every clone an obstacle.
Changing the Cloner, its children or its effectors starts the simulation over.

![75 clones of a cube and a sphere from a tagged Grid Array Cloner, at frame 82: they fell onto a tilted ramp, slid off and scattered on the floor](images/manual/simulation-clones.png)

## 17. Snapping

With snapping on, a moved object or selection jumps onto nearby geometry or onto
the floor grid, so you can place things exactly: an object's axis level with a
corner, a point onto another point, a selection onto a grid crossing.

**Switching it on:** press **Shift+S**, or click the magnet button at the bottom of
the mode palette (it stays highlighted while snapping is on).

**Using it:**

1. Drag a **Move** handle (an arrow of the gizmo), or with **Tweak Mode** drag a
   point, edge or polygon directly ([§11.4](#114-transforming-components)).
2. Move the **cursor** over what you want to snap to: a corner, an edge, the middle
   of an edge, the centre of a polygon, an object's axis or a grid crossing. The
   target is highlighted with its name next to it.
3. Release the mouse button. The move is one undo step, as always.

![Dragging the cube's X arrow with the cursor over the middle of an edge: the cube lines up with it along X](images/manual/snap_drag.png)

How the element is placed:

- **Along a gizmo arrow** the move stays on that axis. The object (or the centre of
  the selection) lines up with the target along the axis.
- **With Tweak** the move is free: the grabbed element lands right on the target.
- Nothing that moves with the drag is a target: the moved object and its children,
  or the moved points and the edges and polygons that use them. So you can put a
  point onto another point of the same object.
- Scale and Rotate do not snap.

**Settings:** right-click the magnet button, open **Tools ▸ Snap**, or select the
Move tool and look at the **Snap** group in the Attribute Manager's Tool mode
(Attribute Manager ▸ Mode ▸ Tool). All three show the same settings.

![Tools ▸ Snap](images/manual/menu_snap.png) ![The Move tool's Snap options in the Attribute Manager](images/manual/snap_options.png)

| Setting | Meaning |
|---------|---------|
| Auto / 2D / 3D Snapping | **3D** moves the element onto the target in space. **2D** only lines it up on screen and keeps its depth. **Auto** is 3D in the perspective view, the only view so far. |
| Vertex, Edge, Edge Mid Point, Polygon Center, Polygon | Points, the nearest point along an edge, the middle of an edge, a polygon's centre, the surface under the cursor. All but Polygon are on at first. |
| Axis | Objects' origins (on at first). |
| Grid Point, Grid Line | Crossings or lines of the floor grid, at the spacing shown in the corner of the view. Grid Point is on at first. |
| Snap Radius | How close the cursor must be to a target, in screen points (10 at first). |

Within the radius, points win over edges and grid lines, which win over surfaces,
so a corner can be caught right next to its edges.

## 18. Tags

Tags add a property or a behaviour to an object without changing what kind of
object it is. They show as small icons to the right of the object's name in the
Object Manager.

![Tags in the Object Manager, and the selected Phong tag in the Attribute Manager](images/manual/tags_phong.png)

**Adding a tag:** select the objects, then choose a tag in the Object Manager's
**Tags** menu (or right-click an object ▸ *Add Tag*). Every selected object gets
the tag, in one undo step. An object has at most one tag of each kind, except
Material tags (it can carry several, one over the other: [§19.2](#192-placing-a-material-projections-and-layers))
Vertex Map tags (several, by name: §18.7) and Constraint tags (up to eight: §18.8).

![The Object Manager's Tags menu](images/manual/menu_tags.png)

**Editing:** click a tag icon. The Attribute Manager shows the tag's settings
instead of the object's (click the object's name to get back to the object). Every
change can be undone and is saved with the document.

**Removing:** click the tag icon, then press **Delete** (or right-click the icon ▸
*Delete Tag*). With a tag selected, Delete removes only the tag, not its object.

### 18.1 Phong

Controls how smooth the object looks.

- **Angle Limit** on: edges between polygons that meet at more than the **Phong
  Angle** stay hard, flatter ones are shaded smooth. 0° gives faceted, flat shading.
- **Angle Limit** off: everything connected is shaded smooth.
- **Weighted Normals**: where a large flat polygon meets narrow ones (a
  bevelled box), the large one stays perfectly flat and only the narrow ones
  bend the shading — clean shading on low-poly hard-surface models.
- **Hard edges** split the shading even below the Phong Angle. Select edges
  and use **Mesh ▸ Normals ▸ Make Hard** (**Make Soft** undoes it); **Hard
  from Angle** marks every edge sharper than the Phong Angle, **Clear Hard
  Edges** removes them all. Hard edges show in their own colour in Edges
  mode. A Boolean's **Hard Cut Edges** marks the edges along its cut.
- The setting (and the hard edges) also decide the normals written by glTF
  and OBJ export.
- Objects without a Phong tag are smoothed up to 80°. (Cinema 4D instead shades
  objects without a Phong tag flat.)

![A sphere with a Phong tag at 0°: flat shading](images/manual/tags_flat.png)

### 18.2 Protection

Guards an object against accidental changes. Tick **Position**, **Scale** and/or
**Rotation**. A protected channel cannot be changed with the gizmo (the Move, Scale
or Rotate gizmo does not appear for the object) or in the Coordinates fields of the
Attribute Manager, which turn grey. The object's points, edges and polygons can still
be edited in the component modes.

### 18.3 Target

Turns the object to face another object.

- **Target Object:** the object to face. Its children turn along with it.
- **Axis:** the side of the object that faces the target. It starts as −Z, the way
  cameras look and lights shine, and as +Z on a joint, the way its bone points:
  a Target tag on an eye or a head joint makes it look at something.
- **Up Vector:** optionally, an object the object's top turns towards (otherwise
  it keeps world up).
- **Pitch** off: the object only turns around the vertical axis and stays level.
- **Strength:** how far it turns, from its own rotation (0 %) to facing the target
  (100 %). Its key button lets a head start to look somewhere, and stop again.
- The object's own rotation values are not changed; the tag overrides them while
  it has a target. The Rotate gizmo is not offered then.
- The target can be hidden, so a Null that nobody should see will do. A target that
  is the object itself or inside it cannot work, and the tag's page says so.

![The Target tag's settings](images/manual/tags_target.png)

### 18.4 Along Path

Moves an object along a spline: a camera on rails, a car on a road, a light
circling a product.

1. Draw the path: a Circle, a Pen spline or any other spline
   ([§13](#13-splines)).
2. Select the object and choose **Tags ▸ Along Path**.
3. Link the path in the tag's **Spline** field. The object jumps to its start.
4. Go to the first frame and click the key button beside **Position**; go to
   the last frame, set Position to 100 % and click it again. Press play.

![A camera on a path, and the Along Path tag's settings](images/manual/along-path.png)

- **Position:** how far along the path, in percent of its length, so evenly
  set keys give an even speed. On a closed spline it goes round: from 0 % to
  300 % is three laps. On an open one the object stops at the end.
- **Offset:** added to Position. Give several objects the same Position keys
  and different Offsets, and they follow each other.
- **Tangential:** turns the object along the path. **Axis** is the side that
  points forward (−Z for a camera or a light, which look along it) and **Up**
  the direction its top leans towards. Turn it off to rotate the object
  yourself.
- To ride the path but **look at something**, add a Target tag as well.
- The keys show as *Path Position* in the F-Curve editor and the Dope Sheet;
  shape them there to ease in and out.

You can edit or move the spline at any time and the object stays on it. The
object's own position is not changed: remove the tag and it goes back.
While it is on a path the Move gizmo is not offered (nor Rotate, with
Tangential), and navigating in a view that looks through a camera on a path
does not move the camera.

The coordinates in the managers are the object's own, not its place on the
path.

### 18.5 Material

Links a material to the object and says how it lies on the surface; see
[§19](#19-materials-and-textures) and [§19.2](#192-placing-a-material-projections-and-layers).

### 18.6 Rigid Body and Collider Body

Make an object part of the simulation; see [§16](#16-simulation).

### 18.7 Vertex Map

A **Vertex Map** keeps a **weight** from 0 to 1 for every point of a polygon
object, so a deformer bends a figure's head and not its body, or an arm only
partly.

1. Select the polygon object (in Points mode, select the points that should
   weigh fully) and add **Tags ▸ Vertex Map**: the selected points get 1,
   the others 0. The tag is named *Vertex Map* (then *Vertex Map.1*, …); type
   another **Name** in its settings.
2. Give a deformer under the object a Vertex Map layer: its **Fields** tab ▸
   **Add Vertex Map**, then type the map's name in the layer's settings. The
   deformer now bends each point only as much as the map's weight says. A
   map's layer can be blended with fields like any other layer (Multiply by
   a Sphere field: only the weighted points near the sphere bend).
3. **Mesh ▸ Vertex Map** changes the map (the selected Vertex Map tag, else
   the object's first): **Select by Weight** selects the points weighing
   50 % or more; **Weights from Selection** sets the selected points to 1
   and the others to 0; **Invert Weights**; **Clear Weights**.

The weights follow the points when you model: extrude, bevel, delete, melt
or weld, and every point keeps its weight (new points start at 0). Switch a
map's **Mode** to **Fields** and its weights are made by its own field list
instead, every frame, at the points' places in the world — move a Sphere
field over the object and the map follows. An object without a map of the
layer's name is bent everywhere.

### 18.8 Constraint

Has an object follow others without being inside them: a cup that a hand picks up
and puts down, a lamp carried by a car, a ball held by two hands.

1. Select the object that should follow and choose **Tags ▸ Constraint**.
2. Choose what it follows in the row **Target 1**. Nothing moves: the object keeps
   its place.
3. Move or turn the target. The object goes with it.

![A cup that follows a hand, and the Constraint tag's page](images/manual/constraint.png)

| Setting | What it does |
|---------|--------------|
| Follow | *Like a Child*: place and rotation, as if it were inside the target. *Position*: only its place, always the same distance away. *Rotation*: only how it is turned |
| Strength | How much the tag counts, from the object's own place (0 %) to the target's (100 %) |
| Target 1, 2, … | What it follows |
| Weight | How much this target counts beside the others: 100 % and 100 % is half-way between them |
| Snap to Target | Puts the object right on the target, turned like it |
| Keep in Place | The distance it has now becomes the one it keeps |
| Add Target | One more row, up to eight. The **×** beside a row removes it |

**From one hand to the other**

1. Add both hands as targets. Give the second one a **Weight** of 0 %.
2. Go to the frame where the hands meet and click the key buttons beside both
   weights.
3. A few frames later set the first to 0 % and the second to 100 %, and click
   both again.

To let an object lie on the table until a hand takes it, key **Strength** in the same
way: 0 % while it lies there.

**Good to know**

- The object's own position and rotation are not changed. Remove the tag and it goes
  back. While it follows, Move and Rotate are not offered for what the tag decides, and
  the coordinates in the managers are still its own.
- The object never takes the size of a target.
- An object can have several Constraint tags. They act in the order of their icons, for
  example one for *Position* and one for *Rotation* with different targets.
- With other tags on the same object, Along Path acts first, then Constraints, then
  [IK](#248-ik-feet-that-stay-on-the-floor), then Target.
- If the tag cannot work, for example because the target is inside the object or two
  objects follow each other in a circle, its page says why.
- In the F-Curve editor and the Dope Sheet the strength shows as *Constraint Strength* and
  each weight with its target's name, such as *Weight of Left Hand*.

## 19. Materials and textures

A **material** gives objects their surface; **textures** (pictures) vary it
across the surface; **UVs** say where each point of a surface lies on a
picture. This chapter covers them in order: materials and their channels
(below), textures and the Texture Manager ([§19.1](#191-textures-and-the-texture-manager)),
placing a material with projections and layers
([§19.2](#192-placing-a-material-projections-and-layers)), the UV tools
([§19.3](#193-uv-tools)) and the UV Editor ([§19.4](#194-the-uv-editor)), and a
walk through from a model to a render ([§19.5](#195-a-walk-through-from-a-model-to-a-render)).

A **material** gives objects their surface. Materials live in the **Material
Manager**, the **Materials** tab at the bottom (beside Timeline and F-Curve;
**Shift+F2**, or Window ▸ Material Manager). An object shows a material through a
**Material tag**.

![A yellow material on the Sphere and on the Group, whose Cylinder and Box inherit it; the material in the Material Manager and the Attribute Manager](images/manual/materials.png)

**Making materials**

- **Create ▸ New Material** in the Material Manager, **Ctrl+N** with the pointer
  over it, a **double-click on its empty space**, or the main menu's
  **Create ▸ Material**. New materials are called Mat, Mat.1, …
- **Click** a material to select it: the Attribute Manager shows its settings.
  Selecting an object shows the object again.

**Previews.** Each material shows as a small ball rendered with Grid4D's own
renderer, in the Material Manager and at the top of its settings, its
textures included. The balls are made in the background, one after the
other, and made again a moment after you change a material or one of its
pictures arrives or changes — Grid4D never waits for them. Until a ball is
ready, a plain ball in the material's colour stands in.

![The Material Manager: a preview ball for each material — plain, glossy plastic, gold, rubber and a glowing one](images/manual/material-previews.png)

**Settings** (Attribute Manager)

![A material in the Attribute Manager: a picture of oak planks on its Base Color, repeated twice each way, and the Reflection group below](images/manual/material-channels.png)

A material is one set of **channels**, the same everywhere in Grid4D. Each
channel has a value and can take a **texture** (a picture, [§19.1](#191-textures-and-the-texture-manager))
that replaces the value across the surface.

| Group | Setting | Meaning |
|-------|---------|---------|
| Material | Name | shown under the preview |
| | Two-Sided | both sides of each polygon look alike |
| Base | Base Color | the surface colour (a metal's reflection colour); the viewport shows it |
| Reflection | Metallic | 0 % plastic, stone, wood … 100 % metal |
| | Roughness | 0 % mirror-like … 100 % matte |
| | Specular | how strongly a non-metal reflects (50 % is the usual) |
| Normal and Bump | Normal Texture, Strength | a normal map: fine relief without more polygons |
| | Bump Texture, Height | a height map, used when there is no normal map |
| | Displace in Renders, Mid Level, Subdivision | renders move the surface by the Bump picture instead (below) |
| Emission | Emission, Strength | light the surface gives off, and how much |
| Opacity | Opacity, Threshold | cut-out: where opacity is below the threshold the surface is not there (leaves, fences) |
| Transmission | Transmission, IOR | light passing through (glass, water); IOR bends it (1.5 for glass, 1.33 for water) |
| Subsurface | Subsurface, Use Base Color / Subsurface Color, Radius Red / Green / Blue, Radius Scale | light that goes into the surface and comes out elsewhere: skin, wax, marble, milk, leaves (below) |
| Coat | Clearcoat, Coat Roughness | a thin varnish over the base (car paint, lacquered wood) |

**Subsurface.** With **Subsurface** above 0 %, that share of the matte
light goes into the surface, wanders inside and comes out somewhere else:
edges and thin parts glow when lit from behind, shadows are softer and the
surface looks deep rather than painted. **Subsurface Color** (the Base
Color unless you untick **Use Base Color**) is the colour the light comes
back with; the **Radius** of each colour says how far it travels inside on
average, in cm (red farther, as in skin), and **Radius Scale** multiplies
all three — set it to about the size of the details that should look soft.
Metal and glass parts do not scatter inside. Use it on **closed** objects:
light reaching a hole leaves there. Renders show it; the viewport shows a
softer matte shading only. Light that travels far comes back in one colour
at a time, so few samples look speckled with colour — the denoiser or more
samples clean it.

![A wax ball (right) and a matte one of the same colour, lit from behind: the wax glows where light came through it](images/manual/render-subsurface.png)

**Displacement.** A Bump picture only bends the light: silhouettes and
shadows stay flat. Tick **Displace in Renders** (under Normal and Bump) and
renders move the surface itself by the picture: white out by the **Bump
Height** from the **Mid Level** (the picture value that stays in place,
50 % by default), darker in. Each **Subdivision** level splits every
triangle in four first (level 3: 64 per triangle), so the picture's detail
has points to move — a flat plane of two triangles wants a high level, a
detailed model a low one. Points shared by polygons move together, so the
surface stays closed; where a picture differs across a UV seam a small crack
may open there. The viewport keeps showing the picture as bump, and Current
State to Object does not bake it. Render Settings ▸ Sampling ▸
**Triangle Budget** (20 million triangles by default) keeps a render
within memory: objects that would make more are split less.

![A brick pavement displaced by its height picture, lit low from the side: the bricks stand out, cast shadows and break the far edge](images/manual/render-displacement.png)

**A channel's texture.** Under each channel, choose a texture of the
document in the list, or click **Load…** to pick a picture file (it is added
to the Texture Manager; pictures for data channels — everything but Base
Color and Emission — are read as Linear). With a texture set:

| Setting | Meaning |
|---------|---------|
| Tiling | how many times the picture repeats across the surface (U, V) |
| Offset | shifts the picture (U, V), in picture widths |
| Range | the picture's black and white become these values (number channels only) |
| Texture Strength | 0 % shows the channel's value, 100 % the texture |
| Picture Channel | which of the picture's channels a number reads: Red (the usual), Green, Blue or Alpha (number channels only; pictures from glTF keep roughness in green, metallic in blue, cut-outs in alpha) |

In the viewport ([§4.1](#41-lights)) the colour is the surface's colour,
**Roughness** the size of its highlights (sharp and bright near 0 %, wide and faint
near 100 %), **Metallic** makes highlights and reflections take the colour (a metal
has no colour of its own otherwise) and **Emission** adds glow that no light
needs. Constant Shading shows the colour and the emission only.

**Textures in the viewport.** The viewport shows the pictures on Base Color,
Metallic, Roughness, Specular, Emission, Normal and Bump, and cuts out what
Opacity says, through the object's Material tags (their projections, tiling,
offset and rotation, one over the other;
[§19.2](#192-placing-a-material-projections-and-layers)). A picture that is
still loading shows the channel's value meanwhile; a missing one shows as a
magenta and black checker.

![Textures in the viewport: planks tiled on a floor and on a cube through a Box projection, a red label with a round cut-out over the cube's planks, a checker wrapped round a sphere, a missing picture on a cylinder and a normal picture of round studs on a small box](images/manual/viewport-textures.png)

Renders show every channel, Transmission and the coat included
([§20](#20-rendering)); the viewport draws glass and coats as an opaque
surface.

**Giving an object a material**

- **Drag** the material from the Material Manager onto the object's row in the
  Object Manager, or onto the object in the viewport.
- Or select the objects and choose **Material ▸ Apply** in the Material Manager
  (or right-click the material ▸ *Apply to Selected Objects*).
- The object gets a **Material tag** (its icon shows the material's colour); if it
  has one already, its last Material tag gets the new material and keeps its
  projection. Hold **Shift** while dropping to add a new tag on top instead
  ([§19.2](#192-placing-a-material-projections-and-layers)). Dropping a material
  on a Material tag's icon changes just that tag. In the Attribute Manager the tag
  has a **Material** list to pick another one. **Double-click** the tag icon to see
  its material.
- **Children inherit**: an object without its own Material tag shows the material
  of its nearest parent that has one. A Subdivision Surface shows its own material,
  else its cage's.

**Deleting**: click a material, then press **Delete** (or Edit ▸ Delete, or
right-click ▸ *Delete*). Material tags that used it stay, without a material, and
their objects show their display colour again; undo brings everything back.

Every change is one undo step. Materials are saved with the document, travel with
glTF and OBJ files ([§9](#9-files)), and come along when you merge a document.

### 19.1 Textures and the Texture Manager

A **texture** is a picture a document uses — a photo of wood, a pattern, a
sky. The **Texture Manager** (the **Textures** tab beside the Material
Manager, or **Window ▸ Texture Manager**) lists every texture of the
document. Grid4D reads **PNG, JPEG, TIFF, WebP, HDR** and **OpenEXR**
pictures.

> A material's channels take textures (§19 above); the viewport, renders
> and preview balls show them.

![The Texture Manager: two linked pictures from the document's maps folder (one selected, its colour space Linear), an embedded sky, and a picture that is missing](images/manual/texture-manager.png)

**Adding pictures**

- **Add…** at the top of the Texture Manager chooses one or more pictures.
- Or **drop** picture files anywhere on the window. (A dropped document is
  opened and a dropped model merged first; pictures are added when neither is
  in the drop.)
- Each picture becomes a texture named after its file. A picture that is
  already in the list is selected instead of being added twice.

**The list** shows each texture's thumbnail, name, size in pixels and where it
comes from. Pictures load in the background, so a large one never makes
Grid4D wait. Click a texture to select it; its **Name** and **Colour Space**
can then be changed at the bottom of the manager:

| Colour space | Use it for |
|--------------|------------|
| sRGB | colour pictures: photos, paintings, patterns (the usual setting) |
| Linear | data: roughness, metallic, height or normal maps; HDR and OpenEXR pictures are linear when added |

**Linked or embedded.** A texture is normally **linked**: the document
remembers where the file is, and changes to the file show up in Grid4D when
you next work in it. Pictures inside the document's folder (or a folder
below it, such as `maps`) are remembered relative to it, so you can move or
send the whole folder. An **embedded** texture keeps a copy of the picture
inside the `.g4d` file instead — handy for sending a single file.

| Button (or right-click a texture) | What it does |
|--------|--------------|
| **Relink…** | chooses another picture for the selected texture |
| **Relink Folder…** | looks in a folder you choose for every missing picture, by its file name, and links the ones it finds |
| **Embed** | keeps a copy of the picture inside the document |
| **Unembed…** | writes an embedded picture to a file you choose and links it |
| **Reveal** | shows the picture's file in Explorer, Finder or your file manager |
| **Delete** | removes the texture |
| **Remove Unused** | removes every texture no material uses |

**Missing pictures.** A document whose pictures were moved or deleted still
opens. Missing textures show a magenta and black checker and the path that
was looked for, in orange, and the status bar says **Missing textures: n**.
Put the files back, or use **Relink…** / **Relink Folder…**.

Every change in the Texture Manager is one undo step; textures are saved with
the document (Grid4D 1.1's file format, [§9](#9-files)).

### 19.2 Placing a material: projections and layers

A Material tag says how its material's textures lie on the object. Click the
tag's icon in the Object Manager to see its settings in the Attribute Manager.

![Two Material tags on an editable Cube in the Object Manager; the selected one lays the Label material over the first as a Box projection, tiled twice, turned 15° and placed by hand](images/manual/material-tag.png)

| Setting | Meaning |
|---------|---------|
| Material | the material the tag applies |
| Projection | how the picture is laid on the surface (below) |
| Offset | shifts the picture (U, V), in picture widths |
| Tiling | how many times the picture repeats (U, V) |
| Rotation | turns the picture about its centre |
| Camera | Camera projection only: the camera it is seen from (or the view's camera) |
| Fit to Object | on: the projection's shape follows the object's size; off: set its **Position**, **Rotation** and **Size** yourself (in the object's own space) |

| Projection | Best for |
|------------|----------|
| **UV** | the object's own UVs: every primitive and generator makes good ones (the usual setting) |
| **Box** | crates, walls, anything boxy: each side of a box shows the whole picture |
| **Spherical** | planets, balls: the picture wraps round once, top to bottom |
| **Cylindrical** | cans, columns: the picture wraps round the Y axis; the ends get a plan |
| **Flat** | decals and labels: the picture straight on, along the shape's −Z |
| **Camera** | matching a backplate: the picture where the camera sees it |

**Several tags.** An object can carry several Material tags; each one lies
over the ones before it (to its left in the Object Manager) wherever its
material is opaque — a label over paint, dirt over a wall. Add one with
**Shift** + drop, or Tags ▸ Material. The last tag's material is the one its
children take when they have no Material tag of their own.

**Bake to UVs** (on a polygon object's tag with a Box, Spherical, Cylindrical
or Flat projection) writes the projection into the object's UVs and switches
the tag to UV — one undo step. The picture stays where it was, and later
edits to the object keep it in place.

> The viewport and renders show every Material tag of an object, each over
> the ones before it where its Opacity lets it. A Camera projection uses its
> camera object in renders; in the viewport it always uses the view's camera.

### 19.3 UV tools

A polygon object's **UVs** say where each point of its surface lies on a
picture. **Mesh ▸ UV** changes them on the active polygon object: on its
selected polygons, or on all its visible ones when none is selected. Each
command is one undo step.

| Command | What it does |
|---------|--------------|
| **Unwrap** | flattens the polygons as if cut along the **seams** and laid out flat, keeping their angles as well as it can; each piece is as large on the picture as on the surface, and the pieces are laid into the square. In Edges mode the selected edges are cut too. With no seams and no edges selected it cuts where polygons meet at more than 60° (a cube falls apart into its six sides) |
| **Relax** | evens out how much the picture stretches: the inner points of each piece move so its edges take the lengths they have on the surface. The outline of each piece stays where it is, and no polygon is ever turned over |
| **Pack Islands** | lays the pieces (islands) the polygons belong to into the square without overlapping, all at the same scale, with a small gap between them; a piece may be turned a quarter to fit better |
| **Project ▸ Box, Spherical, Cylindrical, Flat** | gives the polygons the UVs of that projection, its shape fitted to the object ([§19.2](#192-placing-a-material-projections-and-layers)) |
| **Flip U / Flip V** | mirrors the polygons' UVs left to right, or top to bottom |
| **Mark Seams** | the selected edges become seams: later Unwraps cut there |
| **Clear Seams** | the selected edges stop being seams; with no edge selected, every seam goes |

**Seams** are kept with the object and saved with the document. Modelling
keeps them where their edges survive (an Extrude, a cut, a deletion).

A good habit: select edges where a cut will hide well (along the back, an
inner corner), **Mark Seams**, then **Unwrap**. A sphere or a closed shape
with no seams at all is cut by the directions its polygons face, so it
always lies flat.

### 19.4 The UV Editor

The **UV Editor** shows the active object's UVs as a flat mesh over its
material's Base Color picture. Open it with **Window ▸ UV Editor**; in the
**Modeling** and **Sculpt** layouts it is a tab beside the viewport. In the
other layouts it sits beside the Timeline.

![The UV Editor beside the viewport: a sphere unwrapped into six pieces over a checker picture, coloured by stretch, its round top piece selected with the Move handle on it](images/manual/uv-editor.png)

- The square is the picture (0 to 1 each way), shown with the tiling and
  offset of the material's Base Color texture; the lines around it mark the
  repeats. **View ▸ Show Texture** hides the picture.
- **View ▸ Show Stretch** colours each polygon by how its picture is
  stretched: **blue** where it is squeezed, **red** where it is stretched,
  clear where it is even.
- **Seams** are drawn in red.
- **Navigate**: the mouse wheel zooms about the pointer; drag with the
  middle button (or Alt + drag) to pan; **H** shows everything, **S** the
  selection (with the pointer over the editor; also in the View menu).

**Selecting** works in the current mode (Points, Edges or Polygons; Polygons
in Model mode) and is the object's own selection: what you select here is
selected in the viewport, and the other way round. Click a component; Shift
adds, Ctrl removes; drag a frame around components; **double-click** a
polygon to select its whole **island** (the polygons joined to it in UV).
Hidden polygons are not shown.

**Moving UVs**: with the **Move**, **Scale** or **Rotate** tool, a handle
sits at the middle of the selection. Drag its centre to move freely (or to
scale evenly), its red arrow along U, its green arrow along V; with Rotate,
drag the ring. Every drag is one undo step; Esc during a drag puts the UVs
back. UVs joined to the selection move with it, so an island stretches
rather than tears; a selected point moves at every place it has on the
picture.

The **UV** menu holds the UV tools of [§19.3](#193-uv-tools); **Options**
sets them: Seam Angle (Unwrap without seams), Margin and Texture Size (the
gap Pack Islands leaves, in pixels of a picture that size), Rotate Islands,
Relax Iterations and Pin Borders.

Primitives show their UVs read only: make the object editable (**C**) to
change them.

### 19.5 A walk through: from a model to a render

A short tour of everything above, in the order a project usually goes.

1. **Bring a model in.** File ▸ Merge… (or drop the file on the window) a
   glTF or OBJ model with pictures: its materials arrive in the Material
   Manager, its pictures in the Texture Manager, and its objects carry
   Material tags. Pictures inside the file are embedded; pictures next to it
   are linked ([§9](#9-files)).
2. **A photo on a box.** Create a Cube, make a material, and click
   **Load…** beside **Base Color Texture** to pick a photo. Drag the material
   onto the cube; in the Material tag choose **Box**: each side shows the
   whole photo.
3. **Unwrap a figure.** Make a Capsule editable (**C**), go to Edges mode
   and select a line of edges from pole to pole along its back, then
   **Mesh ▸ UV ▸ Mark Seams**. Back in Polygons mode, **Mesh ▸ UV ▸ Unwrap**
   lays it out flat in one piece; open the **UV Editor** to see it, turn on
   **View ▸ Show Stretch**, and move or scale islands with the Move and Scale
   tools. **Pack Islands** tidies them into the square.
4. **Glass and metal.** Give a sphere a material with **Transmission** 100 %
   and a low Roughness: it renders as glass, bending what is behind it. Give
   a plane a material with **Metallic** 100 % and a fine stripe picture on
   **Normal Texture** (tiled many times one way): brushed metal.
5. **Render.** Ctrl+R shows the Render View; Shift+R renders to the Picture
   Viewer ([§20](#20-rendering)). The pictures, cut-outs, normal maps, glass
   and clear coats all show.
6. **Save and share.** Save as `.g4d` (version 4: older Grid4D 1.0 cannot
   open it, but Grid4D 1.1 opens every 1.0 file unchanged), or File ▸
   Export… as glTF — materials and pictures go with it.

## 20. Rendering

A **render** is the finished picture of the scene: materials and lights as
they look for real — soft shadows, light bouncing between surfaces, reflections —
where the viewport only approximates them. **Render Settings** say how the
document is rendered; the **Picture Viewer** renders it and shows the result;
the **Render View** renders the view you work in, in place.

**What goes into a render**, and where it is set:

| To get | Use | See |
|--------|-----|-----|
| Soft light from a shape (a softbox, a window, a lamp) | an **Area** light | [§4.1](#41-lights) |
| Daylight, or light from a panorama picture | the **Sky** or **Environment** object | [§4.2](#42-sky-and-environment) |
| A light that lights only some objects; light groups | the light's **Linking** and **Light Group** | [§4.1](#41-lights) |
| A blurred background or foreground; moving things smeared | the camera's **Lens** (depth of field, shutter) and **Motion Blur** | [§3.1](#31-looking-through-a-camera), [§20.1](#201-render-settings) |
| Wax, skin, marble; real relief from a height picture | the material's **Subsurface**; **Displace in Renders** | [§19](#19-materials-and-textures) |
| A clean picture sooner | **Adaptive** sampling and the **Denoise**r | [§20.1](#201-render-settings) |
| Pieces of the picture for compositing | the **Passes** page | [§20.1](#201-render-settings) |
| A look at part of the picture | the **Render Region** | [§20.4](#204-the-render-region) |
| The final look while you work | the **Render View** (interactive) | [§20.3](#203-the-render-view) |
| A movie file to play or to edit | the **MP4** and **MOV** formats | [§20.6](#206-rendering-a-movie) |
| Renders several times sooner | your **graphics card** | [§20.7](#207-rendering-with-the-graphics-card) |
| Several shots or takes rendered unattended | the **Render Queue** | [§20.5](#205-the-render-queue) |

**Materials in renders.** Renders read every channel of a material
([§19](#19-materials-and-textures)), through its Material tags and their projections:

- the **pictures** on each channel, at full size and smoothly blended between
  their pixels;
- **Normal** and **Bump** pictures, which bend the light on the surface;
- **Opacity** cut-outs: where a surface is cut out, both the view and the
  light pass through, so the shadow has the same holes;
- **Transmission**: glass bends the light by its **IOR**, reflects more at
  grazing angles and tints what is seen through it with its Base Color; its
  shadow is lighter and tinted;
- **Clearcoat**: a sharp, white reflection over the rest;
- **Camera** projections through the tag's camera object (else through the
  camera the render looks through).

A picture that is still loading, missing or unreadable when the render starts
renders as its channel's value.

![A render of the textured scene in the Render View: planks on the floor and the crate, round red labels cut out on each side of the crate, a checker on a sphere, studs from a normal picture on a small blue box and a glass ball reflecting and bending the floor](images/manual/render-textures.png)

### 20.1 Render Settings

**Render ▸ Edit Render Settings…**, **Ctrl+B** or the gear button in the
toolbar opens the **Render Settings** window. It stays open while you work;
close it with its **×**, Ctrl+B or the gear button again. Pick a page on its
left: **Output**, **Save**, **Sampling**, **Passes** or **Options**.

![The Output page: a 1920 × 1080 picture with Lock Ratio on, all frames of the document](images/manual/render-settings-output.png)

**Output**

| Setting | Meaning |
|---------|---------|
| Preset | common picture sizes (HD 720, HD 1080, 4K UHD, square, portrait, …); *Custom* when the size matches none |
| Width, Height | the picture's size in pixels (1 to 16384); 1280 × 720 for a new document |
| Lock Ratio | changing Width changes Height with it, and the other way round, keeping the proportions |
| Aspect | the proportions, e.g. 16:9 |
| Frame Range | **Current Frame** (the frame at the time slider), **All Frames** (the document's range, Project Settings ▸ Minimum to Maximum Time) or **Manual** (From to To). Typing a From or To frame switches to Manual |
| Frame Step | renders every n-th frame of the range |
| Render Region | the region drawn in the view, in pixels ([§20.4](#204-the-render-region)); **Use for Final Render**: Render to Picture Viewer renders only the region too |
| Frames | how many pictures the range gives |

**Presets**, under the pages (and **Render ▸ Render Preset**), sets the
size and the quality together:

| Preset | Picture | For |
|--------|---------|-----|
| **Quick Test** | your proportions, 640 pixels on the longer side, few samples | checking movement and light |
| **HD** | 1920 × 1080 | screens and video sites |
| **Vertical** | 1080 × 1920 | phones and stories |
| **Square** | 1080 × 1080 | posts and loops |

The frames, the file and its format, the passes and the other options stay as they are.
Undo takes a preset back in one step.

**Render to Picture Viewer** renders every frame of the range at the Frame
Step and saves each as its own numbered file ([§20.2](#202-the-picture-viewer));
the Render View always shows the current frame.

![The Save page: renders go to renders/shot.png next to the document, with transparency](images/manual/render-settings-save.png)

**Save**

| Setting | Meaning |
|---------|---------|
| Save | a finished render is saved to File |
| File | where: type a path, or click **…** to choose one. A name without a folder, or a path like `renders/shot`, is taken from the document's folder (the document must be saved first); the Format's extension is added (a typed one of another format is replaced) |
| Format | **PNG (8 bit)**: ordinary pictures. **OpenEXR (16-bit float)**: the light as the renderer computed it — linear, with highlights brighter than white kept — for compositing and grading. **MP4 Movie (AV1)** and **MOV Movie (Motion JPEG)**: the whole animation in one file that plays ([§20.6](#206-rendering-a-movie)) |
| Movie Quality | for the two movie formats, in place of Name and Alpha Channel: higher is closer to the rendered pictures, and a larger file (75 % by default) |
| Name | how an animation's frame numbers join the file name: **Name0000** (`shot0012.png`), **Name.0000** (`shot.0012.png`) or **Name_0000** (`shot_0012.png`) |
| Alpha Channel | keep the transparency of the background and of the objects' edges; off: the background is black |

The line under the settings says where the picture will go — for an animation,
how many frames and the first file's name.

![The Save page set up for an animation: OpenEXR files named shot.0000.exr, shot.0002.exr, … next to the document](images/manual/render-settings-animation.png)

**Sampling**

![The Sampling page as a new document has it: Adaptive from 16 up to 128 samples, the final picture denoised](images/manual/render-settings-sampling.png)

| Setting | Meaning |
|---------|---------|
| Samples | samples per pixel (up to 4096): more give smoother edges and less noise in soft shadows and reflections, and take longer. With **Adaptive** on, the most any pixel gets |
| Adaptive | on (for new documents): samples go where the picture is still noisy. Every pixel gets Minimum Samples; after that, pixels whose noise is below the Noise Threshold stop, and only the rest get more, up to Samples. Plain walls and the empty background finish early; soft shadows, glossy reflections and edges get the samples. Off: every pixel gets Samples |
| Minimum Samples | with Adaptive: what every pixel gets before any stops (16 by default) |
| Noise Threshold | with Adaptive: how much noise a pixel may keep (0.010 by default). Smaller is cleaner and slower; 0.02 – 0.05 for quick previews |
| Denoise | **Off**; **Final Picture** (for new documents): each finished render (every frame of an animation) is cleaned of the noise that is left, keeping edges, textures and the shapes of shadows; **Final and Render View**: the Render View too, once each pixel has 4 samples. The picture before denoising is kept as a pass, *Before Denoising* in the Picture Viewer's Pass menu, saved with the other passes |
| Denoise Strength | how much of the cleaned picture is used, 0 – 100 % (100 % by default); lower keeps some of the original grain |
| Bounces | how often light bounces between surfaces (2 by default; 0: direct light only) |
| Clamp Indirect | on (the default): light that arrives after a bounce is capped, which keeps bright specks out of the picture at the cost of slightly darker reflections of very bright things; off: exact, but noisier |
| Emissive Surfaces Light the Scene | on (the default): surfaces whose material has **Emission** light the scene like lights — a glowing panel, a neon tube, a screen; off: they still glow, but light other surfaces only when a bounce happens to meet them, which is much noisier |
| Motion Blur | off (the default); on: each frame is rendered over the camera's shutter time, so what moves — objects, deforming or simulated surfaces, clones, the camera itself — smears ([§3.1](#31-looking-through-a-camera)) |
| Segments | with Motion Blur: how many moments of the shutter time are worked out (2 – 8, default 3). Movement between them is straight, so a spinning wheel wants more; each one costs about one more scene preparation, not more samples |

With the denoiser, few samples go a long way: 16 – 64 samples denoised are
often as clean as hundreds without. It cannot invent detail the samples
did not find, though: very noisy renders come out smooth but blotchy, and
reflections in mirrors and what is seen through glass are softened. Raise
Samples (or lower the Noise Threshold) when that shows.

![The same scene at 64 samples: as rendered (left), denoised (middle) and a 4096-sample reference (right)](images/manual/render-denoise.png)

Glowing surfaces are real light sources in renders: a large panel with
Emission gives soft light and soft shadows, and the brighter or larger it is,
the more of the scene's light it gives.

![The same 16-sample render with a glowing panel out of view on the left: Emissive Surfaces Light the Scene off (left: light found only by chance, speckled) and on (right: the panel sampled as a light)](images/manual/render-emissive-lights.png)

**Passes**

Passes are pieces of the picture saved beside it for compositing: how much
of the light is direct or bounced, matte or glossy, which light group it
came from, how far each pixel is, which object it shows. Tick the ones you
want; nothing is gathered for the others.

| Pass | What it holds |
|------|---------------|
| Alpha | how much of each pixel objects cover |
| Depth | the distance from the camera along its view, in cm |
| Normal | which way the surface faces, in world space |
| Position | where the surface is, in world space (cm) |
| Albedo | the surface's own colour, without light |
| Emission | light from glowing surfaces and from lights seen in the render |
| Background | the Sky or Environment seen directly |
| Diffuse Direct, Diffuse Indirect | matte reflection of light straight from the lights, and of light that has bounced |
| Specular Direct, Specular Indirect | glossy reflection and clear coat, likewise |
| Transmission | light seen through glass |
| Object ID, Material ID | a number per object (clones take their Cloner's) or per material; 0 where there is none |
| Light Groups | one pass per light group ([§4.1](#41-lights)), and **Default** for lights in none |

The seven lighting passes, from Emission to Transmission, **add up to the
picture**, and so do the light-group passes: brighten one in a compositor
and only that part of the light changes.

Where they go depends on the Save page's Format:

- **OpenEXR**: every pass goes into the same file, after the picture's own
  R, G, B (and A): `Depth.Z`, `Normal.X`, `DiffuseDirect.R`,
  `Group.Key.R`, … The file also lists which number is which object and
  material (`3 = Cube`), for compositors that read it.
- **PNG**: with **PNG Passes** on **One File per Pass**, each pass is saved
  beside the picture as `<name>_<pass>.png` (`shot0012_Depth.png`); data
  passes become colours — depth from near white to far dark, normals as
  colours, each ID its own colour. **Picture Only** (the default) saves no
  passes.

![Passes of one render of a still life under a Sky. Top: the picture, Diffuse Direct, Specular Indirect (the chrome ball reflecting the scene) and Background (the sky alone). Bottom: Albedo, Depth (near is light), Normal and Object ID](images/manual/render-passes.png)

**Options**

| Setting | Meaning |
|---------|---------|
| Auto Light | a scene without lights (and without a Sky or Environment) is lit by an automatic light over the camera's shoulder; off, such a scene renders dark (only glowing materials show) |

Every change is one undo step, and the settings are saved with the document.

### 20.2 The Picture Viewer

**Render ▸ Render to Picture Viewer**, **Shift+R** or the toolbar button next to
the gear renders the scene and opens the **Picture Viewer**. It renders:

- the scene **at the current frame** — or, with a Frame Range of several frames
  in the Render Settings, **every frame of the range** in turn (an
  **animation**) — as it is when you start (later edits do not change a render
  that runs);
- through the **active view's camera** — the view's own camera, or the camera
  object it looks through (Cameras menu), which in an animation follows that
  camera's movement — in the picture size of the Render Settings;
- with the Render Settings' samples, bounces and Auto Light.

![The Picture Viewer rendering: the picture sharpens while the bar fills](images/manual/picture-viewer-rendering.png)

The picture appears after a moment and **sharpens** as more samples arrive; the
bar at the bottom shows how far it is. You can keep working meanwhile. **Stop**
ends the render and keeps the picture so far (marked *stopped*). Starting a new
render while one runs stops the old one. Closing the window does not stop a
render; **Window ▸ Picture Viewer** opens it again. The line at the bottom also
names what renders the picture: your graphics card or the processor
([§20.7](#207-rendering-with-the-graphics-card)).

**When a render finishes** it is saved where Render Settings ▸ Save says (its
folder is made if needed), as PNG or OpenEXR, with transparency if Alpha Channel
is on. The line at the bottom says where it went, or why it was not saved — Save
off, no file, or a file next to a document that was never saved. A stopped picture
is not saved. **Save As…** saves the shown picture anywhere, as PNG.

**Passes**: a render with passes ([§20.1](#201-render-settings)) gets a
**Pass** menu in the viewer's toolbar: pick a pass to see it in place of the
picture (data passes shown as colours, as in PNG passes), **Picture** to go
back. Save As… saves what is shown. The Render View shows the picture only.

**Animations**: each frame is saved the moment it is finished, as a numbered
file (`shot0000.png`, `shot0001.png`, … by the Name setting), so a stopped
animation keeps the frames it completed. The History has one entry for the whole
animation; it shows the frame being rendered, and the line at the bottom counts
the frames ("frame 4 (3 of 3 done)") and the files saved. With a movie format all
frames go into one file ([§20.6](#206-rendering-a-movie)).

![An animation of three frames in the Picture Viewer: one History entry, transparency over the checkerboard](images/manual/picture-viewer-animation.png)

![Two renders in the History; the newest is shown](images/manual/picture-viewer.png)

**History**: every render of the session is listed on the right, newest first,
with its size, samples and render time. Click one to show it again. The history
lasts until you close Grid4D; when the pictures take more than 512 MB together,
the oldest go.

**Adaptive sampling**: once the render is done, the line at the bottom also says
how many samples a pixel got on average and how many got all of them, and the Pass menu gets
**Samples per Pixel**, a map of where the samples went: dark blue few,
red and yellow many.

![A render with Adaptive on (left) and its Samples per Pixel map (right): the sky and the shadows finished at the minimum, the floor lit by the sky and the shiny objects got the most](images/manual/render-adaptive.png)

**Zoom**: **Fit** shows the whole picture (the default), **100 %** one picture
pixel per screen pixel, **−** and **+** halve and double. The **mouse wheel**
zooms about the pointer and **dragging** moves the picture. A picture with
transparency shows over a grey checkerboard.

### 20.3 The Render View

**Render ▸ Render View**, **Ctrl+R** or the leftmost render button in the
toolbar renders the **active view** right where it is: at the view's own size,
through its camera, at the current frame, with the Render Settings' samples,
bounces and Auto Light. The picture sharpens like in the Picture Viewer; a line
in the view's bottom-left corner shows the progress, then the samples and the
time. The toolbar button stays lit while a Render View shows.

![The Render View: the active view rendered in place, the gizmo still on top](images/manual/render-view.png)

It **keeps rendering while you work** (Render ▸ **Interactive Render
View**, on by default):

- **orbit, pan or zoom** the view and it renders again through the new
  view at once, without preparing the scene again;
- **edit** the scene, undo, change the frame, the Render Settings or the
  view's size, and it prepares the scene again in the background, then
  renders it;
- the picture you see **stays until the new one's first pass is in**, so the
  view never goes blank and follows while you drag. Where a first pass takes
  longer than a moment, a quick, blocky picture at a quarter of the size
  comes first and then sharpens;
- selecting objects, switching panels and idle moments change nothing.

The gizmo and the other overlays stay on top, so you can carry on working.
It stops with **Esc**, **Ctrl+R** again, when another view becomes active
(press Ctrl+R there to render that one), or when you open or start another
document. With **Interactive Render View** off, it goes away as soon as it
would no longer be true (any of the changes above), and Ctrl+R renders
afresh.

The Render View renders on your **graphics card** when it can
([§20.7](#207-rendering-with-the-graphics-card)), which makes it a good place to
try materials and lights: put the Attribute Manager beside it, drag a value
and watch the finished look change.

The Render View is never saved and does not appear in the Picture Viewer's
history; use **Shift+R** for a picture to keep.

### 20.4 The render region

To look at one part of the picture without waiting for the rest, render
only a region of it.

1. **Render ▸ Render Region**, then drag a rectangle in the active view.
   A dashed orange frame shows the region.
2. **Ctrl+R**: the Render View renders only inside the frame; the rest of
   the view stays as you work in it.

Drag the frame's edges or corners to change it (the pointer shows the
direction); **Esc** during a drag puts it back. Each drawing or reshaping
is one undo step. **Render ▸ Clear Render Region** removes it.

The region is saved with the document (with each take's render settings).
Final renders ignore it unless **Use for Final Render** is on (Render
Settings ▸ Output, under *Render Region*): then Shift+R renders only the
region too, the rest of the picture transparent. The region is a part of
the view's width and height; a final render takes the same part of its
picture, so it matches the view when the Render Settings' proportions do.

![The Render View inside a render region: the sphere and the cube rendered in the dashed frame, the cylinder and the box outside it as the view draws them](images/manual/render-region.png)

### 20.5 The Render Queue

The **Render Queue** renders saved documents one after another while you
work on something else, or overnight. **Render ▸ Render Queue…** (or
**Window ▸ Render Queue**) opens its window.

![The Render Queue: one take of a shot finished, another ready with frames 0 – 23 and a file of its own, a document that could not be read](images/manual/render-queue.png)

**Adding jobs**

- **Add Current Document** adds the document as it is saved (save it first;
  changes you have not saved are not rendered, and the job says so).
- **Add All Takes** adds a job per take of the document, Main first.
- **Add Files…** adds saved `.g4d` documents.

Each job renders its document as Render to Picture Viewer would and saves
every frame where its Render Settings say. Per job you can set:

| Setting | Meaning |
|---------|---------|
| (check box) | only checked jobs are rendered |
| Take | **Render Take** (the document's Render Settings ▸ Take), **Main**, or a take by name |
| Frames | **From Document** (its Render Settings' range) or **Manual** (from, to, every n-th frame) |
| Output | **Own File**: save to another file than the document says (a path relative to the document's folder, or a full one) |

The camera is the take's camera, else the document's first camera object.

**Rendering**

**Start** renders the checked jobs from the top, one at a time, in the
background; the editor stays usable. Each job shows how many frames it has
saved; the window's title shows the whole queue's progress. The running
job's picture is in the Picture Viewer's history (**Show**).

**Stop** ends the job after the current pass: it is *Stopped* and keeps the
frames it saved. **Start** again goes on **from the first frame that has no
file yet**; a job that writes a movie starts over. **Reset** sets a job back to *Ready* (then it renders every frame
again). A job whose document cannot be read, or that has nowhere to save,
is an *Error* with the reason, and the queue goes on with the next one.

While the queue renders, Render to Picture Viewer (Shift+R) waits: stop the
queue first. The Render View (Ctrl+R) still works.

**Up**, **Down**, **Duplicate** and **Remove** arrange the jobs. The list is
kept when you close Grid4D and comes back the next time (a job that was
rendering comes back *Stopped*); it is never saved in documents, and changes
to it are not undo steps.

### 20.6 Rendering a movie

1. Press **Ctrl+B** for the Render Settings. On the **Output** page set
   **Frame Range** to **All Frames** and choose the size.
2. On the **Save** page set **Format** to a movie:

   | Format | Use it for |
   |--------|------------|
   | **MP4 Movie (AV1)** | watching, sending and putting on the web: a small file that current browsers and VLC play. Another player may ask for an AV1 decoder (on Windows, the *AV1 Video Extension* from the Microsoft Store) |
   | **MOV Movie (Motion JPEG)** | video editing programs: every frame is a whole picture, so it cuts anywhere. The file is much larger |

3. Type the **File**, for example `renders/shot`. The line under the settings
   says how many frames and seconds the movie will have, and where it goes.
4. Close the window and press **Shift+R** (Render to Picture Viewer).

![The Save page set up for a movie: MP4 at 75 %, 91 frames, 3.0 seconds](images/manual/render-settings-movie.png)

The movie plays at the document's frame rate (**FPS** in the project settings, [§7](#7-the-attribute-manager)). With a
**Frame Step** of 2 each picture stays for two frames, so the movie keeps its
length: useful for a quick preview.

**Stop** ends the movie with the frames rendered so far, and so does closing
Grid4D: the file still plays. While it renders, the file ends in `.tmp`; it
gets its own name when it is complete, and only then replaces an earlier movie
of that name.

The movie carries the document's sound ([§10.7](#107-sound)), in step with the
frames you render. If its file is missing or cannot be read, the render stops
before its first frame and says so. For a silent movie set Sound Volume to 0 %.

A movie has no transparency (the background is black), and its pictures are at least 16 × 16 pixels. For compositing, or to continue an
interrupted render where it stopped, save numbered PNG or OpenEXR pictures
instead.

### 20.7 Rendering with the graphics card

Your graphics card can render the final picture and the
[Render View](#203-the-render-view), often several times sooner than the
processor. You do not have to do anything: Grid4D uses it when it can.
The picture is the same, so you can move a document between computers, or
render part of an animation on another one.

**What renders** is set in **Edit ▸ Preferences… ▸ Render ▸ Render With**:

| Choice | Effect |
|--------|--------|
| **Automatic** | The graphics card when there is one that can, else the processor |
| **Graphics Card** | The same, and the Picture Viewer writes why when it could not. On Windows it also tries DirectX 12, whose first render can take a few minutes to start |
| **Processor** | Always the processor. Choose it to keep the card free for another program |

![A render in the Picture Viewer, whose last line names the graphics card, beside the Preferences with Render With on Automatic](images/manual/render-with.png)

The line at the bottom of the Picture Viewer names what rendered the picture:
the card, or **Processor**. Point at it to read why it was not the card.

**The first render of a session** starts a moment later ("Preparing the
graphics card…"): Grid4D has the card render a few small test scenes and compares
them with the processor's. A card that gets them wrong is not used, and Grid4D
tells you. A newer driver often helps. The first render with
[motion blur](#31-looking-through-a-camera), with subsurface scattering or with
lighting and light-group passes prepares the card once more. The Render View
does not wait: the processor starts, and the card takes over as soon as it is
ready.

**The Render View** keeps the scene on the card, so a change copies only what
is new: turning the view, a material's values or a light are the quickest.
Moving an object prepares all shapes again, which you notice only in very large
scenes. When you have changed nothing for ten seconds, the card's memory is
free for other programs again.

**Every scene renders on the card**, with all its materials, lights and
[render passes](#201-render-settings), as long as there is room for it in the card's memory.
What takes the most room:

- **pictures** in materials: about 64 MB for one of 4096 × 4096. An animation
  copies them only once;
- **render passes**: all of them at 1920 × 1080 take about 440 MB, four times
  as much at 3840 × 2160. Choose only those you need.

What does not fit is rendered by the processor.

If the card stops working during a render (it runs out of memory, or its driver
starts again), the processor renders that frame again and goes on with the
rest. The render finishes, and a message tells you. The Render View goes on
with the processor in the same way.

#### Try it: a movie with the card

1. Choose **File ▸ New from Example ▸ Animated Title** and save the document
   (**Ctrl+S**). Its Render Settings are ready for an MP4 movie of four
   seconds at 1280 × 720.
2. Press **Ctrl+R** and drag the title's colour or the light: the finished look
   follows. **Ctrl+R** again returns to the normal view.
3. Press **Shift+R**. After a moment the line at the bottom of the Picture Viewer
   names your card. The movie grows frame by frame beside the document, and you
   can go on working while it renders.

![The title's movie on its way in the Picture Viewer: the line at the bottom counts the frames and names the graphics card](images/manual/title-on-the-card.png)

On a laptop with an entry-level card (NVIDIA RTX 3050) each frame takes about one
second instead of nearly six, so the movie is ready in two minutes instead of
eleven.

#### What it gains

It depends on the scene. These are measured on that laptop, against its own
8-core processor:

| Scene | The card is faster by |
|-------|-----------------------|
| A room where light bounces many times | 27 × |
| Glass and metal in a studio | 13 × |
| The same outdoors under a [Sky](#42-sky-and-environment), through a lens with depth of field | 14 × |
| A million polygons | 8 × |
| Everything moving, with motion blur | 8 × |
| Trees whose leaves are cut out by a picture's opacity | 7 × |
| Wax, skin or milk (subsurface scattering) | 6 × |

The denoiser and the writing of files stay with the processor, so a movie of
quick frames gains less than a slow still. Graphics built into the processor
gain little, and in the last three kinds of scene nothing: if a render takes
longer than before, set **Render With** to **Processor**.

#### If the processor renders instead

Point at **Processor** in the Picture Viewer's bottom line to read why:

| It says | What helps |
|---------|------------|
| the scene or the picture is too large for the graphics card | Smaller pictures in the materials, fewer render passes, or closing other programs that use the card |
| the graphics card failed its trial | Its driver makes mistakes. Install the newest one from the card's maker and start Grid4D again |
| the graphics card stopped working during a render | The same. Grid4D uses the card for the next render, and after a second failure not until you start it again |
| no graphics card can be used | Nothing is wrong: the processor renders the same picture. If the computer has a card, install its driver |

If it gives no reason, **Render With** is set to **Processor** in the Preferences.

## 21. Plugins

Plugins add to Grid4D things it does not have itself — kinds of objects,
deformers and commands — and they work like its own: their parameters are in
the Attribute Manager, their changes undo, their objects save with the
document. Plugins are built into Grid4D; Grid4D comes with three as
examples: the Gear, the Wave and Scatter. (Writing one is explained in
[`plugins.md`](plugins.md).)

### 21.1 Plugin objects and deformers

**Create ▸ Plugins** lists the plugins that make objects — then, after a
line, the deformers; hover one to see what it does, click it to create one
(at the top of the Object Manager, selected).

| Plugin | Parameters (Attribute Manager ▸ Object) |
|--------|-------------------------------------------|
| Gear (an object) | Teeth, Radius (to the tips), Tooth Depth, Tooth Width (share of the space between teeth), Thickness, Hole Radius (0: no hole) |
| Wave (a deformer) | Size (its box), Amplitude (how far points move up and down), Wavelength (crest to crest), Phase (shifts the wave along), Direction (Along X, Along Z or Radial), Within Box (only points inside the box move) |

![A Gear made from Create ▸ Plugins, its parameters on the Object tab](images/manual/plugin-gear.png)

A plugin's object works like any other: move and scale it, give it a
material, put it on a layer, bend it with a deformer, change its parameters
in a take, render and export it; **Make Editable** (C) turns it into a
polygon object.

**A plugin deformer** works like the built-in ones (see [Deformers](#14-deformers)): it
reshapes the object it is under and everything below that object. Hold
**Shift** while you choose it in Create ▸ Plugins to put it under the
selected object with its box fitted around it; **Fit to Parent** on its
Object tab does the same later. Its box is drawn in the views, and the Wave's
orange handle above the box sets its Amplitude: drag it up and down (Shift:
whole centimetres).

![A Wave deformer under a plane: the ripples, its box and handle, and its parameters with their key buttons](images/manual/plugin-wave.png)

**Animating plugin parameters:** every number of a plugin (not the choices,
check boxes or vectors) has a key button on the Object tab, and records keys
with Autokeying like any parameter. Its curve appears in the F-Curve editor
under the plugin's name for it. Key the Wave's Phase from 0° to −360° over a
second or two, and the ripples run outwards.

### 21.2 Plugin commands

**Plugin commands** do a job once, like a menu command. The **Plugins** menu
(between Render and Window) lists them; one whose name ends in "…" first
asks for its options in a small window — click **OK** to run it, **Cancel**
to leave things as they are. The options you set are kept until you quit.
Whatever a command does is one step: **Ctrl+Z** takes all of it back. When
it cannot run (nothing suitable selected, say), it tells you why and
changes nothing. Grid4D comes with one command as an example:

**Plugins ▸ Scatter…** spreads copies of objects over the surface of
another. Select the objects to copy, then the surface **last** (Shift +
click in the Object Manager), and choose Scatter….

| Option | What it does |
|--------|--------------|
| Count | How many copies (each one picks one of the selected objects at random) |
| Seed | Which random arrangement: the same seed always gives the same result |
| Align to Surface | Each copy stands up along the surface where it lands |
| Random Rotation | Turns each copy about its up axis by up to this much either way |
| Scale Variation | Makes each copy bigger or smaller by up to this much |

![Scatter's options](images/manual/plugin-scatter-options.png)

The copies (each with everything under it) go under a new Null named
"Scatter", which is selected afterwards; the originals stay as they are.
The surface is used as its own shape at the current frame — a primitive, a
polygon object, a generator's result or a plugin object — without its
deformers.

![Twenty pebbles scattered over a sphere, under the new Scatter Null](images/manual/plugin-scatter.png)

### 21.3 Documents with a missing plugin

**If a document uses a plugin this Grid4D does not have**, it still opens:
the object keeps its place and its values but shows nothing, and its Object
tab names the missing plugin and lists the values. Saving keeps them, so the
file works again where the plugin is installed.

## 22. Scripts

A script is a short program that does a job on the open document for you —
build a row of objects, rename or recolour many at once. Scripts are text
files ending in `.rhai`, written in [Rhai](https://rhai.rs), a small
language that reads much like Rust or JavaScript. The complete guide to
writing them, with every function and many examples, is
[`scripting.md`](scripting.md).

**Your script library.** Grid4D keeps your scripts in a folder of its own
(in its data folder, beside its settings: on Windows
`%APPDATA%\grid4d\data\scripts`). The first time Grid4D starts it puts some
examples there: Grid of Cubes, Number Selected Objects, Random Colours,
Scatter on the Last Selected and Spread Selected Objects. The **Script**
menu lists the library's scripts — click one to run it — then **Script
Manager…** and **Run Script File…**, which runs any `.rhai` file you pick.

**The Script Manager** (Script ▸ Script Manager…) is where you write and
try scripts:

- **New** starts an empty script; **Open** lists the library's scripts;
  **Save** stores the script in the library under the name typed in the
  **Name** field (not containing `\ / : * ? " < > |`). The window's title
  shows the name, and `*` while there are unsaved changes.
- The editor shows line numbers beside the text. **Run**, or **Ctrl+Enter**
  while you type, runs the script on the document.
- The **console** below shows what scripts print and, in orange, their
  errors with the line and column. **Clear** empties it. While the Script
  Manager is open, every script you run — also from the Script menu — writes
  there instead of showing a message.

![The Script Manager after running Grid of Cubes: its text with line numbers, and the console](images/manual/script-manager.png)

How a script runs:

- **One undo step.** Everything a script changes is undone with one
  **Ctrl+Z** ("Run Script").
- **If it fails**, nothing is changed at all, and a message says what went
  wrong and where: "Line 3, column 9: there is no kind of object called
  "Teapot"".
- **If it never ends** (an endless loop), Grid4D stops it after a few
  seconds and changes nothing.
- **What it prints** with `print(…)` is shown when it ends.
- A script can only change the document: it cannot open, write or delete
  files, or reach the network.
- Keep an object in a variable before you set its properties: write
  `let c = find("Cube"); c.name = "Box";` — Rhai does not accept
  `find("Cube").name = "Box"`.

This script builds the grid below:

```rust
// A 5 × 5 grid of cubes, coloured from corner to corner.
let group = create("Null");
group.name = "Grid";
for x in 0..5 {
    for z in 0..5 {
        let cube = create("Cube", group);
        cube.name = `Cube ${x}-${z}`;
        cube.position = [(x - 2) * 60, 0, (z - 2) * 60];
        cube.set("Size . X", 40);
        cube.set("Size . Y", 20 + 15 * (x + z));
        cube.set("Size . Z", 40);
        cube.color = [x / 4.0, 0.4, z / 4.0];
    }
}
select(group);
print(`made ${group.children.len()} cubes`);
```

![A grid of 25 cubes made by a script, under the Grid Null it selected](images/manual/script-grid.png)

**What a script can use.** Numbers are as the Attribute Manager shows them:
lengths in centimetres, angles in degrees, percentages as 0 – 100; positions,
rotations (H, P, B), scales and colours are lists of three numbers, colours
from 0 to 1.

| In a script | What it does |
|-------------|--------------|
| `objects()`, `roots()` | every object (parents before children), the top-level ones |
| `find("Cube")` | the first object with that name, or `()` if there is none |
| `selection()`, `select(object)`, `select([a, b])` | the selection; what to select when the script ends |
| `frame()` | the current frame |
| `create("Cube")`, `create("Cube", parent)` | a new object of a kind from the Create menu or a plugin ("Gear") |
| `delete(object)` | deletes it and everything under it |
| `run_command("Scatter", #{ Count: 50, Seed: 2 })` | runs a plugin command on the script's selection (see [Plugins](#21-plugins)) |
| `print(…)` | a line of output |
| `o.name`, `o.kind`, `o.position`, `o.rotation`, `o.scale`, `o.color` | an object's name, kind and placement (set them with `=`) |
| `o.visible`, `o.visible_in_render`, `o.enabled` | its switches |
| `o.parent`, `o.children` | its place in the hierarchy (setting `parent` keeps it where it is in the world) |
| `o.material`, `o.layer` | the name of its material or layer; set them by name |
| `o.get("Radius")`, `o.set("Radius", 50)` | a parameter by its name on the Object tab |

## 23. Keyboard shortcuts

Shortcuts follow Cinema 4D. **Chords** like `U~L` mean: press U, release it, then
press L. The status bar shows the pending first key and its choices. Any other key or
Esc cancels a chord.

| Keys | Action |
|------|--------|
| Alt + left drag | Orbit |
| Alt + middle drag, middle drag | Pan |
| Alt + right drag, wheel | Zoom |
| H / O | Frame scene / frame selected objects |
| F1–F4 / F5 | View 1–4 alone / all four views |
| Middle click | Show the view under the pointer alone / back among the others |
| N~A / N~B / N~C / N~D | Gouraud Shading / Gouraud Shading (Lines) / Quick Shading / Quick Shading (Lines) |
| N~E / N~F / N~G | Constant Shading / Hidden Line / Lines |
| N~H / N~K | Wireframe / Box |
| E / T / R | Move / Scale / Rotate tool |
| 9 / 0 | Live / Rectangle Selection tool |
| U~L / U~B | Loop / Ring Selection tool |
| U~I / U~W / U~Y / U~K | Invert / Select Connected / Grow / Shrink selection |
| Click / Shift+click / Ctrl+click | Select / add / toggle (in a component mode: remove) |
| C | Make Editable |
| Q | Switch the selected generator (or the one above the selection) off / on |
| Shift+S | Snapping on / off (right-click the snap button: settings) |
| Alt+click | Create a generator around the selected object (on a generator button) |
| D / I | Extrude / Inset tool (drag left or right) |
| M~T / M~W | Extrude / Inset tool (alternatives) |
| K~L (M~L) / K~K (M~K) | Loop/Path Cut / Line Cut tool |
| M~S | Bevel tool |
| B (M~B) | Bridge tool |
| M~M | Connect Points/Edges |
| M~N or Ctrl+Backspace | Dissolve |
| U~Z or Alt+Backspace | Melt |
| U~O | Optimize… |
| Delete / Backspace | Delete (objects in Model mode, components otherwise; keys after a click in the timeline's key strip) |
| Ctrl+A / Ctrl+Shift+A | Select all / deselect all |
| Ctrl+Z / Ctrl+Y (Ctrl+Shift+Z) | Undo / redo |
| Ctrl+N / Ctrl+O / Ctrl+S / Ctrl+Shift+S | New / open / save / save as |
| Ctrl+Shift+O | Merge a file into the document |
| F8 / F6 / F7 | Play / play backwards / stop |
| F / G | Previous / next frame |
| Ctrl+F / Ctrl+G | Previous / next key |
| F9 | Record Active Objects |
| Ctrl+F9 | Autokeying on / off |
| Shift+F5 / Shift+F7 | Attribute Manager / Coordinate Manager |
| Shift+F2 | Material Manager |
| Ctrl+N | New material (pointer over the Material Manager) |
| Ctrl+B | Render Settings |
| Shift+R | Render to Picture Viewer |
| Ctrl+R / Esc | Render View / clear it |
| Ctrl+Enter | Run the script (in the Script Manager's editor) |
| Tab | Timeline / Dope Sheet / F-Curve tab (pointer over one of them) |
| H / S | Frame all curves / the selected keys (pointer over the F-Curve graph) |
| H / S | Show all keys / the selected keys (pointer over the Dope Sheet; H also over the Timeline) |
| Ctrl+C / Ctrl+V | Copy / paste keys (in the Dope Sheet) |
| H / S | Frame all UVs / the selection (pointer over the UV Editor) |
| Double-click | Rename (a name in the Object Manager) |
| Drag | Re-parent (a row onto another in the Object Manager) |

**Help ▸ Keyboard Shortcuts & About** shows this list inside the application.
Its first line is the version and the build — the version number, then the
source commit and its date, e.g. "Version 1.0.0 (f030cc8, 2026-11-02)":
mention it when you report a problem.

![The shortcuts dialog](images/manual/shortcuts.png)

Its **Licences** page says how Grid4D is licensed (MIT or Apache-2.0, at your
option) and lists the third-party software it is built from, each licence
with its full text; the same list comes with Grid4D as
`THIRD_PARTY_LICENSES.txt`.

![The Licences page](images/manual/about-licences.png)

## 24. Characters

A figure is moved by its **skeleton**: joints where it bends, with bones between
them. A **skin** makes a mesh bend with it. This version builds skeletons and binds
meshes to them. **IK** bends legs and arms from their feet and hands. Stored shapes are
*planned*.

![A leg's joints seen through its mesh, the knee selected](images/manual/joints.png)

### 24.1 Joints

A **joint** is an object like any other. It has a place and a rotation, stands in the
Object Manager, takes keys and tags, and can be copied and undone. What makes it a joint
is how it looks: a **bone** runs from every joint to each joint directly below it.

- Joints and bones are seen **through** meshes, because they lie inside them. They are
  never part of a render.
- **Click a joint** in the view to select it; a click on a bone selects the joint the
  bone starts from. A joint is chosen before the mesh around it.
- To see or select what is behind them, hide them with **Filter ▸ Joint**
  ([3.4](#34-the-filter-menu)).
- Turning a joint turns everything below it. A knee is bent with **R** and the ring of
  one axis, or with *Rotation P* in the Attribute Manager.

On its **Object** page:

| Setting | What it does |
|---------|--------------|
| Bone | How the bones to the joints below are drawn: *Filled*, *Line*, or *None* (only the joints) |
| Automatic Thickness | A bone is a tenth as thick as it is long |
| Thickness | Your own thickness, when Automatic is off |

The colour of the bones is the object's display colour on the **Basic** page.

### 24.2 Drawing a skeleton

Choose **Character ▸ Joint Tool**.

1. **Ctrl+click** where the figure's first joint belongs, for example the hip. Over a mesh
   the joint goes half-way through it, so it lies in the middle of the limb. The view
   you click in does not matter much; from the front or the side it is easiest.
2. **Ctrl+click** the knee, the ankle and the toes. Each joint becomes the child of the
   one before. While you hold Ctrl a line shows the bone you are about to make.
3. **Click** beside the skeleton to select nothing. The next Ctrl+click starts another
   one. To begin a branch, such as the second leg at the hips, **Ctrl+click the joint**
   it starts from, then go on.

And to correct it:

- **Ctrl+click a bone** puts a joint into it. The others stay where they are.
- **Drag a joint** to move it. It moves in the plane that faces you, so correct its depth
  in another view ([3.2](#32-several-views-top-front-and-side)). Snapping works as with
  the Move tool ([17](#17-snapping)). **Esc** while dragging puts it back.
- **Delete** removes the selected joint and all below it.

Every click and every drag is one step to undo.

The tool's options, in the Attribute Manager:

| Option | What it does |
|--------|--------------|
| Place in the Middle | On: half-way through the mesh. Off: on its surface, where you clicked |
| Align | Joints turn so that their Z axis points along their bone, while you draw and while you drag. Then *Rotation P* bends a limb and *Rotation B* twists it. Joints you have turned by hand are left alone |
| Move Children | Off: a dragged joint moves alone. On: what is below it comes along |

Draw knees and elbows **slightly bent**. The bend tells the joints which way the limb
folds.

### 24.3 Align and Mirror

Both are in the **Character** menu and work on the selected joints.

**Align Joints** turns the selected joints and those below them along their bones. Nothing
changes its place. Use it when you have moved or turned joints by hand. Joints with
rotation keys stay as they are, and so do the joints they hang from, because
turning them would break the animation. A message says how many were left.

**Mirror Joints…** builds the other leg from the first:

1. Name the joints, for example `Left Hip`, `Left Knee`, `Left Ankle`.
2. Select the leg's first joint, not the spine it hangs from.
3. Choose **Character ▸ Mirror Joints…** and press **OK**.

| Option | What it does |
|--------|--------------|
| Plane | The axis that turns over: X swaps left and right |
| Across | *Parent*: through the origin of the object above, along its axes. *World*: through the world's |
| Find / Replace | Swapped in the names, whichever a name has: `Left Knee` gives `Right Knee`, and the other way round |

The copy bends like the first: the same *Rotation P* on both knees gives the mirrored
pose, *H* and *B* have the opposite sign. Keys and tags are copied too. An object that
hangs from a joint, such as a boot, is copied to the mirrored place; its own shape is not
turned over (use a Symmetry for that, [12.6](#126-symmetry-instance-and-join)).

### 24.4 Binding a mesh

![The leg bound to its joints, the knee bent; the Weights tag's page on the right](images/manual/skin.png)

1. Put the joints where the mesh bends: hip, knee, ankle.
2. Select the mesh and, with **Ctrl+click** in the Object Manager, the first joint. The
   joints below it come along. Several meshes can be bound at once.
3. Choose **Character ▸ Bind to Joints…** and press **OK**.
4. Turn a joint. The mesh follows.

Nothing moves while binding: the pose of that moment is the **bind pose**. It is one step
to undo. A primitive becomes a mesh first, as with Make Editable.

| Option | What it does |
|--------|--------------|
| Weights | *Automatic*: every point follows the bones near it, mixed where they meet. For skin and cloth. *Nearest Bone*: every point follows one joint. For robots and other stiff parts. *None*: only the joints are listed |
| Joints per Point | At most this many joints move a point (Automatic only) |

A large mesh takes a moment. The window shows how far it is, and **Cancel** stops it.

Binding makes two things:

- a **Weights tag** on the mesh, which says how much each joint moves each point;
- a **Skin** under the mesh, the deformer that bends it. Switch it off in the Object
  Manager to see the mesh as it was modelled.

Any object can carry a mesh, not only joints. A Null moves the points nearest to its
origin.

**Tips**

- Model arms and legs a little apart from the body, and joints slightly bent. Weights
  spread over the surface, so parts that touch are kept apart only if they are not
  connected.
- Give elbows and knees a few rows of polygons. A limb without rows between its ends
  cannot bend.
- For a smooth figure, bind the coarse mesh and put it under a **Subdivision Surface**
  ([12.1](#121-creating-one)): the coarse mesh bends and is then rounded.
- The place of the mesh comes from its joints. Moving the mesh alone does nothing. To
  move the whole figure, move the topmost joint, or put mesh and skeleton under one Null.
- You can go on modelling a bound mesh. New points take the weights of their
  neighbours. In Points mode you see and edit the mesh as it was modelled, not bent.

### 24.5 The Skin

The Skin is a deformer like the others ([14](#14-deformers)). It bends the mesh it is
under and every mesh with a Weights tag below that one. Its **Object** page:

| Setting | What it does |
|---------|--------------|
| Method: Linear | Mixes where the joints put a point. Fast, and what games and glTF use. A limb twisted far around its own axis gets thinner |
| Method: Volume | Mixes how the joints turn. A twisted arm stays round; a sharp bend bulges a little on its outside |

On its **Fields** page a field limits where it acts
([15.5](#155-fields)). Deformers above the Skin act on the mesh before it bends, those
below it afterwards: a *Smooth* belongs below.

### 24.6 The Weights tag

Click the tag to see the joints of the mesh, each with its colour and the number of points
it moves. A joint you have deleted is shown as missing. Its points stay with the others,
and undo brings it back.

| Button | What it does |
|--------|--------------|
| Set Bind Pose | The joints' present places become the bind pose. The mesh shows its own shape again. Use it after correcting a joint |
| Go to Bind Pose | Puts the joints back where they were when the mesh was bound. With Autokeying it sets keys |
| Calculate… | Finds the weights again, for example after the mesh has changed much |

**If something stays behind** when a joint turns, it probably moves with another joint or
with none. Look at the numbers of points, or [paint its weights](#247-painting-weights).

*Current State to Object*, *Make Editable* on the generator above, and exports write the
mesh as it is bent at the current frame, without the tag.

### 24.7 Painting weights

![The knee's weights on the bent leg, all joints in their colours, and the tool's options](images/manual/joint-weights.png)

The automatic weights are a start. Correct them with the brush, best with the joint bent,
because the mesh follows while you paint.

1. Bend the joint, so that you see what is wrong.
2. Double-click the **Weights** tag in the Object Manager, or select the mesh and choose
   **Character ▸ Paint Weights**.
3. In the Attribute Manager's **Tool** view, click the joint to paint. You can also
   **right-click** the mesh: the menu lists the joints that move the point under the
   cursor.
4. Drag over the mesh. Blue means that the joint does not move a point, yellow that it
   alone does.

Every point keeps a total of 100 %. What the chosen joint gains, the other joints of the
point lose, and the other way round.

| Option | What it does |
|--------|--------------|
| Joints | The joint to paint. The padlock beside a name locks its weights: nothing changes them. **Ctrl+click** on a padlock locks all the others, or frees them |
| Show | *This Joint*: its weights from blue to yellow. *All Joints*: each joint in its own colour |
| Mode | *Add*, *Subtract*, *Replace* (towards the Weight) or *Smooth*. **Ctrl** swaps Add and Subtract, **Shift** smooths |
| Weight | How much a dab adds or takes, or where Replace leads |
| Fill | The mode once on the selected points, or on all points when none is selected |

Radius, Strength, Falloff, pressure and stamps work as for the other brushes
([11.15](#1115-paint-vertex-colours)). A stroke is one step to undo, and **Esc** takes it
back while you paint.

**Both sides at once.** Switch on **Mirror X** and paint one arm: the other arm gets the
same weights for its own joints, whatever pose it is in. Partners are found by where the
joints were at binding, not by their names.

**Tips**

- To move weight from one joint to another, lock all the others first.
- *Subtract* leaves a point that only this joint moves as it is, because nothing else could
  take its place. Choose the other joint and use *Add*.
- *Smooth* over a joint that folds too sharply.
- A mesh under a Subdivision Surface cannot be painted while it is rounded. Select it and
  press **Q** to switch the generator off, and **Q** again afterwards.

Two commands of the **Character** menu work on the whole mesh. They are on the tag's page
too:

| Command | What it does |
|---------|--------------|
| Mirror Weights… | Makes one side like the other. *Plane* is the axis that turns over, *From* the side that stays. The window tells how many joints have a partner on the other side |
| Clear Small Weights… | Drops the weights *Below* a value, and all but the largest few of a point (*Joints per Point*). Games often want four at most |

If you model half a figure, bind it and then use the modelling tool **Mirror**: the new
half follows the joints of the other side.

### 24.8 IK: feet that stay on the floor

Without IK you turn the hip, then the knee, then the ankle, until the foot is where it
should be. With **IK** you say where the foot should be, and the leg bends by itself.

![A leg with its goal and pole, the hips lowered](images/manual/ik.png)

1. Select the first joint of the leg, the hip, and with **Ctrl+click** its last one, the
   ankle.
2. Choose **Character ▸ Add IK**. Nothing moves. Two handles appear in the view:
   - the **goal**, a frame round the ankle: where the foot should be;
   - the **pole**, a diamond in front of the knee: where the knee points to.
3. Drag the goal with the Move tool: the leg follows. Now move the hips: the foot stays.

Do the same for the other leg, or build one leg with its IK and then use **Mirror
Joints…** ([24.3](#243-align-and-mirror)): the copy gets a goal and a pole of its own.

Goal and pole are Nulls. Click them in the view or in the Object Manager, move them, key
them and name them like any object. To animate a step, key the goal's position.

The IK tag sits on the first joint. Its page:

| Setting | What it does |
|---------|--------------|
| End | The last joint of the chain |
| Goal | What the end reaches for. Any object will do |
| Pole | What the knee points to. Without one the leg bends the way it is bent already |
| Turn End | On: the foot is turned like the goal, so it stays flat. Turn the goal to roll the foot. Off: the foot keeps its angle to the shin |
| Strength | From the joints' own rotations (0 %) to the goal (100 %). Its key button switches between posing by hand and IK during an animation |

**Good to know**

- The rotations you gave the joints are kept. Remove the tag, or set Strength to 0 %, and
  they are back.
- Draw knees and elbows slightly bent. A leg that is quite straight bends towards the
  pole; without one it cannot know which way.
- If the goal is too far, the leg stretches out towards it. Bones never get longer.
- Tails and tentacles work too. A chain of many joints keeps the shape of its curve and
  curls more or less.
- A hand can hold something that moves: choose that object as the goal, or give the goal a
  [Constraint tag](#188-constraint).
- The Rotate tool is not offered for joints that IK bends. To turn the hips, use the joint
  above the leg.
- If the tag has no goal, or the goal is inside the leg, nothing happens and the page says
  why.
- **Filter ▸ Joint** hides the handles with the joints.

## 25. Limitations and what is planned

The roadmap is in [`IMPLEMENTATION_PLAN.md`](IMPLEMENTATION_PLAN.md). Not there yet:

- **Characters**: stored shapes (morphs) come next. IK has no limits for single joints
  yet. glTF files keep the joints as plain objects and leave the skin out.
- **Objects that follow a simulated body** go to where it would be without the
  simulation.
- **Snapping**: Quantize (stepped moves, Shift+Q), per-tool settings, the workplane,
  guides and snapping for tools other than Move.
- **Modelling**:
  Extrude on points; Path mode for Loop/Path Cut; Bevel in Polygons mode and its
  Solid, Proportional and Radial modes; Bridge point by point; soft selection
  for the modelling tools (it works with move, scale, rotate and Tweak); creases
  on points (only edges have them); editing normals by hand.
- **Booleans and other modelling objects**: the Boolean takes two inputs
  (group more under a Join or a Null); a very heavy Boolean shows its last
  result while you drag and updates when you let go; the Spline Boolean works
  in one plane; the Reduce cannot be painted (no weights); no remeshing,
  volume modelling or retopology.
- **Simulation**: a body per part of a cloned group (Individual Elements),
  Ghost bodies, triggers (On Collision), Follow Position springs and joints; soft bodies, cloth, particles,
  forces and connectors are not planned for the first simulation release.
- **Deformers**: splines are not deformed; component modes show the
  undeformed points (Point Offsets edits the deformed shape); no handles for size and angle (only Bend, Twist, Taper and
  Bulge have a strength handle); an FFD's lattice cannot be animated. Follow
  Spline follows only a spline's first segment, and not a Spline Boolean's
  curve; Project to Surface does not take a generator as its target, nor a
  target's deformed shape; Displace reads a picture's brightness only.
- **Generators**: the Subdivision Surface has one type (Catmull-Clark) and no
  UV options (its UVs are smoothed with the surface). The Extrude has no bevels (fillets), Delaunay or grid caps, or
  selections for its caps; neither have the Lathe and the Sweep (no Isoparm
  display either). The Sweep has no rail spline, no Scale and Rotation graphs
  and no Keep Segments. The Loft has no Adapt UV (its UVs follow its
  subdivision) and uses only the first segment of each section (no holes).
- **Cloner**: Blend and Sort, Step Rotation, Amount, Offset Variation, Object
  mode on edges, and the Up Vector.
- **Effectors**: the Random effector is uniform (a Noise field gives smooth
  randomness); effectors on polygon objects and splines; animating Position,
  Scale and Rotation values (Strength animates).
- **Splines**: other fonts for Text, kerning and Separate Letters; hiding
  points, Grow/Shrink on points,
  snapping to spline points and the Pen snapping to objects; editing points
  inside the Pen (moving them while drawing); the Cissoid, Cogwheel, Cycloid, Formula, Profile,
  4-Side and Spiral primitives; splines in glTF and OBJ files; drawing splines in
  renders.
- **Tags**: Protection limits, Phong edge breaks, copying tags between objects.
- **Plugins and scripts**: plugins are built into Grid4D (none can be added
  without building it); scripts cannot set keys, create materials or layers,
  or run every frame; the Script Manager's editor has no syntax colouring or
  completion, and the library no sub-folders.
- **Materials**: the viewport shows no Transmission or coat, and its
  shadows ignore cut-outs; light through glass is tinted but not focused (no
  caustics); no per-polygon-selection limit on a tag.
- **UVs**: no separate UV point selection, pins, soft selection, UV tiles
  past the first, or Align / Straighten tools; seams show in the UV Editor,
  not yet in the viewport; unwrapping one very large curved piece takes
  seconds (mark seams to keep pieces smaller).
- **Animation**: Ease presets, mirroring and quantizing keys, keeping a handle's
  angle or length while dragging it (Ctrl / Alt), normalised curves, animating
  counts (segments, sides) and choices, Frame Scene/Selected following the
  animation; motion clips and layers, onion skinning.
- **Sound**: one sound in a document, without cuts or fades; a sound cannot
  drive an animation.
- **Coordinate Manager**: frozen coordinates (Object Abs), changing primitives'
  size parameters rather than their scale, editing several objects at once.
- **Viewport**: the Isoparms and Skeleton display styles, separate display
  settings for selected objects, backface culling and X-Ray; lines are
  one pixel wide; three-view and the other four-view arrangements; the parallel
  and axonometric projections; the views and their arrangement are not saved with
  the document, and only View 1 can look through a camera; shadows from one light
  only, without settings (map size, attenuation, transparency); fixed SSAO
  settings; no render resolution (camera pyramids use the view's proportions) and
  no depth-of-field handles.
- **Filter**: entries for the axes, handles, guides, SDS cage, n-gon lines and
  horizon; Default, Geometry Only and presets; the filter is not saved with the
  document.
- **Lights**: the Square Spot, Parallel and IES types, visible light (fog),
  and the per-light switches (no illumination, ambient, diffuse or specular
  only); an Area light's viewport shadow is not softened by its size;
  linking objects by dragging them from the Object Manager, and separate lists
  for light and shadow.
- **Lens and shutter**: no exposure from the F-Stop or shutter, ISO, lens
  distortion, vignetting or a custom aperture picture; the viewport shows no
  blur; an object whose shape changes its number of polygons during the
  shutter (a growing generator, a Cloner whose count changes) is not motion
  blurred; lights do not move during the shutter (their light on moving
  objects does); the camera moves straight from the shutter's opening to its
  closing.
- **Sky and Environment**: no date, time and place for the sun, no clouds,
  fog, rainbows, moon or stars; only latitude-longitude panoramas (no cube
  maps); one surround at a time; parallel views keep their gradient.
- **Interchange and rendering**: skinned characters and morphs in glTF, import
  and export dialogs (scale, axis flips, visible or selected objects only); the
  Alt+R shortcut for the render region; several render settings per document,
  Preview Range, a render frame rate of its own, DPI and film aspect;
  transparency and more than 8 bits in movies, H.264 (its patents need a licence); layered files other than OpenEXR, 32-bit colour in OpenEXR,
  OpenEXR from Save As; the Picture Viewer's filters, comparison and animation
  playback.
- **Workspace**: panels in windows of their own, saving your own layouts.
- **Preferences**: a shortcut for the window; the F-Curve editor's values and
  the status bar in the chosen unit; a scale per document.
- **Layers**: folders of layers, the Expressions and XRef switches, layer
  colours in the views.
- **Takes**: takes inside takes, override groups shared by several objects,
  rendering several takes at once; a Cloner's object links are not part of a
  take's saved parameters.
- **Language**: other languages than English and Greek; egui's own small
  texts (inside the colour picker) stay in English; a Greek manual.

See [`progress.md`](progress.md) for what changed in each step.
