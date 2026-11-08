# D164. vcruntime140's memory and C SEH checkpoint (M8b Task 12)

- **Status:** active
- **Recorded:** 2026-11-03
- **Milestone:** M8b
- **Amended by:** —
- **Superseded by:** —

Recorded for the user's review on 2026-11-03. It applies D103 to the first
build of `guest-dlls/vcruntime140` and makes the choices D103 left open.

- **Exports.** Exactly six: `memcpy`, `memmove`, `memset` and `memcmp`
  (guest-common's assembly, D11, through `exports.def` aliases, the same
  code ucrtbase and msvcrt export), `memchr`, and `__C_specific_handler`
  as a forwarder to ntdll's (D103, M7). `memchr` is included because it
  is one of vcruntime140's five memory exports and needs no state. It is
  a Rust byte loop over `guest_common::ptr::read_u8`, so the DLL has no
  `unsafe` of its own. The loop reads bytes in order and stops at the
  match (C11 7.24.5.1). The release build compiles it to a leaf loop
  with no call, so compiler lowering cannot call back into it.
- **Left out at this checkpoint.** Every other vcruntime140 export binds
  to the loader's fail-closed thunk. This covers the string functions
  (`strchr`, `strrchr`, `strstr`, `wcschr`, `wcsrchr`, `wcsstr`), which
  are not memory functions. It covers `longjmp`, `__intrinsic_setjmp(ex)`
  and `_local_unwind`: ntdll has them, and ucrtbase already forwards
  `longjmp` and both `__intrinsic_setjmp` names, but Task 12 names only
  the SEH handler. It also covers
  `__C_specific_handler_noexcept` and the C++ surface
  (`__CxxFrameHandler*`, `_CxxThrowException`, `__current_exception*`,
  `__std_*`), which belongs to Tasks 13 and 14. This checkpoint claims
  no C++ handler support.
- **Imports.** None. `build.rs` lists no import library. D103's direction
  (ntdll and ucrtbase only) is now enforced on the built binaries.
  `cargo xtask check-guest-binaries` holds a table (`GUEST_DLLS` in
  `xtask/src/checks.rs`) of each guest DLL's preferred base and the DLLs
  it may import from. A unit test compares that table with
  `docs/abi.md`. The check also requires each `exports.def` forwarder to
  be a forwarder to the same target in the built DLL.
- **The forwarder is observable.** On Windows, vcruntime140 has its own
  `__C_specific_handler`. Here, `GetProcAddress` and an import slot
  return ntdll's address. This is the same handler that kernel32's and
  ucrtbase's forwarders reach.
- **Tests are self-checks (D49).** `vcruntime140_mem` asserts only
  documented behaviour (Microsoft Learn: "memcpy, wmemcpy", "memmove,
  wmemmove", "memset, wmemset", "memcmp, wmemcmp", "memchr, wmemchr",
  "x64 ABI conventions" for the callee-saved registers and the direction
  flag, "x64 exception handling" for the language handler). It is
  expected to pass against Microsoft's DLL as well, but that has not been
  run because no Windows host is available. It is not an oracle case
  because the pinned oracle `wine-11.20` (D17) is not installed:
  `wine --version` prints `wine-11.21`. Changing the pin is D17's
  decision and was not taken. `vcruntime140_image` checks minwine's ABI:
  the base, the exact export directory, the forwarder, no leaked
  guest-common symbols, and relocation when the base is taken. Windows
  would fail it by design.
- **Not asserted.** The size of `memcmp`'s result (only its sign is
  documented). `memcpy` on overlapping buffers (undefined). The fault
  address where a vectorized copy could legitimately report another byte
  of the same access: the address is checked only where the first byte
  touched is the inaccessible page's first byte. Inside a mem function,
  the exception address is checked only to lie inside vcruntime140. The
  page-edge `memchr` case relies on the C11 rule, and on Microsoft's
  aligned reads never crossing a page. Windows has not been observed for
  either.
- **Not installed into a prefix.** `crates/cli/src/prefix.rs` still
  installs ntdll, kernelbase, kernel32, user32, ucrtbase and msvcrt.
  vcruntime140 reaches a program only through `--system32` (the
  conformance runs). Installing it would change MSVC-built programs
  under a default prefix: instead of failing at load with
  `STATUS_DLL_NOT_FOUND`, they would fail at their first call to an
  export not built yet. Task 14 has to check app-local bundles, such as
  Python's, before that change is made. The timing is the user's
  decision. `docs/known-dlls.txt` does not list vcruntime140.dll, so it
  is never synthesized.

**Open, pending the user's answer (2026-11-03).** Two points stay open as
decided for this checkpoint. First, vcruntime140.dll is not installed into
the prefix: the app-local check stays in Task 14. Second, Task 12 does not
add forwarders for `longjmp`, `__intrinsic_setjmp(ex)` or `_local_unwind`.

**Validation gate (2026-11-03).** The full `cargo xtask ci` was not run for
this checkpoint, on the user's decision: its `math_reference` steps exercise
the math exports, which this task does not touch, and cost about 2 h 20 min
(debug) and 35 min (release). The non-math steps of the gate were run
instead (`target/m8b/task12/gate-nonmath-20261103-191749/`), all exit 0. The
user confirmed on 2026-11-03 that this replaces the full gate for Task 12, and
Task 12 is marked `[DONE]` on that basis.
