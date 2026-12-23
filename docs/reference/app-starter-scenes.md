# Starter scenes and render presets

> Sources: none outside Grid4D. The scenes and the presets are ours.
>
> Covers implementation-plan step **20.7** (decision D65). The settings the
> presets change are described in [`render-settings.md`](render-settings.md) and
> [`render-sampling.md`](render-sampling.md).

## Purpose

A new user starts from something that already works: a small scene that shows
one idea, moves, and renders as it is. And everyone gets from "let me see it
quickly" to "the film" and back in one click, without knowing what samples are.

## Starter scenes

**File ▸ New from Example** lists them:

| Scene | Idea it shows | Length | Picture |
|-------|---------------|--------|---------|
| Animated Title | Text Clones whose letters stand up one after another: a Plain effector behind a moving Linear field, a springy Delay | 4 s | 1280 × 720 |
| Product Turntable | An object built from splines (Lathe, Sweep) turning once under studio lights, seen through a lens | 4 s, loops | 1280 × 720 |
| Camera on Rails | A camera with an Along Path and a Target tag flying over a city of clones, under a Sky | 8 s, loops | 1280 × 720 |
| Looping Grid | A Honeycomb Cloner waved by a formula that repeats exactly | 3 s, loops | 720 × 720 |
| Wall of Blocks | Clones as rigid bodies, knocked over by a ball | 4 s | 1280 × 720 |

- **A copy, untitled.** The scene replaces the document as File ▸ New does (asks
  first when there are unsaved changes). It has no file: Save asks for one.
  It is not in Open Recent, and it starts without unsaved changes.
- **Ready to look at.** The view looks through the scene's camera at the first
  frame (Animated Title: at frame 60, where its letters stand), and the object
  to change first is selected.
- **Ready to render.** All Frames, MP4, at a size and quality that take minutes
  (Adaptive, 8 – 32 samples, denoised; a render preset gives the final ones),
  with the scene's name as a file relative to the document's folder: after
  saving the document, Shift+R writes the movie beside it.
- **Loops** end one frame before they would repeat, so the first frame follows
  the last.
- **Self-contained.** Built by code in the program: no files, pictures or
  downloads. Object names are document data and stay in English.
- The view is no longer linked to a camera of the document that was replaced,
  whichever way it was replaced *(20.7: before, the link could pass to an
  object of the next document and move it)*.
- **Clones of no size.** The title's letters start at scale 0. A placement of no
  size has no turn of its own: a Delay keeps the turn it had, and a blend takes
  the other placement's. Under a Cloner that is itself scaled to 0 nothing is
  shown *(20.7: before, such clones got placements that are not numbers: they
  were lost for good and made renders very slow)*.

## Render presets

**Render ▸ Render Preset** and **Presets** in the Render Settings window:

| Preset | Size | Quality |
|--------|------|---------|
| Quick Test | the picture's own proportions, 640 px on the longer side (a smaller picture keeps its size) | Adaptive, 8 – 16 samples, Noise Threshold 0.05, the final picture denoised |
| HD | 1920 × 1080 | as a new document: Adaptive, 16 – 128 samples, Noise Threshold 0.01, the final picture denoised |
| Vertical | 1080 × 1920 | the same |
| Square | 1080 × 1080 | the same |

- A preset sets the size and the sampling, in one undo step. Frames, the file and
  format, passes, bounces, motion blur and the region stay: they are about what
  is shown, not how well.
- Sides are even numbers, as movies need them.
- A preset is not remembered as such: the settings can be changed freely after it.

## Grid4D mapping

| Piece | Where |
|-------|-------|
| `Example` (`ALL`, `label`, `hint`, `open` → `Opened { doc, camera, selected }`) | `ui/src/examples.rs` |
| `EditorCommand::NewFromExample`, `FileAction::NewFromExample` | `ui/src/commands.rs`, `file.rs` |
| `RenderPreset` (`ALL`, `label`, `applied(&RenderSettings)`) | `scene/src/render.rs` |
| `EditorCommand::ApplyRenderPreset` → `SceneEdit::SetRender` | `ui/src/commands.rs` |

The file format does not change.

## Acceptance criteria

- [x] Every scene opens untitled, clean, seen through its camera with an object
      selected; with unsaved changes it asks first.
- [x] Every scene has valid objects and links, survives saving and loading, and
      moves between its frames; the looping ones meet their start one frame
      after their end.
- [x] Every scene renders a lit picture through its camera.
- [x] Opening a document while looking through a camera never changes the new one.
- [x] A preset changes only the size and the sampling, in one undo step.
- [x] Quick Test keeps the proportions of any picture.
