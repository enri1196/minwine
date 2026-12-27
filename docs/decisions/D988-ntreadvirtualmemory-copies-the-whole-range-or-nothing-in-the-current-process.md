# D988. NtReadVirtualMemory copies the whole range or nothing, in the current process

- **Status:** active
- **Recorded:** 2026-12-19
- **Milestone:** M11
- **Amended by:** D1326, D1417
- **Superseded by:** —

minwine's ntdll exports `NtReadVirtualMemory` and `ZwReadVirtualMemory`. The
call is syscall 191, a `Local` call that the runtime handles
(`crates/runtime/src/local.rs` `read_virtual_memory`). It reads the current
process only: another process's handle is `STATUS_NOT_SUPPORTED`. When the
source range is not all readable committed memory, or the destination is
not all writable committed memory, the call copies nothing, writes 0 to
`*NumberOfBytesRead` and returns `STATUS_PARTIAL_COPY` (0x8000000D).

## Why

The PS PC SDK packer (`runtime.dll` in God of War Ragnarök's SDK helpers)
reads its own image with this call through a raw `syscall` (runs am95 to
am97 under minwine, D986). Without the export, the packer's number for it
named nothing.

## Observed on Windows 26100

Native run 50495258775 of `m11_pspc_ntcalls_probe`
(`docs/m11-evidence/pspc-ntcalls/run-50495258775/`) showed these results:

- `rvm.image`: 4096 bytes of the program's own image are read, and the
  bytes match;
- a range running from a committed page into a reserved one
  (`into_reserved`), a reserved address (`reserved`), a range past the end
  of its region (`straddle`), address 0 (`address0`) and a read-only
  destination (`bad_destination`) all give `STATUS_PARTIAL_COPY`, with 0
  read. For `into_reserved`, not even the committed first page was copied;
- a NULL `NumberOfBytesRead` and a length of 0 both succeed;
- a thread handle as the process gives `STATUS_OBJECT_TYPE_MISMATCH`.

## Inferred, not observed

- A range that wraps, or that ends past the highest user address
  (0x7FFF_FFFE_FFFF), is `STATUS_ACCESS_VIOLATION`. It is checked before
  the handle, and `NumberOfBytesRead` is not written. This order is
  ReactOS's.
- `NumberOfBytesRead` is probed for writing before the handle is checked.
- The access right needed is `PROCESS_VM_READ`.
- When a page is freed while the copy runs, the copy stops there. The call
  returns `STATUS_PARTIAL_COPY` with the count copied before that page.

## Consequences

- The copy is made in 64 KiB chunks through `GuestMemory`, after both
  ranges are checked against the VA manager under its lock.
- Reading another process's memory is not supported; no target program
  needs it yet.
