# Native run A32 of the typing work

Run 52330972225 of `m11-three-games-windows.yml`, 2026-12-28, on GitHub's windows-2025 runner (Windows Server
2025), from the commit of `typed/a-nt` that `source-revision.txt` names. The files are as the run made them,
`SHA256SUMS` included. All for D1427; the 64-bit and the 32-bit programs give the same answers.

**`m11_ntdll_pool`** passes but for `queue-and-its-timers`, which does not end: Windows waits for ever when a
callback deletes its timer while the deletion of the queue waits for that callback. The part is no longer in the
self-checking set (it is run with `own`).

**`m11_ntdll_threads`** passes but for `timer-deleted-twice`, which ends with 0xC0000409: a timer deleted a second time
by its own callback, after a deletion of the timer (not of its queue). The part now deletes the queue first.

**`m11_ntdll_threads_follow_probe`**, parts whose exit code is an answer included:
- NULL raises 0xC000000D in every `Tp*` function but the wait object's, which read it (0xC0000005), and the pool's
  priority and stack sizes, which answer 0xC000000D;
- an action at a callback's return can be asked for once (event, semaphore); a second one raises 0xC000000D and the
  first is done. So do `CallbackMayRunLong` after a yes and a second `DisassociateCurrentThreadFromCallback`;
- a wait for a mutex, section, token, object directory, symbolic link, completion port or keyed event raises
  0xC000070A; a job, file, semaphore, timer, process and thread are taken. An armed wait that is refused another
  object is no longer armed for the first. After a wait time that cannot be read the wait object is stuck;
- a closed pool: work can be made and posted, a simple callback is taken, a timer and a wait can be set, and none of them
  runs. A wait for posted work returns only with cancel; the waits for the timer and for the wait return;
- a pool's base priority is taken by a new thread, not by one that is there;
- a second deletion of a timer raises 0xC000000D if its queue was deleted first (the queue's waiting deletion then does
  not return), and ends the process with 0xC0000409 if the timer was. An update of a deleted timer answers 0;
- a wait deregistered twice: one of the two raises 0xC000000D, the callback's if the first did not wait;
- a registration that is refused with 0xC000070A has set its place;
- a thread's handle is written before its ids;
- `EtwEventSetInformation`: class 3 takes one byte only; traits given a second time are 0x1F before they are read.
