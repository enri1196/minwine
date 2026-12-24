# D830. Device-level Vulkan commands call the driver directly, and a 64-bit first tier for binary64 maths (amends D99, D754, D761, D827, D829)

- **Status:** active
- **Recorded:** 2026-12-12
- **Milestone:** M11
- **Amended by:** D1086, D1106
- **Superseded by:** —

**Decision.** D827's direct path is now the default for device-level
Vulkan commands. Every command whose first parameter is a device, a
queue or a command buffer, and that the gate would forward to the host
unchanged, calls the host driver from `vulkan-1.dll`'s thunk without the
gate. A command with a `pAllocator` does so only when every allocator
argument is NULL, decided in the thunk at each call. The set is derived
from the command table, not from what one game calls. The user made this
call on 2026-12-12. Commands that may compile shaders or run other deep
driver work keep the gate and its 8 MiB host stack (D761 §1). binary64
`log`, `log2`, `log10`, `pow`, `exp`, `exp2`, `sin`, `cos`, `tan`,
`atan`, `atan2`, `asin` and `acos` gain a first tier in 64-bit integer
arithmetic ahead of D829's Q124 tier, with bit-identical results and
flags. God of War (2018)'s `dxvk-descriptor` thread drops from 1.16 to
0.35 ms per frame (Proton 0.36), and 1080p gameplay runs at 339.7 fps
against 332.8 before and 315.8 under Proton.

## The profile (observed)

1080p gameplay at 8d8f05c1, `perf stat --per-thread` with hardware
execute breakpoints on the thunks and on the host `gate_entry`, and
`perf record -b` for the command mix (`target/perf-work/
s8-descriptor-profile.txt`).

- `dxvk-descriptor` makes one Vulkan command:
  `vkWriteResourceDescriptorsEXT` (`VK_EXT_descriptor_heap`), about 4,430
  times per frame (1.48 M per second). None of the classic descriptor
  commands (`vkUpdateDescriptorSets`, templates, pool allocation and
  reset) is called by any thread.
- About 260 ns per call, of which the host gate is 76.5 % (about 199 ns):
  `Runtime::dispatch_nr` 31 %, `minwine_guest_copy` 10 %,
  `Runtime::dispatch` 6 %, `gate_entry` 5 %, `runtime::vulkan::call` 5 %.
  RADV's descriptor write itself is 3 % (about 8 ns).
- Other gated device commands per frame: `dxvk-cs` 102
  `vkWriteResourceDescriptorsEXT`; `dxvk-queue` 51 `vkDestroyBufferView`,
  13 `vkResetCommandPool`, 12 `vkWaitSemaphores`; `dxvk-submit` one each
  of `vkResetFences`, `vkWaitForFences`, acquire and present. About 4,800
  gate calls per frame in all, 94 % of them the descriptor write.

## Which commands go direct

`vulkan::engine::path(index)` decides from `nt_types::vulkan::COMMANDS`
alone, in this order:

1. Not device-level (global, instance, physical device): gate.
2. An engine intercept (`intercepts()`): gate.
3. Returns a function pointer: gate.
4. Routed other than to the host as it is (`extensions::route`: hidden or
   minwine-served extensions, Win32 handle and fd commands, debug markers
   and labels, CUDA, AMDX): gate.
5. A window-system command (D827's list): gate.
6. Driver work (`engine::driver_work`): gate. Every `vkCreate*Pipelines*`,
   `vkCreateShaderModule`, `vkCreateShadersEXT`,
   `vkCreatePipelineBinariesKHR`, `vkCreateCuModuleNVX`,
   `vkCompileDeferredNV`, `vkDeferredOperationJoinKHR` (it runs deferred
   compile work on the joining thread), the disassembly queries
   `vkGetPipelineExecutableInternalRepresentationsKHR` and
   `vkGetShaderInfoAMD`, and the host builds and copies of acceleration
   structures and micromaps. A direct call runs on the guest thread's
   stack, whose reserve the program chooses. D761 §1 gave the gate 8 MiB
   because drivers compile pipelines inside the call (lavapipe's LLVM
   overflowed 256 KiB). The gate's cost does not matter for these.
7. A `pAllocator` parameter: direct when it is NULL. A non-NULL one takes
   the gate, which passes the driver NULL as before (D754).
8. Otherwise direct.

On the pinned 1.4.363 registry, 503 commands are direct, 88 direct with
a NULL `pAllocator`, and 251 always take the gate (124 not device-level,
14 served, 61 not routed to the host as is, 31 window-system, 21 driver
work). The remaining direct commands do bounded driver work: object
creation, memory, descriptors, queries, synchronisation, stored blobs and
hashes. That is inferred from what they do, not measured. D827 already
runs command-buffer commands on guest stacks. DXVK's threads ask for a
1 MiB reservation, which minwine honours (inferred from DXVK's thread
wrapper, not checked against the pinned source).

`vkCreateDevice` publishes, from the device's own `vkGetDeviceProcAddr`,
every command `path` lets go direct. A NULL answer (an extension the
device did not enable) leaves the word 0, and the call takes the gate.
`vk-gen` emits the direct attempt in every device-level thunk that does
not return a function pointer; the host decides what is published, so a
gated command's thunk finds 0 and takes the gate.

## Bad handles (amends D761; inferred, not observed)

No native run has passed Windows' `vulkan-1.dll` an invalid device. A
device command's thunk now reads the handle's first word, as D827's
queue and command-buffer thunks do. An unreadable device faults in the
thunk, in guest code, as a guest access violation, where D761 answered
`VK_ERROR_UNKNOWN`. That this matches Windows is inferred: the Khronos
loader's trampolines read the same word before calling through it. A
readable handle whose key is not published still takes the gate and gets
D761's failure value. `m10_vulkan_headless` passed `vkDeviceWaitIdle`
the unreadable value `0x1234567800`; it now passes a readable object
whose first word no device has. Its teardown check (a destroyed device)
still takes the gate on RADV, where the freed object stays mapped and
its key was withdrawn.

## Blocking commands (read in the code, not measured)

`vkWaitForFences`, `vkWaitSemaphores`, `vkDeviceWaitIdle`,
`vkQueueWaitIdle` and `vkGetQueryPoolResults` go direct. A thread blocked
in the driver through the gate is in host code, so `park::on_park` only
flags it, and it parks at the gate's exit when the driver returns. A
direct call sets the TEB's `vulkan_call`, so `defer_park` flags it the
same way, and the thunk parks through an `NtYieldExecution` gate call
when the driver returns. In both cases `park_others` waits at most
100 ms and goes on. Going direct changes nothing for a park.

## The gate

- Kept: the engine's "global table ready" flag is an `AtomicBool` read
  without the lock, so a forwarded Vulkan call takes the engine's shared
  lock once, not twice.
- Rejected: copying the gate's small blocks (the 120-byte `RawCall`, the
  128-byte Vulkan block) with 16- and 8-byte moves instead of
  `rep movsb`. The profile showed the loads after the `rep movsb` stall
  (inferred: no store forwarding from it). Interleaved against 8d8f05c1
  it was 1.3 % slower on `nt-query` (135.2 against 133.4 ns) and no
  better on `registry-query` or `file-read-4k`. The patch is kept in
  `target/perf-work/s10-guest-read-rejected.patch`.
- `MINWINE_VULKAN_GATE_COUNTS` (set, not empty, not `0` or `off`) counts
  each Vulkan command that takes the gate and writes the counts through
  `Runtime::log` when the process ends. Any program, not only one game,
  shows what still crosses the gate. Unset, the gate pays one load per
  Vulkan call. Documented in `docs/abi.md`.

## binary64 first tier (amends D829)

`crates/crt/src/math/fast/double.rs` plays the part for binary64 that
D829's Q62 path plays for binary32. Its small parts (series, reduced
remainders, ratios) are Q63 to Q77 values in `u64`/`i64`, one 64×64→128
multiply per step. Its large and exactly known parts stay at D829's
Q124/Q116 scales: the logarithm table, `k ln 2`, a new 2^(j/64) table,
the reduced trigonometric argument (D829's reduction, now shared as
`fast::reduce`), and the arctangent's exact numerator and denominator.
It answers only in round-to-nearest-even, only inside its ranges, and
only when the value is farther from a rounding boundary than its bound
plus D829's 2^-100 margin. Everything else goes to D829's Q124 tier, then
to the correctly rounded path. binary64 `exp` now tries this tier, then
D827's `exp_fast`, then the series.

- Bounds (each proven in its function's comment, in units of the value
  it bounds): logarithms below 2^-62 relative; `exp_core` below 2^-67;
  `pow` below 2^-61.4 for `|y| < 2^9`; `sin` 2^-63.3, `cos` 2^-65.3;
  `tan` through D829's `divide` with both inputs' bounds; `atan` and
  `atan2` from a 128-by-64 quotient within 3 units, `atan(j/64)` from
  D829's table and a four-term series; `asin` and `acos` from an exact
  `(1 - |x|)(1 + |x|)` and a Newton root within 2.25 × 2^-64.
- `tools/math/fast_tables.py` gains `EXP2_Q124` and `RSQRT_SEED`, and
  regenerates `fast_constants.rs`.
- The wrapper was profiled and left alone. In the guest, the function's
  own evaluation is 70–80 % of ucrtbase's samples, `evaluate`'s dispatch
  10–18 % and `finish_outcome_for` 7–9 %: about 3 to 4 ns of a call
  (observed, `target/perf-work/s9-guest-profile.txt`). No MXCSR,
  exception, errno or `_matherr` path changed.
- Two fixes to D829's paths, found by the new edge tests in debug
  builds. `single::angle`'s denominator overflowed `i64` for `t = 1`,
  `j = 64` (`atan2f(y, y)`); it is now unsigned, and release results were
  already right (the numerator is 0). The Q124 `exp2_nearest` range is
  `|x| < 2^10`, not 2^11, because `exp2_q116` could overflow `i128` from
  2047.5; results there overflow either way. D827's test
  `close_calls_take_the_series` shifted by 200, which panics in debug; it
  now uses 127.

### Proof (observed)

`crates/crt/src/math/fast/tests.rs`, log in
`target/perf-work/s9-large-comparison.log`:

- `large_comparison` (ignored, release): 1,000,000 inputs per function
  in four runs (binary64 first tier, binary64 Q124 only, binary32 Q62,
  binary32 Q124 only), D829's generators: huge and near-`k pi/2` trig
  arguments, subnormals, values next to 1, out-of-range `pow` exponents.
  Bits and flags against the slow path with the fast tiers off, to
  nearest for every input and in the three directed modes for every
  97th: all 52,000,000 equal.
- binary64 first-tier answer rates: log 99.8 %, log2 99.9 %, log10
  99.9 %, sin 99.9 %, cos 99.9 %, tan 99.8 %, atan 99.9 %, asin 99.7 %,
  acos 99.9 %, atan2 96.4 %, exp 96.8 %, exp2 94.1 %, pow 83.5 %. The
  inputs left to the slow path are exactly those the Q124-only run left
  to it (exact results, subnormal or overflowing results, `|y|` beyond
  2^9, ratios below 2^-60).
- `special_values_agree`: 44 binary64 special inputs and their pairs ×
  13 functions × 4 rounding modes and DAZ/FTZ, tier on and off.
- `first_tier_close_calls_take_the_next_tier`: a window forced to 2^-56
  makes the tier decline; every result is still the slow path's.
- `directed_modes_skip_the_first_tier`, `first_tier_bounds` (quotient,
  root, `exp_core` and `ln_parts` against wide references),
  `tables_agree_with_the_existing_series` (now with the new tables).

## Benchmarks (amends D99)

New workloads: `vk-write-resource-descriptors`, `vk-reset-fences`,
`vk-create-destroy-buffer-view`, and `math-cos`, `math-tan`, `math-exp`,
`math-exp2`, `math-log2`, `math-log10`, `math-atan`, `math-atan2`,
`math-asin`, `math-acos`. Release builds of 8d8f05c1 and of this change,
interleaved three rounds each, 25 samples a round; median of the round
medians, ns per operation. Wine 11.23 and Proton GE 11-7 in one run
(`target/perf-work/s11-summary.txt`).

| workload | before | after | Wine | Proton |
|---|---:|---:|---:|---:|
| vk-write-resource-descriptors | 83.82 | 4.86 | 8.04 | 8.38 |
| vk-reset-fences | 250.50 | 177.13 | 179.15 | 181.87 |
| vk-create-destroy-buffer-view (pair) | 174.16 | 18.54 | 24.37 | 25.80 |
| vk-set-viewport | 8.17 | 7.71 | 11.00 | 11.03 |
| math-pow | 199.89 | 63.29 | 10.40 | 10.48 |
| math-sin | 84.06 | 37.63 | 4.77 | 4.62 |
| math-cos | 84.15 | 38.35 | 4.85 | 4.66 |
| math-tan | 155.98 | 59.06 | 5.42 | 5.63 |
| math-exp | 112.47 | 32.91 | 3.97 | 3.37 |
| math-exp2 | 121.23 | 31.70 | 1.98 | 1.98 |
| math-log | 84.07 | 35.87 | 2.64 | 2.69 |
| math-log2 | 88.73 | 40.75 | 3.61 | 3.65 |
| math-log10 | 87.19 | 39.12 | 5.71 | 5.67 |
| math-atan | 98.30 | 42.23 | 4.38 | 4.41 |
| math-atan2 | 93.49 | 42.52 | 8.03 | 7.70 |
| math-asin | 155.59 | 62.91 | 8.81 | 7.49 |
| math-acos | 153.24 | 61.35 | 5.38 | 5.51 |
| nt-query | 134.41 | 133.92 | 2592.75 | 2519.83 |
| file-read-4k | 234.38 | 225.07 | 203.90 | 203.35 |

The binary32 controls did not move beyond noise (`powf` 64.3 / 64.4,
`sinf` 42.3 / 41.8); `expf` read 1 ns slower in all three rounds with
unchanged code (cause not investigated). Wine's and Proton's maths are
not correctly rounded. minwine keeps correct rounding and is still 6 to
16 times slower per binary64 call. What is left is the decision logic of
correct rounding and the dispatch (inferred from the profile).

## Game (observed)

God of War (2018), D829's recipe: headless owned sway, the private sink,
MangoHud FPS-only, `DXVK_CONFIG` with no sync and no frame cap, a
read-only copy of the user's profile, the release guest set (D821), one
engine at a time on a quiet machine (the user's Steam client running, as
for D829). 1080p gameplay, warm run then three measured runs of 45 s.
"Before" is 8d8f05c1 in the same session. 1 % and 0.1 % lows are the
99th and 99.9th percentile frame times.

| | minwine | minwine 8d8f05c1 | Proton cachyos-slr |
|---|---:|---:|---:|
| mean fps (3 runs) | 335.7 / 341.7 / 341.6 | 329.9 / 334.1 / 334.4 | 307.7 / 323.1 / 316.5 |
| median fps | 343.3–348.0 | 340.8–345.9 | 319.8–332.2 |
| 1 % low | 3.54–3.60 ms | 3.58–3.62 ms | 3.72–3.83 ms |
| 0.1 % low | 3.67–3.77 ms | 3.79–3.80 ms | 3.83–4.12 ms |
| engine CPU per frame | 22.9–23.1 ms | 24.0–24.2 ms | 26.5–27.0 ms |
| dxvk-descriptor per frame | 0.35 ms | 1.16 ms | 0.36 ms |
| dxvk-cs per frame (saturated) | 2.93–2.99 ms | 2.99–3.04 ms | 3.10–3.25 ms |
| main thread per frame | 2.40–2.42 ms | 2.42–2.45 ms | 2.40–2.44 ms |
| each job worker per frame | 2.38–2.39 ms | 2.40–2.42 ms | 2.41–2.43 ms |

Gate calls on `dxvk-descriptor` went from 4,461 to 40.6 per frame
(exact, execute breakpoints); the rest are NT calls (inferred). On the
1280x720 menu: minwine 532.6 fps (8d8f05c1 532.5, Proton 498.2), engine
CPU 14.47 ms per frame (14.94, Proton 16.59). The menu is bound by
`dxvk-cs`, so only CPU moved. Run directories are listed in
`target/perf-work/s11-summary.txt`.

## What this rules out, and what is left

- No set chosen from one game's calls: the command table decides, the
  device only answers which commands it has.
- No guest `pAllocator` reaches the driver; no compile-class command
  runs on a guest stack.
- No approximate maths: a tier that cannot decide declines, and directed
  modes never take a fast tier.
- Left: `dxvk-cs` is saturated under both engines and is the limiter; it
  is DXVK's and RADV's own work (its gate share is under 1 %). binary64
  and binary32 maths calls are still several times Wine's cost.
