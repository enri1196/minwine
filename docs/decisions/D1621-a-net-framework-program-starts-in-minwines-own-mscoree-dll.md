# D1621. A .NET Framework program starts in minwine's own mscoree.dll, which runs it in Wine Mono

- **Status:** active
- **Recorded:** 2026-12-29
- **Milestone:** M11
- **Amended by:** D1626, D1634
- **Superseded by:** —

**Decision.** The loader knows a managed image by its CLR header and enters a
managed program at `mscoree.dll!_CorExeMain`, as Windows' loader does.
minwine's own `mscoree.dll`, in both widths, loads the `libmono-2.0` that ships
with minwine (D1620, D1622) and runs the program through Mono's documented
embedding API. The user asked for it on 2026-12-29 ("Write mscoree.dll first").
Wine's `mscoree` was not copied or translated, and Wine Mono is unmodified.

## The loader

- `crates/pe/src/managed.rs` reads the CLR header. A program runs in 64 bits
  when its image holds IL only and does not ask for 32 bits (`32BITREQUIRED`,
  `32BITPREFERRED`), else in the width of its file. An AnyCPU image is a PE32
  file for i386; a 64-bit process gets it as PE32+, which is what Microsoft's
  documentation of `_CorValidateImage` describes. The file is not changed.
- An image whose CLR header is older than 2.5 runs in 32 bits. **Inferred**.
- The entry point in the program's own file, a jump through its import of
  `mscoree.dll`, is not used, so an image without that import runs too.
- A program that is not managed loads neither `mscoree.dll` nor Mono unless it
  asks for them.

## mscoree.dll

- It exports three functions: `_CorExeMain`, `_CorDllMain` and
  `CorExitProcess`. Every other one is absent, so a lookup answers NULL and a
  static import has the thunk that names it in the log.
- The runtime is always Mono's v4.0.30319, for programs of the .NET Framework
  2.0 and 3.5 too. `<program>.exe.config` is the domain's configuration.
- An exception that nothing catches ends the process with `0xE0434352`, the
  code Windows gives it.
- Without `C:\Windows\mono` the program ends with `0x80131700`
  (`CLR_E_SHIM_RUNTIMELOAD`) and a line in the log.

## Managed DLLs with native code

A C++/CLI ("mixed mode") DLL is loaded as any DLL. Its v-table slots
(ECMA-335 II.25.3.3) are filled with small stubs that ask Mono for the managed
method at the first call: at that moment nobody holds the loader's lock, which
the start of a runtime inside `DllMain` would need. A program that names such an
assembly gets the loaded module, through Mono's preload hook.

Two limits: a managed `DllMain` is not run (`mscoree-managed-dllmain` in the
log), and an assembly with native code that is opened by `Assembly.LoadFrom` or
`LoadFile` does not go through the hook. The 64-bit stub has a unit test only: no
64-bit DLL of this kind was at hand.

## Tests in C#

`cargo xtask guest-progs` builds `tests/guest-progs/*.cs` with the `mcs.exe` of
the pinned Wine Mono, under minwine itself, so no other compiler is needed and
the build tests the runtime. Without a staged Mono these programs are left out
with a line; one asked for by name is an error. The cases are `oracle = no`: they
check documented rules themselves (D49).

## Not part of this

The rest of mscoree's flat functions, the hosting interfaces
(`CLRCreateInstance`, `CorBindToRuntimeEx`), COM objects written in .NET, and the
`NDP` registry keys by which a setup program sees which .NET is installed.
