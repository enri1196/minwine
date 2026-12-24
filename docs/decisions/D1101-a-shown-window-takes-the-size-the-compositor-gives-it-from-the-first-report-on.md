# D1101. A shown window takes the size the compositor gives it from the first report on, not cut by the default maximum track size (amends D341)

- **Status:** active
- **Recorded:** 2026-12-24
- **Milestone:** M10
- **Amended by:** —
- **Superseded by:** —

**Decision.**
1. The sizes SDL reports while it runs the commands of a show (from before
   they are sent until they are answered) are kept, not acted on. When the
   last of them is not the size asked, the window gets the compositor's size
   as geometry work. Every size reported after the answer is the
   compositor's, as for a window shown long ago.
2. The maximum track size bounds a size that comes from the compositor only
   where the program changed it in `WM_GETMINMAXINFO`.

This replaces D341's rule that a shown window ignores reports "until the
size asked again arrives (at most 8)". D994's rule for the *output* reports
of a window that settles is unchanged, and keeps its counter.

**Why.** OpenTTD 15.3 drew 960x600 in a 1280x800 window under sway and left
the rest black, and stayed so when the display changed its size.

- *The size asked need not be reported.* SDL reports a size only when it
  changes. A window has the size asked from its creation on. If that report
  is handled before the show, as with a game that makes its OpenGL context in
  between, none names it again: a tiling compositor sends its own size at
  once. The rule then dropped the next 8 reports. SDL's come in pairs, so the
  first four sizes the compositor chose were lost. In a program that shows its
  window right after making it, the creation's report came after the show and
  ended the wait. The difference was a race, not anything the game does wrong.
- *A default maximum smaller than the client.* The default
  `ptMaxTrackSize` is the virtual screen plus 20 pixels at 96 DPI; Windows'
  overlapped frame is 16 by 39. minwine's client is the compositor's
  (D341), and a compositor that draws no frame gives it the whole output.
  The bound then cut 19 rows, which stayed black.

**Evidence.** `MINWINE_TRACE_WINDOWS` in a private headless sway of
1280x800, tiling. The share of black pixels in the picture, in each of 5 runs
before and 5 after (all alike):

| output | before | after |
|---|---|---|
| 1280x800, at the start | 43.8 % | 0.0 % |
| then 1600x900 | 60.0 % | 0.0 % |
| then 1280x800 | 43.8 % | 0.0 % |
| then 1920x1080 | 72.2 % | 0.0 % |

`m10_shown_size` does the game's steps without its code, and
`a_shown_window_takes_the_size_the_compositor_gives_it` replays the reports.
Both fail without this decision.

**What is known of Windows, and what is inferred.** `WM_SIZE` after a size
change, and `ptMaxTrackSize` as the largest size of a window sized with its
borders, are documented (Microsoft Learn). The defaults themselves
are unchanged. Windows has no compositor that gives a window
another size than the program asked: that such a size is a `SetWindowPos` like
any other is D341's rule, and that the default maximum does not bound it is
inferred. The window rectangle can be larger than Windows would let it grow by
dragging, by the frame that nobody draws.

**Consequences.**
- A window that sway makes larger than asked is told so. sway gives a
  floating window at least 75x50 (`floating_minimum_size`), so a smaller one
  gets a `WM_SIZE` with 75x50 there. It used to keep its size, with the rest
  uncovered. The sway of `cargo xtask targets run` sets the minimum to
  1x1 (`xtask/src/sway.rs`); `m9_gdi`, with its 16x12 windows, needs that in a
  floating sway.
- A window shown maximized takes the size left by the compositor's own title
  bar at its first show.

**Not covered.** A program that sizes its own window while the compositor holds
it in a tile: SDL takes the size asked for the window's, and the compositor, whose
own size did not change, says nothing. This is as before. A tiled window that is
hidden, sized while hidden and shown again needs a change in SDL as well: D1105.

**Ruled out.**
- *Asking SDL for the size before the show instead of after it.* The final
  size was right in every case tried, but SDL first reports an older size of
  the window at each later show in a tile, and the program saw a `WM_SIZE`
  with it.
- *A shorter count or a time limit.* Nothing ties a number of reports, or a
  time, to the end of SDL's own steps; its answer to the commands does.
