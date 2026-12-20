# D1011. A raw syscall goes to the gate, not through the export's bytes

- **Status:** active
- **Recorded:** 2026-12-20
- **Milestone:** M11
- **Amended by:** —
- **Superseded by:** —

A raw `syscall` whose number names a `Zw*` export (D953) no longer runs
that export's code. When the export is a plain gate call, ntdll's raw entry
makes the gate call for that `Sysno` itself, with the arguments the
`syscall` gave. When the export has guest-side logic, ntdll keeps a
private, unexported copy of it (`raw_Nt*`) and the raw entry calls that.
Patching an `Nt*`/`Zw*` export's bytes therefore never changes what a raw
`syscall` does, as on Windows, where `syscall` enters the kernel and
user-mode patches cannot reach it. The user chose this design on
2026-12-20 ("direct to gate") over keeping D953's export call.

## How

- `rawsys.rs` classifies every `Zw*` export once, in address order (D953's
  numbering is unchanged): a private implementation if the export has one
  (31 functions, listed in `private()`), else the gate (`GATE[nr]` holds
  `Sysno + 1`), else the export's own address (calls that are not NT system
  calls, kept as before).
- The gate path, `raw_syscall_gate(nr, args)`, reads the call's argument
  count from `nt_types::syscall::SYSCALLS` and copies at most 16 arguments.
  The exit path is the existing one, so the instrumentation callback (D990)
  and the trap-flag exit (D982) apply unchanged.
- Each export with logic and its `raw_*` copy share one `#[inline(always)]`
  body. Both are real functions with their own prologue: Rust's function
  merging would otherwise make one an alias or a `jmp` to the other, and a
  patch of the export would then reach the raw path again, or the export
  would begin with a `jmp`, which looks like a hook to a program that reads
  export bytes.

## Why

The PS PC SDK packer in God of War Ragnarök's `runtime.dll` hooks
`NtProtectVirtualMemory` and other `Nt*` exports, then issues raw syscalls
that expect to bypass its own hooks. Under D953 the raw call ran the hooked
export and got the hook's `STATUS_SECTION_PROTECTION`.

## Tests

`m11_raw_syscall_patched` (oracle = no) patches `NtClose`,
`NtWaitForSingleObject` and `NtProtectVirtualMemory` to return
`STATUS_ACCESS_DENIED` and checks that the exports return it while raw
syscalls of the same numbers still reach the service. `m11_raw_syscall`
keeps passing.

## Rules out

Running an export's current bytes for a raw syscall; resolving raw numbers
through `GetProcAddress`-visible code at call time.
