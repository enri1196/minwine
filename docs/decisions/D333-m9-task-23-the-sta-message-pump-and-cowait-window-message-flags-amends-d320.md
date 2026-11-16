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
  thread messages stay queued, whatever the flags (com-*-dispatched 0,
  com-left-*-thread-message 1). With COWAIT_DISPATCH_CALLS |
  COWAIT_DISPATCH_WINDOW_MESSAGES Windows dispatched the posted message in
  one of eight native samples (the probe run inside fixture run r3, run
  43892493996) and in none of the other seven: its modal loop pumps posted
  messages only at times this probe cannot control. minwine keeps the
  seven's answer; a program that needs its posted messages dispatched
  during a COM wait pumps them itself, as on Windows it must to be sure. The MTA serves none (com-mta-sent). A
  thread without user32 waits as before. The private pump hook stays for
  tests and runs before the queue is served.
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

**Rules out:** dispatching posted messages inside CoWait; a CoWait that
ignores sent messages in an STA.
