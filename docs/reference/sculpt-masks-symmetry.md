# Masks and symmetry

Step 19.5. Reviewed 2026-12-13 using
[Mask](https://help.maxon.net/c4d/2026/en-us/Content/html/TOOLSCULPTBRUSHMASK.html)
and [Symmetry](https://help.maxon.net/c4d/en-us/Content/html/Symmetry.html).

## Controls and behaviour

| Control | Grid4D default | Result |
|---------|----------------|--------|
| Mask | 0 at every point | 0 is free and 1 is fully protected |
| Mirror X, Y, Z | all off | reflect across the corresponding local coordinate planes |
| Front faces only | off | ignore points whose normals face away from the viewer |

The Sculpt tag holds one mask per level shared across layers. Darken protected
areas. Mask strokes bypass protection so that Ctrl can remove it. Shift
blurs it. Invert replaces m by 1 − m and Clear sets all values to zero.
Grow and Shrink take the largest and smallest value in the point's closed
one-ring. Blur averages that neighbourhood. Sharpen increases contrast.
Read a complete previous pass before writing a new one.

Carry existing point values down by index. Going up, keep old values and
average the source endpoints or face points for each new point. Import
a point selection as zeros and ones or take weights from a Vertex Map.
Export to a new or existing stored Vertex Map. Mask to Selection includes
points at or above 50%. Transfer through level 0 for base data.

Reflect the centre and normal across every combination of enabled planes
in object space and query each neighbourhood independently. This also
works on an uneven mesh. Apply coincident copies only once at a seam.
Paint shares the same reflection and facing rules.

## Grid4D mapping and acceptance

Use chunked scalar arrays and the brush engine. Mask commands and transfers
are undoable SceneEdits. A complete mirrored stroke has one undo entry.

- [x] Full protection stops Draw. Half protection halves a dab's contribution.
- [x] An edge with endpoint masks 0 and 1 gains a midpoint at 0.5.
- [x] X and Y produce four off-axis centres and one at the origin.
- [x] Blur is independent of point order. Esc, undo and redo restore the mask.
