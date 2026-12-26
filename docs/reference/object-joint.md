# Joints and the Joint tool

> Sources (read 2026-12-26): Cinema 4D manual,
> [Joint](https://help.maxon.net/c4d/en-us/Content/html/OCAJOINT.html) with its
> [Object](https://help.maxon.net/c4d/en-us/Content/html/OCAJOINT-ID_OBJECTPROPERTIES.html)
> page, the [Joint tool](https://help.maxon.net/c4d/en-us/Content/html/TOOLCAJOINT-MDATA_MAINGROUP.html),
> the [Mirror tool](https://help.maxon.net/c4d/en-us/Content/html/TOOLCAMIRROR.html) and the
> [Character commands](https://help.maxon.net/c4d/en-us/Content/html/11493.html)
> (joints are ordinary objects of a hierarchy, bones only the drawing between
> them; Ctrl+click places joints; an axis points along the bone; mirroring
> copies one side to the other). Written in our own words.
>
> Covers implementation-plan step **22.2** (decision D74).

## Purpose

Build the skeleton of a figure: points where it bends, connected in a tree.
A skin ([deformer-skin.md](deformer-skin.md)) then follows them.

## Parameters

### Joint (an object)

| Name | Type / range | Default | Effect |
|------|--------------|---------|--------|
| Bone | Filled, Line, None | Filled | How the bones from this joint to the joints below it are drawn. With None only the joint itself is seen |
| Thickness | Automatic or a length | Automatic | How thick a Filled bone is drawn. Automatic: a tenth of its length |

The colour is the object's display colour. Position, Rotation and Scale work and
animate as on any object.

### Joint tool

| Name | Type / range | Default | Effect |
|------|--------------|---------|--------|
| Place in the Middle | bool | on | A click on a mesh puts the joint half-way through it, where the bone of a limb belongs. Off: on the surface |
| Align | bool | on | Turns each joint towards the next one while a chain is drawn or a joint dragged (see *Alignment*) |
| Move Children | bool | off | Off: dragging a joint leaves the joints below it where they are. On: they come along |

## Behaviour

### The object

- A joint is an object like a Null. Children, keys, tags, layers, takes, copying
  and undo work the same.
- **Bones** are drawn from a joint to each joint directly below it. A Null in
  between is passed through: the bone goes on to the next joint down. A joint
  without joints below it is an **end joint** and shows only its ball.
- Bones and joints are seen **through** meshes, because they lie inside them. They
  are drawn in the viewport only: never in a render, the Render View or an export's
  meshes.
- A click on a joint or its bone selects the joint. In the view a joint in front of
  a mesh, or inside it, is chosen before the mesh.
- **Filter ▸ Joint** hides them in a view.
- A joint that is hidden (its dot, a layer) draws nothing, and still moves its skin.
  A joint without its check mark, or below an object without one, still has its
  place too: switching a skin off is the Skin's own check mark.

### The Joint tool

- **Character ▸ Joint Tool**. No shortcut until one is checked against the
  published list.
- **Ctrl+click** places a joint:
  - over a mesh, in the middle between where the ray enters and where it leaves
    it (*Place in the Middle*), or on its surface;
  - else on the plane that faces the view and goes through the last joint; for the
    first joint, on the grid's plane.
  It becomes the child of the selected joint, or a new root, and is then selected,
  so the next Ctrl+click goes on with the chain. Hidden meshes are not hit.
- **Ctrl+click on a joint** selects it: the next one goes on from there, which is how a
  branch begins. No joint is put on top of another.
- **Ctrl+click on a bone**, near its middle line, puts a joint in the middle of the chain
  there: the joint below it becomes its child and stays where it is.
- While Ctrl is held, a line from the selected joint to the cursor shows the bone a click
  would make.
- **Drag a joint** to move it over the plane facing the view; snapping works as in the
  Move tool. *Move Children* decides about what is below. With *Align*, the joints that
  pointed along their bones still do. Esc brings the joint back.
- **Click** a joint to select it, **click** empty space to select none: the next
  Ctrl+click begins a new skeleton.
- Every click or drag is one undo step.
- New joints are called `Joint`, `Joint.1`, … as other objects.

### Alignment

A joint's **Z axis points along its bone**. Then *P* bends a limb and *B* twists it,
whichever way the limb lies.

- While a chain is drawn (*Align*), a joint turns to its new child. The joint and its
  other children keep their places. X is chosen across the plane the chain bends in,
  so that a knee or an elbow bends with one number; a straight chain takes the turn
  that changes the joint above it least. An end joint has its parent's rotation.
- With several children the first joint in the Object Manager is the one a joint
  points to. A branch drawn later does not turn it.
- Joints turned by hand, and those above them, are not turned by drawing or dragging.
- **Character ▸ Align Joints** does this to the selected joints and all below them.
  Joints keep their places. A skin bound to them does not change its shape (from
  step 22.3 on). Joints with rotation keys are left as they are, and so are joints with
  keyed objects directly below them; a message says how many. Turning them would break
  the animation. Protected joints and those a Target or Along Path tag turns stay too.

### Mirroring

**Character ▸ Mirror Joints…** copies the selected joints and what is below them to
the other side.

| Name | Type / range | Default | Effect |
|------|--------------|---------|--------|
| Plane | X, Y, Z | X | The axis that turns over |
| Across | Parent, World | Parent | The mirror goes through the parent's origin along the parent's axes, or through the world's |
| Find / Replace | text | `Left` / `Right` | Replaced in the copies' names, either way round. Names without it are numbered as usual |

- The copies come next to the originals, under the same parent, in one undo step.
- They are built so that the **same bend gives the mirrored pose**: P has the same
  value on both sides; H and B have the opposite sign.
- Keys, tags and other objects below the joints are copied too; keys are turned over
  with the axes. Links between copied objects point to the copies. Other objects come to
  the mirrored place with their own shape unchanged.
- When the mirror is askew to the parent's axes (*World*, below a turned parent), the
  numbers of a keyed joint mix: its copy gets a key in position and rotation wherever the
  original had one.
- A joint lying on the mirror is copied like the others: select the leg, not the spine.

### Edge cases

- Two joints in the same place: no bone is drawn, and Align leaves the first one's
  rotation.
- Scaled joints are allowed. Bones are drawn between places, so scale does not
  thicken them.
- A Ctrl+click that hits a mesh once (an open surface) places the joint on it.

## Grid4D mapping

| Piece | Where |
|-------|-------|
| `ObjectKind::Joint(Joint { bone, thickness })`, a tag of its own | `grid4d-scene` (`node.rs`, `joint.rs`) |
| Alignment, mirrored places, the middle of a mesh along a ray | pure functions in `grid4d_geom::joints` |
| The shown joints, each with its place and the joint above it | `EvaluatedScene::joints` (`grid4d-eval`, `skeleton.rs`), a reused buffer; no mesh, no pick shape |
| Bones' shapes, picking on the screen, the middle of a mesh | `grid4d_render::{BoneShape, pick_joint, place_in_mesh}` |
| Placing, inserting, moving, aligning, mirroring as edits | `ui/src/skeleton.rs` |
| `Tool::Joint`, its page, bones painted over the view | `viewport/joint_tool.rs`, `panels/attributes.rs` |
| Align, Mirror | `EditorCommand`s through `commit`; menu *Character*, `panels/mirror_joints.rs` |
| Filter | `FilterItem::Joint` |
| File | `.g4d` v10: kind `joint` |

Different from the source on purpose: which child a bone goes to is not a setting; IK
is not built while joints are drawn (that is step 22.5's tag); joints are mirrored by a
command, not with a tool to drag.

## Acceptance criteria

- [x] Three Ctrl+clicks along a cylinder give a chain in its axis, each joint the child
      of the one before, in three undo steps.
- [x] A joint put into a bone leaves every other joint in its place.
- [x] After Align every joint's Z points to its first child joint, no joint has moved,
      and undo restores the exact rotations.
- [x] Turning a mirrored elbow by the same P gives the mirrored place of the hand.
- [x] Bones are seen through a mesh, chosen before it, hidden by the Filter, and in no
      render.
- [x] Joints survive save and reload; a version 9 file that names one is refused.
- [x] 200 joints playing over a mesh allocate nothing per frame.
