# Rendering movies

> Sources (read 2026-12-22): Cinema 4D manual,
> [Render Settings ▸ Save](https://help.maxon.net/c4d/r21/us/html/DRENDERSETTINGS-RDATA_GROUP_SAVE.html)
> (movie formats beside the picture formats, one file for the animation);
> [AV1 Codec ISO Media File Format Binding](https://aomediacodec.github.io/av1-isobmff/)
> (sample entry, configuration, which units a sample holds, colours);
> Apple's [QuickTime File Format](https://developer.apple.com/documentation/quicktime-file-format)
> (atoms, sample descriptions, `colr`). Written in our own words.
>
> Covers step **20.2** ([plan](../IMPLEMENTATION_PLAN.md), D60). Builds on
> [`render-animation.md`](render-animation.md).

## Purpose

Render an animation straight to a file that plays, without another program
to join numbered pictures.

## Parameters (Render Settings ▸ Save)

| Name | Type / range | Default | Effect |
|------|--------------|---------|--------|
| Format | adds MP4 Movie (AV1) and MOV Movie (Motion JPEG) | PNG | MP4: small, for watching and the web. MOV: every frame a picture of its own, large, for editing programs |
| Movie Quality | 1 – 100 % | 75 % | shown for the movie formats. More is closer to the rendered pictures, and a larger file |

Name and Alpha Channel are hidden for movies: there is one file, without
frame numbers or transparency (the background is black).

## Behaviour

- **One file** at File with the format's extension. The frame rate is the
  document's. With a Frame Step each picture stays for that many frames, so
  the movie lasts as long as the animation does in the viewport.
- **While it renders** the file has a temporary name beside its own
  (`shot.mp4.tmp`). A file with the movie's name is complete. An earlier
  movie of that name stays until the new one replaces it.
- **Stop** completes a movie of the frames rendered so far, and so does
  quitting Grid4D. Stopped before the first frame, there is no file.
- **A movie that cannot be written** (a folder without permission, a full
  disk, a picture under 16 × 16 pixels) stops the render, is told in an alert
  once and noted in the Picture Viewer.
- **The Render Queue** ends a job when its movie is complete. A stopped job
  starts over (a complete movie takes no more frames). One that cannot be
  written is an Error, and the queue goes on.
- **A range of one frame** gives a movie of one frame. The Save page says so
  and points to Frame Range.
- **Passes** are shown in the Picture Viewer but not saved. The Passes page
  says so.
- **Save As…** in the Picture Viewer saves the shown picture as PNG.

## The files

| | MP4 | MOV |
|-|-----|-----|
| Video | AV1 Main profile, 8 bit, 4:2:0 | baseline JPEG, 4:4:4 |
| Colours | BT.709, limited range, written in the stream and in `colr` | JPEG's own (BT.601 matrix, full range), written in `colr` |
| Jump points | a key frame at least every 2 seconds | every frame |
| Quality | quantizer 220 − 2 × quality | JPEG quality 60 + 0.4 × quality |

Both hold one video track, and one of sound when the document has one
([animation-sound.md](animation-sound.md)). The index follows the
video, whose size has 64 bits, and places past 4 GiB use `co64`. The time
scale is the document's frame rate, so times are exact.

## Grid4D mapping

| Piece | Where |
|-------|-------|
| `ImageFormat::{Mp4, Mov}`, `is_movie`, `RenderSettings::movie_quality` | `grid4d-scene` (`render.rs`) |
| `format`: `mp4`, `mov`; `movie_quality` (version 9) | `grid4d-io` (`v9.rs`) |
| `MovieWriter`: encoders and container | `grid4d-io` (`movie.rs`), `rav1e`, `image` |
| Frames added on the render's worker, completed when it ends | `grid4d-ui` (`movies.rs`, `rendering.rs`) |
| Format, Movie Quality and the line under them | `grid4d-ui` (`panels/render_settings.rs`) |

AV1 is published as a royalty-free format and its encoder here is pure Rust,
so every package of Grid4D writes the same movies with nothing else to
install. Current browsers and VLC play it. A system's own player may need an
AV1 decoder (on Windows, an extension from the Microsoft Store). We write no
H.264: its patents are licensed. No transparency, 10-bit colour, HDR or ProRes.

## Acceptance criteria

- [x] Both formats hold every frame of the range in order, and last as long
      as the animation, also with a Frame Step.
- [x] JPEG frames decode to nearly the given picture. AV1 files carry the
      configuration the binding asks for.
- [x] Pictures of odd size work. Under 16 pixels is an error before rendering.
- [x] Stop and quit leave a complete file. A failed or empty movie leaves
      none, and keeps the earlier one.
- [x] Render again while a stopped movie is being completed: both are written,
      the newer last.
- [x] The queue waits for the movie, starts a stopped one over and goes on
      after one that failed.
- [x] An independent player decodes both files without a warning.
