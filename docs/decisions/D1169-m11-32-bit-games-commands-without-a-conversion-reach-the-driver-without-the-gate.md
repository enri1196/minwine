# D1169. M11 32-bit games: commands without a conversion reach the driver without the gate

- **Status:** active
- **Recorded:** 2026-12-24
- **Milestone:** M11
- **Amended by:** D1194
- **Superseded by:** —

The transition page of a 32-bit process (D1128) has a second entry, for Vulkan. A
thunk of the 32-bit `vulkan-1.dll` whose command needs no conversion calls it with
the address of its argument slots and the command's number. The entry switches to
64-bit code and calls the driver's function on the thread's gate stack, without the
gate, the converter or the engine. This is D827's direct call for 32-bit programs,
and it amends D1165, where every call took the gate.

## The entry

- The page's second `u32` (`nt_types::layout::VULKAN_ENTRY32`, `0x7FFD_0004`) is its
  address, `0x7FFD_00C0`. ECX is the address of the slots, EDX the command. EDX:EAX
  is the result; ECX has `VULKAN32_DONE` (1) when the driver ran the command and
  `VULKAN32_STOP` (2) when the thread is to enter the gate now.
- Without `VULKAN32_DONE` nothing ran, and the thunk makes the `MinwineVulkan` call.
- The code is `minwine_wow64_vulkan` (`crates/sys/src/wow64.rs`) and
  `crates/sys/src/vulkan/x86.rs`.

## Which commands

The DLL asks only for commands for which `nt_types::vulkan::x86::passes` is true:
all that differs is the handle they start with. The host then runs a command itself
if all of these hold, and otherwise leaves it to the gate:

- a 64-bit program's call is direct too (D827, D830), and the device is published;
- the memory below 4 GiB has no part in it (`vkUnmapMemory`, `vkFreeMemory`: D1167);
- it does not end a handle's life (`vkDestroyDevice`, `vkDestroyCommandPool`: D1166);
- the handle is a live one, which takes no lock to find out;
- `pAllocator` is NULL.

A test runs each such command through the converter and checks that it changes only
the handle.

## Stopping a thread

The thread's 64-bit TEB names the command while the driver runs, as a 64-bit
program's does, so D1106 holds: a stop is put off until the driver returns, and
the thunk then enters the gate, where the thread stops. Around the driver's call the
thread is in host code that holds no lock and does not allocate, where the stop
is asked for again. `m11_wow64_vulkan_threads` suspends threads in such calls 50
times and ends them 40 times, on RADV and llvmpipe.

A bad pointer the driver reads is a fault in host code that ends the process, with
the command named in the log (D761), as for a 64-bit program. Through the gate the
converter would not have read it either.

## Numbers

Nanoseconds for each operation, the median of 25 runs (interquartile range), old and
new interleaved, release builds, two CPUs, RX 9070 XT with RADV. "Before" is the gate
for every call. Other builds ran on the machine at the same time.

| workload | 32-bit before | 32-bit now | 64-bit |
|---|---:|---:|---:|
| `vk-set-viewport` | 180.7 (6.8) | 66.1 (1.9) | 8.2 (1.1) |
| `vk-bind-descriptor-sets` | 180.9 (2.9) | 68.2 (1.4) | 7.4 (0.2) |
| `vk-dispatch` | 320.0 (4.8) | 73.5 (2.1) | 15.4 (0.6) |
| `vk-draws`, five commands each | 1037.3 (23.8) | 334.6 (7.6) | 39.2 (1.0) |

That is about 3.0 million draws a second instead of 1.0 million; a 64-bit program
records 25.5 million. The 64-bit numbers did not change.

What is left is the switch of mode: the profile's samples are on the instructions
after the far jump, the far return and the load of FS.

## Tried or ruled out

- Giving the TEB32's base back with `wrfsbase`, without loading FS's selector, on
  the way out: slower, 70 ns against 66 for a viewport and 358 against 331 for a
  draw (the fastest five of 20 runs each).
- Collecting commands in 32-bit code and switching once for many: not built. A
  command buffer may go on being recorded by another thread, and pointers in the
  arguments are only good during the call, so each batch would need copies and a
  way to be flushed from other threads. It is what is left to try if a game needs
  more.
