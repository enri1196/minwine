# minwine

minwine runs 64-bit Windows programs and games on Linux x86-64. It is a
runtime, not a Wine fork: it contains no Wine code. The Windows API layer
(ntdll, kernelbase, kernel32, user32, the C runtime and the rest) is written
in Rust, and real PE binaries load through minwine's own loader against
those DLLs.

- Status and what works today: [`docs/status.md`](docs/status.md)
- Plan: [`docs/plan.md`](docs/plan.md)
- Decisions: [`docs/decisions/README.md`](docs/decisions/README.md)
- Guest ABI: [`docs/abi.md`](docs/abi.md)
- API coverage: [`docs/api-coverage.md`](docs/api-coverage.md), [`api/STATUS.md`](api/STATUS.md) and M9's release exceptions [`docs/m9-release-exceptions.md`](docs/m9-release-exceptions.md)

## How it differs from Wine

- **No wineserver.** Wine sends many calls to a separate server process:
  handles, registry, process information, exception lookups. minwine runs the
  NT layer inside the process, so those calls are ordinary function calls. In
  the benchmarks this accounts for most of the gap on NT calls, file I/O and
  SEH.
- **Its own synchronization engine, with real wait-all.** Events,
  semaphores and mutexes live in an in-process engine that follows ntsync's
  interface (D69, D219, D239). `WaitForMultipleObjects` decides wait-any and
  wait-all under one lock and hands an object straight to the thread it
  wakes, so a woken thread already owns what it waited for; it does not
  build waits on `futex_waitv`, which only reports that some word changed
  and has no wait-all (D243, D727). Process-local events and semaphores have
  a guest-side fast path that skips the gate entirely (D421), and objects
  shared with child processes live in a shared arena (D272). A local event
  round trip costs about 121 ns, against about 2,040 ns under Wine with
  ntsync (`docs/m9-evidence/task44-row22-family-path/`).
- **Asynchronous I/O on io_uring.** Each process has one bounded io_uring
  reactor thread (D218, D257): overlapped reads and writes, pipe waits
  (`IORING_OP_FUTEX_WAIT`, D728), flushes, cancellation and waitable timers
  (`IORING_OP_TIMEOUT`, D722) all go through one ring, one
  `io_uring_enter` per pass (D723). Reads the page cache already holds
  complete on the calling thread with `RWF_NOWAIT` (D392). io_uring is
  required; there is no epoll fallback. Each kernel facility minwine uses or
  rejects is measured in [`docs/m9-kernel-evaluation.md`](docs/m9-kernel-evaluation.md).
- **Clock from the TSC.** `QueryPerformanceCounter` reads the time-stamp
  counter from user mode, without a system call (D109).
- **Own code, Wine as a reference only.** Wine is used to check behaviour and
  as a benchmark baseline (D1). Windows behaviour is the target; where Wine
  differs from Windows, minwine follows Windows, checked by native Windows
  runs.
- **Not a sandbox.** A program runs with your user's privileges and can reach
  anything you can, as under Wine (D89). For isolation, run minwine inside a
  container or as a separate user.
- **Measured, not claimed.** `cargo xtask bench` runs the same guest programs
  under minwine, the installed Wine and GE-Proton on one machine and keeps the
  raw samples (D99, D101, D102). Completeness is counted against a declared
  target set (plan §5.2).

## Requirements

- Linux x86-64, kernel 7.3 or newer, with io_uring enabled (D216, D218).
- Rust via rustup. `rust-toolchain.toml` pins the toolchain and the
  `x86_64-pc-windows-gnu` target.
- To build the guest DLLs and test programs: [llvm-mingw](https://github.com/mstorsjo/llvm-mingw)
  (pinned version in `docs/decisions/README.md`) with its `bin/` on `PATH`.
- For windows: a Wayland compositor (SDL3, no X11, D217). For audio: PipeWire.
- To record golden outputs: Wine (oracle only; CI never needs it).
- For benchmarks: the installed Wine and the pinned GE-Proton11-7
  (`cargo xtask bench-engines`).
- For graphics (from M10): a Vulkan 1.3 driver.

## Quick start

```sh
cargo xtask ci                      # fmt, clippy, tests, lint and unsafe checks, API coverage --strict (with the M9 ledger)
cargo xtask guest-dlls              # build the guest DLLs into target/guest/system32
cargo xtask guest-progs             # build tests/guest-progs/*.c
cargo run -p cli -- run target/guest-progs/hello.exe
cargo run -p cli -- doctor          # what this host supports
```

`cargo xtask help` lists every command.

## Running programs

`minwine run [options] app.exe [args...]` is the only run path.

| Option | Effect |
|---|---|
| `--prefix DIR` | the persistent prefix (default `$HOME/.local/share/minwine/prefix`); `C:\` is its `drive_c`, `Z:\` the host root |
| `--system32 DIR` | use these DLLs instead of the prefix's `C:\Windows\System32` copies |
| `--work-dir DIR` | map `C:\work` to DIR and start there |
| `--env K=V` | override a guest environment variable |
| `--app-id ID` | the windows' app id (default `minwine.<exe name>`, D375, D400) |
| `--status-fd N` | report the terminal NTSTATUS on an inherited pipe (`docs/abi.md`) |

`minwine run` returns when the last process the program started has ended,
with the first process's exit code (D841), so a launcher that exits early
does not end the run.

Programs see the host's graphics cards as a Windows driver installs them
(D845 to D849): each AMD card, and each NVIDIA card under NVIDIA's own
driver, has a display class key in the registry, and the vendor's
`atiadlxx.dll` (AMD Display Library) or `nvapi64.dll` (NVAPI) is in
`System32` only when such a card is present. gdi32's D3DKMT adapter
enumeration and queries list the same cards (D849). AMD cards answer as
Adrenalin 26.11.2 and NVIDIA cards as the host driver's version. Values set under
`HKLM\SOFTWARE\minwine\DisplayDriver\VEN_1002` (or `VEN_10DE`) in the
prefix replace the class key's values of the same name. With an NVIDIA
card under NVIDIA's driver, DXVK reports it as NVIDIA (D856). With an
AMD card, AMD GPU Services finds AMD's D3D12 driver, `amdxc64.dll`, and
creates its D3D12 device without AMD's extensions (D857). On an AMD card,
games that use the FidelityFX API (FSR 3.1 and later) get FSR 4 from AMD's
own provider DLL, as AMD's Windows driver gives it, once the user installs
that DLL with `minwine fsr4 install`, which downloads AMD's 4.1.1 and
checks it against its pinned hashes, or `--from <amdxcffx64.dll>` for a
copy the user has (minwine never ships it). `MINWINE_FSR_UPGRADE=0` turns
it off for a run (D1021, D1022, D1024). Vulkan's Win32
external memory, semaphore and fence handles work over the host driver's
file descriptors, as NT handles in minwine's handle table, so vkd3d-proton
can create shared D3D12 heaps and fences within a process (D938). Under `--steam`,
Microsoft's `mfc140u.dll` comes from the Visual C++ redistributable the
user's Steam downloaded, unpacked into the prefix's System32; minwine
never ships or downloads it (D859). kernel32 has the win.ini profile, atom
table and thread locale functions that DLL imports (D862), and ucrtbase
its CRT imports (D865). minwine's own `imagehlp.dll` reads a PE file's
attribute certificate table (`ImageEnumerateCertificates`,
`ImageGetCertificateHeader`, `ImageGetCertificateData`) with the errors
Windows gave in native runs; the rest of imagehlp is absent (D884). minwine's
own `msi.dll` reads Windows Installer packages through the read-only
database API (`MsiOpenDatabase`, views with Microsoft's SELECT form,
records, summary information): the package and the view's SQL are read
on the host, the SQL parsed by the `sqlparser` crate (D923, D924). It also
installs and removes packages per machine (`MsiInstallProduct`,
`MsiConfigureProduct`, the product queries, and minwine's own
`msiexec.exe` with `/i`, `/x`, `/quiet`, `/qn` and `/l*v`): the standard
actions of the execute sequence run as a script that rolls back on
failure, and the product is registered as native Windows registers it
(D925, D926, D927). The Visual C++ runtime's `vc_runtimeMinimum_x64.msi`
installs with `msiexec /i ... /quiet` (D929); under the System32 overlay an
installer's System32 files go to the prefix, and minwine's own DLLs still
load for their names (D928). There is no installer UI. DLL custom actions
run in the installing process (D930, D931); 32-bit ones, such as that
package's dependency check, wait for WoW64. EXE custom actions run as child
processes (D932). Deferred, rollback and commit custom actions run from the
install script with their `CustomActionData` (D934, D935).
minwine's own `icacls.exe` shows and edits files' ACLs with Windows' texts
and exit codes, over new advapi32 account-name, SID-string and
descriptor-string functions (D951).
A program's own raw `syscall` instructions run ntdll's exports through
Linux Syscall User Dispatch (Linux 5.11), numbered as the PlayStation PC
SDK's packer numbers them, so both SDK installers of God of War Ragnarök
complete under `msiexec /quiet` (D953).
crypt32 verifies signed messages (`CryptVerifyMessageSignature`) and
wintrust keeps the provider data of `WTD_STATEACTION_VERIFY`, with the
timestamp as countersigner, so God of War Ragnarök's signature checks of
the PS PC SDK runtime pass (D954).
wintrust also verifies a file's nested (secondary) signatures under the
strong signature policy, and crypt32 decodes their messages and keys, as
NVIDIA Streamline's check of its plug-ins needs (D1015, D1012).
minwine's own `tbs.dll` gives programs the host's TPM 2.0 through
`/dev/tpmrm0` when this user may open it, and otherwise answers as a PC
without a TPM, which is the normal case; `minwine doctor` reports which
(D955). Its own `ntdsapi.dll` composes service principal names (D956).
Media Foundation's source reader decodes through a pinned FFmpeg on the
host (D1004, D1005), so NieR Replicant's attract movie plays.
With both, God of War Ragnarök's PS PC SDK runtime loads.
crypt32's DPAPI (`CryptProtectData`, `CryptUnprotectData`,
`CryptProtectMemory`) writes and reads blobs in Windows' layout, under a
master key minwine keeps where Windows does, in the user's
`AppData\Roaming\Microsoft\Protect\<SID>` (D959 to D961).
rpcrt4 is a local RPC runtime: `ncalrpc` between minwine processes, carried
on a named pipe per endpoint in C706's connection-oriented PDUs, with
MIDL's interpreted stubs in NDR 2.0 and NDR64, object UUIDs, local
authentication and call attributes, for the PS PC SDK's client and its
helper processes (D963 to D967).
The PS PC SDK's packed helpers load: a TLS callback array placed in the
import table is read as the callbacks are called (D968), export names that
are no names and an entry point outside executable sections are accepted
(D969, D970). ntdll has `MD5Init`, `MD5Update` and `MD5Final` (D971),
`__chkstk`, `memcmp` and `memset` (D972) and a version resource with the
reported build (D973). `NtMapViewOfSection` accepts
`MEM_DIFFERENT_IMAGE_BASE_OK` (D974), and a raw `syscall` returns with RCX,
R11 and the flags as `SYSRET` leaves them (D975); one issued with the trap
flag single-steps as one instruction, and a guest's single stepping never
traps in host code (D982). `\KnownDlls` holds image sections of
minwine's own System32 DLLs and the `KnownDllPath` link, as on Windows, and
ntdll has `_snwprintf_s` (D984) and builds process parameter blocks with
`RtlCreateProcessParametersEx`, which the packed runtime looks up among
ntdll's exports and calls after mapping `\KnownDlls\ntdll.dll` (D986).
`PsPcSdkAppMgr.exe` then stops at ntdll's `wcsncat`, which minwine lacks.
The
Steam bridge carries Steam Cloud (ISteamRemoteStorage), lobbies, the
server browser and the old peer-to-peer networking interface, which
Clair Obscur: Expedition 33 asks for at start (D915).
`GetFileVersionInfo*` searches for a bare file name as LoadLibrary does,
and minwine's `msvcp140_2.dll` carries the Visual C++ runtime's version,
so a launcher's runtime check by bare name passes (D902). ucrtbase has the
`/J` startup's `__initialize_lconv_for_unsigned_char` (D903). msvcp140 has the
wide streams, `exception_ptr`, the istream extractors and the locale
building Clair Obscur imports (D906), and the Concurrency task runtime's
thread-pool chores, the `ymath.h` helpers and the rest of the game's
msvcp140 list (D911), and its other missing Win32
imports exist: CryptoAPI and certificate stores (D904), certificate
chains, their base and SSL policies and ncrypt.dll for its msquic.dll
(D910), user32, gdi32,
dwmapi and imm32 calls (D905), and kernel32, ole32, shell32, ws2_32,
vcruntime140, setupapi and iphlpapi calls (D907), ws2_32's `WSARecv` and
`WSASend`, overlapped ones included, for its msquic.dll (D914), and
ucrtbase's own C++
exception functions, name undecorator, `nexttoward` and `tmpfile` with
vcruntime140's telemetry hooks (D913), and thread impersonation tokens
with `AccessCheck` and `GetFileSecurityW` for its dbghelp's folder check,
processor counts, `PathMatchSpecA`, network compartments and setupapi's
device id lists (D909); its OpenGL `wgl*`
imports stay absent until Mesa's opengl32 is installed (D546).
`SetDllDirectory` adds its directory to the DLL search after the
application directory, for `LoadLibrary`, delay loads and the imports of
DLLs loaded later, so a plugin's delay-loaded DLL is found there (D908).
Programs see the host's HID devices as Windows does: every `/dev/hidraw*`
node the user can open is listed by setupapi as HID interfaces and
HIDClass devices, opened by its device path, read and written report by
report, and described by hid.dll's `HidD_` and `HidP_` functions over
its report descriptor, so a game that drives a DualSense through HID (Clair
Obscur's Sony library) finds it (D940 to D942). While a program holds a
pad's HID collection open for reading, XInput reports that pad
disconnected, so the game does not see it twice; DirectInput is
unchanged (D943). A node without read permission is not listed.

The initial directory is the executable's real directory. Built DLLs missing
from the prefix are copied in; existing ones are kept, so use `--system32`
for development builds. `minwine desktop-entry app.exe` prints a `.desktop`
file for a program; nothing is installed for you.

## Layout

```text
crates/        host workspace (Rust, Linux)
guest-dlls/    our Windows DLLs: a separate no_std workspace built for x86_64-pc-windows-gnu
xtask/         automation: builds, checks, API coverage, Wine oracle, benchmarks, native evidence
fuzz/          cargo-fuzz targets (separate workspace, pinned nightly)
api/           reference API lists (generated), scope, status, STATUS.md
tests/         guest programs, conformance cases, corpus, benchmarks, targets
docs/          plan, decisions, ABI, status, evidence
```

### How a call travels

A Windows program and minwine's guest DLLs run as ordinary x86-64 code in
one Linux process. The guest side never calls Linux; it reaches the host
through one entry point, the **gate**, whose address sits on a fixed
read-only page (`0x7FFD_0000`).

```text
 GUEST: PE code, Windows ABI                    HOST: Rust, Linux ABI
 ───────────────────────────                    ─────────────────────────────────────────────

 program.exe
     │
     ▼
 kernel32 ─▶ kernelbase ─▶ ntdll
 user32, gdi32, combase, xaudio2_9, …
     │  stays in the guest: Rtl*, the heap,
     │  QPC (TSC), uncontended local events
     │  and semaphores (D421)
     ▼
 Nt* stub builds a RawCall ─────── gate ──────▶ sys::gate  (asm: host stack, saved registers)
                                                    │
                                                    ▼
                                                runtime::dispatch  (copies the RawCall once)
                                                    │
                         ┌──────────────────────────┴──────────────────────────┐
                         ▼                                                     ▼
                  Broker calls                                           Local calls
          gateway ─▶ nt-abi (decode, copy-in)                memory and write watches (vm),
                 ─▶ nt-layer: handles, objects,              threads, modules (loader),
                    sync engine, files, pipes,               window and platform services
                    registry, processes                      ─▶ SDL3: Wayland, PipeWire,
                 ─▶ nt-abi (copy-out)                           gamepads
                         │                                                     │
                         └──────────────────────────┬──────────────────────────┘
                                                    ▼
 window procs, DllMain, APCs  ◀── callbacks ─── sys: the only host crate with unsafe code
 run back in guest code                         io_uring reactor, futexes, memfds,
                                                userfaultfd, mmap, clone3, signals
                                                    │
                                                    ▼
                                                Linux kernel
```

- **Guest DLLs** (`guest-dlls/`) implement the Win32 API over ntdll's `Nt*`
  calls. Raw guest pointers are touched only in each DLL's `ptr.rs`.
- **Shared pure logic** used on both sides is in `no_std` crates the guest
  DLLs link and the host tests: `nt-types` (NTSTATUS, `RawCall`, the syscall
  table, structure layouts), `rtl`, `crt`, `pe-core`, `cng`, `com`,
  `controls`, `keyboard`, `manifest`, `shell`, `wasapi`, `winmm`, `xaudio2`,
  `heap-core`.
- **The call path on the host:** `sys::gate` switches to the thread's host
  stack and calls `runtime`'s dispatcher. `Broker` calls (most NT calls) go
  through `gateway` to `nt-abi`, which decodes the arguments into an owned
  request, and `nt-layer`, which runs it under the NT-layer lock and replies;
  `nt-abi` writes the outputs back into guest memory. `Local` calls are the
  ones that change the address space or threads, or need a host service:
  the runtime handles them itself (`vm`, threads, `loader`, the window,
  platform and audio services). `guest-mem` checks every guest pointer, so a
  bad one is an error status, never a host crash.
- **Host services:** `registry` (hive files and journal), `gdi` and `text`
  (drawing and fonts), `display` (DPI, monitors), `platform` (host
  capabilities, `doctor`), and the runtime's io_uring reactor, timers, window
  service and audio service.
- **`sys`** is the only host crate allowed `unsafe` code: system calls,
  io_uring, futexes, memory mapping, userfaultfd, the gate's assembly, SDL3.
- **`cli`** is the `minwine` command.

Where each kind of new code goes, and the invariants it must keep, are in
[`CLAUDE.md`](CLAUDE.md).
