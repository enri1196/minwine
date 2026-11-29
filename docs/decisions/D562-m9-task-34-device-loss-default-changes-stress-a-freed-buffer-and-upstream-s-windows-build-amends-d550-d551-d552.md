# D562. M9 Task 34: device loss, default changes, stress, a freed buffer and upstream's Windows build (amends D550, D551, D552)

- **Status:** active
- **Recorded:** 2026-11-29
- **Milestone:** M9
- **Amended by:** D563
- **Superseded by:** —

**Decision.** Slice 6 settles D550 item 2's device loss, D552 item 4's
stress, D551 item 3's freed buffer and D552 item 3 (b)'s Windows build of
FAudio's upstream test program as below. No native run observes device
loss or a default change (the hosted runner has no hotplug, D477 item 2),
so items 1 and 2 follow Microsoft's pages and D550; their answers after
the error are minwine's decisions, marked **to check** (Task 48's device
matrix). Recorded in slice 6 together with its code, for the main
session's review.

**1. Device loss** (D550 item 2). Microsoft's *XAudio2 Error Codes* page
describes `XAUDIO2_E_DEVICE_INVALIDATED` (0x88960004) as an audio device
that became unusable through being unplugged or some other event, and
*IXAudio2EngineCallback::OnCriticalError* as called when a critical error
occurs that requires XAudio2 to be closed down and restarted. When the
mastering voice's WASAPI client answers `AUDCLNT_E_DEVICE_INVALIDATED`
(GetCurrentPadding or GetBuffer; a fixed client whose endpoint went, D497):
- the engine thread calls each registered engine callback's
  OnCriticalError(`XAUDIO2_E_DEVICE_INVALIDATED`) once, in the order of the
  engine's list, on the engine thread, as from inside a pass (so a Release,
  DestroyVoice or UnregisterForCallbacks made there is handled as D550
  item 7 and D555 handle them in callbacks: deferred, or at once for
  Unregister);
- no pass runs afterwards (no OnProcessingPassStart, no voice callback;
  queued buffers stay queued, GetState answers), and the client's event is
  no longer waited on;
- StartEngine answers `XAUDIO2_E_DEVICE_INVALIDATED` (to check; StopEngine,
  CommitChanges and the voice calls answer as before);
- DestroyVoice of the mastering voice releases the lost client and
  clears the loss, so a new mastering voice may be made (minwine's choice,
  not exercised by a case; the pages tell the program to tear XAudio2
  down and make it again, which the case does); Release of the engine
  ends it without waiting on the lost client.
A default-following engine (NULL device, a virtual client,
ActivateAudioInterfaceAsync, D550 item 2) follows the default through
mmdevapi (D494) and reports nothing when it moves: its passes go on and no
OnCriticalError is made (whether Windows reports anything there: to
check).

**2. The case** `m9_xaudio2_hotplug` (audio-loopback, self-checking, no
native mode): the hotplug sink is added at 1000 ms and removed at
2500 ms; two engines with fixed clients on its endpoint ID get one
OnCriticalError per registered callback off the program's thread with no
pass after it, StartEngine answers the error, GetState, DestroyVoice and
Release work within 2 s, and the second engine is released from inside
its OnCriticalError with no later callback. A default-following engine
plays left 440 Hz on the test sink, left 550 Hz while the hotplug sink is
the default (5.2 s to 7.2 s) and left 660 Hz after the test sink is the
default again; xtask checks the two test-sink tones and the silence
around them (the 550 Hz tone must be absent).

**3. Stress** (D552 item 4). Case `m9_xaudio2_stress` (audio-loopback,
silence, no native claim): 300 source voices made, given three buffers,
started and destroyed (half at once, buffers still queued) while four
voices loop, every tenth through a submix destroyed while sent to (it
stays, r1) and after; 40 voices destroyed from their own OnBufferEnd and
10 engines released from OnProcessingPassEnd (minwine's deferral, D550
item 7, D555; skipped natively, where Windows keeps calling such a voice
and its Release there never returns, D554 item 9, D560 item 7); 20
engines released while two voices each play with buffers queued; 40
engines made with a mastering voice and released. After each, no callback
object may be called again and each family has a time bound (10 to 20 s).
The runtime's tables are churned the same way by a host test
(`runtime::dispatch::tests::xaudio2::task_34_xaudio2_churn_and_r3_answers`).

**4. A freed queued buffer** (D551 item 3). Read with codegraph:
`sys::signals::on_fault` treats a fault in host code during a gate call
(`park::in_host()`, or a RIP outside the guest range) as fatal:
`fatal()` publishes the terminal status (`terminal::select(Fault, code)`),
writes `minwine: unhandled SIGSEGV at rip=..., fault address ... (in host
code); exiting with 0xC0000005` and `_exit`s with that status
(`status_for(SIGSEGV)` is STATUS_ACCESS_VIOLATION). FAudio's read of a
buffer the program freed is such a fault: the engine thread is inside its
PASS gate call. So the process ends with STATUS_ACCESS_VIOLATION, as an
unhandled access violation on Windows' processing thread ends it, never a
hang or another status; no change to `sys` is needed. Recorded
difference: the program's unhandled-exception filter
(SetUnhandledExceptionFilter) and vectored handlers are not run, since no
guest exception frame can be raised from host code (D75, D76). Case
`m9_xaudio2_freed` (audio-loopback): a 2 s buffer of silence in a
VirtualAlloc block is freed with VirtualFree(MEM_RELEASE) after its
OnBufferStart; `expect-exit = 0xC0000005` and `stderr-has = minwine:
unhandled SIGSEGV`.

**5. FAudio's `tests/xaudio2.c` as a Windows program** (D552 item 3 (b)):
not feasible unmodified. Built with llvm-mingw 20261006's
`x86_64-w64-mingw32-clang` against its own headers (the `_WIN32` path:
`xaudio2.h`, `xaudio2fx.h`, `xapo.h`, `xapofx.h`), it fails to compile:
the program uses XAudio2 2.7's interfaces (`IXAudio27`,
`IXAudio27SourceVoice`, `IXAudio27_*` macros), which llvm-mingw's
`xaudio2.h` does not declare. And even built against headers that do, it
would test nothing of minwine: its `main` creates XAudio2 2.7 with
`CoCreateInstance(CLSID_XAudio27)` and XAudio2 2.8 with
`LoadLibraryA("xaudio2_8.dll")`, both outside D549's scope (minwine ships
only `xaudio2_9.dll`), so it would print "XAudio2.7 not available, tests
skipped" and "XAudio2.8 not available, tests skipped". Making it load
`xaudio2_9.dll` would be an edit, which D552 rules out. D552 item 3 (a),
the host build against the pinned core (`cargo xtask faudio-tests`, 1159
tests passed), stands alone. Provenance of the file checked: FAudio 26.11
(commit `0c423758079863fc3044ba26dd00fc89c41f469e`), `tests/xaudio2.c`,
zlib licence, "Copyright (c) 2015-2018 Andrew Eikum for CodeWeavers,
Copyright (c) 2018 Masanori Kakura", SHA-256
`f8d1bf6c210ad420b0796c330dcde7c22e2085e14acea61f1281415dc752f663`.

**Amends** D550 item 2 (device loss as built), D551 item 3 (settled), D552
items 3 (b) and 4 (settled as above).

**What this rules out.**
- A callback after OnCriticalError other than those it makes itself, or a
  second OnCriticalError for one loss.
- A hang or a status other than STATUS_ACCESS_VIOLATION when a queued
  buffer is freed.
- Editing FAudio's test program to load `xaudio2_9.dll`.
