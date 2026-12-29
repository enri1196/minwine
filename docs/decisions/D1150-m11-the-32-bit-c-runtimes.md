# D1150. M11 the 32-bit C runtimes: ucrtbase, vcruntime140 and msvcrt for i686, x86 exception handling and x87 arithmetic (amends D1129, D1131)

- **Status:** active
- **Recorded:** 2026-12-24
- **Milestone:** M11
- **Amended by:** D1175, D1329, D1431
- **Superseded by:** —

The 32-bit set gets `msvcrt.dll`, `ucrtbase.dll` and `vcruntime140.dll` from
the same sources as the 64-bit ones. So a 32-bit program that links the C
runtime needs no DLL of its own, an old one built with Visual C++ 6 or mingw
included. `vcruntime140_1.dll` exists only for x64. `msvcp140.dll` stays
64-bit only.

## Calling conventions and layouts

- A CRT function is `__cdecl`, as are the callbacks it takes (`qsort`,
  `atexit`, `signal`, the invalid parameter handler). `guest_common`'s
  `ptr::cdecl::callN` calls those; `ptr::callN` stays `__stdcall`, which
  Win32's callbacks are. `imports! { cdecl "lib", raw; … }` imports C functions.
- `crt::printf` and `crt::scanf` know the width of a program's pointers and of
  its `va_list` slots (`Env::X86`, `Scan::X86`): 4-byte slots, two for a
  `double` or a 64-bit integer, 4 bytes for `%p`, `%zd` and `%Id`.
- Structures are dual (`abi_struct!`, D1126): `FILE`, `lconv`, the locale
  objects, the onexit table, the per-thread data.
- A `double` comes back in ST0. An x87 register quiets a signalling NaN on its
  way through, as it does on Windows. So `_chgsign` of one returns it quiet,
  the only difference `math_aux` finds between the two widths.
- `STARTUPINFO.lpReserved2`'s descriptor table has handles of the parent's
  width. The child reads a table of exactly the other width's length as that.
  That Windows' own UCRT accepts the other width is not known.

## Exceptions

- `_except_handler3`, `_except_handler4_common`, `_local_unwind2`, `_setjmp3`
  and `longjmp` are in the 32-bit ntdll (`seh32.rs`), over the frames its
  `RtlUnwind` walks (D1131). The CRT DLLs forward to them.
- C++ exceptions: `crt::cxxeh::x86` decides, `vcruntime-eh`'s `eh32` runs it.
  The x86 tables have the shape of x64's FH3 with addresses in place of RVAs.
  The state is in the frame. Catch blocks and unwind actions are funclets on
  the function's own EBP. A running catch block has a registration of the DLL's
  on the chain, so an exception out of it reaches the try blocks written inside
  the catch block first, then those around it.
- RTTI (`__RTDynamicCast`, `__RTtypeid`) takes its architecture as a parameter
  (`rtti::Arch`): x86 locators hold addresses too.

## Floating point

- A 32-bit thread starts with the x87 control word 0x27F, 53-bit precision.
  The host's is 0x37F. The 32-bit entry sets it and restores the host's on
  return. A 64-bit thread still starts with the host's; no x64 code that uses
  the x87 unit was found to need the other.
- `_controlfp`, `_control87` and `_controlfp_s` set both units; `_PC_*`
  exists for x87 only. When the two differ the result has `_EM_AMBIGUOUS`.
  `__control87_2` and `_statusfp2` address one unit each. The rules are
  Microsoft Learn's; the values were not compared with a native run.
- The compiler's own entries (`_CI*`, `_libm_sse2_*_precise`,
  `__libm_sse2_*`, `_ftol`) are over the same mathematics as `sin` and the
  rest (`ucrtbase`'s `ci32.rs`).

## Exports

- `exports32.def` may hold forwarders and aliases of a function of the DLL, for
  the names only x86 has.
- msvcrt's 32-bit build adds what Visual C++ 6's startup code and compiler
  import: `_EH_prolog`, `_adjust_fdiv`, `__p__fmode`, `__p__commode`,
  `_XcptFilter`, `_controlfp`, the C++ names of `new`, `delete`, `terminate`
  and `type_info`. What has no state is forwarded to ucrtbase. The frame
  functions share vcruntime140's code. The list is of names known from such
  programs, not Windows' whole export table.

## Tests

- `// arch: x86` with `// abi: msvc` builds a program with clang for
  `i686-pc-windows-msvc`. Only that target compiles `__try` for x86.
- A case may use another case's golden: `golden-of = <case>`, with
  `golden-line = <old> => <new>` for a line whose text has a width in it. A
  line that does not occur in that golden is an error. The golden is still the
  oracle's, recorded for the 64-bit program, and stays the only copy.
  `oracle` records nothing for such a case.

## Ruled out

- A second msvcrt with ucrtbase's state behind it. The two have separate
  descriptors, streams and heaps on Windows (D107).
- `_except_handler4_common` in each CRT DLL. One copy in ntdll sits beside the
  chain walk it must agree with.
- `msvcp140.dll` in this slice. Each member function becomes `__thiscall` under
  another decorated name, and each class has another layout.

Cases: the `m11_wow64_crt_*`, `m11_wow64_msvcrt_*` and `m11_wow64_cxxeh*`
twins, `m11_wow64_ucrt_cxx_gaps`, `m11_wow64_math_smoke`,
`m11_wow64_crtshell`, `m11_wow64_task21_native_windows`, `m11_wow64_seh`,
`m11_wow64_seh4`, `m11_wow64_crt_fp` and `m11_wow64_crt_args`.
