# Tag: Constraint

> Sources (read 2026-12-27): Cinema 4D manual,
> [Constraint tag](https://help.maxon.net/c4d/en-us/Content/html/TCACONSTRAINT.html) with
> its [Parent](https://help.maxon.net/c4d/en-us/Content/html/TCACONSTRAINT-ID_CA_CONSTRAINT_TAG_PARENT_GROUP.html)
> and [PSR](https://help.maxon.net/us/html/TCACONSTRAINT-ID_CA_CONSTRAINT_TAG_PSR_GROUP.html)
> pages (an object follows one or more targets with weights and an overall
> strength; it can keep its place when a target is added). Written in our own
> words.
>
> Covers implementation-plan step **22.5** (decisions D77, D79).

## Purpose

Have an object follow others without being inside them: a cup in a hand that is
put on a table later, a camera carried by a car, a ball between two hands.

## Parameters

| Name | Type / range | Default | Effect |
|------|--------------|---------|--------|
| Follow | Like a Child, Position, Rotation | Like a Child | *Like a Child*: place and turn, as if the object were inside the target. *Position*: only its place, at a fixed distance along the world's axes. *Rotation*: only its turn |
| Strength | 0 – 100 % | 100 % | From the object's own place to the targets'. Animatable, with a key button |
| Targets | up to 8 rows: an object, a weight (0 – 100 %) | one empty row | What it follows. Several share it by their weights. Every weight is animatable |

An object can carry up to 8 Constraint tags; they act in the order of their icons.

## Behaviour

- **Choosing a target changes nothing that is shown:** the object keeps its place,
  and from then on moves with the target. **Snap to Target** (a button per row)
  puts it right on the target, turned like it. **Keep in Place** makes where it is
  now the distance it keeps.
- **Changing Follow** leaves what the tag still decides as it is: from *Like a Child*
  to *Position* the object stays where it is and shows its own turn again.
- **Size** is never taken from a target: it stays the object's own. Like a child the
  distance grows with a target that is scaled, as it would for a child.
- **Weights** are shares: two targets with 100 % each count the same as with 50 %
  each. Only when all are 0 % the object is where its keys put it. How far the
  object goes at all is Strength.
- **From one hand to the other:** key one weight from 100 % to 0 % and the other
  the other way. Where both hands meet nothing jumps.
- **Rotations** of several targets are blended the shorter way round.
- **The document keeps the object's own place**, seen again without the tag or at
  Strength 0 %.
- **Children** follow the object.
- **Does nothing, and the tag's page says why:** a target that is the object
  itself or inside it, and targets that follow each other in a circle. A missing
  target is left out.
- **A target at 0 %** is not waited for: two objects can carry each other in turn,
  as long as the weights never do so in the same frame.
- **Order on an object:** Along Path, Constraint, IK, Target. A Constraint's place
  wins over a path's; a Target tag still turns what a Constraint carries.
- **Hidden targets** count.
- **Move** (Like a Child, Position) and **Rotate** (Like a Child, Rotation) are not offered for
  an object a Constraint decides, as with Protection. The Coordinates keep showing
  its own values.
- **Deleting a row** deletes the keys of its weight; deleting the tag deletes all
  its keys.
- **Mirror Joints and Merge** keep the links: a mirrored joint follows the mirrored
  target if that was copied too, else the original.
- **Export and Current State to Object** write the object where it is shown.
- **Simulation** acts last; a Collider Body that follows something pushes what it
  meets. A target that is a simulated body is followed where it would be without
  the simulation.

The reference's Aim is the Target tag; Up Vector, Clamp, Spring and Mirror are
*later* (Phase 24's nodes).

## Grid4D mapping

| Piece | Where |
|-------|-------|
| `Tag::Constraint(Constraint)`, `ConstraintTarget::{keep, snap, place, turn}` | `grid4d-scene` (`pose.rs`) |
| `Param::{ConstraintStrength(tag), ConstraintWeight(tag, target)}`: by the numbers tags and rows keep for life, so that removing one does not hand its keys to the next | `anim.rs` |
| Following | `grid4d_eval::Poses` |
| Page | `panels/pose_tags.rs` |
| File | `.g4d` v10: tag type `constraint`, parameters `constraint_strength`, `constraint_weight` |

## Acceptance criteria

- [x] Choosing a target and changing Follow leave the object where it is; moving the
      target carries it like a child, along (Position) or round (Rotation).
- [x] An object passes from one target to another by keyed weights without a jump.
- [x] The place in the Object Manager does not matter; long rows of followers come
      out right; circles are reported and do nothing.
- [x] A posed joint can be a target, and an IK goal can follow something.
- [x] Tags, rows and keys survive save and reload, copies, undo; files of version 9
      that name them are refused.
