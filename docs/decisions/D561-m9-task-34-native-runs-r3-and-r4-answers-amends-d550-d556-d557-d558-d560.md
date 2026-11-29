# D561. M9 Task 34: native runs r3's and r4's answers (amends D550, D556, D557, D558, D560)

- **Status:** active
- **Recorded:** 2026-11-29
- **Milestone:** M9
- **Amended by:** D563, D565, D566
- **Superseded by:** —

**Decision.** Slice 6 applies the answers of the probe's families `com`,
`adpcm2`, `matrix`, `filter`, `graph` and `perf2` (native run r3) and of
the fixture's `fx` family and the probe's meter loop (native run r4), with
the changes below. Recorded in slice 6 together with its code, for the
main session's review (not before it).

**Evidence.** Run r3: GitHub run 46294034575, built from 0669bfe, Windows
Server 2025 24H2 build 26100.33828 with VB-CABLE, filed unedited in
`docs/m9-evidence/task34-xaudio2-r3-windows/` (probe exit 0, 837 lines;
fixture exit 3). Run r4: GitHub run 46297620628, built from c11eafe, the
same image, filed in `docs/m9-evidence/task34-xaudio2-r4-windows/`
(commit 7151dd3; probe exit 0, 840 lines; fixture exit 0xC0000005 after
`observe fx meter-shared 0`). r4's probe repeats r3's answers except
timing-dependent lines (`buf-state-after-flush*`, `par-ratio-*-get` read
before or after a pass, `cb-*` thread numbers and times, the endpoint
order of `master-endpoint-*`), adds the `reg` CLSIDs and gets past the
meter's parameter sizes.

**1. COM** (amends D557).
- r3 `com-master-implicit-mta 0x0 set`: a thread without COM is accepted
  while another program thread holds the MTA (the implicit MTA). r2's and
  r3's `com-master 0x800401f0` keep the refusal when nothing holds it.
  D557 refused the implicit MTA because minwine's own threads (XAudio2's
  engine threads, mmdevapi's notification and activation workers, winmm's
  wave worker, combase's MTA workers) join the MTA in every process that
  uses audio. minwine now tells them apart: combase gains two private
  exports, `void minwine_com_internal_thread(void)` (called by each of
  those threads before its CoInitializeEx; combase counts the MTA members
  so marked) and `BOOL minwine_com_program_mta(void)` (an MTA member, or
  a CoIncrementMTAUsage, that is not minwine's own exists). The facade's
  check: an STA or a joined MTA is accepted; the implicit MTA only when
  `minwine_com_program_mta` answers TRUE. Nothing Windows' own functions
  answer changes (CoGetApartmentType still reports the implicit MTA).
  Whether Windows' own audio threads make an implicit MTA count is not
  observed: the fixture's `nocom internal-mta-only` line is [minwine] and
  printed natively.
- r3 `com-master-second-nocom 0x88960001 untouched` (no MTA in the
  process, an STA thread's mastering voice alive): a second mastering voice
  is refused before the COM check. minwine's order is now: a NULL out, a
  call from a callback, the flags, channels and rate, a second mastering
  voice, the COM state, the category, the chain, the device ID.
- r3 `com-source-nocom`, `com-submix-nocom`, `com-setvolume-nocom`,
  `com-submit-nocom`, `com-start-nocom`, `com-startengine-nocom` (all
  S_OK): no other method needs COM; minwine checks none (as D557 had it).

**2. MS-ADPCM** (amends D556). r3 accepts 32, 64, 128, 256 and 512
samples per block, mono and stereo, and refuses 100 and 500 (and 1012):
D556's "32 to 512" becomes the powers of two from 32 to 512 (whether a
multiple of 32 such as 96 or 480 is accepted is to check: the probe's
`followup` family asks). r3 confirms D556's other rules (`align-off`,
`coef-*`, `cbsize-30`/`-34`, `bits-*`, `3ch` refused; `avg-wrong`
accepted). Buffers: `adpcm2-buf-begin-10` and `-loopbegin-10` are refused,
so PlayBegin and LoopBegin must be whole blocks too (D556 had them to
check); `buf-2-blocks`, `play-512`, `loop-512` accepted and `partial`,
`play-500`, `loop-100` refused, as D556. A silent 8-block buffer plays to
its stream end with one OnBufferEnd (`adpcm2-play-*`), as minwine does.

**3. Levels and matrices** (amends D558 item 4).
- SetChannelVolumes and SetOutputMatrix accept levels beyond ±2^24 and
  NaN (r3 `matrix-chvol-above-max`, `-chvol-nan`, `-level-above-max`,
  `-level-nan`, all 0x0) and GetOutputMatrix reads NaN back (`matrix-level-
  get nan nan`): minwine accepts any level and reports it as set; FAudio's
  mixer is given 0 for NaN and the level clamped to ±2^24, so no NaN or
  infinity reaches the endpoint (Windows' sound for them is not observed:
  a recorded choice). SetVolume keeps r1's limits and refuses NaN (r3
  `matrix-volume-nan 0x88960001`).
- SetFrequencyRatio(NaN) answers S_OK (r3 `matrix-ratio-nan 0x0`): minwine
  accepts it and changes nothing (what Windows' ratio then is: to check).
- The mastering voice: SetChannelVolumes and SetOutputMatrix refused (r3,
  as minwine); GetChannelVolumes writes nothing (r3 `matrix-master-chvol-
  values` is the 0xCC fill): minwine wrote 1.0 per channel, now nothing.
- Default matrices: r3's 1→2, 2→2, 1→6, 2→6 and 2→1 equal FAudio's
  (`matrix_defaults.inl`); 6→2 does not: Windows gives the centre and each
  surround to its side at 0.707946 (-3 dB) and drops LFE, FAudio a
  normalized mix made on an older XAudio2. minwine sets Windows' 6→2
  matrix on every new send of a voice with six output channels to a
  two-channel target (CreateSourceVoice, CreateSubmixVoice,
  SetOutputVoices) before any pass, so GetOutputMatrix and the sound are
  Windows'. The other pairs stay FAudio's (to check: the probe's
  `followup` family prints 3, 4, 5, 7 and 8 into stereo, 6→1, 6→6, 4→6).

**4. Filters in effect** (amends D558 item 6). Every r3 `filter-*` read of
a source voice that was never started, fresh or after any set (low-pass,
high-pass, band-pass, one-pole, deferred and committed), and of its output
filters, answers `4 1.000000 1.000000`, as r1's `par-filter-get` did:
XAudio2 2.9's filter in effect starts as the one-pole low-pass at 1.0
(1/Q 1.0) and changes only when a pass processes the voice. minwine keeps
per voice the filter and output filters in effect, starting at that
default, and takes FAudio's parameters (with D558's one-pole mapping) into
them after each pass that processed the voice: a submix every pass, a
source voice while started. GetFilterParameters and
GetOutputFilterParameters answer those. What a started voice reads back is
minwine's reading (to check: the probe's `followup-filter-started-*` and
`-submix-*` lines; under minwine they read the set values after a pass).

**5. Voice graph and performance data** (amends D558 items 2, 5, 7, 8).
r3 `graph-*` confirms D558's to-check points: a NOSRC source to a 44100 Hz
submix refused, SetSourceSampleRate refused with a buffer queued and on a
NOSRC voice at another rate, a send list of two rates refused, a stage-2
submix to stage 1 refused and stage 1 to 2 accepted, DestroyVoice of a
send target keeps it (three submixes counted after), StopEngine and
StartEngine apply no pending set (`graph-ratio-after-stop-start 1.0`,
1.5 after the commit), GetFrequencyRatio answers the ratio in effect
(1.5 right after a COMMIT_NOW 1.25, 1.25 after 50 ms). r3 `perf2-*`: a
started 48000 Hz source at ratio 1 counts one resampler (`resamplers=1`),
a stopped one none, a 48000 Hz submix alone none, a source with two sends
one; ActiveMatrixMixCount is the sends of started sources and of submixes
(D558's rule holds). ActiveResamplerCount becomes: each started source
voice with sends that is not `XAUDIO2_VOICE_NOSRC` (the NOSRC exclusion is
minwine's reading), plus each submix whose rate is not its sends'.

**6. Effects** (amends D560 items 4 and 5; r4's fixture `fx` lines and
r4's probe meter loop).
- CreateFX's initialization data for FXEcho is `FXECHO_INITDATA`
  (`MaxDelay`, a float), not the parameters, in Microsoft's `xapofx.h`:
  r4 created FXEcho with 12 bytes whose first float was 0.25 and read
  Delay 0.25 back (`differs fx echo-init-delay got 250000 want
  100000000`), and still 0.25 before an operation-set commit. minwine gives
  FXEcho WetDryMix 0.5, Feedback 0.5 (the documented defaults) and Delay
  min(500 ms, MaxDelay) when at least 4 bytes are given (to check:
  WetDryMix and Feedback, and a MaxDelay above 500; the probe's `followup`
  family creates echoes with MaxDelay 0.25, 100 and 1000). The other three
  XAPOFX keep D560's rule (initial data used as parameters at their exact
  size), to check.
- SetEffectParameters with a block shorter than the effect's is accepted
  (r4 `echo-set-size-11 0`): minwine lays the given bytes over the current
  parameters. A longer block or none stays refused (to check).
- The reverbs' parameters out of their documented ranges are accepted (r4
  `reverb-set-range 0`, ReflectionsDelay 301): minwine clamps each field
  into its range (NaN to the minimum) before FAudio, whose delay lines are
  sized by the maxima. What Windows reads back is to check
  (`followup-reverb-*`).
- GetEffectState right after DisableEffect(COMMIT_NOW) still answers
  enabled (r4 `disabled 1`, six effects): the state in effect, taken like
  the filters (item 4) after each pass that processed the voice; at
  SetEffectChain and creation it is the chain's initial states (r1
  `fx-*-enabled 1`).
- The volume meter's GetEffectParameters with a ChannelCount other than
  the meter's answers S_OK (r4's probe `fx-meter-levels-wrong-ch 0x0`):
  minwine answers S_OK and writes min(ChannelCount, the meter's channels)
  levels, so no program array is overrun (how many Windows writes: to
  check, `followup-meter-2ch-*`). ChannelCount 0 stays refused. With
  fewer bytes than the 20 of `XAUDIO2FX_VOLUMEMETER_LEVELS`, Windows
  answers S_OK from 1 byte (r4's probe `fx-meter-param-sizes 1,...,128`;
  under minwine the probe printed `20,...,128`): minwine answers S_OK and
  writes nothing (what Windows writes then: to check).
- One effect object in two chains at once: Windows accepts the second
  chain (r4's fixture `meter-shared 0`) and the process then faulted
  (exit 0xC0000005 before its next line). minwine keeps D560 item 4's
  refusal (`XAUDIO2_E_INVALID_CALL`): a recorded difference that turns
  Windows' later fault into a refused call. The fixture asks it under
  minwine only. The meter's SetEffectParameters (r1, r3 and r4's probe
  faulted around it) is likewise asked under minwine only.
- r4 answers as minwine already did: GetEffectParameters with 0 bytes
  refused, GetEffectState of index 1 writes nothing, a chain entry with a
  NULL effect refused, CopyrightInfo 35 characters (minwine's is FAudio's
  line, D560's recorded difference).

**7. Found by running the probe under minwine** (slice 6, release
DLLs, inside the audio-loopback profile; `target/m9/task-34/logs/
s6-probe-under-minwine-stdout.txt`, compared key by key with r4 in
`s6-probe-compare-r4.txt`: 808 common keys; after this entry's changes
every key of `com`, `adpcm2`, `matrix`, `filter`, `graph` and `perf2`
equals Windows'; the 59 that differ are recorded differences (xWMA,
sessions' enumerator, the other engine's send, D554's flush and callback
threads, copyright length, latency, F3DAudio, the custom XAPO, a
callback's DestroyVoice and Release), timing lines, or `master-ch-64`
below; `x3d-calc-null-matrix`, also below, now matches):
- `x3d-calc-null-matrix`: Windows faults (r1, r4); minwine's release
  build did not, because the facade's read of the matrix pointer (D560
  item 6) was unused and optimized away. The read is now kept
  (`black_box`), so a NULL matrix faults in the program as on Windows.
- `master-ch-64`: Windows makes a 64-channel mastering voice (r1, r4
  `0x0 set`); minwine answers `AUDCLNT_E_UNSUPPORTED_FORMAT` (0x88890008),
  because minwine's shared-mode WASAPI client (Tasks 31 and 32, D468)
  refuses a 64-channel float format at Initialize, so D554 item 5's
  "minwine answers the same" does not hold for 64 channels (1, 2 and 6, the
  fixture's, do). A recorded difference; a mastering
  voice of another channel count needs a conversion stage between FAudio
  and the client (owner: Task 48's device matrix, or a later task).

**8. The fixture** (`m9_xaudio2`): `nocom` gains r3's `com` answers (an
STA thread's mastering voice, a second one refused and the other methods
from a thread without COM, the implicit MTA a program thread holds, and
the [minwine] `internal-mta-only` line); a new `matrix` family checks item
3's and item 5's answers and a started voice's filter ([minwine]); `fx`
follows item 6 with r4's expectations; `params` expects the one-pole
default. The probe gains a `followup` family (after `custom-xapo`, before
`lifetime-callback`) for this entry's to-check points; the existing keys
are unchanged.

**Amends** D550 item 2 (minwine's own threads are marked), D556 (block
sizes, PlayBegin and LoopBegin), D557 (the implicit MTA and the order),
D558 items 4 to 8 and D560 items 4 and 5 as above.

**What this rules out.**
- An unused guest read that a release build drops where Windows faults.
- Refusing a caller in an implicit MTA that a program thread holds; and
  counting minwine's own threads as the program's MTA.
- FAudio given a NaN or infinite level, a NaN ratio, an out-of-range
  reverb parameter or a filter type above 3.
- GetFilterParameters, GetOutputFilterParameters or GetEffectState
  answering a value no pass has applied.
