# D236. SDL-only initial presentation on the original main thread

- **Status:** active
- **Recorded:** 2026-11-08
- **Milestone:** —
- **Amended by:** D337, D1646
- **Superseded by:** —

Recorded 2026-11-08 before implementation. Extend the Task 03 owner with typed
create/show/destroy/poll operations. sys alone owns SDL_Window pointers, keyed
by opaque nt-layer IDs; those pointers never cross the bridge. Force/verify
SDL's wayland driver. Create hidden SDL windows; showing obtains the SDL window
surface, fills a real clear buffer and calls SDL_UpdateWindowSurface. Reacquire
and present on SDL expose/pixel-size events. SDL_PollEvent is the only event
consumer; route close requests and size changes as owned IDs and scalar data.
No minwine wl_* or xdg_* calls, bindings or second display connection. The
pinned SDL includes its software surface path; if it fails, return failure and
record the missing visible-window evidence, with no alternate backend.

Authority: pinned SDL 3.4.20 headers, [SDL_UpdateWindowSurface](https://wiki.libsdl.org/SDL3/SDL_UpdateWindowSurface),
and [SDL Wayland notes](https://wiki.libsdl.org/SDL3/README-wayland).
