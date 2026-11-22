# M9 implementation tasks: native Wayland through SDL3 and modern Linux

Planning snapshot: **2026-11-07**, branch `master`, starting commit
`0ca4a1f31314d4d3f35c42cf7b4908062cc0b925`, clean worktree before this file.
This is an execution plan, not evidence of implemented M9 behavior. Every task
starts `[TODO]`. Writing this file changes no runtime, API status or milestone.

## 1. Objective and governing decisions

Complete **M9: windowing, input, audio and the Win32 breadth around them** in
[plan.md](plan.md), including its existing deferred API obligations. Produce a
native Wayland desktop runtime using SDL3, asynchronous Linux I/O, correct
application child processes, and externally verified desktop/audio behavior.
The first implementation slice is the window/class/message-loop foundation
required by [D215](decisions/D215-m8b-closeout-and-m9-handoff.md).

The user's instruction removes any requirement to preserve old host platforms
or earlier internal designs. This plan therefore selects a fresh host baseline:

- Linux **7.3 or newer**, x86-64, with the required facilities below enabled.
  The inspected upstream release page lists stable **7.3.3**, dated 2026-11-06;
  recheck and pin the exact reference kernel in Task 02. Do not track release
  candidates or silently raise the minimum whenever upstream releases a version.
- SDL3 **3.4.20** is the inspected stable release candidate for the dependency
  pin. Resolve its full commit and archive hash in Task 02; a moving `latest`
  URL is not a build input. Newer SDL APIs require evidence that the pinned
  headers/library contain them. [Kernel releases](https://www.kernel.org/),
  [SDL release](https://github.com/libsdl-org/SDL/releases/tag/release-3.4.20).
- Wayland is the production video backend. Do not build an X11/XWayland, SDL2,
  or old-kernel fallback. Mock/dummy drivers are test doubles only. A missing
  mandatory facility gets a precise capability diagnostic, not silent emulation.
- `io_uring`, pidfds, `eventfd`, `timerfd` and `inotify` are selected production
  building blocks. Keep the existing userspace synchronization engine as the
  production backend under D69 and the user's confirmed prior evaluation.
  The engine follows ntsync's interface; no `/dev/ntsync` device is used (D239). `futex_waitv` is an optional internal optimization only if Task 44
  demonstrates a new need and benefit. Kernel configuration,
  permissions and working operations matter in addition to the version number.
  An administrator-disabled required facility is an unsupported host profile.
- Preserve observable Windows API behavior, guest memory fault handling, original
  code provenance, and measurable regression tests. Removing host compatibility
  obligations does not remove the runtime's purpose of running Windows software.
  Existing public guest syscall numbers remain append-only under `claude.md`;
  there is no need to renumber them to adopt a new backend. New internal bridge
  and prefix-state formats need no legacy migration layer.

Task 01 records these choices as new D entries and reconciles the old kernel
5.11 requirement and the old epoll-fallback suggestion. Those repository files
remain unchanged by this planning deliverable. The plan does not restore a
sandbox, a wineserver, a broker process, or the retired runtime child split.
Each Windows application process contains its own NT dispatch; `CreateProcess`
starts another application runtime in the same prefix.

M10 still owns Vulkan guest translation, DXVK/vkd3d-proton and 3D game rendering.
M9 prepares surface lifetime/scale interfaces and records modern presentation
capabilities, but does not claim HDR, VRR, explicit GPU synchronization, direct
scanout or low input latency merely because a protocol exists.

## 2. Verified starting map and implications

Read [../claude.md](../claude.md), [plan.md](plan.md),
[../README.md](../README.md), [status.md](status.md), [decisions/](decisions/README.md),
[abi.md](abi.md), [api-coverage.md](api-coverage.md),
[../api/STATUS.md](../api/STATUS.md) and [../api/scope.txt](../api/scope.txt).
Use D89, D92, D95, D97, D100, D181, D195 and D215 as the relevant starting
decisions, plus task-specific newer entries. Historical notes are not live
implementation evidence.

Codegraph MCP was used for context, file discovery, source exploration, symbol
details, callers and impact analysis. Its inspected index contained 569 files,
14,478 nodes and 43,643 edges. Cross-file name resolution is best effort;
similarly named `Process` and `Completion` types are not interchangeable.
Source analysis used Codegraph; shell reads were limited to documentation and
text data, with Git used to establish the baseline.

| Verified location / symbol | Current behavior and M9 consequence |
|---|---|
| `crates/runtime/src/dispatch.rs`: `GuestCaller`, `Runtime::call_guest` | Guest callbacks currently accept three `u64` arguments. A WndProc needs four and pointer-sized return values; COM and audio add further ABI requirements. Task 03 must extend the bridge before relying on callbacks. |
| `crates/sys/src/gate.rs`, `entry.rs`: `call_nested`, `enter_guest` | Nested guest entry, stack switching and Win64 register preservation exist. Extend these paths; do not invoke guest pointers as ordinary host C callbacks. |
| `crates/runtime/src/spawn.rs`: `create_thread_with`, `thread_main` | This is guest **thread** startup, not an implementation of application `CreateProcess`. Process spawning needs separate lifecycle and bootstrap work. |
| `crates/nt-abi/src/lib.rs`: `decode_read_file` | Nonzero event or APC routine is rejected with `NOT_SUPPORTED`; read size is bounded. Task 09 must change decoding and ownership, not just add io_uring beneath it. |
| `guest-dlls/kernelbase/src/file.rs`: `ReadFile`, `WriteFile` | An OVERLAPPED supplies an offset but the wrapper uses a stack IOSB and completes synchronously. Those stack pointers cannot be retained for asynchronous work. |
| `crates/nt-layer/src/files.rs`: `prepare_io`, `IoOp` | Data I/O retains owned objects and executes outside the main NT mutex (D95). Preserve this invariant for pending operations, cancellation and close. |
| `crates/nt-layer/src/sync.rs`: `SyncBackend`, `Engine` | D69 selected the userspace engine; the user confirms the prior evaluation favored its performance. Preserve that production backend. The `/dev/ntsync` device and its differential tests were removed (D239). The inspected impact query found 62 affected symbols for changes to the abstraction. |
| `crates/nt-layer/src/handles.rs`, `objects.rs`, `waits.rs` | Integer handles, access masks, duplication and wait resolution exist. Process objects and file-signaled assumptions need explicit asynchronous/child-process changes. |
| `crates/runtime/src/modules.rs`, `process.rs`, `crates/loader` | Reuse PE loading, prefix paths, PEB/TEB setup, DLL/TLS lifecycle and module lookup for manifests and children. |
| `guest-dlls/` | No user32, gdi32, audio, input, COM or bcrypt implementation crate was present in the inspected file map. New DLLs need workspace/build/import/base checks, not only source files. |
| `xtask/src/conformance.rs`: `IMPLEMENTED` | Verified value is **8**, matching D215. Leave it at 8 until Task 50. Use explicit M9 cases while work is incomplete. |
| `xtask/src/{guest,checks,conformance,corpus,oracle,bench,coverage}.rs` | Existing build/evidence runners are extension points. New commands named below are **proposed interfaces**, not commands that already work. |

The current generated report assigns **290 core-tier export rows** to M9
(286 missing, four stubs) and **64 later-tier bcrypt export rows** (all missing).
These totals include API-set/forwarding accounting; they are not unique handler
counts. Most GUI/audio/input APIs still target `later` or are outside tracked
tiers. Thus finishing only the already-M9 rows cannot complete the milestone.

D195 assigns **all 64 bcrypt.dll exports** to M9. It explicitly leaves
`bcryptprimitives.dll`/`ProcessPrng`, and the `rg`/`gojq` exclusions, in M11.
The seven current `needs=M9` corpus entries are `fd`, `7za`, `busybox64u`, `bat`,
`lz4`, `ninja` and `python/python.exe`. Their existing manifests and fixtures
are inputs; do not substitute the older proposed corpus-run document for the
current approved executable cases.

## 3. Task ownership and completion protocol

1. A task heading has exactly one state: `[TODO]`, `[PROGRESS]`, or `[DONE]`.
   Claim it by changing its heading to `[PROGRESS]` and filling its execution
   record **before editing its implementation**. Do not claim a dependency that
   another agent owns. All hard dependencies must be `[DONE]` first.
2. Keep a blocked task `[PROGRESS]`, record the concrete blocker and independent
   work still possible. A skipped test, missing Windows capture or unavailable
   hardware is not a pass. Do not invent a fourth task state.
3. Check completion boxes only with evidence. Change to `[DONE]` only when every
   completion item and the common definition of done pass. An evaluation task
   may finish with a justified rejection of an optional optimization; that does
   not mark the rejected feature implemented.
4. Reopen a task to `[PROGRESS]` if later integration invalidates its contract or
   tests. Record why and which dependent tasks need revalidation. Do not rewrite
   original evidence as if it tested a later revision.
5. One task owns each export in the scope ledger. Shared infrastructure changes
   belong to their owning task. Coordinate ABI edits before dependent branches
   diverge; ownership does not authorize overwriting another agent's work.
6. Use Codegraph MCP first and throughout code navigation. Use shell for Markdown,
   text manifests, Git and validation; do not replace source analysis with shell
   searches/reads. If Codegraph lacks a needed detail, record the gap and use an
   available non-shell source inspection interface or request access to it.
7. Record new dependencies/design choices in D entries before implementation.
   This plan authorizes no commits, pushes, PRs, benchmark publication or changes
   to unrelated milestones. Future implementation follows the then-current user
   authorization. Downloads should be specific, pinned and documented, never a
   side effect of normal application startup.

Append this record under **each claimed task**, using actual values rather than
leaving template tokens in a completed task:

```text
Execution record
Owner / agent / session:
Claimed UTC:
Starting branch, HEAD and worktree changes:
Dependency evidence checked:
Decision entries and scope-ledger rows:
Changed files / exported APIs:
Commands, exit codes and log paths:
Windows / compositor / hardware evidence and exact versions:
Benchmark baseline and result, if applicable:
Remaining limitations / external blockers / follow-up owners:
Finished UTC and final revision or working-tree diff hash:
```

Every task has an evidence directory `target/m9/task-NN/`. Evidence needed after
cleaning `target/` must also have a durable location named in the execution
record: compact checked-in manifests/results where permitted, or an archived
artifact URL plus SHA-256. Raw captures must retain producing revision, command,
environment, exit status and integrity hashes. Do not commit downloaded binaries
or large transient captures by default.

### Common definition of done

- New NT handlers have `VecMemory` argument/error tests; guest-visible behavior
  has SDL-free Win32/NT fixtures and conformance cases. Pointer, length, stale
  handle, wrong type/access, rollback, close and shutdown paths are covered.
- Follow Windows documentation/native observations. Use Wine only as oracle or
  comparison; no Wine code, DLLs, tables or private ABI assumptions enter runtime
  logic. Record Wine disagreements with `oracle = no` and a self-checking case.
  Generate goldens through `cargo xtask oracle`; never manufacture expected data.
- Host unsafe/FFI stays in `crates/sys`; new safe crates retain `forbid(unsafe)`.
  Guest unsafe stays in the approved boundary modules. Real foreign libraries
  are pinned and licensed; no unsafe lint exemption is added to a platform crate.
- Update `exports.def`, imports/build checks, ABI documentation, `api/status.txt`
  and exact first-match scope rules as needed. Generate reports/tables with their
  commands. A bounded partial remains `partial`; `tested` needs full declared
  scope and named tests. A green `api-status --strict` alone is not M9 completion.
- Use bounded commands and preserve exit codes. Run focused tests per change;
  final full validation belongs to Task 48. Use `--system32 target/guest/system32`
  or a fresh disposable prefix so old installed DLLs cannot mask new builds.
- Leave M0–M8 behavior green unless a documented Windows-correctness change
  updates the reference evidence. Performance changes require before/after
  measurements. Never claim device effects from a mock, successful build or
  successful API return alone.

## 4. Architecture contracts for implementation

### Main thread, callbacks and ownership

The original host main thread owns SDL video initialization and event pumping.
The initial guest Windows thread runs on a registered runtime host worker; all
its ordinary Windows thread identity, GS/TEB, loader and exit behavior stays
observable as before. A console-only run does not require a Wayland connection
or audio device. It still has a control loop capable of initializing SDL on
demand if the application later creates a window.

The guest requests platform work through an append-only private NT-style
request family, copied/validated once. The safe runtime uses typed command and
result structures; only `sys` calls SDL/FAudio/native functions. SDL object
pointers and Wayland pointers never become HWNDs, guest handles or guest-visible
native pointers. Queued commands/events carry owned payloads and generation IDs.
Use `SDL_RunOnMainThread` or an equivalent reviewed main-loop command queue;
never block that thread waiting for a guest which is waiting for SDL.
[SDL event-pump threading](https://wiki.libsdl.org/SDL3/SDL_PumpEvents),
[main-thread dispatch](https://wiki.libsdl.org/SDL3/SDL_RunOnMainThread).

Host code owns HWND identity, windows, queues and waitable state; user32 guest
code invokes WndProcs on their Windows owner threads. Model synchronous sent
messages separately from posted messages. No NT/window/loader lock may remain
held during guest callbacks, native device I/O or a blocking command round trip.
Call gates preserve full Win64 argument/return widths and callee-saved state.

### Waits and asynchronous I/O

Production NT event/semaphore/mutex acquisition retains the current userspace
`Engine` and its atomic wait-any/wait-all semantics. The user confirmed that
ntsync was already evaluated and the current implementation is faster; this
plan does not reopen that comparison or demote the engine to a test model.
Task 06 extends readiness/APC integration. Task 13 must add real shared-object
state and lifetime support for inheritance; an Arc or per-process engine copy
cannot provide cross-process synchronization. That extension must preserve the
existing in-process path and have explicit atomic mixed-wait and crash semantics.
It must not silently replace the backend with ntsync.
Independent root launches currently remain separate live NT object
namespaces unless a later explicit decision expands them. Persistent registry
and file-sharing metadata still coordinate across all processes in a prefix.
Do not claim cross-root named-object interoperability from parent/child tests.
This boundary is recorded explicitly in Tasks 01/13, not concealed in an API
status promotion. If selected target behavior requires a wider namespace,
introduce a separately reviewed prerequisite before closing that target.

Runtime-owned readiness relays turn IOCP, queue, timer and process state into
events usable by the existing engine. Wait-all must acquire NT objects
atomically; neither epoll readiness nor `futex_waitv` performs that operation.
Any future `futex_waitv` use is limited to a justified internal notification
path and does not replace object acquisition. Internal readiness does not make every
Windows handle a legal `WaitFor*` operand: retain Windows object-type validation,
and keep completion-port dequeue waits distinct from ordinary object waits.
[ntsync ABI](https://docs.kernel.org/userspace-api/ntsync.html),
[futex2 ABI](https://docs.kernel.org/userspace-api/futex2.html).

Use a bounded io_uring reactor owned by a dedicated host thread per application
process; do not run a second dispatcher on SDL's Wayland event queue. Baseline
buffers are host-owned staging allocations retained to terminal completion,
followed by guarded guest copy-out. Requests retain object references and a
generation-stamped request ID, not reusable numeric handles or guest-stack
IOSBs. Registered buffers/files and other fast paths come only after lifetime
and measurements prove them sound. No ring SQE/CQE address is exposed to guests.

### SDL, Wayland and audio boundaries

SDL owns its display connection, surface roles, configure acknowledgements,
input dispatch and scaling. Prefer SDL APIs. Any missing protocol extension
must have explicit ownership and use the same display/surface without a second
event consumer or duplicate role; Task 43 owns that decision. Do not issue direct
DRM/KMS changes from an ordinary Wayland client.

Host-native unmodified FAudio plus an original PE XAudio2 facade is the selected
integration. FAudio provides a C API, not an interchangeable Windows XAudio2 PE
DLL. Task 01 amends the roadmap's simplifying PE-reuse wording; Task 34 provides
COM/vtable/callback adaptation. The inspected upstream README requires SDL
3.2.0+; exact selected FAudio revision and SDL compatibility must be locked in
Task 02. [FAudio](https://github.com/FNA-XNA/FAudio),
[FAudio public interface](https://github.com/FNA-XNA/FAudio/blob/master/include/FAudio.h).

### Proposed source allocation and dependency direction

These are new paths to create in their owning tasks, not paths found in the
starting checkout. Use these names so later agents do not invent competing
platform layers; any necessary change is recorded before dependent work.

| New location | Owner and responsibility |
|---|---|
| `crates/platform/src/{lib,service,capabilities}.rs` | Tasks 02–03: safe host service commands, lifecycle, capability reports; no guest pointer dereference or NT semantic decisions |
| `crates/platform/src/{video,input,audio}.rs` | Tasks 04/25–31: owned SDL-facing state and typed host operations |
| `crates/sys/src/{sdl,faudio}.rs` | Tasks 02/31/34: all native library FFI, callback boundary and owned native resources |
| `crates/sys/src/{uring,process,timer,notify}.rs` | Tasks 02/08/10/13/16: audited Linux descriptor/UAPI wrappers |
| `crates/runtime/src/{platform,callbacks,io,children}.rs` | Tasks 03/09–14: translate validated NT/private requests, registered guest execution, request/reactor and child lifecycle |
| `crates/nt-layer/src/{windows,messages,iocp,registry}.rs` | Tasks 04/12/19/23: Windows-visible identity, queue/port and registry object semantics, with mockable service results |
| `guest-dlls/<dll>/src/{lib,imports,ptr}.rs` plus safe modules | Owning DLL task: original PE exports/vtables; approved pointer/foreign-call boundaries stay explicit |

`platform` is a safe crate with workspace unsafe lint enforced. Dependency
direction is `cli -> runtime -> platform -> sys`, with runtime also using the
existing NT/loader crates. Platform must not depend on runtime/NT/guest crates;
NT semantics consume typed results through runtime adapters. Existing layering
checks against loader/PE dependencies in nt-layer remain enforced. Pure logic
belongs in safe modules with host tests, never in a new unsafe exception crate.

## 5. Ordered task register and dependencies

Task numbers identify stable units of work, not mandatory global serialization.
The detailed heading is the authoritative status. Dependencies below are hard
completion edges; all references go to lower task numbers so the graph is acyclic.

| Task | Work package | Depends on |
|---|---|---|
| 01 | Baseline, exact M9 scope and architecture records | — |
| 02 | Dependency pins, modern-host capability probes and safe wrappers | 01 |
| 03 | Main-thread service loop and complete guest callback bridge | 02 |
| 04 | First real window, class and message-loop vertical slice | 03 |
| 05 | M9 test harness, Windows evidence and target selection | 04 |
| 06 | Extend the existing userspace engine and unified object-wait contract | 05 |
| 07 | APC queues and alertable execution | 06 |
| 08 | Waitable timers and timer scheduling | 07 |
| 09 | Pending-I/O request model and NT decode/copy-out | 05 |
| 10 | io_uring reactor and cancellation | 02, 09 |
| 11 | True OVERLAPPED Win32 operations | 07, 10 |
| 12 | IOCP and thread-pool I/O | 06, 11 |
| 13 | Child bootstrap, object transfer and process identity | 06, 10 |
| 14 | CreateProcess lifecycle and pidfd waits | 08, 13 |
| 15 | Anonymous/named pipes and cross-process file semantics | 11, 14 |
| 16 | Directory notifications | 12 |
| 17 | Copy progress, cancellation and sparse files | 11 |
| 18 | Persistent registry storage | 05 |
| 19 | NT registry and advapi32 APIs | 06, 18 |
| 20 | Manifests, activation contexts and manifest-aware startup | 05, 19 |
| 21 | COM apartments, class factories and marshaling boundary | 07, 19, 20 |
| 22 | Known folders and shell/path helpers | 19, 21 |
| 23 | Sent messages, modal loops and MsgWait | 07, 08, 20, 21 |
| 24 | GDI clear/blit presentation and paint lifecycle | 23 |
| 25 | DPI, monitors, resize and fullscreen | 20, 24 |
| 26 | Focus, clipboard, cursor, popups and desktop integration | 23, 25 |
| 27 | Keyboard, Unicode text and IME | 20, 26 |
| 28 | Mouse, raw input and relative-pointer capture | 25, 26 |
| 29 | SDL gamepads and XInput | 05, 26 |
| 30 | DirectInput 8 | 21, 27, 28, 29 |
| 31 | SDL audio service and timing | 05, 08 |
| 32 | mmdevapi / WASAPI shared mode | 21, 31 |
| 33 | winmm waveOut and timers | 08, 23, 31 |
| 34 | XAudio2 through native FAudio | 21, 31, 32 |
| 35 | bcrypt providers, object model and random | 05, 19 |
| 36 | bcrypt hashes, HMAC and KDFs | 35 |
| 37 | bcrypt symmetric cryptography | 35 |
| 38 | bcrypt asymmetric cryptography and agreement | 36, 37 |
| 39 | bcrypt configuration, provider interfaces and all-64 closure | 36, 37, 38 |
| 40 | Terminal console and CRT conio | 07, 15, 27 |
| 41 | Deferred MUI, resources and loader APIs | 20, 22, 27 |
| 42 | CRT process/pipe wrappers and deferred aliases | 15, 20, 40 |
| 43 | Modern Wayland capability integration and M10 surface handoff | 25, 26, 27, 28, 34 |
| 44 | New-kernel optimization evaluations | 08, 12, 14, 16, 17, 43 |
| 45 | Reproducible GUI target runner and end-state scripts | 05, 24, 30, 34, 43 |
| 46 | M9 corpus and real-program blocker closure | 17, 22, 30, 33, 34, 39, 40, 41, 42, 45 |
| 47 | Exact API scope/status reconciliation | 44, 46 |
| 48 | Full release validation and hardware/compositor matrix | 47 |
| 49 | Clean performance comparisons | 48 |
| 50 | M9 activation and M10 handoff | 49 |

After Task 05, waits, pending I/O, registry, controllers and audio infrastructure
can advance independently when their listed prerequisites are complete.
Tasks 36 and 37 can proceed independently after 35. Shared ABI or build-table
changes still need one owner. This register does not instruct the planning agent
to spawn agents or implement the tasks.

## 6. Detailed execution tasks

### Task 01 [DONE] — Freeze the baseline, enumerate all M9 obligations and record the new host contract

**Dependencies:** none. **Primary files:** this file; `docs/{plan,decisions,abi,api-coverage}.md`;
`README.md`, `claude.md`, `api/{scope,status}.txt`, `api/STATUS.md`;
new `docs/m9-api-scope.tsv` and `docs/m9-validation-matrix.md`.

**Implementation instructions**

1. Recheck branch/HEAD/worktree, D215, `IMPLEMENTED = 8` through Codegraph, and
   current scope/report. Save a baseline manifest, toolchain versions and the
   current M0–M8 failures/limitations without changing their disposition.
2. Create one ledger row per resolved DLL/export/contract obligation: name,
   effective target, inherited/direct relationship, current status, owner task,
   required supported behavior, evidence case and any explicit exclusion.
   Resolve first-match scope rules; do not simply grep names containing `M9`.
   Include the 290/64 starting rows, every new M9 DLL, API sets, private bridges,
   and D181's moved resource/UI-language/UCRT groups. Detect unowned rows.
3. Write new decision entries for the fresh host baseline, Wayland-only SDL3,
   required io_uring, preservation of D69's userspace engine, main-thread
   architecture, FAudio facade, kernel
   candidate policy and parent/descendant NT namespace boundary. Reconcile the
   kernel 5.11/epoll text and current dependency rules in the governing docs.
   Do not delete historical decisions or claim any feature implemented.
4. State exact bounded GDI/input/COM/audio/console scopes and unsupported
   operations. For APIs whose broader behavior remains outside M9, identify
   exact exports/operations and disposition in the ledger. D195's 64 exports
   remain mandatory; do not narrow them to `BCryptGenRandom`. Substantial new
   scope changes must follow a recorded decision and the user's directions.
5. Define required host profiles, fixture output contracts and named validation
   owners. Keep the M9 exit tests and at least two non-3D real target programs
   mandatory. Replace the old 8–12 week estimate with an estimate based on this
   task graph, explicit staffing assumptions and external-evidence availability.

**Validation:** compare ledger membership with the resolved coverage model;
run existing `cargo xtask api-status --check` and `--strict` after any scope
change. Documentation-only planning records must not promote API status.

**Completion items**

- [x] Every current/proposed M9 export has exactly one owner and evidence path (`docs/m9-api-scope.tsv`: 19,357 rows, 0 unowned, 0 duplicate keys; family evidence in `docs/m9-validation-matrix.md` §7).
- [x] New baseline/architecture choices and precise unsupported boundaries are recorded consistently (D216–D224; `docs/plan.md`, `README.md`, `claude.md`, `docs/api-coverage.md` reconciled; `docs/m9-validation-matrix.md` §3 and §6).
- [x] `IMPLEMENTED` stays 8 and no M9 implementation is represented as complete (`xtask/src/conformance.rs:45`; no API status promoted).

Execution record
Owner / agent / session: Claude Code, session 69d6bec5-aa70-5798-a2e6-d170cdc3db5e
Claimed UTC: 2026-11-07T19:03Z
Starting branch, HEAD and worktree changes: master, 309dacec84ae6dda4426604e3eeb57208a7bd0cb, clean before claim
Dependency evidence checked: none (Task 01 has no dependencies)
Decision entries and scope-ledger rows: D216–D224 added to `docs/decisions/README.md` (D2 annotated as superseded for the host minimum, not deleted); 19,357 ledger rows in `docs/m9-api-scope.tsv`, generated from `docs/m9-scope-rules.tsv` by `docs/m9-ledger.awk`
Changed files / exported APIs: new `docs/m9-validation-matrix.md`, `docs/m9-api-scope.tsv`, `docs/m9-scope-rules.tsv`, `docs/m9-ledger.awk`, `docs/m9-task-01-baseline.tsv`; edited `docs/m9-implementation-tasks.md`, `docs/decisions/README.md`, `docs/plan.md`, `docs/api-coverage.md`, `README.md`, `claude.md`, `api/scope.txt` (7 `tier later` lines and 6 names in the later whole-DLL rule; no target changed), `api/STATUS.md` (regenerated; no status promoted). No exported API, guest DLL or runtime code changed.
Commands, exit codes and log paths: baseline `cargo xtask api-status --check --strict` exit 0 and `cargo xtask ci --without-math-reference` exit 0 (31 test results ok), logs in `target/m9/task-01/baseline-*.log`; after the change `cargo xtask api-status --write` exit 0, `--check --strict` exit 0, `cargo xtask ci --without-math-reference` exit 0 (31 ok, 0 failed), log `target/m9/task-01/post-change-ci.log`; ledger generator exit 0 with 0 errors and reproduces the committed file byte-for-byte. Hashes are in `docs/m9-task-01-baseline.tsv`.
Windows / compositor / hardware evidence and exact versions: not applicable (documentation task); host kernel 7.3.1-1-cachyos, rustc 1.97.0
Benchmark baseline and result, if applicable: not applicable
Remaining limitations / external blockers / follow-up owners: (1) the 1,081 `M9-bounded` rows and the 12 reopened `wontfix` rows (matrix §5, §10; D224) need the user's confirmation; their targets stay unchanged until Task 47 reconciles scope and status. (2) The old 8–12 week estimate is withdrawn; no week range is given until staffing and external-evidence assumptions are stated (matrix §9). (3) Task 02 pins the kernel and SDL/FAudio revisions and runs the capability probes R1–R11; none are run here. (4) D216–D223 record the choices already written in this plan rather than re-deciding them. (5) Native Windows, compositor and hardware evidence are not available here and none is claimed. (6) Committed later as `79ba71a`, `8db91e0` and `bc929c8` on `master`; all are on `origin/master`.
Finished UTC and final revision or working-tree diff hash: 2026-11-07T19:22Z. Tracked diff sha256 before this record was written: 1b34990e824c1e666217861b927c40968c6e3ede2a2057b3c09b813adfbc733e; the six new untracked files are hashed in `docs/m9-task-01-baseline.tsv`.

### Task 02 [DONE] — Pin dependencies and expose modern-host capability probes through sys

**Dependencies:** 01. **Primary files:** Cargo manifests/lockfiles; `crates/sys`;
`crates/cli`; `xtask/src/{main,checks,guest}.rs`; new dependency lock/notice data.

**Implementation instructions**

1. Pin SDL3, FAudio, Rust bindings or generated header inputs, and the selected
   cryptography implementation with full revisions, hashes, upstream URLs,
   licenses and reproducible build options. Choose mature permissive crypto
   primitives that cover Tasks 36–38; do not implement cryptographic primitives
   from scratch or choose kernel crypto solely because it is a kernel API.
   Build SDL with Wayland and the selected PipeWire audio backend; X11 is off.
   Headless test drivers are explicit test configuration, never auto fallback.
2. Add audited `sys` ownership wrappers for required kernel descriptors and
   capability operations. Probe working io_uring setup plus mandatory opcodes,
   pidfds/clone3, timerfd, eventfd and inotify. Probe optional futex_waitv support
   separately. The `/dev/ntsync` device is not probed or used (D239).
   Use compile-time UAPI layout checks and owned descriptors with CLOEXEC.
   Optional features get separate flags, never inferred from `uname` alone.
3. Add proposed `minwine doctor --json` and `cargo xtask m9-host-check` interfaces.
   Distinguish compile/runtime library version, kernel ABI support, device
   access, compositor advertisement, backend selection and actually tested
   behavior. Sanitized errors identify missing config/permission/sysctl without
   changing the user's system. Do not auto-load modules or rewrite sysctls.
4. Initialize display/audio only when requested. A no-display console profile
   must run without `WAYLAND_DISPLAY`; GUI profile must report native Wayland.
   Freeze an exact required/optional capability list in the Task 01 matrix.

**Validation:** wrapper success/failure/FD cleanup tests; unavailable-module,
io_uring-disabled, absent-display and absent-audio profiles; clean dependency
build from lock inputs; unsafe/layering checks.

**Completion items**

- [x] Dependencies, licenses, hashes and build options are reproducible. Pins, hashes and licences are recorded. A clean `ubuntu:24.04` container with no cached downloads ran `cargo xtask fetch-tools` (all three archives verified), `sdl-build` (3.4.20, Wayland and PipeWire on, X11 off), `faudio-build` (static, against the pinned SDL3), and the cli build, platform and sys tests (`docs/dependencies.md` §5).
- [x] Capability reports distinguish support, access, selected backend and actual evidence. Layers are implemented and tested (`platform`: 16 unit tests); with SDL built, `cargo xtask m9-host-check --probe-display --probe-audio` reports SDL 3.4.20 and the Wayland and PipeWire backends as available (`target/m9/task-02/host-check.json`, D228).
- [x] Missing required facilities fail clearly; no older-host or X11 fallback is introduced (`platform` unit tests for each missing facility; `minwine doctor` on the development host; SDL configured with X11 off, `docs/dependencies.md` §5).

Execution record
Owner / agent / session: Claude Code, session 69d6bec5-aa70-5798-a2e6-d170cdc3db5e
Claimed UTC: 2026-11-07T20:16Z
Starting branch, HEAD and worktree changes: m9-task-02-host, created from m9-task-01-ledger at f827722; worktree clean
Dependency evidence checked: Task 01 done (f827722); latest upstream releases checked on GitHub and kernel.org (SDL 3.4.20, FAudio 26.11, CMake 4.4.5, kernel 7.3.3); RustCrypto set resolved with Rust 1.97.0 (scratch crate)
Decision entries and scope-ledger rows: D225 (pinned native dependencies and SDL build path, revised for sdl3-sys), D226 (host probes and doctor report), D227 (library bindings: sdl3-sys, io-uring, rustix, libc). No scope-ledger row changed; `api/` untouched
Changed files / exported APIs: new `crates/platform` (capability, host, report); new `crates/sys` modules `uring`, `process`, `timer`, `notify`, `fd`, `kernel` (probe functions only; no guest-visible API); `crates/cli` gains `minwine doctor`; `xtask` gains `fetch-tools`, `m9-host-check`, `check-platform-deps`; `Cargo.toml` and `Cargo.lock` gain the `platform` package only; new `docs/dependencies.md`; `claude.md` placement and commands
Commands, exit codes and log paths: `cargo fmt --all -- --check` exit 0; `cargo clippy -p sys -p platform -p cli --all-targets -- -D warnings` exit 0; `cargo test -p sys --lib` 17 probe tests pass on the host; `cargo test -p platform` 15 pass; `cargo test -p cli` doctor parser test passes; `cargo xtask check-platform-deps` ok, and a forbidden `runtime` dependency fails it (verified, then reverted); `cargo xtask fetch-tools` exit 0 (CMake, SDL, FAudio verified); `cargo xtask m9-host-check` exit 0, report `target/m9/task-02/host-check.json`; full `cargo xtask ci --without-math-reference` exit 0 after the bindings change (34 test results ok, 0 failed; check-platform-deps, check-lints, api-status --strict ok), log `target/m9/task-02-ci.log` (sha256 19d1473ef43da00d24ee545759ea27e599f1c985dfc7b022c3a721543054df2d)
Windows / compositor / hardware evidence and exact versions: host kernel 7.3.1-1-cachyos; io_uring setup and all five required opcodes available; pidfd, clone3, timerfd, eventfd, inotify, memfd, socketpair, futex_waitv and /dev/ntsync available; `io_uring_disabled` 0; WAYLAND_DISPLAY socket present. No SDL display or audio evidence: SDL is not compiled. No native Windows evidence (not applicable to this task)
Benchmark baseline and result, if applicable: not applicable
Remaining limitations / external blockers / follow-up owners (as first recorded; items 1 and 2 are resolved by the update below): (1) BLOCKER: the SDL compile step (`cargo xtask sdl-build`, which runs `cmake --build` and install) was refused by the automated permission classifier in this session; the `sdl` feature links the pinned SDL only after that step, so the SDL version probe and the Wayland and PipeWire probes have not run (owner: user; then Task 02 resumes with `cargo xtask m9-host-check --sdl`). FAudio has no Rust binding on crates.io, so Task 34 declares or generates its API. (2) FAudio build follows the SDL build (Task 34 uses it). (3) RustCrypto entries join `Cargo.lock` with Tasks 36–38. (4) Toolchain 1.97.0 (stable 1.99.1) and llvm-mingw 20261006 (latest 20261104) are unchanged; separate tasks. (5) The clone3 probe checks presence only, not a working clone3 launch (Task 14 owns that). (6) Nothing committed or pushed
Finished UTC and final revision or working-tree diff hash: not finished (Task 02 stays `[PROGRESS]` until the SDL step runs). Working-tree diff sha256 at 2026-11-07T20:30Z, tracked and new files together: 2e4de74bf53d8d0e31e8315e2243df11be8f7f551da17f34e98b5e09be412e12

Execution record update (2026-11-07, user direction: SDL must not be a feature)
- SDL build: the blocker in the record above is resolved. `target/deps/sdl3-3.4.20` is installed; `sdl3.pc` reports 3.4.20; `CMakeCache.txt` shows Wayland on, X11 off, PipeWire on, static. The build was not re-run here, so its provenance is the installed tree and cache, not a new `sdl-build` log.
- Change: the `sdl` cargo feature is removed from `sys`, `platform` and `cli`; `sdl3-sys` is a required dependency of `sys`; `SdlFacts` is a struct with no "not built" state; the report's `sdl` object is `{version, pinned}`; `cargo xtask m9-host-check` takes no `--sdl`. Decision D228; `docs/dependencies.md` §5 rewritten.
- Commands, exit codes: `cargo build -q -p cli` exit 0; `cargo fmt --all -- --check` exit 0; `cargo clippy -p sys -p platform -p cli -p xtask --all-targets -- -D warnings` exit 0; `cargo test -p platform` 16 passed; `cargo test -p sys --lib` 80 passed; `cargo test -p cli` 10 + 15 + 4 passed; `cargo xtask check-platform-deps` and `check-lints` exit 0; `cargo xtask m9-host-check --probe-display --probe-audio` exit 0 (log `target/m9/task-02/host-check-run.log`, report `target/m9/task-02/host-check.json`, all SDL and kernel checks available, all four profiles supported); `cargo xtask ci --without-math-reference` exit 0 (log `target/m9/task-02-ci-sdl-feature-removed.log`).
- CI: `.github/workflows/ci.yml` `host` and `guest` jobs now install the SDL packages and run `cargo xtask sdl-build` (D228). Validated in a clean `ubuntu:24.04` container (podman): the SDL build passes, and the host job's `cargo xtask ci` runs as a non-root user; the result is recorded below.
- Remaining for Task 02: FAudio build (Task 34 consumes it) and a clean rebuild from the pinned archives. Task 02 stays `[PROGRESS]`.

### Task 03 [DONE] — Implement the SDL main-thread loop and a complete Win64 callback bridge

**Dependencies:** 02. **Primary files:** `crates/cli/src/main.rs`;
`crates/runtime/src/{lib,dispatch,threads,spawn}.rs`; `crates/sys/src/{entry,gate}.rs`;
new `crates/platform` safe service crate and `sys` SDL boundary;
`crates/nt-{types,abi}`, `guest-dlls/{guest-common,ntdll}`, `docs/abi.md`.

**Implementation instructions**

1. Keep original host main as the SDL owner. Move initial guest entry to a
   registered runtime worker with existing main guest TID, TEB/GS, DLL/TLS and
   exit semantics. Keep full terminal NTSTATUS and `--status-fd` behavior.
   The main loop must sleep efficiently before SDL video is needed and wake for
   platform initialization, work and shutdown.
2. Define versioned private request envelopes, bounded owned payloads, command
   IDs/generations and completion/error messages. Add append-only private call
   numbers and strict size/overflow tests. A canceled waiter must not leave an
   SDL callback holding a borrowed stack address.
3. Replace the three-argument callback assumption with an explicit Win64 call
   frame supporting four register arguments, declared stack arguments, a full
   64-bit integer/pointer return and typed narrow return conversion. Preserve
   RSI/RDI/XMM6–15, stack/shadow-space alignment, GS, nested-entry limits,
   unwind/SEH behavior and exception propagation. COM methods need the same
   argument-width discipline. Do not truncate `LRESULT` or `LONG_PTR` to u32.
4. Provide registered guest callback contexts for windows, APCs and later audio
   workers. Never run guest code on an SDL callback's native stack or through a
   host SysV function-pointer cast. Define attach/detach and module lifetime.
5. Specify lock order and a shutdown state machine: stop accepting commands,
   wake pending callers, detach guest workers, destroy SDL objects on the owner
   thread, then release services. Test simultaneous quit and pending command.

**Validation:** ABI sentinel fixtures with four-plus arguments, 64-bit returns,
register/FP state and nested callbacks; old startup/SEH/thread/status-fd cases;
late SDL initialization from a second guest thread; timeout and shutdown races.

**Completion items**

- [x] SDL pump ownership and callback thread identity are instrumented and tested.
- [x] All relevant Win64 widths, registers and stack cases pass independent guest fixtures.
- [x] Console-only startup, exit and full-status reporting remain correct.

Execution record
Owner / agent / session: Codex gpt-6.1-sol / Task 03, 2026-11-08.
Claimed UTC: 2026-11-08 08:06:00 UTC.
Starting branch, HEAD and worktree changes: master, bc929c84fdd78e3e451c1734ae6ea8587619a33a; clean before claim. Branch and HEAD unchanged; all changes uncommitted at the time (committed later as `3f893b2`, on `origin/master`).
Dependency evidence checked: Task 02 [DONE], D225–D229; pinned SDL 3.4.20 installed in target/deps/sdl3-3.4.20.
Decision entries and scope-ledger rows: D230–D232 and their implementation refinements; existing private platform-request-family and guest-callback-frame rows (owner 03), no new Windows exports or status promotions.
Changed files / exported APIs: crates/cli/src/main.rs; runtime Cargo.toml and lib/dispatch/threads/spawn plus new callbacks/platform modules; sys entry/gate/sdl; platform lib plus new service; nt-types lib/syscall plus private wire constants; nt-abi lib/local plus private decoder/tests; guest-common lib/platform helper; host/guest fixtures, docs/abi.md, decisions, this record, docs/m9-evidence/task03.json; workspace and fuzz lockfiles. The initial guest already ran on a worker at the starting revision: its TID/TEB/GS/DLL/TLS startup is preserved, while original main now owns the sleeping service/pump loop. ntdll exports are unchanged. api/STATUS.md was regenerated only because instruction 2 appended calls 81–82 and the common definition of done requires generated freshness: exactly two gateway rows changed; no api/status.txt, api/scope.txt or reference edits.
Commands, exit codes and log paths:
- `timeout 120s cargo fmt --all -- --check`: exit 0; `target/m9/task-03/logs/fmt-final.log`.
- `timeout 600s cargo clippy --workspace --all-targets -- -D warnings`: exit 0; `target/m9/task-03/logs/clippy-final.log`.
- `timeout 1200s cargo test --workspace`: exit 0; `target/m9/task-03/logs/workspace-tests-final3.log`.
- `timeout 600s cargo xtask guest-dlls --release`: exit 0; `target/m9/task-03/logs/guest-dlls.log`.
- `timeout 600s cargo xtask guest-progs`: exit 0; `target/m9/task-03/logs/guest-progs-final.log`.
- `timeout 1200s cargo xtask conformance`: exit 0; `target/m9/task-03/logs/conformance.log`.
- `timeout 120s cargo xtask check-lints`: exit 0; `target/m9/task-03/logs/check-lints.log`.
- `timeout 120s cargo xtask check-guest-unsafe`: exit 0; `target/m9/task-03/logs/check-guest-unsafe.log`.
- `timeout 120s cargo xtask check-platform-deps`: exit 0; `target/m9/task-03/logs/check-platform-deps.log`.
- `timeout 1200s cargo xtask ci --without-math-reference`: exit 0; `target/m9/task-03/logs/ci-nonmath-final2.log`.
- `timeout 120s cargo xtask check-guest-binaries`: exit 0; `target/m9/task-03/logs/check-guest-binaries.log`.
- `timeout 300s cargo xtask conformance --repeat 100 m9_callback_abi`: exit 0; `target/m9/task-03/logs/callback-conformance-sentinel.log`.
- `timeout 120s python3 tests/m9/task03_bridge.py --video`: exit 0; `target/m9/task-03/logs/bridge-status-sentinel.log`.
- `timeout 120s cargo xtask conformance m9_platform_video`: exit 0; `target/m9/task-03/logs/platform-video-sentinel.log`.
- `timeout 660s bash -c cd fuzz && cargo fuzz run --debug-assertions nt_decode -- -max_total_time=600`: exit 0; `target/m9/task-03/logs/decoder-fuzz.log`.
- `timeout 120s cargo xtask api-status --write`: exit 0; `target/m9/task-03/logs/api-status-write.log`.
- Initial workspace run exited 101 on the old "81 is unknown" lookup assertion; extended the boundary with explicit new-call checks, retaining every retired-number assertion. Initial non-math CI exited 1 on generated STATUS.md freshness; regeneration above resolved it. Original logs and corrected runs remain in target/m9/task-03/commands.jsonl and the durable manifest.
- Default M0–M8 guest conformance: 145 passed, two M9 cases skipped by unchanged IMPLEMENTED=8. Explicit M9 ABI: 100 repeats passed after the final sentinel strengthening. SDL init/pump/owner and caller Linux TIDs, calling Windows TID, generation/sequence and pump counts are instrumented by completions; PE fixtures check owner/worker separation, GS/TEB, four GPR/twelve stack slots, full RAX (including former tag bits), narrow widths, positional FP slots, full XMM6–15/RSI/RDI/MXCSR control and nested SEH. The status harness checks full MWST process/thread/unhandled-exception outcomes 0xC1234500/0xC1234501/0xE0420042 without a display and real late Wayland initialization on a second guest worker.
- Service tests cover queue/payload bounds, stale generation, dropped and timed-out waiters, timeout/stop during native work, and 100 simultaneous quit/pending-command races with detach before native destruction. Registration tests cover wrong thread, detach, process-lifetime module retention and registration racing unload. Decoder fuzz: 88,219,853 runs in 601 reported seconds, no failure. Math-reference feature suite deliberately not run.
Windows / compositor / hardware evidence and exact versions: no native Windows capture available or claimed; private calls have no Windows counterpart. Authority is Microsoft x64 ABI (D230) and independent compiler-generated PE fixtures. Actual Wayland init/pump passed in the existing COSMIC Wayland session; installed cosmic-comp package 1:1.11.0-1.1 (running binary revision not independently queried), Linux 7.3.1-1-cachyos x86-64, rustc/cargo 1.97.0, linked SDL 3.4.20. No visible-window, input, audio or physical-device claim (later tasks).
Benchmark baseline and result, if applicable: no performance optimization or claim; no benchmark run. Console loop uses a condvar and initializes no SDL subsystem until requested.
Remaining limitations / external blockers / follow-up owners: no Task 03 blocker. Explicit 0–16 scalar argument slots with integer/pointer return; FP/vector/aggregate return adapters require their consumer. Registrations pin PE code until process exit; detach revokes invocation, and future unloadable registrations need tested retirement. D79 prevents unwinding Rust/host frames. Task 04 owns window/class/message behavior; 07 APC alertability; 21/34 COM/audio adaptation. Original-main teardown logically detaches/parks blocked workers under D95 and never joins indefinitely blocked native I/O. User explicitly permits rg/direct reads here, superseding section 3.6. No branch/commit/push/credential or workflow action.
Finished UTC and final revision or working-tree diff hash: 2026-11-08 08:33:08 UTC; still master at bc929c84fdd78e3e451c1734ae6ea8587619a33a. Implementation state SHA-256 `0b4ecf803d9e218833aeeff7e2dfdff2e62bddc2cb2d66728059ada8df375063` (sorted non-doc changed paths plus contents, exact algorithm/path list in durable manifest). Full final tracked diff and changed-file hashes are in target/m9/task-03/final-state.json; no commit was made. Durable compact evidence, command exit codes, environments and raw-log SHA-256 values: docs/m9-evidence/task03.json; raw logs/environment/commands remain under target/m9/task-03/.

### Task 04 [DONE] — Deliver the first real window, window class and message-loop slice

**Dependencies:** 03. **Primary files:** new `guest-dlls/user32`;
new window/queue state in `crates/nt-layer` and platform service;
guest build/base/import tables; `tests/guest-progs/m9_window.c` and its case.

**Implementation instructions**

1. Add a real no_std PE user32 DLL using original code, its fixed preferred base,
   export/import rules and private bridge. Allocate generation-checked HWND/class
   IDs, independent of SDL pointers. Validate owning process/thread and class
   registration/unregistration lifetime.
2. Implement the first Unicode path: `RegisterClassExW`, `CreateWindowExW`,
   `DefWindowProcW`, `DestroyWindow`, `ShowWindow`, `PostMessageW`,
   `PostQuitMessage`, `PeekMessageW`, `GetMessageW`, `TranslateMessage`,
   `DispatchMessageW`, and required class/window long-pointer queries.
   This task supports application-defined WndProcs; fuller ANSI/controls/modal
   breadth belongs to Tasks 23/26/27 and the frozen API ledger.
3. Create one queue per Windows thread, including thread messages without an
   HWND. Preserve `GetMessage`'s positive/zero/-1 outcomes, WM_QUIT's code,
   PM_NOREMOVE vs PM_REMOVE and filter behavior. Create/destroy notifications
   run synchronously on the owner; failure rolls back the native window and
   handles. Avoid holding state locks across `WM_NCCREATE`/`WM_CREATE` callbacks.
4. Present a real initial clear buffer so a Wayland compositor can map the
   window, even before Task 24 provides guest GDI. Process configure events and
   close requests; `WM_CLOSE` is not unconditional process termination.
5. Build an SDL-free Windows fixture with a custom class/WndProc, known message
   assertions, visible window, close handling and clean shutdown. Verify the
   native SDL driver is `wayland`; an XWayland window is a failing profile.

**Validation:** direct focused fixture run under native Wayland plus Windows
behavior capture; mock tests for class/HWND reuse, bad pointers, failed create,
two queues and quit. Record actual mapped-window evidence, not just construction.

**Completion items**

- [x] An SDL-free guest creates and closes a visible native Wayland window.
- [x] Class, callback, queue, quit and failed-creation semantics have conformance evidence.
- [x] New DLL is included in build, import/export/base checks and API bookkeeping.

Execution record
Owner / agent / session: Codex gpt-6.1-sol; Task 04 working-tree implementation session, continued 2026-11-08.
Claimed UTC: 2026-11-08 10:40:55 UTC (existing claim retained; no second claim).
Starting branch, HEAD and worktree changes: master at 3f893b2c42775282bb567640fde87ec7b28edb7e. Earlier claim started clean; this continuation verified only this document was modified. No branch/commit/stash/reset/push/remote/credential operations performed.
Dependency evidence checked: Task 03 [DONE], D230–D232 and docs/m9-evidence/task03.json; the current owner, registered callbacks, explicit Win64 frame, private decoders and guest build contracts were inspected through Codegraph. Task 03's callback/video conformance cases were rerun successfully.
Decision entries and scope-ledger rows: D233 (user32 base/export/private call 83), D234 (generation IDs), D235 (queues and synchronous lifetime), D236 (SDL surface presentation), D237 (SDL's GLES2 surface dependency, discovered by actual failure). All 18 new exports belong to T04 in the frozen docs/m9-api-scope.tsv; exact scope rules move only these 18 to M9. Other user32 rows stay later/missing. API status is partial, never tested/full completion; api/STATUS.md was regenerated with api-status --write for those rows, aggregate counts and private gateway row 83 only.
Changed files / exported APIs: new guest-dlls/user32/{Cargo.toml,build.rs,exports.def,src/lib.rs}; nt-types/window.rs, nt-abi/window.rs and Local call 83 integration; nt-layer/{windows,messages}.rs; runtime/windows.rs, dispatch state/tests and thread shutdown; platform/video.rs and service; sys/sdl.rs; guest workspace/lock and xtask binary-base table; SDL build option and the two existing CI SDL package lists; docs/abi.md, decisions.md, dependencies.md, this record and docs/m9-evidence/task04.json; tests/guest-progs/{m9_window.c,minwine_user32.def} and tests/conformance/m9_window/case.txt. Exports: RegisterClassExW, UnregisterClassW, CreateWindowExW, DefWindowProcW, DestroyWindow, ShowWindow, PostMessageW, PostQuitMessage, PeekMessageW, GetMessageW, TranslateMessage, DispatchMessageW, GetWindowLongPtrW, GetWindowLongW, SetWindowLongPtrW, SetWindowLongW, GetClassLongPtrW, GetClassLongW.
Commands, exit codes and log paths: target/m9/task-04/commands.jsonl retains the exact commands, UTC times, exits and SHA-256 of each log. Final command results and capture hashes are retained durably in docs/m9-evidence/task04.json. Every required command passed (exit 0); default conformance passed 145 cases and the three M9 cases passed explicitly. The command table below gives each final log. Codegraph context/search/node/explore were used first and throughout navigation. Its explore omitted requested service/sys/wire/build bodies or returned unrelated files; node cannot resolve qualified file paths and gives only struct/constant outlines; macro-generated Sysno and dll_entry were absent. Focused rg -n reads filled only those omitted declarations/integration details under the user's explicit fallback. No broad source search replaced Codegraph.
Windows / compositor / hardware evidence and exact versions: physical COSMIC Wayland desktop (cosmic-comp and xdg-desktop-portal-cosmic 1:1.11.0-1.1), Linux 7.3.1-1-cachyos x86-64, linked SDL 3.4.20 confirmed by doctor JSON and pinned pkg-config (the system pkg-config separately reports 3.4.18 and was not linked). WAYLAND_DISPLAY=wayland-1, XDG_RUNTIME_DIR=/run/user/1000. Native run: env WAYLAND_DEBUG=1 timeout 30s target/debug/minwine run --prefix target/m9/task-04/prefix --system32 target/guest/system32 target/guest-progs/m9_window.exe --capture, exit 0, target/m9/task-04/window-final.log. It reports SDL video driver: wayland, xdg_surface configure/ack, non-null wl_buffer attachment and commit, wl_surface enter(wl_output), frame callback, and m9 window: pass. COSMIC backend Screenshot call returned response 0; screenshot target/m9/task-04/window-final.png visibly shows the clear window. grim absent; cosmic-screenshot frontend timed out (124), so capture used org.freedesktop.impl.portal.desktop.cosmic Screenshot noninteractively; exact call/result in screenshot-final.log. No X11 fallback or minwine raw Wayland calls. Raw logs/images remain local under target; compact metadata/excerpts/hashes are in task04.json. Native Windows execution/capture is unavailable here and is NOT claimed; the same SDL-free fixture is portable to Windows for that capture.
Benchmark baseline and result, if applicable: none; no performance claim. No math-reference suite was run.
Remaining limitations / external blockers / follow-up owners: the semantics item is evidenced by the WinBoat run of 2026-11-09 recorded below (`docs/m9-evidence/task04-windows/`). The Task 04 validation list has not been rerun since the queue change in D240, and the validation list was rerun after it (see the rerun paragraph below). Linux self-checks and deterministic mocks pass but do not replace the Windows run. Tasks 23–27 retain sent/modal messages, controls/ANSI, GDI/paint, monitor/focus/clipboard and keyboard breadth; these are not exported as success stubs. Callback modules retain D232's process-lifetime pin. Known fuzz CI SDL setup and non-root container configure problems were not addressed. Initial SDL construction/semantic-only exit 0 did not prove mapping: window-initial.log had no buffer and a framebuffer error; D237 enabled SDL's GLES path, then cargo clean -p sdl3-sys refreshed its cached native archive before relinking. A first workspace test run failed only on base-table order; order was corrected and the full workspace tests and CI rerun successfully. The initial fixture build's unused counter warning was corrected with an assertion; no failing run is reported as a pass.
Finished UTC and final revision or working-tree diff hash: session finished 2026-11-08 11:08:38 UTC; task remains [PROGRESS]; the working tree was later committed as `038b291` on `master` (on `origin/master`). Implementation working-tree SHA-256 (sorted non-doc changed paths + NUL + bytes + NUL, including new files): 4479e73fc75937a411b9dfead835bf444d059e5fb596213b15cd28a48d2e7ff7. Paths and per-command/capture integrity hashes are in docs/m9-evidence/task04.json.

Windows semantics evidence (2026-11-09): the unmodified fixture (`tests/guest-progs/m9_window.c`, with the drain before its quit check, SHA-256 `30a85f2cb344b7318f0a01f28935f8d37439f580d7ed5933862a4de6724125a0`) ran in a WinBoat Windows VM. Build from `ver`: `10.0.26300.9457`; registry `CurrentBuild` 26300, `UBR` 0x24f1. stdout `m9 window: pass`, exit 0, stderr empty. Files, hashes and the runner: [`docs/m9-evidence/task04-windows/`](../m9-evidence/task04-windows/README.md). The quit-rule probes behind D240 are in `tests/guest-progs/m9_queue_rules.c`, `m9_queue_followup.c` and `m9_window_queue.c`. The GitHub Windows Server 2025 runs that hung before the drain are [42670207909](https://github.com/enri1196/minwine/actions/runs/42670207909) and [42674265865](https://github.com/enri1196/minwine/actions/runs/42674265865). Decision recorded: D240 (`docs/decisions/D240-hold-wm-quit-behind-pending-messages-m9-task-04.md`).

Validation rerun after D240 (2026-11-09): `cargo fmt --all -- --check`, `cargo clippy --workspace --all-targets -- -D warnings`, `cargo test --workspace` (35 suites), `cargo xtask guest-dlls --release`, `check-guest-binaries`, `guest-progs`, `check-lints`, `check-guest-unsafe`, `check-platform-deps`, `check-nt-layer-deps`, `api-status --check`, `api-status --strict`, `decisions --check`, `conformance` (145 ok), focused `conformance m9_window m9_callback_abi m9_platform_video` (ok), `ci --without-math-reference` (exit 0), and `minwine run` of `m9_window.exe --capture` on the Wayland session (`m9 window: pass`, exit 0). All exited 0. Logs were kept outside the repository, under the session scratchpad.

Final validation (all commands run from /home/enrico/Projects/minwine):

| Command | Exit | Log |
|---|---:|---|
| `cargo fmt --all -- --check` | 0 | `target/m9/task-04/fmt-final.log` |
| `cargo clippy --workspace --all-targets -- -D warnings` | 0 | `target/m9/task-04/clippy-final.log` |
| `timeout 1200s cargo test --workspace` | 0 | `target/m9/task-04/workspace-tests-complete.log` |
| `cargo xtask guest-dlls --release` | 0 | `target/m9/task-04/guest-dlls-final.log` |
| `cargo xtask check-guest-binaries` | 0 | `target/m9/task-04/guest-binaries.log` |
| `cargo xtask guest-progs` | 0 | `target/m9/task-04/guest-progs-verified.log` |
| `timeout 900s cargo xtask conformance` | 0 | `target/m9/task-04/conformance.log` |
| `cargo xtask check-lints` | 0 | `target/m9/task-04/check-lints.log` |
| `cargo xtask check-guest-unsafe` | 0 | `target/m9/task-04/guest-unsafe.log` |
| `cargo xtask check-platform-deps` | 0 | `target/m9/task-04/platform-deps.log` |
| `cargo xtask check-nt-layer-deps` | 0 | `target/m9/task-04/nt-layer-deps.log` |
| `cargo xtask api-status --check` | 0 | `target/m9/task-04/api-check.log` |
| `cargo xtask api-status --strict` | 0 | `target/m9/task-04/api-strict.log` |
| `timeout 1800s cargo xtask ci --without-math-reference` | 0 | `target/m9/task-04/ci.log` |
| `timeout 60s cargo xtask conformance m9_window m9_callback_abi m9_platform_video` | 0 | `target/m9/task-04/focused-conformance-final.log` |
| `env WAYLAND_DEBUG=1 timeout 30s target/debug/minwine run --prefix target/m9/task-04/prefix --system32 target/guest/system32 target/guest-progs/m9_window.exe --capture` | 0 | `target/m9/task-04/window-final.log` |

Mapped-window evidence: `window-final.log` SHA-256 `6693368fc1f8e0414afa0576eeefd689daaec986745e00ce30b1e827306a0683`; COSMIC screenshot `window-final.png` SHA-256 `f8c04bfc7b7a8aea4309309c764d22f87a9a74987581df1df9190576832f3a34`. `task04.json` retains exact producing environment, command, exits and numbered protocol excerpts.

Follow-up record (D344, 2026-11-17): window state, window text, parents and class longs.

```text
Execution record
Owner / agent / session: Claude (follow-up session claude.ai/code/session_01YAtxoRZY8tXzWbx869oFu4), at the user's request of 2026-11-17 to implement every ledger row a done task left missing.
Claimed UTC: 2026-11-17 11:10 (Task 04 stays [DONE]; this is a follow-up, not a reopening).
Starting branch, HEAD and worktree changes: claude/charming-davinci-9w1s94 at 870a257, clean.
Dependency evidence checked: D233-D236, D240, D329-D334, D336, D337, D341 (none amended by this work); Task 23's record (window text left to Task 04).
Decision entries and scope-ledger rows: D344 (docs/decisions/D344-m9-task-04-follow-up-window-state-text-parents-and-class-longs.md). Rows: user32 IsWindow, GetParent, SetParent, EnableWindow, IsWindowEnabled, IsWindowVisible, GetWindowTextW, SetWindowTextW, GetWindowThreadProcessId, SetClassLongW, SetClassLongPtrW (all M9-bounded, target later); companions GetWindowTextA, SetWindowTextA, GetWindowTextLengthW/A, SetClassLongA, SetClassLongPtrA (POST rows, status lines added).
Changed files / exported APIs: guest-dlls/user32 (state.rs new; lib.rs DefWindowProc text messages, CreateWindowEx/DestroyWindow last error; proc.rs w_copy; exports.def +17), crates/nt-types/src/window.rs (ops 90-93, query and text selectors), crates/nt-layer/src/windows.rs (Window.text, wide_units, text_for, set_class_long, set_class_proc, enable), crates/runtime/src/windows.rs (query_window, window_text, set_parent, CLASS_LONG set), crates/platform/src/video.rs and service.rs (Title command), crates/sys/src/sdl.rs (set_title), docs/abi.md, api/status.txt, api/STATUS.md, docs/m9-api-scope.tsv; tests/guest-progs/m9_wnd_state_probe.c, m9_wnd_state.c, m9probe.h, probecmp.h; tests/conformance/m9_wnd_state{,_probe}.
Callers of shared functions edited (Codegraph MCP unavailable in this session; callers found with Grep): user32 default_proc (DefWindowProcW, DefWindowProcA), create (CreateWindowExW, CreateWindowExA), DestroyWindow (programs, default_proc's WM_CLOSE, create's WM_CREATE rejection); runtime window_call (window_request); platform video::Command::run (the service owner), Client::submit (every platform request).
Commands, exit codes and log paths: target/m9/task-04/followup/exits.txt: cargo test -p nt-layer --lib windows 0 (nt-layer-windows-tests.log); cargo test -p runtime --lib dispatch::tests::windows 0 (runtime-windows-tests.log); cargo xtask conformance m9_wnd_state m9_window m9_msg m9_gdi 0 (conformance.log; headless Weston 13.0.0 as the compositor: cosmic-comp, D238's nested compositor, is not installed here, so m9-check nested-wayland was not run); cargo xtask m9-check --profile native-windows m9_wnd_state 0 (m9-check-native.log).
Windows / compositor / hardware evidence and exact versions: m9-inherit-windows on windows-2025, Windows Server 2025 24H2 build 10.0.26100.33674: probe r1 run 44077468717 from 8699809 (docs/m9-evidence/task04-wnd-state-probe-r1-windows; no SHA256SUMS, the run failed at another probe), probe r2 run 44079918869 from 6a56425 (task04-wnd-state-probe-r2-windows, the fixture's embedded expectations), probe r3 and fixture r1 run 44082599385 from a080bbb (task04-wnd-state-probe-r3-windows, task04-wnd-state-r1-windows: m9 wnd state: pass, exit 0). Run 44081750620 was cancelled before it built (the fixture was not pushed yet) and produced nothing.
Benchmark baseline and result, if applicable: not applicable.
Remaining limitations / external blockers / follow-up owners: 32-bit-truncated HWNDs are not windows here (D234's marker); the desktop window has no owner (ids 0); SetParent only to the desktop, without Windows' hide/show, real parents refused (Task 26); no child or owned windows, so GetParent is 0 and IsWindowVisible walks no ancestors (Task 26); cursor and icon class values must be 0 until Task 26 makes cursor and icon objects; disabling the focus window moves no focus (Task 26); the menu-name copy lives as long as the process.
Finished UTC and final revision or working-tree diff hash: 2026-11-17 12:40, the commit that adds this record.
```

### Task 05 [DONE] — Build M9 evidence profiles and choose the first real target set

**Decision (D238):** the nested compositor for test profiles is cosmic-comp, to be verified on a spare VT or session before first use.

**Dependencies:** 04. **Primary files:** `xtask/src/{conformance,oracle,corpus,guest}.rs`;
`tests/conformance`, `tests/windows-probes`, new `tests/targets/manifest.txt`;
`docs/m9-validation-matrix.md`, proposed `docs/m9-target-runs.md`.

**Implementation instructions**

1. Extend case metadata with explicit host profiles/capabilities: unit/mock,
   no-display, nested native-Wayland, physical desktop, controller, audio
   loopback and native Windows. Retain lossless argv/fixture staging, hashes,
   stdout/stderr/status/file effects, bounded timeouts and process-tree cleanup.
   Feature absence is reported separately from failure and is not a CI pass for
   a required release profile. Keep M9 cases explicit while `IMPLEMENTED = 8`.
2. Add proposed `cargo xtask m9-check --profile <name>` and `targets` interfaces,
   versioned result schemas and environment manifests. Run disposable nested
   compositors/sinks only inside owned test directories. Never send test input
   to the user's ordinary desktop or capture unrelated applications.
3. Capture Windows message/order/error observations with source revision and
   OS build. Deterministic outputs should assert relations, not print HWNDs,
   timestamps or synthetic global screen coordinates. Specify which tests can
   use Wine goldens and which require native/self-checking evidence.
4. Following plan §5.2, present concrete freely obtainable x64 non-3D program
   candidates to the user, including versions, hashes, licenses, imports, expected
   UI interactions and Proton result. Record the user's selected two or more
   programs and their exact scripts in a D entry. Do independent harness/native
   fixture work while that selection is pending. Do not silently download,
   replace or select paid/local-only targets.

**Validation:** case-parser/report tests for skip/fail/timeout distinction,
process-leak cleanup and deterministic replay; run Task 04 through the harness.

**Completion items**

- [x] M9 profiles and evidence artifacts are reproducible and machine readable.
- [x] Missing real-display/device/Windows evidence cannot be mislabeled as passing.
- [x] At least two real GUI target programs and their intended end states are user-selected (D242: Notepad++, SumatraPDF, Chocolate Doom, OpenTTD).

Execution record
Owner / agent / session: Claude Code agent session, 2026-11-10.
Claimed UTC: 2026-11-10 (claimed at the start of implementation; Task 04 [DONE]).
Starting branch, HEAD and worktree changes: master at 092e4f6, clean worktree.
Dependency evidence checked: Task 04 [DONE] with D240 and `docs/m9-evidence/task04-windows/`; D238 (cosmic-comp, nested operation unverified).
Decision entries and scope-ledger rows: D241 (`docs/decisions/D241-m9-host-profiles-result-schema-and-native-evidence-replay-m9-task-05.md`). No scope-ledger row (Task 05 owns none). No target is selected and no D entry records a selection.
Changed files / exported APIs: no export. New `xtask/src/m9check.rs` (`m9-check`, profiles, `minwine-m9-results/1`, `minwine-m9-environment/1`, `minwine-m9-observation/1`, owned compositor start, native evidence replay) and `xtask/src/targets.rs` (`targets`, manifest checks, run by `ci`); `xtask/src/oracle.rs` (`profiles`, `release-profiles`, `windows-evidence` case keys); `xtask/src/conformance.rs` (own process group per run, leftovers found by group and working directory, killed by exact PID; runner reusable with an output directory and host environment); `xtask/src/bench.rs` (a test that left a `sleep` behind now kills it, found by the new group check); `xtask/src/main.rs`; the three M9 `case.txt` files; `docs/m9-evidence/task04-windows/observation.txt`; `docs/m9-evidence/task05/native-windows-m9_window-results.json`; `tests/targets/manifest.txt` (8 candidates); `docs/m9-target-runs.md`; `docs/m9-validation-matrix.md` §3.1a, §3.1b, §8. `IMPLEMENTED` stays 8.
Commands, exit codes and log paths: `timeout 900 cargo test -p xtask` 0 (89 tests, incl. parser, skip/fail/timeout verdicts, group-leak cleanup, owned-compositor cleanup with stand-in scripts, native replay pass/fail/hash/build mismatch and byte-identical re-render); `cargo clippy -p xtask --all-targets -- -D warnings` 0; `cargo xtask m9-check --profile native-windows m9_window` 0, verdict pass, execution recorded, re-run byte-identical (`cmp`); `m9-check --profile no-display` 0 (m9_callback_abi pass, local); `m9-check --profile unit-mock` 0 (xtask, nt-layer, platform); `m9-check --profile nested-wayland` 1, verdict incomplete, both cases skip-feature-absent (compositor not started without --start-compositor); `m9-check --profile physical-desktop` 1, incomplete, not-run; `m9-check --profile audio-loopback` 1 (no case declares it); `cargo xtask targets --check` 0 (8 entries, 0 selected); `timeout 900 cargo xtask conformance` 0 (145 ok, M9 cases skipped as before); `cargo xtask conformance m9_window m9_callback_abi m9_platform_video` 0; `cargo xtask m9-host-check` 0; `cargo xtask decisions --check` 0; `timeout 1800 cargo xtask ci --without-math-reference` 0. Outputs under `target/m9/task-05/check/<profile>/`; command logs were kept in the session scratchpad.
Windows / compositor / hardware evidence and exact versions: no new native run. The Task 04 WinBoat run (10.0.26300.9457) is replayed through the new schema; its source revision 092e4f6 is inferred (stated in `observation.txt`). cosmic-comp was not started: its nested mode is unverified (D238). Host Linux 7.3.1-1-cachyos, COSMIC Wayland session.
Benchmark baseline and result, if applicable: none.
Remaining limitations / external blockers / follow-up owners: completion item 3 is blocked on the user's selection of two or more programs from `docs/m9-target-runs.md`; the selection and scripts then go into a D entry and the chosen manifest entries become `selected`. The first `--start-compositor` run must happen from a spare VT or session (D238). audio-loopback has no owned sink until Task 31. Target execution (`targets run`) is Task 45's.
Selection: D242 (user, 2026-11-10) selects Notepad++, SumatraPDF, Chocolate Doom and OpenTTD; their manifest entries are `selected`. Remaining work for these targets belongs to Task 45 (runner) and the Proton comparison (plan §5.2). Finished UTC and final revision: the commit that adds this record on master.

### Task 06 [DONE] — Extend the existing userspace engine and define unified NT waits

**Dependencies:** 05. **Primary files:** `crates/nt-layer/src/{sync,waits,handles,threads}.rs`;
`crates/sys/src/futex.rs`; `crates/gateway`, runtime wait integration.

**Implementation instructions**

1. Retain `Engine` as the production implementation under D69. Reuse the
   completed ntsync evaluation and its available benchmark evidence; do not
   require another backend selection exercise. Extend the current object/waiter
   model only where M9 needs it. Preserve event types, semaphore overflow,
   recursive mutexes, owner death/abandonment, timeout/status mapping,
   duplicate-handle validation, cancellation and atomic wait-all. Existing
   WaitOnAddress/SRW/critical-section fast paths also remain in place.
2. Define a wait-set adapter for runtime notifications: message queues,
   completion-port packets, process/thread exit and timers provide engine event
   state with generation/sequence tracking. Readiness observation must not
   prematurely consume a semaphore or auto-reset event.
3. Add an alert/cancel channel separate from ordinary object readiness. Ensure
   an APC wake, process shutdown and signal-and-wait cannot lose a wake or
   expose a half-acquired wait-all. Preserve lowest-index selection required by
   the Windows wait contract; document fairness only to the extent established.
4. Keep the existing thread-parking primitives. A new futex_waitv path belongs
   to Task 44 only for a demonstrated M9 notification need; it is not a required
   engine rewrite. Never replace NT acquisition with independently polling each
   fd/word. Keep the main NT mutex released while blocking. Extend Codegraph
   impact coverage to the existing 62-symbol surface and newly added users.

**Validation:** preserve the recorded performance baseline and run focused
before/after checks for changed paths, rather than reopening the prior backend
evaluation. Run the engine's own suites (the ntsync device is no longer used, D239). Add randomized
operation histories; 1,000-repeat event/mutex/wait-all/abandonment races; forced
close, cancellation and shutdown. Compare supported cases on native Windows.

**Completion items**

- [x] The existing userspace engine and fast paths remain production, with no M6 semantic or measured performance regression (the record below: M6 cases pass, A/B within run-to-run variation).
- [x] Mixed readiness, cancellation, wait-all and owner death have stress evidence (`sync/tests/stress.rs`, `gateway/src/tests/waits.rs`, `m9_wait_races`).
- [x] Production needs no kernel sync device; the engine's own suites and Windows conformance cases carry the evidence (D239). Native Windows run of `m9_wait_races`, 2026-11-10, Windows 10 26300.9457: pass, exit 0 (`docs/m9-evidence/task06-windows/`, replayed by `m9-check --profile native-windows m9_wait_races`); this closes the item deferred by D244.

Execution record
Owner / agent / session: Claude Code agent session, 2026-11-10.
Claimed UTC: 2026-11-10T08:14Z (Task 05 [DONE] with D241/D242).
Starting branch, HEAD and worktree changes: master at 8ffd95d, clean worktree.
Dependency evidence checked: Task 05 [DONE]; D69 (amended by D239), D219 (amended by D239), D239, D110, D72/D75 (cancellation and parking), D234, D235, D241.
Current model (before any change): `crates/nt-layer/src/sync.rs` `Engine` keeps every object and waiter behind one engine mutex, separate from the NT-layer mutex; `waits.rs` resolves handles to `SyncObject` clones under the NT-layer lock and returns `Blocking::Wait(WaitOp)`, which `InProcessGateway::run` runs after dropping that lock. Waiters queue FIFO per object (wait-all queue tried before wait-any on each change); the signaller dequeues a satisfied waiter, applies the state change under the engine lock and publishes `index|abandoned` in the waiter's outcome word; a waiter polls that word for 2 µs on a multiprocessor before sleeping on its own condvar (D110). Wait-all acquires every object in one step under the lock. Mutex owner is the Windows TID; `abandon(tid)` (thread exit, `end_others`) kills its mutexes. Cancellation is a sticky per-owner flag (`cancel`, `cancel_all` at `NtTerminateProcess(NULL)`, D72); the cancelled waiter dequeues itself when it next runs. Timeouts: relative on the monotonic clock, absolute on system time re-checked every 250 ms; `waits::timeout` maps `LARGE_INTEGER`, `WaitOp::run` maps `Woken`/`Timeout`/`Cancelled` to `STATUS_WAIT_0+i`, `STATUS_ABANDONED_WAIT_0+i`, `STATUS_TIMEOUT`, park. Duplicates in a wait-all are `STATUS_INVALID_PARAMETER_MIX` (NT layer) / `Invalid` (engine). `NtSignalAndWaitForSingleObject` signals under the NT lock, then waits later as a separate engine operation. Fast paths outside the engine: `NtAlertThreadByThreadId`/`NtWaitForAlertByThreadId` on a per-thread futex word (`runtime/src/threads.rs`, `sys::futex`), which WaitOnAddress, SRW locks and critical sections use in ntdll.
Decision entries and scope-ledger rows: D243 (`docs/decisions/D243-m9-task-06-unified-nt-wait-contract-readiness-sources-and-alert-channel.md`): the wait contract, readiness sources, the alert channel, atomic signal-and-wait and dequeue-on-cancel. Ledger rows owned by T06 (10, all `tested` since M6, unchanged): WaitForSingleObject/WaitForMultipleObjects in kernel32, kernelbase and api-ms-win-core-synch-l1-*; Nt/ZwWaitForSingleObject and Nt/ZwWaitForMultipleObjects in ntdll. No export or status change.
Changed files / exported APIs: no export. Commits 5b9a3d4 (claim, D243), 5475f1b (engine), 2d8c171 (tests), ee85cb4 (fixture, abi.md), then this record. `crates/nt-layer/src/sync.rs`: `ReadySource`/`Readiness` (generation, `notify`/`observe`/`consume`/`close`), `Engine::{alert, take_alert, observe, ready_source, wait_with}`, `WaitSpec`, `Signal`, `SyncError::Alerted`; `cancel`/`cancel_all` dequeue the cancelled waiters under the engine lock; the outcome word carries alerted/cancelled. `crates/nt-layer/src/waits.rs`: `WaitOp::{new, add_ready}`, `alertable` and `signal` fields, `Alerted` maps to `STATUS_ALERTED`; `signal_and_wait` checks handles/access under the NT lock and signals inside the engine wait. `crates/nt-layer/src/lib.rs`: the lock wait uses `WaitOp::new`. Tests: `crates/nt-layer/src/sync/tests.rs` (5 new), `crates/nt-layer/src/sync/tests/stress.rs` (model histories, concurrent histories, 9 races), `crates/gateway/src/tests/waits.rs` (forced close, signal-and-wait pulse, signal errors, shutdown). Fixture `tests/guest-progs/m9_wait_races.c` and case `tests/conformance/m9_wait_races` (`oracle = no`, profiles no-display native-windows). `docs/abi.md` "M9 unified NT waits (D243)". Unchanged: `crates/sys/src/futex.rs`, the runtime's alert-by-thread-id fast path, `nt-abi` (the `Alertable` flag is still dropped; Task 07).
Codegraph impact: `SyncBackend` 60 symbols at depth 3 (42 at depth 2 before the change; the plan's 62 counted the removed ntsync tests), `wait_with` 62, `WaitOp` 17, `ReadySource` 16. Gap: Codegraph does not resolve method calls through fields (`b.engine.abandon`, `self.engine.cancel_all`) and listed neither `sync/tests/stress.rs` nor the gateway tests; those callers were found with a text search (`threads.rs` exit_current/end_others, `lib.rs` terminate_process).
Commands, exit codes and log paths: `timeout 900 cargo test -p nt-layer` 0 (126 passed; the 27 engine tests 5 more times, all pass, about 3.2 s each); `timeout 900 cargo test -p gateway` 0 (11 + 2); `timeout 900 cargo test -p runtime` 0 (83); `timeout 900 cargo clippy -p nt-layer -p gateway --all-targets -- -D warnings` 0; `cargo fmt --all --check` 0; `timeout 900 cargo xtask conformance` 0: 145 ok, 0 failed, 4 skipped (the `since = M9` cases, by design while `IMPLEMENTED = 8`); `cargo xtask conformance m9_wait_races` 0 (ok); `cargo xtask conformance --repeat 3 ntdll_sync k32_threads k32_locks m6_selfcheck m9_wait_races` 0; `cargo xtask m9-check --profile no-display m9_wait_races` 0 (pass); `timeout 300 cargo xtask targets --check` 0; `timeout 300 cargo xtask decisions --check` 0 (243 entries); `cargo xtask check-nt-layer-deps` 0; `cargo xtask check-lints` 0. Histories: seeds 1..=256, 2,000 steps each, against the model (`SYNC_HISTORY_SEED=<n>` replays one); concurrent histories seeds 1..=32, 4 threads × 400 operations. Races at 1,000 repeats each, all passing: event set vs queueing waiters, mutex exclusion and recursion, wait-all vs wait-any, abandonment (single and wait-all), alert vs signal, cancel vs release, signal-and-wait vs pulse, readiness notify vs consume, shutdown vs signals. Checks of the tests themselves: the gateway pulse test fails on the pre-change nt-layer (8ffd95d: the pulse is lost, 5 s timeout); a mutation (wait-any taking the highest index) fails the model at seed 1, step 60. The shutdown-dequeue gateway test passes on the old engine too (the old waiter dequeued itself within microseconds), so the cancel-vs-release race carries that evidence. Logs: `target/m9/task-06/` (`conformance.log` sha256 9dc01e7d9c3553ec…).
Windows / compositor / hardware evidence and exact versions: no native Windows run; none is possible from this machine. `m9_wait_races` passes under minwine and under Wine 11.21 (run directly with `wine`, default prefix, all five families ok). The alert-vs-object precedence follows the NT kernel order from the literature and is unverified natively (Task 07's native APC fixture must confirm it). Host Linux 7.3.1-1-cachyos.
Benchmark baseline and result, if applicable: `cargo xtask bench --engines minwine --warmups 3 --samples 15 event-ping-pong critical-section critical-section-contention srw-contention nt-query`, ns-per-op medians (IQR). Before (8ffd95d, `bench-before.log`): event-ping-pong 958.2 (19.5), critical-section 8.135, critical-section-contention 34.49, srw-contention 30.75, nt-query 128.1 (0.38). After (2d8c171, `bench-after.log`): 975.8 (29.1), 8.129, 32.27, 30.86, 132.3 (0.45). nt-query takes no changed path, so the same workloads ran alternately in the same tree (`--samples 20`, base = 8ffd95d's `crates/nt-layer/src` and `gateway/src/lib.rs`): base 965.6 / 1000.4, change 985.1 / 1002.8 for event-ping-pong (paired +2.0% and +0.2%, IQR 18–41); nt-query base 128.6 / 143.7, change 131.5 / 131.3; critical-section 8.14/8.16 vs 8.14/8.13; contention and SRW unchanged within IQR. A base rebuilt in a scratch worktree measured nt-query 149.4 and event-ping-pong 985.1. Conclusion: the differences are within run-to-run and build-to-build variation; no regression is measured. The waiter's hot path gains only the outcome-word decode and an `alertable &&` test. Logs `bench-*.log`, `ab-*.log`; run directories under `target/bench/`.
Remaining limitations / external blockers / follow-up owners: blocker for [DONE]: the native Windows run of `m9_wait_races` (profile native-windows, a release profile of the case) and the native comparison the validation asks for. Follow-ups by owner: Task 07 decodes `Alertable`, queues APCs, calls `Engine::alert`/`take_alert`, maps an alerted wait to `STATUS_USER_APC` and confirms the alert-vs-object order natively; Tasks 08/12/14/23 create `ReadySource`s for timers, ports, process exit and queues and append them with `WaitOp::add_ready`; Task 13 adds cross-process shared state (D219); a `futex_waitv` notification path stays Task 44's.
Finished UTC and final revision or working-tree diff hash: 2026-11-10T08:41Z; the commit that adds this record on master. Closed as [DONE] under D244: the native Windows run of `m9_wait_races` is deferred, not evidence.

Native Windows evidence (2026-11-10, WinBoat VM, 10.0.26300.9457): `m9_wait_races` passed with exit 0 and its six relations held. This closes the native run that D244 deferred; no Wine run is used as evidence. Folder: `docs/m9-evidence/task06-windows/`.

Contract change after the Task 07 native run: the D243 order "objects first, then a pending alert" no longer holds for user APCs. Queued user APCs now end an alertable wait before any object is tried, and the wait takes nothing (D247, `docs/decisions/D247-m9-task-07-a-pending-apc-wins-over-a-signalled-object-in-an-alertable-wait-amends-d243.md`); an object still wins over a pending `NtAlertThread` alert. `m9_wait_races` uses no alertable wait and is unchanged.

### Task 07 [DONE] — Implement user APC queues and alertable waits

**Dependencies:** 06. **Primary files:** runtime thread/dispatch state;
`crates/nt-{types,abi,layer}`; `guest-dlls/ntdll`;
`guest-dlls/kernelbase/src/{sync,thread}.rs`.

**Implementation instructions**

1. Implement `NtQueueApcThread`, its guest dispatcher, `QueueUserAPC`, and
   alertable `SleepEx`, `WaitFor*Ex`, `SignalObjectAndWait` paths in the ledger.
   Keep ordinary user APCs distinct from internal alert-by-thread-id machinery.
2. Store APC entries in the target Windows thread with retained routine/module
   lifetime as required; wake alertable waits atomically. Deliver on that target
   thread's guest stack using Task 03. An arbitrary reactor or SDL worker must
   never execute the callback instead.
3. Specify ordering, reentrancy, nested alertable calls, pending APCs before a
   wait, wait completion vs APC race, thread-start delivery if supported, and
   callback exceptions. Return the correct `STATUS_USER_APC`/`WAIT_IO_COMPLETION`.
4. Teardown must stop delivery after thread exit and release queued state.
   Support pending completion/timer APC producers through a typed internal API;
   no guest function pointer is stored as an unchecked host callable.

**Validation:** native Windows fixture verifies TID, arguments and alertability;
non-alertable wait never runs queued APC; 1,000-repeat enqueue/wait/exit race;
exception/register-preservation callback test.

**Completion items**

- [x] APCs execute only on the intended Windows thread at valid delivery points. Native Windows run r3 (2026-11-10, Windows 10 26300.9457): `m9_apc` passes, covering the target thread, non-alertable waits, order, outcomes (APC before a signalled object, D247), thread start, errors, exception, registers, alert (D248) and the exit race; `docs/m9-evidence/task07-r3-windows/`. Earlier runs are kept: r1 failed (`task07-windows`), r2 failed only the `NtTestAlert` status (`task07-r2-windows`). The sixth run r6 (2026-11-10, same VM, built from 9ee7d94) passes `m9_apc` again (`docs/m9-evidence/task07-r6-windows/`).
- [x] Alertable outcomes, nested delivery, exception and exit behavior are tested (`nt_layer::tests::m6` APC tests, `runtime::dispatch::tests::apc`, `gateway::tests::apc` 1,000-repeat race, `m9_apc`, `m9_apc_unhandled`; under minwine).
- [x] I/O and timer tasks can queue callbacks without depending on their implementations (`NtLayer::queue_user_apc_to(tid, UserApc)`, tested in `nt_layer::tests::m6`; delivery is the runtime's, D245).

Execution record
Owner / agent / session: Claude Code agent session, 2026-11-10.
Claimed UTC: 2026-11-10T11:09Z (Task 06 [DONE] under D244, which also unblocks this task).
Starting branch, HEAD and worktree changes: master at d82bc75, clean worktree.
Dependency evidence checked: Task 06 [DONE] (D243, D244); D230–D235 (callback bridge, registration lifetime, Windows-thread ownership); D52, D72, D79 (nested guest calls, park at exit, host exception boundary).
Current model (before any change): the runtime keeps a `ThreadInfo` per guest thread in its `ThreadTable` (tid, TEB, park state, the `NtAlertThreadByThreadId` futex word); each host thread running guest code has a thread-local `Current` with its gateway, `CallCtx` and `GuestCaller` (`SysCaller`). The NT layer keeps its own `ThreadObject` per Windows thread (tid, exit event, start gate, `ThreadState`), reached through handles; `exit_current`, `end_others` and `kill_unstarted` retire it. The Task 03 bridge: `Runtime::register_callback(module, entry)` takes the loader lock then the module table, requires the entry in a loaded non-synthetic image, pins that module (D232) and binds a `CallbackContext` to the calling thread's `Current`; `CallbackContext::invoke` refuses another thread or a detached context and calls `GuestCaller::call`, which runs the entry on that thread's guest stack below the gate caller's frame (`sys::gate::call_nested_frame`, callee-saved state preserved, at most 16 deep) or at the stack top outside a gate call (`enter_frame`). Task 04's `callback_at` registers a WndProc this way. The Task 06 alert channel: `Engine::alert(owner)` ends that owner's queued alertable waits with `Alerted`, else leaves one pending bit; `take_alert` consumes it; `wait_with` tries the objects before a pending alert; `WaitOp::run` maps `Alerted` to `STATUS_ALERTED`, but `WaitOp.alertable` is always false. Where `Alertable` is dropped: `nt_abi::decode` for `NtWaitForSingleObject` (arg 1), `NtWaitForMultipleObjects` (arg 3) and `NtSignalAndWaitForSingleObject` (arg 2); `nt_abi::local::decode` for `NtDelayExecution` (arg 0), whose runtime handler sleeps with `std::thread::sleep`. kernelbase passes the flags; `SleepEx` always returns 0; `QueueUserAPC` and `NtQueueApcThread` are not exported.
Decision entries and scope-ledger rows: D245 (`docs/decisions/D245-m9-task-07-user-apc-queues-alertable-waits-and-delivery-through-the-callback-bridge.md`): queue on the NT-layer thread object with the engine alert kept in step, `NtQueueApcThread` as `Local` call 84, routine pinned in its image (D232) or `STATUS_NOT_SUPPORTED`, QueueUserAPC through a kernelbase dispatcher, three delivery points, FIFO and nested delivery through the callback bridge, precedence (unverified natively), exceptions at the D79 boundary, teardown, and what stays unexported. No other decision changes. Ledger (`docs/m9-api-scope.tsv`, regenerated with `docs/m9-ledger.awk`): T07 now owns 25 rows; `kernelbase.dll QueueUserAPC` is new (an export of a `noref` DLL), `NtQueueApcThread`, `ZwQueueApcThread`, `QueueUserAPC` (kernel32, kernelbase, api-ms-win-core-processthreads-l1-1-0) move from `missing` to `partial`; their targets stay `wontfix` (`M9-reopen-wontfix`) until the user confirms the reopening (`docs/m9-validation-matrix.md` §5, Task 47); the ledger now has thirteen such rows, where the Task 01 planning record (`docs/m9-validation-matrix.md` §5) lists twelve; kernelbase's `QueueUserAPC` is the new one. The regeneration also brought 20 Task 04 user32 rows up to the statuses Task 04 committed (`missing` to `partial`, target M9); no status of theirs was changed here. `SleepEx`, `WaitForSingleObjectEx`, `WaitForMultipleObjectsEx`, `SignalObjectAndWait`, `Nt/ZwDelayExecution`, `Nt/ZwWaitFor*` and `Nt/ZwSignalAndWaitForSingleObject` stay `tested` with the new tests added. `NtQueueApcThreadEx`, `NtAlertThread`, `NtAlertResumeThread` and `NtTestAlert` stay `missing` (D245).
Changed files / exported APIs: exports `ntdll!NtQueueApcThread`, `ntdll!ZwQueueApcThread`, `kernelbase!QueueUserAPC`, `kernel32!QueueUserAPC` (forwarder); syscall 84 `NtQueueApcThread` (`Local`, argc 5) in `docs/abi.md`. Commits 47054e7 (claim, D245), 0df44b8 (implementation), 58b8117 (host tests), 73a93cb (exports, status, ledger, abi.md), a1b7198 (fixtures), then this record. `crates/nt-types/src/syscall.rs` (84); `crates/nt-abi/src/{lib,local}.rs` (`Alertable` decoded as the low byte of the `BOOLEAN` for the three waits and the delay; `LocalRequest::QueueApc`); `crates/nt-layer/src/threads.rs` (`UserApc`, the per-thread FIFO, `push_apc`/`next_apc`/`drop_apcs`, exit paths), `waits.rs` (`alertable` passed through, `delay`), `lib.rs` (`queue_user_apc`, `queue_user_apc_to`, `next_user_apc`, `alertable_delay`); `crates/runtime/src/apc.rs` (new: `queue_apc`, `pin_routine`, `alerted`, `deliver_user_apcs`, `run_apc`), `callbacks.rs` (`pinned_callback`: a bridge context without the loader lock for an already pinned image), `dispatch.rs` (an alerted alertable NT wait delivers; alertable delay), `spawn.rs` (thread-start delivery); `guest-dlls/ntdll/src/stubs.rs`, `guest-dlls/kernelbase/src/{thread,sync,imports}.rs` (`QueueUserAPC` and its dispatcher; `SleepEx` returns `WAIT_IO_COMPLETION`), the three `exports.def`; `api/status.txt`, `api/STATUS.md` (generated); tests `crates/nt-abi/src/tests.rs`, `crates/nt-layer/src/tests/m6.rs` (4 APC tests), `crates/runtime/src/dispatch/tests/apc.rs` (5), `crates/gateway/src/tests/apc.rs` (the race); fixture `tests/guest-progs/m9_apc.c`, cases `tests/conformance/m9_apc` and `m9_apc_unhandled` (`oracle = no`, profiles no-display native-windows).
Codegraph: `push_apc` impact 4 symbols, `drop_apcs` callers `exit_current`, `end_others`, `kill_unstarted`; `WaitOp` impact 15 symbols (now including `delay`, `NtLayer::alertable_delay`, the runtime's `alertable_delay`). Gap: Codegraph does not resolve calls through `self` or through closure receivers (`self.alerted()`, `self.deliver_user_apcs()`, `nt.next_user_apc(..)`, `nt.queue_user_apc(..)`): `alerted` shows no callers. Those callers were found with a text search: `dispatch.rs` (`Runtime::dispatch` Broker branch, `alertable_delay`), `spawn.rs` (`run_thread`), `apc.rs`.
Commands, exit codes and log paths: `timeout 900 cargo test -p nt-types` 0 (4), `-p nt-abi` 0 (29), `-p nt-layer` 0 (130, incl. the 27 Task 06 engine tests, `cargo test -p nt-layer sync::` 0, 27), `-p gateway` 0 (12 + 2, incl. the Task 06 wait tests), `-p runtime` 0 (88); `timeout 900 cargo clippy -p nt-types -p nt-abi -p nt-layer -p gateway -p runtime --all-targets -- -D warnings` 0; `cargo clippy --workspace --all-targets -- -D warnings` 0; `cargo clippy --manifest-path guest-dlls/Cargo.toml --target x86_64-unknown-linux-gnu -p kernelbase -p ntdll -p kernel32 -- -D warnings` 0 (the whole guest workspace fails on existing user32 and ucrtbase lints, unchanged by this task); `cargo fmt --all --check` 0; `cargo xtask guest-dlls` 0, `check-guest-binaries` 0, `check-guest-unsafe` 0, `guest-progs` 0; `cargo xtask api-status --write/--check/--strict` 0; `timeout 3600 cargo xtask conformance` 0: 145 ok, 0 failed, 6 skipped (the `since = M9` cases, by design while `IMPLEMENTED = 8`; a first run under `timeout 900` was cut by the bound during the math cases, exit 124, nothing failed) (`target/m9/task-07/conformance.log`, sha256 75bc306c52392396…); `timeout 1200 cargo xtask conformance --repeat 3 m9_wait_races m9_apc m9_apc_unhandled m9_callback_abi ntdll_sync k32_threads k32_locks m6_selfcheck k32_pool` 0 (all ok); `cargo xtask conformance --repeat 20 m9_apc m9_apc_unhandled` 0; `cargo xtask m9-check --profile no-display m9_apc m9_apc_unhandled` 0 (pass, local); `timeout 300 cargo xtask targets --check` 0; `timeout 300 cargo xtask decisions --check` 0 (245 entries); `check-nt-layer-deps` 0; `check-lints` 0; `cd fuzz && cargo fuzz run --debug-assertions nt_decode -- -max_total_time=120` 0 (17.3 M runs, no crash). `timeout 3000 cargo xtask ci --without-math-reference` 1: every test passes except `xtask targets::tests::the_repository_manifest_selects_nothing_yet`, which asserts that `tests/targets/manifest.txt` selects nothing; D242 selected four targets and this task does not touch the manifest, so it fails at d82bc75 as well (Task 05 follow-up). Race: `gateway::tests::apc::enqueue_wait_and_exit_race`, 1,000 repeats, seeds 1..=1000 (`APC_RACE_SEED=<n>` replays one; the seed picks the rounds and the queueing pace); three runs delivered 32,784, 22,568 and 40,316 APCs and the exit dropped 1,398, 1,342 and 1,356; it fails on a lost wake (5 s limit), on an APC taken out of order or never queued, on queueing after the exit, and on a leftover queue, alert or waiter. `m9_apc` exit-race: 1,000 repeats of thread start, alertable wait, exit and up to 64 racing `QueueUserAPC`s. Exception and register preservation: `m9_apc` exception (a software exception and an access violation handled inside an APC), registers (RBX, RBP, RSI, RDI, R12-R15, XMM6-15 across an alertable `SleepEx` that ran an APC writing every volatile register), `m9_apc_unhandled` (process ends with 0xE0424200, logged `unhandled exception 0xE0424200`). Logs under `target/m9/task-07/`.
Windows / compositor / hardware evidence and exact versions: none. The native Windows runs of `m9_apc` and `m9_apc_unhandled` (profile native-windows) are deferred under D244 together with Task 06's; nothing from them is claimed. No Wine run was made. Host Linux 7.3.1-1-cachyos. Microsoft documentation consulted for the contract (D245): QueueUserAPC, WaitForSingleObjectEx, WaitForMultipleObjectsEx, SignalObjectAndWait, SleepEx, Asynchronous procedure calls, Types of APCs; none states whether a signaled object or a pending APC wins when a wait starts, so the D243 order stays unverified natively.
Benchmark baseline and result, if applicable: before (d82bc75, `target/m9/task-07/bench-before.log`): `cargo xtask bench --engines minwine --warmups 3 --samples 15 event-ping-pong critical-section critical-section-contention srw-contention nt-query`, ns-per-op medians (IQR): event-ping-pong 998.1 (13.3), critical-section 8.142 (0.045), critical-section-contention 33.24 (3.46), srw-contention 31.55 (1.22), nt-query 131.5 (0.96). After (a1b7198, `bench-after.log`): 1031.3 (17.6), 8.140 (0.035), 31.97 (2.80), 30.65 (0.74), 132.5 (1.14). event-ping-pong moved +3.3%, so the two changed-path workloads ran alternately in the same tree (`--samples 20`; base = d82bc75's `crates/{nt-types,nt-abi,nt-layer,gateway,runtime}` and `guest-dlls`, `ab-base-*.log`, `ab-change-*.log`): event-ping-pong base 1038.9 / 1029.9, change 1017.5 / 1008.6; nt-query base 133.1 / 131.7, change 132.9 / 135.6 (IQR 0.9–30). No regression: the change is within run-to-run variation, faster in both event-ping-pong pairs. A non-alertable wait gains one status compare in the dispatcher and one decoded byte; a non-alertable delay is unchanged.
Remaining limitations / external blockers / follow-up owners: blocker for [DONE]: the native Windows runs of `m9_apc` and `m9_apc_unhandled`, which also confirm or refute the D243 object-before-APC order and `ERROR_GEN_FAILURE` for an exited thread (D244). Limitations (D245): `NtQueueApcThread` refuses a routine outside every loaded image (`STATUS_NOT_SUPPORTED`; `QueueUserAPC` is not affected) and pins the routine's image; an exception an APC does not handle cannot reach an `__except` around the waiting call; nesting is bounded by the bridge's 16 levels; no activation context is captured (Task 20). Not implemented: `NtQueueApcThreadEx`, `QueueUserAPC2`, `NtAlertThread`, `NtAlertResumeThread`, `NtTestAlert`. Follow-ups: Task 08 (timer APCs) and Tasks 11/12 (completion routines) queue with `NtLayer::queue_user_apc_to` and should pin the routine's image when the guest hands it over; Task 11 owns the stale `ReadFileEx`/`WriteFileEx` comments in `api/status.txt` ("no APC delivery yet"); Task 47 reconciles the `wontfix` targets of the APC rows after the user's confirmation; the stale `xtask targets` test above is Task 05's.
Finished UTC and final revision or working-tree diff hash: 2026-11-10T12:44Z for this round of work; the commit that adds this record on master. The task stays [PROGRESS]: completion item 1 and the validation's native fixture wait for the deferred native runs (D244).

Execution record (follow-up: `NtTestAlert` and `NtAlertThread`)
Owner / agent / session: agent session, 2026-11-10.
Claimed UTC: 2026-11-10 (within Task 07, still [PROGRESS]; scope set by the user: exactly these two ntdll exports, no `Zw` forms, no target change).
Starting branch, HEAD and worktree changes: master at bca0063, clean worktree.
Dependency evidence checked: D243 (alert channel), D245 (APC queues and delivery), D244 (native runs deferred; Wine is not evidence).
Current model (before any change): the engine (`crates/nt-layer/src/sync.rs`) keeps one pending alert bit per owner (the Windows TID). `Engine::alert(owner)` ends every queued alertable wait of that owner with `Alerted` (the bit is not set then) or sets the bit; `take_alert` clears it; `wait_with` tries the objects first, then a pending bit ends an alertable wait with `Alerted`, which `WaitOp::run` maps to `STATUS_ALERTED`. The only producer of the bit is the APC queue (`threads.rs`): `push_apc` queues on the target's `ThreadState.apcs` and calls `alert` under the thread's state lock; `next_apc` pops one and, under the same lock, re-arms the bit while more remain and takes it with the last one; `drop_apcs` (exit paths) clears the queue and the bit. The runtime (`dispatch.rs`) turns a `STATUS_ALERTED` from an alertable `NtWaitForSingleObject`, `NtWaitForMultipleObjects`, `NtSignalAndWaitForSingleObject` or `alertable_delay` into `Runtime::alerted` (`runtime/src/apc.rs`), which runs `deliver_user_apcs` (pop and run through the callback bridge until empty) and returns `STATUS_USER_APC`, or `STATUS_ALERTED` when nothing was queued. A call from a thread with no NT thread object finds no queue (`Threads::current` fails) and delivers nothing; `-2` from such a thread gives `STATUS_THREAD_IS_TERMINATING`. `NtAlertThreadByThreadId`/`NtWaitForAlertByThreadId` are a separate futex word in `runtime/src/threads.rs` and never touch the engine. So today the bit means "APCs queued"; a thread alert that is not an APC does not exist.
Semantics implemented, with sources (D246): Microsoft has no reference page for `NtAlertThread`, `NtTestAlert` or `NtAlertResumeThread`. Microsoft documents only that an alert ends an alertable wait with `STATUS_ALERTED` and a user APC with `STATUS_USER_APC` (ZwWaitForSingleObject; Waits and APCs), and `THREAD_ALERT` (`winnt.h`). The prototypes, the `THREAD_ALERT` requirement and "returns STATUS_ALERTED when KeTestAlertThread reports an alert, otherwise STATUS_SUCCESS" come from NtDoc (phnt). `NtAlertThread`: `THREAD_ALERT` needed; ends the alertable wait with `STATUS_ALERTED` or leaves the alert pending, one shot; an exited thread gives `STATUS_SUCCESS` and keeps nothing (choice). `NtTestAlert`: alert set: taken, `STATUS_ALERTED`, APCs stay queued (choice: the alert wins); else APCs run on this thread, `STATUS_USER_APC` (choice following the existing channel; NtDoc says `STATUS_SUCCESS`, unverified natively); else `STATUS_SUCCESS`. The same alert-first rule applies when an alertable wait ends for the engine bit. The thread's alert is a flag next to the APC queue; the engine bit stays the only wake.
Decision entries and scope-ledger rows: D246 (`docs/decisions/D246-m9-task-07-follow-up-nttestalert-and-ntalertthread.md`), which amends D245 (header only). Ledger (`docs/m9-api-scope.tsv`, regenerated with `docs/m9-ledger.awk`): exactly two rows change, `ntdll.dll NtAlertThread` `missing` to `tested` and `ntdll.dll NtTestAlert` `missing` to `partial` (the `STATUS_USER_APC` choice is unverified natively); both keep target `wontfix` and disposition `M9-reopen-wontfix` until the user confirms the reopening. The disposition counts are unchanged (`M9-reopen-wontfix` 9, `wontfix-kept` 4), so `docs/m9-validation-matrix.md` is not touched. `ZwAlertThread`, `ZwTestAlert` (post-M9 rows) and `NtAlertResumeThread` stay `missing`.
Changed files / exported APIs: exports `ntdll!NtAlertThread`, `ntdll!NtTestAlert` (no `Zw` aliases). Commits a2cef99 (D246, this record's model), cdaf9e1 (nt-types: calls 85 `Broker` argc 1 and 86 `Local` argc 0, `thread::ALERT`), bd674ad (nt-abi: `NtRequest::AlertThread`, `LocalRequest::TestAlert`, tests), fab596b (nt-layer: `ThreadState.alerted`, `threads::{alert, take_alert}`, `next_apc` keeps the engine alert while the flag is set, `drop_apcs` clears it, `NtLayer::take_thread_alert`), 9e9a7c4 (nt-layer tests), ae18d69 (runtime: `Runtime::test_alert`, `alerted` takes the thread alert first), 109dd48 (runtime tests), 7e4396b (ntdll stubs, `exports.def`), af65342 (`m9_apc` family `alert`), 9803265 (`docs/abi.md` calls 85/86 and "M9 thread alert (D246)", `api/status.txt`, `api/STATUS.md`, ledger), then this record. Tests: `crates/nt-layer/src/tests/m6.rs` (4: pending and blocked alertable waits, non-alertable waits, object first, one shot, `-2`, delay; the alert/APC interplay in both orders and an alert set during delivery; bad, stale, NULL, event, file, `-1` and duplicated process handles, missing `THREAD_ALERT`, `GENERIC_WRITE`, a caller without a thread object; exited, killed-before-run and process-exit threads keep no alert), `crates/runtime/src/dispatch/tests/apc.rs` (4: `NtTestAlert` none/alert/APCs/both/nested/exit-thread; an alertable wait and delay report the alert before the APCs, object first; another thread's blocked wait; a thread without an NT thread object), `crates/nt-abi/src/tests.rs`, `crates/nt-types/src/syscall.rs`. A mutation check: without the `!st.alerted` guard in `next_apc`, `the_thread_alert_and_user_apcs_keep_each_other` fails.
Codegraph: `take_thread_alert` callers `Runtime::alerted`, `Runtime::test_alert` (resolved by name through the `with_nt_layer` closure). Gap: calls through struct fields (`b.engine.alert`, `b.engine.take_alert`, `gateway.with_nt_layer`) are not resolved; those callers were found with a text search (`threads.rs` `push_apc`, `next_apc`, `alert`, `take_alert`, `drop_apcs`; `apc.rs`).
Commands, exit codes and log paths (`target/m9/task-07/alert-followup/`): `timeout 900 cargo test -p nt-types -p nt-abi -p nt-layer -p runtime -p gateway` 0 (nt-types 4, nt-abi 30, nt-layer 134, runtime 92, gateway 12 + 2; `test.log`); `timeout 900 cargo clippy -p nt-types -p nt-abi -p nt-layer -p runtime -p gateway --all-targets -- -D warnings` 0; `cargo fmt --all --check` 0; `cargo clippy --manifest-path guest-dlls/Cargo.toml --target x86_64-unknown-linux-gnu -p ntdll -- -D warnings` 0; `cargo xtask guest-dlls` 0, `check-guest-binaries` 0, `check-guest-unsafe` 0, `guest-progs` 0; `timeout 900 cargo test -p xtask` 0 (89, first run); `timeout 900 cargo xtask conformance` 124: cut by the bound during the math cases with nothing failed (`conformance-t900.log`), as in Task 07's record; `timeout 3600 cargo xtask conformance` 0: 145 ok, 0 failed, 6 skipped (the `since = M9` cases, by design while `IMPLEMENTED = 8`) (`conformance.log`, sha256 2806be2820510736…); `timeout 900 cargo xtask conformance m9_apc m9_apc_unhandled m9_wait_races` 0 (all ok, `conformance-m9.log`); `m9_apc` run directly in a disposable prefix in the session scratchpad with `--system32 target/guest/system32`: every family ok, `alert: ok`, exit 0; `cargo xtask api-status --write/--check/--strict` 0; `timeout 300 cargo xtask decisions --check` 0 (246 entries); `timeout 300 cargo xtask targets --check` 0 (8 entries, 4 selected); `check-nt-layer-deps` 0; `check-lints` 0.
Windows / compositor / hardware evidence and exact versions: none. No native Windows run and no Wine run. The `m9_apc` `alert` family joins the deferred native runs (D244); it is what must confirm or refute the D246 choices (`STATUS_USER_APC` from `NtTestAlert` after APCs, the alert before the APCs). Host Linux 7.3.1-1-cachyos.
Benchmark baseline and result, if applicable: the alert path changed, so `cargo xtask bench --engines minwine --warmups 3 --samples 15 event-ping-pong critical-section critical-section-contention srw-contention nt-query`, ns-per-op medians (IQR). Before (bca0063, `bench-before.log`): event-ping-pong 1015.5 (15.1), critical-section 8.133 (0.018), critical-section-contention 32.73 (1.49), srw-contention 30.53 (1.36), nt-query 135.2 (1.74). After (0161bc2, the same code as 9803265, `bench-after.log`): 1011.3 (22.0), 8.138 (0.032), 31.44 (1.15), 31.15 (2.35), 130.8 (1.12). No regression: every difference is within the IQR or faster. A non-alertable wait takes no changed path; an alerted wait takes one more NT-layer lock to test the flag.
Remaining limitations / external blockers / follow-up owners: not done (out of scope): `ZwAlertThread`, `ZwTestAlert`, `NtAlertResumeThread`, `NtQueueApcThreadEx`, special user APCs. The native Windows run of the `alert` family is deferred with the other Task 07 runs (D244). The ledger targets of the two rows wait for the user's confirmation of the reopening (Task 47).
Finished UTC and final revision or working-tree diff hash: 2026-11-10; the commit that adds this record on master. Task 07 stays [PROGRESS] for its deferred native runs.

Native Windows run (2026-11-10, same VM): `m9_apc` FAILED, exit 4, for four checks. Folder: `docs/m9-evidence/task07-windows/`, replayed by `m9-check --profile native-windows m9_apc` as fail.
- `outcomes object first`: with the event signalled and an APC queued, the alertable `WaitForSingleObjectEx` let the APC run first (runs went 5 to 6) instead of returning `WAIT_OBJECT_0`. This refutes the D243 object-before-APC order that the fixture was written to test.
- `outcomes then the APC`: failed after the check above, so it is not an independent observation.
- `alert apcs`: `NtTestAlert` with one APC queued and no alert returned `STATUS_SUCCESS` (0), where the implementation returns `STATUS_USER_APC` (0xC0). The fixture does not print whether the APC ran, so only the return value is known. This is the same unsettled question as D246's choice.
- `alert then the apc`: the alert was consumed by the earlier call, and the second `NtTestAlert` with APC 10 pending returned 0 where 0xC0 was expected. It is a second instance of the same return-value question.
- `m9_apc_unhandled` did not run: the first runner launched a program name that does not exist (exit 9009). It is fixed in the share and needs a new run. The replay also cannot yet accept the expected exit code 0xE0424200 for that case, so it needs a harness change as well.
Completion item 1 stays unticked. The object-before-APC rule must be changed to match Windows, or its contract recorded as a Windows behaviour, and that is a decision for the user. The D246 `NtTestAlert` status also needs a native check that prints whether the APC ran.

Execution record (follow-up: a pending APC before a signalled object, D247)
Owner / agent / session: agent session, 2026-11-10. Scope set by the user: follow Windows on the APC-before-object order, add `NtTestAlert` diagnostics without changing its expectations, accept `m9_apc_unhandled`'s exit code in the native replay, and prepare the second native batch.
Starting branch, HEAD and worktree changes: master at 969676c, clean worktree.
Dependency evidence checked: the native `m9_apc` run above (`docs/m9-evidence/task07-windows/`); D243, D244, D245, D246.
Current model (before any change): `Engine::wait_with` applied a signal-and-wait's signal, then tried the objects, then took a pending alert; the engine's one alert bit per owner meant "APCs queued or `NtAlertThread` alert set", so a signalled object won over both.
Decision entries: D247 (`docs/decisions/D247-m9-task-07-a-pending-apc-wins-over-a-signalled-object-in-an-alertable-wait-amends-d243.md`); headers amended: D243, D245 and D246 (`Amended by` D247). No export, status or ledger row changes.
Changed files: `crates/nt-layer/src/sync.rs` (a per-owner "user APCs queued" mark, `Engine::set_user_apcs`/`has_user_apcs`; an alertable wait with the mark ends `Alerted` after the signal and before the objects, taking nothing; `State::alert` shared with `Engine::alert`), `threads.rs` (`push_apc` marks and wakes in one engine step, `next_apc` clears the mark with the last APC, `drop_apcs` clears it at exit), `waits.rs` (comment). Tests: `sync/tests.rs` (2 new: every object kind, wait-any and wait-all, signal-and-wait, no objects, cancel first, plain alert still loses; a blocked wait ended by the mark), `sync/tests/stress.rs` (the model and the concurrent histories gain the mark; new 1,000-repeat `race_user_apcs_against_signal_loses_neither`), `tests/m6.rs` (`user_apcs_queue_fifo_and_end_only_alertable_waits`: its D243 object-first block replaced by the D247 order for an auto-reset event, a semaphore and a mutex through single, wait-any and wait-all waits, signal-and-wait with an event and with a mutex as the signal; `the_thread_alert_and_user_apcs_keep_each_other`: alert, APC and a signalled object together; the exit tests check the mark is gone), `crates/gateway/src/tests/apc.rs` (new `queued_apcs_win_over_signalled_objects_through_the_gateway`), `crates/runtime/src/dispatch/tests/apc.rs` (`apcs_run_oldest_first_and_only_at_alertable_waits` lost its D243 tail; new `a_pending_apc_runs_before_a_signalled_object_is_taken`; `an_alertable_wait_reports_the_alert_before_the_apcs` gains the three-way case). `xtask/src/oracle.rs` (`expect-exit`, `parse_exit_code`, `signed_exit`; refused on a golden case), `m9check.rs` (the replay compares the recorded signed exit with it), `conformance.rs` (the local self-check compares its low byte); `tests/conformance/m9_apc_unhandled/case.txt` (`expect-exit = 0xE0424200`). `tests/guest-progs/m9_apc.c`: the `outcomes` checks follow the native order (`outcomes apc first`, `outcomes event kept`) and add an auto-reset event, a semaphore through wait-any and `SignalObjectAndWait` (D247's unobserved choices); failed outcome checks print `ret=` and `runs=`, failed alert checks `status=`, `runs=` and `seen_data=` (decimal); the alert expectations are unchanged. `docs/abi.md` (the wait order, the APC and alert sections). `m9_wait_races` uses no alertable wait: unchanged. Commits c46128d (D247), dcd0693 (engine, tests, abi.md), 9d99f64 (`expect-exit`), fee3122 (fixture), then this record.
Codegraph: `wait_with` impact 4 symbols. Gap: `set_user_apcs` shows no callers, because the calls go through struct fields (`b.engine.set_user_apcs`, `e.set_user_apcs`); a text search found them in `threads.rs` (`push_apc`, `next_apc`, `drop_apcs`) and the tests.
Checks of the tests: with the APC-first branch disabled in `wait_with`, 8 tests fail (`queued_user_apcs_win_over_signalled_objects_and_take_nothing`, the race, the model histories, two `m6` tests, the gateway test and two runtime tests).
Commands, exit codes and log paths: `timeout 900 cargo test -p nt-types -p nt-abi -p nt-layer -p runtime -p gateway` 0 (nt-types 4, nt-abi 30, nt-layer 137, runtime 93, gateway 13 + 2); `timeout 900 cargo test -p xtask` 0 (92); `timeout 900 cargo clippy -p nt-types -p nt-abi -p nt-layer -p runtime -p gateway -p xtask --all-targets -- -D warnings` 0; `cargo fmt --all --check` 0; `timeout 900 cargo xtask guest-progs` 0; `timeout 3600 cargo xtask conformance` 0: 145 ok, 0 failed, 6 skipped (the `since = M9` cases, by design while `IMPLEMENTED = 8`); `timeout 900 cargo xtask m9-check --profile no-display m9_apc m9_apc_unhandled m9_wait_races` 0 (all pass); `timeout 300 cargo xtask decisions --check` 0 (247 entries); `timeout 300 cargo xtask targets --check` 0; `timeout 300 cargo xtask api-status --strict` 0; `cargo xtask m9-check --profile native-windows m9_wait_races m9_apc m9_apc_unhandled` 1, as expected: `m9_wait_races` pass (recorded), `m9_apc` fail (recorded, the first run), `m9_apc_unhandled` not-run (no evidence linked).
Windows evidence: none new. The second native batch is prepared in the user's share (`m9-task07-r2`), built from the clean tree at f611cd0 with `cargo xtask guest-progs`: `m9_apc.exe` sha256 5ed177cd8a3bca3ceab0871ec020d1cca73c8bc9e544ec57605484d3c64170f2, `m9_wait_races.exe` 704f88a3cb68e0ccda9f28d999baec1cac7488e595127718bd98aae9d7a46531 (PE builds are not bit-reproducible: these hashes are the batch's). Its results go to `docs/m9-evidence/` when they come back.
Remaining limitations: the `NtTestAlert` status after APCs (D246) is still open; the next native run's diagnostics show whether the APC ran. D247's choices (other waits, other objects, the kept signal, an alert with APCs and a signalled object) are unverified natively except where the new fixture lines check them.
Finished UTC: 2026-11-10; the commit that adds this record on master. Task 07 stays [PROGRESS] for the native runs.

Native Windows run r2 (2026-11-10, same VM, committed as 2915a3b): `m9_apc` (`docs/m9-evidence/task07-r2-windows/`) failed, exit 2, only `alert apcs` (`status=0 runs=1 seen_data=9`) and `alert then the apc` (`status=0 runs=2 seen_data=10`): `NtTestAlert` ran the APC and returned `STATUS_SUCCESS`, not D246's `STATUS_USER_APC`. Every `outcomes` check passed, confirming D247's APC-before-object order for the objects the fixture checks; `alert nothing pending`, `alert test`, `alert consumed` and `alert both` (`0x101`, the APC still queued) passed. `m9_apc_unhandled` (`docs/m9-evidence/task07-r2-unhandled-windows/`) passed with exit 0xE0424200.

Execution record (follow-up: `NtTestAlert` returns `STATUS_SUCCESS` after delivering APCs, D248)
Owner / agent / session: agent session, 2026-11-10. Scope set by the user: follow the r2 native run for the `NtTestAlert` status, and prepare the third native batch.
Starting branch, HEAD and worktree changes: master at 2915a3b, clean worktree.
Dependency evidence checked: the r2 native run above; D244, D245, D246, D247.
Current model (before any change): `Runtime::test_alert` (`crates/runtime/src/apc.rs`) took the thread alert (`STATUS_ALERTED`), else ran the APCs and returned `STATUS_USER_APC` if any ran, else `STATUS_SUCCESS`. `Runtime::alerted` (alertable waits and delays) returns `STATUS_USER_APC` after a delivery; it is not changed.
Decision entries and scope-ledger rows: D248 (`docs/decisions/D248-m9-task-07-nttestalert-returns-status-success-after-delivering-apcs-amends-d246.md`); D246's header now reads `Amended by: D247, D248`. The `NtTestAlert` return after running APCs is now native-observed (r2). `api/status.txt`: `ntdll.dll NtTestAlert` `partial` to `tested`, because every `NtTestAlert` case of the r2 output (nothing pending, alert, consumed, APCs, both, then the APC) is covered by a named test: `runtime::dispatch::tests::apc::nt_test_alert_after_the_alert_runs_the_apc_and_returns_success` (the r2 sequence, in order), `nt_test_alert_reports_the_alert_or_runs_the_apcs`, `nt_alert_thread_wakes_another_threads_alertable_wait`, `a_thread_without_an_nt_thread_object_has_no_alert`, and `conformance:m9_apc`. Ledger (`docs/m9-api-scope.tsv`, regenerated with `docs/m9-ledger.awk`): only the `NtTestAlert` row changes (`partial` to `tested`; target `wontfix` and disposition `M9-reopen-wontfix` unchanged).
Changed files: `crates/runtime/src/apc.rs` (`test_alert` returns `STATUS_SUCCESS` after delivery); `crates/runtime/src/dispatch/tests/apc.rs` (`nt_test_alert_reports_the_alert_or_runs_the_apcs` expects `STATUS_SUCCESS`, the nested `NtTestAlert` too; new `nt_test_alert_after_the_alert_runs_the_apc_and_returns_success`); no nt-layer or gateway test expected a status from `NtTestAlert` (it is a `Local` call the runtime serves), so none changed. `tests/guest-progs/m9_apc.c`: the fixture expectation changed: `alert apcs` and `alert then the apc` expect 0 instead of `0xC0`, with the same `runs` and `seen_data` checks; its header comment says so. `m9_wait_races.c` is unchanged. `docs/abi.md` (call 86), `api/status.txt`, `api/STATUS.md` (generated). Commit ddceb79, then this record.
Codegraph: `test_alert` shows no callers (a call through `self`); a text search found it in `Runtime::dispatch` (`LocalRequest::TestAlert`, `crates/runtime/src/dispatch.rs`).
Commands and exit codes: `timeout 900 cargo test -p nt-types -p nt-abi -p nt-layer -p runtime -p gateway` 0 (nt-types 4, nt-abi 30, nt-layer 137, runtime 94, gateway 13 + 2); `timeout 900 cargo test -p xtask` 0 (92, first run); `timeout 900 cargo clippy -p nt-types -p nt-abi -p nt-layer -p runtime -p gateway -p xtask --all-targets -- -D warnings` 0; `cargo fmt --all --check` 0; `timeout 900 cargo xtask guest-progs` 0; `timeout 3600 cargo xtask conformance` 0: 145 ok, 0 failed, 6 skipped (the `since = M9` cases, by design while `IMPLEMENTED = 8`); `timeout 900 cargo xtask conformance m9_apc m9_apc_unhandled m9_wait_races` 0 (all ok); `timeout 300 cargo xtask decisions --check` 0 (248 entries); `timeout 300 cargo xtask targets --check` 0; `timeout 300 cargo xtask api-status --strict` 0; `timeout 900 cargo xtask m9-check --profile native-windows m9_wait_races m9_apc m9_apc_unhandled` 1, as expected: `m9_wait_races` pass (recorded), `m9_apc_unhandled` pass (recorded), `m9_apc` fail (recorded, exit 2): the r2 record was made with the old fixture expectations and stays as it is.
Windows evidence: none new. The third native batch is prepared in the user's share (`m9-task07-r3`), built from the clean tree at ddceb79 with `cargo xtask guest-progs`: `m9_apc.exe` sha256 68288910f27a5659f28827d36aa176cbaf98ea1a73bb78b4ce4f8d1cc1195758, `m9_wait_races.exe` 180101f7ba733b11cbb9c76a6b47a459e80bbe6ffee1ecba1acce755152f0736 (PE builds are not bit-reproducible: these hashes are the batch's); `run.cmd` is r2's, unchanged. Its results go to `docs/m9-evidence/` when they come back.
Remaining limitations: completion item 1 waits for an `m9_apc` native pass with the new expectations (r3). D247's choices that the fixture does not check stay unverified natively.
Finished UTC: 2026-11-10; the commit that adds this record on master. Task 07 stays [PROGRESS] for the r3 native run.

Native Windows run r3 (2026-11-10): `m9_apc` pass and `m9_apc_unhandled` pass (exit -532528640 = 0xE0424200, as `cmd` records it), `m9_wait_races` pass. Evidence: `docs/m9-evidence/task07-r3-windows/`, `task07-r3-unhandled-windows/`, `task06-r3-windows/`. The cases now point at these folders. Still open for [DONE]: the unhandled exception from an APC ends the process instead of reaching an `__except` around the wait (D245, a deviation that needs the user's decision); D245's image restriction on `NtQueueApcThread` (also needs a decision). Out of M9 scope: `ZwAlertThread`, `ZwTestAlert`, `NtAlertResumeThread`, `NtQueueApcThreadEx`.

Execution record (follow-up: an exception an APC does not handle, and the image rule)
Owner / agent / session: agent session, 2026-11-10. Scope set by the user (2026-11-10): (1) an exception an APC does not handle must reach the frame that made the alertable wait, as on Windows, fixed in M9; (2) `NtQueueApcThread`'s refusal of a routine outside every loaded image is kept and documented, behaviour unchanged. Prepare the fourth native batch (r4) with a new `m9_apc_caught` case.
Starting branch, HEAD and worktree changes: master at dd7f014, clean worktree.
Dependency evidence checked: D245, D243, D247, D248 (APC queues, the wait order, `NtTestAlert`), D230, D231, D232, D233 (the Task 03 bridge and callback frames, image pinning), D244 (native runs; Wine is never evidence), D76 to D81, D84 to D86 (the M7 fault path, dispatcher and unwinder, host boundaries, unwinding through our own Rust frames).
Current model (before any change): an APC at an alertable wait runs on the host side of the gate. The frames, from the waiting caller down: the caller's `__try` around `SleepEx` (or `WaitFor*Ex`, `SignalObjectAndWait`) → kernelbase `SleepEx` → ntdll's stub (`NtDelayExecution`, or `NtWaitFor*`, `NtSignalAndWaitForSingleObject`, `NtTestAlert`) → `gate_call` → `sys::gate::gate_entry` (assembly; switches to the host gate stack) → `minwine_gate_dispatch` (`catch_unwind`) → `Runtime::dispatch` → `Runtime::alerted` (or `alertable_delay`, `test_alert`) → `Runtime::deliver_user_apcs` → `run_apc` → `CallbackContext::invoke` → `SysCaller::call` → `sys::gate::call_nested_frame` → `call_entry_rearmed` → `minwine_call_entry` (assembly in the host binary, which `call`s the routine on the guest stack just below the stub's frame) → kernelbase `dispatch_user_apc` → `pfnAPC`. A fault in the APC goes through `sys::signals` to ntdll's `KiUserExceptionDispatcher` on the guest stack; `RaiseException` goes through `RtlRaiseException`; both reach `RtlDispatchException`, whose frame walk (`rtl::except::dispatch`) unwinds `pfnAPC` and `dispatch_user_apc` with their unwind tables and then meets the return address inside `minwine_call_entry`. That address lies outside the guest range, so `Env::lookup` gives `Lookup::Outside` and the walk ends there (D79's host boundary): the exception is unhandled before any frame of the waiting caller is searched. `KiUserExceptionDispatcher` and `RtlRaiseException` then make the second-chance call `NtRaiseException(.., FALSE)`, which logs `unhandled exception 0x… at 0x…` and calls `NtTerminateProcess(-1, code)` (D78). The process ends with the code without consulting `RtlUserThreadStart`'s handler or any filter; the waiting caller's `__except` is never seen. The host frames in between (`gate_entry`, the dispatcher, `call_nested_frame`, `minwine_call_entry`) have no Windows unwind data, hold host state (the gate stack slot, `GUEST_RSP`, `DEPTH`, the entry frame, `catch_unwind`), and Rust frames may not be skipped, so no guest unwind may cross them (D81, invariant 6). Thread-start delivery (`spawn.rs`, `run_thread`) uses the same bridge outside a gate call (`enter_frame`), with no guest frame above it. Codegraph: `deliver_user_apcs` impact 4 symbols (`alerted`, `test_alert`, the module); `NtDelayExecution` (ntdll) impact 2. Gap: codegraph resolved no callers for `alerted`, `test_alert`, `NtWaitForSingleObject` or `NtTestAlert` (calls through `self` and through `stubs::`/`imports::` paths); a text search found them: `Runtime::dispatch` (Broker branch) and `alertable_delay` (`dispatch.rs`), `LocalRequest::TestAlert` (`dispatch.rs`), `run_thread` (`spawn.rs`) for `deliver_user_apcs`; `RtlDelayExecution` (`ntdll/src/thread.rs`), the non-alertable wait of the pool's wait thread (`ntdll/src/pool.rs`), kernelbase `SleepEx`, `WaitForSingleObjectEx`, `WaitForMultipleObjectsEx`, `SignalObjectAndWait` (`kernelbase/src/sync.rs`) and msvcp140's non-alertable thread join for the ntdll stubs.

Design (D249): the runtime no longer calls the routine at an alertable wait, delay or `NtTestAlert`. The gate call ends with `STATUS_USER_APC` (waits, delays) or `STATUS_SUCCESS` (`NtTestAlert`) and the APCs still queued; ntdll's stub then takes them one at a time with the new private `Local` call 87 `MinwineNextUserApc(Apc)` (a 32-byte record: routine and three arguments; `STATUS_NO_MORE_ENTRIES` when none) and calls each with `guest_common::ptr::call3`, as Windows' `KiUserApcDispatcher` does in user mode after the kernel returned `STATUS_USER_APC`. Only guest frames then lie between an APC and the waiting caller (routine, kernelbase `dispatch_user_apc`, ntdll `deliver_user_apcs` and the stub, kernelbase `SleepEx`/`WaitFor*Ex`), all with unwind tables (D81, D86), and the loop holds nothing across the call. The existing M7 dispatcher and `RtlUnwindEx` do the rest: the outer filter first, the APC's `__finally`, then the `__except`. No new `unsafe`, no `sys` or assembly change, no host unwinding. The APCs after the raising one stay queued: `next_apc` keeps the engine alert and the D247 mark pending while more are queued, so the next alertable call delivers them at once. With no handler the walk now reaches `RtlUserThreadStart`'s handler (D79, D84), which ends the process with the code (`m9_apc_unhandled` unchanged). Nesting is no longer bounded by the bridge's 16 levels at these points. Thread-start delivery keeps the bridge (no guest frame exists there; an unhandled exception still ends the process at the host boundary). The bridge contract (D230, D232) is unchanged, so neither is amended.
Decision entries and scope-ledger rows: D249 (`docs/decisions/D249-m9-task-07-an-exception-an-apc-does-not-handle-reaches-the-frame-that-made-the-alertable-wait.md`) and D250 (`docs/decisions/D250-m9-task-07-ntqueueapcthread-refuses-routines-outside-every-loaded-image-kept.md`, the image rule kept by the user's decision, behaviour unchanged); D245's header reads `Amended by: D246, D247, D249, D250`. No ledger row changes: `docs/m9-api-scope.tsv` has no note column and no status changed (`QueueUserAPC` stays `partial` for the activation context). `api/status.txt` notes: `NtQueueApcThread` and `ZwQueueApcThread` cite D250; `QueueUserAPC` no longer lists the exception limitation and cites D249 and D250; `conformance:m9_apc_caught` added to `NtQueueApcThread`, `ZwQueueApcThread`, `QueueUserAPC`, `SleepEx`, `WaitForSingleObjectEx`, `Nt/ZwDelayExecution`, `NtWaitForSingleObject`; the section comment updated. `docs/abi.md`: call 87, the D245 section (delivery by ntdll, the exception rule, the image rule kept), call 86, and a new "M9 APC delivery in ntdll (D249)" section. `api/STATUS.md` regenerated (only the gateway row 87).
Changed files: `crates/nt-types/src/syscall.rs` (87 `MinwineNextUserApc` `Local` argc 1, lookup test); `crates/nt-abi/src/local.rs` (`LocalRequest::NextUserApc`, aligned non-NULL record), `tests.rs`; `crates/runtime/src/apc.rs` (`alerted` returns `STATUS_USER_APC` when the "APCs queued" mark is set, else `STATUS_ALERTED`, and runs nothing; `test_alert` runs nothing; new `next_user_apc`, which checks the record writable before taking an APC; `deliver_user_apcs` kept for thread start), `dispatch.rs` (routing, comments); `guest-dlls/ntdll/src/stubs.rs` (`deliver_user_apcs`, `after_wait`, the four wait stubs and `NtTestAlert`). Tests: `crates/runtime/src/dispatch/tests/apc.rs` (the double now models ntdll's loop, `Apcs::ntdll`; new `the_gate_leaves_the_apcs_for_ntdll_to_call`, `next_user_apc_checks_its_record_first`, `an_apc_that_raises_leaves_the_rest_for_the_next_alertable_call` (wait, delay, `NtTestAlert`, and a raise inside a nested wait), `exit_process_inside_an_apc_ends_the_wait` (a real `NtTerminateProcess` from inside the loop); `a_thread_without_an_nt_thread_object_has_no_alert` checks `MinwineNextUserApc`), `crates/gateway/src/tests/apc.rs` (new `apcs_left_by_an_abandoned_delivery_end_the_next_alertable_wait`), `crates/nt-abi/src/tests.rs`, `crates/nt-types/src/syscall.rs`. Fixture `tests/guest-progs/m9_apc.c` `--caught` (checks `caught`, `caught finally`, `caught remaining`, `caught software`, `caught after`; default mode and `--unhandled` unchanged); case `tests/conformance/m9_apc_caught/case.txt` (no `windows-evidence`). `m9_wait_races.c` unchanged. Commits 6787d05 (current model, D249, D250), a45b971 (implementation, tests, abi.md, status), b5c20c2 (fixture and case), then this record.
Codegraph: `deliver_user_apcs` impact 4 symbols; `test_alert` impact 28 symbols (the runtime method and the test helpers of `dispatch/tests/apc.rs`); `NtDelayExecution` (ntdll) impact 2. Gap: codegraph did not resolve calls through `self` (`self.alerted()`, `self.test_alert()`), through struct fields and closures (`gateway.with_nt_layer`, `nt.engine().has_user_apcs`, `nt.next_user_apc`) or through module paths in the guest DLLs (`stubs::NtDelayExecution`, `imports::NtWaitForSingleObject`); those callers were found with a text search (listed in the current model above).
Checks of the change: with the ntdll and runtime changes stashed and the DLLs rebuilt, the new fixture `m9_apc --caught` ended the process with `unhandled exception 0xC0000005` (exit 5); with them, all five checks pass and exit 0. `m9_apc` (all ten families) and `m9_apc --unhandled` (exit 0xE0424200, logged `unhandled exception 0xE0424200`) run directly in a scratch prefix as before.
Commands, exit codes and log paths: `timeout 900 cargo test -p nt-types -p nt-abi -p nt-layer -p runtime -p gateway` 0 (nt-types 4, nt-abi 30, nt-layer 137, runtime 98, gateway 14 + 2, incl. the 1,000-repeat `enqueue_wait_and_exit_race`); `timeout 900 cargo test -p xtask` 0 (92, first run); `timeout 900 cargo clippy -p nt-types -p nt-abi -p nt-layer -p runtime -p gateway -p xtask --all-targets -- -D warnings` 0; `cargo clippy --manifest-path guest-dlls/Cargo.toml --target x86_64-unknown-linux-gnu -p ntdll -p kernelbase -- -D warnings` 0; `cargo fmt --all --check` 0 (the guest workspace's own fmt check reports only `guest-common/src/platform.rs`, as at dd7f014); `cargo xtask guest-dlls` 0, `check-guest-binaries` 0, `check-guest-unsafe` 0; `timeout 900 cargo xtask guest-progs` 0; `timeout 3600 cargo xtask conformance` 0: 145 ok, 0 failed, 7 skipped (the `since = M9` cases, now including `m9_apc_caught`); `timeout 900 cargo xtask conformance m9_apc m9_apc_unhandled m9_apc_caught m9_wait_races` 0 (all ok); `timeout 900 cargo xtask m9-check --profile no-display m9_apc m9_apc_unhandled m9_apc_caught m9_wait_races` 0 (all pass, local); `timeout 300 cargo xtask decisions --check` 0 (250 entries); `timeout 300 cargo xtask targets --check` 0 (8 entries, 4 selected); `timeout 300 cargo xtask api-status --strict` 0; `timeout 900 cargo xtask m9-check --profile native-windows m9_wait_races m9_apc m9_apc_unhandled m9_apc_caught` 1, as expected: `m9_wait_races`, `m9_apc` and `m9_apc_unhandled` pass (recorded, r3), `m9_apc_caught` not-run (no `windows-evidence`), so the profile is incomplete.
Windows evidence: none new; no Wine run. The fourth native batch is prepared in the user's share (`m9-task07-r4`), built from the clean tree at b5c20c2 with `cargo xtask guest-progs`: `m9_apc.exe` sha256 924b2143a373296fce2bdf93846eab0caf7a59d93b6126f75fe702ccb57c6ced, `m9_wait_races.exe` f3ceec15fc45f07739c4b2b4e8fe69764c4ec668967199cfce0c5d6d62bc2ade (PE builds are not bit-reproducible: these hashes are the batch's); `run.cmd` is r3's (CRLF) with `call :run m9_apc_caught m9_apc --caught` added. r3's folder is untouched.
Remaining limitations: the D249 behaviour is unverified natively until r4 comes back (the outer-filter-before-`__finally` order and the remaining APC staying queued are what the native run must confirm); `m9_apc`'s default mode changed no check, but its delivery path changed, so r4 re-runs it. Thread-start delivery keeps the bridge, so an exception an APC does not handle there still ends the process at the host boundary; no activation context (Task 20); the D250 image rule. The decoder fuzz campaign (`nt_decode`) was not re-run for the one-argument decoder of call 87.
Finished UTC: 2026-11-10; the commit that adds this record on master. Task 07 stays [PROGRESS] for the r4 native run of `m9_apc_caught`.

Native Windows run r4 (2026-11-10, built at b5c20c2): `m9_apc` pass, `m9_apc_unhandled` pass (exit 0xE0424200), `m9_wait_races` pass; `m9_apc_caught` failed, exit 2, on `caught remaining ran in the wait` (the remaining APC had run) and `caught remaining` (`SleepEx(0)` then returned 0, so it had run once and was gone). `caught`, `caught finally` (filter 1, `__finally` 2, handler 3), `caught software` and `caught after` passed. Evidence: `docs/m9-evidence/task07-r4-windows/`, `task07-r4-unhandled-windows/`, `task07-r4-caught-windows/`, `task06-r4-windows/`.

Native Windows run r5 (2026-11-10, built at f9595d3, which only adds a diagnostic: the remaining APC takes a step too): `m9_apc`, `m9_apc_unhandled` and `m9_wait_races` pass; `m9_apc_caught` failed, exit 3: `FAIL caught finally 124`, `FAIL caught remaining ran in the wait 3124`, `FAIL caught remaining 1` (the digits are remaining, filter, `__finally`, handler). So on Windows the outer filter ran first (1), then the raising APC's `__finally` (2), then the APC queued after it (3, once), then the `__except` handler around the wait (4); the wait did not return, and the next `SleepEx(0, TRUE)` found nothing and returned 0. This contradicts D249's rule that the remaining APCs stay queued until the next alertable call. Evidence: `docs/m9-evidence/task07-r5-windows/`, `task07-r5-unhandled-windows/`, `task07-r5-caught-windows/`, `task06-r5-windows/`.

Execution record (follow-up: queued APCs run while an unhandled APC exception unwinds, D251)
Owner / agent / session: agent session, 2026-11-10. Scope set by the user (2026-11-10): follow the r5 native run (the native run wins over our contract, D244): APCs still queued when an exception an APC does not handle unwinds past the APC dispatch frame run before the waiting frame's handler; change `m9_apc --caught` to the native order; add a diagnostic `--unhandled-remaining` mode; prepare the sixth native batch (r6).
Starting branch, HEAD and worktree changes: master at d86966e, clean worktree.
Dependency evidence checked: the r4 and r5 runs above; D249 (delivery by ntdll, the propagation), D250, D245, D247, D248, D230, D232, D233 (the bridge, unchanged), D244 (native runs; Wine is never evidence), D77 to D81, D84, D86 (the M7 dispatcher and unwinder, host boundaries, the thread-start handler).
Current model (before any change): delivery at an alertable wait, delay or `NtTestAlert` is ntdll's (D249). ntdll's stub (`guest-dlls/ntdll/src/stubs.rs`: `NtWaitForSingleObject`, `NtWaitForMultipleObjects`, `NtSignalAndWaitForSingleObject`, `NtDelayExecution` through `after_wait` on `STATUS_USER_APC`, and `NtTestAlert` on `STATUS_SUCCESS`) runs `deliver_user_apcs`, a loop that takes one APC with `Local` call 87 `MinwineNextUserApc` and calls it with `guest_common::ptr::call3`, until the call returns `STATUS_NO_MORE_ENTRIES`. The runtime (`crates/runtime/src/apc.rs`: `alerted`, `test_alert`, `next_user_apc`) runs no routine at these points and knows nothing of exceptions. The frames between the waiting caller's `__except` and the APC routine, from the caller down, in `m9_apc --caught`: the caller (`caught_family`, a C scope table through `__C_specific_handler`, `UNW_FLAG_EHANDLER | UNW_FLAG_UHANDLER`); kernelbase `SleepEx` (or `WaitForSingleObjectEx`); ntdll's stub with `after_wait` and `deliver_user_apcs` (separate functions or inlined); kernelbase `dispatch_user_apc` (`QueueUserAPC`'s dispatcher); the routine (`cg_raise_av`, its own scope table). Every guest DLL frame among them has unwind information and no handler: `llvm-readobj --unwind` on `target/guest/system32/ntdll.dll` and `kernelbase.dll` shows `Flags 0x0` for `NtDelayExecution`, `NtWaitForSingleObject`, `NtTestAlert`, `after_wait`, `deliver_user_apcs` and `dispatch_user_apc` (`ALLOC_SMALL 56`). So the M7 unwinder (`RtlUnwindEx` → `rtl::except::unwind`, which steps with `UNW_FLAG_UHANDLER` and calls each frame's unwind handler through `minwine_execute_handler_for_unwind`) runs the routine's `__finally` and then no handler until the target frame: nothing takes the APCs still queued, which stay queued with the engine alert and the D247 mark pending, and the next alertable call delivers them (D249). The unwinder can run a handler in such a frame and that handler can call guest code: it already does so for `__finally` blocks (`__C_specific_handler` → `ScopeEnv::call_termination`) and for vcruntime's `minwine_vcr_catch` frame, whose `@unwind` handler destroys C++ objects (D168). A handler is attached only in assembly (`.seh_handler`), as for `RtlUserThreadStart`, `RtlCopyMappedMemory` and the two handler-call frames in `except.rs`. With no `__except` anywhere, the search reaches `RtlUserThreadStart`'s handler, which ends the process from the search phase (D79, D84): nothing is unwound, so the remaining APCs never run. Codegraph: `deliver_user_apcs` impact 10 symbols (the ntdll loop: `after_wait`, the four wait stubs, `NtTestAlert`; and the runtime's thread-start `Runtime::deliver_user_apcs`, a different function of the same name, not changed); `call3` callers: msvcp140 (`callfns`, `cat_equiv_cond`, `sgetn`, `sputn`) and `deliver_user_apcs`; `call3` itself is not changed. Gap: codegraph does not resolve the calls into the stubs through `stubs::` and `imports::` paths (kernelbase `SleepEx`, `WaitFor*Ex`, `SignalObjectAndWait`, `RtlDelayExecution`, the pool's wait thread) nor the handler call through `ptr::execute_handler`; those were found with a text search, as listed in the D249 record above.

Design (D251): ntdll's delivery loop now calls each routine through a new assembly frame in `stubs.rs`, `minwine_call_user_apc(routine, a1, a2, a3)` (`sub rsp, 0x28`, the call, not exported), whose unwind information names an unwind handler only (`.seh_handler user_apc_unwind_handler, @unwind`; `llvm-readobj --unwind` shows `Flags 0x2 TerminateHandler`). The search phase passes it by. When an unwind passes it, `user_apc_unwind_handler` (Rust, `stubs.rs`) checks `EXCEPTION_UNWIND` in the record's flags, runs `deliver_user_apcs` (call 87 and the routine, through the same frame, until `STATUS_NO_MORE_ENTRIES`) and returns `ExceptionContinueSearch`. The unwinder calls it after the routine's own frames (its `__finally`) and before the target frame's handler, the r5 order. Each APC is taken off the queue by call 87, so it runs once; the last one clears the engine alert and the D247 mark. The Rust side calls the frame through `ntdll::ptr::call_user_apc`, one `unsafe` block in `ptr.rs` (an approved boundary module); `call3` is no longer used by ntdll. Nothing changes in the runtime, the NT layer, call 87's ABI or the bridge (D230, D232 not amended). With no `__except` the search reaches `RtlUserThreadStart`'s handler, which ends the process from the search phase (D84), so the remaining APCs do not run; whether Windows runs them is what the new diagnostic case records. Choices not observed natively (D251): any unwind past the frame delivers (C++ `catch`, `longjmp`, an exit unwind); the `NtAlertThread` alert is neither consulted nor taken; a remaining APC that raises in turn is unwound by its own dispatch frame, which delivers the rest, and the first unwind goes on as a collided unwind (D77).
Decision entries and scope-ledger rows: D251 (`docs/decisions/D251-m9-task-07-queued-apcs-run-while-an-unhandled-apc-exception-unwinds-before-the-waiting-frames-handler-amends-d249.md`); D249's header reads `Amended by: D251`. No ledger row and no status changes; `api/status.txt`: the `kernelbase.dll QueueUserAPC` note cites D251 (`api/STATUS.md` regenerated, unchanged). `docs/abi.md`: the D245 section's exception bullet and the "M9 APC delivery in ntdll (D249, D251)" section (the dispatch frame and the unwind order).
Changed files: `guest-dlls/ntdll/src/stubs.rs` (the assembly frame, `user_apc_unwind_handler`, `deliver_user_apcs` calls `call_user_apc`), `guest-dlls/ntdll/src/ptr.rs` (`call_user_apc`). Tests changed, each because it assumed the remaining APCs stay queued: `crates/runtime/src/dispatch/tests/apc.rs`: the double's loop is now `Apcs::deliver`, which on an exception runs the loop again as the dispatch frame's unwind handler; RAISE logs its `__finally` (`FINALLY`) as it leaves; `an_apc_that_raises_leaves_the_rest_for_the_next_alertable_call` replaced by `an_apc_that_raises_lets_the_rest_run_while_it_unwinds` (a wait, a delay and `NtTestAlert`: the rest run once each, after the `__finally`, before the test goes on as the handler; then no mark, an alertable delay of 0 returns `STATUS_SUCCESS`, an alertable zero wait `STATUS_TIMEOUT`, `NtTestAlert` `STATUS_SUCCESS`, and nothing runs; a remaining APC that raises too; a raise inside a nested alertable wait); new `delivery_without_an_exception_is_unchanged` (the gate runs none, the loop runs the queued and requeued APCs, no `__finally` marker). `crates/gateway/src/tests/apc.rs`: `apcs_left_by_an_abandoned_delivery_end_the_next_alertable_wait` replaced by `apcs_left_by_a_raising_apc_are_taken_while_it_unwinds` (the APCs stay pending during the search phase, a non-alertable poll neither ends for them nor takes them; the unwind takes 2 and 3 once each; no mark or alert left; an alertable poll times out; the event the raising wait did not take is taken by the next alertable wait). The 1,000-repeat `enqueue_wait_and_exit_race` and the other APC tests are unchanged. Fixture `tests/guest-progs/m9_apc.c`: `--caught` expects filter 1, `__finally` 2, remaining APC 3 (once), handler 4 (`caught finally` expects handler 4; `caught remaining ran in the wait` now fails unless the remaining APC ran once at step 3, with the same four-digit diagnostic; `caught remaining` expects `SleepEx(0, TRUE)` to return 0 with the count still 1); the comments say so; messages and the `FAIL` format unchanged. New mode `--unhandled-remaining` (checked before `--unhandled`, which it contains): an unhandled 0xE0424200 APC and a second APC whose first action prints `remaining ran`; nothing asserted about it. `m9_wait_races.c` unchanged. Cases: `tests/conformance/m9_apc_caught/case.txt` (comment; its `windows-evidence` stays the r5 record), new `tests/conformance/m9_apc_unhandled_remaining/case.txt` (`expect-exit = 0xE0424200`, profiles and release profiles `no-display native-windows`, no `windows-evidence`, diagnostic). Commits 0748504 (current model, r4 and r5 notes, D251), 610542e (ntdll, tests, abi.md, status), 9ee7d94 (fixture and cases), then this record.
Codegraph: `deliver_user_apcs` impact 10 symbols (listed in the current model); `call3` callers 5, unchanged. Gap: the new frame is called from Rust through `ptr::call_user_apc` and its handler only from the unwinder (`ptr::execute_handler`), and the stubs through `stubs::`/`imports::` paths: codegraph resolves none of these; they were checked with a text search and `llvm-readobj --unwind`.
Checks of the change: with `deliver_user_apcs` calling `call3` again (the D249 frame, no handler) and the DLLs rebuilt, `m9_apc --caught` printed `FAIL caught finally 123`, `FAIL caught remaining ran in the wait 123`, `FAIL caught remaining 1921` and exited 3; restored, it passes (exit 0). Under minwine `m9_apc --unhandled-remaining` prints `m9 apc unhandled-remaining: raising` and the log line `unhandled exception 0xE0424200`, not `remaining ran`, and ends with 0xE0424200 (exit status byte 0); `--unhandled` and the default mode are unchanged (all ten families ok).
Commands, exit codes and log paths: `timeout 900 cargo test -p nt-types -p nt-abi -p nt-layer -p runtime -p gateway` 0 (nt-types 4, nt-abi 30, nt-layer 137, runtime 99, gateway 14 + 2; the race delivered 39,429 APCs and the exit dropped 1,816); `timeout 900 cargo test -p xtask` 0 (92, first run); `timeout 900 cargo clippy -p nt-types -p nt-abi -p nt-layer -p runtime -p gateway -p xtask --all-targets -- -D warnings` 0; `cargo clippy --manifest-path guest-dlls/Cargo.toml --target x86_64-unknown-linux-gnu -p ntdll -p kernelbase -- -D warnings` 0; `cargo fmt --all --check` 0 (the guest workspace's own check reports only `guest-common/src/platform.rs`, as before); `cargo xtask guest-dlls` 0, `check-guest-binaries` 0, `check-guest-unsafe` 0; `timeout 900 cargo xtask guest-progs` 0; `timeout 3600 cargo xtask conformance`: the full run is in progress at this commit; its result follows in the next commit (a first attempt was stopped by the session's 30-minute background limit during the math cases, with nothing failed up to `math_more_aux`); `timeout 900 cargo xtask conformance m9_apc m9_apc_unhandled m9_apc_caught m9_apc_unhandled_remaining m9_wait_races` 0 (all ok); `timeout 900 cargo xtask m9-check --profile no-display m9_apc m9_apc_unhandled m9_apc_caught m9_apc_unhandled_remaining m9_wait_races` 0 (all pass, local); `timeout 300 cargo xtask decisions --check` 0 (251 entries); `timeout 300 cargo xtask targets --check` 0 (8 entries, 4 selected); `timeout 300 cargo xtask api-status --strict` 0; `timeout 900 cargo xtask m9-check --profile native-windows m9_wait_races m9_apc m9_apc_unhandled m9_apc_caught m9_apc_unhandled_remaining` 1, as expected: `m9_wait_races`, `m9_apc`, `m9_apc_unhandled` pass (recorded, r5), `m9_apc_caught` fail (recorded, r5, exit 3: the record of the old expectations), `m9_apc_unhandled_remaining` not-run (no `windows-evidence`).
Windows evidence: none new; no Wine run. The sixth native batch is prepared in the user's share (`m9-task07-r6`), built from the clean tree at 9ee7d94 with `cargo xtask guest-progs` (the two exes removed first): `m9_apc.exe` sha256 c108c60f4d4f1920b42aa6d7ff14fcb7ca0d94c3a77d2fd28ba25be0a204828c, `m9_wait_races.exe` c6e8f98d83b650f09e7a4b8f2a6b3c6fad972e9988296c9eafbda1f8fc529f7a (PE builds are not bit-reproducible: these hashes are the batch's); `run.cmd` is r5's (CRLF) with the temp folder `minwine-m9-task07-r6`, the comments for r6 and `call :run m9_apc_unhandled_remaining m9_apc --unhandled-remaining` added. r5's folder is untouched.
Remaining limitations: D251 is checked natively only for the order r5 observed (one remaining APC, an access violation caught around `SleepEx`); the D251 choices above are unobserved. Whether Windows runs the remaining APCs when nothing handles the exception is open until r6 (`m9_apc_unhandled_remaining`); minwine does not run them (D84). Thread-start delivery keeps the bridge; no activation context (Task 20); the D250 image rule.
Finished UTC: 2026-11-10; the commit that adds this record on master. Task 07 stays [PROGRESS] for the r6 native run of `m9_apc_caught` and `m9_apc_unhandled_remaining`.

Execution record (follow-up: queued APCs run before an unhandled exception ends the process, D252; r6 evidence; closed)
Owner / agent / session: agent session, 2026-11-11. Scope set by the user: finish the validation that the last session did not run; check minwine's no-handler case against the native r6 run and implement the native behaviour if it differs (D244: the native run is the authority); record the r6 runs as the r4 and r5 runs were; update the record.
Starting branch, HEAD and worktree changes: master at 2c61720, clean worktree, no cargo or xtask process running.
Dependency evidence checked: the r3, r4, r5 and r6 native runs above; D84 (an unhandled exception ends the process from the search phase, no `__finally` runs), D249, D251, D245, D247, D230, D232, D244; codegraph `thread_start_handler` and `user_apc_unwind_handler` impact (1 and 1 symbol, callers in assembly, not resolved).
Current model (before any change): the r6 run of `m9_apc --unhandled-remaining` printed `remaining ran` before exiting with 0xE0424200. Under minwine (`target/m9/task-05/check/no-display/cases/m9_apc_unhandled_remaining/stdout`) the same program printed only `m9 apc unhandled-remaining: raising` and the log line `unhandled exception 0xE0424200 at 0x3FF80100978E`: the remaining APC was queued, the search phase reached `RtlUserThreadStart`'s handler (`guest-dlls/ntdll/src/except.rs`, `thread_start_handler`), which logged and ended the process without running it (D84, D251).
Design (D252, `docs/decisions/D252-m9-task-07-queued-apcs-run-before-an-unhandled-exception-ends-the-process-amends-d251.md`): ntdll counts the APC dispatch frames on each guest thread's stack with the private `Local` call 88 `MinwineUserApcFrame(Action)` (1 enters, 0 leaves, 2 queries; the runtime keeps the count per host thread). The delivery loop enters at its start and leaves at its end, or in the frame's unwind handler when an unwind ends it. `thread_start_handler`, after the process's filter declines to continue, runs the queued APCs if a frame is still counted, then logs and terminates. Nothing is unwound, so no `__finally` runs (D84 holds); a plain thread's queue is not run. D251 is amended (`Amended by: D252`, index row added). `docs/abi.md`: call 88 row and paragraph; `api/STATUS.md` regenerated (`api-status --write`).
Changed files: `guest-dlls/ntdll/src/stubs.rs` (`deliver_user_apcs` enters and leaves; `run_user_apcs`; `user_apc_frame_active`; the unwind handler runs the queue and leaves), `guest-dlls/ntdll/src/except.rs` (`thread_start_handler`), `crates/nt-types/src/syscall.rs` (88, lookup test), `crates/nt-abi/src/local.rs` (`ApcFrame`, `LocalRequest::UserApcFrame`, decode; action other than 0 to 2 is `STATUS_INVALID_PARAMETER`), `crates/nt-abi/src/tests.rs`, `crates/runtime/src/apc.rs` (`APC_FRAMES` thread-local, `user_apc_frame`), `crates/runtime/src/dispatch.rs` (routing), `crates/runtime/src/dispatch/tests/apc.rs` (`user_apc_frames_count_the_dispatch_frames_on_the_stack`). Conformance cases: `tests/conformance/m9_apc_unhandled_remaining/case.txt` (comment updated; `windows-evidence` added); `m9_apc`, `m9_apc_caught`, `m9_apc_unhandled`, `m9_wait_races` (`windows-evidence` to r6). `m9_apc.c` and `m9_wait_races.c` are unchanged since 9ee7d94.
Codegraph: `thread_start_handler` impact 1 symbol, `user_apc_unwind_handler` impact 1 symbol: both are reached only from assembly and from the stubs through `stubs::`/`ptr::` paths, which codegraph does not resolve; the callers were found with a text search. `run_user_apcs` and `user_apc_frame_active` are called from `except.rs` through a module path (not resolved).
Checks of the change: before the change, `m9_apc --unhandled-remaining` under minwine printed only `raising` (above). After it, the same run prints `m9 apc unhandled-remaining: raising` and `remaining ran`, with the same log line and exit 0xE0424200; `m9-check --profile no-display` passes for all five cases.
Commands, exit codes and log paths (session scratchpad, `target/`): `timeout 900 cargo test -p nt-types -p nt-abi -p nt-layer -p runtime -p gateway` 0 (nt-types 4, nt-abi 30, nt-layer 137, runtime 100, gateway 14 + 2), before and after the change; `timeout 900 cargo test -p xtask` 0 (92); `timeout 900 cargo clippy -p nt-types -p nt-abi -p nt-layer -p runtime -p gateway -p xtask --all-targets -- -D warnings` 0; `cargo clippy --manifest-path guest-dlls/Cargo.toml --target x86_64-unknown-linux-gnu -p ntdll -p kernelbase -- -D warnings` 0; `cargo fmt --all --check` 0; `timeout 300 cargo xtask decisions --check` 0 (252 entries, after `decisions --index`); `timeout 300 cargo xtask targets --check` 0 (8 entries, 4 selected); `timeout 300 cargo xtask api-status --strict` 0 (after `--write`); `cargo xtask guest-dlls` 0 and `guest-progs` 0; `timeout 900 cargo xtask conformance m9_apc m9_apc_unhandled m9_apc_caught m9_apc_unhandled_remaining m9_wait_races` 0 (all ok); `timeout 900 cargo xtask m9-check --profile no-display m9_apc m9_apc_unhandled m9_apc_caught m9_apc_unhandled_remaining m9_wait_races` 0 (all pass, local); `timeout 900 cargo xtask m9-check --profile native-windows m9_wait_races m9_apc m9_apc_unhandled m9_apc_caught m9_apc_unhandled_remaining` 0: `m9_apc`, `m9_apc_caught`, `m9_apc_unhandled`, `m9_apc_unhandled_remaining`, `m9_wait_races` all pass (recorded). Full conformance: `timeout 3600 cargo xtask conformance` 0 on the unchanged tree before the change (145 ok, 0 failed, 8 skipped, the `since = M9` cases) and 0 on the final tree (145 ok, 0 failed, 8 skipped). Logs: `target/m9/task-05/check/*/results.json`; the scratchpad batch logs `val2`, `val3`.
Windows evidence: the sixth native batch (r6, built from 9ee7d94 with `cargo xtask guest-progs`; its `run.cmd`, `winver.txt` and `hashes-run.txt` are in each folder; `DONE.txt` dated 2026-11-10). Folders and checksums (`SHA256SUMS`, `observation.txt`):
- `docs/m9-evidence/task07-r6-windows/` (`m9_apc`, exit 0, `m9_apc.exe` c108c60f4d4f1920b42aa6d7ff14fcb7ca0d94c3a77d2fd28ba25be0a204828c): pass.
- `docs/m9-evidence/task07-r6-caught-windows/` (`m9_apc_caught`, exit 0): pass; order filter 1, `__finally` 2, remaining APC 3, handler 4 (the r5 order).
- `docs/m9-evidence/task07-r6-unhandled-windows/` (`m9_apc_unhandled`, exit 0xE0424200): pass.
- `docs/m9-evidence/task07-r6-unhandled-remaining-windows/` (`m9_apc_unhandled_remaining`): printed `raising` then `remaining ran`; exit 0xE0424200. This is the native observation D252 follows.
- `docs/m9-evidence/task06-r6-windows/` (`m9_wait_races.exe` c6e8f98d83b650f09e7a4b8f2a6b3c6fad972e9988296c9eafbda1f8fc529f7a, exit 0): pass.
Native `run.cmd` SHA-256 aad0807a7e25da8653e78faf9ba46b6db7ebb90a941e80dc8729a046785d9951; `hashes-run.txt` beb040d2bc5e98fa36ca41369e930b7165492971cdd63aa935371a93c14448f1; `winver.txt` 57d7c8ec1fef5291f72f50c42f5ee64f373ab3155d2113765da577e22c4e67f4 (Windows 10 Enterprise Evaluation, 10.0.26300.9457). No Wine run.
Remaining limitations (none gates the completion items, which are ticked with evidence): D251 and D252 choices are not observed natively: the APCs' order relative to the process's unhandled-exception filter (D252 runs them after the filter declines), whether Windows unwinds before running them, and any unwind that passes the dispatch frame in other cases. Ledger rows of `QueueUserAPC` and `NtQueueApcThread` stay `wontfix` (`M9-reopen-wontfix`) until the user confirms the reopening (Task 47). `NtQueueApcThreadEx`, `QueueUserAPC2`, `ZwAlertThread`, `ZwTestAlert`, `NtAlertResumeThread`, special user APCs stay not implemented (out of scope, recorded above). Thread-start delivery keeps the bridge, so an unhandled exception there still ends the process without draining (no guest frame exists); no activation context (Task 20); the D250 image rule.
Finished UTC: 2026-11-11. Task 07 is [DONE]: every completion item is ticked with evidence (native `m9_apc` passes in r3 and r6; the tests above), all five native cases pass on their recorded runs (r6), and nothing that needs Windows evidence remains outstanding. The judgement behind closing it: the D251/D252 choices above are unobserved details, not completion items; if the user wants them observed, that is a new native run and a new decision, not a reopening of this task. Committed on master as the commit that adds this record.

Follow-up record (D349, 2026-11-17): NtQueueApcThreadEx and NtAlertResumeThread, reopened.

```text
Execution record
Owner / agent / session: Claude (follow-up session claude.ai/code/session_01YAtxoRZY8tXzWbx869oFu4). The user's request of 2026-11-17 to implement every row a done task left missing is the D224 confirmation for these two M9-reopen-wontfix rows.
Claimed UTC: 2026-11-17 (Task 07 stays [DONE]; a follow-up).
Starting branch, HEAD and worktree changes: claude/charming-davinci-9w1s94 after the Task 15 follow-up's evidence commit, clean.
Dependency evidence checked: D224, D243, D245-D252 (D245 and D246 amended in their headers by D349), D278 (resume of created-suspended threads only).
Decision entries and scope-ledger rows: D349 (docs/decisions/D349-m9-task-07-follow-up-ntqueueapcthreadex-and-ntalertresumethread.md). Rows: ntdll NtQueueApcThreadEx, NtAlertResumeThread (target wontfix to M9 by an exact api/scope.txt line), ZwQueueApcThreadEx and ZwAlertResumeThread (target M9; owned by T07 through the new docs/m9-scope-rules.tsv rule apc-followup).
Changed files / exported APIs: crates/nt-types (calls 146, 147), crates/nt-abi (decoders), crates/nt-layer (threads.rs kernel_alerted flag, take_kernel_alert, alert_resume, check_apc_target, not_started, NtAlertThread on a thread not yet started; lib.rs check_apc_reserve, take_kernel_alert, dispatch), crates/runtime (apc.rs queue_apc_ex, alerted() takes the kernel alert after the APCs; dispatch.rs), guest-dlls/ntdll (stubs.rs, exports.def +4), tests/guest-progs/m9_apc_ex_probe.c and m9_apc_ex.c, tests/conformance/m9_apc_ex{,_probe}, api/scope.txt, docs/m9-scope-rules.tsv, docs/abi.md, api/status.txt, api/STATUS.md, docs/m9-api-scope.tsv.
Callers of shared functions edited (Codegraph MCP unavailable in this session; callers found with Grep): threads::alert (NtAlertThread), take_alert (NtLayer::take_thread_alert: runtime alerted() and test_alert()), next_apc (NtLayer::next_user_apc: MinwineNextUserApc and the thread-start delivery), remove_timer_apcs (timer cancel and re-set), drop_apcs (thread exit); runtime alerted() (every alertable wait and delay that an engine alert ended).
Commands, exit codes and log paths: target/m9/task-07/followup/exits.txt: cargo test -p nt-layer --lib m6 0; cargo test -p runtime --lib apc 0; cargo test -p nt-types 0; cargo xtask conformance m9_apc_ex m9_apc m9_apc_caught m9_apc_unhandled m9_apc_unhandled_remaining m9_timer m9_createprocess 0; cargo xtask m9-check --profile no-display m9_apc_ex m9_apc 0; cargo test -p nt-abi apc_follow_up 0.
Windows / compositor / hardware evidence and exact versions: m9-inherit-windows, windows-2025, Windows Server 2025 24H2 build 10.0.26100.33674: probe r1 44077468717 (no hashes; the process did not end after "done"), r2 44079918869 (from 6a56425; the fixture's expectations), docs/m9-evidence/task07-apc-ex-probe-r{1,2}-windows. Native fixture run r1 44145465837 (from 25b81bb) ran m9_apc_ex against the embedded probe run r2: m9 apc ex: pass, exit 0, docs/m9-evidence/task07-apc-ex-r1-windows (the case's windows-evidence); its probe output, r3, is identical to r2 (docs/m9-evidence/task07-apc-ex-probe-r3-windows).
Benchmark baseline and result, if applicable: not applicable.
Remaining limitations / external blockers / follow-up owners: special user APCs are STATUS_NOT_SUPPORTED (minwine cannot interrupt a running thread); no reserve objects (NtAllocateReserveObject is not exported); D250's image rule applies to NtQueueApcThreadEx too (Windows accepts a NULL or out-of-image routine); NtQueueApcThreadEx2 and QueueUserAPC2 are not added.
Finished UTC and final revision or working-tree diff hash: 2026-11-17, the commit that adds this record.
```

### Task 08 [DONE] — Add timerfd-backed waitable timers and a shared timer scheduler

**Dependencies:** 07. **Primary files:** new `sys` timer wrappers;
NT timer object/handlers; runtime reactor interface;
ntdll and kernelbase timer exports; `guest-dlls/ntdll/src/pool.rs`.

**Implementation instructions**

1. Implement NT timer create/open/set/cancel/query and Win32 waitable-timer APIs
   in the ledger. Separate manual-reset notification timers from auto-reset
   synchronization timers, retain object ownership and support named lifetime
   within the declared live namespace.
2. Use timerfd deadlines with correct NT 100ns conversion: negative relative
   intervals use monotonic time; positive absolute times follow realtime
   semantics. Handle integer overflow, already-expired deadlines, clock changes,
   cancellation and period changes. Record suspend/resume behavior; do not
   request privileged wake-alarm clocks for ordinary timers.
3. Feed expirations into Task 06 event state and Task 07 APCs. Repeated
   expirations must not multiply callbacks beyond the documented Windows timer
   semantics. Tie queued callbacks to set-generation to prevent stale delivery.
4. Provide one scheduler for later window timers, winmm callbacks and threadpool
   timers; replace per-timer sleeping threads where measured appropriate.
   `timeBeginPeriod` must not claim to change the whole host's clock resolution.

**Validation:** relative/absolute, periodic/one-shot, set/cancel/race, clock-jump
and suspend profiles; native behavior comparisons; idle-CPU and timer-count
resource measurements. [timerfd ABI](https://man7.org/linux/man-pages/man2/timerfd_create.2.html).

**Completion items**

- [x] Timer signal state, APC generation and clock semantics are covered (under minwine; the native run of `m9_timer` passes on Windows Server 2025, `docs/m9-evidence/task08-windows`): `nt_layer::tests::m6::timers` (11 tests with explicit clock readings: both signal kinds, the reset by a set, the state kept by a cancel, relative due times on the monotonic clock, absolute ones on the realtime clock and a realtime step, periodic re-arm on the monotonic clock with one signal when overdue, the APC on the setting thread with the time of the signal, its generation tag, at most one queued, taken back by a cancel or a new set), `runtime::timers::tests` (7, real timerfds on both clocks), `runtime::dispatch::tests::apc::timers` (2, the gate calls and the APC run on the thread), `gateway::tests::timers`, `m9_timer` (11 families).
- [x] Cancel/close/rearm cannot deliver stale callbacks or leak timer descriptors: a cancelled, re-set or closed timer's heap entry is skipped and dropped (`a_cancelled_or_reset_timer_never_fires_its_old_due_time`, `a_closed_timer_never_fires`; a mutation that drops the generation check fails the first), a queued routine of an ended generation is taken back (`cancel_and_rearm_take_back_a_timer_apc_that_has_not_run`; without `retire` it fails), `m9_timer` `generation` and the 300-round `race`; the scheduler's timerfds and eventfd close when its thread ends, with the gateway or with the handle (`the_thread_ends_with_the_gateway_and_closes_its_descriptors`).
- [x] Scalable scheduler interfaces are ready for user32/winmm/threadpool users (under minwine; D254): window timers and winmm get host timer sinks in the scheduler's heaps, fired by its one thread and two timerfds (`nt_layer::tests::m6::timers`, 4 sink tests with explicit clocks: once per expiry on either clock, a due time in the past at the next pass, an overdue periodic sink once and re-armed on its period, a cancelled key never runs and is never reused (dropping the key check in `valid` fails it), a sink that cancels itself, sinks and NT timers in one heap and a sink posting a user APC; `runtime::dispatch::tests::apc::timers::host_timer_sinks_run_on_the_scheduler_until_cancelled`, real timerfds, 10 of 10 repeated runs ok). The threadpool keeps its one guest timer thread, by measurement (D254: 1 thread for 1 or 64 pool timers, 0 idle switches; the move would add the scheduler thread and remove none), with one callback per expiry (`m9_timer` `pool`, which failed with `pool overdue calls 2` before the change). Not covered: no user32 window timer, winmm timer or `timeBeginPeriod` exists yet (user32 `SetTimer` POST, winmm Task 33), so no consumer runs on the sinks; the native run of `m9_timer` (its `pool` family included) is still to come.

Execution record (first slice: NT timers, the scheduler, Win32 waitable timers)
Owner / agent / session: agent session, 2026-11-11.
Claimed UTC: 2026-11-11T08:31Z (Task 07 [DONE]; commit 6333243 moved this task to [PROGRESS] with D253).
Starting branch, HEAD and worktree changes: master at 67e408e; one untracked file, the D253 draft, committed with the claim.
Dependency evidence checked: Task 07 [DONE] (D245, D247, D249, D250, D251, D252: the APC queue, `NtLayer::queue_user_apc_to`, the image rule, delivery by ntdll); Task 06 [DONE] (D243: engine events, waits outside the NT-layer lock); D69, D72 (blocking and parking), D75 (named objects), D92 (host `unsafe` in `sys`).
Current model (before any change): no NT timer object, no `NtCreateTimer`/`NtSetTimer` number, no waitable-timer export (ledger rows `missing`, owner T08). Host time is read in the runtime only (`clock.rs`: `TimeBase::system_time` from `SystemTime`, interrupt time from the TSC or `Instant`); `NtDelayExecution` sleeps with `std::thread::sleep` or, alertable, waits on the engine with a timeout. `sys::timer` held only the Task 02 timerfd probes. The threadpool's timers (`TpSetTimerEx`) run on one guest timer thread of their own in ntdll's `pool.rs`.
Design and decision entries: D253 (`docs/decisions/D253-m9-task-08-waitable-timers-as-engine-events-driven-by-one-runtime-scheduler.md`), committed with the claim, with five points settled during implementation before its first commit (in the entry, "Settled during implementation"): `PreviousState`/`CurrentState` report the signal state, not whether the timer was armed (the brief said armed; the timer "state" is the signal state of `TIMER_BASIC_INFORMATION`, and the ReactOS sources, read for behaviour, read it in both calls); `ResumeTimer` gives `STATUS_TIMER_RESUME_IGNORED` and `SetWaitableTimer` then succeeds with `ERROR_NOT_SUPPORTED` (its documentation for a system that cannot resume); a periodic timer's later expiries are monotonic whatever the first due time's clock; a timer whose APC thread has ended is cancelled at expiry without a signal (documented for `SetWaitableTimer`); `fire_due(now_mono, now_real)` takes two readings, the realtime one an NT system time that is also the APC's time (the brief named a third, redundant argument). Other choices: the set generation is one per-process counter, so an APC's generation tag is unique; a timer queues at most one APC at a time (Windows' timer owns one APC object); a cancel or a new set takes back the routine not yet run (documented: "cancels outstanding APCs"). `TimerType` other than 0 or 1 and a negative `Period` give `STATUS_INVALID_PARAMETER` as the brief asked; the ReactOS sources return `STATUS_INVALID_PARAMETER_4` and `_6` (the same Win32 error, 87); unverified natively. Ledger (`docs/m9-api-scope.tsv`, regenerated with `docs/m9-ledger.awk`, diff `target/m9/task-08/ledger.diff`): only timer rows change. `tested`: `CreateWaitableTimerExW`, `CreateWaitableTimerW`, `OpenWaitableTimerW`, `CancelWaitableTimer` (kernel32, api-ms-win-core-synch-l1-1-0 / l1-2-1, and six new kernelbase rows), `NtCreateTimer`, `ZwCreateTimer`, `NtOpenTimer`, `ZwOpenTimer` (a POST row; its owner stays POST); `partial`: `SetWaitableTimer`, `SetWaitableTimerEx`, `NtSetTimer`, `ZwSetTimer`, `NtCancelTimer`, `ZwCancelTimer` (the D253 choices are unverified natively; `SetWaitableTimerEx` ignores the wake context and the tolerable delay). The ANSI forms (`CreateWaitableTimerA`, `CreateWaitableTimerExA`, `OpenWaitableTimerA`), `NtCreateTimer2` and the rest stay `missing`.
Changed files / exported APIs: commits 6333243 (claim, D253), 4be8ce2 (NT layer), d5225ab (scheduler), 8da1dd8 (exports, `api/status.txt`, `api/STATUS.md`, `docs/abi.md`), 311cd4c (fixture, case, status, ledger), then this record. Syscalls (appended, `docs/abi.md` "M9 timers (D253)"): 89 `NtCreateTimer` Broker 4, 90 `NtOpenTimer` Broker 3, 91 `NtSetTimer` Local 7, 92 `NtCancelTimer` Local 2. `crates/nt-types` (`syscall.rs`, `sync.rs` `timer` rights and mapping, `status.rs` `TIMER_RESUME_IGNORED`); `crates/nt-abi` (`SyncKind::Timer`, `SyncParams::Timer`, `NtCreateTimer`/`NtOpenTimer` decode, `local.rs` `LocalRequest::SetTimer`/`CancelTimer`, `state_out`); `crates/nt-layer` (new `timers.rs`: `TimerState`, `Timers` (two heaps, the generation counter), `set`, `cancel`, `deadlines`, `fire_due`; `waits.rs`: `SyncHandle.timer`, the `Timer` mapping and create arm, `sync_of` now `pub(crate)`, timers refused as a signal; `threads.rs`: the APC queue tags each APC with its source, `queue_timer_apc`, `remove_timer_apcs`; `objects.rs` type name "Timer"; `lib.rs` `NtLayer::{set_timer, cancel_timer, timer_deadlines, fire_due}`); `crates/sys/src/timer.rs` (`TimerSet`, `Clock`, `Ready`, `monotonic_ns`, `realtime_ns`; safe rustix calls, no `unsafe`); `crates/runtime` (new `timers.rs`: `Scheduler`, the thread loop, `Runtime::{set_timer, cancel_timer}`; `dispatch.rs` the two Local arms and the `timers` field; `apc.rs` `pin_routine` now `pub(crate)`); guest: ntdll `NtCreateTimer`, `NtOpenTimer`, `NtSetTimer`, `NtCancelTimer` and their `Zw` aliases; kernelbase `CreateWaitableTimerExW`, `CreateWaitableTimerW`, `OpenWaitableTimerW`, `SetWaitableTimer`, `SetWaitableTimerEx`, `CancelWaitableTimer` with kernel32 forwarders. Tests: `crates/nt-types/src/{syscall,sync}.rs`, `crates/nt-abi/src/tests.rs` (2 new), `crates/nt-layer/src/tests/m6/timers.rs` (11), `crates/sys/src/timer.rs` (2 new), `crates/runtime/src/timers/tests.rs` (7), `crates/runtime/src/dispatch/tests/apc/timers.rs` (2), `crates/gateway/src/tests/timers.rs` (1); fixture `tests/guest-progs/m9_timer.c`, case `tests/conformance/m9_timer` (`oracle = no`, `since = M9`, 120 s, profiles no-display native-windows, no `windows-evidence`).
Codegraph: `codegraph_context` for the area; `codegraph_explore` twice (the NT-layer sync, threads and APC code; the runtime dispatch, APC and clock code), then the project's two-call explore budget was spent and the rest was read with Read at the lines edited. `codegraph_impact` before editing: `push_apc` (4: `queue_apc`, `queue_apc_to`), `next_apc` (the m6 test helper), `sync_of` (7: `event_op`, `release_mutant`, `release_semaphore`, `signal_semaphore`, `query`), `signal_and_wait` (the m6 test), `create` (63 symbols over 11 same-named functions; `waits::create` itself showed no caller), `mapping` (`create`, `open`), `type_name` (`objects::query`), `pin_routine` (`queue_apc`, `dispatch::local`). Gaps: codegraph does not resolve module-path and field calls: `waits::create` from `NtLayer::dispatch`, `crate::waits::mapping` from `objects::duplicate`, `threads::queue_timer_apc`/`remove_timer_apcs` from `timers.rs`, `b.engine.set_event`/`reset_event`/`read_event`, and closure calls through `gateway.with_nt_layer(|nt| nt.set_timer(..))` and `nt.fire_due`/`nt.timer_deadlines`; those were found with a text search (`grep -rn "SyncHandle {\|SyncKind::"`, the `UserApc {` construction sites, the `LocalRequest` fallback in `runtime/src/local.rs`).
Commands, exit codes and log paths (`target/m9/task-08/`): `timeout 900 cargo test -p nt-types -p nt-abi -p nt-layer -p runtime -p gateway` 0 (nt-types 5, nt-abi 32, nt-layer 148, runtime 109, gateway 15 + 2; `test.log`); `cargo test -p sys` 0 (87 + 1 + 1; `test-runtime-commit.log`); `timeout 900 cargo test -p xtask` 0 (92; `xtask-test.log`); `timeout 900 cargo clippy -p nt-types -p nt-abi -p nt-layer -p runtime -p gateway -p xtask --all-targets -- -D warnings` 0 (`clippy-host.log`; `-p sys` too, at the scheduler commit); `timeout 900 cargo clippy --manifest-path guest-dlls/Cargo.toml --target x86_64-unknown-linux-gnu -p ntdll -p kernelbase -- -D warnings` 0 (`clippy-guest.log`); `cargo fmt --all --check` 0; `cargo xtask guest-dlls` 0, `timeout 900 cargo xtask guest-progs` 0, `check-guest-binaries` 0, `check-guest-unsafe` 0, `check-nt-layer-deps` 0, `check-lints` 0; `timeout 900 cargo xtask conformance m9_timer m9_apc m9_wait_races` 0, all ok (`conformance-m9.log`); `timeout 1200 cargo xtask conformance --repeat 10 m9_timer` 0 (10 runs ok; `conformance-repeat10.log`); `timeout 900 cargo xtask m9-check --profile no-display m9_timer m9_apc m9_wait_races` 0, each pass (local) (`m9-check.log`); `m9_timer` run directly five times (`timeout 120 target/debug/minwine run --prefix <scratchpad>/prefix --system32 target/guest/system32 target/guest-progs/m9_timer.exe`): 5 of 5 pass, exit 0, about 2.27 s each (`m9_timer-run{1..5}.log`); `timeout 300 cargo xtask decisions --check` 0 (253 entries), `targets --check` 0 (8 entries, 4 selected), `api-status --strict` 0; `cd fuzz && cargo fuzz run --debug-assertions nt_decode -- -max_total_time=120` 0 (17.5 M runs, no crash; the target covers both decoders; `fuzz-nt_decode.log`); runtime timer tests repeated 20 times, 20 of 20 ok. `timeout 3600 cargo xtask conformance` 0: 145 ok, 0 failed, 9 skipped (the `since = M9` cases, `m9_timer` among them, by design while `IMPLEMENTED = 8`; they run when named, as above) (`conformance-full.log`, sha256 17b4c29facd3584c…; it ran beside the fuzzer and the test runs, with no failure).
Windows / compositor / hardware evidence and exact versions: none. No native Windows run of `m9_timer` exists; the `native-windows` profile is listed in the case and not claimed, and there is no `windows-evidence` line. No Wine run. Host Linux 7.3.1-1-cachyos. Microsoft documentation consulted for the contract: SetWaitableTimer, SetWaitableTimerEx, CancelWaitableTimer, CreateWaitableTimerW, CreateWaitableTimerExW, OpenWaitableTimerW, CreateEventW (a name of another type gives `ERROR_INVALID_HANDLE`), Waitable Timer Objects; the ReactOS sources were read for `NtSetTimer`/`NtCancelTimer` behaviour, never copied.
Benchmark baseline and result, if applicable: none. No existing path changed its cost: the APC queue gained a tag per entry (one `u64`) and the NT layer one more field; no workload uses timers. Idle cost of the scheduler: one blocked `poll` with no timeout, no tick (`a_one_shot_timer_fires_and_an_idle_scheduler_sleeps` counts one loop pass over 200 ms idle); it starts only at the first `NtSetTimer`.
Remaining limitations / external blockers / follow-up owners: blocker for [DONE]: a native Windows run of `m9_timer` (profile native-windows), which also confirms or refutes the D253 choices not observed natively: the signal reset by a set of a synchronization timer, one signal and one routine for an overdue periodic timer, the routine's time argument, a due time in the past firing at once, `PreviousState`/`CurrentState` as the signal state, `ERROR_NOT_SUPPORTED` for `fResume`, `CreateWaitableTimerExW` refusing an unknown flag, and the statuses for a bad `TimerType` or a negative `Period`. Not in this slice (Task 08's remaining work, D253): the ANSI forms (`CreateWaitableTimerA`, `CreateWaitableTimerExA`, `OpenWaitableTimerA`), `NtQueryTimer`, `NtSetTimerEx`, `NtSetTimer2`, `NtCreateTimer2`, `NtCancelTimer2` (POST rows), `CreateTimerQueue*` and the other timer-queue exports, `NtQueryTimerResolution`/`NtSetTimerResolution` and `timeBeginPeriod`, moving the threadpool's timer thread onto the scheduler and exposing the scheduler to user32 window timers and winmm (completion item 3), suspend/resume behaviour (the host is never woken; the monotonic clock does not count a suspend), the wake-alarm clocks (never used), and clock-jump and idle-CPU profiles beyond the unit tests. `ZwSetIRTimer`/`ZwCreateIRTimer` stay wontfix. Limitations: a timer's APC routine must lie in a loaded image, which is pinned (D250); the APC thread's identity is the synthetic thread id of the setter (an unregistered host thread never gets the APC, and its timer is cancelled at expiry); closing the last handle cancels a set timer (a routine already queued still runs); whether Windows keeps a set timer with a completion routine alive after its last handle closes is unverified.
Finished UTC and final revision or working-tree diff hash: 2026-11-11T09:35Z; the commit that adds this record on master. Task 08 stays [PROGRESS]: completion items 1 and 2 are ticked with the tests above; item 3 is open; the native run of `m9_timer` is required.

Execution record (second slice: completion item 3, the scheduler for its other users, threadpool timers)
Owner / agent / session: agent session, 2026-11-11.
Claimed UTC: 2026-11-11 (Task 08 already [PROGRESS], first slice recorded above).
Starting branch, HEAD and worktree changes: master at 2d8456c, clean.
Dependency evidence checked: D253 (the scheduler, the deadline heaps, the one-signal rule for overdue periods), D243, D244 (native Windows behaviour is authoritative), D245 (the APC queue, `queue_user_apc_to`), D250, D252 (APC delivery; unchanged here). `api/status.txt`/ledger: user32 `SetTimer` is a POST row, winmm `timeSetEvent` and `timeBeginPeriod` are Task 33 rows, all `missing`; `CreateTimerQueue*`/`SetTimerQueueTimer` stay POST/`missing`.
Current model (before any change): the runtime scheduler fired NT timers only. ntdll's threadpool (`guest-dlls/ntdll/src/pool.rs`) has one guest timer thread per process, spawned by `set_timer` at the first `TpSetTimer`/`TpSetTimerEx` with a due time: it walks the process-wide timer list under `timers_lock`, `submit`s each due timer's callback to its pool's queue (the pool's worker threads run it), and sleeps in `RtlWaitOnAddress` on `TIMERS_CHANGED` (`NtWaitForAlertByThreadId` with a relative timeout to the earliest due time, or none); a set or a cancel bumps the counter and wakes it. Due times are NT system times (a relative due time is converted at the set); the period is in ms. An overdue periodic timer was re-armed to `max(due + period, now)`, so it queued a second callback at once.
Measurement (`target/m9/task-08/slice2-threads.log`, `slice2-idle.log`; sources in `target/m9/task-08/slice2-measure/`: a kernel32-only program that sets N pool timers 60 s out and optionally one waitable timer, then sleeps; the host counts `/proc/<pid>/task` and per-thread context switches): host threads of the minwine process with no timer 3 (`guest-main`, `minwine`, `minwine-clock`); 1 pool timer 4; 64 pool timers 4 (one `guest-thread`); 1 waitable timer 4 (`minwine-timers`); 64 pool timers and 1 waitable timer 5. Over 2 s idle with 64 pool timers set: the guest timer thread 0 context switches, `minwine-timers` 0 (`minwine-clock` 128, unrelated). Conclusion (D254): the pool has no per-timer sleeping thread; its one thread is free when idle; and it cannot be removed by the runtime scheduler, because queueing a pool callback is guest code and the runtime enters guest code only on a guest thread at an alertable wait. Moving the deadlines would keep a guest thread, add an NT timer handle and a call per set, and start `minwine-timers` in pool-only processes (4 threads to 5). The guest thread is kept; no private system call was added (none after 92).
Design and decision entries: D254 (`docs/decisions/D254-m9-task-08-threadpool-timers-keep-one-guest-thread-host-timer-sinks-on-the-scheduler-amends-d253.md`), amending D253 (its `Amended by:` is D254; the index regenerated with `cargo xtask decisions --index`). Host timer sinks: `NtLayer::set_sink_timer(due, period, now, sink) -> SinkKey` and `cancel_sink_timer(key)` in the NT layer's two heaps (a `Deadline` now targets an NT timer, held weakly, or a sink key); keys come from the set-generation counter; due times, clocks, periods and the overdue rule are D253's; the scheduler thread runs a sink once per expiry under the NT-layer lock, with the NT layer, re-armed (or dropped) before it runs so it can cancel itself; `Runtime::set_sink_timer`/`cancel_sink_timer` start and wake the scheduler; `Fired` counts sinks. Pool timers: one callback per expiry, the next due time the first period boundary after now (D253's rule; unverified natively). `timeBeginPeriod`: not implemented (Task 33); D254 records that the timerfds already take 100 ns deadlines with no tick, so it has nothing host-wide to change and must not claim to. Ledger: regenerated with `docs/m9-ledger.awk` from `cargo xtask api-status --list '*'`; no row changes (`target/m9/task-08/slice2-ledger.diff` is empty): the pool timer rows stay `tested`, now citing `conformance:m9_timer` too (`CreateThreadpoolTimer`, `TpAllocTimer`, `TpSetTimer`, `TpSetTimerEx`, `TpWaitForTimer`, `TpReleaseTimer`). `docs/abi.md`: unchanged (no call number).
Changed files / exported APIs: commits 0f14a7f (D254, D253 amended, decision index), 85d4529 (sinks: `crates/nt-layer/src/{timers,lib}.rs`, `crates/nt-layer/src/tests/m6/timers.rs` 4 tests, `crates/gateway/src/tests/timers.rs` for the new `Fired` field, `crates/runtime/src/timers.rs`, `crates/runtime/src/dispatch/tests/apc/timers.rs` 1 test), aba7b66 (`guest-dlls/ntdll/src/pool.rs` re-arm, `tests/guest-progs/m9_timer.c` `pool` family, `tests/conformance/m9_timer/case.txt` comment, `api/status.txt`), then this record. No export added or removed.
Codegraph: not used for this slice; the pool and the scheduler were read whole at the lines named above, and the call sites that codegraph does not resolve (field and closure calls: `gw.with_nt_layer(|nt| nt.fire_due(..))`, `Fired { .. }` constructions, `set_timer`/`disarm` in `pool.rs`) were found with a text search (`grep -rn "Fired {"`, `grep -n timer pool.rs`).
Commands, exit codes and log paths (`target/m9/task-08/slice2-*`): `m9_timer` run directly before the pool change, with the new family: exit 1, `FAIL pool overdue calls 2` (`slice2-m9_timer-before-fix.log`); after it, three direct runs exit 0, `pool: ok`, `m9 timer: pass` (`slice2-m9_timer-run{1,2,3}.log`); a mutation that makes every sink deadline valid fails `a_cancelled_host_timer_never_runs_and_keys_are_never_reused`; the runtime sink test repeated 10 times, 10 ok. `timeout 900s cargo test -p nt-types -p nt-abi -p nt-layer -p runtime -p gateway -p sys -p xtask` 0 (nt-types 5, nt-abi 32, nt-layer 152, runtime 110, gateway 15 + 2, sys 87 + 1 + 1, xtask 92; `slice2-test.log`); `timeout 900s cargo clippy -p nt-types -p nt-abi -p nt-layer -p runtime -p gateway -p sys -p xtask --all-targets -- -D warnings` 0 (`slice2-clippy-host.log`); `timeout 900s cargo clippy --manifest-path guest-dlls/Cargo.toml --target x86_64-unknown-linux-gnu -p ntdll -p kernelbase -- -D warnings` 0 (`slice2-clippy-guest.log`); `cargo fmt --all --check` 0; `cargo xtask guest-dlls` 0, `check-guest-binaries` 0, `check-guest-unsafe` 0, `guest-progs` 0; `timeout 1800s cargo xtask conformance m9_timer k32_pool m9_apc m9_apc_unhandled m9_apc_caught m9_apc_unhandled_remaining m9_wait_races` 0, all seven ok (`slice2-conformance.log`); `timeout 1800s cargo xtask conformance --repeat 10 m9_timer` 0 (10 runs ok; `slice2-conformance-repeat10.log`); `timeout 900s cargo xtask m9-check --profile no-display m9_timer m9_apc m9_apc_unhandled m9_apc_caught m9_apc_unhandled_remaining m9_wait_races` 0, each pass (local) (`slice2-m9-check.log`); `timeout 300s cargo xtask decisions --check` 0 (254 entries), `targets --check` 0 (8 entries, 4 selected), `api-status --strict` 0, `check-nt-layer-deps` 0, `check-lints` 0. Not run: the full `cargo xtask conformance` suite and the fuzzer (no decoder changed).
Windows / compositor / hardware evidence and exact versions: none. No native Windows run; the `pool` family joins the native `m9_timer` run D253 already requires. No Wine run. Host Linux 7.3.1-1-cachyos. Microsoft documentation relied on, not re-read in this session: SetThreadpoolTimer (a NULL due time stops new callbacks, queued ones still run; a set cancels the previous timer); timeBeginPeriod is left to Task 33.
Benchmark baseline and result, if applicable: the thread and idle measurement above; no throughput benchmark. The NT-timer path is unchanged in cost (a `Deadline` holds an enum instead of a `Weak`; `fire_due` dispatches on it); a process with no sink pays one empty map.
Remaining limitations / external blockers / follow-up owners: blocker for [DONE] unchanged: the native Windows run of `m9_timer` (now also the `pool` family: one callback for an overdue periodic pool timer, the callback off the setting thread, NULL, re-set). Unverified natively (D254): one callback per expiry for an overdue periodic pool timer and its phase. Pool due times stay system times: a clock step moves a pending relative pool timer, and the guest thread's timeout is relative (an absolute pool due time does not follow a forward clock step until the thread wakes); Windows' behaviour is not observed. No consumer of the sinks exists: user32 window timers (POST) and winmm `timeSetEvent`/`timeBeginPeriod` (Task 33) are not implemented; when they are, a sink posts and a guest thread runs the callback. Everything the first slice left open stays open (ANSI forms, `NtQueryTimer`, the `NtSetTimer2` family, timer queues, `NtSetTimerResolution`, suspend/resume, clock-jump and idle-CPU profiles beyond the unit tests).
Finished UTC and final revision or working-tree diff hash: 2026-11-11; the commit that adds this record on master. Task 08 stays [PROGRESS]: completion items 1, 2 and 3 are ticked under minwine; the native run of `m9_timer` is required for [DONE].

Execution record (third slice: the native Windows run of `m9_timer`; Task 08 [DONE])
Owner / agent / session: the main session, 2026-11-11, with the user's approval of a `gh workflow` run on a GitHub-hosted Windows runner (the user's words: "Yes, use a runner in a workflow, after this run task 08 is DONE if everything succeeds").
Claimed UTC: 2026-11-11T15:00Z (second slice recorded above; the blocker for [DONE] was this run).
Starting branch, HEAD and worktree: master at 11e6089 (pushed); the workflow and run script committed and pushed as 84661a2 before the run.
Dependency evidence checked: the second slice's record; `m9-check native-windows` replay rules (`xtask/src/m9check.rs`, `replay_inner`); precedent `.github/workflows/m9-window-windows.yml` (a Linux build job and a `windows-2025` run job).
Changed files: `.github/workflows/m9-timer-windows.yml` (new, manual only: build on ubuntu-24.04 with the pinned llvm-mingw, run on windows-2025); `docs/m9-evidence/task08-windows/` (new: `run.ps1`, `observation.txt`, `winver.txt`, `environment.txt`, `hashes-run.txt`, `m9_timer-stdout.txt`, `m9_timer-stderr.txt`, `m9_timer-exit.txt`, `SHA256SUMS`); `tests/conformance/m9_timer/case.txt` (`windows-evidence`); `api/status.txt` and `api/STATUS.md` (remarks on the timer rows); this record and the header.
Native run: GitHub Actions run 43044381107 (workflow m9-timer-windows, dispatched on master at 84661a2). Build job: `m9_timer.exe` built on ubuntu-24.04 from that commit, SHA-256 `dbd3e26c60d8eabe51f3a850f86ed5137d198d341e568da028b63c1b64836945`; the run job checked the hash before running it. Windows: `Windows Server 2025 Datacenter`, 24H2, 10.0.26100.33674 (`winver.txt`). Output: every family `ok` (relative, absolute, periodic, synchronization, cancel, apc, generation, race, many, pool, names, errors), `m9 timer: pass`, exit 0, stderr empty.
Checks: `cargo xtask m9-check --profile native-windows --evidence docs/m9-evidence/task08-windows m9_timer` passes (`m9_timer: pass (recorded)`; SHA-256 of every retained file and the exe checked against `SHA256SUMS`, the build capture against the observation).
Host: a GitHub-hosted runner, not a Windows host the user controls. The validation matrix (`docs/m9-validation-matrix.md` §3.1) describes `native-windows` as "a Windows host the user controls"; the user approved this runner for this run. The earlier M9 native runs (Tasks 04 to 07) were on a WinBoat Windows VM the user controls. Decide whether a hosted runner counts for later `native-windows` evidence; the replay does not check the host.
Remaining limitations / follow-up owners: the fixture does not assert, so these stay unverified natively (D253): `PreviousState`/`CurrentState` as the signal state (`NtSetTimer`, `NtCancelTimer`); the last error of `SetWaitableTimer` with `fResume` (`ERROR_NOT_SUPPORTED` documented, `0` or unchecked in the fixture); the statuses for a bad `TimerType` and a negative `Period`. Limitations recorded in the first and second slices stand (suspend and resume, the wake-alarm clocks, the ANSI forms, `NtQueryTimer`, timer queues, the `NtSetTimerEx`/`NtSetTimer2` family, timer resolution, `timeBeginPeriod`, user32 and winmm consumers, Task 47 and the threadpool's guest thread).
Finished UTC: 2026-11-11; the commit that adds this record and the evidence on master. Task 08 is [DONE]: completion items 1, 2 and 3 are ticked, and the native run of `m9_timer` passed.

Follow-up record (D345, D346, 2026-11-17): the timer rows Task 08 left: ANSI waitable timers, NtQueryTimer, NtSetTimerEx, the timer2 family, the timer resolution and the timer queues.

```text
Execution record
Owner / agent / session: Claude (follow-up session claude.ai/code/session_01YAtxoRZY8tXzWbx869oFu4), at the user's request of 2026-11-17.
Claimed UTC: 2026-11-17 12:45 (Task 08 stays [DONE]; a follow-up).
Starting branch, HEAD and worktree changes: claude/charming-davinci-9w1s94 at 99a9a95 (after the Task 04 follow-up), clean.
Dependency evidence checked: D243, D245, D250, D253, D254 (D253 amended only in fact by D345's NtSetTimer negative-period status; header unchanged because D345 states it as a correction of Task 08's decoder, not of D253's rule).
Decision entries and scope-ledger rows: D345 (docs/decisions/D345-m9-task-08-follow-up-ntquerytimer-ntsettimerex-timer2-and-the-timer-resolution.md), D346 (docs/decisions/D346-m9-task-08-follow-up-the-timer-queues-and-the-ansi-waitable-timers.md). Rows (all M9-bounded, target later): kernel32 and api-ms-win-core-synch-ansi-l1-1-0 CreateWaitableTimerA, CreateWaitableTimerExA, OpenWaitableTimerA; kernel32 and api-ms-win-core-threadpool-legacy-l1-1-0 CreateTimerQueue, CreateTimerQueueTimer, ChangeTimerQueueTimer, DeleteTimerQueue (kernel32), DeleteTimerQueueEx, DeleteTimerQueueTimer; ntdll RtlCreateTimerQueue, RtlCreateTimer, RtlUpdateTimer, RtlDeleteTimer, RtlDeleteTimerQueue, RtlDeleteTimerQueueEx, NtQueryTimer, NtSetTimerEx, NtCreateTimer2, NtSetTimer2, NtCancelTimer2, NtSetTimerResolution; companion NtQueryTimerResolution (post-M9, status line added) and the Zw aliases.
Changed files / exported APIs: crates/nt-types (syscalls 139-145, STATUS_TIMER_RESOLUTION_NOT_SET), crates/nt-abi (decoders; NtSetTimer's negative period is STATUS_INVALID_PARAMETER_6), crates/nt-layer (timers.rs query, IRTimer flag, resolution; waits.rs Timer2 creation; objects.rs IRTimer type name; lib.rs), crates/runtime (timers.rs query_timer, set_timer2, cancel_timer2, set_timer_resolution; dispatch.rs), guest-dlls/ntdll (stubs.rs, tqueue.rs new, exports.def +20), guest-dlls/kernelbase (pool.rs timer queues, sync.rs high-resolution timers through NtCreateTimer2, exports.def +6), guest-dlls/kernel32 (first own code: lib.rs ANSI timers, imports.rs new, build.rs imports kernelbase, exports.def), tests/guest-progs/m9_timer_probe.c and m9_timerqueue.c, tests/conformance/m9_timer_probe and m9_timerqueue, docs/abi.md, api/status.txt, api/STATUS.md, docs/m9-api-scope.tsv.
Callers of shared functions edited (Codegraph MCP unavailable in this session; callers found with Grep): nt-layer timers::set (NtLayer::set_timer: runtime set_timer for NtSetTimer, NtSetTimerEx, NtSetTimer2; runtime timer tests), the family adoption path's TimerState rebuild (timers::adopt_orphans), waits::create (NtRequest::CreateSync for every sync object), objects::type_name (NtQueryObject); runtime set_timer (dispatch for NtSetTimer, NtSetTimerEx, set_timer2), cancel_timer (NtCancelTimer, cancel_timer2); kernelbase CreateWaitableTimerExW (CreateWaitableTimerW, kernel32 CreateWaitableTimer(Ex)A, programs).
Commands, exit codes and log paths: target/m9/task-08/followup/exits.txt: cargo test -p nt-types 0 (after the lookup test's new last number), nt-abi 0, runtime --lib timers 0, nt-layer 101 with one failure, tests::m4::a_new_file_can_be_created_read_only, which also fails on the unmodified tree because this session runs as root (nt-layer-baseline-readonly.log); cargo xtask conformance m9_timerqueue m9_timer m9_apc m9_tpio m9_iocp 0; cargo xtask m9-check --profile no-display m9_timerqueue m9_timer 0.
Windows / compositor / hardware evidence and exact versions: m9-inherit-windows, windows-2025, Windows Server 2025 24H2 build 10.0.26100.33674: probe runs r1 44077468717 (8699809; no hashes), r2 44079918869 (6a56425), r3 44080807126 (71c8f32), r4 44082599385 (a080bbb; complete, the fixture's expectations), docs/m9-evidence/task08-timer-probe-r{1..4}-windows; fixture run r1 with probe r5, run 44140216844 from edf2216: m9 timerqueue: pass, exit 0 (task08-timerqueue-r1-windows, task08-timer-probe-r5-windows); cargo xtask m9-check --profile native-windows m9_timerqueue 0.
Benchmark baseline and result, if applicable: not applicable (no change to a measured path: timer queues are new).
Remaining limitations / external blockers / follow-up owners: the resolution request changes no timer (the host's resolution applies; Task 33 owns any claim about the kernel tick); timer2 periods are whole milliseconds and the no-wake and coalescing tolerances are not used; a self-delete with INVALID_HANDLE_VALUE returns STATUS_PENDING instead of deadlocking; WT_TRANSFER_IMPERSONATION transfers nothing; a named high-resolution timer stays a Timer (not observed natively).
Finished UTC and final revision or working-tree diff hash: 2026-11-17, the commit that adds this record.
```

### Task 09 [DONE] — Define pending-I/O ownership, terminal completion and NT decoding

**Dependencies:** 05. **Primary files:** `crates/nt-abi/src/lib.rs`;
`crates/nt-layer/src/{files,handles}.rs`; runtime I/O state; `docs/abi.md`.

**Implementation instructions**

1. Define request states `Prepared -> Submitted -> Terminal -> Published ->
   Retired`, with cancellation as a competing request, not immediate retirement.
   Assign generation-stamped IDs, initiating process/TID, owned file object,
   offset/length, owned data, guest IOSB/buffer addresses, event reference,
   completion-port association and optional APC descriptor.
2. Extend NT read/write decoding to accept and validate event/APC arguments,
   synchronous vs asynchronous file options, offsets, flags and alignment.
   Retain the existing synchronous semantics and D95's outside-mutex execution.
   Define exactly which successful immediate operations still generate signals,
   APCs or IOCP packets, using documented/native evidence.
3. Baseline reads/writes use bounded host staging memory, not borrowed guest
   buffers or IOSBs on a wrapper's stack. Completion probes guest destinations
   through guarded copies and records copy-out failure. Specify the order:
   data/IOSB visibility before event/port/APC publication; exactly one terminal
   publication; no guest writes after process shutdown commits.
4. Closing/reusing a numeric handle does not retarget a request. Cancel/close,
   VM unmap/protect, allocation failure, invalid completion addresses and process
   exit each get an explicit outcome and cleanup rule. A cancel CQE cannot free
   memory still referenced by the original operation.

**Validation:** deterministic injected executor tests all state transitions,
out-of-order completions, short I/O, EOF, stale IDs and output faults. Document
Windows contracts in per-operation tables before the ring task consumes them.

**Completion items**

- [x] State/ownership/publication contracts have executable race tests (under minwine; D255): `nt_layer::pending::tests` (16, an injected executor: every transition and its refusal from every other state, one publication only, stale ids after slot reuse, out-of-order completions, short reads, end of file, immediate failures, pended requests, copy faults on the buffer and on the IOSB, a lost APC, the port slot after the event, cancel before and after the original completion with the cancel's own ticket, the request and staging bounds, shutdown, and `a_completion_from_another_thread_races_publication_exactly_once`: 50 rounds of 16 requests completed on 16 threads, half with a racing cancel); `nt_layer::tests::m9_io` (9, through the decoder: the IOSB visible before the event is set, close and handle reuse mid-request, a late completion after the exit commits); `gateway::tests::requests` (2, guarded copies under the lock). Mutations: signalling the event before the guest copies fails 8 tests; letting a cancel completion end a submitted request fails `cancel_competes_with_completion_and_never_frees_the_staging_early`. No native run.
- [x] Decoder no longer rejects legitimate event/APC requests categorically: `nt_abi::tests::read_and_write_carry_their_event_and_apc_arguments`; the event is checked as `NtSetEvent` checks it and the routine by D250's image rule (`nt_layer::tests::m9_io::the_event_is_checked_before_the_operation_begins`, `runtime::dispatch::tests::apc::a_write_apc_routine_is_checked_pinned_and_run_by_its_thread`).
- [x] No pending operation relies on a guest-wrapper stack object remaining alive (closed on the NT-layer pended path, D256): `nt_layer::pending::tests::a_pended_request_publishes_only_to_what_it_captured_after_the_submitting_frame_returns` (two requests of an asynchronous file object prepared, submitted and pended from a frame's locals, which the frame overwrites and drops before it returns; another thread completes them; the copies go only to the read buffer and IOSB addresses captured at submission, data before IOSB, never to the frame's stack range; each event set is the one captured and each APC's argument is the captured IOSB address; a racing cancel keeps the staging with the executor until the original completion; late completions and cancels of the retired ids are stale; `Requests`, `Job` and `Completion` are `Send + 'static`, so no request can borrow a frame). The kernelbase part (the stack `IO_STATUS_BLOCK` and offset of `ReadFile`/`WriteFile`, `OVERLAPPED.Internal`) moved to Task 11 (D256). The note before D256, kept as written: Host side done (D255: a write's data, the offset and key copied in at decode, a read through host staging, a synchronous request published before its call returns); open because no request can pend before Task 10/11 and kernelbase's `ReadFile`/`WriteFile` still pass a stack `IO_STATUS_BLOCK` and offset (correct only because every file is synchronous). Task 11 must pass `OVERLAPPED.Internal` and `hEvent` for overlapped handles; a test of a pended request then closes this item.

Execution record (first slice: the request state machine, publication order and the read/write completion arguments)
Owner / agent / session: agent session, 2026-11-11.
Claimed UTC: 2026-11-11 (Task 05 [DONE]; commit 1923db8 moved this task to [PROGRESS] with D255).
Starting branch, HEAD and worktree changes: master at dc55512, clean.
Dependency evidence checked: Task 05 [DONE]; Tasks 06, 07, 08 [DONE] and their records (engine events, `NtLayer::queue_user_apc_to`, D250's image rule, the scheduler); D95 (outside-mutex file I/O), D45 (copy-out, EOF IOSB), D58, D117/D189 (`ReadFileEx`/`WriteFileEx` stay stub, `CancelIoEx` partial), D218, D243, D244, D245, D252, D253, D254.
Current model (before any change): `decode_read_file`/`decode_write_file` refused a non-zero `Event` or `ApcRoutine` with `STATUS_NOT_SUPPORTED`. A read or write resolved its object under the lock (`files::prepare_io`), ran in `IoOp::run` outside it (D95) and returned an `NtReply` the gateway copied to the guest after releasing the lock, rechecking `serves` first (a window remained between the recheck and the copy). A read's data was already staged in a host `Vec`, a write's data copied in at decode. No request record, no ids, no cancellation; `NtCreateFile` refuses asynchronous opens; kernelbase `ReadFile`/`WriteFile` pass a stack IOSB and offset and no event.
Design and decision entries: D255 (`docs/decisions/D255-m9-task-09-pending-io-requests-terminal-publication-and-read-write-completion-arguments-amends-d95.md`), amending D95 (`Amended by: D255`; index regenerated with `cargo xtask decisions --index`): `Prepared -> Submitted -> Terminal -> Published -> Retired` in `crates/nt-layer/src/pending.rs` (`Requests`, one per process in the NT layer, no I/O backend; `CopyOut` and `Notify` injected); generation-stamped ids; cancellation a competing request with its own ticket, whose completion never ends the request or frees its staging; retirement waits for an outstanding cancel's completion; bounds 4096 requests and 256 MiB staging; publication under the NT-layer lock: a read's data, the IOSB, the event, then the APC (or a port packet, Task 12); an immediate request notifies only after a non-error status, a pended one always, once; nothing is written or notified after the exit commits or for a thread no longer served. The per-operation Windows contract table is in D255, each cell marked documented (Microsoft Learn: ZwReadFile, ZwWriteFile, ReadFile, ReadFileEx, OVERLAPPED, SetFileCompletionNotificationModes, CancelIoEx, read 2026-11-11) or undocumented (minwine's choice, unverified). Ledger: regenerated with `docs/m9-ledger.awk` from `cargo xtask api-status --list '*'`; no row changes (`target/m9/task-09/ledger.diff` empty). The private `io-request-family` row stays `missing`: this slice adds no private call.
Changed files / exported APIs: commits 1923db8 (claim, D255, D95 amended, index), 8e7032c (implementation and tests), fbd0728 (`docs/abi.md` "M9 read and write requests (D255)", `api/status.txt` remarks and test lists of `NtReadFile`, `NtWriteFile`, `ZwReadFile`, `ZwWriteFile`), then this record. `crates/nt-types/src/status.rs` (`NtStatus::is_error`, `STATUS_CANCELLED`); `crates/nt-abi/src/lib.rs` (`IoNotify`, `notify` on `NtRequest::ReadFile`/`WriteFile`, the refusal removed); `crates/nt-layer/src/pending.rs` (new), `files.rs` (`prepare_data`: handle, access, event, offset and alignment checks, request, submit; `IoOp` split into `Target` and `Work`, the blocking executor returns a `pending::Completion`), `lib.rs` (`Unblocked::Io`, `NtLayer::{requests, complete_io, complete_io_recorded}`, the registry closed at the exit commit, `cancel_file` at last-handle close, `LayerNotify`), `threads.rs` (`queue_apc_in`); `crates/gateway/src/lib.rs` (publication under the lock through `GuestCopy`); `crates/runtime/src/dispatch.rs` (the `ApcRoutine` of `NtReadFile`/`NtWriteFile` pinned by D250's rule). No syscall number, argument count or export changed; no guest code changed. Tests: `crates/nt-layer/src/pending/tests.rs` (16), `crates/nt-layer/src/tests/m9_io.rs` (9), `crates/nt-layer/src/tests/m4.rs` (2 updated), `crates/nt-abi/src/tests.rs` (1 new, 2 updated), `crates/gateway/src/tests/requests.rs` (2), `crates/runtime/src/dispatch/tests/apc.rs` (1), `crates/nt-types/src/status.rs` (1 extended).
Codegraph: `codegraph_context` for the read/write path; `codegraph_impact` on `prepare_io` and `drop_handle`, `codegraph_callers` on `decode_read_file`; one `codegraph_explore` (`cancel_io`, `FileObject`, `contains_file`, `release_locks`, `check_locks`). Gaps: codegraph does not resolve module-path and field calls (`files::prepare_io` from `NtLayer::dispatch`, `waits::sync_of`, `threads::queue_apc_to`, the `Unblocked`/`Blocking` matches in the gateway and tests, `gw.with_nt_layer(..)` closures); those were found with a text search (`grep -rn "Unblocked::\|ReadFile {\|WriteFile {"`), and the gateway, runtime and test harness files were read with Read.
Commands, exit codes and log paths (`target/m9/task-09/`): `timeout 900s cargo test -p nt-types -p nt-abi -p nt-layer -p runtime -p gateway -p sys -p xtask` 0 (gateway 17 + 2, nt-abi 33, nt-layer 177, nt-types 5, runtime 111, sys 87 + 1 + 1, xtask 92; `test.log`); `timeout 900s cargo clippy -p nt-types -p nt-abi -p nt-layer -p runtime -p gateway -p sys -p xtask --all-targets -- -D warnings` 0 (`clippy-host.log`); `cargo fmt --all --check` 0 (`fmt.log`); mutations: the event set before the guest copies, 8 of the 29 tests the `pending m9_io` filter selects fail (`mutation-event-first.log`), a cancel completion ending a submitted request, `cancel_competes_with_completion_and_never_frees_the_staging_early` fails (`mutation-cancel-ends.log`), both reverted; `timeout 1800s cargo xtask conformance ntdll_io ntdll_m4 ntdll_section ntdll_section_selfcheck k32_file_mapping k32_basics crt_files21 msvcrt_stdio hello ntdll_selfcheck m9_apc m9_apc_caught m9_apc_unhandled m9_apc_unhandled_remaining m9_wait_races m9_timer` 0, all 16 ok (`conformance.log`); `timeout 3600s cargo xtask conformance` 0: 145 ok, 0 failed, 9 skipped (the `since = M9` cases, by design while `IMPLEMENTED = 8`; the six named above ran) (`conformance-full.log`, sha256 e260d4f9cc019801…); `cd fuzz && timeout 600s cargo fuzz run --debug-assertions nt_decode -- -max_total_time=120` 0 (16.7 M runs, no crash; `fuzz-nt_decode.log`); `cargo xtask api-status --write` 0, `api-status --strict` 0, ledger regeneration 0 with an empty diff; `timeout 300s cargo xtask decisions --check` 0 (255 entries), `targets --check` 0, `check-nt-layer-deps` 0, `check-lints` 0 (`final-checks.log`). Not run: guest clippy, `guest-dlls`, `guest-progs`, `check-guest-binaries`, `check-guest-unsafe` (no guest code changed).
Windows / compositor / hardware evidence and exact versions: none. No native Windows run and no new fixture; the D255 cells marked undocumented are unverified (D244). No Wine run. Host Linux 7.3.1-1-cachyos. The ReactOS sources were consulted for behaviour only (the `STATUS_INVALID_PARAMETER` of the offset and alignment rules), never copied.
Benchmark baseline and result, if applicable: none. Per read or write the NT layer now records and retires one request (a slot reuse, no allocation after warm-up) and copies the reply to the guest under the NT-layer lock instead of after it; no workload was measured.
Remaining limitations / external blockers / follow-up owners: completion item 3 is open (Task 11: kernelbase must pass `OVERLAPPED.Internal` as the IOSB and `hEvent` as the event for overlapped handles; then a pended request's test closes it). Task 10 consumes D255: its reactor is a second executor that owns staging from submit to the original CQE, gives its cancel SQE the ticket's identity, calls `pend` before returning `STATUS_PENDING`, wires `NtCancelIoFileEx` to `request_cancel` (it still answers `STATUS_NOT_FOUND`, D117) and decides thread-exit cancellation (`cancel_thread` exists, not called) with native evidence. Task 11 opens asynchronous file objects and replaces the pseudo-overlapped wrappers (`ReadFileEx`/`WriteFileEx` stay stub). Task 12 fills `PortAssociation` and `Notify::post_port` (the NT layer answers `STATUS_NOT_SUPPORTED`; no request has a port). Not in this slice: event/APC arguments of `NtQueryDirectoryFile`, `NtLockFile`, device and FS controls; a file handle as a wait object stays always signalled. Unverified natively (D255): the event left reset and no APC after `STATUS_END_OF_FILE`, a failure or a copy fault; the APC on a synchronous file object; the statuses of the offset and alignment rules. Limitations: a read's data is consumed before a copy fault is found (D45); an `ApcRoutine` outside every loaded image is refused (D250); host allocation failure aborts rather than failing the request.
Finished UTC and final revision or working-tree diff hash: 2026-11-11; the commit that adds this record on master. Task 09 stays [PROGRESS]: completion items 1 and 2 are ticked with the tests above; item 3 is open until Task 11 makes a request pend.

Closure (completion item 3; Task 09 [DONE])
Owner / agent / session: agent session, 2026-11-11, on the user's decision recorded as D256 (`docs/decisions/D256-m9-task-09-item-3-closes-on-the-nt-layer-pended-path-the-kernelbase-overlapped-path-moves-to-task-11.md`): item 3 closes on the NT-layer pended path; the kernelbase stack `IO_STATUS_BLOCK` and `OVERLAPPED.Internal` move to Task 11 as a named follow-up, which breaks the cycle Task 09 item 3 -> Task 11 -> Task 10 -> Task 09. D255 is unchanged.
Starting branch, HEAD and worktree: master at d43b7dc, clean.
Commits: 7194677 (D256 and the index), f4f5557 (the test), then this entry.
Evidence: the existing tests used constant addresses and no frame (`a_pended_request_always_publishes_once_with_its_iosb`) or no recorded copies (`a_completion_from_another_thread_races_publication_exactly_once`), so one test was added: `nt_layer::pending::tests::a_pended_request_publishes_only_to_what_it_captured_after_the_submitting_frame_returns` (described at item 3).
Commands, exit codes and log paths (`target/m9/task-09/closure-*`): `timeout 900s cargo test -p nt-types -p nt-abi -p nt-layer -p runtime -p gateway -p sys -p xtask` 0 (nt-layer 178; `closure-test.log`); `timeout 900s cargo clippy ... --all-targets -- -D warnings` 0 after one fix (`clippy::type_complexity` in the new test; `closure-clippy.log`); `cargo fmt --all --check` 0; `timeout 300s cargo xtask decisions --check` 0 (256 entries), `targets --check` 0, `api-status --strict` 0, `check-nt-layer-deps` 0, `check-lints` 0 (`closure-xtask-*.log`); `timeout 1800s cargo xtask conformance m9_apc m9_apc_caught m9_apc_unhandled m9_apc_unhandled_remaining m9_callback_abi m9_platform_video m9_timer m9_wait_races m9_window k32_file_mapping ntdll_section ntdll_io ntdll_m4 ntdll_section_selfcheck k32_basics crt_files21 msvcrt_stdio` 0, all 17 ok (the nine M9 cases, the two whose `case.txt` names `ReadFile`/`WriteFile`, and Task 09's file-I/O set; `m9_platform_video` and `m9_window` ran on this host's Wayland session; `closure-conformance.log`). Not run: guest clippy and the guest build checks (no guest code changed); no native run (none is part of this closure, D256).
Not claimed (D256): the kernelbase path is not tested; no guest request can pend before Tasks 10 and 11.
Finished UTC: 2026-11-11; the commit that adds this entry on master. Task 09 is [DONE]: items 1, 2 and 3 are ticked with evidence.

### Task 10 [DONE] — Implement the io_uring reactor and race-safe cancellation

**Dependencies:** 02, 09. **Primary files:** new `crates/sys` ring boundary;
safe runtime reactor/request registry; syscall/error mappings; shutdown logic.

**Implementation instructions**

1. Create a bounded ring per application process with a single owning reactor
   thread and owned command queues. Probe required read/write/poll/timeout/
   cancellation operations. Batch SQ submission/CQ draining while preserving
   Task 09 publication order. Use explicit backpressure, never unbounded
   allocations or one host thread per outstanding file read.
2. SQE user_data identifies request ID plus operation kind/generation. Handle
   CQ overflow/backpressure, short I/O, `EINTR`, `EAGAIN`, filesystem errors,
   ring failure and partial submission. Retain staging allocations until the
   final originating completion; the cancel operation has its own identity.
3. Translate cancellation outcomes without promising success when the operation
   already won. Notify terminal state exactly once. Drain/cancel during orderly
   shutdown, stop guest copy-out, and avoid waiting forever on a failed reactor.
4. Feed timerfd/eventfd/inotify/pidfd readiness through poll operations where
   appropriate; never consume SDL's Wayland fd. Do not enable SQPOLL, IOPOLL,
   registered buffers/files, provided-buffer rings or zero-copy by default.
   Evaluate them with Task 44 and keep mandatory-feature failures explicit.

**Validation:** injected SQ/CQ errors plus real regular-file/pipe traffic,
10,000-request bounded-resource stress and cancel-vs-complete permutations;
disabled-ring diagnostic profile. [io_uring setup](https://man7.org/linux/man-pages/man2/io_uring_setup.2.html).

**Completion items**

- [x] Real asynchronous traffic and cancellation pass the state model tests (under minwine, host tests through the gateway, the NT layer's request registry and a real ring; no guest program can open an asynchronous file object before Task 11): `runtime::io::tests::regular_file_reads_and_writes_complete_after_their_call_returned` (`STATUS_PENDING`, the IOSB untouched until completion, bytes checked by an independent `std::fs::read`, end of file, a read up to the end), `pipe_reads_pend_until_data_and_return_what_one_read_got` (a pipe read pending until written, the writer's close as end of file, a pipe write read back by the other end, `STATUS_PIPE_BROKEN`), `a_cancelled_pipe_read_completes_cancelled_and_retires_after_both_completions` (`NtCancelIoFileEx` by IOSB: `STATUS_CANCELLED`, the waiter released, retirement after both completions, not found once terminal), `cancel_and_completion_race_and_exactly_one_outcome_is_published` (300 rounds of a pipe read, a write and a cancel on another thread: 199 completed, 101 cancelled in the recorded run, exactly one outcome each, every byte accounted for, no stale completion), `a_cancel_in_the_backlog_ends_the_request_without_the_kernel`; `nt_layer::tests::m9_async` (9, an injected executor through the decoder: pend, publication at completion, refusals, cancel-before and cancel-after completion, a cancel the executor cannot take, last close, thread exit, shutdown); `sys::uring::tests::ring` (5, the ring alone).
- [x] Resource use is bounded; original buffers survive all cancel/completion races (under minwine): `ten_thousand_requests_stay_within_the_bounds_and_move_every_byte` (10,000 writes then 10,000 reads of distinct 64-byte ranges, each checked: at most 4096 live requests and 256 KiB staged, at most 255 operations in the ring of 256, a backlog of at most 4066 within the queue's 9216, 55 calls refused by the request bound and retried, no stale completion; `target/m9/task-10/io-nocapture.log`); the ring keeps a buffer until its own completion and leaks it if dropped first (`a_pipe_read_pends_until_written_and_a_cancel_has_its_own_completion`, `a_ring_dropped_with_a_read_in_flight_leaks_its_buffer_instead_of_freeing_it`); a cancelled read's buffer is never written (`a_cancelled_pipe_read_...`); the cancel's completion never ends the request (`cancel_before_completion_keeps_the_staging_until_the_original_completion`). Mutations: a cancel completion that also ends the request fails `cancel_and_completion_race_and_exactly_one_outcome_is_published` (`mutation-cancel-ends.log`); dropping the wake poll's reserved slot fails the 10,000-request stress (`mutation-no-wake-slot.log`); both reverted.
- [x] Ring shutdown and failure cannot leave guest waiters stranded (under minwine): `stopping_the_reactor_releases_pending_waiters_within_its_bound` (a pending pipe read's waiter released `STATUS_CANCELLED` within the 1 s wind-down; later requests `STATUS_IO_DEVICE_ERROR` before they begin), `injected_submission_errors_retry_or_fail_the_ring_without_stranding_waiters` (`EBUSY` retried; a fatal `EBADF` fails the ring, every pending waiter released, the reason reported once), `injected_completion_errors_short_counts_and_retries` (a short read resubmitted, `EINTR`, `EAGAIN` after a poll, `EIO`, `ENOSPC`, `EINTR` past its retries), `a_late_completion_after_the_exit_commits_writes_nothing`, `a_disabled_ring_refuses_asynchronous_requests_visibly` (`MINWINE_IO_URING=off`: `STATUS_NOT_SUPPORTED` before anything, the reason once, synchronous files unaffected).

Execution record (first slice: the ring, the reactor, the request executor and NT cancellation)
Owner / agent / session: agent session, 2026-11-11.
Claimed UTC: 2026-11-11 (Task 09 [DONE] by D256 at ec1b2db).
Starting branch, HEAD and worktree changes: master at ec1b2db, clean.
Dependency evidence checked: Task 02 [DONE] (D218, D226, D227: the io_uring probes `sys::uring::{setup, opcodes, disabled_sysctl}` and the five required opcodes `READ`, `WRITE`, `POLL_ADD`, `TIMEOUT`, `ASYNC_CANCEL`, doctor checks `io_uring.setup` and `io_uring.op.*`; the pinned `io-uring` 0.7.15); Task 09 [DONE] via D256 (D255: `crates/nt-layer/src/pending.rs`, the second executor's contract: staging owned from submit to the original completion, the cancel's own ticket, `pend` before `STATUS_PENDING`, `NtCancelIoFileEx` to wire, thread-exit cancellation to decide); D95 and D243 (no blocking host work under the NT-layer lock; waits outside it); D92 (host `unsafe` only in `sys`); D253/D254 (the timer scheduler's thread, the model for a lazily started runtime thread).
Design and decision entries: D257 (`docs/decisions/D257-m9-task-10-one-bounded-io-uring-reactor-per-process-and-its-request-executor.md`: the ring, its thread, the command queue, `user_data`, completions, staging, failure, shutdown, polls, the disabled ring, which requests use it) and D258 (`docs/decisions/D258-m9-task-10-ntcanceliofileex-finds-requests-a-request-survives-its-thread-the-last-close-cancels.md`: `NtCancelIoFileEx`, thread exit, last close), committed with this claim before any implementation. Microsoft Learn pages read for D258 on 2026-11-11: CancelIoEx, CancelIo, Canceling Pending I/O Operations, CloseHandle, Synchronous and Asynchronous I/O; the kernel-mode NtCancelIoFileEx page answered HTTP 404.
Settled during implementation (not in D257's text): a ring that failed or stopped refuses later requests with `STATUS_IO_DEVICE_ERROR` (D257 says only that they fail before they begin); a cancel of a request still in the reactor's backlog ends it at once with `found = true` and no kernel operation; the wake poll keeps one ring slot, so at most 255 other operations are in the ring; the wind-down pushes its cancels as completions make room and waits until the ring is empty (the wake poll included) or the second passes. Ledger: regenerated with `docs/m9-ledger.awk` from `cargo xtask api-status --list '*'`; no row changes (`target/m9/task-10/ledger.diff` empty). The private `io-reactor-bridge` row (T10) stays `missing`: the reactor adds no private call; it is reached only through `NtReadFile`/`NtWriteFile` and the runtime's `Reactor::poll`.
Changed files / exported APIs: commits 315d355 (claim, D257, D258, index), da1aa2c (`crates/sys/src/uring.rs`: `Ring`, `Op`, `Cqe`, `PushError`, `Holder`, `REQUIRED`, `leaked`), 69a7369 (`crates/nt-layer/src/pending.rs`: `RequestId::{to_raw, from_raw}`, `CancelTicket::request`, `AsyncJob`, the `Executor` trait, `Requests::cancel_matching`; `files.rs`: `Prepared`, the asynchronous path of `prepare_data`, `cancel_io` through the registry; `lib.rs`: `NtLayer::{set_executor, complete_request, cancel_completed, insert_host_file}`, `send_cancels`, the last close sending tickets; `handles.rs`: `AsFd for FileObject`; `crates/gateway/src/lib.rs`: `InProcessGateway::{complete_request, cancel_completed}`; tests `crates/nt-layer/src/tests/m9_async.rs`), 0f8fccd (`crates/runtime/src/io.rs`: `Reactor`, the executor handle, the thread loop, `Faults`; `dispatch.rs`: the reactor installed by `Runtime::new_in_process`, the once-only log after `NtReadFile`/`NtWriteFile`; `crates/sys/src/{notify,timer,uring}.rs`: `wake_eventfd`, `signal`, `drain`, `create_monotonic`, `arm_once`, `codes`; tests `crates/runtime/src/io/tests.rs`), 8c6b11a (`api/status.txt` `NtCancelIoFileEx`/`ZwCancelIoFileEx` remarks and tests, `docs/abi.md` "M9 io_uring reactor and NtCancelIoFileEx (D257, D258)", the race test's stale check), then this record. No call number, argument count, export or guest code changed.
Codegraph: `codegraph_context` for the read/write path (`cancel_io`, `prepare_data`'s neighbours); the rest of `files.rs`, `lib.rs`, the gateway, `runtime/src/timers.rs` and `dispatch.rs` were read with Read at the lines edited, since codegraph does not resolve module-path calls (`files::prepare_data`, `files::cancel_io` from `NtLayer::dispatch`), field calls (`self.pending.cancel_file`, `b.executor`) or closures (`gateway.with_nt_layer(|nt| nt.set_executor(..))`); those were found with `grep -rn "files::prepare_data\|files::cancel_io\|new_in_process("`. `codegraph_callers`: `drop_handle` (1: `close`), `new_in_process` (1 indexed: `runtime::run`; the text search adds `spawn.rs` and two dispatch tests); `codegraph_impact` on `prepare_data` found no caller (the module-path gap). Recorded honestly: impact and callers were run after the first edit of these functions, before their commit, not before the edit.
Commands, exit codes and log paths (`target/m9/task-10/`): `timeout 900s cargo test -p nt-types -p nt-abi -p nt-layer -p runtime -p gateway -p sys -p xtask` 0 (gateway 17 + 2, nt-abi 33, nt-layer 187, nt-types 5, runtime 123, sys 92 + 1 + 1, xtask 92; `test.log`, sha256 10b81fc4af6d01d7…); `timeout 900s cargo clippy -p nt-types -p nt-abi -p nt-layer -p runtime -p gateway -p sys -p xtask --all-targets -- -D warnings` 0 (`clippy-host.log`); `cargo fmt --all --check` 0 (`fmt.log`); the same three at each implementation commit (`ring-*.log`, `slice-nt-*.log`, `slice-reactor-*.log`, all 0); the reactor tests repeated 20 times, 20 of 20 ok (`io-repeat20.log`), and 40 times before the race test gained its stale check; mutations above (`mutation-*.log`); `timeout 300s cargo xtask decisions --check` 0 (258 entries), `targets --check` 0 (8 entries, 4 selected), `api-status --strict` 0, `check-nt-layer-deps` 0, `check-lints` 0 (`xtask-*.log`); `cargo xtask api-status --write` 0; ledger regeneration 0 with an empty diff; `timeout 1800s cargo xtask conformance m9_apc m9_apc_caught m9_apc_unhandled m9_apc_unhandled_remaining m9_callback_abi m9_platform_video m9_timer m9_wait_races m9_window k32_file_mapping ntdll_section ntdll_io ntdll_m4 ntdll_section_selfcheck k32_basics crt_files21 msvcrt_stdio m8b_k32 m8b_selfcheck` 0, all 19 ok (the nine M9 cases on this host's Wayland session, the two cases whose `case.txt` names `ReadFile`/`WriteFile`, Task 09's file-I/O set, and the two cases of `NtCancelIoFileEx`'s status row; `conformance.log`). Not run: guest clippy, `guest-dlls`, `guest-progs`, `check-guest-binaries`, `check-guest-unsafe` (no guest code changed); the fuzzer (no decoder changed); the full conformance suite.
Windows / compositor / hardware evidence and exact versions: none. No native Windows run and no new fixture. No Wine run. Host Linux 7.3.1-1-cachyos, io_uring available (`kernel.io_uring_disabled` not set). D257's and D258's undocumented choices are unverified natively.
Benchmark baseline and result, if applicable: none measured against a baseline. The synchronous path is unchanged in cost except one `Option` check and, for an asynchronous file object only, the byte-range-lock table read under the lock. The stress run moves 20,000 requests in well under a second in a debug build; no throughput claim is made (Task 44 measures).
Remaining limitations / external blockers / follow-up owners: blocker for [DONE]: the guest-visible case family the validation matrix assigns to Task 10 (`m9_uring_*`, no-display: real regular-file and pipe traffic and the 10,000-request stress from a guest program) and an end-to-end run of the disabled-ring diagnostic (the `minwine[guest]:` line after a refused request) need a guest-openable asynchronous file object, which is Task 11's (`NtCreateFile` refuses one; Task 11 depends on Task 10). That is the same shape of cycle D256 resolved for Task 09; the user decides whether these move to Task 11 or Task 10 opens asynchronous files itself. Everything else for the completion items is done above. Follow-ups: Task 11 opens asynchronous file objects, passes `OVERLAPPED.Internal`/`hEvent` (D256), implements `CancelIo` (the calling thread's requests: `Requests::cancel_thread`, D258) and `CancelIoEx`, and adds the native fixture that decides D258's thread-exit rule; Task 12 posts port packets (`Notify::post_port`); Task 14 (pidfd) and Task 16 (inotify) use `Reactor::poll`; Task 15 pipes get real pipe file objects (the reactor already handles pipe descriptors); Task 44 evaluates SQPOLL, IOPOLL, registered buffers and files, provided-buffer rings and zero-copy, and whether the timer scheduler should move onto the ring. Limitations: the blocking executor still cannot cancel (a synchronous request another thread is blocked in is not found, D258); an asynchronous append or `FILE_WRITE_TO_END_OF_FILE` write, or any request while a byte-range lock exists in the process, completes on the calling thread (D257); a failed ring leaks the buffers and descriptors of the operations it could not finish; the ring's first creation and thread start happen under the NT-layer lock, once per process.
Finished UTC and final revision or working-tree diff hash: 2026-11-11; the commit that adds this record on master. Task 10 stays [PROGRESS]: completion items 1, 2 and 3 are ticked under minwine with the tests above; the guest `m9_uring_*` family and the end-to-end disabled-ring run are blocked on Task 11 (above).

Closure (2026-11-11, D259): the user decided that Task 10 closes on its host tests, with its three completion items ticked as recorded above. The guest `m9_uring_*` family and the end-to-end disabled-ring run move to Task 11 (D259). Task 10 is `[DONE]`.

Reopened and closed again (2026-11-12, D265, plan rule 4). Reason: the reactor thread never installed the guarded-copy fault handlers, so every publication's guest copy failed as unprepared (no data, no IOSB, the event still set). Task 10's host tests used `VecMemory`, which cannot fault, and could not see it. The Task 11 guest family found it; the fix is `6b60bcc`. Closing evidence: `runtime::io::tests::a_faulting_copy_target_fails_its_publication_and_the_reactor_goes_on` (a child process over `DirectMemory`: a good target's data and IOSB reach guest memory from the reactor thread; a read-only IOSB faults only its own publication, after the data copy; the event is set; the reactor reports no failure; the next request completes; with the reactor's handler install removed, the good-target check fails, so the test covers the defect); and the guest-visible family `cargo xtask conformance m9_uring m9_uring_held m9_uring_disabled`, all `ok` under minwine on Linux, from the guest programs built at `005a571`. The completion items are unchanged. Revalidation: Task 11 (its guest checks re-run on the fixed reactor) and Task 15 (open). Task 10 is `[DONE]`.

Execution record (follow-up, 2026-11-17: synchronous waits on the reactor, CancelSynchronousIo, NtCancelSynchronousIoFile)
Owner / agent / session: agent session, 2026-11-17, on the user's request ("let's begin with 1 and 2 so we can get CancelSynchronousIo / NtCancelSynchronousIoFile"), after the plan to move every data transfer onto the reactor failed its benchmark gate. Recorded here, not as a new task, because it extends Task 10's reactor and cancellation; Task 10 stays [DONE].
Claimed UTC: 2026-11-17.
Starting branch, HEAD and worktree changes: `feat/full_io_uring` (the user's branch for this work, decisions included) from master `870a257`, clean.
Dependency evidence checked: Task 10 [DONE] (D257, D258, D265), Task 11 [DONE] (D260, D261, D264), Task 15 [DONE] (D282, D284, D285), Task 16 [DONE] (D297); D95, D255, D312 for the synchronous path.
Decision entries and scope-ledger rows: D360 (`docs/decisions/D360-synchronous-regular-file-io-stays-on-the-calling-thread-the-full-io-uring-port-is-rejected-on-measurement.md`: the gate's numbers, the full port rejected), D361 (`docs/decisions/D361-synchronous-waits-without-bound-and-flushes-run-on-the-io-uring-reactor-where-a-cancel-reaches-them.md`), D362 (`docs/decisions/D362-cancelsynchronousio-and-ntcancelsynchronousiofile.md`). Numbers D344 to D359 are left to another branch (the user's instruction). Headers amended: D95, D255, D257, D258, D260, D282, D284, D297. Ledger rows changed (regenerated with `docs/m9-ledger.awk`, diff of exactly these five): `kernel32.dll`, `kernelbase.dll` and `api-ms-win-core-io-l1-1-1.dll` `CancelSynchronousIo` wontfix/missing/wontfix-kept -> M9/partial/M9 (T11); `ntdll.dll` `NtCancelSynchronousIoFile`, `ZwCancelSynchronousIoFile` later/missing/POST -> M9/partial/T11 (`docs/m9-scope-rules.tsv` overlapped rule gains the two names; `api/scope.txt` gains two M9 lines before the later and wontfix rules).
Changed files / exported APIs: `crates/sys/src/uring.rs` (`Op::Fsync`, `OP_FSYNC` required); `crates/platform` (`io_uring.op.fsync` in the doctor and the profiles); `crates/nt-types` (call 139 `NtCancelSynchronousIoFile`, Broker, 3; 148 since the merge with D344 to D349, D364); `crates/nt-abi` (`NtRequest::CancelSynchronousIoFile`, decode); `crates/nt-layer/src/pending.rs` (`Operation::Flush`, `Waited`, `Waiter`, `CancelOutcome::{Deferred, found}`, `Requests::{set_waited, hand_off, take_waiter, cancel_synchronous}`, the last-close exception); `files.rs` (`Work::Wait`, `HandOff`, `IoWait`, `hand_off`, `waited_op`, `wait_executor`, `prepare_flush`, `cancel_synchronous_io`, the waited path of `prepare_data` and `prepare_listen`, the 1 ms caller wait); `dirnotify.rs` (the synchronous notify request); `lib.rs` (`Blocking::{IoWait, run_with}`, `NtLayer::hand_off`, the waiter in `complete_request`, the flush and cancel dispatch); `threads.rs` (`tid_of`); `crates/gateway/src/lib.rs` (`run_with` with the hand-off); `crates/runtime/src/io.rs` (flush entries); exports `ntdll` `NtCancelSynchronousIoFile`/`ZwCancelSynchronousIoFile`, `kernelbase` `CancelSynchronousIo`, `kernel32` forwarder; `docs/abi.md` section "M9 cancelling synchronous I/O"; tests below.
Codegraph: `codegraph_explore` for the I/O path (`IoOp::run`, `io_status`, `fast_io`, `complete_transfer`, the gateway's `fast_transfer`, `Executor`, `AsyncJob`, `complete_request`, `complete_io`, `cancel_completed`, `submit_request`, the pipe readiness functions, `blocking_listen`, `dirnotify::blocking`); `codegraph_callers` on `share_position` found none (a field call), so the lock-order check used `grep -rn "\.io\.lock()"` and `grep -rn share_position`: the only site that takes a file's I/O mutex under the NT-layer lock (`inherit.rs`) is never reached for a pipe end, which D361's hand-off relies on. Call sites of `Blocking::run`, `CancelOutcome::` and `cancel_matching` were found with grep (module-path and field calls codegraph does not resolve).
Commands, exit codes and log paths (`target/m9/task-10/sync-io/`): `cargo xtask ci` ran fmt, clippy `-D warnings`, `cargo test --workspace` (all ok) and was stopped by its 3,600 s timeout inside the debug `crt` `math_reference` run, which this change does not touch (`ci.log`, exit 124); the steps after it were run one by one, all 0: `check-lints`, `check-guest-unsafe`, `check-nt-layer-deps`, `check-platform-deps`, `decisions --check` (346 entries), `targets --check`, `bench --check`, `api-status --strict`, `api-status --check`, `apiset-table --check`; not run: `collation`, `xfrm`, `ctype` and the release `math_reference` (untouched data). `cargo xtask guest-dlls` 0, `check-guest-binaries` 0, guest clippy for ntdll and kernelbase 0, `cargo xtask guest-progs` 0. `cargo xtask conformance` of `m9_cancel_sync crt_files21 k32_basics m8b_k32 m8b_selfcheck m9_childpipe m9_copyfile m9_dirnotify m9_iocp m9_iocp_pending m9_pipes m9_stdinherit m9_tpio m9_tpio_callbacks m9_tpio_teardown m9_uring m9_uring_disabled m9_uring_held m9_uring_pipe msvcrt_stdio ntdll_io ntdll_m4`: 22 of 22 ok, and the pipe and cancel subset again after the caller wait, 9 of 9 ok. New tests: `runtime::io::tests` (9: a ready read without the reactor, a blocked read completed by data, 50 rounds of `NtCancelSynchronousIoFile` by thread and by IOSB, `CancelIoEx` from another thread, the last close leaving the read waiting, a cancelled synchronous listen, the thread handle and IOSB checks, flush on the reactor, the disabled ring, a cancelled or closed synchronous notify), `nt_layer::pending::tests` (5), `sys::uring::tests::ring::an_fsync_*`; the cancel tests repeated 15 and 5 times, all ok.
Windows / compositor / hardware evidence and exact versions: native run r1 below (D363). No Wine run (`oracle = no`).
Benchmark baseline and result, if applicable: the gate of the full port, host micro-benchmark (`docs/m9-evidence/task10-sync-io-gate-host-microbench/`, D360). Interleaved release runs against master `870a257` (`docs/m9-evidence/task10-sync-io-pipe-bench/`, D361): `pipe-ping-pong` 5,214 -> 9,152 ns with an immediate hand-off, then 5,194 -> 4,598 ns with the 1 ms caller wait; `pipe-stream` 1,206 -> 1,200; `file-read-write` 423 -> 424; `event-ping-pong` 642 -> 658 (noise).
Remaining limitations / external blockers / follow-up owners: native evidence (above). Not cancellable: a regular-file transfer (D360), a synchronous pipe write, a thread waiting for an end's I/O mutex, anything with the ring disabled. `FILE_SYNCHRONOUS_IO_ALERT` waits are not alertable. A thread of another process cannot be reached. The 1 ms caller wait delays a cancel by up to 1 ms.

Native run r1 (2026-11-17): the user approved the push of `feat/full_io_uring` and the run ("Push and run it"). Run `44173623684` of `m9-inherit-windows` (`programs=m9_cancel_sync`), built from `816efd2`, on Windows Server 2025 Datacenter 24H2, build 10.0.26100.33674: `m9 cancel sync: pass`, exit 0, every family ok, stderr empty. Evidence `docs/m9-evidence/task10-cancel-sync-r1-windows/`, named by the case's `windows-evidence`. Three observe lines differed from minwine: `NtCancelSynchronousIoFile` writes its IOSB with `STATUS_NOT_FOUND` too; the cancelled synchronous read's IOSB is written (`STATUS_CANCELLED`, 0); the last `CloseHandle` does not return while a synchronous read waits on the handle. D363 records them (`docs/decisions/D363-native-windows-run-of-m9-cancel-sync-a-waited-call-publishes-as-pended-the-last-close-waits-for-synchronous-io.md`; headers of D255, D361 and D362 amended; index 347 entries). Code: `Requests::hand_off` marks a waited request pended; a failure found after the caller's 1 ms wait goes to the reactor; `cancel_synchronous_io` writes its IOSB with either status; `NtClose` of the last handle of a synchronous file object whose I/O mutex another thread holds returns `Blocking::Close`, which waits for the mutex outside the NT-layer lock. The fixture's output under minwine is now identical to the native run's. Validation: `cargo fmt --all -- --check` 0; `cargo clippy --workspace --all-targets -- -D warnings` 0; `cargo test` of nt-layer, runtime, gateway, nt-abi and nt-types 0 (649 passed); the cancel and close reactor tests ten times, all 0; `m9-check --profile native-windows m9_cancel_sync` pass (recorded), `--profile no-display` pass; 22 I/O conformance cases ok (`m9_iocp_suspend`, named by mistake, is native-windows only, D270); `decisions --index`/`--check` 0; `api-status --write`, `--check`, `--strict` 0; the M9 ledger regenerates unchanged (the rows stay `partial`: a synchronous pipe write and the disabled ring are still not reached). Not observed natively: a close during a synchronous `ConnectNamedPipe` or `ReadDirectoryChangesW`; the IOSB of a waited call failing for another reason than a cancel.
Finished UTC and final revision or working-tree diff hash: 2026-11-17, the commit on `feat/full_io_uring` that adds this record.

### Task 11 [DONE] — Replace pseudo-overlapped wrappers with real Win32 asynchronous I/O

Inherited (D259, from Task 10): the guest-visible `m9_uring_*` conformance family (no-display: real regular-file and pipe traffic and the 10,000-request stress from a guest program) and the end-to-end run of the disabled-ring diagnostic. Both need a guest-openable asynchronous file, which this task provides. Inherited (D256, from Task 09 item 3): the kernelbase stack-local IOSB and the `OVERLAPPED.Internal`/`InternalHigh` and `hEvent` path for `ReadFile`/`WriteFile`. Its completion items cover them.

**Dependencies:** 07, 10. **Primary files:** `guest-dlls/kernelbase/src/{file,fileops}.rs`;
ntdll stubs, NT file flags/status mappings and pending request integration.

**Inherited from Task 09 (D256):** Task 09 completion item 3's kernelbase part:
an overlapped `ReadFile`/`WriteFile` passes `OVERLAPPED.Internal` as the
`IO_STATUS_BLOCK` and `OVERLAPPED.hEvent` as the event, never the current
stack-local `IO_STATUS_BLOCK` or offset, and a request that returns pending
through kernelbase is tested not to write the wrapper's frame after it returns.

**Implementation instructions**

1. Implement `FILE_FLAG_OVERLAPPED` behavior for read/write and ledger-owned
   cancellation/completion APIs: `GetOverlappedResult(Ex)`, `CancelIo`,
   `CancelIoEx`, `ReadFileEx`, `WriteFileEx`, plus required NT cancellation calls.
   OVERLAPPED.Internal/InternalHigh live in guest-owned persistent memory.
   Never retain the current stack-local IOSB for an operation returning pending.
2. Set `ERROR_IO_PENDING` only when appropriate; immediate completion remains
   valid. Cover EOF, partial counts, zero length, explicit offsets, synchronous
   handle behavior, event low-bit IOCP suppression, file-handle signaling and
   reused OVERLAPPED rejection/undefined-use diagnostics as evidenced by Windows.
3. `CancelIo` scopes to the calling thread; `CancelIoEx` scopes by file/request
   and may lose the race. `ReadFileEx`/`WriteFileEx` completion routines execute
   on the initiating thread during an alertable wait. A successful cancellation
   request is not permission for the application to reuse the buffer immediately.
4. Add self-checking guest fixtures with deterministic file patterns and an
   independent file/view check; API success alone does not prove the bytes or
   completion timing. Keep synchronous file sharing, position and mapping tests.

**Validation:** native/Wine comparison by API contract; forced pending pipe or
injected executor cases, not timing luck on cached files; close/unmap/cancel
stress. [Windows I/O cancellation](https://learn.microsoft.com/en-us/windows/win32/fileio/canceling-pending-i-o-operations).

**Completion items**

- [x] Pending operations complete after the issuing wrapper has returned safely (under minwine; includes the inherited kernelbase part, D256): `conformance:m9_uring_held` families `held-frame` (a read and a write issued by `ReadFile`/`WriteFile`, and a `ReadFileEx`, each from a frame that returns; a 1,536-byte pattern then covers the stack range those wrappers used while the request stays pending for the reactor's hold, D262; the pattern survives the completion, the bytes and `Internal`/`InternalHigh` are right), `held-pending` (`ERROR_IO_PENDING`, `Internal` `STATUS_PENDING`, nothing written to the buffer until completion), `held-thread-exit` (a request outlives the thread that issued it, D258); `nt_layer::tests::m9_async` and `runtime::io::tests::a_held_request_stays_pending_and_a_cancel_ends_it_without_the_kernel`. Mutations (`target/m9/task-11/mutation-*.log`): the pre-Task-11 `ReadFile` (stack `IO_STATUS_BLOCK`, no event) fails the held families from the first check on (`held not pending`, `held event not reset`, `frame written after return`, `cancel by overlapped` among the reported lines; the run exits nonzero); a `ReadFile` that passes `hEvent` but a stack `IO_STATUS_BLOCK` crashes the process in the first held family (`unhandled SIGSEGV at rip=0x28`: the late block write lands on a live frame). Both reverted. No native run.
- [x] Event/APC/cancel/result behavior and independent byte effects are verified (under minwine; the D260/D261 choices the documentation does not settle are unverified natively and recorded by `m9_overlapped_native`, not run): `conformance:m9_uring` (reads, partial reads, end of file from the call or the result, zero length, writes at explicit offsets, an event with its low bit set, `hEvent` NULL waiting on the file handle, reuse after completion, `GetOverlappedResult(FALSE)`, `ReadFileEx`/`WriteFileEx` routines only at an alertable wait with the error, count, `OVERLAPPED` and thread, `CancelIoEx` winning or losing, a synchronous handle's `OVERLAPPED` and file pointer, 10,000 writes then 10,000 reads with 64 in flight; every file checked again through a second synchronous handle and a mapping view); `conformance:m9_uring_held` (`ERROR_IO_INCOMPLETE`, `WAIT_TIMEOUT`, `WAIT_IO_COMPLETION`, event and file handle unsignalled while pending, `CancelIoEx` by `OVERLAPPED` and for the file, `CancelIo` reaching only the calling thread's request, a cancelled `ReadFileEx` routine, the last close, a freed buffer or `OVERLAPPED`, a reused pending `OVERLAPPED`, 512 requests with every other one cancelled, the file intact afterwards); `nt_layer::tests::m9_async::{nt_create_file_opens_an_asynchronous_file_object_whose_handle_waits_for_its_requests, nt_cancel_io_file_reaches_only_the_calling_threads_requests_on_the_file}`, `nt_layer::pending::tests` (the block as Information then Status, D263), `nt_abi::tests::cancel_io_file_decodes`.
- [x] Existing synchronous I/O and mapping conformance remain green: `timeout 1800s cargo xtask conformance` of the M9 cases, the cases whose `case.txt` names the file calls (`k32_file_mapping`, `ntdll_section`) and the file-I/O set of Tasks 09 and 10: 25 of 25 ok (`target/m9/task-11/conformance.log`); the full suite `timeout 3600s cargo xtask conformance` 0: 145 ok, 0 failed, 13 skipped (the `since = M9` cases, by design while `IMPLEMENTED = 8`; the twelve that run under minwine ran above) (`conformance-full.log`, sha256 e5cae6ce84316745…).
- [x] Inherited (D259): the end-to-end disabled-ring run: `conformance:m9_uring_disabled` (`MINWINE_IO_URING=off` through the `host-env` key: overlapped read, write and `ReadFileEx` fail `ERROR_NOT_SUPPORTED` before anything happens, zero length and synchronous handles work, and minwine's stderr has `minwine[guest]: io_uring is disabled (MINWINE_IO_URING=off)`, checked by the `stderr-has` key, D262).
- Inherited (D259) and moved (D266): the guest `m9_uring_*` family's real regular-file traffic and 10,000-request stress run from a guest program (`m9_uring`, above) are ticked. Its pipe traffic is moved to Task 15 by D266 (no guest-openable pipe exists before Task 15: the vfs refuses FIFOs; `CreatePipe`/`CreateNamedPipeW` are not exported). It is not ticked here and is not claimed.

Execution record (first slice: asynchronous file objects, the overlapped wrappers, CancelIo and the guest case family)
Owner / agent / session: agent session, 2026-11-11.
Claimed UTC: 2026-11-11T17:42Z (Tasks 07 and 10 [DONE]).
Starting branch, HEAD and worktree changes: master at 059a1d5, clean.
Dependency evidence checked: Task 07 [DONE] (D245, D249, D250, D252: user APC queues, delivery at an alertable wait through ntdll, the loaded-image rule for an APC routine); Task 10 [DONE] by D259 (D257: the reactor, its backlog cancel, `MINWINE_IO_URING=off`; D258: `NtCancelIoFileEx`, thread exit, last close); Task 09 [DONE] by D256 (D255: request states, publication order, the per-operation contract table); D243 (waits outside the NT-layer lock), D244 (native behaviour is authoritative), D92 (host `unsafe` only in `sys`).
Current model (before any change): `NtCreateFile` refuses an asynchronous open (`STATUS_NOT_SUPPORTED`); `CreateFileW` maps `FILE_FLAG_OVERLAPPED` to no synchronous option and so fails. kernelbase `ReadFile`/`WriteFile` pass a stack `IO_STATUS_BLOCK` and a stack offset copied from the `OVERLAPPED`, no event, and copy the status and count into `Internal`/`InternalHigh` after the call; `ReadFileEx`/`WriteFileEx` fail `ERROR_NOT_SUPPORTED`; `GetOverlappedResult`, `GetOverlappedResultEx`, `CancelIo`, `NtCancelIoFile` are not exported; `CancelIoEx` reaches `NtCancelIoFileEx`. A wait on a file handle is always satisfied. No guest program can open a pipe (the vfs refuses FIFOs; Task 15).
Design and decision entries: D260 (asynchronous file objects, the file object's event, `ReadFile`/`WriteFile`/`GetOverlappedResult(Ex)`/`ReadFileEx`/`WriteFileEx`/`CancelIoEx` and the low-bit rule), D261 (`NtCancelIoFile`, call 93, and `CancelIo`), D262 (`MINWINE_IO_URING_HOLD_MS`, the `host-env` and `stderr-has` case keys, the `m9_uring*` cases and the native fixture `m9_overlapped_native`), recorded and indexed with this claim before any implementation. Microsoft Learn pages read on 2026-11-11: ReadFile, ReadFileEx, GetOverlappedResult, GetOverlappedResultEx, OVERLAPPED, CancelIo, Testing for the End of a File.
Settled during implementation: D263 (recorded and committed, 70abaa8, before its code): a published `IO_STATUS_BLOCK` is two guest copies, Information then Status, so a thread polling `Internal` (`HasOverlappedIoCompleted`) never reads a stale `InternalHigh`. A Task 10 defect found by the guest family: the `minwine-io` thread never installed the guarded-copy fault handlers, so in production every publication's guest copy failed as unprepared (no data, no IOSB; the event still set). Task 10's host tests used `VecMemory` and could not see it. Fixed in 6b60bcc (the thread installs them, as every guest thread does; a failure fails the ring with its reason); D257 is unchanged (it already says publication uses guarded copies).
Changed files / exported APIs: commits a88298a (claim, D260 to D262, index), a2ea210 (`crates/nt-types/src/syscall.rs`: 93 `NtCancelIoFile`; `crates/nt-abi`: `NtRequest::CancelIoFile`; `crates/nt-layer`: asynchronous opens in `create_file`, `FileObject::signal`, the file event reset/set in `pending::{submit, publish}`, waits on it in `waits.rs`, zero length on the blocking executor in `files::prepare_data`, `files::cancel_io_thread`, `Requests::cancel_thread_file`, `insert_host_file` with a signal; tests), 749e3da (`crates/runtime/src/io.rs`: `HOLD_VAR`, `parse_hold`, `Config::hold`, `At::Held`, the held queue and its release; tests), 70abaa8 (D263), 05d6ffc (`pending.rs`: `write_iosb_ordered`; tests), 6b60bcc (the reactor thread's fault handlers), f5f2d48 (`guest-dlls/kernelbase/src/file.rs`: `ReadFile`, `WriteFile`, `GetOverlappedResult`, `GetOverlappedResultEx`, `ReadFileEx`, `WriteFileEx`, `CancelIoEx`, `CancelIo`, the APC bridge `io_completion`; `imports.rs`; `guest-dlls/ntdll/src/stubs.rs`: `NtCancelIoFile`; exports: kernelbase and kernel32 `CancelIo`, `GetOverlappedResult`, `GetOverlappedResultEx`, ntdll `NtCancelIoFile`, `ZwCancelIoFile`; `api/status.txt`, `api/STATUS.md`, `docs/abi.md` "M9 overlapped I/O and NtCancelIoFile", `docs/m9-api-scope.tsv`), 8e6bb26 (`xtask`: the `host-env` and `stderr-has` keys and their tests; `tests/guest-progs/m9_uring.c`, `tests/guest-progs/m9_overlapped_native.c`; cases `m9_uring`, `m9_uring_held`, `m9_uring_disabled`, `m9_overlapped_native`; `.github/workflows/m9-overlapped-windows.yml` and `docs/m9-evidence/task11-windows/run.ps1`, manual only), then this record. Ledger: regenerated with `docs/m9-ledger.awk` from `cargo xtask api-status --list '*'`; 17 rows changed, all owner T11 (`ReadFileEx`/`WriteFileEx` stub to tested; `CancelIo`, `GetOverlappedResult`, `GetOverlappedResultEx`, `NtCancelIoFile`, `ZwCancelIoFile` missing to tested; `target/m9/task-11/ledger.diff`). `NtCancelIoFileEx` and `CancelIoEx` stay `partial` (a blocking request is not cancellable, D258).
Codegraph: `codegraph_context` for `cancel_io`, `cancel_thread` and the `Executor` trait; `codegraph_impact` on `create_file` and `start_job`, `codegraph_callers` on `FileObject`, before their edits. Gaps: module-path and field calls (`files::cancel_io`, `files::prepare_data` from `NtLayer::dispatch`, `waits::waitable`, `self.pending.*`), the reactor loop's `self.` calls and the guest export tables are not resolved by codegraph; they were found with `grep -rn` and read with Read at the lines edited (`files.rs`, `lib.rs`, `waits.rs`, `pending.rs`, `io.rs`, `file.rs`, `stubs.rs`, the `.def` files, `xtask/src/{oracle,conformance}.rs`).
Commands, exit codes and log paths (`target/m9/task-11/`): per slice `timeout 900s cargo test -p nt-types -p nt-abi -p nt-layer -p runtime -p gateway -p sys -p xtask` 0, `timeout 900s cargo clippy ... --all-targets -- -D warnings` 0 and `cargo fmt --all --check` 0 (`slice-nt-*.log`, `slice-hold-*.log`, `slice-order-*.log`); at the end `test.log` 0 (gateway 17 + 2, nt-abi 34, nt-layer 189, nt-types 5, runtime 125, sys 92 + 1 + 1, xtask 94), `clippy-host.log` 0, `timeout 900s cargo clippy --manifest-path guest-dlls/Cargo.toml --target x86_64-unknown-linux-gnu -p ntdll -p kernelbase -- -D warnings` 0 (`clippy-guest.log`), `fmt.log` 0, `cargo xtask guest-dlls` 0, `check-guest-binaries` 0, `check-guest-unsafe` 0, `guest-progs` 0; the hold test repeated 5 times, 5 of 5 ok; `timeout 1800s cargo xtask conformance m9_apc m9_apc_caught m9_apc_unhandled m9_apc_unhandled_remaining m9_callback_abi m9_platform_video m9_timer m9_wait_races m9_window m9_uring m9_uring_held m9_uring_disabled k32_file_mapping ntdll_section ntdll_io ntdll_m4 ntdll_section_selfcheck k32_basics k32_selfcheck k32_more crt_files21 msvcrt_stdio m8b_k32 m8b_selfcheck hello` 0, 25 of 25 ok (`conformance.log`, sha256 d162e40ccefcecf1…; `m9_platform_video` and `m9_window` on this host's Wayland session); the full suite `timeout 3600s cargo xtask conformance` 0 (145 ok, 0 failed, 13 skipped as `since = M9`; `conformance-full.log`); mutations above; `cargo xtask api-status --write` 0, `api-status --strict` 0, ledger regeneration 0; `timeout 300s cargo xtask decisions --check` 0 (263 entries), `targets --check` 0, `check-nt-layer-deps` 0, `check-lints` 0 (`final-*.log`). Not run: the fuzzer (the decoder gained one two-argument call with the existing IOSB check); `m9-check`; the `m9-validation` workflow (its case list is unchanged).
Observed under minwine (`m9_uring` stdout): every nonzero-length asynchronous request pended (`reads-pended 4`, `stress-pended 20000`), zero length completed at once, `CancelIo` with nothing pending and on a synchronous handle returned TRUE, a fresh overlapped handle is not signalled, a read without an `OVERLAPPED` on an overlapped handle fails `ERROR_INVALID_PARAMETER`, a synchronous handle's `Offset` is unchanged.
Windows / compositor / hardware evidence and exact versions: none. No native run was started; no native behaviour is claimed. The native fixture `m9_overlapped_native` (native-windows profile only) and the shared `m9_uring` are built and run by `.github/workflows/m9-overlapped-windows.yml` (manual, `workflow_dispatch`; it needs the user's approval): it should produce `winver.txt`, `environment.txt`, `hashes-run.txt` and, per program, stdout, stderr and `exit=` files, with `observe` lines deciding D258's thread-exit rule, whether `CancelIo` has completed a request when it returns, the file object's event at creation and after an immediate error, zero-length and end-of-file reads, a NULL `OVERLAPPED`, a synchronous handle's `Offset` and a close with a pending read. Only after that run is committed under `docs/m9-evidence/task11-windows/` (with an `observation.txt`) do the two cases get `windows-evidence`. Host Linux 7.3.1-1-cachyos, io_uring available.
Benchmark baseline and result, if applicable: none measured. The IOSB is now two guest copies per publication instead of one; an asynchronous file object holds one engine event.
Remaining limitations / external blockers / follow-up owners: open completion item: the guest pipe traffic of the `m9_uring_*` family (D259) waits for a guest-openable pipe (Task 15). Unverified natively (D244): D258 rule 5 (thread exit), D260 items 2, 3, 5 (count and warning rule), 6 (NULL routine, synchronous handle), 9, D261 items 2 and 3, D263's order; the native fixture decides them once run. Follow-ups: Task 12 reads `ApcContext` (the `OVERLAPPED`, NULL with the event's low bit) to post packets and owns `FILE_SKIP_SET_EVENT_ON_HANDLE`/`FILE_SKIP_COMPLETION_PORT_ON_SUCCESS`; Task 15 gives the guest pipes and should add pipe traffic to `m9_uring`; the `m9-validation` workflow could add the three `m9_uring*` cases once its runner's io_uring availability is checked. Limitations: `NtCancelIoFile`/`CancelIo` and `NtCancelIoFileEx`/`CancelIoEx` cannot cancel a blocking-executor request (D258); a reused pending `OVERLAPPED` is undefined (both requests write it); `MINWINE_IO_URING_HOLD_MS` is a diagnostic that delays every reactor request.
Finished UTC and final revision or working-tree diff hash: 2026-11-11; the commit that adds this record on master. Task 11 stays [PROGRESS]: completion items 1 to 3 and the disabled-ring item are ticked under minwine; the inherited guest pipe traffic is open (Task 15).

Update (2026-11-12). The first native run, `43083202578` (built from `9ba7b2d`, Windows Server 2025 24H2), failed one check of `m9_uring`: `readex call` required `GetLastError() == ERROR_SUCCESS` after a successful `ReadFileEx`, and Windows left the value at the 1234 set before the call. A success does not promise to clear it. Fixed in `005a571`: only the return value is checked, and the header comment says so. The zero-length checks follow D264 (`d6a5f55`, which also carries the code change): `held-zero` now expects a read that pends and completes with 0 bytes; with the disabled ring a zero-length read is refused and a zero-length write succeeds. The first run's evidence is kept unchanged in `docs/m9-evidence/task11-r1-windows/` (copied from the run's downloaded artifact; its `SHA256SUMS` verifies). Local build of the fixed fixtures under minwine on Linux: `cargo xtask conformance m9_uring m9_uring_held m9_uring_disabled`, all `ok`. Native re-run (2026-11-12, manual workflow `m9-overlapped-windows`, run `43274034727`, built from `b91ebec`, Windows Server 2025 Datacenter 10.0.26100.33674): `m9_uring` prints `m9 uring: pass` with exit 0 and no stderr, and `m9_overlapped_native` exits 0 with no stderr. Both binaries match the build job's `SHA256SUMS`. The evidence is `docs/m9-evidence/task11-r2-windows/`, named by `windows-evidence` in both cases' `case.txt`. Closure (2026-11-12, D266): the user decided that Task 11 closes now. Its completion items are ticked with the evidence above, and the inherited guest pipe traffic of `m9_uring_*` moves to Task 15 as a named follow-up. Task 11 is `[DONE]`.
Native evidence replay (2026-11-15, the user's choice through Task 20's session): `cargo xtask m9-check --profile native-windows` could not replay this task's claimed runs, since the workflow wrote no observation and listed neither its runner nor the exe in `SHA256SUMS`. As Task 08 did, each claimed folder now has its observation written after the run from the folder's files, and `run.ps1` and the claimed exes appended to `SHA256SUMS` (the exe hashes from `hashes-run.txt`, which agrees with `build-SHA256SUMS` where the folder has one); the runner is the one the run used, since each run's revision had one dispatch and the script one committed version: `docs/m9-evidence/task11-r2-windows/` (`m9_uring` and `m9_overlapped_native`, workflow `m9-overlapped-windows`; one `observation-<case>.txt` per claimed case (D317, `docs/decisions/D317-per-case-observation-files-for-native-evidence-shared-by-several-cases.md`); `run.ps1` from `docs/m9-evidence/task11-windows/run.ps1`, whose only version before 4d5d922 is 8e6bb26's). The observations say they were written afterwards and are not listed. Replay reads `observation-<case>.txt` before `observation.txt` (D317; test `native_replay_reads_a_per_case_observation_first`). All 14 cases that claim Task 11 to 17 evidence replay as `pass (recorded)`; the files of the runs are unchanged.

### Task 12 [DONE] — Implement I/O completion ports and thread-pool I/O

**Dependencies:** 06, 11. **Primary files:** new NT completion-port objects;
NT decode/stubs; kernelbase I/O and pool APIs; ntdll pool worker integration.

**Implementation instructions**

1. Implement NT completion-port create/open/set/remove/query APIs in the ledger
   and Win32 `CreateIoCompletionPort`, `GetQueuedCompletionStatus(Ex)` and
   `PostQueuedCompletionStatus`. Associate a file object, not merely a handle
   slot, with its key/port; enforce association rules and access/type errors.
2. Store exactly one completion packet per eligible terminal operation, with
   full-width key, OVERLAPPED pointer, byte count and error status. Implement
   concurrency-limit/active-worker semantics, FIFO packet order and documented
   LIFO waiting-worker release behavior. A queue plus semaphore is insufficient
   without this contract; scheduling tests assert documented guarantees rather
   than an incidental total order between racing workers.
3. Handle port-close with blocked workers, thread exit, APC interruption,
   timeout, failed I/O packets, user-posted packets and notification modes that
   suppress some completions. Integrate readiness with Task 06 without consuming
   a packet during an unrelated readiness probe.
4. Implement `CreateThreadpoolIo`, start/cancel accounting, wait/callback cleanup
   and matching `Tp*` exports. Callbacks use registered guest workers and Task 03;
   canceling callback accounting does not cancel kernel I/O automatically.

**Validation:** Windows-backed IOCP fixture with deterministic multiple
outstanding reads; key/pointer width, batching, concurrency=1, close/wait races
and threadpool cancellation. [Windows IOCP model](https://learn.microsoft.com/en-us/windows/win32/fileio/i-o-completion-ports).

**Completion items**

- [x] M9's overlapped-file-read-with-IOCP exit fixture passes with real pending work: `conformance:m9_iocp` (family `reads`: eight overlapped reads of a regular file outstanding at once on an associated handle, each posting exactly one packet with the handle's 64-bit key, its own `OVERLAPPED` and its count, bytes and `Internal`/`InternalHigh` checked against the file's pattern; a short read, the end of the file, the IOSB before removal) and `conformance:m9_iocp_pending` (the same with `--expect-pending`: under minwine every read must return `ERROR_IO_PENDING`, the reactor runs it, and its packet comes from that pending work; observed `reads-pended 8`). Native Windows Server 2025: run `43280357791` (built from `b6b9dca`) passed, and run `43282231905` (built from `f84492b`, the current fixture) passes every check with `reads-pended 8`; evidence `docs/m9-evidence/task12-r1-windows/` and `task12-r2-windows/`, the latter named by `windows-evidence`.
- [x] Completion accounting, concurrency and close/shutdown behavior are tested: `nt_layer::sync::tests::ports` (FIFO with full-width fields and a wait that takes none; LIFO release of three queued removers; concurrency 1 holding packets until the active thread waits, exceeding the value after the wait and falling back; leaving a port for another; blocking outside the engine; close abandoning removers and refusing posts; alerts, queued APCs, timeouts and process-exit cancellation; the user-packet bound and `MAX_REMOVE`), `nt_layer::tests::m9_ports` (create, open, query, rights, types, user packets, removal decoding, a blocked removal abandoned by the last close but not by a duplicate's, association rules, the packet of a read or write with and without `ApcContext`, the refused APC routine, an immediate failure, duplicates, a closed port, the notification modes, pended requests completing out of order), `nt_layer::pending::tests` (the packet after the event, skip-on-success, failures, a copy fault), `nt_abi::tests::completion_port_calls_decode`; `conformance:m9_iocp` families `packets`, `lowbit-skip`, `associate`, `concurrency` (busy workers never exceed 1, waiting workers release others, LIFO, a thread exit frees the slot), `close` (blocked `GetQueuedCompletionStatus(Ex)` get `ERROR_ABANDONED_WAIT_0`, a port closed with reads outstanding), `apc`, and process exit with a thread still blocked; natively the same run `43282231905`.
- [x] Thread-pool I/O callbacks and teardown have independent conformance cases: `conformance:m9_tpio_callbacks` (`m9_tpio --callbacks --minwine`: callbacks with their arguments on worker threads, the end of the file, the skip mode with `CancelThreadpoolIo` not undoing the write, a failed request, a handle with a port, an environment's pool) and `conformance:m9_tpio_teardown` (`m9_tpio --teardown --minwine`: a callback closing its own `TP_IO`, a cleanup group's release, `WaitForThreadpoolIoCallbacks(FALSE)` waiting for a started operation until `CancelThreadpoolIo`, `WaitForThreadpoolIoCallbacks(TRUE)` dropping callbacks queued behind a held worker); `conformance:m9_tpio` runs both natively: run `43282231905` passes, and its `observe` lines match D268's two rules left unverified (`wait-for-unissued-start-blocks 1`, `cancel-queued-callbacks-run 1`).

Execution record
Owner / agent / session: agent session, 2026-11-12.
Claimed UTC: 2026-11-12 (Tasks 06 and 11 [DONE]).
Starting branch, HEAD and worktree changes: master at 2f7e790, clean.
Dependency evidence checked: Task 06 [DONE] (D243: unified waits, readiness without consumption); Task 11 [DONE] (D260: asynchronous file objects, `ApcContext` 0 for an event with its low bit set; D264; D266); D255 (publication order, the port step left to Task 12), D257 (the reactor), D258 (thread exit), D263 (IOSB order), D75 (the guest thread pool), D244 (native behaviour is authoritative).
Current model (before any change): no completion-port object; `pending::PortAssociation` exists but no request has one, and `Notify::post_port` answers `STATUS_NOT_SUPPORTED`; `NtSetInformationFile` classes 30 and 41 answer `STATUS_NOT_IMPLEMENTED`; none of the ledger's 35 Task 12 rows is exported.
Plan: (1) D267 and D268 before any code; (2) the engine's port object (FIFO packets, LIFO waiters, active-thread accounting, association, thread exit, close) with host tests; (3) the NT calls, their decoding and the file association, `post_port` and the notification modes, with `VecMemory` tests; (4) ntdll stubs and kernelbase/kernel32 IOCP functions; (5) thread-pool I/O in ntdll and kernelbase; (6) the guest fixtures `m9_iocp` (the exit fixture: several outstanding overlapped reads of a regular file, concurrency 1, close and shutdown races) and `m9_tpio` (callbacks and teardown), their cases, a manual native workflow and its run; (7) ledger, status and this record.
Decision entries and scope-ledger rows: D267 (completion ports, association, packets, the Win32 IOCP functions), D268 (thread-pool I/O), recorded and indexed with this claim before any implementation. Microsoft Learn pages read on 2026-11-12: I/O Completion Ports, CreateIoCompletionPort, GetQueuedCompletionStatus, GetQueuedCompletionStatusEx, SetFileCompletionNotificationModes, CreateThreadpoolIo, StartThreadpoolIo, CancelThreadpoolIo, WaitForThreadpoolIoCallbacks, CloseThreadpoolIo. Ledger rows: the 35 rows owned by T12 (`iocp-threadpool-io` and the private `iocp-packet-bridge`).
Settled during implementation: D269 (recorded after the first native run, amends D267 items 3 and 5): a file object with a port refuses an `ApcRoutine` (`ReadFileEx`/`WriteFileEx` fail with `ERROR_INVALID_PARAMETER`), and a synchronous file object takes no port; the other rows that run decided (the IOSB written at completion although the I/O Completion Ports page says it is not updated until the packet is removed; no packet for `ApcContext` NULL; a wait on a port satisfied without taking a packet; queued APCs before packets; `ERROR_INVALID_PARAMETER` for `INVALID_HANDLE_VALUE` with a port and for `ulCount` 0) confirm D267 and are now checked by `m9_iocp`.
Changed files / exported APIs: c2f41f0 (claim, D267, D268, index); ab8f4f5 (`crates/nt-layer/src/sync.rs`: the engine's port, `Packet`, `RemoveSpec`, `create_port`, `post`, `remove`, `close_port`, `port_depth`, `begin_blocking`/`end_blocking`, the active-thread accounting in waits and `abandon`; `crates/nt-layer/src/ports.rs`; `Object::IoCompletion`, `FileObject::{completion, completion_modes}`, `Named::Port`, `Blocking::Remove`; `files.rs` classes 30 and 41 and the request's port; `pending.rs` `PortAssociation` and the publish rules; `LayerNotify::post_port`; `crates/nt-types` calls 94 to 100, `sync::io_completion`, `file::completion_modes`; `crates/nt-abi` the decoding; `crates/runtime/src/dispatch.rs`: `NtRemoveIoCompletionEx` alerted into APC delivery, a non-alertable delay stops counting on its port; tests); c343a80 (ntdll `NtCreateIoCompletion`, `NtOpenIoCompletion`, `NtSetIoCompletion(Ex)`, `NtRemoveIoCompletion(Ex)`, `NtQueryIoCompletion` and their `Zw*` aliases; `guest-dlls/kernelbase/src/iocp.rs`: `CreateIoCompletionPort`, `GetQueuedCompletionStatus(Ex)`, `PostQueuedCompletionStatus`, `SetFileCompletionNotificationModes`, kernel32 forwarders; `tests/guest-progs/m9_iocp.c`, cases `m9_iocp`, `m9_iocp_pending`; `api/status.txt`); b6b9dca (`.github/workflows/m9-iocp-windows.yml`, `docs/m9-evidence/task12-windows/run.ps1`, manual only); 8076690 (D269 and its code and test changes, `m9_iocp` checks, evidence r1; this commit also carries the thread-pool I/O code its message does not name: `guest-dlls/ntdll/src/pool.rs` `TpAllocIoCompletion`, `TpStartAsyncIoOperation`, `TpCancelAsyncIoOperation`, `TpWaitForIoCompletion`, `TpReleaseIoCompletion`, the I/O thread; `guest-dlls/guest-common/src/pool.rs`, `ptr::call6`; kernelbase `CreateThreadpoolIo` and the forwarders `StartThreadpoolIo`, `CancelThreadpoolIo`, `WaitForThreadpoolIoCallbacks`, `CloseThreadpoolIo`, kernel32 forwarders); f6298aa (`tests/guest-progs/m9_tpio.c`, cases `m9_tpio`, `m9_tpio_callbacks`, `m9_tpio_teardown`; status, ledger, `docs/abi.md` "M9 completion ports and thread-pool I/O"); f84492b (format); then the evidence r2 and this record. Ledger: regenerated with `docs/m9-ledger.awk` from `cargo xtask api-status --list '*'` (`target/m9/task-12/ledger.diff`): 41 rows owned by T12 (the 35 of the claim and the six kernelbase rows of the exports this task adds), every one `tested` except `NtSetIoCompletionEx` (`partial`: no reserve objects) and the private `iocp-packet-bridge` (`missing`: no private call is added; the packet path is `Notify::post_port`). Four `Zw*` rows and `SetFileCompletionNotificationModes` of the legacy API set, owned by POST, change status because the exports exist.
Codegraph: `codegraph_context` for the NT-layer object model; the rest (the engine, `pending.rs`, `lib.rs`, `files.rs`, `waits.rs`, the guest pool) was read with Read, since the edits touch most of each file. Gaps: field and module-path calls, the guest export tables.
Commands, exit codes and log paths (`target/m9/task-12/`): `timeout 1800s cargo test -p nt-types -p nt-abi -p nt-layer -p runtime -p gateway -p sys -p xtask` 0 (nt-layer 204, runtime 127, nt-abi 35, xtask 94, sys 92, gateway 17); `timeout 1200s cargo clippy --workspace --all-targets -- -D warnings` 0; `timeout 900s cargo clippy --manifest-path guest-dlls/Cargo.toml --target x86_64-unknown-linux-gnu -p ntdll -p kernelbase -p guest-common -- -D warnings` 0; `cargo fmt --all -- --check` 0; `cargo xtask guest-dlls --release` 0, `guest-progs` 0, `check-guest-binaries` 0, `check-guest-unsafe` 0; `cargo xtask api-status --check`, `--write`, `--strict` 0; `cargo xtask decisions --check` 0 (269 entries); `cargo xtask conformance m9_iocp m9_iocp_pending` 5 of 5 runs ok, `m9_tpio m9_tpio_callbacks m9_tpio_teardown` 5 of 5 runs ok after the fixture's per-request events; a subset of 22 cases (the M9 cases, `k32_pool`, file and wait cases) ok; the full suite `timeout 3600s cargo xtask conformance` 0: 145 ok, 0 failed, 18 skipped (the `since = M9` cases, by design while `IMPLEMENTED = 8`; the five Task 12 cases among them ran explicitly above) (`conformance-full.log`, sha256 24505efbb9848ad0…).
Windows / compositor / hardware evidence and exact versions: manual workflow `m9-iocp-windows`, runner `windows-2025`, Windows Server 2025 Datacenter 10.0.26100.33674 (24H2), 2 processors. Run `43280357791` (built from `b6b9dca`, `m9_iocp` only): `m9 iocp: pass`, exit 0, evidence `docs/m9-evidence/task12-r1-windows/` (its `SHA256SUMS` verifies); its observations are D269. Run `43282231905` (built from `f84492b`, `m9_iocp` and `m9_tpio`): both `pass`, exit 0, no stderr, binaries matching the build job's `SHA256SUMS`; evidence `docs/m9-evidence/task12-r2-windows/`, named by `windows-evidence` in `m9_iocp` and `m9_tpio`. Timing-dependent observations differ where both outcomes are allowed (`skip-write-pended` 0 natively, 1 under minwine).
Benchmark baseline and result, if applicable: none measured. Every engine wait of a thread associated with a port does one map lookup; a non-alertable `Sleep` with a nonzero interval takes the NT-layer lock once to reach the engine.
Remaining limitations / external blockers / follow-up owners (dispositions of 2026-11-12 in D270): a thread blocked in a synchronous host read on the blocking executor still counts as active on its port, open until Task 15's blocking pipe reads; a suspended runnable thread does not keep its slot on Windows (observed natively, run `43286953807`, evidence `docs/m9-evidence/task12-r3-windows/`); minwine cannot suspend a running thread yet (the plan's §1 rule), so its engine must release the slot once suspension exists (a follow-up for that work); `NtSetIoCompletionEx` takes no reserve object (bounded, `M9-bounded`; reserve objects are POST's); the thread-pool port and its I/O thread live for the process (accepted; no guest-visible effect found); a packet for a `TP_IO` that nobody started is ignored, and one for a freed `TP_IO` is the application's error, as on Windows ("memory corruption"); the NT statuses behind the observed Win32 errors (D269) are minwine's. Follow-ups: Task 15's pipes use the same association and packets (a pipe read pending until data is the natural blocked-removal fixture natively); Task 16 (`ReadDirectoryChangesW`) posts through `Notify::post_port` like reads and writes; the `m9-validation` workflow could add the five cases.
Finished UTC and final revision or working-tree diff hash: 2026-11-12; the commit that adds this record on master. All three completion items are ticked with evidence under minwine and on native Windows (run `43282231905`), and the common definition of done holds (VecMemory handler tests, SDL-free fixtures and cases, status, ledger and ABI notes, decisions D267 to D269): Task 12 is `[DONE]`.
Native evidence replay (2026-11-15, the user's choice through Task 20's session): `cargo xtask m9-check --profile native-windows` could not replay this task's claimed runs, since the workflow wrote no observation and listed neither its runner nor the exe in `SHA256SUMS`. As Task 08 did, each claimed folder now has its observation written after the run from the folder's files, and `run.ps1` and the claimed exes appended to `SHA256SUMS` (the exe hashes from `hashes-run.txt`, which agrees with `build-SHA256SUMS` where the folder has one); the runner is the one the run used, since each run's revision had one dispatch and the script one committed version: `docs/m9-evidence/task12-r2-windows/` (`m9_iocp` and `m9_tpio`, workflow `m9-iocp-windows`; one `observation-<case>.txt` per claimed case (D317, `docs/decisions/D317-per-case-observation-files-for-native-evidence-shared-by-several-cases.md`); `run.ps1` from `docs/m9-evidence/task12-windows/run.ps1`, whose only version before 4d5d922 is b6b9dca's); `docs/m9-evidence/task12-r3-windows/` (`m9_iocp_suspend`, workflow `m9-iocp-windows`; `observation.txt`; `run.ps1` from `docs/m9-evidence/task12-windows/run.ps1`, whose only version before 4d5d922 is b6b9dca's). The observations say they were written afterwards and are not listed. Replay reads `observation-<case>.txt` before `observation.txt` (D317; test `native_replay_reads_a_per_case_observation_first`). All 14 cases that claim Task 11 to 17 evidence replay as `pass (recorded)`; the files of the runs are unchanged.

### Task 13 [DONE] — Define child bootstrap, transferable objects and stable process identity

**Dependencies:** 06, 10. **Primary files:** `crates/runtime/src/{process,spawn,threads}.rs`;
new process-launch module; `crates/cli`; `crates/sys` process/fd boundaries;
`crates/nt-layer/src/{handles,objects,sections}.rs`; `docs/abi.md`.

**Implementation instructions**

1. Design a new, private application-child bootstrap protocol over a Unix-domain
   socketpair and a versioned sealed metadata memfd. It carries lossless UTF-16
   command line/environment, prefix/current directory, creation flags, initial
   thread state and an explicit list of inherited NT handles. Transfer owned
   descriptors with `SCM_RIGHTS`; no host fd number is itself a Windows handle.
   This is application process startup, not the retired ring/bootstrap transport.
2. Preserve inherited handle **values** where Windows requires them, with access,
   inherit/protect flags, shared file position and object identity. Classify every
   object type as transferable or an explicit creation error: files/pipes,
   sync objects, section backing, console and required process/thread objects.
   Never silently drop an inheritable object because its implementation uses Arc.
3. Extend the existing userspace synchronization architecture for inherited
   objects using shared authoritative state and process-shared synchronization;
   no process-local Arc, copied event flag or independent engine instance can
   represent the same inherited object. Record the concrete state/locking/wakeup
   protocol before implementation, including atomic wait-all across local/shared
   objects, publication, owner death and recovery after parent exit. Preserve
   the measured in-process path; do not default to ntsync or proxy NT calls.
   Allocate guest process/thread IDs from one shared family allocator with
   nonreuse while referenced, backed by pidfd lifetime. Keep handle tables
   process-local and preserve pseudo-handle interpretation.
4. Define live named-object lookup within the parent/descendant namespace,
   generation-safe metadata locking and descriptor custody after parent exit.
   No process should proxy ordinary NT calls or waits through another process.
   If implementing shared catalogs, specify owner-death recovery and reference
   lifetime; persisted stale fd integers are never recoverable object references.
5. For separate root launches, retain the explicitly documented boundary from
   §4 until deliberately expanded; registry/file-sharing state is wider. Add a
   focused independent-root negative/limitation test and do not label full named
   object interoperability as tested. Target requirements may force another task.

**Validation:** round-trip metadata/descriptor tests; malformed/truncated
bootstrap rollback; three-generation child tree with parent exiting first;
same inherited file position and sync/section effects observed independently.

**Completion items**

- [x] Handle/identity transfer has an exact ABI and per-object ownership rules: the bootstrap wire format and metadata v1 (D271, D274, `docs/abi.md`), `runtime::children` with `runtime::children::tests` (every field round-trips, lossless UTF-16 and host bytes; every truncation refused; single-byte corruption never panics and never decodes to the original; inconsistent values, indices, flags, versions and sections refused; 400 descriptors in batches keep their identity; a bootstrap cut short or unsealed drops what arrived, no descriptor leaked); per-type rules in `nt_layer::inherit` with `nt_layer::tests::inherit` (values, access, inherit/protect flags kept; a non-inheritable handle stays behind; one position, event, mutex and section backing; timer, port, thread and delete-on-close refused with `STATUS_NOT_SUPPORTED` and the reservation rolled back; attribute lists; inconsistent records refused before anything is built; ids from one family allocator, never reused). Native Windows run `43295623096` confirms the documented identity rules and shows ports and timers are inherited on Windows (D275, a recorded divergence awaiting the user's choice).
- [x] Independent parent/child operations and mixed wait-all prove shared state, owner-death recovery and survival after parent exit without replacing the local engine: `nt_layer::family::tests` (arena, sweep, reservations, names), `nt_layer::sync::tests::family` (12 tests: wake across members, mixed wait-all taking all or nothing, lowest index, promotion with a queued waiter, thread-exit and dead-member abandonment, signal-and-wait once, alerts and cancels, local signals poking mixed waiters, 8 threads × 300 mutual exclusion through mixed wait-alls, one proxy per object, no promotion of readiness sources or ports), `nt-layer/tests/family.rs` (real processes: independent operations and a mixed wait-all, a member `SIGKILL`ed inside the arena lock recovered through `EOWNERDEAD`, three generations with the first exiting first holding a mutex) and `runtime/tests/bootstrap.rs` (through the real bootstrap: one file position, event, semaphore, named mutex and section backing across parent and child, a mixed wait-all in the child, a mutex abandoned by the child's exit; three bootstrapped generations, the second re-exporting, the first exiting first). The engine stays the only engine; local-only waits take no arena lock.
- [x] Namespace reach and independent-root limits are explicit in docs and API status: D273, `docs/abi.md` ("M9 child bootstrap, inherited handles and the process family"), the named-object comment in `api/status.txt`, and the negative test `nt_layer::tests::inherit::a_name_in_one_family_is_not_found_by_an_independent_root`.

Execution record
Owner / agent / session: agent session, 2026-11-12.
Claimed UTC: 2026-11-12T19:30Z (Tasks 06 and 10 [DONE]).
Starting branch, HEAD and worktree changes: master at 514e5df, clean.
Dependency evidence checked: Task 06 [DONE] (D243: the engine, readiness, alerts; D247); Task 10 [DONE] (D257, D258); D69, D219 (amended by D239), D223, D89, D92, D95, D97, D170/D173 (sections), D253 (timers), D255, D267/D269 (ports are process-bound).
Current model (before any change): one process per root; no child launch (`sys::process` has only the Task 02 probes; `sys::fd` has the memfd/`SCM_RIGHTS` probes); `NtLayer` allocates ids from a per-process counter from 8 (`ClientIds`); handle entries record `inherit` and nothing reads it; the engine is per process (`sync::Engine`, `Arc` state); named objects are a per-process weak map (`waits::Names`); a file object's position is an `AtomicU64` in the object.
Plan: (1) D271 (bootstrap and handle ABI), D272 (family arena, locking, wakeup, owner death, ids), D273 (namespace reach, custody, independent roots), committed before code; (2) `sys`: sealed memfd, `SCM_RIGHTS` batches, the shared mapping, robust process-shared mutex, shared futex, OFD liveness locks; (3) the bootstrap codec and transport with round-trip, truncation, malformed-input and rollback tests; (4) the family arena (members, ids, objects, waiters, sweep) with host and multi-process tests; (5) the engine's family proxies, promotion and mixed waits; (6) handle export/import with per-type classification; (7) multi-process tests: independent parent/child operations, mixed wait-all, owner death, a three-generation tree with the parent exiting first; the independent-root negative test; (8) `docs/abi.md`, status, ledger and this record.
Decision entries and scope-ledger rows: D271, D272, D273 recorded with this claim, before any implementation; D223 amended by D273 (header only). Choices marked **Confirm** in them await the user. Ledger rows owned by T13: the private `child-bootstrap-protocol` and the `process-identity-handles` family (13 rows, 11 tested and 2 partial since M4; 8 `M9-bounded` rows missing).
Settled during implementation: D274 (amends D271: one descriptor per object shared by its handles, the arena at index 1, known sections critical, the file record's event flag, `NtCreateFile` records `OBJ_INHERIT`); D275 (amends D271 after native run `43295623096`: Windows inherits completion ports and waitable timers; minwine's refusal is a known divergence awaiting the user's choice).
Changed files / exported APIs: no export added or changed. c441233 (claim, D271–D273); 9448425 (`crates/sys/src/shm.rs`: shared mapping, robust process-shared mutex, shared futex, OFD liveness locks, `/proc/self/fd` reopen; `crates/sys/src/fd.rs`: sealed memfd, `SCM_RIGHTS` batches, `set_cloexec`; `crates/sys/src/futex.rs`: shared wait/wake; `crates/nt-layer/src/family.rs` and tests); 63c7cfb (`crates/nt-layer/src/sync.rs`: `Kind::Shared`, `promote`, `import`, `set_family`, the family wait path, pokes, `SyncError::Resources`; `waits.rs` maps it to `STATUS_INSUFFICIENT_RESOURCES`; `sync/tests/family.rs`, `nt-layer/tests/family.rs`); 296e597 (`crates/nt-layer/src/inherit.rs`: `HandleRecord`, `Inherited`, `ChildExport`, `NtLayer::{family, export_inheritable, new_child}`; `handles.rs`: `insert_at`, `values`, positions in the open file description; `ClientIds` from the arena; the family name catalog in `waits.rs`; `sys::mm::Backing::{from_fd, descriptor}`; `tests/inherit.rs`); b801104 (`crates/runtime/src/children.rs` and tests: codec, transport, `nt_layer`; `runtime/tests/bootstrap.rs`; `NtCreateFile` records `OBJ_INHERIT`; D274); 5fca252 (`tests/guest-progs/m9_inherit_native.c`, case `m9_inherit_native` (native-windows only), `.github/workflows/m9-inherit-windows.yml`, `docs/m9-evidence/task13-windows/run.ps1`); fc1fb05 (`docs/abi.md`, `api/status.txt` comment); then D275, evidence r1 and this record. Ledger: regenerated with `docs/m9-ledger.awk`, no difference (no export changed; the private `child-bootstrap-protocol` row is static `missing` by the generator's design; its ABI is D271/D274).
Codegraph: `codegraph_context`/`codegraph_explore` for the engine, handles, objects, sections, waits and the runtime start path; `codegraph_impact` on `wait_with` (10 symbols: `wait`, `WaitOp::run`, two engine tests). Gaps: calls through fields (`b.engine.*`, `self.handles.*`) are not linked, so the callers of the changed engine and handle-table functions were checked with a text search.
Commands, exit codes and log paths (`target/m9/task-13/`): `timeout 1800 cargo test -p nt-layer -p runtime -p gateway -p sys` 0 (nt-layer 231 + `tests/family.rs` 8, runtime 135 + `tests/bootstrap.rs` 6, gateway 17 + 2, sys 100); the multi-process files 5 runs each, all pass; `timeout 900 cargo clippy -p sys -p nt-layer -p runtime -p gateway --all-targets -- -D warnings` 0; `cargo fmt --all -- --check` 0; `cargo xtask check-lints` 0; `cargo xtask decisions --check` 0 (275 entries); `cargo xtask api-status --check` 0, `--write` (STATUS.md unchanged); `cargo xtask guest-dlls --release` 0, `guest-progs` 0; `cargo xtask conformance k32_more k32_file_mapping k32_basics ntdll_m4 k32_threads ntdll_sync` ok (after the `OBJ_INHERIT` change); the full suite `timeout 3600 cargo xtask conformance` 0: 145 ok, 0 failed, 20 skipped (the `since = M9` cases, by design while `IMPLEMENTED = 8`; `conformance-full.log`, sha256 dc0a96057fc659b0…); `cargo xtask conformance m9_inherit_native` fails under minwine as expected (`CreateProcessW` is not implemented, Task 14), like `m9_overlapped_native`.
Windows / compositor / hardware evidence and exact versions: manual workflow `m9-inherit-windows`, runner `windows-2025`, Windows Server 2025 Datacenter 10.0.26100.33674. Run `43295623096` (built from `5fca252`): `m9 inherit native: pass`, exit 0, no stderr, binary hash equal to the build job's; evidence `docs/m9-evidence/task13-r1-windows/` (its `SHA256SUMS` verifies), named by `windows-evidence` in `m9_inherit_native`; observations in D275. Wine 11.21 gives the same output (not evidence).
Benchmark baseline and result, if applicable: the in-process path. Engine level (a two-thread event ping-pong on `Engine`, release build, 300,000 round trips, median of five rounds, base = 9448425's `sync.rs`/`waits.rs`, alternating): base 579.5 / 581.3 / 609.6 ns, change 553.8 / 586.3 / 563.1 ns: no regression (`engine-pingpong-ab.log`). Guest level (`cargo xtask bench --engines minwine --warmups 3 --samples 20 event-ping-pong`, alternating in one tree): base 953.0 / 948.4 / 938.6, change 998.7 / 980.9 / 979.5 ns-per-op (`ab2-*.log`): about +4% for the change, not explained by the engine work the engine-level measurement covers; critical-section unchanged (8.16 ns). This difference is open (below).
Remaining limitations / external blockers / follow-up owners: the user decisions of D271–D275 are closed by D276 (1,024 members; an untransferable inheritable object fails the creation; ports and timers are family objects; the name limits are unchanged). The guest-level `event-ping-pong` difference (~4%) is outside Task 13's scope; its benchmark logs are kept as history (`target/m9/task-06`, `task-07` and `task-13`; local, not versioned). (1) Task 14: `CreateProcessW` and the private child entry that calls `runtime::children::{receive, nt_layer, ack}`, process/thread records (reserved kinds 9, 10), pidfds, `OpenProcess`/`GetProcessId`/`NtOpenProcess`/`NtGetNextProcess`/`GetProcessTimes` (the 8 `M9-bounded` T13 rows, which need process objects and stay `missing`), a guest-level three-generation fixture. (2) Task 15: cross-process byte-range locks and share modes, delete-on-close across processes, pipes. (3) Recorded limits: synchronous I/O on one inherited file object is serialized per process, not across processes (the position itself is one); a directory scan's position is per process; an inherited std-stream record names the child's own stream of that kind (Task 40 console object); named sections stay process-local (D273's path-backed proposal is not built); a family waiter re-registers on each wake (linear slot scans, bounded by the capacities); a `PulseEvent` on a family event can miss a waiter that has not looked again (documented as possible on Windows).
Finished UTC and final revision or working-tree diff hash: 2026-11-12, after 3cba700 (the last Task 13 commit). All three completion items are ticked with evidence. The user's decisions are recorded in D276 and implemented under D277. The guest-level `event-ping-pong` difference is not part of Task 13's scope (user decision, 2026-11-12): its benchmark data is kept as history and no new benchmark was run for this closure.

Follow-up (2026-11-12): the user decided the four choices (D276): (1) an untransferable inheritable object fails the whole creation; (2) ports and timers become family objects, timers first; (3) 1,024 family members; (4) the name limits stay. D277 is the design of family timers and ports (arena layout version 2), recorded before the code.
Follow-up implementation (2026-11-12): 503f36c (D276, D277); d3792a9 (`family.rs` layout version 2: 1,024 members and 1,024-bit bitmaps, timer arming and drivers, the packet pool, association entries, LIFO removers, port handle bits and close, sweep of dead drivers, removers and active counts; `sync.rs`: port promotion, posts, `remove_family`, atomic active counts from `deactivate`/`reactivate`, family `close_port`/`port_depth`; `timers.rs`: family sets and cancels, `fire_family`, 250 ms watch, `adopt_orphans`, `promote`, `NtLayer::has_family_timers`; `inherit.rs` and `runtime::children`: timer and port records (kinds 8 and 11); tests); c4acb4c (`m9_inherit_native` observes D277's cells). Tests: `nt_layer::family::tests` 10 (new: 1,023 reserved members, bits past the first word, a full sweep of 1,023 dead members in well under 2 s), `nt_layer::sync::tests::family` 19 (new: FIFO full-width packets across members, a remover queued before promotion, concurrency counted across members, LIFO release across members, close with the last handle of every member, a dead member's active count subtracted, the bounded pool), `nt_layer::tests::inherit` 12 (new: a family timer fired once by its driver and seen by both, re-set and cancel across members, the 250 ms watch tick, adoption of an orphan with one expiry for many missed periods, an APC timer of a dead driver cancelled, an armed timer exported with its driver, one port across members), `runtime/tests/bootstrap.rs` 8 (new: real processes: a child's packets reach the parent's blocked removal and back, a child-driven timer wakes the parent, a timer the child set and left armed when it exited is adopted and fired by the parent, the port stays open with the parent's handle); every multi-process file 8 runs, all pass; `cargo test -p nt-layer -p runtime -p gateway -p sys` 0 (nt-layer 245 + 8, runtime 135 + 8, gateway 19, sys 100); clippy and fmt 0; `cargo xtask conformance m9_wait_races m9_iocp m9_iocp_pending m9_tpio_callbacks m9_tpio_teardown m9_timer m9_apc m9_uring k32_threads ntdll_sync k32_pool k32_more k32_basics` all ok after the change. Native run `43306899359` (built from `c4acb4c`): `m9 inherit native: pass`; observed: a timer the parent set before creating the child fires in the child (`timer-parent-set-fires-in-child 0`), a packet the child posted is removed by the parent after the child exited (`port-child-packet-after-child-exit 1`), a timer the child set fires after the child exited (`timer-child-set-fires-after-child-exit 0`): D277's design matches; evidence `docs/m9-evidence/task13-r2-windows/`, now named by `windows-evidence` (r1 unchanged). Scheduler dependency (Task 08): the scheduler starts at a process's first `NtSetTimer` (D253); a child that inherits an armed timer needs it started by Task 14's child entry when `NtLayer::has_family_timers()` is true; the Task 13 tests drive `fire_due` directly, so the scheduler start itself is untested here.
Open items now: none for Task 13. (a) The user's decisions are taken (D276) and implemented (D277). (b) The `event-ping-pong` difference is outside Task 13's scope and is kept as benchmark history. (c) The Task 14 dependency is recorded under Task 14.
Native evidence replay (2026-11-15, the user's choice through Task 20's session): `cargo xtask m9-check --profile native-windows` could not replay this task's claimed runs, since the workflow wrote no observation and listed neither its runner nor the exe in `SHA256SUMS`. As Task 08 did, each claimed folder now has its observation written after the run from the folder's files, and `run.ps1` and the claimed exes appended to `SHA256SUMS` (the exe hashes from `hashes-run.txt`, which agrees with `build-SHA256SUMS` where the folder has one); the runner is the one the run used, since each run's revision had one dispatch and the script one committed version: `docs/m9-evidence/task13-r2-windows/` (`m9_inherit_native`, workflow `m9-inherit-windows`; `observation.txt`; `run.ps1` from `docs/m9-evidence/task13-windows/run.ps1`, whose only version before 4d5d922 is 5fca252's). The observations say they were written afterwards and are not listed. Replay reads `observation-<case>.txt` before `observation.txt` (D317; test `native_replay_reads_a_per_case_observation_first`). All 14 cases that claim Task 11 to 17 evidence replay as `pass (recorded)`; the files of the runs are unchanged.

### Task 14 [DONE] — Implement CreateProcess and pidfd-backed process lifecycle

**Dependencies:** 08, 13. **Primary files:** runtime child launcher;
`crates/sys` clone/exec/pidfd/wait boundaries; NT process/thread objects;
`guest-dlls/kernelbase/src/process.rs`; `crates/cli` child entry.

**Implementation instructions**

1. Implement the ledger's `CreateProcessW/A`, process-information/exit/terminate
   APIs and required NT creation primitives. Define application-name vs command
   line resolution, quoting, UTF-16 environment blocks, current directory,
   `STARTUPINFO` standard handles and attribute-list handle filtering. Reject
   unsupported flags/attributes with correct errors instead of ignoring them.
2. Start a fresh executable runtime through an audited clone3/exec path with
   `CLONE_PIDFD` and Task 13 bootstrap. In a multithreaded parent, post-clone child
   code may only perform the tiny reviewed async-signal-safe syscall/exec stub;
   no Rust allocation, SDL, NT locks or logging before exec. Do not fork and run
   the child's Windows loader in the parent's copied Rust state.
3. Use a startup acknowledgement for successful runtime/bootstrap creation and
   return pre-creation validation/exec failures to the parent. Distinguish later
   guest loader/import/DllMain failures, which can terminate an already-created
   child; capture Windows behavior for the failure cases rather than treating
   every loader error as CreateProcess failure. Gate the initial Windows thread
   so `CREATE_SUSPENDED` prevents its loader callbacks and application entry until
   ResumeThread. Do not equate SIGSTOP of the whole runtime with thread suspension.
4. Preserve full 32-bit Windows exit codes via the child status channel, including
   values greater than 255. Use pidfds for stable lifetime/signaling and waitid
   for child reaping; pidfd readiness alone does not contain a Windows exit code.
   Signal/exec/panic deaths have explicit mappings. Closing a process handle
   does not kill its process; a parent exiting does not kill children by default.
5. Integrate process/thread exit events with NT waits; no zombie or leaked
   bootstrap fd on failure. Keep user arguments from being interpreted as
   private launcher options. Document any private child entry as such.

**Validation:** Windows fixtures for quoting/env/directory/inheritance/suspended
startup; deterministic inherited-pipe handshake, full-status preservation;
1,000 create/fail/wait/close iterations and parent-dies-first cases.
[clone3 ABI](https://man7.org/linux/man-pages/man2/clone3.2.html),
[pidfd ABI](https://man7.org/linux/man-pages/man2/pidfd_open.2.html).

**Completion items**

- [x] Application children launch in the same prefix and match declared creation semantics. Under minwine, done: `m9_createprocess` (quoting, environment blocks, current directory, standard handles, handle-list attribute, application-name search, identity, creation errors), with the child in its parent's prefix and family through the D271 bootstrap; `m9_inherit_native` runs under minwine and its stdout equals the native r2 stdout line for line. Native evidence: run `43393652866` (windows-2025, Windows Server 2025 build 10.0.26100.33674, revision 86a465f): `m9 createprocess: pass`, exit 0 (`docs/m9-evidence/task14-r2-windows/`). The D278 choices it decides are listed in D278.
- [x] pidfd waits, full Windows status, suspended startup and rollback are verified. Under minwine and on the host, done: `nt_layer::tests::m9_process` (real host children: `STILL_ACTIVE`, the D94 record's 32 bits over the host's 8, `TerminateProcess`'s code over `SIGKILL`, the resume record sent once at count 0, suspend counts to 127), `m9_createprocess` `status` (0, 255, 256, 0x12345678, 0xC0DE1234), `suspended` (no child code for 500 ms before `ResumeThread`, counts 1 and 2), `loop` (1,000 rounds), `sys` `spawn_loop` and `an_exec_failure_returns_its_errno_and_leaves_no_child` (rollback leaves no descriptor and no child). Native evidence, the same run `43393652866`: suspended start, status above 255 and the 1,000-round loop pass on Windows Server 2025.
- [x] No central NT dispatcher, forked Rust runtime, zombies or unintended parent-death behavior exists: each child runs its own runtime and NT dispatch after `execve` of `minwine-child` (D278); the clone3 child runs only `sys::process::exec_stub` (raw `dup3`, `close_range`, `rt_sigprocmask`, `execve`, `write`, `_exit`); no `fork`, no `PR_SET_PDEATHSIG` anywhere in the host crates (text search); every child is reaped (`m9_process` checks `waitid` gives `ECHILD` after the reap; `spawn_loop` checks no child is left after 1,000 rounds; the conformance runner found no leftover process in 9 runs of `m9_createprocess` through it (1, 5 and 2 conformance runs, 1 `m9-check`)); closing every handle leaves the child running (`closing_every_handle_kills_nothing`, `m9_createprocess` `terminate`); a child that exits before its own child leaves it running (`m9_createprocess` `tree`, real minwine processes).

Execution record
Owner / agent / session: agent session (implementation owner brief), 2026-11-13.
Claimed UTC: 2026-11-13T06:30Z (Task 08 [DONE], Task 13 [DONE]).
Starting branch, HEAD and worktree changes: master at 691c23f, clean.
Dependency evidence checked: Task 13 [DONE] (D271, D272, D273, D274, D275, D276, D277: the bootstrap codec and transport `runtime::children::{send, receive, ack, wait_ack, nt_layer}`, the family arena layout version 2, `NtLayer::{family, export_inheritable, new_child, has_family_timers}`; the process and thread handle records, kinds 9 and 10, still refused); Task 08 [DONE] (D253, D254: the scheduler starts at a process's first `NtSetTimer`); Task 10 [DONE] (D257: `Reactor::poll` for runtime-owned descriptors, pidfds named); D89, D96 (no `__guest`, one in-process path), D92, D95, D71, D72, D84, D94 (the `MWST` full-status record).
Current model (before any change): no `CreateProcessW`/`A`, `GetExitCodeProcess`, `OpenProcess`, `GetProcessId`, `GetProcessTimes`, `NtOpenProcess`, `NtGetNextProcess` (ledger rows `missing`); `NtTerminateProcess` of any handle but the current process's is `STATUS_OBJECT_TYPE_MISMATCH`; `Object::Process` is only the current process; `sys::process` has only the Task 02 probes; `minwine run` is the only entry and `crates/cli` has one binary.
Plan: (1) D278 (and further entries only as needed) recorded before code; (2) `sys::process`: the clone3/exec stub with prepared argv/envp/descriptors, `waitid` on a pidfd, `pidfd_send_signal`, process times; (3) a private child-entry binary and the runtime's child start (bootstrap receive, ack, the suspended gate, the timer scheduler when `has_family_timers`); (4) the parent's launch, process and initial-thread objects in the NT layer, pidfd readiness through `Reactor::poll`, the full status through the D94 record; (5) the private create call, ntdll and kernelbase exports; (6) host tests, the `m9_createprocess` fixture and case; (7) ledger, status, `docs/abi.md`, this record.
Decision entries and scope-ledger rows: recorded as D278 (`docs/decisions/D278-m9-task-14-createprocess-a-private-child-entry-clone3-exec-and-pidfd-process-objects.md`) before any implementation code, index regenerated (`cargo xtask decisions --index`, `--check` 0, 278 entries). Choices D278 leaves to the user, with the defaults in force: `CREATE_NEW_CONSOLE`/`DETACHED_PROCESS` accepted with the host streams until Task 40; `OpenProcess` of a family member that is not the caller's own child `STATUS_NOT_SUPPORTED` until arena process records exist; an unrecorded signal death `STATUS_CONTROL_C_EXIT` for `SIGINT`, else `STATUS_UNSUCCESSFUL`. Scope rules (`docs/m9-scope-rules.tsv`): `process-create` (T14) gains `OpenProcess`, `GetProcessId`, `GetProcessTimes`, `NtOpenProcess`, `NtGetNextProcess` (from T13's `process-identity`, which keeps `NtQueryInformationProcess` and the handle functions) and `InitializeProcThreadAttributeList`, `UpdateProcThreadAttribute`, `DeleteProcThreadAttributeList` (from POST); `NtCreateProcess`, `NtCreateProcessEx`, `RtlCreateUserProcess`, `CreateProcessAsUserW` leave it (POST). Ledger regenerated with `docs/m9-ledger.awk` from `cargo xtask api-status --list '*'` (errors 0; diff `target/m9/task-14/ledger.diff`): only those rows and the new kernelbase rows change; `ZwOpenProcess`/`ZwGetNextProcess` are POST rows, as earlier `Zw` aliases. Targets in `api/scope.txt` unchanged (the rows stay `M9-bounded`, promotion is Task 47's).
Changed files / exported APIs: `crates/sys/src/process.rs` (`ExecPlan`, `spawn`, `exec_stub`, `Exit`, `wait_exit`, `pidfd_kill`, `status_pipe`, `read_status`, `times_of`, `self_times`; tests), `crates/sys/src/terminal.rs` (`parse`), `crates/sys/tests/spawn_loop.rs`; `crates/nt-types` (syscalls 101 `MinwineCreateProcess` Local 1, 102 `NtOpenProcess` Broker 4, 103 `NtGetNextProcess` Broker 5; `STATUS_CONTROL_C_EXIT`; `layout::{create_process, kernel_user_times}`; `memory::PROCESS_TIMES`; `sync::process` rights and mapping); `crates/nt-abi` (`LocalRequest::CreateProcess`, `NtRequest::{OpenProcess, GetNextProcess}`; tests); `crates/nt-layer` (new `process.rs`: `ChildProcess`, `ChildSpec`, `exit_code`, `NtLayer::{insert_child, set_create_time}`, open, next, terminate, query, suspend/resume of the initial thread; `Object::{Child, ChildThread}` through `handles.rs`, `files.rs`, `objects.rs`, `waits.rs`, `inherit.rs`, `info.rs`, `lib.rs`; tests `tests/m9_process.rs`); `crates/runtime` (new `launch.rs` and `launch/tests.rs`: `Launch`, `Runtime::launch`, the reap watch; `lib.rs`: `RunConfig::child_entry`, `run_child`, the suspended gate `wait_for_resume`, the prefix and creation time; `dispatch.rs`: the `MinwineCreateProcess` arm, `Runtime::launch` field; `process.rs`: an exact command line and environment block; `timers.rs`: `start_family_timers`); `crates/cli` (`Cargo.toml` second binary `minwine-child`, `src/child.rs`; `main.rs` sets the child entry); guest: ntdll `NtOpenProcess`, `NtGetNextProcess` and `Zw` aliases; kernelbase `create.rs` (`CreateProcessW`, `CreateProcessA`, `CreateProcessInternalW`, `GetExitCodeProcess`, `GetProcessId`, `GetProcessTimes`, `OpenProcess`, `InitializeProcThreadAttributeList`, `UpdateProcThreadAttribute`, `DeleteProcThreadAttributeList`) with kernel32 forwarders; `env.rs` `block` crate-visible; fixture `tests/guest-progs/m9_createprocess.c`, case `tests/conformance/m9_createprocess` (`oracle = no`, profiles no-display native-windows, no `windows-evidence`); `tests/conformance/m9_inherit_native/case.txt` gains the no-display profile (its native observations and `windows-evidence` unchanged); `api/status.txt`, `api/STATUS.md` (by `--write`), `docs/abi.md` (syscalls 101 to 103, "M9 CreateProcess (D278)", the bootstrap note), `docs/m9-scope-rules.tsv`, `docs/m9-api-scope.tsv` (generated), `docs/decisions/README.md` (generated), this record. Nothing committed or pushed.
Codegraph: `codegraph_context` for the launch/bootstrap area and two `codegraph_explore` calls (the project budget), then Read at the lines edited. `codegraph_impact` before editing shared functions: `query_process` (none besides itself), `waitable` (`wait`, `signal_and_wait`), `suspend_resume` (none), `export_inheritable` (none), `ProcessSpec` (`build`, the process tests' `spec`), `main_thread` (`run_prepared`, `run`). Gaps: codegraph does not resolve module-path calls from `NtLayer::dispatch` (`info::query_process`, `threads::suspend_resume`, `threads::query`) nor field and closure calls (`gateway.with_nt_layer(|nt| ...)`, `self.io.poll`); their call sites were found with a text search (`lib.rs` dispatch arms, `grep -n "Object::IoCompletion"` for every exhaustive `Object` match, 23 sites).
Commands, exit codes and log paths (`target/m9/task-14/`, `commands.jsonl`, `results.json`, `environment.json`, `logs/`): `cargo fmt --all -- --check` 0; guest `cargo fmt --manifest-path guest-dlls/Cargo.toml --all -- --check` 0 on the Task 14 files, but the same check fails on the clean HEAD for `guest-common/src/platform.rs`, which this task does not touch (pre-existing, `logs/fmt-guest-pre-existing.log`); `timeout 900 cargo clippy -p sys -p nt-types -p nt-abi -p nt-layer -p runtime -p gateway -p cli --all-targets -- -D warnings` 0 (after one fix: an `unsafe` block with two operations); guest clippy (`-p ntdll -p kernelbase`, host target) 0; `timeout 1800 cargo test -p nt-types -p nt-abi -p nt-layer -p runtime -p gateway -p sys -p cli` 0 (nt-types 6, nt-abi 38, nt-layer 256 + `tests/family.rs` 8, runtime 137 + `tests/bootstrap.rs` 8, gateway 17 + 2, sys 103 + 1 + 1 + `spawn_loop` 1, cli 10 + 15 + 4), again 0 after the reap fix; the multi-process files (`nt-layer --test family`, `runtime --test bootstrap`, `sys --test spawn_loop`, `nt-layer m9_process`, `sys process`) 5 runs each, all pass (`logs/repeat-{1..5}.log`); `check-lints` 0, `check-nt-layer-deps` 0, `check-platform-deps` 0, `decisions --check` 0 and `--index` 0, `api-status --check` 0, `--write` 0, `--strict` 0, `apiset-table --check` 0, `targets --check` 0; `guest-dlls --release` 0, `guest-dlls` 0, `guest-progs` 0, `check-guest-binaries` 0, `check-guest-unsafe` 0; `cd fuzz && cargo fuzz run --debug-assertions nt_decode -- -max_total_time=300` 0 (42.9 M runs, no crash); `cargo xtask conformance m9_createprocess` ok (115 s); `conformance --repeat 5 m9_createprocess` ok (5 runs); `conformance --repeat 5 m9_inherit_native` ok; the regression set `conformance m9_createprocess m9_inherit_native k32_threads ntdll_sync k32_pool k32_more k32_basics m9_timer m9_iocp m9_iocp_pending m9_wait_races ntdll_io ntdll_m4 ntdll_rtl m6_selfcheck k32_selfcheck ntdll_selfcheck m9_apc m9_uring` 0, 19 ok; after the reap fix `conformance --repeat 2 m9_createprocess m9_inherit_native k32_threads ntdll_sync m9_timer m9_iocp` 0, all ok; `m9_createprocess` run directly with `MINWINE_IO_URING=off` (the per-child reaper thread) pass, and with a release `minwine` pass; `m9-check --profile no-display m9_createprocess m9_inherit_native` 0 (both pass, local; `m9-check/no-display`); `m9-check --profile native-windows m9_createprocess` 1, `not-run (none)`, as it must be without a native run. `timeout 3300 cargo xtask ci --without-math-reference` 0 (`logs/ci-without-math-reference.log`; the math-reference suite and the full conformance suite were not run).
Windows / compositor / hardware evidence and exact versions: none for `m9_createprocess`. No native Windows run: the established route (Task 13's `m9-inherit-windows` workflow on a GitHub-hosted `windows-2025` runner) needs a pushed commit and a workflow dispatch, and this session is not authorized to commit or push. `m9_inherit_native` keeps its native evidence `docs/m9-evidence/task13-r2-windows/` (run 43306899359); its minwine stdout (CR removed) equals that native stdout exactly. Host Linux 7.3.4-1-cachyos, rustc 1.97.0, llvm-mingw clang 23.1.3. No Wine run.
Benchmark baseline and result, if applicable: no benchmark claim; no existing path changed its cost except one `Option` lookup in the process query and thread suspend/query dispatch. Measurement for D278's `CLONE_VM`-less clone: with a release `minwine`, the whole `m9_createprocess` run (about 1,030 children) takes 111 s, and a root `minwine run` of the same image takes 107 ms; a child launch therefore costs about one runtime start, and the page-table copy of the clone is not visible next to it (`logs/release-m9_createprocess.log`).
Remaining limitations / external blockers / follow-up owners: blocker for [DONE]: a native Windows run of `m9_createprocess` (profile native-windows; it decides the D278 choices marked unverified: search and `.exe` rules beyond the documented cases, the error codes for a missing image, a non-image, a bad directory and conflicting console flags, `ERROR_ACCESS_DENIED` for terminating an ended process, `STILL_ACTIVE`, the handle-list attribute) and the native 1,000-round loop; it needs the user's authorization for a commit, a push and a workflow run (as for Tasks 08 and 13), and a workflow and run script like `.github/workflows/m9-inherit-windows.yml` (not written in this session). The three user choices above (D278). Limits recorded in D278: `OpenProcess`/`NtGetNextProcess` reach only the process itself and its own children (arena process records, kinds 9 and 10 for inheritable process and thread handles, are a follow-up, Task 14 or a new task); an inheritable process or thread handle fails a creation with inheritance; a child's initial-thread handle signals at process exit; suspending another process's started initial thread is `STATUS_NOT_SUPPORTED`; `PebBaseAddress` of a child is 0; a `STARTUPINFO` standard handle that is not inherited (or NULL) gives the child its host stream (replaced by D328: the child gets the value, or NULL); a command line that is not valid UTF-16 is refused (the loader's `String` parameters); a 32-bit image is `ERROR_BAD_EXE_FORMAT`; the search with a NULL application name uses `SearchPathW`'s order, which omits `C:\Windows\System` (16-bit), a difference from D278's list. Follow-up owners: Task 15 (pipes and the `m9_childpipe` fixture: inherited pipe handshake, EOF, full status through a pipe), Task 40 (console object: console flags and standard handles), Task 42 (CRT spawn/exec over `CreateProcess`), Task 47 (row promotion).
Finished UTC and final revision or working-tree diff hash: 2026-11-13T07:35Z; master at 691c23f with the changes uncommitted; working-tree diff hash (sha256 of `git diff HEAD` without this file, followed by each untracked file, sorted, as `== <path>` and its bytes): 209be23d24cd356954f29f939ff4fa6acf2fcf45fa8393c9d6e169025f09e44e. Nothing committed or pushed. Task 14 stays [PROGRESS]: completion item 3 is ticked; items 1 and 2 are done under minwine and wait on the native Windows run of `m9_createprocess` (the named blocker).
Native run r1 (2026-11-13, Task 14, committed revision 965797e): GitHub Actions run `43391205740` (build and run jobs succeed) on `windows-2025`, image 10.0.26100.33674 (Windows Server 2025 Datacenter), exe SHA-256 `02472424970cdae1a3c167b9133be9506228b0d2866d83953f1022ee252f3a8b`, evidence `docs/m9-evidence/task14-r1-windows/`. The fixture printed `m9 createprocess: fail` (exit 1) with one failed check: `errors-not-an-image` returned 216 (`ERROR_EXE_MACHINE_TYPE_MISMATCH`) where the fixture expected 193 (`ERROR_BAD_EXE_FORMAT`). Microsoft's documentation does not name the code for a non-image file, so the expectation is open and needs a decision (open item for the user): the expected value, or an observe line, and the minwine side (which returns 193 today). All other families printed `ok` natively, including status above 255, the suspended start, the 1,000-round loop and the tree. The case does not name r1 as passing, and Task 14 stays `[PROGRESS]`.

Native run r2 and closure (2026-11-13): the rule that r1 exposed is D281 (a non-empty file with no PE signature at `e_lfanew` gives 216; an empty file gives 193), measured by the probe run `43392278080` (`docs/m9-evidence/task14-probe-r1-windows/`, twelve files). The fixture now checks both (`errors-empty-image` 193, `errors-not-an-image` 216). The local `no-display` run passes. Native run `43393652866` on `windows-2025` (Windows Server 2025 build 10.0.26100.33674, exe SHA-256 in `docs/m9-evidence/task14-r2-windows/build-SHA256SUMS`, revision 86a465f) prints `m9 createprocess: pass`, exit 0, evidence `docs/m9-evidence/task14-r2-windows/`, named by the case's `windows-evidence`. Regression under minwine after the `rtl` change: `cargo xtask conformance` on `k32_basics k32_more k32_pool k32_threads m9_createprocess m9_inherit_native m9_iocp m9_timer m9_wait_races ntdll_m4 ntdll_sync` exits 0, all `ok`. Decisions: D278 (process design), D279 (a hosted Windows runner is native evidence), D280 (console flags accepted and logged; cross-member `OpenProcess` deferred to Task 46 unless a program needs it; host panics record `STATUS_INTERNAL_ERROR`), D281 (the non-image rule). Follow-ups: cross-member `OpenProcess`, `NtOpenProcess` and `NtGetNextProcess` (Task 46, D280); console object and the console flags' real effect (Task 40); pipes and `m9_childpipe` (Task 15); CRT spawn (Task 42); ledger row promotion (Task 47). The closure is committed after revision 86a465f.
Native evidence replay (2026-11-15, the user's choice through Task 20's session): `cargo xtask m9-check --profile native-windows` could not replay this task's claimed runs, since the workflow wrote no observation and listed neither its runner nor the exe in `SHA256SUMS`. As Task 08 did, each claimed folder now has its observation written after the run from the folder's files, and `run.ps1` and the claimed exes appended to `SHA256SUMS` (the exe hashes from `hashes-run.txt`, which agrees with `build-SHA256SUMS` where the folder has one); the runner is the one the run used, since each run's revision had one dispatch and the script one committed version: `docs/m9-evidence/task14-r2-windows/` (`m9_createprocess`, workflow `m9-inherit-windows`; `observation.txt`; `run.ps1` from `docs/m9-evidence/task13-windows/run.ps1`, whose only version before 4d5d922 is 5fca252's). The observations say they were written afterwards and are not listed. Replay reads `observation-<case>.txt` before `observation.txt` (D317; test `native_replay_reads_a_per_case_observation_first`). All 14 cases that claim Task 11 to 17 evidence replay as `pass (recorded)`; the files of the runs are unchanged.

Follow-up record (D328, 2026-11-16): a child's standard handles as Windows gives them. Found by Task 22: without `STARTF_USESTDHANDLES` every child got its host streams, so a grandchild of a process whose handles came from `STARTF_USESTDHANDLES` wrote to the top-level output instead of its parent's pipe; D278's account of Windows here ("an invalid or NULL value") was wrong. Probe `tests/guest-progs/m9_stdinherit_probe.c` (observation only), native run `43875426758` (windows-2025, build 10.0.26100.33674, from 68986bc), evidence `docs/m9-evidence/task14-stdinherit-probe-r1-windows/`: with `STARTF_USESTDHANDLES` the values as they are, or NULL without `bInheritHandles`; otherwise the creator's current standard handles as they are with `bInheritHandles` and duplicated (other values, inheritable) without; NULL for `DETACHED_PROCESS`; a new console for `CREATE_NEW_CONSOLE` and `CREATE_NO_WINDOW`; a process's own redirected standard handles inheritable. Changed: kernelbase `create` sends the creator's current handles without `STARTF_USESTDHANDLES`; `runtime::launch::std_plan` applies the table; `NtLayer::export_inheritable` takes `duplicates` (exported at the lowest value no record uses); the bootstrap's tag 7 is typed (NULL, a value that may name nothing, a host stream), protocol and metadata version 2; `NtLayer::new` and a child's host streams are inheritable. Tests: `runtime::launch::tests::the_standard_handle_rules`, `nt_layer::tests::inherit::standard_handles_duplicate_into_the_child_and_values_may_dangle`, the bootstrap codec tests; fixture `conformance:m9_stdinherit` (self-checking, every row but the console ones): passes under minwine (`m9-check --profile no-display`, with `m9_createprocess`, `m9_childpipe`, `m9_inherit_native`, `m9_known_folders`, `m9_uring_pipe`, `m9_share`, `m9_locks`, `m9_iocp` unchanged) and natively, run `43877812973` (windows-2025, build 10.0.26100.33674, from 97f905c), `m9 stdinherit: pass`, exit 0, evidence `docs/m9-evidence/task14-stdinherit-r1-windows/`; `cargo xtask ci --without-math-reference` 0. Recorded differences: a new console is the host streams until Task 40; a duplicate's value can coincide with the creator's; a GUI-subsystem child is unmeasured.

### Task 15 [DONE] — Complete pipes and cross-process sharing/locking semantics

**Dependencies:** 11, 14. **Primary files:** NT file/pipe objects and VFS;
sys pipe/socket/OFD-lock boundaries; kernelbase pipe APIs; shared prefix metadata.

Inherited (D266, from Task 11): the guest pipe traffic of the `m9_uring_*` family. Task 15 provides a guest-openable pipe (`CreatePipe`, anonymous pipe file objects, asynchronous when overlapped) and adds the pipe cases to `m9_uring` with their own native Windows run, as Task 11 did for regular files (D244). The reactor already handles pipe descriptors (Task 10).

**Implementation instructions**

1. Implement anonymous pipes, inherited standard-handle redirection and the
   ledger-owned named-pipe subset. Define byte/message modes, duplex/access,
   blocking/nonblocking operation, connect/disconnect, EOF, broken pipe, buffer
   sizes, peek and overlapped completion. Use a transport with explicit framing
   for message mode; Unix socket stream behavior alone is not message mode.
2. Parent and child must independently close unused ends so EOF arrives. Duplicate
   handles share the right open-description state. A pending read retains the
   object through cancellation; close does not produce duplicate completions.
3. Extend D97's in-process file-sharing/byte-range-lock state across application
   processes in the same prefix. Key by actual file identity across C:/Z:/symlink
   aliases; keep Windows sharing/delete and owner semantics in explicit metadata.
   Use OFD/advisory locks for coordination where applicable, not as a substitute
   for Windows share masks. Include independent root launches for this contract.
4. Specify crash cleanup, last-handle delete, duplicate/inherited lock behavior,
   and unlinked/replaced inode cases. Keep all lock acquisition and blocking
   pipe I/O outside the global NT mutex. Update D97's open limitation only for
   behavior demonstrated across processes.

**Validation:** inherited-pipe exit fixture with parent and child assertions;
two independent runtimes contest share masks/byte ranges; alias opens; forced
crash releases metadata without orphan locks; async named-pipe cancel/connect races.

**Completion items**

- [x] Child pipe traffic, EOF and full-status exit match the M9 exit requirement. Step 1: `conformance:m9_childpipe` (exact command line and Unicode environment, three inherited pipe ends through `STARTF_USESTDHANDLES` and `PROC_THREAD_ATTRIBUTE_HANDLE_LIST`, 10,000 bytes and end of file both ways, exit 0x12345678, no holder left after the child exits, a duplicated write end, 1,000 echo rounds with codes above 255) passes under minwine (`m9-check --profile no-display`, `conformance --repeat 5`) and natively: run `43420856967` (windows-2025, Windows Server 2025 build 10.0.26100.33674, built from 892419c), `m9 childpipe: pass`, exit 0, evidence `docs/m9-evidence/task15-s1-r2-windows/`; host: `runtime/tests/bootstrap.rs` `an_inherited_pipe_end_carries_bytes_and_the_parent_keeps_no_copy` (real processes; the parent's descriptor count of the pipe; fails under a mutation that keeps the export's copies).
- [x] Supported named-pipe modes have independent data and completion checks. Step 2: `conformance:m9_pipes` (byte and message modes, the zero-length read, connect, disconnect, the client calls, 200 races for the last instance, 1,000 connect/transact/disconnect rounds) passes under minwine (`m9-check --profile no-display`, `conformance --repeat 5`) and natively: run `43471229618` (windows-2025, Windows Server 2025 build 10.0.26100.33674, built from 68048fe), `m9 pipes: pass`, exit 0, evidence `docs/m9-evidence/task15-s2-r2-windows/`; host: `nt_layer::tests::m9_named_pipes`, `nt-layer/tests/named_prefix.rs` (independent processes in one prefix), `runtime::io::tests` readiness requests (D284).
- [x] Cross-process sharing/locking and crash cleanup are demonstrated, not inferred from host locks. Step 3 (byte-range locks, D288 to D291): `conformance:m9_locks` passes under minwine and natively, run `43570857835` (built from e3700a7), evidence `docs/m9-evidence/task15-s3-r2-windows/`; host: `nt-layer/tests/locks_prefix.rs`. Step 4 (share modes, delete-on-close, the delete disposition, rename, crash cleanup; D292 to D296): `conformance:m9_share` (every case of probe r1 with its native value, child processes as holders, a terminated holder with and without a pending delete, 1,000 rounds in each of two processes) passes under minwine (`m9-check --profile no-display`, `conformance --repeat 5`) and natively: run `43596712656` (windows-2025, Windows Server 2025 build 10.0.26100.33674, built from 2472911), `m9 share: pass`, exit 0, evidence `docs/m9-evidence/task15-s4-r2-windows/`; host: `nt-layer/tests/share_prefix.rs` (independent processes on one prefix through C:, Z:, hard and symbolic links; `SIGKILL`; 1,000 rounds), `nt_layer::tests::m9_share`. Recorded differences: D290, D291, D293, D295.

Execution record (step 1 of 4: anonymous pipes, inherited pipe traffic and the pipe part of the `m9_uring` family)
Owner / agent / session: agent session (implementation owner brief for step 1), 2026-11-13.
Claimed UTC: 2026-11-13T11:12Z (Task 11 [DONE], Task 14 [DONE]).
Starting branch, HEAD and worktree changes: master at 7cca0fe, clean.
Dependency evidence checked: Task 11 [DONE] (D260, D261, D263, D264, D266: asynchronous file objects, `CancelIo`, the IOSB order, zero length; the guest pipe traffic of `m9_uring` moved here); Task 14 [DONE] (D278, D280, D281: `CreateProcessW`, the private child entry, the bootstrap and handle export); Task 13 [DONE] (D271, D273, D274, D275, D276, D277: the bootstrap, descriptor custody, transferable classes); Task 10 [DONE] (D257, D258: the reactor, cancellation, last close); Task 12 [DONE] (D267, D269: completion ports); D89, D92, D93, D95.
Plan (step 1): (1) D282 recorded before code; (2) native probe of the pipe error codes (run r1); (3) `sys::pipe`; (4) anonymous pipe objects in the NT layer (`NtCreateNamedPipeFile` with an anonymous name, pipe information classes, nonblocking state); (5) ntdll and kernelbase exports; (6) inheritance and parent duplicate release; (7) fixtures `m9_childpipe` and the pipe cases of `m9_uring`; (8) native run r2. Steps 2 to 4 (named pipes, cross-process byte-range locks, share modes) follow.
Decision entries and scope-ledger rows: recorded as D282 (`docs/decisions/D282-m9-task-15-step-1-anonymous-pipes-and-child-pipe-traffic.md`, after the probe run r1 and before any implementation code; amends D257 and D271 by header) and D283 (`docs/decisions/D283-m9-task-15-step-1-native-evidence-of-run-r2-amends-d282.md`, from run r2; amends D282, and corrects D282's "internal" reading: probe class 11 is `FileLinkInformation`). Index regenerated, `decisions --check` 0 (283 entries). Proposed, not recorded: none. Scope rules (`docs/m9-scope-rules.tsv`) unchanged: the rows stay T15 `pipes-named-anonymous` and `NtFsControlFile`/`ZwFsControlFile` stay T17 `copy-progress-sparse`. Ledger regenerated with `docs/m9-ledger.awk` from `cargo xtask api-status --list '*'` (errors 0; `target/m9/task-15/ledger.diff`): `CreatePipe`, `PeekNamedPipe`, `GetNamedPipeInfo`, `SetNamedPipeHandleState` (kernel32, kernelbase, the namedpipe API sets), `NtCreateNamedPipeFile`/`ZwCreateNamedPipeFile` and `NtFsControlFile`/`ZwFsControlFile` go from `missing` to `partial`; targets in `api/scope.txt` unchanged (`M9-bounded`; promotion is Task 47's).
Changed files / exported APIs: commits 41907d7 (claim, `tests/guest-progs/m9_pipe_probe.c`, case `m9_pipe_probe` native-windows only), cceeb5d (D282, `docs/m9-evidence/task15-s1-r1-windows/`, probe fix), 96300d3 (`Cargo.toml`: the pinned `rustix` gains its `pipe` feature, no new crate; `crates/sys/src/pipe.rs`; `crates/nt-types` syscalls 104 `NtCreateNamedPipeFile` Broker 14 and 105 `NtFsControlFile` Broker 10, `STATUS_PIPE_CLOSING`/`_EMPTY`/`_NOT_AVAILABLE`, `info_class` 23 to 25, `file::pipe`; `crates/nt-abi` `CreateNamedPipe`, `NtRequest::{CreateNamedPipeFile, FsControlFile}`; `crates/nt-layer` new `pipes.rs`, `handles.rs` `PipeState`, `FileObject::pipe`, `Object::NamedPipeRoot`, `vfs.rs` `NtPath::NamedPipeRoot`, `files.rs`, `lib.rs`, `inherit.rs` record kind 12, `objects.rs`, `waits.rs`, `sections.rs`, `pending.rs` `Request::is_read`; `crates/rtl/src/error.rs` 0xC00000AC to 231, 0xC00000B1 and 0xC00000D9 to 232; `crates/runtime/src/children.rs` kind 12 codec; ntdll `NtCreateNamedPipeFile`, `NtFsControlFile` and `Zw` aliases; kernelbase `pipe.rs` `CreatePipe`, `PeekNamedPipe`, `GetNamedPipeInfo`, `SetNamedPipeHandleState` with kernel32 forwarders; tests `nt_layer::tests::m9_pipes`, `tests::inherit` pipe test, `nt_abi::tests`, `runtime::children::tests`, `runtime/tests/bootstrap.rs` pipe test; `api/status.txt`, `api/STATUS.md` (by `--write`), `docs/abi.md`, `docs/m9-api-scope.tsv` (generated)), 892419c (fixtures `m9_childpipe`, `m9_uring_pipe` and their cases; probe extended), 04d7040 (D283, `docs/m9-evidence/task15-s1-r2-windows/`), 75fbe9f (the D283 rules in the NT layer and codec; `m9_uring_pipe` with 4,096-byte quotas; case files), and the commit that adds this record. The `m9_uring` pipe traffic (D266) is a new fixture and case, `m9_uring_pipe`, not more of `m9_uring.c`, whose native run `43274034727` stays the evidence of its regular-file cases (D282).
Codegraph: `codegraph_context` for the file-object and inheritance area and one `codegraph_explore` (`FileObject`, `insert_host_file`, `prepare_io`/`prepare_data`, `IoOp`, `std_device`, `io_status`, `HandleRecord`, `ChildExport`, `export_inheritable`); the project's explore budget is 2 calls, so the rest was read with Read at the lines edited (`files.rs`, `lib.rs`, `handles.rs`, `inherit.rs`, `pending.rs`, `vfs.rs`, `children.rs`, `launch.rs`, `io.rs`). `codegraph_impact` before editing shared functions: `prepare_data` (no indexed caller: the module-path call `files::prepare_data` from `NtLayer::dispatch` is not resolved), `create_file` (`dispatch`, `handle`; the bootstrap test helper of the same name), `export_file` (`export_inheritable`, then `Runtime::launch`); `codegraph_callers`: `query_information` (none indexed: module-path call), `decode_record` (`decode`). Gaps: codegraph does not resolve module-path calls from `NtLayer::dispatch` (`files::query_information`, `files::set_information`, `files::query_volume`, `files::cancel_io`), field calls (`self.pending.complete`, `self.handles.get`, `b.executor`) or closures (`gateway.with_nt_layer(|nt| nt.export_inheritable(..))`); those sites were found with `grep -n` (the exhaustive `Object` matches by `grep -n "Object::ChildThread"`, 18 sites, and `grep -n "NtPath::NullDevice"`, 11 sites) and the compiler's exhaustiveness errors.
Commands, exit codes and log paths (`target/m9/task-15/`: `commands.jsonl`, `results.json`, `logs/`; local, not versioned): final revision: `cargo fmt --all -- --check` 0; `timeout 900 cargo clippy -p sys -p nt-types -p nt-abi -p nt-layer -p runtime -p gateway -p cli -p rtl --all-targets -- -D warnings` 0; guest clippy (`-p ntdll -p kernelbase`, host target) 0; guest `cargo fmt --check` 1, only the pre-existing `guest-common/src/platform.rs` diff (Task 14 noted it); `timeout 1800 cargo test -p sys -p nt-types -p nt-abi -p nt-layer -p runtime -p gateway -p cli -p rtl` 0 (nt-layer 270 + family 8, runtime 139 + bootstrap 10, sys 109 + 3, nt-abi 40, rtl 74 + 1, gateway 17 + 2, cli 10 + 15 + 4, nt-types 6); the multi-process files 5 runs each (`runtime --test bootstrap`, `nt-layer --test family`, `sys` pipe tests, `nt-layer` `m9_pipes` and `tests::inherit`) all pass (`logs/repeat-*.log`); `check-lints` 0, `check-nt-layer-deps` 0, `check-platform-deps` 0, `check-guest-unsafe` 0, `check-guest-binaries` 0, `decisions --index` 0 and `--check` 0, `api-status --write` 0, `--check` 0, `--strict` 0, `apiset-table --check` 0; `guest-dlls --release` 0, `guest-dlls` 0, `guest-progs` 0; `m9-check --profile no-display m9_childpipe m9_uring_pipe` 0 (both pass); `cargo xtask conformance m9_childpipe m9_uring_pipe k32_basics k32_more k32_pool k32_threads m9_createprocess m9_inherit_native m9_iocp m9_timer m9_wait_races ntdll_m4 ntdll_sync m9_uring m9_uring_held m9_uring_disabled` 0, 16 ok; `conformance --repeat 5 m9_uring_pipe m9_childpipe` 0, 5 runs each (5,000 child echo rounds, end of file every round), no `minwine-child` left (`ps`); `m9-check --profile native-windows m9_childpipe` 1: the `m9-inherit-windows` evidence layout has no `observation.txt` (the same holds for `m9_createprocess` and `m9_inherit_native`; not a failed run). Mutation: keeping the export's descriptors after `commit` fails the bootstrap pipe test. An earlier `conformance --repeat 5` mixed a rebuilt fixture with an older binary and its `m9_uring_pipe` result is void (`logs/conformance-repeat5.log`); its "leftover 2" was `pgrep -f` matching its own shell. Not run: `cargo xtask ci` as a whole, the math-reference suite, the full conformance suite, a fuzz campaign of `nt_decode` for the two new decoders.
Windows / compositor / hardware evidence and exact versions: two native runs, both of the manual workflow `m9-inherit-windows` on `windows-2025` (Windows Server 2025 Datacenter 24H2, build 10.0.26100.33674, runner image `win25-vs2026 20261103.298.1`). r1, run `43416024254`, built from 41907d7, `m9_pipe_probe.exe` sha256 50d4612c6d77f00de3bab61d8c55c196aecac21baa5679f2a73fb736efc5c577: observations up to its deliberate `CreatePipe(NULL, ...)`, which faulted (0xC0000005); evidence `docs/m9-evidence/task15-s1-r1-windows/`; settled D282. r2, run `43420856967`, built from 892419c: `m9_childpipe.exe` 4a2f47d8b4dfd0c2a1353edf193204de68a2b791d4cda5b037d7d383f39e0f58 `m9 childpipe: pass` exit 0; `m9_pipe_probe.exe` 9c5a99a9f28154721b94ac9d9044d9fd868a5e7380498a2815ca98c1fb6ae240 ran to its end (exit 0); `m9_uring_pipe.exe` 0cae8fa437f954b69b4ac712b688b3c565731730e796c3b7a70520763b65a8b5 timed out after 300 s with no output (its zero-quota pipes buffer nothing on Windows); evidence `docs/m9-evidence/task15-s1-r2-windows/`; settled D283. Host Linux 7.3.4-1-cachyos, llvm-mingw 20261006. No Wine run.
Benchmark baseline and result, if applicable: none measured. A pipe end's Linux buffer follows its quota (4 KiB for `CreatePipe`'s default, as Windows' quota), which costs more wake-ups than Linux's 64 KiB default for bulk child output; no throughput claim is made (Task 44).
Remaining limitations / external blockers / follow-up owners: blocker for step 1's last item: a native run of the fixed `m9_uring_pipe` (4,096-byte quotas, the D283 checks), which needs the user's authorization for a third native run of this step; until then the D266 pipe traffic passes under minwine only and its case names no `windows-evidence`. Recorded differences (D282, D283): message-type, duplex and type-2 anonymous instances are refused (Windows accepts them); a zero-quota pipe still buffers one Linux page; a zero-length asynchronous pipe read completes at once (Windows pends it); an inherited pipe end gets a new `FileInternalInformation` id in the child; `GetNamedPipeHandleStateW` stays unexported (its ledger row is POST); a blocked synchronous pipe read cannot be cancelled (D258), and a thread blocked in one still counts as active on a completion port (D270); `FlushFileBuffers` on a write end polls until the reader drained it. Follow-up owners: named pipes, message mode and duplex instances (Task 15 step 2), cross-process byte-range locks (step 3), cross-process share modes and delete-on-close (step 4), CRT `_pipe` and spawn (Task 42), console and redirected standard handles as pipe objects (Task 40), the other `NtFsControlFile` codes (Task 17), row promotion (Task 47). The validation matrix's Task 15 row names `m9_pipes` (message framing): that is step 2's fixture.
Finished UTC and final revision or working-tree diff hash: 2026-11-13T12:30Z; master at 75fbe9f plus the commit that adds this record. Step 1 status: [PROGRESS], waiting only on the native run of `m9_uring_pipe`; Task 15 stays [PROGRESS] (steps 2 to 4 and completion items 2 and 3 open; item 1 is ticked above).

Step 1 closure (2026-11-13, after 3e27eee): the blocker named above is cleared. Native run `43429121956` (windows-2025, Windows Server 2025 build 10.0.26100.33674, revision 3e27eee, authorised by the user as the third run of step 1) prints `m9 uring pipe: pass`, exit 0, with `pending`, `cancel`, `eof`, `broken`, `large`, `apc` and `port` ok and one observe line (`stress-reads-pended-of-10000 10000`). Evidence `docs/m9-evidence/task15-s1-r3-windows/`, named by `tests/conformance/m9_uring_pipe/case.txt`. Step 1's items 2 and 6 now carry native evidence too. Step 1 is closed. Task 15 stays `[PROGRESS]`: its items 2 (named-pipe modes, step 2) and 3 (cross-process sharing, locking and crash cleanup, steps 3 and 4) are open.

Execution record (step 2 of 4: named pipes, message mode, connect and disconnect, the client calls, and the zero-length asynchronous pipe read)
Owner / agent / session: agent session (implementation owner brief for step 2), 2026-11-13.
Claimed UTC: 2026-11-13T13:29Z (Task 15 stays [PROGRESS]; Tasks 10, 11, 13, 14 [DONE]; step 1 closed).
Starting branch, HEAD and worktree changes: master at be6a57e, clean.
Dependency evidence checked: step 1 (D282, D283, native runs 43416024254, 43420856967, 43429121956); D257, D258 (the reactor, cancellation, last close); D260, D261, D263, D264 (asynchronous file objects; D264's zero-length rule is the one step 2 amends for pipes); D255; D271, D274, D275, D276 (transfer); D223, D273 (namespace reach); D278, D280, D281; D89, D92, D93, D95.
Plan (step 2): (1) this claim and an observation-only native probe, `tests/guest-progs/m9_npipe_probe.c` (the zero-length read's timing and outcomes; named-pipe names, instances, connect, disconnect, message mode, the client calls and their error codes), native run r1; (2) D284 from r1, before implementation code; (3) `sys` socket wrappers; (4) the zero-length pipe read in the reactor; (5) named pipe instances, connect, disconnect and message mode in the NT layer; (6) ntdll and kernelbase exports; (7) fixture `m9_pipes` and its case; (8) native run r2 of the fixtures. At most two native runs (the user's authorisation for this step).
Probe run r1: run `43435019002` of the manual workflow `m9-inherit-windows` (`programs=m9_npipe_probe`), built from 6d32120 (the claim commit), on `windows-2025` (Windows Server 2025 Datacenter 24H2, build 10.0.26100.33674, runner image `win25-vs2026 20261103.298.1`); `m9_npipe_probe.exe` sha256 25aeadb2460a0ab0ead3c3fa8ac9bc1fe75c4232816fb2677d85f5a74da641d1, exit 0, "m9 npipe probe: done". Evidence `docs/m9-evidence/task15-s2-r1-windows/`. It answers the zero-length read's duration (an empty asynchronous pipe's zero-length read is still pending at 200 ms, 1 s, 5 s and 15 s), so no further probe run is used; the second and last native run of this step is the fixture run r2.
Decision entries: recorded as D284 (`docs/decisions/D284-m9-task-15-step-2-named-pipes-message-mode-and-the-zero-length-pipe-read.md`), from r1 and before any implementation code; it amends D223, D257, D264, D273, D282 and D283 by header only. Index regenerated, `decisions --check` 0 (284 entries).
Scope-ledger rows: rules (`docs/m9-scope-rules.tsv`) unchanged; ledger regenerated with `docs/m9-ledger.awk` from `cargo xtask api-status --list '*'` (errors 0; `target/m9/task-15/ledger-s2.diff`): `CreateNamedPipeW`, `ConnectNamedPipe`, `DisconnectNamedPipe`, `WaitNamedPipeW/A`, `CallNamedPipeW/A`, `TransactNamedPipe` (kernel32 and the namedpipe API sets, T15) go from `missing` to `partial`; `CreateNamedPipeA` (legacy API set) and `GetNamedPipeHandleStateW` keep their POST rows and become `partial`. Targets in `api/scope.txt` unchanged (`M9-bounded`; promotion is Task 47's).
Changed files / exported APIs: commits 6d32120 (claim, `tests/guest-progs/m9_npipe_probe.c`, case `m9_npipe_probe`, native-windows only), 03719ea (`docs/m9-evidence/task15-s2-r1-windows/`), 3111fce (D284 and the header amendments of D223, D257, D264, D273, D282, D283), 3f5e636 (implementation: `crates/sys/src/socket.rs` (new; the only new `unsafe` is one `dup3`, with its `SAFETY` comment); `crates/nt-types` statuses `INSTANCE_NOT_AVAILABLE`, `INVALID_PIPE_STATE`, `PIPE_BUSY`, `ILLEGAL_FUNCTION`, `PIPE_DISCONNECTED`, `PIPE_CONNECTED`, `PIPE_LISTENING`, `IO_TIMEOUT` and `file::pipe` FSCTL codes; `crates/rtl/src/error.rs` their Win32 errors; `crates/nt-layer` new `named.rs`, `pipes.rs` (named hooks, `read_now`, `ready`, `PollOp`/`poll_op`/`poll_ready`), `pending.rs` `Operation::Listen` and `IoResult`, `files.rs` `prepare_listen` and `ReadResult::Partial`, `lib.rs` (dispatch of `FSCTL_PIPE_LISTEN`/`_WAIT`, `Blocking::PipeWait`, the absolute pipe-name open, the close hook), `handles.rs` (`PipeState::named`, `writes`, `HandleTable::has_room`), `vfs.rs` (`pipe_root`, `set_pipe_root`), `inherit.rs` (named client ends in kind 12); `crates/runtime/src/io.rs` readiness requests; `crates/runtime/src/children.rs` kind 12 flags; kernelbase `pipe.rs` `CreateNamedPipeW/A`, `ConnectNamedPipe`, `DisconnectNamedPipe`, `WaitNamedPipeW/A`, `TransactNamedPipe`, `CallNamedPipeW/A`, `GetNamedPipeHandleStateW` and `file.rs` (`ReadFile`'s warning statuses), with kernel32 forwarders; `docs/abi.md`; tests `sys::socket`, `nt_layer::tests::m9_named_pipes`, `runtime::io::tests` (two), `runtime::children::tests` (named record)), 68048fe (fixture `tests/guest-progs/m9_pipes.c` and case `m9_pipes`, `crates/nt-layer/tests/named_prefix.rs`, `api/status.txt`, `api/STATUS.md` (by `--write`), `docs/m9-api-scope.tsv` (generated)), and the commit that adds this record and `docs/m9-evidence/task15-s2-r2-windows/`.
Codegraph: `codegraph_context` for the pipe object, the reactor and the zero-length path; `codegraph_impact` before editing shared functions: `start_job` (`command`, `run`, `Loop`), `PipeState::reads` (`pipes::read`, `write`, `flush`, `fails_at_once`, `read_available`, `local_information`, `fs_control`); `codegraph_callers` of `fs_control`: none indexed (the module-path call `pipes::fs_control` from `NtLayer::dispatch` is not resolved; found with `grep -n`). The project's `codegraph_explore` budget was not used; the edited functions were read with Read at the lines edited (`pipes.rs`, `files.rs`, `pending.rs`, `io.rs`, `lib.rs`, `handles.rs`, `vfs.rs`, `inherit.rs`, `children.rs`, kernelbase `pipe.rs`, `file.rs`). Gaps: codegraph does not resolve module-path calls from `NtLayer::dispatch` (`files::prepare_data`, `pipes::fs_control`, `pipes::create`), field calls (`self.pending.*`, `b.handles.*`, `b.executor`) or `gateway.with_nt_layer` closures; those sites were found with `grep -n` (`Operation::Read`/`Write` matches across crates, `Inherited::Pipe`, `ReadResult`, `cancel_file`) and the compiler's exhaustiveness errors.
Commands, exit codes and log paths (`target/m9/task-15/logs/`, local): `cargo fmt --all -- --check` 0; guest `cargo fmt --check` 1, only the pre-existing `guest-common/src/platform.rs` diff; `timeout 900 cargo clippy -p sys -p nt-types -p nt-abi -p nt-layer -p runtime -p gateway -p cli -p rtl --all-targets -- -D warnings` 0; guest clippy (`-p kernelbase -p kernel32 -p ntdll`, host target, `-D warnings`) 0; `timeout 1800 cargo test -p sys -p nt-types -p nt-abi -p nt-layer -p runtime -p gateway -p cli -p rtl` 0, 739 passed (`s2-test-all-2.log`); five runs each of `runtime --test bootstrap`, `nt-layer --test family`, `nt-layer --test named_prefix`, `nt-layer --lib m9_named_pipes`, `runtime --lib io::tests`: all 0 (`s2-repeat-*.log`); a mutation that breaks the stress role's descriptor check fails `named_prefix` (the role runs); `check-lints`, `check-nt-layer-deps`, `check-platform-deps`, `check-guest-unsafe`, `check-guest-binaries` 0; `decisions --index` 0, `--check` 0 (284 entries); `api-status --write` 0, `--check` 0, `--strict` 0; `apiset-table --check` 0; `guest-dlls --release` 0, `guest-dlls` 0, `guest-progs` 0; `m9-check --profile no-display m9_pipes` 0 (pass); `cargo xtask conformance m9_pipes m9_npipe_probe k32_basics k32_more k32_pool k32_threads m9_createprocess m9_inherit_native m9_iocp m9_timer m9_wait_races ntdll_m4 ntdll_sync m9_uring m9_uring_held m9_uring_disabled m9_childpipe m9_uring_pipe m9_pipe_probe` 0, 19 ok (`s2-conformance.log`); `conformance --repeat 5 m9_pipes m9_childpipe m9_uring_pipe` 0 (5,000 connect/transact/disconnect rounds in the fixture; no `minwine` process left, `ps`); the probe `m9_npipe_probe` under minwine against the native r1 output: every line agrees except `msg-large-write-pending-at-300` (the quota difference below), timings, and stale `RtlGetLastNtStatus` values after successful calls. Not run: `cargo xtask ci` as a whole, the full conformance suite, a fuzz campaign of `nt_decode`.
Windows / compositor / hardware evidence and exact versions: two native runs, both of the manual workflow `m9-inherit-windows` on `windows-2025` (Windows Server 2025 Datacenter 24H2, build 10.0.26100.33674, runner image `win25-vs2026 20261103.298.1`). r1, run `43435019002`, built from 6d32120, `m9_npipe_probe.exe` sha256 25aeadb2460a0ab0ead3c3fa8ac9bc1fe75c4232816fb2677d85f5a74da641d1, exit 0, evidence `docs/m9-evidence/task15-s2-r1-windows/`, settled D284. r2, run `43471229618`, built from 68048fe, `m9_pipes.exe` sha256 e1732741111f4e74d5d741b8651814368ece57f23bbe98413e08b58e815c373c, `m9 pipes: pass`, exit 0, observe lines `server-close-data 3` and `server-close-end -109` (D284's default for a server that closes a connected instance; minwine prints the same), evidence `docs/m9-evidence/task15-s2-r2-windows/`. Host Linux 7.3.4-1-cachyos, llvm-mingw 20261006. Wine (an oracle, not evidence) differs from Windows in 12 of the fixture's checks, so the case has no goldens.
Benchmark baseline and result, if applicable: none measured.
Remaining limitations / external blockers / follow-up owners: recorded differences (D284): a write larger than the free quota completes into the socket buffer instead of pending (observed pending natively for a 10,000-byte message on a 4,096-byte pipe); a message is at most the sender's socket buffer (`net.core.wmem_max`), larger is `ERROR_INVALID_PARAMETER`; the rest of a partly read message stays with its file object (a transferred end does not carry it, and such an end is refused); a transferred named client end reads a disconnect as a close (109); a named server end does not transfer; `WaitNamedPipeW` polls every 2 ms; the creation mutex retries for at most 1 s under the NT-layer lock; `FlushFileBuffers` of a named end returns at once; `WriteQuotaAvailable` of a named end is its quota; `GetNamedPipeHandleStateW`'s user name is empty; remote pipe names are `ERROR_BAD_NETPATH`; `FSCTL_PIPE_TRANSCEIVE` is not implemented (kernelbase transacts with a write and a read); anonymous message and duplex instances stay refused (D283); a nonzero overlapped read of a pipe with data queued still goes through the ring (pending, D257) where Windows may complete it at once. Follow-up owners: cross-process byte-range locks (Task 15 step 3), cross-process share modes and delete-on-close (step 4), CRT `_pipe` and spawn (Task 42), console handles as pipe objects (Task 40), the other `NtFsControlFile` codes (Task 17), row promotion (Task 47).
Finished UTC and final revision or working-tree diff hash: 2026-11-13T17:19Z; master at 68048fe plus the commit that adds this record. Step 2 status: closed on native evidence; completion item 2 is ticked above. Task 15 stays [PROGRESS]: item 3 (cross-process sharing, locking and crash cleanup, steps 3 and 4) is open.

Execution record (fix, before step 3: the pipe write path; not a new step and not a new task)
Owner / agent / session: agent session (implementation owner brief for the pipe write-path fix), 2026-11-13.
Claimed UTC: 2026-11-13T18:05Z (Task 15 stays [PROGRESS]; steps 1 and 2 closed).
Starting branch, HEAD and worktree changes: master at b18a1ec, clean.
What this fix closes: two differences step 2 recorded in D284: (A) a write larger than the pipe's free quota completes into the socket buffer instead of pending until the reader has read enough (observed pending natively for a 10,000-byte message on a 4,096-byte pipe, `msg-large-write-pending-at-300 1`); (B) a message is at most the sender's socket buffer (`net.core.wmem_max`) and a larger one fails `STATUS_INVALID_PARAMETER`, where Windows takes any size.
Plan: (1) this claim and an observation-only native probe, `tests/guest-progs/m9_pipe_quota_probe.c` (case `m9_pipe_quota_probe`, native-windows only), native run r1; (2) D285 from r1, before any implementation code (amends D284 by header); (3) the quota accounting and the pending write in the NT layer, `sys` and the reactor; (4) message fragments with a continuation header and a per-end send lock; (5) tests (`VecMemory` units, real-process tests, a 1,000-round stress); (6) `m9_pipes` cases and the before/after benchmark; (7) native run r2 of the fixtures. At most two native runs (the brief's authorisation for this fix).
Probe run r1: run `43478367267` of the manual workflow `m9-inherit-windows` (`programs=m9_pipe_quota_probe`), built from 0a302c8 (the claim commit), on `windows-2025` (Windows Server 2025 Datacenter 24H2, build 10.0.26100.33674, runner image `win25-vs2026 20261103.298.1`); `m9_pipe_quota_probe.exe` sha256 396a95489aa25fbd36daf5768c02b00003c80d9e897488d7ab76939369db974e; `exit=timeout (killed after 300 s)` after 25 lines. Cause, a probe defect: it queried `FilePipeLocalInformation` on a synchronous write end while another thread's write on that end was blocked; Windows serializes every request of a synchronous file object, so the query waited behind the write and the reader never read (minwine does not serialize queries, so the local run under minwine did not show it). The 25 lines settle three rules (a write that fits completes at once, a larger write pends, every byte of a pending write is visible to the reader at once). The probe is fixed (no query of a synchronous end while its write runs; no second write on a synchronous end behind a running one) and runs again with the fixtures in r2, the second and last native run of this fix: the rules D285 marks "default" are checked by it, not by a third run. Evidence `docs/m9-evidence/task15-fix-r1-windows/`.
Decision entries: recorded as D285 (`docs/decisions/D285-m9-task-15-fix-the-pipe-quota-a-pending-write-and-message-fragments-amends-d284.md`), from r1 and the step 1 and step 2 runs, before any implementation code; it amends D284 by header only. Index regenerated, `decisions --check` 0 (285 entries).
Benchmark baseline (before any code change, revision 0a302c8 plus the two new workloads, `cargo xtask bench --engines minwine --samples 30 pipe-ping-pong pipe-stream event-ping-pong`, 5 warmups; `target/m9/task-15/fix/bench-before.log`, `bench-before-summary.tsv`): `pipe-ping-pong` 4696.670 ns/op (IQR 221.071), `pipe-stream` 1160.095 ns/op (IQR 19.672), `event-ping-pong` 833.070 ns/op (IQR 21.780). The two pipe workloads are new common workloads (`tests/bench/manifest.txt`, `bench_pipe.c`, `bench_pipe_stream.c`).
Further decisions: D286 (`docs/decisions/D286-m9-task-15-fix-the-message-sender-word-and-the-flow-block-layout-amends-d285.md`, recorded while writing the code: every message write takes a shared sender word, not an OFD lock byte for long messages only, which left a hole; the flow block is 128 bytes per slot in a 48 KiB `lock` file; every named read completes on readiness so its bytes are counted; amends D285 and D284 by header) and D287 (`docs/decisions/D287-m9-task-15-fix-native-evidence-of-run-r2-the-quota-rules-confirmed-and-two-recorded-differences.md`, from r2: every D285 default confirmed for named pipes; two recorded differences; amends D285 by header). Index regenerated, `decisions --check` 0 (287 entries). Scope rules and ledger unchanged (no export added or removed; `api-status --write` changed nothing).
Changed files / exported APIs: no new export or syscall. `crates/sys/src/uring.rs` (`Op::FutexWait`, `OP_FUTEX_WAIT` probed as optional, `Ring::has_futex_wait`, `PushError::Unsupported`; the shared mapping is held like a buffer until the completion; no new `unsafe` block, the existing push block's `SAFETY` comment covers the mapping), `crates/sys/src/socket.rs` (`send_parts`, `recv_split`, `record_head`, `writable`, every pipe socket's send buffer at `wmem_max`), `crates/nt-layer/src/named.rs` (the flow block `Flow`, `Rest`, the record tags and fragments, `pull`, `read_now`/`read_inner`/`zero_length`, `PipeWrite`, `WriteStep`, `write_step`, `write_cancel`, `write`, `flush`, `write_quota_available`, the sender word, the flow identity of a transfer), `pipes.rs` (`write_op`, `write_step`, `write_cancel`, `ready(f, length)`, every named read on readiness, flush and `WriteQuotaAvailable` of named ends), `files.rs`, `inherit.rs` (kind 12 flow identity), `crates/runtime/src/io.rs` (stepped named pipe writes: per-file order, `At::Parked`, timers, the futex wait with a 50 ms recheck, cancel of a parked write), `crates/runtime/src/children.rs` (kind 12 flags bit 5), `docs/abi.md`; tests `nt_layer::tests::m9_pipe_quota` (10), `nt-layer/tests/named_prefix.rs` (a producer process that waits for a slow reader and a message above the host's socket buffer), `runtime::io::tests::a_named_pipe_write_larger_than_the_quota_pends_until_the_reader_drains_it` (with 1,000 rounds of 10,000-byte writes over a 4,096-byte quota, every byte checked, no descriptor left), `runtime::children::tests::a_named_client_end_record_carries_its_flow_block`, `sys::socket` and `sys::uring` tests; fixture `tests/guest-progs/m9_pipes.c` (family `quota`) and its case; probe `m9_pipe_quota_probe`. Commits: 0a302c8 (claim, probe), 27dd1c5 (D285, r1 evidence, probe fix, benchmarks), 42a6b1f (D286), e56c961 (implementation and tests), 652df05 (fast path), aac3713 (fixture), 3743d77 (D287, r2 evidence, socket buffers), and the commit that adds this record.
Codegraph: `codegraph_context` for the pipe write path; `codegraph_impact` before editing shared functions: `read_now` (`named::read`, `pipes::read_now`, `pipes::read`, `poll_ready`), `queued` (`named::fails_at_once`, `named::peek`, `pipes::read_available`), `start_job` (`Loop::command`), `PipeDir` (create, open_client, prepare_wait, relisten, disconnect, settle, end_status, release, instances, `WaitOp::run`). Gaps: codegraph does not resolve the module-path calls from `NtLayer::dispatch` and `files.rs` (`pipes::write`, `pipes::flush`, `pipes::ready`, `pipes::poll_op`), the field calls (`self.ring.push`, `b.executor`), or `gateway.with_nt_layer` closures; those sites were found with `grep -n` (`pipes::`, `named::`, `Inherited::Pipe`, `PushError::`) and the compiler's exhaustiveness errors. The `codegraph_explore` budget was not used; edited functions were read at the lines edited.
Commands, exit codes and log paths (`target/m9/task-15/fix/`, local): `cargo fmt --all -- --check` 0 (`fmt.log`); `timeout 900 cargo clippy -p sys -p nt-types -p nt-abi -p nt-layer -p runtime -p gateway -p cli -p rtl --all-targets -- -D warnings` 0 (`clippy.log`); `timeout 1800 cargo test -p sys -p nt-layer -p runtime -p gateway -p cli -p rtl` 0, 709 passed (`test-final.log`); five runs each of `runtime --test bootstrap`, `nt-layer --test family`, `nt-layer --test named_prefix`, `nt-layer --lib m9_`, `runtime --lib io::tests`: all 0 (`final-repeat-*.log`); `check-lints`, `check-nt-layer-deps`, `check-platform-deps`, `check-guest-unsafe`, `check-guest-binaries` 0; `decisions --index` 0, `--check` 0; `api-status --write` 0, `--check` 0, `--strict` 0; `guest-dlls --release` 0, `guest-progs` 0; `m9-check --profile no-display m9_pipes m9_childpipe m9_uring_pipe` 0 (all pass); `cargo xtask conformance k32_basics k32_more k32_pool k32_threads m9_createprocess m9_inherit_native m9_iocp m9_timer m9_wait_races ntdll_m4 ntdll_sync m9_uring m9_uring_held m9_uring_disabled m9_childpipe m9_uring_pipe m9_pipes m9_pipe_probe m9_npipe_probe m9_pipe_quota_probe` 0, 20 ok; `conformance --repeat 5 m9_pipes m9_childpipe m9_uring_pipe` 0. A pre-existing flake: `sys` unit tests fail about once in 15 runs (`pipe::tests::the_end_of_file_and_a_write_with_no_reader`, `socket::tests::records_keep_boundaries_*`, `EAGAIN`/end-of-file races between parallel tests); reproduced on b18a1ec's `crates/sys` (1 of 15), not caused by this fix, not fixed here. Not run: `cargo xtask ci` as a whole, the full conformance suite, a fuzz campaign.
Windows / compositor / hardware evidence and exact versions: two native runs of `m9-inherit-windows` on `windows-2025` (Windows Server 2025 Datacenter 24H2, build 10.0.26100.33674, runner image `win25-vs2026 20261103.298.1`). r1 above. r2: run `43516296062`, built from aac3713, `m9_pipes.exe` sha256 6facfb26ffcbb621a51352347c451fd50a3d7957b467f8731bd1c36f5b3d6704 `m9 pipes: pass` exit 0 (`quota: ok`; observe `quota-byte-done-after 6144`, `quota-byte-reader-close 109 n=0`, `quota-msg-done-after 6144`, `quota-msg-reader-close 109 n=0`), `m9_pipe_quota_probe.exe` sha256 2c99c5bb9084e560b1c22d2ef8fd3a4f66b406d5f5ac41bf54b1e61586851bd5 exit 0, 976 lines, "m9 pipe quota probe: done"; evidence `docs/m9-evidence/task15-fix-r2-windows/`, named by `tests/conformance/m9_pipes/case.txt`. The probe under minwine (`probe-minwine-after2.txt`, `probe-diff2.txt`) agrees with r2 on every named-pipe line except the two differences of D287 (an overlapped write that fits pends briefly instead of completing before the call returns; a cancel leaves the bytes the write had sent), timings and stale `RtlGetLastNtStatus` values; anonymous pipes keep D282/D283's recorded differences. Host Linux 7.3.4-1-cachyos, llvm-mingw 20261006.
Benchmark result (after, the final code, same command; `bench-after-final.log`, `bench-after-final-summary.tsv`): `pipe-ping-pong` 4861.135 ns/op (IQR 301.729; before 4696.670, +3.5%, inside the IQR of both), `pipe-stream` 1191.553 ns/op (IQR 25.000; before 1160.095, +2.7%: the writer now waits for the reader at the 65,536-byte quota, as on Windows), `event-ping-pong` 837.263 (before 833.070, the control). The first version measured 5130.220 and 1222.424 (`bench-after.log`); 652df05 removed a second check, the waiter registration of a write that fits, a `seq` bump per read without waiters and an allocation per send.
Remaining limitations / follow-up owners: recorded differences (D287): an overlapped named write that fits returns pending and completes on the reactor microseconds later (Windows completes it before the call returns); a cancelled write's sent bytes stay readable (Windows drops the unread part); a write that fits a quota larger than the host's socket buffer waits for the socket's room; anonymous pipes keep D282/D283's (a Linux pipe's capacity). D284's other recorded differences stand except those D285/D286 close (`WriteQuotaAvailable` and `FlushFileBuffers` of a named end, a transferred client's disconnect, a named read with data queued completing at once). Follow-up owners: cross-process byte-range locks (Task 15 step 3), cross-process share modes and delete-on-close (step 4).
Finished UTC and final revision or working-tree diff hash: 2026-11-13T22:31Z; master at 3743d77 plus the commit that adds this record. Fix status: both differences closed for named pipes on native evidence (D285, D286, D287). Task 15 stays [PROGRESS]: item 3 (steps 3 and 4) is open.

Execution record (step 3 of 4: cross-process byte-range locks)
Owner / agent / session: agent session (implementation owner brief for step 3), 2026-11-13.
Claimed UTC: 2026-11-13T22:58Z (Task 15 stays [PROGRESS]; steps 1 and 2 and the pipe write-path fix closed).
Starting branch, HEAD and worktree changes: master at 027b673; the user's housekeeping commit 6b6b9c0 (`claude.md`, `.codegraph/.gitignore`) first, then clean.
Dependency evidence checked: D97 (in-process sharing and byte-range locks; its open limitation "neither sharing nor the existing byte-range locks coordinate independent invocations" is the one this step may narrow, for byte-range locks only); D95 (range-lock state under its own short mutex, I/O outside the NT-layer mutex, last-handle release by live handles); D223, D273 (independent roots are separate NT namespaces; file-sharing and byte-range state are wider and coordinate per prefix); D272 (OFD liveness locks, a private description reopened through `/proc/self/fd`); D255, D257, D258 (requests, the reactor's "no byte-range lock in the process" rule, cancellation, last close); D260, D261, D263, D264; D282 to D287 (the probe-first method); D89, D92, D93.
What this step closes: completion item 3's byte-range-lock half (cross-process locks, alias opens, crash cleanup, duplicate and inherited lock ownership, unlinked and replaced inodes), demonstrated across real processes and independent roots. Share modes and delete-on-close are step 4 and need their own approval; item 3 stays open until both have native evidence.
Plan (step 3): (1) this claim and an observation-only native probe, `tests/guest-progs/m9_lock_probe.c` (case `m9_lock_probe`, native-windows only): exclusive and shared locks between handles, the same handle's overlapping locks, beyond the end, zero length, high offsets, unlock rules, reads and writes into locked ranges, duplicate and inherited handles (child processes), close and process exit, waiting, overlapped and cancelled locks, deleted, replaced and hard-linked files, directories and access; native run r1; (2) decisions from r1 (D288 onward) before any implementation code: the lock state model, the semantics and the independent-root contract, and D97's limitation by header; (3) `sys` wrappers for range OFD locks; (4) the NT layer: a private lock description per locked file object, cross-process checks on reads and writes, lock acquisition and waiting outside the NT-layer mutex; (5) tests (`VecMemory` units, real-process tests with independent runtimes, aliases, `SIGKILL`, a 1,000-round stress) and the before/after benchmark; (6) fixture `m9_locks` and its case; (7) native run r2 of the fixture, after the user's approval. At most two native runs (the user's authorisation: r1 approved now, r2 not yet).
Probe run r1: run `43567497681` of the manual workflow `m9-inherit-windows` (`programs=m9_lock_probe`), built from ae72af8 (the claim commit), on `windows-2025` (Windows Server 2025 Datacenter 24H2, build 10.0.26100.33674, runner image `win25-vs2026 20261103.298.1`); `m9_lock_probe.exe` sha256 b2a165a38858e5a6fc2f7929e6253085666f6051b66caf7d4352a156b0c7da5d, exit 0, 235 observe lines, "m9 lock probe: done". Evidence `docs/m9-evidence/task15-s3-r1-windows/`. A probe defect: each overlapped lock that waits was issued on a helper thread that exited at once, and Windows cancelled the pending lock with its thread (`ov-wait-signalled-at-300ms 1`, then 995 before the holder unlocked; `ov-cancel-call` 1168), so an overlapped waiting lock's grant and its `CancelIoEx` are not settled by r1. Waiting synchronous locks (granted, cancelled by `CancelSynchronousIo`) are.
Decision entries: recorded as D288 (`docs/decisions/D288-m9-task-15-step-3-byte-range-lock-rules-from-native-run-r1.md`, the Windows rules from r1, before any implementation code), D289 (`docs/decisions/D289-m9-task-15-step-3-cross-process-byte-range-locks-through-private-ofd-descriptions.md`, the state model, before any implementation code; amends D97, D95 and D257 by header), D290 (`docs/decisions/D290-m9-task-15-step-3-lock-ranges-past-linux-offsets-are-not-mirrored-amends-d289.md`, recorded while writing the code: D289's collapse of ranges past 2^63 − 1 onto the last Linux byte made two file objects of one process conflict through their own descriptions; amends D289 by header) and D291 (`docs/decisions/D291-m9-task-15-step-3-native-evidence-of-run-r2-zero-length-ranges-and-the-overlapped-waiting-lock-amends-d288.md`, from r2; amends D288 by header). Index regenerated, `decisions --check` 0 (291 entries). Proposed, not recorded: a pending lock request (`NtLockFile` with an event, APC or port; D291 says it needs its own entry), and the step 4 catalog interface D289 sketches (`might_be_locked(dev, ino)` beside open, close and the delete disposition).
Scope-ledger rows: no export added or removed; `api/status.txt` names `conformance:m9_locks` in the `tests=` of `NtLockFile`, `NtUnlockFile`, their `Zw` aliases, `LockFile`, `LockFileEx`, `UnlockFile` and `UnlockFileEx` (status unchanged, `tested`); `api-status --write` changed nothing in `api/STATUS.md`; rules and ledger unchanged (no status changed, so the ledger was not regenerated).
Changed files / exported APIs: no new export, syscall or structure. `crates/sys/src/shm.rs` (`RangeKind`, `RANGE_END`, `ofd_set`, `ofd_conflict`, `reopen_any`; the only new `unsafe` blocks are the two `fcntl` calls, each with its `SAFETY` comment; tests `range_locks_conflict_by_kind_and_release_with_the_description`, `reopen_falls_back_to_the_access_the_file_allows`); `crates/nt-layer/src/locks.rs` (new: the table, the lock description, the mirror, the hint file, `LockOp`, `prepare`, `unlock`, `Locks::check`, `release`; unit tests); `files.rs` (the old in-process `Lock`, `lock`, `check_locks`, `unlock`, `release_locks` removed; reads and writes call `Locks::check`; the reactor path checks other processes at submission); `handles.rs` (`FileObject::ranges`); `lib.rs` (`Blocking::Lock(LockOp)`, `NtLockFile` dispatched as a blocking attempt, `NtUnlockFile` and the last close through `locks`, the file identity cached at open, `byte_range_locks`, `has_lock_hints`); `vfs.rs` (`lock_hints`, `<prefix>/byte-range-locks`); kernelbase `file.rs` (`LockFileEx` writes `InternalHigh` then `Internal`, D288 rule 13); tests `nt_layer::tests::m4::byte_range_locks` (the retry protocol), `byte_range_lock_rules_observed_natively` (new), `crates/nt-layer/tests/locks_prefix.rs` (new: independent processes with their own NT layers on one prefix through C:, Z: and a symbolic link; a waiting lock granted across processes; `SIGKILL` of a holder with no lock and no raised hint left; 1,000 rounds in each of two processes of open, waiting lock, counter increment, unlock and close: the counter reaches 2,000 and no descriptor is left); fixture `tests/guest-progs/m9_locks.c` and case `m9_locks`; probe `m9_lock_probe.c` extended for r2; benchmark workload `file-read-write` (`tests/guest-progs/bench_file_rw.c`, `tests/bench/manifest.txt`, `README.md` there); `README.md` and `docs/status.md` (their "processes do not coordinate byte-range locks" lines). Commits: 6b6b9c0 (the user's housekeeping), ae72af8 (claim, probe), c1afcd8 (r1 evidence), 97ee417 (D288, D289), 6ba7d40 (benchmark workload), 8e90a79 (D290), 4bed83d (implementation and tests), e3700a7 (fixture, probe for r2, status rows, README/status lines), 35e1b7b (D291, r2 evidence), c00e566 (the unlock range fix, D291), and the commit that adds this record and the cases' evidence lines.
Mutation check: with the mirror disabled (`linux()` returning `None`), the three real-process tests of `locks_prefix.rs` fail (the contest, the killed holder, and the 1,000 rounds with lost updates); restored, they pass.
Codegraph: only `codegraph_explore` is exposed in this session (codegraph 1.6.2; `codegraph_search`, `_node`, `_callers`, `_impact` and the rest were not listed, and `codegraph_context`/`codegraph_trace` do not exist in this build), so explore's blast-radius section stood in for `codegraph_impact` before editing shared functions: `FileObject::new` (7 callers: `pipes.rs`, `inherit.rs`, `lib.rs`), `prepare_data` (1: `NtLayer::dispatch`), `drop_handle` (2: `objects.rs`, `lib.rs`), `files::io_status` (13: `files.rs`, `locks.rs`), `create_file` (`dispatch`, `handle`). Gaps: codegraph does not resolve the module-path calls from `NtLayer::dispatch` (`files::lock`, `files::unlock`), the field calls (`b.locks.*`, `self.locks.*`) or `Blocking::Lock`'s construction; those sites were found with `grep -n` (`files::Lock`, `MAX_LOCKS`, `b.locks`, `self.locks`, `check_locks`, `release_locks`, `Blocking::Lock`, `FileObject {`) and the compiler.
Commands, exit codes and log paths (`target/m9/task-15/step3/`, local: `results.txt`, `logs/`): `cargo fmt --all -- --check` 1 on the first pass (two rustfmt layouts in `locks.rs`), 0 after `cargo fmt --all`; `timeout 1500 cargo clippy -p sys -p nt-types -p nt-abi -p nt-layer -p runtime -p gateway -p cli -p rtl --all-targets -- -D warnings` 0; guest clippy (`-p kernelbase -p kernel32 -p ntdll`, host target, `-D warnings`) 0; `timeout 1800 cargo test -p sys -p nt-layer -p runtime -p gateway -p cli -p rtl` 101 on the first pass: the known pre-existing `sys` flake (`pipe::tests::the_end_of_file_and_a_write_with_no_reader`, the fix record's), not this change; 0 on the rerun, 724 passed (`logs/test-all-2.log`); five runs each of `nt-layer --test locks_prefix`, `--test named_prefix`, `--test family`, `runtime --test bootstrap`, `nt-layer --lib m4::`, `sys --lib shm::`: all 0; `check-lints`, `check-nt-layer-deps`, `check-platform-deps`, `check-guest-unsafe`, `check-guest-binaries` 0; `decisions --index` 0, `--check` 0; `api-status --write` 0, `--check` 0, `--strict` 0; `guest-dlls --release` 0, `guest-dlls` 0, `guest-progs` 0; `m9-check --profile no-display m9_locks m9_pipes m9_childpipe m9_uring_pipe` 0 (all pass); `cargo xtask conformance m9_locks m9_lock_probe k32_basics k32_more k32_pool k32_threads m9_createprocess m9_inherit_native m9_iocp m9_timer m9_wait_races ntdll_m4 ntdll_sync m9_uring m9_uring_held m9_uring_disabled m9_childpipe m9_uring_pipe m9_pipes m9_npipe_probe m9_pipe_quota_probe` 0, 21 ok; `conformance --repeat 5 m9_locks` 0 (5 runs, 5,000 counted rounds against a child in each). After the D291 fix (c00e566): `cargo fmt --all -- --check` 0, the clippy command above 0, the test command above 0, five runs of `locks_prefix` 0, `check-lints` 0, `decisions --check` 0, `api-status --check` 0 and `--strict` 0, `m9-check --profile no-display m9_locks` 0, `conformance m9_locks m9_lock_probe k32_basics k32_more ntdll_m4 m9_uring m9_childpipe m9_pipes` 0 (8 ok), `conformance --repeat 5 m9_locks` 0; the probe under minwine prints the same 16 `z2-` lines as r2 (`probe-local/final.txt`). The probe under minwine against native r1 (`probe-local/after-code.txt`, `probe-diff-after.txt`): before the change 58 lines differed; after it, only the recorded differences (no `CreateHardLinkW`/`CreateSymbolicLinkW` export, the overlapped waiting lock, `CancelSynchronousIo`, a rename over an open file: step 4). Not run: `cargo xtask ci` as a whole, the full conformance suite, a fuzz campaign.
Windows / compositor / hardware evidence and exact versions: two native runs of `m9-inherit-windows` on `windows-2025` (Windows Server 2025 Datacenter 24H2, build 10.0.26100.33674, runner image `win25-vs2026 20261103.298.1`), as the user authorised. r1 above. r2: run `43570857835`, built from e3700a7: `m9_locks.exe` sha256 4e4d37b3fa65224388b8a2bacbc931dc28848db2d04b7ea2529281706fe346ec, "m9 locks: pass", exit 0 (families rules, child, files, wait, stress ok; observe `ex-h1-65-10-over-other-zero 33`, `sh-h1-15-0-inside-own-exclusive 0`, `ov-wait-call-returned 1`, `ov-wait-call 997`); `m9_lock_probe.exe` sha256 1a2bff4e2c2771948e0bf74aeeb5e0510034dab35568df3a5b9839513706b28e, exit 0, 251 observe lines; evidence `docs/m9-evidence/task15-s3-r2-windows/`, named by `tests/conformance/m9_locks/case.txt`; settled D291. Host Linux 7.3.4-1-cachyos, llvm-mingw 20261006. No Wine run.
Benchmark baseline and result (`cargo xtask bench --engines minwine --samples 30 pipe-ping-pong pipe-stream event-ping-pong file-open-read-close file-read-write`, 5 warmups; medians, IQR in parentheses; `bench-before.log`, `bench-after.log`, `bench-after-final.log`): before (c1afcd8 with only the new workload's source): `file-read-write` 995.226 ns/op (6.231), `file-open-read-close` 3932.760 (22.812), `pipe-ping-pong` 4928.622 (231.073), `pipe-stream` 1192.126 (19.952), `event-ping-pong` 827.900 (30.101). First after: `file-read-write` 993.639 (3.357), `file-open-read-close` 4090.488 (30.731): one more `fstat` per new file object for its identity, removed by taking it from the open's own stat. Final after (4bed83d): `file-read-write` 999.556 (8.979, +0.4%), `file-open-read-close` 3961.918 (22.080, +0.7%), `pipe-ping-pong` 4967.177 (210.306), `pipe-stream` 1196.045 (30.975), `event-ping-pong` 905.173 (43.168; the untouched control moved +9%, so the noise on this host is of that order). The fast path (the hint word is 0) asks the kernel nothing; a file another process of the prefix has locked costs one `F_OFD_GETLK` per read or write (63 ns on this host, `getlk-microbench.txt`).
Remaining limitations / follow-up owners: recorded differences (D288, D289, D290, D291): an overlapped lock that has to wait blocks the calling thread instead of pending (no pending lock request); an overlapped read into a locked range fails before the call returns instead of pending, then failing; `CancelSynchronousIo` is not exported; a release in another process is seen within 5 ms; zero-length locks and lock ranges at or past 2^63 − 1 are not coordinated across processes; a file the user cannot open read-write mirrors locks at a single kind; the check and the transfer are two steps; processes of another prefix and native Linux programs are seen only through the query, not the fast path, and their reads and writes are not checked. Follow-up owners: cross-process share modes and delete-on-close, and the rename over an open file (Task 15 step 4, its own approval and native-run budget); a pending lock request (its own decision).
Finished UTC and final revision or working-tree diff hash: 2026-11-14T07:32Z; master at c00e566 plus the commit that adds this record.
Step 3 status: closed on native evidence (r2: the fixture passes natively and under minwine; the cross-process contract is shown by real independent processes in `locks_prefix.rs` and by the fixture's child family on both). Task 15 item 3 stays open: its share-mode and delete-on-close half is step 4, not started (it needs the user's approval). Task 15 stays [PROGRESS].

Execution record (step 4 of 4: cross-process share modes, delete-on-close and rename over an open file)
Owner / agent / session: agent session (implementation owner brief for step 4), 2026-11-14.
Claimed UTC: 2026-11-14T08:01Z (the user approved step 4 on 2026-11-14 with its own budget of two native runs, one at a time, each asked for before it is dispatched; step 3 closed).
Starting branch, HEAD and worktree changes: master at 9237c66 (the user's `claude.md` commit), clean.
Dependency evidence checked: step 3 (D288 to D291: the owner is (file object, process); a deleted file keeps its locks; `rep-move 5`, a rename over a locked open file refused; D289's proposed catalog interface, `might_be_locked(dev, ino)` beside open, close and the delete disposition); D97 (in-process sharing over live file objects by inode across aliases, attribute-only opens excluded, a denied overwrite leaves the contents, `NtDeleteFile` and replacement rename check sharing; its limitation for sharing is what this step may narrow); D223, D273 (sharing metadata coordinates per prefix, wider than a family); D272 (shared memory with OFD-lock liveness); D284, D286 (the named-pipe slot table and flow block as models of prefix-wide shared state); D95, D255, D258; D89, D92, D93.
What this step closes: completion item 3's other half (share modes, delete-on-close, the delete disposition and rename across processes, with crash cleanup, demonstrated across real processes and independent roots). With step 3's native evidence, item 3 can then be ticked.
Plan (step 4): (1) this claim and an observation-only native probe, `tests/guest-progs/m9_share_probe.c` (case `m9_share_probe`, native-windows only): share-mode conflicts between processes and within one, attribute-only and delete-access opens, an inherited handle that outlives the parent's, a holder that exits or is terminated; delete-on-close and the delete disposition (classic and POSIX) with another process holding the file, a delete-pending file's new opens, a holder terminated with a delete pending; `DeleteFileW` and rename (with and without `MOVEFILE_REPLACE_EXISTING`, and POSIX rename) of and over files another process holds; hard-link aliases; native run r1, after the user's approval of it; (2) decisions from r1 before any implementation code: the prefix-wide share catalog keyed by (device, inode) (D289's sketch), its liveness and crash cleanup, last-handle delete across processes, unlinked and replaced inodes, the independent-root contract, D97's limitation by header; (3) `sys` and NT-layer code, shared state outside the NT-layer mutex where it can block; (4) tests (`VecMemory` units, real-process tests with independent runtimes, aliases, `SIGKILL`, a 1,000-round stress) and the before/after benchmark of the open path; (5) fixture `m9_share` and its case; (6) native run r2 of the fixture, after the user's approval of it.
Probe run r1 (approved by the user on 2026-11-14): run `43574101400` of the manual workflow `m9-inherit-windows` (`programs=m9_share_probe`), built from 72f6a31 (the claim commit), on `windows-2025` (Windows Server 2025 Datacenter 24H2, build 10.0.26100.33674, runner image `win25-vs2026 20261103.298.1`); `m9_share_probe.exe` sha256 fa5c343bc0452886cd2212503cd86f99dff8ccf9ca141668b08aa249b9c81588, exit 0, 156 observe lines, "m9 share probe: done". Evidence `docs/m9-evidence/task15-s4-r1-windows/`. A limit of the probe: its `exists` lines say only whether `GetFileAttributesW` succeeded, which it does not for a file with a delete pending either; the new-open lines (`5 st=0xc0000056`, `STATUS_DELETE_PENDING`) tell a pending delete from a name that is gone, and the fixture checks the name after the last close with `CREATE_NEW`.
Decision entries (before any implementation code): recorded as D292 (`docs/decisions/D292-m9-task-15-step-4-share-delete-and-rename-rules-from-native-run-r1.md`, the Windows rules from r1) and D293 (`docs/decisions/D293-m9-task-15-step-4-the-prefix-share-catalog-delete-pending-and-crash-cleanup.md`, the prefix share catalog; amends D97 and D289 by header). D293 marks four points "Confirm (user)": the capacities (1,024 processes, 16,384 files, 65,536 open file objects, 1,024 pending deletes, 1,023-byte paths per prefix), the catalog lock taken under the NT-layer lock, and an open that is not recorded (logged) when a table is full. Index regenerated, `decisions --check` 0 (293 entries).

Further decisions: D294 (`docs/decisions/D294-m9-task-15-step-4-the-users-decisions-on-the-share-catalog-choices-amends-d293.md`, the user's decisions of 2026-11-14 on D293's four "Confirm (user)" points: the capacities as proposed; the catalog lock under the NT-layer lock; a full table fails the open with `STATUS_INSUFFICIENT_RESOURCES`; a catalog that cannot be made or mapped fails every open of a file of the drives, with `STATUS_DEVICE_NOT_READY`, the status D294 chose and leaves to the user to confirm) and D295 (`docs/decisions/D295-m9-task-15-step-4-how-the-share-catalog-is-built-amends-d293.md`, recorded before the code: the layout, joining at the first open, name slots taken at a delete-on-close open or a disposition and following renames, a pending delete of a dead process carried out by the lookup that meets it, path queries of a pending file failing `STATUS_DELETE_PENDING`, lazy liveness queries, the rebuild after `EOWNERDEAD`, records removed at `NtTerminateProcess`, the child's record of an inherited file object, `HandleTable::check_sharing` removed, the recorded difference of a created file left by a full table). D293 amended by header (D294, D295). Index regenerated, `decisions --check` 0 (295 entries). Proposed, not recorded: none. The user confirmed D294 point 4's status, `STATUS_DEVICE_NOT_READY`, on 2026-11-14: recorded as D296 (`docs/decisions/D296-m9-task-15-step-4-the-user-confirms-status-device-not-ready-amends-d294.md`; amends D294 by header; index 296 entries, `--check` 0).
Scope-ledger rows: no export, syscall or structure added or removed; `api/status.txt` unchanged; `api-status --write` changed nothing; ledger not regenerated (no status changed).
Changed files / exported APIs: `crates/nt-layer/src/share.rs` (new: the catalog, `Catalog::{attach, open, import, check_name, replace_check, leave, census}`, `Rec::{close, pending, dispose, renamed}`, `host_path`, unit tests of the layout, rule 1 and the hash); `lib.rs` (`NtLayer::catalog`, `share_census`, `create_file` and `delete_file` through the catalog, the last close's `Rec::close`, `NtTerminateProcess` of the own process leaves the catalog); `files.rs` (`deletable`, `dispose` through the record, `rename` with the rule 12 check, the POSIX rename flag and the name that follows, `DeletePending` from the catalog, `path_attributes` refuses a pending file); `handles.rs` (`FileObject::share`; `check_sharing` and the drop unlink removed); `vfs.rs` (`share_catalog`); `inherit.rs` (the child's record); `crates/nt-types/src/status.rs` (`DEVICE_NOT_READY`, tests for it and `INSUFFICIENT_RESOURCES`); `crates/rtl/src/error.rs` (0xC00000A3 to 21; tests); no new `unsafe`, no `sys` change (the D272 robust mutex, `reopen` and the OFD-lock wrappers were enough), no new dependency; tests `nt_layer::tests::m9_share` (new, 9 tests: two NT layers on one private prefix: rule 1 both ways within and between them, attribute-only opens, a refused overwrite's rollback, a narrowed duplicate, close; hard link, symbolic link and Z: aliases; delete-on-close until the last open in either; the classic disposition set, reset by the other, left pending by the setter's close; `NtDeleteFile`; POSIX delete; rename rules 11 to 13 and the name that follows; process exit; wrong access, bad, stale and wrong-type handles, a short buffer, a huge name length; the unusable and other-layout catalog, the null device unaffected; a path past 1,023 bytes and all 1,024 name slots taken), `tests::m4` (`deleting_files_and_directories` to rule 8, `sharing_is_symmetric_survives_duplicates_and_precedes_truncation` to rule 12), `crates/nt-layer/tests/share_prefix.rs` (new: real independent processes on one prefix: Z:, hard-link and symbolic-link contest, a delete-on-close file another process holds, a `SIGKILL`ed holder of an unshared file, of a lone delete-on-close file and of a pending disposition on a file this process holds, 1,000 rounds in each of two processes of an exclusive open, a counter increment and a delete-on-close file: the counter reaches 2,000, no record, no file and no descriptor left), `tests/locks_prefix.rs` (its rounds role joins the catalog before counting descriptors); fixture `tests/guest-progs/m9_share.c` and case `m9_share` (profiles no-display and native-windows: every case of the probe with the value r1 observed, the name free after the last close, the stress family; the directory rename is an observe line); `README.md`, `docs/status.md` (their "processes do not coordinate sharing" lines). Commits: d67665d (D295), 8fc55ce (implementation and tests), and the commit that adds the fixture and this record.
Mutation checks: with the share check skipped, the three real-process tests of `share_prefix.rs` fail (the Z: contest, the killed holder, the rounds lose updates) and the fixture under minwine prints 35 FAIL lines (`logs/mutation-share-check.log`, `logs/mutation-fixture.log`); with every member answered alive (no sweep), the killed-holder test fails with an orphan record (`logs/mutation-liveness.log`); restored, they pass.
Codegraph: all eight tools loaded (explore, search, node, callers, callees, impact, status, files); 33 calls (status 2, explore 7, node 16, callers 2, impact 5, search 1). `codegraph_impact` before editing shared functions: `check_sharing` (`create_file`, `delete_file`, `rename`, `set_information`, `dispatch`), `dispose` (`set_information`, `create_file`, `delete_file`, `dispatch`), `path_attributes` (`query_attributes`, `dispatch`), `new_child` (the inherit tests' `child_with`, `child_of`), `terminate_process` (`dispatch`, `handle`, and tests in m4, m6, m9_io, m9_ports, sections, runtime timers); `codegraph_callers` of `FileObject::new` (`create_file`, `delete_file`, `insert_host_file`, `inherit::import`, `pipes::new_end`, two tests) and of `inherit::import` (`new_child`). Fallbacks to grep or Read (17): the field `delete_on_close` (a struct field), constants, `use` and `mod` lines and test helpers at the lines edited (`status.rs`, `rtl/error.rs`, `lib.rs`, `handles.rs`, `tests.rs`, `m4.rs`, `nt-types` `syscall.rs`/`file.rs`), the kernelbase `SetFileInformationByHandle` and `MoveFileWithProgressW` bodies and exports, the line of the `sys` socket flake, and `share.rs` after rustfmt. Several of these (constants, `use` lines, guest-DLL bodies) were not among the allowed gaps and could have gone through `codegraph_node`.
Commands, exit codes and log paths (`target/m9/task-15/step4/`, local: `results.txt`, `logs/`), at 8fc55ce: `cargo fmt --all -- --check` 0; `timeout 1500 cargo clippy -p sys -p nt-types -p nt-abi -p nt-layer -p runtime -p gateway -p cli -p rtl --all-targets -- -D warnings` 0; `timeout 1800 cargo test -p sys -p nt-layer -p runtime -p gateway -p cli -p rtl --no-fail-fast` 0, 743 passed (`test.log`); `cargo test -p nt-types` 0; five runs each of `nt-layer --test share_prefix`, `--test locks_prefix` and `--lib tests::m9_share`, all 0 (`repeat-*.log`); `check-lints`, `check-nt-layer-deps`, `check-platform-deps`, `check-guest-unsafe` 0; `decisions --index` 0, `--check` 0; `api-status --write` 0 (no change), `--check` 0, `--strict` 0; `guest-dlls --release` 0, `guest-dlls` 0, `check-guest-binaries` 0, `guest-progs` 0; `m9-check --profile no-display m9_share m9_locks` 0 (both pass); `cargo xtask conformance m9_share k32_basics k32_more k32_pool k32_threads m9_createprocess m9_inherit_native m9_iocp m9_timer m9_wait_races ntdll_m4 ntdll_sync m9_uring m9_uring_held m9_uring_disabled m9_childpipe m9_uring_pipe m9_pipes m9_locks m9_lock_probe m9_share_probe` 0, 21 ok; `conformance --repeat 5 m9_share` 0 (5 runs). An earlier run of the test suite at the same code failed once in `sys::socket::tests::a_record_sent_in_parts_is_one_record_and_splits_on_receipt` (the known pre-existing pipe/socket test race; `sys` is unchanged; three reruns of `cargo test -p sys` 0, `logs/test-1.log`, `logs/sys-rerun-*.log`). Not run: `cargo xtask ci` as a whole, `m9-check --profile native-windows m9_share` (it needs run r2), the full conformance suite, a fuzz campaign.
Windows / compositor / hardware evidence and exact versions: two native runs of `m9-inherit-windows` on `windows-2025` (Windows Server 2025 Datacenter 24H2, build 10.0.26100.33674, runner image `win25-vs2026 20261103.298.1`), each approved by the user. r1 above (run `43574101400`, built from 72f6a31). r2: run `43596712656` (`programs=m9_share`; the user approved it on 2026-11-14 and the coordinating session dispatched it, the implementing session's permission check having refused the dispatch), built from 2472911 (the code of 8fc55ce): `m9_share.exe` sha256 158ea8765253dc88f1114178090a879ff26ffc56f6ed6dab8156c697fec31537, `share: ok`, `delete: ok`, `rename: ok`, `stress: ok`, `m9 share: pass`, exit 0; no `link-create` line (kernel32 has `CreateHardLinkW` there, and the hard-link checks pass); `observe dirmv 32` (minwine prints 0: the rule 14 difference D293 records); evidence `docs/m9-evidence/task15-s4-r2-windows/`, named by `tests/conformance/m9_share/case.txt`. `m9-check --profile native-windows m9_share` exits 1 only because the `m9-inherit-windows` layout has no `observation.txt` (the same holds for `m9_locks`, checked; not a failed run; `logs/m9-check-native-windows*.log`); `m9-check --profile no-display m9_share` 0 again after the case change. Under minwine (host Linux 7.3.4-1-cachyos, llvm-mingw 20261006) `m9_share.exe` sha256 edcff4c36c2571e214d57d6a25d56d8d4a2e05cd1bf39d10e50c2471c0d6792f prints `m9 share: pass` with `observe link-create -1` (kernel32 has no `CreateHardLinkW`; the hard-link alias is shown by the host tests) and `observe dirmv 0` (the recorded difference of D293). No Wine run.
Benchmark baseline and result (`cargo xtask bench --engines minwine --samples 30 file-open-read-close`, 5 warmups; medians, IQR in parentheses): before (8dac107, the revision before the code, `bench-before/`, `logs/bench-before.log`): `file-open-read-close` 3965.995 ns/op (29.046), lifetime 182.573 ms (0.605); after (8fc55ce, `bench-after/`, `logs/bench-after.log`): 3931.835 ns/op (23.778), lifetime 181.736 ms (0.548): −0.9%, inside both IQRs. The catalog's lock round trip and hash lookup replace the old check's `fstat` of every open file object of the process.
Remaining limitations / follow-up owners: recorded differences (D293, D295): a directory with a file open inside can be renamed (rule 14); an inherited delete-on-close handle is not exported (unchanged) and each process's file object is its own record; a process that dies with a delete pending and no other holder is deleted at the next lookup or join of any process of the prefix, not at its termination; an open that creates a file and then meets a full table leaves the file; processes of other prefixes and native Linux programs are not in the catalog; a member stopped inside the catalog's critical section stalls the prefix's opens (D294 point 2). Follow-up: none for step 4; the recorded differences above have no owner yet.
Finished UTC and final revision or working-tree diff hash: 2026-11-14, code at 8fc55ce; master at 2472911 plus the commit that adds the r2 evidence and this update.
Step 4 status: closed on native evidence (r2: the fixture passes natively and under minwine; the cross-process contract is shown by real independent processes in `share_prefix.rs` and by the fixture's child processes on both). Completion item 3 is ticked above.

Closure (2026-11-14): all three completion items are ticked with evidence; the user reviewed the open differences below and asked for Task 15 to be marked `[DONE]`. The common definition of done was checked command by command at the step 4 code (8fc55ce, the step 4 record above): fmt, clippy `-D warnings`, the host tests, the lint and unsafe checks, `api-status --strict`, the decision check and the guest builds and checks all exit 0; `cargo xtask ci` was not run as one command. Task 15 is `[DONE]`.

#### Recorded differences (open)

Each is a known difference from Windows that Task 15 leaves in place. None has an owner yet.

| | Windows | minwine | Evidence | Recorded in | Owner |
|---|---|---|---|---|---|
| (a) Renaming a directory that holds a file another process has open (D292 rule 14) | Refused: `ERROR_SHARING_VIOLATION` (32, `STATUS_SHARING_VIOLATION`) | The rename succeeds; the open handle keeps working | r1 `dirmv 32 st=0xc0000043`; run `43596712656` (r2) `observe dirmv 32`, while minwine prints `observe dirmv 0` | D292 rule 14 (the Windows rule); D293 "Not done in step 4" (the difference) | unassigned |
| (b) A process that dies with a delete pending and no other process holding the file | The file is deleted at the termination (`crash-alone-exists-after 0`) | The delete is carried out by the next sweep of any process of the prefix: the first lookup of the file (an open, a path query, `NtDeleteFile`) or the next process that joins the catalog; until then the host file stays (a directory listing still shows it) and opens fail `STATUS_DELETE_PENDING` or, when the lookup carries the delete out, find the name gone | r1 `crash-alone-exists-after 0`; run `43596712656` (r2) passes the same check under minwine because `GetFileAttributesW`'s lookup performs the sweep; `share_prefix.rs` `a_killed_holder_is_swept_and_its_deletes_happen` | D293 "Crash cleanup and liveness" (recorded difference); D295 "A pending entry met by a lookup" | unassigned |
| (c) An open that creates a file and then meets a full share-catalog table | No such bound | The open fails `STATUS_INSUFFICIENT_RESOURCES` (D294 point 3), but the file it created stays on the host (the check needs the new inode) | D295 (recorded difference); `nt_layer::tests::m9_share::pending_delete_names_are_bounded` reaches the full table | D295 "Process exit, inheritance and the rest" | unassigned |
| (d) Processes outside the prefix | One share state per file for every process on the machine | Only processes of the same prefix coordinate: processes of another prefix and native Linux programs are neither checked against the catalog nor recorded in it (their byte-range locks are still seen through the kernel query, D289) | D293 | D293 "Not done in step 4" | unassigned |
Native evidence replay (2026-11-15, the user's choice through Task 20's session): `cargo xtask m9-check --profile native-windows` could not replay this task's claimed runs, since the workflow wrote no observation and listed neither its runner nor the exe in `SHA256SUMS`. As Task 08 did, each claimed folder now has its observation written after the run from the folder's files, and `run.ps1` and the claimed exes appended to `SHA256SUMS` (the exe hashes from `hashes-run.txt`, which agrees with `build-SHA256SUMS` where the folder has one); the runner is the one the run used, since each run's revision had one dispatch and the script one committed version: `docs/m9-evidence/task15-fix-r2-windows/` (`m9_pipes`, workflow `m9-inherit-windows`; `observation.txt`; `run.ps1` from `docs/m9-evidence/task13-windows/run.ps1`, whose only version before 4d5d922 is 5fca252's); `docs/m9-evidence/task15-s1-r2-windows/` (`m9_childpipe`, workflow `m9-inherit-windows`; `observation.txt`; `run.ps1` from `docs/m9-evidence/task13-windows/run.ps1`, whose only version before 4d5d922 is 5fca252's); `docs/m9-evidence/task15-s1-r3-windows/` (`m9_uring_pipe`, workflow `m9-inherit-windows`; `observation.txt`; `run.ps1` from `docs/m9-evidence/task13-windows/run.ps1`, whose only version before 4d5d922 is 5fca252's); `docs/m9-evidence/task15-s3-r2-windows/` (`m9_locks`, workflow `m9-inherit-windows`; `observation.txt`; `run.ps1` from `docs/m9-evidence/task13-windows/run.ps1`, whose only version before 4d5d922 is 5fca252's); `docs/m9-evidence/task15-s4-r2-windows/` (`m9_share`, workflow `m9-inherit-windows`; `observation.txt`; `run.ps1` from `docs/m9-evidence/task13-windows/run.ps1`, whose only version before 4d5d922 is 5fca252's). The observations say they were written afterwards and are not listed. Replay reads `observation-<case>.txt` before `observation.txt` (D317; test `native_replay_reads_a_per_case_observation_first`). All 14 cases that claim Task 11 to 17 evidence replay as `pass (recorded)`; the files of the runs are unchanged.

Follow-up record (D347, 2026-11-17): named-pipe client and server ids.

```text
Execution record
Owner / agent / session: Claude (follow-up session claude.ai/code/session_01YAtxoRZY8tXzWbx869oFu4), at the user's request of 2026-11-17.
Claimed UTC: 2026-11-17 (Task 15 stays [DONE]; a follow-up).
Starting branch, HEAD and worktree changes: claude/charming-davinci-9w1s94 at the Task 08 follow-up's evidence commit, clean.
Dependency evidence checked: D223, D271-D273, D282-D287, D334; Task 17's NtFsControlFile split (fsctl.rs for files, pipes.rs for pipe ends).
Decision entries and scope-ledger rows: D347 (docs/decisions/D347-m9-task-15-follow-up-named-pipe-client-and-server-ids.md). Rows (M9-bounded, target later): kernel32 GetNamedPipeClientProcessId, GetNamedPipeClientSessionId, GetNamedPipeServerProcessId, GetNamedPipeServerSessionId.
Changed files / exported APIs: crates/nt-types/src/file.rs (the three FSCTL_PIPE_GET_*_ATTRIBUTE codes and the private FSCTL_MINWINE_PIPE_SERVER_ATTRIBUTE), crates/nt-layer (handles.rs PipeIds; pipes.rs attribute requests in fs_control, ids of anonymous ends; named.rs slot-record ids, connection_ids; inherit.rs; lib.rs passes the FSCTL input), guest-dlls/kernel32 (the four functions, ntdll imports), tests/guest-progs/m9_npipe_id_probe.c and m9_npipe_id.c, tests/conformance/m9_npipe_id{,_probe}, docs/abi.md, api/status.txt, api/STATUS.md, docs/m9-api-scope.tsv.
Callers of shared functions edited (Codegraph MCP unavailable in this session; callers found with Grep): pipes::fs_control (NtLayer dispatch of NtFsControlFile on pipe ends); named::create's record writes and relisten (FSCTL_PIPE_LISTEN's check), disconnect (FSCTL_PIPE_DISCONNECT), open_client (NtCreateFile of a named pipe); every PipeState constructor (pipes.rs create and open of anonymous ends, named.rs, inherit.rs transfer, the quota test's twin).
Commands, exit codes and log paths: target/m9/task-15/followup/exits.txt: cargo test -p nt-layer pipe 0; cargo xtask conformance m9_npipe_id m9_pipes m9_childpipe m9_share m9_createprocess m9_stdinherit 0; cargo xtask m9-check --profile no-display m9_npipe_id m9_pipes 0. The probe's NULL session output faults through kernel32 only in a --release guest build (a debug build's null-pointer precondition check ends the process instead); the checks above ran with --release guest DLLs.
Windows / compositor / hardware evidence and exact versions: m9-inherit-windows, windows-2025, Windows Server 2025 24H2 build 10.0.26100.33674: probe r1 44077468717 (no hashes), r2 44079918869 (from 6a56425; the fixture's expectations), docs/m9-evidence/task15-npipe-id-probe-r{1,2}-windows. Fixture run r1 with probe r3, run 44143286272 from 7efea3c: m9 npipe id: pass, exit 0 (task15-npipe-id-r1-windows, task15-npipe-id-probe-r3-windows); cargo xtask m9-check --profile native-windows m9_npipe_id 0.
Benchmark baseline and result, if applicable: not applicable.
Remaining limitations / external blockers / follow-up owners: sessions are 0 (the PEB's; Windows' logon session differs); the attribute requests complete at once on overlapped ends (Windows pends them); an end received by inheritance or duplication does not know the ids (ERROR_NOT_FOUND from it); a peer from another root launch reports its own family's id; the server's ids use a private FSCTL because Windows answers none of the public attribute requests for them; ProcessIdToSessionId stays a post-M9 row.
Finished UTC and final revision or working-tree diff hash: 2026-11-17, the commit that adds this record.
```

### Task 16 [DONE] — Implement directory notifications through inotify and pending I/O

**Dependencies:** 12. **Primary files:** sys inotify boundary; runtime reactor;
NT directory change handlers; kernelbase notification APIs.

**Implementation instructions**

1. Implement `ReadDirectoryChangesW`, required NT notify-directory calls, and
   ledger-owned change-notification handles through Task 09 requests. Map filter
   masks to Windows action records and UTF-16 relative names with proper
   `NextEntryOffset`, byte counts and alignment.
2. Track rename cookies without assuming every Linux rename has both sides in
   one watched subtree. Define subtree watch installation, additions/removals,
   symlinks, directory deletion and watch-descriptor reuse. Do not claim recursive
   watching from one nonrecursive inotify descriptor.
3. Handle overflow, too-small buffers, notification coalescing and races with
   rearming. An overflow must trigger the Windows rescan outcome, not invent
   missing filenames. Cancellation, IOCP/event/APC and close use the same
   exactly-once terminal publication as file I/O.
4. Evaluate fanotify only if the needed unprivileged semantics cannot be met;
   document privilege/filesystem limits rather than requiring root. Keep it out
   of the default backend without demonstrated benefit.

**Validation:** another process creates/renames/deletes files; compare permitted
Windows event relations rather than one incidental Linux order; subtree-creation
race, deliberate overflow and close/cancel stress.
[inotify ABI](https://man7.org/linux/man-pages/man7/inotify.7.html).

**Completion items**

- [x] Real external changes produce valid Windows records with tested error/overflow behavior. Natively: run `43620897001` (windows-2025, Windows Server 2025 build 10.0.26100.33674, built from bd24a53), `m9 dirnotify: pass`, exit 0, evidence `docs/m9-evidence/task16-s1-r2-windows/`, named by `tests/conformance/m9_dirnotify/case.txt`; every observe line equals r1's and D299's (D297's defaults confirmed; `extended-class` 0 natively, 50 under minwine, D299's recorded difference). Under minwine: `conformance:m9_dirnotify` (a child process creates, renames, removes and moves names in and out of the watched directory and makes a tree in a subtree watch; a 64-byte first call overflows, TRUE with 0 bytes, and the next change is reported again; a call smaller than the recorded change; FindFirst/Next/CloseChangeNotification; the documented and default error codes) passes under minwine (`m9-check --profile no-display`, `conformance --repeat 5`); host: `nt_layer::tests::m9_dirnotify` (VecMemory: records, filters, the overflow outcome, the kernel queue's overflow, bad arguments, handles, types and access, a copy fault), `nt_layer::dirnotify::tests`, `runtime::io::tests::another_process_changes_reach_a_pending_directory_request_on_the_reactor` (`sh` as the other process). The first native run (r1, `43601710163`) failed only on a cross-directory move, fixed after D299; r2 passes.
- [x] Recursive coverage and cancellation do not lose resource/lifetime accounting. Host: `nt_layer::tests::m9_dirnotify::a_subtree_watch_covers_new_moved_and_deep_directories_and_releases_their_watches` (the watch count follows creates, moves in and out and removals: 3, 7, 4), `cancel_ends_a_request_cancelled_and_the_last_close_ends_it_with_notify_cleanup` and `a_synchronous_request_waits_on_the_calling_thread_and_a_close_cleans_it_up` (the watch, and with it its inotify instance, is freed once the request retires), `runtime::io::tests::a_thousand_cancels_and_closes_each_end_a_directory_request_once_and_free_its_watch` (1,000 rounds against a writer thread: one outcome each, every watch freed, no request left), `the_reactor_reads_a_watch_between_requests_so_a_new_subdirectory_keeps_its_history` (the background read stops at the last close and the watch goes); the fixture's `stress` family (1,000 rounds of a cancel or a close, each with one outcome) under minwine. Five runs each of the nt-layer, runtime and sys suites concerned, all 0 but one pre-existing runtime race (below).
- [x] Backend choice and any unobservable ordering limits are documented. D297 ("fanotify": not used, unprivileged fanotify gives no more than inotify and subtree marks need `CAP_SYS_ADMIN`; "Ordering limits"; "Not done here") and D298 (the background read and the race it leaves; the watched directory's removal seen in its parent; the limits).

Execution record
Owner / agent / session: agent session (implementation owner brief for Task 16), 2026-11-14.
Claimed UTC: 2026-11-14T13:06Z (Task 12 [DONE]; Tasks 09, 10, 11 [DONE]).
Starting branch, HEAD and worktree changes: master at 5e65c8a, clean.
Dependency evidence checked: Task 12 [DONE] (D267, D269, D270: completion ports, `Notify::post_port`; Task 12's record names Task 16 as a user of the same packets); Task 09 (D255: requests, terminal publication); Task 10 (D257, D258: the reactor, `Reactor::poll` for runtime-owned descriptors such as inotify, last-close cancellation); Task 11 (D260, D261, D263, D264: asynchronous file objects, the file object's own event, `CancelIo`); Task 15 (D284: readiness requests completed on the reactor without the NT-layer lock; D293, D295: the share catalog keeps a deleted directory pending while a handle is open); Task 02 (D229, `notify::inotify_probe`); D89, D92, D93, D95.
Plan: (1) this claim; (2) the decision for the design, before any code; (3) `sys` inotify wrappers; (4) `nt-types`/`nt-abi`: `NtNotifyChangeDirectoryFile(Ex)`, the statuses; (5) the NT layer: the watch of a directory file object, the records, the request on the reactor or the calling thread, close and cancel; (6) ntdll, kernelbase and kernel32 exports; (7) tests (`VecMemory` units, the reactor, real external processes, overflow, the subtree race, close and cancel stress); (8) fixture `m9_dirnotify` and its case (profiles no-display and native-windows); (9) a native run of the fixture, which needs the user's approval.
Decision entries: recorded as D297 (`docs/decisions/D297-m9-task-16-directory-change-notifications-through-inotify-and-pending-requests.md`), before any implementation code. No native probe ran first (no native run is approved for Task 16): D297 marks each rule documented (Microsoft Learn, read 2026-11-14) or default, and the fixture prints an `observe` line for each default so its first native run settles them. Index regenerated, `decisions --check` 0 (297 entries).
Further decision: D298 (`docs/decisions/D298-m9-task-16-the-background-read-names-and-the-watched-directorys-removal-amends-d297.md`), recorded while writing and testing the code, after the fixture failed under `m9-check` (a child made a directory, a subdirectory, a file in it and renamed the file within a millisecond; minwine reported only the names left at the end): the reactor reads every watch in the background (`pending::Executor::watch`/`unwatch`, `pending::Readable`; refused by default), a waiting request then polls the watch's eventfd; and four corrections of D297 (names that cannot be Windows names are not reported, as listings do not list them; the watched directory's removal is seen in its parent, since Linux defers `IN_DELETE_SELF` while the directory is open; a new subdirectory's scan does not repeat names; a notify request never holds the per-inode I/O lock) and the limits. D297 amended by header. Index regenerated, `decisions --check` 0 (298 entries). Proposed, not recorded: none.
Scope-ledger rows: rules (`docs/m9-scope-rules.tsv`) unchanged; ledger regenerated with `docs/m9-ledger.awk` from `cargo xtask api-status --list '*'` (errors 0; `target/m9/task-16/ledger.diff`): the 15 T16 rows (`ReadDirectoryChangesW`, `ReadDirectoryChangesExW`, `FindFirstChangeNotificationA/W`, `FindNextChangeNotification`, `FindCloseChangeNotification` in kernel32 and the file API sets, `NtNotifyChangeDirectoryFile(Ex)`, `ZwNotifyChangeDirectoryFile`) go from `missing` to `partial`, six kernelbase T16 rows appear, and `ZwNotifyChangeDirectoryFileEx` (POST) becomes `partial` because the alias exists. Targets in `api/scope.txt` unchanged (`later`; promotion is Task 47's). Every new `api/status.txt` row is `partial`: no native run, the extended class refused, the recorded differences of D297 and D298.
Changed files / exported APIs: commits 5b30af6 (claim, D297), 73be943 (D298, D297's header), 7f39420 (implementation: `crates/nt-types` syscalls 106 `NtNotifyChangeDirectoryFile` Broker 9 and 107 `NtNotifyChangeDirectoryFileEx` Broker 10, `STATUS_NOTIFY_CLEANUP`, `STATUS_NOTIFY_ENUM_DIR`, `file::notify`; `crates/rtl/src/error.rs` 0x10B to 745, 0x10C to 1022; `crates/nt-abi` `NtRequest::NotifyChangeDirectoryFile`; `crates/sys/src/notify.rs` `inotify_nonblocking`, `watch`, `unwatch`, `read_events`, `parse_events`, `wait_readable`, `mask`, `InotifyEvent` (no new `unsafe`, no new dependency: rustix's inotify was already enabled); `crates/nt-layer/src/dirnotify.rs` (new); `pending.rs` `Operation::Notify`, `Executor::watch`/`unwatch`, `Readable`; `files.rs` `Work::Done`, `job_op`, `done_op`, the notify request on the blocking executor without the per-inode lock; `handles.rs` `FileObject::watch`; `lib.rs` dispatch, the close hook, the cleanup status; `pipes.rs` `PollOp::Notify`, `poll_fd`; `vfs.rs` `windows_name` crate-visible; `crates/runtime/src/io.rs` background watches (`arm_watch`) and the notify request's poll descriptor; ntdll `NtNotifyChangeDirectoryFile(Ex)` and `Zw` aliases; kernelbase `notify.rs` `ReadDirectoryChangesW`, `ReadDirectoryChangesExW`, `FindFirstChangeNotificationW/A`, `FindNextChangeNotification`, `FindCloseChangeNotification`, kernel32 forwarders), and the commit that adds this record: tests (`crates/nt-layer/src/tests/m9_dirnotify.rs` (9), `nt_layer::dirnotify::tests` (4), `nt_abi::tests::notify_change_directory_file_decodes`, `runtime::io::tests` (3 new), `sys::notify::tests` (2 new, in 7f39420), `nt_types` and `rtl` status tests (in 7f39420)), fixture `tests/guest-progs/m9_dirnotify.c` and case `tests/conformance/m9_dirnotify/case.txt` (`oracle = no`, profiles no-display native-windows, release profile no-display until a native run), `docs/abi.md` ("M9 directory change notifications"), `api/status.txt`, `api/STATUS.md` (by `--write`), `docs/m9-api-scope.tsv` (generated).
Codegraph: all eight tools loaded (explore, search, node, callers, callees, impact, status, files); 42 calls (status 1, explore 10, search 2, node 22, callers 1, impact 6). `codegraph_impact` before editing shared code: `pending::Operation` (`staging`, `prepare`, `files::prepare_data`, `pipes::poll_op`, `write_op`, the pending tests), `pipes::poll_ready` (the named-pipe tests), `runtime::io::Loop::start_ready` (`start_job`, `command`), `NtLayer::drop_handle` (`close`, `objects::duplicate`), `NtLayer::pipe_completion` (`complete_io`, `complete_request`), `files::Target::execute` (`IoOp::run`, `Blocking::run`, `gateway::run`, tests in m4, m6, m9_io, sections, runtime timers and dispatch); `codegraph_callers` of `file_signal` (`new_end`, `insert_host_file`, `create_file`). Fallbacks to grep, sed or Read on Rust code (16): the `nt-types` syscall table and status constants, the `rtl` error table and its tests, `runtime::io`'s `KIND_*` constants and `use` lines (constants and `use` lines at the lines edited; `codegraph_node` in file mode would have served); the `FileObject {` struct literals and the `NtRequest::FsControlFile` match arms across crates (struct literals and enum-variant matches are not call edges); `self.file_signal()` (a method call on `self`, found by `codegraph_callers` but located by `grep -n`); test helpers in `nt-layer/src/tests.rs`, `tests/m4.rs`, `tests/m9_pipes.rs`, `tests/m9_io.rs`, `nt-abi/src/tests.rs` and `runtime/src/io/tests.rs` (the `mod` list, `Fake`, `Mem`, `signaled`, `iosb`, helpers near the lines edited); the kernelbase `imports.rs`, `pipe.rs` and `base.rs` headers (guest-DLL helpers; codegraph indexes them, so these were avoidable); `crates/nt-layer/src/dirnotify.rs` read back once after the formatter rewrote it.
Mutation checks: with the background read refused (`Executor::watch` not called), `runtime::io::tests::the_reactor_reads_a_watch_between_requests_so_a_new_subdirectory_keeps_its_history` fails (`logs/mutation-no-background.log`); with `IN_Q_OVERFLOW` ignored, `nt_layer::tests::m9_dirnotify::a_full_kernel_queue_is_the_overflow_outcome` fails (`logs/mutation-queue-overflow.log`); restored, both pass.
Commands, exit codes and log paths (`target/m9/task-16/logs/`, local, not versioned): `cargo fmt --all -- --check` 0 (`fmt-final.log`); `timeout 1500 cargo clippy -p sys -p nt-types -p nt-abi -p nt-layer -p runtime -p gateway -p cli -p rtl --all-targets -- -D warnings` 0 (`clippy-final.log`); guest clippy (`-p ntdll -p kernelbase -p kernel32`, host target, `-D warnings`) 0 (`guest-clippy.log`); guest `cargo fmt --check` 1, only the pre-existing `guest-common/src/platform.rs` diff (`guest-fmt.log`); `timeout 1800 cargo test -p sys -p nt-types -p nt-abi -p nt-layer -p runtime -p gateway -p cli -p rtl --no-fail-fast` 0, 811 passed (`test-all-1.log`); five runs each of `nt-layer --lib dirnotify`, `runtime --lib io::tests` and `sys --lib notify` (`repeat-*.log`): all 0 except one run of `runtime --lib io::tests` (`repeat-runtime-io-2.log`), where the pre-existing `injected_submission_errors_retry_or_fail_the_ring_without_stranding_waiters` got `STATUS_INSUFFICIENT_RESOURCES` instead of `STATUS_IO_DEVICE_ERROR` (its read raced the ring's injected failure between `Executor::ready` and `submit`; neither path is changed by this task; 0 failures in 20 runs of that test alone); `check-lints`, `check-nt-layer-deps`, `check-platform-deps`, `check-guest-unsafe`, `check-guest-binaries` 0; `decisions --index` 0, `--check` 0 (298 entries); `api-status --write` 0, `--check` 0, `--strict` 0; `apiset-table --check` 0; `guest-dlls --release` 0, `guest-dlls` 0, `guest-progs` 0; `m9-check --profile no-display m9_dirnotify m9_share m9_iocp m9_pipes` 0, all pass (`m9-check-no-display-final.log`; an earlier run before D298 failed in the subtree family, `m9-check-no-display.log`); `cargo xtask conformance m9_dirnotify k32_basics k32_more k32_pool k32_threads m9_createprocess m9_inherit_native m9_iocp m9_timer m9_wait_races ntdll_m4 ntdll_sync m9_uring m9_uring_held m9_uring_disabled m9_childpipe m9_uring_pipe m9_pipes m9_locks m9_share m9_tpio` 0, 21 ok (`conformance-regression.log`); `conformance --repeat 5 m9_dirnotify` 0; no `minwine` process left (`ps`). The fixture under minwine in a fresh prefix with `--system32 target/guest/system32` (`fixture-run-2.log`): `m9 dirnotify: pass`, observe lines `buf-overflow-result 0`, `buf-overflow-status 268`, `find-missing-error 2`, `close-status 267`, `rmdir-child 0`, `rmdir-signalled 1`, `rmdir-status 3221225558`, `zero-filter 87`, `on-a-file 87`, `no-list-access 5`, `extended-class 50`, `later-filter-dir-reported 0`, `stress-cancelled 499`, `stress-cleaned 500`, `stress-changed 1`. Not run: `cargo xtask ci` as one command, the full conformance suite, `m9-check --profile native-windows m9_dirnotify` (it needs the native run), a fuzz campaign of `nt_decode` for the new decoder.
Windows / compositor / hardware evidence and exact versions: none. No native run was dispatched (Task 16 has no approval for one). The case names no `windows-evidence`; its native-windows profile is declared and waits for the run. Host Linux 7.3.4-1-cachyos, llvm-mingw 20261006, `fs.inotify.max_queued_events` 16384, `max_user_instances` 1024, `max_user_watches` 524288. No Wine run.
Benchmark baseline and result, if applicable: none measured; Task 16 asks for none. The open path gains one empty `Mutex<Option<_>>` per file object and the I/O path one match; no performance claim is made.
Remaining limitations / external blockers / follow-up owners: blocker for completion item 1 and for [DONE]: a native run of `m9_dirnotify` (manual workflow, profile native-windows), which needs the user's approval; its `observe` lines settle D297's defaults (the overflow's `OVERLAPPED.Internal`, the last close's status, a removed directory's outcome, the zero filter, a file handle, a handle without listing access, the extended class, a later call's filter), and a difference it finds is a new entry. Recorded differences until then (D297, D298): the extended class is refused; an inherited or transferred directory handle gets its own watch in the child; the first subtree call walks the tree under the NT-layer lock; a subdirectory's `MODIFIED` for its contents is not reported; a name created and renamed or removed inside a new subdirectory before the reactor reads its creation is reported by the names present then, and names created inside a directory moved into the tree before the move is read are not reported; two requests waiting on one watch take outcomes in no promised order; one inotify instance per watching handle (`max_user_instances`). Observed while testing, not this task's: under minwine, a child's `RemoveDirectoryW` of a directory the parent holds open with `FILE_SHARE_DELETE` removes the host directory at once (`rmdir-status` is `STATUS_DELETE_PENDING` from the removed directory, not a pending delete), where D293's catalog would keep it until the last close; the native run will show Windows' outcome; owner: the share catalog (Task 15's area, no task open). Follow-up owners: row promotion (Task 47); fanotify or other fast paths only on measured need (Task 44).
Finished UTC and final revision or working-tree diff hash: 2026-11-14T13:45Z; master at 7f39420 plus the commit that adds the tests, the fixture, the documents and this record. Task 16 stays [PROGRESS]: items 2 and 3 are ticked, item 1 waits for the native run.

Native run r1 and the fix after it (2026-11-14). The user approved the native run and the push of a41a8c2; the coordinating session pushed master to a41a8c2 and dispatched run `43601710163` of `m9-inherit-windows` (`programs=m9_dirnotify`; windows-2025, Windows Server 2025 Datacenter 24H2, build 10.0.26100.33674, runner image `win25-vs2026 20261103.298.1`; built from a41a8c2; `m9_dirnotify.exe` sha256 0d7906ea17e06a4c16d8d1fc9d31bc2c4350a16f50d5044318b0612960d6428a): `m9 dirnotify: fail`, exit 3, every family ok but `subtree`. Evidence `docs/m9-evidence/task16-s1-r1-windows/` (`SHA256SUMS` checked). Windows reports a move between two directories of the watched tree (`t\s\u\f` to `t\s\g`) as `REMOVED` then `ADDED`, not as a renamed pair; a rename within one directory is a pair. Every default D297 listed is confirmed except the extended class, which Windows accepts. The user decided on 2026-11-14: follow Windows for moves; record the extended class as a difference, not implemented in this step. Recorded as D299 (`docs/decisions/D299-m9-task-16-native-evidence-of-run-r1-moves-between-directories-and-the-extended-class-amends-d297-and-d298.md`; amends D297 and D298 by header; index 299 entries, `--check` 0), committed with the r1 evidence in 0bc1709. Code: `dirnotify::Watch::event` pairs a cookie's two halves only on the same watch descriptor, else `REMOVED` then `ADDED` (a moved directory keeps its watches under the new path). Tests: `nt_layer::dirnotify::tests::modifications_in_a_row_are_one_record_and_only_same_directory_renames_pair` (synthetic cross-directory pair), `nt_layer::tests::m9_dirnotify::a_subtree_watch_covers_new_moved_and_deep_directories_and_releases_their_watches` (a file and a directory moved between two directories of the tree, the watch count unchanged); every other pair case in the host tests is a rename within one directory (checked: `an_asynchronous_request_pends_...` `b` to `c`, the subtree test's `sub` to `sub2`, `runtime::io::tests` `mv a b` and `s/f` to `s/g`). Fixture: the subtree family checks `REMOVED s\u\f` then `ADDED s\g`. `codegraph_impact` of `Watch::event` before the edit: `drain`, `take`, `readable`.
Validation after the fix (`target/m9/task-16/logs/fix-*`): `cargo fmt --all -- --check` 0; clippy of the 8 host crates `-D warnings` 0; `timeout 1800 cargo test` of the 8 crates 0, 811 passed; five runs each of `nt-layer --lib dirnotify` and `runtime --lib io::tests`, all 0; `decisions --check` 0; `api-status --write` 0 (no change), `--check` 0, `--strict` 0; `guest-dlls --release` 0, `guest-dlls` 0, `check-guest-binaries` 0, `guest-progs` 0; `check-lints`, `check-nt-layer-deps`, `check-platform-deps`, `check-guest-unsafe` 0; `m9-check --profile no-display m9_dirnotify m9_share m9_iocp m9_pipes` 0 (all pass); the 21-case conformance regression set 0 (21 ok); `conformance --repeat 5 m9_dirnotify` 0. The fixture under minwine (`fix-fixture-run.log`) against native r1's output (`fix-native-vs-minwine.diff`): every record line is the same; the only differences are r1's three `FAIL` lines of the old expectation and `observe extended-class` (Windows 0, minwine 50, D299's recorded difference). No run dispatched.
Status: Task 16 stays [PROGRESS]; item 1 needs a second native run of the fixed fixture, from a pushed revision, with the user's approval. The case names no `windows-evidence` until that run passes.

Native run r2 (2026-11-14): the user approved the push of 0bc1709 and bd24a53 and a second native run; the coordinating session pushed master to bd24a53 and dispatched run `43620897001` of `m9-inherit-windows` (`programs=m9_dirnotify`), on `windows-2025` (Windows Server 2025 Datacenter 24H2, build 10.0.26100.33674, UBR 0x838a, runner image `win25-vs2026 20261103.298.1`), built from bd24a53 (`source-revision.txt` bd24a53c42df1283c0d8a5cb27e4fd2f2bead58b); `m9_dirnotify.exe` sha256 08facff59e2fd286cc0fccf53f2bb5b1cb9a4438131725d4721bbcb0fead6990 (the build artifact's `SHA256SUMS` and the downloaded binary agree); `m9 dirnotify: pass`, exit 0, every family ok, stderr empty. Evidence `docs/m9-evidence/task16-s1-r2-windows/` (task15-s4-r2's layout; `SHA256SUMS` checked). Every observe line equals r1's (`buf-overflow-result 0`, `buf-overflow-status 268`, `find-missing-error 2`, `close-status 267`, `rmdir-child 0`, `rmdir-signalled 1`, `rmdir-status 3221225558`, `zero-filter 87`, `on-a-file 87`, `no-list-access 5`, `extended-class 0`, `later-filter-dir-reported 0`, `stress-cancelled 499`, `stress-cleaned 500`, `stress-changed 1`) and D299's table; the subtree family now reports `REMOVED s\u\f`, `ADDED s\g` as D299 says. The fixture under minwine (`logs/fix-fixture-run.log`) against r2 (`logs/r2-native-vs-minwine.diff`): every record and observe line is the same except `extended-class` (0 natively, 50 under minwine: D299's recorded difference). The case now names `windows-evidence = docs/m9-evidence/task16-s1-r2-windows` and lists native-windows in its release profiles. Commands (`target/m9/task-16/logs/`): `gh run watch 43620897001 --exit-status` 0 (`native-run-r2-watch.log`); `m9-check --profile no-display m9_dirnotify` 0; `m9-check --profile native-windows m9_dirnotify` 1, only because the `m9-inherit-windows` layout has no `observation.txt` (as Task 15 found for `m9_share` and `m9_locks`; not a failed run; `r2-m9-check-native-windows.log`); `conformance m9_dirnotify` 0. Completion item 1 is ticked; all three items are ticked. Task 16 stays [PROGRESS] until the user reviews the open differences (D297, D298, D299: the extended class refused, an inherited directory handle's own watch, the first subtree walk under the NT-layer lock, no `MODIFIED` for a subdirectory's contents, the reactor-time race inside a new subdirectory and in a directory moved in, outcomes of two waiting requests in no promised order, one inotify instance per watching handle) and asks for [DONE], as for Task 15.

Closure (2026-11-14): all three completion items are ticked with evidence; the native run r2 (`43620897001`, built from bd24a53) passed, `m9 dirnotify: pass`, exit 0 (`docs/m9-evidence/task16-s1-r2-windows/`). The user reviewed the open differences below and asked for Task 16 to be marked `[DONE]`. The common definition of done was checked command by command at the fixed code (bd24a53, the record above): fmt, clippy `-D warnings`, the host tests, the lint and unsafe checks, `api-status --strict`, the decision check and the guest builds and checks all exit 0; `cargo xtask ci` was not run as one command. Task 16 is `[DONE]`.

#### Recorded differences (open)

Each is a known difference from Windows that Task 16 leaves in place. None has an owner yet.

| | Windows | minwine | Evidence | Recorded in | Owner |
|---|---|---|---|---|---|
| (a) `ReadDirectoryChangesExW` with `ReadDirectoryNotifyExtendedInformation`: a small file's allocation | Accepted on NTFS (`FILE_NOTIFY_EXTENDED_INFORMATION` records); a 5-byte file's `AllocatedLength` is 8 (NTFS keeps its data in the file record) | Implemented (D300, D301), and compared natively (run `43623819638`): alignment, `FileId`/`ParentFileId` against `GetFileInformationByHandle`, sizes on a rename and a removed name's last known state match; the remaining difference is allocation, always whole clusters (4096 for that file). A removed name's state is the one last seen, which can lag (D301) | runs `43623819638` and `43648620119` `ext-03-allocated 8`, minwine 4096 (`docs/m9-evidence/task16-s2-r1-windows/`, `docs/m9-evidence/task16-s2-r2-windows/`, `logs/snap-native-vs-minwine.diff`, `logs/r2-native-vs-minwine.diff`) | D300 (the implementation), D301 (the snapshot, the lag and this difference) | unassigned |
| (b) An inherited or transferred directory handle | One file object, one notify buffer for both processes | The child's file object is its own, with its own watch and buffer from its first call | none native; D271's transfer model | D297 "Not done here" | unassigned |
| (c) The first call with `WatchTree` | No such cost visible | Walks the subtree (one watch per subdirectory) under the NT-layer lock, once per file object | host tests | D297 "Not done here" | unassigned |
| (d) A subdirectory whose contents change, with `FILE_NOTIFY_CHANGE_LAST_WRITE` | May report `FILE_ACTION_MODIFIED` for the subdirectory | Not reported (Linux gives no `IN_MODIFY` for a directory) | none native | D297 "Not done here" | unassigned |
| (e) Names created and then renamed or removed inside a new subdirectory, or inside a directory moved into the tree, before minwine reads its creation or move | Every change reported in order | Reported by the names present when the reactor reads it (a new subdirectory), or not reported (a directory moved in); the window is the reactor's reaction time | `runtime::io::tests::the_reactor_reads_a_watch_between_requests_so_a_new_subdirectory_keeps_its_history`; the fixture paces its tree steps | D298 "The background read" | unassigned |
| (f) Two requests waiting on one directory handle | Completed in the order they were issued | The first to read an outcome takes it; no order promised | none native | D297 "Buffering, overflow and completion" | unassigned |
| (g) Directory handles watched at once | No per-user bound of this kind | One inotify instance per watching file object, bounded by `fs.inotify.max_user_instances`; past it the first call fails `STATUS_INSUFFICIENT_RESOURCES` (watches past `max_user_watches` are an overflow) | host limits recorded in the record | D298 "Corrections and additions to D297", point 6 | unassigned |

Extended class (2026-11-14, after the closure; the user approved implementing it): D300 (`docs/decisions/D300-m9-task-16-the-extended-notify-class-and-the-shared-file-id-table-amends-d297.md`; amends D297 by header; index 300 entries, `--check` 0), recorded before the code in 33eaad6, with the Microsoft Learn layout (FILE_NOTIFY_EXTENDED_INFORMATION and READ_DIRECTORY_NOTIFY_INFORMATION_CLASS, read 2026-11-14). The user decided: the file-id table becomes `Arc<Mutex<FileIds>>` (a plain mutex; lock order the NT-layer mutex, the watch's mutex, then the table's, which is never held while another is taken), and names that are gone get their id from a cache filled at the first walk (one `lstat` per entry, class 2 only) and at each sighting. Code and tests in bae82ba: `files::SharedIds`, `files::file_id`, `FileIds::id_of`; `dirnotify` `Watch::with_class`, `extended_record`, the inode cache (`remember`, `cache_entries`, `move_tree`, `remove_tree`), `From`; `prepare` accepts class 2 and refuses a later call of the other class; tests `nt_layer::tests::m9_dirnotify::extended_records_carry_the_ids_sizes_and_attributes_of_added_removed_renamed_and_moved_names`, `an_extended_subtree_watch_knows_the_ids_of_names_below_that_existed_before_it`, `the_extended_class_keeps_the_argument_buffer_and_class_rules`; the fixture's `extended` family (observe lines only, plus `ext-call` and `ext-four-records` checks). `codegraph_impact` before editing: `FileIds` (`FileIds::id`, `query_information`, `query_directory`, `NtLayer::dispatch`; `prepare_data`, `prepare_listen` and a cli test by the name `id` only), `Watch::event` (`drain`, `take`, `readable`), `Watch::emit` (`event`, `drain`, `add_tree`, `new`), `Watch::new` (`watch_of`, `prepare`, the module's tests); the field `NtLayer::ids` is not indexed (found with `grep`: its declaration, its initialisation and the three `files.rs` uses). Under minwine (`logs/ext-fixture-run.log`) the extended records' `FileId` equals `GetFileInformationByHandle`'s index, `ParentFileId` the directory's; the first `ADDED` record showed size 0 (the background read stat'ed the file between its creation and its write: the race D300 names). Validation (`target/m9/task-16/logs/ext-*`): `cargo fmt --all -- --check` 0; clippy of the 8 host crates `-D warnings` 0; `timeout 1800 cargo test` of the 8 crates 0, 814 passed; five runs each of `nt-layer --lib dirnotify` and `runtime --lib io::tests`, all 0; `decisions --index` 0, `--check` 0 (300 entries); `api-status --write` 0 (`api/STATUS.md` unchanged), `--check` 0, `--strict` 0; `guest-dlls --release` 0, `guest-dlls` 0, `check-guest-binaries` 0, `guest-progs` 0; `check-lints`, `check-nt-layer-deps`, `check-platform-deps`, `check-guest-unsafe` 0; `m9-check --profile no-display m9_dirnotify` 0 (pass); the 21-case conformance regression set 0 (21 ok); `conformance --repeat 5 m9_dirnotify` 0. No native run (not approved); the case's `windows-evidence` (r2) predates the `extended` family. Task 16 stays `[DONE]`; difference (a) above is now implemented, its native comparison open.

Native comparison of the extended records (2026-11-14): the user approved the push of 704a9a1 to c036a43 and one native run; the coordinating session dispatched run `43623819638` of `m9-inherit-windows` (`programs=m9_dirnotify`) on `windows-2025` (Windows Server 2025 Datacenter 24H2, build 10.0.26100.33674, UBR 0x838a, runner image `win25-vs2026 20261103.298.1`), built from c036a43 (`source-revision.txt` c036a434edd7e4e26d0cacdf712260baf91e7f3d); `m9_dirnotify.exe` sha256 d36b9f1f5f253cc37e3ae2c5215082551590a5686aed18741e029ec8ab3478fd; `m9 dirnotify: pass`, exit 0, every family ok. Evidence `docs/m9-evidence/task16-s2-r1-windows/` (`SHA256SUMS` checked), committed in 1f32c28. Every observe line equals minwine's except the removed record's state (`ext-03-size 5`, `ext-03-allocated 8`, `ext-03-attributes 32`, `ext-03-times-nonzero 4`; minwine printed zeros, D300's default). The user decided: report the last known state, keep cluster-rounded allocation and record the small-file allocation as a difference: D301 (`docs/decisions/D301-m9-task-16-a-removed-names-extended-record-keeps-its-last-known-state-amends-d300.md`; amends D300 by header; index 301 entries, `--check` 0), committed in bb9ef08 before the code. Code and tests in the next commit: the inode cache keeps a metadata snapshot per name (`remember`, `emit`), refreshed at each sighting and modification; `nt_layer::tests::m9_dirnotify::a_removed_names_record_keeps_its_last_known_state_which_lags_between_sightings` (the lag with a names-only filter, the refresh with `LAST_WRITE`), the extended test's removed records now carry their size, attributes, times and cluster allocation; the fixture checks the removed record's size, attributes, times and id (`ext-removed-*`) and keeps `allocated` as an observe line. `codegraph_impact` before editing: `Watch::remember` (`emit`, `add_tree`, `event`, `with_class`, `cache_entries`), `Watch::extended_record` (`emit`, `add_tree`, `event`), `Watch::emit` (`add_tree`, `event`). The fixture under minwine (`logs/snap-fixture-run.log`) against run `43623819638` (`logs/snap-native-vs-minwine.diff`): one line differs, `ext-03-allocated` (8 natively, 4096 under minwine: D301's recorded difference). Validation (`target/m9/task-16/logs/snap-*`): `cargo fmt --all -- --check` 0; clippy of the 8 host crates `-D warnings` 0; `timeout 1800 cargo test` of the 8 crates 0, 815 passed; five runs each of `nt-layer --lib dirnotify` and `runtime --lib io::tests`, all 0; `decisions --index` 0, `--check` 0 (301 entries); `api-status --write` 0 (no change), `--check` 0, `--strict` 0; `guest-dlls --release` 0, `guest-dlls` 0, `check-guest-binaries` 0, `guest-progs` 0; `check-lints`, `check-nt-layer-deps`, `check-platform-deps`, `check-guest-unsafe` 0; `m9-check --profile no-display m9_dirnotify` 0; the 21-case conformance regression set 0 (21 ok); `conformance --repeat 5 m9_dirnotify` 0. The case's `windows-evidence` is now `docs/m9-evidence/task16-s2-r1-windows`. That run's binary predates the fixture's `ext-removed-*` checks; its output already shows the values they check (5, 32, 4, the id), so a second native run would confirm the changed fixture's pass line, not a new value. No run dispatched.

Second native run of the extended records (2026-11-14): the user approved one run of the changed fixture. Run `43648620119` of `m9-inherit-windows` (`programs=m9_dirnotify`) on `windows-2025` (Windows Server 2025 Datacenter, build 10.0.26100, UBR 0x838a, runner image `win25-vs2026 20261103.298.1`), built from a395be9 (`source-revision.txt` a395be9bb6c66047f30577fe275898296c39e8f8); `m9_dirnotify.exe` sha256 94fabd8af49084a0f41db0b67f47bd5cd7d676b1dce92b439fc038f14005dbe5 (`build-SHA256SUMS` and `hashes-run.txt` agree); `m9 dirnotify: pass`, exit 0, `extended: ok`, so the `ext-removed-*` checks (size 5, attributes 32, four nonzero times, the id of `pre`) pass natively. Evidence `docs/m9-evidence/task16-s2-r2-windows/` (`SHA256SUMS` checked). The fixture under minwine (`m9-check --profile no-display m9_dirnotify` 0, pass; `logs/r2-m9-check.log`, its output `logs/r2-fixture-run.log`) against that run (`logs/r2-native-vs-minwine.diff`): one line differs, `observe ext-03-allocated` (8 natively, 4096 under minwine: D301's recorded difference). The case's `windows-evidence` is now `docs/m9-evidence/task16-s2-r2-windows`.
Native evidence replay (2026-11-15, the user's choice through Task 20's session): `cargo xtask m9-check --profile native-windows` could not replay this task's claimed runs, since the workflow wrote no observation and listed neither its runner nor the exe in `SHA256SUMS`. As Task 08 did, each claimed folder now has its observation written after the run from the folder's files, and `run.ps1` and the claimed exes appended to `SHA256SUMS` (the exe hashes from `hashes-run.txt`, which agrees with `build-SHA256SUMS` where the folder has one); the runner is the one the run used, since each run's revision had one dispatch and the script one committed version: `docs/m9-evidence/task16-s2-r2-windows/` (`m9_dirnotify`, workflow `m9-inherit-windows`; `observation.txt`; `run.ps1` from `docs/m9-evidence/task13-windows/run.ps1`, whose only version before 4d5d922 is 5fca252's). The observations say they were written afterwards and are not listed. Replay reads `observation-<case>.txt` before `observation.txt` (D317; test `native_replay_reads_a_per_case_observation_first`). All 14 cases that claim Task 11 to 17 evidence replay as `pass (recorded)`; the files of the runs are unchanged.

### Task 17 [DONE] — Add CopyFileEx progress/cancellation and sparse-file operations

**Dependencies:** 11. **Primary files:** kernelbase fileops; NT file metadata and
FSCTL handlers; `crates/sys/src/fs.rs`; guest progress callback bridge.

**Implementation instructions**

1. Implement the exact retained CopyFile/CopyFileEx and sparse APIs from the
   ledger. Preserve overwrite/fail-if-exists, attributes/times, sharing errors,
   cancellation/progress callback actions and failure cleanup. Invoke progress
   callbacks on the required guest thread through Task 03, outside file/NT locks.
2. Choose `FICLONE` or `copy_file_range` for eligible copies, with bounded chunk
   copy for unsupported filesystems/cross-device cases. This semantic alternative
   is necessary on modern filesystems; it is not an old-kernel compatibility path.
   Do not use instantaneous reflink when it would skip observable callback or
   cancellation behavior required by the requested API.
3. Map sparse queries and zero/punch-hole operations deliberately; use
   `SEEK_DATA`/`SEEK_HOLE` only with filesystem-aware expectations. Report
   allocated ranges and unsupported operations accurately. Sparse files still
   return zeroes from holes; a successful ioctl is not a readback check.
4. Retain source/destination identity across aliases and detect self-copy. Avoid
   partially replaced destinations where Windows requires failure preservation.

**Validation:** independent byte/hash readback; cross-device and no-reflink
filesystems; cancel at multiple progress points; sparse hole reads and allocated
range checks. Record before/after throughput for retained fast paths.

**Completion items**

- [x] Copy effects, callbacks, cancel and failure cleanup have guest/native evidence.
- [x] Sparse behavior is verified by reads and allocation observations.
- [x] Fast paths retain semantics and have measured benefit.

Execution record
Owner / agent / session: agent session (Claude Code, desktop), 2026-11-14.
Claimed UTC: 2026-11-14T23:00Z (Task 11 [DONE], Task 03 [DONE]).
Starting branch, HEAD and worktree changes: master at 92b12a0, clean.
Dependency evidence checked: Task 11 [DONE] (D260, D261, D263, D264, D266: asynchronous file objects, the Win32 overlapped wrappers, `CancelIo`); Task 03 [DONE] (D230 to D232: the callback bridge; not needed for the progress routine, which kernelbase calls on the copying thread, since the copy loop is guest code); Task 15 (D292 to D296: share and delete rules, the prefix share catalog); D58 (files, volumes, cluster-rounded allocation); D179 (`DeviceIoControl` fails every code); D190 (`CopyFileExW` partial: the progress routine is never called); D89, D92, D95, D97.
Plan: (1) this claim; (2) an observation-only probe fixture `m9_copy_probe` (profile native-windows only) and one native run of it, approved by the user on 2026-11-14 with the probe-first choice; (3) the decision from that evidence, before any implementation code; (4) `sys` wrappers (`copy_file_range`, `fallocate` punch-hole, `SEEK_DATA`/`SEEK_HOLE`, the sparse xattr); (5) the NT layer: `NtFsControlFile` for `FSCTL_SET_SPARSE`, `FSCTL_SET_ZERO_DATA`, `FSCTL_QUERY_ALLOCATED_RANGES` and a minwine-private range-copy control code, the sparse attribute, `FileValidDataLengthInformation`; (6) kernelbase: `CopyFileExW` progress, actions, cancel and cleanup, `CopyFile2` callbacks, `MoveFileWithProgressW`, `DeviceIoControl` over `NtFsControlFile`, `SetFileValidData`; (7) tests (`VecMemory` units, the host fast path on reflink, copy_file_range and cross-device filesystems), a self-checking fixture and case, a native comparison run (its own approval), before/after throughput.
User decisions (2026-11-14): the sparse flag is kept in a minwine-named user xattr on the host file; the fast copy is a minwine-private control code on `NtFsControlFile` (copy_file_range, no new syscall number), with kernelbase keeping the loop so progress and cancel stay between chunks; native evidence comes first from a probe run.
Decision entries: recorded as D302 (`docs/decisions/D302-m9-task-17-copy-progress-and-cancellation-sparse-files-and-the-file-system-control-codes.md`) from runs r1 and r2, before any implementation code; it amends D58, D179 and D190 by header. Index regenerated, `decisions --check` 0 (302 entries; `target/m9/task-17/logs/d302-*.log`). Proposed, not recorded: none. Further decision: D303 (`docs/decisions/D303-m9-task-17-the-volume-reports-sparse-support-copyfile2s-first-chunk-size-and-zeros-written-not-reserved-amends-d302-and-d58.md`; amends D302 and D58 by header), recorded while testing: the virtual volume reports `FILE_SUPPORTS_SPARSE_FILES` (0x46); a `CopyFile2` started chunk reports the file's size when it is under 1 MiB (r1); zeroing an ordinary file and clearing the flag write zero bytes, since `fallocate` reservations count as holes to `SEEK_DATA` on ext4, btrfs and tmpfs (the fixture failed in a btrfs work directory before, `logs/m9-check-1.log`); the empty destination name (123, Windows 3) stays a recorded difference. Index regenerated, `decisions --check` 0 (303 entries).
Scope-ledger rows: the 21 T17 rows (`CopyFileExA/W`, `CopyFile2`, `MoveFileWithProgressA/W`, `DeviceIoControl` in kernel32, kernelbase and the file API sets; `SetFileValidData`; `NtFsControlFile`, `ZwFsControlFile`); rules unchanged.
Probe (step 2): `tests/guest-progs/m9_copy_probe.c` and `tests/conformance/m9_copy_probe/case.txt` (`oracle = no`, profile native-windows only, observe lines only, exit 0). `cargo xtask guest-progs` 0 (`target/m9/task-17/logs/probe-guest-progs.log`; imports KERNEL32 only; `SetFileValidData`, `CreateHardLinkW` and the advapi32 token functions through `GetProcAddress`). Under minwine in a fresh prefix with `--system32 target/guest/system32` it runs to `m9 copy probe: done`, exit 0, 393 lines (`logs/probe-minwine-run.log`): today's behaviour, for the comparison.
Probe run r1 (2026-11-15): run `43651144200` of `m9-inherit-windows` (`programs=m9_copy_probe`) on `windows-2025` (Windows Server 2025 Datacenter, build 10.0.26100.33674, UBR 0x838a), built from 868f47b; `m9_copy_probe.exe` sha256 b30ce961da326877cacae720b7743f10289cd4745b34e60ed3f96b1f59ae2c98 (`build-SHA256SUMS` and `hashes-run.txt` agree); exit 0, 568 lines, `SHA256SUMS` checked. Evidence `docs/m9-evidence/task17-probe-r1-windows/`. It settles the copy, CopyFile2, move, access and error values. Its sparse family is not usable for allocation: each step re-created the file with `CREATE_ALWAYS`, which cleared the sparse attribute, so no zeroed range was ever deallocated. The probe is revised (r2): the sparse family rewrites data through the same handle and reports attributes, allocation and ranges after each step, which opens keep the attribute, copies of a file with holes; five more sharing holders settle the copy's share modes. Under minwine the r2 probe runs to `done`, exit 0 (`logs/probe-r2-minwine-run.log`). A second native run needs the user's approval.
Probe run r2 (2026-11-15, approved by the user): run `43652072571` built from 6eca5ad; `m9_copy_probe.exe` sha256 868d85ccfb68af8212742223b2d251d77ff08c852f8fbcbdeee8bbe4f0bda717 (`build-SHA256SUMS` and `hashes-run.txt` agree); exit 0, 699 lines, `SHA256SUMS` checked. Evidence `docs/m9-evidence/task17-probe-r2-windows/`.
Changed files / exported APIs: `crates/nt-types` (`file::fsctl` codes and constants, `attribute::SPARSE_FILE`, `info_class::FILE_VALID_DATA_LENGTH_INFORMATION`, `STATUS_NOT_A_REPARSE_POINT`); `crates/rtl/src/error.rs` (0xC0000275 to 4390); `crates/sys/src/fs.rs` (`SPARSE_XATTR`, `is_sparse`, `is_sparse_in`, `is_sparse_at`, `set_sparse`, `data_extents` on a second open file description, `write_zeros`, `punch_hole`, `fill_holes`, `copy_range` with `copy_file_range` and a read/write fallback; safe `rustix` calls, no new `unsafe`, no new dependency); `crates/nt-layer/src/fsctl.rs` (new: `serves`, `prepare`, `check`, `execute`, `units`); `pending.rs` (`Operation::Control`, `SourceFile`); `files.rs` (`attributes`/`sizes` take the sparse flag, every attribute query and listing reports it; `event_of`, `mode_of`, `apc_and_port` extracted from `prepare_data`, same order of checks; `FileValidDataLengthInformation`; the volume flags); `lib.rs` (the dispatch arm, the overwrite rule); `vfs.rs` (`stat_sparse`, listings read the xattr); `handles.rs` (`DirEntry::sparse`); `dirnotify.rs` (the inode cache keeps the sparse flag with the metadata); `crates/runtime/src/io.rs` (match arms); guest: `guest-common` `ptr::call9`; kernelbase `copy.rs` (new: the copy engine), `fileops.rs` (`CopyFileExW`, `CopyFile2`, `MoveFileWithProgressW`, `GetCompressedFileSizeW` for sparse files), `volume.rs` (`DeviceIoControl`), `file.rs` (`SetFileValidData`, new export in kernelbase and a kernel32 forwarder); `docs/abi.md` ("M9 file system control codes of files"); `api/status.txt` (`CopyFileExW` and `CopyFile2` tested, `DeviceIoControl` partial with the new comment, `SetFileValidData` partial, `NtFsControlFile` partial with the file codes, `MoveFileWithProgressW` tests), `api/STATUS.md` (`--write`), `docs/m9-api-scope.tsv` (regenerated with `docs/m9-ledger.awk`, `target/m9/task-17/ledger.diff`: the T17 rows only). Tests: `nt_layer::tests::m9_fsctl` (7), `nt_layer::fsctl::tests` (1), `sys::fs::tests` (3 new); fixture `tests/guest-progs/m9_copyfile.c` and case `tests/conformance/m9_copyfile/case.txt` (self-checking, the r1/r2 values; profiles no-display native-windows, release profile no-display until its native run); `tests/guest-progs/m9_copy_bench.c` (the throughput measurement, no case).
Codegraph: all eight tools loaded; 16 calls for Task 17 (explore 8, impact 4: `attributes` (11 symbols: `network_open`, `query_information`, `path_attributes`, `std_query`, `dir_entry`, `query_directory`, `basic`, `dispatch`, `extended_record`, `emit`), `sizes` (11, the same and `standard`, `streams`), `pipes::fs_control` (18: `dispatch`, `handle` and tests), `Target::execute` (17: `IoOp::run`, `NtLayer::run`, `gateway::run`, tests); node 1; status 1). Fallbacks to grep, sed or Read on Rust code, with the reason: the dispatch arms of `lib.rs` and `NtRequest::FsControlFile`'s decoder (enum-variant matches are not call edges); `pending::Operation` match sites across crates (the same); the `nt-types` status table, `info_class` and `attribute` modules and the `rtl` error table (constants at the lines edited); `sys/src/fs.rs` helpers and its test module; `dirnotify.rs` around `remember`/`add_tree`/`extended_record` and `vfs.rs` `list`/`stat` (exact lines being edited); the `nt-layer` test harness (`tests.rs`, `m9_io.rs`, `m4.rs` helpers); kernelbase `base.rs` `err` module, `imports.rs` signatures, `exports.def` positions; the `rustix` 1.1.6 sources in the cargo registry (not indexed).
Probe comparison under minwine (`logs/impl-probe-vs-native-2.diff`): every r2 sparse value matches except the compressed sizes (D302's recorded difference) and the archive bit after `SetFileAttributesW(NORMAL)` (D58); the copy values match except `COPY_FILE_NO_BUFFERING`'s sizes, `CopyFile2`'s message order and the hidden, system and temporary attributes (D302), and the empty destination name (D303); the volume, object-id, retrieval-pointer and volume-dirty codes stay unimplemented (D302 "Not done here"); the hard link and cross-volume cases do not run (no `CreateHardLinkW`; `%TEMP%` on the same drive).
Commands, exit codes and log paths (`target/m9/task-17/logs/`, local): `cargo fmt --all -- --check` 0 (`final-fmt-3.log`); clippy of the 8 host crates `--all-targets -D warnings` 101 then 0 after fixing a `const` array and three test `OpenOptions` (`final-clippy.log`, `final-clippy-3.log`); guest clippy (`ntdll`, `kernelbase`, `kernel32`, `guest-common`) 0; guest `cargo fmt --check` 1, only the pre-existing `guest-common/src/platform.rs`; `timeout 2400 cargo test` of the 8 crates 0, 826 passed (`final-test-all.log`; the affected `sys` and `nt-layer` modules again after the clippy fixes, 0); five runs each of `nt-layer --lib m9_fsctl` and `sys --lib fs::` 0; the same tests with `TMPDIR` on btrfs 0 (`final-test-btrfs.log`; the default temporary directory is tmpfs: both have user xattrs and punch-hole); `check-lints`, `check-nt-layer-deps`, `check-platform-deps`, `check-guest-unsafe` 0; `decisions --check` 0 (303 entries); `api-status --write` 0, `--check` 0, `--strict` 0; `apiset-table --check` 0; `guest-dlls --release` 0, `guest-dlls` 0, `check-guest-binaries` 0, `guest-progs` 0; `m9-check --profile no-display m9_copyfile m9_dirnotify m9_share m9_iocp m9_pipes` 0, all pass; the conformance regression set with `m9_copyfile` 0 (22 ok); `conformance --repeat 5 m9_copyfile` 0.
Benchmark baseline and result (`logs/bench.log`; `m9_copy_bench`: four `CopyFileExW` copies of a 256 MiB file with a progress routine, the last read back; the same debug host binary; "before" is kernelbase built from bdfcc01 (the 64 KiB read/write loop), "after" this change; three runs each, medians): btrfs work directory 2161 to 12166 MiB/s (copy_file_range shares the extents); tmpfs (no reflink, in-kernel copy) 3566 to 5745 MiB/s; btrfs to tmpfs through Z: (cross-device: the host read/write fallback) 3890 to 5938 MiB/s; every copy read back correctly; 1028 routine calls per run after (4 x 257), none before.
Windows evidence: probe runs r1 and r2 (above). Native run of the fixture (2026-11-15, approved by the user): run `43655334574` of `m9-inherit-windows` (`programs=m9_copyfile`) on `windows-2025` (build 10.0.26100.33674, UBR 0x838a), built from 3aaa08d (`source-revision.txt` 3aaa08d62a953c614820595f1415b7cc3fa14aa1); `m9_copyfile.exe` sha256 de49378094731717ae897da7d36ab2f50d7d0398d81536152e83b11a315e55a7 (`build-SHA256SUMS` and `hashes-run.txt` agree); `m9 copyfile: pass`, exit 0, every family ok, with the hard-link self-copy and the cross-volume move (`%TEMP%` on another drive) that minwine skips. Evidence `docs/m9-evidence/task17-r1-windows/` (`SHA256SUMS` checked). Against minwine (`logs/r1-native-vs-minwine.diff`): only observe lines differ (the compressed sizes, D302's recorded difference; `self-link-skipped` and `mv-cross-volume`). The case's `windows-evidence` is `docs/m9-evidence/task17-r1-windows` and its release profiles include native-windows. `m9-check --profile native-windows m9_copyfile` 1 (`logs/m9-check-native.log`): the replay reads an `observation.txt` that the `m9-inherit-windows` workflow does not write; `m9_dirnotify`'s committed evidence fails the same way, so this is the workflow's evidence format, not this task's (owner: Task 05's replay or the workflow, unassigned).
Remaining limitations: D302's "Not done here" and recorded differences, D303's empty-name difference; `NtDeviceIoControlFile` stays `later`; a read or write failure in the middle of a copy deletes the destination (D302's default; no native evidence, no way to provoke one natively).
Finished UTC: 2026-11-15 (the user approved marking it done after native run `43655334574`); final revision: the commit that marks it `[DONE]`, after d293b84.
Native evidence replay (2026-11-15, the user's choice through Task 20's session): `cargo xtask m9-check --profile native-windows` could not replay this task's claimed runs, since the workflow wrote no observation and listed neither its runner nor the exe in `SHA256SUMS`. As Task 08 did, each claimed folder now has its observation written after the run from the folder's files, and `run.ps1` and the claimed exes appended to `SHA256SUMS` (the exe hashes from `hashes-run.txt`, which agrees with `build-SHA256SUMS` where the folder has one); the runner is the one the run used, since each run's revision had one dispatch and the script one committed version: `docs/m9-evidence/task17-r1-windows/` (`m9_copyfile`, workflow `m9-inherit-windows`; `observation.txt`; `run.ps1` from `docs/m9-evidence/task13-windows/run.ps1`, whose only version before 4d5d922 is 5fca252's). The observations say they were written afterwards and are not listed. Replay reads `observation-<case>.txt` before `observation.txt` (D317; test `native_replay_reads_a_per_case_observation_first`). All 14 cases that claim Task 11 to 17 evidence replay as `pass (recorded)`; the files of the runs are unchanged.

### Task 18 [DONE] — Build prefix-backed registry storage with durable concurrency

**Dependencies:** 05. **Primary files:** new safe registry storage/state modules;
sys filesystem durability/locking wrappers; prefix initialization; registry format docs.

**Implementation instructions**

1. Define a new versioned hive format for HKCU, HKLM and the HKCR merged view,
   case-insensitive key/value lookup with preserved spelling, unnamed values,
   types and raw bytes. There is no legacy format migration requirement. Distinguish
   volatile keys from persistent data and define root/user identity within a prefix.
2. Use a locked journal plus atomic checkpoint/rename/fsync contract, or an
   equivalently specified durable design recorded before coding. Document exact
   crash-recovery steps, maximum lengths/sizes and corruption behavior. Never
   silently replace an unreadable hive with an empty one.
3. Coordinate simultaneous writers in separate runtimes, including independent
   roots. Cache validity uses a generation/change sequence; file notifications
   alone are insufficient for transaction ordering. No permanent registry-server
   process and no unrelated NT requests routed over IPC.
4. Seed only original, documented defaults needed by manifests/COM/audio/paths;
   list their provenance. Keep runtime registry updates and fixtures separate.
   Define key deletion while handles remain open, flush and notification hooks.

**Validation:** round-trip all value types/Unicode names; truncated/corrupt
journal recovery, crash injection before/after rename/fsync, two-writer tests,
reopen in another process and independent on-disk inspection.

**Completion items**

- [x] Registry format, crash recovery and prefix lifetime are specified and tested (D304, `docs/registry.md`; `registry::tests` 23, `crates/registry/tests/prefix.rs` 5: every crash point, torn and lost tails, corruption refused with files untouched, creation stopped halfway, an independent decoder of the documented bytes).
- [x] Independent processes observe committed writes without lost updates (`independent_writers_lose_no_update_and_another_process_reads_them`: three processes, 900 read-modify-write increments with checkpoints under each other, 600 named values, a fourth process reads them; `a_writer_killed_at_any_moment_leaves_no_lock_and_no_lost_commit`).
- [x] No registry success depends solely on a local mutable cache (a commit returns only after its record is appended under the hive's exclusive lock, against the state caught up under that lock; a read checks the shared sequence and catches up first; a failed commit reloads from the files: `a_failed_commit_changes_nothing_and_an_empty_one_writes_nothing`).

Execution record
Owner / agent / session: agent session (Claude Code, desktop), 2026-11-15.
Claimed UTC: 2026-11-15T08:48Z (Task 05 [DONE]).
Starting branch, HEAD and worktree changes: master at 1a4d415, clean.
Dependency evidence checked: Task 05 [DONE] (D241: the `unit-mock` profile and `m9-check`); D97 (the persistent prefix), D223 and D273 (registry state coordinates per prefix, independent roots included), D272/D293/D295 (the prefix-wide OFD-lock liveness and shared-map precedent of the share catalog), D89, D92.
User decisions (2026-11-15, before any code): commits are written to the journal under the lock and flushed lazily as Windows does (on `NtFlushKey`, at checkpoints and at process exit), not fsync'd per commit; volatile keys live until the host reboots (the kernel boot id); the storage is a new safe crate `crates/registry`; the hives are seeded with the documented root skeleton, the emulated version values and the prefix user's identity (a random per-prefix SID), with versioned seeds later tasks extend.
Scope-ledger rows: none (the matrix gives Task 18 0 rows; the key APIs are Task 19's).
Decision entries: recorded as D304 (`docs/decisions/D304-m9-task-18-prefix-registry-storage-hive-files-journal-checkpoints-and-cross-process-commits.md`) before any implementation code; index regenerated, `decisions --check` 0 (304 entries). Proposed, not recorded: none.
Changed files / exported APIs: new crate `crates/registry` (`forbid(unsafe)`, depends on `sys` and `rtl`; no new external dependency): `lib.rs` (`HiveKind`, `Error`, `limits`, `filetime_now`, `utf16`), `tree.rs` (`Tree`, `Key`, `Value`, `Op`, `Change`, `ChangeKind`, upcase folding through `rtl::case::upcase`, volatile pruning), `format.rs` (checkpoint, journal header and records, version 1), `crc.rs` (CRC-32C), `hive.rs` (`Hive`: `read`, `write`, `flush`, `sequence`, `changes_since`, `change_counter`, `wait_change`; `Txn`; catch-up, checkpoint, recovery), `store.rs` (`Store::{open, create_if_missing, sid, hive, dir}`, `registry/shared`, creation, `boot_id`), `seed.rs` (level 1 with sources), `testing.rs` (crash points, checkpoint threshold); `crates/sys/src/shm.rs` (`ofd_wait`, the blocking OFD range lock, and its test); `crates/cli/src/prefix.rs` (`Prefix::new` creates the store when missing, non-fatally; the concurrent set-up test checks one store and the seeded profile); `xtask/src/m9check.rs` (`UNIT_PACKAGES` adds `registry`); workspace `Cargo.toml`, `Cargo.lock`, `crates/cli/Cargo.toml`; docs: new `docs/registry.md` (format, rules, seed provenance), `README.md`, `claude.md` ("Where code goes"), `docs/plan.md` §3, `docs/status.md`. No guest code, syscall number, export, `api/status.txt` row or ABI changed.
Codegraph: explore 2 (the share catalog, `SharedMap` and OFD helpers; `Vfs`, `Prefix`, `configure`), node 3 (`shm.rs` and `fs.rs` symbol maps, `shm.rs` 176–365), search 2 (`crc32`: none in the workspace; `upcase`: `rtl::case::upcase`), impact 1 (`Prefix::new`: 3 symbols, itself and its two tests). Fallbacks to grep, sed or Read on Rust code, with the reason: `crates/nt-layer/tests/share_prefix.rs` (the re-exec harness pattern, a test file read whole), `crates/rtl/src/case.rs` head and `lib.rs` module list (exact lines), the `shm.rs` test module and the `prefix.rs` test module (exact lines being edited), `xtask/src/{checks,m9check,bench}.rs` greps for crate lists and the failing bench assertion (constants and a test body).
Commands, exit codes and log paths (`target/m9/task-18/logs/`, local): `cargo test -p sys --lib shm::` 0 (9); `cargo test -p registry` 0 (23 + 5; `unit-2.log`, `it-1.log`), five repeats 0 (`repeat-5.log`), again with `TMPDIR` on btrfs 0 (`test-btrfs.log`; the default is tmpfs); `cargo test -p cli --bin minwine prefix` 0 (3); `cargo fmt --all -- --check` 0; `cargo clippy -p registry -p sys -p cli -p xtask --all-targets -- -D warnings` 101 twice, then 0 (`clippy-3.log`); `check-lints`, `check-nt-layer-deps`, `check-platform-deps` 0; `api-status --check --strict` 0; `apiset-table --check` 0; `decisions --check` 0; `timeout 3000 cargo xtask ci --without-math-reference` 1 (`ci.log`): its `cargo test --workspace` fails only `xtask` `bench::tests::validates_checked_in_manifest_and_unready_work` (expects 11 ready workloads, `tests/bench/manifest.txt` has 14 since Task 15's workloads, 6ba7d40; neither file changed here); `cargo test --workspace --no-fail-fast` 101 with that one failure, every other binary ok (60 results, 1,104 tests; `test-workspace.log`); `m9-check --profile unit-mock` 1 for the same xtask test, `unit:registry`, `unit:nt-layer`, `unit:platform` pass (`m9-check-unit-mock.log`); `minwine run --prefix <fresh> --system32 target/guest/system32 hello.exe` 0, stdout unchanged, the store created (`registry/` with `shared`, three `.hive` and `.log`), a second run 0 (`e2e-run.log`); `conformance hello k32_basics k32_more m9_share m9_copyfile` 0 (`conformance.log`).
Windows / compositor / hardware evidence: none needed for storage (profile unit-mock). The seed values marked "to be compared natively" in `docs/registry.md` (the version values, `ProfilesDirectory`, `Select`) are compared by Task 19's `m9_registry` native fixture, as are the subkey and value orders and the parent's last write time on a subkey change.
Benchmark baseline and result: not applicable (no existing path changed; the store is reached by no program until Task 19).
Remaining limitations / follow-up owners: value data over 64 MiB is refused (Windows: available memory; D304); HKCR precedence, link resolution, statuses, handles and notification filters are Task 19's; the pre-existing xtask bench test failure above is unowned.
Native evidence (user, 2026-11-15): no native run for this task. The storage has no Windows counterpart, and the Windows facts D304 assumes (subkey and value order, the parent's last write time, the name and size limits, the volatile-child error, the seeded layout) are compared when minwine can run the same fixture, in Task 19's `m9_registry`.
Finished UTC: 2026-11-15 (the user approved marking it done); final revision: the commit that marks it `[DONE]`, after 1a4d415.

### Task 19 [DONE] — Implement NT registry APIs and the advapi32 facade

**Dependencies:** 06, 18. **Primary files:** new NT registry objects/handlers;
nt-types/nt-abi/ntdll; new `guest-dlls/advapi32`; API-set/import/base tables.

**Implementation instructions**

1. Implement the exact `Nt*Key`/`Zw*Key` and `Reg*` rows assigned by Task 01:
   create/open/close/delete/enumerate/query/set values, query metadata, flush,
   notification and required tree/helper APIs. Do not pull all of advapi32's
   services/security/event-log API into this task accidentally.
2. Preserve access masks, reserved parameters, REG_* type payloads, byte-vs-char
   sizes, enumeration indices, buffer-too-small copy behavior and Win32 status
   returns. ANSI conversion uses the selected guest ACP; WCHAR data may contain
   embedded NULs and REG_MULTI_SZ requires exact terminator handling.
3. Implement predefined pseudo-key handling and HKCR precedence. Define the
   64-bit view; unsupported WOW64 view requests must follow an explicit Windows
   contract rather than alias an arbitrary host directory.
4. Hook change notification to waitable state, with one-shot/rearm semantics and
   handle-close cancellation. Use sys guarded memory, owned key references and
   existing integer handle rules. Register only supported API-set contracts.

**Validation:** native self-checking registry fixture and a second runtime
observing persistence/notifications; bad rights/types/lengths; delete-open-key,
default values and ANSI/Unicode enumeration.

**Completion items**

- [x] Application registry operations are backed by durable prefix data (the NT key calls over D304's store; loaded hives over their regf files, written back at flush, unload and exit; `nt_layer::tests::m9_registry`, `another_process_s_commits_are_seen_and_complete_requests`, `conformance:m9_registry`'s notify family with a child process).
- [x] Return/copy-size/access and notification behavior have Windows evidence (probe runs r3 to r6, D305 to D309; the self-checking `m9_registry` passes natively in run r8, `docs/m9-evidence/task19-registry-r8-windows`, and under minwine).
- [x] advapi32 build/ABI/coverage entries distinguish registry from unimplemented families (advapi32 exports the 76 registry rows only; its other families stay unexported and bind to D54's thunks; `GUEST_DLLS`, `docs/abi.md`, `api/status.txt`, the ledger).

Execution record
Owner / agent / session: agent session (Claude Code, desktop), 2026-11-15, continuing from Task 18.
Claimed UTC: 2026-11-15 (Task 06 [DONE], Task 18 [DONE]).
Starting branch, HEAD and worktree changes: master at 76dccde, clean.
Dependency evidence checked: Task 18 [DONE] (D304: `crates/registry`, the prefix store, its change counter and flush hooks; the Windows facts it assumes are compared here); Task 06 [DONE] (the unified wait contract); Tasks 09 to 12 and 16 (pending requests, the reactor, completion ports, the directory-notify model for `NtNotifyChangeKey`); D89, D92, D97, D223, D273.
User decisions (2026-11-15, before any code): the whole ledger of the task, the hive-file family included (a reader and writer of Windows' regf format for save, load, restore, replace and application hives); a minwine process acts as an elevated administrator (access masks are validated per handle, no ACL denies; key security descriptors are stored and returned); `KEY_WOW64_32KEY` redirects as Windows does for the keys it documents as redirected; native evidence first, from an observation-only probe run through `gh` with the user's approval per run (Task 17's pattern), then the implementation, then the self-checking fixture natively and under minwine.
Scope-ledger rows: the 245 T19 rows (`registry-nt` 58 in ntdll; `registry-win32` 76 in advapi32 and 111 in the registry and downlevel-advapi32 API sets), all `M9-bounded`, target `later` until Task 47.
Probe (step 1): `tests/guest-progs/m9_registry_probe.c` and `tests/conformance/m9_registry_probe/case.txt` (`oracle = no`, profile native-windows only, observe lines only, exit 0); kernel32-only level linking llvm-mingw's `advapi32` and `ntdll` import libraries, with the functions Wine lacks resolved through `GetProcAddress`. Families: env, layout, order, lastwrite, limits, volatile (and link keys), deleted, access, buffers, ansi, default (and the Win 3.1 functions), predef (HKCR, predefined handles, override, connect), wow64, notify, nt, tree, security, hive (save in each format with hex dumps, application hives, load/unload, restore, replace), misc. Every key it makes is under `HKCU\Software\mwprobe-<pid>` or `HKLM\SOFTWARE\mwprobe-<pid>`. `cargo xtask guest-progs` 0 (`target/m9/task-19/logs/probe-build-8.log`); a smoke run under the local Wine 11.21 (not evidence; only that it runs to `done` without a fault) exit 0, 3,302 lines (`logs/probe-wine.log`), after making four calls Wine lacks dynamic and two bad-pointer cases safe (`(PVOID)1` became a valid misaligned buffer; the NULL size of `RegGetKeySecurity` was dropped). A native run needs the user's approval.
Probe run r1 (2026-11-15, approved by the user): run `43700954994` of `m9-inherit-windows` (`programs=m9_registry_probe`) built from a974a48; the build job passed and the binary hashes were checked, then the run step hung past `run.ps1`'s 300 s kill; cancelled at the user's request after about 20 minutes, which skipped the evidence steps: no output, no job log (`target/m9/task-19/logs/run-r1-*`). Probe r2: each family runs in its own thread after an `observe begin-<family>` line, at most 60 s, and the probe stops at the first family that does not end; no 100 MiB value; the own-name `RegConnectRegistry` cases are a last family. The workflow's run step gets `timeout-minutes: 12`, so a step that hangs ends and its outputs are still hashed and kept. Under the local Wine, r2 runs to `done` (3,321 lines, `logs/probe-r2-wine.log`).
Probe run r2 (2026-11-15, approved by the user): run `43703196297` built from 0ca179f; the run step hung again, and its own 12-minute timeout never fired either (no live log): the runner agent itself had stopped, which is read as the whole machine's registry wedged by one of the probe's calls; cancelled at the user's request, no output. Probe r3 (the user's choice of a split): `tests/guest-progs/regprobe.h` holds the shared helpers and the bounded family runner; `m9_registry_probe` keeps every family except the hive-file one, `NtCompressKey`, `NtCompactKeys` and data over 4 MiB, which move to `tests/guest-progs/m9_registry_hive_probe.c` (case `m9_registry_hive_probe`, native-windows only), eight steps from the least risky (values, save, app, restore, load, compact, replace, busy-root), run in a separate native run after the main probe's evidence is in. Under the local Wine both run to `done` (890 and 2,444 lines, `logs/*-r3-wine.log`).
Probe run r3 (2026-11-15, approved by the user): run `43705079141` of `m9-inherit-windows` (`programs=m9_registry_probe`) on `windows-2025` (Windows Server 2025 Datacenter, build 10.0.26100.33674, 24H2), built from 5beaf0f; `m9_registry_probe.exe` sha256 8c6cb18565ca03851f0dbbd1beeb080682d2b1ead9b6b7affccaf0fe1b5f4c1e (`build-SHA256SUMS` and `hashes-run.txt` agree); exit 0, 938 lines, all 19 families done in 10 s, `SHA256SUMS` checked. Evidence `docs/m9-evidence/task19-probe-r3-windows/`. So the hang of r1 and r2 was in what moved to the hive probe. What it settles (decisions to record from it): the folding differs from `rtl::case::upcase` for U+0131, U+03C2 and U+01C5 (each its own key); subkeys enumerate persistent ones by upcased name, then volatile ones; values keep creation order, a replace keeps place and spelling; the parent's last write time moves on a subkey's create, delete and rename, not on its values, and a renamed key's own does not move; re-setting identical data moves nothing; a key name is 1 to 256 units (257: `STATUS_INVALID_PARAMETER`), a value name up to 16,383; depth counts the full path from `\REGISTRY` (512 components); empty path components are skipped, a leading `\` is `ERROR_BAD_PATHNAME`; `RegQueryInfoKey` maxima are high-water marks; links from a user hive into the machine hive are refused, a link key takes only `SymbolicLinkValue` as `REG_LINK`; deleting a deleted key succeeds, other calls on it are `STATUS_KEY_DELETED`; zero access and undefined bits are `STATUS_ACCESS_DENIED`, the generic mapping is read 0x20019, write 0x20006, execute 0x20039, all 0xF003F, WOW64 bits are stripped, a duplicate cannot add rights, relative opens and creates do not need the parent handle's access; the NT information classes' layouts, `BUFFER_TOO_SMALL` below the fixed part and `BUFFER_OVERFLOW` with a partial copy above it; `RegQueryValueEx` copies nothing on `ERROR_MORE_DATA`; the A functions' sizes; HKCR opens the user half when it exists, merges values and subkeys, creates new subkeys in the machine half; the WOW64 redirections probed; `NtNotifyChangeKey` returns `STATUS_PENDING`, completes with `STATUS_NOTIFY_ENUM_DIR` (0x10C) and with `STATUS_NOTIFY_CLEANUP` at close; new keys' security (owner Administrators, the user's primary group, inherited OI/CI ACEs). Its notification cases after the first are not usable (one handle for all: changes between cases completed the next request at once), and the cleanup left the HKCU tree on the runner (a link key under it). Probes for run r4: `m9_registry_probe2` (the upcase table, notification case by case with queued changes, mixed volatile order, HKCR merging with names in both halves, full-information offsets, a renamed key's time, waiting on a key) and the hive probe split into part A (`m9_registry_hive_probe`: values, save, app, restore) and part B (`m9_registry_hive_probe_b`: save, load, compact, replace, busy-root), each in its own run; all three run to `done` under the local Wine (`logs/*-r4-wine.log`).
Probe runs r4 (2026-11-15, approved by the user, in parallel, both built from e72fb27 on `windows-2025` build 10.0.26100.33674): run `43706208473` (`m9_registry_probe2`, sha256 703f2346e16cbdab34df4316743efb2d9b27a7410605f6e5da52b2014d6edcc6) exit 0, 179 lines, every family done; run `43706215394` (`m9_registry_hive_probe`, part A, sha256 e2f4b2e1f525cf7e0d9689ce6e1da23de05e7553f621e32c939888dbdfe735a6) exit 0, 952 lines, every step done; hashes agree with the builds, `SHA256SUMS` checked. Evidence `docs/m9-evidence/task19-probe2-r1-windows/` and `docs/m9-evidence/task19-hive-a-r1-windows/`. Part A ran in 15 s: the wedge is in part B's steps. What they add: Windows' `RtlUpcaseUnicodeChar` table (973 changed units); each notification filter's triggers (`LAST_SET`: setting or deleting a value, a rename of the watched key, subkey values only with a subtree; not identical re-sets, subkey creates, deletes or renames, write times, user flags or DACLs; `NAME`: subkey creates, deletes and renames, volatile ones too; `SECURITY`: a DACL; `ATTRIBUTES`: none of those tried); changes after a completion are queued per handle and complete the next request at once, whatever its filter; `NtNotifyChangeMultipleKeys` takes one subordinate in another hive; volatile subkeys after the persistent ones confirmed; HKCR merging is in the Win32 layer (the NT calls on an HKCR handle see the user key only; `RegEnumValue` and `RegQueryInfoKey` see both halves merged and sorted); new subkeys through HKCR go to the machine half even below a key only the user half has; `KeyValueFullInformation`'s data offset is aligned to 8, `KeyNodeInformation`'s class offset to 4; user flags move the last write time; `SYNCHRONIZE` cannot be granted on a key; data of 64 MiB + 1 is accepted; `RegSaveKey` needs `SeBackupPrivilege` enabled (1314 without), leaves volatile keys out, refuses an existing file (183), `REG_NO_COMPRESSION` alone and other flags (87); saved hives of the standard and latest formats (45,056 bytes) and a new application hive (8,192 bytes) dumped in full; an application hive is mounted at `\REGISTRY\A\{GUID}`, a second `REG_PROCESS_APPKEY` load is a sharing violation (32), a file that is not a hive is 1016; `RegRestoreKey` replaces the key's contents.
Probe run r5 (2026-11-15, approved by the user): run `43706554804` (`m9_registry_hive_probe_b`, part B: save, then load, compact, replace and busy-root in one program), built from 0f5329a; the run step hung past every bound, as r1 and r2 did: the wedge is in one of part B's four steps. Part B is split into `m9_registry_hive_probe_b1` to `_b4` (each: save, then one step, built from `m9_registry_hive_probe.c` with `PART_B` 1 to 4), for four parallel runs; all four run to `done` under the local Wine (`logs/b*-wine.log`).
Probe runs r6 (2026-11-15, approved by the user, four in parallel, built from bf43b61 on `windows-2025` build 26100.33674): `43707396597` (b1, load) exit 0, 900 lines; `43707401993` (b2, compact) exit 0, 892 lines; `43707413878` (b4, busy-root) exit 0, 895 lines; each in under 20 s, hashes agree with the builds, `SHA256SUMS` checked; evidence `docs/m9-evidence/task19-hive-b{1,2,4}-r1-windows/`. `43707407872` (b3: `RegReplaceKey` of a hive loaded under HKLM) hung like r1, r2 and r5 and was cancelled: `RegReplaceKey` on a loaded hive is what wedged those runs, and its behaviour is not measurable on these runners (D308). What r6 adds: `RegLoadKey` mounts below `\REGISTRY\MACHINE` (below HKCU, nested, or unloading `SOFTWARE`: 5); `NtQueryOpenSubKeys` of a loaded root with one handle open counts 2; a second unload is 87; with a handle open in the hive, unloading it and deleting its root are 5, `NtCompressKey` of the root succeeds, the unload succeeds once it is closed; `NtCompressKey` of a key that is not a root is `STATUS_INVALID_PARAMETER`, `NtCompactKeys` succeeds.
Decision entries: recorded from runs r3 to r6, before the NT layer's code: D305 (`docs/decisions/D305-m9-task-19-nt-registry-keys-names-access-and-information-classes-amends-d304.md`, amends D304), D306 (`docs/decisions/D306-m9-task-19-registry-change-notification.md`, amends D304), D307 (`docs/decisions/D307-m9-task-19-the-win32-registry-functions-advapi32-predefined-keys-and-hkcr.md`), D308 (`docs/decisions/D308-m9-task-19-hive-files-regf-save-load-restore-replace-and-application-hives.md`), D309 (`docs/decisions/D309-m9-task-19-rtlupcaseunicodechar-is-windows-measured-table.md`); D304's header amended; index regenerated, `decisions --check` 0 (309 entries).

Implementation (2026-11-15), in four local commits after 26dfc32: 11ebda3 (the NT layer: `crates/nt-layer/src/registry/` with path resolution, links and trust, the 32-bit view (`wow64.rs`), the information classes (`info.rs`), key security (`security.rs`), notification (`notify.rs`) and the key calls (`calls.rs`); `crates/nt-abi/src/registry.rs`; the gateway's `minwine-registry` watcher thread; the runtime's APC pinning for the two notify calls); ebdaa3b (`crates/registry/src/regf.rs`, a reader and writer of regf 1.3 and 1.5 checked against the native evidence bytes, and `crates/nt-layer/src/registry/hivefile.rs`: save, load and application hives, unload (deferred with an event), restore, replace (swapped at unload), compress, compact, open-subkey counts; loaded hives written back at flush, unload and process exit); 6697186 (ntdll stubs 108 to 136 and their `Zw` aliases; the synchronous notify wait in ntdll); and 92505b6: kernelbase `registry.rs` and `registry_a.rs` (46 exports: the 45 `api-ms-win-core-registry-l1` functions and `RegOverridePredefKey`), the new guest DLL `advapi32` (base 0x3FF8_0900_0000, imports ntdll and kernelbase; 46 forwarders to kernelbase and the 30 l2 functions), `xtask/src/checks.rs` `GUEST_DLLS`, `docs/abi.md` (calls 108 to 138, the base table, "M9 registry calls"), `docs/registry.md` (the level-2 seeds, now with `Hardware Profiles\0001\Software` and `\System`, which Windows' HKCC has), `README.md`.
Deviation from D307's DLL split: `RegOverridePredefKey` (an l2 function) is in kernelbase, with advapi32 forwarding to it, because the predefined-key table it changes is kernelbase's and our guest DLLs share no state except through exports. A program sees the same function through advapi32; only `GetProcAddress(kernelbase, "RegOverridePredefKey")` differs from Windows.
Tests: `nt_layer::tests::m9_registry` (9 tests: names and argument errors, values and classes, access and deleted keys, links and the 32-bit view, notification, another process's commits, security, hive files, application hives); `registry` 33 unit tests and 5 multi-process tests (regf included); `rtl` upcase against the evidence; the self-checking fixture `tests/guest-progs/m9_registry.c` (case `conformance:m9_registry`, profiles no-display and native-windows), 13 families whose every expected value is one runs r3 to r6 printed; under minwine `m9 registry: pass`, exit 0, 5 of 5 repeats (`cargo xtask conformance --repeat 5 m9_registry`). Its native run needs the user's approval; until then the rows stay `partial`.
Ledger (`docs/m9-api-scope.tsv`, regenerated with `docs/m9-ledger.awk`): the 245 T19 rows move from `missing` to `partial`; 46 new kernelbase rows (`noref`) are T19's through `docs/m9-scope-rules.tsv`'s `registry-win32` rule, now naming kernelbase as Task 16's and Task 07's rules do; T19 owns 291 rows. `api/scope.txt` gains `plan kernelbase.dll Reg* later`, but the 46 kernelbase rows still read `unplanned` (disposition `M9-bounded`, as the advapi32 rows): the generator lowercases a plan's name pattern and not the name it matches (`plan_target`), unlike `xtask/src/coverage.rs`, so a mixed-case plan line never matches a noref row. Fixing it moves 34 rows of other tasks as well, so it is left to its own change. `api/status.txt`: 58 ntdll rows, 46 kernelbase rows and 30 advapi32 rows, all `partial`; `api/STATUS.md` regenerated.
Remaining limitations: `RegReplaceKey`'s behaviour is unmeasured (D308); the performance keys' data is not provided (D307); a remote registry is `ERROR_BAD_NETPATH` (D307); `RegSaveKey` succeeds without enabled privileges (D307); the native comparison of `m9_registry` is pending the user's approval.
Native run r7 (2026-11-15, the user's standing approval of workflow runs): run `43713932808` of `m9-inherit-windows` (`programs=m9_registry`) built from 92505b6 on `windows-2025` build 10.0.26100.33674; `m9_registry.exe` sha256 32bb2676fb3d4e6fe7a6b0481769eda9f803daa4c1c8d1ef4255bbcc73fb6a0a (build and run hashes agree, `SHA256SUMS` checked); exit 3, ten of thirteen families ok; evidence `docs/m9-evidence/task19-registry-r7-windows/`. The three differences were minwine's or the fixture's, and are fixed in 34af2ea: `RegQueryValueExA` of odd-length UTF-16 data drops the odd byte and adds no NUL (3 bytes: 1; r3's 5 bytes: 2), where kernelbase added one; `RegSaveKeyEx` creates the file before it checks the flags, so a refused call leaves an empty file and the next save to it is `ERROR_ALREADY_EXISTS` (kernelbase now does the same); `NtUnloadKey` with a handle open in the hive is `STATUS_CANNOT_DELETE` (r6 saw only its Win32 5), where the NT layer returned `STATUS_ACCESS_DENIED`. These refine D307 and D308 in details they left open; no decision body changes.
Native run r8 (2026-11-15): run `43714784138` built from 34af2ea; `m9_registry.exe` sha256 cfce20b9f643e0aba55b05afe899b3726de34a77b1981bf8bc8741c2407d99b3 (hashes agree, `SHA256SUMS` checked); "m9 registry: pass", exit 0, every family ok; `observe seed-major-version 10`, `seed-select-current 0` with value 1, as the seeds have them (D304). Evidence `docs/m9-evidence/task19-registry-r8-windows/`; the case claims it (`windows-evidence`). Under minwine the same fixture passes (`cargo xtask conformance --repeat 3 m9_registry`: 3 of 3). The full conformance run (cases up to M8) at 92505b6: 145 ok, none failed. The status rows stay `partial`, as every M9 task's do; promotion is Task 47's.
Native evidence replay (2026-11-15): the `m9-inherit-windows` workflow wrote no `observation.txt` and listed neither its runner nor the exe in `SHA256SUMS`, so `cargo xtask m9-check --profile native-windows` could not replay its runs (D241). The workflow now does: `docs/m9-evidence/task13-windows/run.ps1` writes one folder per program, `evidence/<program>/`, with a copy of itself, the build job's `SHA256SUMS`, revision and imports, and an `observation.txt` (`minwine-m9-observation/1`) naming the case after the program; the hash step writes each folder's `SHA256SUMS` with the exe's line from the build job (the exe is `not-retained`). For the run already claimed, as Task 08 did (the user's choice, 2026-11-15, through Task 20's session): `observation.txt` written after the run from the folder's files, and `run.ps1` (copied from `docs/m9-evidence/task13-windows/run.ps1`, byte-identical from 5fca252 to the revision built) and the exe's line (from `build-SHA256SUMS`) appended to `SHA256SUMS`; the observation says so and is itself not listed. `cargo xtask m9-check --profile native-windows m9_registry m9_actctx` passes (`m9_registry: pass (recorded)`).
Workflow check run (2026-11-15, the user's choice through Task 20's session): run `43743404601` of `m9-inherit-windows` (`programs=m9_registry m9_actctx`), built from 4d5d922 on `windows-2025` build 10.0.26100.33674; `m9_registry.exe` sha256 8bf1708c5f1dc6ae1389dbb2f7c0e54375688a7d060c67f6c048482837c2e048; "m9 registry: pass", exit 0, stdout byte-identical to r8's. Evidence `docs/m9-evidence/task19-registry-r9-windows/`, filed as the workflow wrote it (its `observation.txt` and `SHA256SUMS` are the run's own; its `run.ps1` copy differs from the repository's only by the CRLF line ends of the Windows checkout); `cargo xtask m9-check --profile native-windows --evidence docs/m9-evidence/task19-registry-r9-windows m9_registry` passes. The case still claims r8.
Benchmark workloads (the user's request, independent of this task's completion): 037cd16 and 78185ed add eleven common workloads to `tests/bench/manifest.txt`, four of the registry (`registry-query`, `registry-set`, `registry-enum`, `registry-hkcr`, which may import advapi32) and seven of paths games use (`wait-multiple`, `iocp-read`, `threadpool-work`, `sleep-1ms`, `virtual-alloc-free`, `directory-list`, `load-library-loaded`); the manifest test now counts the 25 ready workloads, which also ends its earlier failure (it expected 11).
### Task 20 [DONE] — Parse manifests and implement activation-context startup behavior

**Dependencies:** 05, 19. **Primary files:** `crates/pe`, `crates/loader`;
runtime module/process startup; kernelbase version/resource APIs;
new activation-context state and guest exports; manifest fixtures.

**Implementation instructions**

1. Parse supported embedded/external application and DLL manifests with bounded,
   namespace-aware XML handling. Record any parser dependency. Implement resource
   selection and documented precedence; reject malformed, recursive or oversized
   inputs with explicit errors. Do not fetch external XML entities or assemblies.
2. Extract supportedOS, activeCodePage, DPI-awareness and needed assembly/COM
   redirection data. Apply settings before guest DLL initialization where
   observable. The emulated base OS remains the documented Windows version;
   manifested GetVersion/VerifyVersionInfo follow D59 and native evidence.
3. Implement activation-context create/activate/deactivate/query/addref/release
   APIs in the ledger, per-thread stacks/cookies, inherited defaults and loader
   lookup integration. Guest callbacks must observe the correct active context;
   out-of-order deactivation and stale handles have defined errors.
4. Implement only specified side-by-side resolution, in-process COM registration
   and resource redirection. Unsupported assembly identities fail visibly and
   remain partial. Avoid pretending a manifest's presence means full SxS support.

**Validation:** Windows fixture matrix for no manifest vs supportedOS, ACP,
DPI and activation cookies; malformed XML/PE resources; thread/callback context
isolation; existing loader/TLS/resource cases; required PE fuzz run after parser changes.

**Completion items**

- [x] Manifest-sensitive version/encoding/DPI state is applied at the correct time (the process manifest is compiled on the host and named by the PEB before ntdll's attach; the version answer and the ANSI code page follow it, DPI settings are kept for Task 25, D314; `conformance:m9_actctx`'s process family, native run r2 and minwine).
- [x] Activation stack, lifetime and supported resolution paths have conformance tests (`conformance:m9_actctx`'s create, query, stack, lifetime, find and threads families pass natively in run r2, `docs/m9-evidence/task20-actctx-r2-windows`, and under minwine 3 of 3).
- [x] Unsupported SxS behavior and parser limits remain explicit (D313's refusals and limits, D316's resolution bounds and fail-closed comctl32, D315's DLL-manifest limitation; every row `partial`).

Execution record
Owner / agent / session: agent session (Claude Code, desktop), 2026-11-15, after Task 19.
Claimed UTC: 2026-11-15 (Task 05 [DONE], Task 19 [DONE]).
Starting branch, HEAD and worktree changes: master at e2fe324; the worktree holds other sessions' uncommitted changes (nt-layer files and locks, gateway, sys, runtime dispatch and io, D92, D95, D106, D255, D302, D312), none of them Task 20's.
Dependency evidence checked: Task 05 [DONE] (D241: profiles, `native-windows` replay of `docs/m9-evidence/`); Task 19 [DONE] (D304 to D309: the registry Task 21's COM lookup falls back to); D9, D59 (every program sees 6.2.9200 today because no manifest is read: this task amends it), D48 (ANSI code page 1252), D196 and D197 (resource and version functions), D21, D54, D89.
User decisions (2026-11-15, before any code): manifests are parsed with the `xmlity` crate (0.0.9, MIT OR Apache-2.0, with its quick-xml backend `xmlity-quick-xml`); it is std-only, so parsing runs on the host: the exe's manifest at process start, before ntdll's attach, and `CreateActCtx` with an arbitrary manifest through a private NT call (a decision entry and the dependency review come before the code); side-by-side resolution uses a minimal built-in assembly store in the prefix for the identities Windows 10 ships in the box (Microsoft.Windows.Common-Controls 6.0), resolving to System32's DLLs, and any other missing identity fails the start as Windows does, the rows staying partial; `activeCodePage` is applied now (GetACP and every place that hard-codes 1252), DPI awareness is parsed and kept in the process state for Task 25, which owns every DPI query row; native runs of `m9-inherit-windows` for this task's probes and fixtures have the user's standing approval in this session, pushes of this task's commits included.
Scope-ledger rows: the 22 T20 rows (12 kernel32, 10 ntdll), `missing`. The `actctx` rule in `docs/m9-scope-rules.tsv` names `api-ms-win-core-sxs-*`, which does not exist in `api/apiset.txt`: Windows' contracts are `api-ms-win-core-sidebyside-l1-1-0` (kernelbase) and `api-ms-win-core-sidebyside-ansi-l1-1-0` (kernel32), so their 13 rows read `POST`; to be corrected with the ledger regeneration.
Parser, changed (2026-11-15, the user's call after comparing the no_std options, before any code): `xmlparser` (0.13.6, MIT OR Apache-2.0, `#![no_std]`, a zero-allocation pull tokenizer that expands and fetches no entities) replaces xmlity, which is std-only and would have needed a private NT call for `CreateActCtx`. The namespace resolution and the limits (size, depth, attribute and element counts) are ours, in a no_std crate shared by the host, which reads the exe's manifest at process start, and by ntdll/kernelbase, which parse `CreateActCtx`'s manifests in the guest; no new NT call and no guest allocator. Forking xmlity to no_std was weighed and rejected: its core needs `alloc`, its quick-xml backend is std-bound, and the guest DLLs have no global allocator.
Probe (step 1): `tests/guest-progs/m9_actctx_probe.c`, case `m9_actctx_probe` (`oracle = no`, native-windows only, observe lines only, exit 0). It needs no toolchain change: the parent copies itself once per manifest variant into a fresh temporary directory, gives each copy an external `<exe>.manifest` or an RT_MANIFEST resource added with `UpdateResource`, and starts it as `child <variant>` on a pipe; then the activation-context calls run in-process, each family in a bounded thread. A smoke run under the local Wine 11.21 (not evidence) runs to `done` after two calls Wine faults on were put in `__try` (`logs/probe-r1-wine.log`).
Probe run r1 (2026-11-15, standing approval): run `43726021476` of `m9-inherit-windows` (`programs=m9_actctx_probe`) on `windows-2025` (Windows Server 2025 Datacenter, build 10.0.26100.33674, 24H2), built from 9235d3d; `m9_actctx_probe.exe` sha256 1918593084f4eed8470e4609541b9b71e9ccf9f7425692a8f76c8ce2b8ecfb9a (build and run hashes agree, `SHA256SUMS` checked); 1,930 lines, then `STATUS_ACCESS_VIOLATION` in the lifetime family: the probe released a context's last reference while it was active, and the next query of it faulted, so an activation holds no reference. Evidence `docs/m9-evidence/task20-actctx-probe-r1-windows/`. What it settles: supportedOS none, Vista, 7 or 8 give `GetVersionEx` 6.2.9200, Win8.1 6.3.9600, Win10 the real version, an unknown GUID changes nothing (recorded as a zero GUID), a malformed one fails the start (14001); `maxversiontested` is a compatibility element of type 3; an exe's manifest is RT_MANIFEST ID 1 only (IDs 2 to 4 give no context), any language, and an embedded one wins over an external one, which is then not even parsed; Windows refuses (14001) a missing dependency, malformed XML, a DTD, an undefined entity, an unknown element in the asm.v1 namespace, a missing or 2.0 `manifestVersion`, a wrong or missing root namespace, two roots, nesting 3,000 deep; an empty file is 1006; it accepts 1 MiB, nesting 100 deep, UTF-16 with a BOM, a UTF-8 BOM, no XML declaration, prefixed asm.v1 names, foreign-namespace elements, `&amp;` and character references, and a root identity of another architecture; `activeCodePage` UTF-8 (any case) and also `foo` give ACP 65001 for kernelbase and `RtlMultiByteToUnicodeN`, `Legacy`, `en-US` and `windows-1253` give 1252; `dpiAware` true gives awareness 1, `true/pm` and `dpiAwareness` PerMonitorV2 give 2, `maybe` 0; `QueryActCtxSettingsW` returns each setting's text as written; the system default context redirects comctl32.dll to its 5.82 WinSxS copy without any manifest, Common-Controls 6.0 to the 6.0 copy (3 assemblies in the context). Probe r2: the lifetime case keeps GetCurrentActCtx's reference, every family's exceptions are caught, nesting steps 200 to 2,000; under the local Wine it runs to `done` (`logs/probe-r2-wine.log`).
Probe run r2 (2026-11-15, standing approval): run `43726487326` built from 9658e11 on the same runner build; sha256 88518a38770f3045fcf8bc43fa0491ff22ce6e1b1147e2a77b1a2122d4024ed4 (hashes agree, `SHA256SUMS` checked); exit 0, 2,184 lines, every family done. Evidence `docs/m9-evidence/task20-actctx-probe-r2-windows/`. It adds: nesting 1,000 deep is accepted at process start, 2,000 refused; `CreateActCtxW` with `cbSize` 0 or no source is 87, any other size is accepted, a missing file 3, malformed XML 14001, a resource ID 1 or 2 of an exe works, a missing one is 1814, an exe without `ACTCTX_FLAG_RESOURCE_NAME_VALID` 1813, `HMODULE_VALID` without a source 126, `SET_PROCESS_DEFAULT` after start returns NULL with error 0, unknown flags 87, a NULL structure faults; `RtlCreateActivationContext` of nothing is `STATUS_INVALID_PARAMETER`; `QueryActCtxW` below the needed size is 122 with the size, an unknown class or flag 87 (`STATUS_BUFFER_TOO_SMALL` and 0xC00000F1 through Rtl); the assembly class returns encoded identities (Common-Controls 6.0 resolves to 6.0.26100.33648 with its en-us resources assembly); cookies are a per-stack value in the high half and a sequence from 1 in the low half; deactivating a cookie no longer on the stack, or 0, does nothing and succeeds, a bogus one raises `STATUS_INVALID_PARAMETER`, an earlier frame's raises `STATUS_SXS_EARLY_DEACTIVATION` and pops nothing, with or without `DEACTIVATE_ACTCTX_FLAG_FORCE_EARLY_DEACTIVATION`, unknown deactivation flags are 87; activating the same context twice gives two cookies; activating NULL hides every context (lookups fall back to the system default); `INVALID_HANDLE_VALUE`, a NULL cookie pointer and `GetCurrentActCtx(NULL)` are 87; a zombie context still queries, activates and resolves; zombifying NULL or `INVALID_HANDLE_VALUE` is 87, references on them do nothing; lookups fold case, need the extension, return versioned window class names, take a `cbSize` of 0x40 or more (16 is 87), unknown sections are 14000, a GUID lookup in a string section 14002, a missing key 14007 (`STATUS_SXS_KEY_NOT_FOUND`); a new thread starts with its creator's active context, a thread-pool callback runs with the context active when its work was submitted or created, an APC with the one active when it was queued. Open: the first lookup of the find family, with nothing activated on its thread, resolved comctl32 to context A's roster entry. Probe r3: prints the context at that point, and bisects the nesting and size limits in-process with `CreateActCtxW` (`logs/probe-r3-wine.log`: runs to `done`).
Probe run r3 (2026-11-15, standing approval): run `43726971591` built from 5c6601e on the same runner build; sha256 f969238974db240c5cfa4c3b22455f12d9a8acaa4f611c69d6b91441f7e46761 (hashes agree, `SHA256SUMS` checked); exit 0, 2,198 lines, every family done. Evidence `docs/m9-evidence/task20-actctx-probe-r3-windows/`. The open point closes: with nothing activated the lookup resolves in the system default context and returns no context handle even with `FIND_ACTCTX_SECTION_KEY_RETURN_HACTCTX`. `CreateActCtxW` limits: 1,636 nested foreign elements (`x:d`) inside `<assembly>` are accepted and 1,637 refused (14001), so the depth limit is measured for that shape only; a manifest of 8,372,224 bytes is accepted, one 64 KiB larger refused with `ERROR_SXS_MANIFEST_TOO_BIG` (14105), as are 16 and 64 MiB: the limit is 8 MiB to within 64 KiB. The native probing needed by the decisions is complete; the DllMain context of a DLL with an ID 2 manifest is left to the fixture, which can build a DLL.
Decision entries: recorded from runs r1 to r3, before any implementation code: D313 (`docs/decisions/D313-m9-task-20-manifest-parsing-with-xmlparser-limits-and-the-compiled-context-format.md`), D314 (`docs/decisions/D314-m9-task-20-the-process-manifest-version-code-page-and-dpi-at-startup-amends-d59-d48.md`, amends D59 and D48), D315 (`docs/decisions/D315-m9-task-20-activation-contexts-handles-stacks-cookies-and-inheritance.md`), D316 (`docs/decisions/D316-m9-task-20-the-built-in-assembly-store-and-dependency-resolution.md`); D59's and D48's headers amended; index regenerated, `decisions --check` 0 (316 entries). D315 also scopes the DllMain context out: a DLL's ID 2 manifest is not read in this task.
Implementation (2026-11-15), local commits after 15e3d6d: 4b4cfde (`crates/manifest`: the no_std, alloc-free crate over `xmlparser` shared by host and guest: encodings, the namespace-aware walk with Windows' refusals and limits, the schema, the dependency graph over a `Source`, the compiled context's writer and reader, the version and code-page policies, the store's manifests; `fuzz/fuzz_targets/manifest_parse.rs`; `docs/dependencies.md` §1b); 6bb7912 (the runtime's `actctx.rs`: the exe's manifest and the system default context placed before ntdll's attach, a bad manifest ending the start and failing `CreateProcess` in the parent; new prefixes get the store; `pe::resource_file::resource` beside `version`; the SxS statuses in `rtl::error`); 8ba6308 (ntdll's `actctx.rs`: context objects, stacks and cookies, the ten ledger Rtl exports and `RtlQueryActivationContextApplicationSettings`, the ANSI Rtl conversions and `RtlFormatMessage` in the manifest's code page; kernelbase's `actctx.rs` and `ansi.rs`: the Win32 functions with kernel32 forwarders, `CreateActCtxW` compiling in the guest, the version answer by `supportedOS`, `GetACP` and the A functions' strings, the environment block and the registry A input in the ANSI code page, the context carried by new threads, pool objects and APCs); c986d3e (the fixture); 62351f9 (status rows, the scope rule, the ledger, `docs/abi.md`); cd2c8d7 (fixture run r1's four findings).
Shared functions edited, with their callers (`codegraph_impact`, or a text search where codegraph does not resolve the call): `pe::resource_file::version` (no indexed caller; through `#[path]` kernelbase `file_version.rs` and, in the fuzz workspace, `pe_parse`; behaviour unchanged); kernelbase `base::to_ansi` (19 callers: `GetFullPathNameA`, `GetTempPathA`, `GetCurrentDirectoryA`, `SearchPathA`, `GetTempFileNameA`, `path_a`, `dir_a`, `GetVolumeInformationA`, `GetEnvironmentVariableA`, `ExpandEnvironmentStringsA`, `GetCommandLineA`, `GetModuleFileNameA`, `GetFinalPathNameByHandleA`, `GetStartupInfoA`, registry `put_name`, `format_message`, find's `to_ansi`, resource's `callback_key`, file-version's `copy_path`; byte counts equal unit counts under 1252, so their results are unchanged there); `base::Wide::from_ansi_len` (through `from_ansi` only); `string::resolve` (the five code-page functions); ntdll `pool.rs` `new_object`, `release`, `run` (callers in `pool.rs` only); `thread::CreateRemoteThreadEx` (`CreateThread`, `CreateRemoteThread`) and `QueueUserAPC`; the CLI's `Prefix::install` (its body moved to `publish`; callers `configure` and the bootstrap test, unchanged).
Tests: `manifest` 12 host tests (every refusal and acceptance of runs r1 to r3, compiling, lookups, policies, the store); `runtime::actctx` 3, `cli` prefix store 1, `pe` resource 1, `rtl::error` SxS mappings; fuzz `pe_parse` 600 s (20,249,950 runs) and `manifest_parse` 600 s (68,238,734 runs), no crash (logs `target/m9/task-20/logs/fuzz-*-600.log`); the self-checking fixture `tests/guest-progs/m9_actctx.c` (case `conformance:m9_actctx`, profiles no-display and native-windows), whose every expected value is one the probe runs printed, with build-dependent values compared to the process's own answers; under minwine `m9 actctx: pass`, 3 of 3 (`cargo xtask conformance --repeat 3 m9_actctx`).
Native run r1 of the fixture (2026-11-15, standing approval): run `43733608179` built from c986d3e on `windows-2025` build 10.0.26100.33674; `m9_actctx.exe` sha256 cb82b34ec39c91ec3339ec3fa8301d7aeb4fbd060f169661cd6d8392eeeff1bf (hashes agree, `SHA256SUMS` checked); exit 4: every child-process check passed, four in-process checks failed, each minwine's or the fixture's and fixed in cd2c8d7: `ACTCTX_FLAG_SET_PROCESS_DEFAULT` in a process without a manifest sets the process default (NULL, error 0), where minwine only returned NULL; `ACTCTX_FLAG_HMODULE_VALID` without a source is 14001, 126 only with `RESOURCE_NAME_VALID`; Windows refused 1,636 nested elements whose namespace URI was two characters longer than run r3's, so its limit is not a pure depth (the fixture checks 1,000 and 2,000, which held in every shape; the parser keeps 1,637, D313); Windows' Common-Controls 6.0 brings a resources assembly the store does not, so the fixture compares the default's answers with the context's own. Evidence `docs/m9-evidence/task20-actctx-r1-windows/`. These refine D315 in details it left open; no decision body changes. A process default already set gives 14011, not measured.
Native run r2 (2026-11-15): run `43734051479` built from cd2c8d7; `m9_actctx.exe` sha256 9f95441cee7d0caa4ef0bc68145ae394c5367495606c14c88a8be774231596d9 (hashes agree, `SHA256SUMS` checked); "m9 actctx: pass", exit 0, every family and all 13 children ok. Evidence `docs/m9-evidence/task20-actctx-r2-windows/`; the case claims it (`windows-evidence`). `cargo xtask m9-check --profile native-windows m9_actctx` cannot replay it: the `m9-inherit-windows` workflow writes no `observation.txt` and lists neither its runner nor the exe in `SHA256SUMS`; Task 19's `m9_registry` evidence fails the replay the same way, so the workflow's evidence format needs a follow-up for both.
Native evidence replay (2026-11-15, that follow-up): the `m9-inherit-windows` workflow wrote no `observation.txt` and listed neither its runner nor the exe in `SHA256SUMS`, so `cargo xtask m9-check --profile native-windows` could not replay its runs (D241). The workflow now does: `docs/m9-evidence/task13-windows/run.ps1` writes one folder per program, `evidence/<program>/`, with a copy of itself, the build job's `SHA256SUMS`, revision and imports, and an `observation.txt` (`minwine-m9-observation/1`) naming the case after the program; the hash step writes each folder's `SHA256SUMS` with the exe's line from the build job (the exe is `not-retained`). For the run already claimed, as Task 08 did (the user's choice, 2026-11-15, through Task 20's session): `observation.txt` written after the run from the folder's files, and `run.ps1` (copied from `docs/m9-evidence/task13-windows/run.ps1`, byte-identical from 5fca252 to the revision built) and the exe's line (from `build-SHA256SUMS`) appended to `SHA256SUMS`; the observation says so and is itself not listed. `cargo xtask m9-check --profile native-windows m9_registry m9_actctx` passes (`m9_actctx: pass (recorded)`), which ends the `m9-check` replay gap named under the remaining limitations.
Workflow check run (2026-11-15, the user's choice through Task 20's session): run `43743404601` of `m9-inherit-windows` (`programs=m9_registry m9_actctx`), built from 4d5d922 on `windows-2025` build 10.0.26100.33674; `m9_actctx.exe` sha256 4e0b092f2a47b6e71784579d41003417b9844122e3ffe49a53be04d58ebe37ba; "m9 actctx: pass", exit 0, stdout byte-identical to r2's. Evidence `docs/m9-evidence/task20-actctx-r3-windows/`, filed as the workflow wrote it (its `observation.txt` and `SHA256SUMS` are the run's own; its `run.ps1` copy differs from the repository's only by the CRLF line ends of the Windows checkout); `cargo xtask m9-check --profile native-windows --evidence docs/m9-evidence/task20-actctx-r3-windows m9_actctx` passes. The case still claims r2.
The `load-library-loaded` change (2026-11-15, the user's request): host and guest DLLs swapped between the baseline (190d721) and Task 20, 15 interleaved rounds each, show the whole difference in the host binary (old host 2,445 and 2,419 ns per op with either DLL set, new host 2,472 and 2,484). `perf stat` of the two hosts with the same DLLs: the new host runs 6 million fewer user instructions per run (about 120 per op) and about 0.6% more user cycles, with no kernel time to speak of: Task 20 added no work to the path, its added host code moved the loader's code, and the same instructions ran slower. The profile also showed what the path did that it did not need to: a `LoadLibrary` of a module already loaded rewrote ntdll's `KiUserInvertedFunctionTable` (`Modules::write_function_table`), and a `FreeLibrary` that only dropped a reference rewrote every LDR list and the table again (`Modules::finish_unload`), each with the allocations and guest writes that go with it. Both now return early when nothing was added or freed (`crates/runtime/src/modules.rs`; test `the_inverted_function_table_follows_loads_and_unloads` checks the epoch stays put for both). Result: `cargo xtask bench --engines minwine --samples 10 load-library-loaded startup-entry threadpool-work`: `load-library-loaded` ns-per-op 783.4 (IQR 8.7), from 1,828.1 after Task 20 and 1,785.8 before it (−57%); `startup-entry` entry-ms 2.241 (0.163) and `threadpool-work` 889.9 (57.2), within their spread (`logs/bench-loadlib-fix.log`). The interleaved runs agree (new host 1,447 and 1,432 ns, old 2,445 and 2,419). The per-op cost left is the loader's general bookkeeping (key strings made by `module_key` for each lookup, guest copies of the call records), not measured further. Checks after the change: `cargo test -p runtime --lib modules` 14 passed; `cargo xtask ci --without-math-reference` 0 (`logs/ci-loadlib-fix.log`); `cargo xtask conformance` 145 ok (`logs/conformance-loadlib-fix.log`).
Ledger (`docs/m9-api-scope.tsv`, regenerated with `docs/m9-ledger.awk`): T20 owns 50 rows, from 22: the 22 move from `missing` to `partial`; 15 POST rows join (the 13 `api-ms-win-core-sidebyside-*` rows, after D315's correction of the `actctx` rule, and `QueryActCtxSettingsW` and `RtlQueryActivationContextApplicationSettings`, which the rule now names); 13 new kernelbase rows (`noref`); no other task's row moves. The kernelbase rows read target `later` through `api/scope.txt`'s existing `plan kernel*.dll *ActCtx*` line, so the generator's case bug does not affect them. `api/status.txt`: 11 ntdll and 13 kernelbase rows, `partial`; `api/STATUS.md` regenerated.
Checks: `cargo xtask ci --without-math-reference` 0 (`logs/ci-3.log`); a full `cargo xtask ci` was stopped by this session's 50-minute bound inside `crt`'s `math_reference` test, which Task 20 does not touch (`logs/ci-2.log`); an earlier full run failed once in `runtime::io::tests::injected_submission_errors_retry_or_fail_the_ring_without_stranding_waiters` (the io_uring reactor, last changed by D312), which passed alone 5 of 5 and in two full runtime runs: flaky under load, reported, not changed (`logs/ci-1.log`); `cargo xtask guest-dlls`, `check-guest-binaries`, `check-guest-unsafe` and guest clippy (`-p ntdll -p kernelbase`) 0; `decisions --check` 0; the full conformance run 145 ok, none failed (`logs/conformance-all.log`).
Benchmark (same btrfs filesystem, release guest DLLs, `cargo xtask bench --engines minwine --samples 10`; baseline worktree at 190d721, the commit before Task 20's implementation): `startup-entry` entry-ms 2.152 (IQR 0.276) then 2.176 (0.154); `threadpool-work` ns-per-op 877.8 (29.2) then 885.5 (39.0): both within their spread; `load-library-loaded` ns-per-op 1,785.8 (12.2) then 1,828.1 (27.5), and in two interleaved repeats 1,790.4 and 1,788.1 against 1,820.6 and 1,821.0: about +32 ns (+1.8%) per call, although the `LoadLibraryExW`/`LdrLoadDll` path is unchanged by this task; the cause (most likely the larger ntdll and kernelbase images) is not established (`logs/bench-*.log`).
Remaining limitations: a DLL's own (ID 2) manifest is not read, so a `DllMain` runs with the loading thread's context and `QUERY_ACTCTX_FLAG_ACTCTX_IS_HMODULE` answers the process default (D315); window procedures get no context until Task 23; Windows' nesting limit is not a pure depth, and the parser's 1,637 is measured for one shape (D313); private assemblies are found as manifest files only (no DLL-embedded probing, culture directories, publisher policy or `.config` files, D316); `CreateActCtx` takes integer resource IDs only and supports `ACTCTX_FLAG_HMODULE_VALID` only through `lpSource`; the store's comctl32 is fail-closed until its task (D54, D316); the per-thread activation stack is made on first use, so `TEB.ActivationContextStackPointer` reads NULL before it (Windows makes it at thread start); under a UTF-8 code page the registry A functions' output keeps Task 19's one-byte-per-unit sizes (their input is converted), and `FormatMessageA`'s insert parsing, advapi32's own conversion and the CRT's locale tables stay 1252; `RtlCreateActivationContext` takes minwine's compiled format, and the PEB fields name that format (D313); embedded-manifest cases are the probe's (run r1), since `UpdateResource` is Task 41's; the `m9-check` replay gap above (since closed, see the replay paragraph).
Finished UTC and final revision or working-tree diff hash: 2026-11-15; the record's commit follows cd2c8d7 (code unchanged since that revision, which native run r2 built).

### Task 21 [DONE] — Implement COM apartments, in-process factories and audio/input prerequisites

**Dependencies:** 07, 19, 20. **Primary files:** new `guest-dlls/{ole32,combase}` as
needed; original COM helper logic; runtime apartment state; loader/registry factories.

**Implementation instructions**

1. Implement `CoInitializeEx`/`CoUninitialize`, apartment identity, repeated-init
   counts and `RPC_E_CHANGED_MODE`. Cover CoTaskMem allocation/free/reallocation,
   GUID/IID operations and COM error conventions needed by later components.
2. Implement `CoGetClassObject`/`CoCreateInstance` for supported in-process DLL
   servers, `DllGetClassObject`/IClassFactory, aggregation rules, reference counts,
   class registration and loader lifetime. Honor activation-context redirection
   before registry lookup. No Wine COM binaries or fabricated interface vtables.
3. Define exactly which interfaces are agile and which require apartment-bound
   invocation. Implement the inter-thread marshaling required by the selected
   audio/input APIs; otherwise reject unsupported interface marshaling explicitly.
   Do not declare all COM objects free-threaded to avoid the problem.
4. Route apartment-affine callbacks through the appropriate guest thread/queue.
   Reserve the sent-message/STA pump integration consumed by Task 23 without
   creating a circular dependency: test the primitive with an injected pump now,
   and require real UI-pump integration in Task 23.
5. Add only the oleaut32/BSTR/VARIANT subset reached by approved programs and
   ledger rows; list additions individually. Out-of-process COM/DCOM remains
   outside this in-process milestone unless explicitly added by decision.

**Validation:** custom original in-process server with QueryInterface/refcount,
factory/unload/aggregation checks; STA/MTA cross-thread behavior; initialization
error codes; malformed GUIDs and callback exceptions.

**Completion items**

- [x] In-process COM activation and apartment semantics are testable independently (`conformance:m9_com`, a self-checking fixture with its own original server DLL, passes natively in run 43768909065, `docs/m9-evidence/task21-com-r1-windows`, and under minwine 3 of 3 with `m9_com_nowindow` and `m9_com_pump`; the `com` crate's 12 host tests; D318, D319, D322).
- [x] Required audio/input interfaces have a documented marshaling/lifetime contract (D320's "Audio and input": MMDevice objects live in their caller's apartment or are free-threaded, notification callbacks run unmarshaled on a worker thread, XAudio2 and DirectInput 8 are not activated or marshaled through COM; an interface Tasks 30, 32 or 34 need marshaled is added to D320's subset by a new entry).
- [x] No unsupported apartment or server mode succeeds by returning an inert object (out-of-process and handler contexts are `REGDB_E_CLASSNOTREG`, D319; interfaces outside the marshaling subset are `E_NOINTERFACE` or `REGDB_E_IIDNOTREG`, D320; window-message dispatch in waits is `CO_E_NOT_SUPPORTED` until Task 23; each checked against native run r5 by the fixture).

Execution record
Owner / agent / session: agent session (Claude Code, desktop), 2026-11-15, started from the M9 coordinating session after Task 20.
Claimed UTC: 2026-11-15T18:12Z.
Starting branch, HEAD and worktree changes: master at 0c8adb9, clean worktree.
Dependency evidence checked: Task 07 [DONE] (D243 to D252: APC queues and alertable waits, which `CoWaitForMultipleHandles`' `COWAIT_ALERTABLE` uses); Task 19 [DONE] (D304 to D309: `HKCR` merges `HKCU\Software\Classes` over `HKLM\Software\Classes`, D307, which `CLSIDFromProgID` and the `InprocServer32` lookup read); Task 20 [DONE] (D313 to D316: the compiled context's COM server section holds the CLSID, roster index, threading model, ProgID and DLL name, read through `RtlFindActivationContextSectionGuid`; D315's inheritance rule, which COM callbacks follow). D1, D10, D21, D54, D89, D241.
User decisions (2026-11-15, before any code):
- DLLs: Windows 10's layout. A new `combase.dll` implements the COM runtime (the API set schema maps `api-ms-win-core-com-*` and `api-ms-win-downlevel-ole32-*` to it, and the corpus' `fd.exe` and `bat.exe` import `combase!CoTaskMemFree`); a new `ole32.dll` forwards to it and has its own `CoInitialize`, `OleInitialize` and `OleUninitialize`; a new `oleaut32.dll` exports with Windows' ordinals, which native evidence gives (7za, notepad++, SumatraPDF and OpenTTD import it by ordinal only).
- oleaut32 breadth: more than the 14 `bstr-variant` rows: what the selected targets import, each listed individually. The user approved downloading the three selected targets' pinned archives to read their import tables (manifest sha256 checked: notepad++ 8.9.9 portable, SumatraPDF 3.6.1, OpenTTD 15.3; nothing run). By ordinal they import oleaut32 2, 4, 6, 7, 8, 9, 26, 149, 150, 200, 201 and 411 (7za adds 10); the names come from the native probe. Beyond the ledger rows that is `SafeArrayCreateVector`, `SafeArrayPutElement`, `GetErrorInfo` and `SetErrorInfo`, plus the SafeArray functions `VariantClear`/`VariantCopy` need for `VT_ARRAY`. From ole32 they import, beyond the `com` rows: `CreateStreamOnHGlobal`, `OleRun`, `ReleaseStgMedium`, `RegisterDragDrop`, `RevokeDragDrop` and `DoDragDrop` (all `POST` today); which of them this task takes, and whether the drag-and-drop functions belong here or with Task 26, stays open for the user until the probe has run.
- Marshaling: standard marshaling for a fixed subset, IUnknown (remote QueryInterface, AddRef, Release), IClassFactory, ISequentialStream and IStream, the interfaces Windows marshals with built-in proxies so native runs can check every cross-apartment result. Proxies and stubs are original and hand-written per interface over the apartments' call queues, with no rpcrt4 or NDR engine; the marshal data in a stream is shaped as Windows' OBJREF; `CreateStreamOnHGlobal`'s IStream is added for `CoMarshalInterThreadInterfaceInStream`. Any other interface across apartments fails with the error Windows gives for an interface without a proxy/stub (measured natively). Free and Both classes, the free-threaded marshaler and `IAgileObject` pass as the same pointer.
- STA until Task 23: each single-threaded apartment has a call queue for apartment-affine calls; `CoWaitForMultipleHandles` and `CoWaitForMultipleObjects` service it (the `COWAIT_*` flags, alertable waits) and call a private pump hook that tests inject now and Task 23 replaces with the real message pump.
- Evidence: the `m9-inherit-windows` workflow may be changed to carry `// output: dll` programs next to the exes (the COM server DLL); runs of this task's probes and fixture have the user's standing approval in this session, pushes of this task's commits to master included.
Scope-ledger rows: the 137 T21 rows (ole32 44, `api-ms-win-core-com-l1-1-0` 40, `api-ms-win-downlevel-ole32-l1-1-0` 37, `api-ms-win-core-com-l1-1-2` 1, oleaut32 14, `minwine-private com-marshal-bridge` 1), all `missing`. The additions above move `POST` rows into T21 through the `com` and `bstr-variant` rules, listed individually when the ledger is regenerated. The generator's case bug (`docs/m9-ledger.awk`) is not fixed in this task.
Drag and drop (the user's call, 2026-11-15, after probe run r3): `RegisterDragDrop` and `RevokeDragDrop` are Task 21's, as measured; `DoDragDrop` is Task 26's (a scope rule says so).
Probe: `tests/guest-progs/m9_com_probe.c` with its server `m9_com_server.c` (an original in-process server: classes by CLSID byte, a raising factory, aggregation, IAgileObject, the free-threaded marshaler; every call recorded in an exported state block), case `m9_com_probe` (`oracle = no`, native-windows only). The `m9-inherit-windows` workflow takes an optional `dlls` input that carries DLL programs next to the exes (437f5ea; hashed by the build job, checked on the runner, `not-retained` in each observation). The user asked (2026-11-15) for native runs rather than local Wine smoke runs from then on.
Probe runs (all on `windows-2025`, Windows Server 2025 build 10.0.26100.33674, standing approval; each filed unedited as `docs/m9-evidence/task21-com-probe-r<N>-windows/`): r1, run 43747730507 from 437f5ea, sha256 0350b2e0e78cffb255e1928da31922e750618fe828418f222e32e644710103a1, ended after the init family: `CoDecrementMTAUsage` of a released cookie fails fast (0xC0000602), so such cases moved to child processes; r2, run 43748058549 from 6852e80, sha256 e43c969ea7f5bad006af90227477c2e357a98883cb08fa3adf07da1e27f58796, init, exports, memory and guid, then ended at a raising `CreateInstance`; r3, run 43748393150 from 8fbdeda, sha256 7c01d4d932dc432d587f7d177c928e0f91107bb991b834001846c28073331a5e, every family to `done`; its child control showed the 0xE0000008 endings were the server's own (built without unwind tables); r4, run 43748872536 from 52f5db9, sha256 ed2da4eac305f8ca98cc4a28e377b96e8f2236f8c1b39fe40e9e5fcbebb1b173, the activation-context family with the manifest beside the exe, then the probe's own fault (a job on a returned stack frame); r5, run 43764132842 from e32c303, sha256 ab80c3757544b090830065e9ff2e042d915f63ce0e48cfb80de04856d31f857a, exit 0, every family and the fail-fast children (an exception leaving `CreateInstance` under `CoCreateInstance` reaches the caller's handler). Probe notes: the group's notes folder, `task21-probe-notes.md`.
Decision entries: D318 (`docs/decisions/D318-m9-task-21-the-com-runtime-dlls-apartments-memory-and-guid-text.md`), D319 (`docs/decisions/D319-m9-task-21-activation-class-objects-threading-models-and-unloading-amends-d313.md`, amends D313: the COM server lookup names the compiled context as global data), D320 (`docs/decisions/D320-m9-task-21-cross-apartment-calls-standard-marshaling-subset-and-cowait.md`), D321 (`docs/decisions/D321-m9-task-21-oleaut32-bstr-variant-safearray-and-the-ole32-functions-programs-reach.md`), recorded from runs r1 to r5 before the implementation (0707e5f); D322 (`docs/decisions/D322-m9-task-21-server-dlls-host-apartments-and-table-marshal-data-amends-d319-d320.md`, amends D319 and D320) from the probe run under minwine against r5 (c546025). Headers of D313, D319 and D320 amended; index regenerated, `decisions --check` 0 (322 entries).
Implementation: 372b9ca (`crates/com`: no_std, host-tested GUID text with Windows' partial writes, OBJREF, threading placement, CoWait rules, VARIANT conversions and number text, BSTR blocks; `guest-dlls/combase`: apartments, MTA usage, CoTaskMem/IMalloc, GUID text and ProgIDs, activation through registered class objects, the activation context and HKCR, host STA and host main STA, unloading, stubs, pending marshal data and proxy managers for IUnknown/IClassFactory/ISequentialStream/IStream with hand-written proxies over STA call queues and MTA workers, a guarded caller (`ptr.rs`) that turns a callee's exception into `RPC_E_SERVERFAULT`, CoWait, the HGLOBAL stream, error objects, the free-threaded marshaler, the private pump hook `minwine_com_set_pump`; `guest-dlls/ole32`: forwarders and its own functions; `guest-dlls/oleaut32`: BSTR, VARIANT, SAFEARRAY, error information at Windows' ordinals; guest-build's `-export:Name,@N` for `exports.def` ordinals and `check-guest-binaries`' ordinal check; ntdll's COM lookup answer; bases in `docs/abi.md` and xtask's `GUEST_DLLS`, ole32 may import user32); the D322 corrections in the same series; d54c6c5 (the fixture and cases); the bookkeeping commit after it.
Shared functions edited, with their callers: ntdll `RtlFindActivationContextSectionGuid` (`codegraph_impact`: no indexed caller; kernelbase's `FindActCtxSectionGuid` reaches it through an import, which codegraph does not resolve; it passes the answer through); guest-build `forwarders_asm` (callers: `configure`, its test) and the new `ordinals`; xtask `guest_binaries` (callers: `main`'s check command); `manifest::blob::Blob` gained `com_entry` (new, no existing caller).
Tests: `com` 12 host tests (GUID text and every malformed form of run r2, OBJREF, placement, CoWait rules, the VARIANT matrix's rules and number text of run r5, dates, BSTR bounds); guest-build 2; the fixture `tests/guest-progs/m9_com.c` (case `conformance:m9_com`, nested-wayland, physical-desktop and native-windows; `conformance:m9_com_nowindow` with `--no-window`, no-display) runs the probe in its fixture mode and compares each line with native run r5's line of the same name, embedded unedited, under stated rules (functions Task 21 does not export, interfaces outside D320's subset, D321's limits, values Windows changes per run, uninitialized bytes, NULL-pointer faults, posted messages, window properties); `tests/guest-progs/m9_com_pump.c` (`conformance:m9_com_pump`, no-display, minwine only) tests the pump hook with an injected pump. Under minwine with release guest DLLs: `cargo xtask conformance --repeat 3 m9_com m9_com_nowindow m9_com_pump`, all ok 3 of 3.
Native run r1 of the fixture (standing approval): run 43768909065 of `m9-inherit-windows` (`programs=m9_com m9_com_probe`, `dlls=m9_com_server`), built from d54c6c5 on `windows-2025` build 10.0.26100.33674; `m9_com.exe` sha256 c2af4643643a7cd9f4c955b13ef15377823a99a8b32883fd72ec7827181ea81c; "m9 com: pass", exit 0, every family ok. Evidence `docs/m9-evidence/task21-com-r1-windows/` (the case's `windows-evidence`; `cargo xtask m9-check --profile native-windows m9_com`: `pass (recorded)`); the probe's own run in the same job, r6, `docs/m9-evidence/task21-com-probe-r6-windows/` (exit 0).
Ledger (`docs/m9-api-scope.tsv`, regenerated with `docs/m9-ledger.awk`; before: `target/m9/task-21/ledger-before.tsv`): T21 owns 222 rows, from 137: the 136 public rows move from `missing` to `partial` (122 `com`, 14 `bstr-variant`); 37 `POST` rows join through the extended `com` and `bstr-variant` rules (`CreateStreamOnHGlobal`, `GetHGlobalFromStream`, `CreateErrorInfo`, `GetErrorInfo`, `SetErrorInfo`, `CoCreateFreeThreadedMarshaler`, `OleRun`, `ReleaseStgMedium`, `RegisterDragDrop`, `RevokeDragDrop` and the 16 SAFEARRAY functions, in ole32, oleaut32 and the two API sets); 48 new combase rows (`noref combase.dll` in `api/scope.txt`, tier `later`); `ole32.dll!DoDragDrop` moves from `POST` to T26 (a new first-match rule). The private row `com-marshal-bridge` stays `missing`, as every private row does in the generator until Task 47 (the bridge is combase's in-process call path and the pump hook). No other task's row moves. `api/status.txt`: 48 combase, 7 ole32 and 32 oleaut32 lines, all `partial`; `api/STATUS.md` regenerated.
Benchmark: none needed: no hot path was touched (the loader, `LoadLibrary`, thread creation, callbacks and waits are unchanged; ntdll's change is in the COM server lookup only).
Remaining limitations: in-process COM only (no DCOM, no `CoInitializeSecurity`, no out-of-process marshal data); marshaling of four interfaces only (Windows also marshals IDropTarget and others with built-in or registered proxies); no window messages in STA waits until Task 23 (the pump hook); `VariantChangeType` has no BSTR-to-DATE and English (United States) only; no BSTR cache; `CLSIDFromProgID` of a context ProgID answers the `comClass` CLSID; drag and drop delivers nothing before Task 26 and keeps no window property; NULL-pointer writes in a development build of the guest DLLs panic instead of faulting (guest_common, D322); SAFEARRAY's multi-dimensional index order is documented, not measured.
Checks: `cargo xtask ci --without-math-reference` 0 (`logs/ci-2.log`; `logs/ci-1.log` failed on five clippy findings in `crates/com`, fixed: a literal's digit grouping, a range check, a collapsed `if let`, a loop); `cargo xtask guest-dlls --release`, `check-guest-binaries` (ordinals included) and `check-guest-unsafe` 0; guest clippy (`-p combase -p ole32 -p oleaut32 -p ntdll`) clean; `decisions --check` 0; the full `cargo xtask conformance` 135 ok and 49 M9 cases skipped (run by `m9-check`), none failed (`logs/conformance-all.log`); `cargo fmt --check` differs only in `guest-common`'s `platform.rs` and ntdll's `actctx.rs` line 405, both older than this task and left as they are.
Finished UTC and final revision or working-tree diff hash: 2026-11-15; the record's commit follows d54c6c5 (code unchanged since that revision, which native run r1 of the fixture built).

### Task 22 [DONE] — Implement known folders and the retained shell/path helper subset

**Dependencies:** 19, 21. **Primary files:** new `guest-dlls/{shell32,shlwapi}`;
prefix folder registry/defaults; kernelbase path helpers; API set forwarding.

**Implementation instructions**

1. Implement Task 01's `SHGetKnownFolderPath`, `SHGetFolderPath`, related folder
   create/query APIs and reached shlwapi helpers using original mappings between
   Windows folder IDs and prefix directories. Honor documented create/don't-verify
   flags, token/current-user limits and required allocator ownership.
2. Keep guest paths in Windows syntax and host resolution inside VFS/runtime.
   Do not embed the developer's home directory in guest defaults. Respect the
   actual guest user profile, ProgramData, temp and per-user config paths.
3. Complete assigned PathGetDriveNumber, indirect string/path and shell string
   helpers with ANSI/Unicode size/ownership semantics. Task 41 owns language-aware
   indirect resource resolution; expose a clean interface rather than duplicate it.
4. Account for shell APIs imported but not reached by the approved targets.
   Missing logging thunks remain visible; do not add success stubs that pretend
   file associations, shell execution or a desktop shell exist.

**Validation:** fixtures for known folders, creation effects, exact-size outputs,
CoTaskMemFree ownership, path aliases and fresh-prefix vs existing-prefix runs.

**Completion items**

- [x] Known folder results and on-disk effects match declared Windows behavior (`conformance:m9_known_folders`, a self-checking fixture that runs the probe in a fresh and then an existing prefix and compares every line with native probe run r2, passes natively in run 43861846981, `docs/m9-evidence/task22-known-folders-r2-windows`, and under minwine 3 of 3; `shell::evidence` replays r2's 698 known-folder and CSIDL lines on the host; D326 states what is declared: no `desktop.ini` or read-only attribute, no token objects, no per-process cache, each a stated rule of the fixture).
- [x] Path/string helpers have independent tests and exact coverage ownership (`shell::evidence` replays all 4,174 legacy `Path*` lines (A and W) and all 8,399 `PathCch*` lines of r2, units written past the terminator included; the fixture runs them through kernelbase and shlwapi; `crates/shell` unit tests for the indirect-string split Task 41 builds on; the ledger gives Task 22 170 rows: 152 `tested`, 14 `partial`, shell32's four ID-list and shell-item rows `missing`, D325, D327).
- [x] Imported-only shell breadth is distinguished from actual supported functionality (D325 lists, from the four selected GUI targets' and the corpus' import tables, the reached Task 22 functions and the 29 imported `POST` names that stay missing exports with logging thunks; no shell32 or shlwapi success stub was added).

Execution record
Owner / agent / session: agent session (Claude Code, desktop), 2026-11-16, started from the M9 coordinating session after Task 21 and the performance commits D323/D324.
Claimed UTC: 2026-11-16T10:40Z. The heading went from `[TODO]` to `[DONE]` in the record's commit; the claim and progress were kept in the group's notes folder (`task22-progress.md`) instead of a `[PROGRESS]` heading, a departure from §3's protocol noted here.
Starting branch, HEAD and worktree changes: master at 5809373, clean worktree.
Dependency evidence checked: Task 19 [DONE] (D304 to D309: `RegGetValueW` expands `REG_EXPAND_SZ` with the process environment, D307; the prefix store and its seeds, which level 3 extends); Task 21 [DONE] (D318: `CoTaskMemAlloc` is the process heap at its exact size, which `SHGetKnownFolderPath`'s string uses). D1, D97, D179, D241, D304.
User decisions (2026-11-16, asked in this session before the work they cover): downloading the four selected GUI targets' pinned archives to read their import tables (manifest sha256 checked: Notepad++ 8.9.9 portable, SumatraPDF 3.6.1, OpenTTD 15.3, Chocolate Doom 3.1.1; nothing run), and dispatching `m9-inherit-windows` for this task's probe and fixture, pushing first.
Probe: `tests/guest-progs/m9_shell_probe.c` (observation only; families exports, registry, layout, known, csidl, redirect, env, persist, pathw, patha, pathcch; every shell function resolved at run time). Runs on `windows-2025` (Windows Server 2025 build 10.0.26100.33674), filed unedited: r1, run 43853273439 from b5ea3e6, `docs/m9-evidence/task22-shell-probe-r1-windows/` (exit 0; the redirect family ended at `SHSetKnownFolderPath(NULL)`, which faults inside shell32 and leaves the thread unable to continue); r2, run 43854294468 from 87bea31, `docs/m9-evidence/task22-shell-probe-r2-windows/` (exit 0, every family; no `kbdiff` line: kernelbase's and shlwapi's `Path*` copies agree on every case). The probe also ran in the fixture jobs (runs 43861151823 and 43861846981, exit 0; not filed).
Decision entries: D325 (`docs/decisions/D325-m9-task-22-shell32-shlwapi-and-kernelbase-layout-and-the-imported-only-shell-breadth.md`), D326 (`docs/decisions/D326-m9-task-22-known-folders-the-folder-table-resolution-redirection-and-the-new-prefix.md`), D327 (`docs/decisions/D327-m9-task-22-the-path-helpers-exact-rules-and-the-indirect-string-interface-amends-d179.md`, amends D179: `PathCchSkipRoot` now models device prefixes); D179's header amended; index regenerated, `decisions --check` 0 (327 entries).
Implementation: bad922d (`crates/shell`: no_std, host-tested; `legacy.rs` shlwapi's `Path*` rules, `cch.rs` the `PathCch*` functions and canonicalization, `known.rs` and the generated `known_table.rs` (`tools/shell/known_table.py` from r2's FolderDescriptions dump), `indirect.rs` the `@file,-id` split for Task 41; `tests/evidence.rs` the native replay. kernelbase's `pathcch.rs` and new `shlwapi.rs`: 59 exports. New guest DLLs `shlwapi.dll` (forwarders and `PathIsDirectoryA/W`, base 0x3FF8_0D00_0000) and `shell32.dll` (six known-folder functions, base 0x3FF8_0E00_0000) in `docs/abi.md` and xtask's `GUEST_DLLS`. `crates/cli/src/prefix.rs`: a new or existing prefix gains the folders of a new Windows profile once per user; `crates/registry/src/seed.rs`: seed level 3; `crates/loader/src/process.rs` and the CLI: Windows' known-folder environment variables); 35e0f41 (the fixture's between-runs restore, `docs/abi.md`'s section, the README, the runtime test reading the sorted environment); the bookkeeping commit after it.
Shared functions edited, with their callers (`codegraph_impact`): `Prefix::new` (its three tests; `configure` in main.rs), `loader_environment` (`configure`, `run`), `seed::entries` and `apply` (`create_hive`, `upgrade_seeds`, `seeds_add_what_is_missing_and_never_overwrite`), `BASE_ENVIRONMENT` (`environment`, its test `environment_is_fixed_overridable_and_sorted`, and the runtime test `builds_a_freestanding_exe`, updated for the sorted block); kernelbase `PathCchSkipRoot` (no indexed caller; reached through `api-ms-win-core-path-l1-1-0` imports).
Tests: `crates/shell` (5 unit tests; `tests/evidence.rs`: legacy 4,174, PathCch 8,399, known folders 698 native lines, all equal); `cli` prefix test `a_new_prefix_has_the_known_folders_of_a_new_profile` (existing prefix gains the folders, a removed folder stays removed); the fixture `tests/guest-progs/m9_known_folders.c` (case `conformance:m9_known_folders`, no-display and native-windows) runs the probe in its fixture mode twice in one prefix (fresh, then existing) and compares each line with r2's, embedded unedited with `#embed`, under stated rules (D325's missing functions and export layout, D326's absent cache, `desktop.ini`, read-only attribute and token objects, NULL-pointer answers, a void result, and `GetFileAttributes` answers for device, UNC and malformed names, which are kernelbase's). Under minwine: `cargo xtask conformance --repeat 3 m9_known_folders`, ok 3 of 3.
Native fixture runs (standing approval of this session): r1, run 43861151823 from bad922d, `docs/m9-evidence/task22-known-folders-r1-windows/`, exit 69: the fresh run passed, the existing run failed because Windows' per-process cache had skipped the probe's final restore of `My Music` (a `REG_DWORD` left by the probe, ERROR_INVALID_DATA); the fixture now restores it (35e0f41). r2, run 43861846981 from 35e0f41, `m9_known_folders.exe` sha256 149d4d2abdaf39622706207e0aa85e31aa17aa7a2709bdf2037689fef2918bcb, "m9 known folders: pass", exit 0, every family of both runs ok; evidence `docs/m9-evidence/task22-known-folders-r2-windows/` (the case's `windows-evidence`; `cargo xtask m9-check --profile native-windows m9_known_folders`: `pass (recorded)`).
Ledger (`docs/m9-api-scope.tsv`, regenerated with `docs/m9-ledger.awk`; before: `target/m9/task-22/ledger-before.tsv`): T22 owns 170 rows, from 114: the 56 kernelbase rows that gained exports (`noref` kernelbase, through the existing `known-folders-paths` rule); 152 `tested` (kernelbase, shlwapi forwarders and both API sets), 14 `partial` (`PathFileExistsA/W` in kernelbase, shlwapi and the downlevel set, `PathIsDirectoryA/W`, the six shell32 functions), shell32's `SHGetKnownFolderIDList`, `SHGetKnownFolderItem`, `SHGetFolderLocation` and `SHGetSpecialFolderLocation` `missing` (D325). No other task's row changed owner; no scope rule changed. `api/status.txt`: 59 kernelbase, 2 shlwapi and 6 shell32 lines; `api/STATUS.md` regenerated.
Benchmark: none needed: no hot path changed (the prefix's folder creation runs once per prefix and user; startup otherwise reads one marker file).
Remaining limitations / follow-ups: the ID-list and shell-item functions are not provided (D325); the 29 imported-only shell32/shlwapi names stay missing for Task 46 to judge; known-folder answers have no per-process cache, no `desktop.ini`, no read-only attribute and no token objects (D326); `GetFileAttributes` answers differently from Windows for a file name with a trailing separator, `\\.\C:`, a UNC share, an empty name, `NUL` and `CON` (kernelbase's file API, outside Task 22; it shows in `PathFileExists`/`PathIsDirectory`); observed while building the fixture: a child created without `STARTF_USESTDHANDLES` received its grandparent's standard handles under minwine rather than its parent's (Task 14's area, not changed here; the probe passes its handles explicitly; fixed since by D328, see Task 14's follow-up record); the four fixed folders without an SDK FOLDERID (DpapiKeys, SystemCertificates, CryptoKeys, CredentialManager) are not in the table.
Checks: `cargo xtask ci --without-math-reference` 0 (`target/m9/task-22/logs/ci-2.log`; `ci-1.log` failed on the runtime test that read the environment's first variable, fixed); `cargo xtask guest-dlls`, `check-guest-binaries` and `check-guest-unsafe` 0; guest clippy (`-p kernelbase -p shlwapi -p shell32`) clean; `decisions --check` 0; `api-status --check --strict` 0; the full `cargo xtask conformance` 145 ok and 50 M9 cases skipped (run by `m9-check`), none failed (`target/m9/task-22/logs/conformance-all.log`); `cargo xtask conformance --repeat 3 m9_known_folders` ok 3 of 3.
Finished UTC and final revision or working-tree diff hash: 2026-11-16; the record's commit follows 35e0f41 (code unchanged since that revision, which native fixture run r2 built).

Follow-up record (D348, 2026-11-17): shell ID lists, their companions and a minimal IShellItem.

```text
Execution record
Owner / agent / session: Claude (follow-up session claude.ai/code/session_01YAtxoRZY8tXzWbx869oFu4), at the user's request of 2026-11-17 to implement every ledger row a done task left missing.
Claimed UTC: 2026-11-17 (Task 22 stays [DONE]; a follow-up).
Starting branch, HEAD and worktree changes: claude/charming-davinci-9w1s94 at the Task 07 follow-up's evidence commit (6da3e3f), clean.
Dependency evidence checked: D325 (amended in its header by D348), D326 (flags, tokens, virtual folders), D318 (CoTaskMemAlloc over the process heap; IMalloc DidAlloc and GetSize; CoGetApartmentType).
Decision entries and scope-ledger rows: D348 (docs/decisions/D348-m9-task-22-follow-up-shell-id-lists-and-a-minimal-ishellitem.md). Rows (M9-bounded, target later): shell32 SHGetFolderLocation, SHGetSpecialFolderLocation, SHGetKnownFolderIDList, SHGetKnownFolderItem (rule known-folders-paths); companions ILFree, ILGetSize, ILClone, ILIsEqual, SHGetPathFromIDListW, SHGetPathFromIDListA, SHGetPathFromIDListEx, owned by T22 through the new docs/m9-scope-rules.tsv rule known-folders-idlist (from POST).
Changed files / exported APIs: guest-dlls/shell32 (idl.rs new: the ID lists, the eleven functions, the IShellItem; imports.rs CoTaskMemFree, CoGetApartmentType, FindFirstFileW, FindClose; lib.rs mod idl; exports.def +11), tests/guest-progs/m9_shell_idlist.c (new), tests/guest-progs/m9_known_folders.c (the export lines of the now-exported names are EXPORT-checked; comments), tests/conformance/m9_shell_idlist{,_probe} (new), docs/m9-scope-rules.tsv, docs/abi.md, api/status.txt, api/STATUS.md, docs/m9-api-scope.tsv.
Callers of shared functions edited (Codegraph MCP unavailable in this session; callers found with Grep): no shared function changed; idl.rs is a new caller of lib.rs's resolve, user_of, read_guid and terminated (their other callers: SHGetKnownFolderPath, folder_path, SHGetFolderPathA, SHSetKnownFolderPath, set_value, attributes), unchanged.
Commands, exit codes and log paths: target/m9/task-22/followup/exits.txt: cargo xtask guest-dlls --release 0; guest clippy -p shell32 -D warnings 0; cargo xtask conformance --repeat 3 m9_shell_idlist m9_known_folders 0 (conformance.log). The first fixture run (conformance-first.log) failed: the harness's profile (USERPROFILE=C:\work) has no Desktop, Documents or application-data folders, and CSIDL_DRIVES was refused by a wrong flag mask; the fixture now sets the logon environment and creates the profile folders the probe names (a no-op on Windows), and the mask is fixed.
Windows / compositor / hardware evidence and exact versions: m9-inherit-windows, windows-2025, Windows Server 2025 24H2 build 10.0.26100.33674: probe r1 44077468717, r2 44079918869, r3 44080807126 (from 71c8f32; the fixture's expectations), docs/m9-evidence/task22-shell-idlist-probe-r{1,2,3}-windows. Native fixture run r1 44149264921 (from 8afad75) ran m9_shell_idlist against the embedded probe run r3: m9 shell idlist: pass, exit 0, docs/m9-evidence/task22-shell-idlist-r1-windows (the case's windows-evidence); its probe output, r4, is identical to r3 (task22-shell-idlist-probe-r4-windows). The same run ran m9_known_folders with the EXPORT-checked ID-list lines: m9 known folders: pass, exit 0 (task22-known-folders-r3-windows, now its case's windows-evidence), and the Task 22 probe (task22-shell-probe-r3-windows; it differs from r2 in four lines only: the position of one User Shell Folders dump line, a stale tail after the NUL of one Shell Folders value, and two NULL-argument return values that are addresses).
Benchmark baseline and result, if applicable: not applicable.
Remaining limitations / external blockers / follow-up owners: virtual folders other than the desktop and This PC have no ID list (E_FAIL, as their paths); Documents is its path, not Windows' library delegate item; folder items hold only the name, so their sizes differ from Windows' and a program reading inside items is unsupported; the item answers IShellItem and IUnknown only (no IShellItem2, IPersistIDList, handlers); SHGetPathFromIDList (unsuffixed), export ordinals and the rest of the namespace (SHParseDisplayName, SHCreateItemFromIDList, IShellFolder) stay missing; no host unit test: the code is guest-only and the fixture covers it.
Finished UTC and final revision or working-tree diff hash: 2026-11-17, the commit that adds this record.
```

### Task 23 [DONE] — Complete sent messages, modal reentrancy and MsgWait integration

**Dependencies:** 07, 08, 20, 21. **Primary files:** user32 and host window/queue state;
NT wait adapters; COM apartment pump hooks; window timer APIs.

**Implementation instructions**

1. Extend Task 04 queues with sent-message envelopes distinct from posted/input/
   paint/timer messages. Implement SendMessage/SendMessageTimeout, ReplyMessage,
   InSendMessage-style queries and the exact A/W APIs in the ledger. Preserve
   pointer-width WPARAM/LPARAM/LRESULT and callback thread identity.
2. Handle cross-thread synchronous send, reciprocal sends, nested callbacks,
   window destruction while sent work is pending, and callback exceptions.
   A sender waiting for another thread must service allowed incoming sent work;
   a lock-held synchronous roundtrip is not an acceptable implementation.
3. Implement `MsgWaitForMultipleObjects(Ex)`, QS_* masks, queue-status state,
   `MWMO_INPUTAVAILABLE`, alertable returns, wait-any/all, timeouts and WM_QUIT
   through Task 06. Test already-observed vs newly available queue input and
   avoid busy polling. Max-handle limits include the queue slot correctly.
4. Implement window timers and baseline modal/STA pumping. Timer and paint
   generation follow Windows priority/coalescing rules rather than flood one
   posted-message FIFO. Complete COM's real UI-pump integration from Task 21.
5. Add A/W window-class/procedure thunking as assigned, keeping guest ACP and
   UTF-16 distinctions explicit. Define cross-process message scope separately;
   do not pass raw pointers across application address spaces.

**Validation:** native two-thread send/reply/deadlock fixtures; nested modal loop
and destruction; queue-mask/old-input/wait-all/APC combinations; STA callback
while waiting. [Windows messages](https://learn.microsoft.com/en-us/windows/win32/winmsg/about-messages-and-message-queues).

**Completion items**

- [x] Sent/posted/input/paint/timer semantics are separated and verified (`conformance:m9_msg`, a self-checking fixture that runs the native probe and compares every line with native probe run r2, passes natively in run 43895660831, `docs/m9-evidence/task23-msg-r5-windows`, and under minwine 3 of 3; `nt_layer::messages` keeps sent envelopes, posted messages, the quit flag, generated WM_PAINT and WM_TIMER apart, with Windows' order and status bits, unit-tested against the r1 sequences; D329, D330).
- [x] MsgWait handles, queues, APCs and shutdown without lost wakes or busy loops (MsgWaitForMultipleObjectsEx is one engine wait over the caller's objects and the queue's readiness source, armed under the window-state lock; GetMessage, WaitMessage and a sender's wait are engine waits on the source; SDL events wake queues through a platform waker; process exit cancels them as any engine wait; the 4 ms polling loop of Task 04 is gone; the msgwait family's handle limit, wait-all, alertable, quit and old/new-input lines match run r2; D331).
- [x] Reciprocal sends and STA/modal pumping complete without violating thread affinity (procedures run on their window's thread; a waiting sender serves its incoming sends, SMTO_BLOCK excepted; a nested modal loop with a cross-thread send and a destroyed window, and combase's STA waits serving sent messages through user32, match run r2's cross, modal and com families; D329, D333).

Execution record
Owner / agent / session: agent session (Claude Code, desktop), 2026-11-16, started from the M9 coordinating session after Task 22 and the Task 14 follow-up (D328).
Claimed UTC: 2026-11-16, at the session's start (the exact time was not recorded). As in Task 22, the claim and progress were kept in the group's notes folder (`task23-progress.md`) instead of a `[PROGRESS]` heading.
Starting branch, HEAD and worktree changes: master at 48bf43f, clean worktree.
Dependency evidence checked: Task 07 [DONE] (D243 to D252: alertable waits and APC delivery through ntdll's `NtTestAlert`, which MsgWait's alertable path uses); Task 08 [DONE] (D253, D254: the timer scheduler; window timers are generated at retrieval instead and bound queue waits); Task 20 [DONE] (D313 to D316; no manifest effect on messages); Task 21 [DONE] (D318 to D322: combase's STA call queues, CoWait and the private pump hook D320 reserved for this task). D69, D72, D233 to D237, D240, D243, D323, D324.
User decisions (2026-11-16, asked in this session before any code): standing approval to dispatch `m9-inherit-windows` for this task's probe and fixture runs, pushing first; breadth "an ANSI twin for every Unicode function the ledger gives Tasks 04 and 23", with SetTimer, KillTimer, CallWindowProcA/W, IsWindowUnicode, RegisterClassA/W, GetMessageTime/Pos/ExtraInfo and GetInputState, RegisterWindowMessageA/W left out; paint as a whole-window flag (show and resize invalidate, WM_PAINT generated after input and before timers, DefWindowProc validates; Task 24 replaces it). The selected targets' user32 imports were read from the copies Task 22 downloaded (`target/m9/task-22/targets`; no new download).
Probe: `tests/guest-progs/m9_msg_probe.c` (case `m9_msg_probe`, observation only, native-windows; every user32 and ole32 function resolved at run time). Runs on `windows-2025` (Windows Server 2025 build 10.0.26100.33674), filed unedited: r1, run 43881530167 from 5f297a8, `docs/m9-evidence/task23-msg-probe-r1-windows/` (exit 0; the COM family hung in an STA's `CoWaitForMultipleHandles(COWAIT_INPUTAVAILABLE)`, so the fatal family did not run); r2, run 43882775295 from cc803de, `docs/m9-evidence/task23-msg-probe-r2-windows/` (exit 0, every family; each COM case in its own family, the two INPUTAVAILABLE cases in an STA time out); r3, the probe's own run in fixture run r1's job (run 43887838739 from 428c7c1), `docs/m9-evidence/task23-msg-probe-r3-windows/` (exit 0; two timer lines differ from r2, now fixture rules).
Decision entries: D329 (`docs/decisions/D329-m9-task-23-sent-messages-procedures-called-by-user32-and-exceptions-amends-d233-d235.md`), D330 (`docs/decisions/D330-m9-task-23-queue-status-retrieval-order-timers-and-paint-generation-amends-d240.md`), D331 (`docs/decisions/D331-m9-task-23-msgwaitformultipleobjects-and-queue-waits-on-the-readiness-source.md`), D332 (`docs/decisions/D332-m9-task-23-ansi-and-unicode-classes-procedures-and-message-conversion.md`), D333 (`docs/decisions/D333-m9-task-23-the-sta-message-pump-and-cowait-window-message-flags-amends-d320.md`), D334 (`docs/decisions/D334-m9-task-23-message-scope-across-processes.md`). Headers of D233, D235, D240 and D320 amended; index regenerated, `decisions --check` 0 (334 entries).
Implementation: 428c7c1 (`crates/nt-layer/src/messages.rs` and its tests: per-thread queues with sent envelopes, callback completions, timers, paint generation, QS_* present and new bits, wake conditions over the queue's `ReadySource`; `windows.rs`: class and window character sets, the paint flag, procedure handles, `PaintSource`; `NtLayer::message_wait`; `crates/nt-types/src/window.rs`: operations 15 to 33 and the record; `crates/runtime/src/windows.rs`: the adapter rewritten so no window procedure is called from the host, creation and destruction in steps, GET/PEEK/SEND/SEND_WAIT/MSGWAIT and timers, engine waits on the queue source, the platform waker; `crates/platform/src/service.rs`: `Client::set_waker`; `guest-dlls/user32`: 60 exports, procedures called in guest code with A/W conversion (`proc.rs`), now importing ntdll and kernelbase; `guest-dlls/combase`: the STA pump through user32, CoWait's flag rule; `crates/com/src/wait.rs`: `Check::Untouched`; xtask's `GUEST_DLLS`); 31b975a (user32's unsafe moved to `ptr.rs` for `check-guest-unsafe`, decision numbers in comments, two fixture rules from probe r3), aac1b67 and d6dfbbb (a fixture rule each from native fixture runs r2 and r3, D333's note), c2c52a5 (an STA wait with both dispatch flags wakes for new input and dispatches what is queued, D333, from fixture run r4); the bookkeeping commit after it.
Shared functions edited, with their callers (`codegraph_explore`): `Queues::{post, quit, peek, remove_window, ensure}` (replaced; callers were the runtime adapter only); `Runtime::shutdown_windows` (caller `shutdown_thread` in spawn.rs: no longer calls guest code, ends the thread's queue); `Runtime::window_request` (caller `dispatch.rs`'s local call 83); `nt_abi::window::decode` (range to `LAST`); `platform::service::Owner::run` (its pumps now call the waker; tests in service.rs unchanged and passing); combase `drain`, `wait_reply`, `sta_wait` and `CoWaitForMultipleHandles/Objects` (callers in combase only); `com::wait::{check_handles, check_objects}` (combase's CoWait functions and the com tests).
Tests: `nt-layer` `messages::tests` (10: queues and filters, quit rules, status bits of run r1, input waits, sync sends with early replies and timeouts, notify and callback sends, sent before posted, destroyed windows and ended threads, reciprocal sends, timers and paint order); runtime `dispatch::tests::windows` (2, rewritten: creation steps and rollback with a caller that panics if the host enters guest code; output faults, quit, pointer messages, status bits, a timer); `com` tests (the CoWait flag rule). The fixture `tests/guest-progs/m9_msg.c` (case `conformance:m9_msg`, nested-wayland, physical-desktop and native-windows) runs the probe and compares each line with r2's, embedded unedited with `#embed`, under stated rules (Windows' own system messages, values that differ between native runs, a register, the documented COWAIT_INPUTAVAILABLE departure). Under minwine with release guest DLLs: `cargo xtask conformance --repeat 3 m9_msg m9_com m9_com_nowindow m9_com_pump m9_window m9_callback_abi m9_platform_video`, all ok 3 of 3.
Native fixture runs (standing approval of this session): r1, run 43887838739 from 428c7c1, `docs/m9-evidence/task23-msg-r1-windows/`, "m9 msg: pass", exit 0, its probe run filed as probe r3; r2, run 43890992943 from 31b975a, `task23-msg-r2-windows/`, exit 1: `cross-callback-before-peek` 0 where r1 to r3 printed 1 (whether a callback's result comes during the next send or at the next peek is timing on Windows), now a rule (aac1b67); r3, run 43892493996 from aac1b67, `task23-msg-r3-windows/`, exit 1: an STA CoWait with both dispatch flags dispatched the posted message, now a rule (d6dfbbb); r4, run 43894026034 from d6dfbbb, `task23-msg-r4-windows/`, exit 1: the same wait removed the thread message; two of ten native samples, both when Windows' own windows' messages woke the wait, so combase models it (c2c52a5, D333); r5, run 43895660831 from c2c52a5, `m9_msg.exe` sha256 eee673a06d19ecbd7ba6d90f84dbe683002eb7a593fa96ed7b863ed60836aad6, "m9 msg: pass", exit 0, every family ok; evidence `docs/m9-evidence/task23-msg-r5-windows/` (the case's `windows-evidence`; `cargo xtask m9-check --profile native-windows m9_msg`: `pass (recorded)`).
Ledger (`docs/m9-api-scope.tsv`, regenerated with `docs/m9-ledger.awk`; before: `target/m9/task-23/ledger-before.tsv`): T23 owns 43 rows, from 13: its 12 public rows move from `missing` to `partial`, and 30 user32 rows join from `POST` through the extended `messages` rule (SetTimer, KillTimer, CallWindowProcA/W, IsWindowUnicode, RegisterClassA/W, GetMessageTime/Pos/ExtraInfo, GetInputState, PostThreadMessageA and the ANSI twins RegisterClassExA, UnregisterClassA, CreateWindowExA, DefWindowProcA, PostMessageA, PeekMessageA, GetMessageA, DispatchMessageA, Get/SetWindowLong(Ptr)A, GetClassLong(Ptr)A, SendMessageA, SendMessageTimeoutA, SendNotifyMessageA, SendMessageCallbackA), all `partial`, target M9 (a `plan` line in `api/scope.txt`). The private row `sent-message-bridge` stays `missing` as every private row does until Task 47. No other task's row moves. `api/status.txt`: 42 user32 lines (`tests=m9_msg`); `api/STATUS.md` regenerated; `api-status --check` and `--strict` 0. The ANSI twins of Task 04's unimplemented Unicode rows (SetClassLongA/PtrA, GetWindowTextA, SetWindowTextA) stay `POST` with their Unicode rows' owner deciding.
Benchmark: none needed: the sync engine is unchanged (no new object kind or path; queue waits use `wait_with` and `WaitOp::add_ready` as they were), and NT waits keep their code (D323, D324); `event-ping-pong`, `wait-multiple` and `threadpool-work` do not reach user32.
Remaining limitations / follow-ups: no window text storage (DefWindowProc's WM_SETTEXT/WM_GETTEXT); `IsWindow` and Task 04's other missing rows stay Task 04's; no hung-thread detection (SMTO_ABORTIFHUNG never aborts); an STA's COWAIT_INPUTAVAILABLE returns S_OK where Windows did not return (D333); thread timer ids are minwine's (`0x70000000 + n`, D330); paint is a whole-window flag until Task 24; HWND_BROADCAST reaches this process's windows only and its sends do not wait (D334); messages between processes are not provided (D334); GetInputState is always FALSE until Tasks 27 and 28 produce input.
Checks: `cargo xtask ci --without-math-reference` 0 (`target/m9/task-23/logs/ci-3.log`, at c2c52a5; `ci-1.log` failed `check-guest-unsafe` on user32's guarded callers, moved to `ptr.rs`; `ci-2.log` 0 at 31b975a); `cargo xtask guest-dlls --release`, `check-guest-binaries` and `check-guest-unsafe` 0; guest clippy (`-p user32 -p combase -p ole32`) clean; host clippy of the touched crates clean; `decisions --check` 0 (334 entries); `api-status --check` and `--strict` 0; the full `cargo xtask conformance` 145 ok and 53 M9 cases skipped (run by `m9-check`), none failed (`target/m9/task-23/logs/conformance-all.log`); `cargo xtask conformance --repeat 3 m9_msg m9_com m9_com_nowindow m9_com_pump` ok 3 of 3 at c2c52a5; `cargo fmt --check` clean in the host workspace; in the guest workspace it differs only in `guest-common`'s `platform.rs` and ntdll's `actctx.rs` line 405, older than this task (as Task 21 recorded) and left as they are.
Finished UTC and final revision or working-tree diff hash: 2026-11-16; the record's commit follows c2c52a5 (code unchanged since that revision, which native fixture run r5 built).

### Task 24 [DONE] — Implement the GDI clear/blit subset and real paint presentation

**Dependencies:** 23. **Primary files:** new `guest-dlls/gdi32`;
safe bitmap/DC logic and HWND backing surfaces; user32 painting APIs;
SDL surface/texture presentation boundary; image fixtures.

**Implementation instructions**

1. Implement the frozen minimal GDI set: DC acquire/release, compatible memory
   DC/bitmap, DIB sections, object select/delete, solid brushes, FillRect/PatBlt,
   required BitBlt/StretchDIBits modes and BeginPaint/EndPaint/invalidate/validate.
   State exact supported formats, clipping, orientation, ROPs and alpha rules.
   Text/fonts/paths/full GDI are outside this subset unless a target adds them.
2. Separate guest DIB memory from owned presentation memory. Validate strides,
   negative heights, multiplication overflow, rectangles, selected-object
   lifetimes and concurrent writes. Use guarded copies when presenting guest
   backing; an invalid bitmap pointer is a guest error, never a host SDL crash.
3. Track update regions and WM_PAINT generation/validation, including exposure,
   resize, hidden/minimized state and child clipping. Present real buffers on
   the main thread after configure; do not mark a window painted just because
   BeginPaint returned an HDC.
4. Use SDL's software window surface or a pinned supported renderer for 2D blit,
   explicitly recording the actual backend. This does not require a guest Vulkan
   translation layer. Preserve a future single-render-owner surface contract for
   M10; no simultaneous GDI/WSI writers to one surface.

**Validation:** canonical checkerboard/color/stride fixtures with independent
pixel comparison; mapped Wayland capture; invalid DIB and selected-object tests;
resize/repaint loops and full resource reclamation.

**Completion items**

- [x] SDL-free guests visibly clear and blit correct pixels through GDI (`conformance:m9_gdi`: a WS_POPUP window painted with BitBlt and StretchDIBits in WM_PAINT and read back through its DC equals the checkerboard and pattern the fixture computes, 50 rounds; the probe's window family (erase, clipped fills, GetDC/GetWindowDC drawing, another thread's DC, window-to-window, DIB-to-window blits) equals native r3 pixel for pixel; the compositor capture of the hold window (`tools/gdi/capture_check.py`, `docs/m9-evidence/task24-gdi-capture-r1`): exact quadrant colours and 64 of 64 checkerboard cells on the COSMIC desktop; D337).
- [x] Paint lifecycle, bitmap/DC ownership and failure paths have tests (`nt_layer::windows::paint_tests` and the runtime resize loop: update regions, erase, BeginPaint, compositor resizes; `gdi::objects` tests: stock objects, doomed selected bitmaps, DC ownership by thread, destroyed windows' DCs, a DIB section on an unmapped pointer, 20,000 rounds leaving no object; `platform` frames test: present on show, coalesced requests, expose; the probe's objects, dibs, window and limits families compared with native r3 by the fixture; D335, D336).
- [x] Pixel proof and declared format/ROP limitations are recorded separately from build success (pixel proof: `gdi::evidence` replays 440 pixel lines of native probe r3, `conformance:m9_gdi` passes natively in runs 43938676978 and 43939251533 and under minwine 3 of 3, the compositor capture; declared limits in D335 (8 bpp colour matching, no 4/8 bpp GetDIBits output, no drawing on the screen DC, no hSection, no text/fonts/pens/palettes, BLACKONWHITE only) and D338 (the pixel rules), each a stated fixture rule where it shows).

Execution record
Owner / agent / session: agent session (Claude Code, desktop), 2026-11-16, started from the M9 coordinating session's Task 23 session.
Claimed UTC: 2026-11-16, at the session's start (the exact time was not recorded). As in Tasks 22 and 23, the claim and progress were kept in the group's notes folder (`task24-progress.md`) instead of a `[PROGRESS]` heading.
Starting branch, HEAD and worktree changes: master at a4612bc, clean worktree.
Dependency evidence checked: Task 23 [DONE] (D329 to D334: procedures called by user32 under the kernel-callback policy, which WM_NCPAINT and WM_ERASEBKGND use; WM_PAINT generated after input and before timers, D330, whose whole-window flag this task replaces; MsgWait and queue waits on the readiness source, which invalidations notify). D92, D231, D236, D237, D241, D317.
User decisions (2026-11-16, asked in this session before any code): breadth "ledger + SDL framebuffer": the 27 ledger rows, PatBlt and CreateRectRgn, and GetDIBits, CreateBitmap and GetObjectA (SDL2/SDL3's GDI framebuffer and cursors), palettes out; standing approval to dispatch `m9-inherit-windows` for this task's probe and fixture runs, pushing first; the mapped capture by `cosmic-screenshot` while the fixture holds its window, committing only the window's crop and hashes (the user approved the portal's prompt for the second attempt). The selected targets' gdi32 and user32 imports were read from the copies Task 22 downloaded (`target/m9/task-22/targets`; no new download).
Probe: `tests/guest-progs/m9_gdi_probe.c` (case `m9_gdi_probe`, observation only, native-windows; every gdi32 and user32 function resolved at run time). Runs on `windows-2025` (Windows Server 2025 build 10.0.26100.33674), filed unedited: r1, run 43911673765 from c40273d, `docs/m9-evidence/task24-gdi-probe-r1-windows/` (exit 0, every family); r2, run 43912885897 from c4b4f66, `task24-gdi-probe-r2-windows/` (adds stretch groupings, mono dithering, system colours, stock object bytes, GetDIBits edges); r3, run 43918975088 from 35219ef, `task24-gdi-probe-r3-windows/` (adds two-axis one-pixel stretches, StretchDIBits groupings, unreadable bits, GetDIBits descriptions; equal to r2 on all 993 common lines); r4 and r5, the probe's own runs in fixture runs r1 and r2 (`task24-gdi-probe-r4-windows/`, `-r5-windows/`): equal to r3 but for GetDIBits to 8 bpp (Windows' own matching varies) and the DC-cache relation of updatewindow-ps (r4, r5) and sysbrush-ps.
Decision entries: D335 (`docs/decisions/D335-m9-task-24-gdi32-the-clear-blit-subset-objects-and-declared-limits.md`), D336 (`docs/decisions/D336-m9-task-24-paint-lifecycle-update-regions-erase-and-window-dcs-amends-d330.md`, amends D330), D337 (`docs/decisions/D337-m9-task-24-window-frames-and-presentation-on-the-original-main-thread-amends-d236.md`, amends D236), D338 (`docs/decisions/D338-m9-task-24-pixel-rules-taken-from-native-runs.md`). Headers of D236 and D330 amended; index regenerated, `decisions --check` 0 (338 entries). D336 says a released window DC comes back to the next BeginPaint "as Windows does": probe runs r4 and r5 showed Windows' cache does not always (the fixture's ERASEDC rule); minwine's choice stands.
Implementation: 0503621 (`crates/gdi`: new, safe, host-tested: `rect`, `region` (banded), `format` (pixel formats, layouts, guarded guest bits, the monochrome dither), `dib` (BITMAPINFO rules), `rop`, `stretch`, `blit`, `objects` (the handle table and every operation), `stock` (stock pen and font bytes from r2); `guest-dlls/gdi32`: new, 19 exports, base 0x3FF8_0F00_0000, imports ntdll; user32: 13 paint exports, DefWindowProc's WM_PAINT and WM_ERASEBKGND, WM_NCPAINT and WM_ERASEBKGND on show and visible creation; `crates/nt-layer/src/windows.rs`: client size, update region, erase, internal-paint, frame and unerased state; `crates/nt-types/src/window.rs`: operations 34 to 63; `crates/runtime/src/paint.rs`: the operations, frames, display query; `windows.rs`: frames per window, compositor resizes, internal paint at retrieval; `crates/platform`: `video::Frame`, attach/detach/present, presentation on show, request and expose; `crates/sys/src/sdl.rs`: `present` through SDL's window surface, `display`, `WindowEvent::Exposed`; xtask's `GUEST_DLLS`; `docs/abi.md`), adbda82 (the fixture's ERASEDC rule from fixture run r1's probe); the bookkeeping commit after it.
Shared functions edited, with their callers (`codegraph_impact`): `Windows::reserve` (`create_window`, `window_call`); `Windows::needs_paint` and the `PaintSource` impl (`next`, `msg_wait`, `window_call`); `post_events` (`install_waker`, `native_events`, and through them `next`, `send_wait`, `msg_wait`, `window_call`); `sys::sdl::Owner::show_window` and `pump` (platform's `Command::run` and `SdlBackend`); platform `Owner::run` and `pump_events` (its tests and the runtime's platform thread). Calls through struct fields (`self.windows`, `self.gdi`, `self.frames`, `self.platform`) are not resolved by codegraph; those were followed by reading the adapter.
Tests: `gdi` 12 unit tests and `tests/evidence.rs` (440 lines of native r3: pixels, formats, dibits and extra families, but the D335 skips); `nt-layer` `windows::paint_tests` (2); runtime `windows::resize_tests` (100 compositor resizes); `platform` `frames_present_on_show_on_request_coalesced_and_on_expose`; the fixture `tests/guest-progs/m9_gdi.c` (case `conformance:m9_gdi`, nested-wayland, physical-desktop and native-windows) runs the probe and compares each line with r3's, embedded unedited with `#embed`, under stated rules (GetSysColor, 8 bpp matching and 4/8 bpp GetDIBits, the resize family's SetWindowPos, display-dependent caps, Task 25's messages in traces, the DC-cache relation), then its own canonical checks (checkerboard, colours in 32/24/16 bpp, strides and padding, a painted window read back, 50 window rounds, 10,000 objects); `m9_gdi.exe hold <ms>` for the capture. Under minwine with release guest DLLs: `cargo xtask conformance --repeat 3 m9_gdi m9_msg m9_window m9_com m9_com_nowindow m9_com_pump m9_platform_video m9_callback_abi`, all ok 3 of 3.
Mapped Wayland capture: `docs/m9-evidence/task24-gdi-capture-r1/` (`capture.txt`, `capture-check.txt`, `crop.png`, `hold.log`, `SHA256SUMS`): COSMIC (cosmic-comp 1:1.11.0-1.1), the hold window at scale 1, four exact quadrant colours and 64 of 64 checkerboard cells, "capture: pass"; the full-desktop screenshot is kept only as its SHA-256 (c5f65bccb50e2f8cc194d31444a250100a7a60809ce6c265391512baa1fd1621).
Native fixture runs (standing approval of this session): r1, run 43938676978 from 0503621, `docs/m9-evidence/task24-gdi-r1-windows/`, "m9 gdi: pass", exit 0, its probe run filed as probe r4 (the DC-cache line, then a rule, adbda82); r2, run 43939251533 from adbda82, `m9_gdi.exe` sha256 4304b27a6ec6f31e4df858a1ba11fe74e9461ec305e603f33effeca11a5f001c, "m9 gdi: pass", exit 0, every family ok; evidence `docs/m9-evidence/task24-gdi-r2-windows/` (the case's `windows-evidence`; `cargo xtask m9-check --profile native-windows m9_gdi`: `pass (recorded)`).
Ledger (`docs/m9-api-scope.tsv`, regenerated with `docs/m9-ledger.awk`; before: `target/m9/task-24/ledger-before.tsv`): T24 owns 32 rows, from 27: the 27 move from `missing` to `partial`, and PatBlt, CreateRectRgn, GetDIBits, CreateBitmap and GetObjectA join from `POST` through the extended `paint-gdi32` rule; all target M9 (`plan` lines in `api/scope.txt`). No other task's row moves. `api/status.txt`: 13 user32 and 19 gdi32 lines (`tests=conformance:m9_gdi,gdi::evidence`), all `partial`; `api/STATUS.md` regenerated; `api-status --check` and `--strict` 0.
Benchmark: none needed: no hot path of earlier work changed (window creation allocates the client frame once; queues and waits are unchanged); GDI itself is new.
Remaining limitations / follow-ups: D335's declared limits (colour matching into 256-entry tables, no 4/8 bpp GetDIBits output, no drawing on or reading from the screen DC, no hSection sections, no text, fonts, pens, paths, palettes, SetBkColor/SetTextColor or SetStretchBltMode, no GDI batching or GdiFlush export); no child windows, caret or minimized state (Tasks 25 and 26); the client is the whole SDL window (no non-client frame) and a compositor resize erases at BeginPaint, not during the resize (D336); a guest-driven resize loop waits for Task 25's SetWindowPos (resizes are tested on the host and in the native probe); GetDeviceCaps reports 96 dpi until Task 25; WM_SIZE at creation, WM_SHOWWINDOW and WM_WINDOWPOSCHANGED are Task 25's (fixture TRACE rule).
Checks: `cargo xtask ci --without-math-reference` 0 (`target/m9/task-24/logs/ci-3.log`; `ci-1.log` failed on `cargo fmt --check`, `ci-2.log` on a clippy type in a platform test, both fixed); `cargo xtask guest-dlls --release`, `check-guest-binaries` and `check-guest-unsafe` 0; guest clippy (`-p user32 -p gdi32`) clean; `decisions --check` 0 (338 entries); `api-status --check` and `--strict` 0; the full `cargo xtask conformance` 145 ok and 55 M9 cases skipped (run by `m9-check`), none failed (`target/m9/task-24/logs/conformance-all.log`); `cargo xtask conformance --repeat 3` of the window cases ok 3 of 3 (`conformance-repeat.log`); `cargo xtask m9-check --profile native-windows m9_gdi`: pass (recorded).
Finished UTC and final revision or working-tree diff hash: 2026-11-16; the record's commit follows adbda82 (code unchanged since that revision, which native fixture run r2 built).

### Task 25 [DONE] — Implement DPI, monitor topology, resizing and fullscreen

**Dependencies:** 20, 24. **Primary files:** user32 display/DPI APIs;
manifest startup state; safe coordinate model; SDL display/window boundary.

**Implementation instructions**

1. Model Windows client/window/virtual-desktop coordinates separately from SDL
   logical coordinates and buffer pixels. Define checked conversion and rounding
   in one module; do not apply fractional scaling twice. Stable monitor identity
   must survive an SDL display-list reorder.
2. Implement the ledger's DPI awareness contexts, GetDpiForWindow/Monitor paths,
   coordinate conversion, adjusted rectangles and DPI-change notifications.
   Support unaware/system/per-monitor modes as explicitly declared, with thread
   overrides and manifests. Do not infer physical millimeter accuracy from scale.
3. Handle configure/resize as asynchronous acknowledgements: actual drawable
   dimensions drive GDI buffers and WM_SIZE/WM_DPICHANGED ordering. Test moving
   between unequal/fractionally scaled outputs, odd sizes, disconnect/reconnect
   and rendering while the previous-size buffer is still owned by presentation.
4. Implement monitor enumeration, display mode queries and fullscreen transitions
   through SDL/Wayland. Distinguish compositor fullscreen from physical display
   mode changes. If the compositor cannot grant exclusive mode/refresh changes,
   report the documented supported behavior and status/partial boundary; never
   claim a hardware mode changed from a resized buffer.
5. Keep synthetic Windows virtual-desktop geometry self-consistent where Wayland
   does not expose global positions. Record unavailable global placement/mouse
   queries accurately rather than presenting fabricated compositor coordinates.

**Validation:** native Windows semantic fixtures plus physical Wayland tests at
100%, 125%, 150%, 175%, 200%, mixed outputs and output hotplug; pixel dimensions,
coordinate round trips and fullscreen restore. [SDL DPI model](https://wiki.libsdl.org/SDL3/README-highdpi).

**Completion items**

- [x] Manifest/thread DPI state, size conversions and notifications agree (contexts, manifests, setters, thread overrides and the thread's context inside window procedures equal native probe runs r3 and r5 in all 29 child processes (`conformance:m9_dpi`'s aw and contexts families, `display::evidence` `contexts_match_run_r3`); metrics, AdjustWindowRectEx(ForDpi) and the non-client metrics at 21 DPIs replay r3 (`metrics_match_run_r3`, `adjusted_rectangles_match_run_r3`, `nonclient_metrics_match_run_r3`); the live views check converts one window's rectangles between the unaware and per-monitor views and back; WM_DPICHANGED with WM_GETDPISCALEDSIZE on an output change and on a monitor's rescale, desktop runs `mixed-drag`, `scale-change-live`, `hotplug` and the runtime test `a_window_on_another_output_moves_then_changes_dpi`; D339, D340).
- [x] Real fractional/mixed-output fullscreen and resize behavior is captured (`docs/m9-evidence/task25-physical-wayland`: COSMIC with DP-1 at 100, 125, 150, 175 and 200% beside DP-2 at 80%: `m9-check --profile physical-desktop --allow-physical-desktop m9_dpi` passes at each scale, its live part covering resize with the compositor's answer, minimize/maximize/restore and a covering popup's fullscreen and restore; screenshots of an unaware, a system-aware and a per-monitor-v2 window checked by `tools/dpi/capture_check.py` at each scale (sizes and grid spacing in logical units); a user drag between the outputs, a live rescale and an unplug/replug of DP-2 with all windows surviving; D340, D341, D342).
- [x] Compositor-managed geometry/mode limits remain explicit and do not imply device changes (D342: ChangeDisplaySettings modes are emulated for the process only, the output's mode never changes, a covering window becomes compositor fullscreen and its frame is scaled with the aspect kept; D340: positions are minwine's record, the raw DPI is ERROR_NOT_SUPPORTED as for a Windows display without a size; D341: compositor sizes and states are acknowledgements or geometry work, Wayland's minimized state is not observable; every Task 25 row `partial` in `api/status.txt` with these limits; the fixture's live fullscreen check passes natively and on the desktop).

Execution record
Owner / agent / session: agent session (Claude Code, desktop), 2026-11-16, started from the M9 coordinating session.
Claimed UTC: 2026-11-16, at the session's start (the exact time was not recorded). As in Tasks 22 to 24, the claim and progress were kept in the group's notes folder (`task25-progress.md`) instead of a `[PROGRESS]` heading.
Starting branch, HEAD and worktree changes: master at 5d34e8b, clean worktree.
Dependency evidence checked: Task 20 [DONE] (D314: the compiled process context, from which the host reads the manifest's DPI settings before guest code); Task 24 [DONE] (D335 to D338: frames, presentation on the original main thread, paint lifecycle; D336 and D337 amended here). D92, D231, D236, D237, D241, D317.
User decisions (2026-11-16, asked in this session before any code): breadth "ledger + targets": the 37 ledger rows plus AdjustWindowRect, ClientToScreen, ScreenToClient, Begin/Defer/EndDeferWindowPos, EnumDisplayDevicesW, SystemParametersInfoA/W/ForDpi (subset), SetProcessDPIAware, IsProcessDPIAware, IsValidDpiAwarenessContext, AreDpiAwarenessContextsEqual, GetAwarenessFromDpiAwarenessContext and EnableNonClientDpiScaling (cursor functions Task 28's, WindowFromPoint Task 26's, QueryDisplayConfig out); display modes emulated per process; Windows' frame geometry (amends D336); standing approval to dispatch `m9-inherit-windows` for this task's probe and fixture runs, pushing first. Later, the physical Wayland session with the user present: scale changes with `cosmic-randr` (restored to 100% afterwards), screenshots, drags, an unplug/replug of DP-2, and the pointer kept on DP-1 for the desktop conformance runs. The targets' imports and manifests were read from Task 22's copies (`target/m9/task-22/targets`; no new download).
Probe: `tests/guest-progs/m9_dpi_probe.c` (case `m9_dpi_probe`, observation only, native-windows; user32, gdi32 and shcore resolved at run time; 29 child processes with their own manifests or first setters). Runs on `windows-2025` (Windows Server 2025 build 10.0.26100.33674), filed unedited: r1, run 43946106606 from d783dfd (died with 0xC000041D at EnumDisplayMonitors with a NULL callback, which Windows calls back from the kernel); r2, run 43946622197 from 7919c18; r3, run 43947414727 from a8ab5f0 (every family; more DPIs and DefWindowProc's WM_DPICHANGED per awareness); r4 to r7, the probes of fixture runs r1 to r4 (runs 43957236838, 43967288572, 43969319109, 43970004261; r5 to r7 add `proc-ctx-*`, the thread's context inside window procedures; equal to r3 but for display-dependent lines and activation timing). `docs/m9-evidence/task25-dpi-probe-r{1..7}-windows/`.
Decision entries: D339 (`docs/decisions/D339-m9-task-25-dpi-awareness-contexts-manifests-and-the-process-setters.md`), D340 (`docs/decisions/D340-m9-task-25-the-coordinate-views-monitors-and-the-sdl-buffer-amends-d337.md`, amends D337), D341 (`docs/decisions/D341-m9-task-25-window-geometry-frames-setwindowpos-showwindow-and-compositor-answers-amends-d336.md`, amends D336), D342 (`docs/decisions/D342-m9-task-25-display-modes-emulated-per-process-and-compositor-fullscreen.md`), D343 (`docs/decisions/D343-m9-task-25-system-metrics-frames-and-systemparametersinfo-from-native-tables.md`). Headers of D336 and D337 amended; index regenerated, `decisions --check` 0 (343 entries).
Implementation: 224c515 (`crates/display`: new, safe, host-tested: `dpi` (contexts, manifests, setters, MulDiv), `metrics` (GetSystemMetrics(ForDpi), frames, AdjustWindowRectEx, non-client metrics, from r3's tables), `topology` (outputs, stable monitors, the views, the synthetic virtual desktop, emulated modes); `crates/runtime/src/geometry.rs`: bridge operations 64 to 89; `guest-dlls/user32/src/geometry.rs`: 48 exports with SetWindowPos, ShowWindow, placements and DeferWindowPos in Windows' order; `guest-dlls/shcore`: new, 5 exports, base 0x3FF8_1000_0000; `crates/nt-layer/src/windows.rs`: per-window geometry and the display state; `crates/nt-types/src/window.rs`; `crates/platform` and `crates/sys/src/sdl.rs`: high-density windows, resize, fullscreen, state, place, the display list, letterboxed present; `crates/gdi`: the display's size and DPI for GetDeviceCaps; `docs/abi.md`); 42dc7d3 (from the desktop runs: window procedures in their window's DPI context, an output change as a move then WM_DPICHANGED from the old DPI, WM_DPICHANGED on a monitor's rescale, stale DPI work dropped, the SDL window's logical size kept at a DPI change; fixture rules SYSDPI and SYSCTX); c1109ad (CallWindowProc in the window's context, from probe r5; fixture against probe r5); e2cb216 (the TRACE rule for the activation's WM_WINDOWPOSCHANGED, from fixture run r3).
Shared functions edited, with their callers (`codegraph_impact` / `codegraph_callers`): `sys::sdl::Owner::create_window` (platform `video::Command::run`); `Owner::present` (platform `SdlBackend::present`); `WindowEvent` (platform `pump_events`/`window_events`, runtime `post_events`, `native_events`, `install_waker`, the resize test); runtime `post_events` (`install_waker`, `native_events`, tests); `geometry_event` (`post_events`); `logical_request` (`pos_commit`, `dpi_change`); gdi `objects::Display` and `caps` (`paint_call`, gdi tests); user32 `call_proc`'s callers `serve`, `send`, `dispatch`, `notify` (now through `call_window`) and `call_window_proc` (`CallWindowProcW/A`). Calls through struct fields (`self.windows`, `self.frames`, `self.platform`) are not resolved by codegraph; those were followed by reading the adapter.
Tests: `display` unit tests (MulDiv, contexts, manifests and setters, measured DPIs, display metrics, frames, mixed outputs in every view, identity across reorder and reconnect, modes and emulation) and `tests/evidence.rs` (r3's metrics, adjusted rectangles, non-client metrics and contexts); runtime `geometry_tests` (compositor sizes become geometry work; a window on another output moves, then changes DPI, once on a rescale) and `geometry_operations_check_their_arguments`; the fixture `tests/guest-progs/m9_dpi.c` (case `conformance:m9_dpi`, nested-wayland, physical-desktop, native-windows): the probe's lines against r5's under stated rules (DISPLAY, TRACE, NAMES, COMPOSITOR, DWM, ACTNC, ACTNAMES, EMPTY, SYSDPI, SYSCTX; WM_SYNCPAINT left out), then live checks (monitors and metrics, frames, resize with the compositor's answer, views, fullscreen and an emulated mode with its restore); `m9_dpi.exe watch <s> [u|s|p]` for the physical tests; `tools/dpi/capture_check.py`. Under minwine with release guest DLLs on the desktop (pointer on DP-1): `cargo xtask conformance --repeat 3 m9_dpi m9_gdi m9_msg m9_window m9_platform_video m9_callback_abi m9_com m9_com_nowindow m9_com_pump`, all ok 3 of 3 (`target/m9/task-25/logs/conformance-repeat-2.log`).
Physical Wayland (`docs/m9-evidence/task25-physical-wayland/README.md`): COSMIC, DP-1 3840x2160 primary at 100/125/150/175/200% and DP-2 1920x1080 at 80% (77 DPI): m9-check physical-desktop pass and three capture checks pass at every scale; mixed-output drag (WM_DPICHANGED 77 then 192, the size scaled from the old DPI, the user saw the window keep its size); live rescale 200 to 150 to 200%; hotplug of DP-2 with all windows surviving. The three earlier drags and the first hotplug, which found the fixes of 42dc7d3, are kept beside them.
Native fixture runs (standing approval of this session): r1, run 43957236838 from 224c515, `docs/m9-evidence/task25-dpi-r1-windows/` (exit 2: WM_SYNCPAINT in one trace and the restore's WM_DISPLAYCHANGE after ChangeDisplaySettings returns, both Windows' own timing); r2, run 43967288572 from 42dc7d3, `task25-dpi-r2-windows/` (exit 3: activation-dependent minimize flags and the same WM_DISPLAYCHANGE); r3, run 43969319109 from c1109ad, `task25-dpi-r3-windows/` (exit 2: the activation's WM_WINDOWPOSCHANGED in two traces); r4, run 43970004261 from e2cb216, `m9_dpi.exe` sha256 91765457424e8327a5f82ec800ec8678f669059f570513cf062f2eff9180aa45, "m9 dpi: pass", exit 0, every family and live check ok, its probe filed as r7; evidence `docs/m9-evidence/task25-dpi-r4-windows/` (the case's `windows-evidence`).
Ledger (`docs/m9-api-scope.tsv`, regenerated with `docs/m9-ledger.awk`; before: `target/m9/task-25/ledger-before.tsv`): T25 owns 53 rows, from 37: the 37 (32 user32, 5 shcore) move from `missing` (target later) to `partial` (target M9), and the 16 target functions join through the extended `dpi-monitor-user32` rule (`docs/m9-scope-rules.tsv`; `plan` lines in `api/scope.txt`). No other task's row moves; 21 api-set forwarder rows (owner POST) follow their implementations' status from `missing` to `partial`. `api/status.txt`: 48 user32 and 5 shcore lines (`tests=conformance:m9_dpi,display::evidence`), all `partial`; `api/STATUS.md` regenerated; `api-status --check` and `--strict` 0.
Benchmark: none needed: no hot path of earlier work changed beyond one bridge call per window-procedure call (the DPI ENTER, answered 0 when the thread is already in the window's context) and none per GDI or message operation.
Remaining limitations / follow-ups: activation, z-order and focus messages are Task 26's (the fixture's TRACE and ACTNAMES rules); the raw DPI is not reported (no physical size from a scale); Wayland shows no minimized state, so a user's restore of a minimized window is not seen; CW_USEDEFAULT sizes follow r3's rule but the cascade is minwine's; GetWindowDC still draws from the client's origin (D337); an unrecognised `dpiAwareness` falling back to `dpiAware` is unobserved; SystemParametersInfo is the subset D343 lists; the desktop runs need the compositor to map new windows on the primary output (COSMIC maps them on the pointer's); debug-built guest DLLs fail to unwind the probe's caught access violation (0xC00000E5; release builds, which every check uses, are fine; not Task 25's); one present of a window painted before SDL resized its surface showed only later strokes, once, not reproduced in 8 further runs (D337's dirty-rectangle present).
Checks: `cargo xtask ci --without-math-reference` 0 (`target/m9/task-25/logs/ci-6.log`; `ci-4.log` failed on `cargo fmt --check`, fixed); the full `cargo xtask ci` passed fmt, clippy with `crt/math-reference` and the workspace tests, then this session's 50-minute limit stopped it inside the debug `math_reference` suite (`ci-5.log`; `crt` is unchanged by this task); the release `math_reference` suite was still running when this record was written (`math-reference-release.log`); `cargo xtask guest-dlls --release`, `check-guest-binaries` and `check-guest-unsafe` 0; guest clippy (`-p user32 -p shcore`) clean; `decisions --check` 0 (343 entries); `api-status --check` and `--strict` 0; the full `cargo xtask conformance` at 224c515, 145 ok and the M9 cases skipped (run by `m9-check`), none failed (`target/m9/task-25/logs/conformance-full.log`); `cargo xtask conformance --repeat 3` of the window cases ok 3 of 3; `cargo xtask m9-check --profile physical-desktop --allow-physical-desktop m9_dpi` pass at five scales; `cargo xtask m9-check --profile nested-wayland m9_dpi`: skip (no verified nested COSMIC, D238); `cargo xtask m9-check --profile native-windows m9_dpi`: pass (recorded).
Finished UTC and final revision or working-tree diff hash: 2026-11-16; the record's commit follows e2cb216 (code unchanged since that revision, which native fixture run r4 built; the record's commit adds the r4 evidence, the case's `windows-evidence`, this record and a `docs/abi.md` note).

### Task 26 [DONE] — Add focus, clipboard, cursor, popup and desktop integration

**Dependencies:** 23, 25. **Primary files:** user32 window/input/clipboard APIs;
SDL platform service; prefix application metadata and UI conformance fixtures.

**Implementation instructions**

1. Implement activation/focus/enable state, foreground requests, owner/child
   relationships, basic popup/menu/modal behavior and required built-in controls
   from the approved target ledger. Use SDL popup ownership or a specified
   client-rendered child model; a native toplevel is not a Win32 child window.
2. Honor Wayland activation tokens and input serial requirements through SDL
   where exposed. A request to raise/position a window is not proof that the
   compositor granted it. Define logical Windows state vs observed native state,
   refusal handling and supported placement flags without stealing focus.
3. Implement text clipboard open/close/empty/set/get/enumerate/availability,
   CF_UNICODETEXT/declared ANSI conversion, ownership and GlobalAlloc transfer.
   Handle delayed rendering, asynchronous native offers, lost ownership and
   process/window destruction. Avoid deadlocking the SDL owner while requesting
   clipboard data from a guest owner. Primary selection is a separate optional
   capability, not a substitute for the Windows clipboard.
4. Implement cursor shapes/custom cursor lifetime, visibility counts and focus
   transitions. Pointer capture/confinement belongs to Task 28. Generate app-id,
   title, icon and desktop-entry metadata from declared prefix/app identity, with
   no automatic global installation. Supported window-state events follow the
   real compositor; do not manufacture minimized events SDL cannot observe.
5. Document Wayland restrictions: toplevel absolute placement, global cursor
   knowledge, forced foreground and some mode changes. The matrix must distinguish
   protocol/API absence from denial by compositor policy and Windows-local logic.

**Validation:** two original test windows plus an independent native Wayland
clipboard peer; delayed rendering/owner exit, keyboard focus traversal, transient
popup close and activation denial; cursor lifetime during window destruction.
[SDL Wayland behavior](https://wiki.libsdl.org/SDL3/README-wayland).

**Completion items**

- [x] Focus, popup/control and cursor behavior required by selected targets works visibly (on COSMIC with the user present, `docs/m9-evidence/task26-physical-wayland`: focus between two windows by clicking gives each the WM_ACTIVATE, WM_NCACTIVATE, WM_SETFOCUS and WM_KILLFOCUS pairs with the right partners, and another application's focus WM_ACTIVATEAPP(FALSE); SetCursor's hand and I-beam over the windows; a TrackPopupMenu popup closing on an outside click (WM_CAPTURECHANGED, 0); the controls kept through a resize (D403, `resize-after-fix-restore.png`); `m9-check --profile physical-desktop --allow-physical-desktop m9_focus` passes; the fixture's lines against native probe run r3 pass on Windows (fixture run r2) and under minwine; keyboard traversal through IsDialogMessage with posted keys, as r3 drove it, since keyboard and mouse delivery are Tasks 27 and 28).
- [x] Clipboard data/ownership is checked through another client, including failure cases (`session3-clipboard.txt`: minwine to `wl-paste` and `wl-copy` to minwine, both confirmed by the user and by script; the failure found, an offer set before the keyboard focus with serial 0 that COSMIC ignored, traced before and after D403's fix in `clipboard-*-trace.txt`; the `clipboard-unfocused-set` restriction; the selection gone with its owner, no keeper (D376, D400); delayed rendering for another client with the bounded render wait, slice 5b with `wl-paste`; ownership, delayed rendering both threads and owner exit against r3's `cb-*` lines).
- [x] Activation/placement limitations and actual app identity are observable in diagnostics (`restriction` lines once per kind, D376: `foreground-denied` with the attention request when SetForegroundWindow is refused while the user is in another application (`session2-guided.txt`), `focus-on-show`, `clipboard-unfocused-set`; the identity line at the first toplevel, as logged this session: `app identity: app id minwine.v-none (derived), name "v-none"; xdg-toplevel-icon-v1 not tried (no icon yet)`, with `--app-id` and `minwine desktop-entry`, D375, D400).

Execution record
Owner / agent / session: agent session (Claude Code, desktop), 2026-11-18 to 2026-11-22.
Claimed UTC: 2026-11-18T18:44Z, before any implementation edit; progress notes in the group's notes folder (`task26-progress.md`), as in Task 25.
Starting branch, HEAD and worktree changes: master at cf9914e, clean worktree.
Dependency evidence checked: Task 23 [DONE] (D330 to D334: queues, MsgWait, A/W conversion, the STA pump, message scope); Task 25 [DONE] (D339 to D343: DPI, coordinate views, geometry; D341 leaves activation to this task). D344 (no focus model, cursor and icon class values refused, SetParent to a window refused), D336 (WS_CHILD refused), D321 (`DoDragDrop` missing, ole32's own drop-target table), D332 (dialog and control conversions), D242 (targets).
User decisions (2026-11-18, asked in this session before any code; D365, `docs/decisions/D365-m9-task-26-scope-the-child-window-model-and-the-users-standing-approvals.md`): scope "ledger + groups + dialogs, plus comctl32" (the 36 rows; window relations, properties, clipboard extras, cursors/icons/images, caret, menus; dialog manager, MessageBox and the Button, Static, Edit, ListBox, ComboBox and ScrollBar classes; cheap helpers; a new comctl32 guest DLL; hooks, DDE and the other unowned imports left out; SetCapture records the capture window only, confinement is Task 28's); the hybrid child-window model (client-drawn WS_CHILD, SDL popups for menus/drop-downs/tooltips, owned windows as transient toplevels); standing approval to push master and dispatch `m9-inherit-windows` for this task's runs; physical-desktop runs needing no hands at any time, others asked for. The targets' imports were regenerated from Task 22's copies (`target/m9/task-22/targets`; 349 imports, 240 missing, equal to the prompt's list).
Probe: `tests/guest-progs/m9_focus_probe.c` (case `m9_focus_probe`, observation only, native-windows; every user32, gdi32, ole32 and comctl32 function resolved at run time; 16 families). Runs on `windows-2025` (Windows Server 2025 build 10.0.26100.33674), filed unedited: r1, run 44387504010 from b1e3d61 (the dialog family faulted on a NULL dialog template, Windows' own 0xc0000005; DoDragDrop waited for input past 60 s); r2, run 44388701372 from ba7e6f1 (msgbox timed out: MB_OK's only button is id 2); r3, run 44389690549 from 31b2db4 (every family, "observe done"). `docs/m9-evidence/task26-focus-probe-r{1,2,3}-windows/`.
Design decisions (2026-11-18, from r3 and the pinned SDL 3.4.20 source, before any implementation): D366 child windows, window relations and properties (amends D336, D341, D344: the native rectangle, child clipping, SetParent); D367 activation, focus and capture, the logical state vs the native focus; D368 the clipboard, its Wayland bridge and the bounded render wait; D369 cursors, icons, images and the caret (amends D344); D370 menus, the menu loop and SDL popups; D371 the dialog manager, MessageBox, the six controls and the drawing helpers; D372 the comctl32 guest DLL; D373 DoDragDrop (amends D321); D374 the cheap helpers; D375 app identity; D376 the restriction matrix.
Further decisions while implementing: D377 (compositor focus that is not the user's choice, amends D367), D378 (drop targets on window properties), D379 (child windows as built), D380 and D381 (cursors, icons, the caret, system bitmaps), D382 and D383 (the clipboard and its Wayland bridge), D384 (menus and the native rectangle), D385 (text output with cosmic-text), D386 (popup menus and system classes), D387 (drawing helpers, Button, Static), D394 (Edit), D395 (scroll bars), D396 (ListBox, ComboBox), D397 (dialogs and MessageBox), D398 (comctl32 as built), D399 (DoDragDrop as built), D400 (app identity as built), D401 (FlashWindowEx, LockWindowUpdate, WindowFromDC, GetWindowInfo), D402 (the m9_focus fixture and its rules), D403 (the physical desktop's two fixes), D404 (the compositor's late focus answers; the foreground passed to another thread's window). Headers of the amended decisions updated; `decisions --check` 0 (393 entries). D388 to D393 are other sessions'.
User decisions later: text output with cosmic-text (2026-11-19); no clipboard keeper process after the owner exits; D375's app identity as written; GetMUILanguage and InitMUILanguage left with Task 41; the fixture and its native runs approved; the physical desktop runs with the user present (2026-11-21 and 2026-11-22, screen unlocked).
Implementation: 50eb7f6 (slice 1: activation, focus, capture and window relations; nt-layer `focus.rs`, bridge operations 94 FOCUS and 95 RELATION, SDL raise, flash and focus events); 39a4ed3 (slice 2: properties, operation 96, ole32's drop targets on them); 84a22fd (slice 3: child windows, SetParent, operation 97 CLASS); dd23516 and f347a2c (slice 4: cursors, icons, the caret, the native cursor, system bitmaps; operation 98); 29825df and 5ae110c (slice 5: the process clipboard, operation 99, and its Wayland bridge with the bounded render wait); d11cc72, 9a34815 and 0b3bf80 (slice 6: menu objects and the bar, operation 100; text output, new `crates/text` and operation 101; TrackPopupMenu on SDL popups and the system classes); 4c2e3d5 and 3224324, 3cbbdb5, c87cb8a, 5d88dbe (slice 7a to 7d: drawing helpers, Button and Static; Edit with new `crates/controls`; scroll bars, operation 102, ListBox and ComboBox; the dialog manager and MessageBox, operation 103); 16b7196 (slice 7e: new `comctl32.dll`, base 0x3FF8_1100_0000); d3b23e0 (slice 8: DoDragDrop); db59b99 (slice 9: app identity, `--app-id`, `minwine desktop-entry`); d0b2e61 (FlashWindowEx, LockWindowUpdate, WindowFromDC, GetWindowInfo and the fixture); 2bc9ae9 and 8087180 (the fixture's PERWIN rule and native run r2); cf2f926 (D403: children repainted after a parent's whole-client erase; the clipboard offer waits for the keyboard); defbaff (D404: focus requests answered in order; the foreground handed to another thread's window); the close-out commit (the bridge operations' argument test; the desktop window's class name `#32769`). No new syscall: the next is still 149; the next bridge operation is 104.
Shared functions edited, with their callers (`codegraph_explore` blast radius, gathered at the close-out: the slices' commits did not list them, which this record makes up for): runtime `post_events` (`install_waker`, `native_events`); `native_focus` (`post_events`); `rollback_window` (`shutdown_windows`, `create_window`, `create_done`, `window_call`'s destroy); `create_window` (the window bridge's create); `geometry::pos_commit` and `show_window` (the window bridge); `geometry_event` (`post_events`); nt-layer `Input::forget` (`rollback_window`) and `Input::leave` (the FOCUS bridge's LEAVE); sys `Owner::create_window` (platform `video::Command::run`); `WindowEvent` (platform `pump_events`/`window_events`, runtime `post_events`); user32 `set_window_pos` (SetWindowPos, MoveWindow, `show_window`, DeferWindowPos, `serve_private` for compositor work) and `show_window` (ShowWindow, ShowWindowAsync's private work, owned windows' show and hide); `DestroyWindow` (the cascade to children and owned windows); DefWindowProc (WM_SETCURSOR, WM_SETICON, WM_GETICON, WM_CANCELMODE, WM_NCPAINT's menu bar, WM_CTLCOLOR*). Calls through struct fields (`self.windows`, `self.platform`, `lock(&...)`) are not resolved by codegraph; those were followed by text search and reading the adapters.
Tests: nt-layer `focus_tests` (12, the activation plans against r3's traces, the request queue, the foreground handoff), the menu, clipboard, cursor and window-table tests; `crates/controls` (edit, list box, scroll, dialog templates, image lists) and `crates/text` unit tests; runtime `identity` tests and `task_26_operations_check_their_arguments` (operations 94 to 103: bad windows, menus, cursors and DCs, unknown selectors, bad plan and output pointers before any change, r3's errors where it shows them); the probe `tests/guest-progs/m9_focus_probe.c` and the fixture `tests/guest-progs/m9_focus.c` (case `conformance:m9_focus`, nested-wayland, physical-desktop, native-windows; D402's rules; `interactive`, `guided` and `clipboard` modes). Probe under minwine against r3 at defbaff: 1245 lines the same, 123 different, each kept difference named by a decision.
Native fixture runs (standing approval): r1, run 44930927996 from d0b2e61 (failed `thr-setforeground-a-trace`: the two threads' interleaving, D402's PERWIN rule); r2, run 44931355348 from 2bc9ae9, Windows Server 2025 build 26100.33828, `m9_focus.exe` sha256 7d64e4f6e6fc2268fad0acd3b605037449ea5a696a1c05526a582e0698d14699, "m9 focus: pass", noise 0, exit 0; `docs/m9-evidence/task26-focus-r2-windows/` (the case's `windows-evidence`).
Physical Wayland (`docs/m9-evidence/task26-physical-wayland/observation.txt`): CachyOS, cosmic-comp 1.11.0, DP-1 3840x2160 and DP-2 1920x1080, SDL 3.4.20: the fixture passes hands off; `interactive`, `guided` and `clipboard` sessions with the user (the completion items above); two faults found and fixed (D403); the activation jump the fixture counted as noise there was fixed afterwards (D404), and the fixture now shows no noise.
Ledger (`docs/m9-api-scope.tsv`, regenerated with `docs/m9-ledger.awk`, equal to the committed file at the close-out): T26 owned 36 rows at the start, all missing (35 user32, 1 ole32). It owns 54: user32 35 (19 `tested`, 16 `partial`, target M9), ole32 1 (DoDragDrop, `partial`, target later), comctl32 18 through the new `comctl32` rule (14 `implemented`, 4 `partial`, target later); of comctl32's other rows, GetMUILanguage and InitMUILanguage are T41's (the user's choice) and `_TrackMouseEvent` T28's. No other task's row moved. `api/status.txt`: user32 138 to 363 lines, gdi32 19 to 39, ole32 7 to 8, comctl32 21 (new); `api/STATUS.md` regenerated; `api-status --check` and `--strict` 0.
Benchmark: none needed: the message and paint paths gain a bridge call only where a Windows function is called (focus, clipboard, menus), none per message dispatch; text output is new.
Remaining limitations / follow-ups: no keyboard or mouse input reaches windows yet (Tasks 27 and 28: typing, clicks, the dropped combo box's look after a click, pointer capture and confinement); DoDragDrop targets on the calling thread only (another thread's needs IDropTarget marshaling); no clipboard keeper, so the selection ends with its owner (D400); no common-control window classes in comctl32 (D372); fonts and text metrics are cosmic-text's (16 against Windows' 13 pixels in places, D397); Wayland gives no absolute toplevel positions, no forced foreground and no global cursor (D376); COSMIC offers no xdg-toplevel-icon-v1, so the icon is the desktop entry's (D400); after a thread's window takes the foreground, Windows deactivates the old thread at its next message retrieval and minwine at once, which is why requests for destroyed windows still wait their second (D404); `m9_dpi` (Task 25's case) failed 3 times in 35 runs with D404's code (0 in 10 at cf2f926) on lines about a compositor-sized window after a pumped SetWindowPos (`spw-pumped-nccalc1-frame`, `sw-pumped-restore-from-max`), noted open before D404 and not reproduced with focus logging, and passed 3 of 3 in the final window-set run; the nested profile cannot run on this host (cosmic-comp "Failed to acquire session").
Checks (logs in `target/m9/task-26/logs/closeout-*.log`, summary `closeout-summary.txt`): `cargo xtask guest-dlls --release`, `check-guest-binaries`, `check-guest-unsafe`, `guest-progs` 0; `api-status --write`, `--check`, `--strict` 0; `apiset-table --check` 0; the ledger regenerated, `diff` 0; `cargo xtask ci --without-math-reference` 0 (`closeout-ci-2.log`, after the close-out's test and class-name change; it runs fmt, clippy `-D warnings`, the workspace tests, `check-lints`, `decisions --check`, `check-guest-unsafe`, `check-nt-layer-deps`, `check-platform-deps` and `api-status --strict`); `cargo xtask conformance --repeat 3 m9_focus m9_dpi m9_gdi m9_msg m9_window m9_platform_video m9_callback_abi m9_com m9_com_nowindow m9_com_pump` with release guest DLLs: all ok 3 of 3 (`closeout-conformance-2.log`; the first run, `closeout-conformance.log`, had m9_dpi fail 1 of 3 as above); `cargo xtask m9-check --profile native-windows m9_focus` pass (replays fixture run r2); `cargo xtask m9-check --profile physical-desktop --allow-physical-desktop m9_focus` pass; the full `cargo xtask ci` with the math-reference suite was not run (`crt` is unchanged by this task).
Finished UTC and final revision or working-tree diff hash: 2026-11-22; the close-out commit after defbaff (the argument test, the desktop's class name, this record and the docs). All three completion items are ticked with evidence and the common definition of done holds: Task 26 is `[DONE]`.

### Task 27 [PROGRESS] — Translate keyboard input, Unicode text and IME composition

**Dependencies:** 20, 26. **Primary files:** user32 keyboard/translation APIs;
SDL event translation; shared key/layout logic; manifest ACP state;
original IMM facade only for the frozen target subset.

**Implementation instructions**

1. Translate physical scancodes, Windows virtual keys, extended bits, repeat
   counts, key-up/context state and timestamps into WM_KEY*/WM_SYSKEY* and
   keyboard state APIs. Keep physical key events distinct from composed text;
   layout changes, AltGr, dead keys and key repeat must not duplicate characters.
2. Implement TranslateMessage and required character/layout queries using a
   documented Windows-facing layout model tied to SDL text events. Deliver UTF-16
   WM_CHAR sequences, including supplementary pairs, and ANSI messages through
   the guest ACP. Do not assume one SDL UTF-8 codepoint equals one Windows WCHAR.
3. Support SDL text-input start/stop and IME candidate-area placement with the
   correct logical/pixel conversion. Implement the exact composition/result
   APIs/messages required by the ledger; identify TSF/full IMM as unsupported
   where applicable. Preedit editing positions and UTF-8 byte offsets require
   deliberate conversion before becoming UTF-16 offsets.
4. Handle focus loss, grabbed shortcuts, layout changes while keys are down and
   compositor seat removal. Windows key-state queries must not pretend Wayland
   provides global desktop key surveillance. Synthetic SendInput/global hooks
   need separate explicit scope, not an accidental implementation via uinput.

**Validation:** native input fixtures and deterministic injected SDL events;
US plus one AltGr/dead-key layout and a real CJK IME; supplementary text,
repeat/focus changes and DPI-correct candidate placement. Synthetic event tests
prove translation only; actual compositor/IME tests prove delivery.

**Completion items**

- [ ] Key state/messages and text composition are distinct and correctly encoded.
- [ ] Real layout/IME tests and focus transitions have preserved evidence.
- [ ] Unsupported global input and advanced text services are explicitly bounded.

Execution record
Owner / agent / session: agent session (Claude Code, desktop), from 2026-11-22.
Claimed UTC: 2026-11-22T09:34Z, before any implementation edit; progress notes in `target/m9/task-27/task27-progress.md` (the group's notes folder is not in the repository).
Starting branch, HEAD and worktree changes: master at 62c5b0c, clean worktree.
Dependency evidence checked: Task 20 [DONE] (D314: the manifest's `activeCodePage` gives the ACP the ANSI character messages use; OEM 437); Task 26 [DONE] (D367 and D377: the logical focus, keyboard input reaching another surface routed to it; D370 and D386: the menu loop reads WM_KEYDOWN and matches mnemonics by virtual key; D394, D396: Shift, Ctrl and Alt+Down wait for this task; D397: IsDialogMessage and the cues; D402: the m9_focus fixture leaves TranslateMessage's WM_CHAR out; D403: `Input.keyboard`; D404: the deferred deactivation). Task 23's D330 to D334 (retrieval order, QS bits, MsgWait, A/W character conversion) are the queue model this task extends.
Decision entries and scope-ledger rows: D405 (`docs/decisions/D405-m9-task-27-scope-the-layout-model-the-ime-and-the-users-standing-approvals.md`): the user's seven answers of 2026-11-22, before any code. Ledger at the claim: 68 T27 rows, all `missing`, target `later`, M9-bounded (31 user32 `keyboard-user32`, 37 imm32 `ime-imm32`); D405 adds `TranslateMessage` (from T04), `ToAscii`, `ImmGetIMEFileNameA` and `ImmEscapeW`. The fixture takes the validation matrix's name `m9_keyboard`; Appendix E's `m9_text_input` is the older proposed name (Task 26 likewise followed the matrix).
Probe: `tests/guest-progs/m9_keyboard_probe.c` (case `m9_keyboard_probe`, observation only, native-windows; every user32 and imm32 function resolved at run time; nine families and four `activeCodePage` children). Runs on `windows-2025` (Windows Server 2025 build 10.0.26100.33828), standing approval (D405), filed unedited: r1, run 45009438854 from e9d42d0, exit 0, every family to `observe done`, but its layouts family's UnloadKeyboardLayout(NULL) unloaded Italian for the later families (`docs/m9-evidence/task27-keyboard-probe-r1-windows`); r2, run 45009912990 from a620b1c, exit 0, complete (`docs/m9-evidence/task27-keyboard-probe-r2-windows`), the reference run. SendInput reaches the probe's window on the runner, so native fixtures can drive real input.
Design decisions (2026-11-22, from r1 and r2, before any implementation): D406 the key path from SDL to the queues, routing and key state (amends D330, D367, D376); D407 keyboard layouts, TranslateMessage and the character queries (amends D405: characters from the Windows tables); D408 character messages convert through the system code page (amends D332: r1's children under `activeCodePage` UTF-8, ja-JP and zh-CN all converted as code page 1252); D409 accelerator tables and TranslateAccelerator; D410 input contexts, the imm32 guest DLL, composition from SDL and the candidate area (amends D394); D411 keys in the Task 26 controls, dialogs and the menu bar (amends D370, D386, D394, D396, D402; the bar loop's and controls' orders from a probe run r3 first). Headers of the amended decisions updated; `decisions --check` 0 (400 entries).

### Task 28 [TODO] — Implement mouse messages, raw input and relative-pointer capture

**Dependencies:** 25, 26. **Primary files:** user32 mouse/raw-input APIs;
SDL relative-pointer/constraint boundary; queue routing and coordinate helpers.

**Implementation instructions**

1. Translate pointer buttons, motion, high-resolution wheels, double-click
   tracking and required capture messages. Apply Windows coordinate/sign/packing
   rules, horizontal-wheel direction and DPI conversions exactly once. Track
   client/nonclient routing for the supported decoration/child-window model.
2. Implement RegisterRawInputDevices, GetRawInputData/Buffer and required device
   queries with generation-safe HRAWINPUT records and Windows structure layouts.
   Retain raw payloads until their documented lifetime ends; PM_NOREMOVE and
   multiple readers must not invalidate a record prematurely.
3. Use SDL relative mouse mode and supported Wayland relative-pointer/constraints
   for game capture. Release on focus loss/window destruction and restore cursor
   policy on reentry. Raw motion is not reconstructed from accelerated absolute
   positions. Quantify any SDL/device limitation in the declared raw-input scope.
4. Treat ClipCursor/SetCursorPos/global coordinates according to the capability
   contract. Do not promise warp outside the focused client, unprivileged global
   input capture or RIDEV_INPUTSINK background behavior which Wayland cannot
   supply. Unsupported registration flags fail clearly or stay documented partial.
5. Keep timestamp conversion and message order testable. Telemetry may measure
   internal event-to-dispatch delay; it must not claim physical input-to-photon
   latency without an external measurement method.

**Validation:** SDL-free raw-input exit fixture; real relative movement near
window edges, wheel precision, fractional scaling, capture/focus transitions
and stale raw handles; Windows structure/flag/error checks.
[SDL relative mouse contract](https://wiki.libsdl.org/SDL3/SDL_SetWindowRelativeMouseMode).

**Completion items**

- [ ] Mouse/raw messages contain correct independent payloads and lifetimes.
- [ ] Relative movement and capture work on a real Wayland compositor.
- [ ] Global/background/warp limitations cannot be mistaken for supported raw input.

### Task 29 [TODO] — Implement SDL gamepad mapping and XInput

**Dependencies:** 05, 26. **Primary files:** new `guest-dlls/xinput1_4`;
safe controller registry; SDL gamepad/haptic boundary; API tracking/build tables.

**Implementation instructions**

1. Pin controller mapping data with provenance/license and a reproducible update
   procedure. Enumerate/connect/disconnect through SDL; allocate stable XInput
   user slots 0–3 and do not confuse an SDL instance ID with a persistent slot.
2. Implement XInputGetState, SetState, GetCapabilities, Enable and ledger-owned
   battery/keystroke/audio-device queries with accurate unsupported outcomes.
   Preserve signed stick endpoints, trigger ranges, packet-number changes,
   button bits, disconnect errors and reserved-field initialization.
3. Implement rumble through SDL with explicit clamp/duration/stop semantics;
   zero vibration and device/window/process shutdown must stop effects. Expose
   vendor-specific/haptic capabilities only when supported and tested. Add older
   XInput DLL aliases only when selected targets actually import them.
4. Test two simultaneous controllers, remapping and hotplug without reusing a
   stale handle as a different device. Keep background-input policy explicit;
   Wayland focus semantics for keyboard do not automatically describe SDL HID.

**Validation:** virtual/injected devices for deterministic state/packet tests
and a physical controller for mapping, hotplug and observable vibration. The
M9 XInput guest uses Windows APIs only and prints stable assertions.

**Completion items**

- [ ] State/capability/disconnect behavior passes the SDL-free XInput fixture.
- [ ] Physical rumble and hotplug are verified separately from virtual tests.
- [ ] Mapping provenance and supported DLL variants are pinned and accounted for.

### Task 30 [TODO] — Implement DirectInput 8's declared device/object subset

**Dependencies:** 21, 27, 28, 29. **Primary files:** new `guest-dlls/dinput8`;
original COM device facades; common input state and SDL boundary.

**Implementation instructions**

1. Implement DirectInput8Create and required IDirectInput8/device vtables from
   public Windows headers/documentation. Support keyboard/mouse and gamepad/
   joystick objects required by selected programs; enumerate objects with stable
   GUIDs and exact structure/size/version validation.
2. Implement acquisition/unacquisition, cooperative levels, data formats,
   axis ranges/properties, immediate and buffered state, event notification and
   overflow outcomes. Build buffered state from the same underlying input stream
   without duplicating raw events into multiple incompatible interpretations.
3. Enforce focus/exclusive mode rules within Wayland capabilities. A declared
   unsupported global-exclusive mode must not silently become supported.
   Expose force-feedback objects only for implemented/tested SDL effects; do not
   claim all legacy joystick effects from a simple two-motor rumble adapter.
4. Preserve COM apartment/refcount and device lifetime through hotplug, active
   callbacks and Release. Distinguish DirectInput enumeration from XInput slot
   enumeration; avoid presenting duplicate devices contrary to the chosen model.

**Validation:** native device/data-format/overflow fixtures; SDL event replay;
physical acquire/focus/hotplug tests; custom format and stale-object/error cases.

**Completion items**

- [ ] Declared keyboard/mouse/controller paths have Windows-facing COM conformance.
- [ ] Buffered events, acquisition and hotplug behave under real input.
- [ ] Force-feedback/exclusive-mode limitations are documented and accurately reported.

### Task 31 [TODO] — Build the SDL audio service with explicit buffer and clock semantics

**Dependencies:** 05, 08. **Primary files:** safe host audio service;
`crates/sys` SDL audio boundary; runtime notification/worker integration;
audio capture/analysis fixtures.

**Implementation instructions**

1. Enumerate/open playback and capture devices through pinned SDL3, selecting
   native PipeWire for the reference Linux audio profile. Separate SDL logical
   device IDs, physical endpoints and stable guest endpoint IDs. Hotplug/default
   changes are events with generations; do not persist transient SDL IDs.
2. Define stream format/rate/channel negotiation and bounded ring/staging buffers.
   Keep guest memory probing, allocations, global NT locks and arbitrary guest
   execution out of real-time SDL callbacks. Backpressure, underflow, overflow
   and device loss have explicit events and observable counters.
3. Maintain a monotonic sample/clock model and distinguish queued bytes from
   hardware-played frames. SDL conversion/buffering alone cannot establish exact
   device latency; capabilities and exposed clocks must match available evidence.
   Define suspend/resume, stop/reset and default-device migration policy.
4. Provide typed event/callback delivery to WASAPI, waveOut and FAudio users.
   Where guest callbacks must execute on a dedicated audio thread, register its
   guest context through Task 03 and obey each API's ordering; never call a guest
   address through SDL's native callback pointer.

**Validation:** deterministic mixer/buffer tests, virtual PipeWire loopback with
captured PCM, hotplug/default-change/device-loss tests and bounded allocation/
underflow measurements. Physical output/capture is a separate required profile.
[SDL audio stream API](https://wiki.libsdl.org/SDL3/SDL_OpenAudioDeviceStream).

**Completion items**

- [ ] Actual loopback PCM validates format, channel, sample and lifecycle behavior.
- [ ] Audio clocks/buffers describe measured quantities without fabricated latency.
- [ ] Callback and real-time paths have bounded memory and documented thread ownership.

### Task 32 [TODO] — Implement mmdevapi and WASAPI shared-mode COM interfaces

**Dependencies:** 21, 31. **Primary files:** new `guest-dlls/mmdevapi`;
required property-store/COM helpers; original audio client interfaces;
SDL audio service and guest Windows fixtures.

**Implementation instructions**

1. Implement MMDeviceEnumerator, IMMDeviceCollection/IMMDevice, stable endpoint
   IDs, default roles/state and notification clients. Provide the minimal actual
   endpoint properties needed by programs, including type/size/allocator rules;
   unknown properties return their documented outcome.
2. Implement supported IAudioClient versions and IAudioRenderClient shared-mode
   PCM paths: IsFormatSupported/GetMixFormat, Initialize, Start/Stop/Reset,
   buffer-size/current-padding, GetBuffer/ReleaseBuffer and event-driven mode.
   Implement capture/clock/session/volume interfaces assigned in the ledger,
   with accurate packet flags, frame units and reference lifetimes.
3. Enforce buffer checkout/release sequencing, silence flags, partial release,
   initialization/started state, invalid formats and endpoint invalidation.
   Event handles wake at valid buffer availability; a timer tick alone is not
   evidence that audio has been consumed. Exclusive mode stays explicitly
   unsupported unless separately added and verified.
4. Deliver notification callbacks with valid COM threading and prevent callbacks
   after deregistration/destruction. Return fresh format/property allocations
   with documented CoTaskMem ownership and correctly sized Windows structures.

**Validation:** SDL-free WASAPI tone exit fixture, 48kHz stereo and supported
rate conversion, event-driven refill, independent loopback frequency/amplitude/
channel checks; real device-loss/notification and physical tone evidence.

**Completion items**

- [ ] WASAPI shared-mode output produces independently captured correct samples.
- [ ] COM state, allocation, buffer, event and endpoint-loss semantics are tested.
- [ ] Required capture/clock/session scope is implemented or explicitly bounded without false promotion.

### Task 33 [TODO] — Implement waveOut basics and winmm timer integration

**Dependencies:** 08, 23, 31. **Primary files:** new `guest-dlls/winmm`;
wave buffer state, callback adapters and timer exports; SDL audio service.

**Implementation instructions**

1. Implement ledger-owned waveOut enumeration/capabilities/open/close,
   prepare/unprepare/write/reset/pause/restart/position/volume operations. Track
   WAVEHDR state and ownership exactly; queued guest buffers cannot be freed
   internally until playback/reset completion and correct header updates.
2. Implement CALLBACK_NULL/FUNCTION/EVENT/WINDOW/THREAD modes required by the
   declared subset. Route function callbacks through guest ABI contexts and
   message modes through user32 queues; callback order must match open/data/done/
   close state. No host function-pointer cast of dwCallback.
3. Respect format negotiation, invalid header sizes/flags, double preparation,
   close-with-outstanding-buffers, reset returning all queued buffers and device
   loss. Define position formats and wrapping rather than exposing SDL counters.
4. Implement `timeGetTime`, period queries/begin/end and retained multimedia
   timers over Task 08, with per-process lifetime and no claim of changing global
   kernel timer resolution. Keep audio timing and user32 timers distinguishable.

**Validation:** Windows waveOut lifecycle/error fixture; loopback PCM and header
mutation checks; callback variants/order, reset/close race and 32-bit timer-wrap
logic; real output evidence.

**Completion items**

- [ ] waveOut tone, buffer flags and done callbacks are independently verified.
- [ ] Reset/close and callback targets cannot outlive owned guest objects.
- [ ] winmm timing behavior and limits have tests and accurate API status.

### Task 34 [TODO] — Implement XAudio2 PE facades over pinned native FAudio

**Dependencies:** 21, 31, 32. **Primary files:** original `guest-dlls/xaudio2_*`
facades for selected versions; safe FAudio service; `sys` FAudio FFI;
guest vtables/callback modules and build/license manifests.

**Implementation instructions**

1. Select exact XAudio2 versions needed by exit fixtures/targets and map every
   supported export/vtable slot to the pinned FAudio public API. Include
   XAudio2Create and required mastering/source/submix voices, engine lifecycle,
   buffer submission, matrices/volume/rate and query operations. Add version
   differences explicitly; do not alias vtables of incompatible XAudio2 versions.
2. Load/build unmodified host-native FAudio with the same pinned SDL3 dependency.
   Original PE wrappers translate COM calling conventions, structures, flags,
   pointer widths and ownership. Keep upstream FAudio code/data distinct from
   our facade and verify no Wine XAudio wrapper is linked or shipped.
3. Copy or otherwise safely retain guest audio payloads until buffer-end; keep
   guest context pointers distinct from native handles. Register FAudio callback
   threads with guest stack/TEB/gate contexts through Task 03. Preserve processing
   pass, voice, stream-end and buffer callback ordering on the required thread;
   arbitrary asynchronous forwarding is not equivalent when order is observable.
4. Implement voice graph/operation-set commits and supported effect behavior
   without reimplementing the mixer. Reject unsupported effects/interfaces
   accurately. Callback Release/DestroyVoice, engine shutdown and device loss
   must not deadlock or call a released guest object.

**Validation:** SDL-free XAudio2 tone/voice fixture plus selected upstream FAudio
tests with original provenance; compare callback order and captured samples on
Windows/reference; physical playback; repeated voice create/destroy under load.

**Completion items**

- [ ] XAudio2 exit fixture renders through actual FAudio and produces verified audio.
- [ ] PE ABI/vtable/version and callback-thread behavior have independent tests.
- [ ] Dependency provenance, lifecycle and supported effect/version limits are recorded.

### Task 35 [TODO] — Establish bcrypt's provider/object model and real random generation

**Dependencies:** 05, 19. **Primary files:** new `guest-dlls/bcrypt`;
safe crypto/provider state; `sys` getrandom boundary; guest private bridge;
scope ledger and crypto test vectors.

**Implementation instructions**

1. Freeze the complete 64-export list from `api/reference/exports-x64.tsv`,
   assigning each name to Tasks 35–39 using Appendix B. Define supported built-in
   algorithm/provider/property matrices from the emulated Windows build and
   selected audited primitives. No row disappears because python needs only RNG.
2. Implement Open/CloseAlgorithmProvider, Get/SetProperty, EnumAlgorithms,
   EnumProviders, FreeBuffer, GetFipsAlgorithmMode and GenRandom with Windows
   object types, handle validation, pseudo-handles/flags where supported and
   correct buffer-size/allocator contracts. Crypto handles are typed opaque
   Windows values, never native pointers or exposed host descriptors.
3. Use Linux getrandom for actual entropy, handling partial reads/EINTR and
   system-preferred RNG vs provider handles. Never seed cryptographic output
   from QPC, timestamps, PID or deterministic test RNG. Test entropy failures
   through injected providers without claiming a randomness statistical test
   proves cryptographic quality.
4. Define zeroization/retention and caller-provided object-buffer rules. Do not
   report FIPS compliance from a kernel flag or an algorithm name; report actual
   validated-mode state under the documented Windows API contract and selected
   provider configuration. Unknown algorithms/providers have explicit errors.

**Validation:** native argument/property/enumeration observations; known provider
and failure cases; zero-length/null/large RNG buffers; independently validate
python's actual startup reaches real RNG rather than a logging thunk.
[getrandom ABI](https://man7.org/linux/man-pages/man2/getrandom.2.html),
[Microsoft CNG](https://learn.microsoft.com/en-us/windows/win32/seccng/cng-portal).

**Completion items**

- [ ] All 64 export owners and supported provider/property contracts are frozen.
- [ ] Real getrandom-backed RNG and object/property errors have guest tests.
- [ ] Algorithm/FIPS/entropy claims match the actual provider configuration.

### Task 36 [TODO] — Implement bcrypt hashes, HMAC, multihash and key derivation

**Decision (D238):** the crypto library is the RustCrypto family (`docs/dependencies.md` §2).

**Dependencies:** 35. **Primary files:** bcrypt facade/hash/KDF state;
approved primitive adapter; CNG property/buffer translation; vector fixtures.

**Implementation instructions**

1. Implement CreateHash, HashData, FinishHash, DuplicateHash, DestroyHash and
   one-shot Hash using approved primitives, including HMAC and reusable-hash
   properties in the supported matrix. Preserve caller-owned object-buffer vs
   provider-owned allocations and state transitions after finish/duplicate.
2. Implement CreateMultiHash/ProcessMultiOperations with checked operation arrays,
   per-element state/errors and bounded allocation. A multihash API is not
   complete merely because one one-shot SHA-256 call works.
3. Implement DeriveKeyPBKDF2, DeriveKeyCapi, KeyDerivation and the KDF dispatch
   needed by secret agreement. Parse BCryptBufferDesc length/type/version and
   concatenation order exactly. Task 38 supplies asymmetric secret objects;
   exercise KDF logic now with a controlled original secret test provider.
4. Freeze required algorithms and parameter limits from Windows evidence;
   include SHA-1/SHA-2/legacy hashes only as declared by the supported provider
   matrix. Keep different Windows error precedence and output-sizing rules
   visible; do not expose the host crypto library's error strings as NTSTATUS.

**Validation:** published independent known-answer vectors for every advertised
hash/HMAC/KDF, split/empty inputs, native property/sizing/error comparisons,
duplicate/reuse/multihash lifetimes and overlap/bad-pointer cases.

**Completion items**

- [ ] Every Task 36 export and advertised algorithm has positive and negative vectors.
- [ ] Streaming/duplicate/reusable/multihash object state matches its declared contract.
- [ ] KDF descriptor translation and output sizing are independent of host-library defaults.

### Task 37 [TODO] — Implement bcrypt symmetric key and authenticated cipher semantics

**Dependencies:** 35. **Primary files:** bcrypt key/cipher state and facade;
approved primitive adapters; Windows key-blob translation; crypto fixtures.

**Implementation instructions**

1. Implement GenerateSymmetricKey, ImportKey, DuplicateKey, DestroyKey and the
   symmetric dispatch of ExportKey/Encrypt/Decrypt. Task 38 extends shared
   dispatch for asymmetric keys; define the interface here with one owner for
   common validation. Support each cipher/mode advertised by Task 35, with
   exact Windows key-data blob formats and property-driven mode selection.
2. Implement CBC/ECB and authenticated GCM/CCM where in the provider matrix,
   including IV mutation, block padding, size-only queries, in-place operations,
   AAD/tag lengths and authenticated chained-call flags. Legacy Windows
   ciphers in the matrix need audited primitives too; do not silently remove
   advertised modes to fit the selected library.
3. Authentication failure must return the right status without claiming valid
   plaintext. Validate aliasing, short output, invalid blobs, unsupported mode,
   IV/tag/key sizes and caller object memory. Track key lifetime across in-flight
   calls and zeroize owned sensitive data at the defined terminal point.
4. Do not infer Windows buffering/error precedence from an OpenSSL/RustCrypto
   API. Translation is explicit and independently tested. Native hardware
   acceleration is an internal primitive choice, not a new guest algorithm.

**Validation:** independent published cipher/AEAD vectors, tampered tags,
padding failures, Windows import/export/IV/chained-call observations, key
duplication and size-query guard-buffer checks.

**Completion items**

- [ ] All advertised symmetric algorithms/modes pass independent vectors.
- [ ] Blob/property/IV/tag and authenticated failure semantics have Windows evidence.
- [ ] Shared key dispatch is ready for Task 38 without ambiguous ownership.

### Task 38 [TODO] — Implement bcrypt asymmetric keys, signatures and secret agreement

**Dependencies:** 36, 37. **Primary files:** bcrypt asymmetric facade/state;
approved RSA/DSA/ECC/DH adapters as required by the provider matrix;
key-blob/KDF formats and vector fixtures.

**Implementation instructions**

1. Implement GenerateKeyPair/FinalizeKeyPair/ImportKeyPair and extend ExportKey,
   Encrypt/Decrypt/DestroyKey dispatch for the supported asymmetric algorithms.
   Translate Windows public/private key blobs with checked lengths, integer
   byte order and curve/key-size identifiers; never expose native library blobs.
2. Implement SignHash/VerifySignature with required RSA PKCS#1/PSS and ECC/DSA
   semantics as advertised. Windows raw ECDSA signature encoding is not assumed
   identical to a library's DER encoding. Define padding-info pointer validation,
   salt-length rules, size queries and invalid-signature statuses.
3. Implement SecretAgreement, DeriveKey and DestroySecret through Task 36 KDFs.
   Key compatibility, private/public pairing and invalid peer points/parameters
   need validation from audited primitives plus Windows error mapping. Retain
   secret ownership independently of source key handles as Windows requires.
4. Complete the Task 35 advertised algorithm matrix, including legacy algorithms
   if mandated by that matrix. Missing primitive support is an explicit blocker,
   not a reason to mark the export tested after one RSA vector. Entropy comes
   from Task 35's real provider; deterministic keys belong to tests only.

**Validation:** independent known-answer/interoperability vectors; native
Windows imports/exports/signatures/agreement in both directions; malformed keys,
wrong curves/padding and bad signatures. Record algorithm and Windows build per result.

**Completion items**

- [ ] Advertised asymmetric operations interoperate with native Windows fixtures.
- [ ] Blob/signature/KDF encodings and negative paths are independently verified.
- [ ] Keys/secrets obey ownership and sensitive-data cleanup contracts.

### Task 39 [TODO] — Implement bcrypt configuration/provider interfaces and close all 64 exports

**Dependencies:** 36, 37, 38. **Primary files:** bcrypt provider configuration;
prefix-backed CNG registration state; original provider vtables;
`docs/m9-api-scope.tsv`, API/export/reference reports.

**Implementation instructions**

1. Implement context create/delete/configure, function/provider add/remove,
   enumeration/query/resolution/property APIs, provider register/unregister and
   configuration notifications listed in Appendix B. Persist guest configuration
   in the prefix and do not modify the Linux host's global crypto configuration.
   Preserve two-pass allocation layouts and BCryptFreeBuffer ownership.
2. Implement the six Get*Interface exports with ABI-accurate Windows provider
   function tables for supported versions/providers, and SetAuditingInterface
   according to evidence. These less-common/private surfaces need actual public
   header/spec or native observation authority; do not invent table offsets or
   copy Wine. Unsupported interface versions get verified Windows errors.
3. Test registration lifetimes, callback/event notification removal, concurrent
   enumeration/update and provider precedence. Do not report registration success
   without affecting subsequent queries/resolution. A controlled unsupported
   provider outcome must be distinguishable from an inert success stub.
4. Reconcile all 64 exports against Appendix B and the live generated universe,
   with one owner, implementation status, positive or applicable negative
   contract test, native evidence and explicit algorithm/provider limits each.
   D195 is whole-DLL scope: unimplemented rows leave this task `[PROGRESS]`.
   Do not move bcryptprimitives/ProcessPrng from M11 as a side effect.

**Validation:** native config/provider ABI probes and independent second-process
queries; configuration persistence/notification tests; full bcrypt guest matrix;
`api-status --check/--strict` and binary export equality. Unavailable Windows ABI
evidence remains a named blocker, with unrelated work allowed to continue.

**Completion items**

- [ ] All 64 exports are accounted for with real behavior and appropriate tests.
- [ ] Provider configuration/interfaces have authoritative ABI and observable effects.
- [ ] No RNG-only closure, fabricated private ABI or false `tested` promotion remains.

### Task 40 [TODO] — Implement a real terminal console object and CRT conio

**Dependencies:** 07, 15, 27. **Primary files:** `crates/sys/src/terminal.rs`;
NT console/file objects and prefix device resolution;
`guest-dlls/kernelbase/src/console.rs`; UCRT/msvcrt conio and ctrl handlers.

**Implementation instructions**

1. Distinguish terminal-backed console handles from redirected file/pipe std
   handles. Implement CON/CONIN$/CONOUT$ resolution and ledger-owned console
   mode, read/write, code-page, size/title and control APIs. Preserve existing
   redirected-handle behavior; a non-TTY stdout must not become a console merely
   because stdin has a TTY.
2. Implement Unicode input/output with guest console code pages and terminal
   UTF-8/escape conversion; define canonical/processed/echo/VT modes, short I/O,
   Ctrl-C delivery and alertable waiting. Restore termios state after orderly
   exit and owned test failure. Avoid changing the user's interactive terminal
   during automated tests; use an owned PTY.
3. Define AllocConsole/AttachConsole/FreeConsole and child console inheritance
   for the selected terminal model. If a new console needs an external terminal
   launcher, make it explicit and user configured; do not invent an invisible
   console window or automatically spawn the user's terminal application.
4. Implement all Task 01-assigned UCRT conio names, including `_getch/_getwch`,
   echo/nonlocking variants, pushback, `_kbhit`, `_cgets/_cputs`, formatting/scanning
   common entry points and `_o_` wrappers. Use shared CRT formatting code where
   correct; conio input is not interchangeable with stdio buffering.
5. Update D57's historical limitation with a new decision only for proven modes.
   Unsupported screen-buffer/font/palette operations stay accurately classified;
   terminal escape support is not proof of full Win32 console emulation.

**Validation:** native console-mode fixtures and PTY-backed Unicode/echo/ctrl/
size tests; redirected regression cases; child console/pipe inheritance;
conio pushback and nonblocking checks; terminal state restored after cancellation.

**Completion items**

- [ ] Terminal console and redirected handles follow distinct tested semantics.
- [ ] Retained CRT conio exports have real input/output and mode evidence.
- [ ] Console inheritance, control events and terminal cleanup are verified.

### Task 41 [TODO] — Complete M9-deferred MUI, resource-update and loader support

**Dependencies:** 20, 22, 27. **Primary files:** loader resource/module logic;
kernelbase resource/version/NLS helpers; ntdll language/resource exports;
resource-update PE writer; `api/scope.txt` exact D181 rules.

**Implementation instructions**

1. Work from every M9 resource/language row in the Task 01 resolved ledger,
   including kernel32/kernelbase UI-language queries/preferences/enumeration,
   `GetFileMUIInfo/Path`, indirect/LoadString variants, ntdll `Ldr*AlternateResource*`,
   `LdrRes*`, `Rtl*PreferredUILanguages` and the explicitly deferred private helpers.
   Do not assume the already-tested M8 resource reader satisfies these rows.
2. Define process/thread/user/system language preference and fallback once, then
   share it among manifests, resources and string loaders. Preserve MULTI_SZ
   counts, locale IDs, UTF-16 byte lengths, flags and thread-local restoration.
   Resource data and locale defaults have original/documented provenance.
3. Implement BeginUpdateResource/UpdateResource/EndUpdateResource with transactional
   cancellation and atomic replacement, exact type/name/language handling and
   valid PE section/resource offsets. Specify signature invalidation/checksum
   behavior; editing a signed file cannot be presented as preserving trust.
4. Complete ledger-owned delay-load resolution/helper paths with import/module
   lifecycle and error evidence. For undocumented/private resource helpers,
   obtain authoritative ABI/Windows observations; do not infer them from similarly
   named Wine code. Missing authority or unimplemented retained behavior blocks
   that ledger row and this task's closure.
5. Avoid broadening locale/text promises beyond the frozen M9 scope. D214's
   documented M8 collation partials remain historical facts unless separately
   assigned; this task does not claim to finish all Windows internationalization.

**Validation:** native language/fallback/sizing probes; independent PE parse and
resource lookup after committed/canceled updates; malformed update data; delayed
DLL success/failure; existing M8 resource/NLS tests; PE fuzz run if parser changes.

**Completion items**

- [ ] Every retained D181 M9 resource/language/loader row has explicit evidence.
- [ ] Resource updates have atomic file effects and independently valid PE structure.
- [ ] Private ABI gaps and prior locale partials cannot disappear into a generic completion claim.

### Task 42 [TODO] — Complete deferred CRT process/pipe wrappers and aliases

**Dependencies:** 15, 20, 40. **Primary files:** UCRT/msvcrt process/low-I/O/modules;
kernelbase process/pipe helpers; guest exports and the exact M9 scope ledger.

**Implementation instructions**

1. Implement the M9-assigned spawn/exec families and wide variants, `_cwait`,
   `_popen/_wpopen/_pclose`, `_pipe`, system/_wsystem and retained load/unload/
   get-procedure helpers. Enumerate the live resolved names, including `_o_`
   wrappers and deferred on-exit helper aliases; names are not optional because
   no target happens to import them today.
2. Define PATH/PATHEXT search, lossless Windows quoting, environment inheritance,
   descriptor inheritance and CRT return/errno mapping. Preserve synchronous vs
   asynchronous spawn modes and wait semantics. An exec-style request must
   match its documented replacement/exit behavior, not merely launch a detached
   child and return success.
3. A Windows command-shell request needs a deliberate supported command
   interpreter policy. Do not pass Windows commands into `/bin/sh`. If the
   selected scope requires a guest command interpreter, obtain/implement it as
   an explicit prerequisite with provenance; until then keep affected rows
   partial/blocked and test documented missing-COMSPEC behavior honestly.
4. CRT file descriptors remain distinct from NT handles. Handle `_pipe` flags,
   binary/text modes, error rollback, closing duplicated descriptors and pclose
   full child status. Reuse the runtime child transport and pending-I/O semantics.

**Validation:** child argv/env/exit fixture with spaces/quotes/Unicode; descriptor
and pipe EOF checks; PATH search failures; async wait and command-interpreter
policy tests; native CRT comparisons and old CRT suite.

**Completion items**

- [ ] Every assigned process/pipe/module/alias export has a traced implementation and test.
- [ ] CRT/NT descriptor, argument, wait and errno contracts are independently verified.
- [ ] Shell-command support is real and explicit; no Linux-shell substitution hides a gap.

### Task 43 [TODO] — Integrate modern Wayland capabilities and publish the M10 surface contract

**Dependencies:** 25, 26, 27, 28, 34. **Primary files:** platform capabilities and
SDL service; `docs/m9-validation-matrix.md`; proposed `docs/m10-surface-contract.md`;
diagnostic/report schemas; only necessary original protocol extension boundary.

**Implementation instructions**

1. Populate Appendix A per reference compositor from the pinned SDL version and
   actual negotiated protocols. Track five distinct facts: compositor advertises,
   SDL uses/exposes, minwine maps, an operation was attempted, and the expected
   observable effect passed. A registry list proves only the first fact.
2. Fully exercise supported SDL paths for fractional scale, viewporter,
   decorations, activation, relative pointer/constraints, clipboard/text input,
   cursor shape, icons/app-id and idle inhibition. Handle removal/change and
   policy denial. Optional protocol absence gets a supported semantic alternative
   or an explicit capability boundary, not an X11 switch.
3. For an M9-required behavior absent from SDL public APIs, document the exact
   gap and choose an original additive extension only after proving SDL ownership
   safety against the pinned source/headers. Reuse its wl_display/wl_surface,
   queues and surface role correctly. Do not add another xdg role, dispatch SDL's
   queue from another thread, or attach buffers outside the current render owner.
4. Publish M10's opaque surface-generation token, acquire/release lifetime,
   destroy/resize notifications, drawable-pixel-size and output-scale queries,
   threading rules and future Vulkan surface creation boundary. Pointer access
   remains host-only inside audited FFI; a stale token fails before WSI work.
5. Inventory color management/HDR, presentation feedback, tearing/FIFO/commit
   timing, linux-dmabuf and DRM syncobj explicit-sync capabilities for M10.
   Do not implement a second renderer or promise VRR/HDR/direct scanout in M9.
   Protocol support, driver support, content format and actual monitor effect
   must be separate future acceptance items.

**Validation:** protocol/backend manifests and operation evidence on at least
COSMIC, one wlroots compositor, KDE/KWin and GNOME/Mutter where available;
unavailable profiles remain required pending release evidence unless Task 01
explicitly selected a smaller release matrix. Surface token destroy/resize
stress uses a mock M10 consumer and real M9 GDI presentation.

**Completion items**

- [ ] Every Appendix A capability has a truthful supported/limited/M10 disposition with evidence.
- [ ] M9 uses SDL-owned Wayland objects without competing dispatch/render ownership.
- [ ] M10 receives an exact tested lifetime/scale/thread contract, not a claimed graphics implementation.

### Task 44 [TODO] — Evaluate newer Linux fast paths with correctness and performance evidence

**Dependencies:** 08, 12, 14, 16, 17, 43. **Primary files:** `crates/sys` wrappers;
runtime reactor/wait/copy internals; `xtask/src/bench.rs`;
new `docs/m9-kernel-evaluation.md` and benchmark fixtures.

**Implementation instructions**

1. Build an evaluation table for each facility: exact UAPI/kernel availability,
   runtime probe, required vs optional, candidate call site, semantic constraint,
   before/after workload, result, retain/reject/defer and follow-up owner.
   Include newly available stable APIs discovered from current official kernel
   docs in addition to the initial list below; no speculative ABI from proposals.
   The completed ntsync/backend decision is not reopened by this task; retain
   the current engine and use existing differential tests as correctness evidence.
2. Measure io_uring batching, fixed files, registered buffers, provided buffers,
   multishot poll/timeouts, task-run/deferred-taskrun and SQPOLL/IOPOLL only where
   applicable. Account for memory pinning, RLIMITs, DMA/I/O restrictions, idle CPU,
   cancellation, CQ pressure and shutdown. No busy polling or arbitrary privileged
   scheduler changes become defaults from one favorable throughput result.
3. Evaluate pidfd_getfd against SCM_RIGHTS; prefer explicit descriptor transfer
   when ptrace/access policy makes pidfd_getfd unsuitable. Evaluate timerfd,
   inotify vs fanotify, reflink/copy_file_range/sparse paths and futex_waitv against
   actual workloads. Filesystem alternatives remain valid on modern kernels.
4. Evaluate `membarrier`/`rseq` only for a measured publication/per-CPU bottleneck
   with a written memory model, migration/preemption/abort proof and before/after
   result. Do not rewrite working locks or QPC merely to use a newer API.
5. Evaluate `mseal` and `MFD_NOEXEC_SEAL` against actual mapping lifetimes. D89
   excludes guest containment as a purpose; reject sandbox-motivated sealing.
   Never seal guest JIT/RWX/image mappings or backing that requires executable
   views. mseal cannot be undone and prevents teardown/remapping; if there is no
   justified immutable process-lifetime runtime object, record rejection.
6. Drop unsuccessful experiments cleanly and retain the evidence. An evaluated
   rejection completes this task's item, not implementation of that facility.
   Update required capabilities only for a justified, documented retained path.

**Input from the Task 10 follow-up (D360, 2026-11-17).** The cross-thread hop
to the reactor was measured for synchronous I/O: 3.5 to 25 times a direct
`pread`/`pwrite` on btrfs, worse on tmpfs. `SINGLE_ISSUER | DEFER_TASKRUN` on
the reactor's ring and a caller spinning before it sleeps did not close it,
and a per-thread ring loses to io-wq punts for btrfs writes and any tmpfs I/O
(`docs/m9-evidence/task10-sync-io-gate-host-microbench/`). Regular-file
transfers therefore stay on the calling thread. Item 2's ring flags need a
workload where the reactor is the bottleneck; the host benchmark there is a
starting harness.

**Input: the timer scheduler on the reactor (2026-11-17, measured, not
decided).** A prototype that runs the D253 scheduler's poll loop as reactor
polls was compared with the scheduler's own thread, in the same binary, 10
alternating rounds twice
(`docs/m9-evidence/task44-item3-timers-on-reactor/`).

- One thread fewer.
- An idle 1 ms waitable timer: no difference (lateness p50 4 µs in both).
- Under overlapped-read load: the timer is about 8 µs later on the reactor
  (p50 13 µs against 4–5), and the reads are 17–19% faster. The cause of
  the speed-up is not established.
- Set + cancel: 17% cheaper on the reactor (465 against 563 ns), from
  merging wakes into half as many passes. A separate thread could do the
  same.

A production version needs a fallback to the thread when the ring is
disabled. `IORING_OP_TIMEOUT` in place of the timerfds was not measured.

**Input: registered files and buffers (2026-11-17, measured, not
decided).** A host micro-benchmark measured one ring doing 4 KiB operations
on a warm page cache, on btrfs and tmpfs, at depths 1 and 32, in two runs
(`docs/m9-evidence/task44-item4-registered-files-buffers/`).

- Registered files save about 7 ns per inline read (199 → 192 ns at depth
  1). Nothing measurable is saved for punted I/O.
- Registered buffers make buffered reads about 15 ns slower. They help only
  `O_DIRECT`, which minwine does not use.
- A minwine overlapped read costs about 2,800 ns, of which the ring
  operation is about 200 ns. The best case is 0.25% of the read, below the
  benchmark's noise, so no minwine prototype was built.

**Validation:** semantic suites for each retained path, cancellation/teardown
stress and paired performance/idle-resource measurements; raw samples and exact
kernel/libc/config metadata. [mseal constraints](https://docs.kernel.org/userspace-api/mseal.html).

**Completion items**

- [ ] Every kernel candidate has a sourced, measured retain/reject/defer decision.
- [ ] Retained optimizations preserve behavior, resource bounds and shutdown safety.
- [ ] No legacy-host fallback, containment machinery or unmeasured feature-count optimization appears.

### Task 45 [TODO] — Implement reproducible GUI target execution and end-state verification

**Dependencies:** 05, 24, 30, 34, 43. **Primary files:** proposed `xtask/src/targets.rs`;
`tests/targets/manifest.txt` and per-target scripts/fixtures;
`docs/m9-target-runs.md`, `docs/targets.md` if introduced for reporting.

**Implementation instructions**

1. Implement Task 05's selected target manifest with program/source/version/hash,
   licenses, companions, non-3D tier, run arguments, prefix state, input script,
   required capabilities, timeout, expected end state and reference Proton result.
   Verify hashes before staging; no mutable auto-update/download during a run.
2. Use an owned nested Wayland session or deliberately selected physical test
   session. Native input injection/capture must be scoped to that session, with
   explicit process/window identification and permission. Do not use XTest/
   XWayland as the proof that the native Wayland path works.
3. Define non-flaky end states using application artifacts, a fixture protocol,
   accessible UI facts or bounded image regions and tolerances. A process staying
   alive, displaying any window, or printing a success log is insufficient.
   Account for compositor decorations, fonts, scale and nondeterministic pixels.
4. Capture application status/stdout/stderr/file effects, selected backend,
   dependency/driver/compositor versions, screenshots or audio only where relevant,
   and process cleanup. A manual-only run is labeled manual with a precise script;
   it cannot be reported as an automated CI check.
5. Run the same selected workload under the recorded Proton environment, keeping
   its separate reference profile explicit. Preserve application inputs and
   version; do not compare two differently configured programs.

**Validation:** replay each target twice from fresh staged fixtures; verify a
deliberate wrong end state fails; timeout/child/window leak tests; validate
reproducibility metadata and license/companion hashes.

**Completion items**

- [ ] At least two user-selected real non-3D programs have reproducible end-state scripts.
- [ ] The runner proves native Wayland execution and rejects false-positive end states.
- [ ] Proton reference and minwine results use the same application workload.

### Task 46 [TODO] — Close actual M9 corpus and selected-program blockers

**Dependencies:** 17, 22, 30, 33, 34, 39, 40, 41, 42, 45.
**Primary files:** current corpus/target manifests, conformance cases;
API implementations identified by actual runs; scope/status blocker ledger.

**Implementation instructions**

1. Run each of the seven `needs=M9` corpus entries using its current approved
   arguments and companion files: fd, 7za, busybox64u, bat, lz4, ninja and python.
   Capture missing static imports, dynamic lookup failures, exceptions and reached
   APIs. A corpus import-coverage report is supporting analysis, not a run result.
2. Implement reached blockers within M9 under their owning task contracts,
   reopening the owner as needed. Keep no-network fixture paths reproducible;
   an unused networking import alone does not move all ws2_32 into M9. Conversely,
   do not hide an actually reached missing API with a success stub.
3. Run selected GUI programs to their full Task 45 end states, including optional
   input/audio interactions declared in their scripts. Track startup/menu/end-state
   separately so a partial launch cannot count as success. Add a regression
   fixture for every repaired blocker when it represents an independent contract.
4. Remove an M9 needs tag only after that program's approved run passes from a
   fresh prefix with verified companions. Do not remove other needs tags or
   reclassify blockers to improve the denominator. bcryptprimitives/rg/gojq and
   other explicit M11 entries remain correctly excluded unless separately changed.
5. If a selected target reveals an unsupported fundamental capability, document
   the exact new prerequisite and decision; do not silently swap the program.
   Preserve prior approved corpus goldens unless a sourced Windows correction
   requires a new oracle/native evidence path.

**Validation:** explicit corpus mode and selected target runs with raw results;
at least three repetitions for deterministic scripts, fresh-prefix and retained-
prefix tests; compare exit/output/file/image/audio effects as declared.

**Completion items**

- [ ] All seven M9-tagged corpus programs pass their approved runs without hidden omissions.
- [ ] At least two real non-3D targets reach their complete scripted end states.
- [ ] Blocker fixes, needs-tag changes and untouched M11 exclusions have exact evidence.

### Task 47 [TODO] — Reconcile API scope, status and whole-milestone obligations

**Dependencies:** 44, 46. **Primary files:** `api/{scope,status}.txt`;
generated `api/STATUS.md`; all new guest exports; `docs/m9-api-scope.tsv`;
coverage/finished-milestone checks and documentation.

**Implementation instructions**

1. Recompute the resolved API ledger against all new DLLs/API sets and the live
   reference universe. Verify first-match precedence, aliases, forwarders and
   direct-vs-inherited status. No new M9 DLL remains `out` merely because a tier
   rule was forgotten; user32/GDI/audio/input/COM/crypto scopes are explicit.
2. For every retained M9 export, require scope-complete evidence and valid tests
   before `tested`. Partial supported operations remain honestly partial. Any
   whole-milestone exception/move needs an exact-name/operation decision and
   user authorization where required; M8's D209 partial-closeout policy does not
   silently grant a new M9 blanket waiver. Do not weaken strict checks to close M9.
3. Audit all 64 bcrypt rows, D181 resource/UI-language/UCRT rows, new NT numbers,
   Zw aliases, private bridges and target-required dynamic APIs. Default export
   checks must find no hidden success stubs or undeclared imports/native pointers.
4. Regenerate API status/API-set tables with their commands. Keep generated
   references unchanged unless deliberately regenerated from pinned authoritative
   inputs. Reconcile `README`, plan, ABI and coverage command descriptions with
   actual newly implemented command/profile behavior.
5. Record retained limitations and ownership in a release exception manifest.
   An export with missing mandatory functionality stays a blocker rather than
   being renamed or moved out of the report. Keep `IMPLEMENTED = 8` until Task 50.

**Validation:** `cargo xtask api-status --write`, `--check`, `--strict`;
`cargo xtask apiset-table --check`; complete guest export/import/base checks;
machine check ledger coverage, duplicate owners and nonexistent test references.

**Completion items**

- [ ] Every M9 obligation has evidence or an explicit authorized disposition.
- [ ] Status words, reported limits, generated tables and actual tests agree.
- [ ] No broad partial waiver, forgotten DLL tier or coverage-only milestone closure remains.

### Task 48 [TODO] — Run the full release validation, stress and physical-device matrix

**Dependencies:** 47. **Primary files:** validation runners/workflows;
`docs/m9-validation-matrix.md`; durable M9 release evidence manifest.

**Implementation instructions**

1. Build the release candidate from a recorded revision or diff hash with locked
   dependencies. Run full `cargo xtask ci`, guest builds/binary/unsafe checks,
   existing M0–M8 conformance/corpus, explicit M9 conformance, target end states
   and the required generated-table checks. Preserve math-reference results;
   `ci --without-math-reference` is useful focused evidence but not full CI.
2. Run unit/mock and no-display profiles in general CI; run real native-Wayland
   nested-compositor profiles on a capable host. Reference release matrix:
   COSMIC, wlroots, KWin and Mutter; physical fractional/mixed-DPI/hotplug,
   real keyboard/IME/raw mouse, physical gamepad/rumble, physical audio and
   independent loopback capture. Record explicit unsupported protocol cases.
3. Run at least 1,000 iterations each of queue/send/APC/wait, async cancel/close,
   IOCP/threadpool shutdown, child bootstrap/exit and device/window hotplug
   races where applicable. Use deterministic barriers/fault injection rather
   than hoping scheduler timing exposes a bug. Track fd/thread/mapping growth.
4. Run required PE/NT decoder fuzz campaigns after relevant changes. Inject
   missing facilities, compositor disconnect, audio device loss, ring failure,
   prefix corruption and low-resource conditions. Check guest errors/rollback,
   runtime diagnostics and no host crashes from invalid guest pointers.
5. Publish a machine-readable matrix separating pass/fail/skipped/not-run/manual
   and required/optional. Unavailable required hardware or Windows evidence
   keeps this task in progress. Do independent validation while awaiting it;
   never transform unavailable tests into passes or reuse old revision evidence.

**Validation:** the commands and profiles are the validation; save exact invocation,
exit code, logs, binaries/dependency hashes, host metadata and durable artifact
references. Repeat broad suites only after fixes or changes justify rerunning.

**Completion items**

- [ ] Full required CI/conformance/fuzz/stress and device/compositor profiles pass.
- [ ] Native Windows semantic evidence and physical effects are traceable to the candidate.
- [ ] All skipped/manual/unsupported outcomes are explicit and no required check is unrun.

### Task 49 [TODO] — Measure clean performance against Wine and Proton

**Dependencies:** 48. **Primary files:** `xtask/src/bench.rs`;
`tests/bench/manifest.txt` and new original workloads; target scripts;
M9 benchmark metadata/report artifacts.

**Implementation instructions**

1. Retain existing common M8 workload definitions. Add original Windows-only
   microbenchmarks for posted/sent messages, mixed waits/APCs, async file+IOCP,
   child startup/inherited pipes, GDI blits and audio/control overhead where
   meaningful. Independently validate operation counts and data effects before
   interpreting timings; a no-op API must not win a benchmark.
2. Use the same guest binaries, dependency/app versions, input files and workload
   definitions for minwine, the installed Wine reference and recorded Proton
   build. Record package/full binary hashes and host kernel, compositor, SDL,
   PipeWire, CPU/power and graphics-driver versions. Do not label the installed
   Wine build pinned when only its measured hash is recorded.
3. Warm up, randomize/interleave engines, collect at least 30 valid timed samples
   per ready microbenchmark after five warmups, and report medians/spread and
   p95/p99 where sample count supports them. Freeze a noise/regression threshold
   before comparing results, using repeated baseline runs on the same host.
4. Measure idle CPU, wakeups, memory/fds/threads, event-to-guest latency, async I/O
   throughput/cancel latency and child startup. Distinguish internal latency from
   physical input-to-photon, queued audio from device latency and M9 2D presentation
   from M10 game frame times. Include energy/idle cost of optional busy paths.
5. Compare against the pre-M9 baseline for regressions and report Wine/Proton
   wins/losses honestly. Investigate statistically meaningful regressions or
   obtain a documented decision; do not change sample filters after seeing results.
   Store the report locally/durably. Publishing commits/branches is separately
   authorized, never automatic through this task.

**Validation:** benchmark protocol and malformed-result checks; full ready-workload
comparison after correctness gates; rerun only noisy/changed workloads with
preserved initial samples and an explanation.

**Completion items**

- [ ] Comparable clean runs include raw samples, uncertainty and exact environments.
- [ ] Correctness, baseline regressions and idle/resource costs are assessed.
- [ ] Every performance claim is bounded by what was measured; no publishing is implied.

### Task 50 [TODO] — Activate M9, close the execution ledger and hand off M10

**Dependencies:** 49. **Primary files:** `xtask/src/conformance.rs` and selector
tests; `docs/{status,plan,decisions,abi}.md`; this file;
M9 scope/evidence manifests; `docs/m10-surface-contract.md`.

**Implementation instructions**

1. Audit Tasks 01–49 and every mandatory completion item. Recheck all M9 exit
   fixtures: SDL-free window/message loop, raw input, XInput, WASAPI tone,
   XAudio2 through actual FAudio, real overlapped read/IOCP and child process with
   an inherited pipe. Require two selected non-3D targets at their end states,
   seven M9 corpus closures, whole-bcrypt accounting and exact scope dispositions.
2. Only after the audit, raise `IMPLEMENTED` from 8 to 9 and update selector/
   finished-milestone tests. Run default conformance, explicit corpus/targets and
   strict generated status checks with M9 active. A passing explicitly selected
   subset before activation is not proof the default selection works.
3. Record new closeout D entry with exact implementation/evidence/benchmark
   revisions, full vs focused CI commands, remaining authorized partials and
   host/compositor/device requirements. Update status/README/plan consistently;
   do not imply M10 rendering, global Wayland privileges or all Windows APIs.
4. Hand M10 the actual opaque surface contract, protocol capability matrix,
   known compositor limits, required Vulkan/DXVK import work and resource/thread
   lifetimes. Keep bcryptprimitives/other M11 items separately owned.
5. Fill each task's execution record and set `[DONE]` only after its evidence
   audit passes. Leave the work reviewable and uncommitted unless the user has
   explicitly authorized a commit; commit authority never implies push authority.

**Validation:** newly activated default test selection plus full release evidence
manifest integrity and documentation consistency. No implementation changes
after the measured revision may be hidden as documentation-only closeout.

**Completion items**

- [ ] All mandatory M9 behavior, targets, corpus and API dispositions pass audit.
- [ ] Default M9 activation is tested and only then reported complete.
- [ ] M10 handoff and durable evidence accurately describe the shipped behavior and remaining limits.

## Appendix A. Wayland capability and acceptance worksheet

Task 43 fills this table per pinned SDL/compositor version, using source/API
verification and actual runtime evidence. Names below are candidate protocol
families; Task 02 must verify exact advertised interface/version names. Do not
confuse experimental/staging status with presence in the pinned SDL release.

| Capability / protocol family | M9 use and acceptance | Missing/limited behavior |
|---|---|---|
| wl_compositor / xdg-shell / seat / data-device | Required window/configure/input/text clipboard; visible mapped window, independent input/clipboard peer | Missing required globals fails the GUI capability profile |
| xdg-decoration / libdecor | Window decoration ownership, resize and nonclient geometry tested | Use pinned SDL's supported decoration path; record exact fallback within Wayland |
| fractional-scale-v1 + viewporter | Logical/pixel scale, mixed outputs and correct GDI buffer sizing | SDL-supported integer/compositor scaling is explicit; no false fractional-support claim |
| relative-pointer + pointer-constraints | Raw relative mouse/capture and focus-loss release | Disable/reject unsupported raw/capture modes accurately; never switch to X11 |
| text-input / input-method integration | Actual Unicode composition and candidate placement via SDL | Record supported IME path and unimplemented IMM/TSF behavior |
| xdg-activation | Token-mediated activation and focus-request handling | Compositor may deny activation; no forced-focus success claim |
| cursor-shape / custom cursor | Real cursor effect, size/scale/lifetime checks | Use supported SDL cursor path, report unsupported shapes |
| idle-inhibit / shortcuts-inhibit | Only explicit API/target request; release on loss/destruction | Policy/absence distinguished from local logical state; no blanket desktop grab |
| xdg-toplevel-icon / app-id / desktop entry | Correct app identity/icon where available | No automatic global desktop-entry install; launcher icon may differ |
| primary selection / session management / dialog extensions | Optional extra desktop integration only if present in the pinned stack and needed | Clipboard remains data-device-based; do not promise session restore from current wiki alone |
| presentation-time / commit-timing / FIFO / tearing-control | Inventory clocks, frame scheduling and permission for M10 | No M9 physical latency/VRR/tearing guarantee |
| linux-dmabuf / linux-drm-syncobj-v1 | Inventory GPU buffer/import/fence capability for M10 | No M9 hand-written GPU synchronization or direct scanout claim |
| color-management / color-representation | Inventory formats/output capabilities for M10 | No HDR/ICC/monitor-gamma change from a GDI preview or metadata-only request |

For every row store: compositor build, negotiated interface/version, SDL API and
pin, minwine operation, host result/error, independent observation, profile,
evidence path and limitation. The canonical protocol authority is upstream
wayland-protocols XML, pinned to the revision inspected by the implementing
agent. The upstream GitLab web tree was access-denied during this planning run;
no protocol XML audit or minwine runtime support is claimed here. Use the
[official wayland-protocols repository](https://gitlab.freedesktop.org/wayland/wayland-protocols)
and [pinned SDL release source](https://github.com/libsdl-org/SDL/tree/release-3.4.20)
for implementation-time verification.

## Appendix B. Exhaustive current bcrypt.dll export ownership

Source: checked-in `api/reference/exports-x64.tsv`, 64 names at the planning
snapshot. Shared exports have one owning task and clearly named extensions.
Task 35 validates this list against the live universe before implementation.

| Owner task | Exact exports |
|---|---|
| 35 | BCryptCloseAlgorithmProvider, BCryptEnumAlgorithms, BCryptEnumProviders, BCryptFreeBuffer, BCryptGenRandom, BCryptGetFipsAlgorithmMode, BCryptGetProperty, BCryptOpenAlgorithmProvider, BCryptSetProperty |
| 36 | BCryptCreateHash, BCryptCreateMultiHash, BCryptDeriveKeyCapi, BCryptDeriveKeyPBKDF2, BCryptDestroyHash, BCryptDuplicateHash, BCryptFinishHash, BCryptHash, BCryptHashData, BCryptKeyDerivation, BCryptProcessMultiOperations |
| 37 | BCryptDecrypt, BCryptDestroyKey, BCryptDuplicateKey, BCryptEncrypt, BCryptExportKey, BCryptGenerateSymmetricKey, BCryptImportKey |
| 38 | BCryptDeriveKey, BCryptDestroySecret, BCryptFinalizeKeyPair, BCryptGenerateKeyPair, BCryptImportKeyPair, BCryptSecretAgreement, BCryptSignHash, BCryptVerifySignature |
| 39 | BCryptAddContextFunction, BCryptAddContextFunctionProvider, BCryptConfigureContext, BCryptConfigureContextFunction, BCryptCreateContext, BCryptDeleteContext, BCryptEnumContextFunctionProviders, BCryptEnumContextFunctions, BCryptEnumContexts, BCryptEnumRegisteredProviders, BCryptQueryContextConfiguration, BCryptQueryContextFunctionConfiguration, BCryptQueryContextFunctionProperty, BCryptQueryProviderRegistration, BCryptRegisterConfigChangeNotify, BCryptRegisterProvider, BCryptRemoveContextFunction, BCryptRemoveContextFunctionProvider, BCryptResolveProviders, BCryptSetAuditingInterface, BCryptSetContextFunctionProperty, BCryptUnregisterConfigChangeNotify, BCryptUnregisterProvider, GetAsymmetricEncryptionInterface, GetCipherInterface, GetHashInterface, GetRngInterface, GetSecretAgreementInterface, GetSignatureInterface |

Task 38 extends Task 37's common Encrypt/Decrypt/ExportKey/DestroyKey dispatch;
Task 39 audits the combined behavior. Unsupported algorithm/property variants
are explicit contracts, not permission for success stubs. Any scope exception
requires an exact recorded decision; this appendix does not grant one.

## Appendix C. Validation command contract and proposed interfaces

Existing commands to reuse, with bounded execution and preserved logs:

```sh
cargo xtask ci
cargo xtask guest-dlls
cargo xtask check-guest-binaries
cargo xtask check-guest-unsafe
cargo xtask guest-progs
cargo xtask conformance --repeat 3 <explicit-case-names>
cargo xtask api-status --corpus tests/corpus/bin
cargo xtask api-status --write
cargo xtask api-status --check
cargo xtask api-status --strict
cargo xtask apiset-table --check
cargo xtask bench --check
cargo xtask bench --smoke
cargo xtask bench --engines minwine,wine,proton --samples 30
```

Before using optional existing switches (especially corpus selection), inspect
the current command parser through Codegraph; do not assume an older handoff's
syntax. Focused host tests use `cargo test -p <owning-crate>`. Changes to `pe`
require the documented 600-second pe_parse campaign; decoder changes need the
corresponding nt_decode campaign. Full CI includes math-reference acceptance;
a timeout or `--without-math-reference` run must be labeled accurately.

The following interfaces are **to be implemented**, not current capabilities:

```text
minwine doctor --json                         Task 02
cargo xtask m9-host-check                    Task 02
cargo xtask m9-check --profile <name>        Task 05
cargo xtask targets [selection/profile]     Tasks 05 and 45, freeze exact grammar before coding
```

Recommended evidence layout (subpaths are conventions, not preexisting files):

```text
target/m9/task-NN/
  commands.jsonl           command, cwd, timing, exit code, log path
  environment.json         revision/diff hash, kernel, toolchain, libraries, devices
  results.json             assertions and pass/fail/skipped/manual/not-run distinctions
  logs/                    bounded command output
  captures/                scoped pixels/PCM/native observations, with hashes
  benchmark/               baseline/result raw samples where applicable
docs/m9-evidence/          compact durable manifests or externally archived artifact references
```

## Appendix D. Source authority and research limits

Local current documentation, exact text coverage data and Codegraph source
observations support the starting map. Memory of the prior M8b task-plan format
was used only to preserve the task/status/execution-record convention; current
M8 closure and `IMPLEMENTED = 8` were checked live.

External implementation authorities are linked near their use. Research checked
the kernel release page, SDL release and public threading/Wayland/DPI/audio docs,
kernel ntsync/futex/mseal docs, Linux syscall manuals, Microsoft message/IOCP/
cancellation/APC/CNG documentation and FAudio's public project/interface. In
particular, ordinary user APCs run in the target thread's alertable context:
[Microsoft APC contract](https://learn.microsoft.com/en-us/windows/win32/sync/asynchronous-procedure-calls).

Moving wiki/main-branch docs may describe features newer than the chosen pin.
Task 02 and Task 43 must verify pins/headers and runtime negotiation before using
them. No dependency was downloaded, no host/device capability was exercised,
no native Windows observation was captured and no runtime test was run to write
this plan. A cited API/protocol's existence is not evidence of minwine support.

## Appendix E. Required focused guest acceptance fixtures

These names are the proposed stable test identifiers to create in the owning
tasks. Sources live in `tests/guest-progs/` and cases in
`tests/conformance/<identifier>/`. They import Windows APIs, never host SDL or
FAudio directly. Additional error/race cases remain required by each task.

| Identifier | Owner | Minimum observable acceptance |
|---|---|---|
| `m9_callback_abi` | 03 | Four register arguments plus stack arguments, full-width return, Win64 register/stack/GS state and nested callback exception behavior |
| `m9_window` | 04 | Custom class, create/destroy callback order, visible native Wayland mapping, per-thread queue and WM_QUIT exit code |
| `m9_wait_apc` | 06–07 | Atomic wait-all/abandonment and user APC delivery only on the target thread at alertable points |
| `m9_timer` | 08 | Manual/auto reset, relative/absolute/rearmed/canceled timers and generation-safe APC completion |
| `m9_overlapped` | 11 | Forced pending read/write, persistent OVERLAPPED, correct data/IOSB/event ordering, cancellation and independent byte readback |
| `m9_iocp` | 12 | Real pending file operations, full-width keys/pointers, correct byte/error packets and port/threadpool cleanup |
| `m9_childpipe` | 14–15 | Child receives exact argv/env/inherited handle, exchanges bytes/EOF through pipe, reports full 32-bit status and is reaped |
| `m9_registry` | 19 | Another runtime reads persisted data and receives correct supported change notification; invalid rights/sizes are tested |
| `m9_manifest_com` | 20–21 | Manifest-sensitive startup, activation stack, in-process class factory and apartment/refcount behavior |
| `m9_messages` | 23 | Reciprocal cross-thread sends, modal/STA pump, queue masks/old input and mixed-handle MsgWait behavior |
| `m9_gdi_dpi` | 24–25 | Independent checkerboard/pixel capture, paint validation and consistent logical/pixel coordinates under scale changes |
| `m9_text_input` | 27 | Physical keys and composed UTF-16 text stay separate; real layout/dead-key/IME path works |
| `m9_rawinput` | 28 | Valid raw packet layout/lifetime, real relative movement and focus-loss capture release |
| `m9_xinput` | 29 | Correct state/packet/ranges/hotplug plus physically observed vibration |
| `m9_dinput` | 30 | Original COM device, custom format, buffered events, acquisition/focus and hotplug behavior |
| `m9_wasapi` | 32 | SDL-free shared-mode tone has independent loopback frequency/channel/amplitude evidence and event-buffer lifecycle checks |
| `m9_waveout` | 33 | PCM/header state, done callback variants and reset/close return all owned buffers |
| `m9_xaudio2` | 34 | Actual FAudio voice path, correct callback thread/order, independently captured tone and teardown |
| `m9_bcrypt_*` | 35–39 | Split provider/hash/cipher/asymmetric/configuration cases, covering all 64 exports and each advertised algorithm/property contract |
| `m9_console` | 40 | Owned PTY console modes/Unicode/conio/control events plus unchanged redirected-handle semantics |
| `m9_mui_resources` | 41 | Language/fallback/size contracts and independently valid committed/canceled PE resource updates |
| `m9_crt_process` | 42 | Spawn/exec/pipe/module aliases preserve Windows arguments, descriptor ownership, wait and errno behavior |

Each fixture's `case.txt` declares oracle/native authority, required profile,
timeout, expected outputs/effects and since=M9 metadata using the runner's
implemented grammar. Prefer `oracle = no` for native-observed contracts Wine
does not match. The actual two or more GUI targets remain separate real programs,
not these minwine-authored conformance fixtures.

Execution record update (2026-11-08, finish)
- Completion items: the three items are `[x]` with evidence above and in `docs/dependencies.md` §5. The validation list is met: wrapper tests (`sys`, 85 unit and integration tests), unavailable-module, io_uring-disabled, absent-display and absent-audio profiles (`platform`, 17 tests), clean dependency build (below), unsafe and layering checks (`check-lints`, `check-platform-deps`).
- Probe coverage: every R1–R11 row of `docs/m9-validation-matrix.md` §3.2 now has a probe, a report check and a test (§3.2a). Decision D229 records the `openat2` disposition (not required) and the `MAP_FIXED_NOREPLACE` probe. New probes: `process::clone3_pidfd_child`, `timer::arm_probe`, `notify::eventfd_probe`, `notify::inotify_probe` (rewritten), `fd::scm_rights_probe`, `fd::memfd_sealable` (now seals), `kernel::mmap_fixed_noreplace_probe`. Doctor checks added: `pidfd.clone3_child`, `socketpair.scm_rights`, `mmap.fixed_noreplace`.
- FAudio: `cargo xtask faudio-build` (new). Log `target/m9/task-02-faudio-build.log`; smoke test `target/m9/faudio_smoke.c` links against `libFAudio.a` and the pinned `libSDL3.a` and returns `hr=0` from `FAudioCreate`.
- Commands and exit codes (host): `cargo fmt --all -- --check` 0; `cargo clippy -p sys -p platform -p cli -p xtask --all-targets -- -D warnings` 0; `cargo test -p platform -p sys` 17 + 85 + 1 + 1 passed; `cargo xtask m9-host-check --probe-display --probe-audio` 0 (`target/m9/task-02/host-check.json`, all required checks available, four profiles supported); `cargo xtask ci --without-math-reference` 0 (log `target/m9/task-02-ci-probes.log`); `check-platform-deps` 0; `check-lints` 0.
- Clean rebuild (Ubuntu 24.04 podman container, copy of the working tree without `target/`, no cached downloads): `fetch-tools` verified CMake, SDL and FAudio hashes; `sdl-build` installed SDL 3.4.20; `faudio-build` installed `libFAudio.a`; `cargo build -p cli`, `cargo test -p platform -p sys` passed. Log `target/m9/task-02-clean-build.log` (copied from scratchpad). With the container's default seccomp profile, `io_uring_setup` returns ENOSYS and `linux-core` is not supported; that is the container, not the host. With `--security-opt seccomp=unconfined`, the same clean tree reports `linux-core` and `console` supported (log `target/m9/task-02-clean-hostcheck-unconfined.log`).
- Math-reference suite: not part of Task 02. The CI host job's `cargo xtask ci` includes it and it exceeded the 1800 s job timeout in the container replica (`analytic_complex_mathematical_acceptance`, 47.7 M tuples); this predates the SDL change and is noted in `docs/decisions/README.md` (earlier M8b evidence).
- Remaining for later tasks, not Task 02: FAudio is not linked by any host crate until Task 34; the SDL build is not cached in CI; R3 seccomp is covered by the probe outcome, not a separate seccomp probe.
- Finished: 2026-11-07T23:19Z (system clock). Working-tree diff hash (`git diff HEAD`, sha256): fbfc8bec35d5cd95e4278b3a939dbcf323f5a9b6ab0a992a853e75d93f3ec4ac; new untracked file `crates/sys/tests/cloexec_probes.rs`. Nothing committed.
