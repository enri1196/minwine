# D566. M9 Task 34: native run r10: the fixture runs to its end; two answers observed only (amends D561, D563, D565)

- **Status:** active
- **Recorded:** 2026-11-29
- **Milestone:** M9
- **Amended by:** D567
- **Superseded by:** —

**Decision.** The main session applies native run r10 of `m9_xaudio2`
(GitHub run 46306133591, Windows Server 2025 with VB-CABLE Driver Pack 46,
built from the D565 commit; filed unedited as
`docs/m9-evidence/task34-xaudio2-r10-windows/m9_xaudio2/`). Recorded before
the fixture change it governs.

1. *The fixture runs to its end on Windows* (exit 4, no fault): every
   family prints ok except `fx`, with four `differs` lines.
2. *`disabled-at-once` (twice) got 0, want 1.* r4 read the state in
   effect as still enabled right after DisableEffect; r10 read it
   disabled. The answer depends on whether an engine pass ran between the
   two calls, so natively it is observed only. minwine keeps D561's
   answer (the state in effect changes at the next pass that processes
   the voice) and checks it.
3. *`meter-levels-2ch-second` and its RMS* got LLONG_MIN, the conversion
   of a level that is not finite: asked for two levels on a mono voice,
   Windows wrote something other than a level into the second slot (r5's
   probe saw 0 on another voice). minwine keeps D563's 0 and checks it;
   natively the values are observed only. A recorded difference.
4. *The `fx` step trace (D565 item 3)* stays until a native run passes
   the whole family, then may be removed.
