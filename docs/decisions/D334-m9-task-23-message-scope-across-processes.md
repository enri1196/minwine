# D334. M9 Task 23: message scope across processes

- **Status:** active
- **Recorded:** 2026-11-16
- **Milestone:** M9
- **Amended by:** D483
- **Superseded by:** —

**Context.** Task 23 asks for cross-process message scope to be defined
separately and forbids passing raw pointers between application address
spaces. Each minwine process has its own runtime and window state (D234):
HWNDs, class atoms, queues and timers are per process.

**Decision.**
- *Windows and queues are per process.* An HWND of another process is not
  a window here: every function answers ERROR_INVALID_WINDOW_HANDLE, as for
  any invalid handle. PostThreadMessage to a thread of another process is
  ERROR_INVALID_THREAD_ID. Nothing crosses a process boundary, so no
  message parameter, pointer or not, ever reaches another address space.
- *HWND_BROADCAST* (0xFFFF) reaches this process's live top-level windows
  only. PostMessage posts to each; SendMessage, SendMessageTimeout and
  SendNotifyMessage queue a notify send to each and return TRUE at once
  with result 0 (the sender does not wait for them).
- *Pointer messages* cannot be posted or sent without waiting even inside a
  process (ERROR_MESSAGE_SYNC_ONLY, D329); within the process a waiting
  send passes the pointer as it is, in the one address space.
- *Later.* Messages between processes (DDE, WM_COPYDATA marshaling, a
  desktop shared by processes) need a shared window namespace in the
  family arena (D272) and per-message marshaling; a task that needs them
  adds them by a new entry.

**Rules out:** passing a pointer value between processes; a shared HWND
namespace without per-message marshaling.
