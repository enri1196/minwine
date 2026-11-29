# D528. M9 Task 32: m9_wasapi observes DllCanUnloadNow natively, as native run r10 showed (amends D512, D516, D527)

- **Status:** active
- **Recorded:** 2026-11-29
- **Milestone:** M9
- **Amended by:** —
- **Superseded by:** —

**Decision.** In native mode `m9_wasapi` no longer checks mmdevapi's
`DllCanUnloadNow` once everything is released. It prints the answer as
`observe unload-end s-ok|s-false`, asks again a second later (`observe
unload-end-after-1s s-ok|s-false`), and fails the release family only if
an answer is neither `S_OK` nor `S_FALSE`. Under minwine nothing changes:
the release family still checks `S_OK` at that point, D512's deterministic
rule (no object, class factory or lock alive, the enumerator released).
minwine does not model Windows' `S_FALSE` there.

**The evidence** (filed unedited, read, never edited). Native run r10
(46244797197, `audio=vbcable`, the same runner image as r9, built from
9b6d785, `docs/m9-evidence/task32-wasapi-r10-windows/m9_wasapi/`) exited 1
with one `differs` line: `differs release S_OK once everything is released
(no worker, D481) got 0x1 want 0x0`. Every other family passed. The same
check passed natively in r4 to r9: the release family printed `release: ok`
each time. r9 (46243657325) ran 80e65e8.

**The fixture leaks nothing (checked, not inferred).** The native code path
of 80e65e8 and of 9b6d785 was compared with `git show`. Slice 14 (D527)
changed what the program prints, not what it calls:
- `after_refusals` lost its three `observe` lines.
- `observe_loopback` became `native_loopback`, which makes the same calls in
  the same order as before: Initialize with the loopback flag, Release,
  then a fresh client's Initialize, GetStreamLatency,
  GetService(ISimpleAudioVolume) and its Release,
  GetService(IAudioClockAdjustment), and Release. It still runs where it
  ran in r9, after the release and refused families.

So the loopback clients did not move relative to the release check: they
ran after the release family in both versions. Every
object the program makes is released before the check:
- the enumerator, the sink, the default device, the collection and its
  devices, and the property stores;
- every IAudioClient, every service (render client, clock, IAudioClock2,
  stream volume, session volume);
- every CoTaskMem block.

The program never calls ActivateAudioInterfaceAsync and never registers a
notification client. So the same calls, on the same Windows build, gave
`S_OK` six times (r4 to r9) and `S_FALSE` once (r10).

**What it reads as (an inference, not pinned).** This is the transient
D512 item 1 found in `m9_mmdevice`: there, r2 and r3 gave opposite answers
to the same state. mmdevapi seems to count work of its own that ends
shortly, besides the objects the program holds. Nothing in r10 shows what
that work was. One difference between the runs is timing: r9 printed 16
`observe` lines and r10 printed two. That does not name a cause, because
the gap between the last Release and the check has no print in either
version. The `-after-1s` line will show whether the answer settles. D512's
rules-out already excluded "a `DllCanUnloadNow` check of Windows' answer
at a fixed point in a fixture's native mode". `m9_wasapi`'s native check
dates from before that rule (D496 item 2) and was never brought under it;
r10 is the sample that shows why it must be.

**Not modelled.** minwine answers the settled state, deterministically
(D512, D516). An `S_FALSE` that depends on timing would make the answer
depend on timing too, which D512 rules out. A program sees no difference
it can rely on: `CoFreeUnusedLibraries` asking again later is the
documented use, and minwine's pins keep the code mapped whatever it answers
(D512).

**Amends.**
- D512 item 4: `m9_wasapi`'s native mode now follows the rule that item set
  for `m9_mmdevice`.
- D516 item 2's DllCanUnloadNow point: with everything released, Windows'
  answer is `S_OK` in six runs and `S_FALSE` in one.
- D527: the native output adds two `observe` lines, still names only.

By D521 the changed source cannot claim r10. A passing run of this version
(r11) is the claim.

**The two lines in r10's output.** r10 printed a `differs` line and a
`FAIL release` line for its one failure. That is not a check reported
twice. Natively, `fail` prints a `differs` line for every failed check
(D496 item 2). After the families end, every mode prints one `FAIL
<family> <first failure's detail>` line per family that failed. The
release family had one failure, so both lines carry the same text. No
helper reports a check twice, and the fixtures share this layout, so it
stays.

**Rules out.**
- Checking Windows' `DllCanUnloadNow` answer at a fixed point in
  `m9_wasapi`'s native mode.
- Recording a cause for r10's `S_FALSE` that the evidence does not show.
- Making minwine's answer depend on timing to match it.
