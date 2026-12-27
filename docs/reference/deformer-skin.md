# Skin: the Weights tag, the Skin deformer and automatic weights

> Sources (read 2026-12-26): Cinema 4D manual,
> [Skin](https://help.maxon.net/c4d/en-us/Content/html/OCASKIN.html) with its
> [Object](https://help.maxon.net/c4d/en-us/Content/html/OCASKIN-ID_OBJECTPROPERTIES.html) page and the
> [Weight tag](https://help.maxon.net/c4d/en-us/Content/html/TCAWEIGHT-ID_TAGPROPERTIES.html)
> (a deformer moves the points, a tag on the mesh holds joints, weights and the pose of
> binding; linear or spherical blending); Khronos,
> [glTF 2.0, skins](https://registry.khronos.org/glTF/specs/2.0/glTF-2.0.html#skins)
> (inverse bind matrices; the skinned node's own transform is not used). Methods:
> I. Baran and J. Popović, *Automatic Rigging and Animation of 3D Characters*, 2007 (weights as
> heat); L. Kavan and others, *Geometric Skinning with Approximate Dual Quaternion
> Blending*, 2008. Written in our own words, implemented from the mathematics.
>
> Covers implementation-plan step **22.3** (decisions D75, D76, D84). Painting weights:
> [paint-joint-weights.md](paint-joint-weights.md).

## Purpose

Make one mesh bend with a skeleton: choose the mesh and its joints, bind, and pose.

## Parameters

### Bind to Joints… (Character menu)

| Name | Type / range | Default | Effect |
|------|--------------|---------|--------|
| Weights | Automatic, Nearest Bone, None | Automatic | How the weights are found. *Nearest Bone* gives every point to one joint (stiff parts, robots). *None* only lists the joints |
| Joints per Point | 1 – 8 | 4 | At most this many joints move a point; the smallest weights are dropped and the rest raised to 100 % |

### Weights (a tag on the mesh)

| Name | Type / range | Default | Effect |
|------|--------------|---------|--------|
| Joints | list of objects | the bound ones | What moves the mesh: name, how many points each moves, a colour, a lock. Selecting a row is choosing the joint to paint |
| Set Bind Pose | button | | The present places of the joints become the ones the mesh was bound in. The mesh shows its own shape again |
| Go to Bind Pose | button | | Puts the joints back where they were at binding (at the present frame, like any edit) |
| Calculate… | button | | Finds the weights again, with the choices above |

### Skin (a deformer)

| Name | Type / range | Default | Effect |
|------|--------------|---------|--------|
| Method | Linear, Volume | Linear | *Linear* mixes the joints' places: as in games and glTF. *Volume* mixes their turns: a twisted arm stays round |

A field list limits the Skin like every deformer
([field-basics.md](field-basics.md)).

## Behaviour

### Binding

- Select one or more meshes and at least one joint, then **Character ▸ Bind to
  Joints…**. A selected joint brings the joints below it.
- Each mesh gets a Weights tag, or keeps its own with the joints and weights replaced,
  and a Skin as its last child if none reaches it. One undo step.
- Primitives are made editable first, in the same step.
- Any object can be bound, not only joints: then its origin counts as the bone.
- Nothing moves when binding: the pose of that moment is the bind pose.

### Where a point goes

- For every joint the tag keeps the matrix from the mesh's space into the joint's at the
  time of binding. A point is carried by each of its joints as if it were fixed to
  it, and the results are mixed by weight.
- The place depends on the **joints alone**. When the mesh object is moved by itself,
  its surface stays with the skeleton; when both are moved together (inside one Null, or
  when the mesh is below a joint) everything moves once, not twice. This is the rule of
  glTF.
- A point's weights are used as shares of their sum. A point **without weights** stays
  with the mesh object.
- **Linear** mixes the matrices. A joint twisted by 180° pinches the limb.
- **Volume** mixes turns and shifts as dual quaternions, each turned to the side of the
  point's heaviest joint, so it takes the shorter way. Scales are mixed linearly before
  them. A sharp bend bulges a little on the outside.
- With a **missing joint** (deleted) its weights count as if they were not there. Undoing
  the deletion brings them back. The tag shows the row as missing.
- Normals come from the bent mesh, as with other deformers.

### In the order of deformers

- The Skin works like every deformer: it reaches its parent and what is below it, and of
  those the polygon objects with a Weights tag. Others are not touched.
- Deformers above it in the Object Manager act first (a face's shapes), those below it
  after it (Smooth).
- Under a Subdivision Surface the cage bends and is then rounded: the usual way for a
  figure.
- Weights belong to the mesh's own points. A deformer that changes how many there are
  (Explode) must come after the Skin.
- Points mode on a skinned mesh edits its own, unbent shape.

### Automatic weights

1. A **bone** runs from a joint to each joint directly below it and belongs to the upper
   one. End joints have none and get no weight, unless the joint is the only one.
2. For every point: the nearest bone that can be reached without leaving the mesh, and
   its distance *d*.
3. Every joint's weight spreads over the surface like heat: held at 100 % near the
   points its bones are nearest to, the more firmly the nearer they are (1 / *d*²), and
   passed on between neighbouring points by the shape of the polygons between them.
   One sparse system of equations per joint, solved by conjugate gradients. At every
   point the weights add up to 100 % by themselves.
4. Weights under 1 % and those over *Joints per Point* are dropped, the rest raised to
   100 %.

- Loose parts (eyes, teeth, buttons) are solved each by itself. A part from which no
  bone can be reached takes the nearest bones by distance.
- Points in the same place that are not connected get the same weights, so an open seam
  does not tear.
- Nothing random: the same mesh and joints always give the same weights.

### Modelling a bound mesh

- Weights follow the points through every modelling tool as Vertex Maps do: a new point
  takes its neighbours' weights, mixed.
- Mirrored and arrayed copies take their originals' weights, mirrored ones for the joints
  of the other side ([paint-joint-weights.md](paint-joint-weights.md)).

### Speed

- A mesh that only moved keeps its triangles and buffers on the graphics card; positions
  and normals are written anew (D84).
- Target on the reference laptop: 50 000 polygons and 60 joints at 60 frames a second,
  automatic weights for them in under 3 s without stopping the window.
- Playing allocates nothing per frame.

## Grid4D mapping

| Piece | Where |
|-------|-------|
| Mixing by joints, both methods; a compact table of influences per point | `grid4d_geom::skin` |
| Bones, reaching without leaving the mesh, the heat system, dropping and raising | `grid4d_geom::skin_weights` (the existing `Bvh`, threads of the standard library) |
| `Tag::Weights(Weights { influences: Vec<Influence { object, bind, weights: Chunked<f32> }> })`, one per object | `grid4d-scene` (`skin.rs`) |
| `ObjectKind::Skin(Skin { method })`, in `ObjectKindTag::DEFORMERS` | `grid4d-scene`; `grid4d-eval` (`deform.rs`): the link carries the joints' matrices, so the cache is rebuilt when one moves |
| Moved meshes on the card | `grid4d-render` (`gpu.rs`): same topology, new positions |
| Bind, Set / Go to Bind Pose, Calculate | `EditorCommand`s; weights are found on a worker thread and committed as one step |
| Carrying weights | `modeling::rebuilt_data` |
| File | `.g4d` v10: tag `weights` with an entry per tag, kind `skin` |

## Acceptance criteria

- [x] Binding changes no point, whatever the places, turns and scales of mesh and joints.
- [x] A cylinder with two bones bends at the joint; its ends are as stiff as their bones.
- [x] Moving mesh and skeleton together moves every point by the same matrix; moving the
      mesh alone changes nothing in the world.
- [x] Twisted by 90°, a cylinder keeps its radius within 1 % with Volume; Linear loses what
      the mathematics says.
- [x] Automatic weights add up to 100 % at every point, are never negative, and are
      mirrored on a mirrored mesh with mirrored joints.
- [x] Two parallel tubes close together, a bone in each: neither takes weight from the
      other's bone.
- [x] Meshes with holes, loose parts and no polygons give weights or a message, never an
      endless loop.
- [x] Point Offsets above the Skin bend with it (a Morph too, once 22.6 brings it); a
      Smooth below it acts on the bent shape; a Subdivision Surface rounds the bent cage.
- [x] Extrude, Loop Cut and Weld on a bound mesh keep it bound; undo restores the weights.
- [x] The final render, on both devices, shows the shape of the viewport.
- [x] The tag and the deformer survive save and reload; a version 9 file that names them is
      refused; merging a document keeps the links.
- [x] The speeds above, measured.
