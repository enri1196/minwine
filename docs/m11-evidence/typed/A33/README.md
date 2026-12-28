# Native run A33 of the typing work

Run 52338737421 of `m11-three-games-windows.yml`, 2026-12-28, on GitHub's windows-2025 runner (Windows Server
2025), from the commit of `typed/a-nt` that `source-revision.txt` names. The files are as the run made them,
`SHA256SUMS` included. All for D1427; the 64-bit and the 32-bit programs give the same answers.

**`m11_ntdll_pool`**, **`m11_ntdll_threads`**, their 32-bit forms and **`m9_pool_races`** pass all checks. The last had
no native run before.

**`m11_ntdll_instance_probe`** (exit codes of parts are answers):
- a mutex, a critical section and a DLL can be asked for once in a callback too; a second one raises 0xC000000D and
  the first is done. All five actions of one callback are done;
- NULL for an event, a DLL or a critical section raises 0xC000000D in the caller. Nobody asked for NULL as a semaphore or
  as a mutex;
- an action that fails when the callback has returned raises in ntdll, in the pool's thread: 0xC000070B for an event,
  0xC000070C for a semaphore, 0xC000070D for a mutex. A DLL was not asked;
- `CallbackMayRunLong` raises 0xC000000D the second time after a no as well, and the first time if the environment says
  that the callback runs long. After `DisassociateCurrentThreadFromCallback` it answers as usual, and an event can still
  be asked for.
