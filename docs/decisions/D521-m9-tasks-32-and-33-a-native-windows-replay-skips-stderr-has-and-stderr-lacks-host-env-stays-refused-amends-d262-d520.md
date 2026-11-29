# D521. M9 Tasks 32 and 33: a native-windows replay skips stderr-has and stderr-lacks; host-env stays refused (amends D262, D520)

- **Status:** active
- **Recorded:** 2026-11-29
- **Milestone:** M9
- **Amended by:** —
- **Superseded by:** —

**Decision.** A case may list the `native-windows` profile (and name a
`windows-evidence` run) while it has `stderr-has` or `stderr-lacks` lines.
Under every minwine profile those lines are checked as before. The
`native-windows` replay does not apply them: it says so in the case's
details ("stderr-has and stderr-lacks not applied: they check minwine's own
log (D521)", printed by `m9-check` and written to `results.json`), lists the
lines it skipped in a `not_applied` field, and decides pass or fail from
the recorded run alone, as for any other case. The user decided this on
2026-11-29. `host-env` stays refused beside `native-windows`. This replaces
the part of D262 item 2 that refused `stderr-has` beside that profile (and
the same refusal the loader has applied to `stderr-lacks` since D457 added
the key, Task 29 slice 2, 34c1f25), and it settles the question D520 item 1
left open (how `m9_waveout` claims its r5 run): the replay ignores the
lines; the case keeps them.

**Context.** D262 item 2 refused both keys beside `native-windows` because
"neither has a meaning on Windows". That is true of what they check, but
the refusal also kept a case that checks minwine's own log from claiming a
native run of the same program. Every audio case checks such lines: the
restriction lines minwine logs where it refuses what Windows does
(`minwine[guest]: restriction winmm-acm absent: waveOutOpen`) and the
absence of its own failure lines (`minwine[guest]: winmm:`,
`minwine[guest]: mmdevapi:`). Those lines are written by minwine's runtime
and guest DLLs, never by the program, so a Windows run cannot have them
and has nothing to say about them. Splitting each case in two (the
pattern of `m9_xinput`/`m9_xinput_nopads` and `m9_dinput`/
`m9_dinput_nopads`, D457, D465) would work, but D520 item 1 notes that the
run's observation names the case it ran as (`case = m9_waveout`), so a
second case cannot take the claim without a new run or a rewritten
observation, and the split doubles every audio case for lines that only
describe minwine.

**host-env stays refused.** The two kinds of key differ in what they do to
the run. `stderr-has` and `stderr-lacks` only look at minwine's log after
the run; they add checks on minwine and change nothing the program sees,
so skipping them natively leaves the replay checking exactly what the
program checks. `host-env` sets variables in minwine's host environment
before the run (D262 item 2), and every use of it changes the conditions
the program runs under: D262's `MINWINE_IO_URING_HOLD_MS` forces requests
to stay pending and `MINWINE_IO_URING=off` disables the ring; D457's
`MINWINE_TEST_GAMEPADS` replaces the host's pads with a script. The
variables are not the guest's environment (that is
`oracle::fixture_environment` plus the launcher's), so a Windows run cannot
reproduce them, and a native run made without them is not a run of the
configuration the case tests. A case that needs `host-env` keeps a
separate native-windows case, as `m9_xinput_nopads` and `m9_xinput` do.

**Claims that follow.** A case claims a run only when the run's
observation names the case and its exe, the run passed (exit 0, no
`differs` line in the program's output), and the fixture's source
(`tests/guest-progs/<program>.c` and the `k32.h` it includes) has not
changed since the run's source revision. By that rule `m9_waveout` claims
r5 (run 46196453484, from a3e2e6d,
`docs/m9-evidence/task33-winmm-r5-windows/m9_waveout`), and so do
`m9_mmdevice`, `m9_wasapi_activate` and `m9_wasapi_capture`
(`docs/m9-evidence/task32-wasapi-r5-windows/<program>`), while `m9_winmm`
and `m9_winmm_nodevice` claim r4 (run 46186161982, from f056eaa,
`docs/m9-evidence/task33-winmm-r4-windows/<program>`). Each lists
`native-windows` in `profiles` and `release-profiles`, as the other claimed
M9 cases do. `m9_wasapi`, `m9_playsound` (both failed r5 and changed in
6fd6c77) and `m9_wasapi_session` (passed r5 but changed in 6fd6c77) claim
nothing until a run of their current version is filed; `m9_audio_service`
(operation 114 has no Windows counterpart, D471), `m9_wasapi_fixed` and
`m9_wasapi_hotplug` have no native run. The Task 32 and Task 33 execution
records list the claims.

**Rules out.** Applying `stderr-has` or `stderr-lacks` to a native run's
stderr (it holds the program's own stderr, never minwine's log); a
`host-env` case claiming native evidence; claiming a run whose fixture
source changed after it.
