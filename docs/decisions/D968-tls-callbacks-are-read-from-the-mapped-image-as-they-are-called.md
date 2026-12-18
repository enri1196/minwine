# D968. TLS callbacks are read from the mapped image as they are called (amends D20)

- **Status:** active
- **Recorded:** 2026-12-18
- **Milestone:** M11
- **Amended by:** —
- **Superseded by:** —

`pe::tls` no longer reads or checks a TLS directory's callback array. It
returns the array's address (`TlsInfo::callbacks_rva`) after checking that
the array starts inside the image. The runtime reads the entries from the
mapped image each time it calls them, after imports are bound and
relocations applied, one entry at a time until a NULL entry, at most
`pe::MAX_TLS_CALLBACKS` (1,024). An unreadable entry or a longer array ends
the walk with a `MinwineLog` line. This replaces D20's parse-time read of
the callbacks.

## Context

God of War Ragnarök's PS PC SDK (D958, D962) starts three children:
`PsPcSdkAppMgr.exe`, `PsPcSdkCore.exe` and `PsPcSdkTelemetry.exe`. All three
are packed and import only `preloader.dll`. In each, the TLS directory's
`AddressOfCallBacks` points into the import address table:
`PsPcSdkAppMgr.exe`'s callback array at VA 0x1400e9866 is the first thunk
of its `preloader.dll` import, an import by ordinal 1. On disk the entry is
the ordinal (0x8000000000000001), not an address. Once the loader binds the
import, the entry is `preloader.dll`'s export 1, and the next thunk, the
import table's NULL, ends the array.

D20 read the array from the image as parsed, before binding, and refused
an entry outside the image. Each child therefore exited 1 within about
10 ms with `TLS directory: callback outside the image`. The SDK then logged
`rpcrt4: no server at ncalrpc:[\\RPC Control\\PsPcSdkAppMgrServer-<pid>]`
until its 30-second connection timeout, and `scePsPcInitialize` returned
`SCE_PSPC_ERROR_INTERNAL` (0x8a800106). The lines are in
`docs/m11-evidence/pspc-appmgr/appmgr-trace.txt` (run am5).

## Why this is Windows' order

The PE format specification describes `AddressOfCallBacks` as a VA to an
array of callback addresses ended by NULL. Windows' loader calls the
callbacks after the image is mapped, relocated and bound, so it reads
whatever the array holds then. That the loader reads the entries only at
call time is inferred from this program, which works only that way.
Windows' loader was not observed for this entry. The packer trick is known
publicly as a TLS callback in the import table.

## Consequences

- `pe` validates less: only "callback array outside the image" remains a
  `PeError`. The 1,024-entry bound moves from the parser to the runtime.
- A callback array that changes between process attach and detach is read
  again for each.
- On Windows an unreadable entry is an access violation inside the loader.
  minwine logs and stops the walk instead. This is a choice: a fault there
  would end the process, and no program is known to rely on it.
- Tests: `pe` tests (`tls` cases), `loader`'s `m1_fixtures`
  (`tls_directory_of_the_fixture` reads the entries from mapped memory), and
  `runtime`'s `tls_callbacks_are_read_from_memory_as_they_are_called`. The
  guest programs `tests/guest-progs/m11_tls_iat.c` and `m11_tls_iat_dll.c`
  put an exe's callback array on its own import thunk.
