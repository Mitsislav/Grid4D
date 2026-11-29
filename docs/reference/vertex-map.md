# The Vertex Map tag

> Sources (read 2026-11-29, Cinema 4D 2027 manual): the *Vertex Map Tag*
> page (a weight from 0 to 1 per point, painted or made by fields, limiting
> where deformers and other features act) and the *Field* overview (fields
> giving vertex maps their weights; selections and vertex maps turned into
> each other). Written in our own words — no copied text or images. Options
> the page does not describe are ours and marked.
>
> Covers implementation-plan step **18.3**; decision D50. Painting comes
> with Phase 19, skin weights with Phase 20.

## Purpose

Keep a **weight per point** of a polygon object — 0 to 1 — so a deformer
(or a deformer's strength, or later a brush or a skin) acts only where the
weight says. A map is either **stored** (numbers saved with the object) or
**made by a field list** (computed every frame from fields, so it follows
moving fields).

## Parameters

| Name | Type / range | Default | Effect |
|------|--------------|---------|--------|
| Name | text | "Vertex Map" | How deformers and menus refer to it (unique on the object: `Vertex Map.1`, …) |
| Mode | Stored, Fields | Stored | Where the weights come from |
| Fields | a field list | empty | Fields mode: the weights (sampled at the object's points in world space, at the frame) |
| Use Fields Once *(ours)* | button | — | Fields mode → Stored: keeps the current weights as numbers (one undo step) |
| Show | on / off | off | Colours the object's points by the weight (the soft-selection ramp) while the tag is selected |

## Behaviour

- **Creating:** Tags ▸ Vertex Map on a polygon object. Made while points are
  selected, a stored map gets 1 on them and 0 elsewhere *(ours)*; with
  soft selection on, the soft weights.
- **Stored weights** live beside the mesh, like selections: when points are
  added, removed or merged by a modelling tool the weights travel with them
  (new points take the weight of the point they came from, or the mean of
  the points merged; points made in the middle of a face 0 *(ours)*). A map
  whose length no longer matches the mesh is padded with 0 or cut.
- **Commands** (Mesh ▸ Vertex Map *(ours)*): **Select by Weight** (points
  whose weight is at least a threshold, default 50 %, become the point
  selection), **From Selection** (selected points 1, others 0, into the
  selected map), **Invert**, **Clear** (all 0). Each one undo step.
- **Deformers** gain a **Vertex Map** link (by the tag's name on the object
  being deformed): each point's deformation is scaled by its weight, after
  the deformer's own field list (`point = rest + (deformed − rest) × field
  × weight`). A missing map acts as all 1. The Smooth, Displace and Explode
  deformers' strengths are weighted the same way.
- **Generators** pass maps through where points survive unchanged
  (Subdivision Surface interpolates them like UVs *(ours)*; others drop
  them).
- **Undo:** creating, deleting, editing weights, switching mode, and every
  command are single undo steps.

## Grid4D mapping

- Scene: `Tag::VertexMap(VertexMap { name, source: Weights::Stored(Arc<[f32]>)
  | Weights::Fields(FieldList), show })`; stored weights carried through
  `grid4d_geom::ops::Rebuilt::carry` (`modeling::rebuilt_data`) like hidden
  flags and seams.
- Eval: `EvaluatedScene::vertex_map(node, name)` — field-made maps sampled
  per frame into a cached buffer (rebuilt only when the mesh, its placement
  or a field moves); deformers read it through the chain (`Link::apply`
  takes the weights).
- `.g4d` v7: the tag `vertex_map` (stored weights as a binary entry
  `weights/<n>.bin`, little-endian f32; field lists as JSON).

## Acceptance criteria

- [ ] A Bend restricted to a map bends only the weighted points, partly
      where the weight is partial; a missing map acts as all 1.
- [ ] Extrude, Bevel, Delete, Melt and Weld keep each surviving point's
      weight (property test against the carried selection).
- [ ] A field-made map follows a moving Sphere field; its weights cost
      nothing on idle frames (the steady-frame test).
- [ ] Select by Weight selects exactly the points at or above the threshold.
- [ ] Saved and reopened, stored weights are bit-identical.
