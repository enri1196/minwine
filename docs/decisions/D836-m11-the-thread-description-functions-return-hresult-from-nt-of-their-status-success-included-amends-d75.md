# D836. M11: the thread description functions return HRESULT_FROM_NT of their status, success included (amends D75)

- **Status:** active
- **Recorded:** 2026-12-12
- **Milestone:** M11
- **Amended by:** —
- **Superseded by:** —

**Decision.** `SetThreadDescription` and `GetThreadDescription`
(kernelbase) return `HRESULT_FROM_NT(status)` for every status the NT
call gives, success included: `0x10000000` when they succeed, not `S_OK`
(0). A failure keeps its value (`0xD0000008` for a bad handle,
`0xD0000024` for a handle that is not a thread). D75 said Windows returns
`S_OK` and only the pinned Wine returns `HRESULT_FROM_NT(STATUS_SUCCESS)`;
that part of D75 is replaced. `m6_selfcheck` now checks `0x10000000`.

## Why

- **The Last of Us Part I needs it.** Its `ndsys::CreateThread`
  (`corelib/system/platform/thread-win.cpp`, tlou-i.exe 1.1.5.0) calls
  `SetThreadDescription` and asserts the result nonzero:
  - `0x1404123f4`: the static CRT's `_beginthreadex(NULL, stack, ...,
    CREATE_SUSPENDED, &id)`, asserted `threadHandle != 0`;
  - `0x1404124cf`: `SetThreadDescription(handle, name)`, where the name is
    the job's name widened into a 0x200-byte buffer; then
    `test eax,eax; jne` past an `ASSERTION: retval` (`0x14041252e`, the
    string `retval` at `0x14298be7c`);
  - then `SetThreadPriority` (`0x14041254c`, also asserted `retval`),
    `GetProcessAffinityMask` and `SetThreadAffinityMask`.
  Under minwine `SetThreadDescription` returned 0, so the game stopped at
  that assertion (run r4-direct of the three-games work).
- **What is known about Windows.** The SDK's `HRESULT_FROM_NT(x)` is
  `x | FACILITY_NT_BIT` with no special case for success, unlike
  `HRESULT_FROM_WIN32`. The game's assertion has to pass on Windows, where
  it ships, so Windows' `SetThreadDescription` returns a nonzero value on
  success. That is inferred from the game, not observed in a native run.
  `0x10000000` is the value `HRESULT_FROM_NT(STATUS_SUCCESS)` gives, and
  the pinned Wine 11.23 returns it. `GetThreadDescription` returning the
  same on success is inferred from the same pattern and not observed
  natively.

## Tests

- `tests/guest-progs/m11_nd_thread.c` and the conformance case
  `m11_nd_thread` (Wine oracle, Wine matches): the game's sequence call for
  call, the description seen from the thread itself, an empty description,
  an event handle and a bad handle.
- `m6_selfcheck` checks `0x10000000` for both functions.

## Rules out

A success value of `S_OK` from either function, and any special case that
turns a success status into 0.
