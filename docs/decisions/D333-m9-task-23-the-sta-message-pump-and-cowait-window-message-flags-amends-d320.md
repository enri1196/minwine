# D333. M9 Task 23: the STA message pump and CoWait's window-message flags (amends D320)

- **Status:** active
- **Recorded:** 2026-11-16
- **Milestone:** M9
- **Amended by:** —
- **Superseded by:** —

**Context.** D320 left an STA's waits without window messages and
COWAIT_DISPATCH_WINDOW_MESSAGES as CO_E_NOT_SUPPORTED until Task 23, with a
private pump hook for tests. Run r2's com families of `m9_msg_probe`
measured CoWaitForMultipleHandles with posted and sent messages in an STA
and the MTA.

**Decision.**
- *The STA pump serves sent messages.* When user32 is in the process, an
  STA's CoWait and the waits of its outgoing calls wait on their handles,
  the apartment's call queue and the thread's message queue for
  QS_SENDMESSAGE (user32's MsgWaitForMultipleObjectsEx, looked up, not
  loaded), and serve sent messages with PeekMessageW(PM_QS_SENDMESSAGE)
  (com-sta-sent: the send completes during the wait). Posted messages and
  thread messages stay queued (com-*-dispatched 0,
  com-left-*-thread-message 1). With COWAIT_DISPATCH_CALLS |
  COWAIT_DISPATCH_WINDOW_MESSAGES the wait also wakes for new input of any
  kind and then dispatches every queued message (a WM_QUIT is put back);
  input already in the queue and seen when the wait started (its first
  step serves sent messages, which marks the queue seen, D330) does not
  wake it. That is what the native samples show: Windows dispatched the
  posted or thread message in two of ten (the probe runs inside fixture
  runs r3 and r4, runs 43892493996 and 43894026034), when its own windows'
  messages arrived during the wait, and in none of the other eight; in
  minwine no such message arrives, so the posted message stays. The MTA
  serves none (com-mta-sent). A thread without user32 waits as before. The
  private pump hook stays for tests and runs before the queue is served.
- *Flags.* COWAIT_DISPATCH_WINDOW_MESSAGES without COWAIT_DISPATCH_CALLS
  is CO_E_NOT_SUPPORTED in an STA and in the MTA, and leaves the index as
  it was (com-*-window 0x80004021 0x5555); with COWAIT_DISPATCH_CALLS it
  waits (com-*-calls-window). CoWaitForMultipleObjects' CWMO flags follow
  the same rule (not measured; Microsoft documents the pairing).
- *COWAIT_INPUTAVAILABLE in an STA* did not return on Windows within 60
  seconds, with a posted message old or new (family-timeout-com-inputavailable*).
  minwine follows Microsoft's documentation instead: the wait returns S_OK
  with the index set to the handle count when input other than sent
  messages is in the queue. This is a stated departure; the fixture skips
  those lines.

**Rules out:** dispatching posted messages inside CoWait without both
dispatch flags, or for input that was queued and seen before the wait; a
CoWait that ignores sent messages in an STA.
