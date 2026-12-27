# D166. The glslang run's MSVC DLL chain (M8b Task 13)

- **Status:** active
- **Recorded:** 2026-11-03
- **Milestone:** M8b
- **Amended by:** D906, D1462
- **Superseded by:** —

Recorded on 2026-11-03. **Approved by the user on 2026-11-03: option A**
(the decision at the end).

**Inventory.** These are the static imports of `glslang.exe` 16.6.0 (SHA-256
`9643709c…`; MSVC 19.44.35228, link 14.44, from its Rich header). The
evidence is `target/m8b/task13/inventory-20261103-192859/`. The exe has no
delay imports. Its only module lookup is `GetModuleHandleW`, which the MSVC
startup code uses to read its own headers. It imports neither
`GetProcAddress` nor `LoadLibrary*`, so the exe looks up no runtime name
dynamically. The DLLs below must not do so either.
- **vcruntime140.dll, 14 names.**
  - Built in Task 12: `memcmp`, `memcpy`, `memmove`, `memset` and
    `__C_specific_handler`.
  - Missing: `_CxxThrowException`, `__current_exception`,
    `__current_exception_context`, `__std_terminate`, `_purecall`,
    `__std_exception_copy`, `__std_exception_destroy`, `strchr`, `strstr`.
- **vcruntime140_1.dll, 1 name:** `__CxxFrameHandler4`. Microsoft's DLL
  exports three. The other two, `__NLG_Dispatch2` and `__NLG_Return2`, are
  debugger notification hooks. The names were read from the export table of
  Python's bundled copy, 14.51.36247; that DLL is inspected, not used.
- **msvcp140.dll, 96 names**, listed in `docs/abi.md`.
  - 90 functions: the `basic_streambuf`, `basic_ios`, `basic_ostream`,
    `basic_istream` and `basic_iostream` members, `ios_base`, `locale`,
    `codecvt<char, char, _Mbstatet>`, `_Lockit`, `_Fiopen`, the `_X*`
    throwers, `_Throw_Cpp_error`, `_Syserror_map`, `_Winerror_map`,
    `_Thrd_join`, `_Thrd_id`, `_Mtx_lock`, `_Mtx_unlock` and
    `_Cnd_do_broadcast_at_thread_exit`.
  - 6 data objects: `std::cout`, `std::cerr`, `std::cin`,
    `codecvt<char, char, _Mbstatet>::id`, `locale::id::_Id_cnt` and
    `std::_Raise_handler`.
- **UCRT and kernel32.** These names are not in our DLLs today:
  `GetLocaleInfoEx`, `_beginthreadex`, `fgetpos`, `fsetpos`,
  `__stdio_common_vsprintf_s`, `_get_stream_buffer_pointers`, `_callnewh`,
  `_itoa_s` and `___lc_codepage_func`. Some others are `partial`. They stay
  in the D104 to D106 ledger (Task 19) and are not part of this decision.
- **No other DLL.** Today the run fails at load with `msvcp140.dll` not
  found during the M8b corpus work (D211).

**Ownership, imports, exports and bases** (all built in Task 14):
- **vcruntime140.dll** (`guest-dlls/vcruntime140`, `0x3FF8_0400_0000`,
  unchanged). It gains its imports from ntdll (raising, unwinding, FLS,
  heap) and ucrtbase (`terminate`, `malloc` and `free`), as D103 allows. Its
  exports grow by D165's throw, FH3 and state functions:
  - `_CxxThrowException`, `__CxxFrameHandler3` (hexyl, b3sum, bat),
    `__current_exception`, `__current_exception_context`, `__std_terminate`,
    `_purecall`, `__std_exception_copy` and `__std_exception_destroy`;
  - `strchr = ucrtbase.strchr` and `strstr = ucrtbase.strstr`, export
    forwarders to the tested ucrtbase functions, in D164's form. On Windows
    vcruntime140 has its own copies, so `GetProcAddress` sees ucrtbase's.

  `_purecall` ends the process as Learn's `_purecall` describes. The exact
  exit status is open until Windows is observed.
- **vcruntime140_1.dll** (new crate `guest-dlls/vcruntime140_1`, preferred
  base **`0x3FF8_0600_0000`**). It imports ntdll, and vcruntime140's public
  exports only: `__current_exception`, `__current_exception_context`,
  `__std_terminate` and the mem functions. It exports exactly
  `__CxxFrameHandler4`. The NLG hooks are absent: no program imports them.
- **msvcp140.dll** (new crate `guest-dlls/msvcp140`, preferred base
  **`0x3FF8_0700_0000`**). It imports ntdll, ucrtbase and vcruntime140. Its
  C++ exceptions go through vcruntime140's `_CxxThrowException`, with
  ThrowInfo tables written in `global_asm!` (`.rva`), so glslang catches
  them across the DLL boundary. Its FILE objects are ucrtbase's:
  `_Fiopen`'s result is used by the `basic_filebuf` code inlined in glslang,
  which calls ucrtbase's `fread`, `fwrite`, `fsetpos` and `fclose` on it.
  It exports exactly the 96 names. A name the approved run does not reach
  is still exported and either works or fails visibly, never silently.
- **The shared engine.** Decoding, matching and adjustment are pure logic in
  `crates/crt` (D103), compiled into both vcruntime DLLs. No private export
  joins them.
- **Search order and shipping** (D103, D164). The three DLLs follow the
  normal search order, so Python's app-local Microsoft `vcruntime140*.dll`
  still win for Python. Nothing borrows Python's DLLs for another program.
  Like vcruntime140, the new DLLs reach a program only through `--system32`
  until Task 14's app-local check allows installing them into a prefix.
  None is a known DLL.

**msvcp140's ABI.** glslang inlines most of the C++ library: `basic_filebuf`,
`basic_ofstream`, strings and containers. The inlined code reads and writes
the objects msvcp140 creates and exports:
- the `ios_base` and `basic_ios` members;
- the stream buffer pointers;
- `locale::_Locimp` and its facets' reference counts;
- the `locale::id` values;
- the virtual function tables of `basic_streambuf` and of the streams, with
  `basic_ios` as a virtual base.

So msvcp140 must reproduce the object layouts of Microsoft's STL exactly, at
the msvcp140 ABI, which has been stable since Visual Studio 2015. Behaviour
follows the C++ standard ([iostreams], [locales], [thread]) plus the
Microsoft-specific helpers named above. The STL's public headers describe
those layouts: Microsoft's STL is the source of msvcp140, published as
`microsoft/STL` under Apache-2.0 WITH LLVM-exception. They are not on this
host. Using them as layout documentation copies no code (D103 holds: Rust, no
C). minwine does not infer the layouts from glslang's machine code.

**Scope disposition (options as put to the user):**
- **A. Keep corpus-glslang in M8b.** Approve the STL headers as the ABI
  reference, and fetching them at a pinned commit. Task 14 then implements
  vcruntime140_1 and the 96 msvcp140 names. This is Task 14's largest item:
  streams, locale, `filebuf` I/O through ucrtbase and the thread helpers.
- **B. Move corpus-glslang to later scope.** It keeps failing honestly with
  `msvcp140.dll` not found. Task 14 implements vcruntime140's C++ support
  (FH3, needed by hexyl, b3sum and bat) and builds neither msvcp140 nor, as
  long as no other program imports `__CxxFrameHandler4`, vcruntime140_1.
- **Rejected.** Loading Microsoft's msvcp140.dll or vcruntime140_1.dll for
  glslang, from Python's bundle or a redistributable. The task forbids it,
  and the run would then test Microsoft's runtime, not minwine's. A stub
  msvcp140 of fail-closed thunks is rejected too: a missing DLL is not an
  unused function.

**The user's decision (2026-11-03): option A.**
- corpus-glslang stays in M8b, and Task 14 builds all of vcruntime140_1.dll
  and msvcp140.dll as specified above.
- Microsoft's public STL headers are approved as a **layout reference
  only**. No code is copied: msvcp140 stays Rust (D103), and nothing from
  the repository enters the runtime, the tests or the build.
- **The pinned reference** is `microsoft/STL` at commit
  `e1ed302683e5e822f663fbb0f44cee7e9ddc6af0` ("Various cleanups (#6503)",
  committed 2026-10-29), the head of `main` on 2026-11-03.
  - It was resolved read-only, with `git ls-remote` and the GitHub API. Its
    licence file is `LICENSE.txt` (blob `487531ff77d343cd8a1cb64719c94dcc0ef8cbfb`,
    SHA-256 of the text `1fc6b6db121d4555d8f661937d7f6013693cd8fd67495d5e5d98c1d18fb83eda`).
    It begins "The Microsoft C++ Standard Library is under the Apache License
    v2.0 with LLVM Exception". `NOTICE.txt` sits next to it (blob
    `8c846a8667ad3519390b2f7331b416695ae24610`).
  - The headers the layouts come from are in `stl/inc`, all present at that
    commit: `xiosbase`, `ios`, `streambuf`, `istream`, `ostream`,
    `__msvc_ostream.hpp`, `fstream`, `xlocale`, `xlocinfo`, `xthreads.h`,
    `xcall_once.h` and `yvals.h`.
- **Not fetched yet.** Task 14 fetches the pinned commit into a scratch
  directory outside the repository and records the SHA-256 of each header it
  reads. Every layout it takes from them is cited by header and commit in
  `docs/abi.md` (as a field table, not as code).
- **The ABI caveat.** The pinned STL is newer than the toolset glslang was
  built with (MSVC 19.44.35228). msvcp140's exported ABI is meant to be
  unchanged across those versions. Where a header shows a layout under an
  ABI-break or version macro, Task 14 takes the msvcp140 (`_MSVC_STL_VERSION`
  143, non-ABI-break) form. A layout that cannot be settled that way is
  checked against glslang's own use and recorded.
