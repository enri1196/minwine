# D1102. A wait for a present ends when the window has changed its size (amends D1090, D1091)

- **Status:** active
- **Recorded:** 2026-12-24
- **Milestone:** M10
- **Amended by:** —
- **Superseded by:** —

**Decision.** `vkWaitForPresent2KHR` on a swapchain of a Win32 surface stays in
the driver for 20 ms at a time. When the present is not shown by then and the
swapchain is out of date for its window, as its next acquire would find (D754,
D1096), the wait gives `VK_ERROR_OUT_OF_DATE_KHR`, or `VK_ERROR_SURFACE_LOST_KHR`
when the window is gone. A present that was shown stays a success. Whether the
window is drawn is looked at after 500 ms, as before (D1090), and every
millisecond when it is known not to be (D1091).

`vkWaitForPresentKHR` on a FIFO swapchain looks at the size too, after its
500 ms. Mesa counts a frame as shown when nothing tells for 100 ms per frame
under way, from the start of each call. Shorter calls would never get there.
On a swapchain without a FIFO mode that command goes to the driver whole, as
before.

## Why

While the compositor resized a window, a Direct3D 11 program stood still.
**[observed]** under sway 1.12, a floating window resized by `swaymsg` every 20 ms
for 3.3 s: one `vkWaitForPresent2KHR` of DXVK's frame thread took 2.8 s, although
the window had changed its size several times.

- sway sends a size and shows the old picture until the window commits at the new
  one, for at most 200 ms. Until then the frame before is not reported as shown.
- DXVK lets the program go on only when the frame before is shown, and makes a
  swapchain of the new size only for the next frame.

Each waited for the other until the resizing ended. An OpenGL program does not
wait for its presents, and went on.

## What is documented and what is not

The Vulkan specification lists both errors among the results of
`vkWaitForPresentKHR` and `vkWaitForPresent2KHR`. That a Windows driver ends a
wait at a resize is **inferred**: it was not run there. A window of Windows is
drawn while it is resized, so there a wait does not last.

## Measured

Pictures of the compositor's output, sizes of the window seen in them, five runs
each by turns, RX 9070 XT (RADV), a flip-model D3D11 program at `Present(1)`:

| | before | after |
|---|---|---|
| 240 Hz: sizes shown | 8 to 31 | 111 to 134 |
| 240 Hz: longest time at one size | 413 to 1800 ms | 211 to 219 ms |
| 60 Hz: sizes shown | 8 to 31 | 116 to 146 |
| 60 Hz: longest time at one size | 407 to 1613 ms | 205 to 217 ms |

The same program in OpenGL, which does not wait: 152 to 161 sizes. A program that
resizes its own window shows as many sizes as before (3634 and 3640 in five runs).

## Limits

- **200 ms at one size** still occur, one to four times in a run, in OpenGL too.
  That is sway's own limit for a resize. In the one trace read, the program had
  committed thousands of frames at the new size by then.
- **While it resizes, sway answers every frame at once,** and a program with vertical
  sync then draws thousands of frames a second. OpenGL does the same, and D3D11
  did before when it was not stuck.
- **A driver with only the older `vkWaitForPresentKHR`** can stand still for up to
  500 ms per size.

## Tests

`a_wait_for_a_present_ends_when_the_window_changes_its_size` and
`a_wait_for_a_present_ends_when_the_window_is_not_drawn` in
`crates/vulkan/src/engine/tests.rs`. The first fails without this change.

## Ruled out

- **Looking at the size before the driver:** a frame that was shown would be
  reported as out of date.
- **Waking the wait from the window's owner thread:** a wait in the driver cannot be
  ended from outside.
