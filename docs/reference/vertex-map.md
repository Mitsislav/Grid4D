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
| Name | text | "Vertex Map" | How deformers' Vertex Map layers name it (a new one is unique on the object: `Vertex Map.1`, …) |
| Mode | Stored, Fields | Stored | Where the weights come from |
| Fields | a field list | empty | Fields mode: the weights (sampled at the object's points, in the world, at the frame) |

*(18.3b: Use Fields Once and Show — the weights drawn on the points — wait
for Phase 19's painting, which draws weights anyway.)*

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
- **Deformers** use a map through a **Vertex Map layer** of their field
  list (18.3b: a layer rather than a separate link, so a map blends with
  fields — multiplied by a Sphere field, say): the layer names a map, and
  for each object the deformer bends, that object's map of the name gives
  the layer's value per point (a missing map: 1). Each point moves
  `rest + (deformed − rest) × value`. The Explode deformer, which splits the
  mesh, works fully.
- **Generators** drop maps (their results are new meshes); a deformer
  under a generator's input weights the input by the input's maps.
- **Undo:** creating, deleting, editing weights, switching mode, and every
  command are single undo steps.

## Grid4D mapping

- Scene: `Tag::VertexMap(VertexMap { name, source: MapSource::Stored(Option<Arc<[f32]>>)
  | MapSource::Fields(FieldList) })`, `TagKind::repeats`; stored weights
  carried by `modeling::rebuilt_data` through the rebuilt mesh's point
  origins (new points 0); `modeling::{MapOp, apply_map}`,
  `EditorCommand::VertexMapCommand`.
- Geom: `LayerSource::Map(name)`; `ResolvedSource::{Weights, List}`.
- Eval: a deformer's resolved list notes its map layers
  (`Weighting::maps`); `deform::chain` fills them from each object's tags
  (`Weighting::with_maps`: stored weights shared, a field-made map as a
  nested list in the object's space).
- `.g4d` v7: the tag `vertex_map` (`weights` as a JSON array — 18.3b keeps
  them in `document.json`; a binary entry can come before 1.4 freezes the
  format — or `fields`), the layer's `map`.

## Acceptance criteria

- [x] A Bend restricted to a map bends only the weighted points; a missing
      map acts as all 1 (`a_vertex_map_layer_weights_a_deformer_per_point`).
- [x] Rebuilding operations keep each surviving point's weight
      (`vertex_maps_follow_their_points_and_their_commands`, Delete; the
      others share `rebuilt_data`); append-only tools (Extrude, Bevel) keep
      the indices, their new points read 0.
- [ ] A field-made map follows a moving Sphere field (resolved per chain;
      no steady-frame case yet).
- [x] Select by Weight selects exactly the points at or above the threshold.
- [x] Saved and reopened, stored weights are bit-identical (golden v7).
