# D427. M9 Task 27: held modifiers at focus entry, message times on the tick, and default signals (amends D406)

- **Status:** active
- **Recorded:** 2026-11-24
- **Milestone:** M9
- **Amended by:** —
- **Superseded by:** —

**Context.** The physical-desktop sessions
(`docs/m9-evidence/task27-physical-wayland`, observation.txt "Kept open")
left three findings.

**Decision: held modifiers at focus entry** (amends D406's "Focus entry").
- *What happened.* The user came back to the window with Ctrl already
  held. SDL reported it, as `wl_keyboard.enter` does, and D406 gave it to
  the asynchronous state only. The thread's key state still had Ctrl up,
  so TranslateAccelerator saw O alone, and Ctrl+O typed "o"
  (session5-hands.txt line 1439).
- *What Windows does.* Run r4 (D419) shows Windows sharing key state: what
  one thread removes reaches every thread, even of another process.
  While another program had the keyboard, it removed the keys pressed
  then, and every thread saw them.
- *The rule.* When a surface of the process gains the keyboard, every input
  state's modifier keys go up first: Shift, Ctrl, Alt, the Windows keys,
  each with its left and right key. Their key-ups went to the other
  program. Then each modifier SDL reports held at the entry goes down in
  every input state, as well as in the asynchronous state (D406). No
  message is queued for them, as before.
- *Unchanged.* Other keys' down bits still follow removal per input state
  (D406, D419's kept difference).

**Decision: message times are GetTickCount's.** D406 says a key message's
time is "the runtime's message clock (GetTickCount's)".
- *As built,* the runtime stamped messages with the interrupt time in
  milliseconds. GetTickCount reads KUSER_SHARED_DATA's TickCount, which
  the clock thread advances every 15.625 ms (D53). So a message could
  carry a time up to one tick later than GetTickCount when it was
  retrieved: the sessions logged delays down to -30 ms.
- *The rule.* The runtime's message clock is the tick count GetTickCount
  computes, read from the same page (TickCount × TickCountMultiplier
  >> 24): every message time, window timer and message-wait deadline uses
  it, as USER's timers move in ticks on Windows. Before the page exists
  (unit tests), the interrupt time in milliseconds stands in.

**Decision: default signals.**
- *What happened.* SDL installs handlers for SIGINT and SIGTERM when its
  event subsystem starts and turns them into SDL_EVENT_QUIT, which the
  platform never acts on. So once video started, a SIGTERM was swallowed
  and the process had to be killed; before video it ended the process.
- *The rule.* SDL's `SDL_NO_SIGNAL_HANDLERS` hint is set before any SDL
  subsystem starts. SIGINT and SIGTERM keep their default action and end
  minwine at any point, as a host process. Windows has no such signals: a
  guest sees nothing of them, as before video.

**Rules out:** queuing key messages for the modifiers held at entry
(D406); a second message clock beside GetTickCount's; acting on
SDL_EVENT_QUIT as if a guest asked to quit.
