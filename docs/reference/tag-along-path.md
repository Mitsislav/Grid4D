# Tag: Along Path

> Sources (read 2026-12-22): Cinema 4D manual,
> [Align to Spline tag](https://help.maxon.net/c4d/en-us/Content/html/TALIGNTOSPLINE-ID_TAGPROPERTIES.html)
> (a spline, a position in percent that may leave 0 – 100 %, Tangential with an
> axis, a second spline as a rail, a segment); Blender manual,
> [Follow Path constraint](https://docs.blender.org/manual/en/latest/animation/constraints/relationship/follow_path.html)
> (an offset along the curve, a forward axis and an up axis that must differ).
> Written in our own words.
>
> Covers implementation-plan step **20.4** (decision D62).

## Purpose

Put an object on a spline and move it along by animating one number: a camera on
rails, a car on a road, a light circling a product. The spline can be edited or
moved at any time; the object stays on it.

## Parameters

| Name | Type / range | Default | Effect |
|------|--------------|---------|--------|
| Spline | an object or none | none | The path: a spline primitive, an editable spline, a Text or a Spline Boolean. Its first segment is used |
| Position | percent, any value | 0 % | Where on the path, as a share of its length: 0 % its start, 100 % its end. Animatable, with a key button |
| Offset | percent, any value | 0 % | Added to Position. Objects that share the same Position keys keep their distance by it |
| Tangential | bool | on | Turns the object along the path. Off: it keeps its own rotation |
| Axis | ±X, ±Y, ±Z | +Z; −Z on a camera or light | The object's own axis that points forward along the path (with Tangential) |
| Up | ±X, ±Y, ±Z | +Y | The world direction the object's top leans towards (with Tangential) |

The rail spline and the choice of a segment are *later*.

## Behaviour

- **Place:** the object's origin is put on the path. Its own position is not
  changed in the document: removing the tag, or its spline, puts it back.
- **Speed:** Position is a share of the length, so linear Position keys give a
  constant speed whatever the spacing of the spline's points.
- **Beyond the ends:** on a closed path Position goes round (125 % is the same
  place as 25 %, and −25 % as 75 %), so keys from 0 % to 300 % make three laps.
  On an open path the object stops at the end.
- **Tangential:** the direction along the path turns smoothly between the
  sampled points of a curve, so a camera does not turn in steps. Corners of more
  than 45° stay corners. The object's top is its Y axis; with Axis ±Y it is Z.
- **Up along the path:** where the path runs exactly along Up no direction is
  "up" and another world axis is used. A path that passes through such a
  place (a looping) turns the object over there: choose an Up the path never
  runs along, such as the axis the looping turns about.
- **Scale** stays the object's own.
- **Children** follow the object.
- **With other tags:** a [Constraint](tag-constraint.md) acts after the path, then
  [IK](tag-ik.md), then Target: the path decides where a camera is, its Target
  tag where it looks.
- **Order:** the path is read where it is shown. A spline may be animated, ride
  another path or follow something, wherever it is in the Object Manager
  (since 22.5; before, only things above it were seen).
- **Ignored:** a missing spline, an object without a curve, a path of no length,
  and a spline that moves with the object itself (inside it, or in a circle of
  tags): the tag's page says so.
- **A hidden spline** still works as a path. Deformers do not bend it.
- **Trails** are no path: they are drawn from where objects have been, after
  everything has its place. *Make Editable* turns them into a spline that is one.
- **Layers:** with a layer's Animation off, Position has its unanimated value.
- **Viewport:** the Move gizmo is not offered for an object on a path (nor
  Rotate with Tangential), as with a Protection tag; navigating through a
  camera on a path does not move it, and only turns it with Tangential off.
  Gizmos of objects inside it work where they are shown.
- **Keys:** Position's key button is in the tag's page. The parameter is called
  "Path Position" in the F-Curve editor and the Dope Sheet. Autokeying and
  temporary values work as for any other parameter. Deleting the tag deletes
  the track.
- **Current State to Object and export** write the object where the path puts
  it. The copy has no Along Path tag, so it stays there.
- **Simulation:** a Collider Body on a path pushes what it meets as it moves
  along; a Rigid Body starts from the path and is then the simulation's.

Since step 22.5 the place on the path is known before anything is built:
generators, deformers and skins take their inputs from where they are shown.
The Coordinate Manager and the Coordinates page keep showing the object's own
values.

## Grid4D mapping

| Piece | Where |
|-------|-------|
| Point and smooth direction at a share of a curve, the turn along it | `grid4d_geom::path` (`path_point`, `path_rotation`) |
| `Tag::AlongPath(AlongPath)`, `Tags::along_path`, `NodeData::along_path_at` | `grid4d-scene` (`tag.rs`, `anim.rs`) |
| `Param::PathPosition` | `grid4d-scene` (`anim.rs`); label "Path Position", shown in percent |
| Placement | `grid4d_eval::Poses` (`poses.rs`), before the walk; buffers reused |
| Colliders on a path | `grid4d-sim`: the scene evaluated at each sub-step, only when one rides a path |
| Page, icon, Tags menu | `panels/attributes.rs`, `icons.rs` |
| File | `.g4d` v9: tag type `along_path`, track parameter `path_position` |

## Acceptance criteria

- [x] Equal steps of Position are equal distances, on unevenly sampled curves too.
- [x] Closed paths go round, open ones stop at their ends.
- [x] The direction turns without steps on a circle and keeps a rectangle's corners.
- [x] A camera, a light, a Cloner's clones and children follow the path; the
      document's transform stays as it was.
- [x] With a Target tag the camera rides the path and looks at the target.
- [x] Position is keyed with its button and Autokeying, shows in the F-Curve
      editor and the Dope Sheet, and undo restores every step.
- [x] The tag and its track survive save and reload; version 8 files that name
      them are refused; merging a document keeps the link.
- [x] Playing a scene with objects on a path allocates nothing per frame.
