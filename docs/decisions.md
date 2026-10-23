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

## D20. PE directories and import binding (M1)

**Parsing.** goblin still parses and validates the headers. The relocation, export, import and TLS directories are read by our own bounded parsers in `crates/pe`, working on the mapped image, where an RVA is an offset. That keeps every bound explicit (`PeError` for each failure) and makes the whole path a fuzz target (D23). Limits: 65,536 exports or names, 4,096 imported DLLs, 65,536 imports per DLL, 1,024 TLS callbacks, 4,096-byte names of printable ASCII.

**New validation.** `SectionAlignmentTooSmall`, `SectionOverlap`, `SectionOutOfImage` and `SizeOverflow` replace the old catch-all `BadSectionLayout`, which now covers only unaligned or empty sections. Address plus size is checked in 32 bits, as the format stores it.

**Rules where the plan was silent, following Windows:**

- An image with no relocation directory loads at any base, unless `IMAGE_FILE_RELOCS_STRIPPED` is set. Load bases must be 64 KiB aligned. Relocation checks the whole directory before writing anything.
- A forwarder is split at its last `.`, and its module part always names a DLL (`.dll` is appended).
- When a forwarder leads to an API set, the **forwarding module** is the importer for the `importer=host` exceptions. So kernel32 forwarding into `api-ms-win-core-processthreads-*` reaches kernelbase, not kernel32 again.
- An `api-`/`ext-` name the schema doesn't list is looked up as an ordinary DLL name. A contract the schema lists with no host fails (`ApiSetNoHost`).
- Forwarder chains stop after 16 hops (`ForwarderTooDeep`), so cycles fail.
- Binding is all or nothing: every import is resolved before any IAT slot is written. A missing export is an error until M4's fail-closed thunks exist. The delay-load directory is never read.
- `pe::tls` takes the base the image's pointers currently refer to, so it reads the same directory before and after relocation.

**Fuzzing found a bug in M0's `pe::map`.** A section with `SizeOfRawData = 0` may carry any `PointerToRawData`. `parse` correctly ignored it, but `map` still sliced the file there and panicked. Fixed, with a regression test.

## D21. API set schema compiled into the loader (M1)

**Decision.** `cargo xtask apiset-table` compiles `api/apiset.txt` into `crates/loader/src/apiset_table.rs`: a static table sorted by lookup key, searched with binary search. The file is generated and committed. `cargo xtask ci` runs `apiset-table --check`, and `api-ref import-apiset` regenerates it along with `apiset.txt`.

**Why not `build.rs`.** The task allowed either. A generated, committed file follows the same pattern as `api/STATUS.md`: schema changes show up in review as a diff of the table. The key rule (`coverage::apiset_key`) stays implemented once, in xtask, for building the table. No build script reads files outside its crate, which would matter for the fuzz workspace and any later guest-side build. The loader has its own `apiset::key` for requests, and a test checks it agrees with every key in the table.

**Consequences.** The loader reads no files at runtime. The broker can't see the table: `cargo xtask check-broker-deps` (in `ci`) fails if the broker's dependency closure reaches `loader`, `pe` or `goblin`. That also enforces plan §8 invariant 8, the broker parses no PE images.

## D22. Committed M1 fixtures (M1)

`tests/fixtures/fixdll.dll` and `fixexe.exe` are committed together with their sources, `.def` files and build commands (`tests/fixtures/README.md`), as `min.exe` is. The host CI job therefore needs no llvm-mingw. They are built with the pinned llvm-mingw 20261006 (clang and lld 23.1.3, D15) using `--no-insert-timestamp`, and rebuilding gives identical bytes.

- llvm-dlltool cannot write delay-import libraries, so the exe's delay import comes from lld-link's `/delayload`, passed with `-Xlink`. `__delayLoadHelper2` is a placeholder in the exe.
- The DLL is `-nostdlib`, so its TLS directory (`_tls_used`, `.tls` bounds, callbacks) is written by hand in `fixdll.c`.
- The tests take their expected values from the files through goblin and a separate `.reloc` walk, not from the code under test. A rebuild that changes layout only needs the README hashes updated.

## D23. Fuzzing in a separate workspace on a pinned nightly (M1)

`cargo-fuzz` needs nightly (`-Zsanitizer=address`), while the host workspace stays on stable 1.97.0 (D15). So `fuzz/` is its own cargo workspace, outside the host's `members`, with its own `rust-toolchain.toml`:

- toolchain `nightly-2026-10-12` (rustc 1.101.0-nightly 080cc2714, 2026-10-11);
- `cargo-fuzz` 0.13.2, installed with `--locked`;
- one target, `pe_parse`: `parse`, `describe`, `map`, the export, import and TLS directories, and `relocate` to an input-derived base. It runs with `--debug-assertions`, so arithmetic overflow panics.

The CI job `fuzz` runs it for 10 minutes, seeded with the committed fixtures, and uploads any crashing input. The longer nightly run from plan §5 M1 is not set up yet.

`fuzz/` is tooling, not a host crate: `check-lints` doesn't cover it, and it doesn't use the workspace lint table. Changing the pin means updating `fuzz/rust-toolchain.toml` and this entry.

## D24. `libfuzzer-sys` dependency (M1)

`fuzz/` depends on `libfuzzer-sys = "=0.4.13"` (released 2026-06-04), which builds libFuzzer from source with the C++ compiler. It is a dependency of the fuzz workspace only. The host workspace still depends only on `goblin`, plus `goblin` as a dev-dependency of `loader`, where the fixture tests use it as an independent reader. `cargo-fuzz` is a tool, not a dependency. No other fuzzing crate (`arbitrary`, `afl`) is used: the parser takes raw bytes.

## D25. Core tier fully planned; `--strict` in CI (M1)

Plan §5.1 made planning every core-tier function part of M1. The new `api/scope.txt` rules are **appended after** the existing ones, and since the first match wins, no function that already had a target changed (checked by diffing `--list '*'` before and after). In three layers:

1. **Milestone rules** for what M3 to M8 need: memory and string helpers (M3); paths, PEB lock, pointer encoding, version and system info, delay-load helpers, volume queries (M4); SLists, resources, barriers (M6); context, XState, frame walking (M7); NLS and locale (M8).
2. **`wontfix`** for plan §1 non-goals (APCs, overlapped I/O and completion ports, GUI callbacks, 16/32-bit, setting system state) and OS internals no console program reaches (UMS, enclaves, boot, drivers, power, TxF, WNF, telemetry, packaged apps, appcompat, tape).
3. **`later` rules by family**, written out explicitly: data structures (bitmaps, generic/AVL/hash tables), atoms, activation contexts, security, object namespace, timers and worker factories, child processes and fibers, debugging and profiling, hashes and compression, address and GUID strings, memory streams, registry helpers, system and SKU information, toolhelp and psapi, volumes and links, legacy `_l*`/LZ file APIs, computer names, thread-pool waits, error reporting, and the shlwapi/registry/perf functions kernelbase hosts for API sets. That covers 504 ntdll and 210 kernel32/kernelbase functions. The hosts of core-tier contracts that are not core-tier DLLs themselves (combase, coml2, shcore, ...) get `later` for all their exports, the style scope.txt already uses for later-tier DLLs. `--corpus` promotes anything a target program needs.

**No catch-all for core-tier DLLs.** A first draft ended ntdll and kernel32 with `plan ... * later`. That was rejected: a name added when the reference is regenerated would silently become `later` instead of failing `--strict`. With explicit families it fails CI until someone assigns it (checked by adding a fake ntdll export). Writing the families out also caught five functions the catch-all had misfiled as `later`: `NtdllDefWindowProc_A/W` (GUI), `RtlRemoteCall` (another thread's context) and `ReplacePartitionUnit`/`RequestDeviceWakeup` (hardware) are `wontfix`.

**Overlapped-I/O functions that corpus programs import are `later`, not `wontfix`.** Overlapped I/O is a non-goal: it would make the broker keep guest buffer and `IO_STATUS_BLOCK` addresses across calls, against plan §4.3. But corpus programs statically import some of the group:

- fd and sqlite3 import `GetOverlappedResult`, and fd imports `CancelIo`;
- gojq imports `CreateIoCompletionPort`, `GetQueuedCompletionStatusEx` and `PostQueuedCompletionStatus`, because Go's runtime poller is built on a completion port.

These, plus `GetQueuedCompletionStatus` and the ntdll `Nt*IoCompletion*` calls under them, are `later`. A completion port with no files attached is just a broker-side queue with post and wait, like an M6 event, and keeps no guest pointers across calls. If the M8 corpus run shows gojq reaching it, adding one is a plan change to discuss first.

The rest of the group stays `wontfix`: APCs (`QueueUserAPC*`, which would mean injecting code into guest threads), `CancelIoEx`, `CancelSynchronousIo`, `BindIoCompletionCallback`, wait completion packets and I/O rings. No corpus program imports any of them.

Result: 0 unplanned in the core tier. `cargo xtask ci` runs `api-status --strict`.

## D26. The guest address range (M2)

Every guest mapping lies in `[0x1_0000, 0x4000_0000_0000)`, the low 64 TiB (`nt_types::layout::GUEST_START`/`GUEST_END`). Nothing is reserved up front. Each mapping is made with `MAP_FIXED_NOREPLACE` when it is needed.

At startup the runtime claims the range (`sys::mm::claim_guest_range`). It reads `/proc/self/maps` and fails with the conflicting mapping's address and name if any host mapping intersects the range. Linux places the host's mappings far above it on a 47-bit address space: the PIE executable at about `0x5555_xxxx_xxxx`, and the libraries, heap arenas and thread stacks at `0x7Fxx_xxxx_xxxx`. After the claim, `sys::mm` operates only inside the range (`EINVAL` outside it, `EPERM` before a claim). Host stacks are checked to lie outside it.

**Rejected.** Reserving the whole range with `PROT_NONE` at startup. Every guest mapping would then need `MAP_FIXED` over our own reservation. That is allowed, but it gives up the kernel's "is this free?" answer that `MAP_FIXED_NOREPLACE` provides, and it charges 64 TiB of `RLIMIT_AS` before M9 sets limits.

## D27. Guest DLL preferred bases move to `0x3FF8_xxxx_xxxx` (M2)

The bases were `0x7FF8_xxxx_xxxx`, as on Windows. On Linux that is where host mappings live, outside the guest range (D26), so every guest DLL would have been relocated. They move to `0x3FF8_0000_0000` (ntdll), `0x3FF8_0100_0000` (kernelbase), `0x3FF8_0200_0000` (kernel32), `0x3FF8_0300_0000` (ucrtbase, M8) and `0x3FF8_0400_0000` (vcruntime140, M8), just below the end of the range.

This is an ABI change. `docs/abi.md` and each DLL's `build.rs` are updated, and the DLLs were rebuilt and passed `cargo xtask check-guest-binaries`. The loader tests' mock bases follow the new values.

## D28. Process structures: the loader builds, the runtime maps, `sys` enters (M2)

- `loader::process` builds the bytes of the PEB, the TEB, `RTL_USER_PROCESS_PARAMETERS`, the environment block and `KUSER_SHARED_DATA`. These are pure functions of values and the target address, laid out with `nt_types::layout`, and are unit-tested.
- `runtime::process` allocates guest memory through the VA manager, asks the loader for the bytes at that address and writes them.
- `sys` sets GS and enters the guest.

Dependencies go `runtime -> loader` only. The loader knows nothing about memory. The order is: the fixed pages, then the image, so it gets its preferred base, then the stack, the environment, the process parameters, the PEB and the TEB.

## D29. No static TLS in M2 (M2)

`ThreadLocalStoragePointer` is NULL. An image with a TLS directory is refused before anything is mapped, with "the image has a TLS directory: static TLS arrives in M4". Host unit tests cover both: `loader::process` tests and `runtime::process` tests.

## D30. The `freestanding` guest-program level (M2)

`// level: freestanding` builds with `-nostdlib -e entry -Wl,--subsystem,console` and no libraries. The image has no imports, because M2 loads no DLLs. Such a program reports through its exit code. The M2 programs return a bitmask of failed checks (0 = all pass) or crash on purpose. Plan §3.2 lists the level.

## D31. Structure offsets checked against phnt; `KUSER_SHARED_DATA` contents (M2)

The TEB, PEB and `RTL_USER_PROCESS_PARAMETERS` offsets in `nt_types::layout` were checked against phnt (commit `53fbbdc`, 2026-03-25). Their structure definitions were compiled with llvm-mingw and `offsetof` printed under Wine. All plan §7 offsets match. The `KUSER_SHARED_DATA` offsets match phnt's own `static_assert`s.

phnt describes the newest Windows, so its sizes are larger than 10.0.19045's. The allocations use 10.0.19045 sizes rounded up to pages: the TEB is 0x1838 bytes (2 pages), the PEB 0x7C8 (1 page), and the process parameters structure 0x440 (up to `DefaultThreadpoolThreadMaximum`).

`KUSER_SHARED_DATA` holds the static fields only:
- `NtMajorVersion`/`NtMinorVersion`/`NtBuildNumber` 10.0.19045;
- `NtProductType` 1 (workstation) with `ProductTypeIsValid`;
- `NativeProcessorArchitecture` 9 (AMD64);
- `ImageNumberLow`/`High` 0x8664;
- `NtSystemRoot` `C:\Windows`.

The time fields stay zero until time is implemented (M4), and the page is read-only.

## D32. The gate page's entry slot holds 0 until M3 (M2)

The gate page at `0x7FFD0000` is mapped read-only in M2. The gate trampoline is M3 work (plan §4.2), so its first 8 bytes are 0, and a guest that calls through it faults with `0xC0000005`. That fails closed. M3 writes `sys::gate_entry` there. The 256 KiB host gate stack is still allocated with the thread, as plan M2 asks (`runtime::Thread`).

## D33. M2 refuses images it cannot run (M2)

M2 maps only the executable. No DLL loads before ntdll (M3) and kernel32 (M4). The loader therefore refuses these images before mapping anything, each with an explicit `LoadError`:
- an image with static imports (`ImportsUnsupported`, naming the first DLL);
- a DLL;
- a managed (.NET) image (plan §1);
- an image with static TLS (D29).

A refusal makes `minwine` exit with 1 and print "minwine: <exe>: <reason>".

## D34. Conformance runner; the oracle disables winedbg (M2)

`cargo xtask conformance [case...]` runs each case under `minwine run --unsandboxed` from a fresh working directory and compares the result with the oracle's goldens. It runs in the CI guest job after `guest-progs`.

- `case.txt` gains a required `since = M<n>` key. Cases whose milestone is above `conformance::IMPLEMENTED` (2) are listed as skipped. `hello` is `since = M4`.
- `exit`, `stdout` and `stderr` are compared, or the subset named by an optional `compare` key. Lines minwine writes to stderr itself (`minwine: ...`) are dropped first. A `work/` golden tree must match the working directory.

**winedbg.** On an unhandled exception Wine starts `winedbg --auto`. It writes registers, host library addresses and the host kernel version to stdout, and that must not end up in goldens (as in D17). Deleting the `AeDebug` `Debugger` value doesn't help, because Wine falls back to winedbg. The oracle therefore sets `WINEDLLOVERRIDES=...;winedbg.exe=d`. hello's goldens are unchanged by this.

**Wine and Windows differ here.** Wine also prints "wine: Unhandled page fault on read access to ... (thread NNNN), starting debugger..." to stderr. Windows prints nothing, and the thread id depends on the order cases run in. Following Windows, `null_deref` compares `exit` and `stdout` only. The exit code matches: 5, the low byte of `0xC0000005`, since Unix statuses keep 8 bits.

## D35. Safe `sys` primitives and the entry trust contract (M2)

Host crates other than `sys` cannot write `unsafe`, so `sys` offers safe functions whose soundness rests on the guest range (D26):

- **`sys::mm`** (`map_fixed_noreplace`, `protect`, `decommit`, `unmap`) acts only inside the claimed range. No Rust object lives there: the claim found no host mapping in it, every guest mapping is `MAP_FIXED_NOREPLACE`, and host allocations are `mmap(NULL)`, which the kernel places far above it. `sys::mm` refuses W+X too.
- **Guest memory is written with `process_vm_writev` on our own pid** (`runtime::LinuxHost`). It is already safe, and a write the protection forbids is an error, not a fault.
- **`sys::entry::call_entry` is `unsafe`.** Its documented trust contract: the entry is executable guest code in the range; the stack top is 16-byte aligned, committed and writable, and in the range; and the guest honours the Win64 ABI (preserves RBX, RBP, RDI, RSI, R12 to R15 and RSP, and returns). `sys::entry::enter_guest` checks the address clauses and calls it. A bad mapping faults in the guest, and the stopgap reports it. The ABI clause cannot be checked: a guest that breaks it can corrupt the process, which plan §2 principle 1 accepts.
- **The call itself** (`minwine_call_entry`, `global_asm!`) keeps the host RSP in R12, switches to the guest stack, leaves 32 bytes of shadow space with RSP 16-byte aligned before the `call`, and passes the PEB in RCX, as Windows' `BaseThreadInitThunk` passes it to a process's start address. The return value in EAX is the exit code.
- **GS** is set with `arch_prctl(ARCH_SET_GS)` (`sys::thread::set_gs_base`). glibc and Rust use FS on x86-64, never GS.

## D36. VA manager semantics, stacks (M2)

- **Granularity.** Reservations start on 64 KiB boundaries and are page-rounded. The rest of the last granule cannot be reserved by anything else, as on Windows. An address passed to `reserve` is rounded down to 64 KiB, as `NtAllocateVirtualMemory` does. Without an address, placement is first fit from the bottom of the range. A candidate the host has already mapped (`EEXIST`) is skipped, at most 1024 times.
- **States.** Pages are reserved (host `PROT_NONE`) or committed with a `Protect`. Decommit is `PROT_NONE` plus `MADV_DONTNEED`, so the pages read as zero when committed again. Release unmaps the whole reservation and must be given its base. Queries report `MEMORY_BASIC_INFORMATION` fields, including free ranges up to the next reservation.
- **Protections.** `Protect` has no W+X value. `PAGE_EXECUTE_READWRITE` and `PAGE_EXECUTE_WRITECOPY` are refused (`STATUS_INVALID_PAGE_PROTECTION` from M3). So are `PAGE_GUARD`, `PAGE_NOCACHE` and `PAGE_WRITECOMBINE`, which are not emulated. Committing pages that are already committed applies the new protection; M3 should check this against the oracle. Image regions report `PAGE_EXECUTE_WRITECOPY` as their allocation protection, and writable sections report `PAGE_WRITECOPY`, as Windows does. Both are only reported values: the host mapping is never W+X.
- **Images.** An image is reserved at its preferred base, or anywhere with `pe::relocate` if that base is taken or outside the range. It is committed read-write, written, and then each run of pages gets its final protection: headers and gaps read-only, sections per their characteristics.
- **Guest stack.** The reservation is `SizeOfStackReserve` rounded up to 64 KiB, with a minimum of 64 KiB and a maximum of 1 GiB (refused above that). The lowest page stays reserved (`PROT_NONE`) as the guard page, and everything above it is committed read-write. `StackBase` is the reservation's end, `StackLimit` its base plus a page, and `DeallocationStack` its base. Windows marks a guard page `PAGE_GUARD`, which M7 can emulate when stack growth matters.
- **Host stacks** (`sys::mm::HostStack`) are `mmap(NULL)` with a `PROT_NONE` guard page below: 256 KiB for the gate, 64 KiB for the signal stack.

## D37. Process environment details (M2)

These fill in what plan §4.4 leaves open:

- **Image path.** `C:\app\<file name>`. The file name must be a valid Windows file name: no `<>:"/\|?*` or control characters, no trailing dot or space, at most 255 characters.
- **Command line.** argv[0] is the image path, quoted only if it contains a space or tab. CommandLineToArgvW reads argv[0] without escapes, and the path cannot contain a quote. The other arguments are quoted with the documented backslash rules, and a test parser checks the round trip. At most 32766 characters.
- **Environment.** `COMPUTERNAME=MINWINE`, `OS=Windows_NT`, `PATH=C:\Windows\System32;C:\Windows`, `PATHEXT=.COM;.EXE;.BAT;.CMD`, `PROCESSOR_ARCHITECTURE=AMD64`, `SystemDrive=C:`, `SystemRoot=C:\Windows`, `windir=C:\Windows`, `TEMP`/`TMP`/`USERPROFILE=C:\work` (the only writable directory), `USERDOMAIN=MINWINE`, `USERNAME=minwine` and `NUMBER_OF_PROCESSORS`, plus `--env K=V`.
  - `NUMBER_OF_PROCESSORS` is the same count as `PEB.NumberOfProcessors` (the host's available parallelism), as on Windows, where the two never disagree. Programs size thread pools from either one. `--env` may still override it.
  - A later name replaces an earlier one case-insensitively, keeping the first spelling.
  - The block is sorted by uppercased name.
  - Names must not be empty or contain `=` or NUL, and the block is at most 1 MiB.
- **Process parameters.** Normalized, with the strings after the structure. The current directory `C:\work\` sits in a 260-character buffer so it can change in place. `WindowTitle` is the image path. `DllPath`, `DesktopInfo`, `ShellInfo` and `RuntimeData` are empty. `ConsoleHandle` is NULL until a console object exists. The std handles are the placeholders 4, 8 and 12 (`docs/abi.md`), and the current directory handle is NULL until M3.
- **PEB.** `ImageBaseAddress`, `ProcessParameters`, the version (10.0.19045, `OSPlatformId` 2), `ImageSubsystem` and `NumberOfProcessors` (the host's available parallelism). `Ldr` (M4) and `ProcessHeap` (M3) are NULL.
- **Client ids.** `ClientId` holds synthetic, Windows-style ids, never host pids or tids. As on Windows, processes and threads share one id namespace: multiples of 4, never 0 (Idle) or 4 (System). In M2 the process is 8 and the main thread 12 (`runtime::process::PROCESS_ID`, `MAIN_THREAD_ID`). M3's broker takes over assigning them, so `GetCurrentProcessId` (from the TEB) and `NtQueryInformationProcess` (from the broker) agree by construction. The host pid and tid stay internal (`CallCtx`). They would tell untrusted code about the host, and from M9 they are meaningless inside the pid namespace. Fixed ids also keep goldens stable.

## D38. Fault-handling stopgap (M2, until M7)

`sys::signals::install_fault_handlers` gives the guest thread a 64 KiB alternate stack and installs SA_SIGINFO | SA_ONSTACK handlers for SIGSEGV, SIGBUS, SIGILL and SIGFPE.

The handler is async-signal-safe. It formats into a stack buffer, `write(2)`s "minwine: unhandled SIGSEGV at rip=0x..., fault address 0x...; exiting with 0xC0000005" and calls `_exit` with `0xC0000005` (SIGSEGV, SIGBUS), `0xC000001D` (SIGILL) or `0xC0000094` (SIGFPE). The process's exit status is the low byte of that code (5, 0x1D, 0x94), the same as under Wine.

A host-side fault in the guest process is reported the same way, since the stopgap cannot tell the two apart. M7 replaces this with exception dispatch.
