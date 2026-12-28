# Native run A31 of the typing work

Run 52314991875 of `m11-three-games-windows.yml`, 2026-12-28, on GitHub's windows-2025 runner (Windows Server
2025), from the commit of `typed/a-nt` that `source-revision.txt` names. The files are as the run made them,
`SHA256SUMS` included.

For D1426: **`m11_ntdll_state`**, **`m11_b_p04_path_checks`** and their 32-bit forms pass all checks.

For D1427:

**`m11_ntdll_pool`** and its 32-bit form fail the same five parts, so these expect what Windows does not do:
- `pool-closed-early` and `pool-threads-end` do not end: once a pool is closed, work that is queued for it does not run,
  and a wait for that work does not return. The probe says the same (1 of 3 queued callbacks ran, none of 3 later);
- `queue-and-its-timers` and `queue-timers-set` end with exception 0xC000000D in ntdll: a timer was deleted, or set,
  whose queue was being deleted;
- `leaves.user-stack`: a stack whose place cannot be written stays allocated on Windows too.
All other parts pass.

**`m11_ntdll_threads_probe`** and its 32-bit form give the same answers but for sizes, one status and one flag:
- the `Tp*` functions raise 0xC000000D for NULL, for no callback, and for a pool closed or a flag that is unknown; an
  unknown priority in an environment is that status, not raised;
- a maximum that is raised starts threads for the work that is queued; a minimum above the maximum is refused;
- a set event with a timeout of 0 is a wait that succeeded, not one that timed out;
- a wait for a mutex, for a closed handle or for a registry key raises 0xC000070A;
- a second deletion of a timer raises 0xC000000D;
- a registered wait for no object is refused and its place left as it was;
- `RtlCreateUserStack` commits as asked and has a guard page below;
- the parts `instances`, `waits` and `timer-deleted-twice` ended early, so what they ask after that is not answered.
