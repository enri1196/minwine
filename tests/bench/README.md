# Common benchmark workloads (M8a/M8b, D91, D99, D101, D180)

These are the Windows workloads every engine runs, byte-identical: minwine,
Wine and Proton. They are not the application target set (plan §5.2, D99).

```sh
cargo xtask bench --check       # manifest validation, no guest toolchain needed
cargo xtask bench --smoke       # every ready workload but gl-* once under minwine (CI)
cargo xtask bench-engines       # download and verify the pinned GE-Proton (once)
cargo xtask bench               # minwine, Wine and Proton, 5 warmups + 30 samples
cargo xtask bench --engines minwine,wine --samples 10 nt-query qpc   # a subset
cargo xtask bench-publish       # commit HEAD's newest clean run to bench-results
```

`bench` builds the release CLI, release guest DLLs and the guest programs
itself, so `target/guest/system32` holds release DLLs afterwards.

- **Proton** is the pinned GE-Proton from `engines.txt`, unpacked by
  `bench-engines` into `target/bench/engines/`. It runs through
  `proton runinprefix`, without Steam or its `steam.exe` bridge (D101).
  `--proton` (or `$PROTON`) picks another `proton` script, reported as
  unpinned unless it is the pinned one.
- **Wine** is the installed `wine` on PATH (D102): the CachyOS znver4 build.
  It is not pinned. `--wine` (or `$WINE`) picks another `wine`. The run
  records the owning pacman package (name, version, repository,
  architecture) and the hashes of its main files in `metadata.txt`, and the
  report labels it a znver4 build.

Both get a run-owned prefix and a warm persistent `wineserver`.

## Manifest schema 2

Five whitespace-separated columns, with blank lines and `#` comments allowed:

```text
id state timing exe operations
```

- `id`: unique lower-case ASCII letters, digits and single internal hyphens.
- `state`: `ready`, `pending` or `deferred`.
- `timing`: `guest` (the program times its own batch) or `host` (the runner
  times the launch); `-` unless ready.
- `exe`: a base `.exe` filename for `ready`; `-` otherwise.
- `operations`: the batch size for `guest`, `1` for `host`, `0` otherwise.
  Zero is a placeholder for **no result**, never a zero timing.

`printf` became ready in M8b Task 20 (D180). Before changing a ready workload,
version its id or protocol so comparisons stay like-for-like.

## Result protocol 1

A `guest` workload exits 0 and writes exactly one ASCII line:

```text
MWBENCH 1 nt-query operations=100000 ticks=N frequency=F checksum=100000
```

The checksum counts operations whose result the program checked and must
equal the operation count. Ticks and frequency come from the engine's
`QueryPerformanceCounter`. A `host` workload writes exactly
`MWBENCH 1 <id> entry` at its entry point. Unsupported imports, a guest
failure or any other output fail the run instead of producing a timing.
Imports must be standard Windows exports, never `Minwine*`: ntdll, kernel32
and kernelbase, plus the CRT for `printf`, advapi32 for the `registry-*`
workloads, user32 for the four window-message workloads (D547), `peek-message-empty` and
`gdi-window-present` (D1031), and gdi32 for the `gdi-*` workloads (D741). The `math-*` workloads load `ucrtbase.dll` at run
time (D829). The `vk-*` workloads load
`vulkan-1.dll` at run time and need a host Vulkan driver (D827). The `gl-*`
workloads import user32 and gdi32 and load `opengl32.dll` at run time.

**The `gl-*` workloads** draw in a shown window at swap interval 0. They need
sway, a Vulkan driver, and `cargo xtask mesa-stage` for minwine. The run gives
every engine, minwine too, its own headless sway of 1920x1080 on the graphics
card, never the user's desktop, and `metadata.txt` gets a `renderer` line with the
GL_RENDERER of each engine. Read it before comparing: minwine draws with Mesa's
Zink, and Wine with the host's OpenGL on the compositor's card. On a host with two
cards, name the one to use: `WLR_RENDER_DRM_DEVICE=/dev/dri/renderD128`.

| workload | what one operation is |
|---|---|
| `startup-entry` | a launch: `entry-ms` to the entry point's first output, `lifetime-ms` to exit |
| `nt-query` | `NtQueryInformationProcess(ProcessBasicInformation)`, checked |
| `file-open-read-close` | open, read and close a 4096-byte fixture, contents checked |
| `heap-alloc-free` | one `HeapAlloc`/`HeapFree` pair, batches of 64 over six sizes |
| `critical-section` | uncontended enter/leave around a counter |
| `critical-section-contention` | one acquisition among four contending threads |
| `srw-contention` | one exclusive SRW acquisition among four threads |
| `event-ping-pong` | one round trip between two threads through two events |
| `qpc` | one `QueryPerformanceCounter`, checked monotonic |
| `seh-throw-catch` | `RaiseException` caught by `__except` one frame up |
| `printf` | one `fprintf` record to a binary file, return value and final bytes checked |
| `pipe-ping-pong` | one 64-byte message round trip between two threads through a message-type named pipe (M9 Task 15 fix, D285) |
| `pipe-stream` | one 4,096-byte chunk through a byte-type named pipe with 65,536-byte quotas, every byte checked (D285) |
| `file-read-write` | one 64-byte `WriteFile` and one 64-byte `ReadFile` at an explicit offset of an open synchronous handle, every byte checked (M9 Task 15 step 3) |
| `registry-query` | `RegOpenKeyExW` of a key under `HKCU\Software`, `RegQueryValueExW` of a `REG_DWORD` (checked), `RegCloseKey` (M9 Task 19) |
| `registry-set` | one `RegSetValueExW` of a changing `REG_DWORD` on an open key; the last value read back (M9 Task 19) |
| `registry-enum` | one `RegEnumKeyExW` of a key with 64 subkeys, the name's length checked (M9 Task 19) |
| `registry-hkcr` | a COM class lookup: `RegOpenKeyExW(HKEY_CLASSES_ROOT, <class>\CLSID)` found in the machine half only, its default value checked, `RegCloseKey` (M9 Task 19) |
| `wait-multiple` | one `SetEvent` of one of eight auto-reset events and a zero-timeout `WaitForMultipleObjects` returning its index, one thread |
| `iocp-read` | one overlapped 4,096-byte `ReadFile` of a file bound to a completion port and the `GetQueuedCompletionStatus` that returns it, bytes checked |
| `threadpool-work` | one `SubmitThreadpoolWork` run by the pool; the batch ends with `WaitForThreadpoolWorkCallbacks`, the count checked |
| `sleep-1ms` | one `Sleep(1)`, the clock checked to advance: the frame limiter's granularity, closer to 1 ms is better |
| `virtual-alloc-free` | one 64 KiB `VirtualAlloc` (reserve and commit), a write to its first and last byte, `VirtualFree(MEM_RELEASE)` |
| `directory-list` | one `FindFirstFileW`/`FindNextFileW`/`FindClose` pass over 2,000 files, the count checked |
| `load-library-loaded` | `LoadLibraryW` of a DLL already held, `GetProcAddress` of one of eight exports, `FreeLibrary` |
| `heap-contention` | one `HeapAlloc`/`HeapFree` pair of `heap-alloc-free`'s pattern, run by four threads at once on the process heap; ns per operation of the whole batch; `HeapValidate` of the process heap after the threads exit (D393) |
| `post-message` | one `PostMessageW` to the program's own message-only window and the `GetMessageW`/`DispatchMessageW` that delivers it, posted 64 at a time then drained; the window procedure checks the sequence number |
| `send-message-thread` | one `SendMessageW` round trip to a message-only window another thread owns, waiting in `GetMessageW`; sequence and answer checked |
| `send-message-process` | one `SendMessageW` round trip from a child process to the parent's message-only window (D538 to D541, D543, D544); sequence and answer checked |
| `copydata-process` | one `WM_COPYDATA` of 64 bytes from a child process to the parent's message-only window; every byte and the answer checked |
| `peek-message-empty` | one `PeekMessageW(PM_REMOVE)` that finds the queue empty, on the thread of a shown top-level window, as a game's message loop polls between frames; a message the compositor sends meanwhile is dispatched and not counted. Without a display (the CI smoke; Wine and Proton under `bench`) the thread owns a message-only window instead, so only a run with a display times the window bridge's per-retrieval work |
| `create-process` | `CreateProcessW` of the program's own exe, which exits at once with code 42, `WaitForSingleObject`, `GetExitCodeProcess` (checked), `CloseHandle` of both handles |
| `named-object-open` | `OpenEventW` or `OpenMutexW` (alternately), by name, of an object a child process created, and `CloseHandle` |
| `named-object-open-local` | `named-object-open`'s batch on objects the program created itself |
| `event-ping-pong-process` | `event-ping-pong`'s round trip between two processes: the program and its own exe as the responder, through two unnamed auto-reset events whose inheritable handles the responder inherits; the responder's exit code is its count (M9 Task 44, row 22) |
| `event-ping-pong-named` | `event-ping-pong`'s round trip between two threads of one process through two named auto-reset events, which minwine keeps in the prefix's shared region (D537) rather than the process's engine (M9 Task 44, row 22) |
| `iocp-pipes` | one 512-byte chunk delivered through one of 16 byte-type named pipes whose overlapped server ends are bound to one completion port; two threads wait in `GetQueuedCompletionStatus`, check every byte, issue the pipe's next read (which pends, the pipe being empty) and then write its next chunk, so 16 reads are always in flight and every one completes on the engine's asynchronous path (M9 Task 44, row 3) |
| `gdi-bitblt` | one `BitBlt` (SRCCOPY) of a whole 640x480 32 bpp DIB section onto another, both in memory DCs; one source pixel changed before and the destination's checked with `GetPixel` after (M9 Task 46, D741) |
| `gdi-stretchdib-8bpp` | one `StretchDIBits` (SRCCOPY) of a whole 320x200 8 bpp DIB with a 256-colour table onto a 640x400 32 bpp DIB section in a memory DC, the return value checked; one source pixel changed before and its doubled pixel checked with `GetPixel` after (M9 Task 46, D741) |
| `gdi-window-present` | one `BitBlt` SRCCOPY of a whole 1280x800 32 bpp DIB section to a shown top-level window's DC, a `GetPixel` check of the pixel changed before it, and the `PeekMessageW` drain that ends the redraw and asks for the present (D1031). The present runs on the window system's thread: pin the run to two CPUs (`taskset -c 2,3 cargo xtask bench ...`) to see its cost in the batch time. Without a display (the CI smoke; Wine and Proton under `bench`) the copy goes to a memory DC instead, so only a run with a display times presentation |
| `wait-signalled` | one `WaitForSingleObject(INFINITE)` on a manual-reset event already signalled, `WAIT_OBJECT_0` checked (D827) |
| `file-read-4k` | one synchronous 4,096-byte `ReadFile` at offset 0 (an `OVERLAPPED` offset) of a cached file the program wrote; count and three bytes checked (D827) |
| `file-read-1m` | `file-read-4k` with a 1 MiB file and read (D827) |
| `file-open-close` | `CreateFileA` of an existing file for reading, then `CloseHandle` (D827) |
| `vk-set-viewport` | one `vkCmdSetViewport` recorded into a primary command buffer through vulkan-1.dll; the buffer is ended (checked), reset and begun again every 1,000 commands (D827) |
| `vk-bind-descriptor-sets` | `vk-set-viewport`'s loop with one `vkCmdBindDescriptorSets` of one storage-buffer set for a compute pipeline (D827) |
| `vk-dispatch` | `vk-set-viewport`'s loop with one `vkCmdDispatch(1, 1, 1)` of that bound compute pipeline (D827) |
| `vk-draws` | `vk-set-viewport`'s loop with one draw: `vkCmdSetViewport`, `vkCmdSetScissor`, `vkCmdBindDescriptorSets`, `vkCmdPushConstants` (64 bytes) and `vkCmdDraw` of three vertices, in dynamic rendering without attachments (D1169) |
| `vk-set-viewport-x86`, `vk-bind-descriptor-sets-x86`, `vk-dispatch-x86`, `vk-draws-x86` | the four above as 32-bit programs (D1169) |
| `vk-reset-fences` | one `vkResetFences` of one unsignalled fence, result checked: a device command that does not block |
| `vk-create-destroy-buffer-view` | one `vkCreateBufferView` (R32_UINT, whole buffer; result and handle checked) and its `vkDestroyBufferView`, both with a NULL `pAllocator` |
| `vk-write-resource-descriptors` | one `vkWriteResourceDescriptorsEXT` of a storage-buffer descriptor into host memory (Vulkan 1.4, `VK_EXT_descriptor_heap`), result checked; fails as `unsupported` on a driver without the extension |
| `gl-draws` | one `glDrawElements` of two triangles after a change of program, vertex array, texture and two uniforms (every eighth of blending too); 4,800 a frame in a 640x480 window, every cell of the last frame read back and checked |
| `gl-frame` | one frame of 1,200 objects of 512 triangles in a 1920x1080 half-float picture with a depth buffer, two textures and twelve lights, a filter pass of 25 samples to the window, and the swap; the last frame read back and checked |
| `math-powf` | one `powf` call of the engine's own `ucrtbase.dll` (`GetProcAddress`), cycling over 1,024 fixed inputs; the result checked to lie in the function's range (D829) |
| `math-pow` | one `pow` call of the engine's own `ucrtbase.dll` (`GetProcAddress`), cycling over 1,024 fixed inputs; the result checked to lie in the function's range (D829) |
| `math-sinf` | one `sinf` call of the engine's own `ucrtbase.dll` (`GetProcAddress`), cycling over 1,024 fixed inputs; the result checked to lie in the function's range (D829) |
| `math-sin` | one `sin` call of the engine's own `ucrtbase.dll` (`GetProcAddress`), cycling over 1,024 fixed inputs; the result checked to lie in the function's range (D829) |
| `math-cosf` | one `cosf` call of the engine's own `ucrtbase.dll` (`GetProcAddress`), cycling over 1,024 fixed inputs; the result checked to lie in the function's range (D829) |
| `math-tanf` | one `tanf` call of the engine's own `ucrtbase.dll` (`GetProcAddress`), cycling over 1,024 fixed inputs; the result checked to lie in the function's range (D829) |
| `math-atan2f` | one `atan2f` call of the engine's own `ucrtbase.dll` (`GetProcAddress`), cycling over 1,024 fixed inputs; the result checked to lie in the function's range (D829) |
| `math-acosf` | one `acosf` call of the engine's own `ucrtbase.dll` (`GetProcAddress`), cycling over 1,024 fixed inputs; the result checked to lie in the function's range (D829) |
| `math-asinf` | one `asinf` call of the engine's own `ucrtbase.dll` (`GetProcAddress`), cycling over 1,024 fixed inputs; the result checked to lie in the function's range (D829) |
| `math-expf` | one `expf` call of the engine's own `ucrtbase.dll` (`GetProcAddress`), cycling over 1,024 fixed inputs; the result checked to lie in the function's range (D829) |
| `math-exp2f` | one `exp2f` call of the engine's own `ucrtbase.dll` (`GetProcAddress`), cycling over 1,024 fixed inputs; the result checked to lie in the function's range (D829) |
| `math-logf` | one `logf` call of the engine's own `ucrtbase.dll` (`GetProcAddress`), cycling over 1,024 fixed inputs; the result checked to lie in the function's range (D829) |
| `math-log` | one `log` call of the engine's own `ucrtbase.dll` (`GetProcAddress`), cycling over 1,024 fixed inputs; the result checked to lie in the function's range (D829) |
| `math-cos` | one `cos` call of the engine's own `ucrtbase.dll` (`GetProcAddress`), cycling over 1,024 fixed inputs; the result checked to lie in the function's range (D829's pattern) |
| `math-tan` | one `tan` call of the engine's own `ucrtbase.dll` (`GetProcAddress`), cycling over 1,024 fixed inputs; the result checked to lie in the function's range (D829's pattern) |
| `math-exp` | one `exp` call of the engine's own `ucrtbase.dll` (`GetProcAddress`), cycling over 1,024 fixed inputs; the result checked to lie in the function's range (D829's pattern) |
| `math-exp2` | one `exp2` call of the engine's own `ucrtbase.dll` (`GetProcAddress`), cycling over 1,024 fixed inputs; the result checked to lie in the function's range (D829's pattern) |
| `math-log2` | one `log2` call of the engine's own `ucrtbase.dll` (`GetProcAddress`), cycling over 1,024 fixed inputs; the result checked to lie in the function's range (D829's pattern) |
| `math-log10` | one `log10` call of the engine's own `ucrtbase.dll` (`GetProcAddress`), cycling over 1,024 fixed inputs; the result checked to lie in the function's range (D829's pattern) |
| `math-atan` | one `atan` call of the engine's own `ucrtbase.dll` (`GetProcAddress`), cycling over 1,024 fixed inputs; the result checked to lie in the function's range (D829's pattern) |
| `math-atan2` | one `atan2` call of the engine's own `ucrtbase.dll` (`GetProcAddress`), cycling over 1,024 fixed inputs; the result checked to lie in the function's range (D829's pattern) |
| `math-asin` | one `asin` call of the engine's own `ucrtbase.dll` (`GetProcAddress`), cycling over 1,024 fixed inputs; the result checked to lie in the function's range (D829's pattern) |
| `math-acos` | one `acos` call of the engine's own `ucrtbase.dll` (`GetProcAddress`), cycling over 1,024 fixed inputs; the result checked to lie in the function's range (D829's pattern) |

The window-message workloads use message-only windows (a parent of
`HWND_MESSAGE`), so they need no display: Wine and Proton run without
`DISPLAY` and `WAYLAND_DISPLAY`. The cross-process workloads start their
own exe as the child with a role argument. In `send-message-process` and
`copydata-process` the child finds the parent's window with
`FindWindowExW(HWND_MESSAGE, ...)` by a class named after the parent's
process id, makes one untimed send, times its own batch and sends the
result to the parent, which prints the line; process start is outside the
timing. `create-process` times the whole child lifetime. In
`named-object-open` a child creates the objects, signals a named event and
waits until the batch is over. In `event-ping-pong-process` the
child inherits the two events and signals `pong` once when it is ready;
the timed batch starts after that. Every child is waited for, its exit code
checked and its handles closed, and the named objects must be gone once
their creator has exited.

`printf` measures **fprintf-to-file throughput** (D180). It makes 100,000
calls with `%08u %s %.6f\n`, `(unsigned)i`, `"minwine"`, `1.25`, for
i=0..99,999, each returning 26. Before timing, it selects the C locale,
opens `printf-output.bin` as `wb` in the run-owned working directory, and
installs a static 65,536-byte full buffer. The guest-timed region includes
all formatted calls and return checks plus the final checked `fflush`.
UCRT startup, locale selection, opening, buffer setup, readback, closing and
protocol reporting are outside the guest timing.

After timing, a separate binary stream reads every record before the writer
is closed: eight digits generated by integer arithmetic and the literal
` minwine 1.250000\n` must match, followed by EOF without error at exactly
2,600,000 bytes. Both closes must succeed before the single protocol line
reports 100,000 validated operations/checksum. The file remains in the run's
work directory; diagnostics go to stderr. This measures formatting and
buffered file writes, not durable-storage synchronization; no commit mode
or `FlushFileBuffers` is used. Smoke validates correctness and protocol,
and supplies no performance comparison.

## Runs and reports

Each round launches every workload once per engine, in an order rotated per
round; warmup rounds are recorded but excluded from statistics. Wine and
Proton get a persistent `wineserver` started before timing (a warm server,
recorded). Any failed launch or invalid output ends the run without a
summary.

A run directory `target/bench/<commit>[-dirty]/<host>/<run>/` holds
`metadata.txt`, `samples.tsv` (every value), `summary.tsv` (median,
quartiles, IQR, MAD, p95, min, max and the ratio to minwine; above 1, minwine
is faster), `report.md` and every launch's command, stdout, stderr and
status.

## The results store

`cargo xtask bench-publish [RUN]` copies a complete run of a clean commit
(default: HEAD's newest on this host), without its launch logs, to
`results/<commit>/<host>/<run>/` on the orphan branch `bench-results`, adds
a line to its `index.tsv` and commits it there through a worktree at
`target/bench-results`. A run of a tree with tracked changes is refused;
untracked files do not count (nor appear in `metadata.txt`). Pushing the
branch is a separate, manual step. There are no regression gates until a
noise baseline exists on a controlled host (D99, D101).

## An idle program: `idle-window`

```sh
cargo xtask idle-window                          # 3 readings of 10 s of each program
cargo xtask idle-window --samples 5 --seconds 5
```

It counts what still runs while a program waits for messages: wakeups and CPU
time per second, by thread, without a window, with one, and with one and an open
(virtual) gamepad. It is no workload of the manifest, since nothing is timed. It
needs sway, and starts a headless one of its own. The report and `metadata.txt`
land in `target/idle-window/<run>/`. The wakeups hardly depend on the machine; the
CPU time does, so compare that on one machine only.

## Input delay: `input-delay`

```sh
cargo xtask input-delay                # 200 keys, 200 buttons, 200 motions
```

The time from a virtual device's request to the program's message, for the
window's messages and for WM_INPUT. It includes the compositor's part and a write
through a pipe, so compare builds on one machine only. The report, every sample
and `metadata.txt` land in `target/input-delay/<run>/`.
