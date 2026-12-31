# D827. Direct Vulkan calls, cached file reads into guest memory and a per-thread CPU account, measured against Proton (amends D99, D312, D754, D761, D822)

- **Status:** active
- **Recorded:** 2026-12-11
- **Milestone:** M11
- **Amended by:** D829, D830, D1169, D1465, D1646
- **Superseded by:** —

**Decision.** God of War (2018) ran at 60 % of Proton's frame rate on a
CPU-bound menu (1280x720, no frame cap). The busiest DXVK thread spent
most of its time in the gate: each Vulkan command cost about 88 ns under
minwine against 11 ns under Proton. The thunks of a queue's or a command
buffer's commands now call the host driver's function directly, without
the gate, when the host has published it. Synchronous file reads go
straight into the guest's buffer for what the page cache holds. The
targets runner accounts CPU time per thread over its frame window, and
the bench gains Vulkan, file and wait workloads that run under Proton
too.

## The measurement (observed)

- `cargo xtask targets run god-of-war-2018` with a case under
  `target/perf-work/cases/`: headless sway at 1280x720, a read-only copy
  of the user's Proton `Saved Games/God of War` (D826), the private sink,
  `DXVK_CONFIG=dxgi.syncInterval=0;dxgi.maxFrameRate=0`, MangoHud's
  FPS-only configuration on both engines (D819), 45 s at the menu, one
  engine at a time.
- New: while MangoHud logs, the runner samples every thread of the run's
  processes (`/proc/<pid>/task/<tid>/schedstat` and `stat`) at the
  window's start and end. `runs/<run>/threads.tsv` lists each thread's CPU
  time, user and system time, time per frame and cores, then sums by
  thread name and by process. `frametimes.tsv` gains `cpu_ms_per_frame`,
  `engine_cores` and `top_thread_ms` (D822's 16-column files still
  read).
- For those names, minwine gives the host thread the name a guest thread
  sets with `SetThreadDescription` (`NtSetInformationThread`,
  `ThreadNameInformation`), cut to Linux's 15 bytes. Names the game sets
  another way (the debugger exception) are not mapped yet.

Before this decision:

| | Proton | minwine |
|---|---:|---:|
| mean fps | 523.1 | 313.8 |
| 1 % / 0.1 % low fps | 393.0 / 318.3 | 258.6 / 225.0 |
| engine CPU per frame | 16.57 ms | 20.19 ms |
| dxvk-cs per frame | 1.90 ms (0.99 cores) | 3.21 ms (1.00 cores) |

`dxvk-cs` was saturated on both. Under minwine it spent 1.3 ms more per
frame.

## Direct Vulkan calls

- The command table (`vk-gen`) decides the set. A command qualifies if it
  takes a queue or a command buffer first, the gate forwards it
  unchanged, it has no `pAllocator`, and it does not belong to a
  window-system extension. "Forwarded unchanged" means minwine does not
  serve it (`Intercept`) and it is not a hidden or minwine-served
  extension. Window-system extensions are swapchain, surface, display,
  present, low latency and HDR metadata. A device's own commands keep the
  gate, so an unknown device still answers D761's failure value.
- After `vkCreateDevice`, the host publishes the device's functions for
  that set into a directory (`nt_types::vulkan::FastDevices`, 4 slots).
  The directory is keyed by the device's dispatch key: the first word of
  every dispatchable object, which the Vulkan loader-driver interface
  reserves for the loader's dispatch table pointer. The directory's
  address comes from `MinwineVulkan` with command `FAST_DEVICES`. Before
  `vkDestroyDevice` and `vkDestroyInstance`, the key is withdrawn (D761's
  forget-first order). Tables stay allocated, so a thread that read a key
  just before a withdrawal still reads mapped memory.
- A generated thunk reads its handle's first word and finds the key in
  the directory. It then makes a System V call of the host function with
  the command's own parameter types from Win64 code. The compiler saves
  RDI, RSI and XMM6 to XMM15. A handle the directory does not know takes
  the gate as before. A garbage queue or command buffer faults in guest
  code when its first word is read, as it would in Windows' loader. That
  is inferred: no native run of a bad handle.
- The driver runs on the guest thread's stack. Windows runs an ICD on the
  application's thread (inferred from the ICD model, not observed). Guest
  stacks are committed except their guard page.
- While the driver runs, `TebBlock::vulkan_call` (0x1908) holds the
  command's index plus 1.
  - Park (D72): the park handler then marks `TebBlock::vulkan_park`
    (0x1910) instead of parking inside the driver, which may hold its own
    locks. The thunk clears `vulkan_call` and reads `vulkan_park` with
    plain accesses, then makes a gate call (`NtYieldExecution`), which
    parks on its way out.
  - Faults (D761): the fault handler names the command from the TEB.
- Plain accesses, not `xchg`: a locked instruction after the driver's
  call waits for RADV's write-combined command-stream stores to drain. An
  `xchg` version measured 150 ns per `vkCmdDispatch`.

| ns per call (median, 10 samples) | before | after | Proton |
|---|---:|---:|---:|
| vkCmdSetViewport | 88.2 | 7.6 | 10.9 |
| vkCmdBindDescriptorSets | 87.2 | 7.1 | 10.5 |
| vkCmdDispatch | 224.8 | 14.8 | 17.3 |

On the menu, minwine went from 313.8 to 465.6 fps. Its 1 % / 0.1 % lows
went from 258.6 / 225.0 to 353.2 / 301.6 fps, and `dxvk-cs` from 3.21 to
1.99 ms per frame (0.92 cores, no longer saturated). Engine CPU went from
20.19 to 18.48 ms per frame. Proton, in the same session: 523–525 fps.

## Cached file reads into guest memory (amends D312)

- D312's synchronous fast transfer read every request into a host
  buffer, then copied it to the guest. That meant zero-filling the
  buffer, and a fresh allocation above the 64 KiB a thread keeps (an
  `mmap` and its page faults for 1 MiB).
- `GuestAccess::read_fd_cached` now calls `preadv2(RWF_NOWAIT)` straight
  into guest memory, under the guest-ownership lease, as a guarded write
  holds it. `RWF_NOWAIT` returns rather than wait for a disk, so the
  lease never covers a disk wait. The kernel's user copy turns a bad page
  into `EFAULT`, not a signal.
- Whatever is not cached is staged from where the direct part stopped. A
  fault or an error stages the whole read from its start, so its status
  and side effects are exactly D312's. A file system without
  `RWF_NOWAIT` reads (tmpfs) always stages.

| ns per op (median) | before | after | Proton |
|---|---:|---:|---:|
| file-read-1m | 35659 | 13906 | 15989 |
| file-read-4k | 244 | 232 | 203 |

What is left at 4 KiB is the gate and three uncontended mutex pairs
(the NT layer's twice, the file's serialization). Each locked
instruction waits for the read's stores.

## Guest CRT

- `strlen` and `memcmp` (guest-common's intrinsics, which ucrtbase,
  msvcrt and every guest DLL use) take 16 bytes at a step with SSE2.
  `strlen` loads aligned blocks from the one holding the first byte, so
  it never reads a page the string does not touch. `memcmp` loads only
  inside both ranges and keeps its result, the difference of the first
  differing bytes as unsigned char. The byte loop of `strlen` was 13 % of
  God of War's main thread (observed). That thread spin-waits for its job
  workers, so the menu's frame rate did not move. New case
  `crt_string_page_edges`.
- `exp` and `expf` to nearest have a fixed-point path (`crt::math::
  exp_fast`). Q116 integers, a degree-27 Taylor polynomial, and an error
  below 2^-105 relative. It answers only when the value is more than
  2^-100 of itself from a rounding boundary. Everything else, and every
  other rounding mode, takes D127's series. Where the path answers, the
  bits and flags are the series' (tests compare both, and force the
  fallback with a wider window). The series path's divisions
  (`__udivti3`) and `exp_wide` were the largest part of ucrtbase's share
  of the game's threads (observed: 7.7 % of the job workers' guest
  samples). In gameplay (below), the path took minwine from 262 to
  287.5 fps mean and its engine CPU from 29.2 to 27.8 ms per frame (two
  runs after a warm one).

## The bench (amends D99)

- Workloads `vk-set-viewport`, `vk-bind-descriptor-sets`, `vk-dispatch`
  (`bench_vk.h`: a compute device, one command buffer re-recorded every
  1000 commands), `file-read-4k`, `file-read-1m`, `file-open-close` and
  `wait-signalled`.
- Under Wine and Proton, the `vk-*` workloads get a headless sway the run
  owns, by its socket's absolute path. winevulkan does not create a
  device without a display driver (observed: the workload hangs).
- minwine's runs set `MESA_VK_IGNORE_CONFORMANCE_WARNING=1`. RADV's
  notice for a GPU it does not count as conformant is the host driver's
  stderr, not the workload's.

## Load times and gameplay (observed)

- Route: 1920x1080, the profile copy above (it holds a save, so the menu
  shows CONTINUE). Marks: the logos lit, CONTINUE shown (`wait-like` on
  a fixture taken from a minwine run), a click on CONTINUE (twice, 0.7 s
  apart: under Proton the first click only moves the pointer into the
  window, observed), the load's black screen, and the scene lit. Then
  45 s of gameplay frames, standing. One warm run, then five measured
  runs per engine, one engine at a time. Marks are polled every 200 ms.
- The case and its fixture are not committed: the save is the user's.

| 5 runs each | Proton | minwine |
|---|---:|---:|
| launch to logos | 3.0–3.2 s | 2.0–2.2 s |
| launch to the menu | 30.23–30.24 s | 29.23–29.24 s |
| CONTINUE to gameplay | 8.83–9.03 s (8.95 mean) | 8.02–8.23 s (8.19 mean) |
| gameplay mean fps | 320–332 | 259–263 |
| gameplay 1 % low | 3.69–3.91 ms | 4.72–4.75 ms |
| engine CPU per frame | 26.4 ms (8.66 cores) | 29.2 ms (7.63 cores) |

The intro before the menu is timed by the game, so the menu difference
is the launch's second. The load from the save is 0.76 s (8.5 %) shorter
under minwine. In gameplay the frame rate is 0.80x Proton's before the
`exp` path and 0.87x after it (287.5 fps, 1 % low 4.45 ms). There the
game's six job workers take 2.94 ms per frame each under minwine against
2.41 ms under Proton, and its main thread spin-waits for them at a full
core (before the `exp` path). `dxvk-cs` is not saturated under minwine
(0.84 cores, Proton 0.99).
