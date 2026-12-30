# D1637. M11: a Visual C++ 2005 runtime of our own, built in as Microsoft.VC80.CRT (amends D1195)

- **Status:** active
- **Recorded:** 2026-12-30
- **Milestone:** M11
- **Amended by:** —
- **Superseded by:** —

**Decision.** minwine has a small 32-bit `msvcr80.dll` and `msvcp80.dll`, and every
prefix has the shared side-by-side assembly `Microsoft.VC80.CRT` (x86, token
`1fc8b3b9a1e18e3b`) that holds them, with its publisher policy built in. It is the last
place an activation context looks: Microsoft's own, in WinSxS or beside the program,
always wins. The user asked for a runtime that forwards to the ones there are
(2026-12-30).

**Why.** `BatmanAC.exe` (Batman: Arkham City) names that assembly, five of its DLLs import
it, and neither the game nor its Steam install script installs it. minwine refused to
start it with "side-by-side configuration is incorrect". That Windows 10 and 11 have the
assembly by themselves is inferred from the game working there without it; no native run
has shown it.

**What the DLLs have.**
- `msvcr80.dll` forwards the names that Microsoft's 8.0.50727.3053 and minwine's
  `msvcrt.dll` both export. Files, the heap, `errno`, `_onexit` and locks are all
  `msvcrt`'s, so what one function makes another understands. `_initterm_e` is
  `ucrtbase`'s.
- Its own are `std::exception` (12 bytes, with a vftable and run-time type of its
  own), the pointer encoding, `_crt_debugger_hook` and the clean-up of `type_info` names.
- `msvcp80.dll` has `std::string`'s constructors from a text and from another string, its
  default one and its destructor. The string has 28 bytes on x86: the allocator, 16
  characters or a pointer, the size, the capacity. Observed: the code that Visual C++ 2005
  inlined in the game's `nvtt.dll` compares the word at 24 with 16 and takes the text
  at 4. Inferred: the size is the word between.

**What it rules out.** A name whose form in Visual C++ 2005 differs, or is not known to be
the same, is left out, and a program that imports it fails visibly: `__pioinfo`,
`__badioinfo`, `_create_locale`, `_get_current_locale`, `_free_locale`, `operator new`,
`swprintf`, `vswprintf`, and the rest of the C++ library. There is no 64-bit build and no
`Microsoft.VC80.MFC` or `ATL`.

**The assembly.** Versions 8.0.41204.256 to 8.0.50608.0 and 8.0.50727.42 upwards resolve
to it, the ranges of the policy that comes with Microsoft's 8.0.50727.762. Its files are
those of the DLL set (`SysWOW64`), as the built-in Common-Controls' are (D316).

**Limits.**
- `LoadLibrary("msvcr80.dll")` works without the manifest; Windows' fails.
- When there is no memory, `std::string` ends the process; Visual C++ 2005's throws
  `std::bad_alloc`.
- A forwarded function checks its arguments as `msvcrt.dll` does, which is not always as
  Visual C++ 2005 does.

**In the tools.** `guest-build` keeps an x86 forwarder to the C++ frame handlers that
`vcruntime_eh::assembly!` defines. `WOW64_ONLY` in `xtask` names the DLLs without a
64-bit build. `// rc:` works for `// abi: msvc` programs.

**Checked by** the case `m11_wow64_vc80_crt` and the unit test
`the_built_in_visual_cxx_2005_runtime_comes_last` (`crates/runtime`): an installed
8.0.50727.762 and a private one win over the built-in one.
