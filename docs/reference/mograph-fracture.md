# Fracture

> Sources (read 2026-11-29, Cinema 4D 2027 manual): the *Fracture Object*
> page (children, or a child's disconnected parts, treated as clones for
> effectors; made editable into its pieces). The reference keeps cutting
> into cells as a separate object whose page was not read for this spec;
> Grid4D's Fracture does both, the cells by our own method (D51) on the
> exact Boolean. Written in our own words — no copied text or images.
>
> Covers implementation-plan step **18.7**.

## Purpose

Turn objects into **pieces** that are clones: so effectors can push the
pieces of a wall apart and Dynamics can let them fall. Pieces are either
what the objects already are (children, or the separate parts of a mesh),
or **Voronoi cells** cut from them — a shatter.

## Parameters

| Name | Type / range | Default *(ours)* | Effect |
|------|--------------|------------------|--------|
| Mode | Children, Connected Parts, Cells | Connected Parts | What a piece is |
| Points | Random, Object's Points | Random | Cells: where the cells' centres come from |
| Count | 1 – 2 000 | 20 | Random: how many centres, inside the children's bounds |
| Seed | 0 – 9 999 999 | 1 234 567 | Random: another set of centres |
| Source | an object | none | Object's Points: its points (in world space) are the centres |
| Inner Material | a material | none | The faces made inside (Cells) get this material instead of the piece's |
| Select Inner Faces | on / off | on | Inner faces are kept as a polygon selection on Make Editable |
| Gap *(ours)* | cm | 0 | Cells shrunk towards their centre by this much (visible cracks) |
| Effectors | a list | empty | As a Cloner's |

## Behaviour

- **Children:** every child (with its subtree) is one piece, its pivot its
  bounds' centre *(18.7: not the child's origin)*.
- **Connected Parts:** each child's mesh is split into the parts no edge
  joins (by its topology); each part's pivot is its bounds' centre.
- **Cells:** each centre's Voronoi cell (the points nearer to it than to any
  other) is a convex solid; each child's closed mesh is intersected with
  each cell by the exact Boolean (D39), so every piece is closed and its
  inner faces are known (the faces that came from the cell). Open meshes
  are cut too but their pieces are open *(said in the object's note)*.
  Cells that meet nothing make no piece. UVs survive on the outer faces;
  inner faces get a box projection *(ours)*. Each child is cut on its own
  (a cell meeting two children makes two pieces). Centres from a Source
  object are its points (a polygon object's or a primitive's), at most
  2 000.
- **Caching:** pieces are rebuilt only when the children's meshes, the
  centres or the settings change; effectors change only placements
  *(18.7: the cut runs in the update that needs it — R9's fallback while
  dragging and the "Fracturing…" status wait)*.
- **Inner faces** are drawn as a second part of each piece's clone, with the
  Inner Material's colour and surface (its pictures wait: the part carries
  no material layers).
- **As clones:** effectors, field lists, Clone Selections, colours and
  visibility as for a Cloner's clones; the children are hidden.
- **Dynamics:** a Dynamics tag on the Fracture makes each piece a body
  (`BodyKey::Clone`), its shape its piece's mesh (convex hull for cells).
- **Make Editable / Current State:** a Null of one polygon object per
  piece (at its effected placement), the inner faces after the outer ones
  and selected with Select Inner Faces *(18.7: the Inner Material is not
  given to them there — a material tag covers a whole object)*.

## Grid4D mapping

- `grid4d_geom::fracture`: `connected_parts(mesh)` (faces sharing a point
  together), `random_centres`, `voronoi_cells(centres, min, max, gap)`
  (convex meshes by clipping a box with each bisector), `cut(mesh, cell)`
  through `boolean::boolean(.., Intersect, ..)` with the face origins
  splitting outer and inner faces (`Piece`), `volume`, `compact`.
- Scene: `ObjectKind::Fracture { fracture: Fracture { mode, points, count,
  seed, gap, select_inner }, source, inner, effectors }` in `GENERATORS`
  (its children are its inputs).
- Eval: `generator::gather_fracture` (children apart) and
  `merged_operands`; `fracture.rs::pieces`; cached with the Text Clones'
  pieces under `PieceKey::Fracture(settings, inputs, centres)`; instances
  owned by it (outer part, then inner part with the inner template); the
  children hidden through `pending_cages`. Dynamics: clone bodies.
- `.g4d` v7 kind `fracture` (source and effectors by object index, inner
  by material index; refused in v6).

## Acceptance criteria

- [x] Connected Parts of a mesh of three separate cubes gives three pieces
      (`connected_parts_split_separate_cubes`,
      `a_fracture_makes_its_childrens_parts_and_cells_clones`).
- [x] Cells: 100 cells of a closed slab give closed pieces whose volumes
      add up to the slab's (within 0.01 %); the same seed, the same pieces.
- [x] Inner faces get the Inner Material's colour and surface in the
      viewport and renders (pictures wait).
- [ ] A Sphere field on a Plain effector pushes pieces outwards (the shared
      effector code; tested with a Plain effector); with Dynamics they fall
      as clone bodies (not tested end to end yet).
- [x] The cut never panics on garbage meshes (`garbage_never_panics`; the
      Boolean's own fuzzing covers the cut).
