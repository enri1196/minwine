# D953. Raw `syscall` instructions reach ntdll through Syscall User Dispatch

- **Status:** active
- **Recorded:** 2026-12-17
- **Milestone:** M11
- **Amended by:** D975, D977, D982, D990, D1011, D1029
- **Superseded by:** —

A raw `syscall` instruction in guest code runs the ntdll export its number names. Each guest thread turns on Linux's Syscall User Dispatch (`prctl(PR_SET_SYSCALL_USER_DISPATCH)`, Linux 5.11) with no selector byte and with the host range above the guest range as the allowed region. A `syscall` at an address in the guest range then raises `SIGSYS`. The handler in `crates/sys` sends the thread to ntdll's private export `minwine_raw_syscall`, which calls the `Zw*` export the number names. Number `n` is the `n`-th `Zw*` export of minwine's ntdll in address order, which is how the packer observed below numbers its calls. A number that names no export answers `STATUS_INVALID_SYSTEM_SERVICE` (0xC000001C), and ntdll logs it once through `MinwineLog`.

**Context.** The PlayStation PC SDK runtime installer (God of War Ragnarök, D800, D952) runs the SDK's packed `runtime.dll`, whose deferred custom action `CreateAntiTamperCatcache` makes its system calls with its own `syscall` stubs. Before this entry those instructions reached Linux under Linux's numbers: number 0x52 ran `rename` and returned `-ENOENT`, and the packer aborted with 0xE0670103, rolling back the install (error 1603).

**How the packer picks its numbers (observed under minwine, not on Windows).** A gdb trace of `runtime.dll` under minwine, filed in `docs/m11-evidence/raw-syscall/runtime-dll-trace.txt`, shows three calls before the abort: 0x14 with `NtCreateFile`'s arguments (`\??\C:\ProgramData\Packer`), 0x3F with `NtOpenFile`'s and 0x52 with `NtQueryDirectoryFile`'s. Sorted by address, minwine's ntdll's `Zw*` exports put `ZwCreateFile` at 0x14, `ZwOpenFile` at 0x3F and `ZwQueryDirectoryFile` at 0x52, and `ZwClose` at 0x0E, which the packer uses later. The same rule reproduces Windows' own numbers on Windows, where the `Zw*` stubs lie in service-number order (the method SysWhispers2 popularised). This rule is inferred from these four matches; Sony's code was not read. The packer's stub takes the number from its twelfth argument slot. That slot's upper half holds a module base, and the stub reads only its low 32 bits. The packer does not read Windows build tables or the bytes of ntdll's stubs.

**Mechanism.**
- *No selector byte.* The guest range is `[0x1_0000, 0x4000_0000_0000)` (D26), and the host binary, libc, the vDSO and the signal trampoline all lie above it. Dispatch therefore allows the region `[0x4000_0000_0000, 1 << 57)` and needs no selector, so the gate (`gate_entry`) and every host path stay as they were: no store on each crossing and no window where a host `syscall` could trap. Host system calls on a dispatching thread take the kernel's slower system call path instead. The cost is measured below.
- *The handler writes no guest memory.* The kernel has already put the number back in RAX. The handler sets RCX to the resume address and R11 to RFLAGS, as the CPU's `syscall` leaves them, and sets RIP to the ntdll entry. A bad guest stack pointer is therefore ntdll's fault to take, as a guest exception, and never a host crash (tested in `crates/sys`). A `SIGSYS` that is not a dispatch, or one that arrives while the thread is in host code or has no entry, terminates the process with `STATUS_INVALID_SYSTEM_SERVICE` (`fatal`).
- *ntdll's entry* (`guest-dlls/ntdll/src/rawsys.rs`) pushes the resume address as a return address, so the unwinder sees a call from the packer's stub. It keeps an RBP frame with unwind data, looks the number up in a table built at the first raw call from ntdll's own export directory (`rtl::rawsys::zw_order`; forwarders skipped; at most 1024 entries), copies stack arguments 5 to 16, and calls the export with R10 as the first argument. It returns RAX to the instruction after the `syscall`. RCX and R11 are clobbered, as Windows' `syscall` clobbers them.
- *Threads.* `Runtime::arm_faults` turns dispatch on for every guest thread, the main thread and created threads, and the returned guard turns it off when the thread leaves guest code. `MINWINE_RAW_SYSCALLS=0` (or `off`) turns it off for the process: a diagnostic switch, and the baseline of the measurement below.

**Host requirement.** Syscall User Dispatch is in Linux 5.11 and later. `minwine doctor` reports it as `syscall.user_dispatch`, an optional kernel ABI check that no profile requires. Without it, raw `syscall` instructions go to Linux as before this entry, and the runtime logs once why.

**What came with it: `\SystemRoot` and the system catalog folder.** Once its calls were dispatched, the packer opened `\SYSTEMROOT\system32\CatRoot\{F750E6C3-38EE-11D1-85E5-00C04FC295EE}` and aborted on `STATUS_OBJECT_PATH_NOT_FOUND`. Two changes followed:
- The NT namespace resolves `\SystemRoot` to `\??\C:\Windows`. On Windows `\SystemRoot` is a symbolic link in the object root to the Windows directory. That is documented Windows behaviour, not observed in a native run for this entry.
- Every prefix now has the folder `C:\Windows\System32\CatRoot\{F750E6C3-38EE-11D1-85E5-00C04FC295EE}`, the system catalog folder that every Windows installation has. It is empty here. The packer lists `*.cat` files there and gets `STATUS_NO_SUCH_FILE`, writes its 48-byte `C:\ProgramData\Packer\catcache3.bin`, and exits 0 (trace in the evidence file).

With both, the two SDK MSIs install under `msiexec /quiet` in a fresh prefix, `CreateAntiTamperCatcache` returns 0, and `PsPcSdk.dll` is in place.

**Measurement.** Interleaved `cargo xtask bench --engines minwine --samples 25` runs with the same build, dispatch on and with `MINWINE_RAW_SYSCALLS=0` (on, off, on, off), on 2026-12-17. The medians are in ns per operation (startup in ms), with the change of the mean of the two "on" medians against the two "off" medians:

| workload | on | off | on | off | change |
|---|---:|---:|---:|---:|---:|
| startup-entry (entry ms) | 6.34 | 6.33 | 6.34 | 6.30 | +0.4% |
| nt-query | 158.15 | 159.42 | 158.66 | 158.31 | -0.3% |
| file-read-4k | 220.31 | 218.27 | 219.53 | 216.87 | +1.1% |
| file-open-close | 1362.72 | 1364.49 | 1365.93 | 1352.79 | +0.4% |
| event-ping-pong | 120.77 | 120.38 | 120.44 | 121.88 | -0.4% |
| wait-signalled | 4.24 | 4.26 | 4.26 | 4.26 | -0.2% |
| critical-section-contention | 36.99 | 38.49 | 36.72 | 39.18 | -5.1% |

Every change is within the noise of these workloads. critical-section-contention moves by ±10% with layout alone (D324). The gate is unchanged, and the slower kernel path for host system calls does not show.

**Ruled out.**
- *A selector byte flipped by the gate.* Every crossing would pay two stores, and a host system call made before the flip back would trap. The address split already separates guest code from host code.
- *Dispatching in the signal handler,* that is, calling the NT layer from `SIGSYS` context. The handler would have to decode Windows arguments from a guest stack it must not trust, and it would run inside a signal frame. Resuming in ntdll keeps one path for every NT call.
- *Windows' service numbers* (a table per Windows build, as Wine keeps). The observed packer derives its numbers from the ntdll it is given, so a Windows table would break it. Programs with hard-coded Windows numbers are not handled. Any such program is recorded when one appears.
- *Prologue parsers* (reading `mov r10, rcx; mov eax, imm32` from a `Zw*` export, "Hell's Gate"). minwine's `Nt*`/`Zw*` exports are Rust functions without that prologue. Such programs are not handled.
- *Sorting `Nt*` exports instead* (FreshyCalls): minwine's ntdll has `NtAlertThread`, `NtTestAlert` and `NtGetTickCount` without a `Zw` alias, so that order differs from the `Zw` order. Adding the aliases (Windows has `ZwAlertThread` and `ZwTestAlert`) is left for a program that needs it.
