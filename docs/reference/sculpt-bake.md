# Bake sculpt detail

Step 19.6. Reviewed 2026-12-13 using
[Baking Sculpt Objects](https://help.maxon.net/c4d/en-us/Content/html/49938.html).

## Purpose and settings

Turn a dense surface into maps for a lighter mesh. Proposed Grid4D defaults
for Bake on the Sculpt tag follow.

| Control | Range | Initial value |
|---------|-------|---------------|
| Source, target | existing levels, source above target | highest, 0 |
| Maps | tangent normal, signed displacement or both | normal |
| Resolution, padding | positive pixel dimensions, non-negative pixels | 2048 × 2048, 8 |
| Search distance | positive cm | 10 |
| Displacement | float EXR or 16-bit PNG with neutral midpoint | EXR |
| Destination, connect material | linked or embedded, switch | embedded, off |

## Behaviour

Require target UVs and a higher source level. Rasterize the target UV
triangles and cast in both directions along the interpolated normal.
Choose the nearest hit within range. Encode its normal in the same tangent
frame as the renderer and its signed distance along the target normal.
Store the midpoint and scale needed to decode PNG. Report misses and leave
neutral texels there. Extend valid edge colours into unoccupied padding
around islands to prevent sampling seams.

## Grid4D mapping and acceptance

A cancellable worker takes immutable meshes, uses grid4d_geom::uv tangents
and the high surface BVH, and reports progress. On success a single
SceneEdit adds textures and optionally connects Normal and Bump with
displacement. A failed or cancelled bake leaves the scene unchanged.

- [ ] A flat patch gives a neutral normal and zero displacement.
- [ ] A raised patch and a hollow have opposite signs in EXR and after PNG decoding.
- [ ] A missing UV set or invalid level pair reports the problem before work starts.
- [ ] Undo and redo include the texture links. Compare a baked render with the source.
