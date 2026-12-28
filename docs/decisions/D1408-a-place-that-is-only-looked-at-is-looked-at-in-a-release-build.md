# D1408. A place that is only looked at is looked at in a release build

- **Status:** active
- **Recorded:** 2026-12-28
- **Milestone:** M11
- **Amended by:** D1409
- **Superseded by:** —

**Decision.** A look at the program's memory whose value nobody uses is `read_once`,
`probe_write`, or a read given to `black_box`; never a plain `read` or `get`, which the
compiler drops from a release build. Two places that relied on a plain one are
repaired. The user approved both on 2026-12-28.

- **PlaySound** (winmm, `sound.rs`): a synchronous sound's data are read page by page on
  the caller's thread, so that data the process cannot read raise the access violation
  in the call (D523, native run r6). The reads were gone from the release DLL, and the
  call went on to the device with the bad pointer. They are `read_once` now.
- **CreateFX** (xaudio2_9, `effect.rs`): the place for the effect is touched before
  anything is made. That read was gone too, so the fault came at the end and left the
  effect and its block behind. It is `probe_write` now, as the call writes there: a place
  that can only be read is found as well. This one line is all that changes in
  xaudio2_9, which others work on.

`m11_sound_places` and `m11_wow64_sound_places` show both: on the DLLs from before, four
of their eight lines are wrong in either width. That NULL faults in CreateFX is native
run r1's (D560); that a fault leaves nothing behind is our own rule.

The other DLLs were searched with `clippy::let_underscore_must_use` and a trial
`#[must_use]` on `GuestPtr::read` and `GuestSlice::get`, in both widths: these two places
were the only ones left. The attribute itself is not in the code; it is proposed, not
decided.
