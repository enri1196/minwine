# D527. M9 Task 32: m9_wasapi prints no raw HRESULT natively; the loopback answers become checks (amends D517, D519, D526)

- **Status:** active
- **Recorded:** 2026-11-29
- **Milestone:** M9
- **Amended by:** D528
- **Superseded by:** —

**Decision.** In native mode `m9_wasapi` prints relations and names only,
never a raw value. The `observe again-then-*`, `observe refused-then-*` and
`observe refused-next-*` lines are dropped: D526 item 4 made those answers
checks in both modes, so a passing run already records that Windows gave
them. The loopback flag's answers, observed since D517 and D519, become
native checks in the initialize family, with the answers native runs r4 to
r9 gave every time: Initialize with `AUDCLNT_STREAMFLAGS_LOOPBACK` on the
render endpoint `S_OK` (`initialize-loopback`), and a fresh client of the
same IMMDevice after it answering as a clean client: Initialize 200 ms
`S_OK`, GetStreamLatency `S_OK`, GetService(ISimpleAudioVolume) `S_OK`,
GetService(IAudioClockAdjustment) `E_INVALIDARG` (`after-loopback-*`). The
stream latency, which stays observed (it is a device figure), prints as
`observe stream-latency zero|positive|negative`. Under minwine nothing
changes: the loopback flag stays refused (D477 item 1) and every check
stays as it was.

**Context.** Native run r9 (46243657325, built from 80e65e8, evidence
`docs/m9-evidence/task32-wasapi-r9-windows/m9_wasapi/`) passed: `m9 wasapi:
pass`, exit 0, no `differs` line. The case could not claim it: the
`native-windows` replay applies the rule every M9 case has
(`absolute_values` in `xtask/src/m9check.rs`: `0x` and eight or more hex
digits is an address, a handle or a raw time; print relations instead), and
r9's stdout had eight such words, all HRESULTs from `observe` lines
(`again-then-latency 0x88890004`, `-simplevol 0x88890001`, `-clockadj
0x88890001`, the same for `refused-then`, and `refused-next-clockadj` and
`after-loopback-clockadj 0x80070057`). The rule stays; the fixture changes.

Evidence for the new checks, all on VB-CABLE's render default "Speakers":
r4 (46186161982) `differs initialize the loopback flag (D477) got 0x0`;
r5 to r9 (46196453484, 46200099519, 46203353579, 46205436371, 46243657325)
`observe initialize-loopback 0x0`; r6 to r9 `observe
after-loopback-initialize 0x0`, `-latency 0x0`, `-simplevol 0x0`,
`-clockadj 0x80070057`, which D522 item 1 read as a loopback stream leaving
the next client alone (the probe's `loopback-then-*` lines agree).
VB-CABLE's stream latency was zero in r8 and r9, the runs whose
GetStreamLatency succeeded (r5 to r7's `0x0` was the fixture's own zero,
D524 item 2), so it is not a check: another device reports a positive one.

**Amends.** D517's point that natively the fixture observes the loopback
flag's answer and the latency, D519 item 3's `observe initialize-loopback`
and `observe after-loopback-*` lines, and D526 item 4's "natively the
`observe` lines are still printed". By D521 the changed source cannot claim
r9; a passing run of this version (r10) is the claim.

**Rules out.** Relaxing `absolute_values` for HRESULT-shaped words (the
rule cannot tell an HRESULT from an address, and a check prints nothing
when it passes); printing the HRESULTs in decimal to slip past the rule
(still an absolute value, and the answers are known now); claiming r9 by
rewriting its evidence.
