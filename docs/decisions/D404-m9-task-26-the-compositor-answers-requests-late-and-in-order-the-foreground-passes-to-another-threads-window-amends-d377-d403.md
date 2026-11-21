# D404. M9 Task 26: the compositor answers requests late and in order; the foreground passes to another thread's window (amends D377, D403)

- **Status:** active
- **Recorded:** 2026-11-22
- **Milestone:** M9
- **Amended by:** —
- **Superseded by:** —

**Context.** D403 left one fault open. When window B created a child, the
activation moved to window A (`m9_focus_probe`'s `act-create-child-trace`
and `act-setfocus-child-trace`). It happened on every run, and the
`m9_focus` fixture counted it as noise. Tracing the compositor's focus
events found the cause.
- *The cause.* SDL's raise on Wayland is asynchronous: it asks for an
  xdg-activation token and activates the surface when the token comes
  back. The probe changes the foreground faster than that, so minwine had
  raises of B, A and B in flight. The compositor answered them in order:
  B, then A, then B.
- *Why minwine took it as a choice.* minwine remembered only the last
  request (D377). The answer to the first B ended its wait, so the answer
  to A read as the user's choice and made A the foreground window.
- *Unanswered requests.* COSMIC also leaves some requests unanswered.
  - In the probe's thread family, raises of A and O sent a millisecond
    apart got no focus event.
  - SDL drops a window's pending token when the same window is raised
    again.

**Decision: the requests in order** (amends D377's "an older request").
- *The queue.* minwine keeps the requests waiting for an answer, oldest
  first: raises after a logical foreground change, and activating shows.
  Each waits at most a second, and at most 16 are kept.
- *A focus gain on a toplevel:*
  - It answers the oldest waiting request for that toplevel. The requests
    before it are taken as unanswered and wait no more.
  - While a later request for another toplevel still waits, the gain
    answers an older request: the logical state stays.
  - A gain no request names is stale while any request waits.
  - With nothing waiting, a gain is the user's choice, as D367 says.
- *Raises stay immediate.* One raise at a time was tried and dropped. The
  compositor un-minimizes a minimized toplevel only by activating it (in
  xdg-shell a client cannot un-minimize). A raise that waited let a
  following hide come first, so the window was remapped minimized and SDL
  reported it minimized. `act-restore` onwards then differed from r3.

**Decision: the foreground passes to another thread's window** (amends
D377's "the foreground lock after the last window").
- *The rule.* When the foreground window goes and its input state has no
  other window to activate, the next visible, enabled, unminimized
  top-level window of another input state in z-order takes the
  foreground. "Goes" means:
  - destroyed;
  - hidden or minimized (`leave`);
  - or released at its thread's end without a `leave` (`forget`).
- *Asynchronous, as in Windows.* The window's own thread makes it the
  foreground window when it next retrieves its messages, through the
  FOREGROUND private message, as a native choice does.
- *The evidence.* Run r3, `state-thr-after-other-gone`: the other thread
  ended with O active and foreground, and after the main thread's next
  `pump()`, A is active, focused and foreground.
- *With no such window.* The foreground leaves the process, as D377 says
  (r3 `state-after-destroy-last: fg=x`).
- *Before.* minwine passed this line only through a compositor focus on A,
  which the last-request rule happened to take as the user's choice.

**Verified.**
- `m9_focus_probe` against r3, two runs before and after:
  - `act-create-child-trace`, `act-setfocus-child-trace` and
    `own-activate-popup-trace` now match;
  - no line that matched differs;
  - 1245 lines the same, 123 different (1241 and 127 before).
- The `m9_focus` fixture: no noise.
- The window, message, GDI and window-state cases pass, twice each.
- The DPI case: two of its first six runs failed, each on one line about a
  compositor-sized window (`sw-pumped-restore-from-max`,
  `spw-pumped-nccalc1-frame`). The next 23 runs passed, against 10 of 10
  without the change. The handoff never fires in that single-threaded
  case, and no failure recurred with focus logging, so it is not shown
  to be this change's. It stays to be watched.
- Host tests: `an_older_request_answered_late_is_stale` and
  `the_foreground_moves_to_another_thread_when_its_state_has_no_window`.

**Found, not changed.**
- *The thread family's start.* Requests for windows destroyed with the
  activation family still wait during the thread family's start, so the
  compositor's focus on the new A is taken as stale and the family starts
  with no foreground window. That start matches r3 (`fg=x`).
- *Why not drop those requests.* Dropping them (the window can no longer
  be focused) made the family start with A foreground. Then O's activating
  show by the other thread took the foreground and deactivated A's thread
  at once. r3 keeps A active (`state-thr-after-other-show: active=A`): in
  Windows the old foreground thread is deactivated only when it next reads
  its messages. Doing that is a change to the plans' delivery, left with
  Task 27's input routing.

**Amends D377** (requests answered in order; the foreground passes to
another state's window) **and D403** (its open activation jump is fixed).
