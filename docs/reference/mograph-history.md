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
- Blend: `p ← p + (target − p) × strength` per frame; Average: the mean of
  the target over the last `frames` frames *(ours: a Frames parameter, 10)*;
  Spring: a damped spring per clone (position and scale per component,
  rotation as a quaternion spring), stepped at the scene's rate with fixed
  sub-steps (deterministic).
- At the start frame clones are at their target.

## Field layers

| Layer | Parameters | Defaults *(ours)* | Effect |
|-------|------------|-------------------|--------|
| Delay | Mode (Blend, Spring), Strength, Damping | Blend, 50 %, 20 % | The value below follows its own earlier values, as the effector does for placements |
| Decay | Rate (% per second) | 50 % | The value is the larger of the value below and the last frame's value minus the rate: it jumps up and fades down (a wake behind a moving field) |

Values are kept per sample point **index** (clone or mesh point), so they
follow points that move; a count change resets the history.

## The history cache (D49)

- A **History** holds, per frame from the start frame on, what each
  time-dependent object needs: Delay effectors' clone states, Delay and
  Decay layers' values, Trails' positions.
- It lives in **editor state** beside the simulation cache
  (`ui::history_cache`), keyed by its inputs (the document's revision
  minus selections and names, like the simulation's key): any change that
  could alter the result drops it.
- **Playing forward** steps one frame from the last kept one. **Jumping**
  to a later frame steps up to it, a few frames per refresh within the
  frame budget (the viewport shows the last finished frame and the status
  bar the progress); jumping **back** reads a kept frame, or, when the
  cache was dropped, steps from the start (R11).
- Renders take a **replay** copy (the kept frames plus the means to step
  on), so a render of frame 90 equals the viewport's frame 90.
- Without any time-dependent object nothing is kept and evaluation is
  unchanged (a pure function of the frame).
- Not saved in documents *(ours: unlike the simulation cache; stepping is
  cheap compared to physics)*.

## Grid4D mapping

- `grid4d_eval::history`: `History` (per-frame states by owner `NodeId`),
  `HistoryStep` (what one frame needs: the previous state, the frame's
  targets), `EvaluatedScene::set_history(&HistoryFrame)`.
- Editor: `ui::history_cache::HistoryCache` (like `ui::simulation::Sim`:
  advance a little each refresh, a key, `Replay` for renders).

## Acceptance criteria

- [ ] A Delay effector in Spring mode overshoots a step change and settles;
      the same scene gives the same frames every time.
- [ ] Scrubbing from frame 90 back to 0 and forward to 90 gives frame 90
      exactly as playing from 0 did.
- [ ] A render of frame 60 equals the viewport at frame 60.
- [ ] A scene with no time-dependent object keeps no history and allocates
      nothing more per frame.
- [ ] Changing any input drops the cache; selecting objects does not.
