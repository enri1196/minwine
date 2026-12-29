# D554. M9 Task 34: native probe run r1's answers (amends D549, D550, D551, D552)

- **Status:** active
- **Recorded:** 2026-11-29
- **Milestone:** M9
- **Amended by:** D556, D557, D558, D560, D1602, D1603
- **Superseded by:** —

**Decision.** Native run r1 of `m9_xaudio2_probe` (workflow run
46284068247, Windows Server 2025 with VB-CABLE, filed unedited in
`docs/m9-evidence/task34-xaudio2-probe-r1-windows/`: 677 `observe` lines,
`observe done`, exit 0) settles the "to check (probe)" points of D549 to
D552 below. Each item names the `observe` keys, Windows' answer and what
minwine does: Windows' answer, or a recorded difference with its reason.
What r1 did not observe stays **to check**, with what a later run must
observe. Recorded before the code of slice 3. Which slice implements each
answer is in Task 34's execution record; the answer itself is decided here.

**Context.** The probe's conventions (its header): an out pointer prints
`null`, `untouched` or `set`; threads print as `t0` (the family's own
thread) and `t1`, `t2`... in the order first seen; `#N` after a callback is
the engine's OnProcessingPassStart count at that call. Every IXAudio2,
voice, callback and IXAPO slot the probe called through llvm-mingw's
headers answered without an unexpected fault, so those headers' order of
the slots it called is Windows' order; the guest vtables still come from
Microsoft's `xaudio2.h` order (D549 item 1), which agrees.

**1. Exports (D549 item 2, `exports`).** Windows exports all ten names,
ordinal base 1, by name and ordinal: XAudio2Create 1, CreateAudioReverb 2,
CreateAudioVolumeMeter 3, CreateFX 4, X3DAudioCalculate 5,
X3DAudioInitialize 6, CreateAudioReverbV2_8 7, XAudio2CreateV2_9 8,
XAudio2CreateWithVersionInfo 9, XAudio2CreateWithSharedContexts 10
(`exports-xaudio2_9 1 10 10`, `export-xaudio2_9 N`); no DllGetClassObject or
DllCanUnloadNow. `xaudio2_8.dll` loads, `xaudio2_7.dll`, `x3daudio1_7.dll`
and `xapofx1_5.dll` do not (`loads-*`).
- minwine's `exports.def` gives the eight implemented names at Windows'
  ordinals (1 to 7 and 9). Ordinals 8 and 10 stay absent, as D549 decided
  (undocumented signatures; GetProcAddress NULL): a recorded difference.
- CreateAudioReverbV2_8 exists, so its row stays (D549's alternative of
  moving it to `POST` does not apply).
- No `xaudio2_8.dll` (D549 item 1 stands): a recorded difference; the
  ledger has no row for it.

**2. XAudio2Create and XAudio2CreateWithVersionInfo (D549 item 2,
`create`).** Flags 0, `XAUDIO2_DEBUG_ENGINE` (1) and `XAUDIO2_1024_QUANTUM`
(0x8000): S_OK. `XAUDIO2_NO_VIRTUAL_AUDIO_CLIENT` (0x10000), 2 and
0x80000000: `XAUDIO2_E_INVALID_CALL` (0x88960001), `*ppXAudio2` untouched.
Processors 0, 1, 0xFFFFFFFF and 0x80000000: S_OK. NULL `ppXAudio2`:
`XAUDIO2_E_INVALID_CALL`. Every `ntddiVersion` tried (0, 0x06020000,
0x0A000000, 0x0A000006, 0x0A00000C, 0xFFFFFFFF): S_OK. A thread without
COM: S_OK (`create-nocom`).
- minwine answers the same: flags outside {1, 0x8000} and a NULL out are
  `XAUDIO2_E_INVALID_CALL`; every processor is accepted and kept for
  GetProcessor; `ntddiVersion` is ignored; the caller's COM state is not
  read (the engine thread has its own MTA, D550 item 2).
- `XAUDIO2_DEBUG_ENGINE` changes nothing (FAudio's Release build, D549
  item 3). `XAUDIO2_1024_QUANTUM` is passed to FAudio (D550 item 2's 21.33
  ms quantum). What Windows' GetProcessingQuantum answers with it is
  **to check** (a later run: `ext-quantum` on an engine made with 0x8000).

**3. QueryInterface and IXAudio2Extension (D549 item 3, `create`).**
IXAudio2 2.9's IID: S_OK, the same pointer. IUnknown and IXAudio2Extension:
S_OK, a pointer other than the IXAudio2 one. The 2.8 and 2.7 IIDs,
IMarshal, IAgileObject and a random IID: `E_NOINTERFACE`, `*ppv` NULL. A
NULL `ppv`: `XAUDIO2_E_INVALID_CALL`. One count for all of them
(`refs-addref 2`, `3`, `refs-release 2`, `1`, `refs-final 0`).
IXAudio2Extension::GetProcessingQuantum: numerator 1, denominator 100, with
and without a mastering voice (`ext-quantum-no-master-values 1 100`,
`ext-quantum 1 100`); GetProcessor: the processor given at creation
(0xFFFFFFFF, `ext-processor-value`).
- *Amends D549 item 3*: IXAudio2Extension is provided. Its quantum is the
  fraction of a second (1/100), not frames over the mastering rate as D549
  guessed. The engine object has three interface pointers (IXAudio2,
  IUnknown, IXAudio2Extension) sharing one count; NULL `ppv` is
  `XAUDIO2_E_INVALID_CALL`.

**4. Engine callbacks and calls without a mastering voice (`create`).**
RegisterForCallbacks: S_OK, the same object again S_OK, NULL
`XAUDIO2_E_INVALID_CALL`. No engine callback without a mastering voice
(`passes-no-master 0`). StopEngine and StartEngine (S_OK) and
CommitChanges(`XAUDIO2_COMMIT_ALL`) (S_OK) without one. UnregisterForCallbacks
with NULL or an unknown object, SetDebugConfiguration with a structure or
NULL: return, no fault.
- minwine answers the same. A second registration of a registered object
  is S_OK and keeps one entry; whether Windows then calls it twice is
  **to check** (a later run: count OnProcessingPassStart of a callback
  registered twice).

**5. Mastering voices (D549 item 6, `mastering`).** Default: S_OK, 2
channels at 48000 Hz (the endpoint's mix format), channel mask 0x3.
GetVoiceDetails' CreationFlags and ActiveFlags: 0x20000 for NULL without
`XAUDIO2_NO_VIRTUAL_AUDIO_CLIENT` (`master-default-details`), 0 with that
flag and 0 for every endpoint ID. A second mastering voice:
`XAUDIO2_E_INVALID_CALL`, untouched. Flags 1 and 0x80000000:
`XAUDIO2_E_INVALID_CALL`. Channels 1 (mask 0x4), 6 (0x60F), 64 (0x0):
S_OK; 65: `XAUDIO2_E_INVALID_CALL`. Rates 1000, 44100, 200000: S_OK; 999
and 200100: `XAUDIO2_E_INVALID_CALL`; 44101 reads back 44100 and 22050
reads back 22100. `AudioCategory_Other`: S_OK; category 0xFF:
`E_INVALIDARG`. NULL out: `XAUDIO2_E_INVALID_CALL`. Device IDs: `""`,
`"xyz"`, `"1"` and the default capture endpoint's ID: `E_INVALIDARG`; a
well-formed unknown ID: `0x80070490` (`HRESULT_FROM_WIN32(ERROR_NOT_FOUND)`);
each active render endpoint by its ID, and by its ID in upper case: S_OK.
GetVoiceDetails(NULL): no fault; GetChannelMask(NULL): an access
violation.
- minwine answers the same: the rate is checked against [1000, 200000]
  first, then rounded to the nearest multiple of 100 (half up); channels
  are checked against [1, 64]; the mask is r1's for 1, 2 and 6 channels
  (0x4, 0x3, 0x60F) and 0 above 8; for 3, 4, 5, 7 and 8 channels minwine
  gives `KSAUDIO_SPEAKER_*`'s 2.1, quad, 4.1, 6.1 and 7.1 surround masks
  (0xB, 0x33, 0x3B, 0x70F, 0x63F) until a run shows Windows' (**to
  check**). GetVoiceDetails reports 0x20000 for a NULL device
  without the flag, as Windows does: an undocumented value, copied because
  a program may compare details it read back. GetChannelMask writes through
  the program's pointer, so NULL faults in the program as on Windows.
- With no default render endpoint, and when the default changes, Windows'
  answers are **to check** (r1's runner had a default: a run with
  `audio=none`, and Task 48's matrix).

**6. The session (D550 item 2, `session`).** XAudio2's stream belongs to
the process's default session on the default render endpoint
(`*-is-default-session-1 yes`, `mine=1`): inactive with only an engine,
active with a mastering voice, inactive after StopEngine, after the
mastering voice is destroyed and after the engine's last Release; active
with `XAUDIO2_NO_VIRTUAL_AUDIO_CLIENT` too. The session's
ISimpleAudioVolume takes 0.5 (`session-volume-after 0.500000`); the
mastering voice's own volume stays 1.0.
- *Amends D550 item 2*: StopEngine stops the engine's client
  (`IAudioClient::Stop`) and StartEngine starts it again, so the session
  goes inactive as on Windows; the stream does not run silent while the
  engine is stopped. Destroying the mastering voice releases the client.
  The session's volume is mmdevapi's (Task 32); XAudio2 adds nothing.

**7. Source voice formats and flags (D549 item 4, `formats`).**
- Accepted: PCM 8, 16, 24 and 32 bits; float 32 bits; 1 to 64 channels;
  1000 to 200000 Hz; `WAVE_FORMAT_EXTENSIBLE` (cbSize 22) with the PCM
  subformat at 16, 24 and 24-in-32 bits, the float subformat, mask 0 and
  5.1; the WMAUDIO2 subformat; xWMA (`WAVE_FORMAT_WMAUDIO2` 0x161 and
  `WMAUDIO3` 0x162).
- Refused with `XAUDIO2_E_INVALID_CALL`, out untouched: PCM 12 bits, float
  16 and 64 bits, 0 and 65 channels, rates 999 and 200001, tags 0 and
  0xFFFF, `nBlockAlign` or `nAvgBytesPerSec` that disagree with the
  format, an extensible mask naming fewer speakers than channels, cbSize
  10, the ADPCM and unknown subformats, XMA2 (0x166), a NULL format, and
  all five `WAVE_FORMAT_ADPCM` formats tried (mono, stereo, 1000 samples
  per block, 3 channels, 3 coefficients; `src-adpcm-*`,
  `buf-adpcm-voice`).
- minwine accepts exactly the PCM and float set above and refuses the rest
  with `XAUDIO2_E_INVALID_CALL`, out untouched. *Amends D549 item 4*:
  - MS-ADPCM is refused: r1 refused every ADPCM format the probe made,
    including the standard ones (512-byte blocks of 1012 samples). Whether
    Windows takes any ADPCM format is **to check** (a later run: block
    sizes of 32 to 512 samples).
  - xWMA and the WMAUDIO2 subformat: Windows accepts them; minwine refuses
    with `XAUDIO2_E_INVALID_CALL` and `restriction xaudio2-xwma`, a
    recorded difference (no WMA decoder, D549 item 4).
  - XMA2: Windows refuses it too, with `XAUDIO2_E_INVALID_CALL`, so
    minwine's answer is the same and no restriction line is written.
- `MaxFrequencyRatio`: 0, negative, below 1/1024 and above 1024 are
  refused; 1/1024 to 1024 accepted, and the voice's ratio then reads
  min(1, MaxFrequencyRatio) (`src-maxratio-min-ratio 0.000977`).
- Flags: `XAUDIO2_VOICE_NOPITCH` (2), `NOSRC` (4) and `USEFILTER` (8)
  accepted; GetVoiceDetails reports NOSRC as 0x6 (NOSRC implies NOPITCH);
  with NOPITCH GetFrequencyRatio writes nothing. `XAUDIO2_VOICE_MUSIC`,
  `NOSAMPLESPLAYED`, `PLAY_TAILS` and unknown bits are refused at
  creation; NOSRC at a rate other than the mastering voice's is refused.
- Sends: a submix, the mastering voice, two different targets, an empty
  list and a send with `XAUDIO2_SEND_USEFILTER` are accepted; a bad send
  flag, the same target twice, a NULL list with a count, and a source
  voice as target are refused. A voice of another engine faults on Windows
  (`src-send-other-engine fault 0xc0000005`); minwine answers
  `XAUDIO2_E_INVALID_CALL` (a recorded difference: the facade checks the
  voice's engine before anything is read).
- Submix voices: as mastering voices for channels and rates (44101 reads
  back 44100, 200001 refused), USEFILTER accepted, NOPITCH refused, any
  processing stage accepted.

**8. Buffers (D549 item 7, D551 item 1, `buffers`).** On a 16-bit mono
voice (a 960-byte buffer of 480 frames):
- 64 buffers queue, the 65th is `XAUDIO2_E_INVALID_CALL`.
- Refused with `XAUDIO2_E_INVALID_CALL`: AudioBytes 0, NULL data (with or
  without bytes), bytes not a whole number of blocks, more than
  `XAUDIO2_MAX_BUFFER_BYTES`, any flag but `XAUDIO2_END_OF_STREAM`, a NULL
  buffer, an `XAUDIO2_BUFFER_WMA` on a PCM voice.
- Play region: PlayBegin must be below the buffer's frames and PlayBegin +
  PlayLength at most its frames (PlayLength 0: to the end).
- Loop region: LoopBegin or LoopLength non-zero with LoopCount 0 is
  refused; LoopCount up to 255 (`XAUDIO2_LOOP_INFINITE`) accepted, 256
  refused; the loop's end (LoopBegin + LoopLength, LoopLength 0: the play
  region's end) must be above PlayBegin and at most the play region's
  end; LoopBegin below PlayBegin is accepted (`buf-loop-before-play`).
- GetState: a fresh voice 0/0/0; with buffers queued and not started,
  the first buffer's context; `XAUDIO2_VOICE_NOSAMPLESPLAYED` leaves
  SamplesPlayed untouched. FlushSourceBuffers on a stopped voice leaves
  the queue as it is until the next pass (`buf-state-after-flush`
  queued=64, 50 ms later 0); on a playing voice the current buffer keeps
  playing (`buf-state-after-flush-playing-50ms` queued=1).
- Stop and Start with flag 1: `XAUDIO2_E_INVALID_CALL`; Stop with
  `XAUDIO2_PLAY_TAILS`: S_OK. Discontinuity, ExitLoop (now or with a set)
  and CommitChanges of a set: S_OK.
- minwine answers the same (D551 item 1's "to check" is these rules).
  D551 item 3 (a program that frees a queued buffer) is not a probe point
  and stays open for its own entry.

**9. Callbacks (D550 items 6 and 7, D552 item 1, `callbacks`).**
- Per pass, in this order (`cb-sequence`): OnProcessingPassStart; per
  voice OnVoiceProcessingPassStart, then OnBufferStart, OnLoopEnd,
  OnBufferEnd and OnStreamEnd where they fall, then
  OnVoiceProcessingPassEnd; OnProcessingPassEnd. Passes run with no
  voice playing (`cb-engine-first`) and a started voice with no buffer
  still gets its pass callbacks (`cb-counts` vps=35 vpe=35 ps=35 pe=35).
- OnVoiceProcessingPassStart's BytesRequired is 0 while queued data
  covers the pass and one quantum's bytes (960) when nothing is queued
  (`cb-last-bytes-required 960`); FAudio's computation gives the same.
- Buffer ends: a 4800-frame buffer (ten quanta) ends in pass 10
  (`be:1@t1#10`) and the next buffer starts in pass 11 (`bs:2@t1#11`); the
  last loop of a buffer of five quanta played three times ends with its
  OnBufferEnd and OnStreamEnd in pass 25, OnLoopEnd in passes 15 and 20.
  FAudio ends a buffer in the pass that asks for a frame past it (D553),
  so under minwine a buffer that ends exactly on a pass boundary ends one
  pass later (with the next buffer's OnBufferStart in the same pass): a
  recorded difference of FAudio's decoder, which minwine does not edit.
  The order of the callbacks is the same.
- Threads: every callback but one ran on a thread other than the
  program's (`t0`), and Windows used more than one (`cb-threads 3`;
  `le:2@t2#20`; the flush trace's `t3`): XAudio2's processing runs on
  worker threads, not one fixed thread. *Amends D552 item 1*: the fixture
  checks that no callback runs on the calling thread and that one pass's
  callbacks share a thread, not that there is one engine thread. minwine
  runs every pass on the engine's one thread (D550 item 6), which is
  within Windows' observed behaviour.
- After StopEngine no callback (`cb-after-stop-engine 0 0`); after
  StartEngine passes resume. After UnregisterForCallbacks no engine
  callback; after DestroyVoice no voice callback; DestroyVoice took under
  0.1 ms. RegisterForCallbacks from OnProcessingPassStart:
  `XAUDIO2_E_INVALID_CALL` (`cb-register-in-callback`). minwine answers
  the same.
- FlushSourceBuffers on a stopped voice with the engine running: no
  OnBufferEnd before it returns, both flushed buffers' OnBufferEnd in one
  later pass on the processing thread (`cb-flush-stopped-trace
  be:3@t3#49 be:4@t3#49`); FAudio defers them to the next pass the same
  way. With the engine stopped: OnBufferEnd came on the calling thread,
  `t0` (`cb-flush-engine-stopped-trace be:5@t0#58`), apparently inside
  FlushSourceBuffers, and not again after StartEngine. minwine delivers it
  in the first pass after StartEngine, on the engine thread: a recorded
  difference until a later slice calls the program's callback from the
  flushing thread (that needs a callback context on a program thread).
- DestroyVoice from OnBufferEnd (`lifetime-callback`): it returned at
  once and the voice was not destroyed: it kept playing and its callback
  got 31 more calls in 100 ms (`lifetime-cb-calls-after-destroy 31`,
  `lifetime-cb-counts active-src=1`). minwine keeps D550 item 7 instead:
  the voice is destroyed at the end of the pass and gets no further
  callback. A recorded difference: the call is documented as invalid, and
  a program that frees its callback object after DestroyVoice returns
  would fault on Windows; minwine never calls a destroyed voice's
  callback object.
- The engine's last Release from OnProcessingPassEnd returned 0 and no
  pass followed (`lifetime-cb-release-*`, `passes-after-release 0`): D550
  item 7's deferral gives the same.

**10. Later slices' families** (answers decided here, implemented with
their slots):
- *Operation sets* (`opsets`): GetVolume returns the value most recently
  set even before its set is committed (`op-volume-before-commit
  0.500000`), as XAudio2's documentation says; GetFrequencyRatio returns
  the applied ratio (`op-ratio-before-commit 1.000000`, 1.5 after the
  commit); a committed set takes effect with the engine stopped
  (`op-volume-commit-stopped 0.125000`); Start with a set takes effect at
  the commit; `XAUDIO2_INVALID_OPSET` is `XAUDIO2_E_INVALID_CALL` for a
  method and for CommitChanges; committing a set whose voice was destroyed
  is S_OK. FAudio's GetVolume returns the applied volume, so the facade
  keeps the last value set per voice (amends D549 item 3's mapping);
  whether StopEngine itself commits pending sets is still **to check** (r1
  committed explicitly).
- *Parameters* (`params`): volumes within ±2^24 accepted, beyond refused
  and the old value kept; SetFrequencyRatio clamps to [1/1024,
  MaxFrequencyRatio] and answers S_OK (`par-ratio-0-get 0.000977`);
  SetSourceSampleRate 0 and 300000 refused; SetChannelVolumes with a count
  other than the voice's channels or a NULL array refused; SetOutputMatrix
  with NULL destination (the only send) S_OK, wrong counts or a voice that
  is not a send refused; SetFilterParameters without `USEFILTER` refused
  and GetFilterParameters then writes nothing; filter frequency in [0, 1]
  and 1/Q in (0, 1.5], types 0 to 5; SetOutputFilterParameters without
  `SEND_USEFILTER` refused; SetOutputVoices refuses the voice itself, a
  same-stage submix, a cycle and a source voice, and accepts NULL and an
  empty list; the mastering voice's SetVolume works and its
  SetOutputVoices is refused. All `XAUDIO2_E_INVALID_CALL`.
- *Lifetime* (`lifetime`): DestroyVoice of a voice that is still a send
  target, or of the mastering voice while voices send to it, returns and
  does nothing (the voice stays usable); the engine's last Release with
  voices alive returns 0 and takes them. 200 create/destroy cycles while a
  voice plays: no failure.
- *Effects* (`effects`): the effect objects answer IUnknown (the same
  pointer), IXAPO (the same pointer) and IXAPOParameters (another
  pointer), not the 2.7 IXAPO IID; GetRegistrationProperties as listed
  (`fx-*-reg`); CreateFX with a legacy or unknown CLSID answers
  `E_OUTOFMEMORY` (0x8007000E), out untouched; a NULL out faults;
  GetEffectParameters accepts every size from 1 to 128 on each effect
  (`fx-*-param-sizes`). The effects family ended in an access violation at
  the volume meter's parameter sizes (`family-exception-effects`), so the
  meter's sizes and the rest of that family are **to check**.
- *Performance* (`perf`): the counts of active and total source voices,
  resamplers and matrix mixes, nonzero cycles and memory, 0 glitches and
  XMA counts, a latency of 2076 samples at 48 kHz (43 ms). D550 item 2's
  buffer is four quanta (40 ms), the nearest whole number of quanta.
- *X3DAudio* (`x3daudio`): the instance bytes and the three reference
  calculations are the values FAudio's F3DAudio must reproduce (checked
  in its slice); a NULL instance or matrix faults.
- *A program's XAPO* (`custom-xapo`): Windows takes it (D549 item 5's
  refusal stays a recorded difference).

**What this rules out.**
- Answers made up where r1 observed Windows'.
- A single fixed callback thread as a requirement of the fixture.
- A silent stream while the engine is stopped.
- MS-ADPCM source voices until Windows is shown to accept some.
