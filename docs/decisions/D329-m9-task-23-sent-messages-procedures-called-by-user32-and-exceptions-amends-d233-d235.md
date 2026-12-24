# D329. M9 Task 23: sent messages, window procedures called by user32, and exceptions (amends D233, D235)

- **Status:** active
- **Recorded:** 2026-11-16
- **Milestone:** M9
- **Amended by:** D442, D1104
- **Superseded by:** —

**Context.** Task 04 called window procedures from the runtime through the
callback bridge (D232, D235). Task 23 needs sends between threads,
reciprocal and nested sends served while a sender waits, early replies,
and the exception behaviour of each path. Every rule below is native run
r1 or r2 of `m9_msg_probe` (Windows Server 2025 build 10.0.26100.33674,
runs 43881530167 and 43882775295, `docs/m9-evidence/task23-msg-probe-r{1,2}-windows`),
named by its line.

**Decision.**
- *Procedures are called by user32, in guest code.* `DispatchMessage`, a
  send to a window of the calling thread, sent work received from another
  thread, callback results and the creation and destruction notifications
  are calls user32 makes itself; the runtime never enters guest code for a
  window. The bridge (private call 83, `nt_types::window`) hands user32
  what to call in an eight-slot record: a message, sent work (the
  procedure, its character set, the envelope id), a callback result, a
  pending send's id and deadline. So an exception travels guest frames
  only, A/W conversion lives in one place (D332), and no host frame nests
  per message. user32 now imports ntdll and kernelbase (amends D233's "it
  imports no DLL").
- *Envelopes.* A send to a window of another thread is an envelope in the
  receiver's queue, kept apart from posted messages, input, paint and
  timers (`nt_layer::messages`): `Sync` (SendMessage, SendMessageTimeout),
  `Notify` (SendNotifyMessage) or `Callback` (SendMessageCallback). The
  receiver runs sent work before anything posted, whatever its filter
  (cross-order), in every GetMessage/PeekMessage and while it waits in a
  send of its own. WPARAM, LPARAM and LRESULT keep 64 bits (send-result,
  cross-result 0x200000003); the procedure runs on the window's thread
  (cross-thread owner).
- *A waiting sender serves.* Its wait wakes for the reply and for sent work
  and callback results addressed to it, which it runs and goes on waiting
  (cross-reciprocal-order T15 A16 T17 ...: 118). SMTO_BLOCK waits for the
  reply only (cross-block: the receiver's send to the blocked sender times
  out with 1460). No lock is held across a procedure: the sender's state is
  the envelope and the queue source it waits on.
- *Results.* A send to a window of the calling thread is a direct call:
  InSendMessage is FALSE, InSendMessageEx 0, ReplyMessage FALSE (send-*).
  Between threads: InSendMessageEx is ISMEX_SEND, ISMEX_NOTIFY or
  ISMEX_CALLBACK, with ISMEX_REPLIED after ReplyMessage; ReplyMessage
  answers the sender at once and later returns FALSE; the procedure's own
  result is then ignored (cross-early-*). InSendMessage is TRUE for
  ISMEX_SEND only (documented; measured for SendMessage). A callback send
  to the calling thread calls the procedure and then the callback at once
  (send-callback-same-order); between threads the callback runs on the
  sender's thread the next time it serves sent work, a send's wait
  included (cross-callback-before-peek).
- *Timeouts.* SendMessageTimeout ends with 0 and ERROR_TIMEOUT, the result
  0. A send the receiver has not taken is withdrawn and never runs
  (cross-timeout-later); one being processed runs to its end and its
  result goes nowhere. Unknown SMTO flags return 0 and leave the last
  error (send-timeout-bad-flags). There is no hung-thread detection:
  SMTO_ABORTIFHUNG never aborts and SMTO_NOTIMEOUTIFNOTHUNG waits without
  a limit.
- *Ends.* A send to a window destroyed while it waits, and to a thread that
  ends while it waits, returns TRUE with 0 (cross-destroyed,
  cross-thread-ended); the receiver's procedure is not called. A thread's
  windows go with it without WM_DESTROY (cross-thread-ended-order);
  `DestroyWindow` itself still sends WM_DESTROY and WM_NCDESTROY (D235).
  Creation is now three steps of user32's: CREATE reserves the window and
  its surface, user32 sends WM_NCCREATE and WM_CREATE, CREATE_DONE makes it
  live or rolls it back (amends D235's order only in who calls).
- *Exceptions* (run r2's fatal family). DispatchMessage and a same-thread
  send call the procedure plainly: an exception reaches the caller's
  handlers (fatal 1, 2) or ends the process unhandled (6). Sent work from
  another thread and the creation and destruction notifications are
  Windows' kernel callbacks: an exception leaving the procedure ends the
  process with STATUS_FATAL_USER_CALLBACK_EXCEPTION (0xC000041D) and no
  handler around the receiver's GetMessage runs (fatal 3, 4); user32 calls
  them under a frame whose handler terminates the process with that code.
  A timer procedure's exception is swallowed and DispatchMessage returns 0
  (fatal 5; D330).
- *Pointer messages.* A message below WM_USER whose parameters are pointers
  cannot be posted, sent with SendNotifyMessage (even to the calling
  thread) or with SendMessageCallback: ERROR_MESSAGE_SYNC_ONLY (1159;
  WM_SETTEXT and WM_GETTEXT measured, send-post-*, cross-notify-settext,
  cross-callback-settext; the rest of the list is Microsoft's documented
  pointer-carrying messages: WM_CREATE, WM_GETMINMAXINFO, WM_DRAWITEM,
  WM_MEASUREITEM, WM_DELETEITEM, WM_COMPAREITEM, WM_WINDOWPOSCHANGING/ED,
  WM_COPYDATA, WM_NOTIFY, WM_HELP, WM_STYLECHANGING/ED, WM_NCCREATE,
  WM_NCCALCSIZE). Messages above 0xFFFF keep their value (send-post-big-message).
- *Thread messages.* PostThreadMessage to a thread without a queue, an
  unknown thread or 0 is ERROR_INVALID_THREAD_ID; the message is lost
  (send-post-thread-*). A thread's first user32 call gives it a queue, as
  Windows makes a thread a GUI thread at its first win32k call
  (com-left-*-thread-message: a thread message to the caller itself).

**Rules out:** calling a window procedure from the host; holding a state
lock across a procedure or a round trip; a send that blocks its sender
without serving its sent work (except SMTO_BLOCK); delivering a send that
timed out before its receiver took it.
