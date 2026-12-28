# D551. M9 Task 34: source buffers are read in place, as Windows does

- **Status:** active
- **Recorded:** 2026-11-29
- **Milestone:** M9
- **Amended by:** D554, D562, D1421
- **Superseded by:** —

**Decision.** FAudio reads a source buffer's audio data where the program
put it, without a copy, as XAudio2 does on Windows. The `XAUDIO2_BUFFER`
structure itself is copied at submit; its `pContext` comes back verbatim.
The data range is checked readable at submit. Task 34's instruction 3
("copy or otherwise safely retain guest audio payloads") is met by
"otherwise": the program owns the data until the buffer completes, as
Windows documents, and minwine keeps no copy of its own. Recorded before
any code of the task.

**Context.** Microsoft's pages (read 2026-11-29):
- XAUDIO2_BUFFER: the structure "can be freed as soon as the
  IXAudio2SourceVoice::SubmitSourceBuffer call it is passed to returns";
  the data it points to "can't be freed until the buffer completes (as
  signaled by the IXAudio2VoiceCallback::OnBufferEnd callback) or the
  voice is stopped or destroyed";
- SubmitSourceBuffer: the data "must remain valid until the buffer has
  been fully consumed by XAudio2".
A program may therefore keep writing into a submitted buffer, a common
pattern for looping or streaming buffers, and on Windows those writes are
heard. A copy at submit would freeze the data and change what such a
program plays. minwine runs the guest in the host process (D89), so FAudio
can read the guest's memory directly.

**1. At submit.** The facade copies the `XAUDIO2_BUFFER` (and refuses
`XAUDIO2_BUFFER_WMA`, D549 item 4) into the operation-115 arguments. The
runtime checks D549's limits and the play and loop regions as Windows
answers them (**to check (probe, `buffers`)**), then checks that
`[pAudioData, pAudioData + AudioBytes)` is readable guest memory with the
guarded probe of D92. Only then is the buffer given to
`FAudioSourceVoice_SubmitSourceBuffer`, with `pAudioData` unchanged and
`pContext` as an opaque value.
- An unreadable range fails the submit with `E_INVALIDARG` and a
  `minwine[guest]: restriction xaudio2-unreadable-buffer` line. This is a
  recorded difference: Windows does not check, and faults later on its
  processing thread when it reads the data. Failing at submit is the
  earlier, clearer answer; a program that relies on submitting an
  unreadable buffer is broken on Windows too.
- `pAudioData` NULL with `AudioBytes` 0, and the other zero-length and
  unaligned cases, answer what the probe shows Windows answers.

**2. While queued.** FAudio decodes from the program's memory inside the
engine pass (D550 item 6), on the engine thread, while the voice's buffer
lock is held. Writes the program makes meanwhile from another thread race
with that read exactly as they race with Windows' processing thread;
minwine adds no lock and no ordering. FAudio keeps a copy of a block only
where its own decoder needs whole blocks across buffers
(`save_unaligned_end_data`, MS-ADPCM's unaligned tails); that is FAudio's
decoding, not a retention of the buffer.

**3. A program that frees a queued buffer.** This is invalid on Windows
too (the pages above). Under minwine the engine thread then faults inside
FAudio's decoder, that is, in host code during a gate call. Slice 3 must
determine, with codegraph on `sys::signals` (its fault classification and
the gate's host-code faults), what minwine does then, and record it as an
entry before the code. The target is what an unhandled fault on Windows'
processing thread does: the process ends with `STATUS_ACCESS_VIOLATION`
(0xC0000005) as its exit code, after the program's unhandled-exception
filter if it set one. Whether a guest exception frame can be raised from a
fault in host code, or the process must end directly with that status,
is the question slice 3 answers; a host crash (a signal that kills the
process without that exit code) is not acceptable.

**4. After the buffer completes.** After OnBufferEnd, after
FlushSourceBuffers' OnBufferEnd for each flushed buffer, after Stop has
taken effect, or after DestroyVoice returns, FAudio no longer reads the
data, so the program may free it: DestroyVoice's page promises this, and
D550 item 7 keeps it when DestroyVoice is deferred from a callback (the
voice is destroyed before the engine thread leaves the pass, and no other
pass runs in between).

**What this rules out.**
- A copy of the audio data at submit, which would change what programs
  that write into queued buffers play.
- A host pointer or a translated pointer in place of `pAudioData`.
- Reading `pContext` or passing it anywhere but back to the program.
