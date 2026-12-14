# Bake sculpt detail

Step 19.6. Reviewed 2026-12-13 using
[Baking Sculpt Objects](https://help.maxon.net/c4d/en-us/Content/html/49938.html).

## Purpose and settings

Turn a dense surface into maps for a lighter mesh with **Bake Sculpt Maps…**
on the Sculpt tag. See [the manual](../manual.md#1114-bake-sculpt-maps).

| Control | Range | Initial value |
|---------|-------|---------------|
| Source, target | existing levels, source above target | highest, 0 |
| Maps | tangent normal, signed displacement or both | normal |
| Resolution, padding | up to 16,384 per side and 16,777,216 pixels total, non-negative padding | 2048 × 2048, 8 |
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

The normal map stores linear 16-bit RGB with +Y up. The height EXR
repeats signed centimetres in three 32-bit float channels. The grey PNG
records `Grid4D.MidLevel` (0.5) and `Grid4D.ScaleCm` (twice the search
distance) in text chunks. Decode with (sample − midpoint) × scale.
The material stores these values for rendering. The existing texture
cache converts wide samples to half floats when loading the files.

## Grid4D mapping and acceptance

A cancellable worker takes immutable meshes, uses grid4d_geom::uv tangents
and the high surface BVH, and reports progress. On success one atomic
group of SceneEdits adds textures and optionally connects Normal and Bump
with displacement on a new UV material. Connection sets the Render
level to the target. A failed or cancelled bake leaves the scene unchanged.

- [x] A flat patch gives a neutral normal and zero displacement.
- [x] A raised patch and a hollow have opposite signs in EXR and after PNG decoding.
- [x] A missing UV set or invalid level pair reports the problem before work starts.
- [x] Undo and redo include the texture links. Compare a baked render with the source.
