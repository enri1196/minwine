# D474. M9 Task 31: stream model details: capacity, channel masks, counters and stream events (amends D468)

- **Status:** active
- **Recorded:** 2026-11-27
- **Milestone:** M9
- **Amended by:** —
- **Superseded by:** —

**Decision.** Task 31 slice 3 implemented D468's stream model as amended
by D473. It settled six questions that D468 left open; this entry records
the answers. Everything else stands as D468 says.

**1. Capacity.**
- *Too small.* A request below one SDL device buffer, converted to the
  stream's rate, is raised to that minimum, and 0 asks for the minimum.
  Windows behaves the same way: `IAudioClient::Initialize` documents that
  the buffer it allocates is at least as large as asked.
- *Too large.* A request above two seconds at the stream's rate is
  refused, with the minimum and maximum in the answer. So is a stream whose
  device buffer is itself longer than two seconds.
- *The answer.* The open answers the capacity actually given, so the
  caller (Task 32: `GetBufferSize`) reports the real figure.

**2. Channel masks.** SDL orders the channels of each layout the way
Windows orders its speaker bits. So any mask that fits SDL's layout for
its channel count needs no channel map:
- mono is FC;
- stereo is FL FR;
- quad is FL FR BL BR;
- 5.1 is FL FR FC LFE BL BR;
- 7.1 is FL FR FC LFE BL BR SL SR.

The other rules:
- *6 channels with SL/SR.* SDL documents that its 6-channel layout's last
  two channels may be SL/SR, so KSAUDIO_SPEAKER_5POINT1_SURROUND (0x60F) is
  accepted with a channel map.
- *Refused,* because SDL's layout for that channel count lacks the
  speaker (D468):
  - mono given as FL;
  - 3 channels as FL FR FC (SDL's 3-channel layout is FL FR LFE);
  - KSAUDIO_SPEAKER_SURROUND (0x107);
  - the obsolete 7.1 mask (0xFF).

  Tasks 32 to 34 may add documented downmixes under their own decisions,
  but never a silent drop.
- *Mask bits and channel count.* When a mask sets more bits than there
  are channels, the extra high bits are ignored, as Microsoft documents
  for `dwChannelMask`. A mask with fewer bits than channels is refused.
- *No order given.* A mask of 0 (`SPEAKER_DIRECTOUT`), or no mask at all,
  takes SDL's order.

**3. Counters across Reset.** Reset zeroes `written`, `consumed`,
`delivered` and `captured` and starts a new epoch (D468). Underflows,
silent frames, overflows, discontinuities and reroutes are not zeroed:
they count over the stream's whole life, which keeps them useful as
evidence. Each status still carries its epoch.

**4. A failed read copy.** When the guest's buffer turns out not to be
writable, the frames already taken from SDL are lost. The next read
reports a discontinuity, and it is counted. Nothing is put back into
SDL's queue.

**5. Stream events.** The runtime keeps one stream table per process.
- *Reaching it.* The audio waker (D467, after a pump, on the owner thread,
  with no lock held) passes the platform's stream records to it. Applying
  them takes only the table's slot lock and sets per-stream flags. It never
  makes an SDL call and never takes a stream's own lock, so the main thread
  cannot wait behind a stream call.
- *Which records count.*
  - A device loss invalidates the fixed stream it names.
  - A format change on a following stream, or a change of the default in
    its direction, marks it rerouted. The platform now queues a
    default-change stream record for that, because SDL moves a following
    stream silently when the formats are equal.
- *When records were dropped.* If the record queue overflowed, each fixed
  stream whose SDL instance is no longer the active one for its GUID is
  invalidated. No reroute notice is invented.
- *Notices.* Each invalidation or reroute is returned as a notice, so the
  runtime can signal that stream's event (D469).

**6. Locks.**
- Each stream has its own mutex, held across its SDL calls on runtime and
  reactor threads.
- The table's slot lock is never held across an SDL call.
- The endpoint-table lock (D467) is released before a stream is opened.

**Evidence.** Task 31 slice 3's real-SDL test, run in the owned instance
(D470), showed the following:
- *The format hint.* A 48000 Hz F32 stream that opened the test sink
  first got a 48000 Hz F32 device. With no stream open, SDL reports that
  sink as S16 at 44100 Hz.
- *Padding at the same rate.* A 48000 Hz stream written once reached
  padding 0 with consumed equal to written (12000), with no flush.
- *Padding with a different rate.* A 44100 Hz stream on that device was
  flushed once by the wake handler and reached padding 0 with consumed
  equal to written (11025).
- *Backpressure.* A write over the free space was refused whole and
  counted as an overflow.
- *Capture.* Capture left unread for 400 ms was trimmed back to its
  capacity (4800 frames), and its next read reported a discontinuity.
- *Device loss.* A fixed stream on a hotplugged sink was invalidated
  when the sink was destroyed.
- *Rerouting.* A following stream was rerouted twice, to the new default
  and back, and kept playing.

**Rules out.**
- A capacity smaller than SDL's device buffer.
- Guessing a speaker layout SDL does not have.
- SDL calls or stream locks on the owner thread's event path.
- Zeroing lifetime counters on Reset.
