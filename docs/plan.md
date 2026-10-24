# Sandboxed Windows Runtime in Rust: Project Plan (rev. 3)

Working name: `minwine` (rename freely).

**Changes in rev. 3:** API coverage tracking against the full known API surface (new §5.1, M0). Own `global_asm!` mem intrinsics instead of compiler_builtins' `mem` feature. Forwarders via `.drectve` directives. `NtGateway::call` returns a `Completion`. `ProcessVmMemory` goes through `sys`, not rustix. The guest `unsafe` rule now names the allowed files. See `docs/decisions.md`.

**Changes from rev. 1:** a raw, fixed-size call record crosses the gateway, and decoding happens in the broker. Address-space and thread operations are now "local" calls that run in the guest process. The loader runs in the guest process. `GuestMemory` uses `process_vm_readv/writev`. The process split moves from M7 to M5, and hardening becomes M9. SEH moves before the CRT. Installers move to "later". The guest DLL and test-program build contracts, the virtual FS and process environment, and the Win64 gate ABI are now specified.

## 1. Goal and non-goals

**Goal.** Run untrusted 64-bit Windows **console** programs inside a sandbox on a Linux x86-64 host, with a Windows API layer written in Rust. The security boundary is the process boundary between the sandboxed guest process and the broker. The kernel enforces it (seccomp, rlimits/cgroups), and the broker validates every request on its side. The Win32 DLLs are not part of the boundary.

**Host requirements.** Linux x86-64, kernel 5.11 or newer (needed for `openat2`, `MAP_FIXED_NOREPLACE` and Syscall User Dispatch). For the split gateway, Yama `ptrace_scope` must be 0 or 1. User namespaces and Landlock are optional hardening.

**Nothing is a sandbox until M9 is complete.** Before then the CLI refuses to run unless `--unsandboxed` is passed, and it prints a warning.

**Non-goals (for now)**
- Wine compatibility, or reusing any Wine code or DLLs.
- GUI programs and installers. Most installers (NSIS, Inno Setup) ship 32-bit GUI stubs, and MSI needs msiexec and COM.
- Games, GPU access, DXVK/vkd3d.
- Programs that issue raw Windows `syscall` instructions. From M9 they are terminated deterministically. Before M9 their behavior is undefined.
- 32-bit guests, non-x86 hosts, non-Linux hosts, emulation backends.
- Creating child processes (`NtCreateUserProcess`/`CreateProcess`). These return `STATUS_NOT_IMPLEMENTED`.
- .NET (managed) executables.
- Memory that is writable and executable at the same time: `PAGE_EXECUTE_READWRITE`, W+X image sections, packed or JIT programs that request RWX. These are refused.
- Overlapped/asynchronous I/O, APCs, terminating another thread, and suspending or reading the context of another thread.

**Wedge.** Safe execution of untrusted Windows binaries. Failing closed on an unimplemented API is correct behavior.

## 2. Architecture

```
┌──────────── guest process (untrusted from the first guest instruction) ────────────┐
│ guest exe                                                                          │
│  └─ our kernel32 / kernelbase / ucrtbase / vcruntime140 ...  (PE, compat only)      │
│       └─ our ntdll.dll (PE): syscall stubs build a RawCall, call through gate page  │
│            └─ guest runtime (ELF, Rust): gate trampoline, dispatcher,               │
│               loader, VA manager, thread mechanics                                  │
│                 ├─ Local calls: handled here (not a security boundary)              │
│                 └─ Broker calls: NtGateway ──────────────┐                          │
└──────────────────────────────────────────────────────────│──────────────────────────┘
                                                           ▼
                         broker: decode + copy-in, policy, handles, objects, virtual FS
```

In phase 1 both halves run in one process, and `NtGateway` is a function call.

Principles

1. **Everything in the guest process is compatibility, not security.** This includes the guest runtime (loader, VA manager). Security comes from kernel enforcement on the guest process and from broker validation of every request. The guest can bypass our DLLs and corrupt our runtime.
2. **Two interfaces, one security boundary.**
   - `NtGateway` is the security boundary. Every operation on resources outside the guest's address space goes through it: files, console and std handles, kernel objects, handles, sync objects that live in the broker, and process/thread bookkeeping.
   - `Local` calls run inside the guest process because they must change its address space or threads: `Nt*VirtualMemory`, image mapping and `Ldr*` (loader), the mechanics of creating threads, GS/TEB setup, and thread parking (`NtWaitForAlertByThreadId`/`NtAlertThreadByThreadId`). These calls may ask the broker for policy, quota or file bytes through `NtGateway`.
   - Each syscall number is assigned to `Local` or `Broker` in a table in `nt-types`. The dispatcher in the gate routes calls by that table.
3. **In-process first, split early.** Phase 1 implements the gateway as a direct call. `RingGateway` arrives at M5, right after the Win32 basics. From then on CI runs every test through both gateways. Sandbox hardening is M9.
4. **Safe Rust by default.** All host crates except `sys` set `unsafe_code = "forbid"` through workspace lints. Guest DLLs are untrusted compatibility code that must dereference caller pointers. They may use `unsafe`, but only inside a per-DLL `ptr` module, and every block has a `// SAFETY:` comment. They are outside the trusted computing base.
5. **Our DLLs are real PE files.** They are built as `x86_64-pc-windows-gnu` cdylibs in a separate cargo workspace (section 3.1) and loaded by our loader. Module lookup, `GetProcAddress`, forwarders and the PEB module lists then follow from the loader and aren't faked per function.

## 3. Workspace layout

```
minwine/
├─ Cargo.toml        host workspace; [workspace.lints.rust] unsafe_code = "forbid"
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
│  ├─ guest-mem/     forbid(unsafe): GuestMemory trait, GuestPtr<T>, Vec mock,
│  │                 ProcessVmMemory (process_vm_readv/writev through sys)
│  ├─ broker/        forbid(unsafe): handle table, objects, policy, virtual FS, NT semantics
│  ├─ gateway/       forbid(unsafe): NtGateway trait, InProcessGateway, RingGateway (M5)
│  ├─ loader/        forbid(unsafe): module graph, API set resolution, PEB/TEB/LDR building,
│  │                 LoadLibrary logic, import thunks. Runs in the guest process.
│  ├─ runtime/       forbid(unsafe): guest-process runtime: dispatcher, VA manager,
│  │                 thread bookkeeping. Uses sys for raw operations.
│  ├─ sys/           UNSAFE (audited): mmap/mprotect (MAP_FIXED_NOREPLACE), arch_prctl(GS),
│  │                 stacks, gate trampoline, jump to guest, signal handlers, later seccomp/SUD
│  └─ cli/           forbid(unsafe): `minwine run [--unsandboxed] [--gateway=inproc|ring] app.exe`
├─ guest-dlls/       SEPARATE cargo workspace (target x86_64-pc-windows-gnu, no_std, panic=abort)
│  ├─ guest-build/   build.rs helper (host): forwarders, import libs, link flags
│  ├─ guest-common/  entry point, mem intrinsics (global_asm), panic handler, gate call, TEB access
│  ├─ ntdll/         stubs that build a RawCall and call the gate, Rtl* helpers, Ldr* (Local)
│  ├─ kernelbase/
│  ├─ kernel32/      forwarders to kernelbase (exports.def -> .drectve)
│  ├─ ucrtbase/      M8
│  └─ vcruntime140/  M8
├─ fuzz/             SEPARATE cargo workspace on a pinned nightly: cargo-fuzz targets (D23)
├─ tests/
│  ├─ guest-progs/   small test exes (C and Rust), built per section 3.2
│  ├─ conformance/   golden-output tests
│  ├─ corpus/        manifest of real programs (from M0; name, source, hash, CRT flavor)
│  └─ escape/        hostile-guest suite (M9)
└─ docs/             abi.md (syscall numbers, DLL bases, API set table), seccomp.md,
                     security invariants, decisions.md
```

Rule: on the host side, only `sys` may contain `unsafe`. The workspace lint enforces this at compile time. `sys` opts out explicitly, and a CI check fails if any other crate's `Cargo.toml` changes its lint level. `cargo-geiger` runs as an informational report only, because dependencies such as `goblin` contain `unsafe`.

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

- The C toolchain is pinned to llvm-mingw (clang, `x86_64-w64-mingw32`, version recorded in `docs/decisions.md`). GCC mingw lowers `__thread` to emutls, which never touches the PE TLS directory. TLS tests therefore use clang, so the loader's static TLS path actually runs.
- Programs are built at four levels:
  - `freestanding`: `-nostdlib -e entry`, no libraries and no imports; the program reports through its exit code (M2, D30)
  - `ntdll-only`: `-nostdlib -e entry -lntdll` (M3), with `// cflags: -ffreestanding -fno-builtin` so the compiler emits no `memset`/`memcpy` calls; shared prototypes and output helpers are in `tests/guest-progs/ntdll.h`
  - `kernel32-only`: `-nostdlib -e entry -lkernel32` (M0, M4 to M7); shared helpers and a CRT-less TLS directory are in `tests/guest-progs/k32.h`
  - `crt`: default startup. llvm-mingw links against UCRT, so these import `api-ms-win-crt-*` (from M8).
- `// output: dll` builds a test DLL (entry `DllMain`, import library `lib<name>.a`) before the programs, and `// link: <libs>` links a program against it; a conformance case's `files =` puts such DLLs next to the exe (M4, D61).
- `*.cpp` programs build with clang++; until M8 they link libc++, libc++abi and libunwind statically over `tests/guest-progs/cxxrt.h`. Each `tests/guest-progs/<name>.def` becomes an import library `lib<name>.a` first, for exports mingw's libraries lack (M7, D82, D87).
- Rust guest test programs are added from M8, when a CRT exists.

## 4. The gateway design

### 4.1 What crosses the boundary

```rust
// nt-types (no_std, shared with guest DLLs)
#[repr(C)]
pub struct RawCall { pub nr: u32, pub argc: u32, pub args: [u64; 16] }

// gateway (host only)
pub struct CallCtx { pub pid: u32, pub tid: u32 }   // set by the gateway from the channel, never from guest data

pub enum Completion { Return(NtStatus), ExitProcess(u32) }

pub trait NtGateway: Send + Sync {
    fn call(&self, ctx: CallCtx, call: &RawCall) -> Completion;
}
```

- The guest DLLs know only `RawCall` and the gate. An ntdll stub copies its register and stack arguments into a `RawCall` on the guest stack and calls through the gate page. Syscall numbers are our own, stable, and listed in `docs/abi.md`. Calls take at most 16 arguments.
- Inside the broker the pipeline is: `decode(RawCall, &dyn GuestMemory)` produces an `NtRequest`. This step is the copy-in, and all strings and structs become owned data. Then normalize (canonical NT path, resolved handle object and granted access), then `Policy::check`, then the handler, which returns an `NtReply`. Finally the reply is copied out through `GuestMemory` and the call returns an `NtStatus`.
- `Completion::ExitProcess` exists because the guest runtime, which owns the threads, performs the exit. The broker records the exit status first.
- `NtRequest`/`NtReply` never cross a process boundary. The `RingGateway` wire format is the fixed-size `RawCall` plus a status. The decoder is fuzzed from M3.

### 4.2 Gate page and trampoline

- The guest runtime maps a gate page at a fixed address (recorded in `nt-types`). It holds the address of `sys::gate_entry`, and ntdll stubs call through it.
- `sys::gate_entry` is `extern "win64"`, so the compiler preserves the Win64 callee-saved registers (RSI, RDI, XMM6 to XMM15, which SysV treats as caller-saved) around the host code. It switches to a per-thread host stack (256 KiB, allocated with the thread), calls the dispatcher, and switches back. This is decided now: host Rust code never runs on the guest stack.
- The dispatcher routes `Local` numbers to the runtime and `Broker` numbers to `NtGateway`. Unknown numbers return `STATUS_NOT_IMPLEMENTED`.
- Panics: the gate wraps the dispatcher in `catch_unwind`. A panic terminates the guest process with exit status `STATUS_INTERNAL_ERROR` (0xC00000E5) and logs the panic. Control never returns into guest code after a panic, and unwinding never crosses into guest frames. In phase 2, a broker panic also terminates the guest.

### 4.3 Constraints that keep the split mechanical

- **Guest pointers are numbers.** `NtRequest` holds copied-in data and `GuestPtr<T>` output addresses, never references into guest memory.
- **Copy-in, copy-out.** Arguments are copied out of guest memory exactly once, during decode, and results are written back once at the end. No pointers are kept across calls. In phase 2 the ring slot is guest-writable shared memory, so the broker copies the `RawCall` out of the slot before reading any field.
- **One production `GuestMemory`:** `process_vm_readv`/`process_vm_writev` against a pid. Phase 1 uses its own pid and phase 2 uses the child's. Faults come back as `STATUS_ACCESS_VIOLATION` instead of crashing the host, and no `unsafe` is needed. In phase 1 the implementation also rejects ranges outside the guest regions recorded by the VA manager, so a guest pointer into host memory fails just as an unmapped pointer would after the split.
- **No shared Rust state across the boundary.** The broker owns the handle table. The guest holds only integer handles.
- **Concurrency model (decided now):** each guest thread makes synchronous calls. In phase 1 the broker code runs on the calling guest thread, on its host stack. In phase 2 there is one broker worker thread per guest thread, each with its own ring slot, and the slot identifies the thread. A blocking call blocks only its own worker. Waits use broker-side primitives with timeouts and a per-thread cancellation flag, so process exit interrupts them.
- **Errors are NTSTATUS values.** Unimplemented calls return `STATUS_NOT_IMPLEMENTED`. Panics follow section 4.2.

### 4.4 Policy, virtual FS and process environment

- `Policy::check(&ctx, &req)` runs on the decoded, normalized request (canonical path, resolved handle object), never on raw guest strings. The handler then enforces the same constraint again when it touches the host.
- Initial namespace:
  - `C:\Windows\System32\`: read-only view of `target/guest/system32/`.
  - `C:\app\`: read-only view of the directory containing the exe.
  - `C:\work\`: a writable per-run host temp dir, which is also the current directory. It is removed on exit unless `--keep` is passed.
  - Anything else returns `STATUS_OBJECT_PATH_NOT_FOUND`.
- Path handling covers DOS to NT conversion in kernelbase, `\??\` prefixes, case-insensitive lookup on the host, and the reserved device names `NUL` and `CON` (handled as devices). Alternate data streams (`name:stream`) return `STATUS_OBJECT_NAME_INVALID`.
- Every host file access is `openat2(root_fd, relative_path, RESOLVE_BENEATH | RESOLVE_NO_SYMLINKS | RESOLVE_NO_MAGICLINKS)`. The broker never builds host paths by string concatenation.
- The environment block is a fixed minimal set (`PATH`, `SystemRoot`, `TEMP`, `TMP`, `USERPROFILE`, `COMPUTERNAME`, ...) plus `--env K=V`. The host environment is never passed through.
- The command line is built from host argv with quoting compatible with `CommandLineToArgvW`.
- Std handles are broker file objects wrapping host fds 0, 1 and 2, stored in `RTL_USER_PROCESS_PARAMETERS`. Console calls (`GetConsoleMode` and similar) fail as they would on a redirected handle: there is no console object, and `CON`, `CONIN$` and `CONOUT$` fail as for a process without a console (D57).
- The emulated Windows version is 10.0.19045. It is used in the PEB, `RtlGetVersion`, and the oracle prefix. `GetVersion(Ex)` and `VerifyVersionInfo` report 6.2.9200, as Windows does for a program without a compatibility manifest (D59).

## 5. Milestones

Each milestone has an exit criterion that can be tested automatically. From M5 on, "passes" means it passes under both `--gateway=inproc` and `--gateway=ring`.

### M0: Skeleton and tooling (about 1 week)
**Status: done (2026-10-22).** Exit criterion met; see §10 and decisions D16 to D19.

- API coverage (§5.1): reference lists generated from pinned sources, `api/scope.txt` tiers and targets, `cargo xtask api-status` with `--check` in CI, and an initial `tests/corpus/manifest.txt` of five or more target programs.
- Host workspace, `guest-dlls` workspace and `xtask`. CI runs fmt, clippy and tests for both workspaces, the unsafe lint check, and the guest DLL import check. The `cargo-geiger` report is informational.
- Pin the Rust and llvm-mingw versions.
- Wine oracle (a test oracle only, not a dependency): pinned Wine version, a fresh prefix per run, `WINEDEBUG=-all`, `LANG=C.UTF-8`, `TZ=UTC`, Windows version set to 10.0.19045, and stdout/stderr redirected to files (not a tty). It records stdout, stderr, the exit code and the file effects in `C:\work`. Golden files are committed, and CI never needs Wine. Test programs don't print times, PIDs or host paths.
- CLI skeleton with the `--unsandboxed` gate.
- **Exit:** CI green, including `api-status --check`. A `kernel32-only` hello-world is built and its golden output recorded.

### M1: PE loader on a `Vec<u8>` (1 to 2 weeks)
**Status: done (2026-10-22).** Exit criterion met; see decisions D20 to D25. The fuzz target runs from `fuzz/`, a separate workspace on a pinned nightly (D23).

- Parse with `goblin` and validate. Reject images with `SectionAlignment` below 4096, W+X sections, overlapping or out-of-bounds sections, and arithmetic overflow in sizes, each with an explicit error.
- Lay out sections and apply `.reloc` (DIR64 and ABSOLUTE; reject other types) to any base.
- Import resolution against a module table: by name and by ordinal, forwarders (named and `#ordinal`), and API set names (`api-ms-win-*`, `ext-ms-win-*`) through the schema table in `api/apiset.txt` (format and lookup rule in `docs/abi.md`, D18).
- Delay-load imports are **not** handled by the loader. The image's own `__delayLoadHelper2` calls `LoadLibrary`/`GetProcAddress`, so the delay IAT is left untouched (tested in M4).
- Parse the TLS directory (index slot, callbacks, template) for M2 and M4.
- **Exit:** for a fixture exe and DLL loaded at a non-preferred base, tests assert three things. Every `.reloc` site equals the file value plus (actual base minus preferred base). Every IAT slot equals the address of the named export in the mock module table. Forwarder chains and API set names resolve to the expected targets. A `cargo-fuzz` target for the parser runs for 10 minutes in CI (longer nightly) without panics.

### M2: `sys`, runtime and process environment (1 to 2 weeks)
**Status: done (2026-10-23).** Exit criterion met; see decisions D26 to D38. The guest range is `[0x1_0000, 0x4000_0000_0000)` and the guest DLL bases moved to `0x3FF8_xxxx_xxxx` (D26, D27). `cargo xtask conformance` compares `minwine run` with the goldens in the CI guest job (D34).

- VA manager in `runtime`. Guest regions live in a dedicated address range with 64 KiB allocation granularity. It distinguishes reserve (`PROT_NONE`) from commit, tracks per-page protections, and answers queries. Every mapping uses `MAP_FIXED_NOREPLACE`; if the preferred base is taken, the image is relocated. `MAP_FIXED` is never used over memory the VA manager doesn't own.
- W^X: per-section protections, and never W+X.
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
**Status: done (2026-10-23).** Exit criterion met; see decisions D67 and D68. `ring` is the default gateway; `cargo xtask conformance` runs every case under both gateways and requires identical results; the CLI tests run under both, plus the crash, signal, slot-corruption and orphan tests. Fatal errors in the child travel in the ring's exit record, and the broker stops serving and kills a child that lingers after its exit is recorded (D67). The microbenchmark is `cargo xtask bench` (D68).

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

  A wait blocks the calling thread's broker worker. No object state is shared with the guest and there is no `futex_waitv` (D62, D69). A differential test checks the engine against `/dev/ntsync` where the device is available. `NtDelayExecution` and `NtYieldExecution` are `Local` (D74).
- `NtWaitForAlertByThreadId`/`NtAlertThreadByThreadId` are `Local` calls on a futex in runtime memory. In ntdll, `RtlWaitOnAddress` is built on them, and on it SRW locks, condition variables, `InitOnce` and critical-section contention. Heaps get a lock each (D73).
- The ring spins for about 2 µs before sleeping, on both sides, if `cargo xtask bench` shows it pays (D70).
- `NtTerminateThread` works on the current thread only; for any other thread it returns `STATUS_NOT_IMPLEMENTED`. Process exit while threads are running parks the other threads at a safe point, cancels their broker waits, detaches the DLLs on the exiting thread, then uses `exit_group` (D72).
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

### M8: C runtime and real-world console programs (4 to 6 weeks)
- `ucrtbase` subset in Rust, reached through the `api-ms-win-crt-*` API sets: stdio, string, memory, math, locale basics, the `printf` family, `getenv` and exit paths. Also a `vcruntime140` subset: the mem functions, `__C_specific_handler`, `__CxxFrameHandler3`/`4`, `_CxxThrowException`. `msvcrt.dll` and `msvcp140` are built only if the corpus needs them.
- Grow the corpus started in M0 (`tests/corpus/manifest.txt`) to about 20 programs, all 64-bit console programs that create no child processes and use no network. Record each one's source, hash and CRT flavor.
- Add dedicated golden tests for floating-point `printf` formatting.
- Let the logging thunks drive the work list.
- **Exit:** every corpus program matches its reference output.

### M9: Sandbox hardening (3 to 5 weeks)
- The child is fully confined **before any guest-controlled byte is parsed**, in this order:
  1. New user, mount, network and IPC namespaces where available.
  2. Close all fds except the ring memfd.
  3. Resource limits: cgroup `memory.max` and `pids.max` where available, otherwise `RLIMIT_AS` (which counts reservations, so set it generously). Also a small `RLIMIT_NOFILE` and `RLIMIT_CORE=0`.
  4. `PR_SET_NO_NEW_PRIVS`.
  5. Install the seccomp filter.
  6. Only then request the exe bytes from the broker.
- seccomp filter, with default action KILL_PROCESS:
  - It must never allow filesystem, network, ptrace, process-creation or exec syscalls, nor `io_uring_setup`, `io_uring_enter` or `io_uring_register`: operations submitted through a ring bypass the filter (D62). It must never allow `mmap`/`mprotect` with PROT_WRITE and PROT_EXEC together, or `mmap` of any fd other than the ring memfd. It must never allow `clone` with flags other than thread creation, and `clone3` returns ENOSYS.
  - Derive the exact allowlist by running the M2 to M8 suite with `SECCOMP_RET_LOG`. Record it in `docs/seccomp.md` together with the pinned glibc version, since glibc can start using new syscalls (`rseq`, `clone3`).
- Syscall User Dispatch: the gate toggles the selector byte, so any syscall issued from guest code raises SIGSYS and terminates the guest with a defined status. This is for deterministic behavior only, since the selector byte is guest-writable; seccomp is the security layer.
- Tighten policy: path allowlists, and limits on handles, threads, open files, request size and CPU time (`RLIMIT_CPU` plus a broker timer).
- Escape suite in `tests/escape/`:
  - raw syscalls, including Windows syscall numbers that collide with allowed Linux syscall numbers
  - path traversal: `..`, host symlinks planted in `C:\work` by the harness, `\??\` and device paths, alternate data streams
  - handle forging: random values, pseudo-handles, reuse of closed handles
  - oversized and overlapping requests
  - rewriting the ring slot during a call
  - `mprotect` to W+X, `mmap` of other fds
  - opening host files directly
- The sandbox becomes the default. `--unsandboxed` is no longer required, and the CLI refuses to run if seccomp is unavailable.
- **Exit:** the full suite passes under the hardened sandbox. Every escape test fails closed: the guest is terminated or gets an error status, the broker is unaffected, and the harness confirms that no host file outside the sandbox root was touched.

### 5.1 API coverage (all milestones)

The goal is to account for **every known API**, not just the ones we happen to hit. `docs/api-coverage.md` has the details.

- **Universe:** `api/reference/` lists every x86-64 export of the 1,169 DLLs mingw-w64 knows (98,883 exports) and every NT syscall (473 in 10.0.19045). Generated by `cargo xtask api-ref` from pinned commits.
- **Plan:** `api/scope.txt` puts each DLL in a tier (`core`/`later`/`out`) and gives each function a target (`M0`..`M9`, `later`, `wontfix`). Anything without one is *unplanned*.
- **Reality:** status is derived from `guest-dlls/*/exports.def` and `api/status.txt` (`stub`/`partial`/`implemented`/`tested`). Forwarders and API sets inherit their target's status. Only `tested` counts as done.
- **Rules:** `api-status --check` runs in CI from M0. Driving core-tier *unplanned* to zero is part of M1; after that `--strict` runs in CI (done at M1, D25). A milestone exits when everything targeting it is `tested` or explicitly moved. Within a milestone, `--corpus` ranks work by how many real programs each missing function blocks.

### Later (not scheduled)
Networking (`ws2_32`, always brokered), registry subset (`advapi32`), child processes, GUI services (`user32`/`gdi32` as a brokered service), 32-bit guests, installers, then graphics and the DXVK work. If overlapped I/O and completion ports are ever taken on, the broker backs them with io_uring behind a runtime probe and keeps the synchronous path (D62).

## 6. Testing strategy

1. **Unit tests against the `GuestMemory` mock:** every broker handler runs without any native code. This includes malicious-argument tests from M3: every new handler adds at least one (null, huge length, overlapping pointers, bad handle, wrong object type).
2. **Golden tests:** the same exe is run once under the pinned Wine oracle (section M0) to record stdout, stderr, the exit code and file effects. Our output must match: `cargo xtask conformance` runs every case whose `since` milestone is done (from M2, D34).
3. **Fuzzing:** the `pe` parser (from M1, `pe_parse`), the `RawCall` decoders over mock memory (from M3, `nt_decode`), and path normalization. Time-boxed in CI, longer nightly.
4. **Dual gateway (from M5):** every test runs in-process and over the ring.
5. **Escape tests (M9):** the hostile-guest suite.
6. **Flakiness:** concurrency tests run in loops in CI.
7. **Performance:** a microbenchmark of a trivial call, in-process and from M5 over `RingGateway`, tracked per commit.
8. **Build checks:** guest DLL import and export tables, `unsafe` confinement, and lint levels on every crate.
9. **API coverage:** `cargo xtask api-status --check` (and `--strict` once the core tier is fully planned).

## 7. Reference notes

**TEB (x64):** `NtTib.StackBase` 0x08, `NtTib.StackLimit` 0x10, `NtTib.Self` 0x30, `ClientId.UniqueProcess` 0x40, `ClientId.UniqueThread` 0x48, `ThreadLocalStoragePointer` 0x58, `ProcessEnvironmentBlock` 0x60, `LastErrorValue` 0x68, `DeallocationStack` 0x1478, `TlsSlots` 0x1480, `TlsExpansionSlots` 0x1780.
**PEB (x64):** `ImageBaseAddress` 0x10, `Ldr` 0x18, `ProcessParameters` 0x20, `ProcessHeap` 0x30, `NumberOfProcessors` 0xB8, `OSMajorVersion` 0x118, `OSMinorVersion` 0x11C, `OSBuildNumber` 0x120.
**KUSER_SHARED_DATA:** `0x7FFE0000`, read-only.
**Win64 ABI at the gate:** the callee-saved registers are RBX, RBP, RDI, RSI, R12 to R15 and XMM6 to XMM15. The caller provides 32 bytes of shadow space, and RSP is 16-byte aligned before the `call`.
Verify all offsets against the `phnt` headers before relying on them.

**Useful references:** Windows Internals (books), `phnt` headers, ReactOS source (an alternate implementation to compare against), Wine's `ntdll` tests as a source of documented edge-case behavior (read for behavior, don't copy code), Geoff Chappell's structure notes.

## 8. Security invariants (keep this list short and enforced)

1. Guest-supplied values are never trusted. The broker validates lengths, alignment, handle types and access rights. `CallCtx` comes from the channel, never from guest data.
2. Arguments are copied once, including the `RawCall` from the ring slot. There is no TOCTOU on guest memory.
3. No W+X mappings. The VA manager enforces this from M2 and seccomp from M9.
4. The guest holds integer handles only. Handle values are not host file descriptors.
5. All resource use is bounded. The kernel enforces bounds for resources the guest process controls (memory, threads), and the broker enforces them for broker objects (handles, files, request size).
6. On the host, `unsafe` exists only in `sys`. In guest DLLs it is confined to each DLL's `ptr` module, which is outside the TCB. Every block has a `// SAFETY:` comment.
7. Unimplemented functionality fails closed. An unknown syscall returns `STATUS_NOT_IMPLEMENTED`, a missing static import terminates through its thunk, and `GetProcAddress` returns NULL.
8. The broker never parses PE images or any other guest-supplied format beyond the `RawCall` decoder.
9. Host files are accessed only through `openat2` beneath the sandbox root. Host paths are never built by string concatenation.
10. A broker panic terminates the guest. Guest code never resumes after it.
11. From M9, the guest process is fully confined before it parses any guest-controlled bytes.

## 9. Risks and open questions

| Risk / question | Mitigation or next step |
|---|---|
| Win64 ABI details at the gate (alignment, shadow space, callee-saved XMM registers) | `extern "win64"` gate. Stub tests with randomized argument counts that check the preserved registers. |
| Cost of a syscall per guest-memory copy with `process_vm_*` | Benchmark from M3. If needed, batch copy-in per call or move to a shared-mapping design later, keeping the same trait. |
| Yama `ptrace_scope` of 2 or 3 blocks `process_vm_*` | Checked at startup. Document the fallback (shared memfd-backed guest memory) as a future decision. |
| Large CRT surface and exact `printf` float formatting | Fixed corpus, logging thunks, dedicated formatting goldens. |
| Spec drift from real NT behavior, and Wine differing from Windows | Golden tests plus reading Wine and ReactOS for edge cases. Record known Wine and Windows differences in `docs/`. |
| seccomp allowlist drifting with glibc versions (`rseq`, `clone3`) | Pin glibc in CI, keep `clone3` returning ENOSYS, regenerate the allowlist with `SECCOMP_RET_LOG`. |
| W^X breaks JIT and packed programs | Explicit non-goal. Revisit with fault-driven W/X toggling if real targets need it. |
| Licensing | All code is original. Wine and ReactOS are references for behavior only. |

## 10. First week checklist

Done in the initial scaffold (verified: 56 host tests + 1 guest-build test pass, clippy `-D warnings` clean on both workspaces, all xtask checks pass):

- [x] Host workspace, `guest-dlls` workspace and `xtask`. CI workflow with fmt, clippy, tests, lint check, guest `unsafe` check, API coverage check, and a guest job (target install, llvm-mingw, DLL build, binary check).
- [x] Rust pinned (1.97.0, `rust-toolchain.toml`); llvm-mingw pinned in CI (20261006).
- [x] `kernel32-only` hello-world (`tests/guest-progs/hello.c`) and the `cargo xtask guest-progs` build.
- [x] Wine oracle command (`cargo xtask oracle`) and the `hello` case definition.
- [x] `nt-types`: `RawCall`, NTSTATUS, syscall table (M3 set) with Local/Broker classes. `nt-abi`: decode and copy-out for `NtWriteFile` and `NtTerminateProcess`, with malicious-argument tests.
- [x] `GuestMemory`, `GuestPtr<T>`, `VecMemory`, `ProcessVmMemory` with tests, including unmapped reads.
- [x] `pe`: header and section validation, layout, golden test against an lld-built fixture.
- [x] Broker handle table (M3 rules), std streams, policy hook, `InProcessGateway` end-to-end test.
- [x] API coverage: reference lists, scope, status, report, `--check`, corpus scan.
- [x] `docs/decisions.md`.

Finished on the development machine (llvm-mingw 20261006, Wine 11.20):

- [x] Build the guest DLLs for real (`cargo xtask guest-dlls [--release] && cargo xtask check-guest-binaries`). This needed empty libgcc archives for the link (D16).
- [x] Record the hello golden files under Wine (`cargo xtask guest-progs && cargo xtask oracle hello`) into `tests/conformance/hello/expected/`. The oracle is pinned to Wine 11.20 and has Vulkan disabled (D17).
- [x] Fill `tests/corpus/manifest.txt` with the first target programs: ten of them, covering every CRT flavor (D19).
- [x] Replace `api/apiset.txt` with a real `apisetschema` dump from 10.0.19045 (D18).
