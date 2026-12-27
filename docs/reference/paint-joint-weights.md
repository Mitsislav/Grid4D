# Painting the weights of joints

> Sources (read 2026-12-27): Cinema 4D manual,
> [Weight tool](https://help.maxon.net/c4d/r21/us/html/TOOLCAWEIGHT.html) with its
> [Symmetry](https://help.maxon.net/c4d/r21/us/html/TOOLCAWEIGHT-ID_CA_WEIGHT_TOOL_SYMMETRY_GROUP.html) page, and the
> Weight Manager's
> [Commands](https://help.maxon.net/c4d/r21/us/html/OWEIGHTMGR-ID_CA_WEIGHT_MGR_FUNCTION_GROUP.html) and
> [Joints](https://help.maxon.net/c4d/r21/us/html/OWEIGHTMGR-ID_CA_WEIGHT_MGR_JOINT_GROUP.html)
> (a brush adds to one joint and takes the same from the others so that a point's
> total stays at 100 %; joints can be locked; weights are mirrored from one side to the other;
> small ones are set to zero). Written in our own words.
>
> Covers implementation-plan step **22.4** (decision D75, risk R21). Builds on
> [deformer-skin.md](deformer-skin.md) and the brush of
> [paint-weights.md](paint-weights.md) and [sculpt-brushes.md](sculpt-brushes.md).

## Purpose

Correct by hand what the automatic weights got wrong: paint how much a joint moves
each point, see the mesh bend at once, and keep both sides of a figure the same.

## Parameters

### The Paint tool on a Weights tag

The tool paints joints while a Weights tag is selected, or when *Joint Weights* is
chosen in its options and the object has the tag.

| Name | Type / range | Default | Effect |
|------|--------------|---------|--------|
| Joints | the tag's list | the first one | A click chooses the joint to paint. The padlock beside a name locks its weights; Ctrl+click locks or frees all the others |
| Show | This Joint, All Joints | This Joint | *This Joint*: its weights on the ramp from blue (0 %) to yellow (100 %). *All Joints*: every joint in the colour of its row, mixed by the weights |
| Mode | Add, Subtract, Replace, Smooth | Add | What a dab does to the chosen joint's weight |
| Weight | 0 – 100 % | 100 % | How much is added or taken at full influence, or the weight Replace leads to |
| Fill | button | | The mode once, at full strength, on the selected points, or on all when none is selected |

Everything else (Radius, Strength, Falloff, Mirror X / Y / Z, Stamp, pressure) is the
brush's own.

### Mirror Weights… (Character menu, and the tag's page)

| Name | Type / range | Default | Effect |
|------|--------------|---------|--------|
| Plane | X, Y, Z | X | The axis of the mesh that turns over |
| From | +, − | + | The side that stays; the other one is made like it |

The dialog says how many joints have a partner on the other side, how many lie on the
plane and how many have none.

### Clear Small Weights… (Character menu, and the tag's page)

| Name | Type / range | Default | Effect |
|------|--------------|---------|--------|
| Below | 0 – 50 % | 1 % | Weights under this are set to 0 |
| Joints per Point | 1 – 8 | 8 | Only the largest weights of a point stay |

## Behaviour

### The total stays at 100 %

- When the chosen joint gains at a point, the point's other joints lose, each in
  proportion to what it has; when it loses, they gain in the same way.
- **Locked** joints never change, whichever joint is painted. The chosen joint can take at
  most what they leave. A locked joint itself cannot be painted.
- Where nobody else could take what a joint loses, it stays at what it has: paint the other
  joint there instead.
- A point that no joint moved yet belongs wholly to the first joint painted on it.
- **Smooth** draws all unlocked joints of a point towards the mean of its neighbours
  together, whichever is chosen: the total stays 100 % by itself.

### Painting

- The brush works on the mesh **as it is shown**, so weights are best painted with the
  joint bent: the mesh follows during the stroke. The surface under the brush is the one
  of the moment of pressing, so a point cannot run away from it.
- Shift smooths, Ctrl swaps Add and Subtract, Esc takes the stroke back. A stroke is one
  undo step.
- A **right click** on the mesh lists the joints that move the point under the cursor, with
  their weights: a choice there is the joint to paint.
- The bones are drawn over the mesh, the chosen joint's in the highlight colour; with *All
  Joints* each in its own colour.
- A double click on the Weights tag's icon in the Object Manager takes up the tool.
- While a Subdivision Surface rounds the mesh, the mesh itself is not shown and cannot be
  painted: switch the generator off (`Q`) for that time.

### Both sides

- **Mirror X / Y / Z** paint the other side too, for the joint's **partner**. Places are
  compared in the mesh's own, unbent shape, so both sides may be posed differently.
- The partner is the joint whose place at binding lies nearest to the mirrored place of
  the chosen one, within 2 % of the mesh's size, each joint being the partner of one
  only. A joint on the plane is its own partner. Names do not matter.
- A joint without a partner is painted on one side only.
- A point belongs to the point nearest to its mirrored place, if that is no further away
  than the edges there are long: a bag on one hip takes nothing from the other one.
- The brush stops at the plane, as when sculpting: the other side gets the image, not the
  brush's far half.
- **Mirror Weights…** makes one side like the other in one step, by the same partners.
  Where the two sides have different polygons, weights are mixed from the corners of the
  polygon that lies there. Points on the plane get the mean of both. Shares of joints
  without a partner are left out; a point that would lose everything keeps what it had.
- The modelling tool **Mirror** gives the copied points the weights of their originals, for
  the partners across the tool's plane; copies made by **Array** keep the originals'
  weights.

### Clear Small Weights

- What a point keeps is raised to 100 % again, locked joints apart. The largest weight of a
  point always stays.

### Which objects

- Polygon objects with a Weights tag, neither locked nor with hidden polygons.
- *Mirror Weights…* and *Clear Small Weights…* need a selected mesh with the tag.
- *Calculate…* finds all weights again, those of locked joints too; the locks stay.

### Speed

- A dab reads and writes the points under the brush only, whatever the number of joints;
  the weights stay in shared pieces (D54), so an undo step costs what the stroke touched.
- Target on the reference laptop: a stroke on 50 000 polygons with 60 joints, the mesh
  bending with it, at 60 frames a second.

## Grid4D mapping

| Piece | Where |
|-------|-------|
| Shares of a point given, smoothed, limited; partners and images across a plane; the commands | `grid4d_geom::skin_paint` |
| The dab | `grid4d_geom::sculpt::Surface::paint_shares` |
| `Influence::locked` | `grid4d-scene` (`skin.rs`); `.g4d` v10, `weights` joints' `locked` |
| The target of the Paint tool, strokes, Fill | `ui/src/painting.rs`: `PaintKind::Joints`, `Layer::Joints` |
| Colours in the view | `grid4d_render::PaintPreview::Shares` |
| Mirror Weights, Clear Small Weights | `EditorCommand::{MirrorWeights, ClearSmallWeights, FillJointWeights}`; `panels/weights.rs` |
| Copied points | `grid4d_geom::ops::Rebuilt::copies` |

## Acceptance criteria

- [x] After any sequence of strokes, fills, mirrors and clearings every point that has
      weights has a total of 100 % and no weight is negative.
- [x] Locked joints keep their weights exactly through all of them.
- [x] Adding 30 % to a joint takes 30 % from the others in proportion.
- [x] A symmetric figure painted with Mirror X stays symmetric, also when one arm is bent.
- [x] Mirror Weights makes a one-sided painting symmetric; done twice it changes nothing more.
- [x] Two meshes with different polygons on the two sides get mixed weights without gaps.
- [x] A bent mesh follows the stroke while it is painted. Esc restores weights and shape;
      undo and redo are exact.
- [x] The tag with a locked joint survives save and reload.
- [x] Mirroring half a bound figure binds the new half to the other side's joints.
- [x] The speed above, measured: 10 – 12 ms a frame ([numbers](../performance.md#painting-weights-step-224)).
