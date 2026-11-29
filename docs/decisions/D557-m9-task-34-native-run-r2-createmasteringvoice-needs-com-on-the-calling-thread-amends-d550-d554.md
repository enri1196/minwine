# D557. M9 Task 34: native run r2: CreateMasteringVoice needs COM on the calling thread (amends D550, D554)

- **Status:** active
- **Recorded:** 2026-11-29
- **Milestone:** M9
- **Amended by:** D561
- **Superseded by:** —

**Decision.** IXAudio2::CreateMasteringVoice answers `CO_E_NOTINITIALIZED`
(0x800401F0), the out pointer untouched, when its calling thread has not
initialized COM, as Windows does in run r2. minwine's facade checks the
calling thread's apartment itself before it hands the work to the engine
thread, although that thread has its own MTA (D550 item 2). Recorded in
slice 4, before its code.

**Evidence.** Run r2 of `m9_xaudio2` (GitHub run 46290147775, the program
built from ab3d4ad, Windows Server 2025 24H2 build 26100.33828 with
VB-CABLE; filed unedited in
`docs/m9-evidence/task34-xaudio2-r2-windows/m9_xaudio2/`, commit 2ed41e4;
exit 255). The program never initializes COM on its thread (the probe's
families all did, `com_mta()`). Its lines:

    exports: ok
    create: ok
    differs mastering default got 2147746288 want 0
    differs mastering cat-bad got 2147746288 want 2147942487
    differs mastering text-id got 2147746288 want 2147942487
    differs mastering empty-id got 2147746288 want 2147942487
    differs mastering bogus-id got 2147746288 want 2147943568
    differs mastering ch1-44101 got 2147746288 want 0

2147746288 is 0x800401F0. Every later family that needs a mastering voice
failed its setup, and the closing ExitProcess from an engine callback never
ran (`FAIL exit-in-callback ...`): no mastering voice, so no pass. The
`create` family (XAudio2Create, QueryInterface, RegisterForCallbacks,
StartEngine, StopEngine and CommitChanges without a mastering voice) passed
without COM, as r1's `create-nocom` showed for XAudio2Create.

**The order of the answers.** In the same run the checks of `flags-1`,
`ch-65`, `rate-999`, `rate-200100` and `null-out` printed nothing, so
Windows answered them `XAUDIO2_E_INVALID_CALL` as r1 did, before the COM
check; `cat-bad` (category 0xFF) and the three device IDs answered
`CO_E_NOTINITIALIZED`, so the COM check comes before the category and the
device ID. minwine's order is: a NULL out, the flags, the channels and the
rate (`XAUDIO2_E_INVALID_CALL`); a call from a callback
(`XAUDIO2_E_INVALID_CALL`, D550 item 7); the calling thread's apartment
(`CO_E_NOTINITIALIZED`); the category (`E_INVALIDARG`); a second mastering
voice (`XAUDIO2_E_INVALID_CALL`); the effect chain; the device ID. Where the
second-voice check falls against the COM check is **to check** (probe
family `com`).

**How minwine reads the apartment.** The facade calls combase's
`CoGetApartmentType` on the calling thread. `CO_E_NOTINITIALIZED` is the
answer. A thread that is only in the implicit MTA (`APTTYPE_MTA` with
`APTTYPEQUALIFIER_IMPLICIT_MTA`) is answered `CO_E_NOTINITIALIZED` as well:
under minwine the implicit MTA exists in every process that has made an
XAudio2 engine or used mmdevapi, because minwine's own threads join the MTA
(the engine thread, D550 item 2; mmdevapi's notification worker, D481), so
"implicitly in the MTA" does not tell minwine whether the program made an
MTA. On Windows a program thread without COM, while another program thread
holds the MTA, is in the implicit MTA, and CoCreateInstance works there;
what Windows' CreateMasteringVoice answers then is **to check** (probe
family `com`), and until then minwine's refusal is a recorded difference
for that case only. A thread that called CoInitializeEx with either model
is accepted; `CoIncrementMTAUsage` alone gives only the implicit MTA and
is refused with it.

**Other methods.** r2 shows that XAudio2Create, QueryInterface,
RegisterForCallbacks, StartEngine, StopEngine and CommitChanges do not need
COM. CreateSourceVoice, CreateSubmixVoice and the voice methods on a thread
without COM (the mastering voice made on another, initialized thread) were
never called by r1 or r2, so minwine does not check COM for them; **to
check** (probe family `com`).

**Probe family `com`** (new; it runs right after `exports`, before any
family initializes COM, so no MTA exists in the process yet): on its own
thread without COM, XAudio2Create, CreateMasteringVoice (default, then
flags 1, then category 0xFF); on an MTA thread a mastering voice, then on a
second thread without COM: CreateMasteringVoice (a second voice: COM or
second-voice first), CreateSourceVoice, CreateSubmixVoice, a source voice's
SetVolume, Start and SubmitSourceBuffer, the engine's StartEngine; then a
third thread without COM while the MTA thread still holds the MTA (the
implicit MTA) on a fresh engine: CreateMasteringVoice; an STA thread:
CreateMasteringVoice.

**The fixture.** `m9_xaudio2` checks the refusal first (family `nocom`, on
its main thread before any COM call: a default CreateMasteringVoice
answers `CO_E_NOTINITIALIZED` and leaves the out pointer; flags 1 still
answers `XAUDIO2_E_INVALID_CALL`), then calls `CoInitializeEx(NULL,
COINIT_MULTITHREADED)` (ole32 resolved at run time, as the probe does)
before its mastering family.

**Amends** D550 item 2 (the engine thread's own MTA does not make the
caller's COM state irrelevant) and D554 item 2 ("the caller's COM state is
not read" holds for XAudio2Create only).

**What this rules out.**
- A mastering voice made for a thread that has not initialized COM.
- Reading the caller's COM state anywhere else until a native run shows
  Windows does.
