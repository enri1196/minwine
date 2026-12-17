# D952. kernel32 loads at process start, after ntdll

- **Status:** active
- **Recorded:** 2026-12-17
- **Milestone:** M11
- **Amended by:** —
- **Superseded by:** —

Every process loads `kernel32.dll`, and through its import `kernelbase.dll`, right after `ntdll.dll` and before the exe's own imports (`Runtime::load_process_modules`). The loader lists then begin with the exe, ntdll, kernel32 and kernelbase whatever the exe imports.

**Context.** The PlayStation PC SDK runtime installer (God of War Ragnarök, D800) runs the SDK's packed `runtime.dll`. Under minwine its third loader entry was the exe's first import (`winhttp.dll`), and kernel32 came seventh. Code that walks `PEB.Ldr` expecting kernel32 after ntdll, as packers and shellcode commonly do, finds the wrong module.

**Observed and inferred.** Observed under minwine (2026-12-17, gdb dump of `PEB.Ldr` in `target/gowr-work/runs/rt3`): the order before this change. Inferred, not from a native run: that Windows' process initialization loads kernel32 for every Win32 process before the exe's imports, which is how the loader lists of Windows processes are commonly described. A native-subsystem exe, which Windows would not give kernel32, is out of minwine's scope.

**Consequences.** Every process maps kernel32 and kernelbase even when it imports neither. The names keep minwine's lowercase spelling. Whether Windows shows `KERNEL32.DLL` in upper case is not observed and is left alone.

**Also found, not changed here.** In the debug guest DLL set, kernelbase's image (0x109F000 bytes) runs past kernel32's preferred base `0x3FF8_0200_0000`, so one of the two is relocated. Release sets, which packages and Steam use, fit (kernelbase 0x298000).
