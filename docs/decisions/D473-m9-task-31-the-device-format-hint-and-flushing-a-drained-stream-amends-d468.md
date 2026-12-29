# D473. M9 Task 31: the device format hint and flushing a drained stream (amends D468)

- **Status:** active
- **Recorded:** 2026-11-27
- **Milestone:** M9
- **Amended by:** D1600
- **Superseded by:** —

**Decision.** Two changes to D468:
1. A stream opens its SDL logical device with the stream's own format as
   SDL's hint.
2. A running playback stream that ran dry is flushed by the relay, so
   that its padding can reach 0.

Both come from Task 31 slice 1's real-SDL test against the owned PipeWire
instance (D470).

**What slice 1 saw.**
- *Double resampling.* With no format given (a NULL spec), SDL opened its
  PipeWire devices at 44100 Hz while the graph ran at 48000 Hz. A 48000 Hz
  guest stream was therefore resampled twice: to 44100 Hz by SDL, then
  back to 48000 Hz by PipeWire.
- *Padding stuck above 0.* SDL's resampler keeps a few input frames back
  until more data arrives or the stream is flushed (`SDL_FlushAudioStream`).
  `SDL_GetAudioStreamQueued` counts those frames. After the guest's last
  write, the queue drained to 7 frames and stayed there. D468 defines
  padding as the queued frames, so padding never reached 0. A WASAPI
  client that waits for its padding to drain would have waited forever.

**1. The format hint.** `SDL_OpenAudioDevice` gets the stream's own
format, channel count and rate. SDL documents this spec as a hint only.
- When the physical device is not yet open, SDL opens it in that format.
  With the rates equal, SDL does no rate conversion and keeps nothing back,
  and PipeWire converts to its graph rate once.
- When another stream already holds the device open, the new stream joins
  the device's current format, and SDL converts it.

The device format a stream ends up with therefore depends on which stream
opened the device first. It stays labelled as SDL's choice (D467). The
endpoint table keeps reporting what `SDL_GetAudioDeviceFormat` answers.

**2. Flushing a drained stream.** A playback stream is flushed with
`SDL_FlushAudioStream` when all of these hold:
- its callback counted an underflow (D468: the device asked for more than
  was queued, while the stream was running and had been written to);
- frames are still queued.

The relay does the flush on its wake (D469), never the callback. The held
frames then play out and padding reaches 0.
- SDL warns that data put after a flush may have a gap. A flush happens
  only after the stream has already run dry, so that gap falls in an
  underflow that has already been counted.
- A stream that is kept fed is never flushed, and loses nothing.
- Padding stays `SDL_GetAudioStreamQueued`, converted to the guest's
  frames. For 24-bit packed samples, which are widened before SDL sees
  them, the count is divided by SDL's frame size, not the guest's.

**Verification.** The stream model's real-SDL test checks two things:
- a stream written once and left running reports padding 0 once played;
- a 48000 Hz stream that opens a device first gets a 48000 Hz device
  format.

If SDL behaves otherwise, this entry is amended before the slice is
committed.

**Rules out.**
- Padding that never drains.
- Flushing from the callback.
- Flushing a stream that is being fed.
- Presenting the device format as anything but SDL's choice.
