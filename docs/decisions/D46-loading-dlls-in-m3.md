# D46. Loading DLLs in M3

- **Status:** active
- **Recorded:** —
- **Milestone:** —
- **Amended by:** —
- **Superseded by:** —

**ntdll is always loaded**, first. Then the exe, whose static imports bind against DLLs loaded from `C:\Windows\System32` (`runtime::modules`, over `loader::ModuleTable`). This replaces D33's refusal of images with imports. DLLs next to the exe, `DllMain` and static TLS still wait for M4 (`check_image` refuses TLS). API set names map through the schema, and forwarders to a DLL that is not loaded load it. A load is all or nothing: a failure releases every image it mapped. At most 256 modules.

**Image bytes come from the broker.** The runtime reads the exe (`C:\app\<name>`) and every DLL with ordinary `NtOpenFile`/`NtReadFile` calls through the gateway, with arguments in a scratch region of guest memory (`runtime::client`). The runtime never opens a host file itself, as plan M5 requires, and policy applies.

**The `Ldr*` calls** are `Local` calls answered from the module table. `LdrLoadDll` accepts a bare name or a path in `C:\Windows\System32` and calls no `DllMain` until M4, so it is `partial`. Our DLLs' entry points do nothing yet apart from ntdll's.

**ntdll's process initialization.** Before the exe's entry point, the runtime calls ntdll's entry point with `DLL_PROCESS_ATTACH` (`DllMain(base, 1, peb)`). It creates the process heap and stores it in `PEB.ProcessHeap`; FALSE stops the start. To give ntdll its own entry point, `DllMainCRTStartup` moved from `guest-common`'s intrinsics into a `dll_entry!` macro that each DLL invokes. It is still `global_asm!`, so not exported (D11), and with an argument it jumps to a Rust function.

**M4** completes the loader (D55): DLLs next to the exe, `DllMain`, static TLS and `LdrLoadDll` without the M3 limits.

**Where System32 is.** The CLI's `--system32 DIR` defaults to `../guest/system32` next to the binary, the output of `cargo xtask guest-dlls`. Host CI has no llvm-mingw, so the CLI tests run against `tests/fixtures/ntdll_min.dll`, an ntdll whose entry returns TRUE, plus a hand-assembled guest that calls the broker through the gate.
