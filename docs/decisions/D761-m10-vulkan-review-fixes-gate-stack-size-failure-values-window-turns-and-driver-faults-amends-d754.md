# D761. M10: Vulkan review fixes: the gate stack's size, failure values by return kind, window turns, and faults in the driver (amends D754)

- **Status:** active
- **Recorded:** 2026-12-09
- **Milestone:** M10
- **Amended by:** D827, D830
- **Superseded by:** —

**Decision.** The code review of M10 slices 1 to 3 (D754, merged as PR
#24) changes these rules before DXVK (slice 4), which calls Vulkan from
many threads at once:

1. Every host gate stack is 8 MiB above a 1 MiB guard region.
2. A failed `MinwineVulkan` call answers a failure value chosen by the
   command's return kind, and a failed `void` command is logged.
3. No engine lock lives across a driver call or a round trip to the owner
   thread. A handle the driver frees leaves the engine's records before
   the driver frees it.
4. A window's WSI acquisition, its release and `DestroyWindow` take turns.
   The owner thread never destroys a window that WSI holds.
5. A bad pointer that the engine passes to the driver without reading it
   ends the process, after a line that names the command. This is an
   exception to invariant 2, and the user made that call on 2026-12-09.

## 1. The gate stack

Each guest thread's host gate stack (plan §4.2) is 8 MiB, above an
inaccessible guard region of 1 MiB. It was 256 KiB above one guard page.

- **Why it changed.** A Vulkan driver runs inside the gate call, on the
  calling thread. lavapipe compiles pipelines with LLVM there, and
  `m10_vulkan_headless` builds a compute pipeline that way. On 256 KiB an
  overflow was a fatal host fault. Worse, a C frame larger than a page
  could step over the single guard page and corrupt whatever mapping lay
  below, silently.
- **8 MiB.** This is what glibc gives a native Linux thread under the
  usual `RLIMIT_STACK`, so it is the stack that host C libraries are
  written for.
- **1 MiB.** This is the kernel's default `stack_guard_gap` (256 pages)
  for the main thread's stack. A frame smaller than the guard faults on
  it and cannot step past it.
- **Cost.** The kernel commits the pages as they are first touched. A
  thread that never needs the depth costs 9 MiB of address space and no
  memory.

**How the runtime already runs host work that needs a large stack:**

- SDL work moves to the owner thread (D230).
- The loader runs on the main host thread's 8 MiB native stack.
- FAudio runs inside the gate, on the gate stack.

Moving the work to another thread does not suit Vulkan. Its semantics
belong to the calling thread: a blocking wait blocks that thread, the
driver's WSI dispatches its Wayland queue on the presenting thread, and
DXVK depends on calls from several threads running in parallel. So the
driver stays on the calling thread, and that thread's gate stack is made
as large as a native thread's stack.

**Alternatives considered:**

- **A separate large stack, switched to only for Vulkan calls.** This was
  rejected. The gate, nested guest calls (`HOST_LIMIT`,
  `NESTED_STACK_RESERVE`, D52) and the fault handler each know one host
  stack per thread. A second stack would need a new switch primitive in
  `sys` and new cases in the handler, and it would save only address
  space.
- **A gate stack that grows only on threads that call Vulkan.** This was
  rejected because untouched pages already cost nothing.

## 2. Failure values

D754 said the thunk answers `VK_ERROR_INITIALIZATION_FAILED` when the call
itself fails, whatever the command returns. The call fails on a handle the
host never returned, or on a pointer the engine reads that faults.
`VK_ERROR_INITIALIZATION_FAILED` came back as `0xFFFFFFFD` from a
`VkBool32` command, which reads as `VK_TRUE`, and as a bogus address from
a `uint64_t` command. For example,
`vkGetPhysicalDeviceWin32PresentationSupportKHR` on an unknown physical
device answered TRUE.

The thunk now looks up the command's return kind in the shared table and
answers:

| Return kind | Answer |
|---|---|
| `VkResult` | `VK_ERROR_UNKNOWN` (-13) |
| `VkBool32` | `VK_FALSE` |
| `uint64_t`, `VkDeviceAddress`, `VkDeviceSize` | 0 |
| a function pointer | NULL |
| `void` | nothing |

- **Why `VK_ERROR_UNKNOWN`.** The specification defines it as "either the
  application has provided invalid input, or an implementation failure
  has occurred". That is exactly the situation. `VK_ERROR_INITIALIZATION_FAILED`
  is about an object whose initialization could not complete, which does
  not fit `vkQueueSubmit` on a stale queue. `VK_ERROR_UNKNOWN` is a
  Vulkan 1.2 code, within the 1.3.275 that minwine reports.
- **`void` commands.** A failed `void` command has no result to report
  the failure in. The host logs it once per command and process, as
  invariant 5 asks: `vulkan: <command> did nothing: <why>`.

This is minwine's rule (inferred). The specification leaves an invalid
handle undefined.

## 3. Locks and order in the engine

D754's threading rule already says that the engine's lock is never held
across a driver call or a round trip to the owner. The code broke it in
two places:

- **`vkDestroySurfaceKHR`.** The write guard of
  `if let Some(t) = self.write().surfaces.remove(..)` lived through the
  window release, which waits up to 10 s for the owner thread. Meanwhile
  every Vulkan call on every thread waited.
- **A failed `vkCreateDevice`.** A read guard lived across the cleanup
  `vkDestroyDevice`.

The rule now holds in every path:

- **Destroy and free commands** (`vkDestroyInstance`, `vkDestroyDevice`,
  `vkFreeCommandBuffers`, `vkDestroyCommandPool`, `vkDestroySurfaceKHR`,
  `vkDestroySwapchainKHR`, and the cleanup paths of the two creations)
  work in three steps:
  1. Resolve the host function and forget the handles, under one lock.
  2. Call the driver after the lock is dropped.
  3. Release a window, if any, only after the driver call returns, with
     no lock held.
- **Why forget first.** Once the driver frees a handle, another thread
  can get the same value back from the driver. A removal made after the
  driver call would then drop the new owner's entry.
- **Instances and devices take their children with them.**
  - `vkDestroyInstance` also forgets the instance's Win32 surfaces and
    the device extension lists of its physical devices.
  - `vkDestroyDevice` also forgets the device's swapchains.
  - A swapchain created on a surface that is not a Win32 one drops any
    entry left under its handle.

  Otherwise a reused handle could inherit a stale `VK_ERROR_OUT_OF_DATE_KHR`
  or `VK_ERROR_SURFACE_LOST_KHR`.
- **Surfaces left behind.** A surface still alive at `vkDestroyInstance`
  is invalid use by the program. Its window is released anyway, after
  the driver call, so the window does not stay owned by WSI with GDI's
  frame never presented.
- **Guest counts.** A count that the guest picks never sizes an
  allocation before anything is read. Handle arrays are read in chunks
  of 512, so memory grows only with what has been read, and a count past
  the end of its array faults on the array. Before this, a failed
  allocation of up to 32 GiB aborted the host.
- **Stale tokens at present time.** D754 lists `vkQueuePresentKHR` among
  the calls that answer `VK_ERROR_SURFACE_LOST_KHR` on a stale token
  before any driver call, but the code presented first and rewrote the
  results afterwards. It now checks first. When a swapchain's window is
  gone:
  - nothing is presented;
  - the stale swapchains' entries in `pResults` are set to
    `VK_ERROR_SURFACE_LOST_KHR`;
  - the call answers `VK_ERROR_SURFACE_LOST_KHR`.

  The present's wait semaphores are therefore not waited on. A program
  whose window was destroyed has to recreate its swapchain anyway.
  `VK_ERROR_OUT_OF_DATE_KHR` (the size moved) is still merged in after
  the driver has presented.

## 4. Window turns

Two races in `runtime::wsi` broke D754 §1:

- **DestroyWindow during surface creation.** An acquisition checked that
  the window was alive, then asked the owner while holding nothing.
  `DestroyWindow` could run in between: no surface held the window yet,
  so it sent `Destroy`. If the owner ran the acquisition first, the
  destroy freed the `wl_surface` it had just handed out, and
  `vkCreateWaylandSurfaceKHR` used freed memory.
- **A release racing a new acquisition.** A release decided to give the
  window back to GDI under the lock, then sent `WsiRelease` after
  dropping it. A newer acquisition that reached the owner first was
  undone, and GDI re-created SDL's framebuffer on a surface that a live
  swapchain was using. That is two producers on one `wl_surface`, which
  D754 rules out.

The fixes:

- **Turns.** Each window has a turn (`Wsi::turn`, keyed by its slot).
  An acquisition, a release and `DestroyWindow`'s native destroy-or-hide
  each take the window's turn, then decide and make their round trip to
  the owner within it.
  - The turn is held across the round trip. Nothing that the owner
    thread runs takes a turn, so this cannot deadlock.
  - A thread waiting for a turn counts as blocked, as other runtime
    waits do (D75).
- **The owner's own safeguard.** Asked to destroy a window that WSI
  holds, the owner thread (`sys::sdl::Owner`) hides the window and
  destroys it at its release. It refuses to acquire a window that is
  waiting to be destroyed. This covers paths that destroy a native window
  outside `DestroyWindow`, such as `SetParent` turning a top-level window
  into a child.
- **Size events during an acquisition.** Size, state and display events
  that arrive between the owner's answer and the recording of the token
  are kept and applied on top of the answer's size. They are either newer
  than the answer or agree with it. Before this, they were dropped, and
  the snapshot stayed stale until the next resize.

## 5. Faults in the driver (exception to invariant 2)

Invariant 2 says that a bad guest pointer is an exception or an error
status, never a host crash. For Vulkan, the user decided on 2026-12-09
that it holds only for the pointers minwine reads itself:

- **Pointers the engine reads or writes through `GuestMemory`** fail the
  call with `STATUS_ACCESS_VIOLATION`. These are the create infos, the
  counts, the output handles, and the `pNext` nodes it copies. The thunk
  then answers its failure value (§2), so no exception is raised in the
  guest.
- **Pointers passed to the driver unread** are not checked. These are
  every `vkCmd*` pointer, `pPhysicalDevices`, `ppData`, the `pNext` tail
  past the copied nodes, and so on. A bad one faults inside the driver,
  in host code, and ends the process.
  - The gate call records its command on the thread
    (`sys::vulkan::running`).
  - The fault handler first writes one line naming the command:
    `minwine: fault in host code during vulkan-1.dll's <command>: ...`.
    Its usual fault line follows.
  - The line's text is unit-tested. The fatal path itself ends the
    process, so it is not run in a test.

Why the process ends:

- Abandoning the driver's frames would leave the driver in an unknown
  state: locks held, objects half built.
- Programs do not rely on catching access violations from inside a
  Vulkan driver.

## Amends D754

This entry replaces these parts of D754:

- the thunk's failure value in §2 "The call";
- the order of `vkQueuePresentKHR`'s stale check in §1 "Destroy" (now
  as D754 states it, before the driver);
- the handling of guest pointers passed to the driver in §2 "Handles and
  memory".

It adds the window turns and the owner's deferred destruction to §1. The
rest of D754 stands.

## Rules out

- Raising an exception in the guest from a fault inside the driver.
- Running Vulkan calls on another thread, such as the owner thread.
- Holding the engine's lock across any driver call or window release.
- Removing a freed handle from the engine's records after the driver
  call that freed it.
