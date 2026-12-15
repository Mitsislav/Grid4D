# Paint vertex colours

Step 19.7. Reviewed 2026-12-13 using
[Paint](https://help.maxon.net/c4d/en-us/Content/html/TOOLCAPAINT.html)
and the [Vertex Color tag API](https://developers.maxon.net/docs/cpp/2027_0_0/page_manual_vertexcolortag.html).
Grid4D uses the name Vertex Colour and stores one value per point.

## Controls and behaviour

| Control | Grid4D default | Result |
|---------|----------------|--------|
| Target | selected Vertex Colour tag | named linear RGBA array on the base mesh |
| Colour | opaque white | colour picker converted to linear channels |
| Mode | Mix | combine through brush strength |
| Material vertex_colour | empty | optionally multiply Base Color by a named tag |

Use Paint on a polygon object. If no colour tag exists, the first edit
creates one filled with opaque white. With several tags, select the one
to edit. Show the active colours directly. Painting operates on level 0.
Bake a finer level to an object to paint its points.

Use the [stroke settings](sculpt-brushes.md) including pressure, stamp,
symmetry and falloff. Mix approaches the chosen colour. Add, Multiply,
Lighten and Darken blend toward the sum, product, maximum or minimum
per channel. Erase reduces alpha. Smooth reads neighbours before the dab.
Fill applies the colour to the selection, or the whole object if empty.

## Grid4D mapping and acceptance

Use chunked RGBA arrays. Carry data with the point origins of `Rebuilt`.
Points with no origin start white. A missing named
tag leaves Base Color unchanged. The viewport fetches colours by vertex
index from a storage buffer and the tracer interpolates at each hit.
Exchange point colours with glTF COLOR_0 and OBJ vertex colour extensions.

Both renderers multiply the textured base colour by a blend from white
to the interpolated RGB, using interpolated alpha as the blend weight.
The [manual](../manual.md#1115-paint-vertex-colours) covers tag selection
and the choice of a single layer for exchange.

- [x] Two tags can differ. Painting one leaves the other unchanged.
- [x] A shared point has the same colour at every UV seam corner.
- [x] Undo of a first stroke removes its new tag. Redo and reload agree.
- [x] Viewport and render agree on a coloured triangle. Check glTF RGBA
      and OBJ RGB round trips without requiring an extra vertex attribute.
