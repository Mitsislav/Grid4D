# Sculpt tag, levels and layers

Steps 19.2–19.3. Behaviour references reviewed 2026-12-13 in the
[Sculpt menu](https://help.maxon.net/c4d/2026/en-us/Content/html/49928.html),
[Sculpt tag](https://help.maxon.net/c4d/2026/en-us/Content/html/TSCULPTTAG.html)
and [SculptObject API](https://developers.maxon.net/docs/py/2026_1_0/modules/c4d.modules/sculpting/SculptObject/index.html).
Defaults and limits below are Grid4D design choices.

## Purpose

Shape a silhouette on a coarse mesh and preserve finer work when the
silhouette changes. The tag belongs to one editable polygon object.

| Control | Range | Initial value |
|---------|-------|---------------|
| Enabled | switch | on |
| Edit, View, Render | integers from 0 to the highest level, at most 6 | 0 each |
| Active layer | one of the object's named layers | Base |
| Layer enabled, strength | switch, animatable 0–100% | on, 100% |

## Behaviour

- Start Sculpt on an editable mesh. The first effective stroke creates the
  tag and its permanent Base layer in the same undo step. An empty stroke
  leaves the document alone. Each new layer starts with zero offsets.
- Subdivide adds one Catmull-Clark level respecting creases and hard
  edges. Old point indices survive. Reject a seventh subdivision or a
  size overflow before changing the tag. Remove Highest Level discards
  its detail and clamps all three level choices. Level 0 always remains.
- At each level sum enabled layers' offsets weighted by strength. At
  level 0 use the object's mesh as the reference. At finer levels use
  frames derived from the reconstructed coarser surface after subdivision.
  A collapsed tangent needs a stable fallback. Editing the lower level
  carries finer detail with the surface.
- Moving base points is allowed. Refuse changes to connectivity or point
  numbering while the tag is there (switched on or off: its offsets are
  numbered by the points) and explain how to bake or remove it.
  Apply to Base folds level 0 into the mesh and clears the applied offsets.
  Bake Level to Object makes ordinary editable geometry at the chosen level.
- Sculpt shows Edit. Other viewport tools show View. Rendering, export,
  Make Editable and Current State use Render. Component editing addresses
  the object's own points. Disabling the tag shows the original mesh.

## Grid4D mapping and acceptance

Store changes through SceneEdit. Share topology in grid4d_geom::multires
and cache evaluated geometry by object, base revision, sculpt revision and
level, accounting for animated strengths. Feed it to generators and deformers.

- [x] Lower a level, turn the surface and return. A ridge follows the turn.
- [x] Fading one layer leaves the others intact. Save and reopen at 50%.
- [x] A refused cut leaves history unchanged. Undo and redo of a bake
      restore exactly the same topology, offsets and level choices.

Layer strengths remain unanimated. A later step will add them as object
parameters. The 19.4 review fixed hard-edge cache invalidation and
propagated the Render level to nested generator inputs during export
and Make Editable.
