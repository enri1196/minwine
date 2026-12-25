# D1177. M11: msvcp140's answers corrected from runs of Microsoft's DLL (amends D169, D881, D906)

- **Status:** active
- **Recorded:** 2026-12-24
- **Milestone:** M11
- **Amended by:** D1265
- **Superseded by:** —

Where Microsoft's `msvcp140.dll`, run under minwine beside a test program,
answers differently from ours in a question that is the DLL's own, ours follows
it. Five answers change, in both widths:

- **`codecvt<wchar_t, char>::do_in` and `do_out`** return `partial` when the
  room ends before the input. D906 took `ok` for the STL's answer; it is not.
- **`codecvt<wchar_t, char>::do_unshift`** returns `ok`, not `noconv`.
- **`basic_iostream<char>::swap`** exchanges the `basic_ios` parts and leaves
  each stream its `_Chcount`.
- **`time_put<char>::put`** to an iterator that has already failed still
  writes; the iterator returned stays failed (D881 wrote nothing).
- **`_Throw_Cpp_error`**: `what()` is `message: message`, such as "resource
  deadlock would occur: resource deadlock would occur" (D169 had it once).

## Evidence

The DLLs are those of the Visual C++ redistributables 14.52.37025, x64 and x86.
`m11_msvcp_observe.c` prints the values and judges nothing; its outputs are in
`docs/m11-evidence/msvcp-observe/`. Microsoft's two widths print the same lines,
and so do ours.

A DLL run under minwine shows what its own code does. It does not show what it
would do with Windows' `kernel32` and `ucrtbase` below it, so nothing is taken
from an answer that depends on those. No Windows run has been made; the probe
is ready for one.

After the change the seven msvcp140 and MFC test programs give, in each width,
the same output on Microsoft's DLL as on ours, but for the three points below.

## What stays different

- **`_Mbrtowc` over a UTF-8 character split between two calls.** Microsoft's
  returns -2 with a clear state, then -1. Ours keeps the state and completes the
  character, as D796 decided. Microsoft's goes through our `kernel32` there, so
  this waits for a Windows run (`mbr.*` lines).
- **The classic locale's facets.** Microsoft's holds none until `use_facet` asks;
  ours holds three from the start. A program sees it only by reading the
  `_Locimp`'s vector. `msvcp140_abi` no longer assumes it, and a copy made by
  `_New_Locimp` may hold more facets than its source.
- **`rethrow_exception` in `future`'s way** (`_Rethrow_future_exception`): Microsoft's
  drops its reference while the exception unwinds, ours before it raises. The
  count differs only if the thread ends without unwinding, as the test's does.
