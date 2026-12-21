# D1029. ntdll's system call exports have Windows' stub shape and jump to the Rust body (amends D953, D1010)

- **Status:** active
- **Recorded:** 2026-12-21
- **Milestone:** M11
- **Amended by:** —
- **Superseded by:** —

Every `Nt*` export of minwine's ntdll that has a `Zw*` alias, that is,
every function D953 numbers, now begins at its exported address with the
shape of a Windows x64 system call stub: `4C 8B D1` (`mov r10, rcx`) and
`B8 <N as imm32>` (`mov eax, N`), where `N` is the export's D953 number,
its position among the `Zw*` exports in address order. The stub then jumps
to the existing Rust function. It does not execute a `syscall`: the
`Nt*` and `Zw*` names both lead to the stub, and a call through it costs
three more instructions than before. A raw `syscall` with `N`, issued by a
program that read `N` from the stub, still reaches the same function
through D953's dispatcher. The user made this call on 2026-12-21 ("jump
to Rust"). The alternative tail, a real `syscall` in the stub that Syscall
User Dispatch would turn into a `SIGSYS` on every NT call, was rejected
because a signal round trip per call (about 600 ns, D977's measurement)
would cost speed; the user had asked specifically whether this change could
cost frame rate.

## What it replaces

- **D953, "Ruled out", the bullet "Prologue parsers".** D953 said that
  programs reading `mov r10, rcx; mov eax, imm32` from a `Zw*` export
  ("Hell's Gate") are not handled, because minwine's exports were Rust
  functions without that prologue. They are handled now: the immediate is
  the number D953's dispatcher answers. The rest of D953 stands: the
  numbering rule (number `n` is the `n`-th `Zw*` export in address order),
  the dispatch mechanism, and the ruling-out of Windows' per-build service
  numbers. The numbers themselves change with this entry, as they could
  with any ntdll build (`docs/abi.md`).
- **D1010, its "Context" paragraph on the first byte of `NtCreateThread`.**
  The PS PC SDK packer's check 0x6D reads that byte. It was the first byte
  of a Rust prologue; it is now `0x4C`, the first byte of Windows' own stub
  (that Windows' `NtCreateThread` begins with `4C 8B D1` is the documented
  shape of every system call stub, not observed in a native run here). The
  rest of D1010 stands.

D1011 is unchanged: a raw `syscall` still goes to the gate or to the
private `raw_Nt*` copy by the number's name, never through the export's
bytes, so a program that patches a stub does not change what a raw
`syscall` does. D975, D977, D982 and D990 are unchanged.

## Layout

Each stub is 32 bytes at a 32-byte-aligned address, as in Windows
10.0.26100, where a stub is `4C 8B D1`, `B8 N 00 00`,
`F6 04 25 08 03 FE 7F 01` (`test byte [0x7FFE0308], 1`), `75 03`,
`0F 05` (`syscall`), `C3`, `CD 2E` (`int 0x2E`), `C3`, then padding.
minwine's stub is:

| offset | bytes | instruction | Windows has |
|---|---|---|---|
| +0x00 | `4C 8B D1` | `mov r10, rcx` | the same |
| +0x03 | `B8 N` | `mov eax, N` | the same |
| +0x08 | `E9 rel32` | `jmp` to the Rust function | `test byte [0x7FFE0308], 1` |
| +0x0D | `0F 1F 44 00 00` | 5-byte `nop`, never run | the rest of the `test`, `jne +3` |
| +0x12 | `0F 05` | `syscall` | the same |
| +0x14 | `C3` | `ret` | the same |
| +0x15 | `CD 2E` | `int 0x2E` | the same |
| +0x17 | `C3` | `ret` | the same |
| +0x18 | `0F 1F 84 00 00 00 00 00` | 8-byte `nop` | padding |

- **The first 8 bytes are Windows'.** A reader that checks
  `4C 8B D1 B8` and takes the number from bytes 4 to 7 gets `N`.
- **`syscall; ret` at +0x12 and `int 0x2E; ret` at +0x15 are Windows'.**
  A reader that looks for `0F 05` at +0x12, or jumps there with RAX and R10
  set to make an "indirect" system call from inside ntdll, finds a real
  `syscall`. Executed, it is a raw `syscall` in the guest range and goes
  through D953's dispatcher to the same function, and the `ret` after it
  returns to the reader's caller. Nothing of minwine's own executes it.
- **Stubs are 0x20 apart in number order,** so a reader that walks from
  one stub to the next in steps of 0x20, or that sorts the `Zw*` exports by
  address, sees consecutive numbers.
- **What differs from Windows** is bytes +0x08 to +0x11: the `jmp`, then a
  `nop` that keeps every byte of the stub decodable (a hook engine that
  decodes past the `jmp` to find room for a 14-byte jump does not meet an
  invalid opcode). The `jmp` sits where the KUSER_SHARED_DATA test sits on
  Windows, not at +0x00 or +0x03, where hook checks look for one.
  Considered and not chosen:
  - keeping the `test` and `jne` and setting `SystemCall` (0x308) in
    KUSER_SHARED_DATA so the `jne` is taken: one more load and branch per
    call, a changed shared-data field that programs can read, and the
    `int 0x2E` target would still have to become a jump;
  - the `jmp` at +0x0D after Windows' 8-byte `test`: the `jne` that
    follows would make the path depend on that field again.

## Numbering

The stubs are generated at build time from `guest-dlls/ntdll/exports.def`:
`guest_build::syscall_stubs_asm` takes every `ZwX = NtX` alias line, sorts
them by `Zw*` name (byte order), and emits one stub per pair, in that
order, in one section (`.text$zw`), each numbered by its position. The
stubs are then the `Zw*` exports in address order, so the immediate of each
equals the number D953's rule gives at run time (`rtl::rawsys::zw_order`
over the export table). `cargo xtask check-guest-binaries` checks the built
DLL: every `Zw*` export and its `Nt*` name at one address, 32-byte aligned,
the bytes above, and the immediate equal to the address-order position.
The numbers are a pure function of the alias list: adding a `Zw*` export
renumbers the ones after it alphabetically, as adding an export moved
numbers before (`docs/abi.md` already says the numbers change with any
ntdll build).

**How the exports reach the stubs.** guest-build's `.drectve` directives
export `NtX` and `ZwX` at the stub's label (`minwine_sys_NtX`), and the
plain `ZwX = NtX` alias directive is no longer emitted for them. rustc's own
export list still names the Rust function `NtX`; llvm-mingw's lld keeps the
first of two exports of one name with different targets, and the
`.drectve` one comes first (checked with the pinned llvm-mingw 20261006 on
a scratch DLL, and on ntdll by the check above). Calls inside ntdll
between Rust functions do not pass through the stubs; calls from the other
guest DLLs and from programs go through the import or `GetProcAddress`
address, that is, through the stub.

## Evidence: observed and inferred

**Observed under minwine** (runs r41 to r45 and Proton run p2,
`target/hog-work/runs/`, not committed):
- Hogwarts Legacy's Denuvo makes raw `syscall`s whose number is
  0xFFFFFFFF under minwine (ntdll's log line "raw syscall number
  0xFFFFFFFF names no Zw export"), maps `ntdll.dll` from disk four times,
  and tries to load `win32u.dll`. The process then faults at
  `HogwartsLegacy.exe+0x150E312A`.
- In experiment r45 (reverted), Windows-shaped stubs on four exports made
  all of that go away: no 0xFFFFFFFF number, no fault there, and the game
  reached DXVK and Unreal Engine startup.

**Inferred, not observed:**
- that Denuvo reads `mov eax, imm32` from the stub bytes (of the mapped
  image or of the copies it maps from disk) to get its numbers;
- that it does the same on Windows.

**Documented Windows shape** (public disassembly of ntdll, not a native
run of this task): the 32-byte stub layout above.

## Cost

Interleaved `cargo xtask bench --engines minwine --samples 25` runs, the
old build (HEAD ff214aa0) and this one, on 2026-12-21: see "Measurement"
below. The path adds `mov r10, rcx`, `mov eax, imm32` and a direct `jmp`
to each call of an `Nt*`/`Zw*` export from outside ntdll: a few cycles
on a modern core, against tens of nanoseconds for the cheapest NT call.
Calls inside ntdll go to the Rust body directly and pay nothing.

## Measurement

Host cachyos-pc, 2026-12-21 and 2026-12-22. ns per operation, the median
of 25 samples (standard deviation in brackets), from two interleaved
rounds of `cargo xtask bench --engines minwine --samples 25 nt-query
wait-signalled file-read-4k event-ping-pong`, old, new, old, new; each
build from its own checkout (old in a worktree at ff214aa0):

| workload | old 1 | new 1 | old 2 | new 2 |
|---|---|---|---|---|
| nt-query | 128.298 (1.617) | 133.919 (2.711) | 128.419 (2.432) | 134.621 (2.765) |
| wait-signalled | 4.223 (0.054) | 4.220 (0.133) | 4.238 (0.099) | 4.227 (0.078) |
| file-read-4k | 219.750 (2.561) | 221.813 (1.700) | 220.451 (2.567) | 220.776 (0.974) |
| event-ping-pong | 120.265 (8.460) | 120.030 (6.825) | 121.430 (6.635) | 120.915 (7.130) |

`nt-query` (one `NtQueryInformationProcess` per operation, called from
the program through the export) moved +4.6%. That run changed both the
guest DLLs and the host binary, built from another checkout. Split
apart, 15 interleaved launches each of `bench_nt_query.exe`, with the
same release CLI and only the guest DLL set swapped:

| guest DLLs | median | min |
|---|---|---|
| ff214aa0 | 126.3 ns | 125.6 ns |
| this change | 127.4 ns | 126.7 ns |

and with the old guest DLLs and only the host binary swapped, 129.4 ns
(the worktree's build) against 126.1 ns (this checkout's). The stub costs
about 1 ns per exported call (+0.9%); the rest of the bench's +4.6% is
the host binary's code layout, which moves this workload by ±2.5% with
no change to the code on its path (as D324 found for lock workloads).
The other three workloads stay within their noise: a 1 ns step is
below `event-ping-pong`'s and `file-read-4k`'s spread, and
`wait-signalled` (4.2 ns) does not change at all.

## Tests

- `guest-build`: `syscall_stubs_asm` emits the stubs in name order with
  their numbers and the export directives, and the aliases it takes over
  are left out of `forwarders.s` (host tests).
- `xtask`: the stub check of `check-guest-binaries` (host test over a
  synthetic image, and run over the built ntdll).
- `tests/guest-progs/m11_syscall_stub.c`, conformance case
  `m11_syscall_stub` (self-checking, `oracle = no`): every `Zw*` export has
  the shape, the `Nt*` name at the same address, the number equal to its
  address-order position, 32-byte alignment and `0F 05 C3` at +0x12; a
  raw `syscall` with the number read from `ZwClose`'s, `ZwWaitForSingleObject`'s
  and `ZwQueryInformationProcess`'s stubs returns what the export returns,
  directly and through the stub's own `syscall` at +0x12.

## Rules out

- A real `syscall` on the normal call path of an export.
- Windows' service numbers in the stubs (D953 still rules them out).
- Stubs written by hand per function.
