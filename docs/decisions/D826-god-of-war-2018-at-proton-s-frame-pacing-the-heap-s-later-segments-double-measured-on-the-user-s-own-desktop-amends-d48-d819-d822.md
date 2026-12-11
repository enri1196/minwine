# D826. God of War (2018) at Proton's frame pacing: the heap's later segments double, measured on the user's own desktop (amends D48, D819, D822)

- **Status:** active
- **Recorded:** 2026-12-11
- **Milestone:** M11
- **Amended by:** —
- **Superseded by:** —

**Decision.** The user saw God of War (2018) run worse under minwine than
under Proton on their desktop. On the same menu, minwine's mean frame rate
matched Proton's, but its frame pacing was worse: 1% low 141 fps against
191. A profile found the cause in the guest heap. Every free walked the
heap's list of segments, and segments were a fixed 4 MiB, so the walk ran
through hundreds of them. Each later segment now reserves twice the one
before, up to 256 MiB. With that change minwine's pacing is within a few
percent of Proton's.

## The cause (observed)

- `perf record -e cycles:u` covered a whole headless run: the runner,
  sway and the engine, with counters inherited across the runner's user
  namespace. Attaching to the running engine is refused there.
- About 15 % of all user-mode samples fell in one loop of `RtlFreeHeap`,
  the pointer walk of `Heap::in_segments`. Every free reaches it through
  the thread cache's ownership check, `Heap::cacheable`, or through
  `Heap::busy`. The hottest samples were `ntdll.dll+0xf703` and its
  neighbours, symbolized with `llvm-symbolizer`.
- D48 gave the heap 4 MiB segments. A heap of this game's size has
  hundreds of them, and the walk starts at the newest, so most frees walk
  far.

## The change

- `rtl::heap`: the segment after one of `n` bytes reserves
  `min(2n, 256 MiB)`, or what the block needs if that is more. The first
  segment stays 4 MiB, and memory is still committed 64 KiB at a time, so
  only address space grows. A heap of a few gigabytes now has a few
  dozen segments.
- Windows Internals describes the NT heap doubling each new segment's
  reserve, up to a cap. That is inferred from the book: no native run
  observed it, and the cap here is minwine's choice.
- The Vulkan handle maps hash with rustc's `FxHasher` multiply-rotate
  hash instead of SipHash. SipHash was 3 % of the busiest DXVK thread in
  D820's profile. This change was not measured on its own.

## Measured on the user's desktop

Setup:

- the user's COSMIC session with both monitors, at the user's request;
- one engine at a time, never overlapping;
- idle at the main menu for 170 s, with no input;
- sound only into the private sink (D815);
- MangoHud's FPS-only, transparent configuration on both engines (D819),
  logging frames 110 to 155 s.

Each engine had a fresh prefix under `target/`, holding a read-only copy
of the user's Proton `Saved Games/God of War`. Both engines therefore had
the same settings, and the game reached its menu without first-run
screens. The baseline is the installed package of a3625bca (D823).

| | Proton (proton-cachyos-slr) | minwine a3625bca | minwine, this change |
|---|---|---|---|
| mean | 215.3 fps | 215.1 fps | 217.9 fps |
| median | 4.633 ms | 4.464 ms | 4.544 ms |
| p95 | 4.942 ms | 5.848 ms | 5.065 ms |
| p99 | 5.138 ms | 6.625 ms | 5.377 ms |
| 1% low | 190.8 fps | 141.2 fps | 181.6 fps |
| 0.1% low | 181.1 fps | 122.5 fps | 171.6 fps |
| MangoHud CPU | 22.9 % | 36.2 % | 25.5 % |

All three ran borderless fullscreen at 3840x2160 on DP-1, with
`VK_PRESENT_MODE_MAILBOX_KHR` and 5 images. The minwine run with this
change also carries D824 and D825.

Headless, the same menu and profile, under `perf`:

- 1% low 132 → 182 fps;
- p95 6.11 → 4.99 ms;
- CPU 46.9 → 22.9 %.

These figures are from one run each; the spread between runs was not
measured.

## The runner (amends D819)

- **`compositor = host`** runs on the user's own Wayland session, with no
  owned sway: the socket is `$XDG_RUNTIME_DIR/$WAYLAND_DISPLAY`. Such a
  run takes only `sleep`, `mark`, `log-frames` and `end` steps: nothing
  is typed, clicked or captured on the user's desktop. It is for
  measurements the user asks to see on their own desktop.
- **`state-from = <name> <absolute folder>`** copies a host folder in as a
  kept state before the runs, for `load-state`. It is never written back.
- `load-state` into a minwine prefix that has not been launched yet makes
  the profile `minwine run` will use, `C:\Users\$USER`.
- **`targets run --package DIR`** runs a packaged minwine (D823) instead
  of this tree's build: its `bin/minwine` and `guest/system32`.

## The 160 fps cap (amends D822)

D822 recorded that the game holds a 160 fps cap in menus. Those runs used
a fresh profile. With the user's profile, the same menu ran at about
215 fps on both engines, headless and on the desktop. So the cap was the
fresh profile's state, not the game's in general. Which setting or screen
gives it is not known (inferred, not observed).

The user's report was about 140 fps under minwine, against about 220 under
Proton. That matches the 1% lows above (141 against 191), but the report
does not say which statistic it was.
