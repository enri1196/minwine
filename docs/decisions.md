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

## D16. Empty `libgcc` archives for the guest link (M0)

rustc's `x86_64-pc-windows-gnu` target always passes `-lgcc_eh -lgcc` to the linker, even with `-nostdlib`. llvm-mingw has no libgcc (it uses compiler-rt and libunwind), so with the pinned toolchain the guest DLLs failed to link with "unable to find library -lgcc_eh". The scaffold had never linked for real, and CI would have hit the same error.

**Decision.** `guest-build` writes empty `libgcc.a` and `libgcc_eh.a` archives into each DLL's `OUT_DIR`, which is already on the link search path. They satisfy the flags and provide nothing, so a real dependency on libgcc still fails as an undefined symbol at link time. The DLLs need none: compiler_builtins covers the compiler helpers, and `intrinsics.rs` covers the rest (D11).

**Rejected.** Switching to the `x86_64-pc-windows-gnullvm` target. It is meant for llvm-mingw, but it would change the target in `rust-toolchain.toml`, xtask, CI and plan §3, and it is a separate decision. Revisit it if the stubs ever get in the way.

## D17. Wine oracle pinned to 11.20, Vulkan drivers off (M0)

The plan asked for a pinned Wine version, but nothing enforced one. `cargo xtask oracle` now refuses to record unless `wine --version` prints `wine-11.20` (`oracle::WINE_VERSION`; the Arch package `wine 11.20-1.1` at `/usr/bin/wine`). Wine's `win10` setting reports 10.0.19045 in this version (D9; checked with `cmd /c ver`). Changing the pin means re-recording every case under `tests/conformance/`.

The oracle also sets `VK_LOADER_DRIVERS_DISABLE=*`. Wine's display side probes Vulkan even with no display, and on the recording machine Mesa wrote `WARNING: radv is not a conformant Vulkan implementation` into the program's stderr. That line depends on the host GPU and must not end up in golden files.

## D18. `api/apiset.txt` is a real 10.0.19045 schema dump (M0, for M1)

**Source.** `apisetschema.dll` 10.0.19041.2788, from Windows 10 22H2 KB5025297 (19045.2913), sha256 `714abf6f…b21b576`. It was downloaded from the Microsoft symbol server (key `71AFFC1B20000`), and the hash was checked against Winbindex's index. Newer 22H2 builds are listed by Winbindex but are not on the symbol server. Only contract and host DLL names are committed; the binary is not. No Wine data is involved (D1). Provenance and regeneration steps are in `api/reference/SOURCES.md`.

**Format.** `cargo xtask api-ref import-apiset <dll>` parses the schema (version 6) and writes one line per contract: `<contract> <host|-> [importer=host ...]`. That is 891 contracts: 113 with no host, and 6 importer exceptions such as `kernel32.dll=kernelbase.dll`. The file is now generated. The hand-written globs are gone because a glob such as `api-ms-win-core-file-l1-2-*` can match an unrelated contract that happens to share the prefix.

**Lookup rule.** As in Windows: drop `.dll` and the last `-N` component of the requested name, then compare the rest case-insensitively (`coverage::apiset_key`). The importer checks that every schema entry's hashed length matches this rule. The M1 loader implements the same rule, plus the importer exceptions. The `--check` rule "apiset pattern matches no contract" is replaced by "no duplicate contract": a full dump contains many contracts that mingw's reference doesn't know.

All 211 core-tier contract DLLs in the reference resolve to a host. Coverage changed a little: 30 functions moved to `later`, because their real hosts aren't core-tier.

## D19. Initial corpus (M0)

There are ten programs, chosen by the user and listed in `tests/corpus/manifest.txt`. Between them they cover every CRT flavor:

| flavor | programs |
|---|---|
| dynamic UCRT | hexyl, jq 1.7.1, xz |
| `msvcrt.dll` | zstd, 7za, Lua 5.4.8 (with its own `lua54.dll`) |
| static CRT | ripgrep, fd, sqlite3 |
| no CRT | gojq (Go) |

All are x64 console images with no delay imports. The manifest gains a `static` flavor and a `member` column (the path inside the downloaded archive), so every file can be re-fetched and checked with `sha256sum -c`.

rg, fd and sqlite3 statically import `CreateProcessW`, which only opt-in features reach. Corpus runs must not use those features (plan §1: no child processes). 7za imports user32 and oleaut32.
