# D331. M9 Task 23: MsgWaitForMultipleObjects and queue waits on the queue's readiness source

- **Status:** active
- **Recorded:** 2026-11-16
- **Milestone:** M9
- **Amended by:** —
- **Superseded by:** —

**Context.** Task 04's GetMessage slept 4 ms between looks at its queue.
Task 23 needs MsgWaitForMultipleObjects(Ex), WaitMessage and the waits of
GetMessage and of a sender without polling and without lost wake-ups, in
the sync engine (D69) with Task 06's readiness sources (D243). Rules are
runs r1 and r2 of `m9_msg_probe` (D329), by line.

**Decision.**
- *Each thread's queue has a `ReadySource`* of the NT layer's engine, made
  with the queue. A wait states what it waits for (`Wake`): new input of a
  mask, any input of a mask (MWMO_INPUTAVAILABLE), or a send's reply plus
  sent work. Arming it under the window-state lock either finds it
  satisfied or consumes the source; a producer (a post, a send, a reply, a
  quit, an invalidated window, a platform event) notifies the source under
  the same lock only when the waiter's condition holds. So a wake cannot be
  lost between the look and the wait, and a wait does not wake for what it
  does not want.
- *MsgWaitForMultipleObjectsEx* is one engine wait over the caller's
  objects, resolved as NtWaitForMultipleObjects resolves them
  (`NtLayer::message_wait`), followed by the queue's source (D243's
  `WaitOp::add_ready`): the queue is index nCount, so at most 63 handles
  (msgwait-count-64: ERROR_INVALID_PARAMETER). The queue is looked at before
  the objects: new input wins over a signalled event and over queued APCs
  (msgwait-event-and-input 1, msgwait-apc-and-input). Then: an object's
  index (lowest first), WAIT_ABANDONED_0 + i, the queue's index, an
  alertable wait's queued APCs (run by user32 through NtTestAlert before it
  returns WAIT_IO_COMPLETION; they win over a signalled event,
  msgwait-apc-and-event), WAIT_TIMEOUT. MWMO_WAITALL waits for every object
  and input together and returns 0 (msgwait-waitall-*). Bad flags,
  duplicated handles in a wait-all and more than 63 handles are
  ERROR_INVALID_PARAMETER; a bad or NULL handle and the pseudo-handles are
  ERROR_INVALID_HANDLE (msgwait-current-process); mask bits outside
  QS_VALID are ignored (msgwait-bad-mask). "New" is D330's new bits: input
  already seen by GetMessage, PeekMessage or GetQueueStatus does not end
  the wait (msgwait-old-post, msgwait-after-getqueuestatus); a wait marks
  nothing seen (msgwait-new-post-again). WM_QUIT counts as posted input
  (msgwait-quit-*). MsgWait never runs sent work: it returns for it under
  QS_SENDMESSAGE and leaves it (cross-msgwait-send, cross-msgwait-post-only).
- *Timers bound the wait:* with QS_TIMER in the mask, the engine wait ends
  at the next timer's due time and the wait looks again; otherwise only
  the caller's timeout ends it.
- *GetMessage, WaitMessage and a sender's wait* are the same engine wait on
  the source alone (plus a timer bound or the send's deadline);
  WaitMessage is MsgWaitForMultipleObjectsEx(0, NULL, INFINITE,
  QS_ALLINPUT, 0).
- *Native events.* The platform service calls a waker after it queues SDL
  window events (`platform::service::Client::set_waker`); the runtime
  posts them to the windows' queues at once, which notifies their sources.
  A GetMessage waiting for a close request wakes then, not at a poll.
- *The engine is unchanged*: no new object kind, no new path; NT waits keep
  their code and costs (D323, D324). Process exit cancels a queue wait as
  it cancels any engine wait (D72).

**Rules out:** polling a queue; a handle that resolves to a readiness
source (D243); running sent work inside MsgWait.
