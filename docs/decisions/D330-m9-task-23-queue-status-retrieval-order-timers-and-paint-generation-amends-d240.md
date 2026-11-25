# D330. M9 Task 23: queue status, retrieval order, timers and paint generation (amends D240)

- **Status:** active
- **Recorded:** 2026-11-16
- **Milestone:** M9
- **Amended by:** D336, D406, D442
- **Superseded by:** —

**Context.** Task 04 had one posted-message FIFO and a quit flag (D235,
D240). Windows generates WM_TIMER and WM_PAINT at retrieval instead of
queuing them, keeps per-queue status bits, and orders the kinds of work.
Rules are runs r1 and r2 of `m9_msg_probe` (D329), by line.

**Decision.**
- *Order of a GetMessage/PeekMessage step:* sent work and callback results
  (whatever the filter), then the first posted message the filter takes,
  then WM_QUIT once no posted message is left whatever the filter (D240),
  then WM_PAINT, then WM_TIMER (cross-order, paint-order post-paint-timer,
  paint-quit-order and paint-get-order quit before paint,
  timer-order-posted). A WM_TIMER filter skips a pending paint
  (paint-filter-timer). PM_QS_* selects kinds; PM_QS_SENDMESSAGE alone
  serves sent work and takes nothing (the STA pump, D333).
- *Status bits* (`GetQueueStatus`: present in the high word, new in the
  low). A post sets QS_POSTMESSAGE and QS_ALLPOSTMESSAGE, present and new.
  Any GetMessage/PeekMessage marks the queue seen: the new bits clear, but
  QS_ALLPOSTMESSAGE stays new while a posted message is left
  (msgwait-filtered-peek-*). Present QS_POSTMESSAGE clears when a removing
  retrieval of anything but WM_QUIT leaves no posted message; taking
  WM_QUIT leaves it set (queue-quit-removed, msgwait-quit-taken-inputavailable).
  GetQueueStatus clears the new bits it reports (queue-post-again). Sent
  work present is QS_SENDMESSAGE, and serving it inside a send's wait
  clears its new bit (cross-served-in-send). QS_TIMER is present while a
  timer is due and unreported; a PM_NOREMOVE retrieval reports it
  (queue-timer-peeked) and leaves the WM_TIMER retrievable
  (timer-noremove-then-remove). Flags outside QS_ALLINPUT,
  QS_ALLPOSTMESSAGE, QS_RAWINPUT, QS_TOUCH and QS_POINTER are
  ERROR_INVALID_FLAGS (1004). GetInputState answers keyboard and mouse
  input, which no task produces before Tasks 27 and 28.
- *Timers.* A timer lives in its window's owner's queue (another thread may
  set and kill it, timer-set-other-thread). The elapse is clamped to
  10..0x7FFFFFFF ms. A window timer returns its id (1 for id 0) and
  replaces the window's timer of the same id; a thread timer replaces the
  thread's timer of that id, else gets a new id (minwine counts from
  0x70000001; Windows' values are not measured, only that they are new).
  KillTimer of an unknown timer is FALSE without an error; an invalid
  window is ERROR_INVALID_WINDOW_HANDLE. WM_TIMER is generated when due:
  expirations coalesce into one (timer-coalesced), a removal re-arms it a
  period later, KillTimer and DestroyWindow remove a pending one. Its
  LPARAM is the timer's procedure; DispatchMessage calls the procedure
  (hwnd, WM_TIMER, id, the message time) instead of the window procedure,
  only for a timer that has it (timer-forged-*), a thread timer's too
  (timer-thread-proc), and swallows its exception (D329). A -1 filter does
  not take thread timers (timer-thread-msg-got-minus-one). No polling: a
  wait ends at the next timer's due time (D331).
- *Paint* (the whole-window flag the user chose for Task 23; Task 24
  replaces it with update regions and the paint functions). Showing a
  window, and a new size from the compositor, make it invalid and set
  QS_PAINT new. A visible invalid window of the thread gets a generated
  WM_PAINT (WPARAM and LPARAM 0); retrieving it, removed or not, does not
  validate (paint-removed-again, paint-ignored-again); DefWindowProc's
  WM_PAINT does (paint-validated). A hidden or destroyed window gets none
  (paint-hidden-again, paint-destroyed). D240's "minwine does not generate
  WM_PAINT" no longer holds.
- *Destroyed windows.* Their posted messages and timers go with them
  (modal-posted-to-destroyed, timer-destroyed-window).

**Rules out:** posting WM_TIMER or WM_PAINT into the posted FIFO; a timer
thread or a polling loop to make them.
