# D1410. M11: What the review of DDE and WinEvents changed

- **Status:** active
- **Recorded:** 2026-12-27
- **Milestone:** M11
- **Amended by:** D1499
- **Superseded by:** —

The review of package P13 changes four rules of D1316. Decided by the agent
that reviewed the package and flagged for review in the pull request.

- **Who listens to WinEvents.** The processes of a prefix map one named page,
  `MinwineWinEvents`, with a count of the times a process began to listen. A
  process looks for listeners when the count has changed, not at every event.
  This replaces the 500 ms of D1316: no LOCATIONCHANGE or REORDER is missed
  any more, and an event without a listener makes no call to the host. Before,
  each window made and destroyed, each focus or capture change and each new
  text made one or two: SetWindowText took 1.5 instead of 0.57 us, a change of
  focus 2.9 instead of 1.9 us, a child window 9.5 instead of 7.4 us
  (`tests/bench` was not used; best of seven interleaved runs of one program).
  Every process that raises an event has one more handle, which stays open.
- **When a hook begins to hear.** The event and the hook are compared by the
  precise system time. By tick counts a hook missed what was raised up to
  15.6 ms after it was set, 111 of 1000 events raised at once. An event that
  seems to be more than a minute older than the hook is told: the system time
  was set back.
- **Too many events.** A hook's thread that does not read its messages has
  room for some thousand events of another process. Later ones are lost, with
  one line in the log. What Windows does then is not known here (Wine loses
  none of 20000).
- **A DDE conversation that ends with work under way.** A callback that ends
  the conversation or its instance gets no answer sent for the message it was
  called for, and the block of that message stays its sender's. What a side
  sent before WM_DDE_TERMINATE is settled by the answers that still come, until
  the partner's WM_DDE_TERMINATE. DdeUninitialize reads the answers that are
  there; what a partner in the same process has not read yet is that partner's
  to free, or stays. (All inferred: Learn says who frees what when an answer
  comes, not when none does.)

Rejected: asking the host at every event with a cheaper call. It would still be
a call for each event that nobody hears.
