# D25. Core tier fully planned; `--strict` in CI (M1)

- **Status:** active
- **Recorded:** —
- **Milestone:** M1
- **Amended by:** —
- **Superseded by:** —

Plan §5.1 made planning every core-tier function part of M1. The new `api/scope.txt` rules are **appended after** the existing ones, and since the first match wins, no function that already had a target changed (checked by diffing `--list '*'` before and after). In three layers:

1. **Milestone rules** for what M3 to M8 need: memory and string helpers (M3); paths, PEB lock, pointer encoding, version and system info, delay-load helpers, volume queries (M4); SLists, resources, barriers (M6); context, XState, frame walking (M7); NLS and locale (M8).
2. **`wontfix`** for plan §1 non-goals (APCs, overlapped I/O and completion ports, GUI callbacks, 16/32-bit, setting system state) and OS internals no console program reaches (UMS, enclaves, boot, drivers, power, TxF, WNF, telemetry, packaged apps, appcompat, tape).
3. **`later` rules by family**, written out explicitly: data structures (bitmaps, generic/AVL/hash tables), atoms, activation contexts, security, object namespace, timers and worker factories, child processes and fibers, debugging and profiling, hashes and compression, address and GUID strings, memory streams, registry helpers, system and SKU information, toolhelp and psapi, volumes and links, legacy `_l*`/LZ file APIs, computer names, thread-pool waits, error reporting, and the shlwapi/registry/perf functions kernelbase hosts for API sets. That covers 504 ntdll and 210 kernel32/kernelbase functions. The hosts of core-tier contracts that are not core-tier DLLs themselves (combase, coml2, shcore, ...) get `later` for all their exports, the style scope.txt already uses for later-tier DLLs. `--corpus` promotes anything a target program needs.

**No catch-all for core-tier DLLs.** A first draft ended ntdll and kernel32 with `plan ... * later`. That was rejected: a name added when the reference is regenerated would silently become `later` instead of failing `--strict`. With explicit families it fails CI until someone assigns it (checked by adding a fake ntdll export). Writing the families out also caught five functions the catch-all had misfiled as `later`: `NtdllDefWindowProc_A/W` (GUI), `RtlRemoteCall` (another thread's context) and `ReplacePartitionUnit`/`RequestDeviceWakeup` (hardware) are `wontfix`.

**Overlapped-I/O functions that corpus programs import are `later`, not `wontfix`.** Overlapped I/O is a non-goal: it would make the broker keep guest buffer and `IO_STATUS_BLOCK` addresses across calls, against plan §4.3. But corpus programs statically import some of the group:

- fd and sqlite3 import `GetOverlappedResult`, and fd imports `CancelIo`;
- gojq imports `CreateIoCompletionPort`, `GetQueuedCompletionStatusEx` and `PostQueuedCompletionStatus`, because Go's runtime poller is built on a completion port.

These, plus `GetQueuedCompletionStatus` and the ntdll `Nt*IoCompletion*` calls under them, are `later`. A completion port with no files attached is just a broker-side queue with post and wait, like an M6 event, and keeps no guest pointers across calls. If the M8 corpus run shows gojq reaching it, adding one is a plan change to discuss first.

The rest of the group stays `wontfix`: APCs (`QueueUserAPC*`, which would mean injecting code into guest threads), `CancelIoEx`, `CancelSynchronousIo`, `BindIoCompletionCallback`, wait completion packets and I/O rings. No corpus program imports any of them.

Result: 0 unplanned in the core tier. `cargo xtask ci` runs `api-status --strict`.
