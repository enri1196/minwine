# M9 validation matrix

Planning record from M9 Task 01 (`docs/m9-implementation-tasks.md`), 2026-11-07.
It defines host profiles, the exact required and optional capability list, the
evidence owner for each task, the mandatory exit tests and the estimate. It
describes no implemented M9 behaviour. `IMPLEMENTED` stays 8, and no API status
is promoted by this record.

## 1. Sources and regeneration

| Artifact | Role |
|---|---|
| `docs/m9-api-scope.tsv` | Ownership ledger, one row per tracked obligation (19,357 rows) |
| `docs/m9-scope-rules.tsv` | Ordered first-match ownership rules (task owner, family) |
| `docs/m9-ledger.awk` | Plain-text generator and checks; exits 1 on an unowned or conflicting row |
| `api/scope.txt`, `api/status.txt` | Coverage targets and statuses; the ledger reads them and does not change them |
| `docs/decisions/README.md` D216–D224 | Host baseline, backend, architecture and ledger decisions |

Regenerate the ledger from the repository root (command also in `docs/api-coverage.md`):

```sh
cargo xtask api-status --list '*' > target/m9/task-01/post-change-reference-rows.tsv
{ printf 'dll\tname\ttier\ttarget\tstatus\towner\tdisposition\tfamily\trule\n';
  awk -v rules=docs/m9-scope-rules.tsv -v scope=api/scope.txt -v status=api/status.txt \
      -f docs/m9-ledger.awk target/m9/task-01/post-change-reference-rows.tsv | LC_ALL=C sort; } \
  > docs/m9-api-scope.tsv
```

## 2. Reconciliation evidence (Task 01)

Baseline before the change: `cargo xtask api-status --check --strict` exit 0
(`target/m9/task-01/baseline-api-status-check.log`); `cargo xtask ci
--without-math-reference` exit 0 (`target/m9/task-01/baseline-ci.log`). After the
change, `--check --strict` again exits 0.

| Quantity | Value | How it reconciles |
|---|---:|---|
| Reference export rows (all DLLs, `api-status --list '*'`) | 98,886 | Coverage model input; 80,789 are out of tier |
| Core-tier reference rows | 10,703 | Equals the core total in `api/STATUS.md` |
| Later-tier reference rows | 7,891 | 7,394 before the change, plus 497 in seven new `tier later` DLLs |
| `noref` implementation rows | 751 | kernelbase 654, msvcp140 96, vcruntime140_1 1; from `api/status.txt` and literal `plan` rules |
| Private bridge rows | 12 | New M9 internal obligations with no Windows export |
| **Ledger rows** | **19,357** | 10,703 + 7,891 + 751 + 12 |
| M9-target rows | 372 | 290 core reference + 64 bcrypt (D195) + 18 kernelbase |
| M9-owned-earlier | 276 | Owner task extends a row whose target is M0–M8 |
| M9-reopen-wontfix | 9 | APC rows owned by Task 07; needs the user's confirmation (§5) |
| wontfix-kept | 4 | Not reopened in M9: two `CancelSynchronousIo` (Task 11), two console rows (Task 40); §5 |
| M9-bounded | 1,081 | Proposed M9 scope; later or unplanned target until Task 47 |
| M9-private-new | 12 | Private bridges |
| post-M9 | 17,604 | Explicit exclusion (§6) |
| Unowned or duplicate rows | 0 | Generator exit 0; no duplicate (DLL, name) key |

Check for the 290 and 64 rows: the M9 reference rows are `ucrtbase` 96,
`api-ms-win-crt-private` 59, `api-ms-win-crt-conio` 30, `ntdll` 41, `kernel32` 30,
the other localization/process/stdio/url/library-loader/file contracts (34),
and bcrypt 64.

Dependency graph check: the task register has 50 tasks, all depending on
lower-numbered tasks. The longest hard chain has 21 tasks (depth 20), ending at
Task 50 (§9).

## 3. Host profiles and the exact capability list

### 3.1 Profiles (Task 05 metadata; each case declares its profile)

| Profile | Host needs | Used by | What passing proves | Non-pass result |
|---|---|---|---|---|
| `unit-mock` | none beyond the build | Host unit tests, `VecMemory` and mock services | Logic and error mapping | none; always runs in CI |
| `no-display` | no `WAYLAND_DISPLAY`, no audio device | console-only runs, startup/exit/status (Tasks 03, 40, 42) | Console and CRT behaviour without SDL | none |
| `nested-wayland` | disposable nested Wayland compositor the test owns | window, paint, DPI, focus and input (Tasks 04, 24–28) | native Wayland window, mapped and closed | `skip-feature-absent`, reported separately |
| `physical-desktop` | a real session the user controls | release evidence only (Task 48) | behaviour on real hardware and compositor | `not-run`, never a pass in CI |
| `controller` | an SDL-visible gamepad (physical or uinput-virtual) | XInput and DirectInput tests (Tasks 29, 30) | SDL gamepad mapped to XInput/DirectInput | `skip-feature-absent` |
| `audio-loopback` | PipeWire with a monitorable sink | WASAPI, winmm, XAudio2 (Tasks 31–34) | audio reaches the sink and its timing | `skip-feature-absent` |
| `physical-audio` | the user's PipeWire session, a loopback cable from the front headphone jack to the rear microphone jack, the user present | WASAPI and waveOut through real hardware (Task 48's release matrix; D529, D530) | tones through an analog path: frequency, channels, levels relative to a reference | `not-run`, never a pass in CI |
| `native-windows` | a Windows host the user controls | Windows-observed fixtures (Tasks 01–50, §7) | documented Windows behaviour, with build recorded | not available here; no pass claimed |

Feature absence is always a distinct result, never a CI pass for a required
release profile. Native Windows observations are not produced by this environment,
and no task may claim one.

### 3.1a Task 05 implementation (2026-11-10)

`cargo xtask m9-check --profile <name> [case...]` (`xtask/src/m9check.rs`)
runs one profile and writes `target/m9/task-05/check/<profile>/`:
`results.json` (schema `minwine-m9-results/1`, deterministic: no times, PIDs
or absolute paths), `environment.json` (`minwine-m9-environment/1`: revision,
diff hash, kernel, session, compositor, GPUs, gamepads, audio), `commands.jsonl`,
`logs/` and `cases/<case>/`. A case declares `profiles`, `release-profiles` and
`windows-evidence` in its `case.txt` (grammar in `xtask/src/oracle.rs`).

| Profile | How `m9-check` runs it here |
|---|---|
| `unit-mock` | `cargo test -p xtask`, `-p nt-layer`, `-p platform`, each bounded |
| `no-display` | M9 cases with `WAYLAND_DISPLAY`, `WAYLAND_SOCKET`, `DISPLAY` and `DBUS_SESSION_BUS_ADDRESS` removed |
| `nested-wayland` | cosmic-comp (D238) started in an owned runtime directory, only with `--start-compositor`; absent otherwise, and absent if it does not create its socket in 15 s |
| `physical-desktop` | the starting session, only with `--allow-physical-desktop`; no input injected; `not-run` otherwise |
| `controller` | gamepads read from `/proc/bus/input/devices`; absent when none |
| `audio-loopback` | an owned PipeWire and WirePlumber started by the profile (D470, D476): own runtime, config and state directories, two null sinks and a loopback microphone, no hardware monitor, no D-Bus, never the user's session; a fresh instance per step, each stopped by exact PID. Steps: the analyser self-test (`pw-cat` into `minwine test sink`, `pw-record` of its monitor; a swapped pair must fail), the real-PipeWire `sys` and `platform` `pipewire_audio` tests, then guest cases with the recorder, injector and hotplug actions their `case.txt` declares (`audio-record-ms`, `audio-tone`, `audio-inject`, `audio-hotplug`: `minwine hotplug sink` added and removed with `pw-cli` inside the instance, D491; `audio-default`: the instance's default sink set with `pw-metadata`, the last one back to `minwine test sink`, D495) and the capture analysed in `xtask/src/tone.rs`; the recorder never follows a default change (`node.dont-reconnect`, D495), nor does a minwine stream opened on a specific node (D497, D1420; case `m9_wasapi_fixed`). Absent (`skip-feature-absent`) only when `pipewire`, `wireplumber` or a `pw-*`/`wpctl` tool is missing; an instance that does not come up within 15 s is an `error`. Captures, signals, `SHA256SUMS` and `delay.txt` in `target/m9/task-31/loopback/` |
| `physical-audio` | only with `--allow-physical-audio --sink <node> --source <node>` (ports `--sink-port`, default `analog-output-headphones`, and `--source-port`, default `analog-input-rear-mic`, D530), with the user present (D477 item 3, D529, D530; run by Task 48); `not-run` otherwise. The user's session as a client only: a read-only `pactl` preflight (default sink, active and plugged ports, no mute, no other stream on the sink, WirePlumber's state settled); a quiet probe (both channels, 1225 Hz at 0.01, 400 ms) that must reach the input at -80 dBFS or more and 20 dB above the noise at its frequency, or the run stops with the reference and the cases `not-run` (`host:probe`, D530: jack detection cannot tell a cable from headphones); only then a `pw-cat` reference (left 1000 Hz, right 1500 Hz at 0.5) through the cable; each case with `physical-evidence` recorded from the source with `pw-record` and judged by `tone::analyse_physical` (noise floor from a 1 s lead-in, a tone found before any other verdict and a swap only with a tone at the other's frequency (D530), crosstalk, purity, level within 1 dB of the reference's gain, levels verdict); every stream with `state.restore-props = false` and `state.restore-target = false` (`PIPEWIRE_PROPS` for minwine) and WirePlumber's state hashed before and after. A run that played is filed as `r<N>` under each case's `physical-evidence`. `--rehearse` runs the same inside an owned instance and files nothing |
| `native-windows` | replay of a recorded native run (`windows-evidence`): hashes, OS build and outputs checked; never executed here |

Results are `pass`, `fail`, `timeout`, `error`, `skip-feature-absent` or
`not-run`. The verdict is `fail` on any failure, `incomplete` when a result
that a release needs did not pass or nothing passed, and `pass` otherwise. The
command exits non-zero unless the verdict is `pass`.

### 3.1b Which tests may use Wine goldens (Task 05)

| Kind of test | Authority | Case form |
|---|---|---|
| Console/CRT/NT behaviour that the installed Wine matches (M0–M8 style) | Wine golden through `cargo xtask oracle` (D41, D172) | `oracle = yes`, goldens in `expected/` |
| Behaviour where Wine is known to differ from Windows, or lacks the function | native Windows observation, then a self-checking case (D49) | `oracle = no`; native run in `windows-evidence` |
| Window, class, message order and queue rules (Tasks 04, 23–28) | native Windows only: Wine's user32 is not an oracle for these (D240 found Windows behaviour that the documentation does not state) | `oracle = no`, `native-windows` in `release-profiles` |
| Private bridges and the gate ABI (Tasks 03, 31 bridge, 43) | self-check; no Windows counterpart | `oracle = no`, `no-display` or `nested-wayland` |
| Device effects: pixels, audio, gamepads (Tasks 24–34) | independent capture on the owned compositor or sink, plus native observation of the API contract | `oracle = no`; a mock or an API return alone is never evidence |
| bcrypt vectors (Tasks 35–39) | published standard test vectors; native observation for error codes and properties | `oracle = no` or Wine goldens only where Wine matches |

Deterministic outputs assert relations ("matches: yes", "after WM_CREATE") and
never print HWNDs, handles, addresses, timestamps or global screen
coordinates. `m9-check` fails an M9 case whose stdout prints a `0x` value of
eight or more hex digits.

A native observation is a folder under `docs/m9-evidence/` with the runner, the
OS build capture (`ver` and the registry `CurrentBuild`/`UBR`), stdout, stderr,
the exit code, `SHA256SUMS`, and an `observation.txt` (schema
`minwine-m9-observation/1`) that names the case, the source and its revision
(and how that revision was established), the program hash and the relations the
program asserts. `docs/m9-evidence/task04-windows/` is the first one.

### 3.2 Required Linux capabilities for M9 (all must work, or the host is unsupported)

| ID | Capability | Probe | Owner |
|---|---|---|---|
| R1 | Linux 7.3 or newer, x86-64, pinned reference (D216, D222) | `uname -r`, pinned version in Task 02 | Task 02 |
| R2 | io_uring: setup, `IORING_OP_READ`, `WRITE`, `POLL_ADD`, `TIMEOUT`, `ASYNC_CANCEL`, `FSYNC` (D361), `FUTEX_WAIT` (required since D728) | setup plus `IORING_REGISTER_PROBE` | Task 02, 10, 44 |
| R3 | `kernel.io_uring_disabled` is 0 for the user, and no seccomp rule blocks the calls | probe result and sysctl readback | Task 02 |
| R4 | pidfd: `pidfd_open`, `clone3` with `CLONE_PIDFD`, `waitid(P_PIDFD)` | probe a child | Task 02, 14 |
| R5 | io_uring absolute timeouts (`IORING_OP_TIMEOUT`) on `CLOCK_MONOTONIC` and `CLOCK_REALTIME`; no privileged wake alarm (timerfd until D722) | arm one on each clock, wait for `-ETIME` | Task 02, 08 |
| R6 | eventfd (`EFD_CLOEXEC`) | create, signal, read | Task 02 |
| R7 | inotify: init and watch | watch a temporary directory | Task 02, 16 |
| R8 | memfd with `MFD_ALLOW_SEALING` and `F_ADD_SEALS` (bootstrap metadata) | create and seal | Task 02, 13 |
| R9 | Unix socketpair with `SCM_RIGHTS` | pass a descriptor | Task 02, 13 |
| R10 | CLOEXEC on every descriptor the runtime creates | flag audit in tests | Task 02 |
| R11 | `openat2`, `MAP_FIXED_NOREPLACE` (D2) when current code needs them | verified in Task 02, not assumed | Task 02 |

Profile-specific required capabilities:

| Profile | Required | Notes |
|---|---|---|
| `nested-wayland` | Wayland compositor advertising `xdg-shell`; SDL3 built with Wayland, X11 off (D217) | XWayland windows are a failing result |
| `audio-loopback` | PipeWire (minwine's own client, D1420), a monitorable sink for capture | Task 31 pinned the SDL3 audio build; D1420 replaced it |
| `controller` | evdev/udev gamepad visible to SDL | virtual uinput devices are test doubles, labelled as such |

### 3.2a Task 02 disposition of R1–R11 (2026-11-08)

Each R row now has a probe, a check id in `minwine doctor` (`crates/platform/src/capability.rs`), and tests.

| ID | Probe (`sys`) | Report check id | Evidence |
|---|---|---|---|
| R1 | `kernel::release`, `MINIMUM_KERNEL` | `kernel.version` | host 7.3.1 on this machine; reference 7.3.3 (D216, D222) |
| R2 | `uring::setup`, `uring::opcodes` | `io_uring.setup`, `io_uring.op.*` | `IORING_REGISTER_PROBE` for every required opcode (five at Task 02; `fsync` added by D361, `futex_wait` by D728) |
| R3 | `uring::disabled_sysctl` plus setup result | `io_uring.setup` detail | sysctl readback; a seccomp denial surfaces as `denied`, not `available` |
| R4 | `process::pidfd_open`, `process::clone3_present`, `process::clone3_pidfd_child` | `pidfd.open`, `clone3.abi`, `pidfd.clone3_child` | a child started by `clone3(CLONE_PIDFD)` exits 0 and `waitid(P_PIDFD)` reports it |
| R5 | `uring::timeout_probe` | `io_uring.timeout` | an absolute timeout 1 ms ahead on each clock completes with `-ETIME` within 1 s; no wake alarm (D722) |
| R6 | `notify::eventfd_probe` | `eventfd.create` | write 1, read 1 |
| R7 | `notify::inotify_probe` | `inotify.create` | `MOVED_TO` event for a rename in a private temporary directory, then removed |
| R8 | `fd::memfd_sealable` | `memfd.seal` | `F_ADD_SEALS(SHRINK)` then `F_GET_SEALS` |
| R9 | `fd::scm_rights_probe` | `socketpair.scm_rights` | memfd sent with `SCM_RIGHTS`, received file has the same device and inode |
| R10 | `crates/sys/tests/cloexec_probes.rs` | none (test) | `FD_CLOEXEC` on every descriptor a probe returns |
| R11 | `kernel::mmap_fixed_noreplace_probe` | `mmap.fixed_noreplace` | a second `MAP_FIXED_NOREPLACE` over a live page returns `EEXIST`; `openat2` is not required (D229) |

### 3.3 Optional capabilities (feature-gated; absence is reported, not a failure of the base profile)

| Capability | Gate | Owner |
|---|---|---|
| `futex_waitv` | removed (D728): rejected for M9 (D727, row 17), and `doctor` no longer probes it | Task 44 |
| `/dev/ntsync` | not used; the engine follows ntsync's interface (D239) | Task 06 |
| `copy_file_range`, `FICLONE`, `SEEK_DATA`/`SEEK_HOLE` | sparse and copy semantics; the test filesystem must support them | Task 17 |
| `membarrier`, `rseq` | evaluation candidates for per-CPU structures | Task 44 |
| `mseal`, `MFD_NOEXEC_SEAL` | evaluation for sealing runtime mappings | Task 44 |
| SQPOLL, IOPOLL, registered buffers, provided-buffer rings | never default; evaluated only | Tasks 10, 44 |
| Native Wayland protocols beyond `xdg-shell` | per-feature; reported as unsupported when absent | Task 48 (D726; was Task 43) |

## 4. Ownership summary by task

Counts from `docs/m9-api-scope.tsv`. "Private" is the number of private bridge rows
the task defines. Tasks with no row own no Windows export and are verified by
their own execution record.

| Task | Owned rows | Dispositions | Family (example names) |
|---:|---:|---|---|
| 01 | 0 | — | this matrix and the ledger |
| 02 | 0 | — | dependency pins, capability probes |
| 03 | 2 private | private | `platform-request-family`, `guest-callback-frame` |
| 04 | 30 | 29 M9-bounded, 1 private | window class, queue, `CreateWindowExW` |
| 05 | 0 | — | evidence profiles |
| 06 | 10 | 10 owned-earlier | `WaitForSingleObject` and `WaitForMultipleObjects` (non-Ex) |
| 07 | 25 | 16 owned-earlier, 9 reopen-wontfix | APCs, `SleepEx`, `WaitFor*Ex` |
| 08 | 67 | 49 bounded, 17 owned-earlier, 1 private | `CreateWaitableTimer`, `Nt*Timer`, threadpool timers |
| 09 | 5 | 4 owned-earlier, 1 private | `NtReadFile`, `NtWriteFile` |
| 10 | 0 | 1 private | io_uring reactor bridge |
| 11 | 27 | 11 owned-earlier, 8 bounded, 6 M9, 2 wontfix-kept | `ReadFileEx`, `GetOverlappedResult`, `CancelIoEx` |
| 12 | 35 | 34 bounded, 1 private | IOCP, `GetQueuedCompletionStatus`, threadpool I/O |
| 13 | 22 | 13 owned-earlier, 8 bounded, 1 private | `DuplicateHandle`, `OpenProcess`, child bootstrap |
| 14 | 30 | 19 owned-earlier, 11 bounded | `CreateProcessW`, `GetExitCodeProcess`, `GetStdHandle` |
| 15 | 31 | 31 bounded | `CreateNamedPipeW`, `CreatePipe`, `NtCreateNamedPipeFile` |
| 16 | 15 | 15 bounded | `ReadDirectoryChangesW`, change notifications |
| 17 | 21 | 17 owned-earlier, 4 bounded | `CopyFileExW`, `MoveFileWithProgressW`, `DeviceIoControl` |
| 18 | 0 | — | registry storage (exports owned by Task 19) |
| 19 | 245 | 245 bounded | `Reg*` (advapi32), `NtOpenKey` family |
| 20 | 22 | 22 bounded | `CreateActCtxW`, `ActivateActCtx`, `Rtl*ActivationContext` |
| 21 | 137 | 136 bounded, 1 private | `CoInitializeEx`, `CoCreateInstance`, `SysAllocString` |
| 22 | 114 | 113 bounded, 1 owned-earlier | `SHGetKnownFolderPath`, `Path*` (shlwapi) |
| 23 | 13 | 12 bounded, 1 private | `SendMessageW`, `MsgWaitForMultipleObjects(Ex)` |
| 24 | 27 | 27 bounded | `BeginPaint`, `BitBlt`, `CreateDIBSection` |
| 25 | 37 | 37 bounded | `SetProcessDpiAwarenessContext`, `GetDpiForMonitor`, `MonitorFromWindow` |
| 26 | 35 | 35 bounded | `SetFocus`, `OpenClipboard`, `LoadCursorW`, `TrackPopupMenu` |
| 27 | 68 | 68 bounded | `GetKeyState`, `ToUnicode`, `Imm*` (imm32) |
| 28 | 17 | 16 bounded, 1 private | `RegisterRawInputDevices`, `GetRawInputData`, `ClipCursor` |
| 29 | 7 | 7 bounded | `XInputGetState`, `XInputSetState` (xinput1_4) |
| 30 | 3 | 3 bounded | `DirectInput8Create` (dinput8) |
| 31 | 0 | 1 private | SDL audio service bridge |
| 32 | 8 | 8 bounded | `ActivateAudioInterfaceAsync` (mmdevapi) |
| 33 | 55 | 55 bounded | `waveOutOpen` family, `timeBeginPeriod`, `timeSetEvent`, midiOut/midiStream without a device (D499) |
| 34 | 10 | 10 bounded, 1 private | `XAudio2Create`, `CreateAudioReverb` (xaudio2_9; the two undocumented creation exports are post-M9, D549), combase's private `minwine_com_internal_thread` and `minwine_com_program_mta` (D561), `xaudio2-service-bridge` |
| 35 | 11 | 9 M9, 2 bounded | `BCryptOpenAlgorithmProvider`, `BCryptGenRandom` (owners as plan Appendix B, D568); ntdll's `NtDeviceIoControlFile`/`ZwDeviceIoControlFile` for `\Device\CNG` (D571) |
| 36 | 11 | 11 M9 | `BCryptCreateHash`, `BCryptDeriveKeyPBKDF2`, `BCryptProcessMultiOperations`; named extensions, owners unchanged (D579): `BCryptGenerateSymmetricKey`/`BCryptDestroyKey` for the seven KDF algorithms (Task 37's rows) and the hash and KDF-key answers of `BCryptGetProperty`/`BCryptSetProperty` (Task 35's rows) |
| 37 | 7 | 7 M9 | `BCryptGenerateSymmetricKey`, `BCryptEncrypt`, `BCryptDestroyKey`; one key-dispatch module owning the checks common to all key kinds, which Task 38 extends (D608 item 4); named extension, owner unchanged (D608 item 3): the cipher-key answers of `BCryptGetProperty`/`BCryptSetProperty` (Task 35's rows) |
| 38 | 8 | 8 M9 | `BCryptGenerateKeyPair`, `BCryptSignHash`, `BCryptDeriveKey`; named extensions, owners unchanged (D616 item 3): the asymmetric rows of Task 37's key dispatch (`BCryptExportKey`, `BCryptEncrypt`, `BCryptDecrypt`, `BCryptDestroyKey`, `BCryptDuplicateKey`) and the asymmetric-key and secret answers of `BCryptGetProperty`/`BCryptSetProperty` (Task 35's rows); `BCryptEncapsulate`/`BCryptDecapsulate` are in no ledger row, owner open for the user (D616 item 4) |
| 39 | 29 | 29 M9 | `BCryptRegisterProvider`, `BCryptCreateContext`, the six `Get*Interface` exports |
| 40 | 299 | 129 M9, 168 owned-earlier, 2 wontfix-kept | console terminal core, `_getch`, `_kbhit`, `__conio_common_*` |
| 41 | 158 | 80 tested, 64 partial, 14 wontfix-kept (D673 item 3) | `GetUILanguageInfo`, `UpdateResource`, `LdrRes*`; 150 rows at planning, 8 more from new kernelbase and ntdll rows |
| 42 | 140 | 16 tested, 124 partial (D681 items 3 and 4) | `_spawnv`, `_popen`, `_cwait`, `_o_system` and their aliases; 76 rows retargeted from `later` to M9 by the user (D674 item 1) |
| 43 | 0 | — | Wayland integration and the M10 surface handoff |
| 44 | 0 | — | optimization evaluations |
| 45 | 0 | — | target runner and end-state scripts |
| 46 | 0 | — | M9 corpus and real-program blocker closure |
| 47 | 0 | — | scope and status reconciliation (promotes the bounded rows that are confirmed) |
| 48 | 0 | — | full validation and the hardware/compositor matrix |
| 49 | 0 | — | clean performance comparisons |
| 50 | 0 | — | M9 activation and M10 handoff |

Task 40 is the largest owner (299 rows), mostly the console family and the
D181 console and CRT moves; Task 19 is next (245 rows, registry).

## 5. Reopened `wontfix` rows (need the user's confirmation)

Nine APC rows currently target `wontfix`. The M9 plan requires them, so the
ledger marks them `M9-reopen-wontfix`. Their targets stay `wontfix` until the
user confirms the reopening and Task 47 records it.

| Rows | Owner | Reason |
|---|---|---|
| `QueueUserAPC` (kernel32, kernelbase, api-ms-win-core-processthreads) | Task 07 | APCs, plan M9 "what games need" |
| `NtQueueApcThread`, `NtQueueApcThreadEx`, `ZwQueueApcThread` (ntdll) | Task 07 | Same |
| `NtAlertThread`, `NtAlertResumeThread`, `NtTestAlert` (ntdll) | Task 07 | Alertable waits |

Four further `wontfix` rows are `wontfix-kept`: they are not reopened in M9 and
need no decision here. `CancelSynchronousIo` (kernel32 and api-ms-win-core-io,
Task 11) and `OpenConsoleW` and `GetConsoleInputWaitHandle` (kernel32, Task 40)
stay `wontfix` unless a D entry reopens them in their own tasks.

## 6. Explicit post-M9 boundary

17,604 ledger rows are `post-M9`. They include, by example:

- msvcrt breadth beyond the M8 targets, and `ws2_32`, `version.dll` and the
  later-tier shell string helpers (`StrCpy*`, `StrCmp*`);
- the VDM, WOW and 16-bit families, and winmm MCI, MIDI (except the 19 midiOut/midiStream rows of D499), mixer, AUX and joystick;
- the NLS language-group enumeration (`EnumSystemLanguageGroups*`, a D181 extra);
- `dinput8` registration exports (`DllRegisterServer`, `DllUnregisterServer`) and
  the `ucrtbase` names not listed in §4;
- the remaining `wontfix`, `M11` and `later` rows of tracked DLLs.

Untracked DLLs are not M9 obligations until a later decision adds a tier line.
They include `comctl32`, `comdlg32`, `uxtheme`, `dwmapi`, `gdiplus`, `opengl32`,
`xinput1_3`, `xinput9_1_0`, `xaudio2_8`, `x3daudio1_7` and the Direct3D families.

## 7. Evidence owners per task

Every task is the named evidence owner for its own ledger rows and its own
completion items. The per-task evidence directory is `target/m9/task-NN/`. Durable
evidence is the checked-in ledger, decisions and compact manifests, and any raw
capture is hashed in its execution record. The table lists the case family each task
must add, by profile.

| Task | Case family (`tests/conformance` or `tests/guest-progs`) | Profile |
|---:|---|---|
| 02 | Task 02 probes: `sys` unit and integration tests (`crates/sys/src/{process,timer,notify,fd,kernel}.rs`, `crates/sys/tests/{descriptor_probes,cloexec_probes}.rs`), classification tests in `crates/platform/src/capability.rs`; success, failure and FD cleanup | unit-mock, no-display |
| 03 | `m9_callback_abi_*`: four-plus arguments, 64-bit returns, FP/register state, nested callbacks | unit-mock, no-display |
| 04 | `m9_window`: class, WndProc, queue, quit, failed creation, visible window | nested-wayland, native-windows |
| 05 | `m9_harness_*`: case metadata, skip/fail/timeout separation, leak cleanup | unit-mock |
| 06 | `m9_wait_*`: mixed readiness, wait-all atomicity, owner death, 1,000-repeat races | unit-mock, native-windows |
| 07 | `m9_apc`: target-thread delivery, alertable outcomes, 1,000-repeat exit race | unit-mock, native-windows |
| 08 | `m9_timer`: relative/absolute, periodic, clock jump, suspend | unit-mock, native-windows |
| 09 | `m9_io_model`: all state transitions, short I/O, EOF, stale IDs | unit-mock |
| 10 | `m9_uring_*`: real regular-file and pipe traffic, 10,000-request stress | no-display |
| 11 | `m9_overlapped`: pending pipe, byte effects checked independently | unit-mock, native-windows |
| 12 | `m9_iocp`: real pending reads, concurrency, close and shutdown races | no-display, native-windows |
| 13 | `m9_bootstrap`: round-trip metadata, three-generation tree | unit-mock, no-display |
| 14 | `m9_createprocess`: quoting, environment, suspended start, status >255, 1,000 iterations | no-display, native-windows |
| 15 | `m9_pipes`: EOF propagation, message framing, broken pipe | no-display |
| 16 | `m9_dirnotify`: create, rename and delete notifications | no-display |
| 17 | `m9_copy`: progress, cancellation, sparse files | no-display |
| 18 | `m9_registry_storage`: persistence across processes in a prefix | unit-mock |
| 19 | `m9_registry`: Win32 and NT key APIs, notifications | no-display, native-windows |
| 20 | `m9_manifest`: activation contexts and manifest startup | no-display |
| 21 | `m9_com`: apartments, class factories, marshaling | no-display |
| 22 | `m9_known_folders`: known-folder paths and path helpers | no-display |
| 23 | `m9_msg`: sent messages, modal loop, MsgWait, timers, paint, A/W, STA pump | nested-wayland, native-windows |
| 24 | `m9_gdi`: clear and blit presentation, paint lifecycle | nested-wayland |
| 25 | `m9_dpi`: DPI awareness, monitors, resize, fullscreen | nested-wayland, physical-desktop |
| 26 | `m9_focus`: focus, clipboard, cursor, popups | nested-wayland |
| 27 | `m9_keyboard`: key messages, Unicode text, IME | nested-wayland |
| 28 | `m9_mouse_raw`: mouse messages, raw input, relative capture | nested-wayland |
| 29 | `m9_xinput`: state, rumble, capabilities | controller |
| 30 | `m9_dinput8`: device enumeration and state | controller |
| 31 | `m9_audio_service`: format, timing, underrun | audio-loopback |
| 32 | `m9_wasapi`: shared-mode tone; `m9_wasapi_physical`: the physical session's WASAPI tones (D529) | audio-loopback; physical-audio |
| 33 | `m9_winmm`: timer callbacks, periods and the clock (D506, D509); `m9_winmm_nodevice`: the MIDI and waveOut answers without a device and the error texts (D510); `m9_waveout`: waveOut with devices, two tones and a default change (D513 to D515); `m9_playsound`: PlaySound and sndPlaySound from memory, files, a WAVE resource and registry aliases, two tones (D518); `m9_waveout_physical`: the physical session's waveOut tones through WAVE_MAPPER (D529) | no-display; audio-loopback; physical-audio |
| 34 | `m9_xaudio2`: XAudio2 tones through FAudio over WASAPI (six tone families), callback order and thread, creation, mastering, buffers, routes, matrices, ratios, operation sets, MS-ADPCM, effects and their chains, the volume meter, X3DAudio (D552, D554 to D561, D563 to D567; native-windows: run r12, D521); `m9_xaudio2_hotplug`: OnCriticalError on device loss and a default-following engine across default changes (D562; no native run: no hotplug on the hosted runner); `m9_xaudio2_stress`: voice churn, DestroyVoice and Release from callbacks and while playing, engine cycles, time-bounded (D562; native-windows: run r11); `m9_xaudio2_freed`: a freed queued buffer ends the process with STATUS_ACCESS_VIOLATION (D562; native-windows: run r11) | audio-loopback (all four); native-windows (m9_xaudio2, m9_xaudio2_stress, m9_xaudio2_freed) |
| 35 | host tests of `crates/cng` (tables compared with the filed native probe run), nt-layer's `\Device\CNG` and `NtDeviceIoControlFile`, and `sys`'s getrandom wrapper with injected failures; `m9_bcrypt_object`: providers, enumeration, properties, pseudo-handles, `BCryptGenRandom` and the FIPS answer, self-checking against the native evidence (`oracle = no`); python's startup reaching the device (D573) | unit-mock; no-display; native-windows (once run) |
| 36 | `m9_bcrypt_hash_probe` (native observation, D583 item 1); host tests of `crates/cng` against published vectors (FIPS 180-4, RFC 1319/1320/1321, RFC 2202/4231, RFC 4493, NIST GCM and KBKDF vectors, RFC 6070/7914, RFC 5869, ACVP one-step KDA, SP 800-135 TLS) and the filed native outputs; `m9_bcrypt_hash`: hashes, HMAC, CMAC, GMAC, multi-hash, PBKDF2, DeriveKeyCapi and the seven KDFs through `BCryptKeyDerivation`, self-checking against the vectors and the native evidence (`oracle = no`, D583) | unit-mock; no-display; native-windows (once run) |
| 37 | `m9_bcrypt_key_probe` (native observation, D612 item 1); host tests of `crates/cng` against published vectors (NIST SP 800-38A, FIPS 197, NIST CAVP GCM, CCM, TDES, XTS and KW, SP 800-38C, FIPS 81, SP 800-17, SP 800-67, RFC 2268, RFC 6229, RFC 8439, RFC 3394) and the filed native outputs, the GCM/CCM/ChaCha20-Poly1305 compositions against `aes-gcm`, `ccm` and `chacha20poly1305`; `m9_bcrypt_key`: every cipher and mode through the seven exports (one-shot, chained, in place, padded, duplicated, exported and imported, wrapped keys), self-checking against the vectors and the native evidence (`oracle = no`, D612) | unit-mock; no-display; native-windows (once run) |
| 38 | `m9_bcrypt_asym_probe` (native observation, D621 item 1); host tests of `crates/cng` against published vectors (NIST CAVP FIPS 186 RSA, ECDSA and DSA, KAS ECC and FFC, ACVP ML-DSA and ML-KEM, RFC 7748, Wycheproof RSA/ECDSA/ECDH files, the LAMPS composite drafts' vectors) and the filed native fixtures; `m9_bcrypt_asym`: key pairs, blobs, signatures, RSA encryption, agreement, `BCryptDeriveKey` and ML-KEM, self-checking against the vectors, the native evidence and embedded minwine-produced fixtures Windows checks in the case's native run (interoperability in both directions, `oracle = no`, D621) | unit-mock; no-display; native-windows (once run) |
| 39 | `m9_bcrypt_config_probe` (native observation, D634 item 1); host tests of `crates/cng` (the configuration model, its registry encoding, resolution and the query blocks) and `crates/registry` (the seed level) against the filed native output; `m9_bcrypt_config`: contexts, functions, properties, provider registration and resolution, every query in its three sizing forms, a second process's view, change notification and the `Get*Interface` tables, self-checking against the native evidence (`oracle = no`, D634 item 4); slice 3: `m9_bcrypt_router_probe` with the test provider DLL `m9_bcrypt_testprov` (native observation of the router, D642; runs r1 to r3, D643 to D645), `crates/cng`'s router host tests over a stand-in table, and `m9_bcrypt_router`, replaying r4 self-checking (`oracle = no`, D645 item 9, D647 item 7) | unit-mock; no-display; native-windows (`m9_bcrypt_config` case run r2, `m9_bcrypt_router` case run r2, D648) |
| 40 | `m9_console_probe` (native runs r1 to r4, D650 to D662); `m9_console`: the probe under minwine through its own pseudoconsole, 1,652 lines compared with r4 (handles, names, modes, code pages, titles, sizes, input records, cooked and raw reads, output, the screen buffer, control events, allocation and inheritance, conio); `m9_conio`: conio without a terminal; `m9_rtlconsole` (D664); PTY-backed host tests in `nt-layer`, `runtime` and `sys` | no-display native-windows (m9_console, m9_rtlconsole) |
| 41 | `m9_uilang_probe`, `m9_mui_probe`, `m9_resupdate_probe`, `m9_delayload_probe` (native runs r1 and r2, D666 to D668) and `m9_rtlmuipath_probe` (D671); `m9_uilang`, `m9_mui`, `m9_resupdate`, `m9_rtlmuipath`, `m9_delayload` (each comparing its probe's native lines) and `m9_known_folders` (re-run); host tests of `rtl::uilang`, `rtl::mui`, `rtl::delayload`, `pe::resource_write`; `pe_parse` fuzzing | no-display native-windows (all six cases, D673) |
| 42 | `m9_crtproc_probe` (native runs r1 to r3, D674 to D676); `m9_crtproc`: the probe under minwine, 598 lines compared with r3, and the variadic forms (D678); `m9_crtshell`: system and `_popen` with the program as its own interpreter, and the no-interpreter results (D679, D680); `m9_runtimedata`: STARTUPINFO's C runtime data and descriptor inheritance (D677); host tests of `crt::spawn`, `crt::fdinherit`, `crt::dosmap`, the bootstrap and the request block | no-display native-windows (all three cases, D681) |
| 43 | `m9_wayland_caps`: capability reports and the M10 surface handoff | nested-wayland |
| 44 | evaluation records only; no case unless a feature is adopted | — |
| 45 | target runner and end-state scripts | nested-wayland |
| 46 | corpus and real-program closure | no-display, nested-wayland |
| 47 | `api-status --strict` plus ledger reconciliation | unit-mock |
| 48 | full release validation and hardware/compositor matrix; the physical-audio session inherited from Tasks 32 and 33 (D530) | physical-desktop, physical-audio, native-windows |
| 49 | clean comparisons with `cargo xtask bench` | no-display (performance) |
| 50 | activation check and M10 handoff | unit-mock |

Feature absence in any profile is reported as `skip-feature-absent`, separately from
failure. Task 01 adds no case, so the conformance `IMPLEMENTED` value stays 8.

## 8. Mandatory exit tests

From the plan's M9 exit list. Each program is SDL-free unless noted, and each is
verified against Windows-documented behaviour, with Wine only as an oracle.

| Exit test | Owners |
|---|---|
| window plus message loop | Tasks 04, 23 |
| raw input | Task 28 |
| XInput | Task 29 |
| WASAPI tone | Tasks 32, 31 |
| XAudio2 through FAudio | Tasks 34, 21 |
| overlapped file read with an IOCP | Tasks 11, 12 |
| child process with an inherited pipe | Tasks 14, 15, 13 |
| at least two real non-3D target programs run to their scripted end state | Tasks 05 (selection), 45, 46 |

The two real target programs are mandatory. Task 05 proposes candidates for the
user to select. Nothing is selected or downloaded here. The candidates are in
`docs/m9-target-runs.md` and `tests/targets/manifest.txt` (Task 05,
2026-11-10); none is selected yet.

## 9. Estimate (replaces the 8–12 week figure)

The old estimate is withdrawn. This section gives the structure of the schedule
from the task graph. It does not give a week range, because the inputs that would
produce one are not yet known.

- Tasks: 50 in the register; 49 carry work. Task 01 alone is documentation.
- Longest hard chain: 21 tasks, depth 20, ending at Task 50:
  01→02→03→04→05→06→19→20→21→23→24→25→26→27→40→42→46→47→48→49→50. It runs
  through the wait engine (06), registry (19), manifests (20), COM (21), the GUI
  chain (23–27), CRT process wrappers (40, 42) and the M9 closure (46–50).
- Parallel tracks that can run after Task 05 are independent of each other:
  registry (18–19), bcrypt (35–39), COM (21–22), I/O (09–12, 16–17), audio (31–34),
  input (28–30), and UI languages and resources (41).

What a number would need, and what is not yet stated:

1. Staffing: how many agents or engineers run in parallel, and how much review
   capacity exists. The plan does not state this.
2. External evidence: availability of native Windows captures, physical desktop
   sessions, controllers and an audio sink. Each one gates a profile in §3.1.
3. Measured stage duration: the first real calibration is Task 04, the first
   window slice, after Tasks 02 and 03. Its measured duration per stage multiplied
   by the 21-task chain gives the first defensible range.

## 10. Decisions the user must make

1. Confirm or narrow the 1,081 `M9-bounded` rows (the proposed families, §4).
2. Confirm the nine reopened APC `wontfix` rows (§5).
3. Confirm the post-M9 boundary and the untracked-DLL list (§6), including
   `xinput1_3`, `xaudio2_8` and `comctl32`.
4. Provide the staffing and external-evidence assumptions for §9.
5. Confirm the kernelbase implementation rows (654 `noref` rows, D224). They are
   included so that every M9 plan rule has an owner.
