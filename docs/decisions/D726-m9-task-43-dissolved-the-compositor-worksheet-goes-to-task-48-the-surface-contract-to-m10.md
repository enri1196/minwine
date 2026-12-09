# D726. M9 Task 43 dissolved: the compositor worksheet goes to Task 48, the surface contract to M10's start (amends D342, D376)

- **Status:** active
- **Recorded:** 2026-12-06
- **Milestone:** M9
- **Amended by:** D754
- **Superseded by:** —

**Decision.** Task 43 of `docs/m9-implementation-tasks.md` ("Integrate
modern Wayland capabilities and publish the M10 surface contract") has no
work of its own any more. Its parts move:

1. **The compositor worksheet (its items 1 and 2) goes to Task 48.** Appendix
   A is filled during Task 48's compositor matrix (COSMIC, a wlroots
   compositor, KWin, Mutter), for the capabilities that M9's fixtures and
   selected targets use. For each row it keeps Task 43's five facts: the
   compositor advertises it, SDL uses it, minwine maps an operation onto it,
   the operation was attempted, and its observable effect passed. An
   optional protocol's absence keeps a semantic alternative or an explicit
   capability boundary, never an X11 switch.
2. **The M10 surface contract (its item 4) and the GPU inventory (its item 5)
   go to the start of M10.** The opaque surface token, its acquire and release,
   destroy and resize notifications, the drawable pixel size and output scale,
   the threading rules and the Vulkan surface boundary are written as M10's
   first piece of work, with M10's Vulkan code as their first consumer. The
   inventory of presentation-time, commit-timing, FIFO, tearing-control,
   linux-dmabuf, linux-drm-syncobj and color management goes with it.
   Appendix A's rows for those protocols are M10's.
3. **An original protocol extension (its item 3) stays a rule, not work.**
   Only when a run shows an M9 behaviour that SDL's public API cannot give,
   the task that meets it records a D entry first, proving against the
   pinned SDL source that the extension uses SDL's `wl_display`, `wl_surface`
   and queues without a second event consumer, a second xdg role, dispatch
   from another thread or buffers outside the render owner. None is known
   today.
4. **Tasks 44 and 45 no longer depend on Task 43.** Task 44 evaluates kernel
   facilities and uses nothing Wayland-specific. Task 45 has to prove that a
   target ran on native Wayland and not through XWayland, which its own
   runner does.

The user made this call on 2026-12-06.

**Why.** Most of Task 43 would re-check work that Tasks 24 to 28 built and
tested (windows, DPI, focus, clipboard, IME, cursors, raw mouse, D376's
restriction matrix), one compositor at a time. Task 48 already runs those
compositors and the physical mixed-DPI and hotplug profiles, so the
worksheet is filled where the runs happen instead of in a separate pass. The
surface contract is best written when the code that consumes it exists;
written in M9 it would be tested only against a mock consumer. And Task 43
held back Tasks 44 and 45, which do not need it.

**What changes in the plan.**
- Task 43's heading becomes `[DONE]` with a record saying its items have
  new owners; its original text is in git history (`d4a1e44b`).
- Tasks 44 and 45 drop 43 from their dependencies; so does the dependency
  table in §2.
- Task 48 inherits the worksheet; Task 50 hands M10 the worksheet and the
  known compositor limits, not a surface contract.
- `docs/plan.md`'s M10 section starts with the surface contract.
- `docs/m9-validation-matrix.md` §3.3 names Task 48 as the owner of native
  protocols beyond `xdg-shell`.
- D342 ("M10 and Task 43 own" exclusive fullscreen, VRR and direct
  scanout): M10 alone owns them. D376 (Task 43's worksheet records the
  negotiated protocol versions and cites its rows): Task 48's does.

**Rules out:** counting the compositor worksheet as done before Task 48's
runs fill it; promising M10 a surface contract from M9; adding a Wayland
protocol extension without a run that needs it.
