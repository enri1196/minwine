# A Fast Windows Runtime in Rust: Project Plan (rev. 6)

Working name: `minwine` (rename freely).

**Changes in rev. 6 (D587):** the emulated Windows version moves from Windows 10 22H2 (19045) to Windows 11 24H2 (26100), observable on GitHub's `windows-2025` runner. bcrypt re-bases at once; the rest of what encodes 19045 (version reporting, the API set schema, the syscall reference, the oracle) is re-baselined by M9 Task 51 and keeps reporting 19045 until then.

**Changes in rev. 5 (D444):** minwine does not try to implement every DLL a program needs. It aims for a stable, faithful core that can load anything, and implements outside that core only what foreign code cannot provide (three tiers: the core is ours; foreign PE code is loaded faithfully, including program-shipped DLLs, pinned open-source PE projects and the Microsoft redistributables Steam downloads for the user; anything else is ours only when needed). The end goal includes a minwine-based Steam compatibility tool with its own Steam client bridge (M11). The display stays Wayland-only on whatever compositor Steam runs under (the distribution's, or gamescope with its Wayland client support), degrading visibly where an optional protocol is missing. 32-bit guests (WoW64) move from the non-goals to "Later".

**Changes in rev. 4 (D89):** minwine is no longer a sandbox. The goal is a fast, modern 64-bit Windows runtime for real programs and games, and compatibility, performance and breadth come first. Programs run with the user's privileges, as under Wine. The broker process, the ring gateway, the runtime child-process split and the security-boundary machinery go; the default and only path is a single process with in-process NT dispatch and direct guest memory. M9 (sandbox hardening) and the escape suite are dropped. W^X, GPU and device access, child processes, overlapped I/O and APCs are no longer non-goals, and "fail closed" gives way to "fail visibly". The milestone ladder after M7 is now M8 CRT and the pivot, M9 windowing, input and audio, M10 graphics, M11 game compatibility. Wine/Proton benchmarks start in M8, and "more complete" is measured against a target set (§5.2).

**Changes in rev. 3:** API coverage tracking against the full known API surface (§5.1, M0). Own `global_asm!` mem intrinsics instead of compiler_builtins' `mem` feature. Forwarders via `.drectve` directives. `NtGateway::call` returns a `Completion`. `ProcessVmMemory` goes through `sys`, not rustix. The guest `unsafe` rule now names the allowed files. See `docs/decisions/README.md`.

**Changes from rev. 1:** a raw, fixed-size call record crosses the gateway, and decoding happens in the broker. Address-space and thread operations are "local" calls that run in the guest process. The loader runs in the guest process. SEH moves before the CRT. The guest DLL and test-program build contracts, the virtual FS and process environment, and the Win64 gate ABI are specified. (The process split and hardening that rev. 2 scheduled are withdrawn by rev. 4.)

## 1. Goal and non-goals

**Goal.** Run real 64-bit Windows programs and games on Linux x86-64, faster than Wine/Proton on the same machine and correctly on a declared target set (§5.2), with the Windows API layer written in Rust. minwine is a runtime, not a sandbox: a guest program runs with the privileges of the user who started it and can do whatever that user can do, as under Wine. Isolation, if someone wants it, comes from outside (a container, a separate user, Flatpak); minwine neither provides nor promises it.

**Priorities, in order.**
1. **Compatibility.** Behave like Windows 11 24H2 (26100; Windows 10 19045 until rev. 6, D587) where programs can tell. When Wine and Windows disagree, follow Windows.
2. **Performance.** Every claim of "faster" is a number from the benchmark suite (§6), measured against pinned Wine and Proton builds on the same host.
3. **Breadth.** Grow the API surface in the order the target set needs it, driven by the coverage data (§5.1).

**Kept from the earlier plan.** The loader and real PE DLLs (§2, §3.1), our own CRT (M8), SEH and C++ exceptions (M7), threads and the sync engine (M6), API accounting (§5.1), `unsafe` confined to named, documented places (§8), and the no-Wine-code rule.

**Three tiers (D444).** The core (ntdll, kernelbase/kernel32, the loader, memory, threads, files, registry, processes, exceptions, user32/gdi32/imm32 and their window, input and painting state, dwmapi, COM, the CRT, the platform forwarders) is ours. Foreign PE code is loaded faithfully, and loading it is core work: program-shipped DLLs, pinned open-source PE projects, and the Microsoft redistributables Steam downloads for the user (never shipped or downloaded by minwine). Anything else is implemented by minwine only when foreign code cannot serve and the target set needs it. Each DLL is placed in a tier before it is implemented.

**Reused, not reimplemented.** Graphics and audio translation layers come from permissively licensed projects, loaded as the PE DLLs they already are where possible: DXVK (D3D8/9/10/11 and DXGI over Vulkan, zlib), vkd3d-proton (D3D12 over Vulkan, LGPL-2.1, used unmodified as separate DLLs), Mesa's Zink (OpenGL over Vulkan, MIT, a pinned PE build, D546), FAudio (XAudio2, zlib; from M9 a native library behind an original XAudio2 PE facade, D221) and SDL3 (windows, input, audio, zlib). Each one is pinned and gets its own D entry when it is brought in. None of them is Wine code; anything that is (Wine DLLs, `winevulkan`, `.spec` files) stays excluded, but for the pinned Wine Mono (D1620).

**Host requirements.** Linux x86-64, kernel 7.3 or newer (D216; the 5.11 minimum of D2 is history). A Vulkan 1.3 driver from M10. No Yama `ptrace_scope` requirement: nothing uses `process_vm_*` any more.

**Non-goals (for now)**
- Reusing Wine code, DLLs or Wine-derived data. Wine is a test oracle and a benchmark baseline only.
- Non-x86 hosts, non-Linux hosts, emulation backends. (32-bit guests were moved to "Later", D444, and are scheduled in M11, D875.)
- .NET other than the .NET Framework. .NET Framework programs are in scope through the pinned Wine Mono, the one exception to the rule above, and minwine's own `mscoree.dll`, which is not written yet (D1620).
- Kernel-mode anti-cheat and drivers. Games that need them are out of the target set.
- Security isolation of any kind (D89). No feature is designed around a guest being hostile, and none is held back to keep a split possible.

**No longer non-goals (D89):** GUI programs, games, GPU and device access, writable-and-executable memory (JIT, packers), application child processes, overlapped I/O, completion ports and APCs, raw Windows `syscall` instructions (dispatched later through Syscall User Dispatch for compatibility, not refused). Each is scheduled in §5 or under "Later".

**Failure policy: fail visibly, not necessarily closed.** An unimplemented API still defaults to `STATUS_NOT_IMPLEMENTED`, a logging thunk or NULL from `GetProcAddress`. A stub that returns success is allowed when a target program needs it, but only as a recorded `stub` in `api/status.txt` with a reason, and it logs when hit with `MINWINE_LOG` enabled. Silent fake success stays forbidden.

## 2. Architecture

```
┌──────────────────────────────── one host process ──────────────────────────────────┐
│ guest exe + its DLLs (and reused PE DLLs: DXVK, vkd3d-proton, FAudio)              │
│  └─ our kernel32 / kernelbase / user32 / ucrtbase / vcruntime140 ...  (PE)         │
│       └─ our ntdll.dll (PE): syscall stubs build a RawCall, call through gate page  │
│            └─ runtime (ELF, Rust): gate trampoline, dispatcher, loader, VA manager, │
│               threads, signals → exceptions                                         │
│                 └─ NT layer (ex-broker): handles, objects, sync engine, files,      │
│                    namespace; called directly, reads guest memory directly          │
│                      └─ host services: files, SDL3 (windows/input), PipeWire, Vulkan│
└────────────────────────────────────────────────────────────────────────────────────┘
```

Principles

1. **One process, one address space.** The guest and the runtime share a process. NT calls are function calls on the calling thread, on its host gate stack. Guest memory is read and written directly, not copied through a syscall.
2. **The NT layer is a dispatch layer, not a boundary.** The former broker crate keeps its handle table, objects, sync engine and NT semantics because they are correct and tested; it is renamed as part of M8 and may be split or inlined where that is faster. The `Local`/`Broker` classification in `nt-types` stays only as an internal routing table and may disappear.
3. **Measure before optimizing, optimize what the target set hits.** Hot paths (waits, file I/O, heap, `QueryPerformanceCounter`, critical sections) may skip the generic `RawCall` decode once benchmarks show it matters (§4.1).
4. **Safe Rust where it costs nothing; confined `unsafe` where speed or the ABI needs it.** `unsafe` is allowed only in named modules (§8), each block with a `// SAFETY:` comment.
5. **Our DLLs are real PE files.** They are built as `x86_64-pc-windows-gnu` cdylibs in a separate cargo workspace (§3.1) and loaded by our loader. Module lookup, `GetProcAddress`, forwarders and the PEB module lists follow from the loader and aren't faked per function. Third-party PE DLLs (DXVK and the rest) load through the same loader.
6. **Host bridges are explicit.** Where a guest DLL must reach a host library (Vulkan, SDL3), it does so through a private NT-style call or a documented "unix call" table in the runtime, listed in `docs/abi.md`. Guest DLLs never `dlopen` anything themselves.

## 3. Workspace layout

```
minwine/
├─ Cargo.toml        host workspace; [workspace.lints.rust] unsafe_code = "forbid" (except §8 #3)
├─ xtask/            builds guest-dlls and guest test programs, runs the Wine oracle, CI checks,
│                    API coverage (api-status, api-ref)
├─ api/              reference/ (generated API universe), scope.txt, apiset.txt, status.txt, STATUS.md
├─ crates/
│  ├─ nt-types/      forbid(unsafe), no_std: NTSTATUS, syscall numbers + Local/Broker class,
│  │                 repr(C) structs (UNICODE_STRING, OBJECT_ATTRIBUTES, IO_STATUS_BLOCK, ...),
│  │                 RawCall. Shared with guest-dlls.
│  ├─ nt-abi/        forbid(unsafe): NtRequest/NtReply enums (host only),
│  │                 decode (RawCall + GuestMemory -> NtRequest), copy-out of NtReply
│  ├─ pe/            forbid(unsafe): parse, validate, layout, relocate, import patching on Vec<u8>
│  ├─ guest-mem/     GuestMemory trait, GuestPtr<T>, Vec mock; direct guest memory from M8a
│  │                 (ProcessVmMemory removed)
│  ├─ nt-layer/      forbid(unsafe): handle table, objects, sync engine, namespace, NT semantics
│  │                 (renamed from broker in the first M8a checkpoint, D90)
│  ├─ gateway/       forbid(unsafe): NtGateway trait, InProcessGateway; RingGateway removed in M8a
│  ├─ loader/        forbid(unsafe): module graph, API set resolution, PEB/TEB/LDR building,
│  │                 LoadLibrary logic, import thunks. Runs in the guest process.
│  ├─ registry/      forbid(unsafe): prefix registry storage: hive checkpoints, journal,
│  │                 cross-process commits, seeds (M9 Task 18, D304; docs/registry.md)
│  ├─ runtime/       forbid(unsafe): guest-process runtime: dispatcher, VA manager,
│  │                 thread bookkeeping. Uses sys for raw operations.
│  ├─ sys/           UNSAFE (audited): mmap/mprotect (MAP_FIXED_NOREPLACE), arch_prctl(GS),
│  │                 stacks, gate trampoline, jump to guest, signal handlers, fault-recovering copy, later SUD
│  └─ cli/           forbid(unsafe): `minwine run [--prefix DIR] app.exe`
├─ guest-dlls/       SEPARATE cargo workspace (target x86_64-pc-windows-gnu, no_std, panic=abort)
│  ├─ guest-build/   build.rs helper (host): forwarders, import libs, link flags
│  ├─ guest-common/  entry point, mem intrinsics (global_asm), panic handler, gate call, TEB access
│  ├─ ntdll/         stubs that build a RawCall and call the gate, Rtl* helpers, Ldr* (Local)
│  ├─ kernelbase/
│  ├─ kernel32/      forwarders to kernelbase (exports.def -> .drectve)
│  ├─ ucrtbase/      M8
│  ├─ vcruntime140/  M8
│  └─ user32/ ...    M9 onwards
├─ fuzz/             SEPARATE cargo workspace on a pinned nightly: cargo-fuzz targets (D23)
├─ tests/
│  ├─ guest-progs/   small test exes (C and Rust), built per section 3.2
│  ├─ conformance/   golden-output tests
│  ├─ corpus/        manifest of real console programs (from M0; name, source, hash, CRT flavor)
│  └─ targets/       target set manifest and scripted runs (§5.2, D99)
└─ docs/             abi.md (syscall numbers, DLL bases, API set table), decisions/,
                     targets.md (target-set results, from M11)
```

Rule: on the host side, only `sys` (and from M8a the direct guest-memory module, §8) may contain `unsafe`. The workspace lint enforces this at compile time. Those crates opt out explicitly, and a CI check fails if any other crate's `Cargo.toml` changes its lint level. `cargo-geiger` runs as an informational report only, because dependencies such as `goblin` contain `unsafe`.

### 3.1 Guest DLL build contract

- The DLLs live in a separate workspace because the target and panic profile differ from the host. `cargo xtask guest-dlls` builds them, and the outputs go to `target/guest/system32/`.
- Each DLL uses `#![no_std]`, `panic = "abort"`, the linker arg `-nostdlib`, and the entry point `DllMainCRTStartup`.
- `guest-common` provides `DllMainCRTStartup`, `memcpy`/`memmove`/`memset`/`memcmp`/`bcmp`/`strlen` and the unwinding symbols `core` references, written in `global_asm!` with SEH unwind directives. The sysroot's compiler_builtins lacks the `mem` feature on this target, and rustc exports every `#[no_mangle]` item of every crate in a cdylib, so Rust definitions would leak into every DLL's export table.
- Exports are `#[unsafe(no_mangle)] pub extern "system" fn`. Each DLL's `exports.def` is the source of truth for its export list. Forwarders (`Name = dll.Func` lines) are turned by `guest-build` into `.drectve` `-export:` directives, included with `global_asm!`, because Rust can't express PE forwarders and lld does not accept a second `.def` next to rustc's.
- Each DLL links against import libraries `libminwine_<dll>.a`, generated with `dlltool` from our own `exports.def` files, not mingw's `libntdll.a`/`libkernel32.a`. A missing export is then a link error rather than a load failure.
- Each DLL gets a fixed, non-overlapping preferred base, listed in `docs/abi.md`. Relocations are still emitted.
- A CI check (`cargo xtask check-guest-binaries`, using goblin) verifies that `ntdll.dll` has no imports, that every other guest DLL imports only our own DLLs, and that each DLL's exports equal its `exports.def` exactly.
- `unsafe` in guest DLLs is confined to `ptr.rs` and `imports.rs` (and `rt.rs`/`intrinsics.rs` in guest-common). `#[unsafe(no_mangle)]` export attributes are allowed anywhere. Checked by `cargo xtask check-guest-unsafe`.

### 3.2 Guest test program build contract

- The C toolchain is pinned to llvm-mingw (clang, `x86_64-w64-mingw32`, version recorded in `docs/decisions/README.md`). GCC mingw lowers `__thread` to emutls, which never touches the PE TLS directory. TLS tests therefore use clang, so the loader's static TLS path actually runs.
- Programs are built at four levels:
  - `freestanding`: `-nostdlib -e entry`, no libraries and no imports; the program reports through its exit code (M2, D30)
  - `ntdll-only`: `-nostdlib -e entry -lntdll` (M3), with `// cflags: -ffreestanding -fno-builtin` so the compiler emits no `memset`/`memcpy` calls; shared prototypes and output helpers are in `tests/guest-progs/ntdll.h`
  - `kernel32-only`: `-nostdlib -e entry -lkernel32` (M0, M4 to M7); shared helpers and a CRT-less TLS directory are in `tests/guest-progs/k32.h`
  - `crt`: default startup. llvm-mingw links against UCRT, so these import `api-ms-win-crt-*` (from M8).
- `// output: dll` builds a test DLL (entry `DllMain`, import library `lib<name>.a`) before the programs, and `// link: <libs>` links a program against it; a conformance case's `files =` puts such DLLs next to the exe (M4, D61).
- `*.cpp` programs build with clang++; until M8 they link libc++, libc++abi and libunwind statically over `tests/guest-progs/cxxrt.h`. Each `tests/guest-progs/<name>.def` becomes an import library `lib<name>.a` first, for exports mingw's libraries lack (M7, D82, D87).
- Rust guest test programs are added from M8, when a CRT exists. Third-party PE DLLs (DXVK, vkd3d-proton, FAudio) are not built here: they are pinned upstream binaries fetched by `xtask` with a recorded hash (M9, M10).


## 4. NT dispatch

### 4.1 Calls

```rust
// nt-types (no_std, shared with guest DLLs)
#[repr(C)]
pub struct RawCall { pub nr: u32, pub argc: u32, pub args: [u64; 16] }
```

- An ntdll stub copies its register and stack arguments into a `RawCall` on the guest stack and calls through the gate page. Syscall numbers are our own, stable, and listed in `docs/abi.md`. Calls take at most 16 arguments.
- The dispatcher routes every number to its handler in the same process. The existing pipeline (decode into `NtRequest`, handler, `NtReply` copied out) stays as the default because it is tested; it is no longer required to be the only path. A handler may read its arguments straight from guest memory when a benchmark shows the decode costs something real. Unknown numbers return `STATUS_NOT_IMPLEMENTED`.
- `Completion::ExitProcess` stays: the runtime owns the threads and performs the exit.
- `CallCtx` (pid, tid) comes from the calling thread's TEB/runtime state.

### 4.2 Gate page and trampoline

- The runtime maps a gate page at a fixed address (recorded in `nt-types`). It holds the address of `sys::gate_entry`, and ntdll stubs call through it.
- `sys::gate_entry` is `extern "win64"`, so the compiler preserves the Win64 callee-saved registers (RSI, RDI, XMM6 to XMM15) around the host code. It switches to a per-thread host stack and calls the dispatcher. Host Rust code never runs on the guest stack.
- Panics: the gate wraps the dispatcher in `catch_unwind`. A panic terminates the process with `STATUS_INTERNAL_ERROR` (0xC00000E5) and logs the panic. Unwinding never crosses into guest frames.

### 4.3 Guest memory

- `GuestMemory` stays as the interface handlers use, so the tested handlers and their `VecMemory` unit tests keep working. The production implementation reads and writes the guest range directly. A bad guest pointer must still become `STATUS_ACCESS_VIOLATION` for the program, not a host crash: the direct copy runs through a fault-recovering copy routine in `sys` (a fault inside it returns an error instead of being fatal), as Windows' kernel does with probes.
- Handles remain integers into the NT layer's handle table. That is Windows semantics, not a security property, and it keeps `DuplicateHandle`, inheritance and waits honest.

### 4.4 Namespace and process environment

- Drives map to host directories through a per-user **prefix** (`~/.local/share/minwine/prefix` by default, `--prefix`):
  - `C:\` is the prefix's `drive_c` (`Users\<name>`, `ProgramData`, `Program Files`), with our DLL set, the folder beside `minwine`, over its `Windows\System32` (D1084);
  - `Z:\` is the host root `/`, as under Wine, so programs can open any file the user can;
  - the program's own directory is reachable under its real host path through `Z:`, and as the current directory by default.
- Path handling covers DOS to NT conversion in kernelbase, `\??\` prefixes, case-insensitive lookup on the host (with a per-directory cache for speed), and the reserved device names. Alternate data streams return `STATUS_OBJECT_NAME_INVALID` until a target needs them.
- The host side opens files with ordinary `openat` relative to cached directory fds. `openat2` with `RESOLVE_BENEATH` is no longer required.
- The environment block is built from the prefix's defaults (`PATH`, `SystemRoot`, `TEMP`, `USERPROFILE`, `COMPUTERNAME`, ...) plus `--env K=V`; selected host variables (`DISPLAY`, `WAYLAND_DISPLAY`, `XDG_RUNTIME_DIR`, Vulkan and SDL variables) are passed to the runtime for its own host libraries, not into the Windows environment.
- The command line is built from host argv with quoting compatible with `CommandLineToArgvW`.
- Std handles wrap host fds 0, 1 and 2. A console object (M9) makes `GetConsoleMode`, `WriteConsoleW` and `CONOUT$` work on a terminal; until then console calls behave as on a redirected handle (D57).
- The emulated Windows version is 10.0.26100 (D587; M9 Task 51 moves the reported values from 10.0.19045), in the PEB, `RtlGetVersion` and the oracle prefix. `GetVersion(Ex)` and `VerifyVersionInfo` report 6.2.9200 without a compatibility manifest (D59), and honour the manifest once manifests are parsed (M9).

## 5. Milestones

Each milestone has an exit criterion that can be tested automatically. M0 to M7 are history: they were built under the sandbox plan, and their text is kept as built. Where it mentions the broker, the ring, `--unsandboxed` or W^X, rev. 4 supersedes it (D89), and M8a removes or relaxes those parts.

### M0: Skeleton and tooling (about 1 week)
**Status: done (2026-10-22).** Exit criterion met; see §10 and decisions D16 to D19.

- API coverage (§5.1): reference lists generated from pinned sources, `api/scope.txt` tiers and targets, `cargo xtask api-status` with `--check` in CI, and an initial `tests/corpus/manifest.txt` of five or more target programs.
- Host workspace, `guest-dlls` workspace and `xtask`. CI runs fmt, clippy and tests for both workspaces, the unsafe lint check, and the guest DLL import check. The `cargo-geiger` report is informational.
- Pin the Rust and llvm-mingw versions.
- Wine oracle (a test oracle only, not a dependency): pinned Wine version, a fresh prefix per run, `WINEDEBUG=-all`, `LANG=C.UTF-8`, `TZ=UTC`, Windows version set to minwine's 10.0.26100 through the prefix registry, with no `Version` setting (D602; Wine's suite mask then differs and stays out of goldens), and stdout/stderr redirected to files (not a tty). It records stdout, stderr, the exit code and the file effects in `C:\work`. Golden files are committed, and CI never needs Wine. Test programs don't print times, PIDs or host paths.
- CLI skeleton with the `--unsandboxed` gate.
- **Exit:** CI green, including `api-status --check`. A `kernel32-only` hello-world is built and its golden output recorded.

### M1: PE loader on a `Vec<u8>` (1 to 2 weeks)
**Status: done (2026-10-22).** Exit criterion met; see decisions D20 to D25. The fuzz target runs from `fuzz/`, a separate workspace on a pinned nightly (D23).

- Parse with `goblin` and validate. Reject images with `SectionAlignment` below 4096, W+X sections, overlapping or out-of-bounds sections, and arithmetic overflow in sizes, each with an explicit error. (M8a accepts W+X sections, D98.)
- Lay out sections and apply `.reloc` (DIR64 and ABSOLUTE; reject other types) to any base.
- Import resolution against a module table: by name and by ordinal, forwarders (named and `#ordinal`), and API set names (`api-ms-win-*`, `ext-ms-win-*`) through the schema table in `api/apiset.txt` (format and lookup rule in `docs/abi.md`, D18).
- Delay-load imports are **not** handled by the loader. The image's own `__delayLoadHelper2` calls `LoadLibrary`/`GetProcAddress`, so the delay IAT is left untouched (tested in M4).
- Parse the TLS directory (index slot, callbacks, template) for M2 and M4.
- **Exit:** for a fixture exe and DLL loaded at a non-preferred base, tests assert three things. Every `.reloc` site equals the file value plus (actual base minus preferred base). Every IAT slot equals the address of the named export in the mock module table. Forwarder chains and API set names resolve to the expected targets. A `cargo-fuzz` target for the parser runs for 10 minutes in CI (longer nightly) without panics.

### M2: `sys`, runtime and process environment (1 to 2 weeks)
**Status: done (2026-10-23).** Exit criterion met; see decisions D26 to D38. The guest range is `[0x1_0000, 0x4000_0000_0000)` and the guest DLL bases moved to `0x3FF8_xxxx_xxxx` (D26, D27). `cargo xtask conformance` compares `minwine run` with the goldens in the CI guest job (D34).

- VA manager in `runtime`. Guest regions live in a dedicated address range with 64 KiB allocation granularity. It distinguishes reserve (`PROT_NONE`) from commit, tracks per-page protections, and answers queries. Every mapping uses `MAP_FIXED_NOREPLACE`; if the preferred base is taken, the image is relocated. `MAP_FIXED` is never used over memory the VA manager doesn't own.
- W^X: per-section protections, and never W+X. (Superseded in M8a: W+X sections and RWX memory are allowed, D98.)
- Map a read-only `KUSER_SHARED_DATA` page at `0x7FFE0000` with the version fields filled in. Map the gate page.
- Guest stack sized from the PE `SizeOfStackReserve`, fully committed, with a guard page below it. TEB `StackBase`, `StackLimit` and `DeallocationStack` are set consistently. Allocate the per-thread host gate stack.
- Build the TEB and PEB (fields in section 7), including `ThreadLocalStoragePointer` and `ProcessParameters` (command line, environment, current directory, std handle placeholders).
- Set the TEB with `arch_prctl(ARCH_SET_GS)` and enter through an `extern "win64"` call with a correctly aligned stack. Returning from the entry point exits the thread with that code, which exits the process while there is a single thread. `call_entry` is marked `unsafe` and its trust contract is documented.
- Fault handling stopgap until M7: `sigaltstack` plus handlers for SIGSEGV/SIGBUS, SIGILL and SIGFPE. They log RIP and the fault address, then exit with `0xC0000005`, `0xC000001D` or `0xC0000094` respectively.
- **Exit:** a freestanding guest exe reads `gs:[0x30]`, `gs:[0x60]`, `gs:[0x58]` and `LastError` correctly and returns an exit code. A guest that dereferences NULL exits with `0xC0000005`, matching the oracle's exit code.

### M3: Gateway and `ntdll` v0 (2 to 3 weeks)
**Status: done (2026-10-23).** Exit criterion met; see decisions D39 to D51. `ntdll_io` prints, reads files and stdin, and matches the oracle; `ntdll_rtl` covers the Rtl basics against the oracle, and `ntdll_selfcheck` the functions the pinned Wine lacks (D49). The oracle now starts programs with minwine's environment (D41), and the decoder fuzz target is `nt_decode` (D51).

- `nt-types` (`RawCall`, syscall table), `nt-abi` decode and copy-out, `NtGateway`, `InProcessGateway`, gate trampoline, `ProcessVmMemory`, handle table, policy hook, and the virtual FS from section 4.4.
- Handle table: values are multiples of 4 starting at 4. `-1` means the current process and `-2` the current thread; other negative values are rejected. Each entry stores the object and its granted access. A wrong object type returns `STATUS_OBJECT_TYPE_MISMATCH`, an unknown value returns `STATUS_INVALID_HANDLE`, and an operation outside the granted access returns `STATUS_ACCESS_DENIED`.
- `ntdll.dll` built per section 3.1. It contains the stubs, Rtl basics (heap, string and Unicode helpers, critical sections), and `LdrLoadDll`, `LdrGetDllHandle` and `LdrGetProcedureAddress` as `Local` calls into the loader.
- First calls: `NtTerminateProcess`, `NtWriteFile`, `NtReadFile`, `NtCreateFile`, `NtClose`, `NtQueryInformationFile` (standard and position info), `NtSetInformationFile` (position), `NtQueryInformationProcess`, and `NtQuerySystemInformation` (minimal) go to the broker. `NtAllocateVirtualMemory`, `NtFreeVirtualMemory`, `NtProtectVirtualMemory` and `NtQueryVirtualMemory` are `Local`. Only synchronous I/O is supported; files opened without `FILE_SYNCHRONOUS_IO_*` return `STATUS_NOT_SUPPORTED`. Requests for executable and writable protection return `STATUS_INVALID_PAGE_PROTECTION`.
- **Exit:** a program using only `ntdll` prints to stdout and reads a file. Every broker handler has unit tests against the mock `GuestMemory` with no native code, including malicious-argument tests (null, huge length, overlapping input and output, bad handle, wrong object type, misalignment). The decoder fuzz target (random `RawCall` plus random mock memory) runs without panics.

### M4: `kernelbase` and `kernel32` (3 to 4 weeks)
**Status: done (2026-10-23).** Exit criterion met; see decisions D52 to D61. `k32_basics` and `k32_more` match the oracle, `k32_dllmain` loads a DLL with `DllMain` and a TLS callback, `k32_delay` resolves a delay-loaded DLL, `k32_user32` runs with an unused user32 import, `ntdll_m4` covers the ntdll functions kernelbase needs, and `k32_selfcheck` what the pinned Wine lacks or gets wrong. The time fields of `KUSER_SHARED_DATA` are live (D53), paths follow Windows 10 (D56), and the M4 targets not done moved explicitly, file mappings to M8 (D60).

- Thin wrappers over `ntdll`: files, memory, heap, TLS, `LastError`, `GetModuleHandle`/`LoadLibrary`/`GetProcAddress`/`GetModuleFileName`, environment, command line, std handles, time (`QueryPerformanceCounter`, `GetSystemTimeAsFileTime`), `GetVersionEx`, and console calls per section 4.4.
- Loader completion: DLL initialization order, `DllMain` attach and detach, static TLS for the main thread, TLS callbacks, and the three PEB LDR lists.
- Unimplemented functionality:
  - A missing **static** import is bound to a loader-generated thunk (written to an RW page, then made RX). If called, it logs `dll!Function` and terminates with `STATUS_NOT_IMPLEMENTED`.
  - If a statically imported DLL is missing and its name is in `docs/known-dlls.txt` (user32, advapi32, shell32, ole32, ...), the loader synthesizes a module whose exports are all such thunks. Any other missing DLL returns `STATUS_DLL_NOT_FOUND`.
  - `GetProcAddress` for a missing function returns NULL with `ERROR_PROC_NOT_FOUND`, and `LoadLibrary` of a missing DLL returns NULL. Neither synthesizes anything, so programs that probe for optional APIs fall back correctly.
- **Exit:** a `kernel32-only` program using the file, heap, TLS and `LoadLibrary` APIs gives output identical to the Wine reference. A DLL with `DllMain` and a TLS callback loads correctly. A delay-loaded DLL resolves on first call. A program that imports an unused user32 function runs to completion.

### M5: Process split, functional (2 to 3 weeks)
**Status: done (2026-10-23); superseded by D89.** The split is removed in M8a. Exit criterion met; see decisions D67 and D68. `ring` is the default gateway; `cargo xtask conformance` runs every case under both gateways and requires identical results; the CLI tests run under both, plus the crash, signal, slot-corruption and orphan tests. Fatal errors in the child travel in the ring's exit record, and the broker stops serving and kills a child that lingers after its exit is recorded (D67). The microbenchmark is `cargo xtask bench` (D68).

- `minwine run` forks. The parent becomes the broker; the child sets `PR_SET_PDEATHSIG`, checks its parent, and execs `minwine __guest` with an empty environment and the ring memfd as its only fd, so no broker memory reaches the guest (D63). The broker opens a pidfd for the child (`pidfd_open`) and learns of its exit through it, not through SIGCHLD (D62, D66). The child never opens host files itself: the loader gets the exe and DLL bytes through ordinary broker file requests, subject to policy.
- `RingGateway`: one page-sized slot per guest thread in a sealed shared memfd, holding request and response sequence futexes, the reply and the `RawCall`, with one broker worker per slot. The broker copies the slot contents once before decoding (D64). The slot identifies the thread; setup data travels in a bootstrap area and one `MinwineProcessStarted` call (D65).
- `GuestMemory` is `ProcessVmMemory` against the child's pid, restricted to the guest range, and the child is reaped only after every worker has stopped (D65). The broker checks Yama `ptrace_scope` at startup and fails with a clear message if it is 2 or 3.
- `Local` calls stay in the child. There is no seccomp yet, so `--unsandboxed` is still required.
- CI runs the whole suite under both gateways (`cargo xtask conformance --gateway both`), and `ring` becomes the default. A microbenchmark of a trivial call and of a small guest-memory read measures both (D66).
- Exit codes, crash records, child diagnostics (`MinwineLog`) and protocol violations follow D66.
- **Exit:** the M2 to M4 suite passes unchanged through `RingGateway`. If the child crashes, the broker reports the correct exit code. If the broker dies, the child dies too, and no processes are orphaned.

### M6: Threads and synchronization (2 to 3 weeks)
**Status: done (2026-10-24).** Exit criterion met; see D75. `k32_prodcons` and `k32_tlsthreads` pass 1000 runs in a row under both gateways (`cargo xtask conformance --repeat 1000`); `k32_exitthreads` exits with threads running and leaves nothing behind, which every conformance run now checks. The sync engine passes the `/dev/ntsync` differential test. `k32_threads`, `k32_locks`, `k32_pool` and `ntdll_sync` match the oracle, and `m6_selfcheck` covers what the pinned Wine lacks or gets wrong. The thread pool is ntdll's `Tp*`, as on Windows; the ring spin made the trivial ring call 85% faster (D70, D75). `nt_decode` ran 10 minutes clean after the decoder changes.
Designed before starting: D69 to D74.
- `NtCreateThreadEx` (the path `CreateThread` takes) is `Local`. The runtime creates a host thread with its own TEB, guest stack, host gate stack, GS base and ring slot. The broker assigns the thread id, the slot and the handle through the private call `MinwineCreateThread`. `CREATE_SUSPENDED` is a start gate opened by `NtResumeThread`. The last thread to exit ends the process (D71).
- ntdll thread start: static TLS allocation per thread, `DLL_THREAD_ATTACH` and `DLL_THREAD_DETACH`, and TLS callbacks, under a re-entrant loader lock. A DLL with TLS that loads later gets a block in every live thread (D73).
- Broker objects in a sync engine modelled on ntsync, with its own lock, so a wait never holds the broker lock:
  - events, mutexes (abandoned on owner exit) and semaphores, plus waitable threads;
  - `NtWaitForSingleObject` and `NtWaitForMultipleObjects` (any, atomic all, timeouts, at most 64 handles);
  - named objects in a per-sandbox namespace.

  A wait blocks the calling thread's broker worker. No object state is shared with the guest and there is no `futex_waitv` (D62, D69). The engine follows ntsync's interface; no kernel device is used (D239). `NtDelayExecution` and `NtYieldExecution` are `Local` (D74).
- `NtWaitForAlertByThreadId`/`NtAlertThreadByThreadId` are `Local` calls on a futex in runtime memory. In ntdll, `RtlWaitOnAddress` is built on them, and on it SRW locks, condition variables, `InitOnce` and critical-section contention. Heaps get a lock each (D73).
- The ring spins for about 2 µs before sleeping, on both sides, if `cargo xtask bench` shows it pays (D70).
- `NtTerminateThread` works on the current thread only; for any other thread it returns `STATUS_NOT_IMPLEMENTED` (since D1106 it ends any thread of the process). Process exit while threads are running parks the other threads at a safe point, cancels their broker waits, detaches the DLLs on the exiting thread, then uses `exit_group` (D72).
- **Exit:** a multi-threaded producer/consumer test and a test of TLS plus `DLL_THREAD_ATTACH` pass 1000 times in a row.

### M7: SEH and C++ exceptions (3 to 5 weeks)
**Status: done (2026-10-24).** Exit criterion met; see D84 to D88. Faults in guest code become exceptions delivered to `KiUserExceptionDispatcher` on the guest stack. `k32_seh`, `k32_veh`, `k32_jmp`, `k32_cxx` (C++ in two threads, also through kernelbase and ntdll frames), `k32_threadfault`, `k32_context`, `k32_dyntable` and the fail-fast cases match the oracle under both gateways; `m7_selfcheck` covers where the pinned Wine differs from Windows. An unhandled exception ends the process from the search phase, as on Windows (D84).
Designed before starting: D76 to D83.
- `.pdata` unwind tables, `RtlVirtualUnwind`, `RtlUnwindEx`, `RtlDispatchException`, `RtlRaiseException`, vectored handlers, `__C_specific_handler`, an unhandled-exception filter (exit code is the exception code), and longjmp that unwinds through `RtlUnwindEx`. The logic lives in `rtl` and is hardened against hostile unwind data. Function tables are found through ntdll's `KiUserInvertedFunctionTable`, which the runtime loader keeps up to date (D77, D80).
- Host signal to exception translation (access violation, illegal instruction, divide error, plus breakpoint, privileged instruction and fast fail) replaces the M2 stopgap. The handler runs on the `sigaltstack` and builds the `CONTEXT` and `EXCEPTION_RECORD` on the guest stack, then resumes at `KiUserExceptionDispatcher` through `sigreturn`. A fault in host code, a fault while delivering, and a stack overflow stay fatal (D76).
- No new syscalls. `NtContinue`, `NtRaiseException` and `Get/SetThreadContext` of the calling thread are guest-side in ntdll; another thread's context stays `STATUS_NOT_IMPLEMENTED` (D78).
- An unhandled exception in any thread reaches `RtlUserThreadStart`'s handler and `UnhandledExceptionFilter`, then `NtTerminateProcess(-1, code)`, with no detach. A walk that reaches host code ends there, unhandled (D79). Our Rust frames may be unwound through (D81).
- C++ tests link libc++, libc++abi and libunwind statically with a kernel32 shim until M8 (D82).
- **Exit:** C programs using `__try/__except` and `setjmp/longjmp`, and llvm-mingw C++ programs that throw and catch exceptions, match the oracle.


### M8: Single-process runtime, C runtime and benchmarks (5 to 7 weeks)
Designed before starting: D89 sets the direction; the detailed M8 decisions get their own D entries first.

**Status: DONE (2026-11-07, D215).** The M8 runtime and documented API
subsets are complete under D209's partial-contract policy. M8 is the last
finished milestone; M9 is the next milestone.

**M8a: the pivot (first, before any CRT work).**
**Status: done (2026-10-27).** The NT layer is renamed (`NtLayer`, D90), guarded
direct memory copies and signal fixups are implemented (D92), and startup and
thread registration use typed host APIs without transport slots (D93).
The full-status descriptor and blocking data-I/O shutdown repair are
implemented and validated (D94/D95). D96 removes the ring/child/bootstrap,
remote-memory adapter and legacy CLI/tooling switches; `minwine run app.exe`
now uses the sole in-process path. Public syscall numbers remain stable.
Persistent prefixes and C:/Z: are implemented in D97. RWX memory, W+X
images and the instruction-cache contract are implemented in D98. Every
pre-CRT benchmark workload and the sampled minwine/Wine/Proton runner with
statistics exist (D91, D99). The target set is chosen when minwine can run
each tier, not in M8a (D99). API targets cover M0 to M11 and `--strict`
refuses missing functions of finished milestones (D100). Wine is pinned to
a vanilla 11.20 build and Proton to GE-Proton11-7, which runs headless
through `runinprefix`, and runs are published to the `bench-results`
branch (D101). The closeout audit has run, and the pinned three-engine
comparison of record is published (removed after M8a closed; see git history, commit 0633f02): minwine wins
process start, the trivial NT call, file I/O and SRW contention, and
loses contended critical sections, QPC, event ping-pong and, against
vanilla Wine, heap and SEH.

- Remove the ring gateway, the guest child, `minwine __guest`, the bootstrap area, `--gateway`, `--unsandboxed` and the both-gateway conformance mode. `minwine run app.exe` runs the program in one process.
- Turn the broker into the in-process NT layer (rename the crate), drop `ProcessVmMemory` for direct guest memory with fault recovery (§4.3), and drop the `openat2` confinement for the prefix namespace (§4.4).
- Allow `PAGE_EXECUTE_READWRITE`, W+X image sections and RWX `NtAllocateVirtualMemory`/`NtProtectVirtualMemory`, with correct `NtFlushInstructionCache`. Packed and JIT programs become ordinary cases.
- Keep every M2 to M7 conformance case green in the single-process runtime, then delete the ring-only tests (slot corruption, orphan, broker-death).
- **Benchmarks from day one** (§6): `cargo xtask bench` grows a Wine/Proton comparison. Pinned Wine and Proton builds run the same guest benchmark programs on the same host, and the report stores both sides per commit. First set: process start to `main`, trivial NT call, file open/read/close, heap alloc/free, critical section and SRW contention, event ping-pong between threads, `QueryPerformanceCounter`, `printf` throughput (after M8b), and SEH throw/catch.

**M8b: the C runtime.**
- `ucrtbase` subset in Rust, reached through the `api-ms-win-crt-*` API sets: stdio, string, memory, math, locale basics, the `printf` family, `getenv`, time, threads (`_beginthreadex`) and exit paths. A `vcruntime140` subset: the mem functions, `__C_specific_handler`, `__CxxFrameHandler3`/`4`, `_CxxThrowException`. `msvcp140` and `msvcrt.dll` as the corpus needs them. Dedicated goldens for floating-point formatting.
- Grow the console corpus (`tests/corpus/manifest.txt`) to about 20 programs. Child processes and networking are no longer excluded from the corpus; those that need them are tagged with the milestone that brings them.
- Let the logging thunks and `api-status --corpus` drive the work list.
- D181 applies the individually approved P1–P11 exact API scope exceptions. Core resource reads, enumeration, message tables and version APIs remain M8; advanced MUI/UI-language/update resources move to M9. Additional CRT/NLS extras are explicitly unscheduled, console/process extensions are M9, IDN/normalization and topology are M11, and the IA-64 helper is wontfix. Membership is recorded by D181 and exact rules in `api/scope.txt`; D122 math commitments remain M8.
- **Exit:** every M2 to M7 case passes in the single-process runtime and no ring code is left; every console corpus program without a `needs=` tag matches its reference output; the Task 23 comparison covers every ready benchmark with minwine and the installed Wine reference (D111), and the trivial NT call and process start are faster than Wine's.

### M9: Windowing, input, audio and the Win32 breadth around them (estimate withdrawn: see `m9-validation-matrix.md` §9)
- **Windows and messages:** `user32` and the `gdi32` basics over SDL3: window classes, `CreateWindowEx`, the message queue per thread, `PeekMessage`/`GetMessage`/`DispatchMessage`, window procedures, focus, cursor, clipboard text, DPI awareness, display modes and fullscreen, and `MsgWaitForMultipleObjects`. Enough GDI for a window to clear and blit (no full GDI renderer).
- **Input:** keyboard and mouse messages, raw input, XInput (`xinput1_4`) and DirectInput 8 basics over SDL's gamepad API.
- **Audio:** `mmdevapi`/WASAPI shared mode over PipeWire (D1600), XAudio2 through FAudio, `winmm` `waveOut` basics.
- **What games need around them:** overlapped I/O, I/O completion ports and APCs (`NtQueueApcThread`, alertable waits; D224 reopened their `wontfix` rows, D828 made them M9 targets); the registry (`advapi32`, prefix-backed hives); `CreateProcess` for application child processes (a second minwine process in the same prefix, with handle inheritance and wait); the console object (§4.4); manifests and activation contexts; `shell32`/`shlwapi` known-folder paths; COM basics (`CoInitializeEx`, `CoCreateInstance` for in-process servers, the class factories the audio and input stack needs); `bcrypt.dll` as a whole (D195; python's `BCryptGenRandom` is the first need).
- **Linux kernel facilities to evaluate as backends:**
  - `io_uring` (5.1+, with most useful operations from about 5.6) for overlapped I/O and IOCP: one ring can serve reads, writes, accepts and timeouts. Hosts may disable it with `kernel.io_uring_disabled`; from M9 such a host is unsupported, with no epoll fallback (D218). Its required opcodes include `FUTEX_WAIT` (6.7), the asynchronous pipe writer's quota wait (D728).
  - `pidfd` (5.3+, with `pidfd_getfd` in 5.6) for process handles, allowing `WaitForSingleObject` on a process handle to poll its pidfd; relevant to M9 `CreateProcess`.
  - `timerfd` (2.6.25; alarm variants later) as a backend candidate for waitable timers (`NtCreateTimer`).
  - `inotify` (2.6.13) or `fanotify` (2.6.37) for `ReadDirectoryChangesW`.
  - `copy_file_range` (4.5), reflink ioctls (`FICLONE`, 4.5), and `SEEK_DATA`/`SEEK_HOLE` for `CopyFileEx` and sparse-file support.
  - `membarrier` (4.3) and `rseq` (4.18) as candidates for per-CPU runtime structures and, if needed, fast reader paths in the sync engine.
  - `mseal` (6.10) and `MFD_NOEXEC_SEAL` (6.3) to explore sealing runtime mappings and the shared guest page against guest unmap or reprotection.
- **Exit:** a set of SDL-free Win32 test programs (window plus message loop, raw input, XInput, WASAPI tone, XAudio2 through FAudio, overlapped file read with an IOCP, child process with an inherited pipe) match Windows-documented behaviour; at least two target-set programs that need no 3D graphics run to their scripted end state.

### M10: Graphics (8 to 12 weeks)
- **Surface contract first (D726):** before the Vulkan work, M10 writes the contract it consumes: an opaque surface-generation token with acquire and release, destroy and resize notifications, drawable pixel size and output scale queries, threading rules and the Vulkan surface creation boundary; a stale token fails before WSI work, and GDI and WSI never write one surface at once. With it, the inventory of presentation-time, commit-timing, FIFO, tearing-control, linux-dmabuf, linux-drm-syncobj and colour management on the reference compositors, starting from M9's Appendix A worksheet (`docs/m9-implementation-tasks.md`). Protocol, driver, content format and monitor effect are separate acceptance items.
- **Vulkan:** our `vulkan-1.dll` (PE) forwards to the host Vulkan loader through the runtime's host-call table, translating `VK_KHR_win32_surface` to the SDL3 window's Vulkan surface. Written from the Vulkan spec, not from `winevulkan`.
- **DXVK** for D3D9, D3D10, D3D11 and DXGI, loaded unmodified as PE DLLs from a pinned release; **vkd3d-proton** for D3D12, the same way. D3D8 through DXVK's d3d8 when a target needs it.
- **OpenGL** (`opengl32`, WGL) through Mesa's Zink on our `vulkan-1.dll`: a pinned mesa-dist-win PE build, loaded unmodified like DXVK; minwine sets `GALLIUM_DRIVER=zink`, or `llvmpipe` on a host without hardware Vulkan (D1087), and gdi32's pixel-format and `SwapBuffers` calls go to its `wgl*` (D546). Needed since D545 selected a GL target.
- What these DLLs import from us (`dxgi` helpers they don't provide, `d3dcompiler_47` if a target ships HLSL source, `setupapi`/`cfgmgr32` adapter queries, `dwmapi`, `winmm` timers) is driven by `api-status --corpus` over the DLLs themselves.
- **Exit:** the DXVK and vkd3d-proton test applications render the expected frames (image comparison with a tolerance); a D3D11 and a D3D12 target-set game reach in-game rendering; frame-time benchmarks against Proton (same DXVK/vkd3d-proton versions) are in the report.

### M11: Game compatibility (open-ended, measured)
- Work through the target set (§5.2) in rank order. For each title: a scripted run (start, menu, a fixed in-game scene or benchmark mode), a pass/fail state and frame-time statistics against Proton.
- **32-bit guests (WoW64, D875), first in M11,** ahead of installer slice 1 (D874). The design is recorded in its own entry before any code (D1124, D1125, D1126; native rules D1128). WoW64 slice 1 met its exit: the smallest i686 kernel32 program (`WriteFile`, `ExitProcess`) runs to its own exit code in minwine's process (D1127, D1129, D1130); slices 2 to 5 brought exceptions, threads, static TLS, the remaining system calls, the installers' DLLs and the C runtimes (D1131 to D1153): the 32-bit NSIS installer of Notepad++ and the Inno Setup one of WinMerge install through their own pages, and the installed 32-bit Notepad++ runs. What 32-bit programs still lack is in `docs/status.md`. Installer slice 2, the host-side MSI reader in `crates/msi-package`, runs in parallel with it (D920). Installer slice 3, the MSI engine (guest `msi.dll` and `msiexec.exe`, D921), met its exit: the test package and the Visual C++ runtime's `vc_runtimeMinimum_x64.msi` install under `msiexec /quiet` (D929). Installer slice 4 is split into 4a to 4d (D930); 4a runs 64-bit DLL custom actions in the installing process and met its exit on a test package of our own; 32-bit custom action DLLs run in the `msiexec.exe` of their width (D1151), which met D931's exit. 4b runs EXE custom actions as child processes and met its exit: the test package passes on native Windows (D932, D933). 4c runs deferred, rollback and commit custom actions from the install script, with the rules native run 49816191734 showed (D934, D935). 4d, Burn (`VC_redist.x64.exe`, whose engine is 32-bit), no longer waits for WoW64: the engine starts and stops at MSXML, which minwine has in neither width (`Failed to initialize XML util`, 0x800401F3). `VC_redist.x86.exe` stops at the same place; its inner `vc_runtimeMinimum_x86.msi` installs. D813's install-script skip stays until it runs (D936).
- Typical areas: `NtQuerySystemInformation` breadth, CPU topology, `winhttp`/`ws2_32` networking, `dbghelp`, `crypt32` hashing (`bcrypt.dll` moved to M9, D195), `setupapi`, `hid`, `dinput`, shader caches, launchers' child processes, installers (NSIS, Inno Setup and MSI through `msi.dll` and `msiexec`, D874), raw `syscall` instructions through Syscall User Dispatch (done for ntdll-derived numbers, D953).
- **Steam compatibility tool (D444).** A folder Steam discovers (`compatibilitytool.vdf`, `toolmanifest.vdf`) whose entry point maps Steam's per-game environment (`STEAM_COMPAT_DATA_PATH` and the rest of Valve's compat-tool interface) onto `minwine run --prefix`, and minwine's own Steam client bridge: a guest `steamclient64.dll` forwarding the Steamworks interfaces through the host bridge to the Linux client's `steamclient.so`, with the registry keys and prefix layout `steam_api64.dll` looks for. Original code; Proton's lsteamclient is a behaviour reference only. Each part gets its own D entry when started.
- **Video playback (D945).** Media Foundation (`mfplat`, `mf`, `mfreadwrite`, `mfplay`) as guest DLLs over a host media crate and an FFmpeg that minwine pins, builds and ships, through one window-bridge operation; first for Clair Obscur's cutscenes. Each export is added when a program needs it.
- **Upscaling (D1021, D1022).** FSR is upgraded the way AMD's driver does it: our `amdxc64.dll` answers `IAmdExtFfxApi` and forwards to AMD's FSR 4 provider `amdxcffx64.dll`, a pinned, unmodified DLL that the user downloads with a minwine command and that minwine never ships. AMD cards and D3D12 only; OptiScaler (DLSS and XeSS inputs) and the Vulkan FidelityFX API are later, each with its own entry.
- **Broad Windows API support (D1270).** 3,772 of 3,955 planned functions of ntdll, kernel32, the C runtimes, advapi32, user32, gdi32, ole32, oleaut32, shlwapi and ws2_32 exist since 2026-12-27, in both widths, corrected by two native runs (D1400 to D1404, D1416 to D1419). `docs/plans/base-api-breadth.md` has the packages. Next, the same code gets types for its pointers, handles and locks (`docs/plans/typed-guest-dlls.md`).
- **Exit per release:** the target-set pass count and the Proton comparison are published in `docs/targets.md`; a regression in either blocks the release.

### 5.1 API coverage (all milestones)

The goal is to account for **every known API**, not just the ones we happen to hit. `docs/api-coverage.md` has the details.

- **Universe:** `api/reference/` lists every x86-64 export of the 1,169 DLLs mingw-w64 knows (98,883 exports) and every NT syscall (489 in 10.0.26100, D596). Generated by `cargo xtask api-ref` from pinned commits.
- **Plan:** `api/scope.txt` puts each DLL in a tier (`core`/`later`/`out`) and gives each function a target (`M0`..`M11`, `later`, `wontfix`; `xtask` accepts M10 and M11 from M8a). Anything without one is *unplanned*.
- **Reality:** status is derived from `guest-dlls/*/exports.def` and `api/status.txt` (`stub`/`partial`/`implemented`/`tested`). Forwarders and API sets inherit their target's status. Only `tested` counts as done.
- **Rules:** `api-status --check` runs in CI from M0. Driving core-tier *unplanned* to zero is part of M1; after that `--strict` runs in CI (done at M1, D25). A milestone exits when everything targeting it is `tested` or explicitly moved. Within a milestone, `--corpus` ranks work by how many real programs each missing function blocks.
- **M9 ledger:** `docs/m9-api-scope.tsv` gives every tracked export and private bridge an owner task and a disposition (D224); `api-status --write` generates it and `--check` compares it, with every `tests=` reference and `docs/abi.md`'s syscall table (D828). What M9 leaves partial, missing or `wontfix` is listed in `docs/m9-release-exceptions.md`.

### 5.2 Target set ("more complete" means this)

"More complete" is never measured against Windows as a whole; it is the pass count over a declared, versioned target set in `tests/targets/manifest.txt` (created with the first tier, D99):
- **Tiers:** `console` (the M8 corpus), `win32` (GUI programs without 3D: editors, tools, 2D SDL/Win32 games), `d3d11`, `d3d12`, `vulkan`, plus `gl` only if added.
- **Each entry:** name, version and hash, where it is obtained, the tier, the scripted run, the milestone that should make it pass, and the Proton result on the pinned Proton build (the bar to beat).
- **Selection rules:** 64-bit only; no kernel anti-cheat; prefer titles with a built-in benchmark or deterministic demo mode, and freely obtainable ones (free or open-source Windows builds) so CI can run them; paid titles are allowed for local runs and marked `local-only`.
- The list is chosen with the user tier by tier, once minwine can run that tier (`console` from the M8b corpus, `win32` before M9's exit, the 3D tiers in M10), and recorded in D entries (D99); it grows only through D entries, so the pass rate is comparable across releases. The manifest and runner are created with the first tier that needs them.

### Later (not scheduled)
Printing, full GDI rendering, a native D3D-to-Vulkan path of our own if DXVK/vkd3d-proton ever limit performance, and an optional external isolation mode (a container or Landlock wrapper around the whole process, never an internal split).

## 6. Testing and measurement

1. **Unit tests against the `GuestMemory` mock:** NT layer handlers run without native code. Edge-case argument tests (null, huge length, bad or stale handle, wrong object type) stay, because Windows returns defined errors for them; they are correctness tests now, not escape tests.
2. **Golden tests:** the same exe runs under the pinned Wine oracle to record stdout, stderr, the exit code and file effects; `cargo xtask conformance` compares. Where Wine and Windows disagree, a self-checking case follows Windows (D49).
3. **Rendered output (from M10):** frame captures compared with references within a tolerance.
4. **Target set (tier by tier from M8b/M9, D99):** scripted runs of `tests/targets/manifest.txt`, reported per tier.
5. **Benchmarks against Wine and Proton (from M8a):** `cargo xtask bench` runs each guest benchmark under minwine, the pinned Wine and the pinned Proton (through `umu`/the Proton script, no Steam needed) on the same host, several runs each, and reports medians and spread. From M8b the Wine reference is the host's installed znver4 build, recorded by package and hash (D102). Microbenchmarks first, then startup time, then frame-time percentiles for the target set. Results are stored per commit; a slowdown beyond the noise band is a CI failure for microbenchmarks and a report for games. Benchmark hosts and driver versions are recorded with the results.
6. **Fuzzing:** the `pe` parser and the `RawCall` decoders stay fuzzed; they guard against crashes on malformed real-world input.
7. **Flakiness:** concurrency tests run in loops in CI.
8. **Build checks:** guest DLL import and export tables, `unsafe` confinement, and lint levels.
9. **API coverage:** `cargo xtask api-status --check` and `--strict`.

## 7. Reference notes

**TEB (x64):** `NtTib.StackBase` 0x08, `NtTib.StackLimit` 0x10, `NtTib.Self` 0x30, `ClientId.UniqueProcess` 0x40, `ClientId.UniqueThread` 0x48, `ThreadLocalStoragePointer` 0x58, `ProcessEnvironmentBlock` 0x60, `LastErrorValue` 0x68, `DeallocationStack` 0x1478, `TlsSlots` 0x1480, `TlsExpansionSlots` 0x1780.
**PEB (x64):** `ImageBaseAddress` 0x10, `Ldr` 0x18, `ProcessParameters` 0x20, `ProcessHeap` 0x30, `NumberOfProcessors` 0xB8, `OSMajorVersion` 0x118, `OSMinorVersion` 0x11C, `OSBuildNumber` 0x120.
**KUSER_SHARED_DATA:** `0x7FFE0000`, read-only.
**Win64 ABI at the gate:** the callee-saved registers are RBX, RBP, RDI, RSI, R12 to R15 and XMM6 to XMM15. The caller provides 32 bytes of shadow space, and RSP is 16-byte aligned before the `call`.
Verify all offsets against the `phnt` headers before relying on them.

**Useful references:** Windows Internals (books), `phnt` headers, ReactOS source (an alternate implementation to compare against), Wine's `ntdll` tests as a source of documented edge-case behavior (read for behavior, don't copy code), Geoff Chappell's structure notes.


## 8. Engineering invariants (keep this list short and enforced)

1. **Windows semantics for bad arguments.** Handlers validate lengths, alignment, handle types and access masks because Windows does and programs depend on the error codes, not to contain a hostile guest.
2. **A bad guest pointer is an exception or an error status, never a host crash** (§4.3).
3. **`unsafe` is confined and documented.** Host side: `crates/sys` and the direct guest-memory module named in the M8a D entry, nothing else; every block has a `// SAFETY:` comment. Guest DLLs: `ptr.rs`, `imports.rs`, and `rt.rs`/`intrinsics.rs` in guest-common. The workspace lint and `check-guest-unsafe` enforce it.
4. **Fail visibly.** Unknown syscalls return `STATUS_NOT_IMPLEMENTED`; missing static imports get logging thunks; `GetProcAddress` returns NULL for what we don't export. A success stub exists only as a recorded `stub` with a reason (§1).
5. **No Wine code, DLLs or Wine-derived data.** Reused components are permissively licensed (or LGPL used as unmodified separate DLLs), pinned, and each has a D entry.
6. **A host panic terminates the process**, and unwinding never crosses into guest frames.
7. **Performance claims come from the benchmark suite.** No optimization lands without a before/after number, and no "faster than Wine" claim without the comparison report.

## 9. Risks and open questions

| Risk / question | Mitigation or next step |
|---|---|
| Removing the ring breaks assumptions in tested code (thread identity from the slot, exit through the exit record) | M8a keeps every M2 to M7 case green before deleting ring code; D-entries record each replaced mechanism. |
| Direct guest memory faults inside host code | Fault-recovering copy routine in `sys` with its own tests; handlers keep using `GuestMemory`. |
| User32/GDI semantics are vast | Scope by target set and `api-status --corpus`; SDL3 for the platform layer, no full GDI renderer. |
| DXVK/vkd3d-proton expect Wine-like behaviour in places (DXGI, `setupapi`, window and swapchain interaction) | Read their source for what they call (they are permissive, and reading is allowed); test their own test apps first. |
| LGPL obligations for vkd3d-proton | Ship unmodified upstream DLLs separately, with license text and source pointer; record in its D entry. |
| Being faster than Wine is not a given (Wine is mature, Proton has fsync/ntsync) | Benchmarks from M8a so we learn early; the sync engine follows ntsync's interface (D69, D239). |
| Spec drift from real NT behaviour, and Wine differing from Windows | Golden tests plus self-checking cases that follow Windows. |
| Licensing | All our code is original. Wine and ReactOS are references for behaviour only. |
| The Steam compatibility tool must run where Steam runs games: the distribution's Wayland compositor (KWin, Mutter, COSMIC, others), gamescope, the Steam Linux Runtime, Flatpak Steam (D444) | Standard protocols, restriction lines where an optional one is missing (D376). Only COSMIC is tested; test the other major compositors. gamescope's Wayland client support is opt-in and has no cursor or `wl_subcompositor` for Wayland clients; a nested smoke test passed (D444). Before the tool ships: verify SteamOS's session, input and pixels, and whether pressure-vessel and Flatpak allow io_uring, which D218 requires. |

## 10. First week checklist

Done in the initial scaffold (verified: 56 host tests + 1 guest-build test pass, clippy `-D warnings` clean on both workspaces, all xtask checks pass):

- [x] Host workspace, `guest-dlls` workspace and `xtask`. CI workflow with fmt, clippy, tests, lint check, guest `unsafe` check, API coverage check, and a guest job (target install, llvm-mingw, DLL build, binary check).
- [x] Rust pinned (1.100.1, `rust-toolchain.toml`, D622); llvm-mingw pinned in CI (20261006).
- [x] `kernel32-only` hello-world (`tests/guest-progs/hello.c`) and the `cargo xtask guest-progs` build.
- [x] Wine oracle command (`cargo xtask oracle`) and the `hello` case definition.
- [x] `nt-types`: `RawCall`, NTSTATUS, syscall table (M3 set) with Local/Broker classes. `nt-abi`: decode and copy-out for `NtWriteFile` and `NtTerminateProcess`, with malicious-argument tests.
- [x] `GuestMemory`, `GuestPtr<T>`, `VecMemory`, `ProcessVmMemory` with tests, including unmapped reads.
- [x] `pe`: header and section validation, layout, golden test against an lld-built fixture.
- [x] Broker handle table (M3 rules), std streams, policy hook, `InProcessGateway` end-to-end test.
- [x] API coverage: reference lists, scope, status, report, `--check`, corpus scan.
- [x] `docs/decisions/README.md`.

Finished on the development machine (llvm-mingw 20261006, Wine 11.20):

- [x] Build the guest DLLs for real (`cargo xtask guest-dlls [--release] && cargo xtask check-guest-binaries`). This needed empty libgcc archives for the link (D16).
- [x] Record the hello golden files under Wine (`cargo xtask guest-progs && cargo xtask oracle hello`) into `tests/conformance/hello/expected/`. The oracle is pinned to Wine 11.20 and has Vulkan disabled (D17).
- [x] Fill `tests/corpus/manifest.txt` with the first target programs: ten of them, covering every CRT flavor (D19).
- [x] Replace `api/apiset.txt` with a real `apisetschema` dump from 10.0.19045 (D18).
