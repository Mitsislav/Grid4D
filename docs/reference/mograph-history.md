# Time-dependent results: history, Delay, Decay

> Sources (read 2026-11-29, Cinema 4D 2027 manual): the *Delay* effector's
> page (the effects of earlier effectors arriving later, with a spring for
> overshoot; placed after the effectors it softens) and the *Field* overview
> (Delay and Decay as field layers). The history cache is our own design
> (D49), modelled on Grid4D's simulation cache (D12). Written in our own
> words — no copied text or images. Parameters the pages leave open are ours
> and marked.
>
> Covers implementation-plan step **18.8**; risk R11.

## Purpose

Some results depend on **earlier frames**: a clone that lags behind and
overshoots (Delay effector), a field value that grows instantly and fades
slowly (Decay), a value that follows with a lag (Delay layer), a trail
([`mograph-trails.md`](mograph-trails.md)). Everything else in Grid4D is a
pure function of the frame; these are computed by **stepping from the start
frame** and kept per frame, so scrubbing, playing and rendering agree.

## Delay effector

| Name | Type / range | Default *(ours)* | Effect |
|------|--------------|------------------|--------|
| Mode | Blend, Average, Spring | Blend | How the clone follows its target placement |
| Strength | 0 – 100 % | 50 % | Blend: how far each frame moves towards the target (100 %: no delay); Spring: the spring's stiffness |
| Damping | 0 – 100 % | 20 % | Spring: how quickly the overshoot dies |
| Position / Scale / Rotation | on / off | on, on, on | Which parts are delayed |

- The **target** is the placement the effectors above it in the list made;
  the Delay effector should be last (it acts on what it receives).
- Blend: `p ← p + (target − p) × strength` per frame; Average: a running
  mean over about the last `frames` frames *(ours: a Frames parameter, 10;
  18.8: `p ← p + (target − p) / frames`)*; Spring: a damped spring per clone
  (position and scale per component — 0.25 Hz at strength 0 to 5 Hz at 1,
  damping ratio = Damping — four fixed sub-steps a frame, deterministic;
  rotation blends towards the target by half the strength *(18.8: no
  quaternion spring)*).
- The effector's own Strength × its field list's value blends between the
  target and the delayed placement; its Position, Scale and Rotation
  switches say which parts are delayed.
- At the start frame clones are at their target.

## Field layers

| Layer | Parameters | Defaults *(ours)* | Effect |
|-------|------------|-------------------|--------|
| Delay | Mode (Blend, Spring), Strength, Damping | Blend, 50 %, 20 % | The value below follows its own earlier values, as the effector does for placements |
| Decay | Rate (% per second) | 50 % | The value is the larger of the value below and the last frame's value minus the rate: it jumps up and fades down (a wake behind a moving field) |

Values are kept per sample point **index** (clone or mesh point), so they
follow points that move; a count change resets the history. *(18.8: they
remember in effectors' field lists; in deformers' and Vertex Maps' lists
they pass the value below through.)*

## The history cache (D49)

- A **History** holds, per frame from the start frame on, what each
  time-dependent object needs: Delay effectors' clone states, Delay and
  Decay layers' values, Trails' positions.
- It lives in **editor state** beside the simulation cache
  (`ui::history_cache`), keyed by its inputs (the document's revision
  minus selections and names, like the simulation's key): any change that
  could alter the result drops it.
- **Playing forward** steps one frame from the last kept one. **Jumping**
  to a later frame steps up to it, within 8 ms per refresh (the viewport
  shows the clones at their targets until the frame before is kept *(18.8:
  no progress in the status bar yet)*); jumping **back** reads a kept frame,
  or, when the cache was dropped, steps from the start (R11).
- Renders, Make Editable and Current State step **their own** history from
  the start frame *(18.8: rather than a copy of the editor's)*: stepping is
  deterministic, so they show the viewport's frames.
- Without any time-dependent object nothing is kept and evaluation is
  unchanged (a pure function of the frame).
- Not saved in documents *(ours: unlike the simulation cache; stepping is
  cheap compared to physics)*.

## Grid4D mapping

- `grid4d_geom::follow` (`Follow`, `FollowMode`: Blend, Average, Spring);
  `field::Modifier::{Delay(Follow), Decay(rate)}` with `remember`,
  `ResolvedSource::Memory`, `Scratch::memories`.
- `grid4d_eval::history`: `History` (frames from the start, `step`,
  `step_to`), `HistoryFrame` (`delays` by (Cloner, effector), `memories` by
  (Cloner, effector, nth), `traces` by Trails), `needs_history`;
  `EvaluatedScene::{set_history, recorded}` (reads the frame before,
  records its own).
- Scene: `EffectorType::Delay(Follow)`; `ObjectKind::Trails`.
- Editor: `ui::history_cache::HistoryCache` (`EditorState::time_history`;
  advanced by the viewport each refresh, key = revision, start, rate);
  `history_cache::{stepped_to, history_at}` for renders, Make Editable and
  Current State.

## Acceptance criteria

- [x] A Delay effector in Spring mode overshoots a step change and settles;
      the same scene gives the same frames every time
      (`history_delays_clones_decays_values_and_draws_trails`).
- [x] Scrubbing from frame 90 back to 0 and forward to 90 gives frame 90
      exactly as playing from 0 did (the same test).
- [x] A render of frame 60 equals the viewport at frame 60 (its own history
      gives the editor's frames:
      `kept_only_when_needed_stepped_to_the_frame_and_dropped_on_a_change`).
- [x] A scene with no time-dependent object keeps no history (the
      steady-frame test still allocates nothing).
- [x] Changing any input drops the cache; selecting objects (editor state)
      does not.
