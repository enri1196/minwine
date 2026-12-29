# FAudio in the program: the same sound as the host library (D1601)

`compare.c` renders fixed voice graphs through FAudio's own pass and writes the
samples and the time of the passes. It was built twice: on 2026-12-28 against
the host library that D1601 replaces, and against the objects in
`xaudio2_9.dll`, for x86-64 and i686, run under minwine. `diff.py` compares the
two (`differences.txt`).

- **Voices and effects:** bit-identical at both widths, in 300 passes of each
  graph.
- **X3DAudio:** 599 of 40,000 values differ, by 2.4e-07 at most. The
  mathematics is ucrtbase's now and was the host's.

| graph | host | x86-64 | i686 |
|---|---|---|---|
| 0: 8 voices | 8.3 | 10.4 | 12.1 |
| 1: 48 voices with filters | 188.5 | 201.7 | 214.6 |
| 2: 48 voices into two submixes, with reverb, meter, EQ, echo, limiter and send filters | 374 | 388 | 400 |
| 3: as 2, in 5.1 | 388 | 391 | 405 |

The medians of a pass, in µs. FAudio itself takes a little longer. What a
program sees costs less, because no call goes through the host any more,
measured under minwine with the old and the new DLL:

| | old | new |
|---|---|---|
| a pass of an engine, mean (µs) | 104 | 68 |
| DisableEffect (µs) | 36.8 | 7.5 |
| GetEffectState (µs) | 6.0 | 0.7 |

All of this ran in a cloud container without a sound card, so it says nothing
about physical playback.
