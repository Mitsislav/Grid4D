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

- **Children:** every child (with its subtree) is one piece, its pivot the
  child's origin.
- **Connected Parts:** each child's mesh is split into the parts no edge
  joins (by its topology); each part's pivot is its bounds' centre.
- **Cells:** each centre's Voronoi cell (the points nearer to it than to any
  other) is a convex solid; each child's closed mesh is intersected with
  each cell by the exact Boolean (D39), so every piece is closed and its
  inner faces are known (the faces that came from the cell). Open meshes
  are cut too but their pieces are open *(said in the object's note)*.
  Cells that meet nothing make no piece. UVs survive on the outer faces;
  inner faces get a box projection *(ours)*.
- **Caching:** pieces are rebuilt only when the children's meshes, the
  centres or the settings change (a cut of 100 cells of a 10 000-triangle
  slab is slow: shown with R9's fallback while dragging, and the status
  bar says "Fracturing…"); effectors change only placements.
- **As clones:** effectors, field lists, Clone Selections, colours and
  visibility as for a Cloner's clones; the children are hidden.
- **Dynamics:** a Dynamics tag on the Fracture makes each piece a body
  (`BodyKey::Clone`), its shape its piece's mesh (convex hull for cells).
- **Make Editable / Current State:** a Null of one polygon object per
  piece (at its effected placement), the inner faces with the Inner
  Material's tag and a selection.

## Grid4D mapping

- `grid4d_geom::fracture`: `connected_parts(mesh, &Topology)`, `voronoi_cells
  (centres, bounds)` (convex `PolyMesh`es by plane clipping), `cut(mesh,
  cells, options)` through `boolean::boolean(.., Intersect, ..)` with face
  origins marking inner faces.
- Scene: `ObjectKind::Fracture(Fracture)` in `GENERATORS`; eval caches the
  pieces per inputs key (like Reduce's orders), instances owned by it.
- `.g4d` v7 kind `fracture` (refused in v6).

## Acceptance criteria

- [ ] Connected Parts of a mesh of three separate cubes gives three pieces.
- [ ] Cells: 100 cells of a closed slab give closed pieces whose volumes
      add up to the slab's (within 0.01 %); the same seed, the same pieces.
- [ ] Inner faces get the Inner Material in the viewport and renders.
- [ ] A Sphere field on a Plain effector pushes pieces outwards; with
      Dynamics they fall and collide; scrubbing gives the cache's frames.
- [ ] The cut never panics on garbage meshes (the Boolean's fuzzing covers
      the cut; a fracture case is added to the corpus).
