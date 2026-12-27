# Tag: IK

> Sources (read 2026-12-27): Cinema 4D manual,
> [IK tag](https://help.maxon.net/c4d/s22/us/html/TCAIK-ID_TAGPROPERTIES.html)
> with its [Advanced](https://help.maxon.net/c4d/en-us/Content/html/TCAIK-ID_CA_IK_TAG_SOLVER_GROUP.html)
> page (a tag on a chain's first joint; the last joint as its end, an object as
> its goal, a pole that says where the chain bends, a strength); Blender manual,
> [Inverse Kinematics constraint](https://docs.blender.org/manual/en/latest/animation/constraints/tracking/ik_solver.html)
> (target, pole target, chain length, influence); A. Aristidou and J. Lasenby,
> [FABRIK](https://www.andreasaristidou.com/FABRIK), Graphical Models 73 (2011)
> (reaching forward and backward along a chain, by places alone). Written in
> our own words.
>
> Covers implementation-plan step **22.5** (decisions D77, D78).

## Purpose

Say where the foot or the hand should be, and have the joints above it bend so
that it gets there: feet that stay on the floor while the hips move, a hand on
a door handle.

## Parameters

| Name | Type / range | Default | Effect |
|------|--------------|---------|--------|
| End | an object below the tag's | none | The last joint of the chain. The chain is every object from the tag's down to it |
| Goal | an object | none | Where the end should be. Any object: usually a Null, which is moved and keyed |
| Pole | an object | none | What the knee points to. Without one the chain bends the way it is bent already |
| Turn End | bool | on | The end takes the goal's rotation: a foot stays flat on the floor. Off: it keeps its turn against the bone above it |
| Strength | 0 – 100 % | 100 % | From the joints' own rotations to the goal. Animatable, with a key button |

## Behaviour

- **The document keeps the pose.** The joints' own rotations stay as they are; the
  tag's work is only seen in the view, in renders and in exports. Removing the
  tag, or Strength 0 %, shows the joints' own pose again.
- **Out of reach:** the chain stretches out towards the goal; bones never get
  longer. A goal nearer than the chain can fold (one bone longer than all the
  others together) is come to as near as possible.
- **Two bones** (thigh and shin, upper arm and forearm) are worked out exactly.
  **Longer chains** (a tail, a tentacle) keep the shape of their own pose: every
  bend is made stronger or weaker by the same share, so a slightly curved chain
  stays an even curve. **One bone** points at the goal.
- **A straight chain** says nothing about where to bend. With a pole it bends
  there; without one it bends about the first joint's X axis, the axis *Align*
  lays across the bend.
- **The pole** turns the chain about the line from its start to the goal; it
  never moves the end. A pole on that line changes nothing.
- **Strength** between: every joint turns that share of the way (the shorter way
  round) from its own rotation, so the end is on a curve between the two places,
  not on a straight line.
- **Scale** stays each joint's own. A joint without size (scale 0) keeps its turn.
- **Tags on the joints of the chain:** on the first one, Along Path and Constraint
  act before IK, Target after. On the ones below everything acts after the chain
  is bent.
- **A tag on another joint of the same chain** is a chain of its own, worked out
  after the one above it.
- **Does nothing, and the tag's page says why:** no goal; no end, or one that is
  not below the tag's object; a goal or pole that moves with the chain itself
  (inside it) or waits for it in a circle.
- **Skins, deformers and generators** see the joints as they are shown, and so do
  weights painted on a posed mesh.
- **Hidden** joints, goals and poles work like shown ones.
- **Rotate** is not offered for a joint a chain bends (its rotation is not its own
  any more), as with Protection. **Move** on a joint still changes its place, and
  so the length of the bone above it.
- **Viewport:** while the chain's first joint, its end, goal or pole is selected, a
  dashed line shows the way from the end to the goal (when they are apart) and from
  the knee to the pole.
- **Character ▸ Add IK:** with the first joint of a chain and its last one selected
  (or only the first: the chain goes down to the end of its first branch) it adds
  the tag, a Null on the end as goal and one in front of the middle joint as pole.
  Nothing moves. One undo step. Null names: the end's name with "Goal" and "Pole".
- **Mirror Joints** copies the goals and poles of the chains it mirrors too, when they
  are Nulls; any other object they are is shared by both sides.
- **In the views** a goal or pole that is a Null, which shows nothing else, has a
  handle — corners round the goal, a diamond at the pole — to click and to drag a
  selection frame over. They come with the Filter's joints.
- **Export and Current State to Object** write the joints as they are shown. glTF
  gets a key per frame for a joint a chain bends.
- **Simulation** acts last, on what the tags show; a chain whose goal is a simulated
  body goes to where the body is without the simulation.

Limits per joint, a preferred angle and chains that share goals are *later* (D78).

## Grid4D mapping

| Piece | Where |
|-------|-------|
| The turns of a chain's joints | `grid4d_geom::ik` (`Chain`, `reach`) |
| `Tag::Ik(Ik)`, `Param::IkStrength` | `grid4d-scene` (`pose.rs`, `tag.rs`, `anim.rs`) |
| Where everything is, before the walk | `grid4d_eval::Poses` (`poses.rs`) |
| Page, icon, Tags menu, Add IK | `panels/pose_tags.rs`, `icons.rs`, `skeleton.rs` |
| Handles and lines of goals and poles | `viewport/ik_handles.rs` |
| File | `.g4d` v10: tag type `ik`, track parameter `ik_strength` |

## Acceptance criteria

- [x] Feet stay on their goals (within 0.01 cm) while the hips go down; knees point
      to their poles; bones keep their lengths.
- [x] Out of reach, too near, straight chains and chains of one bone give a pose,
      never a number that is not finite.
- [x] A skin follows the chain in the viewport, in renders and in an export.
- [x] Goals inside the chain are reported, and nothing hangs or moves.
- [x] Strength is keyed like any parameter; undo restores every step.
- [x] Add IK changes nothing that is shown.
- [x] Playing a scene with IK allocates nothing per frame.
