# D1096. A swapchain of another size than the window is made, and is out of date at its first acquire (amends D754)

- **Status:** active
- **Recorded:** 2026-12-24
- **Milestone:** M10
- **Amended by:** —
- **Superseded by:** —

**Decision.** `vkCreateSwapchainKHR` and `vkCreateSharedSwapchainsKHR` with an
`imageExtent` that is not the window's size make the swapchain. Its first
`vkAcquireNextImageKHR` is `VK_ERROR_OUT_OF_DATE_KHR`, before the driver, and so is
every later one. D754 answered that error at the creation.

Two sizes are still refused at the creation, with the same error:

- a width or a height of 0, which is what a minimized window reports. No driver can
  make such an image;
- a side over 16384 that is not the window's. The driver would be asked for an image
  it need not support, and no window is that large.

The user agreed on 2026-12-24 to fix the crash below this way, as a change of its own.

## Why

A program asks for the window's size and then makes a swapchain of it. The window can
change size in between, on another thread or by the compositor, and the program cannot
prevent it. D754 called every such creation invalid use.

Mesa's Zink does not survive the error there. It drops the swapchain and goes on to use
it: 0xC0000005 in `libgallium_wgl.dll`. The same error from `vkAcquireNextImageKHR` makes
it ask for the size again and make a new swapchain (source: Mesa 26.3.2,
`zink_kopper.c`, `kopper_acquire`).

Neither D754's answer nor this one is observed on Windows: **both are inferred**. The
Vulkan registry (`vk.xml`) lists `VK_ERROR_OUT_OF_DATE_KHR` among the errors of the
acquire and the present, and not among those of the creation, so a program need not
expect it there. The two sizes above keep it for want of a better answer.

## Consequences

- The swapchain is recorded as made at another size. It stays out of date when the
  window comes back to that size, as after any resize.
- It takes the window as any swapchain does: `oldSwapchain` hands the window over to it
  and from it (D949).
- Nothing of the wrong size reaches the window, as no image can be acquired.
- A program that ignores the window's size for good now learns it at the acquire.
- A window minimized in that gap still ends in a creation at (0, 0), which is refused.
  What Zink does then is not measured.

## Measured

`m10_gl_contexts` on RADV, a new headless sway 1.12 for each run, the two builds in
turn, six at a time:

| | runs | this crash |
|---|---|---|
| before | 359 | 7 |
| after | 358 | 0 |

Each of the seven printed `CreateSwapchainKHR failed with VK_ERROR_OUT_OF_DATE_KHR`. One
more run of the build before ended with a panic of minwine's own, without that line; it
is not explained, and nothing shows that this decision changes it.

Tests: `a_swapchain_the_window_outran_is_out_of_date_at_its_first_acquire` and
`a_swapchain_of_another_size_is_made_stale` in `crates/vulkan`; the case
`m10_vulkan_window`.
