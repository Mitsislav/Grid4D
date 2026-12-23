# Sound

> Sources (read 2026-12-22): Cinema 4D manual,
> [Sound](https://help.maxon.net/c4d/en-us/Content/html/CTSOUND.html) and
> [Sound Key](https://help.maxon.net/c4d/en-us/Content/html/CKSOUND.html)
> (a sound shown in the Timeline); Blender manual,
> [Sound Strip](https://docs.blender.org/manual/en/latest/video_editing/edit/montage/strips/sound.html)
> (a referenced file, volume, a waveform);
> [Encapsulation of FLAC in ISO Base Media File Format](https://github.com/xiph/flac/blob/master/doc/isoflac.txt)
> and [RFC 9639](https://www.rfc-editor.org/rfc/rfc9639) (FLAC). Written in our
> own words.
>
> Covers step **20.5** ([plan](../IMPLEMENTATION_PLAN.md), D63).

## Purpose

Time an animation to music or a voice: see the beats over the frames, hear
the sound while the animation plays, and get it in the finished movie.

## The document's sound

A document has at most one sound: a file beside it (linked) or kept inside it
(embedded), as textures are.

| Name | Type / range | Default | Effect |
|------|--------------|---------|--------|
| File | WAV, AIFF, MP3, FLAC, Ogg Vorbis | — | The sound. Mono is heard on both sides; more than two channels are mixed to two |
| Start | frame | 0 | The frame at which the sound begins. A negative one skips its beginning |
| Sound Volume | 0 – 200 % | 100 % | For playback and movies. Louder than the file can hold is cut off |

- **Adding:** Animate ▸ Sound ▸ Add Sound…, or drop a sound file on the
  window. A document that has a sound gets the new file with the same Start
  and Volume. Every change is one undo step.
- **Settings:** the Attribute Manager's project page (Edit ▸ Project
  Settings), section Sound: File with Replace…, Embed or Unembed… and Remove;
  Start, Volume, the length, and **Fit Range**, which ends the document's range
  where the sound ends.
- **Reading** is done in the background. A linked file that changes on disk
  is read again. A missing or unreadable one is said in the strip and the
  settings; the document stays as it is.
- A sound of more than 100 million samples per channel (about 35 minutes at
  48 kHz) is refused.

## In the timeline

- Under the ruler of the Timeline and the Dope Sheet a **strip** shows the
  sound's waveform over the same frames, at the volume set. It appears only
  with a sound.
- **Dragging** the waveform moves the sound in whole frames: one undo step,
  Esc restores it.
- A right click offers Sound Settings, Fit Range and Remove Sound.

## Playing

- The sound plays with **Play Forwards**, at the time the timeline is at. It
  follows a change of frame, the loop, and a changed Start. Played backwards
  it is silent.
- **Scrubbing:** while the playhead is dragged, each new frame sounds briefly.
- **The timeline leads.** When the picture cannot keep up, the sound waits
  for it with gaps rather than running ahead.
- **Play Sound**, the speaker beside the Loop button, turns the sound off and on for
  this session. It does not change the document, nor movies.
- **No device, or one that is unplugged:** the animation plays silently, and
  the speaker's tooltip says why. Grid4D never waits for a device.

## In movies

- A movie of a document with a sound carries it, 48 kHz, 16 bit, stereo, in
  sync with the frames rendered: a range that starts at frame 30 starts
  with the sound of frame 30. It is exactly as long as the video, silent
  where the sound has not begun or is over. Volume 0 % gives no sound track.
- **MP4** holds it as FLAC, which loses nothing. **MOV** holds it as plain
  samples (PCM), as editing programs expect.
- A stopped movie's sound ends with its last frame.
- A sound that is missing or cannot be read stops the render before its first frame
  with an alert, instead of leaving out the sound of a long render.
- Numbered pictures have no sound.

## Decisions of the spike

| Question | Answer |
|----------|--------|
| Decoding | `symphonia` 0.6: one pure-Rust library for the five formats. MPL-2.0, which asks to publish changes to its own files only; we use it unchanged (as `smartstring` already) |
| Output | `cpal` 0.18 (Apache-2.0): WASAPI, Core Audio, ALSA. Opening took 0.9 s on the reference machine, so it is done on a thread of its own as soon as there is a sound |
| Linux | building needs `libasound2-dev`; running needs `libasound.so.2`, part of every desktop |
| Sound in MP4 | AAC needs a licensed encoder and Opus has none in safe Rust. FLAC is an ISO binding that browsers and VLC play; the encoder is ours |

Not in this step: several sounds, volume keys, fades, trimming, sound from
movie files, AAC / M4A.

## Grid4D mapping

| Piece | Where |
|-------|-------|
| `Sound { source, start, volume }`, `Document::sound`, `SceneEdit::SetSound` | `grid4d-scene` (`sound.rs`) |
| `decode_sound` → `SoundData` (16-bit stereo, waveform peaks), `Resampler` | `grid4d-io` (`sound.rs`) |
| FLAC frames | `grid4d-io` (`flac.rs`) |
| `MovieWriter` with a `MovieSound`: a second track, written every second | `grid4d-io` (`movie.rs`) |
| `document.sound`, `sound/0.<ext>` | `grid4d-io` (`v9.rs`) |
| Loading in the background, the device's thread, `Voice` (what is heard) | `grid4d-ui` (`sound.rs`) |
| The strip | `grid4d-ui` (`panels/sound_strip.rs`), in the Timeline and the Dope Sheet |

## Acceptance criteria

- [x] All five formats decode; damaged files are errors, never a crash.
- [x] FLAC written by us decodes to the same samples.
- [x] Both movie formats hold a sound track as long as the video, in sync with
      the rendered range, also stopped early and with a Frame Step.
- [x] Independent players decode both: ffmpeg gives the same samples from the
      two, and a browser plays the MP4 with its beats at the right times.
- [x] The sound follows playing, jumping and looping within 0.1 s, and stops
      when the interface does.
- [x] Without a device everything else works (the interface tests run without
      one).
- [x] Adding, moving, changing and removing are one undo step each and survive
      save and reload, linked and embedded. A version 8 file's `sound` is
      dropped.
- [x] The waveform is drawn without scanning the whole sound every frame.
