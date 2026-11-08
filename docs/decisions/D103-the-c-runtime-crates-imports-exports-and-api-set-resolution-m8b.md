# D103. The C runtime: crates, imports, exports and API set resolution (M8b)

- **Status:** active
- **Recorded:** —
- **Milestone:** M8b
- **Amended by:** —
- **Superseded by:** —

Decided with the user on 2026-10-27. The CRT uses only what Rust itself
provides (`core`), no third-party crate or C code: relibc was considered
and rejected (POSIX ABI and behaviour, `long` and `wchar_t` of the wrong
size, nightly only, its POSIX symbols would leak into the export table),
and so was the `libm` crate.

- **Crates.** `crates/crt` is `no_std` with no `unsafe`, shared with the
  guest workspace like `rtl` (D48) and unit-tested on the host. It holds the
  logic that needs no guest state: the printf and scanf engines,
  `strto*`, the argv parser, text-mode translation, time conversion and
  math. `guest-dlls/ucrtbase` and `guest-dlls/vcruntime140` hold the
  exports and the process state. Guest pointers stay confined to `ptr.rs` /
  `imports.rs` (D11). The CRT uses no `alloc` crate: every allocation is an
  explicit heap call.
- **Imports.** ucrtbase imports ntdll and kernelbase, as Windows' ucrtbase
  reaches kernelbase through `api-ms-win-core-*`. vcruntime140 imports
  ntdll and ucrtbase. Preferred bases are those of `docs/abi.md`.
- **API sets.** `api-ms-win-crt-*` already map to `ucrtbase.dll` in the
  10.0.19045 schema (`api/apiset.txt`). The loader takes an API set host
  from System32 only (`host_name`), so an app-local `ucrtbase.dll` behind an
  API set is ignored, as on Windows 10, where the system UCRT always wins.
  `vcruntime140.dll` and a directly named `ucrtbase.dll` follow the normal
  search order (application directory first), so an app that ships
  Microsoft's `vcruntime140.dll` runs it over our ucrtbase, as on Windows.
- **Variadic functions.** Stable Rust cannot define a C-variadic function,
  and UCRT mostly does not need one: its headers inline `printf` and
  friends as calls to `__stdio_common_v*` with a `va_list`, which on Win64
  is a pointer to 8-byte argument slots. The few variadic exports that are
  called with a variable count (msvcrt's printf family, `_cprintf`,
  `_execl`…) get a `global_asm!` thunk that spills RCX, RDX, R8 and R9 to
  the home area and passes the address of the first variadic slot (Win64
  passes variadic floats in the integer registers too). Exports with one
  optional trailing argument (`_open`, `_sopen`) are ordinary functions:
  that argument is in its register either way.
- **Mem functions.** `memcpy`, `memmove`, `memset`, `memcmp` and `strlen`
  exist once, as guest-common's `global_asm!` symbols (D11). ucrtbase and
  vcruntime140 export them with `.drectve` `-export:` directives, as
  forwarders are emitted (D12); guest-build gains that form.
- **Not covered here.** vcruntime140's C++ exception support
  (`__CxxFrameHandler3`/`4`, `_CxxThrowException`, `__current_exception*`)
  gets its own entry when it is built: FH3 first, because Rust MSVC
  programs use it (hexyl), FH4 when a corpus program needs it.
  `__C_specific_handler` is a forwarder to ntdll's (M7).
