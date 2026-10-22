# Decision log

Newest last. Each entry: what was decided, why, and what it rules out.
`docs/plan.md` is the plan; this file records why it says what it says.

## D1. Direction (from plan rev. 1)

- An in-process gateway behind a trait comes first; the split into a separate process comes later.
- NT is the boundary: guest DLLs talk to the broker only through NT calls.
- Our own PE DLLs, built from Rust and loaded by our loader.
- No Wine compatibility and no Wine code or DLLs. Wine is a test oracle only.
- W^X: no mapping is writable and executable at once.

## D2. Host platform (rev. 2)

Linux x86-64, kernel 5.11 or newer: `openat2`, `MAP_FIXED_NOREPLACE` and Syscall User Dispatch are all required. Yama `ptrace_scope` must be 0 or 1 for the split gateway.

## D3. What crosses the gateway (rev. 2)

Only a fixed-size `#[repr(C)] RawCall { nr, argc, args: [u64; 16] }` crosses. Decoding into `NtRequest` (the copy-in) happens on the broker side. Rust enum layout isn't stable across compilations, and decoding must happen on the trusted side.

## D4. Local vs Broker calls (rev. 2)

Address-space operations, image mapping, loader work, thread mechanics and thread parking run in the guest process (`Class::Local`). Everything touching resources outside the guest address space goes to the broker (`Class::Broker`). The class is part of the syscall table in `nt-types`.

## D5. Gate ABI (rev. 2)

The gate entry is `extern "win64"` and switches to a per-thread host stack (256 KiB). Host Rust code never runs on the guest stack. Panics are caught at the gate and terminate the guest with `STATUS_INTERNAL_ERROR`.

## D6. Concurrency (rev. 2)

Calls are synchronous per guest thread. Phase 1 runs the broker code on the calling thread. Phase 2 has one broker worker per guest thread, each with its own ring slot.

## D7. Guest memory access (rev. 2, refined in rev. 3)

Rev. 2 decided that the one production `GuestMemory` uses `process_vm_readv`/`process_vm_writev`, so faults become errors instead of host crashes.

Rev. 3: the syscalls are declared directly against glibc in `sys::process_vm` instead of going through `nix` or `rustix`. This keeps the host dependency set to `goblin` and keeps all `unsafe` in our own audited crate.

## D8. Milestone order (rev. 2)

The functional process split moves to M5, right after kernel32. Hardening is M9. SEH (M7) comes before the CRT (M8). Scope is console programs only: no GUI, no installers, no child processes, no RWX.

## D9. Emulated version (rev. 2)

The emulated Windows version is 10.0.19045 (Windows 10 22H2). It is used in the PEB, `RtlGetVersion`, the oracle and the syscall reference.

## D10. API coverage against the full known surface (rev. 3)

**Decision.** Track every known API, not only the ones programs happen to hit:

- `api/reference/` holds generated lists of every x86-64 export mingw-w64 knows (1,169 DLLs, 98,883 exports) and every NT syscall name (j00ru's tables).
- `api/scope.txt` assigns tiers and target milestones.
- Status is derived from our `exports.def` files and `api/status.txt`.
- `cargo xtask api-status --check` runs in CI from M0.

**Why.** "Implemented percentage of all exports" is meaningless on its own, but "every known function has an owner milestone or an explicit `later`/`wontfix`" is a checkable property. The corpus report (`--corpus`) keeps priorities driven by real programs.

**Sources chosen.** mingw-w64's import library definitions are public domain, available offline, and cover the DLLs programs actually link against. j00ru's syscall tables give per-build presence, and we keep only names and flags. Wine's `.spec` files and Wine's completion percentages were rejected under D1. Wine's percentages also count stubs as done.

**Data format.** Plain line-based text files instead of TOML, so xtask needs no `serde`/`toml` dependencies and diffs stay one line per fact.

## D11. Mem intrinsics and runtime symbols in `global_asm!` (rev. 3)

The plan said compiler_builtins' `mem` feature would supply `memcpy` and friends. On stable Rust that isn't possible without `-Zbuild-std`: the sysroot for `x86_64-pc-windows-gnu` is built without it and expects msvcrt.dll to provide them, which would give ntdll an import.

rustc also exports every `#[no_mangle]` item of every crate in a cdylib, so Rust definitions would appear in every DLL's export table.

**Decision.** `guest-common/src/intrinsics.rs` defines these symbols in `global_asm!`, with SEH unwind directives where a frame exists:

- `DllMainCRTStartup`;
- `memcpy`, `memmove`, `memset`, `memcmp`, `bcmp`, `strlen`;
- `rust_eh_personality` and `_Unwind_Resume` (both trap).

They were verified by assembling for the Windows target and behaviour-testing natively.

## D12. Forwarders via `.drectve` (rev. 3)

Rust can't express PE forwarders, and lld does not accept a second `.def` next to the one rustc passes.

**Decision.** `guest-build` turns `Name = dll.Func` lines of `exports.def` into `.drectve` `-export:Name=dll.Func` directives. Each DLL includes them with `global_asm!`. Verified with lld 18: the result is a real forwarder entry, and the DLL has no imports.

## D13. `NtGateway::call` returns `Completion` (rev. 3)

The guest runtime owns the threads, so it has to carry out a process exit. The gateway therefore reports `Completion::ExitProcess(code)` explicitly instead of encoding it in a status value.

## D14. Guest `unsafe` confinement, made checkable (rev. 3)

`#[unsafe(no_mangle)]` on exports is required by edition 2024 and is allowed anywhere. Unsafe blocks, unsafe fns and extern blocks are allowed only in `ptr.rs` and `imports.rs` of each DLL, plus `rt.rs` and `intrinsics.rs` of guest-common.

`ptr` functions are safe-signature wrappers with a documented guest-pointer contract: a bad pointer faults in the guest, as it would on Windows. They are outside the TCB.

## D15. Toolchain pins (rev. 3)

- Rust 1.97.0 (`rust-toolchain.toml`).
- llvm-mingw 20261006 (CI). It provides `x86_64-w64-mingw32-clang`, lld and `x86_64-w64-mingw32-dlltool`. lld is required: D12 relies on lld's handling of `.drectve` forwarders.
- Guest DLL preferred bases are listed in `docs/abi.md`.
