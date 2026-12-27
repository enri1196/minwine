# D1411. Attaching, letting go and the end of a debuggee

- **Status:** active
- **Recorded:** 2026-12-27
- **Milestone:** M11
- **Amended by:** D1417
- **Superseded by:** —

What the review of package P18 changed in D1326. Decided by the reviewing
agent, and flagged for review in the pull request. No native run has covered any
of it: every rule below is inferred.

- **Attaching reports the process at once.** `DebugActiveProcess` returns when the
  process event is there, so that a wait of 0 milliseconds finds it, and also for a
  process created suspended that has not been resumed. Its threads, the modules
  mapped so far and the thread that breaks in follow. Before, a suspended process
  was reported only once it was resumed, and the exception of the break-in thread
  could come first. A process created with `CREATE_SUSPENDED` and a debug flag
  still reports nothing before it is resumed.
- **Nothing is reported after the end.** From `TerminateProcess` by the debugger, or
  the process event of the end, no thread of the program runs on: one whose
  exception is continued then does not come back. Before, it raised the exception
  again, and the debugger got it after `EXIT_PROCESS_DEBUG_EVENT`. A process that
  is ending already when its debugger goes keeps its own exit code.
- **`DebugActiveProcessStop` closes the process and thread handles** that the
  events of the process gave. Learn has the system close them with the exit events,
  which do not come any more.
- **A 64-bit debugger attaches to a 32-bit process.** The thread that breaks in
  starts at the `DbgUiRemoteBreakin` of the 32-bit ntdll, since these processes have
  no 64-bit one, and the exception is `STATUS_WX86_BREAKPOINT` as the initial one
  is. Before, it ran at the 64-bit address and its fault ended the debuggee. Any other
  64-bit start address of a thread in a 32-bit debuggee is `STATUS_NOT_SUPPORTED`.
- **`NtWaitForDebugEvent` looks at its buffer first**: one that cannot be written is
  `STATUS_ACCESS_VIOLATION`, and the event stays.
