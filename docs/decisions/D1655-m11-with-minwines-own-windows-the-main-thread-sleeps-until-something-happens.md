# D1655. M11: with minwine's own windows the main thread sleeps until something happens (amends D220, D231, D426, D454, D467, D1326)

- **Status:** active
- **Recorded:** 2026-12-31
- **Milestone:** M11
- **Amended by:** —
- **Superseded by:** —

With minwine's own windows (D1647, D1648) the platform owner on the main
thread no longer pumps every 8 ms. It sleeps until a command, a stop, the
debugger's bell (D1326), an event of the compositor's, a sound record or a
late frame wakes it, or until something it knows of is due. This is decision
G of `docs/plans/wayland-without-sdl.md`, which the user called sound on
2026-12-30.

**What wakes it.**
- *The compositor.* A thread, `minwine-wayland`, reads the connection and
  wakes the owner when one of the owner's two queues has events: the windows'
  and input's, and the `wl_shm` presenter's (D1031). It only queues events
  and never runs one (D1099). Events for the graphics driver's queues do not
  wake the owner.
- *Sound.* PipeWire's thread wakes it when it has records (D467, D1600). So a
  program with sound and no window does not poll either, whoever makes the
  windows.
- *A frame that nobody asks for* (D426). While no frame is dirty, the next
  one that becomes so wakes the owner, which then sleeps until the frame is
  100 ms old. For 100 ms after a present it looks again by itself, so a
  program that draws all the time does not wake it for each frame.
- *What is due:* the next key repeat, the next image of a moving cursor, the
  end of D1034's 50 ms for a present or a resize that waits for the last
  frame, the end of a mouse move that the compositor does not confirm, and
  8 ms after a full socket.

**What still polls.** The gamepad part, every 4 ms with a pad open and every
8 ms without (D454), until it has a thread of its own; and SDL's windows,
every 8 ms, until they are removed.

**Reading the socket.** A thread that has announced a read holds up another
thread's `wl_display_read_events` until it reads or cancels too. So every
read outside libwayland's own waits looks first whether something has come.

**Rejected:**
- *io_uring* to wait for the futex and the socket together. The thread costs
  no delay that matters (numbers below).
- *A thread that only waits for the socket.* The driver's threads read the
  same socket: they would take the owner's events off it unseen, and their
  own events would wake the owner.

**Measured** in the container of the baselines, with the same tools
(`docs/m11-evidence/own-wayland/t32-sleeping-loop/`):

- An idle window: the main thread wakes once a second instead of 124 times,
  all threads together 72 times instead of 195, and the CPU time is a
  quarter.
- A key takes 0.6 ms at the median to reach the program instead of 4.65 ms,
  a button 0.7 to 0.8 ms and a motion 0.7 to 0.8 ms.
- With a gamepad open nothing changes: it still polls.
