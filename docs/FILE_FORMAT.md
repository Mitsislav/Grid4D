# The `.g4d` file format

The specification of Grid4D's document files, so that other programs can read
and write them. Grid4D 1.6 and 1.7 write **format version 9** (frozen). The
development version writes **version 10**, which grows until Grid4D 1.8.
Versions 3 through 10 share the same container. For the differences see
[Version 10 and version 9](#version-10-and-version-9),
[Version 9 and version 8](#version-9-and-version-8),
[Version 8 and version 7](#version-8-and-version-7),
[Version 7 and version 6](#version-7-and-version-6),
[Version 6 and version 5](#version-6-and-version-5),
[Version 5 and version 4](#version-5-and-version-4),
[Version 4 and version 3](#version-4-and-version-3) and
[Versions](#versions).

> Version 9 was frozen with Grid4D 1.6 on 2026-12-23. Version 10 is frozen when
> Grid4D 1.8 is released; until then only read it with the build that wrote it.

## The container

A `.g4d` file is a **zip archive** (deflate compression, no encryption) with
these entries:

| Entry | Content |
|-------|---------|
| `document.json` | The document: UTF-8 JSON, described below. Always present |
| `meshes/<n>.bin` | The mesh with index *n* (0, 1, 2, …) of `meshes`, little-endian binary, described below. One per mesh; meshes shared by several objects are stored once |
| `simulation.bin` | The saved simulation frames, when `document.simulation_cache` is present |
| `textures/<n>.<ext>` | The picture of texture *n* of `document.textures`, when it is embedded: the original file's bytes, unchanged; `<ext>` is the extension of its `embedded` name, lower case (`bin` when it has none or an unusual one) |
| `weights/<n>.bin` | The weights of a `weights` tag (version 10), little-endian binary, described with the tag; tags with equal weights in memory share one |
| `sound/0.<ext>` | The document's sound, when it is embedded (version 9): the original file's bytes, unchanged; `<ext>` as for a texture |

Grid4D writes every entry with the zip format's earliest timestamp, so saving
the same document twice gives identical bytes; readers must not rely on
timestamps or on the order of entries. Entries larger than 4 GiB use zip64.

## `document.json`

The top level:

```json
{
  "format": "grid4d",
  "version": 10,
  "document": { … },
  "meshes": [ { "points": 8, "faces": 6, "corners": 24, "uvs": false } ]
}
```

| Field | Type | Meaning |
|-------|------|---------|
| `format` | string | Always `"grid4d"` |
| `version` | integer | `10` (older archives use `3` through `9`) |
| `document` | object | The document (below) |
| `meshes` | array | One entry per `meshes/<n>.bin`, in order: its numbers of `points`, `faces`, `corners` and whether it has `uvs` |

### Conventions

- **Units:** lengths in centimetres; world space right-handed with Y up.
- **Angles** in radians, except fields whose name ends in `_deg`.
- **Rotations** are H, P, B (`rotation_hpb`): heading about Y, then pitch
  about X, then bank about Z.
- **Colours** are linear RGB, each 0 – 1.
- **Vectors** are arrays of three numbers `[x, y, z]`.
- **References** between objects, to materials and to layers are **indices**
  into the corresponding arrays (`document.objects`, `document.materials`,
  `document.layers`).
- **Optional fields** are left out while they have their default; a reader
  must accept them missing. The defaults are given below.
- Every number must be finite (no NaN or infinity); Grid4D refuses files with
  others. Numbers outside an object's valid range (a segment count of 0, say)
  are clamped to the range when read.
- Unknown fields are ignored; an unknown `type` of object or tag is an error.

### `document`

| Field | Type | Default | Meaning |
|-------|------|---------|---------|
| `name` | string | — | The document's name |
| `time` | object | — | `fps` (integer), `start` and `end` (frames, integers), `looping` (bool) |
| `objects` | array | — | Every object, parents before their children (below) |
| `materials` | array | `[]` | Materials (below) |
| `layers` | array | `[]` | Layers: `name`, `color`, and the switches `solo`, `view`, `render`, `manager`, `locked`, `animation`, `generators`, `deformers` (bools) |
| `takes` | object | none | Takes (below) |
| `render` | object | the defaults | Render settings (below) |
| `simulation` | object | the defaults | `enabled`, `gravity` (cm/s²), `steps_per_frame`, `solver_iterations`, `time_scale`, `memory_limit_mb` |
| `simulation_cache` | object | none | Saved simulation frames: `start` (frame), `frames` (count), `bodies` — each `object` (index), `clone` (a clone's number, for a Cloner's clones; optional) and `scale` |
| `textures` | array | `[]` | The document's textures (below) |
| `sound` | object | none | Version 9: `file` or `embedded`, as a texture's (an embedded one is the entry `sound/0.<extension>`); `start` (frame, 0 when absent), `volume` (percent, 0 – 200; 100 when absent) |

### Objects

Each entry of `objects`:

| Field | Type | Default | Meaning |
|-------|------|---------|---------|
| `name` | string | — | Its name (names need not be unique) |
| `parent` | integer | none (top level) | Its parent's index, always **smaller** than its own; siblings keep the order of the array |
| `kind` | object | — | What it is: a `type` and its parameters (below) |
| `position`, `rotation_hpb`, `scale` | vectors | — | Its transform relative to its parent |
| `display_color` | colour | — | Its colour in the views |
| `visible_in_editor`, `visible_in_render`, `enabled` | bools | — | Its switches |
| `tags` | array | `[]` | Its tags (below), at most one of each type |
| `tracks` | array | `[]` | Its animation (below) |
| `layer` | integer | none | Its own layer's index (children without one inherit it) |

The `kind` of an object, by its `type`:

| `type` | Parameters |
|--------|------------|
| `null` | — |
| `joint` | Version 10: `bone` (`filled`, `line` or `none`: how the bones to the joints below it are drawn; `filled` when absent), `thickness` (of a filled bone, 0 – 10 000; a tenth of the bone's length when absent) |
| `skin` | Version 10: `method` (`linear` or `volume`: how the joints are mixed; `linear` when absent). A deformer |
| `cube` | `size` (vector), `segments` ([x, y, z] integers) |
| `sphere` | `radius`, `segments` |
| `cylinder` | `radius`, `height`, `rotation_segments`, `height_segments` |
| `plane` | `width`, `depth`, `width_segments`, `depth_segments` |
| `cone` | `bottom_radius`, `top_radius`, `height`, `rotation_segments`, `height_segments` |
| `torus` | `ring_radius`, `pipe_radius`, `ring_segments`, `pipe_segments` |
| `disc` | `inner_radius`, `outer_radius`, `rotation_segments`, `disc_segments` |
| `capsule` | `radius`, `height`, `rotation_segments`, `height_segments`, `cap_segments` |
| `camera` | `fov_y_deg` (vertical field of view, degrees). Version 5 adds `lens` (default: none — a pinhole, focus 500 cm, f/2.8, round, a 0.5-frame shutter centred): `depth_of_field` (bool), `focus_distance` (cm, 1 – 1 000 000), `focus_object` (index into `objects`; none when absent), `f_stop` (0.5 – 64), `blades` (0, or 3 – 16), `blade_rotation` (radians), `shutter` (frames, 0 – 2), `shutter_position` (`centred`, `opening`, `closing`) |
| `light` | `color`, `intensity` (1 = 100 %); `light_type`: `omni` (default), `spot`, `infinite`; `details` (default: none): `use_inner`, `inner_angle_deg`, `outer_angle_deg`, `falloff` (`none`, `linear`, `inverse_square`), `radius`; `shadow`: `none` (default), `shadow_maps`, `raytraced`, `area`. Version 5 adds the `light_type` `area` and `area` (default: none — a rectangle 100 × 100 cm, not visible, one-sided): `shape` (`rectangle`, `disc`, `sphere`, `tube`), `size` ([Size X, Size Y], cm, 0.1 – 100 000), `visible`, `two_sided` (bools; false when absent). Version 5 also adds `linking` (default: none — it lights everything): `mode` (`exclude`, `include`), `objects` (indices into `objects`; each counts with its children), and `group` (its light group's name; empty when absent) |
| `sky` | Version 5: `sun_placement` (`angles`, `object`), `elevation`, `azimuth` (radians), `turbidity` (1.7 – 10), `intensity`, `sun_intensity` (1 = 100 %, 0 – 100), `sun` (bool), `sun_size` (× the real sun, 0.1 – 20), `visible` (to the camera), `group` (its light group; empty when absent) |
| `environment` | Version 5: `texture` (index into `textures`; none: a uniform grey), `intensity` (1 = 100 %), `rotation` (radians), `visible` (to the camera), `group` (as the Sky's) |
| `polygon` | `mesh` (index into `meshes`); `selected`, `hidden` (component sets, below; default empty); `seams` (a component set with `edges` only: the UV seams; default none) |
| `subdivision_surface` | `viewport_levels`, `render_levels`, `linear_pre` (0 – 6), `boundary` (`edge`, `edge_and_corner`) |
| `extrude` | `offset`, `movement` (vector), `subdivision`; `direction`: `auto` (default), `x`, `y`, `z`, `custom`, `absolute`; `reverse_normals` (false), `hierarchical` (false), `start_cap` (true), `end_cap` (true), `cap_type`: `n_gons` (default), `triangles` |
| `lathe` | `angle`, `subdivision`, `movement` (0), `scaling` (1), `reverse_normals` (false), `start_cap` (true), `end_cap` (true), `cap_type` |
| `sweep` | `end_scale` (1), `end_rotation` (0), `start_growth` (0), `end_growth` (1), `parallel_movement` (false), `constant_cross_section` (true), `banking` (true), `reverse_normals` (false), `start_cap` (true), `end_cap` (true), `cap_type` |
| `loft` | `subdivision_u`, `subdivision_v`, `organic`, `per_segment`, `looped`, `linear`, `reverse_normals` (all false), `start_cap`, `end_cap` (true), `cap_type` |
| `symmetry` | Version 6: `plane` (`xy`, `zy`, `xz`; `zy` when absent), `weld`, `hold` (true when absent), `flip` (false), `tolerance` (cm, 0 – 100; 0.01 when absent). Its children are its input |
| `instance` | Version 6: `reference` (index into `objects`; none when absent: it shows nothing) |
| `join` | Version 6: `weld` (true when absent), `tolerance` (cm, 0 – 100; 0.1 when absent). Its children are its input |
| `spline_boolean` | Version 6: `mode` (`union` when absent, `subtract`, `intersect`, `exclusive`), `plane` (`xy` when absent, `zy`, `xz`). Its child splines are its input |
| `reduce` | Version 6: `keep` (the share of triangles kept, 0 – 1; 0.5 when absent), `keep_borders`, `keep_seams`, `together` (each true when absent). Its children are its input |
| `boolean` | Version 6: `mode` (`union`, `subtract`, `intersect`, `without`; `subtract` when absent), `merge_faces`, `select_cut_edges` (true when absent), `weld` (cm, 0 – 100; 0.01 when absent). Its first two children are its inputs, each with its own children |
| `cloner` | `layout` (below), `object` (index, Object mode's surface; none), `effectors` (indices; `[]`), `clones`: `iterate` (default), `random`; `seed`; `reset_coordinates` (true) |
| `plain_effector`, `random_effector` | `strength` (fraction); `position`, `scale` (fraction), `rotation`, `color` (each optional: off when absent); `uniform_scale` (false); `seed`. Version 7: `fields` (a field list, below; empty when absent: it works everywhere); `weight` (0; added to the clones' weights), `visibility`: `unchanged` (default), `hide`, `show`. Up to version 6: `falloff` (default Infinite): `shape` (`infinite`, `sphere`, `box`, `linear`), `size`, `soft` — read from a version 6 file as `fields` (see *Version 7 and version 6*), never written |
| `picture_effector` | Version 7: `effector` (the shared settings, as a `plain_effector`'s fields); `mapping`: `uv` (default), `flat`; `channel`: `luminance` (default), `red`, `green`, `blue`, `alpha`; `size` ([width, height] cm, Flat); `picture_color`; `texture` (by index into `textures`; none) |
| `formula_effector` | Version 7: `effector`; `formula` (the field language's text); `frequency` (1) |
| `step_effector` | Version 7: `effector`; `curve` (`linear`, `smooth`, `ease_in`, `ease_out`); `reverse` (false) |
| `time_effector` | Version 7: `effector` |
| `look_at_effector` | Version 7: `effector`; `up`: `y` (default), `z`; `reverse` (false); `target` (an object by index; none: the effector itself) |
| `spacing_effector` | Version 7: `effector`; `mode`: `push` (default), `scale`, `hide`; `radius` (cm); `iterations` (at most 100) |
| `volume_effector` | Version 7: `effector`; `outside` (false); `object` (by index) |
| `along_spline_effector` | Version 7: `effector`; `mode`: `by_index` (default), `by_value`; `start` (0), `end` (1); `align`; `spline` (by index) |
| `copy_from_effector` | Version 7: `effector`; `mode`: `placement` (default), `placement_and_color`; `offset` (clones, 0); `source` (a Cloner or Matrix by index) |
| `matrix` | Version 7: a `cloner`'s fields but `reset_coordinates` (`layout`, `object`, `effectors`, `clones`, `seed`); `show`: `axes` (default), `points`, `none`; `size` (cm) |
| `delay_effector` | Version 7: `effector`; `follow`: `mode` (`blend` default, `average`, `spring`), `strength`, `damping`, `frames` (10) |
| `trails` | Version 7: `objects` (by index), `mode`: `paths` (default), `connect`; `last_frames`, `frames`, `step`, `smooth` (false), `close` (false) |
| `fracture` | Version 7: `mode`: `connected_parts` (default), `children`, `cells`; `points`: `random` (default), `object_points`; `count`, `seed`, `gap` (0, cm), `select_inner` (true); `source` (by object index), `inner` (by material index), `effectors` |
| `text_clones` | Version 7: `text` (a `text` kind), `extrude` (an `extrude` kind; `hierarchical` unused), `pieces`: `letters` (default), `words`, `lines`, `all`; `effectors` (by index) |
| `field` | Version 7: `field` — a field (see *Version 7 and version 6*); `texture` (a Picture field's, by index into `textures`; none when absent) |
| `bend` | `size`, `strength`, `angle` (0), `keep_length` (false), `origin`: `bottom` (default), `center_c`, `center_s`, `top`; `mode` |
| `twist` | `size`, `angle`, `mode` |
| `taper`, `bulge` | `size`, `strength` (fraction), `curvature` (0), `fillet` (false), `mode` |
| `ffd` | `size`, `grid` ([x, y, z] point counts), `mode`, `lattice` (the points; default: the regular grid), `selected`, `hidden` (point ranges) |
| `spline` | a spline primitive: `spline` (its shape, below), `plane`: `xy` (default), `zy`, `xz`; `reverse` (false); `intermediate_points` (default adaptive, 5°) |
| `text` | `text`, `height`, `align`: `left` (default), `center`, `right`; `horizontal_spacing`, `vertical_spacing` (0); `plane`, `reverse`, `intermediate_points` |
| `editable_spline` | `spline_type` (`linear`, `cubic`, `akima`, `b_spline`, `bezier`), `points` (vectors), `tangents` (per point `[in, out]`; default all zero), `segments` (each `count` points, `closed`), `intermediate_points`, `selected`, `hidden` |
| `plugin` | `plugin` (the plugin's type id, e.g. `"grid4d.gear"`), `values` (below) |

A deformer's `mode` is `limited` (default), `within_box` or `unlimited`.

A Cloner's `layout` has a `mode`:

| `mode` | Fields |
|--------|--------|
| `linear` | `count`, `offset` (0), `step`: `per_step` (default), `end_point`; `position`, `rotation` ([0, 0, 0]), `scale` (per-step factors) |
| `radial` | `count`, `radius`, `plane`, `align`, `start_angle` (0), `end_angle`, `offset` (0) |
| `grid` | `count` ([x, y, z]), `step`, `size` |
| `object` | `distribution`: `vertex` (default), `polygon_center`, `surface` (version 7: scattered by area); `align`; version 7: `count` (100), `seed` (1234567) — the `surface` distribution's |
| `along_spline` | Version 7 (the spline is the Cloner's `object`): `spread`: `count` (default), `step`, `even`; `count`, `step` (cm), `offset` (0; a share of the curve), `start` (0), `end` (1), `align` |
| `honeycomb` | Version 7: `form`: `rectangle` (default), `circle`; `columns`, `rows`, `width`, `height` (cm), `direction`: `rows` (default), `columns`; `offset` (a share of a cell) |

A spline primitive's `spline` has a `shape`:

| `shape` | Fields |
|---------|--------|
| `circle` | `radius`, `ellipse` (the second radius; none), `ring` (the inner radius; none) |
| `rectangle` | `width`, `height`, `rounding` (none) |
| `arc` | `arc_type` (`arc`, `sector`, `segment`, `ring`), `radius`, `inner_radius`, `start`, `end` |
| `n_side` | `radius`, `sides`, `rounding` (none) |
| `star` | `inner_radius`, `outer_radius`, `twist`, `points` |
| `helix` | `start_radius`, `start_angle`, `end_radius`, `end_angle`, `radial_bias`, `height`, `height_bias`, `subdivision` |
| `flower` | `inner_radius`, `outer_radius`, `petals` |

`intermediate_points` has a `mode`: `none`, `natural` / `uniform` (with
`number`), `adaptive` (with `angle`), `subdivided` (with `angle` and
`max_length`).

**Component sets** (`selected`, `hidden`) hold inclusive index ranges
`[first, last]`, ascending, in up to three lists: `points`, `edges`,
`polygons`. Edges are given **by corner**: corner *c* (an index into the mesh's
corners) stands for the edge from *c* to the next corner of its face.

**Plugin values** are objects with a `name` and one of: `float`, `int`,
`bool`, `choice` (an index), `vector`, `color` — e.g.
`{"name": "Teeth", "int": 12}`. A reader that does not know the plugin must
keep the values as they are.

### Tags

Each tag has a `type`:

| `type` | Fields |
|--------|--------|
| `phong` | `angle_limit` (bool), `angle` |
| `protection` | `position`, `scale`, `rotation` (bools) |
| `target` | `target`, `up` (object indices; none), `pitch` (bool); version 10 adds `axis` (the object's axis that faces the target: `plus_x`, `minus_x`, `plus_y`, `minus_y`, `plus_z`, `minus_z`; `minus_z`) and `strength` (0 – 1; 1) |
| `ik` | Version 10: `end` (the last joint of the chain, below the tag's object), `goal`, `pole` (object indices; none), `turn_end` (the end takes the goal's rotation; true), `strength` (0 – 1; 1) |
| `constraint` | Version 10: `id` (its number among the object's Constraint tags, 0 – 7, by which keys name it; 0), `mode` (`parent`, `position`, `rotation`), `strength` (0 – 1; 1), `targets` (at most 8; none): `id` (its number in the tag, 0 – 7; 0), `object` (index; none), `weight` (0 – 1; 1), `offset_position` ([x, y, z]; 0: in the target's space for `parent`, along the world's axes for `position`), `offset_rotation` (a quaternion [x, y, z, w]; no turn). An object may carry several, each with its own `id` |
| `weights` | Version 10: `joints` (the objects that carry the mesh's points: `object` (index; absent: gone), `bind` (the X, Y and Z axes and the shift of the matrix from the mesh's space into the joint's when it was bound, [x, y, z] each), `points` (how many it carries), `locked` (painting leaves its weights alone; false)), `entry`: the number of its file `weights/<n>.bin`. On a polygon object |
| `along_path` | Version 9: `spline` (object index; none), `position`, `offset` (shares of the path's length, 1 = 100 %; 0), `tangential` (true), `axis` (`plus_x`, `minus_x`, `plus_y`, `minus_y`, `plus_z`, `minus_z`), `up` (the same; `plus_y`) |
| `material` | `material` (index into `materials`; none); version 4 adds, each left out at its default: `projection` (`uv` (default), `box`, `spherical`, `cylindrical`, `flat`, `camera`), `offset` ([u, v]; [0, 0]), `tiling` ([u, v]; [1, 1], a 0 reads as 1), `rotation` (radians; 0), `placement` (`position`, `rotation` (heading, pitch, bank in radians), `size` (full size, cm); none: fitted to the object's bounding box), `camera` (object index; none: the view's camera). An object may carry several Material tags, in order (each over the ones before) |
| `vertex_map` | Version 7: `name`; `weights` (one per point, 0 – 1; absent: none yet, every weight 0) or, made by fields, `fields` (a field list). An object may carry several |
| `clone_selection` | Version 7: `name`; `clones` (clone numbers as inclusive ranges `[first, last]`, ascending; absent: none; numbers from 10 000 on are dropped). An object may carry several; an effector's field layer `map` names one of its Cloner's |
| `dynamics` | `motion` (`dynamic`, `collider`), `bounce`, `friction`; `enabled` (true), `compound` (false), `shape`: `automatic` (default), `box`, `sphere`, `convex_hull`, `static_mesh`; `mass_mode`: `global_density` (default), `custom_density`, `custom_mass`; `density`, `mass`, `rotational_mass` (1); `linear_damping`, `angular_damping` (0); `initial_velocity` (cm/s), `initial_spin` (radians/s) ([0, 0, 0]) |

### Materials

Each entry of `materials`: `name`, `color` (the base colour), `roughness`
(0 – 1), `metallic` (0 – 1) and `emission` (linear RGB, may exceed 1) —
version 3 has only these — and, in version 4, the other channels, each left
out while it has its default:

| Field | Default | Meaning |
|-------|---------|---------|
| `specular` | 0.5 | a dielectric's reflection strength (0 – 1; 0.5 is 4 %) |
| `normal_strength` | 1 | how strongly a normal texture bends the shading (0 – 2) |
| `bump_height` | 0.1 | how high a bump texture's white lies (cm) |
| `emission_strength` | 1 | multiplies `emission` |
| `opacity` | 1 | 0 – 1; below `opacity_threshold` the surface is cut out |
| `opacity_threshold` | 0.5 | 0 – 1 |
| `transmission` | 0 | light passing through (0 – 1) |
| `ior` | 1.5 | refractive index (1 – 3) |
| `clearcoat` | 0 | a varnish over the base (0 – 1) |
| `clearcoat_roughness` | 0.03 | 0 – 1 |
| `two_sided` | false | both sides of each polygon shaded alike |
| `subsurface` | 0 | version 5: how much of the matte part scatters inside (0 – 1) |
| `subsurface_color` | none | version 5: the colour light comes back with (linear RGB, 0 – 1); none: the Base Color's |
| `subsurface_radius` | [1, 0.2, 0.1] | version 5: how far red, green and blue travel inside (cm, 0 – 1000) |
| `subsurface_scale` | 1 | version 5: multiplies the radii (0 – 1000) |
| `displace` | false | version 5: renders move the surface by the Bump picture |
| `displacement_mid` | 0.5 | version 5: the picture value that stays in place (0 – 1) |
| `displacement_level` | 3 | version 5: times each triangle is split in four (0 – 8) |
| `maps` | `{}` | the channels' textures, by channel: `base_color`, `metallic`, `roughness`, `specular`, `normal`, `bump`, `emission`, `opacity`, `transmission`, `clearcoat` |

A channel's texture: `texture` (an index into `textures`), `tiling`
([u, v] repeats; [1, 1]), `offset` ([u, v] in picture widths; [0, 0]),
`range` (the picture's 0 – 1 mapped onto [from, to]; [0, 1]), `strength`
(0 – 1, from the channel's value to the texture; 1) and `channel` (the
picture's channel a number channel reads: `red`, `green`, `blue` or `alpha`;
`red`). Values out of range are
clamped when read; a `texture` index that names no texture is ignored.

### Textures

Each entry of `textures` (version 4):

| Field | Type | Default | Meaning |
|-------|------|---------|---------|
| `name` | string | — | Its name in the Texture Manager |
| `file` | string | none | A **linked** picture: its path. A path inside the document's folder is stored **relative** to it, with `/` between folders (`maps/wood.jpg`); any other path as the system wrote it (absolute) |
| `embedded` | string | none | An **embedded** picture: the original file's name (`logo.png`); its bytes are the entry `textures/<n>.<ext>` |
| `color_space` | string | `srgb` | How its values are read: `srgb` (colour pictures) or `linear` (data maps, HDR / OpenEXR) |

Exactly one of `file` and `embedded` is present. A reader resolves a
relative `file` from the folder the `.g4d` file is in; a linked file that does
not exist is not an error (Grid4D shows the texture as missing). Pictures are
PNG, JPEG, TIFF, WebP, Radiance HDR or OpenEXR files, kept exactly as they were.

### Animation

Each track of `tracks`:

- `param`: what it animates — `position_x` … `position_z`, `rotation_h`,
  `rotation_p`, `rotation_b` (radians), `scale_x` … `scale_z`; an object
  parameter by meaning (`size_x`, `radius`, `height`, `width`, `top_radius`,
  `bottom_radius`, `inner_radius`, `outer_radius`, `ring_radius`,
  `pipe_radius`, `ellipse_radius`, `rounding_radius`, `start_radius`,
  `end_radius`, `start_angle`, `end_angle`, `twist`, `radial_bias`,
  `height_bias`, `horizontal_spacing`, `vertical_spacing`, `field_of_view`,
  `intensity`, `inner_angle`, `outer_angle`, `falloff_radius`, `offset`,
  `movement_x` … `movement_z`, `angle`, `rise`, `scaling`, `end_scale`,
  `end_rotation`, `start_growth`, `end_growth`, `strength`, `amount`,
  `curvature`; version 5: `elevation`, `azimuth`, `turbidity`,
  `picture_rotation`, `focus_distance`, `f_stop`, `blade_rotation`; version 6:
  `keep`, `path_offset`; version 9: `path_position`, on the Along Path tag; version 10: `target_strength`,
  `ik_strength` on those tags, `{"constraint_strength": id}` and
  `{"constraint_weight": [id, target's id]}`); or
  a plugin value by name, `{"plugin": "Phase"}`.
- `keys`, ascending by frame: `frame` (may be fractional), `value` (in the
  parameter's stored unit), `interpolation`: `spline` (default), `linear`,
  `step`; `tangents` (default: automatic): `left` and `right`, each
  `[frames, value change]`.

### Render settings

`width`, `height` (pixels), `lock_ratio`, `frames` (`"current"`, `"all"` or
`{"manual": {"from": …, "to": …}}`), `frame_step`, `samples`, `bounces`,
`auto_light`, `save`, `output` (a path), `alpha`, `format`: `png` (default),
`exr`; `naming`: `name0000` (default), `name_dot0000`,
`name_underscore0000`. Version 5 adds `clamp_indirect` (light after a bounce
capped) and `emissive_lights` (surfaces with Emission sampled as lights),
both `true` when absent; `motion_blur` and `segments`; `passes` (the render
passes, an array of `alpha`, `depth`, `normal`, `position`, `albedo`,
`emission`, `background`, `diffuse_direct`, `diffuse_indirect`,
`specular_direct`, `specular_indirect`, `transmission`, `object_id`,
`material_id`, `light_groups`; none when absent) and `png_passes`
(`beauty_only`, the default, or `one_file_per_pass`); `adaptive` (false when
absent), `min_samples` (16) and `noise_threshold` (a number, 0.01; kept to
thousandths, 0.001 – 0.5); `denoise` (`off`, the default, `final`,
`final_and_view`) and `denoise_strength` (percent, 100 when absent);
`region` (the render region as [left, top, right, bottom] fractions of the
picture, kept to ten-thousandths; none when absent) and `region_final`
(false when absent); `displacement_budget` (millions of triangles, 1 – 100;
20 when absent).

### Takes

`takes`: `takes` (each: `name`, `camera` (object index; none), `render`
(`{"settings": …}`; none), `objects` — its overrides), `active` (the active
take's index; none: Main), `render` (the take Render Settings use; none: the
active one), `main_values` (Main's values of what the active take
overrides), `main_render`.

The document's objects hold **the active take's** values. An override lists
an `object` (index) and any of: `transform` (`[position, rotation_hpb,
scale]`), `visibility` (`[editor, render, enabled]`), `parameters` (a whole
`kind`), `tags`, `display_color`.

## `meshes/<n>.bin`

A polygon mesh with *P* points, *F* faces and *C* corners (from the matching
entry of `meshes`), all little-endian, one after the other:

| Part | Size | Content |
|------|------|---------|
| points | *P* × 12 bytes | `x, y, z` as `f32` |
| face sizes | *F* × 4 bytes | the number of corners of each face, `u32` (at least 3) |
| corners | *C* × 4 bytes | each corner's point index, `u32`, face after face |
| UVs | *C* × 8 bytes, when `uvs` | each corner's `u, v` as `f32` |

The face sizes add up to *C*; faces are counter-clockwise seen from outside
and never visit the same point twice. The entry's length must be exactly the
total.

## `simulation.bin`

The poses of `simulation_cache`: for each of its `frames`, for each of its
`bodies` in order, seven `f32` (little-endian): the position `x, y, z` (cm)
and the rotation as a quaternion `x, y, z, w`. The entry's length is
`frames × bodies × 28` bytes exactly.

## Limits

Grid4D never trusts a size a file states before allocating: `document.json`
is read up to 256 MiB, mesh entries must have exactly the length their counts
give, `simulation.bin` is read up to 2 GiB, an embedded texture up to 1 GiB
(and its picture is decoded within 16 384 pixels a side and 1 GiB of
memory). Indices out of range, a parent index not smaller than the object's
own, mesh faces pointing past their points, and numbers that are not finite
make the file invalid.

## Version 10 and version 9

A version 9 file is read as a version 10 file with the number changed. Values
marked *new* make a version 9 file invalid. Grid4D 1.8 adds what characters need
step by step, and this table lists it as it comes.

| Where | Addition | Since |
|-------|----------|-------|
| `version` | `10` | step 22.1 |
| objects | the kind `joint` (*new*) | step 22.2 |
| objects, tags | the kind `skin` and the tag `weights` with its entry `weights/<n>.bin` (both *new*) | step 22.3 |
| tag `weights` | `joints[].locked` | step 22.4 |
| tags, tracks | the tags `ik` and `constraint`; the track parameters `target_strength`, `ik_strength`, `constraint_strength` and `constraint_weight` (all *new*) | step 22.5 |
| tag `target` | `axis`, `strength` | step 22.5 |

See the [version 10 specification](reference/app-format-v10.md).

## Version 9 and version 8

A version 8 file is read as a version 9 file with the number changed, minus
the fields this table lists. Values marked *new* make a version 8 file
invalid.

| Where | Addition | Since |
|-------|----------|-------|
| `render`, also a take's | `format`: *new* values `mp4` (AV1 video in an MP4) and `mov` (Motion JPEG in a MOV) | step 20.2 |
| `render`, also a take's | `movie_quality`: percent, 1 – 100, 75 when absent | step 20.2 |
| tags, tracks | the tag `along_path`; the track parameter `path_position` (both *new*) | step 20.4 |
| `document` | `sound`, and the entry `sound/0.<extension>` with an embedded one | step 20.5 |

See the [version 9 specification](reference/app-format-v9.md).

## Version 8 and version 7

At step 19.1 only the number in `document.json` changes. All entries,
field defaults and references retain their version 7 meaning. The v7
reader upgrades the JSON header to 8. As optional fields are added to
v8, the upgrade drops them from v7 input. New values of closed sets
remain errors in v7. Versions 3 through 6 first pass through the earlier
upgrades in sequence.

Step 19.2 adds one optional Sculpt tag per polygon object. The tag
`{"type":"sculpt","sculpt":0}` refers to `sculpt/0.bin`. Its non-negative
index is independent of the mesh index. A tag override in a take uses
the same encoding and the polygon mesh for that override.

Each entry holds exactly one local-space offset per base point, in point
order, with no header. Each offset is three little-endian IEEE 754
binary32 values (x, y, z) in centimetres. The entry length is the base
point count times 12. Readers reject missing entries, wrong lengths,
non-finite reconstructed points, duplicate tags and non-polygon hosts.
The mesh entry keeps its original positions. A missing tag means no
displacement. The v7 reader rejects the `sculpt` tag type.

Step 19.3 adds levels and layers, all optional:

| Field | Meaning | Absent |
|-------|---------|--------|
| `levels` | the Base layer's offsets on levels 1, 2, …, an entry index or `null` (all zero) each; their number is the highest level (at most 6) | no level above the base |
| `enabled` | the tag's switch | `true` |
| `edit`, `view`, `render` | the level the Sculpt tool edits, the viewport shows, renders and exports use; clamped to the highest | `0` |
| `active` | the layer strokes change (0: Base, 1: the first of `layers`, …); clamped | `0` |
| `base_enabled`, `strength` | the Base layer's switch and strength (0 – 1) | `true`, `1` |
| `layers` | the layers after Base, each `{"name", "enabled", "strength", "levels"}`; `levels` lists one entry index or `null` per level from 0 (all zero when absent or `null`); at most 31 | none |

Level 0 holds one offset per base point in object space. Level *n* + 1 is
the Catmull-Clark subdivision of level *n* (creases and hard edges kept;
the old points keep their numbers, then one point per edge, then one per
face), and its entries hold one offset per point of that level in the
point's own frame, measured on the plain subdivision of the level below
as reconstructed (its offsets applied): y along the point's normal (the
sum of its faces' Newell vectors, normalised), x along the direction to
the point that follows it in the first face using it, projected onto the
tangent plane (any tangent when that vanishes), z = x × y. A zero normal
leaves the offset in object space. A level entry's length
must be exactly its point count times 12; the counts are checked before
anything is read, and a mesh whose next level would pass 16 777 216
points cannot have it. Offsets that are not finite make the file invalid.

Step 19.5 adds an optional `masks` list shared by the tag's layers. A missing
or empty list means no protection. Otherwise the list has one entry per
level starting at 0. A null entry means all zero. An integer `n` indexes
`masks/<n>.bin` independently of the offset table. Each entry contains
exactly one little-endian binary32 value per point in level order.
Readers reject missing or truncated data, extra bytes, non-finite values
and weights outside [0, 1]. The writer omits an all-zero list.

`weights/<n>.bin` (version 10) holds the weights of a `weights` tag, joint
after joint in the order of its `joints`: for each point that joint carries
a little-endian u32 point number and a binary32 weight over 0 and up to 1.
Its length must be exactly 8 bytes for each of the `points` added up, which
is checked before anything is read. Weights outside [0, 1] make the file
invalid; point numbers the mesh does not have are dropped. Points no joint
names have the weight 0. A tag names at most 4096 joints.

Step 19.7 adds the repeatable polygon tag
`{"type":"vertex_colour","name":"Skin","entry":0}`. Each entry
`colours/<n>.bin` holds one unpremultiplied linear RGBA value per base
point in point order. Four little-endian binary32 values per point give
exactly 16 bytes. Each channel must be finite and in [0, 1]. Missing,
truncated and oversized entries are errors. A material's optional
`vertex_colour` string names the tag on the object. Absence or an empty
string disables the multiplier. The version 7 upgrade discards this
material field and rejects the new tag type.

See the [version 8 specification](reference/app-format-v8.md) for migration tests.

## Version 7 and version 6

Version 7 keeps everything about version 6 — the container, every field and
its meaning — and only adds to it. What it adds (Grid4D 1.4, Phase 18):

| Addition | Since |
|----------|-------|
| nothing yet but the version number | step 18.1 |
| the kind `field` (a field object); the effectors' `fields` (a field list) in place of `falloff` | step 18.2 |
| the kind `point_offsets` (`strength`; `offsets`, an [x, y, z] per point, cm; absent: none); the tag `vertex_map`; a field layer's `map` (a Vertex Map of the sampled object, by name); an object's `fields` (a deformer's field list); the field `type` `picture` (`projection`: `flat`, `cylindrical`, `spherical`; `extent` [width, height] cm; `tiling`, `offset` [U, V]) and a `field` object's `texture` (by index into `textures`) | step 18.3 |
| the Cloner layout `mode`s `along_spline` and `honeycomb`, the `object` layout's distribution `surface` (with `count`, `seed`); the tag `clone_selection`; the effectors' `weight` and `visibility` (an effector's field layer `map` names a Clone Selection) | step 18.4 |
| the kinds `picture_effector`, `formula_effector`, `step_effector`, `time_effector`, `look_at_effector`, `spacing_effector`, `volume_effector`, `along_spline_effector`, `copy_from_effector` | step 18.5 |
| the kinds `matrix`, `text_clones` | step 18.6 |
| the kind `fracture` | step 18.7 |
| the kinds `delay_effector`, `trails`; the modifier types `delay` (`follow`) and `decay` (`value`: the rate per second) | step 18.8 |

A version 6 file is read as a version 7 file with the version number
changed, minus any field this table lists; a `type` or other value version 7
adds to a closed set stays an error in a version 6 file, as it was for
Grid4D 1.3. One old field has a new form: a version 6 effector's `falloff`
becomes its `fields` — nothing for `infinite` (or no `falloff`), else one
layer `{ "field": { "type": <shape>, "size": <size>, "fade": <soft>,
"interpolation": "smooth" } }`, whose value is exactly the old weight. A
version 7 file that uses none of the additions and no effector with a field
list is a valid version 6 file once its `version` says `6`.

**Fields** (version 7). A *field* is an object:

| Field | Meaning |
|-------|---------|
| `type` | `linear`, `sphere`, `box`, `cylinder`, `cone`, `torus`, `radial` (shapes), `random`, `noise`, `formula` (sources) |
| `size` | a shape's extent [X, Y, Z] (cm, ≥ 0; a Radial's X is only its drawn radius); 200 each when absent |
| `fade` | a shape's fading share from the edge in (0 – 1; 0: a hard edge); 1 when absent |
| `interpolation` | a shape's fall: `linear`, `smooth` (default), `ease_in`, `ease_out` |
| `pipe` | a Torus's pipe radius (cm); 25 when absent |
| `start`, `end` | a Radial's sweep (radians about Y from +X towards −Z); 0 and 2π when absent |
| `seed` | Random's and Noise's seed |
| `noise`, `space`, `scale`, `relative`, `octaves`, `speed` | Noise: `value` or `gradient` (default); `field` (default) or `world`; one cell (cm, ≥ 0.01; 100); stretch per axis ([1, 1, 1]); 1 – 8 (3); cells per second (0) |
| `formula`, `frequency` | Formula: its text (see `docs/reference/field-sources.md`; a text that does not compile is kept and gives 0); the variable `f` (1) |
| `remap` | absent: no remapping; else `enabled`, `strength`, `invert`, `inner_offset`, `outer_offset` (0 – 1), `min`, `max`, `clamp_min`, `clamp_max`, and `steps` (2 – 100) or `curve` (up to 64 [input, output] points, inputs 0 – 1, sorted on reading) |

A *field list* is an array of layers, the first applied first. A layer has
exactly one of `object` (a field object, by index into `objects`; a layer
whose index names no object is dropped), `field` (a field of the list's own,
placed at its owner's origin), `map` (a Vertex Map's name: the deformed
object's map of that name, 1 everywhere without one) or `modifier` (`type`: `solid` with `value`,
`clamp` with `min` and `max`, `remap` with `remap`, `quantize` with `steps`,
`invert`); and `blend` (`normal` when absent, `add`, `subtract`, `multiply`,
`max`, `min`, `screen`, `overlay`), `opacity` (0 – 1; 1 when absent) and
`enabled` (true when absent). A layer with none or two of the four is
dropped.

## Version 6 and version 5

Version 6 keeps everything about version 5 — the container, every field and
its meaning — and only adds to it. What it adds (Grid4D 1.3, Phase 17):

| Addition | Since |
|----------|-------|
| nothing yet but the version number | step 17.1 |
| the kind `boolean` (`mode`, `merge_faces`, `select_cut_edges`, `weld`) | step 17.3 |
| the kinds `symmetry`, `instance` (its `reference` by index) and `join` | step 17.4 |
| the kinds `spline_boolean` (`mode`, `plane`) and `reduce` (`keep`, `keep_borders`, `keep_seams`, `together`); the track parameter `keep` | step 17.5 |
| the `polygon` kind's `creases` (groups `{ "edges": ranges by corner, "percent": 1 – 100 }`) and `hard` (`edges` ranges); the `phong` tag's `weighted` (false when absent); the `boolean` kind's `hard_cut_edges` (false), the `reduce` kind's `keep_hard` (true) | step 17.8 |
| the kinds `wrap` (`shape`, `width`, `height`, `radius`, `start`, `end`, `strength`), `follow_spline` (`spline` by index in `objects`, `axis`, `fit`, `offset`, `strength`), `displace` (`source`, `texture` by index in `textures`, `mapping`, `noise_scale`, `octaves`, `seed`, `height`, `mid`, `direction`, `strength`), `project_to_surface` (`target` by index in `objects`, `mode`, `offset`, `strength`), `smooth` (`iterations`, `keep_volume`, `keep_borders`, `strength`) and `explode` (`strength`, `distance`, `variation`, `spin`, `end_size`, `seed`); the track parameter `path_offset` | step 17.9 |

A version 5 file is read as a version 6 file with the version number
changed, minus any field this table lists; a `type` or other value version 6
adds to a closed set stays an error in a version 5 file, as it was for
Grid4D 1.2. A version 6 file that uses none of the additions is a valid
version 5 file once its `version` says `5`.

## Version 5 and version 4

Version 5 keeps everything about version 4 — the container, every field and
its meaning — and only adds to it. What it adds (Grid4D 1.2, Phase 16):

| Addition | Since |
|----------|-------|
| the render settings' `clamp_indirect` and `emissive_lights` (bools, `true` when absent; also in takes' own and Main's render settings) | step 16.2 |
| the `light` kind's `light_type` value `area`, and its `area` object (`shape`: `rectangle`, `disc`, `sphere`, `tube`; `size`: [x, y] cm; `visible`, `two_sided`: bools, false when absent) | step 16.2 |
| the kinds `sky` and `environment`, and the track parameters `elevation`, `azimuth`, `turbidity`, `picture_rotation` | step 16.3 |
| the `light` kind's `linking` (`mode`, `objects`) and `group`; `group` on `sky` and `environment` | step 16.4 |
| the `camera` kind's `lens`; the render settings' `motion_blur` (false when absent) and `segments` (3 when absent); the track parameters `focus_distance`, `f_stop`, `blade_rotation` | step 16.5 |
| the render settings' `passes` (none when absent) and `png_passes` (`beauty_only` when absent) | step 16.6 |
| the render settings' `adaptive` (false when absent), `min_samples` (16), `noise_threshold` (0.01), `denoise` (`off`) and `denoise_strength` (100) | step 16.7 |
| the render settings' `region` (none when absent) and `region_final` (false) | step 16.8 |
| the materials' `subsurface`, `subsurface_color`, `subsurface_radius`, `subsurface_scale`, `displace`, `displacement_mid`, `displacement_level`; the render settings' `displacement_budget` (millions of triangles, 20 when absent) | step 16.10 |

A version 4 file is therefore read as a version 5 file with the version
number changed, minus any field this table lists (version 4 readers ignore
unknown fields, so such a field in a version 4 file means nothing). A new
`type` or other value version 5 adds to a closed set (a kind of object, a
light type) stays an error in a version 4 file, as it was for Grid4D 1.1. A
version 5 file that uses none of the additions is a valid version 4 file
once its `version` says `4`.

## Version 4 and version 3

Version 4 keeps everything about version 3 — the container, every field and
its meaning — and only adds to it. What it adds:

| Addition | Since |
|----------|-------|
| `document.textures` and the entries `textures/<n>.<ext>` | Grid4D 1.1 development (step 15.3) |
| the materials' channels beyond colour, roughness, metallic and emission, and `maps` | Grid4D 1.1 development (step 15.4) |
| a Material tag's `projection`, `offset`, `tiling`, `rotation`, `placement` and `camera` (on objects and in takes' overrides) | Grid4D 1.1 development (step 15.4) |
| a polygon object's `seams` (on objects and in takes' overrides) | Grid4D 1.1 development (step 15.7b) |
| a channel texture's `channel` (inside `maps`) | Grid4D 1.1 development (step 15.8) |

A version 3 file is therefore read as a version 4 file with the version
number changed, minus any field this table lists (a material's and a Material
tag's added fields and a polygon object's `seams` included) (version 3 readers ignore
unknown fields, so such a field in a version 3 file means nothing). A
version 4 file that uses none of the additions is a valid version 3 file once
its `version` says `3`.

## Versions

| Version | Container | Read by Grid4D |
|---------|-----------|----------------|
| 1, 2 | a single JSON file, `"format": "oc4d"` (from the project's former name OpenC4D; extension `.oc4d`) | yes, converted when opened |
| 3 | the zip archive above, `"format": "grid4d"`; Grid4D 1.0 | yes, converted when opened |
| 4 | the same archive with version 4's additions; Grid4D 1.1 (frozen) | yes, converted when opened |
| 5 | the same archive with version 5's additions; Grid4D 1.2 (frozen) | yes, converted when opened |
| 6 | the same archive with version 6's additions; Grid4D 1.3 (frozen) | yes, converted when opened |
| 7 | the same archive with version 7's additions; Grid4D 1.4 (frozen) | yes, converted when opened |
| 8 | the same archive with version 8's additions; Grid4D 1.5 (frozen) | yes, converted when opened |
| 9 | the same archive with version 9's additions; Grid4D 1.6 and 1.7 (frozen) | yes, converted when opened |
| 10 | the same archive with version 10's additions; Grid4D 1.8 (in development) | read and written |

A version grows during development only by optional fields and new types.
**From Grid4D 1.0 a released version never changes:** new data means a new
version number, written by newer Grid4Ds and converted from every older
version when opened. A Grid4D refuses files with a version newer than it
knows, with a message naming both versions (Grid4D 1.0 refuses version 4
files this way, Grid4D 1.1 version 5 files, Grid4D 1.2 version 6 files,
Grid4D 1.3 version 7 files, Grid4D 1.4 version 8 files, Grid4D 1.5
version 9 files, and Grid4D 1.6 and 1.7 version 10 files).
