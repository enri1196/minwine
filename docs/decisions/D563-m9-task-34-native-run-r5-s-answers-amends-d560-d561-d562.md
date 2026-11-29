# D563. M9 Task 34: native run r5's answers (amends D560, D561, D562)

- **Status:** active
- **Recorded:** 2026-11-29
- **Milestone:** M9
- **Amended by:** D564, D566, D567
- **Superseded by:** —

**Decision.** Slice 7 applies native run r5: the probe's `followup`
family up to the line after which Windows ended the process, the
fixture's fault in its `fx` family, and the first native runs of
`m9_xaudio2_stress` and `m9_xaudio2_freed`. Recorded before the code it
governs. Where Windows ends the process (a fault or a debug break on its
audio thread) after a call it answered S_OK, minwine keeps a refusal or an
answer that does not end the process, as a recorded difference: the task
does not let minwine end a program on Windows' behalf unless Windows ends
it the same way and the program's own fault is the cause.

**Evidence.** Run r5: GitHub run 46301735915, built from c311e11, Windows
Server 2025 24H2 build 26100.33828 with VB-CABLE, filed unedited in
`docs/m9-evidence/task34-xaudio2-r5-windows/` (commit b861b11): the probe
exit 0x80000003 (STATUS_BREAKPOINT) after 866 lines, the last
`followup-meter-set 0x0`; `m9_xaudio2` exit 0xC0000005 after `observe fx
echo-init-feedback-x1000 500`; `m9_xaudio2_stress` exit 0, `m9 xaudio2
stress: pass`; `m9_xaudio2_freed` exit 0xC0000005 after `freeing the
queued buffer`. minwine's own answers to the same `followup` lines are
slice 6's run of the probe under minwine
(`target/m9/task-34/logs/s6-probe-under-minwine-stdout.txt`, lines 816 to
850). Microsoft's *FXECHO_PARAMETERS* page: `Delay` "must be between
FXECHO_MIN_DELAY and FXECHO_INITDATA.MaxDelay"; *FXECHO_INITDATA*:
`MaxDelay` within FXECHO_MIN_DELAY and FXECHO_MAX_DELAY (1 and 2000 ms in
`xapofx.h`), default FXECHO_DEFAULT_DELAY (500 ms).

**1. The `followup` family** (D561's to-check points).
- `followup-adpcm-mono-96`, `-160`, `-192`, `-480`: all
  `XAUDIO2_E_INVALID_CALL`. D561 item 2's powers of two from 32 to 512 are
  Windows' rule; minwine already answers so.
- Default matrices (D561 item 3): 3, 4, 5 and 7 channels into stereo, 6
  into mono and 6 into 6 equal FAudio's (minwine's s6 lines are the same).
  Two differ from FAudio's, and minwine now sets Windows' on every new
  send of that shape, as D561 does for 6 to 2:
  - 8 into 2 (`followup-matrix-default-2-8`): the 6-to-2 law, front left
    and right at 1, centre and the four surrounds (back and side) at
    0.707946 to their side, LFE dropped;
  - 4 into 6 (`followup-matrix-default-4-6`): front left and right at
    0.808 to their own, centre and LFE silent, the back pair at 0.776 to
    its own side and 0.224 to the other.
- Filters (D561 item 4): a started voice reads `4 1.0 1.0` right after
  SetFilterParameters and the set low-pass `0 0.5 1.0` 60 ms later; a
  submix reads `4 1.0 1.0` fresh and its set high-pass `2 0.25 0.5` after
  60 ms. minwine's reading is confirmed; the fixture's started-voice lines
  become checks on both sides.
- FXEcho's initial data (D561 item 6): MaxDelay 0.25, 100 and 1000 give
  WetDryMix 0.5, Feedback 0.5 and Delay 0.25, 100 and 500 (also the
  fixture's `echo-init-wetdry-x1000 500` and `-feedback-x1000 500`):
  min(500 ms, MaxDelay) and the defaults, as minwine does. A MaxDelay below
  FXECHO_MIN_DELAY (0.25) is accepted.
- `followup-echo-set-11` S_OK, then `0.75 0.25 75`: the 11 bytes are laid
  over the current block byte by byte (300.0f's low three bytes over
  100.0f's high byte read 75.0), as minwine does.
- `followup-echo-set-13` S_OK: a block longer than the effect's is
  accepted. minwine refused it; it now accepts any size from 1 byte up and
  uses the effect's own size of it (shorter blocks laid over the current
  parameters as D561). Observed for FXEcho; the same rule for the other
  effects except the meter is minwine's reading (to check).
- `followup-disabled-now 1`, `-60ms 0`: as D561 (the state in effect).
- `followup-reverb-set-301` S_OK and then `followup-reverb-get-reflections-
  delay 5` on a never-started source: a never-processed voice keeps its
  effect's parameters (the default 5), as minwine answers; what a
  processed reverb reads back after 301 is still to check.
- `followup-src-unstarted-disabled-60ms 0`: DisableEffect on a
  never-started source voice is in effect after the next pass, unlike its
  filters and parameters. minwine answered 1 (D561 item 6 took effect
  states only after passes that processed the voice); it now takes every
  voice's effect states after each pass of its engine.
- `followup-meter-2ch 0x0`, peaks `0.049988 0.000000 -7 -7`: asked for two
  levels of a mono meter, Windows writes two, the second 0. minwine wrote
  only the meter's own count; it now writes ChannelCount levels, those past
  the meter's channels 0, at most `XAUDIO2_MAX_AUDIO_CHANNELS` (64) of them
  (above 64 is minwine's bound: to check).
- `followup-meter-set 0x0`, then nothing: SetEffectParameters on the
  volume meter (ChannelCount 1, its own) answers S_OK on the calling
  thread (the probe's `__try` around the call caught nothing), and the
  process then ends with STATUS_BREAKPOINT, raised after the call (the
  audio thread's processing or DestroyVoice). r3, r4 and r5's
  `effects` family, with ChannelCount 2, saw an access violation on the
  calling thread instead (`family-exception-effects 0xc0000005` right
  after `fx-meter-levels-wrong-ch`). The meter has no settable parameters
  on Windows either; minwine keeps D560's `XAUDIO2_E_INVALID_CALL` for
  every SetEffectParameters on it, a recorded difference that turns
  Windows' fault or break into a refused call. The probe no longer asks
  it in `followup` (the answer is known and it ends the run); its
  `effects`-family line stays (the family's own exception guard catches
  it and the probe goes on).

**2. The fixture's echo** (r5's `m9_xaudio2` fault). The fixture created
FXEcho with a first float 0.25, so MaxDelay 0.25 ms, then set Delay 300
ms (beyond MaxDelay, outside the documented range). r5 faulted between
that set and the next printed line (`reverb-range-readback`); r4 ran the
same calls, read 300 back after the commit (no `differs` line for
`echo-after-commit`) and faulted later, after `meter-shared`. The likely
reading: Windows takes the Delay, reads it back as set, and its echo then
writes past a delay line sized by MaxDelay, corrupting memory, so the
fault comes at a variable later point. Consequences:
- minwine accepts a Delay above MaxDelay (S_OK, read back as set, as r4
  read it). FAudio 26.11's FAPOFX echo is a pass-through without a delay
  line (D560), so nothing overruns: a recorded difference (Windows
  faults later). minwine does not check MaxDelay.
- D561 item 6's attribution of r4's fault to the shared meter is
  withdrawn: Windows answers S_OK to a second chain holding one effect
  (`meter-shared 0`), and what follows on Windows is not known (to check).
  minwine keeps D560 item 4's refusal; the fixture keeps asking it under
  minwine only.
- The fixture's echo stays within the documented range: FXECHO_INITDATA
  with MaxDelay 400 ms (4 bytes), initial Delay 400, Delay 300 set through
  operation set 7. The probe's `followup-echo-set-13` sends an in-range
  block (Delay 50 ms with MaxDelay 100; Windows ran r5's out-of-range one
  disabled in the same pass, so it did not fault there, but the call is
  not repeated).

**3. COM: Windows' own threads make the implicit MTA** (amends D561 item
1). The fixture's [minwine] `nocom internal-mta-only` answered S_OK
natively: with an engine whose mastering voice an STA thread made and
started, a thread without COM gets a mastering voice of a fresh engine.
something of Windows' own (its audio threads, presumably) then holds the MTA. minwine now accepts the
implicit MTA also while any engine of the process has a mastering voice
(the facade counts them); r2/r3/r5's `com-master 0x800401f0` (no
mastering voice anywhere, no program MTA) stays refused. mmdevapi's and
winmm's workers stay minwine's own (not observed). The fixture's line
becomes a check on both sides (S_OK).

**4. Stress and the freed buffer** (D562 items 3 and 4).
`m9_xaudio2_stress` passes natively (its from-callback families skipped
there, as D562 has it) and under minwine. `m9_xaudio2_freed` ends natively
with 0xC0000005 after its last line, the status minwine's case expects.
Both confirm D562; no change. Whether their cases claim the native profile
is the main session's call.

**Amends** D560 item 4 (the shared effect's later fault no longer
attributed), D561 items 1, 3, 4 and 6 (the implicit MTA, two default
matrices, effect states, longer parameter blocks, the meter's level
count, the echo's Delay), D562 items 3 and 4 (confirmed natively).

**What this rules out.**
- Refusing a parameter block longer than the effect's, or writing fewer
  meter levels than the program asked for (up to 64).
- An effect state that a pass applied to the engine but not to a
  never-started voice.
- A fixture or probe call whose Windows outcome is the process's end.
- Refusing a no-COM caller in the implicit MTA while an engine's mastering
  voice exists.
