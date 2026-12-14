# Sculpt brushes and strokes

Steps 19.2 and 19.4. Reviewed 2026-12-13 against the Sculpt section of
[Keyboard Shortcuts](https://help.maxon.net/c4d/2026/en-us/Content/html/Shortcuts.html)
and [Brush interaction](https://help.maxon.net/c4d/2024/en-us/Content/html/49929.html).
Grid4D uses descriptive names throughout (R2, R8), including Draw for
raising a surface, Clay for building it up and Crease for cutting a fold.

## Settings

Suggested Grid4D starting values for the Brushes pane and Tool attributes.

| Control | Range or unit | Default |
|---------|---------------|---------|
| Brush | table below | Draw |
| Radius | positive pixels or world cm | 50 px |
| Strength | 0–100% | 50% |
| Spacing | positive share of radius | 20% |
| Falloff | soft selection curves or custom | Smooth |
| Stamp | grey picture rotated with travel | none |
| Lazy stroke, Accumulate | switches | off, on |
| Pressure affects strength, radius | independent switches | on, off |

## Stroke

Show radius and falloff at the surface hit. Place one dab at press, then
space dabs by distance travelled, carrying unused distance across events.
A miss breaks the path. Lazy mode filters motion before spacing.
Multiply falloff by stamp brightness and unmasked share. Use normalized
touch force for pressure, full strength when absent. A zero pressure
sample has no effect when strength follows pressure.

| Brush | Action |
|-------|--------|
| Draw, Inflate | Move along the area's normal or each point's own normal respectively |
| Clay, Layer | Build toward a plane or limit height relative to stroke start |
| Smooth | Smooth over edge neighbours using the Taubin passes |
| Flatten, Fill, Scrape | Approach the local plane from both sides, below only or above only |
| Pinch, Crease | Pull toward the centre, adding depth for a fold |
| Grab | Move the points caught at press by the pointer displacement |
| Erase | Reduce offsets on the active layer toward zero |
| Mask | Paint protection as described in [Masks](sculpt-masks-symmetry.md) |

Ctrl inverts a directional effect. Shift temporarily smooths with Smooth's
settings and takes precedence over inversion. On Mask, Shift softens the mask.
Restore the selected brush on release. Presets live in Preferences.

## Windows pressure check (R13)

The pinned winit 0.30.13 Windows backend reads pen pressure from
GetPointerPenInfo and maps readings from 1 through 1024 to a fraction
of 1024. Its legacy WM_TOUCH path has no pressure. egui-winit 0.37.0
forwards touch force. A pointer event alone cannot establish that a
tablet reports pressure. These details were checked in the workspace's
locked dependencies on 2026-12-13.

Run `cargo run --example pen_pressure` on Windows. Use only a pen and
draw from a light touch to firm pressure, then release. Record the tablet,
driver, sample counts and range. Check that the range changes with pressure
and includes intermediate values. A constant 1 or a missing value cannot
confirm pressure support. Reset and drag with a mouse. The contact count
should stay at zero. The probe ignores synthetic pointer events and pen-up
samples. Run `cargo test --example pen_pressure` for the synthetic check.

Hardware verification remains open. No pen was detected on the test machine.

## Grid4D mapping and acceptance

grid4d_geom::sculpt computes dabs. The editor session refits affected BVH
branches and updates nearby normals. The renderer writes changed pages.
On release CommitLive records one change and hands over the mesh and GPU
buffers. Esc discards the entire stroke, including any provisional tag.

- [x] Splitting a straight motion into more input events preserves dab locations.
- [x] Ctrl reverses Draw and Shift smooths without changing the preset.
- [x] Grab keeps the original set.
- [x] Erase leaves other layers unchanged (19.4).
- [x] A stamp rotates with travel and multiplies the custom falloff.
- [x] Lazy filtering precedes spacing. Non-accumulating strokes reset on release.
- [x] The Sculpt layout exposes the palette. Saving and loading presets
      leaves document bytes unchanged.
- [x] Undo and redo restore exact values. A warm dab allocates nothing.
      See the [performance budget](../performance.md).
