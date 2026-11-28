# D501. M9 Task 33: the formats waveOutOpen accepts

- **Status:** active
- **Recorded:** 2026-11-28
- **Milestone:** M9
- **Amended by:** D513
- **Superseded by:** —

**Decision.** `waveOutOpen` accepts exactly the formats Windows accepts,
as the probe's format matrix shows them, for `WAVE_MAPPER` and a numbered
device, with and without `WAVE_FORMAT_QUERY`, `WAVE_MAPPED` and
`WAVE_FORMAT_DIRECT`. PCM and IEEE float formats reach IAudioClient with
`AUDCLNT_STREAMFLAGS_AUTOCONVERTPCM` (D500). Compressed formats, which
Windows' mapper converts through ACM codecs, are refused with
`WAVERR_BADFORMAT`, a logged restriction and a recorded difference. The
matrix is **to check**. Taken on 2026-11-28 as the main session's default
for question Q3 of the slice 0 orientation, the orientation's
recommendation, which the user's answers left in place; it is D477 item
5's rule ("formats exactly as Windows accepts them") applied to waveOut.

**1. PCM and float.** `WAVE_FORMAT_PCM`, `WAVE_FORMAT_IEEE_FLOAT` and
`WAVE_FORMAT_EXTENSIBLE` with the PCM or float subformat are checked by
winmm against Windows' rules as the probe shows them (the block alignment
and bytes per second consistency, `cbSize`, the valid bits and the channel
mask, the rate and channel limits). A format Windows accepts is opened
with `AUTOCONVERTPCM` and `AUDCLNT_STREAMFLAGS_SRC_DEFAULT_QUALITY`; any
format D468 and D484 accept with that flag is opened at its own rate and
channel count, and SDL converts it to the device, as the engine converts
to its mix format. `WAVE_FORMAT_QUERY` answers the same check without
opening a client.

**2. Beyond D468.** A format Windows accepts but D468 cannot carry (more
than 8 channels, a rate outside 1,000 to 384,000 Hz, a sample type SDL
lacks; **to check** whether Windows accepts any) is refused with
`WAVERR_BADFORMAT` and a logged restriction, and the difference is
recorded in the entry that settles the matrix.

**3. Compressed formats.** Windows opens ADPCM, IMA ADPCM, GSM 6.10, MPEG
layer 3 and the other ACM formats on `WAVE_MAPPER` (or with `WAVE_MAPPED`)
by inserting an ACM codec (msacm32 and the codec drivers), and refuses them
with `WAVE_FORMAT_DIRECT`, which by its documentation forbids ACM
conversion. minwine has no msacm32 in M9, so every compressed format is
`WAVERR_BADFORMAT` (with `WAVE_FORMAT_QUERY` too), logged once per process
as a restriction. With `WAVE_FORMAT_DIRECT` that is Windows' own answer;
without it, it is a difference, recorded here. Which compressed tags
Windows' runner accepts is **to check** (the probe's `fmt-*-adpcm`,
`-imaadpcm`, `-gsm`, `-mp3` lines).

**4. Arguments.** A NULL format, a NULL handle pointer without
`WAVE_FORMAT_QUERY`, an unknown flag bit and a bad device ID answer as the
probe shows (`MMSYSERR_INVALPARAM`, `MMSYSERR_INVALFLAG` and
`MMSYSERR_BADDEVICEID` expected); **to check**.

**Rules out.**
- Accepting a format Windows refuses, or refusing one it accepts, without
  a recorded difference.
- A codec of minwine's own for compressed formats.
- Opening a client to answer `WAVE_FORMAT_QUERY`.
