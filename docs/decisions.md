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

*Superseded for the host minimum from M9 by D216 (2026-11-07). This text is kept as history.*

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

Superseded in M4 by D55: TLS directories are loaded, and only a malformed one is refused.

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

## D39. The gate (M3)

As decided for M3: the gate page's entry slot holds the address of `sys::gate::gate_entry` (it held 0 in M2, D32). The details:

- **`gate_entry` is a naked `extern "win64"` function**, written in `naked_asm!`. A Rust function body would run its prologue on the guest stack, and plan §4.2 rules that out.
- **The host gate stack** is the 256 KiB `HostStack` of `runtime::Thread`. Its top is kept in a thread-local slot defined in `global_asm!` and read FS-relative (`@GOTTPOFF`). The guest cannot see it, unlike a TEB field. The slot is cleared while a call is in progress, so a nested gate call fails with `STATUS_INTERNAL_ERROR` instead of reusing the stack. A thread with no gate gets the same status.
- On the host stack the gate saves RDI, RSI and XMM6 to XMM15, which Win64 preserves and SysV does not, and calls the dispatcher. A unit test checks that they survive and that the dispatcher runs outside the guest range.
- **The dispatcher runs inside `catch_unwind`.** A panic is logged and becomes an exit with `STATUS_INTERNAL_ERROR`. Control never returns to guest code, and unwinding never reaches guest frames.
- **Exit path.** When the dispatcher answers "exit" (`NtTerminateProcess`, or a panic), the gate jumps to `minwine_exit_to_entry`. That restores RSP from a second thread-local slot, the frame of `sys::entry::minwine_call_entry`, and returns from it with the exit code and bit 32 set. `enter_guest` then returns `GuestReturn::Exited(code)`, and `runtime::run` returns normally, so destructors run (the CLI removes the temporary `C:\work`). Only guest frames are abandoned; no Rust frame lies between the entry and the gate.
- `call_entry` now passes three arguments (RCX, RDX, R8) for `DllMain` (D46). Its entry-frame slot saves the previous value, so calls can nest when M4 calls `DllMain` from inside a gate call.

**Rejected.** Calling `std::process::exit` from inside the gate, which skips cleanup and cannot serve M6's thread exits. Storing the host stack in the TEB, which is guest-writable and guest-visible.

## D40. Client ids and process setup in the broker (M3)

As decided for M3, client ids move to the broker (completing D37). `Broker::new` allocates them from one namespace, multiples of 4 starting at 8, never host pids or tids: the process is 8 and the main thread 12, the TEB values of M2. `NtQueryInformationProcess(ProcessBasicInformation)` reports the same `UniqueProcessId` (checked by `ntdll_io`: "pid matches teb").

**Setup interface.** Before guest code runs, the runtime reads the ids and records the PEB address (for `PebBaseAddress`) through `InProcessGateway::setup`. No `RawCall` reaches it. In phase 2 the same data travels over the setup channel.

**Handles in `RTL_USER_PROCESS_PARAMETERS`**, as decided:

- The std handles 4, 8 and 12 are the broker's, created first.
- The current-directory handle, NULL in M2, is a real broker handle for `C:\work`. The runtime opens it with an ordinary `NtOpenFile` (`FILE_TRAVERSE | SYNCHRONIZE`, directory, synchronous), as `RtlSetCurrentDirectory_U` does. It is handle 16.

## D41. The oracle runs programs with minwine's environment (M3)

This is the D37 addendum decided for M3, done before any file I/O golden was recorded. Wine passes the whole host environment to a program, and sets `TEMP`, `TMP` and `USERPROFILE` to its own profile directories. `cargo xtask oracle` now starts each program through a launcher, `xtask/src/oracle_launch.c`, built with the pinned llvm-mingw:

- xtask passes `loader::process::environment(nproc, &[])`, the same block minwine builds, as `MINWINE_ENV_<NNN>_<NAME>` Unix variables. NNN keeps the order, which does not survive Wine.
- The launcher calls `CreateProcessW` with exactly that block (`CREATE_UNICODE_ENVIRONMENT`), `C:\work` as the current directory and the std handles inherited. It exits with the child's exit code.

So `TEMP`, `TMP` and `USERPROFILE` are `C:\work` under both. Wine still appends its internal `WINE*` variables and forces `SystemRoot=C:\windows`, `SystemDrive` and `PROCESSOR_ARCHITECTURE`, so goldens must not print those or the whole block.

All cases were re-recorded. The goldens are unchanged, except `null_deref/expected/stderr`, whose Wine thread id moved; that file is not compared (D34), so the old one was kept.

## D42. The virtual-memory calls (M3)

`Nt{Allocate,Free,Protect,Query}VirtualMemory` are `Local` calls on the VA manager (`runtime::local`). Where Windows documents nothing, the status values were taken from the oracle, measured with throwaway ntdll-only programs during M3:

| situation | status |
|---|---|
| commit in free memory, or running past the reservation | `STATUS_NOT_MAPPED_VIEW` |
| protect free memory or past the reservation, free or decommit an image view | `STATUS_INVALID_PARAMETER` |
| protect reserved pages | `STATUS_NOT_COMMITTED` |
| release not at the base / of free memory | `STATUS_FREE_VM_NOT_AT_BASE` / `STATUS_MEMORY_NOT_ALLOCATED` |
| `ZeroBits` 22 to 31 | `STATUS_INVALID_PARAMETER_3` |
| `PAGE_WRITECOPY` on private memory, protection 0 | `STATUS_INVALID_PAGE_PROTECTION` |
| a process handle other than -1 | `STATUS_INVALID_HANDLE` |

Other rules:

- **Committing committed pages with a different protection** applies the new protection. The oracle agrees, and Windows documents only that the call does not fail, so D36 stands and `Vm::commit` is unchanged (the decided check).
- **Partial `MEM_RELEASE`** works under the oracle and splits the reservation, so `Vm::release_range` splits too. The upper piece becomes its own allocation, with its first page as `AllocationBase`.
- `NtProtectVirtualMemory` with size 0 protects one page.
- `MEM_RESET` and `MEM_RESET_UNDO` are accepted alone on committed pages, as no-ops (keeping the contents is a valid way to discard them). Combined with other flags they are `STATUS_INVALID_PARAMETER`, as Windows documents (Wine accepts the combination). `MEM_WRITE_WATCH`, `MEM_PHYSICAL` and `MEM_LARGE_PAGES` are `STATUS_NOT_SUPPORTED`.
- `ZeroBits` 1 to 21 limits the address to `2^(32-ZeroBits)-1`, and 32 or more is a mask, as under the oracle. Placement is bottom-up first fit, so a limit fails only when nothing fits below it.
- **Queries.** Below the guest range the answer is free and `PAGE_NOACCESS` up to `0x10000`, as Windows reports the first 64 KiB. At or above `GUEST_END` it is `STATUS_INVALID_PARAMETER`. `SystemBasicInformation` reports `GUEST_END - 1` as `MaximumUserModeAddress`, so the two agree. Classes 1 to 15 are `STATUS_NOT_IMPLEMENTED`, larger ones `STATUS_INVALID_INFO_CLASS`.
- **Known differences from Wine.** `PAGE_EXECUTE_READWRITE` and `PAGE_EXECUTE_WRITECOPY` are refused (plan §8). `PAGE_GUARD`, `PAGE_NOCACHE` and `PAGE_WRITECOMBINE` are refused too (D36), where Wine accepts `PAGE_GUARD`. Neither case is in a golden; unit tests cover them.

## D43. Phase-1 guest memory follows the VA manager (M3)

As decided, the production `ProcessVmMemory` (own pid) is restricted to the VA manager's regions, so a guest pointer into host memory fails like an unmapped one (plan §4.3). The regions change as the guest allocates, so `guest_mem::GuestRegions` is consulted on every access. `runtime::VmRegions` implements it with `Vm::contains_range`, which may cross adjacent reservations, as a real buffer can.

**Locking.** The VA manager is behind a mutex that the region check takes. Runtime code never holds it across a broker call: local calls drop it before copy-out, and the module loader takes it only around mapping.

## D44. The virtual file system (M3)

Plan §4.4 in detail (`broker::vfs`, `sys::fs`):

- **Namespace.** `\??\C:\Windows\System32\` is a read-only view of the `--system32` directory, `\??\C:\app\` of the exe's directory, and `\??\C:\work\` is read-write. `\DosDevices\` and `\GLOBAL??\` are accepted spellings of `\??\`. `\??\NUL` and `\Device\Null` are a null device. `\??\CON`, `CONIN$` and `CONOUT$` are `STATUS_NOT_SUPPORTED` until a console object exists (M4). Everything else, including `C:\` and `C:\Windows`, is `STATUS_OBJECT_PATH_NOT_FOUND`.
- **Normalization**, before policy and without touching the host:
  - `.`, `..`, empty components, control characters and `<>:"/\|?*` are `STATUS_OBJECT_NAME_INVALID`, as NTFS refuses them. So are components over 255 units and unpaired surrogates.
  - A colon (an alternate data stream) is refused as plan §4.4 says. Windows and the oracle answer `STATUS_OBJECT_NAME_NOT_FOUND` for a stream of a missing file. That case is kept out of goldens and covered by unit tests.
  - A trailing backslash requires a directory.
  - A relative name needs a directory handle as `RootDirectory`. A file handle there is `STATUS_NOT_A_DIRECTORY`, and other objects `STATUS_OBJECT_TYPE_MISMATCH`. A name that is not absolute and has no root is `STATUS_OBJECT_PATH_SYNTAX_BAD`.
- **Host resolution.**
  - The path is walked one component at a time from the root's directory fd, each step an `openat2` with `RESOLVE_BENEATH | RESOLVE_NO_SYMLINKS | RESOLVE_NO_MAGICLINKS` (`sys::fs::open_beneath`, which always sets them). No host path string is built.
  - Names match the exact spelling first, then the smallest case-insensitive match (Unicode simple uppercase). A created file keeps the guest's spelling.
  - A symlink anywhere, or an escape, is `STATUS_ACCESS_DENIED`.
  - Files are probed with `O_NONBLOCK`, so a planted FIFO cannot block the broker. Anything that is not a regular file or a directory is `STATUS_ACCESS_DENIED`.
  - Directories are created with `mkdirat` of one validated component.
- **Opens.**
  - Generic rights are mapped. `MAXIMUM_ALLOWED` grants `FILE_ALL_ACCESS` in `C:\work` and read and execute elsewhere. Rights that modify anything are `STATUS_ACCESS_DENIED` under the read-only roots.
  - Only synchronous I/O, as the plan says: no `FILE_SYNCHRONOUS_IO_*` flag is `STATUS_NOT_SUPPORTED`. A synchronous open without `SYNCHRONIZE` is `STATUS_INVALID_PARAMETER`, as on Windows.
  - Delete-on-close, open-by-id and EAs are `STATUS_NOT_SUPPORTED`. `ACCESS_SYSTEM_SECURITY` is `STATUS_PRIVILEGE_NOT_HELD`.
  - Share modes are validated but not enforced (one process).
  - The six dispositions and their `IO_STATUS_BLOCK.Information` values follow Windows.

M4 changed three points: the console names fail as without a console (D57), delete-on-close is supported (D58), and a missing name directly in `C:\` or `C:\Windows\` is `STATUS_OBJECT_NAME_NOT_FOUND` (D58).

## D45. File I/O, information classes and copy-out (M3)

- **Positions.** Every file is synchronous, so each handle has a file pointer kept in the broker. Reads and writes are positional on the host fd.
  - An explicit offset also moves the pointer.
  - `FILE_WRITE_TO_END_OF_FILE` and `FILE_USE_FILE_POINTER_POSITION` are honoured, and a handle with only `FILE_APPEND_DATA` always writes at the end.
  - A read at the end returns `STATUS_END_OF_FILE` and writes the `IO_STATUS_BLOCK` (status, 0), as the oracle does.
  - stdin at EOF is `STATUS_END_OF_FILE`.
- **Bounds.** A write larger than `max_io_len` (64 MiB) is refused. A larger read is shortened, since reads may return less. `NtSetInformationFile` copies in at most 64 KiB.
- **Output pointers** are checked at decode for NULL (`STATUS_ACCESS_VIOLATION`) and alignment (`STATUS_DATATYPE_MISALIGNMENT`), as Windows probes them: 8 bytes for `IO_STATUS_BLOCK`, handles, and in/out `PVOID`/`SIZE_T`; 4 for `ULONG` return lengths; per class for information buffers.
- **Copy-out.** Whether an output is writable is only known at copy-out, so a read into an unwritable buffer has consumed its data before the guest gets `STATUS_ACCESS_VIOLATION`; Windows would fail before reading. A handle that cannot be delivered is closed again (`Completion::orphan`), so nothing leaks.
- **`NtClose`** of a pseudo-handle succeeds, as under the oracle. NULL and unknown values are `STATUS_INVALID_HANDLE`.
- **Information classes.**
  - Files: `FileStandardInformation` (5) and `FilePositionInformation` (14), and for set, position only. Other classes 1 to 75 are `STATUS_NOT_IMPLEMENTED`, others `STATUS_INVALID_INFO_CLASS`. Std streams and devices answer no class yet (`STATUS_NOT_IMPLEMENTED`).
  - `ProcessBasicInformation`: `ExitStatus` `STATUS_PENDING`, the PEB, an affinity mask of the processor count, priority 8, and parent id 0, since no parent is visible.
  - `SystemBasicInformation`: 4 KiB pages, 64 KiB granularity, the guest range as user addresses, timer resolution 156250, and 8 GiB of physical memory (`SystemInfo::DEFAULT_PHYSICAL_PAGES`). M9 ties that to the sandbox's memory limit instead of exposing the host's.
  - For both query calls, classes below 0x100 are `STATUS_NOT_IMPLEMENTED`; the exact length is required (`STATUS_INFO_LENGTH_MISMATCH`).

M4 added the classes kernelbase needs, std streams and devices included (D58).

## D46. Loading DLLs in M3

**ntdll is always loaded**, first. Then the exe, whose static imports bind against DLLs loaded from `C:\Windows\System32` (`runtime::modules`, over `loader::ModuleTable`). This replaces D33's refusal of images with imports. DLLs next to the exe, `DllMain` and static TLS still wait for M4 (`check_image` refuses TLS). API set names map through the schema, and forwarders to a DLL that is not loaded load it. A load is all or nothing: a failure releases every image it mapped. At most 256 modules.

**Image bytes come from the broker.** The runtime reads the exe (`C:\app\<name>`) and every DLL with ordinary `NtOpenFile`/`NtReadFile` calls through the gateway, with arguments in a scratch region of guest memory (`runtime::client`). The runtime never opens a host file itself, as plan M5 requires, and policy applies.

**The `Ldr*` calls** are `Local` calls answered from the module table. `LdrLoadDll` accepts a bare name or a path in `C:\Windows\System32` and calls no `DllMain` until M4, so it is `partial`. Our DLLs' entry points do nothing yet apart from ntdll's.

**ntdll's process initialization.** Before the exe's entry point, the runtime calls ntdll's entry point with `DLL_PROCESS_ATTACH` (`DllMain(base, 1, peb)`). It creates the process heap and stores it in `PEB.ProcessHeap`; FALSE stops the start. To give ntdll its own entry point, `DllMainCRTStartup` moved from `guest-common`'s intrinsics into a `dll_entry!` macro that each DLL invokes. It is still `global_asm!`, so not exported (D11), and with an argument it jumps to a Rust function.

**M4** completes the loader (D55): DLLs next to the exe, `DllMain`, static TLS and `LdrLoadDll` without the M3 limits.

**Where System32 is.** The CLI's `--system32 DIR` defaults to `../guest/system32` next to the binary, the output of `cargo xtask guest-dlls`. Host CI has no llvm-mingw, so the CLI tests run against `tests/fixtures/ntdll_min.dll`, an ntdll whose entry returns TRUE, plus a hand-assembled guest that calls the broker through the gate.

## D47. `Ldr*` and `NtOpenFile` in the syscall table (M3)

`NtOpenFile` (14, Broker) is `NtCreateFile` with `FILE_OPEN`. `LdrLoadDll` (15), `LdrGetDllHandle` (16) and `LdrGetProcedureAddress` (17) are `Local`. The plan makes them local calls into the loader, and the dispatcher routes by the table, so they take numbers like any other call. They are not syscalls on Windows: `api-status --check` requires an `Ldr*` entry to be `Local` and an ntdll export in the reference, instead of a 10.0.19045 syscall.

## D48. ntdll v0 (M3)

**Scope.** 115 functions plus 14 `Zw*` aliases:

- the 14 syscall stubs and the 3 `Ldr*` stubs;
- memory helpers;
- `STRING`/`UNICODE_STRING` functions;
- ANSI and UTF-8 conversions;
- integer conversions;
- errors and last-error/last-status;
- heaps and critical sections.

Every M3 target not implemented was moved explicitly (the block at the top of the M3 rules in `api/scope.txt`): file and memory calls M3 does not need to M4, `Rtlp*CriticalSection` waits to M6, `RtlCopyMappedMemory` (it catches faults) to M7, the OEM code page to M8, and the rest to `later` or `wontfix`. Functions that cover only part of their Windows surface in M3 are `partial` in `api/status.txt`, with what is missing.

**The `rtl` crate.** The logic is in `crates/rtl`, which is `no_std` with no `unsafe`, shared with the guest workspace as `nt-types` is, and unit-tested on the host. ntdll wraps it with guest-pointer access confined to its `ptr.rs`. UTF-16 input is read through iterators, because guest buffers may be unaligned.

**Behaviour, checked under the oracle (`ntdll_rtl`):**

- **ANSI code page.** The ANSI code page is 1252, as under the oracle (`RtlUnicodeToMultiByteN` maps U+20AC to 0x80). Best-fit mappings and the OEM code page come with NLS in M8.
- **Case.** Case mapping is the Unicode simple mapping on single UTF-16 units. `RtlUpperChar`, and so `RtlUpperString` and case-insensitive `RtlCompareString`, change only `a` to `z`. That was a first guess corrected by the oracle; Wine's tests assert it against Windows.
- **Errors.** `RtlNtStatusToDosError` was compared entry by entry. The oracle corrected three entries (`STATUS_TIMEOUT` 1460, `STATUS_OBJECT_NAME_EXISTS` 698, `STATUS_NO_SUCH_DEVICE` 433). Customer statuses (bit 29) pass through unchanged, `FACILITY_WIN32` statuses give their low word, and unknown ones give `ERROR_MR_MID_NOT_FOUND`.
- **UTF-8.** Invalid input becomes U+FFFD with `STATUS_SOME_NOT_MAPPED`. A short buffer gets the whole characters that fit and `STATUS_BUFFER_TOO_SMALL`.

**Heap** (`rtl::heap`):

- Segregated size classes with 16-byte headers and 16-byte aligned blocks: multiples of 16 up to 1 KiB, then four classes per power of two up to 512 KiB.
- 4 MiB segments, committed 64 KiB at a time. Larger blocks get their own reservation.
- Free lists per class, with no coalescing.
- A bad or freed pointer makes `RtlFreeHeap` return FALSE instead of corrupting anything, and `RtlSizeHeap` `(SIZE_T)-1`.
- Heaps in caller-supplied memory are refused, and so is `HEAP_CREATE_ENABLE_EXECUTE` (W+X).
- The process's heaps are listed in a fixed table of 64 for `RtlGetProcessHeaps`.
- Nothing is serialized until M6 adds threads.

**Critical sections** use the classic layout: `LockCount` is -1 when free, then `OwningThread` and `RecursionCount`. With one thread a contended `Enter` can only mean corruption, so it terminates with `STATUS_NOT_IMPLEMENTED` instead of hanging. M6 adds waiting.

**`Zw*` aliases** are `ZwX = NtX` lines in `exports.def`. `guest-build` emits them as `.drectve` `-export:` directives, like forwarders (D12).

## D49. Self-checking cases for what the oracle lacks (M3)

Wine 11.20 does not export `RtlInitStringEx`, `RtlInitUTF8String(Ex)`, `RtlFreeUTF8String`, `RtlUTF8StringToUnicodeString`, `RtlUnicodeStringToUTF8String`, `RtlIsZeroMemory`, `RtlValidateUnicodeString` or `RtlGetCriticalSectionRecursionCount`. It also ignores `RtlFindCharInUnicodeString`'s documented case-insensitive flag. So no golden can be recorded for them.

A conformance case may say `oracle = no`. Its program checks its own results against the documented Windows behaviour, prints `FAIL <check>` for each failure, and exits with the number of failures. `cargo xtask oracle` skips it, and `cargo xtask conformance` requires exit 0. That is an assertion-based test, not a hand-written golden, so the rule that goldens come only from the oracle stands. `ntdll_selfcheck` is the first such case.

## D50. The `minwine run` work directory (M3)

`C:\work` is a fresh directory under the host's temp dir, removed when `run` returns. `--keep` keeps it and prints its path. `--work-dir DIR` uses an existing directory and never removes it; `cargo xtask conformance` passes the directory it compares with the goldens. Until M7 replaces the fault stopgap (D38), a guest that faults exits from the signal handler, which leaves the temporary directory behind.

## D51. The decoder fuzz target (M3)

`fuzz/fuzz_targets/nt_decode.rs` runs both decoders (`nt_abi::decode` and `nt_abi::local::decode`) on a `RawCall` built from the input, against mock memory with two input-filled regions: one low, one ending at the top of the address space. Arguments are mostly pointers into those regions, so `OBJECT_ATTRIBUTES`, `UNICODE_STRING` and the in/out pointers are parsed. Most calls are real numbers with the right argc, the rest anything. Copy-out runs on replies built from the decoded output pointers. Like `pe_parse`, it runs with `--debug-assertions`, and the CI fuzz job runs it for 10 minutes.

## D52. Guest calls from inside a gate call (M4)

`DllMain`, TLS callbacks and FLS callbacks are guest code that the runtime calls while it handles a gate call (`LdrLoadDll`, `LdrUnloadDll`, `LdrShutdownProcess`, process start). D39's gate allowed nested `call_entry`; M4 uses it:

- `sys::gate::call_nested(entry, args)` runs `entry` on the guest stack, below the frame of the guest's own call (the guest `rsp` is passed to the dispatcher), and re-arms the gate's host-stack slot below the current host frame, so the callee can make gate calls of its own. The slot is restored on return.
- Depth is bounded by `MAX_NESTING` (16), and each level needs `NESTED_STACK_RESERVE` (48 KiB) of host stack left. Past either, the call fails instead of overflowing.
- A callee that exits the process (`ExitProcess` from `DllMain`) unwinds every level: the exit propagates as `GuestReturn::Exited`.
- Outside a gate call (process start), the runtime enters the guest as for the entry point. Both paths are behind the runtime's `GuestCaller` trait, so dispatcher tests use a mock.

## D53. The live `KUSER_SHARED_DATA` page and time (M4)

Answered by the user: the time fields are live now, not M6.

- The page is a `memfd` (`sys::mm::SharedPage`) mapped read-only into the guest at `0x7FFE0000` over the VA manager's reservation, and read-write in the host. A clock thread rewrites it every 15.625 ms (the Windows tick).
- `KSYSTEM_TIME` fields are written High2, Low, High1, as the kernel does, so a reader that compares High1 and High2 never sees a torn value.
- Interrupt time, the tick count (`TickCountMultiplier` 0x0FA00000) and the QPC count run from process start. System time is the host's `CLOCK_REALTIME`. The time zone is UTC only: the bias is 0 and local time is system time.
- QPC frequency is 10 MHz, the value Windows 10 reports on most hardware and the oracle's. `NtQueryPerformanceCounter` (24) and `NtQuerySystemTime` (23) are `Local` calls on the same clock.
- The processor-feature bits come from host CPUID detection, with FSGSBASE (22) and RDTSCP (32) reported absent: the guest cannot rely on them.
- The process cookie (`ProcessCookie`, used by `RtlEncodePointer`) is random per process.

## D54. Fail-closed thunks and synthesized modules (M4)

- A static import of a function a DLL does not export binds to a thunk: a 16-byte `mov ecx, id; jmp stub` in a runtime-owned region (64 KiB at a time, at most 65536 thunks), written while the page is read-write, then made read-execute. No page is ever writable and executable.
- The stub makes the `Local` call `MinwineFailClosedThunk` (22, a `Minwine*` name: it has no Windows counterpart, so `api-status --check` accepts it as `Local` and not exported). The runtime logs `minwine: <dll>!<name> is not implemented: terminating with STATUS_NOT_IMPLEMENTED` and terminates the process with that status.
- A missing statically imported DLL named in `docs/known-dlls.txt` (user32, gdi32 and the like) is synthesized: a header-only module with no exports, so every import from it is a thunk. `minwine` logs `<dll> is not available; its functions fail closed` once.
- `LdrLoadDll` and `LdrGetProcedureAddress` never produce either: a dynamic load of a missing DLL is `STATUS_DLL_NOT_FOUND`, and `GetProcAddress` of a missing function NULL with `ERROR_PROC_NOT_FOUND`, as programs test for.

## D55. The loader, complete for M4 (M4)

- **Search order.** A DLL named without a path, by a static import or `LdrLoadDll`, is looked for in `C:\app`, then `C:\Windows\System32`. API set hosts come from System32 only. `LoadLibraryEx`'s search flags select those two directories; there are no user directories (`AddDllDirectory` fails closed, `SetDllDirectory` takes only the default).
- **Initialization order.** Modules are initialized in dependency order (a post-order walk of the imports), each with its TLS callbacks and then `DllMain(base, DLL_PROCESS_ATTACH, reserved)`. `reserved` is the PEB for modules loaded with the process and NULL for dynamic loads; TLS callbacks always get NULL, as on Windows and under the oracle. The exe's TLS callbacks run after the DLLs, before its entry point.
- **Failure.** A `DllMain` that returns FALSE gets `DLL_PROCESS_DETACH` at once. At process start the process exits with `STATUS_DLL_INIT_FAILED`; a dynamic load is undone and fails with that status.
- **Static TLS.** Every module with a TLS directory gets an index and a block for the main thread in the array `ThreadLocalStoragePointer` points at, including DLLs loaded later (as Windows does since Vista). M6 adds the blocks of other threads. Supersedes D29.
- **PEB lists.** Each module has an `LDR_DATA_TABLE_ENTRY` in a runtime-owned region, linked into the load, memory and initialization order lists of `PEB.Ldr` with the flags Windows sets. The runtime's table stays the authority; the lists are written, never read back.
- **Reference counts.** Modules loaded with the process are pinned. A dynamic load counts one reference for the caller and one per importer; `LdrUnloadDll` of the last reference detaches and unloads the module and the dependencies only it held. `LdrAddRefDll` can pin.
- **Shutdown** (`LdrShutdownProcess`, from `RtlExitUserProcess` or when the entry point returns) runs once: `PEB_LDR_DATA.ShutdownInProgress` is set, the DLLs get `DLL_PROCESS_DETACH` (TLS callbacks then `DllMain`, reserved non-NULL) in reverse initialization order, then the exe's TLS callbacks. Windows calls the exe's callbacks there; the pinned Wine does not, so the golden program prints only their attach. ntdll's entry is never called for detach. Since M6 the process shuts down when its last thread returns or exits, not when the entry point returns (D75).
- **Delay loads** need nothing from the loader: the program's own helper (`__delayLoadHelper2`, static code from the toolchain) calls `LoadLibrary` and `GetProcAddress`. `ResolveDelayLoadedAPI` is later.
- **Not supported:** `DONT_RESOLVE_DLL_REFERENCES` (`STATUS_NOT_SUPPORTED`), and data-file and image-resource loads until resources exist (M6/M8).

## D56. DOS paths follow Windows 10 (M4)

Answered by the user: full Windows 10 rules, in `rtl::path`, used by ntdll's `Rtl*Path*` functions and so by every kernelbase path function.

- `/` and `\` are separators and runs of them collapse. `.` goes, and `..` removes the previous component but never the root (`C:\`, `\\server\share\`, `\\.\`, `\\?\`).
- The last component loses its trailing dots and spaces. Another component that ends in a single dot (`b.`, not `b..`) loses that dot, as Windows documents. The oracle removes one dot from `a..` as well; Windows does not, so `k32_selfcheck` covers it.
- The DOS device names (`CON`, `PRN`, `AUX`, `NUL`, `COM1`-`COM9`, `LPT1`-`LPT9`, `CONIN$`, `CONOUT$`) name the device in any directory and with any extension, as before Windows 11.
- `\\?\` paths pass to `\??\` unchanged, `\\.\` paths are normalized first, and UNC paths become `\??\UNC\`. `/` alone is the current drive's root (the oracle says `Z:\`, so that case is in `k32_selfcheck`). Another drive's current directory is its root: there are no `=X:` variables.
- Wildcards follow `FsRtlIsNameInExpression` (`*`, `?`, and `DOS_STAR`, `DOS_QM`, `DOS_DOT`), and `FindFirstFile` translates Win32 patterns into them as Windows does (`*.*` is `*`; `?` is `DOS_QM`; `*` before a dot is `DOS_STAR`; a dot before `?`, `*` or the end is `DOS_DOT`).
- `RtlGetFullPathName_UEx` returns the length and writes the path type, as the oracle and ReactOS have it (phnt's `NTSTATUS` prototype is not what it does). `RtlGetLongestNtPathLength` is 277.

## D57. No console object (M4)

Plan §4.4 leaves the console open. minwine has none: the process behaves as a Windows process without a console, with its std handles redirected (the oracle's std handles are files too, D61).

- `CON`, `CONIN$` and `CONOUT$` fail with `ERROR_INVALID_HANDLE` (`STATUS_INVALID_HANDLE`).
- The console calls fail as under the oracle without a console, probed one by one: most with `ERROR_INVALID_HANDLE`; the code-page and title calls (`Get`/`SetConsoleCP`, `Get`/`SetConsoleOutputCP`, `Get`/`SetConsoleTitle`) and `GenerateConsoleCtrlEvent` return 0 with `ERROR_INVALID_ACCESS`; `AttachConsole` with `ERROR_ACCESS_DENIED`; `CreateConsoleScreenBuffer` returns `INVALID_HANDLE_VALUE`; `FreeConsole` succeeds; `AllocConsole` fails with `ERROR_ACCESS_DENIED` (no terminal window is made).
- `SetConsoleCtrlHandler` keeps its list, though no control event ever arrives; removing a handler that is not there is `ERROR_INVALID_PARAMETER`.
- The undocumented console-host internals (IME, OS/2, VDM, fonts, palette, NLS mode) are `wontfix` in `api/scope.txt`.

## D58. Files, volumes and handles in the broker, M4 (M4)

- **Ids.** File ids (`FileInternalInformation`, `FileIdInformation`, directory entries) are synthetic, from 0x10000 in the order files are first seen, and stable for a process; host inode numbers never reach the guest. The volume is a fixed virtual one: serial 0x4D57494E, 64 GiB with 32 GiB free, 512-byte sectors, 4 KiB clusters, `NTFS` with case-preserved and Unicode names, on a `FILE_DEVICE_DISK` (the oracle says `FILE_DEVICE_DISK_FILE_SYSTEM`, so the type is in `ntdll_selfcheck`). Host disk sizes never reach the guest.
- **Attributes.** `FILE_ATTRIBUTE_DIRECTORY`, else `ARCHIVE`, plus `READONLY` when the owner-write bit is clear; setting `READONLY` clears it. Other attributes are not stored. Times come from the host and can be set.
- **Listings.** `NtQueryDirectoryFile(Ex)` lists `.` and `..`, then the entries in NTFS order (upcased, ordinal), at most `MAX_LISTING` (65536) per directory, with the six directory classes. The pattern is taken on the first call or a restart. `SL_INDEX_SPECIFIED` is `STATUS_NOT_SUPPORTED`.
- **Deletion and renames.** Delete-on-close needs `DELETE` access (`STATUS_INVALID_PARAMETER` otherwise); the file is unlinked when its last handle closes, if it is still the same host file. Disposition and rename classes, with and without `Ex`, work in `C:\work`; renames use `renameat2`, with `RENAME_NOREPLACE` unless replacing.
- **Locks.** `NtLockFile`/`NtUnlockFile` keep at most `MAX_LOCKS` (4096) byte ranges per process. Reads and writes respect them as on Windows: another file object's exclusive lock stops both, a shared lock stops every write. A lock that would have to wait is `STATUS_NOT_IMPLEMENTED` until M6 (one thread). The oracle's `NtLockFile` refuses an `IO_STATUS_BLOCK` and its reads ignore locks, so those checks are self-checks.
- **Handles.** `NtDuplicateObject` grants at most the source's access; `DUPLICATE_CLOSE_SOURCE` closes the source even on failure, as Windows does. Handles carry the inherit and protect-from-close flags (`NtQueryObject`/`NtSetInformationObject` `ObjectHandleFlagInformation`); closing a protected handle is `STATUS_HANDLE_NOT_CLOSABLE`. `NtQueryObject` answers basic, name, type and handle-flag information.
- **Information classes.** The file classes kernelbase and programs use are answered for files, directories, std streams (from the host fd's metadata) and devices; see `api/status.txt` for the list. Process: basic and cookie. System: basic and processor information.
- **Namespace.** A missing name directly in `C:\` or `C:\Windows\` (which exist on Windows) is `STATUS_OBJECT_NAME_NOT_FOUND`; deeper paths outside the roots stay `STATUS_OBJECT_PATH_NOT_FOUND`. `C:\` and `C:\Windows` themselves cannot be opened, so they cannot be the current directory.
- **Status mapping.** The new statuses' Win32 codes were taken from the oracle (`ntdll_rtl`); exception codes such as `STATUS_ILLEGAL_INSTRUCTION` map to themselves, as on Windows.

## D59. The version a program sees (M4)

Answered by the user: follow Windows. `GetVersion`, `GetVersionEx` and `VerifyVersionInfo` report 6.2.9200, as Windows 8.1 and later do for a program without a compatibility manifest; minwine reads no manifests (resources are M6/M8), so every program gets that. `RtlGetVersion`, `RtlGetNtVersionNumbers` and the PEB report the real 10.0.19045. The oracle agrees on both.

## D60. M4 scope, moves and statuses (M4)

Answered by the user: the plan's list, the corpus's needs and the cheap families are done; the rest of the M4 targets moved explicitly (the "Moved out of M4" blocks in `api/scope.txt`), as for M3 (D48):

- file mappings (`CreateFileMapping`, `MapViewOfFile` and friends, the only M4 targets the corpus needs) to M8 with sections and resources; resources and message tables (`Ldr*Resource*`, `RtlFormatMessage`, `FORMAT_MESSAGE_FROM_SYSTEM`) to M8; loader-lock and per-thread calls to M6;
- the rest of the loader (DLL notifications, user directories, image-file options, delay-load resolution), ini files, atoms, toolhelp heaps, the newer file APIs (`CreateFile3`, `ReplaceFile`, ...), change notifications, the time-zone and environment extras, and `GetLogicalProcessorInformation` to later;
- transacted files, IoRing, scatter/gather, firmware variables, console-host internals and private helpers to `wontfix`.

The broad M4 rules (`Ldr*`, `Nt*Information*`) became lists of what M4 implements, so the families they swept in (thread, token, job information) fall to their own milestones. `api-status --strict` passes.

Behaviour corrected by the oracle during M4, beyond what D52 to D59 say: heap failures set `ERROR_NOT_ENOUGH_MEMORY`; a fixed-size heap (`HeapCreate` with a maximum) does not grow; the heap checks that a pointer is one of its blocks before reading its header, so `LocalFree` of a bad handle fails with `ERROR_INVALID_HANDLE`; moveable `Local`/`Global` memory keeps a lock count; `GetTempFileName` writes `<prefix><hex>.tmp` (upper-case hex, no leading zeros, lower-case extension, as Windows does, not the documented `.TMP`); thread error modes are `RTL_ERRORMODE_*` bits in ntdll and `SEM_*` in kernelbase; `VerifyVersionInfo` with an empty mask is `ERROR_BAD_ARGUMENTS`. `lstrcmp` and `lstrcmpi` compare code units until `CompareString` and its linguistic order arrive in M8, so they are `partial`.

## D61. M4 test programs (M4)

- `cargo xtask guest-progs` builds `// output: dll` programs first, with an import library `lib<name>.a`, and `// link: <libs>` links them (and the toolchain's libraries, such as `mingwex` for the delay-load helper). A program without the CRT gets a TLS directory from `K32_TLS_DIRECTORY` in `tests/guest-progs/k32.h`, as the CRT's `tlssup.c` would provide.
- A case's `files = a.dll b.dll` puts more programs next to the exe in `C:\app` under the oracle; minwine's `C:\app` is the exe's directory, so they are already there.
- `cargo xtask conformance` sends minwine's stdout and stderr to files, as the oracle's are, so `GetFileType` and the console calls see the same kind of handle under both.
- The M4 cases: `hello` (since M4), `k32_basics` and `k32_more` (kernelbase, compared with the oracle), `k32_dllmain` (a DLL with `DllMain` and a TLS callback, static and dynamic loads), `k32_delay` (a delay-loaded DLL), `k32_user32` (an unused user32 import), `ntdll_m4` (the ntdll functions kernelbase needs), and the self-checks `k32_selfcheck` and the extended `ntdll_selfcheck` (D49). The CLI test `missing_imports_bind_to_thunks_that_fail_closed` runs `tests/fixtures/thunk.exe`, which calls a thunk.
- Lines whose result differs between the oracle and Windows were taken out of the golden programs and checked in the self-checks, or compared in a way both satisfy (case-insensitive paths).

## D62. Kernel interfaces for M5, M6 and M9 (after M4)

Wine routes waits and asynchronous I/O through one server process and is only now moving them into the kernel (fsync on `futex_waitv`, ntsync). minwine has no such server: each guest thread has its own ring slot and broker worker (M5), and thread parking is futex-backed in the guest (M6). These are the kernel interfaces still to place:

- **io_uring, never in the guest.** Operations submitted through a ring do not pass the seccomp filter, and io_uring has been a large share of recent kernel exploits (Google disabled it on ChromeOS and its servers; Docker's default profile blocks it). The M9 allowlist must not contain `io_uring_setup`, `io_uring_enter` or `io_uring_register`; one showing up in the `SECCOMP_RET_LOG` run is a bug to fix, not a syscall to allow.
- **io_uring in the broker, only for asynchronous I/O.** Synchronous, one-call-at-a-time I/O gains nothing from it. If overlapped I/O and completion ports move out of `later` (Go's runtime uses completion ports), the broker backs them with io_uring: an NT completion port maps closely onto a completion queue, and `IORING_OP_OPENAT2` keeps `RESOLVE_BENEATH` (plan §8 invariant 9). It is probed at startup (`kernel.io_uring_disabled` can turn it off), and the synchronous path stays as the fallback.
- **pidfd in M5.** The broker opens a pidfd for the child right after the fork (`pidfd_open`, Linux 5.3, within the 5.11 minimum) and watches it to learn of the child's exit, instead of relying on SIGCHLD. The child keeps `PR_SET_PDEATHSIG` for the other direction.
- **`futex_waitv`: an open question for M6.** As planned, `NtWaitForMultipleObjects` blocks the calling thread's broker worker on objects the broker owns, so it needs no `futex_waitv`: the broker waits in its own address space. `futex_waitv` (Linux 5.16) matters only if object state moves into memory shared with the guest, so that `SetEvent` and an uncontended wait skip the gateway round trip, as fsync does for Wine. That would need the 5.16 minimum or a fallback, and broker-side checks of state the guest can write. M6 decides it from the M5 microbenchmark of a trivial call. (Decided in D69: no.)
- **Landlock** stays optional hardening for the broker (plan host requirements), considered in M9.

## D63. The guest child: fork, then exec (decided before M5)

A forked child inherits a copy of the broker's memory: the VFS roots' host paths, the host environment, argv and the broker's heap. Guest code runs in the child and can read all of it, which would break plan §4.4 (the guest never sees host paths or the host environment). So:

- `minwine run` forks, and the child **execs `minwine` again** in a hidden mode (`minwine __guest`), through a descriptor of its own binary opened at startup (`execveat`), so the file cannot be swapped in between. The new image gets an empty environment and a fixed argv.
- The ring memfd is the only inherited descriptor, as fd 3; everything else is close-on-exec. The child refuses to start if fd 3 is not a ring with the right magic and version.
- Between fork and exec the child sets `PR_SET_PDEATHSIG(SIGKILL)` and then checks that `getppid()` is still the broker, which closes the race of a broker that dies before the prctl.
- The broker forks while it has exactly one thread (asserted). The clock thread lives in the child; the broker's workers and supervisor start after the fork.
- The VFS root descriptors and the std streams stay in the broker. The child reads the exe and DLLs through ordinary broker requests (D46).

## D64. The ring: layout and call protocol (decided before M5)

**The memfd** is created and sized by the broker, then sealed with `F_SEAL_SHRINK | F_SEAL_GROW`: a guest that could `ftruncate` it would make the broker take SIGBUS on its own mapping. Layout, in 4 KiB pages:

| page | contents |
|---|---|
| 0, header | magic, version, slot count and size; the bootstrap area (D65); the exit record (D66) |
| 1 + i, slot i | 0x00 `req_seq` (u32, futex); 0x04 `resp_seq` (u32, futex); 0x08 reply kind (0 return, 1 exit process); 0x0C status; 0x40 the `RawCall` (136 bytes); the rest reserved |

One page per slot keeps threads off each other's cache lines and leaves room for inline buffers later. There are 256 slots (about 1 MiB), a hard ceiling on threads that M9's limits can only lower. The child maps the ring outside the guest range, so a guest pointer into a slot fails the guest-range check (D65) under both gateways.

**A call** uses two counters, one per direction, as shared (not `FUTEX_PRIVATE`) futexes:

- The calling thread writes the `RawCall`, sets `req_seq = n + 1` (release) and wakes it, then waits until `resp_seq == n + 1` (acquire) and reads the kind and status.
- The slot's broker worker waits until `req_seq` changes. A value other than `last + 1` means the guest corrupted its slot: the child is killed (D66). Otherwise it copies the 136 bytes once, decodes and handles the call, writes the kind and status, sets `resp_seq` (release) and wakes it.
- The broker never reads the slot again after the copy, so rewriting it mid-call has no effect (the M9 escape test "rewriting the ring slot during a call").
- No spinning in M5; the M5 benchmark (D66) decides whether a short spin pays off.

**Code.** The shared mapping, its atomics, futex, fork/exec and pidfd are a safe `sys::ring` API (unsafe stays in `sys`). In `gateway`, which stays `forbid(unsafe)`, the child side is a `RingGateway` implementing `NtGateway`, so the runtime is unchanged, and the broker side is a server with one worker per slot under the existing broker lock.

## D65. Thread identity, setup data and guest memory across the split (decided before M5)

**Slots and threads.**
- The main thread is slot 0. From M6 the broker assigns slots, in `NtCreateThreadEx`, which is a broker call already: the lowest free slot, whose worker it starts, returned to the runtime with the thread handle. The child never picks one.
- `CallCtx` comes from the slot: process 8 and the thread id the broker gave the slot (12, 16, ...), under both gateways. Host pids and tids no longer reach the broker.
- The slot identifies a thread for bookkeeping (mutex ownership, waits); it is not a permission. Guest code can write into another thread's slot, since the whole child is guest-controlled, but every thread belongs to the same untrusted process with one handle table, so nothing is gained. The broker never makes access decisions per thread.
- A thread's last broker call retires its slot; before reuse both counters are reset to a common fresh value.
- Nested guest calls (D52) use the thread's own slot. That is safe as long as the runtime never runs guest code while a broker request of its own is outstanding (`LdrLoadDll` reads the file, gets the reply, then calls `DllMain`). The child-side `RingGateway` asserts it with a busy flag; a violation is an internal error, not a hang.

**Setup data.** `runtime::run` no longer reaches into the broker (`gw.setup`):
- Broker to child: a bounded, length-prefixed bootstrap area in the ring header, written before the fork, with the exe's file name, the arguments, the environment and the processor count. No host paths: the child needs none.
- Child to broker: one broker call, `MinwineProcessStarted(peb)`, accepted once (again: `STATUS_ACCESS_DENIED`). The broker makes the process cookie itself before the fork. Guest code can call it too, but all it can do is make `NtQueryInformationProcess` report a false PEB back to itself.
- The in-process gateway takes the same path, so the two cannot drift. `Minwine*` names may now be `Broker` calls as well, and `api-status --check` accepts that (D54's rule extended).

**Guest memory.**
- Phase 2 uses `ProcessVmMemory` on the child restricted to the fixed guest range. An address phase 1 refuses inside the range is unmapped in the child anyway, so both give `STATUS_ACCESS_VIOLATION`, and a pointer into the runtime's heap fails under both gateways.
- `process_vm_readv`/`writev` take a pid, not a pidfd. If the broker reaped a child that died mid-request, the pid could be reused and the broker would write into an unrelated process. So the broker reaps the child only after every worker has stopped (an unreaped zombie keeps its pid), and never sets `SIGCHLD` to `SIG_IGN`.
- The broker checks Yama `ptrace_scope` at startup (0 or 1 work, since it is the child's parent) and keeps the child dumpable. M9's user namespaces still allow it: the broker owns the namespace it creates.

## D66. Exit, crashes, diagnostics and the gateway choice (decided before M5)

**Supervision.** A supervisor thread in the broker polls the child's pidfd (D62). When the child exits it cancels the workers, wakes their futexes, joins them, and then reaps (D65). The broker never waits for the child to answer anything: a guest that computes or sleeps forever is a legitimate program, and CPU and wall-clock limits are M9's. Hangs in CI, in either direction, are caught by a per-case timeout in `cargo xtask conformance`.

**Exit codes.**
- Every orderly exit goes through the broker: when the entry point returns, the runtime sends `NtTerminateProcess` itself, so the broker always records the full status first (plan §4.1).
- The fault stopgap cannot make a gate call from a signal handler, and the child has no stderr. It stores `{signal, rip, fault address, exit code}` in the header's exit record (plain stores, safe in a handler) and calls `exit_group`. The broker prints the message the stopgap prints today ("minwine: unhandled SIGSEGV at rip=…, fault address …; exiting with 0xC0000005").
- Order of precedence: the status the broker recorded, then the exit record, then a signal death as `128 + signal` with "minwine: guest killed by SIG…". The record is guest-writable, so a guest can choose its own exit code, as `ExitProcess` lets it anyway.
- A ring protocol violation kills the child (`pidfd_send_signal(SIGKILL)`) and exits with `STATUS_FAIL_FAST_EXCEPTION` (0xC0000602), the nearest Windows meaning.
- The parent survives a guest crash, so under the ring gateway it removes the temporary work directory then too, which lifts D50's limit.

**Broker death.** `PR_SET_PDEATHSIG` (D63) kills the child. The test makes itself a child subreaper (`PR_SET_CHILD_SUBREAPER`), runs `minwine` on a guest blocked reading stdin, SIGKILLs the broker, then reaps the orphaned child and checks it died of SIGKILL promptly.

**Diagnostics.** The child has no stderr, so the runtime's own messages (missing DLLs, fail-closed thunks) go through a broker call, `MinwineLog(ptr, len)`, bounded to 512 bytes and rate-limited because guest code can call it. After M9 the runtime is as untrusted as the guest, so the broker prints these as `minwine[guest]: …`, apart from its own `minwine: …` lines; conformance drops both prefixes from stderr comparisons.

**Choosing the gateway.** `--gateway=inproc|ring` (plan §2). The default is `ring` once M5's exit criterion passes: it is the production architecture and M9 needs it. `inproc` stays as the reference and for debugging the guest and broker in one process; from M9 it requires `--unsandboxed`. `cargo xtask conformance --gateway both` runs every case under both and requires identical results, and the CLI tests run under both.

**Benchmark.** 10^6 trivial calls under each gateway (`NtClose` of an invalid handle), and a call that reads a few hundred bytes of guest memory (`NtWriteFile` to the null device), in ns per call, recorded in the decision log. M6 decides the `futex_waitv` question (D62) and spinning (D64) from these numbers.

**Left for later.** Moving `KUSER_SHARED_DATA` into the ring memfd, so that M9's "mmap only the ring memfd" rule holds without exception and the clock can run in the broker, is M9's to decide.

## D67. The split gateway as built (M5)

D63 to D66 decided the design; this records what M5 refined while building it, and the four points the user answered when asked.

**Answered by the user:**
- **Fatal errors in the child go in the exit record.** The record carries a kind (fault, runtime error, panic), the exit code, the signal, RIP and fault address, and up to 256 bytes of message. A runtime that cannot start the process (guest range taken, exe or DLL refused) writes `<exe>: <reason>` with exit code 1, as `--gateway=inproc` exits 1. A panic hook writes `internal error: ...` with `STATUS_INTERNAL_ERROR`. The stores are plain atomics, so this works before any guest memory exists and from the hook; the broker prints the message, sanitized, as `minwine[guest]: ...`.
- **After the broker records the exit, it serves no more requests** on any slot, and the supervisor SIGKILLs the child if it has not exited within `EXIT_GRACE` (1 s). The recorded status still decides the exit code.
- **`MinwineLog` is capped at 64 messages per process** (`broker::diag::MAX_MESSAGES`); the 65th prints one `(further guest messages suppressed)` line and the rest are dropped. That is deterministic in tests and bounds the output to about 32 KiB.
- **The benchmark is a guest program** (`tests/guest-progs/bench_calls.c`, ntdll-only, timed with `NtQueryPerformanceCounter`), run by `cargo xtask bench` under each gateway with a release CLI. It measures the whole path (stub, gate, dispatcher, gateway, broker) and is not part of CI's pass/fail.

**The ring** (`sys::ring`, layout in `docs/abi.md`):
- The bootstrap area follows the slots (pages `1 + 256` on) instead of sharing page 0, so the slot pages stay where D64 put them and the area can hold a whole environment block. The header records its offset and length; it is at most 4 MiB (`MAX_BOOTSTRAP`).
- Sealed with `F_SEAL_SEAL` as well as `F_SEAL_SHRINK | F_SEAL_GROW`, so the guest cannot add seals (such as `F_SEAL_FUTURE_WRITE`) either. The child checks all three, the size, the magic `MWRN`, the version and the slot layout before it maps anything else, and exits 2 without a usable ring.
- Every access to the mapping is atomic (the other side may write any byte at any time); the `RawCall` is copied as 17 relaxed 64-bit loads after the acquire load of `req_seq`.
- **Both sides start a fresh slot from the counter value 0** (`gateway::ring::FRESH_SEQ`), never from what the slot holds: a worker that read the counter at start-up took a request the child had already posted for the baseline and never answered it (found by the gateway tests).
- A worker waits on its `req_seq` futex with a 1 s timeout as a backstop. Once the child is gone, the supervisor flips bit 31 of every served slot's `req_seq` and wakes it; no request can follow, since nobody else writes the ring then.

**Setup data.** The bootstrap holds the process and main thread ids as well (they were read through `gw.setup` before), the processor count, the exe's file name, the arguments and the environment: three `u32`s and length-prefixed UTF-8 strings, every length checked against what is left, trailing bytes refused. `--gateway=inproc` encodes and decodes the same bytes, and both gateways run the same `runtime::run_guest`. `InProcessGateway::setup` is now `with_broker`, which only the broker side uses. The broker makes the process cookie (`runtime::broker`).

**Identity.** `CallCtx` is the synthetic process 8 and thread 12 under both gateways: the runtime passes the bootstrap's ids to the in-process gateway, and the ring server takes them from the slot. `RingGateway` ignores the `ctx` argument of `NtGateway::call`, so the trait is unchanged. Its busy flag answers a second call while one is outstanding with `STATUS_INTERNAL_ERROR`, without touching the slot.

**The two calls.** `MinwineLog(Message, Length)`: `Length` is a `ULONG`, more than 512 bytes is `STATUS_INVALID_PARAMETER`. The broker prints each message on one line: control characters (newlines included), bidirectional overrides and invalid UTF-8 are escaped, so a message can neither forge a `minwine:` line nor send a terminal escape. `MinwineProcessStarted(Peb)` replaces `Broker::set_peb`. The runtime's own messages (`DllMain` failures, synthesized DLLs, fail-closed thunks, loader errors from `LdrLoadDll`) use `MinwineLog` under both gateways, so they read the same in both. A message needs guest memory for its text, so before the VA manager exists only the exit record can report.

**Exits.**
- `runtime::run_guest` ends every path with `Runtime::finish`: unless the broker already answered a call with `ExitProcess`, it sends `NtTerminateProcess(-1, code)`. That covers the entry point returning, a `DllMain` failure at start, and the gate's panic path.
- The order of D66, extended: the broker's own verdict first (protocol violation, `STATUS_FAIL_FAST_EXCEPTION`; a panic in a broker handler, `STATUS_INTERNAL_ERROR`, plan §8 invariant 10), then the recorded status, the exit record, a plain exit (`minwine: the guest exited without reporting a status (exit code N)`, with that code), and a signal death (`128 + signal`). A record's message is printed whatever decides the code, so a panic's text appears next to the `STATUS_INTERNAL_ERROR` the runtime then reports.
- The fault stopgap prints as before under `--gateway=inproc`; in the child it fills the record and calls `_exit`, and the broker prints the same line from the record's fields.

**The process side** (`sys::ring::process`):
- The broker opens `/proc/self/exe` with `O_PATH` at the start of `run`. That descriptor is often fd 3 itself, and `dup2(ring, 3)` would replace it (the first child exec'd the memfd and failed with `ENOEXEC`), so the child moves it above 3 first. Then `close_range(..., CLOSE_RANGE_CLOEXEC)` on everything but fd 3.
- The child's fds 0 to 2 are closed on exec, and Rust's start-up code reopens closed std descriptors as `/dev/null`, so nothing the child opens later can land on them. Nothing in the child writes to them: the panic hook and the stopgap use the record.
- The supervisor polls the pidfd every 100 ms (the exit grace needs a clock) and reads the status with `waitid(P_PIDFD, WEXITED | WNOWAIT)`, which keeps the zombie. Workers get `WORKER_GRACE` (2 s) to stop. A worker can still be inside a host call, such as a read of a terminal that never ends, and may then still write to the child's pid. In that case the broker reports and exits without reaping: the zombie keeps its pid until the broker is gone.
- The Yama check runs for `--gateway=ring` only, with a message that names `/proc/sys/kernel/yama/ptrace_scope` and `--gateway=inproc`.

**Gateway choice and tests.**
- `ring` is the default.
- `cargo xtask conformance` takes `--gateway inproc|ring|both`, `both` by default as in CI. Each run must pass on its own. Under `both`, the two runs must also agree on exit code, stdout, filtered stderr and `C:\work`, compared field by field and not only against the goldens: `null_deref`, for example, compares only `exit` and `stdout` with its golden. Outputs go to `target/conformance/<gateway>/<case>/`. A case gets 60 s (`CASE_TIMEOUT`), then it is killed and fails. Lines starting with `minwine[guest]: ` are dropped from stderr like `minwine: ` lines.
- The CLI tests run each case under both gateways. The ring-only tests:
  - a crash removes `C:\work` (D50's limit stays for `inproc`);
  - a guest killed by a signal reports it;
  - the slot-corruption test plays a hostile guest thread: it opens the child's `/proc/<pid>/fd/3`, maps it with `Ring::from_fd` and skips a request number, which ends the run with 0xC0000602;
  - the orphan test of D66 runs in its own test binary, `tests/orphans.rs`, because a subreaper collects every orphan of the test process.

## D68. The M5 gateway benchmark (M5)

`cargo xtask bench` (D67) on the development machine: AMD Ryzen 7 9800X3D (8 cores, 16 threads), Linux 7.2.10 (CachyOS), release build, 10^6 calls each, three runs that agreed within 5%:

| call | inproc | ring | ring overhead |
|---|---:|---:|---:|
| `NtClose` of an invalid handle | 193 ns | 2,390 ns | ~2,200 ns |
| `NtWriteFile` of 256 bytes to `\??\NUL` | 570 ns | 2,960 ns | ~2,400 ns |

- A trivial call costs about 2.2 µs more over the ring. That is two cross-process futex wake-ups (request, then response) and the scheduler moving each thread on and off a CPU; no spinning (D64).
- The guest-memory part costs about the same under both gateways: the extra ~370 ns of the small write over `NtClose` is mostly one `process_vm_readv` of 256 bytes plus the `IO_STATUS_BLOCK` copy-out, against our own pid in-process and the child's over the ring.
- So a broker call costs about 2.4 µs, and the ring hop is ~90% of that.

These are the inputs M6 asked for (D62, D64). Nothing is decided here: whether object state moves into shared memory (`futex_waitv`), and whether a short spin before the futex wait pays off, are M6's decisions.

## D69. Synchronization objects: a userspace engine in the broker, modelled on ntsync (decided before M6)

Answered by the user, after weighing ntsync. Windows needs events (manual and auto reset, `PulseEvent`), semaphores, mutexes (owner, recursion, abandonment), waitable threads and processes, and `NtWaitForMultipleObjects` with wait-any and an **atomic** wait-all over up to 64 objects, with relative or absolute timeouts.

**Why not ntsync or `futex_waitv`.** Wine's pain had two causes. Waits went through a single-threaded wineserver for every process. esync and fsync moved object state out of the server to avoid that, and with no lock spanning several objects, wait-all could not be atomic: `futex_waitv` can sleep on N words but cannot acquire N things at once. ntsync (Linux 6.14) fixes both by putting all objects under one kernel lock. minwine has neither problem: every object already lives in the broker for one guest process, served by one worker per guest thread, so one lock gives atomic wait-all by construction. And every object operation is a broker call anyway (the security boundary), so the ring hop (about 2.2 µs, D68) dominates whatever waits inside the broker. The options were:
- **ntsync in the broker:** exact semantics, no speed gain. It needs Linux 6.14 with `/dev/ntsync`, which excludes hosts in the 5.11 minimum and probably CI's runners, and a fallback would still be needed.
- **ntsync in the guest (Wine's model):** fast, but it needs fd passing (the ring cannot carry fds), makes handles host fds behind the runtime (plan §8 invariant 4), adds a young driver's ioctls to M9's guest allowlist (seccomp cannot tell fd types apart; the D62 reasoning about io_uring), and splits object state between the guest's kernel objects and the broker.
- **Shared state with `futex_waitv`:** no atomic wait-all, and the broker would trust guest-written state.

So D62's open question is closed: no shared object state and no `futex_waitv`.

**Decision.**
- The broker gets a sync engine whose object model copies ntsync's uapi one for one: semaphore create/release/read; mutex create/unlock/kill/read with an owner id; event set/reset/pulse/read; wait-any and wait-all over at most 64 objects, with a timeout and an alert. Thread and process objects live in the same engine, signaled at exit.
- **Its own lock.** The engine state is behind its own mutex, not the broker's. Handles hold `Arc`s of objects, resolved under the broker lock, which is released before a worker blocks: a wait never holds the broker lock.
- **Waiters** are FIFO entries, each with its own condvar, re-evaluated on every state change. A wait-all waiter acquires all its objects in one step under the lock, only when all are signaled.
- **Mutex owner** is the synthetic thread id the slot carries (D65). When a thread exits, its mutexes are killed: the next waiter gets `STATUS_ABANDONED_WAIT_0 + i`.
- **Cancellation** is a token per worker, the counterpart of ntsync's alert, set at process exit and when the child dies.
- **Timeouts:** relative ones run on the monotonic clock; absolute ones are system time, waited for on `CLOCK_REALTIME`.
- The engine sits behind a small backend trait, so ntsync can be added later if a real program ever measures as sync-bound.

**ntsync as the test oracle.** A differential test runs random operation sequences (creates, sets, releases, pulses, mutex kills, waits with timeouts, several threads) against the engine and against `/dev/ntsync`, and requires identical results. It runs where the device is usable (the development machine) and skips cleanly elsewhere. The oracle goldens and the documented Windows behaviour remain the references for statuses (D49).

## D70. Spinning on the ring (decided before M6)

Answered by the user. A ring call is two cross-process futex wake-ups (D68); the handler itself takes about 0.2 µs. Both sides spin before they sleep:
- the guest thread spins on `resp_seq` after posting a request;
- a worker spins on `req_seq` after posting a reply, because programs make calls in bursts.

The budget is about 2 µs (a calibrated `pause` loop), then `FUTEX_WAIT` as now. There is no spin with a single CPU, and none while no request is outstanding. It is a local change to `RingGateway::call` and the worker loop; the protocol (D64) is unchanged.

It is kept only if `cargo xtask bench` shows the trivial call at least 30% faster. The before and after numbers are recorded as a follow-up to D68.

## D71. Threads: creation, slots, ids and exit (decided before M6)

Answered by the user. Thread creation is split as plan §2 principle 2 says: the address space and host threads belong to the runtime, while ids, handles and slots belong to the broker (D65).

- **Creating a thread.**
  - `NtCreateThreadEx` is a `Local` call. The runtime validates it, then makes a new private `Broker` call, `MinwineCreateThread`, appended to the syscall table.
  - The broker allocates the next thread id (16, 20, ...), the lowest free slot with both counters reset to `FRESH_SEQ`, a waitable thread object and a handle with the requested access. It starts the slot's worker and returns the id, the slot and the handle. Past the slot ceiling (D64), or a lower limit M9 sets, the call fails with `STATUS_INSUFFICIENT_RESOURCES`.
  - The runtime then builds the TEB (`ClientId`), a guest stack sized from the call or the PE header with a guard page, a host gate stack, an alternate signal stack and a `RingGateway` on the slot. It spawns the host thread, which sets GS and runs ntdll's thread start: static TLS, `DLL_THREAD_ATTACH` and TLS callbacks under the loader lock (D73), then the start routine.
- **`CREATE_SUSPENDED`** is a start gate: the new thread waits on an engine event before entering guest code, and `NtResumeThread` of a thread that has never run opens it. Suspending or resuming a running thread stays `STATUS_NOT_IMPLEMENTED` (plan §1).
- **Thread exit** (`RtlExitUserThread`, or the start routine returning):
  1. `DLL_THREAD_DETACH` and the TLS callbacks run, under the loader lock.
  2. The thread's TLS blocks are freed.
  3. `NtTerminateThread(current, code)`: the broker records the code, signals the thread object, abandons the thread's mutexes and retires the slot.
  4. The host thread frees the guest stack from its host stack.

  `NtTerminateThread` of any other thread is `STATUS_NOT_IMPLEMENTED`. The last thread to exit ends the process with its code, as on Windows.
- **Slot reuse.** Slots are reused lowest first, with their counters reset when the slot is reassigned. A stale thread writing to a reused slot is a protocol violation, so it fails closed (D66).

## D72. Process exit with threads running (decided before M6)

Answered by the user. Windows' `ExitProcess` first ends every other thread, then runs `DLL_PROCESS_DETACH` on the exiting thread alone, then ends the process; detach code may rely on that. Ending another thread is a non-goal (plan §1), but exit needs the effect, so the other threads are parked:

1. **`NtTerminateProcess(NULL)`.** The broker cancels every other thread's waits: the workers stop without replying. From then on the broker serves only the exiting thread's slot.
2. **Parking at a safe point.** The runtime sends every other host thread a reserved real-time signal.
   - A thread in guest code parks inside the handler, in `sigsuspend` for good.
   - A thread inside the gate (host code) only sets a flag in the handler, and parks when it leaves the gate. A thread parked while holding a runtime lock would deadlock the detach that follows.
   - A thread blocked on its slot is parked already, since no reply will come.

   The exiting thread waits at most about 100 ms for the acknowledgements, then goes on.
3. **Detach, then exit.** `DLL_PROCESS_DETACH` runs on the exiting thread. Then comes `NtTerminateProcess(-1)` with D67's rule (no slot is served after the recorded exit, and the child is killed one second later if it lingers), then `exit_group`.

When the child dies, the supervisor cancels every engine wait, then wakes the workers as in M5.

## D73. Locking inside the guest process (decided before M6)

Answered by the user. The hot locks never reach the broker.

- **Thread parking.** `NtWaitForAlertByThreadId` and `NtAlertThreadByThreadId` are `Local` calls on a per-thread futex word kept in runtime (host) memory, not in the TEB, with `FUTEX_PRIVATE`. The synthetic thread id is looked up in the runtime's thread table.
- **Address waits.** `RtlWaitOnAddress`, `RtlWakeAddressSingle` and `RtlWakeAddressAll` in ntdll: a hash table of waiter lists whose threads park through the calls above, as Windows does since Windows 8. Critical-section contention (the `Rtlp*` waits moved to M6 in D48), SRW locks, condition variables, `InitOnce` and `WaitOnAddress` are built on them.
- **The heap** gets a lock per heap (a critical section, as on Windows) that honours `HEAP_NO_SERIALIZE`; this lifts D48's "nothing is serialized until M6". The PEB lock is a critical section.
- **The loader lock** is a runtime-side re-entrant lock (owner thread id, count, condvar) held across the whole of `LdrLoadDll`, unload, shutdown and thread attach and detach, guest callbacks included. It is re-entrant because `DllMain` may load libraries itself (D52), and it deadlocks exactly where Windows' loader lock does.
- **TLS arrays** have a fixed capacity of 256 entries (the module limit, D46), so they never move. A DLL with a TLS directory that loads later gets a block in every live thread, under the loader lock, as Windows does since Vista (completes D55).
- **The VA manager** keeps its mutex (D43).
- **The broker** is not locked during waits (D69).

## D74. Smaller M6 defaults (decided before M6)

Answered by the user.
- `NtDelayExecution` (`Sleep`) and `NtYieldExecution` are `Local` calls (`clock_nanosleep`, `sched_yield`), not broker calls as plan M6 listed them. They touch no broker resource, and spin-wait code that calls `Sleep(0)` would otherwise pay a ring hop each time.
- Alertable waits are accepted and never alerted: there are no APCs (plan §1), so `STATUS_USER_APC` never happens.
- Named events, mutexes and semaphores live in a per-sandbox namespace in the broker. Creating an existing name opens it with `STATUS_OBJECT_NAME_EXISTS`, which single-instance checks rely on.
- A wait takes at most 64 handles, and the same handle twice in a wait-all is an error. The exact statuses come from the oracle.

## D75. M6 scope, the thread model in detail, and refinements of D69 to D74 (M6)

Answered by the user at the start of M6, then refined while building it.

**Scope.** The plan's M6 list, what the corpus needs, the cheap families around them, and a thread pool (below). Moved: fibers to later (`IsThreadAFiber` is implemented and answers FALSE); `RtlResource*` to later; the thread locale and UI language to M8; CPU sets, group affinity, profiling, `GetThreadTimes` and `QueryThreadCycleTime` to later; keyed events, event pairs, cross-VM events, UMS, ETW, WNF, debug events, the `Exp*SList` labels and the old `NtCreateThread` to wontfix or later; `Get/SetThreadContext` to M7. The non-goals of plan §1 (suspending a running thread, `TerminateThread` of a running thread, APCs) are exported and fail closed.

**Scheduling hints.** Priority, base priority, affinity, ideal processor, priority boost and the thread description are recorded by the broker and reported back by the query calls. None is applied to the host.

**Entry return: the Windows rule.** Every thread, the main one included, starts at `ntdll!RtlUserThreadStart(start, argument)`, which calls `RtlExitUserThread` with the start routine's return value. `RtlExitUserThread` ends the process (`RtlExitUserProcess`) if the caller is the last thread (`ThreadAmILastThread`), else runs `LdrShutdownThread` and `NtTerminateThread(-2)`. So a program whose entry point returns while other threads run keeps running until the last one exits. This changes D55's shutdown sentence: process shutdown runs when the last thread returns, not when the entry point does. `NtTerminateThread(-2)` of the last thread ends the process with its code (D71).

**Named objects.** kernelbase maps `Global\x` to `\BaseNamedObjects\x`, and bare names and `Local\x` to `\Sessions\1\BaseNamedObjects\x` (session 1, `PEB.SessionId`). The broker has the two flat directories and nothing else: `RootDirectory` must be NULL (a real handle is `STATUS_OBJECT_TYPE_MISMATCH`), a path under them is `STATUS_OBJECT_PATH_NOT_FOUND`, the directory itself `STATUS_OBJECT_TYPE_MISMATCH`. Names are case-sensitive unless `OBJ_CASE_INSENSITIVE` is given (kernelbase always gives it); the directory part always matches case-insensitively. A name lives as long as one handle to its object.

**Threads in the broker.**
- `MinwineCreateThread(Handle*, Access, Attributes, Flags, StartAddress, Info*)` returns the handle and writes `{ThreadId: u64, Slot: u32, 0: u32}` to `Info`. If the reply cannot be copied out, the handle is closed as an orphan and the thread, which the runtime will never start, ends at once (otherwise it would keep the process alive forever).
- `MinwineThreadStart(Teb)` is another private broker call, made by every thread (the main one too) before its first guest instruction. The broker records the TEB, and the call blocks on the start gate while the thread is suspended. It returns `STATUS_SUCCESS`, or the exit reply if the thread was terminated before it ran. A second call is `STATUS_ACCESS_DENIED`.
- `NtTerminateThread` and `NtSuspendThread` of another thread work only while it has not run guest code (it has not called `MinwineThreadStart`, or waits at its start gate); a thread that runs gets `STATUS_NOT_IMPLEMENTED`. `NtTerminateThread(NULL)` is the caller unless it is the last thread (`STATUS_CANT_TERMINATE_SELF`).
- `NtSetInformationThread(ThreadZeroTlsCell)` is `STATUS_NOT_IMPLEMENTED`: kernelbase's `TlsFree` zeroes the cell in every thread itself, through the list of TEBs kernelbase keeps (each thread adds itself in kernelbase's `DLL_THREAD_ATTACH` and leaves in `DLL_THREAD_DETACH`; ntdll cannot export a private function for it, since every export must be in the reference list). A thread created with `SKIP_THREAD_ATTACH` is not in the list.
- Thread objects of other processes do not exist: `NtOpenThread` takes only this process's id or 0, and never a name.

**The ring with threads (refines D64, D71).**
- Reply kind 2 is "exit thread": the calling thread ends with the status as its code.
- A worker stops after an exit-thread or exit-process reply, and when its call is cancelled or no longer served (D72): it writes no reply then.
- After reading an exit-thread reply, the guest thread stores `RELEASED` (`0xFFFFFFFF`) in its slot's `req_seq` and never touches the slot again. The broker reuses a retired slot only when it sees that marker, and then resets both counters to `FRESH_SEQ` under the broker lock before the slot is handed out. A worker for the new thread starts once the create call returns.
- When the child dies, the supervisor cancels every engine wait (through its own handle on the engine, not the broker lock, which a worker may hold in a blocking host call), then wakes the workers as in M5.

**The gateways.** `Completion` gains `ExitThread(code)` and `Park`. `InProcessGateway::call` dispatches under the broker lock, runs a blocking call after releasing it, and retries a byte-range lock under the lock again; a cancelled or unserved call returns `Park`. Each guest thread has its own gateway (`gateway::Gateways` gives one per slot: the shared in-process one, or a `RingGateway` on the slot) and its own `CallCtx`.

**Parking (refines D72).** The runtime keeps a table of its threads with a park state each: running, in a broker call, or parked. After `NtTerminateProcess(NULL)` succeeds, the dispatcher sends every other thread a reserved real-time signal (glibc's `SIGRTMIN`) and waits at most 100 ms until each is parked or in a broker call (whose reply will never come: its call is cancelled or unserved). The handler, on the alternate signal stack, parks the thread at once if it runs guest code or gate assembly, and otherwise only flags it; `sys` tracks "running host Rust code" per thread, and the gate parks a flagged thread when the dispatcher returns. A thread whose in-process call comes back as `Park` parks too. `RtlExitUserProcess` takes the loader lock, the PEB lock and the process heap's lock before `NtTerminateProcess(NULL)`, so no thread is parked holding them.

**Thread start in the runtime.** `NtCreateThreadEx` (`Local`) checks its arguments, calls `MinwineCreateThread`, builds the guest stack (the requested sizes, else the exe's, with a guard page) and the TEB, and spawns the host thread, which gets a host gate stack, an alternate signal stack, its gateway, GS and its park state, then calls `MinwineThreadStart`. Unless `THREAD_CREATE_FLAGS_SKIP_THREAD_ATTACH` was given, the runtime then allocates the thread's static TLS blocks and runs every module's TLS callbacks and `DllMain(DLL_THREAD_ATTACH)` in initialization order under the loader lock, skipping modules with thread calls disabled, as process attach is run (M4). Then it enters `RtlUserThreadStart`. `LdrShutdownThread` runs the detach calls in reverse order and frees the blocks; when the thread's last guest call returns with an exit-thread result, the host thread frees the guest stack and the TEB, releases its slot and ends.

**In-process exit.** `run_guest` runs the guest main thread on a host thread of its own and waits for the process to end: the first thread whose guest call ends the process records the code and wakes it. Remaining host threads die with the process (`exit_group`).

**The thread pool** (decided by the user while M6 was built): the Windows layout.
- The pool lives in ntdll as the native `Tp*` exports: `TpAllocPool`, `TpAllocWork`/`TpPostWork`, `TpAllocTimer`/`TpSetTimer`, `TpAllocWait`/`TpSetWait`, the cleanup groups, `TpSimpleTryPost`, the `TpCallback*OnCompletion` helpers and `TpDisassociateCallback`.
- kernelbase exports the documented names: as forwarders to ntdll where the signatures match (`SubmitThreadpoolWork` = `TpPostWork`, `SetThreadpoolTimer` = `TpSetTimer`, ...), as thin wrappers that turn the status into the last error where they do not (`CreateThreadpoolWork` and the other constructors, `TrySubmitThreadpoolCallback`, `SetThreadpoolThreadMinimum`, `CallbackMayRunLong`). kernel32 forwards to kernelbase.
- Guest-side only, with no broker call of its own. Workers start on demand up to the pool's maximum (at most 128: the ring has 256 slots). One timer thread sleeps until the next deadline. A wait thread runs `NtWaitForMultipleObjects` over up to 63 armed waits plus a wake event; more armed waits start another wait thread.
- `QueueUserWorkItem` and `RegisterWaitForSingleObject`/`UnregisterWait(Ex)` are built on the pool, in kernelbase.
- `CreateThreadpoolIo` and the rest of thread-pool I/O move later: they need completion ports.

**A bug the threads exposed.** `sys::entry` saved only RBX, RBP and R12 around a guest call, relying on the guest to preserve R13 to R15. A guest that leaves through the exit path abandons its frames without restoring anything, so the host's R13 to R15 came back as the guest's. M2 to M5 got away with it because nothing after the exit used them; the guest main thread's host thread (`run_guest` on its own thread) does. The entry frame now saves every SysV callee-saved register, with a regression test.

**Ring spin (D70), measured.** `cargo xtask bench`, release build, 16 CPUs, three runs each, before and after the spin (2 µs on both sides, none on one CPU):

| call | in-process | ring, before | ring, after |
|---|---:|---:|---:|
| `NtClose(invalid)` (trivial) | 227 to 237 ns | 2572 ns | 370 to 374 ns |
| `NtWriteFile(NUL, 256 bytes)` | 607 to 613 ns | 3176 ns | 816 to 837 ns |

The trivial call is 85% faster, far past the 30% bar, so the spin stays. The benchmark's tight loop is the best case: a call that arrives more than 2 µs after the last one pays the futex as before, plus 2 µs of spinning on the worker's processor. This is the follow-up to D68's numbers.

**What the goldens settled** (D74: the exact statuses come from the oracle). `ResumeThread` of a thread that has ended succeeds and returns 0; suspending one fails. Creating an object under a name that exists with another type is `STATUS_OBJECT_NAME_COLLISION` without `OBJ_OPENIF` and `STATUS_OBJECT_TYPE_MISMATCH` with it. `RtlTryEnterCriticalSection` returns a full `ULONG`, since kernel32's `TryEnterCriticalSection` forwards to it. An environment's `FinalizationCallback` runs after every callback of the object, not once when it is freed. A one-shot pool timer still reports itself set after it fired. Where the pinned Wine differs from Windows (`SetThreadpoolWaitEx` and `SetThreadIdealProcessorEx` are stubs there, its thread description functions return `HRESULT_FROM_NT(STATUS_SUCCESS)`, it lacks `MutantOwnerInformation`, and it accepts a bad wait type, a duplicate in a wait-all, a short `ThreadBasicInformation` and an unknown thread class), `m6_selfcheck` checks the documented Windows result instead (D49).

**Conformance.** `cargo xtask conformance` gains `--repeat N`, for the exit criterion of 1000 runs in a row. Every run also fails if a process outlives it: once minwine exits, nothing may still have the case's work directory as its working directory (the guest child inherits it). This is how "process exit with threads running leaves nothing behind" is checked, for every case.

## D76. Host signals become guest exceptions (decided before M7)

Answered by the user. This replaces D38's stopgap for faults in guest code; faults anywhere else stay fatal.

- **Which faults are the guest's.** The handler in `sys` dispatches a fault as an exception only if all of these hold, and otherwise takes the fatal path:
  - the thread is a registered guest thread, armed with ntdll's `KiUserExceptionDispatcher`;
  - `IN_HOST` (D75) is false;
  - RIP lies in the guest range (D26);
  - the thread is not already delivering an exception.

  RIP outside the guest range covers the gate assembly, the runtime and the park handler.
- **Building the exception.** On the sigaltstack, the handler converts the ucontext into a `CONTEXT` and an `EXCEPTION_RECORD`. The FXSAVE part of the signal frame has the layout of `XMM_SAVE_AREA32`, and Linux's user CS and SS (0x33, 0x2B) are Windows' values. It writes both **on the guest stack** below the faulting RSP, in Windows' layout: the `CONTEXT` at the new RSP, the record at RSP+0x4F0, then a machine frame with the fault's RIP and RSP. The exact offsets go in `docs/abi.md` when built.
- **Resuming.** The handler sets the ucontext's RIP to `KiUserExceptionDispatcher` and its RSP to that frame, clears DF, and returns through `sigreturn`. Guest handlers therefore never run on the alternate stack or inside a signal handler, and the kernel restores the signal mask. The runtime finds `KiUserExceptionDispatcher` among ntdll's exports, as it finds `RtlUserThreadStart`. A thread without it gets the fatal path.
- **`KiUserExceptionDispatcher`** is assembly in ntdll whose unwind info pushes the machine frame (`.seh_pushframe`), so every unwinder walks from it to the faulting frame. It calls `RtlDispatchException`. If that handles the exception, it calls `RtlRestoreContext`; otherwise it calls `NtRaiseException(record, context, FALSE)` (D78).
- **A bad guest stack.** Writing the frame can fault, for example when RSP is unmapped, read-only or in the guard page. The handler is installed with `SA_NODEFER` and sets a per-thread "delivering" flag until `sigreturn`, so a second fault in the handler takes the fatal path with the first fault's code. The handler does not probe with `process_vm_writev` against its own pid, because M9's allowlist must not contain it.
- **The mapping:**

  | host signal | exception |
  |---|---|
  | SIGSEGV, SIGBUS | `STATUS_ACCESS_VIOLATION`; `ExceptionInformation` is {0 read, 1 write, 8 execute} from the page-fault error code (`REG_ERR`), then the address; a general-protection fault (`SI_KERNEL`) reports the address as all ones, as Windows does |
  | SIGSEGV from `hlt`, `cli`, `in`, `out` and the like | `STATUS_PRIVILEGED_INSTRUCTION`, decoded from the bytes at RIP |
  | SIGSEGV from `int 0x29` (`__fastfail`) | no dispatch: the process exits with `STATUS_STACK_BUFFER_OVERRUN` (0xC0000409), as Windows' fast fail bypasses every handler |
  | SIGILL | `STATUS_ILLEGAL_INSTRUCTION` |
  | SIGFPE | `STATUS_INTEGER_DIVIDE_BY_ZERO` or `STATUS_INTEGER_OVERFLOW`, and the `STATUS_FLOAT_*` codes for unmasked floating-point exceptions, from `si_code` |
  | SIGTRAP | `STATUS_BREAKPOINT` (`int3`, reported at the instruction's address as Windows does) or `STATUS_SINGLE_STEP` (the trap flag) |

  The oracle settles each exact address and flag.
- **The fatal path** is D38's and D67's: the exit record in the child, the stderr line in-process, with the code from the table. A fault in host code says "in host code" in its message: it is a minwine bug, never a guest exception.
- **Stack overflow.** The guest stack is fully committed above a single guard page (D36), so a fault in the guard page leaves no room for an exception frame. A fault address in the thread's guard page (recorded per thread in `sys`, not read from the TEB) exits with `STATUS_STACK_OVERFLOW` (0xC00000FD) and no dispatch. Dispatching stack overflow as Windows does needs a larger guard region, which would change the stack layout in `docs/abi.md`, so it moves to later.
- **A thread asked to park** (D72, D75) that faults parks instead of dispatching, so no guest handler runs during process exit.

**Rejected.** Running the dispatcher on the alternate stack, or calling handlers from inside the signal handler: guest code would run on a host stack with the fault signal blocked, and a `longjmp` or `RtlUnwindEx` out of a handler would leave the signal frame behind.

## D77. The unwinder and function lookup (decided before M7)

Answered by the user.

- **The logic lives in `rtl`**, `no_std` and tested on the host, generic over a small fallible memory trait. ntdll implements the trait through `ptr.rs`, and the tests use a mock. The logic covers:
  - the unwind-code interpreter behind `RtlVirtualUnwind`;
  - the `.pdata` binary search;
  - the scope-table walk of `__C_specific_handler`;
  - the dispatch and unwind loops of `RtlDispatchException` and `RtlUnwindEx`, including nested exceptions and collided unwinds.

  ntdll supplies context capture and restore, and the assembly that calls handlers (`RtlpExecuteHandlerForException` and `...ForUnwind`, each with its own handler for the nested and collided cases).
- **Hostile tables.** Unwind data is guest-controlled, so every bad input becomes an error status, never a panic or an endless loop:
  - codes that overrun their count;
  - unknown opcodes or versions;
  - chained unwind info more than 32 deep;
  - reads that fail;
  - frames outside the TEB stack limits or misaligned;
  - an RSP that does not grow from frame to frame;
  - more than 4096 frames.

  The dispatcher then treats the exception as unhandled, and `RtlVirtualUnwind` returns what Windows returns for a bad table. The unit tests include each of these cases.
- **Finding a function's table.** ntdll exports `KiUserInvertedFunctionTable`, a data export in ntdll's `.data`, laid out as Windows 10's: `CurrentSize`, `MaximumSize` (512, which covers the 256-module limit of D46), `Epoch` and `Overflow`, then sorted entries of function table, image base, image size and table size. The runtime loader updates it under the loader lock on every image map and unmap, keeping `Epoch` odd while it writes. `RtlLookupFunctionEntry` and `RtlPcToFileHeader` read it without a lock and retry when the epoch changed. An exception on one thread therefore never waits for a `DllMain` that holds the loader lock on another.
- **Dynamic tables.** `RtlAddFunctionTable`, `RtlInstallFunctionTableCallback`, the growable tables and their deletes keep a list in ntdll under an SRW lock. Lookup consults it after the inverted table misses, as Windows does.

**Rejected.** Walking the PEB loader lists from ntdll: the runtime writes them under its own lock, so a concurrent load would hand an exception on another thread a torn list. A `Local` lookup call per frame would cost a gate hop for every frame unwound.

## D78. No new syscalls: continuing, raising and thread contexts stay in the guest (decided before M7)

Answered by the user. These calls change only the calling thread's own registers, which guest code controls anyway, so none is a `Local` or `Broker` call. M7 adds no syscall numbers and no `nt-abi` decoders.

- **`RtlRestoreContext`, `NtContinue` and `NtContinueEx`** are ntdll assembly. They load the general registers, XMM0 to XMM15, MXCSR and the x87 state, then leave with `iretq`, which sets RIP, RSP and EFLAGS at once in user mode without writing below the target RSP. `RtlRestoreContext` also handles a `STATUS_LONGJUMP` record (D80) and `STATUS_UNWIND_CONSOLIDATE`. The alert argument does nothing, because there are no APCs (D74).
- **`NtRaiseException(record, context, FirstChance)`.** With `FirstChance` TRUE it runs the same dispatch as `KiUserExceptionDispatcher`. With FALSE, which means nothing handled the exception, it logs one line through `MinwineLog` and calls `NtTerminateProcess(-1, code)`. That is what Windows does with no debugger attached.
- **`RtlRaiseException`** captures the context, sets the exception address from its return address and dispatches. If nothing handles the exception, it makes the second-chance call. `RaiseException` (kernelbase) builds the record with at most 15 parameters and the non-continuable flag, then calls `RtlRaiseException`.
- **`NtGetContextThread` and `NtSetContextThread`** work on the calling thread: the pseudo-handle, or a real handle whose `ThreadBasicInformation` client id is the caller's. Get returns the context as of the call's return, and set is a restore. Any other thread gets `STATUS_NOT_IMPLEMENTED`, since reading or setting another thread's context is a non-goal (plan §1). Debug registers read as zero, and setting a nonzero one is `STATUS_NOT_SUPPORTED`.

## D79. Unhandled exceptions, the exit code, threads and host boundaries (decided before M7)

Answered by the user.

- **The Windows layout.** `RtlUserThreadStart` is rewritten in assembly with an exception handler (`.seh_handler`). This is the `__except` that ends every thread, the main one included. Its filter calls the routine registered with `RtlSetUnhandledExceptionFilter`, which kernelbase sets to `UnhandledExceptionFilter` in its `DLL_PROCESS_ATTACH`. `UnhandledExceptionFilter` calls the program's own filter, set with `SetUnhandledExceptionFilter`, which returns the previous filter and keeps it encoded as Windows does.
  - `EXCEPTION_CONTINUE_EXECUTION` resumes the faulting context.
  - `EXCEPTION_EXECUTE_HANDLER`, `EXCEPTION_CONTINUE_SEARCH` (the default action, since there is no debugger and no error reporting) or no filter at all, as in a program without kernelbase, all end the process.
- **The exit.** The handler's body logs `unhandled exception 0x… at 0x…` through `MinwineLog` (so stderr comparisons drop it) and calls `NtTerminateProcess(-1, code)`. The exit code is the exception code (plan M7). As on Windows, the process gets no `DLL_PROCESS_DETACH`, and since nothing is detached, D72's parking is not needed: the broker records the status and the process ends (D67).
- **Other threads.** Each thread already has its own alternate stack, TEB and guest stack (D71), and the handler's per-thread state lives in `sys` thread-locals. An unhandled exception in any thread ends the whole process with its code. If two threads fault at once, the first recorded status wins (D67).
- **Host boundaries.** The runtime calls some guest code from inside a gate call: `DllMain`, TLS callbacks and FLS callbacks (D52). Above those frames lies host code, which has no unwind data. A walk that reaches a return address outside the guest range ends there, and the exception is unhandled at that point: the second chance ends the process with its code. A `longjmp` or `RtlUnwindEx` to a frame beyond a boundary finds no target and raises `STATUS_INVALID_UNWIND_TARGET`. Windows' loader may instead catch an exception raised in `DllMain`; if the oracle shows that it does, this rule is refined then.

## D80. setjmp and longjmp (decided before M7)

Answered by the user.

- ntdll exports `_setjmp`, `_setjmpex` and `longjmp`, as Windows' x64 ntdll does. The buffer is Windows' x64 `_JUMP_BUFFER`: `Frame`, the non-volatile registers, RSP, RIP, MXCSR, the x87 control word and XMM6 to XMM15. `_setjmp(buffer, frame)` stores the frame argument, which mingw passes as `__builtin_frame_address(0)`.
- `longjmp` with a `Frame` of zero restores the buffer directly. Otherwise it calls `RtlUnwindEx(Frame, Rip, record, value)` with a `STATUS_LONGJUMP` record whose first parameter is the buffer. Every `__finally` block and unwind handler in between runs, and `RtlRestoreContext` (D78) takes the registers from the buffer at the end.
- M8's ucrt and vcruntime exports forward to these.

## D81. Unwinding through our own Rust frames (decided before M7)

Answered by the user. An exception can unwind through a guest DLL's frames to a handler above them: a C++ exception thrown from an `InitOnce` callback, a pool work item, an FLS callback or a vectored handler, caught by user code. Windows lets that happen to its own DLLs' frames, and so does minwine.

- Guest DLLs keep their unwind tables. rustc emits them for Windows targets, panic=abort included, and the dispatcher needs them to unwind through ntdll's own frames.
- Unwinding through a Rust frame skips it like a `longjmp`. **The rule:** a guest DLL holds nothing across a call into user code that must be dropped or released for correctness. A lock that a frame holds stays held, as on Windows. The callers into user code are listed in the code where they happen, and the dispatcher itself follows the rule.

## D82. M7 test programs (decided before M7)

Answered by the user. C++ exceptions with llvm-mingw need libc++, libc++abi and libunwind, which need about fifteen CRT symbols, and the CRT is M8.

- **C SEH:** `kernel32-only` programs with `// cflags: -fms-extensions`. `__try` lowers to `__C_specific_handler`, which mingw's `libkernel32.a` imports from kernel32, a forwarder to ntdll as on Windows. A fault meant for a `__try` happens in a `noinline` function called inside it: clang does not implement asynchronous exceptions (`/EHa`), and only call sites are reliably covered.
- **setjmp and longjmp:** mingw's import libraries carry them only for the ucrt. A checked-in `.def` for ntdll's three exports becomes an import library at `cargo xtask guest-progs` time, as the test DLLs' import libraries do.
- **C++:** `kernel32-only` programs linked statically against libc++, libc++abi and libunwind, with a test-side shim (`tests/guest-progs/cxxrt.h`) that provides what they import over kernel32:
  - `malloc`, `calloc` and `free` over the process heap;
  - `abort`, `getenv`, `strcmp`, `memcpy` and `memset`;
  - `fflush` and the `__mingw_*fprintf` functions over `WriteFile`;
  - `___chkstk_ms`, `__guard_dispatch_icall_fptr`, and `_tls_index` from `k32.h`'s TLS directory.

  This exercises the unwinder exactly as libunwind uses it (`RaiseException`, `RtlUnwindEx`, `RtlLookupFunctionEntry`, `RtlVirtualUnwind`). The programs are self-contained, so they run the same under the oracle. They move to the `crt` level when M8 brings the CRT.
- **Cases:**
  - `__try`/`__except`/`__finally`, including faults, `RaiseException`, nesting, filters and continued execution;
  - vectored handlers;
  - `setjmp`/`longjmp` through `__finally`;
  - C++ throw and catch, rethrow and destructors, in the main thread and in a second thread;
  - an unhandled fault in a second thread while the main thread waits, which exits with the code and runs no `DLL_PROCESS_DETACH`.

  Where the pinned Wine differs from Windows, an `oracle = no` self-check covers it (D49). The unwinder's unit tests run against the mock memory, malicious unwind codes included.

## D83. M7 scope defaults (decided before M7)

Answered by the user.

- **Extended context:** the legacy part only. `GetEnabledXStateFeatures` and `RtlGetEnabledExtendedFeatures` report x87 and SSE, so the `InitializeContext`, `CopyContext`, `LocateLegacyContext` and extended-context family works for legacy state. AVX state (`CONTEXT_XSTATE`) moves to later.
- **Windows error reporting** (`RtlReportException`, `RtlReportExceptionEx`, `RtlWerpReportException`): wontfix.
- **`RtlGuardCheckLongJumpTarget`** accepts every target. minwine does not enforce Control Flow Guard.
- Dispatching stack overflow (D76), Windows' possible catching of exceptions in `DllMain` (D79), and reading or setting another thread's context (D78, plan §1) stay outside M7.

## D84. Unhandled exceptions end the process from the search phase (M7)

Answered by the user while M7 was built; refines D79. `RtlUserThreadStart`'s handler calls the registered filter during the search phase, as D79 says. If the filter does not return `EXCEPTION_CONTINUE_EXECUTION`, the handler logs the exception and calls `NtTerminateProcess(-1, code)` right there. It does not return `EXCEPTION_EXECUTE_HANDLER` and unwind to an `__except` block, so no `__finally` block between the fault and the thread's start runs.

This is Windows' behaviour: its default filter ends the process before anything is unwound, so an unhandled exception runs no `__finally` block. Unwinding first, which was planned, would run program code that Windows never runs at that point. The oracle happens to agree (`k32_seh`), but the reason is Windows. `RtlUserThreadStart` therefore no longer has an `__except` block of its own.

## D85. The fault path as built (M7)

Refines D76. `sys::signals` builds the frame of `docs/abi.md` and checks a fault in this order:
1. A fault while delivering is fatal, with the first fault's code and "nested fault".
2. A thread asked to park parks.
3. A thread that is not armed is fatal, as under D38.
4. A fault in host code (`IN_HOST`, or RIP outside the guest range) is fatal with "in host code".
5. A signal with `si_code <= 0`, sent with `kill` or `tgkill` rather than raised by an instruction, is fatal with "not a fault".
6. A fault address in the guard page is `STATUS_STACK_OVERFLOW`, fatal.
7. Only then is the instruction decoded (`int 0x29`, privileged instructions) and the frame placed. A frame outside the guest range is fatal ("bad stack"), and one that would reach the guard page is a stack overflow.

The reason goes into the exit record's message, and `fault_line` prints it.

- **Floating-point state.** The `CONTEXT`'s `FltSave` is the kernel's FXSAVE image with its last 96 bytes zeroed: Linux keeps its XSAVE magic there, and Windows keeps that part reserved. The handler resets the x87 control word and MXCSR in the signal frame. When the frame carries an XSAVE header, it also sets the x87 and SSE bits of `xstate_bv`, or `XRSTOR` would load their init state (control word 0x37F) instead of 0x27F.
- **Segments** in the `CONTEXT` are Windows' values: CS 0x33, SS, DS, ES and GS 0x2B, FS 0x53.
- **Integer overflow.** `INT_MIN / -1`, and any quotient too large for its destination, raises `#DE`, which Linux reports as `FPE_INTDIV`, the same as a division by zero. Windows reports `STATUS_INTEGER_OVERFLOW` for it; the pinned Wine reports `STATUS_INTEGER_DIVIDE_BY_ZERO`. minwine decodes the faulting `div` or `idiv` (`F6`/`F7` `/6` `/7`, with prefixes, REX, ModRM, SIB, displacements and RIP-relative operands, 15 bytes at most) and reads its divisor: a register from the signal context, or memory through the handler's guarded fetch. A nonzero divisor is `STATUS_INTEGER_OVERFLOW`, zero `STATUS_INTEGER_DIVIDE_BY_ZERO`. Only the operand size counts (`div cl` with ECX = 0x100 divides by zero). A memory divisor is read only inside the guest range; a GS override adds the GS base (`arch_prctl`), and an FS override, the host's TLS, is not followed. When the divisor cannot be read, the fault stays a division by zero, as before. Another thread may change a memory divisor between the fault and the read; the code then follows the value read. Wine disagrees, so `m7_selfcheck` checks it (D87).
- **Arming.** The runtime looks up `KiUserExceptionDispatcher` together with `RtlUserThreadStart` and arms each guest thread (the main one and every spawned one) with it and its guard page `[DeallocationStack, DeallocationStack + 4096)`.

## D86. The dispatcher and unwinder as built (M7)

Refines D77, D78, D80 and D81.
- **Checked reads.** The dispatcher, the unwinder and the scope walk read guest memory only through `Walk`. `Walk` admits the thread's stack (TEB limits), images in the inverted table, the dynamic tables, and the record, context and dispatcher context it was given. Anything else reads as a failure, which ends the walk as a bad table, so a hostile table cannot make the dispatcher fault again. A dynamic table covers its code range, its entry array, and the span of its entries' unwind information, computed when the table is added or grown. JITs put unwind data outside the code range (`k32_dyntable`). `RtlVirtualUnwind` on a bad table returns NULL and leaves the context unchanged.
- **Nested exceptions follow the Windows x64 model:** `NESTED_CALL` marks the frames up to the establisher of the handler that raised, and no frame is skipped. A filter that raises is therefore called again for its own exception: one that always raises recurses until the stack overflows, as on Windows (the WRK's `RtlDispatchException`). `k32_seh` covers a filter that raises once.
- **Smaller choices:**
  - `RtlUnwindEx` ignores its `ContextRecord` argument and unwinds a context of its own;
  - the `UNWIND_CONSOLIDATE` callback is called directly;
  - vectored handlers are at most 64 per list and are called outside the list's lock;
  - `STATUS_NONCONTINUABLE_EXCEPTION` chains the record that was continued, as Windows does.
- **Assembly exports.** Functions written in `global_asm!` (`KiUserExceptionDispatcher`, `RtlCaptureContext`, `_setjmp`, `RtlUserThreadStart`, ...) are exported through a `.drectve` section, since rustc exports only Rust items (D12).
- **Our Rust frames (D81).** `rust_eh_personality` in guest-common returns `ExceptionContinueSearch` instead of trapping, so an exception unwinds through guest DLL frames. `___chkstk_ms` lives there too. `k32_cxx` throws from an `InitOnceExecuteOnce` callback through kernelbase and ntdll frames to user code.

## D87. The M7 test programs as built (M7)

Refines D82.
- **Unwind tables.** `-ffreestanding` makes clang drop the unwind tables of C code, and a non-leaf function without `.pdata` cannot be unwound through, on Windows too. The C SEH programs add `-fasynchronous-unwind-tables`.
- **The build.**
  - `cargo xtask guest-progs` builds `*.cpp` with `$MINGW_CXX` (`x86_64-w64-mingw32-clang++`).
  - It turns each `tests/guest-progs/<name>.def` into an import library `lib<name>.a` with dlltool first: `ntdll_jmp.def` gives ntdll's `_setjmp`, `_setjmpex` and `longjmp`.
  - `k32.h`'s TLS directory keeps C linkage in C++.
- **`cxxrt.h`** provides D82's list and what this libc++ build also needs: `realloc`, `memmove`, `memcmp`, `memchr` (under an assembler name, since C++ declares it as overloads), `strlen` and `__mingw_snprintf`. It also provides the `__imp_` pointers for `__acrt_iob_func`, `_aligned_malloc`/`_aligned_free`, `_assert` and `_beginthreadex`.
- **Cases:**
  - `k32_seh`, `k32_veh`, `k32_jmp`, `k32_cxx` (both threads), `k32_threadfault`, `k32_context`, `k32_dyntable` and three `k32_failfast_*` cases (`__fastfail`, `RaiseFailFastException` with and without a record) match the oracle;
  - `null_deref` keeps its golden.
- **Where the pinned Wine differs from Windows**, `m7_selfcheck` checks Windows' behaviour:
  - Wine never calls vectored continue handlers;
  - Wine does not chain the continued record to `STATUS_NONCONTINUABLE_EXCEPTION`;
  - Wine reports every divide error as `STATUS_INTEGER_DIVIDE_BY_ZERO`, where Windows reports `STATUS_INTEGER_OVERFLOW` for a nonzero divisor (D85). The self-check divides `INT_MIN` by -1 with the divisor in a register and in memory, overflows an unsigned quotient, and divides by a zero byte register (ECX = 0x100) and a zero in memory.

  The self-check also checks the non-goals: another thread's context fails closed with `ERROR_INVALID_FUNCTION`, debug registers read as zero, and setting one is `ERROR_NOT_SUPPORTED`.
- **Not covered by a case.** Stack overflow has no case: the pinned Wine exits with 1 and prints nothing, Windows would dispatch it, and minwine ends the process with `STATUS_STACK_OVERFLOW` (D76).

## D88. M7 scope as built, and M7 done (M7)

Answered by the user while M7 was built.
- **Scope moves.**
  - `RtlKnownExceptionFilter` is undocumented and moves to later.
  - kernel32's `__misaligned_access`, an IA-64 leftover that x64 code never calls, is wontfix.
  - kernel32's `Wer(Un)RegisterRuntimeExceptionModule(Worker)` join ntdll's error-reporting functions as wontfix (D83).
  - ntdll's `RtlCaptureStackBackTrace` is planned for M7, since kernel32's M7 forwarder needs it.
- **Kernelbase.**
  - `RaiseException` keeps at most 15 parameters and only `EXCEPTION_NONCONTINUABLE`.
  - `SetUnhandledExceptionFilter` keeps the filter encoded and returns the previous one.
  - `UnhandledExceptionFilter` turns the program filter's `EXCEPTION_CONTINUE_SEARCH`, or no filter, into `EXCEPTION_EXECUTE_HANDLER`; kernelbase registers it with `RtlSetUnhandledExceptionFilter` at process attach.
  - `RaiseFailFastException` ends the process at once with the record's code, or `STATUS_FAIL_FAST_EXCEPTION` without one.
  - The XState functions report x87 and SSE (`LocateXStateFeature`: `FltSave` with 0xA0 bytes, `Xmm0` with 0x100).
  - kernel32 forwards the vectored handlers and the `Rtl*` names to ntdll, and the Win7-era `*ExtendedContext`/`*ExtendedFeature*` names to ntdll's `Rtl*`, as Windows 10 does.
- **Left for later**, each a place where minwine could match Windows more closely:
  - dispatching stack overflow (D76);
  - AVX state (`CONTEXT_XSTATE`, D83);
  - catching exceptions in `DllMain` (D79);
  - another thread's context (a non-goal, D78).
- **Exit.** The exit criterion is met: C programs with `__try`/`__except`/`__finally` and `setjmp`/`longjmp`, and llvm-mingw C++ programs that throw and catch in two threads, match the oracle (D87). Every gate passes, and conformance runs the M7 cases (`IMPLEMENTED` = 7):
  - `cargo xtask ci`;
  - guest clippy;
  - `cargo xtask guest-dlls --release` and `check-guest-binaries`;
  - `cargo xtask guest-progs`;
  - `cargo xtask conformance --gateway both`, 32 cases, with debug and with release guest DLLs.

## D89. Pivot: a fast runtime, not a sandbox; the new trust model (plan rev. 4, after M7)

Decided by the user after M7.
- **Direction.** minwine becomes a fast, modern 64-bit Windows runtime for real programs and games. Compatibility, performance and breadth come first, in that order. Security isolation is no longer a project goal.
- **Trust model.** A guest program runs with the privileges of the user who started it and can reach anything that user can, as under Wine. minwine contains no security boundary and promises none: not the NT layer, not the DLLs, not the namespace. Anyone who wants isolation wraps the whole process from outside (container, separate user, Flatpak). Argument validation stays, because Windows returns defined errors that programs depend on; it is a correctness property now.
- **Architecture.** One process. NT calls are dispatched in-process on the calling thread, and the NT layer reads guest memory directly through a fault-recovering copy (a bad pointer is still `STATUS_ACCESS_VIOLATION`, never a host crash). The broker crate survives as that internal NT layer and is renamed; `RawCall` decode stays the default path but is no longer mandatory for hot calls. The ring gateway, the guest child, `minwine __guest`, `ProcessVmMemory`, `--gateway`, `--unsandboxed` and dual-gateway testing are removed in M8a. No feature may be held back, or shaped, to keep a process split or an isolation mode possible; an optional external isolation wrapper is "later" and would wrap the whole process.
- **Constraints relaxed.**
  - W^X: RWX memory, W+X image sections and JIT are allowed (M8a).
  - GPU and device access, windows, input and audio are in scope (M9, M10).
  - Application child processes (`CreateProcess`), overlapped I/O, completion ports and APCs are in scope (M9).
  - "Fail closed" becomes "fail visibly": defaults stay `STATUS_NOT_IMPLEMENTED`, logging thunks and NULL from `GetProcAddress`, but a success stub is allowed when a target needs it, recorded as `stub` with a reason in `api/status.txt`. Silent fake success stays forbidden.
  - The virtual FS confinement (`openat2` beneath fixed roots, minimal fixed namespace) becomes a per-user prefix with `C:` in the prefix and `Z:` on the host root.
  - Raw Windows `syscall` instructions become a compatibility feature (Syscall User Dispatch, later), not something to terminate.
- **Kept.** The loader and real PE DLLs, our CRT, SEH and C++ exceptions, threads and the sync engine, API accounting with `api-status --check`/`--strict`, golden tests against the Wine oracle, `unsafe` confined to named modules with `// SAFETY:` comments (host: `sys` plus the direct guest-memory module, named in the M8a entry), and the no-Wine-code rule (D1).
- **Reuse.** Graphics and audio are not reimplemented: DXVK (zlib) and vkd3d-proton (LGPL-2.1, shipped as unmodified upstream DLLs) for Direct3D, FAudio (zlib) for XAudio2, SDL3 (zlib) for windows, input and audio. Each is pinned and gets its own D entry when brought in. Our `vulkan-1.dll` is written from the Vulkan spec, not from `winevulkan`. Adding these is the exception the "host depends only on goblin" rule now allows, still one D entry per dependency.
- **Roadmap.** M9 (sandbox hardening), the escape suite, `docs/seccomp.md` and the security invariants are dropped. New ladder: M8 single-process runtime (M8a) and CRT (M8b); M9 windowing, input, audio and the Win32 breadth around them; M10 graphics; M11 game compatibility.
- **Measuring "faster".** Wine and Proton benchmarks start in M8a: the same guest benchmark programs under minwine, a pinned Wine and a pinned Proton on the same host, medians and spread per commit, microbenchmarks first, then startup, then frame times. A "faster" claim needs a report.
- **Measuring "more complete".** Completeness is the pass count over a declared, versioned target set (`tests/targets/manifest.txt`, plan §5.2), in tiers (`console`, `win32`, `d3d11`, `d3d12`, `vulkan`), each entry with a scripted run and the Proton result as the bar. The first list is chosen with the user before M8a ends.
- **Superseded.** The boundary parts of D1 (NT as a security boundary, W^X), D2's `ptrace_scope` requirement, D62 to D68 (the split, the ring, the benchmark of the ring) and D70 (ring spinning) describe M5 as built and stay as history; M8a removes what they describe. D69's sync engine and D71 to D88 stay, with their ring-slot details replaced in M8a.
- **Rules out.** Reintroducing a broker process or any in-process trust boundary as a default or hidden mode; refusing a compatibility feature because it would weaken isolation.

## D90. NT-layer naming and the mechanical M8a checkpoint (M8a)

The user approved the implementation plan's recommended names: directory
`crates/nt-layer`, Cargo package `nt-layer`, Rust import `nt_layer`, and main
state type `NtLayer`. `gateway` remains the internal decode/dispatch/copy-out
adapter. Its state-access helper is `with_nt_layer`; runtime construction is
`runtime::nt_layer`.

This first checkpoint is a rename, not the completed single-process pivot.
The ring, bootstrap, thread slots, memory adapter, namespace and CLI options
remain until their replacement checkpoints pass. `Class::Broker` remains an
internal routing label; syscall names, numbers, argument layouts and guest
behavior do not change. Existing D entries and completed M0–M7 descriptions
remain historical records.

`check-nt-layer-deps` replaces `check-broker-deps`. It retains the prohibition
on production dependencies on `loader`, `pe` and `goblin` as a layering rule:
NT object/file semantics do not need the PE parser or loader's API-set table.
It is not an isolation or security boundary. Tests must exercise both direct
and transitive forbidden dependencies so a renamed/missing root manifest
cannot silently disable the check.

The legacy `Policy` hook currently has `AllowAll` as its production
implementation and a normalized-path denial test. It is retained unchanged
in the mechanical checkpoint; removal of containment-only policy belongs in
the namespace checkpoint. Handle access masks, sharing checks and NT argument
validation remain required Windows semantics, independently of that hook.

## D91. M8a benchmark scaffold and common-workload protocol (M8a)

Benchmark orchestration moves to `xtask/src/bench.rs`. Until the transport
checkpoint, plain `cargo xtask bench` retains the D68 historical benchmark,
explicitly labelled as such; it is not a Wine/Proton comparison.

`tests/bench/manifest.txt` declares stable workload ids and separates `ready`,
`pending` and `deferred` workloads. A ready workload has a guest executable
and a positive operation count. `printf` is deferred until M8b, not a zero
timing. `bench --check` validates the manifest without requiring guest tools.
`bench --smoke` runs ready workloads under minwine, validates their standard
Windows imports, exit status and strict `MWBENCH 1` result records, and keeps
stdout/stderr, commands, binary hashes and host/revision metadata. It uses
release CLI builds and runner-owned directories, with a bounded launch.
Smoke results are protocol/correctness evidence, not statistical comparisons.

The first common workload batches `NtQueryInformationProcess` for the current
process's basic information, checking the returned PEB and process id against
the TEB on every iteration. Timings include these checks. It uses only Windows
NT exports, not minwine-private calls; the same immutable PE artifact can run
under all three engines. The record carries operation count, elapsed QPC
ticks, frequency and a completed-work checksum. Zero/invalid durations,
wrong work counts, extra output and malformed records fail validation.

This does not select or approve Wine/Proton pins, launch/server lifecycle,
statistical defaults or regression thresholds. Those decisions and real
three-engine results remain M8a requirements. Target-set approval is separate
and also remains open; no target results are inferred from benchmark smoke.

## D92. Claimed-range guarded copies (M8a)

`sys::guest_copy::GuestAccess` is the safe capability for copying bytes to
and from the process's immutable claimed guest interval. It cannot be made
from arbitrary numeric bounds: construction requires `mm`'s successful
collision check. Claims must be within the fixed low guest interval (D26),
not an arbitrary high host interval. The range alone is not sufficient for
ownership: Linux could place a later host allocation in an unmapped hole.
`sys::mm` therefore records the actual mappings it owns in a separate ledger.
Copies take a read lease over covered mappings; unmap/replacement takes the
write lease, and removes uncertain ownership on failure. Protection and
decommit also require a lease. A reused hole is never treated as guest storage,
even inside the numeric interval. This is a Rust ownership rule, not isolation
from guest code. Native guest execution retains its existing ABI/trust contract.

The wrapper checks overflow, guest bounds and separation of the entire host
slice from the claimed range. It creates no references to guest storage.
Only an audited assembly routine accesses it. The host slice remains borrowed
for the duration of the call. The mapping lease excludes unmap/host reuse until
the copy finishes, but does not exclude concurrent protection changes: actual
kernel permissions and SIGBUS still decide whether the copy completes. This
is not a VA-manager page-permission probe. No VM lock or reservation query is
needed, avoiding recursive locking in `LinuxHost` operations. The sys ledger
never calls back into runtime or holds a lock across an NT wait; the handler
never accesses it. The lease's cost belongs in measured benchmarks, not a
speculative attempt to bypass ownership checks.
`guest_mem::DirectMemory` delegates to this capability without any unsafe
code or lint exception. `VecMemory` and the NT decode/copy-out interface stay.

Empty copies succeed at every address, including null and `u64::MAX`, without
probing or requiring thread setup. Nonempty copies on an unprepared thread
return an error; they never attempt an unguarded access. Each copying thread
must hold `signals::install_fault_handlers()`'s alternate-stack guard, with
signal dispositions and constant-initialized, destructor-free native TLS
ready before the first access. Main-thread loading needs this setup before
SEH arming. Worker setup must cover teardown copies as well as guest entry.

The primitive is SysV x86-64 `rep movsb`: RDI/RSI advance, RCX counts remaining
bytes, other callee-saved registers and the stack are unchanged, DF is cleared
on entry and return, and EAX returns 0 (complete) or 1 (fault). It accesses
exactly the requested bytes, with no aligned over-read. A partial read or
write returns a memory error (`STATUS_ACCESS_VIOLATION` at the NT boundary);
already copied bytes are not rolled back or exposed as a successful count.

The signal fixup requires a synchronous SIGSEGV (MAPERR/ACCERR) or SIGBUS
(ADRALN/ADRERR/OBJERR), RIP exactly at the copy instruction, and the current
thread's active-copy descriptor. Fault address, remaining count and both
cursor registers must agree with the guest operand and host buffer. Host-side
buffer faults are fatal even at that instruction. Only RIP changes, to a
fixed recovery label; there is no unwind or longjmp. The wrapper clears TLS
on both normal and error returns. Reentrant copies are refused without
overwriting the outer descriptor; signal-handler instruction fetch and frame
construction do not use this primitive.

The active flag is a lock-free native TLS atomic, set before descriptor writes
so reentrant entry is refused even during publication. Compiler fences bracket
the assembly call; the handler reads the descriptor only at the exact REP PC,
after publication is complete. Clearing the flag invalidates any stale fields.

Nested SEH delivery is checked first and remains fatal. Copy fixup precedes
unarmed/host-code rejection and parking: the copy can run during startup or
under a runtime lock, so it must return to release locks before the ordinary
gate/entry safe point parks. All other fault and shutdown rules remain.
The fixup path allocates nothing, takes no locks and initializes no TLS.

This checkpoint switches local runtime copies and the in-process gateway;
the remote adapter remains only for the still-required ring comparison until
the separate startup/transport checkpoint removes it. It does not change
thread slots, bootstrap, namespace, RWX policy or the terminal-status contract.

## D93. Typed startup and slot-free in-process lifecycle (M8a)

The NT layer owns synthetic client IDs, the main-thread object, standard
handles, namespace, thread objects and start gates. It returns typed startup
identity and thread registrations. The runtime owns the VM, images, process
parameters, PEB/TEBs, guest and host stacks, host threads, TLS, clock and
teardown. A shared gateway owns the NT layer; gateway and runtime share the
same `Arc<dyn GuestMemory>`. The runtime's self-reference remains weak.

In-process setup does not encode/decode a bootstrap or publish its PEB through
a private guest call. Thread registration and rollback use typed host methods,
not scratch-buffer replies or transport slots. Synthetic IDs remain monotonic
and independent of transport numbering. There is no inherited 256-thread ring
limit on this path; actual allocation/host-thread failures remain errors.
Suspended start gates, wait cancellation, TLS/DLL notifications, loader-lock
reentrancy, last-thread exit and explicit versus abrupt process detach retain
D69 and D71–D88's behavior. Blocking start gates run outside the NT-layer lock.
Rollback of a registration is a host operation, independent of the access
rights requested for the guest's handle.

The old ring path remains a temporary comparison path until full conformance
passes. Its wire setup, slot allocator and release markers are legacy-only;
they are not used by in-process startup or registration. They are deleted in
the next transport checkpoint, not preserved as an alternative architecture.

Each host guest-thread body catches Rust panics outside the gate as well as
inside it. A panic wakes the process waiter with `STATUS_INTERNAL_ERROR`,
without calling back through a possibly locked gateway. No unwind crosses
guest frames. This is a one-run-per-host-process CLI runtime: global guest VA
and signal state are not a reusable embedding API. On startup failure,
process-wide guest mappings are reclaimed by process exit; thread creation
failures must roll back their registration, handles and guest allocations.

## D94. Dedicated full-status descriptor (M8a)

The user selected an optional inherited descriptor (`--status-fd N`) for the
ring-free runtime's complete 32-bit terminal status. It carries one versioned,
machine-readable record, including fatal faults and host panics. Normal runs
remain quiet; guest stdout/stderr and the Unix low-eight-bit exit behavior
remain unchanged. Launchers must distinguish an absent/invalid record and a
host signal death from a reported NT status. SIGKILL cannot produce a record.

The first implementation is limited to `--gateway=inproc` during the staged
migration. Supplying it with the ring gateway is a usage error; the legacy
ring record stays until the separate transport-deletion checkpoint.

**Framing.** One 16-byte binary record: bytes 0..4 are ASCII `MWST`; offsets
4 and 6 contain little-endian u16 version (1) and record size (16); offsets
8 and 12 contain little-endian u32 terminal kind and full NTSTATUS. Kinds are
1 guest termination/entry return/last-thread exit, 2 fatal signal handler,
3 host panic, and 4 startup failure. Kind describes the reporting path: an
NTSTATUS raised by guest exception dispatch can be kind 1. Startup failures
with an NT error retain it; other host/loader failures use
`STATUS_UNSUCCESSFUL`. Existing Unix startup-error codes 1/2 remain intact.

**Descriptor.** N is an integer >= 3 naming an inherited writable pipe/FIFO
with O_NONBLOCK already set. Reject a blocking or read-only descriptor, a
regular file, device or socket, duplicates of the option, and invalid numbers.
Options stop at the exe as before. Validation failure, malformed CLI arguments
and unsupported gateway combinations are usage errors without a record.
The CLI retains its own F_DUPFD_CLOEXEC duplicate until process exit; it does
not close the inherited original or alter its flags. The launcher must keep
the shared open-file description nonblocking, dedicate the pipe to this run,
and close its own write ends after spawn to observe EOF. This is a one-run
CLI facility, not a reusable embedding API.

**Selection and publication.** A lock-free u64 CAS selects the first terminal
kind/status across NT process termination, last-thread exit, runtime setup
failure, fatal handlers and host panics. A separate atomic permits one
publication attempt of the selected value. Its single nonblocking write is
16 bytes, below PIPE_BUF; no retries, allocations, formatting, Rust stream
locks, NT-layer mutex or gateway calls occur in publication. SIGPIPE is
ignored explicitly so a closed reader yields EPIPE. A full/closed channel or
interrupted/failed publication does not change the selected exit status.
A fatal interruption during the publication attempt, or SIGKILL, may leave
no record; never manufacture a status from an absent record or Unix low byte.
Readers must validate magic, version, size, kind and exact length, and inspect
host wait status separately: WIFSIGNALED is host signal death even if a record
was already observed. Normal/fatal/panic Unix exits use the selected low byte.

The in-process CLI's panic hook selects/publishes STATUS_INTERNAL_ERROR and
exits the host process immediately, without running guest detach or unwinding
across guest frames. Fatal diagnostics use a separately opened nonblocking
stderr description, without Rust's stderr mutex; failed/short diagnostics are
best effort. The optional status pipe is separate from guest stdout/stderr.
Regular redirected diagnostic files still have ordinary filesystem latency.

## D95. Synchronous data I/O outside the NT-layer mutex (M8a)

Read/write/flush and file position/size updates resolve owned objects under
the NT-layer lock, then execute as blocking operations after releasing it.
Streams have separate locks; opens of the same host inode share an I/O mutex
so concurrent independent append handles cannot overwrite each other, while
duplicated handles retain their shared file position. Acquiring these I/O
locks also happens outside the NT-layer mutex. Range-lock state has its own
short-held mutex, never held during a host syscall. Guest diagnostic lines
are counted/sanitized under the NT lock and written outside it.

Outstanding I/O retains the resolved object, not a numeric handle that can be
reused. Last-handle close releases byte-range locks by counting live handles,
not Arc references from pending operations. Shutdown does not need to join or
cancel a blocking host read/write: threads in these operations count as in
host calls for parking, and the one-run CLI exits the entire host process.
The gateway rechecks whether a thread is still served before copying a late
I/O reply to the guest. This applies to the common adapter used by both
migration gateways. Namespace/metadata operations retain their existing
synchronous filesystem behavior; this checkpoint removes the indefinite
stdin/full-pipe and data-flush lock dependency, not all host filesystem
latency.

## D96. Remove the transport after direct-path validation (M8a)

D93–D95's validated startup, terminal-status and blocked-I/O checkpoints allow
removing the migration path. `minwine run app.exe` now runs directly in one
host process, with host threads for guest threads and one shared NT gateway.
Remove ring mappings/workers/counters, fork/exec bootstrap, pidfd/parent-death
orchestration, remote `ProcessVmMemory`/`process_vm_*`, slot allocation and the
slot gateway factory. Generic futex, park, signal and thread support stay.

`__guest`, `--gateway` and `--unsandboxed` are removed. Before the executable,
retired options produce clear usage errors; arguments after it remain guest
arguments. Ordinary runs have no sandbox warning. `--status-fd` applies to the
sole run path with D94's framing and ownership unchanged. The launcher must
use host wait status for external signal deaths; there is no broker to turn a
SIGTERM into a synthetic Unix code. Abrupt faults/signals/panics can leave the
current temporary work directory behind because process exit runs no cleanup;
persistent prefixes are the next separate namespace checkpoint.

Private setup syscall numbers 39, 60 and 61 are retired, never reused; raw
calls return STATUS_NOT_IMPLEMENTED. PEB publication, thread registration,
rollback and suspended start gates use only typed host APIs. `MinwineLog` and
fail-visible import thunks remain useful runtime facilities. Public NT syscall
numbers, decoding, guarded copies and output/orphan handling are preserved.

Conformance/CI and benchmark smoke use the default runtime without a transport
selector. Plain `cargo xtask bench` now runs common protocol smoke, as does
`--smoke`; the D68 transport runner/workload are removed. D68's recorded
measurements remain history, not new Wine/Proton comparisons. Delete only
transport-specific corruption/orphan/broker-death tests; retain generic crash,
argument, full-status, thread, TLS, cancellation and shutdown coverage.
M8a remains incomplete after this checkpoint.

The final source audit also removes the pool's ring-derived 128-worker clamp.
Pools honor their configured maximum; minimum-worker startup returns
STATUS_INSUFFICIENT_RESOURCES if host spawning fails instead of retrying
forever. The default maximum remains 500.

Deletion stress exposed an existing shutdown race: a heap worker can be
parked inside an address-wait bucket while waking a waiter, leaving that
bucket locked. The exiting thread holds the heap lock before stopping the
other threads, then hangs when unlocking it tries to wake through that
abandoned bucket. After NtTerminateProcess(NULL) stops the other threads,
RtlExitUserProcess now discards their wait-table nodes and locks before
releasing the heap/PEB locks and running process detach. It never acquires
abandoned bucket locks. This is only valid after stopping the other threads;
normal address waits and wakeups retain their synchronization.

## D97. Persistent prefixes and the C:/Z: namespace (M8a, checkpoint 5)

- Default prefix: `$HOME/.local/share/minwine/prefix`, independent of XDG_DATA_HOME;
  `--prefix DIR` selects another persistent directory. Missing, empty or
  relative HOME is an error without an explicit prefix. No runtime cleanup
  deletes a prefix. Directory creation is idempotent across invocations.
- C: maps to `drive_c`; Z: maps to `/`. Initial cwd is the executable's real
  directory, translated to C: when inside drive_c, otherwise Z:. Image,
  command line, DLL search and PEB/LDR names use this same translation.
  Host paths must be representable as Windows UTF-16 paths; reject invalid
  UTF-8 and Windows-invalid components instead of lossy conversion.
- Initialize Windows/System32, Windows/Temp, Users/<name>/AppData/Local/Temp,
  ProgramData and Program Files. A Windows-compatible USER supplies <name>,
  otherwise use minwine. USERNAME/USERPROFILE/TEMP/TMP reflect this layout;
  --env remains the final case-insensitive override. Host library variables
  stay in the host environment and are not copied into the Windows block.
- On ordinary launches, install missing minwine DLL names from the build's
  guest/system32 directory using complete temporary copies and atomic
  no-replace links. Existing names (including case variants and user DLLs)
  are retained, never refreshed or overwritten. An installed prefix can run
  without the build DLL directory. --system32 DIR remains an explicit
  development overlay at C:\Windows\System32, bypassing installation; use it
  to test newer/debug builds without changing installed files.
- --work-dir DIR retains its explicit C:\work overlay and initial cwd.
  Without it there is no artificial app/work mount or temporary work tree.
  --keep is accepted as a deprecated no-op with a diagnostic: prefixes always
  persist. Options still stop at the executable.
- Ordinary openat follows host symlinks, including targets outside drive_c.
  Remove the containment-only Policy hook and root write restrictions;
  NT access masks, sharing, dispositions and file semantics remain enforced.
  NT dot components remain invalid; DOS normalization resolves them first.
  Unsupported streams remain STATUS_OBJECT_NAME_INVALID. Exact Linux spelling
  wins, otherwise choose the smallest bytewise case-insensitive match.
  Cache directory name lists using inode/device and nanosecond mtime/ctime;
  validate on lookup and invalidate after runtime mutations. External changes
  refresh the list. The namespace is not a security boundary.
- Conformance owns explicit disposable prefixes, puts exe/support DLLs in
  drive_c/app and uses the C:\work override. Pin its historical guest env
  explicitly, also in the oracle, to keep existing goldens. Benchmark and CLI
  fixtures likewise use runner-owned prefixes. No arbitrary prefix is cleaned.
  New namespace probes use only disposable fixture data. This checkpoint does
  not complete M8a or implement CRT, RWX/cache or benchmark comparisons.

The namespace audit found that the old NT layer validated ShareAccess bits but
never enforced conflicts. This checkpoint adds symmetric read/write/delete
sharing checks over live file objects by host device/inode, including narrowed
duplicates and C:/Z:/symlink aliases. Attribute-only opens do not participate.
A denied overwrite leaves contents intact; truncation happens only after the
sharing check. NtDeleteFile and replacement rename also check sharing. See
[Microsoft's NtCreateFile contract](https://learn.microsoft.com/en-us/windows-hardware/drivers/ddi/ntifs/nf-ntifs-ntcreatefile).
This remains per minwine process: neither sharing nor the existing byte-range
locks coordinate independent invocations or native Linux opens. Cross-process
NT object coordination remains future work. Host rename across filesystems
returns STATUS_NOT_SAME_DEVICE. The existing current-directory/LDR storage
bounds remain; overly long module names are rejected instead of silently
truncating PEB/LDR names. No syscall or structure layout changes.

Drive discovery and volume helpers also enumerate/accept C: and Z:.
NtQueryObject names use HarddiskVolume1 for C:, HarddiskVolume2 for Z:;
those native names can be reopened. Final-path DOS/NT/no-volume formatting
uses the handle's logical drive instead of always prepending C:. The existing
synthetic volume information is retained; Linux mount/subvolume topology is
not exposed. Normalized final paths still use the recorded logical file name;
resolving symlink targets to a different final DOS name remains unsupported.
The new oracle case checks volume roots and volume-relative name suffixes:
Wine sees this checkout as a separate Btrfs mount and may strip that mount
prefix for VOLUME_NAME_NONE. No host mount paths enter goldens. See
[GetVolumePathName](https://learn.microsoft.com/en-us/windows/win32/api/fileapi/nf-fileapi-getvolumepathnamew).

## D98. RWX memory, W+X images and instruction-cache flushing (M8a, checkpoint 6)

Supersedes the W^X parts of D35 (`sys::mm` refusing write+execute), D36
(`Protect` without W+X values), D48 (`HEAP_CREATE_ENABLE_EXECUTE` refused)
and plan M1/M2 (`pe::parse` rejecting W+X sections), as D89 scheduled.

- **Protections.** `PAGE_NOACCESS`, `READONLY`, `READWRITE`, `WRITECOPY`,
  `EXECUTE`, `EXECUTE_READ`, `EXECUTE_READWRITE` and `EXECUTE_WRITECOPY` are
  all representable, and the VA manager, the local NT handlers, the host
  mapping (`PROT_READ|PROT_WRITE|PROT_EXEC`) and the mock host carry them
  unchanged. Rounding, reservation/commit accounting, old-protection output
  and the other failure statuses are unchanged. `PAGE_GUARD`, `PAGE_NOCACHE`
  and `PAGE_WRITECOMBINE` are still refused with
  `STATUS_INVALID_PAGE_PROTECTION`: Windows accepts them, but they are not
  emulated (deferred, as before). A host policy that refuses W+X mappings
  (SELinux `execmem`, PaX) surfaces as a host failure, `STATUS_NO_MEMORY`.
- **Private memory** takes `PAGE_EXECUTE_READWRITE` in
  `NtAllocateVirtualMemory` (reserve and commit) and `NtProtectVirtualMemory`.
  Both write-copy values stay refused there with
  `STATUS_INVALID_PAGE_PROTECTION` (`ERROR_INVALID_PARAMETER` from
  VirtualAlloc/VirtualProtect, as the oracle shows).
- **Image and mapped memory** take both write-copy values. Write-copy is a
  reported protection only: writable image pages are host-mapped read-write
  (read-write-execute for `PAGE_EXECUTE_WRITECOPY`) with no sharing to copy
  from. Windows reports a written write-copy page as `PAGE_READWRITE` /
  `PAGE_EXECUTE_READWRITE` afterwards; minwine keeps reporting the write-copy
  value. Tracking the first write needs per-page write faults and is
  deferred; `k32_rwx` queries image pages only before writing them.
- **Images.** `pe::parse` accepts W+X sections; overflow, overlap, bounds,
  alignment, relocation and import validation are unchanged. A W+X section
  maps `PAGE_EXECUTE_WRITECOPY` (host RWX), as Windows reports it; the image
  allocation protection stays `PAGE_EXECUTE_WRITECOPY`. The runtime's own
  memory (import thunks, PEB, LDR, TLS) keeps its RW-then-RX discipline and
  tests still assert none of it is W+X: allowing RWX does not make anything
  RWX that the program did not ask for. Pages without execute or write
  access keep faulting as under Windows DEP (access violation kind 8 for
  an instruction fetch, 1 for a write); `k32_rwx` checks both.
- **Heaps.** `HEAP_CREATE_ENABLE_EXECUTE` is accepted; such a heap commits
  every segment, growth step and large block `PAGE_EXECUTE_READWRITE`.
  Other heaps, the process heap included, stay `PAGE_READWRITE`.
  `IsBadWritePtr` and `IsBadCodePtr` count `PAGE_EXECUTE_READWRITE`.
- **`NtFlushInstructionCache`** returns `STATUS_SUCCESS` for the current-
  process pseudo handle and `STATUS_INVALID_HANDLE` for any other handle.
  The base and length are not validated, probed or touched: a NULL base
  (whole process), a zero length and any range succeed. On x86-64 there is
  no cache maintenance to do: instruction fetch is coherent with stores, and
  the processor detects stores to code the same thread is about to execute
  (Intel SDM vol. 3, "Handling Self- and Cross-Modifying Code"; AMD APM
  vol. 2, "Self-Modifying Code"). Guest code runs natively on the host CPU,
  so this is the behaviour Windows x64 programs get there. Wine also does
  nothing, but accepts any handle. Like the other `Local` memory calls,
  a real (duplicated) handle to the current process is not accepted yet;
  Windows accepts one with `PROCESS_VM_WRITE`. All of them gain real process
  handles together with M9's process objects. Range edge cases are checked
  only against the oracle, which accepts everything; no Windows host was
  available to check them.
- **Cross-thread contract.** A writer stores the code, may flush, then
  publishes it with any synchronizing operation (an event, a release store);
  the executing thread acquires that publication before jumping to the
  code. That holds for new code and for code the other thread ran earlier
  (`k32_rwx` republishes 200 versions to a worker). Rewriting code another
  thread may be executing *at that moment* needs the program's own protocol,
  as on Windows: suspend the thread (as hooking libraries do), or have the
  executing thread run a serializing instruction after the publication, as
  the SDM recommends. `NtFlushInstructionCache` does not serialize other
  CPUs. `membarrier(MEMBARRIER_CMD_PRIVATE_EXPEDITED_SYNC_CORE)` would, but
  it sends IPIs on every call and gives programs a guarantee they cannot
  rely on under Windows, so it was rejected.

No syscall numbers, classes or structure layouts change.

## D99. Common benchmark workloads, the comparison runner, and target-set timing (M8a)

Extends D91. Decided with the user on 2026-10-27: finish M8a on Windows
APIs, conformance and performance; choose games only when minwine can run
them.

- **Workloads** (`tests/bench/manifest.txt`, schema 2). Each is a CRT-less
  guest program importing only standard ntdll/kernel32 exports. The same
  byte-identical exe runs under every engine. A new `timing` column says
  who measures:
  - `guest`: the program times a fixed batch with `QueryPerformanceCounter`,
    validates every operation's result and prints the protocol 1 line,
    whose checksum must equal the operation count. Batches include loop and
    validation overhead. `nt-query` (100,000 `NtQueryInformationProcess`
    calls), `file-open-read-close` (20,000 cycles on a 4096-byte fixture
    the runner writes, every read compared with the pattern),
    `heap-alloc-free` (200,000 alloc/free pairs on the process heap in
    batches of 64 over six size classes), `critical-section` (2,000,000
    uncontended enter/leave), `critical-section-contention` and
    `srw-contention` (four threads, parked before timing, 1,000,000
    exclusive acquisitions in total), `event-ping-pong` (20,000 round trips
    through two auto-reset events), `qpc` (1,000,000 calls, checked
    monotonic) and `seh-throw-catch` (20,000 `RaiseException` caught by
    `__except` one frame up).
  - `host`: `startup-entry` writes `MWBENCH 1 startup-entry entry` at its
    CRT-less entry point and exits. The runner measures launch to the first
    stdout byte (`entry-ms`) and launch to exit (`lifetime-ms`). It is
    labelled entry, not CRT `main`; `printf` stays deferred to M8b.
- **Runner.** `cargo xtask bench [--engines minwine,wine,proton] [--wine
  PATH] [--proton PATH] [--warmups N] [--samples N] [workload...]` builds
  the release CLI, release guest DLLs and the guest programs, then runs
  `warmups + samples` rounds (default 5 + 30). Each round launches every
  workload once per engine, in an engine order rotated per round. Launches
  are fresh processes. stdout goes to a pipe drained by a thread that
  timestamps the first byte; another thread blocks in `wait` and
  timestamps the exit, so nothing is polled. Every launch has a timeout
  (60 s, 600 s for an engine's first launch). A descendant that keeps
  stdout open after the exit is an error. stdout is validated strictly
  for every engine; stderr only for minwine (Wine and Proton write their
  own diagnostics there). Any failed launch or invalid output ends the run
  with its logs and no summary: a failure is never a fast result.
- **Engines.** minwine: `minwine run` with a run-owned prefix, the build's
  `--system32` and a `--work-dir` holding the fixtures. Wine: a run-owned
  `WINEPREFIX`, the oracle's environment (no display, `WINEDEBUG=-all`, no
  Gecko/Mono, `C.UTF-8`, UTC). A persistent `wineserver -p` is started
  before `wineboot -i` and before timing, so every Wine sample sees a warm
  server; it is stopped at the end. Proton: its `proton run` script with
  run-owned `STEAM_COMPAT_DATA_PATH` and a stand-in
  `STEAM_COMPAT_CLIENT_INSTALL_PATH`, no Steam; its first (warmup) launch
  creates the prefix. The Proton adapter is tested only as a command line
  until a Proton build is pinned.
- **Statistics and output.** Metrics: `ns-per-op` (guest batch), `entry-ms`
  and `lifetime-ms`. Per workload, metric and engine over the measured
  samples: median, quartiles (linear interpolation), IQR, unscaled MAD,
  p95, min, max, and the engine's median over minwine's (above 1, minwine
  is faster). A run writes `target/bench/<commit>[-dirty]/<host>/<run>/`:
  `metadata.txt` (revision and dirty state, host, CPU, toolchain, CLI,
  DLL, workload and fixture hashes, each engine's resolved program, hash,
  version, environment and server mode, governor/EPP/boost, load,
  `/dev/ntsync`, warmups, samples, order and timeouts), `samples.tsv` (every
  value, warmups marked), `summary.tsv`, `report.md`, and every launch's
  command, stdout, stderr and status. Nothing machine-wide is changed.
- **Not decided yet.** The Wine and Proton pins (until then reports say
  `pinned=no`), the durable per-commit results store, and regression
  thresholds. There is no performance gate until a noise baseline exists
  on a controlled host. CI keeps running `bench --smoke`, a protocol check
  of every ready workload under minwine.
- **Target set.** The list is chosen with the user tier by tier, once
  minwine can run that tier: `console` from the M8b corpus, `win32` before
  M9's exit, `d3d11`/`d3d12`/`vulkan` in M10. `tests/targets/manifest.txt`,
  its runner and the Proton baselines are created with the first tier that
  needs them. M8a no longer requires target-set v1. This replaces the
  "chosen before M8a ends" rule of plan §5.2 and plan step 8 of D89's
  M8a work.

## D100. API targets across the whole ladder and the finished-milestone check (M8a)

- `api/scope.txt` targets cover the whole milestone ladder, `M0` to `M11`
  (D89: M9 windowing, input and audio; M10 graphics; M11 game
  compatibility). `M12` and above, leading zeros and sub-milestones such as
  `M8a` are refused: CRT work stays `M8`. `api-status --target M10` filters
  by them, and `api/STATUS.md` lists every milestone of the ladder for the
  core tier and the targets in use for the later tier.
- `--strict`, which CI runs, now also refuses a core-tier export that
  targets a finished milestone (up to `conformance::IMPLEMENTED`, now M7)
  but is still missing. This enforces docs/api-coverage.md's rule that a
  milestone is done only when everything targeting it is tested or
  explicitly moved. A stub is an explicit, recorded state and passes.
- The check found 20 functions M4 had kept since it closed: kernelbase-
  hosted API set functions that M4's broad globs (`*File*`, `Virtual*`,
  `*TimeZone*`, `GetSystemTime*`) caught, plus `IsApiSetImplemented`. As in
  D60, they are moved by explicit rules ahead of the M4 globs:
  `GetFileVersionInfo*` and `VerFindFile*` to M8 with D60's resource work,
  `VirtualAlloc2*`, `VirtualAllocFromApp`, `VirtualProtectFromApp`,
  `VirtualUnlockEx`, `PathCchRemoveFileSpec`,
  `GetSystemTimeAdjustmentPrecise`, `EnumDynamicTimeZoneInformation`,
  `GetDynamicTimeZoneInformationEffectiveYears` and `IsApiSetImplemented` to
  later. M4 now has no missing function. No later-tier DLL gets an M9–M11
  rule yet; those milestones plan their own.

## D101. Wine and GE-Proton pins, the Proton launch, and the bench-results branch (M8a)

Decided with the user on 2026-10-27: Proton is GE-Proton, Wine is a pinned
11.20 tarball (updated when needed), and results go to a `bench-results`
branch.

- **Pin.** `tests/bench/engines.txt` pins **GE-Proton11-7** (published
  2026-09-16): the x86_64 release archive's URL, its single top-level
  directory and the SHA-512 GloriousEggroll publishes with it. It is the
  newest release over two weeks old; 11-8 to 11-11 came out in quick
  succession within the last two weeks. `cargo xtask bench-engines`
  downloads the archive, checks the SHA-512, unpacks it in a fresh
  directory, checks the top-level directory and that the `version` file
  names the release, and only then moves it to
  `target/bench/engines/GE-Proton11-7/` with a marker holding the pin line.
  A verified directory is reused. Changing the pin is a new D entry.
- **Launch.** `proton run` goes through Proton's `steam.exe`, which expects
  a running Steam client: headless, without Steam, it waited until the
  10-minute timeout without starting the program. `proton runinprefix`
  runs the program with Proton's Wine, prefix setup and environment
  (ntsync, its DLL overrides, protonfixes) without that bridge, so the
  adapter uses it. No Steam Runtime container is used: GE-Proton runs
  directly on this host, like the plain Wine engine. A game that needs the
  Steam API bridge is a target-set question, not a microbenchmark one.
  Starting a Steam client in the background would also make `run` work,
  but it adds a client process (and its updates) to every measurement for
  nothing these workloads use.
- **Server.** As for Wine, the run creates Proton's prefix untimed
  (`runinprefix cmd /c exit`), waits for that server to exit, and starts a
  persistent `files/bin/wineserver -p` for `compatdata/pfx`; every sample
  sees a warm server, and teardown stops it.
- **Wine pin.** Plain Wine is **wine-11.20**, the oracle's version (D17):
  Kron4ek's vanilla upstream build `wine-11.20-amd64.tar.xz` (no staging
  patches; WineHQ itself publishes only sources and distribution packages).
  The release publishes SHA-256 digests only, so the pinned SHA-512 was
  computed from the archive after its SHA-256 matched. `bench-engines`
  checks it like the Proton archive and that the unpacked `bin/wine
  --version` prints `wine-11.20` beside a `bin/wineserver`; the run checks
  the version again. It runs on the host's libraries, like the installed
  Wine. Moving to a newer Wine is a pin-line change, logged here or in a
  new entry.
- **Pinned flag.** `bench` defaults to minwine, Wine and Proton, and Wine
  and Proton default to their pinned engines. A `--wine`/`$WINE` or
  `--proton`/`$PROTON` program counts as pinned only if it is the pinned
  one. Each engine's `pinned=` line in `metadata.txt` and the report header
  say which engines are pinned.
- **Results store.** `cargo xtask bench-publish [RUN]` adds a run to the
  orphan branch `bench-results` through a worktree at
  `target/bench-results`, creating the branch on first use. A run is
  `results/<commit>/<host>/<run>/` with `metadata.txt`, `samples.tsv`,
  `summary.tsv`, `report.md` and `final-conditions.txt`; launch logs stay
  local. `index.tsv` gets one line per run with each engine's pin. Only
  complete runs of a clean commit are accepted, and a run is published
  once. The branch is committed locally; pushing it is the user's step.
- **Clean means no tracked changes.** Untracked files (local notes,
  scratch) are not part of the commit, so they don't mark a run `-dirty`
  and are left out of the recorded `git status`. `.codegraph/daemon.pid`,
  which the codegraph daemon rewrites, was tracked by mistake; it is now
  untracked and ignored with the daemon socket.

## D102. The installed znver4 Wine build is the Wine reference (from M8b)

Decided with the user on 2026-10-27, after the M8a comparison of record.
The pinned vanilla wine-11.20 (D101) and the installed wine 11.20 measured
very differently (startup 44.1 vs 3.84 ms, SEH 694 vs 3201 ns). The
installed one is CachyOS's `cachyos-extra-znver4/wine 11.20-1.1`, built
for `x86_64_v4` (znver4), and is what this host actually runs. It becomes
the Wine reference as installed; the difference is not investigated.

- `bench` uses the installed `wine` again and records its package
  (name, version, repository, architecture) and file hashes in
  `metadata.txt`, and the report labels it a znver4 build. The vanilla pin
  leaves `tests/bench/engines.txt`; Proton stays GE-Proton11-7.
- The published M8a comparison (vanilla Wine, D101) stays as published.
  Later comparisons of record use the installed build. A change of the
  installed Wine package is recorded with the run, not as a new entry.

## D103. The C runtime: crates, imports, exports and API set resolution (M8b)

Decided with the user on 2026-10-27. The CRT uses only what Rust itself
provides (`core`), no third-party crate or C code: relibc was considered
and rejected (POSIX ABI and behaviour, `long` and `wchar_t` of the wrong
size, nightly only, its POSIX symbols would leak into the export table),
and so was the `libm` crate.

- **Crates.** `crates/crt` is `no_std` with no `unsafe`, shared with the
  guest workspace like `rtl` (D48) and unit-tested on the host. It holds the
  logic that needs no guest state: the printf and scanf engines,
  `strto*`, the argv parser, text-mode translation, time conversion and
  math. `guest-dlls/ucrtbase` and `guest-dlls/vcruntime140` hold the
  exports and the process state. Guest pointers stay confined to `ptr.rs` /
  `imports.rs` (D11). The CRT uses no `alloc` crate: every allocation is an
  explicit heap call.
- **Imports.** ucrtbase imports ntdll and kernelbase, as Windows' ucrtbase
  reaches kernelbase through `api-ms-win-core-*`. vcruntime140 imports
  ntdll and ucrtbase. Preferred bases are those of `docs/abi.md`.
- **API sets.** `api-ms-win-crt-*` already map to `ucrtbase.dll` in the
  10.0.19045 schema (`api/apiset.txt`). The loader takes an API set host
  from System32 only (`host_name`), so an app-local `ucrtbase.dll` behind an
  API set is ignored, as on Windows 10, where the system UCRT always wins.
  `vcruntime140.dll` and a directly named `ucrtbase.dll` follow the normal
  search order (application directory first), so an app that ships
  Microsoft's `vcruntime140.dll` runs it over our ucrtbase, as on Windows.
- **Variadic functions.** Stable Rust cannot define a C-variadic function,
  and UCRT mostly does not need one: its headers inline `printf` and
  friends as calls to `__stdio_common_v*` with a `va_list`, which on Win64
  is a pointer to 8-byte argument slots. The few variadic exports that are
  called with a variable count (msvcrt's printf family, `_cprintf`,
  `_execl`…) get a `global_asm!` thunk that spills RCX, RDX, R8 and R9 to
  the home area and passes the address of the first variadic slot (Win64
  passes variadic floats in the integer registers too). Exports with one
  optional trailing argument (`_open`, `_sopen`) are ordinary functions:
  that argument is in its register either way.
- **Mem functions.** `memcpy`, `memmove`, `memset`, `memcmp` and `strlen`
  exist once, as guest-common's `global_asm!` symbols (D11). ucrtbase and
  vcruntime140 export them with `.drectve` `-export:` directives, as
  forwarders are emitted (D12); guest-build gains that form.
- **Not covered here.** vcruntime140's C++ exception support
  (`__CxxFrameHandler3`/`4`, `_CxxThrowException`, `__current_exception*`)
  gets its own entry when it is built: FH3 first, because Rust MSVC
  programs use it (hexyl), FH4 when a corpus program needs it.
  `__C_specific_handler` is a forwarder to ntdll's (M7).

## D104. UCRT process state: startup, exit, threads, heap and errors (M8b)

Behaviour follows Microsoft's documentation of the UCRT. Where it is
silent, a guest program under the oracle settles it, and where Wine
disagrees with documented Windows behaviour the case is a self-check
(`oracle = no`, D49).

- **Initialization.** ucrtbase's `DLL_PROCESS_ATTACH` sets up the heap
  handle, the FLS slot for per-thread data, the low-level descriptors 0 to
  2 from the standard handles, the stream table and the "C" locale. argv
  and the environment are built when the image's startup code asks for
  them (`_configure_narrow_argv`, `_initialize_narrow_environment` and their
  wide forms), as in UCRT.
- **argv.** The rules of "Parsing C command-line arguments" (Microsoft
  Learn), applied to `GetCommandLineA`/`W`. `_crt_argv_unexpanded` is what
  programs ask for by default. With `_crt_argv_expanded_arguments` (mingw's
  `_dowildcard`, MSVC's `setargv.obj`; xz uses it) each argument after the
  program name that holds `*` or `?` becomes the files it matches, with
  the pattern's directory part, or stays as it is if none match
  ("Expanding wildcard arguments", Microsoft Learn). Matches are sorted
  without ASCII case so the order does not depend on the host directory.
  A failed `_configure_*_argv` cannot be relied on to stop startup: mingw's
  startup ignores its result.
- **Environment.** The CRT keeps its own narrow and wide copies, made from
  `GetEnvironmentStringsW` (narrow with the ANSI code page). `getenv`
  searches the copy case-insensitively, and `_putenv` updates both copies
  and the OS environment.
- **Exit.** `exit` runs the `atexit`/`_onexit` table (filled through
  `_crt_atexit`) last-in first-out, then ucrtbase's terminators, flushes
  every stream and calls `ExitProcess`. `_cexit` does the same cleanup
  without exiting, and `_c_exit` neither. `_exit`/`_Exit` skip the cleanup.
  `quick_exit` runs the `at_quick_exit` table only. DLLs run their own
  tables (`_initialize_onexit_table`, `_register_onexit_function`,
  `_execute_onexit_table`) from their static CRT code. `abort` raises
  `SIGABRT`; without a handler it takes `_set_abort_behavior`'s report-fault
  path, which on Windows 8 and later is a fast fail. Exact exit codes are
  checked by self-check cases.
- **Threads.** `_beginthreadex` and `_beginthread` create the thread through
  a CRT start routine that sets up the per-thread data, calls the user
  function and ends with `_endthreadex`/`_endthread`. `_beginthread`'s
  handle is closed when the thread ends.
- **Per-thread data** lives in an FLS slot whose callback frees it, so
  threads not created by the CRT are covered. It holds `errno`,
  `_doserrno`, the `strtok`/`wcstok` contexts, the `rand` state (per thread
  in UCRT), the `gmtime`/`localtime`/`asctime` buffers, the `strerror`
  buffer and, with `_configthreadlocale(_ENABLE_PER_THREAD_LOCALE)`, the
  thread's locale.
- **Heap.** `malloc` and friends use the process heap, which
  `_get_heap_handle` returns, as in UCRT. A zero-byte request becomes one
  byte. Failure sets `ENOMEM` and, with `_set_new_mode(1)`, calls the new
  handler first. `_aligned_*` keep their own header in front of the block.
- **Errors.** `errno` values are Windows' (`EINVAL` 22, `ERANGE` 34,
  `EILSEQ` 42…). OS errors map to `errno` with Windows' table, checked under
  the oracle. An invalid parameter calls the thread's handler, else the
  global one (`_set_invalid_parameter_handler`). The default ends the
  process with `__fastfail(FAST_FAIL_INVALID_ARG)`, as UCRT's does: fail
  visibly, never a silent return.

## D105. UCRT low-level I/O and streams (M8b)

- **Descriptors.** A table of descriptors over HANDLEs, with flags for
  open, text mode, append, device, pipe and end of file, and the text
  encoding (ANSI, UTF-8, UTF-16LE). It grows on demand to 8,192 entries.
  `_open`, `_read`, `_write`, `_lseeki64`, `_close`, `_commit`, `_setmode`,
  `_get_osfhandle`, `_open_osfhandle` and `_isatty` (`GetFileType` is
  `FILE_TYPE_CHAR`) work on it.
- **Text mode** (the default, `_fmode`): writes turn LF into CR LF, and reads
  turn CR LF into LF and treat Ctrl+Z as end of file, as documented.
  `_O_U8TEXT`, `_O_U16TEXT` and `_O_WTEXT` are added when a program needs
  them. How narrow text reaches a console handle is settled with a guest
  program when the first program depends on it.
- **Streams.** UCRT's `FILE` is opaque (`_Placeholder`). Programs reach the
  standard streams only through `__acrt_iob_func(0..2)`, so the layout is
  ours. The stream table has 512 entries by default (`_getmaxstdio`) and
  grows up to `_setmaxstdio`'s limit. Each stream has a critical section
  (`_lock_file`).
- **Buffering.** A stream gets a 4,096-byte buffer on first use. `setvbuf`
  changes mode and buffer. Per Microsoft's documentation, stdout and stderr
  are flushed when full, and after each library call when they write to a
  character device. Everything is flushed at `exit` and at ucrtbase's
  `DLL_PROCESS_DETACH`, never at `_exit`.
- **File names.** Narrow names are converted with the ANSI code page, or
  with UTF-8 when the current locale's code page is UTF-8, as UCRT does
  (D107).

## D106. printf, scanf and floating-point formatting (M8b)

- **Entry points.** The engines implement `__stdio_common_vfprintf`,
  `_vsprintf`, `_vsnprintf_s`, the `_s` and `_p` (positional) variants,
  the wide forms and `__stdio_common_v*scanf`. Each takes UCRT's 64-bit
  options word. Output goes to a sink (a locked stream, a counted buffer,
  a counter) with no allocation. The buffer variants follow the
  `LEGACY_VSPRINTF_NULL_TERMINATION` and `STANDARD_SNPRINTF_BEHAVIOR`
  bits. mingw's startup sets printf options `0x24`
  (`LEGACY_WIDE_SPECIFIERS | STANDARD_ROUNDING`) and scanf options `0x2`.
- **Format specifications** are Windows': the `h`, `l`, `ll`, `L`, `w`,
  `I`, `I32`, `I64`, `j`, `z` and `t` sizes; `%s` and `%c` in the wide
  functions mean wide under `LEGACY_WIDE_SPECIFIERS` and narrow without it
  (`%S` the opposite, `%hs`/`%ls` explicit); `%Z`; `%p` as 16 uppercase hex
  digits; `%n` off unless `_set_printf_count_output` turns it on, otherwise
  an invalid parameter. `long double` is `double`.
- **Floating-point digits come from `core::fmt`**, which produces the exact
  decimal value at any precision (`{:.1100}` of 5e-324 is exact) and rounds
  ties to even. That is what UCRT does with `STANDARD_ROUNDING` (Windows 10
  2004 and later, programs built with VS2019 16.2+ or mingw) under the
  default round-to-nearest mode, and it is the fast path. Without the bit
  (older MSVC builds) exact ties round away from zero, and with the bit a
  non-default MXCSR rounding mode is honoured. Both slow paths take the
  exact expansion from `core::fmt` and round it in our code.
- **Our code also does** `%g` style selection and trailing-zero removal,
  `%a` from the bits, two-digit minimum exponents (three with
  `LEGACY_THREE_DIGIT_EXPONENTS`), `inf`, `nan`, `nan(ind)` and `nan(snan)`
  (uppercase for `%E`, `%F`, `%G`, `%A`), and the msvcrt spellings
  (`1.#INF`, `1.#QNAN`, `1.#IND`, `1.#SNAN`) under
  `LEGACY_MSVCRT_COMPATIBILITY`. The decimal point is `.` in every locale
  D107 accepts.
- **Parsing.** `strtod`, `atof` and scanf's float conversions scan C's
  syntax themselves (white space, sign, decimal and hexadecimal forms,
  `inf`, `infinity`, `nan`, `nan(chars)`, and where parsing stopped). The
  decimal digits are handed to `core`'s correctly rounded parser, and
  hexadecimal floats are converted exactly by our code. Integer
  conversions are our own.
- **Tests.** Host unit tests in `crates/crt` cover the engines. Dedicated
  floating-point goldens come from a guest program under the oracle. Where
  Wine's output differs from documented Windows output (for example
  `nan(ind)` or the legacy rounding), those lines go to a self-check case
  instead (D49).

## D107. M8b scope answers: math, locales, msvcrt.dll, the corpus (M8b)

Amended by D193 (ucrtbase names).

Answered by the user on 2026-10-27.

- **Math accuracy.** `core` on stable 1.97 has no `sqrt`, `floor`, `sin` or
  any other libm function, and the windows-gnu `compiler_builtins` exports
  none, so every math function is our own, in `crates/crt`. Results must be
  within 1 ulp, checked on the host against glibc's libm over edge cases
  and many random inputs. Functions IEEE 754 or C specify exactly are exact:
  `sqrt` (the `sqrtsd` instruction), `fma`, `floor`, `ceil`, `trunc`,
  `round`, `nearbyint`, `rint`, `fmod`, `remainder`, `frexp`, `ldexp`,
  `modf`, `fmin`, `fmax`, `fdim`, `copysign` and `nextafter`. A function
  where 1 ulp is impractical (Bessel functions near their zeros) gets a
  documented bound in its own entry. Algorithms come from the literature,
  and polynomial coefficients are derived by our own documented tooling,
  not copied from fdlibm, musl or glibc. The oracle's math is Wine's, not
  Windows', so goldens print math results rounded (`%.15g`).
- **Locales.** `setlocale` accepts `"C"`, `""` (the user default,
  `English_United States.1252`, consistent with the ANSI code page 1252 of
  D48) and the code-page forms `.1252`, `.UTF-8`, `.UTF8` and `.utf8`. Any
  other name returns NULL, which is valid Windows behaviour and visible.
  The "C" locale's multibyte and ctype behaviour above 0x7F is checked
  under the oracle.
- **msvcrt.dll** is part of M8b, after the ucrtbase core: zstd, 7za and
  Lua (4 of the 11 corpus binaries) need it. It is our own DLL with its own
  state (heap, `errno`, the public `_iob` layout of 48-byte `FILE`s, legacy
  printf formats), reusing `crates/crt`, at the preferred base
  `0x3FF8_0500_0000`. Only the functions the corpus imports move to M8 in
  `api/scope.txt`, and `msvcrt.dll` leaves `docs/known-dlls.txt` when ours
  ships. It gets its own entry when work starts.
- **Corpus growth.** Programs are proposed by the agent and approved by the
  user before anything is downloaded, across the CRT flavors. The corpus
  runner, its run descriptions and the oracle goldens are decided with
  that list.

## D108. Contended critical sections spin before counting in, and wake only sleepers (M8b)

`critical-section-contention` (four threads, `InitializeCriticalSection`,
`SpinCount` 0) took 155.2 ns per enter/leave pair at 27a683f against Wine's
74.0. Counting the work per pair (a temporary counter, removed): 0.7 to
0.96 acquisitions went through `RtlpWaitForCriticalSection`, 0.14 to 0.22
slept (`NtWaitForAlertByThreadId`, each paired with an
`NtAlertThreadByThreadId` gate call) and 0.57 to 0.75 `Leave`s took the
wait table's bucket lock to wake nobody. The wake itself was not a gate
call; the cost was the convoy: once one waiter is counted in `LockCount`,
it never returns to -1, so every later `Enter` counts itself in and waits
for a token, and the bucket lock is fought over on every pair.

- **Spin before counting in.** `Enter` on a held section, on a
  multiprocessor and not by the owner, polls `LockCount` (a read, then the
  exchange only when it is -1) up to `SpinCount` times, or 256 times when
  `SpinCount` is 0. A thread that gets the section during the spin never
  touches `LockCount`'s waiter count, the token or the wait table. Windows
  spins only when `SpinCount` is non-zero (`InitializeCriticalSectionAndSpinCount`);
  with 0 it counts in at once. The default spin is a timing difference
  only, bounded (about a few microseconds), and does not exist on
  uniprocessors. Ownership, recursion, `TryEnterCriticalSection`, the
  `SpinCount` APIs and the `LockCount`/`RecursionCount`/`OwningThread`
  values of an owned or free section are unchanged. A thread that is
  still spinning is not yet in `LockCount`, exactly as with a non-zero
  `SpinCount` on Windows. Windows guarantees no order among waiters
  (`EnterCriticalSection`); counted-in waiters are still woken first in,
  first out, and spinners cannot pass them, because `LockCount` stays
  above -1 while anyone is counted in.
- **Wake only sleepers.** The high half of `LockSemaphore` counts the
  waiters asleep on the token word (its low half). A waiter adds itself
  with one atomic add on the whole word and sleeps only if that add saw no
  token; `Leave` adds its token the same way and calls
  `RtlWakeAddressSingle` only if the add saw a sleeper. Both are
  read-modify-writes of one word, so either the waiter sees the token or
  `Leave` sees the waiter: no wake is lost. `LockSemaphore` was never a
  handle here (it holds the token count since M6), so its high half being
  non-zero while threads sleep changes nothing a program could rely on.
- **The free path stays short.** `Enter` on a free section is one read and
  one `lock cmpxchg`, with the held case out of line; `compare_exchange_i32`
  and `load_u32` in `guest_common::ptr` are `#[inline]` so they reach ntdll
  inlined.

After the change, per million pairs: about 20 to 30 acquisitions counted
in and 10 to 15 sleep and alert gate pairs. Quick runs (`--warmups 2
--samples 10`, minwine only): contention 156.0 ns (IQR 13.4) before,
32 to 34 ns (IQR about 4) after; uncontended `critical-section` 8.58 ns
before, 8.14 to 8.18 ns after. Without the sleeper count the contended case
measured 41 to 42 ns, and a further spin on the token after counting in
gained nothing, so it was not kept. No conformance case is added:
results a program can observe do not change; `k32_locks` already covers
contended sections with and without a spin count.

## D109. The performance counter is read from the TSC in user mode (M8b)

`qpc` (1,000,000 `QueryPerformanceCounter` calls, each checked monotonic)
took 79.2 ns per call against Wine's 56.3. Counting (a temporary counter,
removed): every call was one gate round trip, 1,000,002 gate calls by the
millionth `NtQueryPerformanceCounter`. Replacing only the host's clock read
(`Instant::now` and a `u128` division, about 21 ns in a host
microbenchmark) by `lfence; rdtsc` and a multiply (about 13 ns) measured 67
ns per call: about 54 ns of the 79 is the round trip itself (the stub, the
gate's stack switch and register saves, the dispatcher's thread-locals, the
`RawCall` copy, decode, the output `Vec` and copy-out) and about 25 ns the
clock. A cheaper clock read alone could not reach Wine; a cheaper gate for
every call is a separate question for `docs/abi.md`, not taken here.

Windows 10 reads the counter in user mode: `RtlQueryPerformanceCounter`
uses `rdtsc`/`rdtscp` and the counter fields of `KUSER_SHARED_DATA` when
they enable it, with the TSC frequency fixed at boot, and the kernel's
`NtQueryPerformanceCounter` returns the same counter. minwine now does the
same.

- **Host.** At process start the time base checks that the TSC is invariant
  (`CPUID.80000007H:EDX[8]`) and is the kernel's clocksource
  (`/sys/devices/system/clocksource/clocksource0/current_clocksource` is
  `tsc`: the kernel has checked that all CPUs' TSCs agree). If so, it takes a
  TSC/`CLOCK_MONOTONIC` pair (the midpoint of the tightest of four `lfence;
  rdtsc`, `clock_gettime`, `lfence; rdtsc` brackets, about 20 ns wide) at
  start and another when 2 ms have passed, on the clock thread. From those
  it fixes `counter = (tsc * Scale >> 64) + Offset` (`Scale` the 100 ns
  units per cycle as a 0.64 fraction), with `Offset` chosen so that the
  counter at the second pair is the `CLOCK_MONOTONIC` count read there.
  Until then, every `CLOCK_MONOTONIC` read of the counter and the switch
  itself hold one mutex, so no value read before the switch is later than
  the first one after it. From then on `NtQueryPerformanceCounter`, the
  interrupt time and the tick count of `KUSER_SHARED_DATA` all come from
  that one function and cannot
  drift apart. The rate is fixed, like Windows' TSC frequency: eight
  calibrations measured -5.6 to +4.8 ppm against `CLOCK_MONOTONIC` over
  500 ms. The process origin and the 10 MHz frequency are unchanged.
- **Shared page.** The host then writes `Scale` and `Offset` at
  `KUSER_SHARED_DATA + 0xF00`, past the end of Windows' structure, and a
  non-zero `Sequence` last. The layout and the reader are those of
  Hyper-V's reference TSC page, which Windows reads the same way: sequence 0
  means no mapping, and a reader retries if the sequence changed during its
  read. The runtime writes it once; a later remapping would need no guest
  change. Windows' own fields (`QpcBypassEnabled`, `QpcShift`, `QpcBias`)
  stay zero: their formula `(tsc + QpcBias) >> QpcShift` divides only by a
  power of two, which cannot give 10 MHz from this TSC, and zero there
  sends a program that reads them itself to the system call.
- **Guest.** `ntdll!RtlQueryPerformanceCounter` (and through it
  `kernelbase!QueryPerformanceCounter`, as on Windows, and
  `RtlGetInterruptTimePrecise`) reads the mapping, `lfence; rdtsc`
  (`guest_common::ptr::rdtsc_ordered`) and computes the counter with the
  same `kuser_shared_data::qpc_from_tsc` as the host, so the guest never
  returns a value the host would not. Without a mapping (the first 2 ms of
  every process, a TSC that is not invariant or not the clocksource, a
  failed calibration) it calls `NtQueryPerformanceCounter` as before.
  `NtQueryPerformanceCounter` itself is unchanged: still a gate call,
  still the probe, the status and the optional frequency.
- **Output pointer.** The counter is written in user mode, as on Windows:
  an output page that is reserved or read-only now raises
  `STATUS_ACCESS_VIOLATION` instead of returning FALSE. The pinned Wine
  returns TRUE for any pointer. A null or misaligned pointer still takes
  the system call and returns FALSE with `ERROR_NOACCESS`, as before. The
  new `k32_qpc` case (`oracle = no`, D49) checks the faulting pages, the
  counter's monotonicity on one thread across the switch and between two
  threads handing values to each other, and the rate against `Sleep`.

Quick runs (`--warmups 2 --samples 10`, minwine only): `qpc` 79.55 ns
(IQR 0.87) before, 14.06 to 14.08 ns (IQR 0.07 to 0.14) after;
`startup-entry` 1.98 ms to entry. The TSC is not watched after start: if
the kernel's watchdog later moves the clocksource off the TSC, the counter
stays on it.

## D110. Engine waiters poll their outcome before they sleep (M8b)

`event-ping-pong` (two threads, two auto-reset events, one `SetEvent` and
one `WaitForSingleObject` on each side per round trip) took 2783.6 ns per
round trip (IQR 189.6) against Wine's 2144.2. Counting per round trip
(rusage of the run and a temporary counter, removed): 4 gate calls (two
`NtSetEvent`, two `NtWaitForSingleObject`), 2 sleeps (40,004 voluntary
context switches for 20,000 trips) and so at least 4 futex calls (each
waiter's condvar wait, each signaller's `notify_one`). Timing points on
the critical path of one hand-over (temporary, removed; about 1.4 µs with
their own overhead):

- **Wake-up, 0.86 to 1.09 µs:** from the signaller's `notify_one` to the
  waiter's return from the condvar with the engine lock held again.
- **Waiter to gate exit, 0.13 µs:** dequeue, the reply, the NT-layer lock
  for the shutdown check, copy-out.
- **Gate and guest, 0.12 to 0.15 µs:** gate return, `WaitForSingleObject`'s
  return, `SetEvent`, gate entry.
- **Signal, 0.19 µs:** decode, the NT-layer lock, handle lookup, the engine
  lock, `set_event` and `wake` up to the notify.

The signaller's `notify_one` itself (the `FUTEX_WAKE`) took 0.26 to 0.30
µs. About 70% of the hand-over was the host waking a sleeping thread; the
gate is not the problem, and leaner bookkeeping could save at most a
fraction of the 0.3 µs it costs.

- **Poll before sleeping.** On a multiprocessor
  (`available_parallelism` above 1), a waiter that is queued and not yet
  satisfied releases the engine lock and polls an outcome word for up to
  2 µs, about what a sleep and wake-up cost, before it takes the lock
  again and sleeps on its condvar as before. Windows does not spin on
  dispatcher objects (the waiter enters the wait state and the signaller
  readies it); this is a timing difference only, bounded, and absent on a
  single processor.
- **The signaller hands over the outcome.** Satisfying a waiter now
  dequeues it at once and publishes `index` and `abandoned` in the word
  (release store, under the engine lock); the waiter reads it with no
  lock. Only a waiter marked as sleeping (set and cleared under the
  engine lock around its condvar wait) gets a `notify_one`, so a polling
  waiter costs its signaller no system call.
- **Semantics are unchanged.** Which waiter is satisfied, with which
  index, and the state change (auto-reset, semaphore count, mutex owner
  and abandonment) are still decided by the signaller under the engine
  lock, as before. A polling waiter is queued exactly like a sleeping one:
  it is satisfied in FIFO order, a `PulseEvent` releases it, a wait-all
  stays atomic. Cancellation (D72) reaches a polling waiter when the poll
  ends, at most 2 µs later; a timeout can be overrun by as much, far below
  Windows' wait granularity of a timer tick.

After the change a run makes 15 to 40 voluntary context switches instead
of 40,004, and its system time drops from about 23 ms to about 2 ms. Quick
runs (`--warmups 2 --samples 10`, minwine only): 2722.1 ns (IQR 116.9)
before, 967.1 ns (IQR 16.3) after. Budgets from one 32-poll round to 8 µs
measured 960 to 1000 ns, so 2 µs leaves margin for a slower partner
without burning more; restricted to one CPU (no poll) the run measured
2163 ns. No conformance case is added: nothing a program can observe
changes. `ntdll_sync`, `k32_threads` and `k32_locks` pass (five runs
each), the ntsync differential tests still match, and two engine tests
are new: a satisfied waiter is dequeued by its signaller, and a
20,000-trip ping-pong with finite timeouts, sometimes slower than the poll,
loses no wake.

## D111. Proton is outside M8b; the installed Wine is the only reference (M8b)

Decided with the user on 2026-10-28. The M8b benchmark task plan
named two reference engines for its benchmark: the installed znver4 Wine
(D102) and the pinned GE-Proton11-7 (D101). GE-Proton11-7 is not installed on
this host, and the user has said Proton is not needed at this stage.

- Task 23 measures `minwine,wine` only. Its three-engine command, its Proton
  run, and its missing-engine prerequisite are removed from the plan.
- The M8b comparison of record is the two-engine report. D102 is unchanged:
  the installed Wine is the reference.
- The Proton pin (`tests/bench/engines.txt`), the `bench` default engine list
  and the Proton handling in `xtask` are not changed by this decision. Removing
  them is a separate change, to be made only if the user asks for it.
- The published M8a comparison (D101) stays as published.

## D112. The M8b corpus runner contract and oracle workflow are approved (M8b)

Approved by the user on 2026-10-28 as written in the M8b task plan
Task 02. Nothing in this entry changes an executable, a golden or a result.

**Functional matrix.** The starting matrix in Task 02 is approved: one or more
functional runs for each eligible executable, with the workloads listed there.
It is not approved as final argument vectors or fixture bytes. Those are written
down and approved in a later decision before any golden is recorded (Task 05).
Weaker substitutes, such as `--version` alone, are not accepted.

**Runner schema.**

- Cases live in `tests/conformance/<case>/`. New corpus cases use `corpus-` IDs
  and `source = corpus`; an absent `source` means `guest-progs`.
- `args = ...` keeps its current behavior. Repeatable `arg = ...` lines give
  lossless vectors. Mixing `args` with `arg` is rejected. Trimming and empty
  argument representation are defined when the parser is written (Task 03).
- Repeatable case-local input mappings copy a relative fixture path to a
  relative work path. App companions are declared through `files`, keeping
  nested paths. The corpus directory is never copied recursively.
- Optional `timeout-seconds` defaults to 60. The same bound applies to Wine and
  minwine. Wine setup and server shutdown are bounded separately.
- Manifest parsing keeps the five existing columns and accepts trailing
  `needs=M<n>` metadata. Unknown metadata, duplicate records, unsafe relative
  paths and malformed hashes fail validation. DLL and data companions never
  become executable cases.
- `conformance --corpus` runs every eligible corpus case before M8 finishes.
  Missing files, cases or goldens fail in that mode. Default conformance keeps
  its current milestone behavior until M8 exits.
- After M8 exits, default conformance includes eligible corpus cases and fails
  on missing assets. CI distinguishes an unavailable corpus job from a passing
  one. It never downloads binaries implicitly.

**Comparison policy.** The default compares exit status, stdout, stderr and the
full resulting work tree. Undeclared extra work files are differences. A
product's unavoidable variable bytes need a narrow, explicit comparison policy
proposed to the user before use; generic output scrubbing is not allowed.
SQLite database bytes and compiler artifacts need a determinism check first.

**Exclusion policy.** A case may be excluded only with `needs=M<n>` metadata,
naming the owning future milestone and a rationale recorded in a decision. A
case is not excluded merely because it fails. No exclusions are approved now.

**Oracle workflow.** Goldens come only from `cargo xtask oracle <case>` (Task 05).
Each capture is repeated into a temporary location and compared for determinism
before it is accepted. The record keeps executable and companion hashes, the
oracle executable and version, the command, the fixture revision, and the
capture result. Expected output is never typed or synthesized by hand. D49
divergences use small purpose-built guest self-checks, not a blanket exemption.
D102 changes the benchmark reference only; it does not authorize changing the
oracle Wine version or regenerating unrelated goldens.

## D113. The M8b corpus run descriptions and goldens are approved (M8b)

Approved by the user on 2026-10-28 as proposed in `docs/m8b-corpus-runs.md`.
The approval covers the 19 case descriptions (exact arguments, fixtures,
companions and stdin), the fixture bytes with their SHA-256 values, the
default comparison, and the three open items as proposed: glslang `out.spv` is
compared byte for byte, `sqlite3` runs on `:memory:`, and the Python bundle
uses its explicit companion list.

The fixtures are committed under `tests/conformance/corpus-*/`, and every case
has `source = corpus` and `since = M8`. The goldens were recorded with
`cargo xtask oracle` under `wine-11.20`, and two independent captures were
identical. All 19 recorded exit 0.

The first minwine baseline under `cargo xtask conformance --corpus` passed 0 of
19 cases. The later M8b closure and approved corpus exclusions are recorded in
D209 and D211. The baseline results are not a pass criterion.

Scope conflict, not resolved here: `api/scope.txt` assigns `msvcrt.dll` to the
later tier as a whole, while D107 and Task 07 build an msvcrt subset in M8b.
Task 06 or 07 must move the subset explicitly with the user (Task 19).

## D114. Seven kernel32 gaps move into M8b (M8b)

Decided on 2026-10-28 at the user's request, from the corpus import table (see
`target/m8b/imports/`). The user can overturn any of these.

**Milestone-M4 functions still missing.** `ReadFileEx`, `WriteFileEx` and
`AddDllDirectory` are targeted at M4, which finished, so they are a defect in
M4's exit, not new scope. They are fixed inside M8b, as part of Task 19 (reached
corpus blockers), before Task 24. `ReadFileEx` and `WriteFileEx` complete through
a completion routine delivered as an APC on the calling thread. Task 19 checks
that the runtime's APC path supports this before coding, and records the
Windows completion semantics it implements. `AddDllDirectory` is implemented
through the loader's search list if it has one. If it does not, the function fails
closed with `ERROR_CALL_NOT_IMPLEMENTED` and is recorded as `partial`, and the
gap is closed by Task 19.

**`wontfix` functions the corpus imports.**

- `EnumSystemLocalesW` (imported by ninja and sqlite3) moves from `wontfix` to M8.
  It is an NLS function, and NLS is already M8. It is implemented as a documented
  subset: it enumerates the locales of the D107 accepted-locale contract, and that
  subset is recorded as `partial` with a test. Task 18 implements it. The
  `api/scope.txt` change is applied by Task 21, with this decision as its record.
- `FindFirstStreamW`, `FindNextStreamW` (imported by 7za) and `CancelIoEx` (imported
  by python) also move to M8b, implemented in Task 19. The user chose this on
  2026-10-28 over leaving them `wontfix`. Each is implemented to the Windows
  behaviour, and checked against the oracle where it is observable.

## D115. msvcrt allocates from the process heap; D107 is corrected (M8b)

Decided with the user on 2026-10-28, and reworded on 2026-10-28 after the Task
07 review. D107 says msvcrt has "its own state (heap, `errno`, ...)". The
decision keeps that state separate, and makes msvcrt allocate from the process
heap.

Basis, and what it does not establish:

- `_get_heap_handle` is documented as returning "the handle to the Win32 heap
  used by the C run-time system" (Microsoft Learn). That documents the CRT in
  general. It does not prove which heap `msvcrt.dll`'s `malloc` uses.
- The UCRT (`ucrtbase.dll`) was probed under the pinned oracle Wine (probe
  `target/m8b/probe/heap.c`, linked against `api-ms-win-crt-*`). Its
  `_get_heap_handle()` equals `GetProcessHeap()`, and its `malloc` blocks
  validate in the process heap. That is the observation behind the choice.
- The probe did not link `msvcrt.dll`. The Task 07 review found that msvcrt's
  own blocks are not process-heap blocks under the same oracle (`HeapSize`
  returns -1). Wine's msvcrt uses a separate small-block heap (its 2014 change),
  so Wine is not evidence for Windows here, and Windows' msvcrt was not observed.

Consequences:

- msvcrt's `malloc`, `free`, `realloc` and `calloc` use the process heap through
  ntdll. Its `errno`, `_iob`, descriptors, argv and environment, exit tables and
  locale state stay in msvcrt's own storage.
- Freeing a block with another CRT's `free` is not a promised operation (D107 and
  Task 07), and no test may rely on the heap a block came from.
- The `__dllonexit` self-check (`msvcrt_selfcheck`, D49) must not depend on
  heap placement. Its premise is not established by D115.
- The msvcrt subset and its exports are in `docs/m8b-msvcrt-subset.md`.

## D116. How the D114 gaps are implemented, and what is still missing (M8b)

Proposed with the Task 19 work on 2026-10-28; the user can overturn it.

- **`ReadFileEx`, `WriteFileEx`: not implemented.** The runtime has no APC
  path: `NtReadFile`/`NtWriteFile` reject an event or an APC routine, alertable
  waits are never alerted (D74), and there is no `NtQueueApcThread`,
  `NtTestAlert` or `KiUserApcDispatcher`. Building APC delivery is the plan's
  M9 work (§5), so both stay `stub` until the user decides where it goes.
- **`CancelIoEx` over a new broker call, `NtCancelIoFileEx` (number 75).**
  Every NT-layer request completes in the call that issued it, so nothing is
  ever pending: a file, directory, std stream or `NUL` answers
  `STATUS_NOT_FOUND` (`ERROR_NOT_FOUND`), as Windows does with nothing
  pending; the oracle agrees (`m8b_k32`). Any other object is `STATUS_OBJECT_TYPE_MISMATCH`
  (`ERROR_INVALID_HANDLE`), as Windows references the handle as a file object;
  the pinned Wine answers `ERROR_NOT_FOUND` there, so that part is in the
  self-checking case `m8b_selfcheck` (D49). Known gap, recorded as `partial`:
  Windows also cancels a synchronous request another thread is blocked in (a
  pipe read); that is not done. Real cancellation comes with overlapped I/O.
- **`FindFirstStreamW`, `FindNextStreamW` over `FileStreamInformation`.**
  The virtual FS has no alternate data streams (a `:` in a name is invalid),
  so a file has exactly its unnamed stream `::$DATA` with the file's size, and
  a directory has none (`ERROR_HANDLE_EOF`), as NTFS answers for a directory
  without named streams. The class takes at least 32 bytes
  (`sizeof(FILE_STREAM_INFORMATION)`), and an entry that does not fit ends the
  answer with `STATUS_BUFFER_OVERFLOW`. The pinned Wine has no
  `FileStreamInformation`, so the checks are in `m8b_selfcheck`.
- **`AddDllDirectory` fails closed.** The loader's search list is fixed (the
  application directory, then System32) with no user directories. A path
  that is not absolute is `ERROR_INVALID_PARAMETER` (checked against the
  oracle); an absolute or rooted one fails with `ERROR_CALL_NOT_IMPLEMENTED`
  and the function is `partial`, as D114 says.

## D117. APC delivery stays in M9; ReadFileEx and WriteFileEx stay stub (M8b)

Decided by the user on 2026-10-28, on the blocker recorded in D116. The runtime
has no APC path (no NtQueueApcThread, NtTestAlert or user-mode APC dispatcher),
and the plan puts APC delivery in M9. The user chose not to pull it into M8b.

- `ReadFileEx` and `WriteFileEx` stay `stub`: they fail closed and are not
  implemented with a synchronous substitute. Their completion routines depend on
  APC delivery, which is M9's work.
- The corpus programs that import them (rg, fd, bat) do not call them in the
  recorded workloads, so no corpus case depends on them. A call fails visibly.
- Their scope rule moves from M4 (finished, so it would look like a defect) to M9
  in Task 21, with this decision as its record.
- `CancelIoEx` stays `partial` for the same reason: a synchronous request another
  thread is blocked in is not cancelled until the APC and wait machinery exists.

## D118. msvcrt's startup subset: the first exports of our msvcrt.dll (M8b)

Approved by the user on 2026-10-28. It
covers the nine names `docs/m8b-msvcrt-subset.md` gives Task 07, and nothing
else of msvcrt.

- **The DLL.** `guest-dlls/msvcrt` at the preferred base `0x3FF8_0500_0000`
  (D107), importing ntdll and kernelbase only. Its state is its own statics,
  independent of ucrtbase's; its allocations are process-heap blocks (D115).
  `DLL_PROCESS_ATTACH` builds the narrow environment copy (the OS block
  without its `=` entries, converted with the ANSI code page, as ucrtbase
  does, D104) and initializes the lock table; if either fails, what was done
  is undone and the load fails. The runtime-error text is the stateless part
  and lives in `crates/crt` (`rterr`). The DLL needs no `ptr.rs`: it has no
  unsafe code beyond its imports.
- **`__getmainargs`** builds argv once from `GetCommandLineA` with
  `crt::argv`, the documented rules of "Parsing C command-line arguments"; it
  returns 0, or -1 when argv cannot be allocated, and keeps
  `_startupinfo.newmode` for `malloc`. `doWildCard` is accepted, but
  wildcard expansion is Task 19's, so it has no effect yet. Whether
  Windows' msvcrt keeps the older treatment of `""` inside quotes is not
  checked.
- **`__initenv`** (data, `char **`) stays NULL in msvcrt; a program's startup
  code stores `envp` there after `__getmainargs`, as mingw's and MSVC's
  executable startup code do. **`_commode`** (data, `int`) is 0.
  **`__set_app_type`** stores the type.
- **`__dllonexit(func, &begin, &end)`** appends `func` at `*end` under the
  exit lock (`_EXIT_LOCK1`), growing the process-heap block (doubling,
  between 32 and 512 entries a step), and returns `func`; it returns NULL
  and leaves the table alone when `*end` is before `*begin`, a pointer or
  `*begin` is NULL, the block is not a heap block, or it cannot grow. The
  oracle agrees on refusing `end < begin` (`msvcrt_state`). The pinned Wine
  refuses every table that is a process-heap block its own `malloc` did not
  return, and its grown block is not one `HeapSize` finds in the process
  heap; on Windows the two are the same heap (D115), so the registrations
  are checked in the self-checking case `msvcrt_selfcheck` (D49).
- **`_amsg_exit(n)`** writes `\r\nruntime error R6nnn\r\n`, then
  `- description\r\n` for the numbers Microsoft Learn's "C Runtime errors"
  pages describe (R6002 to R6032), to stderr, and ends the process with exit
  code 255 without the C termination. The oracle agrees on 255; this corrects
  the subset table's "terminates with the given code". Windows shows a GUI
  program's report in a message box; that needs user32 (M9), so the report
  always goes to stderr. Its text is not compared with Windows (the oracle
  writes to the console, and the case compares exit and stdout only).
- **`_lock(n)`, `_unlock(n)`**: 48 recursive critical sections, made at
  attach, one per lock number. The count assumes msvcrt's numbering of 28
  named locks and 20 stream locks; it is not observed. A number outside the
  table is runtime error R6017 ("unexpected multithread lock error") through
  `_amsg_exit`, never an access past the table.
- **`__lconv_init`** returns 0 and sets the "C" locale `lconv`'s eight
  `char` fields from `CHAR_MAX` to `UCHAR_MAX`, which is what startup code
  of a program built with unsigned `char` asks for. The `lconv` itself
  (`"."` and empty strings) is msvcrt's; `localeconv` and the rest of the
  locale work are Task 18's.
- **Shipping.** `msvcrt.dll` stays in `docs/known-dlls.txt` and out of the
  DLLs the CLI installs into a persistent prefix (`crates/cli/src/prefix.rs`)
  until Task 08 ships the declared subset. Conformance passes the built
  System32 (`--system32 target/guest/system32`), so its cases, and corpus
  cases run by name, load this partial msvcrt: an import it lacks binds to
  the loader's fail-closed thunk, as every import of the synthesized
  stand-in did.

## D119. The msvcrt state, FILE, export and emission contract (M8b)

Closed with Task 06 on 2026-10-28, at the user's request. The full contract is
`docs/m8b-msvcrt-subset.md`; this entry records the choices in it that were
not already decided.

- **Exports and data.** The 192 corpus-imported names are the export subset
  (no other msvcrt function is in M8b). Nine are data, read from Wine's
  `msvcrt.dll` export table (an RVA in `.data`): `__argv`, `__initenv`,
  `__mb_cur_max`, `_acmdln`, `_commode`, `_environ`, `_fmode`, `_iob`,
  `_timezone`. Each has an owner task in the doc.
- **Per-thread state.** `errno`, `doserrno`, and the `strtok` and `wcstok`
  positions are in one heap block per thread, found through an FLS slot whose
  callback frees it, as ucrtbase does (D104). msvcrt has its own slot, so its
  `errno` never aliases ucrtbase's.
- **Standard streams.** `_iob` is `FILE[3]` at stable storage; `__iob_func`
  returns its address. The three standard streams keep their state in a
  static array, and `fopen`/`tmpfile` streams keep it in a heap block in
  front of their `FILE`. The public `FILE` stays 48 bytes.
- **Stream locks.** A stream's lock is in its state, not in the 48-entry
  `_lock` table, so the table does not bound the open streams.
- **Descriptors.** A heap array grown on demand, with no fixed limit. The fds
  0 to 2 come from `GetStdHandle` at attach.
- **Variadic exports.** `fprintf`, `sprintf` and `sscanf` get `global_asm!`
  thunks (D103); the `va_list` functions are ordinary.
- **Tests.** The matrix names `msvcrt_state` and `msvcrt_selfcheck` (Task 07),
  `msvcrt_threads` (Task 07), and `msvcrt_stdio`, `msvcrt_varargs` and
  `msvcrt_legacy_float` (Task 08).

## D120. A real export the generated reference list lacks: `ref` in `api/scope.txt` (M8b)

Proposed on 2026-10-28 by the Task 07 session; approved by the user on 2026-10-28.

`api/reference/exports-x64.tsv` is the union of mingw-w64's x64 import
libraries, so it lacks an export that mingw's own CRT provides and its import
library therefore leaves out. `msvcrt.dll`'s `_onexit` is one: Windows'
msvcrt.dll exports it, and the corpus programs 7za.exe, lua54.exe, lua54.dll
and lz4.exe import it (`target/m8b/imports/msvcrt-users.txt`), so Task 07
exports it, and `api-status --check` rejects it as "not in the reference list".

- **Rule.** `ref <dll> <name>` in `api/scope.txt` adds one name to that DLL's
  reference list. A comment above it names a program that imports the name, or
  other evidence that the real DLL exports it. It is not for typos or for names
  of our own invention.
- **Limits.** `ref` only adds a name to a DLL that has a list (a DLL without one
  stays `noref`), and a name already in the list is an error, so a later
  regeneration that gains the name shows the rule is no longer needed. The
  generated list is not edited by hand (`api/reference/SOURCES.md`).
- **Now.** Two rules: `ref msvcrt.dll _onexit`, and (Task 08, same evidence:
  lua54.dll imports it) `ref msvcrt.dll tmpfile`.

## D121. How Task 08 fills in the msvcrt stream and formatting contract (M8b)

Recorded by the Task 08 session on 2026-10-28, within D119. Each point is
either Microsoft's documented behaviour or what the pinned oracle shows where
Microsoft is silent. Three points were decided by the user on 2026-10-28 and
are marked so: the stateless string exports, `tmpfile`'s directory and the
flushing of the exit paths. The last point lists what Windows was not
observed for.

- **Buffer state in the public fields.** Reading: `_ptr` is the next byte and
  `_cnt` what is left; writing: `_ptr` is where the next byte goes and `_cnt`
  the room left (0 after a flush). An unbuffered stream reads into `_charbuf`
  with `_bufsiz` 2. `ungetc` puts the byte back into the buffer, so the
  legacy `getc` macro and `_filbuf` see it. `feof`/`ferror` return the
  `_flag` bits (16, 32), as the macros do. `setvbuf` with a buffer sets
  `_IOSETVBUF` (see the last point).
- **`_fmode` is `_O_TEXT` (0x4000)** at start ("The default setting of
  `_fmode` is `_O_TEXT`", Microsoft Learn; the oracle prints 16384). The
  subset doc's "0" is corrected.
- **Flushing (decided by the user on 2026-10-28).** Basis: Microsoft Learn,
  "exit, _Exit, _exit, quick_exit"
  (https://learn.microsoft.com/uk-ua/cpp/c-runtime-library/reference/exit-exit-exit?view=msvc-160):
  `exit` flushes all open streams before it terminates, and `_exit`
  terminates without flushing stream buffers. So `exit` and `_cexit` flush
  every stream after the exit functions, before they end the process or
  return. `_exit` and `_amsg_exit` flush nothing, and the process detach after
  them does not either. Otherwise the detach is a fallback for a process that
  ended another way (`ExitProcess`, say): it writes only what a stream still
  holds, so after `exit` or `_cexit` it writes nothing (a second flush does
  nothing). At detach a stream whose lock is held is skipped (its owner
  thread was ended), instead of waiting forever. stdout and stderr on a
  character device are unbuffered unless the program sets a buffer. The
  pinned Wine agrees on the fallback (`msvcrt_flush_detach`, oracle) but
  flushes at detach after `_exit` and `_amsg_exit` too, so those two are
  self-checks (D49): `msvcrt_noflush_exit` and `msvcrt_noflush_amsg`, where
  a test DLL detached after msvcrt checks the file and sets the exit code.
- **`tmpfile` (decided by the user on 2026-10-28).** Basis: Microsoft Learn,
  "tmpfile"
  (https://learn.microsoft.com/sr-cyrl-rs/cpp/c-runtime-library/reference/tmpfile?view=msvc-160):
  the file is created in the root directory of the current drive. Our
  `tmpfile` makes a file with a unique name (`GetTempFileNameW`) in the root
  of the current directory's drive (`X:\`, or `\\server\share\` for a UNC
  current directory), opens it `w+b` with delete-on-close, so it disappears
  when the stream is closed or the process ends, and returns NULL with errno
  set when the file cannot be made there (a user who may not write the root,
  say). This replaces the Task 08 session's temporary-directory choice. No
  golden shows the path; `msvcrt_selfcheck` checks the place (D49: the pinned
  Wine uses the temporary directory).
- **Stateless strings and memory (decided by the user on 2026-10-28).** They
  are Task 07's "stateless strings/memory". msvcrt exports `strlen`, `strcmp`
  and `memset`, and the ones the corpus then reached as first blockers:
  `strncmp`, `memcpy`, `strchr`, `strrchr`, `memmove`. The mem functions and
  `strlen` are guest-common's assembly, exported by `exports.def` aliases as in
  ucrtbase (D103); the others are thin wrappers that compare bytes as
  `unsigned char`. `msvcrt_state` covers them (oracle).
- **Legacy printf** is `crt::printf` with `LEGACY_MSVCRT_COMPATIBILITY`,
  `LEGACY_THREE_DIGIT_EXPONENTS`, ties away from zero, `%n` allowed, and
  `hh` read as `h` (`Config::msvcrt_sizes`; the oracle prints `%hhx` of
  0x1ff as `1ff`). `LEGACY_MSVCRT_COMPATIBILITY` now spells infinities and
  NaNs `1.#INF`, `1.#QNAN`, `1.#IND`, `1.#SNAN`, cut at the precision as if
  they were digits (`%.2f` is `1.#J`), as D106 describes.
- **`sscanf`** is a new stateless engine, `crt::scanf`, over `crt::strto`.
- **Read-only files at creation.** `NtCreateFile` now applies
  `FILE_ATTRIBUTE_READONLY` to a file the call creates or overwrites (the
  handle keeps its access, as on Windows). `_open`/`_creat` without
  `_S_IWRITE` depend on it.
- **Windows unobserved.** None of these claims Windows parity; none is
  compared in a golden. Checked against the pinned Wine on 2026-10-28:
  - digits past the 17th significant one are exact (older Microsoft CRTs are
    said to print zeros): **Wine-matched, Windows unobserved**;
  - `_fstat64`'s `st_dev` (and `st_rdev`) is 0 for a file and the descriptor
    for a device or pipe: **Wine-matched, Windows unobserved**; the golden
    does not print it;
  - `%-12f` of an infinity keeps its zeros (`1.#INF00`, and `1.#INF00e+000`
    for `%-12e`): **Windows unobserved, and not Wine-matched**: the pinned
    Wine drops them when it left-justifies (`1.#INF`), so the case leaves
    `%-12f` out;
  - `setvbuf` with a buffer sets `_IOSETVBUF` (0x400), as Microsoft's CRT
    sources are said to: **Windows unobserved, and not Wine-matched**: the
    pinned Wine leaves it clear, so the golden masks the bit.

## D122. M8 math exports, exact operations and reference tests (M8b Task 09)

Recorded on 2026-10-28 against `2b00751` (`m8b-corpus-runner`). This is a
design decision within D103/D107/D119, with its executable-test specification
in [m8b-math.md](m8b-math.md). Task 09 changes documentation only. Features,
interfaces and commands described below are requirements for Tasks 10/11,
not claims that their implementation or accuracy tests already exist.

**Surface and basis.** Keep the existing M8 targets: the UCRT wildcard includes
unimported real and complex functions, integer arithmetic, floating-point
primitives, environment/error entry points and their reference-listed `_o_`
exposures. Keeping only the corpus's scalar imports would silently remove
existing scope. ntdll keeps its own smaller M8 set; msvcrt gets only the ten
math-related names in D119's 192-name corpus subset. DLL state, errno and
callbacks remain separate; stateless algorithms are shared, not forwarded
through another CRT's state (D103/D119/D121). API-set imports resolve to the
existing host and do not create another algorithm or count as another PE export.

The matrix is the union of D107's exact list, first-match `api/scope.txt` targets,
`api/reference/exports-x64.tsv`, `api/status.txt`, and the complete corpus import
inventory in `target/m8b/imports/` (executables **and companion DLLs**). In
particular jq requires Bessel/gamma/error functions; glslang requires `_dclass`,
`_fdclass`, `_dsign`, `_fdsign`; python313 requires `_dclass` and
`__fpe_flt_rounds`; bat requires float math. Lua and busybox drive the msvcrt
math subset. These are static import requirements, not claims about which calls
the approved corpus vectors reach. The initial corpus baseline is historical;
its goldens alone cannot test the math surface.

The matrix names **403 UCRT exports, 14 ntdll exports and 10 msvcrt exports:
427 DLL/name pairs, 404 distinct spellings**. Of UCRT's 403, 258 are base names
and 145 are `_o_` exposures. Integer and support entries are included in those
counts; none is inferred from a suffix wildcard. These are target counts, not
implemented-export counts. `__setusermatherr` already has a UCRT status entry;
its registration evidence is not evidence for the future math callers.

All names in the four UCRT columns below are retained UCRT exports. The other
two DLL columns enumerate their **retained M8** exposures, not every symbol
Windows' msvcrt happens to export. `—` means no exposure in that column. `E`
means an exact result/operation, `A` means the D107 maximum 1-ULP comparison,
and `S` means exact state, integer, classification or ABI checks. `P` identifies
the primitive contracts discussed in the test design. Source-level `*l`
overloads absent from the reference are not invented as DLL exports.

| Family | UCRT binary64 / other | UCRT binary32 | UCRT Windows long double | UCRT `_o_` names | ntdll M8 | msvcrt M8 | Contract |
|---|---|---|---|---|---|---|---|
| acos | `acos` | `acosf` | — | `_o_acos`, `_o_acosf` | — | `acos` | A |
| acosh | `acosh` | `acoshf` | — | `_o_acosh`, `_o_acoshf` | — | — | A |
| asin | `asin` | `asinf` | — | `_o_asin`, `_o_asinf` | — | `asin` | A |
| asinh | `asinh` | `asinhf` | — | `_o_asinh`, `_o_asinhf` | — | — | A |
| atan | `atan` | `atanf` | — | `_o_atan`, `_o_atanf` | `atan` | — | A |
| atan2 | `atan2` | `atan2f` | — | `_o_atan2`, `_o_atan2f` | `atan2` | — | A |
| atanh | `atanh` | `atanhf` | — | `_o_atanh`, `_o_atanhf` | — | — | A |
| cbrt | `cbrt` | `cbrtf` | — | `_o_cbrt`, `_o_cbrtf` | — | — | A |
| ceil | `ceil` | `ceilf` | — | `_o_ceil`, `_o_ceilf` | `ceil` | — | E |
| copysign | `copysign` | `copysignf` | — | — | — | — | E |
| cos | `cos` | `cosf` | — | `_o_cos`, `_o_cosf` | `cos` | — | A |
| cosh | `cosh` | `coshf` | — | `_o_cosh`, `_o_coshf` | — | `cosh` | A |
| erf | `erf` | `erff` | — | `_o_erf`, `_o_erff` | — | — | A |
| erfc | `erfc` | `erfcf` | — | `_o_erfc`, `_o_erfcf` | — | — | A |
| exp | `exp` | `expf` | — | `_o_exp`, `_o_expf` | — | — | A |
| exp2 | `exp2` | `exp2f` | — | `_o_exp2`, `_o_exp2f` | — | — | A |
| expm1 | `expm1` | `expm1f` | — | — | — | — | A |
| fabs | `fabs` | — | — | `_o_fabs` | `fabs` | — | E |
| fdim | `fdim` | `fdimf` | — | — | — | — | E |
| floor | `floor` | `floorf` | — | `_o_floor`, `_o_floorf` | `floor` | — | E |
| fma | `fma` | `fmaf` | — | `_o_fma`, `_o_fmaf` | — | — | E |
| fmax | `fmax` | `fmaxf` | — | — | — | — | E |
| fmin | `fmin` | `fminf` | — | — | — | — | E |
| fmod | `fmod` | `fmodf` | — | `_o_fmod`, `_o_fmodf` | — | — | E |
| frexp | `frexp` | — | — | `_o_frexp` | — | `frexp` | E |
| hypot | `hypot` | — | — | `_o_hypot` | — | — | A |
| ilogb | `ilogb` | `ilogbf` | — | — | — | — | E |
| ldexp | `ldexp` | — | — | `_o_ldexp` | — | `ldexp` | E |
| lgamma | `lgamma` | `lgammaf` | — | `_o_lgamma`, `_o_lgammaf` | — | — | A |
| llrint | `llrint` | `llrintf` | — | `_o_llrint`, `_o_llrintf` | — | — | E |
| llround | `llround` | `llroundf` | — | `_o_llround`, `_o_llroundf` | — | — | E |
| log | `log` | `logf` | — | `_o_log`, `_o_logf` | `log` | — | A |
| log10 | `log10` | `log10f` | — | `_o_log10`, `_o_log10f` | — | `log10` | A |
| log1p | `log1p` | `log1pf` | — | `_o_log1p`, `_o_log1pf` | — | — | A |
| log2 | `log2` | `log2f` | — | `_o_log2`, `_o_log2f` | — | — | A |
| logb | `logb` | `logbf` | — | `_o_logb`, `_o_logbf` | — | — | E |
| lrint | `lrint` | `lrintf` | — | `_o_lrint`, `_o_lrintf` | — | — | E |
| lround | `lround` | `lroundf` | — | `_o_lround`, `_o_lroundf` | — | — | E |
| modf | `modf` | `modff` | — | `_o_modf`, `_o_modff` | — | — | E |
| nan | `nan` | `nanf` | — | `_o_nan`, `_o_nanf` | — | — | S |
| nearbyint | `nearbyint` | `nearbyintf` | — | `_o_nearbyint`, `_o_nearbyintf` | — | — | E |
| nextafter | `nextafter` | `nextafterf` | — | `_o_nextafter`, `_o_nextafterf` | — | — | E |
| pow | `pow` | `powf` | — | `_o_pow`, `_o_powf` | `pow` | — | A |
| remainder | `remainder` | `remainderf` | — | `_o_remainder`, `_o_remainderf` | — | — | E |
| remquo | `remquo` | `remquof` | — | `_o_remquo`, `_o_remquof` | — | — | E |
| rint | `rint` | `rintf` | — | `_o_rint`, `_o_rintf` | — | — | E |
| round | `round` | `roundf` | — | `_o_round`, `_o_roundf` | — | — | E |
| scalbln | `scalbln` | `scalblnf` | — | `_o_scalbln`, `_o_scalblnf` | — | — | E |
| scalbn | `scalbn` | `scalbnf` | — | `_o_scalbn`, `_o_scalbnf` | — | — | E |
| sin | `sin` | `sinf` | — | `_o_sin`, `_o_sinf` | `sin` | — | A |
| sinh | `sinh` | `sinhf` | — | `_o_sinh`, `_o_sinhf` | — | `sinh` | A |
| sqrt | `sqrt` | `sqrtf` | — | `_o_sqrt`, `_o_sqrtf` | `sqrt` | — | E |
| tan | `tan` | `tanf` | — | `_o_tan`, `_o_tanf` | `tan` | `tan` | A |
| tanh | `tanh` | `tanhf` | — | `_o_tanh`, `_o_tanhf` | — | `tanh` | A |
| tgamma | `tgamma` | `tgammaf` | — | `_o_tgamma`, `_o_tgammaf` | — | — | A |
| trunc | `trunc` | `truncf` | — | — | — | — | E |
| _chgsign | `_chgsign` | `_chgsignf` | — | — | — | — | E |
| _copysign | `_copysign` | `_copysignf` | — | — | — | — | E |
| _finite | `_finite` | `_finitef` | — | — | — | — | S |
| _fpclass | `_fpclass` | `_fpclassf` | — | `_o__fpclass`, `_o__fpclassf` | — | — | S |
| _hypot | `_hypot` | `_hypotf` | — | `_o__hypot`, `_o__hypotf` | — | — | A |
| _isnan | `_isnan` | `_isnanf` | — | — | — | — | S |
| _logb | `_logb` | `_logbf` | — | `_o__logb`, `_o__logbf` | — | — | E |
| _nextafter | `_nextafter` | `_nextafterf` | — | `_o__nextafter`, `_o__nextafterf` | — | — | E |
| _scalb | `_scalb` | `_scalbf` | — | `_o__scalb`, `_o__scalbf` | — | — | E |
| _j0 | `_j0` | — | — | `_o__j0` | — | — | A |
| _j1 | `_j1` | — | — | `_o__j1` | — | — | A |
| _jn | `_jn` | — | — | `_o__jn` | — | — | A |
| _y0 | `_y0` | — | — | `_o__y0` | — | — | A |
| _y1 | `_y1` | — | — | `_o__y1` | — | — | A |
| _yn | `_yn` | — | — | `_o__yn` | — | — | A |
| primitive _int | `_d_int` | `_fd_int` | `_ld_int` | `_o__d_int`, `_o__fd_int`, `_o__ld_int` | — | — | P |
| primitive class | `_dclass` | `_fdclass` | `_ldclass` | `_o__dclass`, `_o__fdclass`, `_o__ldclass` | — | — | P |
| primitive exp | `_dexp` | `_fdexp` | `_ldexp` | `_o__fdexp`, `_o__ldexp` | — | — | P |
| primitive log | `_dlog` | `_fdlog` | `_ldlog` | `_o__dlog`, `_o__fdlog`, `_o__ldlog` | — | — | P |
| primitive norm | `_dnorm` | `_fdnorm` | — | `_o__dnorm` | — | — | P |
| primitive pcomp | `_dpcomp` | `_fdpcomp` | `_ldpcomp` | `_o__dpcomp`, `_o__fdpcomp`, `_o__ldpcomp` | — | — | P |
| primitive poly | `_dpoly` | `_fdpoly` | `_ldpoly` | `_o__dpoly`, `_o__fdpoly`, `_o__ldpoly` | — | — | P |
| primitive scale | `_dscale` | `_fdscale` | `_ldscale` | `_o__dscale`, `_o__fdscale`, `_o__ldscale` | — | — | P |
| primitive sign | `_dsign` | `_fdsign` | `_ldsign` | `_o__dsign`, `_o__fdsign`, `_o__ldsign` | — | — | P |
| primitive sin | `_dsin` | `_fdsin` | `_ldsin` | `_o__dsin`, `_o__fdsin`, `_o__ldsin` | — | — | P |
| primitive test | `_dtest` | `_fdtest` | `_ldtest` | `_o__dtest`, `_o__ldtest` | — | — | P |
| primitive unscale | `_dunscale` | `_fdunscale` | `_ldunscale` | `_o__dunscale`, `_o__ldunscale` | — | — | P |
| cabs | `cabs` | `cabsf` | — | — | — | — | A |
| cacos | `cacos` | `cacosf` | — | — | — | — | A |
| cacosh | `cacosh` | `cacoshf` | — | — | — | — | A |
| carg | `carg` | `cargf` | — | — | — | — | A |
| casin | `casin` | `casinf` | — | — | — | — | A |
| casinh | `casinh` | `casinhf` | — | — | — | — | A |
| catan | `catan` | `catanf` | — | — | — | — | A |
| catanh | `catanh` | `catanhf` | — | — | — | — | A |
| ccos | `ccos` | `ccosf` | — | — | — | — | A |
| ccosh | `ccosh` | `ccoshf` | — | — | — | — | A |
| cexp | `cexp` | `cexpf` | — | — | — | — | A |
| cimag | `cimag` | `cimagf` | — | — | — | — | E |
| clog | `clog` | `clogf` | — | — | — | — | A |
| clog10 | `clog10` | `clog10f` | — | — | — | — | A |
| conj | `conj` | `conjf` | — | — | — | — | E |
| cpow | `cpow` | `cpowf` | — | — | — | — | A |
| cproj | `cproj` | `cprojf` | — | — | — | — | E |
| creal | `creal` | `crealf` | — | — | — | — | E |
| csin | `csin` | `csinf` | — | — | — | — | A |
| csinh | `csinh` | `csinhf` | — | — | — | — | A |
| csqrt | `csqrt` | `csqrtf` | — | — | — | — | A |
| ctan | `ctan` | `ctanf` | — | — | — | — | A |
| ctanh | `ctanh` | `ctanhf` | — | — | — | — | A |
| norm | `norm` | `normf` | `norml` | — | — | — | E |
| complex build | `_Cbuild` | `_FCbuild` | `_LCbuild` | — | — | — | E |
| complex mulcc | `_Cmulcc` | `_FCmulcc` | `_LCmulcc` | — | — | — | E |
| complex mulcr | `_Cmulcr` | `_FCmulcr` | `_LCmulcr` | — | — | — | E |
| legacy complex absolute | `_cabs` | — | — | `_o__cabs` | — | — | A |
| integer arithmetic | `abs`, `labs`, `llabs`, `imaxabs`, `_abs64`, `div`, `ldiv`, `lldiv`, `imaxdiv` | — | — | — | `abs`, `labs` | — | S |
| environment | `feclearexcept`, `fegetenv`, `fegetexceptflag`, `fegetround`, `feholdexcept`, `fesetenv`, `fesetexceptflag`, `fesetround`, `fetestexcept` | — | — | — | — | — | S |
| Windows control/status | `_clearfp`, `_control87`, `_controlfp`, `_controlfp_s`, `_fpreset`, `_set_controlfp`, `_statusfp`, `__fpe_flt_rounds` | — | — | `_o___fpe_flt_rounds`, `_o__controlfp_s` | — | — | S |
| error/exception support | `__fpecode`, `__setusermatherr`, `_fpieee_flt`, `_except1` | — | — | `_o__except1` | — | `__setusermatherr` | S |
| optional acceleration control | `_get_FMA3_enable`, `_set_FMA3_enable` | — | — | — | — | — | S |
| compiler floating marker | — | — | — | — | `_fltused` (data) | — | S |

Microsoft's [math support](https://learn.microsoft.com/en-us/cpp/c-runtime-library/floating-point-support)
and [complex support](https://learn.microsoft.com/en-us/cpp/c-runtime-library/complex-math-support)
describe the source variants; the retained x64 export inventory determines
which are PE names. MSVC `long double` is binary64, not the host GNU x86-64
80-bit type ([type documentation](https://learn.microsoft.com/en-us/cpp/c-language/type-long-double)).
Thus `_ld*`, `_LC*` and `norml` use the Windows representation and are tested
against binary64 references. GNU/MinGW header-provided extended-precision
`sqrtl`, etc. do not authorize a new 80-bit DLL ABI. Similarly the absent
`fabsf`, `frexpf`, `ldexpf`, `hypotf`, `nexttoward*`, `feraiseexcept` and
`feupdateenv` are not extra PE exports: source helpers and the operations
interface may still need the corresponding operations. Do not bind a host
`*l` reference to a Windows binary64 signature.

**Scope reconciliation.** No UCRT or ntdll math target in the matrix is removed
or deferred by D122, including complex math and internal primitives. No Bessel
exception to 1 ULP is granted. Task 21 must audit every matrix entry against
actual tested evidence and apply narrow msvcrt M8 rules before its existing
whole-DLL `later` rule. The named msvcrt exclusions below already target
`later`: the reason for **each listed name** is D107/D119 (not imported by the
frozen corpus). They are an audit ledger for Task 21, not a request to remove
an existing M8 target. Any future proposal to drop a matrix entry needs a new
decision naming it, its destination and the user's scope approval.

| Family | Already-later msvcrt names (each excluded from the frozen subset) | Task 21 disposition and reason |
|---|---|---|
| acos | `acosf` | Keep `later`; absent from D119 corpus subset. |
| asin | `asinf` | Keep `later`; absent from D119 corpus subset. |
| atan | `atan`, `atanf` | Keep `later`; absent from D119 corpus subset. |
| atan2 | `atan2`, `atan2f` | Keep `later`; absent from D119 corpus subset. |
| ceil | `ceil`, `ceilf` | Keep `later`; absent from D119 corpus subset. |
| cos | `cos`, `cosf` | Keep `later`; absent from D119 corpus subset. |
| cosh | `coshf` | Keep `later`; absent from D119 corpus subset. |
| exp | `exp`, `expf` | Keep `later`; absent from D119 corpus subset. |
| fabs | `fabs` | Keep `later`; absent from D119 corpus subset. |
| floor | `floor`, `floorf` | Keep `later`; absent from D119 corpus subset. |
| fmod | `fmod`, `fmodf` | Keep `later`; absent from D119 corpus subset. |
| log | `log`, `logf` | Keep `later`; absent from D119 corpus subset. |
| log10 | `log10f` | Keep `later`; absent from D119 corpus subset. |
| modf | `modf`, `modff` | Keep `later`; absent from D119 corpus subset. |
| pow | `pow`, `powf` | Keep `later`; absent from D119 corpus subset. |
| sin | `sin`, `sinf` | Keep `later`; absent from D119 corpus subset. |
| sinh | `sinhf` | Keep `later`; absent from D119 corpus subset. |
| sqrt | `sqrt`, `sqrtf` | Keep `later`; absent from D119 corpus subset. |
| tan | `tanf` | Keep `later`; absent from D119 corpus subset. |
| _chgsign | `_chgsign`, `_chgsignf` | Keep `later`; absent from D119 corpus subset. |
| _copysign | `_copysign`, `_copysignf` | Keep `later`; absent from D119 corpus subset. |
| _finite | `_finite`, `_finitef` | Keep `later`; absent from D119 corpus subset. |
| _fpclass | `_fpclass`, `_fpclassf` | Keep `later`; absent from D119 corpus subset. |
| _hypot | `_hypot`, `_hypotf` | Keep `later`; absent from D119 corpus subset. |
| _isnan | `_isnan`, `_isnanf` | Keep `later`; absent from D119 corpus subset. |
| _logb | `_logb`, `_logbf` | Keep `later`; absent from D119 corpus subset. |
| _nextafter | `_nextafter`, `_nextafterf` | Keep `later`; absent from D119 corpus subset. |
| _scalb | `_scalb`, `_scalbf` | Keep `later`; absent from D119 corpus subset. |
| _j0 | `_j0` | Keep `later`; absent from D119 corpus subset. |
| _j1 | `_j1` | Keep `later`; absent from D119 corpus subset. |
| _jn | `_jn` | Keep `later`; absent from D119 corpus subset. |
| _y0 | `_y0` | Keep `later`; absent from D119 corpus subset. |
| _y1 | `_y1` | Keep `later`; absent from D119 corpus subset. |
| _yn | `_yn` | Keep `later`; absent from D119 corpus subset. |
| legacy complex absolute | `_cabs` | Keep `later`; absent from D119 corpus subset. |
| integer arithmetic | `_abs64`, `abs`, `div`, `labs`, `ldiv` | Keep `later`; absent from D119 corpus subset. |
| Windows control/status | `_clearfp`, `_control87`, `_controlfp`, `_fpreset`, `_set_controlfp`, `_statusfp` | Keep `later`; absent from D119 corpus subset. |
| error/exception support | `__fpecode` | Keep `later`; absent from D119 corpus subset. |
| legacy floating constant (data) | `_HUGE` | Keep `later`; absent from D119 corpus subset. |

Numeric string conversions (`strto*`, `_atodbl`, `_atoflt`, `_atoldbl` and locale
variants), decimal formatting (`_ecvt`, `_fcvt`, `_gcvt` and secure variants),
random generation, time, rotations and byte swaps retain their other CRT task
ownership. They are not exclusions from M8 and are not libm exports in this
matrix. `_atoldbl`'s legacy storage format must not be inferred from the public
MSVC `long double` rule. `_fltused` is an ntdll data/linker-support exposure,
not a function and not an algorithm to sample.

**Safe boundary.** All numerical algorithms, reduction, coefficients, special
cases, software FMA, rounding and error classification live in allocation-free
`no_std` safe `crates/crt`. No production dependency on `sys`, host libm, Rust
`std` math or another libm implementation is permitted. An ordinary safe
operations interface is supplied by the embedding DLL, or by the host harness.
It accepts typed rounding/denormal controls and values/bits, and provides
binary32/binary64 add, subtract, multiply, divide, square root, optional fused
multiply-add, environment observation, and publication of specified exceptions.
Integer implementations need not use every operation. Primitive operations
must honor the requested precision and rounding even when compiler ordinary
Rust floating expressions assume the default environment. FMA is a single
rounding operation, never an `a*b+c` substitute.

Algorithm results carry their value(s), exact integer outputs and semantic
exception/error information. Guest adapters alone marshal pointers, map
Windows constants, publish flags/traps, call the CRT's own math handler and
update its errno. ntdll must remain import-free and must not call UCRT's
errno/handler. Exact instruction wrappers live only in per-DLL `ptr.rs` or
`guest-common/src/intrinsics.rs`; guest `imports.rs` contains allowed guest FFI,
not host math. Host unsafe wrappers and reference FFI live only in `crates/sys`.
`global_asm!` follows D11's symbol/export discipline. Each unsafe operation has
its safety comment; no new unsafe-file exception is authorized.

The observed lints are unchanged: host workspace `unsafe_code = "forbid"`,
`unsafe_op_in_unsafe_fn = "deny"`, and
`clippy::undocumented_unsafe_blocks = "deny"`; `crt` inherits them. `sys` alone
opts out of `forbid`, also denying `multiple_unsafe_ops_per_block`. The guest
workspace denies implicit unsafe operations and undocumented unsafe blocks;
`check-guest-unsafe` confines the files. `cargo xtask check-lints` returned 0
(`check-lints: ok`) at the starting snapshot. Test FFI does not justify weakening
any of these levels.

**Environment and exactness.** E means the mathematically specified operation
rounded once to the destination type in its contract mode, or the exact
specified selection/decomposition/bit transformation. The four IEEE rounding
modes are nearest/even, toward zero, upward and downward. `round` is ties away
from zero regardless of that mode; `floor`, `ceil`, `trunc`, exact remainder,
decomposition, selection and stepping likewise have their own definitions.
Test all four to establish both mode dependence and independence. The design
separately checks result bits, signed zero, infinities, NaN class, subnormal
handling, invalid/pole inputs, overflow/underflow, flags, errno and handler
effects. No NaN or zero-sign mismatch is hidden inside a ULP allowance.

For finite nonzero binary64 values with bits `b`, define the ordered key as
`~b` for negative encodings and `b | 0x8000000000000000` otherwise, within
64 bits. The distance is the unsigned absolute difference of keys. Binary32
uses the same construction at 32 bits. Exact functions allow 0; A functions
allow at most 1 against the actual glibc result in the same mode, per output
component for complex results. This representable-step metric also works in
the subnormal range; it is deliberately not relative decimal error. Zeros,
infinities and NaNs are checked before computing a distance.

Windows' [control-word rules](https://learn.microsoft.com/en-us/cpp/c-runtime-library/reference/control87-controlfp-control87-2)
map x64 control APIs to MXCSR and forbid x87 precision-control changes;
`_controlfp` preserves the denormal-operand exception mask. Accuracy tests use
gradual underflow (FTZ/DAZ off). Flush modes get separate control/result tests
and separate records; they never count toward the gradual-underflow result.
Hardware providers may use a scoped, masked scratch environment for primitive
evaluation, restoring it before return and publishing only the operation's
specified effects. No intermediate reduction flags may leak, and control bits,
unrelated sticky flags and x87 state must survive a math call. Unmasked guest
traps are checked in isolated guest cases; host comparisons stay masked.

Windows' [`nearbyint`](https://learn.microsoft.com/en-us/cpp/c-runtime-library/reference/nearbyint-nearbyintf-nearbyintl1)
does not add inexact; `rint` does on a nonintegral finite argument. Microsoft
[`fmin`](https://learn.microsoft.com/en-us/cpp/c-runtime-library/reference/fmin-fminf-fminl)
specifies no exception, errno or handler effects; test this separately from
glibc, including signaling NaNs. Floating-point primitives follow their
[documented operation](https://learn.microsoft.com/en-us/cpp/c-runtime-library/reference/floating-point-primitives),
not an assumption that their names are C99 functions. Differences between
Windows rules and glibc/Wine are explicit self-checks under D49, not permission
to change the accuracy threshold. Random tests support, but do not prove,
correct rounding: E implementations need an exactness argument and independent
integer/rational boundary vectors as well as glibc comparisons.

**Reference linkage.** In Tasks 10/11 introduce default-off `math-reference`
features in `sys` and `crt`, with a Linux/GNU/x86-64-only `sys` dev dependency
of `crt`, never a production edge. Only feature-gated `sys::math_reference`
wrappers link `libm`. Rust wrapper identifiers use `reference_*`, foreign
declarations `glibc_*` with explicit link names; the tested path calls
`crt::math::*` by Rust module path and exports no host `sqrt`/`sin`/etc.
Where complex ABI adaptation requires C, a host-only reference shim in `sys`
may call glibc through scalar/pointer signatures, compiled with the existing
system C compiler and no new package. It contains no implementation algorithm,
is feature/target gated, and never enters the guest or default production build.
This is a test-fixture allowance, not a C runtime implementation dependency.

Observed reference host: GNU libc **2.44**; rustc **1.97.0**
(`2d8144b7880597b6e6d3dfd63a9a9efae3f533d3`, LLVM **22.1.6**), Cargo **1.97.0**
(`c980f4866`, 2026-06-30), GCC **16.2.1** (20260810),
`x86_64-unknown-linux-gnu`. Rust stays pinned by `rust-toolchain.toml`.
Use each CI runner's glibc rather than introducing a new image/package pin;
record the full version and linked library identity in every report. The
existing workflow uses `ubuntu-24.04`; it is not a promise of local glibc 2.44.
In Tasks 10/11 the host CI job must explicitly enable the reference test target,
link and smoke-call every needed reference, fail if one is unavailable (no
skip/fallback to the implementation), and retain per-version results. Separate
default/guest builds must verify that libm/reference symbols did not enter the
shipped path. Glibc is a comparison oracle, not a correctly-rounded oracle for
all transcendentals ([glibc accuracy policy](https://sourceware.org/glibc/manual/latest/html_node/Errors-in-Math-Functions.html)).

**Sampling and records.** The fixed SplitMix64 algorithm, seeds, exact counts,
stratification and targeted vectors are specified in `m8b-math.md` and are part
of this decision: binary64 seed `0x4d38425f4d415448`, binary32 seed
`0x4d38425f46333221`, boundary seed `0x424f554e44415259`, state/ABI seed
`0x454e565f41424921`. Each numerical function/variant gets 100,000 random
inputs or tuples **plus** 100,000 exponent-stratified inputs or tuples **per
rounding mode**; boundaries are additional, never substitutions. Aliases and
each DLL exposure get ABI replay. Keep a per-function/precision/mode/provider
record of counts, worst finite distance, both result encodings and the exact
input bits/integers that reproduce it, including a witness when the maximum
is zero. Separate special-value and observable-state failures from that
maximum. No measured math accuracy is claimed in Task 09.

**CPU baseline and fallback.** Require Linux x86-64 and SSE2, already the guest
target's baseline. `sqrtsd`/`sqrtss` are the permitted exact square-root
primitives; SSE4.1 rounding instructions, AVX, FMA and x87 extended arithmetic
are not baseline requirements. Always supply safe software single-rounding
FMA in `crt`; optional FMA3 acceleration is dispatched only after CPUID's FMA,
AVX and OSXSAVE checks and XGETBV's XMM/YMM state check. Both paths satisfy the
same contracts. The FMA3 enable APIs control optional accelerated kernels,
defaulting to available acceleration and returning the effective state
([Microsoft contract](https://learn.microsoft.com/en-us/cpp/c-runtime-library/reference/get-fma3-enable-set-fma3-enable)).
An unsupported CPU cannot enable them and uses the software path. Test forced
off on every runner and on/off on a capable runner; no `target-cpu=native` or
unconditional optional opcode. If SSE2/x86-64 itself is absent the platform is
unsupported and startup/build must fail visibly; no new non-x64 port is implied.

## D123. Task 10 exact arithmetic implementation and scoped providers (M8b)

Recorded on 2026-10-28 within D122. The implementation sequence was
`docs/m8b-task10-plan.md`, removed after Task 10 (see git history). Task 10 implements D107's exact group and `fabs`,
including the retained float and `_o_` aliases; the other D122 entries remain
Task 11's obligation. ntdll links safe `crt` directly for its exact subset
(`sqrt`, `floor`, `ceil`, `fabs`), preserving its import-free DLL. This is an
internal workspace dependency, not a new external package.
`guest-common -> crt` likewise shares the safe provider adaptation between
DLLs; only its permitted intrinsic file contains instruction wrappers.
The D122-authorized host-only `crt` dev dependency on `sys` and default-off
reference features are now used.

All operations receive precision and rounding explicitly and return bit results,
secondary outputs, semantic errors and exception deltas. Except square root,
the Task 10 algorithms use integers only. Software FMA aligns exact product
and addend in a bounded integer accumulator, adds/subtracts before a single
guard/round/sticky rounding; it never uses a host multiply/add or FMA. SSE2
square root is provided through a safe trait. Its assembly provider uses a
masked private MXCSR, observes the result/flags, then restores the complete
incoming MXCSR. The caller publishes only specified final effects. No optional
opcode is required for Task 10; accelerated FMA kernels/control APIs remain
Task 11, with software FMA as the baseline.

Gradual-underflow operation is the exactness contract. DAZ explicitly maps
arithmetic inputs to signed zero, FTZ maps nonzero subnormal arithmetic outputs
to signed zero with underflow/inexact. Sign transformations, min/max, stepping
and decomposition use representations and preserve their bit contracts under
FTZ/DAZ. Tests record these modes separately. No control or preexisting flag
may be lost. Windows `nextafter` specifically raises underflow/inexact for a
step into a subnormal/zero even though the result bits are exact
([Microsoft](https://learn.microsoft.com/en-us/cpp/c-runtime-library/reference/nextafter-functions));
this is distinct from tiny-and-inexact arithmetic underflow. Error publication
belongs to the owning DLL; ntdll has no CRT errno or handler side effect.

References call glibc through distinct `reference_*`/`glibc_*` identifiers,
only with `math-reference` enabled. No production `crt -> sys` edge, host libm
implementation, unsafe-file exemption, or lint change is authorized. CI runs
both debug and release reference tests and records exact reproducible input
bits plus the reference and toolchain identity.

The host Rust compiler runtime was observed to supply hidden `round`, `floor`,
`sqrt`, `fma`, etc. symbols in the reference executable. Direct `link_name`
calls reached those instead of glibc (a separate system-C probe confirmed the
rounding discrepancy). Reference wrappers therefore resolve each function in
an explicit `dlopen("libm.so.6")` handle, cache its typed address and require
`dladdr` to identify libm. No missing symbol falls back to the host executable.
Every resolved address/library is recorded before sampling. This changes only
test-reference linkage, not the implementation or its exactness threshold.

Observable effects are checked against their specified operation separately
from glibc flags. An independent system-C probe reproduced glibc 2.44's
`remainderf(0x7f073f82, 0xfede4e2d)` returning exact `0x7dc0c35c` while setting
overflow/inexact, and `ldexp(0x001fffffffffffff, -1)` returning minimum normal
with underflow/inexact (tininess before final rounding). Our exact residual
must add neither flag, and D122 explicitly chooses tininess after rounding.
The tests retain full-bit comparisons, independently assert those effect rules,
and count these cases separately instead of making glibc's intermediate effects
the Windows contract. NaN propagation/selection and permitted integral-rounding
inexact choices likewise have independent assertions. Other unexpected effect
differences remain failures. Probe source, command and output are retained in
`target/m8b/task10/`; no numerical tolerance was increased.

The expanded guest trap tests exposed M7's coarse SIGFPE mapping: Linux has no
distinct denormal-operand si_code. For SIMD trap 19 the runtime now derives the
Windows status from unmasked pending bits in the saved MXCSR, preserving the
existing fallback for other traps. The priority follows Intel's SIMD exception
rules ([architecture manual](https://cdrdv2-public.intel.com/835781/325462-sdm-vol-1-2abcd-3abcd-4.pdf)).
Unit tests cover masks/priority; real guest SEH tests exercise invalid,
denormal, overflow, underflow and inexact. This is necessary to make the exact
math exception boundary observable, not a change to syscall or exception ABI.

Callback argument widening and return narrowing also use the safe integer
conversion/packer in `crt`. Ordinary float casts in an error adapter could
otherwise raise a denormal/inexact exception before the callback or final
publication. Original binary32 arguments are widened without leaking hardware
effects; handler return values are narrowed in the current explicit rounding
mode and their required effects join the final delta. Guest tests verify a
subnormal callback argument, halfway binary32 results in every mode and unchanged
errno when the handler reports the error handled.

## D124. Certified fixed-point circular reduction prerequisite (M8b Task 11)

Recorded before implementation on 2026-10-28 at `bc5a052`. Implement a
safe integer Payne–Hanek-style reciprocal multiplication prerequisite,
not a floating division by a rounded pi. For finite binary64 `x`, multiply
its exact significand by independently generated `floor(2^2304 * 2/pi)`.
Bracket the product with the next integer reciprocal to certify the nearest
quadrant and residual sign; return an explicit ambiguity error if the bracket
straddles a half-integer or integer. Never guess. Return a signed 256-bit fixed-point
fraction of a quarter turn, with absolute error less than `2^-255`.
This absolute bound alone does not prove relative accuracy near trig zeros.
Tiny-argument paths, conversion to radians, polynomial kernels and their
complete function error budgets remain separate required work.

The generator uses Python's existing standard-library integer arithmetic:
no package, installation or production dependency is added. It encloses
`atan(1/5)` and `atan(1/239)` by directed integer rounding of each alternating
series term plus a bound for its tail. Machin's identity gives an interval
for pi; interval reciprocation certifies every emitted reciprocal bit.
Generate at 2560 working bits and cross-check at 2816 bits. Preserve the
script, certificate, inputs and commands under `tools/math/`.

Provenance: NIST DLMF [4.24.3](https://dlmf.nist.gov/4.24.E3) gives the
arctangent series. Machin's identity is independently verified by the tangent
addition formula with rational arguments and the first-quadrant range.
Payne and Hanek, *Radian reduction for trigonometric functions*, ACM SIGNUM
Newsletter 18(1), 19–24 (1983), is the algorithmic literature reference;
no implementation or table from another runtime is used.
See `tools/math/README.md` for the exact interval/error argument.

Private compatibility primitives remain required. The user confirmed in this
session that no actual Windows execution environment is available and asked
that missing proper checks be registered. Thus `_dexp`/`_fdexp`/`_ldexp`
and normalization mutation/ABI research are **unverified**, with no guessed
implementation or tested status. This is an evidence limitation, not a scope
change or permission to substitute Wine. Task 11 remains PROGRESS.

## D125. Exact exponent, sign and classification auxiliaries (M8b Task 11)

Recorded before implementation on 2026-10-28. Continue the independent shared
primitive work with `scalbn[f]`, `scalbln[f]`, `_scalb[f]`, `logb[f]`,
`_logb[f]`, `_chgsign[f]`, `_finite[f]` and `_isnan[f]`. Remaining `_o_`
exposures still require their ABI evidence/replay; this entry does not remove
them from D122. No new dependency, coefficient table or unsafe exemption.

Scaling reuses D123's exact significand/exponent packer, rounding once in the
requested mode with gradual underflow and after-rounding tininess. Windows
`long` exponents in `_scalb` and `scalbln` are i32, including on Win64;
host GNU `scalbln` receives an explicitly sign-extended host long, and `_scalb`
is compared to `ldexp`, never GNU's incompatible `scalb` prototype.
Provenance: Microsoft's [scaling contract](https://learn.microsoft.com/en-us/cpp/c-runtime-library/reference/scalb?view=msvc-170)
and [C++ math declarations](https://learn.microsoft.com/en-us/cpp/standard-library/cmath?view=msvc-170).
Every finite result must be exactly rounded (0 ULP), including halfway
subnormals, directed overflow endpoints and extreme i32 exponents.

Exponent extraction counts the leading significand bit (normalizing subnormals
as integers), then encodes that small signed integer exactly in the destination
format. It is not a logarithm approximation. Zero returns negative infinity
with divide-by-zero and a pole (`_SING`) error; either infinity returns positive
infinity. Arithmetic NaNs follow D122 propagation. The owning UCRT adapter also
reports the documented domain error for quiet NaN inputs. Add a semantic `Pole`
error and map it to `_matherr` kind 2 and ERANGE at the existing guest boundary.
Source: Microsoft [logb](https://learn.microsoft.com/en-us/cpp/c-runtime-library/reference/logb-logbf-logbl-logb-logbf?view=msvc-170).
The shared-interface impact query is unavailable; Codegraph node/trace results
and exact enum-match compilation checks cover the existing adapters.

Sign reversal changes only the sign bit, including signaling NaNs and zeros.
Finite/NaN classification inspects exponent/fraction fields and adds no FP
flags or error effects. These representation helpers ignore FTZ/DAZ, preserve
payloads and all caller state, and use independent bit/category tests rather
than fictitious same-named glibc symbols. Sources: Microsoft
[_chgsign](https://learn.microsoft.com/ga-ie/cpp/c-runtime-library/reference/chgsign-chgsignf-chgsignl?view=msvc-160),
[_finite](https://learn.microsoft.com/en-us/cpp/c-runtime-library/reference/finite-finitef),
[_isnan](https://learn.microsoft.com/en-us/cpp/c-runtime-library/reference/isnan-isnan-isnanf).
Numeric/reference tests extend the existing seeded harness, with real libm
addresses, native precisions and four modes. Guest dynamic calls check i32
exponent ABI, errors, per-DLL state, callback mutation and flag preservation.
Unavailable Windows private-primitive checks remain explicitly unperformed.


## D126. Integer logarithmic kernels with cancellation-preserving inputs (M8b Task 11)

Recorded before implementation on 2026-10-29; branch `m8b-corpus-runner`,
HEAD `bc5a052`. D126 was verified free. Extend the existing Function/evaluate/
Outcome interface for log, log2, log10 and log1p, both precisions; expose
UCRT's eight base names, ntdll log and msvcrt log10 through their own adapters.
The retained `_o_` names still need header/ABI evidence and exposure replay.
All 427 pairs remain Task 11; no new dependency, unsafe exception or framework.

Algorithm and provenance: normalize exact integer inputs to m*2^k with
3/4 <= m < 3/2. Evaluate log(m) = 2 sum(t^(2j+1)/(2j+1)),
t=(m-1)/(m+1), using signed Q120 integer arithmetic and 40 terms.
Here |t| <= 1/5 and the omitted tail is below 2^-190.
This is NIST DLMF [4.6.4](https://dlmf.nist.gov/4.6.E4), independently
implemented from the identity, without another runtime's source or tables.
The bounded 128-by-128 product and binary quotient use integer arithmetic.
Q120 kernel rounding is conservatively budgeted below 2^-110 absolute;
normalization/reconstruction with k!=0 uses Q108 and below 2^-96 absolute.
Keep k=0 at Q120 so inputs adjacent to one retain relative precision.
For log2 exact powers of two bypass the approximation. Base conversion uses
independently interval-derived ln(2), 1/ln(2), 1/ln(10), log10(2).
`tools/math/logarithms.py` must preserve 384-/512-bit interval certificates,
commands, exact rational coefficients, generated constants and boundary inputs.

For log1p form 1+x by exact Big integer addition/subtraction before normalization;
never round the sum to binary32/64. For non-subnormal |x| < 2^-54, the correction is negative
and less than half a destination ULP (both precisions); choose x or its numeric
predecessor according to mode/sign. Zero keeps its sign. Tiny inexact results
raise underflow only after rounding, per D122. The smallest ordinary log input
distance from one is 2^-53; the kernel budget leaves more than four guard bits
beyond binary64 rounding even there. These are pre-implementation error budgets,
not accuracy results: the <=1-ULP native-precision four-mode reference gate,
full sampling, boundaries, effects and guest replay are still required.

Windows contracts: Microsoft [log/log10](https://learn.microsoft.com/en-us/cpp/c-runtime-library/reference/log-logf-log10-log10f),
[log2](https://learn.microsoft.com/en-us/cpp/c-runtime-library/reference/log2-log2f-log2l),
and [log1p](https://learn.microsoft.com/en-us/cpp/c-runtime-library/reference/log1p-log1pf-log1pl2).
Zero/pole returns -infinity with DIVZERO and Pole; negative-domain arguments
return the indefinite quiet NaN with INVALID and Domain. Positive infinity is
unchanged. UCRT log/log10 quiet-NaN domain reports belong in the owning adapter;
ntdll never touches CRT errno/handlers. Successful calls preserve errno, controls,
x87 state and preexisting sticky flags. Inexact parity for nonexact finite
logarithms is not required against glibc where standards leave it unspecified;
assert domain/pole/range effects and exact log2 power effects independently.
Microsoft explicitly specifies that log1p subnormal inputs return the input
and raise UNDERFLOW without an errno report; implement that public contract
before the tiny normal arithmetic path. This is a Windows-specific effect
assertion, not adoption of a host libm algorithm.
Actual Windows execution remains unavailable: private exp/normalization mutation
and ABI checks could not be performed and remain open without a Wine substitute.

D126 implementation/acceptance result (2026-10-29): all ten new exposures
remain **partial**. Final debug/release measurements agree: log/log2 stay
within 1 ULP with no special/effect failures; log10 has 39 bound violations,
and log1p has five bound violations, eight special/classification and four
effect failures. Worst measured distance is 2 ULP. The mandatory new reference
gate fails (101 per profile), making CI fail (1). No bound/mode is waived;
independent C and 180-/220-digit Decimal witnesses investigate the reference
without replacing it. All four named guest math cases pass in both DLL
profiles. Existing exact 176-row/72,501,336-tuple regressions stay at 0 ULP.
The full matrix remains 427 pairs: 90 tested, ten partial, 327 missing, thus
337 unfinished pairs. Detailed commands/exits and final reports are in
`target/m8b/task11/logarithms/final/`; probes and earlier attempts are retained
in its parent. Proper Windows private-exp/normalization checks remain unavailable.
Task 11 stays PROGRESS, IMPLEMENTED=7, Task 12 untouched; nothing committed.

## D127. Shared extended-range integer intermediates and exponentials (M8b Task 11)

Recorded before implementation on 2026-10-29, verified next free after D126.
Continue all remaining D122 entries, not a corpus-only subset. Preserve all
uncommitted D124–D126 work and its failed acceptance evidence. No new package,
production host-math path, unsafe exception or dependency. Extend the existing
safe math core, Function/Outcome/evaluate and reference/exposure harnesses.

Share D126's independently derived full-product Q120 multiplication and
bounded binary quotient in a private fixed module. A private normalized
integer intermediate stores a sign, 121-bit significand and explicit binary
exponent. Addition aligns integers, multiplication uses the full 256-bit
product, quotient uses binary long division, square root consumes exact
radicand bit-pairs by the restoring integer method. These are internal math
primitives, not another provider or ABI framework. Each operation contributes
at most a few units at 120 fractional bits; cancellation and discarded tails
must be included in each caller's error budget. No approximate primitive is
used as an E-contract exact operation or promoted by sampling alone.

For exp/exp2/expm1 reduce to x=k*ln(2)+r with |r|<=ln(2)/2 using explicit
integer rounding and D126's interval-derived ln(2). Evaluate
exp(r)=sum(r^j/j!), j=0..48, by exact rational recurrence in extended
intermediates, then scale by 2^k before the existing destination packer.
The analytic tail is below 2^-260; the conservative normalized kernel and
reduction error allowance is 2^-104 relative over the finite result domain.
For expm1, subtract one before final packing; for |x|<1/2 use its Taylor sum
starting at x to preserve cancellation. Tiny corrections, exact exp2 integer
powers, +/-zero/infinity/NaN and directed range endpoints are separate paths.
Record independently generated range/reduction and cancellation boundaries,
coefficient formula, interval precision and reproduction commands under tools.
Provenance: NIST DLMF [4.2.19](https://dlmf.nist.gov/4.2.E19) and the
exponential addition law, independently implemented without foreign tables.
Required approximation bound stays <=1 ULP in every native precision/mode.

Public Microsoft contracts: [exp](https://learn.microsoft.com/en-us/cpp/c-runtime-library/reference/exp-expf),
[exp2](https://learn.microsoft.com/en-us/cpp/c-runtime-library/reference/exp2-exp2f-exp2l),
and [expm1](https://learn.microsoft.com/en-us/cpp/c-runtime-library/reference/expm1-expm1f-expm1l).
Keep core numerical IEEE limits separate from owning DLL error adaptation.
The exp page's infinity INVALID/_DOMAIN entry is a documented Windows
adapter policy, with no assertion of actual Windows execution. Proper Windows
private _dexp/_fdexp/_ldexp and normalization mutation/ABI checks remain
unavailable, unimplemented and explicitly retained. All new exposures remain
partial until numeric, special, effect and ABI gates actually pass.

## D128. Scalar dependency families using extended integer intermediates (M8b Task 11)

Recorded before implementation on 2026-10-29 after D127. No new dependency,
unsafe exception, host-libm implementation or framework. All retained variants
and aliases remain in D122. New public candidates remain partial until their
whole contract, full seeded matrix and DLL replay actually pass.

Per-family algorithms and pre-implementation budgets:
- atan/atan2: reflect signs, invert |x|>1, and use the pi/4 addition transform
  (x-1)/(x+1) when 1/2<x<=1. The final argument is <=1/2. Evaluate the
  alternating odd series through degree 159 (80 terms), analytic tail <2^-165;
  independently interval-generate pi, pi/2 and pi/4. atan2 selects quadrants
  from representation signs/classes, including all signed-zero/infinity pairs.
  Budget <=2^-108 relative away from exact zero, plus final rounding.
- asin/acos: atan2 of x and sqrt((1-x)*(1+x)), with operand order exchanged
  for acos. Form the product before the extended integer square root; this
  preserves endpoint cancellation. Separate |x|>1 and exact endpoints/zeros.
  Budget <=2^-104 relative over finite nonzero results; <=1 ULP still measured.
- hypot: extended integer squares, sum and restoring sqrt with scaling in the
  explicit exponent. Infinity dominates quiet NaN; signaling inputs follow arithmetic NaN propagation. Zero axes return exact abs. No
  intermediate overflow/underflow. Budget <=2^-112 relative plus final rounding.
- cbrt: split the exact binary exponent modulo three, placing the significand
  in [1,8); 16 positive Newton steps y=(2*y+x/y^2)/3 from y=1. Above the root,
  error contracts quadratically; independently retain rational iteration bounds
  under tools. Reflect sign and restore the exponent. Budget <=2^-108 relative.
- sinh/cosh/tanh: for |x|<=1 use 40 odd/even rational Taylor terms, avoiding
  subtraction of nearly equal exponentials; otherwise combine exp(x), exp(-x)
  before division by two or quotient. Saturated tanh uses signed 1 or its
  interior neighbor by mode, never an overflowing intermediate. Budget <=2^-104
  relative where nonzero, including tiny odd results and overflow thresholds.
- asinh/acosh/atanh: use the logarithmic identities with extended products and
  sqrt. For small asinh, evaluate atanh(x/sqrt(1+x*x)) by the positive odd
  series; small atanh uses that series directly (80 terms, |t|<=1/2).
  acosh forms (x-1)*(x+1) before sqrt, preserving the endpoint. atanh uses
  half log((1+x)/(1-x)) outside the small interval. Sign/domain/poles and exact
  endpoints precede the algorithm. Budget <=2^-100 relative plus final rounding.
- powers: identify exponent integrality/parity exactly from the binary input;
  handle zero/unit/infinity/NaN identities before NaN propagation. Integer
  powers through |n|<=64 use exponentiation by squaring in extended precision;
  general positive magnitude uses exp(y*log(x)). Compute log's odd series with
  normalized 121-bit relative intermediates, rather than multiplying a rounded
  binary64 log or cancellation-limited Q120 absolute result by a huge exponent.
  Negative bases require integral exponents; signs follow exact parity. Budget
  <=2^-100 relative on finite nonzero nonexceptional output, explicitly subject
  to the same <=1 ULP gate, zero/subnormal transitions and effects.

These are candidate error budgets, not passing results. Coefficients are the
independent rational Taylor recurrences; pi and logarithmic constants come
from the existing rational interval tooling. Preserve all boundary inputs,
precision, generation commands and outputs under tools; native references
still resolve only to verified libm addresses and fail on a missing symbol.

Literature: NIST DLMF [inverse circular](https://dlmf.nist.gov/4.23),
[arctangent series](https://dlmf.nist.gov/4.24.E3),
[hyperbolic identities](https://dlmf.nist.gov/4.35),
[inverse hyperbolic forms](https://dlmf.nist.gov/4.37),
and [Newton iteration](https://dlmf.nist.gov/3.8.ii).
No source/table from Wine, ReactOS, musl, glibc or fdlibm is used.
Proper Windows private-exp/normalization contracts remain unverified and are
not inferred from these public numerical algorithms. D126 failures remain open.

## D129. Relative circular reduction certificate and sin/cos/tan kernels (M8b Task 11)

Recorded before reducer/kernel implementation on 2026-10-29, after D128.
Extend the D124 integer reducer rather than adding another reduction framework.
Preserve its public signed 256-bit quarter-turn result and interval fixtures.
Add a private normalized 121-significant-bit radian residual extracted from
its full product; do not use the fixed 256-bit fraction as a radian input.

`tools/math/circular.py` independently recomputes 3072-/3328-bit pi intervals
and their agreed continued-fraction prefix through denominator >2^1026.
Best approximation of the second kind bounds every nonzero |q*pi-p| for
1<=q<=2^1026 below by the last convergent's certified positive error. The
current interval certificate yields a quarter-turn separation >2^-1086
from both integer and half-integer boundaries for every finite binary64
|x|>=1/4. Derivation: x=m*2^e, m<2^53. For e>=0, the integer/half-integer
boundary equations use q=n or 2n+1 <2^1026. For e<0, multiply by 2^-e;
|x|>=1/4 implies e>=-54, and the resulting q is <2^56. Converting the linear
form bound to quarter-turn distance loses less than 59 powers of two.
The existing reciprocal interval width <2^-1280 is thus at least 194 bits
smaller relatively, and cannot cross either boundary. For |x|<1/4, use the
exact decoded input directly. The ambiguity result remains explicit for
structural verification, never a guessed quadrant or silent zero fallback.
Preserve the full continued-fraction/error certificate and exact commands.

After complementing a negative residual, locate its highest nonzero bit
below the denominator shift and extract 121 normalized bits. Its relative
truncation error is <2^-120, plus the certified <2^-194 reciprocal error.
Multiply by the independently generated Q120 pi/2 before kernel evaluation.
Use the independent rational sin/cos Taylor recurrences, 32 terms each on
[-pi/4,pi/4]; the omitted tail is below 2^-290. Signed quadrant selection
produces sin/cos; their extended quotient produces tan without rounding the
small denominator to binary32/64. Conservative total relative budget 2^-108
for each nonzero finite sin/cos/tan result, plus final destination rounding.
Zero, infinity, NaN and final range effects are separate. All approximate
outputs retain the mandatory <=1-ULP native-reference gate without exemptions.

Literature/provenance: NIST DLMF [continued fractions](https://dlmf.nist.gov/1.12)
and [sin/cos power series](https://dlmf.nist.gov/4.19); best-approximation
proof and exact interval inequalities are retained in tools/math/README.md.
No foreign source or coefficient table. No package, unsafe exemption,
production sys/libm path or CPU-specific optional instruction is introduced.
The certificate addresses D124's global ambiguity and relative-cancellation
prerequisites, but numeric/effect/ABI acceptance remains to be measured.

D128 pre-acceptance corrections from development probes: signaling NaNs precede
pow's quiet-NaN identities and hypot's infinity/quiet-NaN selection, matching
the D122 arithmetic propagation rule. For unequal hypot operands separated by
more than 64 binary exponents, the true result is strictly above the larger
operand and less than half its ULP. Select that operand or its successor in
upward mode (including an actual directed overflow), rather than lose the
positive correction while aligning extended significands. These public
numerical rules do not infer any private primitive behavior.

## D130. Exact integer auxiliaries, quotient outputs and public representation APIs (M8b Task 11)

Recorded before implementation on 2026-10-29 after D129. Extend the existing
integer core, Function/Outcome descriptors, per-DLL adapters and reference/
ABI harnesses. No new dependency or unsafe exemption. Exact numeric functions
remain 0 ULP; integer/classification/token/data results have nonnumeric metrics.

- remquo reuses D123's exact significand division and nearest-even residual.
  Accumulate the quotient modulo eight at every division bit; nearest-quotient
  adjustment increments that residue, and quotient sign is dividend xor divisor.
  Preserve the existing fmod/remainder output contract. Write exactly four bytes
  through the existing guarded guest pointer boundary. Compare native remquo's
  remainder exactly and at least three signed quotient bits, never its optional
  additional bits. Null output follows the project's existing required-output
  invalid-parameter policy; bad pointers remain actual guest exceptions.
- ilogb counts the exact leading significand bit and returns a signed i32.
  Windows header constants are FP_ILOGB0=INT_MIN, FP_ILOGBNAN=INT_MAX;
  the Microsoft table uses FP_ILOGBNAN for infinity as well as NaN. Special
  inputs raise invalid and get their separate semantic error checks.
- lrint/llrint use explicit ambient rounding; lround/llround use nearest-away.
  First round the significand exactly, then check signed Windows i32/i64
  representability without any Rust float cast or saturation. Valid results
  must match native-precision integer references exactly. GNU long is adapted
  from 64 to Windows 32 bits by an independent representability check.
  Invalid lrint/llrint return zero with INVALID as explicitly documented by
  Microsoft. This corrects D122's earlier blanket integer-indefinite wording;
  do not infer the Windows invalid return from glibc or SSE conversion opcodes.
  Invalid lround/llround use a provisional zero+INVALID project policy, with
  their implementation-defined invalid return/handler evidence still open.
- _fpclass[f] inspects sign/exponent/fraction and returns the exact Windows
  ten-category bit code, preserving all NaN signaling/payload and FP state.
- Integer abs/div variants use Windows widths, exact truncation-toward-zero
  quotient/remainder, and the existing safe integer core. Minimum abs is
  outside the C defined domain. Zero-divisor and signed-division-overflow
  inputs raise a real guest integer divide fault in the permitted intrinsic
  boundary rather than panic in Rust or fake a successful quotient.
- nan[f] uses an independently specified payload policy: base-0 unsigned tag
  parsing modulo the destination payload bits, positive quiet NaN, invalid
  tags/default pointer produce canonical quiet NaN without flags or errno.
  This is project construction policy, not a claim of Windows payload identity.
- _fltused is a four-byte writable compiler marker, initialized to conventional
  0x9875. Its export kind/size/access are ABI checks, never ULP samples; actual
  Windows data-value verification remains unavailable and the export stays partial.

Provenance: Microsoft [ilogb](https://learn.microsoft.com/en-us/cpp/c-runtime-library/reference/ilogb-ilogbf-ilogbl2),
[lrint/llrint](https://learn.microsoft.com/en-us/cpp/c-runtime-library/reference/lrint-lrintf-lrintl-llrint-llrintf-llrintl),
[lround/llround](https://learn.microsoft.com/en-us/cpp/c-runtime-library/reference/lround-lroundf-lroundl-llround-llroundf-llroundl),
[remquo](https://learn.microsoft.com/en-us/cpp/c-runtime-library/reference/remquo-remquof-remquol),
and [_fpclass](https://learn.microsoft.com/en-us/cpp/c-runtime-library/reference/fpclass-fpclassf).
Retain installed Windows-target header identities, declarations and static
layout assertions under tools; no foreign math algorithm or coefficient is used.
Actual Windows private-exp/normalization and unresolved invalid/marker ABI
checks remain explicit gaps, not grounds to stop the other implementation.

## D131. Exact complex construction, components and polynomial helpers (M8b Task 11)

Recorded before implementation on 2026-10-29, after D130. Implement the twenty
retained E exposures: norm[f/l], _Cbuild/_FCbuild/_LCbuild,
_Cmulcc/_FCmulcc/_LCmulcc, _Cmulcr/_FCmulcr/_LCmulcr, creal[f], cimag[f],
conj[f], cproj[f]. No new dependency, unsafe exemption or reference framework.
Reuse the existing Outcome bits/extra as real/imaginary components and its
flag/error fields; extend the safe integer core with bounded sums of two exact
products. The existing 4,352-bit accumulator covers every alignment of two
binary64 products. Round EACH final component once, never an intermediate
product. Required error is exactly 0 ULP against independent rational models.

Representation functions preserve component bits, including NaN payloads and
signed zeros. Conjugation flips only the imaginary sign. Projection with any
infinite component returns positive infinity plus imaginary signed zero;
otherwise it preserves the input. These representation operations add no FP
flags. Polynomial helpers follow explicit IEEE component arithmetic (quiet
signaling NaNs, invalid infinity*zero/opposed infinities, directed cancellation
zeros, after-rounding tininess); these are project candidate edge policies,
not claims of actual Windows corner-case observation. Keep their Windows
error/handler and edge-behavior evidence gaps open and statuses partial.

Win64 uses Microsoft's aggregate structures, not GNU _Complex ABI. Use repr(C)
arrays of two f64/f32 at the DLL boundary; float complex is an eight-byte
aggregate and double complex a sixteen-byte aggregate. MSVC long double and
_Lcomplex components are binary64, never MinGW's extended-precision typedef.
Guest calls use explicit matching Microsoft-layout structures and check hidden
aggregate return, field offsets, shadow/register classes and per-DLL state.
The independent host model uses Python standard-library Fraction arithmetic
and integer-directed packing, not a copied Horner/product routine or glibc
norm symbol that does not exist. Preserve its exact seed/boundary protocol,
raw/stratified counts, commands, outputs and witnesses under tools/target.

Primary ABI/operation references: Microsoft [complex support](https://learn.microsoft.com/en-us/cpp/c-runtime-library/complex-math-support),
[construction](https://learn.microsoft.com/en-us/cpp/c-runtime-library/reference/cbuild-fcbuild-lcbuild),
[norm](https://learn.microsoft.com/en-us/cpp/c-runtime-library/reference/norm-normf-norml1),
[complex product](https://learn.microsoft.com/en-us/cpp/c-runtime-library/reference/cmulcc-fcmulcc-lcmulcc),
and [complex-real product](https://learn.microsoft.com/en-us/cpp/c-runtime-library/reference/cmulcr-fcmulcr-lcmulcr).
No foreign implementation/table is used. The analytic complex families still
require their separate branch-cut kernels and native-precision C reference
shim; exact component models do not establish their completion.

## D132. Directed tiny corrections and exact power identities (M8b Task 11)

Recorded before implementation on 2026-10-29 after D131. D128/D129 sampling
exposed a real limitation of any fixed-width working significand: a nonzero
analytic correction can disappear before a directed final rounding. For
|x| < 2^-ceil((fraction_bits+5)/2), bound the odd-function leading correction
by |x|^3/(1-x^2). It is less than one eighth of the smaller adjacent destination
ULP. Nearest therefore returns x; directed modes choose x or its immediate
neighbor in the known correction direction. atan/asinh/tanh/sin decrease
magnitude; asin/sinh/atanh/tan increase it. The cosine correction decreases
one by x^2/2+O(x^4), below one eighth ULP at that threshold. Preserve sign,
nonzero inexact and after-rounding underflow, including a rounded signed zero.
This is independently derived from their power series, not a host workaround.

For atan2 with positive second argument and ratio exponent below -64, the
atan attenuation is smaller than 2^-128 relative. A ratio of two at-most-53-bit
integers is either exactly binary, or at least 2^-106 relative from a binary
rounding boundary. Detect the exact-binary case by removing the denominator's
powers of two and testing integer divisibility; represent its negative analytic
correction by one low working bit before final rounding. Preserve the ordinary
extended quotient otherwise. Do not copy glibc's tiny directed classifications.
Explicit pow(x,1)=x is exact, with no range error, even for subnormal x.
These corrections do not resolve other reference disagreements or establish
Windows private behavior. Retain the <=1 ULP gate and failing witnesses.

## D133. Independently derived error-function candidates (M8b Task 11)

Recorded before implementation on 2026-10-29 at `d6694a7`, after verifying
the branch, clean tree and next free decision number. Extend the existing
safe integer intermediates, descriptors, verified native references and DLL
adapters for erf/erff/erfc/erfcf. No package, download, unsafe exception or
production host math path. These four exposures remain partial; the four
retained `_o_` exposures still require their own ABI evidence and replay.

For 0<=x<1, independently evaluate the alternating series
`erf(x)=2/sqrt(pi) sum((-1)^n*x^(2n+1)/(n!*(2n+1)))` through n=47.
The first omitted term bounds the error by `2*x^97/(48!*97*sqrt(pi))`;
the relative bound is below 2^-200. Erfc uses one minus this value only
on this interval, where erfc(x)>0.15 so cancellation loses fewer than
three bits. For x>=1, compute erfc directly as
`exp(-x*x)/sqrt(pi)/(x+(1/2)/(x+1/(x+(3/2)/(x+...))))`.
This is the equivalent all-x-denominator form of DLMF 7.9.1, obtained by
multiplying alternate levels by x and 1/x. Its positive adjacent convergents
bracket the value. Use depths 1024/320/128/64/48 on intervals starting at
1/2/4/8/16 respectively. Rational certificates must establish a relative
gap below 2^-120 at each lower endpoint. Denominator polynomials have
positive coefficients; their consecutive product has lowest degree one.
Thus x times the absolute gap decreases for x>=the endpoint; the lower
bound `x/(x*x+1/2)` gives the uniform relative bound from the endpoint.

Use D127's 121-bit normalized integer arithmetic and exponential, with
an initial conservative accumulated error allowance 2^-100 relative for
nonzero results. Backward positive fractions do not cancel. The square of
a binary32/64 input fits exactly in 106 bits. For x<32 the exponential
argument/reduction remains within the existing bound. Independently generate
Q120 1/sqrt(pi) using 384-/512-bit Machin intervals and integer square-root
enclosures, retaining both complete certificates. All coefficients are the
displayed rational recurrences; none comes from another runtime.

Use analytic saturation rather than losing a correction in the working
significand: x>=8 has erfc(x)<2^-96, so erf is signed one or its interior
neighbor, and negative erfc is two or its predecessor, selected by mode.
Finite positive x>=32 has 0<erfc(x)<2^-1480 and packs to zero or minimum
subnormal with underflow/inexact. Tiny erfc inputs below 2^-60 round around
one by the known sign of erf; zero and infinities have exact separate paths.
Arithmetic NaNs use the existing propagation policy. Underflow is after
rounding; erf's lack of errno reporting is an owning-adapter policy, distinct
from its numeric flags. Public erfc range errors map to ERANGE. Exact Windows
handler/corner evidence remains open; no guessed private ABI is added.

Provenance: NIST DLMF [7.6.1](https://dlmf.nist.gov/7.6.E1),
[7.9.1](https://dlmf.nist.gov/7.9.E1), and Microsoft
[erf/erfc](https://learn.microsoft.com/en-us/cpp/c-runtime-library/reference/erf-erff-erfl-erfc-erfcf-erfcl).
Tooling must retain independent high-precision tail/transition inputs,
coefficients, precisions, commands and outputs. Native binary32/64 comparisons
keep all four modes, full raw/stratified budgets, boundary neighbors, state,
effects and <=1 ULP without exemptions. Existing failed gates remain failures.

## D134. Function-specific binary range-transition tuples (M8b Task 11)

Recorded before implementation on 2026-10-29 after D133. Close the identified
sampling gap for public hypot/pow candidates without changing their kernels
or relaxing the mandatory native comparison. No new package or dependency.

Generate tuples with Python standard-library exact Fraction and independently
repeated 240-/300-digit Decimal arithmetic. For hypot, fix one operand at
selected representable fractions of the maximum finite value, then compute
the other as sqrt(T*T-x*x). Include T=maxfinite, the nearest overflow midpoint,
and the next power of two, plus minimum-normal/tininess midpoints, exact
Pythagorean triples, and very unequal exponents. Both precision-specific input
anchors must agree between working precisions. This avoids the previous
generic Cartesian set missing the curved overflow surface. Squares and sums
for the threshold construction are exact integers/rationals before sqrt.

For pow, choose exact binary bases above/below one (including each immediate
neighbor), and independently solve y=ln(T)/ln(x). T includes maximum finite,
the nearest overflow midpoint, the next power of two, minimum normal, its
half-minsubnormal neighbors, and half/one/one-and-a-half minimum subnormal.
Input anchors are obtained directly from high-precision values with an
independent integer nearest-even packer, never by double rounding through
binary64 for binary32. Include negative-base odd/even integer neighborhoods
and reciprocal bases. Test +/-16 encoding neighbors in EACH input coordinate,
operand interchange for hypot, and signs. Preserve generated exact tuples,
target formulas, working precision and certificates under tools/math.

Extend the existing native run_references and exposure fingerprint/replay
paths; no parallel harness or DUT-located threshold. Finite results retain
<=1 ULP; zero/infinity/sign/subnormal/effects are checked separately and every
failure is retained. These added boundaries establish sampling coverage,
not acceptance of still-failing scalar candidates or Windows handler policy.

## D135. Public x64 floating-point control/status (M8b Task 11)

Recorded before implementation, following D134. Implement the documented
`_control87`, `_controlfp`, `_controlfp_s`, `_statusfp` and `_clearfp` contracts
using the existing SSE2 boundary. x64 reads/changes MXCSR only; preserve x87,
status bits during control changes, and unrelated/reserved hardware fields.
Translate Windows exception masks/status (INVALID=0x10, DENORMAL=0x80000,
ZERODIVIDE=8, OVERFLOW=4, UNDERFLOW=2, INEXACT=1) independently from their
architectural bit positions. Rounding is Windows bits 8..9 versus MXCSR 13..14.
Denormal control uses SAVE=0, FLUSH=1, operands-only=2, results-only=3 in bits
24..25. `_controlfp` and its secure version preserve the denormal exception
mask; `_control87` may alter it. The secure routine reports the resulting
control, not the previous value. Precision control is unsupported on x64 and
invokes the existing invalid-parameter policy with EINVAL if it returns.

Put the pure bit translation in safe no_std crt. The permitted intrinsic
boundary reads the hardware capability mask with FXSAVE before changing
optional DAZ: unavailable bits must never be loaded. Expose constrained
Windows control operations, not arbitrary safe raw control-register writes.
Clear only the six architectural status flags for `_clearfp`, returning the
previous translated flags. Pointer writes stay in guest-common's boundary.
No dependencies, guessed private aliases, production host math or acceleration.

These are exact nonnumeric state operations: no coefficient/error allowance.
Test the independent Windows/architectural field truth table, all 64 status
and mask combinations, all rounding/FTZ/DAZ states, preserved bits, seeded
100,000 state tuples per exposure/mode, actual DLL calls, separate CRT errno,
invalid handler behavior and bad output pointers. Keep statuses partial until
all required integration/environment acceptance is established. Broader fenv
objects and private error/exception APIs need independently established ABI.

Primary contracts: Microsoft [_control87/_controlfp](https://learn.microsoft.com/en-us/cpp/c-runtime-library/reference/control87-controlfp-control87-2),
[_controlfp_s](https://learn.microsoft.com/en-us/cpp/c-runtime-library/reference/controlfp-s),
[_statusfp](https://learn.microsoft.com/en-us/cpp/c-runtime-library/reference/status87-statusfp-statusfp2),
[_clearfp](https://learn.microsoft.com/en-us/cpp/c-runtime-library/reference/clear87-clearfp).
No change to the existing native-libm acceptance rule is authorized or made.

## D136. Installed MPFR as an additional diagnostic reference (M8b Task 11)

Recorded before use. The host already has libmpfr.so.6, libgmp and mpfr.h;
no installation/download is needed or authorized. Use the unmodified system
MPFR library ONLY in standalone host diagnostic tooling, never in production
crt or guest DLLs. Record version/library identity and build/link commands.
This adds independent mathematical evidence alongside the mandatory glibc
gate; it does not silently waive that gate or promote any API status.

For finite scalar results, evaluate the mathematical operation with MPFR at
256 bits once downward and once upward. Convert BOTH interval endpoints to
the destination native precision under the requested mode. Accept a reference
encoding only if both endpoints give the same bits; otherwise double working
precision up to a recorded cap and fail visibly if unresolved. The original
binary32/binary64 inputs are represented exactly. This interval construction
avoids double rounding and does not treat agreement of two approximate point
computations as a proof. Include subnormal/overflow conversion in the native
packing operation. Keep NaN payload, signed-zero policies, errno, flags and
Windows behavior as separately specified checks: MPFR's mathematical NaN is
not a substitute for a Windows ABI descriptor. Preserve inputs/results and
unresolved cases. The MPFR implementation and tables are not copied.

MPFR documents correctly rounded transcendental results and directed rounding:
[MPFR semantics](https://www.mpfr.org/mpfr-current/mpfr.html#Rounding).
Use only guaranteed correctly rounded functions (not faithful rounding).
This diagnostic dependency remains host-tool-only, dynamically linked to the
installed library; no Cargo production dependency or unsafe-lint exception.

## D137. Original real gamma/log-gamma kernels (M8b Task 11)

Recorded before implementation. Extend the existing integer Wide/log/exp and
small-angle sine/cosine kernels for tgamma[f] and lgamma[f]. Independently
derive Bernoulli numbers by the rational recurrence
`B_n=-sum(binomial(n+1,k)*B_k,k=0..n-1)/(n+1)`. No copied coefficients or
production library dependency. Generate normalized 121-bit coefficient floors
and rigorous Machin-pi/atanh-log intervals at 384/512 bits for ln(pi) and
ln(2*pi)/2; preserve inputs, rational coefficients and certificates.

For x>0 use recurrence to shift x to >=16 and DLMF 5.11.1 with 24 Stirling
terms `B_(2k)/(2k*(2k-1)*x^(2k-1))`. DLMF's positive-real remainder is bounded
by the first omitted term; at 16 the exact generated bound is <2^-124 and
monotonically decreases. Keep a conservative accumulated absolute allowance
2^-108 for small-argument log-gamma evaluation and relative allowance 2^-105
away from cancellation, including log/exp primitives. These are working error
budgets, not proof that a cancelled result meets 1 ULP. Explicitly sample
lgamma zeros, negative reflection roots and pole neighbors, retaining any
failed bound until fixed; do not promote from a generic finite pass.

For negative nonintegers use
`log|Gamma(-a)|=log(pi)-log(a)-log|sin(pi*a)|-log(Gamma(a))`.
Extract the integer/parity and binary fraction of a EXACTLY before multiplying
by pi; use symmetry to keep the sine/cosine argument within pi/4. This avoids
losing distance from a negative integer. Sign is minus the sign of sin(pi*a).
All sufficiently large binary inputs are integers and take the pole/domain
path. Tiny magnitudes below 2^-64 may use -log(a) or signed reciprocal with
an omitted absolute gamma correction <1 and a log correction <2^-63, each
well below the destination ULP at those magnitudes; still check directed
class/effect behavior. Positive integral tgamma uses factorial products,
preserving exact representable factorials and their flags. Zeros, poles,
infinities, NaNs and exact lgamma(1)=lgamma(2)=0 are separate paths.

Microsoft specifies signed infinity at tgamma signed zero, domain NaN at
negative integers/-infinity, and positive infinity at lgamma poles and either
infinity. Use existing error/handler ownership. Four new exposures remain
partial pending all native/full environment/ABI acceptance; aliases are not
guessed. Preserve 100k raw PLUS 100k stratified per precision/mode and the
unchanged <=1 ULP gate; MPFR interval diagnostics add independent evidence.

Provenance: [DLMF Stirling/remainder](https://dlmf.nist.gov/5.11),
[recurrence/reflection](https://dlmf.nist.gov/5.5), Microsoft
[tgamma](https://learn.microsoft.com/en-us/cpp/c-runtime-library/reference/tgamma-tgammaf-tgammal),
[lgamma](https://learn.microsoft.com/en-us/cpp/c-runtime-library/reference/lgamma-lgammaf-lgammal).

## D138. Correctly rounded native-format MPFR diagnostics (M8b Task 11)

Recorded before implementation, after D137. Add a second, independent host
reference execution mode to the D136 tool for full sampled-stream diagnostics.
MPFR guarantees correctly rounded operations at the requested precision. To
emulate binary64, set precision 53, emin=-1073, emax=1024; for binary32 set
precision 24, emin=-148, emax=128. Preserve the function's ternary rounding
result and pass it to mpfr_subnormalize under the SAME requested rounding
mode. This implements gradual subnormal rounding without double rounding;
simply converting an already-rounded small MPFR number would not suffice.
Exact native inputs fit these formats. Record mode, limits, precision, version
and library identity. Compare this reference with D136 directed intervals on
retained witnesses and explicit halfway/normal/subnormal/overflow limits before
using it over the complete existing sample stream.

This changes neither the 1 ULP accuracy requirement nor the mandatory glibc
acceptance gate. It adds mathematical numeric/class measurements and fails
visibly on disagreement. No installation, production dependency, new unsafe
or copied implementation. Full-bit flags/errno/handler contracts remain
independent; MPFR's flags do not define Windows behavior.

Primary API contract and IEEE emulation procedure:
[MPFR floating-point functions/subnormalize](https://www.mpfr.org/mpfr-current/mpfr.html#Floating_002dPoint-Functions),
[MPFR IEEE-754 emulation](https://www.mpfr.org/mpfr-current/mpfr.html#MPFR-and-the-IEEE-754-Standard).

## D139. Complex magnitude, argument and square root (M8b Task 11)

Recorded before implementation. Extend existing ComplexFunction/Outcome and
Microsoft aggregate adapters for cabs[f], carg[f], csqrt[f], plus documented
legacy `_cabs(struct _complex)`. Do not add guessed `_o_` aliases. Reuse public
hypot/atan2 semantics and the original normalized integer Wide sqrt/divide.
For finite z=a+ib, compute r=sqrt(a*a+b*b) with extended exponents, then
`t=sqrt((r+abs(a))/2)`. When a>=0, return `(t,b/(2*t))`; when a<0 return
`(abs(b)/(2*t),copysign(t,b))`. This avoids cancellation of the small component
and intermediate native overflow/underflow. Axis/zero inputs are separate,
preserving signed branch-cut zeros and exact square roots. Explicit infinity
and arithmetic NaN descriptors precede finite arithmetic; qNaN payload/sign
handling is project D122, not an accidental C complex multiplication.

Use the existing 121-bit intermediates and a conservative normalized error
allowance 2^-108 in the finite cancellation-free path. Magnitude and argument
inherit the existing hypot/atan2 budgets and exact limits. This is not a claim
of passing acceptance: retain all >1 ULP, class and effect failures, especially
near axes and subnormal output boundaries. Final underflow is after rounding;
representation helpers and the D131 exact complex gate remain 0 ULP.

Native analytic references MUST use a separately compiled C99 complex shim,
native float/double complex types and verified dlopen/dlsym/dladdr symbols.
Never call GNU complex functions through Microsoft aggregate pointers or use
an exact polynomial model as a reference for analytic functions. Extend the
existing host reference target and aggregate guest case with full raw PLUS
stratified budgets, boundary Cartesian products, all modes, effects/state and
per-exposure ABI replay. Keep candidate statuses partial until all criteria.
No package installation, copied algorithms, production libm, unsafe exception
or parallel production framework.

Primary contracts: Microsoft [complex types/functions](https://learn.microsoft.com/en-us/cpp/c-runtime-library/complex-math-support),
[csqrt branch cut](https://learn.microsoft.com/en-us/cpp/c-runtime-library/reference/csqrt-csqrtf-csqrtl),
[legacy _cabs](https://learn.microsoft.com/en-us/cpp/c-runtime-library/reference/cabs).
Full Windows analytic/legacy handler and corner observations remain open.

## D140. Strict positive hypot correction before working-precision loss (M8b Task 11)

Recorded before implementation after the full D138 native-format stream found
real DUT overflow-class failures. For `(maxfinite,0x7be0000000000000)`, upward
hypot must overflow: both finite operands are nonzero, so the mathematical
result is strictly above maxfinite. At exponent gaps 61..64 the smaller square
can vanish in the 121-bit working sum; the previous >64 shortcut was too late.

Use the exact dominance limit for exponent gaps greater than
`(fraction_bits+3)/2` (>=28 for binary64, >=14 for binary32). If a is the
larger operand, `b/a < 2^(1-gap)` and
`0 < hypot(a,b)-a < a*(b/a)^2/2`.
The displayed gaps put this strictly below half a destination ULP, including
subnormals. Nearest/down/zero therefore return a and upward returns its next
encoding; maxfinite upward becomes infinity with overflow/inexact. Final
tininess remains after rounding. Keep both zero cases exact. This is an
analytic correction, not matching glibc or relaxing an accuracy bound.

The MPFR additional diagnostic also records the PREEXISTING D122 special
policy separately: MPFR cannot represent a signaling NaN. Hypot(infinity,
sNaN) must therefore use the independent project NaN quieting descriptor,
not MPFR's result after its input has already become a mathematical NaN.
Record these policy tuples and assert their exact quieted payload in the
D138 tool. Keep finite mathematical/class comparisons unchanged. Native glibc
comparisons remain mandatory and unchanged.

D140 diagnostic addendum, before the corresponding harness edit: D126 already
requires Windows log1p(subnormal)=the input encoding, with underflow/inexact
and no errno report. Preserve that explicit compatibility rule. The MPFR tool
must assert that exact identity and count those cases separately, while still
recording their mathematical finite ULP distance (<=1). Mathematical rounding
can cross zero/minnormal in 12 retained rows; this does not authorize changing
the existing Windows contract. No other class or numeric failure is waived.

## D141. Installed MPC analytic-complex diagnostic reference (M8b Task 11)

Recorded before use, after the D139 native C shim retained csqrt disagreements
up to 5 ULP and range/class/effect witnesses. The host already has libmpc and
mpc.h; no installation/download. Add ONLY standalone host mathematical
reference tooling against the unmodified installed MPC/MPFR/GMP libraries.
Record versions, verified symbol ownership and build commands. No production
or guest dependency, copied algorithm or unsafe exception.

For cabs/carg/csqrt evaluate exact native input components at 256 bits with
both components rounded downward, then upward. MPC provides correctly rounded
component results and ternary inexactness for each component. Convert each
component interval to the requested native precision with D136's strict-
endpoint handling. Require matching encodings or increase precision to a
bounded cap. Keep MPFR's exponent range wide during the operation so native
subnormal/overflow rounding happens only in the final conversion. Inputs,
per-component certificates, unresolved intervals and class/ULP failures must
be retained; special Windows NaN/branch/error policies are checked separately.
These are additional mathematical diagnostics; mandatory glibc gates remain.

Primary contract: [GNU MPC documentation](https://www.multiprecision.org/mpc/documentation.html).

## D142. Correctness-preserving MPFR/MPC mathematical acceptance (M8b Task 11)

The user explicitly authorized: "Use MPFR/MPC; preserve accuracy" after the
full sampled diagnostics and exact native-reference counterexamples were
presented. This supersedes D122/Task 11's mandatory approximate-function
comparison against glibc; it does NOT change the <=1 ULP limit, exact-operation
0 ULP requirement, sample budgets, special classes, Windows effects, retained
427 pairs, Task 11 exit criteria or IMPLEMENTED=7. Task 12 stays untouched.
No commit/push/PR or installation/download is authorized.

Use unmodified installed MPFR for approximate scalar mathematical acceptance
and MPC for analytic complex components, with D136/D138/D141 verified rounding
and subnormal procedures. Missing libraries, unsupported operations, unresolved
intervals, nonzero child exits or insufficient samples FAIL visibly. Record
versions, library identities, exact counts, precision and worst witnesses.
Build host-only reference tools automatically for reference tests/CI; preserve
no_std safe allocation-free production cores and import-free guest DLLs.
Document host development/CI dependencies; no production library edge.

Retain every glibc numerical/class/effect comparison and its raw logs as
comparative diagnostics. Do not deliberately bias a candidate to a demonstrated
native error. Mathematical acceptance and independent Windows semantic/error/
handler/state checks must both pass. MPFR/MPC flags alone do not define Windows
behavior: in particular MPFR subnormalize can report underflow on exact tiny
results, whereas the D122 project contract requires inexactness plus tininess
after rounding. Derive these predicates explicitly from certified values and
ternary exactness. Keep all preexisting documented compatibility policies and
check their exact descriptors separately, including D126 log1p subnormals and
D122 signaling NaNs. This authorization cannot waive any unrelated failure or
serve as evidence for private Windows ABIs or handler behavior.

## D143. Exact dyadic boundary classification for principal complex roots (M8b Task 11)

Recorded before implementation. D141's 17,871,456-tuple MPC stream found 44
real class failures, although every finite component is within 1 ULP. Tiny
imaginary corrections can disappear from the 121-bit denominator and change
which side of zero/minnormal the result rounds to. Fix the DUT, not the test.

For either nonnegative root component c of z=a+ib (b!=0), write A=a for the
real component and A=-a for the imaginary magnitude. The exact value satisfies
`4*c^4-4*A*c^2-b^2=0`. For c>=0 this polynomial's sign is the sign of c minus
the true component: its other root in c^2 is negative. Compare candidate native
values and exact dyadic halfway points using integer products and signed sums.
A 112-limb accumulator with low exponent -4352 covers all terms: halfway
c>=2^-1075, c<=2^513, degree-four terms through exponent 2054; midpoint mantissas
fit 55 bits and their fourth powers fit 256 bits. No coefficient approximation,
FP arithmetic, allocation, dependency or unsafe. Keep positive/negative sums
separate for exact cancellation and compare their full integers.

Use this exact refinement near zero/subnormal/normal boundaries; the existing
cancellation-free Wide approximation supplies all other <=1 ULP candidates.
Bracket neighbors from the approximate candidate, with a bounded exact binary
search fallback, then choose directed rounding or nearest with exact midpoint
tie/parity. Negative imaginary rounding swaps upward/downward magnitude modes.
Exact components have no spurious underflow; otherwise apply after-rounding
inexact/tiny flags. Axis cases remain separate. Validate all reported witnesses
against MPC, plus signed zero/halfway/minnormal regressions in both precisions
and all four modes. No acceptance bound or class requirement is relaxed.

## D144. Exact dyadic power and tiny Pythagorean effects (M8b Task 11)

Recorded before implementation while building the D142 independent effect
oracle. Approximate functions can have exact dyadic special results; do not
report underflow for an exactly representable tiny result. In hypot's tiny
range, native subnormal encodings are exact integer minsub units. Test
`a_units^2+b_units^2=result_units^2` in u128 and return an exact outcome when
it holds (e.g. hypot(3,4) minsub units =5). Other nonzero pairs keep the strict
inexact/after-rounding-tininess behavior. FTZ still follows D122's explicit
flush policy, including flags for flushing an exact subnormal.

For powers, express |x|=m*2^e with m odd, and positive y=N*2^k with N odd.
A dyadic result for k<0 requires m to be a perfect 2^-k power and e*N divisible
by 2^-k. Independently test repeated exact integer square roots of m (at most
five for a <=53-bit odd input; any larger root degree forces m=1, already the
existing power-of-two case). Form the resulting odd mantissa by checked
integer powers only while it fits the native precision, then use the existing
exact packer with its exact exponent. Negative y with m>1 has an odd denominator
and cannot be dyadic. Positive powers whose odd result exceeds native precision
cannot be exact even when the overall value is subnormal. This covers exact
integer and noninteger dyadic powers without routing them through log/exp.
All remaining approximations keep the same 1 ULP/error budget and flags.

Add both-precision/all-mode regressions for exact tiny integer and fractional
powers and exact tiny Pythagorean triples, including explicit FTZ/DAZ/old state.
No library, approximation coefficient, tolerance change or guessed Windows ABI.

## D145. Scalar standard floating-environment controls (M8b Task 11)

Recorded before implementation. Add fegetround/fesetround/feclearexcept/
fetestexcept using the existing D135 safe Windows-field translation and
constrained SSE2 boundary. Microsoft's public fenv.h defines FE rounding as
_MCW_RC's bits 8..9 and FE exception masks as the five Windows status bits
0..4, excluding the denormal-operand status. On x64 these APIs affect SSE
state, preserving x87. Query operations change no state. Clearing affects
only requested supported status flags, preserving denormal, controls and other
sticky bits. Unsupported round values return nonzero without a state change;
valid modes return zero. Do not expose arbitrary safe MXCSR writes.

Extend math_control's independent 100,000-state-per-mode actual-DLL tests for
all four APIs, all rounding/FTZ/DAZ/old status combinations supported by the
processor, unsupported modes, thread isolation and separate CRT errno. ABI
argument/return widths follow the Microsoft declarations. Reference export
metadata's historical `data` label for these names is not a function prototype;
the public header/doc contract and typed DLL calls are authoritative. Do not
hand-edit generated reference metadata.

The two-word fenv_t/fexcept_t object format includes implementation-specific
encoding (_Fenv0/_Fenv1); do not infer it merely from the public structure or
substitute the Linux layout. Those remaining object APIs require an established
encoding contract and stay missing. No guessed private export or new package.
Primary ABI: Microsoft's original [UCRT fenv.h](https://raw.githubusercontent.com/huangqinjin/ucrt/master/include/fenv.h)
(header only; no inline implementation copied), Microsoft
[fegetround/fesetround](https://learn.microsoft.com/en-us/cpp/c-runtime-library/reference/fegetround-fesetround2),
[feclearexcept](https://learn.microsoft.com/en-us/cpp/c-runtime-library/reference/feclearexcept1),
[fetestexcept](https://learn.microsoft.com/en-us/cpp/c-runtime-library/reference/fetestexcept1).

## D146. Preserve original signaling-NaN arithmetic descriptors in certified references (M8b Task 11)

Recorded before the reference-model edit. The first D142 full release suite
passes 16 tests; extended acceptance retains 64 pow class failures, with zero
finite bound, effect or semantic failures. They are `pow(sNaN,0)` and
`pow(1,sNaN)`: converting the signaling input to MPFR's mathematical NaN before
applying pow loses D122's signaling-NaN quieting/invalid rule, so MPFR returns
the quiet-NaN identity 1. The DUT correctly returns the first quieted original
NaN with INVALID and no semantic errno error.

Generalize the already required D122 original-input descriptor to ALL captured
approximate scalar arithmetic: if any relevant original operand is signaling,
assert the exact quieted FIRST NaN payload/sign and INVALID/Error::None before
comparing mathematical outputs. Count these policy cases explicitly. Ignore
unused operands for unary calls. Quiet NaN identity/Infinity cases continue
through the documented function-specific rules. No finite comparison, sample,
class requirement or error bound changes. This is reference input-fidelity,
not a production kernel change or a newly invented Windows behavior.

## D149. Header-established classification and public FP accessors (M8b Task 11)

Recorded before implementation. Microsoft's original UCRT corecrt_math.h maps
fpclassify directly to _dclass/_fdclass/_ldclass and defines its exact signed
short codes: zero 0, normal -1, subnormal -2, infinity 1 and NaN 2. Implement
these three established value classifiers independently with integer field
inspection in a safe no_std private module. Preserve signaling NaN bits, old
flags, errno, rounding, FTZ/DAZ and x87: classification performs no arithmetic.
MSVC long double uses binary64. No constants, approximation or external math
implementation is needed; the error budget is exactly zero. A prototype alone
does not establish other private mutation contracts or exact sign encodings.
Keep private exp, normalization, uncertain _o_ and pointer-mutation gaps open.

The original float.h defines FLT_ROUNDS as __fpe_flt_rounds(). Implement its
public int(void) accessor by translating the current SSE rounding mode to C's
0=toward zero, 1=nearest, 2=upward and 3=downward codes. This query preserves all
state. The original signal.cpp establishes __fpecode as a writable pointer to
the current thread's initially zero FP error code. Reserve a separate four-byte
slot in the existing per-DLL PTD, preserving its lifetime and last-error rule.
Explicit raise(SIGFPE) temporarily supplies _FPE_EXPLICITGEN=0x8c through this
slot and the existing second handler argument, restoring the previous slot
value after a returning handler. Preserve existing non-FP signal behavior;
do not claim unimplemented hardware-signal or process/thread handler semantics.

Add seeded 100,000-tuples-per-mode typed actual-DLL checks for each classifier
and accessor, all classes and NaN payloads, current/old FP state, separate CRT
errno, last error, stable pointer/write persistence, actual thread isolation and
explicit signal-code restoration. New exports remain partial until the whole
D122 acceptance contract and relevant actual Windows evidence pass.

Primary ABI and state contracts: Microsoft's original
[corecrt_math.h](https://raw.githubusercontent.com/huangqinjin/ucrt/master/include/corecrt_math.h),
[float.h](https://raw.githubusercontent.com/huangqinjin/ucrt/master/include/float.h),
[signal.cpp](https://raw.githubusercontent.com/huangqinjin/ucrt/master/misc/signal.cpp)
and [PTD allocation](https://raw.githubusercontent.com/huangqinjin/ucrt/master/internal/per_thread_data.cpp).
Only declarations, constants and observable state contracts are used; no
floating-point algorithm or implementation table is copied.

## D147. Original Bessel kernels and full integer-order coverage (M8b Task 11)

Recorded before implementation. Retain all six D122 double exports j0/j1/jn/
y0/y1/yn and the entire signed i32 order domain. Derive base J0/J1 from their
factorial power series and Y0/Y1 from differentiated harmonic-number series.
Use normalized integer arithmetic with at least 256 significand bits for the
alternating sums through |x|=64: large intermediate terms cancel and the
existing 121-bit final arithmetic alone cannot meet the error budget. Generate
Euler's constant from rational harmonic numbers and an Euler--Maclaurin
remainder, and pi from the existing independent Machin interval generator.
No implementation or coefficient table is copied from another libm.

Above 64, independently generate Hankel coefficients by
`a_k=a_(k-1)*(4*nu^2-(2*k-1)^2)/(8*k)` and bound both retained even and odd
series by their first omitted terms under DLMF 10.17(iii). Reduce x-pi/4 in
the certified reciprocal-product representation before conversion to radians;
subtracting a rounded pi/4 or forming sin(x)-cos(x) loses significant phase
bits near zeros. Root owns that shared reducer extension separately.

The preimplementation budget is <2^-125 absolute for the base small-argument
series, <2^-125 times the asymptotic amplitude above 64, and <2^-110 relative
in the final normalized arithmetic away from mathematical zero. Derivation
certificates must establish the truncation and accumulated arithmetic terms,
and targeted native input neighbors of Bessel zeros must test the cancellation
budget. Tiny J1 retains the strictly negative cubic correction so directed
rounding and after-rounding tininess are classified correctly.

General integer order requires bounded work, stable recurrence where certified,
and independently derived uniform/turning-point treatment for large orders;
never loop proportionally to an unchecked i32 order or replace difficult
finite values by zero. No partial family is promoted as complete. Exact
symmetries handle order/sign, including i32::MIN without signed overflow.
Apply the existing D122 NaN, signed zero, pole/domain, flags, errno, FTZ/DAZ
and state contract. MPFR is D142's mathematical acceptance reference with the
unchanged <=1 ULP limit; retain all glibc diagnostics independently. Require
100,000 raw plus 100,000 stratified inputs per base/precision/mode and targeted
zeros/recurrence/order/range seams, plus actual-DLL ABI/state tests. Record any
unproved region honestly; IMPLEMENTED stays 7 and Task 12 stays untouched.

Primary mathematical identities and real remainder conditions:
[DLMF 10.8](https://dlmf.nist.gov/10.8),
[DLMF 10.17](https://dlmf.nist.gov/10.17),
[DLMF 10.20](https://dlmf.nist.gov/10.20).

## D148. Original analytic complex functions and precision refinement (M8b Task 11)

Recorded before implementation. Retain all sixteen remaining analytic complex
bases, both native precisions, principal branches and signed branch-side zeros.
Construct exp/log, circular/hyperbolic pairs and inverse identities from their
defining power series and principal logarithm/root identities. Derive constants
with rational directed interval arithmetic; no foreign libm algorithm or table
is incorporated. Preserve the independently validated cabs/carg/csqrt baseline.

Use a private normalized fixed-size integer significand, with a const-generic
limb count. Six limbs provide 384 working bits for ordinary complex arithmetic
and the independently derived Bessel series. Forty limbs provide 2560 bits for
large power phases and near-cancelling identities. Arbitrary native cpow inputs
can multiply a logarithmic phase by a factor near 2^1024; a 121-bit product is
insufficient. The wide tier reserves 1024 bits for phase growth, 1074 bits for
native tiny results and over 400 guard bits. Products retain every partial
integer product before truncation; normalized division and roots refine an
independent 121-bit integer seed. Error accounting must include every discarded
low part, propagation through cancellation, series tails and reduction errors.
An unproved or untested region remains partial and is never silently replaced
with a zero or claimed complete.

Compute log modulus near the unit circle from the signed normalized delta
`(a-1)*(a+1)+b*b`, choosing a as the larger component, and use log1p(delta)/2;
rounding hypot to one first loses mathematical information. Preserve composite
tiny corrections jointly: in exp(a)*sin(b)/b, the leading change is a-b*b/6,
whose sign cannot be inferred from sin alone. Use cancellation-resistant
principal inverse identities and retain both sides of each branch cut.

D142 MPC is the mathematical acceptance oracle with the unchanged <=1 ULP
limit. Retain native C99/glibc diagnostics and separately enforce zero/normal/
subnormal/infinity/NaN classes, flags, CRT errors, handlers and state. Extend the
full raw-plus-stratified/boundary stream and actual Microsoft aggregate ABI
guest replay to every base and precision/mode, including binary powers. Record
derived constants, truncation certificates and actual test outcomes separately
from the algorithm plan. IMPLEMENTED remains 7; Task 12 remains untouched.

Primary mathematical identities: [DLMF 4.2](https://dlmf.nist.gov/4.2),
[DLMF 4.23](https://dlmf.nist.gov/4.23),
[DLMF 4.37](https://dlmf.nist.gov/4.37).

## D155. Complex nonfinite semantic descriptors remain separate from MPC accuracy

D142 does not delegate NaN/Windows semantics to MPC. C23 draft N3220 Annex G
specifies complex nonfinite result components, distinguishes required signs
from unspecified sign choices, and permits some optional invalid exceptions.
Use its original declarations and observable contracts, never foreign numerical
algorithms. Finite components remain subject to strict MPC <=1 ULP acceptance;
the exception below is confined to the explicitly named nonfinite case.

MPC 1.4.1 returns NaN+iNaN for cacosh(+-0+iNaN). Annex G.6.3.1 instead
requires NaN plus an imaginary half-pi with unspecified sign. The independent
semantic descriptor chooses positive half-pi, obtained from strictly rounded
MPFR pi intervals; preserves the original first NaN payload, quiets signaling
NaNs and raises INVALID for signaling input. Retain raw MPC bits alongside
each descriptor use. This is a required result-class correction, not a finite
accuracy or class waiver. Actual Windows results, handler/errno and permitted
sign choices remain separately unverified until captured on Windows.

Other implemented nonfinite table choices select a permitted Annex G sign and
are checked without masking class or sign: e.g. ccosh(NaN+i0) imaginary -0,
casinh(NaN+iInfinity) real infinity with the original real-input sign, and the corresponding conjugate
branches. Cpow's Annex G.6.5.1 explicitly permits spurious intermediate
exceptions; the current policy retains MPC's division-by-zero for a zero base
and nonzero exponent while requiring the certified result components. Do not
infer the Microsoft errno/handler contract from this mathematical policy.

Primary semantic source: [C23 draft N3220 Annex G](https://www.open-std.org/jtc1/sc22/wg14/www/docs/n3220.pdf),
G.6.3.1--G.6.3.6 and G.6.5.1. IMPLEMENTED remains 7; Task 12 untouched.

The finite ctan/ctanh acceptance path additionally certifies extreme decay
that exceeds MPFR's global exponent range. For growth magnitude h>16384,
`t=exp(-2h)<2^-32768`, and `D=1+2t*cos(2p)+t*t` lies strictly between 1/2
and 2. The small component `2t*sin(2p)/D` is strictly below 2^-32766,
so its exact native rounding follows from its certified sign and requested
mode; any nonzero small component raises after-rounding underflow. The large
component `(1-t*t)/D` differs from one with sign `-(cos(2p)+t)`.
Strict directed MPFR sine/cosine enclosures, refined through 16384 bits,
must prove the sine sign and `abs(cos(2p))>2^-16384`. Thus they prove which
side of one contains the exact value and determine its correct native rounding.
An unresolved sign/lower-bound certificate hard-fails. Preserve the raw MPC
tuple in retained witnesses, count every finite-range certificate separately,
and require the same <=1 ULP/class/effect limits; no sample is exempted.

Extreme finite powers use an independent logarithmic enclosure when MPC's
backend exponent saturation loses a component phase sign. Evaluate principal
Log(z) with strict directed MPC component enclosures; these finite native-input
logarithms fit MPFR's exponent range. Multiply each endpoint by the exact native
power components with directed MPFR operations to enclose both real growth and
phase. Refine until growth is proved outside +-32768 and the phase interval
has width below 1/2. Directed MPFR sine/cosine endpoint enclosures must prove
constant signs and nonzero magnitudes above 2^-16384; within that width no
critical point can be crossed with both signs constant. Axis phases that are
exact dyadic multiples of pi use correctly rounded MPFR sinpi/cospi and retain
their exact zeros. Growth above32768 with those nonzero component bounds proves
native overflow; growth below-32768 proves native underflow. Compute each
correctly rounded native saturation, exact-zero class and aggregate effects
from those strict bounds. Unresolved phase/growth certificates hard-fail;
retain raw MPC tuples and separately count these finite-range certificates.

## D151. Header-established read-only private classifiers (M8b Task 11)

Recorded before implementation. Microsoft's original corecrt_math.h declares
_dtest/_fdtest/_ldtest with _In_ pointers and signed-short returns, and its C++
fpclassify overloads directly return their results. This establishes the same
five exact classification codes as D149 and a read-only input contract, without
inferring behavior from their names or from Wine. Expose these three pointer
classifiers through guest ptr reads and the existing integer D149 core. MSVC
long double remains binary64; no input is normalized, quieted or modified.
Classification preserves all FP state and errno, with exactly zero ULP/error.

Extend every raw/stratified/boundary actual-DLL classification check to the
pointer forms, including unaligned inputs, mutation canaries, signaling NaNs,
all rounding/FTZ/DAZ/old-status combinations and actual invalid-pointer faults.
Keep each exposure partial pending complete D122 acceptance. This does not
establish the mutating norm/int/scale/exp contracts, exact sign return encoding,
comparison flags or any uncertain _o_ ABI; those gaps remain open.

Primary ABI/contract: original Microsoft
[corecrt_math.h](https://raw.githubusercontent.com/huangqinjin/ucrt/master/include/corecrt_math.h),
declarations at lines182–184 and C++ fpclassify overloads at lines279–295.
Only those declarations and API mappings establish behavior; no floating-point
algorithm or implementation table is copied.

## D150. Quarter-phase reciprocal reduction for Bessel asymptotics (M8b Task 11)

Recorded before implementation; coordinate with D147/D148/D149 parallel work.
Add private radians_quarter(x), reducing x-pi/4 to a nearest multiple of pi/2
using the existing 2304-bit reciprocal product. Do not subtract rounded pi from
large native x or subtract nearly equal rounded sine/cosine values.

If ordinary reduction gives q and signed r=x*2/pi-q in [-1/2,1/2], the shifted
quadrant is q-1 when r<0, otherwise q; the new residual has magnitude
1/2-|r| and opposite sign. Perform that half-unit subtraction in the full
54-limb reciprocal-product integer BEFORE normalization/radian conversion.
Both integer and half-integer interval decisions are already certified by
reduced_product's lower/upper comparisons. Handle signed zero explicitly as
quadrant0 and negative pi/4. The existing reducer interface remains unchanged.

D129's continued-fraction certificate also bounds shifted cancellation:
`|x*2/pi-q-1/2|=|4*x-(2*q+1)*pi|/(2*pi)`. Clearing binary denominators down to
2^-54 gives integer q'<=2^1026, the same proved denominator limit; dividing
by at most2^54 and2*pi<8 is covered by the certificate's conservative2^-59
factor. Thus the existing nonzero residual lower bound2^-1086 and reciprocal
error<2^-1280 give relative error<2^-194 before the121-bit normalization.
No new constant or dependency. Verify new independent rational pi-interval
fixtures across the complete binary64 exponent range, zeros, quadrant sides
and largest values; preserve all original reducer vectors/invariants.

## D152. Header-established private comparison codes (M8b Task 11)

Recorded before implementation. The Microsoft primitive reference specifies
_dpcomp/_fdpcomp/_ldpcomp return the OR of LT/EQ/GT ordering constants, and the
original header fixes their values to1/2/4 and unordered to0. Implement exact
binary ordering by integer inspection, treating signed zeros as equal and any
NaN as unordered. Reuse the established format ordering primitive. There is
no approximation or coefficient; numeric error is exactly zero.

The candidate explicitly performs no arithmetic: it preserves all existing
flags, controls, errno and payloads, and compares subnormal encodings without
DAZ flushing. This is a declared project policy, not a Windows observation.
Actual Windows signaling-NaN/status/DAZ effects remain an explicit partial
acceptance gap; do not promote these exports or claim those effects verified.
Keep _dsign absent because the primary reference specifies only zero/nonzero,
without establishing an exact nonzero Windows return encoding.

Check100,000 raw plus100,000 stratified tuples per precision/mode/exposure,
all class/sign combinations, equal values/zero signs, old flags and FTZ/DAZ,
using an independent exact integer/rational ordering model in actual DLL calls.
Primary contract: Microsoft's
[floating-point primitives](https://learn.microsoft.com/en-us/cpp/c-runtime-library/reference/floating-point-primitives?view=msvc-170)
and original [math header](https://raw.githubusercontent.com/huangqinjin/ucrt/master/include/corecrt_math.h).

## D153. Documented private log bases and circular quadrants (M8b Task 11)

Recorded before implementation. The same Microsoft primitive reference fixes
_dlog/_fdlog/_ldlog base_flag0 as ln and every nonzero base_flag as log10, and
_dsin/_fdsin/_ldsin quadrant modulo4 as sin,cos,-sin,-cos. Implement these six
known numeric contracts with existing original log/circular kernels, constants
and their error budgets; no new approximation/table/dependency is introduced.
MSVC long double remains binary64, argument widths follow original declarations.

For negative quadrants, interchange Up/Down before evaluating, then flip the
result sign before final FTZ treatment. This preserves directed rounding;
negating an already rounded result in the original mode is incorrect. Process
original signaling NaNs before mathematical transforms. Apply existing D122
DAZ/FTZ and semantic outcome policies, report through the shared CRT handler
adapter with original arguments and private export names. These are candidate
policies: private Windows error/flag/handler corners remain explicitly partial.

Verify finite results at native precision against correctly rounded MPFR with
the unchanged <=1 ULP limit, all four modes,100,000 raw plus100,000 stratified
tuples per base/precision and exposure and all existing circular/log boundaries.
Reference negative quadrants by changing the MPFR rounding direction before
negation, never by rounding x+quadrant*pi/2. Retain glibc diagnostics and separate
nonfinite/state checks. Preserve private exp/norm and uncertain _o_ gaps.
Primary contract: Microsoft's
[floating-point primitives](https://learn.microsoft.com/en-us/cpp/c-runtime-library/reference/floating-point-primitives?view=msvc-170).

## D154. Documented OS-mode math twins with explicit CRT state (M8b Task 11)

Recorded before implementation. Microsoft's global-state documentation explicitly
establishes that OS-mode twins have the ordinary function's ABI and behavior,
with the only change being which CRT state they access; the osmode import library
substitutes them at link time. This is stronger evidence than an inferred name
prefix. Combine that contract with each established ordinary prototype and the
retained export inventory; never infer a private prototype that remains unknown.

Use the existing integer math cores, packing, Windows public policies and
handler boundary. Select app/OS error ownership explicitly at the adapter,
without temporarily swapping thread-global modes or error values. Keep separate
per-thread errno/doserrno slots and invalid-parameter handlers. This prevents
nested calls or SEH unwinding from leaving an ambient state switch active.
Normal application callbacks keep application state. The OS math-error handler
is initially absent; no unestablished OS-mode setter is invented. Preserve the
ordinary function name supplied to handlers because state ownership is the
only documented difference. Hardware MXCSR/x87 are the calling thread's actual
state and are not duplicated. Exact numeric cores remain zero ULP and
approximate ones remain <=1 ULP against D142 MPFR/MPC.

Correct existing error-capable _o_ aliases that currently share application
errno/math handlers. Supply only reference-listed OS errno and invalid-handler
accessors needed to exercise this ownership contract. Pure classifiers and
representational functions may share their implementation because they neither
read nor write CRT state. Leave unimplemented private primitives and uncertain
exception-helper ABIs absent. Test every new mathematical exposure with the
unchanged >=100,000 tuples/mode plus boundaries, independent app/OS/thread
state isolation, errors, callbacks, bad pointers and unmasked hardware faults.
Keep partial status until full acceptance and exact callback/exception corner
behavior are established. No Task 12 or IMPLEMENTED change.

Primary ABI/state contract: Microsoft's
[Global state in the CRT](https://learn.microsoft.com/en-us/cpp/c-runtime-library/global-state?view=msvc-170),
paired with the ordinary Microsoft math/header prototypes already recorded.
No foreign implementation or algorithm is copied.

D154 primary initialization detail, established during implementation: Microsoft's
original invalid_parameter.cpp explicitly installs a returning default OS
invalid-parameter handler for compatibility, while application mode starts
with null and fails fast. Preserve the actual nonnull default function pointer
through OS handler get/set, local precedence, explicit null replacement and
callback restoration; do not equate the two initial states. Source:
[Microsoft invalid_parameter.cpp](https://raw.githubusercontent.com/huangqinjin/ucrt/master/misc/invalid_parameter.cpp),
original Microsoft copyright, initialization lines46–79. The mirror's separately
rewritten state-isolation and matherr files are not primary evidence. Callback
reentry state remains an explicitly unverified Windows corner.

## D156. Documented private scale and unscale numeric contracts (M8b Task 11)

Recorded before implementation. Microsoft documents _dscale/_fdscale/_ldscale
as pointer multiplication by2^exp with a Windows signed-long exponent, returning
the classification of a nonfinite input or finite output. It documents
_dunscale/_fdunscale/_ldunscale as exact decomposition of finite nonzero input
into a signed mantissa of magnitude[0.5,1) and a signed-short exponent, with
the same classification rule. Implement those established numeric contracts
using existing safe integer scaling/packing and decomposition primitives.
MSVC long double is binary64. Finite result, exponent and return class require
zero ULP and independent exact rational/bit-model agreement.

The scale candidate adopts D122 arithmetic NaN, DAZ/FTZ, rounding, flags and
semantic outcomes, reported through the existing explicit App/Os adapter.
The unscale candidate performs raw exact decomposition without FP effects;
for zero/NaN/infinity it preserves input and leaves the exponent cell unchanged.
These unspecified secondary-output and private state/error policies are
declared project candidates, not observed Windows behavior. Keep every exposure
partial and retain those actual Windows mutation/effect/handler gaps explicitly.
No guessed _dexp or norm implementation follows from this decision.

Add typed actual-DLL tests for all six names and their five retained OS twins
(the reference contains no _o__fdunscale; do not invent that export),
100,000 raw plus100,000 stratified inputs per precision/mode/exposure, broad
signed32-bit scale exponents and underflow/normal/overflow neighbors, exact
mantissa/exponent/class references, mutation canaries and unaligned pointers,
bad-pointer faults, FTZ/DAZ/old flags and separate app/OS/legacy CRT state.
Independent references use rational powers-of-two/native rounding and exact
fraction decomposition, not another call to the DUT's packer.
Primary numeric/ABI contract: Microsoft's
[floating-point primitives](https://learn.microsoft.com/en-us/cpp/c-runtime-library/reference/floating-point-primitives?view=msvc-170)
and original [corecrt_math.h](https://raw.githubusercontent.com/huangqinjin/ucrt/master/include/corecrt_math.h).

## D157. Exact private polynomial evaluation with caller-owned integer storage (M8b Task 11)

Recorded before implementation. The Microsoft primitive contract establishes
ascending coefficients and an i32 degree. D122 requires correctly rounded
exact-rational evaluation, including degrees0–32, rather than a second rounded
Horner implementation. Derive each finite term exactly as
`coefficient_mantissa * x_mantissa^i * 2^(coefficient_exponent+i*x_exponent)`.
Accumulate positive and negative integer terms separately at a common binary
exponent, subtract their complete magnitudes once, and round once. No internal
floating operation, copied polynomial routine or coefficient table is used.

Working storage is bounded from the native exponent/significand limits and the
actual nonnegative degree, not from a guessed cancellation guard count. Provide
safe indexed word access through a caller-owned storage trait. This follows the
existing safe-provider boundary: crt stays allocation-free/unsafe-free, while
the guest adapter owns one heap allocation and guest-pointer access. No package
or dependency is added. Degrees0–32 need only kilobytes even for the complete
binary64 range; larger valid degrees use the same exact algorithm and a checked
storage-size calculation. Resource exhaustion fails visibly and does not
fabricate a numerical result. Invalid negative degrees remain an explicit
private argument policy, not a claim about undocumented Windows behavior.

The core preserves all coefficient products/range and cancellation, extracts
at least native precision plus guard/round/sticky bits, and uses the existing
exact packer. Exact representable tiny results incur no underflow; inexact
final tiny results do. Apply documented project DAZ/FTZ and signed-zero rules
explicitly. Quiet original signaling NaNs with INVALID and retain payload
policy; exact Windows private special/error/handler corners remain partial.
OS twins use D154 explicit ownership, without swapping ambient state.

Verify against an independently structured Python Fraction model that forms
exact rational powers and sums then rounds directly, plus degree0/1/32,
catastrophic cancellation, recovered intermediate range, both native formats,
all rounding/denormal/sticky states and actual typed DLL pointer/ABI tests.
Require0 ULP, correct classes/flags and unchanged state. Preserve the complete
100,000 raw plus100,000 stratified per precision/mode numerical budget and
>=100,000 tuples/mode per DLL exposure. Partial bookkeeping remains until all
independent and Windows-specific evidence is established.

Primary contract: Microsoft's
[floating-point primitives](https://learn.microsoft.com/en-us/cpp/c-runtime-library/reference/floating-point-primitives?view=msvc-170),
_dpoly/_fdpoly/_ldpoly declarations and ascending-coefficient example.

## D159. Independent interval contour reference for bounded-work Bessel orders (M8b Task 11)

Recorded before implementation. Direct installed MPFR yn at n=x=4097 takes
about seven seconds even with native binary64 exponent limits; very large
turning-point orders cannot be validated by an unchecked order-length loop.
Keep the full signed-i32 samples and <=1 ULP requirement. Add a HOST-ONLY
reference using directed MPFR rectangular complex intervals for the original
Schlaefli--Sommerfeld Hankel contour
`H_n^(1)(x)=(pi*i)^-1 integral exp(x*sinh(t)-n*t) dt`, from negative infinity
to positive infinity+pi*i. This is independent of the DUT's factorial,
harmonic, Airy-polynomial and Debye-coefficient kernels. No reference output
is accepted unless its complete interval (arithmetic, quadrature and contour
tails) decides the requested native rounding, class and mandatory effects.

Near x=n deform the right contour to `t=h*(1+i*sqrt(3))*u`,
`h=(2/n)^(1/3)`, where the cubic real exponent decays; retain the left real
Laplace integral. Above the turning region deform through `t=i*acos(n/x)`
along the Gaussian direction `1+i`, scaled by `(x*x-n*n)^(-1/4)`. Below it,
evaluate J independently on its shifted circular coefficient contour and Y's
real saddle Laplace integral, with a bounded remaining contour correction.
Every omitted tail needs an explicit inequality and numerical interval bound;
undecided endpoints are failures requiring refinement, never a tolerance or
sample exception. In particular, a bound on a discarded Y correction must be
retained in its interval and refined if native rounding is undecided.

Integrate finite contours using the entire integrand's locally generated
Taylor coefficients `F_k=(1/k)*sum(j*E_j*F_(k-j))`; use directed rectangular
interval operations throughout. A local Cauchy bound on a circle four times
the segment radius supplies the omitted Taylor remainder. Independently test
against direct MPFR jn/yn where feasible, both precisions, all rounding modes,
small/large order and every contour partition. Preserve direct-MPFR and glibc
diagnostics, original-input semantic descriptors and the existing native
flags/error model. This decision authorizes reference implementation, not an
accuracy waiver or a claim that the full general-order family has passed.
Primary contour identity: [DLMF 10.9(ii)](https://dlmf.nist.gov/10.9.ii).

## D158. Documented sign predicates and candidate binary-exponent truncation (M8b Task 11)

Recorded before implementation. Microsoft specifies _dsign/_fdsign/_ldsign as
zero when the sign is clear and nonzero otherwise. Choose1 for the documented
true predicate using raw integer sign inspection, without claiming it is
Windows' exact nonzero encoding. Include all six reference-listed base/OS
exposures and preserve all existing FP state, NaN payload and errno.

The primitive reference describes _d_int/_fd_int/_ld_int as removing fractional
bits below a signed-short binary exponent, returning classification of the
nonfinite input or finite output. Interpret that numeric description as
truncation toward zero to a multiple of2^exp and implement with integer
mantissa masking and the existing exact packer. Finite output and class require
zero ULP against independent Fraction truncation. Both exponent signs and
extreme i16 values need coverage; no hidden floating-point rounding is used.

The candidate preserves raw zero/nonfinite inputs and performs no arithmetic
effects, including with signaling NaNs and FTZ/DAZ. Those are explicit project
policies. Exact Windows positive/negative exponent convention, pointer mutation,
state effects and sign's nonzero return encoding remain dedicated evidence gaps;
do not promote any exposure or present this interpretation as observed Windows.
Include all six reference-listed base/OS integer-pointer exposures and add a
standalone actual-Windows capture probe for concrete future comparison.

Extend seeded actual-DLL sign checks through100,000 raw plus100,000 stratified
inputs per precision/mode/exposure and all existing class/control boundaries.
Test integer mutation/return class with independent Fraction/bit references,
unaligned/canary/invalid-pointer cases and all old flags/FTZ/DAZ combinations.
Primary contracts: Microsoft's
[floating-point primitives](https://learn.microsoft.com/en-us/cpp/c-runtime-library/reference/floating-point-primitives?view=msvc-170)
and original [math header](https://raw.githubusercontent.com/huangqinjin/ucrt/master/include/corecrt_math.h).

## D160. Candidate opaque floating-environment object semantics (M8b Task 11)

Recorded before implementation. Supersede D145's missing-only restriction for
candidate object APIs, without asserting an unestablished Windows encoding or
relaxing acceptance. Microsoft's valid fesetenv input domain is a saved
environment object or FE_DFL_ENV; the reserved two-word field representation
is implementation-defined. The public x64 default object is exactly
{0x3f00003f,0}. Implement independently documented save/restore, default,
hold/restore and selective exception-flag round trips over current SSE state.
Every export remains partial until actual Windows raw-object and x87-scope
contracts are established; no candidate layout is a claim about Windows bytes.

Use an explicit candidate control cookie0x3f000000 plus low10compact SSE bits:
six exception masks, two rounding bits, DAZ and FTZ. The second word carries
six raw sticky bits. This maps the known default object to MXCSR0x1f80 exactly.
Reject unsupported candidate encodings without changing state; accept hardware
controls only through the existing constrained validated boundary. Saving and
querying are pure. Setting restores snapshot controls/status without raising
exceptions; holding saves then masks/clears all six SSE exceptions while
preserving rounding, FTZ/DAZ and x87. This SSE-only scope is explicit project
policy, not verified Windows behavior.

The candidate fexcept_t scalar stores supported Windows FE bits0..4; selective
setting changes only requested sticky bits and never raises exceptions. Preserve
denormal-operand status and unrelated controls for flag-only calls. No arbitrary
raw MXCSR writer is public. Preserve CRT errno/doserrno/last-error, independent
threads and actual saved/continued fault contexts. Implement only the five
reference-listed native object names; no _o_ twins exist in the retained union.
Test100,000 states per relevant mode/API, every old status, supported FTZ/DAZ and
exception mask, unaligned/canary/bad pointers, default and hold/restore, invalid
candidate encodings, x87 preservation and thread isolation. The standalone
Windows capture probe records real bytes/scope when such an environment exists.

Primary contracts: original Microsoft
[fenv.h](https://raw.githubusercontent.com/huangqinjin/ucrt/master/include/fenv.h),
[fegetenv](https://learn.microsoft.com/en-us/cpp/c-runtime-library/reference/fegetenv1?view=msvc-170),
[fesetenv](https://learn.microsoft.com/en-us/cpp/c-runtime-library/reference/fesetenv1?view=msvc-170),
[feholdexcept](https://learn.microsoft.com/en-us/cpp/c-runtime-library/reference/feholdexcept2?view=msvc-170),
[fegetexceptflag](https://learn.microsoft.com/en-us/cpp/c-runtime-library/reference/fegetexceptflag2?view=msvc-170)
and [fesetexceptflag](https://learn.microsoft.com/en-us/cpp/c-runtime-library/reference/fesetexceptflag2?view=msvc-170).

## D161. Intentionally deferred private and unestablished math exports (M8b Task 11)

Eleven D122 DLL/name pairs remain unimplemented by decision, not oversight:
`_dexp`, `_fdexp`, `_ldexp`, `_o__fdexp`, `_o__ldexp`, `_dnorm`, `_fdnorm`,
`_o__dnorm`, `_fpieee_flt`, `_except1` and `_o__except1` (ucrtbase). Each is a
private or compiler-support helper whose x64 observable behaviour (output,
input mutation, return code, exception-record/handler contract, `_o_`
signature) is not established by Microsoft headers or documentation. D122
already requires actual Windows evidence before the `_dexp`/`_dnorm` family is
written. None appears in `api/scope.txt`, the M8b corpus or any conformance
case; no retained corpus program depends on them.

Wine behaviour is not evidence (it is neither Windows nor verified against
it) and is not consulted or copied. No signature is inferred from a name or
`_o_` prefix. The names stay absent from `exports.def` and `api/status.txt`, so
inventory reports them `missing`; they are not promoted or stubbed.

Closing condition for Task 11 is amended accordingly: every retained export
other than these eleven has an implementation, and the remaining unsettled
behaviour of the other exposures stays `partial` with its evidence gap named.
The deferral is lifted by a Windows capture of the behaviour (the standalone
capture-probe pattern from D160) or by a primary Microsoft contract. Revisit
after Task 12 only if a corpus program starts importing one of them.
IMPLEMENTED remains 7.

### D161 addendum: first actual-Windows existence capture (2026-11-01)

The `windows-capture` workflow (`.github/workflows/windows-capture.yml`) ran
`tools/windows-capture/export_probe.c` on a GitHub `windows-latest` runner.
The raw output is retained at
`tools/windows-capture/evidence/ucrtbase-6.2.26100.33648-deferred-exports.tsv`.

Recorded environment: Windows NT build 26100 (platform 2) and
`C:\Windows\system32\ucrtbase.dll` version 6.2.26100.33648. The probe loaded
the DLL, called `GetProcAddress` for each of the eleven D161 names, and made no
export calls. `probed=11`, failed loads or malformed lines `0`.

| Name | Present | RVA |
| --- | --- | --- |
| `_dexp` | yes | `0xe7510` |
| `_fdexp` | yes | `0xe7980` |
| `_ldexp` | yes | `0xcb580` |
| `_o__fdexp` | yes | `0xba060` |
| `_o__ldexp` | yes | `0xbb3c0` |
| `_dnorm` | yes | `0x29a20` |
| `_fdnorm` | yes | `0x2aeb0` |
| `_o__dnorm` | yes | `0xb9d50` |
| `_fpieee_flt` | yes | `0xdf4d0` |
| `_except1` | yes | `0x25460` |
| `_o__except1` | yes | `0xb9ea0` |

Status: the existence question is answered for this build. The deferral is
NOT lifted. Each name's signature, return value, input/output mutation, flags,
errno and handler behaviour remain unestablished, and no signature may be
inferred from the name or the `_o_` prefix. The lift still requires either a
primary Microsoft contract for the signature or a behaviour capture that
records the effects without guessing the signature. Only one Windows build has
been recorded; further builds would strengthen the existence evidence but do
not change the behaviour gap. IMPLEMENTED remains 7.

## D162. Zero imaginary sign of cpow for a positive real base (M8b Task 11)

Recorded with the fix, 2026-11-01. Commit `2acb890` extended the cpow rule
"imaginary zero is negative when the exponent's real part and the base's
imaginary zero differ in sign, or in round-down" from the exact unit base to
every finite nonzero positive real base with a real exponent. It was tuned in
a session whose installed MPC was 1.3.1 (Task 11 record, 2026-10-31). D155
names MPC 1.4.1, and this host has had `libmpc.so.3.4.1` since 2026-04-24.

Evidence:

- MPC 1.4.1 returns +0 for the 36 tuples the rule changed: base in
  {min subnormal, min normal, 1-ulp, 1+ulp, 2, the three pi/2 neighbours,
  max finite} plus i0, exponent 0.5 plus or minus i0, round-down, both precisions.
  With `2acb890` the certified boundary probe and the release acceptance in
  `target/m8b/task11/ci-release-20261101-213510/` each fail on exactly those 36.
- Actual Windows (`tools/windows-capture/cpow_probe.c`, ucrtbase.dll
  6.2.26100.33648, Windows build 26100, all four modes): every tuple with a
  positive finite real base, zero imaginary base and zero imaginary exponent
  (496 tuples, 62 per precision and mode) returns imaginary +0. Windows does
  return -0 elsewhere (1,080 of 14,112 records, for example a zero base).
- The 496 Windows tuples were fed through the certified reference
  (`analytic-reference --compare`). Non-unit bases: 144 tuples, 0 class
  failures, so MPC 1.4.1 and Windows agree. Unit base with a finite real
  exponent: 144 of 288 tuples differ. MPC 1.4.1 gives -0 in every mode when the
  exponent's real part is negative (including -0), and in round-down for
  every exponent. Windows gives +0.
- Windows cpow is not correctly rounded. Against the certified reference, the
  whole 14,112-record capture has 6,133 bound and 2,516 class component
  failures. For example, it returns 0x1fffffffffffffff with inexact for
  (2^-1022)^0.5 in round-down, where the exact result is 2^-511.

Decision. D142 governs finite components, including the class of an exact
zero: the MPC 1.4.1 certified reference is the acceptance oracle, and Windows
output is not a mathematical reference. `2acb890`'s extension is reverted.

### D162 addendum: exact and signed-zero cpow operands (2026-11-02)

The certified probes above fix two coordinates, so a non-unit real base was only
ever tested with exponent 0.5. A four-coordinate grid over the signed values
{0, 1, 2, 0.5, 3, 1.5, 4, least subnormal, largest finite} measured the gap
against MPC 1.4.1: 32,328 mismatches before this addendum (no ULP-bound failure,
22,648 class, 9,680 effect), with finite-operand defects as well as zero signs.
For example `sub^1` raised underflow on an exact result, `(1+i)^2` left phase
noise in an exact zero, and `0^(-1+i)` returned NaN where the result is infinite.

Fix, all from observed certified values and exact arithmetic, none from another
libm:

- A real base with a real exponent takes its magnitude from the certified scalar
  `pow`, with the result's sign and quadrant from the exponent's parity, so exact
  and tiny results stay exact. A negative base with any other fraction keeps the
  general phase path.
- The zero imaginary part follows the signed-zero sum
  Re(Log x)*Im(y) + Im(Log x)*Re(y): negative only when both terms are negative
  zeros. A negative base with an integer exponent uses Re(Log x)*Im(y) with the
  parity. -1 and the unit keep the earlier rule. Past the certified extreme-power
  growth (|Re(y Log x)| > 32768) the zero is positive.
- Integer exponents use exact repeated multiplication with IEEE signed-zero
  products while the digits fit (`POWER_DIGITS`), and report exactness truthfully.
  The inverse flips the zero imaginary sign only when |z^n|^2 is a power of two.
- `z^(+-0 +- i0)` follows the exact comparison of |z|^2 with one.
- A diagonal base with a real exponent has the exact phase y*(odd)*pi/4.
- `z^(+-0.5)` uses the cancellation-free principal root.
- A zero base with a negative real exponent is `+inf + iNaN` for every Im(y).

The certified reference gains the same exact phase for diagonal bases
(`certified-complex-reference.c`); it previously aborted on them as an unresolved
certificate. `analytic_pow_grid_probe` keeps the region in the certified gate:
268,768 tuples, worst 1 ULP, 0 bound, class, effect or semantic failures.
`analytic_boundary_development_probe` (77,616), the development and raw probes
and `analytic_complex_mathematical_acceptance` (47,757,008) still pass with 0
failures, and regeneration leaves `math_analytic_replay.h` byte-identical.
Logs: `target/m8b/task11/cpow-final-20261102-082601/`, full-grid measurements in
`target/m8b/task11/pow-grid-*/`.

Left out of that gate, each for a named reason and recorded rather than waived:

1. Nonfinite operands (21,200 class and 12,672 effect records in the full grid).
   D155 does not delegate them to MPC, and Annex G.6.5.1 defines cpow through
   cexp(c*clog(z)), so MPC is not the required answer here. Windows is the
   remaining evidence.
2. Exact zero signs that MPC does not itself determine. MPC 1.4.1 returns
   different signs for the same input at native and at certified precision
   (`MPC interval/native-emulation disagreement`, 208 tuples such as
   `(3+3i)^-4`, `(3+3i)^64` and `(max-i*max)^4`), and another 32 tuples of
   `(3+3i)^1024` follow the same pattern. Past the working precision the sign is
   rounding noise, so it has no certified value. Annex G leaves it unspecified too.
   All 240 are left out by name; the values of these tuples still pass where the
   reference can decide them.

Open disagreement between the oracle and actual Windows, unchanged by this
addendum and the user's to settle: D142 selects MPC 1.4.1, whose signed-zero rule
gives -0 for some real-exponent tuples where the 496 captured Windows records
return +0 (144 unit-base tuples measured; the non-unit -0 tuples were not in that
capture). `tools/windows-capture/cpow_probe.c` now also captures the real-exponent
grid, so the next run measures it. Adopting Windows' zero sign would need a D155-style
semantic descriptor in `tools/math/certified-complex-reference.c` that keeps the
raw MPC bits, and the user's authorization.

Errno and flags are not settled by this decision. Windows reports errno 33 in
1,198 records and 34 in 502 records (zero base, overflow, nonfinite operands),
and flags such as inexact on exact square-root powers. D155 still forbids
inferring the Microsoft errno or handler contract from the mathematical
policy. cpow and cpowf stay `partial` under D161 with these gaps named.
IMPLEMENTED remains 7.

## D163. Bessel order reference routing and native diagnostic cap (M8b Task 11)

D159 built the contour reference but left it unwired. This decision wires it
into `tools/math/certified-reference.c` for the `jn`/`yn` samples. No sample,
format, mode or bound changes: 100,000 random and 100,000 stratified tuples plus
boundaries per function, format and rounding mode, <=1 ULP, exact class and
effects under D142.

Routing for each tuple with |n| >= 4096 and finite nonzero x (`yn`: x > 0):

1. x <= n/2: saturation. J_n(x) <= (e/4)^n < 2^-2200 and |Y_n(x)| > 2^2200, so
   the native result follows from the sign and the rounding mode.
2. x >= 8n^2: MPFR's own asymptotic path, which is immediate.
3. Otherwise the D159 contour enclosure, cached per order and |x|. An interval
   that does not decide the native rounding exits 5 and is a failure, never an
   exception.

Below |n| = 4096, and for special inputs, MPFR answers directly. Negative orders
reduce with C_-n = (-1)^n C_n (DLMF 10.4.1) because MPFR stalls or requests an
impossible allocation for some of them at large x. The identity applies to
function values only. At infinity MPFR's documented limit is +0 for every order,
which is also the D142 rule in `crates/crt/src/math/bessel.rs`, so it is not
negated there.

The floor is 4096 rather than D159's 4097. MPFR's cost at |n| = 4096 rises steeply
below its asymptotic threshold: over 240 s for `jn(4096, 2^23)` when stopped, and
over 40 s for `yn` from 2^16 up, against about 7 s for the contour. Binary32 pairs
every order with 2^23 +/- 16 and the 16 values below 2^24, so a first run on the
4097 floor stopped reading input for at least 12 minutes and was stopped by hand.
Binary64's 2^52 and 2^53 lie outside that band. The D159 proof conditions were
rechecked at n = 4096 (`tools/math/bessel-reference.md`): |x-n|/n <= 0.0744 at the
turning point against the required 1/10, s >= 1550 against 1024, and (e/4)^4096 is
still below 2^-2200.

The retained glibc diagnostic stops above |n| = 65536, because its work is
proportional to |n| (3.6 s per call at n = 10^9, twice per tuple). Those tuples
still reach the certified reference and the DUT's sticky-flag check; the report
counts them (`# native diagnostics skipped`, 3,223,536). glibc rows remain
diagnostics under D142, as do their 373,033 bound differences below the cap. The
run's length also keeps the test `#[ignore]`d: this evidence is recorded
per run and is not part of the routine gate.

Evidence (`target/m8b/task11/`):

- `bessel-4096-crosscheck-20261102-121857/compare.txt`: contour against direct MPFR
  at n = +/-4096 in both formats and all four modes, including the turning point,
  saturation and negative x: 584 of 584 identical.
- `bessel-stream-dry-20261102-121857/`: every tuple classified from the real
  stream. No random tuple has |n| < 4096 with large x. All 222,656 unique MPFR-routed
  tuples with |n| >= 2 and |x| >= 16 complete in 0.74 s in one process.
- `bessel-orders-full-20261102-125002/`: full run, 6.4 hours on 16 shards.
  count=4,853,056, bound_failures=0, effect_failures=0, semantic_failures=0,
  contours=55,849 (45,034 distinct), max_precision=768. The 8 shards without class
  failures report worst_ulp=0. class_failures=72, all x = +/-infinity with n in
  {-1, -3, -4097}, DUT +0 against a reference -0.
- `bessel-replay-20261102-191329/`: those 72 were the reference's error, from
  applying the identity at infinity (MPFR called directly returns +0). After the fix,
  the captured stream (4,853,056 tuples) splits into 182,776 contour tuples and
  4,670,280 others. All of the others, including the 480 at infinity, pass under the
  fixed reference: worst_ulp=0, every failure counter 0.

**Scope of that evidence.** The final reference differs from the full run's by the
one infinity condition, which contour tuples never reach, so the 182,776 keep the
full run's certification. No single uninterrupted run has been made with the final
tool; about 6.5 hours would produce one.

This settles the n = INT_MIN and near-0.5 J2 diagnostics recorded earlier: the
certified reference accepts the DUT there, and the differences are glibc's. It says
nothing about Microsoft's result: Windows has not been observed for these exports,
including the sign at infinity, where glibc returns -0 for some inputs and MPFR +0.
`tools/windows-capture/cpow_probe.c` now records `_jn` and `_yn` at both infinities.
`_jn`, `_yn` and their `_o_` twins stay `partial` with that gap named. IMPLEMENTED
remains 7.

## D164. vcruntime140's memory and C SEH checkpoint (M8b Task 12)

Recorded for the user's review on 2026-11-03. It applies D103 to the first
build of `guest-dlls/vcruntime140` and makes the choices D103 left open.

- **Exports.** Exactly six: `memcpy`, `memmove`, `memset` and `memcmp`
  (guest-common's assembly, D11, through `exports.def` aliases, the same
  code ucrtbase and msvcrt export), `memchr`, and `__C_specific_handler`
  as a forwarder to ntdll's (D103, M7). `memchr` is included because it
  is one of vcruntime140's five memory exports and needs no state. It is
  a Rust byte loop over `guest_common::ptr::read_u8`, so the DLL has no
  `unsafe` of its own. The loop reads bytes in order and stops at the
  match (C11 7.24.5.1). The release build compiles it to a leaf loop
  with no call, so compiler lowering cannot call back into it.
- **Left out at this checkpoint.** Every other vcruntime140 export binds
  to the loader's fail-closed thunk. This covers the string functions
  (`strchr`, `strrchr`, `strstr`, `wcschr`, `wcsrchr`, `wcsstr`), which
  are not memory functions. It covers `longjmp`, `__intrinsic_setjmp(ex)`
  and `_local_unwind`: ntdll has them, and ucrtbase already forwards
  `longjmp` and both `__intrinsic_setjmp` names, but Task 12 names only
  the SEH handler. It also covers
  `__C_specific_handler_noexcept` and the C++ surface
  (`__CxxFrameHandler*`, `_CxxThrowException`, `__current_exception*`,
  `__std_*`), which belongs to Tasks 13 and 14. This checkpoint claims
  no C++ handler support.
- **Imports.** None. `build.rs` lists no import library. D103's direction
  (ntdll and ucrtbase only) is now enforced on the built binaries.
  `cargo xtask check-guest-binaries` holds a table (`GUEST_DLLS` in
  `xtask/src/checks.rs`) of each guest DLL's preferred base and the DLLs
  it may import from. A unit test compares that table with
  `docs/abi.md`. The check also requires each `exports.def` forwarder to
  be a forwarder to the same target in the built DLL.
- **The forwarder is observable.** On Windows, vcruntime140 has its own
  `__C_specific_handler`. Here, `GetProcAddress` and an import slot
  return ntdll's address. This is the same handler that kernel32's and
  ucrtbase's forwarders reach.
- **Tests are self-checks (D49).** `vcruntime140_mem` asserts only
  documented behaviour (Microsoft Learn: "memcpy, wmemcpy", "memmove,
  wmemmove", "memset, wmemset", "memcmp, wmemcmp", "memchr, wmemchr",
  "x64 ABI conventions" for the callee-saved registers and the direction
  flag, "x64 exception handling" for the language handler). It is
  expected to pass against Microsoft's DLL as well, but that has not been
  run because no Windows host is available. It is not an oracle case
  because the pinned oracle `wine-11.20` (D17) is not installed:
  `wine --version` prints `wine-11.21`. Changing the pin is D17's
  decision and was not taken. `vcruntime140_image` checks minwine's ABI:
  the base, the exact export directory, the forwarder, no leaked
  guest-common symbols, and relocation when the base is taken. Windows
  would fail it by design.
- **Not asserted.** The size of `memcmp`'s result (only its sign is
  documented). `memcpy` on overlapping buffers (undefined). The fault
  address where a vectorized copy could legitimately report another byte
  of the same access: the address is checked only where the first byte
  touched is the inaccessible page's first byte. Inside a mem function,
  the exception address is checked only to lie inside vcruntime140. The
  page-edge `memchr` case relies on the C11 rule, and on Microsoft's
  aligned reads never crossing a page. Windows has not been observed for
  either.
- **Not installed into a prefix.** `crates/cli/src/prefix.rs` still
  installs ntdll, kernelbase, kernel32, user32, ucrtbase and msvcrt.
  vcruntime140 reaches a program only through `--system32` (the
  conformance runs). Installing it would change MSVC-built programs
  under a default prefix: instead of failing at load with
  `STATUS_DLL_NOT_FOUND`, they would fail at their first call to an
  export not built yet. Task 14 has to check app-local bundles, such as
  Python's, before that change is made. The timing is the user's
  decision. `docs/known-dlls.txt` does not list vcruntime140.dll, so it
  is never synthesized.

**Open, pending the user's answer (2026-11-03).** Two points stay open as
decided for this checkpoint. First, vcruntime140.dll is not installed into
the prefix: the app-local check stays in Task 14. Second, Task 12 does not
add forwarders for `longjmp`, `__intrinsic_setjmp(ex)` or `_local_unwind`.

**Validation gate (2026-11-03).** The full `cargo xtask ci` was not run for
this checkpoint, on the user's decision: its `math_reference` steps exercise
the math exports, which this task does not touch, and cost about 2 h 20 min
(debug) and 35 min (release). The non-math steps of the gate were run
instead (`target/m8b/task12/gate-nonmath-20261103-191749/`), all exit 0. The
user confirmed on 2026-11-03 that this replaces the full gate for Task 12, and
Task 12 is marked `[DONE]` on that basis.

## D165. The Microsoft C++ exception ABI and its runtime contract (M8b Task 13)

Recorded for the user's review on 2026-11-03 and approved by the user on
2026-11-04, with the Task 14 checkpoint. Its Windows-only observations remain
open. This is the separate exception
entry that D103 asks for. It fixes what Task 14 builds in vcruntime140.dll
(`_CxxThrowException`, `__CxxFrameHandler3`, the thread state) and in
vcruntime140_1.dll (`__CxxFrameHandler4`). It implements nothing. D166 covers
the DLL chain and D167 the fixtures.

**Sources.** Microsoft Learn: "x64 exception handling" (`UNWIND_INFO`, the
language-specific handler and its data, `DISPATCHER_CONTEXT`, `RtlUnwindEx`),
"/EH (Exception handling model)", "Mixing C (structured) and C++ exceptions",
"Unhandled C++ exceptions", "terminate", "noexcept (C++)", "Exception
specifications (throw, noexcept)", "setjmp" (longjmp unwinds C++ frames under
MSVC), "_purecall". FH4's design comes from the C++ Team Blog post "Making C++
Exception Handling Smaller On x64" (2019), which places it in
vcruntime140_1.dll. The authoritative table layouts are Microsoft's
`ehdata.h`, `ehdata4_export.h` and `rttidata.h`. They ship with the MSVC
toolset, which is not on this host. LLVM's emitter (`WinException.cpp`) is an
independent implementation that Microsoft's runtime accepts, and it names each
FH3 field in its assembly comments. No Wine code, and no other runtime's code,
is a source. Every layout below was checked against real binaries with
`tools/cxxeh/inspect.py` (D167). Parts that no binary on this host exercises
are marked unverified.

**Common rules.**
- **Addresses.** Every `p…` and `disp…` table field is a 32-bit RVA. The
  function's tables (FuncInfo, the maps, handler, action and continuation
  addresses, and the TypeDescriptor a catch names) are relative to
  `DISPATCHER_CONTEXT.ImageBase`. The ThrowInfo graph (CatchableTypeArray,
  CatchableType, their TypeDescriptors, copy constructors and the
  destructor) is relative to the throwing image's base (exception parameter
  3). Zero means none. `TypeDescriptor.pVFTable` is an absolute VA and is
  never read.
- **Frame offsets.** FH3's `dispCatchObj`, `dispUnwindHelp` and `dispFrame`,
  and FH4's `dispCatchObj`, `dispFrame` and the object offset of destructor
  entries, are byte offsets from the frame's `EstablisherFrame`. A probe
  confirms this: clang's prologue stores -2 at `dispUnwindHelp`, which is
  `EstablisherFrame + 0x28`.
- **Checked reads.** An RVA plus the size read must lie inside
  `SizeOfImage`. A code address must lie in an executable section. A frame
  offset must lie inside the thread's stack (TEB limits). Guest memory is
  read only through the DLL's guarded access (D11). Decoding and matching are
  safe `no_std` Rust in `crates/crt` over a fallible memory trait, unit-tested
  on the host with mock memory, hostile tables included, as D77 does for
  unwind data.
- **Bad input.** Any of the following ends the process with
  `__fastfail(FAST_FAIL_FATAL_APP_EXIT)`, exit status `0xC0000409` like every
  fast fail:
  - a malformed table, an unknown magic, or a state or index out of range;
  - BBT flags or a reserved bit;
  - the FH4 forms no authentic binary has shown (below): `isSeparated`, RVA
    continuations, two continuations, and a catch funclet that returns
    normally from a handler entry with no continuation;
  - an FH4 continuation index past the count;
  - a ThrowInfo marked WinRT (0x10) or /clr pure.

  The handler never continues the search past bad input, because that would
  silently skip destructors. This is minwine's choice: Windows' behaviour on
  corrupt tables is undefined.

**FH3** (`__CxxFrameHandler3`, vcruntime140). The handler data is the RVA of a
FuncInfo:

```text
FuncInfo (40)        u32 magic (low 29 bits 0x19930520/21/22; top 3 bits BBT, must be 0)
                     i32 maxState, u32 pUnwindMap, u32 nTryBlocks, u32 pTryBlockMap,
                     u32 nIPMapEntries, u32 pIPtoStateMap, i32 dispUnwindHelp,
                     u32 pESTypeList (magic >= ...21), i32 EHFlags (magic ...22, else 0)
UnwindMapEntry (8)   i32 toState (-1 .. own state - 1), u32 action (0: none)
TryBlockMapEntry (20) i32 tryLow, tryHigh, catchHigh, nCatches; u32 pHandlerArray
HandlerType (20)     u32 adjectives, u32 pType (0: catch (...)), i32 dispCatchObj,
                     u32 addressOfHandler, u32 dispFrame
IPtoStateMapEntry (8) u32 ip (RVA, ascending), i32 state
```

- **Flags.** EHFlags: 1 means `/EHs`, 4 means the function is noexcept.
  Adjectives: 1 const, 2 volatile, 4 unaligned, 8 reference, 0x40 catch
  (...), 0x80 bad_alloc compatibility. 0x80000000 (/clr) is out of scope.
- **Try block order.** `[tryLow, catchHigh]` ranges nest or are disjoint. A
  try block inside another's try body comes earlier in the map. One inside
  another's catch handler comes later and lies in that block's catch states
  (`tryHigh + 1 .. catchHigh`).
- **State.** A frame's state comes from the last IP-to-state entry with
  `ip <= ControlPc`, and is -1 before the first entry. For a calling frame,
  `ControlPc` is the return address. Compilers keep that address in the
  call's state: clang puts a `nop` after a call that ends a state (probe).
  For a frame whose catch is running, an active catch record replaces the
  state (below).
- **Funclets.** Catch handlers and cleanup actions are funclets, each with
  its own `RUNTIME_FUNCTION` whose handler data names the same FuncInfo. A
  funclet is called with RDX = the parent's `EstablisherFrame` and RCX = 0.
  Every catch funclet of clang and of MSVC (glslang) saves RDX and none
  reads RCX. A catch funclet returns the continuation address in RAX. A
  frame whose function entry starts at some `addressOfHandler` is that catch
  funclet. Its parent's `EstablisherFrame` is the u64 at the funclet's
  `EstablisherFrame + dispFrame`.
- **Not used.** The runtime neither reads nor writes `dispUnwindHelp`: the
  catch record replaces it. A nonzero `pESTypeList` is accepted and not
  enforced, as Learn documents for MSVC's `throw(type)`.

**FH4** (`__CxxFrameHandler4`, vcruntime140_1). The handler data is the RVA of
a FuncInfo4. A compressed unsigned integer's first byte gives its length in
its low bits: `xxxxxxx0` is 1 byte, `xxxxxx01` 2, `xxxxx011` 3, `xxxx0111` 4,
and the value is those bytes read little-endian, shifted right by the length.
`00001111` is followed by a 4-byte value. RVAs are plain 4-byte fields.

```text
FuncInfo4      u8 header: 0x01 isCatch, 0x02 isSeparated, 0x04 BBT, 0x08 UnwindMap,
               0x10 TryBlockMap, 0x20 EHs, 0x40 NoExcept, 0x80 reserved;
               [BBT] compressed flags; [UnwindMap] u32 pUnwindMap4;
               [TryBlockMap] u32 pTryBlockMap4; u32 pIPtoStateMap4 (or the separated table);
               [isCatch] compressed dispFrame
UnwindMap4     compressed count; per entry compressed (back << 2 | kind);
               kind 1 DtorWithObj and 2 DtorWithPtrToObj: u32 action, compressed object offset;
               kind 3 RVA: u32 action; kind 0: nothing
TryBlockMap4   compressed count; per entry compressed tryLow, tryHigh, catchHigh, u32 pHandlerMap4
HandlerMap4    compressed count; per entry u8 flags (0x01 adjectives, 0x02 type, 0x04 catch object,
               0x08 continuations are RVAs, 0x30 continuation count 0 to 2, 0xC0 reserved),
               [0x01] compressed adjectives, [0x02] u32 pType, [0x04] compressed dispCatchObj,
               u32 handler, then each continuation (u32 RVA, or compressed offset from the function start)
IPtoStateMap4  compressed count; per entry compressed IP delta (the first from the part's start),
               compressed state + 1
separated      compressed count; per part u32 start RVA, u32 RVA of its IPtoStateMap4
```

- **States are unwind-map indices.** An entry's `back` counts from its own
  first byte back to the first byte of the entry it unwinds to. Landing on
  the map's first byte (its count) means -1.
- **Actions.** Kind 1 calls the destructor with RCX = `EstablisherFrame +
  offset`. Kind 2 passes the u64 stored there. Kind 3 calls a cleanup funclet
  as FH3 does.
- **Function parts.** Every catch funclet starts its own non-chained
  `RUNTIME_FUNCTION`. In FH3 (clang and MSVC) that function part names
  `__CxxFrameHandler3` with the parent's FuncInfo. In FH4, MSVC gives a catch
  funclet with no exception handling of its own **no language handler**: its
  `UNWIND_INFO` has flags 0. Only a funclet that has its own try blocks or
  cleanups names `__CxxFrameHandler4`, with a FuncInfo4 that has `isCatch`
  and `dispFrame`. MSVC also folds identical catch bodies, so one funclet can
  serve several handler entries (the same address appears in several entries).
  An exception raised in a funclet with no handler passes through that frame
  to the consolidation callback's frame and then to the parent (below).
- **Continuations.** When a handler entry lists one continuation, its funclet
  returns index 0 into the list, and the continuation is a byte offset from
  the function's start. A handler entry with no continuation belongs to a
  catch that never returns normally (it rethrows). Such a funclet returning
  normally is a fast fail.
- **Actions, checked statically in glslang.** A kind 3 action is a cleanup
  funclet that reads the parent frame from RDX. It is either framed, with its
  own `.pdata`, or a leaf tail call without it. For kind 2, the frame slot
  holds a pointer: in a constructor, the slot is the home slot where the
  prologue saved `this` (`mov [rsp+8], rcx`, frame + 0x30), and the action
  receives the pointer stored there. Kind 1 passes the object at frame +
  offset (the fixture's `Obj`, whose action is `??1Obj@@QEAA@XZ`).
- **Verified**, by decoding with no failure and mutation tests, against:
  - glslang (MSVC 19.44.35228, 925 function parts);
  - `cxxeh_fh4.exe` (MSVC 19.51.36260 with `/d2FH4`, 6 FuncInfo4).

  The FH4 image also ran on Windows against Microsoft's vcruntime140_1
  14.51.36247 with every check `yes`. What is verified:
  - header bits 0x01, 0x08, 0x10, 0x20 and 0x40;
  - compressed integers;
  - unwind kinds 0 to 3 and the back-distance rule;
  - try maps, including a try block nested in another's try body;
  - handler flags 0x01 (adjectives), 0x02 (type) and 0x04 (catch object);
  - zero or one function-relative continuation;
  - non-separated IP maps;
  - catch funclets with and without a FuncInfo4 of their own;
  - folded funclets.
- **Unsupported.** No authentic binary shows `isSeparated` (0x02), BBT (0x04),
  RVA continuations (0x08) or two continuations, so the runtime fast-fails on
  them, and `tools/cxxeh/inspect.py` reports them as failures. If a program
  ever needs one, it is added with a fixture that shows it. glslang uses none
  of them.

**The throw** (vcruntime140, both formats). The ThrowInfo graph:

```text
ThrowInfo (16)       u32 attributes (1 const, 2 volatile, 4 unaligned, 8 pure, 0x10 WinRT),
                     u32 pmfnUnwind (destructor, RCX = object; 0 if trivial), u32 pForwardCompat,
                     u32 pCatchableTypeArray
CatchableTypeArray   i32 count, u32 pCatchableType[count] (the thrown type first, then its bases)
CatchableType (28)   u32 properties (1 simple, 2 by reference only, 4 has a virtual base,
                     8 WinRT, 0x10 std::bad_alloc), u32 pType, PMD {i32 mdisp, pdisp, vdisp},
                     i32 size, u32 copyFunction
TypeDescriptor       u64 pVFTable, u64 spare, char name[] (".H", ".?AUObj@@", ".PEAUBase@@")
```

- **The record.** `_CxxThrowException(object, info)` builds the exception
  record and raises it with ntdll's `RtlRaiseException` (D103's import
  direction):
  - code `0xE06D7363`, flags `EXCEPTION_NONCONTINUABLE`;
  - four parameters: `0x19930520`, the object, the ThrowInfo, and the base
    of the image that holds it (`RtlPcToFileHeader`).

  Windows raises it through kernelbase's `RaiseException`, so the
  `ExceptionAddress` differs. It has not been observed on Windows (open).
- **Rethrow.** `throw;` calls `_CxxThrowException(NULL, NULL)`. That raises
  the same shape with a null object and ThrowInfo, and the frame handler
  substitutes the thread's current exception. With no current exception it
  calls terminate (Learn: "throw with no operand"). The record an SEH filter
  sees on a rethrow on Windows is not yet captured (open).
- **Names** are compared as strings. Rust's MSVC panic runtime deliberately
  uses the undecorated name `rust_panic` (hexyl, b3sum, bat), so no C++
  type matches a Rust panic.

**Catch matching** (search phase). Frame F in state S searches its try blocks
in map order, using each one whose `tryLow <= S <= tryHigh`. Within a try
block it takes the handlers in order, and the first match wins.
- **C++ exceptions.** An exception is a C++ exception when its code is
  `0xE06D7363`, it has 4 parameters and parameter 0 is `0x19930520` to
  `…22`. A handler matches it if it is a `catch (...)`, or if some
  CatchableType, in array order, meets all of these:
  - its TypeDescriptor equals the handler's, by pointer or by name;
  - it is not by-reference-only, or the handler is a reference;
  - a const, volatile or unaligned throw has a handler with the same
    qualifier.

  The first CatchableType that matches gives the adjustment. The full rule
  for adjective 0x80 with property 0x10 (bad_alloc compatibility) is not
  documented (open). Until a Windows observation exists it matches like an
  ordinary handler of its type.
- **Other exceptions** (any other code or magic) are matched only by
  `catch (...)`, and only in a function without the EHs flag (FH3 EHFlags
  bit 0, FH4 0x20). Under `/EHs`, `catch (...)` does not catch structured
  exceptions (Learn "/EH"). Both clang and `/EHsc` set the flag.
  `_set_se_translator` is out of scope: it is not exported, so it fails
  closed.
- **noexcept.** If a noexcept frame (FH3 EHFlags 4, FH4 0x40) has no match,
  the handler calls terminate from the search phase, before anything is
  unwound. The C++ standard leaves that order implementation-defined, and
  Windows' order has not been observed (open). clang instead calls
  `__std_terminate` from a cleanup.

**Copying and destroying objects.**
- **The catch object** is at the parent's `EstablisherFrame + dispCatchObj`.
  The matched CatchableType adjusts the object's address `o` as the MS ABI's
  PMD rule says: `p = o + mdisp`, then if `pdisp >= 0`, `p += pdisp +
  *(i32 *)(*(u64 *)(o + pdisp) + vdisp)`. A thrown pointer is adjusted as a
  value, and null stays null. How the object is stored:
  - a reference stores `p`;
  - a pointer stores the adjusted pointer;
  - a simple type, or one without a copy function, copies `size` bytes;
  - otherwise the runtime calls `copyFunction(dst, p)`, adding R8 = 1 when
    the type has a virtual base (the constructor's most-derived flag).

  The copy is made after the frames in between are unwound and before the
  funclet runs, the order in which the C++ standard initializes a handler's
  parameter. Whether Microsoft's runtime copies before unwinding has not
  been observed (open), and an observation wins. The fixture does not assert
  this order.
- **Destroying the catch object** is the funclet's own code. The handler
  entry carries no destructor for it: in clang's output, the by-value copy
  is destroyed inside the funclet.
- **The exception object** is destroyed exactly once, with `pmfnUnwind(RCX =
  object)`. That happens when its catch completes, or when a different
  exception leaves that catch. A `throw;` does not destroy it: it passes the
  object on. The object lives in the thrower's stack frame. That memory
  stays intact until continuation, because the catch funclet runs below the
  frames being unwound (ntdll, below).
- **Escapes.** An exception that leaves the copy constructor, or leaves a
  destructor during unwinding, calls terminate.
- **`std::exception` data.** `__std_exception_copy(from, to)` copies the
  message with `malloc` when `_DoFree` is set; otherwise it shares the
  pointer. `__std_exception_destroy` frees the message when `_DoFree` is set
  and then sets `{NULL, false}` (the declarations of `vcruntime_exception.h`).
  The result of an allocation failure is open.

**Cleanup state.** Unwinding frame F from state S to target T follows
`toState` from S and calls each state's action until it reaches T. T is -1
for a frame unwound through. For the catching frame, T is the state its try
block unwinds to, the `toState` of `tryLow`. The new state is recorded before
each action is called, so a collided unwind resumes after that action and
never runs it twice. A vcruntime frame calls the actions. Its own handler
calls terminate when a C++ exception escapes an action, and lets other
exceptions pass. Unwinds for other reasons get the same treatment: a
`longjmp`, a caller's `__except`, the exit unwind. They run the frames'
actions down to -1, as Learn's "setjmp" documents for MSVC.

**Thread state, rethrow, nested exceptions.**
- **Per-thread state.** vcruntime140 allocates an FLS slot with ntdll's
  `RtlFlsAlloc` at attach. The block comes from the process heap on first
  use, and the FLS callback frees it. It holds:
  - the current exception record and context;
  - the processing-throw count;
  - the uncaught-exception count;
  - the head of the thread's catch-record chain.

  `__current_exception()` and `__current_exception_context()` return the
  addresses (`void **`) of the first two; the CRT's unhandled-exception
  filter writes them. vcruntime140_1 reaches this state only through
  vcruntime140's public exports, as Microsoft's vcruntime140_1 does: it
  imports `__current_exception` and `__processing_throw`.
- **Catch records.** The consolidation callback (below) pushes a catch record
  in its own stack frame before it calls a catch funclet. The record holds:
  - the parent's `EstablisherFrame` and function;
  - T, the parent's state while the catch runs;
  - the exception record;
  - the previous current exception and context.

  While a record for F is active, F's state for search and unwind is T. So
  an exception thrown in the catch body is not caught by the same try block
  ([except.handle]), and F's objects that the first unwind destroyed are not
  destroyed again. Records nest for a catch inside a catch. A record is
  popped when its funclet returns or is left by an exception. While a catch
  runs, the current exception is the one it handles, and the previous one is
  restored afterwards. So after an exception thrown and caught inside a catch
  block, a `throw;` rethrows the outer exception (fixture).
- **Nested exceptions.** An exception raised inside a catch funclet is
  dispatched normally (D86's `NESTED_CALL`). The walk goes from the funclet
  to the callback frame, then ntdll's consolidation frame, then F and its
  callers. An exception raised inside an unwind action calls terminate.
  Threads are independent: only the terminate handler (ucrtbase) is
  process-wide.

**Termination.** `terminate()` is ucrtbase's (D104: today `abort`; the
`set_terminate` handler comes later). It is called when:
- a noexcept frame would be left by an exception;
- an exception escapes an unwind action or a catch object's copy
  constructor;
- `throw;` runs with no current exception;
- the compiler-emitted `__std_terminate` is called;
- no handler exists at all, and the program's unhandled-exception filter is
  the MSVC startup code's, which recognises `0xE06D7363` and calls terminate
  (Learn "Unhandled C++ exceptions").

A program without that startup code, such as the fixtures, ends through
D84's path with exit code `0xE06D7363`. Bad metadata is a fast fail (above).

**Interaction with ntdll** (D77, D78, D86).
- **Search.** `RtlDispatchException` calls the handler with the record,
  `EstablisherFrame`, the context and the `DISPATCHER_CONTEXT`. The handler
  uses its `ControlPc`, `ImageBase`, `FunctionEntry`, `EstablisherFrame`,
  `HandlerData`, `ContextRecord` and `HistoryTable`. It returns
  `ExceptionContinueSearch` when the frame has no match, and never returns
  any other disposition for a C++ exception. On a match it does not return.
  It calls `RtlUnwindEx` with:
  - TargetFrame = F's `EstablisherFrame`;
  - a `STATUS_UNWIND_CONSOLIDATE` record, whose parameter 0 is
    vcruntime's callback and whose other parameters are private;
  - the context and the history table.
- **Unwind.** `RtlUnwindEx` calls each handler with `EXCEPTION_UNWINDING`,
  adding `EXCEPTION_TARGET_UNWIND` at F. Frames in between unwind to -1, and
  F unwinds to T. `RtlRestoreContext` then calls the callback. The callback:
  1. builds the catch object;
  2. pushes the catch record and calls the funclet;
  3. pops the record and destroys the exception object;
  4. returns the continuation, where ntdll resumes with F's context.
- **Required ntdll change (Task 14).** D86 calls the consolidation callback
  directly from `RtlRestoreContext`. Windows calls it from a frame whose
  unwind information restores the target context, so a walk from inside the
  callback reaches F next. With the direct call, a walk from inside a catch
  block passes through `RtlRestoreContext`'s and `RtlUnwindEx`'s frames and
  the dead frames between the throw and F, and their handlers would run
  again. Task 14 gives ntdll a consolidation frame: a machine frame and the
  CONTEXT copy on the stack, described by unwind codes. It adds an rtl unit
  test and a guest case. The callback still runs on the current, deeper
  stack, so the thrower's frames that hold the exception object stay intact.
- **No unwinder of its own.** Every walk is ntdll's
  (`RtlLookupFunctionEntry`, `RtlVirtualUnwind`).
- **Our Rust frames.** C++ exceptions unwind through guest DLL frames as
  D81 says. The vcruntime frames that must clean up are assembly with a
  `.seh_handler` that names a vcruntime-internal handler: the consolidation
  callback and the caller of unwind actions. No Rust frame holds anything
  across a call into a funclet, copy constructor or destructor.

**Host panics never cross guest frames.**
- Guest DLLs are `panic = "abort"`. guest-common's panic handler fast-fails
  with `STATUS_INTERNAL_ERROR` and never unwinds.
- Host code reaches guest code only under the gate rules (D39, D52). The
  gate runs host work inside `catch_unwind`, so a host panic becomes an exit
  with `STATUS_INTERNAL_ERROR`.
- A C++ exception that reaches a host boundary ends the walk there and is
  unhandled (D79).
- vcruntime140, vcruntime140_1 and msvcp140 use no `C-unwind` ABI and no
  Rust unwinding.

**Out of scope** (these exports stay absent and fail closed):
- `_set_se_translator`;
- `std::exception_ptr` (msvcp140's `__ExceptionPtr*`);
- WinRT and /clr exceptions;
- `__CxxFrameHandler` and `__CxxFrameHandler2`: msvcrt's older handlers,
  which 7za imports from msvcrt.dll (D107 scope);
- the internal exports such as `__CxxDetectRethrow`, `__BuildCatchObject`,
  `__TypeMatch` and `_CreateFrameInfo`;
- x86.

## D166. The glslang run's MSVC DLL chain (M8b Task 13)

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

## D167. Microsoft-ABI fixtures and the toolchain they need (M8b Task 13)

Recorded on 2026-11-03. **Approved by the user on 2026-11-03: option 1**
(the decision at the end).

**Toolchain on this host** (checked 2026-11-03,
`target/m8b/task13/toolchain-20261103-193140/`):
- llvm-mingw 20261006, with clang 23.1.3, lld-link 23.1.3, llvm-readobj and
  its own `x86_64-w64-mingw32` import libraries. This is the pinned fixture
  toolchain (D82, D87).
- System LLVM 23.1.4: clang, clang-cl, lld-link, llvm-readobj, llvm-objdump,
  llvm-lib, llvm-dlltool, llvm-undname, llvm-pdbutil.
- rustc 1.97.0, with targets x86_64-pc-windows-gnu and x86_64-unknown-linux-gnu.
- Python 3.14.8, `wine-11.21`, winedump, cabextract.
- Absent: Microsoft's `cl.exe` and `link.exe` (`/usr/bin/link` is coreutils),
  the MSVC headers and libraries, the Windows SDK, Rust's
  x86_64-pc-windows-msvc target, zig, msitools and xwin. Nothing was
  installed or downloaded.
- No Microsoft C++ runtime is on the host except Python's bundled
  `vcruntime140*.dll`. The `msvcp140*.dll` and `vcruntime140*.dll` under
  `/usr/lib/wine`, `/opt/wine-cachyos` and Proton are Wine's and were not
  used.

**FH3 fixtures can be produced now.** `cargo xtask guest-progs` gains the
header `// abi: msvc`. Such a source is compiled with the `clang` next to
`$MINGW_CC`, overridable with `$MSVC_CC` and `$LLD_LINK`:

```text
clang --target=x86_64-pc-windows-msvc -fms-compatibility -fms-extensions -ffreestanding
      -nostdlibinc [-fexceptions -fcxx-exceptions] -O1 -Wall -Werror -c <src> -o <name>.obj
lld-link /nologo /nodefaultlib /brepro /subsystem:console /entry:entry
      /out:<name>.exe /map:<name>.map <name>.obj <// link: libs> <llvm-mingw libkernel32.a>
```

- **No MSVC files.** The build uses no MSVC header, library or startup code.
  `tests/guest-progs/msvc_abi.h` declares the kernel32 functions the
  fixtures use. It supplies `type_info`'s vftable through
  `/alternatename`, which applies only when nothing else defines it.
  `tests/guest-progs/vcruntime140_cxx.def` gives the vcruntime140 import
  library. `level: crt` is refused.
- **The first fixture.** `tests/guest-progs/cxxeh.cpp` covers, in two
  threads:
  - catches by reference, by value, of a base, of a second base and of a
    virtual base;
  - pointer catches and the const rule;
  - `catch (...)`, cleanup order and nested try blocks;
  - rethrow, a new exception from a catch, and a nested handled exception.

  Its image imports exactly `vcruntime140!_CxxThrowException`,
  `__CxxFrameHandler3` and six kernel32 functions.
- **Reproducible.** Two builds, before and after the source was renamed and
  its comments edited, are byte-identical (SHA-256 `c63afcd3…`). No conformance
  case runs it yet: it cannot pass before Task 14.
- **clang cannot produce FH4.** clang 23 ignores `/d2FH4` ("argument
  unused") and still names `__CxxFrameHandler3`. The string
  `__CxxFrameHandler4` does not occur in `libLLVM.so` or
  `libclang-cpp.so`.

**Metadata inspection.** `tools/cxxeh/inspect.py` (standard library only,
run with `python3 -I`) decodes D165's layouts from a PE image and checks
every record. It finds handlers through import thunks and import slots, and
ThrowInfo through the map file or the `lea rdx` before a call to
`_CxxThrowException`. It executes nothing. Results:
- **Fixture.** `cxxeh.exe` passes: 26 FH3 function parts and 3 FuncInfos,
  one with 40 states and 20 try blocks. All 20 try entries equal clang's
  annotated assembly. 8 ThrowInfos decode, including the second-base PMD
  `(4, -1, 0)` and the virtual-base PMD `(0, 0, 4)`.
- **Real FH3.** hexyl, b3sum and bat (rustc/LLVM) pass: 380, 565 and 1,361
  function parts.
- **Real FH4.** glslang passes: 925 parts, 2 ThrowInfos (`bad_alloc`,
  `bad_array_new_length`). A mutation test changes four fields of its only
  try function: a reserved header bit, an unwind back distance, a handler
  RVA and an IP delta. Each is caught once.

**FH4 fixtures need Microsoft's compiler (prerequisite).** glslang is
authentic FH4 evidence, but it is not a fixture: it has one try block and
none of the unverified features. The same `cxxeh.cpp` compiled by cl gives
the FH4 form, and an MSVC-built FH3 form as well. These are the options:
1. **The user's Windows machine with MSVC**, as used for
   `tools/windows-capture`. In an x64 Developer Command Prompt, from
   `tests/guest-progs`:

   ```text
   cl /nologo /c /EHsc /O1 /GS- /d2FH4 /Fo:cxxeh_fh4.obj cxxeh.cpp
   link /nologo /nodefaultlib /entry:entry /subsystem:console /map:cxxeh_fh4.map
        /out:cxxeh_fh4.exe cxxeh_fh4.obj vcruntime.lib kernel32.lib
   ```

   The same commands with `/d2FH4-` give `cxxeh_fh3msvc.exe`.
   - **Running them there.** Run `cxxeh_fh4.exe` and `cxxeh_fh3msvc.exe`,
     and the clang-built `cxxeh.exe` from `target/guest-progs/`, against
     Microsoft's runtime. Each should print only `yes` lines and exit 0.
     That would also validate the fixture's own expectations.
   - **What comes back.** The images, the map files, `cl`'s version banner
     and the output. The binaries would be committed under
     `tests/guest-progs/msvc/` with their SHA-256, as the corpus binaries
     are. That needs the user's approval.
   - **Cost.** Minutes on that machine, and no download here. The commands
     have not been tried, because there is no cl on this host.
2. **MSVC Build Tools under Wine on this host.** This is a download from
   Microsoft's installer manifests of roughly 1.5 to 3 GB, several GB on
   disk, and acceptance of the Visual Studio Build Tools license. cl.exe would
   then run under Wine as a build tool only, outside the runtime. It needs
   the user's authorization, and the toolset version must be pinned.
3. **No FH4 fixtures.** FH4 would rest on glslang's metadata alone. That
   leaves D165's unverified FH4 features unverified, which does not satisfy
   Task 13's "authentic fixtures can be produced". Not recommended.

**The user's decision (2026-11-03): option 1.**
- The user compiles `tests/guest-progs/cxxeh.cpp` on their Windows machine
  with MSVC, using the commands above, for both `/d2FH4` and `/d2FH4-`.
- The user returns the images, the map files, `cl`'s version banner, and the
  output of `cxxeh_fh4.exe`, `cxxeh_fh3msvc.exe` and the clang-built
  `cxxeh.exe`.
- Committing those binaries needs the user's separate approval. Until it is
  given, they are evidence under `target/m8b/task13/`.
- Option 2 (MSVC under Wine) is not authorized, and nothing is downloaded on
  this host.
- Task 13 stays `[PROGRESS]` until the returned images pass D165's checks in
  `tools/cxxeh/inspect.py`, and the unverified FH4 features are confirmed or
  corrected.

**The Windows results (2026-11-03).** The user ran the build in GitHub
Actions (the `cxx-fixtures` workflow, run 41706842621). The artifacts are
kept unmodified in `target/m8b/task13/windows-20261103-205414/`, and every
file matches its `SHA256SUMS.local` entry (20 files).
- **The toolchain.** cl 19.51.36260 for x64 and link 14.51.36260.0, on
  Windows Server 2025 Datacenter 10.0.26100. System32's `vcruntime140.dll`
  and `vcruntime140_1.dll` are both 14.51.36247.0, byte-identical to Python's
  bundled copies.
- **The build.** It used exactly the commands above, with `/d2FH4` and
  `/d2FH4-`. cl warns once (C5051: `[[maybe_unused]]` needs `/std:c++17`
  and is ignored). The attribute is redundant, and the source is left as
  built.
- **The images:**
  - `cxxeh_fh4.exe` (SHA-256 `a8eb6c72…`) imports
    `VCRUNTIME140_1!__CxxFrameHandler4`.
  - `cxxeh_fh3msvc.exe` (`9c53e6d0…`) imports `VCRUNTIME140!__CxxFrameHandler3`.
  - The clang image (`c63afcd3…`, the same bytes as this host's build)
    imports `__CxxFrameHandler3` as well.
  - All three import `_CxxThrowException`, and only kernel32 besides.
- **The run.** All three programs exit 0 with identical output: 39 `yes`
  lines, no `no`, and `failures 0`. This checks the fixture's expectations
  against Microsoft's runtime, for clang FH3, MSVC FH3 and MSVC FH4.
- **Inspection.** The first decoder run gave 22 failures on
  `cxxeh_fh4.exe`, all "is no funclet start", across 4 of its 6
  FuncInfo4s. The decoder had treated only function parts that name a C++
  frame handler as funclets. MSVC's FH4 catch funclets without exception
  handling of their own have `.pdata` with no language handler (for example
  `?catch$1@?0??catch_matching@@YAXXZ@4HA` at 0x171c: it saves RDX, sets
  RBP from it, and returns index 0). D165's FH4 text said the same wrong
  thing and is corrected.
- **The decoder now:**
  - checks each handler against every non-chained `RUNTIME_FUNCTION`
    start;
  - for FH3, requires that part to name `__CxxFrameHandler3` with the
    parent's own FuncInfo, a stricter check that every FH3 image passes;
  - for FH4, requires no language handler, or `__CxxFrameHandler4` with
    `isCatch`;
  - reports D165's unsupported FH4 forms as failures.

  No check was loosened.
- **The reruns** (`target/m8b/task13/fh4-verify-20261103-205705/`) all give
  `checks: ok (0 failures)`:
  - `cxxeh_fh4.exe`: 6 FuncInfo4, 8 ThrowInfo;
  - `cxxeh_fh3msvc.exe`: 28 parts, 5 FuncInfo;
  - the clang image, from Windows and local: 26 parts, 3 FuncInfo;
  - glslang: 925 parts;
  - hexyl, b3sum and bat: 380, 565 and 1,361 parts.
- **Mutations.** The four glslang mutations are each still caught once. A
  fifth, a handler address of `cxxeh_fh4.exe` moved 4 bytes into its
  handler-less funclet, is caught as well.
- **Committing the binaries.** The returned binaries are not committed. That
  awaits the user's approval, and they remain evidence.

**Route change, pending the user's approval (2026-11-03).** The user asked
whether the FH4 images can come from GitHub's Windows runner instead of the
user's machine. `.github/workflows/cxx-fixtures.yml` (manual trigger only)
does that: job `clang-image` (Ubuntu, pinned llvm-mingw) builds the clang
`cxxeh.exe`, and job `msvc-images` (windows-latest) compiles `cxxeh.cpp` with
`/d2FH4` and `/d2FH4-`, runs all three images, and uploads the outputs with
SHA256SUMS as a workflow artifact. Nothing is committed to the repository.
This replaces option 1 only once the user approves it. The runner's MSVC
version is whatever `windows-latest` provides, and the workflow records it.
Workflows run only after the commits are on GitHub: until then the workflow
cannot run. Option 1 remains the fallback.

## D168. Building D165: the consolidation frame, catch records and funclet frames (M8b Task 14)

Recorded for the user's review on 2026-11-04 and accepted for the Task 14
checkpoint on 2026-11-04. Its Windows-only items remain open. It makes the implementation
choices D165 left to Task 14, before the code. Sources, as in D165:
Microsoft Learn "x64 exception handling" (the unwind codes
`UWOP_SAVE_NONVOL`, `UWOP_SAVE_XMM128`, `UWOP_ALLOC_LARGE` and
`UWOP_PUSH_MACHFRAME`, `DISPATCHER_CONTEXT`, the language handler,
`RtlUnwindEx`), "x64 ABI conventions" (the callee-saved registers),
"/EH", "Unhandled C++ exceptions", "terminate", "_purecall" and the
declarations of `vcruntime_exception.h` as D165 cites them. No Wine code and
no other runtime's code is a source.

- **The consolidation frame (ntdll).** `RtlRestoreContext` no longer calls a
  `STATUS_UNWIND_CONSOLIDATE` callback directly (D86). It calls an assembly
  stub that copies the target `CONTEXT` into its own frame, writes a machine
  frame (RIP and RSP of the target) above it, and calls the callback with
  RCX = the record. The stub's unwind codes are, in unwind order,
  `UWOP_SAVE_NONVOL` for RBX, RBP, RSI, RDI and R12 to R15 and
  `UWOP_SAVE_XMM128` for XMM6 to XMM15, each pointing at that register's
  field in the copy, then `UWOP_ALLOC_LARGE` and `UWOP_PUSH_MACHFRAME`. A
  walk from inside the callback therefore unwinds this frame straight to the
  target frame with the target's callee-saved registers: the frames between
  the throw and the target, `RtlUnwindEx`'s and the handler's are skipped.
  The frame never returns through its unwind information: the stub keeps its
  real return path in RBX, which the callback preserves (Win64). An rtl unit
  test interprets the same codes over a copy, and the C++ fixtures exercise
  it (every nested exception in a catch block walks through it).
- **Catch records.** The consolidation callback (vcruntime assembly with an
  unwind handler) keeps a 64-byte record in its frame: the next record, the
  target `EstablisherFrame`, the state T, the exception record it handles,
  the previous current exception and context, and a status (active or
  unwound). Records are keyed by the **target frame**, the frame where the
  match was found. That is the parent function, or a catch funclet whose own
  try block matched (a try inside a catch): the continuation then lies in
  the funclet, so the unwind must stop at the funclet's frame. For search and
  unwind, a frame's state is T of the newest record for its
  `EstablisherFrame`, otherwise its IP state.
  - When the funclet returns, the callback unlinks its record and every
    record pushed after it.
  - When an exception leaves the funclet, the callback's unwind handler marks
    the record unwound and restores the previous current exception. It
    destroys the exception object unless the leaving exception is the same
    object (a rethrow).
  - The frame handler, when it unwinds a frame, removes the unwound records
    for that frame after reading T.
  - Before pushing a record, the callback drops every record whose target
    frame is below or equal to the new target: those frames have been
    unwound. This also clears records left by a `__except` or `longjmp`
    that unwound a catch.
- **Catch funclet frames (FH3).** A frame whose function entry starts at a
  handler's `addressOfHandler` is that handler's catch funclet, for try
  block R. Its search considers only the try blocks nested in R's catch
  states (`tryLow > R.tryHigh` and `catchHigh <= R.catchHigh`); the
  enclosing try blocks are searched when the parent frame is reached, with
  T. Unwinding it as a frame passed through stops at R's `tryLow`'s
  `toState`, not at -1: the states below belong to the parent, which is
  unwound when it is reached. A frame whose function entry starts at an
  unwind action is a cleanup funclet: its handler does nothing (an exception
  leaving an action is the guarded caller's, below). The root frame that
  funclets receive in RDX, and that catch objects and actions are relative
  to, is the u64 at the funclet's `EstablisherFrame + dispFrame`. FH4 catch
  funclets with their own FuncInfo4 (`isCatch`) have their own tables, so
  they are frames of their own, with the root frame read through
  `dispFrame` in the same way.
- **The target state of an unwind.** With `EXCEPTION_TARGET_UNWIND` and the
  vcruntime consolidation record, the frame unwinds to the T that record
  carries. With any other record (a `longjmp` or an `__except` into this
  frame), it unwinds to the state of `TargetIp`.
- **The consolidation record.** Code `STATUS_UNWIND_CONSOLIDATE`, 14
  parameters: the callback, a tag (`0x4D57_4548_0000_0003` for FH3, `…04`
  for FH4), the exception record caught (the current exception's, for a
  rethrow), the target frame, the root frame, the funclet, the catch object
  slot (0: none), the CatchableType (0: none), the handler's adjectives, T,
  the FH4 continuation (0: none), the base of the target's image, the
  exception's context, and the format. Only vcruntime reads the private
  parameters. `TargetIp` is the target frame's `ControlPc`.
- **Guarded calls.** Copy constructors, `pmfnUnwind` destructors and unwind
  actions are called through an assembly helper whose frame has a
  vcruntime handler: a C++ exception reaching it in the search phase calls
  terminate (D165); any other exception passes.
- **Continuations.** An FH3 catch funclet's RAX must lie in an executable
  section of the target frame's image; an FH4 funclet must return 0 with
  one continuation listed. Anything else is a fast fail
  (`FAST_FAIL_FATAL_APP_EXIT`, D165).
- **Thread state.** The block of D165 is three u64s: the current exception
  record, its context and the head of the catch-record chain, in that
  order. `__current_exception()` returns the block's address and
  `__current_exception_context()` the second field's. vcruntime140_1
  reaches the chain at `__current_exception() + 16`. This is a layout
  contract between our two DLLs, recorded in `docs/abi.md`, not a private
  export (D166).
- **Not implemented here.** A collided unwind that starts inside an unwind
  action resumes at the frame's previous state, so the actions after the
  one that collided run, but the colliding action's own state is not
  recorded first (D165's "recorded before each action"). Only an SEH
  exception can leave an action (a C++ one terminates), and no fixture or
  program reaches that path. `__std_exception_copy` stores `{NULL, false}`
  when `malloc` fails, and `_purecall` calls ucrtbase's `abort`: both stay
  open until Windows is observed (D165).
- **Imports.** vcruntime140 imports ntdll (`RtlRaiseException`,
  `RtlUnwindEx`, `RtlPcToFileHeader`, the FLS and heap functions) and
  ucrtbase (`terminate`, `abort`, `malloc`, `free`), within D103 and D166.
  vcruntime140_1 imports ntdll's `RtlUnwindEx` and `RtlPcToFileHeader` and
  vcruntime140's `__current_exception` and `__std_terminate`.
- **One glue source.** The DLL side (checked guest reads, the frame
  handler's two phases, the callback's steps, the guarded caller) is
  `guest-dlls/vcruntime140/src/eh.rs` and `ptr.rs`; vcruntime140_1 compiles
  the same files with `#[path]` and its own `state` module (the block
  through `__current_exception`, terminate through `__std_terminate`). Each
  DLL has its own copy of the assembly; nothing private is exported.
- **How the tests observe the end of a process.** The fixtures have no
  MSVC startup code, so an unhandled C++ exception reaches the thread's
  unhandled-exception filter, which the program sets with
  `SetUnhandledExceptionFilter` and which checks the record before any
  destructor ran. `terminate()` calls ucrtbase's `abort()`, which raises
  `SIGABRT` (Learn "terminate", "abort"), so a `SIGABRT` handler installed
  with ucrtbase's `signal` checks the point reached and exits with the
  verdict (D49). A fast fail (bad metadata, an invalid continuation) runs
  no handler and no detach, so it cannot be self-checked; the continuation
  rule is a host test of `crt::cxxeh::frame::continuation`, and a guest
  case would need an exit-code golden, which has no oracle (Wine does not
  fast-fail there).
- **Two compiler facts the fixtures depend on.** An unnamed by-value catch
  parameter has no catch object (dispCatchObj 0), so nothing is copied; a
  direct call of a `noexcept` function cannot throw, so clang drops a try
  block around it, and clang's noexcept is a cleanup that calls
  `__std_terminate`, which runs only when something unwinds. MSVC marks the
  function instead (EHFlags 4, FuncInfo4 0x40), which terminates in the
  search.

## D169. Building msvcp140: the ABI form, the objects and what stays open (M8b Task 14)

Recorded on 2026-11-04, before the code, for the user's review. **Approved by
the user on 2026-11-04.** Its Windows-only items remain open. It makes the
choices D166 left to Task 14 for `guest-dlls/msvcp140`. Sources: the C++
standard ([iostreams], [locales], [thread], [syserr]) for behaviour;
Microsoft Learn ("x64 calling convention", "/vd (Disable Construction
Displacements)", "vtordisp pragma", "fopen", "printf", "_fsopen") for the
Microsoft rules; the pinned `microsoft/STL` headers (D166, commit
`e1ed302683e5e822f663fbb0f44cee7e9ddc6af0`) for layouts only, cited by
header in `docs/abi.md`. No code is copied from them, nothing of them enters
the build, and `stl/src` was not read.

- **The `_MSVC_STL_VERSION` discrepancy.** D166 asked for "the
  `_MSVC_STL_VERSION` 143, non-ABI-break form". The pinned `yvals_core.h`
  says `_MSVC_STL_VERSION 145` and `_MSVC_STL_UPDATE 202611L`. Read in
  full, the headers have no ABI-break or vNext switch: `_MSVC_STL_VERSION`
  is defined once and tested nowhere in `stl/inc`, and the layouts that
  differ from what a fresh design would choose are kept and marked
  "TRANSITION, ABI" (`_Locbase`, `locale::id`, `_Mtx_internal_imp_t`,
  `fpos::_Fpos`, `codecvt_base` deriving from `facet`). 143 and 145 are the
  STL's numbers for the Visual Studio 2022 and 2026 toolsets; both ship
  `msvcp140.dll` (`yvals.h`, `_CRT_MSVCP_CURRENT`), whose exported ABI does
  not change between them. **So msvcp140 targets the layouts as the pinned
  headers state them, with no macro form to choose.** D166's "143" is read as
  "the msvcp140 ABI that glslang's toolset (19.44, STL 143) uses", which is
  the same ABI. Every layout below that glslang's machine code also touches
  was checked against it (the offsets in `docs/abi.md`), and all agree. The
  conditional members are taken in their non-`_CRTBLD`, non-`_M_CEE`,
  non-`_DEBUG` form, which is what a `/MD` program's inlined code sees, and
  the `_CRTBLD`-only member functions (`ipfx`, `opfx`, `locale::empty`) are
  not exported, as D166's list does not name them.
- **Virtual inheritance.** `basic_istream` and `basic_ostream` are declared
  under `#pragma vtordisp(push, 2)` (`istream`, `__msvc_ostream.hpp`,
  `iosfwd`), so each has a 4-byte vtordisp before its virtual `basic_ios`;
  `basic_iostream` inherits it. Constructors of classes with virtual bases
  take the hidden "most derived" `int` after the declared parameters, and
  construct the virtual base only when it is nonzero (Learn, "x64 calling
  convention" for the registers; the MS ABI rule as glslang's call sites
  show it: `basic_ostream(sb, false)` is called with R9D = 0 from the
  inlined `ofstream`). A destructor whose vftable slot lives in the virtual
  base receives `this` pointing at the virtual base as the class's own
  layout places it (`+0x10` ostream, `+0x18` istream, `+0x20` iostream),
  and finds the real virtual base through the vbptr. Our constructors and
  destructors write the vtordisp as (real offset - static offset) when they
  install their vftable, and our vftable entries subtract it, so they are
  right in a derived object's construction window too.
- **The standard streams.** `cin`, `cout` and `cerr` are constructed at
  process attach (msvcp140's entry point), in that object form, over three
  stream buffers that have `basic_filebuf<char>`'s layout and virtual
  function semantics for an unconverted file ([filebuf.virtuals]), over
  ucrtbase's `stdin`, `stdout` and `stderr`. They keep no buffer of their
  own (`setg`/`setp` null), so every character reaches ucrtbase's `FILE`:
  that is "synchronized with stdio" ([ios.members.static],
  `sync_with_stdio(true)`), and `printf` and `cout` interleave correctly.
  Microsoft's buffers share the `FILE`'s buffer through
  `_get_stream_buffer_pointers`, which our ucrtbase lacks (D166's ledger);
  that is an optimization with the same observable order. `cin` and `cerr`
  are tied to `cout`, `cerr` has `unitbuf` ([narrow.stream.objects]). The
  buffers' `_Lock`/`_Unlock` are ucrtbase's `_lock_file`/`_unlock_file`.
  Nothing is flushed at detach: there is nothing buffered on our side, and
  ucrtbase flushes its streams at exit.
- **Locales.** One `_Locimp`, the classic and global locale, built at
  process attach, holds one facet: `codecvt<char, char, _Mbstatet>`, which
  gets its `id` from `_Id_cnt` there, as the inlined `_Get_index` would. The
  inlined `use_facet` of a program finds it in `_Facetvec`, or gets a new
  one from `_Getcat`. No exported function constructs a named locale, so
  every locale a program can reach through our exports is classic. Our
  number formatting is that of the classic `num_put`/`numpunct` ([locale.num.put],
  no grouping, `.`), and `basic_ios::widen` is `ctype<char>::widen`'s
  identity. A program that imbues a locale with a `codecvt<char, char>`
  whose `always_noconv()` is false into a standard stream gets a visible
  failure (below); converting file buffers are the program's own inlined
  `basic_filebuf`.
- **Number conversion** is new pure logic in `crates/crt` (`iostream`):
  [facet.num.put.virtuals] stages 1 to 3 over the existing `float` layouts,
  and the parse of [facet.num.get.virtuals] for `double` over `strto`. The
  rounding of a decimal conversion is the current MXCSR mode (Learn,
  "printf": since Windows 10 2004 exact values round to nearest even, the
  current mode honoured). Whether msvcp140's own `sprintf_s` options give
  exactly that is open until Windows is observed.
- **Exceptions.** `_Xbad_alloc`, `_Xlength_error`, `_Xout_of_range`,
  `_Xbad_function_call`, `_Throw_Cpp_error` and `ios_base::failure` (from
  `clear` when `exceptions()` asks for it) are thrown with
  vcruntime140's `_CxxThrowException` and ThrowInfo graphs in `global_asm!`
  (`.rva`), with the properties MSVC itself emits (glslang's own
  `bad_alloc` ThrowInfo: `bad_alloc` has property 0x10, the others 0, each
  with a copy constructor). Messages use `__std_exception_copy`'s owned form,
  as `exception(const char*)` does in `vcruntime_exception.h`.
  `system_error` carries `generic_category()` or `iostream_category()`
  objects of our own, with the `error_category` vftable and `_Addr` values
  (3 and 5) of `system_error`; `message()` returns a Microsoft-layout
  `std::string` (`xstring`'s `_String_val`). `_Syserror_map(e)` returns the
  `errc` enumerator's name with spaces ([syserr], `errc`), "unknown error"
  otherwise; `_Winerror_map(e)` maps the Win32 errors whose meaning is one
  POSIX condition (Learn "System Error Codes" and "errno constants") and
  returns 0 ("no mapping", `system_error`'s `default_error_condition`)
  otherwise. Microsoft's exact texts and table are open until observed.
- **RTTI.** Our vftables have no complete object locator (the slot before
  them is 0). vcruntime140 has no `__RTtypeid` or `__RTDynamicCast` yet, so
  no program can use one; a program that calls them fails at the missing
  import, visibly. The ThrowInfo TypeDescriptors are real (their names are
  what catch matching compares, D165); their `type_info` vftable pointer is
  a local table whose one entry fails fast, since TypeDescriptors are never
  destroyed.
- **`_Lockit`.** Eight recursive locks (critical sections), indexed by the
  kind, created at process attach; kinds 0 (locale), 2 (stream) and 3
  (debug) are the ones `yvals.h` names. A kind outside 0 to 7 fails fast
  with `STATUS_NOT_IMPLEMENTED`.
- **Threads.** `_Mtx_lock`/`_Mtx_unlock` work on the inlined
  `_Mtx_internal_imp_t` (`__msvc_threads_core.hpp`, `mutex`): an SRW lock at
  its `_M_srw_lock`, the owner in `_Thread_id` (-1 when free) and the depth
  in `_Count`; a second lock of a non-recursive mutex by its owner returns
  `_Busy`, which the inlined `lock()` turns into
  `resource_deadlock_would_occur` ([thread.mutex.requirements.mutex]).
  `_Thrd_join` waits for the handle, stores the exit code and closes it.
  `_Thrd_id` is the TEB's thread id. `_Cnd_do_broadcast_at_thread_exit`
  has nothing to do: the registration function is not exported, so nothing
  can be registered.
- **`_Fiopen`** maps the open mode by [filebuf.members]'s table to an
  `fopen` mode, honours `ate` (seek to the end, close on failure) and the
  Microsoft `_Nocreate`/`_Noreplace` bits, and opens through ucrtbase's
  `fopen`, which shares read and write (`_SH_DENYNO`, the default `prot`).
  Another `prot` needs `_fsopen`, which our ucrtbase lacks: it fails fast with
  `STATUS_NOT_IMPLEMENTED`. The wide `_Fiopen` is not one of the 96 names.
- **Failing visibly.** A path we do not implement ends the process with
  `STATUS_NOT_IMPLEMENTED` through guest-common's `fail_fast`, as other guest
  DLLs do. That covers: a `_Lockit` kind above 7, a `prot` other than
  `_SH_DENYNO`, and a converting `codecvt` imbued into a standard stream.
- **Imports** stay as D166 says: ntdll (critical sections, SRW locks, the
  wait and thread query, `NtClose`), ucrtbase (`malloc`, `free`, the stdio
  functions, `__acrt_iob_func`, `_errno`) and vcruntime140
  (`_CxxThrowException`, `__std_exception_copy`, `__std_exception_destroy`).
- **No `catch (...)` in our I/O functions.** The header's inserters and
  extractors catch any exception from the stream buffer, set `badbit` and
  rethrow only if `exceptions()` has it (`_CATCH_IO_END`). Our Rust frames
  cannot catch a C++ exception, so one thrown by a program's stream buffer
  leaves through our function without setting `badbit`, and the sentry's
  `_Unlock` does not run. The buffers a `/MD` program inlines throw only
  `bad_alloc`; the affected exports are `partial` in `api/status.txt`.
- **Standard streams' `_Stdstr`.** `basic_ios::init(sb, true)` marks the
  stream as standard (`_Stdstr` 1), and `~ios_base` then leaves its storage
  alone, as for Microsoft's standard streams; Microsoft also counts such
  streams so that a program's own `isstd` stream is freed with the last
  one. Only our three objects pass `true` in practice.
- **Wine differs (D49).** Run under Wine 11.21 with Wine's msvcp140, the
  `msvcp140_abi` fixture shows Wine writing `%a` with a precision for
  `fixed|scientific` (the standard specifies none), leaving the value
  unchanged on a failed `double` extraction (the standard stores zero),
  `cerr` not tied or unit-buffered and `cin` not tied ([narrow.stream.objects]
  requires both), a different facet numbering, and then the debugger
  attaching; the case is `oracle = no`, and Wine is not the reference.
- **Open until Windows is observed:** the float rounding options above;
  `_Syserror_map`'s and `_Winerror_map`'s exact contents; the out-of-range
  rule of `operator>>(double&)` (here: `strtod`'s value and `failbit`);
  whether Microsoft's standard streams and ours differ in any observable
  buffering (for example `cout.rdbuf()->in_avail()`).

## D170. File sections, views and the VA manager (M8b Task 15)

Recorded on 2026-11-04, before any code. **Approved by the user on 2026-11-04,
including its scope moves (question 1).** The Windows run (question 2) remains
open until the user decides it. It settles
D60's deferred file mappings for Tasks 16 and 17. Windows behaviour is the
reference: the Microsoft Learn pages listed at the end (all retrieved
2026-11-04). Wine was not consulted and is not a reference; where the oracle
later disagrees with this entry, the line moves to a self-check (`oracle =
no`, D49). No Wine, ReactOS or other runtime code, table or specification
was read or used.

### What the corpus needs

Imports (`x86_64-w64-mingw32-objdump -p` over `tests/corpus/bin`, and
`api-status --corpus`: `MapViewOfFile` and `UnmapViewOfFile` block 9
images, `CreateFileMappingA`/`W` 4 each, `FlushViewOfFile` and
`OpenFileMappingW` 2 each):

| image | mapping imports |
|---|---|
| rg, b3sum | `CreateFileMappingW`, `MapViewOfFile`, `UnmapViewOfFile` |
| sqlite3 | the same plus `FlushViewOfFile` |
| python313.dll | `CreateFileMappingW`, `OpenFileMappingW`, `MapViewOfFile`, `UnmapViewOfFile`, `FlushViewOfFile` |
| bat, busybox64u, curl, zstd | `CreateFileMappingA`, `MapViewOfFile`, `UnmapViewOfFile` |
| 7za | `OpenFileMappingW`, `MapViewOfFile`, `UnmapViewOfFile` (no create) |

Imports say nothing about which runs call them. Only execution decides; Task
17 reruns every case. The expected first caller is corpus-rg: a Rust
`memmap2` read-only map of each explicitly named file. That means a
`PAGE_READONLY` section of the whole file, a `FILE_MAP_READ` view at offset
0, the mapping handle closed while the view lives, and later an unmap.
python313's imports come from its `mmap` module (named, pagefile-backed and
copy-on-write mappings, flush), and sqlite3's from its WAL index and mmap
I/O. Neither is reached by their current corpus scripts (`-I -S script.py`,
`:memory:`), but they are why the subset below includes named sections,
pagefile sections, copy-on-write and flush, not only the read-only path.

### Supported subset

- **ntdll** (with `Zw*` aliases): `NtCreateSection`, `NtOpenSection`,
  `NtMapViewOfSection`, `NtUnmapViewOfSection`, `NtFlushVirtualMemory`.
- **kernelbase**, with kernel32 forwarders: `CreateFileMappingA`/`W`,
  `OpenFileMappingA`/`W`, `MapViewOfFile`, `MapViewOfFileEx`,
  `UnmapViewOfFile`, `FlushViewOfFile`.
- **In the subset:** file-backed and pagefile-backed sections; named sections
  in the existing namespace (D74, D75); read-only, read/write, copy-on-write
  and execute views; flush; open by name; `NtQueryVirtualMemory` of views;
  `NtProtectVirtualMemory` on views; duplicate, close and `NtQueryObject` of
  section handles.
- **Moved to `later`** (scope rules for Task 17, below): `NtQuerySection`,
  `NtExtendSection`, `NtCreateSectionEx`, `NtMapViewOfSectionEx`,
  `NtUnmapViewOfSectionEx`, `NtAreMappedFilesTheSame`, `CreateFileMappingNumaA`/`W`,
  `CreateFileMappingFromApp`, `CreateFileMapping2`, `MapViewOfFileExNuma`,
  `MapViewOfFileFromApp`, `MapViewOfFile2`/`3`, `MapViewOfFileNuma2`,
  `UnmapViewOfFileEx`, `UnmapViewOfFile2`, `OpenFileMappingFromApp`; image
  sections (`SEC_IMAGE`, `SEC_IMAGE_NO_EXECUTE`: our loader maps images
  itself); `SEC_RESERVE`, `SEC_LARGE_PAGES`, `SEC_NOCACHE`,
  `SEC_WRITECOMBINE`; placeholders; `MemoryMappedFilenameInformation`
  (stays `STATUS_NOT_IMPLEMENTED`). No corpus image imports any of them. Each
  fails visibly (status below), none is a success stub.
- **Scope rules** (applied by Task 17 with its code, not here): an explicit
  ntdll rule `NtCreateSection|ZwCreateSection|NtOpenSection|ZwOpenSection|NtMapViewOfSection|ZwMapViewOfSection|NtUnmapViewOfSection|ZwUnmapViewOfSection|NtFlushVirtualMemory|ZwFlushVirtualMemory  M8`
  ahead of the `later` rules at `api/scope.txt` lines 71 and 157, and a
  kernel32 rule for the eight Win32 names above as `M8`, followed by the moved
  names as `later`, ahead of the M8 glob at line 253. This moves the ntdll
  names from `later` to M8 and the moved Win32 names from M8 to `later`. Both
  directions need the user's approval (question 1).

### Windows-status table

"Doc" means the cited Learn page says it. "Choice" means the docs are silent
or contradict each other, and the minwine rule stands until a Windows run
(question 2) says otherwise.

| behaviour | Windows | minwine | basis |
|---|---|---|---|
| file handle access for section protection | `PAGE_READONLY`/`WRITECOPY` need read; `READWRITE` read+write; `EXECUTE_*` add execute | `FILE_READ_DATA`, `+FILE_WRITE_DATA`, `+FILE_EXECUTE`; missing → `STATUS_ACCESS_DENIED` | doc (CreateFileMapping) |
| size 0 on an empty file | `ERROR_FILE_INVALID` | `STATUS_MAPPED_FILE_SIZE_ZERO` | doc (CreateFileMapping, ZwCreateSection) |
| size > file, writable protection | file extended to the size; `ERROR_DISK_FULL` if not possible | extended with `set_len` (zero-filled); `ENOSPC` → `STATUS_DISK_FULL` | doc |
| size > file, not writable | fails | `STATUS_SECTION_TOO_BIG` | doc (ZwCreateSection) |
| pagefile section | `INVALID_HANDLE_VALUE`/NULL file, size required, contents 0 | memfd of that size; no size → `STATUS_INVALID_PARAMETER_4` | doc; status: choice |
| existing name | handle to it at its own size, `ERROR_ALREADY_EXISTS` | `STATUS_OBJECT_NAME_EXISTS` with the existing object; file and size ignored | doc |
| name of another type | `ERROR_INVALID_HANDLE` | `STATUS_OBJECT_TYPE_MISMATCH` | doc |
| name lifetime | name removed when the handle count reaches 0, object lives while referenced | the namespace holds only handle-level objects, views hold only the core | doc (Life Cycle of an Object) |
| views outlive handles | "can be called in any order" | a view holds the core and the backing | doc |
| view access vs. section protection | `FILE_MAP_READ`/`WRITE`/`COPY`/`EXECUTE` compatibility lists | the table below; violation → `STATUS_SECTION_PROTECTION` | doc |
| handle access for a view | `FILE_MAP_WRITE` allows read-only, COW, read/write; `FILE_MAP_READ` read-only and COW; COW needs the same as read-only | the rule below; violation → `STATUS_ACCESS_DENIED` | doc (File Mapping Security) |
| offset alignment | Win32: must be a multiple of the granularity; Zw doc: rounded down | `SectionOffset` or `*BaseAddress` not 64 KiB aligned → `STATUS_MAPPED_ALIGNMENT` | docs conflict; choice |
| view size 0 | from the offset to the end of the section | the same, rounded up to a page | doc |
| view past the section | "all bytes must be within the maximum size" | `STATUS_INVALID_VIEW_SIZE` | doc; status: choice |
| requested base in use | fails | `STATUS_CONFLICTING_ADDRESSES`; never replaces a mapping | doc |
| unmap address | any address inside the view unmaps the whole view | the same; not a view → `STATUS_NOT_MAPPED_VIEW` | doc (ZwUnmapViewOfSection) |
| COW writes | private page, never written back, lost at unmap; protection becomes read/write | `MAP_PRIVATE`; the reported protection stays `WRITECOPY` (as D98 for images) | doc; reporting is a known difference |
| coherence | views of one file coherent; ReadFile/WriteFile not guaranteed coherent | one page cache: views, `pread` and `pwrite` all coherent (stronger) | doc |
| flush | writes dirty pages, no metadata, does not wait for the disk cache; 0 = to the end of the view | `sync_file_range(WAIT_BEFORE|WRITE|WAIT_AFTER)` on the file range | doc |
| VirtualProtect on a view | must be compatible with the view's map-time access | the view's map-time protection is its maximum | doc; exact bound: choice |
| VirtualQuery of a view | `MEM_MAPPED`, allocation base and protect of the view | the same, `MEM_COMMIT`, runs per protection | doc |
| truncating a mapped file | must unmap and close first | new size ≤ current size while a section or view exists → `STATUS_USER_MAPPED_FILE`; growing allowed | doc (SetEndOfFile, MmCanFileBeTruncated) |
| deleting a mapped file | data sections do not block delete; held open "with no sharing restrictions" | unlink proceeds; views keep the inode; sections take no part in sharing checks | doc (MmFlushImageSection, UnmapViewOfFile) |
| I/O error in a view | `EXCEPTION_IN_PAGE_ERROR` | guest-code `SIGBUS`/`BUS_ADRERR` → `STATUS_IN_PAGE_ERROR` | doc (Reading and Writing From a File View) |
| timestamps | may not be updated by view writes | whatever Linux does (mtime is updated on writeback) | doc allows it |

### Ownership

- **`sys::mm::Backing`** owns one host descriptor: a private `F_DUPFD_CLOEXEC`
  duplicate of the file object's descriptor, or a `memfd_create`
  (`MFD_CLOEXEC`) of the section size for pagefile sections. Its fields are
  private. Methods: create from a `&File` or a size, map a view into the guest
  (below), and `sync_range`. Every raw `mmap`, `ftruncate` (memfd only),
  `memfd_create` and `sync_file_range` lives in `sys`. The descriptor never
  becomes a handle value and never leaves `sys`. It is closed when the last
  `Arc<Backing>` drops. After `mmap` the kernel keeps its own file reference,
  so closing it could not break a view, but it is kept for flush and the
  truncation check.
- **The section object** (NT layer, `crates/nt-layer/src/sections.rs`) has two
  parts. `SectionCore` holds the `Arc<Backing>`, the exact byte size, the
  section protection, whether it is a file or pagefile section, and the file's
  device and inode. `SectionObject` holds `Arc<SectionCore>` and the
  optional full NT name. Handles hold `Object::Section(Arc<SectionObject>)`.
  The namespace holds `Weak<SectionObject>`, so a name disappears with the
  last handle, as on Windows. A view holds only `Arc<Backing>`, through the
  VA manager. So closing the creating file handle or every section handle
  never affects a live view. The section never holds `Arc<FileObject>`:
  that would delay delete-on-close and last-handle lock release beyond the
  last file handle, which Windows does not do.
- **The VA manager** (`crates/runtime/src/vm.rs`) owns views. A view is a
  `Region` of kind `Mapped` with a new `view: Option<View>`: a unique id, the
  backing (`H::Source`, an associated type of `Host`; `Arc<Backing>` in
  production and a test double in the mock), the section offset, shared or
  private, and the maximum protection. `vm.rs` stays free of NT-layer types.
- **Mapped-file registry**: `Arc<Mutex<HashMap<(dev, ino), Vec<Weak<Backing>>>>>`
  in the NT layer, like the existing range-lock list. A section registers its
  backing when it is created. A live entry, from either a handle or a view,
  marks the file as user-mapped. The lock is short and no syscall runs under
  it.

### Routing and locking

- `NtCreateSection` and `NtOpenSection` are `Broker` calls. They are object
  and namespace operations.
- `NtMapViewOfSection`, `NtUnmapViewOfSection` and `NtFlushVirtualMemory` are
  `Local`. They change or consult the address space.
- **Locks.** The NT-layer mutex and the VM mutex are never held together, in
  either order. `sys::mm`'s ownership ledger lock is taken only inside `sys`
  host calls, under the VM mutex, as today (VM → ledger). Locks used:
  1. **NT-layer mutex:** handles, objects, namespace. No host syscall in
     section code runs under it.
  2. **Per-inode I/O mutex (D95):** serializes section-time extension with
     truncation.
  3. **Registry mutex:** short, no syscalls.
  4. **VM mutex:** placement, `mmap`/`mprotect`/`munmap` and region
     bookkeeping. `mmap` without `MAP_POPULATE` reads no data.
  5. **No lock:** flush data work.
- **NtCreateSection** runs in three phases.
  - *Phase 1, under the NT lock.* Validate the arguments and the name. With
    `OBJ_OPENIF` and an existing name, open it and finish here (no data
    work). Otherwise resolve the file handle to its `Arc<FileObject>`,
    check its type and access, and return a new `Blocking::Section(op)`.
  - *Phase 2, without the NT lock, under the file's I/O mutex.* `fstat`,
    extension, `Backing` creation, registry insert.
  - *Phase 3, a new `Unblocked::Finish(prepared)`, under the NT lock again.*
    The gateway relocks and calls `NtLayer::finish_section`. It checks the
    name again: if a racing creator won, it opens that object with
    `STATUS_OBJECT_NAME_EXISTS` and drops ours (an extension already done
    stays done, as an extension by `SetEndOfFile` would). Then it inserts the
    handle and the name.

  `serves(tid)` is checked again in phase 3, as for late I/O.
- **NtMapViewOfSection**:
  1. Decode.
  2. Under the NT lock (`with_nt_layer`): resolve the handle, check its type,
     access and protection compatibility, and clone `Arc<Backing>`, the size
     and the protection. Release the lock.
  3. Probe the outputs: write the values just read back into `*BaseAddress`,
     `*ViewSize` and `*SectionOffset`. They are in/out, so this changes
     nothing. A fault is `STATUS_ACCESS_VIOLATION` before anything is mapped,
     as Windows probes its arguments first.
  4. Under the VM lock: place the view and map it, then insert the region.
  5. Release the VM lock and copy the reply out.
  6. If copy-out still fails (another thread unmapped the output page in
     between), relock the VM, unmap the view if the same view id is still
     there, and return `STATUS_ACCESS_VIOLATION`.

  A view therefore never survives without the guest having its address.
  Copy-out is not transactional, as elsewhere: a base written before a failed
  size write stays written.
- **Host mapping.** A view is one `mmap(addr, len, prot, MAP_SHARED or
  MAP_PRIVATE | MAP_FIXED_NOREPLACE, fd, offset)` that also inserts the range
  into the ledger under the ledger's write lock, as `map_fixed_noreplace` does.
  It is atomic: no anonymous reservation is replaced and nothing outside the
  VM's own placement is touched. `EEXIST` with no requested base tries the next
  granule (as `reserve(None)` does). With a requested base it is
  `STATUS_CONFLICTING_ADDRESSES`. The VM inserts the region only after the host
  call succeeds, and the insert cannot fail. So the VA manager and the
  guarded-copy ledger agree after every success and every failure.
- **Unmap.**
  1. Under the VM lock: `sys::mm::unmap` of the whole view (the ledger forgets
     it first, D92), then remove the region.
  2. Drop the removed `View` (and possibly the last `Arc<Backing>`, which
     closes its descriptor) after the lock is released.
  3. If `munmap` fails, which cannot happen for a whole range we mapped, the
     region stays in the VM, so its range is never reused. The ledger has
     already forgotten it, so guarded copies refuse it. The call returns
     `STATUS_NO_MEMORY` and logs. This is the existing `release` rule.
- **Flush.** Under the VM lock, resolve the view, clone its backing and compute
  the file range. Release the lock. Then call `Backing::sync_range` inside the
  dispatcher's `blocked()` wrapper, so process exit can park the thread
  (D72, D95).
- **File position.** Nothing here reads or writes `FileObject.position`.
  `mmap`, `ftruncate` and `sync_file_range` do not change the host offset,
  and minwine's reads and writes are positional anyway. Mapping, extension and
  flush therefore leave the position unchanged (tested).
- **Process exit** needs nothing new. Dirty shared pages are in the page cache
  and reach the file without a flush, as Windows writes them lazily.

### ABI additions

Appended to `nt_types::SYSCALLS`. 75 is the last number in use; 39, 60 and 61
stay retired:

| nr | syscall | class | argc |
|---:|---|---|---:|
| 76 | NtCreateSection | Broker | 7 |
| 77 | NtOpenSection | Broker | 3 |
| 78 | NtMapViewOfSection | Local | 10 |
| 79 | NtUnmapViewOfSection | Local | 2 |
| 80 | NtFlushVirtualMemory | Local | 4 |

- `NtRequest::CreateSection { handle_out, access, object, max_size:
  Option<u64>, protection, attributes, file }` and `NtRequest::OpenSection {
  handle_out, access, object }`. `MaximumSize` is read as a `LARGE_INTEGER`
  when non-NULL; a negative value is treated as too big.
- `LocalRequest::MapViewOfSection { section, process, base_ptr, base,
  zero_bits, offset_ptr: Option, offset, size_ptr, size, inherit,
  allocation_type, protect }` (`CommitSize` is decoded and ignored, the doc
  says it matters only for pagefile `SEC_RESERVE`),
  `LocalRequest::UnmapViewOfSection { process, base }` and
  `LocalRequest::FlushVirtualMemory { process, base_ptr, base, size_ptr, size,
  io_status }`.
- Pointer rules are the gate's (abi.md): unreadable in/out values →
  `STATUS_ACCESS_VIOLATION` at decode; a handle, `PVOID`, `SIZE_T`,
  `LARGE_INTEGER` or `IO_STATUS_BLOCK` pointer not 8-aligned →
  `STATUS_DATATYPE_MISALIGNMENT` (D45). The handle out of create and open
  uses the existing orphan rule: a failed copy-out closes the new handle.
  That drops the object if nothing else holds it.
- Constants for `nt-types`: `SECTION_QUERY` 0x1, `SECTION_MAP_WRITE` 0x2,
  `SECTION_MAP_READ` 0x4, `SECTION_MAP_EXECUTE` 0x8, `SECTION_EXTEND_SIZE`
  0x10, `SECTION_MAP_EXECUTE_EXPLICIT` 0x20, `SECTION_ALL_ACCESS` 0xF001F;
  `FILE_MAP_COPY` 1, `FILE_MAP_WRITE` 2, `FILE_MAP_READ` 4, `FILE_MAP_EXECUTE`
  0x20, `FILE_MAP_ALL_ACCESS` 0xF001F, `FILE_MAP_LARGE_PAGES` 0x2000_0000,
  `FILE_MAP_TARGETS_INVALID` 0x4000_0000; `SEC_IMAGE` 0x100_0000,
  `SEC_RESERVE` 0x400_0000, `SEC_COMMIT` 0x800_0000, `SEC_NOCACHE`
  0x1000_0000, `SEC_WRITECOMBINE` 0x4000_0000, `SEC_LARGE_PAGES` 0x8000_0000,
  `SEC_IMAGE_NO_EXECUTE` 0x1100_0000; `ViewShare` 1, `ViewUnmap` 2;
  `MEM_REPLACE_PLACEHOLDER` 0x4000; the statuses `INVALID_VIEW_SIZE`
  0xC000001F, `INVALID_FILE_FOR_SECTION` 0xC0000020, `SECTION_TOO_BIG`
  0xC0000040, `SECTION_PROTECTION` 0xC000004E, `NOT_MAPPED_DATA` 0xC0000088,
  `MAPPED_FILE_SIZE_ZERO` 0xC000011E, `TOO_MANY_OPENED_FILES` 0xC000011F,
  `IO_DEVICE_ERROR` 0xC0000185, `MAPPED_ALIGNMENT` 0xC0000220,
  `USER_MAPPED_FILE` 0xC0000243, `INVALID_PARAMETER_6`/`_8`/`_9`
  0xC00000F4/F6/F7.
- **Section generic mapping:** read → `STANDARD_RIGHTS_READ | SECTION_QUERY |
  SECTION_MAP_READ`; write → `STANDARD_RIGHTS_WRITE | SECTION_MAP_WRITE`;
  execute → `STANDARD_RIGHTS_EXECUTE | SECTION_MAP_EXECUTE`; all →
  `SECTION_ALL_ACCESS`. Valid bits: `SECTION_ALL_ACCESS |
  SECTION_MAP_EXECUTE_EXPLICIT` and the standard rights; `SYNCHRONIZE` is not
  a section right (File Mapping Security). `NtDuplicateObject` uses this
  mapping explicitly; the generic file fallback in `objects.rs` must not
  apply to sections. The exact mapping is a Windows check.
- `docs/abi.md` lists the numbers as allocated by D170. They enter the main
  table when Task 16 implements them.

### Exact behaviour per call

Checks run in the order listed. The first failure wins.

**NtCreateSection** (1 `SectionHandle`, 2 `DesiredAccess`, 3
`ObjectAttributes`, 4 `MaximumSize`, 5 `SectionPageProtection`, 6
`AllocationAttributes`, 7 `FileHandle`):

1. Pointers as above. Object attributes and name follow the event rules
   (`waits::object_name`, D74, D75).
2. Attributes:
   - an unknown bit, or no bit at all → `STATUS_INVALID_PARAMETER_6`;
   - `SEC_COMMIT` combined with `SEC_RESERVE` → `STATUS_INVALID_PARAMETER_6`;
   - `SEC_IMAGE`, `SEC_IMAGE_NO_EXECUTE`, `SEC_RESERVE`, `SEC_LARGE_PAGES`,
     `SEC_NOCACHE` or `SEC_WRITECOMBINE` → `STATUS_NOT_SUPPORTED` (moved,
     fail visibly). kernelbase supplies `SEC_COMMIT` when the caller gives
     none (CreateFileMapping).
3. Protection must be exactly one of `PAGE_READONLY`, `READWRITE`,
   `WRITECOPY`, `EXECUTE`, `EXECUTE_READ`, `EXECUTE_READWRITE`,
   `EXECUTE_WRITECOPY`. `NOACCESS`, a modifier or a combination →
   `STATUS_INVALID_PAGE_PROTECTION`.
4. A name that exists:
   - without `OBJ_OPENIF` → `STATUS_OBJECT_NAME_COLLISION`;
   - another type → `STATUS_OBJECT_TYPE_MISMATCH`;
   - otherwise a handle to the existing section, granted the mapped
     `DesiredAccess`, status `STATUS_OBJECT_NAME_EXISTS`. The file and size
     arguments are not examined.
5. File handle:
   - NULL → pagefile;
   - a pseudo handle or a non-file object → `STATUS_OBJECT_TYPE_MISMATCH`;
   - a bad or stale value → `STATUS_INVALID_HANDLE`;
   - a directory, std stream or `\Device\Null` →
     `STATUS_INVALID_FILE_FOR_SECTION`;
   - granted access short of the protection's need (table above) →
     `STATUS_ACCESS_DENIED`.
6. Size, pagefile:
   - absent or 0 → `STATUS_INVALID_PARAMETER_4`;
   - above the guest range (`0x4000_0000_0000` bytes), or overflowing page
     rounding → `STATUS_SECTION_TOO_BIG`.

   Size, file (absent or 0 means the file size):
   - an empty file then → `STATUS_MAPPED_FILE_SIZE_ZERO`;
   - larger than the file with a non-writable protection →
     `STATUS_SECTION_TOO_BIG`;
   - larger than the file with `READWRITE` or `EXECUTE_READWRITE` → extend
     the file; `ENOSPC` → `STATUS_DISK_FULL`, `EFBIG` or above `i64::MAX` →
     `STATUS_SECTION_TOO_BIG`.
7. Host failures: `EMFILE`/`ENFILE` from the duplicate or memfd →
   `STATUS_TOO_MANY_OPENED_FILES`; `ENOMEM` → `STATUS_NO_MEMORY`. Then handle
   insertion (`STATUS_INSUFFICIENT_RESOURCES` when the table is full; the
   prepared section is dropped), then the name, then `STATUS_SUCCESS`.
8. Not emulated: `STATUS_FILE_LOCK_CONFLICT`. Our byte-range locks are
   per-process and mapped access ignores them.

**NtOpenSection**: name required (none → `STATUS_OBJECT_PATH_SYNTAX_BAD`, as
`NtOpenEvent`); not found → `STATUS_OBJECT_NAME_NOT_FOUND`; another type →
`STATUS_OBJECT_TYPE_MISMATCH`; granted = mapped access (no security
descriptors, so it always succeeds).

**NtMapViewOfSection** (1 section, 2 process, 3 base, 4 zero bits, 6 offset,
7 view size, 8 inherit, 9 allocation type, 10 protection):

1. Process not `-1` → `STATUS_INVALID_HANDLE`. This matches the other
   `Local` memory calls; real process handles come with M9 (D98).
2. Section handle:
   - bad or stale → `STATUS_INVALID_HANDLE`;
   - pseudo or wrong type → `STATUS_OBJECT_TYPE_MISMATCH`.
3. Inherit not 1 or 2 → `STATUS_INVALID_PARAMETER_8`. It is recorded only:
   there are no child processes.
4. Allocation type:
   - `MEM_TOP_DOWN` is accepted as a placement hint and ignored, as
     `NtAllocateVirtualMemory` already does;
   - `MEM_LARGE_PAGES` or `MEM_REPLACE_PLACEHOLDER` → `STATUS_NOT_SUPPORTED`;
   - `MEM_RESERVE` or any other bit → `STATUS_INVALID_PARAMETER_9`.
5. Protection must be one of the seven values of `NtCreateSection`; anything
   else (`NOACCESS` and modifiers included) → `STATUS_INVALID_PAGE_PROTECTION`.
6. Handle access: `READONLY` or `WRITECOPY` needs `SECTION_MAP_READ` or
   `SECTION_MAP_WRITE`; `READWRITE` needs `SECTION_MAP_WRITE`; an `EXECUTE_*`
   value also needs `SECTION_MAP_EXECUTE` or `SECTION_MAP_EXECUTE_EXPLICIT`.
   Missing → `STATUS_ACCESS_DENIED`.
7. Compatibility with the section protection (allowed views; anything else is
   `STATUS_SECTION_PROTECTION`):

   | section | allowed views |
   |---|---|
   | `READONLY`, `WRITECOPY` | `READONLY`, `WRITECOPY` |
   | `READWRITE` | `READONLY`, `WRITECOPY`, `READWRITE` |
   | `EXECUTE` | `EXECUTE` |
   | `EXECUTE_READ`, `EXECUTE_WRITECOPY` | `READONLY`, `WRITECOPY`, `EXECUTE`, `EXECUTE_READ`, `EXECUTE_WRITECOPY` |
   | `EXECUTE_READWRITE` | all seven |

8. Zero bits as `NtAllocateVirtualMemory` (`local::zero_bits_limit`), but a
   bad value is `STATUS_INVALID_PARAMETER_4`.
9. Offset (NULL means 0) not a multiple of 64 KiB, or a nonzero base not a
   multiple of 64 KiB → `STATUS_MAPPED_ALIGNMENT`.
10. Base or end outside the guest range → `STATUS_INVALID_PARAMETER`, as
    `NtAllocateVirtualMemory`.
11. Let `S` be the section size rounded up to a page. An offset at or beyond
    `S` → `STATUS_INVALID_VIEW_SIZE`. Size 0 → `S - offset`; otherwise the
    size rounded up to a page, where overflow, or offset + size > `S`, →
    `STATUS_INVALID_VIEW_SIZE`.
12. Output probe (above), then placement:
    - a requested base in use → `STATUS_CONFLICTING_ADDRESSES`;
    - no room → `STATUS_NO_MEMORY`;
    - a placement above the zero-bits limit is undone → `STATUS_NO_MEMORY`.
13. Host `mmap` failure: `EACCES` or `EPERM` (for example `PROT_EXEC` on a
    `noexec` mount) → `STATUS_ACCESS_DENIED`; `ENOMEM` → `STATUS_NO_MEMORY`.
14. Success writes the base, the size and the offset (unchanged), status
    `STATUS_SUCCESS`.

The view:
- **Host mapping:** `MAP_SHARED`, except `MAP_PRIVATE` for `WRITECOPY` and
  `EXECUTE_WRITECOPY`. Host protection: read-only, `+write` for `READWRITE`
  and the copy-on-write values, `+exec` for `EXECUTE_*`. `PAGE_EXECUTE` is
  host `PROT_EXEC`.
- **VA manager record:** allocation protection = the requested protection;
  every page committed with it; maximum = that protection.
- **Partial last page:** the bytes past the section size in its last page
  read as zero (Linux zero-fills past end of file within a page). Write-backs
  past the size are not kept, as on Windows.

**NtUnmapViewOfSection**:
- process not `-1` → `STATUS_INVALID_HANDLE`;
- an address inside a view → the whole view is unmapped, `STATUS_SUCCESS`;
- an image region → `STATUS_NOT_SUPPORTED` (images are the loader's; their
  unmap is out of scope);
- anything else (free, private, NULL, outside the range) →
  `STATUS_NOT_MAPPED_VIEW`.

**NtFlushVirtualMemory**:
- process not `-1` → `STATUS_INVALID_HANDLE`.
- The base is rounded down and the size up to a page. A size of 0, or a range
  past the view's end, means to the end of the view.
- Address in a view:
  - shared file view → `sync_range`;
  - copy-on-write or pagefile view → nothing to write;
  - result: `STATUS_SUCCESS`, the rounded base and size written back,
    `IO_STATUS_BLOCK` = {`STATUS_SUCCESS`, 0}; an I/O error from
    `sync_file_range` → `STATUS_IN_PAGE_ERROR`.
- Image region → `STATUS_SUCCESS`, nothing written (images are copy-on-write).
- Private or free memory → `STATUS_NOT_MAPPED_DATA`.
- Outside the guest range → `STATUS_INVALID_PARAMETER_2`.

**Existing calls on views**:
- `NtProtectVirtualMemory` must stay within the view's maximum, by read,
  write and execute rights. A shared view cannot take `WRITECOPY`: the host
  cannot turn shared pages private, so that is `STATUS_NOT_SUPPORTED`, failing
  visibly. A copy-on-write view cannot take `READWRITE`. Outside the maximum →
  `STATUS_SECTION_PROTECTION`. Old protection and rounding are unchanged.
- `NtFreeVirtualMemory` on a view (release or decommit) →
  `STATUS_INVALID_PARAMETER`, as for image regions today (`local::free`).
- `NtAllocateVirtualMemory` `MEM_COMMIT` inside a view with a protection
  within the maximum succeeds as a protection change and keeps the data.
  Outside the maximum → `STATUS_SECTION_PROTECTION`. `MEM_RESERVE` there →
  `STATUS_CONFLICTING_ADDRESSES` (the VM already refuses).
- `NtQueryVirtualMemory`: `MEM_MAPPED`, `MEM_COMMIT`, the view's base and
  allocation protection, `RegionSize` = the run of equal protection inside
  the view. A written copy-on-write page keeps reporting `PAGE_WRITECOPY`
  (D98's rule extended to views; Windows reports `PAGE_READWRITE`). Tracking
  first writes, for example from `/proc/self/pagemap`, is deferred until a
  program needs it.
- Section handles: `NtQueryObject` gives type `Section`, the full name or an
  empty one, and the basic information. `NtClose` drops the handle only. Waits,
  file I/O and the file information calls on a section →
  `STATUS_OBJECT_TYPE_MISMATCH`.
- **Truncation:** `FileEndOfFileInformation` or `FileAllocationInformation`
  with a new size ≤ the current size, while the registry has a live backing
  for the inode → `STATUS_USER_MAPPED_FILE`. The check runs in the blocking
  I/O phase under the inode's I/O mutex, so it is atomic with section-time
  extension.
- **Delete:** delete, delete-on-close and POSIX delete are unchanged. Linux
  keeps the inode for the views.
- **Guest faults:** a guest-code `SIGBUS` with `BUS_ADRERR` (a page past the
  end of a file truncated outside minwine, or a memfd/tmpfs out of space)
  becomes `STATUS_IN_PAGE_ERROR` with three parameters: access kind, address,
  and `STATUS_IO_DEVICE_ERROR`. This extends D76's translation; other `SIGBUS`
  codes stay access violations. A guarded host copy that hits it still returns
  `STATUS_ACCESS_VIOLATION` (D92), a known difference reachable only by
  external truncation.

### Win32 wrappers (Task 17)

- **CreateFileMappingW**:
  - `INVALID_HANDLE_VALUE` → NULL file handle (pagefile). A NULL handle passes
    through as NULL.
  - The low protection bits are split from the `SEC_*` bits; `SEC_COMMIT` is
    added when no `SEC_*` bit is given.
  - Desired access: `STANDARD_RIGHTS_REQUIRED | SECTION_QUERY |
    SECTION_MAP_READ`, plus `SECTION_MAP_WRITE` for the read/write protections
    and `SECTION_MAP_EXECUTE` for the execute ones. This is "requests access
    with the protection that flProtect specifies", and makes
    `MapViewOfFile(FILE_MAP_WRITE)` of a `PAGE_READONLY` mapping fail with
    `ERROR_ACCESS_DENIED`.
  - `OBJ_OPENIF`, `OBJ_INHERIT` from `lpAttributes`, names through the event
    helpers (`Global\`/`Local\`, D75), size `(hi << 32) | lo`, NULL when 0.
  - Result: `STATUS_OBJECT_NAME_EXISTS` → the handle with `ERROR_ALREADY_EXISTS`;
    plain success → the handle with last error 0; failure → NULL with
    `RtlNtStatusToDosError`.
- **CreateFileMappingA** converts the name with the ANSI code page, as the
  other A wrappers do.
- **OpenFileMappingA/W**: `FILE_MAP_COPY` is treated as `FILE_MAP_READ` (doc);
  a NULL name is handled as `OpenEvent` does.
- **MapViewOfFile(Ex)**:
  - `FILE_MAP_COPY` → `WRITECOPY`; else `FILE_MAP_WRITE` or
    `FILE_MAP_ALL_ACCESS` → `READWRITE`; else `FILE_MAP_READ` → `READONLY`.
    `FILE_MAP_EXECUTE` selects the `EXECUTE_*` form. No read, write or copy
    bit → `ERROR_INVALID_PARAMETER`.
  - `FILE_MAP_LARGE_PAGES` → `MEM_LARGE_PAGES` (`ERROR_NOT_SUPPORTED`).
    `FILE_MAP_TARGETS_INVALID` is accepted and ignored: minwine has no CFG.
  - `ViewShare`, offset `(hi << 32) | lo`, the requested base.
- **UnmapViewOfFile** and **FlushViewOfFile** pass through. `FlushViewOfFile`
  treats `STATUS_NOT_MAPPED_DATA` as success.
- **Error codes:** `rtl::error` gains the new statuses. The values expected
  are `MAPPED_ALIGNMENT` → 1132, `USER_MAPPED_FILE` → 1224,
  `MAPPED_FILE_SIZE_ZERO` → 1006, `INVALID_VIEW_SIZE` → 5,
  `INVALID_FILE_FOR_SECTION` → 193, `NOT_MAPPED_DATA` → 487,
  `SECTION_TOO_BIG` → 8, `TOO_MANY_OPENED_FILES` → 4; for
  `SECTION_PROTECTION` and the `INVALID_PARAMETER_n` values, Windows' code.
  Each is checked against the oracle by `ntdll_rtl`, as every table entry is.

### Tests

| level | what | proves |
|---|---|---|
| nt-layer unit (`VecMemory`) | create file/pagefile/named sections; every status of the create and open lists; null, bad, stale, pseudo and wrong-type file and section handles; access and protection matrices; size 0, empty file, overflow, too big, extension; `OBJ_OPENIF` and collision; name gone after the last handle with a core still held; duplicate mapping and `SAME_ACCESS`; `NtQueryObject`; close; orphaned handle copy-out; misaligned and unreadable pointers; `USER_MAPPED_FILE` with a handle, with only a view (a held backing), and after both go | object, access and status logic |
| runtime unit (mock `Host`) | map/unmap/flush/protect/query/free bookkeeping; every map status; placement, conflict and zero-bits rollback; probe failure maps nothing; late copy-out failure unmaps exactly that view id; failed host map changes nothing; munmap failure keeps the region; views as their own allocations | VA manager and ledger agree |
| sys native | two views of one backing see each other's writes; `pread` sees view writes and a view sees `pwrite`; `MAP_PRIVATE` writes stay private and unwritten pages follow the file; memfd sharing; `sync_range`; host offset unchanged; `NOREPLACE` refuses an occupied range; ledger covers views exactly; guarded copies into views | real sharing, no byte-copy stand-in |
| guest `k32_file_mapping` (oracle) | two views see writes; read-only view write faults; COW isolation and file unchanged; offsets and size-0 views; invalid handles and flags; closing file and mapping handles with a live view; unmap errors; VirtualQuery fields; file contents after flush and close; unchanged file position; named create/open, `ERROR_ALREADY_EXISTS`, type mismatch; pagefile sharing between two views; extension; `ERROR_USER_MAPPED_FILE` | Win32 behaviour, effects seen through another view or the file |
| guest self-check (`oracle = no`) | every line where the oracle differs from this entry, and the Windows checks once observed | Windows over Wine (D49) |
| corpus | rerun all 19 cases; each mapping failure recorded in the ledger | no remaining mapping blocker |

### Windows checks (question 2)

Until a Windows run says otherwise, the rules above stand:

- `STATUS_MAPPED_ALIGNMENT` versus rounding for unaligned offsets and bases;
- the status of a view past the section, and of a pagefile section without a
  size;
- the exact `VirtualProtect` bound: the view's protection or the section's,
  and `WRITECOPY` on a shared view;
- `NtFreeVirtualMemory` and `MEM_COMMIT` on views;
- `FlushViewOfFile` on private memory, and a flush range past the view;
- `MapViewOfFile` with `FILE_MAP_EXECUTE` alone or 0;
- the granted access of `CreateFileMapping`'s handle, and the section generic
  mapping (`NtQueryObject` type information);
- `PAGE_NOACCESS` and `PAGE_EXECUTE` sections and views;
- the parameter-numbered statuses;
- the Win32 codes of `SECTION_PROTECTION` and `SECTION_TOO_BIG`.

None of these is a host-mapping or lifetime choice. Each changes one status or
one check.

### Resource note

Each live backing holds one host descriptor: a section, or the views of an
unmapped section, until the last view goes. This is the same limit open
file handles already have. `EMFILE` surfaces as
`STATUS_TOO_MANY_OPENED_FILES`. Raising the soft `RLIMIT_NOFILE` is a
separate CLI decision, not taken here.

### Questions for the user

1. **Scope moves** (above): the five Nt calls from `later` to M8, and the
   NUMA, FromApp, `2`/`3` and `Ex` Win32 variants from M8 to `later`.
   Recommended: approve.
2. **A Windows run** of a small probe for the Windows checks, as was done for
   the MSVC fixtures (D167), before Task 17 records goldens. Recommended: yes.
   Without it, the rules above stand and the items stay listed as open.
3. **D170 itself.** Recommended: approve before Task 16 starts.

### Sources (Microsoft Learn, retrieved 2026-11-04)

- CreateFileMappingW: https://learn.microsoft.com/en-us/windows/win32/api/memoryapi/nf-memoryapi-createfilemappingw
- MapViewOfFileEx: https://learn.microsoft.com/en-us/windows/win32/api/memoryapi/nf-memoryapi-mapviewoffileex
- UnmapViewOfFile: https://learn.microsoft.com/en-us/windows/win32/api/memoryapi/nf-memoryapi-unmapviewoffile
- FlushViewOfFile: https://learn.microsoft.com/en-us/windows/win32/api/memoryapi/nf-memoryapi-flushviewoffile
- OpenFileMappingW: https://learn.microsoft.com/en-us/windows/win32/api/memoryapi/nf-memoryapi-openfilemappingw
- File Mapping Security and Access Rights: https://learn.microsoft.com/en-us/windows/win32/memory/file-mapping-security-and-access-rights
- Reading and Writing From a File View: https://learn.microsoft.com/en-us/windows/win32/memory/reading-and-writing-from-a-file-view
- MEMORY_BASIC_INFORMATION: https://learn.microsoft.com/en-us/windows/win32/api/winnt/ns-winnt-memory_basic_information
- VirtualProtect: https://learn.microsoft.com/en-us/windows/win32/api/memoryapi/nf-memoryapi-virtualprotect
- VirtualFree: https://learn.microsoft.com/en-us/windows/win32/api/memoryapi/nf-memoryapi-virtualfree
- SetEndOfFile: https://learn.microsoft.com/en-us/windows/win32/api/fileapi/nf-fileapi-setendoffile
- ZwCreateSection: https://learn.microsoft.com/en-us/windows-hardware/drivers/ddi/wdm/nf-wdm-zwcreatesection
- ZwMapViewOfSection: https://learn.microsoft.com/en-us/windows-hardware/drivers/ddi/wdm/nf-wdm-zwmapviewofsection
- ZwUnmapViewOfSection: https://learn.microsoft.com/en-us/windows-hardware/drivers/ddi/wdm/nf-wdm-zwunmapviewofsection
- MmCanFileBeTruncated: https://learn.microsoft.com/en-us/windows-hardware/drivers/ddi/ntifs/nf-ntifs-mmcanfilebetruncated
- MmFlushImageSection: https://learn.microsoft.com/en-us/windows-hardware/drivers/ddi/ntifs/nf-ntifs-mmflushimagesection
- Life Cycle of an Object: https://learn.microsoft.com/en-us/windows-hardware/drivers/kernel/life-cycle-of-an-object
- Section Objects and Views: https://learn.microsoft.com/en-us/windows-hardware/drivers/kernel/section-objects-and-views

The `SEC_*`, `SECTION_*` and `FILE_MAP_*` values are the SDK's `winnt.h`
interface constants. No code or table was taken from any other runtime.

## D171. Implementing D170: the refinements Task 16 needed (M8b Task 16)

Recorded on 2026-11-04 with the Task 16 code, for the user's review. **Approved
by the user on 2026-11-04.** D170 is implemented as written; these points are where it left a detail open or
where the code had to choose. None changes a host-mapping, lifetime or
locking rule of D170.

- **Where the code lives.** `nt_types::section` (rights, generic mapping,
  `SEC_*`, `FILE_MAP_*`), `nt_abi` (`NtRequest::CreateSection`/`OpenSection`,
  `LocalRequest::MapViewOfSection(MapView)`, `UnmapViewOfSection`,
  `FlushVirtualMemory`), `nt_layer::sections` (objects, the three create
  phases, the registry, `NtLayer::view_grant` for map steps 2 to 7),
  `sys::mm::Backing`, `runtime::vm` (`Host::Source`, `Host::source`,
  `Host::map_view`, `Host::sync_view`; `Vm::map_view`, `view_at`,
  `unmap_view`), `runtime::local` (map steps 8 to 13, unmap and flush plans,
  the view protection bound) and `runtime::dispatch` (the call order and
  locks). The shared namespace becomes one map of weak entries of either
  kind (`waits::Named`), so events, mutexes, semaphores and sections collide
  and mismatch with each other as D170 requires.
- **Phase 3 re-checks the name with phase 1's rules.** A racing creator's
  name is `STATUS_OBJECT_NAME_COLLISION` without `OBJ_OPENIF`, a type
  mismatch for another type, otherwise its object with
  `STATUS_OBJECT_NAME_EXISTS`. D170 named only the last case.
- **Granted access is masked to the section's valid bits**
  (`SECTION_ALL_ACCESS | SECTION_MAP_EXECUTE_EXPLICIT`, standard rights
  included) after the generic mapping, at create, open and duplicate. So a
  `SYNCHRONIZE` request is dropped rather than granted. The exact Windows
  behaviour stays in D170's Windows checks.
- **A wait on a section is `STATUS_OBJECT_TYPE_MISMATCH` before any access
  check**, as D170's "waits on a section" line says; a section handle never
  holds `SYNCHRONIZE`, which would otherwise give `STATUS_ACCESS_DENIED`.
- **Map step 10's end check follows step 11.** The end of a view at a
  requested base is known only after its size; a base outside the range is
  still refused at step 10.
- **The file-size checks of create run on the file's `fstat` before the
  descriptor is duplicated**, so `STATUS_MAPPED_FILE_SIZE_ZERO` and
  `STATUS_SECTION_TOO_BIG` come before any `EMFILE` (D170's step order).
  An extension stays done if the duplicate then fails.
- **Closing the last section handle closes the backing's duplicate under
  the NT-layer lock**, as closing a file handle already closes its
  descriptor. `close` of a duplicate never blocks; every other host call of
  the section code runs outside the lock, and views drop their backing only
  after the VM lock is released (the dispatcher also holds a reference
  across the VM lock while mapping).
- **`SIGBUS` with `BUS_ADRERR` in guest code is `STATUS_IN_PAGE_ERROR`**
  with the parameters access kind, address and `STATUS_IO_DEVICE_ERROR`,
  so the exception record carries three parameters (D170, extending D76).
- **Isolated dispatcher tests without the in-process gateway answer
  `NtMapViewOfSection` with `STATUS_NOT_SUPPORTED`.** Production always has
  it (D93).
- **Guest cases.** The pinned oracle (wine-11.20, D17) is not installed;
  wine-11.21 is. Goldens therefore cannot be recorded, and none is written
  by hand. `ntdll_section` prints every value, ready for goldens, and also
  checks each against the documented one (`oracle = no` until goldens
  exist). `ntdll_section_selfcheck` holds D170's choices. An informal run
  under the unpinned wine-11.21 (not an oracle recording) passed
  `ntdll_section` and differed from D170 in `ntdll_section_selfcheck` on:
  the status of an offset at the section's end (`INVALID_PARAMETER`),
  inherit 0 (accepted), `MEM_RESERVE` and `PAGE_NOACCESS` views, a
  read-write view of a read-only section (mapped), a pagefile section
  without a size (`INVALID_PARAMETER`), a `PAGE_NOACCESS` section
  (accepted), `SEC_COMMIT | SEC_RESERVE` and no attributes
  (`INVALID_PARAMETER`), the protection bound of views (`WRITECOPY` on a
  shared view accepted, others `INVALID_PAGE_PROTECTION`), `MEM_COMMIT`
  read-write in a read-only view, the flush of a range past a view and of
  private memory, and the flush `IO_STATUS_BLOCK` (left unwritten). These
  are Wine's behaviour, not Windows'; D170's Windows checks stay open.

## D172. The oracle follows the installed Wine (M8b, user decision)

Recorded on 2026-11-04. **Decided by the user on 2026-11-04:** "follow
whatever version the system is using". The user first proposed moving the
pin from wine-11.20 to wine-11.21; that proposal was replaced by this rule
before it was implemented. This decision supersedes the pin in D17 and the
refusal in `xtask oracle` that enforced it. D170 still holds: Wine is an
oracle for conformance goldens, not the reference for Windows behaviour.

- `xtask oracle` no longer requires a particular Wine. It runs the `wine`
  it finds (or `$WINE`) and prints its `wine --version`.
- Every case the command records writes `expected/wine-version`, one line
  holding that version. A golden therefore states the Wine that made it.
- Goldens are re-recorded under the installed Wine. Any golden whose
  stdout, stderr, exit or work files change is listed in the execution
  record and reviewed before it is committed.
- Because the version is no longer fixed, a later Wine upgrade can change
  goldens. The version file in each case's `expected/` shows where a change
  came from.
- The benchmark runner keeps its own pins (D101: wine-11.20 and GE-Proton
  11-7). This decision does not change them. Whether they follow the
  installed Wine too is an open question for the user.
- Cases marked `oracle = no` stay `oracle = no`. Their self-checks test
  the Windows rule, not Wine's output.

## D173. Windows probe results and the D170 amendments

Recorded on 2026-11-04, initially as a draft. **Approved by the user on
2026-11-04, including format-2 amendments 24-28 and the recommended choices
2(b), 11 as stated, and 16(a).** These rules amend D170/D171 for Task 17.
K1/K2/K3 follow Server 2025, as separately selected earlier. No code, api
file or test changed during evidence review; implementation follows this
approval. Inference/choice parts remain explicitly distinguished from
observations, and the Windows 10 run remains deferred.

### The evidence

GitHub Actions run 41885209361 of `file-mapping-probe` (manual dispatch) at
`e15e9ca`. The text files of both jobs are kept byte for byte in
`tests/windows-probes/file_mapping/results/run-41885209361/` (`probe.exe` is
not), with normalised copies, their diff and a condensed `3.protect` matrix
in `normalised/` (see the README there).

| job | OS | build | ntdll | exit | lines |
|---|---|---|---|---|---|
| windows-latest | Windows Server 2025 Datacenter 24H2 | 26100.33674 | 10.0.26100.33648 | 0 | 829 |
| windows-2022 | Windows Server 2022 Datacenter 21H2 | 20348.5761 | 10.0.20348.5622 | 0 | 829 |

Both print `END groups=25 nonzero=0` and nothing on stderr. After
normalising addresses and handle values, 25 `CHECK` lines differ between the
two kernels: 17 are behaviour (section "The two kernels"), 8 are address
space layout or object counters. Every other line is identical, so unless a
line below names a kernel, both kernels printed it.

The probe is the only evidence here. Microsoft Learn was not fetched for this
entry. Wine was not run and is not evidence.

**Repeat evidence, 2026-11-04:** run 41898703427 at `d8e845f` repeats the
same probe source SHA-256 on the same two runner images and ntdll versions.
Both jobs exit 0, stderr is empty, and each stdout again has 829 lines with
`END groups=25 nonzero=0`. Archived text and comparisons are under
`tests/windows-probes/file_mapping/results/run-41898703427/`. The only
repeat differences are addresses, free-region sizes and object counters;
the 256 protection rows and K1/K2/K3 results reproduce. The invalid
`p2_free` case is still excluded; no new coverage or Windows 10 evidence is
added. This corroborates the evidence without approving these amendments.

**One case is not valid.** `9.nt_unmap: case=p2_free` unmapped the probe's own
view, not free memory: the "free" address came from `free_area` before the
view was mapped, the view was placed there, and the line's `q.state=0x10000`
shows the view gone. That case says nothing about free memory.

### Summary

Counting each D170/D171 rule the probe reaches once (a row of the
Windows-status table or one rule of the per-call lists, split where the
probe splits it): **37 agree, 23 contradict, 3 agree with one kernel only,
and about 18 are not covered.** The probe also answers 9 points D170 is
silent on.

The main contradictions: NOACCESS and modifier views (items 8, 9, 3), the
flush statuses (item 5), `NtFreeVirtualMemory` on a view (item 4), the
`MapViewOfFile` access translation (item 6), the section's valid access bits
and the open/wait access checks (item 7), the plain `INVALID_PARAMETER` where
D170 chose numbered statuses (item 9), and the view-size check against the
exact section size (item 2).

### The ten Windows checks

1. **Alignment: agrees, both kernels.** An offset not a multiple of 64 KiB
   (`1.nt_offset off_in=0x1000`, `0x10`, `0xFFFF`, `0x8000`) and a base not a
   multiple of 64 KiB (`1.nt_base base_in=free64k+0x1000`, `+0x10`, `+0x8000`)
   give `status=0xC0000220(MAPPED_ALIGNMENT)`; Win32 gives
   `err=1132(MAPPED_ALIGNMENT)` (`1.w32_offset`, `1.w32_base`). No rounding.
   On failure `base`, `size` and `off_out` are left as given.
2. **View past the section: status agrees, the bound contradicts.**
   - `INVALID_VIEW_SIZE` for an offset at or past the end
     (`2.nt_past_end section=pagefile:0x20000:READWRITE off_in=0x20000
     size_in=0x0`; `pagefile:0x21000 off_in=0x30000`) and for a range past it
     (`pagefile:0x21000 off_in=0x20000 size_in=0x2000`, `size_in=0x21001`).
     Win32 `err=5(ACCESS_DENIED)` (`2.w32_past_end`). Size 0 maps the rest
     (`off_in=0x20000 size_in=0x0 -> size=0x1000`). These agree.
   - **Contradicts:** for a file section of 0x20800 bytes,
     `size_in=0x20800` maps (`size=0x21000`) but `size_in=0x21000` is
     `INVALID_VIEW_SIZE`, and so is `off_in=0x20000 size_in=0x1000`. Windows
     checks offset + requested size against the exact section size; D170
     step 11 checks it against the size rounded up to a page.
   - Pagefile section without a size: `2.nt_pagefile_nosize` NULL and 0 give
     `0xC00000F2(INVALID_PARAMETER_4)`; `2.w32_pagefile_nosize` gives
     `err=87`. Agrees.
3. **VirtualProtect bound: the bound agrees, WRITECOPY contradicts.**
   `normalised/protect-matrix.txt` condenses the 256 `3.protect` lines.
   - The bound is the view's map-time protection, not the section's
     (`3.file_protect section=file:0x2000:0x40(EXECUTE_READWRITE)
     view=0x4(READWRITE) new=0x40(EXECUTE_READWRITE) -> ret=0
     err=87(INVALID_PARAMETER)`). Agrees with D170.
   - The allowed set for a view of protection P is NOACCESS plus exactly
     the views that a section of protection P allows (D170's compatibility
     table). So a READONLY view takes NOACCESS, READONLY and WRITECOPY; an
     EXECUTE view only NOACCESS and EXECUTE; an EXECUTE_WRITECOPY view never
     READWRITE or EXECUTE_READWRITE; a NOACCESS view only NOACCESS. D170's
     "by read, write and execute rights" is close but not this set.
   - A copy-on-write view cannot take READWRITE (`view=0x8(WRITECOPY)
     new=0x4(READWRITE) -> ret=0 err=87`). Agrees.
   - **Contradicts:** a shared view takes WRITECOPY and then reports it
     (`3.file_protect section=file:0x2000:0x4(READWRITE) view=0x4(READWRITE)
     new=0x8(WRITECOPY) -> ret=1 ... q.prot=0x8(WRITECOPY)`; also
     `section=file:0x2000:0x2(READONLY) view=0x2(READONLY)`). D170 makes it
     `STATUS_NOT_SUPPORTED`.
   - A failed call returns `err=87`; both `SECTION_PROTECTION` and
     `INVALID_PAGE_PROTECTION` map to 87 (`10.dos`), so the NT status of
     `NtProtectVirtualMemory` is not observed. After a failure
     `lpflOldProtect` holds `0x1` (`old=0x1`; the probe set it to
     0xFFFFFFFF).
   - Written copy-on-write page: `3.cow_write after_write page0 ...
     q.prot=0x4(READWRITE)`, `q.aprot=0x8(WRITECOPY)`, and the file keeps
     `byte=0x41`. This confirms D170's Windows column; minwine's report of
     `WRITECOPY` stays the known difference D170 records.
4. **NtFreeVirtualMemory and MEM_COMMIT on views.**
   - **Free contradicts.** `4.nt_free` gives
     `0xC000001B(UNABLE_TO_DELETE_SECTION)` for `release_base`,
     `release_base_sized`, `decommit_page`, `decommit_all` and
     `decommit_inner`, and `0xC000009F(FREE_VM_NOT_AT_BASE)` for
     `release_inner` (MEM_RELEASE at view+0x1000). The view stays mapped.
     `4.w32_free` gives `err=87` and `err=487` respectively. D170 says
     `STATUS_INVALID_PARAMETER`.
   - **MEM_COMMIT agrees.** Inside the bound it is a protection change that
     keeps the data (`4.nt_commit ... prot=0x2(READONLY) -> SUCCESS ...
     byte0=0x5A`); outside it is `0xC000004E(SECTION_PROTECTION)` (`view=RW
     prot=EXECUTE_READ`, `view=READONLY prot=READWRITE`, `view=WRITECOPY
     prot=READWRITE`); `MEM_RESERVE` and `MEM_RESERVE|MEM_COMMIT` give
     `0xC0000018(CONFLICTING_ADDRESSES)`. `VirtualAlloc` returns the view
     address (`ret_is_view=1`) and fails with 87 and 487. The WRITECOPY
     commit on a shared view succeeds, as in item 3.
5. **Flush: mostly contradicts; the outputs differ between kernels.**
   - **A range past the view's end** is
     `0xC0000019(NOT_MAPPED_VIEW)` (`5.nt_flush_view size_in=0x100000
     addr_in=view+0x1800`, `size_in=0x2 addr_in=view+0x2FFF`,
     `size_in=0x2000 addr_in=view+0x2000`), and `FlushViewOfFile` fails with
     `err=487(INVALID_ADDRESS)`. D170: "means to the end of the view".
   - **Private, reserved and free memory and a NULL base** give
     `NOT_MAPPED_VIEW` (`5.nt_flush_private`, `5.nt_flush_free`,
     `9.nt_flush case=p2_base_null`); `FlushViewOfFile` fails with 487.
     D170: `STATUS_NOT_MAPPED_DATA`.
   - **A pagefile view and the image** give
     `0xC0000088(NOT_MAPPED_DATA)` (`5.nt_flush_pagefile`,
     `5.nt_flush_image`); `FlushViewOfFile` returns `ret=1`. D170: success
     for both at the NT level; its `FlushViewOfFile` rule (NOT_MAPPED_DATA is
     success) agrees.
   - **A shared file view and a written copy-on-write view** succeed, with the
     base rounded down (`base_minus_view=0x1000` for `addr_in=view+0x1800`).
     Agrees.
   - The written-back size and the `IO_STATUS_BLOCK` differ between kernels
     (below). Whether a flush wrote anything to disk is not observable here.
6. **MapViewOfFile access: contradicts.** From the `6.map_access` lines and
   the `q.aprot` of each view (four sections, a `CreateFileMappingW` handle
   and a `SECTION_ALL_ACCESS` handle for each):
   - `READ` → READONLY, `WRITE` → READWRITE, `COPY` → WRITECOPY,
     `ALL_ACCESS` → READWRITE; with `EXECUTE` added: EXECUTE_READ,
     EXECUTE_READWRITE, EXECUTE_WRITECOPY, EXECUTE_READWRITE. Agrees.
   - **`COPY|WRITE` → READWRITE** (`access=COPY|WRITE(0x3) -> ...
     q.aprot=0x4(READWRITE)`). D170 lets COPY win.
   - **0, `EXECUTE` alone, `SECTION_MAP_EXECUTE` (0x8) and
     `SECTION_EXTEND_SIZE` (0x10) map a NOACCESS view** (`access=0(0x0) ->
     ret=P err=0(SUCCESS) q.aprot=0x1(NOACCESS)`), on every section including
     PAGE_EXECUTE. D170: `ERROR_INVALID_PARAMETER`. The `SECTION_QUERY` row is
     FILE_MAP_COPY (both are 1) and maps WRITECOPY.
   - So no `FILE_MAP_*` value maps a PAGE_EXECUTE view: an EXECUTE section
     maps only NOACCESS views through MapViewOfFile.
   - Errors: the handle's access is checked first (`err=5` with the
     `CreateFileMappingW` handle, which lacks `SECTION_MAP_WRITE` or
     `SECTION_MAP_EXECUTE`), then compatibility (`err=87`, from
     `SECTION_PROTECTION`, with the all-access handle). This is D170's order.
7. **Granted access and the generic mapping.**
   - `CreateFileMappingW` grants `0xF0005` for READONLY and WRITECOPY,
     `0xF0007` for READWRITE, `0xF000D` for EXECUTE_READ and
     EXECUTE_WRITECOPY, `0xF000F` for EXECUTE_READWRITE (`7.w32_create`, file
     and pagefile alike): `STANDARD_RIGHTS_REQUIRED | SECTION_QUERY |
     SECTION_MAP_READ`, plus `MAP_WRITE`, plus `MAP_EXECUTE`. **Agrees
     exactly.** An existing name opened with READONLY is granted `0xF0005`
     with `err=183(ALREADY_EXISTS)` (`7.w32_named`). Agrees.
   - **Generic mapping agrees exactly.** `7.nt_create_access` and
     `7.dup_access`: GENERIC_READ `0x20005`, GENERIC_WRITE `0x20002`,
     GENERIC_EXECUTE `0x20008`, GENERIC_ALL `0xF001F`. The type information
     confirms it: the file reference's words w13 to w16 are
     `0x120089 0x120116 0x1200A0 0x1F01FF`, which are FILE_GENERIC_READ,
     WRITE, EXECUTE and FILE_ALL_ACCESS (`INFO reference`), and the section's
     are `w13=0x20005 w14=0x20002 w15=0x20008 w16=0xF001F`.
   - **Valid bits contradict D170 and D171.** `SYNCHRONIZE` is granted at
     create and duplicate (`desired=SYNCHRONIZE(0x100000) ->
     granted=0x100000`); `SECTION_MAP_EXECUTE_EXPLICIT` is dropped
     (`desired=0x20 -> granted=0x0`; `0xF003F -> 0xF001F`); specific bits
     above 0x1F are dropped without error (`0x40 -> 0x0`, `0xFFFF -> 0x1F`).
     The section's w17 is `0x1F001F` where the file's and the event's w17
     equal their ALL_ACCESS, which fits w17 being the valid-access mask
     (inferred from the reference objects; the field is not documented).
   - **Open contradicts.** `OpenFileMappingW` with access 0 or with
     `FILE_MAP_READ|SYNCHRONIZE` fails with `err=5(ACCESS_DENIED)`
     (`7.w32_open`). D170: open always succeeds. `FILE_MAP_COPY` opens with
     `0x4` (agrees); `FILE_MAP_EXECUTE` opens with `0x8` (D170 silent).
   - **Wait contradicts D171.** `7.wait ... handle=section:ALL_ACCESS ->
     ret=0xFFFFFFFF err=5(ACCESS_DENIED)`. D171 makes every wait on a section
     `OBJECT_TYPE_MISMATCH` before the access check.
   - Not decoded: w0, w1, w6, w7 (they vary per run, like counts), w12, w18
     (its third byte differs per build, like a type index) to w21.
8. **NOACCESS and EXECUTE sections and views.**
   - Sections agree: NOACCESS, 0, a combination and the modifiers give
     `0xC0000045(INVALID_PAGE_PROTECTION)`; PAGE_EXECUTE is accepted, file
     and pagefile (`8.nt_section`, `8.nt_file_section`).
   - **Views contradict.** A NOACCESS view maps on every section
     (`8.nt_view view=0x1(NOACCESS) -> SUCCESS ... q.aprot=0x1(NOACCESS)`,
     `3.map`, `9.nt_map case=p10_prot_noaccess`). GUARD, NOCACHE and
     WRITECOMBINE views map when the base protection is compatible
     (`view=0x104(READWRITE+GUARD) -> SUCCESS ... q.prot=0x104`,
     `0x204`, `0x404`, `0x110(EXECUTE+GUARD)` on EXECUTE sections), and are
     `SECTION_PROTECTION` when it is not. 0, `READONLY|READWRITE`, `GUARD`
     alone and `0x800` are `INVALID_PAGE_PROTECTION`. D170 step 5 refuses
     NOACCESS and every modifier.
   - `CreateFileMappingW` refuses PAGE_EXECUTE, NOACCESS, 0, a combination
     and the modifiers with `err=87` (`8.w32_section`, `7.w32_create`), though
     `NtCreateSection` accepts PAGE_EXECUTE. D170 silent.
9. **Parameter-numbered statuses.**
   - Agree: `NtCreateSection` size `INVALID_PARAMETER_4`, attributes 0 and
     `SEC_COMMIT|SEC_RESERVE` `INVALID_PARAMETER_6` (`9.nt_create`); map and
     unmap process handles and bad section handles `INVALID_HANDLE`; base
     outside the range `INVALID_PARAMETER` (`p3_base_kernel`,
     `p3_base_top_user`); `OBJECT_ATTRIBUTES.Length` 0 `INVALID_PARAMETER`.
   - **Contradict (`NtMapViewOfSection`)**, each `0xC000000D(INVALID_PARAMETER)`
     on both kernels: zero bits 22, 25 and 32 (D170: `_4`; 32 is not used as a
     mask, 0xFFFFFFFF is, and 21 gives `NO_MEMORY`); inherit 0 and 3 (D170:
     `_8`); `MEM_RESERVE` and `MEM_COMMIT` (D170: `_9`); `MEM_LARGE_PAGES`
     and `MEM_REPLACE_PLACEHOLDER` (D170: `NOT_SUPPORTED`); a CommitSize of
     0x20000 for a 0x10000 section (D170: ignored); a view size of
     0xFFFFFFFFFFFF0000 (D170: `INVALID_VIEW_SIZE`). Allocation type bit 0 is
     accepted (`p9_type_bit0 -> SUCCESS`; D170: `_9`).
   - **Contradict (`NtCreateSection`)**: `SEC_COMMIT|1` succeeds (D170: an
     unknown bit is `_6`). The moved attributes: `SEC_RESERVE` succeeds,
     `SEC_IMAGE` with no file is `0xC0000020(INVALID_FILE_FOR_SECTION)`,
     `SEC_COMMIT|SEC_LARGE_PAGES` is `0xC0000061(PRIVILEGE_NOT_HELD)` (D170:
     `NOT_SUPPORTED`, a scope choice).
   - Kernel-dependent: below.
10. **Win32 codes: agree.** `10.dos`: `SECTION_PROTECTION` → 87,
    `SECTION_TOO_BIG` → 8, and every value D170 lists (1132, 1224, 1006, 5,
    193, 487, 4). The whole calls agree: `10.section_protection` (87),
    `10.section_too_big` (`NtCreateSection` `SECTION_TOO_BIG`,
    `CreateFileMappingW` `err=8`).

### Other D170 rows the probe reaches

- **Agree:** empty file (`X.empty_file`: `MAPPED_FILE_SIZE_ZERO`, `err=1006`);
  a name of another type (`X.name_type`: `err=6` for create and open); unmap
  through an inner address unmaps the whole view (`X.unmap_inner`,
  `9.nt_unmap p2_view_inner`); NULL, private and kernel addresses are
  `NOT_MAPPED_VIEW` (`9.nt_unmap`); views outlive the section handle
  (`X.truncate`, `section_handle=closed`); `NtQueryVirtualMemory` of views
  (`q.type=0x40000` MEM_MAPPED, `q.state=0x1000`, `q.aprot` the view's
  protection, runs per protection); the create file-handle checks
  (`9.nt_create p7_file_bogus` `INVALID_HANDLE`, `p7_file_event` and
  `p7_file_pseudo_process` `OBJECT_TYPE_MISMATCH`); negative and
  `0x7FFFFFFFFFFFFFFF` sizes `SECTION_TOO_BIG`; a read-only section larger
  than its file `SECTION_TOO_BIG`.
- **Truncation, partly contradicts.** With only a view left:
  `X.truncate case=shrink_mapped -> ret=0 err=1224(USER_MAPPED_FILE)`
  (agrees), `grow_mapped` and `shrink_after_unmap` succeed (agree), but
  **`same_size_mapped` succeeds**. D170 refuses a new size equal to the
  current one.

### The two kernels

Each difference, with the lines (normalised; `normalised/diff.txt`):

- **K1. Flush outputs on success.** `5.nt_flush_view size_in=0x0
  addr_in=view+0x1800`: 2022 `size=0x2000 io.status=0x0 io.info=0x2000`,
  2025 `size=0x0 io.status=0x0 io.info=0x0`. `size_in=0x10`: 2022
  `size=0x1000 ... io.info=0x1000`, 2025 `size=0x10 ... io.info=0x0`.
  `size_in=0x0 addr_in=view+0x0`: 2022 `size=0x3000 ... io.info=0x3000`,
  2025 `size=0x0 ... io.info=0x0`. `5.nt_flush_cow`: 2022 `size=0x2000
  io.info=0x2000`, 2025 `size=0x0 io.info=0x0`. Both write the base rounded
  down. So 2022 writes back the flushed range (size rounded up to a page,
  size 0 meaning to the end of the view) and puts its length in
  `Information`; 2025 writes the size back as given and `Information` 0.
  D170 writes back the rounded size (as 2022) with `{SUCCESS, 0}` (as 2025):
  a mix neither kernel shows. What reaches the disk for size 0 is not
  observed on either kernel; `FlushViewOfFile` returns `ret=1` on both.
- **K2. Flush `IO_STATUS_BLOCK` on failure.** For every `NOT_MAPPED_VIEW`
  and `NOT_MAPPED_DATA` line in item 5 (10 lines): 2022 writes
  `io.status=0x0 io.info=0x0`, 2025 writes the failure status, for example
  `io.status=0xC0000019 io.info=0x0`. D170 is silent. Both kernels write the
  block (the probe preset it to 0x12345678/0x77).
- **K3. Parameter numbering.** `9.nt_flush case=p2_base_kernel`: 2022
  `INVALID_PARAMETER_2`, 2025 `INVALID_PARAMETER`.
  `case=p3_size_huge_private`: 2022 `INVALID_PARAMETER_3`, 2025
  `INVALID_PARAMETER`. `9.nt_free case=p2_base_kernel` (outside D170, the
  existing call): 2022 `INVALID_PARAMETER_2`, 2025 `INVALID_PARAMETER`.
  D170's flush rule (`_2`) matches 2022.
- **Not behaviour.** `7.type_info` w0, w1, w6, w7 and w18 (counters and a
  per-build index; the generic mapping and w17 are identical); the free
  region size after an unmap (`9.nt_unmap p2_free`, `p2_view_inner`,
  `p2_view`, `X.unmap_inner`, `5.after_view`), which is address-space layout;
  handle values.

Options for K1, K2 and K3: (a) follow Server 2025; (b) follow Server 2022;
(c) implement one and let the self-check accept either kernel's value.
**Recommended: (a)** for all three. It is the current kernel, the one
Windows 11 24H2 shares. No corpus image imports `NtFlushVirtualMemory`
(D170: `FlushViewOfFile` only), and `FlushViewOfFile` gives the same result
on both. For K1 the data work stays as D170 has it: size 0 flushes to the
end of the view, which is never less than Windows writes. **The user
decides** K1 to K3.

### Approved amendments (original proposal text)

Each is: D170's rule → what Windows does → the proposed rule. "Choice"
marks a part the probe does not settle.

1. **NOACCESS views** (map step 5). Refused → accepted on every section
   (`8.nt_view`, `3.map`, `9.nt_map p10_prot_noaccess`). Proposed: accept;
   host `PROT_NONE`; the view's maximum is NOACCESS. Its handle access was
   initially unobserved; format 2 now observes SECTION_MAP_READ, with
   MAP_WRITE alone insufficient (addendum item 25 below).
2. **Modifier views** (step 5). Refused as `INVALID_PAGE_PROTECTION` →
   accepted when the base protection is compatible (`8.nt_view`). The VA
   manager refuses modifiers everywhere today (`Protect::from_win32`).
   Options: (a) support them on views; (b) `STATUS_NOT_SUPPORTED`, failing
   visibly like `SEC_NOCACHE`. Recommended: (b) now. The compatibility check
   uses the base protection either way.
3. **View-size bound** (step 11). Offset + size against the size rounded to a
   page → against the exact section size (`2.nt_past_end file:0x20800
   size_in=0x21000`). Proposed: offset at or past the exact size, or offset
   + requested size past it → `INVALID_VIEW_SIZE`; then round up; size 0
   stays "the rest, rounded up to a page".
4. **Huge view size.** `INVALID_VIEW_SIZE` → `INVALID_PARAMETER`
   (`9.nt_map p7_size_huge`). Proposed: a size larger than the guest range
   → `INVALID_PARAMETER`, before step 11. The exact threshold is a choice.
5. **CommitSize.** Ignored → `INVALID_PARAMETER` when larger than the view
   (`p5_commit_gt_view`). Proposed: CommitSize above the view's size →
   `INVALID_PARAMETER`. Choice: compared with the computed size (the probe's
   case had view size 0).
6. **Inherit** (step 3). `_8` → `INVALID_PARAMETER` (`p8_inherit_0`,
   `p8_inherit_3`).
7. **Allocation type** (step 4). `MEM_RESERVE` and other bits `_9` →
   `INVALID_PARAMETER` for `MEM_RESERVE` and `MEM_COMMIT`, bit 0 accepted.
   Proposed: bit 0 ignored; `MEM_RESERVE`, `MEM_COMMIT` and (choice) every
   other unknown bit `INVALID_PARAMETER`.
8. **`MEM_LARGE_PAGES`, `MEM_REPLACE_PLACEHOLDER`.** `NOT_SUPPORTED` →
   `INVALID_PARAMETER` on an ordinary section. Proposed:
   `INVALID_PARAMETER`. Minwine has no large-page sections (refused at
   create) and no placeholders, so every such call is the case Windows
   refuses the same way; nothing is hidden.
9. **Zero bits** (step 8). `_4` → `INVALID_PARAMETER` for 22, 25 and 32;
   21 `NO_MEMORY`; mask 0xFFFFFFFF works. Proposed: 22 to 32
   `INVALID_PARAMETER`; 33 and up stay masks (choice, not observed).
   `local::zero_bits_limit` treats 32 as a mask today and gives `_3` for
   22..31 in `NtAllocateVirtualMemory`; that call was not probed.
10. **Unknown attribute bit** (create step 2). `_6` → `SEC_COMMIT|1`
    succeeds. Proposed: bit 0 ignored; other unknown bits stay `_6`
    (choice).
11. **Moved `SEC_*`** (create step 2). `NOT_SUPPORTED` is a scope choice, and
    Windows differs: `SEC_RESERVE` succeeds, `SEC_IMAGE` without a file is
    `INVALID_FILE_FOR_SECTION`, `SEC_LARGE_PAGES` is `PRIVILEGE_NOT_HELD`
    for an unprivileged process. Recommended: keep `NOT_SUPPORTED` for
    `SEC_RESERVE` and `SEC_IMAGE`; give `SEC_LARGE_PAGES`
    `STATUS_PRIVILEGE_NOT_HELD`, the result programs already handle by
    falling back. The user decides.
12. **Flush past the view.** "To the end of the view" → `NOT_MAPPED_VIEW`
    (`5.nt_flush_view`). Proposed: a rounded range not wholly inside one view
    → `NOT_MAPPED_VIEW`.
13. **Flush of a pagefile view.** Success → `NOT_MAPPED_DATA`
    (`5.nt_flush_pagefile`).
14. **Flush of an image.** Success → `NOT_MAPPED_DATA`
    (`5.nt_flush_image`).
15. **Flush of private, reserved or free memory, or NULL.** `NOT_MAPPED_DATA`
    → `NOT_MAPPED_VIEW`; `FlushViewOfFile` then fails with 487. D170's
    `FlushViewOfFile` rule (only `NOT_MAPPED_DATA` is success) stays.
16. **WRITECOPY on a shared view** (protect and `MEM_COMMIT`).
    `NOT_SUPPORTED` → accepted (`3.file_protect`, `4.nt_commit`). Options:
    (a) keep `NOT_SUPPORTED` as a known difference; (b) replace those pages
    with a `MAP_PRIVATE | MAP_FIXED` mapping of the same backing and offset,
    which gives copy-on-write of the current file page, at the cost of
    per-page shared/private state in the VA manager and the ledger.
    Recommended: (a) until a program needs it.
17. **The protect bound, stated exactly.** "By read, write and execute
    rights" → NOACCESS plus D170's compatibility set of the view's map-time
    protection (`protect-matrix.txt`). Proposed as the rule; violation
    stays `SECTION_PROTECTION` (NT status not observed; Win32 87 either way).
18. **`NtFreeVirtualMemory` on a view.** `INVALID_PARAMETER` →
    `MEM_RELEASE` at an address other than the view's base →
    `FREE_VM_NOT_AT_BASE`; every other release or decommit →
    `UNABLE_TO_DELETE_SECTION`. The view is unchanged. A sized release at an
    inner address is not observed.
19. **Valid access bits** (D170 ABI section, D171). `SECTION_ALL_ACCESS |
    SECTION_MAP_EXECUTE_EXPLICIT`, `SYNCHRONIZE` dropped → `SECTION_ALL_ACCESS
    | SYNCHRONIZE`; `SECTION_MAP_EXECUTE_EXPLICIT` and specific bits above
    0x1F dropped without error; `MAXIMUM_ALLOWED` grants `0xF001F` at create
    and open. Applied at create, open and duplicate. `ACCESS_SYSTEM_SECURITY`
    was granted too (`7.nt_create_access`), but the runner's privileges are
    not recorded; choice: leave it out.
20. **Open access check.** Always succeeds → access 0 and any request with
    `SYNCHRONIZE` fail with `ACCESS_DENIED` (`7.w32_open`). Proposed: those
    two cases `STATUS_ACCESS_DENIED`; the rest as D170. This stands in for
    Windows' default security descriptor; other rights are not observed.
21. **Wait on a section** (D171). `OBJECT_TYPE_MISMATCH` first → a handle
    without `SYNCHRONIZE` gets `ACCESS_DENIED` (`7.wait`). Proposed: no
    `SYNCHRONIZE` → `STATUS_ACCESS_DENIED`; with it, `OBJECT_TYPE_MISMATCH`
    stays (choice, not observed).
22. **Truncation to the same size.** Refused → allowed (`X.truncate
    same_size_mapped`). Proposed: new size below the current size →
    `USER_MAPPED_FILE`. Seen through `SetEndOfFile` only;
    `FileAllocationInformation` is not observed.
23. **`MapViewOfFile` translation** (Win32 wrappers). Proposed, from item 6:
    `FILE_MAP_WRITE` (or ALL_ACCESS) → READWRITE, else `FILE_MAP_COPY` →
    WRITECOPY, else `FILE_MAP_READ` → READONLY, else NOACCESS;
    `FILE_MAP_EXECUTE` turns the first three into their `EXECUTE_` forms and
    leaves NOACCESS as NOACCESS. No case fails in the wrapper.

### Silent points the probe answers

- `CreateFileMappingA/W`: PAGE_EXECUTE, NOACCESS, 0, a combination or a
  modifier in `flProtect` → NULL, `ERROR_INVALID_PARAMETER` (`8.w32_section`,
  `7.w32_create`).
- `OpenFileMappingA/W`: `FILE_MAP_EXECUTE` → `SECTION_MAP_EXECUTE`
  (`granted=0x8`). The probe never calls `NtOpenSection`, so whether
  kernelbase or ntdll translates it is not observed; put it in the wrapper,
  beside the `FILE_MAP_COPY` rule.
- Create with access 0 gives a handle with no access (`granted=0x0`).
- `DuplicateHandle` with `MAXIMUM_ALLOWED` grants 0 (`7.dup_access`), and a
  duplicate may widen access: a `SECTION_MAP_READ` handle duplicated with
  `SECTION_MAP_WRITE` is granted `0x2`.
- A failed map leaves `*BaseAddress`, `*ViewSize` and `*SectionOffset` as
  given (`1.nt_offset`, `2.nt_past_end`, `9.nt_map`).
- A NOACCESS view can only stay NOACCESS (`protect-matrix.txt`).
- After a failed `VirtualProtect` on a view, `lpflOldProtect` is 0x1.
- `VirtualAlloc(MEM_COMMIT)` inside a view returns the page address; its
  failures are 87 (`SECTION_PROTECTION`) and 487 (`CONFLICTING_ADDRESSES`).
- More `RtlNtStatusToDosError` values (`10.dos`): `IN_PAGE_ERROR` → 999,
  `IO_DEVICE_ERROR` → 1117, `UNABLE_TO_DELETE_SECTION` → 87,
  `FREE_VM_NOT_AT_BASE` → 487, `OBJECT_NAME_EXISTS` → 698.

### Not observed (needs another run)

- File handle access per section protection (the probe's files were opened
  read, write and execute); extension of a file by a writable section and
  `DISK_FULL`; directory, console and `NUL` handles; `SEC_COMMIT` sizes
  above 0x4000_0000_0000.
- `NtOpenSection` directly (not found, path syntax, type mismatch, the
  `FILE_MAP_EXECUTE` translation); a pseudo or wrong-type section handle in
  map; the handle access a NOACCESS view needs; the size argument ignored
  for an existing name; name lifetime.
- A requested base in use; unmap of free memory (the probe's case was
  invalid) and of an image; a flush range that runs into an adjacent view;
  what a flush writes for size 0 on 2025.
- `NtProtectVirtualMemory` statuses (the probe used `VirtualProtect` only);
  a sized `MEM_RELEASE` inside a view; a wait with `SYNCHRONIZE`;
  `FileAllocationInformation` truncation; other unknown `SEC_*` and `MEM_*`
  bits; zero-bits masks between 33 and 0xFFFFFFFE.
- Coherence with `ReadFile`/`WriteFile`, delete of a mapped file, in-page
  errors, timestamps (documented; not probed).
- Any client Windows (no hosted image), and the runner's privileges.

### Format-2 addendum: Server 2025 run 41902627214

The "Not observed" list and rule counts above describe the original
format-1 review. D175's expanded probe ran at `953f2a8` on Server 2025
build 26100.33674, ntdll 10.0.26100.33648, with cl 19.51.36260. MSVC
build and all 33 groups completed, stdout has 1061 lines, stderr is empty,
and the final line is `END groups=33 nonzero=0`. Source SHA-256 is
`6F6C6100B75424F8FF7C58F5418BA36ED422E18444F01A772D36DF76B30CA458`.
All nine uploaded hashes were verified. Raw text, normalized output,
derived matrices and line references are archived at
`tests/windows-probes/file_mapping/results/run-41902627214/`.

The old groups reproduce the previous Server 2025 run after accounting
for addresses/counters/free-region sizes and excluding the intentionally
corrected p2_free case. The eight new groups add 224 CHECK records. No
Server 2022 or Windows 10 run of these new groups exists. The following
numbers refer to raw and normalized stdout lines in this new capture.

**Now observed, agreeing with D170's corresponding rules:**

- **Free unmap (751).** Corrected target has MEM_FREE and outside_view=1;
  NtUnmapViewOfSection gives NOT_MAPPED_VIEW; the original view remains
  MEM_COMMIT/MEM_MAPPED. The invalid format-1 result stays excluded.
- **File creation rights (828-932), except PAGE_EXECUTE below.** R/WC need
  FILE_READ_DATA; RW needs READ+WRITE; XR/XWC need READ+EXECUTE; XRW needs
  all three. Missing rights give ACCESS_DENIED. All seven file masks open
  with the requested data rights plus SYNCHRONIZE/FILE_READ_ATTRIBUTES,
  and those actual grants are recorded separately. Win32 still refuses
  PAGE_EXECUTE with error 87, independently of the file rights.
- **Extension (934-945).** RW/XRW extend 0x1000 to 0x3000, first/last
  extended bytes read zero. R/WC refuse with SECTION_TOO_BIG / Win32 8;
  file size stays 0x1000. File position stays 9 on success and failure.
- **Direct open/name errors (947-962,967).** QUERY/READ/WRITE/EXECUTE and
  generic masks open with D170's mapped grants; MAXIMUM_ALLOWED grants
  0xF001F. Missing object gives OBJECT_NAME_NOT_FOUND; missing name with
  valid attributes gives OBJECT_PATH_SYNTAX_BAD; NULL attributes give
  INVALID_PARAMETER; event name gives OBJECT_TYPE_MISMATCH. The NULL
  attributes result already matches nt-abi::read_object_attributes.
- **Name lifetime (964-966).** After the last section handle closes,
  opens fail with OBJECT_NAME_NOT_FOUND / error 2 while a live view still
  contains 0x5A, and fail again after unmap.
- **Section handle types (969-975).** NULL/bogus/stale give INVALID_HANDLE;
  process/thread pseudo, file and event handles give OBJECT_TYPE_MISMATCH.
- **Occupied base (1026-1027).** NT CONFLICTING_ADDRESSES, Win32 487;
  private allocation and byte 0xA5 survive.
- **Shared/COW effects (1044-1058).** Shared writes appear in an independent
  section/view and ReadFile. COW byte 0x43 stays private; file/shared view
  keep 0x41. Position remains 9 across mapping/flush. Views survive closing
  all creating handles; late write 0x4C reaches the other view and file.
  Reopening after all unmaps reads the shared and second/third-page markers.
  This observes cache-visible file data, not physical durability/writeback.

**Additions/refinements (24-28), approved with D173:**

24. **PAGE_EXECUTE file access.** D170 and `file_access_for` require read
    for every section, adding execute for executable ones. The native
    section succeeds with FILE_EXECUTE alone (895) and fails with read
    but no execute (850). Proposed: PAGE_EXECUTE needs FILE_EXECUTE only;
    preserve the observed read/write requirements of the other six values.
    This does not change Win32's separate PAGE_EXECUTE rejection.
25. **Read/COW/NOACCESS view rights.** On both a file and pagefile RW
    section, MAP_READ allows NOACCESS/R/WC; MAP_WRITE alone allows RW but
    rejects NOACCESS/R/WC with ACCESS_DENIED (977-1024). QUERY, EXECUTE and
    zero alone permit none of those four views. Proposed: require MAP_READ
    for those three protections, not D170/handle_allows' READ-or-WRITE
    fallback. This also replaces item 1's initial NOACCESS access choice
    with an observation. Restricted handles with executable view protections
    were not probed; applying the same read rule to their executable forms
    remains an inference/choice, with the separate execute requirement kept.
26. **Direct open access check.** On the default named section, NtOpenSection
    with access 0, 0x20, SYNCHRONIZE or READ|SYNCHRONIZE is ACCESS_DENIED
    (947,952-954). This confirms that item 20 belongs in the NT open path,
    alongside item 19's valid-right mask; Win32 FILE_MAP_EXECUTE translation
    remains in the wrapper (7.w32_open grants 0x8 for input 0x20, while raw
    NtOpenSection 0x20 fails). Proposed: extend item 20 to zero effective
    access, including the observed stripped 0x20 request. Other invalid
    masks, custom security descriptors and mixed-error precedence remain
    unobserved; the generalized rule is a minwine choice for the subset.
27. **Existing Win32 name with bogus file handle.** The existing-name call
    with file 0x1234 and requested size 0x20000 fails with ERROR_INVALID_HANDLE
    (963), rather than opening the existing mapping as D170's broad ignored
    file/size rule would imply. Proposed: enforce this Win32 bad-handle result
    before returning the existing mapping. The probe does not establish
    whether Windows rejects it in kernelbase or NtCreateSection; do not
    infer NT named-create validation order from this wrapper observation.
    The subsequent size-zero view branch was not reached, so the exact
    existing-name size rule is still unobserved here.
28. **Cross-view flush failure outputs.** A range from view+0xF800 of
    size 0x1000 crossing a separate adjacent view returns NOT_MAPPED_VIEW /
    Win32 487 for both same-file and different-file backing (1029-1042).
    The failed native call writes base=view+0xF000 (rounded down), preserves
    size 0x1000, and writes failure status/Information=0. Proposed: item 12's
    rejection remains, with this rounded base copy-out on the observed
    boundary failure. Do not assume every failure class modifies base in
    the same way. Size-zero calls succeed with size 0 and Information 0;
    which pages reach storage remains unobserved.

**Remaining gaps:** Windows 10, disk-full and unusual backing types; direct
NtProtectVirtualMemory statuses, image unmap, restricted executable-view
handle masks, direct named NtCreateSection validation order and existing
maximum-size readback. WriteFile-to-a-live-view coherence and an actual RO
view write fault were not added; the new data covers mapped writes seen by
ReadFile. Other odd parameter combinations and physical flush durability
stay unobserved. No new Wine golden or API status promotion follows from
this evidence review; unobserved rules retain D170-only self-check coverage.

### Approval and remaining coverage

The user selected Server 2025 for K1/K2/K3 (D174), then approved the
updated D173 on 2026-11-04, including items 24-28 and choices 2(b), 11 as
stated and 16(a). The implementation approval gate is resolved. D176
records the implementation choices; Task 17 records validation. Inferred
rules remain choices, separate from Windows observations. The expanded
Server 2025 run is complete. Windows 10 remains deferred by the user;
retain the listed gaps and collect a new run when it adds coverage.

## D174. Win32 mapping checkpoint and evidence boundaries (M8b Task 17)

Recorded on 2026-11-04 at ee55437, before implementation. **Approved by the
user on 2026-11-04.** The user deferred the Windows 10 run while arranging
a way to run it; no Windows 10 evidence or D173 approval is implied. This checkpoint
implements approved D170/D171; it does not approve or implement D173's
proposed amendments. The user has separately selected Server 2025 for
K1/K2/K3: successful NT flush outputs preserve the input size and return
Information zero, failed flushes publish their status in the IO block,
and kernel-address flush errors use INVALID_PARAMETER. Server 2022's
different outputs remain a known difference. No Windows 10 evidence exists.
For K3's huge private-memory flush, the implementation uses the guest
range size as the size limit (threshold unobserved); D170's mapped-range
clamping remains unchanged pending D173.

- A focused kernelbase mapping module calls only our ntdll imports. The
  eight exports and their kernel32 forwarders ship together. Reuse the
  event name, inheritance and ANSI conversion helpers by widening their
  visibility to crate scope; their behavior remains D75's.
- D170's create access, SEC_COMMIT default, size, existing-name and
  LastError rules apply. Open translates COPY to READ. EXECUTE translation
  is an additional observed wrapper detail (D173's silent points), but is
  left pending with D173 rather than silently approved here.
- D170's map translation remains the approved rule, including COPY winning
  mixed requests and rejecting zero/EXECUTE-only access. These conflict
  with probe group 6; Task 17 cannot close until D173 item 23 and its
  NOACCESS prerequisite are approved and implemented. Likewise, NT flush
  error categories and range bounds stay D170's pending items 12-15.
- The missing NTSTATUS-to-DOS codes explicitly required by D170 are added
  to rtl's existing sorted table; probe group 10 confirms their values.
- k32_file_mapping uses D49 self-checks, prints observations and exits
  zero only when every enabled assertion holds. Observed Windows checks
  and documented, unobserved D170 checks are labeled separately. No Wine
  golden covers an unobserved behavior. Additional probe-agreed golden
  cases may be recorded only after comparing every covered value, labeled
  as Wine output and carrying probe line references (D172).
- Supporting VirtualQuery, file position, close, duplicate and file I/O
  paths remain in their existing layers. Shared writes must be visible
  through another view or a reopened file; COW writes must stay private.

Review questions: approve D173's wrapper/access/NOACCESS, exact size bound
and flush amendments before completing the contradictory conformance
coverage; retain its explicit choices as choices, not Windows observations.
Recommend approving the observed amendments, with modifier views and
shared-to-COW protection changes left visibly unsupported as proposed.
The fixed probe and a Windows 10 build 19045 run remain pending.

## D175. Corrected mapping probe and one Server 2025 workflow

Recorded on 2026-11-04 before implementation, on the user's instruction
to fix the probe and unify its workflow around 2025. D173 remains a draft;
this instruction authorizes evidence collection, not its runtime amendments.

- Keep the workflow name `file-mapping-probe` and the existing probe path.
  Use one explicit `windows-2025` runner, removing the two-kernel matrix.
  GitHub's runner-images list documents that label for Server 2025:
  https://github.com/actions/runner-images#available-images . Retain both
  previous runs' 2022 and 2025 artifacts as historical evidence. Windows
  10 build 19045 remains deferred; a Server run cannot substitute for it.
- Increment the probe output format to 2. Preserve existing group indices
  and append groups covering file-access/protection combinations, file
  extension and position, direct NtOpenSection, name lifetime, wrong-type
  and pseudo section handles, NOACCESS view rights, occupied map bases,
  adjacent-view flush boundaries, and shared/COW file-visible effects.
- Fix p2_free by selecting its free range after all view setup, querying
  its MEM_FREE state immediately before the syscall, and checking that it
  is outside the view. Print those preconditions and the surviving view
  afterward. A failed setup makes the group fail visibly instead of
  treating a test of the wrong address as a Windows observation.
- New groups check only their setup and record API outputs and actual
  bytes. They do not assert expected Windows statuses or depend on Wine
  values. Existing per-group child processes and time limits remain.
  File readback establishes file-visible coherence, not disk durability
  or which pages size-zero flush writes to physical storage.
- No destructive disk-full experiment, new NT prototype for undocumented
  protection calls, or image-unmap experiment is added. Those gaps remain
  explicit. No runtime, API status, scope or conformance golden changes.
- Validate a no-CRT x64 PE build and imports locally, the workflow's YAML
  and single-runner configuration, and probe/harness execution under Wine
  as a smoke check only. Actual Server 2025 output must come from the
  user-triggered GitHub run after these changes are committed and pushed.

## D176. Applying the approved Windows mapping amendments (M8b Task 17)

Recorded on 2026-11-04 before implementation, after the user approved the
updated D173, including items 24-28 and its recommended choices. This is
an implementation record of that authorization, not a new approval gate.

- Keep section creation's seven base protections separate from views,
  which also accept NOACCESS. Put the base-protection compatibility table
  in nt-types so NT map checks and runtime protect/commit bounds agree.
  Validate modifier compatibility, then refuse supported-looking modifier
  views with NOT_SUPPORTED (D173 2b); shared-to-COW conversion likewise
  remains visibly unsupported (16a). Other modifiers stay invalid.
- Carry CommitSize through the existing NtMapViewOfSection decode, without
  adding/renumbering a syscall. Check it against the computed page-rounded
  view size, as approved. Exact byte bounds precede rounding; large sizes,
  zero bits and map flags follow D173. NtAllocateVirtualMemory's unrelated
  zero-bits behavior is unchanged.
- Add a read-only Host source-kind query, implemented from the backing's
  existing anonymous flag and mirrored by the mock. Flush can distinguish
  a file from a pagefile view without syscalls or changing VM ownership.
  Flush plans carry their status as well as rounded base, unchanged size
  and optional data work; observed boundary failures can therefore copy
  back the rounded base and IO error without doing I/O. Invalid process/
  parameter failures retain their earlier output handling; unobserved I/O
  failures keep D170's status and are not claimed as Windows observations.
- Preserve D170's native named-create ordering, unobserved on Windows.
  The Win32 wrapper checks a non-pagefile file handle through ntdll object
  basic information before returning an existing mapping (D173 27).
  NtQueryObject validates existence, without a host call from the DLL.
- The observed failed Win32 VirtualProtect old-protection value is 1.
  For mapped-view protect failures, the NT dispatcher publishes that value
  through its guarded copy-out. This is an internal choice for the raw NT
  output (not probed), supporting the observed wrapper result while retaining
  pointer-fault handling and D170's unobserved NT protection statuses.
- Amend meaningful NT/runtime tests and replace superseded D170 guest
  assertions. Add focused oracle=no Windows checks for D173, including
  access, size, translation, lifetime and real shared/file effects. Keep
  the existing narrow Wine golden and its Windows provenance; record no
  new golden for a Wine disagreement or unobserved behavior. All statuses
  remain honest about unsupported features and reporting differences.
- Preserve existing evidence/doc changes, IMPLEMENTED=7, the single-process
  architecture and the non-math validation contract. Do not commit or push
  unless separately instructed. Windows 10 and the residual probe gaps
  stay explicit; none is fabricated from Wine or from a successful API call.

## D177. Retained locale, classification and UTC clock subset (M8b Task 18)

Recorded 2026-11-05 before implementation. D107 and the Task 18 assignment
supply the scope authorization. No external runtime dependency, Wine source,
DLL, specification or Wine-derived table is used. Reuse the existing safe
`crt` crate from kernelbase (already a guest-common dependency).

- **Code pages.** IsDBCSLeadByteEx retains the existing conversion subset:
  ACP/thread ACP = 1252, UTF-8 and US-ASCII, all single-byte for this API
  (UTF-8 continuation/initial bytes are not DBCS lead bytes). Other pages,
  including 932/936/949/950/1361, are visibly rejected with FALSE and error
  87; no DBCS table is retained. This is a partial supported-code-page
  contract, not a claim that Windows rejects installed DBCS pages. A
  successful non-lead result preserves LastError. Microsoft documents the
  BOOL result and the five DBCS pages, but not a specific invalid-page
  error: 87 is an implementation choice to verify through the oracle,
  not an observed Windows result.

DBCS lead bytes implemented for 932, 936, 949, 950 and 1361 by D210 (run 42215027991).
- **Unicode classification.** Retain CT_CTYPE1 only. Invalid information
  types fail with ERROR_INVALID_FLAGS; valid but unimplemented CTYPE2/3
  fail with ERROR_CALL_NOT_IMPLEMENTED.
  Superseded for kinds 2 and 4 by D206 (run 42221195630).
  Negative counts (including -1) include the terminating NUL; explicit counts
  include embedded NULs.
  NULL source/output, identical source/output and count 0 fail with error
  87. Non-NULL inaccessible guest memory still faults in guest code under
  the existing pointer contract; no host dereference is introduced.
  The declared table covers Latin-1, CP1252's additional Unicode characters,
  combining diacritics U+0300..036F, Greek/Cyrillic U+0370..04FF, general
  punctuation U+2000..206F, CJK U+4E00..9FFF, and UTF-16 surrogate units.
  Other units fail visibly with error 120, before writing any output.
  Generate category data from Unicode 16.0.0 UnicodeData.txt, a documented
  Unicode Consortium source, with our own script and pinned SHA-256.
  Map letters, decimal digits, separators, controls and punctuation/symbols
  to the documented C1 bits; ASCII hex digits get XDIGIT; assigned scalar
  values get DEFINED. Surrogates are classified individually as zero,
  including pairs; supplementary scalar classification is not promised.
  UCD-to-Windows equivalence outside the explicitly exercised characters
  is unverified; status remains partial. No full Unicode/NLS claim.
- **Locales.** Exactly D107's input names: C, empty, .1252, .UTF-8, .UTF8,
  .utf8. Empty/.1252 use English_United States.1252; UTF-8 aliases use
  English_United States.utf8. Other names return NULL without touching
  errno or calling a handler. Categories 0..5 are independent; LC_ALL
  query describes mixed categories. UCRT invalid categories use the
  existing invalid-parameter handler, then EINVAL/NULL if it returns.
  Implement the already promised _configthreadlocale enable/disable/query
  with a snapshot on enable, and global state while disabled. Retain its
  existing -1 reset extension without expanding thread-default modes.
  msvcrt has separate global locale state; per-thread locale configuration
  is not in its frozen export subset. Its invalid category returns
  NULL/EINVAL; no unestablished legacy invalid-handler ABI is introduced.
- **lconv ABI and lifetime.** Use the Windows public layout: ten pointers
  at 0..72, eight char fields at 80..87, eight wchar_t pointers at
  88..144, size 152/alignment 8 on x64. Correct D118's 88-byte-only
  internal storage: the installed Windows-target header explicitly gives
  the wide tail to Windows 7+ msvcrt as well as UCRT. Cross-check the
  Microsoft SDK locale.h field definitions and compiler static assertions.
  Each DLL owns its returned objects and static NUL-terminated strings;
  localeconv fills a per-thread object, so caller changes do not change
  locale settings. Numeric and monetary categories are independent. C has
  decimal '.', other strings empty, eight CHAR_MAX fields (msvcrt's
  __lconv_init retains the unsigned-char override). US locales use '.',
  comma/3-digit grouping, USD /$, '-' and US currency positioning; UTF-8
  changes the encoding, not those English-US conventions.
- **Conversions and filenames.** UCRT's existing printf multibyte hooks
  use identity bytes in C, CP1252 in .1252/default, strict UTF-8 in the
  UTF-8 aliases. Narrow file paths use ACP except in a UTF-8 locale;
  startup argv/environment keep their established ACP contract. Add the
  basic mbtowc/wctomb/mbstowcs/wcstombs surface to expose and test the same
  pure conversions. msvcrt filenames and locale accessors use its own
  state, including D107's UTF-8 extension; this is not a claim of legacy
  Microsoft's msvcrt UTF-8 support. Other locale-dependent functions retain
  their existing partial statuses; no linguistic collation expansion.
- **Enumeration.** D114's EnumSystemLocalesW subset enumerates one LCID,
  00000409 (the code-page aliases do not create different Windows locales).
  Accept 0, INSTALLED or SUPPORTED, with optional ALTERNATE_SORTS; no alternate
  sorts exist in this subset. NULL callback gives 87; incompatible/unknown
  flags give 1004. A callback stopping enumeration is successful. Keep
  partial and apply D114's narrow M8 rule ahead of the broader rules.
- **UTC time.** Each CRT owns _time64, calling existing
  GetSystemTimeAsFileTime, whose void interface has no OS-failure result.
  Pure checked arithmetic subtracts 116444736000000000 100-ns ticks and
  divides by 10000000; retain 0..32535215999 seconds (end of year 3000).
  Earlier/out-of-range FILETIME gives -1; when non-NULL the optional output
  receives that result too. NULL is valid and never invokes an invalid
  handler. No invented errno guarantee on a clock range failure. Live
  tests compare only plausible, bounded nondecreasing readings; wall time
  is not guaranteed monotonic across system clock adjustments. Fixed host
  tests cover epoch/leap-day/2038/end-year-3000 and integer edges.
  _localtime64/_gmtime64/_mktime64, time's legacy export and clock remain
  missing: Task 18 does not authorize calendar/DST/elapsed-clock expansion.
  Reached uses are reported to Task 19, including the existing lz4 clock
  blocker, without a needs= exclusion or success stub.
- **Oracle boundaries.** Normal common behavior gets oracle-generated
  goldens twice, compared for determinism. D107's restrictive accepted-name
  policy, legacy UTF-8 extension, deliberately unsupported NLS/code pages
  and D114's enumeration subset get explicit subset self-checks (oracle=no),
  labeled implementation choices rather than observed Windows differences.
  Any actual documented Windows/Wine difference gets a separate D49 check;
  no runtime failure becomes an oracle exemption. IMPLEMENTED stays 7.

Primary behavior sources retrieved 2026-11-05 (paraphrased above):
- https://learn.microsoft.com/en-us/windows/win32/api/winnls/nf-winnls-isdbcsleadbyteex
- https://learn.microsoft.com/en-us/windows/win32/api/stringapiset/nf-stringapiset-getstringtypew
- https://learn.microsoft.com/en-us/windows/win32/api/winnls/nf-winnls-enumsystemlocalesw
- https://learn.microsoft.com/en-us/cpp/c-runtime-library/reference/localeconv
- https://learn.microsoft.com/en-us/cpp/c-runtime-library/reference/setlocale-wsetlocale
- https://learn.microsoft.com/en-us/cpp/c-runtime-library/locale-names-languages-and-country-region-strings
- https://learn.microsoft.com/en-us/cpp/c-runtime-library/locale
- https://learn.microsoft.com/en-us/cpp/c-runtime-library/reference/configthreadlocale
- https://learn.microsoft.com/en-us/cpp/c-runtime-library/parameter-validation
- https://learn.microsoft.com/en-us/cpp/c-runtime-library/reference/time-time32-time64
- https://learn.microsoft.com/en-us/windows/win32/api/minwinbase/ns-minwinbase-filetime
- https://learn.microsoft.com/en-us/windows/win32/api/sysinfoapi/nf-sysinfoapi-getsystemtimeasfiletime
- https://learn.microsoft.com/en-us/cpp/c-runtime-library/reference/clock

Data: https://www.unicode.org/Public/16.0.0/ucd/UnicodeData.txt .
Layout: Microsoft SDK 10.0.16299.0 ucrt/locale.h (Microsoft-authored header,
retrieved through the tpn/winsdk-10 mirror, not a primary distribution;
https://raw.githubusercontent.com/tpn/winsdk-10/master/Include/10.0.16299.0/ucrt/locale.h),
compared with the installed llvm-mingw locale.h. No Microsoft SDK compiler
is available locally; static assertions use the Windows-target compiler.
The failed Learn struct-lconv URL supplied no layout evidence. No actual
Windows execution is claimed by this entry.

D177 implementation/oracle findings, 2026-11-05 (before corresponding corrections):
- The generator's initial treatment of symbols and surrogates was too broad:
  C1_PUNCT means punctuation, whereas DEFINED refers to assigned code units.
  Derive PUNCT from UCD P categories, retaining the ANSI C graphic-symbol
  rule for ASCII only; Cs is assigned and gets DEFINED individually. Do not
  synthesize supplementary classification from pairs. The input remains
  UnicodeData, never Wine's tables. Wine observations expose the mistakes
  but are not data used by the generator; exact Windows equivalence remains
  unverified and the API stays partial.
- Through xtask oracle, Wine 11.21 faults (exit 5) at count -2, contrary
  to Learn's any-negative-count contract. Keep that assertion in the D49
  kernel subset case; the ordinary golden continues to test -1.
- Wine's localeconv returns caller-mutated frac_digits again, contrary to
  Learn's copied-values contract. Its setlocale(99,"C") returns NULL but
  invokes no handler and leaves errno 0, contrary to the documented category
  validation. Keep these in a separate UCRT D49 case.
- Wine wcstombs emits 11 rather than 9 bytes for U+00E9/U+20AC/U+1F600:
  surrogate halves are encoded separately, contrary to documented UCRT
  UTF-8 string support. Its mbtowc accepts overlong C0 80 with return 1,
  contrary to the documented invalid-multibyte return -1. Keep those in
  that same D49 case. No errno requirement is inferred for mbtowc from
  its return-value documentation.
- Wine's int_curr_symbol is "USD" without a separator, whereas Learn's
  localeconv table specifies a fourth separator character before NUL.
  Retain the documented "USD " spelling in a D49 assertion. The common
  golden only checks the unambiguous currency symbol/numeric fields.
- Additional primary conversion docs retrieved 2026-11-05:
  https://learn.microsoft.com/en-us/cpp/c-runtime-library/reference/mbtowc-mbtowc-l
  https://learn.microsoft.com/en-us/cpp/c-runtime-library/reference/wcstombs-wcstombs-l
  https://learn.microsoft.com/en-us/cpp/c-runtime-library/reference/mbstowcs-mbstowcs-l
  https://learn.microsoft.com/en-us/cpp/c-runtime-library/reference/wctomb-wctomb-l
  mbstowcs/wcstombs reject count > INT_MAX via the existing handler then
  EINVAL/-1; NULL destination still counts. The wctomb page contradicts
  itself on NULL destination (return 0 versus handler/-1); retain the C
  state-reset return 0 as an explicit unverified choice, with partial status.
- The common classification oracle also returns TRUE/no writes for count 0
  and error 87 for an unknown info type. Learn specifies neither precise
  zero-count failure nor which of its two listed errors an unknown type
  gets. Retain zero-count empty success (with non-NULL distinct pointers)
  and unknown-type error 87 as explicit unverified Windows choices. These
  observations are not represented as Windows/Wine differences. This
  supersedes the initial count-zero/invalid-info choices above.
- For US positive currency sign placement retain 3 (sign immediately before
  currency symbol). The positive sign is empty so 1 and 3 render identically;
  the exact Windows locale field is not established by the Learn definitions.
  This corrects the initial 1 choice above, agrees with the oracle, and stays
  an unverified fixed-locale field rather than an observed Windows fact.
  Remaining field provenance needs a Windows check before full locale API
  promotion; all locale APIs remain partial in this checkpoint.
- Focused guest execution exposed a pre-existing kernelbase UTF-8 sizing
  bug newly reached by UTF-8 filenames: MultiByteToWideChar with dst=NULL,
  cap=0 still invoked a writing callback and hit guest panic. GDB evidence
  is target/m8b/task18/panic-diagnose-2.log. Fix both UTF-8 conversion
  wrappers' callbacks to emit only for a nonzero destination capacity,
  preserving the pure rtl conversion interface. This is Task 18's required
  filename/multibyte path, not Task 19 expansion. Microsoft documents sizing
  queries for both APIs (retrieved with the conversion sources); test them
  directly and through actual UTF-8 filename creation.
- Final locale-lifetime review: Learn says successful LC_ALL/LC_NUMERIC/
  LC_MONETARY setlocale calls overwrite the returned lconv object. Refresh
  the calling thread's public object on those updates, not just on the next
  localeconv call. __lconv_init also refreshes its calling thread's object.
  Add a retained-pointer regression; other threads still copy their own
  current settings when they call localeconv. This does not share CRT state.

## D178. Task 19's reached corpus blockers: what is implemented and what is a scope conflict (M8b Task 19)

Recorded 2026-11-05 by the Task 19 session. The entry was written during the
implementation, after the first fixes, not before them (a process deviation the
execution record states).
D179 follows it: the scope-conflict cases now carry `needs=` tags, and three
small blockers are implemented. D178's statement that no `needs=` changed
stands for the record at its date only. Every item follows the first actual failure of an
approved corpus run (`target/m8b/task19/`). No `needs=` exclusion, no corpus
case, fixture, argument vector or golden was changed. No Wine code, data or
table is used; the oracle is read only through `cargo xtask oracle`.

**Win32 defect (kernelbase).** `InitializeCriticalSectionEx` and
`InitializeCriticalSectionAndSpinCount` were forwarders to ntdll's `Rtl*`
functions, which return an NTSTATUS: success (0) reached callers as `FALSE`.
MSVC's static CRT (`__vcrt_initialize_locks`) then failed, so ninja and
sqlite3 fast-failed with `FAST_FAIL_FATAL_APP_EXIT` (7) and Python's app-local
`vcruntime140.dll` failed its `DllMain`. Both are now kernelbase BOOL wrappers
(kernel32 forwards to kernelbase). Learn: "This function always succeeds and
returns a nonzero value" (InitializeCriticalSectionAndSpinCount, Vista on);
InitializeCriticalSectionEx returns nonzero on success, zero with the last
error on failure. Case `k32_corpus19` (oracle).

**NLS (kernelbase), extending D177's retained table.** `LCMapStringW` and
`LCMapStringEx` implement case mapping only: `LCMAP_LOWERCASE` or
`LCMAP_UPPERCASE`, optionally with `LCMAP_LINGUISTIC_CASING`, over D177's
declared code units, with Learn's counts (negative = NUL-terminated and the
terminator is mapped and counted; 0 is `ERROR_INVALID_PARAMETER`), the
`cchDest = 0` sizing query, in-place mapping, `ERROR_INSUFFICIENT_BUFFER`,
and `ERROR_INVALID_FLAGS` for no, unknown or only-linguistic flags. Other
documented mappings (sort keys, title case, widths, kana, Chinese, NORM_*)
and units outside the table fail with `ERROR_CALL_NOT_IMPLEMENTED` before
any output is written; an LCID other than 0, 0x400, 0x800, 0x409 and 0x7F, a
name other than NULL, "", "en-US" and `LOCALE_NAME_SYSTEM_DEFAULT`, and a
non-NULL `lpReserved` or `sortHandle` fail with `ERROR_INVALID_PARAMETER`
(the last is an unverified choice: Learn says "must be NULL"/"must be 0" and
the oracle ignores them). The mappings are Unicode 16.0.0's simple
uppercase/lowercase fields, generated by `tools/nls/generate.py` from the
same pinned `UnicodeData.txt` into `crates/crt/src/casing_data.rs`; the
classification output is byte-identical. Windows' own casing table is not
claimed: agreement outside the exercised characters is unverified; status
`partial`. Cases `k32_corpus19` (oracle) and `k32_corpus19_subset` (`oracle =
no`, subset contract).

**ucrtbase (D104 to D106, reached functions).**
- Streams: `fgetpos`/`fsetpos` (a 64-bit position through `_ftelli64` and
  `_fseeki64`); `__stdio_common_vsprintf_s` and the wide form (Learn
  "sprintf_s": output that does not fit leaves an empty string, invokes the
  handler; -1 and `ERANGE`); `_itoa_s`, `_i64toa_s`, `_ui64toa_s`
  (`EINVAL`/`ERANGE` with the handler and an empty string).
  `_get_stream_buffer_pointers` (no Learn page; it is the export MSVC's STL
  `basic_filebuf` calls) returns per-stream storage that always describes an
  empty buffer, so the STL falls back to the stream functions, which hold
  the real buffer. Exposing the real buffer needs UCRT's write-mode
  representation (`_cnt` as room left), which ours does not use; the
  difference is performance only. Status `partial`.
- `_set_new_handler`, `_query_new_handler` and `_callnewh` (0 without a
  handler or when it returns 0, else 1). `malloc` still does not call the
  handler under `_set_new_mode(1)` (D104 item open).
- Threads: `_beginthreadex`/`_endthreadex` and `_beginthread`/`_endthread`
  through a CRT start routine (D104); `_endthread` closes a `_beginthread`
  thread's handle, kept in the per-thread block. The FLS block is freed by
  its callback as before. The module reference that UCRT takes on the start
  routine's module is not taken (open).
- `rand`/`srand` per thread with Microsoft's linear congruential generator
  (the oracle prints the same first values, 41 18467 6334 26500); `rand_s`
  from the processor's DRBG (`rdrand`, checked with CPUID, ten tries): Learn
  says it "uses the operating system to generate cryptographically secure
  random numbers" through RtlGenRandom, which is advapi32 (later tier) here;
  without `rdrand` it fails with 0 and `ENOMEM` (the errno is a choice).
- `qsort`/`bsearch` over `crt::sort` (in-place heapsort; not stable, as
  Learn does not promise stability).
- Descriptors by name: `_open`, `_wopen`, `_sopen_s`, `_wsopen_s` (sharing
  modes), `_umask`, `_fstat64`, `_stat64`, `_wstat64`, `_futime64`,
  `_chsize_s`, `_unlink`, `_wunlink`, `remove`, `_wremove`, `_access`,
  `_waccess`, `_fullpath`, `_wfullpath`, with the flag translation and
  `_stat64` layout in `crt::fileinfo`. Unicode text modes stay `EINVAL`
  (D105).
- Calendar time, taken into Task 19 because nasm reached `_localtime64` and
  D104 already lists the `gmtime`/`localtime` per-thread buffer: `_tzset`
  (Learn "_tzset": `TZ` in the CRT's environment with US daylight rules,
  else the operating system's zone; PST8PDT defaults before it runs),
  `__timezone`, `__daylight`, `__dstbias`, `__tzname`, `_get_timezone`,
  `_get_daylight`, `_get_dstbias`, `_get_tzname`, `_gmtime64(_s)`,
  `_localtime64(_s)`, `_mktime64`, `_mkgmtime64`, `_difftime64`, and
  `strftime` with every code Learn lists and its `#` flag, in `crt::calendar`.
  Ranges per Learn ("gmtime", "localtime_s"): a negative time is an invalid
  parameter for the plain forms; the `_s` forms fill -1 and return `EINVAL`
  without the handler for a time out of range. The system zone is always
  UTC (kernelbase's `GetTimeZoneInformation`, M4), so the operating-system
  rule path is covered by host tests only. D204 / run 42213276670 corrects
  the former C `%c` choice to "Tue Mar 14 12:41:29 1995" and confirms C
  `%x`/`%X` as "03/14/95" / "12:41:29"; English (United States) `%c`,
  `%x`, `%X` are "3/14/1995 12:41:29 PM", "3/14/1995", "12:41:29 PM".
  These six fixed-input strings are now observed Windows behavior.
- Cases `crt_corpus19` (oracle, two identical captures) and
  `crt_corpus19_windows` (`oracle = no`, D49: Wine keeps sprintf_s's
  truncated text and calls no handler, calls no handler for `rand_s(NULL)`
  and for a negative `gmtime`, and lacks `_set_new_handler`; plus the `%c`
  choice). `crt_corpus19` also covers the Task 20 benchmark's stream path:
  `wb`, `setvbuf` with a 64 KiB full buffer, `fprintf`, the checked `fflush`
  and `fread` readback.

**msvcrt (D119's frozen 192-name subset only).** `_setjmp`, `longjmp` and
`__C_specific_handler` forward to ntdll, as ucrtbase's do (D80). The
stateless strings (`memchr`, `memcmp`, `strcpy`, `strcat`, `strncpy`,
`strstr`, `strspn`, `strcspn`, `strpbrk`, `strcoll` as byte order,
`_strdup`, `wcslen`, `wcscmp`, `wcsncmp`, `wcscpy`, `wcsstr`), `strerror`
and `perror` over `crt::errtext` (ucrtbase's table, moved into the shared
crate), the eleven `is*` classes (ASCII; above 0x7F only in a 1252
`LC_CTYPE`, through D177's table), `tolower`/`toupper` (ASCII only:
partial), `rand`/`srand` per thread, `qsort`/`bsearch`, `clock` (Learn: wall
time since CRT initialization in `CLOCKS_PER_SEC` 1000 units, -1 when it
does not fit), `signal` (recorded; SIGINT/SIGBREAK not wired to console
events), `abort` (the SIGABRT handler, then exit code 3), `_assert` (Learn's
message on stderr, then `abort`), `_beginthreadex`, `_gmtime64`,
`_localtime64`, `_mktime64`, `strftime`, `_tzset` and the `_timezone` data
export. msvcrt has no invalid-parameter handler ABI here (D177): bad
arguments set `EINVAL`. Cases `msvcrt_corpus19` (oracle, two identical
captures) and `msvcrt_corpus19_windows` (`oracle = no`, D49: Wine's
`strerror(ERANGE)` is the host's text and its `signal(99)` leaves `errno`).

**Scope conflicts, stopped at the reached path (not implemented).** Each
needs a user decision; none is excluded.
- corpus-7za: `advapi32!OpenProcessToken` at startup (advapi32 is `later`).
- corpus-busybox: `advapi32!CryptAcquireContextA` at startup.
- corpus-bat, corpus-fd: static import of `combase.dll` (`later`); the
  load fails before any code runs.
- corpus-curl: static import of `normaliz.dll` (no scope rule).
- corpus-rg, corpus-gojq: `bcryptprimitives.dll` (no scope rule; Rust's and
  Go's runtimes get random bytes from `ProcessPrng`).
- corpus-lz4: `kernel32!DeviceIoControl(handle of out.txt, FSCTL_SET_SPARSE
  0x900C4, NULL, 0, NULL, 0, &bytes, NULL)` from its sparse-output setup;
  the result is ignored by lz4; `DeviceIoControl` targets `later`.
- corpus-ninja: `kernel32!GetActiveProcessorCount`, `later`, from its
  default parallelism after CRT startup.
- corpus-python: `kernelbase!PathCchSkipRoot` (api-ms-win-core-path,
  `later`) from python313.dll's path setup, after `vcruntime140`'s DllMain
  now succeeds; python313.dll also imports bcrypt, advapi32, ws2_32 and
  version (`later`).

**D114 gaps.** Unchanged and rechecked: `FindFirstStreamW`/`FindNextStreamW`
tested, `CancelIoEx` partial (D116), `ReadFileEx`/`WriteFileEx` stub (D117,
APC delivery is M9), `EnumSystemLocalesW` partial (Task 18). Still open:
`AddDllDirectory` fails closed (D116). Closing it needs user directories in
the runtime loader's search state, which today takes only
`LOAD_LIBRARY_SEARCH_*` flags through `LdrLoadDll`'s path argument; that is
a guest-ABI change for `docs/abi.md`, not made in this session.

Primary sources retrieved 2026-11-05 (paraphrased above):
- https://learn.microsoft.com/en-us/windows/win32/api/synchapi/nf-synchapi-initializecriticalsectionandspincount
- https://learn.microsoft.com/en-us/windows/win32/api/winnls/nf-winnls-lcmapstringex
- https://learn.microsoft.com/en-us/cpp/c-runtime-library/reference/sprintf-s-sprintf-s-l-swprintf-s-swprintf-s-l
- https://learn.microsoft.com/en-us/cpp/c-runtime-library/reference/rand-s
- https://learn.microsoft.com/en-us/cpp/c-runtime-library/reference/clock
- https://learn.microsoft.com/en-us/cpp/c-runtime-library/reference/gmtime-gmtime32-gmtime64
- https://learn.microsoft.com/en-us/cpp/c-runtime-library/reference/localtime-s-localtime32-s-localtime64-s
- https://learn.microsoft.com/en-us/cpp/c-runtime-library/reference/tzset
- https://learn.microsoft.com/en-us/cpp/c-runtime-library/reference/strftime-wcsftime-strftime-l-wcsftime-l

Not re-fetched in this session, cited from their Learn titles only and
therefore unverified here: "InitializeCriticalSectionEx", "_set_new_handler",
"_callnewh", "_beginthread, _beginthreadex", "_itoa_s", "_open", "_sopen_s",
"_stat functions", "_chsize_s", "_futime", "_fullpath", "qsort", "abort",
"_assert", "signal", and the errno texts.

## D179. Scope conflicts and three later blockers tagged, cheap blockers implemented (M8b Task 19 follow-up)

Recorded 2026-11-05. The user approved the proposals in the Task 19 review:
`needs=` tags for the scope conflicts, `AddDllDirectory` without any change to
the `LdrLoadDll` guest ABI, and the cheap items implemented. Every entry below
is a choice or a finding with its own evidence; nothing here is a Windows
observation that native runs have confirmed.

**Exclusions (`needs=`, under the policy in the corpus decisions).** Each case
is excluded only for the milestone that owns the first reached function, with
the plan's own wording (`docs/plan.md`):

| Case | First reached function | Owner |
|---|---|---|
| corpus-7za | advapi32 `OpenProcessToken` | M9: "the registry (`advapi32`, prefix-backed hives)" |
| corpus-busybox | advapi32 `CryptAcquireContextA` | M9 (advapi32 breadth); crypto hashing is M11 if the owner is revised |
| corpus-bat | combase (static import) | M9: "COM basics (`CoInitializeEx`, `CoCreateInstance`)" |
| corpus-fd | combase (static import) | M9 (COM basics) |
| corpus-curl | normaliz (static import) | M11: "`winhttp`/`ws2_32` networking" with IDN normalization |
| corpus-rg | bcryptprimitives (static import) | M11: "`bcrypt`/`crypt32` hashing" |
| corpus-gojq | bcryptprimitives (static import) | M11 |

These cases stay in the corpus manifest with the tag; none is deleted or
weakened. The tags are the only manifest change.

**Implemented (kernelbase, plus kernel32 forwarders).**
- `PathCchSkipRoot` (`api-ms-win-core-path-l1-1-0` routes to kernelbase). The
  root rule is `crt::pathroot` (host tests): drive roots, UNC roots and rooted
  paths. Device prefixes (`\\?\`, `\\.\`) have no modelled root and report
  none. The documentation names no error for a NULL argument and says nothing
  for a path without a root; both are unverified choices (`E_INVALIDARG` for
  NULL; no root returns `S_OK` with the start pointer).
- `GetActiveProcessorCount`. One processor group: group 0 and
  `ALL_PROCESSOR_GROUPS` (0xffff, `winnt.h`) return the host's active
  processors, read from `NtQuerySystemInformation`. Another group returns 0 with
  `ERROR_INVALID_PARAMETER`; the documentation names no error for it, so that
  choice is unverified.
- `DeviceIoControl`. Every control code fails with `ERROR_NOT_SUPPORTED`,
  `FSCTL_SET_SPARSE` (0x900C4) included. The sparse attribute cannot be set on a
  host file. The documentation for `FSCTL_SET_SPARSE` names no error for a
  filesystem without sparse support, so the code is unverified. Lz4 ignores the
  result. This moves `DeviceIoControl` from `later` to M8 in `api/scope.txt`;
  `NtDeviceIoControlFile` stays `later`.
- `AddDllDirectory` and `RemoveDllDirectory`. Eight slots hold heap copies of
  absolute directories; a cookie is the slot number plus one. `LoadLibraryExW`
  tries those directories for a bare name when the search includes
  `LOAD_LIBRARY_SEARCH_USER_DIRS` (or the default set does), then falls back to
  the loader's own search. Trying user directories first is unverified. The
  loader's guest ABI is unchanged: the directories are used by kernelbase, which
  passes full paths to `LdrLoadDll`. A full table is `ERROR_NOT_ENOUGH_MEMORY`
  (unverified). An invalid cookie is `ERROR_INVALID_PARAMETER` (unverified).

Status rows are `partial` with the choices in comments. No `tested` claim is
made: no guest case exercises these new functions yet.

**Decided 2026-11-05 (user approval): `rand_s` keeps `rdrand` for M8b.** The
host-random NT entry is deferred to M9, where `advapi32`'s `RtlGenRandom`
(`SystemFunction036`) needs the same host source. Until then `rdrand` stays, with
its unverified `ENOMEM` behaviour.

**Not done: `rand_s` source.** The follow-up proposed host `getrandom`. The
ucrtbase guest reaches the host only through ntdll system calls, and no
existing call returns host random bytes. Adding one would change the NT system
call table, which is a guest ABI change this follow-up was not approved to
make. `rand_s` therefore keeps `rdrand` (D178), with its unverified `ENOMEM`
behaviour on a CPU without it. A decision on a new entry is needed before this
changes.

**Three new blockers, tagged by user decision.** After the implementations
above, three cases reached functions the plan places in later milestones. The
user decided on 2026-11-05 that all three wait for M9:

- corpus-lz4: `kernel32!CreateIoCompletionPort`. The plan names "I/O completion
  ports" for M9, so the tag matches the plan.
- corpus-ninja: `kernel32!QueryInformationJobObject`. Job objects are process
  control, and the plan names `CreateProcess` for child processes in M9. The
  plan does not name job objects; the tag is the user's decision.
- corpus-python: `bcrypt!BCryptGenRandom`, reached after version, ws2_32, bcrypt
  and advapi32 load as fail-closed modules. The plan puts bcrypt hashing in
  M11, not M9. The tag is the user's decision and is recorded as such; whether
  to move it to M11 remains open for review.

**Corpus after this follow-up** (`target/m8b/task19/followup/corpus-final.log`):
9 pass (b3sum, glslang, hexyl, jq, lua54, nasm, sqlite3, xz, zstd), and 10 are
excluded with `needs=M9` or `needs=M11` as listed above. None fails.

**Sources read for these entries** (Microsoft Learn, retrieved 2026-11-05):
- https://learn.microsoft.com/en-us/windows/win32/api/pathcch/nf-pathcch-pathcchskiproot
- https://learn.microsoft.com/en-us/windows/win32/api/winioctl/ni-winioctl-fsctl_set_sparse
- https://learn.microsoft.com/en-us/windows/win32/api/libloaderapi/nf-libloaderapi-adddlldirectory
- https://learn.microsoft.com/en-us/windows/win32/api/winbase/nf-winbase-getactiveprocessorcount
- https://learn.microsoft.com/en-us/cpp/c-runtime-library/reference/rand-s

## D180. The printf fprintf-to-file throughput workload (M8b Task 20)

Recorded 2026-11-05 before implementation or making `printf` ready. The user
explicitly authorized starting Task 20 while Task 19 remains PROGRESS: its
required stream path is already covered by `crt_corpus19`. This waives the
task-order dependency only; Task 19's status and remaining obligations stay.

- **Workload.** Define the first ready `printf` workload, previously deferred
  in D91/D99. Use the CRT fixture level and llvm-mingw's normal UCRT startup.
  Before timing, select `setlocale(LC_ALL, "C")`, open `printf-output.bin` with
  `fopen(..., "wb")` in the runner-owned working directory, and install a
  static 65,536-byte buffer with `setvbuf(..., _IOFBF, ...)`, checking both
  results. No I/O occurs on that stream before `setvbuf`.
- **Timed boundary.** With the existing QPC clock, time exactly 100,000
  `fprintf` calls, including loop/return checks, followed by one checked
  `fflush`. Each call uses `%08u %s %.6f\n`, `(unsigned)i`, `"minwine"`,
  `1.25`, for i=0..99,999 and must return 26. UCRT startup, locale selection,
  opening, buffer installation, readback, closing and reporting are outside
  the guest-timed batch. This measures fprintf-to-file throughput: userspace
  formatting and buffered file writes, not durable-storage synchronization.
  Do not link COMMODE.OBJ, enable commit mode, or add `FlushFileBuffers`.
- **Validation.** After timing and before closing the writer, open a separate
  binary read stream. Read and compare all 100,000 records (2,600,000 bytes),
  then require EOF with no read error and check both closes. Generate the
  eight decimal digits using division/remainder only and compare the fixed
  suffix ` minwine 1.250000\n` directly. Expected bytes never come from a
  printf implementation or Wine. Reading while the writer remains open
  demonstrates the checked flush's file-visible effect without letting
  fclose supply a missing flush. Keep the output file as run-owned evidence.
  One operation is a record passing both the timed return check and final
  content validation; failure anywhere exits nonzero without a result.
- **Protocol and imports.** Keep manifest schema 2, guest timing, and result
  protocol 1 unchanged: `MWBENCH 1 printf operations=100000 ticks=T
  frequency=F checksum=100000` on a single line through `bench.h`'s WriteFile
  reporting path. Add an optional diagnostic-output hook so this fixture's
  failures go to stderr; default ready workloads retain their output paths.
  Remove the M8a-only printf deferral guard. Extend common-import admission
  only for `printf` to standard `ucrtbase.dll` and `api-ms-win-crt-*.dll`
  imports; all workloads still reject empty/private `Minwine*` imports and
  other DLLs. Existing ready workloads retain their Windows-only admission,
  parameters and behavior. The guest builder already discovers `*.c` with
  `// level: crt`; no new build system or dependency is needed.
- **Measurement scope.** Smoke is correctness/protocol evidence only. D99's
  byte-identical workload, sampling and failure rules, D101's GE-Proton
  launch/pin and publication rules, and D102's installed Wine reference
  remain in force for future comparisons. This task performs no Wine oracle
  run, engine download, comparison or publication and makes no speed claim.
  Changing this ready workload later requires a new ID or protocol version.

Microsoft Learn sources actually read on 2026-11-05 (article bodies were
available despite the site's generic authorization banner):

- [fprintf](https://learn.microsoft.com/en-us/cpp/c-runtime-library/reference/fprintf-fprintf-l-fwprintf-fwprintf-l?view=msvc-170):
  formats arguments into a stream, returns bytes written or a negative error;
  the plain form uses the current locale.
- [setvbuf](https://learn.microsoft.com/en-us/cpp/c-runtime-library/reference/setvbuf?view=msvc-170):
  call before stream I/O, full buffering uses the supplied array/size, and
  success returns zero. The chosen even size is within its documented range.
- [fflush](https://learn.microsoft.com/en-us/cpp/c-runtime-library/reference/fflush?view=msvc-170):
  transfers buffered output to the underlying file/device, retains the open
  stream, and returns zero on success or EOF on failure; operating-system
  buffering and the separate commit-to-disk option limit durability claims.
- [fopen / wb](https://learn.microsoft.com/en-us/cpp/c-runtime-library/reference/fopen-wfopen?view=msvc-170):
  `w` creates/truncates for writing, `b` suppresses CR/LF translation; the
  default commit flag is off unless explicitly changed or COMMODE.OBJ linked.

These are documented Windows contracts, not a claim of a native Windows
benchmark execution in this session. No Wine output supplies expected bytes.


## D181. Approved Task 21 scope reconciliation and retained missing APIs (M8b)

Recorded 2026-11-05 before phase-2 implementation. The user approved P1
through P11 individually in the phase-2 assignment. Membership is exactly
`target/m8b/task21/disposition.tsv` (`move_group`); no additional deferral
is authorized. Counts are DLL/name exposure rows, including API sets.

| Group | Exposure rows | Exact host/name rules | Destination |
|---|---:|---:|---|
| P1 | 128 | 64 | M9 |
| P2 | 64 | 32 | M9 |
| P3 | 2974 | 1489 | later |
| P4 | 54 | 54 | later |
| P5 | 202 | 202 | later |
| P6 | 119 | 94 | M9 |
| P7 | 238 | 162 | later |
| P8 | 20 | 15 | M11 |
| P9 | 8 | 5 | M11 |
| P10 | 1 | 1 | later |
| P11 | 1 | 1 | wontfix |

Apply the phase-1 exact-name exceptions before existing broad rules, preserving
FIRST-match semantics. The unchanged generator simulation expects 3,809
intended exposure changes and zero unrelated changes. Verify the actual delta
against that frozen baseline, separately identifying these existing corrections:

- D122 restores msvcrt `acos`, `asin`, `cosh`, `log10`, `sinh`, `tan`,
  `tanh` to M8 (incoming-d122.tsv). Their partial status is unchanged.
- D117 moves `ReadFileEx` and `WriteFileEx` from M4 to M9 on kernelbase
  and kernel32, with inherited contract targets. They remain fail-closed stubs;
  no APC delivery or synchronous substitute is implemented.

P6 explicitly narrows the advanced resource/UI language parts of D60/D100;
core resource reads, enumeration, messages and version obligations remain M8.
P3/P4 retain the CRT subset, all D122 targets, existing exports and required
corpus imports. P9 retains visibility of Python's GetNumaHighestNodeNumber
import despite its M11 destination. `later` remains explicitly unscheduled
(plan §5.1). The seventh disposition class is pending the user's choice between
`missing-retained` and the provisional `stub-retained` report bucket. Preserve
phase-1 classification_note verbatim; introduce no new api/status.txt keyword.

Re-derive retained missing APIs from the frozen TSV, then implement resources,
version, CRT, and remaining families in that order, with passing real tests at
each checkpoint. Math names (including `_except1`, `_fpieee_flt` and `_o_`
math exposures) are deferred to math review: no math source or test changes.
Missing/partial APIs are never promoted by bookkeeping alone. Tasks 18/19 and
Task 21 remain PROGRESS; no native Windows execution is available or claimed.
IMPLEMENTED remains 7. No new dependency, host library call, or syscall ABI.

Resource implementation follows existing ntdll image/guest-pointer access and
kernelbase wrappers. Initially support loaded PE32+ modules; data-file loading,
MUI satellites and full Windows language fallback remain explicitly partial
until implemented and tested. Public input, output and callback contracts come
from Microsoft Learn pages read 2026-11-05:

- https://learn.microsoft.com/en-us/windows/win32/api/libloaderapi/nf-libloaderapi-findresourceexw
- https://learn.microsoft.com/en-us/windows/win32/api/libloaderapi/nf-libloaderapi-loadresource
- https://learn.microsoft.com/en-us/windows/win32/api/libloaderapi/nf-libloaderapi-lockresource
- https://learn.microsoft.com/en-us/windows/win32/api/libloaderapi/nf-libloaderapi-sizeofresource
- https://learn.microsoft.com/en-us/windows/win32/api/libloaderapi/nf-libloaderapi-freeresource
- https://learn.microsoft.com/en-us/windows/win32/api/libloaderapi/nf-libloaderapi-enumresourcenamesexw
- https://learn.microsoft.com/en-us/windows/win32/api/libloaderapi/nf-libloaderapi-enumresourcelanguagesexw
- https://learn.microsoft.com/en-us/windows/win32/api/libloaderapi/nf-libloaderapi-enumresourcetypesexw
- https://learn.microsoft.com/en-us/windows/win32/debug/pe-format

The resource directory has three levels (type, name, language); counted UTF-16
names require temporary terminated callback strings. Resource HGLOBALs are
image-backed, not heap blocks; FreeResource is the documented obsolete FALSE
no-op. Precise undocumented Ldr ABI/error/fallback behavior and invalid resource
handle codes remain unverified Windows choices, recorded as partial rather
than inferred from Wine. Normal common behavior uses xtask oracle goldens.

D181 version checkpoint design (before implementation): share the standalone,
safe allocation-free `crates/pe/src/resource_file.rs` module with kernelbase by
`#[path]`, since the complete host `pe` crate requires std/goblin and cannot be
linked into a no_std DLL. This adds no dependency and keeps PE file parsing in
crates/pe. The module has explicit PeError variants; guest file I/O and pointer
copies stay in kernelbase. Read an ordinary file, never execute it to retrieve
version information. Initially support PE32+ RT_VERSION/ID 1 and a neutral/US
English/first language choice. Copy the VS_VERSION_INFO block with bounded
truncation; sizing and optional handle-zeroing follow Learn. ANSI paths use
existing ACP conversion. MUI merge/search order/ANSI query conversion are still
partial. Invalid flag/buffer error details without native evidence are explicit
unverified choices. VerFindFile initially supports private application files;
shared-system placement, search-path breadth and in-use detection stay missing.
Sources read 2026-11-05:
- https://learn.microsoft.com/en-us/windows/win32/api/winver/nf-winver-getfileversioninfoexw
- https://learn.microsoft.com/en-us/windows/win32/api/winver/nf-winver-getfileversioninfosizeexw
- https://learn.microsoft.com/en-us/windows/win32/api/winver/nf-winver-getfileversioninfow
- https://learn.microsoft.com/en-us/windows/win32/api/winver/nf-winver-verfindfilew

Resource checkpoint evidence: k32_resources_subset and ntdll_resources_subset
passed; the former independently asserts public fixture contracts, the latter
asserts the explicit undocumented subset/error choices. k32_resources remains
a separate oracle case awaiting capture: wineboot failed because wineserver
bind is denied (Operation not permitted). This is an environmental failure,
not an observed Wine/Windows behavior difference. No golden was invented.

D181 CRT checkpoint design (before implementation): UCRT alone owns the missing
aligned heap/environment/calendar exports in the frozen retained set; it contains
no missing direct msvcrt export. Preserve independent CRT errno, callbacks and
environment. Checked allocation/layout arithmetic goes in safe no_std crt;
UCRT stores its own aligned allocation header and marshals guest memory. Realloc
preserves the original on failure and recalloc zeroes only newly added bytes.
Invalid parameters use UCRT's existing handler. Requested-size accounting,
zero-size offset behavior and mismatched allocation metadata remain partial
until Windows evidence; no cross-CRT forwarding or new-mode completion claim.

_putenv updates the UCRT environment tables, synchronizing an already-created
wide table through existing ACP conversion, without changing msvcrt state.
Initial-environment snapshot and OS synchronization breadth remain partial.
_getmaxstdio/_setmaxstdio enforce the real stream-table limit; this checkpoint
supports 20..512, not Windows' documented extension to 8192. Requests above
512 fail visibly rather than advertising unavailable slots. Calendar asctime
formatting is pure crt logic, with per-thread narrow/wide buffers in UCRT.
The initial coverage uses self-checking cases under the explicitly recorded
subset policy; oracle capture is still unavailable due to Wine's denied socket.
Sources read 2026-11-05 (failed bare URLs were retried with view=msvc-170):
- https://learn.microsoft.com/en-us/cpp/c-runtime-library/reference/aligned-malloc
- https://learn.microsoft.com/en-us/cpp/c-runtime-library/reference/aligned-free
- https://learn.microsoft.com/en-us/cpp/c-runtime-library/reference/aligned-msize
- https://learn.microsoft.com/en-us/cpp/c-runtime-library/reference/aligned-offset-malloc?view=msvc-170
- https://learn.microsoft.com/en-us/cpp/c-runtime-library/reference/aligned-offset-realloc?view=msvc-170
- https://learn.microsoft.com/en-us/cpp/c-runtime-library/reference/aligned-offset-recalloc?view=msvc-170
- https://learn.microsoft.com/en-us/cpp/c-runtime-library/reference/aligned-realloc?view=msvc-170
- https://learn.microsoft.com/en-us/cpp/c-runtime-library/reference/aligned-recalloc?view=msvc-170
- https://learn.microsoft.com/en-us/cpp/c-runtime-library/reference/putenv-wputenv?view=msvc-170
- https://learn.microsoft.com/en-us/cpp/c-runtime-library/reference/setmaxstdio
- https://learn.microsoft.com/en-us/cpp/c-runtime-library/reference/asctime-s-wasctime-s

D181 remaining-message checkpoint: implement bounded RtlFindMessage over the
loaded-image resource reader, returning the original MESSAGE_RESOURCE_ENTRY.
Microsoft documents the table and entry layout, but a primary standalone
RtlFindMessage ABI/error specification was not found. Its type/name-1 lookup,
NT signature and missing-ID status are explicitly unverified Windows choices;
keep partial, with a self-checking synthetic-image case. No Wine code is used.
RtlLoadString and RtlFormatMessage/Ex remain missing rather than guessing their
undocumented argument/parse-context semantics. Sources read 2026-11-05:
- https://learn.microsoft.com/en-us/windows/win32/api/winnt/ns-winnt-message_resource_data
- https://learn.microsoft.com/en-us/windows/win32/api/winnt/ns-winnt-message_resource_entry
- https://learn.microsoft.com/en-us/windows/win32/debug/pe-format

## D182. Task 21 phase 3: corpus-required CRT exports and the oracle (M8b)

wcsxfrm English-US keys remain open: D212 STOP (run 42259262682).

Superseded in part by D204 (run 42213276670).

Recorded 2026-11-05 before phase-3 implementation, by the Claude Code
phase-3 session. It changes no scope, milestone or status vocabulary; it
records the design of the retained exports implemented in this phase.

**Re-derived state.** At the start of the phase `cargo xtask api-status --list
'*' --target M8` gives 1843 reference rows: 429 tested, 300 implemented, 966
partial, 148 missing. The 148 missing rows are 22 deferred math exposures, 27
exposures of the 15 phase-2 retained pairs (D181), and 99 exposures of
corpus-required pairs that phase 2 did not take up (phase 1's
`corpus-required` class: 108 rows, 59 host/name pairs, all still missing).
Phase 3 starts with the corpus-required CRT pairs, because approved corpus
programs import them.

**Oracle availability.** `cargo xtask oracle` works in this session's
environment (Wine 11.21; wineserver binds its socket). Normal behaviour gets
oracle goldens through that command only; documented Windows behaviour that
Wine does not share goes in `oracle = no` cases under D49. No golden is
written by hand. The D181 `k32_resources` golden was recorded the same way.

**Bounded string copies (`strcpy_s`, `strcat_s`, `strncpy_s` and the wide
forms; `wcstok_s`).** The decisions are pure arithmetic in a new safe
`crt::secure` module with host tests; ucrtbase copies the guest units.
Microsoft Learn's error tables apply: NULL destination is `EINVAL` with the
destination unchanged; NULL source is `EINVAL` with the first unit cleared;
a destination too small is `ERANGE` with the first unit cleared; `strcat_s`
on an unterminated destination is `EINVAL`, unchanged; `strncpy_s` copies the
lesser of `count` and the source length, `_TRUNCATE` copies what fits and
returns `STRUNCATE` (80) if anything was cut. Every error invokes the
invalid-parameter handler and sets `errno`. A size of 0 cannot have its first
unit cleared: Learn's `strcpy_s`/`strcat_s` tables say `ERANGE` while its
`strncpy_s` table says `EINVAL`, unchanged; all three use `EINVAL`,
unchanged (the parameter "must be greater than zero"). That is an unverified
choice. `wcstok_s` follows the `strtok_s` table.

Superseded in part by D204 (run 42213276670).

**Restartable and bounded conversions (`mbrtowc`, `mbrlen`, `wcrtomb`,
`mbstowcs_s`, `wcstombs_s`).** Over D177's locales. `mbstate_t` is UCRT's
8-byte object; its content is ours: pending UTF-8 lead and continuation
bytes for the multibyte direction, a pending high surrogate for `wcrtomb`.
NULL state uses one internal object per function. The restartable UTF-8
decoder is pure `crt` logic with host tests. Results follow Learn: 0 for the
null character, 1..count bytes, `(size_t)-2` for an incomplete but valid
prefix, `(size_t)-1` with `EILSEQ`. A character outside the BMP cannot be one
`wchar_t`; `mbrtowc` reports it as `EILSEQ` (unverified choice, as D177's
`mbtowc`). The `_s` forms follow Learn's tables: the return count includes
the terminator, NULL destination with size 0 sizes the result, the
destination is always terminated, `_TRUNCATE` gives `STRUNCATE` when it cut,
too small is `ERANGE` with an empty destination, an unconvertible character
gives `EILSEQ`, a zero count and an empty destination, without the handler.

**Small exports.** `_byteswap_ushort`/`_byteswap_ulong`; `_getpid` is
`GetCurrentProcessId`; `clock` follows D178's msvcrt contract (elapsed time
since the CRT attached, in 1000 units, -1 when it does not fit), with the
overflow arithmetic in `crt`; `__sys_errlist`/`__sys_nerr` expose the
existing `strerror` table (43 entries); `_wassert` writes Learn's message
"Assertion failed: <expr>, file <file>, line <n>" on stderr and calls
`abort`; `_wputenv`/`_wputenv_s` share `_putenv`'s table update (D181) with
the wide table first; `wcscoll`/`wcsxfrm` are ordinal in D107's locales,
which is the "C" locale's documented behaviour and only a subset of the
English (United States) locale's linguistic order (partial); vcruntime140's
`strrchr` forwards to ucrtbase as its `strchr` and `strstr` do. `_heapmin`
releases nothing and returns 0: a success stub, which claude.md allows only
because a target program (corpus-python) imports it; recorded as `stub`.
`_seh_filter_dll` has no Microsoft documentation of its filter decision and
stays missing.

Statuses are `tested` only where a passing case covers the whole documented
contract; every unverified choice above keeps its function `partial`.

Sources read 2026-11-05 (Microsoft Learn):
- https://learn.microsoft.com/en-us/cpp/c-runtime-library/reference/strcpy-s-wcscpy-s-mbscpy-s?view=msvc-170
- https://learn.microsoft.com/en-us/cpp/c-runtime-library/reference/strncpy-s-strncpy-s-l-wcsncpy-s-wcsncpy-s-l-mbsncpy-s-mbsncpy-s-l?view=msvc-170
- https://learn.microsoft.com/en-us/cpp/c-runtime-library/reference/strcat-s-wcscat-s-mbscat-s?view=msvc-170
- https://learn.microsoft.com/en-us/cpp/c-runtime-library/reference/strtok-s-strtok-s-l-wcstok-s-wcstok-s-l-mbstok-s-mbstok-s-l?view=msvc-170
- https://learn.microsoft.com/en-us/cpp/c-runtime-library/reference/mbrtowc?view=msvc-170
- https://learn.microsoft.com/en-us/cpp/c-runtime-library/reference/mbrlen?view=msvc-170
- https://learn.microsoft.com/en-us/cpp/c-runtime-library/reference/wcrtomb?view=msvc-170
- https://learn.microsoft.com/en-us/cpp/c-runtime-library/reference/mbstowcs-s-mbstowcs-s-l?view=msvc-170
- https://learn.microsoft.com/en-us/cpp/c-runtime-library/reference/wcstombs-s-wcstombs-s-l?view=msvc-170

Cited by Learn title only, not re-fetched in this session (unverified here):
"_byteswap_uint64, _byteswap_ulong, _byteswap_ushort", "_getpid", "clock",
"errno, _doserrno, _sys_errlist, and _sys_nerr", "assert macro, _assert,
_wassert", "_putenv_s, _wputenv_s", "_heapmin", "strcoll functions",
"strxfrm, wcsxfrm".

D182 continuation (2026-11-05, same session, after the first checkpoint):

- **Positional and secure printf.** `crt::printf` gains a `positional`
  configuration and an `Env::seek`. Every Win64 variadic argument takes one
  8-byte slot, so position n is slot n-1. Before writing, a `_p` format is
  checked against Learn's "printf_p Positional Parameters": no mixing of
  positional and ordinary specifications, every parameter from 1 to the
  highest used is used, positions 1.._ARGMAX (100); otherwise the handler
  runs and the call is -1 with `EINVAL`. Learn's examples are host tests.
  The `_p` buffer functions keep `__stdio_common_vsprintf`'s option rules.
  `__stdio_common_vf(w)printf_s` are the stream functions without positions:
  Learn's printf_s difference (format validation) is what every UCRT printf
  here already does. `__stdio_common_vsn(w)printf_s` follow Learn's
  `_vsnprintf_s` behaviour summary; where it has two rows for count 0 with a
  buffer, the specific row (terminate, -1) is used; a `%c` encoding error
  fails the call rather than skipping the character (partial).
  Learn page read: https://learn.microsoft.com/en-us/cpp/c-runtime-library/printf-p-positional-parameters?view=msvc-170 ,
  https://learn.microsoft.com/en-us/cpp/c-runtime-library/reference/printf-s-printf-s-l-wprintf-s-wprintf-s-l?view=msvc-170 ,
  https://learn.microsoft.com/en-us/cpp/c-runtime-library/reference/vsnprintf-s-vsnprintf-s-vsnprintf-s-l-vsnwprintf-s-vsnwprintf-s-l?view=msvc-170 .
Superseded in part by D204 (run 42213276670).

- **Files and descriptors** (`_getdrive`, `_mkdir`, `_wmkdir`, `_wrmdir`,
  `_wchmod`, `_wgetcwd`, `_wstat64i32`, `_findfirst64i32`,
  `_findnext64i32`, `_findclose`, `_dup`, `_dup2`, `_locking`, `_fsopen`,
  `freopen_s`) over kernelbase, in a new `ucrtbase::fsops` module and
  `stdio`. `_wrmdir` reports `ENOTEMPTY` for ERROR_DIR_NOT_EMPTY and
  ERROR_DIRECTORY (the oracle agrees). `_dup2` does not change the standard
  handles for 0..2. `_locking` uses exclusive locks and ten one-second
  retries. Their Learn pages were cited by title only; argument-check
  details stay partial until read.
- **NLS.** `CompareStringOrdinal` (code-unit order; ignore-case over D178's
  casing table only; a negative count is NUL-terminated, as the oracle, where
  Learn names -1), `GetUserDefaultLCID` (0x409), `IsValidLocale` (0x409
  only).
- **`_wassert`** ends its message with a blank line: Learn gives no line
  ending, the oracle prints "\r\n\r\n". The `crt_wassert` case clears
  `_CALL_REPORTFAULT` first, because UCRT's abort otherwise fast-fails
  (minwine does; Wine does not), and Learn's exit code 3 is what the case
  checks.
- **Oracle observations used as D49 differences** (Wine 11.21 through
  `cargo xtask oracle` and a direct run of each `_windows` case): Wine's
  `strcat_s` on an unterminated destination gives ERANGE; its `strncpy_s`,
  `wcsncpy_s` and `wcscat_s` skip the handler; its UTF-8 `mbrtowc`/`mbrlen`
  do not restart (2 and U+FFFD for a split U+20AC; 0x80 accepted); its
  `mbstowcs_s` returns 0 with `*ret` (size_t)-1 on an invalid character; its
  `_sys_errlist[ERANGE]` is the host's text; it skips the handler for the
  D182 file argument checks and leaves `errno` 0 on `_locking` conflicts; its
  `_vsnprintf_s(NULL, 0, 0, ...)` returns 1 (Learn: 0) and it faults writing
  to NULL for `_vsnprintf_s(NULL, 4, 0, ...)`. Wine agrees with D182's
  size-0 `EINVAL` choice. Wine rejects a `_p` parameter used with two types
  (`%1$ls` and `%1$d`); Learn does not say, and minwine does not check
  types. None of these is a Windows observation.
- **Evidence references.** For M8 rows, the obsolete `broker::tests::m4` and
  `broker::tests::sections` references now name `nt_layer::tests::m4` and
  `nt_layer::tests::sections` (D90 renamed the crate); both modules pass.
  The remaining stale M8 references are math rows (`crt::math::private_class`,
  `conformance:math_polynomial`, `_set_controlfp`'s `tests=none`), left for
  the deferred math review. Stale references of non-M8 rows (105, mostly
  `broker::tests::m4`/`m6`) are outside this task and unchanged.

## D183. Task 21 phase 4: scanf, locale basics, NT message functions and `_seh_filter_dll` (M8b)

Recorded 2026-11-05 before phase-4 implementation, by the Claude Code
phase-4 session. It changes no scope, milestone or status vocabulary. It
designs the 25 non-math M8 exposure rows still missing after D182
(`cargo xtask api-status --list '*' --target M8 --status missing`, minus the
22 math rows deferred to the math review). The math names (`_dexp`,
`_dnorm`, `_except1`, `_fdexp`, `_fdnorm`, `_fpieee_flt`, `_ldexp`,
`_o__dnorm`, `_o__except1`, `_o__fdexp`, `_o__ldexp`) are not touched.

| Family | Direct exports (host) | Exposure rows |
|---|---|---:|
| UCRT scanf | `__stdio_common_vsscanf`, `_vswscanf`, `_vfscanf`, `_vfwscanf` (ucrtbase) | 8 |
| Locale basics | `GetLocaleInfoA`, `GetLocaleInfoW`, `GetLocaleInfoEx`, `CompareStringW`, `GetDateFormatW`, `GetTimeFormatW` (kernelbase, kernel32 forwarders) | 12 |
| NT messages | `RtlFormatMessage`, `RtlFormatMessageEx`, `RtlLoadString` (ntdll) | 3 |
| SEH helper | `_seh_filter_dll` (ucrtbase) | 2 |

Pure logic goes in safe `no_std` host-tested crates (`crt::scanf`,
`crt::nls`, `rtl::message`); guest memory access stays in the DLLs.

**scanf.** `crt::scanf` (D106) becomes generic over the unit (narrow
bytes, UTF-16 units) and takes UCRT's options word: `SECURECRT` (1),
`LEGACY_WIDE_SPECIFIERS` (2), `LEGACY_MSVCRT_COMPATIBILITY` (4, accepted,
no effect here). Learn's tables decide the conversions: `c`, `s`, `[` take
the function's width, `C`, `S` the other, `h` narrow, `l`/`w` wide; in the
wide functions the natural width is wide under `LEGACY_WIDE_SPECIFIERS`
(mingw's default) and narrow without it, as D106 already records for both
families. Narrow input stored wide goes through the locale's multibyte
conversion (D177), wide input stored narrow through the code page; an
unconvertible character is a matching failure (unverified choice). The
secure forms read an `unsigned` size slot after each `c`/`C`/`s`/`S`/`[`
destination that is assigned; a field that does not fit with its
terminator (or, for `%Nc`, N units) writes nothing, ends the scan and is
not counted, as the scanf_s page states ("nothing is written to the
buffer"); errno is left unchanged (unverified choice). `a`/`A` read
hexadecimal floats (Learn). An unknown conversion character is matched as
an ordinary character (Learn: "treated as an ordinary sequence of
characters"). The result is the assignment count, or EOF when the input
ends before the first conversion, including input that is only white
space (Learn, C). The string functions read `count` units, or to the NUL
when the count is `(size_t)-1`; a NUL inside the count ends the input
(oracle agrees). NULL input or format, NULL stream, and a zero count
(Learn's `_snscanf`) invoke the handler and give EOF with `EINVAL`. The
stream functions lock the stream, read through its buffer, and return
every character read but not consumed (the character that stopped a field)
to it. `fwscanf` on an ANSI-mode stream converts the locale's multibyte
characters (Learn: "behave identically if the stream is opened in ANSI
mode"); Unicode stream modes stay a named gap (partial). Positional
parameters do not exist for scanf; `crt::printf`'s positional work is
unchanged.

**Locale basics (D107's English (United States) only).** `GetLocaleInfoW/A`
accept the LCIDs D178 knows except the invariant locale (0, 0x400, 0x800,
0x409), `GetLocaleInfoEx` NULL, `LOCALE_NAME_SYSTEM_DEFAULT` and "en-US"
(ASCII case-insensitive). The invariant locale's different data is not
retained: LOCALE_INVARIANT and "" fail with `ERROR_CALL_NOT_IMPLEMENTED`;
other LCIDs and names fail with `ERROR_INVALID_PARAMETER`, as D178. A
declared table of LCTYPE values holds strings fixed by documented facts
(LCID 0409, ISO 639/3166 codes, English names, code pages 1252/437,
D177's lconv separators, the en-US day and month names Learn's format
picture page uses, the en-US date/time pictures). Their exact Windows text
for every field is unverified on Windows and checked against the oracle;
a field where they differ goes to a D49 case. An LCTYPE outside the table
fails with `ERROR_CALL_NOT_IMPLEMENTED` (never a guessed value).
`LOCALE_NOUSEROVERRIDE` and `LOCALE_USE_CP_ACP` are accepted (no user
overrides exist); `LOCALE_RETURN_NUMBER` returns the number for the `I`
fields (2 units for W/Ex, 4 bytes for A, Learn) and `ERROR_INVALID_FLAGS`
on a string field (unverified choice). `cchData` 0 returns the size with
the terminator; too small gives `ERROR_INSUFFICIENT_BUFFER` (Learn); a
negative size or a NULL buffer with a size gives `ERROR_INVALID_PARAMETER`
(unverified choice). The A form converts with the ACP (all retained data
is ASCII).

`GetDateFormatW`/`GetTimeFormatW` implement Learn's format pictures and
flags: `d dd ddd dddd M MM MMM MMMM y yy yyyy yyyyy g gg` and `h hh H HH m
mm s ss t tt`, quoted text with `''` as a quote, more than four (date) or
two (time) letters clamped, `y` as `yy` and `yyy` as `yyyy` (GetDateFormatEx's
remarks; the picture page's "last digit" for `y` conflicts, the oracle
follows the remarks). DATE_SHORTDATE (default), DATE_LONGDATE,
DATE_YEARMONTH with no format; a flag with a format (LOCALE_NOUSEROVERRIDE
included, oracle agrees), or two format flags together, is
`ERROR_INVALID_FLAGS` (Learn's "cannot be used with" rows), and so are
undocumented bits; DATE_USE_ALT_CALENDAR formats normally ("if one
exists": en-US has none, unverified); DATE_MONTHDAY, DATE_LTRREADING,
DATE_RTLREADING and DATE_AUTOLAYOUT fail with `ERROR_CALL_NOT_IMPLEMENTED`
(no reading marks or month/day pattern retained). The day of week is computed,
the time members of a date ignored and vice versa, years 1601..30827
(Learn: earliest date January 1, 1601); out-of-range members give
`ERROR_INVALID_PARAMETER`. The era string for `g` is "A.D." (unverified).
TIME_NOMINUTESORSECONDS / TIME_NOSECONDS drop those pictures and the
non-white-space separators next to them (the oracle's reading of Learn's
"removes the separators following the minutes and/or seconds", which
literally applied would also remove the space before "PM"; unverified),
TIME_NOTIMEMARKER drops the marker and the separators before and after it
(Learn; Wine keeps the one after, D49), TIME_FORCE24HOURFORMAT uses 24-hour
hours and keeps the marker (Learn). NULL date/time uses `GetLocalTime`. English genitive month names
equal the nominative ones.

D188 correction (native run42085711142): the old statements "`y` as `yy`"
and "drop those pictures and the non-white-space separators next to them"
were incomplete. D187 corrected the year; D188 pins quoted separators and
PM `ttt` against probe_nls-stdout.txt:806,815,1003-1166. Quoted literals
before removed fields survive; subsequent literal deletion and whitespace
follow the captured matrix. The odd single-P truncation is bounded to the
captured picture/hour, with broader behavior explicitly unverified. Reading
layout, other locales and font data remain named partial subsets.

`CompareStringW` implements the documented word sort for the strings it
can order without a weight table: ASCII letters, digits, hyphen and
apostrophe. Alphanumerics compare case-insensitively first (digits before
letters, letters alphabetical), then lowercase before uppercase at the first
case difference (oracle agrees; unverified on Windows); in word sort the
hyphen and apostrophe are ignored until everything else is equal, then the
string without them sorts first (Learn's coop/co-op table); SORT_STRINGSORT
makes them symbols that sort before alphanumerics, apostrophe before
hyphen (unverified). NORM_IGNORECASE, LINGUISTIC_IGNORECASE drop the case
level; NORM_IGNORESYMBOLS drops hyphen and apostrophe; NORM_IGNORENONSPACE,
LINGUISTIC_IGNOREDIACRITIC, NORM_IGNOREKANATYPE, NORM_IGNOREWIDTH,
NORM_LINGUISTIC_CASING and LOCALE_USE_CP_ACP have no effect on these
characters; SORT_DIGITSASNUMBERS compares digit runs by value (Learn's "2
before 10"; leading zeros do not count, unverified). In word sort the
string without a hyphen or apostrophe sorts first, then the one whose
first such character comes later, then the apostrophe before the hyphen
(oracle; unverified). Any other unit (including a NUL inside a counted
string) fails with `ERROR_CALL_NOT_IMPLEMENTED`; unknown flags with
`ERROR_INVALID_FLAGS`;
NULL strings with `ERROR_INVALID_PARAMETER`. Negative counts are
NUL-terminated (Learn). Partial: no Unicode collation table.

**NT message functions (undocumented NT interface).** No Microsoft
documentation of `RtlFormatMessage`, `RtlFormatMessageEx` or
`RtlLoadString` exists. The signatures used are the ones the Windows SDK's
user-mode callers would need to share with FormatMessage, observed through
the Wine oracle for the two it exports:
`NTSTATUS RtlFormatMessage(PCWSTR format, ULONG width, BOOLEAN
ignore_inserts, BOOLEAN ansi_args, BOOLEAN args_are_array, va_list *args,
PWSTR buffer, ULONG bytes, ULONG *returned)` and `RtlFormatMessageEx` with
a final `ULONG flags`. The text rules are FormatMessage's (Learn): `%1`..
`%99` with optional `!printf!`, `%0`, `%n`, `%t`, `%r`, `%%` and other
escaped characters, ignore-inserts copies inserts as written and keeps
`%n`. Choices observed with the oracle (Wine 11.21) and unverified on
Windows: sizes and the returned length are bytes including the
terminator; too small gives STATUS_BUFFER_OVERFLOW with the units that
fit written and the length untouched; a missing argument list, a trailing
`%` or an unterminated `!` gives STATUS_INVALID_PARAMETER; width 0 writes
a lone CR or LF as CR LF; width 0xFF turns source line breaks into spaces;
`ansi_args` makes `%s` inserts ANSI and `%S` wide; a NULL string insert is
"(null)"; `RtlFormatMessageEx`'s flags are ignored. A NULL returned-length
pointer is allowed (unverified; Wine faults). Other widths follow Learn's
FormatMessage rule: lines of at most `width` characters broken at white
space, source line breaks as spaces, a word never split; Wine splits long
words and breaks earlier, so wrapping is a D49 case. `*` widths and
precisions follow Learn's FormatMessage examples: they come from the
insert's own slots; with an argument array the next inserts keep their
numbers, with a `va_list` each extra slot shifts the following ones.
Floating-point conversions (Learn: not supported) and `%n` in an insert
are STATUS_INVALID_PARAMETER (unverified choice; Wine prints the letter).
Wine does not export `RtlLoadString`;
its subset is built over D181's resource reader and the documented
RT_STRING layout (16 counted strings per block, block `id / 16 + 1`):
`NTSTATUS RtlLoadString(PVOID module, ULONG id, PCWSTR language, ULONG
flags, PCWSTR *string, PUSHORT length, PWSTR language_name, PULONG
language_length)` returns a pointer to the counted, unterminated string in
the image and its length in characters. A NULL language and flags 0 only;
a language, language-name output or nonzero flags give
STATUS_NOT_IMPLEMENTED; a missing block gives the resource lookup's status,
an empty entry STATUS_RESOURCE_NAME_NOT_FOUND. All unverified; partial,
self-checking case (oracle = no, D49: Wine lacks the function).

D188 correction: the old "`RtlFormatMessageEx`'s flags are ignored" is
still an unverified ABI candidate: four native insert calls faulted. New
pointer-context probes must establish it. The old "too small gives
STATUS_BUFFER_OVERFLOW with the units that fit written" omitted insert-local
termination (probe_rtlmessage-stdout.txt:81-86). D188 fixes that bounded path
and public FormatMessageW width integration, with126 native control replays.
RtlFindMessage and RtlLoadString remain unverified; new fixture calls observe
them rather than treating export presence as a behavior test.

**`_seh_filter_dll`.** Undocumented. The oracle returns
EXCEPTION_CONTINUE_SEARCH (0) for every code, with or without a signal
handler installed, without calling the handler (unlike `_seh_filter_exe`).
minwine implements that decision; unverified on Windows.

D188 correction: D187 verified the66 captured DLL calls on this build. The
EXE control's privileged-instruction handler remains installed, unlike the
shared one-shot delivery assumption (probe_seh_filter-stdout.txt:115). D188
pins this synthetic call and adds repeated direct/real-instruction probes;
real dispatch and other builds remain unverified.

**Oracle cases.** `crt_scanf21`, `k32_nls_basics21`, `ntdll_rtlmessage21`
and `crt_seh_filter_dll` get goldens from `cargo xtask oracle` only (run
twice, compared). Documented behaviour Wine does not share goes in
`crt_scanf21_windows`, `k32_nls_basics21_windows` and
`ntdll_rtlmessage21_windows` (oracle = no, D49); RtlLoadString is in the
latter. Statuses are `tested` only where a passing case covers the whole
declared contract; every unverified choice or named gap keeps `partial`.

Sources read 2026-11-05 (Microsoft Learn):
- https://learn.microsoft.com/en-us/cpp/c-runtime-library/format-specification-fields-scanf-and-wscanf-functions?view=msvc-170
- https://learn.microsoft.com/en-us/cpp/c-runtime-library/scanf-type-field-characters?view=msvc-170
- https://learn.microsoft.com/en-us/cpp/c-runtime-library/scanf-width-specification?view=msvc-170
- https://learn.microsoft.com/en-us/cpp/c-runtime-library/reference/sscanf-sscanf-l-swscanf-swscanf-l?view=msvc-170
- https://learn.microsoft.com/en-us/cpp/c-runtime-library/reference/sscanf-s-sscanf-s-l-swscanf-s-swscanf-s-l?view=msvc-170
- https://learn.microsoft.com/en-us/cpp/c-runtime-library/reference/scanf-s-scanf-s-l-wscanf-s-wscanf-s-l?view=msvc-170
- https://learn.microsoft.com/en-us/cpp/c-runtime-library/reference/snscanf-snscanf-l-snwscanf-snwscanf-l?view=msvc-170
- https://learn.microsoft.com/en-us/cpp/c-runtime-library/reference/fscanf-fscanf-l-fwscanf-fwscanf-l?view=msvc-170
- https://learn.microsoft.com/en-us/windows/win32/api/winnls/nf-winnls-getlocaleinfow
- https://learn.microsoft.com/en-us/windows/win32/api/winnls/nf-winnls-getlocaleinfoex
- https://learn.microsoft.com/en-us/windows/win32/intl/locale-information-constants
- https://learn.microsoft.com/en-us/windows/win32/api/datetimeapi/nf-datetimeapi-getdateformatw
- https://learn.microsoft.com/en-us/windows/win32/api/datetimeapi/nf-datetimeapi-getdateformatex
- https://learn.microsoft.com/en-us/windows/win32/api/datetimeapi/nf-datetimeapi-gettimeformatw
- https://learn.microsoft.com/en-us/windows/win32/api/datetimeapi/nf-datetimeapi-gettimeformatex
- https://learn.microsoft.com/en-us/windows/win32/intl/day--month--year--and-era-format-pictures
- https://learn.microsoft.com/en-us/windows/win32/intl/hour--minute--and-second-format-pictures
- https://learn.microsoft.com/en-us/windows/win32/api/stringapiset/nf-stringapiset-comparestringw
- https://learn.microsoft.com/en-us/windows/win32/api/stringapiset/nf-stringapiset-comparestringex
- https://learn.microsoft.com/en-us/windows/win32/intl/handling-sorting-in-your-applications

D183 continuation (2026-11-05, same session, after implementation). The
paragraphs above were amended in place where the implementation settled a
choice (`y`, DATE_USE_ALT_CALENDAR, flags with a picture, time separators,
SORT_DIGITSASNUMBERS, `*` inserts); the initial draft said
`ERROR_CALL_NOT_IMPLEMENTED` for DATE_USE_ALT_CALENDAR and
SORT_DIGITSASNUMBERS and STATUS_NOT_IMPLEMENTED for `*`.

- **Oracle observations** (Wine 11.21, probes and the four oracle cases):
  `_seh_filter_dll` returns 0 for codes C0000005, E06D7363, C0000094,
  C000008E, C000001D, C0000096, 80000003, C00000FD and 40010005 in every
  signal mode, calling no handler. RtlFormatMessage: lengths in bytes with
  the terminator, STATUS_BUFFER_OVERFLOW leaves the length and writes the
  units that fit, STATUS_INVALID_PARAMETER for a trailing `%`, an
  unterminated `!` and inserts without arguments, Learn's two `*` examples
  give "  Bi Bob   Bill", RtlFormatMessageEx ignores its flags; a NULL
  length pointer faults (minwine allows it). Wine's width wrapping: lines
  end before the width is reached when they contain a space, and words
  longer than the width are split; Learn says neither. Wine's locale data
  agree with every retained LCTYPE text; Wine's GetDateFormatW accepts
  February 29, 2023 (March 1), ignores undocumented flags and DATE_LTRREADING,
  and prints the era as "AD" (`gg` as "ADAD"), so the era is not tested.
  Wine's scanf returns 0, not EOF, when the input ends after white space or
  a literal, fails `%la`, clears the first element of a secure buffer that
  is too small, ignores the scanf options word in the wide functions,
  skips the handler for a zero `_snscanf` length and faults on a NULL
  input. None of these is a Windows observation.
- **Evidence.** Host tests: `crt::scanf::tests` 6, `crt::nls::tests` 4,
  `rtl::message::tests` 4. Oracle cases (two identical captures each):
  `crt_scanf21`, `crt_seh_filter_dll`, `k32_nls_basics21`,
  `ntdll_rtlmessage21`. Self-checking cases (oracle = no, D49):
  `crt_scanf21_windows`, `k32_nls_basics21_windows`,
  `ntdll_rtlmessage21_windows` (RtlLoadString over the generated
  `tests/fixtures/task21/string_fixture.h` DLL). All 14 direct exports are
  `partial`: each declared contract contains unverified choices or named
  gaps (status comments in api/status.txt).

## D184. Task 21 math review: the eleven D161 names (M8b)

Recorded 2026-11-05 before implementation, by the Claude Code math-review
subagent, after the user approved implementing the 22 M8 exposure rows that
D161 and D181–D183 left `missing` (`cargo xtask api-status --list '*'
--target M8 --status missing`): `_dexp`, `_fdexp`, `_ldexp`, `_o__fdexp`,
`_o__ldexp`, `_dnorm`, `_fdnorm`, `_o__dnorm`, `_except1`, `_o__except1`,
`_fpieee_flt` in ucrtbase (11 direct exports) and their 11 API set rows
(api-ms-win-crt-math/-private/-runtime, which take the ucrtbase status). This
lifts D161's deferral for these names. It changes no scope, milestone,
D122 commitment, existing algorithm or status keyword; every new export is
`partial`. IMPLEMENTED stays 7; Tasks 18, 19 and 21 stay PROGRESS.

**Sources read.** Microsoft Learn
[floating-point primitives](https://learn.microsoft.com/en-us/cpp/c-runtime-library/reference/floating-point-primitives?view=msvc-170)
(syntax and remarks of `_dexp`/`_ldexp`/`_fdexp` and `_dnorm`/`_fdnorm`, and
the `_o_` names in its api_name list),
[_fpieee_flt](https://learn.microsoft.com/en-us/cpp/c-runtime-library/reference/fpieee-flt?view=msvc-170),
[Internal CRT globals and functions](https://learn.microsoft.com/en-us/cpp/c-runtime-library/internal-crt-globals-and-functions?view=msvc-170)
(lists `_except1` and `_o__except1` as undocumented implementation details),
and Microsoft's original UCRT headers as mirrored at
[corecrt_math.h](https://raw.githubusercontent.com/huangqinjin/ucrt/master/include/corecrt_math.h)
(exact prototypes, `_Inout_updates_(4)`/`(2)`, the little-endian
`_double_val`/`_float_val` word order `_D0_C = 3`) and
[fpieee.h](https://raw.githubusercontent.com/huangqinjin/ucrt/master/include/fpieee.h)
(`_FPIEEE_RECORD`, `_FPIEEE_VALUE`, the operation, format, rounding and
precision enumerations). No Microsoft page, header or source in the mirror
declares or describes `_except1`. The D161 addendum's Windows capture
establishes only that all eleven names exist in ucrtbase 10.0.26100.

**The oracle.** Wine 11.21 (`cargo xtask oracle`): `_dexp`, `_fdexp`,
`_ldexp`, `_dnorm`, `_fdnorm` and their `_o_` forms are unimplemented stubs
(the first call aborts: "Call from ... to unimplemented function
ucrtbase.dll._dexp"). Its `_fpieee_flt` returns 0 and never calls the
handler, for IEEE and other codes alike; Learn requires the handler call, so
Wine is not followed there. Its `_except1` works and is the only behavioural
evidence for that name.

**`_dexp`, `_ldexp`, `_fdexp`, `_o__fdexp`, `_o__ldexp` (documented).**
`short _dexp(double *px, double y, long exp)` (binary64 for `_ldexp`,
binary32 for `_fdexp`; Windows `long` is 32 bits). Store `y * 2^exp` in
`*px`, rounded once in the current MXCSR mode, and return `fpclassify` of
`y` when it is a NaN or infinity and of the stored value otherwise. The
arithmetic is D156's `_dscale` candidate applied to `y` (same rounding,
DAZ/FTZ, flags, quieted signaling NaN, errno and math-error handler policy
through the D154 App/OS state); `_o_` forms use the OS state. Unverified on
Windows: errno, the handler, status flags and the stored NaN payload, which
Learn does not mention.

**`_dnorm`, `_fdnorm`, `_o__dnorm` (documented, literal reading).**
`short _dnorm(unsigned short *ps)` over four (two for `_fdnorm`)
little-endian words, the high word last. Learn: normalize the fraction of an
underflowed value, adjust the characteristic to match, and return
`fpclassify` of the input when it is a NaN or infinity and of the output
otherwise. Chosen: a subnormal input's fraction is shifted left until its
leading one reaches the implicit-bit position, that bit is dropped, the sign
is kept and the characteristic field stays 0 (the adjusted characteristic,
`1 - shift`, is not representable in the field); the return is then
`fpclassify` of those output words (FP_SUBNORMAL, or FP_ZERO when the input
was a power of two). Zero, normal, infinite and NaN inputs are left
unchanged and their class is returned. No floating-point state or errno is
touched. **Open question:** Learn's return sentence repeats the
`_dscale` wording; a primitive whose stated job is adjusting the
characteristic plausibly returns that characteristic instead. Without a
Windows capture the literal text is followed and the row stays `partial`.

D188 correction: the old "the return is then `fpclassify` of those output
words" and "Zero, normal, infinite and NaN inputs are left unchanged" were
disproved by the715 captured tuples. D187 corrected runtime behavior; D188
corrects tests to exact observed characteristics/words (min64 input1 ->
(0,-51) at probe_math-stdout.txt:38; min32 ->(0,-22) at609). Uncaptured
legacy assertions are preserved as historical unverified claims and their
inputs are appended to the next probe, never assigned guessed native values.


**`_fpieee_flt` (documented, x64 subset).**
`int _fpieee_flt(unsigned long code, EXCEPTION_POINTERS *info,
int (*handler)(_FPIEEE_RECORD *))`. For the IEEE codes
STATUS_FLOAT_DENORMAL_OPERAND, _DIVIDE_BY_ZERO, _INEXACT_RESULT,
_INVALID_OPERATION, _OVERFLOW, _UNDERFLOW, _MULTIPLE_FAULTS and
_MULTIPLE_TRAPS it decodes the faulting instruction at the context's Rip.
The decoded subset is the SSE/SSE2 scalar forms `addss/sd`, `subss/sd`,
`mulss/sd`, `divss/sd`, `sqrtss/sd`, `minss/sd`, `maxss/sd`, `cvtss2sd`
and `cvtsd2ss` (`F3`/`F2` prefix, optional REX, register or ModRM memory
source including SIB and RIP-relative). It fills a 112-byte x64
`_FPIEEE_RECORD` (fpieee.h layout: the four bit-field words, then three
16-byte-aligned 32-byte `_FPIEEE_VALUE`s at 16, 48 and 80) with RoundingMode
from MXCSR.RC, Precision `_FpPrecision24`/`_FpPrecision53` from the
destination format, Operation the `_XMMI*`/`_XMMI2*` code, Cause the
code's exception (from the unmasked pending MXCSR flags for the two
MULTIPLE codes), Enable the unmasked exceptions, Status the MXCSR sticky
flags, the operand values and formats with OperandValid set, and Result's
format with OperandValid clear (a fault leaves no result). It calls the
handler once and returns its value. When that value is
EXCEPTION_CONTINUE_EXECUTION (-1) it writes Result.Value into the
destination register's low lane, clears the Cause flags from the context's
MXCSR (both copies) and advances Rip past the instruction. Any other code,
an instruction outside the subset, or a null pointer returns
EXCEPTION_CONTINUE_SEARCH (0) without calling the handler (Learn is
silent; for non-IEEE codes this matches the oracle). Unverified on Windows:
everything Learn leaves out, namely Precision, Status, packed and other
instruction forms, the MXCSR clearing and the null-pointer result.

**`_except1`, `_o__except1` (no Microsoft contract).** The signature
`double _except1(unsigned long flags, int op, double arg, double result,
unsigned long cw, void *unknown)` is taken from Wine's export description
(cdecl `long long double double long ptr`, seen in a web search result;
no Wine code or data is used) and its behaviour from black-box oracle
probes. Chosen: `flags` bits 0x01 overflow, 0x02 underflow, 0x04 divide by
zero, 0x08 invalid, 0x10 inexact (other bits ignored); `cw` is an MXCSR
image; the exceptions are taken in the order invalid, divide by zero,
overflow, underflow, inexact, and the first one unmasked in `cw` raises its
STATUS_FLOAT_* code through RaiseException, continuable (flags 0) with one
parameter, as the oracle shows, before MXCSR is changed. The parameter's
content is not observable through the oracle (it is not `unknown`); D184
passes the address of a candidate `_FPIEEE_RECORD` (Operation `op`,
RoundingMode and Enable from `cw`, Precision 53, Cause the raised
exception, Status every flagged exception, Operand1 `arg`, Result
`result`). If the exception is continued, `result` is returned unchanged
and MXCSR takes `cw`'s control bits, keeping its sticky flags (the oracle's
behaviour). Otherwise a masked overflow returns infinity and a masked
underflow zero (with `result`'s sign), the other results are returned
unchanged, MXCSR's control bits become `cw`'s (`cw`'s own flag bits are not
added), the caller's sticky flags stay and the raised exceptions' flags are
added. `op` and `arg` serve only the record and `unknown` is not used; errno
and the math-error handler are not touched (none in the oracle), so
`_o__except1` is the same function. Deliberate differences from Wine 11.21
(self-checked under D49, kept out of the golden): Wine drops `cw`'s DAZ and
FTZ bits, sets no sticky flag when `cw` is not the default control word,
and raises an overflow for most combinations of two or more flags even when
all are masked; D184 applies the order above. Everything about
`_except1` is unverified on Windows; the row stays `partial`.

D188 correction: the old "errno and the math-error handler are not touched"
is disproved by probe_math-stdout.txt:760-823 and956-1018. D187 implemented
the App/OS split; D188 moves56 contradictory Wine assertions to236 native
D49 replays. The old "a masked overflow returns infinity" misses max finite
for cw7f80 (915/1081) and negative infinity for result+zero with cw1f80
(768/769/771,962-964). The old "continuable (flags 0)" is flag0x80 in
all40 captured records; "Precision 53" and "Status every flagged exception"
are replaced by native record bytes (858-948,1039-1114). The old "first one
unmasked" rule fails for the captured combined inputs, including fully
masked raises (919-942 and1085-1108); D188 corrects just those combinations.
Other masks, handler/record mutation, operation mapping beyond captured ops
and cross-build stability remain unverified and have additive probe groups.


**Tests.** Host unit tests in `crt` for the pure parts (normalization,
`_except1` dispatch, instruction decoding and record layout); the cheap math
unit tests only (the `math_reference` tests and
`analytic::analytic_complex_mathematical_acceptance` time out and are not
run). Guest cases: `math_dexp_dnorm` (oracle = no; Wine lacks the
functions), `math_except1` (oracle golden, captured twice), `math_except1_windows`
and `math_fpieee` (oracle = no) and `math_fpieee_codes` (oracle golden for
the non-IEEE codes and the instructions outside the subset).

## D185. CompareStringW over the root DUCET collation table (M8b Task 21)

CompareStringW corrected for the observed English-US pairs by D214 (run 42263530257).

Recorded 2026-11-05 by a Claude Code subagent, after the user approved the
Unicode Consortium's Default Unicode Collation Element Table (DUCET) as the
data source. It replaces D183's ASCII-only CompareStringW order; the other
D183 locale functions are unchanged. No milestone, scope rule or status
keyword changes; CompareStringW stays `partial`.

**Data (D177's pattern).** Pinned public inputs, checked by SHA-256 in the
offline generator `tools/nls/collation.py`, which writes
`crates/crt/src/collation_data.rs` (deterministic: two runs, identical
SHA-256 `603604c5f775f568e41f3b99587bdf124f08e7a3792486ad85cc29e1e3c8d91f`):

| Input | URL | SHA-256 |
|---|---|---|
| DUCET 16.0.0 | https://www.unicode.org/Public/UCA/16.0.0/allkeys.txt | `7b47769f4a95615ada83b6812dea1d2a76d74580b1e4d7af48d383eb902017f0` |
| UnicodeData 16.0.0 (D177's) | https://www.unicode.org/Public/16.0.0/ucd/UnicodeData.txt | `ff58e5823bd095166564a006e47d111130813dcf8bf234ef79fa51a870edb48f` |
| PropList 16.0.0 | https://www.unicode.org/Public/16.0.0/ucd/PropList.txt | `53d614508e2a0b2305a8aa21cd60d993de9326cdf65993660dfcce4503548583` |
| Blocks 16.0.0 | https://www.unicode.org/Public/16.0.0/ucd/Blocks.txt | `f3907b395d410f1b97342292ca6bc83dd12eb4b205f2a0c48efdef99e517d7b0` |

`allkeys.txt` is published under `Public/UCA/16.0.0/`, not `ucd/` (that path
is 404). Unicode 16.0.0 matches D177's classification data. Licence: the
Unicode License v3 (https://www.unicode.org/license.txt, fetched
2026-11-05, identical to `tools/nls/LICENSE-UNICODE.txt`, which now also
covers the collation data). No Windows, Wine or other implementation's
table is used. The table: 38443 single code points and 964 contiguous
contractions (at most three code points) pointing into 41418 packed
elements (primary << 16 | secondary << 5 | tertiary), each code point with
a "symbol" bit (UCD general category P* or S*, or a DUCET variable
element); the implicit-weight classes of UTS #10 section 10.1.3 for the
assigned code points DUCET does not list (Unified_Ideograph in the CJK
Unified/Compatibility Ideographs blocks: FB40; other Unified_Ideograph:
FB80; `@implicitweights` Tangut/Nushu/Khitan; other assigned, i.e. private
use: FBC0), 19 ranges; the `<wide>`/`<narrow>` decompositions for
NORM_IGNOREWIDTH; the digit-zero primary. Binary search at run time; no
allocation.

**Algorithm (`crt::collation`, host-tested; kernelbase stays the adapter).**
UTS #10 section 7: UTF-16 decoded to code points, collation elements by
longest contiguous match, non-zero weights compared level by level:
primary, secondary, tertiary (Learn's sort key: alphanumeric, diacritic,
case weights), then Learn's word-sort special level. Variable elements are
non-ignorable (Learn: punctuation and symbols "come before any
alphanumeric character"). Choices:
- Hangul syllables are canonically decomposed to jamo (DUCET has no
  syllable entries); no other normalization: DUCET's precomposed entries
  make precomposed and decomposed Latin equal (Learn's ü example), but
  marks in non-canonical order and discontiguous contractions (UTS #10
  S2.1.1-S2.1.3) are not handled.
- Learn ("Handling Sorting"): unassigned code points such as U+FFFF and
  U+058B "do not receive any weight"; so do noncharacters and unpaired
  surrogates (choice; UTS #10 allows U+FFFD or implicit weights instead).
  DUCET's completely ignorable characters (NUL, ZWNJ, ZWJ, the kashida
  U+0640, which CompareStringEx's remarks say is ignored) weigh nothing, so
  an embedded NUL in a counted string is ignored (D183 failed it).
- Word sort (default): U+002D and U+0027 weigh only at the special level,
  with D183's oracle-agreed rules kept (none first, then a later special
  character first, then the apostrophe). Other hyphen and apostrophe-like
  characters (U+2010, U+2019, U+FF0D...) are ordinary symbols (unverified).
- SORT_STRINGSORT: they get their DUCET weights, so HYPHEN-MINUS (020D)
  sorts before APOSTROPHE (0337). This changes D183's golden line
  "apostrophe hyphen, string sort" (Wine 11.21: apostrophe first, 1; DUCET:
  3). The line left `k32_nls_basics21` (golden re-recorded twice through
  `cargo xtask oracle`, otherwise unchanged) for `k32_collation21_windows`.
- NORM_IGNORESYMBOLS: characters with the symbol bit weigh nothing (Learn:
  "symbols and punctuation"; the EQUALS SIGN example; space included).
- NORM_IGNORECASE drops the tertiary level (Learn: "ignores any tertiary
  distinction", width included); LINGUISTIC_IGNORECASE maps the upper-case
  tertiaries 0x08..0x0C (UTS #10 section 10.2) to 0x02..0x06 (choice:
  "actual linguistic casing").
- NORM_IGNORENONSPACE drops the secondary level and the nonspacing
  elements (primary 0, secondary non-zero) at the tertiary level;
  LINGUISTIC_IGNOREDIACRITIC drops only those elements (Learn: "only actual
  diacritics, instead of ignoring the second sorting weight").
- NORM_IGNOREWIDTH maps a `<wide>`/`<narrow>` character to its counterpart;
  NORM_IGNOREKANATYPE maps katakana U+30A1..30F6, 30FD..30FE to hiragana
  (Learn's three-row example table holds).
- SORT_DIGITSASNUMBERS: a run of characters whose single element has a
  digit primary (all scripts' decimal digits share them) becomes the
  digit-zero primary, the count of significant digits, then those digits;
  leading zeros weigh nothing (D183).
- NORM_LINGUISTIC_CASING and LOCALE_USE_CP_ACP have no effect for en-US;
  undocumented flags stay ERROR_INVALID_FLAGS, NULL strings
  ERROR_INVALID_PARAMETER, other LCIDs ERROR_INVALID_PARAMETER (D183);
  negative counts are NUL-terminated (Learn); results CSTR_LESS_THAN (1),
  CSTR_EQUAL (2), CSTR_GREATER_THAN (3) (`crt::nls::cstr`). No input fails
  with ERROR_CALL_NOT_IMPLEMENTED any more.

**Oracle (Wine 11.21).** 55 comparisons of `k32_collation21` agree with
the oracle (golden recorded twice, identical). Six differ and are in
`k32_collation21_windows` (oracle = no, D49): one documented Windows rule
Wine does not follow (NORM_IGNORECASE makes FULLWIDTH B equal "b"; Wine:
greater) and five DUCET choices unverified on Windows: string-sort hyphen
before apostrophe; Thai SARA E + KO KAI equal to KO KAI + SARA E (Wine:
less); a Hangul syllable equal to its jamo (Wine: greater); hiragana
before katakana and half-width katakana after full-width (Wine: the
reverse in both).

**Unverified on Windows (for the Windows probe).** Windows' own sort
weights are not DUCET; every character-level order is unverified, in
particular the five above, punctuation order, digits vs. other scripts'
letters, the ignorable set, implicit weights for CJK/private use, the
special-level tie rules, LINGUISTIC_* approximations and
SORT_DIGITSASNUMBERS on non-ASCII digits. Named gaps (partial): locale
tailorings beyond the root order (Windows applies them per locale; D107
retains en-US only), normalization beyond Hangul and DUCET's precomposed
entries, discontiguous contractions, French secondary order, and the
CompareStringEx sort-version (NLSVERSIONINFO) contract.

Sources read 2026-11-05:
- https://learn.microsoft.com/en-us/windows/win32/api/stringapiset/nf-stringapiset-comparestringex
- https://learn.microsoft.com/en-us/windows/win32/api/stringapiset/nf-stringapiset-comparestringw
- https://learn.microsoft.com/en-us/windows/win32/api/winnls/nf-winnls-lcmapstringex
- https://learn.microsoft.com/en-us/windows/win32/intl/handling-sorting-in-your-applications
- https://www.unicode.org/reports/tr10/tr10-51.html (UTS #10, UCA 16.0.0)

## D186. Explicit native SEH import for the Task 21 Windows probes

Recorded 2026-11-05. Task 21 Windows Server 2025 run
[42084647629](https://github.com/enri1196/minwine/actions/runs/42084647629)
compiled all four probes but failed to link each with LNK2001 for
`__C_specific_handler`: MSVC's x64 `__try`/`__except` requires the helper,
and `/nodefaultlib` excludes its default runtime support. The earlier
llvm-mingw cross-build missed this because its Kernel32 import library
also supplies that symbol.

Build a one-symbol import library from `tests/windows-probes/task21/seh-handler.def`
with MSVC's `lib`, and link ntdll's native `__C_specific_handler` explicitly.
This preserves the probes' own entry point and absence of a linked CRT;
probed exports still resolve through `GetProcAddress`. Include the definition
file's hash in the source record and point build failures to `build-log.txt`.
Local LLVM cross-build/link checks pass for all four probes with imports
limited to Kernel32 and this ntdll helper; native MSVC execution remains to
be rerun. No runtime behaviour, API status or milestone gate changes.

## D187. Native Windows Task 21 observations and corrections (M8b)

Recorded 2026-11-05 before implementation. Authority: GitHub Actions run
42085711142, artifact `task21-windows-probe-windows-2025-42085711142`,
verified under `target/m8b/task21/windows-run/` (all 27 manifest entries).
SHA-256 of `SHA256SUMS` itself:
`e17564c907ff36106d36324bcdcea8ab830c896bae85fe510594806de3943b66`.
Environment: Microsoft Windows Server 2025 Datacenter, 24H2, build
26100, UBR 33674 (26100.33674), en-US. DLL versions: ntdll/ucrtbase
10.0.26100.33648, kernelbase 10.0.26100.33438, kernel32 10.0.26100.33296.
The source record is commit ad8876b; all five hashes match the starting
sources after LF-to-CRLF conversion (Windows checkout), with no source
content drift. No artifact executable is run here. Evidence and per-line
findings live in `target/m8b/task21/windows-findings/`; this is one Windows
build's observation, not a cross-version contract or a test promotion.

**Corrections and implementation plan.**
- D183 says `_seh_filter_dll` returns 0 "for every code" and
  "unverified on Windows". All 66 DLL filter calls return 0, including
  mismatched record codes and NULL info; no handler call or reset occurs.
  Narrow the statement to the probed codes/modes on this build. The
  implementation agrees; the EXE control demonstrably calls handlers.
  Earlier Wine mismatched-record behaviour does not override Windows.
- D183 says wrapping is "never inside a word". Native RtlFormatMessage
  and its FormatMessageW control both break at the width boundary, using
  the last space when present; equality with the width already breaks.
  Fix `rtl::message`, pin exact native wrapping and star-slot observations
  with host and D49 guest regressions. D183's unsupported floating/%n
  inserts were chosen as STATUS_INVALID_PARAMETER; Windows emits their
  conversion letter, and `%n` does not store. Fix the guest adapter.
  Preserve success length in bytes including NUL, overflow length sentinel
  and NULL returned-length support, which native Windows confirms.
- D183's Ex "final ULONG flags" signature and ignored-flags claim are
  unverified: all four insert calls fault with C0000005 before any output,
  including flags 0. The no-insert NULL-length Ex call succeeds with
  `abc`, a NUL, and untouched 2a2a guards. Do not infer the Ex insert ABI
  from that success or manufacture an access violation in minwine.
- D185's SORT_STRINGSORT DUCET punctuation choice is disproved: apostrophe
  precedes hyphen. A case difference also precedes a trailing punctuation
  difference (`a- < A`). Defer a trailing ASCII punctuation difference until after case while
  retaining punctuation's position among letters. Numeric digit runs use leading-zero count to
  break equal-value ties (`02 < 2`, `007 < 7`). Pin the entire ASCII
  comparison matrix/order in host tests plus a D49 guest case. 0x1000 is
  SORT_STRINGSORT, 0x0008 SORT_DIGITSASNUMBERS; 0x1008 combines them.
  Four other D185 choices (Thai, Hangul, two kana orders) are NOT probed:
  retain their unverified status and recommend adding observations later.
- D183's `y` as `yy` is disproved for years ending 00..09: one `y`
  prints the unpadded final two digits. Fix and test this separately.
  Era `g`/`gg` gives A.D. on this build, agreeing with the retained choice.
- D184's `_dnorm` literal fpclassify reading is disproved. Normalize the
  fraction bits regardless of exponent (normal/NaN/infinity included),
  retain sign, clear exponent, return `1 - shift`; a zero fraction returns
  1. `_o__dnorm` agrees with `_dnorm` for all captured tuples. No MXCSR,
  guard word or errno changes are observed, including three MXCSR states.
  Add exact native-vector tests. Existing math expectations are protected
  by the assignment pending clarification; do not weaken accuracy gates.
- D184's `_except1` signature is operational for these captured calls,
  including the fourth-position double result, fifth-position MXCSR
  image, SEH/VEH and `_o_` state split. Its semantic claims are not all
  correct: directed overflow can saturate to max finite, errno changes,
  App matherr runs for op 20 (exp), OS matherr does not, combined flags
  can raise despite all masks, and raised records differ. Treat uncovered
  combinations, callback-modified returns, other operations and version
  stability as unverified. Record exact discrepancies individually;
  implement only independently pinned changes, not guessed ABI breadth.

Probe warning: replace `(char)0xaa` with `(char)(0xaa - 0x100)` in
`probe_nls.c`, preserving the byte 0xaa while avoiding MSVC C4310. The
whole build log contains no other compiler/linker warning. Imports already
include ntdll's single `__C_specific_handler` per D186 as well as KERNEL32;
keep that existing exception and add no imports. No native rerun is possible.

Microsoft Learn sources (read 2026-11-05):
- https://learn.microsoft.com/en-us/windows/win32/api/stringapiset/nf-stringapiset-comparestringex
- https://learn.microsoft.com/en-us/windows/win32/api/winnls/nf-winnls-lcmapstringex
- https://learn.microsoft.com/en-us/windows/win32/api/winbase/nf-winbase-formatmessagew
- https://learn.microsoft.com/en-us/windows/win32/intl/day--month--year--and-era-format-pictures
- https://learn.microsoft.com/en-us/cpp/c-runtime-library/reference/floating-point-primitives?view=msvc-170

These pages document flag meanings and the public formatting/primitives,
not RtlFormatMessageEx's insert ABI, `_seh_filter_dll`, `_except1`, or
Windows' exact collation weights. Such details are build-specific probe
observations or explicitly unverified. No Wine code/table is used. No
scope/needs/status vocabulary/milestone change or promotion is authorized.
The completion record below will give final files, tests and verdict counts.

D187 implementation/evidence continuation (same session):

- `crt::collation` corrects string-sort ASCII punctuation/trailing case and
  numeric leading-zero ties, leaving generated collation data unchanged.
  `crt/tests/task21_windows.rs` consumes all 4,756 successful native CMP
  rows and all six exact native ORDER lists under the probe's stable
  insertion sort. The native matrix itself has a cycle under string sort:
  `a- < A < a'b < a-`. This explains why a Rust total-order sort initially
  produced another list despite matching the pair matrix; no total-order
  guarantee is asserted. The probe's `failed_compares` is zero for every
  ORDER and counts API failures, not transitivity failures.
- `rtl::message` implements native boundary wrapping (including adjacent
  spaces) and one-star va_list shifting. `rtl/tests/task21_windows.rs`
  checks 126 native wrapping cases; the 126 FormatMessageW controls agree
  with those NT results. The separate public kernelbase FormatMessageW
  adapter still lacks width handling: that control-derived discrepancy is
  recorded observe-more rather than claimed fixed by the NT helper.
- `guest-dlls/ntdll/src/message.rs` emits unsupported insert letters; the
  corrected D49 `ntdll_rtlmessage21_windows` and new `task21_native_windows`
  check the native results, including NULL-length terminator/guard bytes
  and `%n` not storing. Insert-local truncation/NUL placement still differs
  in the SIZE sweep and needs a bounded insert stage/error propagation;
  exact remaining lines and rationale are in findings.tsv.
- `crt::nls` corrects `y` zero-padding; kernelbase accepts the genitive flag
  on day names and rejects DATE_MONTHDAY with ERROR_INVALID_FLAGS for W
  (the native capture rejects it; it is an Ex flag, correcting D183's
  ERROR_CALL_NOT_IMPLEMENTED choice). Host tests and D49 guest cases pin
  these. Native A.D. era agrees. Quoted time-separator deletion and the
  unexpected `ttt` result remain disagreements requiring isolated native
  token/hex-buffer observations, rather than guessed arbitrary-picture
  behaviour. Reading marks/font data/additional locales remain named gaps.
- `crt::math::private_construct::normalize` now matches every one of the
  715 captured normalization tuples in host replay. New exact-vector host
  tests and the D49 guest case pin characteristics, words and guards,
  including three MXCSR starts and the OS twin. Keep `_o__dnorm` in future
  probes: it separately observes an undocumented twin and state effects.
- `crt::math::except_support` and the guest primitive adapters correct
  directed overflow and the pinned error-report categories, App errno vs
  OS errno, and App-only op20 `exp` callback. The guest test covers all
  observed single masked categories (1,2,4,8,10h,20h) on both twins;
  the host test pins the pure decisions. D184's quotes "errno and the
  math-error handler are not touched" and "`_o__except1` is the same
  function" are superseded for those observed calls. General operation
  names, callback-modified results, combined-flag dispatch, raised flags
  0x80/record layout and cross-version ABI stability remain open. No
  `_dexp`/`_fpieee_flt` Windows observation is inferred from this run.
- Probe fixes: the in-range signed-char sentinel avoids C4310 while
  storing the identical byte; the `* va_list then %3` call now supplies
  slot4 (`L"ef"`), whose absence caused the fifth message-probe AV.
  The other four AVs are Ex insert calls and are not explained away as
  the same bug. All probes cross-build after the fixes; imports remain
  KERNEL32 plus D186's single ntdll SEH helper. Native MSVC/rerun remains
  unavailable; no artifact binary or newly built probe was executed.

The assignment prohibits changing existing math-test expectations. Those
expectations/goldens are left intact, including D184's now-disproved class
and overflow assumptions. Consequently full workspace tests/CI and the old
math conformance cases report real failures; the new independent native
regressions pass. This is not a waived gate or a claim that the failing
expectations agree with Windows. The user clarification remains pending.
All affected API statuses stay partial; only comments/test references change.
Tasks 18/19/21 remain PROGRESS, IMPLEMENTED=7. Final command exits, findings
counts and remaining prerequisites are recorded in the Task 21 execution
record and `target/m8b/task21/windows-findings/report.md`.

D187 final observation counts: 7697 rows; agree=6530, new-behaviour=42, disagree=1111, inconclusive=12, probe-bug=2. See the Task 21 execution record for exact validation exits; protected math expectations remain real failures.

## D188. Task 21 authorized Windows corrections and remaining observations (M8b)

Recorded 2026-11-05 before this continuation's source edits. User approval:
"Let's have codex fix everything". Preserve all predecessor work. Correct
only artifact-backed expectations, retire contradictory Wine assertions under
D49, implement settled observations with regressions, and prepare additive
probes for unresolved inputs. Run 42085711142, Windows Server 2025 build
26100.33674 is the sole native evidence. No API promotion, scope/needs change,
Task22 work or commit is authorized. Tasks18/19/21 remain PROGRESS.

The final evidence/results addendum below will record exact tuples, closed
finding IDs and math-reference timings; an in-progress run is not a pass.


D188 expectation/evidence addendum (same session):

- normalize64 input1: old `(0,0)`, native `(0,-51)`
  (`target/m8b/task21/windows-run/probe_math-stdout.txt:38`); negative1:
  old `(0x8000000000000000,0)`, native same words/characteristic-51 (39).
- normalize64 maximum subnormal: old characteristic-2, native0 (45).
  Negative fraction3: old-2, native-50, same normalized words (105).
  Input1.0 and+infinity: old unchanged words, native `(0,1)` (29/31).
  Signaling NaN0x7ff0000000000001: old return2, native `(0,-51)` (34).
  normalize32 input1: old `(0,0)`, native `(0,-22)` (609);1.0f:
  old `(0x3f800000,-1)`, native `(0,1)` (599).
- Guest normalization model changes fpclassify/exponent-preservation to the
  characteristic/fraction rule across715 exact captured tuples (26-305,
  312-591,598-752). Uncaptured seeded tuples remain model checks only.
- Directed-overflow guest expectation: old+infinity, native max finite
  0x7fefffffffffffff/MXCSR7f88 for flags1/result7/cw7f80 (915/1081).
  That exact tuple is now the host regression too. The original host assertion
  instead used flags0x11/cw0xffc0/before0x1f82, for which no exact artifact
  line exists; its old expected infinity/MXCSRffea is preserved verbatim as
  an unverified comment and NEXT_old_host_cw observes it. No native value is
  invented for this absent tuple.
- Four other absent host normalization assertions are likewise retained
  verbatim as unverified comments, with captured-neighbor coverage and exact
  next_norm inputs:64-bit0x000c000000000000 and0x7ff8000000000001;
  32-bit0x00600000 and0x80000005. Their old expected values are not corrected
  by inference; the additional-unverified ledger preserves each claim.
- The236-call replay exposed six further Windows-disproved result+zero
  overflow rows: old+infinity, native negative infinity with default cw1f80
  (768/769/771 and962-964). Correct only these inputs; other zero/rounding
  combinations remain unverified and have NEXT_zero_overflow observations.
- Combined raises/code/state and every112-byte record are pinned by the
  exact236-call/40-record fixtures. Native flag0x80 is preserved via a bounded
  EXCEPTION_RECORD passed to the existing ntdll RtlRaiseException export;
  no new export/syscall or broader RaiseException contract is introduced.
  Precision0, zero Operand2, observed Cause/Enable/Status and case116's zero
  Result.Value replace the candidate expectations (857-948,1038-1114).
  Dispatch overrides are restricted to captured combined flag/mask tuples;
  all other mask combinations keep the prior candidate and remain unverified.

D188 oracle disposition: math_except1 retains150 original Wine-agreeing lines,
byte-identical and in order.56 contradicting lines are retired: App errno/
callback rows, raised/continued flag0 rows, and three OS+zero-overflow rows.
No recapture or hand-written replacement golden. math_except1_windows stays
oracle=no (D49) and asserts236 literal native calls including statusfp,
both errno cells, callback fields, flag0x80 and40 full records. The existing
case is preserved. The actionable NLS fixes also retire exactly two old Wine
lines (time pictures/no-seconds picture, native probe_nls806/815); every other
k32_nls_basics21 golden byte remains. The existing task21_native_windows D49
case replays all232 fixed-time observations, plus126 public wrapping controls
and six insert-overflow guard/terminator checks. Case files record the reason.

D188 findings disposition:1110 actionable rows closed, including176 of211
former observe-more rows;35 original rows remain unverified. Exact closed IDs,
changed files, passing tests and source lines are in
`target/m8b/task21/windows-findings/findings-closed.tsv`; every original open
ID has exactly one disposition between that file and
`target/m8b/task21/fix-all/findings-still-open.tsv`. The original7697-row
findings.tsv and211-row open snapshot remain unchanged. Closed IDs grouped:
MATH916; MSG111; NLS81; SEH1; PROBE-1 warning1 (counts are rows, never APIs). The remaining35
are four Ex-context ABI rows, four absent D185 pairs, twelve reading-layout,
nine additional-locale, two binary font-data and four live-clock rows.
Sixteen additional unverified input/contracts (including fullwidth B/b,
uncaptured legacy assertions, masks/ops/mutations/builds and the never-called
resource APIs) have explicit observations in additional-unverified.tsv.

D188 probe preparation: all four sources retain their original observations
and append named NEXT groups. Ex receives writable candidate contexts and
resource calls use a generated PE DLL with strings/messages and guarded
output cells. Math adds32x64 flag/mask combinations for both exports, ops,
callback and record mutation, zero rounding and absent normalization/cw inputs.
SEH adds repeated direct and actual privileged faults, always unwinding the
faulting instruction after observing the filter's return. NLS adds five D185
pairs, raw quoted/marker sweeps, partial reading-layout/locales/font queries
and clock brackets. All four cross-build with the prescribed freestanding
command and additionally Wall/Wextra/Werror; objdump shows KERNEL32 plus the
pre-existing ntdll SEH helper only. No new file/workflow step or timeout change.
MSVC and Windows rerun remain unavailable; no new Windows behavior is claimed.

D188 validation: workspace and no-fail-fast tests exit0; CI without
math-reference exits0; all11 named focused cases and k32_more exit0. All
required formatting/clippy/guest/structural/coverage checks have full logs in
fix-all. API status tokens match HEAD exactly; no promotion. Math-reference's
final result/timing/baseline comparison is recorded in the completion addendum
below, never inferred from a still-running log. Analytic/reference source
hashes match ad8876b for37 files. The read-only primary .git required a local
shared bare metadata copy for the exact detached baseline; it changes no
primary branch/ref/index. Thresholds and analytic implementation are unchanged.


D188 release-only correction (user instruction, 2026-11-05): the earlier
throughput and profiling diagnostics used debug builds; their timing numbers
are excluded from performance evidence. The two earlier debug math-reference
runs were stopped by the user at about 20:17 UTC with no result. Their
termination code101 is not a test failure. No further debug math-reference
run is authorized. The working-tree and exact ad8876b baseline acceptance
runs use --release and identical7200s bounds, sequentially without other
heavy builds. Their start/end UTC, exit codes and durations are recorded in
the completion addendum. The test covers152 units of at least200000 tuples
plus boundary grids, twice evaluating the DUT and streaming certified
references; a quiet log alone does not establish a hang.

## D189. User approval of the D117 correction: ReadFileEx and WriteFileEx are M9 (M8b Task 21)

Recorded 2026-11-05 on the user's explicit approval ("Yes"), after the user
asked whether the *FileEx move to M9 was right.

- `ReadFileEx` and `WriteFileEx` (kernel32 and kernelbase) move from M4 to M9,
  as D117 proposed. Their completion routines are APCs, and APC delivery is M9
  (plan section 1 lists APCs as a non-goal for M8). The scope rules are in
  `api/scope.txt` (the "D117 correction (D181)" block) and were applied in
  phase 2 (D181); this decision is the approval record that the Task 21 exit
  gate requires for moved scope.
- Both stay `stub` (fail closed). No synchronous substitute is added.
- `CancelIoEx` stays `partial` under D117. `CopyFileEx` and `CopyFileW` are
  unaffected; they are M4 and not tied to completion routines.
- No status changed: the approval records existing `M9` scope and `stub` status
  that the generator already reports (`cargo xtask api-status --list`).

## D190. Approved corrections: CopyFileExW partial, AddDllDirectory record, pycache untracked (M8b)

Recorded 2026-11-05 on the user's approval of three recommendations.

- **CopyFileExW is `partial`** (was `tested`). `CopyFileExW` copies the data
  and attributes but never calls the progress routine, so a `tested` status
  would cover a contract it does not meet. CopyFileExA (`implemented`) is
  unchanged. The status comment names the gap; the test references stay. The
  routine is still to be implemented, so it moves back to `tested` only with a
  case that calls it.
- **AddDllDirectory is `partial` under D179**, not "fails closed". D114 and the
  Task 19 record said it fails closed; that was true before D179, and it is
  superseded. The code has eight user-directory slots, and the open points are
  the ones named in `api/status.txt` (unverified on Windows).
- **`tools/math/__pycache__/` is untracked** (git index only; files stay on
  disk) and ignored, because it is regenerated on every run.

## D191. Windows-observed fixes to the classification and locale subset (M8b Task 18)

Recorded 2026-11-05 on the user's instruction to apply fixes 1 to 4 from the
Task 18 probe comparison. Evidence: artifact of run 42117821746
(`locale-time-probe`, Windows Server 2025 Datacenter, build 26100.33674,
workflow commit df4363f). Observations are probe output, not Microsoft
documentation.

Applied:
- **GetStringTypeW count 0** with valid pointers fails with ERROR_INVALID_PARAMETER
  (87). It returned TRUE before. Windows: `zero count ok=0 error=87`.
- **GetStringTypeW invalid information type** fails with ERROR_INVALID_FLAGS
  (1004), not 87. Windows: `bad_info ok=0 error=1004`.
- **lconv int_curr_symbol** is `USD` with no trailing separator, narrow and
  wide. Windows: `international=[USD]`, `Winternational=[85,83,68]`. The
  `GetLocaleInfo` golden (`[USD]`) already agreed.
- **IsDBCSLeadByteEx** returns FALSE with LastError unchanged for code pages
  1, 2 and 437, as it does for 0, 3, 1252, 65001 and 20127. Windows: every
  byte on pages 1, 2 and 437 gives `lead=0 error=4660` (the sentinel).
  Pages 932, 936, 949, 950, 1361 and 1200 keep their current behaviour (below).

Tests changed:
- `crates/crt` host test `supported_pages` lists 1, 2 and 437 as single-byte.
- `tests/guest-progs/crt_locale_time_windows.c`: the int_curr_symbol expectation
  is `USD` with no separator. The old text, which asserted a documented
  separator, was not an observed Windows value.
- `tests/guest-progs/k32_classification_subset.c` (oracle = no): page 437 is
  checked to return FALSE and keep LastError; zero count and the invalid
  information type have their Windows errors.
- `tests/guest-progs/k32_classification.c` (Wine oracle): the zero-count and
  invalid-information-type blocks are removed. Wine returns TRUE with no error
  for a zero count, and error 87 for the invalid type, and Windows disagrees on
  both. The golden `tests/conformance/k32_classification/expected/stdout` was
  recaptured under Wine 11.21; the only lines removed are those five. Every other
  line is identical.

Corrections:
- D177 said that valid but unimplemented CTYPE2 and CTYPE3 fail with
  ERROR_CALL_NOT_IMPLEMENTED (120), as the honest partial result. The probe
  shows Windows succeeds (`ctype2 ok=1`, `ctype3 ok=1`) for "A". The
  implementation still returns 120. That is a known gap until the CTYPE2 and
  CTYPE3 data exists and is observed, and D177's statement is wrong about
  Windows.

Still open (not changed here):
- localeconv rebuilds its struct on every call; Windows keeps a caller's
  change to the struct until the next setlocale (probe: caller_mutation=5).
- CTYPE2 and CTYPE3 data.
  Superseded for kinds 2 and 4 by D206 (run 42221195630).
- DBCS lead bytes: Windows reports lead bytes on 932, 936, 949, 950 and 1361,
  and the implementation rejects them with 87 (partial, D177).
  DBCS lead bytes implemented for 932, 936, 949, 950 and 1361 by D210 (run 42215027991).
- Locale names: ucrtbase accepts `en-US`, `English_United States.utf8` and
  `.65001` on Windows. D107 lists six names. msvcrt rejects `.UTF-8`, `.UTF8`,
  `.utf8`, `English_United States.utf8`, `en-US` and `.65001`.

Validation: `cargo test -p crt --lib` 135 passed; conformance k32_classification,
k32_classification_subset, crt_locale_time_windows, k32_nls_basics21_windows,
k32_nls_basics21, crt_locale_time, msvcrt_locale_time and k32_nls21 all ok;
`cargo fmt --all -- --check` and the guest format check exit 0;
`cargo xtask ci --without-math-reference` exit 0; `git diff --check` exit 0.
No status changed.

## D192. localeconv lifetime and probe coverage (M8b Task 18)

Recorded 2026-11-06. Scoped follow-up to D191 at master e27e960; no new
Windows execution or evidence. D191's run 42117821746 observes
caller_mutation=5. This supersedes D177's earlier interpretation of Learn's
copied-values wording: ordinary localeconv calls preserve caller changes.

- **Lifetime.** Keep the shared guest-common writer, 152-byte public layout,
  field values, static strings and per-thread ownership. Each DLL has its own
  nonzero global generation (initially 1); zero in a thread means never built.
  localeconv rebuilds only when the recorded generation differs. Successful
  named LC_ALL/LC_MONETARY/LC_NUMERIC setters always rebuild the calling
  thread immediately, including setting the same locale again. Queries,
  rejected names/categories and LC_COLLATE/LC_CTYPE/LC_TIME setters do not
  rebuild or invalidate the object. A relevant global setter advances the
  generation when its stored state changes; a same-value setter refreshes
  only the caller. This reconciles D177's retained-pointer rule with D191.
- **Storage.** UCRT bytes 76..80 were unused: LOCALE_STATE uses a u32 at 72
  and LCONV begins at 80. Store its generation there. Append msvcrt's u32
  generation at 480, growing SIZE from 480 to 488 (8-byte allocation/fallback
  alignment). Its ptd uses heap::alloc(SIZE,true), which passes HEAP_ZERO_MEMORY
  to RtlAllocateHeap; both DLL fallbacks are initially zero as well.
- **Thread modes and initialization.** UCRT private setters and actual mode
  switches refresh only the calling thread directly; they do not advance the
  global generation. Query/repeated-mode calls preserve the object. No new
  startup path: first localeconv lazily builds. msvcrt __lconv_init still
  refreshes the caller, sets its independent UNSIGNED flag and advances its
  generation, including repeated initialization.
- **Explicit unverified minwine choices.** Other threads refresh on their next
  localeconv using their own current settings (including UCRT private
  snapshots), per D177. Thus a global relevant change can discard another
  thread's caller mutation even in private mode. Native Windows has not
  observed this cross-thread behavior, nor these mode-switch/same-value
  invalidation details. Preserve mutations across unrelated-category updates.
  Generation arithmetic wraps while skipping zero; full-cycle aliasing is
  unverified. Shared safe generation logic has host tests; guest checks cover
  mutation persistence, unrelated updates, same-value reset, retained pointers,
  DLL independence and explicitly labeled minwine cross-thread contracts in
  msvcrt_locale_time (outside the Windows-observation expectations).
- **Observe only.** Extend the SEH-wrapped probe helper to report CTYPE2/3
  masks for every existing sample unit while keeping the A success/error
  queries. Add LEADALL for all 256 bytes on each of 932/936/949/950/1361,
  leaving the sampled LEAD lines unchanged. README coverage is updated.
  The source hash recorded by the manual workflow changes; the workflow is
  untouched. Cross-building is not MSVC/native-Windows validation.
- **D191 open items.** Localeconv rebuilding on every call is closed by this
  implementation. UCRT acceptance is addressed by D193, with result mappings
  unverified and the legacy-name divergence still open. CTYPE2/3 still fail
  with 120; DBCS behavior/tests are unchanged and partial. Their masks/full
  byte evidence remain open until a new native probe run. No status/scope
  change and no common conformance golden change.

Validation (all logs below are relative to `target/m8b/task18/followup/`):

- `timeout 600s cargo test -p crt --lib` — exit 0; `crt-tests.log`.
- `timeout 900s cargo xtask guest-dlls` — exit 0; `guest-dlls.log`.
- `timeout 300s cargo xtask check-guest-binaries` — exit 0; `guest-binaries.log`.
- `timeout 300s cargo xtask check-guest-unsafe` — exit 0; `guest-unsafe.log`.
- `timeout 900s cargo xtask guest-progs` — exit 0; `guest-progs.log`.
- `timeout 900s cargo xtask conformance --repeat 5 crt_locale_time crt_locale_time_windows msvcrt_locale_time k32_classification k32_classification_subset k32_nls_basics21 k32_nls_basics21_windows k32_nls21` — exit 0; `conformance.log`.
- `timeout 60s x86_64-w64-mingw32-clang -std=c11 -O1 -Wall -Wextra -Werror -ffreestanding -fno-builtin -fno-stack-protector -fms-extensions -fasynchronous-unwind-tables -nostdlib -Wl,--entry,probe_entry -Wl,--subsystem,console tests/windows-probes/locale_time/probe.c -lkernel32 -o target/m8b/task18/followup/windows-locale-time-probe.exe` — exit 0; `probe-build.log`.
- `timeout 300s cargo fmt --all -- --check` — exit 0; `host-fmt.log`.
- `timeout 300s cargo fmt --manifest-path guest-dlls/Cargo.toml --all -- --check` — exit 0; `guest-fmt.log`.
- `timeout 1800s cargo xtask ci --without-math-reference` — exit 0; `ci-without-math-reference.log`.
- `timeout 600s cargo clippy --manifest-path guest-dlls/Cargo.toml --target x86_64-unknown-linux-gnu --all-targets -- -D warnings` — exit 101; `guest-clippy.log`.
- `timeout 600s cargo clippy --manifest-path guest-dlls/Cargo.toml --workspace --target x86_64-pc-windows-gnu -- -D warnings` — exit 101; `guest-clippy-windows.log`.
- `timeout 30s git diff --check` — exit 0; `diff-check.log`.
- `timeout 1800s cargo xtask ci` — exit 124 at 1800 seconds; `ci.log`.
  Host fmt, math-feature host clippy and workspace tests passed. The debug
  math-reference run passed analytic_boundary_development_probe, then timed
  out in unchanged analytic::analytic_complex_mathematical_acceptance. The
  release math-reference run and later full-CI checks were not reached;
  the separate --without-math-reference run passed those non-math gates.

The extra host guest-clippy attempt initially found a nested-condition lint
introduced here, corrected before the passing guest build/conformance rerun.
The final Windows-target guest-clippy attempt fails only on the unchanged,
unused ucrtbase imports.rs RaiseException declaration (line 100). No unrelated
import/lint-policy change. Full CI/math-reference acceptance remains incomplete.
No math source/test was changed, no bound or timeout was waived, and no
pre-change full-CI run in this session proves this timeout predates the change.
The scope audit (`scope-audit.log`, exit 0) verifies protected files, the shared
lookup and sampled LEAD block are byte-identical to HEAD, and records source
and probe executable hashes. Nothing committed, pushed, branched or published.

## D193. Locale names: ucrtbase amendment to D107 (M8b Task 18)

Superseded in part by D203 (runs 42117821746 and 42215027991).

Recorded 2026-11-06. D191 observes UCRT acceptance of en-US,
English_United States.utf8 and .65001 in run 42117821746. Add exactly those
three names through Locale::lookup_ucrt; all UCRT name parsing uses it.
Leave Locale::lookup unchanged for msvcrt and keep D107's six existing inputs.
English_United States.1252 remains rejected by both runtime lookups.

Explicit unverified mapping choice (specified by the user): en-US maps to
Locale::Ansi, returning English_United States.1252 with codepage 1252;
English_United States.utf8 and .65001 map to Locale::Utf8, returning
English_United States.utf8 with codepage 65001. The result strings AND
codepages for these inputs are unverified: the original artifact is unavailable
here and D191 did not record them. Reuse the closest existing values without
claiming new native observations. The next probe's LOCALE ucrtbase lines
record both result and cp.

msvcrt's accepted list and its existing name expectations are unchanged.
Known divergence remains open: minwine msvcrt accepts .UTF-8, .UTF8 and .utf8,
while D191 records native msvcrt rejecting them. It needs its own follow-up
check; this round does not silently amend the legacy contract. The probe
already prints LOCALE msvcrt results for all three inputs.

Host tests preserve the shared-list test and add the exact UCRT list. The
D49 Windows-observation case checks acceptance only for the three additions;
it does not assert their unverified returned strings/codepages. Reviewed
crt_locale_time, msvcrt_locale_time and k32_nls* assertions: no common-oracle
accepted-name expectation needs changing; NLS locale names are separate APIs.
Validation commands/results are recorded in D192.

## D194. The python corpus case stays needs=M9 (M8b Task 19)

Recorded 2026-11-06 on the user's decision. The python case
(`python/python.exe`, `tests/corpus/manifest.txt`) stays excluded with
`needs=M9`. Its first missing function is `bcrypt!BCryptGenRandom` (D179).
D179 left the M9-or-M11 question open for review; this closes it as M9.

This departs from `docs/plan.md` §5, which places bcrypt hashing in M11. The
manifest already carries `needs=M9`, so the manifest is unchanged. Not done
here: `api/scope.txt`, `docs/plan.md`, and any `BCryptGenRandom`
implementation. Whether only `BCryptGenRandom` moves to M9, rather than bcrypt
as a whole, is still open and needs a scope entry before implementation.

## D195. bcrypt.dll moves to M9 as a whole (M8b Task 19 follow-up to D194)

Recorded 2026-11-06 on the user's decision. The whole of `bcrypt.dll` is M9
scope, not only `BCryptGenRandom`. `api/scope.txt` gets `plan bcrypt.dll *
M9`, placed before the later-tier whole-DLL rule so first match wins. The
`bcrypt.dll` tier stays `later`. Regenerated with `cargo xtask api-status
--write`: 64 exports now target M9, all still `missing`. `--check` and
`--strict` pass.

`docs/plan.md` changes to match: M9's "what games need" list gains
`bcrypt.dll`, and M11's typical areas list drops `bcrypt` and keeps `crypt32`.

Not changed here: `bcryptprimitives.dll`, the DLL behind the rg and gojq
blockers (D179, `needs=M11` in `tests/corpus/manifest.txt`). It is a separate
DLL with no scope rule, so this decision does not move it. Decided on the
user's instruction: `bcryptprimitives.dll` stays in M11, its rg and gojq
`needs=M11` tags stand, and `ProcessPrng` is not moved. No status was promoted,
and no implementation was made.


## D196. Retained resources/messages: reconcile the historical list and revalidate (M8b Task 21)

Recorded 2026-11-06. Start: master
`93a1441155d9afcaddc3e23aad0b26f0cb75e8ec`, with existing modifications to
api/STATUS.md, api/scope.txt, docs/decisions.md and docs/plan.md preserved.
The supplied retained-rows.tsv is historical: its 153 missing exposure rows
(77 names, 19 DLLs) now resolve to 135 partial and 18 tested exposures.
All 19 requested per-DLL missing queries and the wildcard M8 query exit 0
with no rows. No new implementation/export/forwarder/status/scope change
is needed for that current missing list. Preserve the frozen disposition
class and classification_note, including the pending label choice.

`api-status --list` iterates reference DLLs only: noref kernelbase produces
no rows even without a status filter. Independently resolve every frozen
exposure through the existing API-set host, exports.def forwarders and
api/status.txt; `target/m8b/task21/retained/current-retained-rows.tsv` records
all 153 results and per-function remaining gaps. Do not add a reference list.
The full reference M8 list has 1843 rows: 470 tested, 300 implemented,
1071 partial, 2 stub, 0 missing. Core M8 has 1678 rows: 356 tested,
293 implemented, 1027 partial, 2 stub, 0 missing. These are coverage counts,
not runtime-completion evidence. IMPLEMENTED remains 7; Task 21 is PROGRESS.

Phase 1 already has all 29 functions (57 exposures: 6 tested, 51 partial):
20 kernelbase resource APIs with kernel32 forwarders, five Ldr resource
exports and four Rtl message/string exports. Existing loaded-image lookup
is reused; no parser entry point changes and no new PE fuzz run is required.
No NT-layer handler, syscall, dependency or guest ABI is added.

**Explicit unverified defaults retained, not new Windows observations:**
- Loaded PE32+ resources only; neutral, US English, then first language is
  the bounded fallback. Data-file/MUI/full UI-language fallback and language
  filtering breadth remain partial. LdrFindResourceEx_U rejects nonzero flags
  with STATUS_NOT_SUPPORTED; undocumented argument/error ordering is not
  established. Keep the named fallback choice in its code comment.
- LdrEnumResources uses the existing 40-byte x64 entries/counting contract
  and STATUS_INFO_LENGTH_MISMATCH for insufficient output. Invalid handles,
  malformed-tree error details and callback-stop error 15106 are choices
  requiring native evidence, not inferred Windows facts.
- RtlFindMessage uses resource name 1 and returns 0xC0000109 for absent IDs;
  its NT signature/status/fallback breadth remain unverified. RtlLoadString
  retains only NULL language, flags 0 and absent language-name outputs;
  other paths visibly return STATUS_NOT_IMPLEMENTED. Empty-string status
  and the undocumented interface remain unverified.
- RtlFormatMessage retains D187/D188's existing captured controls and named
  gaps. Ex's unused final argument is a candidate ABI, not proven ignored
  flags: native candidate insert calls previously faulted. Correct that
  misleading code comment without changing behavior or claiming new evidence.

No tests/goldens are added or weakened. Existing k32_resources and
ntdll_rtlmessage21 use recorded Wine 11.21 goldens. Existing
k32_resources_subset, ntdll_resources_subset and ntdll_message_subset are
oracle=no bounded/unverified contracts; ntdll_rtlmessage21_windows is
oracle=no for D49 wrapping/RtlLoadString and existing native replay choices.
Correct only the stale pending-capture comments in the resource subset case
and api-coverage.md: D182 already captured k32_resources.

Validation commands/exits are recorded below after the phase checks finish;
all logs are under target/m8b/task21/retained/, with exact argv/exit/duration
in commands.jsonl. No new native Windows execution or evidence is claimed.

D196 validation (all exit 0; log prefix `target/m8b/task21/retained/`):

- `timeout 600s cargo test -p pe -p rtl --lib` — exit 0; `phase1-host-tests.log`.
- `timeout 900s cargo xtask guest-dlls` — exit 0; `phase1-guest-dlls.log`.
- `timeout 300s cargo xtask check-guest-binaries` — exit 0; `phase1-check-guest-binaries.log`.
- `timeout 300s cargo xtask check-guest-unsafe` — exit 0; `phase1-check-guest-unsafe.log`.
- `timeout 900s cargo xtask guest-progs` — exit 0; `phase1-guest-progs.log`.
- `timeout 1200s cargo xtask conformance k32_resources k32_resources_subset ntdll_resources_subset ntdll_message_subset ntdll_rtlmessage21 ntdll_rtlmessage21_windows` — exit 0; `phase1-conformance.log`.
- `timeout 1200s cargo xtask conformance --repeat 3 k32_resources k32_resources_subset ntdll_resources_subset ntdll_message_subset ntdll_rtlmessage21 ntdll_rtlmessage21_windows` — exit 0; `phase1-conformance-repeat.log`.
- `timeout 300s cargo xtask api-status --write` — exit 0; `phase1-api-write.log`.
- `timeout 300s cargo xtask api-status --check` — exit 0; `phase1-api-check.log`.
- `timeout 300s cargo xtask api-status --strict` — exit 0; `phase1-api-strict.log`.
- `timeout 300s cargo fmt --all -- --check` — exit 0; `phase1-host-fmt.log`.
- `timeout 300s cargo fmt --manifest-path guest-dlls/Cargo.toml --all -- --check` — exit 0; `phase1-guest-fmt.log`.
- `timeout 30s git diff --check` — exit 0; `phase1-diff-check.log`.
- `timeout 300s cargo xtask api-status --list * --target M8` — exit 0; `phase1-m8-all.log`.
- `timeout 300s cargo xtask api-status` — exit 0; `phase1-api-summary.log`.


## D197. Retained version functions: existing implementation and unverified defaults (M8b Task 21)

Recorded 2026-11-06 after the passing D196 checkpoint, before Phase 2
validation. All ten retained names already exist in kernelbase; the twenty
frozen DLL/API-set exposures resolve to partial, with zero missing.
Reuse crates/pe/resource_file.rs and the existing guest file-I/O wrappers;
no new parsing entry point, syscall, loader change, dependency or export.
No API status changes. No new native Windows observations.

**Explicit unverified defaults retained from D181:**
- PE32+ RT_VERSION/name 1, neutral/US-English/first language; no MUI merge,
  loader file-search breadth or ANSI query conversion. Resource root/fixed
  value validation remains the existing bounded no_std-compatible parser.
- File reads have a 256 MiB implementation limit (error 8), not a Windows
  limit. Missing resource directory maps to 1812, missing version to 1814,
  malformed input to 13, short read to 38, invalid flags/buffer to 87;
  precise native failure ordering and codes remain unverified.
- Copy at most the requested buffer length and return success on bounded
  truncation. The precise sizing/error/truncation behavior and ANSI buffer
  preparation remain partial, not an observed native contract.
- VerFindFileA/W support private app-directory placement only; shared-system
  placement, full search and in-use detection remain unimplemented. The
  existing unsupported shared flag fails visibly with return 4/error 120;
  invalid argument return 4/error 87 and partial-buffer details are choices
  requiring native evidence.

The existing k32_file_version_subset case performs independent real file
writes/reads and checks all ten names, malformed PE/version input and buffer
limits. It remains oracle=no because these are the explicit D181 subset and
unverified failure choices; there is no claimed Wine disagreement. No new
case or golden, and no oracle=no exemption introduced here.
Validation commands/exits follow after the checkpoint; logs/ledger are under
`target/m8b/task21/retained/`. All-reference/core M8 missing before: 0/0.

D197 validation (all exit 0; log prefix `target/m8b/task21/retained/`):

- `timeout 600s cargo test -p pe --lib` — exit 0; `phase2-host-tests.log`.
- `timeout 900s cargo xtask guest-dlls` — exit 0; `phase2-guest-dlls.log`.
- `timeout 300s cargo xtask check-guest-binaries` — exit 0; `phase2-check-guest-binaries.log`.
- `timeout 300s cargo xtask check-guest-unsafe` — exit 0; `phase2-check-guest-unsafe.log`.
- `timeout 900s cargo xtask guest-progs` — exit 0; `phase2-guest-progs.log`.
- `timeout 1200s cargo xtask conformance k32_file_version_subset` — exit 0; `phase2-conformance.log`.
- `timeout 1200s cargo xtask conformance --repeat 3 k32_file_version_subset` — exit 0; `phase2-conformance-repeat.log`.
- `timeout 300s cargo xtask api-status --write` — exit 0; `phase2-api-write.log`.
- `timeout 300s cargo xtask api-status --check` — exit 0; `phase2-api-check.log`.
- `timeout 300s cargo xtask api-status --strict` — exit 0; `phase2-api-strict.log`.
- `timeout 300s cargo fmt --all -- --check` — exit 0; `phase2-host-fmt.log`.
- `timeout 300s cargo fmt --manifest-path guest-dlls/Cargo.toml --all -- --check` — exit 0; `phase2-guest-fmt.log`.
- `timeout 30s git diff --check` — exit 0; `phase2-diff-check.log`.
- `timeout 300s cargo xtask api-status --list * --target M8` — exit 0; `phase2-m8-all.log`.
- `timeout 300s cargo xtask api-status` — exit 0; `phase2-api-summary.log`.

All-reference/core M8 missing after Phase 2: 0/0; all status tokens unchanged.


## D198. Retained CRT functions: existing implementation and unverified defaults (M8b Task 21)

Recorded 2026-11-06 after the passing D197 checkpoint, before Phase 3
validation. All 38 retained UCRT names already exist; their 76 direct/API-set
exposures comprise 12 tested and 64 partial rows, none missing. Reuse existing
crt::aligned, calendar, printf and scanf and UCRT's adapters; no dependency,
export, syscall, guest ABI or status change. Math sources/tests stay unchanged.

**Explicit unverified defaults retained, not new Windows observations:**
- Aligned heap uses requested-size metadata and preserves the original on
  reallocation failure. Zero-size/offset edge validation, metadata mismatch
  handling and new-mode integration remain unverified/incomplete (D181).
- _putenv updates the independent UCRT narrow/wide tables; OS synchronization
  and initial-snapshot breadth remain incomplete. No cross-CRT state sharing.
- _getmaxstdio reports the real stream limit; _setmaxstdio supports 20..512
  and fails visibly above 512 rather than advertising unavailable slots.
  The documented extension to 8192 remains unimplemented (D181).
- asctime/_wasctime and secure forms retain English formatting and per-thread
  buffers; ctime shared-buffer lifetime and exact native boundary checks
  remain unverified (D181). Existing checked calendar host tests are reused.
- Positional/secure printf retains D182's options/argument validation. The
  incompatible positional-type combination is not checked; %c encoding
  failures terminate rather than skip the character; count 0 with a buffer
  returns -1. Buffer exhaustion and conversion breadth remain partial.
- Scanf retains D183's unverified secure-field/errno and unconvertible-input
  choices; LEGACY_MSVCRT_COMPATIBILITY is ineffective; stream fields have a
  2048-character window; Unicode stream modes remain unsupported.
- Math helpers retain D184/D187/D188's current partial contracts and existing
  native-capture replays. Uncaptured _dexp family errno/flags/handler/NaN
  payloads and OS twins, normalization inputs/state/builds, _except1 masks/
  operations/callback mutations/builds, and _fpieee_flt Precision/Status/
  MXCSR clearing/other instruction forms remain unverified. Existing native
  artifacts are not new Windows execution; do not revise protected math
  sources/tests or claim that model-only generated tuples are observations.

Existing cases are reused, with no new tests or goldens: crt_task21 is the
explicit D181 subset (oracle=no); crt_printf21, crt_scanf21, math_except1
and math_fpieee_codes have recorded Wine 11.21 goldens. Their _windows cases
retain documented/native disagreements under D49. math_dexp_dnorm is oracle=no
because Wine lacks its primitives (only captured normalization tuples are
native observations); math_fpieee is oracle=no because Wine does not invoke
its handler. task21_native_windows replays the existing D188 artifact controls
and remains oracle=no. No assertion/golden/needs tag is changed.

Validation commands/exits follow after the checkpoint; logs/ledger are under
`target/m8b/task21/retained/`. All-reference/core M8 missing before: 0/0.
Phase 4 has no remaining names in this retained set, so no D199 work is opened.

D198 validation (all exit 0; log prefix `target/m8b/task21/retained/`):

- `timeout 600s cargo test -p crt --lib` — exit 0; `phase3-host-tests.log`.
- `timeout 900s cargo xtask guest-dlls` — exit 0; `phase3-guest-dlls.log`.
- `timeout 300s cargo xtask check-guest-binaries` — exit 0; `phase3-check-guest-binaries.log`.
- `timeout 300s cargo xtask check-guest-unsafe` — exit 0; `phase3-check-guest-unsafe.log`.
- `timeout 900s cargo xtask guest-progs` — exit 0; `phase3-guest-progs.log`.
- `timeout 1200s cargo xtask conformance crt_task21 crt_printf21 crt_printf21_windows crt_scanf21 crt_scanf21_windows math_dexp_dnorm math_except1 math_except1_windows math_fpieee math_fpieee_codes task21_native_windows` — exit 0; `phase3-conformance.log`.
- `timeout 1200s cargo xtask conformance --repeat 3 crt_task21 crt_printf21 crt_printf21_windows crt_scanf21 crt_scanf21_windows math_dexp_dnorm math_except1 math_except1_windows math_fpieee math_fpieee_codes task21_native_windows` — exit 0; `phase3-conformance-repeat.log`.
- `timeout 300s cargo xtask api-status --write` — exit 0; `phase3-api-write.log`.
- `timeout 300s cargo xtask api-status --check` — exit 0; `phase3-api-check.log`.
- `timeout 300s cargo xtask api-status --strict` — exit 0; `phase3-api-strict.log`.
- `timeout 300s cargo fmt --all -- --check` — exit 0; `phase3-host-fmt.log`.
- `timeout 300s cargo fmt --manifest-path guest-dlls/Cargo.toml --all -- --check` — exit 0; `phase3-guest-fmt.log`.
- `timeout 30s git diff --check` — exit 0; `phase3-diff-check.log`.
- `timeout 300s cargo xtask api-status --list * --target M8` — exit 0; `phase3-m8-all.log`.
- `timeout 300s cargo xtask api-status` — exit 0; `phase3-api-summary.log`.

All-reference/core M8 missing after Phase 3: 0/0; all status tokens unchanged.

D198 final validation and preservation (2026-11-06):

- `timeout 1800s cargo xtask ci --without-math-reference` — exit 0; `target/m8b/task21/retained/final-ci.log`.
- `timeout 600s cargo clippy --manifest-path guest-dlls/Cargo.toml --workspace --target x86_64-pc-windows-gnu -- -D warnings` — exit 101; `target/m8b/task21/retained/final-guest-clippy-windows.log`.
- `timeout 30s python3 target/m8b/task21/retained/scope_audit.py` — exit 0; `target/m8b/task21/retained/final-scope-audit.log`.
- `timeout 30s git diff --check` — exit 0; `target/m8b/task21/retained/final-diff-check.log`.

All 45 Phase 1–3 checkpoint commands exited 0, including affected host tests
(pe 30, rtl 74, crt 137), all 18 named conformance cases and their three
repetitions, guest builds/binary/unsafe checks, API write/check/strict,
host/guest formatting and diff checks. The extra Windows-target guest-clippy
command reproduces the existing unused ucrtbase imports.rs RaiseException
failure (101); it is not repaired outside scope. The guest-fmt warning in the
brief is not reproduced: all three current guest-format checks exit 0, and
intrinsics.rs/math.rs are byte-identical to the starting tree.

Full `cargo xtask ci` with math-reference is not run: D191/D192 record the
analytic_complex_mathematical_acceptance timeout, and the assignment selects
`ci --without-math-reference` as the final gate (exit 0). Do not imply full
mathematical acceptance. No PE/parser entry point changed; no new fuzz run.

Preservation audit: all original D192–D195 decision bytes are an unchanged
prefix; incoming scope/plan/generated STATUS changes are byte-identical to
the start. All api/status.txt tokens/tests, API reference/schema tables,
loader, ABI, nt-types, math sources/tests, workflow files, Windows probes,
goldens and corpus needs tags are unchanged. Of the starting tracked files,
only six documentation/comment files changed this run. Nothing committed,
pushed, branched, stashed, staged or submitted as a PR. No new family needs
a syscall/guest ABI/loader change; the existing retained-label decision is
still open. No native Windows execution is claimed. The exact commands,
exits and log paths are in target/m8b/task21/retained/commands.jsonl and
validation.tsv; report.txt and functions-and-gaps.tsv retain the handoff.

## D199. Correction: the retained-row snapshot is stale (M8b Task 21)

Recorded 2026-11-06. The 153 rows of target/m8b/task21/disposition.tsv with
class `stub-retained` (status `missing`) are Task 21's phase-1 snapshot. They
no longer describe the checkout, and the Task 21 record's "153 missing" wording
must be read that way. The earlier explanation that these functions were
unbuilt was wrong.

Current status from `cargo xtask api-status --list <dll> --target M8`, joined to
the same 153 rows: 114 partial, 16 tested, and 23 `kernelbase.dll` exposures the
generator does not list directly. Those 23 inherit their target's status, as
`docs/api-coverage.md` describes for forwarders and API sets. None is missing.
The table is target/m8b/task21/retained/current-status-retained.tsv.

The frozen disposition.tsv stays unchanged as the phase-1 baseline. No status,
scope, code or manifest changed. The seventh report class (`missing-retained`
versus `stub-retained`, D181) has no retained row to label, so it stays formally
open until the user closes it.

## D200. The seventh report class is closed without a label (M8b Task 21)

Recorded 2026-11-06 on the user's decision. No retained row is `missing` or
`stub`-classed in the current status (D199), so neither `missing-retained` nor
`stub-retained` is needed. The question is closed without adopting either label.
The frozen disposition.tsv keeps its historical labels as the phase-1 baseline.
No status, scope or code changed.

## D201. rand_s keeps RDRAND with no fallback (M8b)

Recorded 2026-11-06 on the user's decision. `rand_s` keeps `rdrand` (D178, D179)
and gets no fallback source. RDRAND is a CPU feature: it is absent on older x86-64
processors and can be hidden by a hypervisor, so `rand_s` can fail on such a
machine. That failure is accepted for M8b. The `ENOMEM` behaviour on a CPU without
RDRAND stays an unverified choice, as D179 records it. The host-random NT entry
(D179) is not added.

## D202. Windows probe for the unverified ucrtbase file, conversion and strftime choices (M8b)

Recorded 2026-11-06 for the user's probe-only assignment. Group A observes
D182's `_mkdir`, `_wchmod`, `_wgetcwd`, `_wstat64i32`, `_findfirst64i32`,
`_dup`, `_fsopen` and `freopen_s` choices. Group B observes D177/D182's
single-character, secure and restartable conversions and `wcsxfrm`. Group C
observes D178's `%c`, `%x` and `%X` in `strftime`. The probe holds no expected
values and this entry records no Windows result. No Windows machine is
available in this run; a local cross-build establishes compilation only.

Source: `tests/windows-probes/crt_unverified/probe.c`; collection details and
output labels: its `README.md`. Native workflow:
`.github/workflows/crt-unverified-probe.yml`, named `crt-unverified-probe`,
manual `workflow_dispatch` only with read-only permissions. It preserves the
locale-time workflow's pinned Windows Server 2025 runner, MSVC C11/no-CRT
build, existing D186 SEH import definition, output capture and SHA256SUMS.
UCRT is loaded by name. Each case and each group capture SEH exceptions;
reaching END is collection completion, not an assertion about API behavior.

Collection defaults (inputs, not claimed Windows behavior): set LC_ALL in
UCRT explicitly to C for files; `English_United States.utf8` for conversions;
`English_United States.1252` for English-US collation/time, with C also tested
for time. If a named locale cannot be selected, record the skip. Do not use
the machine-default locale. Use a fixed 1995-03-14 12:41:29 calendar input,
zero errno, LastError 0x1234, returning invalid-parameter handler and a5 output
buffer fill. Dump raw non-ASCII bytes/code units, complete conversion state,
counts, errors and handler/exception information without comparing to expected
values. A Windows wchar_t is one UTF-16 unit: test wctomb with both U+1F600
surrogate units individually. Test `_TRUNCATE` across accented and surrogate
boundaries. Test all sharing modes with both read and update streams and
independent Win32 opens; use `rb?` for the unknown mode flag and `rb` for
the NULL-path reopen. These are observation inputs, not runtime policy changes.

A 3 GiB file is attempted only after FSCTL_SET_SPARSE succeeds, by seeking and
setting EOF, without data writes or SetFileValidData; otherwise print
`skipped: size` with the setup reason. Files live under a fresh
`target/m8b/task18/crt-probe/run-<pid>/` relative to the launch directory.
For find times, record a new file with no explicit timestamps, then a zero
SetFileTime request, with raw GetFileTime values alongside the CRT time
fields. Zero SetFileTime inputs leave times unchanged; they cannot establish
truly absent timestamps. The absent-time/-1 question remains open if the
filesystem supplies times in both observations. No unsupported native result
is inferred from either that limitation or a size/locale skip.

A result is not evidence until the user commits/pushes, dispatches the new
workflow revision and the artifact is read, including `probe-stdout.txt`,
exit/exception/skip lines and its hashes/environment. No `api/status.txt`
row changes until those results are read and a new decision records the
outcome. No runtime, scope, guest, golden or conformance file changes here.


## D203. Windows locale names per DLL, correcting D193 (M8b Task 18)

Recorded 2026-11-06. Authority: Windows Server 2025 build 26100.33674,
`target/m8b/task18/windows-observations/run-42117821746-locale-time/`
(source df4363f) and `run-42215027991-locale-time/` (source 108fac4).
Read probe-stdout.txt, environment.txt and source.txt in both runs; their
LOCALE lines are identical. Every result/codepage in this table cites BOTH
runs 42117821746 and 42215027991, rather than an inference from Wine.

| Input | UCRT result / cp | msvcrt result / cp |
|---|---|---|
| C | C / 0 | C / 0 |
| empty | English_United States.1252 / 1252 | same / 1252 |
| .1252 | English_United States.1252 / 1252 | same / 1252 |
| .UTF-8 | English_United States.utf8 / 65001 | NULL / unchanged 1252 |
| .UTF8 | English_United States.utf8 / 65001 | NULL / unchanged 1252 |
| .utf8 | English_United States.utf8 / 65001 | NULL / unchanged 1252 |
| English_United States.1252 | English_United States.1252 / 1252 | same / 1252 |
| English_United States.utf8 | English_United States.utf8 / 65001 | NULL / unchanged 1252 |
| en-US | en-US / 1252 | NULL / unchanged 1252 |
| .65001 | English_United States.utf8 / 65001 | NULL / unchanged 1252 |

D193's rejection of English_United States.1252 in both DLLs and its UCRT
en-US result English_United States.1252 are superseded. Add the explicit ANSI
name in both lookups, return en-US for the UCRT LC_ALL setter, and remove all
three legacy UTF-8 extensions. msvcrt accepts exactly the four observed names;
no unobserved UTF-8 spelling is added. Other previous results/codepages stay.

Documented default: preserve stored locale names and LC_ALL query formatting;
neither probe queries the string after a setter. In particular, an en-US
setter returns en-US while the stored ANSI name remains the prior canonical
name. Queries and non-LC_ALL setter result spelling remain unverified on
Windows. No new locale storage category, alias state or dependency.

Tests: crt::locale covers both exact lookup sets, setter names and codepages;
crt_locale_time_windows asserts every UCRT result/cp above; msvcrt_locale_time
asserts the legacy set, rejections, unchanged cp on rejection and DLL isolation.
Remove legacy UTF-8 filename/format tests because the enabling names are now
rejected; retain ANSI filename/format and all independent state/lifetime tests.
crt_locale_time and msvcrt_locale_time were checked: no common golden asserts
a Windows-contradicted value. msvcrt_locale_time already uses oracle=no.

## D204. Native CRT corrections and bounded open items (M8b Tasks 18/19/21)

wcsxfrm English-US keys remain open: D212 STOP (run 42259262682).

Recorded 2026-11-06. Authority for EVERY value below is
`target/m8b/task18/windows-observations/run-42213276670-crt-unverified/`:
probe-stdout.txt, environment.txt and source.txt, source 108fac4, Windows
Server 2025 build 26100.33674. This run supersedes the following D182/D178
choices; Wine 11.21 remains only an oracle (D1/D49).

- (a) _mkdir(NULL): -1, errno ENOENT (2), LastError 3, no handler. Replace
  EINVAL/handler with that observed tuple, only for the probed narrow entry.
  The unprobed _wmkdir(NULL) policy is unchanged/unverified.
- (b) freopen_s(&out,NULL,"rb",stream): EBADF (9), errno 9, out NULL,
  no handler. Replace EINVAL. The probe does not establish the original
  stream's lifetime; preserve it as the default, do not infer closure.
  Other invalid-argument precedence and mode variants remain unverified.
- (c) U+1F600 UTF-8 split 2+2: mbrtowc returns -2 holding the partial
  sequence, then 2 with U+FFFD, initial state after completion. mbtowc of
  the full sequence returns 4 with U+FFFD, including with NULL output.
  Replace the former non-BMP EILSEQ. Internal nonzero state bytes retain
  minwine's representation; exact native mbstate_t byte ABI remains unverified.
- (d) wcrtomb(0xD83D) returns (size_t)-1, errno EILSEQ (42), no handler,
  zero state; stop buffering a high surrogate for a subsequent low half.
- (e) wcstombs_s(_TRUNCATE), A U+00E9 U+1F600 B: capacity 3 gives
  bytes 41 C3 00, count 3, return STRUNCATE (80). Capacity 6 gives
  41 C3 A9 00, count 4; capacity 12 gives 41 C3 A9 F0 9F 98 80 42 00,
  count 9. Derived byte rule: convert complete sequences into the FULL
  capacity first, stop before a sequence that does not fit, then append NUL
  or overwrite the last byte when capacity was exhausted. Thus the accent
  fits in capacity 3 before its last byte is overwritten; the 4-byte emoji
  cannot fit the remaining 3 bytes at capacity 6. This is not arbitrary
  copying of as many bytes of each character as possible. Non-TRUNCATE
  capacity/error handling is preserved. mbstowcs_s preserves whole pairs:
  capacities 3,2,8 give A E9 NUL / A NUL / A E9 D83D DE00 B NUL and counts
  3,2,6. Return policy at the pair boundary remains OPEN below, by instruction.
- (f) mbstowcs_s/wcstombs_s: NULL destination/nonzero size and non-NULL
  destination/zero size return EINVAL (22), call the handler, preserve
  *ret (probe sentinel -777) and write no destination. ERANGE (34) for
  capacity 1 and EILSEQ (42) for the probed invalid sequences set *ret=0
  and empty the destination. ERANGE calls the handler, EILSEQ does not.
  Change the shared failure helper to preserve the count for EINVAL;
  unprobed NULL-source count behavior uses that same default, unverified.

Confirmed by run 42213276670, retained with guest regressions:
_wchmod uses S_IWRITE (128) to clear read-only, 0444 sets read-only, -1
clears it (independent GetFileAttributesW view); existing-directory _mkdir
is EEXIST (17); _wstat64i32 on a 3 GiB file is EOVERFLOW (132), st_size=0
(independent Win32 handle establishes size); _fsopen unknown mode "rb?" is
NULL/EINVAL with handler; _dup(-1) is EBADF with handler; _wgetcwd(buffer,0)
is EINVAL with handler. These are confirmations of existing behavior.

D178 strftime fixed input 1995-03-14 12:41:29, run 42213276670:
C %c="Tue Mar 14 12:41:29 1995", %x="03/14/95", %X="12:41:29";
English_United States.1252 %c="3/14/1995 12:41:29 PM", %x="3/14/1995",
%X="12:41:29 PM". Correct C %c, keep the other five; these choices are
observed, no longer unverified. Other locale/time inputs are not proved here.

Open, unchanged by instruction:
- wcsxfrm: this run emits real weight keys (apple length 14, Banana 17,
  cafe-with-accent 16); retain the identity transform AND its comments.
- CTYPE2/3: retain failure 120; DBCS lead bytes: retain partial behavior.
- _wgetcwd exact-size: run 42213276670 reports required 66 including NUL,
  but maxlen 66 returns NULL/ERANGE, no handler, prefix starts 0000 003A
  005C and ends 005C. Source directories() passes cwd_buffer itself and
  counts[2]=(int)exact, not buffer+1 or length-1; buffer has 32768 units.
  No probe pointer/length bug found. The first code unit was cleared and
  trailing slash appears in the dump; cause remains an open edge case.
  Do not change _wgetcwd's exact-fit rule based on this run.
- _TRUNCATE return values: source secure_conversions() uses the SAME
  A+accent+emoji+B input and _TRUNCATE for both boundary labels. Pair:
  wide capacity 3 / byte capacity 6 truncate emoji+B, return 0 in BOTH
  directions, counts 3/4. Accent: capacities 2/3 truncate accent+emoji+B
  (byte direction retains the accent lead), return 80, counts 2/3.
  Full capacity 8/12 fits all and returns 0, counts 6/9. Neither label
  uses a shortened input or finite count. Return 0 despite discarded
  source is real in the artifact and remains open. Preserve existing
  STRUNCATE at pair boundary; tests assert observed bytes/counts/guards,
  deliberately not that open return. No claim of full tuple conformance.

Defaults with no new evidence preserve previous behavior, including LC_ALL
query strings (D203), internal state packing, stream lifetime, unrelated
invalid arguments, string-copy size-zero choices and all other D182 defaults.
No new API status promotion or completion claim; Tasks 18/19/21 stay PROGRESS.

Tests: crt::secure replacement/boundaries and crt::calendar time strings;
crt_corpus21_windows for (c)-(f), full-capacity and both boundary outputs,
error counts/handler; crt_files21_windows for (a)/(b) and file confirmations;
crt_corpus19_windows for all six time strings. Existing common cases
crt_locale_time, crt_files21, crt_corpus21, crt_corpus19 pass unchanged;
none asserts a contradicted value at its current output granularity.
All assertions requiring these native tuples stay oracle=no. No golden was
edited or recaptured, and no false oracle-compatible output was manufactured.

Validation and limitations: see the dated progress entry and
`target/m8b/task18/corrections/validation.tsv` for command, exit and log paths.

D203/D204 validation results (2026-11-06, logs under corrections/ above):
CRT library 138 tests, guest DLLs/programs, binary/unsafe checks, all nine
conformance cases x3, API write/check/strict, host/guest fmt, diff check and
CI --without-math-reference all exit 0. api/STATUS.md remains byte-identical.
Windows-target guest clippy exits 101 only on the unchanged RaiseException
import (guest-clippy-windows.log). Reported guest fmt failures in
intrinsics.rs/math.rs do NOT reproduce: guest-fmt.log exit 0, protected
files unchanged. Full math CI was not rerun; historical-full-ci.log is an
unchanged copy of task18/followup/ci.log (exit 124 in
analytic::analytic_complex_mathematical_acceptance), historical evidence
only. scope-audit.log verifies protected paths and master at 108fac4.

## D205. Locale probe sweeps every BMP unit for CTYPE2 and CTYPE3 (M8b Task 18)

Recorded 2026-11-06. D192's probe added sampled CTYPE2/CTYPE3 masks, but
those 26 sample units cannot establish the classification data. The locale
probe now calls GetStringTypeW for every code unit 0x0000 to 0xFFFF, once for
CTYPE2 (kind 2) and once for CTYPE3 (kind 4). Each call is wrapped in the
existing SEH capture. Consecutive units with the same (ok, exception, mask) print
as one `CTYPE2 RUN from= to= ok= exception= mask=` or `CTYPE3 RUN ...` line.

This is observation only. No runtime behaviour changes: CTYPE2 and CTYPE3 still
return 120 (open, D177/D204). The probe's expected values remain none. Nothing
here is a Windows observation until the `locale-time-probe` workflow runs and its
artifact is read. The earlier CTYPE output lines (D192) are unchanged, and
run-42215027991 remains the record of the sampled masks.

The probe was cross-built with the README's llvm-mingw command (-Werror, exit
0). Its only static import is KERNEL32.dll. The build log is
target/m8b/task18/bmp-sweep/build.log.


## D206. Windows-observed BMP CTYPE2 and CTYPE3 tables (M8b Task 18)

Recorded 2026-11-06. Authority: Windows Server 2025 build 26100.33674,
source b6454f8b4cd3aa18e232b50d3ae7dd9d015eebbd, run 42221195630,
`target/m8b/task18/windows-observations/run-42221195630-locale-time-bmp/`.
Read probe-stdout.txt, environment.txt, source.txt and SHA256SUMS; verified
all artifact hashes. The byte-for-byte repository input copy is included at
`tests/windows-observations/ctype/bmp-run-42221195630.txt`; SHA-256:
`b78ca11265cab3f249084b0fbd95b51a95a8d90f3ef4ac83a09ef208053b2779`.
Only this native observation supplies the new classification data (D1/D49).

Before generation, independently expanded each sweep: runs are contiguous,
ordered, nonoverlapping and cover 0..65535 exactly once per kind; every call
has ok=1 and exception=0. CTYPE2: 1150 runs, 12 distinct masks, maximum 11.
CTYPE3: 1477 runs, 57 distinct masks, maximum 34304. All bounds and masks
fit u16. All 26 samples per kind in run 42215027991 agree, as do the same
26 samples per kind in the sweep artifact (52 comparisons per kind).
A (0x0041): masks 1/32832; space (0x0020): 10/72. Verification log:
`target/m8b/task18/ctype/sweep-verification.log`.

`cargo xtask ctype-table` uses only std and existing xtask utilities, reads
the repository input and writes `crates/crt/src/ctype_data.rs`. Its --check
mode verifies exact generated-source freshness. It rejects gaps, overlaps,
reversed runs, incomplete sweeps, failure/exception runs and non-u16 values.
Preserve each observation run without additional merging or deduplication;
output is sorted (from,to,mask) tuples. `cargo xtask ci` also runs --check.
No generated data is hand-edited. Binary search (slice partition_point)
selects the complete run containing a u16, without a fallback mask.

Scope: GetStringTypeW kinds 2 (CTYPE2) and 4 (CTYPE3) now return success
and write the observed mask for each unit. Default chosen as instructed:
apply the same per-unit mask to multi-unit strings, including embedded NUL
and individual surrogate halves. Native multi-unit output is UNVERIFIED
until a probe passes several units at once. Preserve the existing negative
count interpretation (any negative count includes the terminating NUL);
its CTYPE2/3 output is also unverified beyond the per-unit observations.
CTYPE1, its table/coverage and validation, pointer validation, invalid-kind
errors, IsDBCSLeadByteEx/DBCS and wcsxfrm are unchanged. Preserve exact
pre-existing zero-count precedence: kind 1 returns 87; kinds 2/4 return 120.
The zero-count and negative-count defaults are compatibility regression
checks, not native evidence from this count=1 sweep. No new dependency,
API scope change or status promotion; GetStringTypeW remains partial because
CTYPE1 is still bounded and its broader Windows equivalence is unverified.
The status tests/comment now name k32_classification_ctype_windows.

Host tests `observed_run_boundaries_and_samples` check the first/last unit
of every run, full coverage and A/space; `every_unit_matches_windows_observation`
reads the repository observation and compares all 65536 units per kind. Both
cite the D206 input/run 42221195630. xtask's parser rejection test checks
invalid observation input rather than runtime classification semantics.
Guest case `k32_classification_ctype_windows` is oracle=no (D49), cites
run 42221195630 and the SHA-256 above, prints/checks 74 fixed units per kind
(samples, boundaries, BMP endpoints, maximum masks and surrogate units),
and verifies success plus output guards. Separate local regressions check
multi-unit/negative-count defaults and unchanged pointer/zero-count errors.

Conflict: k32_classification_subset (already oracle=no) asserted failure 120
for valid kinds 2/4 on A, contradicting native masks 1/32832. Remove those
two old gap assertions and replace them in the new Windows case. The common
k32_classification case only calls CTYPE1, with no CTYPE2/3 golden conflict;
it and its goldens are unchanged. k32_classification_windows does not exist.
Focused conformance also covers crt_locale_time_windows and msvcrt_locale_time
(both oracle=no; their existing native locale citations remain unchanged).
No oracle was invoked and no golden was edited or recaptured.

All logs below are under `target/m8b/task18/ctype/`. Exact command records
are also in `validation.tsv` and `commands.jsonl`.

| Command | Exit | Log |
|---|---:|---|
| `timeout 600s cargo xtask ctype-table` | 0 | `generate.log` |
| `timeout 300s cargo fmt --all` | 0 | `fmt-write.log` |
| `timeout 300s cargo fmt --manifest-path guest-dlls/Cargo.toml --all` | 0 | `guest-fmt-write.log` |
| `timeout 600s cargo xtask ctype-table --check` | 0 | `table-check.log` |
| `timeout 600s cargo test -p crt --lib` | 0 | `crt-lib.log` |
| `timeout 900s cargo xtask guest-dlls` | 0 | `guest-dlls.log` |
| `timeout 300s cargo xtask check-guest-binaries` | 0 | `guest-binaries.log` |
| `timeout 300s cargo xtask check-guest-unsafe` | 0 | `guest-unsafe.log` |
| `timeout 900s cargo xtask guest-progs` | 0 | `guest-progs.log` |
| `timeout 300s cargo xtask api-status --write` | 0 | `api-write.log` |
| `timeout 300s cargo xtask api-status --check` | 0 | `api-check.log` |
| `timeout 900s cargo xtask guest-progs` | 0 | `guest-progs-final.log` |
| `timeout 300s cargo xtask api-status --strict` | 0 | `api-strict.log` |
| `timeout 300s cargo fmt --all -- --check` | 0 | `host-fmt.log` |
| `timeout 300s cargo fmt --manifest-path guest-dlls/Cargo.toml --all -- --check` | 0 | `guest-fmt.log` |
| `timeout 1200s cargo xtask conformance --repeat 3 k32_classification_ctype_windows k32_classification k32_classification_subset crt_locale_time_windows msvcrt_locale_time` | 0 | `conformance.log` |
| `timeout 600s cargo clippy --manifest-path guest-dlls/Cargo.toml --workspace --target x86_64-pc-windows-gnu -- -D warnings` | 101 | `guest-clippy-windows.log` |
| `timeout 1800s cargo xtask ci --without-math-reference` | 0 | `ci.log` |
| `timeout 30s python3 target/m8b/task18/ctype/scope_audit.py` | 0 | `scope-audit.log` |
| `timeout 30s git diff --check` | 0 | `diff-check.log` |
| `timeout 30s git diff --check` | 2 | `diff-check-final.log` |
| `timeout 30s python3 target/m8b/task18/ctype/scope_audit.py` | 0 | `scope-audit-final.log` |
| `timeout 30s git diff --check` | 0 | `diff-check-clean.log` |

CRT library: 140 passed. Focused conformance: all five cases x3 passed;
the saved guest output contains 148 single-unit/mask pairs and failures=0.
`api/STATUS.md` is byte-identical after --write; source status stays partial.
The scope audit verifies exactly the 12 authorized files and an empty index,
master/HEAD unchanged, byte-identical CTYPE1/codepage functions and protected
files unchanged. Every fixed guest expected mask was rechecked against the
observation independently of the Rust table.

Known existing limitations: the extra Windows-target guest clippy exits 101
only on the unchanged unused `RaiseException` import in ucrtbase/imports.rs.
It is not fixed in this scope. Full `cargo xtask ci` with math-reference
was not rerun: the historical analytic_complex_mathematical_acceptance timeout
is pre-existing (D191/D192). The requested CI --without-math-reference exits 0;
this is not full mathematical acceptance. No native probe was rerun here.
Multi-unit/negative-count CTYPE2/3 output remains the chosen unverified default.
No requested implementation or validation remains unfinished. Nothing was
committed, staged, pushed, branched, stashed or submitted as a pull request.

The first post-record diff check found an extra blank line at the end of
decisions.md (exit 2); removed it before the final clean check.

## D207. Locale probe records wcsxfrm keys for a sample set (M8b Task 18)

Recorded 2026-11-06. The earlier native run (D204, run 42213276670) recorded
wcsxfrm keys for three English-US strings only, which cannot establish the
collation keys. The locale probe now calls ucrtbase's wcsxfrm under the explicit
English_United States.1252 collation locale for 40 strings: the empty string,
ASCII letters and digits, case pairs, accented and German sharp-s and AE forms,
Greek, Cyrillic, CJK, fullwidth and circled forms, punctuation and currency.
Each line prints the input code units, the required length (NULL destination),
the returned length and the key code units.

Observation only. wcsxfrm stays an identity transform until the observed keys
are read and an implementation decision is recorded. The probe holds no expected
values. Nothing here is a Windows observation until the `locale-time-probe`
workflow runs and its artifact is read.

The probe was cross-built with the README's llvm-mingw command (-Werror, exit 0);
its only static import is KERNEL32.dll. The build log is
target/m8b/task18/bmp-sweep/build-xfrm.log.

## D208. Task 14 collided-action progress and direct streambuf coverage

Recorded 2026-11-06. Starting tree: clean master at
0fe29ef22c15457f2bf83f4a7e11c78138ae7a88. Scope: the user's two-item
closeout, leaving Task 14 `[PROGRESS]` and IMPLEMENTED = 7. No download,
new dependency, branch, commit, push, stash or pull request.

**Item A implemented.** Save the unwind entry's `toState` before invoking
its action. The existing x64 `DISPATCHER_CONTEXT.ScopeIndex` is the
language-handler scratch slot: zero means no action has started, otherwise
it stores state + 2 (so terminal state -1 is represented by 1). This is the
chosen implementation default. On `EXCEPTION_COLLIDED_UNWIND`, the saved
state takes precedence over the IP and catch-record states. It prevents
repeating the interrupted action and still runs later actions. Decoding
rejects out-of-range indices. Search-phase catch state is unchanged.

The existing ntdll `collided_unwind_handler` already copies ScopeIndex
from the interrupted dispatcher's context, and rtl's unwind loop preserves
it when it re-enters that handler. No change is needed to chain.rs, the
three-word thread block, the catch callback, any NT entry, syscall, guest
ABI, or ntdll's consolidation frame layout. Both vcruntime DLLs compile
the same eh.rs. This closes D168's "not recorded first" item only.

Host evidence: new `collided_fh3_action_records_state_before_resuming`
(interrupt an action nonlocally, assert the state was saved inside the
action, resume past it and still run the later action; override a stale
catch record), `collided_fh4_final_action_records_minus_one_before_resuming`
(the terminal action must not repeat), and
`collided_unwind_state_encoding_bounds`. The existing FH3/FH4 test bodies
and committed C++ fixtures are unchanged; the shared host mock only gains
the new environment hooks. Existing rtl test
`a_collided_unwind_resumes_the_earlier_unwind` checks dispatcher ScopeIndex
propagation. Host-only by the requested default: the scratch encoding is
our engine's internal bookkeeping, with no documented Windows program
contract for that encoding; no native Windows collision observation was
made, so no new guest assertion about that path is justified. Authority
remains D165/D168's cited Microsoft x64 exception-handling contract, not
Wine or another runtime implementation.

**Item B:** `tests/guest-progs/msvcp140_untested.cpp`, case
`conformance:msvcp140_untested`, `oracle = no`, reuses the existing
msvcp140_cxx and vcruntime140_cxx import definitions. The fixture's own
ABI declarations follow docs/abi.md, as does msvcp140_abi.cpp. No existing
fixture or golden was edited. The following are direct calls of the DLL
exports, with standard section names cited in the fixture and case:

| Function | Self-check in the new case | Standard guarantee / limit |
|---|---|---|
| showmanyc | `areas_and_defaults`: qualified base call returns zero, even with a nonempty get area | [streambuf.virt.get], base implementation returns 0; no prediction about cin's buffering |
| setbuf | `areas_and_defaults`: qualified base call with buffer/count and null/zero returns this and leaves all six pointers unchanged | [streambuf.virt.buffer], base implementation has no effect |
| eback | `areas_and_defaults`: start of the setg array, preserved after advancing | [streambuf.get.area] |
| gptr | `areas_and_defaults`, `bump_and_refill`: current input position after setg and consumption | [streambuf.get.area], [streambuf.pub.get] |
| egptr | `areas_and_defaults`, `bump_and_refill`: end of the input array, unchanged by consumption | [streambuf.get.area] |
| pbase | `areas_and_defaults`: start of the setp array, preserved after advancing | [streambuf.put.area] |
| pptr | `areas_and_defaults`: initial and advanced output position | [streambuf.put.area] |
| epptr | `areas_and_defaults`: end of the output array, unchanged by consumption | [streambuf.put.area] |
| _Gninc | `areas_and_defaults`: returns old get pointer, advances one, preserves bounds | Microsoft extension (D169), no ISO section defines it; cursor effects compared with gbump(1) in [streambuf.get.area] |
| _Pninc | `areas_and_defaults`: returns old put pointer, writes through it, advances one, preserves bounds | Microsoft extension (D169), no ISO section defines it; cursor effects compared with pbump(1) in [streambuf.put.area] |
| _Init | `areas_and_defaults`: resets six pointers to null; setg/setp and input/output work again afterwards | Microsoft extension (D169), no ISO section defines it; resulting areas match [streambuf.cons] constructor postconditions |
| sbumpc | `bump_and_refill`: buffered character, unsigned-char conversion, advance, exhausted base EOF, virtual uflow dispatch and its EOF | [streambuf.pub.get], [streambuf.virt.get], [char.traits.specializations.char] |

The standard does not specify the three Microsoft extension members, so
those checks are explicitly D169 ABI checks, not invented standard or
Windows observations. All twelve exports move implemented -> tested only
after the self-check passed three times; no partial export is promoted.
The cin object and double extractor retain partial status, with the new
case added to their existing tests tags.

**cin: partial closure, integer extraction still open.** The existing
conformance mechanism supports `stdin = stdin.txt` for self-checks:
execute() opens the file regardless of `oracle`. The new case feeds
`  314!\n` to the real standard stream without replacing rdbuf. Its
`entry` checks `cin >> double` produces 314, leaves the stream good and
leaves `!` unread ([narrow.stream.objects],
[istream.formatted.arithmetic], [facet.num.get.virtuals]). This closes the
absence of any cin input test. The exact requested `cin >> int` cannot be
called: the D166/D169 subset implements and exports only `operator>>(double&)`
(AEAN), not `operator>>(int&)` (AEAH); neither exports.def nor the existing
import definition contains the latter. Default taken: preserve this run's
implemented-function test scope, do not add an unrequested integer parser
or disguise double extraction as integer extraction. The integer-specific
requirement remains open, owned by the Task 14 implementer in a separately
scoped extension. The stdin STOP condition did not apply. This limitation
is reported explicitly rather than claiming the exact integer check ran.

**Still open, deliberately no implementation in this run:**

- I/O `catch (...)`: owner **user** for the C++ catch-frame design choice;
  Task 14 implementer afterwards. Rust frames cannot perform that catch;
  the D169 partial statuses remain partial.
- `_Lockit` kinds above 7: owner **user** for approval to download the pinned
  microsoft/STL headers, then Task 14 implementer for the ABI review (D166).
- A converting codecvt imbued into a standard stream: same owners and
  pinned-header prerequisite (D166/D169).
- RTTI locators: same owners and pinned-header prerequisite (D166/D169).
- `_Fiopen` prot other than `_SH_DENYNO`: owner **Task 14 implementer** if
  a Microsoft extension caller is later in scope. The user's documented
  finding is retained: Microsoft's standard basic_filebuf::open path
  always passes `_SH_DENYNO`, so the alternate prot is unreachable through
  that standard public API. No header was fetched or newly inspected to
  claim an independent observation; unsupported prot continues to fail
  visibly as D169 says.
- D165/D168 Windows-only observations: owner **Windows runner/operator**,
  then Task 14 implementer to reconcile evidence. These are throw
  ExceptionAddress/rethrow records, catch-object copy versus unwind order,
  noexcept terminate order, bad_alloc compatibility, _purecall exit status,
  and __std_exception_copy allocation failure. No Windows run here.
- D169 Windows-only observations: same owners. These are float rounding
  options, exact _Syserror_map texts and _Winerror_map table, double
  extraction out-of-range behavior, and observable standard-stream
  buffering differences. Native execution of the existing fixtures is
  still required; these self-checks do not replace that evidence.

Validation results are recorded below, with logs entirely under
`target/m8b/task14/close/`. Full CI's known math-reference timeout and
Windows-target guest clippy's unused ucrtbase RaiseException import remain
pre-existing, out-of-scope failures; neither was fixed or rerun. The
requested CI invocation explicitly excludes math-reference acceptance.

**Validation (final source, debug guest DLLs):**

| Command | Exit | Log under target/m8b/task14/close/ |
|---|---:|---|
| `timeout 600s cargo test -p crt --lib` | 0 | `crt.log` |
| `timeout 600s cargo test -p rtl --lib except` | 0 | `rtl.log` |
| `timeout 900s cargo xtask guest-dlls` | 0 | `guest-dlls.log` |
| `timeout 300s cargo xtask check-guest-binaries` | 0 | `check-guest-binaries.log` |
| `timeout 300s cargo xtask check-guest-unsafe` | 0 | `check-guest-unsafe.log` |
| `timeout 900s cargo xtask guest-progs` | 0 | `guest-progs.log` |
| `timeout 1200s cargo xtask conformance --repeat 3 cxxeh cxxeh_xdll cxxeh_term_unhandled cxxeh_term_noexcept cxxeh_term_dtor cxxeh_term_copy cxxeh_term_rethrow msvcp140_abi msvcp140_untested` | 0 | `conformance.log` |
| `timeout 900s cargo xtask conformance corpus-glslang` | 0 | `glslang.log` |
| `timeout 300s cargo xtask api-status --write` | 0 | `api-write.log` |
| `timeout 300s cargo xtask api-status --check` | 0 | `api-check.log` |
| `timeout 300s cargo xtask api-status --strict` | 0 | `api-strict.log` |
| `timeout 300s cargo fmt --all -- --check` | 0 | `fmt-host.log` |
| `timeout 300s cargo fmt --manifest-path guest-dlls/Cargo.toml --all -- --check` | 0 | `fmt-guest.log` |
| `timeout 1800s cargo xtask ci --without-math-reference` | 0 | `ci.log` |
| `timeout 30s git diff --check` | 0 | `diff-check.log` |

CRT: 143 passed. Focused rtl exception suite: 17 passed. All nine selected
C++/msvcp140 cases passed three runs each; the new case has 23 successful
checks and `failures 0`. corpus-glslang passes. The new PE's imported names
include all twelve covered functions (`fixture-imports.log`); its stdout
and the other selected cases' stdout/stderr are also copied here. Running
api-status --write after the twelve status promotions leaves api/STATUS.md
byte-for-byte unchanged (msvcp140 is noref); --check and --strict pass.
CI --without-math-reference exits 0; it does not establish math-reference
acceptance or Windows-target guest clippy success.

Two corrected development attempts are retained: guest-dlls initially
exited 1 for an unconstrained generic bad() call, before using the shared
host-tested encode/decode helpers (`guest-dlls-initial.log`); guest-progs
initially exited 1 because the new fixture omitted vcruntime140_cxx from
its link header (`guest-progs-initial.log`). Both final rebuilds exit 0.
No existing fixture was changed to resolve either failure.

Preservation audit (`preservation.log`): all 17 existing cxxeh host test
bodies and every committed guest fixture are unchanged. No golden, probe,
workflow, math source/test, generated reference/table, api/scope.txt,
corpus manifest/needs tag, or docs/abi.md changed. All edits remain in the
working tree on master at the starting commit; nothing is staged,
committed, pushed, branched, stashed or submitted as a pull request.

## D209. Closure policy and per-item decisions for M8b (user-approved 2026-11-06)

Recorded on the user's approval of the closure recommendations. A task is DONE
when its exit criteria pass. Where a criterion cannot be verified here, the
task closes as a documented partial with each gap named in the decisions log.
Nothing below changes runtime behaviour by itself.

Task 14 (C++ exceptions and msvcp140), DONE with these accepted gaps:
- `catch (...)` in msvcp140 I/O functions: accepted gap (D169). User stream
  buffers that throw do not set badbit. Standard-conformance gap, not a glslang
  blocker.
- `_Lockit` kinds above 7, the converting `codecvt`, RTTI locators: deferred to
  post-M8b. No STL header download. Behaviour stays fail-visible.
- Non-`_SH_DENYNO` `_Fiopen`: unreachable from the public API (standard
  `basic_filebuf::open` always passes `_SH_DENYNO`). Closed.
- D165, D168 and D169 are accepted. Their Windows-only items are unverified and
  listed in D169. The `cxx-fixtures` workflow may be dispatched once; its result
  is recorded when it runs and does not gate closure.
- `cin >> int` is not added (outside the D166 subset). `cin >> double` covers
  stdin.
- vcruntime140 and vcruntime140_1 stay `--system32`-only for M8b (D164).
- The math reference waiver (Task 14 checkpoint) stands for this task. Task 22
  runs the full math reference.

Task 21 (retained APIs), DONE: `partial` is the accepted end state for M8b,
with the unverified choices in D196 to D199 and D182 to D186. The seventh report
class is closed (D200). The retained-row snapshot is corrected (D199).

Task 18 (locale and classification), NOT YET DONE. Remaining:
- `wcsxfrm` collation keys: implement from the 40 observed keys (D207) using the
  existing DUCET table. Waits for the `locale-time-probe` run that records them.
- DBCS lead bytes: implement `IsDBCSLeadByteEx` from the observed ranges for
  932, 936, 949, 950 and 1361. DBCS conversion paths stay partial.
- `_wgetcwd` exact-size ERANGE and the `_TRUNCATE` 0/80 split: recorded as
  observed edge cases; closed as documented partial unless a targeted probe shows
  a rule.
- Native lconv fields: the observed values are accepted as the spec.

Task 19 (corpus and loader), NOT YET DONE. Remaining:
- `AddDllDirectory` ordering: the unverified ordering is accepted and recorded.
- D104 to D106 audit items without tests: write the tests.
- Corpus exclusions: the current `needs=M9` and `needs=M11` tags are the
  accepted closure state. Their owning milestones are named.

Tasks 22 to 24 proceed after Tasks 18 and 19. Task 22 runs the full math
reference once in the background. Task 23 needs the user's commit authorisation
on a clean tree. Task 24 closes only if the startup and trivial-NT-call
criteria pass; a failing criterion is reported and M8b stays open.


## D210. Observed DBCS lead bytes and D104-D106 audit coverage (M8b Tasks 18/19)

Recorded 2026-11-06. User-authorized implementation/test closure, no commit,
push, branch, stash, PR, network access or dependency. Starting HEAD is master
0fe29ef22c15457f2bf83f4a7e11c78138ae7a88. The actual initial tree also contains
D208's code, API-status and fixture changes, beyond the stated D209/task-heading
edits. Preserve all of them; the starting patch/status/hash manifest is under
`target/m8b/closure/`. This decision is appended after the preserved D209.
Tasks 18 and 19 stay `[PROGRESS]`; IMPLEMENTED remains 7.

**Item A, verified before implementation.** Read both probe-stdout.txt files:
`target/m8b/task18/windows-observations/run-42215027991-locale-time/`
(source 108fac4) and `run-42221195630-locale-time-bmp/` (source b6454f8).
Windows Server 2025 build 26100. Each has exactly 256 unique LEADALL bytes
for each of the five pages; both agree byte for byte on lead and LastError.
All outside-range bytes have lead=0, and all 1,280 calls per run retain the
LastError sentinel 4660. No difference from the requested ranges was found:

| Page | Inclusive hexadecimal ranges | lead=1 bytes per run |
|---|---|---:|
| 932 | 81-9F, E0-FC | 60 |
| 936 | 81-FE | 126 |
| 949 | 81-FE | 126 |
| 950 | 81-FE | 126 |
| 1361 | 84-D3, D8-DE, E0-F9 | 113 |

Input SHA256s are dbebb9bf651e70c36ca46f723222a9cd9a836f43bad847e184fea741ba152943
and b78ca11265cab3f249084b0fbd95b51a95a8d90f3ef4ac83a09ef208053b2779,
respectively. Counts, uniqueness and every out-of-range result are logged in
`target/m8b/closure/leadall-verification.log`.

`crt::classification::dbcs_lead_byte` returns Some(bool) for those pages
and for the specified non-DBCS pages; None preserves invalid-page error 87.
Kernelbase's existing export delegates to this host-tested helper and leaves
LastError alone for both successful lead/non-lead queries. No new export.
The query returns FALSE with unchanged LastError for 0, 1, 2, 3, 437, 1252,
20127 and 65001. Page 1200 is not a lead-byte page: Windows reports FALSE with
error 87 for every byte (run 42215027991), so the query keeps that error (the
helper returns None). An earlier draft of this item changed 1200 to FALSE with
unchanged LastError; that contradicted the observation and was reverted. Do not
extend `single_byte_page` or conversion.

Host tests cover every range's endpoints and immediate outside neighbors,
all 256 bytes and the observed counts, all specified non-DBCS pages, and
invalid pages. New `k32_classification_dbcs_windows` (oracle=no, D49) uses
fixed observed samples at every boundary and checks the LastError sentinel.
Remove the five installed pages from the obsolete rejection loop in
`k32_classification_subset`; invalid-page coverage stays there, while the
Windows case checks the observed values, including page 1200's error 87. No common golden changes or new
Wine conflict: the rejection loop was already in an oracle=no case.

**Still partial:** MultiByteToWideChar/WideCharToMultiByte DBCS conversion.
Their own `string.rs::resolve` selection does not call the lead-byte helper;
it and all conversion sources/tests remain unchanged. Lead queries for
other unsupported installed pages still fail 87. IsDBCSLeadByteEx therefore
retains partial status. `wcsxfrm` is not implemented here and remains open.

**Item B inventory and disposition.** The initial audit was listed before
implementation. The Task 19 D178 execution record is historical: D181-D183
already supplied several of its missing implementations/tests. No CRT, rtl,
loader, guest ABI, NT entry or thread-block layout changes for Item B.

| Audit item (D104-D106/D178) | Coverage / remaining work |
|---|---|
| Thread module reference | STOP: D178 does not retain the start routine's module; fixing lifetime needs loader work, forbidden in this run. No lifetime guarantee/test fabricated. |
| CRT/non-CRT FLS cleanup | New crt_closure: join CreateThread, _beginthreadex and _beginthread workers; errno/handler isolation; HeapSize sees the PTD live before exit and freed after join. _beginthread is joined through a duplicate while _endthread owns the original. PTD/errno offset-zero check is explicitly our internal regression, not a Windows ABI assertion. |
| _cexit, _c_exit, _exit, _Exit | Four new oracle=no cases: returning variants return; _cexit flushes before detach and runs LIFO callbacks once; independent DLL observer verifies post-UCRT-detach bytes and callback sequence. No-cleanup variants leave both callback tables and buffered bytes untouched. |
| exit, quick_exit, _crt_at_quick_exit | New exit and quick_exit cases directly call DLL exports: normal LIFO 21 versus quick-only LIFO 43, physical flush versus no flush, excluding the other table. |
| Onexit-table trio | New tables case: empty execute, preserve a populated table on init, LIFO, register another callback during execution (231), repeated execution and reuse. |
| abort, _set_abort_behavior | New abort case: masked flag updates/previous value, SIGABRT delivery, cleared-reportfault no-cleanup/no-flush effects. Watcher normalizes terminal code to a test verdict; it does not prove status 3. Existing crt_wassert oracle case separately checks abort status 3. Native default-reportfault observations remain open. |
| Thread-local invalid handler, _invalid_parameter_noinfo | New crt_closure: setter/getter/previous handler, local precedence, global fallback, zero detail arguments and worker isolation. Default failfast Windows observation remains unverified. |
| Aligned heap | Already tested by crt_task21 and crt::aligned::tests (D181); rerun. Native zero-size offset/mismatched metadata/new-mode gaps remain open, no invented expectations. |
| malloc/new mode | STOP on reproduced contract failure: opt-in --new-handler-contract requires the D104 handler call on allocation failure; returns 1 here. No fix or promotion. Explicit diagnostic uses GetProcAddress for malloc and disables compiler builtins. |
| _putenv | Existing crt_task21 tests both CRT tables (D181), rerun. Opt-in --putenv-os-contract reproduces missing documented OS synchronization (exit 1): STOP, no fix. Post-mutation initial snapshots remain open/unobserved; no stale pointer is dereferenced. |
| _initialize_wide_environment | New crt_closure directly calls it: OS fixture present in the wide table, initial getter, case-insensitive lookup and repeated initialization preserving the table. No post-mutation initial-snapshot claim. |
| Stream-table limit | Already tested by crt_task21 (D181), rerun. 20..512 supported; extension to 8192 stays partial. |
| Unicode text modes | New crt_closure checks documented D105 partial EINVAL and preserves text/binary mode behavior. Unicode conversion remains unimplemented, no Windows equivalence claimed. |
| _read, _write, _lseeki64, _close, _commit, _isatty | New crt_closure: physical CRLF through independent Win32 ReadFile, text CRLF/Ctrl-Z/EOF, seek clearing EOF, SET/CUR/END, binary preservation, zero-length, closed/invalid descriptor errors/handler calls. _isatty agrees with GetFileType on existing standard handles and a regular file; positive character-device and pipe branches remain unexercised. CreatePipe is unimplemented and was not added. |
| Wildcard argv | New crt_closure_argv: narrow/wide mode-2 expansion, ASCII-case-insensitive ordering (D104's existing default), directory prefix, star/question mark, no-match preservation and mode-1 literals. msvcrt's D178 no-expansion subset is labelled separately; opt-in --msvcrt-contract reproduces missing D104 expansion (exit 1): STOP, no fix. |
| Scanf, secure/positional printf | Already covered by crt_scanf21/crt_scanf21_windows (D183), crt_printf21/crt_printf21_windows and crt_corpus19_windows (D178/D182); rerun, no behavior change. Their recorded native/unimplemented encoding edges stay partial. |
| Floating-format integration | New direct __stdio_common_vsprintf self-check in crt_closure, D106 standard ties-to-even, legacy ties-away and exact representable f/e/g output. Existing common CRT/printf oracle cases rerun. A dedicated new UCRT floating-format oracle golden remains open: this run preserves all goldens, and the legacy rounding assertion stays in oracle=no per D106/D49; no new Windows observation is claimed. |

The three opt-in documented-contract tests intentionally fail on the existing
implementation, are retained in the sources, and are not registered as passing
conformance cases. Commands/results are under `target/m8b/closure/`; they do
not waive the gaps or assert that Windows behaves like our partial subset.
All routine implementation defaults are the existing documented ones; the
only runtime change in this item is the five lead-byte ranges.

**Bookkeeping.** Promote 21 previously implemented exports only after direct
coverage passes (the exact list/tags is in api/status.txt's D210 rows).
Keep all partial exports partial; retain implemented abort/_isatty and the
initial-wide-environment getter with explicit limits and test references.
Regenerate api/STATUS.md because these 21 statuses change. Preserve D208's
pre-existing status promotions. Both task headings remain `[PROGRESS]`.

**Validation.** Results, exact commands, initial development failures and
preservation hashes are under `target/m8b/closure/`. Final command results
are recorded below after the checks complete. Full math-reference CI's known
timeout and Windows-target guest clippy's unused RaiseException import are
pre-existing limitations; this run invokes CI --without-math-reference and
does not claim either excluded check passed.

All log paths below are relative to `target/m8b/closure/`.

| Command | Exit | Log |
|---|---:|---|
| `timeout 600s cargo test -p crt --lib` | 0 | `crt.log` |
| `timeout 900s cargo xtask guest-dlls` | 0 | `guest-dlls.log` |
| `timeout 300s cargo xtask check-guest-binaries` | 0 | `check-guest-binaries.log` |
| `timeout 300s cargo xtask check-guest-unsafe` | 0 | `check-guest-unsafe.log` |
| `timeout 900s cargo xtask guest-progs` | 0 | `guest-progs.log` |
| `timeout 1200s cargo xtask conformance --repeat 3 k32_classification k32_classification_subset k32_classification_ctype_windows k32_classification_dbcs_windows crt_locale_time_windows msvcp140_abi msvcp140_untested crt_closure crt_closure_argv crt_closure_exit crt_closure_cexit crt_closure_c_exit crt_closure__exit crt_closure__Exit crt_closure_quick_exit crt_closure_tables crt_closure_abort crt_task21 crt_scanf21 crt_scanf21_windows crt_printf21 crt_printf21_windows crt_corpus19 crt_corpus19_windows crt_wassert` | 0 | `conformance.log` |
| `timeout 300s cargo xtask api-status --write` | 0 | `api-write.log` |
| `timeout 300s cargo xtask api-status --check` | 0 | `api-check.log` |
| `timeout 300s cargo xtask api-status --strict` | 0 | `api-strict.log` |
| `timeout 300s cargo fmt --all -- --check` | 0 | `fmt-host.log` |
| `timeout 300s cargo fmt --manifest-path guest-dlls/Cargo.toml --all -- --check` | 0 | `fmt-guest.log` |
| `timeout 30s git diff --check` | 0 | `diff-check.log` |
| `timeout 1800s cargo xtask ci --without-math-reference` | 0 | `ci.log` |

CRT: 145 passed. Final conformance: all 25 cases pass three runs each.
CI --without-math-reference exits 0. rtl was not changed; its workspace tests
also pass in CI, without claiming a separate cargo test -p rtl invocation.
api/STATUS.md changes only through --write: UCRT tested 165 -> 186;
implemented 147 -> 126. IsDBCSLeadByteEx and conversion statuses stay partial.
All goldens, probes, workflows, math sources/tests, corpus needs tags,
api/scope.txt, generated reference/table files and ABI are unchanged.
Preservation checks also confirm initial D208/D209 work and headings unchanged.

Development attempts retained: guest-progs-initial.log exits 1 because the
pinned headers omit thread-handler declarations; fixed by resolving their
existing exports with GetProcAddress. conformance-initial.log exits 1 because
CreatePipe is unavailable; the test now uses existing handles, without adding
an API. The first malloc diagnostic was optimized by the compiler; the final
explicit export call with -fno-builtin confirms allocation_is_null=1, errno=12,
handler_calls=0. No allocation-overflow bug is inferred from the earlier test.
The three final opt-in contract reproductions each exit 1 as recorded:
new-handler-contract.log, putenv-os-contract.log, msvcrt-wildcard-contract.log.
No Item B behavior was fixed. The full CI math-reference timeout and unused
RaiseException Windows-target clippy failure are not rerun or fixed here.


## D211. Close Task 19 contracts and prepare observed XFRM data (M8b)

Recorded 2026-11-06. Started from clean master 326310c. User approval fixes
malloc/new-handler and UCRT _putenv OS synchronization, accepts the msvcrt
wildcard and thread-module-lifetime gaps, and prepares data only for wcsxfrm.
D1/D49 remain binding: Windows documented contracts and native observations
are authority; no Wine code/data, new goldens or new native execution.

**Item A — FIXED.** UCRT's existing allocation path now attempts allocation,
then, on failure with _set_new_mode(1), calls _callnewh with the original size.
A nonzero handler result retries allocation; zero/no handler returns NULL and
sets ENOMEM. Mode zero skips the handler. ENOMEM is set after the handler
rejects, not before it runs. The same retry helper covers existing alloc
callers and non-NULL realloc; multiplication overflow and zero/free rules are
unchanged. Host crt::allocation tests prove failure/handler/success ordering
and rejection termination without real memory exhaustion. Registered
crt_closure_new_handler (oracle=no, D49) retains --new-handler-contract and
checks mode zero/one, original size, errno order, rejection, repeated failure,
no-handler failure and successful allocation. No guest ABI/new NT entry.
Contract: D104 and Microsoft's [_set_new_mode](https://learn.microsoft.com/en-us/cpp/c-runtime-library/reference/set-new-mode?view=msvc-170),
[_set_new_handler](https://learn.microsoft.com/en-us/cpp/c-runtime-library/reference/set-new-handler?view=msvc-170)
and [_callnewh](https://learn.microsoft.com/en-us/cpp/c-runtime-library/reference/callnewh?view=msvc-170).
These are documented-contract assertions, not a new native allocation capture.

**Item B — FIXED.** UCRT _putenv/_wputenv (and the existing _wputenv_s
wrapper) synchronize OS environment through existing kernelbase
SetEnvironmentVariableA/W -> ntdll RtlSetEnvironmentVariable. Both CRT table
updates are prepared before OS mutation, then published only on success.
Temporary name storage preserves the caller's input. Failure frees unpublished
copies and maps the existing OS error without publishing either table.
Registered crt_closure_putenv_os (oracle=no, D49) retains --putenv-os-contract:
add/replace/delete, both initialized CRT tables, ACP accent conversion, wide
and secure-wide setters, independent GetEnvironmentVariableW and
GetEnvironmentStringsW views, and input preservation. crt_task21 now loads
msvcrt before the mutation to test independent already-created CRT state:
loading it afterwards correctly snapshots the modified OS environment.
Post-mutation initial-environment snapshots remain OPEN (D181/D210); no claim
or stale-pointer dereference. No new NT entry, guest ABI or cross-CRT forwarding.
Contract: D104's environment bullet, D105/D181's retained environment audit,
and Microsoft [_putenv/_wputenv](https://learn.microsoft.com/en-us/cpp/c-runtime-library/reference/putenv-wputenv?view=msvc-170).

**Accepted gaps (explicit approval in this run, D209 policy).**

| Gap | Owner | Reason / retained behavior |
|---|---|---|
| msvcrt wildcard expansion | CRT argv owner, post-M8b msvcrt expansion work | D178's no-expansion subset is accepted. Existing crt_closure_argv tests that subset; --msvcrt-contract remains an opt-in failing expansion reproduction, not a passing conformance case. No expansion implemented. |
| Thread start-routine module lifetime | Loader/module-lifetime owner, post-M8b loader work | D178 does not retain the routine's module. Correct lifetime requires loader ownership/reference work, outside this run. No loader change or lifetime guarantee; existing FLS/thread cleanup coverage remains. |

Other retained partial/unverified edges remain named, not promoted: CRT owns
post-mutation initial snapshots, native aligned zero-size/offset/metadata
edges, default-abort/failfast evidence, streams above 512, Unicode text-mode
conversion, positive-device/pipe tty coverage and rand_s without rdrand.
CRT/NLS owns the previously unverified locale formatting/casing/error edges.
D210's direct floating-format self-check and existing oracle cases supply
integration coverage; a dedicated additional floating oracle capture remains
unavailable in this golden-preserving run. D209 closes unverifiable criteria
as documented partials; these are not new claims of Windows equivalence.

**Item C — DATA ONLY.** cargo xtask xfrm-table [probe-stdout.txt] [--check]
parses the locale probe's XFRM header and indexed rows and generates
tests/windows-observations/xfrm/keys.tsv (no runtime consumer). It rejects
missing/duplicate/failing headers, nonsequential indices, count/row mismatch,
missing key fields, invalid hex, inconsistent required/ret/key lengths and
keys longer than the probe's 64-unit buffer. Five host tests reproduce all
three exact D204 keys and exercise the requested refusal cases. CI checks
freshness alongside ctype-table.

The default committed input is
tests/windows-observations/xfrm/sample-run-42213276670-probe-stdout.txt:
ONLY apple, Banana and café from run 42213276670, Windows Server 2025
26100.33674 (D204). It preserves the original three lines and source hash.
The old probe did not print XFRM sizing calls: the normalized header/count
and indices are sample metadata, and required=ret is explicitly a derived
format placeholder, not an observed sizing result. Keys reproduce the probe
output before its NUL/guard units. This documented default avoids inventing
any of the other 37 observations. Once the full 40-string capture arrives,
commit the unmodified probe-stdout.txt here, change the default input and
regenerate; collation implementation follows that evidence. Until then
wcsxfrm remains the identity transform (D182/D204/D207). No runtime changes
for Item C. Task 18 stays [PROGRESS].

**Closure.** Task 19 is [DONE] as a documented partial under D209: all nine
untagged corpus executables pass their approved functional outputs/file-effect
checks three times, all ten existing needs=M9/M11 exclusions retain explicit
D209 approval and unchanged metadata, and D104-D106 retained subset contracts
have tests (D210 plus these fixes). No closure criterion remains unmet under
that policy; this does not claim the accepted gaps or native partial edges
are implemented, or that M8b/Task 18 is complete. No API status promotion:
only test references/remaining-gap comments change. api-status --write was
run and api/STATUS.md is byte-identical to HEAD. rtl was not touched.

Validation results follow; all logs are under target/m8b/closure2/.

| Command | Exit | Log (relative to target/m8b/closure2/) |
|---|---:|---|
| `timeout 300s cargo fmt --all` | 0 | `fmt-host-write.log` |
| `timeout 300s cargo fmt --manifest-path guest-dlls/Cargo.toml --all` | 0 | `fmt-guest-write.log` |
| `timeout 300s cargo xtask xfrm-table` | 0 | `xfrm-write.log` |
| `timeout 300s cargo xtask xfrm-table --check` | 0 | `xfrm-check.log` |
| `timeout 600s cargo test -p xtask xfrm::tests` | 0 | `xfrm-tests.log` |
| `timeout 600s cargo test -p crt --lib` | 0 | `crt.log` |
| `timeout 900s cargo xtask guest-dlls` | 0 | `guest-dlls.log` |
| `timeout 300s cargo xtask check-guest-binaries` | 0 | `check-guest-binaries.log` |
| `timeout 300s cargo xtask check-guest-unsafe` | 0 | `check-guest-unsafe.log` |
| `timeout 900s cargo xtask guest-progs` | 0 | `guest-progs.log` |
| `timeout 1200s cargo xtask conformance --repeat 3 crt_closure_new_handler crt_closure_putenv_os crt_closure crt_closure_argv crt_closure_exit crt_closure_cexit crt_closure_c_exit crt_closure__exit crt_closure__Exit crt_closure_quick_exit crt_closure_tables crt_closure_abort k32_classification k32_classification_subset k32_classification_dbcs_windows crt_locale_time_windows crt_task21 crt_corpus21 crt_corpus19 crt_corpus19_windows crt_printf21 crt_printf21_windows crt_scanf21 crt_scanf21_windows crt_hello crt_selfcheck crt_strings` | 1 | `conformance.log` |
| `timeout 300s cargo xtask api-status --write` | 0 | `api-write.log` |
| `timeout 300s cargo xtask api-status --check` | 0 | `api-check.log` |
| `timeout 900s cargo xtask guest-progs` | 0 | `guest-progs-final.log` |
| `timeout 300s cargo fmt --all -- --check` | 0 | `fmt-host.log` |
| `timeout 1200s cargo xtask conformance --repeat 3 crt_closure_new_handler crt_closure_putenv_os crt_closure crt_closure_argv crt_closure_exit crt_closure_cexit crt_closure_c_exit crt_closure__exit crt_closure__Exit crt_closure_quick_exit crt_closure_tables crt_closure_abort k32_classification k32_classification_subset k32_classification_dbcs_windows crt_locale_time_windows crt_task21 crt_corpus21 crt_corpus19 crt_corpus19_windows crt_printf21 crt_printf21_windows crt_scanf21 crt_scanf21_windows crt_hello crt_selfcheck crt_strings` | 0 | `conformance-final.log` |
| `timeout 300s cargo fmt --manifest-path guest-dlls/Cargo.toml --all -- --check` | 0 | `fmt-guest.log` |
| `timeout 1200s cargo xtask conformance --repeat 3 corpus-rg corpus-bat corpus-fd corpus-jq corpus-gojq corpus-hexyl corpus-sqlite3 corpus-zstd corpus-xz corpus-lz4 corpus-curl corpus-7za corpus-busybox corpus-lua54 corpus-b3sum corpus-nasm corpus-ninja corpus-glslang corpus-python` | 0 | `corpus.log` |
| `timeout 300s cargo xtask api-status --strict` | 0 | `api-strict.log` |
| `timeout 1800s cargo xtask ci --without-math-reference` | 0 | `ci.log` |
| `timeout 30s git diff --check` | 0 | `diff-check.log` |
| `timeout 30s git diff --check` (final records) | 0 | `diff-check-final.log` |

Final CRT host tests: 147 passed. XFRM parser: 5 passed. All 27 selected
conformance cases pass three runs; nine corpus cases pass three runs with ten
approved exclusions. CI --without-math-reference exits 0, including the new
XFRM freshness check. RTL was not changed, so no separate rtl command was
required (workspace CI still exercises it).

Development correction: conformance.log exits 1 solely at crt_task21's stale
CRT-ownership fixture, which initialized msvcrt after changing the shared OS
environment. Move the initialization before mutation, preserving the ownership
assertion; guest-progs-final.log and conformance-final.log are the fresh passing
evidence. No golden changed to accommodate this correction.

Known pre-existing failures, not fixed or rerun: full cargo xtask ci's
math-reference timeout and Windows-target guest clippy's unused RaiseException
import. The successful CI command deliberately excludes math-reference; it
does not prove either excluded command passes. No network access/dependencies,
new NT entries, guest ABI change, loader change, commit, push, branch, PR or
stash. preservation.log verifies goldens, Windows probes, workflows, math
sources/tests, api/scope.txt, corpus manifest/tags and protected generated
reference/tables unchanged. api/STATUS.md remains byte-identical after --write.


## D212. Full Windows wcsxfrm evidence; STOP on incompatible collation data (M8b Task 18)

Superseded by D214 (run 42263530257): the rule and the comparator fix are implemented.

Recorded 2026-11-06 on master at 074131036e649bd343a0ee2420a7e98094252a07.
The user requires STOP rather than an input-specific implementation if no
single key rule can be derived from the available tables. No runtime change,
status promotion, commit, push, branch, PR or stash is made.

**Authority and integrity.** Windows Server 2025 build 26100, source 326310c;
the locale probe is unchanged since 0fe29ef. Unmodified capture:
`tests/windows-observations/xfrm/run-42259262682-probe-stdout.txt`, SHA-256
`6351b74ced19497f584e2a7bf3039d8e026aa7ebb788947e75b75dbb8dd6a864`.
The successful English-US header declares 40 rows. Host analysis verifies
indices 0..39, every input, key, required and ret against keys.tsv before
using them. All required/ret values equal the printed key length. The earlier
three-string sample is a subset, not independent key evidence.

**Method and results.** `target/m8b/wcsxfrm/analyze.py` compiles an analysis-only
copy of the current collation.rs, adding an accessor to its private Elements
iterator and importing the unchanged generated collation_data.rs. It uses
flags=0, including the existing word-sort handling; no substitute UCA
implementation, downloaded data or Wine data. `analysis.rs` and `analysis.log`
retain all 40 element streams, native keys and candidate comparisons.
Three candidates use nonzero primary/secondary/tertiary weights separated by
0001 and a fourth trailing 0001: direct u16 weights; big-endian primary bytes
with secondary/tertiary units; and that byte encoding with trailing common
secondary 0020/tertiary 0002 weights trimmed. Each reproduces only row 0
(empty), 1/40; all rows 1..39 mismatch. These are tested hypotheses, not a
claim that every possible encoding has been enumerated.

There is stronger evidence against a mere encoding change: the existing
CompareStringW comparator, invoked on all 780 distinct pairs, disagrees with
the observed keys' lexicographic order on these five pairs:

| Rows / inputs | Existing DUCET comparator | Observed Windows keys |
|---|---|---|
| 19/37: underscore / exclamation | less | greater |
| 19/39: underscore / dollar | less | greater |
| 23/24: sharp-s / ss | greater | equal |
| 25/26: AE ligature / AE | greater | equal |
| 33/34: hiragana A / katakana A | less | greater |

A collation-preserving encoding of those weights cannot change three order
relations and two equivalence relations. For example, lowercase a has DUCET
(2380,0020,0002), but native primary bytes 000e,0002; b has DUCET primary
239a and native 000e,0009. Sharp-s additionally has a primary-zero secondary
011e element and tertiary 0004 weights absent from ss; the observed keys
are identical. Neither D185's generator nor another existing repository table
provides native primary-weight assignments or these English-US tailorings.
Deriving arbitrary per-character/weight substitutions from just the observed
strings would fit this sample rather than establish a general table rule.
The data establishes that a different/tailored table is needed; it does not
establish how to generate that table from DUCET. This is the requested STOP:
no rule reproducing all 40 is established from the available tables. Do not
special-case the observed inputs or import a new external table.

**What the capture does establish.** Empty gives four 0001 separators;
ordinary Latin, digits, Greek and Cyrillic show two primary bytes per element.
The apple primary bytes are 000e,0002,000e,007e,000e,007e,000e,0048,000e,0021.
Accents add a secondary section (café and cafe + combining acute agree),
uppercase adds 0012 in the tertiary section, fullwidth uppercase A has 0013,
and circled digit one has 0006. Kana and hyphen have further sections.
These are structural observations, not a complete key rule: four separators
alone do not supply native weights, accent composition or arbitrary positions.

**Scope and sizing disposition.** Intended implementation scope is English-US
LC_COLLATE only; every other locale would retain identity. Because of STOP,
the existing identity path remains for all locales, including English-US;
no native key support is claimed. NULL/count=0 and count=64 return lengths
are observed. The capture prints only ret key units, so the destination NUL
and guard values are not directly observed. Exact-required-size and one-short
destinations are unverified. The user-selected future default is to return the
required key length, never write beyond count, and append NUL only when there
is space (count > required); no short-buffer behavior is implemented here.

**Tests and records.** xfrm-table now defaults to the full capture and
regenerates keys.tsv; its data rows are unchanged from the user's supplied
table. A host parser test reads the capture with include_str!, validates all
40 required/ret lengths, compares its rendering with the generated file, and
checks the sample subset. This tests observation integrity, not wcsxfrm.
No CRT key/sizing tests or k32_wcsxfrm_windows case are added after STOP:
they would knowingly fail the unchanged implementation. Existing goldens
remain unchanged. crt_corpus21's identity assertions execute in the initial
C locale, before restartable() changes locale, so they do not contradict the
English-US capture and stay in the common case. crt_corpus21_windows has no
wcsxfrm assertions to move. Requested D182/D204 implementation cross-references
are replaced with truthful STOP references rather than an implementation claim.

D209's other Task 18 criteria are closed/documented partial (DBCS via D210;
_wgetcwd exact-size, _TRUNCATE return split and lconv via D209), but the key
criterion is unmet. Task 18 remains [PROGRESS]. wcsxfrm remains partial with
its existing test reference; no status changes are justified. The known full
math-reference CI timeout and Windows-target guest clippy unused
RaiseException import failure remain pre-existing, outside this change; neither
is fixed or waived. Full math-reference CI is not rerun.

Validation commands and exit codes follow; logs are under target/m8b/wcsxfrm/.

| Command | Exit | Log (relative to target/m8b/wcsxfrm/) |
|---|---|---|
| `timeout 300s cargo xtask xfrm-table` | 0 | `xfrm-generate.log` |
| `timeout 120s python3 target/m8b/wcsxfrm/analyze.py` | 0 | `analysis.log` |
| `timeout 600s cargo test -p crt --lib` | 0 | `crt-tests.log` |
| `timeout 600s cargo test -p xtask` | 0 | `xtask-tests.log` |
| `timeout 300s cargo xtask xfrm-table --check` | 0 | `xfrm-check.log` |
| `timeout 900s cargo xtask guest-dlls` | 0 | `guest-dlls.log` |
| `timeout 300s cargo xtask check-guest-binaries` | 0 | `guest-binaries.log` |
| `timeout 300s cargo xtask check-guest-unsafe` | 0 | `guest-unsafe.log` |
| `timeout 900s cargo xtask guest-progs` | 0 | `guest-progs.log` |
| `timeout 1200s cargo xtask conformance --repeat 3 crt_corpus21 crt_corpus21_windows crt_locale_time_windows k32_classification k32_classification_subset crt_closure crt_closure_argv crt_closure_exit crt_closure_cexit crt_closure_c_exit crt_closure__exit crt_closure__Exit crt_closure_quick_exit crt_closure_tables crt_closure_abort crt_closure_new_handler crt_closure_putenv_os msvcp140_untested` | 0 | `conformance.log` |
| `timeout 300s cargo xtask api-status --write` | 0 | `api-write.log` |
| `timeout 300s cargo xtask api-status --check` | 0 | `api-check.log` |
| `timeout 300s cargo xtask api-status --strict` | 0 | `api-strict.log` |
| `timeout 300s cargo fmt --all -- --check` | 0 | `fmt-host.log` |
| `timeout 300s cargo fmt --manifest-path guest-dlls/Cargo.toml --all -- --check` | 0 | `fmt-guest.log` |
| `timeout 30s git diff --check` | 0 | `diff-check.log` |
| `timeout 1800s cargo xtask ci --without-math-reference` | 0 | `ci.log` |

Results: CRT 147 tests and xtask 70 tests pass; all 18 selected existing
conformance cases pass three runs each. There is no new case after STOP.
Non-math CI exits 0. api-status --write leaves api/STATUS.md byte-identical
to HEAD, and --check/--strict both pass. All validation cargo invocations use
offline mode; no network fetch, dependency, Wine oracle capture or generated
file hand-edit. `preservation.log` confirms master/HEAD and all protected
tracked files are unchanged. The supplied capture remains byte-identical;
the generated table retains all 40 supplied data rows (only provenance
comment changes relative to the user's starting table).
Final post-record check: `timeout 30s git diff --check`, exit 0,
`target/m8b/wcsxfrm/diff-final.log`.

## D213. Locale probe adds CompareStringW pairs and a per-unit wcsxfrm sweep (M8b Task 18)

Recorded 2026-11-06 on the user's approval. D212 found that Windows' wcsxfrm
keys order five pairs differently from the existing CompareStringW comparator,
and give two pairs equal keys where that comparator is not equal. The cause is
not yet known: a defect in CompareStringW, or keys that do not follow the
comparator. The locale probe now records two things.

- `CMP i=<n> r=<n>`: CompareStringW under en-US (LCID 0x0409, flags 0) for the
  D212 pairs and related cases. r is 1 (less), 2 (equal) or 3 (greater).
- `WSX u=<hex> req=<n> ret=<n> key=[...]`: one wcsxfrm call per BMP code unit
  under English-US collation, with the required length and the key units.

Observation only. Neither CompareStringW nor wcsxfrm changes. The probe holds no
expected values. The result is not Windows evidence until the `locale-time-probe`
workflow runs and its artifact is read. The probe was cross-built with the
README's llvm-mingw command (-Werror, exit 0); its only static import is
KERNEL32.dll.

## D214. Windows English-US BMP collation and wcsxfrm keys (M8b Task 18)

Recorded 2026-11-06 on master at dc8a15c8e90fc682c58045325ca28bd5d43b81a4,
initially clean except the user's supplied tests/windows-observations/collation/.
No commit, push, branch, PR or stash. No new dependency or network fetch.

**Authority and integrity.** Windows Server 2025 build 26100, probe source
`dc8a15c`, unmodified `tests/windows-observations/collation/run-42263530257-probe-stdout.txt`,
SHA-256 `04235c5ac69434f847a5b9f9aa9686d2bc0c4a9662ebad6b17946221afbfcf68`.
All 14 CMP indices/results and 65536 sequential BMP WSX units verify; every
WSX req equals ret and printed key length. The single-unit 0061, 0041 and
0062 anchors match the exact six/seven/six units specified in the task.
All overlapping single-unit rows also match the prior 40-string capture,
`tests/windows-observations/xfrm/run-42259262682-probe-stdout.txt`, source
326310c, SHA-256
`6351b74ced19497f584e2a7bf3039d8e026aa7ebb788947e75b75dbb8dd6a864`.
All 40 sequential inputs/keys/required/ret agree with generated keys.tsv.
The raw BMP sweep, environment and source records are preserved. Wine is
never a runtime data source; no oracle/golden recording was needed.

**Item A — mechanism and correction.** Analysis compiles the unchanged D185
iterator to expose its actual element streams. It fails CMP 3,4,5,6,7 and
passes the other nine. Every sampled discrepancy is retained in
`target/m8b/collation/baseline.log` (20322/165535 discrepancies). The problem
is incompatible tables/tailorings, not a sign error or primary encoding:

| Input relation | DUCET elements (primary, secondary, tertiary) | Windows key evidence |
|---|---|---|
| underscore / exclamation / dollar | 020B / 0269 / 2149 primaries, all secondary 0020 and tertiary 0002 | non-ignorable primary pairs 0007,0044 / 0007,001C / 0007,0021: ! < $ < _ |
| sharp-s / ss | sharp-s has two 25C6 primaries, an extra primary-zero secondary 011E and tertiary 0004; ss has common secondary/tertiary | sharp-s and ss have identical keys, two 000E,0091 primary pairs, no secondary/tertiary distinction |
| AE ligature / AE | ligature adds primary-zero secondary 011E and tertiary 000A versus uppercase 0008 | identical two-element keys, primary 000E,0002 and 000E,0021; tertiary 0012,0012 |
| hiragana A / katakana A | same 47E4 primary, tertiary 000E / 0011: hiragana first | same 0022,0002 primary; kana section FF,02,FF,FF / FF,02,C4,FF,FF: katakana first |

The punctuation characters were not ignored or shifted out of the primary
level by D185: it simply had different assignments. Removing only DUCET's
extra ligature elements would still leave incompatible punctuation and kana
weights. Instead one general correction uses the complete observed Windows
BMP table and a shared compositional key iterator, without input-pair or
observed-string special cases. `cargo xtask collation-table [--check]` verifies
the pinned capture and generates `crates/crt/src/windows_collation_data.rs`
as a deduplicated pool plus inclusive equal-key runs; CI checks freshness.
D185's collation_data.rs and its offline Python generator stay unchanged.
The old DUCET generator was not an xtask command; the new command generates
only the new Windows table, and no generated file is hand-edited.

Kernelbase dispatches English-US (including the existing default LCIDs),
flags 0, to this comparator. Invariant locale and every nonzero flags value
keep the old adapter/DUCET path; unsupported locales still fail as before.
Host checks reproduce every original single-unit key and its required/ret,
then compare all 65535 adjacent ascending BMP pairs plus 100000 xorshift64
pairs (seed 0x21426100). Final result: **14/14 CMP; 0/165535 order/equality
mismatches**, including equal-key pairs. No unexplained exception or rule
hiding a mismatch is needed. This consistency result is against WSX keys;
it is not 65536 native CompareStringW observations. Direct native comparator
evidence is the 14 CMP rows only. Standalone ordering-final.log records each
CMP result and the final zero count; baseline.log retains every old mismatch.

**Item B — rule, implementation and limits.** Host analysis first composes
keys directly from the per-unit WSX observations, independently of runtime
source: **40/40** input keys, required and ret match. The rule is:
- Split each observed key into primary, secondary, tertiary, kana and special
  sections at the final four 0001 delimiters. Some expanded payloads contain
  embedded 0001/0000; preserve them. Rebuilding every single key verifies
  lossless partitioning; it does not establish all contextual semantics.
- Concatenate primary payloads (ordinary primaries are pairs of byte-valued
  units). Expansions are already present: sharp-s has two s elements and
  AE has A and E, including both uppercase tertiary weights.
- Restore missing common secondary/tertiary weights (0002) up to the primary
  pair count before concatenation; emit explicit weights and trim trailing
  commons across the whole string. For the observed combining accent,
  a primary-ignorable secondary adds to the preceding secondary:
  e's 0002 plus combining acute 000C equals precomposed e-acute's 000E.
  Thus cafe + acute and café get the same four-position secondary section.
- Emit kana payloads in their own section, then the fourth delimiter and
  trailing special payloads. The observed isolated hyphen is
  0001,0001,0001,0001,00FF,00FF,0082,0012. Retain the existing later-position-first
  special tie rule by subtracting preceding non-special units from FFFF.
  This positional encoding is an inference from the retained rule and the
  position-zero key; the 40-string capture contains no multi-special string.

`crt::windows_collation` is pure no_std streaming logic with bounded state,
no allocation, host APIs or unsafe. UCRT wcsxfrm uses it only when LC_COLLATE
is English-US (both accepted ANSI and UTF-8 variants); other locales retain
identity, including the existing C short-copy behavior. Selecting only
LC_CTYPE does not enable keys. No locale/flag expansion or wcscoll change.
Both API statuses stay partial. All single-unit keys are exact, including
private-use and lone-surrogate observations. Multi-unit behavior beyond the
40 strings remains unverified: contractions/normalization, contextual kana,
combined lower weights on extended/private-use primaries, mark accumulation,
supplementary pairs and special positions. The old flags=0 Thai/Hangul
DUCET equivalences are not claimed as Windows facts. No STOP condition is
met: the integrity, 14-pair, single-unit consistency and 40-string gates pass.

**Sizing default selected and recorded (D212).** NULL/count=0 returns required
length. Copy at most count units, return required length for exact/short
buffers too, and append NUL only when count > required. Exact/short native
returns and copies, terminator/guard writes, and invalid-parameter behavior
are unverified by these captures; host/guest sizing checks test the selected
default, not new Windows evidence. The observations establish req/ret and
the printed key units for NULL/0 and count=64, not those buffer effects.

**Tests and oracle audit.** Four new CRT tests cover all CMP pairs, every BMP
key (stronger than run-boundary samples), all 40 strings and required/ret,
exact/short/oversize sizing defaults with guards, and other-locale identity.
The generator test compares a fresh rendering and refuses broken indices,
missing sweep data and CMP corruption. New `k32_collation_windows` is
`oracle = no` (D49), cites runs 42263530257/42259262682 and checks all 14
comparisons and all 40 keys in ANSI/UTF-8 LC_COLLATE, locale-category isolation,
selected sizing defaults and preserved nonzero/invariant comparisons.

rg audit finds CompareStringW/wcsxfrm assertions in k32_nls_basics21,
k32_nls_basics21_windows, k32_collation21, k32_collation21_windows,
task21_native_windows and crt_corpus21. All those plus k32_nls21,
crt_corpus21_windows, crt_locale_time, crt_locale_time_windows,
msvcrt_locale_time and all four classification cases pass three times:
**16 cases, 48 successful executions**. No common golden contradicts these
observations or needs regeneration: crt_corpus21's identity calls run in C.
The old oracle=no k32_collation21_windows had two contradicted kana choices:
correct hiragana from CMP 7, and half-width/full-width from WSX FF75/30AA.
Its unobserved Thai/Hangul assumptions are now explicitly legacy nonzero-flag
regression checks (LOCALE_USE_CP_ACP), not manufactured native assertions.
The initial conformance run exited 1 on those four obsolete flags=0
assumptions; after that fixture correction all cases pass. No golden changed.

**Records and closure.** Task 18 is DONE under D209's documented-partial
policy, with no criterion unmet: this closes its outstanding key criterion;
D210 supplies DBCS lead bytes, and D209 retains DBCS conversion,
_wgetcwd exact-size, _TRUNCATE edges and native lconv fields as named partials.
The additional D214 uncertainties above are explicit; no claim of complete
NLS/CRT equivalence or whole-M8b completion. API test references/reasons are
updated without promotion. `cargo xtask api-status --write` ran and leaves
api/STATUS.md byte-identical to HEAD; --check and --strict pass.

**Validation.** All cargo commands use CARGO_NET_OFFLINE=true. Logs/scripts
are under target/m8b/collation/; command records are commands.jsonl. CRT:
151 passed; xtask: 71 passed. Non-math CI passes, including clippy, workspace
tests and the new generated-table freshness check. Known pre-existing full
math-reference CI timeout and Windows-target guest-clippy unused RaiseException
import failure are not fixed or rerun; the passing CI command excludes the
math reference and is not evidence that those commands pass.

| Command | Exit | Log (relative to target/m8b/collation/) |
|---|---:|---|
| `timeout 300s cargo fmt --all` | 0 | `fmt-write.log` |
| `timeout 300s cargo fmt --manifest-path guest-dlls/Cargo.toml --all` | 0 | `fmt-guest-write.log` |
| `timeout 900s cargo xtask guest-dlls` | 0 | `guest-dlls.log` |
| `timeout 900s cargo xtask guest-progs` | 0 | `guest-progs.log` |
| `timeout 1200s cargo xtask conformance --repeat 3 k32_collation_windows k32_nls21 k32_nls_basics21 k32_nls_basics21_windows k32_collation21 k32_collation21_windows task21_native_windows crt_corpus21 crt_corpus21_windows crt_locale_time crt_locale_time_windows msvcrt_locale_time k32_classification k32_classification_subset k32_classification_dbcs_windows k32_classification_ctype_windows` | 1 | `conformance-initial.log` |
| `timeout 300s cargo xtask collation-table` | 0 | `generate-final.log` |
| `timeout 300s python3 target/m8b/collation/analyze.py` | 0 | `analysis-final.log` |
| `timeout 300s cargo fmt --all` | 0 | `fmt-write-final.log` |
| `timeout 600s cargo test -p crt --lib` | 0 | `crt-tests.log` |
| `timeout 600s cargo test -p xtask` | 0 | `xtask-tests.log` |
| `timeout 900s cargo xtask guest-progs` | 0 | `guest-progs-final.log` |
| `timeout 300s python3 target/m8b/collation/final-analysis.py` | 0 | `ordering-final.log` |
| `timeout 300s cargo xtask check-guest-binaries` | 0 | `guest-binaries.log` |
| `timeout 300s cargo xtask check-guest-unsafe` | 0 | `guest-unsafe.log` |
| `timeout 300s cargo xtask api-status --write` | 0 | `api-write.log` |
| `timeout 300s cargo xtask api-status --check` | 0 | `api-check.log` |
| `timeout 1200s cargo xtask conformance --repeat 3 k32_collation_windows k32_nls21 k32_nls_basics21 k32_nls_basics21_windows k32_collation21 k32_collation21_windows task21_native_windows crt_corpus21 crt_corpus21_windows crt_locale_time crt_locale_time_windows msvcrt_locale_time k32_classification k32_classification_subset k32_classification_dbcs_windows k32_classification_ctype_windows` | 0 | `conformance.log` |
| `timeout 300s cargo xtask collation-table --check` | 0 | `collation-check.log` |
| `timeout 300s cargo fmt --all -- --check` | 0 | `fmt-host.log` |
| `timeout 300s cargo fmt --manifest-path guest-dlls/Cargo.toml --all -- --check` | 0 | `fmt-guest.log` |
| `timeout 30s git diff --check` | 0 | `diff-check.log` |
| `timeout 300s cargo xtask api-status --strict` | 0 | `api-strict.log` |
| `timeout 1800s cargo xtask ci --without-math-reference` | 0 | `ci.log` |

Preservation audit: goldens, probes, workflows, math sources/tests,
api/scope.txt, corpus manifest/tags and existing generated reference/API-set,
classification, DUCET and xfrm tables remain unchanged. Branch and HEAD are
unchanged. The supplied observation directory is retained unmodified except
for the added provenance README. Final record/whitespace and preservation
checks are logged in diff-check-final.log and preservation.log below.

Final record checks: `timeout 30s python3 target/m8b/collation/preserve.py`,
exit 0 (`target/m8b/collation/preservation.log`), and
`timeout 30s git diff --check`, exit 0
(`target/m8b/collation/diff-check-final.log`). The preservation check also
checks trailing whitespace in new files, which git diff does not include.

## D215. M8b closeout and M9 handoff

Recorded 2026-11-07 after Task 24's closeout audit. Tasks 18, 19 and 21 are
closed under D209's documented-partial policy, with remaining gaps and
milestone ownership recorded in D211 and D214. Task 22's release-candidate
validation and Task 23's clean two-engine comparison are complete. The Task 23
measurement is commit `82b2e65942f2b94d2fff46d2bdfe5574e817b24b`; the installed
CachyOS znver4 Wine 11.21-1.1 reference is not pinned, as recorded with hashes
and host conditions in its run metadata. Startup-entry and trivial NT-query
medians beat that reference.

For Task 24 validation, `IMPLEMENTED` is 8. Default conformance passed all
selected cases, including M8; explicit corpus mode passed all 9 eligible
programs and reported 7 `needs=M9` and 3 `needs=M11` exclusions. The full
math-reference release run is recorded in Task 22 (28 passed, 1 ignored).
`cargo xtask ci --without-math-reference` passed after activation, including
strict API status and generated-table checks. A redundant default debug `ci`
run reached `analytic_complex_mathematical_acceptance` without completing and
was stopped; no passing result is claimed for that run. No math/runtime/guest
implementation changed after the measured checkpoint; only milestone
selection, its selector test, and documentation changed.

M8 is complete and M9 is next. The first M9 task is to establish the user32
window and message-loop foundation over SDL3, beginning with the window-class,
`CreateWindowEx`, per-thread queue, `PeekMessage`/`GetMessage`/`DispatchMessage`
and window-procedure path, plus a focused SDL-free Win32 conformance fixture.
This decision does not start M9 implementation.

## D216. M9 host baseline: Linux 7.3 or newer on x86-64 (M9 Task 01)

Recorded 2026-11-07 from the user's M9 plan (`docs/m9-implementation-tasks.md`
§1). It replaces the host minimum of D2 (kernel 5.11) for M9 and later. D2
stays as history. The user's instruction removes any requirement to preserve
older host platforms, so there is no older-kernel fallback.

- Required: Linux 7.3 or newer, x86-64, with the facilities that the
  capability list in `docs/m9-validation-matrix.md` §3 marks as required, enabled
  and permitted. An administrator-disabled required facility is an unsupported
  host profile, reported with a precise diagnostic.
- The exact reference kernel is pinned in M9 Task 02 from a stable upstream
  release, never a release candidate. The plan's inspected release page lists
  7.3.3 (2026-11-06); Task 02 rechecks it. The host observed by this task runs
  7.3.1-1-cachyos.
- The minimum is not raised silently when upstream publishes a newer version.

Rules out: keeping 5.11-era compatibility paths for M9 features, and treating
an older kernel as a degraded but supported profile.

## D217. Wayland is the only M9 video backend (SDL3)

Recorded 2026-11-07 from the user's M9 plan (§1, §4).

- SDL3 is built with Wayland and without X11. Production windows are native
  Wayland surfaces. The pinned SDL3 version and its full revision are fixed in
  Task 02.
- No X11, XWayland, SDL2 or old-kernel fallback is built or accepted.
- Mock and dummy video drivers are test doubles, selected only by explicit test
  configuration, never as automatic fallback.
- A missing mandatory facility gets a capability diagnostic, not emulation.

Rules out: an XWayland window as evidence of a passing GUI profile (Task 04
states this explicitly).

## D218. io_uring and Linux descriptors are required M9 building blocks

Recorded 2026-11-07 from the user's M9 plan (§1, §4).

- Production asynchronous I/O uses one bounded io_uring reactor per application
  process, on a dedicated host thread. io_uring is required. If it is absent or
  disabled, the host profile is unsupported; there is no epoll fallback. This
  supersedes the "retain an epoll fallback" sentence of plan M9.
- The required building blocks are pidfd (with clone3 `CLONE_PIDFD`), timerfd,
  eventfd and inotify. Optional features get separate flags: `futex_waitv` only
  for a demonstrated internal notification need (Task 44), `/dev/ntsync` only as
  a differential-test reference (D219), and SQPOLL, IOPOLL, registered buffers
  and provided-buffer rings are never enabled by default (Tasks 10 and 44).
- Probes check working operations and the sysctl or permission state, not just
  the kernel version (Task 02).

Rules out: a second dispatcher on SDL's Wayland event queue, one host thread per
outstanding file read, and exposing SQE/CQE addresses to guests.

## D219. The userspace synchronization engine stays the production backend

Recorded 2026-11-07. Reaffirms D69 for M9 on the user's direction: the
user confirmed the earlier ntsync evaluation found the userspace engine faster,
and the M9 plan does not reopen that comparison.

- `crates/nt-layer/src/sync.rs` `Engine` remains production. Its atomic
  wait-any/wait-all semantics, fast paths and existing tests are kept (Task 06).
- `/dev/ntsync` is an optional differential-test reference. Production works
  without it, and an absent device is reported accurately.
- Cross-process sharing for inherited objects extends this engine with shared
  state (Task 13). It does not switch backends or proxy NT waits through
  another process.

Rules out: replacing the engine with ntsync, and per-process engine copies
standing in for shared objects.

## D220. Main-thread architecture for SDL and guest threads

Recorded 2026-11-07 from the user's M9 plan (§4).

- The original host main thread owns SDL video initialization and event pumping.
- The initial guest Windows thread runs on a registered runtime host worker. Its
  TEB/GS, loader, exit and status behaviour stays as before (Task 03).
- Guest requests reach SDL through `SDL_RunOnMainThread` or a reviewed command
  queue. The main thread never blocks on a guest that is itself waiting for SDL.
- A console-only run needs neither a Wayland connection nor an audio device, and
  SDL is initialized on demand when a program first creates a window or audio
  object.

Rules out: running guest code on an SDL callback's native stack, and calling
guest pointers through a host SysV function-pointer cast.

## D221. FAudio is a native library behind an original XAudio2 PE facade

Recorded 2026-11-07 from the user's M9 plan (§4). This amends the earlier
roadmap wording (`docs/plan.md` §3.1, "loaded as the PE DLLs they already are
where possible") for FAudio only.

- FAudio is used unmodified as a host-native C library, pinned with its exact
  revision and licence (zlib). Its C API is not an interchangeable Windows
  XAudio2 PE DLL.
- The guest-facing `xaudio2_9.dll` is an original PE facade written for this
  project. It provides the COM vtables and callback adaptation (Task 34).
- FAudio's upstream README requires SDL 3.2.0 or newer. The compatible SDL
  revision is locked in Task 02.

Rules out: loading FAudio as a drop-in PE XAudio2 implementation.

## D222. Kernel candidate policy

Recorded 2026-11-07 from the user's M9 plan (§1).

- Candidate kernels are stable upstream releases. Release candidates are not
  tracked as a host baseline.
- The reference kernel is pinned in Task 02 with its release page and date.
- A change of the minimum, the required facilities or the reference kernel needs
  a new D entry.

## D223. Namespace boundary: parent and descendant processes

Recorded 2026-11-07 from the user's M9 plan (§4).

- Each Windows application process has its own NT dispatch. There is no broker,
  wineserver or retired runtime child split; `CreateProcess` starts another
  application runtime in the same prefix.
- Objects are shared between a process and its descendants (inherited handles
  and named lookup within that tree) only once Task 13 implements the shared
  state. Until then that sharing is not claimed.
- Independent root launches remain separate live NT object namespaces. Parent or
  child tests do not show cross-root named-object interoperability.
- Persistent registry and file-sharing metadata coordinate across all processes
  in a prefix.

Rules out: claiming named-object interoperability between independent roots
without a separately reviewed decision that widens the namespace.

## D224. M9 ownership ledger, bounded scope and tier additions

Recorded 2026-11-07 (M9 Task 01).

- The ownership ledger is `docs/m9-api-scope.tsv`. It is generated from
  `docs/m9-scope-rules.tsv` (ordered first-match ownership rules) by
  `docs/m9-ledger.awk`, a plain-text generator. It is not an xtask command and
  adds no dependency. It covers 19,357 rows: the coverage model's core and later
  reference rows, the `noref` implementation DLLs (kernelbase, msvcp140,
  vcruntime140_1) and 12 private bridges. It has no unowned rows.
- `api/scope.txt` gains seven `tier later` lines (winmm, mmdevapi, xaudio2_9,
  xinput1_4, dinput8, imm32, shcore) and their whole-DLL `later` entries. No
  existing target changes. `api/STATUS.md` is regenerated with 497 new later
  rows, all `missing`. Targets for M9 bounded scope stay as recorded until Task 47.
- The M9-target rows are 372: 290 core reference rows, 64 bcrypt rows (D195), and
  18 kernelbase rows. These are the rows the coverage model assigns M9, plus the
  kernelbase implementation rows of the same plan rules.
- M9-bounded rows (1,081) are the proposed M9 scope for the listed task families.
  They are proposals: a later target still means unscheduled, so they are not M9
  completion until the user confirms them and Task 47 reconciles scope and status.
- Reopened `wontfix` rows (12) that M9 needs: `QueueUserAPC`, `NtQueueApcThread`,
  `NtQueueApcThreadEx`, `ZwQueueApcThread`, `NtAlertThread`, `NtAlertResumeThread`,
  `NtTestAlert` (Task 07, alertable waits and APCs, from plan M9 "what games
  need"); `CancelSynchronousIo` (two rows, Task 11); and `OpenConsoleW` and
  `GetConsoleInputWaitHandle` (Task 40, console extensions D181 assigns to M9).
  Each reopened row needs the user's confirmation before its target changes.
- Explicitly post-M9 (17,604 rows): every other tracked row, including the msvcrt
  breadth, most of ws2_32, version.dll, the later-tier VDM, WOW and MCI/MIDI/mixer
  families, shell string helpers, and the NLS language-group enumeration. Other
  DLLs with no tier line (comctl32, comdlg32, uxtheme, dwmapi, gdiplus, opengl32
  and similar) are untracked and not M9 obligations until a later decision adds
  a tier line.
- D181 and D195 are preserved. D181's M9 groups P1, P2 and P6 are owned by
  Tasks 40, 41 and 42 in the ledger; D195's 64 bcrypt rows are owned by Tasks 35
  to 39.
- `IMPLEMENTED` stays 8. No row is promoted by this decision.

## D225. Pinned native dependencies and the SDL build path (M9 Task 02)

Recorded 2026-11-07 from the M9 plan (§2, Task 02). The pins, hashes, licences
and the rejected paths are in `docs/dependencies.md`; this entry records the
choices.

- SDL3 is pinned to 3.4.20, the newest stable release. It is built from the
  upstream archive (`release-3.4.20`, hash-checked by `cargo xtask fetch-tools`)
  with CMake 4.4.5 and explicit options: static library, X11 off, Wayland on,
  PipeWire on and loaded at runtime, and no other audio or video driver. The
  `sdl3-src` crate is the same tree (verified file for file) and is recorded as
  the equivalent source.
- SDL is used through the `sdl3-sys` 0.7.3 bindings (D227), linked to this pinned
  build through `pkg-config` (`use-pkg-config`, `link-static`). The build itself
  is not done by `sdl3-sys`: its build-from-source feature has no switch for
  X11, so D217 is enforced by the explicit CMake options in
  `cargo xtask sdl-build`. The first draft of this entry rejected the bindings
  as well; that was wrong, and the user directed the change.
- FAudio 26.11 (D221) is fetched and verified now and is built against the
  pinned SDL in the XAudio2 step (Task 34). Its build options follow its own
  defaults except `BUILD_SHARED_LIBS=OFF` and `BUILD_TESTS=OFF`.
- CMake 4.4.5 is a pinned tool, downloaded and checked against the upstream
  SHA-256 manifest. The build never uses an unpinned `cmake` from `PATH`.
- Cryptography for Tasks 36–38 is the RustCrypto family (MIT or Apache-2.0,
  BSD-3-Clause for the curve crates), pinned at the highest stable version of
  each crate. The entries join `Cargo.lock` with their first consumer.
- The toolchain pin (1.97.0) and llvm-mingw (20261006) are not changed here.
  Newer releases exist (1.99.1 and 20261104). Each bump needs its own task,
  because a toolchain change touches the whole workspace and a llvm-mingw change
  revalidates the guest DLLs.
- The external crates are the ones listed in D227. Native libraries have
  bindings only where a maintained crate exists: SDL3 (`sdl3-sys`) yes, FAudio no
  (none on crates.io; Task 34 declares its small API or generates it from the
  pinned header).

Rules out: a build that fetches anything without a pinned hash, an unpinned
CMake, and an SDL build that accepts an X11 driver.

## D226. Host capability probes and the doctor report (M9 Task 02)

Recorded 2026-11-07 (M9 Task 02, D216–D218).

- `crates/sys` gains audited probes (`uring`, `process`, `timer`, `notify`,
  `fd`, `kernel`, and `sdl`; `sdl` is always built, see D228). They use the bindings of
  D227 (`io-uring`, `rustix`, `libc`, `sdl3-sys`), so layouts are the crates'
  own types, and descriptors are owned (`OwnedFd`) and close-on-exec. Each probe
  creates its object, reads what it needs, and drops it. The io_uring probe maps
  its ring and releases it at once, and submits no request.
- The descriptor-hygiene checks are one sequential integration test
  (`crates/sys/tests/descriptor_probes.rs`). The open-descriptor count is
  process-wide, so those checks cannot share a binary with parallel tests.
- `crates/platform` (new, safe, no unsafe code) holds the classification.
  Every check names its layer (kernel ABI, device access, compositor, backend,
  library version), so a report never presents a feature as passed when it was
  not run. A profile is supported only when all its checks are available.
  Profiles: `linux-core` (D216, D218), `console` (no display, D220),
  `gui-wayland` (D217), `audio-pipewire` (D217).
- `minwine doctor [--json] [--probe-display] [--probe-audio]` prints the report
  (schema `minwine-doctor/1`). Display and audio are initialised only when
  requested. Exit status 0 means the linux-core profile is supported.
- `cargo xtask m9-host-check` builds `minwine`, writes the JSON to
  `target/m9/task-02/host-check.json`, prints the text report, and fails when
  linux-core is not supported.
- The probe calls never change the host: no module is loaded and no sysctl is
  written. A sysctl value is reported as evidence (`kernel.io_uring_disabled`).
- `cargo xtask check-platform-deps`: the platform crate must not reach the
  runtime, NT, loader, PE, guest or CLI crates. `sys` is a leaf for this check.
- The JSON is written by hand (no serialisation dependency, D10).

Rules out: a report that treats an unrun SDL check as available, and a probe
that changes host configuration or initialises a display without a request.

## D227. Library bindings: use the maintained crates where they exist (M9 Task 02)

Recorded 2026-11-07 on the user's direction ("use sdl3-sys, and similar bindings
for all the others if available").

| Facility | Binding | Pin | Licence | Used by |
|---|---|---|---|---|
| SDL3 | `sdl3-sys` (pre-generated bindings, no bindgen or libclang at build time) | `=0.7.3` (SDL 3.4.20), features `use-pkg-config`, `link-static`, default features off | Zlib | `sys::sdl` (always linked, D228): version, hints, video and audio driver probes |
| io_uring | `io-uring` | `=0.7.15` | MIT OR Apache-2.0 | `sys::uring`: ring setup and `IORING_REGISTER_PROBE` |
| pidfd, timerfd, eventfd, inotify, memfd, socketpair | `rustix` (linux_raw backend) | `=1.1.6`, features `std`, `event`, `fs`, `net`, `process`, `time` | Apache-2.0 WITH LLVM-exception OR Apache-2.0 OR MIT | `sys::{process,timer,notify,fd}`; errors converted to `io::Error` |
| clone3, futex_waitv | `libc` (raw syscall; no `rustix` wrapper) | `=0.2.191` | MIT OR Apache-2.0 | `sys::process::clone3_present`, `sys::kernel::futex_waitv_present` |
| FAudio | none on crates.io | — | — | Task 34 |
| Cryptography | RustCrypto (D225, `docs/dependencies.md` §2) | pinned in §2 | MIT or Apache-2.0 | Tasks 36–38 |
| Build tool | CMake 4.4.5 from the pinned archive (D225), driven by `xtask` | — | BSD-3-Clause | `cargo xtask sdl-build` |
| Hashing and downloads in `xtask` | `sha256sum`, `curl`, `tar` (system tools) | — | — | `cargo xtask fetch-tools` |

Notes:
- The workspace resolves the pins in `[workspace.dependencies]`. `sdl3-sys` is a
  required dependency of `sys` (D228); the SDL build is not a cargo feature.
  Building the workspace therefore needs the pinned SDL installed by
  `cargo xtask sdl-build`. Without it the link fails at `-lSDL3`, which is
  intended: the system SDL3 (`/usr/lib64/libSDL3.so`, 3.4.18) has no static
  library, so it cannot be picked up silently.
- `.cargo/config.toml` sets `PKG_CONFIG_LIBDIR` to `target/deps/sdl3-3.4.20/lib/pkgconfig`.
  `PKG_CONFIG_LIBDIR` replaces the default search path; `PKG_CONFIG_PATH` would
  still reach the system package.
- Using the bindings lowers the unsafe surface of `sys`: the ring, the
  descriptors and the pidfd are `io-uring`/`rustix` types with owned descriptors.
  What remains unsafe in `sys`: the two raw syscalls (`clone3`, `futex_waitv`),
  and the SDL calls in `sys::sdl`.
- `xtask` keeps `sha256sum`, `curl` and `tar` (D10: no new crates in `xtask`).
  Replacing `sha256sum` with `sha2` would need an amendment to D10.

## D228. SDL3 is always built and linked, not a cargo feature (M9 Task 02)

Recorded 2026-11-07 on the user's direction ("now sdl builds but it should not
be a feature").

- `sdl3-sys` (D227, pinned SDL 3.4.20 through `PKG_CONFIG_LIBDIR`, D225) is a
  plain dependency of `sys`. `sys::sdl` is always compiled. The `sdl` cargo
  features of `sys`, `platform` and `cli` are removed, and `cargo xtask
  m9-host-check` no longer takes `--sdl`.
- Reason: Wayland through SDL3 is the production video path and PipeWire through
  SDL3 the production audio path (plan §1, §4; D217). A build without SDL is not
  a supported runtime, so a feature that switches SDL off would only hide a
  missing dependency. The development host and CI need the pinned SDL installed
  (`cargo xtask sdl-build`, `docs/dependencies.md` §5) before any build.
- `platform` reports the linked SDL version and pin unconditionally. The
  `SdlFacts::NotBuilt` state and the report's `sdl.built` and `sdl.reason`
  fields are removed. The driver probes still run only when requested
  (`--probe-display`, `--probe-audio`), so a console profile never initialises
  video or audio.
- Headless SDL drivers remain explicit test configuration (plan §4, D217). They
  are never a silent fallback.
- CI: the `host` and `guest` jobs of `.github/workflows/ci.yml` install the SDL
  build packages and run `cargo xtask sdl-build` before any cargo command that
  links `sys`. The `cxx-fixtures` workflow builds only guest programs and is
  unchanged. The SDL build is not cached yet; a cache keyed on the pin is a later
  optimisation.

Rules out: an optional `sdl` feature, a default build that compiles without SDL
(which would make the GUI profile untestable on a build that cannot open a
window), and the `NotBuilt` report state.

## D229. Task 02 probe coverage and the R11 disposition (M9 Task 02)

Recorded 2026-11-08, with the user's direction to finish Task 02.

- Every R1–R11 row of `docs/m9-validation-matrix.md` §3.2 now has a probe, a
  report check and a test (matrix §3.2a). Probes that only created an object now
  also use it: eventfd signals and reads back, memfd gets a seal, inotify reports
  a `MOVED_TO` event in a private temporary directory, and timerfd arms a 1 ms
  timer and reads the expiration. The `clone3` probe starts a child with
  `CLONE_PIDFD` and waits for it through `waitid(P_PIDFD)`; the child calls
  `_exit` straight after the system call, so no Rust code runs in the copy.
  `SCM_RIGHTS` is probed by passing a memfd and comparing device and inode.
- `openat2` is not required and is not probed. No code uses it: the namespace is
  ordinary `openat` on cached directory fds (D96, D97, plan §4.4). If a later task
  needs it, that task adds the probe and a check.
- `MAP_FIXED_NOREPLACE` is probed, because the VA manager depends on it
  (`crates/runtime/src/vm.rs`, `crates/sys/src/mm.rs`). A kernel that ignores
  unknown flags would silently replace mappings, so the probe requires `EEXIST`.
- R10 is a test (`crates/sys/tests/cloexec_probes.rs`), not a runtime check.
- The probes are unchanged for every other host profile: none of the new probes
  initialises SDL or needs a display, and each closes what it opens.
- New check ids in `minwine doctor`: `pidfd.clone3_child`, `socketpair.scm_rights`,
  `mmap.fixed_noreplace`. `timerfd.create` now covers arm and read, and
  `eventfd.create`, `inotify.create` and `memfd.seal` now cover the operations
  above. All of them are required in `linux-core`.
- FAudio 26.11 is built by `cargo xtask faudio-build` after `sdl-build`, static
  against the pinned SDL3 (D225, `docs/dependencies.md` §5).

Rules out: a probe that only creates an object and then claims the operation
works, and treating an absent `openat2` as a Task 02 failure.

## D230. Explicit Win64 callback frames and untagged RAX (M9 Task 03)

Recorded 2026-11-08 before implementation. The bridge accepts an owned,
explicit frame of 0–16 eight-byte argument slots (four register slots, up to
12 declared stack slots). Scalar FP arguments in positions 0–3 also populate
XMM0–3; vararg duplication uses the same bits in general registers. Larger
aggregates use caller-owned guest storage and an explicit pointer, including
hidden result/this arguments for COM. Vectorcall and FP/aggregate return
adaptation belong to the consumer that needs them; this bridge returns integer
or pointer RAX. Invalid argument counts fail rather than truncating.

Normal RAX is an untagged u64. A separate SysV return word carries Returned,
process-exit or thread-exit kind. Only explicitly narrow consumers (DLL BOOL,
thread DWORD, NTSTATUS) truncate to u32. The existing gate status encoding
remains 32-bit plus private exit tags; tags never share a callback value.
Nested calls retain the existing guest-stack switch, host-stack reserve,
MAX_NESTING, gate preservation of RSI/RDI/XMM6–15, GS and guest SEH path.
Exceptions cannot unwind Rust frames; nested terminal outcomes propagate.

Authority: [Microsoft x64 ABI](https://learn.microsoft.com/en-us/cpp/build/x64-calling-convention)
and the pinned SDL 3.4.20 headers. No Wine implementation is used.

## D231. Original-main platform owner and bounded private commands (M9 Task 03)

Recorded 2026-11-08 before implementation. Live inspection corrects the task's
starting assumption: run_prepared already creates a registered guest-main
worker. Preserve that setup, main guest TID, TEB/GS, DLL/TLS and full terminal
status. Replace the original host main's ProcessEnd wait with a platform owner
loop. Console startup sleeps on a condvar with no SDL initialization. Requests,
terminal completion and shutdown wake it. Once video is active, bounded waits
pump SDL on that same original thread. No guest code runs there.

A safe platform service owns a bounded command queue. Requests and completions
carry monotonic IDs plus a service generation, bounded owned bytes and explicit
errors. A dropped/timed-out waiter owns no memory retained by SDL. Only sys
calls SDL and owns its non-Send owner token. Video explicitly selects Wayland;
no dummy/X11 fallback. Test backends are injected and labeled mocks.

Append private Local call numbers after the existing table, never export a new
Windows API. The version-1 envelope has exact lengths, checked arithmetic and
bounded payload. Task 03 supplies initialization/identity operations, not window,
message, input or audio semantics. Guest common provides the private gate helper;
ntdll does not export private names. ABI details live in docs/abi.md.

## D232. Callback registration, lock order and shutdown (M9 Task 03)

Recorded 2026-11-08 before implementation. Callback contexts bind an entry,
module lease, Windows thread identity and registration generation. Invoke only
on the attached registered guest thread through its GuestCaller. Detach rejects
future calls; active invocations retain their module. A native SDL/audio callback
may enqueue owned work only. APC scheduling/alertability is Task 07; window
owner queues Task 04; audio worker creation and COM adapters Tasks 21/34.

Queue/registration mutexes protect only state transitions: release them before
SDL, guest calls or waiting. Never hold NT, VM, module-table or service locks
across a platform round trip. Existing reentrant loader serialization for DLL
notifications is preserved (D73); consumers register callbacks outside it.
Shutdown: Running -> Stopping (reject new work, cancel queued completions and
wake all waiters) -> WorkersDetached (invalidate callback admission, park guest
workers using existing D72/D95 semantics) -> ObjectsDestroyed (SDL owner quits
its subsystems) -> Stopped (release service). Blocked native I/O workers remain
parked/logically detached until one-run process exit as in D95; never join an
indefinitely blocked guest. Native quit events are input for later window policy,
not implicit ExitProcess. Test canceled waiters, stale generations, saturation,
timeout and simultaneous pending work/process termination.

### D232 implementation refinement: registration module lifetime

Before callback registration implementation: Task 03 registrations pin their
containing loaded PE module for the process lifetime using the existing loader
pin operation. Context detach immediately revokes invocation; it does not unpin
code that may still be referenced by queued callbacks. This is an explicit
conservative lifetime contract for the private bridge, not a change to public
FreeLibrary or an implementation of COM unload accounting. Tasks 04/07/34 must
retain that contract or introduce separately tested reference retirement before
allowing unloadable registrations. Register only an entry within the named
loaded image; unmapped/JIT callbacks need a later explicit owned-code lease.

### D230 validation refinements

The pre-existing lookup test's first unknown number moves from 81 to 83,
with positive assertions for both appended calls and unchanged retired-slot
checks. This follows append-only numbering, not a Windows behavior change.
The existing D79 host exception boundary remains: handled nested SEH resumes
inside the callback; an unhandled callback exception ends the process with its
full code. Neither Rust unwinding nor guest longjmp crosses a host frame.

### D231 generated report update required by the appended private calls

The first non-math CI run passed tests and strict API validation, then failed
STATUS.md freshness because its generated gateway table ends at 80. Task 03
instruction 2 appends 81–82; the common definition of done requires regenerated
reports as needed. Therefore regenerate api/STATUS.md with api-status --write.
Only its two private gateway rows may change: no API implementation status,
scope, reference data or export is promoted or hand-edited.

### D232 registration versus unload

Registration must serialize its loaded-range check and pin with the existing
reentrant loader lock, then take the module-table lock (loader -> modules).
Release both before invocation or platform waits. Otherwise a registration
could pin between release()'s unload plan and finish_unload()'s unmap. This is
part of the code-lifetime contract, not permission to hold the loader lock
across ordinary callbacks.

### D231 decoder-validation lockfile

The decoder fuzz workspace has its own lockfile. Running its required campaign
materializes the already selected D227 sys dependencies there (SDL3, rustix,
io-uring and their transitive dependencies); it introduces no new provider or
version choice. Retain the generated fuzz/Cargo.lock so the tested decoder
build is reproducible with --locked as well.

## D233. Original PE user32 and Task 04 export boundary

Recorded 2026-11-08 before implementation. user32.dll is a no_std guest DLL
at preferred base `0x3FF8_0800_0000`, relocatable under the existing build
contract. It uses guest-common's private gate and imports no SDL/native DLL.
Append private Local call 83, MinwineWindow, for validated window operations;
keep 81/82 unchanged. Only Task 04-owned Unicode class/window/message exports
needed for this slice are added. API status stays partial with named tests;
all other user32 targets and missing rows remain unchanged. ANSI, controls,
sent/modal messages, GDI, focus/clipboard and keyboard/text remain Tasks 23–27.

## D234. Process-owned generation identities and callback lifetime

Recorded 2026-11-08 before implementation. A process-owned nt-layer Windows
state allocates HWNDs from generation-stamped slots, in a namespace distinct
from NT handles. Classes use 16-bit atoms with slot/generation fields; exhausted
generations retire rather than wrap. Names plus hInstance identify classes;
live/creating windows prevent unregister. Windows bind the current Windows
thread/process; mutating owner operations reject foreign threads. Class WndProc
addresses are validated/pinned through D232. Invocation uses the registered
current-thread callback adapter and D230 full-width RAX. No state/loader/service
lock spans callbacks or native round trips. CREATESTRUCTW is caller-owned guest
storage live for the synchronous create; all reads use GuestMemory.

## D235. Thread queues and synchronous lifetime transactions

Recorded 2026-11-08 before implementation. nt-layer owns one lazy queue per
Windows TID within the process, including HWND-less posts and a coalesced quit
code. Peek supports remove/no-remove, HWND/thread-only and inclusive message
filters; quit bypasses filters after ordinary matching messages. Get returns
positive/zero/-1 and blocks with bounded platform polling while waiting for
native close/expose/configure events. Unified NT queue waits/sent envelopes
remain Tasks 06/23. Create reserves class/window state, creates an SDL object,
then calls WM_NCCREATE and WM_CREATE synchronously on the Windows owner.
Rejection or a reentrant destroy rolls back; successful destroy sends WM_DESTROY
then WM_NCDESTROY before releasing native/state resources. WM_CLOSE's default
handler destroys only that window and never exits the process or posts quit.
The application chooses PostQuitMessage. Reentrant callbacks see coherent
creating/destroying state and no mutex is held across them.

Authority: Microsoft [WM_CREATE](https://learn.microsoft.com/en-us/windows/win32/winmsg/wm-create),
[WM_NCCREATE](https://learn.microsoft.com/en-us/windows/win32/winmsg/wm-nccreate),
[GetMessageW](https://learn.microsoft.com/en-us/windows/win32/api/winuser/nf-winuser-getmessagew),
and [PostQuitMessage](https://learn.microsoft.com/en-us/windows/win32/api/winuser/nf-winuser-postquitmessage).
Native Windows capture is required separately; documentation is not capture.

## D236. SDL-only initial presentation on the original main thread

Recorded 2026-11-08 before implementation. Extend the Task 03 owner with typed
create/show/destroy/poll operations. sys alone owns SDL_Window pointers, keyed
by opaque nt-layer IDs; those pointers never cross the bridge. Force/verify
SDL's wayland driver. Create hidden SDL windows; showing obtains the SDL window
surface, fills a real clear buffer and calls SDL_UpdateWindowSurface. Reacquire
and present on SDL expose/pixel-size events. SDL_PollEvent is the only event
consumer; route close requests and size changes as owned IDs and scalar data.
No minwine wl_* or xdg_* calls, bindings or second display connection. The
pinned SDL includes its software surface path; if it fails, return failure and
record the missing visible-window evidence, with no alternate backend.

Authority: pinned SDL 3.4.20 headers, [SDL_UpdateWindowSurface](https://wiki.libsdl.org/SDL3/SDL_UpdateWindowSurface),
and [SDL Wayland notes](https://wiki.libsdl.org/SDL3/README-wayland).

## D237. Enable SDL's GLES presentation dependency for its Wayland surface API

Recorded 2026-11-08 before changing the build. The first actual Task 04 run
(`target/m9/task-04/window-initial.log`, exit 0 for semantic assertions only)
created an xdg role and received configure, but SDL_GetWindowSurface failed
with "Window framebuffer support not available" and no buffer attached. The
Task 02 build disabled every renderer usable by SDL's Wayland surface path.
The pinned SDL_video.c implements that API through an internal texture renderer
when the video driver has no direct framebuffer. Enable SDL_OPENGLES=ON
(desktop OpenGL/Vulkan/X11 stay OFF), and select its `opengles2` framebuffer
renderer. minwine continues calling only SDL_GetWindowSurface/Fill/Update;
SDL owns EGL, buffers, surface roles and Wayland dispatch. This is SDL's native
Wayland presentation path, with no new display backend, raw protocol code,
guest GL API or M10 graphics claim. CI needs EGL/GLES development headers;
runtime needs the working host EGL/GLES driver. The first successful show must
present or fail visibly; construction/guest assertion success never proves mapping.

Source: pinned SDL 3.4.20 `src/video/SDL_video.c`,
https://raw.githubusercontent.com/libsdl-org/SDL/release-3.4.20/src/video/SDL_video.c
(SDL_CreateWindowFramebuffer/SDL_CreateWindowTexture). D236's assumption that
the original pinned configuration could present a software surface was disproved.

## D238. Test compositor and bcrypt library choices (user decisions, M9 planning)

Recorded 2026-11-08 on the user's direction.

- The nested Wayland compositor for the M9 test profiles (`nested-wayland`, Tasks
  05, 45 and 48) is cosmic-comp, the compositor the development host already
  runs. Its nested (windowed) operation is not yet verified here: `cosmic-comp
  --help` lists no nested option, and the binary includes smithay's winit backend.
  The first run that uses it must be on a spare VT or session, never on the
  user's ordinary desktop (plan Task 05, item 2).
- The bcrypt primitives (Tasks 36–38) use the RustCrypto family, as selected in
  `docs/dependencies.md` §2. Its crates join `Cargo.lock` in Tasks 36–38, as §2
  already says.
- Tasks 11 and 12 keep their text: io_uring is reached through Task 10 and needs
  no separate naming.
